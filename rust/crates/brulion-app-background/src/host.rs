//! Narrow host traits and platform helpers for headless background work (docs/RUST.md R7).
//!
//! No Qt, no async runtime, and no direct OS I/O: the host (Android Kotlin/JNI, desktop
//! background runner, Tauri v2, or an in-memory test harness) lends the filesystem (`VaultFs`),
//! clock (`VaultClock`), event loop (`Post`), one-shot timers (`BackgroundTimer`), HTTP transport
//! (`HttpTransport`), device-folder opener (`FolderOpener`), inter-process store lock
//! (`StoreLocker`), CalDAV providers, and secrets.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use brulion_automation::KeyStore;
use brulion_dates::UiLocale;
use brulion_index::VaultIndex;
use brulion_qt::{IsoDateTime, IsoZone};
use brulion_qtjson::{Object, Value, parse};
use brulion_reminders::ScheduledNotification;
use brulion_sync::FolderStorage;
use brulion_sync::http::HttpTransport;
use brulion_sync::remote::{Post, StoreLocker, SyncTime};
use brulion_util::unicode::is_letter_or_number;
use brulion_vault::{Vault, VaultClock, VaultFs};
use jiff::{Timestamp, ZonedDateTime};

/// Upper bound when reading a small secret file (Nextcloud/CalDAV password).
const MAX_SECRET_BYTES: u64 = 64 * 1024;
/// Upper bound when reading `automation-keys.json` (matches `brulion-automation::policy`).
const MAX_KEY_FILE_BYTES: u64 = 1024 * 1024;
/// Upper bound when reading `calendars.json`.
const MAX_CALENDAR_SETTINGS_BYTES: u64 = 4 * 1024 * 1024;

/// A running one-shot timer that can be cancelled before it fires.
pub trait TimerHandle {
    /// Cancels the timer; dropping the handle should also cancel it.
    fn cancel(&self);
}

/// Host-supplied one-shot timers (replaces `QTimer::singleShot` / `m_syncTimer`).
pub trait BackgroundTimer {
    /// Schedules `on_fire` to run once after `ms` milliseconds on the owner's thread.
    fn start_once(&self, ms: i32, on_fire: Box<dyn FnOnce()>) -> Box<dyn TimerHandle>;
}

/// Opens a linked device folder (Android: SAF `openDeviceFolder`; desktop/tests:
/// `LocalFolderStorage`). Returning `None` skips the folder sync.
pub type FolderOpener = Rc<dyn Fn(&str) -> Option<Rc<dyn FolderStorage>>>;

/// Returns the password for a CalDAV account id (empty string when absent).
pub type CalendarPasswords = Rc<dyn Fn(&str) -> String>;

/// Outcome of one CalDAV task sync run (`caldav::CalendarRunReport`'s background fields).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CalendarSyncReport {
    /// Another process held the calendar lock, or the run was cancelled on timeout.
    pub cancelled: bool,
    /// At least one CalDAV error occurred (`report.error.isError()`).
    pub failed: bool,
    /// Task lines written from the server / events received.
    pub downloaded: i32,
    /// Tasks / events uploaded to the server.
    pub uploaded: i32,
}

/// Completion callback for an asynchronous CalDAV task sync.
pub type CalendarSyncDone = Box<dyn FnOnce(CalendarSyncReport)>;

/// Handle to an in-flight CalDAV task sync run so a timeout can cancel it.
pub trait CalendarSyncHandle {
    fn cancel(&self);
}

/// Host/CalDAV seam for syncing CalDAV tasks into the notebook (`caldav::CalendarSync`).
///
/// [`crate::CaldavSyncProvider`] provides the ready-to-use `brulion-caldav` implementation; custom
/// hosts and tests can still supply their own double.
pub trait CalendarSyncProvider {
    /// Starts a non-manual, non-confirmed task sync against `calendars_dir`, posting `done` when
    /// finished.
    #[allow(clippy::too_many_arguments)]
    fn sync_tasks(
        &self,
        calendars_dir: &str,
        vault: &Rc<RefCell<Vault>>,
        index: &Rc<RefCell<VaultIndex>>,
        transport: Rc<dyn HttpTransport>,
        passwords: CalendarPasswords,
        now: &ZonedDateTime,
        done: CalendarSyncDone,
    ) -> Box<dyn CalendarSyncHandle>;
}

/// Host/CalDAV seam for reading cached calendar event alarms (`caldav::eventNotifications`).
///
/// [`crate::CaldavAlarmProvider`] provides the ready-to-use `brulion-caldav` implementation;
/// custom hosts and tests can still supply their own double.
pub trait CalendarAlarmProvider {
    /// Returns the event alarm notifications within `[from, to]` (inclusive, local wall-clock
    /// time) for all calendars in `calendars_dir` that have alarms enabled.
    fn event_notifications(
        &self,
        calendars_dir: &str,
        from: &ZonedDateTime,
        to: &ZonedDateTime,
        locale: UiLocale,
    ) -> Vec<ScheduledNotification>;
}

