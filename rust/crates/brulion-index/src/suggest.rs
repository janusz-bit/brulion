//! Ranking of page suggestions (`[[` completion, the quick switcher) and the bounded edit
//! distance the full-text index shares (`suggest_p.h`). Names and queries are folded
//! (`text::foldKey`).
//!
//! The C++ measures and compares in UTF-16 code units (an emoji is two; a word cut to the query's
//! length may end inside one); so does this module, on the names' UTF-16 units, so ranks and
//! distances are the C++'s.

use crate::textutil::is_token_char;

/// Match quality of a name against a query (higher is better).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum NameRank {
    None = 0,
    /// The query's characters occur in order, spread out.
    Fuzzy = 1,
    /// One or two typos in a word's beginning, or in-order characters close together.
    FuzzyClose = 2,
    /// The query occurs inside a word.
    Contains = 3,
    /// A word of the name starts with the query (or every query word starts one).
    WordPrefix = 4,
    /// The name starts with the query.
    Prefix = 5,
    Exact = 6,
}

/// Optimal-string-alignment distance (insert, delete, substitute, swap of adjacent units)
/// between `a` and `b`, or `max + 1` as soon as it exceeds `max`.
pub fn bounded_edit_distance_units(a: &[u16], b: &[u16], max: usize) -> usize {
    let (n, m) = (a.len(), b.len());
    if n.abs_diff(m) > max {
        return max + 1;
    }
    if a == b {
        return 0;
    }
    let w = m + 1;
    let mut buf = vec![0usize; 3 * w];
    let (mut prev2, mut prev, mut cur) = (0usize, w, 2 * w);
    for j in 0..=m {
        buf[prev + j] = j;
    }
    for i in 1..=n {
        buf[cur] = i;
        let mut row_min = i;
        for j in 1..=m {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            let mut v = (buf[prev + j] + 1)
                .min(buf[cur + j - 1] + 1)
                .min(buf[prev + j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                v = v.min(buf[prev2 + j - 2] + 1);
            }
            buf[cur + j] = v;
            row_min = row_min.min(v);
        }
        if row_min > max {
            return max + 1;
        }
        let oldest = prev2;
        prev2 = prev;
        prev = cur;
        cur = oldest;
    }
    buf[prev + m].min(max + 1)
}

/// [`bounded_edit_distance_units`] of two strings (their UTF-16 units).
pub fn bounded_edit_distance(a: &str, b: &str, max: usize) -> usize {
    let a: Vec<u16> = a.encode_utf16().collect();
    let b: Vec<u16> = b.encode_utf16().collect();
    bounded_edit_distance_units(&a, &b, max)
}

fn find_units(hay: &[u16], needle: &[u16], from: usize) -> Option<usize> {
    if needle.is_empty() {
        return Some(from.min(hay.len()));
    }
    if needle.len() > hay.len() {
        return None;
    }
    (from..=hay.len() - needle.len()).find(|&i| hay[i..].starts_with(needle))
}

fn code_point_before(s: &[u16], i: usize) -> u32 {
    if i == 0 || i > s.len() {
        return 0;
    }
    let lo = s[i - 1];
    if (0xDC00..0xE000).contains(&lo) && i >= 2 && (0xD800..0xDC00).contains(&s[i - 2]) {
        return 0x10000 + ((u32::from(s[i - 2]) - 0xD800) << 10) + (u32::from(lo) - 0xDC00);
    }
    u32::from(lo)
}

fn token_cp(cp: u32) -> bool {
    char::from_u32(cp).is_some_and(is_token_char)
}

/// Words (runs of token characters) of UTF-16 text, as unit ranges.
fn for_each_word_units(s: &[u16], mut f: impl FnMut(&[u16]) -> bool) -> bool {
    let mut start: Option<usize> = None;
    let mut i = 0;
    while i < s.len() {
        let (cp, len) = if (0xD800..0xDC00).contains(&s[i])
            && i + 1 < s.len()
            && (0xDC00..0xE000).contains(&s[i + 1])
        {
            (
                0x10000 + ((u32::from(s[i]) - 0xD800) << 10) + (u32::from(s[i + 1]) - 0xDC00),
                2,
            )
        } else {
            (u32::from(s[i]), 1)
        };
        if token_cp(cp) {
            if start.is_none() {
                start = Some(i);
            }
        } else if let Some(st) = start.take()
            && !f(&s[st..i])
        {
            return false;
        }
        i += len;
    }
    match start {
        Some(st) => f(&s[st..]),
        None => true,
    }
}

/// Span of the shortest greedy in-order occurrence of `q`'s units in `name`.
fn subsequence_span(name: &[u16], q: &[u16]) -> Option<usize> {
    let mut start = 0;
    let mut j = 0;
    for (i, &u) in name.iter().enumerate() {
        if j >= q.len() {
            break;
        }
        if u != q[j] {
            continue;
        }
        if j == 0 {
            start = i;
        }
        j += 1;
        if j == q.len() {
            return Some(i - start + 1);
        }
    }
    None
}

fn occurs_at_word_start(name: &[u16], q: &[u16]) -> bool {
    let mut from = 0;
    while let Some(i) = find_units(name, q, from) {
        if i == 0 || !token_cp(code_point_before(name, i)) {
            return true;
        }
        from = i + 1;
        if from > name.len() {
            break;
        }
    }
    false
}

/// A folded query prepared for ranking many names ([`rank_name_with`]).
#[derive(Debug, Clone, Default)]
pub struct RankQuery {
    units: Vec<u16>,
    words: Vec<Vec<u16>>,
}

impl RankQuery {
    pub fn new(q: &str) -> Self {
        let units: Vec<u16> = q.encode_utf16().collect();
        let mut words = Vec::new();
        if !units.is_empty() {
            for_each_word_units(&units, |w| {
                words.push(w.to_vec());
                true
            });
        }
        RankQuery { units, words }
    }
    pub fn is_empty(&self) -> bool {
        self.units.is_empty()
    }
}

/// Rank of a folded `name` for the folded, non-empty query `q`.
pub fn rank_name(name: &str, q: &str) -> NameRank {
    rank_name_with(name, &RankQuery::new(q))
}

/// [`rank_name`] with the query prepared once for all the names ranked for it.
pub fn rank_name_with(name: &str, q: &RankQuery) -> NameRank {
    let name: Vec<u16> = name.encode_utf16().collect();
    rank_units(&name, q)
}

/// [`rank_name_with`] of a name already in UTF-16 units.
pub fn rank_units(name: &[u16], query: &RankQuery) -> NameRank {
    let q = &query.units[..];
    if q.is_empty() || name.is_empty() {
        return NameRank::None;
    }
    if name == q {
        return NameRank::Exact;
    }
    if name.starts_with(q) {
        return NameRank::Prefix;
    }
    if find_units(name, q, 0).is_some() {
        return if occurs_at_word_start(name, q) {
            NameRank::WordPrefix
        } else {
            NameRank::Contains
        };
    }
    if query.words.len() > 1 {
        let all = query
            .words
            .iter()
            .all(|qw| !for_each_word_units(name, |w| !w.starts_with(qw)));
        if all {
            return NameRank::WordPrefix;
        }
    }
    if q.len() >= 4 {
        let max = if q.len() >= 7 { 2 } else { 1 };
        let close = !for_each_word_units(name, |w| {
            bounded_edit_distance_units(q, &w[..w.len().min(q.len())], max) > max
                && bounded_edit_distance_units(q, w, max) > max
        });
        if close {
            return NameRank::FuzzyClose;
        }
    }
    if q.len() >= 2
        && let Some(span) = subsequence_span(name, q)
    {
        return if span <= q.len() * 2 {
            NameRank::FuzzyClose
        } else {
            NameRank::Fuzzy
        };
    }
    NameRank::None
}
