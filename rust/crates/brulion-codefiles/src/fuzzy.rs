//! The fuzzy matcher of a project's files (`codefiles/fuzzy.h`): the file picker and a thread's
//! @-mentions rank paths with it. The query's characters must appear in the path in order (case
//! and Latin marks ignored, one UTF-16 unit for one: "zolw" finds "Żółw.md"); the best way of
//! matching them is scored by dynamic programming, as fzf does — separators, word starts, camel
//! humps, consecutive runs, a typed capital, the base name's hits first. The scoring walks UTF-16
//! units as the C++ does (scores are the C++'s); positions come back as byte offsets.

use std::sync::OnceLock;

use crate::qchar::{self, units};

const SCORE_MATCH: i32 = 16;
const GAP_START: i32 = -3;
const GAP_EXTENSION: i32 = -1;
const BONUS_SEPARATOR: i32 = 10;
const BONUS_BOUNDARY: i32 = 8;
const BONUS_CAMEL: i32 = 7;
const BONUS_CONSECUTIVE: i32 = 4;
const FIRST_CHAR_MULTIPLIER: i32 = 2;
const BONUS_CASE: i32 = 2;
const NAME_BONUS: i32 = 48;
const NAME_PREFIX_BONUS: i32 = 32;
const NAME_EXACT_BONUS: i32 = 64;
const SCORE_BASE: i32 = 1000;
const NEG_INF: i32 = -1_000_000;

/// The longest query that matches anything, and the longest path matched (UTF-16 units).
pub const MAX_QUERY_LENGTH: usize = 64;
pub const MAX_PATH_LENGTH: usize = 512;

const TABLE_END: u16 = 0x250;

fn fold_table() -> &'static [u16; TABLE_END as usize] {
    static TABLE: OnceLock<[u16; TABLE_END as usize]> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut t = [0u16; TABLE_END as usize];
        for c in 0..TABLE_END {
            t[usize::from(c)] = if c < 0x80 {
                if (u16::from(b'A')..=u16::from(b'Z')).contains(&c) {
                    c + 32
                } else {
                    c
                }
            } else {
                let folded = brulion_text::fold_key(&qchar::text(&[c]));
                let f = units(&folded);
                if f.len() == 1 {
                    f[0]
                } else {
                    qchar::to_lower(c)
                }
            };
        }
        t
    })
}

/// One UTF-16 unit folded for matching: lower case, a Latin letter without its marks (ż → z,
/// Ł → l, É → e); one unit for one.
pub fn fold_unit(c: u16) -> u16 {
    if c < TABLE_END {
        return fold_table()[usize::from(c)];
    }
    if (0xD800..0xE000).contains(&c) {
        return c;
    }
    qchar::to_lower(c)
}

/// A query ready for matching.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FuzzyQuery {
    /// Folded, without spaces (UTF-16 units).
    folded: Vec<u16>,
    /// The same units as typed (the case bonus).
    typed: Vec<u16>,
    /// It has a "/" (matched against the whole path).
    has_slash: bool,
}

impl FuzzyQuery {
    pub fn is_empty(&self) -> bool {
        self.folded.is_empty()
    }

    pub fn has_slash(&self) -> bool {
        self.has_slash
    }

    /// The folded query as text.
    pub fn folded(&self) -> String {
        qchar::text(&self.folded)
    }
}

pub fn prepare_query(query: &str) -> FuzzyQuery {
    let mut q = FuzzyQuery::default();
    for c in units(query) {
        if qchar::is_space(c) {
            continue;
        }
        q.typed.push(c);
        q.folded.push(fold_unit(c));
        if c == u16::from(b'/') {
            q.has_slash = true;
        }
    }
    q
}

/// A match.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FuzzyMatch {
    /// 0: no match; higher is better.
    pub score: i32,
    /// The matched characters' byte offsets in the path, ascending.
    pub positions: Vec<usize>,
    /// Every character matched in the base name.
    pub in_name: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CharClass {
    Separator,
    Delimiter,
    Lower,
    Upper,
    Digit,
    Letter,
    Other,
}

