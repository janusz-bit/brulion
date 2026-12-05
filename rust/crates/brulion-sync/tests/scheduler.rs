//! `tst_sync_scheduler`: the scheduler with a controllable clock and a fake runner — periodic
//! syncs, debounce, offline, foreground/background, errors with back-off, stop/restart, progress,
//! status and the stall watchdog. The C++ `worksWithTheDefaultTimers` row has no counterpart: the
//! timers are the host's (R7).

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;

use brulion_log::Level;
use brulion_sync::*;
use brulion_vault::types::{ChangeSource, ChangeType, VaultChange};

/// A timer: when it fires and what (taken when it does).
type Pending = (i64, Option<Box<dyn FnOnce()>>);

/// Manual clock + timers.
#[derive(Default)]
struct FakeTimers {
    t: Cell<i64>,
    seq: Cell<i32>,
    pending: RefCell<BTreeMap<i32, Pending>>,
}

impl FakeTimers {
    fn new() -> Rc<Self> {
        let t = Rc::new(Self::default());
        t.t.set(1_000_000);
        t
    }
    fn t(&self) -> i64 {
        self.t.get()
    }
    fn count(&self) -> usize {
        self.pending.borrow().len()
    }
    /// Advance time, firing due timers in order.
    fn advance(&self, ms: i64) {
        let end = self.t() + ms;
        loop {
            let next = {
                let p = self.pending.borrow();
                let mut best: Option<(i32, i64)> = None;
                for (&h, (at, _)) in p.iter() {
                    if *at <= end && best.is_none_or(|(_, b)| *at < b) {
                        best = Some((h, *at));
                    }
                }
                best
            };
            let Some((handle, at)) = next else { break };
            let (_, f) = self.pending.borrow_mut().remove(&handle).unwrap();
            self.t.set(at);
            (f.unwrap())();
        }
        self.t.set(end);
    }
}

impl SchedulerTimers for FakeTimers {
    fn now(&self) -> i64 {
        self.t()
    }
    fn start(&self, delay_ms: i64, callback: Box<dyn FnOnce()>) -> i32 {
        let h = self.seq.get() + 1;
        self.seq.set(h);
        self.pending
            .borrow_mut()
            .insert(h, (self.t() + delay_ms, Some(callback)));
        h
    }
    fn cancel(&self, handle: i32) {
        self.pending.borrow_mut().remove(&handle);
    }
}

type ResultFn = Rc<dyn Fn(&SyncRunOptions) -> SyncReport>;

/// Runner double: completes immediately (auto_complete) or when release() is called.
struct FakeRunner {
    calls: Cell<i32>,
    cancels: Cell<i32>,
    auto_complete: Cell<bool>,
    /// cancel_sync() finishes a pending run (cancelled) right away.
    cancel_completes: Cell<bool>,
    last_options: RefCell<SyncRunOptions>,
    result: RefCell<Option<ResultFn>>,
    act: RefCell<SyncActivity>,
    pending: RefCell<Vec<SyncDoneCallback>>,
}

impl FakeRunner {
    fn new() -> Rc<Self> {
        Rc::new(Self {
            calls: Cell::new(0),
            cancels: Cell::new(0),
            auto_complete: Cell::new(true),
            cancel_completes: Cell::new(true),
            last_options: RefCell::new(SyncRunOptions::default()),
            result: RefCell::new(None),
            act: RefCell::new(SyncActivity::default()),
            pending: RefCell::new(Vec::new()),
        })
    }
    fn calls(&self) -> i32 {
        self.calls.get()
    }
    fn set_result(&self, f: Option<ResultFn>) {
        *self.result.borrow_mut() = f;
    }
    fn make_result(&self) -> SyncReport {
        let f = self.result.borrow().clone();
        let options = self.last_options.borrow().clone();
        match f {
            Some(f) => f(&options),
            None => SyncReport::default(),
        }
    }
    fn release(&self) {
        let done = {
            let mut p = self.pending.borrow_mut();
            if p.is_empty() {
                None
            } else {
                Some(p.remove(0))
            }
        };
        if let Some(done) = done {
            done(&self.make_result());
        }
    }
    fn finish_cancelled(&self) {
        let done = {
            let mut p = self.pending.borrow_mut();
            if p.is_empty() {
                None
            } else {
                Some(p.remove(0))
            }
        };
        if let Some(done) = done {
            done(&SyncReport {
                cancelled: true,
                ..SyncReport::default()
            });
        }
    }
}

impl SyncRunner for FakeRunner {
    fn start_sync(&self, options: SyncRunOptions, done: SyncDoneCallback) {
        self.calls.set(self.calls.get() + 1);
        *self.last_options.borrow_mut() = options;
        if self.auto_complete.get() {
            done(&self.make_result());
            return;
        }
        self.pending.borrow_mut().push(done);
    }
    fn cancel_sync(&self) {
        self.cancels.set(self.cancels.get() + 1);
        if self.cancel_completes.get() {
            self.finish_cancelled();
        }
    }
    fn activity(&self) -> SyncActivity {
        self.act.borrow().clone()
    }
}

fn failed_report(code: WebDavErrorCode, status: i32, message: &str) -> SyncReport {
    SyncReport {
        remote_error: WebDavError {
            code,
            status,
            message: message.into(),
            url: String::new(),
        },
        ..SyncReport::default()
    }
}

fn result(f: impl Fn(&SyncRunOptions) -> SyncReport + 'static) -> Option<ResultFn> {
    Some(Rc::new(f))
}

