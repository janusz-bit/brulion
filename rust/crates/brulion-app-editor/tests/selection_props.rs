//! Property tests of the selection and the clipboard over Polish and emoji outlines: random
//! selections, copies, cuts, pastes and moves keep the page's bytes valid (the text read back is
//! the document the page holds, the selection inside it) and undo gives the exact bytes back; a
//! cut pasted back where it was, and a copy pasted over itself, give the exact bytes back.

mod common;

use std::rc::Rc;

use brulion_app_editor::blockmove::BlockPlace;
use brulion_app_editor::clipboard::{
    Clipboard, ClipboardMode, MemoryClipboard, clipboard, set_clipboard,
};
use brulion_app_editor::controller::PageController;
use brulion_markdown::BlockDocument;
use common::Fixture;
use proptest::prelude::*;

const WORDS: &[&str] = &[
    "Zażółć",
    "gęślą",
    "jaźń",
    "ŁÓDŹ",
    "żółw",
    "źdźbło",
    "🦕",
    "👩‍👩‍👧",
    "🇵🇱",
    "a\u{301}",
    "[[Dom]]",
    "**ważne**",
    "`kod`",
];

const PASTES: &[&str] = &[
    "zwykły tekst ąę",
    "- nowy ż\n\t- dziecko 🎉",
    "```\nkod ąę\n```",
    "Akapit pierwszy\n\nAkapit drugi 🦕",
    "- [ ] zadanie ^xyz1",
    "> cytat źdźbła",
    "- a\r\n- b\r\n",
    "1. pierwszy\n2. drugi",
    "",
];

fn words() -> impl Strategy<Value = String> {
    prop::collection::vec(prop::sample::select(WORDS.to_vec()), 1..4).prop_map(|w| w.join(" "))
}

/// An outline in any of the dialect's list forms (markers, indents, line endings, tasks,
/// continuation lines, a paragraph before it, block ids).
fn outline() -> impl Strategy<Value = String> {
    let item = (
        0usize..4,
        prop::sample::select(vec!["-", "*", "+", "1."]),
        words(),
        prop::sample::select(vec!["", "[ ] ", "[x] ", "[/] "]),
        any::<bool>(),
        any::<bool>(),
    );
    (
        prop::collection::vec(item, 1..9),
        any::<bool>(),
        any::<bool>(),
        prop::sample::select(vec!["\t", "  "]),
    )
        .prop_map(|(items, crlf, paragraph, indent)| {
            let eol = if crlf { "\r\n" } else { "\n" };
            let mut out = String::new();
            if paragraph {
                out += &format!("Akapit źdźbło 🦕.{eol}{eol}");
            }
            let mut depth = 0usize;
            for (k, (d, marker, text, task, more, id)) in items.into_iter().enumerate() {
                depth = d.min(depth + 1);
                let id = if id {
                    format!(" ^id{k}")
                } else {
                    String::new()
                };
                out += &format!("{}{marker} {task}{text}{id}{eol}", indent.repeat(depth));
                if more {
                    out += &format!("{}  ciąg dalszy ąę{eol}", indent.repeat(depth));
                }
            }
            out
        })
}

/// A plain outline: "- " items indented by tabs, one line each, LF (what a copy writes back
/// exactly).
fn plain_outline() -> impl Strategy<Value = String> {
    let item = (
        0usize..4,
        words(),
        prop::sample::select(vec!["", "[ ] "]),
        any::<bool>(),
    );
    prop::collection::vec(item, 1..10).prop_map(|items| {
        let mut out = String::new();
        let mut depth = 0usize;
        for (k, (d, text, task, id)) in items.into_iter().enumerate() {
            // (The first item at the top: one deeper is under nothing, no place to paste back.)
            depth = if k == 0 { 0 } else { d.min(depth + 1) };
            let id = if id {
                format!(" ^id{k}")
            } else {
                String::new()
            };
            out += &format!("{}- {task}{text}{id}\n", "\t".repeat(depth));
        }
        out
    })
}

#[derive(Debug, Clone)]
enum Op {
    Select(usize, usize),
    Toggle(usize),
    Copy(bool),
    Cut,
    Delete,
    PasteOver(usize),
    Replace(usize),
    PasteInto(usize, usize, usize, usize),
    CopyEditText(usize, usize, usize, bool),
    Indent,
    Outdent,
    MoveUp,
    MoveDown,
    MoveTo(usize, usize),
    Insert(usize, usize, usize),
    CycleTasks,
    SelectAll,
}

