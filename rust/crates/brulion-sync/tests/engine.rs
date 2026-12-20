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
        "a.md",
        "b/C.MD",
        "x.txt",
        "d.json",
        "e.csv",
        "f.canvas",
        "g.css",
        "h.ics",
        "i.opml",
        "j.html",
        "k.svg",
        "l.markdown",
        "Zażółć.md",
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
        ".brulion/dictionary.txt",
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
        ".brulion/comments/.ukryty.md",
        ".brulion/comments/.brulion-tmp-0123456789abcdef.md",
        ".brulion/chats",
        ".brulion/chats/thread-1-żółw.json",
        ".brulion/chats/.thread.json.tmp",
        ".brulion/chats/nested/t.json",
        ".brulion/chats/readme.txt",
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
    assert_eq!(
        decode_sync_text("\u{fffd}".as_bytes()).as_deref(),
        Some("\u{fffd}")
    );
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
        vec![
            paths(&["B.md"]),
            paths(&["Notatka.md", "notatka.md"]),
            paths(&["a.md"])
        ]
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
    assert_eq!(
        SyncFileState::from_json(&state.to_json()),
        Some(state.clone())
    );
    state.mtime = None;
    assert_eq!(
        SyncFileState::from_json(&state.to_json()),
        Some(state.clone())
    );
    let mut bad = Object::new();
    bad.insert("localHash", Value::Integer(1));
    assert!(SyncFileState::from_json(&bad).is_none());
    assert!(SyncFileState::from_json(&Object::new()).is_none());
    assert!(!state.to_json().contains_key("remoteId"));
    state.remote_id = "00000042ocabc".into();
    assert_eq!(
        state.to_json().value("remoteId").to_qstring(),
        "00000042ocabc"
    );
    assert_eq!(
        SyncFileState::from_json(&state.to_json()),
        Some(state.clone())
    );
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
    assert_eq!(
        SyncFileState::from_json(&state.to_json()),
        Some(state.clone())
    );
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
            (
                ".brulion/config.json",
                b"{\n  \"journalsFolder\": \"journals\"\n}\n",
            ),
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
        server
            .text("Dokumenty/Notatki/Zażółć gęślą jaźń.md")
            .as_deref(),
        Some("ąćęłńóśźż\n")
    );
    assert_eq!(
        server
            .bytes("Dokumenty/Notatki/assets/zdjęcie.png")
            .as_deref(),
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
    let a = Device::new(
        &server,
        "laptop",
        &[("a.md", b"x\n"), ("b.png", b"\x01\x02\x03")],
    );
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
    assert_eq!(
        a.engine.state_of("a.md").unwrap().remote_etag,
        server.etag("Notatki/a.md")
    );
    let gets = server.requests("GET").len();
    a.sync();
    assert_eq!(server.requests("GET").len(), gets);
}

#[test]
fn propagates_deletions_both_ways() {
    let (_el, _clock, server) = setup();
    let a = Device::new(
        &server,
        "laptop",
        &[("a.md", b"a\n"), ("b.md", b"b\n"), ("c.md", b"c\n")],
    );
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
    assert_eq!(
        a.store.borrow().keys(&state_key("")),
        vec![state_key("b.md")]
    );
}

#[test]
fn stores_merge_bases_for_text_files_only() {
    let (_el, clock, server) = setup();
    let a = Device::new(
        &server,
        "laptop",
        &[("a.md", b"tekst\n"), ("b.png", b"\x01")],
    );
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
    let a = Device::new(
        &server,
        "laptop",
        &[("duży.md", &big), ("mały.md", b"ok\n")],
    );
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
    assert!(a.engine.sync(
        SyncRunOptions::default(),
        Some(Box::new(move |r| *f1.borrow_mut() = Some(r.uploaded)))
    ));
    assert!(!a.engine.sync(
        SyncRunOptions::default(),
        Some(Box::new(move |r| *f2.borrow_mut() = Some(r.uploaded)))
    ));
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
    let a = Device::new(
        &server,
        "laptop",
        &[("a.md", b"a"), ("zły.md", b"z"), ("c.md", b"c")],
    );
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
        &[
            ("a.md", b"a"),
            ("b.md", b"b"),
            ("c.md", b"c"),
            ("d.md", b"d"),
            ("e.md", b"e"),
            ("f.md", b"f"),
        ],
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
    let files: Vec<(String, String)> = (0..6)
        .map(|i| (format!("n{i}.md"), format!("notatka {i}\n")))
        .collect();
    let refs: Vec<(&str, &[u8])> = files
        .iter()
        .map(|(p, t)| (p.as_str(), t.as_bytes()))
        .collect();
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
    a.engine.sync(
        SyncRunOptions::default(),
        Some(Box::new(move |rep| *r.borrow_mut() = Some(rep.clone()))),
    );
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
        a.engine
            .on_progress(Box::new(move |_| *s.borrow_mut() += 1));
    }
    let e = events.clone();
    a.sync_with(SyncRunOptions {
        on_progress: Some(Rc::new(move |p: &SyncProgress| {
            e.borrow_mut().push(p.clone())
        })),
        ..SyncRunOptions::default()
    });
    use ProgressPhase as P;
    let phases: Vec<P> = events.borrow().iter().map(|p| p.phase).collect();
    assert_eq!(
        phases,
        vec![
            P::Connecting,
            P::Listing,
            P::ListingLocal,
            P::Comparing,
            P::Syncing,
            P::Syncing,
            P::Syncing,
            P::Saving,
            P::Done
        ]
    );
    assert_eq!(*spied.borrow(), events.borrow().len());
}

