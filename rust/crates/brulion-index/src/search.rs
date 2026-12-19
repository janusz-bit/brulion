//! The full-text inverted index behind `VaultIndex::search()` (`searchindex.h`), and its section
//! of the index cache (`indexcache.cpp`'s `encodeSearch` / `decodeSearch` / `SearchDecoder`).
//!
//! Documents have three fields: title (boost ×3), aliases (×2) and content (×1). Text is folded
//! with `text::foldKey` before it is split into tokens (runs of Unicode letters and numbers), so
//! "zolw" finds "Żółw". Scoring is BM25+ per field. Each query term matches exactly, by prefix
//! (the last term only — search as you type) and fuzzily (optimal string alignment distance 1 for
//! terms of 4+ characters, 2 for 8+); prefix and fuzzy matches weigh less, and documents
//! containing more query terms as typed always rank above those found only through typo
//! tolerance. Every term must match (AND); when that finds nothing for a multi-term query, any
//! term may (OR).
//!
//! # Where it matches Qt on purpose
//!
//! * The dictionary is ordered as `std::map<QString, …>` orders it — by UTF-16 code units
//!   ([`TermKey`], through `brulion_util::strings::utf16_cmp`) — so the fuzzy expansion visits
//!   terms in the C++'s order, the scores are summed in the same order (bit for bit the C++'s
//!   doubles) and the cache's search section is written in the same term order.
//! * Lengths are UTF-16 units: the longest token ([`MAX_TOKEN_LENGTH`]), a term's length in the
//!   prefix and fuzzy weights, the edit distance (on UTF-16 units: an emoji is two).
//! * Ties of equal score are broken by the documents' ids in `QString` order.
//! * The section's strings are read as `QString::fromUtf8` reads them (U+FFFD per bad sequence,
//!   `brulion_qt::from_utf8`); the UTF-16 form the C++ writes for a string with a lone surrogate
//!   is read with U+FFFD for each lone surrogate. Rust never writes that form (it has no lone
//!   surrogates).
//!
//! # Differences
//!
//! * A [`Document`]'s terms come sorted (the C++'s come in `QHash` order); nothing observable
//!   depends on it (the term ids are internal).
//! * [`SearchIndex::ids`] is sorted (the C++'s comes in `QHash` order).
//! * Posting lists are shared (`Arc`) with snapshots and copied on write, as Qt's implicitly
//!   shared `QList`s are.

use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};

use brulion_text::fold_key;
use brulion_util::strings::{utf16_cmp, utf16_len};

use crate::suggest::bounded_edit_distance_units;
use crate::textutil::for_each_word;

/// Bump when tokenize(), the folding or the fields change: the index cache stores search
/// sections of this format only. 2: encrypted fragments make no words.
pub const FORMAT_VERSION: u32 = 2;
/// Tokens longer than this many UTF-16 units (base64 blobs, hashes) are not indexed.
pub const MAX_TOKEN_LENGTH: usize = 64;
/// Query terms beyond this many (a pasted paragraph) are ignored.
pub const MAX_QUERY_TERMS: usize = 32;

/// The fields of a document.
pub const TITLE: usize = 0;
pub const ALIASES: usize = 1;
pub const CONTENT: usize = 2;
pub const FIELD_COUNT: usize = 3;

/// Per field (title, aliases, content): term frequencies or lengths.
pub type FieldCounts = [u32; FIELD_COUNT];

const K1: f64 = 1.2;
const B: f64 = 0.7;
const DELTA: f64 = 0.5; // BM25+
const BOOST: [f64; 3] = [3.0, 2.0, 1.0];
const PREFIX_WEIGHT: f64 = 0.375;
const FUZZY_WEIGHT: f64 = 0.45;

const OVERFLOW_BIT: u32 = 0x8000_0000;

/// Allowed edit distance for a query term of `length` UTF-16 units.
fn fuzzy_distance(length: usize) -> usize {
    if length >= 8 {
        2
    } else if length >= 4 {
        1
    } else {
        0
    }
}

/// A dictionary key: a term ordered by UTF-16 code units, as `QString`'s `operator<`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct TermKey(pub Arc<str>);

impl Ord for TermKey {
    fn cmp(&self, other: &Self) -> Ordering {
        utf16_cmp(&self.0, &other.0)
    }
}

impl PartialOrd for TermKey {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// A tokenised document ([`SearchIndex::prepare`]), ready for [`SearchIndex::set_document`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Document {
    /// Tokens per field.
    pub length: FieldCounts,
    /// Distinct terms (sorted) with their frequencies.
    pub terms: Vec<(String, FieldCounts)>,
}

