//! The agent sharing's loopback grants (Windows' transport, tested on every platform).

use std::io::{BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpStream};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Instant;

use brulion_ipc::server::GrantScope;
use tauri::{AppHandle, Manager};

use crate::backend::AppBackend;
use crate::ipc_server::runtime::{GrantCommand, IpcShared};
use crate::ipc_server::*;

/// A JSON-lines client of the loopback port.
struct Client {
    reader: BufReader<TcpStream>,
    next_id: i64,
}

impl Client {
    fn connect(address: &str) -> Client {
        let addr: SocketAddr = address
            .strip_prefix(LOOPBACK_SHARE_SCHEME)
            .expect("a loopback share address")
            .parse()
            .expect("an IP address and a port");
        assert!(addr.ip().is_loopback(), "{addr}");
        let stream = TcpStream::connect(addr).unwrap();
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
        let _ = self
            .reader
            .get_mut()
            .write_all(format!("{line}\n").as_bytes());
        id
    }

    /// The next response line while `turn` keeps the server going; `None` when the server
    /// closed the connection.
    fn receive(&mut self, mut turn: impl FnMut()) -> Option<serde_json::Value> {
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut line = String::new();
        loop {
            turn();
            match self.reader.read_line(&mut line) {
                Ok(0) => return None,
                Ok(_) if line.ends_with('\n') => {
                    return Some(serde_json::from_str(&line).unwrap());
                }
                Ok(_) => {}
                Err(e)
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                    ) => {}
                Err(_) => return None,
            }
            assert!(Instant::now() < deadline, "no response line");
        }
    }
}

fn shared() -> IpcShared {
    IpcShared::new("test".to_owned(), String::new(), false)
}

/// A grant asked of the transport as [`IpcRuntime::issue_share_grant`] asks it.
fn grant(
    transport: &mut LoopbackShareControl,
    shared: &IpcShared,
    scope: GrantScope,
) -> Result<(String, String), String> {
    let (tx, rx) = mpsc::channel();
    shared
        .grant_commands
        .lock()
        .unwrap()
        .push(GrantCommand::Add {
            client: "acp-serve".to_owned(),
            scope,
            reply: tx,
        });
    transport.process_grant_commands(shared);
    rx.recv_timeout(Duration::from_secs(1)).unwrap()
}

/// One turn of the transport: every request that reaches the app is answered with
/// `answer`, its method noted in `reached`.
fn serve_turn(
    transport: &mut LoopbackShareControl,
    reached: &mut Vec<String>,
    answer: &serde_json::Value,
) {
    for (request, reply) in transport.poll() {
        reached.push(request.method.clone());
        assert!(
            request.share_only,
            "{} without the share scope",
            request.method
        );
        assert!(transport.answer_ok(&reply, &serde_to_qt(answer)));
    }
    std::thread::sleep(Duration::from_millis(1));
}

