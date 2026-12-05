//! When to sync (`scheduler.h`): periodically, shortly after local edits (debounced), when the
//! device comes back online, when the app returns to the foreground and — with pending edits —
//! when it goes to the background. Never while offline. An observable status for the UI.
//!
//! The timers and the clock are the host's ([`SchedulerTimers`], R7); so is the online check
//! (`QNetworkInformation` stays with the host: it calls [`SyncScheduler::network_online`] /
//! [`SyncScheduler::network_offline`] or gives an online check). The runner is a [`SyncRunner`]
//! (the engine; tests use a fake). Everything runs on one thread; the runner may call back
//! synchronously.

use std::cell::RefCell;
use std::rc::{Rc, Weak};

use brulion_log::{Level, format_ms, redact};
use brulion_vault::types::{ChangeSource, VaultChange};

use crate::syncengine::{SyncDoneCallback, SyncEngine};
use crate::synctypes::*;

/// The scheduler's state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SyncState {
    /// Not started (manual sync_now() still works).
    #[default]
    Disabled,
    /// Started, waiting for the next sync.
    Idle,
    Syncing,
    /// The last run failed (see last_error) or reported per-file errors.
    Error,
    /// No network: nothing is attempted until it comes back.
    Offline,
}

/// "disabled", "idle", "syncing", "error", "offline".
pub fn sync_state_name(state: SyncState) -> &'static str {
    match state {
        SyncState::Disabled => "disabled",
        SyncState::Idle => "idle",
        SyncState::Syncing => "syncing",
        SyncState::Error => "error",
        SyncState::Offline => "offline",
    }
}

/// Observable status of a [`SyncScheduler`]. Times are ms since the epoch of the timers' clock.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SyncStatus {
    pub state: SyncState,
    /// When the last successful run finished (the timers' clock; the C++ keeps the report's
    /// finish time).
    pub last_sync: Option<i64>,
    pub last_error: String,
    /// The error code's name of the last failure, "files", "needs-confirmation", "stalled"; ""
    /// after a clean run.
    pub last_error_code: String,
    pub last_report: Option<SyncReport>,
    pub progress: Option<SyncProgress>,
    /// When the next automatic sync is planned.
    pub next_sync: Option<i64>,
    /// next_sync is a retry after failed runs (back-off).
    pub retrying: bool,
    pub failures: i32,
    pub trigger: SyncTrigger,
    pub run_started: Option<i64>,
    pub stalled: bool,
    pub stalled_ms: i64,
    pub waiting_for: Vec<String>,
    pub abandoning: bool,
}

/// Clock and one-shot timers of the scheduler.
pub trait SchedulerTimers {
    /// Current time, ms since epoch.
    fn now(&self) -> i64;
    /// Run `callback` once after `delay_ms`; returns a handle (> 0) for cancel().
    fn start(&self, delay_ms: i64, callback: Box<dyn FnOnce()>) -> i32;
    /// Cancel a pending timer (unknown or fired handles are ignored).
    fn cancel(&self, handle: i32);
}

/// What the scheduler drives (`SyncRunner`): implemented by [`SyncEngine`].
pub trait SyncRunner {
    /// Start a run, or join the running one. `done` is called exactly once with the report (also
    /// synchronously is fine).
    fn start_sync(&self, options: SyncRunOptions, done: SyncDoneCallback);
    /// Ask a running run to stop; it finishes with report.cancelled.
    fn cancel_sync(&self);
    /// What the running run waits for (default: nothing known).
    fn activity(&self) -> SyncActivity {
        SyncActivity::default()
    }
}

impl SyncRunner for SyncEngine {
    fn start_sync(&self, options: SyncRunOptions, done: SyncDoneCallback) {
        self.sync(options, Some(done));
    }
    fn cancel_sync(&self) {
        self.cancel();
    }
    fn activity(&self) -> SyncActivity {
        SyncEngine::activity(self)
    }
}

/// Called with the report of a completed run, `None` when offline, failed or cancelled.
pub type RunCallback = Box<dyn FnOnce(Option<&SyncReport>)>;

