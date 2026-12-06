//! What the host lends the core (docs/RUST.md R7): the core does no I/O of its own while the move
//! runs. HTTP, the clock and processes come in through these traits; while the app is Qt, the
//! bridge (`brulion-bridge`, module `host`) implements them over `QNetworkAccessManager`,
//! `QDateTime` and `QProcess` on the host's main thread, and at the end Rust implementations take
//! over. No async runtime: a request or a process reports back through a callback, called on the
//! host's main thread (blocking work runs on a thread the host owns).
//!
//! The doubles in [`testing`] stand in for them in the crates' tests.

#![forbid(unsafe_code)]

pub mod testing;

/// The wall clock and a monotonic one.
pub trait Clock: Send + Sync {
    /// Local wall-clock time (reminders are local time: never converted through UTC).
    fn now_local(&self) -> jiff::civil::DateTime;
    /// Milliseconds since 1970-01-01 00:00 UTC.
    fn now_utc_ms(&self) -> i64;
    /// Milliseconds of a clock that never goes back (timeouts, durations); its start is arbitrary.
    fn monotonic_ms(&self) -> u64;
}

/// One header of a request or a response (names as given; responses' as the server sent them).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Header {
    pub name: String,
    pub value: String,
}

impl Header {
    pub fn new(name: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            value: value.into(),
        }
    }
}

/// An HTTP request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpRequest {
    /// "GET", "PUT", "PROPFIND", …
    pub method: String,
    pub url: String,
    pub headers: Vec<Header>,
    pub body: Vec<u8>,
    /// Gives up after this many milliseconds without progress; 0: the host's default.
    pub timeout_ms: u32,
}

impl HttpRequest {
    pub fn new(method: impl Into<String>, url: impl Into<String>) -> Self {
        Self {
            method: method.into(),
            url: url.into(),
            headers: Vec::new(),
            body: Vec::new(),
            timeout_ms: 0,
        }
    }
}

/// Why a request got no response.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HttpError {
    /// No connection, refused, a TLS failure, …: the host's message.
    Network(String),
    /// No progress within the request's timeout.
    Timeout,
    /// Cancelled with [`Http::cancel`].
    Cancelled,
}

/// A response: any status the server sent (a 404 is a response, not an error).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct HttpResponse {
    pub status: u16,
    pub headers: Vec<Header>,
    pub body: Vec<u8>,
}

impl HttpResponse {
    /// The first header named `name` (ASCII case-insensitive).
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|h| h.name.eq_ignore_ascii_case(name))
            .map(|h| h.value.as_str())
    }
}

/// What a request's callback gets.
pub type HttpResult = Result<HttpResponse, HttpError>;

/// Called once, on the host's main thread, with the request's result. Not `Send`: the host's
/// main thread is where the core's single-threaded state lives (R7), so a callback may hold it.
pub type HttpCallback = Box<dyn FnOnce(HttpResult)>;

/// A request on its way; [`Http::cancel`] takes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RequestId(pub u64);

/// HTTP(S), sent by the host (its proxies, certificates and network stack).
pub trait Http {
    /// Sends `request`; `done` gets its result once, later, on the host's main thread — never
    /// before `send` returns.
    fn send(&self, request: HttpRequest, done: HttpCallback) -> RequestId;
    /// Cancels a request on its way: its callback gets `Err(HttpError::Cancelled)`. A finished or
    /// unknown request is left alone.
    fn cancel(&self, id: RequestId);
}

/// A program to run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Command {
    pub program: String,
    pub args: Vec<String>,
    /// "": the host's current folder.
    pub working_dir: String,
    /// Variables set (`Some`) or removed (`None`) over the host's environment.
    pub env: Vec<(String, Option<String>)>,
    /// Written to the program's standard input, which is then closed.
    pub stdin: Vec<u8>,
}

impl Command {
    pub fn new(program: impl Into<String>) -> Self {
        Self {
            program: program.into(),
            args: Vec::new(),
            working_dir: String::new(),
            env: Vec::new(),
            stdin: Vec::new(),
        }
    }

    pub fn arg(mut self, arg: impl Into<String>) -> Self {
        self.args.push(arg.into());
        self
    }
}

/// How a process ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Exit {
    /// It exited with this code.
    Code(i32),
    /// It crashed or was killed ([`Spawner::kill`]).
    Crashed,
    /// It never started: the host's message (no such program, not executable, …).
    FailedToStart(String),
}

/// What a process's callback gets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Output {
    pub exit: Exit,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

/// Called once, on the host's main thread, when the process has ended.
pub type ProcessCallback = Box<dyn FnOnce(Output) + Send>;

/// A running process; [`Spawner::kill`] takes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ProcessId(pub u64);

/// Programs, started by the host.
pub trait Spawner {
    /// Starts `command`; `done` gets its output once it has ended (or failed to start), later, on
    /// the host's main thread — never before `spawn` returns.
    fn spawn(&self, command: Command, done: ProcessCallback) -> ProcessId;
    /// Kills a running process (its callback then gets [`Exit::Crashed`]).
    fn kill(&self, id: ProcessId);
}
