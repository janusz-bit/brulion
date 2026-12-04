//! `tst_editor_inputrules.cpp`'s functions that drive `PageController` (the rules' logic itself is
//! `tests/inputrules.rs`): what a rule replaces as the text is typed, the replacement as an undo
//! step of its own, never in code or on a deletion; and the tint a block's tag gives its row.

mod common;

use std::rc::Rc;

use brulion_app_editor::controller::{ControllerEvent, PageController};
use brulion_app_editor::fake_host::FakeEditorHost;
use brulion_app_editor::host::EditorHost;
use brulion_app_editor::model::{ModelEvent, Role};

const PAGE: &str = "Notatki/Strona.md";

struct Fixture {
    host: Rc<FakeEditorHost>,
    page: PageController,
}

impl Fixture {
    fn new(content: &str) -> Self {
        let host = Rc::new(FakeEditorHost::new());
        host.set_file(PAGE, content);
        for (from, to, word) in [
            ("->", "→", false),
            ("<-", "←", false),
            ("-->", "⟶", false),
            ("(c)", "©", false),
            ("teh", "the", true),
            ("zolw", "żółw", true),
            ("ż>", "ż→", false),
        ] {
            host.add_input_rule(from, to, word);
        }
        let mut page = PageController::new();
        page.set_save_delay(0);
        page.set_host(Some(host.clone() as Rc<dyn EditorHost>));
        page.set_path(PAGE);
        Fixture { host, page }
    }

    fn edit(&self, row: usize) -> String {
        self.page.blocks().edit_text_at(row)
    }

    /// Types `typed` at the end of row `row`'s text, one character at a time, as the inline editor
    /// hands each keystroke over (with the text it shows: the controller's after a reset).
    fn type_text(&mut self, row: usize, typed: &str) {
        for c in typed.chars() {
            let text = format!("{}{c}", self.edit(row));
            self.page
                .set_edit_text(row as isize, &text, text.len() as isize);
        }
    }

    fn pump(&mut self) {
        for e in self.host.take_events() {
            self.page.handle_host_event(&e);
        }
    }
}

#[test]
fn typing_replaces_and_undo_brings_the_text_back() {
    let mut f = Fixture::new("- zadanie\n- drugi\n");
    f.page.take_events();
    f.page.start_editing(0, 7);
    f.type_text(0, " ->");
    assert_eq!(f.page.text(), "- zadanie →\n- drugi\n");
    let resets: Vec<(isize, String, isize)> = f
        .page
        .take_events()
        .into_iter()
        .filter_map(|e| match e {
            ControllerEvent::EditTextReset { row, text, cursor } => Some((row, text, cursor)),
            _ => None,
        })
        .collect();
    assert_eq!(
        resets.last(),
        Some(&(0, "zadanie →".to_owned(), "zadanie →".len() as isize))
    );
    assert_eq!(f.page.cursor_position(), "zadanie →".len() as isize);
    // One undo: the typed text back, the caret after it.
    f.page.undo();
    assert_eq!(f.page.text(), "- zadanie ->\n- drugi\n");
    assert_eq!(f.page.editing_row(), 0);
    assert_eq!(f.page.cursor_position(), 10);
    // The next: what was typed before it.
    f.page.undo();
    assert_eq!(f.page.text(), "- zadanie\n- drugi\n");
    assert!(!f.page.can_undo());
    f.page.redo();
    assert_eq!(f.page.text(), "- zadanie ->\n- drugi\n");
    f.page.redo();
    assert_eq!(f.page.text(), "- zadanie →\n- drugi\n");
}

#[test]
fn typing_after_the_replacement_is_a_step_of_its_own() {
    let mut f = Fixture::new("- a\n");
    f.page.start_editing(0, 1);
    f.type_text(0, " -> zażółć");
    assert_eq!(f.page.text(), "- a → zażółć\n");
    f.page.undo();
    assert_eq!(f.page.text(), "- a →\n");
    f.page.undo();
    assert_eq!(f.page.text(), "- a ->\n");
    // Typed on after the undo: the rule does not take it back.
    f.type_text(0, " b");
    assert_eq!(f.page.text(), "- a -> b\n");
}

