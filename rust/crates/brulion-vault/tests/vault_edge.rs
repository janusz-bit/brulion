//! Edge cases found in review (`tests/core/vault/tst_vault_edge.cpp`): ids of folders that do not
//! exist yet, huge text files, changes hidden behind an unchanged stat (coarse timestamps), History
//! of non-UTF-8 files, links to files (never followed) and through the trash, byte order marks of
//! unseen files, trash entries with NFD names written by other devices, watching requested before
//! open().

mod common;

use std::sync::Arc;

use brulion_vault::{ChangeSource, MemFs, Vault, VaultFs, WriteOutcome};
use common::*;
use unicode_normalization::UnicodeNormalization;

/// "Zażółć gęślą jaźń\r\n" in Windows-1250 (Polish text of old Windows editors): not UTF-8.
fn cp1250_sample() -> Vec<u8> {
    b"Za\xBF\xF3\xB3\xE6 g\xEA\x9Cl\xB9 ja\x9F\xF1\r\n".to_vec()
}

/// About 17 MB of CSV text: above the size up to which the vault reads files while scanning.
fn huge_csv() -> Vec<u8> {
    let row = "data;kwota;opis zażółć\n".as_bytes();
    let mut out = Vec::with_capacity(17 * 1024 * 1024 + row.len());
    while out.len() < 17 * 1024 * 1024 {
        out.extend_from_slice(row);
    }
    out
}

fn nfd(s: &str) -> String {
    s.nfd().collect()
}

const U: ChangeSource = ChangeSource::User;

// ---- ids -------------------------------------------------------------------------------------

#[test]
fn id_of_a_folder_that_does_not_exist_yet() {
    // The app names the device state folder by Vault::id_for_path() before the first open()
    // creates the vault folder; a symlinked parent (/sdcard -> /storage/emulated/0) must not
    // change the id once the folder exists.
    let fs = MemFs::new();
    assert!(fs.mkdir_p("/tmp/e/prawdziwy"));
    assert!(fs.symlink("/tmp/e/prawdziwy", "/tmp/e/skrót"));
    let root = "/tmp/e/skrót/Notatki/Główne";
    let before = Vault::id_for_path(&fs, root);
    let mut vault = Vault::new(root, "", Arc::new(fs.clone()), TestClock::new());
    assert_eq!(vault.id(), before);
    assert!(vault.open().is_ok());
    assert!(
        fs.metadata("/tmp/e/prawdziwy/Notatki/Główne")
            .unwrap()
            .is_dir()
    );
    assert_eq!(vault.id(), before);
    assert_eq!(Vault::id_for_path(&fs, root), before);
    assert_eq!(
        Vault::id_for_path(&fs, "/tmp/e/prawdziwy/Notatki/Główne/"),
        before
    );
    assert_ne!(Vault::id_for_path(&fs, "/tmp/e/prawdziwy/Notatki"), before);
}

// ---- huge files ------------------------------------------------------------------------------

#[test]
fn huge_text_files_are_compared_by_stat_only() {
    let mut f = Fixture::new();
    assert!(f.open());
    let csv = huge_csv();
    assert!(f.v().write_binary("eksport.csv", &csv, U));
    f.touch("eksport.csv");
    assert_eq!(
        short_changes(&f.v().rescan()),
        strings(&["modify:eksport.csv@external"])
    );
    assert!(f.v().rescan().is_empty());
    let mut longer = csv.clone();
    longer.extend_from_slice(b"koniec\n");
    assert!(f.v().write_binary("eksport.csv", &longer, U));
    assert!(f.v().history().unwrap().list("eksport.csv").is_empty()); // never kept in History
    assert_eq!(f.read("eksport.csv").len(), csv.len() + 7);
}

#[test]
fn a_small_text_file_growing_huge_keeps_its_last_content() {
    let mut f = Fixture::new();
    f.write("rośnie.csv", "a;b\n");
    assert!(f.open());
    assert_eq!(f.text("rośnie.csv"), "a;b\n");
    f.write("rośnie.csv", huge_csv());
    assert_eq!(
        short_changes(&f.v().rescan()),
        strings(&["modify:rośnie.csv@external"])
    );
    assert_eq!(f.history_contents("rośnie.csv"), strings(&["a;b\n"]));
    f.touch("rośnie.csv");
    assert_eq!(
        short_changes(&f.v().rescan()),
        strings(&["modify:rośnie.csv@external"])
    );
    assert_eq!(f.history_contents("rośnie.csv"), strings(&["a;b\n"]));
}

