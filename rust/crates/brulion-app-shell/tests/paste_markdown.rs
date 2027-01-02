//! `editor.command` `pasteMarkdown`: converted Markdown pasted into a block being edited. One
//! list item brings its text ("- - a" never happens), several blocks become blocks with their
//! nesting, the text after the caret moves to the last one, unclosed fences are closed, the paste
//! is one undo step, offsets are UTF-16, and a block changed meanwhile is not written over.

use std::sync::Arc;

use brulion_app_shell::{AppShell, EditorFocus, EditorStateResult, ShellConfig};
use brulion_host::testing::FixedClock;
use brulion_vault::MemFs;
use serde_json::{Value, json};

fn shell_with(file: &str, content: &str) -> (AppShell, MemFs) {
    let fs = MemFs::new();
    fs.mkdir_p("/vault");
    fs.write_file(&format!("/vault/{file}"), content.as_bytes(), None);
    let dt = jiff::civil::date(2026, 12, 21).at(9, 0, 0, 0);
    let shell = AppShell::new(
        Arc::new(fs.clone()),
        Arc::new(FixedClock::new(dt, 1_797_843_600_000)),
        ShellConfig {
            vault_path: Some("/vault".to_string()),
            ..ShellConfig::default()
        },
    );
    (shell, fs)
}

fn open(shell: &mut AppShell, page: &str) -> EditorStateResult {
    serde_json::from_value(
        shell
            .handle_rpc("editor.open", json!({ "pageId": page }))
            .unwrap(),
    )
    .unwrap()
}

fn command(shell: &mut AppShell, page: &str, command: Value) -> EditorStateResult {
    serde_json::from_value(
        shell
            .handle_rpc(
                "editor.command",
                json!({ "pageId": page, "command": command }),
            )
            .unwrap(),
    )
    .unwrap()
}

fn paste(
    shell: &mut AppShell,
    page: &str,
    block_id: &str,
    text: &str,
    range: (usize, usize),
    markdown: &str,
) -> EditorStateResult {
    command(
        shell,
        page,
        json!({
            "type": "pasteMarkdown",
            "blockId": block_id,
            "text": text,
            "from": range.0,
            "to": range.1,
            "markdown": markdown,
        }),
    )
}

fn read(fs: &MemFs, file: &str) -> String {
    String::from_utf8(fs.file(&format!("/vault/{file}")).unwrap()).unwrap()
}

fn utf16(s: &str) -> usize {
    s.encode_utf16().count()
}

/// The block the result focuses and its text.
fn focused(state: &EditorStateResult) -> (String, usize) {
    let EditorFocus { block_id, offset } = state.focus.clone().expect("a focus");
    let block = state
        .blocks
        .iter()
        .find(|b| b.id == block_id)
        .expect("the focused block is listed");
    (block.text.clone(), offset)
}

#[test]
fn a_web_list_pasted_into_an_empty_outline_item_becomes_items_not_a_nested_double_marker() {
    let (mut shell, fs) = shell_with("Plan.md", "- Pierwszy punkt\n- \n");
    let state = open(&mut shell, "Plan.md");
    let empty = state.blocks[1].id.clone();
    let after = paste(
        &mut shell,
        "Plan.md",
        &empty,
        "",
        (0, 0),
        "- [Zażółć](https://example.pl)\n- gęślą **jaźń**",
    );
    assert_eq!(
        read(&fs, "Plan.md"),
        "- Pierwszy punkt\n- [Zażółć](https://example.pl)\n- gęślą **jaźń**\n"
    );
    assert!(!after.source.contains("- - "));
    assert_eq!(
        focused(&after),
        ("gęślą **jaźń**".to_string(), utf16("gęślą **jaźń**"))
    );
    // One undo step takes the whole paste back.
    let undone = command(&mut shell, "Plan.md", json!({ "type": "undo" }));
    assert_eq!(undone.source, "- Pierwszy punkt\n- \n");
}

