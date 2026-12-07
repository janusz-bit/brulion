//! Deterministic, in-memory test doubles for `brulion-app-chats`.
//!
//! Models `tests/app/shell/fakeacpagent.cpp` completely in memory over JSON-RPC 2.0 lines —
//! zero OS processes, zero disk I/O, zero sleeps.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

use brulion_acp::{AppAnswer, DeviceKind, McpServer, PROTOCOL_VERSION};
use brulion_ai::{Request as AiRequest, Settings as AiSettings};
use brulion_chat::HistoryMessage;
use brulion_dates::Now;
use brulion_host::testing::FixedClock;
use brulion_host::{Clock, Http};
use brulion_markdown::is_encrypted_note_path;
use brulion_qt::clean_path;
use brulion_qtjson::{JsonFormat, Object, Value, parse as parse_json, to_json};
use brulion_secretdrop::SecretFs;
use brulion_util::paths::{basename, is_markdown, normalize, page_title};
use jiff::civil::{Date, DateTime};
use jiff::tz::TimeZone;

use crate::host::{
    AgentHost, AiCompletionHost, ChatNotification, CodeProjectHost, ExtensionHost, NotebookHost,
    NotificationHost, PageSummary, PartnerInfo, ProjectInfo, TerminalOutput, WorktreeCreated,
};

/// In-memory [`SecretFs`] for testing [`crate::secrets::ChatSecrets`].
#[derive(Debug, Default)]
pub struct FakeSecretFs {
    pub dirs: HashSet<String>,
    pub symlinks: HashSet<String>,
    pub files: BTreeMap<String, Vec<u8>>,
    pub locks: HashSet<String>,
    pub fail_writes: bool,
    pub fail_private: bool,
}

impl FakeSecretFs {
    pub fn new() -> Self {
        Self::default()
    }
}

impl SecretFs for FakeSecretFs {
    fn exists(&self, path: &str) -> bool {
        let p = clean_path(path);
        self.files.contains_key(&p) || self.dirs.contains(&p) || self.locks.contains(&p)
    }

    fn is_dir(&self, path: &str) -> bool {
        self.dirs.contains(&clean_path(path))
    }

    fn is_symlink(&self, path: &str) -> bool {
        self.symlinks.contains(&clean_path(path))
    }

    fn make_path(&mut self, path: &str) -> bool {
        self.dirs.insert(clean_path(path));
        true
    }

    fn make_dir(&mut self, path: &str) -> bool {
        self.dirs.insert(clean_path(path));
        true
    }

    fn make_private(&mut self, _path: &str) -> bool {
        !self.fail_private
    }

    fn write_new_private_file(&mut self, path: &str, bytes: &[u8]) -> Result<bool, String> {
        if self.fail_writes {
            return Err("disk full".to_owned());
        }
        let p = clean_path(path);
        if self.files.contains_key(&p) {
            return Err("already exists".to_owned());
        }
        self.files.insert(p, bytes.to_vec());
        Ok(true)
    }

    fn remove_file(&mut self, path: &str) -> bool {
        let p = clean_path(path);
        self.files.remove(&p).is_some() || self.locks.remove(&p)
    }

    fn remove_recursively(&mut self, path: &str) -> bool {
        let p = clean_path(path);
        let prefix = format!("{p}/");
        self.files.retain(|k, _| k != &p && !k.starts_with(&prefix));
        self.dirs.retain(|k| k != &p && !k.starts_with(&prefix));
        true
    }

    fn try_lock(&mut self, path: &str) -> bool {
        self.locks.insert(clean_path(path))
    }

    fn unlock(&mut self, path: &str) {
        self.locks.remove(&clean_path(path));
    }

    fn run_folders(&self, base: &str) -> Vec<String> {
        let prefix = format!("{}/", clean_path(base).trim_end_matches('/'));
        self.dirs
            .iter()
            .filter_map(|d| d.strip_prefix(&prefix))
            .filter(|name| !name.contains('/') && name.starts_with("run-"))
            .map(str::to_owned)
            .collect()
    }