struct Fixture {
    timers: Rc<FakeTimers>,
    runner: Rc<FakeRunner>,
    scheduler: SyncScheduler,
    online: Rc<Cell<bool>>,
    statuses: Rc<RefCell<Vec<SyncStatus>>>,
}

impl Fixture {
    fn new() -> Self {
        Self::with(300_000, 20_000)
    }
    fn with(interval: i64, debounce: i64) -> Self {
        let timers = FakeTimers::new();
        let runner = FakeRunner::new();
        let scheduler = SyncScheduler::new(runner.clone(), timers.clone());
        scheduler.set_interval(interval);
        scheduler.set_debounce(debounce);
        let online = Rc::new(Cell::new(true));
        let o = online.clone();
        scheduler.set_online_check(Some(Box::new(move || o.get())));
        let statuses = Rc::new(RefCell::new(Vec::new()));
        let (st, sc) = (statuses.clone(), scheduler.clone());
        scheduler.on_status_changed(Box::new(move || st.borrow_mut().push(sc.status())));
        Self {
            timers,
            runner,
            scheduler,
            online,
            statuses,
        }
    }
    fn states(&self) -> Vec<SyncState> {
        self.statuses.borrow().iter().map(|s| s.state).collect()
    }
}

type Answer = Rc<RefCell<Option<Option<SyncReport>>>>;

/// A sync_now callback recording its answer (outer None: not called).
fn answer() -> (Answer, Option<RunCallback>) {
    let a: Answer = Rc::new(RefCell::new(None));
    let b = a.clone();
    (
        a,
        Some(Box::new(move |r: Option<&SyncReport>| {
            *b.borrow_mut() = Some(r.cloned())
        })),
    )
}

#[test]
fn starts_disabled_and_syncs_right_after_start() {
    let f = Fixture::new();
    assert_eq!(f.scheduler.state(), SyncState::Disabled);
    assert!(!f.scheduler.is_active());
    f.scheduler.start();
    assert!(f.scheduler.is_active());
    assert_eq!(f.scheduler.state(), SyncState::Idle);
    assert_eq!(f.runner.calls(), 0);
    f.timers.advance(0);
    assert_eq!(f.runner.calls(), 1);
    assert!(f.states().contains(&SyncState::Syncing));
    assert_eq!(f.scheduler.state(), SyncState::Idle);
    assert_eq!(f.scheduler.status().last_sync, Some(f.timers.t()));
    assert!(f.scheduler.status().last_report.is_some());
    f.scheduler.stop();
}

#[test]
fn held_no_run_starts_and_one_follows_the_release() {
    let f = Fixture::with(60_000, 20_000);
    f.scheduler.start();
    f.timers.advance(0);
    assert_eq!(f.runner.calls(), 1);
    // Whatever asks while held — an edit's debounce, the interval, a button — starts nothing.
    f.scheduler.set_held(true);
    assert!(f.scheduler.is_held());
    f.scheduler.notify_local_change();
    f.timers.advance(20_000);
    f.timers.advance(120_000);
    f.scheduler.sync_now(None, SyncTrigger::Manual);
    assert_eq!(f.runner.calls(), 1);
    // One run, however much asked; the schedule goes on after it.
    f.scheduler.set_held(false);
    assert_eq!(f.runner.calls(), 2);
    f.timers.advance(60_000);
    assert_eq!(f.runner.calls(), 3);
    f.scheduler.stop();
}

#[test]
fn a_run_in_progress_goes_on_while_held() {
    let f = Fixture::new();
    f.runner.auto_complete.set(false);
    f.scheduler.start();
    f.timers.advance(0);
    assert!(f.scheduler.is_running());
    f.scheduler.set_held(true);
    assert!(f.scheduler.is_running());
    f.runner.release();
    assert!(!f.scheduler.is_running());
    f.scheduler.notify_local_change(); // arrives once it ended: waits for the release
    f.timers.advance(20_000);
    assert_eq!(f.runner.calls(), 1);
    f.scheduler.set_held(false);
    assert_eq!(f.runner.calls(), 2);
    f.runner.release();
    f.scheduler.stop();
}

#[test]
fn a_hold_with_nothing_to_do_starts_nothing_when_not_started() {
    let f = Fixture::new();
    f.scheduler.set_held(true);
    f.scheduler.set_held(false);
    assert_eq!(f.runner.calls(), 0);
    // A button pressed while held runs on release, started or not.
    f.scheduler.set_held(true);
    f.scheduler.sync_now(None, SyncTrigger::Manual);
    assert_eq!(f.runner.calls(), 0);
    f.scheduler.set_held(false);
    assert_eq!(f.runner.calls(), 1);
}

#[test]
fn syncs_periodically() {
    let f = Fixture::with(60_000, 20_000);
    f.scheduler.start();
    f.timers.advance(0);
    assert_eq!(f.scheduler.status().next_sync, Some(f.timers.t() + 60_000));
    f.timers.advance(59_999);
    assert_eq!(f.runner.calls(), 1);
    f.timers.advance(1);
    assert_eq!(f.runner.calls(), 2);
    f.timers.advance(120_000);
    assert_eq!(f.runner.calls(), 4);
    f.scheduler.stop();
    assert!(f.scheduler.status().next_sync.is_none());
}