#[test]
fn one_list_item_pasted_inside_text_brings_its_text_only() {
    let (mut shell, fs) = shell_with("Plan.md", "- Drugi punkt\n");
    let id = open(&mut shell, "Plan.md").blocks[0].id.clone();
    let after = paste(
        &mut shell,
        "Plan.md",
        &id,
        "Drugi punkt",
        (6, 6),
        "- **ważny** ",
    );
    assert_eq!(read(&fs, "Plan.md"), "- Drugi **ważny** punkt\n");
    assert_eq!(
        focused(&after),
        (
            "Drugi **ważny** punkt".to_string(),
            utf16("Drugi **ważny** ")
        )
    );
}

#[test]
fn one_list_item_into_an_empty_item_is_its_text() {
    let (mut shell, fs) = shell_with("Plan.md", "- a\n- \n");
    let id = open(&mut shell, "Plan.md").blocks[1].id.clone();
    paste(&mut shell, "Plan.md", &id, "", (0, 0), "- źdźbło");
    assert_eq!(read(&fs, "Plan.md"), "- a\n- źdźbło\n");
}

#[test]
fn a_task_pasted_over_a_whole_item_makes_it_that_task() {
    let (mut shell, fs) = shell_with("Plan.md", "- stary tekst\n");
    let id = open(&mut shell, "Plan.md").blocks[0].id.clone();
    let after = paste(
        &mut shell,
        "Plan.md",
        &id,
        "stary tekst",
        (0, utf16("stary tekst")),
        "- [ ] zadzwoń do Łucji",
    );
    assert_eq!(read(&fs, "Plan.md"), "- [ ] zadzwoń do Łucji\n");
    assert_eq!(
        focused(&after),
        ("zadzwoń do Łucji".to_string(), utf16("zadzwoń do Łucji"))
    );
}

#[test]
fn a_list_item_pasted_over_a_whole_paragraph_turns_it_into_that_item() {
    let (mut shell, fs) = shell_with("Dok.md", "Akapit pierwszy\n\nAkapit drugi\n");
    let state = open(&mut shell, "Dok.md");
    let id = state.blocks[1].id.clone();
    paste(
        &mut shell,
        "Dok.md",
        &id,
        "Akapit drugi",
        (0, utf16("Akapit drugi")),
        "- jeden",
    );
    assert_eq!(read(&fs, "Dok.md"), "Akapit pierwszy\n\n- jeden\n");
}

#[test]
fn a_list_pasted_into_an_empty_paragraph_makes_it_the_first_item() {
    let (mut shell, fs) = shell_with("Dok.md", "Wstęp\n\n");
    let state = open(&mut shell, "Dok.md");
    let id = state.blocks[0].id.clone();
    // The paragraph's text is cleared in the draft, then the list goes in.
    paste(&mut shell, "Dok.md", &id, "", (0, 0), "- ą\n- ę");
    let source = read(&fs, "Dok.md");
    assert!(source.starts_with("- ą\n- ę\n"), "{source:?}");
}

#[test]
fn several_blocks_keep_their_nesting_and_the_text_after_the_caret_moves_to_the_last() {
    let (mut shell, fs) = shell_with("Plan.md", "- Pierwszy punkt\n- Drugi\n");
    let id = open(&mut shell, "Plan.md").blocks[0].id.clone();
    let after = paste(
        &mut shell,
        "Plan.md",
        &id,
        "Pierwszy punkt",
        (9, 9),
        "- ą\n- ę\n  - ł",
    );
    assert_eq!(
        read(&fs, "Plan.md"),
        "- Pierwszy ą\n- ę\n\t- łpunkt\n- Drugi\n"
    );
    // The caret goes before the moved text.
    assert_eq!(focused(&after), ("łpunkt".to_string(), 1));
}

#[test]
fn a_selection_is_replaced() {
    let (mut shell, fs) = shell_with("Plan.md", "- usuń TO zostaw\n");
    let id = open(&mut shell, "Plan.md").blocks[0].id.clone();
    paste(
        &mut shell,
        "Plan.md",
        &id,
        "usuń TO zostaw",
        (5, 7),
        "- *żółw*\n- gęś",
    );
    assert_eq!(read(&fs, "Plan.md"), "- usuń *żółw*\n- gęś zostaw\n");
}

