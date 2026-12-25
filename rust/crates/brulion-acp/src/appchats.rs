//! The conversations the desktop app runs, followed and steered from another device
//! (`appchats.h`, docs/CODE.md "The computer's own turns on the phone", docs/CLI.md "AI agents for
//! other devices" → "The app's own conversations"): an AI agent the user started in the app on
//! the computer is seen on the phone as it works and steered from there: the question answered,
//! the turn stopped, the next message sent, queued or steered in.
//!
//! ```text
//! GET  chats?since=R&wait=S&path=P → RemoteChats: {revision, chats: [RemoteChat], detail?}
//! GET  chats/page?path=P           → {path, text}
//! GET  chats/picture?name=N        → the bytes of a picture sent to a conversation
//! POST chats/send   {path, text, mode: "" | "queue" | "steer", pictures?, id?} → {path}
//! POST chats/start  {project, text, partner?, worktree?, branch?, pictures?, id?} → {path}
//! POST chats/stop   {path}         → {stopped}
//! POST chats/answer {path, option} → {answered}
//! POST chats/option {path, option, value} → {path}
//! POST chats/resume {path}         → {resumed}
//! ```
//!
//! Pure: the types, their JSON (each side bounds what it takes), the device's requests over the
//! host's `Http` as remote.rs's.
//!
//! A message's `pictures` are PNG, JPEG, WebP or GIF files by their bytes
//! ([`remote_pictures_from_json`]); the app that runs the conversation keeps each among its
//! notebook's attachments under a name of its own ([`chat_picture_file_name`]) and names it in
//! the message ([`with_chat_pictures`]), so the page carries them and `chats/picture` gives
//! exactly those ([`is_chat_picture_path`]).
//!
//! The device gives a message an `id` of its own ([`is_message_id`]) and sends it again under the
//! same one when it does not know whether it arrived: the app takes an id once.

use brulion_host::{Http, HttpCallback};
use brulion_qt::{base64, percent_encoded, simplified};
use brulion_qtjson::{Object, Value, qt_double};
use brulion_qurl::Url;
use brulion_util::strings::utf16_len;
use brulion_util::unicode::to_lower;

use crate::codehost::MAX_REMOTE_PATH_CHARS;
use crate::json::{array, obj, object, string, strings};
use crate::remote::{
    Done, REMOTE_WAIT_SECONDS, RemoteError, RemoteErrorKind, device_address, remote_error_of,
    remote_request,
};
use crate::text::{left, tail_plain, trimmed};

/// What a request that answers with nothing but its error tells.
pub type DoneError = Box<dyn FnOnce(RemoteError)>;

/// The feature a host names (GET info's `features`) while the app on that computer shares its own
/// conversations.
pub const CHATS_FEATURE: &str = "chats";
/// The conversations one answer lists at most, the text of a live answer, a question's details and
/// a file's text in it, the messages waiting, the tool calls and steps of a plan.
pub const MAX_REMOTE_CHATS: usize = 50;
pub const MAX_LIVE_TEXT_CHARS: usize = 64 * 1024;
pub const MAX_LIVE_THOUGHTS_CHARS: usize = 2000;
pub const MAX_QUESTION_CHARS: usize = 16 * 1024;
pub const MAX_LIVE_WAITING: usize = 20;
pub const MAX_LIVE_TOOLS: usize = 100;
pub const MAX_LIVE_STEPS: usize = 50;
pub const MAX_QUESTION_OPTIONS: usize = 8;
/// A conversation that ended stays listed for this long (the device hears how it ended).
pub const RECENT_CHAT_MINUTES: i32 = 10;
/// The longest page chats/page gives (a longer one: 413).
pub const MAX_REMOTE_PAGE_BYTES: usize = 4 * 1024 * 1024;
/// The agent's options a detail lists at most, and the choices of one.
pub const MAX_LIVE_OPTIONS: usize = 20;
pub const MAX_OPTION_CHOICES: usize = 100;
/// The pictures one message takes at most: how many, the bytes of one, of all.
pub const MAX_REMOTE_PICTURES: usize = 8;
pub const MAX_REMOTE_PICTURE_BYTES: usize = 4 * 1024 * 1024;
pub const MAX_REMOTE_PICTURES_BYTES: usize = 8 * 1024 * 1024;
/// The partners one answer names at most.
pub const MAX_REMOTE_PARTNERS: usize = 16;

/// A value of the address's query (percent-encoded: a path's spaces, "&", "#" …).
fn query_value(value: &str) -> String {
    percent_encoded(value)
}

fn line(o: &Object, key: &str, max: usize) -> String {
    left(&simplified(&string(o, key)), max).to_owned()
}

fn text(o: &Object, key: &str, max: usize) -> String {
    left(&string(o, key), max).to_owned()
}

fn known_state(state: &str) -> bool {
    matches!(state, "running" | "queued" | "asking" | "failed" | "idle")
}

fn count(o: &Object, key: &str) -> i32 {
    let v = o.value(key).to_double();
    if (0.0..1e9).contains(&v) { v as i32 } else { 0 }
}

/// `text` cut to its last `max` characters (a surrogate pair kept whole): an answer's end; the flag
/// says whether anything was left out.
pub fn keep_end(text: &str, max: usize) -> (String, bool) {
    let cut = utf16_len(text) > max;
    if !cut {
        return (text.to_owned(), false);
    }
    (tail_plain(text, max), true)
}

