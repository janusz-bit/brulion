//! Headless background check, sync, and `brulion://` automation logic (`src/app/background`,
//! docs/RUST.md Phase 6).
//!
//! Ports the headless Android / desktop background processes to pure Rust with no Qt and no async
//! runtime (R7). Platform capabilities — filesystem, clock, event loop, one-shot timers, HTTP
//! transport, linked device-folder storage, inter-process lock, CalDAV seams, and secret files —
//! are lent through narrow traits in [`host`], so Android Kotlin/JNI services, desktop background
//! jobs, Tauri v2, and in-memory tests all drive the exact same logic.
//!
//! | Module | C++ | Holds |
//! |---|---|---|
//! | [`target`] | `backgroundcheck.h`, `backgroundentry.h` | [`Target`], [`NextcloudTarget`], [`FolderTarget`], [`normalized_interval`], interval/timeout/CLI constants |
//! | [`payload`] | `notify/androidpayload.h` | [`android_reminder_item`], [`android_reminder_payload`] |
//! | [`host`] | `backgroundentry_android.cpp`, `automationentry_android.cpp` | R7 host traits ([`BackgroundTimer`], [`CalendarSyncProvider`], [`CalendarAlarmProvider`], [`KeyLookup`], [`BackgroundCheckHost`], [`AutomationHost`]), secret readers, clock conversions |
//! | [`caldav`] | `backgroundcheck.cpp` (`caldav::CalendarSync`, `caldav::eventNotifications`) | [`VaultCalendarFiles`], [`CaldavSyncProvider`], [`CaldavAlarmProvider`] backed directly by `brulion-caldav` |
//! | [`check`] | `backgroundcheck.h`, `backgroundcheck.cpp` | [`upcoming_for`], [`CheckEnv`], [`Check`] state machine (vault open, Nextcloud/device-folder sync, CalDAV task sync, index cache, reminder payload) |
//! | [`automation`] | `automationrun.h`, `automationrun.cpp` | [`AutomationRunner`] (`brulion://` keyed write execution and refusal handling) |
//! | [`entry`] | `backgroundentry_android.cpp`, `automationentry_android.cpp` | [`BackgroundCheckSession`], [`AutomationSession`] |
//!
//! # Differences from the C++
//!
//! * No `QObject`, `QAndroidService`, `QTimer`, or `QLockFile`: the host supplies `Post`,
//!   [`BackgroundTimer`], [`brulion_vault::VaultFs`], [`brulion_vault::VaultClock`],
//!   [`brulion_sync::http::HttpTransport`], [`FolderOpener`], and [`brulion_sync::remote::StoreLocker`].
//! * CalDAV task syncing and cached event-alarm extraction are wired directly to `brulion-caldav`
//!   via [`CaldavSyncProvider`] and [`CaldavAlarmProvider`] (reading/writing `<stateDir>/calendars/`
//!   through [`VaultCalendarFiles`] over the lent [`brulion_vault::VaultFs`]), while keeping the
//!   [`CalendarSyncProvider`] and [`CalendarAlarmProvider`] traits intact for custom hosts and tests.
//!   [`CheckEnv::with_caldav_providers`], [`Check::use_caldav_providers`], and the default methods
//!   on [`BackgroundCheckHost`] plug both providers in with one call.
//! * `src/app/background/` contains no `tr()` / `translate()` calls (user-facing notification
//!   strings such as `"Przypomnienie"` / `"Reminder"` / `"Alarm"` come from `brulion-reminders`).
//! * [`AutomationRunner`] reads `secrets/automation-keys.json` through [`brulion_vault::VaultFs`]
//!   (via [`FsKeyLookup`]) so tests and hosts can supply an in-memory or custom filesystem.
//! * `Check::setFolderSynchronous` has no counterpart: [`brulion_sync::FolderDavTransport`]
//!   always dispatches through the host's [`brulion_sync::remote::Post`].

#![forbid(unsafe_code)]

pub mod automation;
pub mod caldav;
pub mod check;
pub mod entry;
pub mod host;
pub mod payload;
pub mod target;

pub use automation::AutomationRunner;
pub use caldav::{CaldavAlarmProvider, CaldavSyncProvider, VaultCalendarFiles};
pub use check::{Check, CheckDoneCallback, CheckEnv, upcoming_for};
pub use entry::{AutomationSession, BackgroundCheckSession};
pub use host::{
    AutomationHost, BackgroundCheckHost, BackgroundTimer, CalendarAlarmProvider, CalendarPasswords,
    CalendarSyncDone, CalendarSyncHandle, CalendarSyncProvider, CalendarSyncReport, FolderOpener,
    FsKeyLookup, KeyLookup, TimerHandle, caldav_password_path, calendars_have_task_sync,
    clock_sync_time, clock_zoned, nextcloud_password_path, read_caldav_password,
    read_nextcloud_password, sanitize_account_id,
};
pub use payload::{android_reminder_item, android_reminder_payload};
pub use target::{
    AUTOMATION_ARGUMENT, AUTOMATION_POLL_MS, BACKGROUND_CHECK_ARGUMENT, DEFAULT_CHECK_TIMEOUT_MS,
    DEFAULT_INTERVAL_MINUTES, DEFAULT_SYNC_TIMEOUT_MS, FolderTarget, INTERVAL_CHOICES,
    INTERVAL_SETTING_KEY, LOG_MAX_FILE_BYTES, NextcloudTarget, Target, normalized_interval,
};
