//! `vectorindex.h`/`vectorindex.cpp`: chunk embeddings of the notebook, searched by cosine
//! similarity.
//!
//! Stores the model's raw unit vectors (computing them is the expensive part) and, per chunk, the
//! length its calibrated vector had before it was scaled to unit length: a calibrated search
//! ([`Calibration::apply`]) compares the calibrated query q' with every chunk as
//! (q'·v − q'·passageMean) / that length — the same as calibrating the chunk, without a second
//! copy of the vectors. [`VectorIndex::set_calibration`] computes the lengths again. Brute force:
//! 10k chunks x 384 dimensions are about 4M multiply-adds per query — no approximate index is
//! needed at notebook scale.
//!
//! Incremental: [`VectorIndex::set`] replaces a note (its chunks, their vectors and the note's
//! key: [`crate::note_key`]), [`VectorIndex::remove`] forgets one — its chunks are marked gone and
//! the arrays compacted once enough are. [`VectorIndex::save`] / [`VectorIndex::load`] keep it on
//! the device (half-precision vectors, ~770 bytes a chunk), checked against the model and the
//! chunker's version. Not thread-safe: one thread at a time.

use std::cmp::Ordering;
use std::collections::HashMap;

use brulion_util::strings::utf16_cmp;

use crate::calibration::{Calibration, Vector, dot, inner_product, normalize};
use crate::chunker::{CHUNKER_VERSION, Chunk, looks_english};
use crate::half::{f16_to_f32, f32_to_f16};

/// "BRSV": the first four bytes of a saved index.
const MAGIC: [u8; 4] = *b"BRSV";
/// Sanity limits of load(): a damaged file never makes it allocate without end.
const MAX_DIMENSION: u32 = 4096;
const MAX_CHUNKS_OF_NOTE: u32 = 1 << 20;

/// A note found: its best chunk.
#[derive(Debug, Clone, PartialEq)]
pub struct Hit {
    pub id: String,
    /// Cosine similarity of the best chunk.
    pub score: f32,
    /// Where that chunk starts in the note.
    pub line: i32,
}

/// Best first, ties by id (UTF-16 order, as `QString`'s `<`); a NaN sorts as `f32::total_cmp`
/// says, so that the order stays a total one.
fn better(a: &Hit, b: &Hit) -> Ordering {
    let by_score = b
        .score
        .partial_cmp(&a.score)
        .unwrap_or_else(|| b.score.total_cmp(&a.score));
    by_score.then_with(|| utf16_cmp(&a.id, &b.id))
}

#[derive(Debug, Clone, Default)]
struct Slot {
    id: String,
    key: u64,
    /// Its chunks: `[first, first + count)` — `set` appends them together.
    first: usize,
    count: usize,
}

/// The query as compared (calibrated or raw).
struct Prepared {
    q: Vector,
    /// q'·passageMean (calibrated).
    c: f32,
    calibrated: bool,
}

/// `VectorIndex`.
#[derive(Debug, Clone, Default)]
pub struct VectorIndex {
    dim: usize,
    calibration: Calibration,
    // Chunks, contiguous: chunk k has raw vector raw[k*dim…].
    raw: Vec<f32>,
    /// Length of chunk k's calibrated vector before scaling (calibrated search).
    norm: Vec<f32>,
    /// Slot of chunk k; `None`: gone (removed, not compacted yet).
    owner: Vec<Option<usize>>,
    line: Vec<i32>,
    english: Vec<bool>,
    /// Chunks gone.
    dead: usize,
    slots: Vec<Slot>,
    /// Slots free again.
    free: Vec<usize>,
    /// id -> slot
    docs: HashMap<String, usize>,
}

impl VectorIndex {
    /// Bump when the format of [`VectorIndex::save`] changes (`load` refuses other versions).
    pub const FORMAT_VERSION: u32 = 1;

    /// An index of vectors of `dimension` (0: the first note fixes it).
    pub fn new(dimension: usize) -> Self {
        Self {
            dim: dimension,
            ..Self::default()
        }
    }

    pub fn dimension(&self) -> usize {
        self.dim
    }

    /// Add or replace the note `id`: its chunks and their raw unit embeddings (same order and
    /// count; vectors of another dimension are ignored), and the key of the text they were made
    /// from ([`crate::note_key`]; 0: none). The first note fixes the dimension.
    pub fn set(&mut self, id: &str, chunks: &[Chunk], vectors: &[Vector], key: u64) {
        let languages: Vec<bool> = chunks.iter().map(|c| looks_english(&c.text)).collect();
        let lines: Vec<i32> = chunks.iter().map(|c| c.line).collect();
        self.set_chunks(id, &lines, &languages, vectors, key);
    }

