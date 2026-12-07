//! The drawing editor's logic — the Rust side of `src/app/drawing` (docs/UI.md "Drawing editor",
//! docs/RUST.md Phase 7 "the drawing editor's logic"): no Qt, no `QPainter`, no I/O or clock of
//! its own. What the host gives (the clock, the clipboard, font metrics, raster/SVG decoding,
//! JPEG encoding and PDF page rendering) comes through [`host::DrawingHost`] and
//! [`host::BackdropHost`]; the C++'s signals are returned events.
//!
//! Text is UTF-8 and every position is a byte offset (R5); limits the C++ counts in UTF-16 units
//! (`MAX_PASTED_TEXT`) stay in units so both sides agree.
//!
//! | Module (C++ file) | API |
//! |---|---|
//! | [`canvas`] (`drawingcanvas.{h,cpp}`, `drawingcanvas_tools.cpp`) | [`canvas::DrawingCanvas`]: tools, input state machine (stylus, mouse, touch, wheel, pinch, palm rejection), strokes, shapes, polygons, lasso/box selection, handles, resize/rotate, text editing, undo/redo, viewport, external merge, snapshots, [`canvas::CanvasEvent`] |
//! | [`render`] (`drawingrender.{h,cpp}`) | [`render::Color`], [`render::Affine2D`], [`render::Prepared`], [`render::prepare`], [`render::outline_path`], [`render::paper_plan`], [`render::element_draw_commands`], [`render::plan_drawing_render`], [`render::dark_image`], [`render::TextFontConfig`] |
//! | [`preview`] (`drawingimageprovider.{h,cpp}`, `pdfpageimageprovider.{h,cpp}`) | URL building & parsing, path safety, [`preview::fitted_preview_size`], [`preview::frame_around`], [`preview::looks_dark`], [`preview::plan_drawing_preview`], [`preview::parse_pdf_provider_id`] |
//! | [`backdrops`] (`backdropimage.{h,cpp}`, `backdrops.{h,cpp}`) | [`backdrops::BackdropError`], [`backdrops::PreparedBackdrop`], [`backdrops::encode_backdrop`], [`backdrops::prepare_backdrop_picture`], [`backdrops::prepare_backdrop_pdf_page`], [`backdrops::DrawingBackdrops`] (job queue, page ranges, picker helpers, translated errors/filters) |
//! | [`host`] | [`host::DrawingHost`], [`host::BackdropHost`], [`host::FakeDrawingHost`], [`host::FakeBackdropHost`] |
//!
//! # Differences
//!
//! `QVariantMap` inputs and outputs are typed structs (`TextEditRequest`, `SelectionStyleInfo`,
//! `StylePatch`, `PasteResult`, `PdfInfoResult`, `PreparedBackdrop`); Qt signals are events taken
//! with `take_events()`; the view settle timer (`160 ms`) is host-driven state
//! (`settle_timer_active()` / `fire_settle_timer()`); `QPainter` / `QtSvg` / `QImageReader` /
//! PDF rasterization stay behind host seams and backend-agnostic draw commands.

#![forbid(unsafe_code)]

pub mod backdrops;
pub mod canvas;
pub mod host;
pub mod preview;
pub mod render;
