//! App lock controller (`src/app/shell/applockcontroller.{h,cpp}`) over [`brulion_applock`]:
//! PIN (salted PBKDF2-SHA512 hash stored in device settings, never synced) or Android device
//! authentication (biometrics / screen lock), lock on start, background and idle timeouts,
//! persistent wrong-PIN backoff, screenshot/recents privacy flag, and notification/widget hiding.

use brulion_applock::{Attempts, LockState, Method, Policy, hash_pin, is_valid_pin, verify_pin};
use brulion_tr::tr;

use crate::appsettings::AppSettings;
use crate::host::AppLockHost;
use crate::store::SettingValue;

pub const KEY_LOCK_PIN: &str = "privacy/lock/pin";
pub const KEY_LOCK_METHOD: &str = "privacy/lock/method";
pub const KEY_LOCK_ON_START: &str = "privacy/lock/onStart";
pub const KEY_LOCK_BACKGROUND_MINUTES: &str = "privacy/lock/backgroundMinutes";
pub const KEY_LOCK_IDLE_MINUTES: &str = "privacy/lock/idleMinutes";
pub const KEY_LOCK_SECURE_WINDOW: &str = "privacy/lock/secureWindow";
pub const KEY_LOCK_HIDE_NOTIFICATIONS: &str = "privacy/lock/hideNotificationText";
pub const KEY_LOCK_HIDE_WIDGETS: &str = "privacy/lock/hideWidgets";
pub const KEY_LOCK_FAILURES: &str = "privacy/lock/failures";
pub const KEY_LOCK_LAST_FAILURE: &str = "privacy/lock/lastFailure";

/// Default background timeout on mobile (Android): 1 minute.
pub const DEFAULT_MOBILE_BACKGROUND_MINUTES: i32 = 1;
/// Default background timeout on desktop: 15 minutes.
pub const DEFAULT_DESKTOP_BACKGROUND_MINUTES: i32 = 15;

/// Result of PIN / method configuration calls (`{ ok, error }`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LockResult {
    pub ok: bool,
    pub error: String,
}

impl LockResult {
    fn ok() -> Self {
        Self {
            ok: true,
            error: String::new(),
        }
    }

    fn err(error: impl Into<String>) -> Self {
        Self {
            ok: false,
            error: error.into(),
        }
    }
}

/// Deferred PIN verification work item handed to the host when [`AppLockController::synchronous`]
/// is `false`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PinCheckJob {
    pub stored_hash: String,
    pub pin: String,
}

impl PinCheckJob {
    /// Runs the PBKDF2-SHA512 check (intended to run on a worker thread on desktop/mobile).
    pub fn verify(&self) -> bool {
        verify_pin(&self.stored_hash, &self.pin)
    }
}

/// Signals and host scheduling commands emitted by [`AppLockController`], drained with
/// [`AppLockController::take_events`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AppLockEvent {
    Changed,
    LockedChanged(bool),
    AttemptsChanged,
    CheckingChanged(bool),
    UnlockFinished {
        ok: bool,
        error: String,
    },
    /// Schedule a one-shot timer to call [`AppLockController::on_tick`] after `delay_ms`.
    ScheduleTick(i64),
    /// Cancel any pending tick timer.
    StopTick,
    /// Install (`true`) or remove (`false`) the global input activity listener for idle locking.
    WatchInput(bool),
    /// Verify the PIN off the UI thread, then report the result to
    /// [`AppLockController::finish_pin_check`].
    VerifyPin(PinCheckJob),
}

/// UI-free app lock controller.
#[derive(Debug)]
pub struct AppLockController {
    state: LockState,
    synchronous: bool,
    checking: bool,
    watching_input: bool,
    started: bool,
    foreground: bool,
    events: Vec<AppLockEvent>,
}

impl Default for AppLockController {
    fn default() -> Self {
        Self::new()
    }
}

impl AppLockController {
    pub fn new() -> Self {
        Self {
            state: LockState::new(),
            synchronous: false,
            checking: false,
            watching_input: false,
            started: false,
            foreground: true,
            events: Vec::new(),
        }
    }

    pub fn take_events(&mut self) -> Vec<AppLockEvent> {
        std::mem::take(&mut self.events)
    }

