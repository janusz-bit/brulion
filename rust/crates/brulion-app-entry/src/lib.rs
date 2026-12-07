//! The app entry's UI-free logic — the Rust side of `src/app/entry` (docs/RUST.md Phase 7):
//! command-line and platform startup configuration, font folder resolution and discovery, saved
//! journal scroll-state encoding/decoding and deferred restoration, localized journal labels and
//! column metrics, platform service bridges (clipboard, URL opening, picture codec), and the
//! [`session::AppSession`] lifecycle over narrow host traits. No Qt, no GUI, no async runtime,
//! no direct I/O (R7).
//!
//! | Module (C++ file) | API |
//! |---|---|
//! | [`start`] (`appentry.h`, `linux/linuxstart.{h,cpp}`, `android/brulionprogram.cpp`) | [`start::AppStart`], [`start::DesktopEnv`], [`start::EntryFs`], [`start::DesktopStart`], [`start::linux_start`], [`start::fonts_folder`], [`start::fonts_folder_on_fs`], [`start::font_search_dirs`], [`start::collect_font_files`], [`start::is_font_file`], [`start::android_start`], [`start::FALLBACK_FONT_FAMILIES`] |
//! | [`state`] (`appentry.cpp`: `stateText`, `placeOf`, `restoreWhenListed`) | [`state::JournalViewState`], [`state::encode_saved_state`], [`state::decode_saved_state`], [`state::PendingRestore`] |
//! | [`journal`] (`appentry.cpp`: `journalLook`, `journalMetrics`, `hookJournal`) | [`journal::JournalLook`], [`journal::journal_look`], [`journal::JournalPageMetrics`], [`journal::TextColumn`], [`journal::journal_metrics`], [`journal::text_column`], [`journal::format_journal_date`] |
//! | [`bridges`] (`appentry.cpp`: `PlatformClipboard`, `PlatformPictureCodec`, URL opener) | [`bridges::ClipboardMode`], [`bridges::ClipboardData`], [`bridges::SystemClipboard`], [`bridges::PlatformClipboardBridge`], [`bridges::UrlOpener`], [`bridges::PlatformUrlBridge`], [`bridges::encode_url`], [`bridges::encode_local_file_url`], [`bridges::ImagePlatform`], [`bridges::SvgSize`], [`bridges::PlatformPictureCodecBridge`], [`bridges::parse_svg_size`] |
//! | [`session`] (`appentry.cpp`: `makeApp`, `openApp`, `release`) | [`session::EntryEvent`], [`session::EntryHost`], [`session::AppSession`] |
//! | [`testing`] | [`testing::FakeEntryFs`], [`testing::FakeDesktopEnv`], [`testing::FakeSystemClipboard`], [`testing::FakeUrlOpener`], [`testing::FakeImagePlatform`], [`testing::FakeEntryHost`] |
//!
//! # What stays in the Qt / Tauri / native host shell
//!
//! * `src/app/entry/linux/main.cpp`: Wayland / X11 platform bootstrap, `QtLoopHost` /
//!   `QtDispatcher`, `signalfd` (`SIGTERM`/`SIGINT`), `QCoreApplication`, `QTranslator`,
//!   `exposeAccessibility`, single-instance profile wiring.
//! * `src/app/entry/windows/main.cpp`: `Win32Platform`, `SetConsoleCtrlHandler`,
//!   `QCoreApplication`, `QTranslator`, `exposeToUiAutomation` (and `tst_app_entry_windows.cpp`,
//!   which spawns `brulion-atrament.exe` and inspects Win32 HWNDs / DLLs / process memory).
//! * `src/app/entry/android/brulionprogram.cpp` and `src/app/entry/android/apk/*`: `ensureQt`,
//!   Android `Looper`, `AAssetManager`, `BrulionActivity.kt`, Gradle and manifest packaging.
//! * GUI / Atrament rendering (`JournalView`, `FontCollection`, `Window`, `AccessibilityTree`),
//!   superseded by the Tauri v2 shell in Phase 9.
//!
//! # Differences
//!
//! * Filesystem checks, XDG / standard paths, locales, clipboard, URL launching, and image
//!   decoding are injected via traits rather than global singletons or `QStandardPaths`.
//! * Lifecycle transitions emit [`session::EntryEvent`]s drained with `take_events()`.
//! * Interface texts go through `tr!` in the exact C++ context `ContentJournalDay`, staying
//!   English unless a translator is installed.

#![forbid(unsafe_code)]

pub mod bridges;
pub mod journal;
pub mod session;
pub mod start;
pub mod state;
pub mod testing;

pub use bridges::{
    ClipboardData, ClipboardMode, ImagePlatform, MAX_SVG_BYTES, PlatformClipboardBridge,
    PlatformPictureCodecBridge, PlatformUrlBridge, SvgSize, SystemClipboard, UrlOpener,
    encode_local_file_url, encode_url, parse_svg_size,
};
pub use journal::{
    JournalLook, JournalPageMetrics, TextColumn, format_journal_date, journal_look,
    journal_metrics, text_column,
};
pub use session::{AppSession, EntryEvent, EntryHost};
pub use start::{
    AndroidStartConfig, AndroidStartInput, AppStart, DesktopEnv, DesktopStart, EntryFs,
    FALLBACK_FONT_FAMILIES, FONT_EXTENSIONS, android_start, collect_font_files, font_search_dirs,
    fonts_folder, fonts_folder_on_fs, is_font_file, linux_start,
};
pub use state::{JournalViewState, PendingRestore, decode_saved_state, encode_saved_state};
