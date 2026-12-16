//! Sync run bookkeeping and presentation (`src/runs.rs`) through [`WorkspaceSync`]'s public API:
//! history rows for every outcome (tone, needs-user, outcome and error texts, summaries, folded
//! quiet runs), run details (phases, shares, request stats, errors, conflicts, redaction), the
//! plain-text copy, `history_lines`, history capacity and malformed history files, plus live runs:
//! cancel while running / idle / unconfigured, failure → recovery, sync-now while a run is in
//! flight, and `HistoryChanged` events.

mod common;

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::Arc;

use brulion_app_sync::{
    DeviceFolderSettings, HistoryRowView, NextcloudSettings, SyncEvent, SyncPlatform, SyncRuntime,
    WorkspaceSync,
};
use brulion_qt::date_time_from_iso;
use brulion_sync::{
    SyncFileError, SyncHistory, SyncOutcome, SyncPhase, SyncPhaseTime, SyncRequestTime,
    SyncRunRecord, SyncStats, SyncTrigger,
};
use brulion_vault::fs::VaultFs;
use brulion_vault::{LocalStore, MemFs, Vault};

use common::{FakeWebDavServer, TestPlatform, TestRuntime, mem_folder_opener, open_vault};

const STATE: &str = "/stan urządzenia";
const VAULT: &str = "/zeszyt ąćęłńóśźż";

fn make_sync(rt: &Rc<TestRuntime>, platform: &Rc<TestPlatform>, language: &str) -> WorkspaceSync {
    let sync = WorkspaceSync::with_services(
        Rc::clone(rt) as Rc<dyn SyncRuntime>,
        rt.runner(),
        Rc::clone(platform) as Rc<dyn SyncPlatform>,
    );
    sync.set_syncthing_discovery(false);
    sync.set_automatic(false);
    sync.set_language(language);
    sync
}

fn nc_settings(folder: &str) -> NextcloudSettings {
    NextcloudSettings {
        enabled: true,
        url: "https://chmura.example.pl".to_owned(),
        user: "jan".to_owned(),
        password: "hasło-źdźbło".to_owned(),
        folder: folder.to_owned(),
        ..NextcloudSettings::default()
    }
}

fn at(text: &str) -> Option<brulion_qt::IsoDateTime> {
    Some(date_time_from_iso(text).expect("ISO time"))
}

fn record(number: i32, outcome: SyncOutcome) -> SyncRunRecord {
    SyncRunRecord {
        number,
        trigger: SyncTrigger::Manual,
        started: at("2026-11-08T09:00:00.000"),
        finished: at("2026-11-08T09:00:01.500"),
        duration_ms: 1500,
        outcome,
        repeats: 1,
        ..SyncRunRecord::default()
    }
}

/// Writes `records` (oldest first) into `<STATE>/sync-history.json` the way a run would.
fn seed_history(fs: &MemFs, records: Vec<SyncRunRecord>) {
    fs.mkdir_p(STATE);
    let store = LocalStore::new(
        Arc::new(fs.clone()) as Arc<dyn VaultFs>,
        &format!("{STATE}/sync-history.json"),
    );
    let mut history = SyncHistory::new(Some(store), SyncHistory::DEFAULT_CAPACITY as i32);
    for r in records {
        history.add(r);
    }
    history.store_mut().expect("store").flush();
}

struct Seeded {
    rt: Rc<TestRuntime>,
    fs: MemFs,
    _platform: Rc<TestPlatform>,
    vault: Rc<RefCell<Vault>>,
    store: Rc<RefCell<LocalStore>>,
    sync: WorkspaceSync,
}

fn seeded(records: Vec<SyncRunRecord>, language: &str) -> Seeded {
    let rt = TestRuntime::new();
    let platform = TestPlatform::new();
    let fs = MemFs::new();
    seed_history(&fs, records);
    let (vault, store) = open_vault(&fs, VAULT, STATE, rt.wall_ms());
    let sync = make_sync(&rt, &platform, language);
    sync.attach(Rc::clone(&vault), Rc::clone(&store));
    Seeded {
        rt,
        fs,
        _platform: platform,
        vault,
        store,
        sync,
    }
}

