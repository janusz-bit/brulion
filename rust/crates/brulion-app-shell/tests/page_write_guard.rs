//! Whole-note writes made from an earlier read (docs/TAURI.md, "Writing a whole note"):
//! `page.write`'s `baseContent` compare-and-swap with its typed `conflict` error, and
//! `page.append` / `page.unappend`, which read and write the note in one step of the backend.

use std::sync::Arc;

use brulion_app_shell::{
    AppShell, EncryptionNoteTransformResult, PageAppendResult, PageDetail, PageUnappendResult,
    PlatformKind, RpcError, ShellConfig, UiLanguage,
};
use brulion_host::testing::FixedClock;
use brulion_vault::MemFs;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

const NOTE: &str = "/vault/Zakupy.md";
const TODAY: &str = "/vault/journals/2026-12-07.md";

/// Monday 2026-12-07, 10:30, a notebook with a CRLF note.
fn make_shell() -> (AppShell, MemFs) {
    let fs = MemFs::new();
    fs.mkdir_p("/vault/journals");
    fs.write_file(NOTE, "# Zakupy\r\n- jabłka\r\n".as_bytes(), None);
    let dt = jiff::civil::date(2026, 12, 7).at(10, 30, 0, 0);
    let clock = Arc::new(FixedClock::new(dt, 1_796_639_400_000));
    let shell = AppShell::new(
        Arc::new(fs.clone()),
        clock,
        ShellConfig {
            platform: PlatformKind::Linux,
            language: UiLanguage::Pl,
            vault_path: Some("/vault".to_string()),
            ..ShellConfig::default()
        },
    );
    (shell, fs)
}

fn call<T: DeserializeOwned>(shell: &mut AppShell, method: &str, params: Value) -> T {
    let value = shell
        .handle_rpc(method, params)
        .unwrap_or_else(|e| panic!("{method} failed: {e:?}"));
    serde_json::from_value(value).unwrap_or_else(|e| panic!("{method}: unexpected result: {e}"))
}

fn fails(shell: &mut AppShell, method: &str, params: Value) -> RpcError {
    shell
        .handle_rpc(method, params)
        .expect_err("the call should have failed")
}

fn file(fs: &MemFs, path: &str) -> Option<String> {
    fs.file(path).map(|bytes| String::from_utf8(bytes).unwrap())
}

#[test]
fn page_write_with_a_matching_base_writes() {
    let (mut shell, fs) = make_shell();
    let read: PageDetail = call(&mut shell, "page.read", json!({ "pageId": "Zakupy.md" }));
    let next = format!("{}- gruszki, żółte\r\n", read.content);
    let written: PageDetail = call(
        &mut shell,
        "page.write",
        json!({ "pageId": "Zakupy.md", "content": next, "baseContent": read.content }),
    );
    assert_eq!(written.content, next);
    assert_eq!(file(&fs, NOTE).as_deref(), Some(next.as_str()));
}

/// Two notebooks with a note of the same name (as every one has `journals/<today>.md`): the text a
/// window still holds of the one that was open before goes into no note of the one that is.
#[test]
fn page_write_made_in_another_notebook_writes_nothing() {
    let (mut shell, fs) = make_shell();
    let other = "/drugi/Zakupy.md";
    fs.mkdir_p("/drugi");
    fs.write_file(other, "- żółw\n".as_bytes(), None);
    let read: PageDetail = call(&mut shell, "page.read", json!({ "pageId": "Zakupy.md" }));
    assert_eq!(read.vault_path.as_deref(), Some("/vault"));
    let write = json!({
        "pageId": "Zakupy.md",
        "content": "# Zakupy\r\n- jabłka\r\n- źdźbło\r\n",
        "baseContent": read.content,
        "vaultPath": read.vault_path,
    });

    let _: Value = call(&mut shell, "vault.open", json!({ "path": "/drugi" }));
    let err = fails(&mut shell, "page.write", write.clone());
    assert_eq!(err.code, "other_vault");
    assert_eq!(err.conflict, None, "nothing to merge with");
    // Not without a base either.
    let whole = json!({ "pageId": "Zakupy.md", "content": "", "vaultPath": "/vault" });
    assert_eq!(fails(&mut shell, "page.write", whole).code, "other_vault");
    assert_eq!(file(&fs, other).as_deref(), Some("- żółw\n"));
    assert_eq!(file(&fs, NOTE).as_deref(), Some("# Zakupy\r\n- jabłka\r\n"));

    // Its own notebook is open again: the same call writes.
    let _: Value = call(&mut shell, "vault.open", json!({ "path": "/vault/" }));
    let written: PageDetail = call(&mut shell, "page.write", write);
    assert_eq!(written.vault_path.as_deref(), Some("/vault"));
    assert_eq!(
        file(&fs, NOTE).as_deref(),
        Some("# Zakupy\r\n- jabłka\r\n- źdźbło\r\n")
    );
    assert_eq!(file(&fs, other).as_deref(), Some("- żółw\n"));
}