    /// `set` with each chunk's line and language given (what `load` has: no text).
    fn set_chunks(
        &mut self,
        id: &str,
        lines: &[i32],
        english: &[bool],
        vectors: &[Vector],
        key: u64,
    ) {
        self.remove(id);
        if self.dim == 0
            && let Some(first) = vectors.first()
        {
            self.dim = first.len();
        }
        let slot = match self.free.pop() {
            Some(slot) => slot,
            None => {
                self.slots.push(Slot::default());
                self.slots.len() - 1
            }
        };
        let first = self.owner.len();
        self.slots[slot] = Slot {
            id: id.to_string(),
            key,
            first,
            count: 0,
        };
        self.docs.insert(id.to_string(), slot);
        let n = lines.len().min(vectors.len()).min(english.len());
        for k in 0..n {
            let v = &vectors[k];
            if v.len() != self.dim {
                continue;
            }
            self.raw.extend_from_slice(v);
            self.owner.push(Some(slot));
            self.line.push(lines[k]);
            self.english.push(english[k]);
            self.slots[slot].count += 1;
        }
        self.compute_norms(first);
    }

    /// Forget the note `id` (nothing for an unknown one).
    pub fn remove(&mut self, id: &str) {
        let Some(slot) = self.docs.remove(id) else {
            return;
        };
        let s = std::mem::take(&mut self.slots[slot]);
        self.owner[s.first..s.first + s.count].fill(None);
        self.dead += s.count;
        self.free.push(slot);
        // The arrays are compacted once a good part of them is gone (a note edited again and
        // again moves nothing until then).
        if self.dead > 1024 && self.dead * 4 > self.owner.len() {
            self.compact();
        }
    }

    fn compact(&mut self) {
        let d = self.dim;
        let mut w = 0;
        for k in 0..self.owner.len() {
            let Some(slot) = self.owner[k] else {
                continue;
            };
            if w != k {
                self.raw.copy_within(k * d..(k + 1) * d, w * d);
                self.norm[w] = self.norm[k];
                self.owner[w] = Some(slot);
                self.line[w] = self.line[k];
                self.english[w] = self.english[k];
            }
            // (A slot's chunks stay together and in order: its first one moves first.)
            if self.slots[slot].first == k {
                self.slots[slot].first = w;
            }
            w += 1;
        }
        self.raw.truncate(w * d);
        self.norm.truncate(w);
        self.owner.truncate(w);
        self.line.truncate(w);
        self.english.truncate(w);
        self.dead = 0;
    }

    /// Every note forgotten; the dimension and the calibration stay.
    pub fn clear(&mut self) {
        let calibration = std::mem::take(&mut self.calibration);
        *self = VectorIndex::new(self.dim);
        self.calibration = calibration;
    }

    pub fn contains(&self, id: &str) -> bool {
        self.docs.contains_key(id)
    }

    /// The key `set` was given for `id`; 0 for an unknown note.
    pub fn key(&self, id: &str) -> u64 {
        self.docs.get(id).map_or(0, |&slot| self.slots[slot].key)
    }

    /// The notes, sorted.
    pub fn ids(&self) -> Vec<String> {
        let mut out: Vec<String> = self.docs.keys().cloned().collect();
        out.sort_by(|a, b| utf16_cmp(a, b));
        out
    }

    /// How many notes.
    pub fn len(&self) -> usize {
        self.docs.len()
    }

    pub fn is_empty(&self) -> bool {
        self.docs.is_empty()
    }

    /// How many chunks of them.
    pub fn chunk_count(&self) -> usize {
        self.owner.len() - self.dead
    }

    pub fn set_calibration(&mut self, c: Calibration) {
        self.calibration = c;
        self.compute_norms(0);
    }

    pub fn calibration(&self) -> &Calibration {
        &self.calibration
    }

    /// ‖P(v − passageMean)‖ of every chunk from `from` on (P: the language direction projected out).
    fn compute_norms(&mut self, from: usize) {
        let d = self.dim;
        self.norm.resize(self.owner.len(), 1.0);
        if self.calibration.is_empty() {
            return;
        }
        let mean = &self.calibration.passage_mean;
        let dir = &self.calibration.direction;
        let use_mean = mean.len() == d;
        let use_dir = dir.len() == d;
        let mut w = vec![0.0f32; d];
        for k in from..self.owner.len() {
            let v = &self.raw[k * d..(k + 1) * d];
            for i in 0..d {
                w[i] = if use_mean { v[i] - mean[i] } else { v[i] };
            }
            if use_dir {
                let p = inner_product(&w, dir);
                for i in 0..d {
                    w[i] -= p * dir[i];
                }
            }
            self.norm[k] = inner_product(&w, &w).sqrt();
        }
    }

