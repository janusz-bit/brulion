//! Note modes in the block editor (`tests/app/editor/tst_editor_notemode.cpp`, docs/UI.md "Note
//! modes"): the controller's mode resolved at load (frontmatter key, journal / page defaults,
//! content), kept while the page is open, `set_mode` writing only the `brulion:` key (one undo step,
//! saved), the document mode's commands (Enter and Backspace leave lists, Tab only in lists,
//! paragraphs as new blocks, no zoom / folding) and the model's roles for it (`list_marker`,
//! `prev_kind`, `note_mode_only`, `visible_count`).
//!
//! Caret positions of the C++ rows are UTF-16; here they are byte offsets ([`at`] converts them
//! where the text before the caret is not ASCII). `QAbstractItemModelTester` has no counterpart.

mod common;

use std::rc::Rc;

use brulion_app_editor::controller::{ControllerEvent, PageController};
use brulion_app_editor::fake_host::FakeEditorHost;
use brulion_app_editor::host::EditorHost;
use brulion_app_editor::model::ModelEvent;
use brulion_markdown::{BlockDocument, NoteMode};
use common::PageFixture as Fixture;

const PAGE: &str = "Notatki/Strona.md";
const NOW: &str = "2026-10-15 10:00";
const DOC_KEY: &str = "---\nbrulion: document\n---\n";

/// A controller on `content` in a vault whose new pages are `page_mode`.
fn fixture_at(content: &str, page_mode: &str, path: &str) -> Fixture {
    Fixture::with(path, content, NOW, |host, _| host.set_page_mode(page_mode))
}

fn fixture(content: &str) -> Fixture {
    fixture_at(content, "outline", PAGE)
}

fn fixture_mode(content: &str, page_mode: &str) -> Fixture {
    fixture_at(content, page_mode, PAGE)
}

fn doc(rest: &str) -> String {
    format!("{DOC_KEY}{rest}")
}

/// The byte offset of the C++ row's UTF-16 position `utf16` in `text`.
fn at(text: &str, utf16: usize) -> isize {
    brulion_text_offsets::utf8_offset(text, utf16) as isize
}

fn kind(f: &Fixture, row: usize) -> &'static str {
    f.row(row).kind
}

fn edit(f: &Fixture, row: usize) -> String {
    f.row(row).edit_text
}

fn visible(f: &Fixture) -> Vec<bool> {
    (0..f.count()).map(|r| f.row(r).visible).collect()
}

fn mode_changes(f: &mut Fixture) -> usize {
    f.count_events(|e| *e == ControllerEvent::ModeChanged)
}

// --- resolution ------------------------------------------------------------------------------------

#[test]
fn resolution() {
    let rows: [(&str, &str, &str, &str, &str, &str); 9] = [
        (
            "key wins over bullets",
            "---\nbrulion: document\n---\n- a\n- b\n- c\n",
            "outline",
            PAGE,
            "document",
            "frontmatter",
        ),
        (
            "quoted, upper case key value",
            "---\ntags: [x]\nbrulion: \"OUTLINE\"\n---\nAkapit\n\nDrugi\n",
            "document",
            PAGE,
            "outline",
            "frontmatter",
        ),
        (
            "logseq page",
            "- Zażółć\n- gęślą\n\t- jaźń\n",
            "document",
            PAGE,
            "outline",
            "heuristic",
        ),
        (
            "obsidian note",
            "# Notatka\n\nAkapit pierwszy.\n\nAkapit drugi.\n",
            "outline",
            PAGE,
            "document",
            "heuristic",
        ),
        (
            "empty page, document default",
            "",
            "document",
            PAGE,
            "document",
            "default",
        ),
        (
            "one block, outline default",
            "Tylko jedno zdanie.\n",
            "outline",
            PAGE,
            "outline",
            "default",
        ),
        (
            "invalid key value is ignored",
            "---\nbrulion: kanban\n---\n# A\n\nB\n",
            "outline",
            PAGE,
            "document",
            "heuristic",
        ),
        (
            "journal",
            "Akapit dziennika.\n\nI drugi.\n",
            "document",
            "journals/2026-10-15.md",
            "outline",
            "journal",
        ),
        (
            "journal with a key",
            "---\nbrulion: document\n---\n- a\n",
            "outline",
            "journals/2026-10-15.md",
            "document",
            "frontmatter",
        ),
    ];
    for (name, content, page_mode, path, mode, source) in rows {
        let f = fixture_at(content, page_mode, path);
        assert_eq!(f.page.mode(), mode, "{name}");
        assert_eq!(f.page.mode_source(), source, "{name}");
        assert_eq!(f.page.document_mode(), mode == "document", "{name}");
        assert_eq!(f.text(), content, "{name}"); // resolving never touches the text
        assert!(!f.page.dirty(), "{name}");
    }
}

