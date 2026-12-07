//! The Agent Client Protocol's data and pure readers (`acp.h`, `acp.cpp` but the connection and the
//! client): the blocks of a prompt, the options of a session, the state of a turn, the questions
//! of the agent, tool input in words.

use std::collections::BTreeMap;

use brulion_qt::{base64, number_g, simplified};
use brulion_qtjson::{Object, Value, value_eq};

use crate::json::{self, array, obj, object, string};
use crate::text::{capped, left, tail, trimmed, upper_first};

/// The version of the protocol the client speaks.
pub const PROTOCOL_VERSION: i32 = 1;
/// The key of a turn's id in its prompt's `_meta` ([`TurnInput::turn_id`]).
pub const TURN_META_KEY: &str = "brulion/turn";
/// The longest line read from the agent (a whole session's history replayed stays far below).
pub const MAX_LINE_BYTES: usize = 16 * 1024 * 1024;
/// The longest details of a question shown to the user (a diff, a command's input).
pub const MAX_DETAIL_CHARS: usize = 4000;
/// The longest text of a file's change kept for a diff (the old and the new each).
pub const MAX_DIFF_CHARS: usize = 200_000;
/// The end of a tool call's output kept for the chat.
pub const MAX_TOOL_OUTPUT_CHARS: usize = 2000;
/// The tool calls of a turn kept (the newest).
pub const MAX_TOOL_CALLS: usize = 60;
/// JSON-RPC error codes the protocol names.
pub const METHOD_NOT_FOUND: i32 = -32601;
pub const INVALID_PARAMS: i32 = -32602;
pub const AUTH_REQUIRED: i32 = -32000;
pub const RESOURCE_NOT_FOUND: i32 = -32002;
/// The most fields of a tool input shown.
pub const MAX_INPUT_FIELDS: usize = 8;

/// An MCP server the agent starts for a session (the stdio transport): Brulion's own tools.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct McpServer {
    pub name: String,
    /// An absolute path.
    pub command: String,
    pub args: Vec<String>,
    /// Environment variables the agent sets for it (McpServerStdio's `env: [{name, value}]`).
    pub env: Vec<(String, String)>,
}

/// What a block of a prompt is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BlockKind {
    #[default]
    Text,
    /// A file:// link.
    Link,
    /// A picture; a link to its file (uri, name) where the agent takes no pictures.
    Image,
    /// A file's text embedded (uri, text); a link where the agent takes no embedded context.
    Resource,
}

/// A block of a prompt.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Block {
    pub kind: BlockKind,
    /// Text, Resource.
    pub text: String,
    /// Link, Resource, Image (its file, for the link instead).
    pub uri: String,
    /// Link, Image: the file's name.
    pub name: String,
    /// Image: the picture's bytes.
    pub data: Vec<u8>,
    /// Image, Link and Resource (optional).
    pub mime_type: String,
}

impl Block {
    pub fn text_block(text: &str) -> Self {
        Self {
            text: text.to_owned(),
            ..Self::default()
        }
    }

    pub fn link(uri: &str, name: &str, mime_type: &str) -> Self {
        Self {
            kind: BlockKind::Link,
            uri: uri.to_owned(),
            name: name.to_owned(),
            mime_type: mime_type.to_owned(),
            ..Self::default()
        }
    }

    pub fn image(data: &[u8], mime_type: &str, uri: &str, name: &str) -> Self {
        Self {
            kind: BlockKind::Image,
            data: data.to_vec(),
            mime_type: mime_type.to_owned(),
            uri: uri.to_owned(),
            name: name.to_owned(),
            ..Self::default()
        }
    }

    pub fn resource(uri: &str, name: &str, text: &str, mime_type: &str) -> Self {
        Self {
            kind: BlockKind::Resource,
            uri: uri.to_owned(),
            name: name.to_owned(),
            text: text.to_owned(),
            mime_type: mime_type.to_owned(),
            ..Self::default()
        }
    }

