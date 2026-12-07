//! PDF outline reading, annotation persistence, and OCR text-layer embedding built directly on
//! [`brulion_pdfoutline`] (no duplicated PDF parser or writer).

use brulion_attachments::Page;

pub use brulion_pdfoutline::{
    AnnotateError, Annotation, AnnotationChange, ChangeKind, Entry as RawOutlineEntry, LayerWord,
    Limits as OutlineLimits, NewAnnotation, NewAnnotationKind, PageText, add_annotations,
    add_text_layer, change_annotations, read_annotations, read_outline,
};

use crate::backend::{MAX_PDF_OUTLINE_DEPTH, MAX_PDF_OUTLINE_ITEMS, PdfOutlineItem};
use crate::search::pdf_clean_title;
use crate::textlayer::text_layer_of;

/// Reads a PDF's table of contents directly from its bytes via [`brulion_pdfoutline::read_outline`]
/// and normalizes every title with [`pdf_clean_title`], matching how the viewer's backends present
/// outline entries.
pub fn outline_items_from_pdf_bytes(pdf: &[u8]) -> Vec<PdfOutlineItem> {
    let limits = OutlineLimits {
        max_items: MAX_PDF_OUTLINE_ITEMS,
        max_depth: MAX_PDF_OUTLINE_DEPTH,
        ..OutlineLimits::default()
    };
    read_outline(pdf, &limits)
        .into_iter()
        .map(|entry| PdfOutlineItem {
            title: pdf_clean_title(&entry.title),
            level: i32::try_from(entry.level).unwrap_or(i32::MAX),
            page: i32::try_from(entry.page).unwrap_or(0),
            top: entry.top,
        })
        .collect()
}

/// Applies OCR results from [`brulion_attachments::Page`] records onto `pdf` bytes as an
/// incremental-update invisible text layer via [`text_layer_of`] + [`add_text_layer`].
///
/// Returns `Ok(None)` when `pages` contains no OCR words to embed (leaving the file unchanged),
/// `Ok(Some(updated_pdf))` when the text layer was written, or `Err(AnnotateError)` when the PDF
/// cannot be updated (not a PDF, encrypted, invalid page, or unreadable).
pub fn apply_ocr_text_layer(
    pdf: &[u8],
    pages: &[(i32, Page)],
) -> Result<Option<Vec<u8>>, AnnotateError> {
    let layer = text_layer_of(pages);
    if layer.is_empty() {
        return Ok(None);
    }
    add_text_layer(pdf, &layer, &OutlineLimits::default()).map(Some)
}
