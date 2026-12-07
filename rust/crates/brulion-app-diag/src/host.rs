//! Narrow host traits for the diagnostics area (R7: no Qt, no direct I/O, no system clock):
//! [`LogSource`] wraps the active event logger (with [`LoggerSource`] adapting
//! [`brulion_log::Logger`]), and [`DiagHost`] supplies platform actions (clipboard, file export,
//! Android sharing/Downloads, browser download, folder opening, clock, and settings persistence).

use std::cell::{Cell, RefCell};

use brulion_log::{Entry, Level, LogFiles, Logger, Verbosity};
use brulion_qurl::Url;
use jiff::tz::TimeZone;

use crate::export::LocalTime;

/// Target platform family for [`crate::LogController::actions`] and [`crate::LogController::location`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum PlatformKind {
    #[default]
    Desktop,
    Android,
    Wasm,
}

/// Outcome of Android's `MediaStore` Downloads save (`platform::DownloadResult`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DownloadResult {
    pub ok: bool,
    /// True on Android 9 where MediaStore Downloads is unavailable and a plain file write is used.
    pub unsupported: bool,
    /// Final display file name chosen by MediaStore.
    pub name: String,
    /// Failure description when `!ok`.
    pub error: String,
}

/// Narrow interface to the active event logger, shared via `Rc<dyn LogSource>` by
/// [`crate::LogModel`] and [`crate::LogController`].
pub trait LogSource: std::fmt::Debug {
    fn capacity(&self) -> usize;
    fn entries(&self, after_seq: u64) -> Vec<Entry>;
    fn earlier_entries(&self, max: usize) -> Vec<Entry>;
    fn problem_count(&self) -> i32;
    fn has_earlier_entries(&self) -> bool;
    fn directory(&self) -> String;
    fn verbosity(&self) -> Verbosity;
    fn set_verbosity(&self, verbosity: Verbosity);
    fn max_file_bytes(&self) -> i64;
    fn set_max_file_bytes(&self, bytes: i64);
    fn export_text(&self, header: &[&str], max_bytes: i64) -> String;
    fn clear(&self);
    fn time_zone(&self) -> TimeZone;
}

/// Ready-to-use [`LogSource`] adapter over [`brulion_log::Logger`] with interior mutability,
/// verbosity state, log directory path, time zone, and an injectable millisecond clock.
#[derive(Debug)]
pub struct LoggerSource<F: LogFiles + std::fmt::Debug> {
    logger: RefCell<Logger<F>>,
    directory: String,
    verbosity: Cell<Verbosity>,
    zone: TimeZone,
    now_ms: Cell<i64>,
}

impl<F: LogFiles + std::fmt::Debug> LoggerSource<F> {
    pub fn new(logger: Logger<F>, directory: String, zone: TimeZone, initial_now_ms: i64) -> Self {
        Self {
            logger: RefCell::new(logger),
            directory,
            verbosity: Cell::new(Verbosity::Normal),
            zone,
            now_ms: Cell::new(initial_now_ms),
        }
    }

    pub fn set_now_ms(&self, now_ms: i64) {
        self.now_ms.set(now_ms);
    }

    pub fn now_ms(&self) -> i64 {
        self.now_ms.get()
    }

    /// Appends one entry at the current clock time. Returns whether the logger recorded it.
    pub fn append(&self, level: Level, category: &str, message: &str) -> bool {
        self.logger
            .borrow_mut()
            .append(level, category, message, self.now_ms.get())
    }

    /// Runs [`Logger::tick`] at the current clock time.
    pub fn tick(&self) -> u64 {
        self.logger.borrow_mut().tick(self.now_ms.get())
    }

    /// Borrows the underlying logger mutably for host operations (such as `end_session` or
    /// inspecting warnings).
    pub fn with_logger_mut<R>(&self, f: impl FnOnce(&mut Logger<F>) -> R) -> R {
        f(&mut self.logger.borrow_mut())
    }
}

impl<F: LogFiles + std::fmt::Debug> LogSource for LoggerSource<F> {
    fn capacity(&self) -> usize {
        self.logger.borrow().capacity()
    }

    fn entries(&self, after_seq: u64) -> Vec<Entry> {
        self.logger.borrow().entries(after_seq)
    }

    fn earlier_entries(&self, max: usize) -> Vec<Entry> {
        self.logger.borrow_mut().earlier_entries(max)
    }

