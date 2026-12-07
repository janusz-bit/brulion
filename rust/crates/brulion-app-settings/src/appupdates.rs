//! Application update checks (`src/app/shell/appupdates.{h,cpp}`) over [`brulion_appupdate`]:
//! checks GitHub's latest release API at most once a day when supported and enabled, caches the
//! last answer for offline display, supports per-version dismissal, and drives network requests
//! and timers through host events (R7, no I/O).

use brulion_appupdate::{
    Reply, Request, UpdateChecker, is_newer_version, latest_release_api_url, release_page_url,
};

use crate::appsettings::AppSettings;
use crate::store::SettingValue;

pub const KEY_UPDATES_CHECK: &str = "updates/check";
pub const KEY_UPDATES_LAST_CHECK: &str = "updates/lastCheck";
pub const KEY_UPDATES_LATEST: &str = "updates/latest";
pub const KEY_UPDATES_DISMISSED: &str = "updates/dismissed";

/// Minimum interval between successful checks: 24 hours.
pub const CHECK_EVERY_MS: i64 = 24 * 60 * 60 * 1000;
/// Periodic re-check timer interval: 6 hours (retries failures and catches day rollovers).
pub const LOOK_EVERY_MS: i32 = 6 * 60 * 60 * 1000;
/// Default delay after startup before the first check: 10 seconds.
pub const DEFAULT_FIRST_CHECK_DELAY_MS: i32 = 10 * 1000;

/// Configuration for [`AppUpdates`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppUpdatesOptions {
    pub current_version: String,
    /// Platform supports self-directed update notifications (Android/Windows non-store builds).
    pub supported: bool,
    /// Build-time feature flag matching CMake `BRULION_UPDATE_CHECK` (`false` for store builds).
    pub check_built_in: bool,
    /// `false` disables network requests (e.g. `--update-available` manual override).
    pub network: bool,
    /// Optional custom API URL; empty uses [`latest_release_api_url`].
    pub api_url: String,
    pub first_check_delay_ms: i32,
}

impl Default for AppUpdatesOptions {
    fn default() -> Self {
        Self {
            current_version: String::new(),
            supported: false,
            check_built_in: true,
            network: true,
            api_url: String::new(),
            first_check_delay_ms: DEFAULT_FIRST_CHECK_DELAY_MS,
        }
    }
}

/// Signals and host scheduling commands emitted by [`AppUpdates`], drained with
/// [`AppUpdates::take_events`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AppUpdatesEvent {
    EnabledChanged,
    AvailableChanged,
    /// Schedule a one-shot timer to call [`AppUpdates::check_if_due`] after `delay_ms`.
    ScheduleFirstCheck(i32),
    /// Start a repeating timer calling [`AppUpdates::check_if_due`] every `interval_ms`.
    StartPeriodicTimer(i32),
    /// Perform the HTTP GET described by [`Request`], then deliver the [`Reply`] to
    /// [`AppUpdates::on_reply`].
    SendRequest(Request),
    /// A check failed; logged at info level without changing `lastCheck`.
    CheckFailed(String),
}

/// UI-free update notification controller.
#[derive(Debug)]
pub struct AppUpdates {
    current: String,
    supported: bool,
    first_check_delay_ms: i32,
    checker: Option<UpdateChecker>,
    latest: String,
    dismissed: String,
    events: Vec<AppUpdatesEvent>,
}

impl AppUpdates {
    pub fn new(settings: &AppSettings, options: AppUpdatesOptions) -> Self {
        let supported = options.supported && options.check_built_in;
        let latest = settings.value_string(KEY_UPDATES_LATEST, "");
        let dismissed = settings.value_string(KEY_UPDATES_DISMISSED, "");
        let checker = if supported && options.network {
            let api_url = if options.api_url.is_empty() {
                latest_release_api_url()
            } else {
                options.api_url
            };
            Some(UpdateChecker::new(api_url))
        } else {
            None
        };
        Self {
            current: options.current_version,
            supported,
            first_check_delay_ms: options.first_check_delay_ms,
            checker,
            latest,
            dismissed,
            events: Vec::new(),
        }
    }

    pub fn take_events(&mut self) -> Vec<AppUpdatesEvent> {
        std::mem::take(&mut self.events)
    }