#[test]
fn an_unclosed_fence_is_closed_and_text_after_code_gets_a_block_of_its_own() {
    let (mut shell, fs) = shell_with("Plan.md", "- Drugi punkt\n");
    let id = open(&mut shell, "Plan.md").blocks[0].id.clone();
    let after = paste(
        &mut shell,
        "Plan.md",
        &id,
        "Drugi punkt",
        (6, 6),
        "tekst\n\n```rust\nfn żółw() {}",
    );
    let source = read(&fs, "Plan.md");
    assert!(source.starts_with("- Drugi tekst\n"), "{source:?}");
    assert!(source.contains("```rust\n"), "{source:?}");
    assert!(source.contains("fn żółw() {}\n"), "{source:?}");
    assert_eq!(source.matches("```").count(), 2, "{source:?}");
    assert!(source.ends_with("- punkt\n"), "{source:?}");
    assert_eq!(focused(&after), ("punkt".to_string(), 0));
}

#[test]
fn offsets_are_utf16_code_units() {
    let (mut shell, fs) = shell_with("Plan.md", "- żółw 😀 koniec\n");
    let id = open(&mut shell, "Plan.md").blocks[0].id.clone();
    let text = "żółw 😀 koniec";
    let at = utf16("żółw 😀 ");
    assert_eq!(at, 8);
    let after = paste(&mut shell, "Plan.md", &id, text, (at, at), "- **gruby** ");
    assert_eq!(read(&fs, "Plan.md"), "- żółw 😀 **gruby** koniec\n");
    assert_eq!(
        focused(&after),
        (
            "żółw 😀 **gruby** koniec".to_string(),
            utf16("żółw 😀 **gruby** ")
        )
    );
}

#[test]
fn the_draft_typed_before_the_paste_is_saved_with_it() {
    let (mut shell, fs) = shell_with("Plan.md", "- stare\n");
    let id = open(&mut shell, "Plan.md").blocks[0].id.clone();
    paste(
        &mut shell,
        "Plan.md",
        &id,
        "nowe: ",
        (utf16("nowe: "), utf16("nowe: ")),
        "- [link](https://example.pl)\n- dalej",
    );
    assert_eq!(
        read(&fs, "Plan.md"),
        "- nowe: [link](https://example.pl)\n- dalej\n"
    );
}

#[test]
fn a_task_keeps_its_marker_when_a_list_is_pasted_after_its_text() {
    let (mut shell, fs) = shell_with("Plan.md", "- [ ] zadanie\n");
    let state = open(&mut shell, "Plan.md");
    let id = state.blocks[0].id.clone();
    assert_eq!(state.blocks[0].text, "zadanie");
    paste(&mut shell, "Plan.md", &id, "zadanie", (7, 7), "- ą\n- ę");
    assert_eq!(read(&fs, "Plan.md"), "- [ ] zadanieą\n- ę\n");
}

#[test]
fn a_block_changed_meanwhile_is_kept_and_the_paste_goes_below_it() {
    let (mut shell, fs) = shell_with("Plan.md", "- Pierwszy\n");
    let id = open(&mut shell, "Plan.md").blocks[0].id.clone();
    // Another program rewrites the block while it is being edited.
    fs.write_file("/vault/Plan.md", b"- Pierwszy (z synchronizacji)\n", None);
    let after = command(
        &mut shell,
        "Plan.md",
        json!({
            "type": "pasteMarkdown",
            "blockId": id,
            "baseText": "Pierwszy",
            "text": "Pierwszy i mój",
            "from": 14,
            "to": 14,
            "markdown": "- ą\n- ę",
        }),
    );
    assert_eq!(
        read(&fs, "Plan.md"),
        "- Pierwszy (z synchronizacji)\n- Pierwszy i móją\n- ę\n"
    );
    assert!(after.draft_kept_as.is_some());
    assert_eq!(focused(&after), ("ę".to_string(), 1));
}

#[test]
fn an_unknown_block_is_not_found() {
    let (mut shell, _fs) = shell_with("Plan.md", "- a\n");
    open(&mut shell, "Plan.md");
    let err = shell
        .handle_rpc(
            "editor.command",
            json!({
                "pageId": "Plan.md",
                "command": {
                    "type": "pasteMarkdown",
                    "blockId": "blk-999999",
                    "text": "",
                    "from": 0,
                    "to": 0,
                    "markdown": "- a",
                },
            }),
        )
        .expect_err("no such block");
    assert_eq!(err.code, "not_found");
}

