//! Data safety of scans (`tests/core/vault/tst_vault_safety.cpp`): what a scan cannot see (a
//! missing vault folder, an empty mount point, a folder without permissions, a linked folder whose
//! target is unmounted) must never be reported as deleted — it is reported through
//! `Vault::scan_status()` instead.

mod common;

use std::sync::{Arc, Mutex};

use brulion_vault::{ChangeSource, ScanState, Vault, VaultEvent, VaultFs};
use common::*;

const U: ChangeSource = ChangeSource::User;

fn status_changes(f: &mut Fixture) -> usize {
    f.pump();
    f.events
        .iter()
        .filter(|e| matches!(e, VaultEvent::ScanStatusChanged))
        .count()
}

/// A storage identity the test changes, as the C++'s probe lambda over a captured string.
fn storage(f: &mut Fixture, id: &str) -> Arc<Mutex<String>> {
    let current = Arc::new(Mutex::new(id.to_string()));
    let probe = current.clone();
    f.storage_probe = Some(Arc::new(move |_: &str| probe.lock().unwrap().clone()));
    current
}

#[test]
fn a_fresh_vault_is_ok() {
    let mut f = Fixture::new();
    f.write("a.md", "a");
    assert!(f.open());
    assert!(f.v().scan_status().is_ok());
    assert!(f.v().scan_status().unreadable_folders.is_empty());
    assert!(f.v().is_storage_available());
    let closed = Vault::new(&f.root(), "", Arc::new(f.fs.clone()), f.clock.clone());
    assert!(!closed.is_storage_available());
}

#[test]
fn a_missing_vault_folder_is_an_error_state() {
    let mut f = Fixture::new();
    f.write("a.md", "a");
    f.write("Projekty/b.md", "b");
    assert!(f.open());
    let root = f.root();
    let away = format!("{root}-odmontowany");
    assert!(f.fs.rename(&root, &away));
    assert!(f.v().rescan().is_empty());
    assert_eq!(f.v().scan_status().state, ScanState::RootMissing);
    assert!(f.v().scan_status().message.contains(&root));
    assert!(!f.v().is_storage_available());
    assert_eq!(status_changes(&mut f), 1);
    assert_eq!(f.files(), strings(&["Projekty/b.md", "a.md"]));
    // Writes fail instead of creating a new, empty vault folder.
    assert!(!f.v().write_text("Projekty/c.md", "c", U));
    assert!(f.v().error_string().contains("missing"));
    assert!(f.fs.metadata(&root).is_none());

    assert!(f.fs.rename(&away, &root));
    assert!(f.v().is_storage_available());
    assert!(f.v().rescan().is_empty());
    assert!(f.v().scan_status().is_ok());
    assert_eq!(status_changes(&mut f), 2);
    assert_eq!(f.reports(), 0);
}

#[test]
fn an_empty_mount_point_is_not_a_mass_deletion() {
    let mut f = Fixture::new();
    let storage = storage(&mut f, "/dev/mmcblk1p1|/media/karta");
    f.write("a.md", "a");
    f.write("Dziennik/2026-10-14.md", "- wpis");
    assert!(f.open());
    assert!(f.v().scan_status().is_ok());

    // The card is unmounted: the vault folder is now an empty folder on the phone's storage.
    let root = f.root();
    let hidden = format!("{TMP}/zawartość-karty");
    assert!(f.fs.rename(&root, &hidden));
    assert!(f.fs.mkdir_p(&root));
    *storage.lock().unwrap() = "/dev/root|/".to_string();
    assert!(!f.v().is_storage_available());
    assert!(f.v().rescan().is_empty());
    assert_eq!(f.v().scan_status().state, ScanState::StorageChanged);
    assert!(f.v().scan_status().message.contains("/dev/mmcblk1p1"));
    assert_eq!(f.files(), strings(&["Dziennik/2026-10-14.md", "a.md"]));
    assert_eq!(f.folders(), strings(&["Dziennik"]));
    // Nothing is written onto the empty mount point (it would be hidden by the card later).
    assert!(
        !f.v()
            .write_text("Dziennik/2026-10-14.md", "- wpis po odmontowaniu", U)
    );
    assert!(f.v().error_string().contains("another storage"));
    assert!(f.v().create("Nowa.md", "x", U).is_empty());
    assert!(!f.v().create_folder("Nowy folder"));
    assert!(f.disk_files().is_empty());
    assert!(f.fs.read_dir(&root).unwrap().is_empty());

    // Mounted again: nothing happened.
    assert!(f.fs.remove_dir_all(&root));
    assert!(f.fs.rename(&hidden, &root));
    *storage.lock().unwrap() = "/dev/mmcblk1p1|/media/karta".to_string();
    assert!(f.v().is_storage_available());
    assert!(f.v().rescan().is_empty());
    assert!(f.v().scan_status().is_ok());
    assert_eq!(f.reports(), 0);
    assert_eq!(f.text("a.md"), "a");
    assert!(
        f.v()
            .write_text("Dziennik/2026-10-14.md", "- wpis po zamontowaniu", U)
    );
}

