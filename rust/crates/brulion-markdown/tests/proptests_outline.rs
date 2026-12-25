//! Property tests of the edits that change a block's place in the outline — indent, outdent, a
//! move up or down, each of one block and of a range, a list item turned into a paragraph,
//! another block into an item, a new item, one deleted alone, code typed into one — over notes
//! whose levels are written with tabs, with spaces and with both. After the edit
//! * every block has the parent, the order and the text the outline showed, in the document and in
//!   the file read again; fenced code that an item leaves open has a line that closes it where the
//!   blocks after it would become part of it, and only there;
//! * the lines of the blocks that the edit does not move keep their bytes, but for those that go
//!   with a number of a digit more or less;
//! * every text of theirs belongs to the item it belonged to, and code keeps its own indentation;
//! * a child is one to other Markdown readers when it was, and no top-level item becomes code.
//!
//! What the outline shows after an edit is worked out here on a plain list of rows (depths and
//! texts, no columns), not taken from the document.

use brulion_markdown::structure::{LineRole, Node, StructureOptions, parse_structure};
use brulion_markdown::*;
use proptest::prelude::*;
use std::collections::{BTreeMap, BTreeSet};

/// One row of the outline.
#[derive(Debug, Clone)]
struct Row {
    /// 0: of a block the edit makes.
    uid: u64,
    kind: BlockKind,
    depth: usize,
    /// Which line of the note it begins on.
    line: usize,
    body: String,
    source: String,
    /// The line that closes its code, and which line of the note it is.
    closing: Option<(usize, String)>,
    /// The edit made it a list item.
    made_item: bool,
    /// What its lines are to keep of the indentation the document shows (see [`shown_indented`]).
    indented: Vec<Indented>,
}

/// How the document shows the indentation of a line.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Indented {
    /// Byte for byte.
    AsWritten,
    /// Code, counted from the line that opens it, this one: how wide a tab is depends on where the
    /// item stands, so in a row with tabs the code can only stay the same to a reader.
    AsCode(usize),
    /// Not as Markdown has it.
    Otherwise,
}

/// The column a line's text starts at (a tab ends at a multiple of 4).
fn column(line: &str) -> usize {
    line.chars()
        .take_while(|c| matches!(c, ' ' | '\t'))
        .fold(0, |col, c| col + if c == '\t' { 4 - col % 4 } else { 1 })
}

/// The columns the marker of an item with this first line ends at and its text begins at.
fn columns(line: &str) -> (usize, usize) {
    let marker = line.trim_start_matches([' ', '\t']);
    let digits = marker.bytes().take_while(u8::is_ascii_digit).count();
    let end = column(line) + digits + 1;
    let blanks = marker[digits + 1..]
        .chars()
        .take_while(|c| matches!(c, ' ' | '\t'));
    let text = blanks.fold(end, |col, c| col + if c == '\t' { 4 - col % 4 } else { 1 });
    let empty = marker[digits + 1..].trim().is_empty();
    (end, if empty { end + 1 } else { text })
}

/// The column other Markdown readers take the text to begin at: right behind the marker when it
/// is five columns or more away (it is code then).
fn text_column(line: &str) -> usize {
    let (end, text) = columns(line);
    if text > end + 4 { end + 1 } else { text }
}

/// A line without its indentation up to column `to`, and how many columns a tab across that one
/// goes past it.
fn cut(line: &str, to: usize) -> (&str, usize) {
    let mut col = 0;
    for (k, c) in line.char_indices() {
        if col >= to || !matches!(c, ' ' | '\t') {
            return (&line[k..], col.saturating_sub(to));
        }
        col += if c == '\t' { 4 - col % 4 } else { 1 };
    }
    ("", 0)
}

/// A line from column `from` on, with what a tab across it leaves behind it as spaces.
fn behind(line: &str, from: usize) -> String {
    let (text, past) = cut(line, from);
    " ".repeat(past) + text
}

/// Lines by their texts, no two of them alike: each has the number of its block, and one that is
/// only a fence (there can be more like it, in code) is named with the line before it (without its
/// marker, whose number can change).
fn names<'a>(lines: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut before = String::new();
    let name = |line: &str| {
        let text = line.trim();
        if fence_of(text).is_some() {
            before = format!("{before} {text}");
            return before.clone();
        }
        if !text.is_empty() {
            let marker = |c: char| c.is_ascii_digit() || "-*+.) ".contains(c);
            before = text.trim_start_matches(marker).to_string();
        }
        text.to_string()
    };
    lines.map(name).collect()
}

/// What a note says of its lines, found by their [`names`]: the first line of the item it belongs
/// to, and of a line in code the code as other readers show it, from the column on in which the
/// line that opens it stands.
type Texts = BTreeMap<String, (String, Option<String>)>;

fn texts(note: &str) -> Texts {
    let read = parse_structure(note, StructureOptions::default());
    let names = names(read.lines.iter().map(|l| l.text));
    let mut out = BTreeMap::new();
    for node in &read.nodes {
        let item = node.kind == BlockKind::ListItem;
        let mut owner = String::new();
        let mut fence = None;
        for own in &node.own {
            let line = read.lines[own.view.line].text;
            let first = item && own.view.line == node.line;
            let name = if first {
                owner = read.text(&own.view)[own.start..].trim().to_string();
                &owner
            } else {
                &names[own.view.line]
            };
            match own.role {
                _ if name.is_empty() => {}
                LineRole::Fence => {
                    let col = if first {
                        text_column(line)
                    } else {
                        column(line)
                    };
                    fence = fence.is_none().then_some(col);
                    out.insert(name.clone(), (owner.clone(), None));
                }
                LineRole::Code => {
                    let code = fence.map(|col| behind(line, col));
                    out.insert(name.clone(), (owner.clone(), code));
                }
                _ => drop(out.insert(name.clone(), (owner.clone(), None))),
            }
        }
    }
    out
}

/// The block each line of a note belongs to, by their numbers.
fn owners(note: &str) -> BTreeMap<usize, usize> {
    let read = parse_structure(note, StructureOptions::default());
    let mut out = BTreeMap::new();
    for (n, node) in read.nodes.iter().enumerate() {
        out.extend(node.own.iter().map(|own| (own.view.line, n)));
    }
    out
}