/// A path a device may name: a page of the notebook's AI folder ("AI/….md"), relative, no "..".
pub fn is_remote_chat_path(path: &str) -> bool {
    if path.is_empty()
        || utf16_len(path) > MAX_REMOTE_PATH_CHARS
        || path.contains('\0')
        || path.contains('\\')
        || path.starts_with('/')
        || !brulion_qt::ends_with_ignoring_case(path, ".md")
        || !brulion_chat::in_folder(path)
    {
        return false;
    }
    path.split('/')
        .all(|part| !part.is_empty() && part != "." && part != "..")
}

/// A conversation of the app (its turn runs, waits, asks — or it ended lately).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RemoteChat {
    /// Its page in the notebook ("AI/2026-11-26 Popraw testy.md").
    pub path: String,
    /// Without its date.
    pub name: String,
    /// "acp:claude"
    pub partner: String,
    /// "Claude Code"
    pub partner_name: String,
    /// "running", "queued" (waits for the model on the computer), "asking" (waits for the user),
    /// "failed", "idle" (ended lately: `ended`).
    pub state: String,
    /// What it does now ("Reading „Dom”…"; "" none).
    pub status: String,
    /// Asking: the question's first line.
    pub question: String,
    /// Failed: why.
    pub failure: String,
    /// A thread of Code mode: the project's id ("" none), its worktree and branch.
    pub project: String,
    pub worktree: String,
    pub branch: String,
    /// The messages of its page there.
    pub messages: i32,
    /// Messages written while it runs, waiting for its turn to end.
    pub waiting: i32,
    /// They wait for chats/resume: the turn before them stopped or failed.
    pub held: bool,
    /// When its turn ended, ISO ("" one that runs).
    pub ended: String,
    /// The files its last turn changed there: a count, 0 none.
    pub changed: i32,
}

impl RemoteChat {
    pub fn active(&self) -> bool {
        matches!(self.state.as_str(), "running" | "queued" | "asking")
    }
}

/// What the agent asks the user (an AI agent's session/request_permission, or an extension's
/// choice).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RemoteChatQuestion {
    /// Its title (first line).
    pub text: String,
    /// The rest.
    pub details: String,
    /// The answers, as the app words them (one goes back: [`answer_remote_chat`]).
    pub options: Vec<String>,
    /// A plan it asks to approve (Markdown; "" none).
    pub plan: String,
    /// The file a change it asks for is about ("" none), its texts before and after.
    pub file: String,
    pub old_text: String,
    pub new_text: String,
}

impl RemoteChatQuestion {
    pub fn is_empty(&self) -> bool {
        self.options.is_empty()
    }
}

/// A tool call of the running turn.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RemoteChatTool {
    pub title: String,
    /// "pending", "in_progress", "completed", "failed"
    pub status: String,
    /// ACP's ("read", "edit", "execute" …; "" none).
    pub kind: String,
}

/// A step of a plan.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RemoteChatStep {
    pub content: String,
    /// "pending", "in_progress", "completed"
    pub status: String,
}

/// One value of one of the agent's options.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RemoteChatChoice {
    pub value: String,
    pub name: String,
    /// "" none.
    pub group: String,
}

/// One of the agent's options for the conversation (a model, a mode, a reasoning effort …), as the
/// app on the computer has it now.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RemoteChatOption {
    pub id: String,
    pub name: String,
    pub description: String,
    /// On or off ("true" / "false"), no choices.
    pub boolean: bool,
    /// Its value now.
    pub current: String,
    /// … in words.
    pub current_name: String,
    pub choices: Vec<RemoteChatChoice>,
}

/// A picture sent with a message: its file name ("photo.jpg") and bytes.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RemotePicture {
    pub name: String,
    pub data: Vec<u8>,
}

/// One conversation as it is now, in full (GET chats with `path`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RemoteChatDetail {
    pub path: String,
    /// As [`RemoteChat::state`] ("idle" for one that is not running).
    pub state: String,
    pub status: String,
    /// The answer being written (Markdown; its end when longer than [`MAX_LIVE_TEXT_CHARS`]).
    pub partial: String,
    pub partial_cut: bool,
    /// The end of what the model thinks meanwhile.
    pub thoughts: String,
    pub failure: String,
    pub tools: Vec<RemoteChatTool>,
    pub plan: Vec<RemoteChatStep>,
    pub question: RemoteChatQuestion,
    /// The messages waiting for its turn to end, oldest first.
    pub waiting: Vec<String>,
    /// … held: they go on with chats/resume (its turn stopped or failed).
    pub held: bool,
    /// Its agent's options ([] none: no agent, or none offered).
    pub options: Vec<RemoteChatOption>,
    pub messages: i32,
}

/// An AI partner of the app there: who a new conversation there may be with (chats/start's
/// `partner`), and how busy it is.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RemoteChatPartner {
    /// "acp:claude" (chatPartners' id; "" the app's assistant).
    pub id: String,
    /// "Claude Code"
    pub name: String,
    /// Its conversations whose turn runs, waits or asks there now.
    pub running: i32,
}