#[test]
fn files_over_a_gigabyte_are_not_read() {
    // read_text(), read_binary() and read_detached() hold the whole file in memory: one over
    // 1 GiB fails without being read (sparse here); scans compare it by its stat.
    let mut f = Fixture::new();
    assert!(f.open());
    let abs = f.abs("nagranie z próby.txt");
    assert!(f.fs.write_sparse(&abs, (1 << 30) + 1));
    assert_eq!(
        short_changes(&f.v().rescan()),
        strings(&["create:nagranie z próby.txt@external"])
    );
    assert!(f.v().read_binary("nagranie z próby.txt").is_none());
    assert!(
        f.v().error_string().contains("1024 MB"),
        "{}",
        f.v().error_string()
    );
    assert!(f.v().read_text("nagranie z próby.txt").is_none());
    let abs = f.v().absolute_path("nagranie z próby.txt");
    let read = Vault::read_detached(&f.fs, "nagranie z próby.txt", &abs);
    assert!(!read.ok);
    assert!(read.bytes.is_empty());
    assert!(f.v().rescan().is_empty());
}

// ---- changes hidden behind an unchanged stat -------------------------------------------------

#[test]
fn reading_a_change_with_an_unchanged_stat() {
    let mut f = Fixture::new();
    f.write("a.md", "wersja A");
    assert!(f.open());
    assert_eq!(f.text("a.md"), "wersja A");
    let mtime = f.v().stat("a.md").unwrap().mtime;
    f.write_at("a.md", "wersja B", mtime);
    assert_eq!(f.text("a.md"), "wersja B");
    assert_eq!(f.reports(), 0); // never synchronously from a read
    f.v().process_pending_events();
    assert_eq!(f.changes(), strings(&["modify:a.md@external"]));
    assert_eq!(f.history_contents("a.md"), strings(&["wersja A"]));
    assert_eq!(f.history_reasons("a.md"), strings(&["external"]));
    assert!(f.v().rescan().is_empty());
}

#[test]
fn writing_over_a_change_with_an_unchanged_stat() {
    let mut f = Fixture::new();
    f.write("a.md", "wersja A");
    assert!(f.open());
    assert_eq!(f.text("a.md"), "wersja A");
    let mtime = f.v().stat("a.md").unwrap().mtime;
    f.write_at("a.md", "wersja B", mtime);
    assert!(f.v().write_text("a.md", "moja wersja C", U));
    assert_eq!(f.read("a.md"), b"moja wersja C");
    assert_eq!(
        f.changes(),
        strings(&["modify:a.md@external", "modify:a.md@user"])
    );
    assert_eq!(
        f.history_contents("a.md"),
        strings(&["wersja B", "wersja A"])
    );
    assert_eq!(f.history_reasons("a.md"), strings(&["user", "external"]));
}

#[test]
fn writing_what_a_hidden_change_already_wrote() {
    let mut f = Fixture::new();
    f.write("a.md", "wersja A");
    assert!(f.open());
    assert_eq!(f.text("a.md"), "wersja A");
    let mtime = f.v().stat("a.md").unwrap().mtime;
    f.write_at("a.md", "wersja B", mtime);
    assert!(f.v().write_text("a.md", "wersja B", U)); // already on disk: no write
    assert_eq!(f.changes(), strings(&["modify:a.md@external"]));
    assert_eq!(f.v().stat("a.md").unwrap().mtime, mtime);
}

// ---- History keeps bytes ---------------------------------------------------------------------

#[test]
fn history_keeps_the_bytes_of_non_utf8_files() {
    let mut f = Fixture::new();
    f.write("stare/Zakupy.txt", cp1250_sample());
    assert!(f.open());
    assert!(f.text("stare/Zakupy.txt").contains('\u{fffd}'));
    assert!(
        f.v()
            .write_text("stare/Zakupy.txt", "Zażółć gęślą jaźń\r\n", U)
    );
    let h = f.v().history().unwrap().clone();
    let entries = h.list("stare/Zakupy.txt");
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].size, cp1250_sample().len() as i64);
    assert_eq!(h.read_bytes(&entries[0].id).unwrap(), cp1250_sample());
}

