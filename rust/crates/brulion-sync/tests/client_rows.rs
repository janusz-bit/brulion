//! The rows of tst_sync_folders and tst_sync_devices that test the WebDAV client's own requests
//! (MOVE, one folder's listing, mkdirs) or the server's spellings (NFD names), now over the real
//! client and the fake server: folders moved on the server with one MOVE, a folder the server
//! spells in NFD, a folder the client cannot list as empty.
//!
//! Not ported (and why): `caseOnlyFolderRenamedOnBothSides` needs case-insensitive storage (the
//! C++ skips it elsewhere; `MemFs` is case-sensitive), `renameHereRefusedFallsBack` changes a
//! real folder's permissions behind the vault (`MemFs`'s permissions gate listing, reading and
//! creating only) and `folderChangesReachTheEventLog` reads the C++ log (the engine's lines wait
//! for the logger's bridge).

mod common;

use brulion_sync::*;
use common::engine::{Counts, FOLDER, c, counts};
use common::fakeserver::FakeOptions;
use common::webdav::{DavPair, Setup};
use unicode_normalization::UnicodeNormalization;

fn nfd(text: &str) -> String {
    text.nfd().collect()
}

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

#[test]
fn client_moves_files_and_folders() {
    let s = Setup::new();
    s.server.put_text("Notatki/Projekty/Dom.md", "dom");
    s.server.put_text("Notatki/Projekty/Pod/Ogród.md", "ogród");
    s.server.put_text("Notatki/Zajęty/x.md", "x");
    let etag = s.server.etag("Notatki/Projekty/Dom.md");
    let mv = |from: &str, to: &str, options: MoveOptions| {
        s.run(|cb| s.client.move_path(from, to, options, cb))
    };
    let folder = MoveOptions {
        folder: true,
        ..MoveOptions::default()
    };
    // Missing parents of the destination are created; the content and its ETags travel along.
    assert!(!mv("Projekty", "Archiwum/2026/Projekty żółć", folder).is_error());
    assert_eq!(
        s.server.files(FOLDER).into_keys().collect::<Vec<_>>(),
        strings(&[
            "Archiwum/2026/Projekty żółć/Dom.md",
            "Archiwum/2026/Projekty żółć/Pod/Ogród.md",
            "Zajęty/x.md"
        ])
    );
    assert_eq!(
        s.server.etag("Notatki/Archiwum/2026/Projekty żółć/Dom.md"),
        etag
    );
    let request = s.server.requests("MOVE").remove(0);
    assert_eq!(request.header("overwrite"), "F");
    assert!(
        request
            .header("destination")
            .starts_with(&s.server.url("Notatki/Archiwum/2026/"))
    );
    // Never over an existing destination; a missing source; the base folder; into itself.
    assert!(mv("Archiwum/2026/Projekty żółć", "Zajęty", folder).is(WebDavErrorCode::Precondition));
    assert!(mv("Nie ma", "Inny", folder).is(WebDavErrorCode::NotFound));
    assert!(mv("", "Inny", folder).is_error());
    assert!(mv("Zajęty", "Zajęty/w środku", folder).is_error());
    assert!(s.server.text("Notatki/Zajęty/x.md").is_some());
    // A file.
    assert!(!mv("Zajęty/x.md", "y.md", MoveOptions::default()).is_error());
    assert_eq!(s.server.text("Notatki/y.md"), Some("x".to_owned()));
    // A server without MOVE.
    let old = Setup::with_options(FakeOptions {
        supports_move: false,
        ..FakeOptions::default()
    });
    old.server.put_text("Notatki/A/a.md", "a");
    let refused = old.run(|cb| old.client.move_path("A", "B", folder, cb));
    assert!(refused.is(WebDavErrorCode::NotAllowed));
    assert!(old.server.text("Notatki/A/a.md").is_some());
}

#[test]
fn client_lists_one_folder_and_creates_folders() {
    let s = Setup::new();
    s.server.put_text("Notatki/Łódź/a.md", "a");
    s.server.put_text("Notatki/Łódź/Pod/b.md", "b");
    s.server.mkdir("Notatki/Puste");
    let list = |path: &str| s.run(|cb| s.client.list_folder(path, cb));
    let listed = list("Łódź");
    assert!(!listed.error.is_error());
    assert_eq!(listed.entries.len(), 2); // children only, not the grandchildren
    assert_eq!(listed.entries[0].path, "Łódź/Pod");
    assert!(listed.entries[0].is_dir);
    assert_eq!(listed.entries[1].path, "Łódź/a.md");
    assert!(list("Puste").entries.is_empty());
    assert!(list("Nie ma").error.is(WebDavErrorCode::NotFound));
    let made = s.run(|cb| s.client.mkdirs("Nowy/Głęboko/Żółw", cb));
    assert!(!made.is_error());
    assert!(s.server.is_dir("Notatki/Nowy/Głęboko/Żółw"));
    let again = s.run(|cb| s.client.mkdirs("Nowy/Głęboko/Żółw", cb));
    assert!(!again.is_error());
}