#[test]
fn mode_stays_while_the_content_changes() {
    // A new page in the document default: writing a list does not turn it into an outline while
    // it is open; reopened, the content decides.
    let mut f = fixture_mode("", "document");
    assert_eq!(f.page.mode(), "document");
    let row = f.page.append_empty_block();
    f.page.set_edit_text(row, "- pierwszy", 10);
    f.page.split(row, 9);
    f.page.set_edit_text(row + 1, "drugi", 5);
    f.page.split(row + 1, 5);
    f.page.set_edit_text(row + 2, "trzeci", 6);
    assert_eq!(f.text(), "- pierwszy\n- drugi\n- trzeci\n");
    assert_eq!(f.page.mode(), "document");
    assert_eq!(mode_changes(&mut f), 0);
    f.page.load();
    assert_eq!(f.page.mode(), "outline");
    assert_eq!(f.page.mode_source(), "heuristic");
}

#[test]
fn config_change_is_followed_on_refresh() {
    let mut f = fixture_mode("Jedno zdanie.\n", "outline");
    assert_eq!(f.page.mode(), "outline");
    f.host.set_page_mode("document");
    assert_eq!(f.page.mode(), "outline"); // until refreshed (the shell does it on configChanged)
    f.page.refresh_mode();
    assert_eq!(f.page.mode(), "document");
    assert_eq!(f.page.mode_source(), "default");
    // An explicit key is not affected by the vault's defaults.
    let mut explicit_mode = fixture_mode(&doc("Jedno zdanie.\n"), "document");
    explicit_mode.host.set_page_mode("outline");
    explicit_mode.page.refresh_mode();
    assert_eq!(explicit_mode.page.mode(), "document");
}

#[test]
fn config_changes_never_look_at_the_content_again() {
    // Only a mode that came from the notebook's defaults follows them; the content written since
    // opening never flips the page.
    let mut f = fixture_mode("Akapit pierwszy.\n\nAkapit drugi.\n", "outline");
    assert_eq!(f.page.mode_source(), "heuristic");
    assert_eq!(f.page.mode(), "document");
    f.page.insert_markdown(1, "- a\n- b\n- c\n- d\n- e\n- f\n");
    assert_eq!(
        brulion_markdown::heuristic_note_mode(&f.text()),
        Some(NoteMode::Outline)
    );
    f.page.refresh_mode();
    assert_eq!(f.page.mode(), "document");
    f.host.set_page_mode("document");
    f.page.refresh_mode();
    assert_eq!(f.page.mode(), "document");
    assert_eq!(f.page.mode_source(), "heuristic");

    // A page the content did not decide: the default, also after a list was written into it.
    let mut g = fixture_mode("", "document");
    let row = g.page.append_empty_block();
    g.page.insert_markdown(row, "- jeden\n- dwa\n- trzy\n");
    assert_eq!(
        brulion_markdown::heuristic_note_mode(&g.text()),
        Some(NoteMode::Outline)
    );
    g.page.refresh_mode(); // e.g. weekStartsOn changed: nothing to follow
    assert_eq!(g.page.mode(), "document");
    assert_eq!(g.page.mode_source(), "default");
    g.host.set_page_mode("outline");
    g.page.refresh_mode();
    assert_eq!(g.page.mode(), "outline");
    g.host.set_page_mode("document");
    g.page.refresh_mode();
    assert_eq!(g.page.mode(), "document");
    assert_eq!(g.page.mode_source(), "default");
}

#[test]
fn undo_of_a_switch_restores_the_mode_of_the_session() {
    // Opened as a document (the default), a list written into it, switched to an outline: undo
    // gives back the document the page was — not what the content would say now.
    let mut f = fixture_mode("Wstęp.\n", "document");
    assert_eq!(f.page.mode(), "document");
    f.page
        .insert_markdown(0, "- jabłka\n- gruszki\n- śliwki\n- wiśnie\n");
    assert_eq!(f.page.mode(), "document");
    let written = f.text();
    assert!(f.page.set_mode("outline"));
    assert_eq!(f.page.mode(), "outline");
    f.page.undo();
    assert_eq!(f.text(), written);
    assert_eq!(f.page.mode(), "document");
    assert_eq!(f.page.mode_source(), "default");
    f.page.redo();
    assert_eq!(f.page.mode(), "outline");
    // Another device removing the key again: the same.
    f.external_write(&written);
    assert_eq!(f.text(), written);
    assert_eq!(f.page.mode(), "document");
    // Reopened, the content decides.
    f.page.load();
    assert_eq!(f.page.mode(), "outline");
    assert_eq!(f.page.mode_source(), "heuristic");
}

