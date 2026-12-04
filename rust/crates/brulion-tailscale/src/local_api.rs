//! tailscaled's LocalAPI, read only: GET /localapi/v0/status and GET
//! /localapi/v0/whois?addr=<ip:port> over its local socket — on Linux
//! /run/tailscale/tailscaled.sock (also /var/run/…; macOS' open-source tailscaled
//! /var/run/tailscaled.socket), on Windows the named pipe
//! `\\.\pipe\ProtectedPrefix\Administrators\Tailscale\tailscaled`; BRULION_TAILSCALE_SOCKET names
//! another (a tailscaled started with --socket, tests). Both are open to every user of the
//! computer for reading, as `tailscale status` is. Where the socket cannot be reached (the macOS
//! app, which talks to its CLI otherwise) the `tailscale` program answers the same:
//! `tailscale status --json`, `tailscale whois --json <ip:port>`.
//!
//! Plain HTTP/1.0 (no keep-alive, no chunks: the whole answer, then the socket closes), the Host
//! "local-tailscaled.sock" tailscaled insists on. Nothing is ever written to tailscaled.
//!
//! # The I/O is lent (R7)
//!
//! The C++ `LocalApi` is asynchronous over `QLocalSocket` and `QProcess`. Here it is blocking over
//! two traits the host implements — [`LocalSocket`] (connect, write the request, read until the
//! peer closes) and [`Spawner`] (run a program, collect its output) — and runs on a thread the
//! host owns, which posts the result back (the C++ guarantee "a callback never comes after the
//! object is gone" is the host's then). Where the socket and the program are found
//! ([`default_socket_path`], [`default_program`]) is asked of an [`Environment`].

use crate::qt;
use crate::{HostAddress, Identity, Status, parse_status, parse_whois};

/// The Host tailscaled's LocalAPI answers to (any other: 403 "invalid localapi request").
const LOCAL_API_HOST: &str = "local-tailscaled.sock";
/// The largest answer read (a status with many devices stays far below).
pub const MAX_ANSWER_BYTES: u64 = 16 * 1024 * 1024;
/// How long one question may take by default.
pub const DEFAULT_TIMEOUT_MS: u64 = 5000;
/// tailscaled's pipe on Windows.
pub const WINDOWS_PIPE: &str = r"\\.\pipe\ProtectedPrefix\Administrators\Tailscale\tailscaled";

/// One answer: an HTTP status (0: none — `error` says why) and its body.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Answer {
    pub status: i32,
    pub body: Vec<u8>,
    pub error: String,
}

impl Answer {
    fn failed(error: impl Into<String>) -> Self {
        Self {
            error: error.into(),
            ..Self::default()
        }
    }
}

/// Why an exchange over the socket ended without the peer closing it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SocketError {
    /// Nothing came back within the time.
    Timeout,
    /// More than the allowed bytes came.
    TooLarge,
    /// The socket could not be reached or failed (`QLocalSocket::errorString()`).
    NotReached(String),
}

/// A local socket (a Unix socket or a Windows named pipe), lent by the host.
pub trait LocalSocket {
    /// Connects to `path`, writes `request` once connected, and reads until the peer closes the
    /// connection (its answer, all of it), giving up after `timeout_ms` or beyond `max_bytes`.
    fn exchange(
        &mut self,
        path: &str,
        request: &[u8],
        max_bytes: u64,
        timeout_ms: u64,
    ) -> Result<Vec<u8>, SocketError>;
}

/// How a program ended.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct ProgramOutput {
    /// It exited by itself (not by a signal or a crash).
    pub normal_exit: bool,
    pub exit_code: i32,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

/// Why a program gave no output.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SpawnError {
    /// It did not end within the time (the host killed it).
    Timeout,
    /// It did not start (`QProcess::errorString()`).
    FailedToStart(String),
}

/// Runs programs for the crate, lent by the host (R7: no process inside the crate).
pub trait Spawner {
    /// Runs `program` with `arguments` (no shell, no standard input), giving up after
    /// `timeout_ms`.
    fn run(
        &mut self,
        program: &str,
        arguments: &[String],
        timeout_ms: u64,
    ) -> Result<ProgramOutput, SpawnError>;
}

/// What the host's environment says, for [`default_socket_path`] and [`default_program`].
pub trait Environment {
    /// An environment variable (`None`: not set).
    fn var(&self, name: &str) -> Option<String>;
    /// A file is there.
    fn exists(&self, path: &str) -> bool;
    /// A file is there and may be run.
    fn is_executable(&self, path: &str) -> bool;
    /// `name` found on PATH (`QStandardPaths::findExecutable`).
    fn find_executable(&self, name: &str) -> Option<String>;
    /// The kernel is Windows'.
    fn is_windows(&self) -> bool;
}

