//! Property tests of Vim over the page and over source mode's text: random key sequences over
//! Polish and emoji pages keep the page valid (its text read back the same by a document, every
//! caret at a character boundary, the lines of the buffer the blocks' lines) and `u` back to the
//! start gives the exact bytes back.

use std::cell::RefCell;
use std::rc::Rc;

use brulion_app_editor::controller::PageController;
use brulion_app_editor::fake_host::FakeEditorHost;
use brulion_app_editor::host::EditorHost;
use brulion_app_editor::vimsession::VimSession;
use brulion_app_editor::vimsourcebuffer::{SourceEdit, SourceTextEdit};
use brulion_markdown::BlockDocument;
use proptest::prelude::*;

const PAGES: &[&str] = &[
    "- Zażółć gęślą jaźń\n- 😀 żółw 🦕\n\t- dziecko ąę\n- ŁÓDŹ 12 jaj\n",
    "# Tytuł żółwia\n\nAkapit z 👩‍👩‍👧 i ą.\n\n```js\nlet ż = 1\n  ćma\n```\n\n> cytat ę\n> drugi\n",
    "- [ ] kupić mleko 🥛\n- [x] zrobione\n\t- ź\n- 2026-11-23 spotkanie\n",
    "",
    "Pierwsze zdanie. Drugie 🇵🇱 zdanie.\n\n- a\u{301}b e\u{328}\n",
];

const TOKENS: &[&str] = &[
    "h",
    "j",
    "k",
    "l",
    "w",
    "b",
    "e",
    "0",
    "$",
    "gg",
    "G",
    "x",
    "X",
    "dd",
    "yy",
    "p",
    "P",
    "J",
    "~",
    "u",
    "<C-r>",
    ".",
    "dw",
    "cw",
    "D",
    "C",
    "o",
    "O",
    "A",
    "I",
    "i",
    "a",
    ">>",
    "<<",
    "rą",
    "r😀",
    "vjd",
    "Vjd",
    "Vy",
    "<C-v>jld",
    "<C-v>jIż<Esc>",
    "viwy",
    "ciw",
    "das",
    ":s/a/ż/g<CR>",
    ":%s/ó/o/<CR>",
    ":g/ż/d<CR>",
    "<C-a>",
    "5<C-x>",
    "3x",
    "2j",
    "zc",
    "zo",
    "yyp",
    "ddp",
    "fż",
    "t ",
    ";",
    "<Esc>",
    "<CR>",
    "<BS>",
    "żółw",
    "😀",
    " ",
    "ab",
    "ą",
    "\"ayy",
    "\"ap",
    "qqxjq",
    "@q",
    "*",
    "n",
    "%",
    "dap",
    "yiw",
    "gUiw",
    "guu",
    ">j",
    "<k",
    "R",
    "Rźń<Esc>",
];

fn keys() -> impl Strategy<Value = Vec<&'static str>> {
    prop::collection::vec(prop::sample::select(TOKENS.to_vec()), 0..30)
}

fn page_of(content: &str) -> (Rc<FakeEditorHost>, PageController) {
    let host = Rc::new(FakeEditorHost::new());
    host.set_file("Strona.md", content);
    let mut page = PageController::new();
    page.set_now("2026-11-20 18:30");
    page.set_save_delay(1_000_000);
    page.set_host(Some(host.clone() as Rc<dyn EditorHost>));
    page.set_path("Strona.md");
    (host, page)
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 96, ..ProptestConfig::default() })]

    #[test]
    fn keys_over_the_page_keep_it_and_undo_back(content in prop::sample::select(PAGES.to_vec()),
                                                 start in 0usize..6, column in 0usize..12,
                                                 keys in keys()) {
        let (_host, mut page) = page_of(content);
        let mut vim = VimSession::new();
        vim.set_enabled(&mut page, true);
        let rows = page.blocks().count();
        if rows > 0 {
            let row = (start % rows) as isize;
            let text = page.vim_edit_text_of(row);
            let at = brulion_vim::chars::floor_boundary(&text, column);
            page.start_editing(row, at as isize);
        }
        for k in &keys {
            vim.keys(&mut page, k);
            let row = page.editing_row();
            if row >= 0 {
                let edit = page.vim_edit_text_of(row);
                let caret = page.cursor_position();
                prop_assert!(caret >= 0 && edit.is_char_boundary(caret as usize),
                             "caret {} in {:?} after {:?}", caret, edit, keys);
            }
        }
        vim.keys(&mut page, "<Esc><Esc>");
        let text = page.text();
        prop_assert_eq!(BlockDocument::new(&text).text(), text.clone());
        // The buffer's lines are the visible blocks' lines.
        let lines: Vec<String> = page
            .vim_text_rows()
            .into_iter()
            .flat_map(|r| r.text.split('\n').map(str::to_owned).collect::<Vec<_>>())
            .collect();
        let buffer = vim.page_buffer();
        let count = buffer.line_count(&page);
        if !lines.is_empty() {
            prop_assert_eq!(count, lines.len());
            for (i, l) in lines.iter().enumerate() {
                prop_assert_eq!(&buffer.line(&page, i), l);
            }
        }
        // u back to the start: the exact bytes.
        let mut guard = 0;
        while page.can_undo() && guard < 2000 {
            vim.keys(&mut page, "u");
            guard += 1;
        }
        prop_assert_eq!(page.text(), content, "after {:?}", keys);
    }

    #[test]
    fn keys_over_the_source_keep_it_and_undo_back(content in prop::sample::select(PAGES.to_vec()),
                                                   keys in keys()) {
        let (_host, mut page) = page_of("- a\n");
        page.set_source_mode(true);
        let mut vim = VimSession::new();
        vim.set_enabled(&mut page, true);
        let edit = Rc::new(RefCell::new(SourceTextEdit::new(content)));
        vim.attach_source(&mut page, Some(edit.clone() as Rc<RefCell<dyn SourceEdit>>));
        for k in &keys {
            vim.keys(&mut page, k);
            let e = edit.borrow();
            let text = e.text();
            prop_assert!(text.is_char_boundary(e.cursor_position()), "after {:?}", keys);
            for p in vim.block_selection() {
                prop_assert!(text.is_char_boundary(p));
            }
        }
        vim.keys(&mut page, "<Esc><Esc>");
        let mut guard = 0;
        while edit.borrow().is_undo_available() && guard < 2000 {
            vim.keys(&mut page, "u");
            guard += 1;
        }
        prop_assert_eq!(edit.borrow().text(), content, "after {:?}", keys);
    }
}
