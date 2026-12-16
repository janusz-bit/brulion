//! Remote-control & MCP chat protocol dispatcher (`src/app/shell/chatcontrol.{h,cpp}`).
//!
//! Handles all 18 chat methods used by CLI/MCP tools, other devices, and tunneled remote agents:
//! `chats`, `chatRead`, `chatStart`, `chatSend`, `chatWait`, `chatStop`, `chatPartners`,
//! `chatSchedules`, `chatScheduleAdd`, `chatScheduleSet`, `chatScheduleRemove`,
//! `chatScheduleRun`, `chatRequestSecret`, `chatNotify`, `chatLive`, `chatAnswer`,
//! `chatOption`, `chatResume`.
//!
//! Pure single-threaded state machine: async calls (`chatWait`, `chatLive`, `chatRequestSecret`)
//! return `ControlCall::Pending(id)` and complete via [`ControlEvent::Resolved`] drained from
//! [`ChatControl::take_events`], driven by [`ChatControl::tick`].

use std::collections::HashMap;

use brulion_acp::{RemoteChats, remote_pictures_from_json};
use brulion_chat::{Role, parse as parse_chat, preview};
use brulion_qt::{eq_ignoring_case, left, simplified};
use brulion_qtjson::{Object, Value};
use brulion_secretdrop::SecretFs;
use brulion_util::paths::strip_markdown_extension;
use brulion_util::strings::utf16_len;
use brulion_util::unicode::to_lower;

use crate::chats::{WorkspaceChats, is_aside};
use crate::host::{ChatHost, ChatNotification, NotebookHost};
use crate::lineage::is_conversation_path;
use crate::schedules::ScheduleFields;
use crate::secrets::{ChatSecrets, DEFAULT_WAIT_MS, SecretReply, SecretRequest};

/// Error codes matching `ipc/controlprotocol.h`.
pub const ERR_NOT_READY: &str = "not_ready";
pub const ERR_NOT_FOUND: &str = "not_found";
pub const ERR_AMBIGUOUS: &str = "ambiguous_ref";
pub const ERR_BAD_PARAMS: &str = "bad_params";
pub const ERR_REFUSED: &str = "refused";
pub const ERR_BUSY: &str = "busy";
pub const ERR_TIMEOUT: &str = "timeout";
pub const ERR_FAILED: &str = "failed";
pub const ERR_NO_QUESTION: &str = "no_question";
pub const ERR_BAD_OPTION: &str = "bad_option";
pub const ERR_BAD_PICTURES: &str = "bad_pictures";
pub const ERR_NOT_HELD: &str = "not_held";

/// Longest partial answer returned by `chatRead` / `chatWait`.
pub const MAX_PARTIAL_CHARS: usize = 4000;
/// Default `chatWait` timeout (120 seconds).
pub const DEFAULT_CHAT_WAIT_MS: i64 = 120_000;
/// Maximum `chatWait` timeout (600 seconds).
pub const MAX_CHAT_WAIT_MS: i64 = 600_000;
/// Maximum `chatLive` long-poll wait (25 seconds).
pub const MAX_LIVE_WAIT_SECONDS: i32 = 25;
/// Maximum `chatNotify` notifications per caller per rolling minute.
pub const MAX_NOTIFY_PER_MINUTE: usize = 5;

/// All 18 method names handled by [`ChatControl`].
pub const METHODS: [&str; 18] = [
    "chats",
    "chatRead",
    "chatStart",
    "chatSend",
    "chatWait",
    "chatStop",
    "chatPartners",
    "chatSchedules",
    "chatScheduleAdd",
    "chatScheduleSet",
    "chatScheduleRemove",
    "chatScheduleRun",
    "chatRequestSecret",
    "chatNotify",
    "chatLive",
    "chatAnswer",
    "chatOption",
    "chatResume",
];

/// Identity & scope of the caller invoking a chat control method.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Caller {
    /// Human-readable agent/client label (`""` for user/CLI).
    pub agent: String,
    /// When non-empty, this caller is an agent running in `conversation` (restricts access to
    /// its own conversation and its descendants).
    pub conversation: String,
}

impl Caller {
    /// Whether this caller is scoped to a specific parent conversation.
    pub fn is_scoped(&self) -> bool {
        !self.conversation.is_empty()
    }
}

/// Completed reply of a [`ChatControl::handle`] invocation.
#[derive(Debug, Clone, PartialEq)]
pub enum ControlReply {
    Ok(Object),
    Err {
        code: String,
        message: String,
        details: Object,
    },
}

impl ControlReply {
    pub fn ok(result: Object) -> Self {
        Self::Ok(result)
    }

    pub fn err(code: &str, message: impl Into<String>, details: Object) -> Self {
        Self::Err {
            code: code.to_owned(),
            message: message.into(),
            details,
        }
    }

    pub fn is_ok(&self) -> bool {
        matches!(self, Self::Ok(_))
    }
}

/// Return value of [`ChatControl::handle`]: either answered synchronously or pending an async event.
#[derive(Debug, Clone, PartialEq)]
pub enum ControlCall {
    Immediate(ControlReply),
    Pending(u64),
}

/// Async completion event emitted by [`ChatControl`].
#[derive(Debug, Clone, PartialEq)]
pub enum ControlEvent {
    Resolved { id: u64, reply: ControlReply },
}

