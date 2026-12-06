//! JSON-RPC 2.0 over newline-delimited JSON (`acp::Connection`): requests numbered and kept with
//! their `tag` (what the C++ keeps as a callback), notifications, the other side's requests.
//! Nothing here calls back: [`Connection::receive`] and [`Connection::close`] hand back what
//! happened, in order, for the owner to act on.

use std::collections::BTreeMap;

use brulion_qtjson::{Object, Value, parse};

use crate::acp::{MAX_LINE_BYTES, METHOD_NOT_FOUND};
use crate::json::{compact, obj, string};

/// A request's error (code 0: none).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Error {
    pub code: i32,
    pub message: String,
}

/// What `receive` found in the other side's lines.
#[derive(Debug, Clone, PartialEq)]
pub enum Incoming<T> {
    /// A request of the other side (only where [`Connection::serve_requests`] is set): answered
    /// with `respond` / `respond_error`.
    Request {
        id: Value,
        method: String,
        params: Object,
    },
    Notification {
        method: String,
        params: Object,
    },
    /// The answer to one of our requests, with its tag: the result, or the error.
    Answer {
        tag: T,
        result: Value,
        error: Error,
    },
    /// A line that is no JSON-RPC message (for the log).
    Malformed(String),
}

/// Writes a line (with its newline) to the other side.
pub type LineSink = Box<dyn FnMut(&[u8])>;

/// JSON-RPC 2.0 over newline-delimited JSON.
pub struct Connection<T> {
    send: LineSink,
    buffer: Vec<u8>,
    /// A line too long: dropped up to its end.
    skipping: bool,
    next_id: i64,
    waiting: BTreeMap<i64, T>,
    /// Whether the other side's requests are handed on ([`Incoming::Request`]); else they are
    /// answered "method not found" (the C++'s unset `onRequest`).
    pub serve_requests: bool,
}

impl<T> std::fmt::Debug for Connection<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Connection")
            .field("waiting", &self.waiting.len())
            .finish_non_exhaustive()
    }
}

/// The error code a request waiting gets when the connection closes first.
pub const CLOSED_CODE: i32 = -32099;

impl<T> Connection<T> {
    pub fn new(send: LineSink) -> Self {
        Self {
            send,
            buffer: Vec::new(),
            skipping: false,
            next_id: 1,
            waiting: BTreeMap::new(),
            serve_requests: false,
        }
    }

    fn write(&mut self, mut message: Object) {
        message.insert("jsonrpc", "2.0");
        let mut line = compact(&message).into_bytes();
        line.push(b'\n');
        (self.send)(&line);
    }

    /// Sends a request; its answer comes back from `receive` with `tag` — or, when the connection
    /// closes first, from `close`. Returns the request's id.
    pub fn request(&mut self, method: &str, params: &Object, tag: T) -> i64 {
        let id = self.next_id;
        self.next_id += 1;
        self.waiting.insert(id, tag);
        self.write(obj([
            ("id", id.into()),
            ("method", method.into()),
            ("params", params.clone().into()),
        ]));
        id
    }

    pub fn notify(&mut self, method: &str, params: &Object) {
        self.write(obj([
            ("method", method.into()),
            ("params", params.clone().into()),
        ]));
    }

    pub fn respond(&mut self, id: &Value, result: &Value) {
        self.write(obj([("id", id.clone()), ("result", result.clone())]));
    }

    pub fn respond_error(&mut self, id: &Value, code: i32, message: &str) {
        self.write(obj([
            ("id", id.clone()),
            (
                "error",
                obj([("code", code.into()), ("message", message.into())]).into(),
            ),
        ]));
    }

    /// Bytes from the other side: each line they finish is read.
    pub fn receive(&mut self, bytes: &[u8]) -> Vec<Incoming<T>> {
        let mut out = Vec::new();
        let mut from = 0;
        while from < bytes.len() {
            let end = bytes[from..]
                .iter()
                .position(|&b| b == b'\n')
                .map(|i| from + i);
            let stop = end.unwrap_or(bytes.len());
            if !self.skipping {
                if self.buffer.len() + (stop - from) > MAX_LINE_BYTES {
                    self.buffer.clear();
                    self.skipping = true;
                    out.push(Incoming::Malformed(format!(
                        "a line longer than {MAX_LINE_BYTES} bytes"
                    )));
                } else {
                    self.buffer.extend_from_slice(&bytes[from..stop]);
                }
            }
            let Some(end) = end else { break };
            from = end + 1;
            if self.skipping {
                self.skipping = false;
                continue;
            }
            let line = std::mem::take(&mut self.buffer);
            self.read_line(&line, &mut out);
        }
        out
    }

    fn read_line(&mut self, line: &[u8], out: &mut Vec<Incoming<T>>) {
        // (QByteArray::trimmed(): ASCII white space.)
        if line
            .iter()
            .all(|&b| matches!(b, b' ' | b'\t' | b'\n' | 0x0B | 0x0C | b'\r'))
        {
            return;
        }
        let message = match parse(line) {
            Ok(Value::Object(o)) => o,
            Ok(_) => {
                out.push(Incoming::Malformed("not an object".to_owned()));
                return;
            }
            Err(e) => {
                out.push(Incoming::Malformed(e.error_string().to_owned()));
                return;
            }
        };
        let id = message.value("id").clone();
        let method = string(&message, "method");
        if !method.is_empty() {
            let params = message.value("params").to_object();
            if id.is_undefined() || id.is_null() {
                out.push(Incoming::Notification { method, params });
            } else if self.serve_requests {
                out.push(Incoming::Request { id, method, params });
            } else {
                self.respond_error(&id, METHOD_NOT_FOUND, "Method not found");
            }
            return;
        }
        // An answer to one of ours (our ids are numbers).
        if !id.is_double() {
            out.push(Incoming::Malformed(
                "an answer without a request".to_owned(),
            ));
            return;
        }
        let Some(tag) = self.waiting.remove(&(id.to_double() as i64)) else {
            out.push(Incoming::Malformed("an answer to no request".to_owned()));
            return;
        };
        let mut error = Error::default();
        if message.contains_key("error") {
            let e = message.value("error").to_object();
            error.code = e.value("code").to_int_or(-32603);
            if error.code == 0 {
                error.code = -32603;
            }
            error.message = string(&e, "message");
        }
        out.push(Incoming::Answer {
            tag,
            result: message.value("result").clone(),
            error,
        });
    }

    /// The other side is gone: every request waiting gets [`CLOSED_CODE`] with `why` (in the order
    /// of their ids; the C++'s hash order has none).
    pub fn close(&mut self, why: &str) -> Vec<(T, Error)> {
        let waiting = std::mem::take(&mut self.waiting);
        self.buffer.clear();
        self.skipping = false;
        waiting
            .into_values()
            .map(|tag| {
                (
                    tag,
                    Error {
                        code: CLOSED_CODE,
                        message: why.to_owned(),
                    },
                )
            })
            .collect()
    }

    /// Requests waiting for an answer.
    pub fn waiting(&self) -> usize {
        self.waiting.len()
    }
}