#[test]
fn debounces_local_changes() {
    let f = Fixture::with(300_000, 20_000);
    f.scheduler.start();
    f.timers.advance(0);
    f.scheduler.notify_local_change();
    f.timers.advance(10_000);
    f.scheduler.notify_local_change();
    f.timers.advance(19_999);
    assert_eq!(f.runner.calls(), 1);
    f.timers.advance(1);
    assert_eq!(f.runner.calls(), 2);
    f.scheduler.stop();
}

fn change(kind: ChangeType, path: &str, source: ChangeSource) -> VaultChange {
    VaultChange {
        kind,
        path: path.into(),
        old_path: Default::default(),
        source,
    }
}

#[test]
fn notify_changes_ignores_the_engines_own_writes() {
    let f = Fixture::with(300_000, 1000);
    f.scheduler.start();
    f.timers.advance(0);
    let own = change(ChangeType::Modified, "a.md", ChangeSource::Sync);
    f.scheduler.notify_changes(std::slice::from_ref(&own));
    f.timers.advance(5000);
    assert_eq!(f.runner.calls(), 1);
    f.scheduler
        .notify_changes(&[own, change(ChangeType::Created, "b.md", ChangeSource::User)]);
    f.timers.advance(1000);
    assert_eq!(f.runner.calls(), 2);
    f.scheduler
        .notify_changes(&[change(ChangeType::Modified, "ż.md", ChangeSource::External)]);
    f.timers.advance(1000);
    assert_eq!(f.runner.calls(), 3);
    f.scheduler.stop();
}

#[test]
fn notify_local_change_before_start_does_nothing() {
    let f = Fixture::new();
    f.scheduler.notify_local_change();
    assert_eq!(f.timers.count(), 0);
    f.timers.advance(60_000);
    assert_eq!(f.runner.calls(), 0);
}

#[test]
fn a_change_during_a_run_triggers_another_one_afterwards() {
    let f = Fixture::with(300_000, 1000);
    f.runner.auto_complete.set(false);
    f.scheduler.start();
    f.timers.advance(0);
    assert_eq!(f.scheduler.state(), SyncState::Syncing);
    f.scheduler.notify_local_change();
    f.runner.release();
    assert_eq!(f.scheduler.state(), SyncState::Idle);
    f.runner.auto_complete.set(true);
    f.timers.advance(1000);
    assert_eq!(f.runner.calls(), 2);
    f.scheduler.stop();
}

#[test]
fn sync_now_runs_joins_and_works_when_not_started() {
    let f = Fixture::new();
    let (first, done) = answer();
    f.scheduler.sync_now(done, SyncTrigger::Manual);
    assert!(matches!(*first.borrow(), Some(Some(_))));
    assert_eq!(f.runner.calls(), 1);
    assert_eq!(f.scheduler.state(), SyncState::Disabled);
    assert!(f.scheduler.status().last_sync.is_some());
    assert_eq!(f.timers.count(), 0); // not started: nothing scheduled

    f.runner.auto_complete.set(false);
    let joined = Rc::new(Cell::new(0));
    for _ in 0..2 {
        let j = joined.clone();
        f.scheduler.sync_now(
            Some(Box::new(move |r: Option<&SyncReport>| {
                j.set(j.get() + i32::from(r.is_some()))
            })),
            SyncTrigger::Manual,
        );
    }
    assert!(f.scheduler.is_running());
    f.runner.release();
    assert_eq!(joined.get(), 2);
    assert_eq!(f.runner.calls(), 2);
}

#[test]
fn nothing_is_attempted_while_offline() {
    let f = Fixture::new();
    f.online.set(false);
    f.scheduler.start();
    assert_eq!(f.scheduler.state(), SyncState::Offline);
    f.timers.advance(0);
    f.timers.advance(3_600_000);
    assert_eq!(f.runner.calls(), 0);
    let (answered, done) = answer();
    f.scheduler.sync_now(done, SyncTrigger::Manual);
    assert!(matches!(*answered.borrow(), Some(None)));
    f.scheduler.notify_local_change();
    f.timers.advance(60_000);
    assert_eq!(f.runner.calls(), 0);
    assert_eq!(f.scheduler.state(), SyncState::Offline);
    f.online.set(true);
    f.scheduler.network_online();
    assert_eq!(f.runner.calls(), 1);
    assert_eq!(f.scheduler.state(), SyncState::Idle);
    f.scheduler.stop();
}

#[test]
fn goes_offline_on_the_offline_event_while_idle() {
    let f = Fixture::new();
    f.scheduler.start();
    f.timers.advance(0);
    f.online.set(false);
    f.scheduler.network_offline();
    assert_eq!(f.scheduler.state(), SyncState::Offline);
    f.scheduler.stop();
    // Not started: network events are ignored.
    f.scheduler.network_online();
    assert_eq!(f.runner.calls(), 1);
}

#[test]
fn network_slots_decide_when_there_is_no_other_source() {
    // Platform code that reports connectivity only through the calls (no injected check): after
    // network_offline() nothing is attempted until network_online().
    let timers = FakeTimers::new();
    let runner = FakeRunner::new();
    let scheduler = SyncScheduler::new(runner.clone(), timers.clone());
    assert!(scheduler.is_online()); // nothing known: online
    scheduler.start();
    timers.advance(0);
    assert_eq!(runner.calls(), 1);
    scheduler.network_offline();
    assert!(!scheduler.is_online());
    assert_eq!(scheduler.state(), SyncState::Offline);
    timers.advance(3_600_000);
    scheduler.notify_local_change();
    timers.advance(60_000);
    let (answered, done) = answer();
    scheduler.sync_now(done, SyncTrigger::Manual);
    assert!(matches!(*answered.borrow(), Some(None)));
    assert_eq!(runner.calls(), 1);
    assert_eq!(scheduler.state(), SyncState::Offline);
    scheduler.network_online();
    assert!(scheduler.is_online());
    assert_eq!(runner.calls(), 2);
    assert_eq!(scheduler.state(), SyncState::Idle);
    // Reported while stopped: remembered, start() shows Offline and attempts nothing.
    scheduler.stop();
    scheduler.network_offline();
    scheduler.start();
    assert_eq!(scheduler.state(), SyncState::Offline);
    timers.advance(0);
    assert_eq!(runner.calls(), 2);
    scheduler.stop();
}

