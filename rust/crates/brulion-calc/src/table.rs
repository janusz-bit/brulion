//! GFM tables (`calc/table.h`, `table.cpp`): parsing (following the markdown-it table rule, so
//! parser and renderer agree on what is a table), pretty serialisation and locating tables in a
//! page. Offsets are byte offsets.

use brulion_text::{detect_eol, split_lines};
use brulion_util::unicode::is_mark;
use unicode_segmentation::UnicodeSegmentation;

use crate::blocks::{
    FenceOpen, column_width, is_fence_close, leading_whitespace, list_item_prefix_length,
    parse_fence_open,
};
use crate::util::{to_nfc, utf16_len};

/// Column alignment from the delimiter row: `---`, `:--`, `:-:`, `--:`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum TableAlign {
    #[default]
    None,
    Left,
    Center,
    Right,
}

/// A parsed GFM table. Cells are trimmed and unescaped (`\|` → `|`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TableModel {
    pub header: Vec<String>,
    pub aligns: Vec<TableAlign>,
    pub rows: Vec<Vec<String>>,
}

/// Where a table is in a document: `content[from..to]` is the table text (parseable with
/// [`parse_table`]); [`replace_table`] writes an edited model back in its place.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TableSpan {
    /// The 0-based line of the header row.
    pub start_line: usize,
    /// The line of the last row (the delimiter row for a table without body).
    pub end_line: usize,
    /// The byte offset of the header row's first character (after indentation and a list marker,
    /// for Logseq-style `- | a | b |`).
    pub from: usize,
    /// The byte offset just past the last row (before its line break).
    pub to: usize,
    /// The leading white space of the rows after the header ("  " in a list item).
    pub indent: String,
}

/// markdown-it's escapedSplit: split on '|' not preceded by '\', dropping that backslash.
fn escaped_split(s: &str) -> Vec<String> {
    let mut result = Vec::new();
    let mut current = String::new();
    let mut last_pos = 0;
    let mut escaped = false;
    for (pos, ch) in s.char_indices() {
        if ch == '|' {
            if !escaped {
                current.push_str(&s[last_pos..pos]);
                result.push(std::mem::take(&mut current));
                last_pos = pos + 1;
            } else {
                current.push_str(&s[last_pos..pos - 1]);
                last_pos = pos;
            }
        }
        escaped = ch == '\\';
    }
    current.push_str(&s[last_pos..]);
    result.push(current);
    result
}

fn table_head(header: &str, delimiter: &str) -> Option<Vec<TableAlign>> {
    if !header.contains('|') {
        return None;
    }
    let aligns = parse_delimiter_row(delimiter)?;
    (split_table_row(header).len() == aligns.len()).then_some(aligns)
}

/// The body cells (columns × rows) every table may have, however few characters its lines have.
const TABLE_CELL_BUDGET: i64 = 65536;

/// What a table line counts towards its cells: its characters (UTF-16 units) without the blanks
/// around them, and its line break.
fn table_line_chars(line: &str) -> i64 {
    utf16_len(line.trim()) as i64 + 1
}

/// Whether a table of `columns` columns may have `rows` body rows when its lines count `chars`.
fn table_holds(columns: usize, rows: usize, chars: i64) -> bool {
    (columns as i64).saturating_mul(rows as i64) <= TABLE_CELL_BUDGET.max(chars)
}

// --- display width -------------------------------------------------------------------------

fn in_ranges(cp: u32, ranges: &[(u32, u32)]) -> bool {
    ranges.iter().any(|&(a, b)| (a..=b).contains(&cp))
}

fn is_wide(cp: u32) -> bool {
    in_ranges(
        cp,
        &[
            (0x1100, 0x115f),
            (0x2e80, 0x303e),
            (0x3041, 0x33ff),
            (0x3400, 0x4dbf),
            (0x4e00, 0x9fff),
            (0xa000, 0xa4cf),
            (0xac00, 0xd7a3),
            (0xf900, 0xfaff),
            (0xfe30, 0xfe4f),
            (0xff00, 0xff60),
            (0xffe0, 0xffe6),
            (0x1f300, 0x1f64f),
            (0x1f900, 0x1f9ff),
            (0x20000, 0x3fffd),
        ],
    )
}

