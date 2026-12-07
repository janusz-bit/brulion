//! Remote MCP server supervisor (`src/app/shell/mcpserversupervisor.{h,cpp}`, docs/CLI.md
//! "Remote MCP server"): runs `brulion-cli --compact --vault <v> mcp serve --port <p> ...` in the
//! background while the desktop app runs, parses its single-line JSON startup announcement,
//! streams stderr into a bounded log, handles permanent startup refusals, and restarts unexpected
//! exits with exponential backoff (`1s, 2s, 4s ... 60s`), giving up after 5 consecutive failures
//! without ever reaching `running`.

use std::cell::RefCell;
use std::fmt;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

use brulion_host::Clock;
use brulion_qt::from_utf8;
use brulion_qtjson::{Value, parse};
use brulion_tr::tr;

use crate::serverprocess::{ProcessHost, SpawnSpec, SpawnedProcess};

/// Maximum stderr log lines kept in [`McpServerSupervisor::log`].
pub const MAX_LOG_LINES: usize = 50;
/// Default listen port for the remote MCP server.
pub const DEFAULT_MCP_PORT: i32 = 8780;

const STABLE_MS: u64 = 60_000;
const FIRST_DELAY_MS: i64 = 1_000;
const MAX_DELAY_MS: i64 = 60_000;

/// Configuration for [`McpServerSupervisor`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpConfig {
    pub enabled: bool,
    /// Open notebook folder (`""` = none open).
    pub vault: String,
    pub port: i32,
    /// Public HTTPS URL (`""` = local `http://127.0.0.1:<port>`).
    pub public_url: String,
    pub read_only: bool,
    /// Path to the sign-in password file (`""` = not set).
    pub password_file: String,
}

impl Default for McpConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            vault: String::new(),
            port: DEFAULT_MCP_PORT,
            public_url: String::new(),
            read_only: false,
            password_file: String::new(),
        }
    }
}

/// Signals emitted by [`McpServerSupervisor`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum McpServerEvent {
    Changed,
    LogChanged,
}

/// Pure backoff delay (ms) before the next restart after `failures` consecutive exits:
/// `1000 * 2^failures`, capped at `60000`.
pub fn restart_delay_ms(failures: i32) -> i32 {
    let mut delay = FIRST_DELAY_MS;
    for _ in 0..failures.max(0) {
        if delay >= MAX_DELAY_MS {
            break;
        }
        delay *= 2;
    }
    delay.min(MAX_DELAY_MS) as i32
}

/// Pure CLI arguments after the program prefix for `config`.
pub fn mcp_arguments(config: &McpConfig) -> Vec<String> {
    let mut args = vec![
        "--compact".to_owned(),
        "--vault".to_owned(),
        config.vault.clone(),
        "mcp".to_owned(),
        "serve".to_owned(),
        "--port".to_owned(),
        config.port.to_string(),
    ];
    if !config.password_file.is_empty() {
        args.push("--password-file".to_owned());
        args.push(config.password_file.clone());
    }
    let url = config.public_url.trim();
    if !url.is_empty() {
        args.push("--public-url".to_owned());
        args.push(url.to_owned());
    }
    if config.read_only {
        args.push("--read-only".to_owned());
    }
    args
}

/// File-existence predicate lent by the host (defaults to `Path::new(p).exists()`).
pub type FileExistsFn = Box<dyn Fn(&str) -> bool>;
/// Clipboard sink lent by the host (optional).
pub type ClipboardFn = Box<dyn Fn(&str) -> bool>;

