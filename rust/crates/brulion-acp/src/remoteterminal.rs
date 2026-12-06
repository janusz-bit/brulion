//! A terminal of a project's thread on another computer (`remoteterminal.h`, docs/CODE-TERMINAL.md
//! "From another device"): `brulion-cli acp serve --projects` runs the user's shell on a
//! pseudo-terminal in the project's folder (or the thread's worktree) for the device that asked,
//! which shows it as one of its own. The host's API (remote.rs's, with the feature
//! [`TERMINAL_FEATURE`] in `info`):
//!
//! ```text
//! POST   projects/<id>/terminals {worktree?, thread?, columns?, rows?} → {terminal}
//! POST   terminals/<t>/input {data}            → 204 — bytes for the program (base64)
//! POST   terminals/<t>/resize {columns, rows}  → 204
//! GET    terminals/<t>/output?from=N&wait=S    → {from, data, next, exited, exitCode}
//! DELETE terminals/<t>                         → 204 — the program hung up on and the terminal gone
//! ```
//!
//! A terminal is the device's that opened it. The device's side is [`RemoteTerminal`]: its signals
//! come out of [`RemoteTerminal::take_events`], its retry timers are state the host drives
//! ([`RemoteTerminal::run_timers`]), time comes from the host's `Clock`.

use std::cell::{RefCell, RefMut};
use std::collections::VecDeque;
use std::rc::{Rc, Weak};

use brulion_host::{HttpRequest, HttpResult};
use brulion_qt::base64;
use brulion_qtjson::Object;
use brulion_qurl::Url;

use crate::json::{obj, string};
use crate::remote::{
    ClockHandle, HttpHandle, RemoteError, RemoteErrorKind, remote_error_of, remote_request,
};

/// What `info` names when the host runs terminals of its projects for a device (an older one: not).
pub const TERMINAL_FEATURE: &str = "terminal";
pub const MAX_TERMINAL_COLUMNS: i32 = 1000;
pub const MAX_TERMINAL_ROWS: i32 = 500;
/// The bytes of input one request carries at most (a paste larger than that: several).
pub const MAX_TERMINAL_INPUT_BYTES: usize = 64 * 1024;
/// The output the host keeps of a terminal, and gives in one answer at most.
pub const TERMINAL_BACKLOG_BYTES: usize = 1024 * 1024;
pub const MAX_TERMINAL_ANSWER_BYTES: usize = 256 * 1024;
/// The terminals a device may have open on a host at once.
pub const MAX_TERMINALS_PER_DEVICE: usize = 8;

/// A whole number within 1…max, else `None`.
fn count_of(v: &brulion_qtjson::Value, max: i32) -> Option<i32> {
    if !v.is_double() {
        return None;
    }
    let d = v.to_double();
    if d != d.floor() || d < 1.0 || d > f64::from(max) {
        return None;
    }
    Some(d as i32)
}

/// A terminal's grid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TerminalSize {
    pub columns: i32,
    pub rows: i32,
}

impl Default for TerminalSize {
    fn default() -> Self {
        Self {
            columns: 80,
            rows: 24,
        }
    }
}

impl TerminalSize {
    pub fn to_json(&self) -> Object {
        obj([("columns", self.columns.into()), ("rows", self.rows.into())])
    }

    /// `None`: a number missing, not whole, or outside 1…[`MAX_TERMINAL_COLUMNS`] /
    /// [`MAX_TERMINAL_ROWS`].
    pub fn from_json(o: &Object) -> Option<TerminalSize> {
        Some(TerminalSize {
            columns: count_of(o.value("columns"), MAX_TERMINAL_COLUMNS)?,
            rows: count_of(o.value("rows"), MAX_TERMINAL_ROWS)?,
        })
    }
}

/// POST projects/<id>/terminals.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteTerminalOpen {
    /// The thread's worktree on the host ("" the project's folder).
    pub worktree: String,
    pub columns: i32,
    pub rows: i32,
    /// A thread without a project: its folder's name there ([`crate::CodeSession::thread`]).
    pub thread: String,
}