#[test]
fn offsets_past_the_end_and_inside_a_surrogate_pair_are_clamped_not_panicking() {
    let (mut shell, fs) = shell_with("Plan.md", "- a😀\n");
    let id = open(&mut shell, "Plan.md").blocks[0].id.clone();
    paste(&mut shell, "Plan.md", &id, "a😀", (2, 99), "- b");
    let source = read(&fs, "Plan.md");
    assert!(source.starts_with("- a"), "{source:?}");
    assert!(source.contains('b'), "{source:?}");
    assert!(std::str::from_utf8(source.as_bytes()).is_ok());
}

/// The add-a-block row's path: an empty block is appended (`appendBlock` with no text) and the
/// paste goes into it — in an outline and in a document.
#[test]
fn a_list_pasted_into_an_appended_empty_block_becomes_blocks() {
    for (file, content, expected) in [
        (
            "Plan.md",
            "- Pierwszy\n",
            "- Pierwszy\n- [Zażółć](https://example.pl)\n- gęślą\n",
        ),
        (
            "Dok.md",
            "Wstęp akapitu.\n",
            "Wstęp akapitu.\n\n- [Zażółć](https://example.pl)\n- gęślą\n",
        ),
    ] {
        let (mut shell, fs) = shell_with(file, content);
        let before = open(&mut shell, file).blocks.len();
        let appended = command(
            &mut shell,
            file,
            json!({ "type": "appendBlock", "text": "" }),
        );
        assert_eq!(
            appended.blocks.len(),
            before + 1,
            "{file}: {:?}",
            appended.source
        );
        let id = appended.blocks.last().unwrap().id.clone();
        paste(
            &mut shell,
            file,
            &id,
            "",
            (0, 0),
            "- [Zażółć](https://example.pl)\n- gęślą",
        );
        assert_eq!(read(&fs, file), expected, "{file}");
    }
}

// ── Plain text on the clipboard (no `text/html`): a terminal, an editor, Source mode, Ctrl+Shift+V.
// The outliner sends it through the same command as converted HTML (`readPlainBlockPaste`), so
// these are the rules for what such a paste does; the web tests check that the outliner asks.

/// The `- Element pierwszy` list of the QA report, in the shapes a clipboard brings it.
const QA_LIST: &str = "- Element pierwszy\n  - Element zagnieżdżony żółw\n- Element trzeci";

fn paste_into_empty_item(markdown: &str) -> String {
    let (mut shell, fs) = shell_with("Plan.md", "- Pierwszy punkt\n- \n");
    let empty = open(&mut shell, "Plan.md").blocks[1].id.clone();
    paste(&mut shell, "Plan.md", &empty, "", (0, 0), markdown);
    read(&fs, "Plan.md")
}

#[test]
fn a_plain_text_markdown_list_with_nesting_keeps_its_shape_in_an_empty_item() {
    let source = paste_into_empty_item(QA_LIST);
    assert_eq!(
        source,
        "- Pierwszy punkt\n- Element pierwszy\n\t- Element zagnieżdżony żółw\n- Element trzeci\n"
    );
    assert!(!source.contains("- - "), "{source:?}");
}

#[test]
fn a_plain_text_list_reads_back_as_it_was_shown() {
    // What the file holds must open as the same blocks that were on screen.
    let (mut shell, fs) = shell_with("Plan.md", "- Pierwszy punkt\n- \n");
    let state = open(&mut shell, "Plan.md");
    let empty = state.blocks[1].id.clone();
    let shown = paste(&mut shell, "Plan.md", &empty, "", (0, 0), QA_LIST);
    let shown: Vec<(String, u32)> = shown
        .blocks
        .iter()
        .map(|b| (b.text.clone(), b.indent))
        .collect();
    let (mut again, _) = shell_with("Plan.md", &read(&fs, "Plan.md"));
    let reread: Vec<(String, u32)> = open(&mut again, "Plan.md")
        .blocks
        .iter()
        .map(|b| (b.text.clone(), b.indent))
        .collect();
    assert_eq!(shown, reread);
}

