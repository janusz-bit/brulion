//! `brulion-cli acp agent` (`src/cli/acpagent.{h,cpp}`): Brulion's built-in AI assistant exposed
//! as an Agent Client Protocol (ACP) stdio agent for Zed, JetBrains IDEs, and other ACP clients.
//!
//! Runs `asystent.wasm`'s `chat` command inside [`brulion_wasm_plugins::WasmEngine`] over a
//! notebook (`NotebookHost`), routes `brulion.ai` calls through [`brulion_ai::Client`], exposes
//! `brulion.status` as `tool_call` updates, model thoughts as `agent_thought_chunk` updates, and
//! note-write confirmations (`brulion.choose`) as `session/request_permission` requests.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fmt;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use brulion_acp::{
    Connection, Error as RpcError, INVALID_PARAMS, Incoming, LineSink, METHOD_NOT_FOUND,
    PROTOCOL_VERSION,
};
use brulion_ai::{
    Client as AiClient, Partial as AiPartial, Pending as AiPending, Reply as AiReply,
    Settings as AiSettings, request_from,
};
use brulion_chat::{Conversation, Flag, Message as ChatMessage, Role, first_sent, history};
use brulion_extensions::notebookhost::{NotebookHost, Options as NotebookHostOptions};
use brulion_extensions::{CallResult, QuestionLimits, Status, Variant, VariantExt, VariantMap};
use brulion_index::VaultIndex;
use brulion_qsettings::Settings as AppSettings;
use brulion_qt::{clean_path, dir_file_path, ends_with_ignoring_case, from_utf8, left};
use brulion_qtjson::{Object, Value};
use brulion_qurl::Url;
use brulion_tr::tr;
use brulion_util::strings::utf16_len;
use brulion_vault::Vault;
use brulion_wasm_plugins::{WasmEngine, WasmLimits, builtin_wasm_plugin};
use jiff::civil::DateTime;

use crate::host::{LogSink, StateFs};
use crate::oauth::random_bytes;

const ASSISTANT_EXT: &str = "asystent";
const CHAT_COMMAND: &str = "chat";
const TURN_FAILED: i32 = -32603;
const MAX_EMBEDDED_CHARS: usize = 30_000;
const MAX_KEY_FILE_BYTES: usize = 64 * 1024;

/// Marker written by Tauri's keychain helper in `shell-state.json` when the real API key lives
/// in the OS credential store; never sent as a bearer/API key.
pub const KEYCHAIN_SENTINEL: &str = "__brulion_keychain__";

/// Parses the Tauri desktop app's `shell-state.json` `"ai"` section (`PersistedAiConfig`) into
/// [`AiSettings`], returning `None` when the file is invalid JSON, has no `"ai"` object, or
/// leaves `provider` unset / `"none"`.
pub fn ai_settings_from_shell_state_json(bytes: &[u8]) -> Option<AiSettings> {
    let Value::Object(root) = brulion_qtjson::parse(bytes).ok()? else {
        return None;
    };
    let ai = root.value("ai").as_object()?;
    let provider = ai
        .value("provider")
        .to_qstring()
        .trim()
        .to_ascii_lowercase();
    let mut out = AiSettings::default();
    match provider.as_str() {
        "local" => {
            out.provider = "local".to_owned();
            let local_id = ai.value("localModelId").to_qstring().trim().to_owned();
            out.model = if local_id.is_empty() {
                ai.value("model").to_qstring().trim().to_owned()
            } else {
                local_id
            };
            Some(out)
        }
        "anthropic" | "openai" => {
            out.provider = provider;
            out.model = ai.value("model").to_qstring().trim().to_owned();
            out.base_url = ai
                .value("baseUrl")
                .to_qstring()
                .trim()
                .trim_end_matches('/')
                .to_owned();
            let raw_key = ai.value("apiKey").to_qstring().trim().to_owned();
            if !raw_key.is_empty() && raw_key != KEYCHAIN_SENTINEL {
                out.api_key = raw_key;
            }
            Some(out)
        }
        _ => None,
    }
}

/// Reads the AI model settings configured in the desktop app's `Brulion.ini` and
/// `<app_data_dir>/secrets/ai-key` (`aiSettingsOfApp` in `src/cli/acpagent.cpp`).
pub fn ai_settings_of_app(
    settings: &AppSettings,
    app_data_dir: &str,
    fs: &dyn StateFs,
) -> AiSettings {
    let val = |key: &str| {
        settings
            .value(key)
            .map(brulion_qsettings::Value::to_qstring)
            .unwrap_or_default()
    };
    let mut out = AiSettings::default();
    let provider = val("ai/provider");
    out.provider = if provider == "openai" || provider == "local" {
        provider
    } else {
        "anthropic".to_owned()
    };
    if out.provider == "local" {
        out.model = val("ai/localModel");
        return out;
    }
    out.model = val("ai/model").trim().to_owned();
    out.base_url = val("ai/baseUrl").trim().to_owned();
    if !app_data_dir.is_empty() {
        let key_path = dir_file_path(app_data_dir, "secrets/ai-key");
        if let Ok(bytes) = fs.read(&key_path) {
            let slice = &bytes[..bytes.len().min(MAX_KEY_FILE_BYTES)];
            out.api_key = from_utf8(slice).trim().to_owned();
        }
    }
    out
}