fn row(sync: &WorkspaceSync, number: i32) -> HistoryRowView {
    sync.history()
        .into_iter()
        .find(|r| r.number == number)
        .unwrap_or_else(|| panic!("no row #{number} in {:?}", sync.history()))
}

/// Every outcome, oldest first (numbers 1..=12).
fn all_outcomes() -> Vec<SyncRunRecord> {
    let mut quiet1 = record(1, SyncOutcome::Ok);
    quiet1.started = at("2026-11-08T09:00:00.000");
    quiet1.finished = at("2026-11-08T09:00:00.800");
    quiet1.duration_ms = 800;
    let mut quiet2 = record(2, SyncOutcome::Ok);
    quiet2.trigger = SyncTrigger::Timer;
    quiet2.started = at("2026-11-08T09:05:00.000");
    quiet2.finished = at("2026-11-08T09:05:00.300");
    quiet2.duration_ms = 300;

    let mut busy = record(3, SyncOutcome::Ok);
    busy.duration_ms = 65_000;
    busy.uploaded = 2;
    busy.downloaded = 3;
    busy.merged = 1;
    busy.deleted_local = 1;
    busy.deleted_remote = 2;
    busy.folders_moved = 1;
    busy.folders_moved_here = 1;
    busy.files_moved = 2;
    busy.folders_created = 1;
    busy.folders_deleted = 1;
    busy.phases = vec![
        SyncPhaseTime {
            phase: SyncPhase::Connect,
            start_ms: 0,
            duration_ms: 13_000,
            items: 0,
            bytes: 0,
        },
        SyncPhaseTime {
            phase: SyncPhase::ListRemote,
            start_ms: 13_000,
            duration_ms: 400,
            items: 7,
            bytes: 2048,
        },
        // Longer than the whole run (clock skew): its share is clamped to 1.
        SyncPhaseTime {
            phase: SyncPhase::Transfer,
            start_ms: 13_400,
            duration_ms: 200_000,
            items: 0,
            bytes: 0,
        },
    ];
    busy.stats = SyncStats {
        requests: 4,
        requests_by_method: BTreeMap::from([("GET".to_owned(), 3), ("PROPFIND".to_owned(), 1)]),
        request_ms: 1200,
        bytes_sent: 1536,
        bytes_received: 0,
        protocol: "h2".to_owned(),
        longest_stall_ms: 4999,
        slowest: vec![SyncRequestTime {
            method: "PROPFIND".to_owned(),
            path: String::new(),
            status: 207,
            ms: 900,
            bytes: 10,
        }],
        ..SyncStats::default()
    };

    let mut file_errors = record(4, SyncOutcome::FileErrors);
    file_errors.error_code = "files".to_owned();
    file_errors.file_errors = 3;
    file_errors.uploaded = 1;
    file_errors.errors = vec![SyncFileError {
        path: "Notatki/Żółw ąćęłńóśźż.md".to_owned(),
        message: "PUT refused, password=tajne-hasło".to_owned(),
        code: "forbidden".to_owned(),
        status: 403,
    }];
    file_errors.stats.longest_stall_ms = 5000;

    let mut conflicts = record(5, SyncOutcome::Conflicts);
    conflicts.error_code = "conflicts".to_owned();
    conflicts.conflicts = 2;
    conflicts.conflict_paths = vec!["Dziennik/Środa.md".to_owned(), "Łąka.md".to_owned()];

    let mut confirm = record(6, SyncOutcome::NeedsConfirmation);
    confirm.error_code = "needs-confirmation".to_owned();
    confirm.pending_deletions = 4;

    let mut refused = record(7, SyncOutcome::Refused);
    refused.error_code = "local-empty".to_owned();

    let mut auth = record(8, SyncOutcome::Failed);
    auth.error_code = "auth".to_owned();
    auth.error_status = 401;

    let mut network = record(9, SyncOutcome::Failed);
    network.error_code = "network".to_owned();
    network.error_message = "Host unreachable".to_owned();

    let mut cancelled = record(10, SyncOutcome::Cancelled);
    cancelled.duration_ms = 0;
    cancelled.phases = vec![SyncPhaseTime {
        phase: SyncPhase::Connect,
        start_ms: 0,
        duration_ms: 50,
        items: 0,
        bytes: 0,
    }];

    let mut custom = record(11, SyncOutcome::Failed);
    custom.error_code = "kod-własny-ź".to_owned();

    let mut not_found = record(12, SyncOutcome::Failed);
    not_found.error_code = "not-found".to_owned();

    vec![
        quiet1,
        quiet2,
        busy,
        file_errors,
        conflicts,
        confirm,
        refused,
        auth,
        network,
        cancelled,
        custom,
        not_found,
    ]
}

