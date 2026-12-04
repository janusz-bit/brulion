//! Word and character counts and the reading time of a note or a selection — the port of the C++
//! core module `stats` (`src/core/stats`; docs/UI.md "Statistics and focus mode"). Pure: text in,
//! numbers out, any thread.
//!
//! What is counted is the text a reader sees ([`readable_text`]):
//!   * Markdown syntax goes: heading marks, list markers, task checkboxes and Logseq task
//!     keywords, quote marks and a callout's `[!type]`, emphasis, code span backticks, table
//!     pipes and their separator rows, rules, escapes; a link counts as its label; a bare address
//!     is one word;
//!   * left out: the YAML frontmatter (whole pages only), block properties, block ids, task and
//!     reminder tokens with their dates, embeds and pictures, block references, footnote marks,
//!     comments (also over several lines), HTML tags, whole fenced code blocks and display
//!     formulas.
//!
//! A word is a run of characters between whitespace that holds at least one letter or digit: a
//! dash standing alone, an emoji or punctuation is none. A no-break space separates words except
//! between digits, where it groups thousands. Characters are user-perceived characters (grapheme
//! clusters) of that text without its line breaks; `characters_no_spaces` leaves whitespace out
//! too.
//!
//! # Where it matches Qt on purpose
//!
//! * Characters are classed as `QChar` classes them by general category (`isLetterOrNumber`,
//!   `isDigit`, `isSpace` — the same set as Rust's white space); where the C++ looks at one
//!   UTF-16 unit (the digit after a grouping space, a cluster that is all white space) a
//!   character above U+FFFF is neither.
//! * The patterns were PCRE2's without Unicode properties (`\s` ASCII); the rule's backreference
//!   is matched by hand; `QString::replace` with `\1` is `regex`'s `$1`.
//!
//! # Differences from the C++
//!
//! * Text is UTF-8: a lone surrogate cannot reach Rust.
//! * Grapheme clusters are UAX #29's (`unicode-segmentation`). Found while porting, not copied:
//!   Qt 6.12's `QTextBoundaryFinder::Grapheme` cuts an emoji in two next to a Devanagari
//!   consonant, a CR LF there, and a flag after an emoji (see `brulion-qr`), so the C++ counts
//!   more characters in such text; the oracle's texts leave out Devanagari and flags.
//! * Counts are `usize`.

#![forbid(unsafe_code)]

use std::sync::LazyLock;

use brulion_markdown::{
    find_frontmatter, match_property_line, standalone_block_id, strip_inline_markup, strip_tokens,
};
use regex::Regex;
use unicode_general_category::{GeneralCategory as G, get_general_category};
use unicode_segmentation::UnicodeSegmentation;

/// Reading speed for [`reading_minutes`]: words per minute.
pub const WORDS_PER_MINUTE: usize = 200;

/// The counts of a text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TextStats {
    pub words: usize,
    pub characters: usize,
    pub characters_no_spaces: usize,
    /// [`reading_minutes`] of the words.
    pub reading_minutes: usize,
}

/// How a text is counted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CountOptions {
    /// A whole note: its frontmatter is left out. Off for a selection or a block's text (a `---`
    /// line there is a rule, not frontmatter).
    pub page: bool,
}

impl Default for CountOptions {
    fn default() -> Self {
        Self { page: true }
    }
}

fn is_blank(c: char) -> bool {
    c == ' ' || c == '\t'
}

fn trimmed_left(s: &str) -> &str {
    s.trim_start_matches(is_blank)
}

/// The line without its indentation and quote marks (`> > text` -> "text").
fn without_containers(mut s: &str) -> &str {
    loop {
        s = trimmed_left(s);
        match s.strip_prefix('>') {
            None => return s,
            Some(rest) => s = rest.strip_prefix(' ').unwrap_or(rest),
        }
    }
}

