//! `encryption.encryptNote` leaves no plaintext copy of the note behind: the version history's
//! snapshots of the old `.md` path are purged with it (docs/SYNC-ENCRYPTION.md, "Encrypting a
//! note: history and comments"), over `MemFs` with the device state in the app's data folder.

use std::sync::Arc;

use brulion_app_shell::{
    AppShell, CommentListResult, DeviceStateConfig, EncryptionLockNoteResult,
    EncryptionNoteTransformResult, EncryptionUnlockNoteResult, HistoryListResult,
    HistoryReadResult, PlatformKind, ShellConfig, UiLanguage,
};
use brulion_host::testing::FixedClock;
use brulion_vault::MemFs;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

const VAULT: &str = "/notatki/Sejf";
const APP_DATA: &str = "/home/ala/.local/share/Brulion/Brulion";
const PASSWORD: &str = "hasło-żółć-123";

const FIRST: &str = "PIN 1234 zażółć gęślą jaźń\n";
const SECOND: &str = "PIN 5678 ąćęłńóśźż\n";
/// What no file of the device may hold once the note is encrypted.
const SECRETS: [&str; 3] = ["PIN 1234", "PIN 5678", "zażółć"];

fn open_app(fs: &MemFs) -> AppShell {
    open_app_with(fs, Some(DeviceStateConfig::in_app_data(APP_DATA)))
}

fn open_app_with(fs: &MemFs, device_state: Option<DeviceStateConfig>) -> AppShell {
    let clock = Arc::new(FixedClock::new(
        jiff::civil::date(2026, 12, 16).at(9, 0, 0, 0),
        1_797_321_600_000,
    ));
    let shell = AppShell::new(
        Arc::new(fs.clone()),
        clock,
        ShellConfig {
            platform: PlatformKind::Linux,
            language: UiLanguage::Pl,
            vault_path: Some(VAULT.to_owned()),
            device_state,
            ..ShellConfig::default()
        },
    );
    assert_eq!(
        shell.active_vault_path(),
        Some(VAULT),
        "the notebook opened"
    );
    shell
}

fn notebook() -> MemFs {
    let fs = MemFs::new();
    fs.mkdir_p(VAULT);
    fs
}

fn rpc<T: DeserializeOwned>(shell: &mut AppShell, method: &str, params: Value) -> T {
    let value = shell
        .handle_rpc(method, params)
        .unwrap_or_else(|e| panic!("{method} failed: {e:?}"));
    serde_json::from_value(value).unwrap_or_else(|e| panic!("{method}: {e}"))
}

/// A note on disk before the app opens (`page.write` only rewrites existing pages).
fn seed(fs: &MemFs, page: &str) {
    let path = format!("{VAULT}/{page}");
    fs.mkdir_p(&path[..path.rfind('/').unwrap()]);
    fs.write_file(&path, "- szkic\n".as_bytes(), None);
}

fn write_page(shell: &mut AppShell, page: &str, content: &str) {
    shell
        .handle_rpc("page.write", json!({ "pageId": page, "content": content }))
        .unwrap_or_else(|e| panic!("page.write {page}: {e:?}"));
}

fn encrypt(shell: &mut AppShell, page: &str) -> EncryptionNoteTransformResult {
    rpc(
        shell,
        "encryption.encryptNote",
        json!({ "pageId": page, "password": PASSWORD, "hint": "kot" }),
    )
}

/// `history.list` of a page that has none: `not_found`, or no entries.
fn assert_no_history(shell: &mut AppShell, page: &str) {
    match shell.handle_rpc("history.list", json!({ "pageId": page })) {
        Err(error) => assert_eq!(error.code, "not_found", "{error:?}"),
        Ok(value) => {
            let listed: HistoryListResult = serde_json::from_value(value).unwrap();
            assert!(listed.entries.is_empty(), "{page}: {:?}", listed.entries);
        }
    }
}

fn history_ids(shell: &mut AppShell, page: &str) -> Vec<String> {
    let listed: HistoryListResult = rpc(shell, "history.list", json!({ "pageId": page }));
    listed.entries.into_iter().map(|e| e.id).collect()
}

fn history_dir(shell: &AppShell) -> String {
    format!(
        "{}/history",
        shell.device_state_dir().expect("a device state folder")
    )
}