fn class_of(c: u16) -> CharClass {
    if c == u16::from(b'/') || c == u16::from(b'\\') {
        return CharClass::Separator;
    }
    if c < 0x80 {
        let b = c as u8;
        return match b {
            b'a'..=b'z' => CharClass::Lower,
            b'A'..=b'Z' => CharClass::Upper,
            b'0'..=b'9' => CharClass::Digit,
            b'_' | b'-' | b'.' | b' ' | b':' | b',' | b';' | b'+' => CharClass::Delimiter,
            _ => CharClass::Other,
        };
    }
    if qchar::is_lower(c) {
        CharClass::Lower
    } else if qchar::is_upper(c) {
        CharClass::Upper
    } else if qchar::is_digit(c) {
        CharClass::Digit
    } else if qchar::is_letter(c) || qchar::is_mark(c) {
        CharClass::Letter
    } else if qchar::is_space(c) {
        CharClass::Delimiter
    } else {
        CharClass::Other
    }
}

fn is_word_class(c: CharClass) -> bool {
    matches!(
        c,
        CharClass::Lower | CharClass::Upper | CharClass::Digit | CharClass::Letter
    )
}

fn bonus_for(prev: CharClass, cur: CharClass) -> i32 {
    if !is_word_class(cur) {
        return 0;
    }
    match prev {
        CharClass::Separator => BONUS_SEPARATOR,
        CharClass::Delimiter | CharClass::Other => BONUS_BOUNDARY,
        CharClass::Lower => {
            if matches!(cur, CharClass::Upper | CharClass::Digit) {
                BONUS_CAMEL
            } else {
                0
            }
        }
        CharClass::Upper | CharClass::Letter => {
            if cur == CharClass::Digit {
                BONUS_CAMEL
            } else {
                0
            }
        }
        CharClass::Digit => {
            if cur != CharClass::Digit {
                BONUS_CAMEL
            } else {
                0
            }
        }
    }
}

/// Is `q` a subsequence of `path` folded, from `start`? The first and the last column a match
/// can use.
fn window(q: &[u16], path: &[u16], start: usize) -> Option<(usize, usize)> {
    let (n, m) = (path.len(), q.len());
    let mut i = 0;
    let mut first = None;
    let mut j = start;
    while j < n && i < m {
        if fold_unit(path[j]) == q[i] {
            if i == 0 {
                first = Some(j);
            }
            i += 1;
        }
        j += 1;
    }
    if i < m {
        return None;
    }
    let first = first?;
    let mut last = n - 1;
    while last > first && fold_unit(path[last]) != q[m - 1] {
        last -= 1;
    }
    Some((first, last))
}

/// The best score of the query in path[lo ..= hi], its positions (UTF-16) when asked.
fn best(
    query: &FuzzyQuery,
    path: &[u16],
    lo: usize,
    hi: usize,
    positions: Option<&mut Vec<usize>>,
) -> Option<i32> {
    let q = &query.folded;
    let m = q.len();
    let w = hi - lo + 1;
    if w < m {
        return None;
    }
    let mut score = vec![NEG_INF; m * w];
    let mut from = vec![-1i32; if positions.is_some() { m * w } else { 0 }];
    let mut bonus = vec![0i32; w];
    let mut folded = vec![0u16; w];
    let mut prev = if lo > 0 {
        class_of(path[lo - 1])
    } else {
        CharClass::Separator
    };
    for j in 0..w {
        let c = path[lo + j];
        let cls = class_of(c);
        bonus[j] = bonus_for(prev, cls);
        folded[j] = fold_unit(c);
        prev = cls;
    }
    let at = |i: usize, j: usize| i * w + j;
    for i in 0..m {
        let want = q[i];
        let typed = query.typed[i];
        let case_typed = qchar::is_upper(typed);
        let mut carry = NEG_INF;
        let mut carry_from: i32 = -1;
        let end = w - (m - 1 - i);
        for j in i..end {
            if i > 0 && j >= 2 {
                let prev_score = score[at(i - 1, j - 2)];
                let opened = if prev_score == NEG_INF {
                    NEG_INF
                } else {
                    prev_score + GAP_START
                };
                let extended = if carry == NEG_INF {
                    NEG_INF
                } else {
                    carry + GAP_EXTENSION
                };
                if opened >= extended && opened != NEG_INF {
                    carry = opened;
                    carry_from = (j - 2) as i32;
                } else {
                    carry = extended;
                }
            }
            if folded[j] != want {
                continue;
            }
            let b = bonus[j];
            let case_bonus = if case_typed && path[lo + j] == typed {
                BONUS_CASE
            } else {
                0
            };
            if i == 0 {
                score[at(0, j)] = SCORE_MATCH + b * FIRST_CHAR_MULTIPLIER + case_bonus;
                continue;
            }
            let mut candidate = NEG_INF;
            let mut k: i32 = -1;
            if j >= 1 {
                let consecutive = score[at(i - 1, j - 1)];
                if consecutive != NEG_INF {
                    candidate = consecutive + BONUS_CONSECUTIVE;
                    k = (j - 1) as i32;
                }
            }
            if carry != NEG_INF && carry > candidate {
                candidate = carry;
                k = carry_from;
            }
            if candidate == NEG_INF {
                continue;
            }
            score[at(i, j)] = candidate + SCORE_MATCH + b + case_bonus;
            if !from.is_empty() {
                from[at(i, j)] = k;
            }
        }
    }
    let mut top = NEG_INF;
    let mut top_j: Option<usize> = None;
    for j in m - 1..w {
        if score[at(m - 1, j)] > top {
            top = score[at(m - 1, j)];
            top_j = Some(j);
        }
    }
    let top_j = top_j?;
    if let Some(positions) = positions {
        positions.clear();
        positions.resize(m, 0);
        let mut j = top_j as i32;
        for i in (0..m).rev() {
            if j < 0 {
                break;
            }
            positions[i] = lo + j as usize;
            j = from[at(i, j as usize)];
        }
    }
    Some(top)
}