#[test]
fn reports_progress_details() {
    let (_el, _clock, server) = setup();
    let a = Device::new(&server, "laptop", &[("a.md", b"a"), ("b.md", b"b")]);
    let events = Rc::new(RefCell::new(Vec::<SyncProgress>::new()));
    let e = events.clone();
    a.sync_with(SyncRunOptions {
        on_progress: Some(Rc::new(move |p: &SyncProgress| {
            e.borrow_mut().push(p.clone())
        })),
        ..SyncRunOptions::default()
    });
    let events = events.borrow();
    let last = events.last().unwrap();
    assert_eq!(last.phase, ProgressPhase::Done);
    assert_eq!((last.done, last.total, last.changes), (2, 2, 2));
    assert_eq!(events[5].path, "a.md");
    assert_eq!(events[5].done, 1);
    for w in events.windows(2) {
        assert!(w[1].elapsed_ms >= w[0].elapsed_ms);
        assert!(w[1].bytes_done >= w[0].bytes_done);
    }
    assert!(last.bytes_done > 0);
}

#[test]
fn skips_files_that_are_too_large() {
    let (_el, _clock, server) = setup();
    let big = vec![0u8; 100];
    let a = Device::new(&server, "laptop", &[("mały.md", b"x"), ("duży.bin", &big)]);
    a.engine.set_max_file_size(50);
    server.put_file("Notatki/zdalny-duży.bin", &[b'z'; 80]);
    let r = a.sync();
    assert_eq!(r.skipped, vec!["duży.bin", "zdalny-duży.bin"]);
    assert_eq!(
        keys(&server.files(FOLDER)),
        vec!["mały.md", "zdalny-duży.bin"]
    );
    assert!(!a.files().contains_key("zdalny-duży.bin"));
}

/// A hook that runs `f` once on the first `method` to a path ending in `suffix`.
fn once(
    server: &Rc<MemServer>,
    method: &'static str,
    suffix: &'static str,
    f: impl Fn(&MemServer) + 'static,
) {
    let weak = Rc::downgrade(server);
    let done = std::cell::Cell::new(false);
    server.add_hook(Box::new(move |m, p| {
        if !done.get()
            && m == method
            && p.ends_with(suffix)
            && let Some(s) = weak.upgrade()
        {
            done.set(true);
            f(&s);
        }
        None
    }));
}

#[test]
fn merges_when_the_remote_changed_before_the_upload() {
    let (_el, _clock, server) = setup();
    let a = Device::new(&server, "laptop", &[("a.md", b"jeden\ndwa\ntrzy\n")]);
    a.sync();
    assert!(a.write("a.md", "JEDEN\ndwa\ntrzy\n"));
    once(&server, "PUT", "/a.md", |s| {
        s.put_text("Notatki/a.md", "jeden\ndwa\ntrzy\ncztery\n")
    });
    let r = a.sync();
    assert_eq!(counts(&r), c(0, 0, 0, 0, 1, 0, 0));
    assert_eq!(r.stats.precondition_retries, 1);
    assert_eq!(
        server.text("Notatki/a.md").as_deref(),
        Some("JEDEN\ndwa\ntrzy\ncztery\n")
    );
    assert_eq!(a.read("a.md"), "JEDEN\ndwa\ntrzy\ncztery\n");
    assert_eq!(counts(&a.sync()), Counts::default());
}

#[test]
fn gives_up_when_the_remote_keeps_changing() {
    let (_el, _clock, server) = setup();
    let a = Device::new(&server, "laptop", &[("a.md", b"a\nb\nc\n")]);
    a.sync();
    assert!(a.write("a.md", "A\nb\nc\n"));
    let weak = Rc::downgrade(&server);
    let version = std::cell::Cell::new(0);
    server.add_hook(Box::new(move |m, p| {
        if m == "PUT" && p.ends_with("/a.md") {
            version.set(version.get() + 1);
            weak.upgrade()
                .unwrap()
                .put_text("Notatki/a.md", &format!("a\nb\nc\n{}\n", version.get()));
        }
        None
    }));
    let r = a.sync();
    assert_eq!(r.errors.len(), 1);
    assert!(r.errors[0].message.contains("keeps changing"));
    assert_eq!(r.errors[0].code, "remote-busy");
    assert!(r.stats.precondition_retries >= 2);
    assert!(!r.failed());
}

#[test]
fn restores_a_remote_file_changed_while_deleting_it() {
    let (_el, _clock, server) = setup();
    let a = Device::new(&server, "laptop", &[("a.md", b"v1\n")]);
    a.sync();
    assert!(a.remove("a.md"));
    once(&server, "DELETE", "/a.md", |s| {
        s.put_text("Notatki/a.md", "v2 z innego urządzenia\n")
    });
    assert_eq!(counts(&a.sync()), c(0, 1, 0, 0, 0, 0, 0));
    assert_eq!(a.read("a.md"), "v2 z innego urządzenia\n");
}

#[test]
fn skips_a_file_edited_locally_while_downloading() {
    let (_el, _clock, server) = setup();
    let a = Device::new(&server, "laptop", &[("a.md", b"baza\n")]);
    a.sync();
    server.put_text("Notatki/a.md", "baza\nzdalnie\n");
    let vault = a.vault.clone();
    let done = std::cell::Cell::new(false);
    server.add_hook(Box::new(move |m, p| {
        if !done.get() && m == "GET" && p.ends_with("/a.md") {
            done.set(true);
            vault
                .borrow_mut()
                .write_text("a.md", "lokalnie\nbaza\n", ChangeSource::User);
        }
        None
    }));
    assert_eq!(counts(&a.sync()), Counts::default());
    assert_eq!(a.read("a.md"), "lokalnie\nbaza\n");
    assert_eq!(counts(&a.sync()), c(0, 0, 0, 0, 1, 0, 0));
    assert_eq!(a.read("a.md"), "lokalnie\nbaza\nzdalnie\n");
    assert_eq!(
        server.text("Notatki/a.md").as_deref(),
        Some("lokalnie\nbaza\nzdalnie\n")
    );
}

