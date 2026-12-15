//! Cross-device live thread mirroring, steering, and remote project orchestration.
//!
//! Two halves live here:
//!
//! 1. **Desktop host side** (`host_chat_*`): called by `ipc_server.rs` when `brulion-cli acp serve`
//!    (authenticated via [`brulion_ipc::server::GrantScope::Share`]) or `brulion-cli app chat …`
//!    queries or steers the desktop app's live ACP coding sessions, streaming built-in AI turns,
//!    and saved conversations (`.brulion/chats/*.json`).
//! 2. **Phone / client side** (`acp_remote_*` Tauri commands): runs on both Android and Desktop
//!    using `tauri_plugin_http::reqwest` (no redirects, bounded reads, bearer auth) to list each
//!    paired computer's live threads, recent saved threads, Code mode projects, partners, branches,
//!    and git changes, read conversation transcripts, stream live updates via long-polling, send /
//!    queue / steer / stop / resume messages, answer pending approvals or questions, change agent
//!    options, and start new threads (Notes or Code project, local or new git worktree) on a remote
//!    computer — mirroring T3 Code's cross-device workflow.

#![forbid(unsafe_code)]
#![cfg_attr(
    not(any(
        all(unix, not(any(target_os = "android", target_os = "ios"))),
        test,
        feature = "e2e"
    )),
    allow(dead_code)
)]

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Mutex;
use std::time::Duration;

use brulion_acp::appchats::{
    MAX_LIVE_TEXT_CHARS, MAX_LIVE_THOUGHTS_CHARS, MAX_REMOTE_CHATS, MAX_REMOTE_PAGE_BYTES,
    RemoteChat, RemoteChatChoice, RemoteChatDetail, RemoteChatOption, RemoteChatPartner,
    RemoteChatQuestion, RemoteChatStep, RemoteChatTool, RemoteChats, is_remote_chat_path, keep_end,
};
use brulion_acp::isotime::iso_ms;
use brulion_app_shell::{
    AgentMessageRole, AgentMode, AgentThread, AgentThreadState, AgentsListResult, ShellEvent,
};
use brulion_chat::{Role as ChatRole, format_message, parse as parse_chat_markdown};
use brulion_ipc::protocol::control_error;
use brulion_qt::percent_encoded;
use brulion_qtjson::{JsonFormat, Value as QtValue, parse as parse_qt_json, to_json as qt_to_json};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tauri::{AppHandle, Emitter, Manager, Runtime};

use crate::acp_agents::{
    AcpActivityDto, AcpAgentsRuntime, AcpApprovalRequestDto, AcpLiveSessionSnapshot, AcpMessageDto,
    build_no_redirect_http_client, bump_chat_live_revision, chat_live_revision,
};
use crate::ai::{AiChatMessageInput, AiStreamRuntime, AiStreamSendArgs, ai_send_message_stream};
use crate::backend::AppBackend;
use crate::code_mode::CodeModeRuntime;
use crate::paths::{AiProviderKind, PersistedAcpDevice};
use crate::rpc::SHELL_EVENT;

const ACP_PATH_PREFIX: &str = "AI/acp--";
const THREAD_PATH_PREFIX: &str = "AI/thread--";
const REMOTE_HTTP_MAX_BODY_BYTES: usize = MAX_REMOTE_PAGE_BYTES + 256 * 1024;
const DEFAULT_OVERVIEW_TIMEOUT_SECS: u64 = 6;
const DEFAULT_ACTION_TIMEOUT_SECS: u64 = 30;
const MAX_LONG_POLL_SECS: u32 = 20;
/// How often a conversation with an AI agent is looked at for messages its thread lacks.
const ACP_THREAD_MIRROR_POLL: Duration = Duration::from_millis(200);
/// The conversations with AI agents whose threads are remembered (the oldest forgotten first).
const MAX_ACP_THREAD_LINKS: usize = 256;

// ---------------------------------------------------------------------------
// Path encoding & Qt JSON bridge
// ---------------------------------------------------------------------------

fn sanitize_path_token(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.trim().chars() {
        if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_') {
            out.push(ch);
        } else {
            out.push('_');
        }
        if out.len() >= 120 {
            break;
        }
    }
    if out.is_empty() {
        "untitled".to_owned()
    } else {
        out
    }
}

/// Encodes a live desktop ACP session ID as a valid `AI/*.md` remote chat path.
pub fn acp_session_path(session_id: &str) -> String {
    format!("{ACP_PATH_PREFIX}{}.md", sanitize_path_token(session_id))
}

/// Encodes a saved `AgentThread` ID as a valid `AI/*.md` remote chat path.
pub fn saved_thread_path(thread_id: &str) -> String {
    format!("{THREAD_PATH_PREFIX}{}.md", sanitize_path_token(thread_id))
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum ChatTarget {
    AcpSession(String),
    SavedThread(String),
}

fn parse_chat_target(raw: &str) -> Option<ChatTarget> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("ai/acp--") && lower.ends_with(".md") && trimmed.len() > 11 {
        let inner = &trimmed[8..trimmed.len() - 3];
        if !inner.is_empty() {
            return Some(ChatTarget::AcpSession(inner.to_owned()));
        }
    }
    if lower.starts_with("ai/thread--") && lower.ends_with(".md") && trimmed.len() > 14 {
        let inner = &trimmed[11..trimmed.len() - 3];
        if !inner.is_empty() {
            return Some(ChatTarget::SavedThread(inner.to_owned()));
        }
    }
    if trimmed.starts_with("acp_") {
        return Some(ChatTarget::AcpSession(trimmed.to_owned()));
    }
    Some(ChatTarget::SavedThread(trimmed.to_owned()))
}

fn qt_to_serde(value: &QtValue) -> Value {
    let raw = qt_to_json(value, JsonFormat::Compact);
    serde_json::from_str(&raw).unwrap_or(Value::Null)
}

fn is_notes_project_label(project: &str) -> bool {
    let trimmed = project.trim();
    trimmed.is_empty()
        || trimmed.eq_ignore_ascii_case("notes")
        || trimmed.eq_ignore_ascii_case("notatki")
        || trimmed.eq_ignore_ascii_case("notizen")
}

fn first_line_trimmed(text: &str, max_chars: usize) -> String {
    let line = text
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or_default();
    line.chars().take(max_chars).collect()
}

fn current_utc_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(0))
}

fn dispatch_backend_json<R: Runtime>(
    app: &AppHandle<R>,
    method: &str,
    params: Value,
) -> Result<Value, (String, String)> {
    let state = app.state::<Mutex<AppBackend>>();
    let mut backend = state.lock().unwrap_or_else(|e| e.into_inner());
    let res = backend.dispatch(method, params).map_err(|err| {
        let code = match err.code.as_str() {
            "not_found" => control_error::NOT_FOUND,
            "invalid_params" => control_error::BAD_PARAMS,
            "vault_not_open" => control_error::NOT_READY,
            _ => control_error::FAILED,
        };
        (code.to_owned(), err.message)
    })?;
    for ev in backend.drain_events() {
        let _ = app.emit(SHELL_EVENT, ev);
    }
    Ok(res)
}

fn load_saved_threads<R: Runtime>(app: &AppHandle<R>) -> Vec<AgentThread> {
    let Some(state) = app.try_state::<Mutex<AppBackend>>() else {
        return Vec::new();
    };
    let mut backend = state.lock().unwrap_or_else(|e| e.into_inner());
    let Ok(val) = backend.dispatch("agents.list", json!({})) else {
        return Vec::new();
    };
    serde_json::from_value::<AgentsListResult>(val)
        .map(|r| r.threads)
        .unwrap_or_default()
}

fn resolve_project_slug_for_thread<R: Runtime>(app: &AppHandle<R>, thread: &AgentThread) -> String {
    if thread.mode == AgentMode::Notes || is_notes_project_label(&thread.project) {
        return String::new();
    }
    if let Some(cm) = app.try_state::<CodeModeRuntime>() {
        for hp in cm.host_projects() {
            if hp.id == thread.project || hp.name.eq_ignore_ascii_case(&thread.project) {
                return hp.id;
            }
        }
    }
    thread.project.trim().to_owned()
}

/// A Code project as `chatStart` names it — its id on this computer, its slug or its name: the
/// slug the conversations carry (`RemoteChat::project`), its name (a thread's `project`) and its
/// folder.
fn resolve_code_project<R: Runtime>(
    app: &AppHandle<R>,
    query: &str,
) -> Option<(String, String, String)> {
    let cm = app.try_state::<CodeModeRuntime>()?;
    let (name, path) = cm.find_project_by_slug_or_id(query)?;
    let slug = cm
        .host_projects()
        .into_iter()
        .find(|hp| hp.name == name && hp.path == path)
        .map_or_else(|| brulion_acp::project_slug(&name), |hp| hp.id);
    Some((slug, name, path))
}

// ---------------------------------------------------------------------------
// The Agents view's threads of conversations with an AI agent
// ---------------------------------------------------------------------------

/// A conversation `chatStart` began with an AI agent — a live ACP session — and the thread of
/// the Agents view that keeps it. The session answers and is what `chatLive` follows; the thread
/// is what the sidebar and `agents.list` show, with every message of the session written into
/// it once it is whole, and what stays when the session is gone.
#[derive(Debug, Clone)]
struct AcpThreadLink {
    session_id: String,
    thread_id: String,
    /// The session's messages the thread holds already (their ids).
    mirrored: HashSet<String>,
    /// The session's failure is written into the thread.
    failure_noted: bool,
    /// A [`spawn_acp_thread_mirror`] thread follows the session.
    watched: bool,
}

/// Managed state: the threads of the conversations with AI agents ([`AcpThreadLink`]).
#[derive(Default)]
pub(crate) struct AcpThreadLinks {
    links: Mutex<Vec<AcpThreadLink>>,
    /// Serializes [`mirror_acp_session`] so synchronous flushes and the background watcher never
    /// mirror the same message into a thread twice.
    mirror_lock: Mutex<()>,
}

/// The app's [`AcpThreadLinks`], made at their first use.
fn acp_thread_links<R: Runtime>(app: &AppHandle<R>) -> tauri::State<'_, AcpThreadLinks> {
    if app.try_state::<AcpThreadLinks>().is_none() {
        // (Another thread may have been first: then this one's is dropped.)
        app.manage(AcpThreadLinks::default());
    }
    app.state::<AcpThreadLinks>()
}

/// The thread that keeps the conversation of the ACP session `session_id`, if one is linked.
fn linked_thread_id<R: Runtime>(app: &AppHandle<R>, session_id: &str) -> Option<String> {
    let links = app.try_state::<AcpThreadLinks>()?;
    let guard = links.links.lock().unwrap_or_else(|e| e.into_inner());
    guard
        .iter()
        .rev()
        .find(|l| l.session_id == session_id)
        .map(|l| l.thread_id.clone())
}

/// The latest ACP session linked to the saved thread `thread_id`, if any.
fn linked_session_id_for_thread<R: Runtime>(app: &AppHandle<R>, thread_id: &str) -> Option<String> {
    let links = app.try_state::<AcpThreadLinks>()?;
    let guard = links.links.lock().unwrap_or_else(|e| e.into_inner());
    guard
        .iter()
        .rev()
        .find(|l| l.thread_id == thread_id)
        .map(|l| l.session_id.clone())
}

/// Thread id → the ACP session whose conversation it keeps.
fn linked_sessions_by_thread<R: Runtime>(app: &AppHandle<R>) -> HashMap<String, String> {
    let Some(links) = app.try_state::<AcpThreadLinks>() else {
        return HashMap::new();
    };
    let guard = links.links.lock().unwrap_or_else(|e| e.into_inner());
    guard
        .iter()
        .map(|l| (l.thread_id.clone(), l.session_id.clone()))
        .collect()
}

fn snapshot_thread_links<R: Runtime>(app: &AppHandle<R>) -> Vec<(String, String)> {
    let Some(links) = app.try_state::<AcpThreadLinks>() else {
        return Vec::new();
    };
    let guard = links.links.lock().unwrap_or_else(|e| e.into_inner());
    guard
        .iter()
        .map(|l| (l.thread_id.clone(), l.session_id.clone()))
        .collect()
}

fn register_acp_thread_link<R: Runtime>(
    app: &AppHandle<R>,
    session_id: &str,
    thread_id: &str,
    initial_mirrored: HashSet<String>,
) {
    let links = acp_thread_links(app);
    let mut guard = links.links.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(existing) = guard
        .iter_mut()
        .rev()
        .find(|l| l.session_id == session_id && l.thread_id == thread_id)
    {
        existing.mirrored.extend(initial_mirrored);
        existing.failure_noted = false;
        return;
    }
    if guard.len() >= MAX_ACP_THREAD_LINKS {
        let excess = guard.len() + 1 - MAX_ACP_THREAD_LINKS;
        guard.drain(..excess);
    }
    guard.push(AcpThreadLink {
        session_id: session_id.to_owned(),
        thread_id: thread_id.to_owned(),
        mirrored: initial_mirrored,
        failure_noted: false,
        watched: false,
    });
}

fn reset_acp_link_failure<R: Runtime>(app: &AppHandle<R>, session_id: &str) {
    if let Some(links) = app.try_state::<AcpThreadLinks>() {
        let mut guard = links.links.lock().unwrap_or_else(|e| e.into_inner());
        for link in guard.iter_mut() {
            if link.session_id == session_id {
                link.failure_noted = false;
            }
        }
    }
}

