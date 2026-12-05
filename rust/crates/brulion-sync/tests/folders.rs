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
                format!(
                    "Notatka {i} w „{folder}” — zażółć gęślą jaźń\nDruga linia\nTrzecia linia\n"
                )
                .into_bytes(),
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
    d.fs.metadata(&format!("{ROOT}/{rel}"))
        .is_some_and(|m| m.is_dir())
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
        let refs: Vec<(&str, &[u8])> = files
            .iter()
            .map(|(p, b)| (p.as_str(), b.as_slice()))
            .collect();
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
    assert_eq!(
        folder_changes(&r, SyncAction::CreateFolderRemote),
        vec!["Projekty", "Projekty/Puste ąę"]
    );
    assert_eq!(
        folder_changes(&r, SyncAction::CreateFolderLocal),
        vec!["Z chmury", "Z chmury/Żółw"]
    );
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
        let action = if on_server {
            SyncAction::DeleteFolderLocal
        } else {
            SyncAction::DeleteFolderRemote
        };
        assert_eq!(
            folder_changes(&r, action),
            vec!["Pusty żółw", "Pusty żółw/Głębiej"]
        );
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
        assert_eq!(
            counts(&r),
            if on_server {
                c(0, 0, 3, 0, 0, 0, 0)
            } else {
                c(0, 0, 0, 3, 0, 0, 0)
            }
        );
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
    let p = Pair::new(&plus(
        plus(notes_in("Projekty", 2, 0), notes_in("Inne", 2, 0)),
        notes_in("", 20, 10),
    ));
    p.settle();
    p.server.remove("Notatki/Projekty");
    p.server.remove("Notatki/Inne");
    assert!(p.a.write("Projekty/Nowa — niezsynchronizowana.md", "nowa\n"));
    p.a.write_behind("Inne/.git/config", b"[core]\n");
    let r = p.a.sync();
    assert!(!r.needs_confirmation);
    assert_eq!(counts(&r), c(1, 0, 4, 0, 0, 0, 0));
    assert_eq!(
        p.server
            .text("Notatki/Projekty/Nowa — niezsynchronizowana.md")
            .as_deref(),
        Some("nowa\n")
    );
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
    let p = Pair::new(&plus(
        plus(notes_in("Projekty", 2, 0), notes_in("Inne", 2, 0)),
        notes_in("", 20, 10),
    ));
    p.settle();
    p.server
        .put_text("Notatki/Projekty/.git/HEAD", "ref: refs/heads/main\n");
    assert!(p.a.remove("Projekty"));
    assert!(p.a.remove("Inne"));
    // Another device adds a note to "Inne" after this device listed the server, before it deletes
    // the folder: the fresh look before the deletion finds it. (The in-memory client lists the
    // whole folder at once: its first PROPFIND of "Inne" is that fresh look.)
    let weak = Rc::downgrade(&p.server);
    p.server.add_hook(Box::new(move |m, path| {
        if m == "PROPFIND" && path == "Notatki/Inne" {
            weak.upgrade()
                .unwrap()
                .put_text("Notatki/Inne/Z telefonu.md", "dopisane\n");
        }
        None
    }));
    let r = p.a.sync();
    assert_eq!(counts(&r), c(0, 0, 0, 4, 0, 0, 0));
    assert_eq!(r.folders_deleted, 0);
    assert!(p.server.text("Notatki/Projekty/.git/HEAD").is_some());
    assert_eq!(
        p.server.text("Notatki/Inne/Z telefonu.md").as_deref(),
        Some("dopisane\n")
    );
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
        (m == "MKCOL" && !failed.replace(true))
            .then(|| WebDavError::make(WebDavErrorCode::Network, "no answer", ""))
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
        plus(
            notes_in("Projekty ąę", 30, 0),
            notes_in("Projekty ąę/Pod", 5, 40),
        ),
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
    assert!(
        p.a.engine
            .state_of(&format!("Projekty ąę/{}", note_name(0)))
            .is_none()
    );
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
                if kind == "empty" {
                    Vec::new()
                } else {
                    format!("treść {i}\n").into_bytes()
                },
            ));
        }
        let p = Pair::new(&files);
        p.settle();
        match kind {
            "replaced" => {
                assert!(p.a.remove("Projekty"));
                for i in 0..30 {
                    assert!(p.a.write(
                        &format!("Nowe/{}", note_name(i)),
                        &format!("zupełnie inna treść {i}\n")
                    ));
                }
            }
            "rewritten" => {
                assert!(
                    p.a.fs
                        .rename(&format!("{ROOT}/Projekty"), &format!("{ROOT}/Projekty 2"))
                );
                for i in 0..30 {
                    p.a.write_behind(
                        &format!("Projekty 2/{}", note_name(i)),
                        format!("przepisana {i}\n").as_bytes(),
                    );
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
        assert!(
            p.server
                .text(&format!("Notatki/Projekty/{}", note_name(0)))
                .is_some()
        );
        p.a.sync_with(confirm());
        assert!(!p.server.is_dir("Notatki/Projekty"), "{kind}");
        let rb = p.b.sync();
        assert!(rb.needs_confirmation);
        assert!(exists(&p.b, &format!("Projekty/{}", note_name(0))));
    }
}

#[test]
fn whole_notebook_in_one_renamed_folder() {
    for (supports_move, keeps, file_ids) in [
        (true, true, false),
        (true, false, true),
        (true, false, false),
        (false, true, true),
    ] {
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
        assert_eq!(
            counts(&rb),
            if proven {
                Counts::default()
            } else {
                c(0, 12, 12, 0, 0, 0, 0)
            },
            "{what}"
        );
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
    assert!(
        p.server
            .move_node("Notatki/Wszystko", "Notatki/Wszystko 2026")
    );
    p.server.put_text(
        &format!("Notatki/Wszystko 2026/{}", note_name(4)),
        "Poprawione w przeglądarce — źdźbło\n",
    );
    let rb = p.b.sync();
    assert!(!rb.failed(), "{}", rb.failure_message());
    assert_eq!(rb.folders_moved_here, 0);
    assert_eq!(rb.files_moved_here, 0);
    assert_eq!(counts(&rb), c(0, 12, 0, 0, 0, 0, 0));
    assert!(rb.needs_confirmation);
    assert!(p.b.trash().is_empty());
    assert_eq!(
        p.b.read(&format!("Wszystko 2026/{}", note_name(4))),
        "Poprawione w przeglądarce — źdźbło\n"
    );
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

#[test]
fn a_wiped_server_with_new_files_of_the_same_sizes_is_still_refused() {
    let p = Pair::new(&notes_in("Wszystko", 4, 0));
    p.settle();
    p.server.remove("Notatki/Wszystko");
    for (path, bytes) in notes_in("Inne", 4, 0) {
        let mut other = bytes;
        other[0] = b'n';
        p.server.put_file(&format!("{FOLDER}/{path}"), &other);
    }
    let r = p.a.sync();
    assert!(r.sync_error.is(SyncErrorCode::RemoteEmpty));
    assert_eq!(p.a.trash().len(), 0);
    assert!(exists(&p.a, &format!("Wszystko/{}", note_name(0))));
    assert!(is_local_dir(&p.a, "Wszystko"));
}

// ---- Interleavings --------------------------------------------------------------------------------

#[test]
fn local_rename_while_the_server_copy_was_edited() {
    let p = Pair::new(&plus(notes_in("Projekty", 3, 0), notes_in("", 2, 10)));
    p.settle();
    let old = format!("Projekty/{}", note_name(0));
    assert!(p.b.write(
        &old,
        &format!("{}Dopisane na telefonie ż\n", p.b.read(&old))
    ));
    assert_eq!(counts(&p.b.sync()), c(1, 0, 0, 0, 0, 0, 0));
    assert!(p.a.rename("Projekty", "Projekty 2"));
    let r = p.a.sync();
    assert_eq!(r.folders_moved, 1);
    assert_eq!(counts(&r), c(0, 1, 0, 0, 0, 0, 0));
    let moved = format!("Projekty 2/{}", note_name(0));
    assert!(p.a.read(&moved).ends_with("Dopisane na telefonie ż\n"));
    assert_eq!(p.server.files(FOLDER), p.a.files());
    let rb = p.b.sync();
    assert_eq!(counts(&rb), Counts::default());
    assert_eq!(rb.folders_moved_here, 1);
    assert_eq!(p.b.files(), p.a.files());
}

#[test]
fn local_rename_and_edits_on_both_sides_merge() {
    let p = Pair::new(&plus(notes_in("Projekty", 4, 0), notes_in("", 2, 10)));
    p.settle();
    let old = format!("Projekty/{}", note_name(0));
    let text = p.a.read(&old);
    assert!(p.b.write(&old, &format!("{text}Z telefonu\n")));
    p.b.sync();
    assert!(p.a.rename("Projekty", "Projekty 2"));
    let moved = format!("Projekty 2/{}", note_name(0));
    assert!(p.a.write(&moved, &format!("Na laptopie\n{text}")));
    assert!(p.a.remove(&format!("Projekty 2/{}", note_name(3))));
    let r = p.a.sync();
    assert_eq!(r.folders_moved, 1);
    assert_eq!(r.merged, 1);
    assert_eq!(r.deleted_remote, 1);
    assert!(r.conflicts.is_empty());
    assert_eq!(p.a.read(&moved), format!("Na laptopie\n{text}Z telefonu\n"));
    assert_eq!(p.server.files(FOLDER), p.a.files());
    p.b.sync();
    assert_eq!(p.b.files(), p.a.files());
}

#[test]
fn local_rename_while_the_server_deleted_a_note() {
    let p = Pair::new(&plus(notes_in("Projekty", 4, 0), notes_in("", 2, 10)));
    p.settle();
    assert!(p.b.remove(&format!("Projekty/{}", note_name(0))));
    assert_eq!(counts(&p.b.sync()), c(0, 0, 0, 1, 0, 0, 0));
    assert!(p.a.rename("Projekty", "Projekty 2"));
    let r = p.a.sync();
    assert!(!r.needs_confirmation);
    assert_eq!(r.folders_moved, 0);
    assert_eq!(r.files_moved, 3);
    assert_eq!(counts(&r), c(1, 0, 0, 0, 0, 0, 0));
    assert!(exists(&p.a, &format!("Projekty 2/{}", note_name(0))));
    assert_eq!(p.server.files(FOLDER), p.a.files());
    assert!(!p.server.is_dir("Notatki/Projekty"));
    p.b.sync();
    assert_eq!(p.b.files(), p.a.files());
}

/// The kinds of server for the renames done on the server: (file ids, MOVE keeps ETags, adopted).
const SERVER_ROWS: [(bool, bool, bool); 4] = [
    (true, true, true),
    (true, false, true),
    (false, true, true),
    (false, false, false),
];

fn row_options(file_ids: bool, keeps: bool) -> ServerOptions {
    ServerOptions {
        file_ids,
        move_keeps_etags: keeps,
        ..ServerOptions::default()
    }
}

#[test]
fn server_rename_while_the_local_copy_was_edited() {
    for (file_ids, keeps, adopted) in SERVER_ROWS {
        let p = Pair::with(
            &plus(notes_in("Projekty", 3, 0), notes_in("", 2, 10)),
            row_options(file_ids, keeps),
        );
        p.settle();
        assert!(p.b.rename("Projekty", "Projekty 2"));
        assert_eq!(p.b.sync().folders_moved, 1);
        let old = format!("Projekty/{}", note_name(0));
        let moved = format!("Projekty 2/{}", note_name(0));
        let edited = format!("{}Poprawka z laptopa — żółw\n", p.a.read(&old));
        assert!(p.a.write(&old, &edited));
        let r = p.a.sync();
        let what = format!("ids {file_ids} keeps {keeps}");
        assert!(!r.needs_confirmation, "{what}");
        if adopted {
            assert_eq!(counts(&r), c(1, 0, 0, 0, 0, 0, 0), "{what}");
            assert_eq!(r.folders_moved_here, 1);
            assert_eq!(p.a.read(&moved), edited);
            assert_eq!(
                p.server.text(&format!("{FOLDER}/{moved}")),
                Some(edited.clone())
            );
            assert!(!is_local_dir(&p.a, "Projekty"));
            assert!(!p.server.is_dir("Notatki/Projekty"));
        } else {
            assert_eq!(counts(&r), c(1, 3, 2, 0, 0, 0, 0), "{what}");
            assert_eq!(p.a.read(&old), edited);
            assert_eq!(
                p.server.text(&format!("{FOLDER}/{old}")),
                Some(edited.clone())
            );
            assert!(exists(&p.a, &moved));
        }
        assert_eq!(p.server.files(FOLDER), p.a.files());
        p.b.sync();
        assert_eq!(p.b.files(), p.a.files());
    }
}

#[test]
fn server_rename_carries_unsynced_files_along() {
    for (file_ids, keeps, adopted) in SERVER_ROWS {
        let p = Pair::with(
            &plus(
                plus(notes_in("Projekty", 3, 0), notes_in("Dom", 3, 10)),
                notes_in("", 2, 20),
            ),
            row_options(file_ids, keeps),
        );
        p.settle();
        assert!(p.b.rename("Projekty", "Projekty 2"));
        assert!(p.b.rename("Dom", "Dom 2"));
        assert_eq!(p.b.sync().folders_moved, 2);
        assert!(p.a.write("Projekty/Nowa z laptopa.md", "nowa\n"));
        p.a.write_behind("Dom/.DS_Store", b"Bud1");
        let r = p.a.sync();
        let what = format!("ids {file_ids} keeps {keeps}");
        assert!(!r.needs_confirmation, "{what}");
        let store = if adopted {
            assert_eq!(counts(&r), c(1, 0, 0, 0, 0, 0, 0), "{what}");
            assert_eq!(r.folders_moved_here, 2);
            assert_eq!(
                p.server
                    .text("Notatki/Projekty 2/Nowa z laptopa.md")
                    .as_deref(),
                Some("nowa\n")
            );
            assert!(p.a.fs.file(&format!("{ROOT}/Dom 2/.DS_Store")).is_some());
            assert!(!is_local_dir(&p.a, "Projekty"));
            assert!(!is_local_dir(&p.a, "Dom"));
            assert!(p.a.trash().is_empty());
            "Dom 2/.DS_Store"
        } else {
            assert_eq!(counts(&r), c(1, 6, 6, 0, 0, 0, 0), "{what}");
            assert_eq!(
                p.server
                    .text("Notatki/Projekty/Nowa z laptopa.md")
                    .as_deref(),
                Some("nowa\n")
            );
            assert!(p.a.fs.file(&format!("{ROOT}/Dom/.DS_Store")).is_some());
            assert_eq!(r.folders_deleted, 0);
            "Dom/.DS_Store"
        };
        assert!(!p.server.is_dir("Notatki/Dom"));
        let mut synced = p.a.files();
        assert!(synced.remove(store).is_some());
        assert_eq!(p.server.files(FOLDER), synced);
        for i in 0..3 {
            assert!(exists(&p.a, &format!("Projekty 2/{}", note_name(i))));
            assert!(exists(&p.a, &format!("Dom 2/{}", note_name(10 + i))));
        }
    }
}

#[test]
fn both_devices_rename_the_same_folder() {
    let p = Pair::new(&plus(notes_in("Projekty", 3, 0), notes_in("", 2, 10)));
    p.settle();
    assert!(p.a.rename("Projekty", "Projekty A"));
    assert!(p.b.rename("Projekty", "Projekty B"));
    assert_eq!(p.a.sync().folders_moved, 1);
    let rb = p.b.sync();
    assert!(!rb.failed());
    assert!(!rb.needs_confirmation);
    assert_eq!(rb.folders_moved, 0);
    assert_eq!(counts(&rb), c(3, 3, 0, 0, 0, 0, 0));
    assert!(!p.a.sync().needs_confirmation);
    assert_eq!(p.a.files(), p.b.files());
    assert_eq!(p.server.files(FOLDER), p.a.files());
    for folder in ["Projekty A/", "Projekty B/"] {
        for i in 0..3 {
            assert!(exists(&p.a, &format!("{folder}{}", note_name(i))));
        }
    }
    assert!(!is_local_dir(&p.a, "Projekty"));
    assert!(!p.server.is_dir("Notatki/Projekty"));
}

#[test]
fn case_only_folder_rename() {
    for (other_notes, supports_move) in [(true, true), (false, true), (false, false)] {
        let mut files = notes_in("projekty", 12, 0);
        if other_notes {
            files.extend(notes_in("", 2, 20));
        }
        let p = Pair::with(
            &files,
            ServerOptions {
                supports_move,
                ..ServerOptions::default()
            },
        );
        p.settle();
        assert!(p.a.rename("projekty", "Projekty"));
        let r = p.a.sync();
        assert!(!r.failed(), "{}", r.failure_message());
        assert!(!r.needs_confirmation);
        assert_eq!(r.folders_moved, i32::from(supports_move));
        assert_eq!(p.server.files(FOLDER), p.a.files());
        assert!(!p.server.is_dir("Notatki/projekty"));
        let rb = p.b.sync();
        assert!(!rb.failed(), "{}", rb.failure_message());
        assert!(!rb.needs_confirmation);
        // Case-sensitive storage (MemFs): renamed here too when the server's MOVE kept the ETags.
        assert_eq!(
            counts(&rb),
            if supports_move {
                Counts::default()
            } else {
                c(0, 12, 12, 0, 0, 0, 0)
            }
        );
        assert_eq!(rb.folders_moved_here, i32::from(supports_move));
        assert_eq!(p.b.files(), p.a.files());
        assert!(!is_local_dir(&p.b, "projekty"));
        assert_eq!(p.b.sync().change_count(), 0);
    }
}

#[test]
fn case_only_rename_of_an_empty_folder() {
    for on_server in [false, true] {
        let p = Pair::new(&notes_in("", 2, 0));
        assert!(create_folder(&p.a, "projekty"));
        p.a.sync();
        assert!(p.a.engine.knows_folder("projekty"));
        if on_server {
            assert!(p.server.move_node("Notatki/projekty", "Notatki/Projekty"));
        } else {
            assert!(p.a.rename("projekty", "Projekty"));
        }
        let r = p.a.sync();
        assert!(!r.failed());
        let (deleted, created) = if on_server {
            (SyncAction::DeleteFolderLocal, SyncAction::CreateFolderLocal)
        } else {
            (
                SyncAction::DeleteFolderRemote,
                SyncAction::CreateFolderRemote,
            )
        };
        assert_eq!(
            folder_changes(&r, deleted),
            vec!["projekty"],
            "on the server {on_server}"
        );
        assert_eq!(folder_changes(&r, created), vec!["Projekty"]);
        assert!(!is_local_dir(&p.a, "projekty"));
        assert!(is_local_dir(&p.a, "Projekty"));
        assert!(!p.server.is_dir("Notatki/projekty"));
        assert!(p.server.is_dir("Notatki/Projekty"));
        assert_eq!(p.a.sync().change_count(), 0);
    }
}

#[test]
fn case_only_file_renames_are_not_deletions() {
    let p = Pair::new(&plus(notes_in("", 12, 0), notes_in("Inne", 2, 20)));
    p.settle();
    for i in 0..12 {
        assert!(p.a.rename(&note_name(i), &note_name(i).replace("Notatka", "notatka")));
    }
    let r = p.a.sync();
    assert!(!r.needs_confirmation);
    assert_eq!(r.files_moved, 12);
    assert_eq!(p.server.files(FOLDER), p.a.files());
    let rb = p.b.sync();
    assert!(!rb.needs_confirmation);
    assert_eq!(counts(&rb), Counts::default());
    assert_eq!(rb.files_moved_here, 12);
    assert!(p.b.trash().is_empty());
    assert_eq!(p.b.files(), p.a.files());
}

#[test]
fn rename_and_a_conflict_keep_both_versions() {
    let p = Pair::new(&plus(notes_in("Projekty", 2, 0), notes_in("", 2, 10)));
    p.settle();
    let old = format!("Projekty/{}", note_name(0));
    let text = p.a.read(&old);
    assert!(p.b.write(&old, &text.replace("Druga linia", "Druga linia z telefonu")));
    p.b.sync();
    assert!(p.a.rename("Projekty", "Projekty 2"));
    let moved = format!("Projekty 2/{}", note_name(0));
    assert!(p.a.write(
        &moved,
        &text.replace("Druga linia", "Druga linia z laptopa")
    ));
    let r = p.a.sync();
    assert_eq!(r.folders_moved, 1);
    assert_eq!(r.conflicts, vec![moved.clone()]);
    assert_eq!(r.conflict_copies.len(), 1);
    assert!(p.a.read(&moved).contains("z laptopa"));
    assert!(r.conflict_copies[0].starts_with("Projekty 2/"));
    assert!(p.a.read(&r.conflict_copies[0]).contains("z telefonu"));
    assert_eq!(p.server.files(FOLDER), p.a.files());
    p.b.sync();
    assert_eq!(p.b.files(), p.a.files());
    assert!(p.b.rename("Projekty 2", "Archiwum/Projekty"));
    p.server.clear_log();
    assert_eq!(p.b.sync().folders_moved, 1);
    assert!(p.server.requests("PUT").is_empty());
    p.a.sync();
    assert_eq!(p.a.files(), p.b.files());
    assert_eq!(p.server.files(FOLDER), p.a.files());
    assert!(!is_local_dir(&p.a, "Projekty 2"));
}

#[test]
fn cancelled_after_the_move_resumes() {
    let p = Rc::new(Pair::new(&plus(
        notes_in("Projekty", 12, 0),
        notes_in("", 2, 20),
    )));
    p.settle();
    assert!(p.a.rename("Projekty", "Archiwum"));
    assert!(p.a.write("Archiwum/Nowa.md", "nowa\n"));
    let weak = Rc::downgrade(&p);
    p.server.add_hook(Box::new(move |m, _| {
        if m == "MOVE"
            && let Some(p) = weak.upgrade()
        {
            p.a.engine.cancel(); // the MOVE itself goes through
        }
        None
    }));
    let r = p.a.sync();
    assert!(r.cancelled);
    assert_eq!(r.folders_moved, 1);
    p.server.clear_hooks();
    assert_eq!(counts(&p.a.sync()), c(1, 0, 0, 0, 0, 0, 0));
    assert_eq!(p.server.files(FOLDER), p.a.files());
    let rb = p.b.sync();
    assert_eq!(counts(&rb), c(0, 1, 0, 0, 0, 0, 0));
    assert_eq!(rb.folders_moved_here, 1);
    assert_eq!(p.b.files(), p.a.files());
}

#[test]
fn unsynced_content_of_a_moved_folder_travels_along() {
    let p = Pair::new(&plus(notes_in("Projekty", 3, 0), notes_in("", 2, 10)));
    p.settle();
    p.server.put_text("Notatki/Projekty/.git/HEAD", "ref\n");
    p.a.write_behind("Projekty/.git/HEAD", b"ref\n");
    assert!(p.a.rename("Projekty", "Projekty 2"));
    assert_eq!(p.a.sync().folders_moved, 1);
    assert_eq!(
        p.server.text("Notatki/Projekty 2/.git/HEAD").as_deref(),
        Some("ref\n")
    );
    assert!(!p.server.is_dir("Notatki/Projekty"));
}

#[test]
fn empty_folder_renamed() {
    let p = Pair::new(&notes_in("", 2, 0));
    assert!(create_folder(&p.a, "Pusty"));
    p.settle();
    assert!(p.a.rename("Pusty", "Pusty 2"));
    let r = p.a.sync();
    assert_eq!(
        folder_changes(&r, SyncAction::DeleteFolderRemote),
        vec!["Pusty"]
    );
    assert_eq!(
        folder_changes(&r, SyncAction::CreateFolderRemote),
        vec!["Pusty 2"]
    );
    let rb = p.b.sync();
    assert_eq!(
        folder_changes(&rb, SyncAction::DeleteFolderLocal),
        vec!["Pusty"]
    );
    assert_eq!(
        folder_changes(&rb, SyncAction::CreateFolderLocal),
        vec!["Pusty 2"]
    );
    assert!(is_local_dir(&p.b, "Pusty 2"));
    assert!(!is_local_dir(&p.b, "Pusty"));
}

#[test]
fn move_answered_too_late_loses_nothing() {
    let p = Pair::new(&plus(notes_in("Projekty", 12, 0), notes_in("", 2, 20)));
    p.settle();
    assert!(p.a.rename("Projekty", "Archiwum"));
    let weak = Rc::downgrade(&p.server);
    p.server.add_hook(Box::new(move |m, _| {
        if m != "MOVE" {
            return None;
        }
        weak.upgrade()
            .unwrap()
            .move_node("Notatki/Projekty", "Notatki/Archiwum");
        Some(WebDavError::make(WebDavErrorCode::Network, "no answer", ""))
    }));
    let failed = p.a.sync();
    assert!(failed.remote_error.is(WebDavErrorCode::Network));
    p.server.clear_hooks();
    let r = p.a.sync();
    assert!(!r.failed());
    assert!(!r.needs_confirmation);
    assert_eq!(counts(&r), Counts::default());
    assert!(r.conflict_copies.is_empty());
    assert_eq!(p.server.requests("PUT").len(), 14);
    assert_eq!(p.server.files(FOLDER), p.a.files());
    assert!(
        p.a.engine
            .state_of(&format!("Archiwum/{}", note_name(0)))
            .is_some()
    );
    assert!(
        p.a.engine
            .state_of(&format!("Projekty/{}", note_name(0)))
            .is_none()
    );
    let rb = p.b.sync();
    assert_eq!(counts(&rb), Counts::default());
    assert_eq!(rb.folders_moved_here, 1);
    assert_eq!(p.b.files(), p.a.files());
}

#[test]
fn new_name_taken_meanwhile_falls_back() {
    let p = Pair::new(&plus(notes_in("Projekty", 12, 0), notes_in("", 2, 20)));
    p.settle();
    assert!(p.a.rename("Projekty", "Archiwum"));
    let weak = Rc::downgrade(&p.server);
    let once = std::cell::Cell::new(true);
    p.server.add_hook(Box::new(move |m, _| {
        if m == "MOVE" && once.replace(false) {
            weak.upgrade()
                .unwrap()
                .put_text("Notatki/Archiwum/Z telefonu.md", "obcy\n");
        }
        None
    }));
    let r = p.a.sync();
    assert!(!r.needs_confirmation);
    assert_eq!(r.folders_moved, 0);
    assert_eq!(r.files_moved, 12);
    assert_eq!(counts(&r), Counts::default());
    assert_eq!(
        p.server.text("Notatki/Archiwum/Z telefonu.md").as_deref(),
        Some("obcy\n")
    );
    assert_eq!(counts(&p.a.sync()), c(0, 1, 0, 0, 0, 0, 0));
    assert_eq!(p.server.files(FOLDER), p.a.files());
    assert!(!p.server.is_dir("Notatki/Projekty"));
}

#[test]
fn rename_into_new_folders_and_partial_moves() {
    let p = Pair::new(&plus(
        plus(notes_in("Projekty", 4, 0), notes_in("Dom", 4, 10)),
        notes_in("", 2, 20),
    ));
    p.settle();
    assert!(p.a.rename("Projekty", "Archiwum/2026/Projekty"));
    assert!(p.a.rename(
        &format!("Dom/{}", note_name(10)),
        &format!("Ogród/{}", note_name(10))
    ));
    assert!(p.a.rename(
        &format!("Dom/{}", note_name(11)),
        &format!("Ogród/{}", note_name(11))
    ));
    let r = p.a.sync();
    let mv = |from: String, to: String| SyncFolderMove { from, to };
    assert_eq!(
        r.folder_moves,
        vec![mv("Projekty".into(), "Archiwum/2026/Projekty".into())]
    );
    assert_eq!(
        r.file_moves,
        vec![
            mv(
                format!("Dom/{}", note_name(10)),
                format!("Ogród/{}", note_name(10))
            ),
            mv(
                format!("Dom/{}", note_name(11)),
                format!("Ogród/{}", note_name(11))
            )
        ]
    );
    assert_eq!(counts(&r), Counts::default());
    assert_eq!(p.server.files(FOLDER), p.a.files());
    assert!(p.server.is_dir("Notatki/Dom"));
    let rb = p.b.sync();
    assert_eq!(counts(&rb), Counts::default());
    assert_eq!(rb.local_folder_moves, r.folder_moves);
    assert_eq!(rb.local_file_moves, r.file_moves);
    assert_eq!(p.b.files(), p.a.files());
}

#[test]
fn folder_changes_are_counted() {
    let p = Pair::new(&notes_in("Projekty", 3, 0));
    p.settle();
    assert!(p.a.rename("Projekty", "Projekty 2"));
    assert!(create_folder(&p.a, "Pusty"));
    let r = p.a.sync();
    assert_eq!(r.folders_moved, 1);
    assert_eq!(r.folders_created, 1);
    assert_eq!(r.change_count(), 2);
}

// ---- Renames on the server ------------------------------------------------------------------------

#[test]
fn server_folder_rename_is_renamed_here() {
    for (file_ids, keeps, adopted) in SERVER_ROWS {
        let p = Pair::with(
            &plus(
                plus(
                    notes_in("Projekty ąę", 30, 0),
                    notes_in("Projekty ąę/Pod", 5, 40),
                ),
                notes_in("", 5, 50),
            ),
            row_options(file_ids, keeps),
        );
        assert!(create_folder(&p.a, "Projekty ąę/Pusty"));
        p.settle();
        assert!(p.a.rename("Projekty ąę", "Archiwum/Projekty 2026"));
        assert_eq!(p.a.sync().folders_moved, 1);
        p.b.changes.borrow_mut().clear();
        p.server.clear_log();
        let rb = p.b.sync();
        let what = format!("ids {file_ids} keeps {keeps}");
        assert!(!rb.failed(), "{}", rb.failure_message());
        assert!(!rb.needs_confirmation, "{what}");
        assert_eq!(p.b.files(), p.a.files(), "{what}");
        assert!(!is_local_dir(&p.b, "Projekty ąę"));
        assert!(is_local_dir(&p.b, "Archiwum/Projekty 2026/Pusty"));
        if !adopted {
            assert_eq!(counts(&rb), c(0, 35, 35, 0, 0, 0, 0), "{what}");
            assert_eq!(rb.folders_moved_here, 0);
            assert_eq!(p.b.trash().len(), 35);
            assert!(sync_renames(&p.b).is_empty());
            assert_eq!(p.b.sync().change_count(), 0);
            continue;
        }
        assert_eq!(counts(&rb), Counts::default(), "{what}");
        assert_eq!(rb.folders_moved_here, 1);
        assert_eq!(
            rb.local_folder_moves,
            vec![SyncFolderMove {
                from: "Projekty ąę".into(),
                to: "Archiwum/Projekty 2026".into()
            }]
        );
        assert_eq!(
            folder_changes(&rb, SyncAction::MoveLocal),
            vec!["Archiwum/Projekty 2026"]
        );
        assert!(folder_changes(&rb, SyncAction::DeleteFolderLocal).is_empty());
        if keeps {
            assert!(p.server.requests("GET").is_empty(), "{what}");
        }
        assert!(p.server.requests("PUT").is_empty());
        assert!(p.server.requests("DELETE").is_empty());
        assert!(p.b.trash().is_empty());
        let moved = format!("Archiwum/Projekty 2026/Pod/{}", note_name(40));
        assert!(p.b.engine.state_of(&moved).is_some());
        assert!(p.b.engine.merge_base_of(&moved).is_some());
        assert!(
            p.b.engine
                .state_of(&format!("Projekty ąę/Pod/{}", note_name(40)))
                .is_none()
        );
        assert!(p.b.engine.knows_folder("Archiwum/Projekty 2026/Pusty"));
        assert!(!p.b.engine.knows_folder("Projekty ąę"));
        let renames = sync_renames(&p.b);
        assert_eq!(renames.len(), 35, "{what}");
        assert_eq!(
            renames.get(&moved).cloned(),
            Some(format!("Projekty ąę/Pod/{}", note_name(40)))
        );
        assert_eq!(p.b.sync().change_count(), 0);
        assert_eq!(p.a.sync().change_count(), 0);
    }
}

#[test]
fn server_rename_and_edits_on_both_sides_merge() {
    for file_ids in [true, false] {
        let p = Pair::with(
            &plus(notes_in("Projekty", 4, 0), notes_in("", 2, 10)),
            ServerOptions {
                file_ids,
                ..ServerOptions::default()
            },
        );
        p.settle();
        let old = format!("Projekty/{}", note_name(0));
        let moved = format!("Projekty 2/{}", note_name(0));
        let text = p.a.read(&old);
        assert!(p.a.write(&old, &format!("Na laptopie ą\n{text}")));
        assert!(p.server.move_node("Notatki/Projekty", "Notatki/Projekty 2"));
        p.server.put_text(
            &format!("{FOLDER}/{moved}"),
            &format!("{text}Dopisane na telefonie ż\n"),
        );
        let r = p.a.sync();
        assert!(!r.failed(), "{}", r.failure_message());
        assert_eq!(r.folders_moved_here, 1, "ids {file_ids}");
        assert_eq!(counts(&r), c(0, 0, 0, 0, 1, 0, 0));
        assert!(r.conflict_copies.is_empty());
        assert_eq!(
            p.a.read(&moved),
            format!("Na laptopie ą\n{text}Dopisane na telefonie ż\n")
        );
        assert_eq!(p.server.files(FOLDER), p.a.files());
        assert!(!is_local_dir(&p.a, "Projekty"));
        assert!(p.a.trash().is_empty());
    }
}

#[test]
fn server_rename_target_taken_here() {
    let p = Pair::with(
        &plus(notes_in("Projekty", 3, 0), notes_in("", 2, 10)),
        ServerOptions {
            file_ids: true,
            ..ServerOptions::default()
        },
    );
    p.settle();
    assert!(p.server.move_node("Notatki/Projekty", "Notatki/Projekty 2"));
    assert!(p.a.write("Projekty 2/Moja notatka ł.md", "tylko tutaj\n"));
    let r = p.a.sync();
    assert!(!r.failed(), "{}", r.failure_message());
    assert_eq!(r.folders_moved_here, 0);
    assert_eq!(r.files_moved_here, 3);
    assert_eq!(counts(&r), c(1, 0, 0, 0, 0, 0, 0));
    assert_eq!(p.a.read("Projekty 2/Moja notatka ł.md"), "tylko tutaj\n");
    assert!(p.a.trash().is_empty());
    assert!(!is_local_dir(&p.a, "Projekty"));
    assert_eq!(p.server.files(FOLDER), p.a.files());
    assert_eq!(p.a.sync().change_count(), 0);
}

#[test]
fn a_server_folder_rebuilt_from_copies_is_not_a_rename() {
    for file_ids in [true, false] {
        let p = Pair::with(
            &plus(notes_in("Projekty", 12, 0), notes_in("", 2, 20)),
            ServerOptions {
                file_ids,
                ..ServerOptions::default()
            },
        );
        p.settle();
        let before = p.server.files("Notatki/Projekty");
        p.server.remove("Notatki/Projekty");
        for (name, text) in &before {
            p.server.put_text(&format!("Notatki/Kopia/{name}"), text);
        }
        let r = p.a.sync();
        assert!(!r.failed(), "{}", r.failure_message());
        assert_eq!(r.folders_moved_here, 0);
        assert_eq!(r.files_moved_here, 0);
        assert!(sync_renames(&p.a).is_empty());
        assert_eq!(counts(&r), c(0, 12, 12, 0, 0, 0, 0), "ids {file_ids}");
        assert_eq!(p.a.trash().len(), 12);
        assert_eq!(p.server.files(FOLDER), p.a.files());
    }
}

#[test]
fn nested_server_renames() {
    for (in_a, in_x) in [(4, 2), (2, 4), (1, 6)] {
        let p = Pair::new(&plus(
            plus(notes_in("A ą", in_a, 0), notes_in("A ą/x", in_x, 10)),
            notes_in("", 2, 20),
        ));
        p.settle();
        assert!(p.a.write("A ą/nowa źdźbło.md", "jeszcze nie wysłana\n"));
        assert!(p.server.move_node("Notatki/A ą", "Notatki/B ę"));
        assert!(p.server.move_node("Notatki/B ę/x", "Notatki/C/x"));
        let r = p.a.sync();
        assert!(!r.failed(), "{}", r.failure_message());
        assert_eq!(counts(&r), c(1, 0, 0, 0, 0, 0, 0), "{in_a} {in_x}");
        let done: Vec<String> = r
            .local_folder_moves
            .iter()
            .map(|m| format!("{} -> {}", m.from, m.to))
            .collect();
        assert_eq!(done, vec!["A ą -> B ę", "B ę/x -> C/x"], "{in_a} {in_x}");
        assert_eq!(r.folders_moved_here, 2);
        assert_eq!(r.files_moved_here, 0);
        assert!(p.a.trash().is_empty());
        assert!(!is_local_dir(&p.a, "A ą"));
        assert_eq!(
            p.server.text("Notatki/B ę/nowa źdźbło.md").as_deref(),
            Some("jeszcze nie wysłana\n")
        );
        assert_eq!(p.server.files(FOLDER), p.a.files());
        assert_eq!(p.a.sync().change_count(), 0);
    }
}

#[test]
fn nested_local_renames() {
    let p = Pair::new(&plus(
        plus(notes_in("A ą", 1, 0), notes_in("A ą/x", 6, 10)),
        notes_in("", 2, 20),
    ));
    p.settle();
    assert!(p.b.write("A ą/z telefonu ż.md", "z telefonu\n"));
    assert_eq!(counts(&p.b.sync()), c(1, 0, 0, 0, 0, 0, 0));
    assert!(p.a.rename("A ą", "B ę"));
    assert!(p.a.rename("B ę/x", "C/x"));
    p.server.clear_log();
    let r = p.a.sync();
    assert!(!r.failed(), "{}", r.failure_message());
    assert_eq!(
        r.folder_moves,
        vec![SyncFolderMove {
            from: "A ą".into(),
            to: "B ę".into()
        }]
    );
    assert_eq!(r.files_moved, 6);
    assert_eq!(counts(&r), c(0, 1, 0, 0, 0, 0, 0));
    assert!(p.server.requests("PUT").is_empty());
    assert_eq!(p.a.read("B ę/z telefonu ż.md"), "z telefonu\n");
    assert_eq!(p.server.files(FOLDER), p.a.files());
    assert_eq!(p.a.sync().change_count(), 0);
}

#[test]
fn remote_ids_are_backfilled() {
    let p = Pair::with(
        &notes_in("Źródła", 3, 0),
        ServerOptions {
            file_ids: true,
            ..ServerOptions::default()
        },
    );
    p.a.sync();
    let paths: Vec<String> = p.a.files().keys().cloned().collect();
    for path in &paths {
        assert!(p.a.engine.state_of(path).unwrap().remote_id.is_empty());
    }
    p.server.clear_log();
    assert_eq!(p.a.sync().change_count(), 0);
    assert_eq!(
        p.server.requests("PROPFIND").len(),
        p.server.requests("").len()
    );
    for path in &paths {
        let id = p.server.file_id(&format!("{FOLDER}/{path}"));
        assert!(!id.is_empty());
        assert_eq!(p.a.engine.state_of(path).unwrap().remote_id, id);
    }
    p.b.sync();
    assert_eq!(
        p.b.engine.state_of(&paths[0]).unwrap().remote_id,
        p.server.file_id(&format!("{FOLDER}/{}", paths[0]))
    );
}

// ---- Pages renamed --------------------------------------------------------------------------------

#[test]
fn server_page_rename_is_renamed_here() {
    for (file_ids, keeps, adopted) in SERVER_ROWS {
        let mut files = notes_in("", 4, 0);
        files.push(("Stara nazwa ąę.md".into(), "treść ąę\n".as_bytes().to_vec()));
        let p = Pair::with(&files, row_options(file_ids, keeps));
        p.settle();
        assert!(p.server.move_node(
            "Notatki/Stara nazwa ąę.md",
            "Notatki/Projekty/Nowa nazwa żółw.md"
        ));
        p.b.changes.borrow_mut().clear();
        let rb = p.b.sync();
        let what = format!("ids {file_ids} keeps {keeps}");
        assert!(!rb.failed(), "{}", rb.failure_message());
        assert_eq!(p.server.files(FOLDER), p.b.files());
        assert_eq!(p.b.read("Projekty/Nowa nazwa żółw.md"), "treść ąę\n");
        if !adopted {
            assert_eq!(counts(&rb), c(0, 1, 1, 0, 0, 0, 0), "{what}");
            assert_eq!(p.b.trash().len(), 1);
            continue;
        }
        assert_eq!(counts(&rb), Counts::default(), "{what}");
        assert_eq!(rb.files_moved_here, 1);
        assert_eq!(
            rb.local_file_moves,
            vec![SyncFolderMove {
                from: "Stara nazwa ąę.md".into(),
                to: "Projekty/Nowa nazwa żółw.md".into()
            }]
        );
        let mut expected = BTreeMap::new();
        expected.insert(
            "Projekty/Nowa nazwa żółw.md".to_owned(),
            "Stara nazwa ąę.md".to_owned(),
        );
        assert_eq!(sync_renames(&p.b), expected);
        assert!(p.b.trash().is_empty());
        assert!(
            p.b.engine
                .merge_base_of("Projekty/Nowa nazwa żółw.md")
                .is_some()
        );
        assert_eq!(p.b.sync().change_count(), 0);
    }
}

#[test]
fn server_page_rename_while_edited_here() {
    let p = Pair::with(
        &notes_in("", 4, 0),
        ServerOptions {
            file_ids: true,
            ..ServerOptions::default()
        },
    );
    p.settle();
    let old = note_name(1);
    let edited = format!("{}Dopisane na laptopie — ćma\n", p.a.read(&old));
    assert!(p.a.write(&old, &edited));
    assert!(
        p.server
            .move_node(&format!("{FOLDER}/{old}"), "Notatki/Przemianowana ń.md")
    );
    let r = p.a.sync();
    assert_eq!(r.files_moved_here, 1);
    assert_eq!(counts(&r), c(1, 0, 0, 0, 0, 0, 0));
    assert_eq!(p.server.text("Notatki/Przemianowana ń.md"), Some(edited));
    assert!(!exists(&p.a, &old));
    assert_eq!(p.server.files(FOLDER), p.a.files());
}

#[test]
fn page_renamed_here_is_moved_on_the_server() {
    let p = Pair::new(&plus(notes_in("", 4, 0), notes_in("Dom", 2, 10)));
    p.settle();
    let old = note_name(0);
    let newer = format!("{}Z telefonu — gęś\n", p.b.read(&old));
    assert!(p.b.write(&old, &newer));
    assert_eq!(counts(&p.b.sync()), c(1, 0, 0, 0, 0, 0, 0));
    assert!(p.a.rename(&old, "Dom/Nowe miejsce ź.md"));
    p.server.clear_log();
    let r = p.a.sync();
    assert_eq!(
        r.file_moves,
        vec![SyncFolderMove {
            from: old.clone(),
            to: "Dom/Nowe miejsce ź.md".into()
        }]
    );
    assert_eq!(
        folder_changes(&r, SyncAction::MoveFileRemote),
        vec!["Dom/Nowe miejsce ź.md"]
    );
    assert_eq!(counts(&r), c(0, 1, 0, 0, 0, 0, 0));
    assert_eq!(request_paths(&p.server, "MOVE"), vec![old.clone()]);
    assert!(p.server.requests("PUT").is_empty());
    assert!(p.server.requests("DELETE").is_empty());
    assert_eq!(p.a.read("Dom/Nowe miejsce ź.md"), newer);
    assert_eq!(p.server.files(FOLDER), p.a.files());
    let rb = p.b.sync();
    assert_eq!(rb.files_moved_here, 1);
    assert_eq!(counts(&rb), Counts::default());
    assert_eq!(p.b.files(), p.a.files());
}

#[test]
fn look_alike_pages_are_not_moved() {
    let same = "# Szablon\n- [ ] zadanie ą\n".as_bytes().to_vec();
    let p = Pair::new(&[
        ("Szablon 1.md".into(), same.clone()),
        ("Szablon 2.md".into(), same),
        ("Plan.md".into(), b"plan\n".to_vec()),
        ("inna.md".into(), b"x\n".to_vec()),
        ("Dom/x.md".into(), b"y\n".to_vec()),
    ]);
    p.settle();
    let behind = |from: &str, to: &str| {
        p.a.fs
            .rename(&format!("{ROOT}/{from}"), &format!("{ROOT}/{to}"))
    };
    assert!(behind("Szablon 1.md", "Nowy A.md"));
    assert!(behind("Szablon 2.md", "Nowy B.md"));
    p.a.write_behind("Plan kopia.md", b"plan\n");
    assert!(behind("Plan.md", "Plan 2.md"));
    p.a.rescan();
    assert!(p.a.engine.renamed_from("Plan 2.md").is_empty());
    let r = p.a.sync();
    assert!(!r.needs_confirmation);
    assert_eq!(r.files_moved, 0);
    assert_eq!(counts(&r), c(4, 0, 0, 3, 0, 0, 0));
    assert_eq!(p.server.files(FOLDER), p.a.files());
    p.b.sync();
    assert_eq!(p.b.files(), p.a.files());
}

#[test]
fn rename_journal() {
    let p = Pair::new(&plus(notes_in("Dom", 2, 0), notes_in("", 2, 10)));
    p.a.sync();
    let synced = format!("Dom/{}", note_name(0));
    assert!(p.a.rename(&synced, "Plan ą.md"));
    assert_eq!(p.a.engine.renamed_from("Plan ą.md"), synced);
    assert!(p.a.rename("Plan ą.md", "Inne/Plan ę.md"));
    assert!(p.a.engine.renamed_from("Plan ą.md").is_empty());
    assert_eq!(p.a.engine.renamed_from("Inne/Plan ę.md"), synced);
    assert!(p.a.rename("Inne/Plan ę.md", &synced));
    assert!(p.a.engine.renamed_from(&synced).is_empty());
    assert!(p.a.rename("Dom", "Mieszkanie ż"));
    assert_eq!(
        p.a.engine
            .renamed_from(&format!("Mieszkanie ż/{}", note_name(1))),
        format!("Dom/{}", note_name(1))
    );
    assert!(p.a.remove(&format!("Mieszkanie ż/{}", note_name(1))));
    assert!(
        p.a.engine
            .renamed_from(&format!("Mieszkanie ż/{}", note_name(1)))
            .is_empty()
    );
    assert!(p.a.write("nowa.md", "nowa\n"));
    assert!(p.a.rename("nowa.md", "nowsza.md"));
    assert!(p.a.engine.renamed_from("nowsza.md").is_empty());
    assert!(!p.a.sync().failed());
    assert!(
        p.a.engine
            .renamed_from(&format!("Mieszkanie ż/{}", note_name(0)))
            .is_empty()
    );
    assert!(p.a.store.borrow().keys(&renamed_key("")).is_empty());
    assert!(p.a.rename(&format!("Mieszkanie ż/{}", note_name(0)), "x.md"));
    assert!(!p.a.engine.renamed_from("x.md").is_empty());
    p.a.engine.reset_state();
    assert!(p.a.engine.renamed_from("x.md").is_empty());
}

#[test]
fn page_renamed_and_edited_is_moved_on_the_server() {
    for (file_ids, keeps, folder) in [
        (true, true, false),
        (true, false, false),
        (true, true, true),
    ] {
        let p = Pair::with(
            &plus(notes_in("", 4, 0), notes_in("Dom", 2, 10)),
            row_options(file_ids, keeps),
        );
        p.settle();
        let mut renamed = Vec::new();
        if folder {
            assert!(p.a.rename("Dom", "Mieszkanie ż"));
            for i in 10..12 {
                renamed.push(format!("Mieszkanie ż/{}", note_name(i)));
            }
        } else {
            assert!(p.a.rename(&note_name(0), "Dom/Plan 2026 ź.md"));
            renamed.push("Dom/Plan 2026 ź.md".to_owned());
        }
        for path in &renamed {
            assert!(p.a.write(
                path,
                &format!("{}Dopisane po zmianie nazwy — ćma\n", p.a.read(path))
            ));
        }
        p.server.clear_log();
        let r = p.a.sync();
        let what = format!("ids {file_ids} keeps {keeps} folder {folder}");
        assert!(!r.failed(), "{}", r.failure_message());
        assert_eq!(p.server.requests("MOVE").len(), 1, "{what}");
        assert!(p.server.requests("DELETE").is_empty());
        assert_eq!(r.folders_moved + r.files_moved, 1);
        assert_eq!(
            counts(&r),
            c(renamed.len() as i32, 0, 0, 0, 0, 0, 0),
            "{what}"
        );
        assert_eq!(p.server.files(FOLDER), p.a.files());
        assert!(p.a.store.borrow().keys(&renamed_key("")).is_empty());
        p.b.changes.borrow_mut().clear();
        let rb = p.b.sync();
        assert!(!rb.failed(), "{}", rb.failure_message());
        assert_eq!(rb.folders_moved_here + rb.files_moved_here, 1, "{what}");
        assert_eq!(
            counts(&rb),
            c(0, renamed.len() as i32, 0, 0, 0, 0, 0),
            "{what}"
        );
        assert!(p.b.trash().is_empty());
        assert_eq!(p.b.files(), p.a.files());
        assert_eq!(p.a.sync().change_count(), 0);
        assert_eq!(p.b.sync().change_count(), 0);
    }
}

#[test]
fn repeated_etags_prove_no_page_rename() {
    let p = Pair::new(&[
        ("notatka 1.md".into(), "pierwsza ą\n".as_bytes().to_vec()),
        ("notatka 2.md".into(), "druga ęę\n".as_bytes().to_vec()),
        ("inna.md".into(), b"x\n".to_vec()),
        ("Dom/y.md".into(), b"y\n".to_vec()),
    ]);
    p.a.sync();
    p.server.set_etag("Notatki/notatka 1.md", "5f1-12");
    p.server.set_etag("Notatki/notatka 2.md", "5f1-12");
    p.b.sync();
    assert_eq!(
        p.b.engine.state_of("notatka 1.md").unwrap().remote_etag,
        p.b.engine.state_of("notatka 2.md").unwrap().remote_etag
    );
    assert!(
        p.server
            .move_node("Notatki/notatka 2.md", "Notatki/nowa 2.md")
    );
    p.server.remove("Notatki/notatka 1.md");
    let rb = p.b.sync();
    assert!(!rb.failed(), "{}", rb.failure_message());
    assert_eq!(rb.files_moved_here, 0);
    assert_eq!(counts(&rb), c(0, 1, 2, 0, 0, 0, 0));
    assert_eq!(p.b.read("nowa 2.md"), "druga ęę\n");
    assert_eq!(p.server.files(FOLDER), p.b.files());
}

#[test]
fn a_page_made_anew_under_the_old_name_is_not_moved() {
    for how in ["journal", "behind", "folder"] {
        let folder = how == "folder";
        let old = if folder {
            "Dom/Zakupy ą.md"
        } else {
            "Zakupy ą.md"
        };
        let renamed = if folder {
            "Mieszkanie ż/Zakupy ą.md"
        } else {
            "Zakupy 2025 ż.md"
        };
        let mut files = plus(notes_in("", 3, 0), notes_in("Dom", usize::from(folder), 10));
        files.push((old.into(), "stara lista — mąka, jaja\n".as_bytes().to_vec()));
        let p = Pair::with(
            &files,
            ServerOptions {
                file_ids: true,
                ..ServerOptions::default()
            },
        );
        p.settle();
        let old_id = p.server.file_id(&format!("{FOLDER}/{old}"));
        assert!(p.a.remove(old));
        assert!(!p.a.sync().failed());
        assert!(p.a.write(old, "nowa lista — śliwki, żurek\n"));
        assert!(!p.a.sync().failed());
        assert_ne!(p.server.file_id(&format!("{FOLDER}/{old}")), old_id);
        match how {
            "journal" => assert!(p.b.rename(old, renamed)),
            "behind" => {
                assert!(
                    p.b.fs
                        .rename(&format!("{ROOT}/{old}"), &format!("{ROOT}/{renamed}"))
                );
                p.b.rescan();
            }
            _ => assert!(p.b.rename("Dom", "Mieszkanie ż")),
        }
        p.server.clear_log();
        let rb = p.b.sync();
        assert!(!rb.failed(), "{}", rb.failure_message());
        assert_eq!(rb.folders_moved, 0, "{how}");
        assert_eq!(rb.files_moved, i32::from(folder), "{how}");
        assert!(!request_paths(&p.server, "MOVE").contains(&old.to_owned()));
        assert_eq!(p.b.read(old), "nowa lista — śliwki, żurek\n", "{how}");
        assert_eq!(p.b.read(renamed), "stara lista — mąka, jaja\n", "{how}");
        assert_eq!(p.server.files(FOLDER), p.b.files());
        assert!(!p.a.sync().failed());
        assert_eq!(p.a.files(), p.b.files());
        assert_eq!(p.a.read(old), "nowa lista — śliwki, żurek\n");
    }
}

#[test]
fn page_renamed_in_a_renamed_folder_is_moved() {
    for on_server in [false, true] {
        let p = Pair::with(
            &plus(notes_in("", 3, 0), notes_in("Dom", 3, 10)),
            ServerOptions {
                file_ids: true,
                ..ServerOptions::default()
            },
        );
        p.settle();
        if on_server {
            assert!(p.a.rename("Dom", "Mieszkanie ż"));
            assert_eq!(p.a.sync().folders_moved, 1);
        }
        let page = if on_server {
            "Dom/Plan ż.md"
        } else {
            "Mieszkanie ż/Plan ż.md"
        };
        assert!(p.b.rename(&format!("Dom/{}", note_name(10)), "Dom/Plan ż.md"));
        if !on_server {
            assert!(p.b.rename("Dom", "Mieszkanie ż"));
        }
        let edited = format!("{}Dopisane w telefonie — źrebię\n", p.b.read(page));
        assert!(p.b.write(page, &edited));
        let now = "Mieszkanie ż/Plan ż.md";
        p.server.clear_log();
        let rb = p.b.sync();
        assert!(!rb.failed(), "{}", rb.failure_message());
        assert_eq!(
            if on_server {
                rb.folders_moved_here
            } else {
                rb.folders_moved
            },
            1,
            "on the server {on_server}"
        );
        assert_eq!(rb.files_moved, 1, "on the server {on_server}");
        assert_eq!(
            rb.file_moves,
            vec![SyncFolderMove {
                from: format!("Mieszkanie ż/{}", note_name(10)),
                to: now.into()
            }]
        );
        assert!(p.server.requests("DELETE").is_empty());
        assert_eq!(counts(&rb), c(1, 0, 0, 0, 0, 0, 0));
        assert_eq!(p.server.text(&format!("{FOLDER}/{now}")), Some(edited));
        assert_eq!(p.server.files(FOLDER), p.b.files());
        assert!(p.b.store.borrow().keys(&renamed_key("")).is_empty());
        let ra = p.a.sync();
        assert!(!ra.failed(), "{}", ra.failure_message());
        assert_eq!(ra.files_moved_here, 1);
        assert_eq!(counts(&ra), c(0, 1, 0, 0, 0, 0, 0));
        assert!(p.a.trash().is_empty());
        assert_eq!(p.a.files(), p.b.files());
    }
}

#[test]
fn journal_follows_a_folder_rename_across_runs() {
    let p = Pair::with(
        &plus(notes_in("", 3, 0), notes_in("Dom", 3, 10)),
        ServerOptions {
            file_ids: true,
            ..ServerOptions::default()
        },
    );
    p.settle();
    assert!(p.b.rename(&format!("Dom/{}", note_name(10)), "Dom/Plan ż.md"));
    assert!(p.b.rename("Dom", "Mieszkanie ż"));
    assert_eq!(
        p.b.engine.renamed_from("Mieszkanie ż/Plan ż.md"),
        format!("Dom/{}", note_name(10))
    );
    p.server.add_hook(Box::new(|m, path| {
        (m == "MOVE" && path.ends_with(".md"))
            .then(|| WebDavError::make(WebDavErrorCode::Network, "no answer", ""))
    }));
    let failed = p.b.sync();
    assert!(failed.remote_error.is(WebDavErrorCode::Network));
    assert_eq!(failed.folders_moved, 1);
    assert_eq!(
        p.b.engine.renamed_from("Mieszkanie ż/Plan ż.md"),
        format!("Mieszkanie ż/{}", note_name(10))
    );
    p.server.clear_hooks();
    p.server.clear_log();
    let r = p.b.sync();
    assert!(!r.failed(), "{}", r.failure_message());
    assert_eq!(r.files_moved, 1);
    assert!(p.server.requests("DELETE").is_empty());
    assert!(p.server.requests("PUT").is_empty());
    assert_eq!(p.server.files(FOLDER), p.b.files());
}

#[test]
fn server_rename_chains_keep_edits_with_their_page() {
    for chain in [true, false] {
        let mut files = notes_in("", 3, 0);
        files.push(("X ą.md".into(), "iks ą\n".as_bytes().to_vec()));
        if chain {
            files.push(("Y ę.md".into(), "igrek ę\n".as_bytes().to_vec()));
        }
        let p = Pair::with(
            &files,
            ServerOptions {
                file_ids: true,
                ..ServerOptions::default()
            },
        );
        p.settle();
        let edited = if chain { "Y ę.md" } else { "X ą.md" };
        let text = format!("{}edycja telefonu — żółw\n", p.b.read(edited));
        assert!(p.b.write(edited, &text));
        if chain {
            assert!(p.server.move_node("Notatki/Y ę.md", "Notatki/Z ź.md"));
            assert!(p.server.move_node("Notatki/X ą.md", "Notatki/Y ę.md"));
        } else {
            assert!(p.server.move_node("Notatki/X ą.md", "Notatki/Y ę.md"));
            p.server
                .put_text("Notatki/X ą.md", "zupełnie nowa notatka\n");
        }
        let rb = p.b.sync();
        assert!(!rb.failed(), "{}", rb.failure_message());
        assert_eq!(rb.merged, 0, "chain {chain}");
        let mv = |f: &str, t: &str| SyncFolderMove {
            from: f.into(),
            to: t.into(),
        };
        if chain {
            assert_eq!(
                rb.local_file_moves,
                vec![mv("Y ę.md", "Z ź.md"), mv("X ą.md", "Y ę.md")]
            );
            assert_eq!(counts(&rb), c(1, 0, 0, 0, 0, 0, 0));
            assert_eq!(p.b.read("Z ź.md"), text);
            assert_eq!(p.b.read("Y ę.md"), "iks ą\n");
            assert!(!exists(&p.b, "X ą.md"));
        } else {
            assert_eq!(rb.local_file_moves, vec![mv("X ą.md", "Y ę.md")]);
            assert_eq!(counts(&rb), c(1, 1, 0, 0, 0, 0, 0));
            assert_eq!(p.b.read("Y ę.md"), text);
            assert_eq!(p.b.read("X ą.md"), "zupełnie nowa notatka\n");
        }
        assert!(p.b.trash().is_empty());
        assert_eq!(p.server.files(FOLDER), p.b.files());
        assert_eq!(p.b.sync().change_count(), 0);
    }
}

#[test]
fn many_pages_moved_at_once() {
    let count = 1500;
    let p = Pair::with(
        &plus(notes_in("", count, 0), notes_in("Dom", 2, 2000)),
        ServerOptions {
            file_ids: true,
            ..ServerOptions::default()
        },
    );
    p.settle();
    for i in 0..count {
        assert!(p.server.move_node(
            &format!("{FOLDER}/{}", note_name(i)),
            &format!("Notatki/Archiwum ą/{}", note_name(i))
        ));
    }
    let r = p.a.sync();
    assert!(!r.failed(), "{}", r.failure_message());
    assert_eq!(r.files_moved_here, count as i32);
    assert_eq!(counts(&r), Counts::default());
    assert_eq!(p.server.files(FOLDER), p.a.files());
    for i in 0..count {
        assert!(p.b.rename(&note_name(i), &format!("Archiwum ą/{}", note_name(i))));
    }
    p.server.clear_log();
    let rb = p.b.sync();
    assert!(!rb.failed(), "{}", rb.failure_message());
    assert_eq!(rb.files_moved, 0);
    assert_eq!(counts(&rb), Counts::default());
    assert_eq!(p.b.files(), p.a.files());
    for i in 0..count {
        assert!(p.a.rename(&format!("Archiwum ą/{}", note_name(i)), &note_name(i)));
    }
    let back = p.a.sync();
    assert!(!back.failed(), "{}", back.failure_message());
    assert_eq!(back.files_moved, count as i32);
    assert_eq!(counts(&back), Counts::default());
    assert_eq!(p.server.files(FOLDER), p.a.files());
}

// ---- An older copy on a side that lost everything -------------------------------------------------

#[test]
fn an_older_copy_on_an_emptied_side_asks() {
    for (folder, on_server) in [
        ("Wszystko", false),
        ("", false),
        ("Wszystko", true),
        ("", true),
    ] {
        let at = |i: usize| {
            if folder.is_empty() {
                note_name(i)
            } else {
                format!("{folder}/{}", note_name(i))
            }
        };
        let p = Pair::new(&notes_in(folder, 20, 0));
        p.settle();
        let backup: BTreeMap<String, String> = (0..20).map(|i| (at(i), p.a.read(&at(i)))).collect();
        let mut newer = Vec::new();
        for i in 0..6 {
            let text = format!("{}Nowsza wersja — zażółć\n", p.a.read(&at(i)));
            assert!(p.a.write(&at(i), &text));
            newer.push(text);
        }
        assert_eq!(counts(&p.a.sync()), c(6, 0, 0, 0, 0, 0, 0));
        assert_eq!(counts(&p.b.sync()), c(0, 6, 0, 0, 0, 0, 0));
        if on_server {
            for i in 0..20 {
                p.server.remove(&format!("{FOLDER}/{}", at(i)));
            }
            if !folder.is_empty() {
                p.server.remove(&format!("{FOLDER}/{folder}"));
            }
            for (path, text) in &backup {
                p.server.put_text(&format!("{FOLDER}/Kopia/{path}"), text);
            }
        } else {
            for i in 0..20 {
                assert!(p.a.fs.remove_file(&format!("{ROOT}/{}", at(i))));
            }
            if !folder.is_empty() {
                assert!(p.a.fs.remove_dir_all(&format!("{ROOT}/{folder}")));
            }
            for (path, text) in &backup {
                p.a.write_behind(&format!("Kopia/{path}"), text.as_bytes());
            }
            p.a.rescan();
        }
        let what = format!("folder {folder:?} on the server {on_server}");
        let r = p.a.sync();
        assert!(!r.failed(), "{}", r.failure_message());
        assert!(r.needs_confirmation, "{what}");
        assert_eq!(r.folders_moved, 0, "{what}");
        assert_eq!(r.deleted_local + r.deleted_remote, 0, "{what}");
        let kept = |path: &str| {
            if on_server {
                p.a.read(path)
            } else {
                p.server
                    .text(&format!("{FOLDER}/{path}"))
                    .unwrap_or_default()
            }
        };
        for (i, text) in newer.iter().enumerate() {
            assert_eq!(&kept(&at(i)), text, "{what}");
            assert_eq!(
                &kept(&format!("Kopia/{}", at(i))),
                &backup[&at(i)],
                "{what}"
            );
        }
        let rb = p.b.sync();
        assert_eq!(rb.deleted_local + rb.deleted_remote, 0);
        assert_eq!(rb.needs_confirmation, on_server, "{what}");
        for (i, text) in newer.iter().enumerate() {
            assert_eq!(&p.b.read(&at(i)), text);
        }
        assert!(p.a.sync().needs_confirmation);
    }
}

#[test]
fn a_renamed_notebook_folder_with_a_note_deleted_asks() {
    let p = Pair::new(&notes_in("Wszystko", 12, 0));
    p.settle();
    assert!(p.a.rename("Wszystko", "Wszystko 2026"));
    assert!(p.a.remove(&format!("Wszystko 2026/{}", note_name(3))));
    let r = p.a.sync();
    assert!(!r.failed(), "{}", r.failure_message());
    assert_eq!(r.folders_moved, 1);
    assert!(r.needs_confirmation);
    assert_eq!(
        r.pending_deletions,
        vec![SyncChange {
            path: format!("Wszystko 2026/{}", note_name(3)),
            action: SyncAction::DeleteRemote
        }]
    );
    assert_eq!(counts(&p.a.sync_with(confirm())), c(0, 0, 0, 1, 0, 0, 0));
    assert_eq!(p.server.files(FOLDER), p.a.files());
}

#[test]
fn first_run_after_an_upgrade_deletes_no_folder() {
    let p = Pair::new(&plus(notes_in("Projekty", 3, 0), notes_in("", 2, 10)));
    assert!(create_folder(&p.a, "Pusty wspólny"));
    p.settle();
    p.server.mkdir("Notatki/Stary na serwerze");
    assert!(create_folder(&p.a, "Stary tutaj/Głębiej"));
    assert!(p.a.remove("Pusty wspólny"));
    p.a.store.borrow_mut().remove_prefix("sync/folder/");
    p.b.store.borrow_mut().remove_prefix("sync/folder/");
    let r = p.a.sync();
    assert!(!r.failed());
    assert_eq!(r.folders_deleted, 0);
    assert_eq!(counts(&r), Counts::default());
    assert!(p.server.is_dir("Notatki/Stary na serwerze"));
    assert!(p.server.is_dir("Notatki/Stary tutaj/Głębiej"));
    assert!(p.server.is_dir("Notatki/Pusty wspólny"));
    assert!(is_local_dir(&p.a, "Stary na serwerze"));
    assert!(is_local_dir(&p.a, "Pusty wspólny"));
    let rb = p.b.sync();
    assert_eq!(rb.folders_deleted, 0);
    assert_eq!(counts(&rb), Counts::default());
    assert!(is_local_dir(&p.b, "Stary tutaj/Głębiej"));
}