/// Returns a human-readable explanation of why `settings` cannot be queried from `brulion-cli`
/// (empty string when usable).
pub fn ai_problem_for_cli(settings: &AiSettings) -> String {
    if settings.provider == "local" {
        return tr!(
            "brulion::cli",
            "The model on this device runs only in the Brulion app: for brulion-cli choose Claude or an OpenAI-compatible API in Brulion → Settings → AI"
        );
    }
    if settings.usable() {
        return String::new();
    }
    if settings.provider == "openai" {
        return tr!(
            "brulion::cli",
            "Brulion's AI names no model: set it in Brulion → Settings → AI"
        );
    }
    tr!(
        "brulion::cli",
        "Brulion's AI has no API key: set it in Brulion → Settings → AI"
    )
}

/// Options configuring [`AcpAgent`] (`AcpAgentOptions` in `src/cli/acpagent.h`).
#[derive(Clone)]
pub struct AcpAgentOptions {
    pub ai: AiSettings,
    /// Empty when the model can be queried; otherwise every prompt fails with this message.
    pub ai_problem: String,
    /// Assistant language (`"pl"` | `"en"`).
    pub language: String,
    /// Local wall-clock time provider for `brulion.today` / `brulion.now`.
    pub now: Option<Rc<dyn Fn() -> DateTime>>,
    /// `agentInfo.version`.
    pub version: String,
    /// WASM plugin VM limits.
    pub limits: WasmLimits,
    /// Conversation history character budget (`chat::first_sent`).
    pub history_budget: i64,
}

impl Default for AcpAgentOptions {
    fn default() -> Self {
        Self {
            ai: AiSettings::default(),
            ai_problem: String::new(),
            language: "en".to_owned(),
            now: None,
            version: String::new(),
            limits: WasmLimits::default(),
            history_budget: 120_000,
        }
    }
}

impl fmt::Debug for AcpAgentOptions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AcpAgentOptions")
            .field("ai", &self.ai)
            .field("ai_problem", &self.ai_problem)
            .field("language", &self.language)
            .field("version", &self.version)
            .field("limits", &self.limits)
            .field("history_budget", &self.history_budget)
            .finish()
    }
}

/// Shared notebook handle passed into [`AcpAgent`] when a notebook could be opened.
#[derive(Clone)]
pub struct AgentNotebook {
    pub vault: Rc<RefCell<Vault>>,
    pub index: Rc<RefCell<VaultIndex>>,
    pub root: String,
}

impl fmt::Debug for AgentNotebook {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AgentNotebook")
            .field("root", &self.root)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Clone)]
struct PermissionTag {
    session: String,
    serial: u64,
    tool_call: String,
    options: Vec<String>,
}

#[derive(Debug)]
struct Turn {
    prompt_id: Value,
    serial: u64,
    call: i64,
    ai: Option<AiPending>,
    status_id: String,
    status: String,
    request_thoughts: String,
    new_request: bool,
    any_thoughts: bool,
}

#[derive(Debug)]
struct Session {
    conversation: Conversation,
    turn: Option<Turn>,
}

#[derive(Debug)]
struct QueuedAiReply {
    session: String,
    serial: u64,
    reply: VariantMap,
    thoughts: String,
}

#[derive(Debug)]
struct QueuedPartial {
    session: String,
    serial: u64,
    thoughts: String,
}

fn text_content(text: &str) -> Object {
    let mut o = Object::new();
    o.insert("type", "text");
    o.insert("text", text);
    o
}

fn new_session_id() -> String {
    let b = random_bytes(16);
    format!(
        "brulion-{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        b[0],
        b[1],
        b[2],
        b[3],
        b[4],
        b[5],
        (b[6] & 0x0f) | 0x40,
        b[7],
        (b[8] & 0x3f) | 0x80,
        b[9],
        b[10],
        b[11],
        b[12],
        b[13],
        b[14],
        b[15]
    )
}