/// Code points with Emoji_Presentation (wide emoji without a variation selector).
fn is_emoji_presentation(cp: u32) -> bool {
    in_ranges(
        cp,
        &[
            (0x231a, 0x231b),
            (0x23e9, 0x23ec),
            (0x23f0, 0x23f0),
            (0x23f3, 0x23f3),
            (0x25fd, 0x25fe),
            (0x2614, 0x2615),
            (0x2648, 0x2653),
            (0x267f, 0x267f),
            (0x2693, 0x2693),
            (0x26a1, 0x26a1),
            (0x26aa, 0x26ab),
            (0x26bd, 0x26be),
            (0x26c4, 0x26c5),
            (0x26ce, 0x26ce),
            (0x26d4, 0x26d4),
            (0x26ea, 0x26ea),
            (0x26f2, 0x26f3),
            (0x26f5, 0x26f5),
            (0x26fa, 0x26fa),
            (0x26fd, 0x26fd),
            (0x2705, 0x2705),
            (0x270a, 0x270b),
            (0x2728, 0x2728),
            (0x274c, 0x274c),
            (0x274e, 0x274e),
            (0x2753, 0x2755),
            (0x2757, 0x2757),
            (0x2795, 0x2797),
            (0x27b0, 0x27b0),
            (0x27bf, 0x27bf),
            (0x2b1b, 0x2b1c),
            (0x2b50, 0x2b50),
            (0x2b55, 0x2b55),
            (0x1f004, 0x1f004),
            (0x1f0cf, 0x1f0cf),
            (0x1f18e, 0x1f18e),
            (0x1f191, 0x1f19a),
            (0x1f1e6, 0x1f1ff),
            (0x1f201, 0x1f201),
            (0x1f21a, 0x1f21a),
            (0x1f22f, 0x1f22f),
            (0x1f232, 0x1f236),
            (0x1f238, 0x1f23a),
            (0x1f250, 0x1f251),
            (0x1f300, 0x1f64f),
            (0x1f680, 0x1f6ff),
            (0x1f7e0, 0x1f7f0),
            (0x1f90c, 0x1f9ff),
            (0x1fa70, 0x1faff),
        ],
    )
}

fn is_zero_width(c: char) -> bool {
    is_mark(c) || ('\u{200b}'..='\u{200f}').contains(&c) || c == '\u{2060}' || c == '\u{feff}'
}

fn grapheme_width(g: &str) -> usize {
    let mut all_zero = true;
    let mut emoji = false;
    let first = g.chars().next().map_or(0, |c| c as u32);
    for c in g.chars() {
        if !is_zero_width(c) {
            all_zero = false;
        }
        if c == '\u{fe0f}' || is_emoji_presentation(c as u32) {
            emoji = true;
        }
    }
    if all_zero {
        return 0;
    }
    if emoji {
        return 2;
    }
    if first < 0x20 || (0x7f..0xa0).contains(&first) {
        return 0;
    }
    if is_wide(first) { 2 } else { 1 }
}

/// The approximate monospace display width: CJK and emoji count 2, combining marks 0.
pub fn display_width(text: &str) -> usize {
    if text.bytes().all(|b| (0x20..=0x7e).contains(&b)) {
        return text.len();
    }
    to_nfc(text).graphemes(true).map(grapheme_width).sum()
}

// --- serialisation -------------------------------------------------------------------------

fn escape_cell(text: &str) -> String {
    text.replace("\r\n", "<br>")
        .replace(['\r', '\n'], "<br>")
        .replace('|', "\\|")
        .trim()
        .to_string()
}

fn append_padded(out: &mut String, text: &str, text_width: usize, width: usize, align: TableAlign) {
    let diff = width.saturating_sub(text_width);
    match align {
        TableAlign::Right => {
            out.push_str(&" ".repeat(diff));
            out.push_str(text);
        }
        TableAlign::Center => {
            let left = diff / 2;
            out.push_str(&" ".repeat(left));
            out.push_str(text);
            out.push_str(&" ".repeat(diff - left));
        }
        _ => {
            out.push_str(text);
            out.push_str(&" ".repeat(diff));
        }
    }
}

fn delimiter_cell(width: usize, align: TableAlign) -> String {
    match align {
        TableAlign::Left => format!(":{}", "-".repeat(width - 1)),
        TableAlign::Right => format!("{}:", "-".repeat(width - 1)),
        TableAlign::Center => format!(":{}:", "-".repeat(width - 2)),
        TableAlign::None => "-".repeat(width),
    }
}