#[test]
fn history_keeps_the_byte_order_mark() {
    let mut f = Fixture::new();
    f.write("bom.md", b"\xEF\xBB\xBFstara\r\n");
    assert!(f.open());
    assert!(
        f.v()
            .write_binary("bom.md", b"nowa\r\n", ChangeSource::Sync)
    );
    let h = f.v().history().unwrap().clone();
    let entries = h.list("bom.md");
    assert_eq!(entries.len(), 1);
    assert_eq!(
        h.read_bytes(&entries[0].id).unwrap(),
        b"\xEF\xBB\xBFstara\r\n"
    );
    assert_eq!(h.read(&entries[0].id).unwrap(), "stara\r\n"); // like read_text()
}

// ---- symlinks --------------------------------------------------------------------------------

#[test]
fn writes_never_follow_dangling_links_out_of_the_vault() {
    let mut f = Fixture::new();
    assert!(f.open());
    let outside = format!("{TMP}/poza/sekret.md");
    assert!(f.fs.mkdir_p(&format!("{TMP}/poza")));
    assert!(f.fs.symlink(&outside, &f.abs("notatka.md")));
    assert!(f.v().rescan().is_empty());
    assert!(!f.v().write_text("notatka.md", "tajne", U));
    assert!(f.v().error_string().contains("notatka.md"));
    assert!(!f.v().write_binary("notatka.md", b"tajne", U));
    assert!(f.fs.metadata(&outside).is_none());
    assert_eq!(f.v().create("notatka.md", "nowa", U), "notatka 2.md");
    assert!(f.fs.metadata(&outside).is_none());
    assert_eq!(f.changes(), strings(&["create:notatka 2.md@user"]));
}

#[test]
fn file_links_are_never_followed() {
    // A link to a file is not followed, wherever it points; not even inside a linked folder that
    // is followed (the device allows it here).
    for into_the_vault in [false, true] {
        let mut f = Fixture::new();
        f.follow_outside_links = true;
        f.write("Notatka.md", "moja notatka");
        f.write("zastąpiona.md", "stara treść");
        f.write(".trash/usunięta.md", "usunięta");
        let outside = format!("{TMP}/poza");
        assert!(f.fs.write_file(
            &format!("{outside}/id_rsa"),
            "tajny klucz zażółć".as_bytes(),
            Some(next_fake_mtime())
        ));
        assert!(f.fs.write_file(
            &format!("{outside}/Zdjęcia/lato.png"),
            b"\x01",
            Some(next_fake_mtime())
        ));
        let target = if into_the_vault {
            f.abs("Notatka.md")
        } else {
            format!("{outside}/id_rsa")
        };
        let secret = f.fs.file(&target).unwrap();
        for link in [
            f.abs("klucz.md"),
            f.abs(".trash/klucz.md"),
            format!("{outside}/Zdjęcia/klucz.md"),
        ] {
            assert!(f.fs.symlink(&target, &link));
        }
        assert!(f.fs.symlink(&format!("{outside}/Zdjęcia"), &f.abs("assets")));
        assert!(f.open());
        assert_eq!(
            f.files(),
            strings(&["Notatka.md", "assets/lato.png", "zastąpiona.md"])
        );
        assert_eq!(stat_paths(&f.v().trash()), strings(&[".trash/usunięta.md"]));
        let secret_text = String::from_utf8(secret.clone()).unwrap();
        for link in ["klucz.md", "assets/klucz.md", ".trash/klucz.md"] {
            assert!(!f.v().exists(link) && f.v().stat(link).is_none(), "{link}");
            assert!(f.v().read_text(link).is_none());
            assert!(
                f.v().error_string().contains(link),
                "{link}: {}",
                f.v().error_string()
            );
            assert!(f.v().read_binary(link).is_none());
            let abs = f.v().absolute_path(link);
            assert!(!Vault::read_detached(&f.fs, link, &abs).ok);
            assert!(!f.v().write_text(link, "nadpisane", U));
            assert!(!f.v().write_binary(link, b"nadpisane", U));
            assert_eq!(
                f.v()
                    .write_text_if_unchanged(link, "nadpisane", &secret_text, U),
                WriteOutcome::Failed,
                "{link}"
            );
        }
        assert_eq!(f.fs.file(&target).unwrap(), secret);
        assert!(f.v().rescan().is_empty());
        // A note replaced by such a link behind the vault's back is gone (kept in History), and
        // its folder is no gap in the listing.
        assert_eq!(f.text("zastąpiona.md"), "stara treść");
        assert!(f.remove_behind("zastąpiona.md"));
        assert!(f.fs.symlink(&target, &f.abs("zastąpiona.md")));
        assert_eq!(
            short_changes(&f.v().rescan()),
            strings(&["delete:zastąpiona.md@external"])
        );
        assert!(f.v().scan_status().is_ok());
        assert_eq!(
            f.history_contents("zastąpiona.md"),
            strings(&["stara treść"])
        );
        assert!(f.v().rescan().is_empty());
        assert_eq!(f.changes(), strings(&["delete:zastąpiona.md@external"]));
        assert_eq!(f.fs.file(&target).unwrap(), secret);
    }
}

