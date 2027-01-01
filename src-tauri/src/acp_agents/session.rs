//! Live ACP session state, snapshots, handle, worker context, DTO converters, and `ClientEvent`
//! handling.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::fmt;
use std::process::{Child, ChildStdin};
use std::rc::Rc;
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::Duration;

use brulion_acp::{
    Client, ClientEvent, Failure as AcpFailure, McpServer, PROTOCOL_VERSION, Permission,
    SessionInfo, TurnState, Via,
};
use brulion_qtjson::{Object as QtObject, Value as QtValue};
use tauri::{AppHandle, Emitter, Manager, Runtime};

use super::dto::{
    AcpActiveSessionSummaryDto, AcpActivityDto, AcpApprovalRequestDto, AcpCapabilitiesDto,
    AcpConfigChoiceDto, AcpConfigOptionDto, AcpDiffDto, AcpEventDto, AcpMessageDto,
    AcpPermissionOptionDto, AcpPlanEntryDto, AcpSessionInfoDto, AcpSessionPollDto,
    AcpSessionUsageDto, AcpSlashCommandDto, AcpToolCallDto,
};
use super::runtime::AcpAgentsRuntime;
use super::session_worker::dispatch_next_queued_prompt;
use super::{
    ACP_EVENT, MAX_BUFFERED_EVENTS, MAX_SESSION_MESSAGES, SessionRegistry, StartupReply,
    TAKE_BACK_LIMIT, UNSENT_STOP_REASON, bump_chat_live_revision, current_utc_ms, next_id,
};
use crate::acp_delivery::{Offer, Ticket};
use crate::acp_remote_stream::{
    AnswerSink, HttpAnswer, LinkFailure, RemoteAgentTarget, RemoteLink,
};

#[cfg_attr(
    not(any(
        all(unix, not(any(target_os = "android", target_os = "ios"))),
        test,
        feature = "e2e"
    )),
    allow(dead_code)
)]
pub(super) enum SessionMsg {
    /// The answer to a request of the stream to a paired computer ([`RemoteLink`]).
    Http(HttpAnswer),
    StdoutBytes(Vec<u8>),
    StdoutEof(String),
    StderrLine(String),
    Prompt {
        turn_id: String,
        prompt: String,
        pictures: Vec<AcpPromptPicture>,
        mode: Option<String>,
        ticket: Option<Ticket>,
        /// `Ok(true)` if the prompt joined the session queue; `Ok(false)` if dispatched immediately.
        reply: mpsc::Sender<Result<bool, String>>,
    },
    QueuePrompt {
        prompt: String,
        pictures: Vec<AcpPromptPicture>,
        ticket: Option<Ticket>,
        /// `Ok(true)` if queued; `Ok(false)` if dispatched immediately on an idle session.
        reply: mpsc::Sender<Result<bool, String>>,
    },
    SteerPrompt {
        prompt: String,
        pictures: Vec<AcpPromptPicture>,
        ticket: Option<Ticket>,
        /// `Ok(true)` if queued at the front; `Ok(false)` if dispatched immediately.
        reply: mpsc::Sender<Result<bool, String>>,
    },
    ResumeQueue {
        reply: mpsc::Sender<Result<bool, String>>,
    },
    SetOption {
        option_id: String,
        value: String,
        reply: mpsc::Sender<Result<(), String>>,
    },
    PermissionResponse {
        request_id: String,
        approved: bool,
        option_id: Option<String>,
        reply: mpsc::Sender<Result<(), String>>,
    },
    Cancel {
        reply: mpsc::Sender<Result<(), String>>,
    },
    Stop {
        reply: mpsc::Sender<()>,
    },
}

/// A picture that goes to the agent with a prompt: an image block where the agent takes pictures,
/// else a link to its file (`uri`, "" none).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AcpPromptPicture {
    pub name: String,
    pub mime_type: String,
    pub uri: String,
    pub data: Vec<u8>,
}

/// Snapshot of one live desktop ACP session exposed to `remote_threads` for `chatLive` / `chatRead`.
///
/// NOTE: Field layout is intentionally kept backward-compatible for struct-literal callers in
/// `remote_threads.rs` (Wave 1). Use [`AcpAgentsRuntime::session_poll_by_id`],
/// [`AcpAgentsRuntime::session_notes_access`], or [`AcpAgentsRuntime::session_acp_session_id`]
/// to inspect `notes_access` and `acp_session_id`.
#[cfg_attr(
    not(any(
        all(unix, not(any(target_os = "android", target_os = "ios"))),
        test,
        feature = "e2e"
    )),
    allow(dead_code)
)]
#[derive(Debug, Clone)]
pub(crate) struct AcpLiveSessionSnapshot {
    pub session_id: String,
    pub agent_id: String,
    pub agent_name: String,
    pub working_dir: String,
    pub project: String,
    pub branch: String,
    pub status: String,
    pub messages: Vec<AcpMessageDto>,
    pub pending_approvals: Vec<AcpApprovalRequestDto>,
    pub session_info: Option<AcpSessionInfoDto>,
    pub activity: Option<AcpActivityDto>,
    pub error: Option<String>,
    pub ended_at_ms: Option<i64>,
    pub queued_prompts: Vec<String>,
    pub queue_held: bool,
}