    /// `Calibration::estimate` over the stored chunks; their language is `looks_english` of the
    /// chunk text, remembered by `set`.
    pub fn estimate_calibration(&self, query_mean: &[f32]) -> Calibration {
        let live: Vec<usize> = (0..self.owner.len())
            .filter(|&k| self.owner[k].is_some())
            .collect();
        let d = self.dim;
        Calibration::estimate_with(
            live.len(),
            d,
            |i| Some(&self.raw[live[i] * d..(live[i] + 1) * d]),
            |i| self.english[live[i]],
            query_mean,
            5,
        )
    }

    fn prepare(&self, query: &[f32], calibrated: bool) -> Prepared {
        let calibrated = calibrated && !self.calibration.is_empty();
        let q = if calibrated {
            self.calibration.apply(query, true)
        } else {
            query.to_vec()
        };
        let c = if calibrated && self.calibration.passage_mean.len() == self.dim {
            dot(&q, &self.calibration.passage_mean)
        } else {
            0.0
        };
        Prepared { q, c, calibrated }
    }

    fn chunk_score(&self, q: &Prepared, k: usize) -> f32 {
        let d = self.dim;
        let s = inner_product(&q.q, &self.raw[k * d..(k + 1) * d]);
        if !q.calibrated {
            return s;
        }
        let n = self.norm[k];
        if n > 0.0 { (s - q.c) / n } else { 0.0 }
    }

    /// Best `limit` notes for the raw unit embedding of a query, each scored by its best chunk;
    /// ties by id. `calibrated`: compare the calibrated query with the calibrated chunks (pass
    /// `calibration().applies_to(text)`), else raw with raw.
    pub fn search(&self, query: &[f32], limit: usize, calibrated: bool) -> Vec<Hit> {
        if query.len() != self.dim || self.chunk_count() == 0 || limit == 0 {
            return Vec::new();
        }
        let q = self.prepare(query, calibrated);
        let none = f32::NEG_INFINITY;
        let mut best = vec![none; self.slots.len()];
        let mut best_line = vec![0i32; self.slots.len()];
        for k in 0..self.owner.len() {
            let Some(slot) = self.owner[k] else {
                continue;
            };
            let s = self.chunk_score(&q, k);
            if s > best[slot] {
                best[slot] = s;
                best_line[slot] = self.line[k];
            }
        }
        let mut hits: Vec<Hit> = Vec::new();
        for (slot, &score) in best.iter().enumerate() {
            if score != none {
                hits.push(Hit {
                    id: self.slots[slot].id.clone(),
                    score,
                    line: best_line[slot],
                });
            }
        }
        hits.sort_by(better);
        hits.truncate(limit);
        hits
    }

    /// The same score for each of `ids` the index has (any other is left out), in their order.
    pub fn score(&self, ids: &[String], query: &[f32], calibrated: bool) -> Vec<Hit> {
        let mut out = Vec::new();
        if query.len() != self.dim || ids.is_empty() {
            return out;
        }
        let q = self.prepare(query, calibrated);
        for id in ids {
            let Some(&slot) = self.docs.get(id) else {
                continue;
            };
            let s = &self.slots[slot];
            if s.count == 0 {
                continue;
            }
            let mut hit = Hit {
                id: id.clone(),
                score: f32::NEG_INFINITY,
                line: 0,
            };
            for k in s.first..s.first + s.count {
                let v = self.chunk_score(&q, k);
                if v > hit.score {
                    hit.score = v;
                    hit.line = self.line[k];
                }
            }
            out.push(hit);
        }
        out
    }

    // ---- On the device -----------------------------------------------------------------------
    //
    // "BRSV", FORMAT_VERSION, the model's id, CHUNKER_VERSION, the dimension, the number of notes;
    // then per note (sorted by id): its id, key and number of chunks, and per chunk its line,
    // whether it reads as English and its vector as half floats. Little-endian; a string as
    // QDataStream writes it: its UTF-16 bytes' count (u32), then the units.