/// BRULION_TAILSCALE_SOCKET, else the platform's place where one is there (Windows: its pipe;
/// elsewhere the first that exists of /run/tailscale/tailscaled.sock,
/// /var/run/tailscale/tailscaled.sock, /var/run/tailscaled.socket; "" none).
pub fn default_socket_path(env: &dyn Environment) -> String {
    let given = env.var("BRULION_TAILSCALE_SOCKET").unwrap_or_default();
    if !given.trim().is_empty() {
        return given.trim().to_owned();
    }
    if env.is_windows() {
        return WINDOWS_PIPE.to_owned();
    }
    [
        "/run/tailscale/tailscaled.sock",
        "/var/run/tailscale/tailscaled.sock",
        "/var/run/tailscaled.socket",
    ]
    .into_iter()
    .find(|path| env.exists(path))
    .unwrap_or_default()
    .to_owned()
}

/// BRULION_TAILSCALE_PROGRAM (set, even empty: it alone), else `tailscale` on PATH, else the
/// macOS app's (/Applications/Tailscale.app/Contents/MacOS/Tailscale; "" none).
pub fn default_program(env: &dyn Environment) -> String {
    if let Some(given) = env.var("BRULION_TAILSCALE_PROGRAM") {
        return given.trim().to_owned();
    }
    if let Some(on_path) = env.find_executable("tailscale").filter(|p| !p.is_empty()) {
        return on_path;
    }
    let mac = "/Applications/Tailscale.app/Contents/MacOS/Tailscale";
    if env.is_executable(mac) {
        return mac.to_owned();
    }
    String::new()
}

/// An HTTP answer read whole ("HTTP/1.0 200 OK\r\n…\r\n\r\n<body>"): its status (0 when it is
/// none) and its body (to Content-Length where it gives one).
pub fn parse_http_answer(bytes: &[u8]) -> Answer {
    let head_end = bytes.windows(4).position(|w| w == b"\r\n\r\n");
    let Some(head_end) = head_end.filter(|_| bytes.starts_with(b"HTTP/1.")) else {
        return Answer::failed(if bytes.is_empty() {
            "tailscaled closed the connection without an answer"
        } else {
            "tailscaled's answer is no HTTP"
        });
    };
    let lines: Vec<&[u8]> = bytes[..head_end].split(|&c| c == b'\n').collect();
    let status_line = trimmed(lines.first().copied().unwrap_or_default());
    let status = status_line
        .split(|&c| c == b' ')
        .nth(1)
        .and_then(qt::bytes_to_i64)
        .and_then(|s| i32::try_from(s).ok());
    let Some(status) = status.filter(|s| (100..=599).contains(s)) else {
        return Answer::failed("tailscaled's answer has no status");
    };
    let mut length: i64 = -1;
    for line in &lines[1..] {
        let line = trimmed(line);
        let Some(colon) = line.iter().position(|&c| c == b':').filter(|&c| c > 0) else {
            continue;
        };
        let name = trimmed(&line[..colon]);
        if name.eq_ignore_ascii_case(b"Content-Length") {
            length = qt::bytes_to_i64(trimmed(&line[colon + 1..])).unwrap_or(0);
        }
        if name.eq_ignore_ascii_case(b"Transfer-Encoding") {
            // (HTTP/1.0 is asked for: tailscaled never chunks its answer then.)
            return Answer::failed("tailscaled's answer is chunked");
        }
    }
    let mut a = Answer {
        status,
        body: bytes[head_end + 4..].to_vec(),
        error: String::new(),
    };
    if length >= 0 && (length as u64) < a.body.len() as u64 {
        a.body.truncate(length as usize);
    }
    if length >= 0 && (a.body.len() as u64) < length as u64 {
        a.status = 0;
        a.error = "tailscaled's answer was cut off".to_owned();
    }
    a
}

/// `QByteArray::trimmed()`: ASCII white space off both ends.
fn trimmed(bytes: &[u8]) -> &[u8] {
    let start = bytes
        .iter()
        .position(|&c| !qt::ascii_space(c))
        .unwrap_or(bytes.len());
    let end = bytes
        .iter()
        .rposition(|&c| !qt::ascii_space(c))
        .map_or(start, |e| e + 1);
    &bytes[start..end]
}

/// "ip:port" as tailscaled's whois takes it: IPv4 (also an IPv4-mapped IPv6 address) plain, IPv6
/// in brackets.
fn peer_text(address: &HostAddress, port: u16) -> String {
    match address.to_ipv4_address() {
        Some(v4) => format!("{}:{port}", HostAddress::from_ipv4(v4)),
        None => format!("[{address}]:{port}"),
    }
}

/// The LocalAPI client.
#[derive(Clone, Debug)]
pub struct LocalApi {
    socket: String,
    program: String,
    timeout_ms: u64,
}

impl LocalApi {
    /// A client of the socket at `socket_path` ("" none) and the `program` asked when it is not
    /// reached ("" none) — [`default_socket_path`] and [`default_program`] as the C++ starts.
    pub fn new(socket_path: impl Into<String>, program: impl Into<String>) -> Self {
        Self {
            socket: socket_path.into(),
            program: program.into(),
            timeout_ms: DEFAULT_TIMEOUT_MS,
        }
    }

    pub fn set_socket_path(&mut self, path: impl Into<String>) {
        self.socket = path.into();
    }

