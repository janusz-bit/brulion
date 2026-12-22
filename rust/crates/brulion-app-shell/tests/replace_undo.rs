//! `replace.preview` → `replace.apply` → `replace.undo` over `MemFs`: a page that is not what the
//! preview showed is left alone and named, one file that cannot be written does not stop the
//! others, and the undo puts back every byte of the files that still hold what was written — and
//! touches no other.

#![forbid(unsafe_code)]

use std::sync::Arc;

use brulion_app_shell::{
    AppShell, ExternalChange, ExternalChangeKind, PlatformKind, ReplaceApplyResult,
    ReplacePreviewResult, ReplaceUndoResult, ShellConfig, ShellEvent, UiLanguage,
};
use brulion_host::testing::FixedClock;
use brulion_vault::{MemFs, VaultFs};
use jiff::civil::date;
use jiff::tz::TimeZone;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

const VAULT: &str = "/notatki";
/// A BOM, CRLF, a last line without an end, and every Polish letter.
const PLAN: &str = "\u{feff}---\r\ntytuł: kot\r\n---\r\n- kot ąćęłńóśźż\r\n- Kot i kot";
const LIST: &str = "- kot\n- mleko\n";
const ZOO: &str = "Kot w zoo.\r\nTylko mieszane końce, kot.\n";
const OTHER: &str = "- pies\n";

fn abs(rel: &str) -> String {
    format!("{VAULT}/{rel}")
}

fn notebook(files: &[(&str, &str)]) -> (MemFs, AppShell) {
    let fs = MemFs::new();
    fs.mkdir_p(VAULT);
    for (rel, text) in files {
        assert!(fs.write_file(&abs(rel), text.as_bytes(), None), "{rel}");
    }
    let now = date(2026, 12, 22).at(9, 0, 0, 0);
    let mut shell = AppShell::new(
        Arc::new(fs.clone()),
        Arc::new(FixedClock::new(now, 1_797_930_000_000)),
        ShellConfig {
            platform: PlatformKind::Linux,
            language: UiLanguage::Pl,
            vault_path: Some(VAULT.to_owned()),
            time_zone: TimeZone::UTC,
            ..ShellConfig::default()
        },
    );
    let _ = shell.drain_events();
    (fs, shell)
}

fn animals() -> (MemFs, AppShell) {
    notebook(&[
        ("Lista.md", LIST),
        ("Plan żółwia.md", PLAN),
        ("Zoo.md", ZOO),
        ("Inne.md", OTHER),
    ])
}

fn text(fs: &MemFs, rel: &str) -> String {
    String::from_utf8(
        fs.file(&abs(rel))
            .unwrap_or_else(|| panic!("{rel} is there")),
    )
    .unwrap_or_else(|_| panic!("{rel} is UTF-8"))
}

fn rpc<T: DeserializeOwned>(shell: &mut AppShell, method: &str, params: Value) -> T {
    let value = shell
        .handle_rpc(method, params)
        .unwrap_or_else(|e| panic!("{method}: {e}"));
    serde_json::from_value(value).unwrap_or_else(|e| panic!("{method}: {e}"))
}

fn preview(shell: &mut AppShell) -> ReplacePreviewResult {
    rpc(
        shell,
        "replace.preview",
        json!({ "find": "kot", "replace": "pies" }),
    )
}

/// Every page of `shown`, as the app sends it.
fn apply(shell: &mut AppShell, shown: &ReplacePreviewResult) -> ReplaceApplyResult {
    let ids: Vec<&str> = shown.files.iter().map(|f| f.page_id.as_str()).collect();
    let hashes: serde_json::Map<String, Value> = shown
        .files
        .iter()
        .map(|f| (f.page_id.clone(), json!(f.hash)))
        .collect();
    rpc(
        shell,
        "replace.apply",
        json!({ "find": "kot", "replace": "pies", "pageIds": ids, "expectedHashes": hashes }),
    )
}

fn undo(shell: &mut AppShell, token: &str) -> ReplaceUndoResult {
    rpc(shell, "replace.undo", json!({ "token": token }))
}