/// Brulion's built-in AI assistant running as a pure R7 ACP agent (`AcpAgent` in
/// `src/cli/acpagent.{h,cpp}`).
pub struct AcpAgent {
    notebook: Option<AgentNotebook>,
    notebook_problem: String,
    options: AcpAgentOptions,
    connection: Connection<PermissionTag>,
    ai: AiClient,
    engine: Option<WasmEngine>,
    sessions: BTreeMap<String, Session>,
    serial: u64,
    tool_calls: u64,
    initialized: bool,
    log: Option<LogSink>,
    pending_status: Rc<RefCell<Vec<String>>>,
    pending_logs: Rc<RefCell<Vec<String>>>,
    pending_replies: Rc<RefCell<Vec<QueuedAiReply>>>,
    pending_partials: Arc<Mutex<Vec<QueuedPartial>>>,
}

impl fmt::Debug for AcpAgent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AcpAgent")
            .field("has_notebook", &self.notebook.is_some())
            .field("initialized", &self.initialized)
            .field("sessions", &self.sessions.len())
            .finish_non_exhaustive()
    }
}

impl Drop for AcpAgent {
    fn drop(&mut self) {
        self.closed();
        self.engine = None;
    }
}

impl AcpAgent {
    pub fn new(
        notebook: Option<AgentNotebook>,
        notebook_problem: impl Into<String>,
        options: AcpAgentOptions,
        ai: AiClient,
        send: LineSink,
    ) -> Self {
        let mut connection = Connection::new(send);
        connection.serve_requests = true;
        Self {
            notebook,
            notebook_problem: notebook_problem.into(),
            options,
            connection,
            ai,
            engine: None,
            sessions: BTreeMap::new(),
            serial: 0,
            tool_calls: 0,
            initialized: false,
            log: None,
            pending_status: Rc::new(RefCell::new(Vec::new())),
            pending_logs: Rc::new(RefCell::new(Vec::new())),
            pending_replies: Rc::new(RefCell::new(Vec::new())),
            pending_partials: Arc::new(Mutex::new(Vec::new())),
        }
    }

    pub fn set_log(&mut self, sink: LogSink) {
        self.log = Some(sink);
    }

    pub fn is_initialized(&self) -> bool {
        self.initialized
    }

    /// Active session identifiers.
    pub fn sessions(&self) -> Vec<String> {
        self.sessions.keys().cloned().collect()
    }

    /// Whether a turn is currently running in `session`.
    pub fn running(&self, session: &str) -> bool {
        self.sessions.get(session).is_some_and(|s| s.turn.is_some())
    }

    /// Feeds raw newline-delimited JSON-RPC bytes from the editor.
    pub fn received(&mut self, bytes: &[u8]) {
        let incoming = self.connection.receive(bytes);
        for item in incoming {
            match item {
                Incoming::Request { id, method, params } => {
                    self.on_request(&id, &method, &params);
                }
                Incoming::Notification { method, params } => {
                    self.on_notification(&method, &params);
                }
                Incoming::Answer { tag, result, error } => {
                    self.permission_answered(&tag, &result, &error);
                }
                Incoming::Malformed(why) => {
                    self.say(&format!("a line from the editor that is no message: {why}"));
                }
            }
        }
        self.poll();
    }

    /// Drains asynchronous AI streaming partials, completed AI replies, and extension logs.
    pub fn poll(&mut self) {
        loop {
            let logs: Vec<String> = self.pending_logs.borrow_mut().drain(..).collect();
            for line in logs {
                self.say(&line);
            }

            let partials: Vec<QueuedPartial> = {
                let mut guard = self
                    .pending_partials
                    .lock()
                    .unwrap_or_else(|e| e.into_inner());
                guard.drain(..).collect()
            };
            let had_partials = !partials.is_empty();
            for p in partials {
                self.ai_partial(&p.session, p.serial, &p.thoughts);
            }

            let replies: Vec<QueuedAiReply> = self.pending_replies.borrow_mut().drain(..).collect();
            let had_replies = !replies.is_empty();
            for r in replies {
                self.ai_answered(&r.session, r.serial, &r.reply, &r.thoughts);
            }

            if !had_partials && !had_replies && self.pending_logs.borrow().is_empty() {
                break;
            }
        }
    }

    /// Reports that the editor closed standard input: stops every active turn and closes the
    /// JSON-RPC connection.
    pub fn closed(&mut self) {
        let sids: Vec<String> = self.sessions.keys().cloned().collect();
        for sid in sids {
            let Some(turn) = self.sessions.get_mut(&sid).and_then(|s| s.turn.take()) else {
                continue;
            };
            if let Some(ai) = turn.ai {
                ai.stop();
            }
            if turn.call != 0
                && let Some(engine) = &self.engine
                && engine.waiting_calls().contains(&turn.call)
            {
                engine.cancel_call(turn.call);
            }
        }
        let _ = self.connection.close("the editor is gone");
    }