/// Background supervisor for `brulion-cli mcp serve`.
pub struct McpServerSupervisor {
    host: Rc<RefCell<dyn ProcessHost>>,
    clock: Arc<dyn Clock>,
    file_exists: FileExistsFn,
    clipboard: Option<ClipboardFn>,
    config: McpConfig,
    program: Vec<String>,
    current: Option<SpawnedProcess>,
    out_buf: Vec<u8>,
    err_buf: Vec<u8>,
    saw_first_line: bool,
    refused: bool,
    state: String,
    endpoint: String,
    error: String,
    last_words: String,
    log: Vec<String>,
    running_since_ms: Option<u64>,
    failures: i32,
    restart_at_ms: Option<u64>,
    test_delay_ms: i32,
    events: Vec<McpServerEvent>,
}

impl fmt::Debug for McpServerSupervisor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("McpServerSupervisor")
            .field("state", &self.state)
            .field("endpoint", &self.endpoint)
            .field("error", &self.error)
            .field("failures", &self.failures)
            .field("log_len", &self.log.len())
            .finish_non_exhaustive()
    }
}

impl McpServerSupervisor {
    pub fn new(host: Rc<RefCell<dyn ProcessHost>>, clock: Arc<dyn Clock>) -> Self {
        Self {
            host,
            clock,
            file_exists: Box::new(|p| Path::new(p).exists()),
            clipboard: None,
            config: McpConfig::default(),
            program: Vec::new(),
            current: None,
            out_buf: Vec::new(),
            err_buf: Vec::new(),
            saw_first_line: false,
            refused: false,
            state: "off".to_owned(),
            endpoint: String::new(),
            error: String::new(),
            last_words: String::new(),
            log: Vec::new(),
            running_since_ms: None,
            failures: 0,
            restart_at_ms: None,
            test_delay_ms: 0,
            events: Vec::new(),
        }
    }

    pub fn available(&self) -> bool {
        self.host.borrow().can_run()
    }

    pub fn set_file_exists(&mut self, check: impl Fn(&str) -> bool + 'static) {
        self.file_exists = Box::new(check);
    }

    pub fn set_clipboard(&mut self, clipboard: impl Fn(&str) -> bool + 'static) {
        self.clipboard = Some(Box::new(clipboard));
    }

    pub fn set_program(&mut self, program: Vec<String>) {
        if self.program == program {
            return;
        }
        self.program = program;
        self.stop_process();
        self.apply();
    }

    pub fn program(&self) -> &[String] {
        &self.program
    }

    pub fn set_config(&mut self, config: McpConfig) {
        if self.config == config {
            return;
        }
        self.config = config;
        self.failures = 0;
        self.stop_process();
        self.apply();
    }

    pub fn config(&self) -> &McpConfig {
        &self.config
    }

    pub fn restart(&mut self) {
        self.failures = 0;
        self.stop_process();
        self.apply();
    }

    /// Stop the running process and clear any pending restart timer (e.g. on shutdown).
    pub fn shutdown(&mut self) {
        self.restart_at_ms = None;
        self.stop_process();
    }

    pub fn copy(&self, text: &str) -> bool {
        if text.is_empty() {
            return false;
        }
        self.clipboard.as_ref().is_some_and(|cb| cb(text))
    }

    pub fn state(&self) -> &str {
        &self.state
    }

    pub fn endpoint(&self) -> &str {
        &self.endpoint
    }

    pub fn reachable(&self) -> bool {
        self.endpoint.starts_with("https://")
    }

    pub fn error(&self) -> &str {
        &self.error
    }

    pub fn log(&self) -> &[String] {
        &self.log
    }

    pub fn process_id(&self) -> i64 {
        self.current
            .filter(|p| self.host.borrow().is_running(p.handle))
            .map_or(0, |p| p.pid)
    }

    pub fn current_handle(&self) -> Option<u64> {
        self.current.map(|p| p.handle)
    }

    pub fn set_restart_delay_for_tests(&mut self, ms: i32) {
        self.test_delay_ms = ms;
    }

    pub fn next_timer_ms(&self) -> Option<u64> {
        self.restart_at_ms
            .map(|at| at.saturating_sub(self.clock.monotonic_ms()))
    }

