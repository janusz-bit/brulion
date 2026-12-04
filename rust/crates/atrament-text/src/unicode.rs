//! Character properties for segmentation and layout (`text/unicode.cpp`). The general category
//! comes from the Unicode Character Database (`unicode-general-category`), the script from
//! HarfRust's own tables (the data shaping uses); what neither has — grapheme break classes,
//! Extended_Pictographic, line break classes — is derived from them plus small hand-written
//! tables, each marked where it approximates Unicode's data (docs/ATRAMENT.md D8).

pub use harfrust::Script;
pub use unicode_general_category::GeneralCategory;

use unicode_general_category::get_general_category;

pub fn general_category(c: char) -> GeneralCategory {
    get_general_category(c)
}

pub fn script(c: char) -> Script {
    harfrust::unicode::script(c as u32)
}

/// The code point at byte `i` of valid UTF-8 (a char boundary) and its length in bytes.
#[inline]
pub(crate) fn char_at(s: &[u8], i: usize) -> (char, usize) {
    let b0 = s[i];
    if b0 < 0x80 {
        return (b0 as char, 1);
    }
    let (n, init) = if b0 < 0xE0 {
        (2, b0 & 0x1F)
    } else if b0 < 0xF0 {
        (3, b0 & 0x0F)
    } else {
        (4, b0 & 0x07)
    };
    let mut c = init as u32;
    for k in 1..n {
        c = (c << 6) | (s[i + k] & 0x3F) as u32;
    }
    (char::from_u32(c).unwrap_or(char::REPLACEMENT_CHARACTER), n)
}

/// The code point ending at byte `i` (a char boundary > 0) and where it starts.
#[inline]
pub(crate) fn char_before(s: &[u8], i: usize) -> (char, usize) {
    let mut start = i - 1;
    while start > 0 && s[start] & 0xC0 == 0x80 {
        start -= 1;
    }
    (char_at(s, start).0, start)
}

/// The char boundary at or before `i` (`i` clamped to the text).
#[inline]
pub(crate) fn floor_boundary(text: &str, i: usize) -> usize {
    text.floor_char_boundary(i)
}

/// UAX #29 Grapheme_Cluster_Break.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GraphemeBreak {
    Other,
    CR,
    LF,
    Control,
    Extend,
    ZWJ,
    RegionalIndicator,
    Prepend,
    SpacingMark,
    L,
    V,
    T,
    LV,
    LVT,
}

type CodeRange = (u32, u32);

fn in_ranges(ranges: &[CodeRange], c: u32) -> bool {
    if c < ranges[0].0 || c > ranges[ranges.len() - 1].1 {
        return false;
    }
    let i = ranges.partition_point(|r| r.0 <= c);
    i > 0 && c <= ranges[i - 1].1
}