#[test]
fn a_share_grant_lets_in_its_holder_alone_and_only_for_the_shared_methods() {
    let shared = shared();
    let mut transport = LoopbackShareControl::new();
    assert!(
        !transport.wanted(&shared),
        "nothing to serve without a grant"
    );
    assert!(transport.listen(), "{}", transport.error());
    let (address, token) = grant(&mut transport, &shared, GrantScope::Share).unwrap();
    assert!(
        address.starts_with("tcp://127.0.0.1:"),
        "bound to the loopback address alone: {address}"
    );
    assert_eq!(address, transport.address());
    assert_eq!(token.len(), 64, "256 bits in hexadecimal");
    let answer = serde_json::json!({ "chats": [{ "name": "Zażółć gęślą jaźń" }] });
    let mut reached = Vec::new();

    // No token: refused, and the app never hears of it.
    let mut client = Client::connect(&address);
    let id = client.send("chats", serde_json::json!({}));
    let refused = client
        .receive(|| serve_turn(&mut transport, &mut reached, &answer))
        .unwrap();
    assert_eq!(refused["id"], id);
    assert_eq!(refused["ok"], false);
    assert_eq!(refused["error"]["code"], "unauthorized");

    // A wrong token is no grant either, nor one a single character off.
    let mut off_by_one = token.clone();
    let last = if off_by_one.ends_with('0') { "1" } else { "0" };
    off_by_one.replace_range(63.., last);
    for wrong in ["0".repeat(64), off_by_one, String::new()] {
        client.send("hello", serde_json::json!({ "token": wrong }));
        let answered = client
            .receive(|| serve_turn(&mut transport, &mut reached, &answer))
            .unwrap();
        assert_eq!(answered["error"]["code"], "unauthorized", "{answered}");
        client.send("chats", serde_json::json!({}));
        let answered = client
            .receive(|| serve_turn(&mut transport, &mut reached, &answer))
            .unwrap();
        assert_eq!(answered["error"]["code"], "unauthorized", "{answered}");
    }
    assert!(reached.is_empty(), "nothing reached the app: {reached:?}");

    // The grant's token: `hello` and the shared methods reach the app.
    client.send("hello", serde_json::json!({ "token": token }));
    let hello = client
        .receive(|| serve_turn(&mut transport, &mut reached, &answer))
        .unwrap();
    assert_eq!(hello["ok"], true, "{hello}");
    let id = client.send("chats", serde_json::json!({}));
    let chats = client
        .receive(|| serve_turn(&mut transport, &mut reached, &answer))
        .unwrap();
    assert_eq!(chats["id"], id);
    assert_eq!(chats["result"]["chats"][0]["name"], "Zażółć gęślą jaźń");
    assert_eq!(reached, ["hello", "chats"]);

    // Out of the grant's scope: the remote control's other methods are refused.
    for (method, params) in [
        ("state", serde_json::json!({})),
        ("quit", serde_json::json!({})),
        ("commands", serde_json::json!({})),
        ("settings", serde_json::json!({})),
        ("changes", serde_json::json!({})),
        ("eval", serde_json::json!({ "code": "return 1" })),
        ("chatSchedules", serde_json::json!({})),
    ] {
        client.send(method, params);
        let answered = client
            .receive(|| serve_turn(&mut transport, &mut reached, &answer))
            .unwrap();
        assert_eq!(answered["ok"], false, "{method}: {answered}");
        assert_eq!(
            answered["error"]["code"], "unauthorized",
            "{method}: {answered}"
        );
    }
    assert_eq!(
        reached,
        ["hello", "chats"],
        "nothing out of scope reached the app"
    );

    // Another connection starts without the grant again.
    let mut other = Client::connect(&address);
    other.send("chats", serde_json::json!({}));
    let answered = other
        .receive(|| serve_turn(&mut transport, &mut reached, &answer))
        .unwrap();
    assert_eq!(answered["error"]["code"], "unauthorized");
}

#[test]
fn a_revoked_grant_drops_its_connections_and_its_token_is_refused() {
    let shared = shared();
    let mut transport = LoopbackShareControl::new();
    assert!(transport.listen(), "{}", transport.error());
    let (address, first) = grant(&mut transport, &shared, GrantScope::Share).unwrap();
    let (_, second) = grant(&mut transport, &shared, GrantScope::Share).unwrap();
    assert_ne!(first, second);
    let answer = serde_json::json!({});
    let mut reached = Vec::new();

    let mut client = Client::connect(&address);
    client.send("hello", serde_json::json!({ "token": first }));
    let hello = client
        .receive(|| serve_turn(&mut transport, &mut reached, &answer))
        .unwrap();
    assert_eq!(hello["ok"], true, "{hello}");

    // Revoked (the share stopped): its connection is dropped…
    shared
        .grant_commands
        .lock()
        .unwrap()
        .push(GrantCommand::Revoke {
            token: first.clone(),
        });
    transport.process_grant_commands(&shared);
    client.send("chats", serde_json::json!({}));
    assert_eq!(
        client.receive(|| serve_turn(&mut transport, &mut reached, &answer)),
        None,
        "the revoked grant's connection is closed"
    );

    // …and its token lets no new connection in, while the other grant still does.
    let mut again = Client::connect(&address);
    again.send("hello", serde_json::json!({ "token": first }));
    let refused = again
        .receive(|| serve_turn(&mut transport, &mut reached, &answer))
        .unwrap();
    assert_eq!(refused["error"]["code"], "unauthorized", "{refused}");
    again.send("hello", serde_json::json!({ "token": second }));
    let hello = again
        .receive(|| serve_turn(&mut transport, &mut reached, &answer))
        .unwrap();
    assert_eq!(hello["ok"], true, "{hello}");
}

