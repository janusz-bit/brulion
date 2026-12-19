//! Local hybrid semantic search over `brulion-semantic` (`VectorIndex` + `hybrid_search`),
//! compatible with `.brulion/state/semantic-index.bin` and `.brulion/state/semantic-meta.json`
//! written by the desktop/Android app (`src-tauri/src/media_semantic.rs`).

use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use brulion_attachments::{SCOPE_JOURNALS, SCOPE_PAGES};
use brulion_index::VaultIndex;
use brulion_notebook::{dialect_config, search_hit_json};
use brulion_publish::selection::{is_encrypted_file, is_hidden_path, strip_encrypted};
use brulion_qt::simplified;
use brulion_qtjson::{JsonFormat, Object, Value, parse, to_json};
use brulion_semantic::calibration::Calibration;
use brulion_semantic::fusion::{ScoredId, hybrid_search};
use brulion_semantic::{
    DEFAULT_CHUNK_WORDS, MAX_CHUNKS_PER_NOTE, VectorIndex, chunk_note, diff_index, normalize,
    note_key, passage_excerpt,
};
use brulion_text::{fnv1a64, fold_key};
use brulion_util::paths;
use brulion_vault::Vault;
use jiff::civil::DateTime;

use crate::commands::common::{int, note_text};
use crate::notes::line_ref;

/// Dimensionality of the deterministic local bag-of-n-grams + TF-IDF embedding vectors.
pub(crate) const LOCAL_EMBEDDING_DIM: usize = 256;

/// Model identifier stamped into `VectorIndex::save` for local deterministic embeddings
/// (identical to `src-tauri/src/media_semantic.rs`).
pub(crate) const LOCAL_EMBEDDING_MODEL_ID: &str = "local-ngram-tfidf-v1";

/// Vault-relative path to the persisted `brulion-semantic` binary vector index.
pub(crate) const SEMANTIC_INDEX_REL_PATH: &str = ".brulion/state/semantic-index.bin";

/// Vault-relative path to companion semantic index metadata.
pub(crate) const SEMANTIC_META_REL_PATH: &str = ".brulion/state/semantic-meta.json";

/// Maximum note size indexed by the local semantic indexer (4 MiB).
const MAX_NOTE_INDEX_BYTES: usize = 4 * 1024 * 1024;

/// Maximum number of vault markdown notes scanned by the local semantic indexer.
const MAX_VAULT_NOTES_SCANNED: usize = 10_000;

/// Minimum cosine score for meaning-only (non-lexical) hits to be surfaced.
const MIN_SEMANTIC_ONLY_SCORE: f64 = 0.02;

static ATOMIC_SEQ: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone)]
struct NoteSnapshot {
    path: String,
    title: String,
    clean_content: String,
    journal: bool,
    had_encrypted: bool,
}

#[derive(Debug, Clone)]
struct SemanticMeta {
    model_id: String,
    last_indexed_at: String,
    idf: Vec<f32>,
    calibration_json: Option<String>,
}

/// Outcome of a hybrid semantic search run.
#[derive(Debug)]
pub(crate) struct SemanticOutcome {
    pub hits: Vec<Value>,
    pub text: String,
    pub metadata: Object,
}

fn derive_note_title(rel_path: &str, content: &str) -> String {
    for line in content.lines().take(24) {
        if let Some(clean) = line
            .trim()
            .strip_prefix("# ")
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            return clean.to_owned();
        }
    }
    paths::page_title(rel_path).to_owned()
}

fn collect_indexable_notes(vault: &mut Vault, index: &VaultIndex) -> Vec<NoteSnapshot> {
    let mut notes = Vec::new();
    for stat in vault.markdown_files() {
        if notes.len() >= MAX_VAULT_NOTES_SCANNED {
            break;
        }
        let rel = stat.path;
        if !paths::is_markdown(&rel)
            || is_encrypted_file(&rel)
            || is_hidden_path(&rel)
            || paths::is_conflict_copy(&rel)
        {
            continue;
        }
        if stat.size < 0 || usize::try_from(stat.size).unwrap_or(usize::MAX) > MAX_NOTE_INDEX_BYTES
        {
            continue;
        }
        let raw = note_text(vault, index, &rel);
        let masked = brulion_markdown::mask_encrypted_fragments(&raw);
        let stripped = strip_encrypted(&masked);
        if stripped.whole_page {
            continue;
        }
        let had_encrypted = stripped.removed > 0 || masked != raw;
        let title = derive_note_title(&rel, &stripped.text);
        let journal = index.note(&rel).is_some_and(|n| n.journal_date.is_some());
        notes.push(NoteSnapshot {
            path: rel,
            title,
            clean_content: stripped.text,
            journal,
            had_encrypted,
        });
    }
    notes.sort_by(|a, b| a.path.cmp(&b.path));
    notes
}

