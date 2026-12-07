//! The agent behind one connection (`acp::Client`): the handshake, its sessions, the turns of
//! conversations. Pure protocol over a `send` function and [`Client::received`] bytes (tests play
//! the agent); what the C++ client emits as signals comes out of [`Client::take_events`] in the
//! order it happened, and the app's handlers for the agent's requests (`setHandler`,
//! `setExtensionHandler`) are flags ([`Client::set_handler`], [`Client::set_extension_handler`])
//! whose requests come out as events too.

use std::collections::BTreeMap;

use brulion_qt::simplified;
use brulion_qtjson::{Object, Value, value_eq};

use crate::acp::{
    AUTH_REQUIRED, AuthMethod, Block, ConfigOption, Failure, FailureKind, INVALID_PARAMS,
    METHOD_NOT_FOUND, PROTOCOL_VERSION, Permission, SessionInfo, TURN_META_KEY, ToolCall,
    TurnInput, TurnState, Via, read_auth_methods, read_options, read_permission,
};
use crate::connection::{CLOSED_CODE, Connection, Error, Incoming, LineSink};
use crate::json::{obj, object, string, strings};
use crate::remote::ClockHandle;
use crate::text::trimmed;

/// How long a stopped turn's last words may come after it ended (no turn of the agent's own).
const STOPPED_QUIET_MS: u64 = 3000;
/// How often the turns of the agent's own are looked at (one quiet too long ends).
const OWN_TURN_CHECK_MS: u64 = 15_000;

/// How many of `tools` went on in the background ([`ToolCall::background`]).
fn background_calls(tools: &[ToolCall]) -> usize {
    tools.iter().filter(|t| t.background).count()
}

/// An update of what the agent does (its words, thoughts, tool calls, plan): one that comes with
/// no turn running starts a turn of its own.
fn agent_work(kind: &str) -> bool {
    matches!(
        kind,
        "agent_message_chunk" | "agent_thought_chunk" | "tool_call" | "tool_call_update" | "plan"
    )
}

/// How long a turn of the agent's own runs without a word before it is taken as ended.
pub const DEFAULT_OWN_TURN_QUIET_MS: u64 = 10 * 60 * 1000;

/// What the client offers the agent besides the protocol itself (served by the app).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Capabilities {
    /// fs/read_text_file, fs/write_text_file
    pub files: bool,
    /// terminal/create, /output, /wait_for_exit, /kill, /release
    pub terminals: bool,
}