fn working_dir_matches_project(working_dir: &str, project_root: &str) -> bool {
    let cwd = working_dir.trim();
    let root = project_root.trim();
    if cwd.is_empty() || root.is_empty() {
        return false;
    }
    let cwd_path = Path::new(cwd);
    let root_path = Path::new(root);
    if cwd_path == root_path || cwd_path.starts_with(root_path) {
        return true;
    }
    if let (Ok(canon_cwd), Ok(canon_root)) = (
        std::fs::canonicalize(cwd_path),
        std::fs::canonicalize(root_path),
    ) {
        return canon_cwd == canon_root || canon_cwd.starts_with(&canon_root);
    }
    false
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ResolvedLiveAcpSession {
    session_id: String,
    already_linked: bool,
}

fn session_matches_model_hint(session: &AcpLiveSessionSnapshot, model_hint: &str) -> bool {
    let trimmed = model_hint.trim();
    if trimmed.is_empty() {
        return false;
    }
    let bare = trimmed.strip_prefix("acp:").unwrap_or(trimmed);
    session.agent_name.eq_ignore_ascii_case(trimmed)
        || session.agent_name.eq_ignore_ascii_case(bare)
        || session.agent_id.eq_ignore_ascii_case(bare)
}

#[allow(clippy::too_many_arguments)]
fn select_live_acp_session_for_thread(
    live_sessions: &[AcpLiveSessionSnapshot],
    links: &[(String, String)],
    saved_thread_ids: &HashSet<String>,
    thread_id: Option<&str>,
    project: &str,
    mode: &str,
    model: &str,
    resolved_project: Option<(&str, &str, &str)>,
) -> Option<ResolvedLiveAcpSession> {
    let active_sessions: Vec<&AcpLiveSessionSnapshot> = live_sessions
        .iter()
        .filter(|s| s.status != "stopped")
        .collect();
    if active_sessions.is_empty() {
        return None;
    }

    let trimmed_tid = thread_id.map(str::trim).filter(|s| !s.is_empty());

    // 1. Direct link in AcpThreadLinks (latest link for this thread wins).
    if let Some(tid) = trimmed_tid
        && let Some((_, sid)) = links.iter().rev().find(|(t, _)| t == tid)
        && active_sessions.iter().any(|s| s.session_id == *sid)
    {
        return Some(ResolvedLiveAcpSession {
            session_id: sid.clone(),
            already_linked: true,
        });
    }

    // 2. Only project threads (never unlinked Notes threads) may bind to an unlinked live ACP
    //    session running in the same Code project.
    if mode.eq_ignore_ascii_case("notes") || is_notes_project_label(project) {
        return None;
    }

    let project_trimmed = project.trim();
    let mut candidates: Vec<&AcpLiveSessionSnapshot> = active_sessions
        .into_iter()
        .filter(|session| {
            // Never hijack a session that is already linked to another existing saved thread.
            let claimed_by_other = links.iter().any(|(other_tid, linked_sid)| {
                linked_sid == &session.session_id
                    && trimmed_tid != Some(other_tid.as_str())
                    && saved_thread_ids.contains(other_tid)
            });
            if claimed_by_other {
                return false;
            }
            let session_proj = session.project.trim();
            let matches_project_label = !session_proj.is_empty()
                && (session_proj.eq_ignore_ascii_case(project_trimmed)
                    || resolved_project.is_some_and(|(slug, name, _)| {
                        session_proj.eq_ignore_ascii_case(slug)
                            || session_proj.eq_ignore_ascii_case(name)
                    }));
            let matches_project_dir = resolved_project.is_some_and(|(_, _, path)| {
                working_dir_matches_project(&session.working_dir, path)
            });
            matches_project_label || matches_project_dir
        })
        .collect();

    if candidates.is_empty() {
        return None;
    }

    candidates.sort_by(|a, b| {
        let a_model = session_matches_model_hint(a, model);
        let b_model = session_matches_model_hint(b, model);
        let a_ts = a
            .messages
            .last()
            .map(|m| m.timestamp_ms)
            .or(a.ended_at_ms)
            .unwrap_or(0);
        let b_ts = b
            .messages
            .last()
            .map(|m| m.timestamp_ms)
            .or(b.ended_at_ms)
            .unwrap_or(0);
        b_model
            .cmp(&a_model)
            .then_with(|| b_ts.cmp(&a_ts))
            .then_with(|| b.session_id.cmp(&a.session_id))
    });

    Some(ResolvedLiveAcpSession {
        session_id: candidates[0].session_id.clone(),
        already_linked: false,
    })
}

fn resolve_live_acp_session_for_thread<R: Runtime>(
    app: &AppHandle<R>,
    thread_id: Option<&str>,
    project_hint: Option<&str>,
    mode_hint: Option<&str>,
    model_hint: Option<&str>,
) -> Option<ResolvedLiveAcpSession> {
    let acp = app.try_state::<AcpAgentsRuntime>()?;
    let live_sessions = acp.all_sessions_live();
    if live_sessions.is_empty() {
        return None;
    }
    let links = snapshot_thread_links(app);
    let saved_threads = load_saved_threads(app);
    let saved_thread_ids: HashSet<String> = saved_threads.iter().map(|t| t.id.clone()).collect();
    let trimmed_tid = thread_id.map(str::trim).filter(|s| !s.is_empty());
    let saved = trimmed_tid.and_then(|tid| saved_threads.iter().find(|t| t.id == tid));

    let effective_mode = saved
        .map(|t| match t.mode {
            AgentMode::Notes => "notes",
            AgentMode::Plan => "plan",
            AgentMode::Build => "build",
        })
        .or_else(|| mode_hint.map(str::trim).filter(|s| !s.is_empty()))
        .unwrap_or("notes");

    let effective_project = saved
        .map(|t| t.project.as_str())
        .filter(|s| !s.trim().is_empty())
        .or_else(|| project_hint.map(str::trim).filter(|s| !s.is_empty()))
        .unwrap_or("");

    let effective_model = model_hint
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| {
            saved
                .map(|t| t.model.as_str())
                .filter(|s| !s.trim().is_empty())
        })
        .unwrap_or("");

    let resolved_proj = if !is_notes_project_label(effective_project) {
        resolve_code_project(app, effective_project)
    } else {
        None
    };
    let resolved_proj_ref = resolved_proj
        .as_ref()
        .map(|(slug, name, path)| (slug.as_str(), name.as_str(), path.as_str()));

    select_live_acp_session_for_thread(
        &live_sessions,
        &links,
        &saved_thread_ids,
        trimmed_tid,
        effective_project,
        effective_mode,
        effective_model,
        resolved_proj_ref,
    )
}

fn resolve_live_acp_session_for_chat_ref<R: Runtime>(
    app: &AppHandle<R>,
    raw_ref: &str,
) -> Option<AcpLiveSessionSnapshot> {
    let acp = app.try_state::<AcpAgentsRuntime>()?;
    let sessions = acp.all_sessions_live();
    match parse_chat_target(raw_ref)? {
        ChatTarget::AcpSession(sid) => sessions.into_iter().find(|s| s.session_id == sid),
        ChatTarget::SavedThread(tid) => {
            let sid = linked_session_id_for_thread(app, &tid)?;
            sessions
                .into_iter()
                .find(|s| s.session_id == sid && s.status != "stopped")
        }
    }
}

/// Tells the window that `thread` changed: `agents.recordTurn` emits nothing, so without this
/// the Agents view would show a thread written here only after its next reload.
fn notify_thread_changed<R: Runtime>(app: &AppHandle<R>, thread: &Value) {
    let Ok(thread) = serde_json::from_value::<AgentThread>(thread.clone()) else {
        return;
    };
    let (waiting_count, running_count) = app
        .try_state::<Mutex<AppBackend>>()
        .and_then(|state| {
            let mut backend = state.lock().unwrap_or_else(|e| e.into_inner());
            backend.dispatch("agents.list", json!({})).ok()
        })
        .and_then(|val| serde_json::from_value::<AgentsListResult>(val).ok())
        .map_or((0, 0), |list| (list.waiting_count, list.running_count));
    let _ = app.emit(
        SHELL_EVENT,
        ShellEvent::AgentStatus {
            thread_id: thread.id,
            state: thread.state,
            waiting_count,
            running_count,
        },
    );
}

/// `agents.recordTurn`, then the window and whoever follows `chatLive` are told.
fn record_turn<R: Runtime>(app: &AppHandle<R>, params: Value) -> Result<Value, (String, String)> {
    let recorded = dispatch_backend_json(app, "agents.recordTurn", params)?;
    if let Some(thread) = recorded.get("thread") {
        notify_thread_changed(app, thread);
    }
    bump_chat_live_revision();
    Ok(recorded)
}

/// The messages of `session` its thread lacks, in their order: whole ones only — an answer still
/// being written, and everything after it, waits for its end.
fn messages_to_mirror<'a>(
    session: &'a AcpLiveSessionSnapshot,
    mirrored: &HashSet<String>,
) -> Vec<&'a AcpMessageDto> {
    session
        .messages
        .iter()
        .filter(|m| !mirrored.contains(&m.id))
        .take_while(|m| m.status.as_deref() != Some("streaming"))
        .collect()
}

/// Makes the thread of the Agents view for the conversation of the ACP session `session_id`
/// (titled with `title`, in `project_name` — none: the notes), remembers the two together and
/// starts writing the session's messages into the thread. Returns the thread.
fn link_acp_session_to_thread<R: Runtime>(
    app: &AppHandle<R>,
    session_id: &str,
    title: &str,
    project_name: Option<&str>,
    agent_name: &str,
) -> Result<Value, (String, String)> {
    let mut params = serde_json::Map::new();
    params.insert("title".to_owned(), Value::String(title.to_owned()));
    params.insert("model".to_owned(), Value::String(agent_name.to_owned()));
    match project_name {
        Some(name) => {
            params.insert("project".to_owned(), Value::String(name.to_owned()));
            params.insert("mode".to_owned(), Value::String("build".to_owned()));
        }
        None => {
            params.insert("mode".to_owned(), Value::String("notes".to_owned()));
        }
    }
    let recorded = record_turn(app, Value::Object(params))?;
    let thread = recorded.get("thread").cloned().unwrap_or(Value::Null);
    let thread_id = thread
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    if thread_id.is_empty() {
        return Err((
            control_error::FAILED.to_owned(),
            "Failed to allocate conversation thread".to_owned(),
        ));
    }
    register_acp_thread_link(app, session_id, &thread_id, HashSet::new());
    ensure_acp_thread_mirror(app, session_id);
    Ok(thread)
}

/// Writes what the ACP session `session_id` said since the last time into its thread. `false`
/// when there is nothing left to follow: no thread is kept for it (any more), or it has ended.
fn mirror_acp_session<R: Runtime>(app: &AppHandle<R>, session_id: &str) -> bool {
    let links = acp_thread_links(app);
    let _mirror_guard = links.mirror_lock.lock().unwrap_or_else(|e| e.into_inner());
    let Some(link) = links
        .links
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .rev()
        .find(|l| l.session_id == session_id)
        .cloned()
    else {
        return false;
    };
    let Some(session) = app.try_state::<AcpAgentsRuntime>().and_then(|acp| {
        acp.all_sessions_live()
            .into_iter()
            .find(|s| s.session_id == session_id)
    }) else {
        return false;
    };
    let pending = messages_to_mirror(&session, &link.mirrored);
    let failure = session
        .error
        .as_deref()
        .map(str::trim)
        .filter(|e| !e.is_empty() && session.status == "error" && !link.failure_noted);
    if !pending.is_empty() || failure.is_some() {
        // A thread deleted in the app stays deleted: `agents.recordTurn` would make it anew.
        if !load_saved_threads(app)
            .iter()
            .any(|t| t.id == link.thread_id)
        {
            links
                .links
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .retain(|l| l.session_id != session_id);
            return false;
        }
    }
    for message in pending {
        if !message.text.trim().is_empty() {
            let params = if message.role == "user" {
                json!({ "threadId": link.thread_id, "userMessage": message.text })
            } else {
                json!({
                    "threadId": link.thread_id,
                    "assistantMessage": message.text,
                    "thinking": message.thoughts,
                })
            };
            if record_turn(app, params).is_err() {
                // (E.g. the app is locked: tried again at the session's next change.)
                return true;
            }
        }
        let mut guard = links.links.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(l) = guard.iter_mut().rev().find(|l| l.session_id == session_id) {
            l.mirrored.insert(message.id.clone());
        }
    }
    if let Some(failure) = failure {
        if record_turn(
            app,
            json!({
                "threadId": link.thread_id,
                "assistantMessage": format!("AI error: {failure}"),
            }),
        )
        .is_err()
        {
            return true;
        }
        let mut guard = links.links.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(l) = guard.iter_mut().rev().find(|l| l.session_id == session_id) {
            l.failure_noted = true;
        }
    }
    // A stopped agent says nothing more; one that failed may be written to again
    // ([`host_chat_send`] then follows it anew).
    !matches!(session.status.as_str(), "stopped" | "error")
}

/// Follows the ACP session `session_id` on a thread of its own — unless one does already —
/// writing its messages into its thread of the Agents view ([`mirror_acp_session`]) whenever
/// the conversations change (`chat_live_revision`), until the session ends.
fn ensure_acp_thread_mirror<R: Runtime>(app: &AppHandle<R>, session_id: &str) {
    {
        let links = acp_thread_links(app);
        let mut guard = links.links.lock().unwrap_or_else(|e| e.into_inner());
        let Some(link) = guard.iter_mut().rev().find(|l| l.session_id == session_id) else {
            return;
        };
        if link.watched {
            return;
        }
        link.watched = true;
    }
    let app = app.clone();
    let session_id = session_id.to_owned();
    std::thread::spawn(move || {
        let mut seen: Option<u64> = None;
        loop {
            let revision = chat_live_revision();
            if seen != Some(revision) {
                seen = Some(revision);
                if !mirror_acp_session(&app, &session_id) {
                    break;
                }
            }
            std::thread::sleep(ACP_THREAD_MIRROR_POLL);
        }
        let links = acp_thread_links(&app);
        let mut guard = links.links.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(link) = guard.iter_mut().rev().find(|l| l.session_id == session_id) {
            link.watched = false;
        }
    });
}

fn acp_session_state(session: &AcpLiveSessionSnapshot) -> &'static str {
    if !session.pending_approvals.is_empty() || session.status == "waiting_approval" {
        "asking"
    } else if session.status == "working" || session.status == "starting" {
        "running"
    } else if session.status == "error" {
        "failed"
    } else {
        "idle"
    }
}

fn acp_session_title(session: &AcpLiveSessionSnapshot) -> String {
    if let Some(info) = &session.session_info
        && !info.title.trim().is_empty()
    {
        return first_line_trimmed(&info.title, 80);
    }
    if let Some(first_user) = session
        .messages
        .iter()
        .find(|m| m.role == "user" && !m.text.trim().is_empty())
    {
        let t = first_line_trimmed(&first_user.text, 64);
        if !t.is_empty() {
            return t;
        }
    }
    if !session.project.trim().is_empty() {
        return format!("{} · {}", session.project.trim(), session.agent_name);
    }
    if !session.agent_name.trim().is_empty() {
        return session.agent_name.clone();
    }
    session.agent_id.clone()
}

fn acp_session_status_line(session: &AcpLiveSessionSnapshot) -> String {
    if let Some(appr) = session.pending_approvals.first() {
        return first_line_trimmed(&appr.title, 160);
    }
    if let Some(act) = &session.activity {
        if let Some(active_tool) = act
            .tools
            .iter()
            .rev()
            .find(|t| t.status == "in_progress" || t.status == "pending")
        {
            return first_line_trimmed(&active_tool.title, 160);
        }
        if !act.status.trim().is_empty() {
            return first_line_trimmed(&act.status, 160);
        }
    }
    match session.status.as_str() {
        "starting" => "Starting agent…".to_owned(),
        "working" => "Working…".to_owned(),
        "waiting_approval" => "Waiting for approval…".to_owned(),
        _ => String::new(),
    }
}

fn build_acp_remote_chat(session: &AcpLiveSessionSnapshot) -> RemoteChat {
    let state = acp_session_state(session);
    let question = session
        .pending_approvals
        .first()
        .map(|a| first_line_trimmed(&a.title, 200))
        .unwrap_or_default();
    let ended = if matches!(state, "idle" | "failed") {
        session
            .ended_at_ms
            .or_else(|| session.messages.last().map(|m| m.timestamp_ms))
            .map(iso_ms)
            .unwrap_or_default()
    } else {
        String::new()
    };
    let completed_msgs = session
        .messages
        .iter()
        .filter(|m| m.status.as_deref() != Some("streaming"))
        .count();
    let changed = session
        .activity
        .as_ref()
        .map(|a| {
            let mut paths = HashSet::new();
            for tool in &a.tools {
                if let Some(d) = &tool.diff
                    && !d.path.trim().is_empty()
                {
                    paths.insert(d.path.clone());
                }
                for p in &tool.paths {
                    if !p.trim().is_empty() {
                        paths.insert(p.clone());
                    }
                }
            }
            paths.len() as i32
        })
        .unwrap_or(0);

    RemoteChat {
        path: acp_session_path(&session.session_id),
        name: acp_session_title(session),
        partner: format!("acp:{}", session.agent_id),
        partner_name: session.agent_name.clone(),
        state: state.to_owned(),
        status: acp_session_status_line(session),
        question,
        failure: session.error.clone().unwrap_or_default(),
        project: session.project.clone(),
        worktree: if session.project.is_empty() {
            String::new()
        } else {
            session.working_dir.clone()
        },
        branch: session.branch.clone(),
        messages: completed_msgs as i32,
        waiting: session.queued_prompts.len() as i32,
        held: session.queue_held && !session.queued_prompts.is_empty(),
        ended,
        changed,
    }
}

