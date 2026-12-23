//! Vault operations (`tests/core/vault/tst_vault.cpp`): open and queries, reading and writing
//! (atomic, no-op when unchanged, History snapshots, unseen external changes taken in first),
//! create, trash and restore, rename/move. The config's functions are in `vault_config.rs`.

mod common;

use std::sync::Arc;

use brulion_vault::{ChangeSource, MemFs, Vault, VaultFs, WriteOutcome};
use common::*;
use unicode_normalization::UnicodeNormalization;

fn disk_mtime(fs: &MemFs, abs: &str) -> i64 {
    fs.metadata(abs)
        .and_then(|m| m.target)
        .map_or(0, |t| t.mtime_ms)
}

fn nfd(s: &str) -> String {
    s.nfd().collect()
}

// ---- open / queries ------------------------------------------------------------------------

#[test]
fn lists_tracked_files() {
    let mut f = Fixture::new();
    f.write("Strona.md", "a");
    f.write("journals/2026-10-14.md", "b");
    f.write("Strona.sync-conflict-20261014-101010-ABCDEFG.md", "c");
    f.write("assets/zdjęcie.png", b"\x01\x02\x03");
    f.write(".obsidian/app.json", "{}");
    f.write(".trash/old.md", "x");
    f.write(".git/HEAD", "ref");
    f.write("~syncthing~Strona.md.tmp", "tmp");
    f.write(".brulion/config.json", "{}");
    f.write("logseq/config.edn", "{}");
    assert!(f.open());
    assert!(f.v().is_open());
    assert_eq!(
        f.files(),
        strings(&[
            "Strona.md",
            "Strona.sync-conflict-20261014-101010-ABCDEFG.md",
            "assets/zdjęcie.png",
            "journals/2026-10-14.md"
        ])
    );
    assert_eq!(
        stat_paths(&f.v().markdown_files()),
        strings(&[
            "Strona.md",
            "Strona.sync-conflict-20261014-101010-ABCDEFG.md",
            "journals/2026-10-14.md"
        ])
    );
    assert_eq!(f.folders(), strings(&["assets", "journals"]));
    let v = f.v();
    assert!(v.exists("journals"));
    assert!(v.exists("./journals/2026-10-14.md"));
    assert!(v.exists(".brulion/config.json"));
    assert!(!v.exists(".brulion"));
    assert!(!v.exists(".obsidian/app.json"));
    assert!(!v.exists(""));
    let st = v.stat("assets/zdjęcie.png").unwrap();
    assert_eq!(st.size, 3);
    assert!(!st.is_dir);
    let abs = f.abs("assets/zdjęcie.png");
    assert_eq!(st.mtime, disk_mtime(&f.fs, &abs));
    assert!(f.v().stat("journals").unwrap().is_dir);
    assert!(f.v().stat("nope").is_none());
    let expected = f.abs("journals/2026-10-14.md");
    assert_eq!(f.v().absolute_path("journals/2026-10-14.md"), expected);
    assert_eq!(f.reports(), 0);
}

#[test]
fn open_creates_the_folder() {
    let fs = MemFs::new();
    let root = "/tmp/x/nowy/Mój skarbiec";
    let mut vault = Vault::new(
        &format!("{root}/"),
        "",
        Arc::new(fs.clone()),
        TestClock::new(),
    );
    assert!(vault.open().is_ok());
    assert!(fs.metadata(root).unwrap().is_dir());
    assert_eq!(vault.root_path(), root);
    assert!(vault.files().is_empty());
    assert!(vault.history().is_none());
    assert!(!vault.store_ref().is_persistent());
}

#[test]
fn open_fails_on_a_file() {
    let fs = MemFs::new();
    fs.write_file("/tmp/x/plik", b"x", None);
    let mut vault = Vault::new("/tmp/x/plik", "", Arc::new(fs.clone()), TestClock::new());
    let error = vault.open().unwrap_err();
    assert!(!error.is_empty());
    assert_eq!(vault.error_string(), error);
    assert!(!vault.is_open());
    // Nothing works before a successful open().
    assert!(!vault.write_text("a.md", "x", ChangeSource::User));
    assert!(vault.read_text("a.md").is_none());
    assert!(vault.create("a.md", "", ChangeSource::User).is_empty());
    assert!(!vault.remove("a.md", ChangeSource::User));
    assert!(vault.rescan().is_empty());
    let mut empty = Vault::new("", "", Arc::new(fs), TestClock::new());
    assert!(empty.open().is_err());
}

#[test]
fn stable_id() {
    let fs = MemFs::new();
    let clock = TestClock::new();
    let root = "/tmp/x/Notatki";
    let mut a = Vault::new(root, "", Arc::new(fs.clone()), clock.clone());
    let mut b = Vault::new(
        &format!("{root}/./"),
        "",
        Arc::new(fs.clone()),
        clock.clone(),
    );
    let mut c = Vault::new("/tmp/x/Inne", "", Arc::new(fs.clone()), clock.clone());
    assert!(a.open().is_ok());
    assert!(b.open().is_ok());
    assert!(c.open().is_ok());
    assert_eq!(a.id(), b.id());
    assert_eq!(a.id(), Vault::id_for_path(&fs, root));
    assert_eq!(a.id().len(), 16);
    assert_ne!(a.id(), c.id());
    assert!(fs.symlink(root, "/tmp/x/skrót"));
    assert_eq!(Vault::id_for_path(&fs, "/tmp/x/skrót"), a.id()); // canonical path
    // A folder still to be made: the id it will have.
    assert_eq!(
        Vault::id_for_path(&fs, "/tmp/x/skrót/nowy/głęboko"),
        Vault::id_for_path(&fs, "/tmp/x/Notatki/nowy/głęboko")
    );
}

#[test]
fn open_again_reloads() {
    let mut f = Fixture::new();
    f.write("a.md", "a");
    f.write(".obsidian/app.json", "{}");
    assert!(f.open());
    f.write("b.md", "b");
    assert!(f.v().open().is_ok());
    assert_eq!(f.files(), strings(&["a.md", "b.md"]));
    assert!(f.remove_behind("a.md"));
    assert!(f.remove_behind("b.md"));
    assert!(f.v().open().is_ok());
    assert!(f.files().is_empty());
    assert!(f.v().markdown_files().is_empty());
    assert_eq!(f.reports(), 0); // open() never reports changes
}

#[test]
fn nfd_file_names() {
    // Notes copied from macOS keep NFD names: found, edited and renamed without duplicates.
    let mut f = Fixture::new();
    let nfc = "Spotkania/Żółta kartka.md";
    let nfd_name = nfd(nfc);
    assert_ne!(nfd_name, nfc);
    f.write(&nfd_name, "- pierwsza wersja");
    assert!(f.open());
    assert_eq!(f.files(), strings(&[nfc]));
    assert!(f.v().exists(&nfd_name));
    assert_eq!(f.text(&nfd_name), "- pierwsza wersja");
    f.clock.advance_ms(1000);
    assert!(f.v().write_text(nfc, "- druga wersja", ChangeSource::User));
    assert_eq!(f.disk_files(), vec![nfd_name.clone()]);
    assert_eq!(f.read(&nfd_name), b"- druga wersja");
    assert_eq!(f.history_contents(nfc), strings(&["- pierwsza wersja"]));
    assert!(
        f.v()
            .rename(nfc, "Spotkania/Zielona kartka.md", ChangeSource::User)
    );
    assert_eq!(f.disk_files(), strings(&["Spotkania/Zielona kartka.md"]));
    assert_eq!(
        f.changes(),
        strings(&[
            "modify:Spotkania/Żółta kartka.md@user",
            "rename:Spotkania/Żółta kartka.md->Spotkania/Zielona kartka.md@user"
        ])
    );
    assert!(f.v().rescan().is_empty());
}

#[test]
fn nfd_folder_names() {
    let mut f = Fixture::new();
    let nfd_dir = nfd("Książki");
    f.write(&format!("{nfd_dir}/Lalka.md"), "Prus");
    assert!(f.open());
    assert_eq!(f.files(), strings(&["Książki/Lalka.md"]));
    assert_eq!(f.folders(), strings(&["Książki"]));
    assert!(
        f.v()
            .write_text("Książki/Potop.md", "Sienkiewicz", ChangeSource::User)
    );
    assert_eq!(
        f.disk_files(),
        vec![format!("{nfd_dir}/Lalka.md"), format!("{nfd_dir}/Potop.md")]
    );
    assert!(f.v().rescan().is_empty());
    assert!(
        f.v()
            .rename("Książki", "Biblioteka/Polska", ChangeSource::User)
    );
    assert_eq!(
        f.disk_files(),
        strings(&["Biblioteka/Polska/Lalka.md", "Biblioteka/Polska/Potop.md"])
    );
    assert_eq!(f.text("Biblioteka/Polska/Lalka.md"), "Prus");
    assert!(f.v().rescan().is_empty());
}

// ---- reading -------------------------------------------------------------------------------

