//! `encryption.encryptInline` with a `start`/`end` range: the range is checked against the note on
//! disk before anything is replaced, so a stale `text` or wrong offsets (MCP, CLI, a stale editor)
//! never destroy unrelated text nor leave the intended plaintext unencrypted. Once a range is
//! encrypted, no snapshot of the page's local version history holds its plaintext any more.

use std::sync::Arc;

use brulion_app_shell::{
    AppShell, DeviceStateConfig, EncryptionDecryptInlineResult, EncryptionEncryptInlineResult,
    HistoryListResult, HistoryReadResult, PlatformKind, RpcError, ShellConfig, UiLanguage,
};
use brulion_host::testing::FixedClock;
use brulion_vault::MemFs;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

const PAGE: &str = "Sekret.md";
const PATH: &str = "/vault/Sekret.md";

fn make_shell(content: &str) -> (AppShell, MemFs) {
    let fs = MemFs::new();
    fs.mkdir_p("/vault");
    fs.write_file(PATH, content.as_bytes(), None);
    let dt = jiff::civil::date(2026, 12, 16).at(12, 0, 0, 0);
    let clock = Arc::new(FixedClock::new(dt, 1_797_422_400_000));
    let shell = AppShell::new(
        Arc::new(fs.clone()),
        clock,
        ShellConfig {
            platform: PlatformKind::Web,
            language: UiLanguage::Pl,
            vault_path: Some("/vault".to_string()),
            ..ShellConfig::default()
        },
    );
    (shell, fs)
}

fn rpc<T: DeserializeOwned>(shell: &mut AppShell, method: &str, params: Value) -> T {
    let val = shell
        .handle_rpc(method, params)
        .unwrap_or_else(|e| panic!("{method} failed: {e:?}"));
    serde_json::from_value(val)
        .unwrap_or_else(|e| panic!("failed to decode response for {method}: {e}"))
}

fn on_disk(fs: &MemFs) -> Vec<u8> {
    fs.file(PATH).expect("the note exists")
}

fn utf16_len(s: &str) -> usize {
    s.encode_utf16().count()
}

fn encrypt_params(text: &str, start: Option<usize>, end: Option<usize>) -> Value {
    let mut params = json!({
        "pageId": PAGE,
        "text": text,
        "password": "hasło-żółw-1",
        "hint": "podpowiedź",
        "hidden": true,
    });
    if let Some(start) = start {
        params["start"] = json!(start);
    }
    if let Some(end) = end {
        params["end"] = json!(end);
    }
    params
}

/// Calls `encryption.encryptInline`, expects an error with `code`, and checks the note's bytes are
/// exactly what they were.
fn expect_refused(
    content: &str,
    text: &str,
    start: Option<usize>,
    end: Option<usize>,
    code: &str,
) -> RpcError {
    let (mut shell, fs) = make_shell(content);
    let before = on_disk(&fs);
    let params = encrypt_params(text, start, end);
    let err = match shell.handle_rpc("encryption.encryptInline", params) {
        Ok(val) => panic!(
            "encryptInline({text:?}, {start:?}..{end:?}) over {content:?} succeeded: {val}\n\
             note is now {:?}",
            String::from_utf8_lossy(&on_disk(&fs))
        ),
        Err(err) => err,
    };
    assert_eq!(err.code, code, "unexpected error: {err:?}");
    assert_eq!(
        on_disk(&fs),
        before,
        "the note must stay byte-identical after a refused encryptInline"
    );
    err
}

#[test]
fn encrypt_inline_refuses_a_range_whose_text_is_not_the_given_text() {
    let content = "Łódź tajne hasło";
    // start=0, end=4 is "Łódź", the caller says "hasło".
    let err = expect_refused(content, "hasło", Some(0), Some(4), "conflict");
    let conflict = err.conflict.expect("a conflict carries the note as it is");
    assert_eq!(conflict.page_id, PAGE);
    assert_eq!(conflict.current_content, content);
}

#[test]
fn encrypt_inline_refuses_a_stale_text_of_the_same_length() {
    // Same length, other letters: only an exact comparison catches it.
    expect_refused(
        "Łódź tajne hasło\n",
        "tajne hasłO",
        Some(utf16_len("Łódź ")),
        Some(utf16_len("Łódź tajne hasło")),
        "conflict",
    );
}