#[test]
fn syncs_when_the_app_comes_back_if_the_last_sync_is_old() {
    let f = Fixture::with(3_600_000, 20_000);
    f.scheduler.start();
    f.timers.advance(0);
    f.scheduler.set_app_active(true);
    assert_eq!(f.runner.calls(), 1);
    f.timers.advance(61_000);
    f.scheduler.set_app_active(false);
    assert_eq!(f.runner.calls(), 1);
    f.scheduler.set_app_active(true);
    assert_eq!(f.runner.calls(), 2);
    f.scheduler.stop();
}

#[test]
fn flushes_a_pending_debounced_sync_when_going_to_the_background() {
    let f = Fixture::with(3_600_000, 20_000);
    f.scheduler.start();
    f.timers.advance(0);
    assert_eq!(f.runner.calls(), 1);
    f.scheduler.notify_local_change();
    f.timers.advance(5_000);
    assert_eq!(f.runner.calls(), 1);
    // Android suspends a backgrounded app: the edit must not wait for the next app start.
    f.scheduler.set_app_active(false);
    assert_eq!(f.runner.calls(), 2);
    // Without pending changes going to the background does nothing.
    f.scheduler.set_app_active(true);
    f.scheduler.set_app_active(false);
    assert_eq!(f.runner.calls(), 2);
    f.scheduler.stop();
}

#[test]
fn reports_errors_and_retries_with_exponential_backoff() {
    let f = Fixture::with(300_000, 20_000);
    f.runner.set_result(result(|_| {
        failed_report(WebDavErrorCode::Server, 503, "PROPFIND failed: HTTP 503")
    }));
    f.scheduler.start();
    f.timers.advance(0);
    assert_eq!(f.scheduler.state(), SyncState::Error);
    assert_eq!(f.scheduler.status().last_error, "PROPFIND failed: HTTP 503");
    assert_eq!(f.scheduler.status().last_error_code, "server");
    f.timers.advance(30_000);
    assert_eq!(f.runner.calls(), 2);
    f.timers.advance(59_999);
    assert_eq!(f.runner.calls(), 2);
    f.timers.advance(1);
    assert_eq!(f.runner.calls(), 3);
    // Backoff is capped by the interval.
    f.timers.advance(120_000);
    assert_eq!(f.runner.calls(), 4);
    f.timers.advance(240_000);
    assert_eq!(f.runner.calls(), 5);
    f.timers.advance(299_999);
    assert_eq!(f.runner.calls(), 5);
    f.timers.advance(1);
    assert_eq!(f.runner.calls(), 6);
    f.runner.set_result(None);
    f.timers.advance(300_000);
    assert_eq!(f.runner.calls(), 7);
    assert_eq!(f.scheduler.state(), SyncState::Idle);
    assert!(f.scheduler.status().last_error.is_empty());
    assert!(f.scheduler.status().last_error_code.is_empty());
    f.scheduler.stop();
}

#[test]
fn keeps_sync_error_codes_for_the_ui() {
    let f = Fixture::new();
    f.runner.set_result(result(|_| SyncReport {
        sync_error: SyncError::new(SyncErrorCode::RemoteEmpty, "pusto"),
        ..SyncReport::default()
    }));
    let (r, done) = answer();
    f.scheduler.sync_now(done, SyncTrigger::Manual);
    assert!(matches!(*r.borrow(), Some(None)));
    assert_eq!(f.scheduler.state(), SyncState::Error);
    assert_eq!(f.scheduler.status().last_error_code, "remote-empty");
    assert_eq!(f.scheduler.status().last_error, "pusto");
}

#[test]
fn a_network_failure_while_going_offline_shows_offline() {
    let f = Fixture::new();
    let online = f.online.clone();
    f.runner.set_result(result(move |_| {
        online.set(false);
        failed_report(WebDavErrorCode::Network, 0, "offline")
    }));
    f.scheduler.sync_now(None, SyncTrigger::Manual);
    assert_eq!(f.scheduler.state(), SyncState::Offline);
}

#[test]
fn per_file_errors_are_summarised() {
    let f = Fixture::new();
    f.runner.set_result(result(|_| SyncReport {
        errors: vec![
            SyncFileError {
                path: "zły.md".into(),
                message: "HTTP 500".into(),
                code: "server".into(),
                status: 500,
            },
            SyncFileError {
                path: "b.md".into(),
                message: "x".into(),
                code: "http".into(),
                status: 0,
            },
        ],
        ..SyncReport::default()
    }));
    let synced = Rc::new(Cell::new(0));
    let s = synced.clone();
    f.scheduler.on_synced(Box::new(move |_| s.set(s.get() + 1)));
    let (r, done) = answer();
    f.scheduler.sync_now(done, SyncTrigger::Manual);
    assert!(matches!(*r.borrow(), Some(Some(_)))); // the run itself completed
    assert_eq!(synced.get(), 1);
    assert_eq!(f.scheduler.state(), SyncState::Error);
    assert_eq!(
        f.scheduler.status().last_error,
        "zły.md: HTTP 500 (+1 more)"
    );
    assert_eq!(f.scheduler.status().last_error_code, "files");
}

