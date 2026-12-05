//! tst_sync_engine: the SyncEngine with one device — decision table, path classification,
//! transfers, deletions, preconditions, cancellation, guards, servers without ETags, binary
//! files, the vault config. (The C++ test runs the WebDAV client over the fake server; here the
//! client is the in-memory one of `common::engine`, hooks answer at its level.)

mod common;

use std::cell::RefCell;
use std::rc::Rc;

use brulion_qtjson::{Object, Value};
use brulion_sync::*;
use brulion_vault::fs::VaultClock;
use brulion_vault::{ChangeSource, ChangeType, VaultChange};
use common::engine::*;

fn short_changes(changes: &[VaultChange]) -> Vec<String> {
    let mut out: Vec<String> = changes
        .iter()
        .map(|c| {
            let kind = match c.kind {
                ChangeType::Created => "create",
                ChangeType::Modified => "modify",
                ChangeType::Deleted => "delete",
                ChangeType::Renamed => "rename",
            };
            let source = match c.source {
                ChangeSource::Sync => "sync",
                ChangeSource::User => "user",
                _ => "other",
            };
            format!("{kind}:{}:{source}", c.path)
        })
        .collect();
    out.sort();
    out
}

fn keys(map: &std::collections::BTreeMap<String, String>) -> Vec<String> {
    map.keys().cloned().collect()
}

fn setup() -> (Rc<EventLoop>, TestClock, Rc<MemServer>) {
    let el = EventLoop::new();
    let clock = TestClock::default();
    let server = MemServer::new(&el, &clock);
    (el, clock, server)
}

fn fail(method: &'static str, suffix: &'static str, status: i32) -> Hook {
    Box::new(move |m, p| (m == method && p.ends_with(suffix)).then(|| status_error(m, status)))
}

// --- pure helpers ------------------------------------------------------------------------------

#[test]
fn plan_sync_table() {
    use SyncPlan::*;
    let rows = [
        (true, false, false, true, false, Upload),
        (false, true, false, false, true, Download),
        (true, true, false, true, true, Reconcile),
        (false, false, false, false, false, Forget),
        (true, true, true, false, false, Noop),
        (true, true, true, true, false, Upload),
        (true, true, true, false, true, Download),
        (true, true, true, true, true, Reconcile),
        (true, false, true, false, false, DeleteLocal),
        (true, false, true, true, false, Upload),
        (false, true, true, false, false, DeleteRemote),
        (false, true, true, false, true, Download),
        (false, false, true, false, false, Forget),
    ];
    for (local, remote, known, local_changed, remote_changed, plan) in rows {
        let facts = SyncFacts {
            local,
            remote,
            known,
            local_changed,
            remote_changed,
        };
        assert_eq!(plan_sync(&facts), plan, "{facts:?}");
    }
}

#[test]
fn is_sync_text_path_cases() {
    for p in [
        "a.md", "b/C.MD", "x.txt", "d.json", "e.csv", "f.canvas", "g.css", "h.ics", "i.opml", "j.html",
        "k.svg", "l.markdown", "Zażółć.md",
    ] {
        assert!(is_sync_text_path(p), "{p}");
    }
    for p in ["a.png", "b.pdf", "README", ".md", "x.md.png", "dir.md/plik"] {
        assert!(!is_sync_text_path(p), "{p}");
    }
}