#[test]
fn tabs_crlf_and_a_trailing_newline_paste_like_the_plain_list() {
    let expected = paste_into_empty_item(QA_LIST);
    for variant in [
        "- Element pierwszy\n\t- Element zagnieżdżony żółw\n- Element trzeci",
        "- Element pierwszy\r\n  - Element zagnieżdżony żółw\r\n- Element trzeci\r\n",
        "- Element pierwszy\n  - Element zagnieżdżony żółw\n- Element trzeci\n",
    ] {
        assert_eq!(paste_into_empty_item(variant), expected, "{variant:?}");
    }
}

#[test]
fn numbered_and_task_lists_keep_their_markers() {
    let numbered = paste_into_empty_item("1. Raz\n2. Dwa\n   - zagnieżdżone");
    assert!(
        numbered.contains("Raz") && numbered.contains("Dwa"),
        "{numbered:?}"
    );
    assert!(!numbered.contains("- 1."), "{numbered:?}");
    assert!(!numbered.contains("- - "), "{numbered:?}");

    let tasks = paste_into_empty_item("- [ ] kupić mleko\n- [x] zażółć gęślą");
    assert_eq!(
        tasks,
        "- Pierwszy punkt\n- [ ] kupić mleko\n- [x] zażółć gęślą\n"
    );
}

#[test]
fn several_paragraphs_become_blocks_and_a_poem_without_blank_lines_stays_one_block() {
    let paragraphs = paste_into_empty_item("Pierwszy akapit.\n\nDrugi akapit.");
    assert!(
        paragraphs.contains("Pierwszy akapit.") && paragraphs.contains("Drugi akapit."),
        "{paragraphs:?}"
    );
    // A log or a poem: lines with no blank between them are one paragraph, kept as typed.
    let log = paste_into_empty_item("Raz, dwa\ntrzy, cztery\npięć");
    assert_eq!(
        log,
        "- Pierwszy punkt\n- Raz, dwa\n  trzy, cztery\n  pięć\n"
    );
}

#[test]
fn one_line_that_starts_with_a_dash_brings_its_text_not_its_marker() {
    assert_eq!(
        paste_into_empty_item("- Wiersz ze strzałką"),
        "- Pierwszy punkt\n- Wiersz ze strzałką\n"
    );
}

#[test]
fn a_list_pasted_into_a_nested_item_nests_under_it() {
    let (mut shell, fs) = shell_with("Plan.md", "- Rodzic\n  - Dziecko\n");
    let child = open(&mut shell, "Plan.md").blocks[1].id.clone();
    paste(
        &mut shell,
        "Plan.md",
        &child,
        "Dziecko",
        (7, 7),
        "- ą\n  - ę\n- ł",
    );
    let source = read(&fs, "Plan.md");
    assert!(!source.contains("- - "), "{source:?}");
    let (mut again, _) = shell_with("Plan.md", &source);
    let depths: Vec<(String, u32)> = open(&mut again, "Plan.md")
        .blocks
        .iter()
        .map(|b| (b.text.clone(), b.indent))
        .collect();
    assert_eq!(
        depths,
        vec![
            ("Rodzic".to_string(), 0),
            ("Dzieckoą".to_string(), 1),
            ("ę".to_string(), 2),
            ("ł".to_string(), 1),
        ]
    );
}

#[test]
fn a_fenced_code_block_pasted_into_an_empty_item_stays_one_code_block() {
    let source = paste_into_empty_item("```rust\nfn main() {}\n```");
    assert!(
        source.contains("```rust\n") && source.contains("fn main() {}"),
        "{source:?}"
    );
    assert!(!source.contains("- - "), "{source:?}");
}

/// `pasteMarkdown` with the clipboard's own text (`plain`).
fn paste_plain(
    shell: &mut AppShell,
    page: &str,
    block_id: &str,
    text: &str,
    range: (usize, usize),
    markdown: &str,
) -> EditorStateResult {
    command(
        shell,
        page,
        json!({
            "type": "pasteMarkdown",
            "blockId": block_id,
            "text": text,
            "from": range.0,
            "to": range.1,
            "markdown": markdown,
            "plain": true,
        }),
    )
}

