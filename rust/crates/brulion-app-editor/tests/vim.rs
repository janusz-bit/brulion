//! Vim keys in the block editor and in source mode (`tst_editor_vim.cpp`, docs/UI.md "Vim mode"):
//! VimSession with its engine over a PageController's page (VimPageBuffer: blocks as lines) and over
//! source mode's text field (VimSourceBuffer), driven by keys in Vim's notation (what insert mode
//! leaves to the editor is typed into the block). The page's text, the edited block and its caret,
//! the block selection and the undo history are checked after the keys.
//!
//! The C++ rows count carets in UTF-16 units: the checks here convert ([`Editor::caret`] reports
//! the controller's byte caret in UTF-16 units of the edited block's text; [`Editor::at`] takes
//! one), so the rows read as the C++'s.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use brulion_app_editor::clipboard::{self, Clipboard, ClipboardMode, MemoryClipboard};
use brulion_app_editor::controller::PageController;
use brulion_app_editor::fake_host::FakeEditorHost;
use brulion_app_editor::host::EditorHost;
use brulion_app_editor::vimsession::{VimEvent, VimSession};
use brulion_app_editor::vimsourcebuffer::{SourceEdit, SourceTextEdit};
use brulion_text_offsets::{utf8_offset, utf16_offset};
use brulion_vim::{key, modifier};

const PAGE: &str = "Notatki/Vim.md";

struct Editor {
    host: Rc<FakeEditorHost>,
    page: PageController,
    vim: VimSession,
}

impl Editor {
    fn new(content: &str) -> Self {
        Self::with_path(content, PAGE)
    }

    fn with_path(content: &str, path: &str) -> Self {
        let host = Rc::new(FakeEditorHost::new());
        host.set_file(path, content);
        let mut page = PageController::new();
        page.set_now("2026-11-20 18:30");
        page.set_save_delay(1_000_000); // saved by the tests only
        page.set_host(Some(host.clone() as Rc<dyn EditorHost>));
        page.set_path(path);
        let mut vim = VimSession::new();
        vim.set_enabled(&mut page, true);
        Editor { host, page, vim }
    }

    /// Edit `row` at `cursor` (UTF-16 units of its edit text: a click there).
    fn at(&mut self, row: isize, cursor: usize) {
        let text = self.page.vim_edit_text_of(row);
        self.page
            .start_editing(row, utf8_offset(&text, cursor) as isize);
    }

    fn text(&self) -> String {
        self.page.text()
    }

    /// "row:cursor" of the edited block, the caret in UTF-16 units ("-" when none).
    fn caret(&self) -> String {
        let row = self.page.editing_row();
        if row < 0 {
            return "-".into();
        }
        let text = self.page.vim_edit_text_of(row);
        format!(
            "{row}:{}",
            utf16_offset(&text, self.page.cursor_position().max(0) as usize)
        )
    }

    /// The caret in bytes ("row:byte").
    fn caret_bytes(&self) -> String {
        if self.page.editing_row() < 0 {
            return "-".into();
        }
        format!(
            "{}:{}",
            self.page.editing_row(),
            self.page.cursor_position()
        )
    }

    fn run(&mut self, keys: &str) -> String {
        self.vim.keys(&mut self.page, keys);
        self.text()
    }

    fn key(&mut self, k: i32, modifiers: u32, text: &str) -> bool {
        self.vim.key(&mut self.page, k, modifiers, text)
    }

    fn selected(&self, row: usize) -> bool {
        self.page.blocks().is_row_selected(row)
    }

    /// A source field for source mode (`QmlVimSession::sourceEdit`), with `text`.
    fn attach_source(&mut self, text: &str) -> Rc<RefCell<SourceTextEdit>> {
        let edit = Rc::new(RefCell::new(SourceTextEdit::new(text)));
        self.vim.attach_source(
            &mut self.page,
            Some(edit.clone() as Rc<RefCell<dyn SourceEdit>>),
        );
        edit
    }
}

/// The key code of a letter (`Qt::Key_X`).
fn letter(c: char) -> i32 {
    key::A + (c as i32 - 'A' as i32)
}

fn count_state(events: &[VimEvent]) -> usize {
    events
        .iter()
        .filter(|e| **e == VimEvent::StateChanged)
        .count()
}

/// The system's clipboard as the app's: a clipboard in memory for this test's thread.
fn install_clipboard() -> Rc<MemoryClipboard> {
    let c = Rc::new(MemoryClipboard::new());
    clipboard::set_clipboard(Some(c.clone() as Rc<dyn Clipboard>));
    c.set_text("", ClipboardMode::Clipboard);
    c
}

const THREE: &str = "- jeden\n- dwa\n- trzy\n";