    fn run_locks(&self, base: &str) -> Vec<String> {
        let prefix = format!("{}/", clean_path(base).trim_end_matches('/'));
        self.locks
            .iter()
            .filter_map(|l| l.strip_prefix(&prefix))
            .filter(|name| {
                !name.contains('/') && name.starts_with("run-") && name.ends_with(".lock")
            })
            .map(str::to_owned)
            .collect()
    }
}

/// Configurable scripted behavior for [`FakeAcpAgent`] (modeled on `fakeacpagent.cpp`).
#[derive(Debug, Clone)]
pub struct FakeAcpBehavior {
    /// Agent name reported in `initialize`.
    pub agent_name: String,
    /// Agent version reported in `initialize`.
    pub agent_version: String,
    /// Protocol version reported in `initialize` (default: [`PROTOCOL_VERSION`]).
    pub protocol_version: i32,
    /// Reply text sent for `session/prompt` (when `None`, echoes `"Echo: <prompt>"`).
    pub reply: Option<String>,
    /// Optional thought chunks emitted before the answer.
    pub thoughts: String,
    /// Whether the agent requires authentication before creating a session.
    pub require_auth: bool,
    /// Whether the agent asks for permission before answering (`(title, kind, plan)`).
    pub ask_permission: Option<(String, String, String)>,
    /// Optional tool calls emitted during a prompt (`(id, title, kind, status, output)`).
    pub tool_calls: Vec<(String, String, String, String, String)>,
    /// Optional config options returned on `session/new` / `session/load`.
    pub config_options: Vec<Object>,
    /// Whether the agent supports `session/load` / `session/resume`.
    pub supports_resume: bool,
    /// Optional error message returned on `session/prompt`.
    pub prompt_error: Option<String>,
    /// Whether `session/prompt` stays open until manually completed or cancelled.
    pub hold_prompt: bool,
    /// Optional file read request (`fs/read_text_file`) sent before replying.
    pub read_file: Option<String>,
    /// Optional file write request (`(path, content)`) sent before replying.
    pub write_file: Option<(String, String)>,
}

impl Default for FakeAcpBehavior {
    fn default() -> Self {
        Self {
            agent_name: "FakeAgent".to_owned(),
            agent_version: "1.0".to_owned(),
            protocol_version: PROTOCOL_VERSION,
            reply: None,
            thoughts: String::new(),
            require_auth: false,
            ask_permission: None,
            tool_calls: Vec::new(),
            config_options: Vec::new(),
            supports_resume: true,
            prompt_error: None,
            hold_prompt: false,
            read_file: None,
            write_file: None,
        }
    }
}

/// In-memory ACP JSON-RPC 2.0 peer (replaces spawning `fakeacpagent` subprocesses in tests).
#[derive(Debug)]
pub struct FakeAcpAgent {
    pub behavior: FakeAcpBehavior,
    authenticated: bool,
    next_session: u64,
    next_req_id: i64,
    /// Received client requests for assertions.
    pub received: Vec<Object>,
    /// Pending `session/prompt` request id waiting on a permission answer or manual release.
    pending_prompt: Option<(Value, String, String)>,
    /// Queued JSON-RPC lines to deliver to `WorkspaceAgents::on_process_output`.
    outbox: Vec<u8>,
    /// Last response received from the client (e.g. `fs/read_text_file`, `session/request_permission`).
    pub client_responses: Vec<Object>,
}

impl FakeAcpAgent {
    pub fn new(behavior: FakeAcpBehavior) -> Self {
        Self {
            behavior,
            authenticated: false,
            next_session: 1,
            next_req_id: 100,
            received: Vec::new(),
            pending_prompt: None,
            outbox: Vec::new(),
            client_responses: Vec::new(),
        }
    }

