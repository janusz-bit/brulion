//! Windows named-pipe IPC transport (`\\.\pipe\...`) for `brulion-cli` and `brulion` desktop.
//!
//! Pure safe Rust (`#![forbid(unsafe_code)]`) matching Qt's `QLocalSocket` named-pipe naming on
//! Windows: `\\.\pipe\<name>`. `pipe_path_for_key` is available on all platforms so path
//! normalization is unit-tested on Linux as well as Windows.

#[cfg(windows)]
use std::fs::{File, OpenOptions};
#[cfg(windows)]
use std::io::{Read, Write};
#[cfg(windows)]
use std::time::{Duration, Instant};

#[cfg(windows)]
use brulion_qtjson::Object;

#[cfg(windows)]
use crate::client::{ClientSession, Response, SOCKET_VARIABLE, answer_to};
#[cfg(windows)]
use crate::protocol::MAX_LINE_BYTES;

/// Prefix for local Windows named pipes.
pub const WINDOWS_PIPE_PREFIX: &str = r"\\.\pipe\";

/// Returns `true` when opening a Windows named pipe failed solely because no server currently
/// listens on that pipe (`ERROR_FILE_NOT_FOUND` = 2 / `ErrorKind::NotFound`).
///
/// Just like Unix's `connect_trusted`, `ControlClient::connect` leaves `error_string()` empty in
/// this case so callers such as `brulion-cli` report `app_not_running` instead of `foreign_socket`.
pub fn is_pipe_not_found(err: &std::io::Error) -> bool {
    err.kind() == std::io::ErrorKind::NotFound || err.raw_os_error() == Some(2)
}

/// Converts an IPC key (bare name like `brulion-0123456789abcdef-control`, Unix-style path, or
/// already-prefixed Windows pipe path) into a canonical Windows named pipe path
/// `\\.\pipe\<sanitized>`.
pub fn pipe_path_for_key(key: &str) -> String {
    let trimmed = key.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    if trimmed.starts_with(WINDOWS_PIPE_PREFIX) {
        return trimmed.to_owned();
    }
    // Extract final path component if a directory-prefixed key was passed (like Unix runtime dir),
    // and strip characters illegal in pipe names (`\`, `/`, `:`).
    let leaf = trimmed
        .rsplit(['/', '\\'])
        .find(|seg| !seg.is_empty())
        .unwrap_or(trimmed);
    let sanitized: String = leaf
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') {
                c
            } else {
                '_'
            }
        })
        .collect();
    if sanitized.is_empty() {
        return String::new();
    }
    format!("{WINDOWS_PIPE_PREFIX}{sanitized}")
}

/// Blocking Windows named-pipe remote-control client, matching Unix [`crate::transport::ControlClient`].
#[cfg(windows)]
pub struct ControlClient {
    key: String,
    session: ClientSession,
    file: Option<File>,
    buffer: Vec<u8>,
    error: String,
}

#[cfg(windows)]
impl ControlClient {
    pub fn with_environment(key: &str, get: impl Fn(&str) -> Option<String>) -> Self {
        let env_socket = get(SOCKET_VARIABLE).unwrap_or_default();
        let effective = if !env_socket.trim().is_empty() {
            env_socket.trim().to_owned()
        } else {
            key.trim().to_owned()
        };
        Self {
            key: pipe_path_for_key(&effective),
            session: ClientSession::from_environment(get),
            file: None,
            buffer: Vec::new(),
            error: String::new(),
        }
    }

    pub fn set_identity(&mut self, token: &str, client: &str) {
        self.session.set_identity(token, client);
    }

    pub fn token(&self) -> &str {
        self.session.token()
    }

    pub fn client(&self) -> &str {
        self.session.client()
    }

    pub fn error_string(&self) -> &str {
        &self.error
    }

    pub fn connect(&mut self, timeout: Duration) -> bool {
        self.file = None;
        self.buffer.clear();
        self.error.clear();
        self.session.reset();
        if self.key.is_empty() {
            self.error = "Empty IPC pipe name".to_owned();
            return false;
        }
        let deadline = Instant::now() + timeout.max(Duration::from_millis(50));
        let opened = loop {
            match OpenOptions::new().read(true).write(true).open(&self.key) {
                Ok(f) => break Ok(f),
                Err(e) => {
                    // ERROR_PIPE_BUSY (231) or ERROR_SEM_TIMEOUT (121): retry until deadline.
                    let busy = matches!(e.raw_os_error(), Some(231 | 121));
                    if busy && Instant::now() < deadline {
                        std::thread::sleep(Duration::from_millis(15));
                        continue;
                    }
                    break Err(e);
                }
            }
        };
        let file = match opened {
            Ok(f) => f,
            Err(e) => {
                if !is_pipe_not_found(&e) {
                    self.error = e.to_string();
                }
                return false;
            }
        };
        self.file = Some(file);

        if let Some(params) = self.session.hello_params() {
            let reply = self.send_and_read("hello", &params);
            if !reply.ok && !reply.transport_error {
                self.session.refuse(reply);
            }
        }
        true
    }

