//! `calibration.h`/`calibration.cpp`: calibration of embedding vectors — a gradient-free edit of
//! the model's output.

use brulion_qtjson::{Object, Value, qt_double};

/// An embedding (`QList<float>`).
pub type Vector = Vec<f32>;

/// Scale `v` to unit length in place (a zero vector stays zero).
pub fn normalize(v: &mut [f32]) {
    let s: f64 = v.iter().map(|&x| f64::from(x) * f64::from(x)).sum();
    if s <= 0.0 {
        return;
    }
    let inv = (1.0 / s.sqrt()) as f32;
    for x in v.iter_mut() {
        *x *= inv;
    }
}

/// `std::inner_product(a, b, 0.0f)`: the products added one after the other in single precision.
pub(crate) fn inner_product(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).fold(0.0f32, |acc, (&x, &y)| acc + x * y)
}

/// Dot product; vectors of different sizes give 0.
pub fn dot(a: &[f32], b: &[f32]) -> f32 {
    if a.len() == b.len() {
        inner_product(a, b)
    } else {
        0.0
    }
}

/// calibrated(v) = unit( P (v - mean) ), P = I - d dᵀ: the mean of queries (or of passages) is
/// subtracted — the common component every e5 vector shares — and the language direction d is
/// projected out, so that an English query is not pulled towards English notes just for their
/// language. Empty members are skipped (an empty `Calibration` is the identity on unit vectors).
#[derive(Debug, Clone, PartialEq)]
pub struct Calibration {
    /// Mean embedding of typical queries (shipped with the model).
    pub query_mean: Vector,
    /// Mean embedding of the notebook's chunks.
    pub passage_mean: Vector,
    /// Unit vector: mean(Polish chunks) - mean(English chunks).
    pub direction: Vector,
    /// Calibrate only queries of at most this many words: the query mean comes from short,
    /// note-search-style queries, and on question-style queries (7–11 words in the public Polish
    /// retrieval sets) calibrating cost 0.02 MRR while short queries gained 0.04–0.06.
    pub max_query_words: i32,
}

impl Default for Calibration {
    fn default() -> Self {
        Self {
            query_mean: Vector::new(),
            passage_mean: Vector::new(),
            direction: Vector::new(),
            max_query_words: 5,
        }
    }
}

impl Calibration {
    pub fn is_empty(&self) -> bool {
        self.query_mean.is_empty() && self.passage_mean.is_empty() && self.direction.is_empty()
    }

    /// Whether a query of this text is searched in the calibrated space (`max_query_words`): words
    /// are what spaces (U+0020) leave between them.
    pub fn applies_to(&self, query: &str) -> bool {
        if self.is_empty() {
            return false;
        }
        let words = query.split(' ').filter(|w| !w.is_empty()).count();
        i64::try_from(words).is_ok_and(|n| n <= i64::from(self.max_query_words))
    }

    /// The calibrated, unit-length version of the unit embedding `v`.
    pub fn apply(&self, v: &[f32], query: bool) -> Vector {
        let mut out = v.to_vec();
        let mean = if query {
            &self.query_mean
        } else {
            &self.passage_mean
        };
        if mean.len() == out.len() {
            for (x, m) in out.iter_mut().zip(mean) {
                *x -= m;
            }
        }
        if self.direction.len() == out.len() {
            let p = dot(&out, &self.direction);
            for (x, d) in out.iter_mut().zip(&self.direction) {
                *x -= p * d;
            }
        }
        normalize(&mut out);
        out
    }

    /// From the notebook itself — no queries and no labels needed: `passages` are the unit
    /// embeddings of its chunks, `english` tells which chunks are English
    /// ([`crate::looks_english`]). The direction is left empty when either language has fewer than
    /// `min_per_language` chunks (the C++'s default: 5).
    pub fn estimate(
        passages: &[Vector],
        english: &[bool],
        query_mean: &[f32],
        min_per_language: i32,
    ) -> Calibration {
        let Some(first) = passages.first() else {
            return Calibration {
                query_mean: query_mean.to_vec(),
                ..Calibration::default()
            };
        };
        let dim = first.len();
        Calibration::estimate_with(
            passages.len(),
            dim,
            |k| (passages[k].len() == dim).then(|| passages[k].as_slice()),
            |k| english.get(k).copied().unwrap_or(false),
            query_mean,
            min_per_language,
        )
    }

    /// The same over `count` vectors of `dim` floats that `vector(k)` gives (`None`: the vector is
    /// left out), `english(k)` telling their language (the vector index: its contiguous arrays,
    /// without a copy).
    pub fn estimate_with<'a>(
        count: usize,
        dim: usize,
        vector: impl Fn(usize) -> Option<&'a [f32]>,
        english: impl Fn(usize) -> bool,
        query_mean: &[f32],
        min_per_language: i32,
    ) -> Calibration {
        let mut c = Calibration {
            query_mean: query_mean.to_vec(),
            ..Calibration::default()
        };
        if count == 0 || dim == 0 {
            return c;
        }
        let mut all = vec![0.0f64; dim];
        let mut pl = vec![0.0f64; dim];
        let mut en = vec![0.0f64; dim];
        let (mut n_pl, mut n_en) = (0usize, 0usize);
        for k in 0..count {
            let Some(v) = vector(k) else {
                continue;
            };
            let is_en = english(k);
            let lang = if is_en { &mut en } else { &mut pl };
            if is_en {
                n_en += 1;
            } else {
                n_pl += 1;
            }
            for (i, &x) in v.iter().take(dim).enumerate() {
                all[i] += f64::from(x);
                lang[i] += f64::from(x);
            }
        }
        let n = n_pl + n_en;
        if n == 0 {
            return c;
        }
        c.passage_mean = all.iter().map(|&s| (s / n as f64) as f32).collect();
        // A language without chunks has no mean: one chunk of each at least, whatever
        // `min_per_language` says.
        let least = usize::try_from(min_per_language.max(1)).unwrap_or(1);
        if n_pl.min(n_en) >= least {
            c.direction = pl
                .iter()
                .zip(&en)
                .map(|(&p, &e)| (p / n_pl as f64 - e / n_en as f64) as f32)
                .collect();
            normalize(&mut c.direction);
        }
        c
    }

    /// {"queryMean": [...], "passageMean": [...], "direction": [...], "maxQueryWords": n}; an empty
    /// member is left out.
    pub fn to_json(&self) -> Object {
        let mut o = Object::new();
        if !self.query_mean.is_empty() {
            o.insert("queryMean", to_array(&self.query_mean));
        }
        if !self.passage_mean.is_empty() {
            o.insert("passageMean", to_array(&self.passage_mean));
        }
        if !self.direction.is_empty() {
            o.insert("direction", to_array(&self.direction));
        }
        o.insert("maxQueryWords", self.max_query_words);
        o
    }

    /// The reverse of [`Calibration::to_json`]; missing keys stay empty.
    pub fn from_json(o: &Object) -> Calibration {
        let mut c = Calibration {
            query_mean: from_array(o.value("queryMean")),
            passage_mean: from_array(o.value("passageMean")),
            direction: from_array(o.value("direction")),
            ..Calibration::default()
        };
        normalize(&mut c.direction);
        if o.contains_key("maxQueryWords") {
            c.max_query_words = o.value("maxQueryWords").to_int();
        }
        c
    }
}

fn to_array(v: &[f32]) -> Value {
    Value::Array(v.iter().map(|&x| qt_double(f64::from(x))).collect())
}

fn from_array(value: &Value) -> Vector {
    value.items().iter().map(|x| x.to_double() as f32).collect()
}