#[test]
fn read_text_and_binary() {
    let mut f = Fixture::new();
    f.write("crlf.md", "linia 1\r\nlinia 2\r\n");
    f.write("bom.md", "\u{feff}# Tytuł\n");
    f.write("img.png", b"\x89PNG\x00\x01");
    assert!(f.open());
    assert_eq!(
        f.v().read_text("crlf.md").unwrap(),
        "linia 1\r\nlinia 2\r\n"
    );
    assert_eq!(f.text("bom.md"), "# Tytuł\n");
    assert_eq!(
        f.v().read_binary("bom.md").unwrap(),
        "\u{feff}# Tytuł\n".as_bytes()
    );
    assert_eq!(f.v().read_binary("img.png").unwrap(), b"\x89PNG\x00\x01");
    assert!(f.v().read_text("missing.md").is_none());
    assert!(!f.v().error_string().is_empty());
    assert!(f.v().read_text("").is_none());
    assert!(f.v().read_text("assets").is_none());
    f.write(".obsidian/app.json", r#"{"a":1}"#);
    assert_eq!(f.v().read_text(".obsidian/app.json").unwrap(), r#"{"a":1}"#);
    f.v().process_pending_events();
    assert_eq!(f.reports(), 0);
}

// ---- writing -------------------------------------------------------------------------------

#[test]
fn write_emits_create_then_modify() {
    let mut f = Fixture::new();
    assert!(f.open());
    assert!(
        f.v()
            .write_text("Notatki/Żółw.md", "pierwsza", ChangeSource::User)
    );
    assert!(
        f.v()
            .write_text("Notatki/Żółw.md", "druga", ChangeSource::Sync)
    );
    assert_eq!(
        f.changes(),
        strings(&["create:Notatki/Żółw.md@user", "modify:Notatki/Żółw.md@sync"])
    );
    assert_eq!(f.reports(), 2); // one report per operation
    assert!(f.v().exists("Notatki"));
    assert_eq!(f.folders(), strings(&["Notatki"]));
    assert_eq!(f.v().stat("Notatki/Żółw.md").unwrap().size, 5);
    assert_eq!(f.text("Notatki/Żółw.md"), "druga");
    assert_eq!(f.read("Notatki/Żółw.md"), b"druga");
}

#[test]
fn write_is_a_noop_when_unchanged() {
    let mut f = Fixture::new();
    f.write("a.md", "same");
    assert!(f.open());
    let abs = f.abs("a.md");
    let before = disk_mtime(&f.fs, &abs);
    assert!(f.v().write_text("a.md", "same", ChangeSource::User)); // never read: compared with the disk
    assert!(f.v().write_text("a.md", "same", ChangeSource::User));
    assert_eq!(disk_mtime(&f.fs, &abs), before); // not rewritten
    assert!(f.v().write_text("a.md", "changed", ChangeSource::User));
    assert!(f.v().write_text("a.md", "changed", ChangeSource::User));
    assert_eq!(f.changes(), strings(&["modify:a.md@user"]));
}

#[test]
fn write_snapshots_the_previous_content() {
    let mut f = Fixture::new();
    f.write("a.md", "v0");
    assert!(f.open());
    assert!(f.v().write_text("a.md", "v1", ChangeSource::User));
    f.clock.advance_ms(10 * 60_000);
    assert!(f.v().write_text("a.md", "v2", ChangeSource::Sync));
    assert_eq!(f.history_reasons("a.md"), strings(&["sync", "user"]));
    assert_eq!(f.history_contents("a.md"), strings(&["v1", "v0"]));
    let now = brulion_vault::VaultClock::now_ms(f.clock.as_ref());
    assert_eq!(f.v().history().unwrap().list("a.md")[0].time_ms, now);
}

#[test]
fn no_snapshots_of_new_or_binary_files() {
    let mut f = Fixture::new();
    assert!(f.open());
    assert!(f.v().write_text("new.md", "x", ChangeSource::User));
    assert!(f.v().write_binary("img.png", b"\x01", ChangeSource::User));
    assert!(f.v().write_binary("img.png", b"\x02", ChangeSource::User));
    assert!(f.v().history().unwrap().paths().is_empty());
}

#[test]
fn works_without_history() {
    let mut f = Fixture::new();
    f.write("a.md", "a");
    assert!(f.open_with(false));
    assert!(f.v().history().is_none());
    assert!(f.v().write_text("a.md", "b", ChangeSource::User));
    assert_eq!(f.text("a.md"), "b");
    let state = f.state();
    assert!(f.fs.metadata(&state).is_none());
}

#[test]
fn writes_to_ignored_paths_silently() {
    let mut f = Fixture::new();
    assert!(f.open());
    assert!(
        f.v()
            .write_text(".obsidian/workspace.json", "{}", ChangeSource::User)
    );
    assert_eq!(f.read(".obsidian/workspace.json"), b"{}");
    assert!(f.changes().is_empty());
    assert!(f.files().is_empty());
    assert!(!f.v().exists(".obsidian/workspace.json"));
}

#[test]
fn unknown_file_on_disk_is_taken_in_first() {
    let mut f = Fixture::new();
    assert!(f.open());
    f.write("surprise.md", "from Syncthing");
    assert!(f.v().write_text("surprise.md", "mine", ChangeSource::User));
    assert_eq!(
        f.changes(),
        strings(&["create:surprise.md@external", "modify:surprise.md@user"])
    );
    assert_eq!(f.reports(), 1);
    assert_eq!(
        f.history_contents("surprise.md"),
        strings(&["from Syncthing"])
    );
}

#[test]
fn write_never_overwrites_an_unseen_external_change() {
    let mut f = Fixture::new();
    f.write("a.md", "v0");
    assert!(f.open());
    assert!(f.v().write_text("a.md", "v1", ChangeSource::User));
    f.clock.advance_ms(2000);
    // Syncthing replaces the file; the watcher event is still on its way (or not watching).
    f.write("a.md", "z Syncthinga");
    f.clock.advance_ms(1000);
    assert!(f.v().write_text("a.md", "moje zmiany", ChangeSource::User));
    assert_eq!(f.read("a.md"), b"moje zmiany");
    assert_eq!(
        f.changes(),
        strings(&[
            "modify:a.md@user",
            "modify:a.md@external",
            "modify:a.md@user"
        ])
    );
    assert_eq!(
        f.history_contents("a.md"),
        strings(&["z Syncthinga", "v1", "v0"])
    );
    assert_eq!(
        f.history_reasons("a.md"),
        strings(&["user", "external", "user"])
    );
}

// readDetached() + adoptRead() (the index loader's workers): readText() split in two, with
// exactly its bookkeeping.
#[test]
fn detached_read_is_read_text() {
    let rows: [(&str, &[u8], &str); 5] = [
        ("Żółw.md", "- żółw\n".as_bytes(), "- żółw\n"),
        ("bom.md", b"\xEF\xBB\xBF- a\r\n", "- a\r\n"),
        ("pusta.md", b"", ""),
        ("zły.md", b"- \xff\xfe z\n", "- \u{fffd}\u{fffd} z\n"),
        (
            "Dziennik/2026-10-28 środa.md",
            "- dziś\n".as_bytes(),
            "- dziś\n",
        ),
    ];
    for (path, bytes, text) in rows {
        let mut f = Fixture::new();
        f.write(path, bytes);
        assert!(f.open());
        let abs = f.v().absolute_path(path);
        let fs = f.v().fs();
        let read = std::thread::spawn(move || Vault::read_detached(fs.as_ref(), path, &abs))
            .join()
            .unwrap();
        assert!(read.ok, "{path}");
        assert_eq!(read.path, path);
        assert_eq!(read.bytes, bytes);
        assert_eq!(&*read.text, text);
        assert_eq!(read.stat_before.as_ref().unwrap().size, bytes.len() as i64);
        f.v().adopt_read(&read);
        f.v().process_pending_events();
        assert_eq!(f.reports(), 0, "{path}: nothing changed since the scan");
        // The vault knows the content now: an external overwrite is taken in with a snapshot.
        f.write(path, "- nowa treść\n");
        assert_eq!(f.v().rescan().len(), 1);
        let old = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
        assert_eq!(
            f.history_contents(path),
            vec![brulion_qt::from_utf8(old)],
            "{path}"
        );
    }
}

#[test]
fn detached_read_of_a_changed_file() {
    let mut f = Fixture::new();
    f.write("a.md", "v0\n");
    let mtime = next_fake_mtime();
    f.write_at("b.md", "aaaa", mtime);
    assert!(f.open());
    // Changed between the scan and the read: reported.
    f.write("a.md", "v1 dłuższe\n");
    let abs = f.v().absolute_path("a.md");
    let a = Vault::read_detached(&f.fs, "a.md", &abs);
    assert_eq!(&*a.text, "v1 dłuższe\n");
    f.v().adopt_read(&a);
    // Same stat, other bytes (coarse timestamps): known first, then the other content reported.
    assert_eq!(f.text("b.md"), "aaaa");
    f.write_at("b.md", "bbbb", mtime);
    let abs = f.v().absolute_path("b.md");
    let b = Vault::read_detached(&f.fs, "b.md", &abs);
    f.v().adopt_read(&b);
    f.v().process_pending_events();
    assert_eq!(
        sorted(f.changes()),
        strings(&["modify:a.md@external", "modify:b.md@external"])
    );
    assert_eq!(f.history_contents("b.md"), strings(&["aaaa"]));
    // A failed read of a file deleted meanwhile: a check reports the deletion.
    f.write("c.md", "c");
    assert_eq!(f.v().rescan().len(), 1);
    let abs = f.v().absolute_path("c.md");
    assert!(f.fs.remove_file(&abs));
    let c = Vault::read_detached(&f.fs, "c.md", &abs);
    assert!(!c.ok);
    assert!(!c.error.is_empty());
    f.v().adopt_read(&c);
    f.v().process_pending_events();
    assert!(f.changes().contains(&"delete:c.md@external".to_string()));
}

#[test]
fn detached_read_of_an_nfd_name() {
    let mut f = Fixture::new();
    f.write("Z\u{307}o\u{301}\u{142}w.md", "- żółw\n"); // written NFD (macOS)
    assert!(f.open());
    assert!(f.v().exists("Żółw.md"));
    let abs = f.v().absolute_path("Żółw.md");
    let read = Vault::read_detached(&f.fs, "Żółw.md", &abs);
    assert!(read.ok);
    assert_eq!(&*read.text, "- żółw\n");
    f.v().adopt_read(&read);
    f.v().process_pending_events();
    assert_eq!(f.reports(), 0);
}

// writeTextIfUnchanged(): the compare-and-swap of the editor's saves and brulion-cli's edits.
#[test]
fn write_if_unchanged_writes_over_the_expected_text() {
    let mut f = Fixture::new();
    f.write("a.md", "- żółw\n");
    assert!(f.open());
    assert_eq!(
        f.v()
            .write_text_if_unchanged("a.md", "- żółw\n- jeż\n", "- żółw\n", ChangeSource::User),
        WriteOutcome::Written
    );
    assert_eq!(f.read("a.md"), "- żółw\n- jeż\n".as_bytes());
    assert_eq!(f.changes(), strings(&["modify:a.md@user"]));
    assert_eq!(f.history_contents("a.md"), strings(&["- żółw\n"]));
    // The same text again: nothing to write, still "Written" (the file holds it).
    assert_eq!(
        f.v().write_text_if_unchanged(
            "a.md",
            "- żółw\n- jeż\n",
            "- żółw\n- jeż\n",
            ChangeSource::User
        ),
        WriteOutcome::Written
    );
    assert_eq!(f.reports(), 1);
}

#[test]
fn write_if_unchanged_keeps_an_external_change() {
    let mut f = Fixture::new();
    f.write("a.md", "v0\n");
    assert!(f.open());
    assert_eq!(f.text("a.md"), "v0\n");
    // An agent appends a line; the watcher has not reported it yet.
    f.write("a.md", "v0\n- od agenta\n");
    assert_eq!(
        f.v()
            .write_text_if_unchanged("a.md", "v0 edytowane\n", "v0\n", ChangeSource::User),
        WriteOutcome::Changed
    );
    assert_eq!(f.read("a.md"), b"v0\n- od agenta\n"); // nothing overwritten
    assert_eq!(f.changes(), strings(&["modify:a.md@external"])); // … and taken in at once
    assert_eq!(f.text("a.md"), "v0\n- od agenta\n");
    assert_eq!(f.history_contents("a.md"), strings(&["v0\n"]));
    // Same size, same timestamp (coarse file systems): found by the content.
    let mtime = next_fake_mtime();
    f.write_at("b.md", "aaaa", mtime);
    assert_eq!(f.v().rescan().len(), 1);
    assert_eq!(f.text("b.md"), "aaaa");
    f.write_at("b.md", "bbbb", mtime);
    assert_eq!(
        f.v()
            .write_text_if_unchanged("b.md", "cccc", "aaaa", ChangeSource::User),
        WriteOutcome::Changed
    );
    assert_eq!(f.read("b.md"), b"bbbb");
    assert_eq!(f.text("b.md"), "bbbb");
}

#[test]
fn write_if_unchanged_creates_a_missing_file() {
    let mut f = Fixture::new();
    assert!(f.open());
    // Missing: written whatever was expected (a page deleted behind an editor comes back).
    assert_eq!(
        f.v()
            .write_text_if_unchanged("Nowe/strona.md", "treść", "", ChangeSource::User),
        WriteOutcome::Written
    );
    assert_eq!(f.read("Nowe/strona.md"), "treść".as_bytes());
    assert_eq!(
        f.v()
            .write_text_if_unchanged("c.md", "x", "była treść", ChangeSource::User),
        WriteOutcome::Written
    );
    // Another program created it meanwhile: not overwritten.
    f.write("d.md", "czyjeś");
    assert_eq!(
        f.v()
            .write_text_if_unchanged("d.md", "moje", "", ChangeSource::User),
        WriteOutcome::Changed
    );
    assert_eq!(f.read("d.md"), "czyjeś".as_bytes());
    assert!(f.v().exists("d.md"));
}

#[test]
fn write_if_unchanged_keeps_the_bom_and_line_endings() {
    let mut f = Fixture::new();
    f.write("bom.md", b"\xEF\xBB\xBF- a\r\n");
    assert!(f.open());
    // The expected text is what read_text() gives: without the BOM.
    assert_eq!(
        f.v()
            .write_text_if_unchanged("bom.md", "- a\r\n- ą\r\n", "- a\r\n", ChangeSource::User),
        WriteOutcome::Written
    );
    assert_eq!(f.read("bom.md"), "\u{feff}- a\r\n- ą\r\n".as_bytes());
    assert_eq!(
        f.v()
            .write_text_if_unchanged("bom.md", "x", "- a\n- ą\n", ChangeSource::User),
        WriteOutcome::Changed
    );
}

// A save right after a save: each one compares with the disk and keeps the BOM and line endings.
#[test]
fn write_if_unchanged_after_a_write() {
    let mut f = Fixture::new();
    let path = "Dziennik/2026-11-18.md";
    f.write(path, "- rano\n");
    assert!(f.open());
    assert_eq!(
        f.v()
            .write_text_if_unchanged(path, "- rano\n- południe\n", "- rano\n", ChangeSource::User),
        WriteOutcome::Written
    );
    assert_eq!(
        f.v().write_text_if_unchanged(
            path,
            "- rano\n- południe\n- wieczór\n",
            "- rano\n- południe\n",
            ChangeSource::User
        ),
        WriteOutcome::Written
    );
    assert_eq!(f.read(path), "- rano\n- południe\n- wieczór\n".as_bytes());
    // Another program appends between two saves: not overwritten, taken in as External.
    let agent = "- rano\n- południe\n- wieczór\n- od agenta ąę\n";
    f.write(path, agent);
    assert_eq!(
        f.v().write_text_if_unchanged(
            path,
            "moje",
            "- rano\n- południe\n- wieczór\n",
            ChangeSource::User
        ),
        WriteOutcome::Changed
    );
    assert_eq!(f.read(path), agent.as_bytes());
    assert_eq!(
        f.changes().last().unwrap(),
        "modify:Dziennik/2026-11-18.md@external"
    );
    assert_eq!(f.text(path), agent);
    // Behind the very stat of the vault's own last save: the bytes decide, not the stat.
    assert_eq!(
        f.v()
            .write_text_if_unchanged(path, "- v1 ż\n", agent, ChangeSource::User),
        WriteOutcome::Written
    );
    let mtime = f.v().stat(path).unwrap().mtime;
    f.write_at(path, "- v2 ż\n", mtime);
    assert_eq!(f.v().stat(path).unwrap().size, "- v2 ż\n".len() as i64);
    assert_eq!(
        f.v()
            .write_text_if_unchanged(path, "- v3 ż\n", "- v1 ż\n", ChangeSource::User),
        WriteOutcome::Changed
    );
    assert_eq!(f.read(path), "- v2 ż\n".as_bytes());
    assert_eq!(f.text(path), "- v2 ż\n");
    assert_eq!(f.history_contents(path)[0], "- v1 ż\n"); // what it replaced
    assert_eq!(
        f.v()
            .write_text_if_unchanged(path, "- v3 ż\n", "- v2 ż\n", ChangeSource::User),
        WriteOutcome::Written
    );
    assert_eq!(f.read(path), "- v3 ż\n".as_bytes());
}

#[test]
fn write_if_unchanged_keeps_the_bom_across_saves() {
    let mut f = Fixture::new();
    let path = "Notatki/bom ść.md";
    f.write(path, b"\xEF\xBB\xBF- a\r\n");
    assert!(f.open());
    let mut content = "- a\r\n".to_string();
    for i in 0..3 {
        let next = format!("{content}- ą {i}\r\n");
        assert_eq!(
            f.v()
                .write_text_if_unchanged(path, &next, &content, ChangeSource::User),
            WriteOutcome::Written
        );
        assert_eq!(f.read(path), format!("\u{feff}{next}").as_bytes());
        content = next;
        f.clock.advance_ms(10 * 60 * 1000); // every save snapshots the one before
    }
    assert_eq!(
        f.history_contents(path),
        strings(&["- a\r\n- ą 0\r\n- ą 1\r\n", "- a\r\n- ą 0\r\n", "- a\r\n"])
    );
    let h = f.v().history().unwrap().clone();
    for e in h.list(path) {
        assert!(h.read_bytes(&e.id).unwrap().starts_with(b"\xEF\xBB\xBF"));
    }
    assert_eq!(f.text(path), content);
}

// files(), markdown_files() and folders() follow every change (in place after a save): always
// what a fresh vault opened on the same folder lists, sorted by path.
#[test]
fn sorted_lists_match_a_fresh_scan() {
    for step in [
        "writeText",
        "writeBinary",
        "writeTextIfUnchanged",
        "create",
        "createFolder",
        "remove",
        "renameFile",
        "renameFolder",
        "external",
    ] {
        let mut f = Fixture::new();
        f.write("Żółw.md", "ż");
        f.write("ab.md", "a");
        f.write("Ąb/zeszyt.md", "z");
        f.write("Ąb/obraz.png", b"\x89PNG");
        f.write("Zadania/Dom/łódź.md", "ł");
        f.write(".obsidian/app.json", "{}"); // ignored
        assert!(f.open());
        let described = |list: &[brulion_vault::FileStat]| -> Vec<String> {
            list.iter()
                .map(|s| format!("{} {} {} {}", s.path, s.is_dir, s.size, s.mtime))
                .collect()
        };
        // Copies held by callers stay as they were.
        let held_files = f.v().files();
        let held_markdown = f.v().markdown_files();
        let held_folders = f.v().folders();
        let before = [
            described(&held_files),
            described(&held_markdown),
            described(&held_folders),
        ]
        .concat();
        for round in 0..3usize {
            let n = round.to_string();
            let src = ChangeSource::User;
            match step {
                "writeText" => assert!(f.v().write_text(
                    "Ąb/zeszyt.md",
                    &format!("zeszyt ę {}", n.repeat(round + 1)),
                    src
                )),
                "writeBinary" => {
                    let mut bytes = b"\x89PNG".to_vec();
                    bytes.extend(n.repeat(round + 2).bytes());
                    assert!(f.v().write_binary("Ąb/obraz.png", &bytes, src));
                }
                "writeTextIfUnchanged" => {
                    let current = f.text("Zadania/Dom/łódź.md");
                    assert_eq!(
                        f.v().write_text_if_unchanged(
                            "Zadania/Dom/łódź.md",
                            &format!("{current}ń"),
                            &current,
                            src
                        ),
                        WriteOutcome::Written
                    );
                }
                "create" => assert!(!f.v().create("Ąb/nowa ąę.md", "nowa", src).is_empty()),
                "createFolder" => assert!(f.v().create_folder(&format!("Puste ść {n}"))),
                "remove" => {
                    let doomed = ["ab.md", "Ąb/zeszyt.md", "Zadania/Dom"];
                    assert!(f.v().remove(doomed[round], src));
                }
                "renameFile" => {
                    let chain = ["Żółw.md", "Ąb/Żółw.md", "Żółw 2.md", "Zadania/Dom/żółw.md"];
                    assert!(
                        f.v().rename(chain[round], chain[round + 1], src),
                        "{step} {round}"
                    );
                }
                "renameFolder" => {
                    let chain = ["Zadania", "Projekty", "Ąb/Projekty", "Ćwiczenia"];
                    assert!(
                        f.v().rename(chain[round], chain[round + 1], src),
                        "{step} {round}"
                    );
                }
                _ => {
                    f.write("ab.md", format!("zmienione {n}"));
                    f.write(&format!("Zadania/obce {n}.md"), "obce");
                    assert!(!f.v().rescan().is_empty());
                }
            }
            let mut fresh = Vault::new(&f.root(), "", Arc::new(f.fs.clone()), f.clock.clone());
            assert!(fresh.open().is_ok());
            assert_eq!(
                described(&f.v().files()),
                described(&fresh.files()),
                "{step} {round}"
            );
            assert_eq!(
                described(&f.v().markdown_files()),
                described(&fresh.markdown_files()),
                "{step} {round}"
            );
            assert_eq!(
                stat_paths(&f.v().folders()),
                stat_paths(&fresh.folders()),
                "{step} {round}"
            );
        }
        assert_eq!(
            [
                described(&held_files),
                described(&held_markdown),
                described(&held_folders)
            ]
            .concat(),
            before
        );
    }
}

#[test]
fn write_if_unchanged_failures() {
    let mut f = Fixture::new();
    f.write("F/a.md", "x");
    assert!(f.open());
    assert_eq!(
        f.v()
            .write_text_if_unchanged("", "x", "", ChangeSource::User),
        WriteOutcome::Failed
    );
    assert_eq!(
        f.v()
            .write_text_if_unchanged("F", "x", "", ChangeSource::User),
        WriteOutcome::Failed
    ); // a folder
    let mut closed = Vault::new(&f.root(), "", Arc::new(f.fs.clone()), f.clock.clone());
    assert_eq!(
        closed.write_text_if_unchanged("F/a.md", "y", "x", ChangeSource::User),
        WriteOutcome::Failed
    );
}

#[test]
fn history_reason_of_own_writes() {
    let mut f = Fixture::new();
    f.write("a.md", "v0");
    assert!(f.open());
    f.v().set_history_reason("cli");
    assert!(f.v().write_text("a.md", "v1", ChangeSource::User));
    f.clock.advance_ms(1000);
    f.write("a.md", "z innego programu");
    assert!(f.v().write_text("a.md", "v2", ChangeSource::User));
    // Its own writes say "cli"; what another program replaced stays "external".
    assert_eq!(
        f.history_reasons("a.md"),
        strings(&["cli", "external", "cli"])
    );
    assert_eq!(
        f.history_contents("a.md"),
        strings(&["z innego programu", "v1", "v0"])
    );
}

#[test]
fn write_after_an_unseen_delete() {
    let mut f = Fixture::new();
    f.write("a.md", "stara treść");
    assert!(f.open());
    assert_eq!(f.text("a.md"), "stara treść");
    assert!(f.remove_behind("a.md"));
    assert!(f.v().write_text("a.md", "nowa treść", ChangeSource::User));
    assert_eq!(
        f.changes(),
        strings(&["delete:a.md@external", "create:a.md@user"])
    );
    assert_eq!(f.history_contents("a.md"), strings(&["stara treść"]));
}

#[test]
fn unseen_identical_change_makes_the_write_a_noop() {
    let mut f = Fixture::new();
    f.write("a.md", "v0");
    assert!(f.open());
    assert_eq!(f.text("a.md"), "v0");
    let mtime = next_fake_mtime();
    f.write_at("a.md", "to samo", mtime);
    assert!(f.v().write_text("a.md", "to samo", ChangeSource::User));
    assert_eq!(f.changes(), strings(&["modify:a.md@external"]));
    let abs = f.abs("a.md");
    assert_eq!(disk_mtime(&f.fs, &abs), mtime); // not rewritten by us
}

#[test]
fn failed_write_keeps_the_original() {
    let mut f = Fixture::new();
    f.write("F/a.md", "disk");
    assert!(f.open());
    let dir = f.abs("F");
    assert!(f.fs.set_permissions(&dir, true, false, true));
    assert!(!f.v().write_text("F/a.md", "lost", ChangeSource::User));
    assert!(!f.v().error_string().is_empty());
    assert!(f.v().create("F/b.md", "x", ChangeSource::User).is_empty());
    assert!(f.fs.set_permissions(&dir, true, true, true));
    assert_eq!(f.read("F/a.md"), b"disk");
    assert_eq!(f.text("F/a.md"), "disk");
    assert!(f.v().write_text("F/a.md", "disk", ChangeSource::User)); // same as the disk: no-op
    // (The permission change itself is no change of a file.)
    assert!(f.changes().is_empty());
    assert_eq!(f.disk_files(), strings(&["F/a.md"])); // no temporary files left
}

#[test]
fn atomic_writes_leave_no_temporary_files() {
    let mut f = Fixture::new();
    assert!(f.open());
    for i in 0..20 {
        assert!(f.v().write_text(
            "Dziennik/2026-10-14.md",
            &format!("- wersja {i}\r\n"),
            ChangeSource::User
        ));
    }
    assert_eq!(f.disk_files(), strings(&["Dziennik/2026-10-14.md"]));
    assert_eq!(f.read("Dziennik/2026-10-14.md"), b"- wersja 19\r\n");
    assert_eq!(f.reports(), 20);
}

#[test]
fn content_is_preserved_byte_for_byte() {
    let mut f = Fixture::new();
    assert!(f.open());
    let content =
        "# Zażółć gęślą jaźń\r\n- [ ] zadanie ⏰ 2026-10-15 09:00\r\n\r\n\tkod\rstary mac\n";
    assert!(
        f.v()
            .write_text("Dziennik/2026-10-14 środa.md", content, ChangeSource::User)
    );
    assert_eq!(f.read("Dziennik/2026-10-14 środa.md"), content.as_bytes());
    assert_eq!(f.text("Dziennik/2026-10-14 środa.md"), content);
    let created = f.v().create("Ćwiczenia ąę.md", content, ChangeSource::User);
    assert_eq!(created, "Ćwiczenia ąę.md");
    assert_eq!(f.read(&created), content.as_bytes());
}

#[test]
fn byte_order_mark_is_kept() {
    let mut f = Fixture::new();
    f.write("bom.md", b"\xEF\xBB\xBFstara\r\n");
    f.write("bom2.md", b"\xEF\xBB\xBFx");
    assert!(f.open());
    assert_eq!(f.text("bom.md"), "stara\r\n");
    assert!(f.v().write_text("bom.md", "nowa\r\n", ChangeSource::User));
    assert_eq!(f.read("bom.md"), b"\xEF\xBB\xBFnowa\r\n");
    assert!(f.v().write_text("bom2.md", "y", ChangeSource::User)); // never read before
    assert_eq!(f.read("bom2.md"), b"\xEF\xBB\xBFy");
    assert!(f.v().write_text("plain.md", "z", ChangeSource::User));
    assert_eq!(f.read("plain.md"), b"z");
    assert!(f.v().write_text("bom.md", "nowa\r\n", ChangeSource::User)); // unchanged incl. the BOM
    assert_eq!(f.reports(), 3);
}

#[test]
fn write_binary_reports_changes_and_skips_identical_bytes() {
    let mut f = Fixture::new();
    assert!(f.open());
    assert!(
        f.v()
            .write_binary("assets/a.bin", b"\x01\x02", ChangeSource::User)
    );
    assert!(
        f.v()
            .write_binary("assets/a.bin", b"\x01\x02", ChangeSource::User)
    );
    assert!(
        f.v()
            .write_binary("assets/a.bin", b"\x03", ChangeSource::Import)
    );
    assert_eq!(
        f.changes(),
        strings(&["create:assets/a.bin@user", "modify:assets/a.bin@import"])
    );
    assert_eq!(f.v().read_binary("assets/a.bin").unwrap(), b"\x03");
}

#[test]
fn write_binary_snapshots_the_text_of_a_note() {
    let mut f = Fixture::new();
    f.write("Notatka.md", "lokalna wersja — zażółć");
    f.write("ćma.md", "ćma");
    assert!(f.open());
    assert!(
        f.v()
            .write_binary("Notatka.md", "zdalna wersja".as_bytes(), ChangeSource::Sync)
    );
    assert_eq!(f.history_reasons("Notatka.md"), strings(&["sync"]));
    assert_eq!(
        f.history_contents("Notatka.md"),
        strings(&["lokalna wersja — zażółć"])
    );
    assert_eq!(f.text("Notatka.md"), "zdalna wersja");
    let abs = f.abs("ćma.md");
    let before = disk_mtime(&f.fs, &abs);
    assert!(
        f.v()
            .write_binary("ćma.md", "ćma".as_bytes(), ChangeSource::Sync)
    ); // same bytes
    assert_eq!(disk_mtime(&f.fs, &abs), before);
    assert_eq!(f.changes(), strings(&["modify:Notatka.md@sync"]));
}

// --- staged writes (a download in pieces) ---------------------------------------------------

fn staged(f: &mut Fixture, path: &str, bytes: &[u8]) -> String {
    let (file, mut writer) = f.v().new_staging_file(path).expect("a staging file");
    std::io::Write::write_all(&mut writer, bytes).unwrap();
    file
}

#[test]
fn staged_write_replaces_the_file_in_one_step() {
    let mut f = Fixture::new();
    f.write("Wakacje/łódź.mp4", "stara wersja");
    assert!(f.open());
    let film: Vec<u8> = (0..3 * brulion_vault::PIECE_BYTES + 17)
        .map(|i| ((i * 31 + 7) & 0xff) as u8)
        .collect();
    let file = staged(&mut f, "Wakacje/łódź.mp4", &film);
    // Next to the file, with a name no listing, sync or backup takes in.
    assert_eq!(brulion_vault::util::parent_dir(&file), f.abs("Wakacje"));
    assert!(
        file.rsplit('/')
            .next()
            .unwrap()
            .starts_with(".brulion-tmp-")
    );
    assert_eq!(f.read("Wakacje/łódź.mp4"), b"stara wersja"); // untouched while it is written
    f.v().rescan();
    assert_eq!(f.files(), strings(&["Wakacje/łódź.mp4"]));
    assert!(
        f.v()
            .write_staged("Wakacje/łódź.mp4", &file, ChangeSource::Sync)
    );
    assert_eq!(f.read("Wakacje/łódź.mp4"), film);
    assert!(f.fs.metadata(&file).is_none());
    assert_eq!(f.changes(), strings(&["modify:Wakacje/łódź.mp4@sync"]));
    assert_eq!(
        f.v().stat("Wakacje/łódź.mp4").unwrap().size,
        film.len() as i64
    );
    // The vault knows what it wrote: the same bytes staged again change nothing.
    let again = staged(&mut f, "Wakacje/łódź.mp4", &film);
    assert!(
        f.v()
            .write_staged("Wakacje/łódź.mp4", &again, ChangeSource::Sync)
    );
    assert!(f.fs.metadata(&again).is_none());
    assert_eq!(f.changes().len(), 1);
    f.v().rescan();
    assert_eq!(f.changes().len(), 1); // its own write is no external change
    assert_eq!(f.disk_files(), strings(&["Wakacje/łódź.mp4"]));
}

#[test]
fn staged_write_makes_its_folder_and_takes_in_a_change_behind_its_back() {
    let mut f = Fixture::new();
    f.write("skan.pdf", "pierwsza");
    assert!(f.open());
    let nested = staged(&mut f, "Nowy folder/Żółw.pdf", b"nowy plik");
    assert!(
        f.v()
            .write_staged("Nowy folder/Żółw.pdf", &nested, ChangeSource::User)
    );
    assert_eq!(f.read("Nowy folder/Żółw.pdf"), b"nowy plik");
    // Another program wrote the file meanwhile: taken in first (External), then replaced.
    f.write("skan.pdf", "druga, z innego programu");
    let file = staged(&mut f, "skan.pdf", b"trzecia");
    assert!(f.v().write_staged("skan.pdf", &file, ChangeSource::Sync));
    assert_eq!(f.read("skan.pdf"), b"trzecia");
    assert_eq!(
        f.changes(),
        strings(&[
            "create:Nowy folder/Żółw.pdf@user",
            "modify:skan.pdf@external",
            "modify:skan.pdf@sync"
        ])
    );
}

#[test]
fn staged_create_finds_a_free_name() {
    let mut f = Fixture::new();
    f.write("Projekt/plan.pdf", "jest");
    assert!(f.open());
    let file = staged(&mut f, "Projekt/plan.pdf", b"kopia");
    assert_eq!(
        f.v()
            .create_staged("Projekt/plan.pdf", &file, ChangeSource::Sync),
        "Projekt/plan 2.pdf"
    );
    assert_eq!(f.read("Projekt/plan 2.pdf"), b"kopia");
    assert_eq!(f.read("Projekt/plan.pdf"), b"jest");
    assert!(f.fs.metadata(&file).is_none());
}

#[test]
fn staged_write_fails_without_leaving_anything() {
    let mut f = Fixture::new();
    f.write("a.png", "obraz");
    f.write("folder/b.md", "b");
    assert!(f.open());
    // A staging file that is gone (or never was): nothing written, false.
    let gone = f.abs(".brulion-tmp-0123456789abcdef");
    assert!(!f.v().write_staged("a.png", &gone, ChangeSource::User));
    assert_eq!(f.read("a.png"), b"obraz");
    // Onto a folder: refused, the staging file removed.
    let file = staged(&mut f, "folder", b"x");
    assert!(!f.v().write_staged("folder", &file, ChangeSource::User));
    assert!(f.fs.metadata(&file).is_none());
    assert_eq!(f.disk_files(), strings(&["a.png", "folder/b.md"]));
    assert!(f.changes().is_empty());
}

#[test]
fn create_binary_from_copies_a_file_in_pieces() {
    let mut f = Fixture::new();
    assert!(f.open());
    let source = format!("{TMP}/rozpakowane/zdjęcie.jpg");
    let photo = vec![b'j'; 2 * brulion_vault::PIECE_BYTES + 5];
    assert!(f.fs.write_file(&source, &photo, None));
    assert_eq!(
        f.v()
            .create_binary_from("assets/Import/zdjęcie.jpg", &source, ChangeSource::Import),
        "assets/Import/zdjęcie.jpg"
    );
    assert_eq!(f.read("assets/Import/zdjęcie.jpg"), photo);
    assert!(f.fs.metadata(&source).is_some()); // the source stays
    assert_eq!(
        f.changes(),
        strings(&["create:assets/Import/zdjęcie.jpg@import"])
    );
    assert!(
        f.v()
            .create_binary_from("brak.jpg", &format!("{TMP}/nie-ma.jpg"), ChangeSource::User)
            .is_empty()
    );
    assert_eq!(f.disk_files(), strings(&["assets/Import/zdjęcie.jpg"]));
}

#[test]
fn open_for_reading_refuses_links_and_folders() {
    let mut f = Fixture::new();
    f.write("duży.bin", "zawartość");
    f.write("folder/x.md", "x");
    let link = f.abs("link.bin");
    assert!(f.fs.symlink(&format!("{TMP}/sekret"), &link));
    assert!(f.open());
    let mut file = f.v().open_for_reading("duży.bin").expect("open");
    let mut got = Vec::new();
    std::io::Read::read_to_end(&mut file, &mut got).unwrap();
    assert_eq!(got, "zawartość".as_bytes());
    assert!(f.v().open_for_reading("folder").is_none());
    assert!(f.v().open_for_reading("brak.bin").is_none());
    assert!(f.v().open_for_reading("link.bin").is_none());
    assert!(
        f.v().error_string().contains("link"),
        "{}",
        f.v().error_string()
    );
}

#[test]
fn write_onto_a_folder_or_empty_path_fails() {
    let mut f = Fixture::new();
    f.write("folder/a.md", "a");
    assert!(f.open());
    assert!(!f.v().write_text("folder", "x", ChangeSource::User));
    assert!(f.v().error_string().contains("folder"));
    assert!(!f.v().write_text("", "x", ChangeSource::User));
    assert!(
        !f.v()
            .write_text("folder/a.md/x.md", "x", ChangeSource::User)
    ); // a file is in the way
    assert!(f.changes().is_empty());
    assert_eq!(f.disk_files(), strings(&["folder/a.md"]));
}

#[test]
fn write_to_a_distinct_case_variant() {
    // On case-sensitive storage "notatka.md" is a different file from "Notatka.md".
    let mut f = Fixture::new();
    f.write("Notatka.md", "duża");
    assert!(f.open());
    f.write("notatka.md", "mała, inna");
    assert!(
        f.v()
            .write_text("notatka.md", "mała, nowa", ChangeSource::User)
    );
    assert_eq!(f.read("Notatka.md"), "duża".as_bytes());
    assert_eq!(f.read("notatka.md"), "mała, nowa".as_bytes());
    assert_eq!(f.files(), strings(&["Notatka.md", "notatka.md"]));
}

// ---- create ----------------------------------------------------------------------------------

#[test]
fn create_picks_unique_paths() {
    let mut f = Fixture::new();
    f.write("Nowa notatka.md", "x");
    f.write("folder/strona.md", "y");
    assert!(f.open());
    let u = ChangeSource::User;
    assert_eq!(f.v().create("Inna.md", "a", u), "Inna.md");
    assert_eq!(f.v().create("Nowa notatka.md", "b", u), "Nowa notatka 2.md");
    assert_eq!(f.v().create("Nowa notatka.md", "c", u), "Nowa notatka 3.md");
    assert_eq!(
        f.v().create("folder/Strona.md", "d", u),
        "folder/Strona 2.md"
    ); // case-insensitive
    assert_eq!(f.text("Nowa notatka.md"), "x");
    assert_eq!(f.text("Nowa notatka 3.md"), "c");
    assert_eq!(
        f.changes(),
        strings(&[
            "create:Inna.md@user",
            "create:Nowa notatka 2.md@user",
            "create:Nowa notatka 3.md@user",
            "create:folder/Strona 2.md@user"
        ])
    );
    assert!(f.v().create("", "x", u).is_empty());
}

#[test]
fn create_uses_folders_as_spelled() {
    let mut f = Fixture::new();
    f.write("Projekty/Dom.md", "dom");
    f.write("Projekty/Łąki/Żółw.md", "żółw");
    assert!(f.open());
    let u = ChangeSource::User;
    assert_eq!(
        f.v().create("projekty/Ogród.md", "a", u),
        "Projekty/Ogród.md"
    );
    assert_eq!(
        f.v().create("PROJEKTY/łąki/Nowa.md", "b", u),
        "Projekty/Łąki/Nowa.md"
    );
    assert_eq!(f.v().create("projekty/dom.md", "c", u), "Projekty/dom 2.md"); // the file is taken
    assert_eq!(
        f.v().create_binary("projekty/nowy/zdjęcie.png", b"\x01", u),
        "Projekty/nowy/zdjęcie.png"
    );
    assert_eq!(
        f.disk_files(),
        strings(&[
            "Projekty/Dom.md",
            "Projekty/Ogród.md",
            "Projekty/dom 2.md",
            "Projekty/nowy/zdjęcie.png",
            "Projekty/Łąki/Nowa.md",
            "Projekty/Łąki/Żółw.md"
        ])
    );
    assert_eq!(
        f.v().existing_case("projekty/łąki/żółw.md"),
        "Projekty/Łąki/Żółw.md"
    );
    assert_eq!(
        f.v().existing_case("projekty/inne/x.md"),
        "Projekty/inne/x.md"
    );
    assert_eq!(f.v().existing_case("Projekty/Dom.md"), "Projekty/Dom.md");
    assert_eq!(f.v().existing_case(""), "");
}

#[test]
fn create_never_overwrites_an_unknown_file() {
    let mut f = Fixture::new();
    assert!(f.open());
    f.write("Pomysł.md", "cudzy");
    assert_eq!(
        f.v().create("Pomysł.md", "mój", ChangeSource::User),
        "Pomysł 2.md"
    );
    assert_eq!(f.read("Pomysł.md"), "cudzy".as_bytes());
}

#[test]
fn create_avoids_folders_and_keeps_extension_case() {
    let mut f = Fixture::new();
    f.write("Projekt/a.md", "a");
    f.write("Raport.PDF", b"\x01");
    assert!(f.open());
    let u = ChangeSource::User;
    assert_eq!(f.v().create("Projekt", "x", u), "Projekt 2");
    assert_eq!(
        f.v().create_binary("Raport.PDF", b"\x02", u),
        "Raport 2.PDF"
    );
    assert_eq!(f.v().create("Szkic.Md", "a", u), "Szkic.Md");
    assert_eq!(f.v().create("szkic.md", "b", u), "szkic 2.md");
    assert_eq!(
        f.v().create_binary("assets/img.png", b"\x01", u),
        "assets/img.png"
    );
    assert_eq!(
        f.v().create_binary("assets/img.png", b"\x02", u),
        "assets/img 2.png"
    );
}

#[test]
fn create_sees_names_freed_or_taken_by_other_operations() {
    let mut f = Fixture::new();
    f.write("Ala.md", "a");
    f.write("F/x.md", "x");
    assert!(f.open());
    let u = ChangeSource::User;
    assert!(f.v().rename("Ala.md", "Ola.md", u));
    assert_eq!(f.v().create("ala.md", "1", u), "ala.md");
    assert_eq!(f.v().create("OLA.md", "2", u), "OLA 2.md");
    assert!(f.v().remove("Ola.md", u));
    assert_eq!(f.v().create("ola.md", "3", u), "ola.md");
    assert!(f.v().rename("F", "G", u));
    assert_eq!(f.v().create("f", "4", u), "f");
    assert_eq!(f.v().create("g", "5", u), "g 2");
    assert!(f.remove_behind("ala.md"));
    f.v().rescan();
    assert_eq!(f.v().create("Ala.md", "6", u), "Ala.md");
}

#[test]
fn create_folder() {
    let mut f = Fixture::new();
    assert!(f.open());
    assert!(f.v().create_folder("Projekty/Dom/Łazienka"));
    assert_eq!(
        f.folders(),
        strings(&["Projekty", "Projekty/Dom", "Projekty/Dom/Łazienka"])
    );
    let abs = f.abs("Projekty/Dom/Łazienka");
    assert!(f.fs.metadata(&abs).unwrap().is_dir());
    assert!(f.v().create_folder("Projekty")); // exists already: fine
    assert!(f.v().write_text("plik.md", "x", ChangeSource::User));
    assert!(!f.v().create_folder("plik.md"));
    assert!(!f.v().create_folder("plik.md/podfolder"));
    assert!(!f.v().create_folder(""));
    assert_eq!(f.changes(), strings(&["create:plik.md@user"]));
}

// ---- trash -----------------------------------------------------------------------------------

#[test]
fn remove_moves_to_the_trash() {
    let mut f = Fixture::new();
    f.write("Projekty/Dom.md", "dom");
    assert!(f.open());
    assert_eq!(f.text("Projekty/Dom.md"), "dom");
    assert!(f.v().remove("Projekty/Dom.md", ChangeSource::User));
    assert_eq!(f.changes(), strings(&["delete:Projekty/Dom.md@user"]));
    assert!(!f.v().exists("Projekty/Dom.md"));
    assert_eq!(f.read(".trash/Projekty/Dom.md"), b"dom");
    assert_eq!(
        stat_paths(&f.v().trash()),
        strings(&[".trash/Projekty/Dom.md"])
    );
    assert!(f.v().read_text("Projekty/Dom.md").is_none());
    assert_eq!(f.folders(), strings(&["Projekty"])); // the folder stays
}

#[test]
fn trash_paths_get_a_stamp_when_taken() {
    let mut f = Fixture::new();
    f.write("a.md", "first");
    assert!(f.open());
    let u = ChangeSource::User;
    assert!(f.v().remove("a.md", u));
    assert!(f.v().write_text("a.md", "second", u));
    assert!(f.v().remove("a.md", u));
    assert!(f.v().write_text("a.md", "third", u));
    assert!(f.v().remove("a.md", u));
    f.clock.advance_ms(1000);
    assert!(f.v().write_text("a.md", "fourth", u));
    assert!(f.v().remove("a.md", u));
    assert_eq!(f.read(".trash/a.md"), b"first");
    assert_eq!(f.read(".trash/a (20261014-101112).md"), b"second");
    assert_eq!(f.read(".trash/a (20261014-101112) 2.md"), b"third");
    assert_eq!(f.read(".trash/a (20261014-101113).md"), b"fourth");
}

#[test]
fn remove_folders_recursively() {
    let mut f = Fixture::new();
    f.write("P/a.md", "a");
    f.write("P/sub/b.md", "b");
    f.write("P2/c.md", "c");
    assert!(f.open());
    assert!(f.v().remove("P", ChangeSource::User));
    assert_eq!(
        sorted(f.changes()),
        strings(&["delete:P/a.md@user", "delete:P/sub/b.md@user"])
    );
    assert_eq!(f.reports(), 1);
    assert_eq!(f.folders(), strings(&["P2"]));
    assert_eq!(
        f.disk_files(),
        strings(&[".trash/P/a.md", ".trash/P/sub/b.md", "P2/c.md"])
    );
}

#[test]
fn removing_something_missing() {
    let mut f = Fixture::new();
    f.write("a.md", "a");
    assert!(f.open());
    assert!(f.v().remove("missing.md", ChangeSource::User));
    assert!(f.changes().is_empty());
    assert!(f.remove_behind("a.md"));
    assert!(f.v().remove("a.md", ChangeSource::User)); // stale cache entry: just forgotten
    assert_eq!(f.changes(), strings(&["delete:a.md@user"]));
    assert!(!f.v().exists("a.md"));
    assert!(!f.v().remove("", ChangeSource::User));
}

#[test]
fn restore_to_the_original_path() {
    let mut f = Fixture::new();
    f.write("Książki/Lalka.md", "Prus");
    assert!(f.open());
    assert!(f.v().remove("Książki/Lalka.md", ChangeSource::User));
    let info = f.v().trash_info(".trash/Książki/Lalka.md");
    assert_eq!(info.original, "Książki/Lalka.md");
    assert_eq!(info.deleted_at_ms, Some(CLOCK_START_MS));
    assert_eq!(
        f.v().restore(".trash/Książki/Lalka.md", ChangeSource::User),
        "Książki/Lalka.md"
    );
    assert_eq!(f.text("Książki/Lalka.md"), "Prus");
    assert_eq!(
        f.changes(),
        strings(&[
            "delete:Książki/Lalka.md@user",
            "create:Książki/Lalka.md@user"
        ])
    );
    assert!(f.v().trash().is_empty());
    assert!(!f.exists_behind(".trash/Książki")); // emptied trash folders go
    assert!(f.v().store_ref().keys("trash/").is_empty());
}

#[test]
fn free_path_reads_its_name_as_the_vault_does() {
    let mut f = Fixture::new();
    f.write("assets/Żółw.svg", "x");
    assert!(f.open());
    for name in [
        "assets/Żółw.svg",
        "./assets//ŻÓŁW.svg",
        "assets/Z\u{307}o\u{301}łw.svg",
    ] {
        let free = f.v().free_path(name, false);
        assert!(
            free.starts_with("assets/") && free.ends_with(" 2.svg"),
            "{name}: {free}"
        );
    }
    assert_eq!(
        f.v().free_path("./assets//inny.svg", false),
        "assets/inny.svg"
    );
}

#[test]
fn restore_stamped_copies_to_free_paths() {
    let mut f = Fixture::new();
    f.write("a.md", "one");
    assert!(f.open());
    let u = ChangeSource::User;
    assert!(f.v().remove("a.md", u));
    assert!(f.v().write_text("a.md", "two", u));
    assert!(f.v().remove("a.md", u));
    assert!(f.v().write_text("a.md", "three", u));
    let stamped = ".trash/a (20261014-101112).md";
    assert_eq!(f.v().trash_info(stamped).original, "a.md");
    assert_eq!(f.v().restore(stamped, u), "a 2.md");
    assert_eq!(f.text("a 2.md"), "two");
    assert_eq!(f.v().restore(".trash/a.md", u), "a 3.md");
    assert_eq!(f.text("a 3.md"), "one");
}

#[test]
fn restore_folders_and_files_of_trashed_folders() {
    let mut f = Fixture::new();
    f.write("F/a.md", "a");
    f.write("F/b.md", "b");
    f.write("G/c.md", "c");
    assert!(f.open());
    let u = ChangeSource::User;
    assert!(f.v().remove("F", u));
    assert!(f.v().remove("G", u));
    f.clear();
    assert_eq!(f.v().trash_info(".trash/G/c.md").original, "G/c.md"); // from the folder's metadata
    assert_eq!(f.v().restore(".trash/G/c.md", u), "G/c.md");
    assert_eq!(f.v().restore(".trash/F", u), "F");
    assert_eq!(
        sorted(f.changes()),
        strings(&[
            "create:F/a.md@user",
            "create:F/b.md@user",
            "create:G/c.md@user"
        ])
    );
    assert_eq!(f.files(), strings(&["F/a.md", "F/b.md", "G/c.md"]));
    assert_eq!(f.folders(), strings(&["F", "G"]));
}

#[test]
fn restore_without_metadata() {
    // Deleted on another device: the original path comes from the trash path.
    let mut f = Fixture::new();
    let trashed = ".trash/Notatki (20261001-080000)/x (20261002-090000) 3.md";
    f.write(trashed, "x");
    assert!(f.open());
    let info = f.v().trash_info(trashed);
    assert_eq!(info.original, "Notatki/x.md");
    assert!(info.deleted_at_ms.is_none());
    assert_eq!(f.v().restore(trashed, ChangeSource::User), "Notatki/x.md");
    assert_eq!(f.read("Notatki/x.md"), b"x");
}

#[test]
fn unusable_trash_metadata_is_ignored() {
    use brulion_qtjson::{Object, Value};
    let mut f = Fixture::new();
    f.write(".trash/x.md", "x");
    f.write(".trash/y.md", "y");
    assert!(f.open());
    let mut x = Object::new();
    x.insert("original", Value::from(""));
    x.insert("deletedAt", Value::from(1i64));
    f.v().store().set("trash/.trash/x.md", Value::Object(x));
    let mut y = Object::new();
    y.insert("original", Value::from(".trash/z.md"));
    f.v().store().set("trash/.trash/y.md", Value::Object(y));
    assert_eq!(f.v().trash_info(".trash/x.md").original, "x.md");
    assert_eq!(f.v().trash_info(".trash/y.md").original, "y.md");
    assert_eq!(f.v().restore(".trash/x.md", ChangeSource::User), "x.md");
}

#[test]
fn restore_rejects_bad_paths() {
    let mut f = Fixture::new();
    f.write("a.md", "a");
    assert!(f.open());
    assert!(f.v().restore("a.md", ChangeSource::User).is_empty());
    assert!(!f.v().error_string().is_empty());
    assert!(
        f.v()
            .restore(".trash/missing.md", ChangeSource::User)
            .is_empty()
    );
    assert!(f.v().restore(".trash", ChangeSource::User).is_empty());
    assert!(f.v().trash_info("a.md").original.is_empty());
}

#[test]
fn deleting_inside_the_trash_is_permanent() {
    let mut f = Fixture::new();
    f.write("a.md", "a");
    f.write("b.md", "b");
    assert!(f.open());
    let u = ChangeSource::User;
    assert!(f.v().remove("a.md", u));
    assert!(f.v().remove("b.md", u));
    assert!(f.v().remove(".trash/a.md", u));
    assert!(!f.exists_behind(".trash/a.md"));
    assert_eq!(f.read(".trash/b.md"), b"b");
    assert_eq!(
        f.v().store_ref().keys("trash/"),
        strings(&["trash/.trash/b.md"])
    );
    assert!(f.v().empty_trash());
    assert!(f.v().trash().is_empty());
    assert!(f.v().store_ref().keys("trash/").is_empty());
    assert!(!f.exists_behind(".trash"));
    assert_eq!(
        f.changes(),
        strings(&["delete:a.md@user", "delete:b.md@user"])
    );
}

#[test]
fn remove_permanently() {
    let mut f = Fixture::new();
    f.write("a.md", "a");
    f.write("F/b.md", "b");
    assert!(f.open());
    assert!(f.v().remove_permanently("a.md", ChangeSource::User));
    assert!(f.v().remove_permanently("F", ChangeSource::User));
    assert!(f.disk_files().is_empty());
    assert_eq!(
        f.changes(),
        strings(&["delete:a.md@user", "delete:F/b.md@user"])
    );
    assert!(f.v().trash().is_empty());
    assert!(f.folders().is_empty());
}

#[test]
fn trash_folder_name_taken_by_a_trashed_file() {
    let mut f = Fixture::new();
    f.write("Zakupy", "plik bez rozszerzenia");
    assert!(f.open());
    let u = ChangeSource::User;
    assert!(f.v().remove("Zakupy", u));
    assert_eq!(f.disk_files(), strings(&[".trash/Zakupy"]));
    f.clock.advance_ms(1000);
    assert!(f.v().write_text("Zakupy/Lista ż.md", "- masło", u));
    assert!(f.v().remove("Zakupy/Lista ż.md", u));
    assert_eq!(
        f.disk_files(),
        strings(&[
            ".trash/Zakupy",
            ".trash/Zakupy (20261014-101113)/Lista ż.md"
        ])
    );
    assert!(f.files().is_empty());
    assert_eq!(
        f.v()
            .restore(".trash/Zakupy (20261014-101113)/Lista ż.md", u),
        "Zakupy/Lista ż.md"
    );
    assert_eq!(f.text("Zakupy/Lista ż.md"), "- masło");
}

#[test]
fn trash_folder_name_taken_without_metadata() {
    let mut f = Fixture::new();
    f.write("Projekt", "plik");
    assert!(f.open());
    let u = ChangeSource::User;
    assert!(f.v().remove("Projekt", u));
    f.clock.advance_ms(1000);
    assert!(
        f.v()
            .write_text("Projekt/Etap 1/zadania.md", "- [ ] ćwiczenie", u)
    );
    assert!(f.v().remove("Projekt/Etap 1", u));
    let trashed = ".trash/Projekt (20261014-101113)/Etap 1/zadania.md";
    assert_eq!(f.disk_files(), strings(&[".trash/Projekt", trashed]));
    f.v().store().clear();
    assert_eq!(f.v().restore(trashed, u), "Projekt/Etap 1/zadania.md");
}

#[test]
fn restore_into_a_free_folder_when_the_original_is_now_a_file() {
    let mut f = Fixture::new();
    f.write("Przepisy/Żurek.md", "- zakwas");
    assert!(f.open());
    let u = ChangeSource::User;
    assert!(f.v().remove("Przepisy", u));
    assert!(f.v().write_text("Przepisy", "teraz to plik", u));
    assert_eq!(
        f.v().restore(".trash/Przepisy/Żurek.md", u),
        "Przepisy 2/Żurek.md"
    );
    assert_eq!(
        f.disk_files(),
        strings(&["Przepisy", "Przepisy 2/Żurek.md"])
    );
    assert_eq!(f.files(), strings(&["Przepisy", "Przepisy 2/Żurek.md"]));
}

// ---- rename ----------------------------------------------------------------------------------

#[test]
fn rename_a_file_keeps_content_and_history() {
    let mut f = Fixture::new();
    f.write("stara.md", "v0");
    assert!(f.open());
    let u = ChangeSource::User;
    assert!(f.v().write_text("stara.md", "v1", u));
    f.clock.advance_ms(1000);
    assert!(f.v().rename("stara.md", "Archiwum/nowa.md", u));
    assert_eq!(
        f.changes(),
        strings(&[
            "modify:stara.md@user",
            "rename:stara.md->Archiwum/nowa.md@user"
        ])
    );
    assert_eq!(f.text("Archiwum/nowa.md"), "v1");
    assert_eq!(f.history_contents("Archiwum/nowa.md"), strings(&["v0"]));
    assert!(f.v().history().unwrap().list("stara.md").is_empty());
    assert!(!f.v().exists("stara.md"));
    assert!(f.v().exists("Archiwum"));
    assert!(f.v().rescan().is_empty());
}

#[test]
fn rename_a_folder_emits_one_change_per_file() {
    let mut f = Fixture::new();
    f.write("Projekty/a.md", "a");
    f.write("Projekty/Dom/b.md", "b");
    f.write("Projekty/img.png", b"\x01");
    f.write("Inne/c.md", "c");
    assert!(f.open());
    assert!(
        f.v()
            .rename("Projekty", "Archiwum/Projekty 2025", ChangeSource::User)
    );
    assert_eq!(
        sorted(f.changes()),
        strings(&[
            "rename:Projekty/Dom/b.md->Archiwum/Projekty 2025/Dom/b.md@user",
            "rename:Projekty/a.md->Archiwum/Projekty 2025/a.md@user",
            "rename:Projekty/img.png->Archiwum/Projekty 2025/img.png@user"
        ])
    );
    assert_eq!(f.reports(), 1);
    assert_eq!(
        f.folders(),
        strings(&[
            "Archiwum",
            "Archiwum/Projekty 2025",
            "Archiwum/Projekty 2025/Dom",
            "Inne"
        ])
    );
    assert_eq!(f.text("Archiwum/Projekty 2025/Dom/b.md"), "b");
    assert!(f.v().rescan().is_empty());
}

#[test]
fn rename_refusals() {
    let mut f = Fixture::new();
    f.write("a.md", "a");
    f.write("b.md", "b");
    f.write("F/x.md", "x");
    assert!(f.open());
    let u = ChangeSource::User;
    assert!(!f.v().rename("a.md", "b.md", u));
    assert!(!f.v().error_string().is_empty());
    assert!(!f.v().rename("a.md", "F", u));
    assert!(!f.v().rename("zz.md", "y.md", u));
    assert!(!f.v().rename("F", "F/G", u));
    assert!(!f.v().rename("", "y.md", u));
    assert!(f.v().rename("a.md", "./a.md", u)); // same path
    f.write("c.md", "cudzy"); // unknown to the vault
    assert!(!f.v().rename("a.md", "c.md", u));
    assert!(!f.v().rename("a.md", "b.md/x.md", u)); // a file is in the way
    assert_eq!(f.disk_files(), strings(&["F/x.md", "a.md", "b.md", "c.md"]));
    assert_eq!(f.text("a.md"), "a");
    assert!(f.changes().is_empty());
}

#[test]
fn rename_onto_another_spelling_is_refused() {
    let mut f = Fixture::new();
    f.write("Dom.md", "dom");
    f.write("Inne.md", "inne");
    f.write("Projekty/a.md", "a");
    f.write("Stare/b.md", "b");
    assert!(f.open());
    let u = ChangeSource::User;
    assert!(!f.v().rename("Inne.md", "dom.md", u));
    assert!(
        f.v().error_string().contains("Dom.md"),
        "{}",
        f.v().error_string()
    );
    assert!(!f.v().rename("Stare", "projekty", u));
    assert!(f.v().rename("Inne.md", "inne.md", u)); // its own spelling
    assert_eq!(
        f.disk_files(),
        strings(&["Dom.md", "Projekty/a.md", "Stare/b.md", "inne.md"])
    );
}

#[test]
fn case_only_renames() {
    let mut f = Fixture::new();
    f.write("notatka.md", "n");
    f.write("zakupy/lista.md", "x");
    assert!(f.open());
    assert!(f.v().rename("notatka.md", "Notatka.md", ChangeSource::User));
    assert!(f.v().rename("zakupy", "Zakupy", ChangeSource::User));
    assert_eq!(
        f.changes(),
        strings(&[
            "rename:notatka.md->Notatka.md@user",
            "rename:zakupy/lista.md->Zakupy/lista.md@user"
        ])
    );
    assert_eq!(f.disk_files(), strings(&["Notatka.md", "Zakupy/lista.md"]));
    assert_eq!(f.folders(), strings(&["Zakupy"]));
}

#[test]
fn case_only_renames_on_a_case_insensitive_file_system() {
    // (The C++ runs caseOnlyRenames on whatever the temporary folder's storage is.)
    let mut f = Fixture::new();
    f.fs.set_case_insensitive(true);
    f.write("notatka.md", "n");
    f.write("zakupy/lista.md", "x");
    assert!(f.open());
    assert!(f.v().rename("notatka.md", "Notatka.md", ChangeSource::User));
    assert!(f.v().rename("zakupy", "Zakupy", ChangeSource::User));
    assert_eq!(f.disk_files(), strings(&["Notatka.md", "Zakupy/lista.md"]));
    assert_eq!(f.folders(), strings(&["Zakupy"]));
    assert!(f.v().rescan().is_empty());
}

#[test]
fn case_only_rename_onto_a_distinct_file_is_refused() {
    let mut f = Fixture::new();
    f.write("Notatka.md", "duża");
    f.write("notatka.md", "mała");
    f.write("Żaba.md", "moja żaba");
    assert!(f.open());
    let u = ChangeSource::User;
    assert!(!f.v().rename("Notatka.md", "notatka.md", u));
    f.write("żaba.md", "cudza żaba, dłuższa"); // unknown to the vault
    assert!(!f.v().rename("Żaba.md", "żaba.md", u));
    assert_eq!(f.read("Notatka.md"), "duża".as_bytes());
    assert_eq!(f.read("notatka.md"), "mała".as_bytes());
    assert_eq!(f.read("Żaba.md"), "moja żaba".as_bytes());
    assert_eq!(f.read("żaba.md"), "cudza żaba, dłuższa".as_bytes());
    assert_eq!(f.files(), strings(&["Notatka.md", "notatka.md", "Żaba.md"]));
}

#[test]
fn moving_into_an_ignored_folder_reports_a_delete() {
    let mut f = Fixture::new();
    f.write("a.md", "a");
    assert!(f.open());
    assert!(
        f.v()
            .rename("a.md", ".archive/../.obsidian/a.md", ChangeSource::User)
    );
    assert_eq!(f.changes(), strings(&["delete:a.md@user"]));
    assert_eq!(f.disk_files(), strings(&[".obsidian/a.md"]));
}

#[test]
fn moving_in_from_an_ignored_folder_reports_creates() {
    let mut f = Fixture::new();
    f.write(".stversions/Old/a.md", "a");
    f.write(".stversions/Old/b/c.md", "c");
    assert!(f.open());
    assert!(
        f.v()
            .rename(".stversions/Old", "Odzyskane", ChangeSource::User)
    );
    assert_eq!(
        sorted(f.changes()),
        strings(&["create:Odzyskane/a.md@user", "create:Odzyskane/b/c.md@user"])
    );
    assert_eq!(f.folders(), strings(&["Odzyskane", "Odzyskane/b"]));
    assert!(f.v().rescan().is_empty());
}

// ---- symlinks --------------------------------------------------------------------------------

#[test]
fn symlinked_folders() {
    let mut f = Fixture::new();
    f.follow_outside_links = true; // the device allows it (vault_edge: by default it does not)
    let outside = format!("{TMP}/Zdjęcia");
    assert!(f.fs.write_file(
        &format!("{outside}/lato.png"),
        b"\x01",
        Some(next_fake_mtime())
    ));
    assert!(f.fs.write_file(
        &format!("{outside}/Góry/szczyt.png"),
        b"\x02",
        Some(next_fake_mtime())
    ));
    assert!(f.fs.symlink(&outside, &format!("{outside}/Góry/pętla"))); // a loop outside the vault
    assert!(f.fs.symlink(TMP, &format!("{outside}/w górę"))); // contains the vault: a loop too
    f.write("Projekty/a.md", "a");
    assert!(f.fs.symlink(&outside, &f.abs("assets"))); // followed
    assert!(f.fs.symlink(&f.abs("Projekty"), &f.abs("kopia"))); // into the vault: not
    assert!(f.open());
    assert_eq!(
        f.files(),
        strings(&["Projekty/a.md", "assets/Góry/szczyt.png", "assets/lato.png"])
    );
    assert_eq!(f.folders(), strings(&["Projekty", "assets", "assets/Góry"]));
    assert!(
        f.v()
            .write_binary("assets/nowe.png", b"\x03", ChangeSource::User)
    );
    assert!(f.fs.metadata(&format!("{outside}/nowe.png")).is_some());
    assert!(!f.v().write_text("kopia/b.md", "b", ChangeSource::User));
    assert!(f.v().rescan().is_empty());
    assert!(f.v().remove_permanently("assets", ChangeSource::User)); // removes the link, not the photos
    assert!(f.fs.metadata(&format!("{outside}/lato.png")).is_some());
    assert!(f.fs.metadata(&f.abs("assets")).is_none());
    assert_eq!(
        sorted(f.changes()),
        strings(&[
            "create:assets/nowe.png@user",
            "delete:assets/Góry/szczyt.png@user",
            "delete:assets/lato.png@user",
            "delete:assets/nowe.png@user"
        ])
    );
    assert!(f.v().rescan().is_empty());
}

#[test]
fn rename_a_stale_entry_fails() {
    let mut f = Fixture::new();
    f.write("a.md", "a");
    assert!(f.open());
    assert!(f.remove_behind("a.md"));
    assert!(!f.v().rename("a.md", "b.md", ChangeSource::User));
    assert!(f.fire_batch());
    assert_eq!(f.changes(), strings(&["delete:a.md@external"])); // reported soon after
}