    /// Converts ACP prompt content blocks into the user message text sent to the assistant.
    pub fn prompt_text(&self, blocks: &[Value]) -> String {
        let root = self
            .notebook
            .as_ref()
            .map(|nb| clean_path(&nb.root))
            .unwrap_or_default();

        let link_to = |uri: &str, name: &str| -> String {
            let url = Url::new(uri);
            if url.is_local_file() && !root.is_empty() {
                let path = clean_path(&url.to_local_file());
                let prefix = format!("{root}/");
                if path.starts_with(&prefix) && ends_with_ignoring_case(&path, ".md") {
                    let page = &path[prefix.len()..path.len() - 3];
                    return format!("[[{page}]]");
                }
            }
            if name.is_empty() {
                uri.to_owned()
            } else {
                format!("[{name}]({uri})")
            }
        };

        let mut text = String::new();
        let mut embedded: Vec<String> = Vec::new();
        for v in blocks {
            let Some(b) = v.as_object() else {
                continue;
            };
            match b.value("type").as_str().unwrap_or("") {
                "text" => {
                    text.push_str(&b.value("text").to_qstring());
                }
                "resource_link" => {
                    let uri = b.value("uri").to_qstring();
                    let name = b.value("name").to_qstring();
                    text.push_str(&link_to(&uri, &name));
                }
                "resource" => {
                    let r = b.value("resource").to_object();
                    let mut content = r.value("text").to_qstring();
                    if content.is_empty() {
                        continue;
                    }
                    if utf16_len(&content) > MAX_EMBEDDED_CHARS {
                        content = format!("{}\n…", left(&content, MAX_EMBEDDED_CHARS));
                    }
                    let uri = r.value("uri").to_qstring();
                    let path_decoded = Url::new(&uri).path_decoded();
                    let file_name = path_decoded.rsplit('/').next().unwrap_or(&path_decoded);
                    embedded.push(format!(
                        "{}:\n\n```\n{content}\n```",
                        link_to(&uri, file_name)
                    ));
                }
                _ => {}
            }
        }
        let mut out = text.trim().to_owned();
        if !embedded.is_empty() {
            if !out.is_empty() {
                out.push_str("\n\n");
            }
            out.push_str(&embedded.join("\n\n"));
        }
        out
    }

    fn say(&mut self, line: &str) {
        if let Some(sink) = &mut self.log {
            sink(line);
        }
    }

    fn on_request(&mut self, id: &Value, method: &str, params: &Object) {
        match method {
            "initialize" => self.initialize(id),
            "session/new" => self.new_session(id),
            "session/prompt" => self.prompt(id, params),
            "authenticate" => self.connection.respond_error(
                id,
                INVALID_PARAMS,
                "Brulion's assistant needs no sign-in",
            ),
            _ => self.connection.respond_error(
                id,
                METHOD_NOT_FOUND,
                &format!("Method not found: {method}"),
            ),
        }
    }

    fn on_notification(&mut self, method: &str, params: &Object) {
        if method == "session/cancel" {
            let sid = params.value("sessionId").to_qstring();
            self.cancel(&sid);
        }
    }

    fn initialize(&mut self, id: &Value) {
        self.initialized = true;
        let mut prompt_caps = Object::new();
        prompt_caps.insert("image", false);
        prompt_caps.insert("audio", false);
        prompt_caps.insert("embeddedContext", true);

        let mut mcp_caps = Object::new();
        mcp_caps.insert("http", false);
        mcp_caps.insert("sse", false);

        let mut capabilities = Object::new();
        capabilities.insert("loadSession", false);
        capabilities.insert("promptCapabilities", prompt_caps);
        capabilities.insert("mcpCapabilities", mcp_caps);

        let mut agent_info = Object::new();
        agent_info.insert("name", "brulion");
        agent_info.insert("title", "Brulion");
        agent_info.insert("version", self.options.version.as_str());

        let mut result = Object::new();
        result.insert("protocolVersion", i64::from(PROTOCOL_VERSION));
        result.insert("agentCapabilities", capabilities);
        result.insert("authMethods", Value::Array(Vec::new()));
        result.insert("agentInfo", agent_info);

        self.connection.respond(id, &Value::Object(result));
    }

