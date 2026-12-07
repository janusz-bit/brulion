//! Pure PDF text search, character-box selection, clipboard text cleaning, outline title
//! cleaning, and link URL validation (`src/platform/pdfsearch.{h,cpp}`, `src/platform/pdftext.{h,cpp}`).
//!
//! String positions in [`find_pdf_text`], [`pdf_word_at`], and [`pdf_match_spellings`] are UTF-8
//! byte offsets (docs/RUST.md R5). Character-box helpers ([`pdf_range_rects`], [`pdf_nearest_box`],
//! [`pdf_caret_at`], [`pdf_range_between`]) index directly into the caller's `boxes` slice; when
//! `boxes` holds one box per UTF-16 code unit (such as [`brulion_attachments::ocr_char_boxes`]),
//! use [`utf8_range_to_utf16`] or [`pdf_range_rects_for_text`] to convert byte ranges cleanly.

use brulion_qt::geom::{Point, Rect, qmax, qmin};
use brulion_qurl::{ParsingMode, Url};
use brulion_text::{fold_key, fold_key_with_map};
use brulion_util::strings::{cut_length, utf16_len};
use brulion_util::unicode::{is_letter_or_number, is_mark, is_space};
use unicode_properties::{GeneralCategory, UnicodeGeneralCategory};

use crate::backend::{MAX_PDF_TITLE_LENGTH, MAX_PDF_URL_LENGTH};

/// A half-open range `[start, start + length)`.
///
/// Returned by [`find_pdf_text`] and [`pdf_word_at`] in UTF-8 byte offsets, and by
/// [`pdf_range_between`] / [`utf8_range_to_utf16`] in box / UTF-16 indices.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct PdfTextRange {
    pub start: usize,
    pub length: usize,
}

impl PdfTextRange {
    pub const fn new(start: usize, length: usize) -> Self {
        Self { start, length }
    }

    pub const fn is_empty(self) -> bool {
        self.length == 0
    }

    pub const fn end(self) -> usize {
        self.start.saturating_add(self.length)
    }
}

fn ignored_search_char(c: char) -> bool {
    c == '\u{00AD}' || c == '\u{0002}'
}

fn is_pdf_space(c: char) -> bool {
    is_space(c) || c == '\u{2028}' || c == '\u{2029}'
}

fn is_control(c: char) -> bool {
    matches!(
        c.general_category(),
        GeneralCategory::Control | GeneralCategory::Format
    ) || c == '\u{2028}'
        || c == '\u{2029}'
}

/// Collapses runs of whitespace into a single `' '` and drops soft hyphens (`U+00AD`) and PDFium's
/// line-end hyphen marker (`U+0002`). When `map` is provided, `map[i]` records the byte offset in
/// `folded` of the character that produced byte `i` of the returned string.
fn squeeze(folded: &str, mut map: Option<&mut Vec<usize>>) -> String {
    let mut out = String::with_capacity(folded.len());
    if let Some(m) = map.as_deref_mut() {
        m.reserve(folded.len());
    }
    let mut in_space = false;
    for (byte_idx, c) in folded.char_indices() {
        if ignored_search_char(c) {
            continue;
        }
        if is_pdf_space(c) {
            if in_space {
                continue;
            }
            in_space = true;
            out.push(' ');
            if let Some(m) = map.as_deref_mut() {
                m.push(byte_idx);
            }
        } else {
            in_space = false;
            out.push(c);
            if let Some(m) = map.as_deref_mut() {
                m.resize(out.len(), byte_idx);
            }
        }
    }
    out
}

