//! tst_sync_history: run records from reports for every outcome (also a run the watchdog
//! stopped), caps, JSON round trips and malformed records, capacity, folding quiet runs, run
//! numbers, persistence through a LocalStore file, the needs_user table and redaction.

use std::collections::BTreeMap;
use std::sync::Arc;

use brulion_qt::{IsoDateTime, IsoZone};
use brulion_qtjson::{JsonFormat, Object, Value, parse, to_json};
use brulion_sync::*;
use brulion_vault::localstore::LocalStore;
use brulion_vault::memfs::MemFs;

fn local(minute: u8, second: u8, msec: u16) -> IsoDateTime {
    IsoDateTime {
        year: 2026,
        month: 10,
        day: 18,
        hour: 14,
        minute,
        second,
        msec,
        zone: IsoZone::Local,
    }
}

fn k_start() -> IsoDateTime {
    local(3, 22, 517)
}

/// kStart.addSecs(number * 60) (numbers up to 56 stay in the hour).
fn started(number: i32) -> IsoDateTime {
    local(3 + number as u8, 22, 517)
}

fn report_with(number: i32, trigger: SyncTrigger) -> SyncReport {
    SyncReport {
        run_number: number,
        trigger,
        started: Some(started(number)),
        finished: Some(local(3 + number as u8, 23, 617)),
        duration_ms: 1100,
        phases: vec![
            SyncPhaseTime {
                phase: SyncPhase::Connect,
                start_ms: 0,
                duration_ms: 5,
                items: 0,
                bytes: 0,
            },
            SyncPhaseTime {
                phase: SyncPhase::ListRemote,
                start_ms: 5,
                duration_ms: 800,
                items: 41,
                bytes: 1400,
            },
            SyncPhaseTime {
                phase: SyncPhase::Transfer,
                start_ms: 900,
                duration_ms: 150,
                items: 3,
                bytes: 0,
            },
        ],
        stats: SyncStats {
            requests: 41,
            requests_by_method: BTreeMap::from([("PROPFIND".to_owned(), 41)]),
            listing_bytes: 1400,
            protocol: "h2".into(),
            slowest: vec![SyncRequestTime {
                method: "PROPFIND".into(),
                path: "Dziennik/".into(),
                status: 207,
                ms: 1900,
                bytes: 900,
            }],
            ..SyncStats::default()
        },
        ..SyncReport::default()
    }
}

fn report(number: i32) -> SyncReport {
    report_with(number, SyncTrigger::Timer)
}

fn change(path: &str, action: SyncAction) -> SyncChange {
    SyncChange {
        path: path.into(),
        action,
    }
}

fn changed(number: i32) -> SyncReport {
    let mut r = report_with(number, SyncTrigger::LocalChange);
    r.uploaded = 3;
    r.downloaded = 1;
    r.changes = vec![
        change("a.md", SyncAction::Upload),
        change("b.md", SyncAction::Upload),
        change("c.md", SyncAction::Upload),
        change("d.md", SyncAction::Download),
    ];
    r
}

fn file_error(path: &str, message: &str, code: &str, status: i32) -> SyncFileError {
    SyncFileError {
        path: path.into(),
        message: message.into(),
        code: code.into(),
        status,
    }
}

fn memory_store() -> LocalStore {
    LocalStore::new(Arc::new(MemFs::new()), "")
}

