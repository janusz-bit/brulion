//! Text segmentation for editing and wrapping (`text/segmentation.cpp`, docs/ATRAMENT.md D8), on
//! UTF-8 with byte offsets (docs/RUST.md R5):
//!
//!   grapheme clusters   UAX #29's extended grapheme clusters for what Brulion meets: CR LF, a base
//!                       with combining marks (Mn, Mc, Me), Hangul syllable sequences, emoji with
//!                       variation selectors (U+FE0E/FE0F), skin-tone modifiers (U+1F3FB–1F3FF),
//!                       ZWJ sequences (man, ZWJ, woman, ZWJ, girl), tag sequences (U+E0020–E007F),
//!                       flags (regional indicator pairs), keycaps (U+20E3); a character's bytes
//!                       are never split
//!   words               for Ctrl+arrows and double clicks: runs of letters, marks and digits
//!                       (with apostrophes and periods between letters/digits, as UAX #29 WB6/7
//!                       and WB11/12), each other non-space character a word of its own; spaces
//!                       are not words
//!   line breaks         UAX #14's opportunities for Latin, Cyrillic, Greek, CJK and emoji text:
//!                       after spaces (the spaces stay on the line they end), after a hyphen or an
//!                       en dash between letters, after a slash, before and after CJK ideographs
//!                       and kana (not before closing punctuation), around emoji and U+FFFC (an
//!                       inline object, UAX #14's CB); no break before closing punctuation
//!                       (.,;:!?)]}”’») or after opening punctuation ([({“‘«),
//!                       none inside a number ("1,5", "10.000"), none at U+00A0 / U+2007 / U+202F
//!                       / U+2060 (no-break); a mandatory break after LF, CR, CR LF, U+2028, U+2029
//!
//! An offset inside a character's bytes counts as inside its cluster; offsets past the end are
//! clamped to it.

use std::ops::Range;

use crate::unicode::{
    self, GeneralCategory, GraphemeBreak, Script, char_at, char_before, floor_boundary,
};

/// Reads the character at byte `i` (an offset inside one reads from its start) and moves `i` past
/// it; `None` at the end, without moving.
pub fn read_char(text: &str, i: &mut usize) -> Option<char> {
    if *i >= text.len() {
        *i = text.len();
        return None;
    }
    let start = floor_boundary(text, *i);
    let (c, n) = char_at(text.as_bytes(), start);
    *i = start + n;
    Some(c)
}

// ─── Grapheme clusters (UAX #29) ────────────────────────────────────────────────────────────────

fn is_control_like(b: GraphemeBreak) -> bool {
    matches!(
        b,
        GraphemeBreak::Control | GraphemeBreak::CR | GraphemeBreak::LF
    )
}

/// GB6–GB8: Hangul syllable sequences.
fn hangul_joins(a: GraphemeBreak, b: GraphemeBreak) -> bool {
    use GraphemeBreak::*;
    match a {
        L => matches!(b, L | V | LV | LVT),
        LV | V => matches!(b, V | T),
        LVT | T => b == T,
        _ => false,
    }
}

/// The rules that need no more than the two characters around a position. True for a certain
/// boundary; false when there is none or when it depends on what came before (GB11's emoji
/// sequences, GB12/13's regional indicator pairs).
fn certain_boundary(before: char, at: char) -> bool {
    let a = unicode::grapheme_break(before);
    let b = unicode::grapheme_break(at);
    if a == GraphemeBreak::CR && b == GraphemeBreak::LF {
        return false;
    }
    if is_control_like(a) || is_control_like(b) {
        return true;
    }
    if hangul_joins(a, b) {
        return false;
    }
    if matches!(
        b,
        GraphemeBreak::Extend | GraphemeBreak::ZWJ | GraphemeBreak::SpacingMark
    ) {
        return false;
    }
    if a == GraphemeBreak::Prepend {
        return false;
    }
    if a == GraphemeBreak::ZWJ && unicode::is_extended_pictographic(at) {
        return false;
    }
    if a == GraphemeBreak::RegionalIndicator && b == GraphemeBreak::RegionalIndicator {
        return false;
    }
    true
}

