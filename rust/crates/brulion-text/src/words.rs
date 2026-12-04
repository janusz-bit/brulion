//! Words: Unicode-aware word characters and boundaries, and the pattern builders.

use brulion_util::unicode::{case_fold_char, is_letter_or_number, is_mark};

/// A character that belongs to a word: any Unicode letter (ąćęłńóśźż too), number, combining
/// mark, or '_'.
pub fn is_word_char(c: char) -> bool {
    c == '_' || is_letter_or_number(c) || is_mark(c)
}

/// True when `start..end` of `s` is a whole word: no word character right before `start` or at
/// `end`. False for a range outside `s` or not on character boundaries.
pub fn is_whole_word(s: &str, start: usize, end: usize) -> bool {
    if start > end || end > s.len() || !s.is_char_boundary(start) || !s.is_char_boundary(end) {
        return false;
    }
    if s[..start].chars().next_back().is_some_and(is_word_char) {
        return false;
    }
    !s[end..].chars().next().is_some_and(is_word_char)
}

/// The end of `needle` matched at `at` of `haystack`, or None: exactly, or with both sides in
/// simple case folding (Qt's `Qt::CaseInsensitive`: `QChar::toCaseFolded` per character).
fn match_at(haystack: &str, at: usize, needle: &str, case_sensitive: bool) -> Option<usize> {
    if case_sensitive {
        return haystack[at..]
            .starts_with(needle)
            .then(|| at + needle.len());
    }
    let mut rest = haystack[at..].char_indices();
    for n in needle.chars() {
        let (_, h) = rest.next()?;
        if case_fold_char(h) != case_fold_char(n) {
            return None;
        }
    }
    Some(rest.next().map_or(haystack.len(), |(i, _)| at + i))
}

/// The first whole-word occurrence of `needle` in `haystack` at or after byte `from`: its
/// range, or None. An empty needle never matches. Case-insensitive matching folds each
/// character simply (as Qt does), so the match may be longer or shorter in bytes than `needle`
/// ("ſ" for "s").
pub fn find_whole_word(
    haystack: &str,
    needle: &str,
    from: usize,
    case_sensitive: bool,
) -> Option<std::ops::Range<usize>> {
    if needle.is_empty() || from > haystack.len() {
        return None;
    }
    let mut at = from;
    while at <= haystack.len() {
        if haystack.is_char_boundary(at)
            && let Some(end) = match_at(haystack, at, needle, case_sensitive)
            && is_whole_word(haystack, at, end)
        {
            return Some(at..end);
        }
        at += 1;
    }
    None
}

/// The start of [`find_whole_word`]'s match (`QString`'s `indexOfWholeWord`).
pub fn index_of_whole_word(
    haystack: &str,
    needle: &str,
    from: usize,
    case_sensitive: bool,
) -> Option<usize> {
    find_whole_word(haystack, needle, from, case_sensitive).map(|r| r.start)
}

/// A look-behind asserting that no word character (see [`is_word_char`]) precedes the position:
/// `(?<![\p{L}\p{N}\p{M}_])`.
pub fn word_start_assertion() -> &'static str {
    r"(?<![\p{L}\p{N}\p{M}_])"
}

/// A look-ahead asserting that no word character follows the position.
pub fn word_end_assertion() -> &'static str {
    r"(?![\p{L}\p{N}\p{M}_])"
}

/// `literal` escaped and wrapped in word assertions: a Unicode-safe `\bliteral\b`.
pub fn whole_word_pattern(literal: &str) -> String {
    format!(
        "{}{}{}",
        word_start_assertion(),
        fancy_regex::escape(literal),
        word_end_assertion()
    )
}

/// Compares as `QString`'s `operator<`: by UTF-16 code units.
pub(crate) fn utf16_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    a.encode_utf16().cmp(b.encode_utf16())
}

/// Length in UTF-16 units (`QString::size`).
pub(crate) fn utf16_len(s: &str) -> usize {
    s.chars().map(char::len_utf16).sum()
}

/// A regex alternation of escaped `words`, longest first (in UTF-16 units, as the C++ sorts),
/// then by code units, so that a prefix never shadows a longer word; duplicates and empty words
/// are dropped. {"a", "ab"} → "ab|a".
pub fn regex_alternation<S: AsRef<str>>(words: &[S]) -> String {
    let mut alternatives: Vec<&str> = words
        .iter()
        .map(AsRef::as_ref)
        .filter(|w| !w.is_empty())
        .collect();
    alternatives.sort_by(|a, b| {
        utf16_len(b)
            .cmp(&utf16_len(a))
            .then_with(|| utf16_cmp(a, b))
    });
    alternatives.dedup();
    alternatives
        .iter()
        .map(|w| fancy_regex::escape(w))
        .collect::<Vec<_>>()
        .join("|")
}

/// A regex with Unicode `\s`, `\w`, `\b`, `\d` (the C++'s `QRegularExpression` with
/// `UseUnicodePropertiesOption`), look-arounds and back-references: [`fancy_regex`].
///
/// fancy-regex counts the steps of its backtracking machine over a whole search (every start
/// position), and gives up after a million by default — a pattern starting with a look-behind
/// gives up on a note of some tens of thousands of characters. The limit is raised to a billion
/// steps here: the patterns are kept linear (as the C++'s are under PCRE2), so the limit only
/// guards against a mistake.
///
/// # Panics
///
/// On an invalid pattern — a programming error (the C++ asserts), caught by the tests of every
/// pattern.
pub fn unicode_regex(pattern: &str) -> fancy_regex::Regex {
    fancy_regex::RegexBuilder::new(pattern)
        .backtrack_limit(BACKTRACK_LIMIT)
        .build()
        .unwrap_or_else(|e| panic!("brulion_text::unicode_regex: {e}: {pattern}"))
}

/// The backtracking steps a [`unicode_regex`] may take over one search.
pub const BACKTRACK_LIMIT: usize = 1_000_000_000;
