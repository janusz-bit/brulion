//! The control protocol on a loopback port, for the app's own end-to-end tests (`tests/desktop`,
//! docs/TAURI.md "Testing the real app"). Compiled only with the `e2e` feature and listening only
//! when the app is started with `BRULION_E2E_CONTROL=<file>`.
//!
//! The app's remote control (docs/CLI.md "Remote control") is a socket in the user's runtime
//! folder; Windows has none yet. So that the same tests drive the real app there too, this
//! transport serves the same protocol ([`brulion_ipc::server::ControlServer`]) on
//! `127.0.0.1:<a free port>` and writes `{"port", "token", "pid"}` into `<file>` for the test
//! that started the app. Other users of the machine can reach a loopback port, so nothing is
//! answered before `hello {token}` shows the token (256 random bits, compared in constant time):
//! the server is not open, the test holds its one grant.

#![forbid(unsafe_code)]

use std::collections::HashMap;
use std::io::{ErrorKind, Read, Write};
use std::net::{Ipv4Addr, Shutdown, TcpListener, TcpStream};
use std::path::{Path, PathBuf};

use brulion_ipc::protocol::ControlRequest;
use brulion_ipc::server::{ConnId, ControlReply, ControlServer, GrantScope, ServerAction};
use brulion_qtjson::{Object as QtObject, Value as QtValue};

use crate::ipc_server::{ControlTransport, IpcShared};

/// Names the file the port and the token are written to; without it nothing listens.
pub const E2E_CONTROL_VARIABLE: &str = "BRULION_E2E_CONTROL";

struct Connection {
    stream: TcpStream,
    /// What a slow reader has not taken yet.
    out: Vec<u8>,
}

/// The control protocol on `127.0.0.1`, for the holder of the token alone.
pub struct TcpControl {
    server: ControlServer,
    listener: Option<TcpListener>,
    connections: HashMap<ConnId, Connection>,
    next_conn: ConnId,
    file: PathBuf,
    token: String,
    port: u16,
    error: String,
}

fn random_words() -> [u32; 8] {
    let bytes = brulion_crypto::random_bytes(32, None);
    let mut words = [0u32; 8];
    let (quads, _) = bytes.as_chunks::<4>();
    for (word, quad) in words.iter_mut().zip(quads) {
        *word = u32::from_be_bytes(*quad);
    }
    words
}

/// Writes `text` to `path` in one step, readable by the user alone where the system has modes.
fn write_private(path: &Path, text: &str) -> std::io::Result<()> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let partial = path.with_file_name(format!(".{name}.{}.part", std::process::id()));
    {
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        options.open(&partial)?.write_all(text.as_bytes())?;
    }
    std::fs::rename(&partial, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&partial);
    })
}

/// Sends what fits now; false when the connection is gone.
fn flush(stream: &mut TcpStream, out: &mut Vec<u8>) -> bool {
    while !out.is_empty() {
        match stream.write(out) {
            Ok(0) => return false,
            Ok(n) => {
                out.drain(..n);
            }
            Err(e) if e.kind() == ErrorKind::WouldBlock => return true,
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(_) => return false,
        }
    }
    true
}

impl TcpControl {
    /// Not listening yet; `file` is where [`ControlTransport::listen`] writes the port and the
    /// token.
    pub fn new(file: PathBuf) -> TcpControl {
        let mut server = ControlServer::new();
        server.set_has_handler(true);
        // Not open: before `hello` shows the token nothing is answered but `unauthorized`.
        server.set_open(false);
        let token = server.add_grant("e2e", GrantScope::Full, random_words());
        TcpControl {
            server,
            listener: None,
            connections: HashMap::new(),
            next_conn: 1,
            file,
            token,
            port: 0,
            error: String::new(),
        }
    }

    /// The transport the environment asks for ([`E2E_CONTROL_VARIABLE`]), if it does.
    pub fn from_environment() -> Option<TcpControl> {
        let file = std::env::var_os(E2E_CONTROL_VARIABLE)?;
        if file.is_empty() {
            return None;
        }
        Some(TcpControl::new(PathBuf::from(file)))
    }

    /// Does what the server asked: writes and closes; the requests for the app are returned.
    fn carry_out(&mut self) -> Vec<(Box<ControlRequest>, ControlReply)> {
        let mut requests = Vec::new();
        for action in self.server.take_actions() {
            match action {
                ServerAction::Write { conn, bytes } => {
                    if let Some(c) = self.connections.get_mut(&conn) {
                        c.out.extend_from_slice(&bytes);
                        if !flush(&mut c.stream, &mut c.out) {
                            self.connections.remove(&conn);
                            self.server.disconnect(conn);
                        }
                    }
                }
                ServerAction::Close { conn } => {
                    if let Some(mut c) = self.connections.remove(&conn) {
                        let _ = flush(&mut c.stream, &mut c.out);
                        let _ = c.stream.shutdown(Shutdown::Both);
                    }
                }
                ServerAction::Request { request, reply } => requests.push((request, reply)),
                ServerAction::Refused { .. } => {}
            }
        }
        for c in self.connections.values_mut() {
            if !c.out.is_empty() {
                let _ = flush(&mut c.stream, &mut c.out);
            }
        }
        requests
    }
}