    /// As the agent takes it: `images` / `embedded` — its prompt capabilities.
    pub fn to_json(&self, images: bool, embedded: bool) -> Object {
        let link_json = |mime: &str| {
            let mut o = obj([
                ("type", "resource_link".into()),
                ("uri", self.uri.as_str().into()),
                ("name", self.name.as_str().into()),
            ]);
            if !mime.is_empty() {
                o.insert("mimeType", mime);
            }
            o
        };
        match self.kind {
            BlockKind::Text => obj([("type", "text".into()), ("text", self.text.as_str().into())]),
            BlockKind::Link => link_json(&self.mime_type),
            BlockKind::Image => {
                if !images && !self.uri.is_empty() {
                    return link_json(&self.mime_type);
                }
                obj([
                    ("type", "image".into()),
                    ("mimeType", self.mime_type.as_str().into()),
                    ("data", base64::encode(&self.data).into()),
                ])
            }
            BlockKind::Resource => {
                if !embedded {
                    return link_json(&self.mime_type);
                }
                let mut resource = obj([
                    ("uri", self.uri.as_str().into()),
                    ("text", self.text.as_str().into()),
                ]);
                if !self.mime_type.is_empty() {
                    resource.insert("mimeType", self.mime_type.as_str());
                }
                obj([("type", "resource".into()), ("resource", resource.into())])
            }
        }
    }
}

/// What one turn sends: the prompt of a session that is new (the context, the conversation so
/// far) and of one that goes on (only the newest message).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TurnInput {
    /// Absolute: the notebook's folder.
    pub cwd: String,
    pub mcp_servers: Vec<McpServer>,
    pub first_prompt: Vec<Block>,
    pub prompt: Vec<Block>,
    /// The id of this conversation's session in an earlier run of the agent ("" none): resumed or
    /// loaded where the agent can, its turn then sends `prompt`.
    pub resume: String,
    /// Options set on a session that is new (or resumed) before its first prompt ({option id →
    /// value}); one the session does not offer, or set already, is left out. Applied in the order
    /// of the ids (the C++'s `QHash` has none).
    pub config: BTreeMap<String, Value>,
    /// This turn's own id ("" none), sent in the prompt's `_meta` as "brulion/turn".
    pub turn_id: String,
    /// The `_meta` of the session's request when the turn makes one ({} none).
    pub session_meta: Object,
}

/// A way to sign in that the agent offers (initialize's authMethods).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AuthMethod {
    pub id: String,
    pub name: String,
    pub description: String,
    /// The user runs a command in a terminal to sign in (`type: "terminal"`).
    pub terminal: bool,
    pub args: Vec<String>,
}

/// One answer the agent offers to its question.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PermissionOption {
    pub id: String,
    pub name: String,
    /// "allow_once" | "allow_always" | "reject_once" | "reject_always"
    pub kind: String,
}

/// A change of a file an agent makes or proposes (a tool call's `diff` content).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Diff {
    pub path: String,
    /// "": a new file.
    pub old_text: String,
    pub new_text: String,
}

/// The agent asks the user whether it may do something (session/request_permission).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Permission {
    /// The tool call's title ("Write Dom.md", "Run git status").
    pub title: String,
    /// What it would do: a file's new text, the tool's input as JSON ("" none).
    pub details: String,
    pub options: Vec<PermissionOption>,
    /// The changes of files it would make (shown as a diff).
    pub diffs: Vec<Diff>,
    /// Its tool call's kind ("edit", "execute", "switch_mode" …; "" not said).
    pub kind: String,
    /// A plan the agent asks the user to approve ("" none — then it is the details too).
    pub plan: String,
}

/// One value a session option may take.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Choice {
    pub value: String,
    pub name: String,
    pub description: String,
    /// Its group's name ("" none).
    pub group: String,
}

/// How an option is set: `session/set_config_option`, or the older `session/set_mode` /
/// `session/set_model` (an agent's `modes` / `models` without an option of their kind).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Via {
    #[default]
    Config,
    Mode,
    Model,
}

/// An option of a session (its model, mode, effort …).
#[derive(Debug, Clone)]
pub struct ConfigOption {
    pub id: String,
    pub name: String,
    pub description: String,
    /// "model" | "mode" | "thought_level" | … ("" none)
    pub category: String,
    pub boolean: bool,
    /// A choice's value (a string), or a bool.
    pub current: Value,
    pub choices: Vec<Choice>,
    pub via: Via,
}

impl Default for ConfigOption {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            description: String::new(),
            category: String::new(),
            boolean: false,
            current: Value::Null,
            choices: Vec::new(),
            via: Via::Config,
        }
    }
}

impl PartialEq for ConfigOption {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
            && self.name == other.name
            && self.description == other.description
            && self.category == other.category
            && self.boolean == other.boolean
            && value_eq(&self.current, &other.current)
            && self.choices == other.choices
            && self.via == other.via
    }
}