/// One search result.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Hit {
    pub id: String,
    pub score: f64,
    /// Matched document terms (folded): the best match of every query term, for excerpts.
    pub terms: Vec<String>,
    /// Query terms the document contains as typed (exactly or, the last one, as a prefix).
    pub literal: usize,
}

/// A document's term frequencies packed into 32 bits: content in bits 0–20, title 21–25,
/// aliases 26–30; counts that do not fit set bit 31 and bits 0–30 index the overflow list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Posting {
    pub doc: u32,
    pub tf: u32,
}

/// A posting list, sorted by document; shared with snapshots.
pub type PostingList = Arc<Vec<Posting>>;

#[derive(Debug, Clone, Default)]
struct Term {
    postings: PostingList,
    id: u32,
}

#[derive(Debug, Clone, Default)]
struct Doc {
    id: String,
    length: FieldCounts,
    terms: Vec<u32>,
    content_key: u64,
    used: bool,
}

/// The counts of a packed posting.
pub fn unpack(tf: u32, overflow: &[FieldCounts]) -> FieldCounts {
    if tf & OVERFLOW_BIT != 0 {
        return overflow[(tf & !OVERFLOW_BIT) as usize];
    }
    [(tf >> 21) & 0x1f, (tf >> 26) & 0x1f, tf & 0x1f_ffff]
}

static REVISIONS: AtomicU64 = AtomicU64::new(0);

/// The full-text index (see the module documentation). Not thread-safe; incremental.
#[derive(Debug, Default)]
#[expect(
    clippy::disallowed_types,
    reason = "by_id is an O(1) document-id lookup table; ids() explicitly sorts keys before returning"
)]
pub struct SearchIndex {
    postings: BTreeMap<TermKey, Term>,
    /// By term id: the term's key (`None`: a free id).
    terms: Vec<Option<TermKey>>,
    free_terms: Vec<u32>,
    overflow: Vec<FieldCounts>,
    free_overflow: Vec<u32>,
    docs: Vec<Doc>,
    free: Vec<u32>,
    by_id: std::collections::HashMap<String, u32>,
    total_length: [u64; FIELD_COUNT],
    revision: u64,
}

struct Expansion<'a> {
    term: &'a Arc<str>,
    postings: &'a PostingList,
    weight: f64,
    fuzzy: bool,
}

/// Visits the tokens of folded text: its words of at most [`MAX_TOKEN_LENGTH`] UTF-16 units.
fn for_each_token<'a>(folded: &'a str, mut visit: impl FnMut(&'a str)) {
    for_each_word(folded, |word| {
        if word.len() <= MAX_TOKEN_LENGTH || utf16_len(word) <= MAX_TOKEN_LENGTH {
            visit(word);
        }
        true
    });
}

impl SearchIndex {
    pub fn new() -> Self {
        Self::default()
    }

    /// Folded tokens of `text` in order (duplicates kept): "Kupić farbę (2 l)" → kupic, farbe, 2, l.
    pub fn tokenize(text: &str) -> Vec<String> {
        let folded = fold_key(text);
        let mut out = Vec::new();
        for_each_token(&folded, |t| out.push(t.to_owned()));
        out
    }

