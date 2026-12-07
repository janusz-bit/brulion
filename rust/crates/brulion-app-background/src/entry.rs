//! Headless service entry coordinators (`backgroundentry_android.cpp`,
//! `automationentry_android.cpp`).
//!
//! Replaces the `QAndroidService` + `QTimer` glue with pure-Rust session objects driven by
//! [`BackgroundCheckHost`] and [`AutomationHost`]. Both Android Kotlin/JNI services and desktop
//! / Tauri v2 background jobs can drive the exact same logic without Qt.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use brulion_qtjson::Object;
use brulion_vault::{VaultClock, VaultFs};

use crate::automation::AutomationRunner;
use crate::check::{Check, CheckEnv};
use crate::host::{
    AutomationHost, BackgroundCheckHost, CalendarPasswords, TimerHandle, read_caldav_password,
    read_nextcloud_password,
};
use crate::target::{DEFAULT_CHECK_TIMEOUT_MS, Target};

struct SessionState {
    host: Rc<dyn BackgroundCheckHost>,
    check: Option<Check>,
    timeout_timer: Option<Box<dyn TimerHandle>>,
    reported: Cell<bool>,
}

/// Coordinates one headless background check run (`runBackgroundCheck` in
/// `backgroundentry_android.cpp`):
///
/// 1. Reads and validates `host.target_json()`. Invalid or disabled targets report
///    `{ ok: false, error: "invalid", sync: "off" }` immediately.
/// 2. Reads stored secrets (`secrets/nextcloud-password`, `secrets/caldav-*`) through `host.fs()`.
/// 3. Starts a [`Check`] with a whole-check timeout (default [`DEFAULT_CHECK_TIMEOUT_MS`]).
/// 4. Guarantees `host.on_finished(...)` is called at most once — either with the check's result
///    or with `{ ok: false, error: "timeout" }`.
pub struct BackgroundCheckSession {
    state: Rc<RefCell<SessionState>>,
}

impl std::fmt::Debug for BackgroundCheckSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let s = self.state.borrow();
        f.debug_struct("BackgroundCheckSession")
            .field("finished", &s.reported.get())
            .finish_non_exhaustive()
    }
}

impl BackgroundCheckSession {
    /// Starts one check with the default whole-check timeout ([`DEFAULT_CHECK_TIMEOUT_MS`]).
    pub fn start(host: Rc<dyn BackgroundCheckHost>) -> Self {
        Self::start_with_timeout(host, DEFAULT_CHECK_TIMEOUT_MS)
    }

    /// Starts one check with an explicit whole-check timeout in milliseconds (`<= 0` disables the
    /// overall timer).
    pub fn start_with_timeout(host: Rc<dyn BackgroundCheckHost>, timeout_ms: i32) -> Self {
        let state = Rc::new(RefCell::new(SessionState {
            host: host.clone(),
            check: None,
            timeout_timer: None,
            reported: Cell::new(false),
        }));

        let target = Target::from_json(&host.target_json());
        let Some(target) = target.filter(Target::is_valid) else {
            log::info!(
                target: "brulion.background",
                "Nothing to check (no notebook, or the check is off)"
            );
            let mut result = Object::new();
            result.insert("ok", false);
            result.insert("error", "invalid");
            result.insert("sync", "off");
            deliver(&state, result);
            return Self { state };
        };

        let fs = host.fs();
        let app_data_dir = host.app_data_dir();
        let password = if target.nextcloud.is_some() {
            read_nextcloud_password(fs.as_ref(), &app_data_dir)
        } else {
            String::new()
        };

        let mut env = CheckEnv::new(fs.clone(), host.clock(), host.monotonic_ms(), host.post());
        env.timer = host.timer();
        env.transport = host.http_transport();
        env.folder_opener = host.folder_opener();
        env.store_locker = host.store_locker();
        env.calendar_sync = host.calendar_sync();
        env.calendar_alarms = host.calendar_alarms();
        if host.use_caldav_secrets() {
            let secret_fs = fs;
            let secret_dir = app_data_dir;
            let passwords: CalendarPasswords = Rc::new(move |account| {
                read_caldav_password(secret_fs.as_ref(), &secret_dir, account)
            });
            env.calendar_passwords = Some(passwords);
        }

        let check = Check::new(target, password, env);
        let weak_done = Rc::downgrade(&state);
        check.on_finished(Box::new(move |result| {
            if let Some(state) = weak_done.upgrade() {
                deliver(&state, result.clone());
            }
        }));

        if timeout_ms > 0
            && let Some(timer) = host.timer()
        {
            let weak_timeout = Rc::downgrade(&state);
            let handle = timer.start_once(
                timeout_ms,
                Box::new(move || {
                    if let Some(state) = weak_timeout.upgrade() {
                        timeout_inner(&state);
                    }
                }),
            );
            state.borrow_mut().timeout_timer = Some(handle);
        }

        check.start();
        state.borrow_mut().check = Some(check);
        Self { state }
    }

