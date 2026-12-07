//! The PDF viewer's UI-free logic — the Rust side of `src/app/pdf` (docs/UI.md "PDF viewer",
//! docs/PERFORMANCE.md "PDF viewer", docs/RUST.md Phase 7): exact page layout, visible-page list
//! model, viewer state machine, search and text selection, outline and links, annotations and OCR
//! text layer, picture request parsing and slot caching, idle reader pooling, and embedded-PDF
//! thumbnail caching.
//!
//! No Qt, no async runtime, no GUI/rendering widget dependencies, and no direct file-system,
//! clipboard, thread-pool, or clock access (docs/RUST.md R7):
//!
//! | Module | C++ file(s) | What |
//! |---|---|---|
//! | [`backend`] | `platform/pdfpages.{h,cpp}` | [`PdfBackend`], [`PdfReader`], [`PdfHost`], [`MonotonicClock`], pixel/DPI/clip bounds, constants |
//! | [`layout`] | `pdflayout.{h,cpp}` | [`PdfPageLayout`], [`Anchor`]: single-column and two-up spread geometry, binary-search hit testing |
//! | [`search`] | `platform/pdfsearch.{h,cpp}`, `platform/pdftext.{h,cpp}` | case-/diacritics-insensitive search, character-box selection, clipboard text cleaning, title cleaning, link URL guard |
//! | [`textlayer`] | `pdftextlayer.{h,cpp}` | [`text_layer_of`]: OCR pages into [`brulion_pdfoutline::PageText`] |
//! | [`annotations`] | `brulion-pdfoutline` integration | outline extraction with cleaned titles, annotation persistence, OCR text-layer embedding |
//! | [`picture`] | `pdfpicture.{h,cpp}` | [`parse_picture_id`], [`picture_pixels`], [`render_picture`] |
//! | [`pool`] | `pdfrenderpool.{h,cpp}` | [`RenderPriority`], [`PdfReaderPool`], [`ReaderLease`], password holds, sync suspension, expiry |
//! | [`pagepictures`] | `pdfpagepictures.{h,cpp}` | [`PdfPagePictures`]: slot-keyed base/detail picture state machine |
//! | [`thumbnails`] | `pdfthumbnails.{h,cpp}` | [`PdfThumbnails`]: PNG `tEXt` metadata cache, `.err` JSON cache, LRU memory map, pruning |
//! | [`viewmodel`] | `pdfviewmodel.{h,cpp}` | [`PdfViewModel`], [`PdfVisiblePages`]: full viewer state machine, search, selection, outline, links, zoom, spreads |
//! | [`testing`] | — | [`testing::FakePdfBackend`], [`testing::FakePdfHost`], [`testing::FakeClock`], [`testing::FakeDocument`] |
//!
//! # What stays in the host (Phase 9 / platform layer)
//!
//! * `pdfqml.h` (QML `QML_FOREIGN` registration) and `pdfviewimageprovider.{h,cpp}`
//!   (`QQuickAsyncImageProvider` / `QQuickTextureFactory` QtQuick plumbing).
//! * Native PDF rasterizers (`pdfpages_pdfium.cpp` / `pdfium-render`, Android `PdfRenderer`
//!   through Kotlin, WebView / browser PDF backend).
//! * OS worker thread pool (`MAX_RENDER_THREADS = 2`), host timers (`QTimer` / Tauri / browser
//!   timers), real filesystem (`ThumbnailCacheFs`), and clipboard (`PdfHost`).
//!
//! # UTF-8 vs UTF-16 offsets (docs/RUST.md R5 / R8)
//!
//! * Text search ([`search::find_pdf_text`], [`search::pdf_word_at`],
//!   [`search::pdf_match_spellings`]) and [`PdfTextHit`] / [`PdfTextSelection`] use **UTF-8 byte
//!   offsets** (R5).
//! * Persisted OCR records ([`brulion_attachments::Word::start`] / `length` and
//!   [`brulion_attachments::ocr_char_boxes`]) keep **UTF-16 code-unit** offsets (R8);
//!   [`textlayer::text_layer_of`] slices `page.text` by UTF-16 units and [`viewmodel::OcrText`]
//!   converts UTF-8 match ranges to UTF-16 via [`search::utf8_range_to_utf16`] before indexing
//!   into `boxes`.
//! * Title and URL length caps ([`MAX_PDF_TITLE_LENGTH`], [`MAX_PDF_URL_LENGTH`]) are counted in
//!   UTF-16 code units to match C++.
//!
//! # Known differences from the C++
//!
//! * `-1` sentinels (`indexAt`, `rowOf`, `firstOfRow`, `outlineIndexForPage`, `currentHit`) and
//!   `(NaN, NaN)` return points (`nextHit`, `previousHit`) are `Option<_>`.
//! * `QVariantMap` results (`detail`, `hitRects`, `selectionRects`, `outline`, `linkRects`) are
//!   typed structs (`DetailTile`, `HitRect`, `SelectionRect`, `OutlineEntry`, `LinkEntry`).
//! * `PdfReaderPool` is an explicit `Arc`-backed value rather than a process-wide singleton, and
//!   `OcrLookup` is configured per [`PdfViewModel`] instance.
//! * Signals are returned as events (`take_events()` / `take_visible_page_events()`); timers and
//!   worker tasks are explicit state/jobs driven by the host (`take_jobs()`, `apply_job_result()`,
//!   `fire_*_timer()`, `run_queued()`).
//! * Interface messages use `tr!("brulion::pdfview::PdfViewModel", …)` and return English unless
//!   a translator is installed via `brulion-tr`.