    /// The index as bytes for the device's cache, for the model `model` (its id).
    pub fn save(&self, model: &str) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&MAGIC);
        out.extend_from_slice(&Self::FORMAT_VERSION.to_le_bytes());
        put_string(&mut out, model);
        out.extend_from_slice(&CHUNKER_VERSION.to_le_bytes());
        out.extend_from_slice(&(self.dim as u32).to_le_bytes());
        out.extend_from_slice(&(self.docs.len() as u32).to_le_bytes());
        let d = self.dim;
        for id in self.ids() {
            let s = &self.slots[self.docs[&id]];
            put_string(&mut out, &id);
            out.extend_from_slice(&s.key.to_le_bytes());
            out.extend_from_slice(&(s.count as u32).to_le_bytes());
            for k in s.first..s.first + s.count {
                out.extend_from_slice(&self.line[k].to_le_bytes());
                out.push(u8::from(self.english[k]));
                for &x in &self.raw[k * d..(k + 1) * d] {
                    out.extend_from_slice(&f32_to_f16(x).to_le_bytes());
                }
            }
        }
        out
    }

    /// An index `save` wrote for `model` with this `FORMAT_VERSION` and `CHUNKER_VERSION`; `None`
    /// for anything else — another model, another version, a file cut short or damaged. Without
    /// a calibration: estimate one again.
    pub fn load(data: &[u8], model: &str) -> Option<VectorIndex> {
        let mut r = Reader { data, at: 0 };
        if r.take(4)? != MAGIC {
            return None;
        }
        let format = r.u32()?;
        let stored_model = r.string()?;
        let chunker = r.u32()?;
        let dim = r.u32()?;
        let notes = r.u32()?;
        if format != Self::FORMAT_VERSION
            || stored_model != model
            || chunker != CHUNKER_VERSION
            || dim == 0
            || dim > MAX_DIMENSION
        {
            return None;
        }
        let d = dim as usize;
        let mut index = VectorIndex::new(d);
        let chunk_bytes = 4 + 1 + d * 2;
        for _ in 0..notes {
            let id = r.string()?;
            let key = r.u64()?;
            let count = r.u32()?;
            if id.is_empty()
                || index.contains(&id)
                || count > MAX_CHUNKS_OF_NOTE
                || u64::from(count) * chunk_bytes as u64 > (data.len() - r.at) as u64
            {
                return None;
            }
            let mut lines = Vec::with_capacity(count as usize);
            let mut english = Vec::with_capacity(count as usize);
            let mut vectors = Vec::with_capacity(count as usize);
            for _ in 0..count {
                let line = r.i32()?;
                let en = r.take(1)?[0];
                let bytes = r.take(d * 2)?;
                let mut v: Vector = bytes
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|&b| f16_to_f32(u16::from_le_bytes(b)))
                    .collect();
                if v.iter().any(|x| !x.is_finite()) {
                    return None;
                }
                normalize(&mut v);
                lines.push(line);
                english.push(en != 0);
                vectors.push(v);
            }
            // (The language comes from the chunk's text, which is not kept: the stored one.)
            index.set_chunks(&id, &lines, &english, &vectors, key);
        }
        Some(index)
    }
}

/// A `QString` as `QDataStream` writes it (little-endian): the byte count of its UTF-16, then it.
fn put_string(out: &mut Vec<u8>, s: &str) {
    let units: Vec<u16> = s.encode_utf16().collect();
    out.extend_from_slice(&((units.len() * 2) as u32).to_le_bytes());
    for u in units {
        out.extend_from_slice(&u.to_le_bytes());
    }
}

/// A cursor over bytes: every read checks what is left.
struct Reader<'a> {
    data: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let end = self.at.checked_add(n)?;
        let bytes = self.data.get(self.at..end)?;
        self.at = end;
        Some(bytes)
    }

    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }

    fn i32(&mut self) -> Option<i32> {
        Some(i32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }

    fn u64(&mut self) -> Option<u64> {
        Some(u64::from_le_bytes(self.take(8)?.try_into().ok()?))
    }

    /// A `QString` of `QDataStream`: a null one (length 0xFFFFFFFF) is "", an odd byte count is
    /// damage. A lone surrogate is U+FFFD (a `String` holds none).
    fn string(&mut self) -> Option<String> {
        let len = self.u32()?;
        if len == u32::MAX {
            return Some(String::new());
        }
        if !len.is_multiple_of(2) {
            return None;
        }
        let bytes = self.take(len as usize)?;
        let units: Vec<u16> = bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&b| u16::from_le_bytes(b))
            .collect();
        Some(String::from_utf16_lossy(&units))
    }
}