/// Called with every completed run's report.
pub type SyncedListener = Box<dyn Fn(&SyncReport)>;
/// Called after every run with its report and whether the watchdog stopped it.
pub type RunFinishedListener = Box<dyn Fn(&SyncReport, bool)>;
/// Gets the scheduler's lines for the event log.
pub type LogSink = Box<dyn Fn(Level, &str)>;

#[derive(Default)]
struct Listeners {
    status_changed: Vec<Box<dyn Fn()>>,
    progress_changed: Vec<Box<dyn Fn()>>,
    synced: Vec<SyncedListener>,
    run_started: Vec<Box<dyn Fn(SyncTrigger)>>,
    run_finished: Vec<RunFinishedListener>,
    log: Vec<LogSink>,
}

struct Inner {
    runner: Rc<dyn SyncRunner>,
    timers: Rc<dyn SchedulerTimers>,
    is_online: Option<Box<dyn Fn() -> bool>>,
    status: SyncStatus,
    interval: i64,
    debounce: i64,
    retry_base: i64,
    active_gap: i64,
    stall_threshold: i64,
    stall_limit: i64,
    stall_poll: i64,
    stall_timer: i32,
    retry_planned: bool,
    first_run: bool,
    watchdog_cancelled: bool,
    after_run_trigger: SyncTrigger,
    run_started_ms: i64,
    last_heartbeat_ms: i64,
    stalled_since_ms: i64,
    started: bool,
    running: bool,
    cancelling: bool,
    rerun: bool,
    held: bool,
    trigger_after_hold: bool,
    after_hold_trigger: SyncTrigger,
    trigger_after_run: bool,
    confirm_deletions: bool,
    start_over: bool,
    reported_online: bool,
    periodic_timer: i32,
    debounce_timer: i32,
    failures: i32,
    last_attempt: i64,
    waiters: Vec<RunCallback>,
    next_waiters: Vec<RunCallback>,
}

/// Drives a [`SyncRunner`]: a first sync right after start(), then every interval (default
/// 5 min); notify_local_change() syncs after `debounce` (default 20 s) without further edits (a
/// change during a run schedules another one afterwards); a failed run is retried after
/// retry_base (30 s), doubling up to the interval.
#[derive(Clone)]
pub struct SyncScheduler {
    inner: Rc<RefCell<Inner>>,
    listeners: Rc<RefCell<Listeners>>,
}

impl std::fmt::Debug for SyncScheduler {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SyncScheduler")
            .field("status", &self.inner.borrow().status)
            .finish_non_exhaustive()
    }
}

struct WeakScheduler {
    inner: Weak<RefCell<Inner>>,
    listeners: Weak<RefCell<Listeners>>,
}

impl WeakScheduler {
    fn upgrade(&self) -> Option<SyncScheduler> {
        Some(SyncScheduler {
            inner: self.inner.upgrade()?,
            listeners: self.listeners.upgrade()?,
        })
    }
}

impl SyncScheduler {
    pub fn new(runner: Rc<dyn SyncRunner>, timers: Rc<dyn SchedulerTimers>) -> Self {
        Self {
            inner: Rc::new(RefCell::new(Inner {
                runner,
                timers,
                is_online: None,
                status: SyncStatus::default(),
                interval: 5 * 60_000,
                debounce: 20_000,
                retry_base: 30_000,
                active_gap: 60_000,
                stall_threshold: 20_000,
                stall_limit: 180_000,
                stall_poll: 2_000,
                stall_timer: 0,
                retry_planned: false,
                first_run: true,
                watchdog_cancelled: false,
                after_run_trigger: SyncTrigger::Manual,
                run_started_ms: 0,
                last_heartbeat_ms: 0,
                stalled_since_ms: 0,
                started: false,
                running: false,
                cancelling: false,
                rerun: false,
                held: false,
                trigger_after_hold: false,
                after_hold_trigger: SyncTrigger::LocalChange,
                trigger_after_run: false,
                confirm_deletions: false,
                start_over: false,
                reported_online: true,
                periodic_timer: 0,
                debounce_timer: 0,
                failures: 0,
                last_attempt: 0,
                waiters: Vec::new(),
                next_waiters: Vec::new(),
            })),
            listeners: Rc::new(RefCell::new(Listeners::default())),
        }
    }

