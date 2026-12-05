//! tst_sync_folders: folders over Nextcloud — empty folders both ways, folder deletions that
//! never take anything unsynced along, moves and renames that do not trip the deletion guards
//! (while a real mass deletion still asks), folder and page renames moved on the server with one
//! MOVE, renames on the server renamed here too, renames and edits on two devices. (The rows of
//! the WebDAV client itself — MOVE, one folder's listing, mkdirs — wait for the client's port.)

mod common;

use std::collections::BTreeMap;
use std::rc::Rc;

use brulion_sync::*;
use brulion_vault::fs::VaultFs;
use brulion_vault::{ChangeSource, ChangeType};
use common::engine::*;

fn note_name(i: usize) -> String {
    format!("Notatka {i:03} ąę.md")
}

/// `count` notes in `folder` ("" = the vault root), each with its own text.
fn notes_in(folder: &str, count: usize, first: usize) -> Vec<(String, Vec<u8>)> {
    (first..first + count)
        .map(|i| {
            let path = if folder.is_empty() {
                note_name(i)
            } else {
                format!("{folder}/{}", note_name(i))
            };
            (
                path,
                format!("Notatka {i} w „{folder}” — zażółć gęślą jaźń\nDruga linia\nTrzecia linia\n").into_bytes(),
            )
        })
        .collect()
}

fn plus(mut a: Vec<(String, Vec<u8>)>, b: Vec<(String, Vec<u8>)>) -> Vec<(String, Vec<u8>)> {
    a.extend(b);
    a
}

fn folder_changes(report: &SyncReport, action: SyncAction) -> Vec<String> {
    let mut out: Vec<String> = report
        .changes
        .iter()
        .filter(|c| c.action == action)
        .map(|c| c.path.clone())
        .collect();
    out.sort();
    out
}

fn request_paths(server: &MemServer, method: &str) -> Vec<String> {
    server
        .requests(method)
        .into_iter()
        .map(|r| r.path[FOLDER.len() + 1..].to_owned())
        .collect()
}

fn is_local_dir(d: &Device, rel: &str) -> bool {
    d.fs.metadata(&format!("{ROOT}/{rel}")).is_some_and(|m| m.is_dir())
}

fn sync_renames(d: &Device) -> BTreeMap<String, String> {
    d.changes
        .borrow()
        .iter()
        .filter(|c| c.kind == ChangeType::Renamed && c.source == ChangeSource::Sync)
        .map(|c| (c.path.clone(), c.old_path.clone()))
        .collect()
}

fn confirm() -> SyncRunOptions {
    SyncRunOptions {
        confirm_deletions: true,
        ..SyncRunOptions::default()
    }
}

/// Server, clock and two devices ("laptop" = a, "telefon" = b).
struct Pair {
    server: Rc<MemServer>,
    a: Device,
    b: Device,
}

impl Pair {
    fn new(files: &[(String, Vec<u8>)]) -> Self {
        Self::with(files, ServerOptions::default())
    }
    fn with(files: &[(String, Vec<u8>)], options: ServerOptions) -> Self {
        let server = MemServer::with_options(&EventLoop::new(), &TestClock::default(), options);
        let refs: Vec<(&str, &[u8])> = files.iter().map(|(p, b)| (p.as_str(), b.as_slice())).collect();
        let a = Device::new(&server, "laptop", &refs);
        let b = Device::new(&server, "telefon", &[]);
        Self { server, a, b }
    }
    /// Both devices synced and quiet.
    fn settle(&self) {
        self.a.sync();
        self.b.sync();
        self.a.sync();
    }
}

fn create_folder(d: &Device, path: &str) -> bool {
    let ok = d.vault.borrow_mut().create_folder(path);
    d.pump_vault_events();
    ok
}

fn exists(d: &Device, path: &str) -> bool {
    d.vault.borrow_mut().exists(path)
}

// ---- Empty folders ------------------------------------------------------------------------------