    fn problem_count(&self) -> i32 {
        self.logger.borrow().problem_count()
    }

    fn has_earlier_entries(&self) -> bool {
        self.logger.borrow().has_earlier_entries()
    }

    fn directory(&self) -> String {
        if self.logger.borrow().has_file() {
            self.directory.clone()
        } else {
            String::new()
        }
    }

    fn verbosity(&self) -> Verbosity {
        self.verbosity.get()
    }

    fn set_verbosity(&self, verbosity: Verbosity) {
        self.verbosity.set(verbosity);
    }

    fn max_file_bytes(&self) -> i64 {
        self.logger.borrow().max_file_bytes()
    }

    fn set_max_file_bytes(&self, bytes: i64) {
        self.logger.borrow_mut().set_max_file_bytes(bytes);
    }

    fn export_text(&self, header: &[&str], max_bytes: i64) -> String {
        self.logger.borrow_mut().export_text(header, max_bytes)
    }

    fn clear(&self) {
        self.logger.borrow_mut().clear(self.now_ms.get());
    }

    fn time_zone(&self) -> TimeZone {
        self.zone.clone()
    }
}

/// Platform and shell hooks lent to [`crate::LogController`] (R7).
pub trait DiagHost: std::fmt::Debug {
    fn platform(&self) -> PlatformKind {
        PlatformKind::Desktop
    }
    fn app_version(&self) -> String;
    fn device_description(&self) -> String;
    fn qt_version(&self) -> String {
        String::new()
    }
    fn now(&self) -> LocalTime;
    fn recent_syncs(&self) -> Vec<String> {
        Vec::new()
    }
    fn persist_verbosity(&self, _verbosity: &str) {}
    fn to_native_separators(&self, path: &str) -> String {
        path.to_owned()
    }
    fn downloads_dir(&self) -> String {
        String::new()
    }
    fn documents_dir(&self) -> String {
        String::new()
    }
    fn home_dir(&self) -> String {
        String::new()
    }
    fn app_local_data_dir(&self) -> String {
        String::new()
    }
    /// Writes `text` to the system clipboard; returns `false` when no clipboard is available.
    fn set_clipboard(&self, _text: &str) -> bool {
        false
    }
    /// Writes `data` to a target URL (local `file://` or Android SAF `content://`).
    fn write_to_url(&self, _url: &str, _data: &[u8]) -> Result<(), String> {
        Err("not supported".to_owned())
    }
    /// Cleans `share_dir`, creates it, writes `file_name`, and returns the written file path.
    fn prepare_share_file(
        &self,
        _share_dir: &str,
        _file_name: &str,
        _data: &[u8],
    ) -> Result<String, String> {
        Err("not supported".to_owned())
    }
    /// Opens Android's share sheet for `path`.
    fn share_file(&self, _path: &str, _mime: &str, _subject: &str, _chooser_title: &str) -> bool {
        false
    }
    /// Saves `data` into Android's Downloads collection via MediaStore.
    fn save_to_downloads(&self, _file_name: &str, _mime: &str, _data: &[u8]) -> DownloadResult {
        DownloadResult {
            ok: false,
            unsupported: false,
            name: String::new(),
            error: "not supported".to_owned(),
        }
    }
    /// Triggers a browser file download (WebAssembly).
    fn download_file(&self, _data: &[u8], _file_name: &str) {}
    /// Opens `folder_url` in the system file manager (Desktop).
    fn open_folder(&self, _folder_url: &str) {}
}

/// Converts a local filesystem path into a `file://` URL matching `QUrl::fromLocalFile`.
pub fn local_file_url(path: &str) -> String {
    if path.is_empty() {
        return String::new();
    }
    let normalized = path.replace('\\', "/");
    let is_windows_drive = normalized.len() >= 2
        && normalized.as_bytes()[0].is_ascii_alphabetic()
        && normalized.as_bytes()[1] == b':';
    if normalized.starts_with('/') {
        let mut url = Url::new("file://");
        url.set_path_decoded(&normalized);
        url.to_encoded()
    } else if is_windows_drive {
        let mut url = Url::new("file://");
        url.set_path_decoded(&format!("/{normalized}"));
        url.to_encoded()
    } else {
        let mut url = Url::new("file:");
        url.set_path_decoded(&normalized);
        url.to_encoded()
    }
}