fn extract_folded_words(text: &str) -> Vec<String> {
    let folded = fold_key(text);
    let mut words = Vec::new();
    let mut current = String::new();
    for ch in folded.chars() {
        if ch.is_alphanumeric() {
            current.push(ch);
        } else if !current.is_empty() {
            if current.chars().count() >= 2 {
                words.push(std::mem::take(&mut current));
            } else {
                current.clear();
            }
        }
    }
    if current.chars().count() >= 2 {
        words.push(current);
    }
    words
}

fn hash_feature_bucket(feature: &str, dim: usize) -> (usize, f32) {
    let dim = dim.max(1);
    let h1 = fnv1a64(feature.as_bytes());
    let mut seeded = Vec::with_capacity(feature.len() + 1);
    seeded.push(0xA5);
    seeded.extend_from_slice(feature.as_bytes());
    let h2 = fnv1a64(&seeded);
    let bucket = (h1 as usize) % dim;
    let sign = if (h2 & 1) == 0 { 1.0f32 } else { -1.0f32 };
    (bucket, sign)
}

fn collect_feature_counts(text: &str) -> BTreeMap<String, (u32, f32)> {
    let words = extract_folded_words(text);
    let mut counts: BTreeMap<String, (u32, f32)> = BTreeMap::new();

    for word in &words {
        let entry = counts.entry(format!("w:{word}")).or_insert((0, 2.5));
        entry.0 = entry.0.saturating_add(1);

        let chars: Vec<char> = word.chars().collect();
        if chars.len() >= 5 {
            let stem: String = chars[..5].iter().collect();
            let stem_entry = counts.entry(format!("p:{stem}")).or_insert((0, 1.4));
            stem_entry.0 = stem_entry.0.saturating_add(1);
        }

        if chars.len() >= 3 {
            let mut padded = Vec::with_capacity(chars.len() + 2);
            padded.push('^');
            padded.extend_from_slice(&chars);
            padded.push('$');
            for gram in padded.windows(3) {
                let g: String = gram.iter().collect();
                let gram_entry = counts.entry(format!("g:{g}")).or_insert((0, 0.7));
                gram_entry.0 = gram_entry.0.saturating_add(1);
            }
        }
    }

    for pair in words.windows(2) {
        let bigram = format!("b:{}_{}", pair[0], pair[1]);
        let entry = counts.entry(bigram).or_insert((0, 1.5));
        entry.0 = entry.0.saturating_add(1);
    }

    counts
}

fn compute_bucket_idf(chunk_texts: &[&str], dim: usize) -> Vec<f32> {
    let total_docs = chunk_texts.len().max(1) as f32;
    let mut doc_freq = vec![0u32; dim];

    for text in chunk_texts {
        let features = collect_feature_counts(text);
        let mut seen = vec![false; dim];
        for feature in features.keys() {
            let (bucket, _) = hash_feature_bucket(feature, dim);
            if !seen[bucket] {
                seen[bucket] = true;
                doc_freq[bucket] = doc_freq[bucket].saturating_add(1);
            }
        }
    }

    doc_freq
        .into_iter()
        .map(|df| ((total_docs + 1.0) / (df as f32 + 1.0)).ln() + 1.0)
        .collect()
}

