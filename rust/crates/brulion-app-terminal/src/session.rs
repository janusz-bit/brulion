//! One terminal of the Code mode's terminal panel (`src/app/terminal/terminalsession.{h,cpp}`):
//! a program on a pseudo-terminal ([`PtyTransport`]) or on another computer
//! ([`brulion_acp::RemoteTerminal`]) and the emulator its output goes through
//! ([`brulion_term::Terminal`]).

use std::cell::RefCell;
use std::fmt;
use std::rc::{Rc, Weak};
use std::sync::atomic::{AtomicU64, Ordering};

use brulion_acp::{HttpHandle, RemoteTerminal, RemoteTerminalOpen, TerminalEvent};
use brulion_qurl::Url;
use brulion_term::{Event as TermEvent, Terminal, encode_paste, encode_text};
use brulion_tr::tr;
use brulion_util::strings::utf16_len;

use crate::host::{PtyEvent, PtyStart, PtyTransport, TerminalHost, TerminalPlatform};
use crate::shell::{is_appimage_variable, shell_kind, shell_launch};

/// Maximum UTF-16 code units for a fallback title derived from the command.
pub const MAX_TITLE_LENGTH: usize = 80;
/// Delay (ms) before checking whether a foreground job is running after input or output.
pub const BUSY_CHECK_DELAY_MS: u64 = 120;
/// Polling interval (ms) while a foreground job is busy.
pub const BUSY_POLL_INTERVAL_MS: u64 = 2000;
/// Output arriving within this many ms of `start()` is ignored for the activity mark (shell prompt).
pub const QUIET_START_MS: u64 = 500;
/// Default terminal grid width, height and scrollback limit.
pub const DEFAULT_COLUMNS: usize = 80;
pub const DEFAULT_ROWS: usize = 24;
pub const DEFAULT_SCROLLBACK: i32 = 5000;

static NEXT_SESSION_ID: AtomicU64 = AtomicU64::new(1);

/// Unique identifier for a [`TerminalSession`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SessionId(pub u64);

impl SessionId {
    fn next() -> Self {
        Self(NEXT_SESSION_ID.fetch_add(1, Ordering::Relaxed))
    }
}

/// Shared handle to a [`TerminalSession`].
pub type SessionHandle = Rc<RefCell<TerminalSession>>;

/// Non-owning handle to a [`TerminalSession`] (equivalent to `QPointer<TerminalSession>`).
pub type WeakSessionHandle = Weak<RefCell<TerminalSession>>;

/// Where a remote session's shell runs (`RemotePlace` in `terminalsession.h`): another computer's
/// `acp serve` endpoint, this device's bearer token, project id, worktree, host display name, and
/// optional scratch thread folder name.
#[derive(Clone)]
pub struct RemotePlace {
    pub http: HttpHandle,
    pub base: Url,
    pub token: String,
    pub project: String,
    pub worktree: String,
    pub host: String,
    /// A thread without a project there: its folder's name (`project == "scratch"`).
    pub thread: String,
}

impl fmt::Debug for RemotePlace {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RemotePlace")
            .field("base", &self.base.to_display_string())
            .field("project", &self.project)
            .field("worktree", &self.worktree)
            .field("host", &self.host)
            .field("thread", &self.thread)
            .finish_non_exhaustive()
    }
}

/// Signals emitted by [`TerminalSession`], drained via [`TerminalSession::take_events`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionEvent {
    FolderChanged,
    CommandChanged,
    LabelChanged,
    TitleChanged,
    WorkingDirectoryChanged,
    RunningChanged,
    ErrorStringChanged,
    SizeChanged,
    Bell,
    Started,
    Exited(i32),
    ContentChanged,
    ModesChanged,
    BusyChanged,
    MarksChanged,
    Cleared,
}

/// Internal revision counters allowing multiple observers (`TerminalView`, `TerminalGroup`) to
/// sync independently without competing over [`TerminalSession::take_events`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SessionRevisions {
    pub content: u64,
    pub modes: u64,
    pub cleared: u64,
    pub size: u64,
    pub state: u64,
}

fn file_name(path: &str) -> &str {
    match (path.rfind('/'), path.rfind('\\')) {
        (Some(a), Some(b)) => &path[a.max(b) + 1..],
        (Some(a), None) => &path[a + 1..],
        (None, Some(b)) => &path[b + 1..],
        (None, None) => path,
    }
}

