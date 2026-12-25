//! Property tests of `BlockDocument` and the block clipboard: any note — lists with tabs and
//! spaces, quotes, callouts, fences, frontmatter, `key:: value`, `$$` formulas, Polish letters,
//! emoji, combining marks, `\r\n` / `\r`, a BOM, no final newline, arbitrary text — reads back
//! byte for byte; random sequences of operations never panic, keep uids unique and their row
//! changes replay, and every step's delta turns the document back into its version before the
//! step exactly (and forward again); the clipboard functions and the Locator never panic.

use std::collections::BTreeSet;

use brulion_markdown::lines::{chars_for_columns, columns_of, indent_of};
use brulion_markdown::*;
use jiff::tz::TimeZone;
use proptest::prelude::*;

const PIECES: &[&str] = &[
    "- ",
    "* ",
    "+ ",
    "1. ",
    "2) ",
    "10. ",
    "\t- ",
    "\t\t- ",
    "  - ",
    "    - ",
    "[ ] ",
    "[x] ",
    "[/] ",
    "TODO ",
    "DONE ",
    "# ",
    "## ",
    "> ",
    "> > ",
    "> [!note] ",
    "> [!todo]- ",
    "```",
    "```calc\n",
    "~~~",
    "| a | b |\n|---|---|\n",
    "---\n",
    "---\ntitle: Łódź\n---\n",
    "***",
    "===",
    "key:: value",
    "tags:: [[Strona]]",
    "id:: 64f0",
    "^abc-1",
    " ^id1",
    "$$",
    "$$\nx^2\n$$",
    "%%",
    "%% komentarz %%",
    "<div>",
    "</div>",
    "<!--",
    "-->",
    "[[Strona|alias]]",
    "((abc-1))",
    "📅 2026-10-15",
    "✅ 2026-10-14",
    "🔁 every day",
    "zażółć gęślą jaźń",
    "ĄĆĘŁŃÓŚŹŻ",
    "😀",
    "👍🏽",
    "e\u{301}",
    "\u{a0}",
    "x",
    " ",
    "  ",
    "\t",
    "\n",
    "\n",
    "\n",
    "\n\n",
    "\r\n",
    "\r",
    "\u{FEFF}",
];

fn note() -> impl Strategy<Value = String> {
    let soup =
        proptest::collection::vec(proptest::sample::select(PIECES), 0..40).prop_map(|v| v.concat());
    prop_oneof![
        6 => soup.clone(),
        1 => (soup.clone(), any::<String>(), soup).prop_map(|(a, b, c)| a + &b + &c),
    ]
}

/// A nested list (nothing but items) whose levels are written with tabs, spaces and both, with
/// more paragraphs and code (its own tabs) in the items.
fn mixed_list() -> impl Strategy<Value = String> {
    let ws = || {
        proptest::sample::select(
            &[
                "", "  ", "    ", "\t", "   ", "  \t", "    \t", "\t  ", "      ", "\t\t", "\t\t  ",
            ][..],
        )
    };
    let more = prop_oneof![
        3 => Just(String::new()),
        1 => ws().prop_map(|w| format!("\n{w}  dalej ąę\n")),
        1 => ws().prop_map(|w| format!("{w}  ```\n{w}  \tkod\n{w}  ```\n")),
    ];
    proptest::collection::vec((ws(), 0..1000, more), 2..9).prop_map(|items| {
        items
            .into_iter()
            .enumerate()
            .map(|(k, (w, n, more))| format!("{}- punkt {n}\n{more}", if k == 0 { "" } else { w }))
            .collect()
    })
}

/// The lines of code in a [`mixed_list`] without the indentation of the line that opens it, as
/// Markdown has them (of a tab across it the rest stays, as spaces).
fn code(list: &str) -> Vec<String> {
    let lines: Vec<&str> = list.lines().collect();
    let code = lines.windows(2).filter(|pair| pair[1].ends_with("kod"));
    code.map(|pair| {
        let from = indent_of(pair[0]).col;
        let (indentation, text) = pair[1].split_at(chars_for_columns(pair[1], from));
        " ".repeat(columns_of(indentation).saturating_sub(from)) + text
    })
    .collect()
}