// --- switching ---------------------------------------------------------------------------------------

#[test]
fn set_mode_writes_only_the_key() {
    for (name, content, mode) in [
        ("no frontmatter", "- a\n- b\n", "document"),
        (
            "frontmatter, crlf",
            "---\r\ntytuł: Zażółć gęślą\r\ntags: [a, b]\r\n---\r\n# Jaźń\r\n\r\nTreść\r\n",
            "outline",
        ),
        (
            "existing key",
            "---\nbrulion: outline\nautor: Łucja\n---\n- x\n",
            "document",
        ),
        (
            "bom, no final newline",
            "\u{FEFF}Akapit bez końca",
            "outline",
        ),
        ("empty page", "", "outline"),
    ] {
        let mut f = fixture(content);
        let wanted = brulion_markdown::parse_note_mode(mode);
        assert!(f.page.set_mode(mode), "{name}");
        assert_eq!(f.page.mode(), mode, "{name}");
        assert_eq!(f.page.mode_source(), "frontmatter", "{name}");
        let expected = brulion_markdown::set_note_mode_key(content, wanted);
        assert_eq!(f.text(), expected, "{name}");
        assert_eq!(f.file(), expected, "{name}"); // saved at once
        assert!(!f.page.dirty(), "{name}");
        // One undo step back to the original bytes (and the mode the page had).
        f.page.undo();
        assert_eq!(f.text(), content, "{name}");
        assert!(!f.page.can_undo(), "{name}");
        assert_eq!(
            brulion_markdown::frontmatter_note_mode(&f.text()),
            brulion_markdown::frontmatter_note_mode(content),
            "{name}"
        );
        f.page.redo();
        assert_eq!(f.text(), expected, "{name}");
        assert_eq!(f.page.mode(), mode, "{name}");
        // Switching back keeps the key (an explicit choice) and nothing else changes.
        let other = if mode == "document" {
            "outline"
        } else {
            "document"
        };
        assert!(f.page.toggle_mode(), "{name}");
        assert_eq!(f.page.mode(), other, "{name}");
        assert_eq!(
            f.text(),
            brulion_markdown::set_note_mode_key(content, brulion_markdown::parse_note_mode(other)),
            "{name}"
        );
    }
}

#[test]
fn set_mode_keeps_the_caret() {
    let mut f = fixture("- pierwszy\n- drugi ąę\n");
    f.page.start_editing(1, 3);
    assert!(f.page.set_mode("document"));
    assert_eq!(
        f.text(),
        "---\nbrulion: document\n---\n- pierwszy\n- drugi ąę\n"
    );
    // The new (hidden) frontmatter row is above: the edited block moved down a row.
    assert_eq!(f.page.editing_row(), 2);
    assert!(f.row(2).is_editing);
    assert_eq!(f.page.cursor_position(), 3);
    assert_eq!(edit(&f, 2), "drugi ąę");
    f.page.undo();
    assert_eq!(f.page.editing_row(), 1);
    assert_eq!(f.page.mode(), "outline");
}

#[test]
fn set_mode_refuses_unsafe_frontmatter() {
    // YAML the core cannot edit without touching other keys (it leaves such a note alone).
    let content = [
        "---\ntitle: \"Łódź\nbrulion: outline\n---\nTreść\n",
        "---\ntags: [a,\nbrulion: b]\n---\nTreść\n",
        "---\nto nie jest yaml\n---\nTreść\n",
        "---\n- a\n- b\n---\nTreść\n",
        "---\n\tbrulion: outline\nx:\t1\n---\n",
        "---\n  brulion: outline\n  title: Łódź\n---\nTreść\n",
    ]
    .into_iter()
    .find(|c| brulion_markdown::set_note_mode_key(c, Some(NoteMode::Document)) == *c)
    .expect("the core edits every sample of unsafe frontmatter");
    let mut f = fixture(content);
    assert!(!f.page.set_mode("document"));
    assert_eq!(f.text(), content);
    assert!(!f.page.dirty());
    assert!(!f.page.can_undo());
    assert_eq!(mode_changes(&mut f), 0);
    assert!(!f.page.set_mode("kanban"));
}