#[test]
fn outcomes() {
    let mut rows: Vec<(SyncReport, bool, &str, &str, i32)> = vec![(report(1), false, "ok", "", 0)];
    let mut conflicts = changed(2);
    conflicts.conflicts = vec!["Plan podróży.md".into()];
    rows.push((conflicts, false, "conflicts", "conflicts", 0));
    let mut files = changed(3);
    files.errors = vec![file_error("Żółw.md", "PUT failed: HTTP 423", "locked", 423)];
    rows.push((files, false, "files", "files", 423));
    let mut confirm = report(4);
    confirm.needs_confirmation = true;
    confirm.pending_deletions = vec![change("x.md", SyncAction::DeleteRemote)];
    rows.push((
        confirm,
        false,
        "needs-confirmation",
        "needs-confirmation",
        0,
    ));
    let mut refused = report(5);
    refused.sync_error = SyncError::new(
        SyncErrorCode::LocalEmpty,
        "None of the 12 files exist locally",
    );
    rows.push((refused, false, "refused", "local-empty", 0));
    let mut failed = report(6);
    failed.remote_error = WebDavError {
        code: WebDavErrorCode::Auth,
        status: 401,
        message: "PROPFIND failed: HTTP 401".into(),
        url: String::new(),
    };
    rows.push((failed.clone(), false, "failed", "auth", 401));
    let mut cancelled = report(7);
    cancelled.cancelled = true;
    rows.push((cancelled.clone(), false, "cancelled", "", 0));
    rows.push((cancelled, true, "failed", "stalled", 0));
    let mut cancelled_after_error = failed;
    cancelled_after_error.cancelled = true;
    rows.push((cancelled_after_error, false, "cancelled", "", 401));
    for (input, stalled, outcome, code, status) in rows {
        let r = SyncRunRecord::from_report(&input, stalled);
        assert_eq!(sync_outcome_name(r.outcome), outcome);
        assert_eq!(sync_outcome_name(outcome_of(&input, stalled)), outcome);
        assert_eq!(r.error_code, code);
        if r.outcome != SyncOutcome::Cancelled {
            assert_eq!(r.error_status, status);
        }
        assert_eq!(r.number, input.run_number);
        assert_eq!(r.trigger, input.trigger);
        assert_eq!(r.phases, input.phases);
        assert_eq!(r.stats, input.stats);
        assert_eq!(r.uploaded, input.uploaded);
        assert_eq!(r.file_errors, input.errors.len() as i32);
        assert_eq!(r.conflicts, input.conflicts.len() as i32);
        assert_eq!(r.is_quiet(), outcome == "ok" && input.change_count() == 0);
        if !code.is_empty() && code != "conflicts" {
            assert!(!r.error_message.is_empty());
        }
    }
}

#[test]
fn needs_user_table() {
    use SyncOutcome::*;
    for c in [
        "auth",
        "forbidden",
        "not-found",
        "parse",
        "insufficient-storage",
    ] {
        assert!(needs_user(Failed, c), "{c}");
    }
    for c in ["network", "timeout", "server", "stalled", "http"] {
        assert!(!needs_user(Failed, c), "{c}");
    }
    for c in ["local-empty", "remote-empty", "vault-unavailable"] {
        assert!(needs_user(Refused, c), "{c}");
    }
    assert!(!needs_user(Refused, "not-ready"));
    assert!(needs_user(NeedsConfirmation, "needs-confirmation"));
    assert!(needs_user(Conflicts, "conflicts"));
    assert!(!needs_user(FileErrors, "files"));
    assert!(!needs_user(Cancelled, ""));
    assert!(!needs_user(Ok, ""));
}

#[test]
fn names() {
    for o in [
        SyncOutcome::Ok,
        SyncOutcome::Conflicts,
        SyncOutcome::FileErrors,
        SyncOutcome::NeedsConfirmation,
        SyncOutcome::Refused,
        SyncOutcome::Failed,
        SyncOutcome::Cancelled,
    ] {
        assert_eq!(sync_outcome_from_name(sync_outcome_name(o)), Some(o));
    }
    assert_eq!(sync_outcome_from_name("zły"), None);
    for p in [
        SyncPhase::Connect,
        SyncPhase::ListRemote,
        SyncPhase::ListLocal,
        SyncPhase::Compare,
        SyncPhase::Transfer,
        SyncPhase::SaveState,
    ] {
        assert_eq!(sync_phase_from_name(sync_phase_name(p)), Some(p));
    }
    assert_eq!(sync_phase_name(SyncPhase::ListRemote), "list-remote");
}