#[test]
fn outside_folder_links_only_where_the_device_allows_them() {
    let mut f = Fixture::new();
    f.write("a.md", "notatka");
    let outside = format!("{TMP}/Dokumenty");
    assert!(f.fs.write_file(
        &format!("{outside}/plan.md"),
        "tajny plan zażółć".as_bytes(),
        Some(next_fake_mtime())
    ));
    assert!(f.fs.write_file(
        &format!("{outside}/Podatki/zeznanie.pdf"),
        b"%PDF",
        Some(next_fake_mtime())
    ));
    let theirs = strings(&["Podatki/zeznanie.pdf", "plan.md"]);
    assert!(f.fs.symlink(&outside, &f.abs("Dokumenty")));
    assert!(f.open());
    assert!(!f.v().follows_outside_links());
    assert!(f.v().skipped_outside_links()); // (the app's one-time check of earlier users)
    assert_eq!(f.files(), strings(&["a.md"]));
    assert!(f.folders().is_empty());
    assert!(!f.v().reaches("Dokumenty") && !f.v().reaches("Dokumenty/plan.md"));
    assert!(f.v().reaches("a.md") && f.v().reaches("nowa.md"));
    assert!(f.v().read_text("Dokumenty/plan.md").is_none());
    assert!(f.v().error_string().contains("Dokumenty/plan.md"));
    assert!(
        f.v()
            .read_binary("Dokumenty/Podatki/zeznanie.pdf")
            .is_none()
    );
    assert!(!f.v().write_text("Dokumenty/plan.md", "nadpisany", U));
    assert!(!f.v().write_text("Dokumenty/nowy.md", "nowy", U));
    assert_eq!(
        f.v()
            .write_text_if_unchanged("Dokumenty/plan.md", "nadpisany", "tajny plan zażółć", U),
        WriteOutcome::Failed
    );
    assert!(!f.v().rename("Dokumenty/plan.md", "plan.md", U));
    assert!(!f.v().rename("a.md", "Dokumenty/a.md", U));
    assert!(!f.v().remove_permanently("Dokumenty/plan.md", U));
    assert!(f.v().remove("Dokumenty/plan.md", U)); // not the vault's: nothing to delete
    f.v().process_pending_events();
    assert!(f.v().rescan().is_empty());
    assert!(f.changes().is_empty());
    assert_eq!(f.fs.files_below(&outside), theirs);
    assert_eq!(
        f.fs.file(&format!("{outside}/plan.md")).unwrap(),
        "tajny plan zażółć".as_bytes()
    );
    assert_eq!(f.read("a.md"), b"notatka");
    // Allowed: the linked files come as changes, and go again when it is switched off.
    f.v().set_follows_outside_links(true);
    assert_eq!(
        sorted(f.changes()),
        strings(&[
            "create:Dokumenty/Podatki/zeznanie.pdf@external",
            "create:Dokumenty/plan.md@external"
        ])
    );
    assert_eq!(f.text("Dokumenty/plan.md"), "tajny plan zażółć");
    assert!(f.v().reaches("Dokumenty/plan.md"));
    assert!(!f.v().skipped_outside_links());
    assert_eq!(f.folders(), strings(&["Dokumenty", "Dokumenty/Podatki"]));
    f.clear();
    f.v().set_follows_outside_links(false);
    assert_eq!(
        sorted(f.changes()),
        strings(&[
            "delete:Dokumenty/Podatki/zeznanie.pdf@external",
            "delete:Dokumenty/plan.md@external"
        ])
    );
    assert!(f.v().scan_status().is_ok());
    assert_eq!(f.files(), strings(&["a.md"]));
    assert!(f.folders().is_empty());
    assert_eq!(f.fs.files_below(&outside), theirs);
    // Allowed before open(): listed at once.
    f.follow_outside_links = true;
    assert!(f.open());
    assert_eq!(
        f.files(),
        strings(&[
            "Dokumenty/Podatki/zeznanie.pdf",
            "Dokumenty/plan.md",
            "a.md"
        ])
    );
    // A link into the vault (a duplicate) is none to outside.
    let mut g = Fixture::new();
    g.write("Projekty/a.md", "a");
    assert!(g.fs.symlink(&g.abs("Projekty"), &g.abs("kopia")));
    assert!(g.open());
    assert!(!g.v().skipped_outside_links());
}

