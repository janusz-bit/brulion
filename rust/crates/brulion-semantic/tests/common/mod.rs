//! What the tests share: a deterministic generator (the C++ tests' `QRandomGenerator` streams are
//! Qt's own and are not reproduced) and the helpers of `tst_semantic.cpp`.

#![allow(dead_code)]

use brulion_semantic::{Chunk, Hit, HybridHit, ScoredId, Vector, VectorIndex, dot, normalize};

/// splitmix64.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u32) -> Self {
        Self(u64::from(seed))
    }

    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// In [0, 1).
    pub fn double(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / 9_007_199_254_740_992.0
    }
}

/// A unit vector of the numbers given.
pub fn vec(xs: &[f32]) -> Vector {
    let mut v = xs.to_vec();
    normalize(&mut v);
    v
}

pub fn norm(v: &[f32]) -> f32 {
    dot(v, v).sqrt()
}

/// A random unit vector of `dim` (the same for the same seed).
pub fn random_vector(dim: usize, seed: u32) -> Vector {
    let mut g = Rng::new(seed);
    let mut v: Vector = (0..dim).map(|_| (g.double() * 2.0 - 1.0) as f32).collect();
    normalize(&mut v);
    v
}

pub fn chunk(text: &str, line: i32) -> Chunk {
    Chunk {
        text: text.into(),
        line,
    }
}

/// An index of `notes` notes with 1–3 chunks each in `dim` dimensions, keys 1000 + i.
pub fn random_index(notes: usize, dim: usize, seed: u32) -> VectorIndex {
    let mut index = VectorIndex::default();
    for i in 0..notes {
        let mut chunks = Vec::new();
        let mut vectors = Vec::new();
        for k in 0..=(i % 3) {
            chunks.push(chunk(
                if k % 2 == 1 {
                    "T\nThe note is in English and the text is for the test"
                } else {
                    "T\nNotatka jest po polsku i nie ma w niej nic więcej"
                },
                (k * 4) as i32,
            ));
            vectors.push(random_vector(dim, seed + (i * 7 + k) as u32));
        }
        index.set(
            &format!("notatka-{i}.md"),
            &chunks,
            &vectors,
            1000 + i as u64,
        );
    }
    index
}

pub fn scored_ids(hits: &[ScoredId]) -> Vec<String> {
    hits.iter().map(|h| h.id.clone()).collect()
}

pub fn hit_ids(hits: &[Hit]) -> Vec<String> {
    hits.iter().map(|h| h.id.clone()).collect()
}

pub fn hybrid_ids(hits: &[HybridHit]) -> Vec<String> {
    hits.iter().map(|h| h.id.clone()).collect()
}

pub fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_string()).collect()
}

/// Equal within a tolerance.
pub fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}