/// The file `rel` cannot be written (read-only, held by another program), or every one can again.
fn refuse_writes(fs: &MemFs, rel: Option<&str>) {
    fs.refuse_replaces(rel, u32::MAX, false, "read-only file", None);
}

fn ids(pages: &[brulion_app_shell::ReplacePageRef]) -> Vec<&str> {
    pages.iter().map(|p| p.page_id.as_str()).collect()
}

fn edit_outside(shell: &mut AppShell, fs: &MemFs, rel: &str, content: &str) {
    assert!(fs.write_file(&abs(rel), content.as_bytes(), None));
    shell
        .apply_external_changes(&[ExternalChange::new(ExternalChangeKind::Modified, rel)])
        .expect("apply_external_changes");
}

#[test]
fn undo_puts_every_byte_back() {
    let (fs, mut shell) = animals();
    let _: Value = rpc(
        &mut shell,
        "editor.open",
        json!({ "pageId": "Plan żółwia.md" }),
    );
    let shown = preview(&mut shell);
    assert_eq!((shown.total_matches, shown.files.len()), (7, 3));

    let done = apply(&mut shell, &shown);
    assert_eq!((done.replaced_count, done.modified_pages), (7, 3));
    assert!(
        done.changed.is_empty() && done.failed.is_empty(),
        "{done:?}"
    );
    assert_eq!(
        text(&fs, "Plan żółwia.md"),
        PLAN.replace("kot", "pies").replace("Kot", "pies")
    );
    let _ = shell.drain_events();

    let token = done.undo_token.expect("an undo token");
    let undone = undo(&mut shell, &token);
    assert_eq!(undone.restored_pages, 3);
    assert!(
        undone.changed.is_empty() && undone.failed.is_empty(),
        "{undone:?}"
    );
    for (rel, before) in [
        ("Lista.md", LIST),
        ("Plan żółwia.md", PLAN),
        ("Zoo.md", ZOO),
        ("Inne.md", OTHER),
    ] {
        assert_eq!(text(&fs, rel), before, "{rel}");
    }
    // The open page, the index and the views follow.
    let page: Value = rpc(
        &mut shell,
        "editor.open",
        json!({ "pageId": "Plan żółwia.md" }),
    );
    assert!(page.to_string().contains("kot ąćęłńóśźż"), "{page}");
    assert!(
        shell
            .drain_events()
            .iter()
            .any(|e| matches!(e, ShellEvent::VaultChanged { .. }))
    );
    assert_eq!(preview(&mut shell).total_matches, 7);

    // Once only.
    let again = shell
        .handle_rpc("replace.undo", json!({ "token": token }))
        .expect_err("used up");
    assert_eq!(again.code, "not_found");
}

#[test]
fn a_page_changed_or_deleted_since_the_preview_is_left_alone_and_named() {
    let (fs, mut shell) = animals();
    let shown = preview(&mut shell);
    // One the app has heard of, one it has not, one gone.
    let edited = format!("{LIST}- kot dopisany\n");
    edit_outside(&mut shell, &fs, "Lista.md", &edited);
    let unseen = "Kot przepisany w innym programie.\n";
    assert!(fs.write_file(&abs("Zoo.md"), unseen.as_bytes(), None));

    let done = apply(&mut shell, &shown);
    assert_eq!(done.modified_pages, 1);
    assert_eq!(ids(&done.changed), ["Lista.md", "Zoo.md"], "{done:?}");
    assert_eq!(done.changed[0].page_title, "Lista");
    assert!(done.failed.is_empty(), "{done:?}");
    assert_eq!(text(&fs, "Lista.md"), edited);
    assert_eq!(text(&fs, "Zoo.md"), unseen);
    assert!(text(&fs, "Plan żółwia.md").contains("- pies ąćęłńóśźż"));

    let (fs, mut shell) = animals();
    let shown = preview(&mut shell);
    assert!(fs.remove_file(&abs("Zoo.md")), "Zoo.md goes");
    let done = apply(&mut shell, &shown);
    assert_eq!(ids(&done.changed), ["Zoo.md"], "{done:?}");
    assert_eq!(done.modified_pages, 2);
    assert!(fs.file(&abs("Zoo.md")).is_none(), "not written anew");
}