#[test]
fn only_the_agent_sharing_is_granted_on_the_loopback_port() {
    let shared = shared();
    let mut transport = LoopbackShareControl::new();
    assert!(transport.listen(), "{}", transport.error());
    for scope in [GrantScope::Full, GrantScope::Chat, GrantScope::Hook] {
        assert!(grant(&mut transport, &shared, scope).is_err(), "{scope:?}");
    }
    assert_eq!(transport.server.grant_count(), 0);
}

use crate::ipc_server::loopback::{
    AUTH_DEADLINE, MAX_CONNECTIONS as CONNECTION_CAP, MAX_PENDING_OUT as OUT_CAP,
    MAX_READ_PER_POLL, MAX_UNAUTHENTICATED_ERRORS, MAX_UNAUTHENTICATED_LINE,
};

#[test]
fn the_limits_are_the_documented_ones() {
    assert_eq!(OUT_CAP, 1024 * 1024);
    assert_eq!(CONNECTION_CAP, 64);
    assert_eq!(MAX_UNAUTHENTICATED_ERRORS, 16);
}

fn out_lens(transport: &LoopbackShareControl) -> Vec<usize> {
    transport
        .connections
        .values()
        .map(|c| c.out.len())
        .collect()
}

fn raw_connect(address: &str) -> TcpStream {
    let addr: SocketAddr = address
        .strip_prefix(LOOPBACK_SHARE_SCHEME)
        .unwrap()
        .parse()
        .unwrap();
    TcpStream::connect(addr).unwrap()
}

/// Writes `payload` over and over without ever reading, while the transport turns, until the
/// connection is dropped (true) or `limit` bytes went out (false); the unsent output of every
/// connection stays under the cap all along.
fn flood(
    transport: &mut LoopbackShareControl,
    stream: &mut TcpStream,
    payload: &[u8],
    limit: usize,
    answer: &serde_json::Value,
) -> bool {
    use std::io::ErrorKind;
    stream.set_nonblocking(true).unwrap();
    let deadline = Instant::now() + Duration::from_secs(20);
    let mut sent = 0;
    while sent < limit {
        match stream.write(payload) {
            Ok(n) => sent += n,
            Err(e) if e.kind() == ErrorKind::WouldBlock => {}
            Err(_) => return true,
        }
        for (_, reply) in transport.poll() {
            let _ = transport.answer_ok(&reply, &serde_to_qt(answer));
        }
        for len in out_lens(transport) {
            assert!(len <= OUT_CAP, "{len} unsent bytes held for one connection");
        }
        if transport.connections.is_empty() {
            return true;
        }
        assert!(Instant::now() < deadline, "the flood never ended");
    }
    false
}

#[test]
fn an_unauthorized_flooder_that_never_reads_is_dropped_with_its_output_bounded() {
    let shared = shared();
    for payload in [&b"x\n"[..], "błąd-zażółć\n".as_bytes()] {
        let mut transport = LoopbackShareControl::new();
        assert!(transport.listen(), "{}", transport.error());
        let (address, _token) = grant(&mut transport, &shared, GrantScope::Share).unwrap();
        let mut flooder = raw_connect(&address);
        let payload = payload.repeat(4096);
        assert!(
            flood(
                &mut transport,
                &mut flooder,
                &payload,
                50 * 1024 * 1024,
                &serde_json::json!({})
            ),
            "the flooder is still connected"
        );
    }
}

