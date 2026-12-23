//! Property tests of the edits that change a block's place in the outline — indent, outdent, a
//! move up or down, each of one block and of a range, a list item turned into a paragraph and
//! another block into an item — over notes whose levels are written with tabs, with spaces and
//! with both: after the edit every block has the parent, the order and the text the outline
//! showed, in the document and in the file read again, the lines of the blocks the edit does not
//! move keep their bytes, and no top-level item becomes code to other Markdown readers.
//!
//! What the outline shows after an edit is worked out here on a plain list of rows (depths and
//! texts, no columns), not taken from the document.

use brulion_markdown::*;
use proptest::prelude::*;
use std::collections::BTreeMap;

/// One row of the outline.
#[derive(Debug, Clone)]
struct Row {
    uid: u64,
    kind: BlockKind,
    depth: usize,
    body: String,
    source: String,
    /// The edit made it a list item.
    made_item: bool,
}

/// The column a line's text starts at (a tab ends at a multiple of 4).
fn column(line: &str) -> usize {
    line.chars()
        .take_while(|c| matches!(c, ' ' | '\t'))
        .fold(0, |col, c| col + if c == '\t' { 4 - col % 4 } else { 1 })
}

/// The lines of a text without the indentation of its first one.
fn dedented(text: &str) -> Vec<String> {
    let columns = column(text);
    text.lines()
        .map(|l| {
            let mut col = 0;
            let ws = l
                .chars()
                .take_while(|c| {
                    let drop = col < columns && matches!(c, ' ' | '\t');
                    col += if *c == '\t' { 4 - col % 4 } else { 1 };
                    drop
                })
                .count();
            l[ws..].trim_end().to_string()
        })
        .collect()
}

/// The first line of an item that is an ancestor's text, shown as the item's: on its own the item
/// ends before it.
fn ancestors_text(source: &str) -> Option<usize> {
    let alone = BlockDocument::new(source);
    (alone.count() > 1).then(|| alone.at(1).line)
}

/// A row's text, to compare with `expected`'s. An item's own lines are its body, byte for byte
/// (whitespace on an empty line is no text). An ancestor's text at its end and a block outside a
/// list are compared without their indentation: an edit takes it from an indented block, which
/// would continue the item it comes after. So are the wrapped lines of a block that became an
/// item.
fn text_of(row: &Row, expected: &Row) -> Vec<String> {
    if row.kind != BlockKind::ListItem {
        return dedented(&row.body);
    }
    let own = if expected.made_item {
        1
    } else {
        ancestors_text(&expected.source).unwrap_or(usize::MAX)
    };
    let mut out: Vec<String> = row
        .body
        .split('\n')
        .take(own)
        .map(|l| if l.trim().is_empty() { "" } else { l }.to_string())
        .collect();
    if expected.made_item {
        out[0] = out[0].trim_start().to_string();
        out.extend(row.body.lines().skip(1).map(|l| l.trim().to_string()));
    } else {
        let theirs: Vec<&str> = row.source.lines().skip(own).collect();
        out.extend(dedented(&theirs.join("\n")));
    }
    out
}

fn rows(doc: &BlockDocument) -> Vec<Row> {
    (0..doc.count())
        .map(|i| {
            let e = doc.at(i);
            Row {
                uid: e.uid,
                kind: e.kind,
                depth: e.depth,
                body: e.body.clone(),
                source: doc.block_source(i).to_string(),
                made_item: false,
            }
        })
        .collect()
}

/// What the outline shows of the rows, to compare with what is `expected` of them.
fn shown(rows: &[Row], expected: &[Row]) -> Vec<(BlockKind, usize, Vec<String>)> {
    rows.iter()
        .enumerate()
        .map(|(i, r)| (r.kind, r.depth, text_of(r, expected.get(i).unwrap_or(r))))
        .collect()
}

fn uids(rows: &[Row]) -> Vec<u64> {
    rows.iter().map(|r| r.uid).collect()
}

fn is_item(row: &Row) -> bool {
    row.kind == BlockKind::ListItem
}