    /// Tokenise a document (pure: any thread).
    pub fn prepare<S: AsRef<str>>(title: &str, aliases: &[S], content: &str) -> Document {
        let mut out = Document::default();
        #[expect(
            clippy::disallowed_types,
            reason = "O(1) per-token frequency counter whose entries are sorted lexicographically into out.terms before returning"
        )]
        let mut counts: std::collections::HashMap<String, FieldCounts> =
            std::collections::HashMap::new();
        let mut add = |text: &str, field: usize, out: &mut Document| {
            let folded = fold_key(text);
            for_each_token(&folded, |token| {
                counts.entry(token.to_owned()).or_default()[field] += 1;
                out.length[field] += 1;
            });
        };
        add(title, TITLE, &mut out);
        let joined = aliases
            .iter()
            .map(AsRef::as_ref)
            .collect::<Vec<&str>>()
            .join("\n");
        add(&joined, ALIASES, &mut out);
        // Encrypted fragments make no words: their Base64 would only fill the dictionary.
        if brulion_markdown::may_contain_encrypted(content) {
            add(
                &brulion_markdown::mask_encrypted_fragments(content),
                CONTENT,
                &mut out,
            );
        } else {
            add(content, CONTENT, &mut out);
        }
        let mut terms: Vec<(String, FieldCounts)> = counts.into_iter().collect();
        terms.sort_by(|a, b| a.0.cmp(&b.0));
        out.terms = terms;
        out
    }

    /// Add or replace the document `id` from its fields.
    pub fn set<S: AsRef<str>>(&mut self, id: &str, title: &str, aliases: &[S], content: &str) {
        self.set_document(id, Self::prepare(title, aliases, content), 0);
    }

    fn touch(&mut self) {
        self.revision = REVISIONS.fetch_add(1, AtomicOrdering::Relaxed) + 1;
    }

    fn make_posting(&mut self, doc: u32, tf: &FieldCounts) -> Posting {
        if tf[CONTENT] <= 0x1f_ffff && tf[TITLE] <= 0x1f && tf[ALIASES] <= 0x1f {
            return Posting {
                doc,
                tf: tf[CONTENT] | (tf[TITLE] << 21) | (tf[ALIASES] << 26),
            };
        }
        let slot = if let Some(slot) = self.free_overflow.pop() {
            self.overflow[slot as usize] = *tf;
            slot
        } else {
            self.overflow.push(*tf);
            (self.overflow.len() - 1) as u32
        };
        Posting {
            doc,
            tf: slot | OVERFLOW_BIT,
        }
    }

    fn new_term_id(&mut self, key: TermKey) -> u32 {
        if let Some(id) = self.free_terms.pop() {
            self.terms[id as usize] = Some(key);
            return id;
        }
        self.terms.push(Some(key));
        (self.terms.len() - 1) as u32
    }

    /// Add or replace the document `id` prepared elsewhere; `content_key` (the note's content
    /// key, 0 = unknown) tells `VaultIndex::adopt_search` whether it is still current.
    pub fn set_document(&mut self, id: &str, document: Document, content_key: u64) {
        self.remove(id);
        self.touch();
        let doc = match self.free.pop() {
            Some(d) => d,
            None => {
                self.docs.push(Doc::default());
                (self.docs.len() - 1) as u32
            }
        };
        let mut term_ids = Vec::with_capacity(document.terms.len());
        for (term, tf) in &document.terms {
            let key = TermKey(Arc::from(term.as_str()));
            let posting = self.make_posting(doc, tf);
            let id = match self.postings.get(&key) {
                Some(t) => t.id,
                None => {
                    let id = self.new_term_id(key.clone());
                    self.postings.insert(
                        key.clone(),
                        Term {
                            postings: Arc::new(Vec::new()),
                            id,
                        },
                    );
                    id
                }
            };
            let entry = self.postings.get_mut(&key).expect("term");
            let list = Arc::make_mut(&mut entry.postings);
            if list.last().is_none_or(|p| p.doc < doc) {
                list.push(posting);
            } else {
                let at = list.partition_point(|p| p.doc < doc);
                list.insert(at, posting);
            }
            term_ids.push(id);
        }
        let d = &mut self.docs[doc as usize];
        d.id = id.to_owned();
        d.used = true;
        d.content_key = content_key;
        d.length = document.length;
        d.terms = term_ids;
        for f in 0..FIELD_COUNT {
            self.total_length[f] += u64::from(d.length[f]);
        }
        self.by_id.insert(id.to_owned(), doc);
    }

    /// The content key the document `id` was set with; 0 when unknown or not set.
    pub fn content_key(&self, id: &str) -> u64 {
        self.by_id
            .get(id)
            .map_or(0, |&d| self.docs[d as usize].content_key)
    }

    /// Ids of every document, sorted.
    pub fn ids(&self) -> Vec<String> {
        let mut out: Vec<String> = self.by_id.keys().cloned().collect();
        out.sort();
        out
    }

    /// Forget the document `id` (no-op when unknown).
    pub fn remove(&mut self, id: &str) {
        let Some(doc) = self.by_id.remove(id) else {
            return;
        };
        self.touch();
        let d = std::mem::take(&mut self.docs[doc as usize]);
        for &term_id in &d.terms {
            let key = self.terms[term_id as usize]
                .clone()
                .expect("term id in use");
            let term = self.postings.get_mut(&key).expect("term");
            let list = Arc::make_mut(&mut term.postings);
            let at = list.partition_point(|p| p.doc < doc);
            if at < list.len() && list[at].doc == doc {
                let p = list.remove(at);
                if p.tf & OVERFLOW_BIT != 0 {
                    self.free_overflow.push(p.tf & !OVERFLOW_BIT);
                }
            }
            if list.is_empty() {
                self.postings.remove(&key);
                self.terms[term_id as usize] = None;
                self.free_terms.push(term_id);
            }
        }
        for f in 0..FIELD_COUNT {
            self.total_length[f] -= self.total_length[f].min(u64::from(d.length[f]));
        }
        self.free.push(doc);
    }

    pub fn clear(&mut self) {
        let revision = self.revision;
        *self = SearchIndex {
            revision,
            ..SearchIndex::default()
        };
        self.touch();
    }

    /// Drop the growth slack of the posting lists (after a bulk build).
    pub fn squeeze(&mut self) {
        self.touch();
        for term in self.postings.values_mut() {
            if term.postings.capacity() > term.postings.len() {
                Arc::make_mut(&mut term.postings).shrink_to_fit();
            }
        }
        self.terms.shrink_to_fit();
        self.docs.shrink_to_fit();
    }

    pub fn contains(&self, id: &str) -> bool {
        self.by_id.contains_key(id)
    }
    /// Number of indexed documents.
    pub fn len(&self) -> usize {
        self.by_id.len()
    }
    pub fn is_empty(&self) -> bool {
        self.by_id.is_empty()
    }
    /// Number of distinct terms in the dictionary.
    pub fn term_count(&self) -> usize {
        self.postings.len()
    }
    /// Changes with every set, remove, clear and squeeze, unique among all indexes; 0 for an
    /// index never changed.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    fn expand(&self, term: &str, prefix: bool) -> Vec<Expansion<'_>> {
        let mut out: Vec<Expansion<'_>> = Vec::new();
        #[expect(
            clippy::disallowed_types,
            reason = "pointer-keyed deduplication lookup during query expansion; results stay in insertion order in out"
        )]
        let mut seen: std::collections::HashMap<*const str, usize> =
            std::collections::HashMap::new();
        let term_units: Vec<u16> = term.encode_utf16().collect();
        let len = term_units.len() as f64;
        let key = TermKey(Arc::from(term));
        // (Closures cannot hold `out`'s lifetime and be called with new borrows: a macro does it.)
        macro_rules! add {
            ($k:expr, $t:expr, $weight:expr, $fuzzy:expr) => {{
                let k: &TermKey = $k;
                let ptr: *const str = Arc::as_ptr(&k.0);
                if let Some(&i) = seen.get(&ptr) {
                    let e: &mut Expansion<'_> = &mut out[i];
                    e.weight = e.weight.max($weight);
                    e.fuzzy = e.fuzzy && $fuzzy;
                } else {
                    seen.insert(ptr, out.len());
                    out.push(Expansion {
                        term: &k.0,
                        postings: &$t.postings,
                        weight: $weight,
                        fuzzy: $fuzzy,
                    });
                }
            }};
        }
        if let Some((k, t)) = self.postings.get_key_value(&key) {
            add!(k, t, 1.0, false);
        }
        if prefix {
            for (k, t) in self.postings.range(key.clone()..) {
                if !k.0.starts_with(term) {
                    break;
                }
                if k.0.len() == term.len() {
                    continue;
                }
                let extra = utf16_len(&k.0) as f64 - len;
                add!(k, t, PREFIX_WEIGHT * len / (len + 0.3 * extra), false);
            }
        }
        let max_distance = fuzzy_distance(term_units.len());
        if max_distance > 0 {
            let mut units: Vec<u16> = Vec::new();
            for (k, t) in &self.postings {
                // A term's UTF-16 length is between its bytes / 3 and its bytes.
                let bytes = k.0.len();
                if bytes + max_distance < term_units.len()
                    || bytes / 3 > term_units.len() + max_distance
                {
                    continue;
                }
                units.clear();
                units.extend(k.0.encode_utf16());
                if units.len().abs_diff(term_units.len()) > max_distance {
                    continue;
                }
                let d = bounded_edit_distance_units(&term_units, &units, max_distance);
                if d >= 1 && d <= max_distance {
                    add!(k, t, FUZZY_WEIGHT * len / (len + d as f64), true);
                }
            }
        }
        out
    }

    fn field_score(&self, posting: Posting, df: usize) -> f64 {
        let docs = self.by_id.len() as f64;
        let idf = (1.0 + (docs - df as f64 + 0.5) / (df as f64 + 0.5)).ln();
        let d = &self.docs[posting.doc as usize];
        let tfs = unpack(posting.tf, &self.overflow);
        let mut score = 0.0;
        for f in 0..FIELD_COUNT {
            let tf = f64::from(tfs[f]);
            if tf <= 0.0 {
                continue;
            }
            let avg = if self.total_length[f] > 0 {
                self.total_length[f] as f64 / docs
            } else {
                1.0
            };
            let norm = 1.0 - B + B * f64::from(d.length[f]) / avg.max(1e-9);
            score += BOOST[f] * idf * (DELTA + tf * (K1 + 1.0) / (tf + K1 * norm));
        }
        score
    }

    /// Best `limit` documents for `query`, highest score first (ties by id).
    pub fn search(&self, query: &str, limit: usize) -> Vec<Hit> {
        let mut hits = Vec::new();
        if limit == 0 || self.by_id.is_empty() {
            return hits;
        }
        let mut terms: Vec<String> = Vec::new();
        for t in Self::tokenize(query) {
            if !terms.contains(&t) {
                terms.push(t);
            }
        }
        terms.truncate(MAX_QUERY_TERMS);
        if terms.is_empty() {
            return hits;
        }
        let doc_count = self.docs.len();
        let mut total = vec![0.0f64; doc_count];
        let mut matched = vec![0usize; doc_count];
        let mut literal_terms = vec![0usize; doc_count];
        let mut best: Vec<Vec<Option<&Arc<str>>>> = Vec::with_capacity(terms.len());
        for (t, term) in terms.iter().enumerate() {
            let expansions = self.expand(term, t == terms.len() - 1);
            let mut best_term: Vec<Option<&Arc<str>>> = vec![None; doc_count];
            let mut term_score = vec![0.0f64; doc_count];
            let mut best_score = vec![0.0f64; doc_count];
            let mut literal = vec![false; doc_count];
            for e in &expansions {
                for p in e.postings.iter() {
                    let doc = p.doc as usize;
                    let s = e.weight * self.field_score(*p, e.postings.len());
                    term_score[doc] += s;
                    if !e.fuzzy {
                        literal[doc] = true;
                    }
                    if s > best_score[doc] {
                        best_score[doc] = s;
                        best_term[doc] = Some(e.term);
                    }
                }
            }
            for doc in 0..doc_count {
                if best_term[doc].is_some() {
                    total[doc] += term_score[doc];
                    matched[doc] += 1;
                    if literal[doc] {
                        literal_terms[doc] += 1;
                    }
                }
            }
            best.push(best_term);
        }
        let collect = |required: usize| -> Vec<usize> {
            (0..doc_count)
                .filter(|&d| self.docs[d].used && matched[d] >= required)
                .collect()
        };
        let mut docs = collect(terms.len());
        if docs.is_empty() && terms.len() > 1 {
            docs = collect(1);
        }
        docs.sort_by(|&a, &b| {
            literal_terms[b]
                .cmp(&literal_terms[a])
                .then_with(|| total[b].partial_cmp(&total[a]).unwrap_or(Ordering::Equal))
                .then_with(|| utf16_cmp(&self.docs[a].id, &self.docs[b].id))
        });
        docs.truncate(limit);
        for doc in docs {
            let mut hit = Hit {
                id: self.docs[doc].id.clone(),
                score: total[doc],
                terms: Vec::new(),
                literal: literal_terms[doc],
            };
            for best_term in &best {
                if let Some(term) = best_term[doc]
                    && !hit.terms.iter().any(|t| **t == **term)
                {
                    hit.terms.push(term.to_string());
                }
            }
            hits.push(hit);
        }
        hits
    }

    /// An immutable copy for the index cache's writer (cheap: the posting lists are shared).
    pub fn snapshot(&self) -> SearchSnapshot {
        SearchSnapshot {
            docs: self
                .docs
                .iter()
                .map(|d| SnapshotDoc {
                    id: d.id.clone(),
                    content_key: d.content_key,
                    length: d.length,
                    used: d.used,
                })
                .collect(),
            postings: self
                .postings
                .iter()
                .map(|(k, t)| (k.0.clone(), t.postings.clone()))
                .collect(),
            overflow: self.overflow.clone(),
            revision: self.revision,
        }
    }
}

