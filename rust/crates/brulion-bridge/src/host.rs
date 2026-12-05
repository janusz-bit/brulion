//! The host's implementations of brulion-host's traits while the app is Qt (R7): [`QtClock`]
//! over QDateTime and QElapsedTimer, [`QtHttp`] over QNetworkAccessManager, [`QtSpawner`] over
//! QProcess — all on the host's main thread, whichever thread asks; callbacks run there. C++:
//! `bridge/host.h`, `bridge/host.cpp`.
//!
//! The `probe_*` functions send a request, start a process or read the clock as a Rust caller
//! would, and report what came back to C++ (`bridge::HostProbe`): the round trips the bridge's
//! tests (and diagnostics) check.

use brulion_host::{
    Clock, Command, Exit, Header, Http, HttpCallback, HttpError, HttpRequest, HttpResponse,
    HttpResult, Output, ProcessCallback, ProcessId, RequestId, Spawner,
};

#[cxx::bridge(namespace = "brulion::rs::host")]
mod ffi {
    #[derive(Debug, Clone, PartialEq, Eq)]
    struct HostHeader {
        name: String,
        value: String,
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    struct HostHttpRequest {
        method: String,
        url: String,
        headers: Vec<HostHeader>,
        body: Vec<u8>,
        timeout_ms: u32,
    }

    /// How a request ended.
    #[derive(Debug)]
    #[repr(u8)]
    enum HostHttpOutcome {
        /// A response (any status).
        Response = 0,
        Network = 1,
        Timeout = 2,
        Cancelled = 3,
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    struct HostHttpResponse {
        outcome: HostHttpOutcome,
        status: u16,
        headers: Vec<HostHeader>,
        body: Vec<u8>,
        /// The host's message for Network.
        error: String,
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    struct HostEnv {
        name: String,
        /// Removes the variable.
        unset: bool,
        value: String,
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    struct HostCommand {
        program: String,
        args: Vec<String>,
        working_dir: String,
        env: Vec<HostEnv>,
        /// Written to standard input, which is then closed. (No field is called stdin, stdout or
        /// stderr: those are macros in C.)
        input: Vec<u8>,
    }

    #[derive(Debug)]
    #[repr(u8)]
    enum HostExit {
        Code = 0,
        Crashed = 1,
        FailedToStart = 2,
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    struct HostOutput {
        exit: HostExit,
        code: i32,
        output: Vec<u8>,
        errors: Vec<u8>,
        /// The host's message for FailedToStart.
        error: String,
    }

    /// Local wall-clock time and the two other clocks, read at once.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    struct HostClockReading {
        year: i32,
        month: u8,
        day: u8,
        hour: u8,
        minute: u8,
        second: u8,
        millisecond: u16,
        utc_ms: i64,
        monotonic_ms: u64,
    }

    extern "Rust" {
        type HostHttpCallback;
        type HostProcessCallback;
        /// C++ (on the main thread): the request is done.
        // (cxx hands the callback over boxed: C++ held it as a rust::Box.)
        #[allow(clippy::boxed_local)]
        fn http_finished(callback: Box<HostHttpCallback>, response: HostHttpResponse);
        /// C++ (on the main thread): the process has ended.
        #[allow(clippy::boxed_local)]
        fn process_finished(callback: Box<HostProcessCallback>, output: HostOutput);

        /// Round trips for the tests: through QtHttp / QtSpawner / QtClock and back to C++'s
        /// probe_*_done(token, …).
        fn probe_http(request: HostHttpRequest, token: u64) -> u64;
        fn probe_http_cancel(id: u64);
        fn probe_process(command: HostCommand, token: u64) -> u64;
        fn probe_process_kill(id: u64);
        fn probe_clock() -> HostClockReading;
    }

    unsafe extern "C++" {
        include!("bridge/hostffi.h");
        fn clock_read() -> HostClockReading;
        /// Starts the request on the main thread; the id is valid at once.
        fn http_send(request: HostHttpRequest, callback: Box<HostHttpCallback>) -> u64;
        fn http_cancel(id: u64);
        fn process_spawn(command: HostCommand, callback: Box<HostProcessCallback>) -> u64;
        fn process_kill(id: u64);

        fn probe_http_done(token: u64, response: HostHttpResponse);
        fn probe_process_done(token: u64, output: HostOutput);
    }
}

use ffi::{
    HostClockReading, HostCommand, HostEnv, HostExit, HostHeader, HostHttpOutcome, HostHttpRequest,
    HostHttpResponse, HostOutput,
};

/// A request's callback while C++ holds it.
pub struct HostHttpCallback(HttpCallback);
/// A process's callback while C++ holds it.
pub struct HostProcessCallback(ProcessCallback);

impl std::fmt::Debug for HostHttpCallback {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("HostHttpCallback")
    }
}

impl std::fmt::Debug for HostProcessCallback {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("HostProcessCallback")
    }
}

fn headers_to_host(headers: Vec<Header>) -> Vec<HostHeader> {
    headers
        .into_iter()
        .map(|h| HostHeader {
            name: h.name,
            value: h.value,
        })
        .collect()
}

fn headers_from_host(headers: Vec<HostHeader>) -> Vec<Header> {
    headers
        .into_iter()
        .map(|h| Header {
            name: h.name,
            value: h.value,
        })
        .collect()
}

// (cxx hands the callback over boxed: C++ held it as a rust::Box.)
#[allow(clippy::boxed_local)]
fn http_finished(callback: Box<HostHttpCallback>, response: HostHttpResponse) {
    let result: HttpResult = match response.outcome {
        HostHttpOutcome::Response => Ok(HttpResponse {
            status: response.status,
            headers: headers_from_host(response.headers),
            body: response.body,
        }),
        HostHttpOutcome::Timeout => Err(HttpError::Timeout),
        HostHttpOutcome::Cancelled => Err(HttpError::Cancelled),
        _ => Err(HttpError::Network(response.error)),
    };
    (callback.0)(result);
}

#[allow(clippy::boxed_local)]
fn process_finished(callback: Box<HostProcessCallback>, output: HostOutput) {
    let exit = match output.exit {
        HostExit::Code => Exit::Code(output.code),
        HostExit::Crashed => Exit::Crashed,
        _ => Exit::FailedToStart(output.error),
    };
    (callback.0)(Output {
        exit,
        stdout: output.output,
        stderr: output.errors,
    });
}

/// The host's clock: QDateTime's local time (or the app's fixed one, `--now`), QElapsedTimer.
#[derive(Debug, Default, Clone, Copy)]
pub struct QtClock;

impl Clock for QtClock {
    fn now_local(&self) -> jiff::civil::DateTime {
        let r = ffi::clock_read();
        let date = crate::dates::Date {
            year: r.year,
            month: r.month,
            day: r.day,
        }
        .to_jiff()
        .unwrap_or_default();
        date.at(
            r.hour as i8,
            r.minute as i8,
            r.second as i8,
            i32::from(r.millisecond) * 1_000_000,
        )
    }