    fn weak(&self) -> WeakScheduler {
        WeakScheduler {
            inner: Rc::downgrade(&self.inner),
            listeners: Rc::downgrade(&self.listeners),
        }
    }

    // --- settings

    /// Default 300 000, at least 1 000.
    pub fn set_interval(&self, msec: i64) {
        self.inner.borrow_mut().interval = msec.max(1000);
    }
    /// Default 20 000.
    pub fn set_debounce(&self, msec: i64) {
        self.inner.borrow_mut().debounce = msec.max(0);
    }
    /// Default 30 000, at least 1 000.
    pub fn set_retry_base(&self, msec: i64) {
        self.inner.borrow_mut().retry_base = msec.max(1000);
    }
    /// Coming to the foreground syncs only when the last sync is older than this (default 60 000).
    pub fn set_active_sync_gap(&self, msec: i64) {
        self.inner.borrow_mut().active_gap = msec.max(0);
    }
    /// A running sync without any answer for this long is "stalled" (default 20 000).
    pub fn set_stall_threshold(&self, msec: i64) {
        self.inner.borrow_mut().stall_threshold = msec.max(1000);
    }
    /// ... and for this long is stopped by the watchdog (default 180 000; 0 = never).
    pub fn set_stall_limit(&self, msec: i64) {
        self.inner.borrow_mut().stall_limit = msec.max(0);
    }
    /// How often the running sync is checked (default 2 000).
    pub fn set_stall_poll_interval(&self, msec: i64) {
        self.inner.borrow_mut().stall_poll = msec.max(100);
    }
    pub fn stall_threshold(&self) -> i64 {
        self.inner.borrow().stall_threshold
    }
    pub fn stall_limit(&self) -> i64 {
        self.inner.borrow().stall_limit
    }
    pub fn interval(&self) -> i64 {
        self.inner.borrow().interval
    }
    pub fn debounce(&self) -> i64 {
        self.inner.borrow().debounce
    }

    /// Replace the clock/timers.
    pub fn set_timers(&self, timers: Rc<dyn SchedulerTimers>) {
        self.cancel_timer(|i| &mut i.periodic_timer);
        self.cancel_timer(|i| &mut i.debounce_timer);
        self.cancel_timer(|i| &mut i.stall_timer);
        self.inner.borrow_mut().timers = timers;
        self.schedule_stall_poll();
    }

    /// Replace the online check.
    pub fn set_online_check(&self, is_online: Option<Box<dyn Fn() -> bool>>) {
        self.inner.borrow_mut().is_online = is_online;
    }

    // --- listeners (the C++'s signals)

    pub fn on_status_changed(&self, f: Box<dyn Fn()>) {
        self.listeners.borrow_mut().status_changed.push(f);
    }
    pub fn on_progress_changed(&self, f: Box<dyn Fn()>) {
        self.listeners.borrow_mut().progress_changed.push(f);
    }
    pub fn on_synced(&self, f: SyncedListener) {
        self.listeners.borrow_mut().synced.push(f);
    }
    pub fn on_run_started(&self, f: Box<dyn Fn(SyncTrigger)>) {
        self.listeners.borrow_mut().run_started.push(f);
    }
    pub fn on_run_finished(&self, f: RunFinishedListener) {
        self.listeners.borrow_mut().run_finished.push(f);
    }
    /// The scheduler's lines for the event log (category "brulion.sync"; the C++'s `qCInfo`…).
    pub fn on_log(&self, f: LogSink) {
        self.listeners.borrow_mut().log.push(f);
    }

    fn log(&self, level: Level, line: &str) {
        self.emit(|l| &mut l.log, |f| f(level, line));
    }

    fn emit<T>(&self, pick: impl Fn(&mut Listeners) -> &mut Vec<T>, call: impl Fn(&T)) {
        let list = std::mem::take(pick(&mut self.listeners.borrow_mut()));
        for l in &list {
            call(l);
        }
        let mut ls = self.listeners.borrow_mut();
        let added = std::mem::replace(pick(&mut ls), list);
        pick(&mut ls).extend(added);
    }

    // --- status