fn complete_base_name(path: &str) -> &str {
    let name = file_name(path);
    match name.rfind('.') {
        Some(dot) if dot > 0 => &name[..dot],
        _ => name,
    }
}

/// One terminal session: PTY or remote transport + VT emulator + lifecycle, busy, and mark state.
pub struct TerminalSession {
    id: SessionId,
    host: Rc<dyn TerminalHost>,
    terminal: Terminal,
    pty: Box<dyn PtyTransport>,
    remote: Option<RemotePlace>,
    remote_terminal: Option<RemoteTerminal>,
    folder: String,
    command: String,
    label: String,
    error: String,
    command_line: Vec<String>,
    running: bool,
    exited: bool,
    exit_code: i32,
    busy: bool,
    activity: bool,
    bell_rung: bool,
    shown_by: usize,
    started_at_ms: Option<u64>,
    type_when_ready: String,
    typed_command: String,
    busy_soon_due_ms: Option<u64>,
    busy_poll_due_ms: Option<u64>,
    events: Vec<SessionEvent>,
    revisions: SessionRevisions,
}

impl fmt::Debug for TerminalSession {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TerminalSession")
            .field("id", &self.id)
            .field("folder", &self.folder)
            .field("command", &self.command)
            .field("label", &self.label)
            .field("running", &self.running)
            .field("exited", &self.exited)
            .field("exit_code", &self.exit_code)
            .field("busy", &self.busy)
            .field("remote", &self.remote.is_some())
            .finish_non_exhaustive()
    }
}

impl TerminalSession {
    /// Creates an unstarted terminal session over `host`.
    pub fn new(host: Rc<dyn TerminalHost>) -> Self {
        let pty = host.create_pty();
        Self {
            id: SessionId::next(),
            host,
            terminal: Terminal::new(
                DEFAULT_COLUMNS as i32,
                DEFAULT_ROWS as i32,
                DEFAULT_SCROLLBACK,
            ),
            pty,
            remote: None,
            remote_terminal: None,
            folder: String::new(),
            command: String::new(),
            label: String::new(),
            error: String::new(),
            command_line: Vec::new(),
            running: false,
            exited: false,
            exit_code: -1,
            busy: false,
            activity: false,
            bell_rung: false,
            shown_by: 0,
            started_at_ms: None,
            type_when_ready: String::new(),
            typed_command: String::new(),
            busy_soon_due_ms: None,
            busy_poll_due_ms: None,
            events: Vec::new(),
            revisions: SessionRevisions::default(),
        }
    }

    /// Creates a shared [`SessionHandle`] wrapping a new [`TerminalSession`].
    pub fn new_shared(host: Rc<dyn TerminalHost>) -> SessionHandle {
        Rc::new(RefCell::new(Self::new(host)))
    }

    pub fn id(&self) -> SessionId {
        self.id
    }

    pub fn host(&self) -> &Rc<dyn TerminalHost> {
        &self.host
    }

    pub fn revisions(&self) -> SessionRevisions {
        self.revisions
    }

    pub fn folder(&self) -> &str {
        &self.folder
    }

    pub fn set_folder(&mut self, folder: &str) {
        if self.folder == folder {
            return;
        }
        self.folder = folder.to_owned();
        self.events.push(SessionEvent::FolderChanged);
    }

    pub fn command(&self) -> &str {
        &self.command
    }

    pub fn set_command(&mut self, command: &str) {
        if self.command == command {
            return;
        }
        self.command = command.to_owned();
        self.events.push(SessionEvent::CommandChanged);
        self.emit_title_changed();
    }

    pub fn label(&self) -> &str {
        &self.label
    }

    pub fn set_label(&mut self, label: &str) {
        if self.label == label {
            return;
        }
        self.label = label.to_owned();
        self.events.push(SessionEvent::LabelChanged);
        self.emit_title_changed();
    }

    pub fn title(&self) -> String {
        if self.host.platform() == TerminalPlatform::Windows && !self.label.is_empty() {
            return self.label.clone();
        }
        let own = self.terminal.title().trim();
        if !own.is_empty() {
            return own.to_owned();
        }
        if !self.label.is_empty() {
            return self.label.clone();
        }
        self.program_name()
    }