    fn ensure_engine(&mut self) -> Result<(), String> {
        if self.engine.is_some() {
            return Ok(());
        }
        let Some(nb) = &self.notebook else {
            return Err(self.notebook_problem.clone());
        };
        let host_opts = NotebookHostOptions {
            now: self.options.now.clone(),
            language: self.options.language.clone(),
            ui_language: self.options.language.clone(),
            update_index: true,
            ..NotebookHostOptions::default()
        };
        let mut host = NotebookHost::new(nb.vault.clone(), nb.index.clone(), host_opts);
        let status_queue = self.pending_status.clone();
        host.on_status = Some(Box::new(move |_ext, text| {
            status_queue.borrow_mut().push(text.to_owned());
        }));
        let log_queue = self.pending_logs.clone();
        host.on_log = Some(Box::new(move |ext, text| {
            log_queue.borrow_mut().push(format!("{ext}: {text}"));
        }));

        let Some(plugin) = builtin_wasm_plugin(ASSISTANT_EXT) else {
            return Err(tr!(
                "brulion::cli",
                "The AI assistant does not load: %1",
                "built-in asystent.wasm is not available in this build"
            ));
        };
        let engine = WasmEngine::new();
        if let Err(start_error) = engine.start(Rc::new(RefCell::new(host)), self.options.limits) {
            return Err(tr!(
                "brulion::cli",
                "The WASM engine did not start: %1",
                &start_error
            ));
        }
        let loaded = engine.load(&plugin);
        if !loaded.ok() {
            return Err(tr!(
                "brulion::cli",
                "The AI assistant does not load: %1",
                &loaded.error
            ));
        }
        self.engine = Some(engine);
        Ok(())
    }

    fn new_session(&mut self, id: &Value) {
        if let Err(error) = self.ensure_engine() {
            self.connection.respond_error(id, TURN_FAILED, &error);
            return;
        }
        let sid = new_session_id();
        self.sessions.insert(
            sid.clone(),
            Session {
                conversation: Conversation::default(),
                turn: None,
            },
        );
        self.say(&format!("session {sid}"));
        let mut result = Object::new();
        result.insert("sessionId", sid.as_str());
        self.connection.respond(id, &Value::Object(result));
    }

    fn prompt(&mut self, id: &Value, params: &Object) {
        let sid = params.value("sessionId").to_qstring();
        if !self.sessions.contains_key(&sid) {
            self.connection
                .respond_error(id, INVALID_PARAMS, &format!("Unknown session: {sid}"));
            return;
        }
        if self.sessions.get(&sid).is_some_and(|s| s.turn.is_some()) {
            self.connection.respond_error(
                id,
                INVALID_PARAMS,
                "A turn runs in this session already",
            );
            return;
        }
        if !self.options.ai_problem.is_empty() {
            let problem = self.options.ai_problem.clone();
            self.say(&format!("a prompt without a model: {problem}"));
            self.connection.respond_error(id, TURN_FAILED, &problem);
            return;
        }
        let blocks = params.value("prompt").to_array();
        let text = self.prompt_text(&blocks);
        if text.is_empty() {
            let msg = tr!("brulion::cli", "The message has no text");
            self.connection.respond_error(id, INVALID_PARAMS, &msg);
            return;
        }

        let (from, history_list) = {
            let session = self.sessions.get_mut(&sid).expect("checked");
            session.conversation.messages.push(ChatMessage {
                role: Role::User,
                text,
                line: 0,
                end_line: 0,
                time: None,
                pictures: Vec::new(),
                flag: Flag::None,
                from: String::new(),
            });
            let from = first_sent(&session.conversation, self.options.history_budget);
            let hist: Vec<Variant> = history(&session.conversation, from, false)
                .into_iter()
                .map(|m| {
                    let mut map = VariantMap::new();
                    map.insert("role".to_owned(), Variant::String(m.role.to_owned()));
                    map.insert("content".to_owned(), Variant::String(m.content));
                    Variant::Map(map)
                })
                .collect();
            self.serial += 1;
            session.turn = Some(Turn {
                prompt_id: id.clone(),
                serial: self.serial,
                call: 0,
                ai: None,
                status_id: String::new(),
                status: String::new(),
                request_thoughts: String::new(),
                new_request: false,
                any_thoughts: false,
            });
            (from, hist)
        };

        let mut ctx = VariantMap::new();
        ctx.insert("page".to_owned(), Variant::String(String::new()));
        ctx.insert("selection".to_owned(), Variant::String(String::new()));
        ctx.insert("messages".to_owned(), Variant::List(history_list));
        ctx.insert("conversation".to_owned(), Variant::String(String::new()));
        ctx.insert("omitted".to_owned(), Variant::Int(from as i64));

        let result = self
            .engine
            .as_ref()
            .expect("engine initialized at session/new")
            .run_command(ASSISTANT_EXT, CHAT_COMMAND, &ctx);
        self.drain_step_side_effects(&sid);
        self.handle(&sid, result);
    }