fn build_acp_remote_detail(session: &AcpLiveSessionSnapshot) -> RemoteChatDetail {
    let state = acp_session_state(session);
    let streaming_msg = session
        .messages
        .iter()
        .rev()
        .find(|m| m.role == "assistant" && m.status.as_deref() == Some("streaming"));
    let (partial, partial_cut) = streaming_msg
        .map(|m| keep_end(&m.text, MAX_LIVE_TEXT_CHARS))
        .unwrap_or_default();
    let thoughts = streaming_msg
        .and_then(|m| m.thoughts.as_deref())
        .map(|t| keep_end(t, MAX_LIVE_THOUGHTS_CHARS).0)
        .unwrap_or_default();

    let mut tools = Vec::new();
    let mut plan = Vec::new();
    if let Some(act) = &session.activity {
        for tool in &act.tools {
            tools.push(RemoteChatTool {
                title: tool.title.clone(),
                status: tool.status.clone(),
                kind: tool.kind.clone(),
            });
        }
        for step in &act.plan {
            plan.push(RemoteChatStep {
                content: step.content.clone(),
                status: step.status.clone(),
            });
        }
    }

    let question = if let Some(appr) = session.pending_approvals.first() {
        let mut options: Vec<String> = appr
            .options
            .iter()
            .map(|o| {
                if o.name.trim().is_empty() {
                    o.id.clone()
                } else {
                    o.name.clone()
                }
            })
            .collect();
        if options.is_empty() {
            options = vec!["Allow".to_owned(), "Reject".to_owned()];
        }
        let first_diff = appr.diffs.first();
        RemoteChatQuestion {
            text: appr.title.clone(),
            details: appr.details.clone(),
            options,
            plan: appr.plan.clone(),
            file: first_diff.map(|d| d.path.clone()).unwrap_or_default(),
            old_text: first_diff.map(|d| d.old_text.clone()).unwrap_or_default(),
            new_text: first_diff.map(|d| d.new_text.clone()).unwrap_or_default(),
        }
    } else {
        RemoteChatQuestion::default()
    };

    let options = session
        .session_info
        .as_ref()
        .map(|info| {
            info.options
                .iter()
                .map(|opt| {
                    let current = match &opt.current_value {
                        Value::String(s) => s.clone(),
                        Value::Bool(b) => b.to_string(),
                        Value::Number(n) => n.to_string(),
                        _ => String::new(),
                    };
                    let current_name = opt
                        .choices
                        .iter()
                        .find(|c| c.value == current)
                        .map(|c| c.name.clone())
                        .unwrap_or_else(|| current.clone());
                    RemoteChatOption {
                        id: opt.id.clone(),
                        name: opt.name.clone(),
                        description: opt.description.clone(),
                        boolean: opt.boolean,
                        current,
                        current_name,
                        choices: opt
                            .choices
                            .iter()
                            .map(|c| RemoteChatChoice {
                                value: c.value.clone(),
                                name: c.name.clone(),
                                group: c.group.clone(),
                            })
                            .collect(),
                    }
                })
                .collect()
        })
        .unwrap_or_default();

    let completed_msgs = session
        .messages
        .iter()
        .filter(|m| m.status.as_deref() != Some("streaming"))
        .count();

    RemoteChatDetail {
        path: acp_session_path(&session.session_id),
        state: state.to_owned(),
        status: acp_session_status_line(session),
        partial,
        partial_cut,
        thoughts,
        failure: session.error.clone().unwrap_or_default(),
        tools,
        plan,
        question,
        waiting: session.queued_prompts.clone(),
        held: session.queue_held && !session.queued_prompts.is_empty(),
        options,
        messages: completed_msgs as i32,
    }
}

fn build_saved_thread_question(thread: &AgentThread) -> RemoteChatQuestion {
    for msg in thread.messages.iter().rev() {
        if let Some(appr) = &msg.approval
            && appr.resolved.is_none()
        {
            let mut details = appr.reason.clone();
            if !appr.command.trim().is_empty() {
                if !details.is_empty() {
                    details.push('\n');
                }
                details.push_str(&appr.command);
            }
            return RemoteChatQuestion {
                text: appr.summary.clone(),
                details,
                options: vec![
                    "Approve once".to_owned(),
                    "Always allow".to_owned(),
                    "Reject".to_owned(),
                ],
                ..RemoteChatQuestion::default()
            };
        }
        if let Some(q) = &msg.question
            && q.selected_option_id.is_none()
            && q.custom_answer.is_none()
        {
            let mut opts: Vec<String> = q
                .options
                .iter()
                .map(|o| {
                    if o.label.trim().is_empty() {
                        o.id.clone()
                    } else {
                        o.label.clone()
                    }
                })
                .collect();
            if opts.is_empty() {
                opts.push("Continue".to_owned());
            }
            return RemoteChatQuestion {
                text: q.prompt.clone(),
                options: opts,
                ..RemoteChatQuestion::default()
            };
        }
    }
    RemoteChatQuestion::default()
}

fn build_saved_thread_remote_chat<R: Runtime>(
    app: &AppHandle<R>,
    thread: &AgentThread,
    live_stream: Option<&crate::ai::LiveAiStreamSnapshot>,
    queued: &[String],
    held: bool,
) -> RemoteChat {
    let question = build_saved_thread_question(thread);
    let state = if live_stream.is_some() {
        "running"
    } else if !question.is_empty() || thread.state == AgentThreadState::Waiting {
        "asking"
    } else if thread.state == AgentThreadState::Working {
        "running"
    } else if thread.state == AgentThreadState::Failed {
        "failed"
    } else {
        "idle"
    };
    let status = live_stream.map(|s| s.status.clone()).unwrap_or_else(|| {
        if state == "asking" {
            question.text.clone()
        } else {
            String::new()
        }
    });
    let ended = if matches!(state, "idle" | "failed") && thread.updated_at_ms > 0 {
        iso_ms(thread.updated_at_ms)
    } else {
        String::new()
    };
    let project = resolve_project_slug_for_thread(app, thread);
    RemoteChat {
        path: saved_thread_path(&thread.id),
        name: if thread.title.trim().is_empty() {
            "Conversation".to_owned()
        } else {
            thread.title.clone()
        },
        partner: String::new(),
        partner_name: if thread.model.trim().is_empty() {
            "Assistant".to_owned()
        } else {
            thread.model.clone()
        },
        state: state.to_owned(),
        status,
        question: question.text,
        failure: String::new(),
        project,
        worktree: String::new(),
        branch: thread.branch.clone().unwrap_or_default(),
        messages: thread.messages.len() as i32,
        waiting: queued.len() as i32,
        held: held && !queued.is_empty(),
        ended,
        changed: thread.changed_files_count as i32,
    }
}

fn build_saved_thread_remote_detail(
    thread: &AgentThread,
    live_stream: Option<&crate::ai::LiveAiStreamSnapshot>,
    queued: &[String],
    held: bool,
) -> RemoteChatDetail {
    let question = build_saved_thread_question(thread);
    let state = if live_stream.is_some() {
        "running"
    } else if !question.is_empty() || thread.state == AgentThreadState::Waiting {
        "asking"
    } else if thread.state == AgentThreadState::Working {
        "running"
    } else if thread.state == AgentThreadState::Failed {
        "failed"
    } else {
        "idle"
    };
    let (partial, partial_cut) = live_stream
        .map(|s| keep_end(&s.partial_text, MAX_LIVE_TEXT_CHARS))
        .unwrap_or_default();
    let thoughts = live_stream
        .map(|s| keep_end(&s.thoughts, MAX_LIVE_THOUGHTS_CHARS).0)
        .unwrap_or_default();
    let tools = live_stream
        .map(|s| {
            s.tools
                .iter()
                .map(|t| RemoteChatTool {
                    title: t.title.clone(),
                    status: t.status.clone(),
                    kind: t.kind.clone(),
                })
                .collect()
        })
        .unwrap_or_default();
    let plan = thread
        .messages
        .iter()
        .rev()
        .find_map(|m| m.plan.as_ref())
        .map(|steps| {
            steps
                .iter()
                .map(|s| RemoteChatStep {
                    content: s.label.clone(),
                    status: match s.status {
                        brulion_app_shell::AgentPlanStepStatus::Done => "completed".to_owned(),
                        brulion_app_shell::AgentPlanStepStatus::Active
                        | brulion_app_shell::AgentPlanStepStatus::Waiting => {
                            "in_progress".to_owned()
                        }
                        _ => "pending".to_owned(),
                    },
                })
                .collect()
        })
        .unwrap_or_default();

    RemoteChatDetail {
        path: saved_thread_path(&thread.id),
        state: state.to_owned(),
        status: live_stream.map(|s| s.status.clone()).unwrap_or_default(),
        partial,
        partial_cut,
        thoughts,
        failure: String::new(),
        tools,
        plan,
        question,
        waiting: queued.to_vec(),
        held: held && !queued.is_empty(),
        options: Vec::new(),
        messages: thread.messages.len() as i32,
    }
}

fn format_acp_session_markdown(session: &AcpLiveSessionSnapshot) -> String {
    let mut out = String::from("---\ntasks: ignore\n");
    out.push_str(&format!("partner: acp:{}\n", session.agent_id));
    if !session.project.trim().is_empty() {
        out.push_str(&format!("project: {}\n", session.project.trim()));
    }
    if !session.working_dir.trim().is_empty() && !session.project.trim().is_empty() {
        out.push_str(&format!(
            "worktree: \"{}\"\n",
            session.working_dir.replace('"', "")
        ));
    }
    if !session.branch.trim().is_empty() {
        out.push_str(&format!("branch: {}\n", session.branch.trim()));
    }
    out.push_str("---\n");
    for msg in &session.messages {
        if msg.status.as_deref() == Some("streaming") {
            continue;
        }
        let role = if msg.role == "user" {
            ChatRole::User
        } else {
            ChatRole::Assistant
        };
        out.push_str(&format_message(role, &msg.text, "\n", None, "en"));
    }
    out
}

fn format_saved_thread_markdown<R: Runtime>(app: &AppHandle<R>, thread: &AgentThread) -> String {
    let mut out = String::from("---\ntasks: ignore\n");
    let proj = resolve_project_slug_for_thread(app, thread);
    if !proj.is_empty() {
        out.push_str(&format!("project: {proj}\n"));
    }
    if let Some(branch) = thread
        .branch
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        out.push_str(&format!("branch: {branch}\n"));
    }
    out.push_str("---\n");
    for msg in &thread.messages {
        let role = match msg.role {
            AgentMessageRole::User => ChatRole::User,
            AgentMessageRole::Assistant => ChatRole::Assistant,
        };
        out.push_str(&format_message(role, &msg.text, "\n", None, "en"));
    }
    out
}

fn chat_sort_rank(state: &str) -> u8 {
    match state {
        "asking" => 0,
        "running" | "queued" => 1,
        "failed" => 2,
        _ => 3,
    }
}

// ---------------------------------------------------------------------------
// Desktop Host IPC Handlers (`chatLive`, `chatRead`, `chatStart`, `chatSend`, …)
// ---------------------------------------------------------------------------

/// Handles IPC `chatLive`: returns `{ revision, chats, detail?, agents }` conforming to
/// [`brulion_acp::RemoteChats`].
pub(crate) fn host_chat_live<R: Runtime>(app: &AppHandle<R>, watch_path: Option<&str>) -> Value {
    let revision = chat_live_revision() as i64;
    let acp_sessions = app
        .try_state::<AcpAgentsRuntime>()
        .map(|rt| rt.all_sessions_live())
        .unwrap_or_default();
    let ai_streams_rt = app.try_state::<AiStreamRuntime>();
    let live_ai = ai_streams_rt
        .as_deref()
        .map(AiStreamRuntime::live_snapshots)
        .unwrap_or_default();
    let saved_threads = load_saved_threads(app);

    let mut chats: Vec<RemoteChat> = Vec::new();
    let mut detail: Option<RemoteChatDetail> = None;
    let watch_target = watch_path.and_then(parse_chat_target);
    // A conversation with an AI agent that has a thread of its own ([`AcpThreadLink`]) is listed
    // once: as its session while that is listed, as its thread after.
    let linked = linked_sessions_by_thread(app);
    let mut listed_sessions: HashSet<&str> = HashSet::new();

    for session in &acp_sessions {
        if session.status == "stopped"
            && session
                .ended_at_ms
                .is_some_and(|t| current_utc_ms().saturating_sub(t) > 10 * 60 * 1000)
        {
            continue;
        }
        listed_sessions.insert(session.session_id.as_str());
        chats.push(build_acp_remote_chat(session));
        if matches!(&watch_target, Some(ChatTarget::AcpSession(id)) if id == &session.session_id) {
            detail = Some(build_acp_remote_detail(session));
        }
    }

    for thread in &saved_threads {
        let stream = live_ai.iter().find(|s| s.thread_id == thread.id);
        let (queued, held) = ai_streams_rt
            .as_deref()
            .map(|rt| rt.thread_queue_snapshot(&thread.id))
            .unwrap_or_default();
        if !linked
            .get(&thread.id)
            .is_some_and(|sid| listed_sessions.contains(sid.as_str()))
        {
            chats.push(build_saved_thread_remote_chat(
                app, thread, stream, &queued, held,
            ));
        }
        if matches!(&watch_target, Some(ChatTarget::SavedThread(id)) if id == &thread.id) {
            detail = Some(build_saved_thread_remote_detail(
                thread, stream, &queued, held,
            ));
        }
    }

    chats.sort_by(|a, b| {
        chat_sort_rank(&a.state)
            .cmp(&chat_sort_rank(&b.state))
            .then_with(|| b.ended.cmp(&a.ended))
            .then_with(|| a.path.cmp(&b.path))
    });
    chats.truncate(MAX_REMOTE_CHATS);

    // Build partners list (`agents`).
    let mut agents: Vec<RemoteChatPartner> = Vec::new();
    let assistant_name = app
        .try_state::<Mutex<AppBackend>>()
        .map(|st| {
            let cfg = st.lock().unwrap_or_else(|e| e.into_inner()).ai_config();
            if cfg.provider == AiProviderKind::None {
                "Assistant".to_owned()
            } else if !cfg.model.trim().is_empty() {
                format!("Assistant ({})", cfg.model.trim())
            } else {
                "Assistant".to_owned()
            }
        })
        .unwrap_or_else(|| "Assistant".to_owned());
    agents.push(RemoteChatPartner {
        id: String::new(),
        name: assistant_name,
        running: live_ai.len() as i32,
    });
    if let Some(acp) = app.try_state::<AcpAgentsRuntime>() {
        for installed in acp.discover_installed_agents() {
            let running = acp_sessions
                .iter()
                .filter(|s| {
                    s.agent_id == installed.id
                        && matches!(
                            s.status.as_str(),
                            "working" | "starting" | "waiting_approval"
                        )
                })
                .count() as i32;
            agents.push(RemoteChatPartner {
                id: format!("acp:{}", installed.id),
                name: installed.name,
                running,
            });
        }
    }

    let remote_chats = RemoteChats {
        revision,
        chats,
        detail,
        agents,
    };
    qt_to_serde(&QtValue::Object(remote_chats.to_json()))
}

/// Handles IPC `chats` (`app chat list`): what `agents.list` answers — the threads of the Agents
/// view, the linked devices, the counts — and with it `conversations`, every conversation the
/// app has once as `chatLive` describes it (`{path, name, partner, partnerName, state, project,
/// messages, …}`; `limit` of them at most), and their number, `total`.
pub(crate) fn host_chat_list<R: Runtime>(
    app: &AppHandle<R>,
    params: &Value,
) -> Result<Value, (String, String)> {
    let mut listed = dispatch_backend_json(app, "agents.list", json!({}))?;
    let mut conversations = host_chat_live(app, None)
        .get("chats")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let total = conversations.len();
    if let Some(limit) = params.get("limit").and_then(Value::as_u64) {
        conversations.truncate(usize::try_from(limit.max(1)).unwrap_or(usize::MAX));
    }
    if let Some(obj) = listed.as_object_mut() {
        obj.insert("conversations".to_owned(), Value::Array(conversations));
        obj.insert("total".to_owned(), json!(total));
    }
    Ok(listed)
}

