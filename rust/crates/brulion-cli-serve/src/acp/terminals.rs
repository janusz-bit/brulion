//! Remote pseudo-terminal sessions for `acp serve --projects` (`src/cli/acpterminals.{h,cpp}`).
//!
//! Runs shells in project folders or worktrees behind the narrow R7 [`PtyFactory`] / [`PtyProcess`]
//! seams, buffers output in [`brulion_acp::TerminalBacklog`], and serves long-polled output,
//! base64 input, resize, and hangup endpoints for the paired device that opened each terminal.

use std::collections::BTreeMap;
use std::fmt;

use brulion_acp::{
    MAX_TERMINAL_ANSWER_BYTES, MAX_TERMINAL_INPUT_BYTES, MAX_TERMINALS_PER_DEVICE,
    RemoteTerminalOpen, TerminalBacklog, TerminalSize,
};
use brulion_qt::{base64, to_latin1};
use brulion_qtjson::{Object, parse};

use crate::acp::api_error;
use crate::host::ClockHandle;
use crate::http::{Reply, Request, Response};

/// Maximum JSON request body size for `POST terminals/<t>/input` (base64 + JSON framing).
pub const MAX_INPUT_BODY_BYTES: i64 = (MAX_TERMINAL_INPUT_BYTES * 4 / 3 + 1024) as i64;
/// Maximum JSON request body size for `POST terminals/<t>/resize`.
pub const MAX_RESIZE_BODY_BYTES: i64 = 1024;

/// Narrow R7 seam representing one live pseudo-terminal process.
pub trait PtyProcess {
    fn write(&mut self, data: &[u8]) -> bool;
    fn resize(&mut self, columns: i32, rows: i32);
    fn close(&mut self);
}

/// Narrow R7 seam spawning pseudo-terminals in a working directory.
pub trait PtyFactory {
    fn available(&self) -> bool;
    fn spawn(
        &mut self,
        id: &str,
        folder: &str,
        columns: i32,
        rows: i32,
    ) -> Result<Box<dyn PtyProcess>, String>;
}

/// [`PtyFactory`] reporting that this host does not support pseudo-terminals.
#[derive(Debug, Clone, Copy, Default)]
pub struct UnavailablePtyFactory;

impl PtyFactory for UnavailablePtyFactory {
    fn available(&self) -> bool {
        false
    }

    fn spawn(
        &mut self,
        _id: &str,
        _folder: &str,
        _columns: i32,
        _rows: i32,
    ) -> Result<Box<dyn PtyProcess>, String> {
        Err("terminals unavailable".to_owned())
    }
}

struct TerminalEntry {
    device: String,
    pty: Box<dyn PtyProcess>,
    backlog: TerminalBacklog,
    exited: bool,
    exit_code: i32,
    waiter: Option<OutputWaiter>,
    last_seen_ms: u64,
}

#[derive(Debug, Clone, Copy)]
struct OutputWaiter {
    reply: Reply,
    from: i64,
    deadline: u64,
}

fn no_terminal() -> Response {
    api_error(
        404,
        "no_terminal",
        "No such terminal: its program ended here",
    )
}

fn only_method(method: &str, allowed: &str) -> Option<Response> {
    if method == allowed {
        None
    } else {
        Some(api_error(405, "method", "Method not allowed"))
    }
}

/// Pure R7 terminal session manager (`AcpTerminals` in `src/cli/acpterminals.{h,cpp}`).
pub struct AcpTerminals {
    factory: Box<dyn PtyFactory>,
    clock: ClockHandle,
    terminals: BTreeMap<String, TerminalEntry>,
    next_id: u64,
    max_wait_seconds: i32,
    ready: Vec<(Reply, Response)>,
}

impl fmt::Debug for AcpTerminals {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AcpTerminals")
            .field("available", &self.factory.available())
            .field("count", &self.terminals.len())
            .field("max_wait_seconds", &self.max_wait_seconds)
            .finish()
    }
}

impl Drop for AcpTerminals {
    fn drop(&mut self) {
        for (_, mut entry) in std::mem::take(&mut self.terminals) {
            entry.pty.close();
        }
    }
}

impl AcpTerminals {
    pub fn new(factory: Box<dyn PtyFactory>, clock: ClockHandle) -> Self {
        Self {
            factory,
            clock,
            terminals: BTreeMap::new(),
            next_id: 1,
            max_wait_seconds: 25,
            ready: Vec::new(),
        }
    }

    pub fn available(&self) -> bool {
        self.factory.available()
    }

    pub fn count(&self) -> usize {
        self.terminals.len()
    }

    pub fn set_max_wait_seconds(&mut self, seconds: i32) {
        self.max_wait_seconds = seconds;
    }

    pub fn max_wait_seconds(&self) -> i32 {
        self.max_wait_seconds
    }