/// Computes a deterministic L2-normalized bag-of-word-and-char-n-gram TF-IDF vector for `text`
/// (identical algorithm to `src-tauri/src/media_semantic.rs::embed_local_text`).
pub(crate) fn embed_local_text(text: &str, idf: &[f32]) -> Vec<f32> {
    let dim = if idf.is_empty() {
        LOCAL_EMBEDDING_DIM
    } else {
        idf.len()
    };
    let mut vec = vec![0.0f32; dim];
    let features = collect_feature_counts(text);
    for (feature, (count, kind_weight)) in features {
        let (bucket, sign) = hash_feature_bucket(&feature, dim);
        let tf = 1.0 + (count as f32).ln();
        let idf_weight = idf.get(bucket).copied().unwrap_or(1.0);
        vec[bucket] += sign * tf * kind_weight * idf_weight;
    }
    normalize(&mut vec);
    vec
}

fn format_timestamp(now: DateTime) -> String {
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        now.year(),
        now.month(),
        now.day(),
        now.hour(),
        now.minute(),
        now.second()
    )
}

fn parse_meta_json(bytes: &[u8]) -> Option<SemanticMeta> {
    let Value::Object(obj) = parse(bytes).ok()? else {
        return None;
    };
    let model_id = obj.value("modelId").as_str().unwrap_or("").to_owned();
    let last_indexed_at = obj.value("lastIndexedAt").as_str().unwrap_or("").to_owned();
    let idf = obj
        .value("idf")
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|v| {
                    let f = v.to_double() as f32;
                    f.is_finite().then_some(f)
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let calibration_json = obj
        .get("calibrationJson")
        .and_then(Value::as_str)
        .map(str::to_owned);
    Some(SemanticMeta {
        model_id,
        last_indexed_at,
        idf,
        calibration_json,
    })
}

fn serialize_meta_json(meta: &SemanticMeta) -> Vec<u8> {
    let mut obj = Object::new();
    obj.insert("modelId", meta.model_id.as_str());
    obj.insert("lastIndexedAt", meta.last_indexed_at.as_str());
    let idf_values: Vec<Value> = meta
        .idf
        .iter()
        .map(|&v| Value::Double(f64::from(v)))
        .collect();
    obj.insert("idf", idf_values);
    if let Some(cal) = &meta.calibration_json {
        obj.insert("calibrationJson", cal.as_str());
    }
    to_json(&Value::Object(obj), JsonFormat::Indented).into_bytes()
}

fn safe_vault_child(vault_root: &str, rel: &str) -> Option<(PathBuf, PathBuf)> {
    let canonical_root = fs::canonicalize(vault_root).ok()?;
    let target = canonical_root.join(rel);
    if target.exists() {
        let canonical_target = fs::canonicalize(&target).ok()?;
        if !canonical_target.starts_with(&canonical_root) {
            return None;
        }
        return Some((canonical_root, canonical_target));
    }
    Some((canonical_root, target))
}

fn load_disk_index(vault_root: &str) -> Option<(VectorIndex, SemanticMeta)> {
    let (_, meta_path) = safe_vault_child(vault_root, SEMANTIC_META_REL_PATH)?;
    if !meta_path.is_file() {
        return None;
    }
    let meta_bytes = fs::read(&meta_path).ok()?;
    let meta = parse_meta_json(&meta_bytes)?;

    let (_, index_path) = safe_vault_child(vault_root, SEMANTIC_INDEX_REL_PATH)?;
    if !index_path.is_file() {
        return None;
    }
    let bytes = fs::read(&index_path).ok()?;
    let mut index = VectorIndex::load(&bytes, &meta.model_id)?;
    if index.calibration().is_empty()
        && let Some(ref cal_raw) = meta.calibration_json
        && let Ok(Value::Object(obj)) = parse(cal_raw.as_bytes())
    {
        let cal = Calibration::from_json(&obj);
        if !cal.is_empty() {
            index.set_calibration(cal);
        }
    }
    Some((index, meta))
}

fn write_atomic(dest: &Path, canonical_root: &Path, data: &[u8]) -> bool {
    let Some(parent) = dest.parent() else {
        return false;
    };
    if fs::create_dir_all(parent).is_err() {
        return false;
    }
    let Ok(canonical_parent) = fs::canonicalize(parent) else {
        return false;
    };
    if !canonical_parent.starts_with(canonical_root) {
        return false;
    }
    let pid = std::process::id();
    for _ in 0..32 {
        let seq = ATOMIC_SEQ.fetch_add(1, Ordering::Relaxed);
        let tmp = canonical_parent.join(format!(".brulion-sem-{pid}-{seq}.tmp"));
        match OpenOptions::new().write(true).create_new(true).open(&tmp) {
            Ok(mut file) => {
                let ok = file.write_all(data).and_then(|()| file.sync_all()).is_ok();
                drop(file);
                if ok && fs::rename(&tmp, dest).is_ok() {
                    return true;
                }
                let _ = fs::remove_file(&tmp);
                return false;
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(_) => return false,
        }
    }
    false
}

fn persist_disk_index(vault_root: &str, index: &VectorIndex, meta: &SemanticMeta) {
    let Some((canonical_root, index_path)) = safe_vault_child(vault_root, SEMANTIC_INDEX_REL_PATH)
    else {
        return;
    };
    let Some((_, meta_path)) = safe_vault_child(vault_root, SEMANTIC_META_REL_PATH) else {
        return;
    };
    let bytes = index.save(&meta.model_id);
    if !write_atomic(&index_path, &canonical_root, &bytes) {
        return;
    }
    let meta_bytes = serialize_meta_json(meta);
    let _ = write_atomic(&meta_path, &canonical_root, &meta_bytes);
}

fn build_local_index(notes: &[NoteSnapshot], now: DateTime) -> (VectorIndex, SemanticMeta) {
    let mut per_note_chunks = Vec::with_capacity(notes.len());
    for note in notes {
        let mut chunks = chunk_note(&note.title, &note.clean_content, DEFAULT_CHUNK_WORDS);
        chunks.truncate(MAX_CHUNKS_PER_NOTE);
        per_note_chunks.push((note, chunks));
    }
    let all_texts: Vec<&str> = per_note_chunks
        .iter()
        .flat_map(|(_, chunks)| chunks.iter().map(|c| c.text.as_str()))
        .collect();
    let idf = compute_bucket_idf(&all_texts, LOCAL_EMBEDDING_DIM);
    let mut idx = VectorIndex::new(LOCAL_EMBEDDING_DIM);
    for (note, chunks) in &per_note_chunks {
        let vectors: Vec<Vec<f32>> = chunks
            .iter()
            .map(|c| embed_local_text(&c.text, &idf))
            .collect();
        let key = note_key(&note.title, &note.clean_content);
        idx.set(&note.path, chunks, &vectors, key);
    }
    let meta = SemanticMeta {
        model_id: LOCAL_EMBEDDING_MODEL_ID.to_owned(),
        last_indexed_at: format_timestamp(now),
        idf,
        calibration_json: None,
    };
    (idx, meta)
}

/// Inputs for running local hybrid semantic search.
#[derive(Debug)]
pub(crate) struct SemanticSearchRequest<'a> {
    pub text: &'a str,
    pub scopes: u8,
    pub limit: usize,
    pub read_only: bool,
    pub dry_run: bool,
    pub now: DateTime,
}

/// Runs real hybrid semantic + lexical search over `vault` and `index` using `brulion-semantic`.
pub(crate) fn run_semantic_search(
    vault: &mut Vault,
    index: &VaultIndex,
    req: &SemanticSearchRequest<'_>,
) -> SemanticOutcome {
    let notes = collect_indexable_notes(vault, index);
    let note_keys: Vec<(String, u64)> = notes
        .iter()
        .map(|n| (n.path.clone(), note_key(&n.title, &n.clean_content)))
        .collect();
    let note_map: BTreeMap<&str, &NoteSnapshot> =
        notes.iter().map(|n| (n.path.as_str(), n)).collect();

    let vault_root = vault.root_path().to_owned();
    let disk = load_disk_index(&vault_root);
    let disk_has_external_model = disk
        .as_ref()
        .is_some_and(|(_, m)| !m.model_id.is_empty() && m.model_id != LOCAL_EMBEDDING_MODEL_ID);

    let (vector_index, meta, built_on_demand) = match disk {
        Some((idx, meta))
            if (meta.model_id.is_empty() || meta.model_id == LOCAL_EMBEDDING_MODEL_ID)
                && idx.dimension() == LOCAL_EMBEDDING_DIM
                && meta.idf.len() == LOCAL_EMBEDDING_DIM =>
        {
            let diff = diff_index(&note_keys, &idx);
            if diff.embed.is_empty() && diff.remove.is_empty() {
                (idx, meta, false)
            } else {
                let (rebuilt, rebuilt_meta) = build_local_index(&notes, req.now);
                if !req.read_only && !req.dry_run {
                    persist_disk_index(&vault_root, &rebuilt, &rebuilt_meta);
                }
                (rebuilt, rebuilt_meta, true)
            }
        }
        _ => {
            let (rebuilt, rebuilt_meta) = build_local_index(&notes, req.now);
            if !req.read_only && !req.dry_run && !disk_has_external_model {
                persist_disk_index(&vault_root, &rebuilt, &rebuilt_meta);
            }
            (rebuilt, rebuilt_meta, true)
        }
    };

    let want = req.limit.saturating_mul(4).max(100);
    let query_words = extract_folded_words(req.text);
    let lexical_raw: Vec<_> = index
        .search(req.text, want)
        .into_iter()
        .filter(|h| {
            let Some(snap) = note_map.get(h.path.as_ref()) else {
                return false;
            };
            if !snap.had_encrypted {
                return true;
            }
            let clean_folded = fold_key(&snap.clean_content);
            !query_words.is_empty() && query_words.iter().all(|w| clean_folded.contains(w))
        })
        .collect();
    let mut lexical_by_path = BTreeMap::new();
    let max_lexical = lexical_raw.iter().map(|h| h.score).fold(0.0f64, f64::max);
    let mut lexical_norm_map: BTreeMap<String, f64> = BTreeMap::new();
    let mut lexical_scored: Vec<ScoredId> = Vec::with_capacity(lexical_raw.len());

    for hit in lexical_raw {
        let norm = if max_lexical > 0.0 {
            (hit.score / max_lexical).clamp(0.0, 1.0)
        } else {
            0.0
        };
        lexical_norm_map.insert(hit.path.to_string(), norm);
        lexical_scored.push(ScoredId::new(&hit.path, hit.score));
        lexical_by_path.insert(hit.path.clone(), hit);
    }

    let query_vec = embed_local_text(req.text, &meta.idf);
    let use_calibrated =
        !vector_index.calibration().is_empty() && vector_index.calibration().applies_to(req.text);
    let semantic_limit = want.max(40);
    let raw_sem_hits = vector_index.search(&query_vec, semantic_limit, use_calibrated);
    let sem_score_map: BTreeMap<String, f64> = raw_sem_hits
        .into_iter()
        .map(|h| (h.id, f64::from(h.score)))
        .collect();

    let fused = hybrid_search(
        &lexical_scored,
        &vector_index,
        &query_vec,
        use_calibrated,
        semantic_limit,
    );

    let dialect = dialect_config(vault.config());
    let mut hits = Vec::new();
    let mut out = String::new();

    for fused_hit in fused {
        if hits.len() >= req.limit {
            break;
        }
        let raw_sem = sem_score_map.get(&fused_hit.id).copied().unwrap_or(0.0);
        let lex_norm = lexical_norm_map.get(&fused_hit.id).copied().unwrap_or(0.0);
        if !fused_hit.lexical && raw_sem <= MIN_SEMANTIC_ONLY_SCORE {
            continue;
        }
        let journal = note_map.get(fused_hit.id.as_str()).map_or_else(
            || {
                index
                    .note(&fused_hit.id)
                    .is_some_and(|n| n.journal_date.is_some())
            },
            |n| n.journal,
        );
        let scope = if journal { SCOPE_JOURNALS } else { SCOPE_PAGES };
        if req.scopes & scope == 0 {
            continue;
        }

        if let Some(lex_hit) = lexical_by_path.get(fused_hit.id.as_str()) {
            let mut o = search_hit_json(lex_hit, &dialect);
            if note_map
                .get(fused_hit.id.as_str())
                .is_some_and(|n| n.had_encrypted)
            {
                let clean_excerpt = strip_encrypted(&brulion_markdown::mask_encrypted_fragments(
                    &lex_hit.excerpt,
                ))
                .text;
                o.insert("excerpt", clean_excerpt.as_str());
            }
            if let Some(line) = lex_hit.line {
                let content = note_text(vault, index, &lex_hit.path);
                o.insert("ref", line_ref(&lex_hit.path, &content, int(line)));
            }
            o.insert("byMeaning", false);
            o.insert("score", fused_hit.score.clamp(0.0, 1.0));
            o.insert("semanticScore", raw_sem.clamp(0.0, 1.0));
            o.insert("lexicalScore", lex_norm);
            hits.push(Value::Object(o));
            out.push_str(&lex_hit.path);
            if let Some(line) = lex_hit.line {
                out.push_str(&format!(":{}", line + 1));
            }
            out.push_str(&format!("  {}\n", simplified(&lex_hit.excerpt)));
        } else if let Some(note) = note_map.get(fused_hit.id.as_str()) {
            let line = usize::try_from(fused_hit.line.max(0)).unwrap_or(0);
            let excerpt = {
                let raw = passage_excerpt(&note.clean_content, line, 220);
                if raw.is_empty() {
                    note.title.clone()
                } else {
                    raw
                }
            };
            let journal_date = brulion_markdown::journal_date_from_path(&note.path, &dialect);
            let mut o = Object::new();
            o.insert("path", note.path.as_str());
            o.insert("title", note.title.as_str());
            o.insert("folder", paths::dirname(&note.path));
            o.insert(
                "journal",
                journal_date
                    .map(brulion_dates::iso_date)
                    .unwrap_or_default(),
            );
            o.insert("line", int(line));
            o.insert("excerpt", excerpt.as_str());
            let full_content = note_text(vault, index, &note.path);
            o.insert("ref", line_ref(&note.path, &full_content, int(line)));
            o.insert("byMeaning", true);
            o.insert("score", fused_hit.score.clamp(0.0, 1.0));
            o.insert("semanticScore", raw_sem.clamp(0.0, 1.0));
            o.insert("lexicalScore", lex_norm);
            hits.push(Value::Object(o));
            out.push_str(&format!(
                "{}:{}  {}\n",
                note.path,
                line + 1,
                simplified(&excerpt)
            ));
        }
    }

    let mut metadata = Object::new();
    metadata.insert("used", true);
    metadata.insert("engine", LOCAL_EMBEDDING_MODEL_ID);
    metadata.insert("model", meta.model_id.as_str());
    metadata.insert("indexedNotes", int(vector_index.len()));
    metadata.insert("indexedChunks", int(vector_index.chunk_count()));
    metadata.insert("vectorDim", int(vector_index.dimension()));
    metadata.insert("calibrated", !vector_index.calibration().is_empty());
    metadata.insert("builtOnDemand", built_on_demand);

    SemanticOutcome {
        hits,
        text: out,
        metadata,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use brulion_semantic::dot;

    #[test]
    fn polish_inflections_score_high_cosine_similarity() {
        let idf = compute_bucket_idf(
            &[
                "Programowanie asynchroniczne w Rust",
                "Szarlotka babci z jabłkami i cynamonem",
            ],
            LOCAL_EMBEDDING_DIM,
        );
        let q = embed_local_text("programowaniu", &idf);
        let d_match = embed_local_text("Programowanie asynchroniczne w Rust", &idf);
        let d_other = embed_local_text("Szarlotka babci z jabłkami i cynamonem", &idf);
        assert!(
            dot(&q, &d_match) > dot(&q, &d_other) + 0.1,
            "expected 'programowaniu' closer to 'Programowanie' than 'Szarlotka': {} vs {}",
            dot(&q, &d_match),
            dot(&q, &d_other)
        );
    }

    #[test]
    fn meta_json_round_trips_cleanly() {
        let meta = SemanticMeta {
            model_id: LOCAL_EMBEDDING_MODEL_ID.to_owned(),
            last_indexed_at: "2026-10-14 10:30:00".to_owned(),
            idf: vec![1.0, 1.5, 2.25],
            calibration_json: None,
        };
        let bytes = serialize_meta_json(&meta);
        let decoded = parse_meta_json(&bytes).expect("parse meta");
        assert_eq!(decoded.model_id, meta.model_id);
        assert_eq!(decoded.last_indexed_at, meta.last_indexed_at);
        assert_eq!(decoded.idf.len(), 3);
        assert!((decoded.idf[2] - 2.25).abs() < 1e-5);
    }
}