/// The lines of a text without the indentation of its first one.
fn dedented(text: &str) -> Vec<String> {
    let line = |l| behind(l, column(text)).trim_end().to_string();
    text.lines().map(line).collect()
}

/// The first line of an item that is an ancestor's text, shown as the item's: on its own the item
/// ends before it.
fn ancestors_text(source: &str) -> Option<usize> {
    let alone = BlockDocument::new(source);
    (alone.count() > 1).then(|| alone.at(1).line)
}

/// The fence that opens or closes code on `line` of a block's text: its character and length, and
/// nothing behind it.
fn fence_of(line: &str) -> Option<(char, usize, bool)> {
    let line = line.trim();
    let ch = line.chars().next().filter(|c| matches!(c, '`' | '~'))?;
    let length = line.chars().take_while(|&c| c == ch).count();
    (length >= 3).then_some((ch, length, length == line.len()))
}

/// The code in the text of a block: the lines that open and close it, and what closes it.
fn code_in(body: &str) -> Vec<(usize, Option<usize>, String)> {
    let mut out: Vec<(usize, Option<usize>, String)> = Vec::new();
    for (k, line) in body.lines().enumerate() {
        let Some((ch, length, bare)) = fence_of(line) else {
            continue;
        };
        match out.last_mut().filter(|code| code.1.is_none()) {
            Some((_, close, fence)) if bare && fence.starts_with(ch) && length >= fence.len() => {
                *close = Some(k);
            }
            Some(_) => {}
            None => out.push((k, None, ch.to_string().repeat(length))),
        }
    }
    out
}

/// The code the text of a block leaves open: the line that opens it, and what would close it.
fn open_code(body: &str) -> Option<(usize, String)> {
    let (open, close, fence) = code_in(body).pop()?;
    close.is_none().then_some((open, fence))
}

/// Takes the lines that close code out of the rows as the file reads back; the document's rows
/// `now` know them.
fn without_closing_lines(read: &mut [Row], now: &[Row]) {
    for (row, now) in read.iter_mut().zip(now) {
        let closed = now.closing.as_ref().is_some_and(|(_, line)| {
            row.source.lines().last() == Some(line) && row.source.lines().count() > 1
        });
        if closed {
            for text in [&mut row.body, &mut row.source] {
                text.truncate(text.rfind('\n').unwrap_or_default());
                text.truncate(text.trim_end_matches('\r').len());
            }
        }
    }
}

/// The first row outside a list that leaves code open: read again, the code goes on to the end of
/// the note.
fn goes_on(rows: &[Row]) -> Option<usize> {
    let open = |r: &Row| !is_item(r) && open_code(&r.body).is_some();
    rows.iter().position(open).filter(|&k| k + 1 < rows.len())
}

/// The first item whose code, left open, goes on over the ancestor's text behind it now, up to a
/// line there that closes it: read again, what stands behind that line is no code any more.
fn ends_in_ancestors_text(expected: &[Row], now: &[Row]) -> Option<usize> {
    let ends = |(was, now): (&Row, &Row)| {
        let codes = code_in(&was.body);
        if !is_item(was) || codes.iter().all(|(_, close, _)| close.is_none()) {
            return false;
        }
        let Some(theirs) = ancestors_text(&was.source) else {
            return false;
        };
        let own = Vec::from_iter(was.body.lines().take(theirs)).join("\n");
        let closed = |open| codes.iter().any(|code| code.0 == open && code.1.is_some());
        ancestors_text(&now.source) != Some(theirs)
            && open_code(&own).is_some_and(|(open, _)| closed(open))
    };
    expected.iter().zip(now).position(ends)
}

/// The lines of an item as the document shows them. An ancestor's text at its end, from line
/// `theirs` on, is not shown from where it begins: here it is, for comparing.
fn shown_lines(row: &Row, theirs: usize) -> Vec<&str> {
    let mut lines = row.source.lines().skip(theirs).peekable();
    let from = lines.peek().map_or(0, |first| column(first));
    let own = row.body.split('\n').take(theirs);
    own.chain(lines.map(|line| cut(line, from).0)).collect()
}

/// Line `k` of a row's code that its line `open` begins, as Markdown has it: without what stands
/// before the code.
fn code_line(row: &Row, open: usize, k: usize) -> String {
    let line = |k: usize| row.source.lines().nth(k).unwrap_or_default();
    let from = if open == 0 {
        text_column(line(open))
    } else {
        column(line(open))
    };
    behind(line(k), from)
}

/// The document shows an item's code as Markdown has it. (How wide a tab is depends on where the
/// item stands: that counts where the code is further in than the item's text.)
fn shows_code_as_it_is(row: &Row) -> Result<(), TestCaseError> {
    let theirs = ancestors_text(&row.source).unwrap_or(usize::MAX);
    let lines: Vec<&str> = row.body.split('\n').take(theirs).collect();
    let behind_tab = |line: &str| line[..line.len() - line.trim_start().len()].contains('\t');
    for (open, close, _) in code_in(&row.body) {
        if open >= theirs {
            continue;
        }
        let from = if open == 0 { 0 } else { column(lines[open]) };
        for k in open + 1..close.unwrap_or(lines.len()).min(lines.len()) {
            if from == 0 || ![open, k].iter().any(|&k| behind_tab(lines[k])) {
                let as_read = code_line(row, open, k);
                prop_assert_eq!(behind(lines[k], from), as_read, "line {} of {:?}", k, row);
            }
        }
    }
    Ok(())
}

