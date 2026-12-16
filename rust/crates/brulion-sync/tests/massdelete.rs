//! tst_sync_massdelete: the mass-deletion guard (> 25 % and at least 10 files of a side, or
//! every file of a side), confirming held-back deletions, and refusing a vault whose folder is
//! missing or on another storage.

mod common;

use brulion_sync::*;
use brulion_vault::fs::VaultFs;
use common::engine::*;

fn note_name(i: usize) -> String {
    format!("Notatka {i:03} ąę.md")
}

fn notes(count: usize) -> Vec<(String, Vec<u8>)> {
    (0..count)
        .map(|i| {
            (
                note_name(i),
                format!("Treść notatki {i} — żółć\n").into_bytes(),
            )
        })
        .collect()
}

fn device(server: &std::rc::Rc<MemServer>, name: &str, files: &[(String, Vec<u8>)]) -> Device {
    let refs: Vec<(&str, &[u8])> = files
        .iter()
        .map(|(p, b)| (p.as_str(), b.as_slice()))
        .collect();
    Device::new(server, name, &refs)
}

fn pending(report: &SyncReport, action: Option<SyncAction>) -> Vec<String> {
    report
        .pending_deletions
        .iter()
        .filter(|c| action.is_none_or(|a| c.action == a))
        .map(|c| c.path.clone())
        .collect()
}

fn first_names(count: usize) -> Vec<String> {
    (0..count).map(note_name).collect()
}

fn setup() -> std::rc::Rc<MemServer> {
    MemServer::new(&EventLoop::new(), &TestClock::default())
}

fn confirm() -> SyncRunOptions {
    SyncRunOptions {
        confirm_deletions: true,
        ..SyncRunOptions::default()
    }
}

#[test]
fn threshold() {
    let rows = [
        (40, 10, false),
        (39, 10, true),
        (12, 9, false),
        (12, 10, true),
        (100, 25, false),
        (100, 26, true),
    ];
    for (files, deleted, held) in rows {
        for on_server in [false, true] {
            let server = setup();
            let a = device(&server, "laptop", &notes(files));
            assert_eq!(counts(&a.sync()), c(files as i32, 0, 0, 0, 0, 0, 0));
            for i in 0..deleted {
                if on_server {
                    server.remove(&format!("{FOLDER}/{}", note_name(i)));
                } else {
                    assert!(a.remove(&note_name(i)));
                }
            }
            let r = a.sync();
            let what = format!("{deleted} of {files}, on the server {on_server}");
            assert!(!r.failed(), "{what}");
            assert_eq!(r.needs_confirmation, held, "{what}");
            let d = deleted as i32;
            let expected = if on_server {
                c(0, 0, d, 0, 0, 0, 0)
            } else {
                c(0, 0, 0, d, 0, 0, 0)
            };
            if !held {
                assert!(r.pending_deletions.is_empty());
                assert_eq!(counts(&r), expected, "{what}");
                assert_eq!(server.files(FOLDER).len(), files - deleted);
                assert_eq!(a.files().len(), files - deleted);
                continue;
            }
            let action = if on_server {
                SyncAction::DeleteLocal
            } else {
                SyncAction::DeleteRemote
            };
            assert_eq!(pending(&r, Some(action)), first_names(deleted));
            assert_eq!(pending(&r, None), first_names(deleted));
            assert_eq!(counts(&r), Counts::default());
            if on_server {
                assert_eq!(a.files().len(), files);
            } else {
                assert_eq!(server.files(FOLDER).len(), files);
            }
            let confirmed = a.sync_with(confirm());
            assert!(!confirmed.needs_confirmation);
            assert_eq!(counts(&confirmed), expected);
            assert_eq!(server.files(FOLDER).len(), files - deleted);
            assert_eq!(a.files().len(), files - deleted);
            assert_eq!(counts(&a.sync()), Counts::default());
        }
    }
}