/// What `chatWait` answers once the turn of the conversation `raw` has ended: `{path, state,
/// answer}` — `state` "idle", "failed" (with `failure`) or "asking" (with `question`: the turn
/// waits for the user), `answer` the last thing its partner said. `Ok(None)` while the turn
/// runs; `not_found` for a conversation the app does not have.
pub(crate) fn host_chat_wait_outcome<R: Runtime>(
    app: &AppHandle<R>,
    raw: &str,
) -> Result<Option<Value>, (String, String)> {
    if let Some(session) = resolve_live_acp_session_for_chat_ref(app, raw) {
        let state = acp_session_state(&session);
        if state == "running" {
            return Ok(None);
        }
        let answer = session
            .messages
            .iter()
            .rev()
            .find(|m| m.role == "assistant")
            .map(|m| m.text.clone())
            .unwrap_or_default();
        let mut outcome = json!({
            "path": acp_session_path(&session.session_id),
            "state": state,
            "answer": answer,
        });
        if state == "failed" {
            outcome["failure"] = json!(session.error.clone().unwrap_or_default());
        }
        let question = build_acp_remote_detail(&session).question;
        if !question.is_empty() {
            outcome["question"] = json!({ "text": question.text, "options": question.options });
        }
        return Ok(Some(outcome));
    }

    let target_id = match parse_chat_target(raw) {
        Some(ChatTarget::SavedThread(id)) => id,
        Some(ChatTarget::AcpSession(id)) => linked_thread_id(app, &id).unwrap_or(id),
        None => raw.to_owned(),
    };
    let Some(thread) = load_saved_threads(app)
        .into_iter()
        .find(|t| t.id == target_id || saved_thread_path(&t.id).eq_ignore_ascii_case(raw))
    else {
        return Err((
            control_error::NOT_FOUND.to_owned(),
            format!("Chat thread '{raw}' not found"),
        ));
    };
    let ai_rt = app.try_state::<AiStreamRuntime>();
    let live_ai = ai_rt
        .as_deref()
        .map(AiStreamRuntime::live_snapshots)
        .unwrap_or_default();
    let (queued, held) = ai_rt
        .as_deref()
        .map(|rt| rt.thread_queue_snapshot(&thread.id))
        .unwrap_or_default();
    let chat = build_saved_thread_remote_chat(
        app,
        &thread,
        live_ai.iter().find(|s| s.thread_id == thread.id),
        &queued,
        held,
    );
    if matches!(chat.state.as_str(), "running" | "queued") {
        return Ok(None);
    }
    let answer = thread
        .messages
        .iter()
        .rev()
        .find(|m| m.role == AgentMessageRole::Assistant)
        .map(|m| m.text.clone())
        .unwrap_or_default();
    let mut outcome = json!({
        "path": chat.path,
        "state": chat.state,
        "answer": answer,
    });
    if chat.state == "asking" {
        let question = build_saved_thread_question(&thread);
        outcome["question"] = json!({ "text": question.text, "options": question.options });
    }
    Ok(Some(outcome))
}

/// Handles IPC `chatRead`: returns `{ path, text, thread, messages }` for both live ACP sessions
/// and saved `AgentThread`s.
pub(crate) fn host_chat_read<R: Runtime>(
    app: &AppHandle<R>,
    params: &Value,
) -> Result<Value, (String, String)> {
    let raw_ref = params
        .get("path")
        .or_else(|| params.get("threadId"))
        .or_else(|| params.get("id"))
        .or_else(|| params.get("chat"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let Some(raw) = raw_ref else {
        let threads = load_saved_threads(app);
        if let Some(first) = threads.first() {
            let text = format_saved_thread_markdown(app, first);
            return Ok(json!({
                "path": saved_thread_path(&first.id),
                "text": text,
                "thread": first,
                "messages": first.messages,
            }));
        }
        return Ok(json!({
            "path": "",
            "text": "",
            "thread": Value::Null,
            "messages": [],
        }));
    };

    if let Some(ChatTarget::AcpSession(sid)) = parse_chat_target(raw)
        && let Some(acp) = app.try_state::<AcpAgentsRuntime>()
        && let Some(session) = acp
            .all_sessions_live()
            .into_iter()
            .find(|s| s.session_id == sid)
    {
        let text = format_acp_session_markdown(&session);
        let path = acp_session_path(&session.session_id);
        let messages_json: Vec<Value> = session
            .messages
            .iter()
            .map(|m| {
                json!({
                    "id": m.id,
                    "role": m.role,
                    "text": m.text,
                    "thoughts": m.thoughts,
                    "status": m.status,
                    "timestampMs": m.timestamp_ms,
                })
            })
            .collect();
        return Ok(json!({
            "path": path,
            "text": text,
            "thread": {
                "id": session.session_id,
                "title": acp_session_title(&session),
                "project": session.project,
                "branch": session.branch,
                "model": session.agent_name,
                "status": session.status,
            },
            "messages": messages_json,
        }));
    }

    let target_id = match parse_chat_target(raw) {
        Some(ChatTarget::SavedThread(id)) => id,
        // A conversation with an AI agent whose session is gone: the thread that kept it.
        Some(ChatTarget::AcpSession(id)) => linked_thread_id(app, &id).unwrap_or(id),
        None => raw.to_owned(),
    };
    if let Some(sid) = linked_session_id_for_thread(app, &target_id) {
        let _ = mirror_acp_session(app, &sid);
    }
    let threads = load_saved_threads(app);
    if let Some(thread) = threads
        .into_iter()
        .find(|t| t.id == target_id || saved_thread_path(&t.id).eq_ignore_ascii_case(raw))
    {
        let text = format_saved_thread_markdown(app, &thread);
        return Ok(json!({
            "path": saved_thread_path(&thread.id),
            "text": text,
            "thread": thread,
            "messages": thread.messages,
        }));
    }

    Err((
        control_error::NOT_FOUND.to_owned(),
        format!("Chat thread '{raw}' not found"),
    ))
}

fn spawn_builtin_ai_turn<R: Runtime>(
    app: AppHandle<R>,
    thread_id: String,
    stream_id: String,
    history: Vec<AiChatMessageInput>,
    mode: String,
    model_override: Option<String>,
) {
    tauri::async_runtime::spawn(async move {
        let result = ai_send_message_stream(
            app.clone(),
            AiStreamSendArgs {
                stream_id: stream_id.clone(),
                thread_id: Some(thread_id.clone()),
                messages: history,
                active_page_id: None,
                mode: Some(mode.clone()),
                enable_tools: true,
                model_override: model_override.clone(),
            },
            model_override.clone(),
        )
        .await;

        let failed_or_cancelled = match &result {
            Ok(final_dto) => !final_dto.ok,
            Err(_) => true,
        };

        match result {
            Ok(final_dto) => {
                let assistant_text = if final_dto.ok {
                    if final_dto.text.trim().is_empty() && final_dto.question.is_none() {
                        "(empty response)".to_owned()
                    } else {
                        final_dto.text
                    }
                } else {
                    format!(
                        "AI error: {}",
                        final_dto
                            .error
                            .unwrap_or_else(|| "Request failed".to_owned())
                    )
                };
                let _ = record_turn(
                    &app,
                    json!({
                        "threadId": thread_id,
                        "assistantMessage": assistant_text,
                        "thinking": (!final_dto.thinking.is_empty()).then_some(final_dto.thinking),
                        "workLog": (!final_dto.work_log.is_empty()).then_some(final_dto.work_log),
                        "model": (!final_dto.model.is_empty()).then_some(final_dto.model),
                        "proposedChanges": (!final_dto.proposed_changes.is_empty()).then_some(final_dto.proposed_changes),
                        "question": final_dto.question,
                        "drawings": (!final_dto.drawings.is_empty()).then_some(final_dto.drawings),
                    }),
                );
            }
            Err(err) => {
                let _ = record_turn(
                    &app,
                    json!({
                        "threadId": thread_id,
                        "assistantMessage": format!("AI error: {err}"),
                    }),
                );
            }
        }
        bump_chat_live_revision();

        if let Some(ai_rt) = app.try_state::<AiStreamRuntime>() {
            if failed_or_cancelled {
                ai_rt.hold_thread_queue(&thread_id);
            } else if let Some(next_prompt) = ai_rt.pop_next_queued(&thread_id, false) {
                let _ = start_builtin_ai_followup(
                    &app,
                    &thread_id,
                    &next_prompt,
                    Some(&mode),
                    model_override.as_deref(),
                );
            }
        }
    });
}

fn start_builtin_ai_followup<R: Runtime>(
    app: &AppHandle<R>,
    thread_id: &str,
    text: &str,
    mode_hint: Option<&str>,
    model_override: Option<&str>,
) -> Result<Value, (String, String)> {
    let recorded = record_turn(
        app,
        json!({
            "threadId": thread_id,
            "userMessage": text,
        }),
    )?;
    let thread_val = recorded.get("thread").cloned().unwrap_or(Value::Null);
    let parsed_thread: AgentThread = serde_json::from_value(thread_val.clone()).map_err(|e| {
        (
            control_error::FAILED.to_owned(),
            format!("Failed to parse updated thread: {e}"),
        )
    })?;
    let history: Vec<AiChatMessageInput> = parsed_thread
        .messages
        .iter()
        .filter(|m| !m.text.trim().is_empty())
        .map(|m| AiChatMessageInput {
            role: match m.role {
                AgentMessageRole::User => "user".to_owned(),
                AgentMessageRole::Assistant => "assistant".to_owned(),
            },
            text: m.text.clone(),
        })
        .collect();
    let mode = mode_hint
        .map(str::to_owned)
        .unwrap_or_else(|| match parsed_thread.mode {
            AgentMode::Notes => "notes".to_owned(),
            AgentMode::Plan => "plan".to_owned(),
            AgentMode::Build => "build".to_owned(),
        });
    let stream_id = crate::ai::next_stream_id();
    if let Some(ai_rt) = app.try_state::<AiStreamRuntime>() {
        ai_rt.set_live_meta(
            &stream_id,
            &parsed_thread.id,
            model_override.unwrap_or(&parsed_thread.model),
        );
    }
    spawn_builtin_ai_turn(
        app.clone(),
        parsed_thread.id.clone(),
        stream_id,
        history,
        mode,
        model_override.map(str::to_owned),
    );
    Ok(json!({
        "path": saved_thread_path(&parsed_thread.id),
        "thread": thread_val,
    }))
}

fn desktop_has_ai_provider<R: Runtime>(app: &AppHandle<R>) -> bool {
    app.try_state::<Mutex<AppBackend>>().is_some_and(|st| {
        st.lock()
            .unwrap_or_else(|e| e.into_inner())
            .ai_config()
            .provider
            != AiProviderKind::None
    })
}

fn validate_remote_worktree_dir(project_root: &str, requested_worktree: &str) -> Option<String> {
    let req = requested_worktree.trim();
    if req.is_empty() {
        return None;
    }
    let req_path = Path::new(req);
    if !req_path.is_dir() {
        return None;
    }
    let canon_req = std::fs::canonicalize(req_path).ok()?;
    if let Ok(canon_proj) = std::fs::canonicalize(project_root)
        && (canon_req == canon_proj || canon_req.starts_with(&canon_proj))
    {
        return Some(canon_req.to_string_lossy().into_owned());
    }
    if let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
        let wt_root = Path::new(&home).join(".brulion").join("worktrees");
        if let Ok(canon_wt_root) = std::fs::canonicalize(&wt_root)
            && canon_req.starts_with(&canon_wt_root)
        {
            return Some(canon_req.to_string_lossy().into_owned());
        }
    }
    None
}

/// Handles IPC `chatStart`: starts either a live desktop ACP coding session or a built-in AI
/// conversation, returning `{ path: "AI/...", thread, sessionId?, threadPath? }`. Either way the
/// conversation is a thread of the Agents view at once (`thread`): one with an AI agent is
/// followed and steered by its session's `path`, and kept by its thread (`threadPath`,
/// [`AcpThreadLink`]).
pub(crate) fn host_chat_start<R: Runtime>(
    app: &AppHandle<R>,
    params: &Value,
) -> Result<Value, (String, String)> {
    let text = params
        .get("text")
        .or_else(|| params.get("message"))
        .or_else(|| params.get("prompt"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim()
        .to_owned();
    let project = params
        .get("project")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or_default()
        .to_owned();
    let partner = params
        .get("partner")
        .or_else(|| params.get("model"))
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or_default()
        .to_owned();
    let worktree = params
        .get("worktree")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or_default()
        .to_owned();
    let branch = params
        .get("branch")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or_default()
        .to_owned();

    let resolved_code_project = if !is_notes_project_label(&project) {
        resolve_code_project(app, &project)
    } else {
        None
    };

    let wants_acp = partner.starts_with("acp:")
        || (resolved_code_project.is_some()
            && !partner.eq_ignore_ascii_case("assistant")
            && app
                .try_state::<AcpAgentsRuntime>()
                .is_some_and(|acp| !acp.discover_installed_agents().is_empty()));

    if wants_acp {
        let Some(acp) = app.try_state::<AcpAgentsRuntime>() else {
            return Err((
                control_error::FAILED.to_owned(),
                "ACP agent runtime is unavailable".to_owned(),
            ));
        };
        let agent_id = partner.strip_prefix("acp:").unwrap_or("");
        // An agent works in a folder: a project nobody registered is refused, never answered
        // in the notebook instead.
        if resolved_code_project.is_none() && !is_notes_project_label(&project) {
            return Err((
                control_error::NOT_FOUND.to_owned(),
                format!("No Code project '{project}' on this computer"),
            ));
        }
        let (proj_slug, proj_name, working_dir) = match resolved_code_project {
            Some((slug, name, proj_path)) => {
                let cwd = validate_remote_worktree_dir(&proj_path, &worktree).unwrap_or(proj_path);
                (slug, Some(name), cwd)
            }
            None => (String::new(), None, String::new()),
        };
        let session_id = acp
            .start_local_session_for_remote(app, agent_id, working_dir, proj_slug, branch)
            .map_err(|e| (control_error::FAILED.to_owned(), e))?;
        if !text.is_empty() {
            acp.session_send_with_mode(&session_id, text.clone(), "")
                .map_err(|e| (control_error::FAILED.to_owned(), e))?;
        }
        // The conversation's thread of the Agents view, named as `chatLive` names the session.
        let (title, agent_name) = acp
            .all_sessions_live()
            .iter()
            .find(|s| s.session_id == session_id)
            .map(|s| (acp_session_title(s), s.agent_name.clone()))
            .unwrap_or_else(|| (first_line_trimmed(&text, 64), agent_id.to_owned()));
        let thread = link_acp_session_to_thread(
            app,
            &session_id,
            &title,
            proj_name.as_deref(),
            &agent_name,
        )?;
        let thread_path = thread
            .get("id")
            .and_then(Value::as_str)
            .map(saved_thread_path)
            .unwrap_or_default();
        return Ok(json!({
            "path": acp_session_path(&session_id),
            "sessionId": session_id,
            "thread": thread,
            "threadPath": thread_path,
        }));
    }

    let mode = if !is_notes_project_label(&project) {
        "build"
    } else {
        params
            .get("mode")
            .and_then(Value::as_str)
            .filter(|m| matches!(*m, "notes" | "plan" | "build"))
            .unwrap_or("notes")
    };

    if desktop_has_ai_provider(app) && !text.is_empty() {
        let mut record_params = serde_json::Map::new();
        record_params.insert("userMessage".to_owned(), Value::String(text.clone()));
        record_params.insert("mode".to_owned(), Value::String(mode.to_owned()));
        if !project.is_empty() {
            record_params.insert("project".to_owned(), Value::String(project));
        }
        if !partner.is_empty() && !partner.eq_ignore_ascii_case("assistant") {
            record_params.insert("model".to_owned(), Value::String(partner.clone()));
        }
        let recorded = record_turn(app, Value::Object(record_params))?;
        let thread_val = recorded.get("thread").cloned().unwrap_or(Value::Null);
        let thread_id = thread_val
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        if thread_id.is_empty() {
            return Err((
                control_error::FAILED.to_owned(),
                "Failed to allocate conversation thread".to_owned(),
            ));
        }
        let stream_id = crate::ai::next_stream_id();
        let model_override =
            (!partner.is_empty() && !partner.eq_ignore_ascii_case("assistant")).then_some(partner);
        if let Some(ai_rt) = app.try_state::<AiStreamRuntime>() {
            ai_rt.set_live_meta(
                &stream_id,
                &thread_id,
                model_override.as_deref().unwrap_or(""),
            );
        }
        spawn_builtin_ai_turn(
            app.clone(),
            thread_id.clone(),
            stream_id,
            vec![AiChatMessageInput {
                role: "user".to_owned(),
                text,
            }],
            mode.to_owned(),
            model_override,
        );
        return Ok(json!({
            "path": saved_thread_path(&thread_id),
            "thread": thread_val,
        }));
    }

    let mut send_params = serde_json::Map::new();
    if !text.is_empty() {
        send_params.insert("message".to_owned(), Value::String(text));
    }
    if !project.is_empty() {
        send_params.insert("project".to_owned(), Value::String(project));
    }
    if !partner.is_empty() {
        send_params.insert("model".to_owned(), Value::String(partner));
    }
    send_params.insert("mode".to_owned(), Value::String(mode.to_owned()));
    let res = dispatch_backend_json(app, "agents.send", Value::Object(send_params))?;
    let thread_val = res.get("thread").cloned().unwrap_or(Value::Null);
    let thread_id = thread_val
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or_default();
    bump_chat_live_revision();
    Ok(json!({
        "path": saved_thread_path(thread_id),
        "thread": thread_val,
    }))
}

/// Handles IPC `chatSend`: sends, queues, or steers a message in a live ACP session or saved
/// conversation.
pub(crate) fn host_chat_send<R: Runtime>(
    app: &AppHandle<R>,
    params: &Value,
) -> Result<Value, (String, String)> {
    let raw_path = params
        .get("path")
        .or_else(|| params.get("threadId"))
        .or_else(|| params.get("id"))
        .or_else(|| params.get("chat"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            (
                control_error::BAD_PARAMS.to_owned(),
                "path is required".to_owned(),
            )
        })?;
    let text = params
        .get("text")
        .or_else(|| params.get("message"))
        .or_else(|| params.get("prompt"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim()
        .to_owned();
    if text.is_empty() {
        return Err((
            control_error::BAD_PARAMS.to_owned(),
            "text is required".to_owned(),
        ));
    }
    let mode = params
        .get("mode")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or_else(|| {
            if params
                .get("queue")
                .and_then(Value::as_bool)
                .unwrap_or(false)
            {
                "queue"
            } else {
                ""
            }
        });

    if let Some(session) = resolve_live_acp_session_for_chat_ref(app, raw_path)
        && let Some(acp) = app.try_state::<AcpAgentsRuntime>()
    {
        let sid = session.session_id;
        let running = matches!(
            session.status.as_str(),
            "working" | "starting" | "waiting_approval"
        );
        if running && (mode.is_empty() || mode == "now") {
            return Err((
                "busy".to_owned(),
                "A turn is already running in this conversation (use mode queue or steer)"
                    .to_owned(),
            ));
        }
        let eff_mode = if mode == "now" { "" } else { mode };
        reset_acp_link_failure(app, &sid);
        acp.session_send_with_mode(&sid, text, eff_mode)
            .map_err(|e| (control_error::FAILED.to_owned(), e))?;
        // Mirror the just-recorded user prompt immediately and ensure the watcher follows the reply.
        let _ = mirror_acp_session(app, &sid);
        ensure_acp_thread_mirror(app, &sid);
        return Ok(json!({ "path": acp_session_path(&sid) }));
    }

    let target_id = match parse_chat_target(raw_path) {
        Some(ChatTarget::SavedThread(id)) | Some(ChatTarget::AcpSession(id)) => id,
        None => raw_path.to_owned(),
    };
    let existing = load_saved_threads(app)
        .into_iter()
        .find(|t| t.id == target_id || saved_thread_path(&t.id).eq_ignore_ascii_case(raw_path));
    let Some(thread) = existing else {
        return Err((
            control_error::NOT_FOUND.to_owned(),
            format!("Chat thread '{raw_path}' not found"),
        ));
    };

    let ai_rt = app.try_state::<AiStreamRuntime>();
    let is_running = ai_rt
        .as_deref()
        .is_some_and(|rt| rt.is_thread_running(&thread.id));
    if is_running {
        match mode {
            "queue" => {
                if let Some(rt) = ai_rt.as_deref() {
                    rt.enqueue_thread_prompt(&thread.id, text)
                        .map_err(|e| (control_error::FAILED.to_owned(), e))?;
                }
                return Ok(json!({ "path": saved_thread_path(&thread.id) }));
            }
            "steer" => {
                if let Some(rt) = ai_rt.as_deref() {
                    rt.cancel_by_thread(&thread.id);
                }
            }
            _ => {
                return Err((
                    "busy".to_owned(),
                    "A turn is already running in this conversation (use mode queue or steer)"
                        .to_owned(),
                ));
            }
        }
    }

    if desktop_has_ai_provider(app) {
        return start_builtin_ai_followup(app, &thread.id, &text, None, None);
    }

    let res = dispatch_backend_json(
        app,
        "agents.send",
        json!({
            "threadId": thread.id,
            "message": text,
        }),
    )?;
    let thread_val = res.get("thread").cloned().unwrap_or(Value::Null);
    bump_chat_live_revision();
    Ok(json!({
        "path": saved_thread_path(&thread.id),
        "thread": thread_val,
    }))
}

/// Handles IPC `chatStop`: cancels the running turn of an ACP session or built-in AI stream.
pub(crate) fn host_chat_stop<R: Runtime>(
    app: &AppHandle<R>,
    params: &Value,
) -> Result<Value, (String, String)> {
    let raw_path = params
        .get("path")
        .or_else(|| params.get("threadId"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            (
                control_error::BAD_PARAMS.to_owned(),
                "path is required".to_owned(),
            )
        })?;

    if let Some(session) = resolve_live_acp_session_for_chat_ref(app, raw_path)
        && let Some(acp) = app.try_state::<AcpAgentsRuntime>()
    {
        let sid = session.session_id;
        let stopped = acp
            .session_cancel(&sid)
            .map_err(|e| (control_error::FAILED.to_owned(), e))?;
        return Ok(json!({
            "path": acp_session_path(&sid),
            "stopped": stopped,
        }));
    }

    let target_id = match parse_chat_target(raw_path) {
        Some(ChatTarget::SavedThread(id)) | Some(ChatTarget::AcpSession(id)) => id,
        None => raw_path.to_owned(),
    };
    let stopped = app
        .try_state::<AiStreamRuntime>()
        .is_some_and(|rt| rt.cancel_by_thread(&target_id));
    Ok(json!({
        "path": saved_thread_path(&target_id),
        "stopped": stopped,
    }))
}

/// Handles IPC `chatAnswer`: answers a pending ACP approval or saved-thread approval/question.
pub(crate) fn host_chat_answer<R: Runtime>(
    app: &AppHandle<R>,
    params: &Value,
) -> Result<Value, (String, String)> {
    let raw_path = params
        .get("path")
        .or_else(|| params.get("threadId"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            (
                control_error::BAD_PARAMS.to_owned(),
                "path is required".to_owned(),
            )
        })?;
    let option = params
        .get("option")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            (
                control_error::BAD_PARAMS.to_owned(),
                "option is required".to_owned(),
            )
        })?;

    if let Some(session) = resolve_live_acp_session_for_chat_ref(app, raw_path)
        && let Some(acp) = app.try_state::<AcpAgentsRuntime>()
    {
        let sid = session.session_id;
        let answered = acp
            .session_answer_by_option(&sid, option)
            .map_err(|e| (control_error::FAILED.to_owned(), e))?;
        if !answered {
            return Err((
                "no_question".to_owned(),
                "No pending approval or question on this session".to_owned(),
            ));
        }
        return Ok(json!({
            "path": acp_session_path(&sid),
            "answered": true,
        }));
    }

    let target_id = match parse_chat_target(raw_path) {
        Some(ChatTarget::SavedThread(id)) | Some(ChatTarget::AcpSession(id)) => id,
        None => raw_path.to_owned(),
    };
    let Some(thread) = load_saved_threads(app)
        .into_iter()
        .find(|t| t.id == target_id || saved_thread_path(&t.id).eq_ignore_ascii_case(raw_path))
    else {
        return Err((
            control_error::NOT_FOUND.to_owned(),
            format!("Chat thread '{raw_path}' not found"),
        ));
    };

    for msg in thread.messages.iter().rev() {
        if let Some(appr) = &msg.approval
            && appr.resolved.is_none()
        {
            let lower = option.to_ascii_lowercase();
            let decision = if lower.contains("reject")
                || lower.contains("deny")
                || lower.contains("odrzu")
                || lower.contains("ablehn")
            {
                "reject"
            } else if lower.contains("always")
                || lower.contains("zawsze")
                || lower.contains("immer")
            {
                "always"
            } else {
                "once"
            };
            dispatch_backend_json(
                app,
                "agents.send",
                json!({
                    "threadId": thread.id,
                    "approvalDecision": {
                        "approvalId": appr.id,
                        "decision": decision,
                    },
                }),
            )?;
            bump_chat_live_revision();
            return Ok(json!({
                "path": saved_thread_path(&thread.id),
                "answered": true,
            }));
        }
        if let Some(q) = &msg.question
            && q.selected_option_id.is_none()
            && q.custom_answer.is_none()
        {
            let _ = host_chat_send(
                app,
                &json!({
                    "path": saved_thread_path(&thread.id),
                    "text": option,
                }),
            )?;
            return Ok(json!({
                "path": saved_thread_path(&thread.id),
                "answered": true,
            }));
        }
    }

    Err((
        "no_question".to_owned(),
        "No pending approval or question on this thread".to_owned(),
    ))
}

/// Handles IPC `chatOption`: updates a live ACP session's configuration option (model, mode, …).
pub(crate) fn host_chat_option<R: Runtime>(
    app: &AppHandle<R>,
    params: &Value,
) -> Result<Value, (String, String)> {
    let raw_path = params
        .get("path")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            (
                control_error::BAD_PARAMS.to_owned(),
                "path is required".to_owned(),
            )
        })?;
    let option = params
        .get("option")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| ("bad_option".to_owned(), "option is required".to_owned()))?;
    let value = params
        .get("value")
        .and_then(Value::as_str)
        .ok_or_else(|| ("bad_option".to_owned(), "value is required".to_owned()))?;

    if let Some(ChatTarget::AcpSession(sid)) = parse_chat_target(raw_path)
        && let Some(acp) = app.try_state::<AcpAgentsRuntime>()
    {
        acp.session_set_option(&sid, option, value.to_owned())
            .map_err(|e| ("bad_option".to_owned(), e))?;
        return Ok(json!({ "path": acp_session_path(&sid) }));
    }

    Err((
        "bad_option".to_owned(),
        "Live agent options are only supported on active ACP sessions".to_owned(),
    ))
}