    /// Evaluates headers for `terminals/…` endpoints before reading the body.
    /// Returns `(optional_max_body, optional_early_response)`.
    pub fn headers(parts: &[&str], method: &str) -> (Option<i64>, Option<Response>) {
        if parts.len() == 2 {
            return (None, only_method(method, "DELETE"));
        }
        let action = if parts.len() == 3 { parts[2] } else { "" };
        if action == "output" {
            return (None, only_method(method, "GET"));
        }
        if action != "input" && action != "resize" {
            return (None, Some(api_error(404, "not_found", "Not found")));
        }
        let limit = if action == "input" {
            MAX_INPUT_BODY_BYTES
        } else {
            MAX_RESIZE_BODY_BYTES
        };
        (Some(limit), only_method(method, "POST"))
    }

    /// `POST projects/<id>/terminals` of `device` in `folder`.
    pub fn open(&mut self, device: &str, folder: &str, open: &RemoteTerminalOpen) -> Response {
        if !self.factory.available() {
            return api_error(404, "no_terminals", "This computer runs no terminals");
        }
        let mine = self
            .terminals
            .values()
            .filter(|t| t.device == device)
            .count();
        if mine >= MAX_TERMINALS_PER_DEVICE {
            return api_error(
                429,
                "too_many_terminals",
                &format!(
                    "{MAX_TERMINALS_PER_DEVICE} terminals of this device are open here: close one"
                ),
            );
        }
        let id = format!("t_{}", self.next_id);
        self.next_id += 1;
        let pty = match self.factory.spawn(&id, folder, open.columns, open.rows) {
            Ok(p) => p,
            Err(error) => {
                return api_error(
                    500,
                    "terminal_failed",
                    &format!("The terminal did not start: {error}"),
                );
            }
        };
        let now = self.clock.monotonic_ms();
        self.terminals.insert(
            id.clone(),
            TerminalEntry {
                device: device.to_owned(),
                pty,
                backlog: TerminalBacklog::default(),
                exited: false,
                exit_code: -1,
                waiter: None,
                last_seen_ms: now,
            },
        );
        let mut out = Object::new();
        out.insert("terminal", id.as_str());
        Response::json(201, &out)
    }

    /// Handles `terminals/<t>[/input|resize|output]` for `device`.
    pub fn request(&mut self, device: &str, parts: &[&str], request: &Request, reply: Reply) {
        let Some(id) = parts.get(1).copied() else {
            self.ready.push((reply, no_terminal()));
            return;
        };
        let owned = self.terminals.get(id).is_some_and(|t| t.device == device);
        if !owned {
            self.ready.push((reply, no_terminal()));
            return;
        }
        if parts.len() == 2 {
            self.remove(id);
            self.ready.push((reply, Response::empty(204)));
            return;
        }
        match parts[2] {
            "output" => self.output(id, request, reply),
            "resize" => {
                let body = parse(&request.body)
                    .ok()
                    .and_then(|v| v.as_object().cloned())
                    .unwrap_or_default();
                let resp = self.resize(id, &body);
                self.ready.push((reply, resp));
            }
            _ => {
                let body = parse(&request.body)
                    .ok()
                    .and_then(|v| v.as_object().cloned())
                    .unwrap_or_default();
                let resp = self.input(id, &body);
                self.ready.push((reply, resp));
            }
        }
    }

    /// Feeds raw bytes emitted by terminal `id`'s PTY process.
    pub fn on_pty_data(&mut self, id: &str, bytes: &[u8]) {
        if let Some(t) = self.terminals.get_mut(id) {
            t.backlog.append(bytes);
        } else {
            return;
        }
        self.answer(id);
    }

    /// Reports that terminal `id`'s PTY process exited with `exit_code`.
    pub fn on_pty_finished(&mut self, id: &str, exit_code: i32) {
        let now = self.clock.monotonic_ms();
        if let Some(t) = self.terminals.get_mut(id) {
            t.exited = true;
            t.exit_code = exit_code;
            t.last_seen_ms = now;
        } else {
            return;
        }
        self.answer(id);
    }

    /// Ends and removes every terminal belonging to devices not in `paired`.
    pub fn keep_devices(&mut self, paired: &[String]) {
        let to_remove: Vec<String> = self
            .terminals
            .iter()
            .filter(|(_, t)| !paired.iter().any(|p| p == &t.device))
            .map(|(id, _)| id.clone())
            .collect();
        for id in to_remove {
            self.remove(&id);
        }
    }