#[test]
fn empty_folders_travel_both_ways() {
    let p = Pair::new(&notes_in("", 2, 0));
    assert!(create_folder(&p.a, "Projekty/Puste ąę"));
    p.server.mkdir("Notatki/Z chmury/Żółw");
    let r = p.a.sync();
    assert!(!r.failed());
    assert_eq!(folder_changes(&r, SyncAction::CreateFolderRemote), vec!["Projekty", "Projekty/Puste ąę"]);
    assert_eq!(folder_changes(&r, SyncAction::CreateFolderLocal), vec!["Z chmury", "Z chmury/Żółw"]);
    assert_eq!(r.folders_created, 4);
    assert!(p.server.is_dir("Notatki/Projekty/Puste ąę"));
    assert!(is_local_dir(&p.a, "Z chmury/Żółw"));
    assert!(exists(&p.a, "Z chmury/Żółw"));
    for folder in ["Projekty", "Projekty/Puste ąę", "Z chmury", "Z chmury/Żółw"] {
        assert!(p.a.engine.knows_folder(folder), "{folder}");
    }
    let rb = p.b.sync();
    assert_eq!(rb.folders_created, 4);
    for folder in ["Projekty/Puste ąę", "Z chmury/Żółw"] {
        assert!(is_local_dir(&p.b, folder), "{folder}");
    }
    p.server.clear_log();
    assert_eq!(p.a.sync().change_count(), 0);
    assert_eq!(p.b.sync().change_count(), 0);
    assert!(p.server.requests("MKCOL").is_empty());
    assert!(p.server.requests("DELETE").is_empty());
}

#[test]
fn ignored_folders_never_travel() {
    let p = Pair::new(&notes_in("", 2, 0));
    assert!(p.a.fs.mkdir_p(&format!("{ROOT}/.obsidian/plugins")));
    assert!(p.a.fs.mkdir_p(&format!("{ROOT}/logseq")));
    assert!(p.a.fs.mkdir_p(&format!("{ROOT}/Projekty/.git")));
    p.server.mkdir("Notatki/.git/hooks");
    p.server.mkdir("Notatki/.GIT");
    p.server.mkdir("Notatki/.trash/stare");
    p.server.mkdir("Notatki/node_modules");
    p.a.rescan();
    p.a.sync();
    assert!(!p.server.is_dir("Notatki/.obsidian"));
    assert!(!p.server.is_dir("Notatki/logseq"));
    assert!(!p.server.is_dir("Notatki/Projekty/.git"));
    assert!(p.server.is_dir("Notatki/Projekty"));
    assert!(!is_local_dir(&p.a, ".GIT"));
    assert!(!is_local_dir(&p.a, ".git"));
    assert!(!is_local_dir(&p.a, "node_modules"));
    assert!(!is_local_dir(&p.a, ".trash/stare"));
}

#[test]
fn deleted_empty_folder_is_deleted_on_the_other_side() {
    for on_server in [false, true] {
        let p = Pair::new(&notes_in("", 3, 0));
        assert!(create_folder(&p.a, "Pusty żółw/Głębiej"));
        p.settle();
        assert!(is_local_dir(&p.b, "Pusty żółw/Głębiej"));
        if on_server {
            p.server.remove("Notatki/Pusty żółw");
        } else {
            assert!(p.a.remove("Pusty żółw"));
        }
        let r = p.a.sync();
        assert!(!r.needs_confirmation);
        assert_eq!(r.folders_deleted, 2, "on the server {on_server}");
        let action = if on_server { SyncAction::DeleteFolderLocal } else { SyncAction::DeleteFolderRemote };
        assert_eq!(folder_changes(&r, action), vec!["Pusty żółw", "Pusty żółw/Głębiej"]);
        assert!(!p.server.is_dir("Notatki/Pusty żółw"));
        assert!(!is_local_dir(&p.a, "Pusty żółw"));
        assert!(!exists(&p.a, "Pusty żółw"));
        assert!(!p.a.engine.knows_folder("Pusty żółw"));
        assert!(!p.a.engine.knows_folder("Pusty żółw/Głębiej"));
        assert_eq!(p.b.sync().folders_deleted, 2);
        assert!(!is_local_dir(&p.b, "Pusty żółw"));
        assert_eq!(p.a.sync().change_count(), 0);
        assert_eq!(p.b.sync().change_count(), 0);
        assert!(!p.server.is_dir("Notatki/Pusty żółw"));
    }
}

