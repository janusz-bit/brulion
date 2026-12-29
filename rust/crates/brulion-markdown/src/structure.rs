//! Block structure parser (`structure_p.h`, docs/SYNTAX.md §4), internal to the crate: a fast,
//! line-based parser that splits a note into blocks — list items (outline tree by indentation),
//! paragraphs, headings (ATX and setext), fenced code, tables, blockquotes, callouts (containers
//! with child blocks), thematic breaks, HTML blocks and the frontmatter / leading page-property
//! block. It only finds structure and line ranges; inline content is interpreted by
//! [`crate::parse`]. Every line is visited a constant number of times (quotes re-parse their lines
//! once per nesting level, at most 16), so parsing is linear.
//!
//! Blockquotes that contain list items, fenced code, HTML or callouts are containers too (their
//! content becomes child blocks, so tasks in quotes are tasks); other quotes stay leaf blocks.
//!
//! Deliberate differences from CommonMark, chosen for notes written by Obsidian / Logseq:
//! indented code blocks are not recognised (indented lines are list items or text); a list item
//! is a child of the previous item when its marker is indented past that item's marker (tab = 4
//! columns); a GFM table ends at the first line without `|`, or before a row that would give it
//! more body cells than both 65 536 and its characters (calc's size rule, SYNTAX §4 "Tables").
//!
//! The C++'s nine `QRegularExpression`s are hand-written scanners here (with PCRE2's caseless
//! matching of the HTML tag names: 'ſ' matches "s", the Kelvin sign "k"). Positions are byte
//! offsets. A masked character — of a `%%comment%%`, a byte order mark — is as many spaces in
//! [`Structure::masked`] as it has bytes (the C++ writes one per UTF-16 unit), but the scanners
//! count it as many columns and blanks of indentation as it has UTF-16 units, so the structure is
//! the C++'s. Known difference: where the C++ stops a column count or the blank after `>` in the
//! middle of a masked astral character (a surrogate pair inside a comment), the Rust takes the
//! character whole.

use std::borrow::Cow;

use brulion_text::{Eol, Line, split_lines};
use brulion_util::strings::utf16_len;
use brulion_util::unicode::to_lower;

use crate::frontmatter::{BYTE_ORDER_MARK, FrontmatterBlock, find_frontmatter};
use crate::lines::{
    FenceOpen, Indent, Range, TAB_WIDTH, byte_at, chars_for_columns, doc_comment_ranges,
    fence_open, indent_of, is_ascii_digit, is_blank, is_fence_close, is_space_or_tab, mask_ranges,
};
use crate::properties::match_property_line;
use crate::tokens::standalone_block_id;
use crate::types::BlockKind;

/// Maximum callout / quote nesting parsed as containers (deeper quotes are plain quote blocks).
const MAX_NEST: usize = 16;

/// One line as seen by a container (container prefixes such as "> " removed). Internal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LineView {
    /// 0-based document line.
    pub line: usize,
    /// Document byte offset of the view's first character.
    pub offset: usize,
    pub length: usize,
}

/// How a block uses a line: Text (inline Markdown), Code (code / raw HTML, never scanned), Fence
/// (code fence delimiter), Blank (blank line between own lines), Meta (syntax only: setext
/// underline, delimiter row, standalone `^id`). Internal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LineRole {
    #[default]
    Text,
    Code,
    Fence,
    Blank,
    Meta,
}

/// An own line of a block. Internal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct OwnLine {
    pub view: LineView,
    /// Byte index in the view where the block's content starts.
    pub start: usize,
    pub role: LineRole,
}

/// Structural block node (an arena entry of [`Structure::nodes`]). Internal.
#[derive(Debug, Clone, Default)]
pub struct Node {
    pub kind: BlockKind,
    pub line: usize,
    pub end_line: usize,
    pub own_end_line: usize,
    pub depth: usize,
    pub own: Vec<OwnLine>,
    /// Indices into [`Structure::nodes`].
    pub children: Vec<usize>,
    /// List items: visual column of the marker (0 for other blocks; the C++ keeps -1).
    pub marker_col: usize,
    /// List items: visual column of the content (0 for other blocks; the C++ keeps -1).
    pub content_col: usize,
    pub heading_level: usize,
    pub lang: String,
    pub callout_type: String,
    pub callout_fold: String,
    /// Id from a standalone `^id` line after the block.
    pub trailing_id: String,
    pub trailing_id_line: Option<usize>,
    /// A blockquote whose content is parsed into child blocks.
    pub container: bool,
}

/// Fenced code with no closing fence where the text ends. Internal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnclosedFence {
    /// The character and the length of its opening fence.
    pub ch: u8,
    pub length: usize,
    /// The line of that fence.
    pub line: usize,
}

/// Parsed document structure. Internal.
#[derive(Debug, Clone)]
pub struct Structure<'a> {
    pub content: &'a str,
    /// `content` with `%%comments%%` blanked (a byte order mark blanked too); same byte length.
    pub masked: Cow<'a, str>,
    pub lines: Vec<Line<'a>>,
    /// Document-level comment ranges, in order.
    pub comments: Vec<Range>,
    pub frontmatter: Option<FrontmatterBlock>,
    /// Arena.
    pub nodes: Vec<Node>,
    /// Root nodes in document order.
    pub roots: Vec<usize>,
    /// A `$$` line of the body (not inside a quote) found no closing `$$` line before the end of
    /// the text (SYNTAX §11): with more lines after the text its formula could go on into them.
    pub display_math_open_at_end: bool,
    /// The code of the body (not inside a quote) that is still open at the end of the text: with
    /// more lines after the text it could go on into them.
    pub fence_open_at_end: Option<UnclosedFence>,
    /// The marker columns of the list items of the body that more lines after the text could go on
    /// with, outermost first.
    pub items_open_at_end: Vec<usize>,
    /// The content starts with a byte order mark.
    pub bom: bool,
}

impl<'a> Structure<'a> {
    pub fn text(&self, v: &LineView) -> &'a str {
        &self.content[v.offset..v.offset + v.length]
    }

    pub fn masked_text(&self, v: &LineView) -> &str {
        &self.masked[v.offset..v.offset + v.length]
    }

    /// For each document line: its masked text (`%%comments%%` and a byte order mark blanked)
    /// where a block reads the line as inline text — an own [`LineRole::Text`] line — else
    /// `None` (fenced code and its fences, raw HTML, setext underlines, delimiter rows, lines of
    /// no block). Edits that rewrite lines by their text (block properties, logbooks) look only
    /// at these, as the parser does.
    pub fn text_lines(&self) -> Vec<Option<&str>> {
        let mut text = vec![false; self.lines.len()];
        let mut other = vec![false; self.lines.len()];
        for node in &self.nodes {
            for own in &node.own {
                if let Some(t) = text.get_mut(own.view.line) {
                    if own.role == LineRole::Text {
                        *t = true;
                    } else {
                        other[own.view.line] = true; // a block reads it as something else
                    }
                }
            }
        }
        self.lines
            .iter()
            .enumerate()
            .map(|(i, l)| {
                (text[i] && !other[i]).then(|| &self.masked[l.start..l.start + l.text.len()])
            })
            .collect()
    }

    pub fn line_view(&self, line: usize) -> LineView {
        LineView {
            line,
            ..line_view_of(&self.lines[line])
        }
    }
}