/// Every file below `root` (absolute paths) with its text.
fn texts_below(fs: &MemFs, root: &str) -> Vec<(String, String)> {
    let root = root.trim_end_matches('/');
    fs.files_below(if root.is_empty() { "/" } else { root })
        .into_iter()
        .map(|rel| {
            let path = format!("{root}/{rel}");
            let bytes = fs.file(&path).unwrap_or_default();
            (path, String::from_utf8_lossy(&bytes).into_owned())
        })
        .collect()
}

/// Every file of the whole `MemFs` (vault, device state, caches) holding `needle`.
fn files_containing(fs: &MemFs, needle: &str) -> Vec<String> {
    texts_below(fs, "/")
        .into_iter()
        .filter(|(_, text)| text.contains(needle))
        .map(|(path, _)| path)
        .collect()
}

fn assert_no_plaintext(fs: &MemFs, secrets: &[&str]) {
    for secret in secrets {
        let found = files_containing(fs, secret);
        assert!(found.is_empty(), "{secret:?} still stored in {found:?}");
    }
}

#[test]
fn encrypting_a_note_purges_its_plaintext_history() {
    let fs = notebook();
    seed(&fs, "Sekret.md");
    let mut shell = open_app(&fs);
    write_page(&mut shell, "Sekret.md", FIRST);
    write_page(&mut shell, "Sekret.md", SECOND);

    let before = history_ids(&mut shell, "Sekret.md");
    assert!(!before.is_empty(), "the first version was snapshotted");
    let history = history_dir(&shell);
    assert!(
        texts_below(&fs, &history)
            .iter()
            .any(|(_, text)| text.contains("PIN 1234")),
        "the precondition: the history holds the plaintext"
    );

    let encrypted = encrypt(&mut shell, "Sekret.md");
    assert!(encrypted.ok);
    assert_eq!(encrypted.page_id, "Sekret.mdenc");

    // The old path has no history left: `history.list` finds no page.
    assert_no_history(&mut shell, "Sekret.md");
    for id in &before {
        let read = shell.handle_rpc(
            "history.read",
            json!({ "pageId": "Sekret.md", "snapshotId": id }),
        );
        assert!(read.is_err(), "snapshot {id} still readable: {read:?}");
    }
    assert!(
        history_ids(&mut shell, "Sekret.mdenc")
            .iter()
            .all(|id| !before.contains(id)),
        "no plaintext snapshot moved to the encrypted note"
    );

    for (file, text) in texts_below(&fs, &history) {
        for secret in SECRETS {
            assert!(!text.contains(secret), "{secret:?} still in {file}");
        }
    }
    assert_no_plaintext(&fs, &SECRETS);
}

#[test]
fn nested_polish_path_purges_every_snapshot_and_keeps_other_notes_history() {
    const NOTE: &str = "Notatki/Poufne/Żółw — łąka.md";
    const OTHER: &str = "Notatki/Poufne/Jawna łąka.md";
    let fs = notebook();
    seed(&fs, NOTE);
    seed(&fs, OTHER);
    let mut shell = open_app(&fs);
    write_page(&mut shell, NOTE, FIRST);
    write_page(&mut shell, NOTE, SECOND);
    write_page(&mut shell, NOTE, "PIN 9012 źdźbło\n");
    write_page(&mut shell, NOTE, "PIN 3456 gżegżółka\n");
    write_page(&mut shell, OTHER, "- jawne: kaczeńce\n");
    write_page(&mut shell, OTHER, "- jawne: kaczeńce i żaby\n");

    assert_eq!(
        history_ids(&mut shell, NOTE).len(),
        4,
        "four earlier versions"
    );
    let other_before = history_ids(&mut shell, OTHER);
    assert_eq!(other_before.len(), 2);

    let encrypted = encrypt(&mut shell, NOTE);
    assert!(encrypted.ok);
    assert_eq!(encrypted.page_id, "Notatki/Poufne/Żółw — łąka.mdenc");

    assert_no_history(&mut shell, NOTE);
    assert_no_plaintext(
        &fs,
        &["PIN 1234", "PIN 5678", "PIN 9012", "PIN 3456", "gżegżółka"],
    );

    // The other note's history is untouched, every snapshot still readable.
    assert_eq!(history_ids(&mut shell, OTHER), other_before);
    let first: HistoryReadResult = rpc(
        &mut shell,
        "history.read",
        json!({ "pageId": OTHER, "snapshotId": other_before.last().unwrap() }),
    );
    assert!(first.content.contains("szkic") || first.content.contains("kaczeńce"));
    for id in &other_before {
        let read: HistoryReadResult = rpc(
            &mut shell,
            "history.read",
            json!({ "pageId": OTHER, "snapshotId": id }),
        );
        assert!(!read.content.is_empty());
    }
}