#[test]
fn set_mode_while_editing_the_frontmatter() {
    // The properties block is being edited (raw YAML in the inline editor) when the header's
    // toggle is used: the editor must get the new text, or its next keystroke writes the old key
    // back.
    let content = "---\nbrulion: outline\nautor: Łucja\n---\n- a\n- b\n";
    let mut f = fixture(content);
    f.page.start_editing(0, 3);
    assert_eq!(f.page.editing_row(), 0);
    assert!(f.page.set_mode("document"));
    assert_eq!(
        f.text(),
        "---\nbrulion: document\nautor: Łucja\n---\n- a\n- b\n"
    );
    assert_eq!(f.page.editing_row(), -1);
    f.page.start_editing(0, -1);
    assert!(edit(&f, 0).contains("brulion: document"));
    let typed = format!("{}\nźródło: x", edit(&f, 0));
    f.page.set_edit_text(0, &typed, -1);
    assert_eq!(f.page.mode(), "document");
    assert_eq!(
        brulion_markdown::frontmatter_note_mode(&f.text()),
        Some(NoteMode::Document)
    );
    f.page.undo();
    f.page.undo();
    assert_eq!(f.text(), content);
    assert_eq!(f.page.mode(), "outline");
}

#[test]
fn set_mode_in_source_mode() {
    let mut f = fixture("- a\n- b\n");
    f.page.set_source_mode(true);
    assert!(f.page.set_mode("document"));
    assert_eq!(f.page.source_text(), doc("- a\n- b\n"));
    assert_eq!(f.page.mode(), "document");
    assert_eq!(f.file(), doc("- a\n- b\n"));
    f.page.set_source_mode(false);
    assert_eq!(f.text(), doc("- a\n- b\n"));
    assert_eq!(f.page.mode(), "document");
}

#[test]
fn key_edits_and_external_changes_switch() {
    let mut f = fixture("- a\n- b\n");
    assert_eq!(f.page.mode(), "outline");
    // Another device switched the page.
    f.external_write(&doc("- a\n- b\n"));
    assert_eq!(f.page.mode(), "document");
    assert_eq!(f.page.mode_source(), "frontmatter");
    // The key typed in source mode.
    f.page.set_source_mode(true);
    f.page
        .set_source_text("---\nbrulion: outline\n---\n- a\n- b\n");
    assert_eq!(f.page.mode(), "outline");
    f.page.set_source_mode(false);
    // The key removed: the content decides again.
    f.page.set_source_text("- a\n- b\n");
    assert_eq!(f.page.mode(), "outline");
    assert_eq!(f.page.mode_source(), "heuristic");
}

// --- the model's roles ------------------------------------------------------------------------------

#[test]
fn mode_only_frontmatter_is_hidden() {
    let mut f = fixture(&doc("# Tytuł\n\nTreść\n"));
    assert!(f.row(0).note_mode_only);
    assert_eq!(visible(&f), [false, true, true]);
    assert_eq!(f.page.blocks().visible_count(), 2);
    assert_eq!(f.row(0).properties.len(), 0);
    assert_eq!(f.page.previous_visible_row(1), -1);
    // Nothing to merge into above the first block.
    f.page.start_editing(1, 0);
    assert_eq!(f.page.merge_with_previous(1).row, -1);
    assert_eq!(f.text(), doc("# Tytuł\n\nTreść\n"));
    // Edited: shown while edited.
    f.page.start_editing(0, -1);
    assert!(f.row(0).visible);
    f.page.stop_editing();
    assert!(!f.row(0).visible);
    // Other properties: an ordinary panel without the mode key.
    let props = fixture("---\nautor: Łucja\nbrulion: document\n---\nTreść\n");
    assert!(!props.row(0).note_mode_only);
    assert!(props.row(0).visible);
    let list = props.row(0).properties;
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].property.key, "autor");
    // A page with nothing but its mode is empty for the views.
    let empty = fixture(DOC_KEY);
    assert_eq!(empty.count(), 1);
    assert_eq!(empty.page.blocks().visible_count(), 0);
}