    pub fn working_directory(&self) -> &str {
        self.terminal.working_directory()
    }

    pub fn is_running(&self) -> bool {
        self.running
    }

    pub fn has_exited(&self) -> bool {
        self.exited
    }

    pub fn exit_code(&self) -> i32 {
        self.exit_code
    }

    pub fn error_string(&self) -> &str {
        &self.error
    }

    pub fn available(&self) -> bool {
        self.host.pty_available()
    }

    pub fn columns(&self) -> usize {
        self.terminal.screen().columns()
    }

    pub fn rows(&self) -> usize {
        self.terminal.screen().rows()
    }

    pub fn is_busy(&self) -> bool {
        self.busy
    }

    pub fn has_activity(&self) -> bool {
        self.activity
    }

    pub fn bell_rung(&self) -> bool {
        self.bell_rung
    }

    /// Directory relative paths in output resolve against: live foreground cwd, else OSC 7, else
    /// `folder` (for remote sessions as-is; locally only if it exists as a directory), else home.
    pub fn current_directory(&self) -> String {
        if let Some(live) = self.pty.current_directory()
            && !live.is_empty()
        {
            return live;
        }
        let reported = self.terminal.working_directory();
        if !reported.is_empty() {
            return reported.to_owned();
        }
        if self.remote.is_some() {
            return self.folder.clone();
        }
        if !self.folder.is_empty() && self.host.is_dir(&self.folder) {
            return self.folder.clone();
        }
        self.host.home_dir()
    }

    /// Reference-counted visibility tracking (two views may briefly show the same session).
    pub fn set_shown(&mut self, shown: bool) {
        self.shown_by = if shown {
            self.shown_by.saturating_add(1)
        } else {
            self.shown_by.saturating_sub(1)
        };
        if self.shown_by > 0 {
            self.set_marks(false, false);
        }
    }

    pub fn is_shown(&self) -> bool {
        self.shown_by > 0
    }

    /// Configures this session to run remotely on another computer before `start()`.
    pub fn set_remote(&mut self, place: RemotePlace) {
        self.remote = Some(place);
    }

    pub fn is_remote(&self) -> bool {
        self.remote.is_some()
    }

    pub fn can_start(&self) -> bool {
        self.is_remote() || self.available()
    }

    pub fn terminal(&self) -> &Terminal {
        &self.terminal
    }

    pub fn terminal_mut(&mut self) -> &mut Terminal {
        &mut self.terminal
    }

    pub fn command_line(&self) -> &[String] {
        &self.command_line
    }

    pub fn typed_command(&self) -> &str {
        &self.typed_command
    }

    /// Schedules `text` to be typed once the shell prints its first output (restored tab command).
    /// Multi-line text is recorded in `typed_command` but never typed (line breaks would run it).
    pub fn type_when_ready(&mut self, text: &str) {
        self.typed_command = text.to_owned();
        self.type_when_ready = if text.contains('\n') || text.contains('\r') {
            String::new()
        } else {
            text.to_owned()
        };
    }

    /// Starts the local or remote terminal program (resetting the screen when restarting).
    pub fn start(&mut self) -> bool {
        if self.running {
            return true;
        }
        if self.remote.is_some() {
            return self.start_remote();
        }
        if !self.available() {
            let msg = tr!(
                "brulion::terminal::TerminalSession",
                "There is no terminal on this device."
            );
            self.set_error(&msg);
            return false;
        }
        if self.exited {
            self.terminal.reset();
            self.drain_terminal_events();
            self.emit_content_changed();
        }

        let shell = self.host.user_shell();
        let (arguments, native_arguments) = if self.host.platform() == TerminalPlatform::Windows {
            let launch = shell_launch(shell_kind(&shell), &self.command);
            (launch.arguments, launch.native_arguments)
        } else if !self.command.is_empty() {
            (vec!["-lc".to_owned(), self.command.clone()], String::new())
        } else {
            (Vec::new(), String::new())
        };

        let mut environment = self.host.default_environment();
        environment.retain(|entry| !is_appimage_variable(entry));

        let spec = PtyStart {
            program: shell.clone(),
            arguments: arguments.clone(),
            native_arguments: native_arguments.clone(),
            working_dir: self.folder.clone(),
            environment,
            columns: self.terminal.screen().columns(),
            rows: self.terminal.screen().rows(),
        };
        if let Err(err) = self.pty.start(&spec) {
            self.set_error(&err);
            return false;
        }

        self.command_line.clear();
        self.command_line.push(shell);
        self.command_line.extend(arguments);
        if !native_arguments.is_empty() {
            self.command_line.push(native_arguments);
        }

        self.set_error("");
        self.running = true;
        self.exited = false;
        self.exit_code = -1;
        self.started_at_ms = Some(self.host.monotonic_ms());
        self.emit_running_changed();
        self.emit_title_changed();
        self.events.push(SessionEvent::Started);
        self.check_busy();
        true
    }