    /// When `true`, [`Self::unlock`] verifies the PIN immediately instead of emitting
    /// [`AppLockEvent::VerifyPin`].
    pub fn set_synchronous(&mut self, synchronous: bool) {
        self.synchronous = synchronous;
    }

    pub fn synchronous(&self) -> bool {
        self.synchronous
    }

    /// Initializes the controller from `settings`: restores persisted wrong-PIN attempts, applies
    /// the policy, and starts locked if `enabled && lock_on_start`.
    pub fn init(&mut self, settings: &AppSettings, host: &mut dyn AppLockHost) {
        let attempts = Attempts {
            failures: settings.value_i32(KEY_LOCK_FAILURES, 0).max(0),
            last_failure: settings.value_i64(KEY_LOCK_LAST_FAILURE, 0),
        };
        self.state.restore_attempts(attempts);
        self.apply_policy(settings, host);
        self.start(settings, host);
    }

    /// Marks the app as started: locks when `enabled && lock_on_start`. Idempotent after the first
    /// call.
    pub fn start(&mut self, settings: &AppSettings, host: &mut dyn AppLockHost) {
        if self.started {
            return;
        }
        self.started = true;
        let was = self.state.locked();
        self.state.started(host.monotonic_ms());
        if was != self.state.locked() {
            self.events
                .push(AppLockEvent::LockedChanged(self.state.locked()));
        }
        self.apply_window_flags(settings, host);
        self.schedule_tick(host);
    }

    // ---- Queries --------------------------------------------------------------------------------

    pub fn enabled(&self, settings: &AppSettings) -> bool {
        self.method(settings) == "device" || self.has_pin(settings)
    }