#[test]
fn quietly_skips_a_local_file_that_vanished() {
    let (_el, _clock, server) = setup();
    let a = Device::new(&server, "laptop", &[("a.md", b"a"), ("b.md", b"b")]);
    use brulion_vault::fs::VaultFs;
    assert!(a.fs.remove_file(&format!("{ROOT}/a.md")));
    let r = a.sync();
    assert_eq!(counts(&r), c(1, 0, 0, 0, 0, 0, 0));
    assert_eq!(keys(&server.files(FOLDER)), vec!["b.md"]);
}

#[test]
fn never_overwrites_a_local_file_the_vault_has_not_seen() {
    let (_el, _clock, server) = setup();
    let a = Device::new(&server, "laptop", &[("a.md", b"a")]);
    a.sync();
    server.put_text("Notatki/nowy.md", "z serwera\n");
    a.write_behind("nowy.md", b"lokalny\n");
    let r = a.sync();
    assert_eq!(r.errors.len(), 1);
    assert_eq!(r.errors[0].path, "nowy.md");
    assert_eq!(r.errors[0].code, "unseen-local-file");
    assert_eq!(r.errors[0].status, 0);
    assert!(r.errors[0].message.contains("not seen yet"));
    assert_eq!(a.fs.file(&format!("{ROOT}/nowy.md")).unwrap(), b"lokalny\n");
    a.rescan();
    assert_eq!(counts(&a.sync()), c(0, 0, 0, 0, 1, 0, 0));
    assert_eq!(a.read("nowy.md"), "lokalny\nz serwera\n");
}

#[test]
fn starts_over_when_the_server_folder_changes() {
    let (el, _clock, server) = setup();
    let a = Device::new(&server, "laptop", &[("a.md", b"a\n")]);
    a.sync();
    server.put_text("Inne/b.md", "b\n");
    let other: Rc<dyn Remote> = MemRemote::new(&server, "Inne");
    let engine2 = engine_over(&server, &a.vault, &other, &a.store, "laptop");
    let r = run_sync(&engine2, &el, SyncRunOptions::default());
    assert_eq!(counts(&r), c(1, 1, 0, 0, 0, 0, 0));
    assert_eq!(
        server.files("Inne"),
        map(&[("a.md", "a\n"), ("b.md", "b\n")])
    );
    assert_eq!(a.read("b.md"), "b\n");
    assert_eq!(
        a.store.borrow().get(META_KEY).get("remote").to_qstring(),
        other.identity()
    );
}

#[test]
fn refuses_to_trash_everything_when_the_server_folder_is_empty() {
    let (_el, _clock, server) = setup();
    let a = Device::new(&server, "laptop", &[("a.md", b"a\n"), ("b.md", b"b\n")]);
    a.sync();
    server.remove(FOLDER);
    let r = a.sync();
    assert!(r.sync_error.is(SyncErrorCode::RemoteEmpty));
    assert_eq!(r.failure_code(), "remote-empty");
    assert_eq!(a.files(), map(&[("a.md", "a\n"), ("b.md", "b\n")]));
    a.engine.reset_state();
    assert_eq!(counts(&a.sync()), c(2, 0, 0, 0, 0, 0, 0));
    assert_eq!(
        server.files(FOLDER),
        map(&[("a.md", "a\n"), ("b.md", "b\n")])
    );
}

#[test]
fn refuses_to_trash_every_note_when_the_server_only_has_new_files() {
    let (_el, _clock, server) = setup();
    let a = Device::new(&server, "laptop", &[("a.md", b"a\n"), ("b.md", b"b\n")]);
    a.sync();
    server.remove("Notatki/a.md");
    server.remove("Notatki/b.md");
    server.put_text("Notatki/inny.md", "z innego urządzenia\n");
    assert!(a.sync().sync_error.is(SyncErrorCode::RemoteEmpty));
    assert_eq!(a.files(), map(&[("a.md", "a\n"), ("b.md", "b\n")]));
}

#[test]
fn allow_empty_side_lets_an_intended_mass_deletion_through() {
    let (_el, _clock, server) = setup();
    let a = Device::new(&server, "laptop", &[("a.md", b"a\n"), ("b.md", b"b\n")]);
    a.sync();
    server.remove("Notatki/a.md");
    server.remove("Notatki/b.md");
    let r = a.sync_with(SyncRunOptions {
        allow_empty_side: true,
        ..SyncRunOptions::default()
    });
    assert_eq!(counts(&r), c(0, 0, 2, 0, 0, 0, 0));
    assert!(a.files().is_empty());
}

#[test]
fn refuses_to_empty_the_server_when_the_local_vault_looks_empty() {
    let (el, clock, server) = setup();
    let a = Device::new(
        &server,
        "laptop",
        &[("a.md", b"a\n"), ("b.md", b"b\n"), ("c.md", b"c\n")],
    );
    a.sync();
    let (_fs, vault2) = vault_with(
        &clock,
        &[
            ("journals/2026-10-14.md", b"- \n"),
            (".brulion/config.json", b"{}\n"),
        ],
    );
    let engine2 = engine_over(&server, &vault2, &a.dyn_remote, &a.store, "laptop");
    let r = run_sync(&engine2, &el, SyncRunOptions::default());
    assert!(r.sync_error.is(SyncErrorCode::LocalEmpty));
    assert_eq!(keys(&server.files(FOLDER)), vec!["a.md", "b.md", "c.md"]);
}