// ---- the index cache's search section -----------------------------------------------------------

/// A document slot as a snapshot keeps it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SnapshotDoc {
    pub id: String,
    pub content_key: u64,
    pub length: FieldCounts,
    pub used: bool,
}

/// A full-text index as a snapshot holds it (C++'s `SearchCopy`): its documents' slots and its
/// posting lists in term order (each shared with the index's).
#[derive(Debug, Clone, Default)]
pub struct SearchSnapshot {
    pub docs: Vec<SnapshotDoc>,
    pub postings: Vec<(Arc<str>, PostingList)>,
    pub overflow: Vec<FieldCounts>,
    /// The index's [`SearchIndex::revision`] when it was taken.
    pub revision: u64,
}

impl SearchSnapshot {
    /// Documents in use.
    pub fn len(&self) -> usize {
        self.docs.iter().filter(|d| d.used).count()
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// The index cache's little-endian writer pieces the search section uses.
pub mod wire {
    pub fn varint(out: &mut Vec<u8>, mut v: u64) {
        while v >= 0x80 {
            out.push((v as u8) | 0x80);
            v >>= 7;
        }
        out.push(v as u8);
    }
    pub fn u64(out: &mut Vec<u8>, v: u64) {
        out.extend_from_slice(&v.to_le_bytes());
    }
    /// A string: varint ((UTF-8 length) << 1) + 1, then the bytes (Rust has no lone surrogates,
    /// so never the UTF-16 form).
    pub fn str(out: &mut Vec<u8>, s: &str) {
        varint(out, ((s.len() as u64) << 1) + 1);
        out.extend_from_slice(s.as_bytes());
    }

    /// A bounds-checked reader with a sticky failure (C++'s `In`).
    #[derive(Debug, Clone)]
    pub struct In<'a> {
        data: &'a [u8],
        pos: usize,
        failed: bool,
    }

    impl<'a> In<'a> {
        pub fn new(data: &'a [u8]) -> Self {
            In {
                data,
                pos: 0,
                failed: false,
            }
        }
        pub fn failed(&self) -> bool {
            self.failed
        }
        pub fn at_end(&self) -> bool {
            self.pos == self.data.len()
        }
        pub fn remaining(&self) -> usize {
            if self.failed {
                0
            } else {
                self.data.len() - self.pos
            }
        }
        pub fn fail(&mut self) {
            self.failed = true;
            self.pos = self.data.len();
        }
        pub fn u8(&mut self) -> u8 {
            if self.failed || self.pos >= self.data.len() {
                self.fail();
                return 0;
            }
            self.pos += 1;
            self.data[self.pos - 1]
        }
        pub fn u32(&mut self) -> u32 {
            let mut v = 0u32;
            for i in 0..4 {
                v |= u32::from(self.u8()) << (8 * i);
            }
            v
        }
        pub fn u64(&mut self) -> u64 {
            let mut v = 0u64;
            for i in 0..8 {
                v |= u64::from(self.u8()) << (8 * i);
            }
            v
        }
        pub fn varint(&mut self) -> u64 {
            let mut v = 0u64;
            let mut shift = 0;
            while shift < 64 {
                let b = self.u8();
                if self.failed {
                    return 0;
                }
                v |= u64::from(b & 0x7f) << shift;
                if b & 0x80 == 0 {
                    return v;
                }
                shift += 7;
            }
            self.fail(); // longer than 10 bytes
            0
        }
        pub fn zigzag(&mut self) -> i64 {
            let v = self.varint();
            ((v >> 1) as i64) ^ -((v & 1) as i64)
        }
        /// A count of elements of at least `min_bytes` bytes each: never more than the rest holds.
        pub fn count(&mut self, min_bytes: usize) -> usize {
            let n = self.varint();
            if self.failed || n > (self.remaining() / min_bytes.max(1)) as u64 {
                self.fail();
                return 0;
            }
            n as usize
        }
        /// A string; `None` for the null string (tag 0) or a failure.
        pub fn str(&mut self) -> Option<String> {
            let tag = self.varint();
            if self.failed || tag == 0 {
                return None;
            }
            let bytes = (tag - 1) >> 1;
            let utf16 = (tag - 1) & 1 != 0;
            if bytes > self.remaining() as u64 || (utf16 && !bytes.is_multiple_of(2)) {
                self.fail();
                return None;
            }
            let bytes = bytes as usize;
            let p = &self.data[self.pos..self.pos + bytes];
            self.pos += bytes;
            if !utf16 {
                return Some(brulion_qt::from_utf8(p));
            }
            let units: Vec<u16> = p
                .as_chunks::<2>()
                .0
                .iter()
                .map(|c| u16::from_le_bytes(*c))
                .collect();
            Some(String::from_utf16_lossy(&units))
        }
        /// The bytes [here, here + n).
        pub fn take(&mut self, n: usize) -> &'a [u8] {
            if n > self.remaining() {
                self.fail();
                return &[];
            }
            let v = &self.data[self.pos..self.pos + n];
            self.pos += n;
            v
        }
    }
}