#[test]
fn stop_cancels_a_running_sync_and_clears_timers() {
    let f = Fixture::new();
    f.runner.auto_complete.set(false);
    f.scheduler.start();
    f.timers.advance(0);
    assert_eq!(f.runner.calls(), 1);
    f.scheduler.stop();
    assert_eq!(f.runner.cancels.get(), 1);
    assert_eq!(f.scheduler.state(), SyncState::Disabled);
    assert!(!f.scheduler.is_running());
    assert_eq!(f.timers.count(), 0);
    f.scheduler.notify_local_change();
    assert_eq!(f.timers.count(), 0);
    assert!(f.scheduler.status().last_sync.is_none()); // a cancelled run is no sync
}

#[test]
fn a_restart_while_the_stopped_run_is_still_cancelling_syncs_right_after() {
    let f = Fixture::new();
    f.runner.auto_complete.set(false);
    f.runner.cancel_completes.set(false);
    f.scheduler.start();
    f.timers.advance(0);
    assert_eq!(f.runner.calls(), 1);
    f.scheduler.stop();
    f.scheduler.start();
    f.timers.advance(0);
    assert_eq!(f.runner.calls(), 1); // waits for the cancelled run
    f.runner.auto_complete.set(true);
    f.runner.finish_cancelled();
    assert_eq!(f.runner.calls(), 2);
    assert_eq!(f.scheduler.state(), SyncState::Idle);
    f.scheduler.stop();
}

#[test]
fn sync_now_during_a_cancellation_waits_for_the_next_run() {
    let f = Fixture::new();
    f.runner.auto_complete.set(false);
    f.runner.cancel_completes.set(false);
    f.scheduler.start();
    f.timers.advance(0);
    f.scheduler.stop();
    let (r, done) = answer();
    f.scheduler.sync_now(done, SyncTrigger::Manual);
    assert!(r.borrow().is_none());
    f.runner.finish_cancelled(); // the cancelled run ends, the requested one starts
    assert_eq!(f.runner.calls(), 2);
    assert!(r.borrow().is_none());
    f.runner.release();
    assert!(matches!(*r.borrow(), Some(Some(_))));
}

#[test]
fn sync_now_from_a_synced_handler_waits_for_its_own_run() {
    let f = Fixture::new();
    f.runner.auto_complete.set(false);
    let answers = Rc::new(Cell::new(0));
    let asked = Rc::new(Cell::new(false));
    {
        let (sc, answers, asked) = (f.scheduler.clone(), answers.clone(), asked.clone());
        f.scheduler.on_synced(Box::new(move |_| {
            if asked.replace(true) {
                return;
            }
            let a = answers.clone();
            sc.sync_now(
                Some(Box::new(move |_| a.set(a.get() + 1))),
                SyncTrigger::Manual,
            );
        }));
    }
    let (first, done) = answer();
    f.scheduler.sync_now(done, SyncTrigger::Manual);
    f.runner.release(); // the first run completes; the handler starts a second one
    assert!(matches!(*first.borrow(), Some(Some(_))));
    assert_eq!(f.runner.calls(), 2);
    assert!(f.scheduler.is_running());
    assert_eq!(answers.get(), 0); // not answered with the previous run's report
    f.runner.release();
    assert_eq!(answers.get(), 1);
}

#[test]
fn start_and_stop_are_idempotent() {
    let f = Fixture::new();
    f.scheduler.start();
    f.scheduler.start();
    f.timers.advance(0);
    assert_eq!(f.runner.calls(), 1);
    f.scheduler.stop();
    f.scheduler.stop();
    assert!(!f.scheduler.is_active());
    assert_eq!(f.runner.cancels.get(), 0);
}

#[test]
fn passes_progress_into_the_status() {
    let f = Fixture::new();
    let progress = SyncProgress {
        phase: ProgressPhase::Syncing,
        done: 1,
        total: 3,
        path: "a.md".into(),
        ..SyncProgress::default()
    };
    f.runner.set_result(result(move |options| {
        (options.on_progress.as_ref().unwrap())(&progress);
        SyncReport::default()
    }));
    // Progress goes to progress_changed, not status_changed (the UI throttles it).
    let seen = Rc::new(RefCell::new(Vec::<SyncStatus>::new()));
    let (s, sc) = (seen.clone(), f.scheduler.clone());
    f.scheduler
        .on_progress_changed(Box::new(move || s.borrow_mut().push(sc.status())));
    f.scheduler.sync_now(None, SyncTrigger::Manual);
    let seen = seen.borrow();
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].progress.as_ref().unwrap().path, "a.md");
    assert_eq!(seen[0].state, SyncState::Syncing);
    for s in f.statuses.borrow().iter() {
        assert!(s.progress.is_none()); // never through status_changed
    }
    assert!(f.scheduler.status().progress.is_none());
}

#[test]
fn status_changed_is_emitted() {
    let f = Fixture::new();
    f.scheduler.start();
    assert!(!f.statuses.borrow().is_empty());
    let before = f.statuses.borrow().len();
    f.timers.advance(0);
    assert!(f.statuses.borrow().len() > before);
    assert_eq!(sync_state_name(f.scheduler.state()), "idle");
    assert_eq!(sync_state_name(SyncState::Offline), "offline");
    f.scheduler.stop();
}