impl ConfigOption {
    /// The current choice's name (a bool: "" — the option's own name says it).
    pub fn current_name(&self) -> String {
        if self.boolean {
            return String::new();
        }
        let value = self.current.to_qstring();
        for c in &self.choices {
            if c.value == value {
                return c.name.clone();
            }
        }
        value
    }

    pub fn to_json(&self) -> Object {
        let list: Vec<Value> = self
            .choices
            .iter()
            .map(|c| {
                let mut o = obj([
                    ("value", c.value.as_str().into()),
                    ("name", c.name.as_str().into()),
                ]);
                if !c.description.is_empty() {
                    o.insert("description", c.description.as_str());
                }
                if !c.group.is_empty() {
                    o.insert("group", c.group.as_str());
                }
                Value::Object(o)
            })
            .collect();
        let mut o = obj([
            ("id", self.id.as_str().into()),
            ("name", self.name.as_str().into()),
            (
                "type",
                if self.boolean { "boolean" } else { "select" }.into(),
            ),
            ("currentValue", self.current.clone()),
            ("options", Value::Array(list)),
        ]);
        if !self.description.is_empty() {
            o.insert("description", self.description.as_str());
        }
        if !self.category.is_empty() {
            o.insert("category", self.category.as_str());
        }
        if self.via != Via::Config {
            o.insert(
                "via",
                if self.via == Via::Mode {
                    "mode"
                } else {
                    "model"
                },
            );
        }
        o
    }

    pub fn from_json(o: &Object) -> Option<ConfigOption> {
        let mut option = ConfigOption {
            id: string(o, "id"),
            ..ConfigOption::default()
        };
        if option.id.is_empty() {
            return None;
        }
        option.name = simplified(&string(o, "name"));
        if option.name.is_empty() {
            option.name = option.id.clone();
        }
        option.description = simplified(&string(o, "description"));
        option.category = string(o, "category");
        option.via = match string(o, "via").as_str() {
            "mode" => Via::Mode,
            "model" => Via::Model,
            _ => Via::Config,
        };
        let kind = string(o, "type");
        if kind == "boolean" {
            option.boolean = true;
            option.current = Value::Bool(o.value("currentValue").to_bool());
            return Some(option);
        }
        if kind != "select" {
            return None; // (a kind of option this client does not know)
        }
        option.current = Value::from(string(o, "currentValue"));
        let mut add_choice = |c: &Object, group: &str| {
            let mut choice = Choice {
                value: string(c, "value"),
                name: simplified(&string(c, "name")),
                description: simplified(&string(c, "description")),
                group: if group.is_empty() {
                    string(c, "group")
                } else {
                    group.to_owned()
                },
            };
            if choice.value.is_empty() {
                return;
            }
            if choice.name.is_empty() {
                choice.name = choice.value.clone();
            }
            option.choices.push(choice);
        };
        for v in array(o, "options") {
            let c = v.to_object();
            if c.contains_key("options") {
                // a group
                let group = simplified(&string(&c, "name"));
                for inner in array(&c, "options") {
                    add_choice(&inner.to_object(), &group);
                }
            } else {
                add_choice(&c, "");
            }
        }
        Some(option)
    }
}

/// A session's options from an answer to session/new, /load, /resume or /set_config_option
/// ({configOptions, modes, models}): its configOptions, then the modes and models as options of
/// their own where no option of their kind is among them.
pub fn read_options(result: &Object) -> Vec<ConfigOption> {
    let mut out: Vec<ConfigOption> = Vec::new();
    let mut categories: Vec<String> = Vec::new();
    let mut ids: Vec<String> = Vec::new();
    for v in array(result, "configOptions") {
        if let Some(mut o) = ConfigOption::from_json(&v.to_object())
            && !ids.contains(&o.id)
        {
            o.via = Via::Config;
            categories.push(o.category.clone());
            ids.push(o.id.clone());
            out.push(o);
        }
    }
    let mut synthetic = |kind: &str,
                         name: &str,
                         via: Via,
                         from: &Object,
                         list: &str,
                         current: &str,
                         id_key: &str| {
        if categories.iter().any(|c| c == kind) || array(from, list).is_empty() {
            return;
        }
        let mut id = kind.to_owned();
        while ids.contains(&id) {
            id.insert(0, '_');
        }
        ids.push(id.clone());
        let mut o = ConfigOption {
            id,
            name: name.to_owned(),
            category: kind.to_owned(),
            via,
            current: Value::from(string(from, current)),
            ..ConfigOption::default()
        };
        for v in array(from, list) {
            let m = v.to_object();
            if !string(&m, id_key).is_empty() {
                o.choices.push(Choice {
                    value: string(&m, id_key),
                    name: simplified(&string(&m, "name")),
                    description: simplified(&string(&m, "description")),
                    group: String::new(),
                });
            }
        }
        out.push(o);
    };
    synthetic(
        "mode",
        "Mode",
        Via::Mode,
        &object(result, "modes"),
        "availableModes",
        "currentModeId",
        "id",
    );
    synthetic(
        "model",
        "Model",
        Via::Model,
        &object(result, "models"),
        "availableModels",
        "currentModelId",
        "modelId",
    );
    for o in &mut out {
        for c in &mut o.choices {
            if c.name.is_empty() {
                c.name = c.value.clone();
            }
        }
    }
    out
}

