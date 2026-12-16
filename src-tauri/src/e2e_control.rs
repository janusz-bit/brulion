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

use std::io::Write;
use std::net::{Ipv4Addr, TcpListener};
use std::path::{Path, PathBuf};

use brulion_ipc::protocol::ControlRequest;
use brulion_ipc::server::{ControlReply, ControlServer, GrantScope};
use brulion_qtjson::{Object as QtObject, Value as QtValue};

use crate::ipc_server::loopback::Connections;
use crate::ipc_server::{ControlTransport, IpcShared};

/// Names the file the port and the token are written to; without it nothing listens.
pub const E2E_CONTROL_VARIABLE: &str = "BRULION_E2E_CONTROL";

/// The control protocol on `127.0.0.1`, for the holder of the token alone.
pub struct TcpControl {
    server: ControlServer,
    listener: Option<TcpListener>,
    /// Bounded as the agent sharing's are (`crate::ipc_server::loopback`).
    connections: Connections,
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
            connections: Connections::new(),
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
        self.connections.carry_out(&mut self.server)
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
        self.connections
            .poll(self.listener.as_ref(), &mut self.server)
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
    use std::io::{BufRead, BufReader, ErrorKind};
    use std::net::TcpStream;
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

    use crate::ipc_server::loopback::{
        AUTH_DEADLINE, MAX_CONNECTIONS as CONNECTION_CAP, MAX_PENDING_OUT as OUT_CAP,
        MAX_READ_PER_POLL, MAX_UNAUTHENTICATED_LINE,
    };

    fn port_of(note: &serde_json::Value) -> u16 {
        u16::try_from(note["port"].as_u64().unwrap()).unwrap()
    }

    /// The next response line, `None` once the server closed the connection.
    fn next_line(client: &mut Client, server: &mut TcpControl) -> Option<serde_json::Value> {
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut line = String::new();
        loop {
            for (_, reply) in server.poll() {
                assert!(server.answer_ok(&reply, &QtValue::Null));
            }
            match client.reader.read_line(&mut line) {
                Ok(0) => return None,
                Ok(_) if line.ends_with('\n') => return Some(serde_json::from_str(&line).unwrap()),
                Ok(_) => {}
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
                Err(_) => return None,
            }
            assert!(Instant::now() < deadline, "no response line");
        }
    }

    /// Writes `payload` over and over without ever reading, while the server turns, until the
    /// connection is dropped (true) or `limit` bytes went out (false); the unsent output of every
    /// connection stays under the cap all along.
    fn flood(
        server: &mut TcpControl,
        stream: &mut TcpStream,
        payload: &[u8],
        limit: usize,
        answer: &QtValue,
    ) -> bool {
        stream.set_nonblocking(true).unwrap();
        let deadline = Instant::now() + Duration::from_secs(20);
        let mut sent = 0;
        while sent < limit {
            match stream.write(payload) {
                Ok(n) => sent += n,
                Err(e) if e.kind() == ErrorKind::WouldBlock => {}
                Err(_) => return true,
            }
            for (_, reply) in server.poll() {
                let _ = server.answer_ok(&reply, answer);
            }
            for c in server.connections.values() {
                assert!(
                    c.out.len() <= OUT_CAP,
                    "{} unsent bytes held for one connection",
                    c.out.len()
                );
            }
            if server.connections.is_empty() {
                return true;
            }
            assert!(Instant::now() < deadline, "the flood never ended");
        }
        false
    }

    #[test]
    fn an_unauthorized_flooder_that_never_reads_is_dropped_with_its_output_bounded() {
        for payload in [&b"x\n"[..], "błąd-zażółć\n".as_bytes()] {
            let (_dir, mut server, note) = started();
            let mut flooder = TcpStream::connect((Ipv4Addr::LOCALHOST, port_of(&note))).unwrap();
            assert!(
                flood(
                    &mut server,
                    &mut flooder,
                    &payload.repeat(4096),
                    50 * 1024 * 1024,
                    &QtValue::Null
                ),
                "the flooder is still connected"
            );
        }
    }

