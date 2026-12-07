//! Narrow host traits lent to `brulion-app-projects` (docs/RUST.md R7): filesystem access,
//! detached editor/folder launching, AI branch naming, trash restoration, and the notebook/chat
//! facade used by [`crate::CodeThreads`].

use std::sync::Arc;

use brulion_app_code::host::{CodeFs, ZipListing};
use brulion_codefiles::{DirEntry, FileStat, ViewerFs};
use brulion_dates::Now;
use jiff::civil::{Date, DateTime, Time};

/// Callback that asks the AI for a new worktree's branch name (T3 Code's AI-made branch name):
/// `namer(message, done)` invokes `done` once with the AI's answer (`""` for none/failure),
/// synchronously or later, and returns an optional cancel callback to stop the pending request.
pub type BranchNamer = Box<dyn Fn(&str, Box<dyn FnOnce(String)>) -> Option<Box<dyn FnOnce()>>>;

/// Callback that restores deleted thread pages from the notebook's trash (`Workspace::restoreAll`).
pub type Restorer = Box<dyn Fn(&[String])>;

/// Filesystem and environment operations lent by the host. All paths are `"/"`-separated.
pub trait ProjectsFs: Send + Sync {
    /// True if `path` exists and is a directory (following symlinks, like `QFileInfo::isDir()`).
    fn is_dir(&self, path: &str) -> bool;

    /// True if `path` exists and is a regular file (following symlinks, like `QFileInfo::isFile()`).
    fn is_file(&self, path: &str) -> bool;

    /// True if `path` exists (following symlinks, like `QFileInfo::exists()`).
    fn exists(&self, path: &str) -> bool;

    /// True if `path` is a symbolic link (even if dangling, like `QFileInfo::isSymLink()`).
    fn is_symlink(&self, path: &str) -> bool;

    /// True if `path` is a directory containing no entries (excluding `.` and `..`, including
    /// hidden and system entries).
    fn is_dir_empty(&self, path: &str) -> bool;

    /// File size in bytes; `None` if `path` does not exist or is not a file.
    fn file_size(&self, path: &str) -> Option<u64>;

    /// Last modification time in milliseconds since the Unix epoch; `None` if missing.
    fn modified_ms(&self, path: &str) -> Option<i64>;

    /// Reads up to `max_bytes` from `path`; `None` if it cannot be opened or is not a file.
    fn read_bytes(&self, path: &str, max_bytes: usize) -> Option<Vec<u8>>;

    /// Canonical real path resolving symlinks (`QFileInfo::canonicalFilePath()`), `None` if
    /// missing.
    fn canonical_path(&self, path: &str) -> Option<String>;

    /// Absolute path (`QFileInfo::absoluteFilePath()`), resolving relative paths against the
    /// host's current working directory.
    fn absolute_path(&self, path: &str) -> String;

    /// The user's home directory (`QDir::homePath()`).
    fn home_dir(&self) -> String;

    /// Creates `path` and any missing parent directories (`QDir::mkpath()`).
    fn mkpath(&self, path: &str) -> bool;

    /// Recursively removes `path` and everything inside it (`QDir::removeRecursively()`).
    fn remove_dir_all(&self, path: &str) -> bool;

    /// Removes all entries inside `path` without deleting `path` itself (never following
    /// symlinks).
    fn remove_dir_contents(&self, path: &str) -> bool;

    /// Finds an executable named `program` in `search_paths` (or `PATH` when `search_paths` is
    /// empty), like `QStandardPaths::findExecutable()`.
    fn find_executable(&self, program: &str, search_paths: &[String]) -> Option<String>;

    /// Whether the host runs on Windows (case-insensitive path matching, native `\` separators,
    /// Windows command splitting, `.cmd`/`.bat` execution via `cmd.exe`).
    fn is_windows(&self) -> bool {
        false
    }

    /// Reads an environment variable on the host.
    fn env_var(&self, _name: &str) -> Option<String> {
        None
    }
}

