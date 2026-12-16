//! `page.merge` (Note Composer) over `MemFs`:
//!
//! * an encrypted `.mdenc` note is never a source nor a target of a merge: the call is refused
//!   with `invalid_params` (as `page.saveAttachment` refuses one) and no byte of either note, no
//!   favourite and no tab changes — appending plaintext to ciphertext JSON would make the note
//!   impossible to unlock, and pasting ciphertext into a plain note would trash the secret;
//! * a merge that deletes its source carries the source's favourite and open tabs over to the
//!   target, as `page.rename` does, without leaving a tab or a favourite on the deleted page and
//!   without opening the target twice.

use std::sync::Arc;

use brulion_app_shell::{
    AppShell, DestinationKind, EncryptionNoteTransformResult, EncryptionUnlockNoteResult,
    PageMergeResult, PlatformKind, ShellConfig, TabsState, TreeListResult, UiLanguage,
};
use brulion_host::testing::FixedClock;
use brulion_vault::MemFs;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

const VAULT: &str = "/notatki/Kompozytor";
const PASSWORD: &str = "hasło-żółć-123";

const SOURCE: &str = "Notatka źródłowa — zażółć.md";
const SECRET_PLAIN: &str = "Sekret gęślą.md";
const SECRET: &str = "Sekret gęślą.mdenc";
const SECRET_2_PLAIN: &str = "Drugi sekret ćma.md";
const SECRET_2: &str = "Drugi sekret ćma.mdenc";
const TURTLE: &str = "Żółw łąka.md";
const TARGET: &str = "Cel — ćma.md";

