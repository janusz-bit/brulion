//! Pasting Markdown into a block (`PageController::pasteText`): `pasting`,
//! `pastingCodeBlocksMidText` and `pasteIsASmallUndoStep` of `tst_editor_controller.cpp`, and
//! `pasteAndEdit`. Positions are byte offsets (the C++ rows' UTF-16 ones converted).

use std::rc::Rc;

use brulion_app_editor::controller::PageController;
use brulion_app_editor::fake_host::FakeEditorHost;
use brulion_app_editor::host::EditorHost;
use brulion_app_editor::model::ModelEvent;
use brulion_text_offsets::utf8_offset;

const PAGE: &str = "Notatki/Strona.md";

struct Fixture {
    _host: Rc<FakeEditorHost>,
    page: PageController,
}

impl Fixture {
    fn new(content: &str) -> Self {
        Self::with_delay(content, 0)
    }

    fn with_delay(content: &str, save_delay: u32) -> Self {
        let host = Rc::new(FakeEditorHost::new());
        host.set_file(PAGE, content);
        host.set_file(
            "Inna.md",
            "- Blok z innej strony #inne ^inny1\n- Drugi blok\n",
        );
        let mut page = PageController::new();
        page.set_now("2026-10-15 10:00");
        page.set_save_delay(save_delay);
        page.set_host(Some(host.clone() as Rc<dyn EditorHost>));
        page.set_path(PAGE);
        Fixture { _host: host, page }
    }

    fn text(&self) -> String {
        self.page.text()
    }

    fn count(&self) -> usize {
        self.page.blocks().count()
    }

    fn edit(&self, row: usize) -> String {
        self.page.blocks().edit_text_at(row)
    }

    fn view(&self, row: usize) -> &'static str {
        self.page.blocks().view_at(row)
    }
}

#[test]
fn pasting() {
    // A list pasted into an empty block becomes blocks, nesting kept.
    let mut f = Fixture::new("- a\n- \n- z\n");
    f.page.start_editing(1, 0);
    let r = f
        .page
        .paste_text(1, 0, 0, "- [ ] mleko\n- chleb\n\t- żytni\n");
    assert_eq!(f.text(), "- a\n- [ ] mleko\n- chleb\n\t- żytni\n- z\n");
    assert_eq!(r.row, 3);
    assert_eq!(r.cursor, utf8_offset("żytni", 5) as isize);
    f.page.undo();
    assert_eq!(f.text(), "- a\n- \n- z\n");
    // Text before the caret joins the first pasted block, text after it ends the last one.
    let mut mid = Fixture::new("- początek|koniec\n");
    let edit = mid.edit(0);
    let (from, to) = (
        utf8_offset(&edit, 8) as isize,
        utf8_offset(&edit, 9) as isize,
    );
    let r = mid.page.paste_text(0, from, to, "- jeden\n- dwa");
    assert_eq!(mid.text(), "- początekjeden\n- dwakoniec\n");
    assert_eq!(r.row, 1);
    assert_eq!(r.cursor, 3);
    // Paragraphs separated by blank lines become blocks too; one paragraph stays one block.
    let mut para = Fixture::new("- x\n");
    para.page.paste_text(0, 1, 1, " pierwszy\ndruga linia");
    assert_eq!(para.text(), "- x pierwszy\n  druga linia\n");
    let mut two = Fixture::new("- \n");
    two.page
        .paste_text(0, 0, 0, "Akapit pierwszy\n\nAkapit drugi");
    assert_eq!(two.count(), 2);
    assert_eq!(two.edit(1), "Akapit drugi");
    // Code blocks keep pasted text as it is.
    let mut code = Fixture::new("```\nx\n```\n");
    code.page.paste_text(0, 1, 1, "\n- a\n- b");
    assert_eq!(code.text(), "```\nx\n- a\n- b\n```\n");
    // Pasting a fenced example into a code block widens the hidden fence instead of ending the
    // block at the pasted ``` line (and keeps the next block out of it).
    let mut nested = Fixture::new("```\nold\n```\n\nPo\n");
    nested.page.start_editing(0, 3);
    nested.page.paste_text(0, 3, 3, "\n```\nnew\n```");
    assert_eq!(nested.text(), "````\nold\n```\nnew\n```\n````\n\nPo\n");
    assert_eq!(nested.count(), 2);
    assert_eq!(nested.edit(0), "old\n```\nnew\n```");
}

