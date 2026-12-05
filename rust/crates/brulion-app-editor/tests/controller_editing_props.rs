//! Property tests of the controller's editing core: random command sequences — typing (insertions
//! and deletions at any byte position, boundaries or not), Enter, Backspace and Delete at the
//! edges, Tab and Shift+Tab, moves, deletions, tasks, folds, zoom, undo and redo — over pages of
//! Polish, emoji (sequences, flags) and combining text, LF or CRLF, with or without a final line
//! break:
//!
//! * after every command the page's text is the model's document's text, which reads back the
//!   same (the bytes are a document's), every caret is on a character boundary of its row's text,
//!   a CRLF page has no bare line feed, and a view that follows the model's events shows what the
//!   model has;
//! * undo of everything gives back the exact original bytes, redo of everything the newest text.

mod common;

use brulion_markdown::BlockDocument;
use common::{Fixture, u8at};
use proptest::prelude::*;

const WORDS: &[&str] = &[
    "zażółć",
    "gęślą",
    "jaźń",
    "ŁÓDŹ",
    "🦕",
    "👩‍👩‍👧",
    "🇵🇱",
    "a\u{301}",
    "e\u{328}",
    "żółw",
    "x",
    "[[Dom]]",
    "`kod`",
    "#tag",
    "📅 2026-10-20",
];

/// A page: list items (tasks, nesting, continuation lines), paragraphs, a heading, a code block.
fn page() -> impl Strategy<Value = String> {
    let block = (
        0usize..6,
        0usize..3,
        prop::sample::select(WORDS.to_vec()),
        prop::sample::select(WORDS.to_vec()),
        prop::sample::select(vec!["", "[ ] ", "[x] "]),
    );
    (
        prop::collection::vec(block, 1..9),
        any::<bool>(),
        any::<bool>(),
    )
        .prop_map(|(blocks, crlf, final_break)| {
            let eol = if crlf { "\r\n" } else { "\n" };
            let mut out = String::new();
            let mut depth = 0usize;
            for (kind, d, a, b, task) in blocks {
                match kind {
                    0 => out += &format!("{a} {b}{eol}{eol}"),
                    1 => out += &format!("# {a} {b}{eol}{eol}"),
                    2 => out += &format!("```{eol}{a}{eol}{b}{eol}```{eol}{eol}"),
                    _ => {
                        depth = d.min(depth + 1);
                        out += &format!("{}- {task}{a} {b}{eol}", "\t".repeat(depth));
                        if kind == 5 {
                            out += &format!("{}  {b} ąę{eol}", "\t".repeat(depth));
                        }
                    }
                }
            }
            if !final_break {
                while out.ends_with(eol) {
                    out.truncate(out.len() - eol.len());
                }
            }
            out
        })
}

