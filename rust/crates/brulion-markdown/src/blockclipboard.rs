//! Copying blocks of a [`BlockDocument`] (`blockclipboard.h`) — the block selection of the editor
//! (docs/UI.md "Selecting and copying"): what goes to the clipboard as Markdown
//! ([`blocks_markdown`]) and as plain text ([`blocks_plain_text`]), the top rows of a selection
//! ([`top_rows`]), inline markup as the text it shows ([`strip_inline_markup`]), and the block ids
//! a paste must not duplicate ([`without_block_ids`], [`block_ids_of`]). Pure functions, no
//! clipboard access (the editor puts the text there).
//!
//! The C++ strips and resolves `((id))` references with `QRegularExpression`s (PCRE without
//! Unicode properties: `\w` is `[A-Za-z0-9_]`, `\s` ASCII white space); here each is a
//! hand-written scanner giving the same matches (leftmost, lazy where the pattern is lazy), in
//! linear or near-linear time and without a backtracking engine's limits.
//!
//! # Differences from the C++
//!
//! * Rows are `usize` (an invalid row, the C++'s `-1`, is any row past the end).

use std::borrow::Cow;
use std::collections::BTreeSet;

use crate::blockdocument::{BlockDocument, RowRange, needs_blank_line};
use crate::encrypted::{may_contain_encrypted, replace_encrypted_fragments};
use crate::highlight::find_mark_pairs;
use crate::lines::{TAB_WIDTH, fence_open, indent_of, is_fence_close};
use crate::properties::match_property_line;
use crate::structure::{match_callout_header, quote_marker_length, setext_level};
use crate::tasks::match_task_marker;
use crate::tokens::{block_id_at_end, standalone_block_id};
use crate::types::{BlockKind, TaskStatus};

/// The first private-use character standing for a code span while the rest is stripped.
const PLACEHOLDER: u32 = 0xE000;
/// At most this many code spans are masked (the private-use characters U+E000…U+F7FF).
const MAX_SPANS: usize = 0x1800;

/// PCRE's `\s` without Unicode properties: ASCII white space.
#[inline]
fn is_pcre_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\x0B' | '\x0C' | '\r')
}

/// PCRE's `\w` without Unicode properties.
#[inline]
fn is_pcre_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

#[inline]
fn char_at(s: &str, i: usize) -> Option<char> {
    s.get(i..).and_then(|r| r.chars().next())
}

#[inline]
fn char_before(s: &str, i: usize) -> Option<char> {
    s[..i].chars().next_back()
}

/// Length of the run of backticks at `at`.
fn backtick_run(s: &str, at: usize) -> usize {
    s.as_bytes()[at..]
        .iter()
        .take_while(|&&b| b == b'`')
        .count()
}

/// `!?\[\[(?:[^\]|\n]*\|)?([^\]\n]*)\]\]` → `\1`: a wiki link by its alias, else its target.
fn replace_wiki_links(t: &str) -> String {
    let b = t.as_bytes();
    let mut out = String::with_capacity(t.len());
    let mut plain = 0;
    let mut i = 0;
    while i < b.len() {
        let open = if b[i] == b'!' { i + 1 } else { i };
        if b.get(open) == Some(&b'[') && b.get(open + 1) == Some(&b'[') {
            let inner = open + 2;
            // The first ']' or line break ends the alias and the target alike.
            let end = b[inner..]
                .iter()
                .position(|&c| c == b']' || c == b'\n')
                .map_or(b.len(), |p| inner + p);
            if b.get(end) == Some(&b']') && b.get(end + 1) == Some(&b']') {
                let shown_from = b[inner..end]
                    .iter()
                    .position(|&c| c == b'|')
                    .map_or(inner, |p| inner + p + 1);
                out.push_str(&t[plain..i]);
                out.push_str(&t[shown_from..end]);
                i = end + 2;
                plain = i;
                continue;
            }
        }
        i += 1;
    }
    out.push_str(&t[plain..]);
    out
}