/// A grapheme boundary at or before `pos` from which scanning forward needs no earlier state.
fn certain_boundary_at_or_before(text: &str, pos: usize) -> usize {
    let n = text.len();
    if pos >= n {
        return n;
    }
    let s = text.as_bytes();
    let mut pos = floor_boundary(text, pos);
    while pos > 0 {
        let at = char_at(s, pos).0;
        let (before, k) = char_before(s, pos);
        if certain_boundary(before, at) {
            return pos;
        }
        pos = k;
    }
    0
}

/// The boundary after `start`, which must be a boundary (GB3–GB13, GB999). The rules stay one
/// branch each, in UAX #29's order, though several give the same answer.
#[allow(clippy::if_same_then_else)]
fn next_boundary_from(text: &str, start: usize) -> usize {
    let s = text.as_bytes();
    let n = s.len();
    if start >= n {
        return n;
    }
    let (c, len) = char_at(s, start);
    let mut i = start + len;
    let mut prev = unicode::grapheme_break(c);
    // GB11's state: 1 after ExtPict Extend*, 2 after ExtPict Extend* ZWJ.
    let mut pictographic = if unicode::is_extended_pictographic(c) {
        1
    } else {
        0
    };
    let mut regional_indicators = (prev == GraphemeBreak::RegionalIndicator) as u32;
    while i < n {
        let (c, len) = char_at(s, i);
        let cur = unicode::grapheme_break(c);
        // The common case first: two plain characters.
        if prev == GraphemeBreak::Other && cur == GraphemeBreak::Other && (c as u32) < 0xA9 {
            return i;
        }
        let cur_pictographic = unicode::is_extended_pictographic(c);
        let boundary = if prev == GraphemeBreak::CR && cur == GraphemeBreak::LF {
            false
        } else if is_control_like(prev) || is_control_like(cur) {
            true
        } else if hangul_joins(prev, cur)
            || matches!(
                cur,
                GraphemeBreak::Extend | GraphemeBreak::ZWJ | GraphemeBreak::SpacingMark
            )
            || prev == GraphemeBreak::Prepend
        {
            false
        } else if prev == GraphemeBreak::ZWJ && pictographic == 2 && cur_pictographic {
            false
        } else {
            !(prev == GraphemeBreak::RegionalIndicator
                && cur == GraphemeBreak::RegionalIndicator
                && regional_indicators % 2 == 1)
        };
        if boundary {
            return i;
        }
        pictographic = if cur_pictographic {
            1
        } else if (cur == GraphemeBreak::Extend && pictographic == 1)
            || (cur == GraphemeBreak::ZWJ && pictographic == 1)
        {
            if cur == GraphemeBreak::ZWJ { 2 } else { 1 }
        } else {
            0
        };
        regional_indicators = if cur == GraphemeBreak::RegionalIndicator {
            regional_indicators + 1
        } else {
            0
        };
        prev = cur;
        i += len;
    }
    n
}

/// The start of the next grapheme cluster after `offset` (`text.len()` at the end); `offset`
/// inside a cluster moves to that cluster's end.
pub fn next_grapheme_boundary(text: &str, offset: usize) -> usize {
    let n = text.len();
    if offset >= n {
        return n;
    }
    let mut b = certain_boundary_at_or_before(text, offset);
    loop {
        let next = next_boundary_from(text, b);
        if next > offset || next >= n {
            return next;
        }
        b = next;
    }
}

/// The start of the grapheme cluster before `offset` (0 at the start); `offset` inside a cluster
/// moves to that cluster's start.
pub fn previous_grapheme_boundary(text: &str, offset: usize) -> usize {
    let offset = offset.min(text.len());
    if offset == 0 {
        return 0;
    }
    let mut b = certain_boundary_at_or_before(text, offset - 1);
    loop {
        let next = next_boundary_from(text, b);
        if next >= offset {
            return b;
        }
        b = next;
    }
}

pub fn is_grapheme_boundary(text: &str, offset: usize) -> bool {
    let n = text.len();
    if offset == 0 || offset >= n {
        return offset == 0 || offset == n;
    }
    text.is_char_boundary(offset)
        && next_grapheme_boundary(text, previous_grapheme_boundary(text, offset)) == offset
}

/// Every grapheme cluster boundary in order: 0, …, `text.len()` (just `[0]` for empty text).
pub fn grapheme_boundaries(text: &str, out: &mut Vec<usize>) {
    out.clear();
    out.push(0);
    let mut b = 0;
    while b < text.len() {
        b = next_boundary_from(text, b);
        out.push(b);
    }
}