#[test]
fn encrypted_note_unlocks_with_its_password_only() {
    let fs = notebook();
    seed(&fs, "Sekret.md");
    let mut shell = open_app(&fs);
    write_page(&mut shell, "Sekret.md", FIRST);
    write_page(&mut shell, "Sekret.md", SECOND);
    assert!(encrypt(&mut shell, "Sekret.md").ok);

    let locked: EncryptionLockNoteResult = rpc(
        &mut shell,
        "encryption.lockNote",
        json!({ "pageId": "Sekret.mdenc" }),
    );
    assert!(locked.ok);

    let wrong: EncryptionUnlockNoteResult = rpc(
        &mut shell,
        "encryption.unlockNote",
        json!({ "pageId": "Sekret.mdenc", "password": "złe hasło" }),
    );
    assert!(!wrong.ok);
    assert!(wrong.page.is_none());
    let missing = shell.handle_rpc(
        "encryption.unlockNote",
        json!({ "pageId": "Sekret.mdenc", "password": "" }),
    );
    match missing {
        Err(_) => {}
        Ok(value) => {
            let result: EncryptionUnlockNoteResult = serde_json::from_value(value).unwrap();
            assert!(!result.ok && result.page.is_none());
        }
    }

    let right: EncryptionUnlockNoteResult = rpc(
        &mut shell,
        "encryption.unlockNote",
        json!({ "pageId": "Sekret.mdenc", "password": PASSWORD }),
    );
    assert!(right.ok);
    assert_eq!(right.page.expect("the unlocked page").content, SECOND);
    assert_no_plaintext(&fs, &SECRETS);
}

#[test]
fn a_failed_encryption_keeps_the_history() {
    let fs = notebook();
    seed(&fs, "Sekret.md");
    let mut shell = open_app(&fs);
    write_page(&mut shell, "Sekret.md", FIRST);
    write_page(&mut shell, "Sekret.md", SECOND);
    let before = history_ids(&mut shell, "Sekret.md");
    assert_eq!(before.len(), 2);

    // No password.
    let empty = shell
        .handle_rpc(
            "encryption.encryptNote",
            json!({ "pageId": "Sekret.md", "password": "" }),
        )
        .expect_err("an empty password is refused");
    assert_eq!(empty.code, "invalid_params");
    // A page that does not exist.
    let missing = shell
        .handle_rpc(
            "encryption.encryptNote",
            json!({ "pageId": "Nie ma — żadnej.md", "password": PASSWORD }),
        )
        .expect_err("a missing page is refused");
    assert_eq!(missing.code, "not_found");
    // The app locked.
    shell
        .handle_rpc("lock.configure", json!({ "newPassphrase": "4829" }))
        .expect("App Lock set up");
    shell.handle_rpc("lock.lock", json!({})).expect("locked");
    let locked = shell
        .handle_rpc(
            "encryption.encryptNote",
            json!({ "pageId": "Sekret.md", "password": PASSWORD }),
        )
        .expect_err("a locked app encrypts nothing");
    assert_eq!(locked.code, "locked");
    shell
        .handle_rpc("lock.unlock", json!({ "passphrase": "4829" }))
        .expect("unlocked");

    assert_eq!(history_ids(&mut shell, "Sekret.md"), before);
    let oldest: HistoryReadResult = rpc(
        &mut shell,
        "history.read",
        json!({ "pageId": "Sekret.md", "snapshotId": before[0] }),
    );
    assert!(oldest.content.contains("PIN 1234") || oldest.content.contains("szkic"));
    assert!(fs.file(&format!("{VAULT}/Sekret.md")).is_some());
    assert!(fs.file(&format!("{VAULT}/Sekret.mdenc")).is_none());

    // An already encrypted note is refused and its (ciphertext) history is left alone.
    assert!(encrypt(&mut shell, "Sekret.md").ok);
    let again = shell
        .handle_rpc(
            "encryption.encryptNote",
            json!({ "pageId": "Sekret.mdenc", "password": PASSWORD }),
        )
        .expect_err("already encrypted");
    assert_eq!(again.code, "invalid_params");
    assert!(fs.file(&format!("{VAULT}/Sekret.mdenc")).is_some());
}

