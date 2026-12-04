//! The `QString` behaviours the module relies on, as Qt 6.12 has them (the differential test
//! `tests/qt_oracle.rs` runs them through the C++ module).

use brulion_util::strings::{cut_length, utf16_len};
use brulion_util::unicode::case_fold_char;

/// ASCII white space, PCRE2's `\s` without Unicode properties (for the patterns).
pub(crate) const S: &str = r"\t\n\x0B\x0C\r ";

/// `QString::trimmed()`: `QChar::isSpace` around (Unicode white space: `str::trim`).
pub(crate) fn trimmed(s: &str) -> &str {
    s.trim()
}

/// `QString::simplified()`.
pub(crate) fn simplified(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// `QString::toLower()`: each character's own lower case, without context.
pub(crate) fn lower(s: &str) -> String {
    s.chars().flat_map(char::to_lowercase).collect()
}

/// `QStringView::compare(…, Qt::CaseInsensitive) == 0`.
pub(crate) fn eq_ci(a: &str, b: &str) -> bool {
    brulion_util::unicode::eq_ignore_case(a, b)
}

/// `startsWith(prefix, Qt::CaseInsensitive)` (simple case folding, character by character).
pub(crate) fn starts_with_ci(s: &str, prefix: &str) -> bool {
    let mut chars = s.chars();
    prefix.chars().all(|p| {
        chars
            .next()
            .is_some_and(|c| case_fold_char(c) == case_fold_char(p))
    })
}

/// `endsWith(suffix, Qt::CaseInsensitive)`.
pub(crate) fn ends_with_ci(s: &str, suffix: &str) -> bool {
    let mut chars = s.chars().rev();
    suffix.chars().rev().all(|p| {
        chars
            .next()
            .is_some_and(|c| case_fold_char(c) == case_fold_char(p))
    })
}

/// `s` without a case-insensitive ".md" at its end.
pub(crate) fn without_md(s: &str) -> &str {
    if ends_with_ci(s, ".md") {
        let mut end = s.len();
        for _ in 0..3 {
            end -= s[..end].chars().next_back().map_or(0, char::len_utf8);
        }
        &s[..end]
    } else {
        s
    }
}

/// `text.left(cutLength(text, max))`: at most `max` UTF-16 units, never half a surrogate pair.
pub(crate) fn cut_at(text: &str, max: usize) -> &str {
    &text[..cut_length(text, max)]
}

pub(crate) fn len16(text: &str) -> usize {
    utf16_len(text)
}

/// `QChar::isSpace` of one character (a character beyond the BMP is two units, never space).
pub(crate) fn is_space(c: char) -> bool {
    c.is_whitespace()
}