/// What the C++ client's signals say, in order.
#[derive(Debug, Clone, PartialEq)]
#[allow(clippy::large_enum_variant)]
pub enum ClientEvent {
    /// The answer and the thoughts so far of `key`'s turn.
    Progress {
        key: String,
        text: String,
        thoughts: String,
    },
    /// What the agent does now in `key`'s turn ("" nothing to say).
    Status {
        key: String,
        text: String,
    },
    /// The tool calls or the plan of `key`'s turn changed ([`Client::turn`]).
    ActivityChanged {
        key: String,
    },
    /// The options, commands or usage of `key`'s session changed ([`Client::session`]).
    SessionChanged {
        key: String,
    },
    /// The session of `key` is there (`resumed`: one of an earlier run).
    SessionStarted {
        key: String,
        session_id: String,
        resumed: bool,
    },
    /// [`Client::open`] of `key` made its session (or failed: `Failed` came).
    Opened {
        key: String,
    },
    /// The agent asks the user ([`Client::answer`] with one of the options).
    PermissionAsked {
        key: String,
        permission: Permission,
    },
    /// The agent wants the user signed in before `key`'s turn can go on
    /// ([`Client::authenticate`]); its message ("" none).
    AuthRequired {
        key: String,
        methods: Vec<AuthMethod>,
        message: String,
    },
    Finished {
        key: String,
        text: String,
        stop_reason: String,
    },
    Failed {
        key: String,
        failure: Failure,
    },
    /// The agent works in `key` with no prompt of the client's — Claude Code after its work in the
    /// background ended: a turn of its own, running (`Progress`, `Status`, `ActivityChanged` come as
    /// for any turn) until `Finished` — its result's `usage_update` with a cost, or
    /// [`Client::set_own_turn_quiet_ms`] without a word — or `Failed`; [`Client::cancel`] stops it.
    OwnTurnStarted {
        key: String,
    },
    /// [`Client::background`] of `key` changed.
    BackgroundChanged {
        key: String,
        count: usize,
    },
    /// A notification of an extension method (a name starting with "_"): the conversation of its
    /// params' `sessionId` ("" none known), its method and params.
    ExtensionNotified {
        key: String,
        method: String,
        params: Object,
    },
    /// The agent's request for files or a terminal (`fs/…`, `terminal/…`), for a session the client
    /// knows, while a handler is set: answered with [`Client::respond`] / [`Client::respond_error`].
    Request {
        key: String,
        id: Value,
        method: String,
        params: Object,
    },
    /// The request of an extension method (a name starting with "_"), while an extension handler
    /// is set.
    ExtensionRequest {
        id: Value,
        method: String,
        params: Object,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    None,
    Starting,
    Ready,
    Failed,
}

/// What an answer of the agent is for (the C++'s callbacks).
#[derive(Debug, Clone, PartialEq)]
enum Pending {
    Initialize,
    NewSession {
        serial: u64,
        resume: String,
    },
    Option {
        serial: u64,
        id: String,
        value: Value,
        then_apply: bool,
    },
    Authenticate {
        serial: u64,
    },
    Prompt {
        serial: u64,
    },
    Ignore,
}

#[derive(Debug, Clone)]
struct Turn {
    input: TurnInput,
    /// `open()`: no prompt.
    open_only: bool,
    cancelled: bool,
    /// session/prompt sent.
    prompting: bool,
    /// Its session was made for it: the first prompt goes.
    fresh: bool,
    /// The agent's own ([`ClientEvent::OwnTurnStarted`]): no prompt answers it.
    own: bool,
    /// … when its last update came (the clock's monotonic ms).
    heard: u64,
    state: TurnState,
    /// The agent's questions waiting, the first one shown ({its request's id, the question}).
    questions: Vec<(Value, Permission)>,
}

impl Turn {
    fn new(input: TurnInput) -> Self {
        Self {
            input,
            open_only: false,
            cancelled: false,
            prompting: false,
            fresh: false,
            own: false,
            heard: 0,
            state: TurnState::default(),
            questions: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Default)]
struct Session {
    /// Which session this is, for good: an answer of the agent finds its session by it, so a
    /// conversation renamed (or closed and asked again) meanwhile gets what is its own.
    serial: u64,
    /// "" before session/new answered.
    id: String,
    /// session/new (or authenticate, load, resume) on its way.
    creating: bool,
    /// The turn running (or cancelled, its answer still to come).
    turn: Option<Turn>,
    /// A turn sent while a cancelled one ends.
    next: Option<TurnInput>,
    info: SessionInfo,
    /// Options set before the session came.
    wanted: BTreeMap<String, Value>,
    /// The last turn that finished.
    last: Option<TurnState>,
    /// [`Client::background`].
    background: usize,
    /// … of earlier turns, still going on while a turn of the agent's own runs.
    carried: usize,
    /// A stopped turn's last words come until then (the clock's ms): no turn of its own.
    quiet_until: u64,
}

fn cancelled_outcome() -> Value {
    Value::Object(obj([(
        "outcome",
        obj([("outcome", "cancelled".into())]).into(),
    )]))
}

fn failure_of(error: &Error) -> Failure {
    Failure {
        kind: if error.code == CLOSED_CODE {
            FailureKind::Closed
        } else {
            FailureKind::Error
        },
        detail: error.message.clone(),
    }
}

/// The agent behind one connection.
pub struct Client {
    conn: Connection<Pending>,
    version: String,
    capabilities: Capabilities,
    handler: bool,
    extension_handler: bool,
    phase: Phase,
    start_failure: Option<Failure>,
    agent_name: String,
    agent_version: String,
    images: bool,
    embedded: bool,
    resume: bool,
    load: bool,
    close: bool,
    auth_methods: Vec<AuthMethod>,
    /// By conversation.
    sessions: BTreeMap<String, Session>,
    /// The last [`Session::serial`] given.
    serials: u64,
    events: Vec<ClientEvent>,
    /// The host's clock (the C++'s `QElapsedTimer`); without one time stands still at 0 — an own turn
    /// never ends for saying nothing, and after a stopped turn the agent starts none of its own.
    clock: Option<ClockHandle>,
    /// When the next look at the turns of the agent's own is due (the C++'s `QTimer`).
    own_timer: Option<u64>,
    own_quiet_ms: u64,
    /// Lines that were no message (for the log), as `Connection::onMalformed` told them.
    malformed: Vec<String>,
}

impl std::fmt::Debug for Client {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Client")
            .field("phase", &self.phase)
            .field("agent_name", &self.agent_name)
            .finish_non_exhaustive()
    }
}

impl Client {
    /// `version`: the app's, for the agent's log (clientInfo); "" is "0".
    pub fn new(send: LineSink, version: &str) -> Self {
        let mut conn = Connection::new(send);
        conn.serve_requests = true;
        Self {
            conn,
            version: if version.is_empty() { "0" } else { version }.to_owned(),
            capabilities: Capabilities::default(),
            handler: false,
            extension_handler: false,
            phase: Phase::None,
            start_failure: None,
            agent_name: String::new(),
            agent_version: String::new(),
            images: false,
            embedded: false,
            resume: false,
            load: false,
            close: false,
            auth_methods: Vec::new(),
            sessions: BTreeMap::new(),
            serials: 0,
            events: Vec::new(),
            clock: None,
            own_timer: None,
            own_quiet_ms: DEFAULT_OWN_TURN_QUIET_MS,
            malformed: Vec::new(),
        }
    }

    /// Lends the client the host's clock (its monotonic milliseconds time the turns of the
    /// agent's own and the quiet after a stopped turn).
    pub fn set_clock(&mut self, clock: ClockHandle) {
        self.clock = Some(clock);
    }

    /// How long a turn of the agent's own ([`ClientEvent::OwnTurnStarted`]) runs without a word of
    /// it before it is taken as ended (an agent that says nothing of its end);
    /// [`DEFAULT_OWN_TURN_QUIET_MS`].
    pub fn set_own_turn_quiet_ms(&mut self, ms: u64) {
        self.own_quiet_ms = ms;
    }

    fn now_ms(&self) -> u64 {
        self.clock.as_ref().map_or(0, |c| c.monotonic_ms())
    }

    /// `now` + the quiet after a stopped turn.
    fn stopped_until(&self) -> u64 {
        self.now_ms() + STOPPED_QUIET_MS
    }

    /// Looks at the turns of the agent's own when the host's timer is due (the C++'s `QTimer`): one
    /// that said nothing too long ends ([`ClientEvent::Finished`]).
    pub fn run_timers(&mut self) {
        let Some(due) = self.own_timer else { return };
        if self.now_ms() < due {
            return;
        }
        self.check_own_turns();
    }

    /// The clock's monotonic ms at which [`Client::run_timers`] is next due (`None`: no turn of the
    /// agent's own is being watched).
    pub fn next_timer_ms(&self) -> Option<u64> {
        self.own_timer
    }

    /// How much of the agent's work in `key` goes on in the background after its turn ended (its
    /// tool calls with [`ToolCall::background`], less each turn of its own since): 0 none, or while
    /// a turn runs.
    pub fn background(&self, key: &str) -> usize {
        self.sessions.get(key).map_or(0, |s| s.background)
    }

