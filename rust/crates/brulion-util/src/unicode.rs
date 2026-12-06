//! Unicode: NFC that stays linear in the length of its text (`util/unicode.h`), and the
//! character classes and case mappings of Qt's `QChar` and `QString` that Brulion's parsers
//! depend on, so the Rust crates give the C++ results.
//!
//! | Qt | here | note |
//! |---|---|---|
//! | `QChar::isLetter` | [`is_letter`] | general category L* (not Rust's `is_alphabetic`, the Alphabetic property) |
//! | `QChar::isNumber` | [`is_number`] | N* (as Rust's `is_numeric`) |
//! | `QChar::isLetterOrNumber` | [`is_letter_or_number`] | |
//! | `QChar::isMark` | [`is_mark`] | M* |
//! | `QChar::isPunct` | [`is_punct`] | P* |
//! | `QChar::isSpace` | [`is_space`] | Z*, `\t`–`\r`, U+0085: the White_Space property, as Rust's `is_whitespace` |
//! | `QString::toLower` | [`to_lower`] | full mapping per character (İ → i̇), **no** final-sigma rule (Rust's `str::to_lowercase` has one) |
//! | `QString::toUpper` | [`to_upper`] | full mapping (ß → SS) |
//! | `QString::toCaseFolded` | [`case_fold`] | **simple** case folding (ß and ﬆ stay; ſ → s): checked against Qt 6.12 |
//! | `QString::normalized(NormalizationForm_C)` | [`nfc`] | linear; a letter with more than [`MAX_MARKS`] marks stays as written |

use std::borrow::Cow;

use crate::strings::utf16_len;
use unicode_normalization::char::canonical_combining_class;
use unicode_normalization::{IsNormalized, UnicodeNormalization, is_nfc_quick};
use unicode_properties::{GeneralCategory, GeneralCategoryGroup, UnicodeGeneralCategory};

/// A letter with more combining marks than this — no writing system makes one (Unicode's
/// stream-safe limit is 30) — is not normalised by [`nfc`]: it stays as written. Counted in
/// UTF-16 units, as the C++ counts it (the letter and its marks together).
pub const MAX_MARKS: usize = 64;

/// A letter (general category L*): `QChar::isLetter`.
pub fn is_letter(c: char) -> bool {
    if c.is_ascii() {
        return c.is_ascii_alphabetic();
    }
    c.general_category_group() == GeneralCategoryGroup::Letter
}

/// A number (N*): `QChar::isNumber`.
pub fn is_number(c: char) -> bool {
    if c.is_ascii() {
        return c.is_ascii_digit();
    }
    c.general_category_group() == GeneralCategoryGroup::Number
}

/// A letter or a number: `QChar::isLetterOrNumber`.
pub fn is_letter_or_number(c: char) -> bool {
    if c.is_ascii() {
        return c.is_ascii_alphanumeric();
    }
    matches!(
        c.general_category_group(),
        GeneralCategoryGroup::Letter | GeneralCategoryGroup::Number
    )
}

/// A decimal digit (Nd): `QChar::isDigit`.
pub fn is_digit(c: char) -> bool {
    if c.is_ascii() {
        return c.is_ascii_digit();
    }
    c.general_category() == GeneralCategory::DecimalNumber
}

/// `a` and `b` are equal, letter case aside (`QString::compare(…, Qt::CaseInsensitive) == 0`:
/// simple case folding of every character).
pub fn eq_ignore_case(a: &str, b: &str) -> bool {
    a.chars()
        .map(case_fold_char)
        .eq(b.chars().map(case_fold_char))
}

/// A combining mark (M*): `QChar::isMark`.
pub fn is_mark(c: char) -> bool {
    !c.is_ascii() && c.general_category_group() == GeneralCategoryGroup::Mark
}

/// Punctuation (P*): `QChar::isPunct`.
pub fn is_punct(c: char) -> bool {
    if c.is_ascii() {
        // (ASCII punctuation minus the symbols $ + < = > ^ ` | ~, which are S*.)
        return c.is_ascii_punctuation()
            && !matches!(c, '$' | '+' | '<' | '=' | '>' | '^' | '`' | '|' | '~');
    }
    c.general_category_group() == GeneralCategoryGroup::Punctuation
}

/// White space: `QChar::isSpace` (the separators Z*, `\t` … `\r`, U+0085), the same set as
/// Unicode's White_Space property and Rust's `char::is_whitespace`.
pub fn is_space(c: char) -> bool {
    c.is_whitespace()
}

/// A symbol of category So ("Symbol, other": most emoji, ⏰, 📅): `QChar::Symbol_Other`.
pub fn is_symbol_other(c: char) -> bool {
    !c.is_ascii() && c.general_category() == GeneralCategory::OtherSymbol
}