#[test]
fn is_syncable_path_cases() {
    for p in [
        "Strona.md",
        "Strona.sync-conflict-20261014-101010-ABCDEFG.md",
        ".brulion/config.json",
        ".brulion/comments",
        ".brulion/comments/20261129-101200-ania-k3f9.md",
        "Notatki/Łódź.md",
        "Import/Logseq/pages/Strona.md",
        "Projekty/Node_Modules.md",
        "assets/zdjęcie.png",
    ] {
        assert!(is_syncable_path(p), "{p}");
    }
    for p in [
        ".trash/a.md",
        ".obsidian/app.json",
        ".git/HEAD",
        "logseq/config.edn",
        ".brulion/cache.json",
        ".brulion/comments/a.txt",
        ".brulion/comments/x/a.md",
        "~syncthing~a.md.tmp",
        "a/.brulion-tmp-1",
        "",
        "x.md.part",
        "Dziennik/.brulion-tmp-0123456789abcdef",
        ".brulion-tmp-3f2504e0-4f89-41d3-9a0c-0305e82c3301",
        ".BRULION-TMP-0123456789abcdef",
        ".GIT/hooks/pre-commit",
        ".Obsidian/plugins/x/main.js",
        ".Brulion/config.json",
        ".Stignore",
        ".TRASH/a.md",
    ] {
        assert!(!is_syncable_path(p), "{p}");
    }
}

#[test]
fn decode_sync_text_cases() {
    assert_eq!(
        decode_sync_text("Zażółć gęślą jaźń 😀".as_bytes()).as_deref(),
        Some("Zażółć gęślą jaźń 😀")
    );
    assert_eq!(decode_sync_text(b"\xef\xbb\xbfa").as_deref(), Some("a"));
    assert_eq!(decode_sync_text(b"").as_deref(), Some(""));
    assert!(decode_sync_text(b"\x5a\x61\xbf\xf3").is_none());
    assert!(decode_sync_text(b"\xed\xa0\x80").is_none());
    assert_eq!(decode_sync_text("\u{fffd}".as_bytes()).as_deref(), Some("\u{fffd}"));
}

#[test]
fn group_by_case_cases() {
    let set = |s: &'static [&'static str]| move |p: &str| s.contains(&p);
    let paths = |s: &[&str]| s.iter().map(|x| (*x).to_owned()).collect::<Vec<_>>();
    assert_eq!(
        group_by_case(
            &paths(&["B.md", "Notatka.md", "a.md", "notatka.md"]),
            &set(&["Notatka.md", "a.md"]),
            &set(&["notatka.md", "a.md", "B.md"])
        ),
        vec![paths(&["B.md"]), paths(&["Notatka.md", "notatka.md"]), paths(&["a.md"])]
    );
    assert_eq!(
        group_by_case(
            &paths(&["Notatka.md", "notatka.md"]),
            &set(&["notatka.md"]),
            &set(&["Notatka.md"])
        ),
        vec![paths(&["notatka.md", "Notatka.md"])]
    );
    assert_eq!(
        group_by_case(&paths(&["Łódź.md", "łódź.md"]), &set(&[]), &set(&[])),
        vec![paths(&["Łódź.md", "łódź.md"])]
    );
    assert!(group_by_case(&[], &set(&[]), &set(&[])).is_empty());
}

#[test]
fn remote_version_prefers_the_etag() {
    let e = |etag: &str| RemoteEntry {
        path: "a".into(),
        etag: etag.into(),
        mtime: 1,
        size: 2,
        ..RemoteEntry::default()
    };
    assert_eq!(remote_version(&e("abc")), "abc");
    assert_eq!(remote_version(&e("")), "m1-s2");
}