/// The search section of a snapshot, written in steps (C++'s `SearchEncoder`): the bytes do not
/// depend on how the work is cut.
#[derive(Debug)]
pub struct SearchEncoder<'a> {
    search: &'a SearchSnapshot,
    started: bool,
    renumbered: Vec<i64>,
    next: usize,
}

/// Where a [`SearchEncoder`] stands between two steps, kept by an owner that cannot keep the
/// encoder's borrow (the index cache's writer).
#[derive(Debug, Clone, Default)]
pub struct SearchEncoderState {
    started: bool,
    renumbered: Vec<i64>,
    next: usize,
}

impl<'a> SearchEncoder<'a> {
    pub fn new(search: &'a SearchSnapshot) -> Self {
        Self::resume(search, SearchEncoderState::default())
    }

    /// An encoder that goes on from `state` ([`Self::into_state`] of an earlier one over the same
    /// snapshot).
    pub fn resume(search: &'a SearchSnapshot, state: SearchEncoderState) -> Self {
        SearchEncoder {
            search,
            started: state.started,
            renumbered: state.renumbered,
            next: state.next,
        }
    }

    /// Where it stands.
    pub fn into_state(self) -> SearchEncoderState {
        SearchEncoderState {
            started: self.started,
            renumbered: self.renumbered,
            next: self.next,
        }
    }