#[derive(Debug)]
struct PendingWait {
    id: u64,
    path: String,
    deadline_ms: i64,
}

#[derive(Debug)]
struct PendingLive {
    id: u64,
    since: i64,
    detail_path: String,
    deadline_ms: i64,
}

/// Resolution result for a user-supplied conversation reference (`path` or title fragment).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResolveResult {
    Found(String),
    NotFound,
    Ambiguous(Vec<String>),
}

fn details_with(pairs: &[(&str, &str)]) -> Object {
    let mut o = Object::new();
    for &(k, v) in pairs {
        o.insert(k, v);
    }
    o
}

/// Dispatcher for all 18 chat remote-control methods.
#[derive(Debug, Default)]
pub struct ChatControl {
    next_id: u64,
    waits: Vec<PendingWait>,
    lives: Vec<PendingLive>,
    /// secret request id (from ChatSecrets) -> control call id
    secret_calls: HashMap<u64, u64>,
    /// caller key -> monotonic timestamps (ms) of notifications sent in the last minute
    notify_times: HashMap<String, Vec<u64>>,
    events: Vec<ControlEvent>,
}

impl ChatControl {
    /// Creates a new dispatcher.
    pub fn new() -> Self {
        Self {
            next_id: 1,
            waits: Vec::new(),
            lives: Vec::new(),
            secret_calls: HashMap::new(),
            notify_times: HashMap::new(),
            events: Vec::new(),
        }
    }

    /// Whether `method` is one of the 18 chat control methods.
    pub fn handles(method: &str) -> bool {
        METHODS.contains(&method)
    }

    /// Drains async completion events.
    pub fn take_events(&mut self) -> Vec<ControlEvent> {
        std::mem::take(&mut self.events)
    }

    /// Resolves a conversation path or title fragment against the notebook's `AI/` folder.
    pub fn resolve(reference: &str, host: &dyn NotebookHost) -> ResolveResult {
        let trimmed = reference.trim();
        if trimmed.is_empty() {
            return ResolveResult::NotFound;
        }
        // Exact path match (with or without `.md`).
        let with_md = if brulion_qt::ends_with_ignoring_case(trimmed, ".md") {
            trimmed.to_owned()
        } else {
            format!("{trimmed}.md")
        };
        if is_conversation_path(&with_md) && host.exists(&with_md) {
            return ResolveResult::Found(with_md);
        }

        let needle = to_lower(strip_markdown_extension(trimmed));
        let mut exact = Vec::new();
        let mut partial = Vec::new();
        for file in host.files() {
            if !is_conversation_path(&file) {
                continue;
            }
            let stem = to_lower(strip_markdown_extension(&file));
            let base = to_lower(brulion_util::paths::page_title(&file));
            if stem == needle || base == needle {
                exact.push(file);
            } else if stem.contains(&needle) || base.contains(&needle) {
                partial.push(file);
            }
        }
        if exact.len() == 1 {
            return ResolveResult::Found(exact.remove(0));
        }
        if exact.len() > 1 {
            exact.sort();
            return ResolveResult::Ambiguous(exact);
        }
        if partial.len() == 1 {
            return ResolveResult::Found(partial.remove(0));
        }
        if partial.len() > 1 {
            partial.sort();
            return ResolveResult::Ambiguous(partial);
        }
        ResolveResult::NotFound
    }

    /// Dispatches one remote-control call.
    pub fn handle<F: SecretFs>(
        &mut self,
        method: &str,
        params: &Object,
        caller: &Caller,
        chats: &mut WorkspaceChats,
        secrets: &mut ChatSecrets<F>,
        host: &mut dyn ChatHost,
    ) -> ControlCall {
        match method {
            "chats" => ControlCall::Immediate(self.handle_chats(params, caller, chats, host)),
            "chatRead" => ControlCall::Immediate(self.handle_read(params, caller, chats, host)),
            "chatStart" => ControlCall::Immediate(self.handle_start(params, caller, chats, host)),
            "chatSend" => ControlCall::Immediate(self.handle_send(params, caller, chats, host)),
            "chatWait" => self.handle_wait(params, caller, chats, host),
            "chatStop" => ControlCall::Immediate(self.handle_stop(params, caller, chats, host)),
            "chatPartners" => ControlCall::Immediate(self.handle_partners(chats, host)),
            "chatSchedules" => ControlCall::Immediate(self.handle_schedules(chats, host)),
            "chatScheduleAdd" => {
                ControlCall::Immediate(self.handle_schedule_add(params, caller, chats, host))
            }
            "chatScheduleSet" => {
                ControlCall::Immediate(self.handle_schedule_set(params, chats, host))
            }
            "chatScheduleRemove" => {
                ControlCall::Immediate(self.handle_schedule_remove(params, chats, host))
            }
            "chatScheduleRun" => {
                ControlCall::Immediate(self.handle_schedule_run(params, chats, host))
            }
            "chatRequestSecret" => self.handle_request_secret(params, caller, chats, secrets, host),
            "chatNotify" => ControlCall::Immediate(self.handle_notify(params, caller, chats, host)),
            "chatLive" => self.handle_live(params, chats, host),
            "chatAnswer" => ControlCall::Immediate(self.handle_answer(params, caller, chats, host)),
            "chatOption" => ControlCall::Immediate(self.handle_option(params, caller, chats, host)),
            "chatResume" => ControlCall::Immediate(self.handle_resume(params, caller, chats, host)),
            _ => ControlCall::Immediate(ControlReply::err(
                ERR_BAD_PARAMS,
                format!("Unknown method: {method}"),
                Object::new(),
            )),
        }
    }