/// A slash command the agent offers.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Command {
    /// Without the "/".
    pub name: String,
    pub description: String,
    /// What to type after it ("" takes nothing).
    pub hint: String,
}

/// One step of the agent's plan.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PlanEntry {
    pub content: String,
    /// "pending" | "in_progress" | "completed"
    pub status: String,
    /// "high" | "medium" | "low"
    pub priority: String,
}

/// A tool call of a turn as it goes.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ToolCall {
    pub id: String,
    pub title: String,
    /// "read" | "edit" | "delete" | "move" | "search" | "execute" | "think" | "fetch" | "other"
    pub kind: String,
    /// "pending" | "in_progress" | "completed" | "failed"
    pub status: String,
    /// The id of a terminal it shows ("" none).
    pub terminal: String,
    /// The end of its text content (a command's output, a result).
    pub output: String,
    /// The change of a file it shows (its first).
    pub diff: Option<Diff>,
    /// The files it works on: its `locations` and its diffs' paths, each once.
    pub paths: Vec<String>,
    /// It goes on in the background (its input's `run_in_background`, Claude Code's commands and
    /// subagents): it ends after the turn, and the agent goes on by itself then
    /// ([`crate::ClientEvent::OwnTurnStarted`]).
    pub background: bool,
}

/// How much of the session's context is used, and what it cost so far.
#[derive(Debug, Clone, PartialEq)]
pub struct Usage {
    pub used: i64,
    pub size: i64,
    /// < 0: not said.
    pub cost: f64,
    pub currency: String,
}

impl Default for Usage {
    fn default() -> Self {
        Self {
            used: 0,
            size: 0,
            cost: -1.0,
            currency: String::new(),
        }
    }
}

/// What kind of failure ended a turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FailureKind {
    /// The agent's process ended (detail: why).
    Closed,
    /// The agent speaks another version of the protocol (detail: its version).
    Version,
    /// The agent answered a request with an error (detail: its message).
    #[default]
    Error,
    /// The agent refused to answer (stopReason "refusal").
    Refusal,
    /// The turn ended without a word of an answer (detail: its stopReason).
    Empty,
    /// The agent's answer was no answer of the protocol (detail: what).
    Malformed,
}

/// Why a turn failed.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Failure {
    pub kind: FailureKind,
    pub detail: String,
}

/// `text`'s lines from `line` (1-based; 0: the first) on, at most `limit` (0: all) — as
/// fs/read_text_file asks for them.
pub fn text_lines(text: &str, line: i32, limit: i32) -> String {
    if line <= 1 && limit <= 0 {
        return text.to_owned();
    }
    let mut from = Some(0usize);
    let mut n = 1;
    while n < line {
        let Some(at) = from else { break };
        from = text[at..].find('\n').map(|i| at + i + 1);
        n += 1;
    }
    let Some(from) = from else {
        return String::new();
    };
    if limit <= 0 {
        return text[from..].to_owned();
    }
    let mut end = Some(from);
    let mut n = 0;
    while n < limit {
        let Some(at) = end else { break };
        end = text[at..].find('\n').map(|i| at + i + 1);
        n += 1;
    }
    match end {
        None => text[from..].to_owned(),
        Some(end) => text[from..end].to_owned(),
    }
}

/// `output` kept to its last `limit` bytes, cut at a character's start (terminal/output's
/// outputByteLimit); the flag says whether anything was left out.
pub fn keep_last(output: &[u8], limit: i64) -> (Vec<u8>, bool) {
    if limit <= 0 || output.len() as i64 <= limit {
        return (output.to_vec(), false);
    }
    let mut from = output.len() - limit as usize;
    // (Not in the middle of a character: UTF-8's continuation bytes are 10xxxxxx.)
    while from < output.len() && (output[from] & 0xC0) == 0x80 {
        from += 1;
    }
    (output[from..].to_vec(), true)
}