#[test]
fn held_back_deletions_ask_for_confirmation() {
    let f = Fixture::new();
    f.runner.set_result(result(|_| SyncReport {
        uploaded: 1,
        needs_confirmation: true,
        pending_deletions: vec![
            SyncChange {
                path: "a.md".into(),
                action: SyncAction::DeleteLocal,
            },
            SyncChange {
                path: "b.md".into(),
                action: SyncAction::DeleteRemote,
            },
        ],
        ..SyncReport::default()
    }));
    let (r, done) = answer();
    f.scheduler.sync_now(done, SyncTrigger::Manual);
    assert!(matches!(*r.borrow(), Some(Some(_)))); // the run completed; only the deletions wait
    let s = f.scheduler.status();
    assert_eq!(s.state, SyncState::Error);
    assert_eq!(s.last_error_code, "needs-confirmation");
    assert!(s.last_error.contains('2'));
    assert_eq!(s.last_report.unwrap().pending_deletions.len(), 2);
    assert!(!f.runner.last_options.borrow().confirm_deletions);
}

#[test]
fn confirming_deletions_applies_to_one_run_only() {
    let f = Fixture::new();
    f.scheduler.sync_now_confirming_deletions(None);
    assert_eq!(f.runner.calls(), 1);
    assert!(f.runner.last_options.borrow().confirm_deletions);
    assert_eq!(f.scheduler.state(), SyncState::Disabled);
    f.scheduler.sync_now(None, SyncTrigger::Manual);
    assert_eq!(f.runner.calls(), 2);
    assert!(!f.runner.last_options.borrow().confirm_deletions);
    // Offline: the confirmation is dropped, never used by a later automatic run.
    f.online.set(false);
    f.scheduler.sync_now_confirming_deletions(None);
    assert_eq!(f.runner.calls(), 2);
    f.online.set(true);
    f.scheduler.sync_now(None, SyncTrigger::Manual);
    assert_eq!(f.runner.calls(), 3);
    assert!(!f.runner.last_options.borrow().confirm_deletions);
}

#[test]
fn confirming_during_a_run_syncs_again_after_it() {
    let f = Fixture::new();
    f.runner.auto_complete.set(false);
    f.scheduler.sync_now(None, SyncTrigger::Manual);
    assert_eq!(f.runner.calls(), 1);
    let (r, done) = answer();
    f.scheduler.sync_now_confirming_deletions(done);
    assert_eq!(f.runner.calls(), 1);
    f.runner.release();
    assert_eq!(f.runner.calls(), 2);
    assert!(f.runner.last_options.borrow().confirm_deletions);
    assert!(r.borrow().is_none());
    f.runner.release();
    assert!(matches!(*r.borrow(), Some(Some(_))));
}

#[test]
fn starting_over_applies_to_one_run_only() {
    let f = Fixture::new();
    f.scheduler.sync_now_starting_over(None);
    assert_eq!(f.runner.calls(), 1);
    {
        let o = f.runner.last_options.borrow();
        assert!(o.start_over);
        assert!(!o.confirm_deletions);
        assert_eq!(o.trigger, SyncTrigger::Manual);
    }
    f.scheduler.sync_now(None, SyncTrigger::Manual);
    assert_eq!(f.runner.calls(), 2);
    assert!(!f.runner.last_options.borrow().start_over);
    // Offline: dropped, never used by a later automatic run.
    f.online.set(false);
    f.scheduler.sync_now_starting_over(None);
    assert_eq!(f.runner.calls(), 2);
    f.online.set(true);
    f.scheduler.sync_now(None, SyncTrigger::Manual);
    assert_eq!(f.runner.calls(), 3);
    assert!(!f.runner.last_options.borrow().start_over);
}

#[test]
fn starting_over_during_a_run_syncs_again_after_it() {
    let f = Fixture::new();
    f.runner.auto_complete.set(false);
    f.scheduler.sync_now(None, SyncTrigger::Manual);
    assert_eq!(f.runner.calls(), 1);
    assert!(!f.runner.last_options.borrow().start_over);
    let (r, done) = answer();
    f.scheduler.sync_now_starting_over(done);
    assert_eq!(f.runner.calls(), 1);
    f.runner.release();
    assert_eq!(f.runner.calls(), 2);
    assert!(f.runner.last_options.borrow().start_over);
    assert!(r.borrow().is_none());
    f.runner.release();
    assert!(matches!(*r.borrow(), Some(Some(_))));
}

// ---- Triggers, run_finished, retry status, stall watchdog ------------------------------------

fn last_trigger(f: &Fixture) -> SyncTrigger {
    f.runner.last_options.borrow().trigger
}