/// GET chats: the app's conversations now.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RemoteChats {
    /// Changes whenever anything of them changes (a long poll waits for a newer one).
    pub revision: i64,
    pub chats: Vec<RemoteChat>,
    pub detail: Option<RemoteChatDetail>,
    /// The app's partners (an app that names none: an older one, or one with no AI set up).
    pub agents: Vec<RemoteChatPartner>,
}

/// Put `value` under `key` unless it is empty.
fn put(o: &mut Object, key: &str, value: &str) {
    if !value.is_empty() {
        o.insert(key, value);
    }
}

impl RemoteChat {
    pub fn to_json(&self) -> Object {
        let mut o = obj([
            ("path", self.path.as_str().into()),
            ("name", self.name.as_str().into()),
            ("partner", self.partner.as_str().into()),
            ("partnerName", self.partner_name.as_str().into()),
            ("state", self.state.as_str().into()),
            ("messages", self.messages.into()),
        ]);
        put(&mut o, "status", &self.status);
        put(&mut o, "question", &self.question);
        put(&mut o, "failure", &self.failure);
        put(&mut o, "project", &self.project);
        put(&mut o, "worktree", &self.worktree);
        put(&mut o, "branch", &self.branch);
        put(&mut o, "ended", &self.ended);
        if self.waiting > 0 {
            o.insert("waiting", self.waiting);
        }
        if self.held {
            o.insert("held", true);
        }
        if self.changed > 0 {
            o.insert("changed", self.changed);
        }
        o
    }

    /// `None` for no conversation's path or an unknown state.
    pub fn from_json(o: &Object) -> Option<RemoteChat> {
        let path = string(o, "path");
        let state = string(o, "state");
        if !is_remote_chat_path(&path) || !known_state(&state) {
            return None;
        }
        let mut c = RemoteChat {
            name: line(o, "name", 200),
            partner: line(o, "partner", 200),
            partner_name: line(o, "partnerName", 200),
            status: line(o, "status", 200),
            question: line(o, "question", 500),
            failure: line(o, "failure", 2000),
            project: line(o, "project", 200),
            worktree: text(o, "worktree", MAX_REMOTE_PATH_CHARS),
            branch: line(o, "branch", 200),
            ended: line(o, "ended", 40),
            messages: count(o, "messages"),
            waiting: count(o, "waiting"),
            changed: count(o, "changed"),
            path,
            state,
            ..RemoteChat::default()
        };
        c.held = o.value("held").to_bool() && c.waiting > 0;
        if c.name.is_empty() {
            let last = c.path.rsplit('/').next().unwrap_or_default();
            c.name = last[..last.len().saturating_sub(3)].to_owned();
        }
        Some(c)
    }
}

impl RemoteChatQuestion {
    fn to_json(&self) -> Object {
        let mut q = obj([
            ("text", self.text.as_str().into()),
            ("options", strings(&self.options)),
        ]);
        put(&mut q, "details", &self.details);
        put(&mut q, "plan", &self.plan);
        if !self.file.is_empty() {
            q.insert(
                "diff",
                obj([
                    ("path", self.file.as_str().into()),
                    ("oldText", self.old_text.as_str().into()),
                    ("newText", self.new_text.as_str().into()),
                ]),
            );
        }
        q
    }

    /// Its question: none without options (at most [`MAX_QUESTION_OPTIONS`], none twice).
    fn from_json(q: &Object) -> RemoteChatQuestion {
        let mut question = RemoteChatQuestion::default();
        for v in array(q, "options") {
            let option = left(&simplified(&v.to_qstring()), 200).to_owned();
            if option.is_empty() || question.options.contains(&option) {
                continue;
            }
            question.options.push(option);
            if question.options.len() >= MAX_QUESTION_OPTIONS {
                break;
            }
        }
        if question.options.is_empty() {
            return question;
        }
        question.text = line(q, "text", 500);
        question.details = text(q, "details", MAX_QUESTION_CHARS);
        question.plan = text(q, "plan", MAX_LIVE_TEXT_CHARS);
        let diff = object(q, "diff");
        question.file = line(&diff, "path", MAX_REMOTE_PATH_CHARS);
        if !question.file.is_empty() {
            question.old_text = text(&diff, "oldText", MAX_LIVE_TEXT_CHARS);
            question.new_text = text(&diff, "newText", MAX_LIVE_TEXT_CHARS);
        }
        question
    }
}

impl RemoteChatOption {
    pub fn to_json(&self) -> Object {
        let mut o = obj([
            ("id", self.id.as_str().into()),
            ("name", self.name.as_str().into()),
            ("current", self.current.as_str().into()),
        ]);
        put(&mut o, "description", &self.description);
        put(&mut o, "currentName", &self.current_name);
        if self.boolean {
            o.insert("boolean", true);
        }
        if !self.choices.is_empty() {
            let choices: Vec<Value> = self
                .choices
                .iter()
                .map(|c| {
                    let mut choice = obj([
                        ("value", c.value.as_str().into()),
                        ("name", c.name.as_str().into()),
                    ]);
                    put(&mut choice, "group", &c.group);
                    Value::Object(choice)
                })
                .collect();
            o.insert("choices", Value::Array(choices));
        }
        o
    }