#[test]
fn a_plain_dash_behind_text_stays_a_dash_and_properties_in_the_middle_do_not_split_the_block() {
    // "- 5 degrees" from the clipboard's text is a list item only where the block starts.
    let (mut shell, fs) = shell_with("Plan.md", "- Temp: \n");
    let id = open(&mut shell, "Plan.md").blocks[0].id.clone();
    paste_plain(&mut shell, "Plan.md", &id, "Temp: ", (6, 6), "- 5 degrees");
    assert_eq!(read(&fs, "Plan.md"), "- Temp: - 5 degrees\n");

    // At the start of an empty item the marker still goes.
    let (mut shell, fs) = shell_with("Plan.md", "- \n");
    let id = open(&mut shell, "Plan.md").blocks[0].id.clone();
    paste_plain(&mut shell, "Plan.md", &id, "", (0, 0), "- 5 stopni");
    assert_eq!(read(&fs, "Plan.md"), "- 5 stopni\n");

    // Converted HTML keeps its rule: one item brings its text, also behind other text.
    let (mut shell, fs) = shell_with("Plan.md", "- Temp: \n");
    let id = open(&mut shell, "Plan.md").blocks[0].id.clone();
    paste(&mut shell, "Plan.md", &id, "Temp: ", (6, 6), "- 5 stopni");
    assert_eq!(read(&fs, "Plan.md"), "- Temp: 5 stopni\n");

    // Lines `key:: value` pasted into the middle of a block stay in it.
    let (mut shell, fs) = shell_with("Plan.md", "- Przed i po\n");
    let id = open(&mut shell, "Plan.md").blocks[0].id.clone();
    paste_plain(
        &mut shell,
        "Plan.md",
        &id,
        "Przed i po",
        (6, 6),
        "klucz:: wartość\ninny:: żółw",
    );
    assert_eq!(
        read(&fs, "Plan.md"),
        "- Przed klucz:: wartość\n  inny:: żółwi po\n"
    );
}

#[test]
fn a_list_pasted_with_the_row_paste_of_an_appended_block_is_one_undo_step() {
    let (mut shell, fs) = shell_with("Plan.md", "- Pierwszy\n");
    let before = read(&fs, "Plan.md");
    let after = command(
        &mut shell,
        "Plan.md",
        json!({ "type": "appendBlock", "text": "", "paste": { "markdown": "- ą\n  - ę\n- ł", "at": 0, "plain": true } }),
    );
    assert_eq!(read(&fs, "Plan.md"), "- Pierwszy\n- ą\n\t- ę\n- ł\n");
    assert_eq!(focused(&after), ("ł".to_string(), 1));
    let undone = command(&mut shell, "Plan.md", json!({ "type": "undo" }));
    assert_eq!(undone.source, before, "one undo took it all back");
    // After a given block (a zoomed outline's row), the same.
    let (mut shell, fs) = shell_with("Plan.md", "- Pierwszy\n- Drugi\n");
    let first = open(&mut shell, "Plan.md").blocks[0].id.clone();
    command(
        &mut shell,
        "Plan.md",
        json!({ "type": "insertBlockAfter", "afterBlockId": first, "text": "żółw ", "indent": 0,
                 "paste": { "markdown": "- ą\n- ę", "at": 5 } }),
    );
    assert_eq!(read(&fs, "Plan.md"), "- Pierwszy\n- żółw ą\n- ę\n- Drugi\n");
    let undone = command(&mut shell, "Plan.md", json!({ "type": "undo" }));
    assert_eq!(undone.source, "- Pierwszy\n- Drugi\n");
}

