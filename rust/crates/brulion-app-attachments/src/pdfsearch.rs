//! Searching a PDF or OCR page's text and merging per-character highlight boxes
//! (`src/platform/pdfsearch.{h,cpp}`).
//!
//! Ranges stay in UTF-16 code units so they index directly into
//! [`brulion_attachments::ocr_char_boxes`], which produces one box per UTF-16 unit of a page's
//! text (matching the persisted record format, docs/RUST.md R5/R8).

use brulion_attachments::{Page, ocr_char_boxes};
use brulion_qt::geom::Rect;
use brulion_util::unicode::is_space;

/// The most places [`find_pdf_text`] returns for one page (`platform::MaxPdfHitsPerPage`).
pub const MAX_PDF_HITS_PER_PAGE: usize = 500;

/// A range of a page's text, in UTF-16 code units (`platform::PdfTextRange`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PdfTextRange {
    pub start: usize,
    pub length: usize,
}

/// One highlight rectangle returned by [`crate::AttachmentIndexer::match_rects`].
///
/// Mirrors the QML `{x, y, width, height, box}` map returned by `AttachmentIndexer::matchRects`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct MatchRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub bounds: Rect,
}

impl MatchRect {
    pub fn from_rect(r: Rect) -> Self {
        MatchRect {
            x: r.left(),
            y: r.top(),
            width: r.width(),
            height: r.height(),
            bounds: r,
        }
    }
}

/// Soft hyphen (U+00AD) and PDFium's line-end hyphen marker (U+0002).
fn ignored(u: u16) -> bool {
    u == 0x00AD || u == 0x0002
}

fn unit_is_space(u: u16) -> bool {
    u == 0x2028 || u == 0x2029 || char::from_u32(u32::from(u)).is_some_and(is_space)
}

/// Folded UTF-16 code units with a map back to the original text's UTF-16 code units.
struct Folded16 {
    text: Vec<u16>,
    map: Vec<usize>,
    original_units: usize,
}

impl Folded16 {
    fn of(s: &str) -> Self {
        let folded = brulion_text::fold_key_with_map(s);
        let mut unit_of_byte = vec![0usize; s.len() + 1];
        let mut units = 0usize;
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
            for u in c.encode_utf16(&mut buf).iter().copied() {
                text.push(u);
                map.push(original);
            }
        }
        map.push(units);
        Folded16 {
            text,
            map,
            original_units: units,
        }
    }

    fn to_original(&self, i: usize) -> usize {
        self.map[i.min(self.map.len() - 1)]
    }
}

/// `folded` with runs of white space collapsed to one ASCII space and ignored units dropped.
fn squeeze_utf16(folded: &[u16], mut map: Option<&mut Vec<usize>>) -> Vec<u16> {
    let mut out = Vec::with_capacity(folded.len());
    if let Some(m) = map.as_deref_mut() {
        m.reserve(folded.len());
    }
    let mut in_space = false;
    for (i, &u) in folded.iter().enumerate() {
        if ignored(u) {
            continue;
        }
        if unit_is_space(u) {
            if in_space {
                continue;
            }
            in_space = true;
            out.push(u16::from(b' '));
        } else {
            in_space = false;
            out.push(u);
        }
        if let Some(m) = map.as_deref_mut() {
            m.push(i);
        }
    }
    out
}

fn trim_spaces(s: &[u16]) -> &[u16] {
    let start = s
        .iter()
        .position(|&u| u != u16::from(b' '))
        .unwrap_or(s.len());
    let end = s
        .iter()
        .rposition(|&u| u != u16::from(b' '))
        .map_or(start, |i| i + 1);
    &s[start..end]
}

fn index_of(haystack: &[u16], needle: &[u16], from: usize) -> Option<usize> {
    if needle.is_empty() || needle.len() > haystack.len() || from > haystack.len() - needle.len() {
        return None;
    }
    (from..=haystack.len() - needle.len()).find(|&i| haystack[i..i + needle.len()] == *needle)
}

