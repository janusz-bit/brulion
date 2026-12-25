//! Line, indentation and masking helpers (`lines_p.h`, internal in the C++; public here for the
//! crate's own modules and tests).
//!
//! Masking replaces regions that must not be parsed (inline code spans, `%%comments%%`,
//! `<!-- html comments -->`) by spaces. A masked string keeps the exact byte length and the line
//! breaks of the input, so every offset found in it is valid in the original. (A masked
//! multi-byte character becomes as many spaces as it has bytes, where the C++ writes one per
//! UTF-16 unit: scanners look for ASCII syntax in masked text and read values from the original,
//! so this never shows.)

use std::collections::BTreeMap;

use brulion_text::Line;

/// Tab stop width used to compute visual columns (CommonMark uses 4).
pub const TAB_WIDTH: usize = 4;

/// Half-open byte range `(from, to)`.
pub type Range = (usize, usize);

#[inline]
pub fn is_space_or_tab(c: u8) -> bool {
    c == b' ' || c == b'\t'
}

#[inline]
pub fn is_line_break(c: u8) -> bool {
    c == b'\n' || c == b'\r'
}

#[inline]
pub fn is_ascii_digit(c: u8) -> bool {
    c.is_ascii_digit()
}

#[inline]
pub fn is_ascii_letter(c: u8) -> bool {
    c.is_ascii_alphabetic()
}

/// ASCII punctuation (the characters a backslash can escape in CommonMark).
#[inline]
pub fn is_ascii_punct(c: u8) -> bool {
    (0x21..=0x2f).contains(&c)
        || (0x3a..=0x40).contains(&c)
        || (0x5b..=0x60).contains(&c)
        || (0x7b..=0x7e).contains(&c)
}

/// Byte at `i`, or 0 when out of range (keeps scanners free of bounds checks).
#[inline]
pub fn byte_at(s: &str, i: usize) -> u8 {
    s.as_bytes().get(i).copied().unwrap_or(0)
}

/// The character starting at byte `i`, or '\0' when out of range or not at a boundary.
#[inline]
pub fn char_at(s: &str, i: usize) -> char {
    s.get(i..).and_then(|r| r.chars().next()).unwrap_or('\0')
}

/// Leading whitespace of a line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Indent {
    /// Visual column of the first non-whitespace character (tabs to tab stops).
    pub col: usize,
    /// Number of leading space / tab bytes.
    pub chars: usize,
}

/// Measure the leading spaces and tabs of `s`.
pub fn indent_of(s: &str) -> Indent {
    let mut out = Indent::default();
    for &c in s.as_bytes() {
        match c {
            b' ' => out.col += 1,
            b'\t' => out.col += TAB_WIDTH - (out.col % TAB_WIDTH),
            _ => break,
        }
        out.chars += 1;
    }
    out
}

/// Number of leading whitespace bytes to drop to remove `cols` visual columns of indentation.
/// A tab that crosses the target column is removed as a whole.
pub fn chars_for_columns(s: &str, cols: usize) -> usize {
    let mut col = 0;
    let mut i = 0;
    let b = s.as_bytes();
    while i < b.len() && col < cols {
        match b[i] {
            b' ' => col += 1,
            b'\t' => col += TAB_WIDTH - (col % TAB_WIDTH),
            _ => break,
        }
        i += 1;
    }
    i
}

/// Visual width (columns) of a whitespace-only string such as "\t  " (any other character
/// counts one column, as each UTF-16 unit does in the C++).
pub fn columns_of(whitespace: &str) -> usize {
    let mut col = 0;
    for c in whitespace.chars() {
        if c == '\t' {
            col += TAB_WIDTH - (col % TAB_WIDTH);
        } else {
            col += c.len_utf16();
        }
    }
    col
}

/// True when the string contains only spaces and tabs (or nothing).
pub fn is_blank(s: &str) -> bool {
    s.bytes().all(is_space_or_tab)
}

/// Leading spaces / tabs of `s`.
pub fn leading_whitespace(s: &str) -> &str {
    &s[..indent_of(s).chars]
}

/// `s` without trailing spaces and tabs.
pub fn trim_end_blanks(s: &str) -> &str {
    s.trim_end_matches([' ', '\t'])
}