// ---- TurnState, SessionInfo ---------------------------------------------------------------------

/// A content block's text ({type: "text", text}); "" for any other block.
fn text_of(content: &Value) -> String {
    let o = content.to_object();
    if string(&o, "type") == "text" {
        string(&o, "text")
    } else {
        String::new()
    }
}

/// What the agent did in a turn so far (pure: one session/update at a time).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TurnState {
    pub text: String,
    pub thoughts: String,
    /// The title of the tool call in progress ("" none).
    pub status: String,
    pub tools: Vec<ToolCall>,
    pub plan: Vec<PlanEntry>,
    /// The titles of the turn's tool calls by id (a question names its call by id only).
    pub titles: BTreeMap<String, String>,
    /// A tool call came after the text: the next text is a new paragraph.
    pub after_tool: bool,
    /// The message the text comes from ("" not said).
    pub message_id: String,
}

impl TurnState {
    pub const NONE: i32 = 0;
    pub const TEXT: i32 = 1;
    pub const STATUS: i32 = 2;
    pub const ACTIVITY: i32 = 4;

    /// Reads one update of a turn ({sessionUpdate, …}): what changed (the flags above).
    pub fn apply(&mut self, update: &Object) -> i32 {
        let kind = string(update, "sessionUpdate");
        if kind == "agent_message_chunk" {
            let chunk = text_of(update.value("content"));
            if chunk.is_empty() {
                return Self::NONE;
            }
            // (Another message of the agent, or a tool call after the text: a new paragraph.)
            let message = string(update, "messageId");
            if !message.is_empty() && message != self.message_id && !self.message_id.is_empty() {
                self.after_tool = true;
            }
            if !message.is_empty() {
                self.message_id = message;
            }
            if self.after_tool && !self.text.is_empty() {
                while self.text.ends_with(' ') {
                    self.text.pop();
                }
                if !self.text.ends_with("\n\n") {
                    self.text.push_str(if self.text.ends_with('\n') {
                        "\n"
                    } else {
                        "\n\n"
                    });
                }
            }
            self.after_tool = false;
            self.text.push_str(&chunk);
            return Self::TEXT;
        }
        if kind == "agent_thought_chunk" {
            let chunk = text_of(update.value("content"));
            if chunk.is_empty() {
                return Self::NONE;
            }
            self.thoughts.push_str(&chunk);
            return Self::TEXT;
        }
        if kind == "plan" {
            let mut entries = Vec::new();
            for v in array(update, "entries") {
                let e = v.to_object();
                let content = simplified(&string(&e, "content"));
                if !content.is_empty() {
                    entries.push(PlanEntry {
                        content,
                        status: string(&e, "status"),
                        priority: string(&e, "priority"),
                    });
                }
            }
            if entries == self.plan {
                return Self::NONE;
            }
            self.plan = entries;
            return Self::ACTIVITY;
        }
        if kind != "tool_call" && kind != "tool_call_update" {
            return Self::NONE;
        }

        let mut changed = Self::NONE;
        let id = string(update, "toolCallId");
        let title = simplified(&string(update, "title"));
        // (The status shows this call now: its title as it was.)
        let known_before = self.titles.get(&id).cloned().unwrap_or_default();
        let shown = !self.status.is_empty() && self.status == known_before;
        if !title.is_empty() {
            self.titles.insert(id.clone(), title);
        }
        if !self.text.is_empty() {
            self.after_tool = true;
        }
        let state = string(update, "status");
        let known = self.titles.get(&id).cloned().unwrap_or_default();
        let mut next = self.status.clone();
        if state == "completed" || state == "failed" {
            if shown {
                next.clear();
            }
        } else if kind == "tool_call" || state == "in_progress" || shown {
            next = known.clone();
        }
        if next != self.status {
            self.status = next;
            changed |= Self::STATUS;
        }

        // The call in the turn's list.
        let at = match self.tools.iter().position(|t| t.id == id) {
            Some(at) => at,
            None => {
                if id.is_empty() {
                    return changed;
                }
                self.tools.push(ToolCall {
                    id: id.clone(),
                    status: "pending".to_owned(),
                    ..ToolCall::default()
                });
                while self.tools.len() > MAX_TOOL_CALLS {
                    self.tools.remove(0);
                }
                self.tools.len() - 1
            }
        };
        let call = &mut self.tools[at];
        let before = call.clone();
        if !known.is_empty() {
            call.title = known;
        }
        if update.contains_key("kind") {
            call.kind = string(update, "kind");
        }
        if !state.is_empty() {
            call.status = state;
        }
        // (Claude Code's Bash and Agent: a command or a subagent that goes on after the call.)
        if object(update, "rawInput")
            .value("run_in_background")
            .to_bool()
        {
            call.background = true;
        }
        fn add_path(call: &mut ToolCall, path: String) {
            if !path.is_empty() && !call.paths.contains(&path) {
                call.paths.push(path);
            }
        }
        for v in array(update, "locations") {
            add_path(call, string(&v.to_object(), "path"));
        }
        if update.contains_key("content") {
            let mut texts: Vec<String> = Vec::new();
            for v in array(update, "content") {
                let c = v.to_object();
                let kind = string(&c, "type");
                if kind == "terminal" {
                    call.terminal = string(&c, "terminalId");
                } else if kind == "content" && !text_of(c.value("content")).is_empty() {
                    texts.push(text_of(c.value("content")));
                } else if kind == "diff" {
                    texts.push(string(&c, "path"));
                    add_path(call, string(&c, "path"));
                    if call.diff.is_none() {
                        call.diff = Some(Diff {
                            path: string(&c, "path"),
                            old_text: left(&string(&c, "oldText"), MAX_DIFF_CHARS).to_owned(),
                            new_text: left(&string(&c, "newText"), MAX_DIFF_CHARS).to_owned(),
                        });
                    }
                }
            }
            if !texts.is_empty() {
                call.output = tail(trimmed(&texts.join("\n")), MAX_TOOL_OUTPUT_CHARS);
            }
        }
        if call.output.is_empty() && update.value("rawOutput").is_string() {
            call.output = tail(trimmed(&string(update, "rawOutput")), MAX_TOOL_OUTPUT_CHARS);
        }
        if *call != before {
            changed |= Self::ACTIVITY;
        }
        changed
    }
}

