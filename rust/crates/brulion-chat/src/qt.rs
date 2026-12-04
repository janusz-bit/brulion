//! The module's names for `QString` behaviours it uses often, as Qt 6.12 has them (the differential
//! test `tests/qt_oracle.rs` runs them through the C++ module). The shared ones — `simplified()`,
//! the case-insensitive comparisons, `toLower()` — are `brulion-qt`'s and `brulion-util`'s.

use brulion_util::strings::{cut_length, utf16_len};

/// ASCII white space, PCRE2's `\s` without Unicode properties (for the patterns).
pub(crate) const S: &str = r"\t\n\x0B\x0C\r ";

/// `QString::trimmed()`: `QChar::isSpace` around (Unicode white space: `str::trim`).
pub(crate) fn trimmed(s: &str) -> &str {
    s.trim()
}

/// `s` without a case-insensitive ".md" at its end.
pub(crate) fn without_md(s: &str) -> &str {
    brulion_qt::strip_suffix_ignoring_case(s, ".md").unwrap_or(s)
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
