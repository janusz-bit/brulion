//! Startup synchronization gate and cold-start timing.
//!
//! `.setup(...)` opens (and indexes) the active notebook on a background thread while the window
//! and its WebView load, then manages every runtime state on the main thread (`lib.rs`,
//! `finish_setup`). Until then no command may run: [`StartupGate`] is registered on
//! `tauri::Builder` before `.setup(...)`, and the app's invoke handler queues every IPC command
//! that arrives early ([`StartupGate::run_when_ready`]); the queue runs in order on the main thread
//! as the gate opens. Async code that needs the state can also [`wait_ready`].
//!
//! The gate opens as soon as every runtime state is managed: [`open_gate_and_defer`] runs the
//! queued commands first and only then hands the startup work that can wait (the webhook, MCP and
//! Chat Hooks servers, the device publisher) to a thread of its own, so neither the queued
//! `app.bootstrap` nor the main thread waits for it.
//!
//! [`StartupTimeline`] times the phases of the setup and [`log_first_bootstrap`] the first
//! `app.bootstrap`; both log one line (docs/TAURI.md "The cold start"). The `startup: setup:`
//! line keeps its phase names; finer lines (`startup: backend:`, `startup: after-ready:`,
//! `startup: services:`) break its longer phases down.

#![forbid(unsafe_code)]

use std::future::poll_fn;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::task::{Poll, Waker};
use std::time::{Duration, Instant};

use tauri::{AppHandle, Manager, Runtime};

const PHASE_PENDING: u8 = 0;
const PHASE_READY: u8 = 1;
const PHASE_FAILED: u8 = 2;

#[derive(Debug, Clone, PartialEq, Eq)]
enum GateState {
    Pending,
    Ready,
    Failed(String),
}

/// Work queued by [`StartupGate::run_when_ready`], run in order once the gate opens or fails.
type Deferred = Box<dyn FnOnce(Result<(), String>) + Send + 'static>;

struct GateInner {
    state: GateState,
    wakers: Vec<Waker>,
    deferred: Vec<Deferred>,
    /// When the first work was queued, for the startup log.
    first_deferred_at: Option<Instant>,
}

/// Async barrier coordinating `.setup(...)` state registration with incoming Tauri IPC commands.
#[derive(Clone)]
pub struct StartupGate {
    phase: Arc<AtomicU8>,
    inner: Arc<Mutex<GateInner>>,
}

impl Default for StartupGate {
    fn default() -> Self {
        Self::new()
    }
}

impl StartupGate {
    /// Creates a new gate in the pending state.
    pub fn new() -> Self {
        Self {
            phase: Arc::new(AtomicU8::new(PHASE_PENDING)),
            inner: Arc::new(Mutex::new(GateInner {
                state: GateState::Pending,
                wakers: Vec::new(),
                deferred: Vec::new(),
                first_deferred_at: None,
            })),
        }
    }

    /// Creates a RAII guard for `.setup(...)`.
    ///
    /// Call [`StartupGuard::mark_ready`] once all `app.manage(...)` registrations have completed.
    /// If the guard is dropped before `mark_ready`, all waiters wake with a startup failure error.
    pub fn begin_setup(&self) -> StartupGuard {
        StartupGuard {
            gate: self.clone(),
            completed: false,
        }
    }

    /// Marks startup ready, wakes every waiting command and runs the queued
    /// [`StartupGate::run_when_ready`] work in the order it was queued, on this thread.
    pub fn mark_ready(&self) {
        self.finish(GateState::Ready, PHASE_READY);
    }

    /// Marks startup failed, wakes every waiting command with `reason` and hands it to the queued
    /// [`StartupGate::run_when_ready`] work.
    pub fn mark_failed(&self, reason: impl Into<String>) {
        self.finish(GateState::Failed(reason.into()), PHASE_FAILED);
    }