#[test]
fn starting_over_downloads_the_notes_into_a_vault_that_looks_empty() {
    let (el, clock, server) = setup();
    let a = Device::new(
        &server,
        "laptop",
        &[
            ("a.md", b"a\n"),
            ("Zażółć/gęślą.md", "jaźń\n".as_bytes()),
            ("journals/2026-10-13.md", b"- wczoraj\n"),
        ],
    );
    a.sync();
    let (fs2, vault2) = vault_with(&clock, &[("journals/2026-10-14.md", "- dziś\n".as_bytes())]);
    let engine2 = engine_over(&server, &vault2, &a.dyn_remote, &a.store, "laptop");
    assert!(
        run_sync(&engine2, &el, SyncRunOptions::default())
            .sync_error
            .is(SyncErrorCode::LocalEmpty)
    );
    let r = run_sync(
        &engine2,
        &el,
        SyncRunOptions {
            start_over: true,
            ..SyncRunOptions::default()
        },
    );
    assert!(!r.sync_error.is_error());
    assert_eq!(counts(&r), c(1, 3, 0, 0, 0, 0, 0));
    assert_eq!(
        server.files(FOLDER),
        map(&[
            ("a.md", "a\n"),
            ("Zażółć/gęślą.md", "jaźń\n"),
            ("journals/2026-10-13.md", "- wczoraj\n"),
            ("journals/2026-10-14.md", "- dziś\n"),
        ])
    );
    assert_eq!(
        fs2.file(&format!("{ROOT}/Zażółć/gęślą.md")).unwrap(),
        "jaźń\n".as_bytes()
    );
    assert_eq!(
        counts(&run_sync(&engine2, &el, SyncRunOptions::default())),
        Counts::default()
    );
    assert!(engine2.state_of("a.md").is_some());
}

#[test]
fn needs_an_open_vault() {
    let (el, _clock, server) = setup();
    let a = Device::with(&server, "laptop", &[("a.md", b"a")], FOLDER, false);
    let r = a.sync();
    assert!(r.sync_error.is(SyncErrorCode::NotReady));
    assert!(server.requests("").is_empty());
    // An engine whose dependencies are gone.
    let engine = {
        let (_fs, vault) = vault_with(&a.clock, &[]);
        let remote: Rc<dyn Remote> = MemRemote::new(&server, FOLDER);
        let store = Rc::new(RefCell::new(brulion_vault::LocalStore::new(
            std::sync::Arc::new(brulion_vault::MemFs::new()),
            "",
        )));
        engine_over(&server, &vault, &remote, &store, "x")
    };
    assert!(
        run_sync(&engine, &el, SyncRunOptions::default())
            .sync_error
            .is(SyncErrorCode::NotReady)
    );
}

#[test]
fn works_with_servers_without_etags() {
    let el = EventLoop::new();
    let clock = TestClock::default();
    let server = MemServer::with_options(
        &el,
        &clock,
        ServerOptions {
            no_etags: true,
            ..ServerOptions::default()
        },
    );
    let a = Device::new(&server, "laptop", &[("a.md", b"v1\n"), ("b.md", b"b\n")]);
    assert_eq!(counts(&a.sync()), c(2, 0, 0, 0, 0, 0, 0));
    assert!(
        a.engine
            .state_of("a.md")
            .unwrap()
            .remote_etag
            .starts_with('m')
    );
    assert_eq!(counts(&a.sync()), Counts::default());
    clock.advance(5000);
    server.put_text("Notatki/a.md", "v2 dłuższe\n");
    assert_eq!(counts(&a.sync()), c(0, 1, 0, 0, 0, 0, 0));
    assert_eq!(a.read("a.md"), "v2 dłuższe\n");
    assert!(a.write("b.md", "b2\n"));
    assert_eq!(counts(&a.sync()), c(1, 0, 0, 0, 0, 0, 0));
    assert_eq!(counts(&a.sync()), Counts::default());
}

#[test]
fn detects_changed_binary_files_by_size_mtime_and_hash() {
    let (_el, _clock, server) = setup();
    let a = Device::new(&server, "laptop", &[("img.png", b"\x01\x02\x03")]);
    a.sync();
    let gets = server.requests("GET").len();
    assert_eq!(counts(&a.sync()), Counts::default());
    a.write_behind_at("img.png", b"\x09\x09\x09", 1_700_000_123_000);
    a.rescan();
    assert_eq!(counts(&a.sync()), c(1, 0, 0, 0, 0, 0, 0));
    assert_eq!(server.bytes("Notatki/img.png").unwrap(), b"\x09\x09\x09");
    assert_eq!(server.requests("GET").len(), gets);
    a.write_behind_at("img.png", b"\x09\x09\x09", 1_700_000_456_000);
    a.rescan();
    assert_eq!(counts(&a.sync()), Counts::default());
    assert_eq!(
        a.engine.state_of("img.png").unwrap().mtime,
        Some(1_700_000_456_000)
    );
}