#[test]
fn file_state_json_round_trip() {
    let mut state = SyncFileState {
        local_hash: "h".into(),
        remote_etag: "e1".into(),
        size: 12,
        mtime: Some(1_760_000_000_123),
        synced_at: 1_760_000_001_000,
        ..SyncFileState::default()
    };
    assert_eq!(SyncFileState::from_json(&state.to_json()), Some(state.clone()));
    state.mtime = None;
    assert_eq!(SyncFileState::from_json(&state.to_json()), Some(state.clone()));
    let mut bad = Object::new();
    bad.insert("localHash", Value::Integer(1));
    assert!(SyncFileState::from_json(&bad).is_none());
    assert!(SyncFileState::from_json(&Object::new()).is_none());
    assert!(!state.to_json().contains_key("remoteId"));
    state.remote_id = "00000042ocabc".into();
    assert_eq!(state.to_json().value("remoteId").to_qstring(), "00000042ocabc");
    assert_eq!(SyncFileState::from_json(&state.to_json()), Some(state.clone()));
    let mut old = Object::new();
    old.insert("localHash", Value::String("h".into()));
    old.insert("remoteEtag", Value::String("e1".into()));
    old.insert("size", Value::Integer(12));
    old.insert("syncedAt", Value::Integer(1));
    assert!(SyncFileState::from_json(&old).unwrap().remote_id.is_empty());
    let mut odd = old.clone();
    odd.insert("remoteId", Value::Integer(42));
    assert!(SyncFileState::from_json(&odd).unwrap().remote_id.is_empty());
    assert!(!state.to_json().contains_key("checkedAt"));
    assert_eq!(SyncFileState::from_json(&old).unwrap().checked_at, 0);
    state.mtime = Some(1_760_000_000_123);
    assert!(!state.settled());
    state.checked_at = state.mtime.unwrap() + SyncFileState::SETTLED_AFTER_MS - 1;
    assert!(!state.settled());
    state.checked_at = state.mtime.unwrap() + SyncFileState::SETTLED_AFTER_MS;
    assert!(state.settled());
    assert_eq!(SyncFileState::from_json(&state.to_json()), Some(state.clone()));
    state.mtime = None;
    assert!(!state.settled());
    state.mtime = Some(i64::MIN);
    state.checked_at = i64::MIN;
    assert!(!state.settled());
    state.checked_at = i64::MAX;
    state.mtime = Some(i64::MAX);
    assert!(!state.settled());
}

#[test]
fn action_names() {
    for (action, name, folder) in [
        (SyncAction::Upload, "upload", false),
        (SyncAction::MoveRemote, "move-remote", true),
        (SyncAction::MoveLocal, "move-local", true),
        (SyncAction::MoveFileRemote, "file-move-remote", false),
        (SyncAction::MoveFileLocal, "file-move-local", false),
    ] {
        assert_eq!(sync_action_name(action), name);
        assert_eq!(is_folder_action(action), folder);
    }
}

// --- one device ----------------------------------------------------------------------------------

#[test]
fn first_sync_creates_the_base_and_uploads_syncable_files() {
    let (_el, clock, server) = setup();
    let png: &[u8] = b"\x89PNG\x00\x01\x02\xff";
    let a = Device::with(
        &server,
        "laptop",
        &[
            ("Strona.md", b"# Strona\n"),
            ("journals/2026-10-14.md", b"- kawa\n"),
            ("Zażółć gęślą jaźń.md", "ąćęłńóśźż\n".as_bytes()),
            ("assets/zdjęcie.png", png),
            (".brulion/config.json", b"{\n  \"journalsFolder\": \"journals\"\n}\n"),
            (".brulion/cache.json", b"{}"),
            (".trash/stare.md", "usunięte".as_bytes()),
            (".obsidian/app.json", b"{}"),
            ("~syncthing~Strona.md.tmp", b"tmp"),
        ],
        "Dokumenty/Notatki",
        true,
    );
    let r = a.sync();
    assert_eq!(counts(&r), c(5, 0, 0, 0, 0, 0, 0));
    assert!(!r.failed());
    assert_eq!(
        keys(&server.files("Dokumenty/Notatki")),
        vec![
            ".brulion/config.json",
            "Strona.md",
            "Zażółć gęślą jaźń.md",
            "assets/zdjęcie.png",
            "journals/2026-10-14.md"
        ]
    );
    assert_eq!(
        server.text("Dokumenty/Notatki/Zażółć gęślą jaźń.md").as_deref(),
        Some("ąćęłńóśźż\n")
    );
    assert_eq!(
        server.bytes("Dokumenty/Notatki/assets/zdjęcie.png").as_deref(),
        Some(png)
    );
    assert_eq!(r.started, Some(clock.now().local));
    assert_eq!(r.finished, Some(clock.now().local));
    assert!(r.changes.iter().all(|c| c.action == SyncAction::Upload));
    assert!(server.requests("PUT").iter().all(|p| p.if_none_match));
}