#[test]
fn trash_operations_never_go_through_links() {
    let mut f = Fixture::new();
    f.write("a.md", "notatka");
    f.write("Projekt/b.md", "b");
    let outside = format!("{TMP}/cudze");
    assert!(f.fs.write_file(
        &format!("{outside}/prywatne.txt"),
        b"sekret",
        Some(next_fake_mtime())
    ));
    assert!(f.open());
    assert!(f.fs.symlink(&outside, &f.abs(".trash")));
    assert!(f.v().trash().is_empty());
    assert!(!f.v().remove("a.md", U));
    assert!(
        f.v().error_string().contains(".trash"),
        "{}",
        f.v().error_string()
    );
    assert_eq!(f.read("a.md"), b"notatka");
    assert!(f.v().exists("a.md"));
    assert!(f.v().restore(".trash/prywatne.txt", U).is_empty());
    assert!(!f.v().remove(".trash/prywatne.txt", U));
    assert!(!f.v().remove_permanently(".trash/prywatne.txt", U));
    // Nor by hand: rename() into the trash or out of it.
    assert!(!f.v().rename("a.md", ".trash/a.md", U));
    assert!(
        f.v().error_string().contains(".trash/a.md"),
        "{}",
        f.v().error_string()
    );
    assert!(!f.v().rename(".trash/prywatne.txt", "prywatne.txt", U));
    assert!(!f.exists_behind("prywatne.txt"));
    assert_eq!(f.read("a.md"), b"notatka");
    let secret = format!("{outside}/prywatne.txt");
    assert_eq!(f.fs.file(&secret).unwrap(), b"sekret");
    assert_eq!(f.fs.files_below(&outside), strings(&["prywatne.txt"]));
    assert!(f.changes().is_empty());
    assert!(f.v().empty_trash()); // removes the link itself, nothing behind it
    assert!(
        !f.fs
            .metadata(&f.abs(".trash"))
            .is_some_and(|m| m.is_symlink)
    );
    assert_eq!(f.fs.file(&secret).unwrap(), b"sekret");
    // A link deeper inside a real trash is not followed either.
    assert!(f.fs.mkdir_p(&f.abs(".trash")));
    assert!(f.fs.symlink(&outside, &f.abs(".trash/Projekt")));
    assert!(!f.v().remove("Projekt/b.md", U));
    assert!(f.v().restore(".trash/Projekt/prywatne.txt", U).is_empty());
    assert!(!f.v().rename("Projekt/b.md", ".trash/Projekt/b.md", U));
    assert!(
        !f.v()
            .rename(".trash/Projekt/prywatne.txt", "Projekt/prywatne.txt", U)
    );
    // Also when the link's name is spelled in NFD (from a Mac) and the path given in NFC.
    assert!(f.fs.symlink(&outside, &f.abs(&format!(".trash/{}", nfd("Książki")))));
    assert!(f.v().restore(".trash/Książki/prywatne.txt", U).is_empty());
    assert!(!f.v().remove_permanently(".trash/Książki/prywatne.txt", U));
    assert!(
        !f.v()
            .rename(".trash/Książki/prywatne.txt", "Książki.txt", U)
    );
    assert_eq!(f.fs.files_below(&outside), strings(&["prywatne.txt"]));
    assert_eq!(f.files(), strings(&["Projekt/b.md", "a.md"]));
    assert!(f.changes().is_empty());
    // By hand into a real trash folder and out of it again: allowed.
    assert!(f.v().rename("a.md", ".trash/Ręcznie/a.md", U));
    assert!(f.v().rename(".trash/Ręcznie/a.md", "a.md", U));
    assert!(f.v().remove("a.md", U)); // an ordinary trash works
    assert_eq!(f.read(".trash/a.md"), b"notatka");
}