#[test]
fn folder_emptied_in_the_same_run_is_deleted() {
    for on_server in [false, true] {
        let p = Pair::new(&plus(notes_in("Projekty/Dom", 3, 0), notes_in("", 20, 10)));
        p.settle();
        if on_server {
            p.server.remove("Notatki/Projekty");
        } else {
            assert!(p.a.remove("Projekty"));
        }
        let r = p.a.sync();
        assert!(!r.needs_confirmation);
        assert_eq!(counts(&r), if on_server { c(0, 0, 3, 0, 0, 0, 0) } else { c(0, 0, 0, 3, 0, 0, 0) });
        assert_eq!(r.folders_deleted, 2);
        assert!(!p.server.is_dir("Notatki/Projekty"));
        assert!(!is_local_dir(&p.a, "Projekty"));
        let rb = p.b.sync();
        assert_eq!(counts(&rb), c(0, 0, 3, 0, 0, 0, 0));
        assert_eq!(rb.folders_deleted, 2);
        assert!(!is_local_dir(&p.b, "Projekty"));
        assert_eq!(p.b.trash().len(), 3);
    }
}

#[test]
fn local_folder_holding_unsynced_files_is_kept() {
    let p = Pair::new(&plus(plus(notes_in("Projekty", 2, 0), notes_in("Inne", 2, 0)), notes_in("", 20, 10)));
    p.settle();
    p.server.remove("Notatki/Projekty");
    p.server.remove("Notatki/Inne");
    assert!(p.a.write("Projekty/Nowa — niezsynchronizowana.md", "nowa\n"));
    p.a.write_behind("Inne/.git/config", b"[core]\n");
    let r = p.a.sync();
    assert!(!r.needs_confirmation);
    assert_eq!(counts(&r), c(1, 0, 4, 0, 0, 0, 0));
    assert_eq!(p.server.text("Notatki/Projekty/Nowa — niezsynchronizowana.md").as_deref(), Some("nowa\n"));
    assert!(is_local_dir(&p.a, "Projekty"));
    assert!(p.a.fs.file(&format!("{ROOT}/Inne/.git/config")).is_some());
    assert!(!p.server.is_dir("Notatki/Inne"));
    assert!(p.a.engine.knows_folder("Inne"));
    assert_eq!(p.a.sync().change_count(), 0);
    assert!(!p.server.is_dir("Notatki/Inne"));
    assert!(p.a.fs.remove_dir_all(&format!("{ROOT}/Inne/.git")));
    assert_eq!(p.a.sync().folders_deleted, 1);
    assert!(!is_local_dir(&p.a, "Inne"));
}

#[test]
fn server_folder_holding_unsynced_files_is_kept() {
    let p = Pair::new(&plus(plus(notes_in("Projekty", 2, 0), notes_in("Inne", 2, 0)), notes_in("", 20, 10)));
    p.settle();
    p.server.put_text("Notatki/Projekty/.git/HEAD", "ref: refs/heads/main\n");
    assert!(p.a.remove("Projekty"));
    assert!(p.a.remove("Inne"));
    // Another device adds a note to "Inne" after this device listed the server, before it deletes
    // the folder: the fresh look before the deletion finds it. (The in-memory client lists the
    // whole folder at once: its first PROPFIND of "Inne" is that fresh look.)
    let weak = Rc::downgrade(&p.server);
    p.server.add_hook(Box::new(move |m, path| {
        if m == "PROPFIND" && path == "Notatki/Inne" {
            weak.upgrade().unwrap().put_text("Notatki/Inne/Z telefonu.md", "dopisane\n");
        }
        None
    }));
    let r = p.a.sync();
    assert_eq!(counts(&r), c(0, 0, 0, 4, 0, 0, 0));
    assert_eq!(r.folders_deleted, 0);
    assert!(p.server.text("Notatki/Projekty/.git/HEAD").is_some());
    assert_eq!(p.server.text("Notatki/Inne/Z telefonu.md").as_deref(), Some("dopisane\n"));
    assert_eq!(p.server.requests("DELETE").len(), 4);
    p.server.clear_hooks();
    assert_eq!(counts(&p.a.sync()), c(0, 1, 0, 0, 0, 0, 0));
    assert_eq!(p.a.read("Inne/Z telefonu.md"), "dopisane\n");
    assert!(p.server.text("Notatki/Projekty/.git/HEAD").is_some());
}