    fn start_remote(&mut self) -> bool {
        let Some(remote) = self.remote.clone() else {
            return false;
        };
        if self.exited {
            self.terminal.reset();
            self.drain_terminal_events();
            self.emit_content_changed();
        }
        if let Some(old) = self.remote_terminal.take() {
            old.stop();
        }

        let rt = RemoteTerminal::new(
            remote.http.clone(),
            self.host.clock(),
            &remote.base,
            &remote.token,
        );
        let open = RemoteTerminalOpen {
            worktree: remote.worktree.clone(),
            columns: self.terminal.screen().columns() as i32,
            rows: self.terminal.screen().rows() as i32,
            thread: remote.thread.clone(),
        };
        rt.start(&remote.project, &open);
        if !self.command.is_empty() {
            let mut bytes = self.command.as_bytes().to_vec();
            bytes.push(b'\r');
            rt.write(&bytes);
        }
        self.remote_terminal = Some(rt);
        self.command_line = vec![remote.host];
        self.set_error("");
        self.running = true;
        self.exited = false;
        self.exit_code = -1;
        self.started_at_ms = Some(self.host.monotonic_ms());
        self.emit_running_changed();
        self.emit_title_changed();
        self.events.push(SessionEvent::Started);
        self.check_busy();
        true
    }

    /// Hangs up on the running program.
    pub fn stop(&mut self) {
        if !self.running {
            return;
        }
        if let Some(rt) = &self.remote_terminal {
            rt.stop();
            self.on_finished(-1, false);
            return;
        }
        self.pty.terminate();
    }

    /// Writes `text` verbatim as UTF-8 to the running program.
    pub fn write(&mut self, text: &str) {
        self.write_bytes(text.as_bytes());
    }

    /// Writes `text` encoded as a paste (line breaks as CR, control chars stripped, bracketed if
    /// mode `?2004` is active).
    pub fn paste(&mut self, text: &str) {
        let bytes = encode_paste(text, self.terminal.modes().bracketed_paste);
        self.write_bytes(&bytes);
    }

    /// Writes raw encoded input bytes to the running program.
    pub fn write_bytes(&mut self, bytes: &[u8]) {
        if !self.running || bytes.is_empty() {
            return;
        }
        if let Some(rt) = &self.remote_terminal {
            rt.write(bytes);
        } else {
            self.pty.write(bytes);
        }
        self.check_busy_soon();
    }

    /// Resizes the emulator grid and forwards the new size to the PTY or remote terminal.
    pub fn resize(&mut self, columns: usize, rows: usize) {
        if columns < 1 || rows < 1 {
            return;
        }
        if columns == self.terminal.screen().columns() && rows == self.terminal.screen().rows() {
            return;
        }
        self.terminal.resize(columns as i32, rows as i32);
        let cols = self.terminal.screen().columns();
        let rows = self.terminal.screen().rows();
        if let Some(rt) = &self.remote_terminal {
            rt.resize(cols as i32, rows as i32);
        } else {
            self.pty.resize(cols, rows);
        }
        self.revisions.size = self.revisions.size.wrapping_add(1);
        self.events.push(SessionEvent::SizeChanged);
        self.emit_content_changed();
    }

    /// Clears the scrollback and rows above the cursor line (`clearKeepingCursorLine`).
    pub fn clear(&mut self) {
        self.terminal.screen_mut().clear_keeping_cursor_line();
        self.revisions.cleared = self.revisions.cleared.wrapping_add(1);
        self.events.push(SessionEvent::Cleared);
        self.emit_content_changed();
    }

    /// Checks whether a foreground job or session command is running and updates `busy`.
    pub fn check_busy(&mut self) {
        let busy = self.running
            && (!self.command.is_empty()
                || (self.remote.is_none() && self.pty.has_foreground_job()));
        self.set_busy(busy);
    }