    pub fn status(&self) -> SyncStatus {
        self.inner.borrow().status.clone()
    }
    pub fn state(&self) -> SyncState {
        self.inner.borrow().status.state
    }
    /// start() was called (and stop() not since).
    pub fn is_active(&self) -> bool {
        self.inner.borrow().started
    }
    pub fn is_running(&self) -> bool {
        self.inner.borrow().running
    }
    pub fn is_held(&self) -> bool {
        self.inner.borrow().held
    }

    pub fn is_online(&self) -> bool {
        let i = self.inner.borrow();
        match &i.is_online {
            Some(check) => check(),
            None => i.reported_online,
        }
    }

    fn update_status(&self, change: impl FnOnce(&mut SyncStatus)) {
        change(&mut self.inner.borrow_mut().status);
        self.emit(|l| &mut l.status_changed, |f| f());
    }

    fn idle_state(&self) -> SyncState {
        if self.inner.borrow().started {
            SyncState::Idle
        } else {
            SyncState::Disabled
        }
    }

    fn timers(&self) -> Rc<dyn SchedulerTimers> {
        self.inner.borrow().timers.clone()
    }

    fn cancel_timer(&self, field: impl Fn(&mut Inner) -> &mut i32) {
        let (handle, timers) = {
            let mut i = self.inner.borrow_mut();
            let h = std::mem::take(field(&mut i));
            (h, i.timers.clone())
        };
        if handle != 0 {
            timers.cancel(handle);
        }
    }

    // --- actions

    /// Sync now — also when not started. `done` gets the report, or `None` when offline, failed or
    /// cancelled; it may run synchronously when offline. Joins a running sync.
    pub fn sync_now(&self, done: Option<RunCallback>, why: SyncTrigger) {
        if let Some(done) = done {
            let mut i = self.inner.borrow_mut();
            if i.running && i.cancelling {
                i.next_waiters.push(done);
            } else {
                i.waiters.push(done);
            }
        }
        self.trigger(why);
    }

    /// While held no run starts; on release one run starts when anything asked, or when started.
    pub fn set_held(&self, held: bool) {
        let (asked, why, started) = {
            let mut i = self.inner.borrow_mut();
            if i.held == held {
                return;
            }
            i.held = held;
            if held {
                return;
            }
            (
                std::mem::take(&mut i.trigger_after_hold),
                std::mem::replace(&mut i.after_hold_trigger, SyncTrigger::LocalChange),
                i.started,
            )
        };
        if asked || started {
            self.trigger(why);
        }
    }

    /// Sync now applying the deletions the mass-deletion guard held back (one run).
    pub fn sync_now_confirming_deletions(&self, done: Option<RunCallback>) {
        {
            let mut i = self.inner.borrow_mut();
            i.confirm_deletions = true;
            if i.running {
                if let Some(done) = done {
                    i.next_waiters.push(done);
                }
                i.trigger_after_run = true;
                i.after_run_trigger = SyncTrigger::Confirmation;
                return;
            }
        }
        self.sync_now(done, SyncTrigger::Confirmation);
    }

    /// Sync now forgetting the bookkeeping first (one run).
    pub fn sync_now_starting_over(&self, done: Option<RunCallback>) {
        {
            let mut i = self.inner.borrow_mut();
            i.start_over = true;
            if i.running {
                if let Some(done) = done {
                    i.next_waiters.push(done);
                }
                i.trigger_after_run = true;
                i.after_run_trigger = SyncTrigger::Manual;
                return;
            }
        }
        self.sync_now(done, SyncTrigger::Manual);
    }

    /// Start automatic syncing: a first sync right away, then periodically. Idempotent.
    pub fn start(&self) {
        {
            let mut i = self.inner.borrow_mut();
            if i.started {
                return;
            }
            i.started = true;
            i.first_run = true;
        }
        let online = self.is_online();
        let running = self.inner.borrow().running;
        self.update_status(|s| {
            s.state = if running {
                SyncState::Syncing
            } else if online {
                SyncState::Idle
            } else {
                SyncState::Offline
            };
        });
        self.schedule_periodic(0, false);
    }