fn line_view_of(l: &Line<'_>) -> LineView {
    LineView {
        line: 0,
        offset: l.start,
        length: l.text.len(),
    }
}

/// What may start a document (used when a fragment of a document is parsed on its own).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StructureOptions {
    /// YAML frontmatter at the very start.
    pub frontmatter: bool,
    /// Leading `key:: value` lines are page properties.
    pub page_properties: bool,
}

impl Default for StructureOptions {
    fn default() -> Self {
        StructureOptions {
            frontmatter: true,
            page_properties: true,
        }
    }
}

// --- line scanners -------------------------------------------------------------------------------

/// A line's masked text with, where masking changed the note (a `%%comment%%`, a byte order
/// mark), the original text of the same range. A masked character is as many spaces as it has
/// bytes, but counts as many columns and blanks as it has UTF-16 units, as in the C++ (where it is
/// one space per unit).
#[derive(Debug, Clone, Copy)]
struct Txt<'s> {
    m: &'s str,
    o: Option<&'s str>,
}

impl<'s> Txt<'s> {
    fn plain(m: &'s str) -> Self {
        Txt { m, o: None }
    }

    /// The text from byte `i` on (a character boundary of both).
    fn from(self, i: usize) -> Self {
        Txt {
            m: &self.m[i..],
            o: self.o.and_then(|o| o.get(i..)),
        }
    }

    /// The blank at `i` (a space or tab of `m`): the index after it and its width in UTF-16
    /// units — a masked character is one blank of its whole length.
    #[inline]
    fn step(self, i: usize) -> (usize, usize) {
        if let Some(o) = self.o
            && o.as_bytes().get(i) != self.m.as_bytes().get(i)
            && let Some(c) = o.get(i..).and_then(|r| r.chars().next())
        {
            return (i + c.len_utf8(), c.len_utf16());
        }
        (i + 1, 1)
    }
}

/// [`indent_of`] with masked characters counted in UTF-16 units.
fn indent_txt(t: Txt<'_>) -> Indent {
    if t.o.is_none() {
        return indent_of(t.m);
    }
    let b = t.m.as_bytes();
    let mut out = Indent::default();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'\t' => {
                out.col += TAB_WIDTH - (out.col % TAB_WIDTH);
                i += 1;
            }
            b' ' => {
                let (next, w) = t.step(i);
                out.col += w;
                i = next;
            }
            _ => break,
        }
    }
    out.chars = i;
    out
}

/// The column each line of `content` begins at as the parser reads it, `comments` blanked (one
/// counts as indentation); a blank line has none.
pub(crate) fn text_columns(content: &str, comments: &[Range]) -> Vec<usize> {
    let masked = mask_ranges(content, comments);
    let column = |l: &Line<'_>| {
        let m = &masked[l.start..l.start + l.text.len()];
        let o = (!comments.is_empty()).then_some(l.text);
        (!is_blank(m)).then(|| indent_txt(Txt { m, o }).col)
    };
    split_lines(content).iter().filter_map(column).collect()
}

/// [`chars_for_columns`] with masked characters counted in UTF-16 units (one taken whole).
fn chars_for_columns_txt(t: Txt<'_>, cols: usize) -> usize {
    if t.o.is_none() {
        return chars_for_columns(t.m, cols);
    }
    let b = t.m.as_bytes();
    let mut col = 0;
    let mut i = 0;
    while i < b.len() && col < cols {
        match b[i] {
            b'\t' => {
                col += TAB_WIDTH - (col % TAB_WIDTH);
                i += 1;
            }
            b' ' => {
                let (next, w) = t.step(i);
                col += w;
                i = next;
            }
            _ => break,
        }
    }
    i
}

/// Up to three leading blanks (UTF-16 units; a masked character that would go past them stays,
/// and is a blank that ends the match).
fn skip_up_to_3_blanks(t: Txt<'_>) -> usize {
    let mut i = 0;
    let mut n = 0;
    while n < 3 && is_space_or_tab(byte_at(t.m, i)) {
        let (next, w) = if byte_at(t.m, i) == b'\t' {
            (i + 1, 1)
        } else {
            t.step(i)
        };
        if n + w > 3 {
            break;
        }
        n += w;
        i = next;
    }
    i
}

/// A list item marker of a line (not a thematic break). Internal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ListMarker {
    pub indent: Indent,
    /// Byte index of the marker.
    pub marker_from: usize,
    /// Byte index after the marker.
    pub marker_end: usize,
    /// Byte index where content starts (after the following whitespace).
    pub content_start: usize,
    /// Visual column of the content.
    pub content_col: usize,
    pub ordered: bool,
    /// '-', '*', '+' or the ordered delimiter '.' / ')'.
    pub bullet: u8,
    /// Ordered lists: the number.
    pub number: u32,
}

/// The list item marker of a line (internal).
pub fn match_list_marker(t: &str) -> Option<ListMarker> {
    match_list_marker_txt(Txt::plain(t))
}

fn match_list_marker_txt(tx: Txt<'_>) -> Option<ListMarker> {
    let t = tx.m;
    let b = t.as_bytes();
    let indent = indent_txt(tx);
    let mut lm = ListMarker {
        indent,
        marker_from: indent.chars,
        ..ListMarker::default()
    };
    let mut i = indent.chars;
    let c = byte_at(t, i);
    if c == b'-' || c == b'*' || c == b'+' {
        lm.bullet = c;
        i += 1;
    } else {
        let d0 = i;
        while is_ascii_digit(byte_at(t, i)) && i - d0 <= 9 {
            i += 1;
        }
        let digits = i - d0;
        let delim = byte_at(t, i);
        if !(1..=9).contains(&digits) || (delim != b'.' && delim != b')') {
            return None;
        }
        lm.ordered = true;
        lm.bullet = delim;
        lm.number = t[d0..i].parse().unwrap_or(0);
        i += 1;
    }
    lm.marker_end = i;
    if i < b.len() && !is_space_or_tab(b[i]) {
        return None;
    }
    if is_thematic_break(t) {
        return None;
    }
    let mut col = indent.col + (lm.marker_end - lm.marker_from);
    let mut j = i;
    if j == b.len() {
        col += 1;
    } else {
        while j < b.len() && is_space_or_tab(b[j]) {
            if b[j] == b'\t' {
                col += TAB_WIDTH - (col % TAB_WIDTH);
                j += 1;
            } else {
                let (next, w) = tx.step(j);
                col += w;
                j = next;
            }
        }
    }
    lm.content_start = j;
    lm.content_col = col;
    Some(lm)
}

/// A thematic break `***`, `- - -`, `___` (internal).
pub fn is_thematic_break(t: &str) -> bool {
    let b = t.as_bytes();
    let mut i = indent_of(t).chars;
    let c = byte_at(t, i);
    if c != b'*' && c != b'-' && c != b'_' {
        return false;
    }
    let mut count = 0;
    while i < b.len() {
        if b[i] == c {
            count += 1;
        } else if !is_space_or_tab(b[i]) {
            return false;
        }
        i += 1;
    }
    count >= 3
}

/// ATX heading `^[ \t]{0,3}(#{1,6})(?:[ \t]+|$)`: level and length of the matched prefix
/// (internal).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AtxHeading {
    pub level: usize,
    pub prefix_length: usize,
}

/// Match an ATX heading prefix (internal).
pub fn match_atx_heading(t: &str) -> Option<AtxHeading> {
    match_atx_heading_txt(Txt::plain(t))
}