    fn finish(&self, state: GateState, phase: u8) {
        let result = match &state {
            GateState::Failed(reason) => Err(reason.clone()),
            _ => Ok(()),
        };
        let (wakers, deferred, first_deferred_at) = {
            let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if !matches!(inner.state, GateState::Pending) {
                return;
            }
            inner.state = state;
            self.phase.store(phase, Ordering::Release);
            (
                std::mem::take(&mut inner.wakers),
                std::mem::take(&mut inner.deferred),
                inner.first_deferred_at.take(),
            )
        };
        if let Some(first) = first_deferred_at {
            emit(&format!(
                "startup: {} command(s) arrived before the notebook was open; the first waited {}",
                deferred.len(),
                format_ms(first.elapsed())
            ));
        }
        for waker in wakers {
            waker.wake();
        }
        for work in deferred {
            work(result.clone());
        }
    }

    /// Whether `.setup(...)` has finished managing every runtime state.
    pub fn is_ready(&self) -> bool {
        self.phase.load(Ordering::Acquire) == PHASE_READY
    }

    /// Runs `work` at once when the gate has opened (or failed), otherwise queues it to run, in
    /// the order queued, on the thread that opens the gate. `work` gets the gate's outcome.
    ///
    /// The app's invoke handler queues every IPC command that arrives while the notebook is still
    /// being opened in the background (see `lib.rs`), so no command meets unmanaged state.
    pub fn run_when_ready(&self, work: impl FnOnce(Result<(), String>) + Send + 'static) {
        let result = {
            let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            match &inner.state {
                GateState::Pending => {
                    inner.first_deferred_at.get_or_insert_with(Instant::now);
                    inner.deferred.push(Box::new(work));
                    return;
                }
                GateState::Ready => Ok(()),
                GateState::Failed(reason) => Err(reason.clone()),
            }
        };
        work(result);
    }

    /// Waits until `.setup(...)` finishes managing state.
    ///
    /// Once ready, this performs a single atomic load without locking.
    pub async fn wait_ready(&self) -> Result<(), String> {
        if self.phase.load(Ordering::Acquire) == PHASE_READY {
            return Ok(());
        }
        poll_fn(|cx| {
            let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            match &inner.state {
                GateState::Ready => Poll::Ready(Ok(())),
                GateState::Failed(msg) => Poll::Ready(Err(msg.clone())),
                GateState::Pending => {
                    if !inner.wakers.iter().any(|w| w.will_wake(cx.waker())) {
                        inner.wakers.push(cx.waker().clone());
                    }
                    Poll::Pending
                }
            }
        })
        .await
    }
}

/// RAII guard ensuring [`StartupGate`] never stays pending if `.setup(...)` exits early or panics.
pub struct StartupGuard {
    gate: StartupGate,
    completed: bool,
}

impl StartupGuard {
    /// Marks backend initialization as complete and disarms the failure-on-drop fallback.
    pub fn mark_ready(mut self) {
        self.completed = true;
        self.gate.mark_ready();
    }
}

impl Drop for StartupGuard {
    fn drop(&mut self) {
        if !self.completed {
            self.gate.mark_failed(
                "Application startup did not finish initializing backend state".to_owned(),
            );
        }
    }
}

/// Commands that only read/update pre-setup window startup state and must not wait for the
/// notebook to finish opening (so the themed first frame can paint and reveal the window while a
/// large notebook indexes on the background thread).
pub const PRE_GATE_COMMANDS: &[&str] = &["desktop_get_startup_theme", "desktop_mark_first_paint"];

/// Whether `command` may run before `.setup(...)` has finished opening the notebook.
pub fn is_pre_gate_command(command: &str) -> bool {
    PRE_GATE_COMMANDS.contains(&command)
}

