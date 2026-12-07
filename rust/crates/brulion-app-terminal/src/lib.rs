//! The terminal panel's UI-free app logic (`src/app/terminal`, docs/CODE-TERMINAL.md,
//! docs/RUST.md Phase 7): no Qt, no async runtime, no drawing, and no direct PTY / filesystem /
//! clipboard / clock I/O. Platform services enter through [`host::TerminalHost`] and
//! [`host::PtyTransport`] (R7); Qt signals become queued events (`take_events()`).
//!
//! | Module (C++ file) | API |
//! |---|---|
//! | [`shell`] (`shelllaunch.{h,cpp}`) | [`shell::ShellKind`], [`shell::ShellLaunch`], [`shell::shell_kind`], [`shell::shell_launch`], [`shell::power_shell_script`], [`shell::power_shell_encoded`], [`shell::is_appimage_variable`] |
//! | [`colors`] (`terminalpicture.h`, `terminalview.cpp`) | [`colors::RgbColor`], [`colors::default_ansi_colors`], [`colors::xterm_color`], [`colors::contrast_ratio`], [`colors::readable_on`], [`colors::resolve_color`], [`colors::resolve_cell_colors`], [`colors::TerminalCellMetrics`], [`colors::TerminalPicture`] |
//! | [`shortcuts`] (`terminalview.cpp`'s `QKeySequence`) | [`shortcuts::KeyCombo`], [`shortcuts::parse_key_combo`], [`shortcuts::qt_key`] |
//! | [`host`] | [`host::TerminalPlatform`], [`host::PtyStart`], [`host::PtyEvent`], [`host::PtyTransport`], [`host::TerminalHost`] |
//! | [`session`] (`terminalsession.{h,cpp}`) | [`session::TerminalSession`], [`session::SessionId`], [`session::SessionHandle`], [`session::RemotePlace`], [`session::SessionEvent`] |
//! | [`group`] (`terminalgroup.{h,cpp}`) | [`group::TerminalGroup`], [`group::Orientation`], [`group::SessionRow`], [`group::GroupEvent`], [`group::moved_edge`] |
//! | [`thread`] (`terminalthread.{h,cpp}`) | [`thread::TerminalThread`], [`thread::Restored`], [`thread::TabRow`], [`thread::ThreadEvent`] |
//! | [`registry`] (`terminalregistry.{h,cpp}`) | [`registry::TerminalRegistry`], [`registry::SettleScript`], [`registry::RegistryEvent`] |
//! | [`view`] (`terminalview.{h,cpp}`) | [`view::TerminalView`], [`view::MouseButton`], [`view::PointerCursor`], [`view::SelectionUnit`], [`view::TextPos`], [`view::HoverLink`], [`view::ViewEvent`], [`view::chat_block`], [`view::is_word_char`] |
//! | [`testing`] | [`testing::TestClock`], [`testing::FakePty`], [`testing::FakePtyHandle`], [`testing::FakeTerminalHost`] |
//!
//! # What stays in the host
//!
//! * Platform PTY syscalls (`src/platform/pty*` — POSIX `openpty`, Windows ConPTY).
//! * Pure painting (`TerminalView::paint*`, `TerminalAtrament` / `TerminalScreen` GPU rendering,
//!   or the Tauri v2 frontend renderer consuming [`colors::TerminalPicture`] + `Screen`).
//! * QML registration (`terminalqml.h`) and notebook / `AppSettings` wiring (`terminalwiring.cpp`).
//!
//! # Differences from C++
//!
//! * Signals are events drained with `take_events()`; timers are driven by the host via
//!   `next_timer_ms()` / `run_timers()` (R7).
//! * Platform differences (Windows shell launching, label-over-console title precedence, raw
//!   NTSTATUS exit codes; macOS Command shortcuts and Control↔Meta swapping) are selected via
//!   [`host::TerminalPlatform`] on [`host::TerminalHost`] so every platform's behaviour is
//!   testable anywhere.
//! * `None` represents the C++ `-1` for `focus_index`, `current_index`, and `find_index`;
//!   `exit_code` keeps `-1` before exit (matching the JSON/QML contract).
//! * `chat_block` takes `home` explicitly instead of calling `QDir::homePath()`.
//! * Plural messages (`%n`) replace `%n` directly after `tr!` in the C++ context
//!   `brulion::terminal::TerminalThread` (matching `brulion-app-code`).

#![forbid(unsafe_code)]

pub mod colors;
pub mod group;
pub mod host;
pub mod registry;
pub mod session;
pub mod shell;
pub mod shortcuts;
pub mod testing;
pub mod thread;
pub mod view;

pub use colors::{
    RgbColor, TerminalCellMetrics, TerminalPicture, contrast_ratio, default_ansi_colors,
    default_background, default_cursor, default_foreground, default_selection, luminance,
    mix_color, readable_on, resolve_cell_colors, resolve_color, xterm_color,
};
pub use group::{GroupEvent, Orientation, SessionRow, TerminalGroup, moved_edge};
pub use host::{PtyEvent, PtyStart, PtyTransport, TerminalHost, TerminalPlatform};
pub use registry::{LayoutSaver, RegistryEvent, RemoteResolver, SettleScript, TerminalRegistry};
pub use session::{
    RemotePlace, SessionEvent, SessionHandle, SessionId, SessionRevisions, TerminalSession,
    WeakSessionHandle,
};
pub use shell::{
    ShellKind, ShellLaunch, is_appimage_variable, power_shell_encoded, power_shell_script,
    shell_kind, shell_launch,
};
pub use shortcuts::{KeyCombo, parse_key_combo};
pub use thread::{Restored, RoomLimit, TabRow, TerminalThread, ThreadEvent};
pub use view::{
    HoverLink, MouseButton, PointerCursor, SelectionUnit, TerminalView, TextPos, ViewEvent,
    chat_block, is_word_char,
};