    fn set_background(&mut self, key: &str, count: usize) {
        let Some(it) = self.sessions.get_mut(key) else {
            return;
        };
        if it.background == count {
            return;
        }
        it.background = count;
        self.events.push(ClientEvent::BackgroundChanged {
            key: key.to_owned(),
            count,
        });
    }

    /// What the client offers (before the first turn: the handshake says it).
    pub fn set_capabilities(&mut self, capabilities: Capabilities) {
        self.capabilities = capabilities;
    }

    /// The app serves the agent's requests for files and terminals ([`ClientEvent::Request`]);
    /// unset, they are answered "method not found".
    pub fn set_handler(&mut self, on: bool) {
        self.handler = on;
    }

    /// The app serves the requests of extension methods ([`ClientEvent::ExtensionRequest`]);
    /// unset, "method not found".
    pub fn set_extension_handler(&mut self, on: bool) {
        self.extension_handler = on;
    }

    pub fn respond(&mut self, id: &Value, result: &Value) {
        self.conn.respond(id, result);
    }

    pub fn respond_error(&mut self, id: &Value, code: i32, message: &str) {
        self.conn.respond_error(id, code, message);
    }

    /// What happened since the last call, in order.
    pub fn take_events(&mut self) -> Vec<ClientEvent> {
        std::mem::take(&mut self.events)
    }

    /// The lines of the agent that were no JSON-RPC message, since the last call.
    pub fn take_malformed(&mut self) -> Vec<String> {
        std::mem::take(&mut self.malformed)
    }

    /// Bytes the agent wrote.
    pub fn received(&mut self, bytes: &[u8]) {
        for item in self.conn.receive(bytes) {
            match item {
                Incoming::Request { id, method, params } => self.on_request(&id, &method, &params),
                Incoming::Notification { method, params } => self.on_notification(&method, &params),
                Incoming::Answer { tag, result, error } => self.on_answer(tag, &result, &error),
                Incoming::Malformed(why) => self.malformed.push(why),
            }
        }
    }

    /// The agent's process ended (`why` for the user): every turn fails ([`FailureKind::Closed`]).
    pub fn closed(&mut self, why: &str) {
        self.phase = Phase::Failed;
        let failure = Failure {
            kind: FailureKind::Closed,
            detail: why.to_owned(),
        };
        self.start_failure = Some(failure.clone());
        // (each request's callback fails its turn)
        for (tag, error) in self.conn.close(why) {
            self.on_answer(tag, &Value::Null, &error);
        }
        self.fail_all(&failure);
    }

    fn entry(&mut self, key: &str) -> &mut Session {
        if !self.sessions.contains_key(key) {
            self.serials += 1;
            self.sessions.insert(
                key.to_owned(),
                Session {
                    serial: self.serials,
                    ..Session::default()
                },
            );
        }
        self.sessions.get_mut(key).expect("just inserted")
    }

    fn key_of_serial(&self, serial: u64) -> Option<String> {
        self.sessions
            .iter()
            .find(|(_, s)| s.serial == serial)
            .map(|(k, _)| k.clone())
    }

    /// The turn of `key` runs (cancelled ones not).
    pub fn running(&self, key: &str) -> bool {
        self.sessions.get(key).is_some_and(|s| {
            s.turn
                .as_ref()
                .is_some_and(|t| !t.cancelled && !t.open_only)
                || s.next.is_some()
        })
    }

    /// Starts the turn of the conversation `key` (its session made first when it has none). False
    /// when one runs in it already.
    pub fn prompt(&mut self, key: &str, input: TurnInput) -> bool {
        if self.running(key) {
            return false;
        }
        let phase = self.phase;
        // (What went on in the background may end within this turn: the agent says so there, if at all.)
        self.entry(key).carried = 0;
        self.set_background(key, 0);
        let s = self.entry(key);
        if let Some(t) = &mut s.turn
            && t.open_only
            && !t.cancelled
        {
            // (The session being made by open() takes this turn.)
            t.input.first_prompt = input.first_prompt;
            t.input.prompt = input.prompt;
            for (k, v) in input.config {
                t.input.config.insert(k, v);
            }
            t.open_only = false;
            return true;
        }
        if s.turn.is_some() {
            // (a cancelled turn still ends: this one waits for it)
            s.next = Some(input);
            return true;
        }
        s.turn = Some(Turn::new(input));
        match phase {
            Phase::None => self.start(),
            Phase::Starting => {}
            Phase::Ready => self.start_turn(key),
            Phase::Failed => {
                let failure = self.start_failure.clone().unwrap_or(Failure {
                    kind: FailureKind::Closed,
                    detail: String::new(),
                });
                self.fail(key, &failure);
            }
        }
        true
    }

    /// Makes the session of `key` without a turn (its options and commands known then:
    /// `SessionChanged`, `Opened`); nothing when it has one or a turn runs. False: the agent
    /// failed.
    pub fn open(&mut self, key: &str, input: TurnInput) -> bool {
        if self.phase == Phase::Failed {
            return false;
        }
        let phase = self.phase;
        let s = self.entry(key);
        if s.turn.is_some() || !s.id.is_empty() || s.next.is_some() {
            return true;
        }
        let mut turn = Turn::new(input);
        turn.open_only = true;
        s.turn = Some(turn);
        if phase == Phase::None {
            self.start();
        } else if phase == Phase::Ready {
            self.start_turn(key);
        }
        true
    }

    fn start(&mut self) {
        self.phase = Phase::Starting;
        let params = obj([
            ("protocolVersion", PROTOCOL_VERSION.into()),
            (
                "clientCapabilities",
                obj([
                    (
                        "fs",
                        obj([
                            ("readTextFile", self.capabilities.files.into()),
                            ("writeTextFile", self.capabilities.files.into()),
                        ])
                        .into(),
                    ),
                    ("terminal", self.capabilities.terminals.into()),
                ])
                .into(),
            ),
            (
                "clientInfo",
                obj([
                    ("name", "brulion".into()),
                    ("title", "Brulion".into()),
                    ("version", self.version.as_str().into()),
                ])
                .into(),
            ),
        ]);
        self.conn
            .request("initialize", &params, Pending::Initialize);
    }