fn op() -> impl Strategy<Value = Op> {
    let p = 0..PASTES.len();
    prop_oneof![
        3 => (0usize..12, 0usize..12).prop_map(|(a, b)| Op::Select(a, b)),
        2 => (0usize..12).prop_map(Op::Toggle),
        1 => any::<bool>().prop_map(Op::Copy),
        2 => Just(Op::Cut),
        1 => Just(Op::Delete),
        2 => p.clone().prop_map(Op::PasteOver),
        1 => p.clone().prop_map(Op::Replace),
        3 => (0usize..12, 0usize..40, 0usize..6, p.clone()).prop_map(|(r, at, len, k)| Op::PasteInto(r, at, len, k)),
        1 => (0usize..12, 0usize..40, 0usize..40, any::<bool>()).prop_map(|(r, a, b, c)| Op::CopyEditText(r, a, b, c)),
        1 => Just(Op::Indent),
        1 => Just(Op::Outdent),
        1 => Just(Op::MoveUp),
        1 => Just(Op::MoveDown),
        2 => (0usize..13, 0usize..4).prop_map(|(g, d)| Op::MoveTo(g, d)),
        1 => (0usize..13, 0usize..3, p).prop_map(|(g, d, k)| Op::Insert(g, d, k)),
        1 => Just(Op::CycleTasks),
        1 => Just(Op::SelectAll),
    ]
}

fn clip() -> Rc<MemoryClipboard> {
    let c = Rc::new(MemoryClipboard::new());
    set_clipboard(Some(c.clone() as Rc<dyn Clipboard>));
    c
}

fn run(page: &mut PageController, op: &Op) {
    let rows = page.blocks().count().max(1);
    match *op {
        Op::Select(a, b) => page.select_range((a % rows) as isize, (b % rows) as isize),
        Op::Toggle(r) => {
            page.toggle_selected((r % rows) as isize);
        }
        Op::Copy(plain) => {
            page.copy_selection(plain);
        }
        Op::Cut => {
            page.cut_selection();
        }
        Op::Delete => {
            page.delete_selection();
        }
        Op::PasteOver(k) => {
            clipboard()
                .unwrap()
                .set_text(PASTES[k], ClipboardMode::Clipboard);
            page.paste_over_selection();
        }
        Op::Replace(k) => {
            page.replace_selection(PASTES[k]);
        }
        Op::PasteInto(r, at, len, k) => {
            let row = (r % rows) as isize;
            // Any byte position, character boundary or not: the controller snaps it.
            let n = page.blocks().edit_text_at(row as usize).len() + 1;
            let from = (at % n) as isize;
            page.paste_text(row, from, from + len as isize, PASTES[k]);
        }
        Op::CopyEditText(r, a, b, cut) => {
            let row = (r % rows) as isize;
            let edit = page.blocks().edit_text_at(row as usize);
            let n = edit.len() + 1;
            let (from, to) = ((a % n) as isize, (b % n) as isize);
            if page.copy_edit_text(row, from, to, cut).ok && cut {
                // The editor removes the cut text (at the copied characters).
                let copied = clipboard().unwrap().text(ClipboardMode::Clipboard);
                if let Some(at) = edit.find(&copied) {
                    let rest = format!("{}{}", &edit[..at], &edit[at + copied.len()..]);
                    page.set_edit_text(row, &rest, at as isize);
                }
            }
        }
        Op::Indent => {
            page.indent_selection();
        }
        Op::Outdent => {
            page.outdent_selection();
        }
        Op::MoveUp => {
            page.move_selection_up();
        }
        Op::MoveDown => {
            page.move_selection_down();
        }
        Op::MoveTo(gap, depth) => {
            page.move_selection_to(BlockPlace {
                gap: gap % (rows + 1),
                depth,
            });
        }
        Op::Insert(gap, depth, k) => {
            page.insert_blocks_at(
                BlockPlace {
                    gap: gap % (rows + 1),
                    depth,
                },
                PASTES[k],
            );
        }
        Op::CycleTasks => page.cycle_selection_tasks(),
        Op::SelectAll => page.select_all(),
    }
}

