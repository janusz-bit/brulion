//! The app before the real server: sessions of [`AcpAgentsRuntime`] with an agent of a computer
//! that is [`AcpHost`] of `brulion-cli acp serve` itself, on a loopback port. The agent is scripted;
//! the test decides which answers get lost and when the computer is away.

use std::collections::HashMap;
use std::io::{ErrorKind, Read as _, Write as _};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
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

use super::{End, LinkFailure, RemoteAgentTarget};
use crate::acp_agents::{AcpAgentsRuntime, AcpSessionPollDto, LocalAcpSessionStartSpec};
use crate::backend::AppBackend;
use crate::paths::{PersistedAcpDevice, PersistedAcpState, save_acp_state};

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
    /// Every message the agents got, in order.
    heard: Mutex<Vec<Value>>,
}

struct Computer {
    knobs: Arc<Knobs>,
    port: u16,
    thread: Option<JoinHandle<()>>,
    _dir: tempfile::TempDir,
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
            _dir: dir,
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
        host.poll();
        for action in host.take_actions() {
            match action {
                HostTransportAction::Write { conn, bytes } => {
                    let Some((stream, is_send)) = connections.get_mut(&conn) else {
                        continue;
                    };
                    let is_lost = *is_send
                        && knobs
                            .lose_send_answers
                            .try_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1))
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
        Ok(Box::new(ScriptedAgent {
            stream_id: stream_id.to_owned(),
            said: self.said.clone(),
            knobs: Arc::clone(&self.knobs),
            running: true,
            open_prompt: None,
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
            Some("session/new") => {
                self.say(json!({"id": id, "result": {"sessionId": "sesja-1"}}));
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
                if text.starts_with("czekaj") {
                    self.write(&session, "Zaczynam…");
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
    runtime: AcpAgentsRuntime,
    _dir: tempfile::TempDir,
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
        app.manage(Mutex::new(AppBackend::default()));
        Self {
            app,
            runtime,
            _dir: dir,
        }
    }

    fn start(&self, agent: &str) -> Result<String, String> {
        self.runtime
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
        self.runtime
            .session_send_with_mode(session, text.to_owned(), "")
            .unwrap();
    }

    fn poll(&self, session: &str) -> Option<AcpSessionPollDto> {
        self.runtime.session_poll_by_id(session)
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
        .runtime
        .session_answer_by_option(&session, "Tak")
        .unwrap();
    phone.wait_for_answer(&session, "Wybrano: tak");

    // Stop, and what was waiting in line goes once the line is let go.
    phone.send(&session, "czekaj");
    until("the agent has begun", || {
        computer.prompts().last().is_some_and(|p| p == "czekaj")
    });
    phone
        .runtime
        .session_send_with_mode(&session, "w kolejce".to_owned(), "queue")
        .unwrap();
    phone.runtime.session_cancel(&session).unwrap();
    until("the agent was told to stop", || {
        computer.heard("session/cancel").len() == 1
    });
    phone.runtime.session_resume_queue_sync(&session).unwrap();
    phone.wait_for_answer(&session, "Odpowiedź: w kolejce");

    // One that takes the place of what the agent does.
    phone.send(&session, "czekaj znów");
    phone
        .runtime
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

/// The words for `failure` in English, Polish and German. (Other tests change the process's
/// language, which the session's thread speaks.)
fn in_every_language(failure: &LinkFailure) -> [String; 3] {
    let _isolated = brulion_tr::isolate_thread();
    let target = RemoteAgentTarget {
        base_url: String::new(),
        token: TOKEN.to_owned(),
        agent_id: "nieznany".to_owned(),
        device_name: "Laptop".to_owned(),
        unsent_limit_ms: 0,
    };
    ["en", "pl", "de"].map(|language| {
        brulion_tr::set_translator(brulion_tr::catalog_translator(language));
        failure.text(&target)
    })
}

/// The last event of the session, which the window hears.
fn last_failure(events: &Arc<Mutex<Vec<Value>>>) -> Option<Value> {
    let events = events.lock().unwrap();
    events.iter().rev().find(|e| e["kind"] == "error").cloned()
}

fn listen(phone: &Phone) -> Arc<Mutex<Vec<Value>>> {
    use tauri::Listener as _;
    let events = Arc::new(Mutex::new(Vec::new()));
    let heard = Arc::clone(&events);
    phone
        .app
        .handle()
        .listen_any(crate::acp_agents::ACP_EVENT, move |event| {
            let event: Value = serde_json::from_str(event.payload()).unwrap();
            heard.lock().unwrap().push(event);
        });
    events
}

#[test]
fn a_message_that_cannot_be_sent_ends_its_turn_and_says_so() {
    let computer = Computer::start();
    let phone = Phone::paired_with(&computer, 1500);
    let events = listen(&phone);
    let session = phone.start("probny").unwrap();
    phone.wait_for_status(&session, "ready");
    computer.set_away(true);
    phone.send(&session, "nie dojdzie");
    until("the session is over", || phone.poll(&session).is_none());
    let failure = last_failure(&events).expect("the window hears of it");
    assert_eq!(failure["stopReason"], "unsent");
    let text = failure["error"].as_str().unwrap();
    assert!(
        in_every_language(&LinkFailure::Unsent { reached: false }).contains(&text.to_owned()),
        "{text}"
    );
    // It was given back: it does not arrive later after all.
    computer.set_away(false);
    thread::sleep(Duration::from_millis(700));
    assert!(computer.prompts().is_empty());
}

#[test]
fn an_agent_that_never_answers_does_not_hold_the_message_for_ever() {
    let computer = Computer::start();
    computer.knobs.mute.store(true, Ordering::SeqCst);
    // (Longer than the start waits for the agent.)
    let phone = Phone::paired_with(&computer, 1500);
    let events = listen(&phone);
    let session = phone.start("probny").unwrap();
    phone.send(&session, "halo");
    until("the session is over", || phone.poll(&session).is_none());
    let failure = last_failure(&events).expect("the window hears of it");
    assert_eq!(failure["stopReason"], "unsent");
    let text = failure["error"].as_str().unwrap();
    assert!(
        in_every_language(&LinkFailure::Unsent { reached: true }).contains(&text.to_owned()),
        "{text}"
    );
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
        ended(End::Unauthorized, "unauthorized", ""),
        ended(End::Version, "", "2"),
        ended(End::Unreachable, "", "connection refused"),
        ended(End::Refused, "unknown_agent", "This computer has no agent"),
        ended(End::Refused, "too_many_streams", "Too many agents run"),
        ended(End::Refused, "scope", "start"),
        ended(End::Refused, "gap", "Messages are missing"),
        ended(End::AgentEnded, "", "exit code 1"),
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
    assert!(phone.runtime.stop_session_sync(&session).unwrap());
    // (Told to stop before its stream goes: the computer would let the turn go on otherwise.)
    until("the agent was told to stop", || {
        computer.heard("session/cancel").len() == 1
    });
}