/// `!?\[([^\]\n]*)\]\([^)\n]*\)` → `\1`: a Markdown link or picture by its label.
fn replace_markdown_links(t: &str) -> String {
    let b = t.as_bytes();
    let mut out = String::with_capacity(t.len());
    let mut plain = 0;
    let mut i = 0;
    while i < b.len() {
        let open = if b[i] == b'!' { i + 1 } else { i };
        if b.get(open) == Some(&b'[') {
            let label = open + 1;
            let close = b[label..]
                .iter()
                .position(|&c| c == b']' || c == b'\n')
                .map_or(b.len(), |p| label + p);
            if b.get(close) == Some(&b']') && b.get(close + 1) == Some(&b'(') {
                let dest = close + 2;
                let end = b[dest..]
                    .iter()
                    .position(|&c| c == b')' || c == b'\n')
                    .map_or(b.len(), |p| dest + p);
                if b.get(end) == Some(&b')') {
                    out.push_str(&t[plain..i]);
                    out.push_str(&t[label..close]);
                    i = end + 1;
                    plain = i;
                    continue;
                }
            }
        }
        i += 1;
    }
    out.push_str(&t[plain..]);
    out
}

/// `(\*\*|__|~~|==)(?=\S)([^\n]*?\S)\1` → `\2`: marks in pairs around text that starts and ends
/// with a non-space (`**b**`, `==h==`); a lone or spaced-out one is text ("2**3", "a == b").
fn replace_pairs(t: &str) -> String {
    let b = t.as_bytes();
    let mut out = String::with_capacity(t.len());
    let mut plain = 0;
    let mut i = 0;
    'scan: while i + 1 < b.len() {
        let c = b[i];
        if matches!(c, b'*' | b'_' | b'~' | b'=') && b[i + 1] == c {
            let inner = i + 2;
            if let Some(first) = char_at(t, inner)
                && !is_pcre_space(first)
            {
                // The lazy group: the first closing pair after at least one character, its last
                // character a non-space, on the same line.
                let mut p = inner;
                while let Some(ch) = char_at(t, p) {
                    if ch == '\n' {
                        break;
                    }
                    let q = p + ch.len_utf8();
                    if !is_pcre_space(ch) && b.get(q) == Some(&c) && b.get(q + 1) == Some(&c) {
                        out.push_str(&t[plain..i]);
                        out.push_str(&t[inner..q]);
                        i = q + 2;
                        plain = i;
                        continue 'scan;
                    }
                    p = q;
                }
            }
        }
        i += char_at(t, i).map_or(1, char::len_utf8);
    }
    out.push_str(&t[plain..]);
    out
}

/// `(?<![\w*\\])([*_])(?=\S)([^*_\n]*?\S)\1(?![\w*])` → `\2`: a single `*` or `_` around a word or
/// words (not inside words: snake_case, 2*3*4 stay).
fn replace_single(t: &str) -> String {
    let b = t.as_bytes();
    let mut out = String::with_capacity(t.len());
    let mut plain = 0;
    let mut i = 0;
    'scan: while i < b.len() {
        let c = b[i];
        if (c == b'*' || c == b'_')
            && !char_before(t, i).is_some_and(|p| is_pcre_word(p) || p == '*' || p == '\\')
        {
            let inner = i + 1;
            if let Some(first) = char_at(t, inner)
                && !is_pcre_space(first)
            {
                // `[^*_\n]*?` then one non-space (which may be `*` or `_`), then the same mark not
                // followed by a word character or `*`.
                let mut p = inner;
                while let Some(ch) = char_at(t, p) {
                    let q = p + ch.len_utf8();
                    if !is_pcre_space(ch)
                        && b.get(q) == Some(&c)
                        && !char_at(t, q + 1).is_some_and(|n| is_pcre_word(n) || n == '*')
                    {
                        out.push_str(&t[plain..i]);
                        out.push_str(&t[inner..q]);
                        i = q + 1;
                        plain = i;
                        continue 'scan;
                    }
                    if matches!(ch, '*' | '_' | '\n') {
                        break;
                    }
                    p = q;
                }
            }
        }
        i += char_at(t, i).map_or(1, char::len_utf8);
    }
    out.push_str(&t[plain..]);
    out
}

