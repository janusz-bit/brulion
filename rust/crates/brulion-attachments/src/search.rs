//! The full-text index of the notebook's attachments (`attachmentsearch.h`): a `SearchIndex`
//! (BM25+, prefix of the last word, fuzzy, diacritic-insensitive) with one document per page that
//! has text and one for the file's name. Results come one per file at its best page, with how
//! many of its pages match, an excerpt around the hit and the text the PDF viewer searches for.
//!
//! The excerpt's measures are the C++'s, in UTF-16 units (a window of `max` units, a third before
//! the hit, words kept whole within 16 units).

use std::collections::HashMap;

use brulion_index::search::{Document, SearchIndex};
use brulion_util::unicode::{is_letter_or_number, is_space};

use crate::filters::*;
use crate::formats::is_document_kind;
use crate::record::{Kind, Page, PageSource, Record};

/// The most documents one search ranks before grouping them by file.
const MAX_RANKED: usize = 20_000;
/// Occurrences of one term looked at for an excerpt.
const MAX_OCCURRENCES: usize = 200;

/// A page tokenised for `set` / `set_page`.
#[derive(Debug, Clone, Default)]
pub struct PreparedPage {
    pub page: usize,
    pub document: Document,
    pub ocr: bool,
}

/// A whole file tokenised (`prepare`).
#[derive(Debug, Clone, Default)]
pub struct Prepared {
    pub path: String,
    pub kind: Kind,
    pub page_count: i32,
    pub name: Document,
    pub pages: Vec<PreparedPage>,
}

/// One file found.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Hit {
    pub path: String,
    pub kind: Kind,
    /// The best matching page (1-based; 1 when only the file's name matched).
    pub page: usize,
    /// Pages of the file that match (0: only its name).
    pub matched_pages: usize,
    pub page_count: i32,
    pub score: f64,
    pub literal: usize,
    pub ocr: bool,
    pub name_only: bool,
    /// Folded document terms of the best page that matched.
    pub terms: Vec<String>,
    pub excerpt: String,
    pub find: String,
}

#[derive(Debug, Clone, Default)]
struct File {
    id: u32,
    kind: Kind,
    page_count: i32,
    pages: Vec<usize>,
    ocr_pages: Vec<usize>,
}

/// The text of page `page` of `path` (`None`: unknown — no excerpt then).
pub type PageText<'a> = dyn Fn(&str, usize) -> Option<Page> + 'a;

/// Kinds of files searched.
pub const ALL_KINDS: Scopes = ATTACHMENT_SCOPES;

#[derive(Debug, Default)]
pub struct AttachmentSearch {
    index: SearchIndex,
    files: HashMap<String, File>,
    path_of: HashMap<u32, String>,
    next_id: u32,
}

fn doc_id(file: u32, page: usize) -> String {
    format!("{file}:{page}")
}

fn from_doc_id(id: &str) -> (u32, usize) {
    match id.find(':') {
        Some(colon) if colon > 0 => (
            id[..colon].parse().unwrap_or(0),
            id[colon + 1..].parse().unwrap_or(0),
        ),
        _ => (0, 0),
    }
}

/// The file's name without its extension: "Wykład 3" of "assets/Wykład 3.pdf".
fn name_of(path: &str) -> &str {
    let base = brulion_util::paths::basename(path);
    match base.rfind('.') {
        Some(dot) if dot > 0 => &base[..dot],
        _ => base,
    }
}

impl AttachmentSearch {
    pub fn new() -> Self {
        AttachmentSearch {
            next_id: 1,
            ..AttachmentSearch::default()
        }
    }

    /// One page of a file of `kind`: "recognized" (`Hit::ocr`) when OCR read it — not a
    /// document's.
    pub fn prepare_page(page: usize, text: &Page, kind: Kind) -> PreparedPage {
        PreparedPage {
            page,
            ocr: text.source == PageSource::Ocr && !is_document_kind(kind),
            document: SearchIndex::prepare::<&str>("", &[], &text.text),
        }
    }

    /// Tokenise the file `path`'s record (pure).
    pub fn prepare(path: &str, record: &Record) -> Prepared {
        Prepared {
            path: path.to_owned(),
            kind: record.kind,
            page_count: record.page_count,
            name: SearchIndex::prepare::<&str>(name_of(path), &[], ""),
            pages: record
                .pages
                .iter()
                .enumerate()
                .filter(|(_, p)| !p.text.trim().is_empty())
                .map(|(i, p)| Self::prepare_page(i + 1, p, record.kind))
                .collect(),
        }
    }