    /// `None` for an option without an id, or a non-boolean one without choices.
    pub fn from_json(o: &Object) -> Option<RemoteChatOption> {
        let mut option = RemoteChatOption {
            id: line(o, "id", 200),
            boolean: o.value("boolean").to_bool(),
            choices: choices_from_json(array(o, "choices")),
            ..RemoteChatOption::default()
        };
        if option.id.is_empty() || (!option.boolean && option.choices.is_empty()) {
            return None;
        }
        option.name = line(o, "name", 200);
        if option.name.is_empty() {
            option.name = option.id.clone();
        }
        option.description = line(o, "description", 500);
        option.current = line(o, "current", 200);
        option.current_name = line(o, "currentName", 200);
        Some(option)
    }
}

/// An option's choices: bounded, each with a value, none twice (a nameless one named by its value).
fn choices_from_json(list: &[Value]) -> Vec<RemoteChatChoice> {
    let mut choices: Vec<RemoteChatChoice> = Vec::new();
    for v in list {
        let c = v.to_object();
        let mut choice = RemoteChatChoice {
            value: line(&c, "value", 200),
            name: line(&c, "name", 200),
            group: line(&c, "group", 200),
        };
        if choice.value.is_empty() || choices.iter().any(|k| k.value == choice.value) {
            continue;
        }
        if choice.name.is_empty() {
            choice.name = choice.value.clone();
        }
        choices.push(choice);
        if choices.len() >= MAX_OPTION_CHOICES {
            break;
        }
    }
    choices
}

impl RemoteChatDetail {
    pub fn to_json(&self) -> Object {
        let mut o = obj([
            ("path", self.path.as_str().into()),
            ("state", self.state.as_str().into()),
            ("messages", self.messages.into()),
        ]);
        put(&mut o, "status", &self.status);
        put(&mut o, "partial", &self.partial);
        if self.partial_cut {
            o.insert("partialCut", true);
        }
        put(&mut o, "thoughts", &self.thoughts);
        put(&mut o, "failure", &self.failure);
        if self.held {
            o.insert("held", true);
        }
        if !self.tools.is_empty() {
            let tools: Vec<Value> = self
                .tools
                .iter()
                .map(|t| {
                    let mut tool = obj([
                        ("title", t.title.as_str().into()),
                        ("status", t.status.as_str().into()),
                    ]);
                    put(&mut tool, "kind", &t.kind);
                    Value::Object(tool)
                })
                .collect();
            o.insert("tools", Value::Array(tools));
        }
        if !self.plan.is_empty() {
            let plan: Vec<Value> = self
                .plan
                .iter()
                .map(|s| {
                    Value::Object(obj([
                        ("content", s.content.as_str().into()),
                        ("status", s.status.as_str().into()),
                    ]))
                })
                .collect();
            o.insert("plan", Value::Array(plan));
        }
        if !self.question.is_empty() {
            o.insert("question", self.question.to_json());
        }
        if !self.waiting.is_empty() {
            o.insert("waiting", strings(&self.waiting));
        }
        if !self.options.is_empty() {
            let options: Vec<Value> = self
                .options
                .iter()
                .map(|option| Value::Object(option.to_json()))
                .collect();
            o.insert("options", Value::Array(options));
        }
        o
    }

    /// `None` for no conversation's path or an unknown state.
    pub fn from_json(o: &Object) -> Option<RemoteChatDetail> {
        let path = string(o, "path");
        let state = string(o, "state");
        if !is_remote_chat_path(&path) || !known_state(&state) {
            return None;
        }
        let (partial, cut) = keep_end(&string(o, "partial"), MAX_LIVE_TEXT_CHARS);
        let mut d = RemoteChatDetail {
            status: line(o, "status", 200),
            partial,
            partial_cut: cut || o.value("partialCut").to_bool(),
            thoughts: keep_end(&string(o, "thoughts"), MAX_LIVE_THOUGHTS_CHARS).0,
            failure: line(o, "failure", 2000),
            messages: count(o, "messages"),
            path,
            state,
            ..RemoteChatDetail::default()
        };
        read_activity(o, &mut d);
        d.question = RemoteChatQuestion::from_json(&object(o, "question"));
        read_waiting_and_options(o, &mut d);
        Some(d)
    }
}

/// The detail's tool calls and plan steps (each with its words; bounded).
fn read_activity(o: &Object, d: &mut RemoteChatDetail) {
    for v in array(o, "tools") {
        let t = v.to_object();
        let tool = RemoteChatTool {
            title: line(&t, "title", 300),
            status: line(&t, "status", 20),
            kind: line(&t, "kind", 20),
        };
        if tool.title.is_empty() {
            continue;
        }
        d.tools.push(tool);
        if d.tools.len() >= MAX_LIVE_TOOLS {
            break;
        }
    }
    for v in array(o, "plan") {
        let s = v.to_object();
        let step = RemoteChatStep {
            content: line(&s, "content", 500),
            status: line(&s, "status", 20),
        };
        if step.content.is_empty() {
            continue;
        }
        d.plan.push(step);
        if d.plan.len() >= MAX_LIVE_STEPS {
            break;
        }
    }
}