#[test]
fn other_changes_sync_while_deletions_wait() {
    let server = setup();
    let a = device(&server, "laptop", &notes(12));
    a.sync();
    for i in 0..10 {
        server.remove(&format!("{FOLDER}/{}", note_name(i)));
    }
    assert!(a.write(&note_name(10), "edytowana lokalnie\n"));
    assert!(a.write("Nowa.md", "nowa\n"));
    server.put_text(
        &format!("{FOLDER}/{}", note_name(11)),
        "edytowana na serwerze\n",
    );
    let r = a.sync();
    assert!(r.needs_confirmation);
    assert_eq!(pending(&r, Some(SyncAction::DeleteLocal)), first_names(10));
    assert_eq!(counts(&r), c(2, 1, 0, 0, 0, 0, 0));
    assert_eq!(a.read(&note_name(11)), "edytowana na serwerze\n");
    assert_eq!(
        server.text(&format!("{FOLDER}/Nowa.md")).as_deref(),
        Some("nowa\n")
    );
    assert_eq!(a.files().len(), 13);
    assert!(a.engine.state_of(&note_name(0)).is_some());
    let again = a.sync();
    assert_eq!(again.pending_deletions, r.pending_deletions);
    assert_eq!(counts(&again), Counts::default());
    assert_eq!(counts(&a.sync_with(confirm())), c(0, 0, 10, 0, 0, 0, 0));
    assert_eq!(a.trash().len(), 10);
    assert_eq!(counts(&a.sync()), Counts::default());
    assert_eq!(
        a.files().keys().collect::<Vec<_>>(),
        server.files(FOLDER).keys().collect::<Vec<_>>()
    );
}

#[test]
fn restored_files_are_not_deletions() {
    let server = setup();
    let a = device(&server, "laptop", &notes(12));
    a.sync();
    for i in 0..10 {
        assert!(a.remove(&note_name(i)));
    }
    server.put_text(&format!("{FOLDER}/{}", note_name(0)), "poprawiona\n");
    server.put_text(&format!("{FOLDER}/{}", note_name(1)), "poprawiona\n");
    let r = a.sync();
    assert!(!r.needs_confirmation);
    assert_eq!(counts(&r), c(0, 2, 0, 8, 0, 0, 0));
    assert_eq!(a.read(&note_name(0)), "poprawiona\n");
}

#[test]
fn locally_edited_files_are_not_deletions() {
    let server = setup();
    let a = device(&server, "laptop", &notes(12));
    a.sync();
    for i in 0..10 {
        server.remove(&format!("{FOLDER}/{}", note_name(i)));
    }
    assert!(a.write(&note_name(0), "poprawiona lokalnie\n"));
    let r = a.sync();
    assert!(!r.needs_confirmation);
    assert_eq!(counts(&r), c(1, 0, 9, 0, 0, 0, 0));
}

#[test]
fn deleting_every_file_of_a_side_needs_confirmation() {
    let server = setup();
    let a = Device::new(
        &server,
        "laptop",
        &[("a.md", b"a\n"), ("b.md", b"b\n"), ("c.md", b"c\n")],
    );
    a.sync();
    assert!(a.remove("c.md"));
    server.remove("Notatki/a.md");
    server.remove("Notatki/b.md");
    let r = a.sync();
    assert!(!r.failed());
    assert!(r.needs_confirmation);
    let change = |p: &str, action| SyncChange {
        path: p.into(),
        action,
    };
    assert_eq!(
        r.pending_deletions,
        vec![
            change("a.md", SyncAction::DeleteLocal),
            change("b.md", SyncAction::DeleteLocal),
            change("c.md", SyncAction::DeleteRemote)
        ]
    );
    assert_eq!(
        a.files().keys().cloned().collect::<Vec<_>>(),
        vec!["a.md", "b.md"]
    );
    assert_eq!(
        server.files(FOLDER).keys().cloned().collect::<Vec<_>>(),
        vec!["c.md"]
    );
    assert_eq!(counts(&a.sync_with(confirm())), c(0, 0, 2, 1, 0, 0, 0));
    assert!(a.files().is_empty());
    assert!(server.files(FOLDER).is_empty());
}

#[test]
fn the_vault_config_does_not_count() {
    let server = setup();
    let a = Device::new(
        &server,
        "laptop",
        &[
            ("a.md", b"a\n"),
            ("b.md", b"b\n"),
            (".brulion/config.json", b"{}\n"),
        ],
    );
    a.sync();
    assert!(a.remove("a.md"));
    assert!(a.fs.remove_file(&format!("{ROOT}/.brulion/config.json")));
    a.rescan();
    let r = a.sync();
    assert!(!r.needs_confirmation);
    assert_eq!(counts(&r), c(0, 0, 0, 2, 0, 0, 0));
}

