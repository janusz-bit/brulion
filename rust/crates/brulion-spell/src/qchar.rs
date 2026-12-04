//! `QChar`'s classes of a code point (Qt 6.12's `qchar.h`): by general category, ASCII first.

use unicode_general_category::{GeneralCategory as G, get_general_category};

pub(crate) fn is_letter(c: char) -> bool {
    c.is_ascii_alphabetic()
        || (!c.is_ascii()
            && matches!(
                get_general_category(c),
                G::UppercaseLetter
                    | G::LowercaseLetter
                    | G::TitlecaseLetter
                    | G::ModifierLetter
                    | G::OtherLetter
            ))
}

pub(crate) fn is_number(c: char) -> bool {
    c.is_ascii_digit()
        || (!c.is_ascii()
            && matches!(
                get_general_category(c),
                G::DecimalNumber | G::LetterNumber | G::OtherNumber
            ))
}

pub(crate) fn is_mark(c: char) -> bool {
    matches!(
        get_general_category(c),
        G::NonspacingMark | G::SpacingMark | G::EnclosingMark
    )
}

pub(crate) fn is_lower(c: char) -> bool {
    c.is_ascii_lowercase() || (!c.is_ascii() && get_general_category(c) == G::LowercaseLetter)
}

pub(crate) fn is_upper(c: char) -> bool {
    c.is_ascii_uppercase() || (!c.is_ascii() && get_general_category(c) == G::UppercaseLetter)
}

pub(crate) fn is_title_case(c: char) -> bool {
    !c.is_ascii() && get_general_category(c) == G::TitlecaseLetter
}

/// `QChar::isLower()` of one UTF-16 unit: a character above U+FFFF (two surrogates) is none.
pub(crate) fn unit_is_lower(c: char) -> bool {
    c.len_utf16() == 1 && is_lower(c)
}

/// `QChar::isUpper()` of one UTF-16 unit.
pub(crate) fn unit_is_upper(c: char) -> bool {
    c.len_utf16() == 1 && is_upper(c)
}

/// `QChar::isLetter()` of one UTF-16 unit.
pub(crate) fn unit_is_letter(c: char) -> bool {
    c.len_utf16() == 1 && is_letter(c)
}