#[test]
fn every_outcome_gets_its_tone_needs_user_and_texts() {
    let s = seeded(all_outcomes(), "en");
    let rows = s.sync.history();
    // Two quiet runs folded into one row: 12 records, 11 rows, newest first.
    let numbers: Vec<i32> = rows.iter().map(|r| r.number).collect();
    assert_eq!(numbers, vec![12, 11, 10, 9, 8, 7, 6, 5, 4, 3, 2]);
    assert_eq!(s.sync.last_run().expect("last run").number, 12);

    let expect = |n: i32, outcome: &str, tone: &str, needs_user: bool, text: &str| {
        let r = row(&s.sync, n);
        assert_eq!(r.outcome, outcome, "#{n}");
        assert_eq!(r.tone, tone, "#{n}");
        assert_eq!(r.needs_user, needs_user, "#{n}");
        assert_eq!(r.outcome_text, text, "#{n}");
    };
    expect(2, "ok", "success", false, "No changes ×2");
    expect(3, "ok", "success", false, "Synced");
    expect(
        4,
        "files",
        "warning",
        false,
        "Synced with errors: 3 file(s)",
    );
    expect(
        5,
        "conflicts",
        "warning",
        true,
        "Conflict in 2 note(s) — merge the versions",
    );
    expect(
        6,
        "needs-confirmation",
        "warning",
        true,
        "Waiting for your decision: 4 file(s) to delete",
    );
    expect(
        7,
        "refused",
        "danger",
        true,
        "Paused: the notebook folder looks empty",
    );
    expect(
        8,
        "failed",
        "danger",
        true,
        "Failed: wrong user name or app password",
    );
    expect(
        9,
        "failed",
        "warning",
        false,
        "Failed: cannot reach the server",
    );
    expect(
        10,
        "cancelled",
        "info",
        false,
        "Stopped — what was synced stays synced",
    );
    // An unknown code is shown as it is.
    expect(11, "failed", "warning", false, "Failed: kod-własny-ź");
    expect(12, "failed", "danger", true, "Failed: folder not found");

    // Error texts: none for ok/cancelled, the first file error with its note title, guidance for
    // conflicts and deletions, the long text for failures.
    assert!(row(&s.sync, 3).error_text.is_empty());
    assert!(row(&s.sync, 10).error_text.is_empty());
    let first_error = row(&s.sync, 4).error_text;
    assert!(
        first_error.starts_with("Żółw ąćęłńóśźż: "),
        "{first_error:?}"
    );
    assert_eq!(
        row(&s.sync, 5).error_text,
        "Both versions were kept. Merge them in Conflicts."
    );
    assert!(
        row(&s.sync, 6).error_text.starts_with("4 file(s)"),
        "{:?}",
        row(&s.sync, 6).error_text
    );
    for n in [7, 8, 9, 11, 12] {
        assert!(!row(&s.sync, n).error_text.is_empty(), "#{n}");
    }
    assert_eq!(row(&s.sync, 8).error_code, "auth");
    assert_eq!(row(&s.sync, 3).trigger, "manual");
    assert_eq!(row(&s.sync, 3).trigger_text, "by hand");
}

#[test]
fn summaries_count_changes_and_fold_quiet_runs() {
    let s = seeded(all_outcomes(), "en");
    let busy = row(&s.sync, 3);
    assert_eq!(
        busy.summary,
        "↑2 · ↓3 · 1 merged · 3 deleted · 2 folder(s) moved · 2 file(s) moved · \
         1 new folder(s) · 1 folder(s) deleted · 1 min 5 s"
    );
    assert!(!busy.quiet);
    assert_eq!(busy.duration_ms, 65_000);

    let quiet = row(&s.sync, 2);
    assert!(quiet.quiet);
    assert_eq!(quiet.repeats, 2);
    // The newest run's trigger, the first run's start, the longest duration.
    assert_eq!(quiet.trigger, "timer");
    assert_eq!(quiet.duration_ms, 800);
    assert_eq!(quiet.summary, "09:00–09:05 · 0.8 s");
    assert_eq!(quiet.started, "2026-11-08T09:05:00");
    assert_eq!(quiet.finished, "2026-11-08T09:05:00");

    // Only a duration for a failed run with nothing moved.
    assert_eq!(row(&s.sync, 8).summary, "1.5 s");
}

