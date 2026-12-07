//! The QR code sharing area's logic — the Rust side of `src/app/qr` (docs/UI.md "QR code";
//! docs/RUST.md Phase 7): no Qt, no drawing, no I/O of its own. Block references (`((id))`) in
//! plain text come through [`host::QrHost`]; Qt signals become events drained with
//! `take_events()`.
//!
//! | Module (C++ header) | API |
//! |---|---|
//! | [`host`] (`EditorHost::blockText`) | [`host::QrHost`], [`host::MapQrHost`] |
//! | [`share`] (`qrshare.h`) | [`share::QrShare`], [`share::ShareState`], [`share::ShareEvent`] |
//! | [`view`] (`qrcodeview.h`) | [`view::QrCodeView`], [`view::ViewEvent`], [`view::QrPicture`], [`view::PaintPlan`], [`view::DeviceRect`], [`view::LogicalRect`], [`view::RgbaBuffer`], [`view::pixels_per_module`], [`view::picture`] |
//!
//! # Differences from the C++
//!
//! * `QrShare::state()` is typed as [`share::ShareState`] (with [`share::ShareState::as_str`]
//!   returning `"ok"` / `"empty"` / `"tooLong"`).
//! * Qt signals (`textChanged`, `partChanged`, `codeChanged`, `modulePixelsChanged`, …) are
//!   collected in FIFO order and taken with `take_events()`.
//! * `QrCodeView::paint(QPainter *)` is replaced by [`view::QrCodeView::paint_plan`] (device-pixel
//!   background square and row-merged dark module runs, convertible to logical coordinates) and
//!   [`view::QrCodeView::paint_to_buffer`] (transparent RGBA8888 canvas with sharp black/white
//!   squares).
//! * `QrCodeView::picture` returns `Option<QrPicture>` (8-bit grayscale buffer) rather than a
//!   `QImage`.

#![forbid(unsafe_code)]

pub mod host;
pub mod share;
pub mod view;

pub use host::{MapQrHost, QrHost};
pub use share::{QrShare, ShareEvent, ShareState};
pub use view::{
    DeviceRect, LogicalRect, PaintPlan, QrCodeView, QrPicture, RgbaBuffer, ViewEvent, picture,
    pixels_per_module,
};
