//! The index's text helpers (`textutil_p.h`): NFC, lower case, search tokens and words, name
//! comparison, whole-token search in folded text, wildcard patterns and excerpts.
//!
//! Positions are byte offsets (R5). Lengths the C++ counts in UTF-16 units — an excerpt's
//! [`EXCERPT_LENGTH`], where it cuts and the "…" it adds — are counted in UTF-16 units here too,
//! so an excerpt is the C++'s string to the character.

use std::borrow::Cow;

use brulion_text::fold_key;
use brulion_util::unicode::{is_letter_or_number, is_space};

/// Default excerpt length (UTF-16 code units).
pub const EXCERPT_LENGTH: usize = 120;

/// NFC form of `s` (ASCII and normalised text borrowed).
pub fn nfc(s: &str) -> Cow<'_, str> {
    brulion_util::unicode::nfc(s)
}

/// NFC form of `s` as an owned string.
pub fn nfc_string(s: &str) -> String {
    nfc(s).into_owned()
}

/// `QString::toLower` (each character's full mapping), ASCII without the tables.
pub fn lower(s: &str) -> String {
    brulion_util::unicode::to_lower(s)
}

/// A character of a search token: a Unicode letter or number.
pub fn is_token_char(c: char) -> bool {
    if c.is_ascii() {
        return c.is_ascii_alphanumeric();
    }
    is_letter_or_number(c)
}

/// Calls `f(word)` for each word of a folded name — runs of token characters ("projekty/dom-jana"
/// → projekty, dom, jana) — in order; stops when `f` returns false. Returns false when stopped.
pub fn for_each_word<'a>(folded: &'a str, mut f: impl FnMut(&'a str) -> bool) -> bool {
    let mut start: Option<usize> = None;
    for (i, c) in folded.char_indices() {
        if is_token_char(c) {
            if start.is_none() {
                start = Some(i);
            }
        } else if let Some(s) = start.take()
            && !f(&folded[s..i])
        {
            return false;
        }
    }
    match start {
        Some(s) => f(&folded[s..]),
        None => true,
    }
}

/// The words of a folded name ([`for_each_word`]).
pub fn words(folded: &str) -> Vec<String> {
    let mut out = Vec::new();
    for_each_word(folded, |w| {
        out.push(w.to_owned());
        true
    });
    out
}

/// A user query folded for suggestions: blanks collapsed and trimmed, then `foldKey`.
pub fn fold_query(query: &str) -> String {
    fold_key(&squash(query))
}

/// Polish alphabetical order of display names (`text::compareNames`).
pub fn compare_names(a: &str, b: &str) -> std::cmp::Ordering {
    brulion_text::compare_names(a, b)
}

/// The byte offset of the first occurrence of `term` in folded `hay` at or after `from` that is a
/// whole token (no token character on either side); `None` when there is none or `term` is
/// empty.
pub fn index_of_token(hay: &str, term: &str, from: usize) -> Option<usize> {
    if term.is_empty() {
        return None;
    }
    let mut at = from.min(hay.len());
    while !hay.is_char_boundary(at) {
        at += 1;
    }
    while let Some(found) = hay[at..].find(term) {
        let i = at + found;
        let end = i + term.len();
        let before = hay[..i].chars().next_back().is_some_and(is_token_char);
        let after = hay[end..].chars().next().is_some_and(is_token_char);
        if !before && !after {
            return Some(i);
        }
        at = i + hay[i..].chars().next().map_or(1, char::len_utf8);
    }
    None
}

/// The first occurrence of `needle` in `hay` that starts a word (`text::isWordChar` before it).
pub fn index_of_word_start(hay: &str, needle: &str) -> Option<usize> {
    if needle.is_empty() {
        return None;
    }
    let mut at = 0;
    while let Some(found) = hay[at..].find(needle) {
        let i = at + found;
        if !hay[..i]
            .chars()
            .next_back()
            .is_some_and(brulion_text::is_word_char)
        {
            return Some(i);
        }
        at = i + hay[i..].chars().next().map_or(1, char::len_utf8);
    }
    None
}