/// ``(?<!`)(`+)(?!`)([^\n]*?[^`\n])\1(?!`)`` → `\2`: code spans as their code (used when the text
/// has the placeholders' private-use characters itself).
fn replace_code_spans(t: &str) -> String {
    let b = t.as_bytes();
    let mut out = String::with_capacity(t.len());
    let mut plain = 0;
    let mut i = 0;
    while i < b.len() {
        if b[i] != b'`' {
            i += 1;
            continue;
        }
        // A whole run (a position inside one has a backtick before it).
        let n = backtick_run(t, i);
        let inner = i + n;
        let line_end = b[inner..]
            .iter()
            .position(|&c| c == b'\n')
            .map_or(b.len(), |p| inner + p);
        // The first run of exactly n backticks after at least one character, on the same line.
        let mut j = inner;
        let mut close = None;
        while j < line_end {
            if b[j] == b'`' {
                let m = backtick_run(t, j);
                if m == n && j > inner {
                    close = Some(j);
                    break;
                }
                j += m;
            } else {
                j += 1;
            }
        }
        match close {
            Some(j) => {
                out.push_str(&t[plain..i]);
                out.push_str(&t[inner..j]);
                i = j + n;
                plain = i;
            }
            None => i += n,
        }
    }
    out.push_str(&t[plain..]);
    out
}

/// Inline Markdown as the text it shows: `[[a|b]]` → b, `[[a]]` → a, `[label](url)` and
/// `![alt](url)` → label / alt, emphasis marks in pairs (`**` `__` `~~` `==` around text, single
/// `*` and `_` around words) removed, and so are the tags of a coloured highlight's `<mark>` pair
/// (`highlight`); a code span is its code verbatim (`` `x == 0` `` → x == 0); an encrypted
/// fragment (`encrypted`) is a lock, "🔒", never its ciphertext. Unpaired marks ("2**3",
/// "a == b"), tags, dates and everything else stay. Lines are kept.
pub fn strip_inline_markup(raw_text: &str) -> String {
    // Encrypted fragments (docs/SYNTAX.md §11 "Encrypted text") as the lock a reader sees.
    let replaced;
    let text = if may_contain_encrypted(raw_text) {
        replaced = replace_encrypted_fragments(raw_text, "\u{1F512}");
        replaced.as_str()
    } else {
        raw_text
    };
    // Code spans (a run of backticks up to the next run as long on the same line) are what they
    // show, verbatim: each is one private-use character while the rest is stripped. (A text that
    // has such characters itself keeps its code marks instead.)
    let is_placeholder =
        |c: char| (PLACEHOLDER..PLACEHOLDER + MAX_SPANS as u32).contains(&(c as u32));
    let can_mask = !text.chars().any(is_placeholder);
    let b = text.as_bytes();
    let mut code: Vec<String> = Vec::new();
    let mut t = String::with_capacity(text.len());
    let mut plain = 0;
    let mut i = 0;
    while can_mask && i < b.len() {
        if b[i] != b'`' || code.len() >= MAX_SPANS {
            i += 1;
            continue;
        }
        let n = backtick_run(text, i);
        let mut close = None;
        let mut j = i + n;
        while j < b.len() && b[j] != b'\n' {
            let m = if b[j] == b'`' {
                backtick_run(text, j)
            } else {
                0
            };
            if m == n {
                close = Some(j);
                break;
            }
            j += m.max(1);
        }
        let Some(close) = close else {
            i += n; // no closing run: backticks as written
            continue;
        };
        let mut inner = &text[i + n..close];
        // One space on both sides is padding (`` ` `x` ` ``), unless it is all spaces.
        if inner.len() >= 2
            && inner.starts_with(' ')
            && inner.ends_with(' ')
            && !inner.trim().is_empty()
        {
            inner = &inner[1..inner.len() - 1];
        }
        t.push_str(&text[plain..i]);
        t.push(char::from_u32(PLACEHOLDER + code.len() as u32).unwrap_or('\u{E000}'));
        code.push(inner.to_string());
        i = close + n;
        plain = i;
    }
    t.push_str(&text[plain..]);
    if !can_mask {
        t = replace_code_spans(&t);
    }
    // Coloured highlights: the tags of a `<mark>` pair come off (`highlight`), the last one first
    // so the offsets of the others stay; a lone one is text.
    let marks = find_mark_pairs(&t);
    if !marks.is_empty() {
        let mut tags: Vec<(usize, usize)> = marks
            .iter()
            .flat_map(|p| [(p.open.from, p.open.to), (p.close.from, p.close.to)])
            .collect();
        tags.sort_unstable_by(|a, b| b.cmp(a));
        for (from, to) in tags {
            t.replace_range(from..to, "");
        }
    }
    t = replace_wiki_links(&t);
    t = replace_markdown_links(&t);
    // Nested pairs ("**__b__**") come off one level per pass.
    for _ in 0..4 {
        let next = replace_pairs(&t);
        if next == t {
            break;
        }
        t = next;
    }
    t = replace_single(&t);
    if code.is_empty() {
        return t;
    }
    let mut out = String::with_capacity(t.len());
    for c in t.chars() {
        let k = (c as u32).wrapping_sub(PLACEHOLDER) as usize;
        if (c as u32) >= PLACEHOLDER && k < code.len() {
            out.push_str(&code[k]);
        } else {
            out.push(c);
        }
    }
    out
}