fn uids(doc: &BlockDocument) -> Vec<u64> {
    (0..doc.count()).map(|i| doc.at(i).uid).collect()
}

fn entries(doc: &BlockDocument) -> Vec<BlockEntry> {
    (0..doc.count()).map(|i| doc.at(i).clone()).collect()
}

fn replays(before: &[u64], after: &[u64], changes: &[BlockChange]) -> bool {
    let mut rows = before.to_vec();
    for c in changes {
        match c.kind {
            BlockChangeType::Removed => {
                if c.count == 0 || c.first + c.count > rows.len() {
                    return false;
                }
                rows.drain(c.first..c.first + c.count);
            }
            BlockChangeType::Moved => {
                let Some(d) = c.destination else {
                    return false;
                };
                if c.count == 0
                    || c.first + c.count > rows.len()
                    || (d >= c.first && d <= c.first + c.count)
                {
                    return false;
                }
                let part: Vec<u64> = rows.drain(c.first..c.first + c.count).collect();
                let dest = if d > c.first { d - c.count } else { d };
                for (k, u) in part.into_iter().enumerate() {
                    rows.insert(dest + k, u);
                }
            }
            BlockChangeType::Inserted => {
                if c.count == 0 || c.first > rows.len() || c.first + c.count > after.len() {
                    return false;
                }
                for k in 0..c.count {
                    rows.insert(c.first + k, after[c.first + k]);
                }
            }
            BlockChangeType::Changed => {
                if c.count == 0 || c.first + c.count > after.len() {
                    return false;
                }
            }
        }
    }
    rows == after
}

const BODIES: &[&str] = &[
    "",
    "tekst",
    "Zażółć gęślą jaźń 😀\nnowa linia",
    "---",
    "$$",
    "x\n$$",
    "# nagłówek",
    "- punkt",
    "1. numer",
    "> cytat",
    "```\nkod",
    "| a |\n|---|",
    "klucz:: wartość",
    "[ ] zadanie",
    "[x] zrobione ✅ 2026-10-14",
    "a ^id1",
    "\r\nż\r",
    "\n\n",
    "   ",
    "\u{FEFF}x",
];

/// One operation: (kind, a, b, body, flag).
type Op = (u8, usize, usize, usize, bool);

fn apply(doc: &mut BlockDocument, op: Op) -> EditResult {
    let (kind, a, b, body, flag) = op;
    let n = doc.count();
    // Indices mostly in range, sometimes past it.
    let i = if n > 0 && a % 8 != 7 { a % n } else { a };
    let j = if n > 0 && b % 8 != 7 { b % n } else { b };
    let text = BODIES[body % BODIES.len()];
    match kind % 20 {
        0 => doc.set_body(i, text),
        1 => {
            let typed = if i < n {
                format!("{}{}", doc.at(i).body, text)
            } else {
                text.to_string()
            };
            doc.set_body(i, &typed)
        }
        2 => doc.split(i, b % 40, flag),
        3 => doc.insert_after((a % 5 != 0).then_some(i), text, b % 4, flag),
        4 => doc.merge_with_previous(i),
        5 => doc.remove(i, flag),
        6 => doc.indent(i),
        7 => doc.outdent(i),
        8 => doc.move_up(i),
        9 => doc.move_down(i),
        10 => doc.convert_to_list(i),
        11 => doc.convert_to_paragraph(i),
        12 => doc.remove_range(i.min(j), i.max(j)),
        13 => doc.indent_range(i.min(j), i.max(j)),
        14 => doc.outdent_range(i.min(j), i.max(j)),
        15 => doc.move_range_up(i.min(j), i.max(j)),
        16 => doc.move_range_down(i.min(j), i.max(j)),
        17 => {
            doc.set_typing_shortcut(flag);
            EditResult::default()
        }
        18 => {
            let blank = doc.blank_blocks();
            let mut re = BlockDocument::with_reuse(&doc.to_string(), doc);
            re.restore_blank_blocks(&blank);
            *doc = re;
            EditResult::default()
        }
        _ => {
            let blank = vec![BlankBlock {
                line: a % 20,
                lines: b % 3,
            }];
            doc.restore_blank_blocks(&blank);
            EditResult::default()
        }
    }
}