/// `QStringView::trimmed()`: without leading and trailing whitespace (`QChar::isSpace`, the same
/// set as Rust's `White_Space`).
pub fn trimmed(s: &str) -> &str {
    s.trim()
}

/// Logseq drawer lines: `:LOGBOOK:` (`^[ \t]*:[A-Z][A-Z_-]*:[ \t]*$`)…
pub fn is_drawer_start(line: &str) -> bool {
    let t = trim_end_blanks(&line[indent_of(line).chars..]).as_bytes();
    if t.len() < 3 || t[0] != b':' || t[t.len() - 1] != b':' || !t[1].is_ascii_uppercase() {
        return false;
    }
    t[2..t.len() - 1]
        .iter()
        .all(|&c| c.is_ascii_uppercase() || c == b'_' || c == b'-')
}

/// …and `:END:`.
pub fn is_drawer_end(line: &str) -> bool {
    trim_end_blanks(&line[indent_of(line).chars..]) == ":END:"
}

/// Replace every byte except line breaks by a space (keeps the byte length and offsets).
pub fn blank_out(s: &str) -> String {
    s.bytes()
        .map(|c| if is_line_break(c) { c as char } else { ' ' })
        .collect()
}

fn run_length(s: &[u8], i: usize, ch: u8) -> usize {
    s[i..].iter().take_while(|&&c| c == ch).count()
}

/// Index of the maximal backtick runs of a string grouped by length: "first run of exactly `len`
/// backticks at or after `from`" in amortised O(1) when `from` only grows. Built lazily in one
/// pass, so pairing code spans stays linear (CommonMark's code span rule).
struct BacktickRuns<'a> {
    s: &'a [u8],
    built: bool,
    by_length: BTreeMap<usize, Vec<usize>>,
    cursor: BTreeMap<usize, usize>,
}

impl<'a> BacktickRuns<'a> {
    fn new(s: &'a str) -> Self {
        BacktickRuns {
            s: s.as_bytes(),
            built: false,
            by_length: BTreeMap::new(),
            cursor: BTreeMap::new(),
        }
    }

    fn closing(&mut self, from: usize, len: usize) -> Option<usize> {
        if !self.built {
            self.build();
        }
        let starts = self.by_length.get(&len)?;
        let k = self.cursor.entry(len).or_insert(0);
        while *k < starts.len() && starts[*k] < from {
            *k += 1;
        }
        starts.get(*k).copied()
    }

    fn build(&mut self) {
        self.built = true;
        let mut i = 0;
        while i < self.s.len() {
            if self.s[i] == b'`' {
                let len = run_length(self.s, i, b'`');
                self.by_length.entry(len).or_default().push(i);
                i += len;
            } else {
                i += 1;
            }
        }
    }
}

/// Collects masked ranges and builds the masked string once.
struct Masker<'a> {
    src: &'a str,
    out: String,
    last: usize,
    any: bool,
}

impl<'a> Masker<'a> {
    fn new(src: &'a str) -> Self {
        Masker {
            src,
            out: String::new(),
            last: 0,
            any: false,
        }
    }

    /// Mask [from, to). Ranges must come in increasing, non-overlapping order.
    fn mask(&mut self, from: usize, to: usize) {
        if to <= from || from < self.last {
            return;
        }
        if !self.any {
            self.out.reserve(self.src.len());
        }
        self.out.push_str(&self.src[self.last..from]);
        for c in self.src[from..to].bytes() {
            self.out
                .push(if is_line_break(c) { c as char } else { ' ' });
        }
        self.last = to;
        self.any = true;
    }

    fn result(mut self) -> String {
        if !self.any {
            return self.src.to_string();
        }
        self.out.push_str(&self.src[self.last..]);
        self.out
    }
}

/// Options for [`mask_inline`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MaskOptions {
    /// Mask `%%comments%%`.
    pub comments: bool,
    /// Mask `<!-- html comments -->`.
    pub html_comments: bool,
}

impl Default for MaskOptions {
    fn default() -> Self {
        MaskOptions {
            comments: true,
            html_comments: true,
        }
    }
}

/// The kind of an [`InlineSpan`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InlineSpanKind {
    Code,
    Comment,
    HtmlComment,
}