#[test]
fn caps_errors_and_conflicts() {
    let mut r = changed(1);
    for i in 0..50 {
        r.errors.push(file_error(
            &format!("błąd {i}.md"),
            "HTTP 500",
            "server",
            500,
        ));
        r.conflicts.push(format!("konflikt {i}.md"));
    }
    let rec = SyncRunRecord::from_report(&r, false);
    assert_eq!(rec.errors.len(), SyncRunRecord::MAX_ERRORS);
    assert_eq!(rec.conflict_paths.len(), SyncRunRecord::MAX_CONFLICTS);
    assert_eq!(rec.file_errors, 50);
    assert_eq!(rec.conflicts, 50);
    assert_eq!(rec.errors[0].path, "błąd 0.md");
    let mut json = rec.to_json();
    let many = (0..40)
        .map(|i| {
            let mut o = Object::new();
            o.insert("path", Value::String(format!("p{i}").into()));
            Value::Object(o)
        })
        .collect();
    json.insert("errors", Value::Array(many));
    assert_eq!(
        SyncRunRecord::from_json(&json).unwrap().errors.len(),
        SyncRunRecord::MAX_ERRORS
    );
}

#[test]
fn json_round_trip() {
    let mut r = changed(17);
    r.errors = vec![
        file_error(
            "Zażółć/gęślą jaźń.md",
            "PUT failed: HTTP 423",
            "locked",
            423,
        ),
        file_error("b.md", "Cannot read b.md", "read-failed", 0),
    ];
    r.conflicts = vec!["Plan.md".into()];
    r.skipped = vec!["film.mp4".into()];
    r.stats.timeouts = 1;
    r.stats.precondition_retries = 2;
    r.stats.longest_stall_ms = 48_000;
    r.folders_created = 2;
    r.folders_moved = 1;
    r.folders_moved_here = 2;
    r.files_moved = 3;
    r.files_moved_here = 4;
    let mut rec = SyncRunRecord::from_report(&r, false);
    assert_eq!(
        (
            rec.folders_created,
            rec.folders_deleted,
            rec.folders_moved,
            rec.folders_moved_here,
            rec.files_moved,
            rec.files_moved_here
        ),
        (2, 0, 1, 2, 3, 4)
    );
    assert_eq!(rec.change_count(), 3 + 1 + 1 + 2 + 1 + 2 + 3 + 4);
    rec.repeats = 3;
    rec.first_started = Some(k_start());
    let json = rec.to_json();
    let text = to_json(&Value::Object(json.clone()), JsonFormat::Indented);
    let reread = match parse(text.as_bytes()).unwrap() {
        Value::Object(o) => o,
        _ => panic!("object"),
    };
    let back = SyncRunRecord::from_json(&reread).unwrap();
    assert_eq!(back, rec);
    assert_eq!(back.started, r.started);
    assert_eq!(back.stats.requests_by_method.get("PROPFIND"), Some(&41));
    assert_eq!(back.errors[0].code, "locked");
    assert_eq!(back.skipped, 1);
    assert!(!json.contains_key("foldersDel"));
    let mut old = json.clone();
    for key in ["foldersMovedHere", "filesMoved", "filesMovedHere"] {
        old.remove(key);
    }
    let older = SyncRunRecord::from_json(&old).unwrap();
    assert_eq!(
        (
            older.folders_moved_here,
            older.files_moved,
            older.files_moved_here
        ),
        (0, 0, 0)
    );
    assert!(
        !SyncRunRecord::from_report(&changed(18), false)
            .to_json()
            .contains_key("filesMovedHere")
    );
}

#[test]
fn malformed_records_are_skipped() {
    assert_eq!(SyncRunRecord::from_json(&Object::new()), None);
    let good = SyncRunRecord::from_report(&report(3), false).to_json();
    assert!(SyncRunRecord::from_json(&good).is_some());
    let mut no_number = good.clone();
    no_number.remove("n");
    assert_eq!(SyncRunRecord::from_json(&no_number), None);
    let mut bad_outcome = good.clone();
    bad_outcome.insert("outcome", Value::String("świetnie".into()));
    assert_eq!(SyncRunRecord::from_json(&bad_outcome), None);
    let mut bad_time = good.clone();
    bad_time.insert("started", Value::Integer(42));
    assert_eq!(SyncRunRecord::from_json(&bad_time), None);
    let mut odd = good.clone();
    odd.insert("trigger", Value::String("księżyc".into()));
    let mut unknown = Object::new();
    unknown.insert("p", Value::String("nieznana".into()));
    odd.insert(
        "phases",
        Value::Array(vec![Value::Object(unknown), Value::Integer(7)]),
    );
    odd.insert("stats", Value::String("zepsute".into()));
    let r = SyncRunRecord::from_json(&odd).unwrap();
    assert_eq!(r.trigger, SyncTrigger::Unknown);
    assert!(r.phases.is_empty());
    assert_eq!(r.stats, SyncStats::default());
    let mut store = memory_store();
    store.set(
        "runs",
        Value::Array(vec![
            Value::Object(good),
            Value::String("tekst".into()),
            Value::Integer(5),
            Value::Object(Object::new()),
            Value::Object(no_number),
        ]),
    );
    let history = SyncHistory::new(Some(store), 20);
    assert_eq!(history.runs().len(), 1);
    let mut store = memory_store();
    store.set("runs", Value::String("nie tablica".into()));
    assert!(SyncHistory::new(Some(store), 20).runs().is_empty());
}