// --- copying blocks ------------------------------------------------------------------------------

/// "\r\n" and "\r" become "\n".
fn lf(text: &str) -> Cow<'_, str> {
    if !text.contains('\r') {
        return Cow::Borrowed(text);
    }
    Cow::Owned(text.replace("\r\n", "\n").replace('\r', "\n"))
}

/// `line` without `cols` visual columns of indentation, appended to `out`. A tab that crosses the
/// edge leaves the rest of its width as spaces; a line with less indentation loses all of it.
fn dedent_line(line: &str, cols: usize, out: &mut String) {
    let b = line.as_bytes();
    let mut col = 0;
    let mut i = 0;
    while i < b.len() && col < cols {
        match b[i] {
            b' ' => {
                col += 1;
                i += 1;
            }
            b'\t' => {
                let next = (col / TAB_WIDTH + 1) * TAB_WIDTH;
                if next > cols {
                    out.extend(std::iter::repeat_n(' ', next - cols));
                    out.push_str(&line[i + 1..]);
                    return;
                }
                col = next;
                i += 1;
            }
            _ => break,
        }
    }
    out.push_str(&line[i..]);
}

/// Lines of `text` (LF) dedented by `cols`, joined by "\n", appended to `out`.
fn dedented(text: &str, cols: usize, out: &mut String) {
    if cols == 0 {
        out.push_str(text);
        return;
    }
    for (k, l) in text.split('\n').enumerate() {
        if k > 0 {
            out.push('\n');
        }
        dedent_line(l, cols, out);
    }
}

/// The subtrees of the top rows in order, nested or invalid tops skipped.
fn top_ranges(doc: &BlockDocument, tops: &[usize]) -> Vec<RowRange> {
    let mut out = Vec::new();
    let mut prev_end = 0;
    for &t in tops {
        if t >= doc.count() || t < prev_end || doc.at(t).kind == BlockKind::Frontmatter {
            continue;
        }
        if let Some(range) = doc.subtree_range(t) {
            prev_end = range.last() + 1;
            out.push(range);
        }
    }
    out
}

/// The separator (line breaks) between block `prev` and block `next`: the blank lines written
/// after `prev`, at least one when the two are not neighbours in the document and would merge.
fn blank_lines_between(doc: &BlockDocument, prev: usize, next: usize) -> usize {
    let trailing = lf(&doc.at(prev).trailing);
    let mut blank = trailing.bytes().filter(|&c| c == b'\n').count();
    if !trailing.is_empty() && !trailing.ends_with('\n') {
        blank += 1;
    }
    if blank == 0 && next != prev + 1 && needs_blank_line(doc.at(prev).kind, doc.at(next).kind) {
        blank = 1;
    }
    blank
}

/// The visual column of a list item's marker (its indentation); 0 for other blocks.
fn marker_column(doc: &BlockDocument, i: usize) -> usize {
    if doc.at(i).kind != BlockKind::ListItem {
        return 0;
    }
    indent_of(doc.block_source(i)).col
}

/// The rows of `rows` (any order; duplicates and invalid rows ignored) that have no ancestor in
/// `rows`, ascending: each stands for its whole subtree. Frontmatter / page-property rows are left
/// out — they are never copied.
pub fn top_rows(doc: &BlockDocument, rows: &[usize]) -> Vec<usize> {
    let mut out: Vec<usize> = rows
        .iter()
        .copied()
        .filter(|&r| r < doc.count() && doc.at(r).kind != BlockKind::Frontmatter)
        .collect();
    out.sort_unstable();
    out.dedup();
    let rows_in: BTreeSet<usize> = out.iter().copied().collect();
    out.retain(|&r| {
        let mut p = doc.parent(r);
        while let Some(q) = p {
            if rows_in.contains(&q) {
                return false;
            }
            p = doc.parent(q);
        }
        true
    });
    out
}