/// A region found by [`inline_spans`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InlineSpan {
    pub kind: InlineSpanKind,
    pub from: usize,
    pub to: usize,
    /// Code: length of the backtick run on each side.
    pub fence: usize,
}

fn find_from(s: &str, from: usize, needle: &str) -> Option<usize> {
    s.get(from..)?.find(needle).map(|p| p + from)
}

/// Inline code spans (backtick runs of any length, CommonMark pairing), `%%comments%%` and
/// `<!-- html comments -->` in order. Unclosed comments and unmatched backticks are literal text.
/// Backslash escapes are honoured outside code spans. Amortised linear time.
pub fn inline_spans(s: &str, options: MaskOptions) -> Vec<InlineSpan> {
    let mut spans = Vec::new();
    let comments = options.comments;
    let html_comments = options.html_comments;
    if !s.contains('`')
        && (!comments || !s.contains("%%"))
        && (!html_comments || !s.contains("<!--"))
    {
        return spans;
    }
    let b = s.as_bytes();
    let mut runs = BacktickRuns::new(s);
    let mut no_comment_close = false;
    let mut no_html_close = false;
    let n = b.len();
    let mut i = 0;
    while i < n {
        let c = b[i];
        if c == b'\\' {
            // The escaped byte may start a multi-byte character: its continuation bytes are no
            // syntax, so stepping over one byte is as good as over the character.
            i += 2;
            continue;
        }
        if c == b'`' {
            let len = run_length(b, i, b'`');
            if let Some(close) = runs.closing(i + len, len) {
                spans.push(InlineSpan {
                    kind: InlineSpanKind::Code,
                    from: i,
                    to: close + len,
                    fence: len,
                });
                i = close + len;
            } else {
                i += len;
            }
            continue;
        }
        if comments && c == b'%' && byte_at(s, i + 1) == b'%' && !no_comment_close {
            if let Some(close) = find_from(s, i + 2, "%%") {
                spans.push(InlineSpan {
                    kind: InlineSpanKind::Comment,
                    from: i,
                    to: close + 2,
                    fence: 0,
                });
                i = close + 2;
                continue;
            }
            no_comment_close = true;
        }
        if html_comments && c == b'<' && !no_html_close && b[i..].starts_with(b"<!--") {
            if let Some(close) = find_from(s, i + 4, "-->") {
                spans.push(InlineSpan {
                    kind: InlineSpanKind::HtmlComment,
                    from: i,
                    to: close + 3,
                    fence: 0,
                });
                i = close + 3;
                continue;
            }
            no_html_close = true;
        }
        i += 1;
    }
    spans
}

/// `s` with its [`inline_spans`] blanked by spaces (same length, line breaks kept).
pub fn mask_inline(s: &str, options: MaskOptions) -> String {
    let spans = inline_spans(s, options);
    if spans.is_empty() {
        return s.to_string();
    }
    let mut m = Masker::new(s);
    for span in &spans {
        m.mask(span.from, span.to);
    }
    m.result()
}

/// An opening code fence (``` or ~~~, any indentation) with its info string.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FenceOpen {
    pub ch: u8,
    pub length: usize,
    /// The trimmed info string.
    pub info: String,
}

/// Parse an opening code fence line. A backtick fence's info may not contain '`'.
pub fn fence_open(s: &str) -> Option<FenceOpen> {
    let start = indent_of(s).chars;
    let ch = byte_at(s, start);
    if ch != b'`' && ch != b'~' {
        return None;
    }
    let len = run_length(s.as_bytes(), start, ch);
    if len < 3 {
        return None;
    }
    let info = &s[start + len..];
    if ch == b'`' && info.contains('`') {
        return None;
    }
    Some(FenceOpen {
        ch,
        length: len,
        info: info.trim().to_string(),
    })
}

/// True when `s` closes `open` (same character, at least as long, nothing else on the line).
pub fn is_fence_close(s: &str, open: &FenceOpen) -> bool {
    let start = indent_of(s).chars;
    let ch = byte_at(s, start);
    if ch != open.ch {
        return false;
    }
    let len = run_length(s.as_bytes(), start, ch);
    len >= 3 && len >= open.length && is_blank(&s[start + len..])
}

/// The blockquote prefix (`> `, `> > `, `>`) at the start of a line: its depth and length.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct QuotePrefix {
    pub depth: usize,
    pub length: usize,
}