#[test]
fn word_rule_keeps_the_character_typed() {
    let mut f = Fixture::new("Mój\n");
    f.page.start_editing(0, "Mój".len() as isize);
    f.type_text(0, " zolw teh.");
    assert_eq!(f.page.text(), "Mój żółw the.\n");
    f.page.undo();
    assert_eq!(f.page.text(), "Mój żółw teh.\n");
}

#[test]
fn headings_and_paragraphs() {
    let mut f = Fixture::new("# Tytuł\n\nAkapit\n");
    f.page.start_editing(0, "# Tytuł".len() as isize);
    f.type_text(0, " ->");
    f.page.start_editing(1, 6);
    f.type_text(1, " <-");
    assert_eq!(f.page.text(), "# Tytuł →\n\nAkapit ←\n");
}

#[test]
fn not_in_code_or_when_deleting() {
    let mut f = Fixture::new("```\nkod\n```\n- `x\n- y ->z\n");
    // A code block's text stays code.
    f.page.start_editing(0, 3);
    f.type_text(0, " ->");
    assert_eq!(f.edit(0), "kod ->");
    // An open code span in a list item.
    f.page.start_editing(1, 2);
    f.type_text(1, " ->");
    assert_eq!(f.edit(1), "`x ->");
    // A deletion that leaves "->" before the caret replaces nothing.
    f.page.start_editing(2, 5);
    f.page.set_edit_text(2, "y ->", 4);
    assert_eq!(f.edit(2), "y ->");
}

#[test]
fn no_rules_no_change() {
    let mut f = Fixture::new("- a\n");
    f.host.clear_input_rules();
    f.page.start_editing(0, 1);
    f.type_text(0, " ->");
    assert_eq!(f.page.text(), "- a ->\n");
    f.page.undo();
    assert_eq!(f.page.text(), "- a\n"); // the typing alone, one step
}

// ---- styles of blocks by tag ----------------------------------------------------------------------

#[test]
fn tags_tint_their_blocks() {
    let mut f = Fixture::new(
        "- zrobić #pilne\n- zwykły\n- `#pilne` w kodzie\n- #projekt/dom\n- #PILNE wielkimi\n",
    );
    let row = |f: &Fixture, r: usize| f.page.blocks().row(r).unwrap();
    assert_eq!(row(&f, 0).tag_tint, "");
    f.page.take_model_events();
    f.host.set_tag_style("pilne", "danger", true, true);
    f.host.set_tag_style("projekt", "#12ab34", false, true);
    f.pump();
    assert!(
        f.page
            .take_model_events()
            .iter()
            .any(|e| matches!(e, ModelEvent::Changed { .. }))
    );
    assert_eq!(row(&f, 0).tag_tint, "danger");
    assert_eq!(row(&f, 0).tag_tint_mode, 3);
    assert_eq!(row(&f, 1).tag_tint, "");
    assert_eq!(row(&f, 1).tag_tint_mode, 0);
    assert_eq!(row(&f, 2).tag_tint, ""); // a tag in code is none
    assert_eq!(row(&f, 3).tag_tint, "#12ab34"); // by its parent's style
    assert_eq!(row(&f, 3).tag_tint_mode, 2);
    assert_eq!(row(&f, 4).tag_tint, "danger"); // tags ignore case
    // Typed into a block: its row tells the tint.
    f.page.start_editing(1, "zwykły".len() as isize);
    f.page
        .set_edit_text(1, "zwykły #pilne", "zwykły #pilne".len() as isize);
    assert_eq!(row(&f, 1).tag_tint, "danger");
    let told = f.page.take_model_events().iter().any(|e| match e {
        ModelEvent::Changed { first, last, roles } => {
            *first <= 1 && 1 <= *last && roles.contains(Role::TagTint)
        }
        _ => false,
    });
    assert!(told);
    // The style gone: so is the tint.
    f.host.set_tag_style("pilne", "", true, true);
    f.pump();
    assert_eq!(row(&f, 0).tag_tint, "");
}