    /// Cancels a pending async call (e.g. when the calling client disconnects).
    pub fn cancel_call<F: SecretFs>(&mut self, call_id: u64, secrets: &mut ChatSecrets<F>) {
        self.waits.retain(|w| w.id != call_id);
        self.lives.retain(|l| l.id != call_id);
        let secret_id = self
            .secret_calls
            .iter()
            .find(|(_, v)| **v == call_id)
            .map(|(k, _)| *k);
        if let Some(sid) = secret_id {
            self.secret_calls.remove(&sid);
            secrets.drop_client(sid);
        }
    }

    /// Drives async `chatWait`, `chatLive`, and `chatRequestSecret` completions and timeouts.
    pub fn tick<F: SecretFs>(
        &mut self,
        chats: &mut WorkspaceChats,
        secrets: &mut ChatSecrets<F>,
        host: &mut dyn ChatHost,
    ) {
        let now_ms = host.monotonic_ms() as i64;

        // 1. Forward resolved secret replies (only this dispatcher's: the rest are the UI's).
        secrets.tick(now_ms);
        let calls = &self.secret_calls;
        for (id, reply) in secrets.take_replies(|id| calls.contains_key(&id)) {
            if let Some(call_id) = self.secret_calls.remove(&id) {
                let ctrl_reply = match reply {
                    SecretReply::Ok(obj) => ControlReply::Ok(obj),
                    SecretReply::Err {
                        code,
                        message,
                        details,
                    } => ControlReply::Err {
                        code,
                        message,
                        details,
                    },
                };
                self.events.push(ControlEvent::Resolved {
                    id: call_id,
                    reply: ctrl_reply,
                });
            }
        }

        // 2. Check pending `chatWait` calls (finished, asking, or timed out).
        let mut remaining_waits = Vec::new();
        for w in std::mem::take(&mut self.waits) {
            if !chats.is_running(&w.path) || chats.asking(&w.path) {
                let res = self.wait_snapshot(&w.path, false, chats, host);
                self.events.push(ControlEvent::Resolved {
                    id: w.id,
                    reply: ControlReply::Ok(res),
                });
            } else if now_ms >= w.deadline_ms {
                let res = self.wait_snapshot(&w.path, true, chats, host);
                self.events.push(ControlEvent::Resolved {
                    id: w.id,
                    reply: ControlReply::Ok(res),
                });
            } else {
                remaining_waits.push(w);
            }
        }
        self.waits = remaining_waits;

        // 3. Check pending `chatLive` long polls (revision advanced or timed out).
        let rev = chats.live_revision();
        let mut remaining_lives = Vec::new();
        for l in std::mem::take(&mut self.lives) {
            if rev > l.since || now_ms >= l.deadline_ms {
                let snap = chats.own_chats(&l.detail_path, host);
                self.events.push(ControlEvent::Resolved {
                    id: l.id,
                    reply: ControlReply::Ok(snap.to_json()),
                });
            } else {
                remaining_lives.push(l);
            }
        }
        self.lives = remaining_lives;
    }

    /// Earliest monotonic timestamp (ms) when [`Self::tick`] needs to fire next.
    pub fn next_timer_ms<F: SecretFs>(&self, secrets: &ChatSecrets<F>) -> Option<i64> {
        let mut min = secrets.next_timer_ms();
        for w in &self.waits {
            min = Some(min.map_or(w.deadline_ms, |m| m.min(w.deadline_ms)));
        }
        for l in &self.lives {
            min = Some(min.map_or(l.deadline_ms, |m| m.min(l.deadline_ms)));
        }
        min
    }

    // ---- individual method handlers -------------------------------------------------------------

    fn check_access(
        &self,
        path: &str,
        caller: &Caller,
        chats: &mut WorkspaceChats,
        host: &dyn NotebookHost,
    ) -> Result<(), ControlReply> {
        if !caller.is_scoped() {
            return Ok(());
        }
        if eq_ignoring_case(path, &caller.conversation)
            || chats
                .lineage_mut()
                .is_descendant(path, &caller.conversation, host)
        {
            return Ok(());
        }
        Err(ControlReply::err(
            ERR_REFUSED,
            "This agent may only access its own conversation and its sub-conversations",
            details_with(&[("path", path)]),
        ))
    }

    fn resolve_target(
        &self,
        raw: &str,
        caller: &Caller,
        chats: &mut WorkspaceChats,
        host: &dyn NotebookHost,
    ) -> Result<String, ControlReply> {
        if raw.trim().is_empty() && caller.is_scoped() {
            return Ok(caller.conversation.clone());
        }
        match Self::resolve(raw, host) {
            ResolveResult::Found(path) => {
                self.check_access(&path, caller, chats, host)?;
                Ok(path)
            }
            ResolveResult::NotFound => Err(ControlReply::err(
                ERR_NOT_FOUND,
                "No such conversation",
                details_with(&[("param", "path")]),
            )),
            ResolveResult::Ambiguous(matches) => {
                let mut d = Object::new();
                d.insert(
                    "matches",
                    Value::Array(matches.into_iter().map(Value::from).collect()),
                );
                Err(ControlReply::err(
                    ERR_AMBIGUOUS,
                    "More than one conversation matches that name",
                    d,
                ))
            }
        }
    }