/// (name, content, row, cursor, keys, after, caret) — cursors and carets in UTF-16 units.
const BLOCKS: &[(&str, &str, isize, usize, &str, &str, &str)] = &[
    ("x", "- Zażółć gęślą\n", 0, 0, "x", "- ażółć gęślą\n", "0:0"),
    (
        "dw",
        "- Zażółć gęślą jaźń\n",
        0,
        0,
        "dw",
        "- gęślą jaźń\n",
        "0:0",
    ),
    (
        "cw",
        "- Zażółć gęślą\n",
        0,
        0,
        "cwŻółw<Esc>",
        "- Żółw gęślą\n",
        "0:3",
    ),
    (
        "cw last word",
        "- Zażółć gęślą\n",
        0,
        7,
        "cwjaźń<Esc>",
        "- Zażółć jaźń\n",
        "0:10",
    ),
    (
        "ciw first word",
        "- Zażółć gęślą\n",
        0,
        2,
        "ciwŻółw<Esc>",
        "- Żółw gęślą\n",
        "0:3",
    ),
    (
        "dw first word",
        "- Zażółć gęślą\n",
        0,
        0,
        "dw",
        "- gęślą\n",
        "0:0",
    ),
    (
        "ciw in a task",
        "- [ ] kupić mleko\n",
        0,
        7,
        "ciwmasło<Esc>",
        "- [ ] kupić masło\n",
        "0:10",
    ),
    ("A", "- ab\n", 0, 0, "A!<Esc>", "- ab!\n", "0:2"),
    ("dd", THREE, 1, 0, "dd", "- jeden\n- trzy\n", "1:0"),
    ("dd last", THREE, 2, 0, "dd", "- jeden\n- dwa\n", "1:0"),
    ("2dd", THREE, 0, 0, "2dd", "- trzy\n", "0:0"),
    ("dj", THREE, 0, 0, "dj", "- trzy\n", "0:0"),
    ("dG", THREE, 1, 0, "dG", "- jeden\n", "0:0"),
    (
        "yyp",
        THREE,
        0,
        0,
        "yyp",
        "- jeden\n- jeden\n- dwa\n- trzy\n",
        "1:0",
    ),
    (
        "yyP",
        THREE,
        1,
        0,
        "yyP",
        "- jeden\n- dwa\n- dwa\n- trzy\n",
        "1:0",
    ),
    (
        "yyp task",
        "- [ ] zadanie\n",
        0,
        0,
        "yyp",
        "- [ ] zadanie\n- [ ] zadanie\n",
        "1:0",
    ),
    ("ddp", THREE, 0, 0, "ddp", "- dwa\n- jeden\n- trzy\n", "1:0"),
    ("J", "- ab\n- cd\n", 0, 0, "J", "- ab cd\n", "0:2"),
    (
        "J paragraphs",
        "Pierwszy akapit.\n\nDrugi.\n",
        0,
        0,
        "J",
        "Pierwszy akapit. Drugi.\n",
        "0:16",
    ),
    (
        "o",
        THREE,
        0,
        0,
        "onowy<Esc>",
        "- jeden\n- nowy\n- dwa\n- trzy\n",
        "1:3",
    ),
    (
        "o task",
        "- [ ] a\n",
        0,
        0,
        "ob<Esc>",
        "- [ ] a\n- [ ] b\n",
        "1:0",
    ),
    (
        "O",
        THREE,
        1,
        0,
        "Onowy<Esc>",
        "- jeden\n- nowy\n- dwa\n- trzy\n",
        "1:3",
    ),
    (
        "O first",
        THREE,
        0,
        0,
        "Onowy<Esc>",
        "- nowy\n- jeden\n- dwa\n- trzy\n",
        "0:3",
    ),
    (">>", THREE, 1, 0, ">>", "- jeden\n\t- dwa\n- trzy\n", "1:0"),
    ("<<", "- a\n\t- b\n", 1, 0, "<<", "- a\n- b\n", "1:0"),
    (
        ">j",
        THREE,
        1,
        0,
        ">j",
        "- jeden\n\t- dwa\n\t- trzy\n",
        "1:0",
    ),
    (
        "i Enter splits",
        "- abcd\n",
        0,
        2,
        "i<CR><Esc>",
        "- ab\n- cd\n",
        "1:0",
    ),
    (
        "p charwise with a line break",
        "- ab\n- x\n",
        0,
        0,
        "vjy$p",
        "- abab\n- x\n- x\n",
        "0:2",
    ),
    (
        "vjd joins blocks",
        "- abc\n- def\n",
        0,
        1,
        "vjd",
        "- af\n",
        "0:1",
    ),
    ("Vjd", THREE, 0, 0, "Vjd", "- trzy\n", "0:0"),
    (
        ":%s",
        "- ala ma\n- kota ala\n",
        0,
        0,
        ":%s/ala/Ola/g<CR>",
        "- Ola ma\n- kota Ola\n",
        "1:0",
    ),
    (
        ":s on the line",
        "- a a\n- a\n",
        0,
        0,
        ":s/a/b/<CR>",
        "- b a\n- a\n",
        "0:0",
    ),
    ("r Polish", "- kot\n", 0, 1, "rą", "- kąt\n", "0:1"),
    ("~", "- żółw\n", 0, 0, "4~", "- ŻÓŁW\n", "0:3"),
    (
        "heading",
        "# Tytuł\n\nTekst\n",
        0,
        0,
        "jcwSłowo<Esc>",
        "# Tytuł\n\nSłowo\n",
        "1:4",
    ),
    // A line of a code block is a line of its text.
    (
        "dd in code",
        "```js\nlet a = 1\nlet b = 2\nlet c = 3\n```\n",
        0,
        10,
        "dd",
        "```js\nlet a = 1\nlet c = 3\n```\n",
        "0:10",
    ),
    (
        "o in code",
        "```js\n  a\n```\n",
        0,
        0,
        "ob<Esc>",
        "```js\n  a\n  b\n```\n",
        "0:6",
    ),
    (
        "yyp in code",
        "```\nx\ny\n```\n",
        0,
        0,
        "yyp",
        "```\nx\nx\ny\n```\n",
        "0:2",
    ),
    (
        ">> in code",
        "```\nx\ny\n```\n",
        0,
        2,
        ">>",
        "```\nx\n\ty\n```\n",
        "0:3",
    ),
    (
        "dd whole code block",
        "- a\n\n```\nx\n```\n",
        1,
        0,
        "dd",
        "- a\n\n",
        "0:0",
    ),
    (
        "J in code",
        "```\nx\n  y\n```\n",
        0,
        0,
        "J",
        "```\nx y\n```\n",
        "0:1",
    ),
    // Numbers, sentences.
    (
        "C-a",
        "- zadanie 5 z 9\n",
        0,
        0,
        "<C-a>",
        "- zadanie 6 z 9\n",
        "0:8",
    ),
    (
        "C-x count",
        "- [ ] kupić 12 jaj\n",
        0,
        0,
        "5<C-x>",
        "- [ ] kupić 7 jaj\n",
        "0:6",
    ),
    (
        "C-a a date",
        "- 2026-11-23 spotkanie\n",
        0,
        5,
        "<C-a>",
        "- 2026-12-23 spotkanie\n",
        "0:6",
    ),
    (
        "C-a only in this block",
        "- a\n- 7\n",
        0,
        0,
        "<C-a>",
        "- a\n- 7\n",
        "0:0",
    ),
    (
        "V C-a over blocks",
        "- 1\n- 2\n- x\n- 3\n",
        0,
        0,
        "VGg<C-a>",
        "- 2\n- 4\n- x\n- 6\n",
        "0:0",
    ),
    (
        ")",
        "- Pierwsze zdanie. Drugie zdanie.\n",
        0,
        0,
        ")",
        "- Pierwsze zdanie. Drugie zdanie.\n",
        "0:17",
    ),
    (
        ") into the next block",
        "- Zażółć.\n- Gęślą.\n",
        0,
        0,
        "))",
        "- Zażółć.\n- Gęślą.\n",
        "1:5",
    ),
    (
        "das",
        "- Pierwsze zdanie. Drugie zdanie.\n",
        0,
        20,
        "das",
        "- Pierwsze zdanie.\n",
        "0:15",
    ),
    (
        "cis",
        "- Pierwsze zdanie. Drugie zdanie.\n",
        0,
        0,
        "cisNowe.<Esc>",
        "- Nowe. Drugie zdanie.\n",
        "0:4",
    ),
    (
        "das over blocks",
        "- Ala ma\n- kota. Ola ma psa.\n",
        0,
        0,
        "das",
        "- Ola ma psa.\n",
        "0:0",
    ),
];