#[test]
fn watcher_batches_on_an_empty_mount_point_change_nothing() {
    let mut f = Fixture::new();
    let storage = storage(&mut f, "karta");
    f.write("a.md", "a");
    f.write("b.md", "b");
    assert!(f.open());
    f.v().set_watch_delay(0);
    let watching = f.use_mem_watcher();
    f.v().start_watching();
    *storage.lock().unwrap() = "wewnętrzna".to_string();
    assert!(f.remove_behind("a.md"));
    assert!(f.remove_behind("b.md"));
    assert!(f.deliver_to(&watching));
    assert_eq!(f.v().scan_status().state, ScanState::StorageChanged);
    assert_eq!(f.reports(), 0);
    assert_eq!(f.files(), strings(&["a.md", "b.md"]));
    // Back on the right storage the deletions were real after all: now they are reported.
    *storage.lock().unwrap() = "karta".to_string();
    assert_eq!(
        sorted(short_changes(&f.v().rescan())),
        strings(&["delete:a.md@external", "delete:b.md@external"])
    );
    assert!(f.v().scan_status().is_ok());
}

#[test]
fn another_storage_without_vanishing_files_is_harmless() {
    let mut f = Fixture::new();
    let storage = storage(&mut f, "pierwszy");
    f.write("a.md", "a");
    assert!(f.open());
    *storage.lock().unwrap() = "drugi".to_string();
    f.write("nowa.md", "nowa");
    assert_eq!(
        short_changes(&f.v().rescan()),
        strings(&["create:nowa.md@external"])
    );
    assert!(f.v().scan_status().is_ok());
    assert!(!f.v().is_storage_available());
    // Opening again adopts the new storage.
    assert!(f.open());
    assert!(f.v().is_storage_available());
    assert!(f.remove_behind("a.md"));
    assert_eq!(
        short_changes(&f.v().rescan()),
        strings(&["delete:a.md@external"])
    );
}

#[test]
fn an_unknown_storage_identity_is_never_compared() {
    let mut f = Fixture::new();
    let storage = storage(&mut f, "");
    f.write("a.md", "a");
    assert!(f.open());
    *storage.lock().unwrap() = "teraz-znany".to_string();
    assert!(f.v().is_storage_available());
    assert!(f.remove_behind("a.md"));
    assert_eq!(
        short_changes(&f.v().rescan()),
        strings(&["delete:a.md@external"])
    );
}

#[test]
fn the_file_systems_own_storage_identity_is_the_default() {
    // (No probe given: the lent file system's — QStorageInfo's in the C++.)
    let mut f = Fixture::new();
    f.fs.set_storage(TMP, "karta");
    f.write("a.md", "a");
    assert!(f.open());
    assert!(f.v().is_storage_available());
    f.fs.set_storage(TMP, "wewnętrzna");
    assert!(!f.v().is_storage_available());
    assert!(f.remove_behind("a.md"));
    assert!(f.v().rescan().is_empty());
    assert_eq!(f.v().scan_status().state, ScanState::StorageChanged);
}

#[test]
fn an_unreadable_folder_keeps_its_files() {
    // (readable, executable): no permissions, read without search, search without read.
    for (readable, executable) in [(false, false), (true, false), (false, true)] {
        let mut f = Fixture::new();
        f.write("c.md", "c");
        f.write("Projekty/Dom.md", "dom");
        f.write("Projekty/Ogród/Grządki.md", "grządki");
        assert!(f.open());
        let dir = f.abs("Projekty");
        assert!(f.fs.set_permissions(&dir, readable, false, executable));
        assert!(f.remove_behind("c.md"));
        let row = format!("r{readable} x{executable}");
        assert_eq!(
            short_changes(&f.v().rescan()),
            strings(&["delete:c.md@external"]),
            "{row}"
        );
        let status = f.v().scan_status().clone();
        assert_eq!(status.state, ScanState::Unreadable, "{row}");
        assert_eq!(status.unreadable_folders, strings(&["Projekty"]), "{row}");
        assert!(status.message.contains("Projekty"));
        assert_eq!(status_changes(&mut f), 1);
        assert_eq!(
            f.files(),
            strings(&["Projekty/Dom.md", "Projekty/Ogród/Grządki.md"]),
            "{row}"
        );
        assert_eq!(
            f.folders(),
            strings(&["Projekty", "Projekty/Ogród"]),
            "{row}"
        );
        // Still unreadable: the same status, no report, no changes.
        assert!(f.v().rescan().is_empty());
        assert_eq!(status_changes(&mut f), 1);

        assert!(f.fs.set_permissions(&dir, true, true, true));
        assert!(f.v().rescan().is_empty(), "{row}");
        assert!(f.v().scan_status().is_ok());
        assert_eq!(status_changes(&mut f), 2);
        assert_eq!(f.text("Projekty/Ogród/Grządki.md"), "grządki");
    }
}