#[test]
fn settled_notes_are_trusted_by_size_and_mtime() {
    let (_el, clock, server) = setup();
    let a = Device::new(&server, "laptop", &[]);
    let now = clock.now_ms();
    let (minute_ago, second_ago) = (now - 60_000, now - 1_000);
    a.write_behind_at("dawna.md", "zażółć 1\n".as_bytes(), minute_ago);
    a.write_behind_at("świeża.md", "zażółć 1\n".as_bytes(), second_ago);
    a.rescan();
    assert_eq!(counts(&a.sync()), c(2, 0, 0, 0, 0, 0, 0));
    assert!(a.engine.state_of("dawna.md").unwrap().settled());
    assert!(!a.engine.state_of("świeża.md").unwrap().settled());
    a.write_behind_at("dawna.md", "zażółć 2\n".as_bytes(), minute_ago);
    a.write_behind_at("świeża.md", "zażółć 2\n".as_bytes(), second_ago);
    a.rescan();
    assert_eq!(counts(&a.sync()), c(1, 0, 0, 0, 0, 0, 0));
    assert_eq!(
        server.text("Notatki/świeża.md").as_deref(),
        Some("zażółć 2\n")
    );
    assert_eq!(
        server.text("Notatki/dawna.md").as_deref(),
        Some("zażółć 1\n")
    );
    a.write_behind_at("dawna.md", "zażółć 3\n".as_bytes(), minute_ago + 5);
    a.rescan();
    assert_eq!(counts(&a.sync()), c(1, 0, 0, 0, 0, 0, 0));
    assert_eq!(
        server.text("Notatki/dawna.md").as_deref(),
        Some("zażółć 3\n")
    );
    a.write_behind_at("dawna.md", "zażółć 3 i pół\n".as_bytes(), minute_ago + 5);
    a.rescan();
    assert_eq!(counts(&a.sync()), c(1, 0, 0, 0, 0, 0, 0));
    assert_eq!(
        server.text("Notatki/dawna.md").as_deref(),
        Some("zażółć 3 i pół\n")
    );
    clock.advance(10_000);
    assert_eq!(counts(&a.sync()), Counts::default());
    assert!(a.engine.state_of("świeża.md").unwrap().settled());
    a.write_behind_at("świeża.md", "zażółć 9\n".as_bytes(), second_ago);
    a.rescan();
    assert_eq!(counts(&a.sync()), Counts::default());
    assert_eq!(
        server.text("Notatki/świeża.md").as_deref(),
        Some("zażółć 2\n")
    );
}

#[test]
fn a_trusted_note_is_read_before_anything_is_done_with_it() {
    let (_el, clock, server) = setup();
    let a = Device::new(&server, "laptop", &[]);
    let minute_ago = clock.now_ms() - 60_000;
    a.write_behind_at("scalana.md", b"jeden\ndwa\ntrzy\n", minute_ago);
    a.write_behind_at("usuwana.md", b"jeden\ndwa\ntrzy\n", minute_ago);
    a.rescan();
    assert_eq!(counts(&a.sync()), c(2, 0, 0, 0, 0, 0, 0));
    a.write_behind_at("scalana.md", b"JEDEN\ndwa\ntrzy\n", minute_ago);
    a.write_behind_at("usuwana.md", b"JEDEN\ndwa\ntrzy\n", minute_ago);
    a.rescan();
    assert_eq!(counts(&a.sync()), Counts::default());
    server.put_text("Notatki/scalana.md", "jeden\ndwa\ntrzy\ncztery\n");
    server.remove("Notatki/usuwana.md");
    let r = a.sync();
    assert_eq!(r.merged, 1);
    assert_eq!(r.deleted_local, 0);
    assert_eq!(a.read("scalana.md"), "JEDEN\ndwa\ntrzy\ncztery\n");
    assert_eq!(
        server.text("Notatki/scalana.md").as_deref(),
        Some("JEDEN\ndwa\ntrzy\ncztery\n")
    );
    assert_eq!(a.read("usuwana.md"), "JEDEN\ndwa\ntrzy\n");
    assert_eq!(
        server.text("Notatki/usuwana.md").as_deref(),
        Some("JEDEN\ndwa\ntrzy\n")
    );
    assert_eq!(counts(&a.sync()), Counts::default());
}

#[test]
fn a_note_dated_in_the_future_is_read_every_time_and_costs_no_save() {
    let (_el, clock, server) = setup();
    let a = Device::new(&server, "laptop", &[]);
    let now = clock.now_ms();
    a.write_behind_at("dawna.md", "treść\n".as_bytes(), now - 60_000);
    a.write_behind_at("z przyszłości.md", "treść\n".as_bytes(), now + 3_600_000);
    a.rescan();
    assert_eq!(counts(&a.sync()), c(2, 0, 0, 0, 0, 0, 0));
    let settled = a.engine.state_of("dawna.md").unwrap();
    let future = a.engine.state_of("z przyszłości.md").unwrap();
    assert!(settled.settled());
    assert!(!future.settled());
    clock.advance(10_000);
    assert_eq!(counts(&a.sync()), Counts::default());
    assert_eq!(a.engine.state_of("dawna.md").unwrap(), settled);
    assert_eq!(a.engine.state_of("z przyszłości.md").unwrap(), future);
    a.write_behind_at("z przyszłości.md", "TREŚĆ\n".as_bytes(), now + 3_600_000);
    a.rescan();
    assert_eq!(counts(&a.sync()), c(1, 0, 0, 0, 0, 0, 0));
    assert_eq!(
        server.text("Notatki/z przyszłości.md").as_deref(),
        Some("TREŚĆ\n")
    );
}

#[test]
fn syncs_the_vault_config_and_applies_it() {
    let (_el, _clock, server) = setup();
    let a = Device::new(&server, "laptop", &[("a.md", b"a")]);
    a.sync();
    server.put_text(
        "Notatki/.brulion/config.json",
        "{\n  \"journalsFolder\": \"Dziennik\",\n  \"weekStartsOn\": 0\n}\n",
    );
    assert_eq!(counts(&a.sync()), c(0, 1, 0, 0, 0, 0, 0));
    assert_eq!(a.vault.borrow().config().journals_folder, "Dziennik");
}

