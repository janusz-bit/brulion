//! Narrow host traits and storage adapters for [`crate::WorkspaceCalendars`] (docs/RUST.md R7).
//!
//! No Qt, no async runtime, and no direct OS I/O: the host (Tauri v2, desktop, Android, WASM, or
//! an in-memory test double) lends calendar file storage ([`CalendarFiles`]), event-loop task
//! posting ([`Post`]), timers and wall clock ([`SchedulerTimers`]), HTTP transports
//! ([`HttpTransport`]), inter-process store locks ([`StoreLocker`]), network reachability, secret
//! files, and directory watching for the CLI event-change inbox.

use std::io::Write;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use brulion_caldav::files::CalendarFiles;
use brulion_qt::from_utf8;
use brulion_sync::http::HttpTransport;
use brulion_sync::remote::{Post, StoreLocker};
use brulion_sync::scheduler::SchedulerTimers;
use brulion_util::unicode::is_letter_or_number;
use brulion_vault::{Replaced, VaultFs};
use jiff::Timestamp;
use jiff::tz::TimeZone;

/// Maximum bytes read from a single calendar file through [`VaultCalendarFiles`] (matches
/// `brulion-caldav`'s 32 MiB parse cap with headroom for JSON state).
const MAX_CALENDAR_FILE_BYTES: u64 = 64 * 1024 * 1024;

static TEMP_SEQ: AtomicU64 = AtomicU64::new(1);

/// Clock callback returning the current instant (UTC).
pub type Clock = Rc<dyn Fn() -> Timestamp>;

/// Active directory watch returned by [`CalendarsHost::watch_directory`]. Dropping the handle
/// stops watching the folder.
pub trait WatchHandle: std::fmt::Debug {}

/// Platform host lent to [`crate::WorkspaceCalendars`] (R7).
pub trait CalendarsHost: std::fmt::Debug {
    /// File storage for `<device state>/calendars/` (settings, feed caches, CalDAV states, logs,
    /// and the CLI inbox).
    fn calendar_files(&self) -> Rc<dyn CalendarFiles>;

    /// Event-loop task poster for [`brulion_caldav::calendarsync::CalendarSync`].
    fn post(&self) -> Post;

    /// One-shot timers and millisecond clock shared by [`brulion_sync::scheduler::SyncScheduler`]
    /// and `WorkspaceCalendars`'s coalesce/debounce/start timers.
    fn timers(&self) -> Rc<dyn SchedulerTimers>;

    /// Current wall-clock instant when no custom clock is installed on `WorkspaceCalendars`.
    fn now(&self) -> Timestamp {
        Timestamp::from_millisecond(self.timers().now()).unwrap_or(Timestamp::UNIX_EPOCH)
    }

    /// Default device time zone (`None` mirrors an invalid `QTimeZone` / floating local times).
    fn default_zone(&self) -> Option<TimeZone> {
        Some(TimeZone::system())
    }

    /// Default HTTP transport for CalDAV requests when none was passed to `set_transports`.
    fn default_caldav_transport(&self) -> Option<Rc<dyn HttpTransport>> {
        None
    }

    /// Default HTTP transport for ICS feed subscriptions when none was passed to `set_transports`.
    fn default_feed_transport(&self) -> Option<Rc<dyn HttpTransport>> {
        None
    }

    /// Optional inter-process lock on `<calendars folder>/sync.lock`.
    fn locker(&self) -> Option<StoreLocker> {
        None
    }

    /// System network reachability fallback when no custom online check is set.
    fn is_online(&self) -> bool {
        true
    }

    /// Reads an owner-only secret file (trimmed, `""` when missing or unreadable).
    fn read_secret(&self, path: &str) -> String {
        read_secret_file(self.calendar_files().as_ref(), path)
    }

    /// Writes `value` into the owner-only secret file `path` (or removes `path` when `value` is
    /// empty). Returns `false` on I/O failure.
    fn write_secret(&self, path: &str, value: &str) -> bool {
        write_secret_file(self.calendar_files().as_ref(), path, value)
    }

    /// Watches `folder` for directory changes (`QFileSystemWatcher`), invoking `on_changed` on
    /// the owner's thread whenever files are added, modified, or removed. Dropping the returned
    /// handle stops watching.
    fn watch_directory(
        &self,
        _folder: &str,
        _on_changed: Box<dyn Fn()>,
    ) -> Option<Box<dyn WatchHandle>> {
        None
    }
}