#[test]
fn an_unreadable_vault_folder_changes_nothing() {
    let mut f = Fixture::new();
    f.write("a.md", "a");
    f.write("b/c.md", "c");
    assert!(f.open());
    let root = f.root();
    assert!(f.fs.set_permissions(&root, false, false, false));
    assert!(f.v().rescan().is_empty());
    assert_eq!(f.v().scan_status().state, ScanState::Unreadable);
    assert_eq!(f.v().scan_status().unreadable_folders, strings(&[""]));
    assert!(f.v().scan_status().message.contains("(vault folder)"));
    assert_eq!(f.files(), strings(&["a.md", "b/c.md"]));
    assert!(f.fs.set_permissions(&root, true, true, true));
    assert!(f.v().rescan().is_empty());
    assert!(f.v().scan_status().is_ok());
}

#[test]
fn open_reports_unreadable_folders() {
    let mut f = Fixture::new();
    f.write("a.md", "a");
    f.write("Tajne/b.md", "b");
    let dir = f.abs("Tajne");
    assert!(f.fs.set_permissions(&dir, false, false, false));
    assert!(f.open());
    assert_eq!(f.v().scan_status().state, ScanState::Unreadable);
    assert_eq!(f.v().scan_status().unreadable_folders, strings(&["Tajne"]));
    assert_eq!(f.files(), strings(&["a.md"]));
    assert!(f.fs.set_permissions(&dir, true, true, true));
    assert_eq!(
        short_changes(&f.v().rescan()),
        strings(&["create:Tajne/b.md@external"])
    );
    assert!(f.v().scan_status().is_ok());
}

#[test]
fn a_linked_folder_with_an_unmounted_target_keeps_its_files() {
    let mut f = Fixture::new();
    f.follow_outside_links = true; // the device follows links to outside folders
    let card = format!("{TMP}/karta/Zdjęcia");
    assert!(f.fs.write_file(
        &format!("{card}/zdjęcie.png"),
        b"PNG",
        Some(next_fake_mtime())
    ));
    assert!(f.fs.write_file(&format!("{card}/opis.md"), b"opis", Some(next_fake_mtime())));
    f.write("a.md", "a");
    assert!(f.fs.symlink(&card, &f.abs("assets")));
    assert!(f.open());
    assert_eq!(
        f.files(),
        strings(&["a.md", "assets/opis.md", "assets/zdjęcie.png"])
    );

    let away = format!("{TMP}/odmontowana");
    assert!(f.fs.rename(&format!("{TMP}/karta"), &away));
    assert!(f.v().rescan().is_empty());
    assert_eq!(f.v().scan_status().state, ScanState::Unreadable);
    assert_eq!(f.v().scan_status().unreadable_folders, strings(&["assets"]));
    assert_eq!(
        f.files(),
        strings(&["a.md", "assets/opis.md", "assets/zdjęcie.png"])
    );

    assert!(f.fs.rename(&away, &format!("{TMP}/karta")));
    assert!(f.v().rescan().is_empty());
    assert!(f.v().scan_status().is_ok());
    assert_eq!(f.reports(), 0);
}

#[test]
fn real_deletions_are_still_reported() {
    let mut f = Fixture::new();
    for i in 0..20 {
        f.write(&format!("Notatka {i}.md"), "treść");
    }
    f.write("Folder/x.md", "x");
    assert!(f.open());
    for i in 0..20 {
        assert!(f.remove_behind(&format!("Notatka {i}.md")));
    }
    assert!(f.remove_behind("Folder"));
    assert_eq!(f.v().rescan().len(), 21);
    assert!(f.v().scan_status().is_ok());
    assert!(f.files().is_empty());
    assert!(f.folders().is_empty());
}

mod sequences {
    use super::*;
    use proptest::prelude::*;

    #[derive(Debug, Clone)]
    enum Op {
        Write(usize, u8),
        Remove(usize),
        Restore(usize),
        Tick,
    }