#[test]
fn page_write_with_a_base_differing_only_in_line_endings_writes() {
    let (mut shell, fs) = make_shell();
    let _: PageDetail = call(
        &mut shell,
        "page.write",
        json!({
            "pageId": "Zakupy.md",
            "content": "# Zakupy\n- śliwki\n",
            "baseContent": "# Zakupy\n- jabłka\n",
        }),
    );
    assert_eq!(file(&fs, NOTE).as_deref(), Some("# Zakupy\n- śliwki\n"));
}

#[test]
fn page_write_with_a_stale_base_refuses_with_the_current_text() {
    let (mut shell, fs) = make_shell();
    let read: PageDetail = call(&mut shell, "page.read", json!({ "pageId": "Zakupy.md" }));
    // Typed in the meantime (another window, a sync).
    let typed = "# Zakupy\r\n- jabłka\r\n- źdźbło trawy, ąćęłńóśźż\r\n";
    let _: PageDetail = call(
        &mut shell,
        "page.write",
        json!({ "pageId": "Zakupy.md", "content": typed }),
    );

    let err = fails(
        &mut shell,
        "page.write",
        json!({
            "pageId": "Zakupy.md",
            "content": "# Zakupy\r\n- gruszki\r\n",
            "baseContent": read.content,
        }),
    );
    assert_eq!(err.code, "conflict");
    let conflict = err.conflict.expect("the conflict carries the note");
    assert_eq!(conflict.page_id, "Zakupy.md");
    assert_eq!(conflict.current_content, typed);
    assert_eq!(file(&fs, NOTE).as_deref(), Some(typed));

    // The error travels as JSON with the current text.
    let json = serde_json::to_value(fails(
        &mut shell,
        "page.write",
        json!({ "pageId": "Zakupy.md", "content": "x", "baseContent": "y" }),
    ))
    .unwrap();
    assert_eq!(json["code"], "conflict");
    assert_eq!(json["conflict"]["currentContent"], typed);
    assert_eq!(json["conflict"]["pageId"], "Zakupy.md");
}

#[test]
fn page_write_without_a_base_stays_unconditional() {
    let (mut shell, fs) = make_shell();
    let _: PageDetail = call(
        &mut shell,
        "page.write",
        json!({ "pageId": "Zakupy.md", "content": "nadpisane\n" }),
    );
    assert_eq!(file(&fs, NOTE).as_deref(), Some("nadpisane\n"));
    // Other errors carry no conflict.
    let err = fails(
        &mut shell,
        "page.write",
        json!({ "pageId": "Nie ma.md", "content": "x", "baseContent": "" }),
    );
    assert_eq!(err.code, "not_found");
    assert!(err.conflict.is_none());
}

#[test]
fn page_write_base_of_an_unwritten_journal_day_is_what_it_starts_with() {
    let (mut shell, fs) = make_shell();
    let day: PageDetail = call(
        &mut shell,
        "page.read",
        json!({ "pageId": "journals/2026-12-07.md" }),
    );
    assert_eq!(day.unwritten, Some(true));
    let _: PageDetail = call(
        &mut shell,
        "page.write",
        json!({
            "pageId": "journals/2026-12-07.md",
            "content": "- pierwszy wpis\n",
            "baseContent": day.content,
        }),
    );
    assert_eq!(file(&fs, TODAY).as_deref(), Some("- pierwszy wpis\n"));
}