#[test]
fn list_markers_and_previous_kinds() {
    let mut f = fixture(
        "# Plan\n\nAkapit.\n\n- jeden\n\t- pod\n\n2. dwa\n\n3) trzy\n\n* gwiazdka\n\nKoniec\n",
    );
    assert_eq!(f.row(0).list_marker, "");
    assert_eq!(f.row(2).list_marker, "-");
    assert_eq!(f.row(3).list_marker, "-");
    assert_eq!(f.row(4).list_marker, "2.");
    assert_eq!(f.row(5).list_marker, "3)");
    assert_eq!(f.row(6).list_marker, "*");
    let prev = [
        "",
        "heading",
        "paragraph",
        "listItem",
        "listItem",
        "listItem",
        "listItem",
        "listItem",
    ];
    assert_eq!(f.count(), prev.len());
    for (r, p) in prev.iter().enumerate() {
        assert_eq!(f.row(r).prev_kind, *p, "row {r}");
    }
    // prev_kind follows edits of the row before (a paragraph typed into a list item).
    f.model_events();
    f.page.set_edit_text(1, "- akapit jako punkt", 19);
    assert_eq!(kind(&f, 1), "listItem");
    assert_eq!(f.row(2).prev_kind, "listItem");
    assert!(
        f.model_events()
            .iter()
            .any(|e| matches!(e, ModelEvent::Changed { .. }))
    );
    // Hidden rows do not count: the first content block after a mode-only frontmatter.
    let hidden = fixture(&doc("Akapit\n"));
    assert_eq!(hidden.row(1).prev_kind, "");
}

#[test]
fn document_mode_ignores_folds() {
    let mut f = fixture("- a\n\t- a1\n\t\t- a11\n- b\n");
    f.page.set_folded(0, true);
    f.page.zoom_into(3);
    assert_eq!(f.page.zoom_block(), 3);
    assert!(f.page.set_mode("document"));
    // No zoom; every block shown, nothing reported as folded; the folds are kept.
    assert_eq!(f.page.zoom_block(), -1);
    assert_eq!(visible(&f), [false, true, true, true, true]); // row 0: the mode key
    assert!(!f.row(1).collapsed);
    assert_eq!(f.page.fold_state(), [3]); // line of "- a" below the frontmatter
    // Zoom and folding commands do nothing here.
    f.page.zoom_into(1);
    assert_eq!(f.page.zoom_block(), -1);
    f.page.toggle_fold(4);
    f.page.fold_all(true);
    assert_eq!(f.page.fold_state(), [3]);
    // Back in the outline the fold is there again — but the edited block stays in view.
    f.page.start_editing(3, 0);
    assert!(f.page.set_mode("outline"));
    assert!(f.row(3).visible);
    assert!(f.page.fold_state().is_empty());
}

// --- document mode commands ----------------------------------------------------------------------

#[test]
fn enter_in_documents() {
    let mut f = fixture(&doc(
        "# Lista zakupów\n\nNa sobotę:\n\n- [ ] mleko\n- chleb\n1. pierwszy\n",
    ));
    assert_eq!(f.page.mode(), "document");
    // Enter at the end of a heading: a paragraph after it.
    assert_eq!(edit(&f, 1), "# Lista zakupów");
    let end = at("# Lista zakupów", 15);
    f.page.start_editing(1, end);
    let r = f.page.split(1, end);
    assert_eq!(r.row, 2);
    assert_eq!(kind(&f, 2), "paragraph");
    let typed = "Żółty ser też.";
    f.page.set_edit_text(2, typed, at(typed, 14));
    // Enter in a paragraph: a new paragraph.
    f.page.split(2, at(typed, 14));
    assert_eq!(kind(&f, 3), "paragraph");
    assert_eq!(f.page.editing_row(), 3);
    f.page.undo();
    // Enter in a task continues the checkbox; on the empty new task it leaves the list.
    f.page.start_editing(4, 5);
    let r = f.page.split(4, 5);
    assert_eq!(r.row, 5);
    assert_eq!(f.row(5).task_status, "todo");
    let r = f.page.split(5, 0);
    assert_eq!(r.row, 5);
    assert_eq!(kind(&f, 5), "paragraph");
    assert_eq!(edit(&f, 5), "");
    assert_eq!(f.page.editing_row(), 5);
    assert_eq!(
        f.text(),
        doc(
            "# Lista zakupów\nŻółty ser też.\n\nNa sobotę:\n\n- [ ] mleko\n\n\n\n- chleb\n1. pierwszy\n"
        )
    );
    f.page.undo();
    // Numbering continues.
    f.page.start_editing(7, 8);
    f.page.split(7, 8);
    assert_eq!(f.row(8).list_marker, "2.");
}