#[test]
fn undo_leaves_a_page_that_was_changed_or_deleted_after_the_replace() {
    let (fs, mut shell) = animals();
    let shown = preview(&mut shell);
    let token = apply(&mut shell, &shown).undo_token.expect("token");
    let typed = "- pies\n- mleko\n- dopisane po zamianie: źdźbło\n";
    let _: Value = rpc(
        &mut shell,
        "page.write",
        json!({ "pageId": "Lista.md", "content": typed }),
    );
    assert!(fs.remove_file(&abs("Zoo.md")), "Zoo.md goes");

    let undone = undo(&mut shell, &token);
    assert_eq!(undone.restored_pages, 1);
    assert_eq!(ids(&undone.changed), ["Lista.md", "Zoo.md"], "{undone:?}");
    assert_eq!(text(&fs, "Lista.md"), typed);
    assert!(fs.file(&abs("Zoo.md")).is_none(), "not brought back");
    assert_eq!(text(&fs, "Plan żółwia.md"), PLAN);
}

#[test]
fn a_file_that_cannot_be_written_does_not_stop_the_others() {
    let (fs, mut shell) = animals();
    let shown = preview(&mut shell);
    // In the middle of the three, by path.
    assert_eq!(shown.files[1].page_id, "Plan żółwia.md");
    refuse_writes(&fs, Some("Plan żółwia.md"));

    let done = apply(&mut shell, &shown);
    assert_eq!(
        (done.replaced_count, done.modified_pages),
        (3, 2),
        "{done:?}"
    );
    assert_eq!(ids(&done.failed), ["Plan żółwia.md"]);
    assert_eq!(text(&fs, "Plan żółwia.md"), PLAN);
    assert_eq!(text(&fs, "Lista.md"), "- pies\n- mleko\n");
    // The index knows what was written.
    let found: Value = rpc(&mut shell, "search.query", json!({ "query": "zoo pies" }));
    assert!(found.to_string().contains("Zoo.md"), "{found}");

    // The undo names the one it could not write, and can be tried again.
    refuse_writes(&fs, Some("Lista.md"));
    let token = done.undo_token.expect("token");
    let undone = undo(&mut shell, &token);
    assert_eq!(undone.restored_pages, 1);
    assert_eq!(ids(&undone.failed), ["Lista.md"], "{undone:?}");
    assert_eq!(text(&fs, "Lista.md"), "- pies\n- mleko\n");
    refuse_writes(&fs, None);
    let undone = undo(&mut shell, &token);
    assert_eq!((undone.restored_pages, undone.failed.len()), (1, 0));
    assert_eq!(text(&fs, "Lista.md"), LIST);
}

#[test]
fn only_the_last_replace_of_the_open_notebook_can_be_undone() {
    let (fs, mut shell) = animals();
    let shown = preview(&mut shell);
    let first = apply(&mut shell, &shown).undo_token.expect("token");
    let second: ReplaceApplyResult = rpc(
        &mut shell,
        "replace.apply",
        json!({ "find": "mleko", "replace": "ser" }),
    );
    let refused = shell
        .handle_rpc("replace.undo", json!({ "token": first }))
        .expect_err("an older replace");
    assert_eq!(refused.code, "not_found");

    // A replace that writes nothing leaves the last one's undo; so does loading the notebook
    // again (a sync, the browser coming back).
    let nothing: ReplaceApplyResult = rpc(
        &mut shell,
        "replace.apply",
        json!({ "find": "nie ma tego", "replace": "x" }),
    );
    assert_eq!(nothing.undo_token, None);
    shell.apply_external_changes(&[]).expect("loaded again");
    let token = second.undo_token.expect("token");
    assert_eq!(undo(&mut shell, &token).restored_pages, 1);
    assert_eq!(text(&fs, "Lista.md"), "- pies\n- mleko\n");

    // Another notebook is not touched by the undo of the one that was left.
    let third: ReplaceApplyResult = rpc(
        &mut shell,
        "replace.apply",
        json!({ "find": "mleko", "replace": "ser" }),
    );
    fs.mkdir_p("/inny");
    assert!(fs.write_file("/inny/Lista.md", "- pies\n- ser\n".as_bytes(), None));
    let _: Value = rpc(&mut shell, "vault.open", json!({ "path": "/inny" }));
    let refused = shell
        .handle_rpc(
            "replace.undo",
            json!({ "token": third.undo_token.expect("token") }),
        )
        .expect_err("another notebook");
    assert_eq!(refused.code, "not_found");
    assert_eq!(
        fs.file("/inny/Lista.md").as_deref(),
        Some("- pies\n- ser\n".as_bytes())
    );
}