/// Wraps the app's invoke handler so that a command arriving before `.setup(...)` has managed
/// every runtime state is queued on the [`StartupGate`] and run, in arrival order, on the main
/// thread as the gate opens (or rejected with the reason when the setup failed). Once the gate is
/// open a command goes straight to `handler`, as before.
pub fn gated_handler<R, F>(
    handler: F,
) -> impl Fn(tauri::ipc::Invoke<R>) -> bool + Send + Sync + 'static
where
    R: Runtime,
    F: Fn(tauri::ipc::Invoke<R>) -> bool + Send + Sync + 'static,
{
    let handler = Arc::new(handler);
    move |invoke| {
        if is_pre_gate_command(invoke.message.command()) {
            return handler(invoke);
        }
        let gate = invoke
            .message
            .webview()
            .state::<StartupGate>()
            .inner()
            .clone();
        if gate.is_ready() {
            return handler(invoke);
        }
        let handler = Arc::clone(&handler);
        gate.run_when_ready(move |outcome| {
            let resolver = invoke.resolver.clone();
            match outcome {
                Ok(()) => {
                    let command = invoke.message.command().to_owned();
                    if !handler(invoke) {
                        resolver.reject(format!("Command {command} not found"));
                    }
                }
                Err(reason) => resolver.reject(reason),
            }
        });
        true
    }
}

/// Startup work [`open_gate_and_defer`] hands to a thread of its own.
type DeferredWork = Box<dyn FnOnce() + Send + 'static>;

/// Opens the startup gate (running every command queued meanwhile, in order, on this thread),
/// marks `queued-commands` on `timeline`, then runs `deferred` on a new thread named
/// `thread_name` — after the queued commands, never before them, and never holding up the caller
/// (the main thread in `finish_setup`). Returns whether `deferred` got its own thread; when no
/// thread can be started it runs here instead, late but not lost.
pub fn open_gate_and_defer(
    guard: StartupGuard,
    timeline: &mut StartupTimeline,
    thread_name: &str,
    deferred: impl FnOnce() + Send + 'static,
) -> bool {
    guard.mark_ready();
    timeline.mark("queued-commands");
    // The closure goes to the thread through a slot, so it is still here to run in place when
    // the thread cannot be started.
    let slot: Arc<Mutex<Option<DeferredWork>>> = Arc::new(Mutex::new(Some(Box::new(deferred))));
    let for_thread = Arc::clone(&slot);
    let spawned = std::thread::Builder::new()
        .name(thread_name.to_owned())
        .spawn(move || {
            let work = for_thread.lock().unwrap_or_else(|e| e.into_inner()).take();
            if let Some(work) = work {
                work();
            }
        });
    match spawned {
        Ok(_) => true,
        Err(e) => {
            log::warn!("cannot start the {thread_name} thread, running its work in place: {e}");
            let work = slot.lock().unwrap_or_else(|e| e.into_inner()).take();
            if let Some(work) = work {
                work();
            }
            false
        }
    }
}

/// Awaits [`StartupGate`] when managed on `app`.
///
/// If no gate is managed (for example in isolated unit tests), returns `Ok(())` immediately.
pub async fn wait_ready<R: Runtime>(app: &AppHandle<R>) -> Result<(), String> {
    let gate = app.try_state::<StartupGate>().map(|s| s.inner().clone());
    if let Some(gate) = gate {
        gate.wait_ready().await?;
    }
    Ok(())
}

/// Time the process started its Tauri run, set by [`mark_process_start`] at the top of `run()`.
static PROCESS_START: OnceLock<Instant> = OnceLock::new();

/// Set once the first `app.bootstrap` RPC has been answered, so only the cold start is logged.
static FIRST_BOOTSTRAP_LOGGED: AtomicBool = AtomicBool::new(false);

/// Records when the app process started (idempotent; the first call wins).
pub fn mark_process_start() -> Instant {
    *PROCESS_START.get_or_init(Instant::now)
}

/// Time since [`mark_process_start`] (or since the first call of this function, if never marked).
pub fn since_process_start() -> Duration {
    mark_process_start().elapsed()
}

