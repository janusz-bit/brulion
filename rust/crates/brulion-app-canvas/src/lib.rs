//! The canvas view's logic — the Rust side of `src/app/canvas` (docs/UI.md "Canvas view",
//! docs/RUST.md Phase 7): no Qt, no drawing, no filesystem I/O, no clock of its own (R7). Text is
//! UTF-8 with byte offsets (R5); limits counted in UTF-16 code units by the C++ keep that count.
//!
//! | Module (C++ header) | API |
//! |---|---|
//! | [`editor`] (`canvaseditor.h`, `canvaseditor.cpp`, `canvaseditor_input.cpp`) | [`editor::CanvasEditor`]: load/save/external merge, undo/redo, pan/zoom/fit/animated view, selection, mouse/hover/wheel/pinch/touch gestures, CRUD edits, clipboard copy/cut/paste, SVG export, [`editor::NodeData`], [`editor::EdgeData`], [`editor::LoadStatus`], [`editor::PasteResult`], [`editor::text_card_size`] |
//! | [`models`] (`canvasmodels.h`, `canvasmodels.cpp`) | [`models::CanvasNodeModel`], [`models::CanvasEdgeModel`], [`models::NodeRow`], [`models::EdgeRow`], [`models::FileKind`], [`models::arrows_path`], [`models::title_of`] |
//! | [`cards`] (`canvascards.h`, `canvascards.cpp`, `canvasimageprovider.h`) | [`cards::CanvasCards`], [`cards::CanvasColors`], [`cards::CanvasCardContent`], [`cards::CardPreview`], [`cards::CardRow`], [`cards::canvas_image_url`], [`cards::parse_canvas_image_request`], [`cards::canvas_image_layout`] |
//! | [`events`] (signals) | [`events::CanvasEvent`], [`events::ModelEvent`], [`events::NodeModelEvent`], [`events::EdgeModelEvent`], [`events::NodeRole`], [`events::EdgeRole`], [`events::CardsEvent`], [`events::CardContentEvent`], [`events::MouseButton`], [`events::Modifiers`], [`events::CursorShape`] |
//!
//! # Host-side seams
//!
//! * Qt SVG / PNG rasterization (`QSvgRenderer` + `QPainter` in `CanvasEditor::exportPicture` for
//!   PNG and `CanvasImageProvider::picture` / `requestImage`) stays on the host side; this crate
//!   produces the SVG bytes ([`editor::CanvasEditor::export_svg`],
//!   [`cards::canvas_image_layout`]) and target pixel dimensions
//!   ([`editor::CanvasEditor::export_png_size`], [`cards::CanvasImageLayout::size`]).
//! * Scene-to-item coordinate mapping (`QQuickItem::mapFromScene` in `canvasAtScene` /
//!   `containsScene`) stays in the thin `QQuickItem` shell, which forwards local coordinates to
//!   [`editor::CanvasEditor::to_canvas`] and [`editor::CanvasEditor::contains_local`].
//! * Filesystem metadata (`mtime`, size) for `image://canvas/...` cache-busting query parameters
//!   is supplied via [`cards::CanvasCards::set_file_stamp`] or [`cards::canvas_image_url`].
//! * Long-press timers (`500 ms`), animated view interpolation (`220 ms`, `OutCubic`), and
//!   monotonic touch timestamps (`350 ms` double-tap window) are driven by the host.

#![forbid(unsafe_code)]

pub mod cards;
pub mod editor;
pub mod events;
pub mod models;

pub use cards::{
    CANVAS_IMAGE_MAX_SIDE, CanvasCardContent, CanvasCards, CanvasColors, CanvasImageLayout,
    CanvasImageRequest, CardPreview, CardRow, FileStampFn, canvas_image_layout, canvas_image_url,
    parse_canvas_image_request,
};
pub use editor::{
    CanvasEditor, EdgeData, LoadStatus, NativeGesture, NodeData, PasteKind, PasteResult,
    TouchEvent, TouchPoint, TouchPointState, WheelEvent, text_card_size,
};
pub use events::{
    CanvasEvent, CardContentEvent, CardsEvent, CursorShape, EdgeModelEvent, EdgeRole, ModelEvent,
    Modifiers, MouseButton, NodeModelEvent, NodeRole,
};
pub use models::{
    CanvasEdgeModel, CanvasNodeModel, EdgeRow, FileKind, FileKindOf, NodeRow, arrows_path, title_of,
};
