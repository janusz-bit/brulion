//! Narrow host traits for the terminal area (docs/RUST.md R7: no Qt, no async runtime, no direct
//! PTY / filesystem / clipboard / clock I/O inside the crate).
//!
//! What stays in the host:
//! * platform pseudo-terminal implementation (`platform::Pty` — POSIX `openpty` / ConPTY),
//! * system clipboard and primary selection,
//! * filesystem existence probes (`is_dir`, `is_file`, `home_dir`),
//! * monotonic clock and timers (driven via `next_timer_ms` / `run_timers`),
//! * rendering (`TerminalView::paint*`, `TerminalAtrament`, or Tauri v2 canvas/WebView),
//! * QML / Tauri registration and notebook wiring (`terminalqml.h`, `terminalwiring.cpp`).

use brulion_acp::ClockHandle;

/// Target host platform behaviour (shell launching, title precedence, exit codes, macOS shortcuts).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TerminalPlatform {
    Unix,
    Windows,
    MacOs,
}

impl TerminalPlatform {
    /// The platform this binary was compiled for.
    pub const fn current() -> Self {
        if cfg!(target_os = "windows") {
            Self::Windows
        } else if cfg!(target_os = "macos") {
            Self::MacOs
        } else {
            Self::Unix
        }
    }
}

/// Parameters for starting a program on a [`PtyTransport`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PtyStart {
    pub program: String,
    pub arguments: Vec<String>,
    /// Verbatim native arguments (Windows `cmd.exe` `/d /s /c "..."`).
    pub native_arguments: String,
    pub working_dir: String,
    /// Environment entries as `NAME=value` (AppImage variables already stripped).
    pub environment: Vec<String>,
    pub columns: usize,
    pub rows: usize,
}

/// Asynchronous events delivered by a [`PtyTransport`] to its [`crate::TerminalSession`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PtyEvent {
    Data(Vec<u8>),
    Finished { exit_code: i32, crashed: bool },
}

/// One pseudo-terminal handle (`platform::Pty` in C++).
pub trait PtyTransport: std::fmt::Debug {
    /// Starts the program described by `spec`.
    fn start(&mut self, spec: &PtyStart) -> Result<(), String>;
    /// Writes raw input bytes to the child.
    fn write(&mut self, bytes: &[u8]);
    /// Updates the pseudo-terminal window size.
    fn resize(&mut self, columns: usize, rows: usize);
    /// Hangs up on the child (SIGHUP / ConPTY close).
    fn terminate(&mut self);
    /// Whether a foreground job other than the shell itself is currently running.
    fn has_foreground_job(&self) -> bool;
    /// Live working directory of the foreground process (e.g. Linux `/proc`), if known.
    fn current_directory(&self) -> Option<String>;
    /// Drains any queued output or exit events ready for the session.
    fn poll(&mut self) -> Vec<PtyEvent>;
}

/// Platform services lent to [`crate::TerminalSession`], [`crate::TerminalThread`],
/// [`crate::TerminalRegistry`] and [`crate::TerminalView`].
///
/// All methods take `&self` so a single `Rc<dyn TerminalHost>` can be shared across sessions,
/// threads, views, and the registry.
pub trait TerminalHost: std::fmt::Debug {
    fn platform(&self) -> TerminalPlatform {
        TerminalPlatform::current()
    }

    /// Whether this device can spawn local pseudo-terminals (`platform::Pty::available()`).
    fn pty_available(&self) -> bool;

    /// Allocates a new (unstarted) pseudo-terminal transport for a session.
    fn create_pty(&self) -> Box<dyn PtyTransport>;

    /// Path to the user's preferred shell (`platform::Pty::userShell()`).
    fn user_shell(&self) -> String;

    /// Default inherited environment entries as `NAME=value` (`platform::Pty::defaultEnvironment()`).
    fn default_environment(&self) -> Vec<String>;

    /// The user's home directory (`QDir::homePath()`).
    fn home_dir(&self) -> String;

    /// Whether `path` exists and is a directory (`QFileInfo(path).isDir()`).
    fn is_dir(&self, path: &str) -> bool;

    /// Whether `path` exists and is a regular file (`QFileInfo(path).isFile()`).
    fn is_file(&self, path: &str) -> bool;

    /// Monotonic clock in milliseconds (for quiet-start, busy/save/find/blink timers).
    fn monotonic_ms(&self) -> u64 {
        self.clock().monotonic_ms()
    }

    /// Shared clock handle (also passed to [`brulion_acp::RemoteTerminal`]).
    fn clock(&self) -> ClockHandle;

    /// Double-click interval in milliseconds (`QStyleHints::mouseDoubleClickInterval()`).
    fn double_click_interval_ms(&self) -> u64 {
        400
    }

    /// Whether assistive technology is currently active (`QAccessible::isActive()`).
    fn accessibility_active(&self) -> bool {
        false
    }

    /// Reads the system clipboard text.
    fn clipboard_text(&self) -> String;

    /// Writes `text` to the system clipboard.
    fn set_clipboard_text(&self, text: &str);

    /// Whether the platform supports a primary selection clipboard (X11/Wayland).
    fn supports_selection_clipboard(&self) -> bool {
        false
    }

    /// Reads the primary selection clipboard text.
    fn selection_clipboard_text(&self) -> String {
        String::new()
    }

    /// Writes `text` to the primary selection clipboard.
    fn set_selection_clipboard_text(&self, _text: &str) {}

    /// Whether Atrament rendering is available on this host.
    fn atrament_available(&self) -> bool {
        false
    }
}
