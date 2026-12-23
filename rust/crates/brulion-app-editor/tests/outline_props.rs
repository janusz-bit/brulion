//! Property tests of the editor's own ways to change a block's level — a block dragged to a place
//! (`plan_block_move`), also over headings to another list, and Vim's `>>` / `<<` — over notes with
//! tabs, spaces and both: every block has the parent the outline shows, in the document and in the
//! text read again.

use std::rc::Rc;

use brulion_app_editor::blockmove::{BlockPlace, apply_move_step, place_target, plan_block_move};
use brulion_app_editor::controller::PageController;
use brulion_app_editor::fake_host::FakeEditorHost;
use brulion_app_editor::host::EditorHost;
use brulion_app_editor::vimsession::VimSession;
use brulion_markdown::{BlockDocument, BlockKind};
use proptest::prelude::*;

/// A list whose levels are written with tabs, with spaces and with both.
fn mixed_list() -> impl Strategy<Value = String> {
    let ws = proptest::sample::select(
        &[
            "", "  ", "   ", "    ", "\t", "  \t", "\t  ", "      ", "\t\t", "        ", "\t\t  ",
        ][..],
    );
    let marker = proptest::sample::select(&["- ", "- ", "* ", "1. ", "10. "][..]);
    proptest::collection::vec((ws, marker, any::<bool>()), 2..10).prop_map(|items| {
        items
            .into_iter()
            .enumerate()
            .map(|(k, (ws, marker, more))| {
                let more = if more {
                    format!("{ws}    dalej ąę\n")
                } else {
                    String::new()
                };
                format!("{ws}{marker}Gęś {k}\n{more}")
            })
            .collect()
    })
}

/// Such lists, each below a heading.
fn mixed_note() -> impl Strategy<Value = String> {
    proptest::collection::vec(mixed_list(), 1..4).prop_map(|lists| {
        lists
            .into_iter()
            .enumerate()
            .map(|(n, list)| {
                format!(
                    "## Łąka {n}\n\n{}\n",
                    list.replace("Gęś ", &format!("Gęś {n}."))
                )
            })
            .collect()
    })
}

type Row = (String, usize);

/// The first line of each block and how deep it is.
fn rows(doc: &BlockDocument) -> Vec<Row> {
    (0..doc.count())
        .map(|i| {
            let e = doc.at(i);
            (e.body.lines().next().unwrap_or("").to_string(), e.depth)
        })
        .collect()
}

/// The row after the last one under row `i`.
fn end(rows: &[Row], i: usize) -> usize {
    (i + 1..rows.len())
        .find(|&j| rows[j].1 <= rows[i].1)
        .unwrap_or(rows.len())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2048))]

    #[test]
    fn a_dragged_block_lands_where_the_place_says(
        text in mixed_note(),
        row in 0usize..30,
        gap in 0usize..31,
        depth in 0usize..5,
    ) {
        let mut doc = BlockDocument::new(&text);
        let before = rows(&doc);
        let items: Vec<usize> =
            (0..doc.count()).filter(|&i| doc.at(i).kind == BlockKind::ListItem).collect();
        let row = items[row % items.len()];
        let end = end(&before, row);
        let place = BlockPlace { gap: gap % (before.len() + 1), depth };
        let uid = doc.at(row).uid;
        let Some(steps) = plan_block_move(&doc, row, row, place) else {
            // Refused only where nothing can go, or where the block is already.
            let there = (row..=end).contains(&place.gap) && before[row].1 == depth;
            prop_assert!(place_target(&doc, place, Some(row..end)).is_none() || there,
                "{row} to {place:?} in {text:?}");
            return Ok(());
        };
        for step in steps {
            prop_assert!(apply_move_step(&mut doc, uid, uid, step).changed(),
                "{row} to {place:?} in {text:?}: an idle {step:?}");
        }
        let mut expected = before.clone();
        let mut moved: Vec<Row> = expected.drain(row..end).collect();
        let shift = moved[0].1;
        for r in &mut moved {
            r.1 = r.1 - shift + depth;
        }
        let at = if place.gap >= end { place.gap - (end - row) } else { place.gap };
        expected.splice(at..at, moved);
        let written = doc.text();
        prop_assert_eq!(&rows(&doc), &expected, "{} to {:?}: {:?} -> {:?}", row, place, text, written);
        prop_assert_eq!(rows(&BlockDocument::new(&written)), expected, "{:?} -> {:?}", text, written);
    }

    #[test]
    fn vim_shifts_a_block_with_what_is_under_it(
        text in mixed_list(),
        row in 0usize..10,
        deeper in any::<bool>(),
    ) {
        let host = Rc::new(FakeEditorHost::new());
        host.set_file("Strona.md", &text);
        let mut page = PageController::new();
        page.set_save_delay(1_000_000);
        page.set_host(Some(host as Rc<dyn EditorHost>));
        page.set_path("Strona.md");
        let mut vim = VimSession::new();
        vim.set_enabled(&mut page, true);
        let mut expected = rows(&BlockDocument::new(&text));
        let row = row % expected.len();
        page.start_editing(row as isize, 0);
        vim.keys(&mut page, if deeper { ">>" } else { "<<" });

        let end = end(&expected, row);
        let has_sibling_above = expected[..row]
            .iter()
            .rev()
            .find(|r| r.1 <= expected[row].1)
            .is_some_and(|r| r.1 == expected[row].1);
        let nested = expected[row].1 > 0;
        for r in &mut expected[row..end] {
            if deeper {
                r.1 += usize::from(has_sibling_above);
            } else {
                r.1 -= usize::from(nested);
            }
        }
        let written = page.text();
        prop_assert_eq!(rows(&BlockDocument::new(&written)), expected, "{} {}: {:?} -> {:?}",
            row, if deeper { ">>" } else { "<<" }, text, written);
    }
}
