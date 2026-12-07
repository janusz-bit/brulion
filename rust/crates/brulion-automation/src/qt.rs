//! The few `QString` calls the module makes that have no shared home: `trimmed()`, and a text cut
//! to a number of UTF-16 units (`left`, `brulion_qt`'s).

/// `QString::trimmed()`: the same set as `str::trim` (Unicode White_Space is `QChar::isSpace`).
pub(crate) fn trimmed(s: &str) -> &str {
    s.trim_matches(brulion_util::unicode::is_space)
}

/// `QString::left(n)`: its first `n` UTF-16 units (never half of a surrogate pair).
pub(crate) fn left(s: &str, n: usize) -> &str {
    brulion_qt::left(s, n)
}

/// The text's length in UTF-16 units (`QString::size()`).
pub(crate) fn size(s: &str) -> usize {
    brulion_util::strings::utf16_len(s)
}

/// `QString::section(sep, 0, 0)`: the text before the first separator (all of it without one).
pub(crate) fn first_section(s: &str, sep: char) -> &str {
    s.split(sep).next().unwrap_or("")
}