/// Wildcard match of `text` against `pattern`: `*` is any run of characters, everything else
/// literal. Anchored at both ends, or only at the start when `prefix_only`. O(text × pattern) at
/// worst — never exponential (a `*a*a*a*…` from a note must not freeze the app).
///
/// The C++ compares UTF-16 code units; with valid text on both sides that is the same as
/// comparing characters (a literal never starts with half of a surrogate pair).
pub fn glob_match(text: &str, pattern: &str, prefix_only: bool) -> bool {
    let t: Vec<char> = text.chars().collect();
    let p: Vec<char> = pattern.chars().collect();
    let (n, m) = (t.len(), p.len());
    let (mut i, mut j) = (0usize, 0usize);
    let mut star: Option<usize> = None;
    let mut mark = 0usize;
    while i < n {
        if j < m && p[j] == '*' {
            star = Some(j);
            j += 1;
            mark = i;
        } else if j < m && p[j] == t[i] {
            i += 1;
            j += 1;
        } else if j == m && prefix_only {
            return true;
        } else if let Some(s) = star {
            j = s + 1;
            mark += 1;
            i = mark;
        } else {
            return false;
        }
    }
    while j < m && p[j] == '*' {
        j += 1;
    }
    j == m
}

/// A query's word for "the page containing the query" (`page:this`, `ref:ta`, `seite:diese`): this,
/// current, ta, ten, bieżąca, bieżący, tutaj, diese, dieser, aktuelle, hier — case- and
/// diacritic-insensitive.
pub fn is_this_page_value(value: &str) -> bool {
    matches!(
        fold_key(value.trim()).as_str(),
        "this"
            | "current"
            | "ta"
            | "ten"
            | "biezaca"
            | "biezacy"
            | "tutaj"
            | "diese"
            | "dieser"
            | "aktuelle"
            | "hier"
    )
}

/// Whitespace runs (tabs, newlines) collapsed into single spaces, trimmed.
pub fn squash(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut pending = false;
    for c in s.chars() {
        if is_space(c) {
            pending = !out.is_empty();
            continue;
        }
        if pending {
            out.push(' ');
        }
        pending = false;
        out.push(c);
    }
    out
}

// ---- excerpts, counted in UTF-16 units as the C++ counts them ----------------------------------

fn unit_is_space(u: u16) -> bool {
    !(0xD800..0xE000).contains(&u) && char::from_u32(u32::from(u)).is_some_and(is_space)
}

fn squash_units(s: &[u16]) -> String {
    squash(&String::from_utf16_lossy(s))
}

/// Do not cut between the halves of a surrogate pair.
fn safe_cut(s: &[u16], i: usize) -> usize {
    if i > 0 && i < s.len() && (0xDC00..0xE000).contains(&s[i]) {
        i + 1
    } else {
        i
    }
}

fn excerpt_around_units(line: &[u16], start: usize, end: usize, max: usize) -> String {
    let n = line.len();
    if n <= max {
        return squash_units(line);
    }
    let start = start.min(n);
    let end = end.clamp(start, n);
    let len = end - start;
    let lead = ((max - len.min(max)) as f64 * 0.35).floor() as usize;
    let before = start.min(lead);
    let mut a = start - before;
    let mut b = n.min(a + max);
    if b - a < max {
        a = b.saturating_sub(max);
    }
    if a > 0 {
        // Start at the next word unless that skips too much or reaches the match.
        let mut k = a;
        while k < start && k - a < 20 {
            if unit_is_space(line[k]) {
                a = k + 1;
                break;
            }
            k += 1;
        }
    }
    if b < n {
        let tail_start = end.max(a);
        let mut k = b as isize - 1;
        while k >= tail_start as isize && b as isize - k < 20 {
            if unit_is_space(line[k as usize]) {
                b = k as usize;
                break;
            }
            k -= 1;
        }
    }
    let a = safe_cut(line, a);
    let b = a.max(safe_cut(line, b));
    let mut out = String::new();
    if a > 0 {
        out.push('…');
    }
    out.push_str(&squash_units(&line[a..b]));
    if b < n {
        out.push('…');
    }
    out
}

fn utf16_index(text: &str, byte: usize) -> usize {
    let mut byte = byte.min(text.len());
    while !text.is_char_boundary(byte) {
        byte -= 1;
    }
    brulion_util::strings::utf16_len(&text[..byte])
}

/// Excerpt of `line` showing the bytes `start..end`: the whole squashed line when it is at most
/// `max` UTF-16 units, otherwise about `max` units around the match cut at word boundaries and
/// marked with "…".
pub fn excerpt_around(line: &str, start: usize, end: usize, max: usize) -> String {
    let units: Vec<u16> = line.encode_utf16().collect();
    excerpt_around_units(
        &units,
        utf16_index(line, start),
        utf16_index(line, end),
        max,
    )
}

fn is_blank_unit(u: u16) -> bool {
    u == u16::from(b' ') || u == u16::from(b'\t')
}