#[test]
fn comments_follow_the_encrypted_note_without_their_quotes() {
    let fs = notebook();
    seed(&fs, "Sekret.md");
    let mut shell = open_app(&fs);
    write_page(&mut shell, "Sekret.md", FIRST);
    let added: CommentListResult = rpc(
        &mut shell,
        "comments.add",
        json!({
            "pageId": "Sekret.md",
            "body": "Zmienić kod przed piątkiem — źle",
            "quote": "PIN 1234 zażółć",
        }),
    );
    let root = &added.threads[0].root;
    assert_eq!(root.quote.as_deref(), Some("PIN 1234 zażółć"));
    let comment_id = root.id.clone();
    let _: CommentListResult = rpc(
        &mut shell,
        "comments.add",
        json!({
            "pageId": "Sekret.md",
            "body": "Odpowiedź: zrobione",
            "parentId": comment_id,
        }),
    );
    // A comment on another note keeps its quote.
    seed(&fs, "Inna.md");
    let other: CommentListResult = rpc(
        &mut shell,
        "comments.add",
        json!({ "pageId": "Inna.md", "body": "Ładnie", "quote": "kaczeńce ąę" }),
    );
    assert_eq!(other.threads.len(), 1);
    write_page(&mut shell, "Sekret.md", SECOND);

    assert!(encrypt(&mut shell, "Sekret.md").ok);

    let old: CommentListResult = rpc(
        &mut shell,
        "comments.list",
        json!({ "pageId": "Sekret.md" }),
    );
    assert!(old.threads.is_empty(), "no comment left on the old path");
    let moved: CommentListResult = rpc(
        &mut shell,
        "comments.list",
        json!({ "pageId": "Sekret.mdenc" }),
    );
    assert_eq!(moved.threads.len(), 1);
    let thread = &moved.threads[0];
    assert_eq!(thread.root.id, comment_id);
    assert_eq!(thread.root.body, "Zmienić kod przed piątkiem — źle");
    assert_eq!(thread.root.page_id, "Sekret.mdenc");
    assert_eq!(thread.root.quote, None, "the quote copied the note's text");
    assert_eq!(thread.replies.len(), 1);
    assert_eq!(thread.replies[0].body, "Odpowiedź: zrobione");

    let kept: CommentListResult = rpc(&mut shell, "comments.list", json!({ "pageId": "Inna.md" }));
    assert_eq!(kept.threads[0].root.quote.as_deref(), Some("kaczeńce ąę"));

    assert_no_plaintext(&fs, &SECRETS);
}

#[test]
fn a_note_without_history_encrypts_cleanly() {
    // One version only: nothing in the history yet.
    let fs = notebook();
    fs.write_file(&format!("{VAULT}/Sekret.md"), FIRST.as_bytes(), None);
    let mut shell = open_app(&fs);
    assert_no_history(&mut shell, "Sekret.md");
    let encrypted = encrypt(&mut shell, "Sekret.md");
    assert!(encrypted.ok);
    assert_no_history(&mut shell, "Sekret.md");
    assert_no_plaintext(&fs, &SECRETS);

    // No device state at all: no history to purge.
    let fs = notebook();
    fs.write_file(&format!("{VAULT}/Sekret.md"), FIRST.as_bytes(), None);
    let mut shell = open_app_with(&fs, None);
    let encrypted = encrypt(&mut shell, "Sekret.md");
    assert!(encrypted.ok);
    assert_eq!(encrypted.page_id, "Sekret.mdenc");
    assert_no_plaintext(&fs, &SECRETS);
}

/// "Zażółć gęślą jaźń" in Windows-1250: not UTF-8.
const CP1250: &[u8] = b"Za\xbf\xf3\xb3\xe6 g\xea\x9cl\xb9 ja\x9f\xf1\n";