#[test]
fn enter_on_empty_nested_item_outdents() {
    let mut f = fixture(&doc("Akapit\n\n- a\n\t- a1\n\t- \n"));
    f.page.start_editing(4, 0);
    let r = f.page.split(4, 0);
    assert_eq!(r.row, 4);
    assert_eq!(f.text(), doc("Akapit\n\n- a\n\t- a1\n- \n"));
    // Once more: top level, it becomes a paragraph after the list.
    f.page.split(4, 0);
    assert_eq!(kind(&f, 4), "paragraph");
    assert_eq!(f.text(), doc("Akapit\n\n- a\n\t- a1\n\n\n"));
}

#[test]
fn backspace_leaves_the_list() {
    let mut f = fixture(&doc("Wstęp\n\n- jabłka\n\t- antonówki\n- gruszki\n"));
    // Top level: the item becomes a paragraph in place, its children move out.
    f.page.start_editing(2, 0);
    let r = f.page.leave_list(2);
    assert_eq!(r.row, 2);
    assert_eq!(r.cursor, 0);
    assert_eq!(f.text(), doc("Wstęp\n\njabłka\n\n- antonówki\n- gruszki\n"));
    assert_eq!(kind(&f, 2), "paragraph");
    assert_eq!(f.page.editing_row(), 2);
    assert_eq!(f.page.cursor_position(), 0);
    f.page.undo();
    assert_eq!(
        f.text(),
        doc("Wstęp\n\n- jabłka\n\t- antonówki\n- gruszki\n")
    );
    // Nested: one level out, the caret stays.
    f.page.start_editing(3, 0);
    let r = f.page.leave_list(3);
    assert_eq!(r.row, 3);
    assert_eq!(f.text(), doc("Wstęp\n\n- jabłka\n- antonówki\n- gruszki\n"));
    assert_eq!(f.page.editing_row(), 3);
    // Not a list item: nothing.
    assert_eq!(f.page.leave_list(1).row, -1);
    assert_eq!(f.page.leave_list(99).row, -1);
}

#[test]
fn backspace_leaves_numbered_lists_and_keeps_every_line() {
    // A numbered item with nested children and a continuation line loses its marker: no line of
    // text is lost, the children stay a (renumbered) list after it.
    let content =
        doc("Wstęp\n\n1. pierwszy\n2. drugi ąę\n   ciąg dalszy\n   1. a\n   2. b\n3. trzeci\n");
    let mut f = fixture(&content);
    assert_eq!(edit(&f, 3), "drugi ąę\nciąg dalszy");
    f.page.start_editing(3, 0);
    let r = f.page.leave_list(3);
    assert_eq!(r.row, 3);
    assert_eq!(kind(&f, 3), "paragraph");
    assert_eq!(edit(&f, 3), "drugi ąę\nciąg dalszy");
    let out = f.text();
    for word in [
        "Wstęp",
        "pierwszy",
        "drugi ąę",
        "ciąg dalszy",
        "a",
        "b",
        "trzeci",
    ] {
        assert!(out.contains(word), "{out}");
    }
    // The text reads back as the same blocks (the model and the file agree).
    let reread = BlockDocument::new(&out);
    assert_eq!(reread.count(), f.count());
    let model = f.page.blocks().document();
    for i in 0..reread.count() {
        assert_eq!(reread.at(i).kind, model.at(i).kind);
        assert_eq!(reread.at(i).body, model.at(i).body);
    }
    f.page.undo();
    assert_eq!(f.text(), content);
}

#[test]
fn enter_on_empty_item_with_children() {
    // An empty top-level item with children: Enter leaves the list, the children stay.
    let content = doc("Akapit\n\n- \n\t- dziecko żółte\n- dalej\n");
    let mut f = fixture(&content);
    f.page.start_editing(2, 0);
    let r = f.page.split(2, 0);
    assert_eq!(r.row, 2);
    assert_eq!(kind(&f, 2), "paragraph");
    assert!(
        f.text().contains("- dziecko żółte\n- dalej\n"),
        "{}",
        f.text()
    );
    f.page.undo();
    assert_eq!(f.text(), content);
}