/// `QString::toLower`: each character's full lower-case mapping (İ → "i̇"), without the
/// final-sigma rule (Σ is always σ).
pub fn to_lower(s: &str) -> String {
    if s.is_ascii() {
        return s.to_ascii_lowercase();
    }
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        out.extend(c.to_lowercase());
    }
    out
}

/// `QString::toUpper`: each character's full upper-case mapping (ß → "SS").
pub fn to_upper(s: &str) -> String {
    if s.is_ascii() {
        return s.to_ascii_uppercase();
    }
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        out.extend(c.to_uppercase());
    }
    out
}

/// One character's simple lower-case mapping (`QChar::toLower` of a code point): İ → i, where
/// the full mapping ([`to_lower`]) gives "i̇".
pub fn to_lower_char(c: char) -> char {
    if c.is_ascii() {
        return c.to_ascii_lowercase();
    }
    if c == '\u{0130}' {
        return 'i';
    }
    let mut lower = c.to_lowercase();
    match (lower.next(), lower.next()) {
        (Some(one), None) => one,
        _ => c,
    }
}

/// One character's simple upper-case mapping (`QChar::toUpper` of a code point): a character
/// whose upper case is more than one character (ß) stays as it is.
pub fn to_upper_char(c: char) -> char {
    if c.is_ascii() {
        return c.to_ascii_uppercase();
    }
    let mut upper = c.to_uppercase();
    match (upper.next(), upper.next()) {
        (Some(one), None) => one,
        _ => c,
    }
}

/// One character's simple case folding (CaseFolding.txt, status C and S), as
/// `QChar::toCaseFolded` gives it: one character for one (ß stays ß, ſ becomes s).
pub fn case_fold_char(c: char) -> char {
    if c.is_ascii() {
        return c.to_ascii_lowercase();
    }
    match c {
        '\u{00B5}' => '\u{03BC}',
        '\u{017F}' => 's',
        '\u{0345}' | '\u{1FBE}' => '\u{03B9}',
        '\u{03C2}' => '\u{03C3}',
        '\u{03D0}' => '\u{03B2}',
        '\u{03D1}' => '\u{03B8}',
        '\u{03D5}' => '\u{03C6}',
        '\u{03D6}' => '\u{03C0}',
        '\u{03F0}' => '\u{03BA}',
        '\u{03F1}' => '\u{03C1}',
        '\u{03F5}' => '\u{03B5}',
        '\u{1E9B}' => '\u{1E61}',
        '\u{1C80}' => '\u{0432}',
        '\u{1C81}' => '\u{0434}',
        '\u{1C82}' => '\u{043E}',
        '\u{1C83}' => '\u{0441}',
        '\u{1C84}' | '\u{1C85}' => '\u{0442}',
        '\u{1C86}' => '\u{044A}',
        '\u{1C87}' => '\u{0463}',
        '\u{1C88}' => '\u{A64B}',
        // Cherokee folds to its capital letters (which stay: their lower case is no folding).
        '\u{13A0}'..='\u{13F5}' => c,
        '\u{13F8}'..='\u{13FD}' => char::from_u32(c as u32 - 8).unwrap_or(c),
        '\u{AB70}'..='\u{ABBF}' => char::from_u32(c as u32 - 0xAB70 + 0x13A0).unwrap_or(c),
        _ => {
            let mut lower = c.to_lowercase();
            match (lower.next(), lower.next()) {
                (Some(one), None) => one,
                // (İ: a full mapping only; simple folding keeps it.)
                _ => c,
            }
        }
    }
}

/// `QString::toCaseFolded`: simple case folding of every character.
pub fn case_fold(s: &str) -> String {
    s.chars().map(case_fold_char).collect()
}

/// Can a piece start with `c`: no composition, decomposition or reordering reaches from the text
/// before it across it. Marks combine with what stands before them (also the vowel signs with
/// combining class 0 that some scripts compose), and so do Hangul's vowels and finals.
fn starts_piece(c: char) -> bool {
    let u = c as u32;
    if u < 0x300 {
        return true; // (no mark below the combining diacritics)
    }
    if (0x1161..=0x1175).contains(&u) || (0x11A8..=0x11C2).contains(&u) {
        return false;
    }
    canonical_combining_class(c) == 0 && !is_mark(c)
}