/// The add-a-block row was saved while it stayed open (the app left with Home): the block with the
/// paste takes the place of the one it was saved as.
#[test]
fn a_paste_into_a_row_that_was_saved_replaces_its_block_in_one_undo_step() {
    let note = "- Pierwszy\n- Drugi\n";
    for (after, saved, pasted) in [
        (
            None,
            "- Pierwszy\n- Drugi\n- żółw\n",
            "- Pierwszy\n- Drugi\n- żółw: ą\n- ę\n",
        ),
        (
            Some(0_usize),
            "- Pierwszy\n- żółw\n- Drugi\n",
            "- Pierwszy\n- żółw: ą\n- ę\n- Drugi\n",
        ),
    ] {
        let (mut shell, fs) = shell_with("Plan.md", note);
        let blocks = open(&mut shell, "Plan.md").blocks;
        let row = |text: &str| match after {
            None => json!({ "type": "appendBlock", "text": text, "indent": 0 }),
            Some(at) => json!({
                "type": "insertBlockAfter", "afterBlockId": blocks[at].id, "text": text, "indent": 0,
            }),
        };
        let kept = command(&mut shell, "Plan.md", row("żółw"));
        assert_eq!(read(&fs, "Plan.md"), saved);
        let old = kept.focus.expect("the row's block").block_id;
        let mut pasting = row("żółw: ");
        pasting["paste"] = json!({ "markdown": "- ą\n- ę", "at": 6 });
        pasting["insteadOf"] = json!({ "blockId": old, "reads": "żółw" });
        let made = command(&mut shell, "Plan.md", pasting);
        assert_eq!(read(&fs, "Plan.md"), pasted);
        assert_eq!(focused(&made), ("ę".to_string(), 1));
        let undone = command(&mut shell, "Plan.md", json!({ "type": "undo" }));
        assert_eq!(undone.source, saved, "one undo brings the row's block back");
        let undone = command(&mut shell, "Plan.md", json!({ "type": "undo" }));
        assert_eq!(undone.source, note);
    }
}

#[test]
fn archived_x_blockquote_with_photo_splits_into_x_embed_and_image_blocks_and_reloads() {
    let (mut shell, fs) = shell_with(
        "Post.md",
        "![](https://x.com/TheEllenShow/status/440322224407314432)\n",
    );
    let opened = open(&mut shell, "Post.md");
    let id = opened.blocks[0].id.clone();
    let bq = concat!(
        r#"<blockquote class="twitter-tweet">"#,
        r#"<p lang="en" dir="ltr">If only Bradley&#39;s arm was longer. Best photo ever.</p>"#,
        r#"&mdash; The Ellen Show (@TheEllenShow) "#,
        r#"<a href="https://x.com/TheEllenShow/status/440322224407314432">March 3, 2014</a>"#,
        r#"</blockquote>"#,
    );
    let md = format!("{bq}\n\n![[assets/BhxWutnCEAAtEQ6.jpg]]");

    let after = command(
        &mut shell,
        "Post.md",
        json!({
            "type": "pasteMarkdown",
            "blockId": id,
            "text": "",
            "from": 0,
            "to": 0,
            "markdown": md,
            "plain": true,
        }),
    );

    assert_eq!(after.blocks.len(), 2, "blocks: {:?}", after.blocks);
    assert_eq!(after.blocks[0].text, bq);
    assert_eq!(after.blocks[1].text, "![[assets/BhxWutnCEAAtEQ6.jpg]]");

    let disk = read(&fs, "Post.md");
    assert!(disk.contains(bq), "disk missing blockquote: {disk}");
    assert!(
        disk.contains("![[assets/BhxWutnCEAAtEQ6.jpg]]"),
        "disk missing photo embed: {disk}"
    );

    let rich = shell
        .handle_rpc("page.richBlocks", json!({ "pageId": "Post.md" }))
        .expect("page.richBlocks");
    let x_embeds = rich["xEmbeds"].as_array().expect("xEmbeds array");
    assert_eq!(x_embeds.len(), 1, "rich: {rich}");
    assert_eq!(x_embeds[0]["statusId"], "440322224407314432");
    assert_eq!(x_embeds[0]["authorHandle"], "TheEllenShow");

    // Reload from disk and verify both blocks survive cleanly.
    let reloaded = open(&mut shell, "Post.md");
    assert_eq!(reloaded.blocks.len(), 2);
    assert_eq!(reloaded.blocks[0].text, bq);
    assert_eq!(reloaded.blocks[1].text, "![[assets/BhxWutnCEAAtEQ6.jpg]]");
}
