//! Column widths of code points as programs count them (wcwidth()): 2 for East Asian Wide and
//! Fullwidth characters (CJK, Hangul syllables, emoji with an emoji presentation), 0 for combining
//! marks, format characters and the Hangul medial vowels and final consonants, 1 for the rest.
//! Tables: charwidth_table.rs, from scripts/term-width-table.py (Unicode 16).

use crate::charwidth_table::{WIDE_RANGES, ZERO_WIDTH_RANGES};

fn in_ranges(ranges: &[(u32, u32)], cp: u32) -> bool {
    if ranges.is_empty() || cp < ranges[0].0 || cp > ranges[ranges.len() - 1].1 {
        return false;
    }
    let i = ranges.partition_point(|&(first, _)| first <= cp);
    i > 0 && cp <= ranges[i - 1].1
}

/// The columns `cp` takes: 0 (it joins the character before it), 1 or 2. Control characters (C0,
/// DEL, C1) are 1 here: the parser never prints them.
pub fn char_width(cp: char) -> usize {
    let cp = cp as u32;
    // The common case first: Latin, Polish and everything else below the first combining mark.
    if cp < 0x0300 {
        return 1;
    }
    if in_ranges(ZERO_WIDTH_RANGES, cp) {
        return 0;
    }
    if cp >= 0x1100 && in_ranges(WIDE_RANGES, cp) {
        return 2;
    }
    1
}