/// A list marker at the start (`- `, `* `, `+ `, `1. `, `12) `; also alone on the line): its
/// length with the blanks after it, else 0.
fn list_marker_length(s: &str) -> usize {
    let b = s.as_bytes();
    let mut i;
    if matches!(b.first(), Some(b'-' | b'*' | b'+')) {
        i = 1;
    } else {
        i = b.iter().take(9).take_while(|c| c.is_ascii_digit()).count();
        if i == 0 || i >= b.len() || (b[i] != b'.' && b[i] != b')') {
            return 0;
        }
        i += 1;
    }
    if i < b.len() && b[i] != b' ' && b[i] != b'\t' {
        return 0;
    }
    while i < b.len() && (b[i] == b' ' || b[i] == b'\t') {
        i += 1;
    }
    i
}

#[derive(Clone, Copy)]
struct Fence {
    ch: u8,
    length: usize,
}

/// A code fence opening at the start of `s` (three or more backticks or tildes; a backtick
/// fence's info string has no backtick).
fn fence_opening(s: &str) -> Option<Fence> {
    let b = s.as_bytes();
    let ch = *b.first().filter(|&&c| c == b'`' || c == b'~')?;
    let n = b.iter().take_while(|&&c| c == ch).count();
    if n < 3 || (ch == b'`' && s[n..].contains('`')) {
        return None;
    }
    Some(Fence { ch, length: n })
}

/// `s` closes `fence`: as many of its characters or more, then only blanks.
fn closes_fence(s: &str, fence: Fence) -> bool {
    let n = s.bytes().take_while(|&c| c == fence.ch).count();
    n >= fence.length && s[n..].chars().all(is_blank)
}

/// `line` without its comments (`%%…%%`, `<!-- … -->`); `in_percent` / `in_html` carry an open
/// one over to the next line.
fn without_comments(line: &str, in_percent: &mut bool, in_html: &mut bool) -> String {
    let mut out = String::new();
    let mut i = 0;
    while i <= line.len() {
        if *in_percent || *in_html {
            let marker = if *in_percent { "%%" } else { "-->" };
            match line[i..].find(marker) {
                None => return out,
                Some(end) => {
                    i += end + marker.len();
                    *in_percent = false;
                    *in_html = false;
                    continue;
                }
            }
        }
        let percent = line[i..].find("%%").map(|p| p + i);
        let html = line[i..].find("<!--").map(|p| p + i);
        let (at, is_percent) = match (percent, html) {
            (None, None) => {
                out.push_str(&line[i..]);
                break;
            }
            (Some(p), None) => (p, true),
            (None, Some(h)) => (h, false),
            (Some(p), Some(h)) => {
                if p < h {
                    (p, true)
                } else {
                    (h, false)
                }
            }
        };
        out.push_str(&line[i..at]);
        if is_percent {
            *in_percent = true;
            i = at + 2;
        } else {
            *in_html = true;
            i = at + 4;
        }
    }
    out
}

/// A table row's cells joined by spaces (`| a | b |` -> "a b"); `\|` stays a character.
fn table_cells(row: &str) -> String {
    let mut out = String::new();
    let mut cell = String::new();
    let flush = |cell: &mut String, out: &mut String| {
        let t = cell.trim();
        if !t.is_empty() {
            if !out.is_empty() {
                out.push(' ');
            }
            out.push_str(t);
        }
        cell.clear();
    };
    let mut chars = row.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' && chars.peek() == Some(&'|') {
            cell.push('|');
            chars.next();
        } else if c == '|' {
            flush(&mut cell, &mut out);
        } else {
            cell.push(c);
        }
    }
    flush(&mut cell, &mut out);
    out
}

/// `^([-*_])(?:[ \t]*\1){2,}[ \t]*$`: a thematic break.
fn is_rule(s: &str) -> bool {
    let b = s.as_bytes();
    let Some(&first) = b.first().filter(|&&c| matches!(c, b'-' | b'*' | b'_')) else {
        return false;
    };
    let mut count = 0;
    for &c in &b[1..] {
        if c == first {
            count += 1;
        } else if c != b' ' && c != b'\t' {
            return false;
        }
    }
    count >= 2
}

