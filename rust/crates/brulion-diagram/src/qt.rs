//! The `QChar` behaviours the module's output depends on, as Qt 6.12 has them (checked against
//! the Qt oracle, `rust/tools/qt-oracle`); the `QString` ones it shares with the other ports —
//! `toLower()`, `simplified()`, `toInt()`, `toDouble()`, `number()`, UTF-16 lengths — are
//! `brulion-qt`'s and `brulion-util`'s.
//!
//! `QChar` tests look at one UTF-16 unit: a character above U+FFFF is two surrogates there, never
//! a letter, digit or space. Lengths that limit text (`MaxLabelLength`, `MaxSourceBytes`) count
//! UTF-16 units.

use unicode_general_category::{GeneralCategory as G, get_general_category};

/// `QChar::isLetterOrNumber()` of the character's UTF-16 unit.
pub(crate) fn is_letter_or_number(c: char) -> bool {
    u32::from(c) <= 0xffff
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
        )
}

/// `QChar::isDigit()`: a decimal digit of any script (in the BMP).
pub(crate) fn is_digit(c: char) -> bool {
    u32::from(c) <= 0xffff && get_general_category(c) == G::DecimalNumber
}

/// `QChar::isSpace()`: `\t` … `\r`, U+0085, U+00A0 and the separators Zs, Zl, Zp.
pub(crate) fn is_space(c: char) -> bool {
    c.is_whitespace()
}

/// `QChar::category(c) == QChar::Mark_NonSpacing` of a whole character.
pub(crate) fn is_nonspacing_mark(c: char) -> bool {
    get_general_category(c) == G::NonspacingMark
}

/// The same of the character's UTF-16 unit (a surrogate is none).
pub(crate) fn unit_is_nonspacing_mark(c: char) -> bool {
    u32::from(c) <= 0xffff && is_nonspacing_mark(c)
}

/// The first `n` UTF-16 units of `text` and "…" (a surrogate pair is never split).
pub(crate) fn cut_to(text: &str, n: usize) -> String {
    let mut out = text[..brulion_util::strings::cut_length(text, n)].to_owned();
    out.push('…');
    out
}

/// `QString::toInt()` without `ok`: 0 for anything that is no number.
pub(crate) fn to_int_or_zero(s: &str) -> i32 {
    brulion_qt::string_to_i32(s).unwrap_or(0)
}