fn folded_equals(a: &[u16], folded: &[u16]) -> bool {
    a.len() == folded.len() && a.iter().zip(folded).all(|(&x, &y)| fold_unit(x) == y)
}

/// The score over UTF-16 units, the positions (UTF-16) when asked.
pub(crate) fn score_units(
    query: &FuzzyQuery,
    path: &[u16],
    name_start: usize,
    mut positions: Option<&mut Vec<usize>>,
    in_name: Option<&mut bool>,
) -> i32 {
    if query.is_empty() {
        return 1;
    }
    let (n, m) = (path.len(), query.folded.len());
    if m > MAX_QUERY_LENGTH || n > MAX_PATH_LENGTH || m > n {
        return 0;
    }
    let Some((lo, hi)) = window(&query.folded, path, 0) else {
        return 0;
    };
    let name_start = name_start.min(n);
    let mut found = None;
    let mut extra = 0;
    if !query.has_slash
        && name_start < n
        && let Some((name_lo, name_hi)) = window(&query.folded, path, name_start)
    {
        found = best(query, path, name_lo, name_hi, positions.as_deref_mut());
        if found.is_some() {
            if let Some(in_name) = in_name {
                *in_name = true;
            }
            let name = &path[name_start..];
            let dot = name
                .iter()
                .rposition(|&c| c == u16::from(b'.'))
                .filter(|&d| d > 0);
            let stem = dot.map_or(name, |d| &name[..d]);
            extra = NAME_BONUS;
            if folded_equals(name, &query.folded) || folded_equals(stem, &query.folded) {
                extra += NAME_EXACT_BONUS;
            } else if name.len() >= m && folded_equals(&name[..m], &query.folded) {
                extra += NAME_PREFIX_BONUS;
            }
        }
    }
    if found.is_none() {
        found = best(query, path, lo, hi, positions);
    }
    match found {
        None => 0,
        Some(f) => (SCORE_BASE + f + extra - (n / 16) as i32).max(1),
    }
}

/// `query` against a relative path whose base name starts at byte `name_start` (0 for a path
/// without a "/"). An empty query matches everything with score 1 and no positions.
pub fn match_path(query: &FuzzyQuery, path: &str, name_start: usize) -> FuzzyMatch {
    let u = units(path);
    let mut positions = Vec::new();
    let mut in_name = false;
    let score = score_units(
        query,
        &u,
        qchar::unit_at(path, name_start),
        Some(&mut positions),
        Some(&mut in_name),
    );
    if score == 0 {
        return FuzzyMatch::default();
    }
    FuzzyMatch {
        score,
        positions: positions.iter().map(|&p| qchar::byte_at(path, p)).collect(),
        in_name,
    }
}

/// [`match_path`]'s score alone (0: none) — the fast pass over a whole index.
pub fn score_path(query: &FuzzyQuery, path: &str, name_start: usize) -> i32 {
    score_units(
        query,
        &units(path),
        qchar::unit_at(path, name_start),
        None,
        None,
    )
}