#[test]
fn reports_why_each_run_started() {
    let f = Fixture::with(300_000, 20_000);
    let started = Rc::new(RefCell::new(Vec::new()));
    let s = started.clone();
    f.scheduler
        .on_run_started(Box::new(move |t| s.borrow_mut().push(t)));
    f.scheduler.start();
    f.timers.advance(0);
    assert_eq!(last_trigger(&f), SyncTrigger::Start);
    assert_eq!(f.scheduler.status().trigger, SyncTrigger::Start);
    f.timers.advance(300_000);
    assert_eq!(last_trigger(&f), SyncTrigger::Timer);
    f.scheduler.notify_local_change();
    f.timers.advance(20_000);
    assert_eq!(last_trigger(&f), SyncTrigger::LocalChange);
    f.scheduler.network_online();
    assert_eq!(last_trigger(&f), SyncTrigger::NetworkBack);
    f.timers.advance(61_000);
    f.scheduler.set_app_active(true);
    assert_eq!(last_trigger(&f), SyncTrigger::Foreground);
    f.scheduler.notify_local_change();
    f.scheduler.set_app_active(false);
    assert_eq!(last_trigger(&f), SyncTrigger::Background);
    f.scheduler.sync_now(None, SyncTrigger::Manual);
    assert_eq!(last_trigger(&f), SyncTrigger::Manual);
    f.scheduler.sync_now_confirming_deletions(None);
    assert_eq!(last_trigger(&f), SyncTrigger::Confirmation);
    f.runner.set_result(result(|_| {
        failed_report(WebDavErrorCode::Timeout, 0, "PROPFIND timed out")
    }));
    f.scheduler.sync_now(None, SyncTrigger::Manual);
    f.runner.set_result(None);
    f.timers.advance(30_000);
    assert_eq!(last_trigger(&f), SyncTrigger::Retry);
    assert_eq!(started.borrow().len() as i32, f.runner.calls());
    assert_eq!(started.borrow()[0], SyncTrigger::Start);
    f.scheduler.stop();
}

#[test]
fn a_change_during_a_run_re_runs_as_an_edit() {
    let f = Fixture::with(300_000, 20_000);
    f.runner.auto_complete.set(false);
    f.scheduler.start();
    f.timers.advance(0);
    f.scheduler.notify_local_change();
    f.runner.release();
    f.timers.advance(20_000);
    assert_eq!(f.runner.calls(), 2);
    assert_eq!(last_trigger(&f), SyncTrigger::LocalChange);
    f.scheduler.stop();
}

#[test]
fn run_finished_for_every_run() {
    let f = Fixture::new();
    let finished = Rc::new(RefCell::new(Vec::<(SyncReport, bool)>::new()));
    let fi = finished.clone();
    f.scheduler.on_run_finished(Box::new(move |r, stalled| {
        fi.borrow_mut().push((r.clone(), stalled))
    }));
    let synced = Rc::new(Cell::new(0));
    let s = synced.clone();
    f.scheduler.on_synced(Box::new(move |_| s.set(s.get() + 1)));
    // ok
    f.scheduler.sync_now(None, SyncTrigger::Manual);
    // failed
    f.runner.set_result(result(|_| {
        failed_report(WebDavErrorCode::Auth, 401, "HTTP 401")
    }));
    f.scheduler.sync_now(None, SyncTrigger::Manual);
    // refused
    f.runner.set_result(result(|_| SyncReport {
        sync_error: SyncError::new(SyncErrorCode::LocalEmpty, "pusto"),
        ..SyncReport::default()
    }));
    f.scheduler.sync_now(None, SyncTrigger::Manual);
    // cancelled
    f.runner.set_result(None);
    f.runner.auto_complete.set(false);
    f.scheduler.sync_now(None, SyncTrigger::Manual);
    f.runner.finish_cancelled();
    let finished = finished.borrow();
    assert_eq!(finished.len(), 4);
    assert_eq!(synced.get(), 1);
    assert!(!finished[0].0.failed());
    assert!(finished[1].0.remote_error.is(WebDavErrorCode::Auth));
    assert!(finished[2].0.sync_error.is(SyncErrorCode::LocalEmpty));
    assert!(finished[3].0.cancelled);
    assert!(finished.iter().all(|(_, stalled)| !stalled));
}

#[test]
fn retry_status_and_failure_count() {
    let f = Fixture::with(300_000, 20_000);
    f.runner.set_result(result(|_| {
        failed_report(WebDavErrorCode::Network, 0, "Host chmura.invalid not found")
    }));
    f.scheduler.start();
    f.timers.advance(0);
    let s = f.scheduler.status();
    assert!(s.retrying);
    assert_eq!(s.failures, 1);
    assert_eq!(s.next_sync, Some(f.timers.t() + 30_000));
    f.timers.advance(30_000);
    let s = f.scheduler.status();
    assert!(s.retrying);
    assert_eq!(s.failures, 2);
    assert_eq!(s.next_sync, Some(f.timers.t() + 60_000));
    f.runner.set_result(None);
    f.timers.advance(60_000);
    let s = f.scheduler.status();
    assert!(!s.retrying);
    assert_eq!(s.failures, 0);
    assert!(s.run_started.is_none());
    f.scheduler.stop();
    assert!(!f.scheduler.status().retrying);
}

#[test]
fn no_poll_timer_while_idle() {
    let f = Fixture::new();
    assert_eq!(f.timers.count(), 0);
    f.scheduler.sync_now(None, SyncTrigger::Manual); // not started: no periodic timer either
    assert_eq!(f.timers.count(), 0);
    f.runner.auto_complete.set(false);
    f.scheduler.sync_now(None, SyncTrigger::Manual);
    assert_eq!(f.timers.count(), 1); // the stall poll, only while running
    assert!(f.scheduler.status().run_started.is_some());
    f.runner.release();
    assert_eq!(f.timers.count(), 0);
}

fn activity(run_number: i32, idle_ms: i64, in_flight: i32, waiting: &[&str]) -> SyncActivity {
    SyncActivity {
        running: true,
        run_number,
        idle_ms,
        requests_in_flight: in_flight,
        waiting_for: waiting.iter().map(|s| s.to_string()).collect(),
    }
}

