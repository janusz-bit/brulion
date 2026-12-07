//! The words of a line of Markdown worth spell-checking (C++ `spell/spellwords.h`).
//!
//! What a note writes besides prose is never checked: inline code and comments, formulas (`$…$`,
//! `$$…$$`), wiki links, embeds and block references whole, a Markdown link's destination (its
//! text is prose and is checked), bare URLs, `<…>` autolinks and HTML tags, HTML entities, tags,
//! the task and date tokens, block ids, Logseq macros `{{…}}`, footnote markers `[^1]`, keyboard
//! shortcuts and key names ("Ctrl+Shift+N", "Alt+↑", "Ctrl", "Esc", "Strg+J"); at the
//! start of a line a `key::` property name, a task keyword (TODO, DONE, …) and a callout's type.
//!
//! A word is a run of letters (any script, with combining marks) in which an apostrophe (' ’ ʼ)
//! or a hyphen (- ‐ ‑) may join letters. Not checked: runs with a digit or '_', with a '.' or '@'
//! between letters, next to a '/' or '\', single letters, words in capitals and words with a
//! capital after a small letter. A word directly followed by '.' says so (`dot`).

use std::sync::LazyLock;

use brulion_markdown::{
    LinkKind, block_id_at_end, extract_inline, find_math_spans, find_tags, find_tokens,
    markdown_destination, mask_inline_code,
};
use brulion_text::unicode_regex;
use regex::Regex;

use crate::qchar;

/// A word to check: the byte range `[from, to)` of the scanned text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WordSpan {
    pub from: usize,
    pub to: usize,
    /// The word is directly followed by '.' (an abbreviation or the end of a sentence).
    pub dot: bool,
}

impl WordSpan {
    pub fn len(&self) -> usize {
        self.to - self.from
    }

    pub fn is_empty(&self) -> bool {
        self.to == self.from
    }
}

/// `s[from..to]` blanked: every byte but a line break a space (the byte length kept).
fn mask(s: &mut [u8], from: usize, to: usize) {
    let from = from.min(s.len());
    let to = to.clamp(from, s.len());
    for b in &mut s[from..to] {
        if *b != b'\n' {
            *b = b' ';
        }
    }
}

/// Every match of `re` in `text` blanked (the matches of the text as it was).
fn mask_matches(s: &mut [u8], re: &Regex) {
    let text = String::from_utf8(s.to_vec()).expect("masked text stays UTF-8");
    for m in re.find_iter(&text) {
        mask(s, m.start(), m.end());
    }
}

/// Every match of `re` (with look-arounds) in `text` blanked; a search that gives up finds nothing.
fn mask_matches_fancy(s: &mut [u8], re: &fancy_regex::Regex) {
    let text = String::from_utf8(s.to_vec()).expect("masked text stays UTF-8");
    for m in re.find_iter(&text).flatten() {
        mask(s, m.start(), m.end());
    }
}

/// A Markdown link `[text](dest)` / `![alt](dest)` at `[from, to)`: everything but its text
/// masked.
fn mask_markdown_link(s: &mut [u8], text: &str, from: usize, to: usize) {
    let source = &text[from..to];
    let open = if source.starts_with('!') { 2 } else { 1 };
    if let Some(dest) = markdown_destination(source) {
        let paren = dest.from as isize - isize::from(dest.angle) - 1;
        if paren > open as isize {
            let paren = paren as usize;
            let b = source.as_bytes();
            if b[paren] == b'(' && b[paren - 1] == b']' {
                mask(s, from, from + open);
                mask(s, from + paren - 1, to);
                return;
            }
        }
    }
    mask(s, from, to);
}