#[test]
fn encrypt_inline_refuses_a_half_given_range() {
    let content = "Łódź tajne hasło";
    expect_refused(content, "Łódź", Some(0), None, "invalid_params");
    expect_refused(content, "Łódź", None, Some(4), "invalid_params");
}

#[test]
fn encrypt_inline_refuses_an_inverted_range() {
    expect_refused(
        "Łódź tajne hasło",
        "Łódź",
        Some(4),
        Some(0),
        "invalid_params",
    );
}

#[test]
fn encrypt_inline_refuses_a_range_past_the_end() {
    let content = "Łódź tajne hasło";
    let len = utf16_len(content);
    expect_refused(
        content,
        "hasło",
        Some(len - 5),
        Some(len + 1),
        "invalid_params",
    );
    expect_refused(content, "x", Some(len + 3), Some(len + 4), "invalid_params");
}

#[test]
fn encrypt_inline_refuses_offsets_inside_a_surrogate_pair() {
    let content = "🔐 zażółć";
    // UTF-16 index 1 is between the two halves of 🔐.
    expect_refused(content, "🔐", Some(0), Some(1), "invalid_params");
    expect_refused(
        content,
        " zażółć",
        Some(1),
        Some(utf16_len(content)),
        "invalid_params",
    );
}

#[test]
fn encrypt_inline_replaces_exactly_a_matching_range_and_decrypts_back() {
    let before = "🔐 Łódź ";
    let secret = "tajne hasło";
    let after = " — ąćęłńóśźż\r\nKoniec\r\n";
    let content = format!("{before}{secret}{after}");
    let (mut shell, fs) = make_shell(&content);

    let start = utf16_len(before);
    let end = start + utf16_len(secret);
    let params = encrypt_params(secret, Some(start), Some(end));
    let enc: EncryptionEncryptInlineResult = rpc(&mut shell, "encryption.encryptInline", params);
    assert!(enc.ok);
    assert!(!enc.fragment.contains(secret));

    let expected = format!("{before}{}{after}", enc.fragment);
    assert_eq!(on_disk(&fs), expected.as_bytes());
    assert_eq!(enc.page.content, expected);

    let dec: EncryptionDecryptInlineResult = rpc(
        &mut shell,
        "encryption.decryptInline",
        json!({ "pageId": PAGE, "spanIndex": 0, "password": "hasło-żółw-1", "permanent": true }),
    );
    assert!(dec.ok, "{:?}", dec.error);
    assert_eq!(on_disk(&fs), content.as_bytes());
}

#[test]
fn encrypt_inline_accepts_a_range_ending_after_an_emoji_at_the_end() {
    // A range ending exactly at the note's end (a surrogate pair right before it) is valid.
    let content = "zażółć 🔐";
    let (mut shell, fs) = make_shell(content);
    let start = utf16_len("zażółć ");
    let params = encrypt_params("🔐", Some(start), Some(utf16_len(content)));
    let enc: EncryptionEncryptInlineResult = rpc(&mut shell, "encryption.encryptInline", params);
    assert_eq!(on_disk(&fs), format!("zażółć {}", enc.fragment).as_bytes());
}

#[test]
fn encrypt_inline_without_a_range_still_appends() {
    let content = "Łódź tajne hasło";
    let (mut shell, fs) = make_shell(content);
    let params = encrypt_params("nowy sekret ąę", None, None);
    let enc: EncryptionEncryptInlineResult = rpc(&mut shell, "encryption.encryptInline", params);
    assert_eq!(
        on_disk(&fs),
        format!("{content}\n{}\n", enc.fragment).as_bytes()
    );
}

// --- the page's local version history ------------------------------------------------------------

const VAULT: &str = "/notatki/Sejf";
const APP_DATA: &str = "/home/ala/.local/share/Brulion/Brulion";
const FINANSE: &str = "Finanse.md";
const OTHER: &str = "Zakupy — łąka.md";
const SECRET: &str = "Zażółć-1234";
/// More than the history's 5 minute throttle (`history.rs`, `is_throttled`).
const PAST_THROTTLE_MS: i64 = 301_000;

