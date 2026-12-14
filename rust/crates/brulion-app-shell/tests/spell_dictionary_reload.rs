//! The personal dictionary (`.brulion/dictionary.txt`) is the notebook's file: a restored backup,
//! a sync or another program may replace it while the app runs. The spelling service then reads
//! it again, and adding or removing a word never writes back a list it read before.

use std::io::Write;
use std::sync::Arc;

use brulion_app_shell::{
    AppShell, BackupsListResult, BackupsRestoreResult, PlatformKind, ShellConfig,
    SpellConfigResult, UiLanguage,
};
use brulion_host::testing::FixedClock;
use brulion_vault::{MemFs, VaultFs};
use jiff::civil::date;
use jiff::tz::TimeZone;
use serde_json::{Value, json};

const DICTIONARY: &str = "/vault/.brulion/dictionary.txt";

fn write_mem(fs: &MemFs, path: &str, bytes: &[u8]) {
    if let Some(parent) = path.rfind('/').filter(|&i| i > 0).map(|i| &path[..i]) {
        fs.create_dir_all(parent);
    }
    let mut w = fs.create_truncate(path).expect("create_truncate");
    w.write_all(bytes).expect("write_all");
    w.sync().expect("sync");
}

/// The dictionary file's words, one a line (empty when there is no file).
fn words_on_disk(fs: &MemFs) -> Vec<String> {
    if fs.metadata(DICTIONARY).is_none() {
        return Vec::new();
    }
    match fs.read(DICTIONARY, 1024 * 1024).expect("read") {
        Some(bytes) => String::from_utf8(bytes)
            .expect("utf8")
            .lines()
            .filter(|l| !l.is_empty())
            .map(str::to_owned)
            .collect(),
        None => Vec::new(),
    }
}

fn open_shell(fs: &MemFs) -> AppShell {
    fs.create_dir_all("/vault");
    write_mem(
        fs,
        "/vault/Żółw.md",
        "# Żółw\n\n- zażółć gęślą jaźń\n".as_bytes(),
    );
    let clock = Arc::new(FixedClock::new(
        date(2026, 12, 14).at(10, 0, 0, 0),
        1_797_242_400_000,
    ));
    let mut shell = AppShell::new(
        Arc::new(fs.clone()),
        clock,
        ShellConfig {
            platform: PlatformKind::Linux,
            language: UiLanguage::Pl,
            time_zone: TimeZone::UTC,
            vault_path: Some("/vault".to_string()),
            ..ShellConfig::default()
        },
    );
    shell
        .handle_rpc("vault.open", json!({ "path": "/vault" }))
        .expect("vault.open");
    shell
}

fn config(shell: &mut AppShell, method: &str, params: Value) -> Vec<String> {
    let res: SpellConfigResult =
        serde_json::from_value(shell.handle_rpc(method, params).expect(method)).unwrap();
    res.dictionary_words
}

fn known_words(shell: &mut AppShell) -> Vec<String> {
    config(shell, "spell.getConfig", json!({}))
}

fn add_word(shell: &mut AppShell, word: &str) -> Vec<String> {
    config(shell, "spell.addWord", json!({ "word": word }))
}

fn set_words(shell: &mut AppShell, words: &[&str]) -> Vec<String> {
    config(
        shell,
        "spell.setConfig",
        json!({ "dictionaryWords": words }),
    )
}

fn sorted(words: &[&str]) -> Vec<String> {
    let mut out: Vec<String> = words.iter().map(|w| (*w).to_owned()).collect();
    out.sort();
    out
}

/// Words added, a backup, a word taken out: the restored backup brings the word back to the
/// running app, and the next word added keeps it.
#[test]
fn restored_backup_dictionary_is_the_one_the_app_uses_and_keeps() {
    let fs = MemFs::new();
    let mut shell = open_shell(&fs);
    for word in ["gęślą", "zażółć", "Źdźbło"] {
        add_word(&mut shell, word);
    }
    let all = sorted(&["gęślą", "zażółć", "Źdźbło"]);
    assert_eq!(words_on_disk(&fs), all);

    let _: Value = shell
        .handle_rpc("backups.create", json!({}))
        .expect("backups.create");
    let listed: BackupsListResult =
        serde_json::from_value(shell.handle_rpc("backups.list", json!({})).unwrap()).unwrap();
    let backup = listed.backups[0].name.clone();

    set_words(&mut shell, &["gęślą", "Źdźbło"]);
    assert_eq!(words_on_disk(&fs), sorted(&["gęślą", "Źdźbło"]));

    let restored: BackupsRestoreResult = serde_json::from_value(
        shell
            .handle_rpc("backups.restore", json!({ "backupName": backup }))
            .expect("backups.restore"),
    )
    .unwrap();
    assert!(restored.ok, "{}", restored.message);
    assert_eq!(words_on_disk(&fs), all);
    assert_eq!(
        known_words(&mut shell),
        all,
        "spell.getConfig after the restore"
    );

    let after_add = add_word(&mut shell, "ąćęłńóśźż");
    let expected = sorted(&["gęślą", "zażółć", "Źdźbło", "ąćęłńóśźż"]);
    assert_eq!(after_add, expected);
    assert_eq!(
        words_on_disk(&fs),
        expected,
        "the restored word is still in the file"
    );
}