    fn handle_chats(
        &self,
        params: &Object,
        caller: &Caller,
        chats: &mut WorkspaceChats,
        host: &dyn ChatHost,
    ) -> ControlReply {
        let include_archived = params.value("archived").to_bool_or(false);
        let only_running = params.value("running").to_bool_or(false);
        let limit = params.value("limit").to_int_or(50).clamp(1, 200) as usize;
        let query = to_lower(params.value("query").to_qstring().trim());

        let mut files: Vec<String> = host
            .files()
            .into_iter()
            .filter(|f| is_conversation_path(f))
            .collect();
        files.sort();
        files.reverse();

        let mut rows = Vec::new();
        for path in files {
            if self.check_access(&path, caller, chats, host).is_err() {
                continue;
            }
            let running = chats.is_running(&path);
            if only_running && !running {
                continue;
            }
            let Some(content) = host.read(&path) else {
                continue;
            };
            let conv = parse_chat(&content);
            if conv.archived && !include_archived {
                continue;
            }
            let name = chats.name_of(&path);
            if !query.is_empty()
                && !to_lower(&name).contains(&query)
                && !to_lower(&path).contains(&query)
            {
                continue;
            }
            let last_preview = conv
                .messages
                .last()
                .map(|m| preview(&m.text, 120))
                .unwrap_or_default();
            let parent = chats.lineage_mut().parent_of(&path, host);
            let mut item = Object::new();
            item.insert("path", path.as_str());
            item.insert("name", name);
            item.insert("partner", conv.partner.as_str());
            item.insert("partnerName", chats.partner_label(&conv.partner, host));
            item.insert("state", chats.state_of(&path));
            item.insert("messages", conv.messages.len() as i64);
            item.insert("pinned", conv.pinned);
            item.insert("archived", conv.archived);
            item.insert("unread", chats.is_unread(&path));
            item.insert("preview", last_preview);
            if !parent.is_empty() {
                item.insert("parent", parent);
            }
            rows.push(Value::Object(item));
            if rows.len() >= limit {
                break;
            }
        }
        let mut out = Object::new();
        out.insert("chats", Value::Array(rows));
        ControlReply::ok(out)
    }

    fn handle_read(
        &self,
        params: &Object,
        caller: &Caller,
        chats: &mut WorkspaceChats,
        host: &dyn ChatHost,
    ) -> ControlReply {
        let raw_path = params.value("path").to_qstring();
        let path = match self.resolve_target(&raw_path, caller, chats, host) {
            Ok(p) => p,
            Err(e) => return e,
        };
        let Some(content) = host.read(&path) else {
            return ControlReply::err(ERR_NOT_FOUND, "No such conversation", Object::new());
        };
        let conv = parse_chat(&content);
        let total = conv.messages.len();
        let from = params.value("from").to_int_or(0).max(0) as usize;
        let limit = params.value("limit").to_int_or(50).clamp(1, 200) as usize;
        let max_chars = params.value("maxChars").to_int_or(0).max(0) as usize;

        let mut msgs = Vec::new();
        for (idx, m) in conv.messages.iter().enumerate().skip(from).take(limit) {
            let mut o = Object::new();
            o.insert("index", idx as i64);
            o.insert(
                "role",
                match m.role {
                    Role::User => "user",
                    Role::Assistant => "assistant",
                },
            );
            let text = if max_chars > 0 && utf16_len(&m.text) > max_chars {
                format!("{}…", left(&m.text, max_chars))
            } else {
                m.text.clone()
            };
            o.insert("text", text);
            if let Some(t) = m.time {
                o.insert(
                    "time",
                    format!(
                        "{:04}-{:02}-{:02} {:02}:{:02}",
                        t.year(),
                        t.month(),
                        t.day(),
                        t.hour(),
                        t.minute()
                    ),
                );
            }
            if !m.pictures.is_empty() {
                o.insert(
                    "pictures",
                    Value::Array(m.pictures.iter().map(|p| Value::from(p.as_str())).collect()),
                );
            }
            msgs.push(Value::Object(o));
        }

        let mut out = Object::new();
        out.insert("path", path.as_str());
        out.insert("name", chats.name_of(&path));
        out.insert("partner", conv.partner.as_str());
        out.insert("state", chats.state_of(&path));
        out.insert("total", total as i64);
        out.insert("from", from as i64);
        out.insert("messages", Value::Array(msgs));
        if let Some(turn) = chats.turn(&path) {
            if !turn.partial.is_empty() {
                out.insert("partial", left(&turn.partial, MAX_PARTIAL_CHARS));
            }
            if !turn.status.is_empty() {
                out.insert("status", turn.status.as_str());
            }
            if !turn.failure.is_empty() {
                out.insert("failure", turn.failure.as_str());
            }
        }
        if let Some(q) = chats.question(&path) {
            let mut qo = Object::new();
            qo.insert("text", q.title.as_str());
            qo.insert(
                "options",
                Value::Array(q.options.iter().map(|s| Value::from(s.as_str())).collect()),
            );
            out.insert("question", qo);
        }
        ControlReply::ok(out)
    }