/// NFC of `text`, as `QString::normalized(NormalizationForm_C)` gives it, in time linear in the
/// text's length — except that a letter written with more than [`MAX_MARKS`] marks keeps them
/// as written (Qt would sort them, in quadratic time: a tag of 16 000 marks took 4 s).
///
/// The text is split into pieces that end where no composition reaches across (before a
/// character that is neither a mark nor a Hangul vowel or final consonant); a piece longer than
/// `MAX_MARKS` UTF-16 units stays as it is, the rest is normalised. ASCII and text that is
/// already NFC come back borrowed.
pub fn nfc(text: &str) -> Cow<'_, str> {
    if text.is_ascii() || is_nfc_quick(text.chars()) == IsNormalized::Yes {
        return Cow::Borrowed(text);
    }
    // Short enough for any piece of it: normalised at once (every name, tag and key but the odd one).
    if utf16_len(text) <= MAX_MARKS {
        return Cow::Owned(text.nfc().collect());
    }
    let mut out = String::with_capacity(text.len());
    let mut chunk_start = 0; // the pieces not normalised yet begin here
    let mut piece_start = 0;
    let mut piece_units = 0; // UTF-16 units of the piece so far
    for (i, c) in text.char_indices() {
        if i > piece_start && starts_piece(c) {
            if piece_units > MAX_MARKS {
                out.extend(text[chunk_start..piece_start].nfc());
                out.push_str(&text[piece_start..i]);
                chunk_start = i;
            }
            piece_start = i;
            piece_units = 0;
        }
        piece_units += c.len_utf16();
    }
    if piece_units > MAX_MARKS {
        out.extend(text[chunk_start..piece_start].nfc());
        out.push_str(&text[piece_start..]);
        chunk_start = text.len();
    }
    out.extend(text[chunk_start..].nfc());
    Cow::Owned(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classes_as_qchar() {
        for c in ['a', 'Z', 'ą', 'ł', 'Ż', 'ж', 'ß', '中'] {
            assert!(is_letter(c), "{c}");
            assert!(is_letter_or_number(c));
        }
        for c in ['7', '²', 'Ⅻ', '٣'] {
            assert!(is_number(c), "{c}");
            assert!(!is_letter(c));
        }
        // (Rust's is_alphabetic says yes to these: the Alphabetic property, not category L.)
        assert!(!is_letter('Ⅻ'));
        assert!(!is_letter('\u{0345}'));
        assert!(is_mark('\u{0301}') && is_mark('\u{0328}') && is_mark('\u{FE0F}'));
        assert!(!is_mark('a'));
        for c in [
            '.', ',', '!', '-', '(', ')', '"', '\'', '–', '—', '„', '”', '«', '…', '#', '%', '_',
        ] {
            assert!(is_punct(c), "{c}");
        }
        for c in ['$', '+', '<', '=', '>', '^', '`', '|', '~', '€', 'a', ' '] {
            assert!(!is_punct(c), "{c}");
        }
        for c in [
            ' ', '\t', '\n', '\r', '\u{0B}', '\u{0C}', '\u{85}', '\u{A0}', '\u{2007}', '\u{202F}',
            '\u{3000}', '\u{2028}',
        ] {
            assert!(is_space(c), "{:x}", c as u32);
        }
        assert!(!is_space('\u{200B}') && !is_space('a'));
        assert!(is_symbol_other('⏰') && is_symbol_other('\u{1F501}') && !is_symbol_other('a'));
    }

    #[test]
    fn case_as_qstring() {
        // Pinned against Qt 6.12: no final sigma, full mapping of İ, full upper case of ß.
        assert_eq!(to_lower("ΣΑΣ"), "σασ");
        assert_eq!(to_lower("İstanbul"), "i\u{307}stanbul");
        assert_eq!(to_lower("ŻÓŁW Łódź"), "żółw łódź");
        assert_eq!(to_upper("ß"), "SS");
        assert_eq!(to_upper("żółw"), "ŻÓŁW");
        assert_eq!(case_fold("ß"), "ß");
        assert_eq!(case_fold("ﬆ"), "ﬆ");
        assert_eq!(case_fold("ſ"), "s");
        assert_eq!(case_fold("\u{212A}"), "k"); // the Kelvin sign
        assert_eq!(case_fold("İ"), "İ");
        assert_eq!(case_fold("ς"), "σ");
        assert_eq!(case_fold("ŻÓŁW"), "żółw");
        assert_eq!(case_fold("\u{13F8}\u{AB70}"), "\u{13F0}\u{13A0}");
        // (Checked against Qt 6.12: Ꭰ and ꭰ compare equal ignoring case, both fold to Ꭰ.)
        assert_eq!(case_fold("\u{13A0}\u{13F5}"), "\u{13A0}\u{13F5}");
        assert!(eq_ignore_case("\u{13A0}", "\u{AB70}"));
    }

    #[test]
    fn nfc_borrows_what_is_normalised() {
        assert!(matches!(nfc("Projekty/Dom.md"), Cow::Borrowed(_)));
        assert!(matches!(nfc("Zażółć gęślą jaźń"), Cow::Borrowed(_)));
        assert_eq!(nfc("Z\u{307}o\u{301}\u{142}w"), "Żółw");
    }
}
