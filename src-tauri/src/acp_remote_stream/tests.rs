//! The app before the real server: sessions of [`AcpAgentsRuntime`] with an agent of a computer
//! that is [`AcpHost`] of `brulion-cli acp serve` itself, on a loopback port. The agent is scripted;
//! the test decides which answers get lost and when the computer is away.

use std::collections::HashMap;
use std::io::{ErrorKind, Read as _, Write as _};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use brulion_cli_serve::acp::host::{
    AcpHost, AcpHostOptions, AgentProcess, AgentSpawner, HostAgent, HostStateStore,
    HostTransportAction, PairedDevice, secret_hash,
};
use brulion_cli_serve::host::{SystemClock, std_fs};
use brulion_tailscale::HostAddress;
use serde_json::{Value, json};
use tauri::Manager;
use tauri::async_runtime::block_on;

use super::{End, LinkFailure, REPLACED_STREAM, RemoteAgentTarget};
use crate::acp_agents::{
    AcpAgentsRuntime, AcpSessionPollDto, LocalAcpSessionStartSpec, acp_message_delivery,
    acp_message_take_back, acp_session_stop,
};
use crate::acp_delivery::AcpDeliveryDto;
use crate::backend::AppBackend;
use crate::paths::{PersistedAcpDevice, PersistedAcpState, save_acp_state};
use crate::remote_threads::{AcpThreadSendResultDto, acp_thread_send};

const TOKEN: &str = "bat_tajny_token_testu";
const PATIENCE: Duration = Duration::from_secs(20);

/// What the test does to the computer, and what its agent was told.
#[derive(Default)]
struct Knobs {
    stop: AtomicBool,
    /// Nobody answers at its address.
    away: AtomicBool,
    /// It is started again: it knows its devices, and no stream.
    restart: AtomicBool,
    /// So many answers to `streams/<id>/send` are lost after it took the messages.
    lose_send_answers: AtomicUsize,
    /// The agent hears, and says nothing.
    mute: AtomicBool,
    /// The agent makes no session: the code of its error (0: it does).
    refuse_sessions: AtomicI64,
    /// What the agent says does not reach the phone.
    deaf_to_polls: AtomicBool,
    /// Another thread of the phone starts the agent, once.
    replace_streams: AtomicBool,
    /// A waiting agent says "Gotowe" and is done.
    go: AtomicBool,
    /// So many sessions were made.
    sessions: AtomicUsize,
    /// The agent's program is not there.
    not_installed: AtomicBool,
    /// Every message the agents got, in order.
    heard: Mutex<Vec<Value>>,
    /// The answers to `streams/<id>/send` are held back for so long.
    hold_send_answers: AtomicBool,
    /// It loses its power: a restart tells those who wait for such an answer nothing.
    leak_sends: AtomicBool,
    /// The program of the last stream's agent ends.
    agent_exits: AtomicBool,
    /// The streams that were opened, and how many the computer has now.
    streams: Mutex<Vec<String>>,
    stream_count: AtomicUsize,
}

struct Computer {
    knobs: Arc<Knobs>,
    port: u16,
    thread: Option<JoinHandle<()>>,
    dir: tempfile::TempDir,
}

impl Computer {
    fn start() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let state_file = dir.path().join("acp-remote.json");
        HostStateStore::with_std_fs(state_file.to_string_lossy())
            .update(|state| {
                state.devices.push(PairedDevice {
                    id: "dev_telefon".to_owned(),
                    name: "Telefon".to_owned(),
                    token_hash: secret_hash(TOKEN),
                    ..PairedDevice::default()
                });
                true
            })
            .unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let knobs = Arc::new(Knobs::default());
        let (served, folder) = (Arc::clone(&knobs), dir.path().to_path_buf());
        let thread = thread::spawn(move || {
            let mut listener = Some(listener);
            while !served.stop.load(Ordering::SeqCst) {
                served.restart.store(false, Ordering::SeqCst);
                serve(&folder, port, &mut listener, &served);
            }
        });
        Self {
            knobs,
            port,
            thread: Some(thread),
            dir,
        }
    }

    fn set_away(&self, away: bool) {
        self.knobs.away.store(away, Ordering::SeqCst);
        if away {
            // (The loop has let go of its port and of every connection.)
            until("the computer is away", || {
                TcpStream::connect(("127.0.0.1", self.port)).is_err()
            });
        }
    }

    fn restart(&self) {
        self.knobs.restart.store(true, Ordering::SeqCst);
        until("the computer was started again", || {
            !self.knobs.restart.load(Ordering::SeqCst)
        });
    }

    /// The phone is not paired with it any more.
    fn unpair(&self) {
        let state_file = self.dir.path().join("acp-remote.json");
        HostStateStore::with_std_fs(state_file.to_string_lossy())
            .update(|state| {
                state.devices.clear();
                true
            })
            .unwrap();
    }

    /// The texts of the prompts the agent got.
    fn prompts(&self) -> Vec<String> {
        self.heard("session/prompt")
            .iter()
            .map(|params| {
                params["prompt"]
                    .as_array()
                    .and_then(|blocks| blocks.last())
                    .and_then(|block| block["text"].as_str())
                    .unwrap_or_default()
                    .to_owned()
            })
            .collect()
    }

    /// The parameters of each `method` the agent got.
    fn heard(&self, method: &str) -> Vec<Value> {
        let heard = self.knobs.heard.lock().unwrap();
        heard
            .iter()
            .filter(|message| message["method"] == method)
            .map(|message| message["params"].clone())
            .collect()
    }
}