/// What a session keeps between turns: its options, commands, usage.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SessionInfo {
    pub options: Vec<ConfigOption>,
    pub commands: Vec<Command>,
    pub usage: Usage,
    /// The agent's own name for the session ("" none).
    pub title: String,
}

impl SessionInfo {
    /// Reads one update of a session; true when something changed.
    pub fn apply(&mut self, update: &Object) -> bool {
        let kind = string(update, "sessionUpdate");
        let before = self.clone();
        match kind.as_str() {
            "config_option_update" => {
                let mut next = read_options(&obj([(
                    "configOptions",
                    update.value("configOptions").clone(),
                )]));
                // (The older modes and models stay where no option of their kind came.)
                for o in &self.options {
                    if o.via != Via::Config && !next.iter().any(|n| n.category == o.category) {
                        next.push(o.clone());
                    }
                }
                self.options = next;
            }
            "current_mode_update" => {
                let mode = string(update, "currentModeId");
                for o in &mut self.options {
                    if o.via == Via::Mode {
                        o.current = Value::from(mode.clone());
                    }
                }
            }
            "available_commands_update" => {
                self.commands.clear();
                for v in array(update, "availableCommands") {
                    let c = v.to_object();
                    let mut name = trimmed(&string(&c, "name")).to_owned();
                    while name.starts_with('/') {
                        name.remove(0);
                    }
                    if name.is_empty() || name.contains(' ') {
                        continue;
                    }
                    self.commands.push(Command {
                        name,
                        description: simplified(&string(&c, "description")),
                        hint: simplified(&string(&object(&c, "input"), "hint")),
                    });
                }
            }
            "usage_update" => {
                self.usage.used = update.value("used").to_double() as i64;
                self.usage.size = update.value("size").to_double() as i64;
                let cost = object(update, "cost");
                if cost.contains_key("amount") {
                    self.usage.cost = cost.value("amount").to_double();
                    self.usage.currency = string(&cost, "currency");
                }
            }
            "session_info_update" => {
                if update.value("title").is_string() {
                    self.title = simplified(&string(update, "title"));
                }
            }
            _ => return false,
        }
        *self != before
    }
}

// ---- reading the agent's messages ---------------------------------------------------------------------