/// `(?:[ \t]{0,3}>[ \t]?)+`
pub fn quote_prefix_of(s: &str) -> QuotePrefix {
    let mut out = QuotePrefix::default();
    let mut i = 0;
    loop {
        let mut j = i;
        let mut spaces = 0;
        while spaces < 3 && is_space_or_tab(byte_at(s, j)) {
            j += 1;
            spaces += 1;
        }
        if byte_at(s, j) != b'>' {
            break;
        }
        j += 1;
        if is_space_or_tab(byte_at(s, j)) {
            j += 1;
        }
        out.depth += 1;
        i = j;
    }
    out.length = i;
    out
}

/// A list item marker followed by whitespace at the start of `s` (after indentation): length of
/// indentation + marker + whitespace.
fn item_prefix_length(s: &str) -> Option<usize> {
    let mut i = indent_of(s).chars;
    let c = byte_at(s, i);
    if c == b'-' || c == b'*' || c == b'+' {
        i += 1;
    } else {
        let digits0 = i;
        while is_ascii_digit(byte_at(s, i)) && i - digits0 < 10 {
            i += 1;
        }
        let digits = i - digits0;
        if !(1..=9).contains(&digits) || (byte_at(s, i) != b'.' && byte_at(s, i) != b')') {
            return None;
        }
        i += 1;
    }
    if !is_space_or_tab(byte_at(s, i)) {
        return None;
    }
    while is_space_or_tab(byte_at(s, i)) {
        i += 1;
    }
    Some(i)
}

/// A fenced code block opened somewhere in the document (possibly inside containers).
#[derive(Debug, Clone)]
struct OpenFence {
    open: FenceOpen,
    /// Blockquote depth of the opening line: the fence ends with its quote.
    quotes: usize,
    /// Marker column of a list item whose marker line opened the fence.
    item_col: Option<usize>,
}

fn fence_open_in(text: &str) -> Option<OpenFence> {
    let q = quote_prefix_of(text);
    let mut rest = &text[q.length..];
    let mut item_col = None;
    if let Some(item) = item_prefix_length(rest) {
        item_col = Some(indent_of(rest).col);
        rest = &rest[item..];
    }
    let open = fence_open(rest)?;
    Some(OpenFence {
        open,
        quotes: q.depth,
        item_col,
    })
}

#[derive(PartialEq, Eq)]
enum FenceLine {
    Inside,
    Close,
    Outside,
}

fn fence_line(text: &str, f: &OpenFence) -> FenceLine {
    let q = quote_prefix_of(text);
    if q.depth < f.quotes {
        return FenceLine::Outside;
    }
    let rest = &text[q.length..];
    if let Some(col) = f.item_col
        && !is_blank(rest)
        && indent_of(rest).col <= col
    {
        return FenceLine::Outside;
    }
    if is_fence_close(rest, &f.open) {
        FenceLine::Close
    } else {
        FenceLine::Inside
    }
}

