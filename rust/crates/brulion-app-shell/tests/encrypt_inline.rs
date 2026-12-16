//! `encryption.encryptInline` with a `start`/`end` range: the range is checked against the note on
//! disk before anything is replaced, so a stale `text` or wrong offsets (MCP, CLI, a stale editor)
//! never destroy unrelated text nor leave the intended plaintext unencrypted.

use std::sync::Arc;

use brulion_app_shell::{
    AppShell, EncryptionDecryptInlineResult, EncryptionEncryptInlineResult, PlatformKind, RpcError,
    ShellConfig, UiLanguage,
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