fn match_atx_heading_txt(tx: Txt<'_>) -> Option<AtxHeading> {
    let t = tx.m;
    let mut i = skip_up_to_3_blanks(tx);
    let h0 = i;
    while byte_at(t, i) == b'#' {
        i += 1;
    }
    let level = i - h0;
    if !(1..=6).contains(&level) {
        return None;
    }
    if i < t.len() && !is_space_or_tab(t.as_bytes()[i]) {
        return None;
    }
    while is_space_or_tab(byte_at(t, i)) {
        i += 1;
    }
    Some(AtxHeading {
        level,
        prefix_length: i,
    })
}

/// Setext underline level (1 for `===`, 2 for `---`), 0 when not an underline (internal).
pub fn setext_level(t: &str) -> usize {
    setext_level_txt(Txt::plain(t))
}

fn setext_level_txt(tx: Txt<'_>) -> usize {
    let t = tx.m;
    let mut i = skip_up_to_3_blanks(tx);
    let c = byte_at(t, i);
    if c != b'=' && c != b'-' {
        return 0;
    }
    while byte_at(t, i) == c {
        i += 1;
    }
    if !is_blank(&t[i..]) {
        return 0;
    }
    if c == b'=' { 1 } else { 2 }
}

/// Length of a blockquote marker `^[ \t]{0,3}>[ \t]?` (internal).
pub fn quote_marker_length(t: &str) -> Option<usize> {
    quote_marker_length_txt(Txt::plain(t))
}

fn quote_marker_length_txt(tx: Txt<'_>) -> Option<usize> {
    let t = tx.m;
    let mut i = skip_up_to_3_blanks(tx);
    if byte_at(t, i) != b'>' {
        return None;
    }
    i += 1;
    match byte_at(t, i) {
        b'\t' => i += 1,
        b' ' => i = tx.step(i).0,
        _ => {}
    }
    Some(i)
}

/// Callout header `[!type]+/- Title` (text after the quote prefix). Internal.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CalloutHeader {
    /// Lower-cased.
    pub kind: String,
    /// "+", "-" or empty.
    pub fold: String,
    pub title_start: usize,
}

/// `^\[!([^\]\s]+)\]([+-])?[ \t]*(.*)$` (internal).
pub fn match_callout_header(t: &str) -> Option<CalloutHeader> {
    if !t.starts_with("[!") {
        return None;
    }
    let mut i = 2;
    for c in t[2..].chars() {
        if c == ']' || c.is_whitespace() {
            break;
        }
        i += c.len_utf8();
    }
    if i == 2 || byte_at(t, i) != b']' {
        return None;
    }
    let mut out = CalloutHeader {
        kind: to_lower(&t[2..i]),
        ..CalloutHeader::default()
    };
    i += 1;
    let f = byte_at(t, i);
    if f == b'+' || f == b'-' {
        out.fold = (f as char).to_string();
        i += 1;
    }
    while is_space_or_tab(byte_at(t, i)) {
        i += 1;
    }
    out.title_start = i;
    Some(out)
}

/// Number of table cells in a row. A `|` directly after a `\` is escaped, whatever precedes that
/// backslash (markdown-it's rule, `split_table_row`'s and the renderer's: `\\|` is a backslash and
/// an escaped pipe, which is what the table writer produces for the cell `\|`).
fn cell_count(row: &str) -> usize {
    let mut t = row.trim();
    if let Some(rest) = t.strip_prefix('|') {
        t = rest;
    }
    if t.ends_with('|') && !t.ends_with("\\|") {
        t = &t[..t.len() - 1];
    }
    let b = t.as_bytes();
    let mut n = 1;
    for (i, &c) in b.iter().enumerate() {
        if c == b'|' && (i == 0 || b[i - 1] != b'\\') {
            n += 1;
        }
    }
    n
}

/// Whether a table of `columns` columns may have `rows` body rows when its lines have `chars`
/// characters (UTF-16 units, each line without the blanks around it, plus its line break): as
/// many cells as characters, or 65 536 when that is more — calc's `parseTable()` rule.
fn table_holds(columns: u64, rows: u64, chars: u64) -> bool {
    columns.saturating_mul(rows) <= chars.max(65536)
}

/// GFM delimiter row: `|? :?-+:? (| :?-+:?)* |?` with optional blanks.
fn is_delimiter_row(s: &str) -> bool {
    let n = s.len();
    let mut i = 0;
    while is_space_or_tab(byte_at(s, i)) {
        i += 1;
    }
    if byte_at(s, i) == b'|' {
        i += 1;
    }
    let mut cells = 0;
    loop {
        while is_space_or_tab(byte_at(s, i)) {
            i += 1;
        }
        if i == n {
            return cells > 0;
        }
        if byte_at(s, i) == b':' {
            i += 1;
        }
        let d0 = i;
        while byte_at(s, i) == b'-' {
            i += 1;
        }
        if i == d0 {
            return false;
        }
        if byte_at(s, i) == b':' {
            i += 1;
        }
        while is_space_or_tab(byte_at(s, i)) {
            i += 1;
        }
        cells += 1;
        if i == n {
            return true;
        }
        if byte_at(s, i) != b'|' {
            return false;
        }
        i += 1;
    }
}

/// PCRE's `\s` (no Unicode properties) on a line without line breaks.
#[inline]
fn is_pcre_space(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | 0x0B | 0x0C | b'\r')
}

/// PCRE2's caseless match (UTF mode) of the lower-case ASCII `name` at `i` of `t`: ASCII letters
/// either case, also 'ſ' (U+017F) for 's' and 'K' (U+212A) for 'k'. The end of the match.
fn caseless_at(t: &str, i: usize, name: &str) -> Option<usize> {
    let mut j = i;
    for want in name.bytes() {
        let c = byte_at(t, j);
        if c.to_ascii_lowercase() == want {
            j += 1;
        } else if want == b's' && t[j..].starts_with('\u{17f}') {
            j += 2;
        } else if want == b'k' && t[j..].starts_with('\u{212a}') {
            j += 3;
        } else {
            return None;
        }
    }
    Some(j)
}

const HTML6_NAMES: [&str; 62] = [
    "address",
    "article",
    "aside",
    "base",
    "basefont",
    "blockquote",
    "body",
    "caption",
    "center",
    "col",
    "colgroup",
    "dd",
    "details",
    "dialog",
    "dir",
    "div",
    "dl",
    "dt",
    "fieldset",
    "figcaption",
    "figure",
    "footer",
    "form",
    "frame",
    "frameset",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "head",
    "header",
    "hr",
    "html",
    "iframe",
    "legend",
    "li",
    "link",
    "main",
    "menu",
    "menuitem",
    "nav",
    "noframes",
    "ol",
    "optgroup",
    "option",
    "p",
    "param",
    "search",
    "section",
    "summary",
    "table",
    "tbody",
    "td",
    "tfoot",
    "th",
    "thead",
    "title",
    "tr",
    "track",
    "ul",
];

fn is_tag_name_char(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'-'
}

fn skip_pcre_spaces(t: &str, mut i: usize) -> usize {
    while is_pcre_space(byte_at(t, i)) {
        i += 1;
    }
    i
}