    fn cancel(&mut self, session: &str) {
        let Some(turn) = self.sessions.get_mut(session).and_then(|s| s.turn.take()) else {
            return;
        };
        let mut turn = turn;
        self.close_status(session, &mut turn, "failed");
        if let Some(ai) = turn.ai {
            ai.stop();
        }
        if turn.call != 0
            && let Some(engine) = &self.engine
            && engine.waiting_calls().contains(&turn.call)
        {
            engine.cancel_call(turn.call);
        }
        self.say(&format!("session {session}: the turn is cancelled"));
        let mut result = Object::new();
        result.insert("stopReason", "cancelled");
        self.connection
            .respond(&turn.prompt_id, &Value::Object(result));
    }

    fn drain_step_side_effects(&mut self, session: &str) {
        let statuses: Vec<String> = self.pending_status.borrow_mut().drain(..).collect();
        for text in statuses {
            self.show_status(session, &text);
        }
        let logs: Vec<String> = self.pending_logs.borrow_mut().drain(..).collect();
        for line in logs {
            self.say(&line);
        }
    }

    fn resume_step(&mut self, session: &str, call: i64, answer: &Variant) {
        let Some(result) = self
            .engine
            .as_ref()
            .map(|engine| engine.resume_call(call, answer))
        else {
            return;
        };
        self.drain_step_side_effects(session);
        self.handle(session, result);
    }

    fn handle(&mut self, session: &str, r: CallResult) {
        let has_turn = self.sessions.get(session).is_some_and(|s| s.turn.is_some());
        if !has_turn {
            if r.status == Status::Suspended
                && let Some(engine) = &self.engine
            {
                engine.cancel_call(r.call);
            }
            return;
        }
        if r.status != Status::Suspended {
            self.finish(session, r);
            return;
        }
        if let Some(turn) = self.sessions.get_mut(session).and_then(|s| s.turn.as_mut()) {
            turn.call = r.call;
        }
        let question = r.value.to_map();
        let kind = question
            .get("kind")
            .map(Variant::to_qstring)
            .unwrap_or_default();
        match kind.as_str() {
            "ai" => {
                let req = question
                    .get("request")
                    .map(VariantExt::to_map)
                    .unwrap_or_default();
                self.ask_ai(session, &req);
            }
            "choose" => {
                self.ask_permission(session, &question);
            }
            _ => {
                self.resume_step(session, r.call, &Variant::Null);
            }
        }
    }

    fn ask_ai(&mut self, session: &str, request: &VariantMap) {
        let Some(serial) = self
            .sessions
            .get(session)
            .and_then(|s| s.turn.as_ref())
            .map(|t| t.serial)
        else {
            return;
        };
        let req = match request_from(request, None) {
            Ok(r) => r,
            Err(error) => {
                let mut err_map = VariantMap::new();
                err_map.insert("error".to_owned(), Variant::String(error));
                self.pending_replies.borrow_mut().push(QueuedAiReply {
                    session: session.to_owned(),
                    serial,
                    reply: err_map,
                    thoughts: String::new(),
                });
                return;
            }
        };

        let replies_queue = self.pending_replies.clone();
        let sid_done = session.to_owned();
        let done = Box::new(move |reply: &AiReply| {
            replies_queue.borrow_mut().push(QueuedAiReply {
                session: sid_done.clone(),
                serial,
                reply: reply.to_variant(),
                thoughts: reply.thoughts.clone(),
            });
        });

        let partials_queue = self.pending_partials.clone();
        let sid_partial = session.to_owned();
        let partial = Arc::new(move |p: &AiPartial| {
            if let Ok(mut guard) = partials_queue.lock() {
                guard.push(QueuedPartial {
                    session: sid_partial.clone(),
                    serial,
                    thoughts: p.thoughts.clone(),
                });
            }
        });

        let pending = self.ai.send(&self.options.ai, &req, done, Some(partial));
        if let Some(turn) = self.sessions.get_mut(session).and_then(|s| s.turn.as_mut())
            && turn.serial == serial
        {
            turn.new_request = true;
            turn.request_thoughts.clear();
            turn.ai = Some(pending);
        }
    }

    fn ai_partial(&mut self, session: &str, serial: u64, thought_text: &str) {
        let delta = {
            let Some(turn) = self
                .sessions
                .get_mut(session)
                .and_then(|s| s.turn.as_mut())
                .filter(|t| t.serial == serial)
            else {
                return;
            };
            compute_thought_delta(turn, thought_text)
        };
        if let Some(delta) = delta {
            let mut u = Object::new();
            u.insert("sessionUpdate", "agent_thought_chunk");
            u.insert("content", text_content(&delta));
            self.update(session, u);
        }
    }