#[cfg_attr(
    not(any(
        all(unix, not(any(target_os = "android", target_os = "ios"))),
        test,
        feature = "e2e"
    )),
    allow(dead_code)
)]
#[derive(Debug, Clone)]
pub(super) struct AcpSessionSnapshot {
    pub(super) session_id: String,
    pub(super) agent_id: String,
    pub(super) agent_name: String,
    pub(super) working_dir: String,
    pub(super) project: String,
    pub(super) branch: String,
    pub(super) status: String,
    pub(super) notes_access: bool,
    pub(super) acp_session_id: String,
    pub(super) capabilities: AcpCapabilitiesDto,
    pub(super) messages: Vec<AcpMessageDto>,
    pub(super) pending_approvals: Vec<AcpApprovalRequestDto>,
    pub(super) events: Vec<AcpEventDto>,
    pub(super) session_info: Option<AcpSessionInfoDto>,
    pub(super) activity: Option<AcpActivityDto>,
    pub(super) last_stderr: Option<String>,
    pub(super) error: Option<String>,
    pub(super) ended_at_ms: Option<i64>,
    pub(super) queued_prompts: VecDeque<String>,
    pub(super) queue_held: bool,
    /// Set by [`AcpAgentsRuntime::end_conversation`] once waiting prompts have been moved into
    /// `messages` for shutdown/handoff so turn-end queue draining never loses or duplicates them.
    pub(super) conversation_ended: bool,
    /// The prompts of the queue that joined the conversation unanswered: their ids and texts.
    pub(super) kept_prompts: Vec<(String, String)>,
}

impl AcpSessionSnapshot {
    pub(super) fn push_event(&mut self, event: AcpEventDto) {
        self.events.push(event);
        if self.events.len() > MAX_BUFFERED_EVENTS {
            let excess = self.events.len() - MAX_BUFFERED_EVENTS;
            self.events.drain(0..excess);
        }
    }

    pub(super) fn push_message(&mut self, msg: AcpMessageDto) {
        self.messages.push(msg);
        if self.messages.len() > MAX_SESSION_MESSAGES {
            let excess = self.messages.len() - MAX_SESSION_MESSAGES;
            self.messages.drain(0..excess);
        }
    }

    /// The answer being written ends as it stands: its turn was stopped or failed, and nothing
    /// tells its end any more ([`Client::cancel`]). Left as one still being written it would keep
    /// itself and everything said after it out of the saved thread, which waits for its end.
    pub(super) fn end_unfinished_answer(&mut self) {
        let unfinished = |m: &AcpMessageDto| m.status.as_deref() == Some("streaming");
        self.messages
            .retain(|m| !unfinished(m) || !m.text.trim().is_empty());
        for message in self.messages.iter_mut().filter(|m| unfinished(m)) {
            message.status = Some("done".to_owned());
        }
    }

    /// The messages still waiting in line join the conversation unanswered: its agent is gone and
    /// the line goes with it, but not what the user wrote.
    pub(super) fn keep_waiting_prompts(&mut self) {
        for prompt in std::mem::take(&mut self.queued_prompts) {
            let id = next_id("acp_msg");
            self.kept_prompts.push((id.clone(), prompt.clone()));
            self.push_message(AcpMessageDto {
                id,
                role: "user".to_owned(),
                text: prompt,
                thoughts: None,
                status: Some("done".to_owned()),
                turn_id: None,
                timestamp_ms: current_utc_ms(),
            });
        }
    }

    pub(super) fn to_poll_dto(&self) -> AcpSessionPollDto {
        AcpSessionPollDto {
            session_id: self.session_id.clone(),
            acp_session_id: (!self.acp_session_id.is_empty()).then(|| self.acp_session_id.clone()),
            agent_id: self.agent_id.clone(),
            agent_name: self.agent_name.clone(),
            working_dir: self.working_dir.clone(),
            status: self.status.clone(),
            notes_access: self.notes_access,
            capabilities: self.capabilities.clone(),
            messages: self.messages.clone(),
            pending_approvals: self.pending_approvals.clone(),
            events: self.events.clone(),
            session_info: self.session_info.clone(),
            activity: self.activity.clone(),
            queued_prompts: self.queued_prompts.iter().cloned().collect(),
            queue_held: self.queue_held,
            error: self.error.clone(),
        }
    }

    pub(super) fn to_summary_dto(&self) -> AcpActiveSessionSummaryDto {
        AcpActiveSessionSummaryDto {
            session_id: self.session_id.clone(),
            agent_id: self.agent_id.clone(),
            agent_name: self.agent_name.clone(),
            working_dir: self.working_dir.clone(),
            status: self.status.clone(),
        }
    }

    #[cfg_attr(
        not(any(
            all(unix, not(any(target_os = "android", target_os = "ios"))),
            test,
            feature = "e2e"
        )),
        allow(dead_code)
    )]
    pub(super) fn to_live_snapshot(&self) -> AcpLiveSessionSnapshot {
        AcpLiveSessionSnapshot {
            session_id: self.session_id.clone(),
            agent_id: self.agent_id.clone(),
            agent_name: self.agent_name.clone(),
            working_dir: self.working_dir.clone(),
            project: self.project.clone(),
            branch: self.branch.clone(),
            status: self.status.clone(),
            messages: self.messages.clone(),
            pending_approvals: self.pending_approvals.clone(),
            session_info: self.session_info.clone(),
            activity: self.activity.clone(),
            error: self.error.clone(),
            ended_at_ms: self.ended_at_ms,
            queued_prompts: self.queued_prompts.iter().cloned().collect(),
            queue_held: self.queue_held,
        }
    }
}

