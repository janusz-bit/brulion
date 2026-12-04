//! Characters as the engine sees them: Vim's character classes, the boundaries the caret steps
//! over (a character with its combining marks, variation selectors and ZWJ sequences), virtual
//! columns. Columns are byte offsets into a line (UTF-8, docs/RUST.md R5).

use unicode_properties::{GeneralCategoryGroup, UnicodeGeneralCategory};

const ZWJ: char = '\u{200D}';

/// A combining mark (general categories Mn, Mc, Me).
pub fn is_mark(c: char) -> bool {
    c.general_category_group() == GeneralCategoryGroup::Mark
}

/// A letter or a digit of any script (general categories L* and N*), as `QChar::isLetterOrNumber`.
pub fn is_letter_or_number(c: char) -> bool {
    matches!(
        c.general_category_group(),
        GeneralCategoryGroup::Letter | GeneralCategoryGroup::Number
    )
}

/// A letter of any script (general categories L*), as `QChar::isLetter`.
pub fn is_letter(c: char) -> bool {
    c.general_category_group() == GeneralCategoryGroup::Letter
}

/// White space as `QChar::isSpace`: tab to carriage return, space, U+0085, U+00A0 and the
/// separators (Zs, Zl, Zp).
pub fn is_space(c: char) -> bool {
    c == ' '
        || ('\t'..='\r').contains(&c)
        || c == '\u{85}'
        || c == '\u{A0}'
        || (c as u32 > 127 && c.general_category_group() == GeneralCategoryGroup::Separator)
}

/// An upper-case letter (general category Lu), as `QChar::isUpper`.
pub fn is_upper(c: char) -> bool {
    use unicode_properties::GeneralCategory;
    c.general_category() == GeneralCategory::UppercaseLetter
}

/// A lower-case letter (general category Ll), as `QChar::isLower`.
pub fn is_lower(c: char) -> bool {
    use unicode_properties::GeneralCategory;
    c.general_category() == GeneralCategory::LowercaseLetter
}

/// The simple lower-case mapping of `c` (itself when its full mapping is more than one character).
pub fn simple_lower(c: char) -> char {
    let mut it = c.to_lowercase();
    match (it.next(), it.next()) {
        (Some(l), None) => l,
        _ => c,
    }
}

/// The simple upper-case mapping of `c` (itself when its full mapping is more than one character).
pub fn simple_upper(c: char) -> char {
    let mut it = c.to_uppercase();
    match (it.next(), it.next()) {
        (Some(u), None) => u,
        _ => c,
    }
}

/// The simple case folding of `c` (as `QChar::toCaseFolded`): ς and σ fold together.
pub fn case_folded(c: char) -> char {
    simple_lower(simple_upper(c))
}

/// Whether `c` belongs to a word — of `w` `b` `e`, `*`, `\<` `\>` and `\w`: a letter or a digit of
/// any language, `_`, a combining mark (a decomposed "ż" is one word) or a character beyond the BMP
/// (an emoji goes with the word it stands in).
pub fn is_word_character(c: char) -> bool {
    c == '_' || is_letter_or_number(c) || is_mark(c) || c as u32 > 0xFFFF
}

/// Vim's character classes: 0 blank, 1 punctuation, 2 a word character (letters of any script,
/// digits, '_').
pub fn char_class(c: char) -> u8 {
    if c == ' ' || c == '\t' || c == '\u{A0}' || is_space(c) {
        0
    } else if is_word_character(c) {
        2
    } else {
        1
    }
}

/// The character starting at byte `i` of `s` (`None` at or past the end; a byte inside a
/// character gives that character).
pub fn char_at(s: &str, i: usize) -> Option<char> {
    if i >= s.len() {
        return None;
    }
    let start = floor_boundary(s, i);
    s[start..].chars().next()
}

/// The character before byte `i` of `s`.
pub fn char_before(s: &str, i: usize) -> Option<char> {
    let i = floor_boundary(s, i.min(s.len()));
    s[..i].chars().next_back()
}