/// The row after the last one under row `i`.
fn end(rows: &[Row], i: usize) -> usize {
    if !is_item(&rows[i]) {
        return i + 1;
    }
    (i + 1..rows.len())
        .find(|&j| !is_item(&rows[j]) || rows[j].depth <= rows[i].depth)
        .unwrap_or(rows.len())
}

fn previous_sibling(rows: &[Row], i: usize) -> Option<usize> {
    let j = (0..i).rev().find(|&j| rows[j].depth <= rows[i].depth)?;
    (rows[j].depth == rows[i].depth).then_some(j)
}

fn next_sibling(rows: &[Row], i: usize) -> Option<usize> {
    let j = end(rows, i);
    (j < rows.len() && rows[j].depth == rows[i].depth).then_some(j)
}

fn pinned(rows: &[Row]) -> usize {
    rows.iter()
        .take_while(|r| r.kind == BlockKind::Frontmatter)
        .count()
}

/// The rows of `[first, last]` whose parent is outside of it.
fn tops(rows: &[Row], first: usize, last: usize) -> Vec<usize> {
    let mut out = Vec::new();
    let mut i = first;
    while i <= last {
        // (A range that begins inside a subtree rises through the levels.)
        if rows[i].kind != BlockKind::Frontmatter {
            out.push(i);
            i = end(rows, i);
        } else {
            i += 1;
        }
    }
    out
}

/// A block made a list item; whether it is one.
fn show_to_item(row: &mut Row) -> bool {
    if !is_item(row) {
        if matches!(row.kind, BlockKind::Frontmatter | BlockKind::Rule) {
            return false;
        }
        row.kind = BlockKind::ListItem;
        row.made_item = true;
    }
    true
}

/// Tab on one row; whether it went a level deeper.
fn show_indent(rows: &mut [Row], i: usize) -> bool {
    if !show_to_item(&mut rows[i]) {
        return false;
    }
    match previous_sibling(rows, i) {
        Some(s) if is_item(&rows[s]) => {
            let end = end(rows, i);
            for row in &mut rows[i..end] {
                row.depth += 1;
            }
            true
        }
        _ => false,
    }
}

/// Shift+Tab on one row: the siblings after it come under it.
fn show_outdent(rows: &mut [Row], i: usize) {
    if rows[i].depth == 0 {
        return;
    }
    let end = end(rows, i);
    for row in &mut rows[i..end] {
        row.depth -= 1;
    }
}