#[test]
fn held_mass_deletion_keeps_the_folders_until_confirmed() {
    let p = Pair::new(&plus(notes_in("Archiwum", 12, 0), notes_in("", 8, 20)));
    assert!(create_folder(&p.a, "Archiwum/Puste"));
    p.settle();
    assert!(p.a.remove("Archiwum"));
    let held = p.a.sync();
    assert!(held.needs_confirmation);
    assert_eq!(held.folders_deleted, 0);
    assert!(p.server.is_dir("Notatki/Archiwum/Puste"));
    let confirmed = p.a.sync_with(confirm());
    assert_eq!(counts(&confirmed), c(0, 0, 0, 12, 0, 0, 0));
    assert_eq!(confirmed.folders_deleted, 2);
    assert!(!p.server.is_dir("Notatki/Archiwum"));
    assert!(p.b.sync().needs_confirmation);
    assert!(is_local_dir(&p.b, "Archiwum/Puste"));
    assert_eq!(p.b.sync_with(confirm()).folders_deleted, 2);
    assert!(!is_local_dir(&p.b, "Archiwum"));
}

#[test]
fn network_failure_during_the_folder_pass_is_retried() {
    let p = Pair::new(&notes_in("", 2, 0));
    p.a.sync();
    assert!(create_folder(&p.a, "Pusty A"));
    assert!(create_folder(&p.a, "Pusty B"));
    let failed = std::cell::Cell::new(false);
    p.server.add_hook(Box::new(move |m, _| {
        (m == "MKCOL" && !failed.replace(true)).then(|| WebDavError::make(WebDavErrorCode::Network, "no answer", ""))
    }));
    let r = p.a.sync();
    assert!(r.remote_error.is(WebDavErrorCode::Network));
    assert_eq!(r.folders_created, 0);
    assert!(!p.a.engine.knows_folder("Pusty A"));
    let again = p.a.sync();
    assert!(!again.failed());
    assert_eq!(again.folders_created, 2);
    assert!(p.server.is_dir("Notatki/Pusty A"));
    assert!(p.server.is_dir("Notatki/Pusty B"));
    assert!(p.a.engine.knows_folder("Pusty B"));
}

#[test]
fn reset_forgets_the_folders() {
    let p = Pair::new(&[]);
    assert!(create_folder(&p.a, "Pusty"));
    p.a.sync();
    assert!(p.a.engine.knows_folder("Pusty"));
    p.a.engine.reset_state();
    assert!(!p.a.engine.knows_folder("Pusty"));
    assert!(p.a.remove("Pusty"));
    assert_eq!(p.a.sync().folders_created, 1);
    assert!(is_local_dir(&p.a, "Pusty"));
    assert!(p.server.is_dir("Notatki/Pusty"));
}

// ---- Moves and the deletion guards --------------------------------------------------------------

#[test]
fn folder_rename_is_moved_on_the_server() {
    let p = Pair::new(&plus(
        plus(notes_in("Projekty ąę", 30, 0), notes_in("Projekty ąę/Pod", 5, 40)),
        notes_in("", 5, 50),
    ));
    assert!(create_folder(&p.a, "Projekty ąę/Pusty"));
    p.settle();
    assert!(p.a.rename("Projekty ąę", "Archiwum/Projekty 2026"));
    p.server.clear_log();
    let r = p.a.sync();
    assert!(!r.failed());
    assert!(!r.needs_confirmation);
    assert_eq!(counts(&r), Counts::default());
    assert_eq!(r.folders_moved, 1);
    assert_eq!(
        r.folder_moves,
        vec![SyncFolderMove {
            from: "Projekty ąę".into(),
            to: "Archiwum/Projekty 2026".into()
        }]
    );
    assert_eq!(request_paths(&p.server, "MOVE"), vec!["Projekty ąę"]);
    assert!(p.server.requests("PUT").is_empty());
    assert!(p.server.requests("DELETE").is_empty());
    assert!(p.server.requests("GET").is_empty());
    assert_eq!(p.server.files(FOLDER), p.a.files());
    assert!(p.server.is_dir("Notatki/Archiwum/Projekty 2026/Pusty"));
    assert!(!p.server.is_dir("Notatki/Projekty ąę"));
    let moved = format!("Archiwum/Projekty 2026/{}", note_name(0));
    assert!(p.a.engine.state_of(&moved).is_some());
    assert!(p.a.engine.merge_base_of(&moved).is_some());
    assert!(p.a.engine.state_of(&format!("Projekty ąę/{}", note_name(0))).is_none());
    assert!(p.a.engine.knows_folder("Archiwum/Projekty 2026/Pusty"));
    assert!(!p.a.engine.knows_folder("Projekty ąę/Pusty"));
    p.server.clear_log();
    assert_eq!(p.a.sync().change_count(), 0);
    assert!(p.server.requests("GET").is_empty());
    let rb = p.b.sync();
    assert!(!rb.needs_confirmation);
    assert_eq!(counts(&rb), Counts::default());
    assert_eq!(rb.folders_moved_here, 1);
    assert_eq!(p.b.files(), p.a.files());
    assert!(!is_local_dir(&p.b, "Projekty ąę"));
    assert!(is_local_dir(&p.b, "Archiwum/Projekty 2026/Pusty"));
    assert!(p.b.trash().is_empty());
    assert_eq!(p.b.sync().change_count(), 0);
    assert_eq!(p.a.sync().change_count(), 0);
}