    fn remove_docs(&mut self, file: &File) {
        self.index.remove(&doc_id(file.id, 0));
        for &page in &file.pages {
            self.index.remove(&doc_id(file.id, page));
        }
    }

    /// Add or replace a file's documents.
    pub fn set(&mut self, prepared: Prepared) {
        if prepared.path.is_empty() {
            return;
        }
        self.remove(&prepared.path);
        if self.next_id == 0 {
            self.next_id = 1;
        }
        let mut file = File {
            id: self.next_id,
            kind: prepared.kind,
            page_count: prepared.page_count,
            ..File::default()
        };
        self.next_id += 1;
        self.index
            .set_document(&doc_id(file.id, 0), prepared.name, 0);
        for page in prepared.pages {
            if page.page < 1 || page.document.terms.is_empty() {
                continue;
            }
            file.pages.push(page.page);
            if page.ocr {
                file.ocr_pages.push(page.page);
            }
            self.index
                .set_document(&doc_id(file.id, page.page), page.document, 0);
        }
        self.path_of.insert(file.id, prepared.path.clone());
        self.files.insert(prepared.path, file);
    }

    /// Add or replace one page of an indexed file (no-op when the file is not indexed).
    pub fn set_page(&mut self, path: &str, page: PreparedPage) {
        let Some(file) = self.files.get_mut(path) else {
            return;
        };
        if page.page < 1 {
            return;
        }
        let id = doc_id(file.id, page.page);
        file.pages.retain(|&p| p != page.page);
        file.ocr_pages.retain(|&p| p != page.page);
        if page.document.terms.is_empty() {
            self.index.remove(&id);
            return;
        }
        let at = file.pages.partition_point(|&p| p < page.page);
        file.pages.insert(at, page.page);
        if page.ocr {
            let at = file.ocr_pages.partition_point(|&p| p < page.page);
            file.ocr_pages.insert(at, page.page);
        }
        self.index.set_document(&id, page.document, 0);
    }

    pub fn remove(&mut self, path: &str) {
        let Some(file) = self.files.remove(path) else {
            return;
        };
        self.remove_docs(&file);
        self.path_of.remove(&file.id);
    }

    /// The file moved: its pages are kept, its name's document follows the new name.
    pub fn rename(&mut self, from: &str, to: &str) {
        if from == to || !self.files.contains_key(from) {
            return;
        }
        self.remove(to);
        let Some(file) = self.files.remove(from) else {
            return;
        };
        self.index.set_document(
            &doc_id(file.id, 0),
            SearchIndex::prepare::<&str>(name_of(to), &[], ""),
            0,
        );
        self.path_of.insert(file.id, to.to_owned());
        self.files.insert(to.to_owned(), file);
    }

    pub fn clear(&mut self) {
        self.index.clear();
        self.files.clear();
        self.path_of.clear();
    }

    pub fn contains(&self, path: &str) -> bool {
        self.files.contains_key(path)
    }

    pub fn file_count(&self) -> usize {
        self.files.len()
    }

    /// Pages with text indexed.
    pub fn page_count(&self) -> usize {
        self.files.values().map(|f| f.pages.len()).sum()
    }

    pub fn indexed_pages(&self, path: &str) -> usize {
        self.files.get(path).map_or(0, |f| f.pages.len())
    }

    /// The files indexed, sorted (the C++'s come in `QHash` order).
    pub fn paths(&self) -> Vec<String> {
        let mut out: Vec<String> = self.files.keys().cloned().collect();
        out.sort();
        out
    }

    /// Grows with every change.
    pub fn revision(&self) -> u64 {
        self.index.revision()
    }