fn ops() -> impl Strategy<Value = Vec<Op>> {
    proptest::collection::vec(
        (
            any::<u8>(),
            0usize..64,
            0usize..64,
            0usize..64,
            any::<bool>(),
        ),
        0..12,
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    #[test]
    fn round_trip(text in note(), final_newline in any::<bool>()) {
        let text = if final_newline { text } else { text.trim_end_matches(['\n', '\r']).to_string() };
        let doc = BlockDocument::new(&text);
        prop_assert_eq!(doc.to_string(), text.clone());
        prop_assert_eq!(doc.text(), text.clone());
        let crlf = text.replace("\r\n", "\n").replace('\n', "\r\n");
        prop_assert_eq!(BlockDocument::new(&crlf).to_string(), crlf);
        // Read again with its own parse: the same blocks.
        let again = BlockDocument::with_reuse(&text, &doc);
        prop_assert_eq!(again.to_string(), text);
        prop_assert_eq!(again.count(), doc.count());
        for i in 0..doc.count() {
            let (x, y) = (doc.at(i), again.at(i));
            prop_assert!(x.kind == y.kind && x.prefix == y.prefix && x.body == y.body && x.depth == y.depth);
        }
    }

    /// A block taken out alone: what is under it moves one level up and reads as before, also
    /// from the file, and every line outside its subtree stays byte for byte. (Of code that begins
    /// before its item's text a row does not show all the indentation; the file has it.)
    #[test]
    fn a_removed_block_lifts_its_children_and_touches_nothing_else(text in mixed_list(), pick in 0usize..9) {
        let mut doc = BlockDocument::new(&text);
        let i = pick % doc.count();
        prop_assert!((0..doc.count()).all(|k| doc.at(k).kind == BlockKind::ListItem), "{:?}", text);
        let shown = |doc: &BlockDocument| -> Vec<(BlockKind, String, usize)> {
            (0..doc.count()).map(|k| (doc.at(k).kind, doc.at(k).body.clone(), doc.at(k).depth)).collect()
        };
        let mut expected = shown(&doc);
        let depth = expected[i].2;
        let end = (i + 1..doc.count()).find(|&k| expected[k].2 <= depth).unwrap_or(doc.count());
        for row in &mut expected[i + 1..end] {
            row.2 -= 1;
        }
        expected.remove(i);
        let line = |k: usize| if k < doc.count() { doc.at(k).line } else { text.lines().count() };
        let (first, after) = (line(i), line(end));
        let lines: Vec<&str> = text.lines().collect();
        let others = [&lines[..first], &lines[line(i + 1)..]].concat().join("\n");
        doc.remove_lifting_children(i);
        let written = doc.to_string();
        prop_assert_eq!(shown(&BlockDocument::new(&written)), shown(&doc), "{:?} -> {:?}", text, written);
        let texts = |mut rows: Vec<(BlockKind, String, usize)>| {
            for (_, body, _) in rows.iter_mut().filter(|(_, body, _)| body.contains("```")) {
                *body = body.replace([' ', '\t'], "");
            }
            rows
        };
        prop_assert_eq!(texts(shown(&doc)), texts(expected), "{:?} -> {:?}", text, written);
        prop_assert_eq!(code(&written), code(&others), "{:?} -> {:?}", text, written);
        let left: Vec<&str> = written.lines().collect();
        prop_assert!(left.starts_with(&lines[..first]) && left.ends_with(&lines[after..]), "{:?} -> {:?}", text, written);
    }

    #[test]
    fn clipboard_and_locator_never_panic(text in note(), a in 0usize..40, b in 0usize..40) {
        let doc = BlockDocument::new(&text);
        let rows: Vec<usize> = (a.min(b)..=a.max(b)).collect();
        let tops = top_rows(&doc, &rows);
        let md = blocks_markdown(&doc, &tops);
        prop_assert!(!md.contains('\r'));
        prop_assert_eq!(BlockDocument::new(&md).to_string(), md);
        let block_text = |id: &str| format!("**{id}** ż");
        let _ = blocks_plain_text(&doc, &tops, &PlainTextOptions { block_text: Some(&block_text) });
        let _ = blocks_plain_text(&doc, &tops, &PlainTextOptions::default());
        let _ = without_block_ids(&text, &|_: &str| true);
        let _ = block_ids_of(&text);
        let note = parse_note("a.md", &text, &VaultConfig::default(), &TimeZone::UTC);
        let loc = Locator::new(&text, &note);
        for line in 0..text.len() + 3 {
            let e = loc.entry_at_line(line);
            prop_assert_eq!(e.is_some(), doc.index_at_line(line).is_some(), "line {}", line);
        }
        let _ = fenced_code(&text);
    }

    #[test]
    fn block_tokens_never_panic(text in note(), line in 0usize..30, token in proptest::sample::select(&["", "📅 2026-11-11", "⏰ 2026-11-11 09:00"][..])) {
        let _ = set_block_token(&text, line, TokenKind::Due, token, false);
        let r = TokenRef { kind: TokenKind::Due, value: "2026-10-15".into(), ordinal: 0, default_time: None };
        let ctx = TokenEditContext::new(brulion_dates::Date::new(2026, 10, 27).unwrap());
        for action in ["move", "remove", "set", "shift"] {
            let _ = edit_block_token(&text, line, &r, action, &Value::Int(1), &Value::Null, &ctx);
            let _ = edit_block_token(&text, line, &r, action, &Value::from("2026-11-01"), &Value::Null, &ctx);
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn operations_keep_the_document_whole(text in note(), steps in ops()) {
        let mut doc = BlockDocument::new(&text);
        let mut seen: BTreeSet<u64> = uids(&doc).into_iter().collect();
        for op in steps {
            let before_doc = doc.clone();
            let before = uids(&doc);
            let v = doc.version();
            let r = apply(&mut doc, op);
            let after = uids(&doc);
            // Uids stay unique, and new blocks never take one seen before (re-reads give new ones).
            let unique: BTreeSet<u64> = after.iter().copied().collect();
            prop_assert_eq!(unique.len(), after.len());
            if op.0 % 20 < 17 {
                prop_assert!(replays(&before, &after, &r.changes), "{:?}: {:?}", op, r.changes);
                for u in &after {
                    prop_assert!(before.contains(u) || !seen.contains(u));
                }
            }
            seen.extend(after.iter().copied());
            if let Some(f) = r.focus {
                prop_assert!(f < doc.count());
            }
            for b in 0..doc.count() {
                let e = doc.at(b);
                prop_assert!(e.parent.is_none_or(|p| p < b && doc.at(p).depth + 1 == e.depth));
            }
            // The text reads back as itself.
            let text = doc.to_string();
            prop_assert_eq!(BlockDocument::new(&text).to_string(), text.clone());
            // The step's delta: back to the version before it, exactly, and forward again.
            let delta = doc.diff_from(&v);
            let mut undo = doc.clone();
            prop_assert!(undo.revert(&delta).is_some(), "{:?}", op);
            prop_assert_eq!(undo.to_string(), before_doc.to_string());
            prop_assert_eq!(entries(&undo), entries(&before_doc));
            prop_assert_eq!(undo.blank_blocks(), before_doc.blank_blocks());
            prop_assert!(undo.reapply(&delta).is_some(), "{:?}", op);
            prop_assert_eq!(undo.to_string(), text);
            prop_assert_eq!(entries(&undo), entries(&doc));
        }
    }
}