// PCRE2 without UCP: `\s` is ASCII.
static TABLE_SEPARATOR: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\|?(?:[ \t]*:?-+:?[ \t]*\|)+(?:[ \t]*:?-+:?[ \t]*)?$").unwrap());
static CALLOUT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\[![A-Za-z0-9_-]+\][+-]?[ \t]*").unwrap());
static CHECKBOX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\[[^\]]\](?:[ \t]+|$)").unwrap());
static KEYWORD: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:TODO|LATER|NOW|DOING|DONE|WAITING|CANCELED|CANCELLED)(?:[ \t]+|$)").unwrap()
});
static HEADING: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^#{1,6}(?:[ \t]+|$)").unwrap());
static EMBEDS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"!\[\[[^\]\n]*\]\]|!\[[^\]\n]*\]\([^)\n]*\)").unwrap());
static REFS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\(\([A-Za-z0-9-]+\)\)|\[\^[^\]\t\n\x0B\x0C\r ]+\]:?").unwrap());
static AUTOLINK: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"<((?:[A-Za-z][A-Za-z0-9+.-]*:|www\.)[^>\t\n\x0B\x0C\r ]+)>").unwrap()
});
static HTML: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"</?[A-Za-z][A-Za-z0-9-]*(?:[\t\n\x0B\x0C\r ][^>\n]*)?/?>").unwrap()
});
static ESCAPE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\\([!-/:-@\[-`{-~])").unwrap());

/// The visible part of one line outside code and formulas (block syntax removed), "" for a line
/// with nothing to read. Inline markup is left for the whole text.
fn line_text(line: &str) -> String {
    let mut s = without_containers(line);
    if s.is_empty() || is_rule(s) || TABLE_SEPARATOR.is_match(s) {
        return String::new();
    }
    if s.chars().all(|c| c == '=' || is_blank(c)) {
        return String::new(); // a setext heading's underline
    }
    if s.starts_with('|') {
        return table_cells(s);
    }
    if let Some(m) = CALLOUT.find(s) {
        s = &s[m.end()..];
    }
    let marker = list_marker_length(s);
    let list_item = marker > 0;
    s = &s[marker..];
    if match_property_line(s).is_some() || !standalone_block_id(s).is_empty() {
        return String::new();
    }
    if list_item {
        if let Some(m) = CHECKBOX.find(s) {
            s = &s[m.end()..];
        }
        if let Some(m) = KEYWORD.find(s) {
            s = &s[m.end()..];
        }
    }
    if let Some(m) = HEADING.find(s) {
        s = &s[m.end()..];
    }
    s.to_owned()
}

/// Inline markup and tokens of the joined lines reduced to their text (line by line).
fn inline_text(lines: &str) -> String {
    let t = strip_tokens(lines);
    let t = EMBEDS.replace_all(&t, "");
    let t = REFS.replace_all(&t, "");
    let t = AUTOLINK.replace_all(&t, "$1");
    let t = HTML.replace_all(&t, "");
    let t = strip_inline_markup(&t);
    ESCAPE.replace_all(&t, "$1").into_owned()
}

fn is_word_space(c: char) -> bool {
    c.is_whitespace() || c == '\u{200B}' // (a zero-width space separates too)
}

/// No-break and thin spaces: between digits they group thousands.
fn is_grouping_space(c: char) -> bool {
    matches!(c, '\u{00A0}' | '\u{202F}' | '\u{2007}' | '\u{2009}')
}

/// `QChar::isDigit` of a code point: a decimal digit.
fn is_digit(c: char) -> bool {
    c.is_ascii_digit() || (!c.is_ascii() && get_general_category(c) == G::DecimalNumber)
}

/// `QChar::isLetterOrNumber` of a code point.
fn is_letter_or_number(c: char) -> bool {
    c.is_ascii_alphanumeric()
        || (!c.is_ascii()
            && matches!(
                get_general_category(c),
                G::UppercaseLetter
                    | G::LowercaseLetter
                    | G::TitlecaseLetter
                    | G::ModifierLetter
                    | G::OtherLetter
                    | G::DecimalNumber
                    | G::LetterNumber
                    | G::OtherNumber
            ))
}

/// Minutes to read `words` at [`WORDS_PER_MINUTE`], rounded to the nearest minute but at least
/// 1 for any text (0 for none).
pub fn reading_minutes(words: usize) -> usize {
    if words == 0 {
        return 0;
    }
    ((words + WORDS_PER_MINUTE / 2) / WORDS_PER_MINUTE).max(1)
}

/// Words of plain text (the rule above; no Markdown handling).
pub fn count_words(text: &str) -> usize {
    // A word counts at its first letter or digit.
    let mut words = 0;
    let mut counted = false;
    let mut previous: Option<char> = None;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        let mut separator = is_word_space(c);
        if separator
            && is_grouping_space(c)
            && previous.is_some_and(is_digit)
            // (`QChar::isDigit` of the next UTF-16 unit: a character above U+FFFF is none.)
            && chars.peek().is_some_and(|&n| n.len_utf16() == 1 && is_digit(n))
        {
            separator = false;
        }
        if separator {
            counted = false;
        } else if !counted && is_letter_or_number(c) {
            words += 1;
            counted = true;
        }
        previous = Some(c);
    }
    words
}

/// Counts of plain text as it is (no Markdown handling; line breaks are not characters).
pub fn count_plain_text(text: &str) -> TextStats {
    let mut stats = TextStats {
        words: count_words(text),
        ..TextStats::default()
    };
    for g in text.graphemes(true) {
        if matches!(g, "\n" | "\r\n" | "\r") {
            continue;
        }
        stats.characters += 1;
        // (`QChar::isSpace` of each UTF-16 unit: a character above U+FFFF is none.)
        if !g.chars().all(|c| c.len_utf16() == 1 && c.is_whitespace()) {
            stats.characters_no_spaces += 1;
        }
    }
    stats.reading_minutes = reading_minutes(stats.words);
    stats
}

/// The text of Markdown `markdown` that is counted: one line per line with visible text (empty
/// lines dropped), "\n" between them. Exposed for tests and diagnostics.
pub fn readable_text(markdown: &str, options: &CountOptions) -> String {
    let mut start = if markdown.starts_with('\u{feff}') {
        '\u{feff}'.len_utf8()
    } else {
        0
    };
    if options.page
        && let Some(fm) = find_frontmatter(markdown)
    {
        start = fm.body_start;
    }
    let mut lines = String::new();
    let mut fence: Option<Fence> = None;
    let (mut in_math, mut in_percent, mut in_html) = (false, false, false);
    for raw in markdown[start..].split('\n') {
        let raw = raw.strip_suffix('\r').unwrap_or(raw);
        let inner = without_containers(raw);
        if let Some(f) = fence {
            if closes_fence(inner, f) {
                fence = None;
            }
            continue;
        }
        if in_math {
            if inner.trim() == "$$" {
                in_math = false;
            }
            continue;
        }
        let visible = without_comments(raw, &mut in_percent, &mut in_html);
        let mut body = without_containers(&visible);
        // A fence or a formula may also be a list item's text.
        body = &body[list_marker_length(body)..];
        if let Some(opening) = fence_opening(body) {
            fence = Some(opening);
            continue;
        }
        let trimmed = body.trim();
        if trimmed == "$$" {
            in_math = true;
            continue;
        }
        if trimmed.len() >= 4 && trimmed.starts_with("$$") && trimmed.ends_with("$$") {
            continue; // a display formula on one line
        }
        let text = line_text(&visible);
        if text.trim().is_empty() {
            continue;
        }
        if !lines.is_empty() {
            lines.push('\n');
        }
        lines.push_str(&text);
    }
    // Inline markup over every line at once, then the lines with nothing left in them go.
    let stripped = inline_text(&lines);
    let mut out = String::with_capacity(stripped.len());
    for line in stripped.split('\n') {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if !out.is_empty() {
            out.push('\n');
        }
        // Spaces and tabs in a row are one space, as the note shows them.
        for c in line.chars() {
            if !is_blank(c) {
                out.push(c);
            } else if !out.ends_with(' ') {
                out.push(' ');
            }
        }
    }
    out
}

/// [`count_plain_text`] of [`readable_text`].
pub fn count_markdown(markdown: &str, options: &CountOptions) -> TextStats {
    count_plain_text(&readable_text(markdown, options))
}