#[test]
fn second_sync_without_changes_transfers_nothing() {
    let (_el, _clock, server) = setup();
    let a = Device::new(&server, "laptop", &[("a.md", b"x\n"), ("b.png", b"\x01\x02\x03")]);
    a.sync();
    server.clear_log();
    assert_eq!(counts(&a.sync()), Counts::default());
    assert!(server.requests("").iter().all(|r| r.method == "PROPFIND"));
}

#[test]
fn uploads_local_edits_with_if_match() {
    let (_el, _clock, server) = setup();
    let a = Device::new(&server, "laptop", &[("a.md", b"v1\n")]);
    a.sync();
    let etag = server.etag("Notatki/a.md");
    assert!(a.write("a.md", "v2\n"));
    assert_eq!(counts(&a.sync()), c(1, 0, 0, 0, 0, 0, 0));
    assert_eq!(server.text("Notatki/a.md").as_deref(), Some("v2\n"));
    assert_eq!(server.requests("PUT").last().unwrap().if_match, etag);
}

#[test]
fn downloads_remote_edits_and_new_files() {
    let (_el, _clock, server) = setup();
    let a = Device::new(&server, "laptop", &[("a.md", b"v1\n")]);
    a.sync();
    server.put_text("Notatki/a.md", "v2 z serwera\n");
    server.put_text("Notatki/nowy/plik ż.md", "nowy\n");
    a.changes.borrow_mut().clear();
    assert_eq!(counts(&a.sync()), c(0, 2, 0, 0, 0, 0, 0));
    assert_eq!(a.read("a.md"), "v2 z serwera\n");
    assert_eq!(a.read("nowy/plik ż.md"), "nowy\n");
    assert_eq!(
        short_changes(&a.changes.borrow()),
        vec!["create:nowy/plik ż.md:sync", "modify:a.md:sync"]
    );
}

#[test]
fn etag_change_without_content_change_does_not_rewrite() {
    let (_el, _clock, server) = setup();
    let a = Device::new(&server, "laptop", &[("a.md", b"v1\n")]);
    a.sync();
    server.touch_etag("Notatki/a.md");
    a.changes.borrow_mut().clear();
    assert_eq!(counts(&a.sync()), Counts::default());
    assert!(a.changes.borrow().is_empty());
    assert_eq!(a.engine.state_of("a.md").unwrap().remote_etag, server.etag("Notatki/a.md"));
    let gets = server.requests("GET").len();
    a.sync();
    assert_eq!(server.requests("GET").len(), gets);
}

#[test]
fn propagates_deletions_both_ways() {
    let (_el, _clock, server) = setup();
    let a = Device::new(&server, "laptop", &[("a.md", b"a\n"), ("b.md", b"b\n"), ("c.md", b"c\n")]);
    a.sync();
    assert!(a.remove("a.md"));
    server.remove("Notatki/b.md");
    let r = a.sync();
    assert_eq!(counts(&r), c(0, 0, 1, 1, 0, 0, 0));
    assert_eq!(server.files(FOLDER), map(&[("c.md", "c\n")]));
    assert_eq!(a.files(), map(&[("c.md", "c\n")]));
    assert_eq!(a.trash(), vec![".trash/a.md", ".trash/b.md"]);
    assert!(a.engine.state_of("a.md").is_none());
    assert!(a.engine.state_of("b.md").is_none());
    assert!(a.engine.merge_base_of("b.md").is_none());
}

#[test]
fn drops_the_state_of_files_deleted_on_both_sides() {
    let (_el, _clock, server) = setup();
    let a = Device::new(&server, "laptop", &[("a.md", b"a\n"), ("b.md", b"b\n")]);
    a.sync();
    assert!(a.remove("a.md"));
    server.remove("Notatki/a.md");
    assert_eq!(counts(&a.sync()), Counts::default());
    assert_eq!(a.store.borrow().keys(&state_key("")), vec![state_key("b.md")]);
}