/// The range's top rows with everything under them, when they are siblings in a row.
fn sibling_range(rows: &[Row], first: usize, last: usize) -> Option<(usize, usize)> {
    let tops = tops(rows, first, last);
    let together = tops
        .windows(2)
        .all(|w| next_sibling(rows, w[0]) == Some(w[1]));
    if tops.is_empty() || !together {
        return None;
    }
    Some((tops[0], end(rows, tops[tops.len() - 1])))
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Edit {
    Indent,
    Outdent,
    MoveUp,
    MoveDown,
    IndentRange,
    OutdentRange,
    MoveRangeUp,
    MoveRangeDown,
    ToParagraph,
    ToItem,
}

const EDITS: &[Edit] = &[
    Edit::Indent,
    Edit::Outdent,
    Edit::MoveUp,
    Edit::MoveDown,
    Edit::IndentRange,
    Edit::OutdentRange,
    Edit::MoveRangeUp,
    Edit::MoveRangeDown,
    Edit::ToParagraph,
    Edit::ToItem,
];

fn apply(doc: &mut BlockDocument, edit: Edit, first: usize, last: usize) -> EditResult {
    match edit {
        Edit::Indent => doc.indent(first),
        Edit::Outdent => doc.outdent(first),
        Edit::MoveUp => doc.move_up(first),
        Edit::MoveDown => doc.move_down(first),
        Edit::IndentRange => doc.indent_range(first, last),
        Edit::OutdentRange => doc.outdent_range(first, last),
        Edit::MoveRangeUp => doc.move_range_up(first, last),
        Edit::MoveRangeDown => doc.move_range_down(first, last),
        Edit::ToParagraph => doc.convert_to_paragraph(first),
        Edit::ToItem => doc.convert_to_list(first),
    }
}

/// What the outline shows after `edit`, and the uids of the rows it moves.
fn shown_after(before: &[Row], edit: Edit, first: usize, last: usize) -> (Vec<Row>, Vec<u64>) {
    let mut rows = before.to_vec();
    let nothing = |rows: Vec<Row>| (rows, Vec::new());
    match edit {
        Edit::Indent | Edit::IndentRange => {
            let tops = tops(&rows, first, last);
            let mut moved = Vec::new();
            for i in tops {
                moved.extend(uids(&rows[i..end(&rows, i)]));
                if !show_indent(&mut rows, i) && edit == Edit::IndentRange {
                    return nothing(before.to_vec());
                }
            }
            (rows, moved)
        }
        Edit::Outdent | Edit::OutdentRange => {
            let mut moved = Vec::new();
            for i in tops(&rows, first, last).into_iter().rev() {
                moved.extend(uids(&rows[i..end(&rows, i)]));
                show_outdent(&mut rows, i);
            }
            (rows, moved)
        }
        Edit::MoveUp | Edit::MoveRangeUp => {
            let Some((a, end)) = sibling_range(&rows, first, last) else {
                return nothing(rows);
            };
            match previous_sibling(&rows, a) {
                Some(s) if s >= pinned(&rows) => {
                    let moved = uids(&rows[s..end]);
                    rows[s..end].rotate_left(a - s);
                    (rows, moved)
                }
                _ => nothing(rows),
            }
        }
        Edit::MoveDown | Edit::MoveRangeDown => {
            let Some((a, t)) = sibling_range(&rows, first, last) else {
                return nothing(rows);
            };
            if t >= rows.len() || rows[t].depth != rows[a].depth {
                return nothing(rows);
            }
            let end = end(&rows, t);
            let moved = uids(&rows[a..end]);
            rows[a..end].rotate_left(t - a);
            (rows, moved)
        }
        Edit::ToParagraph => {
            if !is_item(&rows[first]) || rows[first].depth > 0 {
                return nothing(rows);
            }
            let end = end(&rows, first);
            let moved = uids(&rows[first..end]);
            rows[first].kind = BlockKind::Paragraph;
            for row in &mut rows[first + 1..end] {
                row.depth -= 1;
            }
            (rows, moved)
        }
        Edit::ToItem => {
            show_to_item(&mut rows[first]);
            let moved = vec![rows[first].uid];
            (rows, moved)
        }
    }
}

const TABS: &[&str] = &["", "\t", "\t\t", "\t\t\t"];
const SPACES: &[&str] = &[
    "",
    " ",
    "  ",
    "   ",
    "    ",
    "     ",
    "      ",
    "        ",
    "         ",
];
const MIXED: &[&str] = &[
    "", "  ", "   ", "    ", "\t", " \t", "  \t", "    \t", "\t ", "\t  ", "\t   ", "      ",
    "\t\t", "\t    ", "        ", "\t\t  ", "  \t\t", "\t\t\t",
];

/// A note in one style of indentation: front matter, headings and paragraphs between its lists,
/// numbered and bulleted items with wrapped lines, second paragraphs, blank lines and code.
fn note() -> impl Strategy<Value = String> {
    prop_oneof![
        1 => Just(TABS),
        1 => Just(SPACES),
        3 => Just(MIXED),
    ]
    .prop_flat_map(|style| {
        let ws = move || proptest::sample::select(style);
        let marker = proptest::sample::select(
            &["- ", "- ", "- ", "* ", "1. ", "2. ", "3) ", "-\t", "-   "][..],
        );
        let more = prop_oneof![
            10 => Just(String::new()),
            2 => ws().prop_map(|w| format!("{w}  dalej ąę\n")),
            1 => Just("leniwa linia ść\n".to_string()),
            2 => ws().prop_map(|w| format!("\n{w}  drugi akapit źż\n")),
            1 => ws().prop_map(|w| format!("{w}  ```py\n{w}  if ż:\n{w}  \tkod()\n{w}  ```\n")),
            1 => ws().prop_map(|w| format!("\n{w}```\n{w}raz\n\n{w}    dwa\n{w}```\n")),
            1 => Just("\n".to_string()),
        ];
        let item = (ws(), marker, more);
        let block = prop_oneof![
            12 => item.prop_map(|(w, m, more)| (format!("{w}{m}"), more)),
            1 => Just(("\n".to_string(), " akapitu\n\n".to_string())),
            1 => Just(("\n## ".to_string(), String::new())),
        ];
        (
            proptest::collection::vec(block, 2..10),
            proptest::sample::select(&["", "", "---\ntytuł: Łódź\n---\n"][..]),
            any::<bool>(),
            any::<bool>(),
        )
    })
    .prop_map(|(blocks, front, crlf, final_newline)| {
        let mut out = front.to_string();
        for (k, (head, more)) in blocks.into_iter().enumerate() {
            // Each block says which one it is.
            out += &format!("{head}Żółw {k}\n{more}");
        }
        if !final_newline {
            out.truncate(out.trim_end().len());
        }
        if crlf { out.replace('\n', "\r\n") } else { out }
    })
}

/// A list as people and formatters write it with spaces: every child stands at its parent's text
/// or a little behind it, in one column with its siblings.
fn clean_note() -> impl Strategy<Value = String> {
    let marker = proptest::sample::select(&["- ", "- ", "* ", "1. ", "2) "][..]);
    let item = (0usize..5, marker, 0usize..3, any::<bool>());
    (0usize..4, proptest::collection::vec(item, 2..10)).prop_map(|(top, items)| {
        let mut out = String::new();
        let mut columns = vec![top]; // of the items at each depth, the next one's too
        for (k, (depth, marker, behind, wrapped)) in items.into_iter().enumerate() {
            columns.truncate(depth + 1);
            let column = columns[columns.len() - 1];
            let text = column + marker.len();
            out += &format!("{}{marker}Żółw {k}\n", " ".repeat(column));
            if wrapped {
                out += &format!("{}dalej ąę\n", " ".repeat(text));
            }
            columns.push(text + behind);
        }
        out
    })
}

/// Every child in a list by its uid: its parent's uid, how many columns it stands behind its
/// parent's marker, and how many the parent's text does.
fn steps(rows: &[Row]) -> BTreeMap<u64, (u64, usize, usize)> {
    let mut path: Vec<&Row> = Vec::new();
    let mut out = BTreeMap::new();
    for row in rows {
        path.truncate(if is_item(row) { row.depth } else { 0 });
        if let Some(parent) = path.last() {
            let line = parent.source.lines().next().unwrap_or_default();
            let marker = line.trim_start_matches([' ', '\t']);
            let digits = marker.bytes().take_while(u8::is_ascii_digit).count();
            let step = column(&row.source) - column(line);
            out.insert(
                row.uid,
                (parent.uid, step, digits.max(1) + 1 + digits.min(1)),
            );
        }
        if is_item(row) {
            path.push(row);
        }
    }
    out
}

/// A list item's lines without its number (the numbers around a moved item follow it).
fn unnumbered(source: &str) -> String {
    let text = source.trim_start_matches([' ', '\t']);
    let digits = text.bytes().take_while(u8::is_ascii_digit).count();
    let ws = &source[..source.len() - text.len()];
    format!("{ws}{}", &text[digits..])
}

fn source_of(row: &Row) -> Vec<String> {
    if row.kind == BlockKind::ListItem {
        vec![unnumbered(&row.source)]
    } else {
        dedented(&row.source)
    }
}

fn check(
    text: &str,
    clean: bool,
    edit: Edit,
    first: usize,
    last: usize,
) -> Result<(), TestCaseError> {
    let mut doc = BlockDocument::new(text);
    let (first, last) = (first % doc.count(), last % doc.count());
    let (first, last) = match edit {
        Edit::IndentRange | Edit::OutdentRange | Edit::MoveRangeUp | Edit::MoveRangeDown => {
            (first.min(last), first.max(last))
        }
        _ => (first, first),
    };
    let before = rows(&doc);
    // (A block of more lines can become more blocks as a paragraph: another matter.)
    if edit == Edit::ToParagraph && before[first].body.contains('\n') {
        return Ok(());
    }
    let (expected, moved) = shown_after(&before, edit, first, last);
    // (Neither is a wrapped line that starts with a number: in a paragraph text, in an item one
    // more item.)
    let numbered = |l: &str| l.trim_start().starts_with(|c: char| c.is_ascii_digit());
    if expected
        .iter()
        .any(|r| r.made_item && r.body.lines().skip(1).any(numbered))
    {
        return Ok(());
    }
    apply(&mut doc, edit, first, last);
    let written = doc.to_string();
    let context = format!("{edit:?} {first}..={last}: {text:?} -> {written:?}");
    let now = rows(&doc);
    prop_assert_eq!(uids(&now), uids(&expected), "{}", context);
    let wanted = shown(&expected, &expected);
    prop_assert_eq!(
        shown(&now, &expected),
        &wanted[..],
        "in the document, {}",
        context
    );
    let read = rows(&BlockDocument::new(&written));
    prop_assert_eq!(shown(&read, &expected), wanted, "read again, {}", context);
    if text.contains("\r\n") {
        prop_assert!(
            !written.replace("\r\n", "").contains(['\n', '\r']),
            "{}",
            context
        );
    }
    // The list after the moved rows comes out to the item that is now before it when it would come
    // under that one: after a block made an item, and after a moved item where it is code to
    // others.
    let far = |r: &Row| is_item(r) && r.depth == 0 && column(&r.source) >= 4;
    let after = before.iter().rposition(|r| moved.contains(&r.uid));
    let after = after.map_or(before.len(), |k| k + 1);
    let came_before = before.get(after).is_some_and(|next| {
        let item = now[..after].iter().rfind(|r| r.depth == 0);
        match edit {
            Edit::Indent | Edit::IndentRange | Edit::ToItem => {
                before[first..=last].iter().any(|r| !is_item(r))
            }
            Edit::MoveUp | Edit::MoveDown | Edit::MoveRangeUp | Edit::MoveRangeDown => {
                far(next)
                    && item.is_some_and(|r| is_item(r) && column(&r.source) < column(&next.source))
            }
            _ => false,
        }
    });
    let joined: Vec<u64> = before[after..]
        .iter()
        .take_while(|r| came_before && is_item(r))
        .map(|r| r.uid)
        .collect();
    for row in &before {
        if !moved.contains(&row.uid) && !joined.contains(&row.uid) {
            let kept = now.iter().find(|r| r.uid == row.uid).map(source_of);
            prop_assert_eq!(kept, Some(source_of(row)), "{}", context);
        }
    }
    // Other Markdown readers count a child from its parent's text on: where every child stands
    // there, each beside its siblings, it still does.
    let (was, is) = (steps(&before), steps(&now));
    if clean {
        for (uid, &(parent, step, width)) in &was {
            prop_assert!(step >= width, "a clean note, {}", context);
            let now = is.get(uid).filter(|c| c.0 == parent);
            prop_assert!(
                now.is_none_or(|c| c.1 >= width),
                "no child to others, {}",
                context
            );
        }
    }
    // (Two items that change places also change their indentations: the count stays.)
    if matches!(
        edit,
        Edit::Indent | Edit::MoveUp | Edit::MoveDown | Edit::ToItem
    ) {
        let count = |rows: &[Row]| rows.iter().filter(|r| far(r)).count();
        prop_assert!(count(&now) <= count(&before), "code to others, {}", context);
    }
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(4096))]

    #[test]
    fn every_block_keeps_the_parent_the_outline_shows(
        text in note(),
        edit in proptest::sample::select(EDITS),
        first in 0usize..12,
        last in 0usize..12,
    ) {
        check(&text, false, edit, first, last)?;
    }

    #[test]
    fn a_child_to_other_readers_stays_one(
        text in clean_note(),
        edit in proptest::sample::select(EDITS),
        first in 0usize..12,
        last in 0usize..12,
    ) {
        check(&text, true, edit, first, last)?;
    }
}