    fn on_initialized(&mut self, result: &Value, error: &Error) {
        if error.code != 0 {
            self.phase = Phase::Failed;
            let failure = failure_of(error);
            self.start_failure = Some(failure.clone());
            self.fail_all(&failure);
            return;
        }
        let r = result.to_object();
        let version = r.value("protocolVersion");
        if !version.is_double() || version.to_int() != PROTOCOL_VERSION {
            self.phase = Phase::Failed;
            let failure = Failure {
                kind: FailureKind::Version,
                detail: if version.is_double() {
                    version.to_int().to_string()
                } else {
                    version.to_qstring()
                },
            };
            self.start_failure = Some(failure.clone());
            self.fail_all(&failure);
            return;
        }
        let info = object(&r, "agentInfo");
        self.agent_name = simplified(&string(&info, "title"));
        if self.agent_name.is_empty() {
            self.agent_name = simplified(&string(&info, "name"));
        }
        self.agent_version = simplified(&string(&info, "version"));
        let caps = object(&r, "agentCapabilities");
        let prompts = object(&caps, "promptCapabilities");
        self.images = prompts.value("image").to_bool();
        self.embedded = prompts.value("embeddedContext").to_bool();
        self.load = caps.value("loadSession").to_bool();
        let session_caps = object(&caps, "sessionCapabilities");
        self.resume = session_caps.value("resume").is_object();
        self.close = session_caps.value("close").is_object();
        self.auth_methods = read_auth_methods(r.value("authMethods"));
        self.phase = Phase::Ready;
        let keys: Vec<String> = self.sessions.keys().cloned().collect();
        for key in keys {
            self.start_turn(&key);
        }
    }

    fn start_turn(&mut self, key: &str) {
        let Some(it) = self.sessions.get(key) else {
            return;
        };
        let Some(turn) = &it.turn else { return };
        if turn.prompting || it.creating {
            return;
        }
        if turn.cancelled {
            self.end_turn(key);
            return;
        }
        if it.id.is_empty() {
            self.new_session(key, true);
        } else {
            self.apply_options(key);
        }
    }

    fn session_params(input: &TurnInput) -> Object {
        let mut servers = Vec::new();
        for m in &input.mcp_servers {
            let env: Vec<Value> = m
                .env
                .iter()
                .map(|(name, value)| {
                    Value::Object(obj([
                        ("name", name.as_str().into()),
                        ("value", value.as_str().into()),
                    ]))
                })
                .collect();
            servers.push(Value::Object(obj([
                ("name", m.name.as_str().into()),
                ("command", m.command.as_str().into()),
                ("args", strings(&m.args)),
                ("env", Value::Array(env)),
            ])));
        }
        let mut params = obj([
            ("cwd", input.cwd.as_str().into()),
            ("mcpServers", Value::Array(servers)),
        ]);
        if !input.session_meta.is_empty() {
            params.insert("_meta", input.session_meta.clone());
        }
        params
    }

    fn new_session(&mut self, key: &str, try_resume: bool) {
        let (resume_cap, load_cap) = (self.resume, self.load);
        let Some(s) = self.sessions.get_mut(key) else {
            return;
        };
        s.creating = true;
        let serial = s.serial;
        let Some(turn) = &s.turn else { return };
        let mut params = Self::session_params(&turn.input);
        let resume = if try_resume && (resume_cap || load_cap) {
            turn.input.resume.clone()
        } else {
            String::new()
        };
        let mut method = "session/new";
        if !resume.is_empty() {
            method = if resume_cap {
                "session/resume"
            } else {
                "session/load"
            };
            params.insert("sessionId", resume.as_str());
        }
        self.conn
            .request(method, &params, Pending::NewSession { serial, resume });
    }

    fn on_new_session(&mut self, serial: u64, resume: &str, result: &Value, error: &Error) {
        // (The conversation's key now: it may have been renamed meanwhile.)
        let Some(key) = self.key_of_serial(serial) else {
            return;
        };
        let Some(it) = self.sessions.get_mut(&key) else {
            return;
        };
        it.creating = false;
        let id = if error.code != 0 {
            String::new()
        } else if resume.is_empty() {
            result.get("sessionId").to_qstring()
        } else {
            resume.to_owned()
        };
        if !id.is_empty() && it.turn.as_ref().is_none_or(|t| t.cancelled) {
            // (A turn cancelled meanwhile: the next one goes on in this session.)
            it.id = id.clone();
            it.info.options = read_options(&result.to_object());
            self.events.push(ClientEvent::SessionStarted {
                key: key.clone(),
                session_id: id.clone(),
                resumed: !resume.is_empty(),
            });
        }
        let Some(turn) = self.sessions.get(&key).and_then(|s| s.turn.as_ref()) else {
            return;
        };
        if turn.cancelled {
            self.end_turn(&key);
            return;
        }
        if error.code == AUTH_REQUIRED {
            self.events.push(ClientEvent::AuthRequired {
                key,
                methods: self.auth_methods.clone(),
                message: error.message.clone(),
            });
            return;
        }
        if !resume.is_empty() && error.code != 0 && error.code != CLOSED_CODE {
            // (the earlier session is gone: a new one, with the conversation so far)
            self.new_session(&key, false);
            return;
        }
        if error.code != 0 {
            self.fail(&key, &failure_of(error));
            return;
        }
        if id.is_empty() {
            self.fail(
                &key,
                &Failure {
                    kind: FailureKind::Malformed,
                    detail: "session/new gave no sessionId".to_owned(),
                },
            );
            return;
        }
        self.session_ready(
            &key,
            &id,
            &result.to_object(),
            resume.is_empty(),
            !resume.is_empty(),
        );
    }