/// A question of the agent as the user sees it (pure): its title (the call's, else one known from
/// the turn), what it would do, its options; `None` when it offers none.
pub fn read_permission(
    params: &Object,
    titles: &BTreeMap<String, String>,
    kinds: &BTreeMap<String, String>,
) -> Option<Permission> {
    let call = object(params, "toolCall");
    let call_id = string(&call, "toolCallId");
    let mut p = Permission {
        title: simplified(&string(&call, "title")),
        ..Permission::default()
    };
    if p.title.is_empty() {
        p.title = titles.get(&call_id).cloned().unwrap_or_default();
    }
    p.kind = string(&call, "kind");
    if p.kind.is_empty() {
        p.kind = kinds.get(&call_id).cloned().unwrap_or_default();
    }
    // A plan to approve (Claude Code's ExitPlanMode: `switch_mode`, the plan in its input).
    let plan = object(&call, "rawInput").value("plan").clone();
    if let Some(text) = plan.as_str()
        && !trimmed(text).is_empty()
    {
        p.plan = capped(trimmed(text), MAX_DETAIL_CHARS * 4);
    }
    let mut details: Vec<String> = Vec::new();
    for v in array(&call, "content") {
        let c = v.to_object();
        let kind = string(&c, "type");
        if kind == "diff" {
            details.push(format!("{}\n{}", string(&c, "path"), string(&c, "newText")));
            p.diffs.push(Diff {
                path: string(&c, "path"),
                old_text: left(&string(&c, "oldText"), MAX_DIFF_CHARS).to_owned(),
                new_text: left(&string(&c, "newText"), MAX_DIFF_CHARS).to_owned(),
            });
        } else if kind == "content" && !text_of(c.value("content")).is_empty() {
            details.push(text_of(c.value("content")));
        }
    }
    if !p.plan.is_empty() {
        details = vec![p.plan.clone()];
    } else if details.is_empty() {
        let input = call.value("rawInput");
        if let Some(o) = input.as_object()
            && !o.is_empty()
        {
            details.push(trimmed(&json::indented(o)).to_owned());
        } else if let Some(s) = input.as_str() {
            details.push(s.to_owned());
        }
    }
    p.details = capped(trimmed(&details.join("\n\n")), MAX_DETAIL_CHARS);
    for v in array(params, "options") {
        let o = v.to_object();
        let mut option = PermissionOption {
            id: string(&o, "optionId"),
            name: simplified(&string(&o, "name")),
            kind: string(&o, "kind"),
        };
        if option.id.is_empty() {
            continue;
        }
        if option.name.is_empty() {
            option.name = option.id.clone();
        }
        p.options.push(option);
    }
    if p.options.is_empty() {
        return None;
    }
    Some(p)
}

/// A tool call's input in words, for the approval card (docs/CODE.md "Approvals"): what the
/// agent says it does (`description`, a sentence), the command it would run on one line, its other
/// plain values as fields — never the raw JSON, which stays the card's Details.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct InputSummary {
    /// What it does, guessed from its keys: "execute" (a command), "edit" (a file's text), "read"
    /// (a path alone), "fetch" (a web address), "search" (a pattern), "" not known.
    pub action: String,
    /// The input's own description as a sentence ("" none).
    pub description: String,
    /// The command line ("" none): an array's words joined, quoted where needed.
    pub command: String,
    /// The other values, one line each: {name in words ("File path"), value}; at most
    /// [`MAX_INPUT_FIELDS`].
    pub fields: Vec<(String, String)>,
}

impl InputSummary {
    pub fn is_empty(&self) -> bool {
        self.description.is_empty() && self.command.is_empty() && self.fields.is_empty()
    }
}

/// "file_path", "filePath" → "File path".
fn key_words(key: &str) -> String {
    let mut out = String::new();
    let mut prev: Option<char> = None;
    for c in key.chars() {
        if c == '_' || c == '-' {
            out.push(' ');
        } else if c.is_uppercase() && prev.is_some_and(char::is_lowercase) {
            out.push(' ');
            out.extend(c.to_lowercase());
        } else {
            out.push(c);
        }
        prev = Some(c);
    }
    upper_first(&simplified(&out))
}

/// A word of a command line, quoted when it has a space or a quote.
fn shell_word(word: &str) -> String {
    if !word.is_empty() && !word.contains([' ', '\'', '"', '\t']) {
        return word.to_owned();
    }
    format!("'{}'", word.replace('\'', "'\\''"))
}

fn number15(v: f64) -> String {
    number_g(v, 15)
}