/// CommonMark's type 7 HTML line (an open or closing tag alone on the line).
fn is_html7(t: &str, at: usize) -> bool {
    let mut i = at;
    if byte_at(t, i) != b'<' {
        return false;
    }
    i += 1;
    let closing = byte_at(t, i) == b'/';
    if closing {
        i += 1;
    }
    if !byte_at(t, i).is_ascii_alphabetic() {
        return false;
    }
    while is_tag_name_char(byte_at(t, i)) {
        i += 1;
    }
    if closing {
        i = skip_pcre_spaces(t, i);
        if byte_at(t, i) != b'>' {
            return false;
        }
        i += 1;
    } else {
        loop {
            let ws = skip_pcre_spaces(t, i);
            let c = byte_at(t, ws);
            if ws > i && (c.is_ascii_alphabetic() || c == b'_' || c == b':') {
                // An attribute: name, then an optional value.
                let mut j = ws + 1;
                while {
                    let d = byte_at(t, j);
                    d.is_ascii_alphanumeric() || matches!(d, b'_' | b'.' | b':' | b'-')
                } {
                    j += 1;
                }
                let eq = skip_pcre_spaces(t, j);
                if byte_at(t, eq) == b'=' {
                    let v = skip_pcre_spaces(t, eq + 1);
                    let q = byte_at(t, v);
                    if q == b'"' || q == b'\'' {
                        match t[v + 1..].find(q as char) {
                            Some(k) => j = v + 1 + k + 1,
                            None => return false,
                        }
                    } else {
                        let mut k = v;
                        while k < t.len() {
                            let d = t.as_bytes()[k];
                            if is_pcre_space(d)
                                || matches!(d, b'"' | b'\'' | b'=' | b'<' | b'>' | b'`')
                            {
                                break;
                            }
                            k += 1;
                        }
                        if k == v {
                            return false;
                        }
                        j = k;
                    }
                }
                i = j;
                continue;
            }
            i = ws;
            if byte_at(t, i) == b'/' {
                i += 1;
            }
            if byte_at(t, i) != b'>' {
                return false;
            }
            i += 1;
            break;
        }
    }
    while is_space_or_tab(byte_at(t, i)) {
        i += 1;
    }
    i == t.len()
}

/// HTML block start type (CommonMark types 1, 2, 6, 7), or 0. Type 7 cannot interrupt a
/// paragraph.
fn html_start(tx: Txt<'_>, in_paragraph: bool) -> u8 {
    let t = tx.m;
    if !t.contains('<') {
        return 0;
    }
    let s = skip_up_to_3_blanks(tx);
    if byte_at(t, s) != b'<' {
        return 0;
    }
    // Type 1: <script|pre|style|textarea followed by \s, '>' or the end.
    for name in ["script", "pre", "style", "textarea"] {
        if let Some(e) = caseless_at(t, s + 1, name) {
            let c = byte_at(t, e);
            if e == t.len() || is_pcre_space(c) || c == b'>' {
                return 1;
            }
        }
    }
    if t[s..].starts_with("<!--") {
        return 2;
    }
    let n = s + 1 + usize::from(byte_at(t, s + 1) == b'/');
    for name in HTML6_NAMES {
        if let Some(e) = caseless_at(t, n, name) {
            let c = byte_at(t, e);
            if e == t.len() || is_pcre_space(c) || c == b'/' || c == b'>' {
                return 6;
            }
        }
    }
    if !in_paragraph && is_html7(t, s) {
        return 7;
    }
    0
}

/// `</(?:script|pre|style|textarea)>` anywhere in `t`, case-insensitive.
fn has_html1_end(t: &str) -> bool {
    let b = t.as_bytes();
    let mut from = 0;
    while let Some(k) = t[from..].find("</") {
        let p = from + k;
        for name in ["script", "pre", "style", "textarea"] {
            if let Some(e) = caseless_at(t, p + 2, name)
                && byte_at(t, e) == b'>'
            {
                return true;
            }
        }
        from = p + 1;
        if from >= b.len() {
            break;
        }
    }
    false
}

/// GFM table start: a header row with `|` followed by a matching delimiter row (internal).
pub fn is_table_start(t: &str, next: Option<&str>) -> bool {
    let Some(next) = next else {
        return false;
    };
    if !t.contains('|') || !next.contains('|') || !next.contains('-') {
        return false;
    }
    if !is_delimiter_row(next) {
        return false;
    }
    cell_count(t) == cell_count(next)
}

/// A Logseq / Dataview property line `key:: value` (no indentation). Internal.
pub fn is_property_line(t: &str) -> bool {
    match_property_line(t).is_some()
}

/// True when line `t` starts a block that ends a paragraph (or a lazy continuation); a list item
/// does unless it is empty or an ordered one that does not start at 1.
fn interrupts_paragraph(tx: Txt<'_>, next: Option<&str>) -> bool {
    let t = tx.m;
    if match_atx_heading_txt(tx).is_some()
        || is_thematic_break(t)
        || quote_marker_length_txt(tx).is_some()
        || fence_open(t).is_some()
    {
        return true;
    }
    if let Some(lm) = match_list_marker_txt(tx)
        && !is_blank(&t[lm.content_start..])
        && (!lm.ordered || lm.number == 1)
    {
        return true;
    }
    html_start(tx, true) != 0 || is_table_start(t, next)
}

fn sub_view(v: &LineView, n: usize) -> LineView {
    LineView {
        line: v.line,
        offset: v.offset + n,
        length: v.length - n,
    }
}

/// Blocks inside a quote that make it a container (tasks must be found, code must not be
/// scanned).
fn is_structural(n: &Node) -> bool {
    matches!(
        n.kind,
        BlockKind::ListItem | BlockKind::Code | BlockKind::Html | BlockKind::Callout
    ) || n.container
}

/// Blocks that take their id from a standalone `^id` line after them (Obsidian).
fn takes_trailing_id(kind: BlockKind) -> bool {
    matches!(
        kind,
        BlockKind::Code
            | BlockKind::Table
            | BlockKind::Quote
            | BlockKind::Callout
            | BlockKind::Html
            | BlockKind::Rule
    )
}

/// Official embed blockquotes folded atomically with internal blank lines and their matching
/// companion `<script>` tag.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AtomicEmbedBlockquote {
    X,
    Bluesky,
    Reddit,
}

fn match_atomic_embed_blockquote_open(line: &str) -> Option<AtomicEmbedBlockquote> {
    if crate::xembed::is_x_embed_blockquote_open(line) {
        Some(AtomicEmbedBlockquote::X)
    } else if crate::socialembed::is_bluesky_embed_blockquote_open(line) {
        Some(AtomicEmbedBlockquote::Bluesky)
    } else if crate::socialembed::is_reddit_embed_blockquote_open(line) {
        Some(AtomicEmbedBlockquote::Reddit)
    } else {
        None
    }
}

fn is_atomic_embed_companion_script(kind: AtomicEmbedBlockquote, line: &str) -> bool {
    match kind {
        AtomicEmbedBlockquote::X => crate::xembed::is_x_widgets_script_line(line),
        AtomicEmbedBlockquote::Bluesky => crate::socialembed::is_bluesky_embed_script_line(line),
        AtomicEmbedBlockquote::Reddit => crate::socialembed::is_reddit_embed_script_line(line),
    }
}

// --- the container parser ------------------------------------------------------------------------