// --- locating -------------------------------------------------------------------------------

fn indent_width(line: &str) -> usize {
    column_width(leading_whitespace(line))
}

/// `^([-*_])(\s*\1){2,}\s*$`
fn is_thematic_break(t: &str) -> bool {
    let Some(marker) = t.chars().next().filter(|c| matches!(c, '-' | '*' | '_')) else {
        return false;
    };
    t.chars().all(|c| c == marker || c.is_whitespace()) && t.matches(marker).count() >= 3
}

/// Lines that start another block and therefore end a table (markdown-it terminators).
fn is_terminator(line: &str) -> bool {
    let t = line.trim_start();
    if t.starts_with("```") || t.starts_with("~~~") || t.starts_with('>') {
        return true;
    }
    let hashes = t.bytes().take_while(|&b| b == b'#').count();
    if (1..=6).contains(&hashes)
        && (hashes == t.len() || t[hashes..].starts_with(char::is_whitespace))
    {
        return true;
    }
    // A list item: ^([-*+]|\d{1,9}[.)])(\s|$)
    let b = t.as_bytes();
    let marker = match b.first() {
        Some(b'-' | b'*' | b'+') => 1,
        _ => {
            let digits = b.iter().take_while(|c| c.is_ascii_digit()).count();
            if (1..=9).contains(&digits)
                && digits < b.len()
                && (b[digits] == b'.' || b[digits] == b')')
            {
                digits + 1
            } else {
                0
            }
        }
    };
    if marker > 0 && (marker == t.len() || t[marker..].starts_with(char::is_whitespace)) {
        return true;
    }
    if is_thematic_break(t) {
        return true;
    }
    t.len() >= 2
        && t.starts_with('<')
        && matches!(b[1], b'a'..=b'z' | b'A'..=b'Z' | b'/' | b'!' | b'?')
}

struct TableStart {
    /// The bytes before the header row's text.
    offset: usize,
    /// The indentation column of the table.
    base: usize,
    /// The header's columns.
    columns: usize,
}

/// The header of a table starting at `text` (a plain or list-item line).
fn table_start(text: &str, next: &str) -> Option<TableStart> {
    if let Some(item) = list_item_prefix_length(text).filter(|&i| i > 0) {
        // A Logseq / Markdown list item whose content starts with the table: `- | a | b |`.
        let base = column_width(&text[..item]);
        let delimiter_indent = indent_width(next);
        let aligns = table_head(&text[item..], next)?;
        if delimiter_indent < base || delimiter_indent - base >= 4 {
            return None;
        }
        return Some(TableStart {
            offset: item,
            base,
            columns: aligns.len(),
        });
    }
    if is_terminator(text) {
        return None;
    }
    let aligns = table_head(text, next)?;
    let base = indent_width(text);
    if indent_width(next).abs_diff(base) >= 4 {
        return None;
    }
    Some(TableStart {
        offset: leading_whitespace(text).len(),
        base,
        columns: aligns.len(),
    })
}

/// The cells of a table row: trimmed, outer pipes optional, `\|` unescaped.
pub fn split_table_row(line: &str) -> Vec<String> {
    let mut cells = escaped_split(line.trim());
    if cells.first().is_some_and(String::is_empty) {
        cells.remove(0);
    }
    if cells.last().is_some_and(String::is_empty) {
        cells.pop();
    }
    cells.iter().map(|c| c.trim().to_string()).collect()
}

/// The alignments of a delimiter row, or None when the line is not one.
pub fn parse_delimiter_row(line: &str) -> Option<Vec<TableAlign>> {
    let t = line.trim();
    let is_delimiter_char = |c: char| matches!(c, '|' | '-' | ':');
    let mut chars = t.chars();
    let (first, second) = (chars.next()?, chars.next()?);
    // `^[-:|][-:|\s]+$`, but not "- …" (a list item).
    if !is_delimiter_char(first)
        || (first == '-' && second.is_whitespace())
        || !t.chars().all(|c| is_delimiter_char(c) || c.is_whitespace())
    {
        return None;
    }
    let columns: Vec<&str> = t.split('|').collect();
    let mut aligns = Vec::new();
    for (i, column) in columns.iter().enumerate() {
        let c = column.trim();
        if c.is_empty() {
            if i == 0 || i == columns.len() - 1 {
                continue;
            }
            return None;
        }
        let left = c.starts_with(':');
        let right = c.ends_with(':');
        let start = usize::from(left);
        let end = c.len().saturating_sub(usize::from(right)).max(start);
        let dashes = &c[start..end];
        if dashes.is_empty() || !dashes.bytes().all(|b| b == b'-') {
            return None;
        }
        aligns.push(match (left, right) {
            (true, true) => TableAlign::Center,
            (false, true) => TableAlign::Right,
            (true, false) => TableAlign::Left,
            (false, false) => TableAlign::None,
        });
    }
    (!aligns.is_empty()).then_some(aligns)
}