/// One letter changed in the ciphertext and what it hides is lost for good.
#[test]
fn encrypted_text_is_never_searched_nor_changed() {
    let (fs, mut shell) = notebook(&[("Sekret.md", "- kot domowy\n")]);
    let _: Value = rpc(
        &mut shell,
        "encryption.encryptInline",
        json!({ "pageId": "Sekret.md", "text": "kot123", "password": "żółć-456" }),
    );
    let before = text(&fs, "Sekret.md");
    assert!(before.contains('🔐'), "{before}");

    // Every letter and digit of the Base64 payload would match.
    let done: ReplaceApplyResult = rpc(
        &mut shell,
        "replace.apply",
        json!({ "find": "[A-Za-z0-9]", "replace": "x", "regex": true }),
    );
    assert_eq!(done.modified_pages, 1);
    let after = text(&fs, "Sekret.md");
    let secret = |s: &str| {
        let from = s.find('🔐').expect("a fragment");
        let to = s.rfind('🔐').expect("a fragment");
        s[from..to].to_owned()
    };
    assert_eq!(secret(&after), secret(&before), "{after}");
    assert!(after.starts_with("- xxx xxxxxx\n"), "{after}");
}

/// Every form Meld Encrypt writes or wrote, with a hint and without: not in the preview either, by
/// a letter of the ciphertext, a word of the hint or an empty match.
#[test]
fn encrypted_fragments_of_every_form_are_no_match_in_the_preview() {
    let payload = "kot9".repeat(24);
    let forms: Vec<String> = [
        "%%🔐γ ",
        "🔐γ ",
        "%%🔐β ",
        "🔐β ",
        "%%🔐α ",
        "🔐α ",
        "%%🔐 ",
        "🔐 ",
    ]
    .iter()
    .flat_map(|prefix| {
        let suffix = if prefix.starts_with("%%") {
            " 🔐%%"
        } else {
            " 🔐"
        };
        ["", "💡kot domowy💡"].map(|hint| format!("{prefix}{hint}{payload}{suffix}"))
    })
    .collect();
    let files: Vec<(String, String)> = forms
        .iter()
        .enumerate()
        .map(|(i, form)| (format!("Sekret {i:02}.md"), format!("- {form}\n")))
        .collect();
    let mut notes: Vec<(&str, &str)> = files.iter().map(|(p, t)| (&**p, &**t)).collect();
    notes.push(("Zwykła.md", "- kot9\n"));
    let (fs, mut shell) = notebook(&notes);

    let shown = preview(&mut shell);
    let pages: Vec<&str> = shown.files.iter().map(|f| f.page_id.as_str()).collect();
    assert_eq!(pages, ["Zwykła.md"], "{shown:?}");

    // An empty match stands between any two letters: inside a fragment none is taken.
    let done: ReplaceApplyResult = rpc(
        &mut shell,
        "replace.apply",
        json!({ "find": "(?=[a-z0-9])", "replace": "_", "regex": true }),
    );
    assert_eq!(done.modified_pages, 1, "{done:?}");
    assert_eq!(text(&fs, "Zwykła.md"), "- _k_o_t_9\n");
    for (path, before) in &files {
        assert_eq!(&text(&fs, path), before, "{path}");
    }
}