#[test]
fn blocks() {
    let mut failures = Vec::new();
    for &(name, content, row, cursor, keys, after, caret) in BLOCKS {
        let mut e = Editor::new(content);
        e.at(row, cursor);
        let text = e.run(keys);
        if text != after
            || e.caret() != caret
            || e.vim.mode() != "normal"
            || !e.vim.command_line().is_empty()
        {
            failures.push(format!(
                "{name}: {text:?} caret {} (mode {}) — want {after:?} caret {caret}",
                e.caret(),
                e.vim.mode()
            ));
            continue;
        }
        // One undo step for the whole sequence's change (each test row is one change) — and back.
        if !keys.starts_with("yy")
            && !keys.starts_with("dd")
            && !keys.starts_with("vjy")
            && !keys.starts_with('j')
        {
            e.run("u");
            if e.text() != content {
                failures.push(format!("{name}: u gives {:?}", e.text()));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// The rows' carets in bytes (R5): the controller's caret is a byte offset (Polish letters are two
/// bytes, an emoji four).
#[test]
fn blocks_carets_in_bytes() {
    let rows: &[(&str, isize, usize, &str, &str, &str)] = &[
        (
            "- Zażółć gęślą\n",
            0,
            0,
            "cwŻółw<Esc>",
            "- Żółw gęślą\n",
            "0:6",
        ),
        (
            "- Zażółć gęślą\n",
            0,
            7,
            "cwjaźń<Esc>",
            "- Zażółć jaźń\n",
            "0:15",
        ),
        ("- 😀 żółw\n", 0, 0, "w", "- 😀 żółw\n", "0:5"),
        ("- 😀😀 kot\n", 0, 0, "x", "- 😀 kot\n", "0:0"),
        ("- a😀b\n", 0, 0, "$", "- a😀b\n", "0:5"),
        ("- a😀b\n", 0, 0, "lr!", "- a!b\n", "0:1"),
        ("- żółw\n- 😀x\n", 0, 3, "j", "- żółw\n- 😀x\n", "1:4"),
    ];
    for &(content, row, cursor, keys, after, caret) in rows {
        let mut e = Editor::new(content);
        e.at(row, cursor);
        assert_eq!(e.run(keys), after, "{keys} on {content:?}");
        assert_eq!(e.caret_bytes(), caret, "{keys} on {content:?}");
        if keys != "w" && keys != "$" && keys != "j" {
            e.run("u");
            assert_eq!(e.text(), content);
        }
    }
}

#[test]
fn jk_keep_the_column() {
    let mut e = Editor::new("- Zażółć gęślą\n- ab\n- jaźń długa\n");
    e.at(0, 5);
    e.run("j");
    assert_eq!(e.caret(), "1:1");
    e.run("j");
    assert_eq!(e.caret(), "2:5");
    e.run("kk");
    assert_eq!(e.caret(), "0:5");
    e.run("$j");
    assert_eq!(e.caret(), "1:1");
    e.run("j");
    assert_eq!(e.caret(), "2:9");
    // A click elsewhere: that column is the one kept.
    e.at(0, 2);
    e.run("jj");
    assert_eq!(e.caret(), "2:2");
    // gg / G, on the page's edges nothing moves.
    e.run("G");
    assert_eq!(e.caret(), "2:0");
    e.run("j");
    assert_eq!(e.caret(), "2:0");
    e.run("gg");
    assert_eq!(e.caret(), "0:0");
    e.run("k");
    assert_eq!(e.caret(), "0:0");
    // w goes on into the next block.
    e.run("ww");
    assert_eq!(e.caret(), "1:0");
    e.run("b");
    assert_eq!(e.caret(), "0:7");
}

#[test]
fn counts_across_blocks() {
    let mut e = Editor::new("- 1\n- 2\n- 3\n- 4\n- 5\n- 6\n");
    e.at(0, 0);
    e.run("3j");
    assert_eq!(e.caret(), "3:0");
    e.run("2k");
    assert_eq!(e.caret(), "1:0");
    e.run("3dd");
    assert_eq!(e.text(), "- 1\n- 5\n- 6\n");
    e.run("5G"); // past the end: the last
    assert_eq!(e.caret(), "2:0");
    e.run(":1<CR>");
    assert_eq!(e.caret(), "0:0");
}

#[test]
fn undo_is_one_step_per_change() {
    let mut e = Editor::new("- Zażółć gęślą jaźń\n- drugi\n");
    e.at(0, 0);
    e.run("cwŻółty<Esc>");
    assert_eq!(e.text(), "- Żółty gęślą jaźń\n- drugi\n");
    e.run("onowy<CR>i jeszcze<Esc>");
    assert_eq!(
        e.text(),
        "- Żółty gęślą jaźń\n- nowy\n- i jeszcze\n- drugi\n"
    );
    e.run("u"); // the o with its typing and its Enter
    assert_eq!(e.text(), "- Żółty gęślą jaźń\n- drugi\n");
    e.run("u"); // the cw with its typing
    assert_eq!(e.text(), "- Zażółć gęślą jaźń\n- drugi\n");
    assert!(!e.page.can_undo());
    e.run("u");
    assert_eq!(e.vim.message(), "Already at the oldest change");
    assert!(e.vim.message_error());
    e.run("<C-r>");
    assert_eq!(e.text(), "- Żółty gęślą jaźń\n- drugi\n");
    e.run("<C-r>");
    assert_eq!(
        e.text(),
        "- Żółty gęślą jaźń\n- nowy\n- i jeszcze\n- drugi\n"
    );
    // The editor's own Ctrl+Z steps the same history.
    e.page.undo();
    assert_eq!(e.text(), "- Żółty gęślą jaźń\n- drugi\n");
    // A substitution over every block: one step.
    e.run(":%s/ź/rz/g<CR>");
    assert_eq!(e.text(), "- Żółty gęślą jarzń\n- drugi\n");
    e.run("u");
    assert_eq!(e.text(), "- Żółty gęślą jaźń\n- drugi\n");
}

#[test]
fn dot_repeat_over_blocks() {
    let mut e = Editor::new("- a\n- b\n- c\n- d\n");
    e.at(0, 0);
    e.run("dd.");
    assert_eq!(e.text(), "- c\n- d\n");
    e.run("A!<Esc>j.");
    assert_eq!(e.text(), "- c!\n- d!\n");
    e.run("gg>>j.");
    assert_eq!(e.text(), "- c!\n\t- d!\n");
}

#[test]
fn visual_over_blocks() {
    let mut e = Editor::new("- jeden\n- dwa\n- trzy\n- cztery\n");
    e.at(1, 0);
    e.run("V");
    assert_eq!(e.vim.mode(), "visualLine");
    // One block: its text is selected in the block.
    assert_eq!(e.vim.page_buffer().shown_selection_row(), 1);
    assert_eq!(e.page.selection_count(), 0);
    e.run("j");
    // Two blocks: drawn as selected while the caret's block stays edited (no block selection of
    // the editor's: no tools, no subtrees).
    assert_eq!(e.page.selection_count(), 0);
    assert_eq!(e.caret(), "2:0");
    assert!(e.selected(1));
    assert!(e.selected(2));
    assert!(!e.selected(3));
    assert!(e.vim.owns_block_selection(&e.page));
    e.run("y");
    assert_eq!(e.vim.mode(), "normal");
    assert!(!e.selected(1));
    assert!(!e.selected(2));
    assert_eq!(e.caret(), "1:0");
    e.run("Gp");
    assert_eq!(
        e.text(),
        "- jeden\n- dwa\n- trzy\n- cztery\n- dwa\n- trzy\n"
    );
    e.run("ggjVj>");
    assert_eq!(
        e.text(),
        "- jeden\n\t- dwa\n\t- trzy\n- cztery\n- dwa\n- trzy\n"
    );
    e.run("u");
    assert_eq!(
        e.text(),
        "- jeden\n- dwa\n- trzy\n- cztery\n- dwa\n- trzy\n"
    );
    e.run("ggVjjd");
    assert_eq!(e.text(), "- cztery\n- dwa\n- trzy\n");
    // Esc in visual mode: the band goes, the caret stays where it was moved.
    e.run("Vj<Esc>");
    assert!(!e.selected(0));
    assert!(!e.selected(1));
    assert_eq!(e.caret(), "1:0");
    // A parent with its children open: V takes its line only (the children are lines of their own).
    let mut p = Editor::new("- rodzic\n  - dziecko\n- dalej\n");
    p.at(0, 0);
    p.run("V");
    assert!(!p.selected(1));
    p.run("jd");
    assert_eq!(p.text(), "- dalej\n");
}

#[test]
fn visual_in_one_block() {
    let mut e = Editor::new("- Zażółć gęślą\n");
    e.at(0, 0);
    e.run("ve");
    assert_eq!(e.vim.mode(), "visual");
    let text = e.page.vim_edit_text_of(0);
    let b = |units: usize| utf8_offset(&text, units) as isize;
    assert_eq!(e.vim.page_buffer().shown_selection_row(), 0);
    assert_eq!(e.vim.page_buffer().shown_selection_anchor(), 0);
    assert_eq!(e.vim.page_buffer().shown_selection_cursor(), b(6)); // the word's last character included
    e.vim.take_events();
    e.run("o"); // the ends swapped
    let shown: Vec<VimEvent> = e
        .vim
        .take_events()
        .into_iter()
        .filter(|ev| matches!(ev, VimEvent::TextSelectionRequested { .. }))
        .collect();
    assert_eq!(
        shown,
        vec![VimEvent::TextSelectionRequested {
            row: 0,
            anchor: b(6),
            cursor: 0
        }]
    );
    e.run("d");
    assert_eq!(e.text(), "- gęślą\n"); // (no blank after the marker: the text starts with the word)
    assert_eq!(e.vim.page_buffer().shown_selection_row(), -1);
}

#[test]
fn folded_blocks() {
    let content = "- rodzic\n  - dziecko\n  - drugie\n- dalej\n";
    {
        // An open parent: dd takes the block alone, its children move up.
        let mut e = Editor::new(content);
        e.at(0, 0);
        e.run("dd");
        assert_eq!(e.text(), "  - dziecko\n  - drugie\n- dalej\n"); // (as in the text)
    }
    {
        // A folded one is one line with what it hides: dd takes it all, j steps over it.
        let mut e = Editor::new(content);
        e.page.set_folded(0, true);
        e.at(0, 0);
        e.run("j");
        assert_eq!(e.caret(), "3:0");
        e.run("k");
        assert_eq!(e.caret(), "0:0");
        e.run("dd");
        assert_eq!(e.text(), "- dalej\n");
        e.run("u");
        assert_eq!(e.text(), content);
    }
    {
        // zc / zo / za fold the block.
        let mut e = Editor::new(content);
        e.at(0, 0);
        e.run("zc");
        assert!(e.page.blocks().is_collapsed(0));
        e.run("zo");
        assert!(!e.page.blocks().is_collapsed(0));
        e.run("za");
        assert!(e.page.blocks().is_collapsed(0));
        e.run("zR");
        assert!(!e.page.blocks().is_collapsed(0));
    }
    {
        // A folded block yanked brings its children along.
        let mut e = Editor::new(content);
        e.page.set_folded(0, true);
        e.at(0, 0);
        e.run("yyjp");
        assert_eq!(
            e.text(),
            "- rodzic\n  - dziecko\n  - drugie\n- dalej\n- rodzic\n  - dziecko\n  - drugie\n"
        );
    }
}

#[test]
fn tables_and_frontmatter() {
    let content = "---\ntytuł: Próba\n---\n- przed\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n- po\n";
    let mut e = Editor::new(content);
    let row = e.page.row_of_line(3);
    e.at(row, 0);
    let before = e.page.editing_row();
    e.run("gg");
    // The frontmatter is no line of Vim's: gg is the first block.
    assert_eq!(e.page.editing_row(), before);
    e.run("j");
    // A table is one line: it is selected, not edited.
    assert_eq!(e.page.editing_row(), -1);
    assert_eq!(e.page.selected_row(), before + 1);
    assert_eq!(
        e.page.blocks().view_at(e.page.selected_row() as usize),
        "table"
    );
    // That selection is Vim's caret: the list's keys do not take it over as visual line mode.
    assert!(e.vim.owns_block_selection(&e.page));
    e.vim.adopt_block_selection(&mut e.page);
    assert_eq!(e.vim.mode(), "normal");
    // Its text is not Vim's to change; dd takes the whole table.
    e.run("x");
    assert_eq!(e.text(), content);
    e.run("j");
    assert_eq!(e.page.editing_row(), before + 2);
    e.run("kdd");
    assert_eq!(e.text(), "---\ntytuł: Próba\n---\n- przed\n\n- po\n");
}

#[test]
fn block_ids_on_put() {
    // yy p: the copy has no id of its own (`((id))` must stay one block's); dd p is a move.
    let mut e = Editor::new("- blok ^abc123\n- inny\n");
    e.at(0, 0);
    e.run("yyp");
    assert_eq!(e.text(), "- blok ^abc123\n- blok\n- inny\n");
    e.run("ggddjp");
    assert_eq!(e.text(), "- blok\n- inny\n- blok ^abc123\n");
}

#[test]
fn registers_across_pages() {
    let clip = install_clipboard();
    let mut a = Editor::with_path("- z pierwszej strony\n", "A.md");
    let mut b = Editor::with_path("- druga\n", "B.md");
    a.at(0, 0);
    b.at(0, 0);
    a.run("\"qyy");
    b.run("\"qp");
    assert_eq!(b.text(), "- druga\n- z pierwszej strony\n");
    // "+ is the system clipboard: the blocks' Markdown.
    a.run("\"+yy");
    assert_eq!(
        clip.text(ClipboardMode::Clipboard),
        "- z pierwszej strony\n"
    );
    clip.set_text("- [ ] ze schowka\n", ClipboardMode::Clipboard);
    b.run("gg\"+P");
    assert_eq!(
        b.text(),
        "- [ ] ze schowka\n- druga\n- z pierwszej strony\n"
    );
}

#[test]
fn write_and_quit() {
    let mut e = Editor::new("- a\n");
    e.at(0, 0);
    e.vim.take_events();
    e.run("x:w<CR>");
    assert_eq!(e.host.file(PAGE), e.text());
    assert!(!e.page.dirty());
    assert_eq!(e.vim.message(), "Saved");
    let quits = |e: &mut Editor| -> Vec<bool> {
        e.vim
            .take_events()
            .into_iter()
            .filter_map(|ev| {
                if let VimEvent::QuitRequested(f) = ev {
                    Some(f)
                } else {
                    None
                }
            })
            .collect()
    };
    let mut all = quits(&mut e);
    e.run(":q<CR>");
    all.extend(quits(&mut e));
    assert_eq!(all, vec![false]);
    e.run(":q!<CR>");
    all.extend(quits(&mut e));
    assert_eq!(all.last(), Some(&true));
    e.run("ZZ");
    all.extend(quits(&mut e));
    assert_eq!(all.len(), 3);
    e.run(":wat<CR>");
    assert_eq!(e.vim.message(), "Not an editor command: wat");
}

#[test]
fn empty_page() {
    let mut e = Editor::with_path("", "Nowa.md");
    // A page of no blocks is one empty line; typing makes its first block.
    e.run("jkxdd");
    assert_eq!(e.text(), "");
    e.run("iPierwsze słowo<Esc>");
    assert!(e.text().contains("Pierwsze słowo"), "{:?}", e.text());
    // dd of the only block leaves one empty block (Vim's one empty line).
    e.run("dd");
    assert_eq!(e.page.blocks().count(), 1);
    assert_eq!(e.page.blocks().edit_text_at(0), "");
}

#[test]
fn off_changes_nothing() {
    let mut e = Editor::new("- abc\n");
    e.vim.set_enabled(&mut e.page, false);
    e.at(0, 0);
    assert!(!e.key(letter('X'), 0, "x"));
    assert!(!e.key(key::ESCAPE, 0, ""));
    assert_eq!(e.vim.mode(), "");
    assert_eq!(e.vim.status(), "");
    assert!(!e.vim.commands());
    assert!(!e.vim.typing());
    assert_eq!(e.text(), "- abc\n");
}

#[test]
fn modes_told() {
    let mut e = Editor::new("- abc\n");
    e.at(0, 0);
    e.vim.take_events();
    let mut state = 0;
    assert_eq!(e.vim.mode_label(), "NORMAL");
    assert!(e.vim.commands());
    e.run("i");
    assert_eq!(e.vim.mode(), "insert");
    assert_eq!(e.vim.status(), "-- INSERT --");
    assert!(e.vim.typing());
    assert!(!e.vim.commands());
    e.run("<Esc>2d");
    assert_eq!(e.vim.pending(), "2d");
    assert_eq!(e.vim.status(), "NORMAL  2d");
    e.run("<Esc>:s/a");
    assert_eq!(e.vim.command_line(), ":s/a");
    assert_eq!(e.vim.status(), ":s/a");
    e.run("<Esc>vl");
    assert_eq!(e.vim.status(), "-- VISUAL --");
    e.run("V");
    assert_eq!(e.vim.mode_label(), "VISUAL LINE");
    e.run("<Esc>/zzz<CR>");
    assert_eq!(e.vim.message(), "Not found: zzz");
    state += count_state(&e.vim.take_events());
    assert!(state >= 8, "{state}");
}

#[test]
fn adopt_selections() {
    let mut e = Editor::new("- jeden\n- dwa\n- trzy\n");
    // Blocks selected with the mouse or Shift+↓: Vim's keys act on them as a visual line selection.
    e.page.select_range(0, 1);
    e.vim.adopt_block_selection(&mut e.page);
    assert_eq!(e.vim.mode(), "visualLine");
    e.run("d");
    assert_eq!(e.text(), "- trzy\n");
    // A text selected with the mouse in a block.
    let mut f = Editor::new("- Zażółć gęślą\n");
    f.at(0, 0);
    let text = f.page.vim_edit_text_of(0);
    f.vim.adopt_text_selection(
        &mut f.page,
        0,
        utf8_offset(&text, 7),
        utf8_offset(&text, 12),
    );
    assert_eq!(f.vim.mode(), "visual");
    f.run("d");
    assert_eq!(f.text(), "- Zażółć \n");
}

#[test]
fn source_mode() {
    let mut e = Editor::new("- jeden\n- dwa\n");
    e.page.set_source_mode(true);
    let source = e.page.source_text();
    let edit = e.attach_source(&source);
    let text = |edit: &Rc<RefCell<SourceTextEdit>>| edit.borrow().text();
    e.vim.keys(&mut e.page, "dd");
    assert_eq!(text(&edit), "- dwa\n");
    e.vim.keys(&mut e.page, "u");
    assert_eq!(text(&edit), "- jeden\n- dwa\n");
    e.vim.keys(&mut e.page, "ggwcwżółw<Esc>");
    assert_eq!(text(&edit), "- żółw\n- dwa\n");
    assert_eq!(
        edit.borrow().cursor_position(),
        utf8_offset(&text(&edit), 5)
    );
    e.vim.keys(&mut e.page, "yyjp");
    assert_eq!(text(&edit), "- żółw\n- dwa\n- żółw\n");
    e.vim.keys(&mut e.page, ":%s/żółw/kot/g<CR>");
    assert_eq!(text(&edit), "- kot\n- dwa\n- kot\n");
    e.vim.keys(&mut e.page, "ggVjd");
    assert_eq!(text(&edit), "- kot\n");
    e.vim.keys(&mut e.page, ">>");
    assert_eq!(text(&edit), "\t- kot\n");
    e.vim.keys(&mut e.page, "A!<Esc>");
    assert_eq!(text(&edit), "\t- kot!\n");
    // Visual mode shows the field's own selection.
    e.vim.keys(&mut e.page, "0vl");
    assert_eq!(edit.borrow().selected_text(), "\t-");
    e.vim.keys(&mut e.page, "<Esc>");
    assert_eq!(edit.borrow().selected_text(), "");
    // Visual block: no selection of the field's, the lines' pieces for the source view to draw.
    edit.borrow_mut().set_text("\t- kot!\nżółw\nab\n");
    let t = text(&edit);
    let b = |units: &[usize]| {
        units
            .iter()
            .map(|&u| utf8_offset(&t, u))
            .collect::<Vec<_>>()
    };
    e.vim.keys(&mut e.page, "gg0l<C-v>jl");
    assert_eq!(edit.borrow().selected_text(), "");
    assert_eq!(e.vim.block_selection(), b(&[1, 3, 9, 11]));
    e.vim.keys(&mut e.page, "j");
    assert_eq!(e.vim.block_selection(), b(&[1, 3, 9, 11, 14, 15]));
    e.vim.keys(&mut e.page, "d");
    assert_eq!(text(&edit), "\tkot!\nżw\na\n");
    assert!(e.vim.block_selection().is_empty());
    e.vim.keys(&mut e.page, "u");
    edit.borrow_mut().set_text("\t- kot!\n");
    // The controller gets the text when it asks (SourceTextSync is the view's; here the field's
    // text is the source).
    e.page.set_source_text(&text(&edit));
    e.page.set_source_mode(false);
    assert_eq!(e.text(), "\t- kot!\n");
    // Out of source mode the keys are the blocks' again.
    e.at(0, 0);
    e.vim.keys(&mut e.page, "x");
    assert_eq!(e.text(), "\t- ot!\n");
}

#[test]
fn source_mode_undo() {
    let mut e = Editor::new("a\nb\n");
    e.page.set_source_mode(true);
    let edit = e.attach_source("jeden dwa\ntrzy");
    let text = || edit.borrow().text();
    // A change and its typing are one step; adjacent typing of two changes stays two.
    e.vim.keys(&mut e.page, "cwraz<Esc>");
    e.vim.keys(&mut e.page, "ax<Esc>");
    assert_eq!(text(), "razx dwa\ntrzy");
    e.vim.keys(&mut e.page, "u");
    assert_eq!(text(), "raz dwa\ntrzy");
    e.vim.keys(&mut e.page, "u");
    assert_eq!(text(), "jeden dwa\ntrzy");
    e.vim.keys(&mut e.page, "<C-r>");
    assert_eq!(text(), "raz dwa\ntrzy");
    e.vim.keys(&mut e.page, "<C-r>");
    assert_eq!(text(), "razx dwa\ntrzy");
    e.vim.keys(&mut e.page, "o4<CR>5<Esc>u");
    assert_eq!(text(), "razx dwa\ntrzy");
}

#[test]
fn macros_over_blocks() {
    // A macro plays the keys over blocks, one undo step for all of it.
    let mut e = Editor::new("- ala\n- ola\n- ela\n");
    e.at(0, 0);
    e.run("qqA!<Esc>jq");
    assert_eq!(e.text(), "- ala!\n- ola\n- ela\n");
    assert_eq!(e.vim.recording(), "");
    e.run("@q");
    assert_eq!(e.text(), "- ala!\n- ola!\n- ela\n");
    assert_eq!(e.caret(), "2:2");
    e.run("gg5@q"); // (the first block is done again, then the others; the last j fails)
    assert_eq!(e.text(), "- ala!!\n- ola!!\n- ela!\n");
    e.run("u"); // the whole of it
    assert_eq!(e.text(), "- ala!\n- ola!\n- ela\n");
    // A macro that splits blocks and types: the editor's Enter and its text.
    let mut f = Editor::new("- ab\n");
    f.at(0, 0);
    f.run("qqA<CR>x<Esc>q");
    assert_eq!(f.text(), "- ab\n- x\n");
    f.run("@q");
    assert_eq!(f.text(), "- ab\n- x\n- x\n");
    f.run("u");
    assert_eq!(f.text(), "- ab\n- x\n");
    // The status tells what is being recorded.
    let mut g = Editor::new("- a\n");
    g.at(0, 0);
    g.run("qw");
    assert_eq!(g.vim.recording(), "recording @w");
    assert!(g.vim.status().contains("recording @w"));
    g.run("q");
    assert_eq!(g.vim.recording(), "");
    // Recording ends with the setting (what was typed so far stays).
    g.run("qex");
    g.vim.set_enabled(&mut g.page, false);
    assert_eq!(g.vim.recording(), "");
    g.vim.set_enabled(&mut g.page, true);
    assert_eq!(g.vim.recording(), "");
    // A recursive macro runs to the end of the page.
    let mut h = Editor::new("- a\n- b\n- c\n- d\n");
    h.at(0, 0);
    h.run("qaqqaA.<Esc>j@aq@a");
    assert_eq!(h.text(), "- a.\n- b.\n- c.\n- d.\n");
    h.run("u");
    assert_eq!(h.text(), "- a.\n- b\n- c\n- d\n");
}

#[test]
fn jump_list_over_blocks() {
    let mut e = Editor::new("- ala\n- kot\n- ola\n- pies\n");
    e.at(1, 2);
    e.run("G<C-o>");
    assert_eq!(e.caret(), "1:2");
    e.run("<C-i>");
    assert_eq!(e.caret(), "3:0");
    // A block's place follows the block when a block above it goes.
    e.run("gg/ola<CR>ggdd<C-o>");
    assert_eq!(e.text(), "- kot\n- ola\n- pies\n");
    assert_eq!(e.caret(), "1:0");
}

#[test]
fn visual_block_over_blocks() {
    let mut e = Editor::new("- abc\n- def\n- g\n");
    e.at(0, 0);
    e.run("<C-v>j");
    assert_eq!(e.vim.mode(), "visualBlock");
    assert_eq!(e.vim.mode_label(), "VISUAL BLOCK");
    e.run("ld");
    assert_eq!(e.text(), "- c\n- f\n- g\n");
    e.run("u"); // one step
    assert_eq!(e.text(), "- abc\n- def\n- g\n");
    // I on every block reaching into it (the short third one is left), as one step.
    e.at(0, 1);
    e.run("<C-v>jjIX<Esc>");
    assert_eq!(e.text(), "- aXbc\n- dXef\n- g\n");
    e.run("u");
    assert_eq!(e.text(), "- abc\n- def\n- g\n");
}

#[test]
fn shortcuts_vim_owns() {
    let mut e = Editor::new("- ala\n- kot\n");
    e.at(0, 0);
    let ctrl = modifier::CONTROL;
    assert!(e.vim.owns_shortcut(letter('O'), ctrl)); // the jump list
    assert!(e.vim.owns_shortcut(letter('I'), ctrl));
    assert!(e.vim.owns_shortcut(letter('R'), ctrl)); // redo
    assert!(e.vim.owns_shortcut(key::BRACKET_LEFT, ctrl));
    assert!(e.vim.owns_shortcut(letter('V'), ctrl)); // visual block (the editor's paste gives way)
    assert!(e.vim.owns_shortcut(letter('Q'), ctrl));
    assert!(!e.vim.owns_shortcut(letter('K'), ctrl)); // the palette's
    assert!(!e.vim.owns_shortcut(letter('O'), ctrl | modifier::SHIFT));
    assert!(!e.vim.owns_shortcut(letter('O'), 0));
    assert!(!e.vim.owns_shortcut(letter('W'), ctrl));
    e.run(":");
    assert!(e.vim.owns_shortcut(letter('W'), ctrl)); // a word back in the command line
    assert!(!e.vim.owns_shortcut(letter('O'), ctrl));
    e.run("<Esc>v");
    assert!(!e.vim.owns_shortcut(letter('O'), ctrl)); // (visual mode: no jumps)
    assert!(e.vim.owns_shortcut(letter('A'), ctrl));
    e.run("<Esc>R");
    assert!(!e.vim.owns_shortcut(letter('A'), ctrl)); // the editor's select all
    e.run("<Esc>i");
    assert!(!e.vim.owns_shortcut(letter('R'), ctrl)); // insert mode: none
    assert!(!e.vim.owns_shortcut(letter('V'), ctrl)); // (paste)
    e.run("<Esc>");
    e.vim.set_enabled(&mut e.page, false);
    assert!(!e.vim.owns_shortcut(letter('R'), ctrl));
}

#[test]
fn global_over_blocks() {
    let mut e = Editor::new("- ala\n- kot\n- ola\n- pies\n- ela\n");
    e.at(0, 0);
    e.run(":g/la/d<CR>");
    assert_eq!(e.text(), "- kot\n- pies\n");
    e.run("u"); // one step
    assert_eq!(e.text(), "- ala\n- kot\n- ola\n- pies\n- ela\n");
    e.run("gg:v/la/s/$/?/<CR>"); // a pattern: "$" is each block's end
    assert_eq!(e.text(), "- ala\n- kot?\n- ola\n- pies?\n- ela\n");
    e.run(":g/la/normal A!<CR>");
    assert_eq!(e.text(), "- ala!\n- kot?\n- ola!\n- pies?\n- ela!\n");
    e.run("u");
    assert_eq!(e.text(), "- ala\n- kot?\n- ola\n- pies?\n- ela\n");
    e.run(":g/^\\(k\\|p\\)/s/?$//<CR>"); // groups and ^ in a block's text
    assert_eq!(e.text(), "- ala\n- kot\n- ola\n- pies\n- ela\n");
    // The marked blocks are followed: a command that removes the first block does not shift the rest.
    let mut f = Editor::new("- h\n- x1\n- x2\n- x3\n");
    f.at(0, 0);
    f.run(":g/x/normal ggdd<CR>");
    assert_eq!(f.text(), "- x3\n");
    f.run("u");
    assert_eq!(f.text(), "- h\n- x1\n- x2\n- x3\n");
    // :normal over a range of blocks.
    let mut g = Editor::new("- a\n- b\n- c\n");
    g.at(0, 0);
    g.run(":2,3norm Ax<CR>");
    assert_eq!(g.text(), "- a\n- bx\n- cx\n");
    // Folded blocks are lines of their own: a match in what a fold hides is not a line.
    let mut h = Editor::new("- a\n  - hidden x\n- b x\n");
    h.at(0, 0);
    h.run("zc:g/x/d<CR>");
    assert_eq!(h.text(), "- a\n  - hidden x\n");
}

#[test]
fn view_lines_over_blocks() {
    // Rows: 0 a, 1 b, 2 d, 3 a code block of two lines, 4 e, 5 f.
    let mut e = Editor::new("- a\n- b\n- d\n```\nx\ny\n```\n- e\n- f\n");
    let asked = Rc::new(Cell::new(0));
    // The view shows rows 1-3 (the code block is the last of them).
    let a = asked.clone();
    e.vim.set_view_provider(Some(Box::new(move || {
        a.set(a.get() + 1);
        Some((1, 3))
    })));
    e.at(0, 0);
    e.run("H");
    assert_eq!(asked.get(), 1);
    assert_eq!(e.caret(), "1:0");
    e.run("L");
    assert_eq!(e.caret(), "3:2"); // the last line of the code block
    e.run("M");
    assert_eq!(e.caret(), "2:0");
    e.run("2H");
    assert_eq!(e.caret(), "2:0");
    e.run("LH``"); // H is a jump
    assert_eq!(e.caret(), "3:2");
    // An editor that cannot tell where the view is: nothing moves.
    e.vim.set_view_provider(None);
    e.at(2, 0);
    e.run("H");
    assert_eq!(e.caret(), "2:0");
    // As an operator: the lines of the view.
    e.vim.set_view_provider(Some(Box::new(|| Some((0, 1)))));
    e.at(0, 0);
    e.run("dL");
    assert_eq!(e.text(), "- d\n```\nx\ny\n```\n- e\n- f\n");
}

#[test]
fn source_mode_more() {
    let mut e = Editor::new("a\nb\n");
    e.page.set_source_mode(true);
    let edit = e.attach_source("a1\nb\nc\nd\ne");
    let set_text = |t: &str| {
        let mut ed = edit.borrow_mut();
        ed.set_text(t);
        ed.set_cursor_position(0);
    };
    let text = || edit.borrow().text();
    let cursor = || edit.borrow().cursor_position();
    // H M L: the positions the view starts and ends at are in lines 1 and 3.
    e.vim.set_view_provider(Some(Box::new(|| Some((3, 7)))));
    e.vim.keys(&mut e.page, "H");
    assert_eq!(cursor(), 3);
    e.vim.keys(&mut e.page, "L");
    assert_eq!(cursor(), 7);
    e.vim.keys(&mut e.page, "M");
    assert_eq!(cursor(), 5);
    // Numbers and sentences in the text.
    set_text("Zażółć 41 gęślą. Jaźń.\nx");
    e.vim.keys(&mut e.page, "<C-a>");
    assert_eq!(text(), "Zażółć 42 gęślą. Jaźń.\nx");
    e.vim.keys(&mut e.page, "0)");
    assert_eq!(cursor(), utf8_offset(&text(), 17));
    e.vim.keys(&mut e.page, ")");
    assert_eq!(cursor(), utf8_offset(&text(), 23));
    // :g on the text: the marked lines are followed through the edits, all of it is one undo step.
    set_text("h\nx1\nx2\nx3");
    e.vim.keys(&mut e.page, ":g/x/normal ggdd<CR>");
    assert_eq!(text(), "x3");
    e.vim.keys(&mut e.page, "u");
    assert_eq!(text(), "h\nx1\nx2\nx3");
    e.vim.keys(&mut e.page, ":g/x/s/x/y/<CR>");
    assert_eq!(text(), "h\ny1\ny2\ny3");
    e.vim.keys(&mut e.page, "u");
    assert_eq!(text(), "h\nx1\nx2\nx3");
    e.vim.keys(&mut e.page, ":g!/x/d<CR>");
    assert_eq!(text(), "x1\nx2\nx3");
    // A macro in the text, one undo step.
    e.vim.keys(&mut e.page, "ggqqA!<Esc>jq2@q");
    assert_eq!(text(), "x1!\nx2!\nx3!");
    e.vim.keys(&mut e.page, "u");
    assert_eq!(text(), "x1!\nx2\nx3");
}

fn median(mut v: Vec<u128>) -> u128 {
    v.sort_unstable();
    v[v.len() / 2]
}

/// docs/PERFORMANCE.md "Budgets": a keystroke → frame under 16 ms (p95) on a 5000-block page. A
/// motion of Vim reads the page's lines once after a change, a key that only moves the caret reads
/// nothing again; insert mode costs a comparison. (Wall-clock time: the budgets are scaled by
/// `BRULION_TEST_SLOWDOWN`, 4 in a debug build and 1 in a release one by default.)
#[test]
fn normal_mode_key_cost() {
    use std::time::Instant;
    let mut content = String::new();
    for i in 0..5000 {
        content.push_str(&format!("- Wiersz numer {i} z tekstem zażółć gęślą jaźń\n"));
    }
    let mut e = Editor::new(&content);
    e.at(2500, 3);
    e.run("j"); // the lines are read
    let (mut moves, mut edits, mut keystrokes, mut typing) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for i in 0..40 {
        let t = Instant::now();
        e.vim.keys(&mut e.page, if i % 2 == 1 { "k" } else { "j" });
        moves.push(t.elapsed().as_nanos());
        let t = Instant::now();
        e.vim.keys(&mut e.page, "x"); // a change: the lines are read again at the next key
        edits.push(t.elapsed().as_nanos());
    }
    // The same edits as typing makes them (the editor's keystroke: set_edit_text) — x costs what a
    // keystroke in that block costs.
    for i in 0..40 {
        let row = 2500 + (i % 2);
        let text = e.page.vim_edit_text_of(row);
        let t = Instant::now();
        let rest = &text[text.chars().next().map_or(0, char::len_utf8)..];
        e.page.set_edit_text(row, rest, 0);
        keystrokes.push(t.elapsed().as_nanos());
    }
    e.run("i");
    for _ in 0..40 {
        let t = Instant::now();
        assert!(!e.key(letter('A'), 0, "a"));
        typing.push(t.elapsed().as_nanos());
    }
    e.run("<Esc>");
    // (A debug build is the C++ reference build's slowdown: 4, as its BRULION_TEST_SLOWDOWN.)
    let default_slow = if cfg!(debug_assertions) { 4 } else { 1 };
    let slow: u128 = std::env::var("BRULION_TEST_SLOWDOWN")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(default_slow);
    let (moves, edits, keystrokes, typing) = (
        median(moves),
        median(edits),
        median(keystrokes),
        median(typing),
    );
    eprintln!(
        "5000 blocks — Vim key, median: move {:.2} ms, x {:.2} ms (a keystroke there {:.2} ms); insert mode's own {:.4} ms",
        moves as f64 / 1e6,
        edits as f64 / 1e6,
        keystrokes as f64 / 1e6,
        typing as f64 / 1e6
    );
    assert!(
        edits < 2 * keystrokes + 2_000_000 * slow,
        "x must cost what a keystroke costs"
    );
    assert!(moves < 16_000_000 * slow, "a motion must fit into a frame");
    assert!(
        edits < 50_000_000 * slow,
        "an edit must cost no more than Enter"
    );
    assert!(
        typing < 100_000 * slow,
        "insert mode must cost typing nothing"
    );
}

// --- Differences from the C++ (the session is given its controller per call) ------------------

/// A call with another controller is the C++'s setController(): normal mode, the other page's
/// lines (an insert in progress on the old page ends there without joining its steps: that page
/// is not given).
#[test]
fn another_controller_is_set_controller() {
    let mut a = Editor::with_path("- pierwsza żółw\n", "A.md");
    let mut b = Editor::with_path("- druga\n", "B.md");
    a.at(0, 0);
    b.at(0, 0);
    a.run("i");
    assert_eq!(a.vim.mode(), "insert");
    a.vim.take_events();
    // a's session now gets b's page.
    a.vim.keys(&mut b.page, "x");
    assert!(a.vim.take_events().contains(&VimEvent::ControllerChanged));
    assert_eq!(a.vim.mode(), "normal");
    assert_eq!(b.text(), "- ruga\n");
    assert_eq!(a.text(), "- pierwsza żółw\n");
}

/// Another page in the same controller (pathChanged): normal mode, no marks of the last page.
#[test]
fn another_page_forgets_marks() {
    let mut e = Editor::new("- ala\n- kot\n");
    e.host.set_file("Inna.md", "- pies\n- żółw\n");
    e.at(1, 0);
    e.run("ma");
    e.page.set_path("Inna.md");
    e.at(0, 0);
    e.run("'a");
    assert_eq!(e.vim.message(), "Mark not set: a");
    assert_eq!(e.caret(), "0:0");
}

/// A selection made with the mouse: `to` is a byte offset after the last selected character (the
/// C++'s `to - 1` is the last UTF-16 unit; here the start of the character before `to`).
#[test]
fn adopted_selection_ends_after_a_character() {
    let mut e = Editor::new("- a😀b żółw\n");
    e.at(0, 0);
    // "😀b" selected: bytes [1, 6).
    e.vim
        .adopt_text_selection(&mut e.page, 0, 1, 1 + "😀b".len());
    assert_eq!(e.vim.mode(), "visual");
    e.run("d");
    assert_eq!(e.text(), "- a żółw\n");
    // In source mode: text positions.
    let mut s = Editor::new("a\n");
    s.page.set_source_mode(true);
    let edit = s.attach_source("x ąę😀 y");
    s.vim
        .adopt_source_selection(&mut s.page, 2, 2 + "ąę😀".len());
    assert_eq!(s.vim.mode(), "visual");
    s.vim.keys(&mut s.page, "d");
    assert_eq!(edit.borrow().text(), "x  y");
}

/// What the differential test found where brulion-vim differed from the C++ (now as the C++; the
/// rows are its answers): `;` after `t` from a character outside the BMP, `.` of R ending inside a
/// flag, R typing a blank at a list item's start, `"A` appending lines to a charwise register, j
/// onto a ZWJ sequence.
#[test]
fn cpp_answers_the_port_once_missed() {
    // (content, row, cursor, keys, text, caret in UTF-16)
    let family = "- 2026-11-23\n- 👨\u{200d}👩\u{200d}👧\n";
    let rows: &[(&str, isize, usize, &str, &str, &str)] = &[
        ("- 👍 > a > b\n", 0, 0, "t ;;", "- 👍 > a > b\n", "0:0"),
        ("- a > 😀> b\n", 0, 9, "T>,", "- a > 😀> b\n", "0:7"),
        (
            "- żółw 🇵🇱 1\n- xyzxyzxyzxyz\n",
            1,
            0,
            "R)żółwdd%<Esc>k0.",
            "- )żółwdd% 1\n- )żółwdd%zxyz\n",
            "0:7",
        ),
        ("- nïve 2026\n", 0, 0, "R x", "- ïxe 2026\n", "0:2"),
        (
            "- a\n- b\n",
            0,
            0,
            "\"ayiwj\"Ayy\"ap",
            "- a\n- b\n- a\n  b\n- b\n",
            "2:0",
        ),
        (family, 0, 10, "j", family, "1:0"),
    ];
    for &(content, row, cursor, keys, text, caret) in rows {
        let mut e = Editor::new(content);
        e.at(row, cursor);
        assert_eq!(e.run(keys), text, "{keys} on {content:?}");
        assert_eq!(e.caret(), caret, "{keys} on {content:?}");
    }
}