    pub fn take_events(&mut self) -> Vec<McpServerEvent> {
        std::mem::take(&mut self.events)
    }

    fn wanted(&self) -> bool {
        self.config.enabled && !self.config.vault.is_empty() && !self.program.is_empty()
    }

    fn apply(&mut self) {
        self.restart_at_ms = None;
        if !self.config.enabled || self.program.is_empty() {
            self.set_state("off", "");
            return;
        }
        if self.config.vault.is_empty() {
            let msg = tr!(
                "brulion::shell::McpServerSupervisor",
                "Open a notebook first."
            );
            self.set_state("failed", &msg);
            return;
        }
        if self.config.password_file.is_empty() || !(self.file_exists)(&self.config.password_file) {
            let msg = tr!(
                "brulion::shell::McpServerSupervisor",
                "Set a password first."
            );
            self.set_state("failed", &msg);
            return;
        }
        self.start_process();
    }

    fn start_process(&mut self) {
        if !self.host.borrow().can_run() {
            self.set_state("off", "");
            return;
        }
        self.stop_process();
        self.out_buf.clear();
        self.err_buf.clear();
        self.saw_first_line = false;
        self.refused = false;
        self.last_words.clear();
        self.endpoint.clear();
        self.running_since_ms = None;

        let program = self.program[0].clone();
        let mut args = self.program[1..].to_vec();
        args.extend(mcp_arguments(&self.config));

        self.set_state("starting", "");
        log::info!(
            "mcp serve: starting for {} on port {}",
            self.config.vault,
            self.config.port
        );
        let spawned = self.host.borrow_mut().spawn(SpawnSpec {
            program: program.clone(),
            arguments: args,
            environment: None,
        });
        match spawned {
            Ok(proc) => {
                self.current = Some(proc);
            }
            Err(why) => {
                self.fail_to_start(&program, &why);
            }
        }
    }

    fn fail_to_start(&mut self, program: &str, why: &str) {
        log::warn!("mcp serve: {program} cannot be started: {why}");
        let file_name = Path::new(program)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(program);
        let msg = tr!(
            "brulion::shell::McpServerSupervisor",
            "%1 cannot be started: %2",
            file_name,
            why
        );
        self.current = None;
        self.set_state("failed", &msg);
    }

    fn stop_process(&mut self) {
        if let Some(proc) = self.current.take() {
            let running = self.host.borrow().is_running(proc.handle);
            if running {
                self.host.borrow_mut().terminate(proc.handle);
                if self.host.borrow().is_running(proc.handle) {
                    self.host.borrow_mut().kill(proc.handle);
                }
                log::info!("mcp serve: stopped");
            }
        }
        self.endpoint.clear();
    }

    pub fn on_stdout(&mut self, handle: u64, bytes: &[u8]) {
        if self.current.is_none_or(|p| p.handle != handle) {
            return;
        }
        self.out_buf.extend_from_slice(bytes);
        self.drain_stdout();
    }

    pub fn on_stderr(&mut self, handle: u64, bytes: &[u8]) {
        if self.current.is_none_or(|p| p.handle != handle) {
            return;
        }
        self.err_buf.extend_from_slice(bytes);
        self.drain_stderr();
    }

    pub fn on_failed_to_start(&mut self, handle: u64, why: &str) {
        if self.current.is_none_or(|p| p.handle != handle) {
            return;
        }
        let prog = self.program.first().cloned().unwrap_or_default();
        self.fail_to_start(&prog, why);
    }