/// Length of a line's leading container syntax:
/// `^[ \t]*(?:(?:[-*+]|\d{1,9}[.)])[ \t]+(?:\[.\][ \t]+)?|#{1,6}[ \t]+|(?:>[ \t]?)+)?`.
fn line_prefix_length(line: &[u16]) -> usize {
    let n = line.len();
    let skip_blanks = |mut k: usize| {
        while k < n && is_blank_unit(line[k]) {
            k += 1;
        }
        k
    };
    let is = |k: usize, c: u8| k < n && line[k] == u16::from(c);
    let i = skip_blanks(0);
    let mut marker_end: Option<usize> = None;
    if is(i, b'-') || is(i, b'*') || is(i, b'+') {
        marker_end = Some(i + 1);
    } else {
        let mut k = i;
        while k < n && k - i < 9 && (u16::from(b'0')..=u16::from(b'9')).contains(&line[k]) {
            k += 1;
        }
        if k > i && (is(k, b'.') || is(k, b')')) {
            marker_end = Some(k + 1);
        }
    }
    if let Some(m) = marker_end
        && m < n
        && is_blank_unit(line[m])
    {
        let mut k = skip_blanks(m);
        if k + 3 < n && is(k, b'[') && is(k + 2, b']') && is_blank_unit(line[k + 3]) {
            k = skip_blanks(k + 3);
        }
        return k;
    }
    let mut h = i;
    while is(h, b'#') && h - i < 7 {
        h += 1;
    }
    if h > i && h - i <= 6 && h < n && is_blank_unit(line[h]) {
        return skip_blanks(h);
    }
    let mut q = i;
    while is(q, b'>') {
        q += 1;
        if q < n && is_blank_unit(line[q]) {
            q += 1;
        }
    }
    q
}

/// Start of a trailing block id (` ^abc-123` with the blanks before it).
fn trailing_id_start(line: &[u16]) -> Option<usize> {
    let is_id = |u: u16| u < 0x80 && ((u as u8).is_ascii_alphanumeric() || u == u16::from(b'-'));
    let mut k = line.len();
    while k > 0 && is_blank_unit(line[k - 1]) {
        k -= 1;
    }
    let id_end = k;
    while k > 0 && is_id(line[k - 1]) {
        k -= 1;
    }
    if k == id_end || k == 0 || line[k - 1] != u16::from(b'^') {
        return None;
    }
    k -= 1;
    if k == 0 || !is_blank_unit(line[k - 1]) {
        return None;
    }
    while k > 0 && is_blank_unit(line[k - 1]) {
        k -= 1;
    }
    Some(k)
}

/// [`excerpt_around`] without the line's Markdown container syntax (indentation, `- [ ]`, `## `,
/// `> `) and without a trailing block id (` ^abc123`).
pub fn line_excerpt(line: &str, start: usize, end: usize, max: usize) -> String {
    line_excerpt_units(line, utf16_index(line, start), utf16_index(line, end), max)
}

/// [`line_excerpt`] of the match `start..end` given in UTF-16 units of `line` (as the C++
/// computes it where a match was found in another spelling of the line).
pub fn line_excerpt_units(line: &str, start: usize, end: usize, max: usize) -> String {
    let units: Vec<u16> = line.encode_utf16().collect();
    let mut cut = line_prefix_length(&units);
    if cut > start {
        cut = 0;
    }
    let mut body = &units[cut..];
    if let Some(id) = trailing_id_start(body)
        && id as isize >= end as isize - cut as isize
    {
        body = &body[..id];
    }
    // The C++ passes start − cut and end − cut as signed numbers; excerptAround clamps them at 0.
    let s = start.saturating_sub(cut);
    let e = end.saturating_sub(cut);
    excerpt_around_units(body, s, e, max)
}

/// Excerpt of the start of a text (a hit without a located match): squashed, cut at a space
/// after 60 % of `max` UTF-16 units (else at `max`) and marked with "…".
pub fn excerpt_start(text: &str, max: usize) -> String {
    let s = squash(text);
    let units: Vec<u16> = s.encode_utf16().collect();
    if units.len() <= max {
        return s;
    }
    // QString::lastIndexOf(' ', max): backwards from index `max` (inclusive).
    let from = max.min(units.len() - 1);
    let mut b: isize = -1;
    for k in (0..=from).rev() {
        if units[k] == u16::from(b' ') {
            b = k as isize;
            break;
        }
    }
    let b = if (b as f64) < max as f64 * 0.6 {
        max
    } else {
        b as usize
    };
    let mut out = String::from_utf16_lossy(&units[..safe_cut(&units, b)]);
    out.push('…');
    out
}