fn open_app(fs: &MemFs) -> AppShell {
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

fn notebook(pages: &[(&str, &str)]) -> MemFs {
    let fs = MemFs::new();
    fs.mkdir_p(VAULT);
    for (page, content) in pages {
        fs.write_file(&format!("{VAULT}/{page}"), content.as_bytes(), None);
    }
    fs
}

fn rpc<T: DeserializeOwned>(shell: &mut AppShell, method: &str, params: Value) -> T {
    let value = shell
        .handle_rpc(method, params)
        .unwrap_or_else(|e| panic!("{method} failed: {e:?}"));
    serde_json::from_value(value).unwrap_or_else(|e| panic!("{method}: {e}"))
}

fn bytes(fs: &MemFs, page: &str) -> Option<Vec<u8>> {
    fs.file(&format!("{VAULT}/{page}"))
}

fn encrypt(shell: &mut AppShell, page: &str) -> String {
    let result: EncryptionNoteTransformResult = rpc(
        shell,
        "encryption.encryptNote",
        json!({ "pageId": page, "password": PASSWORD, "hint": "kot" }),
    );
    assert!(result.ok, "{page} encrypted: {result:?}");
    result.page_id
}

fn assert_unlocks_to(shell: &mut AppShell, page: &str, plain: &str) {
    let _ = shell.handle_rpc("encryption.lockNote", json!({ "pageId": page }));
    let unlocked: EncryptionUnlockNoteResult = rpc(
        shell,
        "encryption.unlockNote",
        json!({ "pageId": page, "password": PASSWORD }),
    );
    assert!(unlocked.ok, "{page} still unlocks");
    let detail = unlocked.page.expect("the unlocked page");
    assert!(
        detail.content.contains(plain),
        "{page} still holds {plain:?}: {:?}",
        detail.content
    );
}

fn toggle_favorite(shell: &mut AppShell, page: &str) {
    shell
        .handle_rpc("page.toggleFavorite", json!({ "pageId": page }))
        .unwrap_or_else(|e| panic!("page.toggleFavorite {page}: {e:?}"));
}

fn favorites(shell: &mut AppShell) -> Vec<String> {
    let tree: TreeListResult = rpc(shell, "tree.list", json!({}));
    let mut ids: Vec<String> = tree.favorites.into_iter().map(|p| p.id).collect();
    ids.sort();
    ids
}

fn open_tab(shell: &mut AppShell, page: &str) -> TabsState {
    rpc(
        shell,
        "tabs.open",
        json!({ "target": { "destination": "page", "pageId": page }, "activate": true }),
    )
}

fn tabs(shell: &mut AppShell) -> TabsState {
    rpc(shell, "tabs.state", json!({}))
}

fn page_tabs(state: &TabsState, page: &str) -> Vec<String> {
    state
        .tabs
        .iter()
        .filter(|t| {
            t.target.destination == DestinationKind::Page
                && t.target.page_id.as_deref() == Some(page)
        })
        .map(|t| t.id.clone())
        .collect()
}

fn merge(shell: &mut AppShell, source: &str, target: &str, delete_source: bool) -> Value {
    shell
        .handle_rpc(
            "page.merge",
            json!({
                "sourcePageId": source,
                "targetPageId": target,
                "deleteSource": delete_source
            }),
        )
        .unwrap_or_else(|e| panic!("page.merge {source} → {target}: {e:?}"))
}

fn merge_error(shell: &mut AppShell, source: &str, target: &str) -> brulion_app_shell::RpcError {
    match shell.handle_rpc(
        "page.merge",
        json!({ "sourcePageId": source, "targetPageId": target, "deleteSource": true }),
    ) {
        Ok(value) => panic!("page.merge {source} → {target} was not refused: {value}"),
        Err(error) => error,
    }
}

/// Everything a refused merge must leave as it was.
struct Snapshot {
    files: Vec<(String, Option<Vec<u8>>)>,
    favorites: Vec<String>,
    tabs: TabsState,
}

fn snapshot(shell: &mut AppShell, fs: &MemFs, pages: &[&str]) -> Snapshot {
    Snapshot {
        files: pages
            .iter()
            .map(|p| (p.to_string(), bytes(fs, p)))
            .collect(),
        favorites: favorites(shell),
        tabs: tabs(shell),
    }
}

fn assert_unchanged(shell: &mut AppShell, fs: &MemFs, before: &Snapshot) {
    for (page, old) in &before.files {
        assert!(old.is_some(), "{page} existed before");
        assert_eq!(&bytes(fs, page), old, "{page} is byte-for-byte unchanged");
    }
    assert_eq!(favorites(shell), before.favorites, "favourites unchanged");
    assert_eq!(tabs(shell), before.tabs, "tabs unchanged");
}

/// A notebook with a plain source, a plain target and two encrypted notes, each a favourite with
/// an open tab.
fn encrypted_notebook() -> (MemFs, AppShell) {
    let fs = notebook(&[
        (SOURCE, "- jawny tekst źródła ąę\n"),
        (TARGET, "# Cel\n\n- jawny cel ćma\n"),
        (SECRET_PLAIN, "- PIN 1234 zażółć gęślą jaźń\n"),
        (SECRET_2_PLAIN, "- PIN 5678 ąćęłńóśźż\n"),
    ]);
    let mut shell = open_app(&fs);
    assert_eq!(encrypt(&mut shell, SECRET_PLAIN), SECRET);
    assert_eq!(encrypt(&mut shell, SECRET_2_PLAIN), SECRET_2);
    for page in [SOURCE, TARGET, SECRET, SECRET_2] {
        toggle_favorite(&mut shell, page);
        open_tab(&mut shell, page);
    }
    (fs, shell)
}

#[test]
fn merging_a_plain_note_into_an_encrypted_one_is_refused() {
    let (fs, mut shell) = encrypted_notebook();
    let before = snapshot(&mut shell, &fs, &[SOURCE, SECRET, TARGET, SECRET_2]);

    let error = merge_error(&mut shell, SOURCE, SECRET);
    assert_eq!(error.code, "invalid_params", "{error:?}");
    assert!(error.message.contains(".mdenc"), "{error:?}");
    assert_unchanged(&mut shell, &fs, &before);
    assert_unlocks_to(&mut shell, SECRET, "PIN 1234 zażółć");
}

#[test]
fn merging_an_encrypted_note_into_a_plain_one_is_refused() {
    let (fs, mut shell) = encrypted_notebook();
    let before = snapshot(&mut shell, &fs, &[SOURCE, SECRET, TARGET, SECRET_2]);

    let error = merge_error(&mut shell, SECRET, TARGET);
    assert_eq!(error.code, "invalid_params", "{error:?}");
    assert!(error.message.contains(".mdenc"), "{error:?}");
    assert_unchanged(&mut shell, &fs, &before);
    let target = String::from_utf8(bytes(&fs, TARGET).unwrap()).unwrap();
    assert!(!target.contains("ciphertext"), "{target}");
    assert_unlocks_to(&mut shell, SECRET, "PIN 1234 zażółć");
}

#[test]
fn merging_an_encrypted_note_into_another_encrypted_one_is_refused() {
    let (fs, mut shell) = encrypted_notebook();
    let before = snapshot(&mut shell, &fs, &[SOURCE, SECRET, TARGET, SECRET_2]);

    let error = merge_error(&mut shell, SECRET, SECRET_2);
    assert_eq!(error.code, "invalid_params", "{error:?}");
    assert_unchanged(&mut shell, &fs, &before);
    assert_unlocks_to(&mut shell, SECRET, "PIN 1234 zażółć");
    assert_unlocks_to(&mut shell, SECRET_2, "PIN 5678 ąćęłńóśźż");
}

#[test]
fn an_encrypted_page_id_is_refused_even_when_it_names_a_missing_note() {
    let (fs, mut shell) = encrypted_notebook();
    let before = snapshot(&mut shell, &fs, &[SOURCE, TARGET]);
    let error = merge_error(&mut shell, SOURCE, "Nie ma — źdźbło.mdenc");
    assert_eq!(error.code, "invalid_params", "{error:?}");
    assert_unchanged(&mut shell, &fs, &before);
}

fn turtle_notebook() -> (MemFs, AppShell) {
    let fs = notebook(&[
        (
            TURTLE,
            "---\ntags: [zwierzęta]\n---\n- żółw pływa po łące ąę\n",
        ),
        (TARGET, "# Cel\n\n- ćma lata nocą\n"),
        ("Inna — źdźbło.md", "- link do [[Żółw łąka]]\n"),
    ]);
    let shell = open_app(&fs);
    (fs, shell)
}

#[test]
fn a_deleted_source_hands_its_favourite_and_active_tab_to_the_target() {
    let (fs, mut shell) = turtle_notebook();
    toggle_favorite(&mut shell, TURTLE);
    let opened = open_tab(&mut shell, TURTLE);
    let turtle_tab = page_tabs(&opened, TURTLE)[0].clone();
    assert_eq!(opened.active_tab_id, turtle_tab);
    let tabs_before = opened.tabs.len();

    let merged: PageMergeResult =
        serde_json::from_value(merge(&mut shell, TURTLE, TARGET, true)).expect("a merge result");
    assert!(merged.deleted_source);
    assert!(
        merged.target_page.content.contains("żółw pływa po łące ąę"),
        "{}",
        merged.target_page.content
    );
    assert!(bytes(&fs, TURTLE).is_none(), "the source is gone");
    let target_text = String::from_utf8(bytes(&fs, TARGET).unwrap()).unwrap();
    assert!(target_text.contains("- ćma lata nocą"), "{target_text}");
    assert!(target_text.contains("żółw pływa"), "{target_text}");

    assert_eq!(
        favorites(&mut shell),
        vec![TARGET.to_string()],
        "the favourite follows the merged page"
    );

    let after = tabs(&mut shell);
    assert!(page_tabs(&after, TURTLE).is_empty(), "{after:?}");
    assert_eq!(
        page_tabs(&after, TARGET),
        vec![turtle_tab.clone()],
        "{after:?}"
    );
    assert_eq!(
        after.active_tab_id, turtle_tab,
        "the active tab shows the target"
    );
    assert_eq!(after.tabs.len(), tabs_before);
    let tab = after.tabs.iter().find(|t| t.id == turtle_tab).unwrap();
    assert_eq!(tab.title, merged.target_page.title);
}

#[test]
fn a_deleted_source_tab_closes_into_the_targets_own_tab() {
    let (_fs, mut shell) = turtle_notebook();
    toggle_favorite(&mut shell, TURTLE);
    toggle_favorite(&mut shell, TARGET);
    let with_target = open_tab(&mut shell, TARGET);
    let target_tab = page_tabs(&with_target, TARGET)[0].clone();
    let with_both = open_tab(&mut shell, TURTLE);
    let turtle_tab = page_tabs(&with_both, TURTLE)[0].clone();
    assert_eq!(with_both.active_tab_id, turtle_tab);
    let tabs_before = with_both.tabs.len();

    let merged: PageMergeResult =
        serde_json::from_value(merge(&mut shell, TURTLE, TARGET, true)).expect("a merge result");
    assert!(merged.deleted_source);

    assert_eq!(favorites(&mut shell), vec![TARGET.to_string()]);
    let after = tabs(&mut shell);
    assert!(page_tabs(&after, TURTLE).is_empty(), "{after:?}");
    assert_eq!(
        page_tabs(&after, TARGET),
        vec![target_tab.clone()],
        "the target stays open once: {after:?}"
    );
    assert_eq!(after.tabs.len(), tabs_before - 1);
    assert_eq!(
        after.active_tab_id, target_tab,
        "the source's active tab moved to the target's"
    );
}

#[test]
fn an_inactive_source_tab_beside_the_target_leaves_the_active_tab_alone() {
    let (_fs, mut shell) = turtle_notebook();
    open_tab(&mut shell, TURTLE);
    let state = open_tab(&mut shell, TARGET);
    let target_tab = page_tabs(&state, TARGET)[0].clone();
    assert_eq!(state.active_tab_id, target_tab);

    merge(&mut shell, TURTLE, TARGET, true);
    let after = tabs(&mut shell);
    assert!(page_tabs(&after, TURTLE).is_empty(), "{after:?}");
    assert_eq!(page_tabs(&after, TARGET), vec![target_tab.clone()]);
    assert_eq!(after.active_tab_id, target_tab);
}

#[test]
fn a_kept_source_keeps_its_favourite_and_tab() {
    let (fs, mut shell) = turtle_notebook();
    toggle_favorite(&mut shell, TURTLE);
    let opened = open_tab(&mut shell, TURTLE);
    let turtle_tab = page_tabs(&opened, TURTLE)[0].clone();

    let merged: PageMergeResult =
        serde_json::from_value(merge(&mut shell, TURTLE, TARGET, false)).expect("a merge result");
    assert!(!merged.deleted_source);
    assert!(bytes(&fs, TURTLE).is_some(), "the source stays");
    assert!(merged.target_page.content.contains("żółw pływa"));

    assert_eq!(favorites(&mut shell), vec![TURTLE.to_string()]);
    let after = tabs(&mut shell);
    assert_eq!(page_tabs(&after, TURTLE), vec![turtle_tab.clone()]);
    assert!(page_tabs(&after, TARGET).is_empty());
    assert_eq!(after.active_tab_id, turtle_tab);
    assert_eq!(after, opened);
}

#[test]
fn malformed_merges_fail_cleanly_and_change_nothing() {
    let (fs, mut shell) = turtle_notebook();
    toggle_favorite(&mut shell, TURTLE);
    open_tab(&mut shell, TURTLE);
    let before = snapshot(&mut shell, &fs, &[TURTLE, TARGET, "Inna — źdźbło.md"]);

    let itself = merge_error(&mut shell, TURTLE, TURTLE);
    assert_eq!(itself.code, "invalid_params", "{itself:?}");
    let empty = merge_error(&mut shell, "", TARGET);
    assert_eq!(empty.code, "invalid_params", "{empty:?}");
    let no_source = merge_error(&mut shell, "Brak — źródła.md", TARGET);
    assert_eq!(no_source.code, "not_found", "{no_source:?}");
    let no_target = merge_error(&mut shell, TURTLE, "Brak — celu.md");
    assert_eq!(no_target.code, "not_found", "{no_target:?}");

    assert_unchanged(&mut shell, &fs, &before);
}
