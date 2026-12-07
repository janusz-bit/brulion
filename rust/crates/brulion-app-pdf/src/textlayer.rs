//! "Make searchable…" OCR text layer preparation (`src/app/pdf/pdftextlayer.{h,cpp}`).
//!
//! Converts OCR pages from [`brulion_attachments::Page`] into [`brulion_pdfoutline::PageText`]
//! ready for [`brulion_pdfoutline::add_text_layer`].
//!
//! Note on UTF-16 offsets (docs/RUST.md R5/R8): [`brulion_attachments::Word::start`] and
//! [`brulion_attachments::Word::length`] are stored in UTF-16 code units of `page.text` to match
//! the persisted attachment cache format. [`text_layer_of`] slices `page.text` by those UTF-16
//! unit ranges identically to Qt's `QString::mid(start, length)`.

use brulion_attachments::{Page, PageSource};
use brulion_pdfoutline::{LayerWord, PageText};

/// Extracts UTF-8 substring of `text` for the UTF-16 code-unit range `[start, start + length)`,
/// returning `None` when out of bounds or empty.
fn slice_utf16(text: &str, start: i32, length: i32) -> Option<String> {
    if start < 0 || length <= 0 {
        return None;
    }
    let u16_start = usize::try_from(start).ok()?;
    let u16_len = usize::try_from(length).ok()?;
    let u16_end = u16_start.checked_add(u16_len)?;

    let mut pos = 0usize;
    let mut byte_start: Option<usize> = None;
    let mut byte_end: Option<usize> = None;
    for (byte_idx, c) in text.char_indices() {
        if pos == u16_start {
            byte_start = Some(byte_idx);
        }
        if pos == u16_end {
            byte_end = Some(byte_idx);
            break;
        }
        pos += c.len_utf16();
    }
    if byte_end.is_none() && pos == u16_end {
        byte_end = Some(text.len());
    }
    if byte_end.is_none() && u16_end > pos {
        return None;
    }
    if let (Some(b0), Some(b1)) = (byte_start, byte_end) {
        return Some(text[b0..b1].to_owned());
    }
    // Fallback if a hostile word range lands in the middle of a surrogate pair: decode via UTF-16
    // lossily so lone surrogates become U+FFFD (docs/RUST.md P7).
    let units: Vec<u16> = text.encode_utf16().collect();
    if u16_end > units.len() {
        return None;
    }
    Some(String::from_utf16_lossy(&units[u16_start..u16_end]))
}

/// Builds the invisible text layer for OCR pages (`brulion::pdfview::textLayerOf`).
///
/// Only pages with [`PageSource::Ocr`] and at least one valid, non-empty word range are included.
/// Each word's text is sliced from `page.text` at its UTF-16 `(start, length)` range with its
/// normalized page box (`word.bounds`).
pub fn text_layer_of(pages: &[(i32, Page)]) -> Vec<PageText> {
    let mut out = Vec::new();
    for (number, page) in pages {
        if page.source != PageSource::Ocr {
            continue;
        }
        let mut text = PageText {
            page: *number,
            words: Vec::new(),
        };
        for w in &page.words {
            if let Some(word_text) = slice_utf16(&page.text, w.start, w.length) {
                text.words.push(LayerWord {
                    text: word_text,
                    area: w.bounds,
                });
            }
        }
        if !text.words.is_empty() {
            out.push(text);
        }
    }
    out
}