    fn ai_answered(&mut self, session: &str, serial: u64, reply: &VariantMap, thought_text: &str) {
        let (call, delta) = {
            let Some(turn) = self
                .sessions
                .get_mut(session)
                .and_then(|s| s.turn.as_mut())
                .filter(|t| t.serial == serial)
            else {
                return;
            };
            turn.ai = None;
            let delta = compute_thought_delta(turn, thought_text);
            (turn.call, delta)
        };
        if let Some(delta) = delta {
            let mut u = Object::new();
            u.insert("sessionUpdate", "agent_thought_chunk");
            u.insert("content", text_content(&delta));
            self.update(session, u);
        }
        if reply.contains_key("error") {
            self.say(&format!(
                "session {session}: the model answered with an error"
            ));
        }
        self.resume_step(session, call, &Variant::Map(reply.clone()));
    }

    fn ask_permission(&mut self, session: &str, question: &VariantMap) {
        let (call_id, serial, old_status_id) = {
            let Some(turn) = self.sessions.get_mut(session).and_then(|s| s.turn.as_mut()) else {
                return;
            };
            let old = std::mem::take(&mut turn.status_id);
            turn.status.clear();
            (turn.call, turn.serial, old)
        };
        if !old_status_id.is_empty() {
            let mut u = Object::new();
            u.insert("sessionUpdate", "tool_call_update");
            u.insert("toolCallId", old_status_id.as_str());
            u.insert("status", "completed");
            self.update(session, u);
        }

        let prompt = question
            .get("prompt")
            .map(Variant::to_qstring)
            .unwrap_or_default();
        let options: Vec<String> = question
            .get("options")
            .map(VariantExt::to_list)
            .unwrap_or_default()
            .into_iter()
            .map(|v| v.to_qstring())
            .collect();
        if options.is_empty() {
            self.resume_step(session, call_id, &Variant::Null);
            return;
        }

        let (title_raw, details) = match prompt.find('\n') {
            Some(pos) => (prompt[..pos].trim(), prompt[pos + 1..].trim()),
            None => (prompt.trim(), ""),
        };
        let title = left(title_raw, QuestionLimits::TITLE);
        self.tool_calls += 1;
        let tool_id = format!("brulion-{}", self.tool_calls);

        let mut call_obj = Object::new();
        call_obj.insert("toolCallId", tool_id.as_str());
        call_obj.insert("title", title);
        call_obj.insert("kind", "edit");
        call_obj.insert("status", "pending");
        if !details.is_empty() {
            let mut content_item = Object::new();
            content_item.insert("type", "content");
            content_item.insert("content", text_content(details));
            call_obj.insert("content", Value::Array(vec![Value::Object(content_item)]));
        }
        let mut shown = call_obj.clone();
        shown.insert("sessionUpdate", "tool_call");
        self.update(session, shown);

        let offered: Vec<Value> = options
            .iter()
            .enumerate()
            .map(|(i, name)| {
                let kind = if i == 0 {
                    "allow_once"
                } else if i == options.len() - 1 && options.len() > 1 {
                    "reject_once"
                } else {
                    "allow_always"
                };
                let mut opt = Object::new();
                opt.insert("optionId", format!("option-{i}"));
                opt.insert("name", name.as_str());
                opt.insert("kind", kind);
                Value::Object(opt)
            })
            .collect();

        let mut req_params = Object::new();
        req_params.insert("sessionId", session);
        req_params.insert("toolCall", call_obj);
        req_params.insert("options", Value::Array(offered));

        self.connection.request(
            "session/request_permission",
            &req_params,
            PermissionTag {
                session: session.to_owned(),
                serial,
                tool_call: tool_id,
                options,
            },
        );
    }

    fn permission_answered(&mut self, tag: &PermissionTag, result: &Value, error: &RpcError) {
        let Some(call_id) = self
            .sessions
            .get(&tag.session)
            .and_then(|s| s.turn.as_ref())
            .filter(|t| t.serial == tag.serial)
            .map(|t| t.call)
        else {
            return;
        };

        let mut answer = Variant::Null;
        let mut allowed = false;
        let outcome = result.to_object().value("outcome").to_object();
        if error.code == 0 && outcome.value("outcome").as_str() == Some("selected") {
            let opt_id = outcome.value("optionId").to_qstring();
            if let Some(rest) = opt_id.strip_prefix("option-")
                && let Ok(i) = rest.parse::<usize>()
                && let Some(chosen) = tag.options.get(i)
            {
                answer = Variant::String(chosen.clone());
                allowed = i + 1 < tag.options.len() || tag.options.len() == 1;
            }
        }

        let mut u = Object::new();
        u.insert("sessionUpdate", "tool_call_update");
        u.insert("toolCallId", tag.tool_call.as_str());
        u.insert("status", if allowed { "completed" } else { "failed" });
        self.update(&tag.session, u);

        self.resume_step(&tag.session, call_id, &answer);
    }