/// The same for a backup restored from a ZIP file chosen outside the backups folder.
#[test]
fn backup_restored_from_a_file_reloads_the_dictionary() {
    let fs = MemFs::new();
    let mut shell = open_shell(&fs);
    add_word(&mut shell, "gęślą");
    add_word(&mut shell, "jaźń");
    let _: Value = shell
        .handle_rpc("backups.create", json!({}))
        .expect("backups.create");
    let listed: BackupsListResult =
        serde_json::from_value(shell.handle_rpc("backups.list", json!({})).unwrap()).unwrap();
    let bytes = fs
        .read(
            &format!("/vault/.brulion-backups/{}", listed.backups[0].name),
            16 * 1024 * 1024,
        )
        .unwrap()
        .unwrap();
    write_mem(&fs, "/elsewhere/kopia.zip", &bytes);

    set_words(&mut shell, &[]);
    assert!(words_on_disk(&fs).is_empty());

    let restored: BackupsRestoreResult = serde_json::from_value(
        shell
            .handle_rpc(
                "backups.restoreFromFile",
                json!({ "filePath": "/elsewhere/kopia.zip", "createSafetyBackup": false }),
            )
            .expect("backups.restoreFromFile"),
    )
    .unwrap();
    assert!(restored.ok, "{}", restored.message);
    assert_eq!(known_words(&mut shell), sorted(&["gęślą", "jaźń"]));
    add_word(&mut shell, "źdźbło");
    assert_eq!(words_on_disk(&fs), sorted(&["gęślą", "jaźń", "źdźbło"]));
}

/// A dry run of a restore changes nothing, the dictionary in memory included.
#[test]
fn restore_dry_run_keeps_the_dictionary() {
    let fs = MemFs::new();
    let mut shell = open_shell(&fs);
    add_word(&mut shell, "gęślą");
    let _: Value = shell
        .handle_rpc("backups.create", json!({}))
        .expect("backups.create");
    let listed: BackupsListResult =
        serde_json::from_value(shell.handle_rpc("backups.list", json!({})).unwrap()).unwrap();
    add_word(&mut shell, "zażółć");
    let _: Value = shell
        .handle_rpc(
            "backups.restore",
            json!({ "backupName": listed.backups[0].name, "dryRun": true }),
        )
        .expect("backups.restore");
    assert_eq!(known_words(&mut shell), sorted(&["gęślą", "zażółć"]));
    assert_eq!(words_on_disk(&fs), sorted(&["gęślą", "zażółć"]));
}

/// A sync (or any other program) writes the file and the host refreshes the notebook
/// (`vault.open` of the open notebook, as the desktop app does after a sync pull or a watcher
/// batch): the new words are the app's.
#[test]
fn notebook_refresh_after_a_sync_reads_the_synced_words() {
    let fs = MemFs::new();
    let mut shell = open_shell(&fs);
    add_word(&mut shell, "gęślą");

    write_mem(&fs, DICTIONARY, "gęślą\nżółć\nŹdźbło\n".as_bytes());
    shell
        .handle_rpc("vault.open", json!({ "path": "/vault" }))
        .expect("vault.open");
    assert_eq!(
        known_words(&mut shell),
        sorted(&["gęślą", "żółć", "Źdźbło"])
    );
}

/// The file changed and the app has not been told yet (no watcher, an event lost): the next word
/// added keeps the other program's words and does not bring back the ones it took out.
#[test]
fn add_word_keeps_words_another_program_wrote() {
    let fs = MemFs::new();
    let mut shell = open_shell(&fs);
    add_word(&mut shell, "gęślą");
    add_word(&mut shell, "stare");

    write_mem(&fs, DICTIONARY, "gęślą\nzażółć\nŹdźbło\n".as_bytes());
    let after = add_word(&mut shell, "ąćęłńóśźż");
    let expected = sorted(&["gęślą", "zażółć", "Źdźbło", "ąćęłńóśźż"]);
    assert_eq!(after, expected);
    assert_eq!(words_on_disk(&fs), expected);
}

/// The settings page removes a word by sending the list without it: words another program added
/// meanwhile are kept, the word removed stays removed.
#[test]
fn set_config_keeps_words_another_program_wrote() {
    let fs = MemFs::new();
    let mut shell = open_shell(&fs);
    add_word(&mut shell, "gęślą");
    add_word(&mut shell, "zażółć");
    let seen = known_words(&mut shell);

    write_mem(&fs, DICTIONARY, "gęślą\nzażółć\njaźń\n".as_bytes());
    let next: Vec<&str> = seen
        .iter()
        .map(String::as_str)
        .filter(|w| *w != "zażółć")
        .chain(["ąćęłńóśźż"])
        .collect();
    let after = set_words(&mut shell, &next);
    let expected = sorted(&["gęślą", "jaźń", "ąćęłńóśźż"]);
    assert_eq!(after, expected);
    assert_eq!(words_on_disk(&fs), expected);
}

/// The file deleted by another program: a refresh forgets its words, and a word added afterwards
/// (refresh or not) does not write the forgotten words back.
#[test]
fn deleted_dictionary_file_clears_the_words() {
    let fs = MemFs::new();
    let mut shell = open_shell(&fs);
    add_word(&mut shell, "gęślą");
    add_word(&mut shell, "zażółć");

    assert!(fs.remove_file(DICTIONARY));
    add_word(&mut shell, "jaźń");
    assert_eq!(words_on_disk(&fs), vec!["jaźń".to_owned()]);

    assert!(fs.remove_file(DICTIONARY));
    shell
        .handle_rpc("vault.open", json!({ "path": "/vault" }))
        .expect("vault.open");
    assert!(known_words(&mut shell).is_empty());
    assert!(words_on_disk(&fs).is_empty());
}