/// The Markdown of the blocks `tops` (top rows, see [`top_rows`]) with their whole subtrees,
/// folded children included:
///   * every block exactly as written — markers, numbering ("3."), task checkboxes and their ✅
///     dates, code fences, tables, `$$` formulas, `^id` and `key:: value` lines, no-break spaces
///     and every other character —, and the blank lines between blocks; none after the last;
///   * each top item re-based to column 0: its subtree loses the item's indentation, measured in
///     visual columns (tabs to tab stops of 4; a tab that crosses the edge leaves the rest of its
///     width as spaces), so mixed tabs and spaces keep their nesting. In a range that rises
///     through levels every top item starts at column 0;
///   * line breaks "\n" (CRLF and CR become LF), never the BOM.
///
/// Tops that are not adjacent in the document are separated as they were, with a blank line when
/// they would merge otherwise (a paragraph after a list item). "" for no tops.
pub fn blocks_markdown(doc: &BlockDocument, tops: &[usize]) -> String {
    let mut out = String::new();
    let mut prev: Option<usize> = None;
    for range in top_ranges(doc, tops) {
        let cols = marker_column(doc, range.first);
        for i in range.first..=range.last() {
            if let Some(p) = prev {
                // Neighbours: the blank lines as written (whitespace on them dedented like the
                // text).
                let between = if i == p + 1 {
                    lf(&doc.at(p).trailing).into_owned()
                } else {
                    String::new()
                };
                if between.is_empty() {
                    out.extend(std::iter::repeat_n('\n', blank_lines_between(doc, p, i)));
                } else {
                    out.push('\n');
                    dedented(
                        between.strip_suffix('\n').unwrap_or(&between),
                        cols,
                        &mut out,
                    );
                }
                out.push('\n');
            }
            dedented(&lf(&doc.closed_source(i)), cols, &mut out);
            prev = Some(i);
        }
    }
    out
}

/// Options of [`blocks_plain_text`].
#[derive(Default)]
pub struct PlainTextOptions<'a> {
    /// Text of the block a `((id))` reference names; "" when unknown (the reference stays).
    pub block_text: Option<&'a dyn Fn(&str) -> String>,
}

impl std::fmt::Debug for PlainTextOptions<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PlainTextOptions")
            .field("block_text", &self.block_text.is_some())
            .finish()
    }
}

/// `!?\(\(([A-Za-z0-9-]+)\)\)` at `i`: the end of the match and the id's range.
fn block_ref_at(b: &[u8], i: usize) -> Option<(usize, usize, usize)> {
    let open = if b[i] == b'!' { i + 1 } else { i };
    if b.get(open) != Some(&b'(') || b.get(open + 1) != Some(&b'(') {
        return None;
    }
    let from = open + 2;
    let mut to = from;
    while to < b.len() && (b[to].is_ascii_alphanumeric() || b[to] == b'-') {
        to += 1;
    }
    if to == from || b.get(to) != Some(&b')') || b.get(to + 1) != Some(&b')') {
        return None;
    }
    Some((to + 2, from, to))
}

/// A line of text with references resolved, its block id dropped and inline markup stripped.
fn plain_line(line: &str, options: &PlainTextOptions<'_>) -> String {
    let mut t = line.to_string();
    if let Some(id) = block_id_at_end(&t) {
        t.replace_range(id.from..id.to, "");
    }
    if t.contains("((") {
        let b = t.as_bytes();
        let mut out = String::with_capacity(t.len());
        let mut plain = 0;
        let mut i = 0;
        while i < b.len() {
            let Some((end, from, to)) = block_ref_at(b, i) else {
                i += 1;
                continue;
            };
            out.push_str(&t[plain..i]);
            let text = options
                .block_text
                .map(|f| f(&t[from..to]))
                .unwrap_or_default();
            if text.is_empty() {
                out.push_str(&t[i..end]);
            } else {
                out.push_str(&strip_inline_markup(&lf(&text)).replace('\n', " "));
            }
            i = end;
            plain = end;
        }
        out.push_str(&t[plain..]);
        t = out;
    }
    strip_inline_markup(&t)
}

