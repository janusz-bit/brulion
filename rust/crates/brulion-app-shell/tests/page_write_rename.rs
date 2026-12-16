//! `page.write { title }` renames a note the way `page.rename` does: comments, the security
//! cache (unlocked `.mdenc` notes and decrypted inline fragments), favourites, editor sessions
//! and open tabs all follow the note to its new path, for plain `.md` and encrypted `.mdenc`
//! notes alike. A write that keeps the title, or a rename that cannot happen, moves nothing.

use std::sync::Arc;

use brulion_app_shell::{
    AppShell, CommentListResult, DestinationKind, EncryptionEncryptInlineResult,
    EncryptionNoteTransformResult, EncryptionStatusResult, PageDetail, PlatformKind, ShellConfig,
    TabsState, TreeListResult, UiLanguage,
};
use brulion_host::testing::FixedClock;
use brulion_vault::MemFs;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

const COMMENT: &str = "Zażółć gęślą jaźń";

fn make_shell(files: &[(&str, &str)]) -> (AppShell, MemFs) {
    let (shell, fs, _) = make_shell_with_clock(files);
    (shell, fs)
}

fn make_shell_with_clock(files: &[(&str, &str)]) -> (AppShell, MemFs, Arc<FixedClock>) {
    let fs = MemFs::new();
    fs.mkdir_p("/vault/Notatki");
    for (path, text) in files {
        fs.write_file(&format!("/vault/{path}"), text.as_bytes(), None);
    }
    let dt = jiff::civil::date(2026, 12, 16).at(9, 30, 0, 0);
    let clock = Arc::new(FixedClock::new(dt, 1_797_413_400_000));
    let shell = AppShell::new(
        Arc::new(fs.clone()),
        Arc::<FixedClock>::clone(&clock),
        ShellConfig {
            platform: PlatformKind::Linux,
            language: UiLanguage::Pl,
            vault_path: Some("/vault".to_string()),
            ..ShellConfig::default()
        },
    );
    (shell, fs, clock)
}

fn encrypt_inline(shell: &mut AppShell, page: &str, original: &str, secret: &str, password: &str) {
    // The RPC's offsets are UTF-16 code units, not bytes.
    let byte_start = original.find(secret).unwrap();
    let start = original[..byte_start].encode_utf16().count();
    let enc: EncryptionEncryptInlineResult = rpc(
        shell,
        "encryption.encryptInline",
        json!({
            "pageId": page,
            "text": secret,
            "password": password,
            "hint": "Gęś",
            "hidden": true,
            "start": start,
            "end": start + secret.encode_utf16().count()
        }),
    );
    assert!(enc.ok);
}

fn rpc<T: DeserializeOwned>(shell: &mut AppShell, method: &str, params: Value) -> T {
    let val = shell
        .handle_rpc(method, params)
        .unwrap_or_else(|e| panic!("{method} failed: {e:?}"));
    serde_json::from_value(val)
        .unwrap_or_else(|e| panic!("failed to decode response for {method}: {e}"))
}

fn add_comment(shell: &mut AppShell, page: &str) {
    let added: CommentListResult = rpc(
        shell,
        "comments.add",
        json!({ "pageId": page, "author": "Ania", "body": COMMENT }),
    );
    assert_eq!(added.threads.len(), 1, "comment added on {page}");
}

fn comment_bodies(shell: &mut AppShell, page: &str) -> Vec<String> {
    let list: CommentListResult = rpc(shell, "comments.list", json!({ "pageId": page }));
    list.threads.into_iter().map(|t| t.root.body).collect()
}

fn write(shell: &mut AppShell, page: &str, title: &str, content: &str) -> PageDetail {
    rpc(
        shell,
        "page.write",
        json!({ "pageId": page, "title": title, "content": content }),
    )
}

fn status(shell: &mut AppShell, page: &str) -> EncryptionStatusResult {
    rpc(shell, "encryption.status", json!({ "pageId": page }))
}

fn favourites(shell: &mut AppShell) -> Vec<String> {
    let tree: TreeListResult = rpc(shell, "tree.list", json!({}));
    let mut ids: Vec<String> = tree.favorites.into_iter().map(|p| p.id).collect();
    ids.sort();
    ids
}

fn open_tab(shell: &mut AppShell, page: &str) {
    let _: TabsState = rpc(
        shell,
        "tabs.open",
        json!({ "target": { "destination": "page", "pageId": page }, "activate": true }),
    );
}

fn tab_pages(shell: &mut AppShell) -> Vec<(String, String)> {
    let state: TabsState = rpc(shell, "tabs.state", json!({}));
    state
        .tabs
        .into_iter()
        .filter(|t| t.target.destination == DestinationKind::Page)
        .map(|t| (t.target.page_id.unwrap_or_default(), t.title))
        .collect()
}