// PCRE2 without UCP: `\s` and `\d` are ASCII.
static HTML_TAG: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"</?[A-Za-z][A-Za-z0-9-]*(?:[\t\n\x0B\x0C\r ][^<>\n]*)?/?>").unwrap()
});
static ENTITY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"&(?:[A-Za-z][A-Za-z0-9]{1,31}|#[0-9]{1,7}|#[xX][0-9A-Fa-f]{1,6});").unwrap()
});
// Keyboard shortcuts ("Ctrl+Shift+N", "Alt+↑", "Cmd++") and the key names no dictionary has
// ("Ctrl", "Esc", "Strg"): a shortcut named in a sentence is no misspelling. (The C++'s patterns
// with `UseUnicodePropertiesOption`: `\s` is Unicode's.)
static SHORTCUT: LazyLock<fancy_regex::Regex> = LazyLock::new(|| {
    unicode_regex(
        r"(?<![\p{L}\p{N}])(?:Ctrl|Control|Cmd|Command|Alt|AltGr|Shift|Meta|Super|Win|Option|Opt|Fn|Strg|Umschalt)(?:\s?\+\s?(?:\+|[^\s+,;:)\]]+))+",
    )
});
static KEY_NAME: LazyLock<fancy_regex::Regex> = LazyLock::new(|| {
    unicode_regex(r"(?<![\p{L}\p{N}])(?:Ctrl|Cmd|AltGr|Esc|Strg|PgUp|PgDn|Bksp)(?![\p{L}\p{N}])")
});
static MACRO: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\{\{.*?\}\}").unwrap());
static TIMESTAMP: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"<[0-9]{4}-[0-9]{2}-[0-9]{2}[^<>\n]*>").unwrap());
static FOOTNOTE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\[\^[^\]\t\n\x0B\x0C\r ]+\]").unwrap());
// Quote and list markers, a checkbox.
static LEAD: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^[\t\n\x0B\x0C\r ]*(?:>[\t\n\x0B\x0C\r ]?)*[\t\n\x0B\x0C\r ]*(?:(?:[-*+]|[0-9]{1,9}[.)])[\t\n\x0B\x0C\r ]+)?(?:\[[^\]\n]\][\t\n\x0B\x0C\r ]+)?",
    )
    .unwrap()
});
static KEYWORD: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:TODO|DOING|DONE|LATER|NOW|WAITING|CANCELED|CANCELLED|IN-PROGRESS)").unwrap()
});
static CALLOUT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\[![A-Za-z0-9_-]+\][+-]?").unwrap());
static PROPERTY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[A-Za-z0-9_-]+::").unwrap());

fn is_ascii_space(b: u8) -> bool {
    matches!(b, b'\t' | b'\n' | 0x0B | 0x0C | b'\r' | b' ')
}

/// The syntax of `text` replaced by spaces (the same byte length): what is left is prose.
fn prose(text: &str, line_start: bool) -> String {
    let masked = mask_inline_code(text);
    let mut s = masked.clone().into_bytes();
    for span in find_math_spans(&masked) {
        mask(&mut s, span.from, span.to);
    }
    let current = String::from_utf8(s.clone()).expect("UTF-8");
    for link in &extract_inline(&current, 0, 0).links {
        // A Markdown link or picture (`[text](…)`, `![alt](…)`): its text is prose.
        let source = &current[link.from..link.to];
        let bracket = source.starts_with('[') || source.starts_with("![");
        if matches!(link.kind, LinkKind::Markdown | LinkKind::Embed)
            && bracket
            && !source.starts_with("[[")
            && !source.starts_with("![[")
        {
            mask_markdown_link(&mut s, &current, link.from, link.to);
        } else {
            mask(&mut s, link.from, link.to);
        }
    }
    let current = String::from_utf8(s.clone()).expect("UTF-8");
    for tag in find_tags(&current) {
        mask(&mut s, tag.from, tag.to);
    }
    let current = String::from_utf8(s.clone()).expect("UTF-8");
    for token in find_tokens(&current) {
        mask(&mut s, token.from, token.to);
    }
    let current = String::from_utf8(s.clone()).expect("UTF-8");
    if let Some(id) = block_id_at_end(&current) {
        mask(&mut s, id.from, id.to);
    }

    // HTML tags and entities, Logseq macros and timestamps, footnote markers.
    for re in [&*HTML_TAG, &*ENTITY, &*MACRO, &*TIMESTAMP, &*FOOTNOTE] {
        mask_matches(&mut s, re);
    }
    // Keyboard shortcuts and key names.
    for re in [&*SHORTCUT, &*KEY_NAME] {
        mask_matches_fancy(&mut s, re);
    }

    if line_start {
        let current = String::from_utf8(s.clone()).expect("UTF-8");
        let lead = LEAD.find(&current).map_or(0, |m| m.end());
        let rest = &current[lead..];
        let keyword = KEYWORD.find(rest).map(|m| m.end()).filter(|&end| {
            // (?=\s|$)
            rest.as_bytes().get(end).is_none_or(|&b| is_ascii_space(b))
        });
        let found = keyword
            .or_else(|| CALLOUT.find(rest).map(|m| m.end()))
            .or_else(|| PROPERTY.find(rest).map(|m| m.end()));
        if let Some(length) = found {
            mask(&mut s, lead, lead + length);
        }
    }
    String::from_utf8(s).expect("UTF-8")
}

fn is_letter_or_mark(c: char) -> bool {
    qchar::is_letter(c) || qchar::is_mark(c)
}

/// A character a word is made of: a letter, a mark or a digit (a digit makes a run that is not
/// checked).
fn is_core(c: char) -> bool {
    is_letter_or_mark(c) || qchar::is_number(c)
}