#[test]
fn a_granted_client_that_never_reads_its_answers_is_dropped_at_the_output_cap() {
    let shared = shared();
    let mut transport = LoopbackShareControl::new();
    assert!(transport.listen(), "{}", transport.error());
    let (address, token) = grant(&mut transport, &shared, GrantScope::Share).unwrap();
    let mut client = Client::connect(&address);
    client.send("hello", serde_json::json!({ "token": token }));
    let mut reached = Vec::new();
    let hello = client
        .receive(|| serve_turn(&mut transport, &mut reached, &serde_json::json!({})))
        .unwrap();
    assert_eq!(hello["ok"], true, "{hello}");
    // Every answer is 64 KiB of Polish text; the client asks on and never reads.
    let big = serde_json::json!({ "text": "zażółć gęślą jaźń — ąćęłńóśźż ".repeat(1800) });
    let mut stream = client.reader.get_ref().try_clone().unwrap();
    let line = format!(
        "{}\n",
        serde_json::json!({ "id": 7, "method": "chats", "params": {} })
    );
    assert!(
        flood(
            &mut transport,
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
    let shared = shared();
    let mut transport = LoopbackShareControl::new();
    assert!(transport.listen(), "{}", transport.error());
    let (address, _token) = grant(&mut transport, &shared, GrantScope::Share).unwrap();
    let mut client = Client::connect(&address);
    let mut burst = String::new();
    for i in 0..100 {
        burst.push_str(if i % 2 == 0 {
            "{\"id\":1,\"method\":\"chats\",\"params\":{}}\n"
        } else {
            "błąd-zażółć\n"
        });
    }
    client.reader.get_mut().write_all(burst.as_bytes()).unwrap();
    let mut reached = Vec::new();
    let mut errors = 0;
    while let Some(answer) =
        client.receive(|| serve_turn(&mut transport, &mut reached, &serde_json::json!({})))
    {
        assert_eq!(answer["ok"], false, "{answer}");
        errors += 1;
        assert!(errors <= 16, "{errors} errors answered and still connected");
    }
    assert!(reached.is_empty(), "{reached:?}");
}

#[test]
fn a_connection_without_its_token_is_closed_after_the_deadline() {
    let shared = shared();
    let mut transport = LoopbackShareControl::new();
    assert!(transport.listen(), "{}", transport.error());
    let (address, token) = grant(&mut transport, &shared, GrantScope::Share).unwrap();
    let mut reached = Vec::new();
    let answer = serde_json::json!({ "text": "zażółć gęślą jaźń" });
    let mut granted = Client::connect(&address);
    granted.send("hello", serde_json::json!({ "token": token }));
    assert_eq!(
        granted
            .receive(|| serve_turn(&mut transport, &mut reached, &answer))
            .unwrap()["ok"],
        true
    );
    let mut silent = Client::connect(&address);
    serve_turn(&mut transport, &mut reached, &answer);
    assert_eq!(transport.connections.len(), 2);

    // Before the deadline both stay; past it, only the granted one.
    let now = Instant::now();
    transport
        .connections
        .expire(&mut transport.server, now + AUTH_DEADLINE / 2);
    assert_eq!(transport.connections.len(), 2);
    transport
        .connections
        .expire(&mut transport.server, now + AUTH_DEADLINE);
    assert_eq!(transport.connections.len(), 1);
    assert_eq!(
        silent.receive(|| serve_turn(&mut transport, &mut reached, &answer)),
        None
    );
    transport
        .connections
        .expire(&mut transport.server, now + AUTH_DEADLINE * 1000);
    granted.send("chats", serde_json::json!({}));
    assert_eq!(
        granted
            .receive(|| serve_turn(&mut transport, &mut reached, &answer))
            .unwrap()["result"]["text"],
        "zażółć gęślą jaźń"
    );
}

#[test]
fn one_turn_reads_a_bounded_amount_and_long_granted_requests_still_arrive_whole() {
    let shared = shared();
    let mut transport = LoopbackShareControl::new();
    assert!(transport.listen(), "{}", transport.error());
    let (address, token) = grant(&mut transport, &shared, GrantScope::Share).unwrap();
    let mut client = Client::connect(&address);
    client.send("hello", serde_json::json!({ "token": token }));
    let mut reached = Vec::new();
    assert_eq!(
        client
            .receive(|| serve_turn(&mut transport, &mut reached, &serde_json::json!({})))
            .unwrap()["ok"],
        true
    );
    // A 3 MiB request of Polish text, written by a thread while the server turns.
    let text = "zażółć gęślą jaźń — ąćęłńóśźż ".repeat(100_000);
    let line = format!(
        "{}\n",
        serde_json::json!({ "id": 9, "method": "chatSend", "params": { "path": "Czaty/żółw.md", "text": text } })
    );
    let mut writer = client.reader.get_ref().try_clone().unwrap();
    let sender = std::thread::spawn(move || writer.write_all(line.as_bytes()).unwrap());
    let deadline = Instant::now() + Duration::from_secs(20);
    let request = loop {
        let mut got = transport.poll();
        for c in transport.connections.values() {
            assert!(
                c.read_last_poll <= MAX_READ_PER_POLL,
                "{}",
                c.read_last_poll
            );
        }
        if let Some((request, reply)) = got.pop() {
            assert!(transport.answer_ok(&reply, &QtValue::Null));
            break request;
        }
        assert!(Instant::now() < deadline, "the long request never arrived");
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
    let shared = shared();
    let mut transport = LoopbackShareControl::new();
    assert!(transport.listen(), "{}", transport.error());
    let (address, _token) = grant(&mut transport, &shared, GrantScope::Share).unwrap();
    let mut stream = raw_connect(&address);
    stream
        .write_all("ż".repeat(MAX_UNAUTHENTICATED_LINE).as_bytes())
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    let _ = transport.poll();
    while !transport.connections.is_empty() {
        let _ = transport.poll();
        assert!(
            Instant::now() < deadline,
            "the unended line is still taken in"
        );
    }
}

#[test]
fn several_answers_in_a_row_reach_a_granted_client_intact() {
    let shared = shared();
    let mut transport = LoopbackShareControl::new();
    assert!(transport.listen(), "{}", transport.error());
    let (address, token) = grant(&mut transport, &shared, GrantScope::Share).unwrap();
    let mut client = Client::connect(&address);
    let answer = serde_json::json!({ "text": "zażółć gęślą jaźń — ąćęłńóśźż" });
    let mut reached = Vec::new();
    // hello and five requests in one write: all answered, in order.
    let mut ids = vec![client.send("hello", serde_json::json!({ "token": token }))];
    for _ in 0..5 {
        ids.push(client.send("chats", serde_json::json!({})));
    }
    for (i, id) in ids.iter().enumerate() {
        let line = client
            .receive(|| serve_turn(&mut transport, &mut reached, &answer))
            .unwrap();
        assert_eq!(line["id"], *id);
        assert_eq!(line["ok"], true, "{line}");
        if i > 0 {
            assert_eq!(line["result"]["text"], "zażółć gęślą jaźń — ąćęłńóśźż");
        }
    }
    assert_eq!(reached.len(), 6);
}

#[test]
fn connections_over_the_cap_are_refused_until_one_leaves() {
    let shared = shared();
    let mut transport = LoopbackShareControl::new();
    assert!(transport.listen(), "{}", transport.error());
    let (address, token) = grant(&mut transport, &shared, GrantScope::Share).unwrap();
    let answer = serde_json::json!({ "chats": [{ "name": "zażółć gęślą jaźń — ąćęłńóśźż" }] });
    let mut reached = Vec::new();
    let mut legit = Client::connect(&address);
    legit.send("hello", serde_json::json!({ "token": token }));
    let hello = legit
        .receive(|| serve_turn(&mut transport, &mut reached, &answer))
        .unwrap();
    assert_eq!(hello["ok"], true, "{hello}");
    let mut idle: Vec<TcpStream> = (1..CONNECTION_CAP).map(|_| raw_connect(&address)).collect();
    serve_turn(&mut transport, &mut reached, &answer);
    assert_eq!(transport.connections.len(), CONNECTION_CAP);

    // One more: closed at once, and the transport holds no more than the cap.
    let mut excess = Client::connect(&address);
    excess.send("chats", serde_json::json!({}));
    assert_eq!(
        excess.receive(|| serve_turn(&mut transport, &mut reached, &answer)),
        None,
        "the connection over the cap was served"
    );
    assert_eq!(transport.connections.len(), CONNECTION_CAP);

    // The granted connection keeps working.
    legit.send("chats", serde_json::json!({}));
    let chats = legit
        .receive(|| serve_turn(&mut transport, &mut reached, &answer))
        .unwrap();
    assert_eq!(
        chats["result"]["chats"][0]["name"],
        "zażółć gęślą jaźń — ąćęłńóśźż"
    );

    // Once one leaves, a new connection is served again.
    drop(idle.pop());
    let deadline = Instant::now() + Duration::from_secs(5);
    while transport.connections.len() == CONNECTION_CAP {
        serve_turn(&mut transport, &mut reached, &answer);
        assert!(Instant::now() < deadline, "the closed connection stayed");
    }
    let mut next = Client::connect(&address);
    next.send("chats", serde_json::json!({}));
    let refused = next
        .receive(|| serve_turn(&mut transport, &mut reached, &answer))
        .unwrap();
    assert_eq!(refused["error"]["code"], "unauthorized", "{refused}");
}

/// [`IpcRuntime`] and [`ControlPump`] for an app on Tauri's mock runtime, its pump holding the
/// loopback transport alone (as on Windows).
struct Stage {
    _app: tauri::App<tauri::test::MockRuntime>,
    handle: AppHandle<tauri::test::MockRuntime>,
    runtime: IpcRuntime,
    pump: ControlPump,
}

impl Stage {
    fn new() -> Stage {
        let app = tauri::test::mock_app();
        app.manage(Mutex::new(AppBackend::new()));
        let mut pump = ControlPump::new();
        pump.add(Box::new(LoopbackShareControl::new()));
        Stage {
            handle: app.handle().clone(),
            _app: app,
            runtime: IpcRuntime {
                shared: Arc::new(shared()),
            },
            pump,
        }
    }

    fn turn(&mut self) {
        self.pump.tick(&self.handle, &self.runtime.shared);
        std::thread::sleep(Duration::from_millis(1));
    }

    fn listening(&self) -> bool {
        self.pump.lines[0].listening
    }

    /// [`IpcRuntime::issue_share_grant`] on a thread of its own while the pump turns.
    fn issue(&mut self) -> Option<(String, String)> {
        let runtime = self.runtime.clone();
        let worker = std::thread::spawn(move || runtime.issue_share_grant("acp-serve"));
        while !worker.is_finished() {
            self.turn();
        }
        worker.join().unwrap()
    }
}

#[test]
fn issue_share_grant_opens_the_loopback_port_until_the_last_grant_is_revoked() {
    let mut stage = Stage::new();
    stage.turn();
    assert!(!stage.listening(), "no port without a grant");

    let (address, token) = stage.issue().expect("a loopback grant");
    assert!(stage.listening());
    assert!(address.starts_with("tcp://127.0.0.1:"), "{address}");
    let (same_port, second) = stage.issue().expect("a second grant");
    assert_eq!(same_port, address, "one port for every grant");

    // The holder says hello through the real dispatch; another method is out of scope.
    let mut client = Client::connect(&address);
    client.send("hello", serde_json::json!({ "token": token }));
    let hello = client.receive(|| stage.turn()).unwrap();
    assert_eq!(hello["ok"], true, "{hello}");
    assert_eq!(hello["result"]["client"], "acp-serve");
    client.send("state", serde_json::json!({}));
    let state = client.receive(|| stage.turn()).unwrap();
    assert_eq!(state["error"]["code"], "unauthorized", "{state}");

    // The first share stops: its token is refused, the port stays for the second.
    stage.runtime.revoke_share_grant(&token);
    stage.turn();
    assert!(stage.listening());
    let mut late = Client::connect(&address);
    late.send("hello", serde_json::json!({ "token": token }));
    let refused = late.receive(|| stage.turn()).unwrap();
    assert_eq!(refused["error"]["code"], "unauthorized", "{refused}");

    // The last one stops: the port closes.
    stage.runtime.revoke_share_grant(&second);
    stage.turn();
    assert!(!stage.listening(), "the port closes with the last grant");
    let addr: SocketAddr = address
        .strip_prefix(LOOPBACK_SHARE_SCHEME)
        .unwrap()
        .parse()
        .unwrap();
    assert!(
        TcpStream::connect(addr).is_err(),
        "nothing listens at {addr}"
    );

    // A new share opens a port again, and the old tokens are none of its grants.
    let (address, fresh) = stage.issue().expect("a grant after the port closed");
    assert_ne!(fresh, token);
    let mut client = Client::connect(&address);
    for old in [&token, &second] {
        client.send("hello", serde_json::json!({ "token": old }));
        let refused = client.receive(|| stage.turn()).unwrap();
        assert_eq!(refused["error"]["code"], "unauthorized", "{refused}");
    }
    client.send("hello", serde_json::json!({ "token": fresh }));
    assert_eq!(client.receive(|| stage.turn()).unwrap()["ok"], true);
}