/// A property line that only holds the block's id or Logseq bookkeeping.
fn is_id_property_line(line: &str) -> bool {
    match_property_line(line.trim()).is_some_and(|p| {
        p.key.eq_ignore_ascii_case("id") || p.key.eq_ignore_ascii_case("collapsed")
    })
}

/// `^[ ]{0,3}#{1,6}(?:[ \t]+|$)`: the end of an ATX heading's opening marks.
fn atx_marks_end(l: &str) -> Option<usize> {
    let b = l.as_bytes();
    let spaces = b.iter().take_while(|&&c| c == b' ').count();
    if spaces > 3 {
        return None;
    }
    let hashes = b[spaces..].iter().take_while(|&&c| c == b'#').count();
    if hashes == 0 || hashes > 6 {
        return None;
    }
    let mut i = spaces + hashes;
    if i == b.len() {
        return Some(i);
    }
    if b[i] != b' ' && b[i] != b'\t' {
        return None;
    }
    while i < b.len() && (b[i] == b' ' || b[i] == b'\t') {
        i += 1;
    }
    Some(i)
}

/// `[ \t]+#+[ \t]*$` removed: an ATX heading's closing marks.
fn without_closing_marks(l: &str) -> &str {
    let t = l.trim_end_matches([' ', '\t']);
    let before_hashes = t.trim_end_matches('#');
    if before_hashes.len() == t.len() {
        return l;
    }
    let before_blanks = before_hashes.trim_end_matches([' ', '\t']);
    if before_blanks.len() == before_hashes.len() {
        return l;
    }
    before_blanks
}

/// The text lines of a block (its kind and body) as plain text (no indentation, no marker yet).
fn plain_lines(kind: BlockKind, body: &str, options: &PlainTextOptions<'_>) -> Vec<String> {
    let body = lf(body);
    let src: Vec<&str> = body.split('\n').collect();
    let mut out = Vec::new();
    match kind {
        BlockKind::Table | BlockKind::Html => {
            for l in src {
                if standalone_block_id(l).is_empty() && !is_id_property_line(l) {
                    out.push(l.to_string());
                }
            }
            return out;
        }
        BlockKind::Rule => return vec!["———".to_string()],
        BlockKind::Frontmatter => return Vec::new(),
        BlockKind::Quote | BlockKind::Callout => {
            for (k, l) in src.iter().enumerate() {
                let mut rest = *l;
                // Every level of quote markers.
                while let Some(n) = quote_marker_length(rest).filter(|&n| n > 0) {
                    rest = &rest[n..];
                }
                if k == 0
                    && kind == BlockKind::Callout
                    && let Some(h) = match_callout_header(rest)
                {
                    let title = rest[h.title_start..].trim();
                    if !title.is_empty() {
                        out.push(plain_line(title, options));
                    }
                    continue;
                }
                if !standalone_block_id(rest).is_empty() || is_id_property_line(rest) {
                    continue;
                }
                out.push(plain_line(rest, options));
            }
            return out;
        }
        _ => {}
    }
    // Text, headings, list items, code: fences dropped, code verbatim.
    let mut fence = None;
    for (k, &l) in src.iter().enumerate() {
        if let Some(open) = &fence {
            if is_fence_close(l, open) {
                fence = None;
            } else {
                out.push(l.to_string());
            }
            continue;
        }
        if let Some(open) = fence_open(l) {
            fence = Some(open);
            continue;
        }
        if !standalone_block_id(l).is_empty() || is_id_property_line(l) {
            continue;
        }
        let mut l = l;
        if k == 0
            && (kind == BlockKind::Heading || kind == BlockKind::ListItem)
            && let Some(end) = atx_marks_end(l)
        {
            l = without_closing_marks(&l[end..]);
        }
        // A setext heading's underline.
        if k == 1 && kind == BlockKind::Heading && setext_level(l) > 0 {
            continue;
        }
        out.push(plain_line(l, options));
    }
    out
}