/// Extended_Pictographic from Unicode 15's emoji-data.txt (unchanged in 15.1).
const EXTENDED_PICTOGRAPHIC: &[CodeRange] = &[
    (0x00A9, 0x00A9),
    (0x00AE, 0x00AE),
    (0x203C, 0x203C),
    (0x2049, 0x2049),
    (0x2122, 0x2122),
    (0x2139, 0x2139),
    (0x2194, 0x2199),
    (0x21A9, 0x21AA),
    (0x231A, 0x231B),
    (0x2328, 0x2328),
    (0x2388, 0x2388),
    (0x23CF, 0x23CF),
    (0x23E9, 0x23F3),
    (0x23F8, 0x23FA),
    (0x24C2, 0x24C2),
    (0x25AA, 0x25AB),
    (0x25B6, 0x25B6),
    (0x25C0, 0x25C0),
    (0x25FB, 0x25FE),
    (0x2600, 0x2605),
    (0x2607, 0x2612),
    (0x2614, 0x2685),
    (0x2690, 0x2705),
    (0x2708, 0x2712),
    (0x2714, 0x2714),
    (0x2716, 0x2716),
    (0x271D, 0x271D),
    (0x2721, 0x2721),
    (0x2728, 0x2728),
    (0x2733, 0x2734),
    (0x2744, 0x2744),
    (0x2747, 0x2747),
    (0x274C, 0x274C),
    (0x274E, 0x274E),
    (0x2753, 0x2755),
    (0x2757, 0x2757),
    (0x2763, 0x2767),
    (0x2795, 0x2797),
    (0x27A1, 0x27A1),
    (0x27B0, 0x27B0),
    (0x27BF, 0x27BF),
    (0x2934, 0x2935),
    (0x2B05, 0x2B07),
    (0x2B1B, 0x2B1C),
    (0x2B50, 0x2B50),
    (0x2B55, 0x2B55),
    (0x3030, 0x3030),
    (0x303D, 0x303D),
    (0x3297, 0x3297),
    (0x3299, 0x3299),
    (0x1F000, 0x1F0FF),
    (0x1F10D, 0x1F10F),
    (0x1F12F, 0x1F12F),
    (0x1F16C, 0x1F171),
    (0x1F17E, 0x1F17F),
    (0x1F18E, 0x1F18E),
    (0x1F191, 0x1F19A),
    (0x1F1AD, 0x1F1E5),
    (0x1F201, 0x1F20F),
    (0x1F21A, 0x1F21A),
    (0x1F22F, 0x1F22F),
    (0x1F232, 0x1F23A),
    (0x1F23C, 0x1F23F),
    (0x1F249, 0x1F3FA),
    (0x1F400, 0x1F53D),
    (0x1F546, 0x1F64F),
    (0x1F680, 0x1F6FF),
    (0x1F774, 0x1F77F),
    (0x1F7D5, 0x1F7FF),
    (0x1F80C, 0x1F80F),
    (0x1F848, 0x1F84F),
    (0x1F85A, 0x1F85F),
    (0x1F888, 0x1F88F),
    (0x1F8AE, 0x1F8FF),
    (0x1F90C, 0x1F93A),
    (0x1F93C, 0x1F945),
    (0x1F947, 0x1FAFF),
    (0x1FC00, 0x1FFFD),
];

/// Grapheme_Cluster_Break=Prepend (Unicode 15): Arabic, Syriac and Brahmic prefixed marks.
const PREPEND: &[CodeRange] = &[
    (0x0600, 0x0605),
    (0x06DD, 0x06DD),
    (0x070F, 0x070F),
    (0x0890, 0x0891),
    (0x08E2, 0x08E2),
    (0x0D4E, 0x0D4E),
    (0x110BD, 0x110BD),
    (0x110CD, 0x110CD),
    (0x111C2, 0x111C3),
    (0x1193F, 0x1193F),
    (0x11941, 0x11941),
    (0x11A3A, 0x11A3A),
    (0x11A84, 0x11A89),
    (0x11D46, 0x11D46),
    (0x11F02, 0x11F02),
];

/// Line break classes ID, H2 and H3 approximated by whole blocks: CJK radicals and ideographs,
/// kana, bopomofo, Hangul (jamo for compatibility, syllables), Yi, CJK compatibility.
const IDEOGRAPHIC: &[CodeRange] = &[
    (0x2E80, 0x2FFF),
    (0x3040, 0x30FF),
    (0x3105, 0x312F),
    (0x3131, 0x318E),
    (0x31A0, 0x31BF),
    (0x31F0, 0x31FF),
    (0x3200, 0x33FF),
    (0x3400, 0x4DBF),
    (0x4E00, 0x9FFF),
    (0xA000, 0xA4CF),
    (0xAC00, 0xD7A3),
    (0xF900, 0xFAFF),
    (0x1F200, 0x1F2FF),
    (0x20000, 0x2FFFD),
    (0x30000, 0x3FFFD),
];