    pub fn on_exited(&mut self, handle: u64, exit_code: i32, crashed: bool) {
        if self.current.is_none_or(|p| p.handle != handle) {
            return;
        }
        self.drain_stderr();
        self.drain_stdout();
        let ran = self.state == "running";
        let stable = ran
            && self
                .running_since_ms
                .is_some_and(|since| self.clock.monotonic_ms().saturating_sub(since) >= STABLE_MS);
        self.current = None;
        self.endpoint.clear();
        if self.refused {
            let err = self.error.clone();
            self.set_state("failed", &err);
            return;
        }
        let why = if crashed {
            tr!(
                "brulion::shell::McpServerSupervisor",
                "The server stopped unexpectedly."
            )
        } else if self.last_words.is_empty() {
            tr!(
                "brulion::shell::McpServerSupervisor",
                "The server stopped (exit code %1).",
                exit_code
            )
        } else {
            self.last_words.clone()
        };
        log::warn!(
            "mcp serve: ended ({}, exit code {})",
            if crashed { "crashed" } else { "exited" },
            exit_code
        );
        if !ran && self.failures >= 5 {
            self.set_state("failed", &why);
            return;
        }
        if stable {
            self.failures = 0;
        }
        let delay = if self.test_delay_ms > 0 {
            self.test_delay_ms
        } else {
            restart_delay_ms(self.failures)
        };
        self.failures += 1;
        self.restart_at_ms = Some(self.clock.monotonic_ms().saturating_add(delay as u64));
        self.set_state("waiting", &why);
    }

    /// Drive the restart backoff timer when due.
    pub fn on_tick(&mut self) {
        let now = self.clock.monotonic_ms();
        if let Some(at) = self.restart_at_ms
            && now >= at
        {
            self.restart_at_ms = None;
            if self.wanted() {
                self.start_process();
            }
        }
    }

    fn drain_stdout(&mut self) {
        if self.saw_first_line {
            self.out_buf.clear();
            return;
        }
        let Some(end) = self.out_buf.iter().position(|&b| b == b'\n') else {
            if self.out_buf.len() > 1024 * 1024 {
                self.out_buf.clear();
            }
            return;
        };
        self.saw_first_line = true;
        let line: Vec<u8> = self.out_buf[..end].to_vec();
        self.out_buf.clear();
        if let Ok(Value::Object(first)) = parse(&line) {
            if first.value("ok").to_bool() {
                self.endpoint = first
                    .value("result")
                    .as_object()
                    .map(|r| r.value("endpoint").to_qstring())
                    .unwrap_or_default();
                self.running_since_ms = Some(self.clock.monotonic_ms());
                log::info!("mcp serve: running at {}", self.endpoint);
                self.set_state("running", "");
                return;
            }
            let why = first
                .value("error")
                .as_object()
                .map(|e| e.value("message").to_qstring())
                .unwrap_or_default();
            self.refused = true;
            self.error = if why.is_empty() {
                tr!(
                    "brulion::shell::McpServerSupervisor",
                    "The server did not start."
                )
            } else {
                why
            };
            log::warn!("mcp serve: refused to start: {}", self.error);
            return;
        }
        self.refused = true;
        self.error = tr!(
            "brulion::shell::McpServerSupervisor",
            "The server did not start."
        );
        log::warn!("mcp serve: refused to start: {}", self.error);
    }

    fn drain_stderr(&mut self) {
        while let Some(end) = self.err_buf.iter().position(|&b| b == b'\n') {
            let raw: Vec<u8> = self.err_buf[..end].to_vec();
            self.err_buf.drain(..=end);
            let line = from_utf8(&raw).trim().to_owned();
            if !line.is_empty() {
                self.add_log(line);
            }
        }
        if self.err_buf.len() > 64 * 1024 {
            self.err_buf.clear();
        }
    }

    fn add_log(&mut self, line: String) {
        log::info!("mcp serve: {line}");
        self.last_words = line.clone();
        self.log.push(line);
        while self.log.len() > MAX_LOG_LINES {
            self.log.remove(0);
        }
        self.events.push(McpServerEvent::LogChanged);
    }

    fn set_state(&mut self, state: &str, error: &str) {
        if self.state == state && self.error == error {
            return;
        }
        self.state = state.to_owned();
        self.error = error.to_owned();
        self.events.push(McpServerEvent::Changed);
    }
}
