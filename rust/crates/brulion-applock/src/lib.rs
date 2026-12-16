//! The app lock — the port of the C++ core module `applock` (`src/core/applock`; docs/UI.md
//! "App lock", docs/ARCHITECTURE.md "Security"): when the app hides its content behind a lock
//! screen, how a PIN is kept and checked, and how many wrong ones are allowed. UI-free and pure —
//! no clock, no platform: the app feeds the state machine with its events and times; the device's
//! own check (Android's biometrics or screen lock) is the platform's, this only hears that it
//! succeeded. Any thread, one owner.
//!
//! * [`Policy`] — what the user chose (Settings → Privacy): on or off, PIN or the device's check,
//!   lock on start, after how long in the background, after how long without input (desktop).
//! * [`LockState`] — locked or not, from [`LockState::started`],
//!   [`LockState::went_to_background`] / [`LockState::came_to_foreground`],
//!   [`LockState::activity`] and [`LockState::tick`] (idle), [`LockState::lock_now`],
//!   [`LockState::unlocked`]; wrong PINs: [`LockState::failed_attempt`],
//!   [`LockState::retry_at`] / [`LockState::retry_wait_ms`] — after 5 wrong ones a wait of 30 s,
//!   growing to 15 minutes, kept across restarts ([`LockState::attempts`] /
//!   [`LockState::restore_attempts`]: wall-clock times the app stores). A clock set back does
//!   not end the wait: [`LockState::observe_wall_clock`] starts it again from the rollback. A
//!   clock set forward does not end it either: within one run the wait is also measured on the
//!   monotonic clock (the time of the last wrong PIN there is kept in memory, never stored), and a
//!   PIN may be tried only once the wait is over on both clocks.
//! * PIN — [`is_valid_pin`] (4–16 digits), [`hash_pin`] / [`verify_pin`] — PBKDF2-SHA512,
//!   210 000 rounds, a random salt (`brulion_crypto::hash_secret`), stored per device, never
//!   synced.
//!
//! Times are `i64` milliseconds, as the C++ `qint64`. Differs from the C++ in one way: there a
//! clock set back before the last failure ended the wait at once (a way around it).

#![forbid(unsafe_code)]

use brulion_crypto::{DEFAULT_SECRET_ITERATIONS, hash_secret, verify_secret};

const MINUTE: i64 = 60 * 1000;
const FREE_ATTEMPTS: i32 = 4;

/// How the lock is opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Method {
    /// The app's own PIN (every platform).
    #[default]
    Pin,
    /// The device's check: Android's BiometricPrompt — a fingerprint, the face or the phone's own
    /// PIN, pattern or password (Android only; elsewhere it falls back to Pin).
    Device,
}

/// What the user chose (AppSettings, per device).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Policy {
    pub enabled: bool,
    pub method: Method,
    pub lock_on_start: bool,
    /// Lock when the app comes back after at least this long in the background; 0: every time.
    pub background_minutes: i32,
    /// Lock after this long without input while the app is in front (the desktop); 0: never.
    pub idle_minutes: i32,
}

impl Default for Policy {
    fn default() -> Self {
        Self {
            enabled: false,
            method: Method::Pin,
            lock_on_start: true,
            background_minutes: 0,
            idle_minutes: 0,
        }
    }
}

/// Wrong PINs so far, for the wait before the next try (kept across restarts by the app).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Attempts {
    pub failures: i32,
    /// Wall-clock ms (since the epoch) of the last wrong PIN.
    pub last_failure: i64,
}

/// The wait after `failures` wrong PINs in a row: none for the first four, then 30 s, 1, 2, 5 and
/// 15 minutes (and 15 from then on).
pub fn retry_delay_ms(failures: i32) -> i64 {
    const WAITS: [i64; 5] = [30 * 1000, MINUTE, 2 * MINUTE, 5 * MINUTE, 15 * MINUTE];
    if failures <= FREE_ATTEMPTS {
        return 0;
    }
    let step = usize::try_from(failures - FREE_ATTEMPTS - 1).unwrap_or(0);
    WAITS[step.min(WAITS.len() - 1)]
}