// ─── Words ──────────────────────────────────────────────────────────────────────────────────────

/// UAX #29's word classes, reduced: letters (ALetter, Hebrew_Letter, Katakana, ExtendNumLet's
/// underscore — approximation: Katakana and the underscore join letters as ALetter does), digits
/// (Numeric), MidNumLet and Single_Quote (' ’ ‘ .: between letters or between digits, WB6/7 and
/// WB11/12), MidNum (, ;: between digits only), ideographs and hiragana (a word each, as without a
/// dictionary), spaces and everything else (a word per character).
#[derive(Clone, Copy, PartialEq, Eq)]
enum WordClass {
    Space,
    Letter,
    Digit,
    MidLetterNum,
    MidNum,
    Ideograph,
    Other,
}

fn word_class_of(c: char) -> WordClass {
    let u = c as u32;
    if u < 0x80 {
        return match c {
            ' ' | '\t'..='\r' => WordClass::Space,
            'a'..='z' | 'A'..='Z' | '_' => WordClass::Letter,
            '0'..='9' => WordClass::Digit,
            '\'' | '.' => WordClass::MidLetterNum,
            ',' | ';' => WordClass::MidNum,
            _ => WordClass::Other,
        };
    }
    if matches!(u, 0x2018 | 0x2019 | 0x2024 | 0xFE52 | 0xFF07 | 0xFF0E) {
        return WordClass::MidLetterNum;
    }
    if u == 0xFF0C || u == 0xFF1B {
        return WordClass::MidNum;
    }
    let gc = unicode::general_category(c);
    match gc {
        GeneralCategory::SpaceSeparator
        | GeneralCategory::LineSeparator
        | GeneralCategory::ParagraphSeparator => return WordClass::Space,
        GeneralCategory::Control => {
            return if u == 0x85 {
                WordClass::Space
            } else {
                WordClass::Other
            };
        }
        GeneralCategory::ConnectorPunctuation => return WordClass::Letter,
        _ => {}
    }
    if unicode::is_letter(gc) {
        let s = unicode::script(c);
        return if s == Script::HAN || s == Script::HIRAGANA {
            WordClass::Ideograph
        } else {
            WordClass::Letter
        };
    }
    if unicode::is_mark(gc) {
        return WordClass::Letter; // only at the start of a text: a mark joins its base's cluster
    }
    if unicode::is_number(gc) {
        return WordClass::Digit;
    }
    WordClass::Other
}

fn word_class_at(text: &str, pos: usize) -> WordClass {
    let mut i = pos;
    read_char(text, &mut i).map_or(WordClass::Other, word_class_of)
}

fn is_word_like(c: WordClass) -> bool {
    matches!(
        c,
        WordClass::Letter | WordClass::Digit | WordClass::Ideograph
    )
}

/// The end of the segment (a word, a space run or one other cluster) starting at the boundary
/// `start`, and its class.
fn word_segment_end(text: &str, start: usize) -> (usize, WordClass) {
    let n = text.len();
    let cls = word_class_at(text, start);
    let mut end = next_grapheme_boundary(text, start);
    if cls == WordClass::Space {
        while end < n && word_class_at(text, end) == WordClass::Space {
            end = next_grapheme_boundary(text, end);
        }
    } else if cls == WordClass::Letter || cls == WordClass::Digit {
        let mut last = cls;
        while end < n {
            let c = word_class_at(text, end);
            if c == WordClass::Letter || c == WordClass::Digit {
                last = c;
                end = next_grapheme_boundary(text, end);
                continue;
            }
            if c == WordClass::MidLetterNum || c == WordClass::MidNum {
                let after = next_grapheme_boundary(text, end);
                if after < n {
                    let next = word_class_at(text, after);
                    let joins = (c == WordClass::MidLetterNum
                        && last == WordClass::Letter
                        && next == WordClass::Letter)
                        || (last == WordClass::Digit && next == WordClass::Digit);
                    if joins {
                        last = next;
                        end = next_grapheme_boundary(text, after);
                        continue;
                    }
                }
            }
            break;
        }
    }
    (end, cls)
}