    #[test]
    fn a_granted_client_that_never_reads_its_answers_is_dropped_at_the_output_cap() {
        let (_dir, mut server, note) = started();
        let mut client = Client::connect(port_of(&note));
        client.send("hello", serde_json::json!({ "token": note["token"] }));
        assert_eq!(
            client.receive(&mut server, &serde_json::json!({}))["ok"],
            true
        );
        // Every answer is 64 KiB of Polish text; the client asks on and never reads.
        let big = serde_json::json!({ "text": "zażółć gęślą jaźń — ąćęłńóśźż ".repeat(1800) });
        let big = brulion_qtjson::parse(big.to_string().as_bytes()).unwrap();
        let mut stream = client.reader.get_ref().try_clone().unwrap();
        let line = format!(
            "{}\n",
            serde_json::json!({ "id": 7, "method": "state", "params": {} })
        );
        assert!(
            flood(
                &mut server,
                &mut stream,
                line.repeat(64).as_bytes(),
                usize::MAX,
                &big
            ),
            "the client that never reads is still connected"
        );
    }

    #[test]
    fn unauthorized_errors_end_the_connection_after_a_few() {
        let (_dir, mut server, note) = started();
        let mut client = Client::connect(port_of(&note));
        let mut burst = String::new();
        for i in 0..100 {
            burst.push_str(if i % 2 == 0 {
                "{\"id\":1,\"method\":\"state\",\"params\":{}}\n"
            } else {
                "błąd-zażółć\n"
            });
        }
        client.reader.get_mut().write_all(burst.as_bytes()).unwrap();
        let mut errors = 0;
        while let Some(answer) = next_line(&mut client, &mut server) {
            assert_eq!(answer["ok"], false, "{answer}");
            errors += 1;
            assert!(errors <= 16, "{errors} errors answered and still connected");
        }
    }

    #[test]
    fn a_connection_without_its_token_is_closed_after_the_deadline() {
        let (_dir, mut server, note) = started();
        let port = port_of(&note);
        let answer = serde_json::json!({ "text": "zażółć gęślą jaźń" });
        let mut granted = Client::connect(port);
        granted.send("hello", serde_json::json!({ "token": note["token"] }));
        assert_eq!(granted.receive(&mut server, &answer)["ok"], true);
        let mut silent = Client::connect(port);
        let _ = server.poll();
        assert_eq!(server.connections.len(), 2);

        // Before the deadline both stay; past it, only the granted one.
        let now = Instant::now();
        server
            .connections
            .expire(&mut server.server, now + AUTH_DEADLINE / 2);
        assert_eq!(server.connections.len(), 2);
        server
            .connections
            .expire(&mut server.server, now + AUTH_DEADLINE);
        assert_eq!(server.connections.len(), 1);
        assert_eq!(next_line(&mut silent, &mut server), None);
        server
            .connections
            .expire(&mut server.server, now + AUTH_DEADLINE * 1000);
        granted.send("state", serde_json::json!({}));
        assert_eq!(
            granted.receive(&mut server, &answer)["result"]["text"],
            "zażółć gęślą jaźń"
        );
    }

    #[test]
    fn one_turn_reads_a_bounded_amount_and_long_granted_requests_still_arrive_whole() {
        let (_dir, mut server, note) = started();
        let mut client = Client::connect(port_of(&note));
        client.send("hello", serde_json::json!({ "token": note["token"] }));
        assert_eq!(
            client.receive(&mut server, &serde_json::json!({}))["ok"],
            true
        );
        // A 3 MiB request of Polish text, written by a thread while the server turns.
        let text = "zażółć gęślą jaźń — ąćęłńóśźż ".repeat(100_000);
        let line = format!(
            "{}\n",
            serde_json::json!({
                "id": 9,
                "method": "chatSend",
                "params": { "path": "Czaty/żółw.md", "text": text }
            })
        );
        let mut writer = client.reader.get_ref().try_clone().unwrap();
        let sender = std::thread::spawn(move || writer.write_all(line.as_bytes()).unwrap());
        let deadline = Instant::now() + Duration::from_secs(20);
        let request = loop {
            let mut got = server.poll();
            for c in server.connections.values() {
                assert!(
                    c.read_last_poll <= MAX_READ_PER_POLL,
                    "{}",
                    c.read_last_poll
                );
            }
            if let Some((request, reply)) = got.pop() {
                assert!(server.answer_ok(&reply, &QtValue::Null));
                break request;
            }
            if Instant::now() >= deadline {
                let mut answered = String::new();
                let _ = client.reader.read_line(&mut answered);
                panic!("the long request never arrived: {answered:.300}");
            }
        };
        sender.join().unwrap();
        assert_eq!(request.method, "chatSend");
        assert_eq!(
            request.params.value("text").to_qstring(),
            text,
            "the request arrived whole"
        );
    }