#[test]
fn plain_note_comments_follow_a_title_rename_in_a_nested_folder() {
    let (mut shell, fs) = make_shell(&[("Notatki/Łąka.md", "- Kwiaty\n")]);
    add_comment(&mut shell, "Notatki/Łąka.md");

    let detail = write(
        &mut shell,
        "Notatki/Łąka.md",
        "Żółw — ąćęłńóśźż",
        "- Kwiaty i trawa\n",
    );
    assert_eq!(detail.id, "Notatki/Żółw — ąćęłńóśźż.md");
    assert!(fs.file("/vault/Notatki/Łąka.md").is_none());

    assert_eq!(
        comment_bodies(&mut shell, "Notatki/Żółw — ąćęłńóśźż.md"),
        vec![COMMENT.to_string()]
    );
    assert!(comment_bodies(&mut shell, "Notatki/Łąka.md").is_empty());
}

#[test]
fn encrypted_note_comments_and_unlock_follow_a_title_rename() {
    let (mut shell, _fs) = make_shell(&[("Notatki/Łąka.md", "- Tajny wpis: ŻUBR-7\n")]);
    let enc: EncryptionNoteTransformResult = rpc(
        &mut shell,
        "encryption.encryptNote",
        json!({ "pageId": "Notatki/Łąka.md", "password": "hasło-żółć", "hint": "Gęś" }),
    );
    assert!(enc.ok);
    assert_eq!(enc.page_id, "Notatki/Łąka.mdenc");
    add_comment(&mut shell, "Notatki/Łąka.mdenc");

    let detail = write(
        &mut shell,
        "Notatki/Łąka.mdenc",
        "Gęślą jaźń — ąćęłńóśźż",
        "- Tajny wpis: ŻUBR-8\n",
    );
    assert_eq!(detail.id, "Notatki/Gęślą jaźń — ąćęłńóśźż.mdenc");
    assert_eq!(detail.unlocked, Some(true));
    assert!(detail.content.contains("ŻUBR-8"));

    assert_eq!(
        comment_bodies(&mut shell, "Notatki/Gęślą jaźń — ąćęłńóśźż.mdenc"),
        vec![COMMENT.to_string()]
    );
    assert!(comment_bodies(&mut shell, "Notatki/Łąka.mdenc").is_empty());

    let st = status(&mut shell, "Notatki/Gęślą jaźń — ąćęłńóśźż.mdenc");
    assert!(st.is_encrypted_note);
    assert!(st.is_unlocked, "the renamed note stays unlocked");
    let read: PageDetail = rpc(
        &mut shell,
        "page.read",
        json!({ "pageId": "Notatki/Gęślą jaźń — ąćęłńóśźż.mdenc" }),
    );
    assert_eq!(read.unlocked, Some(true));
    assert!(read.content.contains("ŻUBR-8"));
}

#[test]
fn decrypted_inline_fragment_follows_a_plain_title_rename() {
    let original = "Jawna linia\nTajne hasło ŻÓŁW\nKoniec\n";
    let other = "Inny sekret\n";
    let (mut shell, _fs, clock) = make_shell_with_clock(&[
        ("Notatki/Łąka.md", original),
        ("Inna.md", other),
        ("Trzecia.md", other),
    ]);
    encrypt_inline(
        &mut shell,
        "Notatki/Łąka.md",
        original,
        "Tajne hasło ŻÓŁW",
        "jaźń-123",
    );
    // Two newer passwords of other notes: a page with no key of its own tries only the two
    // most recent ones, so the fragment opens under the new path only if its cached plaintext
    // and its key followed the rename.
    clock.advance(1_000);
    encrypt_inline(&mut shell, "Inna.md", other, "Inny sekret", "inne-hasło-1");
    clock.advance(1_000);
    encrypt_inline(
        &mut shell,
        "Trzecia.md",
        other,
        "Inny sekret",
        "inne-hasło-2",
    );
    let before = status(&mut shell, "Notatki/Łąka.md");
    assert_eq!(
        before.inline_spans[0].decrypted_text.as_deref(),
        Some("Tajne hasło ŻÓŁW")
    );

    let content: PageDetail = rpc(
        &mut shell,
        "page.read",
        json!({ "pageId": "Notatki/Łąka.md" }),
    );
    let detail = write(&mut shell, "Notatki/Łąka.md", "Żółw", &content.content);
    assert_eq!(detail.id, "Notatki/Żółw.md");

    let after = status(&mut shell, "Notatki/Żółw.md");
    assert_eq!(after.inline_spans.len(), 1);
    assert_eq!(
        after.inline_spans[0].decrypted_text.as_deref(),
        Some("Tajne hasło ŻÓŁW"),
        "the decrypted inline fragment stays unlocked under the new path"
    );
}

