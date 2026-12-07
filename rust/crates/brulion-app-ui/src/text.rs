//! Text utilities for the UI: diacritic folding, fzf-like fuzzy matching & ranking, match markup,
//! shortcut key caps, link hover & find highlight, coloured highlights, and page icons
//! (`src/app/ui/texthelper.{h,cpp}`).
//!
//! Positions are UTF-8 byte offsets (docs/RUST.md R5).

use brulion_markdown::{
    HighlightColor, InlineRenderer, PageIconKind, highlight_color_name, highlight_tint,
    highlight_written_color, parse_highlight_color_name, parse_page_icon,
};
use brulion_text::{fold_key, fold_key_with_map, is_word_char};
use brulion_util::strings::utf16_len;
use brulion_util::unicode::{is_digit, is_space};

const SCORE_MATCH: i32 = 16;
const GAP_START: i32 = -3;
const GAP_EXTENSION: i32 = -1;
const BONUS_BOUNDARY: i32 = 8;
const BONUS_CAMEL: i32 = 7;
const BONUS_CONSECUTIVE: i32 = 5;
const FIRST_CHAR_MULTIPLIER: i32 = 2;
const MAX_TEXT_LENGTH: usize = 1024;
const NEG_INF: i32 = i32::MIN / 4;

/// Result of [`fuzzy_match`]: score (`0` = no match) and matched UTF-8 byte offsets in the
/// original text, ascending.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FuzzyMatch {
    pub score: i32,
    pub positions: Vec<usize>,
}

/// One entry of [`fuzzy_rank_list`]: index in `texts`, score, and matched byte offsets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FuzzyRanked {
    pub index: usize,
    pub score: i32,
    pub positions: Vec<usize>,
}

/// Result of [`set_highlight`]: edited text, UTF-8 byte selection `[from, to)`, and whether
/// anything changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HighlightResult {
    pub text: String,
    pub from: usize,
    pub to: usize,
    pub changed: bool,
}

/// Result of [`page_icon`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageIconResult {
    /// `"emoji"`, `"app"`, or `""`.
    pub kind: &'static str,
    pub name: String,
}

/// One entry of [`highlight_colors`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HighlightColorEntry {
    pub name: &'static str,
    pub tint: &'static str,
    pub written: &'static str,
}

fn is_separator(c: char) -> bool {
    !is_word_char(c)
}

fn key_cap(key: &str) -> &str {
    match key {
        "Up" => "↑",
        "Down" => "↓",
        "Left" => "←",
        "Right" => "→",
        _ => key,
    }
}

fn is_subsequence(needle: &[char], haystack: &[char]) -> bool {
    let mut i = 0;
    for &c in haystack {
        if i >= needle.len() {
            break;
        }
        if c == needle[i] {
            i += 1;
        }
    }
    i == needle.len()
}

fn position_bonuses(orig_offsets: &[usize], text: &str) -> Vec<i32> {
    if orig_offsets.is_empty() {
        return Vec::new();
    }
    let mut bonus = vec![0i32; orig_offsets.len()];
    bonus[0] = BONUS_BOUNDARY;
    let mut prev_bonus = BONUS_BOUNDARY;
    for (slot, pair) in bonus[1..].iter_mut().zip(orig_offsets.windows(2)) {
        let po = pair[0];
        let o = pair[1];
        let val = if po == o {
            prev_bonus
        } else {
            let cur = text.get(o..).and_then(|s| s.chars().next());
            let prev = text.get(po..).and_then(|s| s.chars().next());
            match (prev, cur) {
                (Some(prev), Some(cur)) if is_separator(prev) && !is_separator(cur) => {
                    BONUS_BOUNDARY
                }
                (Some(prev), Some(cur)) if prev.is_lowercase() && cur.is_uppercase() => BONUS_CAMEL,
                (Some(prev), Some(cur)) if !is_digit(prev) && is_digit(cur) => BONUS_CAMEL / 2,
                _ => 0,
            }
        };
        *slot = val;
        prev_bonus = val;
    }
    bonus
}