#[test]
fn durations_cover_every_range_and_follow_the_decimal_comma() {
    let mut records = Vec::new();
    for (i, ms) in [
        -5_i64, 0, 9_949, 10_000, 59_499, 59_500, 3_599_499, 3_725_000,
    ]
    .into_iter()
    .enumerate()
    {
        let mut r = record(i as i32 + 1, SyncOutcome::Failed);
        r.error_code = "network".to_owned();
        r.duration_ms = ms;
        records.push(r);
    }
    let s = seeded(records.clone(), "en");
    let texts: Vec<String> = (1..=8).map(|n| row(&s.sync, n).duration_text).collect();
    assert_eq!(
        texts,
        vec![
            "0.0 s",
            "0.0 s",
            "9.9 s",
            "10 s",
            "59 s",
            "1 min 0 s",
            "59 min 59 s",
            "1 h 2 min"
        ]
    );

    // Polish and German write a decimal comma.
    for language in ["pl", "de"] {
        let s = seeded(records.clone(), language);
        let text = row(&s.sync, 3).duration_text;
        assert!(text.contains("9,9"), "{language}: {text:?}");
        assert!(!text.contains("9.9"), "{language}: {text:?}");
    }
}

#[test]
fn run_details_phases_stats_errors_and_conflicts() {
    let s = seeded(all_outcomes(), "en");

    let d = s.sync.run_details(3).expect("details #3");
    assert_eq!(d.row.number, 3);
    let ids: Vec<&str> = d.phases.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(ids, vec!["connect", "list-remote", "transfer"]);
    assert_eq!(d.phases[0].text, "Connecting to the server");
    assert!(
        (d.phases[0].share - 0.2).abs() < 1e-9,
        "{}",
        d.phases[0].share
    );
    assert!(d.phases[0].detail_text.is_empty());
    assert_eq!(d.phases[1].detail_text, "7 folder(s) · 2.0 kB");
    assert_eq!(d.phases[1].items, 7);
    assert_eq!(d.phases[2].share, 1.0, "share is clamped");
    assert_eq!(d.phases[2].detail_text, "0 file(s) checked");
    assert_eq!(d.phases[2].duration_text, "3 min 20 s");

    assert_eq!(d.stats.requests, 4);
    assert_eq!(d.stats.requests_text, "4 (GET 3, PROPFIND 1)");
    assert_eq!(d.stats.average_text, "0.3 s");
    assert_eq!(d.stats.bytes_text, "↑ 1.5 kB · ↓ 0 bytes");
    assert_eq!(d.stats.protocol, "h2");
    assert!(d.stats.stall_text.is_empty(), "under 5 s is no stall");
    assert_eq!(d.stats.slowest.len(), 1);
    assert_eq!(d.stats.slowest[0].title, "the notebook folder");
    assert_eq!(d.stats.slowest[0].status, 207);
    assert_eq!(d.stats.slowest[0].ms_text, "0.9 s");
    assert_eq!(d.counts.uploaded, 2);
    assert_eq!(d.counts.deleted_remote, 2);
    assert_eq!(d.counts.files_moved, 2);
    assert!(d.errors.is_empty());
    assert_eq!(d.more_errors, 0);
    assert!(d.from_ms < d.to_ms);

    let d = s.sync.run_details(4).expect("details #4");
    assert_eq!(d.errors.len(), 1);
    assert_eq!(d.errors[0].title, "Żółw ąćęłńóśźż");
    assert_eq!(d.errors[0].code, "forbidden");
    assert!(
        !d.errors[0].message.contains("tajne-hasło"),
        "{}",
        d.errors[0].message
    );
    assert_eq!(d.more_errors, 2, "3 file errors, 1 kept");
    assert_eq!(d.stats.stall_text, "5.0 s");
    assert!(d.stats.average_text.is_empty(), "no requests, no average");
    assert_eq!(d.stats.requests_text, "0");

    let d = s.sync.run_details(5).expect("details #5");
    let titles: Vec<&str> = d.conflicts.iter().map(|c| c.title.as_str()).collect();
    assert_eq!(titles, vec!["Środa", "Łąka"]);
    assert_eq!(d.counts.conflicts, 2);

    let d = s.sync.run_details(10).expect("details #10");
    assert_eq!(d.phases[0].share, 0.0, "a zero-length run divides nothing");

    let d = s.sync.run_details(9).expect("details #9");
    assert_eq!(d.error_message, "Host unreachable");

    // A folded quiet row: details span from its first run.
    let quiet = s.sync.run_details(2).expect("details #2");
    let single = s.sync.run_details(3).expect("details #3");
    assert!(quiet.to_ms - quiet.from_ms > 5 * 60 * 1000 - 1);
    assert!(single.to_ms - single.from_ms < 10_000);

    // A number not in the history.
    assert!(s.sync.run_details(1).is_none(), "#1 was folded into #2");
    assert!(s.sync.run_details(999).is_none());
    assert!(s.sync.run_details(-1).is_none());
    assert!(s.sync.run_details_text(999).is_empty());
}