// ---- byte order marks ------------------------------------------------------------------------

#[test]
fn byte_order_mark_of_an_unseen_file_is_kept() {
    let mut f = Fixture::new();
    assert!(f.open());
    f.write("z Notatnika.md", b"\xEF\xBB\xBFpierwsza\r\n"); // the vault has not seen it yet
    assert!(f.v().write_text("z Notatnika.md", "druga\r\n", U));
    assert_eq!(f.read("z Notatnika.md"), b"\xEF\xBB\xBFdruga\r\n");
    assert_eq!(
        f.changes(),
        strings(&[
            "create:z Notatnika.md@external",
            "modify:z Notatnika.md@user"
        ])
    );
    f.write(".obsidian/app.json", b"\xEF\xBB\xBF{}");
    assert!(f.v().write_text(".obsidian/app.json", "{\"a\":1}", U)); // untracked too
    assert_eq!(f.read(".obsidian/app.json"), b"\xEF\xBB\xBF{\"a\":1}");
}

#[test]
fn byte_order_mark_removed_behind_the_vaults_back() {
    let mut f = Fixture::new();
    f.write("a.md", b"\xEF\xBB\xBFz BOM");
    assert!(f.open());
    assert_eq!(f.text("a.md"), "z BOM");
    f.write("a.md", "bez BOM-u, dłuższa");
    assert!(f.v().write_text("a.md", "nowa", U));
    assert_eq!(f.read("a.md"), b"nowa");
}

// ---- trash entries with NFD names ------------------------------------------------------------

#[test]
fn trash_entries_with_nfd_names_from_other_devices() {
    let mut f = Fixture::new();
    f.write(
        &format!(".trash/{}", nfd("Żółta kartka.md")),
        "z innego urządzenia",
    );
    f.write(&format!(".trash/{}/Lalka.md", nfd("Książki")), "Prus");
    f.write(&format!(".trash/{}", nfd("Ćma.md")), "ćma");
    assert!(f.open());
    assert_eq!(
        stat_paths(&f.v().trash()),
        strings(&[
            ".trash/Książki/Lalka.md",
            ".trash/Ćma.md",
            ".trash/Żółta kartka.md"
        ])
    );
    assert_eq!(
        f.v().trash_info(".trash/Żółta kartka.md").original,
        "Żółta kartka.md"
    );
    assert_eq!(f.text(".trash/Ćma.md"), "ćma"); // preview in the trash view
    assert_eq!(
        f.v().restore(".trash/Żółta kartka.md", U),
        "Żółta kartka.md"
    );
    assert_eq!(f.text("Żółta kartka.md"), "z innego urządzenia");
    assert_eq!(
        f.v().restore(".trash/Książki/Lalka.md", U),
        "Książki/Lalka.md"
    );
    assert_eq!(f.text("Książki/Lalka.md"), "Prus");
    assert!(f.v().remove(".trash/Ćma.md", U)); // inside the trash: permanent
    assert!(f.v().trash().is_empty());
    assert_eq!(
        f.changes(),
        strings(&[
            "create:Żółta kartka.md@user",
            "create:Książki/Lalka.md@user"
        ])
    );
    assert!(f.v().rescan().is_empty());
}