    /// Stop automatic syncing and cancel a running sync.
    pub fn stop(&self) {
        {
            let mut i = self.inner.borrow_mut();
            if !i.started {
                return;
            }
            i.started = false;
        }
        self.cancel_timer(|i| &mut i.periodic_timer);
        self.cancel_timer(|i| &mut i.debounce_timer);
        {
            let mut i = self.inner.borrow_mut();
            i.rerun = false;
            i.retry_planned = false;
        }
        self.update_status(|s| {
            s.state = SyncState::Disabled;
            s.next_sync = None;
            s.retrying = false;
            s.progress = None;
        });
        let runner = {
            let mut i = self.inner.borrow_mut();
            if i.running {
                i.cancelling = true;
                Some(i.runner.clone())
            } else {
                None
            }
        };
        if let Some(runner) = runner {
            runner.cancel_sync();
        }
    }

    /// A note was edited locally: sync after the debounce delay without further edits.
    pub fn notify_local_change(&self) {
        {
            let mut i = self.inner.borrow_mut();
            if !i.started {
                return;
            }
            if i.running {
                i.rerun = true;
                return;
            }
        }
        self.cancel_timer(|i| &mut i.debounce_timer);
        let (timers, debounce) = {
            let i = self.inner.borrow();
            (i.timers.clone(), i.debounce)
        };
        let weak = self.weak();
        let handle = timers.start(
            debounce,
            Box::new(move || {
                if let Some(s) = weak.upgrade() {
                    s.inner.borrow_mut().debounce_timer = 0;
                    s.trigger(SyncTrigger::LocalChange);
                }
            }),
        );
        self.inner.borrow_mut().debounce_timer = handle;
    }

    /// The vault's changes; the engine's own writes (ChangeSource::Sync) are ignored.
    pub fn notify_changes(&self, changes: &[VaultChange]) {
        if changes.iter().any(|c| c.source != ChangeSource::Sync) {
            self.notify_local_change();
        }
    }

    /// The network came back: sync now (when started).
    pub fn network_online(&self) {
        let (was, started) = {
            let mut i = self.inner.borrow_mut();
            (std::mem::replace(&mut i.reported_online, true), i.started)
        };
        if !was {
            self.log(Level::Info, "network: online");
        }
        if started {
            self.trigger(SyncTrigger::NetworkBack);
        }
    }

    /// The network went away: show Offline (unless a sync is running).
    pub fn network_offline(&self) {
        let was = std::mem::replace(&mut self.inner.borrow_mut().reported_online, false);
        if was {
            self.log(Level::Info, "network: offline");
        }
        {
            let i = self.inner.borrow();
            if !i.started || i.running {
                return;
            }
        }
        self.update_status(|s| s.state = SyncState::Offline);
    }

    /// The app came to the foreground (true) or went to the background (false).
    pub fn set_app_active(&self, active: bool) {
        if !self.inner.borrow().started {
            return;
        }
        if !active {
            if self.inner.borrow().debounce_timer != 0 {
                self.log(
                    Level::Info,
                    "app in the background with pending edits: syncing now",
                );
                self.trigger(SyncTrigger::Background);
            }
            return;
        }
        let (now, last, gap) = {
            let i = self.inner.borrow();
            (
                i.timers.now(),
                i.status.last_sync.unwrap_or(0).max(i.last_attempt),
                i.active_gap,
            )
        };
        if now - last >= gap {
            self.trigger(SyncTrigger::Foreground);
        }
    }

    // --- internals

    fn notify_waiters(&self, result: Option<&SyncReport>) {
        let waiters = std::mem::take(&mut self.inner.borrow_mut().waiters);
        for w in waiters {
            w(result);
        }
    }