#[test]
fn backspace_on_the_first_item_after_hidden_frontmatter() {
    // The first block is a list item under a hidden mode-only frontmatter: Backspace makes it a
    // paragraph and the frontmatter stays as it is (hidden, unchanged).
    let mut f = fixture(&doc("- jedyny żółw\n"));
    f.page.start_editing(1, 0);
    assert_eq!(f.page.leave_list(1).row, 1);
    assert_eq!(f.text(), doc("jedyny żółw\n"));
    assert!(!f.row(0).visible);
    assert_eq!(f.page.merge_with_previous(1).row, -1);
    assert_eq!(f.text(), doc("jedyny żółw\n"));
}

#[test]
fn frontmatter_with_more_than_the_mode_is_shown() {
    // A comment or text next to the key is the user's: the block stays visible.
    for content in [
        "---\n# wybrane ręcznie\nbrulion: document\n---\nTreść\n",
        "---\nWstęp — zażółć gęślą jaźń.\nbrulion: document\n---\nTreść\n",
    ] {
        let f = fixture(content);
        assert_eq!(f.page.mode(), "document");
        assert!(!f.row(0).note_mode_only);
        assert!(f.row(0).visible);
        assert_eq!(f.page.blocks().visible_count(), 2);
    }
}

#[test]
fn tab_indents_no_list_item_after_a_paragraph() {
    // The first item of a list right after a paragraph has no item to go under.
    let content = doc("Akapit\n\n- a\n- b\n");
    let mut f = fixture(&content);
    f.page.indent(2);
    assert_eq!(f.text(), content);
    assert_eq!(kind(&f, 1), "paragraph");
    // Shift+Tab on a paragraph does nothing either.
    assert!(!f.page.outdent(1));
    assert_eq!(f.text(), content);
}

#[test]
fn tab_only_indents_list_items() {
    let mut f = fixture(&doc("Akapit ąę\n\n- a\n- b\n"));
    assert!(!f.page.indent(1));
    assert_eq!(f.text(), doc("Akapit ąę\n\n- a\n- b\n"));
    assert!(!f.page.can_undo());
    assert!(f.page.indent(3));
    assert_eq!(f.text(), doc("Akapit ąę\n\n- a\n\t- b\n"));
    assert!(f.page.outdent(3));
    assert!(!f.page.outdent(3)); // top level: nowhere to go
    // The outline mode still turns a paragraph into a block on Tab.
    assert!(f.page.set_mode("outline"));
    assert!(f.page.indent(1));
    assert_eq!(kind(&f, 1), "listItem");
}

#[test]
fn list_button_toggles_paragraphs() {
    let mut f = fixture(&doc("Zażółć gęślą\ndruga linia\n\n# Nagłówek\n"));
    let caret = at("Zażółć gęślą", 4);
    f.page.start_editing(1, caret);
    let r = f.page.toggle_list(1);
    assert_eq!(r.row, 1);
    assert_eq!(
        f.text(),
        doc("- Zażółć gęślą\n  druga linia\n\n# Nagłówek\n")
    );
    assert_eq!(edit(&f, 1), "Zażółć gęślą\ndruga linia");
    assert_eq!(f.page.cursor_position(), caret); // the same place in the text
    f.page.toggle_list(1);
    assert_eq!(f.text(), doc("Zażółć gęślą\ndruga linia\n\n# Nagłówek\n"));
    assert_eq!(f.page.toggle_list(2).row, -1); // headings stay headings
    assert_eq!(f.page.toggle_list(0).row, -1); // frontmatter
    f.page.undo();
    assert_eq!(kind(&f, 1), "listItem");
}

#[test]
fn task_on_a_paragraph_makes_a_task_item() {
    // Ctrl+Enter / the toolbar's task button on a paragraph: a task list item, never a paragraph
    // with a literal "[ ]".
    let mut f = fixture(&doc("Kupić żółty ser\n\nInny akapit\n"));
    f.page.start_editing(1, 4);
    f.page.cycle_task(1);
    assert_eq!(kind(&f, 1), "listItem");
    assert_eq!(f.row(1).task_status, "todo");
    assert_eq!(edit(&f, 1), "Kupić żółty ser");
    assert!(f.text().starts_with(&doc("- [ ] Kupić żółty ser\n")));
    f.page.undo();
    assert_eq!(f.text(), doc("Kupić żółty ser\n\nInny akapit\n"));
}