#[test]
fn stores_merge_bases_for_text_files_only() {
    let (_el, clock, server) = setup();
    let a = Device::new(&server, "laptop", &[("a.md", b"tekst\n"), ("b.png", b"\x01")]);
    a.sync();
    assert_eq!(a.engine.merge_base_of("a.md").as_deref(), Some("tekst\n"));
    assert!(a.engine.merge_base_of("b.png").is_none());
    let state = a.engine.state_of("a.md").unwrap();
    assert_eq!(state.remote_etag, server.etag("Notatki/a.md"));
    assert_eq!(state.size, 6);
    assert_eq!(state.synced_at, clock.now_ms());
    assert!(state.mtime.is_some());
}

#[test]
fn large_text_files_keep_no_merge_base() {
    let (_el, _clock, server) = setup();
    let big = vec![b'x'; 64];
    let a = Device::new(&server, "laptop", &[("duży.md", &big), ("mały.md", b"ok\n")]);
    a.engine.set_max_base_size(32);
    a.sync();
    assert!(a.engine.merge_base_of("duży.md").is_none());
    assert!(a.engine.state_of("duży.md").is_some());
    assert_eq!(a.engine.merge_base_of("mały.md").as_deref(), Some("ok\n"));
}

#[test]
fn runs_only_one_sync_at_a_time() {
    let (el, _clock, server) = setup();
    let a = Device::new(&server, "laptop", &[("a.md", b"x")]);
    let started = Rc::new(RefCell::new(0));
    let finished = Rc::new(RefCell::new(Vec::new()));
    {
        let s = started.clone();
        a.engine.on_started(Box::new(move || *s.borrow_mut() += 1));
        let f = finished.clone();
        a.engine
            .on_finished(Box::new(move |r| f.borrow_mut().push(r.uploaded)));
    }
    let first = Rc::new(RefCell::new(None));
    let second = Rc::new(RefCell::new(None));
    let (f1, f2) = (first.clone(), second.clone());
    assert!(a.engine.sync(SyncRunOptions::default(), Some(Box::new(move |r| *f1.borrow_mut() = Some(r.uploaded)))));
    assert!(!a.engine.sync(SyncRunOptions::default(), Some(Box::new(move |r| *f2.borrow_mut() = Some(r.uploaded)))));
    assert!(a.engine.is_syncing());
    assert!(el.run_until(|| first.borrow().is_some() && second.borrow().is_some()));
    assert!(!a.engine.is_syncing());
    assert_eq!(*started.borrow(), 1);
    assert_eq!(*finished.borrow(), vec![1]);
    assert_eq!(*first.borrow(), Some(1));
    assert_eq!(*second.borrow(), Some(1));
    assert!(a.engine.sync(SyncRunOptions::default(), None));
    assert!(el.run_until(|| !a.engine.is_syncing()));
}

#[test]
fn a_failing_file_does_not_abort_the_others() {
    let (_el, _clock, server) = setup();
    let a = Device::new(&server, "laptop", &[("a.md", b"a"), ("zły.md", b"z"), ("c.md", b"c")]);
    server.add_hook(fail("PUT", "/zły.md", 500));
    let r = a.sync();
    assert_eq!(counts(&r), c(2, 0, 0, 0, 0, 0, 1));
    assert_eq!(r.errors[0].path, "zły.md");
    assert!(r.errors[0].message.contains("500"));
    assert!(!r.failed());
    server.clear_hooks();
    assert_eq!(counts(&a.sync()), c(1, 0, 0, 0, 0, 0, 0));
    assert_eq!(server.text("Notatki/zły.md").as_deref(), Some("z"));
}