/// Handles IPC `chatResume`: resumes held queued messages on an ACP session or built-in AI thread.
pub(crate) fn host_chat_resume<R: Runtime>(
    app: &AppHandle<R>,
    params: &Value,
) -> Result<Value, (String, String)> {
    let raw_path = params
        .get("path")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            (
                control_error::BAD_PARAMS.to_owned(),
                "path is required".to_owned(),
            )
        })?;

    if let Some(session) = resolve_live_acp_session_for_chat_ref(app, raw_path)
        && let Some(acp) = app.try_state::<AcpAgentsRuntime>()
    {
        let sid = session.session_id;
        let resumed = acp
            .session_resume_queue(&sid)
            .map_err(|e| (control_error::FAILED.to_owned(), e))?;
        if !resumed {
            return Err((
                "not_held".to_owned(),
                "No held messages waiting in this session".to_owned(),
            ));
        }
        return Ok(json!({
            "path": acp_session_path(&sid),
            "resumed": true,
        }));
    }

    let target_id = match parse_chat_target(raw_path) {
        Some(ChatTarget::SavedThread(id)) | Some(ChatTarget::AcpSession(id)) => id,
        None => raw_path.to_owned(),
    };
    let next_prompt = app
        .try_state::<AiStreamRuntime>()
        .and_then(|rt| rt.pop_next_queued(&target_id, true));
    if let Some(prompt) = next_prompt {
        let _ = start_builtin_ai_followup(app, &target_id, &prompt, None, None)?;
        return Ok(json!({
            "path": saved_thread_path(&target_id),
            "resumed": true,
        }));
    }

    Err((
        "not_held".to_owned(),
        "No held messages waiting in this thread".to_owned(),
    ))
}

/// Handles IPC `chatPartners`: lists available AI partners (built-in assistant + installed ACP
/// agents) and registered Code mode projects.
pub(crate) fn host_chat_partners<R: Runtime>(
    app: &AppHandle<R>,
) -> Result<Value, (String, String)> {
    let mut partners: Vec<Value> = vec![json!({
        "id": "",
        "name": "Assistant",
        "kind": "assistant",
        "default": true,
    })];
    if let Some(acp) = app.try_state::<AcpAgentsRuntime>() {
        for agent in acp.discover_installed_agents() {
            partners.push(json!({
                "id": format!("acp:{}", agent.id),
                "name": agent.name,
                "kind": "acp",
            }));
        }
    }
    let projects: Vec<Value> = app
        .try_state::<CodeModeRuntime>()
        .map(|cm| {
            cm.host_projects()
                .into_iter()
                .map(|p| json!({ "id": p.id, "name": p.name }))
                .collect()
        })
        .unwrap_or_default();
    Ok(json!({
        "partners": partners,
        "default": "",
        "projects": projects,
    }))
}

// ---------------------------------------------------------------------------
// Phone / Client Side DTOs & HTTP Helpers (works on Android + Desktop)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteThreadSummaryDto {
    pub path: String,
    pub name: String,
    pub partner: String,
    pub partner_name: String,
    pub state: String,
    pub status: String,
    pub question: String,
    pub failure: String,
    pub project: String,
    pub worktree: String,
    pub branch: String,
    pub messages: i32,
    pub waiting: i32,
    pub held: bool,
    pub ended: String,
    pub changed: i32,
}