/// The page's text reads back as itself, the model has a row per block, the selection is inside
/// it. (Not that the text read back has the page's blocks: lines pasted into a quote, a code…
/// go in as they are and may read back as other blocks — as in the C++, which
/// `selection_oracle.rs` checks.)
fn check_valid(page: &PageController, op: &Op) -> Result<(), TestCaseError> {
    let text = page.text();
    let read = BlockDocument::new(&text);
    prop_assert_eq!(read.text(), text.clone(), "after {:?}", op);
    prop_assert_eq!(page.blocks().count(), page.blocks().document().count());
    let count = page.blocks().count();
    prop_assert!(
        page.selected_rows().iter().all(|&r| r < count),
        "after {:?}",
        op
    );
    prop_assert!(page.selection_count() <= count);
    prop_assert!(
        page.selected_row() < count as isize && page.selection_anchor_row() < count as isize
    );
    Ok(())
}

/// Top-level-of-their-parent siblings from `first` on: `first` and the later siblings up to
/// `extra` of them (the last row of the range).
fn sibling_range(doc: &BlockDocument, first: usize, extra: usize) -> usize {
    let mut last = first;
    let mut next = doc
        .subtree_range(first)
        .map_or(first + 1, |r| r.first + r.count);
    for _ in 0..extra {
        if next >= doc.count() || doc.at(next).depth != doc.at(first).depth {
            break;
        }
        last = next;
        next = doc
            .subtree_range(next)
            .map_or(next + 1, |r| r.first + r.count);
    }
    last
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn random_edits_keep_the_page_valid_and_undo_gives_the_bytes_back(
        text in outline(),
        ops in prop::collection::vec(op(), 1..12),
    ) {
        clip();
        let mut f = Fixture::with_delay(&text, 100000);
        prop_assert_eq!(f.text(), text.clone());
        for op in &ops {
            run(&mut f.page, op);
            check_valid(&f.page, op)?;
        }
        f.page.stop_editing();
        // Saved, the file is the page's text: a page opened on it reads the same.
        prop_assert!(f.page.save());
        prop_assert_eq!(f.host.file(common::PAGE), f.text());
        let mut again = PageController::new();
        again.set_host(Some(f.host.clone() as Rc<dyn brulion_app_editor::host::EditorHost>));
        again.set_path(common::PAGE);
        prop_assert_eq!(again.text(), f.text());
        let mut steps = 0;
        while f.page.can_undo() && steps < 100 {
            f.page.undo();
            steps += 1;
        }
        prop_assert_eq!(f.text(), text, "{:?}", ops);
    }

    #[test]
    fn a_cut_pasted_back_where_it_was_gives_the_bytes_back(
        text in plain_outline(),
        first in 0usize..10,
        extra in 0usize..3,
    ) {
        clip();
        let mut f = Fixture::with_delay(&text, 100000);
        let doc = f.page.blocks().document().clone();
        let first = first % doc.count();
        let last = sibling_range(&doc, first, extra);
        let depth = doc.at(first).depth;
        f.page.select_range(first as isize, last as isize);
        let markdown = f.page.selection_markdown();
        prop_assert!(f.page.cut_selection().ok);
        let cut = clipboard().unwrap().text(ClipboardMode::Clipboard);
        prop_assert_eq!(&cut, &markdown);
        let place = BlockPlace { gap: first, depth };
        prop_assert!(f.page.can_insert_blocks_at(place), "{:?} {:?}", text, place);
        let rows = f.page.insert_blocks_at(place, &cut);
        prop_assert_eq!(rows.first, first);
        prop_assert_eq!(f.text(), text.clone());
        // Undone twice: the cut and the paste, exactly.
        f.page.undo();
        f.page.undo();
        prop_assert_eq!(f.text(), text);
    }

    #[test]
    fn a_copy_pasted_over_itself_gives_the_bytes_back(
        text in plain_outline(),
        first in 0usize..10,
        extra in 0usize..3,
    ) {
        clip();
        let mut f = Fixture::with_delay(&text, 100000);
        let doc = f.page.blocks().document().clone();
        let first = first % doc.count();
        let last = sibling_range(&doc, first, extra);
        f.page.select_range(first as isize, last as isize);
        let selected = f.page.selected_rows();
        prop_assert!(f.page.copy_selection(false).ok);
        let r = f.page.paste_over_selection();
        prop_assert!(r.row >= 0);
        prop_assert_eq!(f.text(), text.clone());
        prop_assert_eq!(f.page.selected_rows(), selected);
        f.page.undo();
        prop_assert_eq!(f.text(), text);
    }
}