    /// Feeds raw bytes directly into the VT emulator without going through `on_pty_data`
    /// (for view tests driving output without a running PTY).
    pub fn feed_output(&mut self, data: &[u8]) {
        self.terminal.feed(data);
        self.drain_terminal_events();
        self.emit_content_changed();
    }

    /// Handles output bytes received from the PTY or remote terminal.
    pub fn on_pty_data(&mut self, data: &[u8]) {
        self.terminal.feed(data);
        self.drain_terminal_events();
        if !self.type_when_ready.is_empty() {
            let pending = std::mem::take(&mut self.type_when_ready);
            self.write_bytes(&encode_text(&pending));
        }
        let quiet_over = self
            .started_at_ms
            .is_none_or(|start| self.host.monotonic_ms().saturating_sub(start) >= QUIET_START_MS);
        if self.shown_by == 0 && !self.activity && quiet_over {
            self.set_marks(true, self.bell_rung);
        }
        self.check_busy_soon();
        self.emit_content_changed();
    }

    /// Handles child termination reported by the PTY.
    pub fn on_pty_finished(&mut self, exit_code: i32, crashed: bool) {
        self.on_finished(exit_code, crashed);
    }

    /// Polls the underlying PTY or [`RemoteTerminal`] for incoming data/exit events and runs due
    /// timers.
    pub fn poll(&mut self) {
        let pty_events = self.pty.poll();
        for ev in pty_events {
            match ev {
                PtyEvent::Data(bytes) => self.on_pty_data(&bytes),
                PtyEvent::Finished { exit_code, crashed } => self.on_finished(exit_code, crashed),
            }
        }
        self.poll_remote();
        self.run_timers();
    }

    /// Drains events from the active [`RemoteTerminal`], if any.
    pub fn poll_remote(&mut self) {
        let events = match &self.remote_terminal {
            Some(rt) => rt.take_events(),
            None => return,
        };
        for ev in events {
            match ev {
                TerminalEvent::Started => {}
                TerminalEvent::DataReceived(data) => self.on_pty_data(&data),
                TerminalEvent::Finished(code) => self.on_finished(code, false),
                TerminalEvent::Failed { why, code } => {
                    let host_name = self.remote.as_ref().map_or("", |r| r.host.as_str());
                    let msg = if code == "not_found" {
                        tr!(
                            "brulion::terminal::TerminalSession",
                            "%1 runs no terminals for this device: update Brulion there.",
                            host_name
                        )
                    } else {
                        tr!(
                            "brulion::terminal::TerminalSession",
                            "The terminal on %1 ended: %2",
                            host_name,
                            why
                        )
                    };
                    self.set_error(&msg);
                    self.on_finished(-1, false);
                }
            }
        }
    }

    /// Earliest monotonic timestamp (ms) at which a session timer is due, if any.
    pub fn next_timer_ms(&self) -> Option<u64> {
        let remote_due = self
            .remote_terminal
            .as_ref()
            .and_then(RemoteTerminal::next_timer_ms);
        [self.busy_soon_due_ms, self.busy_poll_due_ms, remote_due]
            .into_iter()
            .flatten()
            .min()
    }

    pub fn busy_soon_active(&self) -> bool {
        self.busy_soon_due_ms.is_some()
    }

    pub fn busy_poll_active(&self) -> bool {
        self.busy_poll_due_ms.is_some()
    }

    /// Fires any timers whose deadline has reached or passed `host.monotonic_ms()`.
    pub fn run_timers(&mut self) {
        let now = self.host.monotonic_ms();
        if self.busy_soon_due_ms.is_some_and(|due| due <= now) {
            self.busy_soon_due_ms = None;
            self.check_busy();
        }
        if self.busy_poll_due_ms.is_some_and(|due| due <= now) {
            self.busy_poll_due_ms = if self.busy {
                Some(now.saturating_add(BUSY_POLL_INTERVAL_MS))
            } else {
                None
            };
            self.check_busy();
        }
        if let Some(rt) = &self.remote_terminal {
            rt.run_timers();
        }
        self.poll_remote();
    }

    /// Drains all queued [`SessionEvent`]s in emission order.
    pub fn take_events(&mut self) -> Vec<SessionEvent> {
        std::mem::take(&mut self.events)
    }