#[derive(Clone, Copy)]
struct Src<'s> {
    content: &'s str,
    masked: &'s str,
    /// The masked text differs from the content (comments, a byte order mark).
    differs: bool,
}

impl<'s> Src<'s> {
    #[inline]
    fn masked(&self, v: &LineView) -> &'s str {
        &self.masked[v.offset..v.offset + v.length]
    }

    #[inline]
    fn text(&self, v: &LineView) -> &'s str {
        &self.content[v.offset..v.offset + v.length]
    }

    #[inline]
    fn txt(&self, v: &LineView) -> Txt<'s> {
        Txt {
            m: self.masked(v),
            o: self.differs.then(|| self.text(v)),
        }
    }
}

/// What the lines of the body leave open where the text ends (a quote's lines end with the quote).
#[derive(Default)]
struct OpenAtEnd {
    math: bool,
    fence: Option<UnclosedFence>,
    items: Vec<usize>,
}

/// Parses the lines of one container (the document body or a quote's body).
struct ContainerParser<'p, 's> {
    src: Src<'s>,
    nodes: &'p mut Vec<Node>,
    at_end: &'p mut OpenAtEnd,
    views: &'p [LineView],
    depth: usize,
    nest: usize,
    i: usize,
    roots: Vec<usize>,
    /// Open list items, outermost first.
    stack: Vec<usize>,
    pending_blanks: Vec<LineView>,
    /// The previous line was paragraph text of the innermost item.
    lazy_ok: bool,
    /// Where the last failed display-math search stopped (a blank line, or the end): no line
    /// before it closes a display formula, so a `$$` line before it opens none.
    no_math_close_before: usize,
}

impl<'p, 's> ContainerParser<'p, 's> {
    fn new(
        src: Src<'s>,
        nodes: &'p mut Vec<Node>,
        at_end: &'p mut OpenAtEnd,
        views: &'p [LineView],
        depth: usize,
        nest: usize,
    ) -> Self {
        ContainerParser {
            src,
            nodes,
            at_end,
            views,
            depth,
            nest,
            i: 0,
            roots: Vec::new(),
            stack: Vec::new(),
            pending_blanks: Vec::new(),
            lazy_ok: false,
            no_math_close_before: 0,
        }
    }

    fn run(mut self) -> Vec<usize> {
        while self.i < self.views.len() {
            let v = self.views[self.i];
            let t = self.src.masked(&v);
            if is_blank(t) {
                self.pending_blanks.push(v);
                self.lazy_ok = false;
                self.i += 1;
                continue;
            }
            if let Some(lm) = match_list_marker_txt(self.src.txt(&v)) {
                self.open_list_item(v, &lm);
                continue;
            }
            if !self.stack.is_empty() {
                if self.continue_item(v) {
                    continue;
                }
                self.stack.clear();
            }
            self.pending_blanks.clear();
            self.lazy_ok = false;
            self.parse_leaf();
        }
        if self.nest == 0 {
            let marker = |&item: &usize| self.nodes[item].marker_col;
            self.at_end.items = self.stack.iter().map(marker).collect();
        }
        self.roots
    }

    #[inline]
    fn node(&mut self, idx: usize) -> &mut Node {
        &mut self.nodes[idx]
    }