    /// Feeds raw JSON-RPC lines written by the client (`WorkspaceAgents`).
    pub fn feed(&mut self, bytes: &[u8]) {
        let text = String::from_utf8_lossy(bytes);
        for line in text.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Ok(Value::Object(obj)) = parse_json(trimmed.as_bytes()) {
                self.handle_message(obj);
            }
        }
    }

    /// Drains queued stdout bytes produced by the fake agent.
    pub fn take_output(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.outbox)
    }

    /// Manually completes a held prompt with `answer_text`.
    pub fn complete_held(&mut self, answer_text: &str) {
        if let Some((id, sid, _)) = self.pending_prompt.take() {
            self.emit_answer(&id, &sid, answer_text);
        }
    }

    /// Emits a custom JSON-RPC message directly to the client.
    pub fn send_json(&mut self, obj: &Object) {
        let line = to_json(&Value::Object(obj.clone()), JsonFormat::Compact);
        self.outbox.extend_from_slice(line.as_bytes());
        self.outbox.push(b'\n');
    }

    fn handle_message(&mut self, msg: Object) {
        // Response to an agent-initiated request (permission, fs/*, terminal/*).
        if !msg.contains_key("method") {
            self.client_responses.push(msg.clone());
            if let Some((prompt_id, sid, prompt_text)) = self.pending_prompt.clone() {
                // If permission was answered, either finish or cancel.
                let outcome = msg.value("result").to_object().value("outcome").to_object();
                if outcome.contains_key("outcome") {
                    self.pending_prompt = None;
                    if outcome.value("outcome").to_qstring() == "selected" {
                        let reply = self
                            .behavior
                            .reply
                            .clone()
                            .unwrap_or_else(|| format!("Echo: {prompt_text}"));
                        self.emit_answer(&prompt_id, &sid, &reply);
                    } else {
                        self.respond(&prompt_id, obj([("stopReason", "cancelled".into())]));
                    }
                } else if msg.contains_key("result") {
                    // fs/read_text_file or fs/write_text_file completed.
                    self.pending_prompt = None;
                    let content = msg
                        .value("result")
                        .to_object()
                        .value("content")
                        .to_qstring();
                    let reply = self.behavior.reply.clone().unwrap_or_else(|| {
                        if content.is_empty() {
                            format!("Echo: {prompt_text}")
                        } else {
                            format!("Read: {content}")
                        }
                    });
                    self.emit_answer(&prompt_id, &sid, &reply);
                }
            }
            return;
        }

        self.received.push(msg.clone());
        let id = msg.value("id").clone();
        let method = msg.value("method").to_qstring();
        let params = msg.value("params").to_object();

        match method.as_str() {
            "initialize" => {
                let mut caps = Object::new();
                if self.behavior.supports_resume {
                    caps.insert("loadSession", true);
                }
                let mut agent_info = Object::new();
                agent_info.insert("name", self.behavior.agent_name.as_str());
                agent_info.insert("version", self.behavior.agent_version.as_str());
                let mut result = Object::new();
                result.insert("protocolVersion", self.behavior.protocol_version);
                result.insert("agentInfo", agent_info);
                result.insert("agentCapabilities", caps);
                if self.behavior.require_auth {
                    let mut m = Object::new();
                    m.insert("id", "oauth");
                    m.insert("name", "Sign in");
                    result.insert("authMethods", Value::Array(vec![Value::Object(m)]));
                }
                self.respond(&id, result);
            }
            "authenticate" => {
                self.authenticated = true;
                self.respond(&id, Object::new());
            }
            "session/new" | "session/load" | "session/resume" => {
                if self.behavior.require_auth && !self.authenticated {
                    self.respond_error(&id, brulion_acp::AUTH_REQUIRED, "Sign in required");
                    return;
                }
                let sid = if method == "session/new" {
                    let s = format!("sess_{}", self.next_session);
                    self.next_session += 1;
                    s
                } else {
                    params.value("sessionId").to_qstring()
                };
                let mut result = Object::new();
                result.insert("sessionId", sid);
                if !self.behavior.config_options.is_empty() {
                    let arr: Vec<Value> = self
                        .behavior
                        .config_options
                        .iter()
                        .cloned()
                        .map(Value::Object)
                        .collect();
                    result.insert("configOptions", Value::Array(arr));
                }
                self.respond(&id, result);
            }
            "session/set_config_option" => {
                let opt_id = params.value("configId").to_qstring();
                let val = params.value("value").clone();
                for o in &mut self.behavior.config_options {
                    if o.value("id").to_qstring() == opt_id {
                        o.insert("currentValue", val.clone());
                    }
                }
                let arr: Vec<Value> = self
                    .behavior
                    .config_options
                    .iter()
                    .cloned()
                    .map(Value::Object)
                    .collect();
                let mut result = Object::new();
                result.insert("configOptions", Value::Array(arr));
                self.respond(&id, result);
            }
            "session/prompt" => {
                let sid = params.value("sessionId").to_qstring();
                let prompt_text = params
                    .value("prompt")
                    .items()
                    .iter()
                    .filter(|b| b.to_object().value("type").to_qstring() == "text")
                    .map(|b| b.to_object().value("text").to_qstring())
                    .collect::<Vec<_>>()
                    .join("\n");

                if let Some(err) = self.behavior.prompt_error.clone() {
                    self.respond_error(&id, -32001, &err);
                    return;
                }

                if !self.behavior.thoughts.is_empty() {
                    let thoughts = self.behavior.thoughts.clone();
                    self.emit_update(
                        &sid,
                        obj([
                            ("sessionUpdate", "agent_thought_chunk".into()),
                            (
                                "content",
                                obj([("type", "text".into()), ("text", thoughts.as_str().into())])
                                    .into(),
                            ),
                        ]),
                    );
                }

                let tool_calls = self.behavior.tool_calls.clone();
                for (tid, title, kind, status, output) in &tool_calls {
                    let mut u = obj([
                        ("sessionUpdate", "tool_call".into()),
                        ("toolCallId", tid.as_str().into()),
                        ("title", title.as_str().into()),
                        ("kind", kind.as_str().into()),
                        ("status", status.as_str().into()),
                    ]);
                    if !output.is_empty() {
                        let content = obj([
                            ("type", "content".into()),
                            (
                                "content",
                                obj([("type", "text".into()), ("text", output.as_str().into())])
                                    .into(),
                            ),
                        ]);
                        u.insert("content", Value::Array(vec![Value::Object(content)]));
                    }
                    self.emit_update(&sid, u);
                }

                if let Some((title, kind, plan)) = self.behavior.ask_permission.clone() {
                    self.pending_prompt = Some((id, sid.clone(), prompt_text));
                    let req_id = self.alloc_req_id();
                    let mut tool_call = obj([
                        ("toolCallId", "perm_1".into()),
                        ("title", title.as_str().into()),
                        ("kind", kind.as_str().into()),
                    ]);
                    if !plan.is_empty() {
                        tool_call.insert("rawInput", obj([("plan", plan.as_str().into())]));
                    }
                    let opt_allow = obj([
                        ("optionId", "allow".into()),
                        ("name", "Allow".into()),
                        ("kind", "allow_once".into()),
                    ]);
                    let opt_deny = obj([
                        ("optionId", "deny".into()),
                        ("name", "Deny".into()),
                        ("kind", "reject_once".into()),
                    ]);
                    self.send_json(&obj([
                        ("jsonrpc", "2.0".into()),
                        ("id", req_id),
                        ("method", "session/request_permission".into()),
                        (
                            "params",
                            obj([
                                ("sessionId", sid.into()),
                                ("toolCall", tool_call.into()),
                                (
                                    "options",
                                    Value::Array(vec![
                                        Value::Object(opt_allow),
                                        Value::Object(opt_deny),
                                    ]),
                                ),
                            ])
                            .into(),
                        ),
                    ]));
                    return;
                }

                if let Some(read_path) = self.behavior.read_file.clone() {
                    self.pending_prompt = Some((id, sid.clone(), prompt_text));
                    let req_id = self.alloc_req_id();
                    self.send_json(&obj([
                        ("jsonrpc", "2.0".into()),
                        ("id", req_id),
                        ("method", "fs/read_text_file".into()),
                        (
                            "params",
                            obj([
                                ("sessionId", sid.into()),
                                ("path", read_path.as_str().into()),
                            ])
                            .into(),
                        ),
                    ]));
                    return;
                }

                if let Some((write_path, content)) = self.behavior.write_file.clone() {
                    self.pending_prompt = Some((id, sid.clone(), prompt_text));
                    let req_id = self.alloc_req_id();
                    self.send_json(&obj([
                        ("jsonrpc", "2.0".into()),
                        ("id", req_id),
                        ("method", "fs/write_text_file".into()),
                        (
                            "params",
                            obj([
                                ("sessionId", sid.into()),
                                ("path", write_path.as_str().into()),
                                ("content", content.as_str().into()),
                            ])
                            .into(),
                        ),
                    ]));
                    return;
                }

                if self.behavior.hold_prompt {
                    self.pending_prompt = Some((id, sid, prompt_text));
                    return;
                }

                let reply = self
                    .behavior
                    .reply
                    .clone()
                    .unwrap_or_else(|| format!("Echo: {prompt_text}"));
                self.emit_answer(&id, &sid, &reply);
            }
            "session/cancel" => {
                if let Some((prompt_id, _, _)) = self.pending_prompt.take() {
                    self.respond(&prompt_id, obj([("stopReason", "cancelled".into())]));
                }
            }
            _ => {
                if !id.is_undefined() && !id.is_null() {
                    self.respond_error(&id, brulion_acp::METHOD_NOT_FOUND, "Unknown method");
                }
            }
        }
    }

    fn emit_answer(&mut self, id: &Value, sid: &str, text: &str) {
        if !text.is_empty() {
            self.emit_update(
                sid,
                obj([
                    ("sessionUpdate", "agent_message_chunk".into()),
                    (
                        "content",
                        obj([("type", "text".into()), ("text", text.into())]).into(),
                    ),
                ]),
            );
        }
        self.respond(id, obj([("stopReason", "end_turn".into())]));
    }

    fn emit_update(&mut self, sid: &str, update: Object) {
        self.send_json(&obj([
            ("jsonrpc", "2.0".into()),
            ("method", "session/update".into()),
            (
                "params",
                obj([("sessionId", sid.into()), ("update", update.into())]).into(),
            ),
        ]));
    }

    fn respond(&mut self, id: &Value, result: Object) {
        self.send_json(&obj([
            ("jsonrpc", "2.0".into()),
            ("id", id.clone()),
            ("result", result.into()),
        ]));
    }

    fn respond_error(&mut self, id: &Value, code: i32, message: &str) {
        self.send_json(&obj([
            ("jsonrpc", "2.0".into()),
            ("id", id.clone()),
            (
                "error",
                obj([("code", code.into()), ("message", message.into())]).into(),
            ),
        ]));
    }

    fn alloc_req_id(&mut self) -> Value {
        let id = self.next_req_id;
        self.next_req_id += 1;
        Value::Integer(id)
    }
}