    fn session_ready(&mut self, key: &str, id: &str, result: &Object, fresh: bool, resumed: bool) {
        let s = self.entry(key);
        s.id = id.to_owned();
        s.info.options = read_options(result);
        if let Some(t) = &mut s.turn {
            t.fresh = fresh;
        }
        self.events.push(ClientEvent::SessionStarted {
            key: key.to_owned(),
            session_id: id.to_owned(),
            resumed,
        });
        self.events.push(ClientEvent::SessionChanged {
            key: key.to_owned(),
        });
        self.apply_options(key);
    }

    fn apply_options(&mut self, key: &str) {
        let Some(it) = self.sessions.get_mut(key) else {
            return;
        };
        let Some(turn) = &mut it.turn else { return };
        if turn.cancelled {
            self.end_turn(key);
            return;
        }
        // The options asked for and not set yet, one at a time (an agent may answer them in any
        // order).
        let mut wanted = std::mem::take(&mut turn.input.config);
        for (k, v) in std::mem::take(&mut it.wanted) {
            wanted.insert(k, v);
        }
        let all = wanted.clone();
        for (k, v) in &all {
            let Some(option) = it.info.options.iter().find(|o| &o.id == k) else {
                continue;
            };
            if value_eq(&option.current, v) {
                continue;
            }
            if !option.boolean && !option.choices.iter().any(|c| c.value == v.to_qstring()) {
                continue;
            }
            let option = option.clone();
            wanted.remove(k);
            if let Some(t) = &mut it.turn {
                t.input.config = wanted;
            }
            it.creating = true; // (no prompt nor other option meanwhile)
            self.send_option(key, &option, v, true);
            return;
        }
        if it.turn.as_ref().is_some_and(|t| t.open_only) {
            self.end_turn(key);
            self.events.push(ClientEvent::Opened {
                key: key.to_owned(),
            });
            return;
        }
        self.send_prompt(key);
    }

    fn send_option(&mut self, key: &str, option: &ConfigOption, value: &Value, then_apply: bool) {
        let (session, serial) = self
            .sessions
            .get(key)
            .map(|s| (s.id.clone(), s.serial))
            .unwrap_or_default();
        let mut params = obj([("sessionId", session.into())]);
        let method = match option.via {
            Via::Config => {
                params.insert("configId", option.id.as_str());
                if option.boolean {
                    params.insert("type", "boolean");
                }
                params.insert("value", value.clone());
                "session/set_config_option"
            }
            Via::Mode => {
                params.insert("modeId", value.to_qstring());
                "session/set_mode"
            }
            Via::Model => {
                params.insert("modelId", value.to_qstring());
                "session/set_model"
            }
        };
        self.conn.request(
            method,
            &params,
            Pending::Option {
                serial,
                id: option.id.clone(),
                value: value.clone(),
                then_apply,
            },
        );
    }

    fn on_option(
        &mut self,
        serial: u64,
        id: &str,
        value: &Value,
        then_apply: bool,
        result: &Value,
        error: &Error,
    ) {
        let Some(key) = self.key_of_serial(serial) else {
            return;
        };
        let Some(it) = self.sessions.get_mut(&key) else {
            return;
        };
        if error.code == 0 {
            let r = result.to_object();
            if r.value("configOptions").is_array() {
                it.info.apply(&obj([
                    ("sessionUpdate", "config_option_update".into()),
                    ("configOptions", r.value("configOptions").clone()),
                ]));
            } else {
                for o in &mut it.info.options {
                    if o.id == id {
                        o.current = value.clone();
                    }
                }
            }
            self.events.push(ClientEvent::SessionChanged { key });
        }
        // (An option the agent refused is left as it is: the turn goes on.)
        if then_apply {
            let Some(now) = self.key_of_serial(serial) else {
                return;
            };
            if let Some(s) = self.sessions.get_mut(&now) {
                s.creating = false;
            }
            self.apply_options(&now);
        }
    }

    /// Sets an option of `key`'s session (`value`: a choice's value or a bool); before the
    /// session is there, it is set when it comes. False: no such option.
    pub fn set_option(&mut self, key: &str, id: &str, value: Value) -> bool {
        let s = self.entry(key);
        if s.id.is_empty() || s.creating || s.turn.as_ref().is_some_and(|t| !t.prompting) {
            s.wanted.insert(id.to_owned(), value); // (set when the session is there, before its prompt)
            return true;
        }
        let Some(option) = s.info.options.iter().find(|o| o.id == id).cloned() else {
            return false;
        };
        if value_eq(&option.current, &value) {
            return true;
        }
        self.send_option(key, &option, &value, false);
        true
    }

    /// The session of `key` is forgotten (not while a turn runs): its next turn makes a new one.
    pub fn forget(&mut self, key: &str) {
        let Some(it) = self.sessions.get(key) else {
            return;
        };
        if it.turn.is_some() || it.next.is_some() || it.creating {
            return;
        }
        self.sessions.remove(key);
    }

    /// The conversation `key` is gone: its turn cancelled, its session closed where the agent
    /// closes sessions (`session/close`), and forgotten.
    pub fn close(&mut self, key: &str) {
        if !self.sessions.contains_key(key) {
            return;
        }
        self.cancel(key);
        let id = self
            .sessions
            .get(key)
            .map(|s| s.id.clone())
            .unwrap_or_default();
        if !id.is_empty() && self.close && self.phase == Phase::Ready {
            self.conn.request(
                "session/close",
                &obj([("sessionId", id.into())]),
                Pending::Ignore,
            );
        }
        // (A cancelled turn's answer finds no session: nothing is said of it.)
        self.sessions.remove(key);
    }

    /// The conversation `from` is now `to` (a page renamed): its session goes with it.
    pub fn rename(&mut self, from: &str, to: &str) {
        if from == to || !self.sessions.contains_key(from) || self.sessions.contains_key(to) {
            return;
        }
        if let Some(s) = self.sessions.remove(from) {
            self.sessions.insert(to.to_owned(), s);
        }
    }