impl ControlTransport for TcpControl {
    fn wanted(&self, _shared: &IpcShared) -> bool {
        true
    }

    fn is_main(&self) -> bool {
        false
    }

    fn listen(&mut self) -> bool {
        self.close();
        let bound = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).and_then(|listener| {
            listener.set_nonblocking(true)?;
            let port = listener.local_addr()?.port();
            let note = serde_json::json!({
                "port": port,
                "token": self.token,
                "pid": std::process::id(),
            });
            write_private(&self.file, &note.to_string())?;
            Ok((listener, port))
        });
        match bound {
            Ok((listener, port)) => {
                self.listener = Some(listener);
                self.port = port;
                self.error.clear();
                true
            }
            Err(e) => {
                self.error = format!("the end-to-end control port: {e}");
                false
            }
        }
    }

    fn close(&mut self) {
        self.connections.clear();
        self.server.close_all();
        let _ = self.server.take_actions();
        if self.listener.take().is_some() {
            let _ = std::fs::remove_file(&self.file);
        }
        self.port = 0;
    }

    fn address(&self) -> String {
        format!("127.0.0.1:{}", self.port)
    }

    fn error(&self) -> String {
        self.error.clone()
    }

    fn poll(&mut self) -> Vec<(Box<ControlRequest>, ControlReply)> {
        if let Some(listener) = &self.listener {
            loop {
                match listener.accept() {
                    Ok((stream, peer)) => {
                        if !peer.ip().is_loopback() || stream.set_nonblocking(true).is_err() {
                            continue;
                        }
                        let _ = stream.set_nodelay(true);
                        let conn = self.next_conn;
                        self.next_conn += 1;
                        self.connections.insert(
                            conn,
                            Connection {
                                stream,
                                out: Vec::new(),
                            },
                        );
                        // Who connects cannot be told on a port: the token is what lets it in.
                        self.server.accept(conn, 0, 0);
                    }
                    Err(e) if e.kind() == ErrorKind::Interrupted => {}
                    Err(_) => break,
                }
            }
        }
        let mut conns: Vec<ConnId> = self.connections.keys().copied().collect();
        conns.sort_unstable();
        let mut gone = Vec::new();
        for conn in conns {
            let Some(c) = self.connections.get_mut(&conn) else {
                continue;
            };
            let mut data = Vec::new();
            let mut chunk = [0u8; 16 * 1024];
            let closed = loop {
                match c.stream.read(&mut chunk) {
                    Ok(0) => break true,
                    Ok(n) => data.extend_from_slice(&chunk[..n]),
                    Err(e) if e.kind() == ErrorKind::WouldBlock => break false,
                    Err(e) if e.kind() == ErrorKind::Interrupted => {}
                    Err(_) => break true,
                }
            };
            if !data.is_empty() {
                self.server.receive(conn, &data);
            }
            if closed {
                gone.push(conn);
            }
        }
        let requests = self.carry_out();
        for conn in gone {
            self.server.disconnect(conn);
            self.connections.remove(&conn);
        }
        requests
    }

    fn answer_ok(&mut self, reply: &ControlReply, result: &QtValue) -> bool {
        let sent = self.server.answer_ok(reply, result);
        let _ = self.carry_out();
        sent
    }

    fn answer_fail(
        &mut self,
        reply: &ControlReply,
        code: &str,
        message: &str,
        details: &QtObject,
    ) -> bool {
        let sent = self.server.answer_fail(reply, code, message, details);
        let _ = self.carry_out();
        sent
    }

    fn is_connected(&self, reply: &ControlReply) -> bool {
        self.server.is_connected(reply)
    }
}