    #[test]
    fn a_long_unended_line_before_the_token_closes_the_connection() {
        let (_dir, mut server, note) = started();
        let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port_of(&note))).unwrap();
        stream
            .write_all("ż".repeat(MAX_UNAUTHENTICATED_LINE).as_bytes())
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        let _ = server.poll();
        while !server.connections.is_empty() {
            let _ = server.poll();
            assert!(
                Instant::now() < deadline,
                "the unended line is still taken in"
            );
        }
    }

    #[test]
    fn several_answers_in_a_row_reach_a_granted_client_intact() {
        let (_dir, mut server, note) = started();
        let mut client = Client::connect(port_of(&note));
        let answer = serde_json::json!({ "text": "zażółć gęślą jaźń — ąćęłńóśźż" });
        // hello and five requests in one write: all answered, in order.
        let mut ids = vec![client.send("hello", serde_json::json!({ "token": note["token"] }))];
        for _ in 0..5 {
            ids.push(client.send("state", serde_json::json!({})));
        }
        for (i, id) in ids.iter().enumerate() {
            let line = client.receive(&mut server, &answer);
            assert_eq!(line["id"], *id);
            assert_eq!(line["ok"], true, "{line}");
            if i > 0 {
                assert_eq!(line["result"]["text"], "zażółć gęślą jaźń — ąćęłńóśźż");
            }
        }
    }

    #[test]
    fn connections_over_the_cap_are_refused_until_one_leaves() {
        let (_dir, mut server, note) = started();
        let port = port_of(&note);
        let answer = serde_json::json!({ "text": "zażółć gęślą jaźń — ąćęłńóśźż" });
        let mut legit = Client::connect(port);
        legit.send("hello", serde_json::json!({ "token": note["token"] }));
        assert_eq!(legit.receive(&mut server, &answer)["ok"], true);
        let mut idle: Vec<TcpStream> = (1..CONNECTION_CAP)
            .map(|_| TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap())
            .collect();
        let _ = server.poll();
        assert_eq!(server.connections.len(), CONNECTION_CAP);

        // One more: closed at once, and the server holds no more than the cap.
        let mut excess = Client::connect(port);
        excess.send("state", serde_json::json!({}));
        assert_eq!(
            next_line(&mut excess, &mut server),
            None,
            "the connection over the cap was served"
        );
        assert_eq!(server.connections.len(), CONNECTION_CAP);

        // The granted connection keeps working.
        legit.send("state", serde_json::json!({}));
        assert_eq!(
            legit.receive(&mut server, &answer)["result"]["text"],
            "zażółć gęślą jaźń — ąćęłńóśźż"
        );

        // Once one leaves, a new connection is served again.
        drop(idle.pop());
        let deadline = Instant::now() + Duration::from_secs(5);
        while server.connections.len() == CONNECTION_CAP {
            let _ = server.poll();
            assert!(Instant::now() < deadline, "the closed connection stayed");
            std::thread::sleep(Duration::from_millis(1));
        }
        let mut next = Client::connect(port);
        next.send("state", serde_json::json!({}));
        assert_eq!(
            next_line(&mut next, &mut server).unwrap()["error"]["code"],
            "unauthorized"
        );
    }
}