    fn trigger(&self, why: SyncTrigger) {
        {
            let mut i = self.inner.borrow_mut();
            if i.running {
                if i.cancelling {
                    i.trigger_after_run = true;
                    i.after_run_trigger = why;
                }
                drop(i);
                self.log(
                    Level::Debug,
                    &format!("joined the running sync ({})", sync_trigger_name(why)),
                );
                return; // joins the running sync
            }
            if i.held {
                i.trigger_after_hold = true;
                i.after_hold_trigger = why;
                return;
            }
        }
        let (confirm, start_over) = {
            let mut i = self.inner.borrow_mut();
            (
                std::mem::take(&mut i.confirm_deletions),
                std::mem::take(&mut i.start_over),
            )
        };
        if !self.is_online() {
            self.log(Level::Info, "sync skipped: offline");
            self.update_status(|s| {
                s.state = SyncState::Offline;
                s.progress = None;
            });
            let (interval, retry) = {
                let i = self.inner.borrow();
                (i.interval, i.retry_planned)
            };
            self.schedule_periodic(interval, retry);
            self.notify_waiters(None);
            return;
        }
        self.cancel_timer(|i| &mut i.debounce_timer);
        self.cancel_timer(|i| &mut i.periodic_timer);
        let started_ms = {
            let mut i = self.inner.borrow_mut();
            i.running = true;
            i.cancelling = false;
            i.watchdog_cancelled = false;
            i.retry_planned = false;
            i.last_attempt = i.timers.now();
            i.run_started_ms = i.last_attempt;
            i.last_heartbeat_ms = 0;
            i.run_started_ms
        };
        self.update_status(|s| {
            s.state = SyncState::Syncing;
            s.next_sync = None;
            s.retrying = false;
            s.progress = None;
            s.trigger = why;
            s.run_started = Some(started_ms);
            s.stalled = false;
            s.stalled_ms = 0;
            s.waiting_for.clear();
            s.abandoning = false;
        });
        self.emit(|l| &mut l.run_started, |f| f(why));
        self.schedule_stall_poll();
        let weak = self.weak();
        let options = SyncRunOptions {
            confirm_deletions: confirm,
            start_over,
            trigger: why,
            on_progress: Some(Rc::new(move |p: &SyncProgress| {
                if let Some(s) = weak.upgrade()
                    && s.inner.borrow().running
                {
                    s.inner.borrow_mut().status.progress = Some(p.clone());
                    s.emit(|l| &mut l.progress_changed, |f| f());
                }
            })),
            ..SyncRunOptions::default()
        };
        let runner = self.inner.borrow().runner.clone();
        let weak = self.weak();
        runner.start_sync(
            options,
            Box::new(move |report: &SyncReport| {
                if let Some(s) = weak.upgrade() {
                    s.run_done(report);
                }
            }),
        );
    }

    fn schedule_stall_poll(&self) {
        self.cancel_timer(|i| &mut i.stall_timer);
        let (running, timers, poll) = {
            let i = self.inner.borrow();
            (i.running, i.timers.clone(), i.stall_poll)
        };
        if !running {
            return;
        }
        let weak = self.weak();
        let handle = timers.start(
            poll,
            Box::new(move || {
                if let Some(s) = weak.upgrade() {
                    s.inner.borrow_mut().stall_timer = 0;
                    s.poll_stall();
                }
            }),
        );
        self.inner.borrow_mut().stall_timer = handle;
    }