/// The messages waiting (held or not) and the agent's options.
fn read_waiting_and_options(o: &Object, d: &mut RemoteChatDetail) {
    for v in array(o, "waiting") {
        let message = left(&v.to_qstring(), 4000).to_owned();
        if trimmed(&message).is_empty() {
            continue;
        }
        d.waiting.push(message);
        if d.waiting.len() >= MAX_LIVE_WAITING {
            break;
        }
    }
    d.held = o.value("held").to_bool() && !d.waiting.is_empty();
    for v in array(o, "options") {
        let Some(option) = RemoteChatOption::from_json(&v.to_object()) else {
            continue;
        };
        if d.options.iter().any(|k| k.id == option.id) {
            continue;
        }
        d.options.push(option);
        if d.options.len() >= MAX_LIVE_OPTIONS {
            break;
        }
    }
}

impl RemoteChats {
    /// Bounded, odd entries dropped (no path, a path twice, not a conversation's page; a partner
    /// without an id or named twice); `None` for no revision.
    pub fn from_json(o: &Object) -> Option<RemoteChats> {
        let revision = o.value("revision");
        if !revision.is_double() || revision.to_double() < 0.0 {
            return None;
        }
        let mut chats = RemoteChats {
            revision: revision.to_double() as i64,
            ..RemoteChats::default()
        };
        let mut seen: Vec<String> = Vec::new();
        for v in array(o, "chats") {
            let Some(c) = RemoteChat::from_json(&v.to_object()) else {
                continue;
            };
            let key = to_lower(&c.path);
            if seen.contains(&key) {
                continue;
            }
            seen.push(key);
            chats.chats.push(c);
            if chats.chats.len() >= MAX_REMOTE_CHATS {
                break;
            }
        }
        if let Some(detail) = o.value("detail").as_object() {
            chats.detail = RemoteChatDetail::from_json(detail);
        }
        let mut partners: Vec<String> = Vec::new();
        for v in array(o, "agents") {
            let a = v.to_object();
            let mut agent = RemoteChatPartner {
                id: line(&a, "id", 100),
                name: line(&a, "name", 200),
                running: count(&a, "running"),
            };
            // ("" is an id: the app's assistant.)
            if !a.value("id").is_string() || partners.contains(&agent.id) {
                continue;
            }
            partners.push(agent.id.clone());
            if agent.name.is_empty() {
                agent.name = if agent.id.is_empty() {
                    "Assistant".to_owned()
                } else {
                    agent.id.clone()
                };
            }
            chats.agents.push(agent);
            if chats.agents.len() >= MAX_REMOTE_PARTNERS {
                break;
            }
        }
        Some(chats)
    }

    pub fn to_json(&self) -> Object {
        let list: Vec<Value> = self
            .chats
            .iter()
            .map(|c| Value::Object(c.to_json()))
            .collect();
        let mut o = obj([
            ("revision", qt_double(self.revision as f64)),
            ("chats", Value::Array(list)),
        ]);
        if let Some(detail) = &self.detail {
            o.insert("detail", detail.to_json());
        }
        if !self.agents.is_empty() {
            let partners: Vec<Value> = self
                .agents
                .iter()
                .map(|a| {
                    let mut p = obj([
                        ("id", a.id.as_str().into()),
                        ("name", a.name.as_str().into()),
                    ]);
                    if a.running > 0 {
                        p.insert("running", a.running);
                    }
                    Value::Object(p)
                })
                .collect();
            o.insert("agents", Value::Array(partners));
        }
        o
    }
}

/// chats/send's and chats/start's `pictures`.
pub fn pictures_json(pictures: &[RemotePicture]) -> Vec<Value> {
    pictures
        .iter()
        .map(|p| {
            Value::Object(obj([
                ("name", p.name.as_str().into()),
                ("data", base64::encode(&p.data).into()),
            ]))
        })
        .collect()
}

/// One picture of chats/send's `pictures`.
fn picture_from_json(value: &Value) -> Result<RemotePicture, String> {
    let o = value.to_object();
    let data = o.value("data");
    // (Only its file name: whatever folders it names.)
    let full = string(&o, "name");
    let name = trimmed(
        full.rsplit('/')
            .next()
            .unwrap_or_default()
            .rsplit('\\')
            .next()
            .unwrap_or_default(),
    );
    if !value.is_object() || name.is_empty() || !is_remote_picture_name(name) {
        return Err(
            "each picture is {name, data}: the file name of a PNG, JPEG, WebP or GIF picture"
                .to_owned(),
        );
    }
    // (Base64 of MAX_REMOTE_PICTURE_BYTES at most: refused before it is decoded.)
    let too_long = match data.as_str() {
        Some(s) => utf16_len(s) > MAX_REMOTE_PICTURE_BYTES.div_ceil(3) * 4,
        None => true,
    };
    if too_long {
        return Err(format!(
            "a picture's data is base64 of {MAX_REMOTE_PICTURE_BYTES} bytes at most"
        ));
    }
    let decoded = base64::decode_strict(data.to_qstring().as_bytes());
    let Some(bytes) = decoded.filter(|b| !b.is_empty() && b.len() <= MAX_REMOTE_PICTURE_BYTES)
    else {
        return Err(format!(
            "a picture's data is base64 of its bytes, {MAX_REMOTE_PICTURE_BYTES} at most"
        ));
    };
    // (A picture by its bytes, whatever its name says: a page or a drawing called "a.png" is none.)
    let Some(format) = picture_format(&bytes) else {
        return Err("a picture is a PNG, JPEG, WebP or GIF file".to_owned());
    };
    Ok(RemotePicture {
        name: named_after_format(name, format),
        data: bytes,
    })
}