#[test]
fn capacity() {
    let mut history = SyncHistory::new(Some(memory_store()), 20);
    for i in 1..=30 {
        history.add_report(&changed(i), false);
    }
    assert_eq!(history.runs().len(), SyncHistory::DEFAULT_CAPACITY);
    assert_eq!(history.runs()[0].number, 30);
    assert_eq!(history.runs().last().unwrap().number, 11);
    assert_eq!(
        history
            .store()
            .unwrap()
            .get("runs")
            .as_array()
            .unwrap()
            .len(),
        SyncHistory::DEFAULT_CAPACITY
    );
    let mut small = SyncHistory::new(None, 3);
    for i in 1..=5 {
        small.add_report(&changed(i), false);
    }
    assert_eq!(small.runs().len(), 3);
    assert_eq!(small.run(5).unwrap().number, 5);
    assert!(small.run(1).is_none());
}

#[test]
fn folds_quiet_runs() {
    let mut history = SyncHistory::new(None, 20);
    history.add_report(&changed(1), false);
    let mut quiet2 = report(2);
    quiet2.duration_ms = 900;
    history.add_report(&quiet2, false);
    let mut quiet3 = report_with(3, SyncTrigger::Foreground);
    quiet3.duration_ms = 2500;
    history.add_report(&quiet3, false);
    history.add_report(&report(4), false);
    assert_eq!(history.runs().len(), 2);
    let folded = &history.runs()[0];
    assert_eq!(folded.repeats, 3);
    assert_eq!(folded.number, 4);
    assert_eq!(folded.first_started, quiet2.started);
    assert_eq!(folded.started, report(4).started);
    assert_eq!(folded.duration_ms, 2500);
    assert_eq!(history.runs()[1].number, 1);
    let mut failed = report(5);
    failed.remote_error = WebDavError::make(WebDavErrorCode::Timeout, "PROPFIND timed out", "");
    history.add_report(&failed, false);
    history.add_report(&report(6), false);
    history.add_report(&report(7), false);
    assert_eq!(history.runs().len(), 4);
    assert_eq!(history.runs()[0].repeats, 2);
    assert_eq!(history.runs()[0].first_started, report(6).started);
    assert_eq!(history.runs()[1].number, 5);
    let mut skipped = report(8);
    skipped.skipped = vec!["duży.bin".into()];
    history.add_report(&skipped, false);
    assert_eq!(history.runs()[0].repeats, 1);
    history.add_report(&report(9), false);
    let mut folders = report(10);
    folders.folders_moved = 1;
    folders.changes = vec![change("Archiwum/Projekty", SyncAction::MoveRemote)];
    history.add_report(&folders, false);
    assert_eq!(history.runs()[0].number, 10);
    assert_eq!(history.runs()[0].repeats, 1);
    assert!(!history.runs()[0].is_quiet());
    for i in 0..2 {
        history.add_report(&report(11 + 2 * i), false);
        let mut here = report(12 + 2 * i);
        if i == 0 {
            here.folders_moved_here = 1;
            here.changes = vec![change("Archiwum/Projekty ąę", SyncAction::MoveLocal)];
        } else {
            here.files_moved_here = 1;
            here.changes = vec![change("Archiwum/Notatka ż.md", SyncAction::MoveFileLocal)];
        }
        history.add_report(&here, false);
        assert_eq!(history.runs()[0].number, 12 + 2 * i);
        assert!(!history.runs()[0].is_quiet());
    }
}

