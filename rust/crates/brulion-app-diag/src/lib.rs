//! The diagnostics area's logic — the Rust side of `src/app/diag` (docs/RUST.md Phase 7):
//! the event log export helpers, the filtered event log list model, the event log controller, and
//! the UI-free state machines and report builders of the browser self-tests. No Qt, no GUI, no
//! async runtime, no I/O or clock of its own (R7).
//!
//! | Module (C++ file) | API |
//! |---|---|
//! | [`export`] (`logexport.h/.cpp`) | [`export::LocalTime`], [`export::ExportInfo`], [`export::export_header`], [`export::suggested_file_name`], [`export::cap_for_clipboard`] |
//! | [`host`] | [`host::PlatformKind`], [`host::DownloadResult`], [`host::LogSource`], [`host::LoggerSource`], [`host::DiagHost`], [`host::local_file_url`] |
//! | [`model`] (`logmodel.h/.cpp`) | [`model::LogRole`], [`model::LogRow`], [`model::LogModelEvent`], [`model::LogModel`] |
//! | [`controller`] (`logcontroller.h/.cpp`) | [`controller::LogControllerEvent`], [`controller::LogController`], [`controller::NORMAL_FILE_BYTES`], [`controller::DETAILED_FILE_BYTES`] |
//! | [`selftest`] (`webselftest.h/.cpp`) | [`selftest::stroke_facts`], [`selftest::parse_self_test_args`], [`selftest::WebPicturesSelfTest`], [`selftest::PenSelfTest`], [`selftest::PdfSelfTest`], [`selftest::LinkPartsSelfTest`], [`selftest::sample_link_boxes`], [`selftest::ChatSelfTest`], [`selftest::MediaSelfTest`], [`selftest::generate_test_tone_wav`] |
//! | [`testing`] | [`testing::MemoryLogFiles`], [`testing::FakeDiagHost`] |
//!
//! # What stays in the Qt / Tauri host shell
//!
//! * QML registration (`src/app/diag/diagqml.h`: `LogsForeign`, `LogModelForeign`) and the
//!   transitional `QObject` / `QAbstractListModel` wrappers while Qt ships.
//! * Visual-tree inspection in `webselftest.cpp` (`QQuickItem` tree walking, `largestCanvas`,
//!   `richTextHolding`, `shownTexts` over `QQuickText`, `DrawingCanvas` Qt Quick item, `QTimer`
//!   wiring, and `startBrowserSelfTests`'s `QQmlApplicationEngine` bootstrap).
//! * Platform services behind [`host::DiagHost`]: clipboard, file save dialogs, Android's
//!   `FileProvider` / share sheet / `MediaStore`, browser downloads, and opening the log folder.
//!
//! # Differences
//!
//! * Signals are returned as events (`take_events()`).
//! * Timers and clocks are driven by the host (`LocalTime`, `tick(now_ms)`).
//! * Interface texts go through `tr!` in the exact C++ contexts (`brulion::diag::LogExport`,
//!   `brulion::diag::LogController`), staying English unless a translator is installed.

#![forbid(unsafe_code)]

pub mod controller;
pub mod export;
pub mod host;
pub mod model;
pub mod selftest;
pub mod testing;

pub use controller::{DETAILED_FILE_BYTES, LogController, LogControllerEvent, NORMAL_FILE_BYTES};
pub use export::{
    DEFAULT_CLIPBOARD_CAP_BYTES, ExportInfo, LocalTime, cap_for_clipboard, export_header,
    format_utc_offset, suggested_file_name,
};
pub use host::{DiagHost, DownloadResult, LogSource, LoggerSource, PlatformKind, local_file_url};
pub use model::{DEFAULT_EARLIER_MAX, LogModel, LogModelEvent, LogRole, LogRow};