/// A format of a message's pictures: the extensions of its files (the first one written for a
/// name that says another format) and its MIME type.
struct PictureFormat {
    extensions: &'static [&'static str],
    mime: &'static str,
}

const PICTURE_FORMATS: [PictureFormat; 4] = [
    PictureFormat {
        extensions: &[".png"],
        mime: "image/png",
    },
    PictureFormat {
        extensions: &[".jpg", ".jpeg"],
        mime: "image/jpeg",
    },
    PictureFormat {
        extensions: &[".gif"],
        mime: "image/gif",
    },
    PictureFormat {
        extensions: &[".webp"],
        mime: "image/webp",
    },
];

/// The format the bytes are of, by their signature (`None`: none a message takes).
fn picture_format(data: &[u8]) -> Option<&'static PictureFormat> {
    let at = |offset: usize, signature: &[u8]| {
        data.get(offset..offset + signature.len()) == Some(signature)
    };
    let index = if at(0, b"\x89PNG\r\n\x1a\n") {
        0
    } else if at(0, b"\xff\xd8\xff") {
        1
    } else if at(0, b"GIF87a") || at(0, b"GIF89a") {
        2
    } else if at(0, b"RIFF") && at(8, b"WEBP") {
        3
    } else {
        return None;
    };
    Some(&PICTURE_FORMATS[index])
}

/// Whether the file name is one of a picture a message takes (PNG, JPEG, WebP, GIF; any case).
fn is_remote_picture_name(name: &str) -> bool {
    let ext = brulion_util::paths::extension(name);
    PICTURE_FORMATS
        .iter()
        .any(|f| f.extensions.contains(&ext.as_str()))
}

/// `name` as it is when its extension says `format`, else with the format's own extension.
fn named_after_format(name: &str, format: &PictureFormat) -> String {
    let ext = brulion_util::paths::extension(name);
    if format.extensions.contains(&ext.as_str()) {
        return name.to_owned();
    }
    let stem = &name[..name.len() - ext.len()];
    format!("{stem}{}", format.extensions[0])
}

/// The MIME type of a picture a message takes, by its bytes ("image/png", "image/jpeg",
/// "image/gif", "image/webp"); `None` for anything else — an SVG drawing, a page, a BMP ….
pub fn remote_picture_mime(data: &[u8]) -> Option<&'static str> {
    picture_format(data).map(|f| f.mime)
}

/// The hexadecimal digits of a conversation's picture's token ([`chat_picture_file_name`]).
pub const CHAT_PICTURE_TOKEN_CHARS: usize = 16;
const CHAT_PICTURE_PREFIX: &str = "chat-";

/// The file name a picture sent to a conversation is stored under among the notebook's
/// attachments: "chat-<token>-<name>", `token` being [`CHAT_PICTURE_TOKEN_CHARS`] random
/// hexadecimal digits (lower case) — who knows the name has read the conversation — and `name`
/// the picture's own, without what a file's name may not hold.
pub fn chat_picture_file_name(token: &str, name: &str) -> String {
    let ext = brulion_util::paths::extension(name);
    // (A conversation's page writes a reminder — "⏰ …", "(@…)" — as code: a name that looks like
    // one would not come back from the page as it went in.)
    let own: String = name[..name.len() - ext.len()]
        .chars()
        .filter(|c| !matches!(c, '⏰' | '@' | '`'))
        .collect();
    let clean = brulion_util::paths::sanitize_file_name(&own);
    let stem = clean.trim_matches(|c: char| c == '.' || c.is_whitespace());
    let stem = if stem.is_empty() { "picture" } else { stem };
    format!(
        "{CHAT_PICTURE_PREFIX}{token}-{}{ext}",
        stem.replace("..", ".")
    )
}

/// Whether `path` — a file in the notebook, as the notebook names it — is a picture sent to a
/// conversation: a name of [`chat_picture_file_name`] with a picture's extension, in folders that
/// are not hidden. Only such a file is given to a device that reads a conversation.
pub fn is_chat_picture_path(path: &str) -> bool {
    if path.is_empty()
        || path
            .chars()
            .any(|c| c.is_control() || matches!(c, '\\' | '[' | ']' | '|'))
        || path
            .split('/')
            .any(|part| part.is_empty() || part.starts_with('.'))
    {
        return false;
    }
    let name = brulion_util::paths::basename(path);
    let Some(rest) = name.strip_prefix(CHAT_PICTURE_PREFIX) else {
        return false;
    };
    let Some((token, own)) = rest.split_once('-') else {
        return false;
    };
    token.len() == CHAT_PICTURE_TOKEN_CHARS
        && token
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        && is_remote_picture_name(own)
        && own.len() > brulion_util::paths::extension(own).len()
}

/// A conversation's picture as its message shows it: on a line of its own.
pub fn chat_picture_embed(path: &str) -> String {
    format!("![[{path}]]")
}

/// The picture of a line that is [`chat_picture_embed`] and nothing else.
fn chat_picture_of_line(line: &str) -> Option<&str> {
    let path = line.trim().strip_prefix("![[")?.strip_suffix("]]")?;
    is_chat_picture_path(path).then_some(path)
}