/// A segment boundary at or before `pos` (a grapheme boundary where a space run starts or ends,
/// or next to a character that is a word of its own).
fn certain_word_boundary_at_or_before(text: &str, pos: usize) -> usize {
    let n = text.len();
    let pos = pos.min(n);
    let mut g = if is_grapheme_boundary(text, pos) {
        pos
    } else {
        previous_grapheme_boundary(text, pos)
    };
    while g > 0 && g < n {
        let before = previous_grapheme_boundary(text, g);
        let at = word_class_at(text, g);
        let prev = word_class_at(text, before);
        if (at == WordClass::Space) != (prev == WordClass::Space) {
            return g;
        }
        if matches!(at, WordClass::Other | WordClass::Ideograph)
            || matches!(prev, WordClass::Other | WordClass::Ideograph)
        {
            return g;
        }
        g = before;
    }
    g
}

/// The end of the word at or after `offset`, skipping spaces first (Ctrl+Right).
pub fn next_word_end(text: &str, offset: usize) -> usize {
    let n = text.len();
    if offset >= n {
        return n;
    }
    let mut b = certain_word_boundary_at_or_before(text, offset);
    while b < n {
        let (e, cls) = word_segment_end(text, b);
        if e > offset && cls != WordClass::Space {
            return e;
        }
        b = e;
    }
    n
}

/// The start of the word before `offset`, skipping spaces first (Ctrl+Left).
pub fn previous_word_start(text: &str, offset: usize) -> usize {
    let offset = offset.min(text.len());
    if offset == 0 {
        return 0;
    }
    let mut from = certain_word_boundary_at_or_before(text, offset - 1);
    loop {
        let mut best = None;
        let mut s = from;
        while s < offset {
            let (e, cls) = word_segment_end(text, s);
            if cls != WordClass::Space {
                best = Some(s);
            }
            s = e;
        }
        if let Some(best) = best {
            return best;
        }
        if from == 0 {
            return 0;
        }
        from = certain_word_boundary_at_or_before(text, from - 1);
    }
}

/// The word containing `offset` (for a double click); a space run or a punctuation character is
/// a range of its own.
pub fn word_at(text: &str, offset: usize) -> Range<usize> {
    let n = text.len();
    if n == 0 {
        return 0..0;
    }
    let offset = offset.min(n);
    let mut t = if is_grapheme_boundary(text, offset) {
        offset
    } else {
        previous_grapheme_boundary(text, offset)
    };
    // A click just after a word, before a space (on the word's last character's right half),
    // means that word.
    if t == n || (t > 0 && word_class_at(text, t) == WordClass::Space) {
        let before = previous_grapheme_boundary(text, t);
        if t == n || is_word_like(word_class_at(text, before)) {
            t = before;
        }
    }
    let mut b = certain_word_boundary_at_or_before(text, t);
    loop {
        let (e, _) = word_segment_end(text, b);
        if e > t || e >= n {
            return b..e;
        }
        b = e;
    }
}

// ─── Line breaks (UAX #14, a subset) ────────────────────────────────────────────────────────────

/// May a line end at an offset (before the byte there)?
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BreakKind {
    None,
    Allowed,
    Mandatory,
}

/// UAX #14 classes, merged where Brulion's rules treat them alike: CL is every "no break before"
/// class (CL, CP, IS, EX, NS, IN and CJK closing punctuation), OP every "no break after" one.
#[derive(Clone, Copy, PartialEq, Eq)]
enum LineClass {
    /// Letters, symbols, everything not below.
    AL,
    /// AL that is a letter or mark (the hyphen rule).
    Letter,
    NU,
    /// A mandatory break after.
    BK,
    /// A hanging space.
    SP,
    /// Zero width space: a break after.
    ZW,
    /// No-break glue.
    GL,
    OP,
    CL,
    /// Ambiguous quotes " ': no break on either side.
    QU,
    /// Hyphen and en dash: a break after, between letters.
    HY,
    /// Em dash: a break before and after.
    B2,
    /// Slash.
    SY,
    /// Soft hyphen: a break after.
    BA,
    /// Ideographs, kana, emoji, U+FFFC (an inline object: a break before and after, as LB20's CB).
    ID,
}