    /// Append to `body` until `out_of_time()` says so (checked after the documents and after each
    /// term, as the C++ checks its timer); true when done.
    pub fn step(&mut self, body: &mut Vec<u8>, out_of_time: &mut dyn FnMut() -> bool) -> bool {
        if !self.started {
            self.started = true;
            let docs = &self.search.docs;
            self.renumbered = vec![-1; docs.len()];
            let mut used = 0i64;
            for (i, d) in docs.iter().enumerate() {
                if d.used {
                    self.renumbered[i] = used;
                    used += 1;
                }
            }
            wire::varint(body, used as u64);
            for d in docs.iter().filter(|d| d.used) {
                wire::str(body, &d.id);
                wire::u64(body, d.content_key);
                for &n in &d.length {
                    wire::varint(body, u64::from(n));
                }
            }
            wire::varint(body, self.search.postings.len() as u64);
            if out_of_time() {
                return false;
            }
        }
        let postings = &self.search.postings;
        while self.next < postings.len() {
            let (term, list) = &postings[self.next];
            self.next += 1;
            wire::str(body, term);
            wire::varint(body, list.len() as u64);
            let mut previous = -1i64;
            for p in list.iter() {
                let doc = self.renumbered.get(p.doc as usize).copied().unwrap_or(-1);
                wire::varint(body, (doc - previous) as u64);
                previous = doc;
                for n in unpack(p.tf, &self.search.overflow) {
                    wire::varint(body, u64::from(n));
                }
            }
            if out_of_time() {
                return self.next == postings.len();
            }
        }
        true
    }
}