#[test]
fn favourites_tabs_and_sessions_follow_a_title_rename_and_a_noop_write_keeps_them() {
    let (mut shell, _fs) = make_shell(&[("Notatki/Łąka.md", "- Kwiaty\n"), ("Inna.md", "- x\n")]);
    let _: Value = rpc(
        &mut shell,
        "page.toggleFavorite",
        json!({ "pageId": "Notatki/Łąka.md" }),
    );
    open_tab(&mut shell, "Notatki/Łąka.md");
    add_comment(&mut shell, "Notatki/Łąka.md");

    // No-op: same title, no rename, nothing moves.
    let same = write(&mut shell, "Notatki/Łąka.md", "Łąka", "- Kwiaty polne\n");
    assert_eq!(same.id, "Notatki/Łąka.md");
    assert!(same.favorite);
    assert_eq!(favourites(&mut shell), vec!["Notatki/Łąka.md".to_string()]);
    assert_eq!(
        comment_bodies(&mut shell, "Notatki/Łąka.md"),
        vec![COMMENT.to_string()]
    );
    assert!(
        tab_pages(&mut shell)
            .iter()
            .any(|(p, _)| p == "Notatki/Łąka.md")
    );

    let renamed = write(&mut shell, "Notatki/Łąka.md", "Żółw", "- Kwiaty polne\n");
    assert_eq!(renamed.id, "Notatki/Żółw.md");
    assert!(renamed.favorite);
    assert_eq!(favourites(&mut shell), vec!["Notatki/Żółw.md".to_string()]);
    let tabs = tab_pages(&mut shell);
    assert!(
        tabs.iter()
            .any(|(p, t)| p == "Notatki/Żółw.md" && t == "Żółw"),
        "tab retargeted: {tabs:?}"
    );
    assert!(!tabs.iter().any(|(p, _)| p == "Notatki/Łąka.md"));
    assert_eq!(
        comment_bodies(&mut shell, "Notatki/Żółw.md"),
        vec![COMMENT.to_string()]
    );

    // The editor session moved with the note: a fresh read shows the written text.
    let read: PageDetail = rpc(
        &mut shell,
        "page.read",
        json!({ "pageId": "Notatki/Żółw.md" }),
    );
    assert_eq!(read.content, "- Kwiaty polne\n");
}

#[test]
fn a_conflicting_title_moves_neither_comments_nor_security_state() {
    let original = "Jawna linia\nTajne\n";
    let (mut shell, fs) = make_shell(&[
        ("Notatki/Łąka.md", original),
        ("Notatki/Żółw.md", "- Już jestem\n"),
    ]);
    let start = original.find("Tajne").unwrap();
    let enc: EncryptionEncryptInlineResult = rpc(
        &mut shell,
        "encryption.encryptInline",
        json!({
            "pageId": "Notatki/Łąka.md",
            "text": "Tajne",
            "password": "jaźń-123",
            "hidden": false,
            "start": start,
            "end": start + "Tajne".len()
        }),
    );
    assert!(enc.ok);
    add_comment(&mut shell, "Notatki/Łąka.md");
    let content: PageDetail = rpc(
        &mut shell,
        "page.read",
        json!({ "pageId": "Notatki/Łąka.md" }),
    );

    // The title is taken: the text is written, the note keeps its path, nothing migrates.
    let detail = write(&mut shell, "Notatki/Łąka.md", "Żółw", &content.content);
    assert_eq!(detail.id, "Notatki/Łąka.md");
    assert_eq!(
        fs.file("/vault/Notatki/Żółw.md").as_deref(),
        Some("- Już jestem\n".as_bytes())
    );
    assert!(comment_bodies(&mut shell, "Notatki/Żółw.md").is_empty());
    assert_eq!(
        comment_bodies(&mut shell, "Notatki/Łąka.md"),
        vec![COMMENT.to_string()]
    );
    let st = status(&mut shell, "Notatki/Łąka.md");
    assert_eq!(st.inline_spans[0].decrypted_text.as_deref(), Some("Tajne"));
    assert!(
        status(&mut shell, "Notatki/Żółw.md")
            .inline_spans
            .is_empty()
    );

    // A blank title is no rename either.
    let blank = write(&mut shell, "Notatki/Łąka.md", "   ", &content.content);
    assert_eq!(blank.id, "Notatki/Łąka.md");
    assert_eq!(
        comment_bodies(&mut shell, "Notatki/Łąka.md"),
        vec![COMMENT.to_string()]
    );
}