impl Default for RemoteTerminalOpen {
    fn default() -> Self {
        Self {
            worktree: String::new(),
            columns: 80,
            rows: 24,
            thread: String::new(),
        }
    }
}

impl RemoteTerminalOpen {
    pub fn to_json(&self) -> Object {
        let mut o = TerminalSize {
            columns: self.columns,
            rows: self.rows,
        }
        .to_json();
        if !self.worktree.is_empty() {
            o.insert("worktree", self.worktree.as_str());
        }
        if !self.thread.is_empty() {
            o.insert("thread", self.thread.as_str());
        }
        o
    }

    /// `None`: a worktree or thread that is no string, a size given that [`TerminalSize`] refuses
    /// (none: 80 × 24).
    pub fn from_json(o: &Object) -> Option<RemoteTerminalOpen> {
        let worktree = o.value("worktree");
        let thread = o.value("thread");
        if (!worktree.is_undefined() && !worktree.is_string())
            || (!thread.is_undefined() && !thread.is_string())
        {
            return None;
        }
        let mut open = RemoteTerminalOpen {
            worktree: worktree.to_qstring(),
            thread: thread.to_qstring(),
            ..RemoteTerminalOpen::default()
        };
        if o.contains_key("columns") || o.contains_key("rows") {
            let size = TerminalSize::from_json(o)?;
            open.columns = size.columns;
            open.rows = size.rows;
        }
        Some(open)
    }
}

/// A terminal's output as the host keeps it: its last `limit` bytes, at offsets counted from its
/// first byte (a reader asks from where it is; one behind the window gets it from its start).
#[derive(Debug, Clone)]
pub struct TerminalBacklog {
    limit: usize,
    start: i64,
    bytes: Vec<u8>,
}

/// What [`TerminalBacklog::since`] gives.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Slice {
    /// Where `data` starts (later than asked: the bytes between are gone).
    pub from: i64,
    pub data: Vec<u8>,
    /// Where the next read starts.
    pub next: i64,
}

impl Default for TerminalBacklog {
    fn default() -> Self {
        Self::new(TERMINAL_BACKLOG_BYTES)
    }
}

impl TerminalBacklog {
    pub fn new(limit: usize) -> Self {
        Self {
            limit,
            start: 0,
            bytes: Vec::new(),
        }
    }

    pub fn append(&mut self, bytes: &[u8]) {
        self.bytes.extend_from_slice(bytes);
        if self.bytes.len() > self.limit {
            let over = self.bytes.len() - self.limit;
            self.bytes.drain(..over);
            self.start += over as i64;
        }
    }

    /// The offset of the oldest byte kept.
    pub fn start(&self) -> i64 {
        self.start
    }

    /// The offset of the next byte to come.
    pub fn end(&self) -> i64 {
        self.start + self.bytes.len() as i64
    }

    /// At most `max` bytes from `from` (clamped to what is kept).
    pub fn since(&self, from: i64, max: usize) -> Slice {
        let at = from.clamp(self.start, self.end());
        let begin = (at - self.start) as usize;
        let data = self.bytes[begin..self.bytes.len().min(begin + max)].to_vec();
        Slice {
            from: at,
            next: at + data.len() as i64,
            data,
        }
    }
}