/// A message's text with its pictures after it, each on a line of its own.
pub fn with_chat_pictures<S: AsRef<str>>(text: &str, pictures: &[S]) -> String {
    let mut out = text.trim().to_owned();
    for (i, path) in pictures.iter().enumerate() {
        if i > 0 {
            out.push('\n');
        } else if !out.is_empty() {
            out.push_str("\n\n");
        }
        out.push_str(&chat_picture_embed(path.as_ref()));
    }
    out
}

/// A message's text without its pictures' lines, and the pictures in their order
/// ([`with_chat_pictures`] undone). A text without any stays as it is, byte for byte.
pub fn split_chat_pictures(text: &str) -> (String, Vec<String>) {
    let mut pictures = Vec::new();
    let mut rest = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        match chat_picture_of_line(line) {
            Some(path) => pictures.push(path.to_owned()),
            None => rest.push_str(line),
        }
    }
    if pictures.is_empty() {
        return (text.to_owned(), pictures);
    }
    rest.truncate(rest.trim_end().len());
    (rest, pictures)
}

/// A conversation's picture's own name ("assets/chat-<token>-photo.jpg" → "photo.jpg"); any other
/// file's name as it is.
pub fn chat_picture_display_name(path: &str) -> String {
    let name = brulion_util::paths::basename(path);
    if is_chat_picture_path(path)
        && let Some((_, own)) = name[CHAT_PICTURE_PREFIX.len()..].split_once('-')
    {
        return own.to_owned();
    }
    name.to_owned()
}

/// Each picture of the list (all taken, [`MAX_REMOTE_PICTURES_BYTES`] at most in all).
fn pictures_of(list: &[Value]) -> Result<Vec<RemotePicture>, String> {
    let mut pictures = Vec::new();
    let mut total = 0usize;
    for v in list {
        let picture = picture_from_json(v)?;
        total += picture.data.len();
        if total > MAX_REMOTE_PICTURES_BYTES {
            return Err(format!(
                "the pictures are {MAX_REMOTE_PICTURES_BYTES} bytes at most in all"
            ));
        }
        pictures.push(picture);
    }
    Ok(pictures)
}

/// chats/send's and chats/start's `pictures` read where they come in: `Err` (why) for anything but
/// a list of at most [`MAX_REMOTE_PICTURES`] pictures — each the file name of a PNG, JPEG, WebP or
/// GIF picture (its folders dropped) and the bytes of one in base64 (told by their signature, the
/// name's extension set to theirs), [`MAX_REMOTE_PICTURE_BYTES`] at most,
/// [`MAX_REMOTE_PICTURES_BYTES`] in all. Undefined or null: none.
pub fn remote_pictures_from_json(value: &Value) -> Result<Vec<RemotePicture>, String> {
    if value.is_undefined() || value.is_null() {
        return Ok(Vec::new());
    }
    match value.as_array() {
        None => Err("pictures is a list".to_owned()),
        Some(list) if list.len() > MAX_REMOTE_PICTURES => {
            Err(format!("{MAX_REMOTE_PICTURES} pictures at most"))
        }
        Some(list) => pictures_of(list),
    }
}

/// The shortest and the longest id a device may give a message it sends.
pub const MIN_MESSAGE_ID_CHARS: usize = 8;
pub const MAX_MESSAGE_ID_CHARS: usize = 64;

/// Whether `id` may be a message's (chats/send's, chats/start's and a new worktree's `id`): ASCII
/// letters, digits, "-" and "_", [`MIN_MESSAGE_ID_CHARS`] to [`MAX_MESSAGE_ID_CHARS`] of them.
pub fn is_message_id(id: &str) -> bool {
    (MIN_MESSAGE_ID_CHARS..=MAX_MESSAGE_ID_CHARS).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// How a message goes to a conversation whose turn runs: refused (409 busy), after it ("queue"),
/// ahead of what waits, now ("steer": as T3 Code's steer).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SendMode {
    #[default]
    Now,
    Queue,
    Steer,
}

/// What a POST that answers with an object tells.
fn post_callback(done: DoneError) -> HttpCallback {
    Box::new(move |result| done(remote_error_of(&result, None)))
}

/// GET chats?since=&wait=&path=: an answer at once when the host's revision is past `since` (-1:
/// always at once), else when it changes, `wait_seconds` (≤ [`REMOTE_WAIT_SECONDS`]) at most.
/// `device`: a device that publishes through the host (devices.rs; "" the host's own app) — the
/// chats/… POSTs name it with "device" in their body.
#[allow(clippy::too_many_arguments)]
pub fn fetch_remote_chats(
    http: &dyn Http,
    base: &Url,
    token: &str,
    since: i64,
    wait_seconds: i32,
    path: &str,
    done: Done<RemoteChats>,
    device: &str,
) {
    let wait = wait_seconds.clamp(0, REMOTE_WAIT_SECONDS);
    let mut endpoint = format!("chats?since={since}&wait={wait}");
    if !path.is_empty() {
        endpoint.push_str("&path=");
        endpoint.push_str(&query_value(path));
    }
    let address = if device.is_empty() {
        base.clone()
    } else {
        device_address(base, device)
    };
    let mut request = remote_request("GET", &address, &endpoint, token, None);
    request.timeout_ms += wait as u32 * 1000; // (the long poll's own wait)
    http.send(
        request,
        Box::new(move |result| {
            let mut o = Object::new();
            let mut e = remote_error_of(&result, Some(&mut o));
            let mut chats = RemoteChats::default();
            if !e.failed() {
                match RemoteChats::from_json(&o) {
                    Some(read) => chats = read,
                    None => {
                        e = RemoteError::new(
                            RemoteErrorKind::Malformed,
                            e.status,
                            "",
                            "no revision in the answer",
                        );
                    }
                }
            }
            done(chats, e);
        }),
    );
}