/// The body of the cache's search section (`detail::encodeSearch`).
pub fn encode_search(search: &SearchIndex) -> Vec<u8> {
    let snapshot = search.snapshot();
    let mut body = Vec::new();
    let mut encoder = SearchEncoder::new(&snapshot);
    while !encoder.step(&mut body, &mut || false) {}
    body
}

/// Decodes a search section in steps (C++'s `Reader::SearchDecoder`). The section's bytes are
/// owned (shared with the reader's file).
#[derive(Debug)]
pub struct SearchDecoder {
    data: Arc<[u8]>,
    range: std::ops::Range<usize>,
    pos: usize,
    out: SearchIndex,
    doc_count: usize,
    terms_left: Option<usize>,
    last_term: Option<TermKey>,
    done: bool,
    failed: bool,
}

impl SearchDecoder {
    /// A decoder of `data[range]`; an out-of-bounds range fails at once.
    pub fn new(data: Arc<[u8]>, range: std::ops::Range<usize>) -> Self {
        let ok = range.start <= range.end && range.end <= data.len();
        let mut d = SearchDecoder {
            pos: range.start,
            range,
            data,
            out: SearchIndex::default(),
            doc_count: 0,
            terms_left: None,
            last_term: None,
            done: false,
            failed: false,
        };
        if !ok {
            d.fail();
        }
        d
    }

    /// A decoder that has failed (a section the reader could not find).
    pub fn failing() -> Self {
        let mut d = Self::new(Arc::from(Vec::new()), 0..0);
        d.fail();
        d
    }

    fn fail(&mut self) -> bool {
        self.failed = true;
        self.done = true;
        self.out = SearchIndex::default();
        true
    }