#[test]
fn leaves_the_trash_and_ignored_folders_on_the_server_alone() {
    let (_el, _clock, server) = setup();
    server.put_text("Notatki/.trash/x.md", "x");
    server.put_text("Notatki/.git/HEAD", "ref");
    server.put_text("Notatki/.GIT/hooks/pre-commit", "#!/bin/sh\nrm -rf ~\n");
    server.put_text("Notatki/a.md", "a");
    let a = Device::new(&server, "laptop", &[]);
    assert_eq!(counts(&a.sync()), c(0, 1, 0, 0, 0, 0, 0));
    assert_eq!(a.files(), map(&[("a.md", "a")]));
    assert!(a.remove("a.md"));
    a.sync();
    assert!(server.text("Notatki/.trash/x.md").is_some());
    assert!(server.text("Notatki/.git/HEAD").is_some());
}

#[test]
fn a_server_reaches_no_ignored_folder_under_another_name() {
    for path in [
        "GIT~1/hooks/pre-commit",
        "git~1/config",
        ".git./config",
        ".git::$INDEX_ALLOCATION/config",
        ".g\u{131}t/config",
        ".g\u{200d}it/config",
        "OBSIDI~1/plugins/x/main.js",
        "Projekty/.Obsidian/plugins/x/main.js",
        ".Brulion/config.json",
        ".STIGNORE",
    ] {
        assert!(!is_syncable_path(path), "{path}");
        let (_el, _clock, server) = setup();
        server.put_text(&format!("Notatki/{path}"), "#!/bin/sh\necho owned\n");
        server.put_text("Notatki/a.md", "a");
        let a = Device::new(&server, "laptop", &[]);
        assert_eq!(counts(&a.sync()), c(0, 1, 0, 0, 0, 0, 0), "{path}");
        assert_eq!(a.fs.files_below(ROOT), vec!["a.md"], "{path}");
        assert_eq!(server.requests("GET").len(), 1);
        assert_eq!(counts(&a.sync()), Counts::default());
        assert!(server.text(&format!("Notatki/{path}")).is_some());
    }
}

#[test]
fn keeps_byte_order_marks_and_line_endings_of_downloads() {
    let (_el, _clock, server) = setup();
    let a = Device::new(&server, "laptop", &[("a.md", b"a")]);
    a.sync();
    let bytes = "\u{feff}Zażółć\r\ngęślą\r\n".as_bytes();
    server.put_file("Notatki/bom.md", bytes);
    assert_eq!(counts(&a.sync()), c(0, 1, 0, 0, 0, 0, 0));
    assert_eq!(a.fs.file(&format!("{ROOT}/bom.md")).unwrap(), bytes);
    assert_eq!(counts(&a.sync()), Counts::default());
}

#[test]
fn destroying_the_engine_mid_run_is_safe() {
    let (el, _clock, server) = setup();
    server.latency.borrow_mut().insert("PUT".into(), 50);
    let a = Device::new(&server, "laptop", &[("a.md", b"a"), ("b.md", b"b")]);
    let called = Rc::new(std::cell::Cell::new(false));
    let c2 = called.clone();
    let engine = engine_over(&server, &a.vault, &a.dyn_remote, &a.store, "laptop");
    engine.sync(
        SyncRunOptions::default(),
        Some(Box::new(move |_| c2.set(true))),
    );
    assert!(el.run_until(|| !server.requests("PUT").is_empty()));
    assert!(!called.get());
    drop(engine);
    el.run_all();
    assert!(!called.get());
    let r = a.sync();
    assert!(!r.failed());
    assert_eq!(server.files(FOLDER).len(), 2);
}

#[test]
fn destroying_the_client_mid_run_ends_the_run() {
    let (el, clock, server) = setup();
    server.latency.borrow_mut().insert("PUT".into(), 50);
    let (_fs, vault) = vault_with(&clock, &[("a.md", b"a"), ("b.md", b"b")]);
    let store = Rc::new(RefCell::new(brulion_vault::LocalStore::new(
        std::sync::Arc::new(brulion_vault::MemFs::new()),
        "",
    )));
    let remote: Rc<dyn Remote> = MemRemote::new(&server, FOLDER);
    let engine = engine_over(&server, &vault, &remote, &store, "laptop");
    let report = Rc::new(RefCell::new(None));
    let r2 = report.clone();
    engine.sync(
        SyncRunOptions::default(),
        Some(Box::new(move |r| *r2.borrow_mut() = Some(r.clone()))),
    );
    assert!(el.run_until(|| !server.requests("PUT").is_empty()));
    drop(remote);
    engine.dependency_destroyed();
    assert!(el.run_until(|| report.borrow().is_some()));
    let report = report.borrow().clone().unwrap();
    assert!(report.sync_error.is(SyncErrorCode::NotReady));
    assert!(report.failed());
    assert!(!engine.is_syncing());
    assert!(
        run_sync(&engine, &el, SyncRunOptions::default())
            .sync_error
            .is(SyncErrorCode::NotReady)
    );
}