    /// Schedules the initial delayed check and the 6-hour periodic check timer when network
    /// checking is active.
    pub fn start(&mut self) {
        if self.checker.is_none() {
            return;
        }
        self.events.push(AppUpdatesEvent::ScheduleFirstCheck(
            self.first_check_delay_ms,
        ));
        self.events
            .push(AppUpdatesEvent::StartPeriodicTimer(LOOK_EVERY_MS));
    }

    pub fn supported(&self) -> bool {
        self.supported
    }

    pub fn enabled(&self, settings: &AppSettings) -> bool {
        settings.value_bool(KEY_UPDATES_CHECK, true)
    }

    pub fn set_enabled(&mut self, settings: &mut AppSettings, enabled: bool, now_ms: i64) {
        if enabled == self.enabled(settings) {
            return;
        }
        settings.set_value(KEY_UPDATES_CHECK, SettingValue::Bool(enabled));
        self.events.push(AppUpdatesEvent::EnabledChanged);
        self.events.push(AppUpdatesEvent::AvailableChanged);
        self.check_if_due(settings, now_ms);
    }

    /// The newer version to announce, or `""` when unsupported, disabled, dismissed, or not newer.
    pub fn available_version(&self, settings: &AppSettings) -> String {
        if !self.supported
            || !self.enabled(settings)
            || self.latest == self.dismissed
            || !is_newer_version(&self.latest, &self.current)
        {
            return String::new();
        }
        self.latest.clone()
    }

    /// GitHub release page URL for [`Self::available_version`], or `""` when none.
    pub fn release_url(&self, settings: &AppSettings) -> String {
        let version = self.available_version(settings);
        if version.is_empty() {
            String::new()
        } else {
            release_page_url(&version)
        }
    }

    /// Dismisses the currently announced version (persisted until an even newer release arrives).
    pub fn dismiss(&mut self, settings: &mut AppSettings) {
        let version = self.available_version(settings);
        if version.is_empty() {
            return;
        }
        self.dismissed = version.clone();
        settings.set_value(KEY_UPDATES_DISMISSED, SettingValue::String(version));
        self.events.push(AppUpdatesEvent::AvailableChanged);
    }

    /// Checks whether a network query is due at `now_ms` (epoch milliseconds). If due and no
    /// request is already in flight, returns `Some(Request)` and emits
    /// [`AppUpdatesEvent::SendRequest`].
    pub fn check_if_due(&mut self, settings: &AppSettings, now_ms: i64) -> Option<Request> {
        if self.checker.is_none() || !self.enabled(settings) {
            return None;
        }
        let last = settings.value_i64(KEY_UPDATES_LAST_CHECK, 0);
        // A last check timestamp in the future means the device clock was wrong then: ask again.
        if last > 0 && last <= now_ms && now_ms - last < CHECK_EVERY_MS {
            return None;
        }
        let req = self.checker.as_mut()?.check()?;
        self.events.push(AppUpdatesEvent::SendRequest(req.clone()));
        Some(req)
    }

    /// Forwards the host's size check to the underlying [`UpdateChecker`].
    pub fn exceeds_limit(&self, bytes: u64) -> bool {
        self.checker
            .as_ref()
            .is_some_and(|checker| checker.exceeds_limit(bytes))
    }

    /// Delivers the HTTP reply for a request emitted by [`Self::check_if_due`].
    pub fn on_reply(&mut self, settings: &mut AppSettings, reply: &Reply, now_ms: i64) {
        let Some(checker) = self.checker.as_mut() else {
            return;
        };
        match checker.finish(reply) {
            Ok(version) => {
                settings.set_value(KEY_UPDATES_LAST_CHECK, SettingValue::Int64(now_ms));
                settings.set_value(KEY_UPDATES_LATEST, SettingValue::String(version.clone()));
                self.latest = version;
                self.events.push(AppUpdatesEvent::AvailableChanged);
            }
            Err(detail) => {
                log::info!("Checking for a new version failed: {detail}");
                self.events.push(AppUpdatesEvent::CheckFailed(detail));
            }
        }
    }

    /// Overrides the latest release for this run only (`--update-available`), without writing to
    /// settings.
    pub fn set_latest_for_this_run(&mut self, version: impl Into<String>) {
        self.latest = version.into();
        self.events.push(AppUpdatesEvent::AvailableChanged);
    }
}