#[test]
fn run_details_text_is_a_complete_plain_copy() {
    let s = seeded(all_outcomes(), "en");
    let text = s.sync.run_details_text(3);
    for part in [
        "Sync #3",
        "by hand",
        "Result: Synced",
        "Duration: 1 min 5 s",
        "Sent 2 · downloaded 3 · merged 1 · deleted 1 here, 2 on the server · conflicts 0 · errors 0",
        "Folders: 1 new, 1 deleted, 1 moved on the server, 1 moved here",
        "Files: 2 moved on the server",
        "  Connecting to the server: 13 s",
        "  Checking files on the server: 0.4 s (7 folder(s) · 2.0 kB)",
        "Requests: 4 (GET 3, PROPFIND 1), average 0.3 s, ↑ 1.5 kB · ↓ 0 bytes h2",
        "  PROPFIND the notebook folder → 207 · 0.9 s",
    ] {
        assert!(text.contains(part), "missing {part:?} in:\n{text}");
    }
    assert!(!text.contains("Code:"), "an ok run has no code:\n{text}");

    let text = s.sync.run_details_text(4);
    assert!(text.contains("Code: files"), "{text}");
    assert!(text.contains("  ✕ Notatki/Żółw ąćęłńóśźż.md: "), "{text}");
    assert!(!text.contains("tajne-hasło"), "{text}");
    assert!(!text.contains("Folders:"), "{text}");

    let text = s.sync.run_details_text(5);
    assert!(text.contains("  ⇄ Dziennik/Środa.md"), "{text}");
    assert!(text.contains("  ⇄ Łąka.md"), "{text}");

    let text = s.sync.run_details_text(9);
    assert!(text.contains("Details: Host unreachable"), "{text}");
    assert!(text.contains("Code: network"), "{text}");
}

#[test]
fn device_folder_wording_replaces_the_server_wording() {
    let s = seeded(all_outcomes(), "en");
    s.sync
        .set_folder_opener(Some(mem_folder_opener(s.fs.clone())));
    s.fs.mkdir_p("/karta/Notatki ąę");
    s.sync.set_device_folder(DeviceFolderSettings {
        address: "/karta/Notatki ąę".to_owned(),
        name: "Karta „Żółw”".to_owned(),
    });
    assert!(s.sync.uses_device_folder());

    assert_eq!(row(&s.sync, 12).outcome_text, "Failed: the folder is gone");
    assert!(
        row(&s.sync, 12).error_text.contains("Karta „Żółw”"),
        "{:?}",
        row(&s.sync, 12).error_text
    );
    let text = s.sync.run_details_text(3);
    assert!(text.contains("1 moved in the folder"), "{text}");
    assert!(text.contains("Files: 2 moved in the folder"), "{text}");
    assert!(text.contains("  Opening the folder: 13 s"), "{text}");
    assert!(text.contains("  Checking files in the folder: "), "{text}");
    assert_eq!(
        s.sync.folder_counts_text(0, 0, 3, 0),
        "Folders: 3 moved in the folder"
    );
    assert_eq!(s.sync.file_moves_text(0, 0), "");
    assert_eq!(s.sync.folder_counts_text(0, 0, 0, 0), "");
    assert_eq!(
        s.sync.file_moves_text(1, 2),
        "Files: 1 moved in the folder, 2 moved here"
    );
}