/// Case- and diacritics-insensitive search over `text` (`brulion::platform::findPdfText`).
///
/// Any run of whitespace matches any other run; soft hyphens (`U+00AD`) and `U+0002` are ignored.
/// Returns up to `max_hits` non-overlapping matches left-to-right in UTF-8 byte offsets, never
/// splitting a character or separating a base letter from its combining marks.
pub fn find_pdf_text(text: &str, query: &str, max_hits: usize) -> Vec<PdfTextRange> {
    let mut out = Vec::new();
    if max_hits == 0 || text.is_empty() {
        return out;
    }
    let needle_owned = squeeze(&fold_key(query), None);
    let needle = needle_owned.trim();
    if needle.is_empty() {
        return out;
    }
    let folded = fold_key_with_map(text);
    let mut map = Vec::new();
    let haystack = squeeze(&folded.text, Some(&mut map));
    let mut pos = 0;
    while out.len() < max_hits {
        let Some(rel) = haystack[pos..].find(needle) else {
            break;
        };
        let at = pos + rel;
        let first = map[at];
        let last_char_start = map[at + needle.len() - 1];
        let last_char_len = folded.text[last_char_start..]
            .chars()
            .next()
            .map_or(0, char::len_utf8);
        let after_last = last_char_start + last_char_len;
        let start = folded.to_original(first);
        let mut end = folded.to_original(after_last);
        if end <= start {
            let step = text[start..].chars().next().map_or(0, char::len_utf8);
            end = text.len().min(start + step);
        }
        out.push(PdfTextRange::new(start, end.saturating_sub(start)));
        pos = at + needle.len();
    }
    out
}

/// Converts a UTF-8 byte range in `text` to a UTF-16 code-unit range.
pub fn utf8_range_to_utf16(text: &str, range: PdfTextRange) -> PdfTextRange {
    let mut start = range.start.min(text.len());
    while start > 0 && !text.is_char_boundary(start) {
        start -= 1;
    }
    let mut end = range.end().min(text.len());
    while end < text.len() && !text.is_char_boundary(end) {
        end += 1;
    }
    let u16_start = utf16_len(&text[..start]);
    let u16_len = if end >= start {
        utf16_len(&text[start..end])
    } else {
        0
    };
    PdfTextRange::new(u16_start, u16_len)
}

/// Whether `box_` from a PDF is non-empty with all finite coordinates (`platform::pdfUsableBox`).
pub fn pdf_usable_box(rect: Rect) -> bool {
    !rect.is_empty()
        && rect.x.is_finite()
        && rect.y.is_finite()
        && rect.w.is_finite()
        && rect.h.is_finite()
}

/// Merges per-unit boxes covered by `range` into line rectangles (`platform::pdfRangeRects`):
/// consecutive usable boxes whose vertical centres lie within half the taller box's height are
/// united into one rectangle per line.
pub fn pdf_range_rects(boxes: &[Rect], range: PdfTextRange) -> Vec<Rect> {
    let mut out = Vec::new();
    let from = range.start.min(boxes.len());
    let to = range.end().min(boxes.len()).max(from);
    let mut line = Rect::default();
    for &b in &boxes[from..to] {
        if !pdf_usable_box(b) {
            continue;
        }
        if line.is_null() {
            line = b;
            continue;
        }
        let limit = qmax(line.height(), b.height()) / 2.0;
        if (line.center().y - b.center().y).abs() <= limit {
            line = line.united(&b);
        } else {
            out.push(line);
            line = b;
        }
    }
    if !line.is_null() {
        out.push(line);
    }
    out
}

/// Convenience wrapper combining [`utf8_range_to_utf16`] and [`pdf_range_rects`] for callers whose
/// `utf16_boxes` has one [`Rect`] per UTF-16 code unit of `text` (such as OCR boxes from
/// [`brulion_attachments::ocr_char_boxes`]).
pub fn pdf_range_rects_for_text(
    text: &str,
    utf16_boxes: &[Rect],
    byte_range: PdfTextRange,
) -> Vec<Rect> {
    pdf_range_rects(utf16_boxes, utf8_range_to_utf16(text, byte_range))
}

/// Distinct spellings in `text` of UTF-8 byte `ranges`, up to `max`, in order of first occurrence
/// (`platform::pdfMatchSpellings`).
pub fn pdf_match_spellings(text: &str, ranges: &[PdfTextRange], max: usize) -> Vec<String> {
    let mut out = Vec::new();
    for &range in ranges {
        if out.len() >= max {
            break;
        }
        let end = range.end();
        if range.is_empty()
            || end > text.len()
            || !text.is_char_boundary(range.start)
            || !text.is_char_boundary(end)
        {
            continue;
        }
        let spelling = &text[range.start..end];
        if !out.iter().any(|s: &String| s == spelling) {
            out.push(spelling.to_owned());
        }
    }
    out
}