/// The lock's state. Times of the foreground/background/idle events are a monotonic clock's (ms);
/// times of PIN attempts are both: wall-clock ms (stored, they must survive a restart) and the
/// same monotonic clock's ms (in memory only: a wall clock set forward cannot shorten the wait
/// within one run). The monotonic clock is the host's ([`brulion_host::Clock::monotonic_ms`] or
/// the like), passed in like every other time: this crate reads no clock itself.
#[derive(Clone, Debug, Default)]
pub struct LockState {
    policy: Policy,
    locked: bool,
    in_background: bool,
    background_since: i64,
    last_activity: i64,
    attempts: Attempts,
    /// Monotonic ms of the last wrong PIN in this run; `None` when there was none since the start
    /// (or the last success), so only the stored wall-clock anchor counts — as after a restart.
    last_failure_mono: Option<i64>,
}

impl LockState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_policy(&mut self, policy: Policy) {
        self.policy = policy;
        if !self.policy.enabled {
            self.locked = false;
        }
    }

    pub fn policy(&self) -> &Policy {
        &self.policy
    }

    pub fn locked(&self) -> bool {
        self.locked
    }

    /// The app started (its window is about to show): locked when the lock is on and
    /// `lock_on_start`.
    pub fn started(&mut self, now: i64) {
        self.in_background = false;
        self.last_activity = now;
        self.locked = self.policy.enabled && self.policy.lock_on_start;
    }

    /// The app went to the background (another app in front, the screen off, the window hidden).
    pub fn went_to_background(&mut self, now: i64) {
        if self.in_background {
            return;
        }
        self.in_background = true;
        self.background_since = now;
    }

    /// The app came back: locked when the lock is on and it was away at least
    /// `background_minutes`. True when this locked it.
    pub fn came_to_foreground(&mut self, now: i64) -> bool {
        if !self.in_background {
            return false;
        }
        self.in_background = false;
        self.last_activity = now;
        if !self.policy.enabled || self.locked {
            return false;
        }
        let away = now - self.background_since;
        // (A clock that went back — negative — counts as away: lock.)
        if away < 0 || away >= i64::from(self.policy.background_minutes.max(0)) * MINUTE {
            self.locked = true;
            return true;
        }
        false
    }

    /// The user did something (a key, a click, a touch): the idle time starts again.
    pub fn activity(&mut self, now: i64) {
        self.last_activity = now;
    }

    /// Idle check (call it at [`Self::next_deadline`]): locked after `idle_minutes` without
    /// [`Self::activity`] while in front. True when this locked it.
    pub fn tick(&mut self, now: i64) -> bool {
        let deadline = self.next_deadline();
        if deadline < 0 || now < deadline {
            return false;
        }
        self.locked = true;
        true
    }

    /// When [`Self::tick`] should run next (monotonic ms), -1 when nothing is due (no idle lock,
    /// locked, in the background).
    pub fn next_deadline(&self) -> i64 {
        if !self.policy.enabled
            || self.locked
            || self.in_background
            || self.policy.idle_minutes <= 0
        {
            return -1;
        }
        self.last_activity + i64::from(self.policy.idle_minutes) * MINUTE
    }

    /// "Lock now" (the shell's command, the tray).
    pub fn lock_now(&mut self) {
        if self.policy.enabled {
            self.locked = true;
        }
    }

    /// The PIN or the device's check succeeded: unlocked, wrong PINs forgotten.
    pub fn unlocked(&mut self, now: i64) {
        self.locked = false;
        self.last_activity = now;
        self.reset_attempts();
    }

    /// The lock was switched off: never locked.
    pub fn disable(&mut self) {
        self.policy.enabled = false;
        self.locked = false;
        self.reset_attempts();
    }

    /// A right PIN that does not change whether the app is locked (the current PIN asked for
    /// before a change of the lock's settings): wrong PINs forgotten.
    pub fn reset_attempts(&mut self) {
        self.attempts = Attempts::default();
        self.last_failure_mono = None;
    }

    /// A wrong PIN at wall-clock `wall_now` and monotonic `mono_now`.
    pub fn failed_attempt(&mut self, wall_now: i64, mono_now: i64) {
        self.attempts.failures = self.attempts.failures.saturating_add(1);
        self.attempts.last_failure = wall_now;
        self.last_failure_mono = Some(mono_now);
    }

    /// Tell the state the wall clock reads `wall_now`; call it before [`Self::attempt_allowed`]
    /// whenever a PIN is about to be checked or the wait is shown. While a wait is running
    /// (5 or more wrong PINs) a clock set back before the last failure moves the anchor
    /// ([`Attempts::last_failure`]) back to `wall_now`: the wait starts again from the moment the
    /// rollback was noticed, never shorter than [`retry_delay_ms`] and never longer either (a
    /// wrong clock cannot lock the user out for good). True when [`Self::attempts`] changed —
    /// the app then stores them again, so a restart with the clock still set back keeps the
    /// earlier anchor (and one that was not stored only makes the wait longer: the restored,
    /// later anchor is moved back to the new `wall_now`).
    ///
    /// The monotonic clock never goes back; should a host's do so anyway (`mono_now` before the
    /// in-memory time of the last failure), that anchor moves back to `mono_now` the same way:
    /// the wait is never shorter than one delay of real time, and never stuck for longer. (That
    /// anchor is never stored, so it does not count in the result.)
    pub fn observe_wall_clock(&mut self, wall_now: i64, mono_now: i64) -> bool {
        if retry_delay_ms(self.attempts.failures) == 0 {
            return false;
        }
        if let Some(anchor) = self.last_failure_mono
            && mono_now < anchor
        {
            self.last_failure_mono = Some(mono_now);
        }
        if wall_now >= self.attempts.last_failure {
            return false;
        }
        self.attempts.last_failure = wall_now;
        true
    }

    /// May a PIN be tried at `wall_now` / `mono_now` (the wait after wrong ones is over)? Only
    /// once [`retry_delay_ms`] has passed since the last failure on the wall clock *and*, when
    /// that failure happened in this run, on the monotonic clock: a wall clock set back before
    /// the last failure is not over (see [`Self::observe_wall_clock`], which bounds that wait to
    /// one delay from the rollback), and neither is one set forward while real time stood still.
    pub fn attempt_allowed(&self, wall_now: i64, mono_now: i64) -> bool {
        self.retry_wait_ms(wall_now, mono_now) == 0
    }

    /// How long (ms) before the next PIN may be tried at `wall_now` / `mono_now`, 0 when at once:
    /// the longer of the wall-clock and the monotonic wait, never more than the current
    /// [`retry_delay_ms`] (a clock still set back before an anchor, not yet passed to
    /// [`Self::observe_wall_clock`], shows the full delay).
    pub fn retry_wait_ms(&self, wall_now: i64, mono_now: i64) -> i64 {
        let delay = retry_delay_ms(self.attempts.failures);
        if delay == 0 {
            return 0;
        }
        let wait_from = |anchor: i64, now: i64| {
            if now >= anchor.saturating_add(delay) {
                0
            } else {
                anchor
                    .saturating_add(delay)
                    .saturating_sub(now)
                    .clamp(1, delay)
            }
        };
        let wall_wait = wait_from(self.attempts.last_failure, wall_now);
        let mono_wait = self
            .last_failure_mono
            .map_or(0, |anchor| wait_from(anchor, mono_now));
        wall_wait.max(mono_wait)
    }

    /// When the next PIN may be tried on the wall clock (ms), 0 when at once (no wait for this
    /// many failures). Within a run the monotonic wait may end later (a clock set forward): use
    /// [`Self::attempt_allowed`] / [`Self::retry_wait_ms`] to decide, not this time (and not a
    /// comparison with 0: an anchor near the epoch can make the time itself 0).
    pub fn retry_at(&self) -> i64 {
        match retry_delay_ms(self.attempts.failures) {
            0 => 0,
            delay => self.attempts.last_failure.saturating_add(delay),
        }
    }

    pub fn attempts(&self) -> Attempts {
        self.attempts
    }

    /// Restore the stored attempts (at the start, or when a notebook's are loaded again). The
    /// in-memory monotonic time of a wrong PIN in this run is kept: loading the stored attempts
    /// again never ends a wait early (it can only keep one delay of real time running).
    pub fn restore_attempts(&mut self, attempts: Attempts) {
        self.attempts = attempts;
    }
}

/// A PIN Brulion accepts: 4 to 16 ASCII digits.
pub fn is_valid_pin(pin: &str) -> bool {
    (4..=16).contains(&pin.len()) && pin.bytes().all(|c| c.is_ascii_digit())
}

/// The stored form of `pin` (`brulion_crypto::hash_secret`: a salted PBKDF2-SHA512 hash); "" for
/// an invalid PIN.
pub fn hash_pin(pin: &str) -> String {
    if is_valid_pin(pin) {
        hash_secret(pin, None, DEFAULT_SECRET_ITERATIONS)
    } else {
        String::new()
    }
}

/// Does `pin` match the stored form? Constant-time comparison; a malformed stored form matches
/// nothing.
pub fn verify_pin(stored: &str, pin: &str) -> bool {
    is_valid_pin(pin) && verify_secret(stored, pin)
}