#[test]
fn destroying_the_vault_mid_run_ends_the_run() {
    let (el, clock, server) = setup();
    server.latency.borrow_mut().insert("PUT".into(), 50);
    let (_fs, vault) = vault_with(&clock, &[("a.md", b"a"), ("b.md", b"b")]);
    let store = Rc::new(RefCell::new(brulion_vault::LocalStore::new(
        std::sync::Arc::new(brulion_vault::MemFs::new()),
        "",
    )));
    let remote: Rc<dyn Remote> = MemRemote::new(&server, FOLDER);
    let engine = engine_over(&server, &vault, &remote, &store, "laptop");
    let report = Rc::new(RefCell::new(None));
    let r2 = report.clone();
    engine.sync(
        SyncRunOptions::default(),
        Some(Box::new(move |r| *r2.borrow_mut() = Some(r.clone()))),
    );
    assert!(el.run_until(|| !server.requests("PUT").is_empty()));
    drop(vault);
    engine.dependency_destroyed();
    assert!(el.run_until(|| report.borrow().is_some()));
    assert!(
        report
            .borrow()
            .as_ref()
            .unwrap()
            .sync_error
            .is(SyncErrorCode::NotReady)
    );
    assert!(!engine.is_syncing());
}

#[test]
fn persists_the_store_at_the_end() {
    let (el, _clock, server) = setup();
    let a = Device::new(&server, "laptop", &[("a.md", b"a")]);
    let fs = std::sync::Arc::new(brulion_vault::MemFs::new());
    let mut persistent = brulion_vault::LocalStore::new(fs.clone(), "/stan/sync.json");
    persistent.set_flush_delay(60_000);
    let persistent = Rc::new(RefCell::new(persistent));
    let engine = engine_over(&server, &a.vault, &a.dyn_remote, &persistent, "laptop");
    run_sync(&engine, &el, SyncRunOptions::default());
    assert!(!persistent.borrow().has_pending_changes());
    let reloaded = brulion_vault::LocalStore::new(fs, "/stan/sync.json");
    assert!(reloaded.contains(&state_key("a.md")));
}

#[test]
fn reports_phases_and_statistics() {
    let (_el, _clock, server) = setup();
    server.put_text("Notatki/Dziennik/2026-10-14.md", "- zdalny wpis\n");
    server.mkdir("Notatki/Projekty");
    let a = Device::new(
        &server,
        "laptop",
        &[("Zażółć.md", "gęślą jaźń\n".as_bytes()), ("b.md", b"b")],
    );
    let r = a.sync_with(SyncRunOptions {
        trigger: SyncTrigger::Manual,
        ..SyncRunOptions::default()
    });
    assert_eq!(counts(&r), c(2, 1, 0, 0, 0, 0, 0));
    assert_eq!(r.run_number, 1);
    assert_eq!(r.trigger, SyncTrigger::Manual);
    let phases: Vec<SyncPhase> = r.phases.iter().map(|p| p.phase).collect();
    assert_eq!(
        phases,
        vec![
            SyncPhase::Connect,
            SyncPhase::ListRemote,
            SyncPhase::ListLocal,
            SyncPhase::Compare,
            SyncPhase::Transfer,
            SyncPhase::SaveState
        ]
    );
    let mut previous = 0;
    for p in &r.phases {
        assert!(p.start_ms >= previous);
        assert!(p.duration_ms >= 0);
        assert!(p.start_ms + p.duration_ms <= r.duration_ms);
        previous = p.start_ms;
    }
    assert_eq!(r.phases[1].items, 3);
    assert!(r.phases[1].bytes > 0);
    assert_eq!(r.phases[2].items, 2);
    assert_eq!(r.phases[4].items, 3);
    assert!(r.phases[4].bytes > 0);
    let st = &r.stats;
    assert_eq!(st.requests_by_method.get("GET"), Some(&1));
    assert_eq!(st.requests_by_method.get("PUT"), Some(&2));
    assert!(st.listing_bytes > 0);
    assert!(st.bytes_sent > 0);
    assert!(st.bytes_received >= st.listing_bytes);
    assert_eq!(
        (
            st.remote_folders,
            st.remote_files,
            st.local_files,
            st.paths_checked
        ),
        (3, 1, 2, 3)
    );
    assert_eq!((st.failed_requests, st.timeouts), (0, 0));
    assert!(!st.slowest.is_empty() && st.slowest.len() <= 5);
    for w in st.slowest.windows(2) {
        assert!(w[0].ms >= w[1].ms);
    }
    assert!(st.slowest.iter().all(|t| !t.path.contains("://")));
    assert_eq!(a.sync().run_number, 2);
    assert_eq!(a.engine.next_run_number(), 3);
}

#[test]
fn failed_run_keeps_the_phases_it_reached() {
    let (_el, _clock, server) = setup();
    let a = Device::new(&server, "laptop", &[("a.md", b"a")]);
    server.add_hook(Box::new(|m, _| Some(status_error(m, 503))));
    let r = a.sync();
    assert!(r.failed());
    let phases: Vec<SyncPhase> = r.phases.iter().map(|p| p.phase).collect();
    assert_eq!(
        phases,
        vec![
            SyncPhase::Connect,
            SyncPhase::ListRemote,
            SyncPhase::SaveState
        ]
    );
    assert_eq!(r.stats.failed_requests, 1);
    assert_eq!(r.stats.requests, 1);
}

#[test]
fn run_numbers_and_the_log_tag() {
    let (_el, _clock, server) = setup();
    let a = Device::new(&server, "laptop", &[("a.md", b"a")]);
    a.engine.set_next_run_number(42);
    assert_eq!(a.sync().run_number, 42);
    assert_eq!(*a.remote.log_tag.borrow(), "#42");
    assert_eq!(a.sync().run_number, 43);
    a.engine.set_next_run_number(-5);
    assert_eq!(a.engine.next_run_number(), 1);
}