    pub fn method(&self, settings: &AppSettings) -> &'static str {
        match settings.value_string(KEY_LOCK_METHOD, "none").as_str() {
            "device" => "device",
            "pin" => "pin",
            _ => "none",
        }
    }

    pub fn has_pin(&self, settings: &AppSettings) -> bool {
        !settings.value_string(KEY_LOCK_PIN, "").is_empty()
    }

    pub fn device_available(&self, host: &dyn AppLockHost) -> bool {
        host.device_auth_available()
    }

    pub fn locked(&self) -> bool {
        self.state.locked()
    }

    pub fn lock_on_start(&self, settings: &AppSettings) -> bool {
        settings.value_bool(KEY_LOCK_ON_START, true)
    }

    pub fn set_lock_on_start(
        &mut self,
        settings: &mut AppSettings,
        host: &mut dyn AppLockHost,
        on: bool,
    ) {
        if on == self.lock_on_start(settings) {
            return;
        }
        settings.set_value(KEY_LOCK_ON_START, SettingValue::Bool(on));
        self.apply_policy(settings, host);
    }

    pub fn background_minutes(&self, settings: &AppSettings, host: &dyn AppLockHost) -> i32 {
        let default = if host.is_mobile() {
            DEFAULT_MOBILE_BACKGROUND_MINUTES
        } else {
            DEFAULT_DESKTOP_BACKGROUND_MINUTES
        };
        settings
            .value_i32(KEY_LOCK_BACKGROUND_MINUTES, default)
            .clamp(0, 24 * 60)
    }

    pub fn set_background_minutes(
        &mut self,
        settings: &mut AppSettings,
        host: &mut dyn AppLockHost,
        minutes: i32,
    ) {
        let minutes = minutes.clamp(0, 24 * 60);
        if minutes == self.background_minutes(settings, host) {
            return;
        }
        settings.set_value(
            KEY_LOCK_BACKGROUND_MINUTES,
            SettingValue::Int(i64::from(minutes)),
        );
        self.apply_policy(settings, host);
    }

    pub fn idle_minutes(&self, settings: &AppSettings) -> i32 {
        settings
            .value_i32(KEY_LOCK_IDLE_MINUTES, 0)
            .clamp(0, 24 * 60)
    }

    pub fn set_idle_minutes(
        &mut self,
        settings: &mut AppSettings,
        host: &mut dyn AppLockHost,
        minutes: i32,
    ) {
        let minutes = minutes.clamp(0, 24 * 60);
        if minutes == self.idle_minutes(settings) {
            return;
        }
        settings.set_value(KEY_LOCK_IDLE_MINUTES, SettingValue::Int(i64::from(minutes)));
        self.state.activity(host.monotonic_ms()); // counted from now
        self.apply_policy(settings, host);
    }

    pub fn secure_window(&self, settings: &AppSettings) -> &'static str {
        if settings.value_string(KEY_LOCK_SECURE_WINDOW, "whileLocked") == "always" {
            "always"
        } else {
            "whileLocked"
        }
    }

    pub fn set_secure_window(
        &mut self,
        settings: &mut AppSettings,
        host: &mut dyn AppLockHost,
        mode: &str,
    ) {
        let clean = if mode == "always" {
            "always"
        } else {
            "whileLocked"
        };
        if clean == self.secure_window(settings) {
            return;
        }
        settings.set_value(
            KEY_LOCK_SECURE_WINDOW,
            SettingValue::String(clean.to_owned()),
        );
        self.apply_policy(settings, host);
    }

    pub fn hide_notification_text(&self, settings: &AppSettings) -> bool {
        settings.value_bool(KEY_LOCK_HIDE_NOTIFICATIONS, true)
    }

    pub fn set_hide_notification_text(&mut self, settings: &mut AppSettings, on: bool) {
        if on == self.hide_notification_text(settings) {
            return;
        }
        settings.set_value(KEY_LOCK_HIDE_NOTIFICATIONS, SettingValue::Bool(on));
        self.events.push(AppLockEvent::Changed);
    }

    pub fn hide_widgets(&self, settings: &AppSettings) -> bool {
        settings.value_bool(KEY_LOCK_HIDE_WIDGETS, true)
    }

    pub fn set_hide_widgets(&mut self, settings: &mut AppSettings, on: bool) {
        if on == self.hide_widgets(settings) {
            return;
        }
        settings.set_value(KEY_LOCK_HIDE_WIDGETS, SettingValue::Bool(on));
        self.events.push(AppLockEvent::Changed);
    }

    /// Whether home-screen widgets should show the locked placeholder right now.
    pub fn hides_widgets(&self, settings: &AppSettings) -> bool {
        self.enabled(settings) && self.hide_widgets(settings)
    }

    /// Whether reminder notifications should hide the note text right now.
    pub fn hides_notification_text(&self, settings: &AppSettings) -> bool {
        self.enabled(settings) && self.hide_notification_text(settings)
    }

    /// Seconds before the next PIN may be tried (`0` when allowed immediately).
    /// Never more than the current step's wait: a clock set back before the last wrong PIN shows
    /// the full wait (the next [`Self::unlock`] restarts it from then).
    /// Nor is a clock set forward: within a run the wait is also measured on the monotonic clock.
    pub fn retry_seconds(&self, host: &dyn AppLockHost) -> i32 {
        let wait_ms = self
            .state
            .retry_wait_ms(host.wall_ms(), host.monotonic_ms());
        i32::try_from((wait_ms + 999) / 1000).unwrap_or(i32::MAX)
    }

    pub fn failures(&self) -> i32 {
        self.state.attempts().failures
    }

    pub fn checking(&self) -> bool {
        self.checking
    }

    pub fn valid_pin(pin: &str) -> bool {
        is_valid_pin(pin)
    }

    // ---- Mutations & unlocking ------------------------------------------------------------------

    /// Enables the lock with `pin` or changes an existing PIN (`current` must match when a PIN is
    /// already set — a check throttled and counted like [`Self::unlock`]). Also switches the
    /// method to `"pin"`.
    pub fn set_pin(
        &mut self,
        settings: &mut AppSettings,
        host: &mut dyn AppLockHost,
        current: &str,
        pin: &str,
    ) -> LockResult {
        if self.has_pin(settings)
            && let Err(refused) = self.check_current_pin(settings, host, current)
        {
            return refused;
        }
        if !is_valid_pin(pin) {
            return LockResult::err(tr!(
                "brulion::shell::AppLockController",
                "A PIN is 4 to 16 digits."
            ));
        }
        let hash = hash_pin(pin);
        if hash.is_empty() {
            return LockResult::err(tr!(
                "brulion::shell::AppLockController",
                "The PIN could not be stored."
            ));
        }
        settings.set_value(KEY_LOCK_PIN, SettingValue::String(hash));
        settings.set_value(KEY_LOCK_METHOD, SettingValue::String("pin".to_owned()));
        self.state.unlocked(host.monotonic_ms());
        self.store_attempts(settings);
        self.apply_policy(settings, host);
        LockResult::ok()
    }

    /// Switches to the device's screen lock / biometrics (`current` must match if currently using
    /// a PIN — a check throttled and counted like [`Self::unlock`]).
    pub fn use_device(
        &mut self,
        settings: &mut AppSettings,
        host: &mut dyn AppLockHost,
        current: &str,
    ) -> LockResult {
        if !self.device_available(host) {
            return LockResult::err(tr!(
                "brulion::shell::AppLockController",
                "This device has no screen lock to use. Set one in the system settings first."
            ));
        }
        if self.method(settings) == "pin"
            && self.has_pin(settings)
            && let Err(refused) = self.check_current_pin(settings, host, current)
        {
            return refused;
        }
        settings.set_value(KEY_LOCK_METHOD, SettingValue::String("device".to_owned()));
        self.apply_policy(settings, host);
        LockResult::ok()
    }

    /// Disables the app lock (`current` must match when the method is `"pin"` — a check throttled
    /// and counted like [`Self::unlock`]).
    pub fn turn_off(
        &mut self,
        settings: &mut AppSettings,
        host: &mut dyn AppLockHost,
        current: &str,
    ) -> LockResult {
        if self.method(settings) == "pin"
            && self.has_pin(settings)
            && let Err(refused) = self.check_current_pin(settings, host, current)
        {
            return refused;
        }
        settings.set_value(KEY_LOCK_PIN, SettingValue::String(String::new()));
        settings.set_value(KEY_LOCK_METHOD, SettingValue::String("none".to_owned()));
        self.state.disable();
        self.store_attempts(settings);
        self.apply_policy(settings, host);
        self.events
            .push(AppLockEvent::LockedChanged(self.state.locked()));
        LockResult::ok()
    }

    /// Tries to unlock with `pin`. Emits [`AppLockEvent::UnlockFinished`] immediately when
    /// unlocked, rate-limited, or [`Self::synchronous`] is `true`; otherwise emits
    /// [`AppLockEvent::VerifyPin`] so the host can verify off the UI thread and call
    /// [`Self::finish_pin_check`].
    pub fn unlock(&mut self, settings: &mut AppSettings, host: &mut dyn AppLockHost, pin: &str) {
        if !self.state.locked() {
            self.events.push(AppLockEvent::UnlockFinished {
                ok: true,
                error: String::new(),
            });
            return;
        }
        // A clock set back while a wait runs restarts the wait instead of ending it; the moved
        // anchor is stored at once so a restart keeps it.
        if let Err(error) = self.throttle(settings, host) {
            self.events
                .push(AppLockEvent::UnlockFinished { ok: false, error });
            return;
        }
        if self.checking {
            return;
        }
        let hash = settings.value_string(KEY_LOCK_PIN, "");
        self.checking = true;
        self.events.push(AppLockEvent::CheckingChanged(true));
        let job = PinCheckJob {
            stored_hash: hash,
            pin: pin.to_owned(),
        };
        if self.synchronous {
            let ok = job.verify();
            self.finish_pin_check(settings, host, ok);
        } else {
            self.events.push(AppLockEvent::VerifyPin(job));
        }
    }

    /// Completes a deferred PIN check emitted via [`AppLockEvent::VerifyPin`].
    pub fn finish_pin_check(
        &mut self,
        settings: &mut AppSettings,
        host: &mut dyn AppLockHost,
        ok: bool,
    ) {
        if !self.checking {
            return;
        }
        self.checking = false;
        self.events.push(AppLockEvent::CheckingChanged(false));
        if ok {
            self.state.unlocked(host.monotonic_ms());
            self.store_attempts(settings);
            self.set_locked(settings, host);
            self.events.push(AppLockEvent::UnlockFinished {
                ok: true,
                error: String::new(),
            });
            return;
        }
        self.state
            .failed_attempt(host.wall_ms(), host.monotonic_ms());
        self.store_attempts(settings);
        let wait = self.retry_seconds(host);
        let error = if wait > 0 {
            tr!(
                "brulion::shell::AppLockController",
                "Wrong PIN. Try again in %n second(s)."
            )
            .replace("%n", &wait.to_string())
        } else {
            tr!("brulion::shell::AppLockController", "Wrong PIN.")
        };
        self.events
            .push(AppLockEvent::UnlockFinished { ok: false, error });
    }

    /// Requests device authentication (biometrics / screen lock). If the device no longer has a
    /// screen lock configured, unlocks immediately with an informative message.
    pub fn unlock_with_device(&mut self, settings: &mut AppSettings, host: &mut dyn AppLockHost) {
        if !self.state.locked() {
            self.events.push(AppLockEvent::UnlockFinished {
                ok: true,
                error: String::new(),
            });
            return;
        }
        if self.method(settings) != "device" {
            return;
        }
        if !self.device_available(host) {
            self.state.unlocked(host.monotonic_ms());
            self.store_attempts(settings);
            self.set_locked(settings, host);
            self.events.push(AppLockEvent::UnlockFinished {
                ok: true,
                error: tr!(
                    "brulion::shell::AppLockController",
                    "This phone has no screen lock any more, so Brulion cannot ask for it. Set a screen lock or a PIN for Brulion."
                ),
            });
            return;
        }
        let title = tr!("brulion::shell::AppLockController", "Unlock Brulion");
        let subtitle = tr!(
            "brulion::shell::AppLockController",
            "Your notes are locked."
        );
        let cancel = tr!("brulion::shell::AppLockController", "Cancel");
        if !host.request_device_auth(&title, &subtitle, &cancel) {
            self.events.push(AppLockEvent::UnlockFinished {
                ok: false,
                error: tr!(
                    "brulion::shell::AppLockController",
                    "The phone's unlock could not be shown."
                ),
            });
        }
    }

    /// Completes a device authentication prompt requested via [`Self::unlock_with_device`].
    pub fn on_device_auth_finished(
        &mut self,
        settings: &mut AppSettings,
        host: &mut dyn AppLockHost,
        ok: bool,
        error: &str,
    ) {
        if ok {
            self.state.unlocked(host.monotonic_ms());
            self.store_attempts(settings);
            self.set_locked(settings, host);
        }
        self.events.push(AppLockEvent::UnlockFinished {
            ok,
            error: error.to_owned(),
        });
    }

    /// Locks immediately (command / system tray).
    pub fn lock_now(&mut self, settings: &AppSettings, host: &mut dyn AppLockHost) {
        if !self.enabled(settings) || self.state.locked() {
            return;
        }
        self.state.lock_now();
        self.set_locked(settings, host);
    }

    /// Called when the application moves between active foreground (`true`) and background/inactive
    /// (`false`). Returning after at least `background_minutes` locks the app.
    pub fn application_active_changed(
        &mut self,
        settings: &AppSettings,
        host: &mut dyn AppLockHost,
        active: bool,
    ) {
        let now = host.monotonic_ms();
        self.foreground = active;
        if self.foreground {
            if self.state.came_to_foreground(now) {
                self.set_locked(settings, host);
                return;
            }
        } else {
            self.state.went_to_background(now);
        }
        self.apply_window_flags(settings, host);
        self.schedule_tick(host);
    }

    /// Records user input activity (key, mouse, wheel, touch, tablet), resetting the idle timer.
    pub fn on_input_activity(&mut self, host: &dyn AppLockHost) {
        self.state.activity(host.monotonic_ms());
    }

    /// Called when the host's tick timer fires (scheduled via [`AppLockEvent::ScheduleTick`]).
    pub fn on_tick(&mut self, settings: &AppSettings, host: &mut dyn AppLockHost) {
        if self.state.tick(host.monotonic_ms()) {
            self.set_locked(settings, host);
        } else {
            self.schedule_tick(host);
        }
    }

    // ---- Internal -------------------------------------------------------------------------------

    /// The wrong-PIN wait before any PIN check: a wall clock set back while a wait runs restarts
    /// the wait instead of ending it (the moved anchor is stored at once so a restart keeps it),
    /// and one set forward does not end it either (the monotonic wait). `Err` with the message
    /// while the wait runs.
    fn throttle(
        &mut self,
        settings: &mut AppSettings,
        host: &dyn AppLockHost,
    ) -> Result<(), String> {
        let (wall, mono) = (host.wall_ms(), host.monotonic_ms());
        if self.state.observe_wall_clock(wall, mono) {
            self.store_attempts(settings);
        }
        if self.state.attempt_allowed(wall, mono) {
            return Ok(());
        }
        let wait = self.retry_seconds(host);
        Err(tr!(
            "brulion::shell::AppLockController",
            "Too many wrong PINs. Try again in %n second(s)."
        )
        .replace("%n", &wait.to_string()))
    }

    /// The current PIN asked for before a change of the lock (while unlocked): refused during the
    /// wrong-PIN wait (even the right one), a wrong one counted and stored as by [`Self::unlock`],
    /// the right one forgets the wrong ones.
    fn check_current_pin(
        &mut self,
        settings: &mut AppSettings,
        host: &dyn AppLockHost,
        current: &str,
    ) -> Result<(), LockResult> {
        self.throttle(settings, host).map_err(LockResult::err)?;
        if verify_pin(&settings.value_string(KEY_LOCK_PIN, ""), current) {
            if self.state.attempts() != Attempts::default() {
                self.state.reset_attempts();
                self.store_attempts(settings);
            }
            return Ok(());
        }
        self.state
            .failed_attempt(host.wall_ms(), host.monotonic_ms());
        self.store_attempts(settings);
        Err(LockResult::err(tr!(
            "brulion::shell::AppLockController",
            "The current PIN is wrong."
        )))
    }

    fn policy(&self, settings: &AppSettings, host: &dyn AppLockHost) -> Policy {
        Policy {
            enabled: self.enabled(settings),
            method: if self.method(settings) == "device" {
                Method::Device
            } else {
                Method::Pin
            },
            lock_on_start: self.lock_on_start(settings),
            background_minutes: self.background_minutes(settings, host),
            idle_minutes: self.idle_minutes(settings),
        }
    }

    fn apply_policy(&mut self, settings: &AppSettings, host: &mut dyn AppLockHost) {
        let was = self.state.locked();
        self.state.set_policy(self.policy(settings, host));
        let want_filter = self.enabled(settings) && self.idle_minutes(settings) > 0;
        if want_filter != self.watching_input {
            self.watching_input = want_filter;
            self.events.push(AppLockEvent::WatchInput(want_filter));
        }
        if was != self.state.locked() {
            self.events
                .push(AppLockEvent::LockedChanged(self.state.locked()));
        }
        self.apply_window_flags(settings, host);
        self.schedule_tick(host);
        self.events.push(AppLockEvent::Changed);
    }

    fn set_locked(&mut self, settings: &AppSettings, host: &mut dyn AppLockHost) {
        self.apply_window_flags(settings, host);
        self.schedule_tick(host);
        self.events
            .push(AppLockEvent::LockedChanged(self.state.locked()));
    }

    fn apply_window_flags(&self, settings: &AppSettings, host: &mut dyn AppLockHost) {
        let on = self.enabled(settings);
        let secure = on
            && (self.secure_window(settings) == "always"
                || self.state.locked()
                || !self.foreground);
        host.set_secure_window(secure, on);
    }

    fn store_attempts(&mut self, settings: &mut AppSettings) {
        let a = self.state.attempts();
        settings.set_value(KEY_LOCK_FAILURES, SettingValue::Int(i64::from(a.failures)));
        settings.set_value(KEY_LOCK_LAST_FAILURE, SettingValue::Int(a.last_failure));
        self.events.push(AppLockEvent::AttemptsChanged);
    }

    fn schedule_tick(&mut self, host: &dyn AppLockHost) {
        let deadline = self.state.next_deadline();
        if deadline < 0 {
            self.events.push(AppLockEvent::StopTick);
            return;
        }
        let delay = (deadline - host.monotonic_ms()).clamp(1000, 60 * 1000);
        self.events.push(AppLockEvent::ScheduleTick(delay));
    }
}