fn obj<const N: usize>(pairs: [(&str, Value); N]) -> Object {
    let mut o = Object::new();
    for (k, v) in pairs {
        o.insert(k, v);
    }
    o
}

/// Complete in-memory [`crate::host::ChatHost`] implementation for deterministic unit and
/// integration tests.
pub struct FakeChatHost {
    pub root_path: String,
    pub lang: String,
    pub time_zone: TimeZone,
    pub clock: Arc<FixedClock>,
    pub notes: BTreeMap<String, String>,
    pub modified_ms: BTreeMap<String, i64>,
    pub binaries: BTreeMap<String, Vec<u8>>,
    pub disk_files: BTreeMap<String, String>,
    pub local_store: BTreeMap<String, Value>,
    pub journal_entries: Vec<(Date, String)>,
    pub ai_settings_val: AiSettings,
    pub ai_requests: Vec<(u64, AiRequest)>,
    pub cancelled_ai: Vec<u64>,
    pub ext_partners: Vec<PartnerInfo>,
    pub ext_requests: Vec<(u64, String, String, String)>,
    pub projects_map: BTreeMap<String, ProjectInfo>,
    pub checkpoints_taken: Vec<(String, String, String)>,
    pub checkpoints_restored: Vec<(String, String)>,
    pub notifications: Vec<ChatNotification>,
    pub device: DeviceKind,
    pub app_control: bool,
    pub app_control_calls: Vec<(String, String, Object, String)>,
    pub http_client: Option<Rc<dyn Http>>,
    /// Spawned in-memory ACP agents keyed by process id.
    pub agents: HashMap<u64, FakeAcpAgent>,
    /// Next behavior used when `spawn_agent` is called.
    pub next_agent_behavior: FakeAcpBehavior,
    /// Per-program behaviors keyed by program name.
    pub program_behaviors: HashMap<String, FakeAcpBehavior>,
    pub terminals: HashMap<String, TerminalOutput>,
    next_handle: u64,
    next_checkpoint: u64,
}

