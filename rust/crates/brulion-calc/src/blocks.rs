//! Small Markdown line helpers of the calc module (`calc/blocks_p.h`): fences, list markers,
//! indentation — self-contained so calc does not depend on the markdown module.

use brulion_util::unicode::to_lower;

/// An opening code fence: "```calc", "~~~", "- ```calc" (a Logseq list item).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FenceOpen {
    /// '`' or '~'.
    pub marker: char,
    /// The number of fence characters (≥ 3).
    pub length: usize,
    /// The bytes before the fence (indentation and list marker).
    pub indent: usize,
    /// The first word of the info string, lower case.
    pub lang: String,
}

/// The length of a list marker ("-", "*", "+", "12.", "3)") at the start of `s`, 0 when none.
fn marker_length(s: &str, max_digits: usize) -> usize {
    let b = s.as_bytes();
    match b.first() {
        None => 0,
        Some(b'-' | b'*' | b'+') => 1,
        Some(_) => {
            let digits = b.iter().take_while(|c| c.is_ascii_digit()).count();
            if digits == 0 || digits > max_digits || digits >= b.len() {
                return 0;
            }
            if b[digits] == b'.' || b[digits] == b')' {
                digits + 1
            } else {
                0
            }
        }
    }
}

/// The first byte from `i` on that is not white space.
fn skip_spaces(line: &str, i: usize) -> usize {
    i + (line[i..].len() - line[i..].trim_start().len())
}

/// `^\s*((?:[-*+]|\d+[.)])\s+)?(`{3,}|~{3,})(.*)$`; a backtick fence whose info string contains
/// '`' is not a fence.
pub(crate) fn parse_fence_open(line: &str) -> Option<FenceOpen> {
    let mut i = skip_spaces(line, 0);
    // An optional list marker followed by white space.
    let marker = marker_length(&line[i..], 1000);
    if marker > 0 && line[i + marker..].starts_with(char::is_whitespace) {
        i = skip_spaces(line, i + marker);
    }
    let fence_char = line[i..].chars().next().filter(|&c| c == '`' || c == '~')?;
    let run = line[i..]
        .bytes()
        .take_while(|&b| b == fence_char as u8)
        .count();
    if run < 3 {
        return None;
    }
    let info = line[i + run..].trim();
    if fence_char == '`' && info.contains('`') {
        return None;
    }
    let word = info.split(char::is_whitespace).next().unwrap_or("");
    Some(FenceOpen {
        marker: fence_char,
        length: run,
        indent: i,
        lang: to_lower(word),
    })
}

/// A line closing `open`: only fence characters of the same kind, at least as many.
pub(crate) fn is_fence_close(line: &str, open: &FenceOpen) -> bool {
    let t = line.trim();
    t.len() >= open.length && t.len() >= 3 && t.chars().all(|c| c == open.marker)
}

/// The length of a list-item prefix `[ \t]*(?:[-*+]|\d{1,9}[.)])[ \t]+` followed by content.
pub(crate) fn list_item_prefix_length(line: &str) -> Option<usize> {
    let indent = leading_whitespace(line).len();
    let marker = marker_length(&line[indent..], 9);
    if marker == 0 {
        return None;
    }
    let gap = leading_whitespace(&line[indent + marker..]).len();
    let end = indent + marker + gap;
    if gap == 0 || end >= line.len() || line[end..].starts_with(char::is_whitespace) {
        return None;
    }
    Some(end)
}

/// The column width of leading white space (tabs advance to the next multiple of 4).
pub(crate) fn column_width(prefix: &str) -> usize {
    prefix
        .chars()
        .fold(0, |w, c| if c == '\t' { w + 4 - (w % 4) } else { w + 1 })
}

/// The leading spaces and tabs of a line.
pub(crate) fn leading_whitespace(line: &str) -> &str {
    let n = line
        .bytes()
        .take_while(|&b| b == b' ' || b == b'\t')
        .count();
    &line[..n]
}

/// The line without up to `n` leading spaces and tabs (bytes; they are one byte each).
pub(crate) fn dedent(line: &str, n: usize) -> &str {
    &line[n.min(leading_whitespace(line).len())..]
}