#[test]
fn both_devices_converge_after_confirmation() {
    let server = setup();
    let a = device(&server, "laptop", &notes(15));
    let b = Device::new(&server, "telefon", &[]);
    a.sync();
    assert_eq!(counts(&b.sync()), c(0, 15, 0, 0, 0, 0, 0));
    for i in 0..12 {
        assert!(b.remove(&note_name(i)));
    }
    assert!(b.sync().needs_confirmation);
    assert_eq!(server.files(FOLDER).len(), 15);
    assert_eq!(counts(&b.sync_with(confirm())), c(0, 0, 0, 12, 0, 0, 0));
    let on_a = a.sync();
    assert!(on_a.needs_confirmation);
    assert_eq!(
        pending(&on_a, Some(SyncAction::DeleteLocal)),
        first_names(12)
    );
    assert_eq!(a.files().len(), 15);
    assert_eq!(counts(&a.sync_with(confirm())), c(0, 0, 12, 0, 0, 0, 0));
    assert_eq!(a.files(), b.files());
    assert_eq!(a.trash().len(), 12);
}

#[test]
fn refuses_a_missing_vault_folder() {
    let server = setup();
    let a = device(&server, "laptop", &notes(3));
    a.sync();
    assert!(a.fs.rename(ROOT, "/vault-karta"));
    let r = a.sync();
    assert!(r.failed());
    assert!(r.sync_error.is(SyncErrorCode::VaultUnavailable));
    assert_eq!(r.failure_code(), "vault-unavailable");
    assert_eq!(server.files(FOLDER).len(), 3);
    assert!(a.fs.rename("/vault-karta", ROOT));
    assert_eq!(counts(&a.sync()), Counts::default());
}

#[test]
fn refuses_a_vault_on_another_storage() {
    let server = setup();
    let fs = brulion_vault::MemFs::new();
    fs.set_storage(ROOT, "karta");
    let a = device(&server, "laptop", &notes(3));
    a.fs.set_storage(ROOT, "karta");
    a.vault.borrow_mut().open().expect("open");
    a.sync();
    server.put_text(&format!("{FOLDER}/z serwera.md"), "nowa\n");
    a.fs.set_storage(ROOT, "pamięć wewnętrzna");
    assert!(a.sync().sync_error.is(SyncErrorCode::VaultUnavailable));
    assert!(a.fs.file(&format!("{ROOT}/z serwera.md")).is_none());
    a.fs.set_storage(ROOT, "karta");
    assert_eq!(counts(&a.sync()), c(0, 1, 0, 0, 0, 0, 0));
}

fn confirm_exactly(report: &SyncReport) -> SyncRunOptions {
    SyncRunOptions {
        confirm_deletions: true,
        expected_deletions: Some(report.pending_deletions.clone()),
        ..SyncRunOptions::default()
    }
}

#[test]
fn confirming_the_approved_list_deletes_exactly_it() {
    let server = setup();
    let a = device(&server, "laptop", &notes(40));
    a.sync();
    for i in 0..12 {
        server.remove(&format!("{FOLDER}/{}", note_name(i)));
    }
    let held = a.sync();
    assert!(held.needs_confirmation);
    assert!(a.write("Nowa żółć.md", "nowa\n"));

    let r = a.sync_with(confirm_exactly(&held));
    assert!(!r.failed());
    assert!(!r.needs_confirmation && !r.deletions_changed);
    assert_eq!(counts(&r), c(1, 0, 12, 0, 0, 0, 0));
    assert_eq!(a.files().len(), 29);
    assert_eq!(server.files(FOLDER).len(), 29);
    assert_eq!(counts(&a.sync()), Counts::default());
}

#[test]
fn confirming_a_changed_list_deletes_nothing() {
    let server = setup();
    let a = device(&server, "laptop", &notes(40));
    a.sync();
    for i in 0..12 {
        server.remove(&format!("{FOLDER}/{}", note_name(i)));
    }
    let held = a.sync();
    assert!(held.needs_confirmation);
    // One more note goes before the user approves the twelve.
    server.remove(&format!("{FOLDER}/{}", note_name(12)));

    let r = a.sync_with(confirm_exactly(&held));
    assert!(!r.failed());
    assert!(r.deletions_changed && r.needs_confirmation);
    assert_eq!(pending(&r, Some(SyncAction::DeleteLocal)), first_names(13));
    assert_eq!(counts(&r), Counts::default());
    assert_eq!(a.files().len(), 40);

    // Fewer deletions than approved is a changed list too.
    let mut fewer = held.clone();
    fewer.pending_deletions.truncate(5);
    let r = a.sync_with(confirm_exactly(&fewer));
    assert!(r.deletions_changed);
    assert_eq!(a.files().len(), 40);

    let r = a.sync_with(confirm_exactly(&r));
    assert!(!r.deletions_changed && !r.needs_confirmation);
    assert_eq!(a.files().len(), 27);
}