#[test]
fn numbers() {
    let mut history = SyncHistory::new(None, 20);
    assert_eq!(history.next_number(), 1);
    history.add_report(&changed(41), false);
    assert_eq!(history.next_number(), 42);
    history.add_report(&changed(7), false);
    assert_eq!(history.next_number(), 42);
    assert!(history.run(41).is_some());
    assert!(history.run(100).is_none());
}

#[test]
fn persists_and_reloads() {
    let fs = Arc::new(MemFs::new());
    let file = "/stan/sync-history.json";
    {
        let mut history = SyncHistory::new(Some(LocalStore::new(fs.clone(), file)), 20);
        history.add_report(&changed(1), false);
        let mut files = changed(2);
        files.errors = vec![file_error(
            "Żółw.md",
            "HTTP 507",
            "insufficient-storage",
            507,
        )];
        history.add_report(&files, false);
        history.add_report(&report(3), false);
        assert!(history.store_mut().unwrap().flush());
    }
    let history = SyncHistory::new(Some(LocalStore::new(fs.clone(), file)), 20);
    assert_eq!(history.runs().len(), 3);
    assert_eq!(history.runs()[0].number, 3);
    assert_eq!(history.runs()[1].errors[0].code, "insufficient-storage");
    assert_eq!(history.runs()[1].outcome, SyncOutcome::FileErrors);
    assert_eq!(history.next_number(), 4);
    let raw = brulion_vault::fs::VaultFs::read(&*fs, file, u64::MAX)
        .unwrap()
        .unwrap();
    assert!(String::from_utf8_lossy(&raw).contains("\"runs\""));
}

#[test]
fn redacts_stored_messages() {
    let secret = "Zażółć-Gęślą-Jaźń-42!";
    let mut r = changed(9);
    r.remote_error = WebDavError::make(
        WebDavErrorCode::Network,
        format!(
            "PUT https://jan:{secret}@chmura.example.pl/x.md failed: Authorization: Basic amFuOnRham5l"
        ),
        "",
    );
    r.errors = vec![file_error(
        "a.md",
        "GET https://jan:tajne@h/a.md?token=abc failed",
        "server",
        500,
    )];
    let rec = SyncRunRecord::from_report(&r, false);
    let json = to_json(&Value::Object(rec.to_json()), JsonFormat::Indented);
    assert!(!json.contains(secret), "{json}");
    assert!(!json.contains("tajne"), "{json}");
    assert!(!json.contains("amFuOnRham5l"), "{json}");
    assert!(!json.contains("token=abc"), "{json}");
    assert!(json.contains("https://***@chmura.example.pl/x.md"));
    let plain = SyncRunRecord {
        number: 1,
        started: Some(k_start()),
        error_message: "hasło: kot-pies-123".into(),
        ..SyncRunRecord::default()
    };
    brulion_log::add_secret("kot-pies-123");
    let written = to_json(&Value::Object(plain.to_json()), JsonFormat::Indented);
    brulion_log::clear_secrets();
    assert!(!written.contains("kot-pies-123"));
}

#[test]
fn clear_empties() {
    let mut history = SyncHistory::new(Some(memory_store()), 20);
    history.add_report(&changed(1), false);
    assert!(history.clear());
    assert!(!history.clear());
    assert!(history.runs().is_empty());
    assert!(
        history
            .store()
            .unwrap()
            .get("runs")
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert_eq!(history.next_number(), 1);
}

#[test]
fn time_text_is_qt_iso_with_ms() {
    assert_eq!(time_text(Some(&k_start())), "2026-10-18T14:03:22.517");
    let mut utc = k_start();
    utc.zone = IsoZone::Utc;
    assert_eq!(time_text(Some(&utc)), "2026-10-18T14:03:22.517Z");
    utc.zone = IsoZone::Offset(-(5 * 3600 + 30 * 60));
    assert_eq!(time_text(Some(&utc)), "2026-10-18T14:03:22.517-05:30");
    assert_eq!(time_text(None), "");
}