    /// Closes and removes abandoned terminals that have no waiting viewer and have seen no client
    /// activity for longer than `idle_ms` (or `min(idle_ms, 5 min)` once already exited).
    pub fn evict_idle(&mut self, idle_ms: u64) {
        if idle_ms == 0 {
            return;
        }
        let now = self.clock.monotonic_ms();
        let exited_limit = idle_ms.min(5 * 60 * 1000);
        let expired: Vec<String> = self
            .terminals
            .iter()
            .filter(|(_, t)| {
                if t.waiter.is_some() {
                    return false;
                }
                let limit = if t.exited { exited_limit } else { idle_ms };
                now.saturating_sub(t.last_seen_ms) > limit
            })
            .map(|(id, _)| id.clone())
            .collect();
        for id in expired {
            self.remove(&id);
        }
    }

    /// Fires due output long-poll deadlines.
    pub fn poll(&mut self) {
        let now = self.clock.monotonic_ms();
        let due: Vec<String> = self
            .terminals
            .iter()
            .filter(|(_, t)| t.waiter.is_some_and(|w| w.deadline <= now))
            .map(|(id, _)| id.clone())
            .collect();
        for id in due {
            self.answer(&id);
        }
    }

    /// Earliest monotonic timestamp at which [`AcpTerminals::poll`] has work to do.
    pub fn next_wakeup(&self) -> Option<u64> {
        self.terminals
            .values()
            .filter_map(|t| t.waiter.map(|w| w.deadline))
            .min()
    }

    /// Drops waiting output replies whose connections already closed.
    pub fn prune_closed(&mut self, is_alive: impl Fn(Reply) -> bool) {
        for t in self.terminals.values_mut() {
            if let Some(w) = t.waiter
                && !is_alive(w.reply)
            {
                t.waiter = None;
            }
        }
    }

    /// Drains ready HTTP replies.
    pub fn take_replies(&mut self) -> Vec<(Reply, Response)> {
        std::mem::take(&mut self.ready)
    }

    fn resize(&mut self, id: &str, body: &Object) -> Response {
        let Some(size) = TerminalSize::from_json(body) else {
            return api_error(400, "bad_size", "The size does not read");
        };
        let now = self.clock.monotonic_ms();
        if let Some(t) = self.terminals.get_mut(id) {
            t.last_seen_ms = now;
            t.pty.resize(size.columns, size.rows);
        }
        Response::empty(204)
    }

    fn input(&mut self, id: &str, body: &Object) -> Response {
        let data = body.value("data");
        let Some(text) = data.as_str() else {
            return api_error(400, "bad_input", "The input does not read");
        };
        let Some(decoded) = base64::decode_strict(&to_latin1(text)) else {
            return api_error(400, "bad_input", "The input does not read");
        };
        if decoded.len() > MAX_TERMINAL_INPUT_BYTES {
            return api_error(400, "bad_input", "The input does not read");
        }
        let now = self.clock.monotonic_ms();
        let Some(t) = self.terminals.get_mut(id) else {
            return no_terminal();
        };
        t.last_seen_ms = now;
        if t.exited || !t.pty.write(&decoded) {
            return api_error(409, "terminal_ended", "The terminal's program ended");
        }
        Response::empty(204)
    }

    fn output(&mut self, id: &str, request: &Request, reply: Reply) {
        let query = request.query_items();
        let from = query
            .query_item_value("from")
            .parse::<i64>()
            .unwrap_or(0)
            .max(0);
        let wait = query
            .query_item_value("wait")
            .parse::<i32>()
            .unwrap_or(0)
            .clamp(0, self.max_wait_seconds);

        if self.terminals.get(id).is_some_and(|t| t.waiter.is_some()) {
            self.answer(id);
        }

        let now = self.clock.monotonic_ms();
        let deadline = now.saturating_add(u64::try_from(wait).unwrap_or(0) * 1000);
        let immediate = {
            let Some(t) = self.terminals.get_mut(id) else {
                self.ready.push((reply, no_terminal()));
                return;
            };
            t.last_seen_ms = now;
            t.waiter = Some(OutputWaiter {
                reply,
                from,
                deadline,
            });
            t.backlog.end() > from || t.exited || wait == 0
        };
        if immediate {
            self.answer(id);
        }
    }

    fn answer(&mut self, id: &str) {
        let Some(t) = self.terminals.get_mut(id) else {
            return;
        };
        let Some(waiter) = t.waiter.take() else {
            return;
        };
        let slice = t.backlog.since(waiter.from, MAX_TERMINAL_ANSWER_BYTES);
        let over = t.exited && slice.next == t.backlog.end();
        let mut out = Object::new();
        out.insert("from", slice.from as f64);
        out.insert("data", base64::encode(&slice.data));
        out.insert("next", slice.next as f64);
        out.insert("exited", over);
        if over {
            out.insert("exitCode", i64::from(t.exit_code));
        }
        self.ready.push((waiter.reply, Response::json(200, &out)));
    }

    fn remove(&mut self, id: &str) {
        if let Some(mut t) = self.terminals.remove(id) {
            if let Some(waiter) = t.waiter.take() {
                self.ready.push((waiter.reply, no_terminal()));
            }
            t.pty.close();
        }
    }
}