/// `i` moved back to the start of the character it is in.
pub fn floor_boundary(s: &str, i: usize) -> usize {
    let mut i = i.min(s.len());
    while i > 0 && !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

/// `i` moved on to the start of the next character when it is inside one.
pub fn ceil_boundary(s: &str, i: usize) -> usize {
    let mut i = i.min(s.len());
    while i < s.len() && !s.is_char_boundary(i) {
        i += 1;
    }
    i
}

/// The byte after the code point at `i` (the end of `s` at its end).
pub fn next_char_start(s: &str, i: usize) -> usize {
    if i >= s.len() {
        return s.len();
    }
    ceil_boundary(s, i + 1)
}

/// The start of the code point before `i`.
pub fn prev_char_start(s: &str, i: usize) -> usize {
    if i == 0 {
        return 0;
    }
    floor_boundary(s, i.min(s.len()) - 1)
}

fn joins_previous(s: &str, i: usize) -> bool {
    match char_at(s, i) {
        Some(c) => {
            is_mark(c)
                || c == ZWJ
                || ('\u{FE00}'..='\u{FE0F}').contains(&c)
                || char_before(s, i) == Some(ZWJ)
        }
        None => false,
    }
}

/// The next character boundary of `text` after `i` (combining marks, variation selectors and
/// ZWJ sequences belong to the character before them).
pub fn next_boundary(text: &str, i: usize) -> usize {
    let n = text.len();
    if i >= n {
        return n;
    }
    let mut j = next_char_start(text, i);
    while j < n && joins_previous(text, j) {
        j = next_char_start(text, j);
    }
    j
}

/// The previous character boundary of `text` before `i`.
pub fn previous_boundary(text: &str, i: usize) -> usize {
    if i == 0 {
        return 0;
    }
    let mut j = prev_char_start(text, i.min(text.len()));
    while j > 0 && joins_previous(text, j) {
        j = prev_char_start(text, j);
    }
    j
}

/// Walks `s` a character at a time while before `column` (bytes) and `characters`: where it
/// stopped, and how many characters it went over.
fn walk(s: &str, column: usize, characters: usize) -> (usize, usize) {
    let mut i = 0;
    let mut v = 0;
    while i < column && v < characters && i < s.len() {
        v += 1;
        i = next_boundary(s, i);
    }
    (i, v)
}

/// The column of `text` `characters` characters from its start (its end when it is shorter) — the
/// virtual columns of a visual block.
pub fn column_at_characters(text: &str, characters: usize) -> usize {
    walk(text, usize::MAX, characters).0
}

/// The number of characters before `column`.
pub fn characters_before(text: &str, column: usize) -> usize {
    walk(text, column, usize::MAX).1
}

/// The number of characters of `s` (virtual columns).
pub fn chars_of(s: &str) -> usize {
    walk(s, usize::MAX, usize::MAX).1
}

/// The leading blanks of `line`.
pub fn indentation_of(line: &str) -> &str {
    let end = line
        .bytes()
        .position(|b| b != b' ' && b != b'\t')
        .unwrap_or(line.len());
    &line[..end]
}

/// The UTF-16 length of `s[..column]`: the wanted column of j / k is kept in these units, as the
/// C++ engine keeps it, so that it lands on the same characters of a line with other letters.
pub fn units_before(s: &str, column: usize) -> usize {
    let column = floor_boundary(s, column.min(s.len()));
    s[..column].chars().map(char::len_utf16).sum()
}

/// The byte column of `s` at `units` UTF-16 units (the end when shorter; inside a character: its
/// start).
pub fn column_of_units(s: &str, units: usize) -> usize {
    let mut seen = 0;
    for (i, c) in s.char_indices() {
        let next = seen + c.len_utf16();
        if units < next {
            return i;
        }
        seen = next;
    }
    s.len()
}

/// The UTF-16 length of `s`.
pub fn units_of(s: &str) -> usize {
    s.chars().map(char::len_utf16).sum()
}

/// Each letter's case turned round (per character, simple mappings).
pub fn toggled(s: &str) -> String {
    s.chars()
        .map(|c| {
            if is_upper(c) {
                simple_lower(c)
            } else if is_lower(c) {
                simple_upper(c)
            } else {
                c
            }
        })
        .collect()
}

/// Whether `s` holds only blanks (spaces and tabs).
pub fn is_blank_line(s: &str) -> bool {
    s.bytes().all(|b| b == b' ' || b == b'\t')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boundaries() {
        let s = "że\u{301}😀👩\u{200D}💻x";
        // ż(2) e(1) ◌́(2) 😀(4) 👩(4) ZWJ(3) 💻(4) x(1)
        assert_eq!(next_boundary(s, 0), 2);
        assert_eq!(next_boundary(s, 2), 5);
        assert_eq!(next_boundary(s, 5), 9);
        assert_eq!(next_boundary(s, 9), 20);
        assert_eq!(next_boundary(s, 20), 21);
        assert_eq!(previous_boundary(s, 21), 20);
        assert_eq!(previous_boundary(s, 20), 9);
        assert_eq!(previous_boundary(s, 9), 5);
        assert_eq!(previous_boundary(s, 5), 2);
        assert_eq!(previous_boundary(s, 1), 0);
        assert_eq!(chars_of(s), 5);
        assert_eq!(column_at_characters(s, 3), 9);
        assert_eq!(characters_before(s, 9), 3);
    }

    #[test]
    fn classes() {
        assert_eq!(char_class('ż'), 2);
        assert_eq!(char_class('_'), 2);
        assert_eq!(char_class('\u{301}'), 2);
        assert_eq!(char_class('😀'), 2);
        assert_eq!(char_class('.'), 1);
        assert_eq!(char_class('\u{A0}'), 0);
        assert_eq!(char_class('\u{2003}'), 0);
        assert_eq!(toggled("Zażółć ẞß"), "zAŻÓŁĆ ßß");
    }

    #[test]
    fn units() {
        let s = "ż😀a";
        assert_eq!(units_before(s, 2), 1);
        assert_eq!(units_before(s, 6), 3);
        assert_eq!(column_of_units(s, 1), 2);
        assert_eq!(column_of_units(s, 2), 2);
        assert_eq!(column_of_units(s, 3), 6);
        assert_eq!(column_of_units(s, 9), 7);
    }
}