impl std::fmt::Debug for FakeChatHost {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FakeChatHost")
            .field("root_path", &self.root_path)
            .field("lang", &self.lang)
            .field("notes", &self.notes.len())
            .finish_non_exhaustive()
    }
}

impl FakeChatHost {
    /// Creates a host fixed at `2026-11-23 10:00:00 UTC`.
    pub fn new() -> Self {
        let dt = DateTime::constant(2026, 11, 23, 10, 0, 0, 0);
        // 2026-11-23T10:00:00Z in ms
        let utc_ms = 1_795_428_000_000i64;
        let clock = Arc::new(FixedClock::new(dt, utc_ms));
        Self {
            root_path: "/vault".to_owned(),
            lang: "en".to_owned(),
            time_zone: TimeZone::UTC,
            clock,
            notes: BTreeMap::new(),
            modified_ms: BTreeMap::new(),
            binaries: BTreeMap::new(),
            disk_files: BTreeMap::new(),
            local_store: BTreeMap::new(),
            journal_entries: Vec::new(),
            ai_settings_val: AiSettings {
                provider: "anthropic".to_owned(),
                api_key: "test-key".to_owned(),
                model: "claude-sonnet-4-6".to_owned(),
                ..AiSettings::default()
            },
            ai_requests: Vec::new(),
            cancelled_ai: Vec::new(),
            ext_partners: Vec::new(),
            ext_requests: Vec::new(),
            projects_map: BTreeMap::new(),
            checkpoints_taken: Vec::new(),
            checkpoints_restored: Vec::new(),
            notifications: Vec::new(),
            device: DeviceKind::Computer,
            app_control: false,
            app_control_calls: Vec::new(),
            http_client: None,
            agents: HashMap::new(),
            next_agent_behavior: FakeAcpBehavior::default(),
            program_behaviors: HashMap::new(),
            terminals: HashMap::new(),
            next_handle: 1,
            next_checkpoint: 1,
        }
    }