/// Where `query` occurs in `text` (`platform::findPdfText`): case- and diacritic-insensitive,
/// whitespace-normalized, soft hyphens ignored, non-overlapping, up to `max_hits`.
pub fn find_pdf_text(text: &str, query: &str, max_hits: usize) -> Vec<PdfTextRange> {
    let mut out = Vec::new();
    if max_hits == 0 || text.is_empty() {
        return out;
    }
    let query_folded: Vec<u16> = brulion_text::fold_key(query).encode_utf16().collect();
    let needle_buf = squeeze_utf16(&query_folded, None);
    let needle = trim_spaces(&needle_buf);
    if needle.is_empty() {
        return out;
    }
    let folded = Folded16::of(text);
    let mut map = Vec::new();
    let haystack = squeeze_utf16(&folded.text, Some(&mut map));
    let mut from = 0;
    while out.len() < max_hits {
        let Some(at) = index_of(&haystack, needle, from) else {
            break;
        };
        let first = map[at];
        let last = map[at + needle.len() - 1] + 1;
        let start = folded.to_original(first);
        let mut end = folded.to_original(last);
        if end <= start {
            end = folded.original_units.min(start + 1);
        }
        out.push(PdfTextRange {
            start,
            length: end.saturating_sub(start),
        });
        from = at + needle.len();
    }
    out
}

/// Whether `box_` is non-empty with finite coordinates (`platform::pdfUsableBox`).
pub fn pdf_usable_box(box_: &Rect) -> bool {
    !box_.is_empty()
        && box_.x.is_finite()
        && box_.y.is_finite()
        && box_.w.is_finite()
        && box_.h.is_finite()
}

/// Line-merged highlight rectangles for `range` over per-unit `boxes` (`platform::pdfRangeRects`).
pub fn pdf_range_rects(boxes: &[Rect], range: PdfTextRange) -> Vec<Rect> {
    let mut out = Vec::new();
    let from = range.start.min(boxes.len());
    let to = range.start.saturating_add(range.length).min(boxes.len());
    let mut line: Option<Rect> = None;
    for box_ in &boxes[from..to] {
        if !pdf_usable_box(box_) {
            continue;
        }
        match line {
            None => line = Some(*box_),
            Some(current) => {
                let limit = current.height().max(box_.height()) / 2.0;
                if (current.center().y - box_.center().y).abs() <= limit {
                    line = Some(current.united(box_));
                } else {
                    out.push(current);
                    line = Some(*box_);
                }
            }
        }
    }
    if let Some(current) = line {
        out.push(current);
    }
    out
}

/// Distinct spellings in `text` of `ranges`, up to `max` (`platform::pdfMatchSpellings`).
pub fn pdf_match_spellings(text: &str, ranges: &[PdfTextRange], max: usize) -> Vec<String> {
    let units: Vec<u16> = text.encode_utf16().collect();
    let mut out = Vec::new();
    for range in ranges {
        if out.len() >= max {
            break;
        }
        let Some(end) = range.start.checked_add(range.length) else {
            continue;
        };
        if range.length == 0 || end > units.len() {
            continue;
        }
        let spelling: String = char::decode_utf16(units[range.start..end].iter().copied())
            .filter_map(Result::ok)
            .collect();
        if !out.contains(&spelling) {
            out.push(spelling);
        }
    }
    out
}

/// Highlight rectangles of `query` on an OCR'd `page` (`AttachmentIndexer::matchRects`).
///
/// Searches the query as a phrase first, then falls back to its space-separated words.
pub fn match_rects_on_page(page: &Page, query: &str) -> Vec<MatchRect> {
    let mut out = Vec::new();
    if page.words.is_empty() || query.trim().is_empty() {
        return out;
    }
    let boxes = ocr_char_boxes(page);
    let mut ranges = find_pdf_text(&page.text, query, MAX_PDF_HITS_PER_PAGE);
    if ranges.is_empty() {
        for word in query.split(' ').filter(|w| !w.is_empty()) {
            ranges.extend(find_pdf_text(&page.text, word, MAX_PDF_HITS_PER_PAGE));
        }
    }
    for range in ranges {
        for rect in pdf_range_rects(&boxes, range) {
            out.push(MatchRect::from_rect(rect));
        }
    }
    out
}