/// Named phases of `.setup(...)`, timed one after another and logged as one line, so a slow cold
/// start (Android especially) shows which step took the time (docs/PERFORMANCE.md, "Cold start").
#[derive(Debug)]
pub struct StartupTimeline {
    started: Instant,
    last: Instant,
    phases: Vec<(&'static str, Duration)>,
    offset: Option<Duration>,
}

impl Default for StartupTimeline {
    fn default() -> Self {
        Self::new()
    }
}

impl StartupTimeline {
    /// Starts timing now.
    pub fn new() -> Self {
        let now = Instant::now();
        Self {
            started: now,
            last: now,
            phases: Vec::new(),
            offset: None,
        }
    }

    /// Notes how long after the process start the timeline began (shown in the summary).
    pub fn set_offset(&mut self, offset: Duration) {
        self.offset = Some(offset);
    }

    /// Ends the current phase as `name` (the time since the previous mark or the start).
    pub fn mark(&mut self, name: &'static str) {
        let now = Instant::now();
        self.phases
            .push((name, now.saturating_duration_since(self.last)));
        self.last = now;
    }

    /// The phases recorded so far, in order.
    pub fn phases(&self) -> &[(&'static str, Duration)] {
        &self.phases
    }

    /// The names of the phases recorded so far, in order.
    pub fn phase_names(&self) -> Vec<&'static str> {
        self.phases.iter().map(|(name, _)| *name).collect()
    }

    /// Total time since [`StartupTimeline::new`] up to the last mark.
    pub fn total(&self) -> Duration {
        self.last.saturating_duration_since(self.started)
    }

    /// One line: `label: phase 12.3 ms, other 0.4 ms; total 12.7 ms`.
    pub fn summary(&self, label: &str) -> String {
        let parts: Vec<String> = self
            .phases
            .iter()
            .map(|(name, d)| format!("{name} {}", format_ms(*d)))
            .collect();
        let started = self
            .offset
            .map(|d| format!(" (began {} after start)", format_ms(d)))
            .unwrap_or_default();
        format!(
            "{label}: {}; total {}{started}",
            parts.join(", "),
            format_ms(self.total())
        )
    }