/// `encryption.encryptNote` of `page` refused as not UTF-8, its bytes and history untouched.
fn assert_refused_as_not_utf8(shell: &mut AppShell, fs: &MemFs, page: &str, bytes: &[u8]) {
    let history_before = history_ids(shell, page);
    let error = shell
        .handle_rpc(
            "encryption.encryptNote",
            json!({ "pageId": page, "password": PASSWORD }),
        )
        .expect_err("a page that is not UTF-8 is refused");
    assert_eq!(error.code, "invalid_params", "{error:?}");
    assert!(error.message.contains("UTF-8"), "{error:?}");
    let stem = page.strip_suffix(".md").unwrap();
    assert!(fs.file(&format!("{VAULT}/{stem}.mdenc")).is_none());
    assert_eq!(
        fs.file(&format!("{VAULT}/{page}")).as_deref(),
        Some(bytes),
        "the page keeps every byte"
    );
    assert_eq!(history_ids(shell, page), history_before);
}

#[test]
fn a_page_that_is_not_utf8_is_refused_and_kept_with_its_history() {
    let fs = notebook();
    seed(&fs, "Hasło.md");
    let mut shell = open_app(&fs);
    write_page(&mut shell, "Hasło.md", FIRST);
    write_page(&mut shell, "Hasło.md", SECOND);
    let before = history_ids(&mut shell, "Hasło.md");
    assert_eq!(before.len(), 2);
    // Another program saves the page in Windows-1250.
    fs.write_file(&format!("{VAULT}/Hasło.md"), CP1250, None);

    assert_refused_as_not_utf8(&mut shell, &fs, "Hasło.md", CP1250);
    assert_eq!(history_ids(&mut shell, "Hasło.md"), before);
    for id in &before {
        let read: HistoryReadResult = rpc(
            &mut shell,
            "history.read",
            json!({ "pageId": "Hasło.md", "snapshotId": id }),
        );
        assert!(!read.content.is_empty());
    }

    // A character cut in half ("ż" is C5 BC) is refused too.
    let truncated: &[u8] = b"Za\xc5";
    fs.write_file(&format!("{VAULT}/Hasło.md"), truncated, None);
    assert_refused_as_not_utf8(&mut shell, &fs, "Hasło.md", truncated);
}

#[test]
fn a_page_with_the_replacement_character_itself_still_encrypts() {
    // U+FFFD written as UTF-8 is the note's own character, not a decoding loss.
    const TEXT: &str = "Zażółć \u{FFFD} jaźń\n";
    let fs = notebook();
    fs.write_file(&format!("{VAULT}/Znak.md"), TEXT.as_bytes(), None);
    let mut shell = open_app(&fs);
    assert_eq!(encrypt(&mut shell, "Znak.md").page_id, "Znak.mdenc");
    assert_eq!(unlocked_content(&mut shell, "Znak.mdenc"), TEXT);
}

/// Locks `page` and unlocks it again with the password: the decrypted content.
fn unlocked_content(shell: &mut AppShell, page: &str) -> String {
    let locked: EncryptionLockNoteResult =
        rpc(shell, "encryption.lockNote", json!({ "pageId": page }));
    assert!(locked.ok);
    let unlocked: EncryptionUnlockNoteResult = rpc(
        shell,
        "encryption.unlockNote",
        json!({ "pageId": page, "password": PASSWORD }),
    );
    assert!(unlocked.ok);
    unlocked.page.expect("the unlocked page").content
}

#[test]
fn utf8_with_crlf_or_a_byte_order_mark_encrypts_as_before() {
    const TEXT: &str = "Zażółć gęślą jaźń\r\n";
    let fs = notebook();
    fs.write_file(&format!("{VAULT}/Crlf.md"), TEXT.as_bytes(), None);
    let bom = format!("\u{FEFF}{TEXT}");
    fs.write_file(&format!("{VAULT}/Bom.md"), bom.as_bytes(), None);
    let mut shell = open_app(&fs);

    assert_eq!(encrypt(&mut shell, "Crlf.md").page_id, "Crlf.mdenc");
    assert!(fs.file(&format!("{VAULT}/Crlf.md")).is_none());
    assert_eq!(unlocked_content(&mut shell, "Crlf.mdenc"), TEXT);

    // The vault reads text without its byte order mark, as it did before.
    assert_eq!(encrypt(&mut shell, "Bom.md").page_id, "Bom.mdenc");
    assert!(fs.file(&format!("{VAULT}/Bom.md")).is_none());
    assert_eq!(unlocked_content(&mut shell, "Bom.mdenc"), TEXT);
    assert_no_plaintext(&fs, &["zażółć", "Zażółć"]);
}