/// A notebook with `Finanse.md` and another page on disk, opened with a device state folder (so
/// it keeps a version history) and a clock the test moves.
fn make_history_shell() -> (AppShell, MemFs, Arc<FixedClock>) {
    let fs = MemFs::new();
    fs.mkdir_p(VAULT);
    for page in [FINANSE, OTHER] {
        fs.write_file(&format!("{VAULT}/{page}"), "- szkic\n".as_bytes(), None);
    }
    let clock = Arc::new(FixedClock::new(
        jiff::civil::date(2026, 12, 16).at(9, 0, 0, 0),
        1_797_321_600_000,
    ));
    let shell = AppShell::new(
        Arc::new(fs.clone()),
        clock.clone(),
        ShellConfig {
            platform: PlatformKind::Linux,
            language: UiLanguage::Pl,
            vault_path: Some(VAULT.to_owned()),
            device_state: Some(DeviceStateConfig::in_app_data(APP_DATA)),
            ..ShellConfig::default()
        },
    );
    assert_eq!(shell.active_vault_path(), Some(VAULT));
    (shell, fs, clock)
}

/// `page.write`, then the clock moves past the throttle so the next write is snapshotted.
fn write_later(shell: &mut AppShell, clock: &FixedClock, page: &str, content: &str) {
    shell
        .handle_rpc("page.write", json!({ "pageId": page, "content": content }))
        .unwrap_or_else(|e| panic!("page.write {page}: {e:?}"));
    clock.advance(PAST_THROTTLE_MS);
}

/// Snapshot ids of `page`, newest first (none when `history.list` finds no page).
fn history_ids(shell: &mut AppShell, page: &str) -> Vec<String> {
    match shell.handle_rpc("history.list", json!({ "pageId": page })) {
        Err(error) => {
            assert_eq!(error.code, "not_found", "{error:?}");
            Vec::new()
        }
        Ok(value) => serde_json::from_value::<HistoryListResult>(value)
            .unwrap()
            .entries
            .into_iter()
            .map(|e| e.id)
            .collect(),
    }
}

fn history_read(shell: &mut AppShell, page: &str, id: &str) -> Result<String, RpcError> {
    shell
        .handle_rpc("history.read", json!({ "pageId": page, "snapshotId": id }))
        .map(|value| {
            serde_json::from_value::<HistoryReadResult>(value)
                .unwrap()
                .content
        })
}

/// Every file under the device state's `history/` folder holding `needle`.
fn history_files_containing(shell: &AppShell, fs: &MemFs, needle: &str) -> Vec<String> {
    let root = format!(
        "{}/history",
        shell.device_state_dir().expect("device state")
    );
    fs.files_below(&root)
        .into_iter()
        .map(|rel| format!("{root}/{rel}"))
        .filter(|path| String::from_utf8_lossy(&fs.file(path).unwrap_or_default()).contains(needle))
        .collect()
}

fn page_text(fs: &MemFs, page: &str) -> String {
    String::from_utf8(
        fs.file(&format!("{VAULT}/{page}"))
            .expect("the page exists"),
    )
    .unwrap()
}