#[test]
fn pasting_code_blocks_mid_text() {
    // A pasted code block (or table, quote…) is never glued to the text around the caret:
    // "a```js" / "```bc" would no longer be a fence.
    let mut f = Fixture::new("- abc\n- z\n");
    f.page.start_editing(0, 1);
    let r = f.page.paste_text(0, 1, 1, "```js\nkod ąę\n```\npo");
    assert_eq!(f.edit(0), "a");
    assert_eq!(f.view(1), "code");
    assert_eq!(f.edit(1), "kod ąę");
    assert_eq!(f.edit(2), "pobc");
    assert_eq!(f.edit(3), "z");
    assert_eq!(r.row, 2);
    assert_eq!(r.cursor, 2);
    f.page.undo();
    assert_eq!(f.text(), "- abc\n- z\n");
    // Ending with a code block: the text after the caret becomes a block of its own.
    f.page
        .paste_text(0, 1, 1, "x\n\n| A | B |\n| --- | --- |\n| 1 | 2 |");
    assert_eq!(f.edit(0), "ax");
    assert_eq!(f.view(1), "table");
    assert_eq!(f.edit(2), "bc");
    f.page.undo();
    // Only a code block, pasted mid-text: it still becomes a block between the two halves.
    f.page.paste_text(0, 1, 1, "```\nkod\n```");
    assert_eq!(f.edit(0), "a");
    assert_eq!(f.view(1), "code");
    assert_eq!(f.edit(1), "kod");
    assert_eq!(f.edit(2), "bc");
    f.page.undo();
    assert_eq!(f.text(), "- abc\n- z\n");
    // Into an empty block: the code block takes its place.
    let mut e = Fixture::new("- \n");
    e.page.paste_text(0, 0, 0, "```\nkod\n```\n\ntekst");
    assert_eq!(e.view(0), "code");
    assert_eq!(e.edit(1), "tekst");
    assert_eq!(e.count(), 2);
}

fn removed_and_inserted(page: &mut PageController) -> (usize, usize) {
    let events = page.take_model_events();
    let removed = events
        .iter()
        .filter(|e| matches!(e, ModelEvent::Removed { .. }))
        .count();
    let inserted = events
        .iter()
        .filter(|e| matches!(e, ModelEvent::Inserted { .. }))
        .count();
    (removed, inserted)
}

#[test]
fn paste_is_a_small_undo_step() {
    // Markdown pasted into a long page (a whole-text edit): the step holds the pasted blocks, the
    // rows around them stay.
    let content: String = (0..3000)
        .map(|i| format!("- Blok numer {i} zażółć gęślą jaźń\n"))
        .collect();
    let mut f = Fixture::with_delay(&content, 100000);
    f.page.take_model_events();
    let kept = f.page.blocks().uid_at(2999);
    f.page
        .insert_markdown(1500, "- wklejony ą\n- drugi ę\n- trzeci ł\n");
    assert_eq!(f.count(), 3003);
    assert_eq!(removed_and_inserted(&mut f.page), (0, 1));
    assert_eq!(f.page.blocks().uid_at(3002), kept);
    assert!(
        f.page.undo_history_size() < 1000,
        "{}",
        f.page.undo_history_size()
    );
    f.page.undo();
    assert_eq!(f.text(), content);
    assert_eq!(f.page.blocks().uid_at(2999), kept);
    assert_eq!(removed_and_inserted(&mut f.page).0, 1);
    f.page.redo();
    assert_eq!(f.count(), 3003);
    assert!(
        f.text()
            .contains("- Blok numer 1500 zażółć gęślą jaźń\n- wklejony ą\n")
    );
}

// The AI in the editor's change: pasted, then edited at its end.
#[test]
fn paste_and_edit() {
    let mut f = Fixture::new("- Zażółć \n- dalej\n");
    let end = f.edit(0).len() as isize;
    assert_eq!(f.page.paste_and_edit(0, end, end, "gęślą\n- jaźń"), 1);
    assert_eq!(f.text(), "- Zażółć gęślą\n- jaźń\n- dalej\n");
    assert_eq!(f.page.editing_row(), 1);
    assert_eq!(f.page.cursor_position(), "jaźń".len() as isize);
    f.page.undo();
    assert_eq!(f.text(), "- Zażółć \n- dalej\n");
    // Nothing to paste into: nothing edited.
    assert_eq!(f.page.paste_and_edit(7, 0, 0, "x"), -1);
    f.page.set_read_only(true);
    assert_eq!(f.page.paste_and_edit(0, 0, 0, "x"), -1);
    assert_eq!(f.text(), "- Zażółć \n- dalej\n");
}