    fn handle_start(
        &self,
        params: &Object,
        caller: &Caller,
        chats: &mut WorkspaceChats,
        host: &mut dyn ChatHost,
    ) -> ControlReply {
        let text = params.value("text").to_qstring();
        let trimmed = text.trim();
        let pictures = match self.take_pictures(params.value("pictures"), chats, host) {
            Ok(pics) => pics,
            Err(e) => return e,
        };
        if trimmed.is_empty() && pictures.is_empty() {
            return ControlReply::err(
                ERR_BAD_PARAMS,
                "Write a message to send (text)",
                details_with(&[("param", "text")]),
            );
        }

        let partner = params.value("partner").to_qstring();
        let page = params.value("page").to_qstring();
        let project = params.value("project").to_qstring();
        let worktree = params.value("worktree").to_qstring();
        let branch = params.value("branch").to_qstring();
        let wake = params.value("wake").to_bool_or(false);

        // Enforce delegation limits when called by a scoped agent.
        if caller.is_scoped()
            && let Err(why) = chats.can_spawn_child(&caller.conversation, host)
        {
            return ControlReply::err(ERR_REFUSED, why, Object::new());
        }

        let res = if !project.is_empty() {
            let create_wt =
                params.value("worktree").is_bool() && params.value("worktree").to_bool();
            chats.start_thread(
                &project,
                trimmed,
                &partner,
                create_wt,
                &branch,
                if create_wt { "" } else { &worktree },
                &pictures,
                host,
            )
        } else {
            chats.send(
                "",
                trimmed,
                &page,
                &pictures,
                &partner,
                &caller.conversation,
                host,
            )
        };

        match res {
            Ok(path) => {
                if wake && caller.is_scoped() {
                    chats.set_wake(&path, true);
                }
                let mut out = Object::new();
                out.insert("path", path.as_str());
                out.insert("name", chats.name_of(&path));
                out.insert("state", chats.state_of(&path));
                ControlReply::ok(out)
            }
            Err(why) => ControlReply::err(ERR_FAILED, why, Object::new()),
        }
    }

    fn handle_send(
        &self,
        params: &Object,
        caller: &Caller,
        chats: &mut WorkspaceChats,
        host: &mut dyn ChatHost,
    ) -> ControlReply {
        let raw_path = params.value("path").to_qstring();
        let path = match self.resolve_target(&raw_path, caller, chats, host) {
            Ok(p) => p,
            Err(e) => return e,
        };
        let text = params.value("text").to_qstring();
        let trimmed = text.trim();
        let pictures = match self.take_pictures(params.value("pictures"), chats, host) {
            Ok(pics) => pics,
            Err(e) => return e,
        };
        if trimmed.is_empty() && pictures.is_empty() {
            return ControlReply::err(
                ERR_BAD_PARAMS,
                "Write a message to send (text)",
                details_with(&[("param", "text")]),
            );
        }

        // Support `/btw` side chats through `chatSend` as well.
        if is_aside(trimmed) {
            let q = crate::chats::aside_question(trimmed);
            return match chats.ask_aside(&path, &q, &pictures, host) {
                Ok(side_path) => {
                    let mut out = Object::new();
                    out.insert("path", side_path.as_str());
                    out.insert("state", chats.state_of(&side_path));
                    ControlReply::ok(out)
                }
                Err(why) => ControlReply::err(ERR_FAILED, why, Object::new()),
            };
        }

        let mode = params.value("mode").to_qstring();
        if chats.is_running(&path) {
            match mode.as_str() {
                "queue" => {
                    chats.queue(&path, trimmed, &pictures);
                    let mut out = Object::new();
                    out.insert("path", path.as_str());
                    out.insert("queued", true);
                    out.insert("waiting", chats.queued(&path).len() as i64);
                    return ControlReply::ok(out);
                }
                "steer" => {
                    return match chats.steer(&path, trimmed, &pictures, host) {
                        Ok(p) => {
                            let mut out = Object::new();
                            out.insert("path", p.as_str());
                            out.insert("state", chats.state_of(&p));
                            ControlReply::ok(out)
                        }
                        Err(why) => ControlReply::err(ERR_FAILED, why, Object::new()),
                    };
                }
                "" => {
                    return ControlReply::err(
                        ERR_BUSY,
                        "This conversation is still answering: pass mode \"queue\" or \"steer\", or stop it first",
                        details_with(&[("path", &path)]),
                    );
                }
                _ => {
                    return ControlReply::err(
                        ERR_BAD_PARAMS,
                        "mode must be \"\", \"queue\", or \"steer\"",
                        details_with(&[("param", "mode")]),
                    );
                }
            }
        }

        match chats.send(&path, trimmed, "", &pictures, "", "", host) {
            Ok(p) => {
                let mut out = Object::new();
                out.insert("path", p.as_str());
                out.insert("state", chats.state_of(&p));
                ControlReply::ok(out)
            }
            Err(why) => ControlReply::err(ERR_FAILED, why, Object::new()),
        }
    }