#[test]
fn encrypting_a_selection_leaves_no_plaintext_in_the_page_history() {
    let (mut shell, fs, clock) = make_history_shell();
    let before = "# Finanse ąćęłńóśźż\r\nHasło do banku: ";
    let after = "\r\nKoniec — żółw\r\n";
    let content = format!("{before}{SECRET}{after}");
    // The password is typed in two saves, each one later snapshotted, and the other page gets a
    // history of its own.
    write_later(
        &mut shell,
        &clock,
        FINANSE,
        "# Finanse ąćęłńóśźż\r\nHasło do banku: Zażółć-12\r\n",
    );
    write_later(&mut shell, &clock, FINANSE, &content);
    write_later(&mut shell, &clock, OTHER, "- mleko, jajka\n");
    write_later(&mut shell, &clock, OTHER, "- mleko, jajka, źdźbła\n");
    write_later(
        &mut shell,
        &clock,
        FINANSE,
        &format!("{content}Dopisek\r\n"),
    );
    write_later(&mut shell, &clock, FINANSE, &content);

    let finanse_before = history_ids(&mut shell, FINANSE);
    assert!(finanse_before.len() >= 3, "{finanse_before:?}");
    assert!(
        !history_files_containing(&shell, &fs, SECRET).is_empty(),
        "the precondition: the history holds the password"
    );
    let other_before = history_ids(&mut shell, OTHER);
    assert_eq!(other_before.len(), 2, "{other_before:?}");
    let other_texts: Vec<String> = other_before
        .iter()
        .map(|id| history_read(&mut shell, OTHER, id).expect("readable"))
        .collect();

    let start = utf16_len(before);
    let mut params = encrypt_params(SECRET, Some(start), Some(start + utf16_len(SECRET)));
    params["pageId"] = json!(FINANSE);
    let enc: EncryptionEncryptInlineResult = rpc(&mut shell, "encryption.encryptInline", params);
    assert!(enc.ok);

    // The page holds the fragment, its Polish letters and line endings intact.
    let on_disk = page_text(&fs, FINANSE);
    assert_eq!(on_disk, format!("{before}{}{after}", enc.fragment));
    assert!(on_disk.contains("ąćęłńóśźż"));
    assert!(!on_disk.contains(SECRET));

    // No snapshot of the page holds the password (nor its half-typed start) any more: neither
    // through `history.read` nor in any file under `history/`.
    for id in history_ids(&mut shell, FINANSE) {
        let text = history_read(&mut shell, FINANSE, &id).expect("listed snapshots are readable");
        assert!(!text.contains("Zażółć-12"), "snapshot {id}: {text:?}");
    }
    for id in &finanse_before {
        if let Ok(text) = history_read(&mut shell, FINANSE, id) {
            assert!(!text.contains("Zażółć-12"), "snapshot {id}: {text:?}");
        }
    }
    for needle in [SECRET, "Zażółć-12"] {
        let found = history_files_containing(&shell, &fs, needle);
        assert!(found.is_empty(), "{needle:?} still in {found:?}");
    }

    // The other page's history is untouched.
    assert_eq!(history_ids(&mut shell, OTHER), other_before);
    for (id, text) in other_before.iter().zip(&other_texts) {
        assert_eq!(&history_read(&mut shell, OTHER, id).unwrap(), text);
    }

    // The fragment still opens with its password.
    let dec: EncryptionDecryptInlineResult = rpc(
        &mut shell,
        "encryption.decryptInline",
        json!({ "pageId": FINANSE, "spanIndex": 0, "password": "hasło-żółw-1" }),
    );
    assert!(dec.ok, "{:?}", dec.error);
    assert_eq!(dec.plaintext.as_deref(), Some(SECRET));
}

#[test]
fn encrypting_without_a_range_keeps_the_page_history() {
    let (mut shell, fs, clock) = make_history_shell();
    write_later(&mut shell, &clock, FINANSE, "# Finanse ąćęłńóśźż\n");
    write_later(
        &mut shell,
        &clock,
        FINANSE,
        "# Finanse ąćęłńóśźż\nRachunki\n",
    );
    let before = history_ids(&mut shell, FINANSE);
    assert_eq!(before.len(), 2, "{before:?}");

    let mut params = encrypt_params("nowy sekret ąę", None, None);
    params["pageId"] = json!(FINANSE);
    let enc: EncryptionEncryptInlineResult = rpc(&mut shell, "encryption.encryptInline", params);
    assert!(enc.ok);
    assert_eq!(
        page_text(&fs, FINANSE),
        format!("# Finanse ąćęłńóśźż\nRachunki\n{}\n", enc.fragment)
    );

    // Every earlier snapshot is still there (the append itself adds one of what was on disk).
    let after = history_ids(&mut shell, FINANSE);
    assert!(
        before.iter().all(|id| after.contains(id)),
        "{before:?} → {after:?}"
    );
    assert_eq!(after.len(), before.len() + 1, "{after:?}");
    assert_eq!(
        history_read(&mut shell, FINANSE, &after[0]).unwrap(),
        "# Finanse ąćęłńóśźż\nRachunki\n"
    );
}