    /// Advances the host's clock by `ms` milliseconds.
    pub fn advance_ms(&self, ms: i64) {
        self.clock.advance(ms);
    }

    /// Pumps all pending output from every spawned [`FakeAcpAgent`] into `chats` until quiescent.
    pub fn pump_agents(&mut self, chats: &mut crate::chats::WorkspaceChats) {
        loop {
            let mut batch: Vec<(u64, Vec<u8>)> = Vec::new();
            for (&pid, agent) in &mut self.agents {
                let bytes = agent.take_output();
                if !bytes.is_empty() {
                    batch.push((pid, bytes));
                }
            }
            if batch.is_empty() {
                break;
            }
            for (pid, bytes) in batch {
                chats.on_agent_output(pid, &bytes, self);
            }
        }
    }

    fn alloc(&mut self) -> u64 {
        let id = self.next_handle;
        self.next_handle += 1;
        id
    }
}

impl Default for FakeChatHost {
    fn default() -> Self {
        Self::new()
    }
}

impl NotebookHost for FakeChatHost {
    fn root(&self) -> &str {
        &self.root_path
    }

    fn language(&self) -> &str {
        &self.lang
    }

    fn exists(&self, path: &str) -> bool {
        let p = normalize(path);
        self.notes.contains_key(&p) || self.binaries.contains_key(&p)
    }

    fn read(&self, path: &str) -> Option<String> {
        self.notes.get(&normalize(path)).cloned()
    }

    fn write(&mut self, path: &str, content: &str) -> Result<(), String> {
        let p = normalize(path);
        self.notes.insert(p.clone(), content.to_owned());
        self.modified_ms.insert(p, self.clock.now_utc_ms());
        Ok(())
    }

    fn create(&mut self, path: &str, content: &str) -> Result<(), String> {
        self.write(path, content)
    }