#[derive(Debug, Clone)]
enum Command {
    /// Text typed at a character of the row (`at` a fraction of its characters).
    Type(usize, u8, &'static str),
    /// `n` characters deleted at a character of the row.
    Erase(usize, u8, usize),
    /// Enter at a byte of the row's edit text — any byte, a character boundary or not.
    Split(usize, u8),
    Merge(usize),
    MergeNext(usize),
    Indent(usize),
    Outdent(usize),
    Up(usize),
    Down(usize),
    Delete(usize),
    Toggle(usize),
    InsertAfter(usize, &'static str),
    Start(usize, u8),
    Stop,
    Fold(usize),
    Zoom(usize),
    ZoomOut,
    Undo,
    Redo,
}

fn command() -> impl Strategy<Value = Command> {
    let row = 0usize..16;
    let words = prop::sample::select(vec![
        "ż", "ą ę", "🦕", "🇵🇱", "e\u{301}", "\n", " x", "[ ] ", "```", "- ",
    ]);
    prop_oneof![
        4 => (row.clone(), any::<u8>(), words.clone()).prop_map(|(r, a, w)| Command::Type(r, a, w)),
        2 => (row.clone(), any::<u8>(), 1usize..4).prop_map(|(r, a, n)| Command::Erase(r, a, n)),
        3 => (row.clone(), any::<u8>()).prop_map(|(r, a)| Command::Split(r, a)),
        1 => row.clone().prop_map(Command::Merge),
        1 => row.clone().prop_map(Command::MergeNext),
        1 => row.clone().prop_map(Command::Indent),
        1 => row.clone().prop_map(Command::Outdent),
        1 => row.clone().prop_map(Command::Up),
        1 => row.clone().prop_map(Command::Down),
        1 => row.clone().prop_map(Command::Delete),
        1 => row.clone().prop_map(Command::Toggle),
        1 => (row.clone(), words).prop_map(|(r, w)| Command::InsertAfter(r, w)),
        1 => (row.clone(), any::<u8>()).prop_map(|(r, a)| Command::Start(r, a)),
        1 => Just(Command::Stop),
        1 => row.clone().prop_map(Command::Fold),
        1 => row.prop_map(Command::Zoom),
        1 => Just(Command::ZoomOut),
        2 => Just(Command::Undo),
        1 => Just(Command::Redo),
    ]
}

/// The byte offset of character `at` (a fraction of 256 of `text`'s characters).
fn char_at(text: &str, at: u8) -> usize {
    let n = text.chars().count();
    let k = n * usize::from(at) / 255;
    text.char_indices().nth(k).map_or(text.len(), |(b, _)| b)
}

fn run(f: &mut Fixture, c: &Command) {
    let n = f.count().max(1);
    let row = |r: &usize| (*r % n) as isize;
    match c {
        Command::Type(r, at, w) => {
            let r = row(r);
            let edit = f.edit(r as usize);
            let b = char_at(&edit, *at);
            let text = format!("{}{w}{}", &edit[..b], &edit[b..]);
            f.page.set_edit_text(r, &text, (b + w.len()) as isize);
        }
        Command::Erase(r, at, len) => {
            let r = row(r);
            let edit = f.edit(r as usize);
            let b = char_at(&edit, *at);
            let e = edit[b..]
                .char_indices()
                .nth(*len)
                .map_or(edit.len(), |(k, _)| b + k);
            let text = format!("{}{}", &edit[..b], &edit[e..]);
            f.page.set_edit_text(r, &text, b as isize);
        }
        Command::Split(r, at) => {
            let r = row(r);
            let len = f.edit(r as usize).len();
            f.page.split(r, (len * usize::from(*at) / 255) as isize);
        }
        Command::Merge(r) => {
            f.page.merge_with_previous(row(r));
        }
        Command::MergeNext(r) => {
            f.page.merge_next(row(r));
        }
        Command::Indent(r) => {
            f.page.indent(row(r));
        }
        Command::Outdent(r) => {
            f.page.outdent(row(r));
        }
        Command::Up(r) => {
            f.page.move_up(row(r));
        }
        Command::Down(r) => {
            f.page.move_down(row(r));
        }
        Command::Delete(r) => {
            f.page.delete_block(row(r));
        }
        Command::Toggle(r) => f.page.toggle_task(row(r)),
        Command::InsertAfter(r, w) => {
            f.page.insert_block_after(row(r), w);
        }
        Command::Start(r, at) => {
            let r = row(r);
            let len = f.edit(r as usize).len();
            f.page
                .start_editing(r, (len * usize::from(*at) / 255) as isize);
        }
        Command::Stop => f.page.stop_editing(),
        Command::Fold(r) => {
            let r = row(r);
            let folded = f.model().is_collapsed(r as usize);
            f.page.set_folded(r, !folded);
        }
        Command::Zoom(r) => f.page.zoom_into(row(r)),
        Command::ZoomOut => f.page.zoom_out(),
        Command::Undo => f.page.undo(),
        Command::Redo => f.page.redo(),
    }
}

fn check(f: &Fixture, crlf: bool, step: &str) -> Result<(), TestCaseError> {
    let text = f.text();
    prop_assert_eq!(&text, &f.model().document().text(), "{}", step);
    prop_assert_eq!(&BlockDocument::new(&text).text(), &text, "{}", step);
    if crlf {
        prop_assert!(
            !text.replace("\r\n", "").contains('\n'),
            "a bare line feed after {}: {:?}",
            step,
            text
        );
    }
    let editing = f.page.editing_row();
    if editing >= 0 {
        let edit = f.edit(editing as usize);
        let c = f.page.cursor_position();
        prop_assert!(
            c >= 0 && (c as usize) <= edit.len() && edit.is_char_boundary(c as usize),
            "caret {} in {:?} after {}",
            c,
            edit,
            step
        );
    }
    let stale = f.stale();
    prop_assert!(stale.is_empty(), "after {}: {}", step, stale.join("; "));
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 96, ..ProptestConfig::default() })]

    #[test]
    fn random_edits_keep_the_page_and_undo_to_the_exact_bytes(
        content in page(),
        commands in prop::collection::vec(command(), 1..30),
    ) {
        let mut f = Fixture::new(&content);
        let crlf = content.contains("\r\n");
        prop_assert_eq!(f.text(), content.clone());
        for (k, c) in commands.iter().enumerate() {
            run(&mut f, c);
            check(&f, crlf, &format!("command {k} {c:?}"))?;
        }
        while f.page.can_redo() {
            f.page.redo();
            check(&f, crlf, "redo")?;
        }
        let last = f.text();
        let mut undos = 0;
        while f.page.can_undo() {
            f.page.undo();
            undos += 1;
            check(&f, crlf, "undo")?;
            prop_assert!(undos < 1000);
        }
        prop_assert_eq!(f.text(), content.clone(), "undo of everything");
        while f.page.can_redo() {
            f.page.redo();
            check(&f, crlf, "redo")?;
        }
        prop_assert_eq!(f.text(), last, "redo of everything");
    }

    /// Typing a whole text character by character into a row (each keystroke one `set_edit_text`
    /// with the caret after it): the row ends with the text, the page's other rows keep their
    /// bytes, one undo takes it all back.
    #[test]
    fn typing_keeps_the_other_rows(
        content in page(),
        row in 0usize..16,
        typed in prop::collection::vec(prop::sample::select(vec!["ż", "ó", "🦕", "e\u{301}", "🇵", "🇱", "a", " "]), 1..12),
    ) {
        let mut f = Fixture::new(&content);
        let row = row % f.count();
        let before: Vec<String> = (0..f.count()).map(|r| f.edit(r)).collect();
        prop_assume!(f.row(row).view != "frontmatter");
        let start = f.edit(row);
        f.page.start_editing(row as isize, start.len() as isize);
        let mut text = start.clone();
        for t in &typed {
            text += t;
            f.page.set_edit_text(row as isize, &text, text.len() as isize);
        }
        // (A typed marker, fence or heading may reshape the row: compare when it did not.)
        if f.count() == before.len() && f.edit(row) == text {
            for (r, b) in before.iter().enumerate() {
                if r != row {
                    prop_assert_eq!(&f.edit(r), b);
                }
            }
            prop_assert_eq!(f.page.cursor_position(), u8at(&text, common::u16len(&text) as isize));
        }
        check(&f, content.contains("\r\n"), "typing")?;
        while f.page.can_undo() {
            f.page.undo();
        }
        prop_assert_eq!(f.text(), content);
    }
}