#[test]
fn folder_rename_without_move() {
    for (supports_move, keeps) in [(false, true), (true, false)] {
        let p = Pair::with(
            &plus(notes_in("Projekty", 30, 0), notes_in("", 5, 50)),
            ServerOptions {
                supports_move,
                move_keeps_etags: keeps,
                ..ServerOptions::default()
            },
        );
        p.settle();
        assert!(p.a.rename("Projekty", "Projekty 2026"));
        let r = p.a.sync();
        assert!(!r.needs_confirmation);
        if supports_move {
            assert_eq!(counts(&r), Counts::default());
        } else {
            assert_eq!(counts(&r), c(30, 0, 0, 30, 0, 0, 0));
        }
        assert_eq!(r.folders_moved, i32::from(supports_move));
        assert_eq!(p.server.files(FOLDER), p.a.files());
        assert!(!p.server.is_dir("Notatki/Projekty"));
        assert_eq!(counts(&p.a.sync()), Counts::default());
        let rb = p.b.sync();
        assert!(!rb.needs_confirmation);
        assert_eq!(counts(&rb), c(0, 30, 30, 0, 0, 0, 0));
        assert_eq!(p.b.files(), p.a.files());
        assert!(!is_local_dir(&p.b, "Projekty"));
    }
}

#[test]
fn moving_many_pages_does_not_ask() {
    let p = Pair::new(&plus(notes_in("", 30, 0), notes_in("Inne", 5, 40)));
    p.settle();
    for i in 0..30 {
        let target = if i % 3 == 0 {
            format!("Archiwum/Stara {}", note_name(i))
        } else {
            format!("Archiwum/{}", note_name(i))
        };
        assert!(p.a.rename(&note_name(i), &target));
    }
    p.server.clear_log();
    let r = p.a.sync();
    assert!(!r.needs_confirmation);
    assert_eq!(counts(&r), Counts::default());
    assert_eq!(r.files_moved, 30);
    assert_eq!(p.server.requests("MOVE").len(), 30);
    assert!(p.server.requests("PUT").is_empty());
    assert!(p.server.requests("DELETE").is_empty());
    assert_eq!(p.server.files(FOLDER), p.a.files());
    let rb = p.b.sync();
    assert!(!rb.needs_confirmation);
    assert_eq!(counts(&rb), Counts::default());
    assert_eq!(rb.files_moved_here, 30);
    assert_eq!(p.b.files(), p.a.files());
    assert!(p.b.trash().is_empty());
    assert_eq!(p.a.sync().change_count(), 0);
    assert_eq!(p.b.sync().change_count(), 0);
}