#[test]
fn page_write_compares_the_decrypted_text_of_an_encrypted_note() {
    let (mut shell, fs) = make_shell();
    fs.write_file("/vault/Tajne.md", "- hasło: ąćęłńóśźż\n".as_bytes(), None);
    shell.open_vault("/vault").unwrap();
    let enc: EncryptionNoteTransformResult = call(
        &mut shell,
        "encryption.encryptNote",
        json!({ "pageId": "Tajne.md", "password": "sekret-123", "hint": "" }),
    );
    assert!(enc.ok);
    let page_id = enc.page_id;
    let plain = enc.page.expect("unlocked").content;

    let err = fails(
        &mut shell,
        "page.write",
        json!({ "pageId": page_id, "content": "- nowe\n", "baseContent": "- stare\n" }),
    );
    assert_eq!(err.code, "conflict");
    assert_eq!(err.conflict.unwrap().current_content, plain);
    let disk = file(&fs, &format!("/vault/{page_id}")).unwrap();
    assert!(!disk.contains("nowe"));

    let written: PageDetail = call(
        &mut shell,
        "page.write",
        json!({ "pageId": page_id, "content": "- nowe, źle\n", "baseContent": plain }),
    );
    assert_eq!(written.content, "- nowe, źle\n");
    let disk = file(&fs, &format!("/vault/{page_id}")).unwrap();
    assert!(!disk.contains("nowe"), "the note stays encrypted on disk");
}

#[test]
fn page_append_adds_a_paragraph_in_the_notes_line_ending_and_unappend_keeps_later_edits() {
    let (mut shell, fs) = make_shell();
    let appended: PageAppendResult = call(
        &mut shell,
        "page.append",
        json!({ "pageId": "Zakupy.md", "text": "Udostępnione: zażółć\ngęślą jaźń" }),
    );
    assert!(!appended.created);
    let after_share = "# Zakupy\r\n- jabłka\r\n\r\nUdostępnione: zażółć\r\ngęślą jaźń\r\n";
    assert_eq!(file(&fs, NOTE).as_deref(), Some(after_share));
    assert_eq!(appended.page.content, after_share);

    // Typed after the share, above and below.
    let typed = "# Zakupy\r\n- chleb\r\n- jabłka\r\n\r\nUdostępnione: zażółć\r\ngęślą jaźń\r\n\r\nDopisane później\r\n";
    let _: PageDetail = call(
        &mut shell,
        "page.write",
        json!({ "pageId": "Zakupy.md", "content": typed }),
    );
    let undone: PageUnappendResult = call(
        &mut shell,
        "page.unappend",
        serde_json::to_value(&appended.undo).unwrap(),
    );
    assert!(!undone.deleted);
    assert_eq!(
        file(&fs, NOTE).as_deref(),
        Some("# Zakupy\r\n- chleb\r\n- jabłka\r\n\r\nDopisane później\r\n")
    );
}

#[test]
fn page_unappend_restores_the_note_exactly_when_nothing_else_changed() {
    let (mut shell, fs) = make_shell();
    let appended: PageAppendResult = call(
        &mut shell,
        "page.append",
        json!({ "pageId": "Zakupy.md", "text": "- gruszki", "separator": "line" }),
    );
    assert_eq!(
        file(&fs, NOTE).as_deref(),
        Some("# Zakupy\r\n- jabłka\r\n- gruszki\r\n")
    );
    let _: PageUnappendResult = call(
        &mut shell,
        "page.unappend",
        serde_json::to_value(&appended.undo).unwrap(),
    );
    assert_eq!(file(&fs, NOTE).as_deref(), Some("# Zakupy\r\n- jabłka\r\n"));
}

#[test]
fn page_unappend_refuses_when_the_appended_text_was_edited() {
    let (mut shell, fs) = make_shell();
    let appended: PageAppendResult = call(
        &mut shell,
        "page.append",
        json!({ "pageId": "Zakupy.md", "text": "- gruszki", "separator": "line" }),
    );
    let edited = "# Zakupy\r\n- jabłka\r\n- gruszki klapsy\r\n";
    let _: PageDetail = call(
        &mut shell,
        "page.write",
        json!({ "pageId": "Zakupy.md", "content": edited }),
    );
    let err = fails(
        &mut shell,
        "page.unappend",
        serde_json::to_value(&appended.undo).unwrap(),
    );
    assert_eq!(err.code, "conflict");
    assert_eq!(err.conflict.unwrap().current_content, edited);
    assert_eq!(file(&fs, NOTE).as_deref(), Some(edited));
}