#[test]
fn stops_on_authentication_failures() {
    let (_el, _clock, server) = setup();
    let a = Device::new(
        &server,
        "laptop",
        &[("a.md", b"a"), ("b.md", b"b"), ("c.md", b"c"), ("d.md", b"d"), ("e.md", b"e"), ("f.md", b"f")],
    );
    a.engine.set_concurrency(1);
    server.add_hook(Box::new(|m, _| (m == "PUT").then(|| status_error(m, 401))));
    let r = a.sync();
    assert!(r.failed());
    assert!(r.remote_error.is(WebDavErrorCode::Auth));
    assert_eq!(r.failure_code(), "auth");
    assert!(r.errors.is_empty());
    assert_eq!(server.requests("PUT").len(), 1);
}

#[test]
fn listing_failures_stop_the_run() {
    let (_el, _clock, server) = setup();
    let a = Device::new(&server, "laptop", &[("a.md", b"a")]);
    server.add_hook(Box::new(|m, _| Some(status_error(m, 503))));
    let r = a.sync();
    assert!(r.remote_error.is(WebDavErrorCode::Server));
    assert_eq!(r.uploaded, 0);
    assert!(!r.failure_message().is_empty());
}

#[test]
fn cancel_stops_between_files_and_the_next_sync_resumes() {
    let (_el, _clock, server) = setup();
    let files: Vec<(String, String)> = (0..6).map(|i| (format!("n{i}.md"), format!("notatka {i}\n"))).collect();
    let refs: Vec<(&str, &[u8])> = files.iter().map(|(p, t)| (p.as_str(), t.as_bytes())).collect();
    let a = Rc::new(Device::new(&server, "laptop", &refs));
    a.engine.set_concurrency(1);
    let weak = Rc::downgrade(&a);
    let options = SyncRunOptions {
        on_progress: Some(Rc::new(move |p: &SyncProgress| {
            if p.phase == ProgressPhase::Syncing
                && p.done == 2
                && let Some(a) = weak.upgrade()
            {
                a.engine.cancel();
            }
        })),
        ..SyncRunOptions::default()
    };
    let r = a.sync_with(options);
    assert!(r.cancelled);
    assert!(!r.failed());
    assert_eq!(keys(&server.files(FOLDER)), vec!["n0.md", "n1.md"]);
    assert!(!a.engine.is_syncing());
    assert_eq!(counts(&a.sync()), c(4, 0, 0, 0, 0, 0, 0));
}

#[test]
fn cancel_before_the_listing_arrives() {
    let (el, _clock, server) = setup();
    let a = Device::new(&server, "laptop", &[("a.md", b"a")]);
    let report = Rc::new(RefCell::new(None));
    let r = report.clone();
    a.engine.sync(SyncRunOptions::default(), Some(Box::new(move |rep| *r.borrow_mut() = Some(rep.clone()))));
    a.engine.cancel();
    assert!(el.run_until(|| report.borrow().is_some()));
    assert!(report.borrow().as_ref().unwrap().cancelled);
    assert!(server.requests("PUT").is_empty());
    assert_eq!(counts(&a.sync()), c(1, 0, 0, 0, 0, 0, 0));
}

#[test]
fn reports_progress() {
    let (_el, _clock, server) = setup();
    let a = Device::new(&server, "laptop", &[("a.md", b"a"), ("b.md", b"b")]);
    let events = Rc::new(RefCell::new(Vec::<SyncProgress>::new()));
    let spied = Rc::new(RefCell::new(0));
    {
        let s = spied.clone();
        a.engine.on_progress(Box::new(move |_| *s.borrow_mut() += 1));
    }
    let e = events.clone();
    a.sync_with(SyncRunOptions {
        on_progress: Some(Rc::new(move |p: &SyncProgress| e.borrow_mut().push(p.clone()))),
        ..SyncRunOptions::default()
    });
    use ProgressPhase as P;
    let phases: Vec<P> = events.borrow().iter().map(|p| p.phase).collect();
    assert_eq!(
        phases,
        vec![P::Connecting, P::Listing, P::ListingLocal, P::Comparing, P::Syncing, P::Syncing, P::Syncing, P::Saving, P::Done]
    );
    assert_eq!(*spied.borrow(), events.borrow().len());
}
