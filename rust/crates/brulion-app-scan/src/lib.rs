//! The photo and document scan area's logic — the Rust side of `src/app/scan` (docs/UI.md
//! "Photo and scan"; docs/RUST.md Phase 7): no Qt, no direct filesystem/clock/image-codec I/O
//! (R7). Cache storage, wall-clock time and image decoding/encoding come through
//! [`host::ScanHost`]; Qt signals become [`session::ScanEvent`]s drained with `take_events()`.
//!
//! | Module (C++ header) | API |
//! |---|---|
//! | [`image`] (`scanimage.h`) | [`image::MAX_PHOTO_SIDE`], [`image::PAGE_QUALITY`], [`image::is_all_gray`], [`image::rgba_over_white`], [`image::rgb_to_rgba`], [`image::shrink_rgb`], [`image::rotate_ccw_90`], [`image::rotate_cw_90`], [`image::render_sample_photo`], [`image::local_path`], [`image::local_file_url`] |
//! | [`page`] (the scanner of the web interface) | [`page::render_page`], [`page::find_corners`], [`page::PageSettings`], [`page::PageLook`], [`page::PageError`] |
//! | [`host`] (cache FS, clock, `QImageReader`/`QImageWriter`) | [`host::ScanHost`], [`host::FakeScanHost`] |
//! | [`session`] (`scansession.h`) | [`session::ScanSession`], [`session::ScanEvent`], [`session::SAMPLE_SIZE`], [`session::SAMPLE_CORNERS`], [`session::folder_of`], [`session::page_of`], [`session::waiting_for`] |
//!
//! # Differences from the C++
//!
//! * Static globals (`setFolderRoot`, `setClock`) become methods on [`host::ScanHost`] (no hidden
//!   global mutable state); free helpers `folder_of`, `page_of` and `waiting_for` take `&dyn
//!   ScanHost` (or the root string).
//! * `QUrl` values (`photo()`, `page_url()`) are UTF-8 URL strings (`file://…` with percent-encoded
//!   paths, or `""` when empty).
//! * `QImage` conversions live in [`image`] over RGBA8888 slices (`rgba_over_white`,
//!   `rgb_to_rgba`) and `brulion_docscan::Rgb`.
//! * Signals are [`session::ScanEvent`]s drained via [`session::ScanSession::take_events`].
//! * User-facing error strings go through `tr!` in the exact C++ context
//!   `brulion::scan::ScanSession`.

#![forbid(unsafe_code)]

pub mod host;
pub mod image;
pub mod page;
pub mod session;

pub use host::{FakeScanHost, ScanHost};
pub use image::{
    MAX_PHOTO_SIDE, PAGE_QUALITY, is_all_gray, local_file_url, local_path, render_sample_photo,
    rgb_to_rgba, rgba_over_white, rotate_ccw_90, rotate_cw_90, shrink_rgb,
};
pub use page::{PageError, PageLook, PageSettings, RenderedPage, find_corners, render_page};
pub use session::{
    SAMPLE_CORNERS, SAMPLE_SIZE, ScanEvent, ScanSession, folder_of, page_of, waiting_for,
};