impl Drop for TcpControl {
    fn drop(&mut self) {
        self.close();
    }
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader};
    use std::time::{Duration, Instant};

    use super::*;

    struct Client {
        reader: BufReader<TcpStream>,
        next_id: i64,
    }

    impl Client {
        fn connect(port: u16) -> Client {
            let stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_millis(20)))
                .unwrap();
            Client {
                reader: BufReader::new(stream),
                next_id: 1,
            }
        }

        fn send(&mut self, method: &str, params: serde_json::Value) -> i64 {
            let id = self.next_id;
            self.next_id += 1;
            let line = serde_json::json!({ "id": id, "method": method, "params": params });
            self.reader
                .get_mut()
                .write_all(format!("{line}\n").as_bytes())
                .unwrap();
            id
        }

        /// The next response line, while the server keeps turning.
        fn receive(
            &mut self,
            server: &mut TcpControl,
            answer: &serde_json::Value,
        ) -> serde_json::Value {
            let deadline = Instant::now() + Duration::from_secs(5);
            let mut line = String::new();
            loop {
                for (request, reply) in server.poll() {
                    // Whatever the app is asked, this test's app answers with `answer`.
                    assert!(!request.method.is_empty());
                    let result = brulion_qtjson::parse(answer.to_string().as_bytes()).unwrap();
                    assert!(server.answer_ok(&reply, &result));
                }
                match self.reader.read_line(&mut line) {
                    Ok(n) if n > 0 && line.ends_with('\n') => {
                        return serde_json::from_str(&line).unwrap();
                    }
                    _ => {}
                }
                assert!(Instant::now() < deadline, "no response line");
            }
        }
    }

    fn started() -> (tempfile::TempDir, TcpControl, serde_json::Value) {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("control").join("e2e.json");
        let mut server = TcpControl::new(file.clone());
        assert!(server.listen(), "{}", server.error());
        let note: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        (dir, server, note)
    }

    #[test]
    fn nothing_is_answered_before_the_token_is_shown() {
        let (_dir, mut server, note) = started();
        let port = u16::try_from(note["port"].as_u64().unwrap()).unwrap();
        let token = note["token"].as_str().unwrap().to_owned();
        assert_eq!(note["pid"], std::process::id());
        assert_eq!(token.len(), 64, "256 bits in hexadecimal");
        assert_eq!(server.address(), format!("127.0.0.1:{port}"));
        let app_answer = serde_json::json!({ "status": "ready", "text": "Zażółć gęślą jaźń" });

        let mut client = Client::connect(port);
        // Without the token: refused, and the app never hears of the request.
        let id = client.send("state", serde_json::json!({}));
        let refused = client.receive(&mut server, &app_answer);
        assert_eq!(refused["id"], id);
        assert_eq!(refused["ok"], false);
        assert_eq!(refused["error"]["code"], "unauthorized");

        // A wrong token is no grant either.
        client.send("hello", serde_json::json!({ "token": "0".repeat(64) }));
        let wrong = client.receive(&mut server, &app_answer);
        assert_eq!(wrong["error"]["code"], "unauthorized");
        client.send("state", serde_json::json!({}));
        assert_eq!(
            client.receive(&mut server, &app_answer)["error"]["code"],
            "unauthorized"
        );

        // With it the connection is let in, and its requests reach the app.
        client.send("hello", serde_json::json!({ "token": token }));
        let hello = client.receive(&mut server, &app_answer);
        assert_eq!(hello["ok"], true, "{hello}");
        let id = client.send("state", serde_json::json!({}));
        let state = client.receive(&mut server, &app_answer);
        assert_eq!(state["id"], id);
        assert_eq!(state["result"]["text"], "Zażółć gęślą jaźń");

        // Another connection starts without it again.
        let mut other = Client::connect(port);
        other.send("state", serde_json::json!({}));
        assert_eq!(
            other.receive(&mut server, &app_answer)["error"]["code"],
            "unauthorized"
        );
    }

    #[test]
    fn the_note_for_the_test_is_private_and_gone_when_the_port_closes() {
        let (dir, mut server, _note) = started();
        let file = dir.path().join("control").join("e2e.json");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&file).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        let port = u16::try_from(_note["port"].as_u64().unwrap()).unwrap();
        server.close();
        assert!(!file.exists());
        assert!(TcpStream::connect((Ipv4Addr::LOCALHOST, port)).is_err());

        // A file that cannot be written: no port is left open.
        let blocked = dir.path().join("control").join("a-file");
        std::fs::write(&blocked, b"x").unwrap();
        let mut refused = TcpControl::new(blocked.join("e2e.json"));
        assert!(!refused.listen());
        assert!(refused.error().contains("end-to-end control port"));
    }

    #[test]
    fn a_client_that_leaves_is_no_longer_connected() {
        let (_dir, mut server, note) = started();
        let port = u16::try_from(note["port"].as_u64().unwrap()).unwrap();
        let mut client = Client::connect(port);
        client.send("hello", serde_json::json!({ "token": note["token"] }));
        let _ = client.receive(&mut server, &serde_json::json!({}));
        client.send("waitFor", serde_json::json!({ "idle": true }));
        let deadline = Instant::now() + Duration::from_secs(5);
        let (_, reply) = loop {
            if let Some(found) = server.poll().into_iter().next() {
                break found;
            }
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(2));
        };
        assert!(server.is_connected(&reply));
        drop(client);
        let deadline = Instant::now() + Duration::from_secs(5);
        while server.is_connected(&reply) {
            let _ = server.poll();
            assert!(Instant::now() < deadline, "the server never saw it leave");
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(!server.answer_ok(&reply, &QtValue::Null));
    }
}