    fn input(&self) -> wire::In<'_> {
        let mut inp = wire::In::new(&self.data[self.range.clone()]);
        inp.take(self.pos - self.range.start);
        inp
    }

    fn read_docs(&mut self) -> bool {
        let data = self.data.clone();
        let mut inp = wire::In::new(&data[self.range.clone()]);
        inp.take(self.pos - self.range.start);
        self.doc_count = inp.count(11);
        self.out.docs.reserve(self.doc_count);
        for _ in 0..self.doc_count {
            if inp.failed() {
                break;
            }
            let id = inp.str();
            let content_key = inp.u64();
            let mut length = [0u32; FIELD_COUNT];
            for n in &mut length {
                let v = inp.varint();
                if v > u64::from(u32::MAX) {
                    return self.fail();
                }
                *n = v as u32;
            }
            let Some(id) = id else {
                return self.fail();
            };
            if self.out.by_id.contains_key(&id) {
                return self.fail();
            }
            for (f, &n) in length.iter().enumerate() {
                self.out.total_length[f] += u64::from(n);
            }
            self.out
                .by_id
                .insert(id.clone(), self.out.docs.len() as u32);
            self.out.docs.push(Doc {
                id,
                length,
                terms: Vec::new(),
                content_key,
                used: true,
            });
        }
        let terms = inp.count(3);
        self.terms_left = Some(terms);
        if inp.failed() {
            return self.fail();
        }
        self.pos = self.data_len_consumed(&inp);
        false
    }

    fn data_len_consumed(&self, inp: &wire::In<'_>) -> usize {
        self.range.end - inp.remaining()
    }

    fn read_term(&mut self) -> bool {
        let data = self.data.clone();
        let mut inp = wire::In::new(&data[self.range.clone()]);
        inp.take(self.pos - self.range.start);
        let term = inp.str();
        let Some(term) = term.filter(|t| !inp.failed() && !t.is_empty()) else {
            return self.fail();
        };
        let key = TermKey(Arc::from(term.as_str()));
        if self.last_term.as_ref().is_some_and(|p| *p >= key) {
            return self.fail(); // terms are sorted and distinct
        }
        let n = inp.count(4);
        if inp.failed() || n == 0 {
            return self.fail();
        }
        let id = self.out.new_term_id(key.clone());
        let mut list = Vec::with_capacity(n);
        let mut doc: i64 = -1;
        for _ in 0..n {
            let delta = inp.varint();
            if inp.failed() || delta == 0 || delta > self.doc_count as u64 {
                return self.fail();
            }
            doc += delta as i64;
            if doc >= self.doc_count as i64 {
                return self.fail();
            }
            let mut counts = [0u32; FIELD_COUNT];
            for tf in &mut counts {
                let v = inp.varint();
                if v > u64::from(u32::MAX) {
                    return self.fail();
                }
                *tf = v as u32;
            }
            let posting = self.out.make_posting(doc as u32, &counts);
            list.push(posting);
            self.out.docs[doc as usize].terms.push(id);
        }
        if inp.failed() {
            return self.fail();
        }
        self.out.postings.insert(
            key.clone(),
            Term {
                postings: Arc::new(list),
                id,
            },
        );
        self.last_term = Some(key);
        self.pos = self.data_len_consumed(&inp);
        false
    }

    /// Decode until `out_of_time()` (asked after each term; at least one term); true when
    /// finished (or failed).
    pub fn step(&mut self, out_of_time: &mut dyn FnMut() -> bool) -> bool {
        if self.done {
            return true;
        }
        if self.terms_left.is_none() && self.read_docs() {
            return true;
        }
        while let Some(left) = self.terms_left
            && left > 0
        {
            if self.read_term() {
                return true;
            }
            self.terms_left = Some(left - 1);
            if out_of_time() {
                break;
            }
        }
        if self.terms_left == Some(0) {
            self.done = true;
            if !self.input().at_end() {
                return self.fail();
            }
            for doc in &mut self.out.docs {
                doc.terms.shrink_to_fit();
            }
        }
        self.done
    }

    pub fn failed(&self) -> bool {
        self.failed
    }

    /// The decoded index (empty when it failed or is not done).
    pub fn take(&mut self) -> SearchIndex {
        if self.failed || !self.done {
            return SearchIndex::default();
        }
        std::mem::take(&mut self.out)
    }
}

/// `detail::decodeSearch`: a whole section at once; `None` when malformed.
pub fn decode_search(body: &[u8]) -> Option<SearchIndex> {
    let mut d = SearchDecoder::new(Arc::from(body), 0..body.len());
    while !d.step(&mut || false) {}
    if d.failed {
        return None;
    }
    Some(d.take())
}