#[test]
fn history_lines_respect_max_and_append_the_code() {
    let s = seeded(all_outcomes(), "en");
    assert!(s.sync.history_lines(0).is_empty());
    let lines = s.sync.history_lines(3);
    assert_eq!(lines.len(), 3);
    assert_eq!(
        lines[0],
        "#12 2026-11-08 09:00 · by hand · Failed: folder not found · 1.5 s · not-found"
    );
    assert!(lines[1].ends_with(" · kod-własny-ź"), "{}", lines[1]);
    assert!(
        lines[2].starts_with("#10 ") && !lines[2].ends_with(" · "),
        "{}",
        lines[2]
    );
    assert_eq!(s.sync.history_lines(usize::MAX).len(), 11);
}

#[test]
fn history_keeps_the_newest_runs_up_to_its_capacity() {
    let records = (1..=25)
        .map(|n| {
            let mut r = record(n, SyncOutcome::Failed);
            r.error_code = "network".to_owned();
            r
        })
        .collect();
    let s = seeded(records, "en");
    let numbers: Vec<i32> = s.sync.history().iter().map(|r| r.number).collect();
    assert_eq!(numbers, (6..=25).rev().collect::<Vec<_>>());
}

#[test]
fn a_malformed_history_file_starts_an_empty_history() {
    for junk in [
        "{nie jest JSON-em ąę",
        r#"{"runs": "żółw"}"#,
        r#"{"runs": [42, null, "ź"]}"#,
        "",
    ] {
        let rt = TestRuntime::new();
        let platform = TestPlatform::new();
        let fs = MemFs::new();
        fs.mkdir_p(STATE);
        fs.write_file(&format!("{STATE}/sync-history.json"), junk.as_bytes(), None);
        let (vault, store) = open_vault(&fs, VAULT, STATE, rt.wall_ms());
        let sync = make_sync(&rt, &platform, "en");
        sync.attach(vault, store);
        assert!(sync.history().is_empty(), "{junk:?}");
        assert!(sync.last_run().is_none(), "{junk:?}");
        assert!(sync.history_lines(5).is_empty(), "{junk:?}");
        assert!(sync.run_details(1).is_none(), "{junk:?}");
    }
}

#[test]
fn clear_history_emits_only_when_something_was_cleared() {
    let s = seeded(all_outcomes(), "en");
    let _ = s.sync.take_events();
    s.sync.clear_history();
    assert!(s.sync.history().is_empty());
    assert!(s.sync.last_run().is_none());
    let events = s.sync.take_events();
    assert_eq!(
        events
            .iter()
            .filter(|e| **e == SyncEvent::HistoryChanged)
            .count(),
        1,
        "{events:?}"
    );
    s.sync.clear_history();
    assert!(!s.sync.take_events().contains(&SyncEvent::HistoryChanged));
}

/// Regression: `clear_history` only scheduled the history store's debounced save, which nothing
/// runs, so the file kept every run until the store was dropped: a second session (or the next
/// one after a killed process) showed the cleared runs again.
#[test]
fn cleared_history_is_written_at_once() {
    let s = seeded(all_outcomes(), "en");
    s.sync.clear_history();
    // The first session is still alive: nothing has dropped its store.
    let platform = TestPlatform::new();
    let again = make_sync(&s.rt, &platform, "en");
    again.attach(Rc::clone(&s.vault), Rc::clone(&s.store));
    assert!(again.history().is_empty(), "{:?}", again.history_lines(3));
    let file =
        s.fs.file(&format!("{STATE}/sync-history.json"))
            .expect("history file");
    let file = String::from_utf8(file).expect("UTF-8");
    assert!(!file.contains("Żółw"), "{file}");
}

#[test]
fn an_unattached_controller_has_no_history_and_cancel_is_a_no_op() {
    let rt = TestRuntime::new();
    let platform = TestPlatform::new();
    let sync = make_sync(&rt, &platform, "en");
    assert!(sync.history().is_empty());
    assert!(sync.last_run().is_none());
    assert!(sync.run_details(1).is_none());
    assert!(sync.run_details_text(1).is_empty());
    assert!(sync.history_lines(10).is_empty());
    sync.clear_history();
    sync.cancel_sync();
    sync.sync_now();
    rt.advance_ms(60_000);
    assert!(sync.history().is_empty());
    assert!(!sync.take_events().contains(&SyncEvent::HistoryChanged));
}