/// How the document shows the indentation of the lines of a row of `note`. It shows an item's lines
/// from the item's text on, and its code as far in behind the line that opens it as Markdown has
/// it. But an ancestor's text is not shown from where it begins.
fn shown_indented(row: &Row, note: &Texts) -> Vec<Indented> {
    let theirs = ancestors_text(&row.source).unwrap_or(usize::MAX);
    let codes = code_in(&row.body);
    let text = columns(row.source.lines().next().unwrap_or_default()).1;
    let behind_tab = |line: &str| line[..line.len() - line.trim_start().len()].contains('\t');
    let tabs = row.source.lines().any(behind_tab);
    let names = names(row.source.lines());
    let is_code = |name: &String| note.get(name).is_some_and(|(_, code)| code.is_some());
    let of_line = |(k, name): (usize, &String)| {
        let Some((_, Some(code))) = note.get(name) else {
            return if k < theirs {
                Indented::AsWritten
            } else {
                Indented::Otherwise
            };
        };
        let is_in = |&&(open, close, _): &&(usize, Option<usize>, String)| {
            open < k && close.is_none_or(|close| k < close)
        };
        match codes.iter().find(is_in) {
            // (Another item's own code, behind code that is left open: the item it is left open in
            // ends between the two.)
            Some(&(open, ..))
                if !names[open + 1..k]
                    .iter()
                    .all(|n| n.is_empty() || is_code(n)) =>
            {
                Indented::Otherwise
            }
            Some(&(open, ..)) if code_line(row, open, k) == *code => {
                if tabs || open >= theirs {
                    Indented::AsCode(open)
                } else {
                    Indented::AsWritten
                }
            }
            _ => Indented::Otherwise,
        }
    };
    let mut out: Vec<Indented> = names.iter().enumerate().map(of_line).collect();
    // (Neither is a line shown as it stands that closes code from before the text.)
    for (open, close, _) in codes {
        let before_text = |line: &str| open > 0 && column(line) < text;
        if row.source.lines().nth(open).is_some_and(before_text)
            && let Some(close) = close
        {
            out[close] = Indented::Otherwise;
        }
    }
    out
}

/// A row's text, to compare with `expected`'s. An item's lines are what the document shows of them,
/// their indentation as [`Indented`] says (whitespace on an empty line is no text; for code see
/// [`texts`] too). A block outside a list is compared without its indentation: an edit takes it
/// from an indented block, which would continue the item it comes after. So are the wrapped lines
/// of a block that became an item.
fn text_of(row: &Row, expected: &Row) -> Vec<String> {
    if !is_item(row) {
        return dedented(&row.body);
    }
    if expected.made_item || !is_item(expected) {
        return row.body.lines().map(|l| l.trim().to_string()).collect();
    }
    let theirs = ancestors_text(&expected.source).unwrap_or(usize::MAX);
    let lines = shown_lines(row, theirs);
    let of_line = |(k, line): (usize, &&str)| {
        let text = line.trim_start();
        match expected.indented.get(k) {
            _ if text.is_empty() => String::new(),
            Some(Indented::Otherwise) => text.to_string(),
            Some(&Indented::AsCode(open)) => code_line(row, open, k),
            _ => line.to_string(),
        }
    };
    lines.iter().enumerate().map(of_line).collect()
}

fn rows(doc: &BlockDocument) -> Vec<Row> {
    (0..doc.count())
        .map(|i| {
            let e = doc.at(i);
            let source = doc.block_source(i).to_string();
            let closing = doc.closed_source(i)[source.len()..]
                .trim_start_matches(['\r', '\n'])
                .to_string();
            Row {
                uid: e.uid,
                kind: e.kind,
                depth: e.depth,
                line: e.line,
                body: e.body.clone(),
                closing: (!closing.is_empty()).then(|| (e.line + source.lines().count(), closing)),
                source,
                made_item: false,
                indented: Vec::new(),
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
    NewSibling,
    NewChild,
    Delete,
    TypeCode,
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
    Edit::NewSibling,
    Edit::NewChild,
    Edit::Delete,
    Edit::TypeCode,
];

const NEW: &str = "Nowy ść";
const CODE: &str = "\n```js\nwpisany kod";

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
        Edit::NewSibling => doc.insert_after(Some(first), NEW, doc.at(first).depth, true),
        Edit::NewChild => doc.insert_after(Some(first), NEW, doc.at(first).depth + 1, true),
        Edit::Delete => doc.remove_lifting_children(first),
        Edit::TypeCode => doc.set_body(first, &format!("{}{CODE}", doc.at(first).body)),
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
        Edit::NewSibling | Edit::NewChild => {
            let child = edit == Edit::NewChild;
            let at = if child { first + 1 } else { end(&rows, first) };
            let new = Row {
                uid: 0,
                kind: BlockKind::ListItem,
                depth: rows[first].depth + usize::from(child),
                line: 0,
                body: NEW.to_string(),
                source: format!("- {NEW}"),
                closing: None,
                made_item: false,
                indented: Vec::new(),
            };
            rows.insert(at, new);
            (rows, Vec::new())
        }
        Edit::Delete => {
            let end = end(&rows, first);
            let moved = uids(&rows[first..end]);
            for row in &mut rows[first + 1..end] {
                row.depth -= 1;
            }
            rows.remove(first);
            (rows, moved)
        }
        Edit::TypeCode => {
            rows[first].body += CODE;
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
            &[
                "- ", "- ", "- ", "* ", "1. ", "2. ", "3) ", "8. ", "9. ", "9. ", "10. ", "99) ",
                "100. ", "-\t", "9.\t", "-   ",
            ][..],
        );
        // ("№": the number of the block.)
        let more = prop_oneof![
            10 => Just(String::new()),
            2 => ws().prop_map(|w| format!("{w}  dalej ąę №\n")),
            1 => Just("leniwa linia ść №\n".to_string()),
            2 => ws().prop_map(|w| format!("\n{w}  drugi akapit źż №\n")),
            2 => (ws(), 0usize..4).prop_map(|(w, further)| {
                let w = w.to_string() + &" ".repeat(further);
                format!("{w}```py\n{w}if ż №:\n{w}\tkod(№)\n{w}    dwa №\n{w}```\n")
            }),
            1 => ws().prop_map(|w| format!("\n{w}```\n{w}raz №\n\n{w}    dwa №\n{w}```\n")),
            1 => ws().prop_map(|w| format!("{w}  ~~~~ py\n{w}  if ż №:\n")),
            1 => (ws(), ws()).prop_map(|(v, w)| format!("\n{v}  ```\n{w}  kod №\n")),
            1 => Just("\n".to_string()),
        ];
        let item = (ws(), marker, more);
        let block = prop_oneof![
            12 => item.prop_map(|(w, m, more)| (format!("{w}{m}"), more)),
            1 => Just(("\n".to_string(), " akapitu №\n\n".to_string())),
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
            let more = more.replace('№', &k.to_string());
            out += &format!("{head}Żółw {k}\n{more}");
        }
        if !final_newline {
            out.truncate(out.trim_end().len());
        }
        if crlf { out.replace('\n', "\r\n") } else { out }
    })
}

