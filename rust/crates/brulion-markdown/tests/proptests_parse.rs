//! Property tests of parse_note, the block structure parser and find_note_tags: no note (notes
//! come from anywhere) makes them panic; every block's raw / text slice, every link and tag range
//! lies on character boundaries of the note; block line ranges are consistent and the blocks are
//! in pre-order with their children inside them; parsing is deterministic.

use std::sync::Arc;

use brulion_markdown::structure::{StructureOptions, parse_structure, pre_order};
use brulion_markdown::*;
use brulion_text::split_lines;
use jiff::tz::TimeZone;
use proptest::prelude::*;

/// Text made of the pieces notes are made of, so random input reaches deep into the parser.
fn noteish() -> impl Strategy<Value = String> {
    let piece = prop::sample::select(vec![
        "- ",
        "* ",
        "1. ",
        "2) ",
        "  ",
        "    ",
        "\t",
        " \t",
        "[ ] ",
        "[x] ",
        "TODO ",
        "DONE ",
        "> ",
        ">",
        "> [!note] ",
        "> [!tip]- ",
        "# ",
        "## ",
        "```",
        "~~~",
        "```calc",
        "$$",
        "$",
        "$x^2$",
        "---",
        "***",
        "===",
        "| a | b |",
        "|---|---|",
        "|",
        "\\|",
        "key:: ",
        "tags:: a, #b",
        "id:: 64f0",
        "#tag",
        "#Żółw/x",
        "#[[a b]]",
        "[[Strona]]",
        "[[Strona|alias]]",
        "![[img.png]]",
        "((abc))",
        "[t](a%20b.md#H)",
        "https://x.pl/a",
        "📅 2026-10-15",
        "⏰ 2026-10-15 09:00",
        "⏰! 2026-10-16",
        "🔁 every day",
        "⏳ 2026-10-14",
        "🆔 abc ⛔ def",
        "⏫",
        "[#A]",
        "^abc-1",
        ":LOGBOOK:",
        ":END:",
        "CLOCK: [2026-11-03 Tue 10:00:00]--[2026-11-03 Tue 10:25:00] =>  00:25:00",
        "CLOCK: [2026-11-03 Tue 11:00]",
        "SCHEDULED: <2026-10-15 Thu +1d>",
        "%%",
        "%% ż %%",
        "`",
        "`kod`",
        "<div>",
        "</div>",
        "<!--",
        "-->",
        "<script>",
        "zażółć",
        "Łódź",
        "ĄĘ",
        "😀",
        "👨‍👩‍👧",
        "e\u{301}",
        "\u{0307}",
        "\u{a0}",
        "\u{3000}",
        "\u{feff}",
        "\u{0}",
        "x",
        " ",
        "\n",
        "\n",
        "\n",
        "\r\n",
        "\r",
    ]);
    let frontmatter = prop::sample::select(vec![
        "",
        "",
        "---\n",
        "---\ntags: [a, \"b\"]\n---\n",
        "---\ntags:\n  - x\n---\n",
        "\u{feff}---\ntitle: T\n---\n",
        "tags:: [[K]], f\n\n",
        "\u{feff}tags:: x\n",
        "\u{feff}",
    ]);
    (frontmatter, prop::collection::vec(piece, 0..80))
        .prop_map(|(fm, pieces)| format!("{fm}{}", pieces.concat()))
}

fn check(content: &str) -> Result<(), TestCaseError> {
    let buf: Arc<str> = Arc::from(content);
    let note = parse_note_shared("a.md", &buf, &VaultConfig::default(), &TimeZone::UTC);
    let lines = split_lines(content).len();
    for (i, b) in note.blocks.iter().enumerate() {
        prop_assert!(b.line <= b.own_end_line, "block {i}");
        prop_assert!(b.own_end_line <= b.end_line, "block {i}");
        prop_assert!(b.end_line < lines, "block {i}");
        for t in [&b.raw, &b.text] {
            if t.is_slice() {
                prop_assert!(Arc::ptr_eq(t.buffer(), &buf));
                prop_assert!(
                    content.is_char_boundary(t.from()) && content.is_char_boundary(t.to())
                );
                prop_assert_eq!(&content[t.from()..t.to()], t.as_str());
            }
        }
        if let Some(p) = b.parent {
            let parent = &note.blocks[p];
            prop_assert!(p < i, "block {i}");
            prop_assert!(parent.children.contains(&i), "block {i}");
            prop_assert!(
                parent.line <= b.line && b.end_line <= parent.end_line,
                "block {i}"
            );
            prop_assert!(b.depth > parent.depth, "block {i}");
        }
        for (k, &c) in b.children.iter().enumerate() {
            prop_assert!(c > i && note.blocks[c].parent == Some(i), "block {i}");
            // Pre-order: a child's subtree comes before the next child.
            if let Some(&next) = b.children.get(k + 1) {
                prop_assert!(c < next);
            }
        }
        if i > 0 {
            prop_assert!(note.blocks[i - 1].line <= b.line, "block {i}");
        }
        if let Some(task) = &b.task {
            prop_assert!(note.tasks.iter().any(|t| Arc::ptr_eq(t, task)));
        }
    }
    for l in &note.links {
        prop_assert!(l.from < l.to && l.to <= content.len());
        prop_assert!(content.is_char_boundary(l.from) && content.is_char_boundary(l.to));
        prop_assert!(l.line < lines);
    }
    for (id, &i) in &note.block_ids {
        prop_assert_eq!(&note.blocks[i].id, id);
    }
    for t in find_note_tags(content) {
        prop_assert!(t.from <= t.to && t.to <= content.len());
        prop_assert!(content.is_char_boundary(t.from) && content.is_char_boundary(t.to));
    }
    let st = parse_structure(content, StructureOptions::default());
    prop_assert_eq!(pre_order(&st).len(), st.nodes.len());
    for n in &st.nodes {
        for l in &n.own {
            let end = l.view.offset + l.view.length;
            prop_assert!(content.is_char_boundary(l.view.offset) && content.is_char_boundary(end));
            prop_assert!(l.start <= l.view.length);
        }
    }
    // Deterministic, and the `&str` entry parses alike.
    let again = parse_note("a.md", content, &VaultConfig::default(), &TimeZone::UTC);
    prop_assert_eq!(format!("{note:?}"), format!("{again:?}"));
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2000))]

    #[test]
    fn parse_never_panics_and_keeps_its_invariants(content in noteish()) {
        check(&content)?;
    }

    #[test]
    fn parse_any_text(content in "\\PC{0,200}") {
        check(&content)?;
    }

    #[test]
    fn logbook_never_panics(text in "(:LOGBOOK:|:END:|CLOCK: |\\[|\\]|--|=>|[0-9 :\\-]|State |\"|wt\\.|ż|\n|\r){0,60}") {
        let zone = brulion_dates::TimeZone::UTC;
        let book = read_logbook_in(&text, &zone);
        prop_assert!(book.clocks.iter().filter(|c| c.running()).count() <= 1);
        clocked_seconds(&book.clocks, &zone);
        clocked_seconds_by_day(&book.clocks, None, &zone);
    }
}
