//! Finding and replacing literal text (docs/UI.md "Find and replace"): the matcher of the open
//! note's find bar, of the notebook-wide replace and of the rendered blocks' highlights.
//!
//! Queries are literal and single-line, never patterns. Ranges are byte ranges of the ORIGINAL
//! text: folding may change lengths (a letter and its combining marks), and a range never splits
//! a character or a letter from its marks.

use std::ops::Range;

use brulion_util::unicode::{is_mark, nfc, to_lower_char};

use crate::fold::{FoldedText, fold_diacritics_with_map, fold_key_with_map};
use crate::words::is_whole_word;

/// What [`find_matches`] ignores.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FindOptions {
    /// Off: "ZOLW" finds "żółw".
    pub match_case: bool,
    /// Off: "gesla" finds "gęślą"; on: "ą" and "a" + U+0328 are one letter.
    pub match_diacritics: bool,
    /// No word character (Polish letters too) next to the match.
    pub whole_word: bool,
}

/// Keeps diacritics: one piece per letter with its combining marks, composed (so "ą" and "a" +
/// U+0328 are the same letter), lower-cased unless `match_case`. Every byte of a piece maps to
/// the piece's start, so a match can only begin and end at a whole letter.
fn fold_keeping_diacritics(s: &str, match_case: bool) -> FoldedText {
    let mut out = FoldedText {
        text: String::with_capacity(s.len()),
        map: Vec::with_capacity(s.len() + 1),
    };
    let mut piece = String::new();
    let mut chars = s.char_indices().peekable();
    while let Some((start, base)) = chars.next() {
        piece.clear();
        if match_case {
            piece.push(base);
        } else {
            piece.push(to_lower_char(base));
        }
        let mut marks = false;
        while let Some(&(_, mark)) = chars.peek() {
            if !is_mark(mark) {
                break;
            }
            piece.push(mark);
            marks = true;
            chars.next();
        }
        let piece = if marks {
            nfc(&piece).into_owned()
        } else {
            piece.clone()
        };
        out.text.push_str(&piece);
        out.map.resize(out.text.len(), start);
    }
    out.map.push(s.len());
    out
}

fn folded(s: &str, options: FindOptions) -> FoldedText {
    let mut out = if options.match_diacritics {
        fold_keeping_diacritics(s, options.match_case)
    } else if options.match_case {
        fold_diacritics_with_map(s)
    } else {
        fold_key_with_map(s)
    };
    // A no-break space (U+00A0, U+2007, U+202F) equals a space. (Each is longer than a space in
    // UTF-8: the map keeps the space's byte pointing at the character, the rest is dropped.)
    if out.text.contains(['\u{00A0}', '\u{2007}', '\u{202F}']) {
        let mut text = String::with_capacity(out.text.len());
        let mut map = Vec::with_capacity(out.map.len());
        for (i, c) in out.text.char_indices() {
            if matches!(c, '\u{00A0}' | '\u{2007}' | '\u{202F}') {
                text.push(' ');
                map.push(out.map[i]);
            } else {
                text.push(c);
                map.extend_from_slice(&out.map[i..i + c.len_utf8()]);
            }
        }
        map.push(*out.map.last().unwrap_or(&0));
        out = FoldedText { text, map };
    }
    out
}

/// `at` lies between two characters of the original, not inside what one character folded to.
fn on_boundary(f: &FoldedText, at: usize) -> bool {
    at == 0 || at >= f.text.len() || f.map[at] != f.map[at - 1]
}

/// Every occurrence of `query` in `text`, left to right and not overlapping ("aa" in "aaa": one,
/// at 0), at most `max_hits` (None: all). Besides what `options` say, a no-break space (U+00A0,
/// U+2007, U+202F) equals a space. An empty query, one with a line break or one that folds to
/// nothing (only combining marks) finds nothing.
pub fn find_matches(
    text: &str,
    query: &str,
    options: FindOptions,
    max_hits: Option<usize>,
) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    if text.is_empty() || query.is_empty() || max_hits == Some(0) || query.contains(['\n', '\r']) {
        return out;
    }
    let needle = folded(query, options).text;
    if needle.is_empty() {
        return out;
    }
    let hay = folded(text, options);
    let mut from = 0;
    while let Some(found) = hay.text[from..].find(&needle) {
        let at = from + found;
        let end = at + needle.len();
        let start = hay.to_original(at);
        let stop = hay.to_original(end);
        let hit = on_boundary(&hay, at)
            && on_boundary(&hay, end)
            && (!options.whole_word || is_whole_word(text, start, stop));
        if hit {
            out.push(start..stop);
            if max_hits.is_some_and(|max| out.len() >= max) {
                break;
            }
            from = end; // after a hit: matches do not overlap
        } else {
            from = at + hay.text[at..].chars().next().map_or(1, char::len_utf8);
        }
    }
    out
}

/// `range` of `text` lies inside a link on its line: anywhere in `[[…]]` (the target or its
/// display text) or in the target of `[text](…)`. Looks at most 4096 bytes either way.
pub fn is_inside_link(text: &str, range: Range<usize>) -> bool {
    const REACH: usize = 4096;
    let bytes = text.as_bytes();
    let line_break = |c: u8| c == b'\n' || c == b'\r';
    let mut line_start = range.start;
    while line_start > 0 && range.start - line_start < REACH && !line_break(bytes[line_start - 1]) {
        line_start -= 1;
    }
    let mut line_end = range.end;
    while line_end < bytes.len() && line_end - range.end < REACH && !line_break(bytes[line_end]) {
        line_end += 1;
    }
    let before = &bytes[line_start..range.start];
    let after = &bytes[range.end..line_end];
    let contains = |hay: &[u8], needle: &[u8]| hay.windows(needle.len()).any(|w| w == needle);
    let last = |hay: &[u8], needle: &[u8]| hay.windows(needle.len()).rposition(|w| w == needle);
    // In [[…]]: opened before the match and not closed since, closed after it.
    if let Some(wiki) = last(before, b"[[")
        && !contains(&before[wiki..], b"]]")
        && contains(after, b"]]")
    {
        return true;
    }
    // In the target of [text](…): "](" before the match and no ")" since, a ")" after it.
    last(before, b"](")
        .is_some_and(|target| !before[target..].contains(&b')') && after.contains(&b')'))
}

/// `text` with `replacement` instead of each of `ranges` (ascending, not overlapping: others are
/// skipped, as are ranges outside the text or not on character boundaries); everything else byte
/// for byte, CRLF and BOM too.
pub fn replace_matches(text: &str, ranges: &[Range<usize>], replacement: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut done = 0;
    for range in ranges {
        if range.start < done
            || range.end < range.start
            || range.end > text.len()
            || !text.is_char_boundary(range.start)
            || !text.is_char_boundary(range.end)
        {
            continue;
        }
        out.push_str(&text[done..range.start]);
        out.push_str(replacement);
        done = range.end;
    }
    out.push_str(&text[done..]);
    out
}