    /// Logs [`StartupTimeline::summary`] (diagnostics log and stderr).
    pub fn log(&self, label: &str) {
        emit(&self.summary(label));
    }
}

/// A startup timing line goes to the diagnostics log (Settings → Logs, exported logs) and, once
/// per start, to stderr, where info lines otherwise do not go (a terminal, the journal, CI logs).
pub fn emit(line: &str) {
    log::info!("{line}");
    eprintln!("[brulion INFO startup] {line}");
}

fn format_ms(d: Duration) -> String {
    format!("{:.1} ms", d.as_secs_f64() * 1000.0)
}

/// Logs how long the first `app.bootstrap` took: since the process started, waiting for the
/// startup gate and the dispatch itself. Later bootstraps (a reload) are not logged. Returns the
/// line when it was logged.
pub fn log_first_bootstrap(gate_wait: Duration, dispatch: Duration) -> Option<String> {
    if FIRST_BOOTSTRAP_LOGGED.swap(true, Ordering::AcqRel) {
        return None;
    }
    let line = format!(
        "startup: first app.bootstrap answered {} after start (waited for setup {}, dispatch {})",
        format_ms(since_process_start()),
        format_ms(gate_wait),
        format_ms(dispatch)
    );
    emit(&line);
    Some(line)
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;

    use super::*;

    #[test]
    fn waiter_blocks_until_setup_guard_marks_ready() {
        let gate = StartupGate::new();
        let guard = gate.begin_setup();
        let finished = Arc::new(AtomicBool::new(false));

        let gate_for_waiter = gate.clone();
        let finished_for_waiter = Arc::clone(&finished);
        let handle = tauri::async_runtime::spawn(async move {
            let res = gate_for_waiter.wait_ready().await;
            finished_for_waiter.store(true, Ordering::Release);
            res
        });

        // Give the spawned task time to park on the pending gate.
        std::thread::sleep(Duration::from_millis(25));
        assert!(
            !finished.load(Ordering::Acquire),
            "waiter should remain parked until setup finishes managing backend state"
        );

        guard.mark_ready();

        let res = tauri::async_runtime::block_on(handle).expect("waiter task should not panic");
        assert_eq!(res, Ok(()));
        assert!(finished.load(Ordering::Acquire));

        // Fast path after ready completes immediately.
        let fast = tauri::async_runtime::block_on(gate.wait_ready());
        assert_eq!(fast, Ok(()));
    }

    #[test]
    fn dropping_guard_without_mark_ready_unblocks_waiters_with_error() {
        let gate = StartupGate::new();
        let guard = gate.begin_setup();

        let gate_for_waiter = gate.clone();
        let handle = tauri::async_runtime::spawn(async move { gate_for_waiter.wait_ready().await });

        std::thread::sleep(Duration::from_millis(20));
        drop(guard);

        let res = tauri::async_runtime::block_on(handle).expect("waiter task should not panic");
        assert!(
            res.is_err(),
            "dropping setup guard early must wake waiters with an error instead of deadlocking"
        );
    }

    #[test]
    fn timeline_records_phases_in_order_and_sums_them() {
        let mut timeline = StartupTimeline::new();
        std::thread::sleep(Duration::from_millis(3));
        timeline.mark("config");
        timeline.mark("backend");
        let names: Vec<&str> = timeline.phases().iter().map(|(n, _)| *n).collect();
        assert_eq!(names, ["config", "backend"]);
        assert!(timeline.phases()[0].1 >= Duration::from_millis(3));
        let sum: Duration = timeline.phases().iter().map(|(_, d)| *d).sum();
        assert_eq!(sum, timeline.total());
        let line = timeline.summary("startup: setup");
        assert!(line.starts_with("startup: setup: config "), "{line}");
        assert!(line.contains(", backend "), "{line}");
        assert!(line.contains("; total "), "{line}");
        assert!(line.ends_with(" ms"), "{line}");
        timeline.set_offset(Duration::from_millis(250));
        assert!(
            timeline
                .summary("startup: setup")
                .ends_with("(began 250.0 ms after start)")
        );
    }

    #[test]
    fn only_the_first_bootstrap_is_logged() {
        mark_process_start();
        let first = log_first_bootstrap(Duration::from_millis(5), Duration::from_millis(7));
        let line = first.expect("the first bootstrap is logged");
        assert!(line.contains("waited for setup 5.0 ms"), "{line}");
        assert!(line.contains("dispatch 7.0 ms"), "{line}");
        assert_eq!(
            log_first_bootstrap(Duration::ZERO, Duration::ZERO),
            None,
            "a reload's bootstrap is not a cold start"
        );
    }

    #[test]
    fn work_queued_before_ready_runs_in_order_when_the_gate_opens() {
        let gate = StartupGate::new();
        let guard = gate.begin_setup();
        let log = Arc::new(Mutex::new(Vec::new()));
        for n in 0..3 {
            let log = Arc::clone(&log);
            gate.run_when_ready(move |res| log.lock().unwrap().push((n, res)));
        }
        assert!(!gate.is_ready());
        assert!(
            log.lock().unwrap().is_empty(),
            "nothing may run while setup still manages state"
        );
        guard.mark_ready();
        assert!(gate.is_ready());
        assert_eq!(
            *log.lock().unwrap(),
            vec![(0, Ok(())), (1, Ok(())), (2, Ok(()))]
        );

        // Once open, work runs at once.
        let ran = Arc::new(AtomicBool::new(false));
        let ran2 = Arc::clone(&ran);
        gate.run_when_ready(move |res| {
            assert_eq!(res, Ok(()));
            ran2.store(true, Ordering::Release);
        });
        assert!(ran.load(Ordering::Acquire));
    }

    #[test]
    fn deferred_startup_work_runs_after_the_queued_commands_on_a_thread_of_its_own() {
        let gate = StartupGate::new();
        let guard = gate.begin_setup();
        let order = Arc::new(Mutex::new(Vec::<String>::new()));
        let caller = std::thread::current().id();
        for n in 0..2 {
            let order = Arc::clone(&order);
            gate.run_when_ready(move |res| {
                assert_eq!(res, Ok(()));
                order.lock().unwrap().push(format!("command {n}"));
            });
        }
        let mut timeline = StartupTimeline::new();
        timeline.mark("services");
        let (done_tx, done_rx) = std::sync::mpsc::channel();
        let order_for_deferred = Arc::clone(&order);
        let gate_for_deferred = gate.clone();
        // The deferred work blocks until the caller has returned, so it cannot have run inline.
        let (release_tx, release_rx) = std::sync::mpsc::channel::<()>();
        let spawned =
            open_gate_and_defer(guard, &mut timeline, "brulion-test-deferred", move || {
                let _ = release_rx.recv_timeout(Duration::from_secs(5));
                let thread = std::thread::current();
                order_for_deferred.lock().unwrap().push(format!(
                    "deferred on {} (gate open: {})",
                    thread.name().unwrap_or_default(),
                    gate_for_deferred.is_ready()
                ));
                done_tx.send(thread.id()).unwrap();
            });
        assert!(spawned, "the deferred work gets a thread of its own");
        assert!(gate.is_ready(), "the gate is open when the caller goes on");
        assert_eq!(
            *order.lock().unwrap(),
            ["command 0", "command 1"],
            "the queued commands ran before the caller went on, and the deferred work did not"
        );
        assert_eq!(timeline.phase_names(), ["services", "queued-commands"]);
        release_tx.send(()).unwrap();
        let ran_on = done_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("the deferred work ran");
        assert_ne!(
            ran_on, caller,
            "the deferred work never runs on the caller's thread"
        );
        assert_eq!(
            *order.lock().unwrap(),
            [
                "command 0",
                "command 1",
                "deferred on brulion-test-deferred (gate open: true)"
            ]
        );
    }

    #[test]
    fn a_sub_timeline_logs_its_own_label_and_phases() {
        let mut backend = StartupTimeline::new();
        for phase in [
            "legacy-import",
            "shell-config",
            "open-notebook",
            "asset-scopes",
        ] {
            backend.mark(phase);
        }
        let line = backend.summary("startup: backend");
        assert!(
            line.starts_with("startup: backend: legacy-import "),
            "{line}"
        );
        assert!(line.contains(", open-notebook "), "{line}");
        assert!(
            !line.contains("startup: setup"),
            "a detail line never reads as the setup line the desktop E2E test parses: {line}"
        );
        assert_eq!(
            backend.phase_names(),
            [
                "legacy-import",
                "shell-config",
                "open-notebook",
                "asset-scopes"
            ]
        );
    }

    #[test]
    fn queued_work_learns_that_setup_failed() {
        let gate = StartupGate::new();
        let guard = gate.begin_setup();
        let seen = Arc::new(Mutex::new(None));
        let seen2 = Arc::clone(&seen);
        gate.run_when_ready(move |res| *seen2.lock().unwrap() = Some(res));
        drop(guard);
        let res = seen.lock().unwrap().clone().expect("queued work ran");
        assert!(res.is_err());
        assert!(!gate.is_ready());
    }

    #[test]
    fn pre_gate_commands_only_allow_startup_window_handshakes() {
        assert!(is_pre_gate_command("desktop_get_startup_theme"));
        assert!(is_pre_gate_command("desktop_mark_first_paint"));
        assert!(!is_pre_gate_command("rpc"));
        assert!(!is_pre_gate_command("show_main_window"));
        assert!(!is_pre_gate_command("desktop_get_settings"));
    }
}