    /// The best `limit` files for `query`, best first; `kinds`: the attachment scopes searched;
    /// `page_text` gives the text of a hit's page (`None`: no excerpt).
    pub fn search(
        &self,
        query: &str,
        limit: usize,
        kinds: Scopes,
        page_text: Option<&PageText<'_>>,
    ) -> Vec<Hit> {
        let mut out: Vec<Hit> = Vec::new();
        if limit == 0 || self.index.is_empty() || query.trim().is_empty() {
            return out;
        }
        let (pdfs, pictures, documents) = (
            kinds & SCOPE_PDF != 0,
            kinds & SCOPE_PICTURES != 0,
            kinds & SCOPE_DOCUMENTS != 0,
        );
        if !pdfs && !pictures && !documents {
            return out;
        }
        let mut at: HashMap<u32, usize> = HashMap::new();
        let ranked = self.index.len().min(MAX_RANKED);
        for raw in self.index.search(query, ranked) {
            let (id, page) = from_doc_id(&raw.id);
            if let Some(&k) = at.get(&id) {
                let hit = &mut out[k];
                if page > 0 {
                    hit.matched_pages += 1;
                    if hit.name_only {
                        hit.name_only = false;
                        hit.page = page;
                        hit.terms = raw.terms.clone();
                    }
                }
                continue;
            }
            if out.len() >= limit {
                continue;
            }
            let Some(path) = self.path_of.get(&id) else {
                continue;
            };
            let Some(file) = self.files.get(path) else {
                continue;
            };
            let wanted = match file.kind {
                Kind::Pdf => pdfs,
                Kind::Picture => pictures,
                _ => documents,
            };
            if !wanted {
                continue;
            }
            at.insert(id, out.len());
            out.push(Hit {
                path: path.clone(),
                kind: file.kind,
                page_count: file.page_count,
                score: raw.score,
                literal: raw.literal,
                terms: raw.terms.clone(),
                name_only: page == 0,
                page: page.max(1),
                matched_pages: usize::from(page > 0),
                ..Hit::default()
            });
        }
        for hit in &mut out {
            let file = &self.files[&hit.path];
            hit.ocr = !hit.name_only && file.ocr_pages.contains(&hit.page);
            let Some(page_text) = page_text else { continue };
            let Some(page) = page_text(&hit.path, hit.page) else {
                continue;
            };
            let terms: &[String] = if hit.name_only { &[] } else { &hit.terms };
            hit.excerpt = excerpt(&page.text, terms, 160);
            if !hit.name_only {
                hit.find = find_text(&page.text, query, &hit.terms);
            }
        }
        out
    }
}

// ---- UTF-16 helpers ---------------------------------------------------------------------------

/// A text folded (`brulion_text::fold_key`) with a map from its UTF-16 units to the original's.
struct Folded16 {
    text: Vec<u16>,
    /// `map[i]`: the original unit of folded unit `i`; one more entry: the original's length.
    map: Vec<usize>,
}

fn fold16(s: &str) -> Folded16 {
    let folded = brulion_text::fold_key_with_map(s);
    // The original's byte offsets as UTF-16 offsets.
    let mut unit_of_byte = vec![0usize; s.len() + 1];
    let mut units = 0;
    for (b, c) in s.char_indices() {
        unit_of_byte[b] = units;
        units += c.len_utf16();
    }
    unit_of_byte[s.len()] = units;
    let mut text = Vec::with_capacity(folded.text.len());
    let mut map = Vec::with_capacity(folded.text.len() + 1);
    let mut buf = [0u16; 2];
    for (b, c) in folded.text.char_indices() {
        let original = unit_of_byte[folded.map[b]];
        for u in c.encode_utf16(&mut buf) {
            text.push(*u);
            map.push(original);
        }
    }
    map.push(units);
    Folded16 { text, map }
}

impl Folded16 {
    fn to_original(&self, i: usize) -> usize {
        self.map[i.min(self.map.len() - 1)]
    }
}