    #[inline]
    fn masked(&self, k: usize) -> &'s str {
        self.src.masked(&self.views[k])
    }

    fn next_masked(&self) -> Option<&'s str> {
        (self.i + 1 < self.views.len()).then(|| self.masked(self.i + 1))
    }

    fn new_node(&mut self, kind: BlockKind, line: usize) -> usize {
        self.nodes.push(Node {
            kind,
            line,
            end_line: line,
            own_end_line: line,
            depth: self.depth,
            ..Node::default()
        });
        self.nodes.len() - 1
    }

    /// A line that is only `$$` (`opener`: the line's content) opens a display formula up to the
    /// next line that is only `$$` (SYNTAX §11). The closing line's index, or `None` when no such
    /// line comes before a blank line or the end of the container. A search that fails remembers
    /// where it stopped, so the lines of a container are searched at most twice.
    fn display_math_close(&mut self, k: usize, opener: &str) -> Option<usize> {
        if opener.trim() != "$$" || k < self.no_math_close_before {
            return None;
        }
        for j in k + 1..self.views.len() {
            let t = self.masked(j);
            if is_blank(t) {
                self.no_math_close_before = j;
                return None;
            }
            if t.trim() == "$$" {
                return Some(j);
            }
        }
        self.no_math_close_before = self.views.len();
        if self.nest == 0 {
            self.at_end.math = true;
        }
        None
    }

    /// The lines after a `$$` line up to its closing line `close` as text of node `idx`, from
    /// `content_col` columns of indentation on (list items), else after all of it.
    fn take_display_math(&mut self, idx: usize, close: usize, content_col: Option<usize>) {
        while self.i <= close {
            let w = self.views[self.i];
            let u = self.src.txt(&w);
            let start = match content_col {
                Some(col) => chars_for_columns_txt(u, col),
                None => indent_of(u.m).chars,
            };
            self.node(idx).own.push(OwnLine {
                view: w,
                start,
                role: LineRole::Text,
            });
            self.i += 1;
        }
    }

    fn open_list_item(&mut self, v: LineView, lm: &ListMarker) {
        while let Some(&last) = self.stack.last()
            && lm.indent.col <= self.nodes[last].marker_col
        {
            self.stack.pop();
        }
        let parent = self.stack.last().copied();
        let idx = self.new_node(BlockKind::ListItem, v.line);
        let depth = self.depth + self.stack.len();
        let n = self.node(idx);
        n.depth = depth;
        n.marker_col = lm.indent.col;
        n.content_col = lm.content_col;
        n.own.push(OwnLine {
            view: v,
            start: lm.content_start,
            role: LineRole::Text,
        });
        match parent {
            Some(p) => self.node(p).children.push(idx),
            None => self.roots.push(idx),
        }
        self.pending_blanks.clear();
        self.stack.push(idx);
        self.i += 1;
        let content = &self.src.masked(&v)[lm.content_start..];
        if let Some(fo) = fence_open(content) {
            self.node(idx).own[0].role = LineRole::Fence;
            self.consume_item_fence(idx, &fo);
            self.lazy_ok = false;
        } else {
            if let Some(close) = self.display_math_close(self.i - 1, content) {
                self.take_display_math(idx, close, Some(lm.content_col));
            }
            self.lazy_ok = true;
        }
    }

    /// Attach a non-item line to an open list item (by indentation or lazily).
    fn continue_item(&mut self, v: LineView) -> bool {
        let tx = self.src.txt(&v);
        let t = tx.m;
        let ind = indent_txt(tx);
        // Marker columns grow along the stack: a line at or before the outermost marker matches
        // no open item (checked first so lazy lines under a deep outline cost O(1)).
        let mut k: Option<usize> = None;
        if ind.col > self.nodes[self.stack[0]].marker_col {
            let mut j = self.stack.len();
            while j > 0 && ind.col <= self.nodes[self.stack[j - 1]].marker_col {
                j -= 1;
            }
            if j > 0 {
                k = Some(j - 1);
            }
        }
        if let Some(k) = k {
            self.stack.truncate(k + 1);
            let item = self.stack[k];
            for b in std::mem::take(&mut self.pending_blanks) {
                self.nodes[item].own.push(OwnLine {
                    view: b,
                    start: 0,
                    role: LineRole::Blank,
                });
            }
            let content_col = self.nodes[item].content_col;
            let start = chars_for_columns_txt(tx, content_col);
            self.i += 1;
            if let Some(fo) = fence_open(t) {
                self.node(item).own.push(OwnLine {
                    view: v,
                    start,
                    role: LineRole::Fence,
                });
                self.consume_item_fence(item, &fo);
                self.lazy_ok = false;
                return true;
            }
            self.node(item).own.push(OwnLine {
                view: v,
                start,
                role: LineRole::Text,
            });
            if let Some(close) = self.display_math_close(self.i - 1, t) {
                self.take_display_math(item, close, Some(content_col));
                self.lazy_ok = true;
                return true;
            }
            self.lazy_ok = !is_thematic_break(t) && match_atx_heading_txt(tx.from(start)).is_none();
            return true;
        }
        if self.lazy_ok
            && self.pending_blanks.is_empty()
            && !interrupts_paragraph(tx, self.next_masked())
        {
            let last = *self.stack.last().expect("open item");
            self.node(last).own.push(OwnLine {
                view: v,
                start: ind.chars,
                role: LineRole::Text,
            });
            self.i += 1;
            if let Some(close) = self.display_math_close(self.i - 1, t) {
                self.take_display_math(last, close, None);
            }
            return true;
        }
        false
    }

    /// The container's lines ran out in fenced code that began on line `line`.
    fn left_open(&mut self, fo: &FenceOpen, line: usize) {
        if self.nest == 0 {
            self.at_end.fence = Some(UnclosedFence {
                ch: fo.ch,
                length: fo.length,
                line,
            });
        }
    }

    /// Lines of a fenced code block inside a list item (closed by the fence or by dedent), after
    /// its opening line.
    fn consume_item_fence(&mut self, item: usize, fo: &FenceOpen) {
        let opened = self.views[self.i - 1].line;
        let mut blanks: Vec<LineView> = Vec::new();
        let content_col = self.nodes[item].content_col;
        let marker_col = self.nodes[item].marker_col;
        let src = self.src;
        let flush = |nodes: &mut Vec<Node>, blanks: &mut Vec<LineView>| {
            for b in blanks.drain(..) {
                nodes[item].own.push(OwnLine {
                    view: b,
                    start: chars_for_columns_txt(src.txt(&b), content_col),
                    role: LineRole::Code,
                });
            }
        };
        while self.i < self.views.len() {
            let v = self.views[self.i];
            let tx = src.txt(&v);
            let t = tx.m;
            if is_blank(t) {
                blanks.push(v);
                self.i += 1;
                continue;
            }
            if is_fence_close(t, fo) {
                flush(self.nodes, &mut blanks);
                self.node(item).own.push(OwnLine {
                    view: v,
                    start: chars_for_columns_txt(tx, content_col),
                    role: LineRole::Fence,
                });
                self.i += 1;
                return;
            }
            if indent_txt(tx).col <= marker_col {
                self.pending_blanks = blanks;
                return;
            }
            flush(self.nodes, &mut blanks);
            self.node(item).own.push(OwnLine {
                view: v,
                start: chars_for_columns_txt(tx, content_col),
                role: LineRole::Code,
            });
            self.i += 1;
        }
        self.left_open(fo, opened);
    }

    fn parse_leaf(&mut self) {
        let v = self.views[self.i];
        let tx = self.src.txt(&v);
        let t = tx.m;
        if let Some(fo) = fence_open(t) {
            self.parse_fenced(&fo);
            return;
        }
        if let Some(h) = match_atx_heading_txt(tx) {
            let idx = self.new_node(BlockKind::Heading, v.line);
            let n = self.node(idx);
            n.heading_level = h.level;
            n.own.push(OwnLine {
                view: v,
                start: h.prefix_length,
                role: LineRole::Text,
            });
            self.roots.push(idx);
            self.i += 1;
            return;
        }
        if is_thematic_break(t) {
            let idx = self.new_node(BlockKind::Rule, v.line);
            self.node(idx).own.push(OwnLine {
                view: v,
                start: 0,
                role: LineRole::Meta,
            });
            self.roots.push(idx);
            self.i += 1;
            return;
        }
        if quote_marker_length_txt(tx).is_some() {
            self.parse_quote();
            return;
        }
        let html = html_start(tx, false);
        if html != 0 {
            self.parse_html(html);
            return;
        }
        if is_table_start(t, self.next_masked()) {
            self.parse_table();
            return;
        }
        self.parse_paragraph();
    }

    fn parse_fenced(&mut self, fo: &FenceOpen) {
        let v = self.views[self.i];
        let idx = self.new_node(BlockKind::Code, v.line);
        // The language is the first word of the info string (`query {.x}` -> "query").
        let info = fo.info.as_str();
        let is_sep = |c: char| c.is_whitespace() || c == '{' || c == '}';
        let a = info.find(|c: char| !is_sep(c)).unwrap_or(info.len());
        let b = info[a..].find(is_sep).map_or(info.len(), |k| a + k);
        if b > a {
            self.node(idx).lang = to_lower(&info[a..b]);
        }
        self.node(idx).own.push(OwnLine {
            view: v,
            start: 0,
            role: LineRole::Fence,
        });
        self.i += 1;
        let mut blanks: Vec<LineView> = Vec::new();
        while self.i < self.views.len() {
            let w = self.views[self.i];
            let u = self.src.masked(&w);
            if is_fence_close(u, fo) {
                let n = &mut self.nodes[idx];
                for bl in &blanks {
                    n.own.push(OwnLine {
                        view: *bl,
                        start: 0,
                        role: LineRole::Code,
                    });
                }
                n.own.push(OwnLine {
                    view: w,
                    start: 0,
                    role: LineRole::Fence,
                });
                self.i += 1;
                self.roots.push(idx);
                return;
            }
            if is_blank(u) {
                blanks.push(w);
            } else {
                let n = &mut self.nodes[idx];
                for bl in blanks.drain(..) {
                    n.own.push(OwnLine {
                        view: bl,
                        start: 0,
                        role: LineRole::Code,
                    });
                }
                n.own.push(OwnLine {
                    view: w,
                    start: 0,
                    role: LineRole::Code,
                });
            }
            self.i += 1;
        }
        // Unclosed fence: runs to the end of the container (trailing blank lines excluded).
        self.left_open(fo, v.line);
        self.roots.push(idx);
    }

    fn parse_quote(&mut self) {
        // `start`: after the quote marker (a lazy line: after its indentation).
        let mut lines: Vec<OwnLine> = Vec::new();
        let mut last_had_content = false;
        while self.i < self.views.len() {
            let w = self.views[self.i];
            let ux = self.src.txt(&w);
            let u = ux.m;
            if let Some(q) = quote_marker_length_txt(ux) {
                lines.push(OwnLine {
                    view: w,
                    start: q,
                    role: LineRole::Text,
                });
                last_had_content = !is_blank(&u[q..]);
                self.i += 1;
                continue;
            }
            if is_blank(u) || !last_had_content || interrupts_paragraph(ux, self.next_masked()) {
                break;
            }
            lines.push(OwnLine {
                view: w,
                start: indent_of(u).chars,
                role: LineRole::Text,
            }); // lazy continuation
            self.i += 1;
        }
        let first = lines[0];
        let last_line = lines[lines.len() - 1].view.line;
        if self.nest < MAX_NEST {
            // The quote's content as the lines of a container.
            let sub: Vec<LineView> = lines.iter().map(|l| sub_view(&l.view, l.start)).collect();
            if let Some(ch) = match_callout_header(&self.src.masked(&first.view)[first.start..]) {
                let idx = self.new_node(BlockKind::Callout, first.view.line);
                let n = self.node(idx);
                n.callout_type = ch.kind;
                n.callout_fold = ch.fold;
                n.own.push(OwnLine {
                    view: first.view,
                    start: first.start + ch.title_start,
                    role: LineRole::Text,
                });
                n.end_line = last_line;
                let children = ContainerParser::new(
                    self.src,
                    self.nodes,
                    self.at_end,
                    &sub[1..],
                    self.depth + 1,
                    self.nest + 1,
                )
                .run();
                self.node(idx).children = children;
                self.roots.push(idx);
                return;
            }
            let arena_before = self.nodes.len();
            let children = ContainerParser::new(
                self.src,
                self.nodes,
                self.at_end,
                &sub,
                self.depth + 1,
                self.nest + 1,
            )
            .run();
            if children.iter().any(|&c| is_structural(&self.nodes[c])) {
                let idx = self.new_node(BlockKind::Quote, first.view.line);
                let n = self.node(idx);
                n.container = true;
                n.end_line = last_line;
                n.children = children;
                self.roots.push(idx);
                return;
            }
            self.nodes.truncate(arena_before); // discard the trial parse
        }
        let idx = self.new_node(BlockKind::Quote, first.view.line);
        self.node(idx).own = lines;
        self.roots.push(idx);
    }

    fn parse_html(&mut self, kind: u8) {
        let v = self.views[self.i];
        let idx = self.new_node(BlockKind::Html, v.line);
        // Official X / Bluesky / Reddit embed blockquotes (`<blockquote class="twitter-tweet">`,
        // `<blockquote class="bluesky-embed">`, `<blockquote class="reddit-embed-bq">`) plus
        // optional companion embed `<script>` tag: keep internal blank lines inside the blockquote
        // and fold the trailing companion script into the same Html block when a closing
        // `</blockquote>` exists within a bounded lookahead.
        if kind == 6
            && let Some(embed_kind) = match_atomic_embed_blockquote_open(self.src.text(&v))
        {
            const MAX_EMBED_BLOCKQUOTE_LOOKAHEAD: usize = 200;
            let search_end = (self.i + MAX_EMBED_BLOCKQUOTE_LOOKAHEAD).min(self.views.len());
            if let Some(close_idx) = (self.i..search_end)
                .find(|&k| crate::xembed::contains_blockquote_close(self.src.text(&self.views[k])))
            {
                let close_trailing_empty = crate::socialembed::trailing_after_blockquote_close(
                    self.src.text(&self.views[close_idx]),
                )
                .is_some_and(str::is_empty);
                while self.i <= close_idx {
                    let w = self.views[self.i];
                    self.node(idx).own.push(OwnLine {
                        view: w,
                        start: 0,
                        role: LineRole::Code,
                    });
                    self.i += 1;
                }
                // Fold an immediately following provider-matched companion `<script>` (optionally
                // separated by one blank line) into the same block so the pasted embed stays
                // atomic, unless the closing line already carried a trailing script/text.
                if close_trailing_empty && self.i < self.views.len() {
                    let next = self.views[self.i];
                    if is_atomic_embed_companion_script(embed_kind, self.src.text(&next)) {
                        self.node(idx).own.push(OwnLine {
                            view: next,
                            start: 0,
                            role: LineRole::Code,
                        });
                        self.i += 1;
                    } else if is_blank(self.src.masked(&next))
                        && self.i + 1 < self.views.len()
                        && is_atomic_embed_companion_script(
                            embed_kind,
                            self.src.text(&self.views[self.i + 1]),
                        )
                    {
                        let script_view = self.views[self.i + 1];
                        self.node(idx).own.push(OwnLine {
                            view: next,
                            start: 0,
                            role: LineRole::Code,
                        });
                        self.node(idx).own.push(OwnLine {
                            view: script_view,
                            start: 0,
                            role: LineRole::Code,
                        });
                        self.i += 2;
                    }
                }
                self.roots.push(idx);
                return;
            }
        }
        let mut first = true;
        while self.i < self.views.len() {
            let w = self.views[self.i];
            if kind != 1 && kind != 2 && is_blank(self.src.masked(&w)) {
                break;
            }
            self.node(idx).own.push(OwnLine {
                view: w,
                start: 0,
                role: LineRole::Code,
            });
            self.i += 1;
            let mut probe = self.src.text(&w);
            if first && kind == 2 {
                probe = probe.find("<!--").map_or("", |k| &probe[k + 4..]);
            }
            first = false;
            if (kind == 1 && has_html1_end(probe)) || (kind == 2 && probe.contains("-->")) {
                break;
            }
        }
        self.roots.push(idx);
    }

    fn parse_table(&mut self) {
        let v = self.views[self.i];
        let delimiter = self.views[self.i + 1];
        let idx = self.new_node(BlockKind::Table, v.line);
        let n = self.node(idx);
        n.own.push(OwnLine {
            view: v,
            start: 0,
            role: LineRole::Text,
        });
        n.own.push(OwnLine {
            view: delimiter,
            start: 0,
            role: LineRole::Meta,
        });
        self.i += 2;
        // Characters (UTF-16 units, as calc counts them) of a line without the blanks around it,
        // plus its line break: the masked text's, read where it is the note's text.
        let src = self.src;
        let chars = |w: &LineView| -> u64 {
            let m = src.masked(w);
            let lead = m.len() - m.trim_start().len();
            let trimmed = m.trim().len();
            utf16_len(&src.text(w)[lead..lead + trimmed]) as u64 + 1
        };
        let columns = cell_count(self.src.masked(&delimiter)) as u64;
        let mut table_chars = chars(&v) + chars(&delimiter);
        let mut rows: u64 = 1;
        while self.i < self.views.len() {
            let w = self.views[self.i];
            let u = self.src.masked(&w);
            table_chars += chars(&w);
            if is_blank(u) || !u.contains('|') || !table_holds(columns, rows, table_chars) {
                break;
            }
            self.node(idx).own.push(OwnLine {
                view: w,
                start: 0,
                role: LineRole::Text,
            });
            self.i += 1;
            rows += 1;
        }
        self.roots.push(idx);
    }

    fn parse_paragraph(&mut self) {
        let v = self.views[self.i];
        let t = self.src.masked(&v);
        // A standalone `^id` line right after a table / code block / quote names that block.
        let id = standalone_block_id(t);
        if !id.is_empty()
            && let Some(&last) = self.roots.last()
        {
            let prev = &mut self.nodes[last];
            if prev.trailing_id.is_empty() && takes_trailing_id(prev.kind) {
                prev.trailing_id = id.to_string();
                prev.trailing_id_line = Some(v.line);
                if prev.kind != BlockKind::Callout && !prev.container {
                    prev.own.push(OwnLine {
                        view: v,
                        start: 0,
                        role: LineRole::Meta,
                    });
                }
                self.i += 1;
                return;
            }
        }
        let idx = self.new_node(BlockKind::Paragraph, v.line);
        self.node(idx).own.push(OwnLine {
            view: v,
            start: indent_of(t).chars,
            role: LineRole::Text,
        });
        self.i += 1;
        if let Some(close) = self.display_math_close(self.i - 1, t) {
            self.take_display_math(idx, close, None);
        }
        let mut heading_level = 0;
        while self.i < self.views.len() {
            let w = self.views[self.i];
            let u = self.src.masked(&w);
            if is_blank(u) {
                break;
            }
            if let Some(close) = self.display_math_close(self.i, u) {
                self.take_display_math(idx, close, None);
                continue;
            }
            let level = setext_level_txt(self.src.txt(&w));
            if level != 0 {
                heading_level = level;
                self.node(idx).own.push(OwnLine {
                    view: w,
                    start: 0,
                    role: LineRole::Meta,
                });
                self.i += 1;
                break;
            }
            if interrupts_paragraph(self.src.txt(&w), self.next_masked()) {
                break;
            }
            self.node(idx).own.push(OwnLine {
                view: w,
                start: indent_of(u).chars,
                role: LineRole::Text,
            });
            self.i += 1;
        }
        if heading_level != 0 {
            let n = self.node(idx);
            n.kind = BlockKind::Heading;
            n.heading_level = heading_level;
        }
        self.roots.push(idx);
    }
}