/// The blocks `tops` with their subtrees as plain text ("Copy as plain text"): one group of lines
/// per block, two spaces per level below its top item; list items with "• " (numbered ones with
/// their number as written), tasks with ☐ (☑ done, ☒ cancelled); headings and quotes without
/// their markers, a callout's title without its `[!type]`, code without its fences (the code
/// verbatim), tables as written; inline markup reduced to what it shows ([`strip_inline_markup`]),
/// `((id))` references their block's text, block ids (`^id`, `id::`) left out. A blank line where
/// the document has one between two blocks. "" for no tops.
pub fn blocks_plain_text(
    doc: &BlockDocument,
    tops: &[usize],
    options: &PlainTextOptions<'_>,
) -> String {
    let mut out = String::new();
    let mut prev: Option<usize> = None;
    for range in top_ranges(doc, tops) {
        let base_depth = doc.at(range.first).depth;
        for i in range.first..=range.last() {
            let e = doc.at(i);
            if let Some(p) = prev {
                out.push('\n');
                if blank_lines_between(doc, p, i) > 0 {
                    out.push('\n');
                }
            }
            prev = Some(i);
            let indent = " ".repeat(2 * e.depth.saturating_sub(base_depth));
            let mut marker = String::new();
            let mut body = e.body.as_str();
            if e.kind == BlockKind::ListItem {
                let written = e.prefix.trim();
                let ordered = written.chars().next().is_some_and(|c| c.is_ascii_digit());
                let mut checkbox = "";
                if let Some(task) = match_task_marker(&e.body, 0) {
                    checkbox = match task.status {
                        TaskStatus::Done => "☑ ",
                        TaskStatus::Cancelled => "☒ ",
                        _ => "☐ ",
                    };
                    body = &e.body[task.content_start..];
                }
                marker = if ordered {
                    format!("{written} {checkbox}")
                } else if checkbox.is_empty() {
                    "• ".to_string()
                } else {
                    checkbox.to_string()
                };
            }
            let lines = plain_lines(e.kind, body, options);
            if lines.iter().all(String::is_empty) {
                out.push_str(&indent);
                out.push_str(marker.trim()); // an empty item: its bullet only
                continue;
            }
            // (The marker's width in UTF-16 units, as the C++ counts it.)
            let continuation = format!(
                "{indent}{}",
                " ".repeat(brulion_util::strings::utf16_len(&marker))
            );
            for (k, l) in lines.iter().enumerate() {
                if k > 0 {
                    out.push('\n');
                }
                if k == 0 {
                    out.push_str(&indent);
                    out.push_str(&marker);
                } else if !l.is_empty() {
                    out.push_str(&continuation);
                }
                out.push_str(l);
            }
        }
    }
    out
}

/// The block ids of the blocks of `markdown` (in order, without duplicates).
pub fn block_ids_of(markdown: &str) -> Vec<String> {
    let doc = BlockDocument::new(markdown);
    let mut out: Vec<String> = Vec::new();
    for i in 0..doc.count() {
        let id = &doc.at(i).block_id;
        if !id.is_empty() && !out.contains(id) {
            out.push(id.clone());
        }
    }
    out
}

/// `markdown` without the block ids `drop` returns true for — a ` ^id` at the end of a block's
/// line and `id:: …` property lines —, everything else as it was (a paste must not duplicate an id
/// that already resolves elsewhere: `((id))` references are vault-wide). Ids inside code are code,
/// not ids.
pub fn without_block_ids(markdown: &str, drop: &dyn Fn(&str) -> bool) -> String {
    if !markdown.contains('^') && !markdown.contains("::") {
        return markdown.to_string();
    }
    let mut doc = BlockDocument::new(markdown);
    let mut changed = false;
    for i in 0..doc.count() {
        let id = doc.at(i).block_id.clone();
        if id.is_empty() || !drop(&id) {
            continue;
        }
        // The id is near the end of the block: the last line naming it (a code block's lines
        // before its id line are code).
        let mut lines: Vec<String> = doc.at(i).body.split('\n').map(str::to_string).collect();
        for k in (0..lines.len()).rev() {
            let l = &lines[k];
            if standalone_block_id(l) == id {
                lines.remove(k);
                break;
            }
            if let Some(at) = block_id_at_end(l)
                && at.id == id
            {
                lines[k].replace_range(at.from..at.to, "");
                break;
            }
            let trimmed = l.trim();
            if let Some(p) = match_property_line(trimmed)
                && p.key.eq_ignore_ascii_case("id")
                && trimmed[p.value_from..p.value_to] == id
            {
                lines.remove(k);
                break;
            }
        }
        doc.set_body(i, &lines.join("\n"));
        changed = true;
    }
    if changed {
        doc.text()
    } else {
        markdown.to_string()
    }
}