/// One line of a value: a text's first line (a longer one says how many lines it has).
fn value_line(v: &Value) -> String {
    match v {
        Value::Bool(b) => return if *b { "yes" } else { "no" }.to_owned(),
        Value::Integer(_) | Value::Double(_) => return number15(v.to_double()),
        Value::Array(items) => {
            let mut words: Vec<String> = Vec::new();
            for item in items {
                if let Some(s) = item.as_str() {
                    words.push(simplified(s));
                } else if item.is_double() {
                    words.push(number15(item.to_double()));
                } else {
                    return String::new();
                }
            }
            return capped(&words.join(", "), 200);
        }
        Value::String(_) => {}
        _ => return String::new(),
    }
    // (A text of several lines: its first one, "…" after it.)
    let text = trimmed(v.as_str().unwrap_or_default());
    if let Some(end) = text.find('\n') {
        return format!("{} …", capped(&simplified(&text[..end]), 200));
    }
    capped(&simplified(text), 200)
}

/// `describe_input` of a tool call's `rawInput` (pure): empty for anything but an object.
pub fn describe_input(value: &Value) -> InputSummary {
    let mut s = InputSummary::default();
    let Some(input) = value.as_object() else {
        return s;
    };
    let mut description_key = String::new();
    for key in ["description", "reason", "explanation"] {
        let d = simplified(&input.value(key).to_qstring());
        if !d.is_empty() {
            description_key = key.to_owned();
            s.description = capped(&d, 300);
            s.description = upper_first_if_lower(&s.description);
            break;
        }
    }
    let mut command_key = String::new();
    for key in ["command", "cmd", "commandLine"] {
        let c = input.value(key);
        if let Some(text) = c.as_str()
            && !trimmed(text).is_empty()
        {
            // (One line: a script's lines joined.)
            let t = trimmed(text).replace("\r\n", "\n");
            let lines: Vec<&str> = t.split('\n').filter(|l| !l.is_empty()).collect();
            s.command = simplified(&lines.join(" ; "));
        } else if let Some(items) = c.as_array()
            && !items.is_empty()
        {
            let words: Vec<String> = items
                .iter()
                .map(|w| match w.as_str() {
                    Some(t) => shell_word(t),
                    None => shell_word(&number15(w.to_double())),
                })
                .collect();
            s.command = words.join(" ");
        }
        if !s.command.is_empty() {
            s.command = capped(&s.command, 1000);
            command_key = key.to_owned();
            break;
        }
    }
    let has = |keys: &[&str]| keys.iter().any(|k| input.contains_key(k));
    if !s.command.is_empty() {
        s.action = "execute".to_owned();
    } else if has(&[
        "old_string",
        "new_string",
        "oldText",
        "newText",
        "content",
        "edits",
        "patch",
    ]) {
        s.action = "edit".to_owned();
    } else if has(&["url"]) {
        s.action = "fetch".to_owned();
    } else if has(&["pattern", "query"]) {
        s.action = "search".to_owned();
    } else if has(&["file_path", "path", "filePath", "notebook_path"]) {
        s.action = "read".to_owned();
    }
    // (A key order a person reads: the file first.)
    const FIRST: [&str; 7] = [
        "file_path",
        "filePath",
        "path",
        "notebook_path",
        "url",
        "pattern",
        "query",
    ];
    let mut keys: Vec<&str> = input.keys().collect();
    keys.sort_by_key(|k| FIRST.iter().position(|f| f == k).unwrap_or(FIRST.len()));
    for key in keys {
        if key == command_key || key == description_key {
            continue;
        }
        let line = value_line(input.value(key));
        if line.is_empty() {
            continue;
        }
        if s.fields.len() >= MAX_INPUT_FIELDS {
            break;
        }
        s.fields.push((key_words(key), line));
    }
    s
}

fn upper_first_if_lower(s: &str) -> String {
    match s.chars().next() {
        Some(c) if c.is_lowercase() => upper_first(s),
        _ => s.to_owned(),
    }
}

/// The agent's sign-in methods (initialize's authMethods).
pub fn read_auth_methods(methods: &Value) -> Vec<AuthMethod> {
    let mut out = Vec::new();
    for v in methods.items() {
        let o = v.to_object();
        let mut m = AuthMethod {
            id: string(&o, "id"),
            ..AuthMethod::default()
        };
        if m.id.is_empty() {
            continue;
        }
        m.name = simplified(&string(&o, "name"));
        if m.name.is_empty() {
            m.name = m.id.clone();
        }
        m.description = simplified(&string(&o, "description"));
        m.terminal = string(&o, "type") == "terminal";
        for a in array(&o, "args") {
            m.args.push(a.to_qstring());
        }
        out.push(m);
    }
    out
}