    fn poll_stall(&self) {
        let runner = {
            let i = self.inner.borrow();
            if !i.running {
                return;
            }
            i.runner.clone()
        };
        let activity = runner.activity();
        let tag = run_tag(activity.run_number);
        let (run_ms, heartbeat) = {
            let i = self.inner.borrow();
            let run_ms = i.timers.now() - i.run_started_ms;
            (run_ms, run_ms - i.last_heartbeat_ms >= 30_000)
        };
        // A heartbeat every 30 s: a long run shows what it is doing.
        if heartbeat {
            let progress = {
                let mut i = self.inner.borrow_mut();
                i.last_heartbeat_ms = run_ms - run_ms % 30_000;
                progress_text(i.status.progress.as_ref())
            };
            let mut line = format!("{tag}still running after {}: {progress}", format_ms(run_ms));
            if activity.requests_in_flight > 0 {
                line += &format!(
                    ", {} request(s) in flight ({})",
                    activity.requests_in_flight,
                    activity.waiting_for.join(", ")
                );
            }
            self.log(Level::Info, &line);
        }
        if activity.running {
            let idle = activity.idle_ms;
            let (threshold, limit, stalled, stalled_ms, cancelled) = {
                let i = self.inner.borrow();
                (
                    i.stall_threshold,
                    i.stall_limit,
                    i.status.stalled,
                    i.status.stalled_ms,
                    i.watchdog_cancelled,
                )
            };
            if idle >= threshold {
                if !stalled {
                    let waiting = if activity.waiting_for.is_empty() {
                        "nothing; local work".to_owned()
                    } else {
                        activity.waiting_for.join(", ")
                    };
                    self.log(
                        Level::Warning,
                        &format!(
                            "{tag}no answer from the server for {} (waiting for: {waiting})",
                            seconds(idle)
                        ),
                    );
                }
                let waiting = activity.waiting_for.clone();
                self.update_status(|s| {
                    s.stalled = true;
                    s.stalled_ms = idle;
                    s.waiting_for = waiting;
                });
            } else if stalled {
                self.log(
                    Level::Info,
                    &format!(
                        "{tag}the server answered again after {}",
                        seconds(stalled_ms)
                    ),
                );
                self.update_status(|s| {
                    s.stalled = false;
                    s.stalled_ms = 0;
                    s.waiting_for.clear();
                });
            }
            if limit > 0 && idle >= limit && !cancelled {
                self.inner.borrow_mut().watchdog_cancelled = true;
                self.log(
                    Level::Warning,
                    &format!(
                        "{tag}no answer or progress for {}: stopping the run (it ends when the \
                         open requests time out)",
                        seconds(idle)
                    ),
                );
                self.inner.borrow_mut().stalled_since_ms = idle;
                self.update_status(|s| s.abandoning = true);
                runner.cancel_sync();
            }
        }
        self.schedule_stall_poll();
    }

    fn run_done(&self, report: &SyncReport) {
        let (cancelling, stalled, waiters) = {
            let mut i = self.inner.borrow_mut();
            if !i.running {
                return;
            }
            i.running = false;
            (
                std::mem::take(&mut i.cancelling),
                std::mem::take(&mut i.watchdog_cancelled),
                std::mem::take(&mut i.waiters),
            )
        };
        self.cancel_timer(|i| &mut i.stall_timer);
        let clear_run = |s: &mut SyncStatus| {
            s.progress = None;
            s.run_started = None;
            s.stalled = false;
            s.stalled_ms = 0;
            s.waiting_for.clear();
            s.abandoning = false;
        };
        let fail_run = |error: String, code: String, stalled_run: bool| {
            let code_name = code.clone();
            let failures = {
                let mut i = self.inner.borrow_mut();
                i.failures += 1;
                i.failures
            };
            let online = self.is_online();
            self.update_status(|s| {
                clear_run(s);
                s.state = if online {
                    SyncState::Error
                } else {
                    SyncState::Offline
                };
                s.last_error = error;
                s.last_error_code = code;
                s.failures = failures;
            });
            self.emit(|l| &mut l.run_finished, |f| f(report, stalled_run));
            let (interval, base) = {
                let i = self.inner.borrow();
                (i.interval, i.retry_base)
            };
            let doublings = (failures - 1).min(30);
            let delay = interval.min(base.saturating_mul(1i64 << doublings));
            self.log(
                Level::Info,
                &format!(
                    "retry in {} after {failures} failed run(s) ({code_name})",
                    format_ms(delay)
                ),
            );
            self.schedule_periodic(delay, true);
        };
        let mut result = None;
        if stalled && !cancelling {
            let idle = {
                let i = self.inner.borrow();
                i.stall_limit.max(i.stalled_since_ms)
            };
            fail_run(
                format!(
                    "No answer or progress for {}; the run was stopped",
                    seconds(idle)
                ),
                "stalled".into(),
                true,
            );
        } else if report.cancelled || (cancelling && report.failed()) {
            let idle = self.idle_state();
            self.update_status(|s| {
                clear_run(s);
                s.state = idle;
            });
            self.emit(|l| &mut l.run_finished, |f| f(report, false));
            let interval = self.inner.borrow().interval;
            self.schedule_periodic(interval, false);
        } else if report.failed() {
            fail_run(
                redact(report.failure_message()),
                report.failure_code().to_owned(),
                false,
            );
        } else {
            self.inner.borrow_mut().failures = 0;
            let mut errors = summarize_errors(report);
            let mut code = if errors.is_empty() {
                String::new()
            } else {
                "files".to_owned()
            };
            if report.needs_confirmation {
                errors = format!(
                    "{} deletion(s) wait for confirmation",
                    report.pending_deletions.len()
                );
                code = "needs-confirmation".into();
            }
            let idle = self.idle_state();
            let now = self.timers().now();
            self.update_status(|s| {
                clear_run(s);
                s.state = if errors.is_empty() {
                    idle
                } else {
                    SyncState::Error
                };
                s.last_sync = Some(now);
                s.last_report = Some(report.clone());
                s.last_error = redact(&errors);
                s.last_error_code = code;
                s.failures = 0;
            });
            self.emit(|l| &mut l.run_finished, |f| f(report, false));
            let interval = self.inner.borrow().interval;
            self.schedule_periodic(interval, false);
            result = Some(report);
            self.emit(|l| &mut l.synced, |f| f(report));
        }
        for w in waiters {
            w(result);
        }
        let (after_run, why, rerun) = {
            let mut i = self.inner.borrow_mut();
            if i.trigger_after_run {
                i.trigger_after_run = false;
                let next = std::mem::take(&mut i.next_waiters);
                i.waiters.extend(next);
                (
                    true,
                    std::mem::replace(&mut i.after_run_trigger, SyncTrigger::Manual),
                    false,
                )
            } else if i.rerun && i.started {
                i.rerun = false;
                (false, SyncTrigger::Manual, true)
            } else {
                (false, SyncTrigger::Manual, false)
            }
        };
        if after_run {
            self.trigger(why);
        } else if rerun {
            self.notify_local_change();
        }
    }