/// Compute own_end_line / end_line for the forest (iterative post-order; deep outlines are safe).
fn finalize(nodes: &mut [Node], roots: &[usize]) {
    let mut order: Vec<usize> = Vec::with_capacity(nodes.len());
    let mut todo: Vec<usize> = roots.to_vec();
    while let Some(n) = todo.pop() {
        order.push(n);
        todo.extend_from_slice(&nodes[n].children);
    }
    for &idx in order.iter().rev() {
        let n = &nodes[idx];
        let mut own = n.line;
        for l in &n.own {
            if l.role != LineRole::Blank && l.view.line > own {
                own = l.view.line;
            }
        }
        if n.kind == BlockKind::Callout {
            own = n.line;
        }
        let mut end = n.end_line.max(own);
        if let Some(t) = n.trailing_id_line {
            end = end.max(t);
        }
        for &c in &n.children {
            end = end.max(nodes[c].end_line);
        }
        let n = &mut nodes[idx];
        n.own_end_line = own;
        n.end_line = end;
    }
}

/// Parse the block structure of a whole document (or of a fragment, see [`StructureOptions`]).
/// Internal.
pub fn parse_structure(content: &str, options: StructureOptions) -> Structure<'_> {
    let lines = split_lines(content);
    let comments = doc_comment_ranges(content, &lines);
    parse_lines(content, lines, comments, options)
}