impl Drop for Computer {
    fn drop(&mut self) {
        self.knobs.stop.store(true, Ordering::SeqCst);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// One run of the server, until it is stopped or started again (as
/// `rust/crates/brulion-cli/src/commands/serve.rs` runs it).
fn serve(folder: &Path, port: u16, listener: &mut Option<TcpListener>, knobs: &Arc<Knobs>) {
    let options = AcpHostOptions {
        address: HostAddress::parse("127.0.0.1"),
        port,
        state_file: folder
            .join("acp-remote.json")
            .to_string_lossy()
            .into_owned(),
        agents: vec![HostAgent {
            id: "probny".to_owned(),
            name: "Próbny".to_owned(),
            command: "probny".to_owned(),
        }],
        tools: false,
        ..AcpHostOptions::default()
    };
    let clock = Arc::new(SystemClock::new());
    let mut host = AcpHost::new(folder.to_string_lossy(), options, std_fs(), clock);
    let (said_tx, said) = mpsc::channel();
    host.set_agent_spawner(Box::new(ScriptedAgents {
        said: said_tx,
        knobs: Arc::clone(knobs),
    }));
    host.start(port).unwrap();

    let mut connections: HashMap<u64, (TcpStream, bool)> = HashMap::new();
    let mut next = 1u64;
    let mut buffer = [0u8; 16384];
    let mut held: Vec<(u64, Vec<u8>)> = Vec::new();
    while !knobs.stop.load(Ordering::SeqCst) && !knobs.restart.load(Ordering::SeqCst) {
        if knobs.away.load(Ordering::SeqCst) {
            *listener = None;
            for (id, _) in connections.drain() {
                host.disconnect(id);
            }
        } else {
            let socket =
                listener.get_or_insert_with(|| TcpListener::bind(("127.0.0.1", port)).unwrap());
            socket.set_nonblocking(true).unwrap();
            while let Ok((stream, peer)) = socket.accept() {
                stream.set_nonblocking(true).unwrap();
                connections.insert(next, (stream, false));
                host.accept(next, HostAddress::parse("127.0.0.1"), peer.port());
                next += 1;
            }
        }
        while let Ok((stream, line)) = said.try_recv() {
            host.on_agent_stdout(&stream, format!("{line}\n").as_bytes());
        }
        let mut gone = Vec::new();
        for (id, (stream, is_send)) in &mut connections {
            match stream.read(&mut buffer) {
                Ok(0) => gone.push(*id),
                Ok(n) => {
                    if let Some(rest) = buffer[..n].strip_prefix(b"POST ") {
                        let path = rest.split(|b| *b == b' ').next().unwrap_or_default();
                        *is_send = path.ends_with(b"/send");
                    } else if buffer[..n].starts_with(b"GET ") {
                        *is_send = false;
                    }
                    host.receive(*id, &buffer[..n]);
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => {}
                Err(_) => gone.push(*id),
            }
        }
        for id in gone {
            connections.remove(&id);
            host.disconnect(id);
        }
        if knobs.replace_streams.swap(false, Ordering::SeqCst) {
            let id = 1_000_000;
            host.accept(id, HostAddress::parse("127.0.0.1"), 1);
            let body = r#"{"agent":"probny"}"#;
            let request = format!(
                "POST /acp/v1/streams HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: Bearer {TOKEN}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            );
            host.receive(id, request.as_bytes());
        }
        if knobs.agent_exits.swap(false, Ordering::SeqCst) {
            let stream = knobs.streams.lock().unwrap().last().cloned().unwrap();
            host.on_agent_exited(&stream, 1, false);
        }
        if !knobs.hold_send_answers.load(Ordering::SeqCst) {
            for (conn, bytes) in held.drain(..) {
                if let Some((stream, _)) = connections.get_mut(&conn) {
                    stream.set_nonblocking(false).unwrap();
                    let _ = stream.write_all(&bytes);
                    stream.set_nonblocking(true).unwrap();
                }
            }
        }
        host.poll();
        knobs
            .stream_count
            .store(host.stream_count(), Ordering::SeqCst);
        for action in host.take_actions() {
            match action {
                HostTransportAction::Write { conn, bytes } => {
                    let Some((stream, is_send)) = connections.get_mut(&conn) else {
                        continue;
                    };
                    if *is_send && knobs.hold_send_answers.load(Ordering::SeqCst) {
                        held.push((conn, bytes));
                        continue;
                    }
                    let is_lost = !*is_send && knobs.deaf_to_polls.load(Ordering::SeqCst)
                        || *is_send
                            && knobs
                                .lose_send_answers
                                .try_update(Ordering::SeqCst, Ordering::SeqCst, |n| {
                                    n.checked_sub(1)
                                })
                                .is_ok();
                    if !is_lost {
                        stream.set_nonblocking(false).unwrap();
                        let _ = stream.write_all(&bytes);
                        stream.set_nonblocking(true).unwrap();
                        continue;
                    }
                    connections.remove(&conn);
                    host.disconnect(conn);
                }
                HostTransportAction::Close { conn } | HostTransportAction::Abort { conn } => {
                    connections.remove(&conn);
                    host.disconnect(conn);
                }
            }
        }
        thread::sleep(Duration::from_millis(2));
    }
    if knobs.leak_sends.load(Ordering::SeqCst) {
        for (stream, _) in connections.into_values().filter(|(_, is_send)| *is_send) {
            std::mem::forget(stream);
        }
    }
    *listener = None;
}

struct ScriptedAgents {
    said: mpsc::Sender<(String, Value)>,
    knobs: Arc<Knobs>,
}

impl AgentSpawner for ScriptedAgents {
    fn spawn(
        &mut self,
        stream_id: &str,
        _program: &str,
        _args: &[String],
        _cwd: &str,
    ) -> Result<Box<dyn AgentProcess>, String> {
        if self.knobs.not_installed.load(Ordering::SeqCst) {
            return Err("nie ma takiego programu".to_owned());
        }
        self.knobs
            .streams
            .lock()
            .unwrap()
            .push(stream_id.to_owned());
        Ok(Box::new(ScriptedAgent {
            stream_id: stream_id.to_owned(),
            said: self.said.clone(),
            knobs: Arc::clone(&self.knobs),
            running: true,
            open_prompt: None,
            over: Arc::default(),
        }))
    }
}

/// Answers a message with its text; "czekaj" waits until it is stopped, "zapytaj" asks first.
struct ScriptedAgent {
    stream_id: String,
    said: mpsc::Sender<(String, Value)>,
    knobs: Arc<Knobs>,
    running: bool,
    /// The prompt still to be answered: the id of its request, its session.
    open_prompt: Option<(Value, Value)>,
    /// The turn that waits last is over: its thread says nothing more.
    over: Arc<AtomicBool>,
}

impl ScriptedAgent {
    fn say(&self, mut message: Value) {
        message["jsonrpc"] = json!("2.0");
        let _ = self.said.send((self.stream_id.clone(), message));
    }

    fn write(&self, session: &Value, text: &str) {
        self.say(
            json!({"method": "session/update", "params": {"sessionId": session, "update": {
            "sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": text}}}}),
        );
    }

    fn end(&mut self, reason: &str) {
        self.over.store(true, Ordering::SeqCst);
        if let Some((id, _)) = self.open_prompt.take() {
            self.say(json!({"id": id, "result": {"stopReason": reason}}));
        }
    }
}

impl AgentProcess for ScriptedAgent {
    fn write_line(&mut self, bytes: &[u8]) -> bool {
        let message: Value = serde_json::from_slice(bytes).unwrap();
        self.knobs.heard.lock().unwrap().push(message.clone());
        if self.knobs.mute.load(Ordering::SeqCst) {
            return true;
        }
        let (id, params) = (message["id"].clone(), &message["params"]);
        let session = params["sessionId"].clone();
        match message["method"].as_str() {
            Some("initialize") => self.say(json!({"id": id, "result": {
                "protocolVersion": 1,
                "agentInfo": {"name": "Próbny", "version": "1"},
                "agentCapabilities": {"loadSession": true}}})),
            Some("session/new") if self.knobs.refuse_sessions.load(Ordering::SeqCst) != 0 => {
                let code = self.knobs.refuse_sessions.load(Ordering::SeqCst);
                self.say(json!({"id": id, "error": {"code": code, "message": "Zaloguj się"}}));
            }
            Some("session/new") => {
                let number = self.knobs.sessions.fetch_add(1, Ordering::SeqCst) + 1;
                let session = format!("sesja-{number}");
                self.say(json!({"id": id, "result": {"sessionId": session}}));
            }
            Some("session/load") => self.say(json!({"id": id, "result": {}})),
            Some("session/cancel") => self.end("cancelled"),
            Some("session/prompt") => {
                let text = params["prompt"]
                    .as_array()
                    .and_then(|blocks| blocks.last())
                    .and_then(|block| block["text"].as_str())
                    .unwrap_or_default()
                    .to_owned();
                self.open_prompt = Some((id, session.clone()));
                self.over = Arc::default();
                let over = Arc::clone(&self.over);
                if text.starts_with("czekaj") {
                    self.write(&session, "Zaczynam…");
                    let (knobs, said) = (Arc::clone(&self.knobs), self.said.clone());
                    let (stream, id) = (self.stream_id.clone(), message["id"].clone());
                    let update = json!({"jsonrpc": "2.0", "method": "session/update", "params": {
                        "sessionId": session, "update": {"sessionUpdate": "agent_message_chunk",
                        "content": {"type": "text", "text": " Gotowe"}}}});
                    thread::spawn(move || {
                        while !knobs.stop.load(Ordering::SeqCst) && !over.load(Ordering::SeqCst) {
                            if knobs.go.load(Ordering::SeqCst) {
                                let end = json!({"jsonrpc": "2.0", "id": id,
                                    "result": {"stopReason": "end_turn"}});
                                let _ = said.send((stream.clone(), update));
                                let _ = said.send((stream, end));
                                return;
                            }
                            thread::sleep(Duration::from_millis(5));
                        }
                    });
                } else if text.starts_with("zawiedź") {
                    self.write(&session, "Połowa");
                    if let Some((id, _)) = self.open_prompt.take() {
                        let words = if text.ends_with("klucz") {
                            TOKEN
                        } else {
                            "Limit"
                        };
                        let error = json!({"code": -32603, "message": words});
                        self.say(json!({"id": id, "error": error}));
                    }
                } else if text.starts_with("zapytaj") {
                    self.say(
                        json!({"id": "pytanie-1", "method": "session/request_permission",
                        "params": {"sessionId": session,
                            "toolCall": {"toolCallId": "t1", "title": "Podlać żółwia?"},
                            "options": [
                                {"optionId": "tak", "name": "Tak", "kind": "allow_once"},
                                {"optionId": "nie", "name": "Nie", "kind": "reject_once"}]}}),
                    );
                } else {
                    self.write(&session, &format!("Odpowiedź: {text}"));
                    self.end("end_turn");
                }
            }
            // (The answer to its question.)
            None => {
                let chosen = message["result"]["outcome"]["optionId"].clone();
                if let Some((_, session)) = self.open_prompt.clone() {
                    self.write(&session, &format!("Wybrano: {}", chosen.as_str().unwrap()));
                }
                self.end("end_turn");
            }
            _ => {}
        }
        true
    }

    fn terminate(&mut self) {
        self.running = false;
    }

    fn kill(&mut self) {
        self.running = false;
    }

    fn is_running(&self) -> bool {
        self.running
    }
}

/// Waits for `is_so`; a test that waits in vain says for what.
fn until(what: &str, mut is_so: impl FnMut() -> bool) {
    let deadline = Instant::now() + PATIENCE;
    while !is_so() {
        assert!(Instant::now() < deadline, "timed out: {what}");
        thread::sleep(Duration::from_millis(10));
    }
}

/// The phone: the app's sessions, paired with the computer.
struct Phone {
    app: tauri::App<tauri::test::MockRuntime>,
    /// Its settings and its notebooks.
    dir: tempfile::TempDir,
}

impl Phone {
    fn paired_with(computer: &Computer, unsent_limit_ms: u64) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let state_path = dir.path().join("shell-state.json");
        save_acp_state(
            &state_path,
            &PersistedAcpState {
                acp_devices: vec![PersistedAcpDevice {
                    id: "dev_laptop".to_owned(),
                    name: "Laptop".to_owned(),
                    url: format!("http://127.0.0.1:{}", computer.port),
                    token: TOKEN.to_owned(),
                    ..PersistedAcpDevice::default()
                }],
                ..PersistedAcpState::default()
            },
        )
        .unwrap();
        let mut runtime = AcpAgentsRuntime::with_paths(Some(state_path), None, None);
        runtime.unsent_limit_ms = unsent_limit_ms;
        let app = tauri::test::mock_app();
        let folder = |name: &str| {
            let path = dir.path().join(name);
            std::fs::create_dir_all(&path).unwrap();
            Some(path)
        };
        app.manage(Mutex::new(AppBackend::with_paths(
            Some(dir.path().join("shell-state.json")),
            folder("notatnik"),
            folder("docs"),
        )));
        app.manage(runtime);
        Self { app, dir }
    }

    fn runtime(&self) -> tauri::State<'_, AcpAgentsRuntime> {
        self.app.state::<AcpAgentsRuntime>()
    }

    /// The window sends `text`: in the thread `thread`, or as the first message of a new one.
    fn write(
        &self,
        thread: Option<&str>,
        text: &str,
        mode: &str,
    ) -> Result<AcpThreadSendResultDto, String> {
        block_on(acp_thread_send(
            self.app.handle().clone(),
            thread.map(str::to_owned),
            text.to_owned(),
            None,
            Some("notes".to_owned()),
            None,
            Some("probny".to_owned()),
            Some(true),
            None,
            None,
            Some("dev_laptop".to_owned()),
            Some(mode.to_owned()),
            None,
            None,
        ))
    }

    /// The window puts the message into its field again. False: its thread keeps it.
    fn take_back(&self, sent: &AcpThreadSendResultDto) -> bool {
        let id = sent.delivery_id.clone().unwrap();
        block_on(acp_message_take_back(self.app.handle().clone(), id)).unwrap()
    }

    /// What the window hears of the message it sent.
    fn outcome(&self, sent: &AcpThreadSendResultDto) -> AcpDeliveryDto {
        let id = sent.delivery_id.clone().expect("a message to ask about");
        let asked = acp_message_delivery(self.app.handle().clone(), id);
        block_on(async { tokio::time::timeout(PATIENCE, asked).await })
            .expect("the window waits no longer")
            .unwrap()
    }

    /// The message is there: nothing goes back into its field.
    fn assert_taken(&self, sent: &AcpThreadSendResultDto) {
        assert_eq!(self.outcome(sent), AcpDeliveryDto::default());
    }

    fn assert_given_back(&self, sent: &AcpThreadSendResultDto, why: &LinkFailure) {
        let outcome = self.outcome(sent);
        assert!(outcome.given_back, "{outcome:?}");
        let reason = outcome.reason.unwrap();
        assert!(in_every_language(why).contains(&reason), "{reason}");
        assert!(self.take_back(sent) && !self.take_back(sent), "once");
    }

    /// The texts of the saved thread.
    fn thread(&self, id: &str) -> Vec<String> {
        let backend = self.app.state::<Mutex<AppBackend>>();
        let list = backend.lock().unwrap().dispatch("agents.list", json!({}));
        let threads = list.unwrap()["threads"].clone();
        let thread = threads.as_array().unwrap().iter().find(|t| t["id"] == id);
        let messages = thread.expect("the thread")["messages"].clone();
        let texts = messages.as_array().unwrap().iter();
        texts
            .map(|m| m["text"].as_str().unwrap().to_owned())
            .collect()
    }

    fn wait_for_thread(&self, id: &str, texts: &[&str]) {
        let deadline = Instant::now() + PATIENCE;
        while self.thread(id) != texts && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(self.thread(id), texts);
    }

    fn start(&self, agent: &str) -> Result<String, String> {
        self.runtime()
            .start_session_for_thread(
                self.app.handle(),
                LocalAcpSessionStartSpec {
                    agent_id: agent.to_owned(),
                    target_device_id: Some("dev_laptop".to_owned()),
                    notes_access: true,
                    ..LocalAcpSessionStartSpec::default()
                },
            )
            .map(|started| started.session_id)
    }

    fn send(&self, session: &str, text: &str) {
        self.runtime()
            .session_send_with_mode(session, text.to_owned(), "")
            .unwrap();
    }

    fn poll(&self, session: &str) -> Option<AcpSessionPollDto> {
        self.runtime().session_poll_by_id(session)
    }

    fn answers(&self, session: &str) -> Vec<String> {
        let messages = self.poll(session).map(|poll| poll.messages);
        messages
            .into_iter()
            .flatten()
            .filter(|m| m.role == "assistant" && m.status.as_deref() == Some("done"))
            .map(|m| m.text)
            .collect()
    }

    /// The answer being written begins with `words`.
    fn waits_for_words(&self, session: &str, words: &str) {
        until("the answer has begun", || {
            let messages = self.poll(session).map(|poll| poll.messages);
            messages.is_some_and(|m| m.last().is_some_and(|m| m.text == words))
        });
    }

    fn wait_for_answer(&self, session: &str, text: &str) {
        until(&format!("the answer “{text}”"), || {
            self.answers(session).iter().any(|answer| answer == text)
        });
    }

    fn wait_for_status(&self, session: &str, status: &str) {
        until(&format!("the session is {status}"), || {
            self.poll(session).is_some_and(|poll| poll.status == status)
        });
    }
}

#[test]
fn every_message_reaches_the_agent_once_and_its_answers_come_back() {
    let computer = Computer::start();
    let phone = Phone::paired_with(&computer, PATIENCE.as_millis() as u64);
    let session = phone.start("probny").unwrap();
    phone.send(&session, "Zażółć gęślą jaźń");
    phone.wait_for_answer(&session, "Odpowiedź: Zażółć gęślą jaźń");
    phone.send(&session, "i jeszcze raz");
    phone.wait_for_answer(&session, "Odpowiedź: i jeszcze raz");
    assert_eq!(computer.prompts(), ["Zażółć gęślą jaźń", "i jeszcze raz"]);

    // A question of the agent, answered here.
    phone.send(&session, "zapytaj mnie");
    phone.wait_for_status(&session, "waiting_approval");
    phone
        .runtime()
        .session_answer_by_option(&session, "Tak")
        .unwrap();
    phone.wait_for_answer(&session, "Wybrano: tak");

    // Stop, and what was waiting in line goes once the line is let go.
    phone.send(&session, "czekaj");
    until("the agent has begun", || {
        computer.prompts().last().is_some_and(|p| p == "czekaj")
    });
    phone
        .runtime()
        .session_send_with_mode(&session, "w kolejce".to_owned(), "queue")
        .unwrap();
    phone.runtime().session_cancel(&session).unwrap();
    until("the agent was told to stop", || {
        computer.heard("session/cancel").len() == 1
    });
    phone.runtime().session_resume_queue_sync(&session).unwrap();
    phone.wait_for_answer(&session, "Odpowiedź: w kolejce");

    // One that takes the place of what the agent does.
    phone.send(&session, "czekaj znów");
    phone
        .runtime()
        .session_send_with_mode(&session, "inaczej".to_owned(), "steer")
        .unwrap();
    phone.wait_for_answer(&session, "Odpowiedź: inaczej");
    assert_eq!(
        computer.heard("initialize").len(),
        1,
        "one agent did it all"
    );
}

#[test]
fn a_message_whose_answer_got_lost_is_sent_again_and_heard_once() {
    let computer = Computer::start();
    let phone = Phone::paired_with(&computer, PATIENCE.as_millis() as u64);
    let session = phone.start("probny").unwrap();
    phone.wait_for_status(&session, "ready");
    computer.knobs.lose_send_answers.store(2, Ordering::SeqCst);
    phone.send(&session, "raz, a dobrze");
    phone.wait_for_answer(&session, "Odpowiedź: raz, a dobrze");
    until("both answers were lost", || {
        computer.knobs.lose_send_answers.load(Ordering::SeqCst) == 0
    });
    phone.send(&session, "następna");
    phone.wait_for_answer(&session, "Odpowiedź: następna");
    assert_eq!(computer.prompts(), ["raz, a dobrze", "następna"]);
    assert_eq!(phone.answers(&session).len(), 2);
}

#[test]
fn a_computer_that_is_back_in_time_gets_what_was_written_meanwhile() {
    let computer = Computer::start();
    let phone = Phone::paired_with(&computer, PATIENCE.as_millis() as u64);
    let session = phone.start("probny").unwrap();
    phone.wait_for_status(&session, "ready");
    computer.set_away(true);
    phone.send(&session, "napisane w tunelu");
    thread::sleep(Duration::from_millis(1200));
    computer.set_away(false);
    phone.wait_for_answer(&session, "Odpowiedź: napisane w tunelu");
    assert_eq!(computer.prompts(), ["napisane w tunelu"]);
}

#[test]
fn a_computer_started_again_goes_on_with_the_session() {
    let computer = Computer::start();
    let phone = Phone::paired_with(&computer, PATIENCE.as_millis() as u64);
    let session = phone.start("probny").unwrap();
    phone.send(&session, "pierwsza");
    phone.wait_for_answer(&session, "Odpowiedź: pierwsza");
    // It is gone and another one is there by the time the message is written.
    computer.set_away(true);
    computer.restart();
    phone.send(&session, "druga");
    computer.set_away(false);
    phone.wait_for_answer(&session, "Odpowiedź: druga");
    assert_eq!(computer.prompts(), ["pierwsza", "druga"]);
    assert_eq!(computer.heard("session/load")[0]["sessionId"], "sesja-1");
}

fn target() -> RemoteAgentTarget {
    RemoteAgentTarget {
        base_url: String::new(),
        token: TOKEN.to_owned(),
        agent_id: "nieznany".to_owned(),
        device_name: "Laptop".to_owned(),
        unsent_limit_ms: 0,
    }
}

/// The words for `failure` in English, Polish and German. (Other tests change the process's
/// language, which the session's thread speaks.)
fn in_every_language(failure: &LinkFailure) -> [String; 3] {
    let _isolated = brulion_tr::isolate_thread();
    let target = target();
    ["en", "pl", "de"].map(|language| {
        brulion_tr::set_translator(brulion_tr::catalog_translator(language));
        failure.text(&target)
    })
}

#[test]
fn a_message_that_cannot_be_sent_goes_back_into_its_field() {
    let computer = Computer::start();
    let phone = Phone::paired_with(&computer, 1500);
    let first = phone.write(None, "pierwsza", "").unwrap();
    let thread = first.thread_id.clone().unwrap();
    phone.assert_taken(&first);
    phone.wait_for_thread(&thread, &["pierwsza", "Odpowiedź: pierwsza"]);

    computer.set_away(true);
    let lost = phone.write(Some(&thread), "nie dojdzie", "").unwrap();
    // (Saved at once: the app may be killed while it is on its way.)
    assert_eq!(phone.thread(&thread).last().unwrap(), "nie dojdzie");
    phone.assert_given_back(&lost, &LinkFailure::Unsent { reached: false });
    let session = lost.session_id.unwrap();
    until("the session is over", || phone.poll(&session).is_none());
    assert_eq!(phone.thread(&thread), ["pierwsza", "Odpowiedź: pierwsza"]);

    // It does not arrive later after all; sent again it does, once.
    computer.set_away(false);
    thread::sleep(Duration::from_millis(700));
    assert_eq!(computer.prompts(), ["pierwsza"]);
    let again = phone.write(Some(&thread), "nie dojdzie", "").unwrap();
    phone.assert_taken(&again);
    phone.wait_for_thread(
        &thread,
        &[
            "pierwsza",
            "Odpowiedź: pierwsza",
            "nie dojdzie",
            "Odpowiedź: nie dojdzie",
        ],
    );
    assert_eq!(computer.prompts(), ["pierwsza", "nie dojdzie"]);
}

/// From the command line, or from a phone: no field waits for it.
#[test]
fn a_message_no_window_waits_for_stays_in_its_thread_with_the_reason() {
    let computer = Computer::start();
    let phone = Phone::paired_with(&computer, 1500);
    let first = phone.write(None, "pierwsza", "").unwrap();
    let thread = first.thread_id.unwrap();
    phone.wait_for_thread(&thread, &["pierwsza", "Odpowiedź: pierwsza"]);
    computer.set_away(true);
    phone.send(&first.session_id.unwrap(), "z terminala");
    until("the thread says why", || phone.thread(&thread).len() == 4);
    let texts = phone.thread(&thread);
    assert_eq!(texts[2], "z terminala");
    let reasons = in_every_language(&LinkFailure::Unsent { reached: false });
    assert!(reasons.iter().any(|r| texts[3].contains(r)), "{}", texts[3]);
}

#[test]
fn messages_that_waited_for_an_agent_that_is_gone_go_back_in_their_order() {
    let computer = Computer::start();
    let phone = Phone::paired_with(&computer, PATIENCE.as_millis() as u64);
    let working = phone.write(None, "czekaj", "").unwrap();
    let thread = working.thread_id.clone().unwrap();
    phone.assert_taken(&working);
    phone.waits_for_words(working.session_id.as_ref().unwrap(), "Zaczynam…");
    let queued: Vec<_> = ["druga", "druga", "trzecia"]
        .map(|text| phone.write(Some(&thread), text, "queue").unwrap())
        .into();
    assert!(queued.iter().all(|sent| sent.queued));
    // (Without a window: it stays.)
    phone
        .runtime()
        .session_send_with_mode(
            &working.session_id.unwrap(),
            "z terminala".to_owned(),
            "queue",
        )
        .unwrap();
    computer.restart();
    let outcomes: Vec<_> = queued.iter().map(|sent| phone.outcome(sent)).collect();
    assert!(outcomes.iter().all(|o| o.given_back && o.reason.is_some()));
    assert!(outcomes.is_sorted_by_key(|o| o.order));
    assert!(queued.iter().all(|sent| phone.take_back(sent)));
    until("the thread is told the rest", || {
        phone.thread(&thread).len() == 4
    });
    assert_eq!(
        phone.thread(&thread)[..3],
        ["czekaj", "Zaczynam…", "z terminala"]
    );
    assert_eq!(computer.prompts(), ["czekaj"]);
}

/// The thread with one message answered, and the phone's session of it.
fn with_an_answer(phone: &Phone) -> String {
    let first = phone.write(None, "pierwsza", "").unwrap();
    let thread = first.thread_id.clone().unwrap();
    phone.assert_taken(&first);
    phone.wait_for_thread(&thread, &["pierwsza", "Odpowiedź: pierwsza"]);
    thread
}

#[test]
fn a_message_stopped_or_overtaken_on_its_way_is_followed_all_the_same() {
    let computer = Computer::start();
    let phone = Phone::paired_with(&computer, 2500);
    let thread = with_an_answer(&phone);
    computer.set_away(true);
    let stopped = phone.write(Some(&thread), "jednak nie", "").unwrap();
    let session = stopped.session_id.clone().unwrap();
    phone.runtime().session_cancel(&session).unwrap();
    // The network is back: the computer has it, and it stays.
    computer.set_away(false);
    phone.assert_taken(&stopped);
    phone.wait_for_thread(&thread, &["pierwsza", "Odpowiedź: pierwsza", "jednak nie"]);

    // It is not back: neither that one nor the one that took its place was sent.
    until("the stopped turn is over", || {
        computer.heard("session/cancel").len() == 1
    });
    let next = phone.write(Some(&thread), "dalej", "").unwrap();
    phone.assert_taken(&next);
    until("it is answered", || phone.thread(&thread).len() == 5);
    computer.set_away(true);
    let overtaken = phone.write(Some(&thread), "najpierw to", "").unwrap();
    let steered = phone.write(Some(&thread), "albo to", "steer").unwrap();
    let unsent = LinkFailure::Unsent { reached: false };
    phone.assert_given_back(&overtaken, &unsent);
    phone.assert_given_back(&steered, &unsent);
    assert_eq!(phone.thread(&thread).len(), 5);
}

#[test]
fn a_message_stopped_before_its_session_is_made_goes_back_at_once() {
    let computer = Computer::start();
    computer.knobs.mute.store(true, Ordering::SeqCst);
    let phone = Phone::paired_with(&computer, PATIENCE.as_millis() as u64);
    let sent = phone.write(None, "halo", "").unwrap();
    let session = sent.session_id.clone().unwrap();
    phone.runtime().session_cancel(&session).unwrap();
    phone.assert_given_back(&sent, &LinkFailure::Stopped);
    assert!(phone.thread(&sent.thread_id.unwrap()).is_empty());
}

/// The computer took the message, its word of it got lost, and then it was away for good.
#[test]
fn a_message_that_may_have_arrived_does_not_go_back_to_be_done_twice() {
    let computer = Computer::start();
    let phone = Phone::paired_with(&computer, 1500);
    let thread = with_an_answer(&phone);
    computer
        .knobs
        .lose_send_answers
        .store(1000, Ordering::SeqCst);
    computer.knobs.deaf_to_polls.store(true, Ordering::SeqCst);
    let sent = phone.write(Some(&thread), "czekaj — raz", "").unwrap();
    until("the agent has it", || computer.prompts().len() == 2);
    computer.set_away(true);
    phone.assert_taken(&sent);
    until("the thread says so", || phone.thread(&thread).len() == 4);
    let texts = phone.thread(&thread);
    assert_eq!(texts[2], "czekaj — raz");
    let doubtful = in_every_language(&LinkFailure::Doubtful);
    assert!(
        doubtful.iter().any(|d| texts[3].contains(d)),
        "{}",
        texts[3]
    );
}

/// A word that got lost says nothing of the messages written after it.
#[test]
fn a_doubt_is_only_of_what_was_sent_then() {
    let computer = Computer::start();
    let phone = Phone::paired_with(&computer, 1500);
    let thread = with_an_answer(&phone);
    computer.knobs.lose_send_answers.store(2, Ordering::SeqCst);
    let first = phone
        .write(Some(&thread), "potwierdzona później", "")
        .unwrap();
    phone.assert_taken(&first);
    until("it is answered", || phone.thread(&thread).len() == 4);
    until("the computer has said so", || {
        computer.knobs.lose_send_answers.load(Ordering::SeqCst) == 0
    });
    computer.set_away(true);
    let second = phone.write(Some(&thread), "niewysłana", "").unwrap();
    phone.assert_given_back(&second, &LinkFailure::Unsent { reached: false });
}

/// The same, and another thread takes the agent: the computer is asked, and tells the answer.
#[test]
fn a_message_whose_stream_was_taken_away_is_not_sent_twice() {
    let computer = Computer::start();
    let phone = Phone::paired_with(&computer, PATIENCE.as_millis() as u64);
    let thread = with_an_answer(&phone);
    computer
        .knobs
        .lose_send_answers
        .store(1000, Ordering::SeqCst);
    computer.knobs.deaf_to_polls.store(true, Ordering::SeqCst);
    let sent = phone.write(Some(&thread), "czekaj — raz", "").unwrap();
    until("the agent has it", || computer.prompts().len() == 2);
    until("an answer was lost", || {
        computer.knobs.lose_send_answers.load(Ordering::SeqCst) < 1000
    });
    computer.knobs.deaf_to_polls.store(false, Ordering::SeqCst);
    computer.knobs.replace_streams.store(true, Ordering::SeqCst);
    phone.assert_taken(&sent);
    computer.knobs.go.store(true, Ordering::SeqCst);
    let answer = "Zaczynam… Gotowe";
    phone.wait_for_thread(
        &thread,
        &["pierwsza", "Odpowiedź: pierwsza", "czekaj — raz", answer],
    );
    // (Nothing is said against it afterwards.)
    let session = sent.session_id.unwrap();
    until("the session is over", || phone.poll(&session).is_none());
    thread::sleep(Duration::from_millis(500));
    assert_eq!(phone.thread(&thread).last().unwrap(), answer);
    let raz = computer
        .prompts()
        .iter()
        .filter(|p| *p == "czekaj — raz")
        .count();
    assert_eq!(raz, 1);
    assert_eq!(phone.thread(&thread).len(), 4);
}

/// Two threads with one agent: the turn of the first goes on at the computer, and its answer comes.
#[test]
fn an_answer_begun_before_another_thread_took_the_agent_comes_whole() {
    let computer = Computer::start();
    let phone = Phone::paired_with(&computer, PATIENCE.as_millis() as u64);
    let thread = with_an_answer(&phone);
    let sent = phone.write(Some(&thread), "czekaj", "").unwrap();
    phone.assert_taken(&sent);
    let session = sent.session_id.unwrap();
    until("the answer has begun", || {
        let messages = phone.poll(&session).map(|poll| poll.messages);
        messages.is_some_and(|m| m.last().is_some_and(|m| m.text == "Zaczynam…"))
    });
    phone.assert_taken(&phone.write(None, "inny wątek", "").unwrap());
    computer.knobs.go.store(true, Ordering::SeqCst);
    until("the session is over", || phone.poll(&session).is_none());
    let texts = [
        "pierwsza",
        "Odpowiedź: pierwsza",
        "czekaj",
        "Zaczynam… Gotowe",
    ];
    phone.wait_for_thread(&thread, &texts);
    assert_eq!(computer.prompts(), ["pierwsza", "czekaj", "inny wątek"]);
}

/// The computer may have it, and does not say: it was started again, or knows the phone no more.
#[test]
fn a_doubtful_message_is_not_sent_again_after_a_restart_or_a_lost_pairing() {
    for is_restart in [true, false] {
        let computer = Computer::start();
        let phone = Phone::paired_with(&computer, PATIENCE.as_millis() as u64);
        let thread = with_an_answer(&phone);
        computer
            .knobs
            .lose_send_answers
            .store(1000, Ordering::SeqCst);
        computer.knobs.deaf_to_polls.store(true, Ordering::SeqCst);
        let sent = phone.write(Some(&thread), "czekaj — raz", "").unwrap();
        let waiting = phone.write(Some(&thread), "a potem to", "queue").unwrap();
        until("an answer was lost", || {
            computer.knobs.lose_send_answers.load(Ordering::SeqCst) < 1000
        });
        if is_restart {
            computer.restart();
            computer.knobs.deaf_to_polls.store(false, Ordering::SeqCst);
        } else {
            computer.unpair();
        }
        computer.knobs.lose_send_answers.store(0, Ordering::SeqCst);
        // (Of an answer nothing is to come through: that would say that it is there.)
        phone.assert_taken(&sent);
        computer.knobs.deaf_to_polls.store(false, Ordering::SeqCst);
        // What waited behind it did not leave, and is not told that it may have arrived.
        let outcome = phone.outcome(&waiting);
        assert!(outcome.given_back && phone.take_back(&waiting));
        let doubtful = in_every_language(&LinkFailure::Doubtful);
        assert!(!doubtful.contains(&outcome.reason.unwrap()));
        until("the session is over", || {
            phone.poll(sent.session_id.as_deref().unwrap()).is_none()
        });
        let texts = phone.thread(&thread);
        let says_so = doubtful.iter().any(|d| texts.last().unwrap().contains(d));
        assert!(texts.len() == 4 && says_so, "{is_restart}: {texts:?}");
        assert_eq!(computer.prompts(), ["pierwsza", "czekaj — raz"]);
    }
}

/// One overtaken before it left does not vanish when the next one goes through a second stream.
#[test]
fn an_overtaken_message_goes_back_when_the_next_one_reconnects() {
    let computer = Computer::start();
    let phone = Phone::paired_with(&computer, PATIENCE.as_millis() as u64);
    let thread = with_an_answer(&phone);
    computer.set_away(true);
    computer.restart();
    let overtaken = phone.write(Some(&thread), "najpierw to", "").unwrap();
    until("it is on its way", || {
        let session = overtaken.session_id.as_deref().unwrap();
        phone.poll(session).is_some_and(|p| p.status == "working")
    });
    let steered = phone.write(Some(&thread), "albo to", "steer").unwrap();
    computer.set_away(false);
    phone.assert_taken(&steered);
    phone.assert_given_back(&overtaken, &LinkFailure::Stopped);
    until("the next one is answered", || {
        phone
            .thread(&thread)
            .last()
            .is_some_and(|t| t == "Odpowiedź: albo to")
    });
    assert_eq!(computer.prompts(), ["pierwsza", "albo to"]);
    assert!(!phone.thread(&thread).contains(&"najpierw to".to_owned()));
}

#[test]
fn what_was_not_sent_goes_back_when_the_session_is_stopped() {
    let computer = Computer::start();
    let phone = Phone::paired_with(&computer, PATIENCE.as_millis() as u64);
    let thread = with_an_answer(&phone);
    computer.set_away(true);
    let sent = phone.write(Some(&thread), "w drodze", "").unwrap();
    let waiting = phone.write(Some(&thread), "w kolejce", "queue").unwrap();
    let session = sent.session_id.clone().unwrap();
    block_on(acp_session_stop(handle(&phone), session)).unwrap();
    phone.assert_given_back(&sent, &LinkFailure::Stopped);
    phone.assert_given_back(&waiting, &LinkFailure::Stopped);
    assert_eq!(phone.thread(&thread).len(), 2);
}

/// Its turn goes on there after its stream was taken away; a message that takes its place stops it.
#[test]
fn a_turn_followed_without_its_stream_can_be_overtaken() {
    let computer = Computer::start();
    let phone = Phone::paired_with(&computer, PATIENCE.as_millis() as u64);
    let thread = with_an_answer(&phone);
    phone.assert_taken(&phone.write(Some(&thread), "czekaj", "").unwrap());
    phone.assert_taken(&phone.write(None, "inny wątek", "").unwrap());
    // (By now it knows that its stream is gone, and asks for the turn.)
    thread::sleep(Duration::from_millis(500));
    let steered = phone.write(Some(&thread), "teraz to", "steer").unwrap();
    phone.assert_taken(&steered);
    until("it is answered", || {
        phone
            .thread(&thread)
            .last()
            .is_some_and(|t| t == "Odpowiedź: teraz to")
    });
    assert_eq!(computer.prompts().last().unwrap(), "teraz to");
}

fn handle(phone: &Phone) -> tauri::AppHandle<tauri::test::MockRuntime> {
    phone.app.handle().clone()
}

/// Its window was closed, or its page loaded anew, while the message was on its way.
#[test]
fn a_message_no_window_takes_back_stays_in_its_thread() {
    let computer = Computer::start();
    let phone = Phone::paired_with(&computer, 1000);
    let thread = with_an_answer(&phone);
    computer.set_away(true);
    let sent = phone.write(Some(&thread), "okno zamknięte", "").unwrap();
    assert!(phone.outcome(&sent).given_back);
    until("the thread says why", || phone.thread(&thread).len() == 4);
    assert_eq!(phone.thread(&thread)[2], "okno zamknięte");
    assert!(!phone.take_back(&sent), "too late");
    assert_eq!(phone.thread(&thread).len(), 4);
}

#[test]
fn what_a_computer_says_is_cut_to_a_line() {
    let ended = LinkFailure::Ended {
        why: End::Refused,
        detail: format!("\n  ż{}\nsecond", "x".repeat(5_000_000)),
        code: String::new(),
    };
    for text in in_every_language(&ended) {
        assert!(
            text.chars().count() < 400 && text.ends_with('…'),
            "{}",
            text.len()
        );
        assert!(text.contains(": żxxx"));
    }
}

#[test]
fn a_computer_that_no_longer_knows_the_phone_gives_the_message_back() {
    let computer = Computer::start();
    let phone = Phone::paired_with(&computer, PATIENCE.as_millis() as u64);
    let first = phone.write(None, "pierwsza", "").unwrap();
    let thread = first.thread_id.unwrap();
    phone.wait_for_thread(&thread, &["pierwsza", "Odpowiedź: pierwsza"]);
    computer.unpair();
    let ended = LinkFailure::Ended {
        why: End::Unauthorized,
        detail: String::new(),
        code: "unauthorized".to_owned(),
    };
    // (The session may have heard of it already: then the message starts another, which is refused.)
    match phone.write(Some(&thread), "druga", "") {
        Ok(sent) => phone.assert_given_back(&sent, &ended),
        Err(reason) => assert!(in_every_language(&ended).contains(&reason), "{reason}"),
    }
    assert_eq!(computer.prompts(), ["pierwsza"]);
    assert_eq!(phone.thread(&thread), ["pierwsza", "Odpowiedź: pierwsza"]);
}

#[test]
fn an_agent_that_is_not_installed_there_or_makes_no_session_gives_the_message_back() {
    let computer = Computer::start();
    let phone = Phone::paired_with(&computer, PATIENCE.as_millis() as u64);
    let threads = || {
        let backend = phone.app.state::<Mutex<AppBackend>>();
        let list = backend.lock().unwrap().dispatch("agents.list", json!({}));
        list.unwrap()["threads"].as_array().unwrap().len()
    };
    let before = threads();
    computer.knobs.not_installed.store(true, Ordering::SeqCst);
    let reason = phone.write(None, "halo", "").unwrap_err();
    assert!(
        reason.contains("Laptop") && reason.contains("nie ma takiego programu"),
        "{reason}"
    );
    computer.knobs.not_installed.store(false, Ordering::SeqCst);
    // An error of its own, and the one that asks the user to sign in, which nobody does from here.
    for code in [-32603, -32000] {
        computer.knobs.refuse_sessions.store(code, Ordering::SeqCst);
        let reason = phone.write(None, "halo", "").unwrap_err();
        assert!(reason.contains("Zaloguj się"), "{code}: {reason}");
    }
    assert_eq!(
        threads(),
        before,
        "no thread for a message that is in its field"
    );
    assert!(computer.prompts().is_empty());
}

#[test]
fn an_agent_that_never_answers_does_not_hold_the_message_for_ever() {
    let computer = Computer::start();
    computer.knobs.mute.store(true, Ordering::SeqCst);
    // (Longer than the start waits for the agent.)
    let phone = Phone::paired_with(&computer, 1500);
    let sent = phone.write(None, "halo", "").unwrap();
    phone.assert_given_back(&sent, &LinkFailure::Unsent { reached: true });
    let thread = sent.thread_id.unwrap();
    assert!(phone.thread(&thread).is_empty());
}

#[test]
fn a_message_for_a_session_that_ends_in_that_moment_starts_the_next_one() {
    let computer = Computer::start();
    let phone = Phone::paired_with(&computer, PATIENCE.as_millis() as u64);
    let thread = with_an_answer(&phone);
    let session = phone.runtime().all_sessions_live()[0].session_id.clone();
    phone.runtime().end_with_the_next_message(&session);
    let sent = phone.write(Some(&thread), "druga", "").unwrap();
    phone.assert_taken(&sent);
    assert_ne!(sent.session_id.as_deref(), Some(session.as_str()));
    phone.wait_for_thread(
        &thread,
        &[
            "pierwsza",
            "Odpowiedź: pierwsza",
            "druga",
            "Odpowiedź: druga",
        ],
    );
    assert_eq!(computer.prompts(), ["pierwsza", "druga"]);
}

/// The computer runs one agent of a kind for the phone: a thread takes it from another one.
#[test]
fn two_threads_with_one_agent_get_their_messages_there() {
    let computer = Computer::start();
    let phone = Phone::paired_with(&computer, PATIENCE.as_millis() as u64);
    let [first, second] = ["a1", "b1"].map(|text| {
        let sent = phone.write(None, text, "").unwrap();
        phone.assert_taken(&sent);
        let thread = sent.thread_id.unwrap();
        phone.wait_for_thread(&thread, &[text, &format!("Odpowiedź: {text}")]);
        thread
    });
    for (thread, text) in [(&first, "a2"), (&second, "b2"), (&first, "a3")] {
        let sent = phone.write(Some(thread), text, "").unwrap();
        phone.assert_taken(&sent);
        until("the answer is in the thread", || {
            phone.thread(thread).last() == Some(&format!("Odpowiedź: {text}"))
        });
    }
    assert_eq!(computer.prompts(), ["a1", "b1", "a2", "b2", "a3"]);

    // What waits behind a turn whose agent is taken away goes once that turn is over there.
    let working = phone.write(Some(&first), "czekaj", "").unwrap();
    phone.assert_taken(&working);
    let waiting = phone.write(Some(&first), "a4", "queue").unwrap();
    phone.assert_taken(&phone.write(Some(&second), "b3", "").unwrap());
    computer.knobs.go.store(true, Ordering::SeqCst);
    phone.assert_taken(&waiting);
    until("it is answered", || {
        phone
            .thread(&first)
            .last()
            .is_some_and(|t| t == "Odpowiedź: a4")
    });
    let texts = phone.thread(&first);
    assert_eq!(
        texts[texts.len() - 4..],
        ["czekaj", "Zaczynam… Gotowe", "a4", "Odpowiedź: a4"]
    );
}

/// The computer is started again in every moment around the one in which a message is written: it
/// goes through the old session, a second stream or a new session, and arrives once.
#[test]
fn a_message_written_while_the_computer_starts_again_arrives_once() {
    let computer = Computer::start();
    let phone = Phone::paired_with(&computer, PATIENCE.as_millis() as u64);
    let first = phone.write(None, "0", "").unwrap();
    let thread = first.thread_id.clone().unwrap();
    let mut expected = vec!["0".to_owned(), "Odpowiedź: 0".to_owned()];
    phone.assert_taken(&first);
    for round in 1..=12u64 {
        let texts: Vec<_> = expected.iter().map(String::as_str).collect();
        phone.wait_for_thread(&thread, &texts);
        until("the turn is over", || {
            let session = phone.runtime().all_sessions_live().pop();
            session.is_none_or(|s| s.status == "ready")
        });
        computer.restart();
        thread::sleep(Duration::from_millis((round - 1) * 7));
        let text = round.to_string();
        let sent = phone.write(Some(&thread), &text, "").unwrap();
        phone.assert_taken(&sent);
        expected.extend([text.clone(), format!("Odpowiedź: {text}")]);
    }
    let texts: Vec<_> = expected.iter().map(String::as_str).collect();
    phone.wait_for_thread(&thread, &texts);
    let heard: Vec<_> = (0..=12).map(|round| round.to_string()).collect();
    assert_eq!(computer.prompts(), heard);
}

#[test]
fn what_the_computer_refuses_is_said_in_words() {
    let computer = Computer::start();
    let phone = Phone::paired_with(&computer, PATIENCE.as_millis() as u64);
    let refused = phone.start("nieznany").unwrap_err();
    let failure = LinkFailure::Ended {
        why: End::Refused,
        detail: "This computer has no agent nieznany".to_owned(),
        code: "unknown_agent".to_owned(),
    };
    let texts = in_every_language(&failure);
    assert!(texts.contains(&refused), "{refused}");
    assert_eq!(
        texts,
        [
            "“Laptop” does not share the agent “nieznany”.",
            "„Laptop” nie udostępnia agenta „nieznany”.",
            "„Laptop“ gibt den Agenten „nieznany“ nicht frei.",
        ]
    );
}

#[test]
fn every_failure_is_told_in_the_language_of_the_interface() {
    let ended = |why, code: &str, detail: &str| LinkFailure::Ended {
        why,
        detail: detail.to_owned(),
        code: code.to_owned(),
    };
    for failure in [
        LinkFailure::Unsent { reached: false },
        LinkFailure::Unsent { reached: true },
        LinkFailure::Doubtful,
        LinkFailure::AnswerLost,
        ended(End::Unauthorized, "unauthorized", ""),
        ended(End::Version, "", "2"),
        ended(End::Unreachable, "", "connection refused"),
        ended(End::Refused, "unknown_agent", "This computer has no agent"),
        ended(End::Refused, "too_many_streams", "Too many agents run"),
        ended(End::Refused, "scope", "start"),
        ended(End::Refused, "gap", "Messages are missing"),
        ended(End::AgentEnded, "", "exit code 1"),
        ended(End::AgentEnded, "", REPLACED_STREAM),
        ended(End::AgentEnded, "", ""),
        ended(End::Gone, "no_stream", "No such stream"),
    ] {
        let [en, pl, de] = in_every_language(&failure);
        assert!(en != pl && pl != de && de != en, "{en} / {pl} / {de}");
        for text in [en, pl, de] {
            assert!(text.contains("Laptop") && !text.contains('%'), "{text}");
        }
    }
}

#[test]
fn the_agent_ends_with_its_session() {
    let computer = Computer::start();
    let phone = Phone::paired_with(&computer, PATIENCE.as_millis() as u64);
    let session = phone.start("probny").unwrap();
    phone.send(&session, "czekaj");
    until("the agent has begun", || computer.prompts().len() == 1);
    assert!(phone.runtime().stop_session_sync(&session).unwrap());
    // (Told to stop before its stream goes: the computer would let the turn go on otherwise.)
    until("the agent was told to stop", || {
        computer.heard("session/cancel").len() == 1
    });
}

mod given_up;