/// Document-level `%%comment%%` ranges in document order. Comments may span lines; `%%` inside
/// fenced code (also fences in list items, quotes and callouts) or inline code does not count; an
/// unclosed `%%` is literal text. Linear time.
pub fn doc_comment_ranges(content: &str, lines: &[Line<'_>]) -> Vec<Range> {
    if !content.contains("%%") {
        return Vec::new();
    }
    comment_ranges_behind(&mut OpenForComments::default(), lines)
}

/// What [`doc_comment_ranges`] has open where a part of a document ends.
#[derive(Debug, Clone, Default)]
pub struct OpenForComments {
    fence: Option<OpenFence>,
    comment: bool,
}

impl OpenForComments {
    /// A `%%` that began a comment, if the document has another one to end it.
    pub fn has_comment(&self) -> bool {
        self.comment
    }
}

/// [`doc_comment_ranges`] of the next `lines` of a document, `open` where they begin (a comment
/// that is open there begins at 0). Afterwards `open` is what is open where they end.
pub fn comment_ranges_behind(open: &mut OpenForComments, lines: &[Line<'_>]) -> Vec<Range> {
    let mut ranges = Vec::new();
    let mut comment_start: Option<usize> = open.comment.then_some(0);
    let mut fence = open.fence.take();
    for line in lines {
        let t = line.text;
        let base = line.start;
        if comment_start.is_none()
            && let Some(f) = &fence
        {
            let where_ = fence_line(t, f);
            if where_ != FenceLine::Outside {
                if where_ == FenceLine::Close {
                    fence = None;
                }
                continue;
            }
            fence = None;
        }
        if comment_start.is_none()
            && let Some(open) = fence_open_in(t)
        {
            fence = Some(open);
            continue;
        }
        if comment_start.is_none() && !t.contains("%%") {
            continue;
        }
        let tb = t.as_bytes();
        let mut i = 0;
        let mut runs = BacktickRuns::new(t);
        while i < tb.len() {
            if let Some(start) = comment_start {
                let Some(close) = find_from(t, i, "%%") else {
                    break;
                };
                ranges.push((start, base + close + 2));
                comment_start = None;
                i = close + 2;
                continue;
            }
            let c = tb[i];
            if c == b'\\' {
                i += 2;
                continue;
            }
            if c == b'`' {
                let len = run_length(tb, i, b'`');
                i = match runs.closing(i + len, len) {
                    Some(close) => close + len,
                    None => i + len,
                };
                continue;
            }
            if c == b'%' && byte_at(t, i + 1) == b'%' {
                comment_start = Some(base + i);
                i += 2;
                continue;
            }
            i += 1;
        }
    }
    *open = OpenForComments {
        fence,
        comment: comment_start.is_some(),
    };
    ranges
}

/// Blank `ranges` (sorted, non-overlapping) of `content`, keeping the length and line breaks.
pub fn mask_ranges(content: &str, ranges: &[Range]) -> String {
    if ranges.is_empty() {
        return content.to_string();
    }
    let mut m = Masker::new(content);
    for &(from, to) in ranges {
        m.mask(from, to);
    }
    m.result()
}

fn hex_value(c: u8) -> Option<u8> {
    match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        b'A'..=b'F' => Some(c - b'A' + 10),
        _ => None,
    }
}

fn is_escape_at(b: &[u8], i: usize) -> bool {
    b.get(i) == Some(&b'%')
        && b.get(i + 1).copied().and_then(hex_value).is_some()
        && b.get(i + 2).copied().and_then(hex_value).is_some()
}

/// Decode %XX escapes; runs that are not valid UTF-8 (and malformed escapes) stay as written.
pub fn safe_decode(s: &str) -> String {
    if !s.contains('%') {
        return s.to_string();
    }
    let b = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    let mut plain = 0;
    while i < b.len() {
        if !is_escape_at(b, i) {
            i += 1;
            continue;
        }
        out.push_str(&s[plain..i]);
        // A maximal run of %XX escapes: decoded together when it is valid UTF-8.
        let run_start = i;
        let mut bytes = Vec::new();
        while is_escape_at(b, i) {
            bytes.push(hex_value(b[i + 1]).unwrap_or(0) * 16 + hex_value(b[i + 2]).unwrap_or(0));
            i += 3;
        }
        match String::from_utf8(bytes) {
            // Qt's decoder drops a byte order mark at the start of what it decodes.
            Ok(decoded) => out.push_str(decoded.strip_prefix('\u{feff}').unwrap_or(&decoded)),
            Err(_) => out.push_str(&s[run_start..i]),
        }
        plain = i;
    }
    out.push_str(&s[plain..]);
    out
}

/// `text` with trailing whitespace (any Unicode space, `QChar::isSpace`) removed (`tokens_p.h`'s
/// `trimEnd`).
pub fn trim_end(text: &str) -> &str {
    text.trim_end()
}

/// A character of an Obsidian Tasks id (`🆔 abc-1`, `⛔ abc,def`): `[A-Za-z0-9_-]` (`tokens_p.h`).
#[inline]
pub fn is_task_id_char(c: u8) -> bool {
    is_ascii_letter(c) || is_ascii_digit(c) || c == b'_' || c == b'-'
}

/// Mask inline code spans, `%%comments%%` and `<!-- html comments -->` by spaces (same length,
/// line breaks kept; `inline.h`'s `maskInlineCode`). Unmatched backticks and unclosed comments
/// stay literal.
pub fn mask_inline_code(text: &str) -> String {
    mask_inline(text, MaskOptions::default())
}