/// Detached process and file-manager launcher for "Open in…" (`codeeditors.cpp`).
pub trait Launcher {
    /// Starts `program` with `args` in `work_dir`, detached (`QProcess::startDetached`).
    fn start_detached(&self, program: &str, args: &[String], work_dir: &str) -> bool;

    /// Starts `program` with a raw Windows native argument string (`QProcess::setNativeArguments`
    /// + `startDetached`, used for `.cmd`/`.bat` launchers via `cmd.exe`).
    fn start_detached_native(&self, program: &str, native_args: &str, work_dir: &str) -> bool {
        self.start_detached(program, &[native_args.to_owned()], work_dir)
    }

    /// Opens `dir` in the system file manager (`platform::openUrl(QUrl::fromLocalFile(dir))`).
    fn open_folder(&self, dir: &str) -> bool;
}

/// A Markdown file entry in the notebook, as `CodeThreads` scans them (`FileStat`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThreadFileStat {
    /// Vault-relative path (e.g. `"AI/2026-11-28 Rabat.md"`).
    pub path: String,
    /// Last modification time in milliseconds since the Unix epoch.
    pub mtime_ms: i64,
}

/// Narrow host trait for [`crate::CodeThreads`], replacing direct dependencies on `Workspace`,
/// `Vault`, and `WorkspaceChats`.
pub trait ThreadsHost {
    /// Whether the notebook is open and ready (`Workspace::ready()`).
    fn ready(&self) -> bool;

    /// Current wall-clock date/time and time zone (`Workspace::now()`).
    fn now(&self) -> Now;

    /// True if the notebook page at `path` exists (`Workspace::exists()`).
    fn exists(&self, path: &str) -> bool;

    /// Reads the text of `path` (`Workspace::read()`).
    fn read(&self, path: &str) -> Option<String>;

    /// Writes `content` to `path` (`Workspace::write()`).
    fn write(&self, path: &str, content: &str) -> bool;

    /// Lists all Markdown files in the notebook (`Vault::markdownFiles()`).
    fn markdown_files(&self) -> Vec<ThreadFileStat>;

    /// Whether something holds `path` back from auto-settling (running turn, pending question,
    /// unread, queued message, draft, child thread, on screen: `WorkspaceChats::heldBack()`).
    fn held_back(&self, path: &str) -> bool;

    /// Vault paths of all threads working in `folder` (`WorkspaceChats::threadsIn()`).
    fn threads_in(&self, folder: &str) -> Vec<String>;

    /// Whether any thread currently has a turn running in `folder` (`WorkspaceChats::runningIn()`).
    fn running_in(&self, folder: &str) -> bool;

    /// Converts a Unix epoch millisecond timestamp to local civil `DateTime`.
    fn local_datetime_from_ms(&self, utc_ms: i64) -> DateTime {
        let now = self.now();
        jiff::Timestamp::from_millisecond(utc_ms)
            .map(|ts| now.time_zone.to_datetime(ts))
            .unwrap_or(now.datetime)
    }

    /// Formats a time of day in short locale format for `snooze_label` (default `"HH:MM"`).
    fn format_short_time(&self, time: Time) -> String {
        format!("{:02}:{:02}", time.hour(), time.minute())
    }

    /// Formats a date in `"ddd d MMM"` locale format for `snooze_label`.
    fn format_short_date(&self, date: Date) -> String {
        let wd = match date.weekday() {
            jiff::civil::Weekday::Monday => "Mon",
            jiff::civil::Weekday::Tuesday => "Tue",
            jiff::civil::Weekday::Wednesday => "Wed",
            jiff::civil::Weekday::Thursday => "Thu",
            jiff::civil::Weekday::Friday => "Fri",
            jiff::civil::Weekday::Saturday => "Sat",
            jiff::civil::Weekday::Sunday => "Sun",
        };
        let mon = match date.month() {
            1 => "Jan",
            2 => "Feb",
            3 => "Mar",
            4 => "Apr",
            5 => "May",
            6 => "Jun",
            7 => "Jul",
            8 => "Aug",
            9 => "Sep",
            10 => "Oct",
            11 => "Nov",
            _ => "Dec",
        };
        format!("{wd} {} {mon}", date.day())
    }
}