/// A GFM table: a header row with '|', a delimiter row with as many cells, body rows until a
/// blank line (leading blank lines skipped). Short rows are padded with empty cells, long ones
/// cut to the header's width. The table ends before a row that would give it more body cells
/// than its lines have characters (or 65 536 when that is more). None when the text does not
/// start with a table.
pub fn parse_table(markdown: &str) -> Option<TableModel> {
    let lines = split_lines(markdown);
    let h = lines.iter().position(|l| !l.text.trim().is_empty())?;
    if h + 1 >= lines.len() {
        return None;
    }
    let aligns = table_head(lines[h].text, lines[h + 1].text)?;
    let mut model = TableModel {
        header: split_table_row(lines[h].text),
        aligns: aligns.clone(),
        rows: Vec::new(),
    };
    let mut chars = table_line_chars(lines[h].text) + table_line_chars(lines[h + 1].text);
    for line in &lines[h + 2..] {
        chars += table_line_chars(line.text);
        if line.text.trim().is_empty() || !table_holds(aligns.len(), model.rows.len() + 1, chars) {
            break;
        }
        let mut cells = split_table_row(line.text);
        cells.resize(aligns.len(), String::new()); // as wide as the header
        model.rows.push(cells);
    }
    Some(model)
}

/// The columns of a table: as many as its header or its longest row has, whichever is more.
pub(crate) fn table_column_count(model: &TableModel) -> usize {
    model
        .rows
        .iter()
        .map(Vec::len)
        .fold(model.header.len(), usize::max)
}

/// Pretty GFM: outer pipes, columns padded to equal display width (at least 3), alignment colons,
/// pipes escaped, line breaks in cells as `<br>`; rows longer than the header add columns. Lines
/// joined by '\n'; "" for a table without columns.
pub fn serialize_table(model: &TableModel) -> String {
    let cols = table_column_count(model);
    if cols == 0 {
        return String::new();
    }
    let mut rows: Vec<Vec<String>> = Vec::with_capacity(model.rows.len() + 1);
    let mut text_widths: Vec<Vec<usize>> = Vec::with_capacity(model.rows.len() + 1);
    let mut widths = vec![3usize; cols];
    let mut add_row = |cells: &[String]| {
        let mut escaped = vec![String::new(); cols];
        let mut w = vec![0usize; cols];
        for (c, cell) in cells.iter().enumerate() {
            escaped[c] = escape_cell(cell);
            w[c] = display_width(&escaped[c]);
            widths[c] = widths[c].max(w[c]);
        }
        rows.push(escaped);
        text_widths.push(w);
    };
    add_row(&model.header);
    for r in &model.rows {
        add_row(r);
    }
    let align = |c: usize| model.aligns.get(c).copied().unwrap_or_default();
    let delimiter: Vec<String> = (0..cols)
        .map(|c| delimiter_cell(widths[c], align(c)))
        .collect();
    let mut out = String::new();
    let append_row = |out: &mut String, cells: &[String], cell_widths: &[usize]| {
        out.push_str("| ");
        for c in 0..cols {
            if c > 0 {
                out.push_str(" | ");
            }
            append_padded(out, &cells[c], cell_widths[c], widths[c], align(c));
        }
        out.push_str(" |");
    };
    append_row(&mut out, &rows[0], &text_widths[0]);
    out.push('\n');
    append_row(&mut out, &delimiter, &widths); // its cells are as wide as their columns
    for r in 1..rows.len() {
        out.push('\n');
        append_row(&mut out, &rows[r], &text_widths[r]);
    }
    out
}

