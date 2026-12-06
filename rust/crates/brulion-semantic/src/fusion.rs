//! `fusion.h`/`fusion.cpp`: fusion of full-text and semantic hits.

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

use brulion_util::strings::utf16_cmp;

use crate::vectorindex::VectorIndex;

/// An id and its score.
#[derive(Debug, Clone, PartialEq)]
pub struct ScoredId {
    pub id: String,
    pub score: f64,
}

impl ScoredId {
    pub fn new(id: &str, score: f64) -> Self {
        Self {
            id: id.to_string(),
            score,
        }
    }
}

/// Default weight of the semantic score, chosen on the training notes of the search experiments
/// (0.8 for both e5-small and mmlw-e5-small; RRF with equal weights did worse than either alone).
pub const DEFAULT_SEMANTIC_WEIGHT: f64 = 0.8;

/// Notes found by meaning alone (no word of the query in them) shown at most: a query of words no
/// note has (a name, a typo of one) lists a few notes close to it, not a page of them.
pub const MEANING_ALONE_HITS: i32 = 20;

/// The scores of `list` scaled to [0, 1] (all equal: 1).
fn scaled(list: &[ScoredId]) -> HashMap<&str, f64> {
    let mut out = HashMap::new();
    if list.is_empty() {
        return out;
    }
    let lo = list.iter().map(|s| s.score).fold(f64::INFINITY, f64::min);
    let hi = list
        .iter()
        .map(|s| s.score)
        .fold(f64::NEG_INFINITY, f64::max);
    for s in list {
        out.insert(
            s.id.as_str(),
            if hi > lo {
                (s.score - lo) / (hi - lo)
            } else {
                1.0
            },
        );
    }
    out
}

/// Best first, ties by id (UTF-16 order); a NaN sorts as `f64::total_cmp` says.
fn better(a: &ScoredId, b: &ScoredId) -> Ordering {
    let by_score = b
        .score
        .partial_cmp(&a.score)
        .unwrap_or_else(|| b.score.total_cmp(&a.score));
    by_score.then_with(|| utf16_cmp(&a.id, &b.id))
}

/// alpha * semantic + (1 - alpha) * lexical, each list's scores min-max scaled to [0, 1] first (a
/// list whose scores are all equal scales to 1); an id missing from a list scores 0 there. Best
/// `limit` first (a negative `limit`: all), ties by id.
pub fn fuse_convex(
    lexical: &[ScoredId],
    semantic: &[ScoredId],
    alpha: f64,
    limit: i32,
) -> Vec<ScoredId> {
    fuse_convex_known(lexical, semantic, None, alpha, limit)
}

/// The same where only some results can be found by meaning: a result `known` says nothing of —
/// an attachment (a PDF, a picture: no vectors), a note not embedded yet while the index is built
/// — scores by its scaled lexical score alone, as if its meaning matched as well as its words.
pub fn fuse_convex_known(
    lexical: &[ScoredId],
    semantic: &[ScoredId],
    known: Option<&dyn Fn(&str) -> bool>,
    alpha: f64,
    limit: i32,
) -> Vec<ScoredId> {
    let alpha = alpha.clamp(0.0, 1.0);
    let lex = scaled(lexical);
    let sem = scaled(semantic);
    let mut scores: HashMap<&str, f64> = HashMap::new();
    for (&id, &value) in &lex {
        let weight = if known.is_some_and(|k| !k(id)) {
            1.0
        } else {
            1.0 - alpha
        };
        scores.insert(id, weight * value);
    }
    for (&id, &value) in &sem {
        *scores.entry(id).or_insert(0.0) += alpha * value;
    }
    let mut out: Vec<ScoredId> = scores
        .into_iter()
        .map(|(id, score)| ScoredId::new(id, score))
        .collect();
    out.sort_by(better);
    if let Ok(limit) = usize::try_from(limit) {
        out.truncate(limit);
    }
    out
}

/// A result of [`hybrid_search`].
#[derive(Debug, Clone, PartialEq)]
pub struct HybridHit {
    pub id: String,
    /// The fused score (0–1).
    pub score: f64,
    /// Found by its words (one of `lexical`).
    pub lexical: bool,
    /// Among the notes closest in meaning.
    pub semantic: bool,
    /// Where its closest chunk starts (semantic); -1: not found by meaning.
    pub line: i32,
}

/// [`hybrid_search_with`] with the default `meaning_alone` ([`MEANING_ALONE_HITS`]) and `alpha`
/// ([`DEFAULT_SEMANTIC_WEIGHT`]).
pub fn hybrid_search(
    lexical: &[ScoredId],
    index: &VectorIndex,
    query: &[f32],
    calibrated: bool,
    semantic_limit: usize,
) -> Vec<HybridHit> {
    hybrid_search_with(
        lexical,
        index,
        query,
        calibrated,
        semantic_limit,
        MEANING_ALONE_HITS,
        DEFAULT_SEMANTIC_WEIGHT,
    )
}

/// Search by meaning and by words together — what the app's search and `brulion-cli search
/// --semantic` list: [`fuse_convex`] of `lexical` (full-text hits, best first: ids and scores —
/// notes and attachments) and the `semantic_limit` notes of `index` closest to `query` (a raw unit
/// query vector; `calibrated`: `Calibration::applies_to` of its text), each scaled to 0–1. An id
/// `index` does not have scores by its words alone (`fuse_convex_known`). Every lexical hit stays;
/// of the notes found by meaning alone the best `meaning_alone`. Best first, ties by id.
pub fn hybrid_search_with(
    lexical: &[ScoredId],
    index: &VectorIndex,
    query: &[f32],
    calibrated: bool,
    semantic_limit: usize,
    meaning_alone: i32,
    alpha: f64,
) -> Vec<HybridHit> {
    let mut semantic: Vec<ScoredId> = Vec::new();
    let mut lines: HashMap<String, i32> = HashMap::new();
    for h in index.search(query, semantic_limit, calibrated) {
        semantic.push(ScoredId {
            id: h.id.clone(),
            score: f64::from(h.score),
        });
        lines.insert(h.id, h.line);
    }
    let words: HashSet<&str> = lexical.iter().map(|s| s.id.as_str()).collect();
    // (No note close in meaning — an empty index, a query vector of another model: the words
    // alone.)
    let has_semantic = !semantic.is_empty();
    let known = |id: &str| has_semantic && index.contains(id);
    let fused = fuse_convex_known(lexical, &semantic, Some(&known), alpha, -1);
    let mut out = Vec::with_capacity(fused.len());
    let mut alone = 0;
    for s in fused {
        let lexical_hit = words.contains(s.id.as_str());
        let line = lines.get(&s.id).copied();
        if !lexical_hit {
            alone += 1;
            if alone > meaning_alone {
                continue;
            }
        }
        out.push(HybridHit {
            lexical: lexical_hit,
            semantic: line.is_some(),
            line: line.unwrap_or(-1),
            score: s.score,
            id: s.id,
        });
    }
    out
}