/// [`parse_structure`] of a part of a document that has the `comments` there: what stands before
/// the part can decide on them ([`crate::lines::comment_ranges_behind`]).
pub(crate) fn parse_part(content: &str, comments: Vec<Range>) -> Structure<'_> {
    let options = StructureOptions::default();
    parse_lines(content, split_lines(content), comments, options)
}

fn parse_lines<'a>(
    content: &'a str,
    lines: Vec<Line<'a>>,
    comments: Vec<Range>,
    options: StructureOptions,
) -> Structure<'a> {
    let bom = content.starts_with(BYTE_ORDER_MARK);
    let masked: Cow<'_, str> = if comments.is_empty() && !bom {
        Cow::Borrowed(content)
    } else {
        let mut m = mask_ranges(content, &comments);
        if bom {
            m.replace_range(..BYTE_ORDER_MARK.len_utf8(), "   ");
        }
        Cow::Owned(m)
    };
    let line_count = lines.len();
    let views: Vec<LineView> = lines
        .iter()
        .enumerate()
        .map(|(k, l)| LineView {
            line: k,
            ..line_view_of(l)
        })
        .collect();

    let mut nodes: Vec<Node> = Vec::new();
    let mut roots: Vec<usize> = Vec::new();
    let mut at_end = OpenAtEnd::default();
    let frontmatter = if options.frontmatter {
        find_frontmatter(content)
    } else {
        None
    };
    let src = Src {
        content,
        masked: &masked,
        differs: bom || !comments.is_empty(),
    };
    let mut first = 0;
    if let Some(fm) = &frontmatter {
        let mut n = Node {
            kind: BlockKind::Frontmatter,
            ..Node::default()
        };
        for v in views.iter().take((fm.end_line + 1).min(line_count)) {
            n.own.push(OwnLine {
                view: *v,
                start: 0,
                role: LineRole::Code,
            });
        }
        nodes.push(n);
        roots.push(nodes.len() - 1);
        first = fm.body_start_line;
    }
    // Logseq-style page properties: `key:: value` lines before any other block.
    let mut j = first;
    while j < line_count && is_blank(src.masked(&views[j])) {
        j += 1;
    }
    let prop_start = j;
    // (A byte order mark is blanked in `masked`; it is not indentation.)
    while options.page_properties && j < line_count && {
        let m = src.masked(&views[j]);
        let skip = if j == 0 && bom {
            BYTE_ORDER_MARK.len_utf8().min(m.len())
        } else {
            0
        };
        is_property_line(&m[skip..])
    } {
        j += 1;
    }
    if j > prop_start {
        let mut n = Node {
            kind: BlockKind::Frontmatter,
            line: prop_start,
            end_line: prop_start,
            own_end_line: prop_start,
            ..Node::default()
        };
        for v in &views[prop_start..j] {
            n.own.push(OwnLine {
                view: *v,
                start: 0,
                role: LineRole::Text,
            });
        }
        nodes.push(n);
        roots.push(nodes.len() - 1);
        first = j;
    }
    let body = ContainerParser::new(
        src,
        &mut nodes,
        &mut at_end,
        &views[first.min(line_count)..],
        0,
        0,
    )
    .run();
    roots.extend(body);
    finalize(&mut nodes, &roots);
    Structure {
        content,
        masked,
        lines,
        comments,
        frontmatter,
        nodes,
        roots,
        display_math_open_at_end: at_end.math,
        fence_open_at_end: at_end.fence,
        items_open_at_end: at_end.items,
        bom,
    }
}

/// Innermost node whose range holds `line` (internal).
pub fn node_at_line(st: &Structure<'_>, line: usize) -> Option<usize> {
    let mut best = None;
    let mut level: &[usize] = &st.roots;
    loop {
        let hit = level.iter().copied().find(|&n| {
            let node = &st.nodes[n];
            node.line <= line && line <= node.end_line
        });
        match hit {
            None => return best,
            Some(h) => {
                best = Some(h);
                level = &st.nodes[h].children;
            }
        }
    }
}

/// (node, parent) pairs in document pre-order (parent `None` for roots). Internal.
pub fn pre_order(st: &Structure<'_>) -> Vec<(usize, Option<usize>)> {
    let mut out = Vec::with_capacity(st.nodes.len());
    let mut todo: Vec<(usize, Option<usize>)> = st.roots.iter().rev().map(|&r| (r, None)).collect();
    while let Some((n, parent)) = todo.pop() {
        out.push((n, parent));
        for &c in st.nodes[n].children.iter().rev() {
            todo.push((c, Some(n)));
        }
    }
    out
}

/// The line ending of document line `line` is a lone "\n" (internal; `parse` slices such runs).
pub fn ends_with_lf(st: &Structure<'_>, line: usize) -> bool {
    st.lines[line].eol == Eol::Lf
}
