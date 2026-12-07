//! Fuzzy matching and shortcut key cap formatting (`src/app/ui/texthelper.cpp`): the fzf-like
//! subsequence scorer used by [`crate::folderchoices`] and the command palette.
//!
//! Positions in [`FuzzyMatch::positions`] are UTF-8 byte offsets into the original text (R5).

use brulion_text::{FoldedText, fold_key, fold_key_with_map, is_word_char};
use brulion_util::strings::utf16_len;
use brulion_util::unicode::is_digit;

const SCORE_MATCH: i32 = 16;
const GAP_START: i32 = -3;
const GAP_EXTENSION: i32 = -1;
const BONUS_BOUNDARY: i32 = 8;
const BONUS_CAMEL: i32 = 7;
const BONUS_CONSECUTIVE: i32 = 5;
const FIRST_CHAR_MULTIPLIER: i32 = 2;
const MAX_TEXT_LENGTH: usize = 1024;
const NEG_INF: i32 = i32::MIN / 4;

/// Result of [`fuzzy_match`]: positive score when matched (0 = no match) and matched UTF-8 byte
/// offsets in the original text.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FuzzyMatch {
    pub score: i32,
    pub positions: Vec<usize>,
}

/// One ranked item returned by [`fuzzy_rank_list`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FuzzyRanked {
    pub index: usize,
    pub score: i32,
    pub positions: Vec<usize>,
}

fn is_separator(c: char) -> bool {
    !is_word_char(c)
}

fn is_subsequence(needle: &[char], haystack: &[char]) -> bool {
    let mut i = 0;
    for &h in haystack {
        if i < needle.len() && h == needle[i] {
            i += 1;
        }
    }
    i == needle.len()
}

fn position_bonuses(folded: &FoldedText, folded_offsets: &[usize], text: &str) -> Vec<i32> {
    let n = folded_offsets.len();
    let mut bonus = vec![0; n];
    if n == 0 {
        return bonus;
    }
    bonus[0] = BONUS_BOUNDARY;
    for j in 1..n {
        let o = folded.to_original(folded_offsets[j]);
        let po = folded.to_original(folded_offsets[j - 1]);
        if po == o {
            bonus[j] = bonus[j - 1];
            continue;
        }
        let cur = text.get(o..).and_then(|s| s.chars().next()).unwrap_or('\0');
        let prev = text
            .get(po..)
            .and_then(|s| s.chars().next())
            .unwrap_or('\0');
        if is_separator(prev) && !is_separator(cur) {
            bonus[j] = BONUS_BOUNDARY;
        } else if prev.is_lowercase() && cur.is_uppercase() {
            bonus[j] = BONUS_CAMEL;
        } else if !is_digit(prev) && is_digit(cur) {
            bonus[j] = BONUS_CAMEL / 2;
        }
    }
    bonus
}