#![forbid(unsafe_code)]

pub mod annotations;
pub mod backend;
pub mod layout;
pub mod pagepictures;
pub mod picture;
pub mod pool;
pub mod search;
pub mod testing;
pub mod textlayer;
pub mod thumbnails;
pub mod viewmodel;

pub use annotations::{apply_ocr_text_layer, outline_items_from_pdf_bytes};
pub use backend::{
    IntRect, IntSize, MAX_PDF_CLIP_PIXELS, MAX_PDF_FULL_SIDE, MAX_PDF_HITS_PER_PAGE,
    MAX_PDF_LINKS_PER_PAGE, MAX_PDF_OUTLINE_DEPTH, MAX_PDF_OUTLINE_ITEMS, MAX_PDF_PAGE_SIDE,
    MAX_PDF_PASSWORD_LENGTH, MAX_PDF_TITLE_LENGTH, MAX_PDF_URL_LENGTH, MonotonicClock, PdfBackend,
    PdfCapabilities, PdfHost, PdfInfo, PdfLink, PdfOutlineItem, PdfReader, PdfTextHit,
    PdfTextSelection, clip_of, failed_picture, pdf_page_pixels, pdf_render_dpi, rect_intersected,
};
pub use layout::{Anchor, PdfPageLayout};
pub use pagepictures::{PagePictureEvent, PagePictureJob, PagePictureResult, PdfPagePictures};
pub use picture::{PdfPictureRequest, parse_picture_id, picture_pixels, render_picture};
pub use pool::{MAX_RENDER_THREADS, PdfReaderPool, ReaderLease, ReaderPoolEvent, RenderPriority};
pub use search::{
    PdfTextRange, find_pdf_text, pdf_caret_at, pdf_clean_title, pdf_copy_text,
    pdf_link_url_allowed, pdf_match_spellings, pdf_nearest_box, pdf_range_between, pdf_range_rects,
    pdf_range_rects_for_text, pdf_usable_box, pdf_word_at, utf8_range_to_utf16,
};
pub use textlayer::text_layer_of;
pub use thumbnails::{
    CacheFileInfo, HEIGHT_KEY, MemoryCacheFs, PAGES_KEY, PdfThumbnails, PngMeta, PruneJob,
    ThumbnailCacheFs, ThumbnailEntry, ThumbnailEvent, ThumbnailJob, ThumbnailRendered,
    ThumbnailRenderer, ThumbnailResult, ThumbnailState, UtcClock, WIDTH_KEY, encode_png_with_text,
    pool_thumbnail_renderer, read_png_meta,
};
pub use viewmodel::{
    DetailTile, HitRect, LinkEntry, OcrLookup, OcrText, OutlineEntry, PdfViewModel,
    PdfVisiblePages, SelectionRect, Status, ViewJob, ViewJobResult, ViewModelEvent,
    VisiblePageRole, VisiblePageRow, VisiblePagesEvent,
};