/// What a terminal's signals say.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TerminalEvent {
    Started,
    DataReceived(Vec<u8>),
    /// The program ended there (every byte of its output received before).
    Finished(i32),
    /// It did not start, or it is lost (the device unpaired, the terminal gone, the host
    /// unreachable too long): the reason in words and the host's error code ("not_found": a host
    /// without terminals, an older one).
    Failed {
        why: String,
        code: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Again {
    Flush,
    SendSize,
    Poll,
}

struct TermState {
    id: String,
    /// `start` was called.
    asked: bool,
    over: bool,
    next: i64,
    wait_seconds: i32,
    input: VecDeque<Vec<u8>>,
    sending: bool,
    size: Option<TerminalSize>,
    sizing: bool,
    unreachable_ms: i64,
    /// Since when tries fail (none: the last one did not).
    failing_since: Option<i64>,
    failures: usize,
    retry_delays: Vec<i32>,
    events: Vec<TerminalEvent>,
    timers: Vec<(u64, Again)>,
}

struct TermCore {
    http: HttpHandle,
    clock: ClockHandle,
    base: Url,
    token: String,
    state: RefCell<TermState>,
}

impl TermCore {
    fn state_mut(&self) -> RefMut<'_, TermState> {
        self.state.borrow_mut()
    }

    fn request(&self, method: &str, endpoint: &str, body: Option<&Object>) -> HttpRequest {
        remote_request(method, &self.base, endpoint, &self.token, body)
    }

    fn send(
        self: &Rc<Self>,
        request: HttpRequest,
        then: impl FnOnce(&Rc<TermCore>, HttpResult) + 'static,
    ) {
        let weak: Weak<TermCore> = Rc::downgrade(self);
        self.http.send(
            request,
            Box::new(move |result| {
                if let Some(core) = weak.upgrade() {
                    then(&core, result);
                }
            }),
        );
    }

    /// A POST of `endpoint`; `done` with the host's error (none: fine).
    fn post(
        self: &Rc<Self>,
        endpoint: &str,
        body: &Object,
        done: impl FnOnce(&Rc<TermCore>, RemoteError) + 'static,
    ) {
        let request = self.request("POST", endpoint, Some(body));
        // (Stopped meanwhile: what `done` starts asks `over` itself.)
        self.send(request, move |core, result| {
            done(core, remote_error_of(&result, None));
        });
    }
}

impl TermState {
    fn lost(&mut self, why: &str, code: &str) {
        if self.over {
            return;
        }
        self.over = true;
        self.events.push(TerminalEvent::Failed {
            why: why.to_owned(),
            code: code.to_owned(),
        });
    }
}

/// A try that failed: again after a while, or lost when the host was away too long.
fn retry(core: &TermCore, st: &mut TermState, error: &RemoteError, again: Again) {
    // Only a host away (no answer, its server's error) is tried again; anything else ends it.
    if error.kind != RemoteErrorKind::Network && error.kind != RemoteErrorKind::Server {
        let why = if error.kind == RemoteErrorKind::Unauthorized {
            "this device is not paired with that computer any more"
        } else {
            error.detail.as_str()
        };
        st.lost(why, &error.code);
        return;
    }
    let now = core.clock.monotonic_ms() as i64;
    let since = *st.failing_since.get_or_insert(now);
    if now - since > st.unreachable_ms {
        st.lost(&error.detail, "");
        return;
    }
    let last = st.retry_delays.len() - 1;
    let delay = st.retry_delays[st.failures.min(last)].max(0) as u64;
    st.failures += 1;
    st.timers.push((now as u64 + delay, again));
}

fn flush(core: &Rc<TermCore>) {
    let (endpoint, body) = {
        let mut st = core.state_mut();
        if st.over || st.id.is_empty() || st.sending {
            return;
        }
        let Some(first) = st.input.front() else {
            return;
        };
        let body = obj([("data", base64::encode(first).into())]);
        st.sending = true;
        (format!("terminals/{}/input", st.id), body)
    };
    core.post(&endpoint, &body, |core, e| {
        {
            let mut st = core.state_mut();
            st.sending = false;
            if e.status == 409 {
                // (the program ended: the output's poll tells)
                st.input.clear();
                return;
            }
            if e.failed() {
                retry(core, &mut st, &e, Again::Flush);
                return;
            }
            st.input.pop_front();
        }
        flush(core);
    });
}