#[test]
fn folder_spelled_in_nfd_on_the_server_is_moved() {
    let p = DavPair::new(&[]);
    let dir = nfd("Źródła");
    p.server
        .put_text(&format!("Notatki/{dir}/stary ąę.md"), "stary\n");
    p.server
        .put_text(&format!("Notatki/{dir}/{}/b.md", nfd("Łąka")), "b\n");
    p.server.put_text("Notatki/inny.md", "x\n");
    p.a.sync();
    assert!(p.a.rename("Źródła", "Źródła 2026"));
    let r = p.a.sync();
    assert!(
        r.errors.is_empty(),
        "{:?}",
        r.errors.first().map(|e| &e.message)
    );
    assert_eq!(r.folders_moved, 1);
    assert!(p.server.requests("PUT").is_empty());
    assert!(!p.server.is_dir(&format!("Notatki/{dir}")));
    assert_eq!(
        p.server.text("Notatki/Źródła 2026/stary ąę.md"),
        Some("stary\n".to_owned())
    );
    // The subfolder keeps the server's spelling; a new note goes into it, not into a twin.
    assert!(
        p.server
            .is_dir(&format!("Notatki/Źródła 2026/{}", nfd("Łąka")))
    );
    assert!(p.a.write("Źródła 2026/Łąka/nowy.md", "nowy\n"));
    let again = p.a.sync();
    assert!(
        again.errors.is_empty(),
        "{:?}",
        again.errors.first().map(|e| &e.message)
    );
    assert_eq!(
        p.server
            .text(&format!("Notatki/Źródła 2026/{}/nowy.md", nfd("Łąka"))),
        Some("nowy\n".to_owned())
    );
    assert_eq!(counts(&p.a.sync()), Counts::default());
}

#[test]
fn notes_in_a_folder_the_server_spells_in_nfd_sync_both_ways() {
    // A folder created by a macOS client (NFD name on the server): a new note there is uploaded
    // into it and reaches the other device; nothing ends up in an NFC twin.
    let p = DavPair::new(&[]);
    let nfd_dir = nfd("Źródła");
    p.server
        .put_text(&format!("Notatki/{nfd_dir}/stary.md"), "stary\n");
    assert_eq!(counts(&p.a.sync()), c(0, 1, 0, 0, 0, 0, 0));
    assert_eq!(p.a.read("Źródła/stary.md"), "stary\n");
    assert!(p.a.write("Źródła/nowy.md", "nowy ąę\n"));
    assert!(p.a.write("Źródła/stary.md", "stary zmieniony\n"));
    let r = p.a.sync();
    assert!(
        r.errors.is_empty(),
        "{:?}",
        r.errors.first().map(|e| &e.message)
    );
    assert_eq!(counts(&r), c(2, 0, 0, 0, 0, 0, 0));
    let expected: std::collections::BTreeMap<String, String> = [
        (format!("{nfd_dir}/nowy.md"), "nowy ąę\n".to_owned()),
        (
            format!("{nfd_dir}/stary.md"),
            "stary zmieniony\n".to_owned(),
        ),
    ]
    .into_iter()
    .collect();
    assert_eq!(p.server.files(FOLDER), expected);
    assert_eq!(counts(&p.b.sync()), c(0, 2, 0, 0, 0, 0, 0));
    assert_eq!(p.b.read("Źródła/nowy.md"), "nowy ąę\n");
    assert_eq!(counts(&p.a.sync()), Counts::default());
    assert_eq!(counts(&p.b.sync()), Counts::default());
}

#[test]
fn a_server_folder_with_an_entry_the_client_cannot_name_is_kept() {
    // A name the client cannot map to a path of its own ("\" becomes a separator and the entry
    // collapses onto the folder): the folder is not empty, whatever the listing makes of it, and
    // WebDAV would delete it with everything in it.
    let p = DavPair::new(&[
        ("Notatka 1.md", b"jeden\n"),
        ("Notatka 2.md", b"dwa\n"),
        ("Notatka 3.md", b"trzy\n"),
    ]);
    assert!(p.a.vault.borrow_mut().create_folder("Pusty"));
    p.a.pump_vault_events();
    p.a.sync();
    p.b.sync();
    assert!(p.a.engine.knows_folder("Pusty"));
    p.server.put_text("Notatki/Pusty/\\", "nie usuwaj\n");
    assert!(p.a.remove("Pusty"));
    let r = p.a.sync();
    assert_eq!(r.folders_deleted, 0);
    assert_eq!(
        p.server.text("Notatki/Pusty/\\"),
        Some("nie usuwaj\n".to_owned())
    );
    assert!(p.server.requests("DELETE").is_empty());
    // The client says so instead of calling the folder empty.
    let listed = common::webdav::await_(&p.lp, |cb| p.client_a.list_folder("Pusty", cb));
    assert!(listed.error.is(WebDavErrorCode::Parse));
    assert!(listed.entries.is_empty());
}