    fn show_status(&mut self, session: &str, text: &str) {
        let Some(action) = self
            .sessions
            .get_mut(session)
            .and_then(|s| s.turn.as_mut())
            .and_then(|t| {
                if text == t.status {
                    return None;
                }
                let prev = std::mem::take(&mut t.status_id);
                t.status.clear();
                if text.is_empty() {
                    return Some((prev, None));
                }
                self.tool_calls += 1;
                let next_id = format!("brulion-{}", self.tool_calls);
                t.status_id = next_id.clone();
                t.status = text.to_owned();
                Some((prev, Some(next_id)))
            })
        else {
            return;
        };

        let (prev_id, next_id) = action;
        if !prev_id.is_empty() {
            let mut u = Object::new();
            u.insert("sessionUpdate", "tool_call_update");
            u.insert("toolCallId", prev_id.as_str());
            u.insert("status", "completed");
            self.update(session, u);
        }
        if let Some(next_id) = next_id {
            let mut u = Object::new();
            u.insert("sessionUpdate", "tool_call");
            u.insert("toolCallId", next_id.as_str());
            u.insert("title", left(text, QuestionLimits::TITLE));
            u.insert("kind", "read");
            u.insert("status", "in_progress");
            self.update(session, u);
        }
    }

    fn close_status(&mut self, session: &str, turn: &mut Turn, state: &str) {
        if turn.status_id.is_empty() {
            return;
        }
        let id = std::mem::take(&mut turn.status_id);
        turn.status.clear();
        let mut u = Object::new();
        u.insert("sessionUpdate", "tool_call_update");
        u.insert("toolCallId", id.as_str());
        u.insert("status", state);
        self.update(session, u);
    }

    fn finish(&mut self, session: &str, r: CallResult) {
        let Some(mut turn) = self.sessions.get_mut(session).and_then(|s| s.turn.take()) else {
            return;
        };
        self.close_status(
            session,
            &mut turn,
            if r.ok() { "completed" } else { "failed" },
        );
        let text = match &r.value {
            Variant::String(s) if r.ok() => s.trim().to_owned(),
            _ => String::new(),
        };
        if !text.is_empty() {
            let mut u = Object::new();
            u.insert("sessionUpdate", "agent_message_chunk");
            u.insert("content", text_content(&text));
            self.update(session, u);
            if let Some(s) = self.sessions.get_mut(session) {
                s.conversation.messages.push(ChatMessage {
                    role: Role::Assistant,
                    text,
                    line: 0,
                    end_line: 0,
                    time: None,
                    pictures: Vec::new(),
                    flag: Flag::None,
                    from: String::new(),
                });
            }
            self.say(&format!("session {session}: answered"));
            let mut res = Object::new();
            res.insert("stopReason", "end_turn");
            self.connection
                .respond(&turn.prompt_id, &Value::Object(res));
            return;
        }

        let first = r.error.split('\n').next().unwrap_or("");
        let why = match r.status {
            Status::Ok => tr!("brulion::cli", "The AI assistant gave no answer."),
            Status::Timeout => tr!(
                "brulion::cli",
                "The AI assistant took too long and was stopped."
            ),
            Status::OutOfMemory => tr!(
                "brulion::cli",
                "The AI assistant needed too much memory and was stopped."
            ),
            _ => {
                if let Some(at) = first.find("brulion.ai: ") {
                    let detail = &first[at + "brulion.ai: ".len()..];
                    tr!("brulion::cli", "AI: %1", detail)
                } else {
                    tr!("brulion::cli", "The AI assistant failed: %1", first)
                }
            }
        };
        self.say(&format!("session {session}: the turn failed: {first}"));
        self.connection
            .respond_error(&turn.prompt_id, TURN_FAILED, &why);
    }

    fn update(&mut self, session: &str, update: Object) {
        let mut params = Object::new();
        params.insert("sessionId", session);
        params.insert("update", update);
        self.connection.notify("session/update", &params);
    }
}

fn compute_thought_delta(turn: &mut Turn, text: &str) -> Option<String> {
    if text.is_empty() || !text.starts_with(&turn.request_thoughts) {
        return None;
    }
    let rest = &text[turn.request_thoughts.len()..];
    if rest.is_empty() {
        return None;
    }
    let mut delta = rest.to_owned();
    if turn.new_request && turn.any_thoughts {
        delta.insert_str(0, "\n\n");
    }
    turn.new_request = false;
    turn.any_thoughts = true;
    turn.request_thoughts = text.to_owned();
    Some(delta)
}