/// Fzf-like fuzzy match (case- and diacritic-insensitive). Spaces in `query` are ignored; an
/// empty/whitespace-only query scores `1` with empty positions. Returned positions are UTF-8 byte
/// offsets into `text`.
pub fn fuzzy_match(query: &str, text: &str) -> FuzzyMatch {
    let q_str: String = fold_key(query).chars().filter(|&c| !is_space(c)).collect();
    let q: Vec<char> = q_str.chars().collect();
    if q.is_empty() {
        return FuzzyMatch {
            score: 1,
            positions: Vec::new(),
        };
    }
    let folded = fold_key_with_map(text);
    let mut f_chars = Vec::with_capacity(folded.text.len().min(MAX_TEXT_LENGTH));
    let mut f_orig = Vec::with_capacity(folded.text.len().min(MAX_TEXT_LENGTH));
    for (byte_idx, c) in folded.text.char_indices().take(MAX_TEXT_LENGTH) {
        f_chars.push(c);
        f_orig.push(folded.to_original(byte_idx));
    }
    let n = f_chars.len();
    let m = q.len();
    if m > n || !is_subsequence(&q, &f_chars) {
        return FuzzyMatch::default();
    }

    let bonus = position_bonuses(&f_orig, text);
    let mut score = vec![NEG_INF; m * n];
    let mut from = vec![-1isize; m * n];
    let at = |i: usize, j: usize| i * n + j;

    for (j, (&ch, &b)) in f_chars.iter().zip(&bonus).enumerate() {
        if ch == q[0] {
            score[at(0, j)] = SCORE_MATCH + b * FIRST_CHAR_MULTIPLIER;
        }
    }
    for (i, &qi) in q.iter().enumerate().skip(1) {
        let mut best = NEG_INF;
        let mut best_k: isize = -1;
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
                    best_k = (j - 2) as isize;
                } else {
                    best = extended;
                }
            }
            if f_chars[j] != qi {
                continue;
            }
            let mut candidate = NEG_INF;
            let mut k: isize = -1;
            let consecutive = score[at(i - 1, j - 1)];
            if consecutive != NEG_INF {
                candidate = consecutive + BONUS_CONSECUTIVE;
                k = (j - 1) as isize;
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
    let mut best_j: Option<usize> = None;
    for (j, &s) in score[at(m - 1, 0)..at(m - 1, n)]
        .iter()
        .enumerate()
        .skip(m - 1)
    {
        if s > best_score {
            best_score = s;
            best_j = Some(j);
        }
    }
    let Some(mut cur_j) = best_j else {
        return FuzzyMatch::default();
    };

    let mut folded_positions = vec![0usize; m];
    for (i, slot) in folded_positions.iter_mut().enumerate().rev() {
        *slot = cur_j;
        if i > 0 {
            cur_j = from[at(i, cur_j)] as usize;
        }
    }
    let mut positions = Vec::with_capacity(m);
    for p in folded_positions {
        let o = f_orig[p];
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

/// Search key: lower case without diacritics (`"Zażółć"` → `"zazolc"`).
pub fn fold(text: &str) -> String {
    fold_key(text)
}

/// Fuzzy score of `query` against `text` (`0` when it does not match; `1` for an empty query).
pub fn fuzzy_score(query: &str, text: &str) -> i32 {
    fuzzy_match(query, text).score
}

/// Split a keyboard shortcut into display key caps (`"Ctrl++"` → `["Ctrl", "+"]`,
/// `"Alt+Up"` → `["Alt", "↑"]`).
pub fn shortcut_keys(sequence: &str) -> Vec<String> {
    if sequence.is_empty() {
        return Vec::new();
    }
    let parts: Vec<&str> = sequence.split('+').collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < parts.len() {
        if parts[i].is_empty() && i + 1 < parts.len() && parts[i + 1].is_empty() {
            out.push("+".to_string());
            i += 2;
        } else if !parts[i].is_empty() {
            out.push(key_cap(parts[i]).to_string());
            i += 1;
        } else {
            i += 1;
        }
    }
    out
}

/// [`shortcut_keys`] for each item's sequence string.
pub fn shortcut_keys_of<'a>(sequences: impl IntoIterator<Item = &'a str>) -> Vec<Vec<String>> {
    sequences.into_iter().map(shortcut_keys).collect()
}

/// Rank `texts` against `query`, best first (ties break by shorter length, then input order), at
/// most `limit` entries (`0` = all). Empty query returns every index in order with score `0`.
/// Optional `secondary` texts count at half score when they beat the primary text.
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

/// [`fuzzy_rank_list`]'s matched texts themselves, best first.
pub fn fuzzy_rank_texts(query: &str, texts: &[String], limit: usize) -> Vec<String> {
    fuzzy_rank_list(query, texts, limit, &[])
        .into_iter()
        .map(|r| texts[r.index].clone())
        .collect()
}

/// Escaped rich text with characters at UTF-8 byte offsets `positions` wrapped in
/// `<b><font color="…">…</font></b>` (or `<b>…</b>` when `color` is empty). Out-of-bounds offsets
/// are ignored; an offset inside a multi-byte character marks that whole character.
pub fn mark_matches_html(text: &str, positions: &[usize], color: &str) -> String {
    let spans: Vec<(usize, usize)> = text
        .char_indices()
        .map(|(start, ch)| (start, start + ch.len_utf8()))
        .collect();
    let mut marked = vec![false; spans.len()];
    for &pos in positions {
        if pos >= text.len() {
            continue;
        }
        if let Ok(idx) = spans.binary_search_by(|&(start, end)| {
            if pos < start {
                std::cmp::Ordering::Greater
            } else if pos >= end {
                std::cmp::Ordering::Less
            } else {
                std::cmp::Ordering::Equal
            }
        }) {
            marked[idx] = true;
        }
    }
    let open = if color.is_empty() {
        "<b>".to_string()
    } else {
        format!("<b><font color=\"{}\">", brulion_qt::to_html_escaped(color))
    };
    let close = if color.is_empty() {
        "</b>"
    } else {
        "</font></b>"
    };
    let mut out = String::with_capacity(text.len() * 2);
    let mut i = 0;
    while i < spans.len() {
        let is_marked = marked[i];
        let mut j = i;
        while j < spans.len() && marked[j] == is_marked {
            j += 1;
        }
        let chunk = brulion_qt::to_html_escaped(&text[spans[i].0..spans[j - 1].1]);
        if is_marked {
            out.push_str(&open);
            out.push_str(&chunk);
            out.push_str(close);
        } else {
            out.push_str(&chunk);
        }
        i = j;
    }
    out
}

/// HTML-escape (`&`, `<`, `>`, `"`).
pub fn escape_html(text: &str) -> String {
    brulion_qt::to_html_escaped(text).into_owned()
}

/// Rendered rich text with links to `href` underlined.
pub fn hovered_link_html(html: &str, href: &str) -> String {
    if href.is_empty() {
        html.to_string()
    } else {
        InlineRenderer::with_hovered_link(html, href)
    }
}

/// Rendered rich text with find-bar matches tinted `color`.
pub fn find_highlighted_html(
    html: &str,
    query: &str,
    match_case: bool,
    match_diacritics: bool,
    whole_word: bool,
    color: &str,
) -> String {
    if query.is_empty() {
        return html.to_string();
    }
    InlineRenderer::with_find_highlight(
        html,
        query,
        match_case,
        match_diacritics,
        whole_word,
        color,
        "",
    )
}

/// Toggle or set a highlight colour (`"default"`, `"red"`, …, or `""` to remove) on `[from, to)`
/// (UTF-8 byte offsets).
pub fn set_highlight(text: &str, from: usize, to: usize, color: &str) -> HighlightResult {
    let parsed = if color.is_empty() {
        None
    } else {
        let Some(c) = parse_highlight_color_name(color) else {
            return HighlightResult {
                text: text.to_string(),
                from,
                to,
                changed: false,
            };
        };
        Some(c)
    };
    let edit = brulion_markdown::set_highlight(text, from, to, parsed);
    HighlightResult {
        text: edit.text,
        from: edit.from,
        to: edit.to,
        changed: edit.changed,
    }
}

/// Parse a typed or pasted page icon (an emoji or Iconize's `LiBookOpen`).
pub fn page_icon(text: &str) -> PageIconResult {
    let icon = parse_page_icon(text);
    let kind = match icon.kind {
        PageIconKind::Emoji => "emoji",
        PageIconKind::App => "app",
        PageIconKind::None => "",
    };
    PageIconResult {
        kind,
        name: icon.name,
    }
}

/// The highlight palette for menus (`"default"` first).
pub fn highlight_colors() -> Vec<HighlightColorEntry> {
    HighlightColor::ALL
        .into_iter()
        .map(|color| HighlightColorEntry {
            name: highlight_color_name(color),
            tint: highlight_tint(color),
            written: highlight_written_color(color),
        })
        .collect()
}