    fn rename(&mut self, from: &str, to: &str) -> Result<(), String> {
        let f = normalize(from);
        let t = normalize(to);
        let content = self
            .notes
            .remove(&f)
            .ok_or_else(|| format!("No such note: {f}"))?;
        let mtime = self
            .modified_ms
            .remove(&f)
            .unwrap_or_else(|| self.clock.now_utc_ms());
        self.notes.insert(t.clone(), content);
        self.modified_ms.insert(t, mtime);
        Ok(())
    }

    fn remove(&mut self, path: &str) -> Result<(), String> {
        let p = normalize(path);
        self.notes.remove(&p);
        self.modified_ms.remove(&p);
        self.binaries.remove(&p);
        Ok(())
    }

    fn files(&self) -> Vec<String> {
        self.notes.keys().cloned().collect()
    }

    fn pages(&self) -> Vec<PageSummary> {
        self.notes
            .keys()
            .filter(|p| is_markdown(p))
            .map(|p| PageSummary {
                path: p.clone(),
                title: page_title(p).to_owned(),
                encrypted: is_encrypted_note_path(p),
            })
            .collect()
    }

    fn modified_utc_ms(&self, path: &str) -> Option<i64> {
        self.modified_ms.get(&normalize(path)).copied()
    }

    fn read_binary(&self, path: &str) -> Option<Vec<u8>> {
        self.binaries.get(&normalize(path)).cloned()
    }

    fn write_binary(&mut self, path: &str, bytes: &[u8]) -> Result<(), String> {
        self.binaries.insert(normalize(path), bytes.to_vec());
        Ok(())
    }

    fn append_journal_entry(&mut self, date: Date, line: &str) -> Result<(), String> {
        self.journal_entries.push((date, line.to_owned()));
        Ok(())
    }

    fn now(&self) -> Now {
        Now::new(self.clock.now_local(), self.time_zone.clone())
    }

    fn now_utc_ms(&self) -> i64 {
        self.clock.now_utc_ms()
    }

    fn monotonic_ms(&self) -> u64 {
        self.clock.monotonic_ms()
    }

    fn local_get(&self, key: &str) -> Option<Value> {
        self.local_store.get(key).cloned()
    }

    fn local_set(&mut self, key: &str, value: Value) {
        self.local_store.insert(key.to_owned(), value);
    }

    fn local_remove(&mut self, key: &str) {
        self.local_store.remove(key);
    }
}

impl AiCompletionHost for FakeChatHost {
    fn ai_settings(&self) -> AiSettings {
        self.ai_settings_val.clone()
    }

    fn ai_send(&mut self, request: AiRequest) -> Result<u64, String> {
        let id = self.alloc();
        self.ai_requests.push((id, request));
        Ok(id)
    }

    fn ai_cancel(&mut self, handle: u64) {
        self.cancelled_ai.push(handle);
    }
}

impl ExtensionHost for FakeChatHost {
    fn extension_partners(&self) -> Vec<PartnerInfo> {
        self.ext_partners.clone()
    }

    fn extension_run(
        &mut self,
        partner: &str,
        conversation: &str,
        prompt: &str,
        _history: &[HistoryMessage],
        _pictures: &[String],
    ) -> Result<u64, String> {
        let id = self.alloc();
        self.ext_requests.push((
            id,
            partner.to_owned(),
            conversation.to_owned(),
            prompt.to_owned(),
        ));
        Ok(id)
    }

    fn extension_answer(&mut self, _conversation: &str, _option: &str) -> bool {
        true
    }

    fn extension_stop(&mut self, _conversation: &str) {}
}

impl CodeProjectHost for FakeChatHost {
    fn project(&self, id: &str) -> Option<ProjectInfo> {
        self.projects_map.get(id).cloned()
    }

    fn projects(&self) -> Vec<ProjectInfo> {
        self.projects_map.values().cloned().collect()
    }

    fn scratch_folder(&mut self, thread: &str) -> Option<String> {
        Some(format!("/scratch/{thread}"))
    }

    fn create_worktree(
        &mut self,
        project_id: &str,
        title: &str,
    ) -> Result<WorktreeCreated, String> {
        let slug = brulion_acp::project_slug(title);
        Ok(WorktreeCreated {
            folder: format!("/worktrees/{project_id}/{slug}"),
            branch: format!("brulion/{slug}"),
        })
    }