    pub fn call(&mut self, method: &str, params: &Object, _timeout: Duration) -> Response {
        if let Some(refused) = self.session.refusal() {
            return refused.clone();
        }
        if self.file.is_none() {
            return Response::transport_failure("disconnected", "Not connected to Brulion");
        }
        self.send_and_read(method, params)
    }

    fn send_and_read(&mut self, method: &str, params: &Object) -> Response {
        let Some(file) = self.file.as_mut() else {
            return Response::transport_failure("disconnected", "Pipe is closed");
        };
        let (id, line) = self.session.next_request(method, params);
        if let Err(e) = file.write_all(&line).and_then(|()| file.flush()) {
            self.error = e.to_string();
            self.file = None;
            return Response::transport_failure("disconnected", &self.error);
        }

        let mut chunk = [0u8; 4096];
        loop {
            while let Some(end) = self.buffer.iter().position(|&b| b == b'\n') {
                let raw: Vec<u8> = self.buffer.drain(..=end).collect();
                if let Some(resp) = answer_to(&raw, id) {
                    return resp;
                }
            }
            if self.buffer.len() > MAX_LINE_BYTES {
                self.error = "Response line exceeded maximum size".to_owned();
                self.buffer.clear();
                self.file = None;
                return Response::transport_failure("no_answer", &self.error);
            }
            let Some(file) = self.file.as_mut() else {
                return Response::transport_failure("disconnected", "Pipe is closed");
            };
            match file.read(&mut chunk) {
                Ok(0) => {
                    self.error = "The app closed the connection".to_owned();
                    self.file = None;
                    return Response::transport_failure("no_answer", &self.error);
                }
                Ok(n) => {
                    self.buffer.extend_from_slice(&chunk[..n]);
                }
                Err(e) => {
                    self.error = e.to_string();
                    self.file = None;
                    return Response::transport_failure("disconnected", &self.error);
                }
            }
        }
    }
}

#[cfg(windows)]
impl std::fmt::Debug for ControlClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ControlClient")
            .field("key", &self.key)
            .field("connected", &self.file.is_some())
            .field("error", &self.error)
            .finish()
    }
}

/// Windows named-pipe single-instance probe & message sender, matching Unix
/// [`crate::transport::SingleInstance`].
#[cfg(windows)]
#[derive(Debug)]
pub struct SingleInstance {
    pipe: String,
    error: String,
}

#[cfg(windows)]
impl SingleInstance {
    pub fn new(key: &str) -> Self {
        Self {
            pipe: pipe_path_for_key(key),
            error: String::new(),
        }
    }

    pub fn error_string(&self) -> &str {
        &self.error
    }

    pub fn is_primary_running(&mut self, timeout: Duration) -> bool {
        self.error.clear();
        if self.pipe.is_empty() {
            return false;
        }
        let deadline = Instant::now() + timeout.max(Duration::from_millis(50));
        loop {
            match OpenOptions::new().read(true).write(true).open(&self.pipe) {
                Ok(_) => return true,
                Err(e) => match e.raw_os_error() {
                    // ERROR_PIPE_BUSY (231) proves a primary server pipe exists and is busy.
                    Some(231) => return true,
                    Some(121) if Instant::now() < deadline => {
                        std::thread::sleep(Duration::from_millis(10));
                    }
                    _ => return false,
                },
            }
        }
    }

    pub fn send_to_primary(&mut self, message: &[u8], timeout: Duration) -> bool {
        self.error.clear();
        if self.pipe.is_empty() {
            self.error = "Empty IPC pipe name".to_owned();
            return false;
        }
        let deadline = Instant::now() + timeout.max(Duration::from_millis(50));
        let mut file = loop {
            match OpenOptions::new().read(true).write(true).open(&self.pipe) {
                Ok(f) => break f,
                Err(e) => {
                    if matches!(e.raw_os_error(), Some(231 | 121)) && Instant::now() < deadline {
                        std::thread::sleep(Duration::from_millis(15));
                        continue;
                    }
                    self.error = e.to_string();
                    return false;
                }
            }
        };
        let mut payload = message.to_vec();
        if !payload.ends_with(b"\n") {
            payload.push(b'\n');
        }
        if let Err(e) = file.write_all(&payload).and_then(|()| file.flush()) {
            self.error = e.to_string();
            return false;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pipe_path_normalizes_bare_keys_unix_paths_and_existing_pipes() {
        assert_eq!(
            pipe_path_for_key("brulion-0123456789abcdef-control"),
            r"\\.\pipe\brulion-0123456789abcdef-control"
        );
        assert_eq!(
            pipe_path_for_key("/run/user/1000/brulion-abcdef0123456789-control"),
            r"\\.\pipe\brulion-abcdef0123456789-control"
        );
        assert_eq!(
            pipe_path_for_key(r"\\.\pipe\brulion-custom"),
            r"\\.\pipe\brulion-custom"
        );
        assert_eq!(pipe_path_for_key("   "), "");
    }

    #[test]
    fn not_found_pipe_errors_are_distinguished_from_access_denied() {
        assert!(is_pipe_not_found(&std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "pipe missing",
        )));
        assert!(is_pipe_not_found(&std::io::Error::from_raw_os_error(2)));
        assert!(!is_pipe_not_found(&std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "access denied",
        )));
    }
}