#[test]
fn a_real_mass_deletion_still_asks() {
    for kind in ["replaced", "rewritten", "empty"] {
        let mut files = notes_in("", 5, 50);
        for i in 0..30 {
            files.push((
                format!("Projekty/{}", note_name(i)),
                if kind == "empty" { Vec::new() } else { format!("treść {i}\n").into_bytes() },
            ));
        }
        let p = Pair::new(&files);
        p.settle();
        match kind {
            "replaced" => {
                assert!(p.a.remove("Projekty"));
                for i in 0..30 {
                    assert!(p.a.write(&format!("Nowe/{}", note_name(i)), &format!("zupełnie inna treść {i}\n")));
                }
            }
            "rewritten" => {
                assert!(p.a.fs.rename(&format!("{ROOT}/Projekty"), &format!("{ROOT}/Projekty 2")));
                for i in 0..30 {
                    p.a.write_behind(&format!("Projekty 2/{}", note_name(i)), format!("przepisana {i}\n").as_bytes());
                }
                p.a.rescan();
            }
            _ => {
                assert!(p.a.remove("Projekty"));
                assert!(p.a.write("Pusta.md", ""));
            }
        }
        let r = p.a.sync();
        assert!(r.needs_confirmation, "{kind}");
        assert_eq!(r.folders_moved, 0);
        assert!(p.server.text(&format!("Notatki/Projekty/{}", note_name(0))).is_some());
        p.a.sync_with(confirm());
        assert!(!p.server.is_dir("Notatki/Projekty"), "{kind}");
        let rb = p.b.sync();
        assert!(rb.needs_confirmation);
        assert!(exists(&p.b, &format!("Projekty/{}", note_name(0))));
    }
}

#[test]
fn whole_notebook_in_one_renamed_folder() {
    for (supports_move, keeps, file_ids) in [(true, true, false), (true, false, true), (true, false, false), (false, true, true)] {
        let p = Pair::with(
            &notes_in("Wszystko", 12, 0),
            ServerOptions {
                supports_move,
                move_keeps_etags: keeps,
                file_ids,
                ..ServerOptions::default()
            },
        );
        p.settle();
        assert!(p.a.rename("Wszystko", "Wszystko 2026"));
        let r = p.a.sync();
        assert!(!r.failed(), "{}", r.failure_message());
        assert!(!r.needs_confirmation);
        assert_eq!(p.server.files(FOLDER), p.a.files());
        let rb = p.b.sync();
        assert!(!rb.failed(), "{}", rb.failure_message());
        assert!(!rb.needs_confirmation);
        let proven = supports_move && (keeps || file_ids);
        let what = format!("move {supports_move} keeps {keeps} ids {file_ids}");
        assert_eq!(counts(&rb), if proven { Counts::default() } else { c(0, 12, 12, 0, 0, 0, 0) }, "{what}");
        assert_eq!(rb.folders_moved_here, i32::from(proven), "{what}");
        assert_eq!(p.b.trash().len(), if proven { 0 } else { 12 });
        assert_eq!(p.b.files(), p.a.files());
        assert!(!is_local_dir(&p.b, "Wszystko"));
        assert_eq!(p.b.sync().change_count(), 0);
    }
}

#[test]
fn whole_notebook_renamed_on_the_server_with_an_edit_asks() {
    let p = Pair::new(&notes_in("Wszystko", 12, 0));
    p.settle();
    assert!(p.server.move_node("Notatki/Wszystko", "Notatki/Wszystko 2026"));
    p.server.put_text(&format!("Notatki/Wszystko 2026/{}", note_name(4)), "Poprawione w przeglądarce — źdźbło\n");
    let rb = p.b.sync();
    assert!(!rb.failed(), "{}", rb.failure_message());
    assert_eq!(rb.folders_moved_here, 0);
    assert_eq!(rb.files_moved_here, 0);
    assert_eq!(counts(&rb), c(0, 12, 0, 0, 0, 0, 0));
    assert!(rb.needs_confirmation);
    assert!(p.b.trash().is_empty());
    assert_eq!(p.b.read(&format!("Wszystko 2026/{}", note_name(4))), "Poprawione w przeglądarce — źdźbło\n");
    assert!(exists(&p.b, &format!("Wszystko/{}", note_name(4))));
}

#[test]
fn an_emptied_vault_is_still_refused() {
    let p = Pair::new(&notes_in("Wszystko", 12, 0));
    p.settle();
    assert!(p.a.remove("Wszystko"));
    assert!(p.a.write("Dziennik/2026-10-14.md", "- \n"));
    let r = p.a.sync();
    assert!(r.sync_error.is(SyncErrorCode::LocalEmpty));
    assert_eq!(p.server.files(FOLDER).len(), 12);
    assert_eq!(p.server.requests("PUT").len(), 12);
    assert!(p.server.is_dir("Notatki/Wszystko"));
}