/// Case- and diacritic-insensitive fuzzy subsequence match (`ui::fuzzyMatch`).
///
/// An empty (or whitespace-only) query returns `score = 1` with empty positions. Matched
/// positions are deduplicated UTF-8 byte offsets in `text` (R5).
pub fn fuzzy_match(query: &str, text: &str) -> FuzzyMatch {
    let q_str: String = fold_key(query)
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    if q_str.is_empty() {
        return FuzzyMatch {
            score: 1,
            positions: Vec::new(),
        };
    }
    let q: Vec<char> = q_str.chars().collect();
    let folded = fold_key_with_map(text);
    let mut f_chars = Vec::new();
    let mut f_offsets = Vec::new();
    for (byte_idx, c) in folded.text.char_indices().take(MAX_TEXT_LENGTH) {
        f_chars.push(c);
        f_offsets.push(byte_idx);
    }
    let n = f_chars.len();
    let m = q.len();
    if m > n || !is_subsequence(&q, &f_chars) {
        return FuzzyMatch::default();
    }

    let bonus = position_bonuses(&folded, &f_offsets, text);
    let mut score = vec![NEG_INF; m * n];
    let mut from = vec![usize::MAX; m * n];
    let at = |i: usize, j: usize| i * n + j;

    for (j, (&fc, &b)) in f_chars.iter().zip(&bonus).enumerate() {
        if fc == q[0] {
            score[at(0, j)] = SCORE_MATCH + b * FIRST_CHAR_MULTIPLIER;
        }
    }
    for (i, &qc) in q.iter().enumerate().skip(1) {
        let mut best = NEG_INF;
        let mut best_k = usize::MAX;
        for j in i..n {
            if j >= 2 {
                let extended = if best == NEG_INF {
                    NEG_INF
                } else {
                    best + GAP_EXTENSION
                };
                let prev_score = score[at(i - 1, j - 2)];
                let opened = if prev_score == NEG_INF {
                    NEG_INF
                } else {
                    prev_score + GAP_START
                };
                if opened >= extended {
                    best = opened;
                    best_k = j - 2;
                } else {
                    best = extended;
                }
            }
            if f_chars[j] != qc {
                continue;
            }
            let mut candidate = NEG_INF;
            let mut k = usize::MAX;
            let consecutive = score[at(i - 1, j - 1)];
            if consecutive != NEG_INF {
                candidate = consecutive + BONUS_CONSECUTIVE;
                k = j - 1;
            }
            if best != NEG_INF && best > candidate {
                candidate = best;
                k = best_k;
            }
            if candidate == NEG_INF {
                continue;
            }
            score[at(i, j)] = candidate + SCORE_MATCH + bonus[j];
            from[at(i, j)] = k;
        }
    }

    let mut best_score = NEG_INF;
    let mut best_j = None;
    for (offset, &s) in score[at(m - 1, m - 1)..at(m - 1, n)].iter().enumerate() {
        if s > best_score {
            best_score = s;
            best_j = Some(m - 1 + offset);
        }
    }
    let Some(mut cur_j) = best_j else {
        return FuzzyMatch::default();
    };

    let mut folded_positions = vec![0; m];
    for (i, slot) in folded_positions.iter_mut().enumerate().rev() {
        *slot = cur_j;
        cur_j = from[at(i, cur_j)];
    }
    let mut positions = Vec::with_capacity(m);
    for p in folded_positions {
        let o = folded.to_original(f_offsets[p]);
        if positions.last().copied() != Some(o) {
            positions.push(o);
        }
    }
    if folded.text == q_str {
        best_score += SCORE_MATCH;
    } else if folded.text.starts_with(&q_str) {
        best_score += SCORE_MATCH / 2;
    }
    FuzzyMatch {
        score: best_score.max(1),
        positions,
    }
}

/// Rank `texts` against `query` (with optional `secondary` strings scored at half weight),
/// stable-sorted by descending score then ascending length, truncated to `limit` (`0` = no limit).
pub fn fuzzy_rank_list(
    query: &str,
    texts: &[String],
    limit: usize,
    secondary: &[String],
) -> Vec<FuzzyRanked> {
    struct Ranked {
        index: usize,
        score: i32,
        length: usize,
        positions: Vec<usize>,
    }

    let empty_query = query.trim().is_empty();
    let mut ranked = Vec::new();
    for (i, text) in texts.iter().enumerate() {
        if empty_query {
            ranked.push(Ranked {
                index: i,
                score: 0,
                length: 0,
                positions: Vec::new(),
            });
            continue;
        }
        let mut m = fuzzy_match(query, text);
        if let Some(sec) = secondary.get(i)
            && !sec.is_empty()
        {
            let other = fuzzy_match(query, sec);
            if other.score / 2 > m.score {
                m = FuzzyMatch {
                    score: other.score / 2,
                    positions: Vec::new(),
                };
            }
        }
        if m.score > 0 {
            ranked.push(Ranked {
                index: i,
                score: m.score,
                length: utf16_len(text),
                positions: m.positions,
            });
        }
    }
    if !empty_query {
        ranked.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.length.cmp(&b.length)));
    }
    if limit > 0 && ranked.len() > limit {
        ranked.truncate(limit);
    }
    ranked
        .into_iter()
        .map(|r| FuzzyRanked {
            index: r.index,
            score: r.score,
            positions: r.positions,
        })
        .collect()
}

/// Split a portable shortcut sequence into key-cap labels (`"Alt+Up"` -> `["Alt", "↑"]`,
/// `"Ctrl++"` -> `["Ctrl", "+"]`; `TextHelper::shortcutKeys`).
pub fn shortcut_keys(sequence: &str) -> Vec<String> {
    if sequence.is_empty() {
        return Vec::new();
    }
    let parts: Vec<&str> = sequence.split('+').collect();
    let mut out = Vec::with_capacity(parts.len());
    let mut i = 0;
    while i < parts.len() {
        if parts[i].is_empty() && i + 1 < parts.len() && parts[i + 1].is_empty() {
            out.push("+".to_owned());
            i += 2;
        } else {
            if !parts[i].is_empty() {
                let cap = match parts[i] {
                    "Up" => "↑",
                    "Down" => "↓",
                    "Left" => "←",
                    "Right" => "→",
                    other => other,
                };
                out.push(cap.to_owned());
            }
            i += 1;
        }
    }
    out
}