/// The characters outside ASCII whose class is not their general category's, sorted: no-break
/// glue, the hyphens and dashes, opening (“ ‘ „ ‚ « ‹ and CJK brackets) and closing punctuation
/// (” ’ » › … ‼ ⁉, CJK closing brackets, commas and stops, small kana and iteration marks: UAX #14
/// NS, which also forbids a break before), the separators.
const EXPLICIT_CLASSES: &[(u32, LineClass)] = {
    use LineClass::*;
    &[
        (0x0085, BK),
        (0x00A0, GL),
        (0x00AB, OP),
        (0x00AD, BA),
        (0x00BB, CL),
        (0x034F, GL),
        (0x2007, GL),
        (0x200B, ZW),
        (0x2010, HY),
        (0x2011, GL),
        (0x2013, HY),
        (0x2014, B2),
        (0x2018, OP),
        (0x2019, CL),
        (0x201A, OP),
        (0x201C, OP),
        (0x201D, CL),
        (0x201E, OP),
        (0x2026, CL),
        (0x2028, BK),
        (0x2029, BK),
        (0x202F, GL),
        (0x2039, OP),
        (0x203A, CL),
        (0x203C, CL),
        (0x2049, CL),
        (0x2060, GL),
        (0x3001, CL),
        (0x3002, CL),
        (0x3005, CL),
        (0x3008, OP),
        (0x3009, CL),
        (0x300A, OP),
        (0x300B, CL),
        (0x300C, OP),
        (0x300D, CL),
        (0x300E, OP),
        (0x300F, CL),
        (0x3010, OP),
        (0x3011, CL),
        (0x3014, OP),
        (0x3015, CL),
        (0x3016, OP),
        (0x3017, CL),
        (0x3018, OP),
        (0x3019, CL),
        (0x301A, OP),
        (0x301B, CL),
        (0x303B, CL),
        (0x3041, CL),
        (0x3043, CL),
        (0x3045, CL),
        (0x3047, CL),
        (0x3049, CL),
        (0x3063, CL),
        (0x3083, CL),
        (0x3085, CL),
        (0x3087, CL),
        (0x308E, CL),
        (0x3095, CL),
        (0x3096, CL),
        (0x309B, CL),
        (0x309C, CL),
        (0x309D, CL),
        (0x309E, CL),
        (0x30A0, CL),
        (0x30A1, CL),
        (0x30A3, CL),
        (0x30A5, CL),
        (0x30A7, CL),
        (0x30A9, CL),
        (0x30C3, CL),
        (0x30E3, CL),
        (0x30E5, CL),
        (0x30E7, CL),
        (0x30EE, CL),
        (0x30F5, CL),
        (0x30F6, CL),
        (0x30FB, CL),
        (0x30FC, CL),
        (0x30FD, CL),
        (0x30FE, CL),
        (0xFEFF, GL),
        (0xFF01, CL),
        (0xFF08, OP),
        (0xFF09, CL),
        (0xFF0C, CL),
        (0xFF0E, CL),
        (0xFF1A, CL),
        (0xFF1B, CL),
        (0xFF1F, CL),
        (0xFF3B, OP),
        (0xFF3D, CL),
        (0xFF5B, OP),
        (0xFF5D, CL),
        (0xFF61, CL),
        (0xFF64, CL),
        (0xFFFC, ID), // the object replacement character: UAX #14 CB
    ]
};

const ASCII_CLASSES: [LineClass; 128] = {
    let mut t = [LineClass::AL; 128];
    let mut c = 0;
    while c < 128 {
        let b = c as u8;
        t[c] = if b.is_ascii_alphabetic() {
            LineClass::Letter
        } else if b.is_ascii_digit() {
            LineClass::NU
        } else if b == b' ' || b == b'\t' {
            LineClass::SP
        } else if b >= 0x0A && b <= 0x0D {
            LineClass::BK
        } else if matches!(b, b'(' | b'[' | b'{') {
            LineClass::OP
        } else if matches!(
            b,
            b')' | b']' | b'}' | b'.' | b',' | b';' | b':' | b'!' | b'?'
        ) {
            LineClass::CL
        } else if b == b'"' || b == b'\'' {
            LineClass::QU
        } else if b == b'-' {
            LineClass::HY
        } else if b == b'/' {
            LineClass::SY
        } else {
            LineClass::AL
        };
        c += 1;
    }
    t
};