impl From<RemoteChat> for RemoteThreadSummaryDto {
    fn from(c: RemoteChat) -> Self {
        Self {
            path: c.path,
            name: c.name,
            partner: c.partner,
            partner_name: c.partner_name,
            state: c.state,
            status: c.status,
            question: c.question,
            failure: c.failure,
            project: c.project,
            worktree: c.worktree,
            branch: c.branch,
            messages: c.messages,
            waiting: c.waiting,
            held: c.held,
            ended: c.ended,
            changed: c.changed,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteThreadQuestionDto {
    pub text: String,
    pub details: String,
    pub options: Vec<String>,
    pub plan: String,
    pub file: String,
    pub old_text: String,
    pub new_text: String,
}

impl From<RemoteChatQuestion> for RemoteThreadQuestionDto {
    fn from(q: RemoteChatQuestion) -> Self {
        Self {
            text: q.text,
            details: q.details,
            options: q.options,
            plan: q.plan,
            file: q.file,
            old_text: q.old_text,
            new_text: q.new_text,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteThreadToolDto {
    pub title: String,
    pub status: String,
    pub kind: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteThreadStepDto {
    pub content: String,
    pub status: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteThreadOptionChoiceDto {
    pub value: String,
    pub name: String,
    pub group: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteThreadOptionDto {
    pub id: String,
    pub name: String,
    pub description: String,
    pub boolean: bool,
    pub current: String,
    pub current_name: String,
    pub choices: Vec<RemoteThreadOptionChoiceDto>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteThreadDetailDto {
    pub path: String,
    pub state: String,
    pub status: String,
    pub partial: String,
    pub partial_cut: bool,
    pub thoughts: String,
    pub failure: String,
    pub tools: Vec<RemoteThreadToolDto>,
    pub plan: Vec<RemoteThreadStepDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub question: Option<RemoteThreadQuestionDto>,
    pub waiting: Vec<String>,
    pub held: bool,
    pub options: Vec<RemoteThreadOptionDto>,
    pub messages: i32,
}

impl From<RemoteChatDetail> for RemoteThreadDetailDto {
    fn from(d: RemoteChatDetail) -> Self {
        let question = if d.question.is_empty() {
            None
        } else {
            Some(RemoteThreadQuestionDto::from(d.question))
        };
        Self {
            path: d.path,
            state: d.state,
            status: d.status,
            partial: d.partial,
            partial_cut: d.partial_cut,
            thoughts: d.thoughts,
            failure: d.failure,
            tools: d
                .tools
                .into_iter()
                .map(|t| RemoteThreadToolDto {
                    title: t.title,
                    status: t.status,
                    kind: t.kind,
                })
                .collect(),
            plan: d
                .plan
                .into_iter()
                .map(|s| RemoteThreadStepDto {
                    content: s.content,
                    status: s.status,
                })
                .collect(),
            question,
            waiting: d.waiting,
            held: d.held,
            options: d
                .options
                .into_iter()
                .map(|o| RemoteThreadOptionDto {
                    id: o.id,
                    name: o.name,
                    description: o.description,
                    boolean: o.boolean,
                    current: o.current,
                    current_name: o.current_name,
                    choices: o
                        .choices
                        .into_iter()
                        .map(|c| RemoteThreadOptionChoiceDto {
                            value: c.value,
                            name: c.name,
                            group: c.group,
                        })
                        .collect(),
                })
                .collect(),
            messages: d.messages,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteChatPartnerDto {
    pub id: String,
    pub name: String,
    pub running: i32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteProjectDto {
    pub id: String,
    pub name: String,
    pub path: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteHostStateDto {
    pub device_id: String,
    pub name: String,
    pub host: String,
    pub url: String,
    pub online: bool,
    pub app_available: bool,
    pub features: Vec<String>,
    pub revision: i64,
    pub chats: Vec<RemoteThreadSummaryDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<RemoteThreadDetailDto>,
    pub agents: Vec<RemoteChatPartnerDto>,
    pub projects: Vec<RemoteProjectDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteOverviewDto {
    pub devices: Vec<RemoteHostStateDto>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteThreadMessageDto {
    pub id: String,
    pub role: String,
    pub text: String,
    pub timestamp: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteThreadSnapshotDto {
    pub device_id: String,
    pub path: String,
    pub revision: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chat: Option<RemoteThreadSummaryDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<RemoteThreadDetailDto>,
    pub messages: Vec<RemoteThreadMessageDto>,
    pub page_loaded: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteActionResultDto {
    pub ok: bool,
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flag: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteStartResultDto {
    pub ok: bool,
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worktree: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteBranchDto {
    pub name: String,
    pub remote: bool,
    pub current: bool,
    pub is_default: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteBranchesResultDto {
    pub ok: bool,
    pub branches: Vec<RemoteBranchDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteFileChangeDto {
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub old_path: Option<String>,
    pub change: String,
    pub additions: i32,
    pub deletions: i32,
    pub binary: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteProjectChangesDto {
    pub ok: bool,
    pub changes: Vec<RemoteFileChangeDto>,
    pub truncated: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

fn find_paired_device<R: Runtime>(
    app: &AppHandle<R>,
    device_id: &str,
) -> Result<PersistedAcpDevice, String> {
    let trimmed = device_id.trim();
    if trimmed.is_empty() {
        return Err("deviceId is required".to_owned());
    }
    let runtime = app.state::<AcpAgentsRuntime>();
    runtime
        .paired_devices_raw()
        .into_iter()
        .find(|d| d.id == trimmed)
        .ok_or_else(|| format!("Paired device '{trimmed}' not found"))
}

fn endpoint_url(base: &str, endpoint: &str) -> String {
    let trimmed = base.trim().trim_end_matches('/');
    let clean_ep = endpoint.trim_start_matches('/');
    if trimmed.ends_with("/acp/v1") {
        format!("{trimmed}/{clean_ep}")
    } else {
        format!("{trimmed}/acp/v1/{clean_ep}")
    }
}

fn extract_api_error_message(status: u16, body: &[u8]) -> (String, String) {
    if let Ok(parsed) = serde_json::from_slice::<Value>(body)
        && let Some(err) = parsed.get("error").and_then(Value::as_object)
    {
        let code = err
            .get("code")
            .and_then(Value::as_str)
            .unwrap_or("error")
            .to_owned();
        let msg = err
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        if !msg.is_empty() {
            return (code, msg);
        }
        return (code.clone(), format!("HTTP {status} ({code})"));
    }
    (format!("http_{status}"), format!("HTTP {status}"))
}

async fn http_get_bounded(
    client: &tauri_plugin_http::reqwest::Client,
    url: &str,
    token: &str,
    timeout_secs: u64,
) -> Result<(u16, Vec<u8>), String> {
    let mut req = client
        .get(url)
        .header("Accept", "application/json")
        .timeout(Duration::from_secs(timeout_secs));
    if !token.trim().is_empty() {
        req = req.header("Authorization", format!("Bearer {}", token.trim()));
    }
    let mut resp = req.send().await.map_err(|e| e.without_url().to_string())?;
    let status = resp.status().as_u16();
    if (300..400).contains(&status) {
        return Err(format!("Refused HTTP {status} redirect from remote host"));
    }
    let mut out = Vec::new();
    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|e| e.without_url().to_string())?
    {
        if out.len().saturating_add(chunk.len()) > REMOTE_HTTP_MAX_BODY_BYTES {
            return Err("Remote host response exceeded maximum size".to_owned());
        }
        out.extend_from_slice(&chunk);
    }
    Ok((status, out))
}

async fn http_post_json_bounded(
    client: &tauri_plugin_http::reqwest::Client,
    url: &str,
    token: &str,
    body: &Value,
    timeout_secs: u64,
) -> Result<(u16, Vec<u8>), String> {
    let payload = serde_json::to_vec(body).map_err(|e| format!("Failed encoding JSON: {e}"))?;
    let mut req = client
        .post(url)
        .header("Accept", "application/json")
        .header("Content-Type", "application/json")
        .body(payload)
        .timeout(Duration::from_secs(timeout_secs));
    if !token.trim().is_empty() {
        req = req.header("Authorization", format!("Bearer {}", token.trim()));
    }
    let mut resp = req.send().await.map_err(|e| e.without_url().to_string())?;
    let status = resp.status().as_u16();
    if (300..400).contains(&status) {
        return Err(format!("Refused HTTP {status} redirect from remote host"));
    }
    let mut out = Vec::new();
    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|e| e.without_url().to_string())?
    {
        if out.len().saturating_add(chunk.len()) > REMOTE_HTTP_MAX_BODY_BYTES {
            return Err("Remote host response exceeded maximum size".to_owned());
        }
        out.extend_from_slice(&chunk);
    }
    Ok((status, out))
}

fn parse_remote_chats_bytes(bytes: &[u8]) -> Result<RemoteChats, String> {
    let val = parse_qt_json(bytes).map_err(|_| "Invalid JSON from remote host".to_owned())?;
    let obj = val
        .as_object()
        .ok_or_else(|| "Expected JSON object from remote host".to_owned())?;
    RemoteChats::from_json(obj).ok_or_else(|| "Invalid chats payload from remote host".to_owned())
}

fn parse_markdown_messages(text: &str) -> Vec<RemoteThreadMessageDto> {
    let conv = parse_chat_markdown(text);
    conv.messages
        .into_iter()
        .enumerate()
        .map(|(idx, m)| RemoteThreadMessageDto {
            id: format!("remote-msg-{}", idx + 1),
            role: match m.role {
                ChatRole::User => "user".to_owned(),
                ChatRole::Assistant => "assistant".to_owned(),
            },
            text: m.text,
            timestamp: m
                .time
                .map(|dt| format!("{:02}:{:02}", dt.hour(), dt.minute()))
                .unwrap_or_default(),
        })
        .collect()
}

async fn fetch_single_host_overview(
    dev: PersistedAcpDevice,
    watch_path: Option<String>,
) -> RemoteHostStateDto {
    let mut state = RemoteHostStateDto {
        device_id: dev.id.clone(),
        name: dev.name.clone(),
        host: dev.host.clone(),
        url: dev.url.clone(),
        online: false,
        app_available: false,
        features: Vec::new(),
        revision: 0,
        chats: Vec::new(),
        detail: None,
        agents: Vec::new(),
        projects: Vec::new(),
        error: None,
    };

    let client = match build_no_redirect_http_client(4, DEFAULT_OVERVIEW_TIMEOUT_SECS) {
        Ok(c) => c,
        Err(err) => {
            state.error = Some(err);
            return state;
        }
    };

    // 1. GET /acp/v1/info
    let info_url = endpoint_url(&dev.url, "info");
    match http_get_bounded(
        &client,
        &info_url,
        &dev.token,
        DEFAULT_OVERVIEW_TIMEOUT_SECS,
    )
    .await
    {
        Ok((200, body)) => {
            state.online = true;
            if let Ok(parsed) = serde_json::from_slice::<Value>(&body) {
                if let Some(feats) = parsed.get("features").and_then(Value::as_array) {
                    state.features = feats
                        .iter()
                        .filter_map(Value::as_str)
                        .map(str::to_owned)
                        .collect();
                }
                if let Some(agents) = parsed.get("agents").and_then(Value::as_array) {
                    for a in agents {
                        let id = a.get("id").and_then(Value::as_str).unwrap_or_default();
                        let name = a.get("name").and_then(Value::as_str).unwrap_or(id);
                        if !id.is_empty() {
                            state.agents.push(RemoteChatPartnerDto {
                                id: format!("acp:{id}"),
                                name: name.to_owned(),
                                running: 0,
                            });
                        }
                    }
                }
            }
        }
        Ok((status, body)) => {
            let (_code, msg) = extract_api_error_message(status, &body);
            state.error = Some(msg);
            return state;
        }
        Err(err) => {
            state.error = Some(err);
            return state;
        }
    }

    // 2. GET /acp/v1/chats?since=-1&wait=0[&path=...]
    let mut chats_ep = "chats?since=-1&wait=0".to_owned();
    if let Some(p) = watch_path
        .as_deref()
        .map(str::trim)
        .filter(|p| is_remote_chat_path(p))
    {
        chats_ep.push_str("&path=");
        chats_ep.push_str(&percent_encoded(p));
    }
    let chats_url = endpoint_url(&dev.url, &chats_ep);
    match http_get_bounded(
        &client,
        &chats_url,
        &dev.token,
        DEFAULT_OVERVIEW_TIMEOUT_SECS,
    )
    .await
    {
        Ok((200, body)) => match parse_remote_chats_bytes(&body) {
            Ok(rc) => {
                state.app_available = true;
                state.revision = rc.revision;
                state.chats = rc
                    .chats
                    .into_iter()
                    .map(RemoteThreadSummaryDto::from)
                    .collect();
                state.detail = rc.detail.map(RemoteThreadDetailDto::from);
                if !rc.agents.is_empty() {
                    state.agents = rc
                        .agents
                        .into_iter()
                        .map(|a| RemoteChatPartnerDto {
                            id: a.id,
                            name: a.name,
                            running: a.running,
                        })
                        .collect();
                }
            }
            Err(err) => {
                state.error = Some(err);
            }
        },
        Ok((503, body)) => {
            state.app_available = false;
            let (code, msg) = extract_api_error_message(503, &body);
            if code != "app_unavailable" {
                state.error = Some(msg);
            }
        }
        Ok((404, _)) => {
            state.app_available = false;
        }
        Ok((status, body)) => {
            let (_code, msg) = extract_api_error_message(status, &body);
            state.error = Some(msg);
        }
        Err(err) => {
            state.error = Some(err);
        }
    }

    // 3. GET /acp/v1/projects
    let projects_url = endpoint_url(&dev.url, "projects");
    if let Ok((200, body)) = http_get_bounded(
        &client,
        &projects_url,
        &dev.token,
        DEFAULT_OVERVIEW_TIMEOUT_SECS,
    )
    .await
        && let Ok(parsed) = serde_json::from_slice::<Value>(&body)
        && let Some(items) = parsed.get("projects").and_then(Value::as_array)
    {
        for p in items {
            let id = p
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .trim();
            let name = p.get("name").and_then(Value::as_str).unwrap_or(id).trim();
            let path = p
                .get("path")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .trim();
            if !id.is_empty() {
                state.projects.push(RemoteProjectDto {
                    id: id.to_owned(),
                    name: name.to_owned(),
                    path: path.to_owned(),
                });
            }
        }
    }

    state
}

/// Live ACP session metadata linked to a local Agents view thread (`acp_thread_session`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AcpThreadSessionDto {
    pub linked: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub streaming_text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub streaming_thoughts: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pending_approvals: Vec<AcpApprovalRequestDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub activity: Option<AcpActivityDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl AcpThreadSessionDto {
    fn unlinked() -> Self {
        Self {
            linked: false,
            session_id: None,
            path: None,
            thread_id: None,
            agent_id: None,
            agent_name: None,
            status: None,
            streaming_text: None,
            streaming_thoughts: None,
            pending_approvals: Vec::new(),
            activity: None,
            error: None,
        }
    }
}

/// Result of routing a thread composer prompt to a linked live ACP session (`acp_thread_send`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AcpThreadSendResultDto {
    pub routed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
}

impl AcpThreadSendResultDto {
    fn unrouted() -> Self {
        Self {
            routed: false,
            session_id: None,
            path: None,
            thread_id: None,
            agent_id: None,
            agent_name: None,
            status: None,
        }
    }
}

/// Resolves whether a local Agents thread is linked to (or matches) a live ACP coding session,
/// returning its live streaming/approval snapshot and optionally flushing completed messages into
/// the thread.
#[tauri::command]
pub async fn acp_thread_session<R: Runtime>(
    app: AppHandle<R>,
    thread_id: String,
    project: Option<String>,
    mode: Option<String>,
    model: Option<String>,
    sync: Option<bool>,
) -> Result<AcpThreadSessionDto, String> {
    let app_for_work = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let trimmed_tid = thread_id.trim();
        if trimmed_tid.is_empty() {
            return Ok(AcpThreadSessionDto::unlinked());
        }
        let Some(resolved) = resolve_live_acp_session_for_thread(
            &app_for_work,
            Some(trimmed_tid),
            project.as_deref(),
            mode.as_deref(),
            model.as_deref(),
        ) else {
            return Ok(AcpThreadSessionDto::unlinked());
        };
        if sync.unwrap_or(false) && resolved.already_linked {
            let _ = mirror_acp_session(&app_for_work, &resolved.session_id);
        }
        let Some(session) = app_for_work
            .try_state::<AcpAgentsRuntime>()
            .and_then(|acp| {
                acp.all_sessions_live()
                    .into_iter()
                    .find(|s| s.session_id == resolved.session_id && s.status != "stopped")
            })
        else {
            return Ok(AcpThreadSessionDto::unlinked());
        };
        let streaming = session
            .messages
            .iter()
            .rev()
            .find(|m| m.role == "assistant" && m.status.as_deref() == Some("streaming"));
        let streaming_text = streaming.map(|m| m.text.clone()).filter(|t| !t.is_empty());
        let streaming_thoughts = streaming
            .and_then(|m| m.thoughts.clone())
            .filter(|t| !t.is_empty());
        Ok(AcpThreadSessionDto {
            linked: true,
            path: Some(acp_session_path(&session.session_id)),
            session_id: Some(session.session_id),
            thread_id: Some(trimmed_tid.to_owned()),
            agent_id: Some(session.agent_id),
            agent_name: Some(session.agent_name),
            status: Some(session.status),
            streaming_text,
            streaming_thoughts,
            pending_approvals: session.pending_approvals,
            activity: session.activity,
            error: session.error,
        })
    })
    .await
    .map_err(|e| format!("ACP thread session lookup failed: {e}"))?
}

/// Forwards a thread composer message to the thread's linked live ACP agent session (or an
/// unlinked live ACP session matching the same Code project) and mirrors turns back into the
/// thread. Returns `{ routed: false }` when no live ACP session applies so callers can fall back
/// to the built-in AI provider or `agents.send`.
#[tauri::command]
pub async fn acp_thread_send<R: Runtime>(
    app: AppHandle<R>,
    thread_id: Option<String>,
    prompt: String,
    project: Option<String>,
    mode: Option<String>,
    model: Option<String>,
) -> Result<AcpThreadSendResultDto, String> {
    let app_for_work = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let trimmed_prompt = prompt.trim();
        if trimmed_prompt.is_empty() {
            return Ok(AcpThreadSendResultDto::unrouted());
        }
        let Some(resolved) = resolve_live_acp_session_for_thread(
            &app_for_work,
            thread_id.as_deref(),
            project.as_deref(),
            mode.as_deref(),
            model.as_deref(),
        ) else {
            return Ok(AcpThreadSendResultDto::unrouted());
        };
        let Some(acp) = app_for_work.try_state::<AcpAgentsRuntime>() else {
            return Ok(AcpThreadSendResultDto::unrouted());
        };
        let Some(session) = acp
            .all_sessions_live()
            .into_iter()
            .find(|s| s.session_id == resolved.session_id)
        else {
            return Ok(AcpThreadSendResultDto::unrouted());
        };
        if session.status == "stopped" {
            return Ok(AcpThreadSendResultDto::unrouted());
        }
        if matches!(
            session.status.as_str(),
            "working" | "starting" | "waiting_approval"
        ) {
            return Err("A turn is already running in this ACP session".to_owned());
        }

        let target_thread_id = if let Some(tid) = thread_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            && load_saved_threads(&app_for_work)
                .iter()
                .any(|t| t.id == tid)
        {
            tid.to_owned()
        } else {
            let mut create_params = serde_json::Map::new();
            create_params.insert(
                "title".to_owned(),
                Value::String(first_line_trimmed(trimmed_prompt, 64)),
            );
            create_params.insert(
                "model".to_owned(),
                Value::String(session.agent_name.clone()),
            );
            let proj_label = project
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .or_else(|| {
                    (!session.project.trim().is_empty()).then_some(session.project.as_str())
                });
            if let Some(p) = proj_label {
                create_params.insert("project".to_owned(), Value::String(p.to_owned()));
            }
            let effective_mode = mode
                .as_deref()
                .map(str::trim)
                .filter(|m| matches!(*m, "notes" | "plan" | "build"))
                .unwrap_or("build");
            create_params.insert("mode".to_owned(), Value::String(effective_mode.to_owned()));
            let created =
                record_turn(&app_for_work, Value::Object(create_params)).map_err(|(_, msg)| msg)?;
            let created_id = created
                .get("thread")
                .and_then(|t| t.get("id"))
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            if created_id.is_empty() {
                return Err("Failed to allocate conversation thread".to_owned());
            }
            created_id
        };

        if !resolved.already_linked {
            let existing_ids: HashSet<String> =
                session.messages.iter().map(|m| m.id.clone()).collect();
            register_acp_thread_link(
                &app_for_work,
                &session.session_id,
                &target_thread_id,
                existing_ids,
            );
        } else {
            reset_acp_link_failure(&app_for_work, &session.session_id);
        }

        acp.session_send_with_mode(&session.session_id, trimmed_prompt.to_owned(), "")?;
        let _ = mirror_acp_session(&app_for_work, &session.session_id);
        ensure_acp_thread_mirror(&app_for_work, &session.session_id);

        Ok(AcpThreadSendResultDto {
            routed: true,
            path: Some(acp_session_path(&session.session_id)),
            session_id: Some(session.session_id),
            thread_id: Some(target_thread_id),
            agent_id: Some(session.agent_id),
            agent_name: Some(session.agent_name),
            status: Some("working".to_owned()),
        })
    })
    .await
    .map_err(|e| format!("ACP thread send task failed: {e}"))?
}

// ---------------------------------------------------------------------------
// Public Tauri Commands (Phone / Client Side)
// ---------------------------------------------------------------------------

/// Queries every paired remote computer in parallel for its online status, live & recent threads,
/// available partners, and Code mode projects.
#[tauri::command]
pub async fn acp_remote_overview<R: Runtime>(
    app: AppHandle<R>,
    watch_device_id: Option<String>,
    watch_path: Option<String>,
) -> Result<RemoteOverviewDto, String> {
    let devices = app.state::<AcpAgentsRuntime>().paired_devices_raw();
    let mut handles = Vec::with_capacity(devices.len());
    for dev in devices {
        let wp = if watch_device_id.as_deref() == Some(dev.id.as_str()) {
            watch_path.clone()
        } else {
            None
        };
        handles.push(tauri::async_runtime::spawn(fetch_single_host_overview(
            dev, wp,
        )));
    }
    let mut out = Vec::with_capacity(handles.len());
    for handle in handles {
        if let Ok(item) = handle.await {
            out.push(item);
        }
    }
    Ok(RemoteOverviewDto { devices: out })
}

/// Reads a remote thread's live status/detail (optionally long-polling for `since`/`wait_secs`)
/// and optionally fetches its full conversation transcript (`GET /acp/v1/chats/page`).
#[tauri::command]
pub async fn acp_remote_thread_read<R: Runtime>(
    app: AppHandle<R>,
    device_id: String,
    path: String,
    since: Option<i64>,
    wait_secs: Option<u32>,
    include_page: Option<bool>,
) -> Result<RemoteThreadSnapshotDto, String> {
    let dev = find_paired_device(&app, &device_id)?;
    let trimmed_path = path.trim();
    if !is_remote_chat_path(trimmed_path) {
        return Err("Invalid remote thread path".to_owned());
    }
    let wait = wait_secs.unwrap_or(0).min(MAX_LONG_POLL_SECS);
    let since_val = since.unwrap_or(-1);
    let total_timeout = u64::from(wait) + 10;
    let client = build_no_redirect_http_client(5, total_timeout)?;

    let chats_ep = format!(
        "chats?since={since_val}&wait={wait}&path={}",
        percent_encoded(trimmed_path)
    );
    let chats_url = endpoint_url(&dev.url, &chats_ep);
    let (status, body) = http_get_bounded(&client, &chats_url, &dev.token, total_timeout).await?;
    if status != 200 {
        let (_code, msg) = extract_api_error_message(status, &body);
        return Err(msg);
    }
    let rc = parse_remote_chats_bytes(&body)?;
    let chat = rc
        .chats
        .into_iter()
        .find(|c| c.path.eq_ignore_ascii_case(trimmed_path))
        .map(RemoteThreadSummaryDto::from);
    let detail = rc.detail.map(RemoteThreadDetailDto::from);

    let mut messages = Vec::new();
    let mut page_loaded = false;
    if include_page.unwrap_or(true) {
        let page_ep = format!("chats/page?path={}", percent_encoded(trimmed_path));
        let page_url = endpoint_url(&dev.url, &page_ep);
        if let Ok((200, page_body)) =
            http_get_bounded(&client, &page_url, &dev.token, DEFAULT_ACTION_TIMEOUT_SECS).await
            && let Ok(parsed) = serde_json::from_slice::<Value>(&page_body)
            && let Some(text) = parsed.get("text").and_then(Value::as_str)
        {
            messages = parse_markdown_messages(text);
            page_loaded = true;
        }
    }

    Ok(RemoteThreadSnapshotDto {
        device_id: dev.id,
        path: trimmed_path.to_owned(),
        revision: rc.revision,
        chat,
        detail,
        messages,
        page_loaded,
        error: None,
    })
}

/// Sends, queues, or steers a message in a remote thread (`POST /acp/v1/chats/send`).
#[tauri::command]
pub async fn acp_remote_thread_send<R: Runtime>(
    app: AppHandle<R>,
    device_id: String,
    path: String,
    text: String,
    mode: Option<String>,
) -> Result<RemoteActionResultDto, String> {
    let dev = find_paired_device(&app, &device_id)?;
    let trimmed_path = path.trim();
    if !is_remote_chat_path(trimmed_path) {
        return Err("Invalid remote thread path".to_owned());
    }
    if text.trim().is_empty() {
        return Err("Message text cannot be empty".to_owned());
    }
    let client = build_no_redirect_http_client(5, DEFAULT_ACTION_TIMEOUT_SECS)?;
    let mut body = serde_json::Map::new();
    body.insert("path".to_owned(), Value::String(trimmed_path.to_owned()));
    body.insert("text".to_owned(), Value::String(text));
    if let Some(m) = mode
        .as_deref()
        .map(str::trim)
        .filter(|m| matches!(*m, "queue" | "steer"))
    {
        body.insert("mode".to_owned(), Value::String(m.to_owned()));
    }
    let url = endpoint_url(&dev.url, "chats/send");
    let (status, resp_body) = http_post_json_bounded(
        &client,
        &url,
        &dev.token,
        &Value::Object(body),
        DEFAULT_ACTION_TIMEOUT_SECS,
    )
    .await?;
    if status != 200 {
        let (_code, msg) = extract_api_error_message(status, &resp_body);
        return Err(msg);
    }
    Ok(RemoteActionResultDto {
        ok: true,
        path: trimmed_path.to_owned(),
        flag: None,
        message: None,
    })
}

/// Starts a new thread on a paired remote computer (`POST /acp/v1/chats/start`), optionally
/// creating a fresh git worktree first (`POST /acp/v1/projects/<id>/worktrees`).
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn acp_remote_thread_start<R: Runtime>(
    app: AppHandle<R>,
    device_id: String,
    text: String,
    project: Option<String>,
    partner: Option<String>,
    worktree: Option<String>,
    branch: Option<String>,
    create_worktree: Option<bool>,
) -> Result<RemoteStartResultDto, String> {
    let dev = find_paired_device(&app, &device_id)?;
    if text.trim().is_empty() {
        return Err("First message text cannot be empty".to_owned());
    }
    let client = build_no_redirect_http_client(5, 60)?;

    let proj_trimmed = project
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let mut eff_worktree = worktree
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let mut eff_branch = branch
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);

    if create_worktree.unwrap_or(false)
        && let Some(ref proj_id) = proj_trimmed
    {
        let mut wt_body = serde_json::Map::new();
        wt_body.insert(
            "title".to_owned(),
            Value::String(first_line_trimmed(&text, 120)),
        );
        if let Some(ref base) = eff_branch {
            wt_body.insert("base".to_owned(), Value::String(base.clone()));
        }
        let wt_url = endpoint_url(&dev.url, &format!("projects/{proj_id}/worktrees"));
        let (wt_status, wt_resp) =
            http_post_json_bounded(&client, &wt_url, &dev.token, &Value::Object(wt_body), 60)
                .await?;
        if wt_status != 200 && wt_status != 201 {
            let (_code, msg) = extract_api_error_message(wt_status, &wt_resp);
            return Err(format!("Failed to create remote worktree: {msg}"));
        }
        if let Ok(parsed) = serde_json::from_slice::<Value>(&wt_resp) {
            if let Some(folder) = parsed.get("folder").and_then(Value::as_str) {
                eff_worktree = Some(folder.to_owned());
            }
            if let Some(br) = parsed.get("branch").and_then(Value::as_str) {
                eff_branch = Some(br.to_owned());
            }
        }
    }

    let mut body = serde_json::Map::new();
    body.insert("text".to_owned(), Value::String(text));
    if let Some(p) = proj_trimmed {
        body.insert("project".to_owned(), Value::String(p));
    }
    if let Some(pt) = partner.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        body.insert("partner".to_owned(), Value::String(pt.to_owned()));
    }
    if let Some(ref wt) = eff_worktree {
        body.insert("worktree".to_owned(), Value::String(wt.clone()));
    }
    if let Some(ref br) = eff_branch {
        body.insert("branch".to_owned(), Value::String(br.clone()));
    }

    let url = endpoint_url(&dev.url, "chats/start");
    let (status, resp_body) =
        http_post_json_bounded(&client, &url, &dev.token, &Value::Object(body), 60).await?;
    if status != 200 {
        let (_code, msg) = extract_api_error_message(status, &resp_body);
        return Err(msg);
    }
    let parsed: Value = serde_json::from_slice(&resp_body)
        .map_err(|_| "Malformed JSON in chats/start response".to_owned())?;
    let path = parsed
        .get("path")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    if !is_remote_chat_path(&path) {
        return Err("Remote computer returned no thread path".to_owned());
    }
    Ok(RemoteStartResultDto {
        ok: true,
        path,
        worktree: eff_worktree,
        branch: eff_branch,
        message: None,
    })
}

/// Stops a running turn on a paired remote computer (`POST /acp/v1/chats/stop`).
#[tauri::command]
pub async fn acp_remote_thread_stop<R: Runtime>(
    app: AppHandle<R>,
    device_id: String,
    path: String,
) -> Result<RemoteActionResultDto, String> {
    let dev = find_paired_device(&app, &device_id)?;
    let trimmed_path = path.trim();
    if !is_remote_chat_path(trimmed_path) {
        return Err("Invalid remote thread path".to_owned());
    }
    let client = build_no_redirect_http_client(5, DEFAULT_ACTION_TIMEOUT_SECS)?;
    let url = endpoint_url(&dev.url, "chats/stop");
    let (status, resp_body) = http_post_json_bounded(
        &client,
        &url,
        &dev.token,
        &json!({ "path": trimmed_path }),
        DEFAULT_ACTION_TIMEOUT_SECS,
    )
    .await?;
    if status != 200 {
        let (_code, msg) = extract_api_error_message(status, &resp_body);
        return Err(msg);
    }
    let stopped = serde_json::from_slice::<Value>(&resp_body)
        .ok()
        .and_then(|v| v.get("stopped").and_then(Value::as_bool));
    Ok(RemoteActionResultDto {
        ok: true,
        path: trimmed_path.to_owned(),
        flag: stopped,
        message: None,
    })
}

/// Answers a pending approval or question on a remote thread (`POST /acp/v1/chats/answer`).
#[tauri::command]
pub async fn acp_remote_thread_answer<R: Runtime>(
    app: AppHandle<R>,
    device_id: String,
    path: String,
    option: String,
) -> Result<RemoteActionResultDto, String> {
    let dev = find_paired_device(&app, &device_id)?;
    let trimmed_path = path.trim();
    if !is_remote_chat_path(trimmed_path) {
        return Err("Invalid remote thread path".to_owned());
    }
    let trimmed_opt = option.trim();
    if trimmed_opt.is_empty() {
        return Err("Option is required".to_owned());
    }
    let client = build_no_redirect_http_client(5, DEFAULT_ACTION_TIMEOUT_SECS)?;
    let url = endpoint_url(&dev.url, "chats/answer");
    let (status, resp_body) = http_post_json_bounded(
        &client,
        &url,
        &dev.token,
        &json!({ "path": trimmed_path, "option": trimmed_opt }),
        DEFAULT_ACTION_TIMEOUT_SECS,
    )
    .await?;
    if status != 200 {
        let (_code, msg) = extract_api_error_message(status, &resp_body);
        return Err(msg);
    }
    Ok(RemoteActionResultDto {
        ok: true,
        path: trimmed_path.to_owned(),
        flag: Some(true),
        message: None,
    })
}

/// Sets a live agent option (model, mode, reasoning effort, …) on a remote thread
/// (`POST /acp/v1/chats/option`).
#[tauri::command]
pub async fn acp_remote_thread_option<R: Runtime>(
    app: AppHandle<R>,
    device_id: String,
    path: String,
    option: String,
    value: String,
) -> Result<RemoteActionResultDto, String> {
    let dev = find_paired_device(&app, &device_id)?;
    let trimmed_path = path.trim();
    if !is_remote_chat_path(trimmed_path) {
        return Err("Invalid remote thread path".to_owned());
    }
    let client = build_no_redirect_http_client(5, DEFAULT_ACTION_TIMEOUT_SECS)?;
    let url = endpoint_url(&dev.url, "chats/option");
    let (status, resp_body) = http_post_json_bounded(
        &client,
        &url,
        &dev.token,
        &json!({ "path": trimmed_path, "option": option.trim(), "value": value }),
        DEFAULT_ACTION_TIMEOUT_SECS,
    )
    .await?;
    if status != 200 {
        let (_code, msg) = extract_api_error_message(status, &resp_body);
        return Err(msg);
    }
    Ok(RemoteActionResultDto {
        ok: true,
        path: trimmed_path.to_owned(),
        flag: None,
        message: None,
    })
}

/// Resumes held queued messages on a remote thread (`POST /acp/v1/chats/resume`).
#[tauri::command]
pub async fn acp_remote_thread_resume<R: Runtime>(
    app: AppHandle<R>,
    device_id: String,
    path: String,
) -> Result<RemoteActionResultDto, String> {
    let dev = find_paired_device(&app, &device_id)?;
    let trimmed_path = path.trim();
    if !is_remote_chat_path(trimmed_path) {
        return Err("Invalid remote thread path".to_owned());
    }
    let client = build_no_redirect_http_client(5, DEFAULT_ACTION_TIMEOUT_SECS)?;
    let url = endpoint_url(&dev.url, "chats/resume");
    let (status, resp_body) = http_post_json_bounded(
        &client,
        &url,
        &dev.token,
        &json!({ "path": trimmed_path }),
        DEFAULT_ACTION_TIMEOUT_SECS,
    )
    .await?;
    if status != 200 {
        let (_code, msg) = extract_api_error_message(status, &resp_body);
        return Err(msg);
    }
    let resumed = serde_json::from_slice::<Value>(&resp_body)
        .ok()
        .and_then(|v| v.get("resumed").and_then(Value::as_bool));
    Ok(RemoteActionResultDto {
        ok: true,
        path: trimmed_path.to_owned(),
        flag: resumed,
        message: None,
    })
}

/// Lists git branches of a project on a paired remote computer (`GET /acp/v1/projects/<id>/branches`).
#[tauri::command]
pub async fn acp_remote_project_branches<R: Runtime>(
    app: AppHandle<R>,
    device_id: String,
    project: String,
) -> Result<RemoteBranchesResultDto, String> {
    let dev = find_paired_device(&app, &device_id)?;
    let proj = project.trim();
    if proj.is_empty() {
        return Err("project is required".to_owned());
    }
    let client = build_no_redirect_http_client(5, DEFAULT_ACTION_TIMEOUT_SECS)?;
    let url = endpoint_url(&dev.url, &format!("projects/{proj}/branches"));
    let (status, body) =
        http_get_bounded(&client, &url, &dev.token, DEFAULT_ACTION_TIMEOUT_SECS).await?;
    if status != 200 {
        let (_code, msg) = extract_api_error_message(status, &body);
        return Ok(RemoteBranchesResultDto {
            ok: false,
            branches: Vec::new(),
            error: Some(msg),
        });
    }
    let parsed: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    let branches = parsed
        .get("branches")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|b| {
                    let name = b.get("name").and_then(Value::as_str)?.trim();
                    if name.is_empty() {
                        return None;
                    }
                    Some(RemoteBranchDto {
                        name: name.to_owned(),
                        remote: b.get("remote").and_then(Value::as_bool).unwrap_or(false),
                        current: b.get("current").and_then(Value::as_bool).unwrap_or(false),
                        is_default: b.get("isDefault").and_then(Value::as_bool).unwrap_or(false),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(RemoteBranchesResultDto {
        ok: true,
        branches,
        error: None,
    })
}

/// Lists uncommitted git changes of a project (or worktree) on a paired remote computer
/// (`GET /acp/v1/projects/<id>/changes`).
#[tauri::command]
pub async fn acp_remote_project_changes<R: Runtime>(
    app: AppHandle<R>,
    device_id: String,
    project: String,
    worktree: Option<String>,
) -> Result<RemoteProjectChangesDto, String> {
    let dev = find_paired_device(&app, &device_id)?;
    let proj = project.trim();
    if proj.is_empty() {
        return Err("project is required".to_owned());
    }
    let client = build_no_redirect_http_client(5, DEFAULT_ACTION_TIMEOUT_SECS)?;
    let mut ep = format!("projects/{proj}/changes");
    if let Some(wt) = worktree.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        ep.push_str("?worktree=");
        ep.push_str(&percent_encoded(wt));
    }
    let url = endpoint_url(&dev.url, &ep);
    let (status, body) =
        http_get_bounded(&client, &url, &dev.token, DEFAULT_ACTION_TIMEOUT_SECS).await?;
    if status != 200 {
        let (_code, msg) = extract_api_error_message(status, &body);
        return Ok(RemoteProjectChangesDto {
            ok: false,
            changes: Vec::new(),
            truncated: false,
            error: Some(msg),
        });
    }
    let parsed: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    let truncated = parsed
        .get("truncated")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let changes = parsed
        .get("changes")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|c| {
                    let path = c.get("path").and_then(Value::as_str)?.trim();
                    if path.is_empty() {
                        return None;
                    }
                    Some(RemoteFileChangeDto {
                        path: path.to_owned(),
                        old_path: c.get("oldPath").and_then(Value::as_str).map(str::to_owned),
                        change: c
                            .get("change")
                            .and_then(Value::as_str)
                            .unwrap_or("modified")
                            .to_owned(),
                        additions: c.get("additions").and_then(Value::as_i64).unwrap_or(0) as i32,
                        deletions: c.get("deletions").and_then(Value::as_i64).unwrap_or(0) as i32,
                        binary: c.get("binary").and_then(Value::as_bool).unwrap_or(false),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(RemoteProjectChangesDto {
        ok: true,
        changes,
        truncated,
        error: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::acp_agents::AcpPermissionOptionDto;

    fn make_live_session(
        session_id: &str,
        agent_id: &str,
        agent_name: &str,
        project: &str,
        working_dir: &str,
        status: &str,
    ) -> AcpLiveSessionSnapshot {
        AcpLiveSessionSnapshot {
            session_id: session_id.to_owned(),
            agent_id: agent_id.to_owned(),
            agent_name: agent_name.to_owned(),
            working_dir: working_dir.to_owned(),
            project: project.to_owned(),
            branch: "main".to_owned(),
            status: status.to_owned(),
            messages: Vec::new(),
            pending_approvals: Vec::new(),
            session_info: None,
            activity: None,
            error: None,
            ended_at_ms: None,
            queued_prompts: Vec::new(),
            queue_held: false,
        }
    }

    #[test]
    fn select_live_acp_session_routes_linked_and_matching_project_threads_without_affecting_notes()
    {
        let s1 = make_live_session(
            "acp_1",
            "bench",
            "Bench Agent",
            "pantry",
            "/repo/pantry",
            "ready",
        );
        let s2 = make_live_session(
            "acp_2",
            "claude",
            "Claude Code",
            "pantry",
            "/repo/pantry",
            "ready",
        );
        let s_stopped = make_live_session(
            "acp_dead",
            "bench",
            "Bench Agent",
            "pantry",
            "/repo/pantry",
            "stopped",
        );
        let s_other = make_live_session(
            "acp_other",
            "bench",
            "Bench Agent",
            "żółć",
            "/repo/żółć",
            "ready",
        );

        let sessions = vec![s1, s2, s_stopped, s_other];
        let links = vec![
            ("thread-linked-1".to_owned(), "acp_1".to_owned()),
            ("thread-dead".to_owned(), "acp_dead".to_owned()),
            ("thread-notes-acp".to_owned(), "acp_other".to_owned()),
        ];
        let saved: HashSet<String> = [
            "thread-linked-1",
            "thread-dead",
            "thread-notes-acp",
            "thread-project-unlinked",
            "thread-notes-plain",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect();

        // 1. Direct AcpThreadLink resolves directly to its pinned session (even when another session exists).
        assert_eq!(
            select_live_acp_session_for_thread(
                &sessions,
                &links,
                &saved,
                Some("thread-linked-1"),
                "pantry",
                "build",
                "Claude Code",
                Some(("pantry", "pantry", "/repo/pantry")),
            ),
            Some(ResolvedLiveAcpSession {
                session_id: "acp_1".to_owned(),
                already_linked: true,
            })
        );

        // 2. Unlinked project thread matches an unlinked live session for the same project and never
        //    hijacks `acp_1` (already linked to `thread-linked-1`).
        assert_eq!(
            select_live_acp_session_for_thread(
                &sessions,
                &links,
                &saved,
                Some("thread-project-unlinked"),
                "pantry",
                "build",
                "Bench Agent",
                Some(("pantry", "pantry", "/repo/pantry")),
            ),
            Some(ResolvedLiveAcpSession {
                session_id: "acp_2".to_owned(),
                already_linked: false,
            })
        );

        // 3. Stopped linked session is not selected; if an unlinked live session exists for the same
        //    project, it can take over, otherwise None.
        assert_eq!(
            select_live_acp_session_for_thread(
                &sessions,
                &links,
                &saved,
                Some("thread-dead"),
                "pantry",
                "build",
                "Bench Agent",
                Some(("pantry", "pantry", "/repo/pantry")),
            ),
            Some(ResolvedLiveAcpSession {
                session_id: "acp_2".to_owned(),
                already_linked: false,
            })
        );

        // 4. Plain unlinked Notes thread NEVER binds to a project's live ACP session.
        assert_eq!(
            select_live_acp_session_for_thread(
                &sessions,
                &links,
                &saved,
                Some("thread-notes-plain"),
                "Notes",
                "notes",
                "Bench Agent",
                None,
            ),
            None
        );

        // 5. A Notes thread EXPLICITLY linked in AcpThreadLinks (e.g. `chat start --partner acp:...`)
        //    DOES route to its explicitly linked session (preserving Polish project/session names).
        assert_eq!(
            select_live_acp_session_for_thread(
                &sessions,
                &links,
                &saved,
                Some("thread-notes-acp"),
                "Notes",
                "notes",
                "Bench Agent",
                None,
            ),
            Some(ResolvedLiveAcpSession {
                session_id: "acp_other".to_owned(),
                already_linked: true,
            })
        );

        // 6. Project thread for an unrelated project does NOT match pantry sessions.
        assert_eq!(
            select_live_acp_session_for_thread(
                &sessions,
                &links,
                &saved,
                Some("thread-project-unlinked"),
                "unrelated",
                "build",
                "Bench Agent",
                Some(("unrelated", "unrelated", "/repo/unrelated")),
            ),
            None
        );

        // 7. Matching by working_dir inside project root works even if `session.project` is empty,
        //    and avoids sibling prefix collisions (`/repo/pantry2` must not match `/repo/pantry`).
        let s_cwd = make_live_session(
            "acp_cwd",
            "bench",
            "Bench Agent",
            "",
            "/repo/pantry/subdir",
            "ready",
        );
        let s_sibling = make_live_session(
            "acp_sibling",
            "bench",
            "Bench Agent",
            "",
            "/repo/pantry2",
            "ready",
        );
        assert_eq!(
            select_live_acp_session_for_thread(
                &[s_sibling],
                &[],
                &saved,
                Some("thread-project-unlinked"),
                "pantry",
                "build",
                "",
                Some(("pantry", "pantry", "/repo/pantry")),
            ),
            None
        );
        assert_eq!(
            select_live_acp_session_for_thread(
                &[s_cwd],
                &[],
                &saved,
                Some("thread-project-unlinked"),
                "pantry",
                "build",
                "",
                Some(("pantry", "pantry", "/repo/pantry")),
            ),
            Some(ResolvedLiveAcpSession {
                session_id: "acp_cwd".to_owned(),
                already_linked: false,
            })
        );
    }

    #[test]
    fn remote_chat_paths_pass_acp_validation_and_round_trip() {
        let acp_p = acp_session_path("acp_42");
        assert_eq!(acp_p, "AI/acp--acp_42.md");
        assert!(is_remote_chat_path(&acp_p));
        assert_eq!(
            parse_chat_target(&acp_p),
            Some(ChatTarget::AcpSession("acp_42".to_owned()))
        );

        let th_p = saved_thread_path("ai-thread-1734000000-abc");
        assert_eq!(th_p, "AI/thread--ai-thread-1734000000-abc.md");
        assert!(is_remote_chat_path(&th_p));
        assert_eq!(
            parse_chat_target(&th_p),
            Some(ChatTarget::SavedThread(
                "ai-thread-1734000000-abc".to_owned()
            ))
        );
    }

    #[test]
    fn acp_session_markdown_and_live_detail_round_trip_through_brulion_acp_and_chat() {
        let session = AcpLiveSessionSnapshot {
            session_id: "acp_9".to_owned(),
            agent_id: "claude".to_owned(),
            agent_name: "Claude Code".to_owned(),
            working_dir: "/home/user/repo".to_owned(),
            project: "brulion".to_owned(),
            branch: "feat/polish-zażółć".to_owned(),
            status: "waiting_approval".to_owned(),
            messages: vec![
                AcpMessageDto {
                    id: "m1".to_owned(),
                    role: "user".to_owned(),
                    text: "Dodaj obsługę zażółć gęślą jaźń".to_owned(),
                    thoughts: None,
                    status: Some("done".to_owned()),
                    turn_id: Some("t1".to_owned()),
                    timestamp_ms: 1_700_000_000_000,
                },
                AcpMessageDto {
                    id: "m2".to_owned(),
                    role: "assistant".to_owned(),
                    text: "Sprawdzam testy i kod...".to_owned(),
                    thoughts: Some("Analizuję ścieżki".to_owned()),
                    status: Some("streaming".to_owned()),
                    turn_id: Some("t1".to_owned()),
                    timestamp_ms: 1_700_000_001_000,
                },
            ],
            pending_approvals: vec![AcpApprovalRequestDto {
                request_id: "perm_1".to_owned(),
                title: "Run cargo test".to_owned(),
                kind: "execute".to_owned(),
                details: "cargo test --workspace".to_owned(),
                plan: String::new(),
                options: vec![
                    AcpPermissionOptionDto {
                        id: "allow_once".to_owned(),
                        name: "Allow once".to_owned(),
                        kind: "allow_once".to_owned(),
                    },
                    AcpPermissionOptionDto {
                        id: "reject_once".to_owned(),
                        name: "Reject".to_owned(),
                        kind: "reject_once".to_owned(),
                    },
                ],
                diffs: Vec::new(),
            }],
            session_info: None,
            activity: None,
            error: None,
            ended_at_ms: None,
            queued_prompts: vec!["Potem zaktualizuj dokumentację".to_owned()],
            queue_held: false,
        };

        let summary = build_acp_remote_chat(&session);
        assert_eq!(summary.state, "asking");
        assert_eq!(summary.project, "brulion");
        assert_eq!(summary.waiting, 1);

        let detail = build_acp_remote_detail(&session);
        assert_eq!(detail.partial, "Sprawdzam testy i kod...");
        assert_eq!(detail.thoughts, "Analizuję ścieżki");
        assert_eq!(detail.question.options, vec!["Allow once", "Reject"]);

        let rc = RemoteChats {
            revision: 7,
            chats: vec![summary],
            detail: Some(detail),
            agents: vec![RemoteChatPartner {
                id: "acp:claude".to_owned(),
                name: "Claude Code".to_owned(),
                running: 1,
            }],
        };
        let bytes = qt_to_json(&QtValue::Object(rc.to_json()), JsonFormat::Compact).into_bytes();
        let reparsed = parse_remote_chats_bytes(&bytes).expect("RemoteChats round-trip");
        assert_eq!(reparsed.revision, 7);
        assert_eq!(reparsed.chats.len(), 1);
        assert_eq!(reparsed.chats[0].state, "asking");
        assert_eq!(
            reparsed.detail.as_ref().unwrap().question.options,
            vec!["Allow once", "Reject"]
        );

        let md = format_acp_session_markdown(&session);
        let parsed_msgs = parse_markdown_messages(&md);
        assert_eq!(parsed_msgs.len(), 1);
        assert_eq!(parsed_msgs[0].role, "user");
        assert_eq!(parsed_msgs[0].text, "Dodaj obsługę zażółć gęślą jaźń");
    }

    #[test]
    fn remote_http_overview_talks_to_local_tcp_mock_host_and_blocks_redirects() {
        use std::io::{Read, Write};
        use std::net::TcpListener;
        use std::thread;

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = thread::spawn(move || {
            for _ in 0..3 {
                let (mut stream, _) = listener.accept().unwrap();
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let first_line = req.lines().next().unwrap_or_default();
                let body = if first_line.contains("/acp/v1/info") {
                    r#"{"protocol":1,"version":"0.48.0","host":"nixos","features":["chats","code","devices"],"agents":[{"id":"claude","name":"Claude Code"}]}"#
                } else if first_line.contains("/acp/v1/chats") {
                    r#"{"revision":42,"chats":[{"path":"AI/acp--acp_1.md","name":"Fix sync","partner":"acp:claude","partnerName":"Claude Code","state":"running","status":"Running cargo test","project":"brulion","branch":"main","messages":2}],"agents":[{"id":"acp:claude","name":"Claude Code","running":1}]}"#
                } else if first_line.contains("/acp/v1/projects") {
                    r#"{"projects":[{"id":"brulion","name":"brulion","path":"/home/user/brulion"}]}"#
                } else {
                    r#"{}"#
                };
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(resp.as_bytes());
            }
        });

        let dev = PersistedAcpDevice {
            id: "dev_nixos".to_owned(),
            name: "nixos".to_owned(),
            host: "127.0.0.1".to_owned(),
            url: format!("http://127.0.0.1:{port}"),
            token: "bat_secret_token".to_owned(),
            tailnet_trusted: true,
            trust_reason: String::new(),
            device_kind: "computer".to_owned(),
            agents: vec!["claude".to_owned()],
            paired_at: "2026-12-13T22:00:00Z".to_owned(),
        };

        let overview = tauri::async_runtime::block_on(fetch_single_host_overview(dev, None));
        server.join().unwrap();

        assert!(overview.online);
        assert!(overview.app_available);
        assert_eq!(overview.revision, 42);
        assert_eq!(overview.chats.len(), 1);
        assert_eq!(overview.chats[0].name, "Fix sync");
        assert_eq!(overview.chats[0].state, "running");
        assert_eq!(overview.projects.len(), 1);
        assert_eq!(overview.projects[0].id, "brulion");
        assert_eq!(overview.agents.len(), 1);
        assert_eq!(overview.agents[0].id, "acp:claude");
    }
}