#[test]
fn page_append_to_an_existing_journal_day_keeps_its_bullets() {
    let (mut shell, fs) = make_shell();
    fs.write_file(TODAY, "- rano: kawa\n- ".as_bytes(), None);
    shell.open_vault("/vault").unwrap();
    let appended: PageAppendResult = call(
        &mut shell,
        "page.append",
        json!({
            "pageId": "journals/2026-12-07.md",
            "text": "- link: https://example.org\n  ąćęłńóśźż",
            "separator": "line",
        }),
    );
    assert!(!appended.created);
    assert!(appended.undo.delete_if_restored_to.is_none());
    assert_eq!(
        file(&fs, TODAY).as_deref(),
        Some("- rano: kawa\n- link: https://example.org\n  ąćęłńóśźż\n")
    );
}

#[test]
fn page_append_starts_a_journal_day_without_a_note_and_unappend_deletes_it_again() {
    let (mut shell, fs) = make_shell();
    assert!(file(&fs, TODAY).is_none());
    let appended: PageAppendResult = call(
        &mut shell,
        "page.append",
        json!({ "pageId": "journals/2026-12-07.md", "text": "- udostępnione", "separator": "line" }),
    );
    assert!(appended.created);
    assert!(appended.undo.delete_if_restored_to.is_some());
    assert!(file(&fs, TODAY).unwrap().contains("- udostępnione"));

    let undone: PageUnappendResult = call(
        &mut shell,
        "page.unappend",
        serde_json::to_value(&appended.undo).unwrap(),
    );
    assert!(undone.deleted);
    assert!(file(&fs, TODAY).is_none());
}

#[test]
fn page_unappend_of_a_started_day_keeps_the_note_when_more_was_typed() {
    let (mut shell, fs) = make_shell();
    let appended: PageAppendResult = call(
        &mut shell,
        "page.append",
        json!({ "pageId": "journals/2026-12-07.md", "text": "- udostępnione", "separator": "line" }),
    );
    let typed = format!("{}- wpisane ręcznie\n", appended.page.content);
    let _: PageDetail = call(
        &mut shell,
        "page.write",
        json!({ "pageId": "journals/2026-12-07.md", "content": typed }),
    );
    let undone: PageUnappendResult = call(
        &mut shell,
        "page.unappend",
        serde_json::to_value(&appended.undo).unwrap(),
    );
    assert!(!undone.deleted);
    let left = file(&fs, TODAY).unwrap();
    assert!(left.contains("- wpisane ręcznie"));
    assert!(!left.contains("udostępnione"));
}

#[test]
fn page_append_fails_without_writing_when_the_note_cannot_be_read() {
    let (mut shell, fs) = make_shell();
    fs.write_file(TODAY, "- ważny wpis\n".as_bytes(), None);
    shell.open_vault("/vault").unwrap();
    assert!(fs.set_permissions(TODAY, false, true, false));
    let err = fails(
        &mut shell,
        "page.append",
        json!({ "pageId": "journals/2026-12-07.md", "text": "- nowy", "separator": "line" }),
    );
    assert_ne!(err.code, "conflict");
    assert!(fs.set_permissions(TODAY, true, true, false));
    assert_eq!(file(&fs, TODAY).as_deref(), Some("- ważny wpis\n"));
}

#[test]
fn page_append_refuses_empty_text_and_a_missing_page() {
    let (mut shell, _fs) = make_shell();
    let err = fails(
        &mut shell,
        "page.append",
        json!({ "pageId": "Zakupy.md", "text": "  \n" }),
    );
    assert_eq!(err.code, "invalid_params");
    let err = fails(
        &mut shell,
        "page.append",
        json!({ "pageId": "Nie ma.md", "text": "tekst" }),
    );
    assert_eq!(err.code, "not_found");
}
