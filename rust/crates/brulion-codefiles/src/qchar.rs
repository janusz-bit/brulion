//! `QChar`'s tests of one UTF-16 unit (a surrogate is no letter, digit or space), and the
//! conversions between the crate's byte offsets (R5) and the UTF-16 units its lexers and
//! matchers walk, as the C++ does.

use unicode_properties::{GeneralCategory, GeneralCategoryGroup, UnicodeGeneralCategory};

pub(crate) fn ch(u: u16) -> Option<char> {
    char::from_u32(u32::from(u))
}

pub(crate) fn group(u: u16) -> Option<GeneralCategoryGroup> {
    ch(u).map(|c| c.general_category_group())
}

pub(crate) fn is_letter(u: u16) -> bool {
    if u < 0x80 {
        return (u as u8).is_ascii_alphabetic();
    }
    group(u) == Some(GeneralCategoryGroup::Letter)
}

pub(crate) fn is_digit(u: u16) -> bool {
    if u < 0x80 {
        return (u as u8).is_ascii_digit();
    }
    ch(u).is_some_and(|c| c.general_category() == GeneralCategory::DecimalNumber)
}

pub(crate) fn is_number(u: u16) -> bool {
    if u < 0x80 {
        return (u as u8).is_ascii_digit();
    }
    group(u) == Some(GeneralCategoryGroup::Number)
}

pub(crate) fn is_letter_or_number(u: u16) -> bool {
    is_letter(u) || is_number(u)
}

pub(crate) fn is_mark(u: u16) -> bool {
    u >= 0x80 && group(u) == Some(GeneralCategoryGroup::Mark)
}

pub(crate) fn is_lower(u: u16) -> bool {
    if u < 0x80 {
        return (u as u8).is_ascii_lowercase();
    }
    ch(u).is_some_and(|c| c.general_category() == GeneralCategory::LowercaseLetter)
}

pub(crate) fn is_upper(u: u16) -> bool {
    if u < 0x80 {
        return (u as u8).is_ascii_uppercase();
    }
    ch(u).is_some_and(|c| c.general_category() == GeneralCategory::UppercaseLetter)
}

/// `QChar::isSpace`: tab to carriage return, space, U+0085, U+00A0 and the separators.
pub(crate) fn is_space(u: u16) -> bool {
    u == 0x20
        || (0x09..=0x0d).contains(&u)
        || (u > 127
            && (u == 0x85 || u == 0xa0 || group(u) == Some(GeneralCategoryGroup::Separator)))
}

/// `QChar::toLower` of one unit (a surrogate as it is).
pub(crate) fn to_lower(u: u16) -> u16 {
    match ch(u) {
        Some(c) => {
            let l = brulion_util::unicode::to_lower_char(c);
            if u32::from(l) <= 0xFFFF {
                l as u32 as u16
            } else {
                u
            }
        }
        None => u,
    }
}

pub(crate) fn is_high_surrogate(u: u16) -> bool {
    (0xD800..0xDC00).contains(&u)
}

pub(crate) fn is_low_surrogate(u: u16) -> bool {
    (0xDC00..0xE000).contains(&u)
}

pub(crate) fn units(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

pub(crate) fn text(u: &[u16]) -> String {
    String::from_utf16_lossy(u)
}

/// A UTF-16 position of `s` as a byte offset (inside a surrogate pair: its character's start).
pub(crate) fn byte_at(s: &str, utf16: usize) -> usize {
    brulion_text_offsets::utf8_offset(s, utf16)
}

/// A byte offset of `s` as a UTF-16 position.
pub(crate) fn unit_at(s: &str, byte: usize) -> usize {
    brulion_text_offsets::utf16_offset(s, byte)
}

pub(crate) fn is_ascii_unit(u: u16, set: &str) -> bool {
    u < 0x80 && set.as_bytes().contains(&(u as u8))
}

pub(crate) fn starts_at(line: &[u16], i: usize, what: &[u16]) -> bool {
    !what.is_empty() && i + what.len() <= line.len() && &line[i..i + what.len()] == what
}

/// `QStringView::indexOf(what, from)`.
pub(crate) fn index_of(line: &[u16], what: &[u16], from: usize) -> Option<usize> {
    if what.is_empty() || what.len() > line.len() {
        return None;
    }
    (from..=line.len() - what.len()).find(|&i| &line[i..i + what.len()] == what)
}

pub(crate) fn index_of_unit(line: &[u16], what: u16, from: usize) -> Option<usize> {
    line.get(from..)?
        .iter()
        .position(|&c| c == what)
        .map(|p| from + p)
}

/// `QChar::isLetter` of a character (one beyond the BMP: never, as a surrogate is none).
pub(crate) fn is_letter_char(c: char) -> bool {
    u16::try_from(u32::from(c)).is_ok_and(is_letter)
}

/// `QString::fromUtf8()`: a leading byte order mark dropped, one U+FFFD per bad byte.
pub(crate) fn from_utf8(bytes: &[u8]) -> String {
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    let mut out = String::with_capacity(bytes.len());
    for chunk in bytes.utf8_chunks() {
        out.push_str(chunk.valid());
        out.extend(std::iter::repeat_n('\u{fffd}', chunk.invalid().len()));
    }
    out
}