    fn take_checkpoint(&mut self, folder: &str, message: &str) -> Result<String, String> {
        let id = format!("cp{:08x}", self.next_checkpoint);
        self.next_checkpoint += 1;
        self.checkpoints_taken
            .push((folder.to_owned(), message.to_owned(), id.clone()));
        Ok(id)
    }

    fn restore_checkpoint(&mut self, folder: &str, checkpoint_id: &str) -> Result<(), String> {
        self.checkpoints_restored
            .push((folder.to_owned(), checkpoint_id.to_owned()));
        Ok(())
    }

    fn is_git_repo(&self, folder: &str) -> bool {
        !folder.is_empty()
    }
}

impl AgentHost for FakeChatHost {
    fn spawn_agent(
        &mut self,
        program: &str,
        _args: &[String],
        _cwd: &str,
        _env: &[(String, String)],
    ) -> Result<u64, String> {
        let pid = self.alloc();
        let behavior = self
            .program_behaviors
            .get(program)
            .cloned()
            .unwrap_or_else(|| self.next_agent_behavior.clone());
        self.agents.insert(pid, FakeAcpAgent::new(behavior));
        Ok(pid)
    }

    fn write_agent(&mut self, process: u64, bytes: &[u8]) {
        if let Some(agent) = self.agents.get_mut(&process) {
            agent.feed(bytes);
        }
    }

    fn kill_agent(&mut self, process: u64) {
        self.agents.remove(&process);
    }

    fn read_disk_file(&self, abs_path: &str) -> Result<String, String> {
        self.disk_files
            .get(&clean_path(abs_path))
            .cloned()
            .ok_or_else(|| format!("No such file: {abs_path}"))
    }

    fn write_disk_file(&mut self, abs_path: &str, content: &str) -> Result<(), String> {
        self.disk_files
            .insert(clean_path(abs_path), content.to_owned());
        Ok(())
    }

    fn disk_file_exists(&self, abs_path: &str) -> bool {
        self.disk_files.contains_key(&clean_path(abs_path))
    }

    fn remove_disk_file(&mut self, abs_path: &str) -> Result<(), String> {
        self.disk_files.remove(&clean_path(abs_path));
        Ok(())
    }

    fn terminal_create(
        &mut self,
        command: &str,
        args: &[String],
        _cwd: &str,
        _env: &[(String, String)],
        _output_byte_limit: i64,
    ) -> Result<String, String> {
        let id = format!("term_{}", self.alloc());
        let output = format!("ran {} {}", basename(command), args.join(" "))
            .trim()
            .to_owned();
        self.terminals.insert(
            id.clone(),
            TerminalOutput {
                output,
                truncated: false,
                exit_code: Some(0),
                signal: None,
            },
        );
        Ok(id)
    }

    fn terminal_output(&self, id: &str) -> Option<TerminalOutput> {
        self.terminals.get(id).cloned()
    }

    fn terminal_kill(&mut self, id: &str) -> bool {
        self.terminals.contains_key(id)
    }

    fn terminal_release(&mut self, id: &str) {
        self.terminals.remove(id);
    }

    fn http(&self) -> Option<Rc<dyn Http>> {
        self.http_client.clone()
    }

    fn clock(&self) -> Arc<dyn Clock> {
        Arc::clone(&self.clock) as Arc<dyn Clock>
    }

    fn mcp_server_command(&self, _conversation: &str, _app_control: bool) -> Option<McpServer> {
        None
    }

    fn device_kind(&self) -> DeviceKind {
        self.device
    }

    fn app_control_enabled(&self) -> bool {
        self.app_control
    }

    fn app_control_call(
        &mut self,
        scope: &str,
        method: &str,
        params: &Object,
        conversation: &str,
    ) -> AppAnswer {
        self.app_control_calls.push((
            scope.to_owned(),
            method.to_owned(),
            params.clone(),
            conversation.to_owned(),
        ));
        let mut res = Object::new();
        res.insert("handled", method);
        AppAnswer::success(Value::Object(res))
    }
}

impl NotificationHost for FakeChatHost {
    fn notify(&mut self, notification: ChatNotification) {
        self.notifications.push(notification);
    }
}
