//! `QString` behaviours this module needs, in UTF-8 with Qt's UTF-16 lengths.

use brulion_util::strings::{cut_length, utf16_len};
use brulion_util::unicode::is_space;

/// `QString::trimmed()`.
pub(crate) fn trimmed(s: &str) -> &str {
    s.trim_matches(is_space)
}

/// `QString::left(n)` in UTF-16 units.
pub(crate) fn left(s: &str, n: usize) -> &str {
    &s[..cut_length(s, n)]
}

/// `text` cut to `max` characters (UTF-16 units), an ellipsis after it.
pub(crate) fn capped(text: &str, max: usize) -> String {
    if utf16_len(text) > max {
        format!("{}…", left(text, max))
    } else {
        text.to_owned()
    }
}

/// The end of `text`, at most `max` UTF-16 units, an ellipsis before it.
pub(crate) fn tail(text: &str, max: usize) -> String {
    let size = utf16_len(text);
    if size <= max {
        return text.to_owned();
    }
    // (A cut inside a surrogate pair moves on to the character after it.)
    let from = size - max;
    let mut units = 0;
    for (byte, c) in text.char_indices() {
        if units >= from {
            return format!("…{}", &text[byte..]);
        }
        units += c.len_utf16();
    }
    "…".to_owned()
}

/// `QChar::toUpper()` of the first character (simple case mapping: a character whose upper case
/// is several stays).
pub(crate) fn upper_first(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(c) => {
            let mut upper = c.to_uppercase();
            let first = match (upper.next(), upper.next()) {
                (Some(u), None) => u,
                _ => c,
            };
            let mut out = String::with_capacity(s.len());
            out.push(first);
            out.push_str(chars.as_str());
            out
        }
        None => String::new(),
    }
}

/// The end of `text`, at most `max` UTF-16 units, no ellipsis (a cut inside a surrogate pair moves
/// on to the character after it).
pub(crate) fn tail_plain(text: &str, max: usize) -> String {
    let size = utf16_len(text);
    if size <= max {
        return text.to_owned();
    }
    let from = size - max;
    let mut units = 0;
    for (byte, c) in text.char_indices() {
        if units >= from {
            return text[byte..].to_owned();
        }
        units += c.len_utf16();
    }
    String::new()
}