fn send_size(core: &Rc<TermCore>) {
    let (endpoint, body, size) = {
        let mut st = core.state_mut();
        let Some(size) = st.size else { return };
        if st.over || st.id.is_empty() || st.sizing {
            return;
        }
        st.sizing = true;
        (format!("terminals/{}/resize", st.id), size.to_json(), size)
    };
    core.post(&endpoint, &body, move |core, e| {
        let again = {
            let mut st = core.state_mut();
            st.sizing = false;
            if e.failed() {
                retry(core, &mut st, &e, Again::SendSize);
                false
            } else {
                st.size != Some(size) // (a newer one came meanwhile)
            }
        };
        if again {
            send_size(core);
        }
    });
}

// (Asked only while it runs: after the start, an answer, a wait after a failure.)
fn poll(core: &Rc<TermCore>) {
    let request = {
        let st = core.state_mut();
        let endpoint = format!(
            "terminals/{}/output?from={}&wait={}",
            st.id, st.next, st.wait_seconds
        );
        let mut r = core.request("GET", &endpoint, None);
        r.timeout_ms += (st.wait_seconds.max(0) as u32) * 1000;
        r
    };
    core.send(request, |core, result| {
        let mut o = Object::new();
        let e = remote_error_of(&result, Some(&mut o));
        {
            let mut st = core.state_mut();
            if st.over {
                return;
            }
            if e.failed() {
                retry(core, &mut st, &e, Again::Poll);
                return;
            }
            st.failures = 0;
            st.failing_since = None;
            let data = base64::decode_lenient(string(&o, "data").as_bytes());
            st.next = st.next.max(o.value("next").to_double() as i64);
            if !data.is_empty() {
                st.events.push(TerminalEvent::DataReceived(data));
            }
            if o.value("exited").to_bool() {
                st.over = true;
                st.events
                    .push(TerminalEvent::Finished(o.value("exitCode").to_int_or(-1)));
                return;
            }
        }
        poll(core);
    });
}

/// A terminal on the host, from the device: its output read with a long poll from where the last
/// read ended, input sent in order (in pieces of [`MAX_TERMINAL_INPUT_BYTES`]), the latest size
/// sent. A host unreachable for a while is tried again (1, 2, 5, 10 s …) for
/// [`Self::unreachable_ms`].
pub struct RemoteTerminal {
    core: Rc<TermCore>,
}

impl std::fmt::Debug for RemoteTerminal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let st = self.core.state_mut();
        f.debug_struct("RemoteTerminal")
            .field("id", &st.id)
            .field("over", &st.over)
            .finish_non_exhaustive()
    }
}

impl RemoteTerminal {
    pub fn new(http: HttpHandle, clock: ClockHandle, base: &Url, token: &str) -> Self {
        Self {
            core: Rc::new(TermCore {
                http,
                clock,
                base: base.clone(),
                token: token.to_owned(),
                state: RefCell::new(TermState {
                    id: String::new(),
                    asked: false,
                    over: false,
                    next: 0,
                    wait_seconds: 25,
                    input: VecDeque::new(),
                    sending: false,
                    size: None,
                    sizing: false,
                    unreachable_ms: 15 * 60 * 1000,
                    failing_since: None,
                    failures: 0,
                    retry_delays: vec![1000, 2000, 5000, 10000, 30000],
                    events: Vec::new(),
                    timers: Vec::new(),
                }),
            }),
        }
    }

    /// Opens a terminal of `project` (the host's id) at `open`'s worktree and size.
    pub fn start(&self, project: &str, open: &RemoteTerminalOpen) {
        {
            let mut st = self.core.state_mut();
            if st.asked || st.over {
                return;
            }
            // (Once: a second start() while the first waits would open another one there.)
            st.asked = true;
        }
        let request = self.core.request(
            "POST",
            &format!("projects/{project}/terminals"),
            Some(&open.to_json()),
        );
        self.core.send(request, |core, result| {
            let mut o = Object::new();
            let e = remote_error_of(&result, Some(&mut o));
            {
                let mut st = core.state_mut();
                if st.over {
                    return;
                }
                let id = string(&o, "terminal");
                if e.failed() || id.is_empty() {
                    st.over = true;
                    let why = if e.failed() {
                        e.detail.clone()
                    } else {
                        "the host named no terminal".to_owned()
                    };
                    st.events.push(TerminalEvent::Failed {
                        why,
                        code: e.code.clone(),
                    });
                    return;
                }
                st.id = id;
                st.events.push(TerminalEvent::Started);
            }
            flush(core);
            send_size(core);
            poll(core);
        });
    }