/// The tables outside fenced code and frontmatter (also indented in list items and starting on a
/// list item line), ending at the row [`parse_table`] ends them; offsets are byte offsets into
/// `content`.
pub fn find_tables(content: &str) -> Vec<TableSpan> {
    let lines = split_lines(content);
    let mut found = Vec::new();
    let mut i = 0;
    if lines.first().is_some_and(|l| l.text.trim() == "---") {
        for (k, line) in lines.iter().enumerate().skip(1) {
            let l = line.text;
            if (l.starts_with("---") || l.starts_with("...")) && l[3..].trim().is_empty() {
                i = k + 1;
                break;
            }
        }
    }
    let mut fence: Option<FenceOpen> = None;
    while i < lines.len() {
        let text = lines[i].text;
        if let Some(open) = &fence {
            if is_fence_close(text, open) {
                fence = None;
            }
            i += 1;
            continue;
        }
        if let Some(f) = parse_fence_open(text) {
            fence = Some(f);
            i += 1;
            continue;
        }
        if i + 1 >= lines.len() {
            i += 1;
            continue;
        }
        let next = lines[i + 1].text;
        let Some(start) = table_start(text, next) else {
            i += 1;
            continue;
        };
        let mut end = i + 1;
        let mut chars = table_line_chars(&text[start.offset..]) + table_line_chars(next);
        for (j, line) in lines.iter().enumerate().skip(i + 2) {
            let row = line.text;
            let w = indent_width(row);
            chars += table_line_chars(row);
            if row.trim().is_empty()
                || is_terminator(row)
                || w < start.base
                || w - start.base >= 4
                || !table_holds(start.columns, j - i - 1, chars)
            {
                break;
            }
            end = j;
        }
        found.push(TableSpan {
            start_line: i,
            end_line: end,
            from: lines[i].start + start.offset,
            to: lines[end].start + lines[end].text.len(),
            indent: leading_whitespace(next).to_string(),
        });
        i = end + 1;
    }
    found
}

/// The line ending after the table's header row (a table always has a next row), else the
/// document's.
fn table_eol(content: &str, from: usize) -> &'static str {
    let b = content.as_bytes();
    for i in from..b.len() {
        match b[i] {
            b'\n' => return "\n",
            b'\r' => {
                return if b.get(i + 1) == Some(&b'\n') {
                    "\r\n"
                } else {
                    "\r"
                };
            }
            _ => {}
        }
    }
    detect_eol(content).as_str()
}

/// `content` with the table at `span` replaced by [`serialize_table`]: rows after the first are
/// indented with `span.indent` and joined with the line ending the table already uses. Other text
/// is untouched.
pub fn replace_table(content: &str, span: &TableSpan, model: &TableModel) -> String {
    let floor = |mut i: usize| {
        i = i.min(content.len());
        while !content.is_char_boundary(i) {
            i -= 1;
        }
        i
    };
    let from = floor(span.from);
    let to = floor(span.to.max(from));
    let table = serialize_table(model).replace(
        '\n',
        &format!("{}{}", table_eol(content, from), span.indent),
    );
    format!("{}{table}{}", &content[..from], &content[to..])
}

/// 0 → "A", 25 → "Z", 26 → "AA".
pub fn column_name(index: i64) -> String {
    let mut s = Vec::new();
    let mut n = index + 1;
    while n > 0 {
        s.push(b'A' + ((n - 1) % 26) as u8);
        n = (n - 1) / 26;
    }
    s.reverse();
    String::from_utf8(s).unwrap_or_default()
}

/// "A" → 0, "AA" → 26 (case-insensitive ASCII letters); None for an empty string, any other
/// character, or an index that does not fit an i32.
pub fn column_index(letters: &str) -> Option<i32> {
    if letters.is_empty() {
        return None;
    }
    let mut n: i64 = 0;
    for c in letters.chars() {
        let u = c.to_ascii_uppercase();
        if !u.is_ascii_uppercase() {
            return None;
        }
        n = n * 26 + i64::from(u as u8 - b'A' + 1);
        if n - 1 > i64::from(i32::MAX) {
            return None;
        }
    }
    Some((n - 1) as i32)
}

/// The spreadsheet name of a body cell: (row 0, column 1) → "B1".
pub fn cell_name(row: i64, column: i64) -> String {
    format!("{}{}", column_name(column), row + 1)
}