// -------------------------------------------------------------------------------------------------
// Live runs

struct Live {
    rt: Rc<TestRuntime>,
    server: Rc<FakeWebDavServer>,
    _platform: Rc<TestPlatform>,
    vault: Rc<RefCell<Vault>>,
    store: Rc<RefCell<LocalStore>>,
    sync: WorkspaceSync,
}

fn live() -> Live {
    let rt = TestRuntime::new();
    let platform = TestPlatform::new();
    let server = FakeWebDavServer::new(&rt);
    server.mkdir("Brulion ąę");
    server.put_text("Brulion ąę/Żółw.md", "Pełznie.\n");
    let fs = MemFs::new();
    let (vault, store) = open_vault(&fs, VAULT, STATE, rt.wall_ms());
    let sync = make_sync(&rt, &platform, "en");
    sync.set_transport(Some(server.as_transport()));
    sync.attach(Rc::clone(&vault), Rc::clone(&store));
    sync.set_nextcloud(nc_settings("Brulion ąę"));
    Live {
        rt,
        server,
        _platform: platform,
        vault,
        store,
        sync,
    }
}

fn wait_idle(l: &Live) {
    assert!(
        l.rt.run_until(|| l.sync.state() != "syncing"),
        "still syncing"
    );
}

/// Starts a run and waits until it is in the history (a new row, or one more folded repeat).
fn run_once(l: &Live) {
    let key = |s: &WorkspaceSync| s.last_run().map(|r| (r.number, r.repeats));
    let before = key(&l.sync);
    l.sync.sync_now();
    assert!(
        l.rt.run_until(|| l.sync.state() != "syncing" && key(&l.sync) != before),
        "the run did not finish (state={})",
        l.sync.state()
    );
}

fn outcomes(sync: &WorkspaceSync) -> Vec<(i32, String)> {
    sync.history()
        .into_iter()
        .map(|r| (r.number, r.outcome))
        .collect()
}

#[test]
fn cancel_while_idle_changes_nothing() {
    let l = live();
    run_once(&l);
    let before = outcomes(&l.sync);
    assert_eq!(before, vec![(1, "ok".to_owned())]);
    let _ = l.sync.take_events();

    l.sync.cancel_sync();
    l.sync.cancel_sync();
    l.rt.advance_ms(60_000);
    assert_eq!(outcomes(&l.sync), before);
    assert_eq!(l.sync.state(), "idle");
    assert!(!l.sync.take_events().contains(&SyncEvent::HistoryChanged));
}

#[test]
fn cancelled_run_is_recorded_and_the_next_run_recovers() {
    let l = live();
    l.server.set_latency("GET", 10);
    l.sync.sync_now();
    assert!(l.rt.run_until_no_timers(|| l.sync.state() == "syncing"));
    l.sync.cancel_sync();
    // Cancelling twice is the same as once.
    l.sync.cancel_sync();
    wait_idle(&l);
    assert_eq!(outcomes(&l.sync), vec![(1, "cancelled".to_owned())]);
    let cancelled = l.sync.last_run().expect("cancelled run");
    assert_eq!(cancelled.tone, "info");
    assert!(!cancelled.needs_user);
    assert!(l.sync.last_error().is_empty());

    run_once(&l);
    assert_eq!(
        outcomes(&l.sync),
        vec![(2, "ok".to_owned()), (1, "cancelled".to_owned())]
    );
    assert_eq!(
        l.vault.borrow_mut().read_text("Żółw.md").as_deref(),
        Some("Pełznie.\n")
    );
    let d = l.sync.run_details(2).expect("details #2");
    assert_eq!(d.counts.downloaded, 1);
}