/// A list as people and formatters write it with spaces: every child stands at its parent's text
/// or a little behind it, in one column with its siblings, and so does all of an item's text, also
/// what comes after its children.
fn clean_note() -> impl Strategy<Value = String> {
    // ("": the marker of the item before, or the number after its.)
    let marker = proptest::sample::select(
        &[
            "", "", "", "", "-", "-", "*", "1.", "2)", "8.", "9.", "9)", "98.", "99)",
        ][..],
    );
    let more = proptest::sample::select(
        &[
            "",
            "",
            "",
            "dalej ąę №\n",
            "dalej ąę №\n",
            "\ndrugi akapit №\n",
            "```\nkod №\n\twcięty №\n```\n",
            "```\nkod №\n",
        ][..],
    );
    let behind_children = proptest::sample::select(
        &[
            "\nakapit wyżej №\n",
            "\n```\nkod wyżej №\n\ttak samo №\n```\n",
        ][..],
    );
    let further_out = prop_oneof![
        5 => Just(None),
        1 => (1usize..4, behind_children).prop_map(Some),
    ];
    let item = (0usize..5, marker, 0usize..3, more, further_out);
    (0usize..4, proptest::collection::vec(item, 2..10)).prop_map(|(top, items)| {
        let mut out = String::new();
        // Of the items at each depth, the next one's too: their column and the last marker. And
        // the columns of the texts of those that are open.
        let mut levels = vec![(top, "-".to_string())];
        let mut texts: Vec<usize> = Vec::new();
        for (k, (depth, marker, behind, more, further_out)) in items.into_iter().enumerate() {
            levels.truncate(depth + 1);
            let last = levels.len() - 1;
            let (column, before) = &mut levels[last];
            let (number, end) = before.split_at(before.len() - 1);
            *before = match number.parse::<u32>() {
                _ if !marker.is_empty() => marker.to_string(),
                Ok(n) => format!("{}{end}", n + 1),
                Err(_) => before.clone(),
            };
            let text = *column + before.len() + 1;
            out += &format!("{}{before} Żółw {k}\n", " ".repeat(*column));
            let mut write = |lines: &str, column: usize| {
                for line in lines.replace('№', &k.to_string()).lines() {
                    let ws = if line.is_empty() { 0 } else { column };
                    out += &format!("{}{line}\n", " ".repeat(ws));
                }
            };
            write(more, text);
            texts.truncate(last);
            texts.push(text);
            let open = open_code(more).is_some();
            if !open {
                levels.push((text + behind, "-".to_string()));
            } // (below it, everything is its code)
            if let Some((up, lines)) = further_out
                && let Some(of) = last.checked_sub(up)
                && !(open && lines.contains("```"))
            {
                write(lines, texts[of]);
                levels.truncate(of + 2);
            }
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
            let step = column(&row.source) - column(line);
            out.insert(
                row.uid,
                (parent.uid, step, text_column(line) - column(line)),
            );
        }
        if is_item(row) {
            path.push(row);
        }
    }
    out
}

/// Where other Markdown readers count a child, when its parent's text begins `width` columns
/// behind the parent's marker.
fn child_place(width: usize) -> std::ops::Range<usize> {
    width..width + 4
}

/// A list item's lines without its number (the numbers around a moved item follow it).
fn unnumbered(source: &str) -> String {
    let text = source.trim_start_matches([' ', '\t']);
    let digits = text.bytes().take_while(u8::is_ascii_digit).count();
    let ws = &source[..source.len() - text.len()];
    format!("{ws}{}", &text[digits..])
}

/// The rows whose number got a digit more or less, with all that is under them: their lines go
/// with the number.
fn renumbered(before: &[Row], now: &[Row]) -> Vec<u64> {
    let width =
        |row: &Row| row.source.trim_start().len() - unnumbered(&row.source).trim_start().len();
    let mut out = Vec::new();
    let mut under = None;
    for row in now {
        if under.is_some_and(|depth| !is_item(row) || row.depth <= depth) {
            under = None;
        }
        let was = before.iter().find(|r| r.uid == row.uid);
        if under.is_none() && was.is_some_and(|r| width(r) != width(row)) {
            under = Some(row.depth);
        }
        if under.is_some() {
            out.push(row.uid);
        }
    }
    out
}

fn source_of(row: &Row) -> Vec<String> {
    if row.kind == BlockKind::ListItem {
        vec![unnumbered(&row.source)]
    } else {
        dedented(&row.source)
    }
}

/// Every text of the rows (see [`texts`]): the uid of the row that shows it.
fn shown_in(rows: &[Row]) -> BTreeMap<String, u64> {
    let mut out = BTreeMap::new();
    for row in rows {
        for (k, mut name) in names(row.source.lines()).into_iter().enumerate() {
            if k == 0 && is_item(row) {
                let marker = name.find([' ', '\t']).unwrap_or_default();
                name = name[marker..].trim().to_string();
            }
            out.insert(name, row.uid);
        }
    }
    out
}

/// A line of the item stands at or before its marker: an ancestor's text, which ends the items
/// between the two, or a lazy line.
fn shows_ancestors_text(row: &Row) -> bool {
    let mut wrapped = row.source.lines().skip(1).filter(|l| !l.trim().is_empty());
    wrapped.any(|l| column(l) <= column(&row.source))
}

/// What an edit makes of `text`, that is not worked out here.
fn is_another_matter(row: &Row, edit: Edit) -> bool {
    match edit {
        // (A block of more lines can become more blocks as a paragraph.)
        Edit::ToParagraph => row.body.contains('\n'),
        Edit::NewSibling | Edit::NewChild => !is_item(row),
        // (An ancestor's text goes with the row that shows it.)
        Edit::Delete => !is_item(row) || shows_ancestors_text(row),
        // (Typing in a row makes it the row's own.)
        Edit::TypeCode => {
            !is_item(row) || shows_ancestors_text(row) || open_code(&row.body).is_some()
        }
        _ => false,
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
    let mut before = rows(&doc);
    let texts_before = texts(text);
    for row in before.iter_mut().filter(|r| is_item(r)) {
        shows_code_as_it_is(row)?;
        row.indented = shown_indented(row, &texts_before);
    }
    if is_another_matter(&before[first], edit) {
        return Ok(());
    }
    let (mut expected, moved) = shown_after(&before, edit, first, last);
    // (Neither is a wrapped line that starts with a number worked out: in a paragraph text, in an
    // item one more item.)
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
    if let Some(at) = expected.iter().position(|r| r.uid == 0) {
        prop_assert!(now.len() == expected.len(), "a new row, {}", context);
        // (Behind the text of an item further out a new one is that item's child.)
        if now[at].depth < expected[at].depth && ancestors_text(&now[at - 1].source).is_some() {
            return Ok(());
        }
        let is_new = before.iter().all(|r| r.uid != now[at].uid);
        prop_assert!(is_new, "a new row, {}", context);
        expected[at].uid = now[at].uid;
    }

    // The outline, in the document and in the file.
    prop_assert_eq!(uids(&now), uids(&expected), "{}", context);
    let wanted = shown(&expected, &expected);
    prop_assert_eq!(
        shown(&now, &expected),
        &wanted[..],
        "in the document, {}",
        context
    );
    let read_back = |note: &str| {
        let mut read = rows(&BlockDocument::new(note));
        without_closing_lines(&mut read, &now);
        read
    };
    let goes_on = [goes_on(&expected), ends_in_ancestors_text(&expected, &now)];
    let goes_on = goes_on.into_iter().flatten().min();
    let sure = goes_on.unwrap_or(wanted.len());
    let read = read_back(&written);
    for (now, read) in now.iter().zip(&read).take(sure) {
        prop_assert_eq!(&now.body, &read.body, "read again, {}", context);
    }
    let read = shown(&read, &expected);
    prop_assert_eq!(
        &read[..sure.min(read.len())],
        &wanted[..sure],
        "read again, {}",
        context
    );
    prop_assert!(
        goes_on.is_some() || read.len() == wanted.len(),
        "read again, {}",
        context
    );
    for row in &now {
        let Some((at, closing)) = &row.closing else {
            continue;
        };
        let opens = |l: &str| {
            l.trim_start_matches(|c| c != '`' && c != '~')
                .starts_with(closing.trim())
        };
        prop_assert!(is_item(row) && row.source.lines().any(opens), "{}", context);
        // Without its closing line the code takes in what comes after it.
        let open = written.split_inclusive('\n').enumerate();
        let open: String = open.filter(|(k, _)| k != at).map(|(_, l)| l).collect();
        prop_assert!(
            shown(&read_back(&open), &expected) != wanted,
            "closed for nothing, {}",
            context
        );
    }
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
        let item = now[..after.min(now.len())].iter().rfind(|r| r.depth == 0);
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
    // Every other row keeps its lines, unless it or one it is under got a number of more or fewer
    // digits. (An ancestor's code that it shows can come to another item: to one that Shift+Tab
    // takes out, or to one that ended before text which goes along with a moved row. A line of the
    // code at that item's marker goes in, or it would end the code.)
    let stays = |uid: &u64| !moved.contains(uid) && !joined.contains(uid);
    let renumbered = renumbered(&before, &now);
    let out = matches!(edit, Edit::Outdent | Edit::OutdentRange);
    let texts_now = texts(&written);
    let comes_to_another = |row: &Row| {
        let owner = |texts: &Texts, line: &String| texts.get(line).map(|(owner, _)| owner.clone());
        let mut lines = names(row.source.lines()).into_iter();
        shows_ancestors_text(row)
            && lines.any(|line| owner(&texts_before, &line) != owner(&texts_now, &line))
    };
    for row in before
        .iter()
        .filter(|r| stays(&r.uid) && !renumbered.contains(&r.uid))
    {
        let only_names = comes_to_another(row);
        let lines_of = |row: &Row| {
            let lines = source_of(row);
            if only_names {
                names(lines.iter().flat_map(|l| l.lines()))
            } else {
                lines
            }
        };
        let kept = now.iter().find(|r| r.uid == row.uid).map(lines_of);
        prop_assert_eq!(kept, Some(lines_of(row)), "{}", context);
    }
    // Its children stay as well where every one that other readers saw is still one to them;
    // else they go, all of them, where such a child stands.
    let (was, is) = (steps(&before), steps(&now));
    let parent_of = |uid: &u64| is.get(uid).map(|child| child.0);
    for (uid, &(parent, step, width)) in &is {
        let Some(&(_, step_before, width_before)) = was.get(uid).filter(|c| c.0 == parent) else {
            continue;
        };
        if !stays(uid) || width == width_before {
            continue;
        }
        let place = child_place(width);
        let lost = was.iter().any(|(uid, (_, step, width))| {
            parent_of(uid) == Some(parent)
                && stays(uid)
                && child_place(*width).contains(step)
                && !place.contains(step)
        });
        prop_assert!(
            if lost {
                place.contains(&step)
            } else {
                step == step_before
            },
            "a child of a renumbered item, {}",
            context
        );
    }

    // Whose text it is, and the code.
    if goes_on.is_none() {
        let shown_in = shown_in(&before);
        // The lines that a row shows in code which another item's line opens, and those behind it:
        // they read otherwise there than on their own.
        let owners = owners(text);
        let mut in_anothers_code = BTreeSet::new();
        for row in &before {
            let names = names(row.body.lines());
            for (open, close, _) in code_in(&row.body) {
                let others =
                    |k: &usize| owners.get(&(row.line + k)) != owners.get(&(row.line + open));
                let first = (open..=close.unwrap_or(names.len() - 1)).find(others);
                let behind = first.unwrap_or(names.len())..names.len();
                in_anothers_code.extend(behind.filter(others).map(|k| names[k].clone()));
            }
        }
        let mut gone_with = before.iter().filter(|r| moved.contains(&r.uid));
        let line_gone = gone_with.any(shows_ancestors_text);
        // The items the moved ones were under.
        let mut left = moved.clone();
        for k in 0.. {
            let Some(&uid) = left.get(k) else { break };
            left.extend(was.get(&uid).map(|child| child.0));
        }
        let mut others_fence = false;
        for line in names(text.lines()) {
            let Some((owner, code)) = texts_before.get(&line) else {
                continue;
            };
            let is_fence = line.split(' ').any(|word| fence_of(word).is_some());
            let Some((owner_now, code_now)) = texts_now.get(&line) else {
                // (A block of code outside the list can have come behind another item.)
                let is_gone = edit != Edit::Delete && !is_fence;
                prop_assert!(!is_gone, "{line:?} is gone, {}", context);
                continue;
            };
            let is_moved = |line: &String| shown_in.get(line).is_some_and(|uid| !stays(uid));
            // (An ancestor's text that a row shows in its own code is that code when it becomes the
            // row's own.)
            let theirs = shown_in.get(owner) != shown_in.get(&line);
            let own_now = theirs && is_moved(&line) && in_anothers_code.contains(&line);
            // (What comes behind an item that Shift+Tab takes out is no more its old parent's; code
            // there can go on further as another item's.)
            let old_parents = out && shown_in.get(owner).is_some_and(|uid| left.contains(uid));
            others_fence |= is_fence && old_parents && owner_now != owner;
            prop_assert!(
                code_now == code || own_now || others_fence,
                "the code {code:?} is {code_now:?}, {}",
                context
            );
            // (An ancestor's text can be another one's when a line before it that ended the items
            // between has gone with the row that shows it.)
            prop_assert!(
                owner_now == owner
                    || is_moved(&line)
                    || is_moved(owner)
                    || (theirs && line_gone)
                    || old_parents,
                "{line:?} of {owner:?} is now of {owner_now:?}, {}",
                context
            );
        }
    }

    // Other Markdown readers count a child from its parent's text on, up to three columns behind
    // it: where every child stands there, each beside its siblings, it still does, and what an edit
    // puts under another item stands there too. (An item that Shift+Tab takes out from under a
    // longer number can come to have its children further behind its text: they stay beside the
    // siblings that come under it, whose lines the edit does not touch.)
    if clean {
        let to_others =
            |&(_, step, width): &(u64, usize, usize)| child_place(width).contains(&step);
        prop_assert!(was.values().all(to_others), "a clean note, {}", context);
        let under = matches!(edit, Edit::Indent | Edit::IndentRange | Edit::NewChild);
        for (uid, child) in &is {
            let same_parent = was.get(uid).is_some_and(|c| c.0 == child.0);
            prop_assert!(
                to_others(child) || (out && child.1 >= child.2) || !(same_parent || under),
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

/// Code is typed into a list item and left open, something else takes `gone` lines from `from` on
/// out of the file, and a letter is typed into a list item: what stood in the file stays there.
fn check_change_from_elsewhere(
    text: &str,
    typed: usize,
    (from, gone): (usize, usize),
    then: usize,
) -> Result<(), TestCaseError> {
    let item = |doc: &BlockDocument, n: usize| {
        let is_item = |&i: &usize| doc.at(i).kind == BlockKind::ListItem;
        let items: Vec<usize> = (0..doc.count()).filter(is_item).collect();
        (!items.is_empty()).then(|| items[n % items.len()])
    };
    // The blocks from `first` on, as the file has them.
    let blocks = |doc: &BlockDocument, first: usize| -> Vec<(BlockKind, usize, String)> {
        let block = |i| {
            (
                doc.at(i).kind,
                doc.at(i).depth,
                doc.closed_source(i).to_string(),
            )
        };
        (first..doc.count()).map(block).collect()
    };
    let mut doc = BlockDocument::new(text);
    let Some(i) = item(&doc, typed) else {
        return Ok(());
    };
    doc.set_body(i, &format!("{}\n```js\nlet ż = 1;", doc.at(i).body));
    let written = doc.to_string();
    let mut found: Vec<&str> = written.split_inclusive('\n').collect();
    let from = from % found.len();
    found.drain(from..(from + gone).min(found.len()));

    doc.reread(&found.concat());
    let context = format!("{written:?} found as {:?}", found.concat());
    prop_assert_eq!(doc.to_string(), found.concat(), "{}", context);
    let fresh = BlockDocument::new(&found.concat());
    prop_assert_eq!(blocks(&doc, 0), blocks(&fresh, 0), "{}", context);
    for i in 0..doc.count() {
        if doc.closed_source(i) == doc.block_source(i) {
            prop_assert_eq!(&doc.at(i).body, &fresh.at(i).body, "row {}, {}", i, context);
            continue;
        }
        // The line is the document's: the blocks after it would be others without it.
        let mut without = found.clone();
        without.remove(doc.at(i).line + doc.block_source(i).lines().count());
        let without = blocks(&BlockDocument::new(&without.concat()), i + 1);
        prop_assert!(without != blocks(&fresh, i + 1), "row {}, {}", i, context);
    }

    let Some(k) = item(&doc, then) else {
        return Ok(());
    };
    let (first, count) = (doc.at(k).line, doc.closed_source(k).lines().count());
    let body = doc.at(k).body.replacen(char::is_numeric, "ż", 1);
    // (An ancestor's text that the row shows becomes its own: the items it ended go on then, code
    // behind them is another one's, and the note can get a line that closes it.)
    let closes = shows_ancestors_text(&rows(&doc)[k]);
    doc.set_body(k, &body);
    // (Every edit counts the lists anew, and an item's lines go with its number.)
    let lines = |note: &str| -> Vec<String> {
        let words = |line: &str| Vec::from_iter(unnumbered(line).split_whitespace()).join(" ");
        let lines = note.lines().filter(|l| !closes || fence_of(l).is_none());
        lines.map(words).collect()
    };
    let now = lines(&doc.to_string());
    let (before, rest) = (found[..first].concat(), found[first + count..].concat());
    prop_assert!(
        now.starts_with(&lines(&before)) && now.ends_with(&lines(&rest)),
        "row {}, {}: {:?}",
        k,
        context,
        now
    );
    Ok(())
}

/// Lists whose items have comments and fences in any order: a comment can hide a fence, and code
/// that an item leaves open makes text of a comment in an item after it.
fn commented_list() -> impl Strategy<Value = String> {
    let blanks = ["", "  ", "\t", "    ", "      ", "\t\t"];
    let markers = ["- ", "- ", "10. ", "", "", ""];
    let texts = [
        "Żółw",
        "%% ąę %%",
        "%% ąę",
        "ąę %%",
        "```",
        "```js",
        "~~~",
        "%% ```",
        "%% ąę %% ```",
        "``` %%",
        "`%%` ąę",
    ];
    let line = (
        proptest::sample::select(blanks.to_vec()),
        proptest::sample::select(markers.to_vec()),
        proptest::sample::select(texts.to_vec()),
    );
    proptest::collection::vec(line, 2..14).prop_map(|lines| {
        let line = |(blanks, marker, text)| format!("{blanks}{marker}{text}\n");
        "- Kot\n".to_string() + &lines.into_iter().map(line).collect::<String>()
    })
}

/// Fenced code in a note: the line that opens it, and the last one with text that is in it.
#[derive(Debug)]
struct Fenced {
    open: usize,
    last: usize,
    is_closed: bool,
}

fn fenced_code(note: &str) -> Vec<Fenced> {
    let mut out: Vec<Fenced> = Vec::new();
    let read = parse_structure(note, StructureOptions::default());
    for node in &read.nodes {
        let mut is_open = false;
        for own in &node.own {
            let (line, is_fence) = (own.view.line, own.role == LineRole::Fence);
            match out.last_mut().filter(|_| is_open) {
                Some(code) if is_fence => {
                    (code.last, code.is_closed) = (line, true);
                    is_open = false;
                }
                Some(code) if !read.lines[line].text.trim().is_empty() => code.last = line,
                None if is_fence => {
                    out.push(Fenced {
                        open: line,
                        last: line,
                        is_closed: false,
                    });
                    is_open = true;
                }
                _ => {}
            }
        }
    }
    out
}

/// Whether without its line `closing` other lines of a note belong to other blocks, or are code
/// that they are not with it.
fn is_needed(note: &str, closing: usize) -> bool {
    let read = |note: &str| -> BTreeMap<usize, (usize, LineRole)> {
        let read = parse_structure(note, StructureOptions::default());
        let own = |(n, node): (usize, &Node)| -> Vec<_> {
            let own = node.own.iter();
            own.map(|own| (own.view.line, (n, own.role))).collect()
        };
        read.nodes.iter().enumerate().flat_map(own).collect()
    };
    let mut lines: Vec<&str> = note.split_inclusive('\n').collect();
    lines.remove(closing);
    let (with, without) = (read(note), read(&lines.concat()));
    let is_other = |k: usize| with.get(&(k + usize::from(k >= closing))) != without.get(&k);
    (0..lines.len()).any(|k| !lines[k].trim().is_empty() && is_other(k))
}

/// Read again, the note of a document has a line that closes code behind each list item that needs
/// one, and behind no other. That is as far as the blocks begin on the lines where the document
/// has them and no comment goes over the end of one: from there on the note has other blocks,
/// whatever closes the code. A line that stands there opens none, all the same, as long as no block
/// before it left code open that nothing closes.
fn check_closing_lines(doc: &BlockDocument, context: &str) -> Result<(), TestCaseError> {
    let note = doc.to_string();
    let (codes, read) = (fenced_code(&note), BlockDocument::new(&note));
    // (The one behind the last block begins behind the last line.)
    let line = |doc: &BlockDocument, i| {
        if i < doc.count() {
            doc.at(i).line
        } else {
            usize::MAX
        }
    };
    let end = |i: usize| doc.at(i).line + doc.block_source(i).lines().count();
    let line_of = |at: usize| note[..at].matches('\n').count();
    let comments = parse_structure(&note, StructureOptions::default()).comments;
    let is_split = |&i: &usize| {
        let mut comments = comments.iter();
        comments.any(|&(from, to)| line_of(from) < end(i) && line_of(to) >= end(i))
    };
    let split = (0..doc.count()).find(is_split).unwrap_or(usize::MAX);
    for i in 0..doc.count() {
        let of_block = |c: &&Fenced| (doc.at(i).line..end(i)).contains(&c.open);
        let last = codes.iter().filter(of_block).map(|c| c.last).max();
        if doc.closed_source(i) != doc.block_source(i) {
            let opens = codes.iter().any(|c| c.open == end(i));
            prop_assert!(!opens, "line {} opens code, {context}", end(i));
        } else if last >= Some(end(i)) {
            break;
        }
    }
    for i in (0..doc.count()).take_while(|i| i + 1 < split) {
        let (first, end, next) = (doc.at(i).line, end(i), line(doc, i + 1));
        if line(&read, i) != first || line(&read, i + 1) < end {
            break;
        }
        if doc.at(i).kind != BlockKind::ListItem {
            continue;
        }
        let of_block = |c: &&Fenced| (first..end).contains(&c.open);
        let code = codes.iter().filter(of_block).max_by_key(|c| c.open);
        if doc.closed_source(i) != doc.block_source(i) {
            let is_closed = code.is_some_and(|c| c.is_closed && c.last == end);
            prop_assert!(is_closed, "line {end} closes no code, {context}");
            // (Where the next block is another one also with the line, it does no harm.)
            let is_wanted = line(&read, i + 1) != next || is_needed(&note, end);
            prop_assert!(is_wanted, "nothing needs line {end}, {context}");
        } else if let Some(code) = code {
            prop_assert!(
                code.last < next,
                "{code:?} goes on behind its block, {context}"
            );
        }
    }
    Ok(())
}

/// A step in a list with comments: an [`Edit`] of a range, or a text typed behind a block's.
#[derive(Debug, Clone, Copy)]
enum Step {
    Edit(Edit, usize, usize),
    Type(usize, &'static str),
}

fn step() -> impl Strategy<Value = Step> {
    let typed = ["ą", "\n```", "\n~~~", "\n%% ąę %%", " %%", "\n%%", ""];
    prop_oneof![
        (proptest::sample::select(EDITS), 0usize..12, 0usize..12)
            .prop_map(|(edit, first, last)| Step::Edit(edit, first, last)),
        (0usize..12, proptest::sample::select(typed.to_vec()))
            .prop_map(|(row, text)| Step::Type(row, text)),
    ]
}

fn check_steps_with_comments(text: &str, steps: &[Step]) -> Result<(), TestCaseError> {
    let mut doc = BlockDocument::new(text);
    let mut long_way = doc.clone();
    long_way.set_typing_shortcut(false);
    let mut context = format!("{text:?}");
    for &step in steps {
        if doc.count() == 0 {
            break;
        }
        for doc in [&mut doc, &mut long_way] {
            let row = |k: usize| k % doc.count();
            match step {
                Step::Edit(edit, first, last) => {
                    let (first, last) = (row(first).min(row(last)), row(first).max(row(last)));
                    apply(doc, edit, first, last);
                }
                Step::Type(k, typed) => {
                    let (k, body) = (row(k), format!("{}{typed}", doc.at(row(k)).body));
                    doc.set_body(k, &body);
                }
            }
        }
        context += &format!(", {step:?}: {:?}", doc.to_string());
        prop_assert_eq!(doc.to_string(), long_way.to_string(), "typing, {}", context);
        check_closing_lines(&doc, &context)?;
    }
    Ok(())
}

/// Notes like those that only runs of a million cases and more came upon.
#[test]
fn notes_of_long_runs() {
    let closed_by_ancestor =
        "- Żółw 0\n   - Żółw 1\n    ```\n    kod 1\n  ~~~~ py\n ```\n - Żółw 2\n";
    check(closed_by_ancestor, false, Edit::Outdent, 1, 0).unwrap();
    let anothers_code = "- Żółw 0\n    - Żółw 1\n\n ```\n raz 1\n ```\n        - Żółw 2\n\n     ```\n  \
        kod 2\n - Żółw 3\n  ```\n  - Żółw 4\n";
    check_change_from_elsewhere(anothers_code, 0, (1, 3), 1).unwrap();
    let comes_to_another = "\t- Żółw 0\n\t\t- Żółw 1\n\t\t\t- Żółw 2\n\t\t\t- Żółw 3\n\n\t  drugi akapit \
        źż 3\n\t\t\t- Żółw 4\n\n\t\t  ```\n\t  kod 4\n";
    check(comes_to_another, false, Edit::Indent, 3, 0).unwrap();
    // (Here an edit once stopped the program: the text after a child of the deleted item, which the
    // child's own child goes further out than.)
    let last_goes_further_out =
        "- Kot\n      - %% ąę %% ```\n\t- %% ąę\n\t- ``` %%\n      - ```\n\t%% ąę\n  ```\n";
    let steps = [Step::Type(1, "\n```"), Step::Edit(Edit::Delete, 0, 0)];
    check_steps_with_comments(last_goes_further_out, &steps).unwrap();
    // The edit makes a comment of what was in code, and "10." the text of a paragraph.
    let marker_is_text =
        "- Kot\n  ```\n%% ąę\n- `%%` ąę\n10. %% ąę %% ```\n\t- Żółw\n- %% ```\n- Żółw\n";
    let steps = [Step::Edit(Edit::Delete, 0, 0)];
    check_steps_with_comments(marker_is_text, &steps).unwrap();
    let marker_is_text = "- Kot\n  ```\n- `%%` ąę\n- %% ąę %% ```\n- %% ąę %% ```\n`%%` ąę\n10. ```\n\
        %% ąę %% ```\n";
    let steps = [Step::Edit(Edit::NewChild, 0, 0)];
    check_steps_with_comments(marker_is_text, &steps).unwrap();
    // A comment at the margin ends no list: the fence behind it is the first item's.
    let ends_no_list =
        "- Kot\n  - ```\n- Żółw\n  ```\n%% ```\n      - Żółw\n%% ```\nŻółw\n- Żółw\n";
    let steps = [Step::Edit(Edit::MoveDown, 2, 2)];
    check_steps_with_comments(ends_no_list, &steps).unwrap();
    // The text before an item that a comment leaves empty goes on in it.
    let goes_on_in_item = "- Kot\n%% ```\nąę %%\n  ```\n  - %% ```\nŻółw\n\t- %% ąę\n- %% ąę %%\n";
    let steps = [
        Step::Edit(Edit::NewSibling, 3, 3),
        Step::Edit(Edit::MoveRangeUp, 11, 2),
        Step::Type(2, "\n%% ąę %%"),
    ];
    check_steps_with_comments(goes_on_in_item, &steps).unwrap();
    // The first text behind such a comment ends the items it does not stand in, and no others.
    let ends_one_list = "- Kot\n  ```\n%% ```\n      - Żółw\n  Żółw\n\t\t```\n  - Żółw\n";
    check_steps_with_comments(ends_one_list, &[Step::Type(3, "ą")]).unwrap();
    let ends_one_list =
        "- Kot\n%% ąę\n- %% ąę\n  ```\n%% ąę %%\n  - %% ```\n  Żółw\n\t```\n  - Żółw\n";
    let steps = [Step::Edit(Edit::NewSibling, 0, 0)];
    check_steps_with_comments(ends_one_list, &steps).unwrap();
    // The code that the first item leaves open makes code of the `%%` behind it.
    let is_no_comment = "- Kot\n- %% ąę %%\n- %% ąę\n  ``` %%\n  - Żółw\n- Żółw\n";
    check_steps_with_comments(is_no_comment, &[Step::Type(0, "\n```")]).unwrap();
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

    #[test]
    fn a_note_changed_from_elsewhere_keeps_its_lines(
        text in prop_oneof![note(), clean_note()],
        typed in 0usize..12,
        gone in (0usize..60, 0usize..4),
        then in 0usize..12,
    ) {
        check_change_from_elsewhere(&text, typed, gone, then)?;
    }

    #[test]
    fn comments_and_code_left_open_are_judged_in_the_note(
        text in commented_list(),
        steps in proptest::collection::vec(step(), 1..4),
    ) {
        check_steps_with_comments(&text, &steps)?;
    }
}
