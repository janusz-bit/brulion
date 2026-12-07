//! Concrete [`brulion_caldav`] providers for headless background checks (docs/RUST.md R7).
//!
//! Closes the temporary CalDAV seam on [`crate::host`] by wiring:
//! * [`VaultCalendarFiles`] — adapts any [`VaultFs`] into [`CalendarFiles`] so [`CalendarStore`]
//!   and [`CalendarSync`] read/write `<stateDir>/calendars/` strictly through the lent filesystem
//!   (no direct `std::fs` calls).
//! * [`CaldavAlarmProvider`] — implements [`CalendarAlarmProvider`] using [`CalendarStore`] and
//!   [`event_notifications_of_store`], matching `backgroundcheck.cpp::upcomingFor()`.
//! * [`CaldavSyncProvider`] — implements [`CalendarSyncProvider`] using [`CalendarSync`],
//!   running non-manual, non-confirmed task sync over the lent [`VaultFs`], [`VaultClock`],
//!   [`Post`], optional [`StoreLocker`], [`HttpTransport`], and [`CalendarPasswords`].

use std::cell::RefCell;
use std::io::Write;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use brulion_caldav::calendarsync::{CalendarRunReport, CalendarSync};
use brulion_caldav::eventalarms::{AlarmQuery, EventAlarmLimits, event_notifications_of_store};
use brulion_caldav::files::CalendarFiles;
use brulion_caldav::store::CalendarStore;
use brulion_dates::UiLocale;
use brulion_index::VaultIndex;
use brulion_reminders::ScheduledNotification;
use brulion_sync::http::HttpTransport;
use brulion_sync::remote::{Post, StoreLocker};
use brulion_vault::{Kind, Replaced, Vault, VaultClock, VaultFs};
use jiff::{Timestamp, ZonedDateTime};

use crate::host::{
    CalendarAlarmProvider, CalendarPasswords, CalendarSyncDone, CalendarSyncHandle,
    CalendarSyncProvider, CalendarSyncReport,
};

/// Upper bound when reading a calendar store file through [`VaultCalendarFiles`] (matches
/// `brulion-caldav`'s 32 MiB parse cap with headroom for JSON state).
const MAX_CALENDAR_FILE_BYTES: u64 = 64 * 1024 * 1024;

static TEMP_SEQ: AtomicU64 = AtomicU64::new(1);

/// Adapts any [`VaultFs`] into a [`CalendarFiles`] backend with atomic temp-file writes so
/// [`CalendarStore`] and [`CalendarSync`] perform all calendar I/O through the host's filesystem
/// (no direct `std::fs` calls, R7).
#[derive(Clone)]
pub struct VaultCalendarFiles {
    fs: Arc<dyn VaultFs>,
}

impl std::fmt::Debug for VaultCalendarFiles {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VaultCalendarFiles").finish_non_exhaustive()
    }
}

impl VaultCalendarFiles {
    /// Wraps `fs` as a [`CalendarFiles`] implementation.
    pub fn new(fs: Arc<dyn VaultFs>) -> Self {
        Self { fs }
    }

    /// Returns the underlying [`VaultFs`].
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
        if target.kind != Kind::File {
            return None;
        }
        u64::try_from(target.size).ok()
    }

    fn exists(&self, path: &str) -> bool {
        self.fs.metadata(path).is_some_and(|m| m.exists())
    }

    fn make_private_folder(&self, folder: &str) -> bool {
        self.fs.create_dir_all(folder)
    }

    fn write_private(&self, path: &str, data: &[u8]) -> bool {
        if let Some(slash) = path.rfind('/')
            && slash > 0
            && !self.fs.create_dir_all(&path[..slash])
        {
            return false;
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
        let Ok(entries) = self.fs.read_dir(folder) else {
            return Vec::new();
        };
        let mut names: Vec<String> = entries
            .into_iter()
            .filter(|name| {
                !name.contains('/')
                    && name.ends_with(".json")
                    && self
                        .fs
                        .metadata(&brulion_qt::dir_file_path(folder, name))
                        .is_some_and(|m| m.is_file())
            })
            .collect();
        names.sort();
        names
    }
}

/// Concrete [`CalendarAlarmProvider`] backed by [`CalendarStore`] and
/// [`event_notifications_of_store`].
///
/// Reads cached CalDAV calendar resources and ICS subscription feeds from `<calendars_dir>`
/// through the lent [`VaultFs`] (via [`VaultCalendarFiles`]), honoring each calendar's
/// `show_events` / `alarms` flags and each subscription's `alarms` flag, and evaluating alarms in
/// `from.time_zone()` with the requested [`UiLocale`].
#[derive(Clone)]
pub struct CaldavAlarmProvider {
    fs: Arc<dyn VaultFs>,
    limits: EventAlarmLimits,
}

impl std::fmt::Debug for CaldavAlarmProvider {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CaldavAlarmProvider")
            .field("limits", &self.limits)
            .finish_non_exhaustive()
    }
}