    /// Signs in with `method_id` (the `AuthRequired` event's) and goes on with the turn of `key`.
    pub fn authenticate(&mut self, key: &str, method_id: &str) {
        let Some(it) = self.sessions.get_mut(key) else {
            return;
        };
        if it.turn.as_ref().is_none_or(|t| t.cancelled) || it.creating || !it.id.is_empty() {
            return;
        }
        it.creating = true;
        let serial = it.serial;
        self.conn.request(
            "authenticate",
            &obj([("methodId", method_id.into())]),
            Pending::Authenticate { serial },
        );
    }

    fn on_authenticated(&mut self, serial: u64, error: &Error) {
        let Some(key) = self.key_of_serial(serial) else {
            return;
        };
        let Some(it) = self.sessions.get_mut(&key) else {
            return;
        };
        it.creating = false;
        let Some(turn) = &it.turn else { return };
        if turn.cancelled {
            self.end_turn(&key);
            return;
        }
        if error.code != 0 {
            self.fail(&key, &failure_of(error));
            return;
        }
        self.new_session(&key, true);
    }

    fn send_prompt(&mut self, key: &str) {
        let (images, embedded) = (self.images, self.embedded);
        let s = self.entry(key);
        let Some(t) = &mut s.turn else { return };
        t.prompting = true;
        let blocks: &Vec<Block> = if t.fresh && !t.input.first_prompt.is_empty() {
            &t.input.first_prompt
        } else {
            &t.input.prompt
        };
        let prompt: Vec<Value> = blocks
            .iter()
            .map(|b| Value::Object(b.to_json(images, embedded)))
            .collect();
        let mut params = obj([
            ("sessionId", s.id.as_str().into()),
            ("prompt", Value::Array(prompt)),
        ]);
        if !t.input.turn_id.is_empty() {
            params.insert(
                "_meta",
                obj([(TURN_META_KEY, t.input.turn_id.as_str().into())]),
            );
        }
        let serial = s.serial;
        self.conn
            .request("session/prompt", &params, Pending::Prompt { serial });
    }

    fn on_prompt(&mut self, serial: u64, result: &Value, error: &Error) {
        // (A conversation renamed while its turn, or a stopped one, was on its way: the answer is
        // the session's under its new key.)
        let Some(key) = self.key_of_serial(serial) else {
            return;
        };
        let stopped_until = self.stopped_until();
        let Some(it) = self.sessions.get_mut(&key) else {
            return;
        };
        let Some(turn) = &it.turn else { return };
        if turn.cancelled {
            // (Its last words may still come: no turn of the agent's own.)
            it.quiet_until = stopped_until;
            self.end_turn(&key);
            return;
        }
        if error.code != 0 {
            if error.code == CLOSED_CODE {
                it.id.clear(); // (the session went with the agent)
            }
            self.fail(&key, &failure_of(error));
            return;
        }
        let reason = result.get("stopReason").to_qstring();
        let text = trimmed(&turn.state.text).to_owned();
        if reason == "refusal" {
            self.fail(
                &key,
                &Failure {
                    kind: FailureKind::Refusal,
                    detail: text,
                },
            );
            return;
        }
        // (A turn of tool calls only — a file written — ends without words.)
        if text.is_empty() && (turn.state.tools.is_empty() || reason == "cancelled") {
            self.fail(
                &key,
                &Failure {
                    kind: FailureKind::Empty,
                    detail: reason,
                },
            );
            return;
        }
        it.last = Some(turn.state.clone());
        let left = it.carried + background_calls(&turn.state.tools);
        self.end_turn(&key);
        self.set_background(&key, left);
        self.events.push(ClientEvent::Finished {
            key,
            text,
            stop_reason: reason,
        });
    }

    /// Ends the turn of `key` without a word more of it (`Finished`/`Failed` do not come).
    pub fn cancel(&mut self, key: &str) {
        let stopped_until = self.stopped_until();
        let Some(it) = self.sessions.get_mut(key) else {
            return;
        };
        it.next = None;
        let Some(t) = &mut it.turn else { return };
        if t.cancelled {
            return;
        }
        let questions = std::mem::take(&mut t.questions);
        let (prompting, id) = (t.prompting, it.id.clone());
        let creating = it.creating;
        let own = t.own;
        if own {
            // (No prompt answers it: ended here, what it still says meanwhile not heard.)
            it.turn = None;
            it.quiet_until = stopped_until;
        } else if prompting {
            t.cancelled = true;
        } else if creating {
            t.cancelled = true; // (its session, or an option set on it, still answers)
        } else {
            it.turn = None; // (waiting for the handshake, or for a sign-in)
        }
        for (qid, _) in questions {
            self.conn.respond(&qid, &cancelled_outcome());
        }
        if prompting {
            self.conn
                .notify("session/cancel", &obj([("sessionId", id.into())]));
        }
    }

    /// Answers the question of `key`'s turn with the option `option_id`
    /// ([`Permission::options`]).
    pub fn answer(&mut self, key: &str, option_id: &str) {
        let Some(it) = self.sessions.get_mut(key) else {
            return;
        };
        let Some(t) = &mut it.turn else { return };
        if t.cancelled || t.questions.is_empty() {
            return;
        }
        let (id, question) = t.questions.remove(0);
        let next = t.questions.first().map(|(_, q)| q.clone());
        let offered = question.options.iter().any(|o| o.id == option_id);
        if offered {
            self.conn.respond(
                &id,
                &Value::Object(obj([(
                    "outcome",
                    obj([
                        ("outcome", "selected".into()),
                        ("optionId", option_id.into()),
                    ])
                    .into(),
                )])),
            );
        } else {
            self.conn.respond(&id, &cancelled_outcome());
        }
        if let Some(permission) = next {
            self.events.push(ClientEvent::PermissionAsked {
                key: key.to_owned(),
                permission,
            });
        }
    }