    /// True once either the check finished or the whole-check timeout fired.
    pub fn is_finished(&self) -> bool {
        self.state.borrow().reported.get()
    }

    /// Manually triggers the whole-check timeout (useful when the host drives its own deadline
    /// instead of providing a [`crate::host::BackgroundTimer`]).
    pub fn on_timeout(&self) {
        timeout_inner(&self.state);
    }
}

fn timeout_inner(state: &Rc<RefCell<SessionState>>) {
    if state.borrow().reported.get() {
        return;
    }
    log::warn!(target: "brulion.background", "The check took too long: given up");
    let mut result = Object::new();
    result.insert("ok", false);
    result.insert("error", "timeout");
    deliver(state, result);
}

fn deliver(state: &Rc<RefCell<SessionState>>, result: Object) {
    let host = {
        let mut s = state.borrow_mut();
        if s.reported.replace(true) {
            return;
        }
        if let Some(timer) = s.timeout_timer.take() {
            timer.cancel();
        }
        s.check = None;
        s.host.clone()
    };
    host.on_finished(result);
}

/// Coordinates a headless automation service queue (`runAutomationService` in
/// `automationentry_android.cpp`).
///
/// The host drives [`Self::poll_once`] (e.g. every [`crate::AUTOMATION_POLL_MS`] ms or on wake)
/// or [`Self::drain_pending`] to carry out queued `brulion://` jobs.
pub struct AutomationSession {
    runner: AutomationRunner,
    host: Rc<dyn AutomationHost>,
}

impl std::fmt::Debug for AutomationSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AutomationSession")
            .field("runner", &self.runner)
            .finish_non_exhaustive()
    }
}

impl AutomationSession {
    /// Creates a session backed by `<app_data_dir>/secrets/automation-keys.json` in `fs`.
    pub fn new(
        app_data_dir: impl AsRef<str>,
        fs: Arc<dyn VaultFs>,
        clock: Arc<dyn VaultClock>,
        host: Rc<dyn AutomationHost>,
    ) -> Self {
        Self::with_runner(AutomationRunner::new(app_data_dir, fs, clock), host)
    }

    /// Creates a session around a preconfigured [`AutomationRunner`].
    pub fn with_runner(runner: AutomationRunner, host: Rc<dyn AutomationHost>) -> Self {
        Self { runner, host }
    }

    /// Access to the underlying [`AutomationRunner`].
    pub fn runner(&self) -> &AutomationRunner {
        &self.runner
    }

    /// Mutable access to the underlying [`AutomationRunner`].
    pub fn runner_mut(&mut self) -> &mut AutomationRunner {
        &mut self.runner
    }

    /// Polls one job from [`AutomationHost::take_job`], executes it, delivers the result, and
    /// flushes the log. Returns `true` if a non-empty job was processed.
    pub fn poll_once(&mut self) -> bool {
        let Some(job) = self.host.take_job() else {
            return false;
        };
        if job.is_empty() {
            return false;
        }
        let result = self.runner.run(&job);
        self.host.on_finished(result);
        self.host.flush_log();
        true
    }

    /// Processes all currently queued jobs until [`AutomationHost::take_job`] returns `None` or
    /// an empty object. Returns the number of jobs processed.
    pub fn drain_pending(&mut self) -> usize {
        let mut processed = 0;
        while self.poll_once() {
            processed += 1;
        }
        processed
    }
}