    fn handle_wait(
        &mut self,
        params: &Object,
        caller: &Caller,
        chats: &mut WorkspaceChats,
        host: &dyn ChatHost,
    ) -> ControlCall {
        let raw_path = params.value("path").to_qstring();
        let path = match self.resolve_target(&raw_path, caller, chats, host) {
            Ok(p) => p,
            Err(e) => return ControlCall::Immediate(e),
        };
        if !chats.is_running(&path) || chats.asking(&path) {
            return ControlCall::Immediate(ControlReply::Ok(
                self.wait_snapshot(&path, false, chats, host),
            ));
        }
        let wait_ms = params
            .value("waitMs")
            .to_integer_or(DEFAULT_CHAT_WAIT_MS)
            .clamp(1000, MAX_CHAT_WAIT_MS);
        let id = self.alloc_id();
        let deadline_ms = (host.monotonic_ms() as i64).saturating_add(wait_ms);
        self.waits.push(PendingWait {
            id,
            path,
            deadline_ms,
        });
        ControlCall::Pending(id)
    }

    fn wait_snapshot(
        &self,
        path: &str,
        timed_out: bool,
        chats: &WorkspaceChats,
        host: &dyn ChatHost,
    ) -> Object {
        let mut out = Object::new();
        out.insert("path", path);
        out.insert("state", chats.state_of(path));
        out.insert("timedOut", timed_out);
        let answer = chats.last_answer(path, host);
        if !answer.is_empty() {
            out.insert("answer", answer);
        }
        if let Some(turn) = chats.turn(path) {
            if !turn.partial.is_empty() {
                out.insert("partial", left(&turn.partial, MAX_PARTIAL_CHARS));
            }
            if !turn.failure.is_empty() {
                out.insert("failure", turn.failure.as_str());
            }
        }
        if let Some(q) = chats.question(path) {
            out.insert("question", q.title.as_str());
            out.insert(
                "options",
                Value::Array(q.options.iter().map(|s| Value::from(s.as_str())).collect()),
            );
        }
        out
    }

    fn handle_stop(
        &self,
        params: &Object,
        caller: &Caller,
        chats: &mut WorkspaceChats,
        host: &mut dyn ChatHost,
    ) -> ControlReply {
        let raw_path = params.value("path").to_qstring();
        let path = match self.resolve_target(&raw_path, caller, chats, host) {
            Ok(p) => p,
            Err(e) => return e,
        };
        let was_running = chats.is_running(&path);
        if was_running {
            chats.stop(&path, host);
        }
        let mut out = Object::new();
        out.insert("path", path.as_str());
        out.insert("stopped", was_running);
        ControlReply::ok(out)
    }

    fn handle_partners(&self, chats: &WorkspaceChats, host: &dyn ChatHost) -> ControlReply {
        let list: Vec<Value> = chats
            .partners(host)
            .into_iter()
            .map(|p| {
                let mut o = Object::new();
                o.insert("id", p.id);
                o.insert("name", p.name);
                o.insert("isAgent", p.is_agent);
                o.insert("isRemote", p.is_remote);
                if !p.subtitle.is_empty() {
                    o.insert("subtitle", p.subtitle);
                }
                Value::Object(o)
            })
            .collect();
        let mut out = Object::new();
        out.insert("partners", Value::Array(list));
        out.insert("default", chats.default_partner());
        ControlReply::ok(out)
    }

    fn handle_schedules(&self, chats: &WorkspaceChats, host: &dyn ChatHost) -> ControlReply {
        let now = host.now();
        let lang = host.language();
        let list: Vec<Value> = chats
            .schedules()
            .schedules()
            .iter()
            .map(|s| Value::Object(crate::schedules::ChatSchedules::to_json(s, &now, lang)))
            .collect();
        let mut out = Object::new();
        out.insert("schedules", Value::Array(list));
        ControlReply::ok(out)
    }

    fn handle_schedule_add(
        &self,
        params: &Object,
        caller: &Caller,
        chats: &mut WorkspaceChats,
        host: &mut dyn ChatHost,
    ) -> ControlReply {
        let fields = schedule_fields_from(params, true);
        let now = host.now();
        let lang = host.language().to_owned();
        match chats
            .schedules_mut()
            .add(fields, &caller.agent, &caller.conversation, &now, &lang)
        {
            Ok(id) => {
                chats.save_schedules(host);
                let json = chats
                    .schedules()
                    .find(&id)
                    .map(|s| crate::schedules::ChatSchedules::to_json(s, &now, &lang))
                    .unwrap_or_default();
                let mut out = Object::new();
                out.insert("schedule", json);
                ControlReply::ok(out)
            }
            Err(why) => ControlReply::err(ERR_BAD_PARAMS, why, Object::new()),
        }
    }

    fn handle_schedule_set(
        &self,
        params: &Object,
        chats: &mut WorkspaceChats,
        host: &mut dyn ChatHost,
    ) -> ControlReply {
        let id = params.value("id").to_qstring();
        if id.trim().is_empty() {
            return ControlReply::err(
                ERR_BAD_PARAMS,
                "Name the schedule to change (id)",
                details_with(&[("param", "id")]),
            );
        }
        let fields = schedule_fields_from(params, false);
        let now = host.now();
        let lang = host.language().to_owned();
        match chats.schedules_mut().update(&id, fields, &now, &lang) {
            Ok(()) => {
                chats.save_schedules(host);
                let json = chats
                    .schedules()
                    .find(&id)
                    .map(|s| crate::schedules::ChatSchedules::to_json(s, &now, &lang))
                    .unwrap_or_default();
                let mut out = Object::new();
                out.insert("schedule", json);
                ControlReply::ok(out)
            }
            Err(why) => {
                let code = if chats.schedules().find(&id).is_none() {
                    ERR_NOT_FOUND
                } else {
                    ERR_BAD_PARAMS
                };
                ControlReply::err(code, why, Object::new())
            }
        }
    }