fn outside(v: f64, lo: f64, hi: f64) -> f64 {
    if v < lo {
        lo - v
    } else if v > hi {
        v - hi
    } else {
        0.0
    }
}

/// Index of the box nearest to `point`, or `None` if no usable box exists or `point` is not finite
/// (`platform::pdfNearestBox`).
pub fn pdf_nearest_box(boxes: &[Rect], point: Point) -> Option<usize> {
    if !point.x.is_finite() || !point.y.is_finite() {
        return None;
    }
    let mut best: Option<usize> = None;
    let mut best_dy = f64::INFINITY;
    let mut best_dx = f64::INFINITY;
    for (i, &b) in boxes.iter().enumerate() {
        if !pdf_usable_box(b) {
            continue;
        }
        let dy = outside(point.y, b.top(), b.bottom());
        let dx = outside(point.x, b.left(), b.right());
        if dy < best_dy - 0.5 || ((dy - best_dy).abs() <= 0.5 && dx < best_dx) {
            best = Some(i);
            best_dy = qmin(dy, best_dy);
            best_dx = dx;
            if dy == 0.0 && dx == 0.0 {
                break;
            }
        }
    }
    best
}

/// Caret index (`0..=boxes.len()`) nearest to `point`, or `None` when no usable box exists
/// (`platform::pdfCaretAt`).
pub fn pdf_caret_at(boxes: &[Rect], point: Point) -> Option<usize> {
    let best = pdf_nearest_box(boxes, point)?;
    let mut top = f64::INFINITY;
    let mut bottom = f64::NEG_INFINITY;
    for &b in boxes {
        if pdf_usable_box(b) {
            top = qmin(top, b.top());
            bottom = qmax(bottom, b.bottom());
        }
    }
    if point.y < top {
        return Some(0);
    }
    if point.y > bottom {
        return Some(boxes.len());
    }
    let b = boxes[best];
    let mut caret = best;
    if point.x > b.center().x {
        caret = best + 1;
        while caret < boxes.len() && boxes[caret] == b {
            caret += 1;
        }
    } else {
        while caret > 0 && boxes[caret - 1] == b {
            caret -= 1;
        }
    }
    Some(caret)
}

/// Box index range between the carets at `from` and `to` in either order (`platform::pdfRangeBetween`).
pub fn pdf_range_between(boxes: &[Rect], from: Point, to: Point) -> PdfTextRange {
    let (Some(a), Some(b)) = (pdf_caret_at(boxes, from), pdf_caret_at(boxes, to)) else {
        return PdfTextRange::default();
    };
    if a == b {
        return PdfTextRange::default();
    }
    let lo = a.min(b);
    let hi = a.max(b);
    PdfTextRange::new(lo, hi - lo)
}

fn is_word_char(c: char) -> bool {
    is_letter_or_number(c) || is_mark(c) || c == '_' || c > '\u{FFFF}'
}

fn is_joiner(chars: &[(usize, usize, char)], idx: usize) -> bool {
    let c = chars[idx].2;
    let joins = matches!(c, '\'' | '-' | '\u{2019}' | '\u{2010}');
    joins
        && idx > 0
        && idx + 1 < chars.len()
        && is_word_char(chars[idx - 1].2)
        && is_word_char(chars[idx + 1].2)
}

/// Word of `text` containing UTF-8 byte `byte_index` (`platform::pdfWordAt`).
///
/// Letters, digits, combining marks, non-BMP characters (matching UTF-16 surrogate pairs in C++),
/// underscores, and internal apostrophes/hyphens (`'`, `-`, `’`, `‐`) form words. A non-word
/// character returns itself alone; an out-of-range index returns an empty range.
pub fn pdf_word_at(text: &str, byte_index: usize) -> PdfTextRange {
    if byte_index >= text.len() {
        return PdfTextRange::default();
    }
    let chars: Vec<(usize, usize, char)> = text
        .char_indices()
        .map(|(s, c)| (s, s + c.len_utf8(), c))
        .collect();
    let idx = chars
        .partition_point(|&(s, _, _)| s <= byte_index)
        .saturating_sub(1);
    if !is_word_char(chars[idx].2) && !is_joiner(&chars, idx) {
        let (s, e, _) = chars[idx];
        return PdfTextRange::new(s, e - s);
    }
    let mut start = idx;
    while start > 0 && (is_word_char(chars[start - 1].2) || is_joiner(&chars, start - 1)) {
        start -= 1;
    }
    let mut end = idx + 1;
    while end < chars.len() && (is_word_char(chars[end].2) || is_joiner(&chars, end)) {
        end += 1;
    }
    let byte_start = chars[start].0;
    let byte_end = chars[end - 1].1;
    PdfTextRange::new(byte_start, byte_end - byte_start)
}