fn units(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

/// UTF-16 units back to text; a lone surrogate (a cut pair) is dropped, as Qt's `toUtf8` does.
fn text_of(u: &[u16]) -> String {
    char::decode_utf16(u.iter().copied())
        .filter_map(Result::ok)
        .collect()
}

fn unit_is_space(u: u16) -> bool {
    char::from_u32(u32::from(u)).is_some_and(is_space)
}

/// A character of a search token at `i` (a letter or a number), surrogate pairs whole; its
/// length in units.
fn token_at(s: &[u16], i: usize) -> (bool, usize) {
    let u = s[i];
    if (0xD800..0xDC00).contains(&u) && i + 1 < s.len() && (0xDC00..0xE000).contains(&s[i + 1]) {
        let cp = 0x10000 + ((u32::from(u) - 0xD800) << 10) + (u32::from(s[i + 1]) - 0xDC00);
        return (char::from_u32(cp).is_some_and(is_letter_or_number), 2);
    }
    (
        char::from_u32(u32::from(u)).is_some_and(is_letter_or_number),
        1,
    )
}

fn token_before(s: &[u16], i: usize) -> bool {
    if i == 0 {
        return false;
    }
    let mut start = i - 1;
    if start > 0 && (0xDC00..0xE000).contains(&s[start]) && (0xD800..0xDC00).contains(&s[start - 1])
    {
        start -= 1;
    }
    token_at(s, start).0
}

fn index_of(hay: &[u16], needle: &[u16], from: usize) -> Option<usize> {
    if needle.is_empty() || needle.len() > hay.len() {
        return None;
    }
    (from..=hay.len() - needle.len()).find(|&i| hay[i..i + needle.len()] == *needle)
}

/// Where `term` occurs in `folded` as a whole token, at most `max` places.
fn token_occurrences(folded: &[u16], term: &[u16], max: usize) -> Vec<usize> {
    let mut out = Vec::new();
    if term.is_empty() {
        return out;
    }
    let mut at = index_of(folded, term, 0);
    while let Some(i) = at {
        if out.len() >= max {
            break;
        }
        let end = i + term.len();
        if !token_before(folded, i) && (end >= folded.len() || !token_at(folded, end).0) {
            out.push(i);
        }
        at = index_of(folded, term, i + 1);
    }
    out
}

/// Runs of white space (and control characters) as one space, trimmed; soft hyphens dropped.
fn squash(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut space = false;
    for c in s.chars() {
        if c == '\u{AD}' {
            continue;
        }
        if is_space(c) || c.is_control() {
            space = true;
            continue;
        }
        if space && !out.is_empty() {
            out.push(' ');
        }
        space = false;
        out.push(c);
    }
    out
}

/// The excerpt of `text` around the best place of `terms` (folded document terms): about `max`
/// UTF-16 units cut at words with "…", white space squashed; the text's start when none occurs.
pub fn excerpt(text: &str, terms: &[String], max: usize) -> String {
    if text.is_empty() {
        return String::new();
    }
    let max = max.max(20);
    let t = units(text);
    let folded = fold16(text);
    let terms16: Vec<Vec<u16>> = terms.iter().map(|x| units(x)).collect();
    let mut places: Vec<(usize, usize)> = Vec::new();
    for (k, term) in terms16.iter().enumerate() {
        for pos in token_occurrences(&folded.text, term, MAX_OCCURRENCES) {
            places.push((pos, k));
        }
    }
    places.sort_unstable();
    let mut from = 0usize;
    let mut to = t.len().min(max);
    if let Some(&(first, first_term)) = places.first() {
        let (mut best, mut best_term, mut best_count) = (first, first_term, 0);
        for i in 0..places.len() {
            let mut seen: Vec<usize> = Vec::new();
            let mut j = i;
            while j < places.len() && places[j].0 - places[i].0 <= max / 2 {
                if !seen.contains(&places[j].1) {
                    seen.push(places[j].1);
                }
                j += 1;
            }
            if seen.len() > best_count {
                best_count = seen.len();
                best = places[i].0;
                best_term = places[i].1;
            }
        }
        let start = folded.to_original(best) as i64;
        let end = folded.to_original(best + terms16[best_term].len()) as i64;
        let max_i = max as i64;
        let mut f = (start - (max_i - (end - start)) / 3).max(0);
        let tt = (t.len() as i64).min(f + max_i);
        f = f.min(tt - max_i).max(0);
        from = f as usize;
        to = tt as usize;
    }
    if from > 0 {
        let mut k = from;
        while k < t.len() && k - from < 16 && !unit_is_space(t[k - 1]) {
            k += 1;
        }
        if k - from < 16 {
            from = k;
        }
    }
    if to < t.len() {
        let mut k = to;
        while k > from && to - k < 16 && !unit_is_space(t[k]) {
            k -= 1;
        }
        if to - k < 16 && k > from {
            to = k;
        }
    }
    let mut out = squash(&text_of(&t[from..to]));
    if from > 0 {
        out.insert_str(0, "… ");
    }
    if to < t.len() && !squash(&text_of(&t[to..])).is_empty() {
        out.push_str(" …");
    }
    out
}

/// What to search for on a page to show the hit (see `attachmentsearch.h`'s `findText`).
pub fn find_text(text: &str, query: &str, terms: &[String]) -> String {
    let folded = brulion_text::fold_key(text);
    let wanted = squash(&brulion_text::fold_key(query));
    if wanted.contains(' ') && squash(&folded).contains(&wanted) {
        return squash(query);
    }
    let t = units(text);
    if brulion_util::strings::utf16_len(&folded) == t.len() {
        let f = units(&folded);
        for term in terms {
            let term16 = units(term);
            if let Some(&at) = token_occurrences(&f, &term16, 1).first() {
                return text_of(&t[at..at + term16.len()]);
            }
        }
    } else {
        let mapped = fold16(text);
        for term in terms {
            let term16 = units(term);
            if let Some(&at) = token_occurrences(&mapped.text, &term16, 1).first() {
                let start = mapped.to_original(at);
                let end = mapped.to_original(at + term16.len());
                return text_of(&t[start..end.max(start)]);
            }
        }
    }
    terms.first().cloned().unwrap_or_else(|| squash(query))
}