/// GET chats/page?path=: the conversation's page there.
pub fn fetch_remote_chat_page(
    http: &dyn Http,
    base: &Url,
    token: &str,
    path: &str,
    done: Done<String>,
) {
    let request = remote_request(
        "GET",
        base,
        &format!("chats/page?path={}", query_value(path)),
        token,
        None,
    );
    http.send(
        request,
        Box::new(move |result| {
            let mut o = Object::new();
            let mut e = remote_error_of(&result, Some(&mut o));
            let mut page = String::new();
            if !e.failed() {
                if o.value("text").is_string() {
                    page = string(&o, "text");
                } else {
                    e = RemoteError::new(
                        RemoteErrorKind::Malformed,
                        e.status,
                        "",
                        "no text in the answer",
                    );
                }
            }
            done(page, e);
        }),
    );
}

/// POST `endpoint` with `body`; `done` gets the host's error (none: it was done).
fn post(http: &dyn Http, base: &Url, token: &str, endpoint: &str, body: &Object, done: DoneError) {
    http.send(
        remote_request("POST", base, endpoint, token, Some(body)),
        post_callback(done),
    );
}

/// POST chats/send (with `pictures`, none: []).
#[allow(clippy::too_many_arguments)]
pub fn send_remote_chat(
    http: &dyn Http,
    base: &Url,
    token: &str,
    path: &str,
    message: &str,
    mode: SendMode,
    pictures: &[RemotePicture],
    done: DoneError,
) {
    let mut body = obj([("path", path.into()), ("text", message.into())]);
    match mode {
        SendMode::Queue => body.insert("mode", "queue"),
        SendMode::Steer => body.insert("mode", "steer"),
        SendMode::Now => {}
    }
    if !pictures.is_empty() {
        body.insert("pictures", Value::Array(pictures_json(pictures)));
    }
    post(http, base, token, "chats/send", &body, done);
}

/// POST chats/start: a new thread of `project` in the app there ("" worktree: the project's
/// folder); `done` gets its page's path.
#[allow(clippy::too_many_arguments)]
pub fn start_remote_thread(
    http: &dyn Http,
    base: &Url,
    token: &str,
    project: &str,
    message: &str,
    partner: &str,
    worktree: &str,
    branch: &str,
    pictures: &[RemotePicture],
    done: Done<String>,
) {
    let mut body = obj([("project", project.into()), ("text", message.into())]);
    for (key, value) in [
        ("partner", partner),
        ("worktree", worktree),
        ("branch", branch),
    ] {
        if !value.is_empty() {
            body.insert(key, value);
        }
    }
    if !pictures.is_empty() {
        body.insert("pictures", Value::Array(pictures_json(pictures)));
    }
    http.send(
        remote_request("POST", base, "chats/start", token, Some(&body)),
        Box::new(move |result| {
            let mut o = Object::new();
            let mut e = remote_error_of(&result, Some(&mut o));
            let path = string(&o, "path");
            if !e.failed() && !is_remote_chat_path(&path) {
                e = RemoteError::new(
                    RemoteErrorKind::Malformed,
                    e.status,
                    "",
                    "no conversation in the answer",
                );
            }
            done(if e.failed() { String::new() } else { path }, e);
        }),
    );
}

/// POST chats/stop.
pub fn stop_remote_chat(http: &dyn Http, base: &Url, token: &str, path: &str, done: DoneError) {
    post(
        http,
        base,
        token,
        "chats/stop",
        &obj([("path", path.into())]),
        done,
    );
}

/// POST chats/answer.
pub fn answer_remote_chat(
    http: &dyn Http,
    base: &Url,
    token: &str,
    path: &str,
    option: &str,
    done: DoneError,
) {
    let body = obj([("path", path.into()), ("option", option.into())]);
    post(http, base, token, "chats/answer", &body, done);
}

/// POST chats/option: the agent's option `option` of the conversation set to `value` (a choice's
/// value; "true" / "false" for one that is boolean).
pub fn set_remote_chat_option(
    http: &dyn Http,
    base: &Url,
    token: &str,
    path: &str,
    option: &str,
    value: &str,
    done: DoneError,
) {
    let body = obj([
        ("path", path.into()),
        ("option", option.into()),
        ("value", value.into()),
    ]);
    post(http, base, token, "chats/option", &body, done);
}

/// POST `endpoint` (chats/stop, chats/answer, chats/option, chats/resume) with `body`, as the
/// functions above do: `done` gets the host's error (none: it was done).
pub fn post_remote_chat(
    http: &dyn Http,
    base: &Url,
    token: &str,
    endpoint: &str,
    body: &Object,
    done: DoneError,
) {
    post(http, base, token, endpoint, body, done);
}

/// POST chats/resume: its held messages go on.
pub fn resume_remote_chat(http: &dyn Http, base: &Url, token: &str, path: &str, done: DoneError) {
    post(
        http,
        base,
        token,
        "chats/resume",
        &obj([("path", path.into())]),
        done,
    );
}