/// Computes `<secrets_folder>/caldav-<safe>` keeping only letters, digits, and `'-'` from
/// `account_id` (`WorkspaceCalendars::passwordFile`). Returns `""` when `secrets_folder` is empty.
pub fn password_file_path(secrets_folder: &str, account_id: &str) -> String {
    if secrets_folder.is_empty() {
        return String::new();
    }
    let safe: String = account_id
        .chars()
        .filter(|&c| is_letter_or_number(c) || c == '-')
        .collect();
    format!("{secrets_folder}/caldav-{safe}")
}

/// Reads a trimmed UTF-8 secret from `file` via `files` (`""` when missing or unreadable;
/// matches `brulion::shell::readSecretFile`).
pub fn read_secret_file(files: &dyn CalendarFiles, file: &str) -> String {
    if file.is_empty() {
        return String::new();
    }
    files
        .read(file)
        .map(|bytes| from_utf8(&bytes).trim().to_owned())
        .unwrap_or_default()
}

/// Writes `value` atomically into owner-only `file` via `files`, creating its parent directory
/// with owner-only permissions; an empty `value` removes `file` (`brulion::shell::writeSecretFile`).
pub fn write_secret_file(files: &dyn CalendarFiles, file: &str, value: &str) -> bool {
    if value.is_empty() {
        if file.is_empty() || !files.exists(file) {
            return true;
        }
        files.remove(file);
        return !files.exists(file);
    }
    if file.is_empty() {
        return false;
    }
    if let Some(slash) = file.rfind('/') {
        let dir = &file[..slash];
        if !dir.is_empty() && !files.make_private_folder(dir) {
            return false;
        }
    }
    files.write_private(file, value.as_bytes())
}

/// Adapts any [`VaultFs`] into a [`CalendarFiles`] implementation with atomic temp-file writes.
pub struct VaultCalendarFiles {
    fs: Arc<dyn VaultFs>,
}

impl std::fmt::Debug for VaultCalendarFiles {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VaultCalendarFiles").finish_non_exhaustive()
    }
}

impl VaultCalendarFiles {
    pub fn new(fs: Arc<dyn VaultFs>) -> Self {
        Self { fs }
    }

    pub fn fs(&self) -> &Arc<dyn VaultFs> {
        &self.fs
    }
}

impl CalendarFiles for VaultCalendarFiles {
    fn read(&self, path: &str) -> Option<Vec<u8>> {
        self.fs.read(path, MAX_CALENDAR_FILE_BYTES).ok().flatten()
    }

    fn size(&self, path: &str) -> Option<u64> {
        let meta = self.fs.metadata(path)?;
        let target = meta.target?;
        u64::try_from(target.size).ok()
    }

    fn exists(&self, path: &str) -> bool {
        self.fs.metadata(path).is_some_and(|m| m.exists())
    }

    fn make_private_folder(&self, folder: &str) -> bool {
        self.fs.create_dir_all(folder)
    }

    fn write_private(&self, path: &str, data: &[u8]) -> bool {
        if let Some(slash) = path.rfind('/') {
            let dir = &path[..slash];
            if !dir.is_empty() && !self.fs.create_dir_all(dir) {
                return false;
            }
        }
        let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let temp = format!("{path}.tmp-{seq}");
        let Ok(mut writer) = self.fs.create_truncate(&temp) else {
            return false;
        };
        if writer.write_all(data).is_err() || writer.sync().is_err() {
            drop(writer);
            let _ = self.fs.remove_file(&temp);
            return false;
        }
        drop(writer);
        if matches!(self.fs.replace(&temp, path), Replaced::Done) {
            true
        } else {
            let _ = self.fs.remove_file(&temp);
            false
        }
    }

    fn remove(&self, path: &str) {
        let _ = self.fs.remove_file(path);
    }

    fn list_json(&self, folder: &str) -> Vec<String> {
        match self.fs.read_dir(folder) {
            Ok(names) => names
                .into_iter()
                .filter(|name| !name.contains('/') && name.ends_with(".json"))
                .collect(),
            Err(_) => Vec::new(),
        }
    }
}