impl CaldavAlarmProvider {
    /// Creates an alarm provider over `fs` with default [`EventAlarmLimits`].
    pub fn new(fs: Arc<dyn VaultFs>) -> Self {
        Self {
            fs,
            limits: EventAlarmLimits::default(),
        }
    }

    /// Creates an alarm provider over `fs` with custom [`EventAlarmLimits`].
    pub fn with_limits(fs: Arc<dyn VaultFs>, limits: EventAlarmLimits) -> Self {
        Self { fs, limits }
    }

    /// Returns the configured [`EventAlarmLimits`].
    pub fn limits(&self) -> EventAlarmLimits {
        self.limits
    }
}

impl CalendarAlarmProvider for CaldavAlarmProvider {
    fn event_notifications(
        &self,
        calendars_dir: &str,
        from: &ZonedDateTime,
        to: &ZonedDateTime,
        locale: UiLocale,
    ) -> Vec<ScheduledNotification> {
        if calendars_dir.is_empty() {
            return Vec::new();
        }
        let folder = brulion_qt::clean_path(calendars_dir);
        let files: Rc<dyn CalendarFiles> = Rc::new(VaultCalendarFiles::new(Arc::clone(&self.fs)));
        let store = CalendarStore::new(&folder, files);
        let query = AlarmQuery {
            from,
            to,
            zone: from.time_zone(),
            locale,
            limits: self.limits,
        };
        event_notifications_of_store(&store, &query)
    }
}

impl From<&CalendarRunReport> for CalendarSyncReport {
    fn from(report: &CalendarRunReport) -> Self {
        Self {
            cancelled: report.cancelled,
            failed: report.error.is_error(),
            downloaded: report.downloaded,
            uploaded: report.uploaded,
        }
    }
}

struct CaldavHandle {
    sync: CalendarSync,
}

impl CalendarSyncHandle for CaldavHandle {
    fn cancel(&self) {
        self.sync.cancel();
    }
}

impl Drop for CaldavHandle {
    fn drop(&mut self) {
        self.sync.cancel();
    }
}

/// Concrete [`CalendarSyncProvider`] backed by [`CalendarSync`].
///
/// Runs a non-manual, non-confirmed CalDAV task sync over the lent [`VaultFs`] (via
/// [`VaultCalendarFiles`]), [`VaultClock`], [`Post`], optional [`StoreLocker`], [`HttpTransport`],
/// and [`CalendarPasswords`], matching `brulion::background::Check::syncCalendars()`.
#[derive(Clone)]
pub struct CaldavSyncProvider {
    fs: Arc<dyn VaultFs>,
    clock: Arc<dyn VaultClock>,
    post: Post,
    locker: Option<StoreLocker>,
}

impl std::fmt::Debug for CaldavSyncProvider {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CaldavSyncProvider")
            .field("has_locker", &self.locker.is_some())
            .finish_non_exhaustive()
    }
}

impl CaldavSyncProvider {
    /// Creates a CalDAV task sync provider over the host's filesystem, wall clock, and event loop.
    pub fn new(fs: Arc<dyn VaultFs>, clock: Arc<dyn VaultClock>, post: Post) -> Self {
        Self {
            fs,
            clock,
            post,
            locker: None,
        }
    }

    /// Configures an optional inter-process lock for `<calendars_dir>/sync.lock`.
    pub fn with_locker(mut self, locker: Option<StoreLocker>) -> Self {
        self.locker = locker;
        self
    }

    /// Replaces the inter-process lock for `<calendars_dir>/sync.lock`.
    pub fn set_locker(&mut self, locker: Option<StoreLocker>) {
        self.locker = locker;
    }
}

impl CalendarSyncProvider for CaldavSyncProvider {
    fn sync_tasks(
        &self,
        calendars_dir: &str,
        vault: &Rc<RefCell<Vault>>,
        index: &Rc<RefCell<VaultIndex>>,
        transport: Rc<dyn HttpTransport>,
        passwords: CalendarPasswords,
        now: &ZonedDateTime,
        done: CalendarSyncDone,
    ) -> Box<dyn CalendarSyncHandle> {
        let folder = brulion_qt::clean_path(calendars_dir);
        let files: Rc<dyn CalendarFiles> = Rc::new(VaultCalendarFiles::new(Arc::clone(&self.fs)));
        let store = Rc::new(RefCell::new(CalendarStore::new(&folder, files)));
        let sync = CalendarSync::new(store, Rc::clone(&self.post));
        sync.set_vault(Some(vault), Some(index));
        sync.set_transports(Some(transport), None);
        sync.set_passwords(move |account| passwords(account));
        sync.set_zone(Some(now.time_zone().clone()));
        let clock = Arc::clone(&self.clock);
        sync.set_clock(move || {
            Timestamp::from_millisecond(clock.now_ms()).unwrap_or(Timestamp::UNIX_EPOCH)
        });
        sync.set_locker(self.locker.clone());
        sync.run(false, false, move |report| {
            done(CalendarSyncReport::from(report));
        });
        Box::new(CaldavHandle { sync })
    }
}