#[test]
fn detects_a_stall_and_the_recovery() {
    let f = Fixture::new();
    let lines = Rc::new(RefCell::new(Vec::<String>::new()));
    let l = lines.clone();
    f.scheduler.on_log(Box::new(move |_, line: &str| {
        l.borrow_mut().push(line.to_owned())
    }));
    f.runner.auto_complete.set(false);
    f.scheduler.set_stall_threshold(20_000);
    f.scheduler.set_stall_limit(180_000);
    f.scheduler.set_stall_poll_interval(2_000);
    f.scheduler.sync_now(None, SyncTrigger::Manual);
    *f.runner.act.borrow_mut() = activity(7, 5_000, 1, &["PROPFIND Dziennik/"]);
    f.timers.advance(2_000);
    assert!(!f.scheduler.status().stalled);
    let before = f.statuses.borrow().len();
    f.runner.act.borrow_mut().idle_ms = 25_000;
    f.timers.advance(2_000);
    let s = f.scheduler.status();
    assert!(s.stalled);
    assert_eq!(s.stalled_ms, 25_000);
    assert_eq!(s.waiting_for, vec!["PROPFIND Dziennik/".to_owned()]);
    assert!(f.statuses.borrow().len() > before);
    assert_eq!(s.state, SyncState::Syncing);
    f.runner.act.borrow_mut().idle_ms = 27_000;
    f.timers.advance(2_000);
    assert_eq!(f.scheduler.status().stalled_ms, 27_000);
    f.runner.act.borrow_mut().idle_ms = 300;
    f.timers.advance(2_000);
    assert!(!f.scheduler.status().stalled);
    // The heartbeat after 30 s of running.
    f.timers.advance(24_000);
    f.runner.release();
    let all = lines.borrow().join("\n");
    assert_eq!(
        all.matches("#7 no answer from the server for 25 s (waiting for: PROPFIND Dziennik/)")
            .count(),
        1
    );
    assert!(
        all.contains("#7 the server answered again after 27 s"),
        "{all}"
    );
    assert!(all.contains("#7 still running after 30.0 s"), "{all}");
    assert!(!f.scheduler.status().stalled);
    assert_eq!(f.runner.cancels.get(), 0);
}

#[test]
fn the_watchdog_stops_a_stuck_run() {
    let f = Fixture::with(300_000, 20_000);
    f.runner.auto_complete.set(false);
    let flags = Rc::new(RefCell::new(Vec::new()));
    let fl = flags.clone();
    f.scheduler
        .on_run_finished(Box::new(move |_, stalled| fl.borrow_mut().push(stalled)));
    f.scheduler.set_stall_limit(60_000);
    f.scheduler.start();
    f.timers.advance(0);
    assert_eq!(f.runner.calls(), 1);
    // The run ends only after the watchdog asked (open requests time out).
    f.runner.cancel_completes.set(false);
    *f.runner.act.borrow_mut() = activity(3, 61_000, 2, &["GET a.md", "GET b.md"]);
    f.timers.advance(2_000);
    assert_eq!(f.runner.cancels.get(), 1);
    assert!(f.scheduler.status().abandoning);
    assert_eq!(f.scheduler.state(), SyncState::Syncing);
    f.timers.advance(2_000);
    assert_eq!(f.runner.cancels.get(), 1); // asked once
    f.runner.finish_cancelled();
    let s = f.scheduler.status();
    assert_eq!(s.state, SyncState::Error);
    assert_eq!(s.last_error_code, "stalled");
    assert!(s.last_error.contains("61 s"), "{}", s.last_error);
    assert!(!s.abandoning);
    assert!(!s.stalled);
    assert!(s.retrying);
    assert_eq!(s.failures, 1);
    assert_eq!(*flags.borrow(), vec![true]);
    // Retried with the back-off; a good run clears it.
    f.runner.auto_complete.set(true);
    *f.runner.act.borrow_mut() = SyncActivity::default();
    f.timers.advance(30_000);
    assert_eq!(f.runner.calls(), 2);
    assert_eq!(last_trigger(&f), SyncTrigger::Retry);
    assert_eq!(f.scheduler.state(), SyncState::Idle);
    assert!(f.scheduler.status().last_error_code.is_empty());
    f.scheduler.stop();
}

#[test]
fn the_watchdog_can_be_off() {
    let f = Fixture::new();
    f.runner.auto_complete.set(false);
    f.scheduler.set_stall_limit(0);
    f.scheduler.sync_now(None, SyncTrigger::Manual);
    *f.runner.act.borrow_mut() = activity(1, 10_000_000, 1, &[]);
    f.timers.advance(10_000);
    assert_eq!(f.runner.cancels.get(), 0);
    assert!(f.scheduler.status().stalled);
    f.runner.release();
}

#[test]
fn logs_go_to_the_sink_with_levels() {
    let f = Fixture::new();
    let lines = Rc::new(RefCell::new(Vec::<(Level, String)>::new()));
    let l = lines.clone();
    f.scheduler.on_log(Box::new(move |level, line: &str| {
        l.borrow_mut().push((level, line.to_owned()))
    }));
    f.scheduler.network_offline();
    f.scheduler.network_offline(); // once per change
    f.scheduler.network_online();
    assert_eq!(
        *lines.borrow(),
        vec![
            (Level::Info, "network: offline".to_owned()),
            (Level::Info, "network: online".to_owned())
        ]
    );
}