    fn now_utc_ms(&self) -> i64 {
        ffi::clock_read().utc_ms
    }

    fn monotonic_ms(&self) -> u64 {
        ffi::clock_read().monotonic_ms
    }
}

/// HTTP through the app's QNetworkAccessManager (its proxies and certificates).
#[derive(Debug, Default, Clone, Copy)]
pub struct QtHttp;

impl Http for QtHttp {
    fn send(&self, request: HttpRequest, done: HttpCallback) -> RequestId {
        let request = HostHttpRequest {
            method: request.method,
            url: request.url,
            headers: headers_to_host(request.headers),
            body: request.body,
            timeout_ms: request.timeout_ms,
        };
        RequestId(ffi::http_send(request, Box::new(HostHttpCallback(done))))
    }

    fn cancel(&self, id: RequestId) {
        ffi::http_cancel(id.0);
    }
}

/// Programs through QProcess (none in the browser: they fail to start).
#[derive(Debug, Default, Clone, Copy)]
pub struct QtSpawner;

impl Spawner for QtSpawner {
    fn spawn(&self, command: Command, done: ProcessCallback) -> ProcessId {
        let command = HostCommand {
            program: command.program,
            args: command.args,
            working_dir: command.working_dir,
            env: command
                .env
                .into_iter()
                .map(|(name, value)| HostEnv {
                    name,
                    unset: value.is_none(),
                    value: value.unwrap_or_default(),
                })
                .collect(),
            input: command.stdin,
        };
        ProcessId(ffi::process_spawn(
            command,
            Box::new(HostProcessCallback(done)),
        ))
    }

    fn kill(&self, id: ProcessId) {
        ffi::process_kill(id.0);
    }
}

fn probe_http(request: HostHttpRequest, token: u64) -> u64 {
    let request = HttpRequest {
        method: request.method,
        url: request.url,
        headers: headers_from_host(request.headers),
        body: request.body,
        timeout_ms: request.timeout_ms,
    };
    let done: HttpCallback = Box::new(move |result| {
        let response = match result {
            Ok(response) => HostHttpResponse {
                outcome: HostHttpOutcome::Response,
                status: response.status,
                headers: headers_to_host(response.headers),
                body: response.body,
                error: String::new(),
            },
            Err(error) => {
                let (outcome, message) = match error {
                    HttpError::Network(message) => (HostHttpOutcome::Network, message),
                    HttpError::Timeout => (HostHttpOutcome::Timeout, String::new()),
                    HttpError::Cancelled => (HostHttpOutcome::Cancelled, String::new()),
                };
                HostHttpResponse {
                    outcome,
                    status: 0,
                    headers: Vec::new(),
                    body: Vec::new(),
                    error: message,
                }
            }
        };
        ffi::probe_http_done(token, response);
    });
    QtHttp.send(request, done).0
}

fn probe_http_cancel(id: u64) {
    QtHttp.cancel(RequestId(id));
}

fn probe_process(command: HostCommand, token: u64) -> u64 {
    let command = Command {
        program: command.program,
        args: command.args,
        working_dir: command.working_dir,
        env: command
            .env
            .into_iter()
            .map(|e| (e.name, (!e.unset).then_some(e.value)))
            .collect(),
        stdin: command.input,
    };
    let done: ProcessCallback = Box::new(move |output| {
        let (exit, code, error) = match output.exit {
            Exit::Code(code) => (HostExit::Code, code, String::new()),
            Exit::Crashed => (HostExit::Crashed, 0, String::new()),
            Exit::FailedToStart(message) => (HostExit::FailedToStart, 0, message),
        };
        ffi::probe_process_done(
            token,
            HostOutput {
                exit,
                code,
                output: output.stdout,
                errors: output.stderr,
                error,
            },
        );
    });
    QtSpawner.spawn(command, done).0
}

fn probe_process_kill(id: u64) {
    QtSpawner.kill(ProcessId(id));
}

fn probe_clock() -> HostClockReading {
    let clock = QtClock;
    let local = clock.now_local();
    let date = crate::dates::Date::from_jiff(local.date());
    HostClockReading {
        year: date.year,
        month: date.month,
        day: date.day,
        hour: local.hour() as u8,
        minute: local.minute() as u8,
        second: local.second() as u8,
        millisecond: local.millisecond() as u16,
        utc_ms: clock.now_utc_ms(),
        monotonic_ms: clock.monotonic_ms(),
    }
}
