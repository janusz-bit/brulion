//! Attachments search indexer logic — the UI-free Rust port of `src/app/attachments`
//! (`docs/RUST.md` Phase 7).
//!
//! No Qt, no threads, no async runtime, and no direct file-system I/O live in this crate (R7):
//! vault access, device cache files, PDF text/rendering, document text extraction, image decoding,
//! OCR engines, timers, and the monotonic clock enter through [`host::AttachmentHost`], while Qt's
//! signals become [`events::IndexerEvent`]s drained via [`AttachmentIndexer::take_events`].
//!
//! | Module | C++ / QML source | What |
//! |---|---|---|
//! | [`helpers`] | `attachmentindexer.{h,cpp}` | [`is_searchable_attachment`], [`oriented_box`], [`upgraded_record`], [`pictures_on`], [`document_page_from_ocr`], [`ocr_page_pixels`], [`page_from_ocr`], [`language_names`], [`format_cache_size`] |
//! | [`ocrdata`] | `platform/ocrdata.{h,cpp}` | [`tesseract_code`], [`ocr_languages_for`], [`tessdata_languages`], [`tesseract_library_candidates`], [`tessdata_candidates`] |
//! | [`pdfsearch`] | `platform/pdfsearch.{h,cpp}`, `matchRects` | [`find_pdf_text`], [`pdf_usable_box`], [`pdf_range_rects`], [`pdf_match_spellings`], [`match_rects_on_page`] |
//! | [`cache`] | `m_pages`, `pruneCache` | [`PageCache`] (cost-weighted LRU matching `QCache{64}`), [`select_records_to_prune`] |
//! | [`host`] | platform/vault/PDF/OCR seams | [`AttachmentHost`], [`PdfDocument`], [`OcrEngine`], [`EngineProbe`], [`OcrImage`], [`OcrResult`] |
//! | [`events`] | signals, timers, worker posts | [`IndexerState`], [`IndexerTimer`], [`IndexerEvent`], [`ProgressSnapshot`], [`WorkerMessage`], [`StepOutcome`] |
//! | [`worker`] | `IndexerWorker` | [`AttachmentWorker`] (steppable text-first + per-page OCR queue, 24-page posts, 16-page PDF leases, 8-page OCR saves, cache pruning) |
//! | [`indexer`] | `AttachmentIndexer` | [`AttachmentIndexer`], [`SharedState`], [`PageLookup`] |
//! | [`settings`] | `qml/attachments/AttachmentSettings.qml` | UI-free OCR language toggles and localized status/settings copy via `tr!` |
//! | [`fake_host`] | tests | [`FakeAttachmentHost`], [`FakePdf`], [`FakePdfPage`] |
//!
//! # What stays in the host / UI layer
//!
//! * `attachqml.h`: QML foreign type registration (`QML_FOREIGN`) and QObject property/signal
//!   forwarding (or Tauri v2 command/event bindings in Phase 9).
//! * OS / platform adapters behind [`AttachmentHost`]: background low-priority worker thread
//!   (`QThread::IdlePriority` / `SCHED_IDLE`) and OCR probe pool thread, `PdfReaderPool` / PDFium /
//!   Android `PdfRenderer`, Tesseract dynamic loading (`ocr_tesseract.cpp`), image decoding
//!   (`QImageReader` / `image` crate), real file-system I/O, and external viewer launches.
//!
//! # Differences from the C++ (pinned by tests)
//!
//! * **No threads or timers inside the crate (R7).** `start()`, content coalescing (250 ms), and
//!   manifest debouncing (2000 ms) emit [`IndexerEvent::StartTimer`] / [`IndexerEvent::StopTimer`];
//!   the host calls `fire_start_timer()`, `fire_content_timer()`, `fire_manifest_timer()`.
//!   [`AttachmentWorker`] steps deterministically one file or one OCR page at a time; a multi-threaded
//!   host drives [`AttachmentWorker::step`] on its worker thread.
//! * **UTF-16 offsets preserved where required (R5/R8).** [`PdfTextRange`] and [`PageCache`] costs
//!   stay in UTF-16 code units so ranges index [`brulion_attachments::ocr_char_boxes`] and match
//!   persisted `.bat` records.
//! * **Language display names and cache size formatting.** [`language_names`] uses a built-in ISO
//!   639-2 native-name table (unknown codes stay verbatim) and [`format_cache_size`] formats
//!   traditional 1024-base units with locale decimal commas, without `QLocale`.
//! * **ZIP-based document extraction.** [`AttachmentHost::extract_document_text`] defaults to
//!   [`brulion_attachments::extract_document_text`] (RTF, DOC, PPT); ZIP-based formats (DOCX,
//!   PPTX, ODT, EPUB, XLSX, ODS, ODP) and [`AttachmentHost::read_document_picture`] come through
//!   the host until `brulion-attachments` ports ZIP document extraction.

#![forbid(unsafe_code)]

pub mod cache;
pub mod events;
pub mod fake_host;
pub mod helpers;
pub mod host;
pub mod indexer;
pub mod ocrdata;
pub mod pdfsearch;
pub mod settings;
pub mod worker;

pub use cache::{
    PAGE_CACHE_CAPACITY, PageCache, notebooks_dir, page_cache_cost, record_path,
    select_records_to_prune,
};
pub use events::{
    FileJob, IndexerEvent, IndexerState, IndexerTimer, OcrJob, ProgressSnapshot, StepOutcome,
    WorkerMessage, WorkerSettings,
};
pub use fake_host::{FakeAttachmentHost, FakePdf, FakePdfPage, OcrResponder};
pub use helpers::{
    DEFAULT_CACHE_BYTES, EXTRACTOR_VERSION, ImageTransformation, MAX_OCR_PIXELS, MAX_PDF_PAGE_SIDE,
    MAX_PICTURE_BYTES, MAX_PICTURES_PER_PAGE, MIN_TEXT_LAYER_LETTERS, PixelSize,
    document_page_from_ocr, file_version, format_cache_size, image_suffix, is_ocr_picture,
    is_searchable_attachment, kind_of_file, language_names, letters_in, ocr_page_pixels,
    ocr_picture_target_size, ocr_upscaled_size, oriented_box, page_from_ocr, pages_for_ocr,
    pdf_page_pixels, pictures_on, upgraded_record, wants_ocr, with_own_words,
};
pub use host::{
    AttachmentHost, CacheFileInfo, EngineProbe, OcrBox, OcrEngine, OcrImage, OcrResult, OcrWord,
    PdfDocument, PdfOpenResult,
};
pub use indexer::{
    AttachmentIndexer, CONTENT_COALESCE_MS, MANIFEST_SAVE_DELAY_MS, PageLookup, START_DELAY_MS,
    SharedState,
};
pub use ocrdata::{
    ocr_languages_for, tessdata_candidates, tessdata_languages, tesseract_code,
    tesseract_library_candidates,
};
pub use pdfsearch::{
    MAX_PDF_HITS_PER_PAGE, MatchRect, PdfTextRange, find_pdf_text, match_rects_on_page,
    pdf_match_spellings, pdf_range_rects, pdf_usable_box,
};
pub use worker::{
    AttachmentWorker, OCR_PAGES_PER_SAVE, PAGES_PER_LEASE, PAGES_PER_POST, PROGRESS_THROTTLE_MS,
};
