//! Folding: case- and diacritic-insensitive keys, with maps back into the original text.

use brulion_util::unicode::is_mark;
use unicode_normalization::char::decompose_canonical;

/// Appends `c` without diacritics: ł/Ł → l/L (they have no decomposition), the canonical
/// decomposition, combining marks dropped.
fn push_without_diacritics(c: char, out: &mut String) {
    let c = match c {
        'ł' => 'l',
        'Ł' => 'L',
        _ => c,
    };
    decompose_canonical(c, |d| {
        if !is_mark(d) {
            out.push(d);
        }
    });
}

/// Folds one character: lower-cased first (Qt's full mapping: İ → i + U+0307) when `lower`.
#[inline]
fn push_folded(c: char, lower: bool, out: &mut String) {
    if c.is_ascii() {
        out.push(if lower { c.to_ascii_lowercase() } else { c });
    } else if lower {
        for l in c.to_lowercase() {
            push_without_diacritics(l, out);
        }
    } else {
        push_without_diacritics(c, out);
    }
}

// Folding works one character at a time: NFD decomposes every character on its own and then
// only reorders combining marks, which folding drops (the tests check the equivalence with the
// whole-text fold on every code point and on random text).
fn fold(s: &str, lower: bool) -> String {
    if s.is_ascii() {
        return if lower {
            s.to_ascii_lowercase()
        } else {
            s.to_string()
        };
    }
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        push_folded(c, lower, &mut out);
    }
    out
}

/// Diacritics removed, case kept: canonical decomposition (NFD), combining marks dropped, and
/// the letters without a decomposition ł/Ł mapped to l/L. "Zażółć Łódź" → "Zazolc Lodz".
pub fn fold_diacritics(s: &str) -> String {
    fold(s, false)
}

/// Search / comparison key: lower case (Qt's mapping, per character), then [`fold_diacritics`].
/// "ŚRODĘ" → "srode".
pub fn fold_key(s: &str) -> String {
    fold(s, true)
}

/// Folded text with a map back to the original string.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FoldedText {
    pub text: String,
    /// `map[i]` = byte offset in the original of the character that produced byte `i` of
    /// `text`; `map[text.len()]` = the original's length, so ranges map with `map[start]` and
    /// `map[end]`.
    pub map: Vec<usize>,
}

impl FoldedText {
    /// The original offset of a folded offset (clamped to `0 ..= text.len()`).
    pub fn to_original(&self, folded_offset: usize) -> usize {
        match self.map.len() {
            0 => 0,
            n => self.map[folded_offset.min(n - 1)],
        }
    }

    /// The original range of a folded range.
    pub fn original_range(&self, folded: std::ops::Range<usize>) -> std::ops::Range<usize> {
        self.to_original(folded.start)..self.to_original(folded.end)
    }
}

fn fold_with_map(s: &str, lower: bool) -> FoldedText {
    let mut text = String::with_capacity(s.len());
    let mut map = Vec::with_capacity(s.len() + 1);
    for (i, c) in s.char_indices() {
        let before = text.len();
        push_folded(c, lower, &mut text);
        map.resize(text.len(), i);
        debug_assert!(map.len() >= before);
    }
    map.push(s.len());
    FoldedText { text, map }
}

/// [`fold_key`] keeping an offset map, one character at a time (combining marks fold to nothing
/// and so belong to the character before them). `result.text == fold_key(s)`.
pub fn fold_key_with_map(s: &str) -> FoldedText {
    fold_with_map(s, true)
}

/// The same for [`fold_diacritics`]: `result.text == fold_diacritics(s)`.
pub fn fold_diacritics_with_map(s: &str) -> FoldedText {
    fold_with_map(s, false)
}
