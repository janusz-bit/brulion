//! The differential test of Vim over the page against the C++ (R6): generated key scripts
//! (`tests/oracle/vim.py`) replayed by the real C++ `VimSession` + `PageController` +
//! `FakeEditorHost` (`tests/oracle/vim.cpp`, answers in `tests/qt_vim.txt.gz`) and by this crate;
//! after every token the page's text, the caret (the C++'s UTF-16 number:
//! [`PageController::cursor_position_utf16`]), the mode, the message and the selected rows must be
//! the same, and so must the text after `u` back to the start. Half of the scripts keep the
//! registers the ones before them left (the scripts run in order on one thread, as in the C++); a
//! third run in source mode, over the C++'s QML `TextEdit` and this crate's [`SourceTextEdit`]:
//! the field's text, caret, selected text and visual block after every token, the text after `u`
//! back to the start. [`WRONG_OUTLINES`] and [`WRONG_PLACES`] list where the C++ was wrong.

mod oracle_common;

use std::cell::RefCell;
use std::io::{BufRead, BufReader};
use std::rc::Rc;

use brulion_app_editor::controller::PageController;
use brulion_app_editor::fake_host::FakeEditorHost;
use brulion_app_editor::host::EditorHost;
use brulion_app_editor::vimsession::{VimSession, with_shared};
use brulion_app_editor::vimsourcebuffer::{SourceEdit, SourceTextEdit};
use brulion_text_offsets::utf16_offset;
use brulion_vim::Shared;
use oracle_common::{WrongAnswers, assert_all_met, is_listed};

const F: char = '\u{1f}';