fn is_apostrophe(c: char) -> bool {
    matches!(c, '\'' | '\u{2019}' | '\u{02BC}')
}

fn is_hyphen(c: char) -> bool {
    matches!(c, '-' | '\u{2010}' | '\u{2011}')
}

/// May join two runs of word characters into one run.
fn is_joiner(c: char) -> bool {
    is_apostrophe(c) || is_hyphen(c) || matches!(c, '\u{00AD}' | '.' | '@' | '_')
}

/// A path, a LaTeX command or a mention next to the run.
fn is_adjacent_syntax(b: u8) -> bool {
    matches!(b, b'/' | b'\\' | b'@')
}

/// Whether the run is a word to check.
fn checkable(run: &str) -> bool {
    let (mut letters, mut upper, mut lower) = (0, 0, 0);
    let mut previous_lower = false;
    for c in run.chars() {
        if qchar::is_number(c) || matches!(c, '_' | '.' | '@') {
            return false;
        }
        if is_joiner(c) {
            previous_lower = false;
            continue;
        }
        if !qchar::is_letter(c) {
            continue; // a combining mark
        }
        letters += 1;
        if qchar::is_upper(c) || qchar::is_title_case(c) {
            upper += 1;
            if previous_lower {
                return false; // iPhone, QtQuick
            }
            previous_lower = false;
        } else if qchar::is_lower(c) {
            lower += 1;
            previous_lower = true;
        } else {
            previous_lower = false;
        }
    }
    letters >= 2 && !(upper >= 2 && lower == 0)
}

/// The words of `text` worth checking, in order. `text` is one line of a note (or one inline
/// paragraph: line breaks separate words); `line_start`: it begins a line, so a property name, a
/// task keyword, a callout type or a list marker at its start is syntax.
pub fn find_words(text: &str, line_start: bool) -> Vec<WordSpan> {
    let mut words = Vec::new();
    if text.is_empty() {
        return words;
    }
    let s = prose(text, line_start);
    let b = s.as_bytes();
    let n = s.len();
    let char_at = |i: usize| s[i..].chars().next().expect("a character");
    let mut i = 0;
    while i < n {
        let c = char_at(i);
        let from = i;
        i += c.len_utf8();
        if !is_core(c) {
            continue;
        }
        while i < n {
            let next = char_at(i);
            if is_core(next) {
                i += next.len_utf8();
                continue;
            }
            let after_joiner = i + next.len_utf8();
            if is_joiner(next) && after_joiner < n && is_core(char_at(after_joiner)) {
                i = after_joiner + char_at(after_joiner).len_utf8();
                continue;
            }
            break;
        }
        let to = i;
        if (from > 0 && is_adjacent_syntax(b[from - 1])) || (to < n && is_adjacent_syntax(b[to])) {
            continue;
        }
        if !checkable(&s[from..to]) {
            continue;
        }
        words.push(WordSpan {
            from,
            to,
            dot: to < n && b[to] == b'.',
        });
    }
    words
}

/// The word of [`find_words`] that contains `position` or ends right at it (the caret after a
/// word), else nothing.
pub fn word_at(text: &str, position: usize, line_start: bool) -> Option<WordSpan> {
    for w in find_words(text, line_start) {
        if w.from > position {
            break;
        }
        if position <= w.to {
            return Some(w);
        }
    }
    None
}

/// The word as backends get it: NFC, ’ and ʼ as ', ‐ and ‑ as -, soft hyphens (U+00AD) dropped.
pub fn normalized_word(word: &str) -> String {
    let mut w = String::with_capacity(word.len());
    for c in word.chars() {
        match c {
            '\u{00AD}' => {}
            '\u{2019}' | '\u{02BC}' => w.push('\''),
            '\u{2010}' | '\u{2011}' => w.push('-'),
            c => w.push(c),
        }
    }
    brulion_util::unicode::nfc(&w).into_owned()
}

/// The text a backend is asked about for `span` of `text`: the word, normalised; "np." with its
/// dot when `span.dot`. "" for a span outside the text.
pub fn checked_text(text: &str, span: &WordSpan) -> String {
    if span.from >= span.to {
        return String::new();
    }
    let Some(word) = text.get(span.from..span.to) else {
        return String::new();
    };
    let mut w = normalized_word(word);
    if span.dot {
        w.push('.');
    }
    w
}

/// The parts of a hyphenated word ("biało-czerwony" → ["biało", "czerwony"]; also ‐ and ‑);
/// empty for a word without a hyphen.
pub fn hyphen_parts(word: &str) -> Vec<String> {
    let w = normalized_word(word);
    if !w.contains('-') {
        return Vec::new();
    }
    w.split('-')
        .filter(|p| !p.is_empty())
        .map(str::to_owned)
        .collect()
}