fn line_class_of(c: char) -> LineClass {
    let u = c as u32;
    if u < 0x80 {
        return ASCII_CLASSES[u as usize];
    }
    if let Ok(i) = EXPLICIT_CLASSES.binary_search_by_key(&u, |e| e.0) {
        return EXPLICIT_CLASSES[i].1;
    }
    if unicode::is_hanging_space(c) {
        return LineClass::SP;
    }
    if (0x31F0..=0x31FF).contains(&u) {
        return LineClass::CL; // small katakana (phonetic extensions): NS
    }
    if unicode::is_ideographic(c) {
        return LineClass::ID;
    }
    // Emoji (approximation: pictographs from U+1F000 and the dingbats/miscellaneous symbols in
    // U+2600–27BF are ID, as most of them are in UAX #14; regional indicator flags too).
    if (u >= 0x1F000 || (0x2600..=0x27BF).contains(&u)) && unicode::is_extended_pictographic(c) {
        return LineClass::ID;
    }
    if (0x1F1E6..=0x1F1FF).contains(&u) {
        return LineClass::ID;
    }
    let gc = unicode::general_category(c);
    if unicode::is_letter(gc) || unicode::is_mark(gc) {
        return LineClass::Letter;
    }
    if gc == GeneralCategory::DecimalNumber {
        return LineClass::NU;
    }
    LineClass::AL
}

/// `line_breaks` given the grapheme boundaries (`grapheme_boundaries`). The rules stay one branch
/// each, in UAX #14's order, though several give the same answer.
#[allow(clippy::if_same_then_else)]
pub fn line_breaks_with(text: &str, graphemes: &[usize], out: &mut Vec<BreakKind>) {
    let n = text.len();
    out.clear();
    out.resize(n + 1, BreakKind::None);
    out[n] = BreakKind::Mandatory;
    if n == 0 || graphemes.len() < 2 {
        return;
    }
    let s = text.as_bytes();
    // Classes of the cluster before the position (prev), of the one before that (prev_prev, for
    // "a hyphen between letters"), and of the last cluster that is not a space (LB14: OP SP* ×).
    let mut prev = line_class_of(char_at(s, 0).0);
    let mut prev_prev = LineClass::AL;
    let mut last_non_space = if prev == LineClass::SP {
        LineClass::AL
    } else {
        prev
    };
    for &pos in &graphemes[1..graphemes.len() - 1] {
        let cur = line_class_of(char_at(s, pos).0);
        use LineClass::*;
        let kind = if prev == BK {
            BreakKind::Mandatory // LB4, LB5
        } else if cur == BK || cur == SP {
            BreakKind::None // LB6, LB7
        } else if prev == ZW {
            BreakKind::Allowed // LB8
        } else if cur == CL || cur == SY || cur == ZW {
            BreakKind::None // LB13 (even after spaces), LB7
        } else if prev == GL {
            BreakKind::None // LB12
        } else if prev == SP {
            if last_non_space == OP {
                BreakKind::None // LB14
            } else {
                BreakKind::Allowed // LB18
            }
        } else if cur == GL || prev == OP || prev == QU || cur == QU {
            BreakKind::None // LB12a, LB14, LB19
        } else if prev == HY {
            if prev_prev == Letter && cur == Letter {
                BreakKind::Allowed
            } else {
                BreakKind::None
            }
        } else if prev == B2 || cur == B2 {
            if prev == B2 && cur == B2 {
                BreakKind::None
            } else {
                BreakKind::Allowed // LB17
            }
        } else if prev == SY {
            if cur == NU {
                BreakKind::None // LB25: 1/2
            } else {
                BreakKind::Allowed
            }
        } else if prev == BA || prev == ID || cur == ID {
            BreakKind::Allowed // LB21; LB31 around ideographs and emoji
        } else {
            BreakKind::None
        };
        out[pos] = kind;
        prev_prev = prev;
        prev = cur;
        if cur != SP {
            last_non_space = cur;
        }
    }
}

/// For each byte offset 0..=`text.len()`: may a line end there? Offset 0 is always `None` (but
/// in empty text, where it is the end), the end is `Mandatory`, offsets inside a cluster `None`.
pub fn line_breaks(text: &str) -> Vec<BreakKind> {
    let mut graphemes = Vec::new();
    grapheme_boundaries(text, &mut graphemes);
    let mut out = Vec::new();
    line_breaks_with(text, &graphemes, &mut out);
    out
}