    fn drain_terminal_events(&mut self) {
        for ev in self.terminal.take_events() {
            match ev {
                TermEvent::Reply(bytes) => self.write_bytes(&bytes),
                TermEvent::Bell => self.on_bell(),
                TermEvent::TitleChanged(_) => self.emit_title_changed(),
                TermEvent::WorkingDirectoryChanged(_) => {
                    self.events.push(SessionEvent::WorkingDirectoryChanged);
                }
                TermEvent::ModesChanged => {
                    self.revisions.modes = self.revisions.modes.wrapping_add(1);
                    self.events.push(SessionEvent::ModesChanged);
                }
            }
        }
    }

    fn on_bell(&mut self) {
        if self.shown_by == 0 {
            self.set_marks(self.activity, true);
        }
        self.events.push(SessionEvent::Bell);
    }

    fn on_finished(&mut self, exit_code: i32, crashed: bool) {
        self.running = false;
        self.exited = true;
        self.exit_code = if self.host.platform() == TerminalPlatform::Windows {
            exit_code
        } else if crashed {
            128 + exit_code
        } else {
            exit_code
        };
        self.busy_poll_due_ms = None;
        self.busy_soon_due_ms = None;
        self.set_busy(false);
        self.emit_running_changed();
        self.events.push(SessionEvent::Exited(self.exit_code));
    }

    fn set_error(&mut self, error: &str) {
        if self.error == error {
            return;
        }
        self.error = error.to_owned();
        self.events.push(SessionEvent::ErrorStringChanged);
    }

    fn set_busy(&mut self, busy: bool) {
        if self.busy == busy {
            return;
        }
        self.busy = busy;
        self.busy_poll_due_ms = if busy {
            Some(
                self.host
                    .monotonic_ms()
                    .saturating_add(BUSY_POLL_INTERVAL_MS),
            )
        } else {
            None
        };
        self.revisions.state = self.revisions.state.wrapping_add(1);
        self.events.push(SessionEvent::BusyChanged);
    }

    fn set_marks(&mut self, activity: bool, bell: bool) {
        if self.activity == activity && self.bell_rung == bell {
            return;
        }
        self.activity = activity;
        self.bell_rung = bell;
        self.revisions.state = self.revisions.state.wrapping_add(1);
        self.events.push(SessionEvent::MarksChanged);
    }

    fn check_busy_soon(&mut self) {
        if self.running && self.busy_soon_due_ms.is_none() {
            self.busy_soon_due_ms =
                Some(self.host.monotonic_ms().saturating_add(BUSY_CHECK_DELAY_MS));
        }
    }

    fn program_name(&self) -> String {
        if !self.command.is_empty() {
            let line = brulion_qt::simplified(&self.command);
            if utf16_len(&line) > MAX_TITLE_LENGTH {
                let prefix = brulion_qt::left(&line, MAX_TITLE_LENGTH - 1);
                return format!("{prefix}\u{2026}");
            }
            return line;
        }
        if let Some(remote) = &self.remote {
            return if remote.host.is_empty() {
                tr!("brulion::terminal::TerminalSession", "Terminal")
            } else {
                remote.host.clone()
            };
        }
        let shell = self.host.user_shell();
        if shell.is_empty() {
            return tr!("brulion::terminal::TerminalSession", "Terminal");
        }
        if self.host.platform() == TerminalPlatform::Windows {
            complete_base_name(&shell).to_owned()
        } else {
            file_name(&shell).to_owned()
        }
    }

    fn emit_title_changed(&mut self) {
        self.revisions.state = self.revisions.state.wrapping_add(1);
        self.events.push(SessionEvent::TitleChanged);
    }

    fn emit_running_changed(&mut self) {
        self.revisions.state = self.revisions.state.wrapping_add(1);
        self.events.push(SessionEvent::RunningChanged);
    }

    fn emit_content_changed(&mut self) {
        self.revisions.content = self.revisions.content.wrapping_add(1);
        self.events.push(SessionEvent::ContentChanged);
    }
}

impl Drop for TerminalSession {
    fn drop(&mut self) {
        if self.running {
            if let Some(rt) = &self.remote_terminal {
                rt.stop();
            } else {
                self.pty.terminate();
            }
        }
    }
}