fn hex_decode(s: &str) -> String {
    let bytes: Vec<u8> = (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
        .collect();
    String::from_utf8(bytes).expect("UTF-8")
}

/// The byte offset of UTF-16 position `units` of `text`; inside a surrogate pair after it (the
/// C++'s `snapToCharacter`).
fn snapped_utf8(text: &str, units: usize) -> usize {
    let mut seen = 0;
    for (i, c) in text.char_indices() {
        if seen >= units {
            return i;
        }
        seen += c.len_utf16();
        if seen > units {
            return i + c.len_utf8();
        }
    }
    text.len()
}

/// A source mode script: the content is the source field's text, the cursor its position.
fn run_source(f: &[&str]) -> Vec<String> {
    let host = Rc::new(FakeEditorHost::new());
    host.set_file("Strona.md", "- a\n");
    let mut page = PageController::new();
    page.set_now("2026-11-20 18:30");
    page.set_save_delay(1_000_000);
    page.set_host(Some(host.clone() as Rc<dyn EditorHost>));
    page.set_path("Strona.md");
    let mut vim = VimSession::new();
    vim.set_enabled(&mut page, true);
    page.set_source_mode(true);
    let edit = Rc::new(RefCell::new(SourceTextEdit::new(f[0])));
    let cursor: usize = f[2].parse().unwrap();
    edit.borrow_mut()
        .set_cursor_position(snapped_utf8(f[0], cursor));
    vim.attach_source(&mut page, Some(edit.clone() as Rc<RefCell<dyn SourceEdit>>));
    let mut steps = Vec::new();
    for token in f[3].split('\u{1d}').filter(|t| !t.is_empty()) {
        vim.keys(&mut page, token);
        let e = edit.borrow();
        let text = e.text();
        let block: Vec<String> = vim
            .block_selection()
            .iter()
            .map(|&p| utf16_offset(&text, p).to_string())
            .collect();
        steps.push(format!(
            "{text}{F}{}{F}{}{F}{}{F}{}{F}{}",
            utf16_offset(&text, e.cursor_position()),
            vim.mode(),
            vim.message(),
            e.selected_text(),
            block.join(",")
        ));
    }
    vim.keys(&mut page, "<Esc><Esc>");
    let mut guard = 0;
    while edit.borrow().is_undo_available() && guard < 2000 {
        vim.keys(&mut page, "u");
        guard += 1;
    }
    steps.push(edit.borrow().text());
    steps
}

/// The Rust answer to one script, as the C++ prints it (from fresh registers, or those the scripts
/// before it left; no clipboard).
fn run(script: &str) -> Vec<String> {
    let f: Vec<&str> = script.split(F).collect();
    if f.get(4) == Some(&"1") {
        with_shared(|s| *s = Shared::new());
    }
    if f.get(5) == Some(&"s") {
        return run_source(&f);
    }
    let host = Rc::new(FakeEditorHost::new());
    host.set_file("Strona.md", f[0]);
    let mut page = PageController::new();
    page.set_now("2026-11-20 18:30");
    page.set_save_delay(1_000_000);
    page.set_host(Some(host.clone() as Rc<dyn EditorHost>));
    page.set_path("Strona.md");
    let mut vim = VimSession::new();
    vim.set_enabled(&mut page, true);
    let row: isize = f[1].parse().unwrap();
    let cursor: usize = f[2].parse().unwrap();
    if row >= 0 && (row as usize) < page.blocks().count() {
        let text = page.vim_edit_text_of(row);
        page.start_editing(row, snapped_utf8(&text, cursor) as isize);
    }
    let mut steps = Vec::new();
    for token in f[3].split('\u{1d}').filter(|t| !t.is_empty()) {
        vim.keys(&mut page, token);
        let selected: Vec<String> = (0..page.blocks().count())
            .filter(|&r| page.blocks().is_row_selected(r))
            .map(|r| r.to_string())
            .collect();
        let caret = if page.editing_row() < 0 {
            "-".to_owned()
        } else {
            format!("{}:{}", page.editing_row(), page.cursor_position_utf16())
        };
        steps.push(format!(
            "{}{F}{caret}{F}{}{F}{}{F}{}",
            page.text(),
            vim.mode(),
            vim.message(),
            selected.join(",")
        ));
    }
    vim.keys(&mut page, "<Esc><Esc>");
    let mut guard = 0;
    while page.can_undo() && guard < 2000 {
        vim.keys(&mut page, "u");
        guard += 1;
    }
    steps.push(page.text());
    steps
}

/// Recorded C++ scripts whose first difference is an `O<Esc>` step on an indented line: the retired
/// C++ engine left the unused auto-indent whitespace behind, whereas `brulion-vim` now drops it on
/// `Esc` to match Vim (`autoindent`). Every step before `O<Esc>` and the final undo-back-to-start
/// state are still verified against the C++ recording.
const INTENTIONAL_O_ESC_AUTO_INDENT_SCRIPTS: &[usize] = &[
    278, 501, 614, 1281, 1762, 1900, 1924, 2103, 2201, 2458, 2493, 2519,
];

const WRONG_OUTLINES: &[WrongAnswers] = &[WrongAnswers {
    why: "a block that `>>` made a list item took the deeper indented list after it as its \
              children",
    at: &[(247, 1), (753, 5)],
}];

const WRONG_PLACES: &[WrongAnswers] = &[
    WrongAnswers {
        why: "the first child of an item stood so far behind its text that it is code to others",
        at: &[(1701, 0), (2322, 5)],
    },
    WrongAnswers {
        why: "an item's lines without indentation became the text of the item it was put under",
        at: &[(1687, 4), (2889, 1)],
    },
];

#[test]
fn vim_scripts_match_the_cpp() {
    // (BRULION_VIM_ORACLE: another file of answers, e.g. scripts written by hand.)
    let path = std::env::var("BRULION_VIM_ORACLE")
        .unwrap_or_else(|_| concat!(env!("CARGO_MANIFEST_DIR"), "/tests/qt_vim.txt.gz").to_owned());
    let file = std::fs::File::open(&path).expect("tests/qt_vim.txt.gz");
    let reader = BufReader::new(flate2::read::GzDecoder::new(file));
    let (mut scripts, mut steps, mut differences, mut o_esc_divergences) =
        (0, 0, Vec::new(), Vec::new());
    let mut wrong = Vec::new();
    for line in reader.lines() {
        let line = line.unwrap();
        let (script, answer) = line.split_once('\t').unwrap();
        let script = hex_decode(script);
        let want: Vec<String> = hex_decode(answer)
            .split('\u{1e}')
            .map(str::to_owned)
            .collect();
        let got = run(&script);
        scripts += 1;
        steps += want.len();
        if let Some(i) = (0..want.len().max(got.len())).find(|&i| want.get(i) != got.get(i)) {
            let tokens: Vec<&str> = script.split(F).nth(3).unwrap().split('\u{1d}').collect();
            if tokens.get(i) == Some(&"O<Esc>")
                && INTENTIONAL_O_ESC_AUTO_INDENT_SCRIPTS.contains(&scripts)
                && want.last() == got.last()
            {
                o_esc_divergences.push(scripts);
                continue;
            }
            let page_text = |steps: &[String]| {
                steps
                    .get(i)
                    .and_then(|s| s.split(F).next().map(str::to_owned))
            };
            if let (Some(cpp), Some(rust)) = (page_text(&want), page_text(&got))
                && is_listed(WRONG_OUTLINES, WRONG_PLACES, (scripts, i), &cpp, &rust)
                && want.last() == got.last()
            {
                wrong.push((scripts, i));
                continue;
            }
            differences.push(format!(
                "script {scripts} {:?}\n  step {i} (after {:?})\n  C++:  {:?}\n  Rust: {:?}",
                script,
                tokens.get(i),
                want.get(i),
                got.get(i)
            ));
        }
    }
    eprintln!(
        "{scripts} scripts, {steps} steps, {} differences ({} expected O<Esc> auto-indent)",
        differences.len(),
        o_esc_divergences.len()
    );
    assert!(
        differences.is_empty(),
        "{} of {scripts} scripts differ:\n{}",
        differences.len(),
        differences
            .iter()
            .take(12)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
    assert_eq!(
        o_esc_divergences, INTENTIONAL_O_ESC_AUTO_INDENT_SCRIPTS,
        "expected exact O<Esc> auto-indent divergence set"
    );
    assert_all_met(WRONG_OUTLINES, &wrong);
    assert_all_met(WRONG_PLACES, &wrong);
}
