//! The app lock (brulion-applock) across the bridge: `applock::LockState` and the PIN functions
//! in src/core/applock/applock.cpp are facades over these. The state machine is Rust's, owned
//! through a `Box` by the C++ `LockState`; times cross as plain milliseconds.

use brulion_applock as applock;

#[cxx::bridge(namespace = "brulion::rs::applock")]
mod ffi {
    /// How the lock is opened.
    #[derive(Debug)]
    #[repr(u8)]
    enum Method {
        Pin = 0,
        Device = 1,
    }

    /// What the user chose.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    struct Policy {
        enabled: bool,
        method: Method,
        lock_on_start: bool,
        background_minutes: i32,
        idle_minutes: i32,
    }

    /// Wrong PINs so far.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    struct Attempts {
        failures: i32,
        last_failure: i64,
    }

    extern "Rust" {
        /// The wait (ms) after `failures` wrong PINs in a row.
        fn retry_delay_ms(failures: i32) -> i64;
        /// 4 to 16 ASCII digits.
        fn is_valid_pin(pin: &str) -> bool;
        /// The stored form of `pin`; "" for an invalid PIN.
        fn hash_pin(pin: &str) -> String;
        fn verify_pin(stored: &str, pin: &str) -> bool;

        /// The lock's state machine; a value (copied with `copy`).
        type LockState;
        fn lock_state_new() -> Box<LockState>;
        fn copy(self: &LockState) -> Box<LockState>;
        fn set_policy(self: &mut LockState, policy: Policy);
        fn policy(self: &LockState) -> Policy;
        fn locked(self: &LockState) -> bool;
        fn started(self: &mut LockState, now: i64);
        fn went_to_background(self: &mut LockState, now: i64);
        fn came_to_foreground(self: &mut LockState, now: i64) -> bool;
        fn activity(self: &mut LockState, now: i64);
        fn tick(self: &mut LockState, now: i64) -> bool;
        fn next_deadline(self: &LockState) -> i64;
        fn lock_now(self: &mut LockState);
        fn unlocked(self: &mut LockState, now: i64);
        fn disable(self: &mut LockState);
        fn failed_attempt(self: &mut LockState, wall_now: i64);
        fn attempt_allowed(self: &LockState, wall_now: i64) -> bool;
        fn retry_at(self: &LockState) -> i64;
        fn attempts(self: &LockState) -> Attempts;
        fn restore_attempts(self: &mut LockState, attempts: Attempts);
    }
}

use ffi::{Attempts, Method, Policy};

/// brulion-applock's state for C++.
#[derive(Clone, Debug)]
pub struct LockState(applock::LockState);

fn retry_delay_ms(failures: i32) -> i64 {
    applock::retry_delay_ms(failures)
}

fn is_valid_pin(pin: &str) -> bool {
    applock::is_valid_pin(pin)
}

fn hash_pin(pin: &str) -> String {
    applock::hash_pin(pin)
}

fn verify_pin(stored: &str, pin: &str) -> bool {
    applock::verify_pin(stored, pin)
}

fn lock_state_new() -> Box<LockState> {
    Box::new(LockState(applock::LockState::new()))
}

impl From<Policy> for applock::Policy {
    fn from(policy: Policy) -> Self {
        applock::Policy {
            enabled: policy.enabled,
            method: match policy.method {
                Method::Device => applock::Method::Device,
                _ => applock::Method::Pin,
            },
            lock_on_start: policy.lock_on_start,
            background_minutes: policy.background_minutes,
            idle_minutes: policy.idle_minutes,
        }
    }
}

impl From<applock::Policy> for Policy {
    fn from(policy: applock::Policy) -> Self {
        Policy {
            enabled: policy.enabled,
            method: match policy.method {
                applock::Method::Pin => Method::Pin,
                applock::Method::Device => Method::Device,
            },
            lock_on_start: policy.lock_on_start,
            background_minutes: policy.background_minutes,
            idle_minutes: policy.idle_minutes,
        }
    }
}

impl LockState {
    fn copy(&self) -> Box<LockState> {
        Box::new(self.clone())
    }

    fn set_policy(&mut self, policy: Policy) {
        self.0.set_policy(policy.into());
    }

    fn policy(&self) -> Policy {
        (*self.0.policy()).into()
    }

    fn locked(&self) -> bool {
        self.0.locked()
    }

    fn started(&mut self, now: i64) {
        self.0.started(now);
    }

    fn went_to_background(&mut self, now: i64) {
        self.0.went_to_background(now);
    }

    fn came_to_foreground(&mut self, now: i64) -> bool {
        self.0.came_to_foreground(now)
    }

    fn activity(&mut self, now: i64) {
        self.0.activity(now);
    }

    fn tick(&mut self, now: i64) -> bool {
        self.0.tick(now)
    }

    fn next_deadline(&self) -> i64 {
        self.0.next_deadline()
    }

    fn lock_now(&mut self) {
        self.0.lock_now();
    }

    fn unlocked(&mut self, now: i64) {
        self.0.unlocked(now);
    }

    fn disable(&mut self) {
        self.0.disable();
    }

    fn failed_attempt(&mut self, wall_now: i64) {
        self.0.failed_attempt(wall_now);
    }

    fn attempt_allowed(&self, wall_now: i64) -> bool {
        self.0.attempt_allowed(wall_now)
    }

    fn retry_at(&self) -> i64 {
        self.0.retry_at()
    }

    fn attempts(&self) -> Attempts {
        let attempts = self.0.attempts();
        Attempts {
            failures: attempts.failures,
            last_failure: attempts.last_failure,
        }
    }

    fn restore_attempts(&mut self, attempts: Attempts) {
        self.0.restore_attempts(applock::Attempts {
            failures: attempts.failures,
            last_failure: attempts.last_failure,
        });
    }
}