#[test]
fn folders_respelled_by_other_programs() {
    let mut f = Fixture::new();
    f.write(&format!("Książki/{}", nfd("Żaba.md")), "rechocze");
    f.write("Książki/Lalka.md", "Prus");
    assert!(f.open());
    assert!(f.rename_behind("Książki", &nfd("Książki")));
    assert!(f.v().rescan().is_empty()); // same notes, other spelling
    assert_eq!(f.text("Książki/Lalka.md"), "Prus");
    assert_eq!(f.text("Książki/Żaba.md"), "rechocze");
    assert!(f.v().write_text("Książki/Nowa.md", "nowa", U));
    assert_eq!(
        f.disk_files(),
        sorted(vec![
            nfd("Książki/Lalka.md"),
            format!("{}/Nowa.md", nfd("Książki")),
            nfd("Książki/Żaba.md")
        ])
    );
    assert!(f.v().rename("Książki", "Biblioteka", U));
    assert_eq!(
        f.disk_files(),
        sorted(vec![
            "Biblioteka/Lalka.md".to_string(),
            "Biblioteka/Nowa.md".to_string(),
            format!("Biblioteka/{}", nfd("Żaba.md"))
        ])
    );
    assert_eq!(f.text("Biblioteka/Żaba.md"), "rechocze");
    // A shallow listing (the watcher's) respells the folder and the spellings below it.
    assert!(f.v().rename("Biblioteka", "Bibliotęka", U));
    assert_eq!(f.changes().len(), 7);
    let watching = f.use_mem_watcher();
    f.v().start_watching();
    assert!(f.rename_behind("Bibliotęka", &nfd("Bibliotęka")));
    assert!(f.deliver_to(&watching));
    assert_eq!(f.text("Bibliotęka/Żaba.md"), "rechocze");
    assert_eq!(f.text("Bibliotęka/Lalka.md"), "Prus");
    f.deliver_to(&watching);
    f.v().process_pending_events();
    assert_eq!(f.changes().len(), 7); // no changes: same notes
    assert!(f.v().rescan().is_empty());
    // Operations right after an unseen respelling find the notes too: a delete must move the
    // note to the trash, not just forget it.
    f.v().stop_watching();
    assert!(f.rename_behind(&nfd("Bibliotęka"), "Bibliotęka"));
    assert!(f.v().remove("Bibliotęka/Lalka.md", U));
    assert_eq!(f.read(".trash/Bibliotęka/Lalka.md"), b"Prus");
    assert!(f.v().rename("Bibliotęka/Żaba.md", "Żaba.md", U));
    assert_eq!(f.text("Żaba.md"), "rechocze");
    assert_eq!(
        f.changes()[7..].to_vec(),
        strings(&[
            "delete:Bibliotęka/Lalka.md@user",
            "rename:Bibliotęka/Żaba.md->Żaba.md@user"
        ])
    );
    assert!(f.v().rescan().is_empty());
}

#[test]
fn rename_after_the_kind_changed_behind_the_vaults_back() {
    let mut f = Fixture::new();
    f.write("Szkic/a.md", "a");
    f.write("Plik", "plik");
    assert!(f.open());
    assert!(f.remove_behind("Szkic"));
    f.write("Szkic", "teraz plik");
    assert!(f.v().rename("Szkic", "Gotowe", U));
    assert_eq!(
        f.changes(),
        strings(&[
            "delete:Szkic/a.md@external",
            "create:Szkic@external",
            "rename:Szkic->Gotowe@user"
        ])
    );
    f.clear();
    assert!(f.remove_behind("Plik"));
    f.write("Plik/b.md", "b");
    assert!(f.v().rename("Plik", "Folder", U));
    assert_eq!(
        f.changes(),
        strings(&[
            "delete:Plik@external",
            "create:Plik/b.md@external",
            "rename:Plik/b.md->Folder/b.md@user"
        ])
    );
    assert_eq!(f.files(), strings(&["Folder/b.md", "Gotowe"]));
    assert_eq!(f.folders(), strings(&["Folder"]));
    assert!(f.v().rescan().is_empty());
    // remove() likewise reports what other programs did before its own deletion.
    f.clear();
    assert!(f.remove_behind("Folder"));
    f.write("Folder", "plik");
    assert!(f.v().remove("Folder", U));
    assert_eq!(
        f.changes(),
        strings(&[
            "delete:Folder/b.md@external",
            "create:Folder@external",
            "delete:Folder@user"
        ])
    );
    assert_eq!(f.read(".trash/Folder"), b"plik");
    assert_eq!(f.files(), strings(&["Gotowe"]));
    assert!(f.folders().is_empty());
}