#[test]
fn new_blocks_are_paragraphs() {
    let mut f = fixture(&doc("Akapit\n\n- punkt\n"));
    // After a paragraph: a paragraph; after a list item: a list item.
    let row = f.page.insert_block_after(1, "Nowy akapit");
    assert_eq!(row, 2);
    assert_eq!(kind(&f, 2), "paragraph");
    let row = f.page.insert_block_after(3, "drugi punkt");
    assert_eq!(kind(&f, row as usize), "listItem");
    assert_eq!(
        f.text(),
        doc("Akapit\n\nNowy akapit\n\n- punkt\n- drugi punkt\n")
    );
    // A click below the last block: an empty paragraph (a last empty block is used as it is).
    let row = f.page.append_empty_block();
    assert_eq!(kind(&f, row as usize), "paragraph");
    assert_eq!(f.page.append_empty_block(), row);
    assert_eq!(f.page.editing_row(), row);
    // A new page in a document vault starts with a paragraph, and an empty one writes nothing.
    let host = Rc::new(FakeEditorHost::new());
    host.set_page_mode("document");
    let mut page = PageController::new();
    page.set_save_delay(0);
    page.set_host(Some(host.clone() as Rc<dyn EditorHost>));
    page.set_path("Nowa strona.md");
    assert_eq!(page.mode(), "document");
    assert_eq!(page.start_new_page(""), 0);
    assert_eq!(page.blocks().row(0).unwrap().kind, "paragraph");
    assert!(page.save());
    assert_eq!(host.write_count(), 0);
    page.set_edit_text(0, "Pierwsza myśl", at("Pierwsza myśl", 13));
    assert_eq!(host.file("Nowa strona.md"), "Pierwsza myśl\n");
    // A template without an empty bullet gets a paragraph in a document.
    host.set_file(
        "templates/notatka.md",
        "---\nbrulion: document\n---\n# {{title}}",
    );
    page.set_path("Inna.md");
    let start = page.start_new_page("templates/notatka.md");
    assert_eq!(page.mode(), "document");
    assert_eq!(page.blocks().row(start as usize).unwrap().kind, "paragraph");
}

/// The empty paragraph at the end of a document stays a row when an edit elsewhere is undone and
/// redone: it is only a blank line in the text.
#[test]
fn undo_keeps_the_last_empty_paragraph() {
    for (name, content, edited) in [
        ("final-newline", doc("Akapit źdźbła\n\nDrugi\n"), 1),
        ("no-final-newline", doc("Akapit źdźbła\n\nDrugi"), 2),
        ("after-a-list", doc("Akapit\n\n- punkt ą\n"), 2),
    ] {
        let mut f = fixture(&content);
        let empty = f.page.append_empty_block();
        assert!(empty > 0, "{name}");
        let empty = empty as usize;
        assert_eq!(kind(&f, empty), "paragraph", "{name}");
        assert_eq!(f.page.blocks().edit_text_at(empty), "", "{name}");
        let rows = f.count();
        let with_empty = f.text();
        f.page.start_editing(edited, 0);
        let typed_text = format!("żółw {}", f.page.blocks().edit_text_at(edited as usize));
        f.page
            .set_edit_text(edited, &typed_text, at(&typed_text, 5));
        let typed = f.text();
        for _round in 0..2 {
            f.page.undo();
            assert_eq!(f.text(), with_empty, "{name}");
            assert_eq!(f.count(), rows, "{name}");
            assert_eq!(kind(&f, empty), "paragraph", "{name}");
            assert_eq!(f.page.blocks().edit_text_at(empty), "", "{name}");
            assert_eq!(f.page.editing_row(), edited, "{name}");
            f.page.redo();
            assert_eq!(f.text(), typed, "{name}");
            assert_eq!(f.count(), rows, "{name}");
            assert_eq!(f.page.blocks().edit_text_at(empty), "", "{name}");
        }
        // Typing into the empty paragraph after the redo.
        f.page.start_editing(empty as isize, 0);
        f.page
            .set_edit_text(empty as isize, "koniec ę", at("koniec ę", 8));
        assert!(f.text().starts_with(typed.trim()), "{name}");
        assert!(f.text().contains("koniec ę"), "{name}");
        assert_eq!(f.count(), rows, "{name}");
    }
}

#[test]
fn playground_document_sample() {
    // The playground's document sample opens as a document, whatever the vault default.
    let host = Rc::new(FakeEditorHost::new());
    host.populate_sample();
    let mut page = PageController::new();
    page.set_host(Some(host.clone() as Rc<dyn EditorHost>));
    page.set_path(FakeEditorHost::DOCUMENT_PATH);
    assert_eq!(page.mode(), "document");
    assert_eq!(page.mode_source(), "frontmatter");
    page.set_path(FakeEditorHost::SAMPLE_PATH);
    assert_eq!(page.mode(), "outline");
}