pub fn grapheme_break(c: char) -> GraphemeBreak {
    let c = c as u32;
    if c < 0x80 {
        return match c {
            0x0D => GraphemeBreak::CR,
            0x0A => GraphemeBreak::LF,
            _ if c < 0x20 || c == 0x7F => GraphemeBreak::Control,
            _ => GraphemeBreak::Other,
        };
    }
    // Hangul syllables and jamo, by their blocks (exact).
    if (0x1100..=0x11FF).contains(&c) {
        return if c <= 0x115F {
            GraphemeBreak::L
        } else if c <= 0x11A7 {
            GraphemeBreak::V
        } else {
            GraphemeBreak::T
        };
    }
    if (0xAC00..=0xD7A3).contains(&c) {
        return if (c - 0xAC00).is_multiple_of(28) {
            GraphemeBreak::LV
        } else {
            GraphemeBreak::LVT
        };
    }
    if (0xA960..=0xA97C).contains(&c) {
        return GraphemeBreak::L;
    }
    if (0xD7B0..=0xD7C6).contains(&c) {
        return GraphemeBreak::V;
    }
    if (0xD7CB..=0xD7FB).contains(&c) {
        return GraphemeBreak::T;
    }
    if c == 0x200D {
        return GraphemeBreak::ZWJ;
    }
    // Other_Grapheme_Extend outside Mn/Me: ZWNJ, the halfwidth voiced marks, the emoji skin-tone
    // modifiers (Sk) and the tag characters (Cf).
    if c == 0x200C
        || c == 0xFF9E
        || c == 0xFF9F
        || (0x1F3FB..=0x1F3FF).contains(&c)
        || (0xE0020..=0xE007F).contains(&c)
    {
        return GraphemeBreak::Extend;
    }
    if (0x1F1E6..=0x1F1FF).contains(&c) {
        return GraphemeBreak::RegionalIndicator;
    }
    if in_ranges(PREPEND, c) {
        return GraphemeBreak::Prepend;
    }
    if c == 0x0E33 || c == 0x0EB3 {
        return GraphemeBreak::SpacingMark; // Thai / Lao sara am (Lo)
    }
    let ch = char::from_u32(c).unwrap_or(char::REPLACEMENT_CHARACTER);
    match general_category(ch) {
        GeneralCategory::Control
        | GeneralCategory::Format
        | GeneralCategory::LineSeparator
        | GeneralCategory::ParagraphSeparator
        | GeneralCategory::Surrogate => GraphemeBreak::Control,
        GeneralCategory::NonspacingMark | GeneralCategory::EnclosingMark => GraphemeBreak::Extend,
        // Approximation: every Mc is a SpacingMark, though a few are Grapheme_Extend (U+09BE…).
        // Both forbid a break before them; they differ only inside emoji sequences.
        GeneralCategory::SpacingMark => GraphemeBreak::SpacingMark,
        _ => GraphemeBreak::Other,
    }
}

/// Extended_Pictographic (emoji-data.txt), as ranges copied from Unicode 15.1.
pub fn is_extended_pictographic(c: char) -> bool {
    let c = c as u32;
    c >= 0xA9 && in_ranges(EXTENDED_PICTOGRAPHIC, c)
}

pub fn is_letter(gc: GeneralCategory) -> bool {
    matches!(
        gc,
        GeneralCategory::LowercaseLetter
            | GeneralCategory::ModifierLetter
            | GeneralCategory::OtherLetter
            | GeneralCategory::TitlecaseLetter
            | GeneralCategory::UppercaseLetter
    )
}

pub fn is_mark(gc: GeneralCategory) -> bool {
    matches!(
        gc,
        GeneralCategory::NonspacingMark
            | GeneralCategory::SpacingMark
            | GeneralCategory::EnclosingMark
    )
}

pub fn is_number(gc: GeneralCategory) -> bool {
    matches!(
        gc,
        GeneralCategory::DecimalNumber
            | GeneralCategory::LetterNumber
            | GeneralCategory::OtherNumber
    )
}

/// White space that ends a word and hangs at a line's end, with a break opportunity after it:
/// U+0020, the tab and the breaking spaces of Zs (not the no-break U+00A0, U+2007, U+202F).
pub fn is_hanging_space(c: char) -> bool {
    matches!(c as u32, 0x20 | 0x09 | 0x1680 | 0x2000..=0x2006 | 0x2008..=0x200A | 0x205F | 0x3000)
}

/// The characters after which a line must end (UAX #14 BK, CR, LF, NL).
pub fn is_mandatory_break(c: char) -> bool {
    matches!(c as u32, 0x0A..=0x0D | 0x85 | 0x2028 | 0x2029)
}

/// Han ideographs, kana and Hangul syllables (UAX #14 ID, H2, H3 — approximated by blocks).
pub fn is_ideographic(c: char) -> bool {
    let c = c as u32;
    c >= 0x2E80 && in_ranges(IDEOGRAPHIC, c)
}

/// Shown as no glyph in layout: C0/C1 controls (but the tab) and the line/paragraph separators.
pub fn is_invisible_control(c: char) -> bool {
    let c = c as u32;
    (c < 0x20 && c != 0x09) || (0x7F..=0x9F).contains(&c) || c == 0x2028 || c == 0x2029
}