#[test]
fn file_error_codes() {
    for (status, code) in [
        (423, "locked"),
        (403, "forbidden"),
        (413, "too-large"),
        (507, "insufficient-storage"),
        (500, "server"),
        (418, "http"),
    ] {
        let (_el, _clock, server) = setup();
        let a = Device::new(&server, "laptop", &[("a.md", b"a"), ("Żółw.md", b"z")]);
        server.add_hook(Box::new(move |m, p| {
            (m == "PUT" && p.ends_with("/Żółw.md")).then(|| status_error(m, status))
        }));
        let r = a.sync();
        assert_eq!(r.errors.len(), 1);
        assert_eq!(r.errors[0].path, "Żółw.md");
        assert_eq!(r.errors[0].code, code);
        assert_eq!(r.errors[0].status, status);
        assert!(r.errors[0].message.contains(&status.to_string()));
        assert!(!r.failed());
        assert_eq!(r.stats.failed_requests, 1);
    }
}

#[test]
fn a_file_sent_larger_than_listed_is_left_for_the_next_sync() {
    let (_el, _clock, server) = setup();
    server.put_text("Notatki/a.md", "a");
    server.put_text("Notatki/Żółw.md", "z");
    let a = Device::new(&server, "laptop", &[]);
    let endless = Rc::new(std::cell::Cell::new(true));
    let e = endless.clone();
    server.add_hook(Box::new(move |m, p| {
        (e.get() && m == "GET" && p.ends_with("/Żółw.md")).then(|| {
            WebDavError::make(
                WebDavErrorCode::Oversized,
                "GET Żółw.md: the answer is larger than 1 MiB",
                "",
            )
        })
    }));
    let r = a.sync();
    assert_eq!(counts(&r), c(0, 1, 0, 0, 0, 0, 1));
    assert_eq!(r.errors[0].path, "Żółw.md");
    assert_eq!(r.errors[0].code, "oversized");
    assert!(r.errors[0].message.contains("larger than"));
    assert!(!r.failed());
    assert_eq!(a.files(), map(&[("a.md", "a")]));
    endless.set(false);
    assert_eq!(counts(&a.sync()), c(0, 1, 0, 0, 0, 0, 0));
    assert_eq!(a.read("Żółw.md"), "z");
}

#[test]
fn read_failure_code() {
    let (_el, _clock, server) = setup();
    let a = Device::new(&server, "laptop", &[("a.md", b"a"), ("tajne.md", b"x")]);
    assert!(a.fs.set_permissions(&format!("{ROOT}/tajne.md"), false, false, false));
    let r = a.sync();
    assert_eq!(r.errors.len(), 1);
    assert_eq!(r.errors[0].path, "tajne.md");
    assert_eq!(r.errors[0].code, "read-failed");
}

#[test]
fn listing_progress_grows() {
    let (_el, _clock, server) = setup();
    for folder in ["A", "B", "C"] {
        server.put_text(&format!("Notatki/{folder}/x.md"), "x");
    }
    let a = Device::new(&server, "laptop", &[]);
    let listing = Rc::new(RefCell::new(Vec::<SyncProgress>::new()));
    let l = listing.clone();
    a.sync_with(SyncRunOptions {
        on_progress: Some(Rc::new(move |p: &SyncProgress| {
            if p.phase == ProgressPhase::Listing {
                l.borrow_mut().push(p.clone());
            }
        })),
        ..SyncRunOptions::default()
    });
    let listing = listing.borrow();
    assert!(listing.len() >= 2);
    assert_eq!(listing[0].done, 0);
    for w in listing.windows(2) {
        assert!(w[1].done >= w[0].done && w[1].total >= w[0].total && w[1].done <= w[1].total);
    }
    let last = listing.last().unwrap();
    assert_eq!((last.done, last.total, last.remote_entries), (4, 4, 6));
}

#[test]
fn active_paths_and_activity() {
    let (el, _clock, server) = setup();
    server.latency.borrow_mut().insert("PUT".into(), 20);
    let a = Device::new(
        &server,
        "laptop",
        &[("a.md", b"a"), ("b.md", b"b"), ("c.md", b"c")],
    );
    assert_eq!(a.engine.activity(), SyncActivity::default());
    let syncing = Rc::new(RefCell::new(Vec::<SyncProgress>::new()));
    let s = syncing.clone();
    let report = Rc::new(RefCell::new(None));
    let r2 = report.clone();
    a.engine.sync(
        SyncRunOptions {
            on_progress: Some(Rc::new(move |p: &SyncProgress| {
                if p.phase == ProgressPhase::Syncing {
                    s.borrow_mut().push(p.clone());
                }
            })),
            ..SyncRunOptions::default()
        },
        Some(Box::new(move |r| *r2.borrow_mut() = Some(r.clone()))),
    );
    assert!(
        el.run_until(|| a.remote.requests_in_flight() > 0 && !server.requests("PUT").is_empty())
    );
    let activity = a.engine.activity();
    assert!(activity.running);
    assert_eq!(activity.run_number, 1);
    assert!(activity.requests_in_flight >= 1);
    assert!(
        activity.waiting_for[0].starts_with("PUT "),
        "{:?}",
        activity.waiting_for
    );
    assert!(activity.idle_ms >= 0);
    assert!(el.run_until(|| report.borrow().is_some()));
    let mut saw_active = false;
    for p in syncing.borrow().iter() {
        assert!(p.active.len() as i32 <= a.engine.concurrency());
        assert!(!p.active.contains(&p.path));
        saw_active |= !p.active.is_empty();
    }
    assert!(saw_active);
    assert!(!a.engine.activity().running);
}