/// Behind the app lock no text of a note waits in memory for an undo.
#[test]
fn locking_the_app_drops_the_undo() {
    let refused = |shell: &mut AppShell, token: &str| {
        let unlocked: Value = rpc(shell, "lock.unlock", json!({ "passphrase": "4829" }));
        assert_eq!(unlocked["unlocked"], true, "{unlocked}");
        let error = shell
            .handle_rpc("replace.undo", json!({ "token": token }))
            .expect_err("the undo is gone with the lock");
        assert_eq!(error.code, "not_found", "{error:?}");
    };
    let (fs, mut shell) = animals();
    let _: Value = rpc(
        &mut shell,
        "lock.configure",
        json!({ "newPassphrase": "4829", "idleTimeoutMinutes": 5, "lockOnBackground": true }),
    );

    // By hand.
    let shown = preview(&mut shell);
    let token = apply(&mut shell, &shown).undo_token.expect("token");
    let _: Value = rpc(&mut shell, "lock.lock", json!({}));
    refused(&mut shell, &token);
    assert_eq!(text(&fs, "Lista.md"), "- pies\n- mleko\n");

    // By itself, when the app goes to the background and comes back.
    let second: ReplaceApplyResult = rpc(
        &mut shell,
        "replace.apply",
        json!({ "find": "mleko", "replace": "ser" }),
    );
    let _: Value = rpc(
        &mut shell,
        "lock.activity",
        json!({ "event": "background" }),
    );
    let status: Value = rpc(
        &mut shell,
        "lock.activity",
        json!({ "event": "foreground" }),
    );
    assert_eq!(status["locked"], true, "{status}");
    refused(&mut shell, &second.undo_token.expect("token"));
}

/// What was encrypted after the replace is not kept readable for its undo.
#[test]
fn encrypting_a_note_takes_its_text_out_of_the_undo() {
    let (fs, mut shell) = animals();
    let shown = preview(&mut shell);
    let token = apply(&mut shell, &shown).undo_token.expect("token");
    let _: Value = rpc(
        &mut shell,
        "encryption.encryptNote",
        json!({ "pageId": "Zoo.md", "password": "żółć-456" }),
    );
    let undone = undo(&mut shell, &token);
    assert_eq!(undone.restored_pages, 2);
    assert!(undone.changed.is_empty(), "{undone:?}");

    // A passage of a page encrypted: the page's old text held it too.
    let shown = preview(&mut shell);
    let token = apply(&mut shell, &shown).undo_token.expect("token");
    let _: Value = rpc(
        &mut shell,
        "encryption.encryptInline",
        json!({ "pageId": "Plan żółwia.md", "text": "hasło", "password": "żółć-456" }),
    );
    let undone = undo(&mut shell, &token);
    assert_eq!(undone.restored_pages, 1, "{undone:?}");
    assert!(undone.changed.is_empty(), "{undone:?}");

    // The only page of a replace encrypted: there is nothing left to undo, and that is said.
    let only: ReplaceApplyResult = rpc(
        &mut shell,
        "replace.apply",
        json!({ "find": "mleko", "replace": "ser" }),
    );
    let _: Value = rpc(
        &mut shell,
        "encryption.encryptNote",
        json!({ "pageId": "Lista.md", "password": "żółć-456" }),
    );
    let refused = shell
        .handle_rpc(
            "replace.undo",
            json!({ "token": only.undo_token.expect("token") }),
        )
        .expect_err("nothing left");
    assert_eq!(refused.code, "not_found");
    assert!(
        fs.file(&abs("Zoo.md")).is_none(),
        "the readable file stays gone"
    );
}

/// The browser puts a snapshot's files in place at the same path and locks the notebook again: what
/// a replace before it kept for its undo is not of these files, and no locked app keeps texts.
#[test]
fn a_restored_notebook_forgets_the_undo() {
    let (fs, mut shell) = animals();
    let shown = preview(&mut shell);
    let token = apply(&mut shell, &shown).undo_token.expect("token");
    let after = text(&fs, "Zoo.md");

    shell.open_vault(VAULT).expect("the same notebook");
    shell.lock_restored_notebook();

    let refused = shell
        .handle_rpc("replace.undo", json!({ "token": token }))
        .expect_err("not of these files");
    assert_eq!(refused.code, "not_found");
    assert_eq!(text(&fs, "Zoo.md"), after);
}