/// Adapter exposing a [`ProjectsFs`] as a [`CodeFs`] for [`brulion_app_code::gitclient::GitClient`].
pub(crate) struct ProjectsCodeFs(pub(crate) Arc<dyn ProjectsFs>);

impl ViewerFs for ProjectsCodeFs {
    fn stat(&self, path: &str) -> FileStat {
        if self.0.is_dir(path) {
            FileStat::Folder
        } else if self.0.is_file(path) {
            FileStat::File {
                size: self.0.file_size(path).unwrap_or(0) as i64,
            }
        } else {
            FileStat::Missing
        }
    }

    fn read_start(&self, path: &str, max: i64) -> Option<Vec<u8>> {
        self.0.read_bytes(path, max.max(0) as usize)
    }
}

impl CodeFs for ProjectsCodeFs {
    fn list_dir(&self, _absolute: &str) -> Vec<DirEntry> {
        Vec::new()
    }

    fn modified_ms(&self, absolute: &str) -> Option<i64> {
        self.0.modified_ms(absolute)
    }

    fn read_small(&self, absolute: &str, max_size: i64) -> Option<Vec<u8>> {
        let max = max_size.max(0) as usize;
        let bytes = self.0.read_bytes(absolute, max.saturating_add(1))?;
        (bytes.len() <= max).then_some(bytes)
    }

    fn read_all(&self, absolute: &str) -> Option<Vec<u8>> {
        let size = self.0.file_size(absolute)? as usize;
        self.0.read_bytes(absolute, size)
    }

    fn write_atomic(&self, _absolute: &str, _bytes: &[u8]) -> Result<(), String> {
        Err("write_atomic is not supported by ProjectsCodeFs".to_owned())
    }

    fn zip_listing(&self, _absolute: &str, _max_entries: usize) -> Option<ZipListing> {
        None
    }
}

/// Formats `path` with native separators (`\` on Windows, `/` elsewhere).
pub(crate) fn to_native_separators(fs: &dyn ProjectsFs, path: &str) -> String {
    if fs.is_windows() {
        path.replace('/', "\\")
    } else {
        path.to_owned()
    }
}

/// Compares two cleaned paths according to platform case sensitivity (case-insensitive on Windows).
pub(crate) fn paths_equal(fs: &dyn ProjectsFs, a: &str, b: &str) -> bool {
    if fs.is_windows() {
        brulion_qt::eq_ignoring_case(a, b)
    } else {
        a == b
    }
}

/// True if `path` is an absolute path (Unix `/` or Windows `C:/` / `C:\` / `//server`).
pub(crate) fn is_absolute_path(path: &str) -> bool {
    if path.starts_with('/') {
        return true;
    }
    let bytes = path.as_bytes();
    bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2] == b'/' || bytes[2] == b'\\')
}

/// Returns the file name component of a cleaned `/`-separated path (`QFileInfo::fileName()`).
pub(crate) fn file_name(path: &str) -> &str {
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() {
        return "";
    }
    match trimmed.rfind('/') {
        Some(pos) => &trimmed[pos + 1..],
        None => trimmed,
    }
}

/// Returns the parent directory of a cleaned `/`-separated path (`QFileInfo::absolutePath()`).
pub(crate) fn parent_dir(path: &str) -> String {
    let clean = brulion_qt::clean_path(path);
    match clean.rfind('/') {
        Some(0) => "/".to_owned(),
        Some(pos) => clean[..pos].to_owned(),
        None => ".".to_owned(),
    }
}

/// Returns the suffix after the last `.` in the file name, lowercased (`QFileInfo::suffix().toLower()`).
pub(crate) fn file_suffix_lower(path: &str) -> String {
    let name = file_name(path);
    match name.rfind('.') {
        Some(dot) if dot + 1 < name.len() => brulion_util::unicode::to_lower(&name[dot + 1..]),
        _ => String::new(),
    }
}