#[test]
fn sync_now_during_a_run_does_not_start_an_overlapping_run() {
    let l = live();
    l.server.set_latency("GET", 10);
    l.sync.sync_now();
    assert!(l.rt.run_until_no_timers(|| l.sync.state() == "syncing"));
    l.sync.sync_now();
    run_once(&l);
    // Let anything queued behind the run finish as well.
    l.rt.advance_ms(600_000);
    wait_idle(&l);
    let rows = outcomes(&l.sync);
    assert!(!rows.is_empty());
    // Numbers are unique and strictly decreasing (newest first): no two runs share a number.
    for pair in rows.windows(2) {
        assert!(pair[0].0 > pair[1].0, "{rows:?}");
    }
    // The first run completed (it was not replaced by the later requests).
    let first = l.sync.run_details(1).expect("run #1");
    assert_eq!(first.row.outcome, "ok", "{rows:?}");
    assert_eq!(first.counts.downloaded, 1, "{rows:?}");
    // At most one follow-up run for any number of requests made during the first.
    assert!(rows.len() <= 2, "{rows:?}");
}

#[test]
fn failure_then_recovery_keeps_both_runs_in_order() {
    let l = live();
    l.server
        .add_hook(Rc::new(|_req, _rel| Some(common::status(503))));
    run_once(&l);
    let failed = l.sync.last_run().expect("failed run");
    assert_eq!(failed.number, 1);
    assert_eq!(failed.outcome, "failed");
    assert!(!failed.error_code.is_empty());
    assert!(failed.outcome_text.starts_with("Failed: "), "{failed:?}");
    assert_eq!(l.sync.state(), "error");

    l.server.clear_hooks();
    run_once(&l);
    let rows = outcomes(&l.sync);
    assert_eq!(
        rows.first(),
        Some(&(rows[0].0, "ok".to_owned())),
        "{rows:?}"
    );
    assert!(rows.contains(&(1, "failed".to_owned())), "{rows:?}");
    assert_eq!(l.sync.state(), "idle");
    assert!(l.sync.last_error().is_empty());

    // The history file survives a new session with the same runs.
    let platform = TestPlatform::new();
    let again = make_sync(&l.rt, &platform, "en");
    again.attach(Rc::clone(&l.vault), Rc::clone(&l.store));
    assert_eq!(outcomes(&again), rows);
}

#[test]
fn every_finished_run_emits_history_changed() {
    let l = live();
    let _ = l.sync.take_events();
    for expected in 1..=3 {
        run_once(&l);
        let events = l.sync.take_events();
        assert!(
            events.contains(&SyncEvent::HistoryChanged),
            "run {expected}: {events:?}"
        );
    }
    // Run 1 downloaded; runs 2 and 3 were quiet and folded into one row.
    let rows = l.sync.history();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].number, 3);
    assert_eq!(rows[0].repeats, 2);
    assert!(rows[0].quiet);
    assert_eq!(rows[0].outcome_text, "No changes ×2");
}

#[test]
fn byte_counts_use_traditional_units_and_the_locale() {
    let cases: [(i64, i64, &str); 6] = [
        (-1, 1023, "↑ 0 bytes · ↓ 1023 bytes"),
        (1024, 1_048_575, "↑ 1.0 kB · ↓ 1024.0 kB"),
        (1_048_576, 5_368_709_120, "↑ 1.0 MB · ↓ 5.0 GB"),
        (1_099_511_627_776, 0, "↑ 1.0 TB · ↓ 0 bytes"),
        (1_125_899_906_842_624, 0, "↑ 1.0 PB · ↓ 0 bytes"),
        (i64::MAX, 0, "↑ 8.0 EB · ↓ 0 bytes"),
    ];
    let records = cases
        .iter()
        .enumerate()
        .map(|(i, (sent, received, _))| {
            let mut r = record(i as i32 + 1, SyncOutcome::Failed);
            r.error_code = "network".to_owned();
            r.stats.bytes_sent = *sent;
            r.stats.bytes_received = *received;
            r
        })
        .collect::<Vec<_>>();
    let s = seeded(records.clone(), "en");
    for (i, (_, _, text)) in cases.iter().enumerate() {
        let d = s.sync.run_details(i as i32 + 1).expect("details");
        assert_eq!(d.stats.bytes_text, *text, "case {i}");
    }
    let s = seeded(records, "pl");
    let d = s.sync.run_details(3).expect("details");
    assert!(d.stats.bytes_text.contains("1,0"), "{}", d.stats.bytes_text);
    assert!(d.stats.bytes_text.contains("5,0"), "{}", d.stats.bytes_text);
}