    fn end_turn(&mut self, key: &str) {
        let phase = self.phase;
        let Some(it) = self.sessions.get_mut(key) else {
            return;
        };
        it.turn = None;
        let Some(next) = it.next.take() else { return };
        it.turn = Some(Turn::new(next));
        if phase == Phase::Ready {
            self.start_turn(key);
        } else if phase == Phase::Failed {
            let failure = self.start_failure.clone().unwrap_or(Failure {
                kind: FailureKind::Closed,
                detail: String::new(),
            });
            self.fail(key, &failure);
        }
    }

    /// Starts a turn of the agent's own in `key` (an update came with no turn running); false: none.
    fn start_own_turn(&mut self, key: &str) -> bool {
        // (Not while its session is being made — session/load replays its history then —, nor
        // within a stopped turn's last words.)
        let now = self.now_ms();
        let ready = self.phase == Phase::Ready;
        let Some(it) = self.sessions.get_mut(key) else {
            return false;
        };
        if it.turn.is_some()
            || it.next.is_some()
            || it.creating
            || it.id.is_empty()
            || !ready
            || now < it.quiet_until
        {
            return false;
        }
        let mut turn = Turn::new(TurnInput::default());
        turn.own = true;
        turn.prompting = true;
        turn.heard = now;
        it.turn = Some(turn);
        // (Its work in the background ended, one piece of it at least.)
        it.carried = it.background.saturating_sub(1);
        self.set_background(key, 0);
        if self.own_timer.is_none() {
            let interval = OWN_TURN_CHECK_MS.min((self.own_quiet_ms / 2).max(10));
            self.own_timer = Some(now + interval);
        }
        self.events.push(ClientEvent::OwnTurnStarted {
            key: key.to_owned(),
        });
        true
    }

    fn end_own_turn(&mut self, key: &str) {
        let Some(it) = self.sessions.get_mut(key) else {
            return;
        };
        let Some(turn) = &it.turn else { return };
        if !turn.own {
            return;
        }
        let text = trimmed(&turn.state.text).to_owned();
        let last = turn.state.clone();
        let left = it.carried + background_calls(&last.tools);
        it.last = Some(last);
        it.turn = None;
        self.set_background(key, left);
        self.events.push(ClientEvent::Finished {
            key: key.to_owned(),
            text,
            stop_reason: "end_turn".to_owned(),
        });
    }

    fn check_own_turns(&mut self) {
        let now = self.now_ms();
        let mut quiet: Vec<String> = Vec::new();
        let mut own = 0usize;
        for (key, it) in &self.sessions {
            let Some(turn) = it.turn.as_ref().filter(|t| t.own) else {
                continue;
            };
            own += 1;
            // (Not while it asks the user: the answer may take long.)
            if turn.questions.is_empty() && now.saturating_sub(turn.heard) >= self.own_quiet_ms {
                quiet.push(key.clone());
            }
        }
        for key in &quiet {
            self.end_own_turn(key);
        }
        if own == quiet.len() {
            self.own_timer = None;
        } else {
            let interval = OWN_TURN_CHECK_MS.min((self.own_quiet_ms / 2).max(10));
            self.own_timer = Some(now + interval);
        }
    }

    fn fail(&mut self, key: &str, failure: &Failure) {
        let Some(it) = self.sessions.get_mut(key) else {
            return;
        };
        let Some(turn) = it.turn.take() else { return };
        it.next = None;
        if !turn.cancelled {
            self.events.push(ClientEvent::Failed {
                key: key.to_owned(),
                failure: failure.clone(),
            });
        }
    }

    fn fail_all(&mut self, failure: &Failure) {
        let keys: Vec<String> = self.sessions.keys().cloned().collect();
        for key in keys {
            let Some(it) = self.sessions.get_mut(&key) else {
                continue;
            };
            it.creating = false;
            if failure.kind == FailureKind::Closed {
                it.id.clear();
                it.carried = 0;
                self.set_background(&key, 0); // (its work in the background ended with it)
            }
            self.fail(&key, failure);
        }
    }

    fn on_answer(&mut self, tag: Pending, result: &Value, error: &Error) {
        match tag {
            Pending::Initialize => self.on_initialized(result, error),
            Pending::NewSession { serial, resume } => {
                self.on_new_session(serial, &resume, result, error);
            }
            Pending::Option {
                serial,
                id,
                value,
                then_apply,
            } => self.on_option(serial, &id, &value, then_apply, result, error),
            Pending::Authenticate { serial } => self.on_authenticated(serial, error),
            Pending::Prompt { serial } => self.on_prompt(serial, result, error),
            Pending::Ignore => {}
        }
    }