pub(crate) fn build_no_redirect_http_client(
    connect_secs: u64,
    total_secs: u64,
) -> Result<tauri_plugin_http::reqwest::Client, String> {
    tauri_plugin_http::reqwest::Client::builder()
        .redirect(tauri_plugin_http::reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(connect_secs))
        .timeout(Duration::from_secs(total_secs))
        .build()
        .map_err(|e| format!("Cannot build HTTP client for remote ACP: {e}"))
}

pub(super) struct AcpSessionHandle {
    pub(super) snapshot: Arc<Mutex<AcpSessionSnapshot>>,
    pub(super) tx: Mutex<mpsc::Sender<SessionMsg>>,
    pub(super) child: Arc<Mutex<Option<Child>>>,
    #[cfg(test)]
    pub(super) stdin_writer: Arc<Mutex<Option<ChildStdin>>>,
    /// Its agent runs on a paired computer: the stream to it ends with the session's thread.
    pub(super) is_remote: bool,
}

impl fmt::Debug for AcpSessionHandle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let status = self
            .snapshot
            .lock()
            .map(|s| s.status.clone())
            .unwrap_or_else(|_| "locked".to_owned());
        f.debug_struct("AcpSessionHandle")
            .field("status", &status)
            .finish()
    }
}

impl AcpSessionHandle {
    pub(super) fn send_msg(&self, msg: SessionMsg) -> Result<(), String> {
        let tx = self.tx.lock().unwrap_or_else(|e| e.into_inner());
        tx.send(msg)
            .map_err(|_| "ACP session worker is no longer running".to_owned())
    }