/// Lookup for per-notebook automation keys (`secrets/automation-keys.json`).
pub trait KeyLookup: Send + Sync {
    /// Returns the stored key for `vault_id`, or an empty string if none is stored or valid.
    fn key(&self, vault_id: &str) -> String;
}

/// Reads `<appDataDir>/secrets/automation-keys.json` through [`VaultFs`] with the same validation
/// rules as [`KeyStore::key`].
pub struct FsKeyLookup {
    fs: Arc<dyn VaultFs>,
    file: String,
}

impl std::fmt::Debug for FsKeyLookup {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FsKeyLookup")
            .field("file", &self.file)
            .finish_non_exhaustive()
    }
}

impl FsKeyLookup {
    /// Creates a lookup backed by `<app_data_dir>/secrets/automation-keys.json` in `fs`.
    pub fn in_app_data(fs: Arc<dyn VaultFs>, app_data_dir: &str) -> Self {
        Self {
            fs,
            file: KeyStore::file_in(app_data_dir),
        }
    }

    /// Creates a lookup pointing at an explicit keys file path in `fs`.
    pub fn new(fs: Arc<dyn VaultFs>, file: impl Into<String>) -> Self {
        Self {
            fs,
            file: file.into(),
        }
    }

    pub fn file(&self) -> &str {
        &self.file
    }
}

impl KeyLookup for FsKeyLookup {
    fn key(&self, vault_id: &str) -> String {
        if vault_id.is_empty() {
            return String::new();
        }
        let Ok(Some(bytes)) = self.fs.read(&self.file, MAX_KEY_FILE_BYTES) else {
            return String::new();
        };
        let Ok(Value::Object(keys)) = parse(&bytes) else {
            return String::new();
        };
        let key = keys
            .get(vault_id)
            .and_then(Value::as_str)
            .map(|k| k.trim().to_owned())
            .unwrap_or_default();
        // A damaged entry shorter than 16 UTF-16 units is treated as no key (matches KeyStore).
        if brulion_util::strings::utf16_len(&key) >= 16 {
            key
        } else {
            String::new()
        }
    }
}

/// Path to the stored Nextcloud app password (`<app_data_dir>/secrets/nextcloud-password`).
pub fn nextcloud_password_path(app_data_dir: &str) -> String {
    brulion_qt::clean_path(&format!("{app_data_dir}/secrets/nextcloud-password"))
}

/// Reads the stored Nextcloud app password through `fs` (`AppSettings::storedNextcloudPassword`).
///
/// Returns an empty string if the file does not exist or cannot be read. Unlike CalDAV passwords,
/// whitespace is preserved as written.
pub fn read_nextcloud_password(fs: &dyn VaultFs, app_data_dir: &str) -> String {
    if app_data_dir.is_empty() {
        return String::new();
    }
    let path = nextcloud_password_path(app_data_dir);
    match fs.read(&path, MAX_SECRET_BYTES) {
        Ok(Some(bytes)) => brulion_qt::from_utf8(&bytes),
        _ => String::new(),
    }
}

/// Keeps only letters, numbers, and `'-'` from a CalDAV account id for its secret file name
/// (`backgroundentry_android.cpp`).
pub fn sanitize_account_id(account: &str) -> String {
    account
        .chars()
        .filter(|&c| is_letter_or_number(c) || c == '-')
        .collect()
}

/// Path to a CalDAV account's password file (`<app_data_dir>/secrets/caldav-<safe>`).
pub fn caldav_password_path(app_data_dir: &str, account: &str) -> String {
    brulion_qt::clean_path(&format!(
        "{app_data_dir}/secrets/caldav-{}",
        sanitize_account_id(account)
    ))
}

/// Reads a CalDAV account's stored password through `fs` (`backgroundentry_android.cpp`), trimmed
/// of leading/trailing whitespace.
pub fn read_caldav_password(fs: &dyn VaultFs, app_data_dir: &str, account: &str) -> String {
    if app_data_dir.is_empty() {
        return String::new();
    }
    let path = caldav_password_path(app_data_dir, account);
    match fs.read(&path, MAX_SECRET_BYTES) {
        Ok(Some(bytes)) => brulion_qt::from_utf8(&bytes).trim().to_owned(),
        _ => String::new(),
    }
}