// ---- external renames of identical files -----------------------------------------------------

#[test]
fn identical_files_moved_together_keep_their_own_history() {
    let mut f = Fixture::new();
    f.write("A/Projekt/index.md", "# Szablon\n");
    f.write("B/Inne/index.md", "# Szablon\n");
    assert!(f.open());
    assert!(f.v().write_text("A/Projekt/index.md", "projekt v1", U));
    assert!(f.v().write_text("B/Inne/index.md", "inne v1", U));
    f.clock.advance_ms(10 * 60_000);
    assert!(f.v().write_text("A/Projekt/index.md", "# Szablon\n", U));
    assert!(f.v().write_text("B/Inne/index.md", "# Szablon\n", U));
    f.clear();
    assert!(f.rename_behind("A/Projekt", "Archiwum/Projekt"));
    assert!(f.rename_behind("B/Inne", "Archiwum/Inne"));
    assert_eq!(
        sorted(short_changes(&f.v().rescan())),
        strings(&[
            "rename:A/Projekt/index.md->Archiwum/Projekt/index.md@external",
            "rename:B/Inne/index.md->Archiwum/Inne/index.md@external"
        ])
    );
    assert_eq!(
        f.history_contents("Archiwum/Projekt/index.md"),
        strings(&["projekt v1", "# Szablon\n"])
    );
    assert_eq!(
        f.history_contents("Archiwum/Inne/index.md"),
        strings(&["inne v1", "# Szablon\n"])
    );
}

// ---- config ----------------------------------------------------------------------------------

#[test]
fn an_oversized_config_is_not_read() {
    // A synced .brulion/config.json can be anything; one of megabytes is not read (nor parsed).
    let mut f = Fixture::new();
    let mut json = b"{\"journalsFolder\":\"Dni\"}".to_vec();
    json.extend(std::iter::repeat_n(b' ', 2 * 1024 * 1024));
    f.write(".brulion/config.json", json);
    assert!(f.open());
    assert!(brulion_vault::config::same_vault_config(
        f.v().config(),
        &brulion_vault::config::VaultConfig::default()
    ));
    assert_eq!(f.v().config_warnings().len(), 1);
    assert!(f.v().config_warnings()[0].contains("too big"));
}

// ---- watching --------------------------------------------------------------------------------

#[test]
fn watching_requested_before_open() {
    let mut f = Fixture::new();
    let mut vault = Vault::new(&f.root(), "", Arc::new(f.fs.clone()), f.clock.clone());
    let fs = f.fs.clone();
    let slot: Arc<std::sync::Mutex<Option<brulion_vault::MemWatchHandle>>> = Arc::default();
    let inner = slot.clone();
    vault.set_watcher_factory(Box::new(move || {
        let w = fs.watcher();
        *inner.lock().unwrap() = Some(w.handle());
        Box::new(w)
    }));
    vault.start_watching(); // the app may wire this up before the vault is opened
    assert!(!vault.is_watching());
    assert!(vault.open().is_ok());
    assert!(vault.is_watching());
    vault.take_events();
    f.write("z zewnątrz.md", "x");
    let handle = slot.lock().unwrap().clone().unwrap();
    for (path, is_dir) in handle.take_events() {
        vault.on_watcher_event(&path, is_dir);
    }
    vault.on_timer(brulion_vault::Timer::Batch);
    let changes: Vec<String> = vault
        .take_events()
        .into_iter()
        .filter_map(|e| match e {
            brulion_vault::VaultEvent::Changed { changes, .. } => Some(short_changes(&changes)),
            _ => None,
        })
        .flatten()
        .collect();
    assert_eq!(changes, strings(&["create:z zewnątrz.md@external"]));
    vault.stop_watching();
    assert!(vault.open().is_ok());
    assert!(!vault.is_watching());
    drop(f.vault.take());
}