    fn handle_schedule_remove(
        &self,
        params: &Object,
        chats: &mut WorkspaceChats,
        host: &mut dyn ChatHost,
    ) -> ControlReply {
        let id = params.value("id").to_qstring();
        if !chats.schedules_mut().remove(&id) {
            return ControlReply::err(
                ERR_NOT_FOUND,
                "There is no such scheduled conversation.",
                details_with(&[("param", "id")]),
            );
        }
        chats.save_schedules(host);
        let mut out = Object::new();
        out.insert("removed", true);
        ControlReply::ok(out)
    }

    fn handle_schedule_run(
        &self,
        params: &Object,
        chats: &mut WorkspaceChats,
        host: &mut dyn ChatHost,
    ) -> ControlReply {
        let id = params.value("id").to_qstring();
        if chats.schedules().find(&id).is_none() {
            return ControlReply::err(
                ERR_NOT_FOUND,
                "There is no such scheduled conversation.",
                details_with(&[("param", "id")]),
            );
        }
        let path = chats.run_schedule_now(&id, host);
        if path.is_empty() {
            let err = chats
                .schedules()
                .find(&id)
                .map(|s| s.last_error.clone())
                .unwrap_or_else(|| "The conversation did not start.".to_owned());
            return ControlReply::err(ERR_FAILED, err, Object::new());
        }
        let mut out = Object::new();
        out.insert("path", path);
        ControlReply::ok(out)
    }

    fn handle_request_secret<F: SecretFs>(
        &mut self,
        params: &Object,
        caller: &Caller,
        chats: &mut WorkspaceChats,
        secrets: &mut ChatSecrets<F>,
        host: &dyn NotebookHost,
    ) -> ControlCall {
        let raw_path = params.value("path").to_qstring();
        let path = match self.resolve_target(&raw_path, caller, chats, host) {
            Ok(p) => p,
            Err(e) => return ControlCall::Immediate(e),
        };
        let delivery = params.value("delivery").to_qstring();
        let req = SecretRequest {
            path,
            label: params.value("label").to_qstring(),
            reason: params.value("reason").to_qstring(),
            placeholder: params.value("placeholder").to_qstring(),
            url: params.value("url").to_qstring(),
            agent: caller.agent.clone(),
            wait_ms: params.value("waitMs").to_integer_or(DEFAULT_WAIT_MS),
            inline_value: delivery == "value" || params.value("inline").to_bool_or(false),
        };
        match secrets.ask(req, host) {
            Ok(secret_id) => {
                let call_id = self.alloc_id();
                self.secret_calls.insert(secret_id, call_id);
                ControlCall::Pending(call_id)
            }
            Err(SecretReply::Err {
                code,
                message,
                details,
            }) => ControlCall::Immediate(ControlReply::Err {
                code,
                message,
                details,
            }),
            Err(SecretReply::Ok(o)) => ControlCall::Immediate(ControlReply::Ok(o)),
        }
    }

    fn handle_notify(
        &mut self,
        params: &Object,
        caller: &Caller,
        chats: &mut WorkspaceChats,
        host: &mut dyn ChatHost,
    ) -> ControlReply {
        let raw_path = params.value("path").to_qstring();
        let path = if raw_path.trim().is_empty() && !caller.is_scoped() {
            String::new()
        } else {
            match self.resolve_target(&raw_path, caller, chats, host) {
                Ok(p) => p,
                Err(e) => return e,
            }
        };
        let title = left(&simplified(&params.value("title").to_qstring()), 120).to_owned();
        let body = left(&simplified(&params.value("body").to_qstring()), 400).to_owned();
        if title.is_empty() && body.is_empty() {
            return ControlReply::err(
                ERR_BAD_PARAMS,
                "Say what to tell the user (title or body)",
                details_with(&[("param", "body")]),
            );
        }

        // Per-caller rate limit (at most MAX_NOTIFY_PER_MINUTE per rolling minute).
        let key = if caller.conversation.is_empty() {
            to_lower(&caller.agent)
        } else {
            to_lower(&caller.conversation)
        };
        let now = host.monotonic_ms();
        let stamps = self.notify_times.entry(key).or_default();
        stamps.retain(|&t| now.saturating_sub(t) < 60_000);
        if stamps.len() >= MAX_NOTIFY_PER_MINUTE {
            return ControlReply::err(
                ERR_BUSY,
                "Too many notifications in one minute",
                Object::new(),
            );
        }
        stamps.push(now);

        let effective_title = if title.is_empty() && !path.is_empty() {
            chats.name_of(&path)
        } else {
            title
        };
        host.notify(ChatNotification {
            path,
            title: effective_title,
            body,
            kind: "agent".to_owned(),
        });
        let mut out = Object::new();
        out.insert("notified", true);
        ControlReply::ok(out)
    }