    fn on_notification(&mut self, method: &str, params: &Object) {
        if method.starts_with('_') {
            // An extension's (a computer relaying the protocol tells the app).
            let key = self.key_of(&string(params, "sessionId"));
            self.events.push(ClientEvent::ExtensionNotified {
                key,
                method: method.to_owned(),
                params: params.clone(),
            });
            return;
        }
        if method != "session/update" {
            return; // (nothing else is said to a client)
        }
        let key = self.key_of(&string(params, "sessionId"));
        if key.is_empty() {
            return;
        }
        let now = self.now_ms();
        let Some(it) = self.sessions.get_mut(&key) else {
            return;
        };
        let update = object(params, "update");
        let kind = string(&update, "sessionUpdate");
        let info_changed = it.info.apply(&update);
        if info_changed {
            self.events
                .push(ClientEvent::SessionChanged { key: key.clone() });
        }
        // A turn of the agent's own ends with its result: Claude Code says what it cost then (the
        // usage it says meanwhile has no cost).
        if kind == "usage_update"
            && update.contains_key("cost")
            && it.turn.as_ref().is_some_and(|t| t.own)
        {
            self.end_own_turn(&key);
            return;
        }
        if info_changed {
            return;
        }
        if it.turn.is_none() && agent_work(&kind) {
            // (A late word of a call of the last turn starts nothing.)
            let call = string(&update, "toolCallId");
            let earlier = kind == "tool_call_update"
                && it
                    .last
                    .as_ref()
                    .is_some_and(|l| l.tools.iter().any(|t| t.id == call));
            if earlier || !self.start_own_turn(&key) {
                return;
            }
        }
        let Some(it) = self.sessions.get_mut(&key) else {
            return;
        };
        let Some(turn) = &mut it.turn else { return };
        if turn.cancelled || !turn.prompting {
            return; // (a session's history replayed by session/load, or a cancelled turn's last words)
        }
        turn.heard = now;
        let state = &mut turn.state;
        let was = state.status.clone();
        let changed = state.apply(&update);
        if changed & TurnState::TEXT != 0 {
            self.events.push(ClientEvent::Progress {
                key: key.clone(),
                text: state.text.clone(),
                thoughts: state.thoughts.clone(),
            });
        }
        if changed & TurnState::STATUS != 0 && state.status != was {
            self.events.push(ClientEvent::Status {
                key: key.clone(),
                text: state.status.clone(),
            });
        }
        if changed & (TurnState::ACTIVITY | TurnState::STATUS) != 0 {
            self.events.push(ClientEvent::ActivityChanged { key });
        }
    }

    fn on_request(&mut self, id: &Value, method: &str, params: &Object) {
        let key = self.key_of(&string(params, "sessionId"));
        let known = self.sessions.contains_key(&key);
        if method.starts_with("fs/") || method.starts_with("terminal/") {
            let offered = if method.starts_with("fs/") {
                self.capabilities.files
            } else {
                self.capabilities.terminals
            };
            if !offered || !self.handler {
                self.conn.respond_error(
                    id,
                    METHOD_NOT_FOUND,
                    &format!("Method not found: {method}"),
                );
                return;
            }
            if key.is_empty() || !known {
                self.conn
                    .respond_error(id, INVALID_PARAMS, "Unknown session");
                return;
            }
            self.events.push(ClientEvent::Request {
                key,
                id: id.clone(),
                method: method.to_owned(),
                params: params.clone(),
            });
            return;
        }
        if method.starts_with('_') {
            // An extension method (a computer relaying the protocol asks the app).
            if self.extension_handler {
                self.events.push(ClientEvent::ExtensionRequest {
                    id: id.clone(),
                    method: method.to_owned(),
                    params: params.clone(),
                });
            } else {
                self.conn.respond_error(
                    id,
                    METHOD_NOT_FOUND,
                    &format!("Method not found: {method}"),
                );
            }
            return;
        }
        if method != "session/request_permission" {
            self.conn
                .respond_error(id, METHOD_NOT_FOUND, &format!("Method not found: {method}"));
            return;
        }
        let Some(turn) = self
            .sessions
            .get_mut(&key)
            .and_then(|s| s.turn.as_mut())
            .filter(|t| !t.cancelled)
        else {
            self.conn.respond(id, &cancelled_outcome());
            return;
        };
        if key.is_empty() {
            self.conn.respond(id, &cancelled_outcome());
            return;
        }
        let kinds: BTreeMap<String, String> = turn
            .state
            .tools
            .iter()
            .map(|t: &ToolCall| (t.id.clone(), t.kind.clone()))
            .collect();
        let Some(permission) = read_permission(params, &turn.state.titles, &kinds) else {
            self.conn.respond(id, &cancelled_outcome());
            return;
        };
        turn.questions.push((id.clone(), permission.clone()));
        if turn.questions.len() == 1 {
            self.events
                .push(ClientEvent::PermissionAsked { key, permission });
        }
    }

    // ---- what the client knows -------------------------------------------------------------

    /// After the handshake: the agent's name ("" before).
    pub fn agent_name(&self) -> &str {
        &self.agent_name
    }

    pub fn agent_version(&self) -> &str {
        &self.agent_version
    }

    /// Whether the agent takes pictures.
    pub fn takes_images(&self) -> bool {
        self.images
    }

    /// Whether the agent takes embedded text.
    pub fn takes_embedded(&self) -> bool {
        self.embedded
    }

    /// Whether the agent resumes or loads a session.
    pub fn resumes(&self) -> bool {
        self.resume || self.load
    }

    pub fn ready(&self) -> bool {
        self.phase == Phase::Ready
    }

    /// A session of `key` exists (its next turn sends [`TurnInput::prompt`]).
    pub fn has_session(&self, key: &str) -> bool {
        self.sessions.get(key).is_some_and(|s| !s.id.is_empty())
    }

    /// The id of the session of `key` ("" none).
    pub fn session_id(&self, key: &str) -> String {
        self.sessions
            .get(key)
            .map(|s| s.id.clone())
            .unwrap_or_default()
    }

    /// The conversation of a session ("" none).
    pub fn key_of(&self, session_id: &str) -> String {
        if session_id.is_empty() {
            return String::new();
        }
        self.sessions
            .iter()
            .find(|(_, s)| s.id == session_id)
            .map(|(k, _)| k.clone())
            .unwrap_or_default()
    }

    /// What the session of `key` keeps (empty: none).
    pub fn session(&self, key: &str) -> SessionInfo {
        self.sessions
            .get(key)
            .map(|s| s.info.clone())
            .unwrap_or_default()
    }

    /// What the turn of `key` did so far (`None`: none runs).
    pub fn turn(&self, key: &str) -> Option<&TurnState> {
        let t = self.sessions.get(key)?.turn.as_ref()?;
        if t.cancelled || t.open_only {
            None
        } else {
            Some(&t.state)
        }
    }

    /// What the last finished turn of `key` did (`None`: none).
    pub fn last_turn(&self, key: &str) -> Option<&TurnState> {
        self.sessions.get(key)?.last.as_ref()
    }
}