/// Returns true when `<calendars_dir>/calendars.json` exists and lists at least one calendar with
/// `"syncTasks": true`.
pub fn calendars_have_task_sync(fs: &dyn VaultFs, calendars_dir: &str) -> bool {
    if calendars_dir.is_empty() {
        return false;
    }
    let file = brulion_qt::dir_file_path(calendars_dir, "calendars.json");
    let Ok(Some(bytes)) = fs.read(&file, MAX_CALENDAR_SETTINGS_BYTES) else {
        return false;
    };
    let Ok(Value::Object(root)) = parse(&bytes) else {
        return false;
    };
    root.value("calendars")
        .as_array()
        .is_some_and(|list| list.iter().any(|entry| entry.get("syncTasks").to_bool()))
}

/// Converts a [`VaultClock`]'s current instant to a local [`ZonedDateTime`].
pub fn clock_zoned(clock: &dyn VaultClock) -> ZonedDateTime {
    let ts = Timestamp::from_millisecond(clock.now_ms()).unwrap_or(Timestamp::UNIX_EPOCH);
    ts.to_zoned_datetime(clock.time_zone())
}

/// Converts a [`VaultClock`]'s current instant to [`SyncTime`] for [`brulion_sync::SyncEngine`].
pub fn clock_sync_time(clock: &dyn VaultClock) -> SyncTime {
    let ms = clock.now_ms();
    let zoned = clock_zoned(clock);
    let dt = zoned.datetime();
    SyncTime {
        local: IsoDateTime {
            year: i32::from(dt.year()),
            month: dt.month() as u8,
            day: dt.day() as u8,
            hour: dt.hour() as u8,
            minute: dt.minute() as u8,
            second: dt.second() as u8,
            msec: (dt.subsec_nanosecond() / 1_000_000) as u16,
            zone: IsoZone::Local,
        },
        ms,
    }
}

/// Platform host for a headless background check session (`backgroundentry_android.cpp`).
pub trait BackgroundCheckHost {
    /// Returns the persisted check target JSON (`AndroidBridge::backgroundCheckTarget()`).
    fn target_json(&self) -> Object;
    /// Delivers the finished check result JSON (`AndroidBridge::backgroundCheckFinished()`).
    fn on_finished(&self, result: Object);
    /// App data folder holding `secrets/` (`QStandardPaths::AppDataLocation`).
    fn app_data_dir(&self) -> String;
    /// Filesystem implementation.
    fn fs(&self) -> Arc<dyn VaultFs>;
    /// Wall clock and local time zone.
    fn clock(&self) -> Arc<dyn VaultClock>;
    /// Monotonic clock in milliseconds (for `elapsedMs` and WebDAV timing).
    fn monotonic_ms(&self) -> Rc<dyn Fn() -> i64>;
    /// Event loop task poster.
    fn post(&self) -> Post;
    /// Optional one-shot timer provider (used for sync and overall check timeouts).
    fn timer(&self) -> Option<Rc<dyn BackgroundTimer>> {
        None
    }
    /// Optional HTTP transport for Nextcloud and CalDAV sync.
    fn http_transport(&self) -> Option<Rc<dyn HttpTransport>> {
        None
    }
    /// Optional opener for a linked device folder (`platform::openDeviceFolder`).
    fn folder_opener(&self) -> Option<FolderOpener> {
        None
    }
    /// Optional inter-process lock for `<stateDir>/store.json.sync-lock`.
    fn store_locker(&self) -> Option<StoreLocker> {
        None
    }
    /// Optional CalDAV task sync provider (defaults to [`crate::CaldavSyncProvider`] backed by
    /// `brulion-caldav` over this host's `fs`, `clock`, `post`, and `store_locker`).
    fn calendar_sync(&self) -> Option<Rc<dyn CalendarSyncProvider>> {
        let provider: Rc<dyn CalendarSyncProvider> = Rc::new(
            crate::caldav::CaldavSyncProvider::new(self.fs(), self.clock(), self.post())
                .with_locker(self.store_locker()),
        );
        Some(provider)
    }
    /// Optional CalDAV event alarms provider (defaults to [`crate::CaldavAlarmProvider`] backed by
    /// `brulion-caldav` over this host's `fs`).
    fn calendar_alarms(&self) -> Option<Rc<dyn CalendarAlarmProvider>> {
        let provider: Rc<dyn CalendarAlarmProvider> =
            Rc::new(crate::caldav::CaldavAlarmProvider::new(self.fs()));
        Some(provider)
    }
    /// Whether to look up CalDAV passwords from `<appDataDir>/secrets/caldav-*` (default `true`).
    fn use_caldav_secrets(&self) -> bool {
        true
    }
}

/// Platform host for a headless automation service (`automationentry_android.cpp`).
pub trait AutomationHost {
    /// Pops the next pending automation job (`AndroidBridge::takeAutomationJob()`), or `None`
    /// when the queue is empty.
    fn take_job(&self) -> Option<Object>;
    /// Delivers the result of one automation job (`AndroidBridge::automationFinished()`).
    fn on_finished(&self, result: Object);
    /// Flushes the background process log after completing a job (`logger->flush()`).
    fn flush_log(&self) {}
}