/// Cleans selected PDF text for the clipboard (`platform::pdfCopyText`): normalizes CRLF/CR and
/// Unicode line/paragraph separators to `\n`, keeps `\t` and `\n`, drops soft hyphens (`U+00AD`),
/// `U+0002`, and other control/format characters, and trims trailing whitespace.
pub fn pdf_copy_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut iter = text.chars().peekable();
    while let Some(c) = iter.next() {
        if c == '\r' {
            out.push('\n');
            if iter.peek() == Some(&'\n') {
                iter.next();
            }
            continue;
        }
        if c == '\n' || c == '\t' {
            out.push(c);
            continue;
        }
        if c == '\u{2028}' || c == '\u{2029}' {
            out.push('\n');
            continue;
        }
        if c == '\u{00AD}' || is_control(c) {
            continue;
        }
        out.push(c);
    }
    let trimmed = out.trim_end_matches(is_space);
    let len = trimmed.len();
    out.truncate(len);
    out
}

/// Cleans an outline entry's title for display (`platform::pdfCleanTitle`): drops non-whitespace
/// control characters, turns whitespace and format characters (such as bidi overrides) into single
/// spaces, trims, and truncates to [`MAX_PDF_TITLE_LENGTH`] UTF-16 code units with `"…"`.
pub fn pdf_clean_title(title: &str) -> String {
    let mut out = String::with_capacity(title.len().min(MAX_PDF_TITLE_LENGTH + 4));
    let mut units = 0usize;
    let mut space = false;
    for c in title.chars() {
        if c.general_category() == GeneralCategory::Control && !is_space(c) {
            continue;
        }
        if is_space(c) || is_control(c) {
            space = !out.is_empty();
            continue;
        }
        if space {
            out.push(' ');
            units += 1;
            space = false;
        }
        out.push(c);
        units += c.len_utf16();
        if units > MAX_PDF_TITLE_LENGTH {
            break;
        }
    }
    if units > MAX_PDF_TITLE_LENGTH {
        let cut = cut_length(&out, MAX_PDF_TITLE_LENGTH - 1);
        out.truncate(cut);
        let trimmed = out.trim_end_matches(is_space).len();
        out.truncate(trimmed);
        out.push('…');
    }
    out
}

/// Validates whether a PDF link URL may be opened externally (`platform::pdfLinkUrlAllowed`):
/// allows only `http://` / `https://` with a non-empty host or `mailto:` with a `user@domain`
/// address, rejecting control characters, whitespace, dangerous schemes (`javascript:`, `file:`),
/// relative paths, and URLs longer than [`MAX_PDF_URL_LENGTH`] UTF-16 units.
pub fn pdf_link_url_allowed(url: &str) -> bool {
    if url.is_empty() || utf16_len(url) > MAX_PDF_URL_LENGTH {
        return false;
    }
    if url.chars().any(|c| {
        let code = u32::from(c);
        code <= 0x20 || code == 0x7f || is_space(c) || is_control(c)
    }) {
        return false;
    }
    let parsed = Url::parse(url, ParsingMode::Strict);
    if !parsed.is_valid() {
        return false;
    }
    let scheme = parsed.scheme().to_ascii_lowercase();
    if scheme == "http" || scheme == "https" {
        return !parsed.host().is_empty();
    }
    if scheme == "mailto" {
        let address = parsed.path_decoded();
        return address.contains('@') && !address.starts_with('@') && !address.ends_with('@');
    }
    false
}