    pub fn socket_path(&self) -> &str {
        &self.socket
    }

    pub fn set_program(&mut self, program: impl Into<String>) {
        self.program = program.into();
    }

    pub fn program(&self) -> &str {
        &self.program
    }

    /// How long one question may take.
    pub fn set_timeout_ms(&mut self, ms: u64) {
        self.timeout_ms = ms;
    }

    /// GET `path_and_query` ("/localapi/v0/status") over the socket.
    pub fn get(&self, socket: &mut dyn LocalSocket, path_and_query: &str) -> Answer {
        if self.socket.is_empty() {
            return Answer::failed(
                "tailscaled's socket is not there (is Tailscale installed and running?)",
            );
        }
        let request = format!(
            "GET {path_and_query} HTTP/1.0\r\nHost: {LOCAL_API_HOST}\r\nAccept: application/json\r\nUser-Agent: brulion\r\n\r\n"
        );
        match socket.exchange(
            &self.socket,
            request.as_bytes(),
            MAX_ANSWER_BYTES,
            self.timeout_ms,
        ) {
            Ok(bytes) => parse_http_answer(&bytes),
            Err(SocketError::Timeout) => Answer::failed("tailscaled did not answer in time"),
            Err(SocketError::TooLarge) => Answer::failed("tailscaled's answer is too large"),
            Err(SocketError::NotReached(why)) => {
                Answer::failed(format!("tailscaled not reached: {why}"))
            }
        }
    }

    fn via_program(&self, spawner: &mut dyn Spawner, arguments: &[&str]) -> Answer {
        if self.program.is_empty() {
            return Answer::default();
        }
        let arguments: Vec<String> = arguments.iter().map(|a| (*a).to_owned()).collect();
        match spawner.run(&self.program, &arguments, self.timeout_ms) {
            Err(SpawnError::Timeout) => Answer::failed("tailscale did not answer in time"),
            Err(SpawnError::FailedToStart(why)) => {
                Answer::failed(format!("tailscale did not start: {why}"))
            }
            Ok(out) => {
                let mut stdout = out.stdout;
                stdout.truncate(MAX_ANSWER_BYTES as usize);
                // (QString::fromUtf8: invalid sequences as U+FFFD, a leading byte order mark
                // dropped.)
                let err = String::from_utf8_lossy(&out.stderr);
                let err = err.strip_prefix('\u{feff}').unwrap_or(&err);
                let err = qt::left_utf16(err.trim(), 300).to_owned();
                if out.normal_exit && out.exit_code == 0 {
                    return Answer {
                        status: 200,
                        body: stdout,
                        error: String::new(),
                    };
                }
                // (`tailscale whois` of an address it does not know: "no match for IP:port".)
                if qt::contains_ignoring_case(&err, "no match") {
                    return Answer {
                        status: 404,
                        body: err.into_bytes(),
                        error: String::new(),
                    };
                }
                Answer::failed(if err.is_empty() {
                    format!("tailscale exited with {}", out.exit_code)
                } else {
                    err
                })
            }
        }
    }

    /// The socket's answer, else (not reached, a program set) the program's.
    fn ask(
        &self,
        socket: &mut dyn LocalSocket,
        spawner: &mut dyn Spawner,
        path_and_query: &str,
        arguments: &[&str],
    ) -> Answer {
        let a = self.get(socket, path_and_query);
        if a.status == 0 && !self.program.is_empty() {
            // (Not reached: the program, which finds its daemon however this platform does it.)
            let b = self.via_program(spawner, arguments);
            return if b.status == 0 && b.error.is_empty() {
                Answer::failed(a.error)
            } else {
                b
            };
        }
        a
    }

    /// This computer in its tailnet; the error when tailscaled answered nothing usable.
    pub fn status(
        &self,
        socket: &mut dyn LocalSocket,
        spawner: &mut dyn Spawner,
    ) -> Result<Status, String> {
        let a = self.ask(
            socket,
            spawner,
            "/localapi/v0/status",
            &["status", "--json"],
        );
        if a.status != 200 {
            return Err(if a.status == 0 {
                a.error
            } else {
                format!("tailscaled answered {}", a.status)
            });
        }
        parse_status(&a.body)
    }

    /// Who is at `address`:`port`: `Ok(None)` when tailscaled knows nobody there (404), an error
    /// when it was not asked (not reached, a malformed answer).
    pub fn whois(
        &self,
        socket: &mut dyn LocalSocket,
        spawner: &mut dyn Spawner,
        address: &HostAddress,
        port: u16,
    ) -> Result<Option<Identity>, String> {
        let addr = peer_text(address, port);
        let target = format!("/localapi/v0/whois?addr={}", qt::encode_query_value(&addr));
        let a = self.ask(socket, spawner, &target, &["whois", "--json", &addr]);
        match a.status {
            404 => Ok(None),
            200 => parse_whois(&a.body).map(Some),
            0 => Err(a.error),
            status => Err(format!("tailscaled answered {status}")),
        }
    }
}