    pub(super) fn kill_child(&self) {
        if self.is_remote {
            // (Nobody waits for the reply; a thread that is over already hears nothing.)
            let (reply, _) = mpsc::channel();
            let _ = self.send_msg(SessionMsg::Stop { reply });
        }
        let mut guard = self.child.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(mut child) = guard.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

pub(super) struct SessionThreadCtx<R: Runtime> {
    pub(super) app: AppHandle<R>,
    pub(super) sessions: SessionRegistry,
    pub(super) session_id: String,
    pub(super) agent_id: String,
    pub(super) working_dir: String,
    pub(super) mcp_servers: Vec<McpServer>,
    pub(super) session_meta: QtObject,
    pub(super) thread_id: Option<String>,
    pub(super) preset_id: Option<String>,
    pub(super) notes_access: bool,
    pub(super) resume_acp_session_id: Option<String>,
    /// Prepended once on the very first prompt turn of a fresh session (handoff history); cleared
    /// once dispatched.
    pub(super) first_prompt_context: Option<String>,
    /// Initial ACP config options (`option_id -> value`) applied on open / first prompt when
    /// non-empty; cleared once applied.
    pub(super) initial_config: BTreeMap<String, String>,
    /// Initial boolean ACP config options (`option_id -> bool`) preserved across restarts.
    pub(super) initial_bool_config: BTreeMap<String, bool>,
    /// Set to `true` when `ClientEvent::SessionStarted` reports `resumed == true`.
    pub(super) session_resumed: bool,
    pub(super) snapshot: Arc<Mutex<AcpSessionSnapshot>>,
    pub(super) rx: mpsc::Receiver<SessionMsg>,
    pub(super) stdin_writer: Arc<Mutex<Option<ChildStdin>>>,
    pub(super) child: Arc<Mutex<Option<Child>>>,
    /// The paired computer whose agent this is; `None`: one of this computer.
    pub(super) remote: Option<RemoteAgentTarget>,
    /// Where the answers to the stream's requests go.
    pub(super) http_answers: AnswerSink,
    /// The message its computer does not have yet ([`reconnect_with_prompt`]).
    pub(super) unsent_prompt: Option<UnsentPrompt>,
    /// Those before it whose turns were stopped before the computer had them.
    pub(super) stopped_unsent: Vec<UnsentPrompt>,
    pub(super) startup_tx: Option<StartupReply>,
    /// The pictures of the prompts that wait in the queue, by the prompt's text (which names
    /// them: `remote_threads::keep_chat_pictures`).
    pub(super) queued_pictures: HashMap<String, Vec<AcpPromptPicture>>,
    /// The tickets of the prompts that wait in the queue, by the prompt's text.
    pub(super) queued_tickets: HashMap<String, VecDeque<Ticket>>,
}

impl<R: Runtime> SessionThreadCtx<R> {
    pub(super) fn keep_queued_pictures(&mut self, prompt: &str, pictures: Vec<AcpPromptPicture>) {
        if !pictures.is_empty() {
            self.queued_pictures.insert(prompt.to_owned(), pictures);
        }
    }

    pub(super) fn peek_queued_pictures(&self, prompt: &str) -> Vec<AcpPromptPicture> {
        self.queued_pictures
            .get(prompt)
            .cloned()
            .unwrap_or_default()
    }

    pub(super) fn take_queued_pictures(&mut self, prompt: &str) -> Vec<AcpPromptPicture> {
        self.queued_pictures.remove(prompt).unwrap_or_default()
    }

    pub(super) fn keep_queued_ticket(&mut self, prompt: &str, ticket: Option<Ticket>) {
        if let Some(ticket) = ticket {
            let tickets = self.queued_tickets.entry(prompt.to_owned()).or_default();
            tickets.push_back(ticket);
        }
    }

    pub(super) fn take_queued_ticket(&mut self, prompt: &str) -> Option<Ticket> {
        let tickets = self.queued_tickets.get_mut(prompt)?;
        let ticket = tickets.pop_front();
        if tickets.is_empty() {
            self.queued_tickets.remove(prompt);
        }
        ticket
    }

    /// The prompt waits for its turn; `is_next`: before all others, and the line is let go.
    pub(super) fn line_up(
        &mut self,
        prompt: String,
        pictures: Vec<AcpPromptPicture>,
        ticket: Option<Ticket>,
        is_next: bool,
    ) {
        {
            let mut guard = self.snapshot.lock().unwrap_or_else(|e| e.into_inner());
            if is_next {
                guard.queued_prompts.push_front(prompt.clone());
                guard.queue_held = false;
            } else {
                guard.queued_prompts.push_back(prompt.clone());
            }
        }
        self.keep_queued_pictures(&prompt, pictures);
        self.keep_queued_ticket(&prompt, ticket);
        bump_chat_live_revision();
    }

    /// As [`Self::give_back`]; where no window waits, what the thread is to say in its place.
    pub(super) fn give_back_or_tell(
        &self,
        ticket: Option<Ticket>,
        message_id: String,
        reason: &str,
    ) -> Option<Offer> {
        (!self.give_back(ticket, &message_id, reason)).then(|| Offer {
            session_id: self.session_id.clone(),
            message_id,
            reason: reason.to_owned(),
        })
    }

    /// Offers the message `message_id` of the session back to its window, for `reason`. False: none
    /// waits for it.
    pub(super) fn give_back(&self, ticket: Option<Ticket>, message_id: &str, reason: &str) -> bool {
        let offered = ticket.and_then(|ticket| {
            ticket.give_back(Offer {
                session_id: self.session_id.clone(),
                message_id: message_id.to_owned(),
                reason: reason.to_owned(),
            })
        });
        let Some(id) = offered else {
            return false;
        };
        let app = self.app.clone();
        thread::spawn(move || {
            thread::sleep(TAKE_BACK_LIMIT);
            // (The window was closed, or its page loaded anew.)
            let runtime = app.try_state::<AcpAgentsRuntime>();
            if let Some(offer) = runtime.and_then(|acp| acp.deliveries.take_back(&id)) {
                crate::remote_threads::tell_why_unsent(&app, &offer);
            }
        });
        true
    }
}

/// A message on its way to an agent of a paired computer.
#[derive(Debug)]
pub(super) struct UnsentPrompt {
    pub(super) turn_id: String,
    /// The message in the session ([`AcpMessageDto::id`]).
    pub(super) message_id: String,
    pub(super) prompt: String,
    pub(super) pictures: Vec<AcpPromptPicture>,
    pub(super) mode: Option<String>,
    /// The window that sent it waits to hear whether it is there.
    pub(super) ticket: Option<Ticket>,
    /// It goes through a second stream already.
    pub(super) is_second_try: bool,
    /// Its line in the stream, of one whose turn is over ([`set_aside_unsent`]).
    pub(super) line: i64,
}

pub(super) struct TurnTracker {
    pub(super) turn_id: Option<String>,
    pub(super) assistant_msg_id: Option<String>,
    pub(super) prev_text: String,
    /// The stream to a paired computer's agent (it lives on the session's thread, as this does).
    pub(super) link: Option<Rc<RemoteLink>>,
    /// The session with a paired computer's agent cannot go on, for this reason.
    pub(super) end_reason: Option<String>,
    /// Bounded count of `agent/turn-stopping` continuations performed for the active user turn.
    pub(super) continuation_count: u8,
    /// Model-visible plugin audit events collected during the active turn.
    pub(super) plugin_events: Vec<brulion_app_shell::PluginTranscriptEventDto>,
}

impl TurnTracker {
    pub(super) fn new() -> Self {
        Self {
            turn_id: None,
            assistant_msg_id: None,
            prev_text: String::new(),
            link: None,
            end_reason: None,
            continuation_count: 0,
            plugin_events: Vec::new(),
        }
    }

    pub(super) fn reset(&mut self) {
        self.turn_id = None;
        self.assistant_msg_id = None;
        self.prev_text.clear();
        self.continuation_count = 0;
        self.plugin_events.clear();
    }
}

pub(super) fn permission_to_dto(request_id: String, perm: &Permission) -> AcpApprovalRequestDto {
    AcpApprovalRequestDto {
        request_id,
        title: if perm.title.is_empty() {
            "Tool permission".to_owned()
        } else {
            perm.title.clone()
        },
        kind: perm.kind.clone(),
        details: perm.details.clone(),
        plan: perm.plan.clone(),
        options: perm
            .options
            .iter()
            .map(|opt| AcpPermissionOptionDto {
                id: opt.id.clone(),
                name: opt.name.clone(),
                kind: opt.kind.clone(),
            })
            .collect(),
        diffs: perm
            .diffs
            .iter()
            .map(|d| AcpDiffDto {
                path: d.path.clone(),
                old_text: d.old_text.clone(),
                new_text: d.new_text.clone(),
            })
            .collect(),
    }
}

pub(super) fn choose_permission_option(
    approval: &AcpApprovalRequestDto,
    approved: bool,
    explicit_option_id: Option<&str>,
) -> String {
    if let Some(opt) = explicit_option_id.map(str::trim).filter(|s| !s.is_empty()) {
        return opt.to_owned();
    }
    if approved {
        approval
            .options
            .iter()
            .find(|o| o.kind.starts_with("allow"))
            .or_else(|| approval.options.first())
            .map(|o| o.id.clone())
            .unwrap_or_default()
    } else {
        approval
            .options
            .iter()
            .find(|o| o.kind.starts_with("reject"))
            .map(|o| o.id.clone())
            .unwrap_or_default()
    }
}

pub(super) fn format_acp_failure(failure: &AcpFailure, stderr_hint: Option<&str>) -> String {
    let base = if failure.detail.trim().is_empty() {
        format!("{:?}", failure.kind)
    } else {
        failure.detail.trim().to_owned()
    };
    match stderr_hint.map(str::trim).filter(|s| !s.is_empty()) {
        Some(hint) if !base.contains(hint) => format!("{base} ({hint})"),
        _ => base,
    }
}

pub(super) fn emit_and_buffer_event<R: Runtime>(
    app: &AppHandle<R>,
    snapshot: &Arc<Mutex<AcpSessionSnapshot>>,
    event: AcpEventDto,
) {
    {
        let mut guard = snapshot.lock().unwrap_or_else(|e| e.into_inner());
        guard.push_event(event.clone());
    }
    bump_chat_live_revision();
    if let Err(err) = app.emit(ACP_EVENT, &event) {
        log::warn!("Failed to emit {ACP_EVENT}: {err}");
    }
}

pub(super) fn qt_value_to_serde(val: &QtValue) -> serde_json::Value {
    match val {
        QtValue::Null | QtValue::Undefined => serde_json::Value::Null,
        QtValue::Bool(b) => serde_json::Value::Bool(*b),
        QtValue::Integer(n) => serde_json::Value::Number((*n).into()),
        QtValue::Double(n) => serde_json::Number::from_f64(*n)
            .map_or(serde_json::Value::Null, serde_json::Value::Number),
        QtValue::String(s) => serde_json::Value::String(s.as_str().to_owned()),
        QtValue::Array(items) => {
            serde_json::Value::Array(items.iter().map(qt_value_to_serde).collect())
        }
        QtValue::Object(map) => {
            let mut out = serde_json::Map::new();
            for (k, v) in map.iter() {
                out.insert(k.as_str().to_owned(), qt_value_to_serde(v));
            }
            serde_json::Value::Object(out)
        }
    }
}

pub(super) fn session_info_to_dto(info: &SessionInfo) -> AcpSessionInfoDto {
    let options = info
        .options
        .iter()
        .map(|opt| AcpConfigOptionDto {
            id: opt.id.clone(),
            name: opt.name.clone(),
            description: opt.description.clone(),
            category: opt.category.clone(),
            boolean: opt.boolean,
            current_value: qt_value_to_serde(&opt.current),
            choices: opt
                .choices
                .iter()
                .map(|c| AcpConfigChoiceDto {
                    value: c.value.clone(),
                    name: c.name.clone(),
                    description: c.description.clone(),
                    group: c.group.clone(),
                })
                .collect(),
            via: match opt.via {
                Via::Config => "config".to_owned(),
                Via::Mode => "mode".to_owned(),
                Via::Model => "model".to_owned(),
            },
        })
        .collect();
    let commands = info
        .commands
        .iter()
        .map(|c| AcpSlashCommandDto {
            name: c.name.clone(),
            description: c.description.clone(),
            hint: c.hint.clone(),
        })
        .collect();
    let usage = if info.usage.used > 0 || info.usage.size > 0 || info.usage.cost >= 0.0 {
        Some(AcpSessionUsageDto {
            used: info.usage.used,
            size: info.usage.size,
            cost: (info.usage.cost >= 0.0).then_some(info.usage.cost),
            currency: (!info.usage.currency.is_empty()).then(|| info.usage.currency.clone()),
        })
    } else {
        None
    };
    AcpSessionInfoDto {
        title: info.title.clone(),
        options,
        commands,
        usage,
    }
}

pub(super) fn turn_state_to_activity_dto(state: &TurnState) -> AcpActivityDto {
    let tools = state
        .tools
        .iter()
        .map(|t| AcpToolCallDto {
            id: t.id.clone(),
            title: t.title.clone(),
            kind: t.kind.clone(),
            status: t.status.clone(),
            output: t.output.clone(),
            diff: t.diff.as_ref().map(|d| AcpDiffDto {
                path: d.path.clone(),
                old_text: d.old_text.clone(),
                new_text: d.new_text.clone(),
            }),
            paths: t.paths.clone(),
            background: t.background,
        })
        .collect();
    let plan = state
        .plan
        .iter()
        .map(|p| AcpPlanEntryDto {
            content: p.content.clone(),
            status: p.status.clone(),
            priority: p.priority.clone(),
        })
        .collect();
    AcpActivityDto {
        status: state.status.clone(),
        tools,
        plan,
    }
}

pub(super) fn make_status_event(
    session_id: &str,
    status: &str,
    message: Option<String>,
    turn_id: Option<String>,
) -> AcpEventDto {
    AcpEventDto {
        session_id: session_id.to_owned(),
        kind: "status".to_owned(),
        turn_id,
        text: None,
        delta: None,
        thoughts: None,
        status: Some(status.to_owned()),
        message,
        stop_reason: None,
        error: None,
        approval: None,
        session_info: None,
        activity: None,
        plugin_event: None,
        timestamp_ms: current_utc_ms(),
    }
}

/// The agent of the paired computer has the message of the turn, and those before it.
pub(super) fn let_go_of_unsent<R: Runtime>(ctx: &mut SessionThreadCtx<R>, tracker: &TurnTracker) {
    if let Some(link) = &tracker.link {
        link.forget_prompt();
    }
    ctx.unsent_prompt = None;
    ctx.stopped_unsent.clear();
}

/// The turn is stopped while its message is on its way: it is still followed, and one that was not
/// even written into the stream goes back at once. Answers as [`settle_stopped`].
pub(super) fn set_aside_unsent<R: Runtime>(
    ctx: &mut SessionThreadCtx<R>,
    tracker: &TurnTracker,
) -> Option<Offer> {
    let link = tracker.link.as_ref()?;
    let mut unsent = ctx.unsent_prompt.take()?;
    if let Some(line) = link.prompt_line() {
        unsent.line = line;
        ctx.stopped_unsent.push(unsent);
        return None;
    }
    link.forget_prompt();
    let reason = LinkFailure::Stopped.text(link.target());
    ctx.give_back_or_tell(unsent.ticket, unsent.message_id, &reason)
}

pub(super) fn handle_client_events<R: Runtime>(
    ctx: &mut SessionThreadCtx<R>,
    client: &mut Client,
    tracker: &mut TurnTracker,
) {
    let events = client.take_events();
    for ev in events {
        match ev {
            ClientEvent::SessionStarted {
                session_id,
                resumed,
                ..
            } => {
                ctx.session_resumed = resumed;
                if !session_id.is_empty() {
                    let mut guard = ctx.snapshot.lock().unwrap_or_else(|e| e.into_inner());
                    guard.acp_session_id = session_id;
                }
                let event = make_status_event(
                    &ctx.session_id,
                    "ready",
                    Some(if resumed {
                        "ACP session resumed".to_owned()
                    } else {
                        "ACP session established".to_owned()
                    }),
                    tracker.turn_id.clone(),
                );
                emit_and_buffer_event(&ctx.app, &ctx.snapshot, event);
            }
            ClientEvent::Opened { .. } => {
                ctx.initial_config.clear();
                ctx.initial_bool_config.clear();
                let real_sid = client.session_id(&ctx.session_id);
                let caps = AcpCapabilitiesDto {
                    agent_name: if client.agent_name().is_empty() {
                        ctx.agent_id.clone()
                    } else {
                        client.agent_name().to_owned()
                    },
                    agent_version: client.agent_version().to_owned(),
                    images: client.takes_images(),
                    embedded_context: client.takes_embedded(),
                    resumes: client.resumes(),
                    protocol_version: PROTOCOL_VERSION,
                };
                {
                    let mut guard = ctx.snapshot.lock().unwrap_or_else(|e| e.into_inner());
                    if !caps.agent_name.is_empty() {
                        guard.agent_name = caps.agent_name.clone();
                    }
                    if !real_sid.is_empty() {
                        guard.acp_session_id = real_sid;
                    }
                    guard.capabilities = caps;
                    if guard.status == "starting" {
                        guard.status = "ready".to_owned();
                    }
                }
                if let Some(reply) = ctx.startup_tx.take() {
                    let _ = reply.send(Ok(()));
                }
                let event = make_status_event(
                    &ctx.session_id,
                    "ready",
                    Some("ACP agent ready".to_owned()),
                    None,
                );
                emit_and_buffer_event(&ctx.app, &ctx.snapshot, event);
            }
            ClientEvent::Progress { text, thoughts, .. } => {
                let_go_of_unsent(ctx, tracker);
                let delta = text
                    .strip_prefix(&tracker.prev_text)
                    .unwrap_or(&text)
                    .to_owned();
                tracker.prev_text.clone_from(&text);
                let msg_id = tracker
                    .assistant_msg_id
                    .get_or_insert_with(|| next_id("acp_msg"))
                    .clone();
                let thoughts_opt = if thoughts.is_empty() {
                    None
                } else {
                    Some(thoughts.clone())
                };
                {
                    let mut guard = ctx.snapshot.lock().unwrap_or_else(|e| e.into_inner());
                    if let Some(existing) = guard.messages.iter_mut().find(|m| m.id == msg_id) {
                        existing.text = text.clone();
                        existing.thoughts = thoughts_opt.clone();
                        existing.status = Some("streaming".to_owned());
                    } else {
                        guard.push_message(AcpMessageDto {
                            id: msg_id,
                            role: "assistant".to_owned(),
                            text: text.clone(),
                            thoughts: thoughts_opt.clone(),
                            status: Some("streaming".to_owned()),
                            turn_id: tracker.turn_id.clone(),
                            timestamp_ms: current_utc_ms(),
                        });
                    }
                }
                let event = AcpEventDto {
                    session_id: ctx.session_id.clone(),
                    kind: "delta".to_owned(),
                    turn_id: tracker.turn_id.clone(),
                    text: Some(text),
                    delta: Some(delta),
                    thoughts: thoughts_opt,
                    status: Some("working".to_owned()),
                    message: None,
                    stop_reason: None,
                    error: None,
                    approval: None,
                    session_info: None,
                    activity: None,
                    plugin_event: None,
                    timestamp_ms: current_utc_ms(),
                };
                emit_and_buffer_event(&ctx.app, &ctx.snapshot, event);
            }
            ClientEvent::Status { text, .. } => {
                let event = make_status_event(
                    &ctx.session_id,
                    "working",
                    if text.is_empty() { None } else { Some(text) },
                    tracker.turn_id.clone(),
                );
                emit_and_buffer_event(&ctx.app, &ctx.snapshot, event);
            }
            ClientEvent::PermissionAsked { permission, .. } => {
                let_go_of_unsent(ctx, tracker);
                let req_id = next_id("perm");
                let dto = permission_to_dto(req_id, &permission);
                // Stage 4: `tools/pre-execute` middleware may VETO (fail-closed) an incoming
                // permission request, but can NEVER auto-approve it — if not vetoed, we always
                // present `toolApproval` for explicit user confirmation.
                if let Some(deny_reason) =
                    super::plugin_hooks::evaluate_acp_permission_middleware(ctx, tracker, &dto)
                {
                    let chosen = choose_permission_option(&dto, false, None);
                    let resolved_event = AcpEventDto {
                        session_id: ctx.session_id.clone(),
                        kind: "toolApprovalResolved".to_owned(),
                        turn_id: tracker.turn_id.clone(),
                        text: None,
                        delta: None,
                        thoughts: None,
                        status: Some("working".to_owned()),
                        message: Some(format!("Blocked by middleware: {deny_reason}")),
                        stop_reason: None,
                        error: None,
                        approval: Some(dto),
                        session_info: None,
                        activity: None,
                        plugin_event: None,
                        timestamp_ms: current_utc_ms(),
                    };
                    emit_and_buffer_event(&ctx.app, &ctx.snapshot, resolved_event);
                    client.answer(&ctx.session_id, &chosen);
                    continue;
                }
                {
                    let mut guard = ctx.snapshot.lock().unwrap_or_else(|e| e.into_inner());
                    guard.status = "waiting_approval".to_owned();
                    guard.pending_approvals.push(dto.clone());
                }
                let event = AcpEventDto {
                    session_id: ctx.session_id.clone(),
                    kind: "toolApproval".to_owned(),
                    turn_id: tracker.turn_id.clone(),
                    text: None,
                    delta: None,
                    thoughts: None,
                    status: Some("waiting_approval".to_owned()),
                    message: Some(dto.title.clone()),
                    stop_reason: None,
                    error: None,
                    approval: Some(dto),
                    session_info: None,
                    activity: None,
                    plugin_event: None,
                    timestamp_ms: current_utc_ms(),
                };
                emit_and_buffer_event(&ctx.app, &ctx.snapshot, event);
            }
            ClientEvent::Finished {
                text, stop_reason, ..
            } => {
                let_go_of_unsent(ctx, tracker);
                // Stage 4: bounded `agent/turn-stopping` continuation check (strictly capped at
                // `MAX_TURN_CONTINUATIONS = 2` and skipped on cancelled turns).
                if let Some(follow_up) = super::plugin_hooks::evaluate_acp_turn_stopping(
                    ctx,
                    tracker,
                    &stop_reason,
                    &text,
                ) {
                    tracker.continuation_count = tracker.continuation_count.saturating_add(1);
                    if super::session_worker::dispatch_continuation_turn(
                        ctx, client, tracker, follow_up,
                    ) {
                        continue;
                    }
                }
                let turn_id = tracker.turn_id.clone();
                let msg_id = tracker
                    .assistant_msg_id
                    .clone()
                    .unwrap_or_else(|| next_id("acp_msg"));
                {
                    let mut guard = ctx.snapshot.lock().unwrap_or_else(|e| e.into_inner());
                    if let Some(existing) = guard.messages.iter_mut().find(|m| m.id == msg_id) {
                        if !text.is_empty() {
                            existing.text = text.clone();
                        }
                        existing.status = Some("done".to_owned());
                    } else if !text.is_empty() {
                        guard.push_message(AcpMessageDto {
                            id: msg_id,
                            role: "assistant".to_owned(),
                            text: text.clone(),
                            thoughts: None,
                            status: Some("done".to_owned()),
                            turn_id: turn_id.clone(),
                            timestamp_ms: current_utc_ms(),
                        });
                    }
                    guard.status = "ready".to_owned();
                    guard.ended_at_ms = Some(current_utc_ms());
                }
                let collected_audit = std::mem::take(&mut tracker.plugin_events);
                super::plugin_hooks::record_acp_plugin_audit_events(ctx, &collected_audit);
                tracker.reset();
                let event = AcpEventDto {
                    session_id: ctx.session_id.clone(),
                    kind: "done".to_owned(),
                    turn_id,
                    text: Some(text),
                    delta: None,
                    thoughts: None,
                    status: Some("ready".to_owned()),
                    message: None,
                    stop_reason: Some(stop_reason),
                    error: None,
                    approval: None,
                    session_info: None,
                    activity: None,
                    plugin_event: None,
                    timestamp_ms: current_utc_ms(),
                };
                emit_and_buffer_event(&ctx.app, &ctx.snapshot, event);
                // If messages were queued while this turn ran and queue is not held, start the next.
                // Peek first and pop atomically with `messages.push` inside `begin_turn_from_queue`
                // so exiting the app at turn-end never loses the prompt in neither place.
                let _ = dispatch_next_queued_prompt(ctx, client, tracker, false);
            }
            ClientEvent::Failed { failure, .. } => {
                let stderr_hint = ctx.snapshot.lock().ok().and_then(|g| g.last_stderr.clone());
                let mut detail = format_acp_failure(&failure, stderr_hint.as_deref());
                let turn_id = tracker.turn_id.clone();
                let unsent = ctx.unsent_prompt.take();
                if let Some(link) = &tracker.link
                    && !link.is_ended()
                {
                    detail = if unsent.is_some() {
                        // (Said by the computer of what goes before the message: of its session.)
                        link.refusal_text(&detail)
                    } else {
                        link.error_text(&detail)
                    };
                    link.forget_prompt();
                }
                let is_given_back = unsent.is_some_and(|unsent| {
                    ctx.give_back(unsent.ticket, &unsent.message_id, &detail)
                });
                {
                    let mut guard = ctx.snapshot.lock().unwrap_or_else(|e| e.into_inner());
                    guard.end_unfinished_answer();
                    guard.status = "error".to_owned();
                    // (The reason is told with a message given back, not in the thread.)
                    guard.error = (!is_given_back).then(|| detail.clone());
                    guard.ended_at_ms = Some(current_utc_ms());
                    guard.pending_approvals.clear();
                    if !guard.queued_prompts.is_empty() {
                        guard.queue_held = true;
                    }
                }
                if let Some(reply) = ctx.startup_tx.take() {
                    let _ = reply.send(Err(detail.clone()));
                }
                tracker.reset();
                let event = AcpEventDto {
                    session_id: ctx.session_id.clone(),
                    kind: "error".to_owned(),
                    turn_id,
                    text: None,
                    delta: None,
                    thoughts: None,
                    status: Some("error".to_owned()),
                    message: None,
                    stop_reason: is_given_back.then(|| UNSENT_STOP_REASON.to_owned()),
                    error: Some(detail),
                    approval: None,
                    session_info: None,
                    activity: None,
                    plugin_event: None,
                    timestamp_ms: current_utc_ms(),
                };
                emit_and_buffer_event(&ctx.app, &ctx.snapshot, event);
            }
            ClientEvent::AuthRequired {
                message, methods, ..
            } => {
                let method_names: Vec<&str> = methods.iter().map(|m| m.name.as_str()).collect();
                let mut detail = if !message.trim().is_empty() {
                    message
                } else if !method_names.is_empty() {
                    format!(
                        "Authentication required by ACP agent ({})",
                        method_names.join(", ")
                    )
                } else {
                    "Authentication required by ACP agent".to_owned()
                };
                if ctx.agent_id == "antigravity" && !detail.contains("agy login") {
                    detail.push_str(" — run `agy login` in a terminal to sign in.");
                }
                if tracker.link.is_some() {
                    // (Nobody signs in on another computer from here.)
                    tracker.end_reason = Some(detail);
                    continue;
                }
                {
                    let mut guard = ctx.snapshot.lock().unwrap_or_else(|e| e.into_inner());
                    guard.status = "error".to_owned();
                    guard.error = Some(detail.clone());
                    if !guard.queued_prompts.is_empty() {
                        guard.queue_held = true;
                    }
                }
                if let Some(reply) = ctx.startup_tx.take() {
                    let _ = reply.send(Err(detail.clone()));
                }
                let event = AcpEventDto {
                    session_id: ctx.session_id.clone(),
                    kind: "error".to_owned(),
                    turn_id: tracker.turn_id.clone(),
                    text: None,
                    delta: None,
                    thoughts: None,
                    status: Some("error".to_owned()),
                    message: None,
                    stop_reason: None,
                    error: Some(detail),
                    approval: None,
                    session_info: None,
                    activity: None,
                    plugin_event: None,
                    timestamp_ms: current_utc_ms(),
                };
                emit_and_buffer_event(&ctx.app, &ctx.snapshot, event);
                // (The turn is over, as after any failure: the next message is taken, by an agent
                // that may be signed in by then.)
                client.cancel(&ctx.session_id);
                tracker.reset();
            }
            ClientEvent::SessionChanged { key } => {
                let dto = session_info_to_dto(&client.session(&key));
                let real_sid = client.session_id(&ctx.session_id);
                {
                    let mut guard = ctx.snapshot.lock().unwrap_or_else(|e| e.into_inner());
                    if !real_sid.is_empty() {
                        guard.acp_session_id = real_sid;
                    }
                    guard.session_info = Some(dto.clone());
                }
                let event = AcpEventDto {
                    session_id: ctx.session_id.clone(),
                    kind: "sessionInfo".to_owned(),
                    turn_id: tracker.turn_id.clone(),
                    text: None,
                    delta: None,
                    thoughts: None,
                    status: None,
                    message: (!dto.title.is_empty()).then(|| dto.title.clone()),
                    stop_reason: None,
                    error: None,
                    approval: None,
                    session_info: Some(dto),
                    activity: None,
                    plugin_event: None,
                    timestamp_ms: current_utc_ms(),
                };
                emit_and_buffer_event(&ctx.app, &ctx.snapshot, event);
            }
            ClientEvent::ActivityChanged { key } => {
                if let Some(state) = client.turn(&key).or_else(|| client.last_turn(&key)) {
                    let dto = turn_state_to_activity_dto(state);
                    {
                        let mut guard = ctx.snapshot.lock().unwrap_or_else(|e| e.into_inner());
                        guard.activity = Some(dto.clone());
                    }
                    let event = AcpEventDto {
                        session_id: ctx.session_id.clone(),
                        kind: "activity".to_owned(),
                        turn_id: tracker.turn_id.clone(),
                        text: None,
                        delta: None,
                        thoughts: None,
                        status: Some("working".to_owned()),
                        message: (!dto.status.is_empty()).then(|| dto.status.clone()),
                        stop_reason: None,
                        error: None,
                        approval: None,
                        session_info: None,
                        activity: Some(dto),
                        plugin_event: None,
                        timestamp_ms: current_utc_ms(),
                    };
                    emit_and_buffer_event(&ctx.app, &ctx.snapshot, event);
                }
            }
            ClientEvent::OwnTurnStarted { .. }
            | ClientEvent::BackgroundChanged { .. }
            | ClientEvent::ExtensionNotified { .. }
            | ClientEvent::Request { .. }
            | ClientEvent::ExtensionRequest { .. } => {}
        }
    }
}
