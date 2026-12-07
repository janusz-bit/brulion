//! Supervised background server process (`src/app/shell/serverprocess.{h,cpp}`): starts a
//! long-running `brulion-cli` server, reads its first stdout JSON announcement
//! (`{"ok": true, "result": {...}}`), streams stderr log lines, restarts with configurable backoff
//! after crashes/transient exits, and shuts down cleanly (`close_stdin` → `terminate` → `kill`)
//! while serialising restarts behind any still-stopping predecessor so the port is free first.
//!
//! Pure state machine over a narrow [`ProcessHost`] trait and [`brulion_host::Clock`]: no direct
//! process spawning or timer threads inside this crate.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fmt;
use std::rc::Rc;
use std::sync::Arc;

use brulion_host::Clock;
use brulion_qt::{from_utf8, left};
use brulion_qtjson::{Object, Value, parse};
use brulion_tr::tr;

/// Maximum bytes buffered before a newline on stdout/stderr (or accumulated as early output).
const MAX_LINE_BYTES: usize = 64 * 1024;

/// Default backoff schedule in milliseconds (1 s, 2 s, 5 s, 10 s, 30 s).
pub const DEFAULT_RETRY_DELAYS_MS: &[u64] = &[1_000, 2_000, 5_000, 10_000, 30_000];
/// Default run duration (ms) after announcement that resets the backoff schedule.
pub const DEFAULT_STABLE_MS: u64 = 60_000;
/// Default grace period (ms) between closing stdin, terminating, and killing.
pub const DEFAULT_STOP_MS: u64 = 5_000;

/// Lifecycle state of a [`ServerProcess`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ServerState {
    Stopped,
    Starting,
    Running,
    Waiting,
    Failed,
}

/// Process launch specification passed to [`ProcessHost::spawn`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpawnSpec {
    pub program: String,
    pub arguments: Vec<String>,
    /// Explicit environment when `Some`; `None` means inherit the host process environment.
    pub environment: Option<BTreeMap<String, String>>,
}

/// Handle returned by [`ProcessHost::spawn`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SpawnedProcess {
    pub handle: u64,
    pub pid: i64,
}

/// Narrow host interface for streaming child processes (implemented over Tauri/tokio, Qt
/// `QProcess`, or [`FakeProcessHost`] in tests).
pub trait ProcessHost {
    /// Whether this host platform can spawn child processes (`false` on WASM/Android).
    fn can_run(&self) -> bool {
        true
    }

    /// Snapshot of the host's current environment (used when `prepare` modifies it).
    fn system_environment(&self) -> BTreeMap<String, String> {
        BTreeMap::new()
    }

    /// Start a child process. Return `Err(message)` when the program cannot be started
    /// (`QProcess::FailedToStart`).
    fn spawn(&mut self, spec: SpawnSpec) -> Result<SpawnedProcess, String>;

    /// Close the child's stdin pipe (`--stop-on-eof`).
    fn close_stdin(&mut self, handle: u64);

    /// Ask the child to exit gracefully (`SIGTERM` / `WM_CLOSE`).
    fn terminate(&mut self, handle: u64);

    /// Forcefully kill the child (`SIGKILL`).
    fn kill(&mut self, handle: u64);

    /// Whether the process is still alive (not yet reported exited).
    fn is_running(&self, handle: u64) -> bool;
}

/// Signals emitted by [`ServerProcess`] (drained via [`ServerProcess::take_events`]).
#[derive(Debug, Clone, PartialEq)]
pub enum ServerProcessEvent {
    StateChanged(ServerState),
    Announced(Object),
    LogLine(String),
}