    /// Bytes for the program; false when none runs (not started, ended, stopped).
    pub fn write(&self, bytes: &[u8]) -> bool {
        {
            let mut st = self.core.state_mut();
            if st.over {
                return false;
            }
            for piece in bytes.chunks(MAX_TERMINAL_INPUT_BYTES) {
                st.input.push_back(piece.to_vec());
            }
        }
        flush(&self.core);
        true
    }

    pub fn resize(&self, columns: i32, rows: i32) {
        let size = TerminalSize {
            columns: columns.clamp(1, MAX_TERMINAL_COLUMNS),
            rows: rows.clamp(1, MAX_TERMINAL_ROWS),
        };
        {
            let mut st = self.core.state_mut();
            if st.size == Some(size) {
                return;
            }
            st.size = Some(size);
        }
        send_size(&self.core);
    }

    /// Hangs up on the program there (DELETE); nothing more is heard.
    pub fn stop(&self) {
        let request = {
            let mut st = self.core.state_mut();
            if st.over {
                return;
            }
            st.over = true;
            if st.id.is_empty() {
                return;
            }
            self.core
                .request("DELETE", &format!("terminals/{}", st.id), None)
        };
        self.core.http.send(request, Box::new(|_| {}));
    }

    pub fn is_running(&self) -> bool {
        let st = self.core.state_mut();
        !st.id.is_empty() && !st.over
    }

    pub fn id(&self) -> String {
        self.core.state_mut().id.clone()
    }

    pub fn set_unreachable_ms(&self, ms: i64) {
        self.core.state_mut().unreachable_ms = ms;
    }

    pub fn unreachable_ms(&self) -> i64 {
        self.core.state_mut().unreachable_ms
    }

    /// The waits between tries after a failure (default 1, 2, 5, 10, 30 s; the last one repeats;
    /// none: 1 s).
    pub fn set_retry_delays(&self, ms: &[i32]) {
        self.core.state_mut().retry_delays = if ms.is_empty() {
            vec![1000]
        } else {
            ms.to_vec()
        };
    }

    /// How long an output request waits on the host (seconds; default 25).
    pub fn set_wait_seconds(&self, seconds: i32) {
        self.core.state_mut().wait_seconds = seconds;
    }

    /// What the terminal's signals said since the last call.
    pub fn take_events(&self) -> Vec<TerminalEvent> {
        std::mem::take(&mut self.core.state_mut().events)
    }

    /// Runs the retries that are due (the terminal's `QTimer`s).
    pub fn run_timers(&self) {
        let now = self.core.clock.monotonic_ms();
        loop {
            let again = {
                let mut st = self.core.state_mut();
                let Some(first) = st
                    .timers
                    .iter()
                    .enumerate()
                    .filter(|(_, (due, _))| *due <= now)
                    .min_by_key(|(i, (due, _))| (*due, *i))
                    .map(|(i, _)| i)
                else {
                    return;
                };
                let again = st.timers.remove(first).1;
                if st.over {
                    continue;
                }
                again
            };
            match again {
                Again::Flush => flush(&self.core),
                Again::SendSize => send_size(&self.core),
                Again::Poll => poll(&self.core),
            }
        }
    }

    /// The time (the clock's monotonic milliseconds) the next retry is due, if one waits.
    pub fn next_timer_ms(&self) -> Option<u64> {
        self.core
            .state_mut()
            .timers
            .iter()
            .map(|(due, _)| *due)
            .min()
    }
}

impl Drop for RemoteTerminal {
    fn drop(&mut self) {
        self.stop();
    }
}