    fn op() -> impl Strategy<Value = Op> {
        prop_oneof![
            (0usize..4, any::<u8>()).prop_map(|(i, v)| Op::Write(i, v)),
            (0usize..4).prop_map(Op::Remove),
            (0usize..8).prop_map(Op::Restore),
            Just(Op::Tick),
        ]
    }

    const NAMES: [&str; 4] = ["Żółw.md", "Projekty/łódź.md", "Projekty/Dom/ćma.md", "a.md"];

    /// The bytes of every file of the vault (`trash` false) or of its trash, sorted.
    fn contents(f: &Fixture, trash: bool) -> Vec<Vec<u8>> {
        let mut out: Vec<Vec<u8>> = f
            .disk_files()
            .into_iter()
            .filter(|p| p.starts_with(".trash/") == trash)
            .map(|p| f.read(&p))
            .collect();
        out.sort();
        out
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(64))]

        /// Whatever is written, trashed and restored, no file's bytes are lost: every text written
        /// last is in the vault or in the trash, and the vault lists exactly its files on disk.
        #[test]
        fn trash_and_restore_never_lose_bytes(ops in proptest::collection::vec(op(), 1..30)) {
            let mut f = Fixture::new();
            prop_assert!(f.open());
            let mut model: Vec<Vec<u8>> = Vec::new();
            for op in ops {
                match op {
                    Op::Write(i, v) => {
                        let path = NAMES[i];
                        let text = format!("treść {v} zażółć\n");
                        let old = f.v().read_binary(path);
                        if f.v().write_text(path, &text, ChangeSource::User) {
                            if let Some(old) = old {
                                let at = model.iter().position(|m| *m == old).expect("known");
                                model.remove(at);
                            }
                            model.push(text.into_bytes());
                        }
                    }
                    Op::Remove(i) => {
                        prop_assert!(f.v().remove(NAMES[i], ChangeSource::User));
                    }
                    Op::Restore(i) => {
                        let trash = f.v().trash();
                        if !trash.is_empty() {
                            let item = trash[i % trash.len()].path.clone();
                            let restored = f.v().restore(&item, ChangeSource::User);
                            prop_assert!(!restored.is_empty(), "{}", f.v().error_string());
                        }
                    }
                    Op::Tick => f.clock.advance_ms(1000),
                }
                let mut all = contents(&f, false);
                all.extend(contents(&f, true));
                all.sort();
                let mut expected = model.clone();
                expected.sort();
                prop_assert_eq!(all, expected);
                let listed: Vec<String> = f.files();
                let on_disk: Vec<String> =
                    f.disk_files().into_iter().filter(|p| !p.starts_with(".trash/")).collect();
                prop_assert_eq!(listed, on_disk);
            }
            prop_assert!(f.v().rescan().is_empty());
        }
    }
}

/// Two vaults of one notebook and one device state, as the app and its extensions have them.
#[test]
fn a_vault_beside_another_brings_no_purged_text_back_and_keeps_what_it_writes_over() {
    let fs = Arc::new(brulion_vault::MemFs::new());
    let clock = || Arc::new(brulion_vault::SystemClock);
    let open = || {
        let mut vault = brulion_vault::Vault::new("/notatnik", "/stan", fs.clone(), clock());
        vault.open().expect("the notebook opens");
        vault
    };
    fs.create_dir_all("/notatnik");
    let write = |path: &str, text: &str| {
        assert!(fs.write_file(&format!("/notatnik/{path}"), text.as_bytes(), None));
    };
    for path in ["Sejf.md", "Hasła.md", "Dom.md"] {
        write(path, "- sekret chrząszcza\n");
    }
    let shell = open();
    let mut beside = open();
    beside.leave_outside_changes_to_another();
    for path in ["Sejf.md", "Hasła.md", "Dom.md"] {
        assert!(beside.read_text(path).is_some());
    }
    let versions = |path: &str| shell.history().expect("a history").list(path);

    // One is encrypted as a whole, one in part.
    assert!(fs.remove_file("/notatnik/Sejf.md"));
    write("Hasła.md", "- tu zaszyfrowane, dłuższe niż przedtem\n");
    beside.rescan();
    assert!(!beside.exists("Sejf.md"));
    assert_eq!(
        (versions("Sejf.md").len(), versions("Hasła.md").len()),
        (0, 0)
    );

    // What it writes over itself can be brought back, until the other one purges it.
    assert!(beside.write_text("Dom.md", "- nowe\n", ChangeSource::User));
    let kept = versions("Dom.md");
    assert_eq!(kept.len(), 1);
    assert!(shell.history().expect("a history").remove("Dom.md"));
    assert!(fs.remove_file("/notatnik/Dom.md"));
    beside.rescan();
    assert!(versions("Dom.md").is_empty());
}