/// Strip a leading `"YYYY-MM-DD HH:MM:SS "` timestamp prefix from a server log line.
pub fn without_time(line: &str) -> String {
    let b = line.as_bytes();
    if b.len() >= 20
        && b[0..4].iter().all(u8::is_ascii_digit)
        && b[4] == b'-'
        && b[5..7].iter().all(u8::is_ascii_digit)
        && b[7] == b'-'
        && b[8..10].iter().all(u8::is_ascii_digit)
        && b[10] == b' '
        && b[11..13].iter().all(u8::is_ascii_digit)
        && b[13] == b':'
        && b[14..16].iter().all(u8::is_ascii_digit)
        && b[16] == b':'
        && b[17..19].iter().all(u8::is_ascii_digit)
        && b[19] == b' '
    {
        line[20..].to_owned()
    } else {
        line.to_owned()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StopStage {
    WaitingEof,
    Terminated,
    Killed,
}

#[derive(Debug, Clone, Copy)]
struct StoppingProcess {
    handle: u64,
    stage: StopStage,
    deadline_ms: u64,
}

/// Type alias for environment preparation hooks run before every spawn.
pub type PrepareEnv = Box<dyn FnMut(&mut BTreeMap<String, String>)>;

/// Supervised background server process (`src/app/shell/serverprocess.h`).
pub struct ServerProcess {
    name: String,
    host: Rc<RefCell<dyn ProcessHost>>,
    clock: Arc<dyn Clock>,
    program: String,
    arguments: Vec<String>,
    environment: Option<BTreeMap<String, String>>,
    prepare: Option<PrepareEnv>,
    delays_ms: Vec<u64>,
    stable_ms: u64,
    stop_ms: u64,

    state: ServerState,
    current: Option<SpawnedProcess>,
    stopping: Option<StoppingProcess>,
    pending_start: bool,
    retry_at_ms: Option<u64>,

    out_buf: Vec<u8>,
    early_buf: Vec<u8>,
    err_buf: Vec<u8>,
    announced: bool,
    announcement: Object,
    error: String,
    error_code: String,
    last_error_line: String,
    started_at_ms: u64,
    failures: usize,
    events: Vec<ServerProcessEvent>,
}

impl fmt::Debug for ServerProcess {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ServerProcess")
            .field("name", &self.name)
            .field("program", &self.program)
            .field("state", &self.state)
            .field("announced", &self.announced)
            .field("error", &self.error)
            .field("error_code", &self.error_code)
            .field("failures", &self.failures)
            .finish_non_exhaustive()
    }
}

impl ServerProcess {
    pub fn new(
        name: impl Into<String>,
        host: Rc<RefCell<dyn ProcessHost>>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            name: name.into(),
            host,
            clock,
            program: String::new(),
            arguments: Vec::new(),
            environment: None,
            prepare: None,
            delays_ms: DEFAULT_RETRY_DELAYS_MS.to_vec(),
            stable_ms: DEFAULT_STABLE_MS,
            stop_ms: DEFAULT_STOP_MS,
            state: ServerState::Stopped,
            current: None,
            stopping: None,
            pending_start: false,
            retry_at_ms: None,
            out_buf: Vec::new(),
            early_buf: Vec::new(),
            err_buf: Vec::new(),
            announced: false,
            announcement: Object::new(),
            error: String::new(),
            error_code: String::new(),
            last_error_line: String::new(),
            started_at_ms: 0,
            failures: 0,
            events: Vec::new(),
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn set_program(&mut self, program: impl Into<String>, arguments: Vec<String>) {
        self.program = program.into();
        self.arguments = arguments;
    }

    pub fn program(&self) -> &str {
        &self.program
    }

    pub fn arguments(&self) -> &[String] {
        &self.arguments
    }

    pub fn set_environment(&mut self, env: BTreeMap<String, String>) {
        self.environment = Some(env);
    }

    pub fn clear_environment(&mut self) {
        self.environment = None;
    }

    pub fn set_prepare(&mut self, prepare: Option<PrepareEnv>) {
        self.prepare = prepare;
    }

    pub fn set_retry_delays(&mut self, delays_ms: Vec<u64>) {
        self.delays_ms = delays_ms;
    }

    pub fn set_stable_ms(&mut self, ms: u64) {
        self.stable_ms = ms;
    }

    pub fn set_stop_ms(&mut self, ms: u64) {
        self.stop_ms = ms;
    }

    pub fn state(&self) -> ServerState {
        self.state
    }

    pub fn active(&self) -> bool {
        matches!(
            self.state,
            ServerState::Starting | ServerState::Running | ServerState::Waiting
        )
    }

    pub fn announcement(&self) -> &Object {
        &self.announcement
    }

    pub fn error(&self) -> &str {
        &self.error
    }

    pub fn error_code(&self) -> &str {
        &self.error_code
    }

    pub fn process_id(&self) -> i64 {
        self.current.map_or(0, |p| p.pid)
    }

    pub fn current_handle(&self) -> Option<u64> {
        self.current.map(|p| p.handle)
    }

    pub fn stopping_handle(&self) -> Option<u64> {
        self.stopping.map(|s| s.handle)
    }

    /// Remaining milliseconds until the next retry launch (`0` unless `State::Waiting`).
    pub fn retry_in_ms(&self) -> u64 {
        if self.state != ServerState::Waiting {
            return 0;
        }
        let Some(at) = self.retry_at_ms else {
            return 0;
        };
        at.saturating_sub(self.clock.monotonic_ms())
    }

    /// Milliseconds until the host should next call [`Self::on_tick`] (retry or stop escalation).
    pub fn next_timer_ms(&self) -> Option<u64> {
        let now = self.clock.monotonic_ms();
        let mut earliest: Option<u64> = None;
        if let Some(at) = self.retry_at_ms {
            let rem = at.saturating_sub(now);
            earliest = Some(earliest.map_or(rem, |e| e.min(rem)));
        }
        if let Some(stopping) = self.stopping
            && stopping.stage != StopStage::Killed
        {
            let rem = stopping.deadline_ms.saturating_sub(now);
            earliest = Some(earliest.map_or(rem, |e| e.min(rem)));
        }
        earliest
    }

    /// Drain queued events in order.
    pub fn take_events(&mut self) -> Vec<ServerProcessEvent> {
        std::mem::take(&mut self.events)
    }

    fn set_state(&mut self, state: ServerState) {
        if self.state == state {
            return;
        }
        self.state = state;
        self.events.push(ServerProcessEvent::StateChanged(state));
    }

    pub fn start(&mut self) {
        self.halt();
        self.failures = 0;
        self.error.clear();
        self.error_code.clear();
        if !self.host.borrow().can_run() {
            self.launch();
            return;
        }
        if let Some(stopping) = self.stopping {
            let still_running = self.host.borrow().is_running(stopping.handle);
            if still_running {
                self.pending_start = true;
                self.set_state(ServerState::Starting);
                return;
            }
            self.stopping = None;
        }
        self.launch();
    }

    pub fn stop(&mut self) {
        let was = self.state != ServerState::Stopped;
        self.pending_start = false;
        self.halt();
        self.failures = 0;
        self.error.clear();
        self.error_code.clear();
        if was {
            log::info!("{}: stopped", self.name);
        }
        self.set_state(ServerState::Stopped);
    }

    fn halt(&mut self) {
        self.retry_at_ms = None;
        let current = self.current.take();
        self.announcement = Object::new();
        self.announced = false;
        let Some(proc) = current else {
            return;
        };
        let running = self.host.borrow().is_running(proc.handle);
        if !running {
            return;
        }
        self.host.borrow_mut().close_stdin(proc.handle);
        self.stopping = Some(StoppingProcess {
            handle: proc.handle,
            stage: StopStage::WaitingEof,
            deadline_ms: self.clock.monotonic_ms().saturating_add(self.stop_ms),
        });
    }

    fn launch(&mut self) {
        self.retry_at_ms = None;
        if !self.host.borrow().can_run() {
            self.error = tr!("brulion::shell::ServerProcess", "Programs cannot run here");
            self.set_state(ServerState::Failed);
            return;
        }
        if self.program.is_empty() {
            self.error = tr!(
                "brulion::shell::ServerProcess",
                "No brulion-cli was found to run it"
            );
            self.set_state(ServerState::Failed);
            return;
        }
        self.out_buf.clear();
        self.early_buf.clear();
        self.err_buf.clear();
        self.last_error_line.clear();
        self.announced = false;
        self.announcement = Object::new();

        let env = if let Some(prepare) = self.prepare.as_mut() {
            let mut env = self
                .environment
                .clone()
                .unwrap_or_else(|| self.host.borrow().system_environment());
            prepare(&mut env);
            Some(env)
        } else {
            self.environment.clone()
        };

        let spec = SpawnSpec {
            program: self.program.clone(),
            arguments: self.arguments.clone(),
            environment: env,
        };
        self.started_at_ms = self.clock.monotonic_ms();
        log::info!(
            "{}: starting {} {}",
            self.name,
            self.program,
            self.arguments.join(" ")
        );
        self.set_state(ServerState::Starting);
        let spawned = self.host.borrow_mut().spawn(spec);
        match spawned {
            Ok(proc) => {
                self.current = Some(proc);
            }
            Err(why) => {
                self.fail_to_start(&why);
            }
        }
    }

    fn fail_to_start(&mut self, why: &str) {
        self.error = tr!(
            "brulion::shell::ServerProcess",
            "%1 did not start: %2",
            self.program,
            why
        );
        log::warn!("{}: {}", self.name, self.error);
        self.current = None;
        self.set_state(ServerState::Failed);
    }

    /// Deliver a chunk of stdout bytes from the process `handle`.
    pub fn on_stdout(&mut self, handle: u64, bytes: &[u8]) {
        if self.current.is_none_or(|p| p.handle != handle) {
            return;
        }
        self.out_buf.extend_from_slice(bytes);
        self.drain_stdout();
    }

    /// Deliver a chunk of stderr bytes from the process `handle`.
    pub fn on_stderr(&mut self, handle: u64, bytes: &[u8]) {
        if self.current.is_none_or(|p| p.handle != handle) {
            return;
        }
        self.err_buf.extend_from_slice(bytes);
        self.drain_stderr();
    }

    /// Report an asynchronous `FailedToStart` error for `handle`.
    pub fn on_failed_to_start(&mut self, handle: u64, why: &str) {
        if self.current.is_none_or(|p| p.handle != handle) {
            return;
        }
        self.fail_to_start(why);
    }

    /// Report that process `handle` exited with `exit_code` (or `crashed`).
    pub fn on_exited(&mut self, handle: u64, exit_code: i32, crashed: bool) {
        if self.stopping.is_some_and(|s| s.handle == handle) {
            self.stopping = None;
            if std::mem::take(&mut self.pending_start) {
                self.launch();
            }
            return;
        }
        if self.current.is_none_or(|p| p.handle != handle) {
            return;
        }
        self.drain_stdout();
        self.drain_stderr();
        if self.error.is_empty() && !self.announced {
            let mut combined = Vec::with_capacity(self.early_buf.len() + self.out_buf.len());
            combined.extend_from_slice(&self.early_buf);
            combined.extend_from_slice(&self.out_buf);
            if let Ok(Value::Object(root)) = parse(&combined)
                && let Some(err) = root.value("error").as_object()
            {
                self.error = err.value("message").to_qstring();
                self.error_code = err.value("code").to_qstring();
            }
        }
        self.current = None;
        self.announcement = Object::new();
        let ran_long = self.announced
            && self.clock.monotonic_ms().saturating_sub(self.started_at_ms) >= self.stable_ms;
        self.announced = false;
        if self.error.is_empty() {
            self.error = if !self.last_error_line.is_empty() {
                self.last_error_line.clone()
            } else if crashed {
                tr!("brulion::shell::ServerProcess", "it crashed")
            } else {
                tr!(
                    "brulion::shell::ServerProcess",
                    "it ended (exit code %1)",
                    exit_code
                )
            };
        }
        // Exit code 2 (usage error) or 7 (refusal): permanent failure.
        if !crashed && (exit_code == 2 || exit_code == 7) {
            log::warn!("{}: refused to start: {}", self.name, self.error);
            self.set_state(ServerState::Failed);
            return;
        }
        self.failures = if ran_long { 1 } else { self.failures + 1 };
        let delay = if self.delays_ms.is_empty() {
            5_000
        } else {
            let idx = (self.failures - 1).min(self.delays_ms.len() - 1);
            self.delays_ms[idx]
        };
        log::warn!(
            "{}: ended ({}), starting again in {} s",
            self.name,
            self.error,
            delay / 1000
        );
        self.retry_at_ms = Some(self.clock.monotonic_ms().saturating_add(delay));
        self.set_state(ServerState::Waiting);
    }

    /// Drive retry and stop-escalation timers according to the current monotonic clock.
    pub fn on_tick(&mut self) {
        let now = self.clock.monotonic_ms();
        if let Some(mut stopping) = self.stopping {
            if !self.host.borrow().is_running(stopping.handle) {
                self.stopping = None;
                if std::mem::take(&mut self.pending_start) {
                    self.launch();
                }
            } else if now >= stopping.deadline_ms {
                match stopping.stage {
                    StopStage::WaitingEof => {
                        self.host.borrow_mut().terminate(stopping.handle);
                        stopping.stage = StopStage::Terminated;
                        stopping.deadline_ms = now.saturating_add(self.stop_ms);
                        self.stopping = Some(stopping);
                    }
                    StopStage::Terminated => {
                        self.host.borrow_mut().kill(stopping.handle);
                        stopping.stage = StopStage::Killed;
                        self.stopping = Some(stopping);
                    }
                    StopStage::Killed => {}
                }
            }
        }
        if let Some(retry_at) = self.retry_at_ms
            && now >= retry_at
        {
            self.retry_at_ms = None;
            self.launch();
        }
    }

    fn drain_stdout(&mut self) {
        while let Some(nl) = self.out_buf.iter().position(|&b| b == b'\n') {
            let raw_line: Vec<u8> = self.out_buf[..nl].to_vec();
            if !self.announced && self.early_buf.len() < MAX_LINE_BYTES {
                self.early_buf.extend_from_slice(&self.out_buf[..=nl]);
            }
            self.out_buf.drain(..=nl);
            let trimmed = trim_ascii_bytes(&raw_line);
            if self.announced || trimmed.is_empty() {
                continue;
            }
            if let Ok(Value::Object(obj)) = parse(trimmed) {
                if obj.value("ok").to_bool() {
                    self.announced = true;
                    self.announcement =
                        obj.value("result").as_object().cloned().unwrap_or_default();
                    self.error.clear();
                    self.error_code.clear();
                    log::info!(
                        "{}: serving {}",
                        self.name,
                        self.announcement.value("url").to_qstring()
                    );
                    self.set_state(ServerState::Running);
                    self.events
                        .push(ServerProcessEvent::Announced(self.announcement.clone()));
                } else if obj.contains_key("error")
                    && let Some(err) = obj.value("error").as_object()
                {
                    self.error = err.value("message").to_qstring();
                    self.error_code = err.value("code").to_qstring();
                }
            }
        }
        if self.out_buf.len() > MAX_LINE_BYTES {
            self.out_buf.clear();
        }
    }

    fn drain_stderr(&mut self) {
        while let Some(nl) = self.err_buf.iter().position(|&b| b == b'\n') {
            let raw_line: Vec<u8> = self.err_buf[..nl].to_vec();
            self.err_buf.drain(..=nl);
            let decoded = from_utf8(&raw_line);
            let line = without_time(decoded.trim());
            if line.is_empty() {
                continue;
            }
            self.last_error_line = left(&line, 300).to_owned();
            log::info!("{}: {line}", self.name);
            self.events.push(ServerProcessEvent::LogLine(line));
        }
        if self.err_buf.len() > MAX_LINE_BYTES {
            self.err_buf.clear();
        }
    }
}

fn trim_ascii_bytes(bytes: &[u8]) -> &[u8] {
    let is_ws = |b: &u8| matches!(b, b' ' | b'\t' | b'\r' | b'\n' | b'\x0b' | b'\x0c');
    let start = bytes.iter().position(|b| !is_ws(b)).unwrap_or(bytes.len());
    let end = bytes
        .iter()
        .rposition(|b| !is_ws(b))
        .map_or(start, |e| e + 1);
    &bytes[start..end]
}

/// Recorded launch + lifecycle state inside [`FakeProcessHost`].
#[derive(Debug, Clone)]
pub struct FakeProcess {
    pub handle: u64,
    pub pid: i64,
    pub spec: SpawnSpec,
    pub running: bool,
    pub stdin_closed: bool,
    pub terminated: bool,
    pub killed: bool,
}

/// In-memory [`ProcessHost`] double for unit tests.
#[derive(Debug)]
pub struct FakeProcessHost {
    pub can_run: bool,
    pub system_env: BTreeMap<String, String>,
    pub next_handle: u64,
    pub fail_next_spawn: Option<String>,
    pub processes: Vec<FakeProcess>,
}

impl Default for FakeProcessHost {
    fn default() -> Self {
        Self::new()
    }
}

impl FakeProcessHost {
    pub fn new() -> Self {
        Self {
            can_run: true,
            system_env: BTreeMap::new(),
            next_handle: 1,
            fail_next_spawn: None,
            processes: Vec::new(),
        }
    }

    pub fn last(&self) -> Option<&FakeProcess> {
        self.processes.last()
    }

    pub fn get(&self, handle: u64) -> Option<&FakeProcess> {
        self.processes.iter().find(|p| p.handle == handle)
    }

    pub fn mark_exited(&mut self, handle: u64) {
        if let Some(p) = self.processes.iter_mut().find(|p| p.handle == handle) {
            p.running = false;
        }
    }
}

impl ProcessHost for FakeProcessHost {
    fn can_run(&self) -> bool {
        self.can_run
    }

    fn system_environment(&self) -> BTreeMap<String, String> {
        self.system_env.clone()
    }

    fn spawn(&mut self, spec: SpawnSpec) -> Result<SpawnedProcess, String> {
        if let Some(err) = self.fail_next_spawn.take() {
            return Err(err);
        }
        let handle = self.next_handle;
        self.next_handle += 1;
        let pid = 10_000 + handle as i64;
        self.processes.push(FakeProcess {
            handle,
            pid,
            spec,
            running: true,
            stdin_closed: false,
            terminated: false,
            killed: false,
        });
        Ok(SpawnedProcess { handle, pid })
    }

    fn close_stdin(&mut self, handle: u64) {
        if let Some(p) = self.processes.iter_mut().find(|p| p.handle == handle) {
            p.stdin_closed = true;
        }
    }

    fn terminate(&mut self, handle: u64) {
        if let Some(p) = self.processes.iter_mut().find(|p| p.handle == handle) {
            p.terminated = true;
        }
    }

    fn kill(&mut self, handle: u64) {
        if let Some(p) = self.processes.iter_mut().find(|p| p.handle == handle) {
            p.killed = true;
            p.running = false;
        }
    }

    fn is_running(&self, handle: u64) -> bool {
        self.processes
            .iter()
            .find(|p| p.handle == handle)
            .is_some_and(|p| p.running)
    }
}