    fn handle_live(
        &mut self,
        params: &Object,
        chats: &WorkspaceChats,
        host: &dyn ChatHost,
    ) -> ControlCall {
        let since = params.value("since").to_integer_or(-1);
        let wait_secs = params
            .value("wait")
            .to_int_or(0)
            .clamp(0, MAX_LIVE_WAIT_SECONDS);
        let detail_path = params.value("path").to_qstring();

        if since < 0 || chats.live_revision() > since || wait_secs == 0 {
            let snap: RemoteChats = chats.own_chats(&detail_path, host);
            return ControlCall::Immediate(ControlReply::Ok(snap.to_json()));
        }

        let id = self.alloc_id();
        let deadline_ms = (host.monotonic_ms() as i64).saturating_add(i64::from(wait_secs) * 1000);
        self.lives.push(PendingLive {
            id,
            since,
            detail_path,
            deadline_ms,
        });
        ControlCall::Pending(id)
    }

    fn handle_answer(
        &self,
        params: &Object,
        caller: &Caller,
        chats: &mut WorkspaceChats,
        host: &mut dyn ChatHost,
    ) -> ControlReply {
        let raw_path = params.value("path").to_qstring();
        let path = match self.resolve_target(&raw_path, caller, chats, host) {
            Ok(p) => p,
            Err(e) => return e,
        };
        if !chats.asking(&path) {
            return ControlReply::err(
                ERR_NO_QUESTION,
                "This conversation is not waiting for an answer",
                details_with(&[("path", &path)]),
            );
        }
        let option = params.value("option").to_qstring();
        if !chats.answer(&path, &option, host) {
            return ControlReply::err(
                ERR_BAD_OPTION,
                "Unknown answer option",
                details_with(&[("option", &option)]),
            );
        }
        let mut out = Object::new();
        out.insert("answered", true);
        ControlReply::ok(out)
    }

    fn handle_option(
        &self,
        params: &Object,
        caller: &Caller,
        chats: &mut WorkspaceChats,
        host: &mut dyn ChatHost,
    ) -> ControlReply {
        let raw_path = params.value("path").to_qstring();
        let path = match self.resolve_target(&raw_path, caller, chats, host) {
            Ok(p) => p,
            Err(e) => return e,
        };
        let option_id = params.value("option").to_qstring();
        let val = params.value("value").clone();
        if option_id.trim().is_empty() || val.is_undefined() || val.is_null() {
            return ControlReply::err(
                ERR_BAD_PARAMS,
                "Name both option and value",
                details_with(&[("param", "option")]),
            );
        }
        if !chats.set_agent_option(&path, &option_id, val, host) {
            return ControlReply::err(ERR_BAD_OPTION, "Could not set option", Object::new());
        }
        let mut out = Object::new();
        out.insert("path", path.as_str());
        ControlReply::ok(out)
    }

    fn handle_resume(
        &self,
        params: &Object,
        caller: &Caller,
        chats: &mut WorkspaceChats,
        host: &mut dyn ChatHost,
    ) -> ControlReply {
        let raw_path = params.value("path").to_qstring();
        let path = match self.resolve_target(&raw_path, caller, chats, host) {
            Ok(p) => p,
            Err(e) => return e,
        };
        if !chats.queue_held(&path) {
            return ControlReply::err(
                ERR_NOT_HELD,
                "This conversation has no held queue to resume",
                details_with(&[("path", &path)]),
            );
        }
        let resumed = chats.resume_queue(&path, host);
        let mut out = Object::new();
        out.insert("resumed", resumed);
        ControlReply::ok(out)
    }

    fn take_pictures(
        &self,
        value: &Value,
        chats: &WorkspaceChats,
        host: &mut dyn NotebookHost,
    ) -> Result<Vec<String>, ControlReply> {
        let pics = remote_pictures_from_json(value)
            .map_err(|why| ControlReply::err(ERR_BAD_PICTURES, why, Object::new()))?;
        let mut paths = Vec::with_capacity(pics.len());
        for pic in pics {
            let saved = chats
                .add_picture(&pic.name, &pic.data, host)
                .map_err(|why| ControlReply::err(ERR_BAD_PICTURES, why, Object::new()))?;
            paths.push(saved);
        }
        Ok(paths)
    }

    fn alloc_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }
}

fn schedule_fields_from(params: &Object, is_add: bool) -> ScheduleFields {
    let opt_str = |k: &str| {
        if params.contains_key(k) {
            Some(params.value(k).to_qstring())
        } else {
            None
        }
    };
    let continues = if params.contains_key("destination") {
        Some(params.value("destination").to_qstring() == "continue")
    } else if params.contains_key("continues") {
        Some(params.value("continues").to_bool())
    } else {
        None
    };
    let enabled = if params.contains_key("enabled") {
        Some(params.value("enabled").to_bool())
    } else if is_add {
        Some(true)
    } else {
        None
    };
    ScheduleFields {
        title: opt_str("title"),
        prompt: opt_str("prompt"),
        partner: opt_str("partner"),
        when: opt_str("when"),
        continues,
        enabled,
        // Agents/remote control never set webhook tokens (only user Settings does).
        hook: None,
    }
}