    fn schedule_periodic(&self, delay: i64, retry: bool) {
        self.cancel_timer(|i| &mut i.periodic_timer);
        let timers = {
            let mut i = self.inner.borrow_mut();
            if !i.started {
                return;
            }
            i.retry_planned = retry;
            i.timers.clone()
        };
        let weak = self.weak();
        let handle = timers.start(
            delay,
            Box::new(move || {
                if let Some(s) = weak.upgrade() {
                    let why = {
                        let mut i = s.inner.borrow_mut();
                        i.periodic_timer = 0;
                        let why = if i.retry_planned {
                            SyncTrigger::Retry
                        } else if i.first_run {
                            SyncTrigger::Start
                        } else {
                            SyncTrigger::Timer
                        };
                        i.first_run = false;
                        why
                    };
                    s.trigger(why);
                }
            }),
        );
        let at = timers.now() + delay;
        self.inner.borrow_mut().periodic_timer = handle;
        self.update_status(|s| {
            s.next_sync = Some(at);
            s.retrying = retry;
        });
    }
}

fn run_tag(number: i32) -> String {
    if number > 0 {
        format!("#{number} ")
    } else {
        String::new()
    }
}

/// "connecting", "listing 12 of 40", "syncing 120 of 3000" — for the heartbeat line.
fn progress_text(progress: Option<&SyncProgress>) -> String {
    let Some(p) = progress else {
        return "starting".into();
    };
    match p.phase {
        ProgressPhase::Connecting => "connecting".into(),
        ProgressPhase::Listing => {
            format!("listing the server, folder {} of {}", p.done, p.total)
        }
        ProgressPhase::ListingLocal => "listing this device".into(),
        ProgressPhase::Comparing => "comparing".into(),
        ProgressPhase::Syncing => format!("syncing {} of {}", p.done, p.total),
        ProgressPhase::Saving => "saving the sync state".into(),
        ProgressPhase::Done => "done".into(),
    }
}

/// Seconds, rounded up, for messages ("20 s").
fn seconds(ms: i64) -> String {
    format!("{} s", (ms + 999) / 1000)
}

/// One-line summary of the per-file errors of a run ("" when there are none).
fn summarize_errors(report: &SyncReport) -> String {
    let Some(first) = report.errors.first() else {
        return String::new();
    };
    let mut summary = format!("{}: {}", first.path, first.message);
    if report.errors.len() > 1 {
        summary += &format!(" (+{} more)", report.errors.len() - 1);
    }
    summary
}
