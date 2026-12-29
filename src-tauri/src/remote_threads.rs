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
//! 3. **A device that cannot serve** (a phone; `start_device_publisher`): publishes its own
//!    conversations to every host it is paired with (`POST devices/publish`), takes what other
//!    devices ask of it from its inbox there (`GET devices/inbox?wait=`, a long poll), runs it with
//!    the `host_chat_*` handlers as if its own user had asked, and says so (`POST devices/done`).
//!    A client lists such devices through their host (`GET devices`, `chats…?device=<id>`): a
//!    device id `<host>~<device>` names one, `self~<device>` one that publishes through this app's
//!    own `acp serve`.

#![forbid(unsafe_code)]
#![cfg_attr(
    not(any(
        all(unix, not(any(target_os = "android", target_os = "ios"))),
        test,
        feature = "e2e"
    )),
    allow(dead_code)
)]

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, LazyLock, Mutex};
use std::time::{Duration, Instant};

use brulion_acp::appchats::{
    CHAT_PICTURE_TOKEN_CHARS, MAX_LIVE_TEXT_CHARS, MAX_LIVE_THOUGHTS_CHARS, MAX_MESSAGE_ID_CHARS,
    MAX_REMOTE_CHATS, MAX_REMOTE_PAGE_BYTES, MIN_MESSAGE_ID_CHARS, RemoteChat, RemoteChatChoice,
    RemoteChatDetail, RemoteChatOption, RemoteChatPartner, RemoteChatQuestion, RemoteChatStep,
    RemoteChatTool, RemoteChats, RemotePicture, chat_picture_display_name, chat_picture_file_name,
    is_chat_picture_path, is_message_id, is_remote_chat_path, keep_end, pictures_json,
    remote_picture_mime, remote_pictures_from_json, split_chat_pictures, with_chat_pictures,
};
use brulion_acp::isotime::iso_ms;
use brulion_acp::{
    DEVICES_FEATURE, DeviceKind, DevicePublication, INBOX_WAIT_SECONDS,
    MAX_INBOX_PAGE_RESULT_BYTES, MAX_INBOX_REQUESTS, MAX_INBOX_RESULT_BYTES,
    MAX_TERMINAL_INPUT_BYTES, MAX_WATCHED, RemoteDevices, SCRATCH_PROJECT, Scope, Scopes,
    connection_name, connection_of, default_scratch_root, default_worktrees_root, device_kind_name,
    is_project_id, project_slug, watched_from,
};
use brulion_app_shell::{
    AgentMessageRole, AgentMode, AgentThread, AgentThreadState, AgentsListResult, ShellEvent,
};
use brulion_chat::{Role as ChatRole, format_message, parse as parse_chat_markdown};
use brulion_gitcli::{is_safe_revision, is_valid_branch_name};
use brulion_ipc::protocol::control_error;
use brulion_qt::{base64, percent_encoded};
use brulion_qtjson::{
    JsonFormat, Object as QtObject, Value as QtValue, parse as parse_qt_json, to_json as qt_to_json,
};
use brulion_term::keys::encode_paste;
use brulion_term::{Event as TermEvent, Terminal};
use brulion_tr::tr;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tauri::{AppHandle, Emitter, Manager, Runtime};

use crate::acp_agents::{
    AcpActivityDto, AcpAgentInfoDto, AcpAgentsRuntime, AcpApprovalRequestDto,
    AcpLiveSessionSnapshot, AcpMessageDto, AcpPromptPicture, AcpSessionInfoDto,
    LocalAcpSessionStartSpec, build_no_redirect_http_client, bump_chat_live_revision,
    chat_live_revision,
};
use crate::acp_delivery::{Offer, Ticket};
use crate::ai::{AiChatMessageInput, AiStreamRuntime, AiStreamSendArgs, ai_send_message_stream};
use crate::asked_once::{AskedKey, AskedOnce};
use crate::backend::AppBackend;
use crate::code_mode::{CodeModeRuntime, CodeOkDto};
use crate::code_pty::{PtyKeyModifiersDto, PtyRowDto, encode_dom_key_input, snapshot_screen};
use crate::paths::{AiProviderKind, PersistedAcpDevice};
use crate::rpc::SHELL_EVENT;
use crate::send_failure::{Asked, SendFailure, host_words, no_target_text};

pub const EVENT_REMOTE_TERMINAL_OUTPUT: &str = "brulion://remote-terminal-output";

const ACP_PATH_PREFIX: &str = "AI/acp--";
const THREAD_PATH_PREFIX: &str = "AI/thread--";
const REMOTE_HTTP_MAX_BODY_BYTES: usize = MAX_REMOTE_PAGE_BYTES + 256 * 1024;
const DEFAULT_OVERVIEW_TIMEOUT_SECS: u64 = 6;
const DEFAULT_ACTION_TIMEOUT_SECS: u64 = 30;
/// A message with pictures (megabytes, over a phone's connection) is given this long.
const PICTURES_ACTION_TIMEOUT_SECS: u64 = 120;
/// The code of a refusal of a message's pictures (`chats/send`'s `bad_pictures`): what a remote
/// command's error starts with, so the interface says it in the user's language.
const BAD_PICTURES: &str = "bad_pictures";
const MAX_LONG_POLL_SECS: u32 = 20;
/// How often a conversation with an AI agent is looked at for messages its thread lacks.
const ACP_THREAD_MIRROR_POLL: Duration = Duration::from_millis(200);
/// How much longer to wait before trying again to write what could not be written
/// ([`AcpMirror::Pending`]): another notebook may stay open, or the app locked, for hours.
const ACP_THREAD_MIRROR_RETRY: Duration = Duration::from_secs(1);
/// The conversations with AI agents whose threads are remembered (the oldest forgotten first).
const MAX_ACP_THREAD_LINKS: usize = 256;
/// Persistent offline remote-threads cache bounds.
const REMOTE_CACHE_VERSION: u32 = 1;
const REMOTE_CACHE_MAX_HOSTS: usize = 50;
const REMOTE_CACHE_MAX_CHATS_PER_HOST: usize = 50;
const REMOTE_CACHE_MAX_TRANSCRIPT_BYTES: usize = 256 * 1024;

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

/// Returns `true` when `raw_ref` refers to saved thread `thread_id`, matching both raw IDs and
/// sanitized `AI/thread--<token>.md` paths (case-insensitive, diacritic-safe).
fn thread_id_matches_ref(thread_id: &str, raw_ref: &str) -> bool {
    let trimmed = raw_ref.trim();
    if trimmed.is_empty() {
        return false;
    }
    if thread_id == trimmed || saved_thread_path(thread_id).eq_ignore_ascii_case(trimmed) {
        return true;
    }
    if let Some(ChatTarget::SavedThread(target_id)) = parse_chat_target(trimmed) {
        return thread_id == target_id
            || sanitize_path_token(thread_id).eq_ignore_ascii_case(&target_id);
    }
    false
}

/// Returns `true` when `raw_ref` refers to live ACP session `session_id` OR its linked saved
/// thread `linked_tid` (accepting `AI/acp--<sid>.md`, `AI/thread--<tid>.md`, raw IDs, and
/// Polish diacritic thread IDs).
fn acp_session_matches_ref(session_id: &str, linked_tid: Option<&str>, raw_ref: &str) -> bool {
    let trimmed = raw_ref.trim();
    if trimmed.is_empty() {
        return false;
    }
    if session_id == trimmed || acp_session_path(session_id).eq_ignore_ascii_case(trimmed) {
        return true;
    }
    if let Some(ChatTarget::AcpSession(sid)) = parse_chat_target(trimmed)
        && (session_id == sid || sanitize_path_token(session_id).eq_ignore_ascii_case(&sid))
    {
        return true;
    }
    linked_tid.is_some_and(|tid| thread_id_matches_ref(tid, trimmed))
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
    read_saved_threads(app).unwrap_or_default()
}

/// The open notebook's threads; `None` when they cannot be read now (App Lock is engaged).
fn read_saved_threads<R: Runtime>(app: &AppHandle<R>) -> Option<Vec<AgentThread>> {
    let state = app.try_state::<Mutex<AppBackend>>()?;
    let mut backend = state.lock().unwrap_or_else(|e| e.into_inner());
    let val = backend.dispatch("agents.list", json!({})).ok()?;
    serde_json::from_value::<AgentsListResult>(val)
        .map(|r| r.threads)
        .ok()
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
    /// The notebook the thread is in: nothing is written, nor missed, while another one is open.
    vault: Option<String>,
    /// The session's messages the thread holds already (their ids).
    mirrored: HashSet<String>,
    /// The user's messages of the session, each with its id in the thread.
    user_messages: HashMap<String, String>,
    /// The session's failure is written into the thread.
    failure_noted: bool,
    /// A [`ensure_acp_thread_mirror`] thread follows the session.
    watched: bool,
    /// The session goes on: its follower does not end with what it saw before.
    watch_on: bool,
    /// The `notes_access` policy requested when this session was spawned/linked by the orchestrator.
    requested_notes_access: Option<bool>,
    /// The last ACP protocol session ID (`acp_session_id`) persisted onto the saved thread.
    mirrored_acp_session_id: Option<String>,
    /// Optional parent thread ID to wake once the current child turn finishes.
    wake_parent: Option<String>,
}

/// Managed state: the threads of the conversations with AI agents ([`AcpThreadLink`]).
#[derive(Default)]
pub(crate) struct AcpThreadLinks {
    links: Mutex<Vec<AcpThreadLink>>,
    /// Serializes [`mirror_acp_session`] so synchronous flushes and the background watcher never
    /// mirror the same message into a thread twice. Whoever changes `owed` holds it, too.
    mirror_lock: Mutex<()>,
    owed: Mutex<Vec<OwedTurn>>,
    /// A [`follow_owed`] thread waits for the notebooks of `owed`.
    owed_followed: AtomicBool,
}

/// What a thread is still to be told ([`record_turn`]) about a session that may be gone by then: its
/// notebook is not open now, or the app is locked. Kept in memory alone, as nothing of such a
/// notebook may be written elsewhere.
#[derive(Debug, Clone)]
struct OwedTurn {
    vault: Option<String>,
    thread_id: String,
    session_id: String,
    /// The message of the session it is ([`AcpMessageDto::id`]).
    message_id: Option<String>,
    params: Value,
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

/// Returns the orchestrator-requested `notes_access` policy recorded on a session link, if any.
fn linked_requested_notes_access<R: Runtime>(app: &AppHandle<R>, session_id: &str) -> Option<bool> {
    let links = app.try_state::<AcpThreadLinks>()?;
    let guard = links.links.lock().unwrap_or_else(|e| e.into_inner());
    guard
        .iter()
        .rev()
        .find(|l| l.session_id == session_id)
        .and_then(|l| l.requested_notes_access)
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

#[cfg(test)]
pub(crate) fn register_test_acp_link<R: Runtime>(
    app: &AppHandle<R>,
    session_id: &str,
    thread_id: &str,
) {
    register_acp_thread_link_with_notes(app, session_id, thread_id, HashSet::new(), None);
}

fn register_acp_thread_link_with_notes<R: Runtime>(
    app: &AppHandle<R>,
    session_id: &str,
    thread_id: &str,
    initial_mirrored: HashSet<String>,
    requested_notes_access: Option<bool>,
) {
    let vault = read_active_vault_path_from_backend(app);
    let links = acp_thread_links(app);
    let mut guard = links.links.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(existing) = guard
        .iter_mut()
        .rev()
        .find(|l| l.session_id == session_id && l.thread_id == thread_id)
    {
        existing.mirrored.extend(initial_mirrored);
        existing.failure_noted = false;
        if requested_notes_access.is_some() {
            existing.requested_notes_access = requested_notes_access;
        }
        return;
    }
    if guard.len() >= MAX_ACP_THREAD_LINKS {
        let excess = guard.len() + 1 - MAX_ACP_THREAD_LINKS;
        guard.drain(..excess);
    }
    guard.push(AcpThreadLink {
        session_id: session_id.to_owned(),
        thread_id: thread_id.to_owned(),
        vault,
        mirrored: initial_mirrored,
        user_messages: HashMap::new(),
        failure_noted: false,
        watched: false,
        watch_on: false,
        requested_notes_access,
        mirrored_acp_session_id: None,
        wake_parent: None,
    });
}

fn set_acp_link_wake_parent<R: Runtime>(app: &AppHandle<R>, session_id: &str, parent_tid: &str) {
    let trimmed = parent_tid.trim();
    if trimmed.is_empty() {
        return;
    }
    let links = acp_thread_links(app);
    let mut guard = links.links.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(link) = guard.iter_mut().rev().find(|l| l.session_id == session_id) {
        link.wake_parent = Some(trimmed.to_owned());
    }
}

fn unregister_acp_thread_link<R: Runtime>(app: &AppHandle<R>, session_id: &str) {
    if let Some(links) = app.try_state::<AcpThreadLinks>() {
        let mut guard = links.links.lock().unwrap_or_else(|e| e.into_inner());
        guard.retain(|l| l.session_id != session_id);
    }
}

/// Canonical stable remote chat path for a live ACP session: returns `AI/thread--<tid>.md` when
/// linked to a saved `AgentThread` so remote path identity never flip-flops across session stops
/// or restarts, falling back to `AI/acp--<sid>.md` for standalone unlinked sessions.
fn canonical_acp_path<R: Runtime>(app: &AppHandle<R>, session_id: &str) -> String {
    linked_thread_id(app, session_id)
        .map(|tid| saved_thread_path(&tid))
        .unwrap_or_else(|| acp_session_path(session_id))
}

/// Returns the set of live ACP message IDs already mirrored into the linked saved thread for
/// `session_id`.
fn linked_mirrored_ids<R: Runtime>(app: &AppHandle<R>, session_id: &str) -> HashSet<String> {
    let Some(links) = app.try_state::<AcpThreadLinks>() else {
        return HashSet::new();
    };
    let guard = links.links.lock().unwrap_or_else(|e| e.into_inner());
    guard
        .iter()
        .rev()
        .find(|l| l.session_id == session_id)
        .map(|l| l.mirrored.clone())
        .unwrap_or_default()
}

/// Stops any live ACP session(s) linked to a deleted thread, removes their `AcpThreadLink`
/// entries, cancels any built-in AI turn for that thread, and bumps the live revision.
pub(crate) fn stop_acp_sessions_for_deleted_thread<R: Runtime>(
    app: &AppHandle<R>,
    thread_id: &str,
) {
    let trimmed = thread_id.trim();
    if trimmed.is_empty() {
        return;
    }
    let session_ids: Vec<String> = if let Some(links) = app.try_state::<AcpThreadLinks>() {
        let mut guard = links.links.lock().unwrap_or_else(|e| e.into_inner());
        let matched: Vec<String> = guard
            .iter()
            .filter(|l| l.thread_id == trimmed || thread_id_matches_ref(&l.thread_id, trimmed))
            .map(|l| l.session_id.clone())
            .collect();
        guard.retain(|l| !(l.thread_id == trimmed || thread_id_matches_ref(&l.thread_id, trimmed)));
        matched
    } else {
        Vec::new()
    };
    if let Some(acp) = app.try_state::<AcpAgentsRuntime>() {
        for sid in session_ids {
            let _ = acp.stop_session_sync(&sid);
        }
    }
    if let Some(ai_rt) = app.try_state::<AiStreamRuntime>() {
        let _ = ai_rt.cancel_by_thread(trimmed);
    }
    bump_chat_live_revision();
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

/// Resolves any chat reference (`AI/thread--<id>.md`, `AI/acp--<sid>.md`, `<id>`, or `<sid>`)
/// to its persisted [`AgentThread`], if present (diacritic-safe).
fn resolve_saved_thread_for_chat_ref<R: Runtime>(
    app: &AppHandle<R>,
    raw_ref: &str,
) -> Option<AgentThread> {
    let trimmed = raw_ref.trim();
    if trimmed.is_empty() {
        return None;
    }
    let linked_from_acp = match parse_chat_target(trimmed) {
        Some(ChatTarget::AcpSession(sid)) => linked_thread_id(app, &sid),
        _ => None,
    };
    load_saved_threads(app).into_iter().find(|t| {
        if let Some(ref tid) = linked_from_acp
            && &t.id == tid
        {
            return true;
        }
        thread_id_matches_ref(&t.id, trimmed)
    })
}

/// Resolves an optional `page` reference supplied to `chatStart` into `(path, context_block)`.
fn resolve_chat_page_context<R: Runtime>(
    app: &AppHandle<R>,
    raw_page: &str,
) -> Result<(String, String), (String, String)> {
    let trimmed = raw_page.trim();
    let (resolved_path, resolved_title) = {
        let Some(state) = app.try_state::<Mutex<AppBackend>>() else {
            return Err((
                control_error::NOT_READY.to_owned(),
                "Backend state is not initialized".to_owned(),
            ));
        };
        let mut backend = state.lock().unwrap_or_else(|e| e.into_inner());
        let resolved = backend
            .resolve_open_ref(trimmed, None, None, None)
            .map_err(|err| {
                let code = match err.code.as_str() {
                    "not_found" => control_error::NOT_FOUND,
                    "invalid_params" => control_error::BAD_PARAMS,
                    "vault_not_open" => control_error::NOT_READY,
                    _ => control_error::FAILED,
                };
                (code.to_owned(), err.message)
            })?;
        (resolved.path, resolved.title)
    };
    let page_val = dispatch_backend_json(app, "page.read", json!({ "pageId": resolved_path })).ok();
    let title = page_val
        .as_ref()
        .and_then(|v| v.get("title").and_then(Value::as_str))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&resolved_title);
    let is_locked_encrypted = page_val.as_ref().is_some_and(|v| {
        v.get("encrypted").and_then(Value::as_bool) == Some(true)
            && v.get("unlocked").and_then(Value::as_bool) != Some(true)
    });
    let excerpt = if is_locked_encrypted {
        String::new()
    } else {
        page_val
            .as_ref()
            .and_then(|v| v.get("content").and_then(Value::as_str))
            .map(|c| truncate_chars_utf8(c.trim(), 4000))
            .unwrap_or_default()
    };
    let context = if excerpt.is_empty() {
        format!("[Attached notebook page: \"{title}\" ({resolved_path})]")
    } else {
        format!("[Attached notebook page: \"{title}\" ({resolved_path})]\n{excerpt}")
    };
    Ok((resolved_path, context))
}

/// Wakes a parent conversation once a child sub-conversation finishes or fails.
fn wake_parent_conversation<R: Runtime>(app: &AppHandle<R>, parent_tid: &str, summary: &str) {
    let parent_path = saved_thread_path(parent_tid);
    let is_busy_acp = resolve_live_acp_session_for_chat_ref(app, &parent_path).is_some_and(|s| {
        matches!(
            s.status.as_str(),
            "working" | "starting" | "waiting_approval"
        )
    });
    let is_busy_ai = app
        .try_state::<AiStreamRuntime>()
        .is_some_and(|rt| rt.is_thread_running(parent_tid));
    let mode = if is_busy_acp || is_busy_ai {
        "queue"
    } else {
        "now"
    };
    let _ = host_chat_send(
        app,
        &json!({
            "path": parent_path,
            "text": summary,
            "mode": mode,
        }),
    );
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
    let mut saved_thread_ids: HashSet<String> =
        saved_threads.iter().map(|t| t.id.clone()).collect();
    // A thread of a notebook that is not open now keeps its session: it is not a deleted one.
    let notebook = read_active_vault_path_from_backend(app);
    saved_thread_ids.extend(
        acp_thread_links(app)
            .links
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .filter(|l| l.vault != notebook)
            .map(|l| l.thread_id.clone()),
    );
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
    let trimmed = raw_ref.trim();
    if trimmed.is_empty() {
        return None;
    }
    let acp = app.try_state::<AcpAgentsRuntime>()?;
    let sessions = acp.all_sessions_live();
    if let Some(ChatTarget::AcpSession(sid)) = parse_chat_target(trimmed) {
        return sessions.into_iter().find(|s| {
            s.session_id == sid || sanitize_path_token(&s.session_id).eq_ignore_ascii_case(&sid)
        });
    }
    // Saved thread path or raw thread id (including Polish diacritics): find latest linked active
    // session whose linked thread matches `trimmed`.
    let links = snapshot_thread_links(app);
    for (tid, sid) in links.into_iter().rev() {
        if thread_id_matches_ref(&tid, trimmed)
            && let Some(found) = sessions
                .iter()
                .find(|s| s.session_id == sid && s.status != "stopped")
                .cloned()
        {
            return Some(found);
        }
    }
    None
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

/// What became of a turn for a thread that is there already ([`record_turn_in`]).
enum Recorded {
    Written(Value),
    /// The thread is not there any more: nothing makes it anew.
    Gone,
    /// Another notebook is open, or the app is locked. (A thread whose file cannot be written is
    /// `Written`: the shell has it in memory, and writes it with the next change.)
    NotNow,
}

/// As [`record_turn`], into the thread `threadId` of the notebook `vault` and no other: whether that
/// one is open, and has the thread, is asked in one go with the writing.
fn record_turn_in<R: Runtime>(app: &AppHandle<R>, vault: Option<&str>, params: Value) -> Recorded {
    let (recorded, events) = {
        let state = app.state::<Mutex<AppBackend>>();
        let mut backend = state.lock().unwrap_or_else(|e| e.into_inner());
        if backend.active_vault_path() != vault {
            return Recorded::NotNow;
        }
        let Ok(list) = backend.dispatch("agents.list", json!({})) else {
            return Recorded::NotNow;
        };
        let is_there = list["threads"]
            .as_array()
            .is_some_and(|threads| threads.iter().any(|t| t["id"] == params["threadId"]));
        if !is_there {
            return Recorded::Gone;
        }
        let Ok(recorded) = backend.dispatch("agents.recordTurn", params) else {
            return Recorded::NotNow;
        };
        (recorded, backend.drain_events())
    };
    for event in events {
        let _ = app.emit(SHELL_EVENT, event);
    }
    if let Some(thread) = recorded.get("thread") {
        notify_thread_changed(app, thread);
    }
    bump_chat_live_revision();
    Recorded::Written(recorded)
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

/// A whole message of a session as [`record_turn`] writes it; `None`: there is nothing in it.
fn message_turn(thread_id: &str, message: &AcpMessageDto) -> Option<Value> {
    if message.text.trim().is_empty() {
        return None;
    }
    Some(if message.role == "user" {
        json!({ "threadId": thread_id, "userMessage": message.text })
    } else {
        json!({
            "threadId": thread_id,
            "assistantMessage": message.text,
            "thinking": message.thoughts,
        })
    })
}

/// The id in its thread of the message of the user that was just `recorded`.
fn recorded_message_id(recorded: &Value) -> Option<String> {
    let messages = recorded["thread"]["messages"].as_array()?;
    messages.last()?["id"].as_str().map(str::to_owned)
}

/// What a thread says in place of an answer that failed: the words the window writes there too.
fn failed_ai_reply_text(reason: &str) -> String {
    tr!(
        "brulion::remote_threads",
        "AI provider error: %1",
        reason.to_owned()
    )
}

/// What is left to do for an ACP session after [`mirror_acp_session`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AcpMirror {
    /// All it said is in its thread; it may say more.
    UpToDate,
    /// Something could not be written now — another notebook is open, or the app is locked.
    Pending,
    /// Nothing: no thread is kept for it (any more), or it has ended.
    Ended,
}

/// Writes what the ACP session `session_id` said since the last time into its thread.
fn mirror_acp_session<R: Runtime>(app: &AppHandle<R>, session_id: &str) -> AcpMirror {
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
        return AcpMirror::Ended;
    };
    let Some((session, live_acp_session_id)) =
        app.try_state::<AcpAgentsRuntime>().and_then(|acp| {
            let snap = acp.session_live_by_id(session_id)?;
            let acp_sid = acp.session_acp_session_id(session_id);
            Some((snap, acp_sid))
        })
    else {
        return AcpMirror::Ended;
    };
    let pending = messages_to_mirror(&session, &link.mirrored);
    let failure = session
        .error
        .as_deref()
        .map(str::trim)
        .filter(|e| !e.is_empty() && session.status == "error" && !link.failure_noted);
    let needs_acp_sid_sync = live_acp_session_id.is_some()
        && link.mirrored_acp_session_id.as_deref() != live_acp_session_id.as_deref();
    if !pending.is_empty() || failure.is_some() || needs_acp_sid_sync {
        if link.vault != read_active_vault_path_from_backend(app) {
            return AcpMirror::Pending;
        }
        let Some(saved_threads) = read_saved_threads(app) else {
            return AcpMirror::Pending;
        };
        // A thread deleted in the app stays deleted: `agents.recordTurn` would make it anew.
        let Some(saved_thread) = saved_threads.iter().find(|t| t.id == link.thread_id) else {
            links
                .links
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .retain(|l| l.session_id != session_id);
            return AcpMirror::Ended;
        };
        // (What the thread is owed was said before this.)
        write_owed(app, &links);
        if links.owes(&link) {
            return AcpMirror::Pending;
        }
        if needs_acp_sid_sync
            && let Some(ref real_acp_sid) = live_acp_session_id
            && saved_thread.acp_session_id.as_deref() != Some(real_acp_sid.as_str())
            && !matches!(
                record_turn_in(
                    app,
                    link.vault.as_deref(),
                    json!({
                        "threadId": link.thread_id,
                        "acpSessionId": real_acp_sid,
                    }),
                ),
                Recorded::Written(_)
            )
        {
            return AcpMirror::Pending;
        }
        if needs_acp_sid_sync {
            let mut guard = links.links.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(l) = guard.iter_mut().rev().find(|l| l.session_id == session_id) {
                l.mirrored_acp_session_id = live_acp_session_id.clone();
            }
        }
    }
    for message in pending {
        if let Some(params) = message_turn(&link.thread_id, message) {
            let vault = link.vault.as_deref();
            let Recorded::Written(recorded) = record_turn_in(app, vault, params) else {
                return AcpMirror::Pending;
            };
            if message.role == "user"
                && let Some(id) = recorded_message_id(&recorded)
            {
                let mut guard = links.links.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(l) = guard.iter_mut().rev().find(|l| l.session_id == session_id) {
                    l.user_messages.insert(message.id.clone(), id);
                }
            }
        }
        let mut guard = links.links.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(l) = guard.iter_mut().rev().find(|l| l.session_id == session_id) {
            l.mirrored.insert(message.id.clone());
        }
    }
    if let Some(failure) = failure {
        let params = json!({
            "threadId": link.thread_id,
            "assistantMessage": failed_ai_reply_text(failure),
        });
        let recorded = record_turn_in(app, link.vault.as_deref(), params);
        if !matches!(recorded, Recorded::Written(_)) {
            return AcpMirror::Pending;
        }
        let mut guard = links.links.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(l) = guard.iter_mut().rev().find(|l| l.session_id == session_id) {
            l.failure_noted = true;
        }
    }
    let turn_finished = matches!(session.status.as_str(), "ready" | "error" | "stopped")
        && !session
            .messages
            .iter()
            .any(|m| m.role == "assistant" && m.status.as_deref() == Some("streaming"))
        && (session.status == "error" || session.messages.iter().any(|m| m.role == "assistant"));
    let wake_target = if turn_finished {
        let mut guard = links.links.lock().unwrap_or_else(|e| e.into_inner());
        guard
            .iter_mut()
            .rev()
            .find(|l| l.session_id == session_id)
            .and_then(|l| l.wake_parent.take())
    } else {
        None
    };
    // Release `mirror_lock` before waking the parent, since `wake_parent_conversation` may mirror
    // the parent's own ACP session and re-acquire `mirror_lock`.
    drop(_mirror_guard);
    if let Some(parent_tid) = wake_target {
        let child_path = canonical_acp_path(app, session_id);
        let summary = if session.status == "error" {
            let err = session
                .error
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("failed");
            format!("[Sub-conversation {child_path} failed]: {err}")
        } else {
            let reply = session
                .messages
                .iter()
                .rev()
                .find(|m| m.role == "assistant" && m.status.as_deref() != Some("streaming"))
                .map(|m| first_line_trimmed(&m.text, 240))
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "(done)".to_owned());
            format!("[Sub-conversation {child_path} finished]: {reply}")
        };
        wake_parent_conversation(app, &parent_tid, &summary);
    }
    // A stopped agent says nothing more; one that failed may be written to again
    // ([`host_chat_send`] then follows it anew).
    if matches!(session.status.as_str(), "stopped" | "error") {
        AcpMirror::Ended
    } else {
        AcpMirror::UpToDate
    }
}

/// Writes the last words of an ACP session whose agent is gone, or is about to go, into its thread,
/// with the messages that waited for it: its follower would look for them too late. A thread that
/// cannot be written to now gets them once it can.
pub(crate) fn keep_ended_acp_session<R: Runtime>(app: &AppHandle<R>, session_id: &str) {
    if let Some(acp) = app.try_state::<AcpAgentsRuntime>() {
        acp.end_conversation(session_id);
    }
    mirror_or_owe(app, session_id);
}

/// Writes what the session said into its thread, or keeps it for the thread: the session is about to
/// forget it.
fn mirror_or_owe<R: Runtime>(app: &AppHandle<R>, session_id: &str) {
    if mirror_acp_session(app, session_id) == AcpMirror::Pending {
        let links = acp_thread_links(app);
        let _mirror_guard = links.mirror_lock.lock().unwrap_or_else(|e| e.into_inner());
        owe_the_rest(app, &links, session_id);
        follow_owed(app);
    }
}

impl AcpThreadLinks {
    /// (A copy of a notebook has threads of the same ids.)
    fn owes(&self, link: &AcpThreadLink) -> bool {
        let owed = self.owed.lock().unwrap_or_else(|e| e.into_inner());
        owed.iter()
            .any(|turn| turn.thread_id == link.thread_id && turn.vault == link.vault)
    }
}

/// All that the thread of the session `session_id` lacks of it is owed to the thread, and is the
/// session's to tell no more. (The caller holds `mirror_lock`.)
fn owe_the_rest<R: Runtime>(app: &AppHandle<R>, links: &AcpThreadLinks, session_id: &str) {
    let Some((session, acp_session_id)) = app.try_state::<AcpAgentsRuntime>().and_then(|acp| {
        let session = acp.session_live_by_id(session_id)?;
        Some((session, acp.session_acp_session_id(session_id)))
    }) else {
        return;
    };
    let mut guard = links.links.lock().unwrap_or_else(|e| e.into_inner());
    let Some(link) = guard.iter_mut().rev().find(|l| l.session_id == session_id) else {
        return;
    };
    let owed_turn = |message_id: Option<&str>, params: Value| OwedTurn {
        vault: link.vault.clone(),
        thread_id: link.thread_id.clone(),
        session_id: session_id.to_owned(),
        message_id: message_id.map(str::to_owned),
        params,
    };
    let mut turns = Vec::new();
    if acp_session_id.is_some() && link.mirrored_acp_session_id != acp_session_id {
        let params = json!({ "threadId": link.thread_id, "acpSessionId": acp_session_id });
        turns.push(owed_turn(None, params));
    }
    let rest = messages_to_mirror(&session, &link.mirrored);
    let rest_ids: Vec<String> = rest.iter().map(|m| m.id.clone()).collect();
    turns.extend(rest.into_iter().filter_map(|message| {
        let params = message_turn(&link.thread_id, message)?;
        Some(owed_turn(Some(&message.id), params))
    }));
    let failure = session.error.as_deref().map(str::trim);
    if let Some(failure) = failure
        && !failure.is_empty()
        && session.status == "error"
        && !link.failure_noted
    {
        let params = json!({
            "threadId": link.thread_id,
            "assistantMessage": failed_ai_reply_text(failure),
        });
        turns.push(owed_turn(None, params));
        link.failure_noted = true;
    }
    link.mirrored_acp_session_id = acp_session_id.or(link.mirrored_acp_session_id.take());
    link.mirrored.extend(rest_ids);
    let mut owed = links.owed.lock().unwrap_or_else(|e| e.into_inner());
    owed.extend(turns);
}

/// Writes what the threads of the open notebook are owed; true once nothing is owed any more. (The
/// caller holds `mirror_lock`.)
fn write_owed<R: Runtime>(app: &AppHandle<R>, links: &AcpThreadLinks) -> bool {
    let vault = read_active_vault_path_from_backend(app);
    let first = || {
        let owed = links.owed.lock().unwrap_or_else(|e| e.into_inner());
        let at = owed.iter().position(|turn| turn.vault == vault)?;
        Some((at, owed[at].clone()))
    };
    while let Some((at, turn)) = first() {
        let is_from_user = turn.params.get("userMessage").is_some();
        match record_turn_in(app, turn.vault.as_deref(), turn.params) {
            Recorded::NotNow => return false,
            Recorded::Gone => {}
            Recorded::Written(recorded) => {
                if is_from_user
                    && let Some(message_id) = turn.message_id
                    && let Some(id) = recorded_message_id(&recorded)
                {
                    let mut guard = links.links.lock().unwrap_or_else(|e| e.into_inner());
                    let of_session = |l: &&mut AcpThreadLink| l.session_id == turn.session_id;
                    if let Some(link) = guard.iter_mut().rev().find(of_session) {
                        link.user_messages.insert(message_id, id);
                    }
                }
            }
        }
        let mut owed = links.owed.lock().unwrap_or_else(|e| e.into_inner());
        owed.remove(at);
    }
    let owed = links.owed.lock().unwrap_or_else(|e| e.into_inner());
    owed.is_empty()
}

/// Waits, on a thread of its own, for the notebooks whose threads are owed something.
fn follow_owed<R: Runtime>(app: &AppHandle<R>) {
    if acp_thread_links(app)
        .owed_followed
        .swap(true, Ordering::SeqCst)
    {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(ACP_THREAD_MIRROR_RETRY);
            let links = acp_thread_links(&app);
            let _mirror_guard = links.mirror_lock.lock().unwrap_or_else(|e| e.into_inner());
            if write_owed(&app, &links) {
                // (Under the lock: what is owed next starts another one.)
                links.owed_followed.store(false, Ordering::SeqCst);
                return;
            }
        }
    });
}

/// The app quits: every linked session's unmirrored messages, partial replies, waiting prompts,
/// and previously owed turns are persisted into their own notebooks — even when another notebook
/// is currently open or App Lock is engaged — merging with external sync changes, leaving conflict
/// copies untouched, and never writing plaintext over encrypted files.
pub(crate) fn write_owed_on_exit<R: Runtime>(app: &AppHandle<R>) {
    let links = acp_thread_links(app);
    let _mirror_guard = links.mirror_lock.lock().unwrap_or_else(|e| e.into_inner());
    let session_ids: Vec<String> = {
        let guard = links.links.lock().unwrap_or_else(|e| e.into_inner());
        let mut seen = HashSet::new();
        guard
            .iter()
            .filter(|l| seen.insert(l.session_id.clone()))
            .map(|l| l.session_id.clone())
            .collect()
    };
    for session_id in session_ids {
        owe_the_rest(app, &links, &session_id);
    }
    if write_owed(app, &links) {
        return;
    }
    let remaining: Vec<OwedTurn> = {
        let mut owed = links.owed.lock().unwrap_or_else(|e| e.into_inner());
        std::mem::take(&mut *owed)
    };
    let mut vault_order: Vec<String> = Vec::new();
    let mut by_vault: HashMap<String, Vec<OwedTurn>> = HashMap::new();
    let mut unpersisted: Vec<OwedTurn> = Vec::new();
    for turn in remaining {
        match turn
            .vault
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
        {
            Some(vault_root) => {
                if !by_vault.contains_key(vault_root) {
                    vault_order.push(vault_root.to_owned());
                }
                by_vault
                    .entry(vault_root.to_owned())
                    .or_default()
                    .push(turn);
            }
            None => unpersisted.push(turn),
        }
    }
    let fs = brulion_vault::StdFs::new();
    let clock = crate::backend::SystemHostClock::new();
    let mut refused_count = 0usize;
    for vault_root in vault_order {
        let Some(turns) = by_vault.remove(&vault_root) else {
            continue;
        };
        let mut parsed: Vec<brulion_app_shell::AgentsRecordTurnParams> =
            Vec::with_capacity(turns.len());
        for turn in turns {
            match serde_json::from_value::<brulion_app_shell::AgentsRecordTurnParams>(
                turn.params.clone(),
            ) {
                Ok(params) => parsed.push(params),
                Err(_) => {
                    refused_count += 1;
                    unpersisted.push(turn);
                }
            }
        }
        if !parsed.is_empty() {
            let outcome = brulion_app_shell::AppShell::persist_owed_agent_turns(
                &fs,
                &clock,
                &vault_root,
                &parsed,
            );
            refused_count += outcome.refused;
            if outcome.refused > 0 {
                log::warn!(
                    "Skipped {} owed agent turn(s) on exit (encrypted thread or unavailable notebook)",
                    outcome.refused
                );
            }
        }
    }
    if !unpersisted.is_empty() {
        log::warn!(
            "Could not persist {} owed agent turn(s) on exit (missing notebook target or invalid payload)",
            unpersisted.len()
        );
        let mut owed = links.owed.lock().unwrap_or_else(|e| e.into_inner());
        owed.extend(unpersisted);
    } else if refused_count > 0 {
        log::warn!(
            "What agents said last could not all be saved on exit ({refused_count} turn(s) refused)"
        );
    }
}

/// The conversation so far in the thread of the ACP session `session_id`, for an agent that is
/// started anew and is asked `prompt`, which may stand in the thread already.
pub(crate) fn handoff_before_prompt<R: Runtime>(
    app: &AppHandle<R>,
    session_id: &str,
    prompt: &str,
) -> Option<String> {
    let thread_id = linked_thread_id(app, session_id)?;
    let mut thread = load_saved_threads(app)
        .into_iter()
        .find(|t| t.id == thread_id)?;
    if thread
        .messages
        .last()
        .is_some_and(|m| m.role == AgentMessageRole::User && m.text.trim() == prompt.trim())
    {
        thread.messages.pop();
    }
    build_handoff_context(&thread)
}

/// Takes a message that was not sent out of its thread, which it may not have reached. False: it
/// stays there, as its notebook is not open now, or the thread is gone.
pub(crate) fn take_message_out<R: Runtime>(app: &AppHandle<R>, offer: &Offer) -> bool {
    let links = acp_thread_links(app);
    let _mirror_guard = links.mirror_lock.lock().unwrap_or_else(|e| e.into_inner());
    let link = {
        let mut guard = links.links.lock().unwrap_or_else(|e| e.into_inner());
        let link = guard
            .iter_mut()
            .rev()
            .find(|l| l.session_id == offer.session_id);
        let Some(link) = link else {
            return false;
        };
        // (Not written into the thread yet: it never will be.)
        link.mirrored.insert(offer.message_id.clone());
        link.clone()
    };
    {
        let mut owed = links.owed.lock().unwrap_or_else(|e| e.into_inner());
        owed.retain(|turn| {
            turn.session_id != offer.session_id
                || turn.message_id.as_ref() != Some(&offer.message_id)
        });
    }
    let written = link.user_messages.get(&offer.message_id);
    let threads = (link.vault == read_active_vault_path_from_backend(app))
        .then(|| read_saved_threads(app))
        .flatten();
    let Some(threads) = threads else {
        return written.is_none();
    };
    threads.iter().any(|t| t.id == link.thread_id)
        && written.is_none_or(|id| {
            let params = json!({ "threadId": link.thread_id, "withdrawMessageId": id });
            let recorded = record_turn_in(app, link.vault.as_deref(), params);
            matches!(recorded, Recorded::Written(_))
        })
}

/// A message that no window took back stays in its thread, which says why it was not sent: at once,
/// or when it can be written to again.
pub(crate) fn tell_why_unsent<R: Runtime>(app: &AppHandle<R>, offer: &Offer) {
    // (The message goes before the reason.)
    let mirrored = mirror_acp_session(app, &offer.session_id);
    let links = acp_thread_links(app);
    let _mirror_guard = links.mirror_lock.lock().unwrap_or_else(|e| e.into_inner());
    let link = {
        let guard = links.links.lock().unwrap_or_else(|e| e.into_inner());
        guard
            .iter()
            .rev()
            .find(|l| l.session_id == offer.session_id)
            .cloned()
    };
    let Some(link) = link else { return };
    let reason = failed_ai_reply_text(&offer.reason);
    let params = json!({ "threadId": link.thread_id, "assistantMessage": reason });
    if mirrored != AcpMirror::Pending
        && link.vault == read_active_vault_path_from_backend(app)
        && !links.owes(&link)
        && let Some(threads) = read_saved_threads(app)
    {
        let Some(thread) = threads.iter().find(|t| t.id == link.thread_id) else {
            return;
        };
        // (Several messages went unsent for one reason.)
        let is_told = thread
            .messages
            .last()
            .is_some_and(|m| m.role == AgentMessageRole::Assistant && m.text == reason);
        if is_told
            || !matches!(
                record_turn_in(app, link.vault.as_deref(), params.clone()),
                Recorded::NotNow
            )
        {
            return;
        }
    }
    owe_the_rest(app, &links, &offer.session_id);
    {
        let mut owed = links.owed.lock().unwrap_or_else(|e| e.into_inner());
        let is_its = |t: &&OwedTurn| t.thread_id == link.thread_id && t.vault == link.vault;
        let last = owed.iter().rev().find(is_its);
        if last.is_none_or(|turn| turn.params != params) {
            owed.push(OwedTurn {
                vault: link.vault,
                thread_id: link.thread_id,
                session_id: offer.session_id.clone(),
                message_id: None,
                params,
            });
        }
    }
    follow_owed(app);
}

/// Lets the held line of the session go. A turn that failed before is told of already: the next one
/// may fail for a reason of its own, and is followed anew.
pub(crate) fn resume_acp_queue<R: Runtime>(
    app: &AppHandle<R>,
    session_id: &str,
) -> Result<bool, String> {
    // (The next turn wipes the reason why the one before failed.)
    mirror_or_owe(app, session_id);
    let is_resumed = app
        .state::<AcpAgentsRuntime>()
        .session_resume_queue(session_id)?;
    if is_resumed {
        reset_acp_link_failure(app, session_id);
        ensure_acp_thread_mirror(app, session_id);
    }
    Ok(is_resumed)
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
            link.watch_on = true;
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
                match mirror_acp_session(&app, &session_id) {
                    AcpMirror::UpToDate => seen = Some(revision),
                    AcpMirror::Pending => std::thread::sleep(ACP_THREAD_MIRROR_RETRY),
                    AcpMirror::Ended => {
                        let links = acp_thread_links(&app);
                        let mut guard = links.links.lock().unwrap_or_else(|e| e.into_inner());
                        let link = guard.iter_mut().rev().find(|l| l.session_id == session_id);
                        let Some(link) = link else { return };
                        if !std::mem::take(&mut link.watch_on) {
                            link.watched = false;
                            return;
                        }
                    }
                }
            }
            std::thread::sleep(ACP_THREAD_MIRROR_POLL);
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

fn unmirrored_completed_acp_messages<'a>(
    session: &'a AcpLiveSessionSnapshot,
    mirrored_ids: &HashSet<String>,
) -> Vec<&'a AcpMessageDto> {
    session
        .messages
        .iter()
        .filter(|m| {
            m.status.as_deref() != Some("streaming")
                && !m.text.trim().is_empty()
                && !mirrored_ids.contains(&m.id)
        })
        .collect()
}

fn count_merged_completed_messages(
    session: &AcpLiveSessionSnapshot,
    linked_thread: Option<&AgentThread>,
    mirrored_ids: &HashSet<String>,
) -> usize {
    if let Some(thread) = linked_thread {
        thread.messages.len() + unmirrored_completed_acp_messages(session, mirrored_ids).len()
    } else {
        session
            .messages
            .iter()
            .filter(|m| m.status.as_deref() != Some("streaming"))
            .count()
    }
}

fn build_acp_remote_chat(
    session: &AcpLiveSessionSnapshot,
    canonical_path: String,
    linked_thread: Option<&AgentThread>,
    mirrored_ids: &HashSet<String>,
) -> RemoteChat {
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
            .or_else(|| linked_thread.map(|t| t.updated_at_ms).filter(|&ms| ms > 0))
            .map(iso_ms)
            .unwrap_or_default()
    } else {
        String::new()
    };
    let completed_msgs = count_merged_completed_messages(session, linked_thread, mirrored_ids);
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
    let name = linked_thread
        .map(|t| t.title.trim())
        .filter(|t| !t.is_empty() && !t.eq_ignore_ascii_case("conversation"))
        .map(str::to_owned)
        .unwrap_or_else(|| acp_session_title(session));
    let worktree = if !session.project.is_empty() && !session.working_dir.is_empty() {
        session.working_dir.clone()
    } else {
        linked_thread
            .and_then(|t| t.worktree_path.clone())
            .unwrap_or_default()
    };
    let branch = if !session.branch.is_empty() {
        session.branch.clone()
    } else {
        linked_thread
            .and_then(|t| t.branch.clone())
            .unwrap_or_default()
    };

    RemoteChat {
        path: canonical_path,
        name,
        partner: format!("acp:{}", session.agent_id),
        partner_name: session.agent_name.clone(),
        state: state.to_owned(),
        status: acp_session_status_line(session),
        question,
        failure: session.error.clone().unwrap_or_default(),
        project: session.project.clone(),
        worktree,
        branch,
        messages: completed_msgs as i32,
        waiting: session.queued_prompts.len() as i32,
        held: session.queue_held && !session.queued_prompts.is_empty(),
        ended,
        changed,
    }
}

fn build_acp_remote_detail(
    session: &AcpLiveSessionSnapshot,
    canonical_path: String,
    linked_thread: Option<&AgentThread>,
    mirrored_ids: &HashSet<String>,
) -> RemoteChatDetail {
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

    let completed_msgs = count_merged_completed_messages(session, linked_thread, mirrored_ids);

    RemoteChatDetail {
        path: canonical_path,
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

fn saved_thread_partner(thread: &AgentThread) -> String {
    thread
        .acp_agent_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|aid| {
            if aid.starts_with("acp:") {
                aid.to_owned()
            } else {
                format!("acp:{aid}")
            }
        })
        .unwrap_or_default()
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
    let partner = saved_thread_partner(thread);
    RemoteChat {
        path: saved_thread_path(&thread.id),
        name: if thread.title.trim().is_empty() {
            "Conversation".to_owned()
        } else {
            thread.title.clone()
        },
        partner,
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
        worktree: thread.worktree_path.clone().unwrap_or_default(),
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
    let partner = saved_thread_partner(thread);
    if !partner.is_empty() {
        out.push_str(&format!("partner: {partner}\n"));
    }
    let proj = resolve_project_slug_for_thread(app, thread);
    if !proj.is_empty() {
        out.push_str(&format!("project: {proj}\n"));
    }
    if let Some(wt) = thread
        .worktree_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        out.push_str(&format!("worktree: \"{}\"\n", wt.replace('"', "")));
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

/// Formats a live ACP session linked to a persisted `AgentThread`, combining all persisted turns
/// from previous sessions with any un-mirrored completed turns from the live session snapshot
/// so prior history never vanishes after a session resume or desktop restart.
fn format_merged_acp_and_saved_markdown<R: Runtime>(
    app: &AppHandle<R>,
    session: &AcpLiveSessionSnapshot,
    thread: &AgentThread,
    mirrored_ids: &HashSet<String>,
) -> String {
    let mut out = String::from("---\ntasks: ignore\n");
    let partner = if !session.agent_id.trim().is_empty() {
        format!("acp:{}", session.agent_id.trim())
    } else {
        saved_thread_partner(thread)
    };
    if !partner.is_empty() {
        out.push_str(&format!("partner: {partner}\n"));
    }
    let proj = if !session.project.trim().is_empty() {
        session.project.trim().to_owned()
    } else {
        resolve_project_slug_for_thread(app, thread)
    };
    if !proj.is_empty() {
        out.push_str(&format!("project: {proj}\n"));
    }
    let wt = if !session.project.trim().is_empty() && !session.working_dir.trim().is_empty() {
        session.working_dir.trim().to_owned()
    } else {
        thread
            .worktree_path
            .as_deref()
            .map(str::trim)
            .unwrap_or_default()
            .to_owned()
    };
    if !wt.is_empty() {
        out.push_str(&format!("worktree: \"{}\"\n", wt.replace('"', "")));
    }
    let branch = if !session.branch.trim().is_empty() {
        session.branch.trim().to_owned()
    } else {
        thread
            .branch
            .as_deref()
            .map(str::trim)
            .unwrap_or_default()
            .to_owned()
    };
    if !branch.is_empty() {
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
    for msg in unmirrored_completed_acp_messages(session, mirrored_ids) {
        let role = if msg.role == "user" {
            ChatRole::User
        } else {
            ChatRole::Assistant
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
    let saved_by_id: HashMap<&str, &AgentThread> =
        saved_threads.iter().map(|t| (t.id.as_str(), t)).collect();

    let mut chats: Vec<RemoteChat> = Vec::new();
    let mut detail: Option<RemoteChatDetail> = None;
    let watch_raw = watch_path.map(str::trim).filter(|s| !s.is_empty());
    // A conversation with an AI agent that has a thread of its own ([`AcpThreadLink`]) is listed
    // once under its stable canonical path (`AI/thread--<tid>.md`) while live and after stopping.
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
        let linked_tid = linked_thread_id(app, &session.session_id);
        let linked_thread = linked_tid
            .as_deref()
            .and_then(|tid| saved_by_id.get(tid).copied());
        let canonical_path = linked_thread
            .map(|t| saved_thread_path(&t.id))
            .or_else(|| linked_tid.as_deref().map(saved_thread_path))
            .unwrap_or_else(|| acp_session_path(&session.session_id));
        let mirrored_ids = linked_mirrored_ids(app, &session.session_id);
        chats.push(build_acp_remote_chat(
            session,
            canonical_path.clone(),
            linked_thread,
            &mirrored_ids,
        ));
        if let Some(raw_watch) = watch_raw {
            let matches_watch =
                acp_session_matches_ref(&session.session_id, linked_tid.as_deref(), raw_watch)
                    || canonical_path.eq_ignore_ascii_case(raw_watch);
            if matches_watch {
                detail = Some(build_acp_remote_detail(
                    session,
                    canonical_path,
                    linked_thread,
                    &mirrored_ids,
                ));
            }
        }
    }

    for thread in &saved_threads {
        let stream = live_ai.iter().find(|s| s.thread_id == thread.id);
        let (queued, held) = ai_streams_rt
            .as_deref()
            .map(|rt| rt.thread_queue_snapshot(&thread.id))
            .unwrap_or_default();
        let has_live_acp = linked
            .get(&thread.id)
            .is_some_and(|sid| listed_sessions.contains(sid.as_str()));
        if !has_live_acp {
            chats.push(build_saved_thread_remote_chat(
                app, thread, stream, &queued, held,
            ));
            if detail.is_none()
                && watch_raw.is_some_and(|raw_watch| thread_id_matches_ref(&thread.id, raw_watch))
            {
                detail = Some(build_saved_thread_remote_detail(
                    thread, stream, &queued, held,
                ));
            }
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
/// messages, parent?, notesAccess?, envMode?, …}`; `limit` of them at most; optional `parent`
/// filters to sub-conversations of that parent), and their number, `total`.
pub(crate) fn host_chat_list<R: Runtime>(
    app: &AppHandle<R>,
    params: &Value,
) -> Result<Value, (String, String)> {
    let mut listed = dispatch_backend_json(app, "agents.list", json!({}))?;
    let saved_threads = load_saved_threads(app);

    let parent_filter_tid = params
        .get("parent")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|raw_parent| {
            resolve_saved_thread_for_chat_ref(app, raw_parent)
                .map(|t| t.id)
                .unwrap_or_else(|| match parse_chat_target(raw_parent) {
                    Some(ChatTarget::SavedThread(tid)) => tid,
                    Some(ChatTarget::AcpSession(sid)) => linked_thread_id(app, &sid).unwrap_or(sid),
                    None => raw_parent.to_owned(),
                })
        });

    let mut conversations: Vec<Value> = host_chat_live(app, None)
        .get("chats")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|mut conv| {
            let conv_path = conv
                .get("path")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            let thread = saved_threads
                .iter()
                .find(|t| thread_id_matches_ref(&t.id, &conv_path))
                .or_else(|| {
                    if let Some(ChatTarget::AcpSession(sid)) = parse_chat_target(&conv_path)
                        && let Some(tid) = linked_thread_id(app, &sid)
                    {
                        saved_threads.iter().find(|t| t.id == tid)
                    } else {
                        None
                    }
                });

            if let Some(ref want_parent) = parent_filter_tid {
                let matches_parent = thread
                    .and_then(|t| t.parent_thread_id.as_deref())
                    .is_some_and(|pid| pid == want_parent);
                if !matches_parent {
                    return None;
                }
            }

            if let Some(t) = thread
                && let Some(obj) = conv.as_object_mut()
            {
                if let Some(ref pid) = t.parent_thread_id {
                    obj.insert("parent".to_owned(), Value::String(saved_thread_path(pid)));
                    obj.insert("parentThreadId".to_owned(), Value::String(pid.clone()));
                }
                if let Some(na) = t.notes_access {
                    obj.insert("notesAccess".to_owned(), Value::Bool(na));
                }
                if let Some(ref em) = t.env_mode {
                    obj.insert("envMode".to_owned(), Value::String(em.clone()));
                }
            }
            Some(conv)
        })
        .collect();

    if let Some(ref want_parent) = parent_filter_tid
        && let Some(threads_arr) = listed.get_mut("threads").and_then(Value::as_array_mut)
    {
        threads_arr.retain(|t| {
            t.get("parentThreadId")
                .and_then(Value::as_str)
                .is_some_and(|pid| pid == want_parent)
        });
    }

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
        let canonical = canonical_acp_path(app, &session.session_id);
        let mirrored_ids = linked_mirrored_ids(app, &session.session_id);
        let mut outcome = json!({
            "path": canonical,
            "state": state,
            "answer": answer,
        });
        if state == "failed" {
            outcome["failure"] = json!(session.error.clone().unwrap_or_default());
        }
        let question = build_acp_remote_detail(&session, canonical, None, &mirrored_ids).question;
        if !question.is_empty() {
            outcome["question"] = json!({ "text": question.text, "options": question.options });
        }
        return Ok(Some(outcome));
    }

    let Some(thread) = resolve_saved_thread_for_chat_ref(app, raw) else {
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
/// and saved `AgentThread`s, merging persisted turns with live un-mirrored ACP turns on resume.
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

    if let Some(live_session) = resolve_live_acp_session_for_chat_ref(app, raw) {
        let _ = mirror_acp_session(app, &live_session.session_id);
        let session = app
            .try_state::<AcpAgentsRuntime>()
            .and_then(|acp| acp.session_live_by_id(&live_session.session_id))
            .unwrap_or(live_session);
        let linked_tid = linked_thread_id(app, &session.session_id);
        let linked_thread = linked_tid
            .as_deref()
            .and_then(|tid| load_saved_threads(app).into_iter().find(|t| t.id == tid));
        let mirrored_ids = linked_mirrored_ids(app, &session.session_id);

        if let Some(thread) = linked_thread {
            let text = format_merged_acp_and_saved_markdown(app, &session, &thread, &mirrored_ids);
            let path = saved_thread_path(&thread.id);
            let mut messages_json: Vec<Value> = thread
                .messages
                .iter()
                .filter_map(|m| serde_json::to_value(m).ok())
                .collect();
            for m in unmirrored_completed_acp_messages(&session, &mirrored_ids) {
                messages_json.push(json!({
                    "id": m.id,
                    "role": m.role,
                    "text": m.text,
                    "thoughts": m.thoughts,
                    "status": m.status,
                    "timestampMs": m.timestamp_ms,
                }));
            }
            return Ok(json!({
                "path": path,
                "text": text,
                "thread": thread,
                "messages": messages_json,
            }));
        }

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

    if let Some(thread) = resolve_saved_thread_for_chat_ref(app, raw) {
        if let Some(sid) = linked_session_id_for_thread(app, &thread.id) {
            let _ = mirror_acp_session(app, &sid);
            if let Some(refreshed) = load_saved_threads(app)
                .into_iter()
                .find(|t| t.id == thread.id)
            {
                let text = format_saved_thread_markdown(app, &refreshed);
                return Ok(json!({
                    "path": saved_thread_path(&refreshed.id),
                    "text": text,
                    "thread": refreshed,
                    "messages": refreshed.messages,
                }));
            }
        }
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
    wake_parent: Option<String>,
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

        let wake_summary = match result {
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
                let summary = if final_dto.ok {
                    format!(
                        "[Sub-conversation {} finished]: {}",
                        saved_thread_path(&thread_id),
                        first_line_trimmed(&assistant_text, 240)
                    )
                } else {
                    format!(
                        "[Sub-conversation {} failed]: {}",
                        saved_thread_path(&thread_id),
                        first_line_trimmed(&assistant_text, 240)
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
                summary
            }
            Err(err) => {
                let _ = record_turn(
                    &app,
                    json!({
                        "threadId": thread_id,
                        "assistantMessage": format!("AI error: {err}"),
                    }),
                );
                format!(
                    "[Sub-conversation {} failed]: {}",
                    saved_thread_path(&thread_id),
                    first_line_trimmed(&err, 240)
                )
            }
        };
        bump_chat_live_revision();

        if let Some(parent_tid) = wake_parent {
            wake_parent_conversation(&app, &parent_tid, &wake_summary);
        }

        if let Some(ai_rt) = app.try_state::<AiStreamRuntime>() {
            if failed_or_cancelled {
                ai_rt.hold_thread_queue(&thread_id);
            } else if let Some(next_prompt) = ai_rt.peek_next_queued(&thread_id, false) {
                if start_builtin_ai_followup(
                    &app,
                    &thread_id,
                    &next_prompt,
                    Some(&mode),
                    model_override.as_deref(),
                    None,
                )
                .is_ok()
                {
                    ai_rt.consume_front_queued(&thread_id, &next_prompt);
                } else {
                    ai_rt.hold_thread_queue(&thread_id);
                }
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
    wake_parent: Option<String>,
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
        wake_parent,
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

/// Runs `run` once for the `id` a device gave its message (`from`: that device): asked again, it
/// is answered as the first time, so a message whose answer was lost on the way arrives once.
/// Every way in comes through here: the control protocol (`acp serve`) and the publisher's inbox.
fn once_per_id<R: Runtime>(
    app: &AppHandle<R>,
    method: &'static str,
    params: &Value,
    run: impl FnOnce() -> Result<Value, (String, String)>,
) -> Result<Value, (String, String)> {
    let Some(id) = params.get("id").filter(|id| !id.is_null()) else {
        return run();
    };
    let Some(id) = id.as_str().filter(|id| is_message_id(id)) else {
        return Err((
            control_error::BAD_PARAMS.to_owned(),
            format!(
                "id is {MIN_MESSAGE_ID_CHARS} to {MAX_MESSAGE_ID_CHARS} letters, digits, \"-\" and \"_\""
            ),
        ));
    };
    let from = params
        .get("from")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if app.try_state::<AskedOnce>().is_none() {
        // (Another thread may have been first: then this one's is dropped.)
        app.manage(AskedOnce::default());
    }
    let key = AskedKey {
        method,
        from: from.to_owned(),
        id: id.to_owned(),
    };
    app.state::<AskedOnce>().run(key, run)
}

/// Handles IPC `chatStart`: starts either a live desktop ACP coding/notes session (standalone or
/// delegated from a `parent` thread) or a built-in AI conversation, returning
/// `{ path: "AI/...", thread, sessionId?, threadPath?, notesAccess?, envMode?, workingDir?, worktreePath?, branch?, parent?, page? }`.
/// With an `id`, once ([`once_per_id`]).
pub(crate) fn host_chat_start<R: Runtime>(
    app: &AppHandle<R>,
    params: &Value,
) -> Result<Value, (String, String)> {
    once_per_id(app, "chatStart", params, || start_chat(app, params))
}

fn start_chat<R: Runtime>(app: &AppHandle<R>, params: &Value) -> Result<Value, (String, String)> {
    let text = params
        .get("text")
        .or_else(|| params.get("message"))
        .or_else(|| params.get("prompt"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim()
        .to_owned();
    // (Said, not dropped: a conversation's pictures come with `chatSend`.)
    if !chat_pictures_of(params)?.is_empty() {
        return Err((
            BAD_PICTURES.to_owned(),
            "A conversation's first message takes no pictures: send them with the next one"
                .to_owned(),
        ));
    }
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
    let notes_access_opt = params.get("notesAccess").and_then(Value::as_bool);
    let env_mode = params
        .get("envMode")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_ascii_lowercase);
    if let Some(ref em) = env_mode
        && !matches!(em.as_str(), "local" | "worktree" | "scratch" | "same")
    {
        return Err((
            control_error::BAD_PARAMS.to_owned(),
            format!("envMode must be one of: local, worktree, scratch, same (got '{em}')"),
        ));
    }
    let wake = params.get("wake").and_then(Value::as_bool).unwrap_or(false);
    let page_context = match params
        .get("page")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(raw_page) => Some(resolve_chat_page_context(app, raw_page)?),
        None => None,
    };
    let parent_thread = match params
        .get("parent")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(raw_parent) => Some(
            resolve_saved_thread_for_chat_ref(app, raw_parent).ok_or_else(|| {
                (
                    control_error::NOT_FOUND.to_owned(),
                    format!("Parent conversation '{raw_parent}' not found"),
                )
            })?,
        ),
        None => None,
    };

    // Delegated child conversation (`parent` specified): delegate via the real ACP orchestrator
    // when an ACP partner is requested or inherited, otherwise create a linked sub-thread.
    if let Some(ref parent) = parent_thread {
        let effective_project = if !project.is_empty() {
            project.as_str()
        } else {
            parent.project.as_str()
        };
        let parent_has_acp = parent
            .acp_agent_id
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty())
            || linked_session_id_for_thread(app, &parent.id).is_some();
        let wants_acp_delegate = partner.starts_with("acp:")
            || (!partner.eq_ignore_ascii_case("assistant")
                && (parent_has_acp
                    || (!is_notes_project_label(effective_project)
                        && !effective_project.trim().is_empty())
                    || matches!(env_mode.as_deref(), Some("worktree" | "scratch")))
                && app
                    .try_state::<AcpAgentsRuntime>()
                    .is_some_and(|acp| !acp.discover_installed_agents().is_empty()));

        if wants_acp_delegate {
            let Some(acp) = app.try_state::<AcpAgentsRuntime>() else {
                return Err((
                    control_error::FAILED.to_owned(),
                    "ACP agent runtime is unavailable".to_owned(),
                ));
            };
            let explicit_agent = partner
                .strip_prefix("acp:")
                .map(str::trim)
                .filter(|s| !s.is_empty());
            let target_agent_id = if let Some(id) = explicit_agent {
                id.to_owned()
            } else {
                let discovered = acp.discover_local_agents_live();
                parent
                    .acp_agent_id
                    .as_deref()
                    .filter(|pid| {
                        discovered
                            .iter()
                            .any(|a| a.installed && a.id.eq_ignore_ascii_case(pid))
                    })
                    .map(str::to_owned)
                    .or_else(|| discovered.into_iter().find(|a| a.installed).map(|a| a.id))
                    .ok_or_else(|| {
                        (
                            control_error::FAILED.to_owned(),
                            "No installed ACP agent available on this computer".to_owned(),
                        )
                    })?
            };
            let delegated = acp_thread_delegate_blocking(
                app,
                &parent.id,
                None,
                &target_agent_id,
                &text,
                notes_access_opt,
                env_mode.as_deref(),
                (!branch.is_empty()).then_some(branch.as_str()),
                None,
                page_context.as_ref().map(|(_, ctx)| ctx.as_str()),
                wake.then_some(parent.id.as_str()),
                false,
            )
            .map_err(|msg| {
                let code = if msg.contains("not found") {
                    control_error::NOT_FOUND
                } else if msg.contains("must not be empty") {
                    control_error::BAD_PARAMS
                } else {
                    control_error::FAILED
                };
                (code.to_owned(), msg)
            })?;
            let child_tid = delegated.thread_id.clone().unwrap_or_default();
            let child_thread_val = load_saved_threads(app)
                .into_iter()
                .find(|t| t.id == child_tid)
                .and_then(|t| serde_json::to_value(t).ok())
                .unwrap_or(Value::Null);
            let child_notes_access = child_thread_val
                .get("notesAccess")
                .and_then(Value::as_bool)
                .or(delegated.notes_access);
            let child_path = if !child_tid.is_empty() {
                saved_thread_path(&child_tid)
            } else {
                delegated.path.unwrap_or_default()
            };
            let mut out = json!({
                "path": child_path,
                "sessionId": delegated.session_id,
                "thread": child_thread_val,
                "threadPath": saved_thread_path(&child_tid),
                "parent": saved_thread_path(&parent.id),
                "parentThreadId": parent.id,
                "notesAccess": child_notes_access,
                "envMode": delegated.env_mode,
                "workingDir": delegated.working_dir,
            });
            if let Some(wt) = delegated.worktree_path {
                out["worktreePath"] = Value::String(wt);
            }
            if let Some(br) = delegated.branch {
                out["branch"] = Value::String(br);
            }
            if let Some((ref page_path, _)) = page_context {
                out["page"] = Value::String(page_path.clone());
            }
            return Ok(out);
        }
    }

    let resolved_code_project =
        if !is_notes_project_label(&project) && !is_scratch_project_label(&project) {
            resolve_code_project(app, &project)
        } else {
            None
        };

    let wants_acp = partner.starts_with("acp:")
        || (!partner.eq_ignore_ascii_case("assistant")
            && (resolved_code_project.is_some()
                || matches!(env_mode.as_deref(), Some("worktree" | "scratch"))
                || is_scratch_project_label(&project))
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
        let requested_agent_id = partner.strip_prefix("acp:").unwrap_or("").trim();
        // An agent works in a folder: a project nobody registered is refused, never answered
        // in the notebook instead.
        if resolved_code_project.is_none()
            && !is_notes_project_label(&project)
            && !is_scratch_project_label(&project)
        {
            return Err((
                control_error::NOT_FOUND.to_owned(),
                format!("No Code project '{project}' on this computer"),
            ));
        }
        if env_mode.as_deref() == Some("worktree")
            && resolved_code_project.is_none()
            && worktree.is_empty()
        {
            return Err((
                control_error::BAD_PARAMS.to_owned(),
                "envMode 'worktree' requires a registered Code project".to_owned(),
            ));
        }

        let effective_mode = if resolved_code_project.is_some()
            || matches!(env_mode.as_deref(), Some("worktree" | "scratch"))
            || is_scratch_project_label(&project)
        {
            "build"
        } else {
            "notes"
        };
        let resolved_code_proj_ref = resolved_code_project
            .as_ref()
            .map(|(slug, name, path)| (slug.as_str(), name.as_str(), path.as_str()));
        let active_vault = read_active_vault_path_from_backend(app);

        let workspace = if !worktree.is_empty()
            && let Some((slug, name, proj_path)) = resolved_code_proj_ref
            && let Some(valid_wt) = validate_remote_worktree_dir(proj_path, &worktree)
        {
            let detected_branch = (!branch.is_empty())
                .then(|| branch.clone())
                .or_else(|| detect_git_current_branch(Path::new(&valid_wt)));
            ResolvedThreadWorkspace {
                working_dir: valid_wt.clone(),
                worktree_path: Some(valid_wt),
                branch: detected_branch,
                env_mode: env_mode
                    .clone()
                    .filter(|e| e != "same")
                    .unwrap_or_else(|| "worktree".to_owned()),
                project_slug: slug.to_owned(),
                project_label: Some(name.to_owned()),
                created_worktree: None,
                created_scratch_dir: None,
            }
        } else {
            let effective_env = env_mode.as_deref().filter(|e| *e != "same");
            resolve_thread_workspace_in_roots(
                None,
                &project,
                resolved_code_proj_ref,
                effective_env,
                (!branch.is_empty()).then_some(branch.as_str()),
                &text,
                None,
                effective_mode,
                active_vault.as_deref(),
                Path::new(&default_worktrees_root()),
                Path::new(&default_scratch_root()),
                &today_iso_date(),
            )
            .map_err(|e| (control_error::FAILED.to_owned(), e))?
        };

        let notes_access = notes_access_opt.unwrap_or(workspace.env_mode == "notes");
        let (session_id, started_agent_id, started_working_dir) =
            if let Some((_, ref ctx)) = page_context {
                let chosen_agent_id = if requested_agent_id.is_empty() {
                    let discovered = acp.discover_local_agents_live();
                    discovered
                        .into_iter()
                        .find(|a| a.installed)
                        .map(|a| a.id)
                        .ok_or_else(|| {
                            cleanup_created_workspace(&workspace);
                            (
                                control_error::FAILED.to_owned(),
                                "No installed ACP agent available on this computer".to_owned(),
                            )
                        })?
                } else {
                    requested_agent_id.to_owned()
                };
                match acp.start_session_for_thread(
                    app,
                    LocalAcpSessionStartSpec {
                        agent_id: chosen_agent_id,
                        working_dir: workspace.working_dir.clone(),
                        project: workspace.project_slug.clone(),
                        branch: workspace.branch.clone().unwrap_or_default(),
                        notes_access,
                        first_prompt_context: Some(ctx.clone()),
                        ..LocalAcpSessionStartSpec::default()
                    },
                ) {
                    Ok(started) => (started.session_id, started.agent_id, started.working_dir),
                    Err(err) => {
                        cleanup_created_workspace(&workspace);
                        return Err((control_error::FAILED.to_owned(), err));
                    }
                }
            } else {
                match acp.start_local_session_for_remote(
                    app,
                    requested_agent_id,
                    workspace.working_dir.clone(),
                    workspace.project_slug.clone(),
                    workspace.branch.clone().unwrap_or_default(),
                    notes_access,
                ) {
                    Ok(sid) => {
                        let live = acp.session_live_by_id(&sid);
                        let aid = live
                            .as_ref()
                            .map(|s| s.agent_id.clone())
                            .unwrap_or_else(|| requested_agent_id.to_owned());
                        let cwd = live
                            .as_ref()
                            .map(|s| s.working_dir.clone())
                            .unwrap_or_else(|| workspace.working_dir.clone());
                        (sid, aid, cwd)
                    }
                    Err(err) => {
                        cleanup_created_workspace(&workspace);
                        return Err((control_error::FAILED.to_owned(), err));
                    }
                }
            };

        if !text.is_empty()
            && let Err(e) = acp.session_send_with_mode(&session_id, text.clone(), "")
        {
            let _ = acp.stop_session_sync(&session_id);
            cleanup_created_workspace(&workspace);
            return Err((control_error::FAILED.to_owned(), e));
        }

        // The conversation's thread of the Agents view, named as `chatLive` names the session
        // and carrying the full PR #910 orchestrator metadata.
        let (title, agent_name) = acp
            .all_sessions_live()
            .iter()
            .find(|s| s.session_id == session_id)
            .map(|s| (acp_session_title(s), s.agent_name.clone()))
            .unwrap_or_else(|| (first_line_trimmed(&text, 64), started_agent_id.clone()));
        let live_acp_sid = acp.session_acp_session_id(&session_id);

        let mut thread_params = serde_json::Map::new();
        thread_params.insert("title".to_owned(), Value::String(title));
        thread_params.insert("model".to_owned(), Value::String(agent_name));
        thread_params.insert("acpAgentId".to_owned(), Value::String(started_agent_id));
        thread_params.insert("notesAccess".to_owned(), Value::Bool(notes_access));
        thread_params.insert(
            "envMode".to_owned(),
            Value::String(workspace.env_mode.clone()),
        );
        thread_params.insert("mode".to_owned(), Value::String(effective_mode.to_owned()));
        if let Some(ref proj_name) = workspace.project_label {
            thread_params.insert("project".to_owned(), Value::String(proj_name.clone()));
        }
        if let Some(ref wt) = workspace.worktree_path {
            thread_params.insert("worktreePath".to_owned(), Value::String(wt.clone()));
        }
        if let Some(ref br) = workspace.branch {
            thread_params.insert("branch".to_owned(), Value::String(br.clone()));
        }
        if let Some(ref real_acp_sid) = live_acp_sid {
            thread_params.insert(
                "acpSessionId".to_owned(),
                Value::String(real_acp_sid.clone()),
            );
        }

        let thread = match record_turn(app, Value::Object(thread_params)) {
            Ok(recorded) => {
                let th = recorded.get("thread").cloned().unwrap_or(Value::Null);
                let tid = th
                    .get("id")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned();
                if tid.is_empty() {
                    let _ = acp.stop_session_sync(&session_id);
                    cleanup_created_workspace(&workspace);
                    return Err((
                        control_error::FAILED.to_owned(),
                        "Failed to allocate conversation thread".to_owned(),
                    ));
                }
                register_acp_thread_link_with_notes(
                    app,
                    &session_id,
                    &tid,
                    HashSet::new(),
                    Some(notes_access),
                );
                let _ = mirror_acp_session(app, &session_id);
                ensure_acp_thread_mirror(app, &session_id);
                th
            }
            Err(err) => {
                let _ = acp.stop_session_sync(&session_id);
                cleanup_created_workspace(&workspace);
                return Err(err);
            }
        };
        let thread_path = thread
            .get("id")
            .and_then(Value::as_str)
            .map(saved_thread_path)
            .unwrap_or_default();
        let canonical_path = if !thread_path.is_empty() {
            thread_path.clone()
        } else {
            acp_session_path(&session_id)
        };
        let mut out = json!({
            "path": canonical_path,
            "sessionId": session_id,
            "thread": thread,
            "threadPath": thread_path,
            "notesAccess": notes_access,
            "envMode": workspace.env_mode,
            "workingDir": started_working_dir,
        });
        if let Some(wt) = workspace.worktree_path {
            out["worktreePath"] = Value::String(wt);
        }
        if let Some(br) = workspace.branch {
            out["branch"] = Value::String(br);
        }
        if let Some((ref page_path, _)) = page_context {
            out["page"] = Value::String(page_path.clone());
        }
        return Ok(out);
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
    let parent_tid = parent_thread.as_ref().map(|p| p.id.clone());
    let prompt_with_page = match (&page_context, text.is_empty()) {
        (Some((_, ctx)), false) => format!("{ctx}\n\n{text}"),
        (Some((_, ctx)), true) => ctx.clone(),
        (None, _) => text.clone(),
    };

    if desktop_has_ai_provider(app) && !text.is_empty() {
        let mut record_params = serde_json::Map::new();
        record_params.insert("userMessage".to_owned(), Value::String(text.clone()));
        record_params.insert("mode".to_owned(), Value::String(mode.to_owned()));
        if !project.is_empty() {
            record_params.insert("project".to_owned(), Value::String(project));
        } else if let Some(ref p) = parent_thread
            && !p.project.trim().is_empty()
        {
            record_params.insert("project".to_owned(), Value::String(p.project.clone()));
        }
        if !partner.is_empty() && !partner.eq_ignore_ascii_case("assistant") {
            record_params.insert("model".to_owned(), Value::String(partner.clone()));
        }
        if let Some(na) = notes_access_opt {
            record_params.insert("notesAccess".to_owned(), Value::Bool(na));
        }
        if let Some(ref em) = env_mode {
            record_params.insert("envMode".to_owned(), Value::String(em.clone()));
        }
        if let Some(ref pid) = parent_tid {
            record_params.insert("parentThreadId".to_owned(), Value::String(pid.clone()));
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
                text: prompt_with_page,
            }],
            mode.to_owned(),
            model_override,
            wake.then(|| parent_tid.clone()).flatten(),
        );
        let mut out = json!({
            "path": saved_thread_path(&thread_id),
            "thread": thread_val,
        });
        if let Some(ref pid) = parent_tid {
            out["parent"] = Value::String(saved_thread_path(pid));
            out["parentThreadId"] = Value::String(pid.clone());
        }
        if let Some(na) = notes_access_opt {
            out["notesAccess"] = Value::Bool(na);
        }
        if let Some(ref em) = env_mode {
            out["envMode"] = Value::String(em.clone());
        }
        if let Some((ref page_path, _)) = page_context {
            out["page"] = Value::String(page_path.clone());
        }
        return Ok(out);
    }

    let mut send_params = serde_json::Map::new();
    if !prompt_with_page.is_empty() {
        send_params.insert("message".to_owned(), Value::String(prompt_with_page));
    }
    if !project.is_empty() {
        send_params.insert("project".to_owned(), Value::String(project));
    } else if let Some(ref p) = parent_thread
        && !p.project.trim().is_empty()
    {
        send_params.insert("project".to_owned(), Value::String(p.project.clone()));
    }
    if !partner.is_empty() {
        send_params.insert("model".to_owned(), Value::String(partner));
    }
    if let Some(na) = notes_access_opt {
        send_params.insert("notesAccess".to_owned(), Value::Bool(na));
    }
    if let Some(ref em) = env_mode {
        send_params.insert("envMode".to_owned(), Value::String(em.clone()));
    }
    send_params.insert("mode".to_owned(), Value::String(mode.to_owned()));
    let res = dispatch_backend_json(app, "agents.send", Value::Object(send_params))?;
    let mut thread_val = res.get("thread").cloned().unwrap_or(Value::Null);
    let thread_id = thread_val
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    if let Some(ref pid) = parent_tid
        && !thread_id.is_empty()
        && let Ok(updated) = record_turn(
            app,
            json!({
                "threadId": thread_id,
                "parentThreadId": pid,
            }),
        )
        && let Some(updated_thread) = updated.get("thread").cloned()
    {
        thread_val = updated_thread;
    }
    bump_chat_live_revision();
    if wake
        && let Some(ref pid) = parent_tid
        && !thread_id.is_empty()
    {
        let reply = thread_val
            .get("messages")
            .and_then(Value::as_array)
            .and_then(|msgs| {
                msgs.iter()
                    .rev()
                    .find(|m| m.get("role").and_then(Value::as_str) == Some("assistant"))
                    .and_then(|m| m.get("text").and_then(Value::as_str))
            })
            .map(|t| first_line_trimmed(t, 240))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "(done)".to_owned());
        let summary = format!(
            "[Sub-conversation {} finished]: {reply}",
            saved_thread_path(&thread_id)
        );
        wake_parent_conversation(app, pid, &summary);
    }
    let mut out = json!({
        "path": saved_thread_path(&thread_id),
        "thread": thread_val,
    });
    if let Some(ref pid) = parent_tid {
        out["parent"] = Value::String(saved_thread_path(pid));
        out["parentThreadId"] = Value::String(pid.clone());
    }
    if let Some(na) = notes_access_opt {
        out["notesAccess"] = Value::Bool(na);
    }
    if let Some(ref em) = env_mode {
        out["envMode"] = Value::String(em.clone());
    }
    if let Some((ref page_path, _)) = page_context {
        out["page"] = Value::String(page_path.clone());
    }
    Ok(out)
}

/// `chatSend`'s `pictures`, read as the host reads them where they come in
/// ([`remote_pictures_from_json`]: PNG, JPEG, WebP or GIF by their bytes, within the limits).
fn chat_pictures_of(params: &Value) -> Result<Vec<RemotePicture>, (String, String)> {
    let Some(value) = params.get("pictures").filter(|v| !v.is_null()) else {
        return Ok(Vec::new());
    };
    let refused = |why: String| (BAD_PICTURES.to_owned(), why);
    let bytes = serde_json::to_vec(value).map_err(|e| refused(e.to_string()))?;
    let value = parse_qt_json(&bytes).map_err(|_| refused("pictures is a list".to_owned()))?;
    remote_pictures_from_json(&value).map_err(refused)
}

/// A message's picture kept in the notebook: where, and what goes to an AI agent with the prompt.
struct KeptPicture {
    path: String,
    prompt: AcpPromptPicture,
}

/// The address of a file of the notebook (or of a thread's project: `root` is its folder) for an
/// agent that is sent a link to it ("" where the root is no folder of this computer's files:
/// Android's document trees).
pub(crate) fn notebook_file_uri(vault_root: Option<&str>, path: &str) -> String {
    let Some(root) = vault_root.map(str::trim).filter(|r| !r.is_empty()) else {
        return String::new();
    };
    let root = root.replace('\\', "/");
    let absolute = root.starts_with('/') || root.as_bytes().get(1) == Some(&b':');
    if !absolute || root.contains("://") {
        return String::new();
    }
    let full = format!("{}/{path}", root.trim_end_matches('/'));
    let encoded = full
        .split('/')
        .map(percent_encoded)
        .collect::<Vec<_>>()
        .join("/");
    if encoded.starts_with('/') {
        format!("file://{encoded}")
    } else {
        // (A drive's letter: "C:/…" — its colon stays as it is.)
        format!("file:///{}", encoded.replacen("%3A", ":", 1))
    }
}

/// Keeps a message's pictures among the notebook's attachments (`page.saveAttachment`), each
/// under a name only who reads the conversation knows ([`chat_picture_file_name`]) — so the
/// conversation shows them wherever the notebook is, and `GET chats/picture` gives them.
fn keep_chat_pictures<R: Runtime>(
    app: &AppHandle<R>,
    pictures: Vec<RemotePicture>,
) -> Result<Vec<KeptPicture>, (String, String)> {
    if pictures.is_empty() {
        return Ok(Vec::new());
    }
    let vault_root = app.try_state::<Mutex<AppBackend>>().and_then(|state| {
        let backend = state.lock().unwrap_or_else(|e| e.into_inner());
        backend.active_vault_path().map(str::to_owned)
    });
    let mut kept = Vec::with_capacity(pictures.len());
    for picture in pictures {
        let Some(mime_type) = remote_picture_mime(&picture.data) else {
            return Err((
                BAD_PICTURES.to_owned(),
                "a picture is a PNG, JPEG, WebP or GIF file".to_owned(),
            ));
        };
        let token =
            brulion_util::strings::random_text("0123456789abcdef", CHAT_PICTURE_TOKEN_CHARS);
        let saved = dispatch_backend_json(
            app,
            "page.saveAttachment",
            json!({
                "filename": chat_picture_file_name(&token, &picture.name),
                "base64Data": base64::encode(&picture.data),
            }),
        )
        .map_err(|(code, why)| {
            let code = if code == control_error::NOT_READY {
                code
            } else {
                BAD_PICTURES.to_owned()
            };
            (code, format!("The picture could not be kept: {why}"))
        })?;
        let path = saved
            .get("path")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        if !is_chat_picture_path(&path) {
            return Err((
                BAD_PICTURES.to_owned(),
                "The picture could not be kept in the notebook's attachments".to_owned(),
            ));
        }
        kept.push(KeptPicture {
            prompt: AcpPromptPicture {
                name: picture.name,
                mime_type: mime_type.to_owned(),
                uri: notebook_file_uri(vault_root.as_deref(), &path),
                data: picture.data,
            },
            path,
        });
    }
    Ok(kept)
}

/// A message's text with the pictures kept for it ([`with_chat_pictures`]), and what of them goes
/// to an AI agent.
fn message_with_pictures(text: &str, kept: Vec<KeptPicture>) -> (String, Vec<AcpPromptPicture>) {
    let paths: Vec<&str> = kept.iter().map(|k| k.path.as_str()).collect();
    let text = with_chat_pictures(text, &paths);
    (text, kept.into_iter().map(|k| k.prompt).collect())
}

fn is_explicit_acp_thread(thread: &AgentThread) -> bool {
    thread
        .acp_agent_id
        .as_deref()
        .is_some_and(|s| !s.trim().is_empty())
        || thread
            .acp_session_id
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty())
        || thread
            .target_device_id
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty())
}

fn is_acp_or_code_thread(thread: &AgentThread) -> bool {
    is_explicit_acp_thread(thread)
        || thread.mode != AgentMode::Notes
        || thread
            .worktree_path
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty())
        || thread
            .env_mode
            .as_deref()
            .is_some_and(|e| !e.trim().is_empty() && !e.eq_ignore_ascii_case("notes"))
}

/// Handles IPC `chatSend`: sends, queues, or steers a message in a live ACP session or saved
/// conversation. When a saved ACP/Code thread has no live session (e.g. after desktop restart),
/// resumes or hands off its ACP session rather than falling through to built-in Notes AI.
/// Its `pictures` (`[{name, data}]`, base64 — PNG, JPEG, WebP or GIF) are kept among the
/// notebook's attachments and named in the message, one line each; an AI agent gets them with
/// the prompt. With an `id`, once ([`once_per_id`]).
pub(crate) fn host_chat_send<R: Runtime>(
    app: &AppHandle<R>,
    params: &Value,
) -> Result<Value, (String, String)> {
    once_per_id(app, "chatSend", params, || send_chat(app, params))
}

fn send_chat<R: Runtime>(app: &AppHandle<R>, params: &Value) -> Result<Value, (String, String)> {
    let raw_path = params
        .get("path")
        .or_else(|| params.get("threadId"))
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
    let pictures = chat_pictures_of(params)?;
    if text.is_empty() && pictures.is_empty() {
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

    let wake = params.get("wake").and_then(Value::as_bool).unwrap_or(false);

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
        // (Kept only now: a message that is refused leaves no picture behind.)
        let (text, pictures) = message_with_pictures(&text, keep_chat_pictures(app, pictures)?);
        // (The next turn wipes the reason why the one before failed.)
        mirror_or_owe(app, &sid);
        reset_acp_link_failure(app, &sid);
        if wake
            && let Some(tid) = linked_thread_id(app, &sid)
            && let Some(parent_tid) = load_saved_threads(app)
                .into_iter()
                .find(|t| t.id == tid)
                .and_then(|t| t.parent_thread_id)
        {
            set_acp_link_wake_parent(app, &sid, &parent_tid);
        }
        acp.session_send_with_pictures(&sid, text, eff_mode, pictures)
            .map_err(|e| (control_error::FAILED.to_owned(), e))?;
        // Mirror the just-recorded user prompt immediately and ensure the watcher follows the reply.
        let _ = mirror_acp_session(app, &sid);
        ensure_acp_thread_mirror(app, &sid);
        return Ok(json!({ "path": canonical_acp_path(app, &sid) }));
    }

    let Some(thread) = resolve_saved_thread_for_chat_ref(app, raw_path) else {
        return Err((
            control_error::NOT_FOUND.to_owned(),
            format!("Chat thread '{raw_path}' not found"),
        ));
    };

    let wake_parent = wake.then(|| thread.parent_thread_id.clone()).flatten();

    // A saved ACP or Code thread whose live session has stopped (e.g. after desktop restart)
    // must resume/handoff through the ACP orchestrator — never fall through to built-in Notes AI
    // or the offline shell stub. Threads without ACP metadata that were created via the built-in
    // assistant when no ACP agents are installed continue on the built-in path (matching
    // `host_chat_start`).
    let should_route_acp = is_explicit_acp_thread(&thread)
        || (is_acp_or_code_thread(&thread)
            && app
                .try_state::<AcpAgentsRuntime>()
                .is_some_and(|acp| !acp.discover_installed_agents().is_empty()));
    if should_route_acp {
        let (msg_text, acp_pictures) =
            message_with_pictures(&text, keep_chat_pictures(app, pictures)?);
        let delivery = match mode {
            "queue" | "steer" => Some(mode),
            _ => None,
        };
        let routed = acp_thread_send_blocking(
            app,
            Some(&thread.id),
            &msg_text,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            delivery,
            Some(true),
            None,
            acp_pictures,
            wake_parent.as_deref(),
            false,
        )
        .map_err(|msg| {
            let code = if msg.contains("turn is already running") {
                "busy"
            } else {
                control_error::FAILED
            };
            (code.to_owned(), msg)
        })?;
        if routed.routed {
            return Ok(json!({
                "path": saved_thread_path(&thread.id),
                "sessionId": routed.session_id,
                "queued": routed.queued,
            }));
        }
        let reason = routed
            .setup_reason
            .unwrap_or_else(|| "ACP agent runtime is unavailable for this conversation".to_owned());
        return Err((control_error::FAILED.to_owned(), reason));
    }

    let ai_rt = app.try_state::<AiStreamRuntime>();
    let is_running = ai_rt
        .as_deref()
        .is_some_and(|rt| rt.is_thread_running(&thread.id));
    if is_running && !matches!(mode, "queue" | "steer") {
        return Err((
            "busy".to_owned(),
            "A turn is already running in this conversation (use mode queue or steer)".to_owned(),
        ));
    }
    // The built-in assistant reads text: its message names the pictures, kept in the notebook.
    let (text, _) = message_with_pictures(&text, keep_chat_pictures(app, pictures)?);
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
        return start_builtin_ai_followup(app, &thread.id, &text, None, None, wake_parent);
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
    if let Some(ref pid) = wake_parent {
        let reply = thread_val
            .get("messages")
            .and_then(Value::as_array)
            .and_then(|msgs| {
                msgs.iter()
                    .rev()
                    .find(|m| m.get("role").and_then(Value::as_str) == Some("assistant"))
                    .and_then(|m| m.get("text").and_then(Value::as_str))
            })
            .map(|t| first_line_trimmed(t, 240))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "(done)".to_owned());
        let summary = format!(
            "[Sub-conversation {} finished]: {reply}",
            saved_thread_path(&thread.id)
        );
        wake_parent_conversation(app, pid, &summary);
    }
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
            "path": canonical_acp_path(app, &sid),
            "stopped": stopped,
        }));
    }

    let target_id = resolve_saved_thread_for_chat_ref(app, raw_path)
        .map(|t| t.id)
        .unwrap_or_else(|| match parse_chat_target(raw_path) {
            Some(ChatTarget::SavedThread(id)) | Some(ChatTarget::AcpSession(id)) => id,
            None => raw_path.to_owned(),
        });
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
            "path": canonical_acp_path(app, &sid),
            "answered": true,
        }));
    }

    let Some(thread) = resolve_saved_thread_for_chat_ref(app, raw_path) else {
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

fn parse_chat_option_bool(raw: &str) -> Option<bool> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" | "on" => Some(true),
        "false" | "0" | "no" | "off" => Some(false),
        _ => None,
    }
}

/// Handles IPC `chatOption`: updates a thread's `notesAccess` policy (restarting its idle ACP
/// session with handoff context when needed) or updates a live ACP session's configuration option
/// (model, mode, …), accepting both `AI/acp--*.md` and linked `AI/thread--*.md` paths.
pub(crate) fn host_chat_option<R: Runtime>(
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
        .ok_or_else(|| ("bad_option".to_owned(), "option is required".to_owned()))?;
    let value = params
        .get("value")
        .and_then(Value::as_str)
        .ok_or_else(|| ("bad_option".to_owned(), "value is required".to_owned()))?;

    let opt_lower = option.to_ascii_lowercase();
    if matches!(
        opt_lower.as_str(),
        "notesaccess" | "notes_access" | "notes-access"
    ) {
        let enabled = parse_chat_option_bool(value).ok_or_else(|| {
            (
                "bad_option".to_owned(),
                format!("notesAccess value must be \"true\" or \"false\" (got '{value}')"),
            )
        })?;
        let Some(thread) = resolve_saved_thread_for_chat_ref(app, raw_path) else {
            return Err((
                control_error::NOT_FOUND.to_owned(),
                format!("Chat thread '{raw_path}' not found"),
            ));
        };
        let dto =
            acp_thread_set_notes_access_blocking(app, &thread.id, enabled).map_err(|msg| {
                let code = if msg.contains("while an ACP turn is running") {
                    "busy"
                } else if msg.contains("not found") {
                    control_error::NOT_FOUND
                } else {
                    control_error::FAILED
                };
                (code.to_owned(), msg)
            })?;
        let canonical = saved_thread_path(&dto.thread_id);
        return Ok(json!({
            "ok": dto.ok,
            "path": canonical,
            "threadPath": canonical,
            "threadId": dto.thread_id,
            "option": "notesAccess",
            "value": if dto.notes_access { "true" } else { "false" },
            "notesAccess": dto.notes_access,
            "sessionId": dto.session_id,
            "restarted": dto.restarted,
        }));
    }

    if let Some(session) = resolve_live_acp_session_for_chat_ref(app, raw_path)
        && let Some(acp) = app.try_state::<AcpAgentsRuntime>()
    {
        let sid = session.session_id;
        acp.session_set_option(&sid, option, value.to_owned())
            .map_err(|e| ("bad_option".to_owned(), e))?;
        return Ok(json!({
            "path": canonical_acp_path(app, &sid),
            "option": option,
            "value": value,
        }));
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

    if let Some(session) = resolve_live_acp_session_for_chat_ref(app, raw_path) {
        let sid = session.session_id;
        let resumed =
            resume_acp_queue(app, &sid).map_err(|e| (control_error::FAILED.to_owned(), e))?;
        if !resumed {
            return Err((
                "not_held".to_owned(),
                "No held messages waiting in this session".to_owned(),
            ));
        }
        return Ok(json!({
            "path": canonical_acp_path(app, &sid),
            "resumed": true,
        }));
    }

    let target_id = resolve_saved_thread_for_chat_ref(app, raw_path)
        .map(|t| t.id)
        .unwrap_or_else(|| match parse_chat_target(raw_path) {
            Some(ChatTarget::SavedThread(id)) | Some(ChatTarget::AcpSession(id)) => id,
            None => raw_path.to_owned(),
        });
    let next_prompt = app
        .try_state::<AiStreamRuntime>()
        .and_then(|rt| rt.peek_next_queued(&target_id, true));
    if let Some(prompt) = next_prompt {
        let _ = start_builtin_ai_followup(app, &target_id, &prompt, None, None, None)?;
        if let Some(rt) = app.try_state::<AiStreamRuntime>() {
            rt.consume_front_queued(&target_id, &prompt);
        }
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

/// Handles IPC `chatDelete`: deletes a saved thread (stopping any linked live ACP session or
/// built-in AI stream first) or stops a standalone unlinked live ACP session.
pub(crate) fn host_chat_delete<R: Runtime>(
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

    if let Some(thread) = resolve_saved_thread_for_chat_ref(app, raw_path) {
        stop_acp_sessions_for_deleted_thread(app, &thread.id);
        if let Some(ai_rt) = app.try_state::<AiStreamRuntime>() {
            ai_rt.cancel_by_thread(&thread.id);
        }
        let deleted =
            dispatch_backend_json(app, "agents.delete", json!({ "threadId": thread.id }))?;
        let did_delete = deleted
            .get("deleted")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        bump_chat_live_revision();
        return Ok(json!({
            "path": saved_thread_path(&thread.id),
            "deleted": did_delete,
        }));
    }

    if let Some(session) = resolve_live_acp_session_for_chat_ref(app, raw_path)
        && let Some(acp) = app.try_state::<AcpAgentsRuntime>()
    {
        let sid = session.session_id;
        let _ = acp.stop_session_sync(&sid);
        unregister_acp_thread_link(app, &sid);
        bump_chat_live_revision();
        return Ok(json!({
            "path": acp_session_path(&sid),
            "deleted": true,
        }));
    }

    Err((
        control_error::NOT_FOUND.to_owned(),
        format!("Chat thread '{raw_path}' not found"),
    ))
}

/// Handles IPC `chatRename`: renames a saved thread (preserving its canonical path and live ACP
/// session link).
pub(crate) fn host_chat_rename<R: Runtime>(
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
    let title = params
        .get("title")
        .or_else(|| params.get("name"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            (
                control_error::BAD_PARAMS.to_owned(),
                "title is required".to_owned(),
            )
        })?;
    let Some(thread) = resolve_saved_thread_for_chat_ref(app, raw_path) else {
        return Err((
            control_error::NOT_FOUND.to_owned(),
            format!("Chat thread '{raw_path}' not found"),
        ));
    };
    let clean_title = first_line_trimmed(title, 160);
    record_turn(
        app,
        json!({
            "threadId": thread.id,
            "title": clean_title,
        }),
    )?;
    Ok(json!({
        "path": saved_thread_path(&thread.id),
        "title": clean_title,
    }))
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
        // A device that hears of an agent here may start it on the share's server.
        crate::acp_agents::refresh_shared_agents_later(app);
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
            waiting: d.waiting.iter().map(|w| waiting_line(w)).collect(),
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
    /// A device that publishes through a host (a phone, the browser), not a host itself: the id
    /// of that host among the paired ones — "self" for this app's own `acp serve` — and its name.
    /// Its `device_id` is `<host>~<device>`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub via_device_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub via_name: Option<String>,
    /// What a published device is: "phone", "browser" or "computer".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// A published device's connection as its host knows it: "online", "asleep" or "offline".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connection: Option<String>,
    /// When the host last heard of a published device (ISO 8601, UTC).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_seen: Option<String>,
    /// What this device may do on a published device's threads (its host's and its own rules).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub can_steer: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub can_start: Option<bool>,
    /// `true` when hydrated from the device-local offline cache because the host was unreachable
    /// or its desktop app was closed.
    #[serde(default)]
    pub cached: bool,
    /// When this device's remote overview was last synced live (ISO 8601, UTC).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_synced_at: Option<String>,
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
    /// The message without its pictures' lines.
    pub text: String,
    pub timestamp: String,
    /// The pictures sent with the message, as the notebook names them
    /// ([`is_chat_picture_path`]; `acp_remote_thread_picture` gives each).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pictures: Vec<RemoteThreadPictureDto>,
}

/// A picture of a remote thread's message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteThreadPictureDto {
    /// Its file in the host's notebook ("assets/chat-<token>-photo.jpg").
    pub path: String,
    /// Its own name ("photo.jpg").
    pub name: String,
}

/// A message as a remote thread shows it: its text, and the pictures named in it apart.
fn remote_thread_message(
    id: String,
    role: &str,
    text: &str,
    timestamp: String,
) -> RemoteThreadMessageDto {
    let (text, pictures) = split_chat_pictures(text);
    RemoteThreadMessageDto {
        id,
        role: role.to_owned(),
        text,
        timestamp,
        pictures: pictures
            .into_iter()
            .map(|path| RemoteThreadPictureDto {
                name: chat_picture_display_name(&path),
                path,
            })
            .collect(),
    }
}

/// A message that waits its turn, in a line: its text, its pictures by their names.
fn waiting_line(text: &str) -> String {
    let (text, pictures) = split_chat_pictures(text);
    if pictures.is_empty() {
        return text;
    }
    let names = pictures
        .iter()
        .map(|p| chat_picture_display_name(p))
        .collect::<Vec<_>>()
        .join(", ");
    if text.is_empty() {
        names
    } else {
        format!("{text} ({names})")
    }
}

/// The bytes of a remote thread's picture (`acp_remote_thread_picture`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemotePictureDto {
    pub path: String,
    /// "image/png", "image/jpeg", "image/gif" or "image/webp": by the bytes.
    pub mime_type: String,
    /// The bytes, in base64.
    pub data: String,
}

/// A picture the interface sends with a message: its file's name and bytes in base64.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemotePictureInput {
    pub name: String,
    pub data: String,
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
    /// `true` when returned from the device-local offline cache because the host was unreachable.
    #[serde(default)]
    pub cached: bool,
    /// When this transcript was last synced live (ISO 8601, UTC).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_synced_at: Option<String>,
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

/// Separates the id of a paired host from the id of a device that publishes through it, in the
/// one id the interface knows such a device by (`dev_1_ab12~dev_phone`).
const RELAYED_ID_SEPARATOR: char = '~';
/// The id of this app's own `acp serve` among the hosts it asks.
const OWN_HOST_ID: &str = "self";

/// Whom a remote request goes to: a host's own app, or a device that publishes through it (the
/// host relays what is asked of that one: `device=<id>`).
#[derive(Debug, Clone, PartialEq, Eq)]
struct RemoteTarget {
    host: PersistedAcpDevice,
    relay: Option<String>,
}

impl RemoteTarget {
    /// The id the interface knows the target by.
    fn device_id(&self) -> String {
        match &self.relay {
            Some(device) => relayed_device_id(&self.host.id, device),
            None => self.host.id.clone(),
        }
    }

    /// `GET chats…` of the target: the published device named in the query.
    fn chats_endpoint(&self, mut endpoint: String) -> String {
        if let Some(device) = &self.relay {
            endpoint.push(if endpoint.contains('?') { '&' } else { '?' });
            endpoint.push_str("device=");
            endpoint.push_str(&percent_encoded(device));
        }
        endpoint
    }

    /// `POST chats/…` of the target: the published device named in the body.
    fn name_in(&self, body: &mut serde_json::Map<String, Value>) {
        if let Some(device) = &self.relay {
            body.insert("device".to_owned(), Value::String(device.clone()));
        }
    }

    fn named(&self, mut body: Value) -> Value {
        if let Some(map) = body.as_object_mut() {
            self.name_in(map);
        }
        body
    }
}

fn relayed_device_id(host_id: &str, device_id: &str) -> String {
    format!("{host_id}{RELAYED_ID_SEPARATOR}{device_id}")
}

/// A device's id as a host gives it: letters, digits, "_" and "-", 64 at most.
fn is_published_device_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// `<host>` or `<host>~<device>`: the paired host's id and the device that publishes through it.
fn split_remote_device_id(raw: &str) -> Result<(&str, Option<&str>), String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("deviceId is required".to_owned());
    }
    match trimmed.split_once(RELAYED_ID_SEPARATOR) {
        None => Ok((trimmed, None)),
        Some((host, device)) => {
            if host.is_empty() || !is_published_device_id(device) {
                return Err(format!("Invalid device id '{trimmed}'"));
            }
            Ok((host, Some(device)))
        }
    }
}

/// This app's own `acp serve` as one of the hosts it asks (its loopback address, the app's token
/// there).
fn own_host_device(url: String, token: String) -> PersistedAcpDevice {
    PersistedAcpDevice {
        id: OWN_HOST_ID.to_owned(),
        name: String::new(),
        host: "127.0.0.1".to_owned(),
        url,
        token,
        tailnet_trusted: false,
        trust_reason: String::new(),
        device_kind: device_kind_name(DeviceKind::Computer).to_owned(),
        agents: Vec::new(),
        paired_at: String::new(),
    }
}

fn find_remote_target<R: Runtime>(
    app: &AppHandle<R>,
    device_id: &str,
) -> Result<RemoteTarget, String> {
    let (host_id, relay) = split_remote_device_id(device_id)?;
    let host = if host_id == OWN_HOST_ID {
        let (url, token) = app
            .state::<AcpAgentsRuntime>()
            .own_share_host()
            .ok_or_else(|| "This computer does not share its agents now".to_owned())?;
        own_host_device(url, token)
    } else {
        find_paired_device(app, host_id)?
    };
    Ok(RemoteTarget {
        host,
        relay: relay.map(str::to_owned),
    })
}

// ---------------------------------------------------------------------------
// Persistent Device-Local Offline Cache (`<app_data>/remote-threads-cache.json`)
// ---------------------------------------------------------------------------

static REMOTE_CACHE_LOCK: LazyLock<Mutex<()>> = LazyLock::new(|| Mutex::new(()));
static REMOTE_CACHE_TMP_SEQ: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RemoteThreadsCacheFile {
    version: u32,
    #[serde(default)]
    hosts: BTreeMap<String, CachedRemoteHostEntry>,
}

impl Default for RemoteThreadsCacheFile {
    fn default() -> Self {
        Self {
            version: REMOTE_CACHE_VERSION,
            hosts: BTreeMap::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CachedRemoteHostEntry {
    device_id: String,
    name: String,
    #[serde(default)]
    host: String,
    #[serde(default)]
    url: String,
    #[serde(default)]
    features: Vec<String>,
    #[serde(default)]
    revision: i64,
    #[serde(default)]
    chats: Vec<RemoteThreadSummaryDto>,
    #[serde(default)]
    agents: Vec<RemoteChatPartnerDto>,
    #[serde(default)]
    projects: Vec<RemoteProjectDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    via_device_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    via_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    last_seen: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    can_steer: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    can_start: Option<bool>,
    last_synced_at: String,
    #[serde(default)]
    last_synced_ms: i64,
    #[serde(default)]
    transcripts: BTreeMap<String, CachedRemoteTranscript>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CachedRemoteTranscript {
    path: String,
    revision: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    chat: Option<RemoteThreadSummaryDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    detail: Option<RemoteThreadDetailDto>,
    #[serde(default)]
    messages: Vec<RemoteThreadMessageDto>,
    last_synced_at: String,
    #[serde(default)]
    last_synced_ms: i64,
}

fn load_remote_cache_locked(path: &Path) -> RemoteThreadsCacheFile {
    let Ok(bytes) = fs::read(path) else {
        return RemoteThreadsCacheFile::default();
    };
    let Ok(mut parsed) = serde_json::from_slice::<RemoteThreadsCacheFile>(&bytes) else {
        return RemoteThreadsCacheFile::default();
    };
    if parsed.version != REMOTE_CACHE_VERSION {
        parsed.version = REMOTE_CACHE_VERSION;
    }
    parsed
}

fn truncate_utf8_bytes(s: &str, max_bytes: usize) -> String {
    if s.len() <= max_bytes {
        return s.to_owned();
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    s[..end].to_owned()
}

fn enforce_transcript_budget(t: &mut CachedRemoteTranscript) {
    // Fast bulk trim if total raw message bytes clearly exceed the serialized budget.
    let mut approx_bytes: usize = t
        .messages
        .iter()
        .map(|m| m.text.len() + m.id.len() + m.timestamp.len() + 64)
        .sum();
    if approx_bytes > REMOTE_CACHE_MAX_TRANSCRIPT_BYTES && t.messages.len() > 1 {
        let mut drop_count = 0usize;
        while drop_count + 1 < t.messages.len() && approx_bytes > REMOTE_CACHE_MAX_TRANSCRIPT_BYTES
        {
            let m = &t.messages[drop_count];
            approx_bytes =
                approx_bytes.saturating_sub(m.text.len() + m.id.len() + m.timestamp.len() + 64);
            drop_count += 1;
        }
        if drop_count > 0 {
            t.messages.drain(0..drop_count);
        }
    }

    // Exact serialized JSON size enforcement (<= REMOTE_CACHE_MAX_TRANSCRIPT_BYTES).
    loop {
        let cur_len = serde_json::to_vec(t).map(|b| b.len()).unwrap_or(0);
        if cur_len <= REMOTE_CACHE_MAX_TRANSCRIPT_BYTES {
            break;
        }
        if t.messages.len() > 1 {
            t.messages.remove(0);
            continue;
        }
        if let Some(last) = t.messages.first_mut()
            && !last.text.is_empty()
        {
            let excess = cur_len.saturating_sub(REMOTE_CACHE_MAX_TRANSCRIPT_BYTES);
            let target = last.text.len().saturating_sub(excess.max(128) + 64);
            last.text = truncate_utf8_bytes(&last.text, target);
            if target == 0 && !last.pictures.is_empty() {
                last.pictures.clear();
            }
            continue;
        }
        if t.detail.is_some() {
            t.detail = None;
            continue;
        }
        if t.chat.is_some() {
            t.chat = None;
            continue;
        }
        t.messages.clear();
        break;
    }
}

fn enforce_remote_cache_bounds(cache: &mut RemoteThreadsCacheFile) {
    cache.version = REMOTE_CACHE_VERSION;
    for host in cache.hosts.values_mut() {
        host.chats.truncate(REMOTE_CACHE_MAX_CHATS_PER_HOST);
        for tr in host.transcripts.values_mut() {
            enforce_transcript_budget(tr);
        }
        while host.transcripts.len() > REMOTE_CACHE_MAX_CHATS_PER_HOST {
            let oldest_key = host
                .transcripts
                .iter()
                .min_by_key(|(k, v)| (v.last_synced_ms, (*k).clone()))
                .map(|(k, _)| k.clone());
            let Some(key) = oldest_key else {
                break;
            };
            host.transcripts.remove(&key);
        }
    }
    while cache.hosts.len() > REMOTE_CACHE_MAX_HOSTS {
        let oldest_host = cache
            .hosts
            .iter()
            .min_by_key(|(k, v)| (v.last_synced_ms, (*k).clone()))
            .map(|(k, _)| k.clone());
        let Some(key) = oldest_host else {
            break;
        };
        cache.hosts.remove(&key);
    }
}

fn save_remote_cache_locked(path: &Path, cache: &mut RemoteThreadsCacheFile) -> Result<(), String> {
    enforce_remote_cache_bounds(cache);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create remote cache directory: {e}"))?;
    }
    let payload = serde_json::to_vec(cache)
        .map_err(|e| format!("Failed to serialize remote threads cache: {e}"))?;
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let pid = std::process::id();
    let seq = REMOTE_CACHE_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp_path = parent.join(format!(".remote-threads-cache.tmp-{pid}-{seq}"));
    let mut opts = fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        opts.mode(0o600);
    }
    let mut file = opts
        .open(&tmp_path)
        .map_err(|e| format!("Failed to create remote cache temp file: {e}"))?;
    if let Err(err) = file
        .write_all(&payload)
        .and_then(|()| file.sync_all())
        .map_err(|e| format!("Failed to write remote cache temp file: {e}"))
    {
        let _ = fs::remove_file(&tmp_path);
        return Err(err);
    }
    drop(file);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let _ = fs::set_permissions(&tmp_path, fs::Permissions::from_mode(0o600));
    }
    if let Err(e) = fs::rename(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(format!("Failed to persist remote threads cache: {e}"));
    }
    Ok(())
}

fn app_remote_threads_cache_path<R: Runtime>(app: &AppHandle<R>) -> Option<PathBuf> {
    app.try_state::<AcpAgentsRuntime>()
        .and_then(|rt| rt.remote_threads_cache_path())
}

fn cache_apply_overview(
    cache_path: Option<&Path>,
    states: &mut Vec<RemoteHostStateDto>,
    paired_host_ids: &[String],
) {
    let Some(path) = cache_path else {
        return;
    };
    let _guard = REMOTE_CACHE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut cache = load_remote_cache_locked(path);
    let now_ms = current_utc_ms();
    let now_iso = iso_ms(now_ms);
    let mut dirty = false;
    let mut seen_ids: HashSet<String> = HashSet::with_capacity(states.len());

    for state in states.iter_mut() {
        seen_ids.insert(state.device_id.clone());
        if state.online && state.app_available {
            state.cached = false;
            state.last_synced_at = Some(now_iso.clone());
            let existing_transcripts = cache
                .hosts
                .get(&state.device_id)
                .map(|e| e.transcripts.clone())
                .unwrap_or_default();
            let mut chats = state.chats.clone();
            chats.truncate(REMOTE_CACHE_MAX_CHATS_PER_HOST);
            cache.hosts.insert(
                state.device_id.clone(),
                CachedRemoteHostEntry {
                    device_id: state.device_id.clone(),
                    name: state.name.clone(),
                    host: state.host.clone(),
                    url: state.url.clone(),
                    features: state.features.clone(),
                    revision: state.revision,
                    chats,
                    agents: state.agents.clone(),
                    projects: state.projects.clone(),
                    via_device_id: state.via_device_id.clone(),
                    via_name: state.via_name.clone(),
                    kind: state.kind.clone(),
                    last_seen: state.last_seen.clone(),
                    can_steer: state.can_steer,
                    can_start: state.can_start,
                    last_synced_at: now_iso.clone(),
                    last_synced_ms: now_ms,
                    transcripts: existing_transcripts,
                },
            );
            dirty = true;
        } else if let Some(cached) = cache.hosts.get(&state.device_id) {
            let should_hydrate =
                !state.online || (!state.app_available && !cached.chats.is_empty());
            if should_hydrate {
                state.online = false;
                state.cached = true;
                state.last_synced_at = Some(cached.last_synced_at.clone());
                state.revision = cached.revision;
                state.chats = cached.chats.clone();
                if state.projects.is_empty() {
                    state.projects = cached.projects.clone();
                }
                if state.agents.is_empty() {
                    state.agents = cached.agents.clone();
                }
                if state.features.is_empty() {
                    state.features = cached.features.clone();
                }
                if state.kind.is_none() {
                    state.kind = cached.kind.clone();
                }
                if state.can_steer.is_none() {
                    state.can_steer = cached.can_steer;
                }
                if state.can_start.is_none() {
                    state.can_start = cached.can_start;
                }
            }
        }
    }

    // Hydrate cached published devices (e.g. a phone published through an offline paired host)
    // so their previously synced chats remain browsable offline.
    let paired_set: HashSet<&str> = paired_host_ids.iter().map(String::as_str).collect();
    for entry in cache.hosts.values() {
        if seen_ids.contains(&entry.device_id) {
            continue;
        }
        let Some(ref via_id) = entry.via_device_id else {
            continue;
        };
        if !paired_set.contains(via_id.as_str()) {
            continue;
        }
        if entry.chats.is_empty() {
            continue;
        }
        states.push(RemoteHostStateDto {
            device_id: entry.device_id.clone(),
            name: entry.name.clone(),
            host: entry.host.clone(),
            url: entry.url.clone(),
            online: false,
            app_available: false,
            features: entry.features.clone(),
            revision: entry.revision,
            chats: entry.chats.clone(),
            detail: None,
            agents: entry.agents.clone(),
            projects: entry.projects.clone(),
            error: None,
            via_device_id: entry.via_device_id.clone(),
            via_name: entry.via_name.clone(),
            kind: entry.kind.clone(),
            connection: Some("offline".to_owned()),
            last_seen: entry.last_seen.clone(),
            can_steer: entry.can_steer,
            can_start: entry.can_start,
            cached: true,
            last_synced_at: Some(entry.last_synced_at.clone()),
        });
    }

    if dirty {
        let _ = save_remote_cache_locked(path, &mut cache);
    }
}

fn cache_record_transcript(cache_path: Option<&Path>, snap: &mut RemoteThreadSnapshotDto) {
    let now_ms = current_utc_ms();
    let now_iso = iso_ms(now_ms);
    snap.cached = false;
    snap.last_synced_at = Some(now_iso.clone());
    if !snap.page_loaded {
        return;
    }
    let Some(path) = cache_path else {
        return;
    };
    let _guard = REMOTE_CACHE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut cache = load_remote_cache_locked(path);
    let host_entry = cache
        .hosts
        .entry(snap.device_id.clone())
        .or_insert_with(|| CachedRemoteHostEntry {
            device_id: snap.device_id.clone(),
            name: snap.device_id.clone(),
            host: String::new(),
            url: String::new(),
            features: Vec::new(),
            revision: snap.revision,
            chats: Vec::new(),
            agents: Vec::new(),
            projects: Vec::new(),
            via_device_id: None,
            via_name: None,
            kind: None,
            last_seen: None,
            can_steer: None,
            can_start: None,
            last_synced_at: now_iso.clone(),
            last_synced_ms: now_ms,
            transcripts: BTreeMap::new(),
        });
    host_entry.last_synced_at = now_iso.clone();
    host_entry.last_synced_ms = now_ms;
    if let Some(ref chat) = snap.chat {
        if let Some(existing) = host_entry
            .chats
            .iter_mut()
            .find(|c| c.path.eq_ignore_ascii_case(&chat.path))
        {
            *existing = chat.clone();
        } else {
            host_entry.chats.insert(0, chat.clone());
        }
    }
    let key = snap.path.to_ascii_lowercase();
    host_entry.transcripts.insert(
        key,
        CachedRemoteTranscript {
            path: snap.path.clone(),
            revision: snap.revision,
            chat: snap.chat.clone(),
            detail: snap.detail.clone(),
            messages: snap.messages.clone(),
            last_synced_at: now_iso,
            last_synced_ms: now_ms,
        },
    );
    let _ = save_remote_cache_locked(path, &mut cache);
}

fn cache_load_transcript(
    cache_path: Option<&Path>,
    device_id: &str,
    chat_path: &str,
) -> Option<RemoteThreadSnapshotDto> {
    let path = cache_path?;
    let _guard = REMOTE_CACHE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let cache = load_remote_cache_locked(path);
    let host = cache.hosts.get(device_id)?;
    let key = chat_path.to_ascii_lowercase();
    let tr = host.transcripts.get(&key).or_else(|| {
        host.transcripts
            .values()
            .find(|v| v.path.eq_ignore_ascii_case(chat_path))
    })?;
    Some(RemoteThreadSnapshotDto {
        device_id: device_id.to_owned(),
        path: tr.path.clone(),
        revision: tr.revision,
        chat: tr.chat.clone(),
        detail: tr.detail.clone(),
        messages: tr.messages.clone(),
        page_loaded: true,
        error: None,
        cached: true,
        last_synced_at: Some(tr.last_synced_at.clone()),
    })
}

/// What the last overview called a device.
fn cache_device_name(cache_path: &Path, device_id: &str) -> Option<String> {
    let _guard = REMOTE_CACHE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let cache = load_remote_cache_locked(cache_path);
    let name = cache.hosts.get(device_id)?.name.trim();
    (!name.is_empty()).then(|| name.to_owned())
}

fn cache_remove_thread(cache_path: Option<&Path>, device_id: &str, chat_path: &str) {
    let Some(path) = cache_path else {
        return;
    };
    let _guard = REMOTE_CACHE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut cache = load_remote_cache_locked(path);
    let Some(host) = cache.hosts.get_mut(device_id) else {
        return;
    };
    let before_chats = host.chats.len();
    host.chats
        .retain(|c| !c.path.eq_ignore_ascii_case(chat_path));
    let before_tr = host.transcripts.len();
    host.transcripts
        .retain(|_, v| !v.path.eq_ignore_ascii_case(chat_path));
    if host.chats.len() != before_chats || host.transcripts.len() != before_tr {
        let _ = save_remote_cache_locked(path, &mut cache);
    }
}

fn cache_rename_thread(cache_path: Option<&Path>, device_id: &str, chat_path: &str, title: &str) {
    let Some(path) = cache_path else {
        return;
    };
    let _guard = REMOTE_CACHE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut cache = load_remote_cache_locked(path);
    let Some(host) = cache.hosts.get_mut(device_id) else {
        return;
    };
    let mut changed = false;
    for chat in &mut host.chats {
        if chat.path.eq_ignore_ascii_case(chat_path) {
            chat.name = title.to_owned();
            changed = true;
        }
    }
    for tr in host.transcripts.values_mut() {
        if tr.path.eq_ignore_ascii_case(chat_path)
            && let Some(ref mut chat) = tr.chat
        {
            chat.name = title.to_owned();
            changed = true;
        }
    }
    if changed {
        let _ = save_remote_cache_locked(path, &mut cache);
    }
}

/// Purges all cached remote-thread overview and transcript entries for `device_id` (and any
/// published devices relayed through it) when the device is unpaired/removed.
pub(crate) fn purge_remote_threads_cache_for_device(cache_path: Option<&Path>, device_id: &str) {
    let trimmed = device_id.trim();
    if trimmed.is_empty() {
        return;
    }
    let Some(path) = cache_path else {
        return;
    };
    if !path.exists() {
        return;
    }
    let _guard = REMOTE_CACHE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut cache = load_remote_cache_locked(path);
    let prefix = format!("{trimmed}{RELAYED_ID_SEPARATOR}");
    let before = cache.hosts.len();
    cache.hosts.retain(|k, entry| {
        k != trimmed && !k.starts_with(&prefix) && entry.via_device_id.as_deref() != Some(trimmed)
    });
    if cache.hosts.len() != before {
        let _ = save_remote_cache_locked(path, &mut cache);
    }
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

/// Why a POST has no answer.
enum PostFailure {
    /// The connection was not made: the host has nothing of it.
    NotReached(String),
    /// It was, and no answer came whole: the host may have done what was asked.
    Lost(String),
    /// An answer that is not taken (a redirect, one too large).
    BadAnswer(String),
}

impl PostFailure {
    fn of(error: tauri_plugin_http::reqwest::Error) -> Self {
        let not_reached = error.is_connect() || error.is_builder();
        let why = error.without_url().to_string();
        if not_reached {
            Self::NotReached(why)
        } else {
            Self::Lost(why)
        }
    }
}

async fn post_json(
    client: &tauri_plugin_http::reqwest::Client,
    url: &str,
    token: &str,
    body: &Value,
    timeout_secs: u64,
) -> Result<(u16, Vec<u8>), PostFailure> {
    let mut req = client
        .post(url)
        .header("Accept", "application/json")
        .header("Content-Type", "application/json")
        .body(body.to_string())
        .timeout(Duration::from_secs(timeout_secs));
    if !token.trim().is_empty() {
        req = req.header("Authorization", format!("Bearer {}", token.trim()));
    }
    let mut resp = req.send().await.map_err(PostFailure::of)?;
    let status = resp.status().as_u16();
    if (300..400).contains(&status) {
        return Err(PostFailure::BadAnswer(format!(
            "Refused HTTP {status} redirect from remote host"
        )));
    }
    let mut out = Vec::new();
    while let Some(chunk) = resp.chunk().await.map_err(PostFailure::of)? {
        if out.len().saturating_add(chunk.len()) > REMOTE_HTTP_MAX_BODY_BYTES {
            return Err(PostFailure::BadAnswer(
                "Remote host response exceeded maximum size".to_owned(),
            ));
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
    post_json(client, url, token, body, timeout_secs)
        .await
        .map_err(|failure| match failure {
            PostFailure::NotReached(why) | PostFailure::Lost(why) | PostFailure::BadAnswer(why) => {
                why
            }
        })
}

async fn http_delete_bounded(
    client: &tauri_plugin_http::reqwest::Client,
    url: &str,
    token: &str,
    timeout_secs: u64,
) -> Result<(u16, Vec<u8>), String> {
    let mut req = client
        .delete(url)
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
        .map(|(idx, m)| {
            let role = match m.role {
                ChatRole::User => "user",
                ChatRole::Assistant => "assistant",
            };
            let timestamp = m
                .time
                .map(|dt| format!("{:02}:{:02}", dt.hour(), dt.minute()))
                .unwrap_or_default();
            remote_thread_message(format!("remote-msg-{}", idx + 1), role, &m.text, timestamp)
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
        via_device_id: None,
        via_name: None,
        kind: None,
        connection: None,
        last_seen: None,
        can_steer: None,
        can_start: None,
        cached: false,
        last_synced_at: None,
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

/// The conversation the interface shows in full: of a host's own app, or of a device that
/// publishes through a host.
#[derive(Debug, Clone, PartialEq, Eq)]
struct RemoteWatch {
    host_id: String,
    relay: Option<String>,
    path: String,
}

impl RemoteWatch {
    fn new(device_id: Option<&str>, path: Option<&str>) -> Option<Self> {
        let path = path.map(str::trim).filter(|p| is_remote_chat_path(p))?;
        let (host_id, relay) = split_remote_device_id(device_id?).ok()?;
        Some(Self {
            host_id: host_id.to_owned(),
            relay: relay.map(str::to_owned),
            path: path.to_owned(),
        })
    }

    /// The watched conversation of `host_id`'s own app.
    fn on_host(&self, host_id: &str) -> Option<String> {
        (self.host_id == host_id && self.relay.is_none()).then(|| self.path.clone())
    }

    /// The watched conversation of a device that publishes through `host_id`: `(device, path)`.
    fn published_on(&self, host_id: &str) -> Option<(String, String)> {
        if self.host_id != host_id {
            return None;
        }
        self.relay
            .as_ref()
            .map(|device| (device.clone(), self.path.clone()))
    }
}

/// A paired host and, after it, the devices that publish through it (a host that lists them:
/// GET info's feature `devices`).
async fn fetch_host_with_published(
    dev: PersistedAcpDevice,
    watch: Option<RemoteWatch>,
) -> Vec<RemoteHostStateDto> {
    let host_watch = watch.as_ref().and_then(|w| w.on_host(&dev.id));
    let state = fetch_single_host_overview(dev.clone(), host_watch).await;
    let lists_devices = state.online && state.features.iter().any(|f| f == DEVICES_FEATURE);
    let mut out = vec![state];
    if lists_devices {
        let followed = watch.as_ref().and_then(|w| w.published_on(&dev.id));
        out.extend(fetch_published_devices(&dev, followed).await);
    }
    out
}

/// The devices that publish through `host` (`GET devices`), each with its conversations as the
/// host keeps them (`GET chats?device=<id>`): not the host itself, not this device (the host's
/// `you`), not one this device may not see. `followed`: the device and conversation shown in
/// full here, whose details that device then publishes.
async fn fetch_published_devices(
    host: &PersistedAcpDevice,
    followed: Option<(String, String)>,
) -> Vec<RemoteHostStateDto> {
    let Ok(client) = build_no_redirect_http_client(4, DEFAULT_OVERVIEW_TIMEOUT_SECS) else {
        return Vec::new();
    };
    let devices_url = endpoint_url(&host.url, "devices");
    let Ok((200, body)) = http_get_bounded(
        &client,
        &devices_url,
        &host.token,
        DEFAULT_OVERVIEW_TIMEOUT_SECS,
    )
    .await
    else {
        return Vec::new();
    };
    let Ok(QtValue::Object(listed)) = parse_qt_json(&body) else {
        return Vec::new();
    };
    let listed = RemoteDevices::from_json(&listed);
    let now = current_utc_ms();

    let mut out = Vec::new();
    for device in listed.devices {
        if device.id == "host" || device.id == listed.you || !device.scopes.contains(Scope::See) {
            continue;
        }
        let target = RemoteTarget {
            host: host.clone(),
            relay: Some(device.id.clone()),
        };
        let mut state = RemoteHostStateDto {
            device_id: target.device_id(),
            name: if device.name.is_empty() {
                device.id.clone()
            } else {
                device.name.clone()
            },
            host: host.host.clone(),
            url: String::new(),
            online: false,
            app_available: true,
            features: device.features.clone(),
            revision: 0,
            chats: Vec::new(),
            detail: None,
            agents: Vec::new(),
            projects: Vec::new(),
            error: None,
            via_device_id: Some(host.id.clone()),
            via_name: Some(host.name.clone()),
            kind: Some(device_kind_name(device.kind).to_owned()),
            connection: Some(
                connection_name(connection_of(device.last_seen, device.active, now)).to_owned(),
            ),
            last_seen: device.last_seen.map(iso_ms),
            can_steer: Some(device.scopes.contains(Scope::Steer)),
            can_start: Some(device.scopes.contains(Scope::Start)),
            cached: false,
            last_synced_at: None,
        };

        let mut chats_ep = "chats?since=-1&wait=0".to_owned();
        if let Some((_, path)) = followed.as_ref().filter(|(id, _)| *id == device.id) {
            chats_ep.push_str("&path=");
            chats_ep.push_str(&percent_encoded(path));
        }
        let chats_url = endpoint_url(&host.url, &target.chats_endpoint(chats_ep));
        match http_get_bounded(
            &client,
            &chats_url,
            &host.token,
            DEFAULT_OVERVIEW_TIMEOUT_SECS,
        )
        .await
        {
            Ok((200, body)) => match parse_remote_chats_bytes(&body) {
                Ok(rc) => {
                    state.online = true;
                    state.revision = rc.revision;
                    state.chats = rc
                        .chats
                        .into_iter()
                        .map(RemoteThreadSummaryDto::from)
                        .collect();
                    state.detail = rc.detail.map(RemoteThreadDetailDto::from);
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
                Err(err) => state.error = Some(err),
            },
            // Unpaired on the host, or not allowed any more, between the two answers.
            Ok((403 | 404, _)) => continue,
            Ok((status, body)) => {
                let (_code, msg) = extract_api_error_message(status, &body);
                state.error = Some(msg);
            }
            Err(err) => state.error = Some(err),
        }
        out.push(state);
    }
    out
}

const AUTO_AGENT_PRIORITY: &[&str] = &["claude", "codex", "opencode", "antigravity", "gemini"];
const MAX_HANDOFF_CONTEXT_CHARS: usize = 6000;
const MAX_HANDOFF_MESSAGE_CHARS: usize = 1200;
const NO_INSTALLED_ACP_SETUP_REASON: &str = "No installed ACP agent detected. Install Claude Code, Codex, OpenCode, or Antigravity, add a custom ACP agent, or connect a remote computer.";

fn is_scratch_project_label(project: &str) -> bool {
    let trimmed = project.trim();
    trimmed.eq_ignore_ascii_case("scratch")
        || trimmed.eq_ignore_ascii_case("no project")
        || trimmed.eq_ignore_ascii_case("no project (scratch)")
        || trimmed.eq_ignore_ascii_case("bez projektu")
        || trimmed.eq_ignore_ascii_case("bez projektu (scratch)")
        || trimmed.eq_ignore_ascii_case("ohne projekt")
        || trimmed.eq_ignore_ascii_case("ohne projekt (scratch)")
}

/// Converts a thread title or prompt into a clean ASCII branch/folder slug, folding Polish
/// diacritics (`ąćęłńóśźż` → `acelnoszz`) via `brulion_acp::project_slug`.
fn slugify_thread_title(raw: &str) -> String {
    let first = first_line_trimmed(raw, 120);
    if !first.chars().any(char::is_alphanumeric) {
        return "thread".to_owned();
    }
    project_slug(&first)
}

/// Validates a user-supplied base branch or git revision before passing it to `git worktree add`,
/// blocking flag injection (`-evil`), NUL/control bytes, traversal (`..`), and invalid ref syntax.
fn validate_base_branch_ref(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Base branch must not be empty".to_owned());
    }
    if trimmed.starts_with('-')
        || trimmed.contains('\0')
        || trimmed.contains("..")
        || trimmed.contains("@{")
        || !is_safe_revision(trimmed)
    {
        return Err(format!("Invalid base branch reference '{trimmed}'"));
    }
    if trimmed != "HEAD" && !is_valid_branch_name(trimmed) {
        return Err(format!("Invalid base branch name '{trimmed}'"));
    }
    Ok(trimmed.to_owned())
}

fn today_iso_date() -> String {
    let local = jiff::tz::TimeZone::system().to_datetime(jiff::Timestamp::now());
    format!(
        "{:04}-{:02}-{:02}",
        local.year(),
        local.month(),
        local.day()
    )
}

fn read_active_vault_path_from_backend<R: Runtime>(app: &AppHandle<R>) -> Option<String> {
    app.try_state::<Mutex<AppBackend>>().and_then(|state| {
        let backend = state.lock().unwrap_or_else(|e| e.into_inner());
        backend.active_vault_path().map(str::to_owned)
    })
}

fn detect_git_current_branch(dir: &Path) -> Option<String> {
    let out = std::process::Command::new("git")
        .args(["rev-parse", "--abbrev-ref", "HEAD"])
        .current_dir(dir)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let branch = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    if branch.is_empty() || branch == "HEAD" {
        None
    } else {
        Some(branch)
    }
}

fn list_local_git_branches(repo_root: &Path) -> HashSet<String> {
    let Ok(out) = std::process::Command::new("git")
        .args(["for-each-ref", "--format=%(refname:short)", "refs/heads/"])
        .current_dir(repo_root)
        .output()
    else {
        return HashSet::new();
    };
    if !out.status.success() {
        return HashSet::new();
    }
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Automatically creates an isolated git worktree under `<worktrees_root>/<project_slug>/<slug>`
/// with a free `brulion/<slug>` branch (deduplicated `-2`, `-3`, ...).
fn create_auto_worktree_in_root(
    repo_root: &Path,
    worktrees_root: &Path,
    project_id_or_name: &str,
    prompt_or_title: &str,
    base_branch: Option<&str>,
) -> Result<(String, String), String> {
    let validated_base = base_branch
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(validate_base_branch_ref)
        .transpose()?;

    let proj_slug = project_slug(project_id_or_name);
    let base_slug = slugify_thread_title(prompt_or_title);
    let proj_dir = worktrees_root.join(&proj_slug);
    std::fs::create_dir_all(&proj_dir).map_err(|e| {
        format!(
            "Failed to create worktrees directory '{}': {e}",
            proj_dir.display()
        )
    })?;

    let existing_branches = list_local_git_branches(repo_root);
    let mut candidate_slug = base_slug.clone();
    let mut folder = proj_dir.join(&candidate_slug);
    let mut branch = format!("brulion/{candidate_slug}");
    let mut suffix = 2usize;
    while folder.exists() || existing_branches.contains(&branch) || !is_valid_branch_name(&branch) {
        if suffix > 500 {
            return Err("Could not allocate a unique worktree folder and branch name".to_owned());
        }
        candidate_slug = format!("{base_slug}-{suffix}");
        folder = proj_dir.join(&candidate_slug);
        branch = format!("brulion/{candidate_slug}");
        suffix += 1;
    }

    let folder_str = folder.to_string_lossy().into_owned();
    let mut cmd = std::process::Command::new("git");
    cmd.current_dir(repo_root)
        .args(["worktree", "add", "-b", &branch, "--", &folder_str]);
    if let Some(ref base) = validated_base {
        cmd.arg(base);
    }
    let output = cmd
        .output()
        .map_err(|e| format!("Failed to invoke git worktree add: {e}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        let stdout = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        let detail = if !stderr.is_empty() { stderr } else { stdout };
        return Err(format!("git worktree add failed: {detail}"));
    }
    Ok((folder_str, branch))
}

/// Automatically creates a dedicated scratch folder `<scratch_root>/<date_prefix>-<slug>`
/// (deduplicated `-2`, `-3`, ...).
fn create_scratch_dir_in_root(
    scratch_root: &Path,
    date_prefix: &str,
    prompt_or_title: &str,
) -> Result<String, String> {
    std::fs::create_dir_all(scratch_root).map_err(|e| {
        format!(
            "Failed to create scratch root '{}': {e}",
            scratch_root.display()
        )
    })?;
    let base_slug = slugify_thread_title(prompt_or_title);
    let clean_date = date_prefix.trim();
    let base_name = if clean_date.is_empty() {
        base_slug
    } else {
        format!("{clean_date}-{base_slug}")
    };
    let mut candidate = base_name.clone();
    let mut target = scratch_root.join(&candidate);
    let mut suffix = 2usize;
    while target.exists() {
        if suffix > 500 {
            return Err("Could not allocate a unique scratch folder".to_owned());
        }
        candidate = format!("{base_name}-{suffix}");
        target = scratch_root.join(&candidate);
        suffix += 1;
    }
    std::fs::create_dir_all(&target).map_err(|e| {
        format!(
            "Failed to create scratch folder '{}': {e}",
            target.display()
        )
    })?;
    Ok(target.to_string_lossy().into_owned())
}

fn truncate_chars_utf8(text: &str, max_chars: usize) -> String {
    let mut chars = text.chars();
    let collected: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{collected}…")
    } else {
        collected
    }
}

/// Builds a concise, UTF-8-safe handoff summary of recent turns when starting a fresh ACP session
/// on an existing thread (e.g. after switching agents, toggling Notes access, or when resume is
/// unavailable).
fn build_handoff_context(thread: &AgentThread) -> Option<String> {
    let non_empty: Vec<_> = thread
        .messages
        .iter()
        .filter(|m| !m.text.trim().is_empty())
        .collect();
    if non_empty.is_empty() {
        return None;
    }
    let header = format!(
        "[Conversation handoff from previous session in thread \"{}\"]\nContinue naturally using this recent conversation context:\n",
        truncate_chars_utf8(thread.title.trim(), 120)
    );
    let budget = MAX_HANDOFF_CONTEXT_CHARS.saturating_sub(header.chars().count());
    let mut entries = Vec::new();
    let mut used = 0usize;
    for msg in non_empty.into_iter().rev() {
        let role = match msg.role {
            AgentMessageRole::User => "USER",
            AgentMessageRole::Assistant => "ASSISTANT",
        };
        let body = truncate_chars_utf8(msg.text.trim(), MAX_HANDOFF_MESSAGE_CHARS);
        let entry = format!("{role}: {body}\n");
        let entry_chars = entry.chars().count();
        if used + entry_chars > budget {
            if entries.is_empty() && budget > 16 {
                entries.push(truncate_chars_utf8(&entry, budget.saturating_sub(1)));
            }
            break;
        }
        used += entry_chars;
        entries.push(entry);
    }
    entries.reverse();
    let mut out = header;
    for entry in entries {
        out.push_str(&entry);
    }
    Some(truncate_chars_utf8(
        out.trim_end(),
        MAX_HANDOFF_CONTEXT_CHARS,
    ))
}

/// Builds a concise, UTF-8-safe delegation briefing from a parent thread (optionally truncated at
/// `from_message_id`) for a delegated child ACP agent thread.
fn build_delegation_context(parent: &AgentThread, from_message_id: Option<&str>) -> Option<String> {
    let trimmed_mid = from_message_id.map(str::trim).filter(|s| !s.is_empty());
    let slice = match trimmed_mid.and_then(|mid| parent.messages.iter().position(|m| m.id == mid)) {
        Some(idx) => &parent.messages[..=idx],
        None => &parent.messages[..],
    };
    let header = format!(
        "[Delegated task from parent thread \"{}\" (project: {})]\nYou have been delegated a focused subtask from the parent conversation below:\n",
        truncate_chars_utf8(parent.title.trim(), 120),
        truncate_chars_utf8(parent.project.trim(), 80),
    );
    let non_empty: Vec<_> = slice.iter().filter(|m| !m.text.trim().is_empty()).collect();
    if non_empty.is_empty() {
        return Some(header.trim_end().to_owned());
    }
    let budget = MAX_HANDOFF_CONTEXT_CHARS.saturating_sub(header.chars().count());
    let mut entries = Vec::new();
    let mut used = 0usize;
    for msg in non_empty.into_iter().rev() {
        let role = match msg.role {
            AgentMessageRole::User => "USER",
            AgentMessageRole::Assistant => "ASSISTANT",
        };
        let body = truncate_chars_utf8(msg.text.trim(), MAX_HANDOFF_MESSAGE_CHARS);
        let entry = format!("{role}: {body}\n");
        let entry_chars = entry.chars().count();
        if used + entry_chars > budget {
            if entries.is_empty() && budget > 16 {
                entries.push(truncate_chars_utf8(&entry, budget.saturating_sub(1)));
            }
            break;
        }
        used += entry_chars;
        entries.push(entry);
    }
    entries.reverse();
    let mut out = header;
    for entry in entries {
        out.push_str(&entry);
    }
    Some(truncate_chars_utf8(
        out.trim_end(),
        MAX_HANDOFF_CONTEXT_CHARS,
    ))
}

/// Resolves effective `(mode, notes_access)` for a thread send.
/// - Notes mode defaults `notes_access = true`.
/// - T3Code (`build` / `plan`) mode defaults `notes_access = false` (strict Notes MCP isolation),
///   unless explicitly enabled (`notes_access = Some(true)` or saved on the thread).
fn resolve_effective_mode_and_notes_access(
    explicit_mode: Option<&str>,
    explicit_notes_access: Option<bool>,
    explicit_project: Option<&str>,
    saved: Option<&AgentThread>,
) -> (&'static str, bool) {
    let project_for_mode = explicit_project
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| {
            saved
                .map(|t| t.project.as_str())
                .filter(|s| !s.trim().is_empty())
        })
        .unwrap_or("");

    let effective_mode = explicit_mode
        .map(str::trim)
        .and_then(|m| {
            if m.eq_ignore_ascii_case("notes") {
                Some("notes")
            } else if m.eq_ignore_ascii_case("plan") {
                Some("plan")
            } else if m.eq_ignore_ascii_case("build") {
                Some("build")
            } else {
                None
            }
        })
        .or_else(|| {
            saved.map(|t| match t.mode {
                AgentMode::Notes => "notes",
                AgentMode::Plan => "plan",
                AgentMode::Build => "build",
            })
        })
        .unwrap_or_else(|| {
            if is_notes_project_label(project_for_mode) {
                "notes"
            } else {
                "build"
            }
        });

    let effective_notes_access = explicit_notes_access
        .or_else(|| saved.and_then(|t| t.notes_access))
        .unwrap_or(effective_mode == "notes");

    (effective_mode, effective_notes_access)
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ResolvedAgentChoice {
    agent_id: String,
    agent_name: String,
    /// `true` when explicitly selected by `agent_id` or an ACP-matching `model` hint.
    explicit: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum AgentResolutionOutcome {
    Selected(ResolvedAgentChoice),
    NeedsSetup(String),
    NoneAvailable,
}

fn find_discovered_agent<'a>(
    discovered: &'a [AcpAgentInfoDto],
    query: &str,
) -> Option<&'a AcpAgentInfoDto> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return None;
    }
    let bare = trimmed.strip_prefix("acp:").unwrap_or(trimmed).trim();
    if bare.is_empty() {
        return None;
    }
    discovered.iter().find(|a| {
        a.id.eq_ignore_ascii_case(bare)
            || a.name.eq_ignore_ascii_case(bare)
            || a.name.eq_ignore_ascii_case(trimmed)
    })
}

/// Resolves the target ACP agent according to orchestrator priority:
/// explicit `agent_id` -> `model` matching a discovered ACP agent (stripping `acp:`) ->
/// saved thread's `acp_agent_id` -> auto-select in priority order
/// `["claude", "codex", "opencode", "antigravity", "gemini"]`, then any other installed custom agent.
fn resolve_target_acp_agent(
    discovered: &[AcpAgentInfoDto],
    explicit_agent_id: Option<&str>,
    model_hint: Option<&str>,
    saved_agent_id: Option<&str>,
    target_device_id: Option<&str>,
    allow_auto_select: bool,
) -> AgentResolutionOutcome {
    let is_remote = target_device_id
        .map(str::trim)
        .is_some_and(|s| !s.is_empty());

    // 1. Explicit agent_id.
    if let Some(raw_id) = explicit_agent_id.map(str::trim).filter(|s| !s.is_empty()) {
        let bare = raw_id.strip_prefix("acp:").unwrap_or(raw_id).trim();
        if is_remote {
            let name = find_discovered_agent(discovered, bare)
                .map(|a| a.name.clone())
                .unwrap_or_else(|| bare.to_owned());
            return AgentResolutionOutcome::Selected(ResolvedAgentChoice {
                agent_id: bare.to_owned(),
                agent_name: name,
                explicit: true,
            });
        }
        if let Some(found) = find_discovered_agent(discovered, bare) {
            if found.installed {
                return AgentResolutionOutcome::Selected(ResolvedAgentChoice {
                    agent_id: found.id.clone(),
                    agent_name: found.name.clone(),
                    explicit: true,
                });
            }
            return AgentResolutionOutcome::NeedsSetup(format!(
                "ACP agent '{}' ({}) is not installed on PATH. Install it, choose another installed ACP agent, or connect a remote computer.",
                found.name, found.command
            ));
        }
        return AgentResolutionOutcome::Selected(ResolvedAgentChoice {
            agent_id: bare.to_owned(),
            agent_name: bare.to_owned(),
            explicit: true,
        });
    }

    // 2. Match model hint against discovered ACP agent ids/names (strip `acp:` prefix).
    if let Some(raw_model) = model_hint.map(str::trim).filter(|s| !s.is_empty()) {
        let bare = raw_model.strip_prefix("acp:").unwrap_or(raw_model).trim();
        if let Some(found) = find_discovered_agent(discovered, bare)
            && (found.installed || is_remote)
        {
            return AgentResolutionOutcome::Selected(ResolvedAgentChoice {
                agent_id: found.id.clone(),
                agent_name: found.name.clone(),
                explicit: true,
            });
        }
        if is_remote && raw_model.starts_with("acp:") && !bare.is_empty() {
            return AgentResolutionOutcome::Selected(ResolvedAgentChoice {
                agent_id: bare.to_owned(),
                agent_name: bare.to_owned(),
                explicit: true,
            });
        }
    }

    // 3. Saved thread's persisted `acp_agent_id`.
    if let Some(saved_id) = saved_agent_id.map(str::trim).filter(|s| !s.is_empty()) {
        let bare = saved_id.strip_prefix("acp:").unwrap_or(saved_id).trim();
        if is_remote {
            let name = find_discovered_agent(discovered, bare)
                .map(|a| a.name.clone())
                .unwrap_or_else(|| bare.to_owned());
            return AgentResolutionOutcome::Selected(ResolvedAgentChoice {
                agent_id: bare.to_owned(),
                agent_name: name,
                explicit: false,
            });
        }
        if let Some(found) = find_discovered_agent(discovered, bare)
            && found.installed
        {
            return AgentResolutionOutcome::Selected(ResolvedAgentChoice {
                agent_id: found.id.clone(),
                agent_name: found.name.clone(),
                explicit: false,
            });
        }
    }

    // 4. Auto-select when permitted.
    if !allow_auto_select {
        return AgentResolutionOutcome::NoneAvailable;
    }
    if is_remote {
        return AgentResolutionOutcome::Selected(ResolvedAgentChoice {
            agent_id: String::new(),
            agent_name: "ACP".to_owned(),
            explicit: false,
        });
    }
    for prio in AUTO_AGENT_PRIORITY {
        if let Some(found) = discovered
            .iter()
            .find(|a| a.id.eq_ignore_ascii_case(prio) && a.installed)
        {
            return AgentResolutionOutcome::Selected(ResolvedAgentChoice {
                agent_id: found.id.clone(),
                agent_name: found.name.clone(),
                explicit: false,
            });
        }
    }
    if let Some(custom) = discovered.iter().find(|a| a.installed) {
        return AgentResolutionOutcome::Selected(ResolvedAgentChoice {
            agent_id: custom.id.clone(),
            agent_name: custom.name.clone(),
            explicit: false,
        });
    }
    AgentResolutionOutcome::NeedsSetup(NO_INSTALLED_ACP_SETUP_REASON.to_owned())
}

/// Checks whether an existing live ACP session's Notes MCP access conflicts with `desired`.
/// Always flags a mismatch when the live session actually has Notes MCP attached while `desired`
/// is `false` (strict isolation).
fn session_notes_mismatch(
    actual_session_notes: bool,
    link_requested_notes: Option<bool>,
    desired_notes_access: bool,
) -> bool {
    let effective = link_requested_notes.unwrap_or(actual_session_notes);
    effective != desired_notes_access || (actual_session_notes && !desired_notes_access)
}

/// Resolved execution workspace for a new or restarted ACP session.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ResolvedThreadWorkspace {
    working_dir: String,
    worktree_path: Option<String>,
    branch: Option<String>,
    env_mode: String,
    project_slug: String,
    project_label: Option<String>,
    /// Newly created git worktree `(repo_root, worktree_dir, branch)` that must be rolled back
    /// if session startup or thread persistence fails.
    created_worktree: Option<(String, String, String)>,
    /// Newly created scratch directory that must be rolled back on startup/persistence failure.
    created_scratch_dir: Option<String>,
}

/// Removes a newly created git worktree (and its newly allocated branch) or scratch folder when
/// session startup or thread persistence fails. Never touches reused existing workspaces.
fn cleanup_created_workspace(workspace: &ResolvedThreadWorkspace) {
    if let Some((repo_root, wt_dir, branch)) = &workspace.created_worktree {
        let _ = std::process::Command::new("git")
            .current_dir(repo_root)
            .args(["worktree", "remove", "--force", "--", wt_dir])
            .output();
        if Path::new(wt_dir).exists() {
            let _ = std::fs::remove_dir_all(wt_dir);
            let _ = std::process::Command::new("git")
                .current_dir(repo_root)
                .args(["worktree", "prune"])
                .output();
        }
        if !branch.trim().is_empty() {
            let _ = std::process::Command::new("git")
                .current_dir(repo_root)
                .args(["branch", "-D", "--", branch])
                .output();
        }
    }
    if let Some(scratch_dir) = &workspace.created_scratch_dir {
        let _ = std::fs::remove_dir_all(scratch_dir);
    }
}

/// Extracts current string and boolean ACP session options from `session_info` so they can be
/// re-applied across a session restart (e.g. toggling `notes_access`).
fn extract_initial_config_from_session_info(
    info: Option<&AcpSessionInfoDto>,
) -> (BTreeMap<String, String>, BTreeMap<String, bool>) {
    let mut str_cfg = BTreeMap::new();
    let mut bool_cfg = BTreeMap::new();
    let Some(info) = info else {
        return (str_cfg, bool_cfg);
    };
    for opt in &info.options {
        let id = opt.id.trim();
        if id.is_empty() {
            continue;
        }
        if opt.boolean {
            if let Some(b) = opt.current_value.as_bool() {
                bool_cfg.insert(id.to_owned(), b);
            } else if let Some(s) = opt.current_value.as_str() {
                let low = s.trim().to_ascii_lowercase();
                if low == "true" {
                    bool_cfg.insert(id.to_owned(), true);
                } else if low == "false" {
                    bool_cfg.insert(id.to_owned(), false);
                }
            }
        } else if let Some(s) = opt.current_value.as_str() {
            let val = s.trim();
            if !val.is_empty() {
                str_cfg.insert(id.to_owned(), val.to_owned());
            }
        } else if let Some(n) = opt.current_value.as_i64() {
            str_cfg.insert(id.to_owned(), n.to_string());
        } else if let Some(n) = opt.current_value.as_u64() {
            str_cfg.insert(id.to_owned(), n.to_string());
        }
    }
    (str_cfg, bool_cfg)
}

#[allow(clippy::too_many_arguments)]
fn resolve_thread_workspace_in_roots(
    saved: Option<&AgentThread>,
    project_input: &str,
    resolved_code_proj: Option<(&str, &str, &str)>,
    requested_env_mode: Option<&str>,
    base_branch: Option<&str>,
    prompt_or_title: &str,
    target_device_id: Option<&str>,
    effective_mode: &str,
    active_vault_path: Option<&str>,
    worktrees_root: &Path,
    scratch_root: &Path,
    date_prefix: &str,
) -> Result<ResolvedThreadWorkspace, String> {
    let is_remote = target_device_id
        .map(str::trim)
        .is_some_and(|s| !s.is_empty());
    let req_env = requested_env_mode
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| {
            saved
                .and_then(|t| t.env_mode.as_deref())
                .map(str::trim)
                .filter(|s| !s.is_empty())
        });
    let is_scratch = req_env.is_some_and(|e| e.eq_ignore_ascii_case("scratch"))
        || is_scratch_project_label(project_input);

    if is_remote {
        let env_mode = req_env.map(str::to_ascii_lowercase).unwrap_or_else(|| {
            if is_scratch {
                "scratch".to_owned()
            } else if effective_mode == "notes" {
                "notes".to_owned()
            } else {
                "local".to_owned()
            }
        });
        let proj_trimmed = project_input.trim();
        let (remote_project_slug, proj_label) = if is_scratch {
            (SCRATCH_PROJECT.to_owned(), Some("scratch".to_owned()))
        } else if is_notes_project_label(proj_trimmed) {
            (String::new(), None)
        } else if let Some((slug, name, _)) = resolved_code_proj {
            (slug.to_owned(), Some(name.to_owned()))
        } else {
            let slug = if is_project_id(proj_trimmed) {
                proj_trimmed.to_owned()
            } else {
                project_slug(proj_trimmed)
            };
            (slug, Some(proj_trimmed.to_owned()))
        };
        let remote_worktree = saved
            .and_then(|t| t.worktree_path.as_deref())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        let remote_branch = base_branch
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .or_else(|| saved.and_then(|t| t.branch.clone()));
        return Ok(ResolvedThreadWorkspace {
            working_dir: remote_worktree.clone().unwrap_or_default(),
            worktree_path: remote_worktree,
            branch: remote_branch,
            env_mode,
            project_slug: remote_project_slug,
            project_label: proj_label,
            created_worktree: None,
            created_scratch_dir: None,
        });
    }

    // 1. Reuse an existing saved worktree/scratch folder if it still exists on disk.
    if let Some(existing_wt) = saved
        .and_then(|t| t.worktree_path.as_deref())
        .map(str::trim)
        .filter(|p| !p.is_empty() && Path::new(p).is_dir())
    {
        let branch = saved
            .and_then(|t| t.branch.clone())
            .filter(|b| !b.trim().is_empty())
            .or_else(|| detect_git_current_branch(Path::new(existing_wt)));
        let env_mode = req_env.map(str::to_ascii_lowercase).unwrap_or_else(|| {
            if is_scratch {
                "scratch".to_owned()
            } else {
                "worktree".to_owned()
            }
        });
        let (proj_slug, proj_label) = match resolved_code_proj {
            Some((slug, name, _)) => (slug.to_owned(), Some(name.to_owned())),
            None => (
                if is_scratch {
                    "scratch".to_owned()
                } else {
                    String::new()
                },
                (!project_input.trim().is_empty()).then(|| project_input.trim().to_owned()),
            ),
        };
        return Ok(ResolvedThreadWorkspace {
            working_dir: existing_wt.to_owned(),
            worktree_path: Some(existing_wt.to_owned()),
            branch,
            env_mode,
            project_slug: proj_slug,
            project_label: proj_label,
            created_worktree: None,
            created_scratch_dir: None,
        });
    }

    // 2. Scratch folder mode (`env_mode == "scratch"` or project is `"scratch"` / `"No project"`).
    if is_scratch {
        let scratch_dir = create_scratch_dir_in_root(scratch_root, date_prefix, prompt_or_title)?;
        return Ok(ResolvedThreadWorkspace {
            working_dir: scratch_dir.clone(),
            worktree_path: Some(scratch_dir.clone()),
            branch: None,
            env_mode: "scratch".to_owned(),
            project_slug: "scratch".to_owned(),
            project_label: Some("scratch".to_owned()),
            created_worktree: None,
            created_scratch_dir: Some(scratch_dir),
        });
    }

    // 3. Registered local Code project (worktree or local root).
    if let Some((proj_slug, proj_name, proj_path)) = resolved_code_proj {
        if req_env.is_some_and(|e| e.eq_ignore_ascii_case("worktree")) {
            let (wt_folder, wt_branch) = create_auto_worktree_in_root(
                Path::new(proj_path),
                worktrees_root,
                proj_slug,
                prompt_or_title,
                base_branch,
            )?;
            return Ok(ResolvedThreadWorkspace {
                working_dir: wt_folder.clone(),
                worktree_path: Some(wt_folder.clone()),
                branch: Some(wt_branch.clone()),
                env_mode: "worktree".to_owned(),
                project_slug: proj_slug.to_owned(),
                project_label: Some(proj_name.to_owned()),
                created_worktree: Some((proj_path.to_owned(), wt_folder, wt_branch)),
                created_scratch_dir: None,
            });
        }
        let branch = detect_git_current_branch(Path::new(proj_path));
        return Ok(ResolvedThreadWorkspace {
            working_dir: proj_path.to_owned(),
            worktree_path: None,
            branch,
            env_mode: "local".to_owned(),
            project_slug: proj_slug.to_owned(),
            project_label: Some(proj_name.to_owned()),
            created_worktree: None,
            created_scratch_dir: None,
        });
    }

    // 4. Notes mode (active vault directory, falling back to current working directory).
    let vault_cwd = active_vault_path
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .or_else(|| {
            std::env::current_dir()
                .ok()
                .map(|p| p.to_string_lossy().into_owned())
        })
        .unwrap_or_else(|| ".".to_owned());

    Ok(ResolvedThreadWorkspace {
        working_dir: vault_cwd,
        worktree_path: None,
        branch: None,
        env_mode: "notes".to_owned(),
        project_slug: String::new(),
        project_label: None,
        created_worktree: None,
        created_scratch_dir: None,
    })
}

/// Live ACP session metadata linked to a local Agents view thread (`acp_thread_session`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes_access: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub working_dir: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worktree_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub acp_session_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_info: Option<AcpSessionInfoDto>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub queued_prompts: Vec<String>,
    #[serde(default)]
    pub queue_held: bool,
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
            notes_access: None,
            working_dir: None,
            worktree_path: None,
            branch: None,
            acp_session_id: None,
            session_info: None,
            queued_prompts: Vec::new(),
            queue_held: false,
        }
    }

    fn unlinked_with_saved(saved: Option<&AgentThread>) -> Self {
        let mut dto = Self::unlinked();
        if let Some(t) = saved {
            dto.thread_id = Some(t.id.clone());
            dto.notes_access = t.notes_access;
            dto.worktree_path = t.worktree_path.clone();
            dto.branch = t.branch.clone();
            dto.acp_session_id = t.acp_session_id.clone();
        }
        dto
    }
}

/// Result of routing a thread composer prompt to an ACP session (`acp_thread_send`,
/// `acp_thread_delegate`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes_access: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub working_dir: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worktree_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub env_mode: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub acp_session_id: Option<String>,
    #[serde(default)]
    pub queued: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub queued_prompts: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_info: Option<AcpSessionInfoDto>,
    #[serde(default)]
    pub needs_acp_setup: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub setup_reason: Option<String>,
    /// The agent runs on a paired computer, which may not have the message yet:
    /// `acp_message_delivery` tells what became of it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delivery_id: Option<String>,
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
            notes_access: None,
            working_dir: None,
            worktree_path: None,
            branch: None,
            env_mode: None,
            acp_session_id: None,
            queued: false,
            queued_prompts: Vec::new(),
            session_info: None,
            needs_acp_setup: false,
            setup_reason: None,
            delivery_id: None,
        }
    }

    fn needs_setup(reason: String) -> Self {
        Self {
            needs_acp_setup: true,
            setup_reason: Some(reason),
            delivery_id: None,
            ..Self::unrouted()
        }
    }
}

/// Result of toggling vault Notes MCP access on a thread (`acp_thread_set_notes_access`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AcpThreadNotesAccessDto {
    pub ok: bool,
    pub thread_id: String,
    pub notes_access: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    pub restarted: bool,
}

/// Resolves whether a local Agents thread is linked to (or matches) a live ACP coding session,
/// returning its live streaming/approval/queue/config snapshot and optionally flushing completed
/// messages and `acp_session_id` into the thread.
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
        let saved_threads = load_saved_threads(&app_for_work);
        let saved = saved_threads.iter().find(|t| t.id == trimmed_tid);
        let Some(resolved) = resolve_live_acp_session_for_thread(
            &app_for_work,
            Some(trimmed_tid),
            project.as_deref(),
            mode.as_deref(),
            model.as_deref(),
        ) else {
            return Ok(AcpThreadSessionDto::unlinked_with_saved(saved));
        };
        let should_sync = sync.unwrap_or(false);
        if should_sync && resolved.already_linked {
            let _ = mirror_acp_session(&app_for_work, &resolved.session_id);
        }
        let Some(acp) = app_for_work.try_state::<AcpAgentsRuntime>() else {
            return Ok(AcpThreadSessionDto::unlinked_with_saved(saved));
        };
        let Some(session) = acp
            .session_live_by_id(&resolved.session_id)
            .filter(|s| s.status != "stopped")
        else {
            return Ok(AcpThreadSessionDto::unlinked_with_saved(saved));
        };
        let poll = acp.session_poll_by_id(&session.session_id);
        let live_acp_sid = poll
            .as_ref()
            .and_then(|p| p.acp_session_id.clone())
            .or_else(|| acp.session_acp_session_id(&session.session_id));

        if should_sync
            && let Some(ref real_acp_sid) = live_acp_sid
            && saved.is_some_and(|t| t.acp_session_id.as_deref() != Some(real_acp_sid.as_str()))
        {
            let _ = record_turn(
                &app_for_work,
                json!({
                    "threadId": trimmed_tid,
                    "acpSessionId": real_acp_sid,
                }),
            );
        }

        let streaming = session
            .messages
            .iter()
            .rev()
            .find(|m| m.role == "assistant" && m.status.as_deref() == Some("streaming"));
        let streaming_text = streaming.map(|m| m.text.clone()).filter(|t| !t.is_empty());
        let streaming_thoughts = streaming
            .and_then(|m| m.thoughts.clone())
            .filter(|t| !t.is_empty());

        let notes_access = poll
            .as_ref()
            .map(|p| p.notes_access)
            .or_else(|| saved.and_then(|t| t.notes_access));
        let working_dir = poll
            .as_ref()
            .map(|p| p.working_dir.clone())
            .filter(|s| !s.is_empty())
            .or_else(|| (!session.working_dir.is_empty()).then(|| session.working_dir.clone()));
        let worktree_path = saved
            .and_then(|t| t.worktree_path.clone())
            .filter(|s| !s.is_empty());
        let branch = saved
            .and_then(|t| t.branch.clone())
            .filter(|s| !s.is_empty())
            .or_else(|| (!session.branch.is_empty()).then(|| session.branch.clone()));
        let acp_session_id = live_acp_sid.or_else(|| saved.and_then(|t| t.acp_session_id.clone()));
        let session_info = poll
            .as_ref()
            .and_then(|p| p.session_info.clone())
            .or(session.session_info);
        let queued_prompts = poll
            .as_ref()
            .map(|p| p.queued_prompts.clone())
            .unwrap_or(session.queued_prompts);
        let queue_held = poll
            .as_ref()
            .map(|p| p.queue_held)
            .unwrap_or(session.queue_held);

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
            notes_access,
            working_dir,
            worktree_path,
            branch,
            acp_session_id,
            session_info,
            queued_prompts,
            queue_held,
        })
    })
    .await
    .map_err(|e| format!("ACP thread session lookup failed: {e}"))?
}

/// What tells a window that sends a message to `session_id` whether the message got there: the id it
/// asks with, and the ticket that goes with the message. Only an agent of a paired computer needs
/// it; one of this computer has the message at once.
fn delivery_ticket(
    acp: &AcpAgentsRuntime,
    session_id: &str,
    asks_delivery: bool,
) -> (Option<String>, Option<Ticket>) {
    if !asks_delivery || !acp.is_session_remote(session_id) {
        return (None, None);
    }
    let (id, ticket) = acp.deliveries.issue();
    (Some(id), Some(ticket))
}

#[allow(clippy::too_many_arguments)]
fn acp_thread_send_blocking<R: Runtime>(
    app: &AppHandle<R>,
    thread_id: Option<&str>,
    prompt: &str,
    project: Option<&str>,
    mode: Option<&str>,
    model: Option<&str>,
    agent_id: Option<&str>,
    notes_access: Option<bool>,
    env_mode: Option<&str>,
    base_branch: Option<&str>,
    target_device_id: Option<&str>,
    delivery_mode: Option<&str>,
    auto_start: Option<bool>,
    session_options: Option<BTreeMap<String, String>>,
    pictures: Vec<AcpPromptPicture>,
    wake_parent: Option<&str>,
    asks_delivery: bool,
) -> Result<AcpThreadSendResultDto, String> {
    let trimmed_prompt = prompt.trim();
    if trimmed_prompt.is_empty() && pictures.is_empty() {
        return Ok(AcpThreadSendResultDto::unrouted());
    }
    let Some(acp) = app.try_state::<AcpAgentsRuntime>() else {
        return Ok(AcpThreadSendResultDto::unrouted());
    };

    let trimmed_tid = thread_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let saved_threads = load_saved_threads(app);
    let saved = trimmed_tid
        .as_deref()
        .and_then(|tid| saved_threads.iter().find(|t| t.id == tid));

    let (effective_mode, effective_notes_access) =
        resolve_effective_mode_and_notes_access(mode, notes_access, project, saved);
    let effective_target_device = target_device_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .or_else(|| {
            saved
                .and_then(|t| t.target_device_id.as_deref())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
        });

    let allow_auto_start = auto_start.unwrap_or(true);
    let discovered = acp.discover_local_agents_live();
    let agent_outcome = resolve_target_acp_agent(
        &discovered,
        agent_id,
        model,
        saved.and_then(|t| t.acp_agent_id.as_deref()),
        effective_target_device.as_deref(),
        allow_auto_start,
    );
    let desired_choice = match &agent_outcome {
        AgentResolutionOutcome::Selected(choice) => Some(choice.clone()),
        AgentResolutionOutcome::NeedsSetup(_) | AgentResolutionOutcome::NoneAvailable => None,
    };

    let mut force_handoff = false;
    let mut restarted_for_handoff = false;

    // A paired computer that was started again, or lost its network for long, ends its session here
    // in the very moment in which the next message is written: that one goes to a new session. (The
    // session took nothing: it answers only what it took.)
    // (One of this computer's agents that dies says so, as ever.)
    let has_just_ended = |session_id: &str| {
        allow_auto_start
            && effective_target_device.is_some()
            && acp.session_live_by_id(session_id).is_none()
    };
    let send_anew = |pictures: Vec<AcpPromptPicture>| {
        acp_thread_send_blocking(
            app,
            thread_id,
            prompt,
            project,
            mode,
            model,
            agent_id,
            notes_access,
            env_mode,
            base_branch,
            target_device_id,
            None,
            auto_start,
            session_options.clone(),
            pictures,
            wake_parent,
            asks_delivery,
        )
    };

    // 1. Check for an existing reusable live ACP session.
    if let Some(resolved) = resolve_live_acp_session_for_thread(
        app,
        trimmed_tid.as_deref(),
        project,
        Some(effective_mode),
        model,
    ) && let Some(session) = acp
        .session_live_by_id(&resolved.session_id)
        .filter(|s| s.status != "stopped")
    {
        let actual_notes = acp
            .session_notes_access(&session.session_id)
            .unwrap_or(false);
        let link_req_notes = linked_requested_notes_access(app, &session.session_id);

        // For unlinked sessions, only reuse when working_dir, notes_access, and any explicit
        // agent_id all match strictly; otherwise fall through and spawn a clean session.
        let unlinked_compatible = if resolved.already_linked {
            true
        } else {
            let notes_ok = actual_notes == effective_notes_access;
            let wt_ok = saved
                .and_then(|t| t.worktree_path.as_deref())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .is_none_or(|wt| working_dir_matches_project(&session.working_dir, wt));
            let agent_ok = agent_id
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|id| id.strip_prefix("acp:").unwrap_or(id))
                .is_none_or(|id| session.agent_id.eq_ignore_ascii_case(id));
            notes_ok && wt_ok && agent_ok
        };

        if unlinked_compatible {
            let is_busy = matches!(
                session.status.as_str(),
                "working" | "starting" | "waiting_approval"
            );
            let explicit_agent_mismatch = desired_choice.as_ref().is_some_and(|c| {
                c.explicit
                    && !c.agent_id.is_empty()
                    && !c.agent_id.eq_ignore_ascii_case(&session.agent_id)
            });
            let notes_mismatch =
                session_notes_mismatch(actual_notes, link_req_notes, effective_notes_access);

            if explicit_agent_mismatch || notes_mismatch {
                if is_busy {
                    return Err(
                        "Cannot switch ACP agent or notes access while a turn is running; stop or wait for the current turn first"
                            .to_owned(),
                    );
                }
                if resolved.already_linked {
                    keep_ended_acp_session(app, &session.session_id);
                }
                let _ = acp.stop_session_sync(&session.session_id);
                force_handoff = true;
                restarted_for_handoff = true;
            } else if is_busy {
                let delivery = delivery_mode
                    .map(str::trim)
                    .unwrap_or("")
                    .to_ascii_lowercase();
                if delivery != "now" {
                    let steer = delivery == "steer";
                    let send_mode = if steer { "steer" } else { "queue" };
                    if let Some(parent_to_wake) = wake_parent {
                        set_acp_link_wake_parent(app, &session.session_id, parent_to_wake);
                    }
                    let (delivery_id, ticket) =
                        delivery_ticket(&acp, &session.session_id, asks_delivery);
                    let was_queued = match acp.session_send_with_ticket_status(
                        &session.session_id,
                        trimmed_prompt.to_owned(),
                        send_mode,
                        pictures.clone(),
                        ticket,
                    ) {
                        Ok(was_queued) => was_queued,
                        Err(err) => {
                            return if has_just_ended(&session.session_id) {
                                send_anew(pictures)
                            } else {
                                Err(err)
                            };
                        }
                    };
                    let poll = acp.session_poll_by_id(&session.session_id);
                    let tid = trimmed_tid
                        .clone()
                        .or_else(|| linked_thread_id(app, &session.session_id));
                    let path = tid
                        .as_deref()
                        .map(saved_thread_path)
                        .unwrap_or_else(|| canonical_acp_path(app, &session.session_id));
                    return Ok(AcpThreadSendResultDto {
                        routed: true,
                        path: Some(path),
                        session_id: Some(session.session_id.clone()),
                        thread_id: tid,
                        agent_id: Some(session.agent_id),
                        agent_name: Some(session.agent_name),
                        status: Some(
                            poll.as_ref()
                                .map(|p| p.status.clone())
                                .unwrap_or_else(|| session.status.clone()),
                        ),
                        notes_access: Some(
                            poll.as_ref()
                                .map(|p| p.notes_access)
                                .unwrap_or(actual_notes),
                        ),
                        working_dir: Some(session.working_dir),
                        worktree_path: saved.and_then(|t| t.worktree_path.clone()),
                        branch: saved
                            .and_then(|t| t.branch.clone())
                            .or_else(|| (!session.branch.is_empty()).then_some(session.branch)),
                        env_mode: saved.and_then(|t| t.env_mode.clone()),
                        acp_session_id: poll
                            .as_ref()
                            .and_then(|p| p.acp_session_id.clone())
                            .or_else(|| saved.and_then(|t| t.acp_session_id.clone())),
                        queued: !steer && was_queued,
                        queued_prompts: poll
                            .as_ref()
                            .map(|p| p.queued_prompts.clone())
                            .unwrap_or_default(),
                        session_info: poll.and_then(|p| p.session_info),
                        needs_acp_setup: false,
                        setup_reason: None,
                        delivery_id,
                    });
                }
                return Err("A turn is already running in this ACP session".to_owned());
            } else {
                // Reuse idle live session directly.
                if let Some(ref opts) = session_options {
                    for (opt_id, val) in opts {
                        let clean_id = opt_id.trim();
                        if !clean_id.is_empty() {
                            let _ = acp.session_set_option_sync(
                                &session.session_id,
                                clean_id.to_owned(),
                                val.clone(),
                            );
                        }
                    }
                }

                let target_thread_id = if let Some(existing) = saved {
                    existing.id.clone()
                } else {
                    let mut create_params = serde_json::Map::new();
                    if let Some(ref req_tid) = trimmed_tid {
                        create_params.insert("threadId".to_owned(), Value::String(req_tid.clone()));
                    }
                    create_params.insert(
                        "title".to_owned(),
                        Value::String(first_line_trimmed(trimmed_prompt, 64)),
                    );
                    create_params.insert(
                        "model".to_owned(),
                        Value::String(session.agent_name.clone()),
                    );
                    create_params.insert(
                        "acpAgentId".to_owned(),
                        Value::String(session.agent_id.clone()),
                    );
                    create_params.insert(
                        "notesAccess".to_owned(),
                        Value::Bool(effective_notes_access),
                    );
                    let proj_label =
                        project
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .or_else(|| {
                                (!session.project.trim().is_empty())
                                    .then_some(session.project.as_str())
                            });
                    if let Some(p) = proj_label {
                        create_params.insert("project".to_owned(), Value::String(p.to_owned()));
                    }
                    if !session.branch.trim().is_empty() {
                        create_params
                            .insert("branch".to_owned(), Value::String(session.branch.clone()));
                    }
                    if let Some(ref real_acp_sid) = acp.session_acp_session_id(&session.session_id)
                    {
                        create_params.insert(
                            "acpSessionId".to_owned(),
                            Value::String(real_acp_sid.clone()),
                        );
                    }
                    create_params
                        .insert("mode".to_owned(), Value::String(effective_mode.to_owned()));
                    let created =
                        record_turn(app, Value::Object(create_params)).map_err(|(_, msg)| msg)?;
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
                    register_acp_thread_link_with_notes(
                        app,
                        &session.session_id,
                        &target_thread_id,
                        existing_ids,
                        Some(effective_notes_access),
                    );
                } else {
                    mirror_or_owe(app, &session.session_id);
                    reset_acp_link_failure(app, &session.session_id);
                }
                if let Some(parent_to_wake) = wake_parent {
                    set_acp_link_wake_parent(app, &session.session_id, parent_to_wake);
                }

                let (delivery_id, ticket) =
                    delivery_ticket(&acp, &session.session_id, asks_delivery);
                let was_queued = match acp.session_send_with_ticket_status(
                    &session.session_id,
                    trimmed_prompt.to_owned(),
                    "",
                    pictures.clone(),
                    ticket,
                ) {
                    Ok(was_queued) => was_queued,
                    Err(err) => {
                        return if saved.is_some() && has_just_ended(&session.session_id) {
                            send_anew(pictures)
                        } else {
                            Err(err)
                        };
                    }
                };
                let _ = mirror_acp_session(app, &session.session_id);
                ensure_acp_thread_mirror(app, &session.session_id);

                let poll = acp.session_poll_by_id(&session.session_id);
                let canonical_path = saved_thread_path(&target_thread_id);
                return Ok(AcpThreadSendResultDto {
                    routed: true,
                    path: Some(canonical_path),
                    session_id: Some(session.session_id),
                    thread_id: Some(target_thread_id),
                    agent_id: Some(session.agent_id),
                    agent_name: Some(session.agent_name),
                    status: Some(
                        poll.as_ref()
                            .map(|p| p.status.clone())
                            .unwrap_or_else(|| "working".to_owned()),
                    ),
                    notes_access: Some(
                        poll.as_ref()
                            .map(|p| p.notes_access)
                            .unwrap_or(effective_notes_access),
                    ),
                    working_dir: Some(session.working_dir),
                    worktree_path: saved.and_then(|t| t.worktree_path.clone()),
                    branch: saved
                        .and_then(|t| t.branch.clone())
                        .or_else(|| (!session.branch.is_empty()).then_some(session.branch)),
                    env_mode: saved.and_then(|t| t.env_mode.clone()),
                    acp_session_id: poll
                        .as_ref()
                        .and_then(|p| p.acp_session_id.clone())
                        .or_else(|| saved.and_then(|t| t.acp_session_id.clone())),
                    queued: was_queued,
                    queued_prompts: poll
                        .as_ref()
                        .map(|p| p.queued_prompts.clone())
                        .unwrap_or_default(),
                    session_info: poll.and_then(|p| p.session_info),
                    needs_acp_setup: false,
                    setup_reason: None,
                    delivery_id,
                });
            }
        }
    }

    // 2. Auto-start / Resume / Handoff when no reusable live session exists.
    if !allow_auto_start && !restarted_for_handoff {
        return Ok(AcpThreadSendResultDto::unrouted());
    }

    let choice = match agent_outcome {
        AgentResolutionOutcome::Selected(choice) => choice,
        AgentResolutionOutcome::NeedsSetup(reason) => {
            return Ok(AcpThreadSendResultDto::needs_setup(reason));
        }
        AgentResolutionOutcome::NoneAvailable => {
            return Ok(AcpThreadSendResultDto::needs_setup(
                NO_INSTALLED_ACP_SETUP_REASON.to_owned(),
            ));
        }
    };

    // Reload saved thread if we just flushed messages before handoff.
    let refreshed_threads;
    let saved_latest = if restarted_for_handoff {
        refreshed_threads = load_saved_threads(app);
        trimmed_tid
            .as_deref()
            .and_then(|tid| refreshed_threads.iter().find(|t| t.id == tid))
    } else {
        saved
    };

    let project_input = project
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| {
            saved_latest
                .map(|t| t.project.as_str())
                .filter(|s| !s.trim().is_empty())
        })
        .unwrap_or("");
    let resolved_code_proj =
        if !is_notes_project_label(project_input) && !is_scratch_project_label(project_input) {
            resolve_code_project(app, project_input)
        } else {
            None
        };
    let resolved_code_proj_ref = resolved_code_proj
        .as_ref()
        .map(|(slug, name, path)| (slug.as_str(), name.as_str(), path.as_str()));
    let active_vault = read_active_vault_path_from_backend(app);
    let workspace = resolve_thread_workspace_in_roots(
        saved_latest,
        project_input,
        resolved_code_proj_ref,
        env_mode,
        base_branch,
        trimmed_prompt,
        effective_target_device.as_deref(),
        effective_mode,
        active_vault.as_deref(),
        Path::new(&default_worktrees_root()),
        Path::new(&default_scratch_root()),
        &today_iso_date(),
    )?;

    let final_notes_access = if workspace.env_mode == "notes" {
        notes_access
            .or_else(|| saved_latest.and_then(|t| t.notes_access))
            .unwrap_or(true)
    } else {
        effective_notes_access
    };

    let same_agent = saved_latest
        .and_then(|t| t.acp_agent_id.as_deref())
        .is_some_and(|id| !choice.agent_id.is_empty() && id.eq_ignore_ascii_case(&choice.agent_id));
    let notes_changed = saved_latest
        .and_then(|t| t.notes_access)
        .is_some_and(|n| n != final_notes_access);
    let can_resume = !force_handoff
        && same_agent
        && !notes_changed
        && saved_latest
            .and_then(|t| t.acp_session_id.as_deref())
            .is_some_and(|s| !s.trim().is_empty());

    let resume_acp_session_id = if can_resume {
        saved_latest.and_then(|t| t.acp_session_id.clone())
    } else {
        None
    };
    // Pass handoff context even when attempting resume: `acp_agents::build_prompt_turn_input`
    // skips it automatically when `session/resume` succeeds and uses it as a graceful fallback
    // if the agent does not support resuming or the old session expired.
    let first_prompt_context = saved_latest.and_then(build_handoff_context);

    let started = match acp.start_session_for_thread(
        app,
        LocalAcpSessionStartSpec {
            agent_id: choice.agent_id.clone(),
            working_dir: workspace.working_dir.clone(),
            custom_command: None,
            custom_args: None,
            target_device_id: effective_target_device.clone(),
            project: workspace.project_slug.clone(),
            branch: workspace.branch.clone().unwrap_or_default(),
            notes_access: final_notes_access,
            resume_acp_session_id,
            first_prompt_context,
            initial_config: session_options.unwrap_or_default(),
            initial_bool_config: BTreeMap::new(),
        },
    ) {
        Ok(started) => started,
        Err(err) => {
            cleanup_created_workspace(&workspace);
            return Err(err);
        }
    };

    let live_acp_sid = acp.session_acp_session_id(&started.session_id);
    let effective_agent_name = if !started.capabilities.agent_name.trim().is_empty() {
        started.capabilities.agent_name.clone()
    } else {
        choice.agent_name.clone()
    };

    // Create or update the saved thread with full ACP orchestration metadata.
    let mut meta_params = serde_json::Map::new();
    if let Some(existing) = saved_latest {
        meta_params.insert("threadId".to_owned(), Value::String(existing.id.clone()));
    } else {
        if let Some(ref req_tid) = trimmed_tid {
            meta_params.insert("threadId".to_owned(), Value::String(req_tid.clone()));
        }
        meta_params.insert(
            "title".to_owned(),
            Value::String(first_line_trimmed(trimmed_prompt, 64)),
        );
    }
    meta_params.insert("mode".to_owned(), Value::String(effective_mode.to_owned()));
    meta_params.insert(
        "model".to_owned(),
        Value::String(effective_agent_name.clone()),
    );
    meta_params.insert(
        "acpAgentId".to_owned(),
        Value::String(started.agent_id.clone()),
    );
    meta_params.insert("notesAccess".to_owned(), Value::Bool(final_notes_access));
    meta_params.insert(
        "envMode".to_owned(),
        Value::String(workspace.env_mode.clone()),
    );
    if let Some(ref proj_label) = workspace.project_label {
        meta_params.insert("project".to_owned(), Value::String(proj_label.clone()));
    }
    if let Some(ref wt) = workspace.worktree_path {
        meta_params.insert("worktreePath".to_owned(), Value::String(wt.clone()));
    }
    if let Some(ref br) = workspace.branch {
        meta_params.insert("branch".to_owned(), Value::String(br.clone()));
    }
    if let Some(ref dev) = effective_target_device {
        meta_params.insert("targetDeviceId".to_owned(), Value::String(dev.clone()));
    }
    if let Some(ref real_acp_sid) = live_acp_sid {
        meta_params.insert(
            "acpSessionId".to_owned(),
            Value::String(real_acp_sid.clone()),
        );
    }
    let (delivery_id, ticket) = delivery_ticket(&acp, &started.session_id, asks_delivery);
    let bind_and_send = (|| -> Result<String, String> {
        // (An agent takes seconds to start: the thread is not made anew in the notebook opened
        // meanwhile.)
        if read_active_vault_path_from_backend(app) != active_vault {
            return Err("Another notebook was opened while the ACP agent was starting".to_owned());
        }
        let recorded = record_turn(app, Value::Object(meta_params)).map_err(|(_, msg)| msg)?;
        let target_thread_id = recorded
            .get("thread")
            .and_then(|t| t.get("id"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        if target_thread_id.is_empty() {
            return Err("Failed to allocate conversation thread".to_owned());
        }

        register_acp_thread_link_with_notes(
            app,
            &started.session_id,
            &target_thread_id,
            HashSet::new(),
            Some(final_notes_access),
        );
        if let Some(parent_to_wake) = wake_parent {
            set_acp_link_wake_parent(app, &started.session_id, parent_to_wake);
        }

        acp.session_send_with_ticket(
            &started.session_id,
            trimmed_prompt.to_owned(),
            "",
            pictures,
            ticket,
        )?;
        Ok(target_thread_id)
    })();
    let target_thread_id = match bind_and_send {
        Ok(tid) => tid,
        Err(err) => {
            unregister_acp_thread_link(app, &started.session_id);
            let _ = acp.stop_session_sync(&started.session_id);
            cleanup_created_workspace(&workspace);
            return Err(err);
        }
    };
    let _ = mirror_acp_session(app, &started.session_id);
    ensure_acp_thread_mirror(app, &started.session_id);

    let poll = acp.session_poll_by_id(&started.session_id);
    let canonical_path = saved_thread_path(&target_thread_id);
    Ok(AcpThreadSendResultDto {
        routed: true,
        path: Some(canonical_path),
        session_id: Some(started.session_id),
        thread_id: Some(target_thread_id),
        agent_id: Some(started.agent_id),
        agent_name: Some(effective_agent_name),
        status: Some("working".to_owned()),
        notes_access: Some(
            poll.as_ref()
                .map(|p| p.notes_access)
                .unwrap_or(started.notes_access),
        ),
        working_dir: Some(started.working_dir),
        worktree_path: workspace.worktree_path,
        branch: workspace.branch,
        env_mode: Some(workspace.env_mode),
        acp_session_id: poll
            .as_ref()
            .and_then(|p| p.acp_session_id.clone())
            .or(live_acp_sid),
        queued: false,
        queued_prompts: poll
            .as_ref()
            .map(|p| p.queued_prompts.clone())
            .unwrap_or_default(),
        session_info: poll.and_then(|p| p.session_info),
        needs_acp_setup: false,
        setup_reason: None,
        delivery_id,
    })
}

/// ACP-first thread auto-orchestrator: routes a thread message to an existing live ACP session
/// (with live queue/steer support and mid-thread agent/Notes-access handoff), or automatically
/// provisions a worktree/scratch/vault workspace and spawns/resumes an ACP session with strict
/// Notes MCP isolation.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn acp_thread_send<R: Runtime>(
    app: AppHandle<R>,
    thread_id: Option<String>,
    prompt: String,
    project: Option<String>,
    mode: Option<String>,
    model: Option<String>,
    agent_id: Option<String>,
    notes_access: Option<bool>,
    env_mode: Option<String>,
    base_branch: Option<String>,
    target_device_id: Option<String>,
    delivery_mode: Option<String>,
    auto_start: Option<bool>,
    session_options: Option<BTreeMap<String, String>>,
) -> Result<AcpThreadSendResultDto, String> {
    let app_for_work = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        acp_thread_send_blocking(
            &app_for_work,
            thread_id.as_deref(),
            &prompt,
            project.as_deref(),
            mode.as_deref(),
            model.as_deref(),
            agent_id.as_deref(),
            notes_access,
            env_mode.as_deref(),
            base_branch.as_deref(),
            target_device_id.as_deref(),
            delivery_mode.as_deref(),
            auto_start,
            session_options,
            Vec::new(),
            None,
            true,
        )
    })
    .await
    .map_err(|e| format!("ACP thread send task failed: {e}"))?
}

fn acp_thread_set_notes_access_blocking<R: Runtime>(
    app: &AppHandle<R>,
    thread_id: &str,
    notes_access: bool,
) -> Result<AcpThreadNotesAccessDto, String> {
    let trimmed_tid = thread_id.trim();
    if trimmed_tid.is_empty() {
        return Err("Thread id must not be empty".to_owned());
    }
    let saved_threads = load_saved_threads(app);
    let saved = saved_threads
        .iter()
        .find(|t| t.id == trimmed_tid)
        .cloned()
        .ok_or_else(|| format!("Thread '{trimmed_tid}' not found"))?;

    if let Some(acp) = app.try_state::<AcpAgentsRuntime>()
        && let Some(live_sid) = linked_session_id_for_thread(app, trimmed_tid)
        && let Some(session) = acp
            .session_live_by_id(&live_sid)
            .filter(|s| s.status != "stopped")
    {
        let actual_notes = acp
            .session_notes_access(&session.session_id)
            .unwrap_or(false);
        let link_req_notes = linked_requested_notes_access(app, &session.session_id);
        if session_notes_mismatch(actual_notes, link_req_notes, notes_access) {
            if matches!(
                session.status.as_str(),
                "working" | "starting" | "waiting_approval"
            ) {
                return Err(
                    "Cannot change notes access while an ACP turn is running; stop or wait for it first"
                        .to_owned(),
                );
            }
            keep_ended_acp_session(app, &session.session_id);
            let preserved_session_info = acp
                .session_poll_by_id(&session.session_id)
                .and_then(|p| p.session_info)
                .or_else(|| session.session_info.clone());
            let (preserved_config, preserved_bool_config) =
                extract_initial_config_from_session_info(preserved_session_info.as_ref());
            let latest_saved = load_saved_threads(app)
                .into_iter()
                .find(|t| t.id == trimmed_tid)
                .unwrap_or(saved);
            let _ = acp.stop_session_sync(&session.session_id);

            record_turn(
                app,
                json!({
                    "threadId": trimmed_tid,
                    "notesAccess": notes_access,
                }),
            )
            .map_err(|(_, msg)| msg)?;

            let started = acp.start_session_for_thread(
                app,
                LocalAcpSessionStartSpec {
                    agent_id: session.agent_id,
                    working_dir: session.working_dir,
                    custom_command: None,
                    custom_args: None,
                    target_device_id: latest_saved.target_device_id.clone(),
                    project: session.project,
                    branch: session.branch,
                    notes_access,
                    resume_acp_session_id: None,
                    first_prompt_context: build_handoff_context(&latest_saved),
                    initial_config: preserved_config,
                    initial_bool_config: preserved_bool_config,
                },
            )?;
            register_acp_thread_link_with_notes(
                app,
                &started.session_id,
                trimmed_tid,
                HashSet::new(),
                Some(notes_access),
            );
            if let Some(real_acp_sid) = acp.session_acp_session_id(&started.session_id) {
                let _ = record_turn(
                    app,
                    json!({
                        "threadId": trimmed_tid,
                        "acpSessionId": real_acp_sid,
                    }),
                );
            }
            ensure_acp_thread_mirror(app, &started.session_id);
            return Ok(AcpThreadNotesAccessDto {
                ok: true,
                thread_id: trimmed_tid.to_owned(),
                notes_access,
                session_id: Some(started.session_id),
                restarted: true,
            });
        }

        record_turn(
            app,
            json!({
                "threadId": trimmed_tid,
                "notesAccess": notes_access,
            }),
        )
        .map_err(|(_, msg)| msg)?;
        return Ok(AcpThreadNotesAccessDto {
            ok: true,
            thread_id: trimmed_tid.to_owned(),
            notes_access,
            session_id: Some(session.session_id),
            restarted: false,
        });
    }

    record_turn(
        app,
        json!({
            "threadId": trimmed_tid,
            "notesAccess": notes_access,
        }),
    )
    .map_err(|(_, msg)| msg)?;
    Ok(AcpThreadNotesAccessDto {
        ok: true,
        thread_id: trimmed_tid.to_owned(),
        notes_access,
        session_id: None,
        restarted: false,
    })
}

/// Toggles vault Notes MCP access (`notes_access`) on a thread. If an idle live ACP session is
/// linked to the thread with a different Notes access policy, stops it and spawns a clean
/// replacement session carrying the thread's handoff context.
#[tauri::command]
pub async fn acp_thread_set_notes_access<R: Runtime>(
    app: AppHandle<R>,
    thread_id: String,
    notes_access: bool,
) -> Result<AcpThreadNotesAccessDto, String> {
    let app_for_work = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        acp_thread_set_notes_access_blocking(&app_for_work, &thread_id, notes_access)
    })
    .await
    .map_err(|e| format!("ACP thread notes access update failed: {e}"))?
}

#[allow(clippy::too_many_arguments)]
fn acp_thread_delegate_blocking<R: Runtime>(
    app: &AppHandle<R>,
    parent_thread_id: &str,
    from_message_id: Option<&str>,
    target_agent_id: &str,
    prompt: &str,
    notes_access: Option<bool>,
    env_mode: Option<&str>,
    base_branch: Option<&str>,
    target_device_id: Option<&str>,
    extra_context: Option<&str>,
    wake_parent: Option<&str>,
    asks_delivery: bool,
) -> Result<AcpThreadSendResultDto, String> {
    let trimmed_parent = parent_thread_id.trim();
    if trimmed_parent.is_empty() {
        return Err("Parent thread id must not be empty".to_owned());
    }
    let trimmed_prompt = prompt.trim();
    if trimmed_prompt.is_empty() {
        return Err("Delegation prompt must not be empty".to_owned());
    }
    let trimmed_agent = target_agent_id.trim();
    if trimmed_agent.is_empty() {
        return Err("Target ACP agent id must not be empty".to_owned());
    }

    let saved_threads = load_saved_threads(app);
    let parent = saved_threads
        .iter()
        .find(|t| t.id == trimmed_parent)
        .cloned()
        .ok_or_else(|| format!("Parent thread '{trimmed_parent}' not found"))?;

    let acp = app
        .try_state::<AcpAgentsRuntime>()
        .ok_or_else(|| "ACP agent runtime is unavailable".to_owned())?;

    let effective_target_device = target_device_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .or_else(|| {
            parent
                .target_device_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
        });

    let discovered = acp.discover_local_agents_live();
    let choice = match resolve_target_acp_agent(
        &discovered,
        Some(trimmed_agent),
        None,
        None,
        effective_target_device.as_deref(),
        false,
    ) {
        AgentResolutionOutcome::Selected(c) => c,
        AgentResolutionOutcome::NeedsSetup(reason) => return Err(reason),
        AgentResolutionOutcome::NoneAvailable => {
            return Err(format!("ACP agent '{trimmed_agent}' is unavailable"));
        }
    };

    let child_mode = match parent.mode {
        AgentMode::Notes => "notes",
        AgentMode::Plan => "plan",
        AgentMode::Build => "build",
    };
    let child_notes_access = notes_access
        .or(parent.notes_access)
        .unwrap_or(parent.mode == AgentMode::Notes);
    let resolved_code_proj =
        if !is_notes_project_label(&parent.project) && !is_scratch_project_label(&parent.project) {
            resolve_code_project(app, &parent.project)
        } else {
            None
        };
    let resolved_code_proj_ref = resolved_code_proj
        .as_ref()
        .map(|(slug, name, path)| (slug.as_str(), name.as_str(), path.as_str()));

    let req_env = env_mode
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("same");
    let active_vault = read_active_vault_path_from_backend(app);

    // When `env_mode` asks for a fresh workspace (`"worktree"`, `"scratch"`, or `"local"`),
    // allocate/resolve it cleanly instead of reusing the parent's `worktree_path`.
    // Otherwise (`"same"` / default), inherit the parent's workspace (including any existing
    // worktree & branch).
    let workspace = if req_env.eq_ignore_ascii_case("worktree")
        || req_env.eq_ignore_ascii_case("scratch")
        || req_env.eq_ignore_ascii_case("local")
    {
        let explicit_env = req_env.to_ascii_lowercase();
        resolve_thread_workspace_in_roots(
            None,
            &parent.project,
            resolved_code_proj_ref,
            Some(&explicit_env),
            base_branch,
            trimmed_prompt,
            effective_target_device.as_deref(),
            child_mode,
            active_vault.as_deref(),
            Path::new(&default_worktrees_root()),
            Path::new(&default_scratch_root()),
            &today_iso_date(),
        )?
    } else {
        resolve_thread_workspace_in_roots(
            Some(&parent),
            &parent.project,
            resolved_code_proj_ref,
            parent.env_mode.as_deref(),
            base_branch,
            trimmed_prompt,
            effective_target_device.as_deref(),
            child_mode,
            active_vault.as_deref(),
            Path::new(&default_worktrees_root()),
            Path::new(&default_scratch_root()),
            &today_iso_date(),
        )?
    };

    let delegation_ctx = match (
        build_delegation_context(&parent, from_message_id),
        extra_context.map(str::trim).filter(|s| !s.is_empty()),
    ) {
        (Some(d), Some(extra)) => Some(format!("{d}\n\n{extra}")),
        (Some(d), None) => Some(d),
        (None, Some(extra)) => Some(extra.to_owned()),
        (None, None) => None,
    };
    let started = match acp.start_session_for_thread(
        app,
        LocalAcpSessionStartSpec {
            agent_id: choice.agent_id.clone(),
            working_dir: workspace.working_dir.clone(),
            custom_command: None,
            custom_args: None,
            target_device_id: effective_target_device.clone(),
            project: workspace.project_slug.clone(),
            branch: workspace.branch.clone().unwrap_or_default(),
            notes_access: child_notes_access,
            resume_acp_session_id: None,
            first_prompt_context: delegation_ctx,
            initial_config: BTreeMap::new(),
            initial_bool_config: BTreeMap::new(),
        },
    ) {
        Ok(started) => started,
        Err(err) => {
            cleanup_created_workspace(&workspace);
            return Err(err);
        }
    };

    let effective_agent_name = if !started.capabilities.agent_name.trim().is_empty() {
        started.capabilities.agent_name.clone()
    } else {
        choice.agent_name.clone()
    };
    let live_acp_sid = acp.session_acp_session_id(&started.session_id);

    let mut child_params = serde_json::Map::new();
    child_params.insert(
        "title".to_owned(),
        Value::String(first_line_trimmed(trimmed_prompt, 64)),
    );
    if !parent.project.trim().is_empty() {
        child_params.insert("project".to_owned(), Value::String(parent.project.clone()));
    } else if let Some(ref proj_label) = workspace.project_label {
        child_params.insert("project".to_owned(), Value::String(proj_label.clone()));
    }
    child_params.insert("mode".to_owned(), Value::String(child_mode.to_owned()));
    child_params.insert(
        "model".to_owned(),
        Value::String(effective_agent_name.clone()),
    );
    child_params.insert(
        "acpAgentId".to_owned(),
        Value::String(started.agent_id.clone()),
    );
    child_params.insert("notesAccess".to_owned(), Value::Bool(child_notes_access));
    child_params.insert(
        "envMode".to_owned(),
        Value::String(workspace.env_mode.clone()),
    );
    child_params.insert(
        "parentThreadId".to_owned(),
        Value::String(parent.id.clone()),
    );
    if let Some(mid) = from_message_id.map(str::trim).filter(|s| !s.is_empty()) {
        child_params.insert(
            "forkFromMessageId".to_owned(),
            Value::String(mid.to_owned()),
        );
    }
    child_params.insert(
        "branchLabel".to_owned(),
        Value::String(format!("Delegated → {effective_agent_name}")),
    );
    if let Some(ref wt) = workspace.worktree_path {
        child_params.insert("worktreePath".to_owned(), Value::String(wt.clone()));
    }
    if let Some(ref br) = workspace.branch {
        child_params.insert("branch".to_owned(), Value::String(br.clone()));
    }
    if let Some(ref dev) = effective_target_device {
        child_params.insert("targetDeviceId".to_owned(), Value::String(dev.clone()));
    }
    if let Some(ref real_acp_sid) = live_acp_sid {
        child_params.insert(
            "acpSessionId".to_owned(),
            Value::String(real_acp_sid.clone()),
        );
    }

    let (delivery_id, ticket) = delivery_ticket(&acp, &started.session_id, asks_delivery);
    let bind_and_send = (|| -> Result<String, String> {
        let created = record_turn(app, Value::Object(child_params)).map_err(|(_, msg)| msg)?;
        let child_thread_id = created
            .get("thread")
            .and_then(|t| t.get("id"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        if child_thread_id.is_empty() {
            return Err("Failed to allocate delegated child thread".to_owned());
        }

        register_acp_thread_link_with_notes(
            app,
            &started.session_id,
            &child_thread_id,
            HashSet::new(),
            Some(child_notes_access),
        );
        if let Some(parent_to_wake) = wake_parent {
            set_acp_link_wake_parent(app, &started.session_id, parent_to_wake);
        }

        acp.session_send_with_ticket(
            &started.session_id,
            trimmed_prompt.to_owned(),
            "",
            Vec::new(),
            ticket,
        )?;
        Ok(child_thread_id)
    })();
    let child_thread_id = match bind_and_send {
        Ok(tid) => tid,
        Err(err) => {
            unregister_acp_thread_link(app, &started.session_id);
            let _ = acp.stop_session_sync(&started.session_id);
            cleanup_created_workspace(&workspace);
            return Err(err);
        }
    };
    let _ = mirror_acp_session(app, &started.session_id);
    ensure_acp_thread_mirror(app, &started.session_id);

    let poll = acp.session_poll_by_id(&started.session_id);
    let canonical_path = saved_thread_path(&child_thread_id);
    Ok(AcpThreadSendResultDto {
        routed: true,
        path: Some(canonical_path),
        session_id: Some(started.session_id),
        thread_id: Some(child_thread_id),
        agent_id: Some(started.agent_id),
        agent_name: Some(effective_agent_name),
        status: Some("working".to_owned()),
        notes_access: Some(
            poll.as_ref()
                .map(|p| p.notes_access)
                .unwrap_or(started.notes_access),
        ),
        working_dir: Some(started.working_dir),
        worktree_path: workspace.worktree_path,
        branch: workspace.branch,
        env_mode: Some(workspace.env_mode),
        acp_session_id: poll
            .as_ref()
            .and_then(|p| p.acp_session_id.clone())
            .or(live_acp_sid),
        queued: false,
        queued_prompts: poll
            .as_ref()
            .map(|p| p.queued_prompts.clone())
            .unwrap_or_default(),
        session_info: poll.and_then(|p| p.session_info),
        needs_acp_setup: false,
        setup_reason: None,
        delivery_id,
    })
}

/// Delegates a subtask from a parent thread to another ACP agent in a linked child thread,
/// optionally isolating it in a fresh git worktree (`env_mode = "worktree"`) or sharing the parent
/// thread's working directory (`env_mode = "same"` / default).
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn acp_thread_delegate<R: Runtime>(
    app: AppHandle<R>,
    parent_thread_id: String,
    from_message_id: Option<String>,
    target_agent_id: String,
    prompt: String,
    notes_access: Option<bool>,
    env_mode: Option<String>,
    base_branch: Option<String>,
    target_device_id: Option<String>,
) -> Result<AcpThreadSendResultDto, String> {
    let app_for_work = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        acp_thread_delegate_blocking(
            &app_for_work,
            &parent_thread_id,
            from_message_id.as_deref(),
            &target_agent_id,
            &prompt,
            notes_access,
            env_mode.as_deref(),
            base_branch.as_deref(),
            target_device_id.as_deref(),
            None,
            None,
            true,
        )
    })
    .await
    .map_err(|e| format!("ACP thread delegation task failed: {e}"))?
}

// ---------------------------------------------------------------------------
// Public Tauri Commands (Phone / Client Side)
// ---------------------------------------------------------------------------

/// Queries every paired remote computer in parallel for its online status, live & recent threads,
/// available partners, and Code mode projects. Hydrates offline/unreachable hosts (and hosts whose
/// desktop app is closed) from the persistent device-local cache so threads stay browsable offline.
#[tauri::command]
pub async fn acp_remote_overview<R: Runtime>(
    app: AppHandle<R>,
    watch_device_id: Option<String>,
    watch_path: Option<String>,
) -> Result<RemoteOverviewDto, String> {
    let (devices, own_host, cache_path) = {
        let acp = app.state::<AcpAgentsRuntime>();
        (
            acp.paired_devices_raw(),
            acp.own_share_host()
                .map(|(url, token)| own_host_device(url, token)),
            acp.remote_threads_cache_path(),
        )
    };
    let mut paired_host_ids: Vec<String> = devices.iter().map(|d| d.id.clone()).collect();
    if own_host.is_some() {
        paired_host_ids.push(OWN_HOST_ID.to_owned());
    }
    let watch = RemoteWatch::new(watch_device_id.as_deref(), watch_path.as_deref());
    let mut handles = Vec::with_capacity(devices.len() + 1);
    for dev in devices {
        handles.push(tauri::async_runtime::spawn(fetch_host_with_published(
            dev,
            watch.clone(),
        )));
    }
    // What publishes through this app's own `acp serve` (a phone paired with this computer).
    if let Some(own) = own_host {
        handles.push(tauri::async_runtime::spawn(async move {
            let followed = watch.as_ref().and_then(|w| w.published_on(&own.id));
            fetch_published_devices(&own, followed).await
        }));
    }
    let mut out = Vec::with_capacity(handles.len());
    for handle in handles {
        if let Ok(items) = handle.await {
            out.extend(items);
        }
    }
    cache_apply_overview(cache_path.as_deref(), &mut out, &paired_host_ids);
    Ok(RemoteOverviewDto { devices: out })
}

/// Reads a remote thread's live status/detail (optionally long-polling for `since`/`wait_secs`)
/// and optionally fetches its full conversation transcript (`GET /acp/v1/chats/page`).
/// Falls back to the persistent device-local offline cache when the remote host is unreachable.
#[tauri::command]
pub async fn acp_remote_thread_read<R: Runtime>(
    app: AppHandle<R>,
    device_id: String,
    path: String,
    since: Option<i64>,
    wait_secs: Option<u32>,
    include_page: Option<bool>,
) -> Result<RemoteThreadSnapshotDto, String> {
    let target = find_remote_target(&app, &device_id)?;
    let trimmed_path = path.trim();
    if !is_remote_chat_path(trimmed_path) {
        return Err("Invalid remote thread path".to_owned());
    }
    let cache_path = app_remote_threads_cache_path(&app);
    match read_remote_thread(&target, trimmed_path, since, wait_secs, include_page).await {
        Ok(mut snap) => {
            if snap.page_loaded {
                cache_record_transcript(cache_path.as_deref(), &mut snap);
            } else if include_page.unwrap_or(true)
                && let Some(cached) =
                    cache_load_transcript(cache_path.as_deref(), &snap.device_id, trimmed_path)
            {
                snap.messages = cached.messages;
                snap.page_loaded = true;
                snap.cached = true;
                snap.last_synced_at = cached.last_synced_at;
            }
            Ok(snap)
        }
        Err(err) => {
            if let Some(cached) =
                cache_load_transcript(cache_path.as_deref(), &target.device_id(), trimmed_path)
            {
                Ok(cached)
            } else {
                Err(err)
            }
        }
    }
}

/// What `acp_remote_thread_read` answers, for a host's own thread or for one of a device that
/// publishes through it (both fetch transcripts over Tailscale/ACP `GET /acp/v1/chats/page`).
async fn read_remote_thread(
    target: &RemoteTarget,
    trimmed_path: &str,
    since: Option<i64>,
    wait_secs: Option<u32>,
    include_page: Option<bool>,
) -> Result<RemoteThreadSnapshotDto, String> {
    let dev = &target.host;
    let wait = wait_secs.unwrap_or(0).min(MAX_LONG_POLL_SECS);
    let since_val = since.unwrap_or(-1);
    let total_timeout = u64::from(wait) + 10;
    let client = build_no_redirect_http_client(5, total_timeout)?;

    let chats_ep = target.chats_endpoint(format!(
        "chats?since={since_val}&wait={wait}&path={}",
        percent_encoded(trimmed_path)
    ));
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
        let page_ep =
            target.chats_endpoint(format!("chats/page?path={}", percent_encoded(trimmed_path)));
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
        device_id: target.device_id(),
        path: trimmed_path.to_owned(),
        revision: rc.revision,
        chat,
        detail,
        messages,
        page_loaded,
        error: None,
        cached: false,
        last_synced_at: None,
    })
}

/// A message, or a new thread's first one, as the window gives it.
struct RemoteMessage<'a> {
    text: &'a str,
    /// The window's own id for it: the same one when it is sent again.
    id: Option<&'a str>,
}

impl RemoteMessage<'_> {
    fn name_in(&self, body: &mut serde_json::Map<String, Value>) -> Result<(), SendFailure> {
        match self.id {
            None => Ok(()),
            Some(id) if is_message_id(id) => {
                body.insert("id".to_owned(), Value::String(id.to_owned()));
                Ok(())
            }
            Some(_) => Err(SendFailure::Invalid("Invalid message id".to_owned())),
        }
    }
}

/// `chats/send`'s body for a remote thread: `Err` for a message of neither text nor pictures,
/// for pictures the host would refuse (said as it says it: [`BAD_PICTURES`]) and for pictures to
/// a device that publishes through a host (its inbox takes none).
fn remote_send_body(
    target: &RemoteTarget,
    path: &str,
    message: &RemoteMessage<'_>,
    mode: Option<&str>,
    pictures: &[RemotePictureInput],
) -> Result<serde_json::Map<String, Value>, SendFailure> {
    let refused = |why: &str| SendFailure::Pictures(format!("{BAD_PICTURES}: {why}"));
    if message.text.trim().is_empty() && pictures.is_empty() {
        return Err(SendFailure::Invalid(
            "Message text cannot be empty".to_owned(),
        ));
    }
    let mut body = serde_json::Map::new();
    body.insert("path".to_owned(), Value::String(path.to_owned()));
    body.insert("text".to_owned(), Value::String(message.text.to_owned()));
    message.name_in(&mut body)?;
    if let Some(m) = mode
        .map(str::trim)
        .filter(|m| matches!(*m, "queue" | "steer"))
    {
        body.insert("mode".to_owned(), Value::String(m.to_owned()));
    }
    if !pictures.is_empty() {
        if target.relay.is_some() {
            return Err(refused(
                "A device that publishes its conversations takes no pictures",
            ));
        }
        let list = serde_json::to_vec(pictures).map_err(|e| refused(&e.to_string()))?;
        let checked = parse_qt_json(&list)
            .map_err(|_| "pictures is a list".to_owned())
            .and_then(|value| remote_pictures_from_json(&value))
            .map_err(|why| refused(&why))?;
        let sent = QtValue::Array(pictures_json(&checked));
        body.insert("pictures".to_owned(), qt_to_serde(&sent));
    }
    target.name_in(&mut body);
    Ok(body)
}

/// POSTs `body` to `endpoint` of the target's host and gives what it answered. `asked` and `text`
/// (the message, which no error repeats) are for the words of a failure.
async fn ask_remote_host(
    target: &RemoteTarget,
    endpoint: &str,
    asked: Asked,
    text: &str,
    body: serde_json::Map<String, Value>,
    timeout_secs: u64,
) -> Result<Vec<u8>, SendFailure> {
    let dev = &target.host;
    let client = build_no_redirect_http_client(5, timeout_secs).map_err(SendFailure::Invalid)?;
    let url = endpoint_url(&dev.url, endpoint);
    let refused = |status: u16, code: String, words: &str| SendFailure::Refused {
        asked,
        status,
        code,
        words: host_words(status, words, &[&dev.token, &dev.url, text]),
    };
    match post_json(
        &client,
        &url,
        &dev.token,
        &Value::Object(body),
        timeout_secs,
    )
    .await
    {
        Ok((200 | 201, answer)) => Ok(answer),
        Ok((status, answer)) => {
            let (code, words) = extract_api_error_message(status, &answer);
            Err(refused(status, code, &words))
        }
        Err(PostFailure::NotReached(_)) => Err(SendFailure::NotReached),
        Err(PostFailure::Lost(_)) => Err(SendFailure::Lost),
        Err(PostFailure::BadAnswer(_)) => Err(SendFailure::Unreadable),
    }
}

/// `acp_remote_thread_send` for a target: the message, with its pictures, to its host.
async fn send_remote_message(
    target: &RemoteTarget,
    path: &str,
    message: RemoteMessage<'_>,
    mode: Option<&str>,
    pictures: &[RemotePictureInput],
) -> Result<RemoteActionResultDto, SendFailure> {
    let trimmed_path = path.trim();
    if !is_remote_chat_path(trimmed_path) {
        return Err(SendFailure::Invalid(
            "Invalid remote thread path".to_owned(),
        ));
    }
    let body = remote_send_body(target, trimmed_path, &message, mode, pictures)?;
    let timeout = if pictures.is_empty() {
        DEFAULT_ACTION_TIMEOUT_SECS
    } else {
        PICTURES_ACTION_TIMEOUT_SECS
    };
    ask_remote_host(
        target,
        "chats/send",
        Asked::Message,
        message.text,
        body,
        timeout,
    )
    .await
    .map_err(|failure| match failure {
        // (413: more than the host reads of a message at all — its pictures.)
        SendFailure::Refused {
            status,
            code,
            words,
            ..
        } if code == BAD_PICTURES || (status == 413 && !pictures.is_empty()) => {
            SendFailure::Pictures(format!("{BAD_PICTURES}: {words}"))
        }
        other => other,
    })?;
    Ok(RemoteActionResultDto {
        ok: true,
        path: trimmed_path.to_owned(),
        flag: None,
        message: None,
    })
}

/// The words for a message or a new thread `target` did not take ([`SendFailure::text`]): its
/// computer by the name it was paired under, a device that publishes through one by the name the
/// last overview gave it.
fn send_failure_text<R: Runtime>(
    app: &AppHandle<R>,
    target: &RemoteTarget,
    failure: &SendFailure,
) -> String {
    let host = target.host.name.trim();
    let device = target.relay.as_deref().map(|id| {
        app_remote_threads_cache_path(app)
            .and_then(|path| cache_device_name(&path, &target.device_id()))
            .unwrap_or_else(|| id.to_owned())
    });
    let device = device.as_deref().unwrap_or(host);
    failure.text(if host.is_empty() { device } else { host }, device)
}

/// Sends, queues, or steers a message in a remote thread (`POST /acp/v1/chats/send`), with the
/// pictures attached to it (`pictures`: `[{name, data}]`, base64 — PNG, JPEG, WebP or GIF within
/// the host's limits; refused ones fail with an error that starts with `bad_pictures:`). Any
/// other error is for the user, in their language. `id`: the message's own; sent again under the
/// same one it arrives once.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn acp_remote_thread_send<R: Runtime>(
    app: AppHandle<R>,
    device_id: String,
    path: String,
    text: String,
    mode: Option<String>,
    pictures: Option<Vec<RemotePictureInput>>,
    id: Option<String>,
) -> Result<RemoteActionResultDto, String> {
    let target = find_send_target(&app, &device_id)?;
    send_remote_message(
        &target,
        &path,
        RemoteMessage {
            text: &text,
            id: id.as_deref(),
        },
        mode.as_deref(),
        pictures.as_deref().unwrap_or_default(),
    )
    .await
    .map_err(|failure| send_failure_text(&app, &target, &failure))
}

/// [`find_remote_target`] for a message: `Err` in the user's language.
fn find_send_target<R: Runtime>(
    app: &AppHandle<R>,
    device_id: &str,
) -> Result<RemoteTarget, String> {
    find_remote_target(app, device_id).map_err(|_| {
        let own = split_remote_device_id(device_id).is_ok_and(|(host, _)| host == OWN_HOST_ID);
        no_target_text(own)
    })
}

/// `acp_remote_thread_picture` for a target: `GET chats/picture?name=` of its host, taken only
/// when its bytes are a picture's.
async fn fetch_remote_picture(
    target: &RemoteTarget,
    picture_path: &str,
) -> Result<RemotePictureDto, String> {
    let name = picture_path.trim();
    if !is_chat_picture_path(name) {
        return Err("No picture of a conversation".to_owned());
    }
    if target.relay.is_some() {
        return Err("A device's pictures come with the notebook's sync".to_owned());
    }
    let dev = &target.host;
    let client = build_no_redirect_http_client(5, PICTURES_ACTION_TIMEOUT_SECS)?;
    let endpoint = format!("chats/picture?name={}", percent_encoded(name));
    let url = endpoint_url(&dev.url, &endpoint);
    let (status, body) =
        http_get_bounded(&client, &url, &dev.token, PICTURES_ACTION_TIMEOUT_SECS).await?;
    if status != 200 {
        let (_code, msg) = extract_api_error_message(status, &body);
        return Err(msg);
    }
    let Some(mime_type) = remote_picture_mime(&body) else {
        return Err("The host's answer is no picture".to_owned());
    };
    Ok(RemotePictureDto {
        path: name.to_owned(),
        mime_type: mime_type.to_owned(),
        data: base64::encode(&body),
    })
}

/// Reads a picture sent with a message of a remote thread (`GET /acp/v1/chats/picture`): its
/// bytes in base64 and their type, for the transcript to show.
#[tauri::command]
pub async fn acp_remote_thread_picture<R: Runtime>(
    app: AppHandle<R>,
    device_id: String,
    picture_path: String,
) -> Result<RemotePictureDto, String> {
    let target = find_remote_target(&app, &device_id)?;
    fetch_remote_picture(&target, &picture_path).await
}

/// A new thread asked of another computer.
struct RemoteStart<'a> {
    message: RemoteMessage<'a>,
    project: Option<&'a str>,
    partner: Option<&'a str>,
    worktree: Option<&'a str>,
    /// The thread's branch, or the one a new worktree starts from.
    branch: Option<&'a str>,
    create_worktree: bool,
}

/// `acp_remote_thread_start` for a target. The worktree is asked for under the message's id too:
/// a start sent again works in the one made for the first.
async fn start_remote_thread(
    target: &RemoteTarget,
    start: RemoteStart<'_>,
) -> Result<RemoteStartResultDto, SendFailure> {
    const TIMEOUT_SECS: u64 = 60;
    let text = start.message.text;
    if text.trim().is_empty() {
        return Err(SendFailure::Invalid(
            "First message text cannot be empty".to_owned(),
        ));
    }
    let given = |value: Option<&str>| {
        value
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
    };
    let project = given(start.project);
    let mut worktree = given(start.worktree);
    let mut branch = given(start.branch);

    if start.create_worktree
        && let Some(project) = &project
    {
        let mut body = serde_json::Map::new();
        body.insert(
            "title".to_owned(),
            Value::String(first_line_trimmed(text, 120)),
        );
        start.message.name_in(&mut body)?;
        if let Some(base) = &branch {
            body.insert("base".to_owned(), Value::String(base.clone()));
        }
        let endpoint = format!("projects/{project}/worktrees");
        let answer =
            ask_remote_host(target, &endpoint, Asked::Worktree, text, body, TIMEOUT_SECS).await?;
        let made: Value = serde_json::from_slice(&answer).map_err(|_| SendFailure::Unreadable)?;
        // (Without its folder the thread would work in the project's own.)
        let Some(folder) = made.get("folder").and_then(Value::as_str) else {
            return Err(SendFailure::Unreadable);
        };
        worktree = Some(folder.to_owned());
        if let Some(made_on) = made.get("branch").and_then(Value::as_str) {
            branch = Some(made_on.to_owned());
        }
    }

    let mut body = serde_json::Map::new();
    body.insert("text".to_owned(), Value::String(text.to_owned()));
    start.message.name_in(&mut body)?;
    for (key, value) in [
        ("project", &project),
        ("partner", &given(start.partner)),
        ("worktree", &worktree),
        ("branch", &branch),
    ] {
        if let Some(value) = value {
            body.insert(key.to_owned(), Value::String(value.clone()));
        }
    }
    target.name_in(&mut body);
    let answer = ask_remote_host(
        target,
        "chats/start",
        Asked::Thread,
        text,
        body,
        TIMEOUT_SECS,
    )
    .await?;
    let path = serde_json::from_slice::<Value>(&answer)
        .ok()
        .and_then(|v| v.get("path").and_then(Value::as_str).map(str::to_owned))
        .filter(|path| is_remote_chat_path(path))
        .ok_or(SendFailure::Unreadable)?;
    Ok(RemoteStartResultDto {
        ok: true,
        path,
        worktree,
        branch,
        message: None,
    })
}

/// Starts a new thread on a paired remote computer (`POST /acp/v1/chats/start`), optionally
/// creating a fresh git worktree first (`POST /acp/v1/projects/<id>/worktrees`). `id` and the
/// errors: as [`acp_remote_thread_send`]'s.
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
    id: Option<String>,
) -> Result<RemoteStartResultDto, String> {
    let target = find_send_target(&app, &device_id)?;
    let start = RemoteStart {
        message: RemoteMessage {
            text: &text,
            id: id.as_deref(),
        },
        project: project.as_deref(),
        partner: partner.as_deref(),
        worktree: worktree.as_deref(),
        branch: branch.as_deref(),
        create_worktree: create_worktree.unwrap_or(false),
    };
    start_remote_thread(&target, start)
        .await
        .map_err(|failure| send_failure_text(&app, &target, &failure))
}

/// Stops a running turn on a paired remote computer (`POST /acp/v1/chats/stop`).
#[tauri::command]
pub async fn acp_remote_thread_stop<R: Runtime>(
    app: AppHandle<R>,
    device_id: String,
    path: String,
) -> Result<RemoteActionResultDto, String> {
    let target = find_remote_target(&app, &device_id)?;
    let dev = &target.host;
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
        &target.named(json!({ "path": trimmed_path })),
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
    let target = find_remote_target(&app, &device_id)?;
    let dev = &target.host;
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
        &target.named(json!({ "path": trimmed_path, "option": trimmed_opt })),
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
    let target = find_remote_target(&app, &device_id)?;
    let dev = &target.host;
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
        &target.named(json!({ "path": trimmed_path, "option": option.trim(), "value": value })),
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
    let target = find_remote_target(&app, &device_id)?;
    let dev = &target.host;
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
        &target.named(json!({ "path": trimmed_path })),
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

async fn delete_remote_thread(
    target: &RemoteTarget,
    path: &str,
    cache_path: Option<&Path>,
) -> Result<RemoteActionResultDto, String> {
    let dev = &target.host;
    let trimmed_path = path.trim();
    if !is_remote_chat_path(trimmed_path) {
        return Err("Invalid remote thread path".to_owned());
    }
    let client = build_no_redirect_http_client(5, DEFAULT_ACTION_TIMEOUT_SECS)?;
    let url = endpoint_url(&dev.url, "chats/delete");
    let (status, resp_body) = http_post_json_bounded(
        &client,
        &url,
        &dev.token,
        &target.named(json!({ "path": trimmed_path })),
        DEFAULT_ACTION_TIMEOUT_SECS,
    )
    .await?;
    if status != 200 {
        let (_code, msg) = extract_api_error_message(status, &resp_body);
        return Err(msg);
    }
    let deleted = serde_json::from_slice::<Value>(&resp_body)
        .ok()
        .and_then(|v| v.get("deleted").and_then(Value::as_bool))
        .unwrap_or(true);
    cache_remove_thread(cache_path, &target.device_id(), trimmed_path);
    Ok(RemoteActionResultDto {
        ok: true,
        path: trimmed_path.to_owned(),
        flag: Some(deleted),
        message: None,
    })
}

/// Deletes a conversation on a paired remote computer or published device
/// (`POST /acp/v1/chats/delete`) and removes it from the device-local offline cache.
#[tauri::command]
pub async fn acp_remote_thread_delete<R: Runtime>(
    app: AppHandle<R>,
    device_id: String,
    path: String,
) -> Result<RemoteActionResultDto, String> {
    let target = find_remote_target(&app, &device_id)?;
    let cache_path = app_remote_threads_cache_path(&app);
    delete_remote_thread(&target, &path, cache_path.as_deref()).await
}

async fn rename_remote_thread(
    target: &RemoteTarget,
    path: &str,
    title: &str,
    cache_path: Option<&Path>,
) -> Result<RemoteActionResultDto, String> {
    let dev = &target.host;
    let trimmed_path = path.trim();
    if !is_remote_chat_path(trimmed_path) {
        return Err("Invalid remote thread path".to_owned());
    }
    let trimmed_title = title.trim();
    if trimmed_title.is_empty() {
        return Err("Thread title cannot be empty".to_owned());
    }
    let client = build_no_redirect_http_client(5, DEFAULT_ACTION_TIMEOUT_SECS)?;
    let url = endpoint_url(&dev.url, "chats/rename");
    let (status, resp_body) = http_post_json_bounded(
        &client,
        &url,
        &dev.token,
        &target.named(json!({ "path": trimmed_path, "title": trimmed_title })),
        DEFAULT_ACTION_TIMEOUT_SECS,
    )
    .await?;
    if status != 200 {
        let (_code, msg) = extract_api_error_message(status, &resp_body);
        return Err(msg);
    }
    let final_title = serde_json::from_slice::<Value>(&resp_body)
        .ok()
        .and_then(|v| v.get("title").and_then(Value::as_str).map(str::to_owned))
        .unwrap_or_else(|| trimmed_title.to_owned());
    cache_rename_thread(cache_path, &target.device_id(), trimmed_path, &final_title);
    Ok(RemoteActionResultDto {
        ok: true,
        path: trimmed_path.to_owned(),
        flag: None,
        message: Some(final_title),
    })
}

/// Renames a conversation on a paired remote computer or published device
/// (`POST /acp/v1/chats/rename`) and updates the device-local offline cache.
#[tauri::command]
pub async fn acp_remote_thread_rename<R: Runtime>(
    app: AppHandle<R>,
    device_id: String,
    path: String,
    title: String,
) -> Result<RemoteActionResultDto, String> {
    let target = find_remote_target(&app, &device_id)?;
    let cache_path = app_remote_threads_cache_path(&app);
    rename_remote_thread(&target, &path, &title, cache_path.as_deref()).await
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

// ---------------------------------------------------------------------------
// Live Remote PTY Terminal Streaming (Client Side — Desktop & Android)
// ---------------------------------------------------------------------------

const REMOTE_TERMINAL_DEFAULT_COLS: u16 = 100;
const REMOTE_TERMINAL_DEFAULT_ROWS: u16 = 28;
const REMOTE_TERMINAL_MIN_COLS: u16 = 20;
const REMOTE_TERMINAL_MAX_COLS: u16 = 300;
const REMOTE_TERMINAL_MIN_ROWS: u16 = 5;
const REMOTE_TERMINAL_MAX_ROWS: u16 = 120;
const REMOTE_TERMINAL_SCROLLBACK_LIMIT: i32 = 5_000;
const MAX_REMOTE_TERMINAL_SESSIONS: usize = 16;
const DEFAULT_REMOTE_TERM_POLL_WAIT_SECS: u32 = 15;
const DEFAULT_REMOTE_TERM_MAX_RECONNECTS: u32 = 12;
const DEFAULT_REMOTE_TERM_RETRY_DELAYS_MS: &[u64] = &[500, 1_000, 2_000, 4_000, 8_000, 10_000];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteTerminalSnapshotDto {
    pub session_id: String,
    pub remote_terminal_id: String,
    pub device_id: String,
    pub project: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worktree: Option<String>,
    pub title: String,
    pub cwd: String,
    pub cols: u16,
    pub rows: u16,
    /// `"running"` | `"reconnecting"` | `"exited"` | `"disconnected"` | `"failed"` | `"closed"`
    pub state: String,
    pub running: bool,
    pub exit_code: Option<i32>,
    pub reconnect_attempt: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_code: Option<String>,
    pub alt_screen: bool,
    pub cursor_row: usize,
    pub cursor_col: usize,
    pub cursor_visible: bool,
    pub cursor_shape: String,
    pub history_size: usize,
    pub history_rows: Vec<PtyRowDto>,
    pub screen_rows: Vec<PtyRowDto>,
}

#[derive(Debug, Clone)]
struct RemoteTerminalLiveState {
    status: String,
    running: bool,
    exit_code: Option<i32>,
    reconnect_attempt: u32,
    error: Option<String>,
    error_code: Option<String>,
}

enum RemoteTerminalWriteOp {
    Input {
        bytes: Vec<u8>,
        reply: Option<tauri::async_runtime::Sender<Result<(), String>>>,
    },
    Resize {
        cols: u16,
        rows: u16,
        reply: Option<tauri::async_runtime::Sender<Result<(), String>>>,
    },
}

struct RemoteTerminalHandle {
    session_id: String,
    remote_terminal_id: String,
    device_id: String,
    host_url: String,
    host_token: String,
    project: String,
    worktree: Option<String>,
    title: String,
    cwd: String,
    closed: Arc<AtomicBool>,
    wake: Arc<(Mutex<bool>, Condvar)>,
    live: Arc<Mutex<RemoteTerminalLiveState>>,
    terminal: Arc<Mutex<Terminal>>,
    writer_tx: Mutex<Option<tauri::async_runtime::Sender<RemoteTerminalWriteOp>>>,
    poll_task: Mutex<Option<tauri::async_runtime::JoinHandle<()>>>,
    writer_task: Mutex<Option<tauri::async_runtime::JoinHandle<()>>>,
}

impl RemoteTerminalHandle {
    fn snapshot(&self) -> RemoteTerminalSnapshotDto {
        let live = self.live.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let term = self.terminal.lock().unwrap_or_else(|e| e.into_inner());
        let base = snapshot_screen(
            &self.session_id,
            &self.project,
            &self.title,
            &self.cwd,
            true,
            live.running,
            live.exit_code,
            &term,
        );
        RemoteTerminalSnapshotDto {
            session_id: base.session_id,
            remote_terminal_id: self.remote_terminal_id.clone(),
            device_id: self.device_id.clone(),
            project: self.project.clone(),
            worktree: self.worktree.clone(),
            title: base.title,
            cwd: base.cwd,
            cols: base.cols,
            rows: base.rows,
            state: live.status,
            running: base.running,
            exit_code: base.exit_code,
            reconnect_attempt: live.reconnect_attempt,
            error: live.error,
            error_code: live.error_code,
            alt_screen: base.alt_screen,
            cursor_row: base.cursor_row,
            cursor_col: base.cursor_col,
            cursor_visible: base.cursor_visible,
            cursor_shape: base.cursor_shape,
            history_size: base.history_size,
            history_rows: base.history_rows,
            screen_rows: base.screen_rows,
        }
    }

    fn stop_local_tasks(&self) -> bool {
        let was_closed = self.closed.swap(true, Ordering::SeqCst);
        {
            let (lock, cv) = &*self.wake;
            *lock.lock().unwrap_or_else(|e| e.into_inner()) = true;
            cv.notify_all();
        }
        self.writer_tx
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        if let Some(handle) = self
            .poll_task
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        {
            handle.abort();
        }
        if let Some(handle) = self
            .writer_task
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        {
            handle.abort();
        }
        {
            let mut live = self.live.lock().unwrap_or_else(|e| e.into_inner());
            live.running = false;
            if live.status == "running" || live.status == "reconnecting" {
                live.status = "closed".to_owned();
            }
        }
        !was_closed
    }
}

async fn sleep_interruptible(
    wake: Arc<(Mutex<bool>, Condvar)>,
    closed: Arc<AtomicBool>,
    delay: Duration,
) -> bool {
    if closed.load(Ordering::SeqCst) {
        return false;
    }
    let closed_bg = Arc::clone(&closed);
    let _ = tauri::async_runtime::spawn_blocking(move || {
        let (lock, cv) = &*wake;
        let guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        if *guard || closed_bg.load(Ordering::SeqCst) {
            return;
        }
        let _ = cv.wait_timeout_while(guard, delay, |woken| {
            !*woken && !closed_bg.load(Ordering::SeqCst)
        });
    })
    .await;
    !closed.load(Ordering::SeqCst)
}

fn validate_remote_project_id(raw: &str) -> Result<&str, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("project is required".to_owned());
    }
    if trimmed == "."
        || trimmed == ".."
        || trimmed
            .chars()
            .any(|c| matches!(c, '/' | '\\' | '?' | '#') || c.is_control())
    {
        return Err(format!("Invalid remote project id '{trimmed}'"));
    }
    Ok(trimmed)
}

fn find_remote_terminal_host<R: Runtime>(
    app: &AppHandle<R>,
    device_id: &str,
) -> Result<PersistedAcpDevice, String> {
    let (host_id, relay) = split_remote_device_id(device_id)?;
    if relay.is_some() {
        return Err(
            "This device relays through another computer and has no remote terminal".to_owned(),
        );
    }
    if host_id == OWN_HOST_ID {
        return Err("Use the local terminal for this computer".to_owned());
    }
    find_paired_device(app, host_id)
}

async fn delete_remote_terminal_best_effort(
    host_url: &str,
    host_token: &str,
    remote_terminal_id: &str,
    timeout_secs: u64,
) {
    let Ok(client) = build_no_redirect_http_client(3, timeout_secs) else {
        return;
    };
    let url = endpoint_url(
        host_url,
        &format!("terminals/{}", percent_encoded(remote_terminal_id)),
    );
    let _ = http_delete_bounded(&client, &url, host_token, timeout_secs).await;
}

pub struct RemoteTerminalRuntime {
    next_id: AtomicU64,
    sessions: Arc<Mutex<HashMap<String, Arc<RemoteTerminalHandle>>>>,
    poll_wait_secs: u32,
    retry_delays_ms: Vec<u64>,
    max_reconnect_attempts: u32,
}

impl Default for RemoteTerminalRuntime {
    fn default() -> Self {
        Self::new()
    }
}

impl RemoteTerminalRuntime {
    pub fn new() -> Self {
        Self {
            next_id: AtomicU64::new(1),
            sessions: Arc::new(Mutex::new(HashMap::new())),
            poll_wait_secs: DEFAULT_REMOTE_TERM_POLL_WAIT_SECS,
            retry_delays_ms: DEFAULT_REMOTE_TERM_RETRY_DELAYS_MS.to_vec(),
            max_reconnect_attempts: DEFAULT_REMOTE_TERM_MAX_RECONNECTS,
        }
    }

    #[cfg(test)]
    fn with_timings(
        poll_wait_secs: u32,
        retry_delays_ms: Vec<u64>,
        max_reconnect_attempts: u32,
    ) -> Self {
        Self {
            next_id: AtomicU64::new(1),
            sessions: Arc::new(Mutex::new(HashMap::new())),
            poll_wait_secs,
            retry_delays_ms,
            max_reconnect_attempts,
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn open_session(
        &self,
        dev: PersistedAcpDevice,
        project: &str,
        worktree: Option<&str>,
        thread: Option<&str>,
        cols: Option<u16>,
        rows: Option<u16>,
        title_override: Option<&str>,
        on_update: Option<Arc<dyn Fn(RemoteTerminalSnapshotDto) + Send + Sync>>,
    ) -> Result<RemoteTerminalSnapshotDto, String> {
        let proj = validate_remote_project_id(project)?;
        {
            let mut guard = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
            if guard.len() >= MAX_REMOTE_TERMINAL_SESSIONS {
                guard.retain(|_, h| h.live.lock().unwrap_or_else(|e| e.into_inner()).running);
            }
            if guard.len() >= MAX_REMOTE_TERMINAL_SESSIONS {
                return Err(format!(
                    "Maximum number of concurrent remote terminal sessions ({MAX_REMOTE_TERMINAL_SESSIONS}) reached"
                ));
            }
        }

        let cols = cols
            .unwrap_or(REMOTE_TERMINAL_DEFAULT_COLS)
            .clamp(REMOTE_TERMINAL_MIN_COLS, REMOTE_TERMINAL_MAX_COLS);
        let rows = rows
            .unwrap_or(REMOTE_TERMINAL_DEFAULT_ROWS)
            .clamp(REMOTE_TERMINAL_MIN_ROWS, REMOTE_TERMINAL_MAX_ROWS);

        let clean_worktree = worktree
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        let clean_thread = thread
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);

        let mut body = serde_json::Map::new();
        body.insert("columns".to_owned(), json!(cols));
        body.insert("rows".to_owned(), json!(rows));
        if let Some(ref wt) = clean_worktree {
            body.insert("worktree".to_owned(), Value::String(wt.clone()));
        }
        if let Some(ref th) = clean_thread {
            body.insert("thread".to_owned(), Value::String(th.clone()));
        }

        let client = build_no_redirect_http_client(5, DEFAULT_ACTION_TIMEOUT_SECS)?;
        let open_url = endpoint_url(
            &dev.url,
            &format!("projects/{}/terminals", percent_encoded(proj)),
        );
        let (status, resp_body) = http_post_json_bounded(
            &client,
            &open_url,
            &dev.token,
            &Value::Object(body),
            DEFAULT_ACTION_TIMEOUT_SECS,
        )
        .await?;
        if status != 200 && status != 201 {
            let (code, msg) = extract_api_error_message(status, &resp_body);
            if status == 404 && matches!(code.as_str(), "no_terminals" | "not_found") {
                return Err(format!("no_terminals: {msg}"));
            }
            return Err(format!("{code}: {msg}"));
        }
        let parsed: Value = serde_json::from_slice(&resp_body)
            .map_err(|_| "Malformed JSON in remote terminal open response".to_owned())?;
        let remote_terminal_id = parsed
            .get("terminal")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| "Remote host returned no terminal id".to_owned())?
            .to_owned();

        let seq = self.next_id.fetch_add(1, Ordering::SeqCst);
        let session_id = format!("rpty-{seq}");
        let title = title_override
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| {
                if dev.name.trim().is_empty() {
                    proj.to_owned()
                } else {
                    format!("{} · {proj}", dev.name.trim())
                }
            });
        let cwd = clean_worktree.clone().unwrap_or_else(|| proj.to_owned());
        let term = Terminal::new(
            i32::from(cols),
            i32::from(rows),
            REMOTE_TERMINAL_SCROLLBACK_LIMIT,
        );

        let (writer_tx, mut writer_rx) =
            tauri::async_runtime::channel::<RemoteTerminalWriteOp>(256);
        let handle = Arc::new(RemoteTerminalHandle {
            session_id: session_id.clone(),
            remote_terminal_id: remote_terminal_id.clone(),
            device_id: dev.id.clone(),
            host_url: dev.url.clone(),
            host_token: dev.token.clone(),
            project: proj.to_owned(),
            worktree: clean_worktree,
            title,
            cwd,
            closed: Arc::new(AtomicBool::new(false)),
            wake: Arc::new((Mutex::new(false), Condvar::new())),
            live: Arc::new(Mutex::new(RemoteTerminalLiveState {
                status: "running".to_owned(),
                running: true,
                exit_code: None,
                reconnect_attempt: 0,
                error: None,
                error_code: None,
            })),
            terminal: Arc::new(Mutex::new(term)),
            writer_tx: Mutex::new(Some(writer_tx)),
            poll_task: Mutex::new(None),
            writer_task: Mutex::new(None),
        });

        // Dedicated FIFO input + resize writer task.
        let writer_handle = {
            let h = Arc::clone(&handle);
            tauri::async_runtime::spawn(async move {
                let Ok(write_client) =
                    build_no_redirect_http_client(5, DEFAULT_ACTION_TIMEOUT_SECS)
                else {
                    return;
                };
                let input_url = endpoint_url(
                    &h.host_url,
                    &format!("terminals/{}/input", percent_encoded(&h.remote_terminal_id)),
                );
                let resize_url = endpoint_url(
                    &h.host_url,
                    &format!(
                        "terminals/{}/resize",
                        percent_encoded(&h.remote_terminal_id)
                    ),
                );
                while let Some(op) = writer_rx.recv().await {
                    if h.closed.load(Ordering::SeqCst) {
                        break;
                    }
                    match op {
                        RemoteTerminalWriteOp::Input { bytes, reply } => {
                            let mut outcome: Result<(), String> = Ok(());
                            for chunk in bytes.chunks(MAX_TERMINAL_INPUT_BYTES) {
                                if h.closed.load(Ordering::SeqCst) {
                                    outcome = Err("Remote terminal session closed".to_owned());
                                    break;
                                }
                                let encoded = base64::encode(chunk);
                                let payload = json!({ "data": encoded });
                                let mut sent = false;
                                for attempt in 0..3_u32 {
                                    match http_post_json_bounded(
                                        &write_client,
                                        &input_url,
                                        &h.host_token,
                                        &payload,
                                        DEFAULT_ACTION_TIMEOUT_SECS,
                                    )
                                    .await
                                    {
                                        Ok((200..=299, _)) => {
                                            sent = true;
                                            break;
                                        }
                                        Ok((status, body)) if status >= 500 && attempt < 2 => {
                                            let _ = (status, body);
                                            if !sleep_interruptible(
                                                Arc::clone(&h.wake),
                                                Arc::clone(&h.closed),
                                                Duration::from_millis(250 * u64::from(attempt + 1)),
                                            )
                                            .await
                                            {
                                                outcome = Err(
                                                    "Remote terminal session closed".to_owned()
                                                );
                                                break;
                                            }
                                        }
                                        Ok((status, body)) => {
                                            let (code, msg) =
                                                extract_api_error_message(status, &body);
                                            outcome = Err(format!("{code}: {msg}"));
                                            break;
                                        }
                                        Err(err) if attempt < 2 => {
                                            let _ = err;
                                            if !sleep_interruptible(
                                                Arc::clone(&h.wake),
                                                Arc::clone(&h.closed),
                                                Duration::from_millis(250 * u64::from(attempt + 1)),
                                            )
                                            .await
                                            {
                                                outcome = Err(
                                                    "Remote terminal session closed".to_owned()
                                                );
                                                break;
                                            }
                                        }
                                        Err(err) => {
                                            outcome = Err(err);
                                            break;
                                        }
                                    }
                                }
                                if !sent {
                                    break;
                                }
                            }
                            if let Some(tx) = reply {
                                let _ = tx.send(outcome).await;
                            }
                        }
                        RemoteTerminalWriteOp::Resize { cols, rows, reply } => {
                            let payload = json!({ "columns": cols, "rows": rows });
                            let outcome = match http_post_json_bounded(
                                &write_client,
                                &resize_url,
                                &h.host_token,
                                &payload,
                                DEFAULT_ACTION_TIMEOUT_SECS,
                            )
                            .await
                            {
                                Ok((200..=299, _)) => Ok(()),
                                Ok((status, body)) => {
                                    let (code, msg) = extract_api_error_message(status, &body);
                                    Err(format!("{code}: {msg}"))
                                }
                                Err(err) => Err(err),
                            };
                            if let Some(tx) = reply {
                                let _ = tx.send(outcome).await;
                            }
                        }
                    }
                }
            })
        };

        // Long-polling output streaming + automatic reconnect task.
        let poll_wait_secs = self.poll_wait_secs;
        let retry_delays_ms = self.retry_delays_ms.clone();
        let max_reconnect_attempts = self.max_reconnect_attempts;
        let poll_handle = {
            let h = Arc::clone(&handle);
            tauri::async_runtime::spawn(async move {
                let poll_timeout = u64::from(poll_wait_secs) + 10;
                let Ok(poll_client) = build_no_redirect_http_client(5, poll_timeout) else {
                    return;
                };
                let mut next_offset: i64 = 0;
                let mut reconnect_attempts: u32 = 0;

                while !h.closed.load(Ordering::SeqCst) {
                    let out_url = endpoint_url(
                        &h.host_url,
                        &format!(
                            "terminals/{}/output?from={next_offset}&wait={poll_wait_secs}",
                            percent_encoded(&h.remote_terminal_id)
                        ),
                    );
                    match http_get_bounded(&poll_client, &out_url, &h.host_token, poll_timeout)
                        .await
                    {
                        Ok((200, body)) => {
                            if h.closed.load(Ordering::SeqCst) {
                                break;
                            }
                            let Ok(parsed) = serde_json::from_slice::<Value>(&body) else {
                                // Malformed response: treat as transient server glitch.
                                reconnect_attempts += 1;
                                if reconnect_attempts > max_reconnect_attempts {
                                    {
                                        let mut live =
                                            h.live.lock().unwrap_or_else(|e| e.into_inner());
                                        live.status = "disconnected".to_owned();
                                        live.running = false;
                                        live.error =
                                            Some("Invalid JSON in terminal output".to_owned());
                                        live.error_code = Some("bad_answer".to_owned());
                                    }
                                    if let Some(ref emit) = on_update {
                                        emit(h.snapshot());
                                    }
                                    break;
                                }
                                let delay_ms = retry_delays_ms
                                    .get((reconnect_attempts - 1) as usize)
                                    .or_else(|| retry_delays_ms.last())
                                    .copied()
                                    .unwrap_or(1_000);
                                if !sleep_interruptible(
                                    Arc::clone(&h.wake),
                                    Arc::clone(&h.closed),
                                    Duration::from_millis(delay_ms),
                                )
                                .await
                                {
                                    break;
                                }
                                continue;
                            };

                            let was_reconnecting = reconnect_attempts > 0;
                            reconnect_attempts = 0;

                            let b64 = parsed.get("data").and_then(Value::as_str).unwrap_or("");
                            let raw_bytes = if b64.is_empty() {
                                Vec::new()
                            } else {
                                base64::decode_lenient(b64.as_bytes())
                            };
                            if let Some(n) = parsed.get("next").and_then(Value::as_i64) {
                                next_offset = next_offset.max(n);
                            }
                            let exited = parsed
                                .get("exited")
                                .and_then(Value::as_bool)
                                .unwrap_or(false);
                            let exit_code = parsed
                                .get("exitCode")
                                .and_then(Value::as_i64)
                                .map(|c| c as i32);

                            let mut reply_bytes = Vec::new();
                            if !raw_bytes.is_empty() {
                                let mut term = h.terminal.lock().unwrap_or_else(|e| e.into_inner());
                                term.feed(&raw_bytes);
                                for ev in term.take_events() {
                                    if let TermEvent::Reply(r) = ev {
                                        reply_bytes.push(r);
                                    }
                                }
                            }
                            for reply in reply_bytes {
                                let tx_opt = h
                                    .writer_tx
                                    .lock()
                                    .unwrap_or_else(|e| e.into_inner())
                                    .clone();
                                if let Some(tx) = tx_opt {
                                    let _ = tx.try_send(RemoteTerminalWriteOp::Input {
                                        bytes: reply,
                                        reply: None,
                                    });
                                }
                            }

                            if exited {
                                {
                                    let mut live = h.live.lock().unwrap_or_else(|e| e.into_inner());
                                    live.status = "exited".to_owned();
                                    live.running = false;
                                    live.exit_code = exit_code.or(Some(0));
                                    live.reconnect_attempt = 0;
                                    live.error = None;
                                    live.error_code = None;
                                }
                                if let Some(ref emit) = on_update {
                                    emit(h.snapshot());
                                }
                                // Free the host's terminal slot now that all trailing bytes arrived.
                                if !h.closed.swap(true, Ordering::SeqCst) {
                                    delete_remote_terminal_best_effort(
                                        &h.host_url,
                                        &h.host_token,
                                        &h.remote_terminal_id,
                                        5,
                                    )
                                    .await;
                                }
                                break;
                            }

                            if was_reconnecting {
                                let mut live = h.live.lock().unwrap_or_else(|e| e.into_inner());
                                live.status = "running".to_owned();
                                live.running = true;
                                live.reconnect_attempt = 0;
                                live.error = None;
                                live.error_code = None;
                            }

                            if (!raw_bytes.is_empty() || was_reconnecting)
                                && let Some(ref emit) = on_update
                            {
                                emit(h.snapshot());
                            }
                        }
                        Ok((404, body)) => {
                            if h.closed.load(Ordering::SeqCst) {
                                break;
                            }
                            let (code, msg) = extract_api_error_message(404, &body);
                            {
                                let mut live = h.live.lock().unwrap_or_else(|e| e.into_inner());
                                live.status = "disconnected".to_owned();
                                live.running = false;
                                live.reconnect_attempt = 0;
                                live.error = Some(msg);
                                live.error_code = Some(code);
                            }
                            if let Some(ref emit) = on_update {
                                emit(h.snapshot());
                            }
                            break;
                        }
                        Ok((status, body)) if status == 401 || status == 403 => {
                            if h.closed.load(Ordering::SeqCst) {
                                break;
                            }
                            let (code, msg) = extract_api_error_message(status, &body);
                            {
                                let mut live = h.live.lock().unwrap_or_else(|e| e.into_inner());
                                live.status = "failed".to_owned();
                                live.running = false;
                                live.reconnect_attempt = 0;
                                live.error = Some(msg);
                                live.error_code = Some(code);
                            }
                            if let Some(ref emit) = on_update {
                                emit(h.snapshot());
                            }
                            break;
                        }
                        Ok((status, body)) if status >= 500 => {
                            if h.closed.load(Ordering::SeqCst) {
                                break;
                            }
                            let (code, msg) = extract_api_error_message(status, &body);
                            reconnect_attempts += 1;
                            if reconnect_attempts > max_reconnect_attempts {
                                {
                                    let mut live = h.live.lock().unwrap_or_else(|e| e.into_inner());
                                    live.status = "disconnected".to_owned();
                                    live.running = false;
                                    live.reconnect_attempt = reconnect_attempts;
                                    live.error = Some(msg);
                                    live.error_code = Some(code);
                                }
                                if let Some(ref emit) = on_update {
                                    emit(h.snapshot());
                                }
                                break;
                            }
                            {
                                let mut live = h.live.lock().unwrap_or_else(|e| e.into_inner());
                                live.status = "reconnecting".to_owned();
                                live.running = true;
                                live.reconnect_attempt = reconnect_attempts;
                                live.error = Some(msg);
                                live.error_code = Some(code);
                            }
                            if let Some(ref emit) = on_update {
                                emit(h.snapshot());
                            }
                            let delay_ms = retry_delays_ms
                                .get((reconnect_attempts - 1) as usize)
                                .or_else(|| retry_delays_ms.last())
                                .copied()
                                .unwrap_or(1_000);
                            if !sleep_interruptible(
                                Arc::clone(&h.wake),
                                Arc::clone(&h.closed),
                                Duration::from_millis(delay_ms),
                            )
                            .await
                            {
                                break;
                            }
                        }
                        Ok((status, body)) => {
                            if h.closed.load(Ordering::SeqCst) {
                                break;
                            }
                            let (code, msg) = extract_api_error_message(status, &body);
                            {
                                let mut live = h.live.lock().unwrap_or_else(|e| e.into_inner());
                                live.status = "failed".to_owned();
                                live.running = false;
                                live.error = Some(msg);
                                live.error_code = Some(code);
                            }
                            if let Some(ref emit) = on_update {
                                emit(h.snapshot());
                            }
                            break;
                        }
                        Err(err) => {
                            if h.closed.load(Ordering::SeqCst) {
                                break;
                            }
                            reconnect_attempts += 1;
                            if reconnect_attempts > max_reconnect_attempts {
                                {
                                    let mut live = h.live.lock().unwrap_or_else(|e| e.into_inner());
                                    live.status = "disconnected".to_owned();
                                    live.running = false;
                                    live.reconnect_attempt = reconnect_attempts;
                                    live.error = Some(err);
                                    live.error_code = Some("unreachable".to_owned());
                                }
                                if let Some(ref emit) = on_update {
                                    emit(h.snapshot());
                                }
                                break;
                            }
                            {
                                let mut live = h.live.lock().unwrap_or_else(|e| e.into_inner());
                                live.status = "reconnecting".to_owned();
                                live.running = true;
                                live.reconnect_attempt = reconnect_attempts;
                                live.error = Some(err);
                                live.error_code = Some("network".to_owned());
                            }
                            if let Some(ref emit) = on_update {
                                emit(h.snapshot());
                            }
                            let delay_ms = retry_delays_ms
                                .get((reconnect_attempts - 1) as usize)
                                .or_else(|| retry_delays_ms.last())
                                .copied()
                                .unwrap_or(1_000);
                            if !sleep_interruptible(
                                Arc::clone(&h.wake),
                                Arc::clone(&h.closed),
                                Duration::from_millis(delay_ms),
                            )
                            .await
                            {
                                break;
                            }
                        }
                    }
                }
            })
        };

        *handle.writer_task.lock().unwrap_or_else(|e| e.into_inner()) = Some(writer_handle);
        *handle.poll_task.lock().unwrap_or_else(|e| e.into_inner()) = Some(poll_handle);

        let snap = handle.snapshot();
        {
            let mut guard = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
            guard.insert(session_id, handle);
        }
        Ok(snap)
    }

    pub(crate) async fn send_input(
        &self,
        session_id: &str,
        data: Option<&str>,
        key_name: Option<&str>,
        modifiers: Option<&PtyKeyModifiersDto>,
        is_paste: bool,
    ) -> Result<(), String> {
        let handle = self.get_session(session_id)?;
        if handle.closed.load(Ordering::SeqCst) {
            return Err("Remote terminal session is closed".to_owned());
        }
        let bytes = if let Some(kname) = key_name.filter(|s| !s.is_empty()) {
            let term = handle.terminal.lock().unwrap_or_else(|e| e.into_inner());
            let modes = *term.modes();
            encode_dom_key_input(kname, data, modifiers, &modes)
        } else if let Some(raw) = data {
            if is_paste {
                let term = handle.terminal.lock().unwrap_or_else(|e| e.into_inner());
                encode_paste(raw, term.modes().bracketed_paste)
            } else {
                raw.as_bytes().to_vec()
            }
        } else {
            Vec::new()
        };
        if bytes.is_empty() {
            return Ok(());
        }
        let tx = handle
            .writer_tx
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
            .ok_or_else(|| "Remote terminal session is closed".to_owned())?;
        let (reply_tx, mut reply_rx) = tauri::async_runtime::channel::<Result<(), String>>(1);
        tx.send(RemoteTerminalWriteOp::Input {
            bytes,
            reply: Some(reply_tx),
        })
        .await
        .map_err(|_| "Remote terminal writer is closed".to_owned())?;
        reply_rx
            .recv()
            .await
            .unwrap_or(Err("Remote terminal session closed".to_owned()))
    }

    pub(crate) async fn resize_session(
        &self,
        session_id: &str,
        cols: u16,
        rows: u16,
    ) -> Result<RemoteTerminalSnapshotDto, String> {
        let handle = self.get_session(session_id)?;
        let cols = cols.clamp(REMOTE_TERMINAL_MIN_COLS, REMOTE_TERMINAL_MAX_COLS);
        let rows = rows.clamp(REMOTE_TERMINAL_MIN_ROWS, REMOTE_TERMINAL_MAX_ROWS);
        {
            let mut term = handle.terminal.lock().unwrap_or_else(|e| e.into_inner());
            term.resize(i32::from(cols), i32::from(rows));
        }
        let writer_tx = {
            handle
                .writer_tx
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone()
        };
        if !handle.closed.load(Ordering::SeqCst)
            && let Some(tx) = writer_tx
        {
            let (reply_tx, mut reply_rx) = tauri::async_runtime::channel::<Result<(), String>>(1);
            if tx
                .send(RemoteTerminalWriteOp::Resize {
                    cols,
                    rows,
                    reply: Some(reply_tx),
                })
                .await
                .is_ok()
            {
                let _ = reply_rx.recv().await;
            }
        }
        Ok(handle.snapshot())
    }

    pub(crate) fn snapshot(&self, session_id: &str) -> Result<RemoteTerminalSnapshotDto, String> {
        let handle = self.get_session(session_id)?;
        Ok(handle.snapshot())
    }

    pub(crate) async fn close_session(&self, session_id: &str) -> bool {
        let removed = {
            let mut guard = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
            guard.remove(session_id)
        };
        let Some(handle) = removed else {
            return false;
        };
        let needs_remote_delete = handle.stop_local_tasks();
        if needs_remote_delete {
            delete_remote_terminal_best_effort(
                &handle.host_url,
                &handle.host_token,
                &handle.remote_terminal_id,
                5,
            )
            .await;
        }
        true
    }

    /// Stops every open remote PTY session and best-effort sends `DELETE` to each host so no
    /// remote shell is orphaned when the app exits.
    pub fn close_all(&self) {
        let handles: Vec<Arc<RemoteTerminalHandle>> = {
            let mut guard = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
            guard.drain().map(|(_, h)| h).collect()
        };
        let mut to_delete: Vec<(String, String, String)> = Vec::new();
        for handle in handles {
            if handle.stop_local_tasks() {
                to_delete.push((
                    handle.host_url.clone(),
                    handle.host_token.clone(),
                    handle.remote_terminal_id.clone(),
                ));
            }
        }
        if to_delete.is_empty() {
            return;
        }
        let join = std::thread::spawn(move || {
            tauri::async_runtime::block_on(async move {
                let mut tasks = Vec::with_capacity(to_delete.len());
                for (url, token, tid) in to_delete {
                    tasks.push(tauri::async_runtime::spawn(async move {
                        delete_remote_terminal_best_effort(&url, &token, &tid, 2).await;
                    }));
                }
                for task in tasks {
                    let _ = task.await;
                }
            });
        });
        let _ = join.join();
    }

    fn get_session(&self, session_id: &str) -> Result<Arc<RemoteTerminalHandle>, String> {
        let guard = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        guard
            .get(session_id)
            .cloned()
            .ok_or_else(|| format!("ENOENT: remote terminal session not found: {session_id}"))
    }
}

impl Drop for RemoteTerminalRuntime {
    fn drop(&mut self) {
        self.close_all();
    }
}

/// Opens a live remote PTY terminal session on a paired host (`POST /acp/v1/projects/<id>/terminals`)
/// and streams decoded `brulion-term` screen snapshots over `brulion://remote-terminal-output`.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn acp_remote_terminal_open<R: Runtime>(
    app: AppHandle<R>,
    device_id: String,
    project: String,
    worktree: Option<String>,
    thread: Option<String>,
    cols: Option<u16>,
    rows: Option<u16>,
    title: Option<String>,
) -> Result<RemoteTerminalSnapshotDto, String> {
    let dev = find_remote_terminal_host(&app, &device_id)?;
    let runtime = app.state::<RemoteTerminalRuntime>();
    let emit_app = app.clone();
    let on_update: Arc<dyn Fn(RemoteTerminalSnapshotDto) + Send + Sync> = Arc::new(move |snap| {
        let _ = emit_app.emit(EVENT_REMOTE_TERMINAL_OUTPUT, snap);
    });
    runtime
        .open_session(
            dev,
            &project,
            worktree.as_deref(),
            thread.as_deref(),
            cols,
            rows,
            title.as_deref(),
            Some(on_update),
        )
        .await
}

/// Sends keyboard input, paste, or raw UTF-8 text to a live remote PTY session in FIFO order.
#[tauri::command]
pub async fn acp_remote_terminal_input<R: Runtime>(
    app: AppHandle<R>,
    session_id: String,
    data: Option<String>,
    key_name: Option<String>,
    modifiers: Option<PtyKeyModifiersDto>,
    is_paste: Option<bool>,
) -> Result<CodeOkDto, String> {
    let runtime = app.state::<RemoteTerminalRuntime>();
    runtime
        .send_input(
            &session_id,
            data.as_deref(),
            key_name.as_deref(),
            modifiers.as_ref(),
            is_paste.unwrap_or(false),
        )
        .await?;
    Ok(CodeOkDto { ok: true })
}

/// Resizes a live remote PTY session locally and on the paired host.
#[tauri::command]
pub async fn acp_remote_terminal_resize<R: Runtime>(
    app: AppHandle<R>,
    session_id: String,
    cols: u16,
    rows: u16,
) -> Result<RemoteTerminalSnapshotDto, String> {
    let runtime = app.state::<RemoteTerminalRuntime>();
    runtime.resize_session(&session_id, cols, rows).await
}

/// Returns the current screen snapshot and status of a live remote PTY session.
#[tauri::command]
pub fn acp_remote_terminal_snapshot<R: Runtime>(
    app: AppHandle<R>,
    session_id: String,
) -> Result<RemoteTerminalSnapshotDto, String> {
    let runtime = app.state::<RemoteTerminalRuntime>();
    runtime.snapshot(&session_id)
}

/// Stops streaming and closes a remote PTY session on the paired host (`DELETE /acp/v1/terminals/<t>`).
#[tauri::command]
pub async fn acp_remote_terminal_close<R: Runtime>(
    app: AppHandle<R>,
    session_id: String,
) -> Result<CodeOkDto, String> {
    let runtime = app.state::<RemoteTerminalRuntime>();
    let _ = runtime.close_session(&session_id).await;
    Ok(CodeOkDto { ok: true })
}

// ---------------------------------------------------------------------------
// Publishing this device's conversations to its hosts (a phone: `POST devices/publish`,
// `GET devices/inbox?wait=`, `POST devices/done`)
// ---------------------------------------------------------------------------

/// Set to `1`, a computer publishes its conversations to the hosts it is paired with as a phone
/// always does (the desktop app's end-to-end tests; a computer that does not serve itself).
const DEVICE_PUBLISH_VARIABLE: &str = "BRULION_DEVICE_PUBLISH";

/// When the publisher does what (docs/CODE.md "The user's devices and their threads", 3. and 4.).
#[derive(Debug, Clone, Copy)]
struct PublisherTimings {
    /// Two publications are at least this far apart ("at most twice a second").
    min_interval: Duration,
    /// Published again after this long with nothing changed (the host's `lastSeen`).
    republish: Duration,
    /// A host that was not reached, or failed, is tried again after this.
    retry: Duration,
    /// A host without the endpoints (an older one: 404) is tried again after this.
    retry_old: Duration,
    /// The inbox's long poll (`wait=`).
    inbox_wait_secs: u32,
    /// How often the conversations' revision is looked at.
    tick: Duration,
    /// How often the paired hosts are read again (the app's state file, their tokens).
    hosts_refresh: Duration,
}

impl Default for PublisherTimings {
    fn default() -> Self {
        Self {
            min_interval: Duration::from_millis(500),
            republish: Duration::from_secs(60),
            retry: Duration::from_secs(15),
            retry_old: Duration::from_secs(10 * 60),
            inbox_wait_secs: INBOX_WAIT_SECONDS.max(0) as u32,
            tick: Duration::from_millis(500),
            hosts_refresh: Duration::from_secs(10),
        }
    }
}

/// What the publisher needs of the app: the hosts it is paired with, its conversations as
/// `chatLive` gives them, and the handlers of what another device asks (`chatSend` …).
trait PublisherApp: Send + Sync + 'static {
    fn hosts(&self) -> Vec<PersistedAcpDevice>;
    fn revision(&self) -> u64;
    fn live(&self, watch_path: Option<&str>) -> Value;
    fn call(&self, method: &str, params: &Value) -> Result<Value, (String, String)>;
}

struct TauriPublisherApp<R: Runtime> {
    app: AppHandle<R>,
}

impl<R: Runtime> PublisherApp for TauriPublisherApp<R> {
    fn hosts(&self) -> Vec<PersistedAcpDevice> {
        self.app
            .try_state::<AcpAgentsRuntime>()
            .map(|acp| acp.paired_devices_raw())
            .unwrap_or_default()
    }

    fn revision(&self) -> u64 {
        chat_live_revision()
    }

    fn live(&self, watch_path: Option<&str>) -> Value {
        host_chat_live(&self.app, watch_path)
    }

    fn call(&self, method: &str, params: &Value) -> Result<Value, (String, String)> {
        match method {
            "chatRead" => host_chat_read(&self.app, params),
            "chatSend" => host_chat_send(&self.app, params),
            "chatStart" => host_chat_start(&self.app, params),
            "chatStop" => host_chat_stop(&self.app, params),
            "chatAnswer" => host_chat_answer(&self.app, params),
            "chatOption" => host_chat_option(&self.app, params),
            "chatResume" => host_chat_resume(&self.app, params),
            "chatDelete" => host_chat_delete(&self.app, params),
            "chatRename" => host_chat_rename(&self.app, params),
            _ => Err((
                control_error::NOT_FOUND.to_owned(),
                "No such request here".to_owned(),
            )),
        }
    }
}

fn serde_to_qt_object(value: &Value) -> Option<QtObject> {
    let bytes = serde_json::to_vec(value).ok()?;
    match parse_qt_json(&bytes) {
        Ok(QtValue::Object(o)) => Some(o),
        _ => None,
    }
}

/// What this device publishes: its conversations (`chatLive`'s list), the full state of those
/// another device follows now (`watch`, as the host said last), and who may do what on them —
/// every device paired with that host, within what the host itself lets each do.
fn build_device_publication(
    app: &dyn PublisherApp,
    kind: DeviceKind,
    watch: &[String],
) -> DevicePublication {
    let mut publication = DevicePublication {
        kind,
        ..DevicePublication::default()
    };
    publication.allow.insert("*".to_owned(), Scopes::ALL);
    if let Some(chats) =
        serde_to_qt_object(&app.live(None)).and_then(|o| RemoteChats::from_json(&o))
    {
        publication.chats = chats;
        publication.chats.detail = None;
    }
    for path in watch.iter().take(MAX_WATCHED) {
        let detail = serde_to_qt_object(&app.live(Some(path)))
            .and_then(|o| RemoteChats::from_json(&o))
            .and_then(|chats| chats.detail)
            .filter(|detail| detail.path.eq_ignore_ascii_case(path));
        if let Some(detail) = detail
            && !publication
                .details
                .iter()
                .any(|d| d.path.eq_ignore_ascii_case(&detail.path))
        {
            publication.details.push(detail);
        }
    }
    publication
}

/// What a host said to a request of the publisher.
#[derive(Debug, Clone, PartialEq)]
enum HostAnswer {
    /// 200: its JSON object.
    Ok(QtObject),
    /// 404: a host that does not list devices (an older one).
    Old,
    /// 401: this device is not paired there (any more), or its pairing ran out.
    Unpaired(String),
    /// Not reached, or anything else.
    Failed(String),
}

fn host_answer(result: Result<(u16, Vec<u8>), String>) -> HostAnswer {
    match result {
        Ok((200, body)) => match parse_qt_json(&body) {
            Ok(QtValue::Object(o)) => HostAnswer::Ok(o),
            _ => HostAnswer::Failed("Invalid JSON from remote host".to_owned()),
        },
        Ok((401, body)) => HostAnswer::Unpaired(extract_api_error_message(401, &body).1),
        Ok((404, _)) => HostAnswer::Old,
        Ok((status, body)) => HostAnswer::Failed(extract_api_error_message(status, &body).1),
        Err(err) => HostAnswer::Failed(err),
    }
}

/// `POST devices/publish`.
async fn publish_to_host(
    client: &tauri_plugin_http::reqwest::Client,
    host: &PersistedAcpDevice,
    publication: &DevicePublication,
) -> HostAnswer {
    let body = qt_to_serde(&QtValue::Object(publication.to_json()));
    let url = endpoint_url(&host.url, "devices/publish");
    host_answer(
        http_post_json_bounded(
            client,
            &url,
            &host.token,
            &body,
            DEFAULT_ACTION_TIMEOUT_SECS,
        )
        .await,
    )
}

/// `GET devices/inbox?wait=`: a long poll, answered at once when another device asks something
/// of this one or opens one of its conversations.
async fn poll_host_inbox(
    client: &tauri_plugin_http::reqwest::Client,
    host: &PersistedAcpDevice,
    wait_secs: u32,
) -> HostAnswer {
    let url = endpoint_url(&host.url, &format!("devices/inbox?wait={wait_secs}"));
    host_answer(http_get_bounded(client, &url, &host.token, u64::from(wait_secs) + 10).await)
}

/// One thing another device asks of this one, as the host's inbox hands it over.
#[derive(Debug, Clone, PartialEq)]
struct InboxItem {
    id: String,
    endpoint: String,
    body: Value,
}

/// The requests of an inbox answer: each with an id (so that every one of them is answered,
/// also one this version does not know), [`MAX_INBOX_REQUESTS`] at most.
fn inbox_items(answer: &QtObject) -> Vec<InboxItem> {
    let mut out = Vec::new();
    for item in answer.value("requests").items() {
        if out.len() >= MAX_INBOX_REQUESTS {
            break;
        }
        let item = item.to_object();
        let id = item.value("id").to_qstring();
        if !is_published_device_id(&id) {
            continue;
        }
        out.push(InboxItem {
            id,
            endpoint: item.value("endpoint").to_qstring(),
            body: qt_to_serde(item.value("body")),
        });
    }
    out
}

/// The app's handler of a `chats/…` request another device sends through the host.
fn inbox_method(endpoint: &str) -> Option<&'static str> {
    match endpoint {
        "chats/page" => Some("chatRead"),
        "chats/send" => Some("chatSend"),
        "chats/start" => Some("chatStart"),
        "chats/stop" => Some("chatStop"),
        "chats/answer" => Some("chatAnswer"),
        "chats/option" => Some("chatOption"),
        "chats/resume" => Some("chatResume"),
        "chats/delete" => Some("chatDelete"),
        "chats/rename" => Some("chatRename"),
        _ => None,
    }
}

/// What this device says to a request (`POST devices/done`).
#[derive(Debug, Clone, PartialEq)]
struct InboxAnswer {
    ok: bool,
    code: String,
    message: String,
    result: Value,
}

impl InboxAnswer {
    fn refused(code: &str, message: &str) -> Self {
        Self {
            ok: false,
            code: code.to_owned(),
            message: message.to_owned(),
            result: Value::Null,
        }
    }
}

/// Runs what another device asked as if this device's own user had (the same handlers the
/// desktop app's `acp serve` reaches over its socket), and words the answer as a host words its
/// own app's: `{path, text}` for `chats/page`, otherwise the conversation's `path` and the
/// request's flag/title — never the full internal thread object.
///
/// `host`: the id of the host it came through.
fn answer_inbox_request(app: &dyn PublisherApp, host: &str, item: &InboxItem) -> InboxAnswer {
    let Some(method) = inbox_method(&item.endpoint) else {
        return InboxAnswer::refused("not_found", "No such request here");
    };
    let mut params = item.body.clone();
    let Some(map) = params.as_object_mut() else {
        return InboxAnswer::refused("bad_request", "A JSON object is needed");
    };
    // Who asked is the host's to know (it checked what that device may do), and so is the
    // device's own id. A message's `id` is one of the device that asked, through this host.
    let from = map.remove("from");
    map.remove("device");
    if matches!(method, "chatSend" | "chatStart") && map.contains_key("id") {
        let from = from.as_ref().and_then(Value::as_str).unwrap_or_default();
        map.insert("from".to_owned(), Value::String(format!("{host}/{from}")));
    }
    match app.call(method, &params) {
        Ok(answered) => {
            let mut result = serde_json::Map::new();
            if item.endpoint == "chats/page" {
                if let Some(path) = answered.get("path").and_then(Value::as_str) {
                    result.insert("path".to_owned(), Value::String(path.to_owned()));
                }
                if let Some(text) = answered.get("text").and_then(Value::as_str) {
                    if text.len() > MAX_REMOTE_PAGE_BYTES {
                        return InboxAnswer::refused(
                            "too_large",
                            "Conversation transcript exceeds the relay page limit",
                        );
                    }
                    result.insert("text".to_owned(), Value::String(text.to_owned()));
                }
                let result_val = Value::Object(result);
                if serde_json::to_vec(&result_val)
                    .is_ok_and(|bytes| bytes.len() > MAX_INBOX_PAGE_RESULT_BYTES)
                {
                    return InboxAnswer::refused(
                        "too_large",
                        "Conversation transcript exceeds the relay page limit",
                    );
                }
                return InboxAnswer {
                    ok: true,
                    code: String::new(),
                    message: String::new(),
                    result: result_val,
                };
            } else {
                for key in ["path", "stopped", "answered", "resumed", "deleted", "title"] {
                    if let Some(value) = answered.get(key)
                        && (value.is_string() || value.is_boolean())
                    {
                        result.insert(key.to_owned(), value.clone());
                    }
                }
            }
            InboxAnswer {
                ok: true,
                code: String::new(),
                message: String::new(),
                result: Value::Object(result),
            }
        }
        Err((code, message)) => InboxAnswer::refused(&code, &message),
    }
}

/// `POST devices/done {id, ok, code?, message?, result?}`.
async fn report_inbox_done(
    client: &tauri_plugin_http::reqwest::Client,
    host: &PersistedAcpDevice,
    id: &str,
    endpoint: &str,
    answer: &InboxAnswer,
) -> HostAnswer {
    let mut body = serde_json::Map::new();
    body.insert("id".to_owned(), Value::String(id.to_owned()));
    body.insert("ok".to_owned(), Value::Bool(answer.ok));
    let max_result_bytes = if endpoint == "chats/page" {
        MAX_INBOX_PAGE_RESULT_BYTES
    } else {
        MAX_INBOX_RESULT_BYTES
    };
    if !answer.ok {
        body.insert("code".to_owned(), Value::String(answer.code.clone()));
        body.insert("message".to_owned(), Value::String(answer.message.clone()));
    } else if answer.result.as_object().is_some_and(|o| !o.is_empty())
        && serde_json::to_vec(&answer.result).is_ok_and(|b| b.len() <= max_result_bytes)
    {
        body.insert("result".to_owned(), answer.result.clone());
    }
    let url = endpoint_url(&host.url, "devices/done");
    host_answer(
        http_post_json_bounded(
            client,
            &url,
            &host.token,
            &Value::Object(body),
            DEFAULT_ACTION_TIMEOUT_SECS,
        )
        .await,
    )
}

/// How publishing to one host goes.
#[derive(Debug, Clone, PartialEq, Eq)]
enum PublishState {
    Connecting,
    Publishing,
    /// The host has no such endpoints (an older one).
    OldHost,
    /// The host refused this device: unpaired there, or its pairing ran out. Nothing more is
    /// sent to it until the device is paired again.
    Unpaired,
    /// Not reached; tried again.
    Offline,
}

impl PublishState {
    fn name(&self) -> &'static str {
        match self {
            PublishState::Connecting => "connecting",
            PublishState::Publishing => "publishing",
            PublishState::OldHost => "oldHost",
            PublishState::Unpaired => "unpaired",
            PublishState::Offline => "offline",
        }
    }
}

#[derive(Debug)]
struct PublishStatus {
    state: PublishState,
    last_published_ms: Option<i64>,
    error: Option<String>,
}

#[derive(Debug, Default)]
struct LinkSignal {
    /// Something changed that the host does not know yet.
    dirty: bool,
    stop: bool,
}

/// This device's connection to one host it publishes to.
struct PublishLink {
    host: PersistedAcpDevice,
    signal: Mutex<LinkSignal>,
    wake: Condvar,
    /// The conversations another device follows now, as the host said last.
    watch: Mutex<Vec<String>>,
    status: Mutex<PublishStatus>,
    inbox_running: AtomicBool,
}

impl PublishLink {
    fn new(host: PersistedAcpDevice) -> Self {
        Self {
            host,
            signal: Mutex::new(LinkSignal::default()),
            wake: Condvar::new(),
            watch: Mutex::new(Vec::new()),
            status: Mutex::new(PublishStatus {
                state: PublishState::Connecting,
                last_published_ms: None,
                error: None,
            }),
            inbox_running: AtomicBool::new(false),
        }
    }

    fn stop(&self) {
        self.signal.lock().unwrap_or_else(|e| e.into_inner()).stop = true;
        self.wake.notify_all();
    }

    fn stopped(&self) -> bool {
        self.signal.lock().unwrap_or_else(|e| e.into_inner()).stop
    }

    fn mark_dirty(&self) {
        self.signal.lock().unwrap_or_else(|e| e.into_inner()).dirty = true;
        self.wake.notify_all();
    }

    fn take_dirty(&self) {
        self.signal.lock().unwrap_or_else(|e| e.into_inner()).dirty = false;
    }

    /// Waits until something changed, at most `timeout`; `false` once the link is stopped.
    fn wait_changed(&self, timeout: Duration) -> bool {
        self.wait(timeout, true)
    }

    /// Waits `timeout` whatever changes meanwhile; `false` once the link is stopped.
    fn pause(&self, timeout: Duration) -> bool {
        self.wait(timeout, false)
    }

    fn wait(&self, timeout: Duration, until_dirty: bool) -> bool {
        let deadline = Instant::now() + timeout;
        let mut signal = self.signal.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            if signal.stop {
                return false;
            }
            if until_dirty && signal.dirty {
                return true;
            }
            let now = Instant::now();
            if now >= deadline {
                return true;
            }
            signal = self
                .wake
                .wait_timeout(signal, deadline - now)
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
    }

    fn watch(&self) -> Vec<String> {
        self.watch.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// `true` when the host's `watch` is another than before (the details to publish change).
    fn set_watch(&self, watch: Vec<String>) -> bool {
        let mut current = self.watch.lock().unwrap_or_else(|e| e.into_inner());
        if *current == watch {
            return false;
        }
        *current = watch;
        true
    }

    fn set_state(&self, state: PublishState, error: Option<String>) {
        let mut status = self.status.lock().unwrap_or_else(|e| e.into_inner());
        if state == PublishState::Publishing {
            status.last_published_ms = Some(current_utc_ms());
        }
        status.state = state;
        status.error = error;
    }

    #[cfg(test)]
    fn state(&self) -> PublishState {
        self.status
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .state
            .clone()
    }

    fn dto(&self) -> DevicePublishLinkDto {
        let status = self.status.lock().unwrap_or_else(|e| e.into_inner());
        DevicePublishLinkDto {
            device_id: self.host.id.clone(),
            name: self.host.name.clone(),
            state: status.state.name().to_owned(),
            watched: self.watch().len() as u32,
            last_published: status.last_published_ms.map(iso_ms),
            error: status.error.clone(),
        }
    }
}

/// Keeps one host's copy of this device's conversations current: publishes them, again whenever
/// they or what others follow change (at most every [`PublisherTimings::min_interval`]) and every
/// [`PublisherTimings::republish`]; starts the inbox's loop once the host took a publication.
fn run_publish_loop(
    app: Arc<dyn PublisherApp>,
    link: Arc<PublishLink>,
    kind: DeviceKind,
    timings: PublisherTimings,
) {
    let Ok(client) = build_no_redirect_http_client(5, DEFAULT_ACTION_TIMEOUT_SECS) else {
        link.set_state(PublishState::Offline, None);
        return;
    };
    let mut published_at: Option<Instant> = None;
    while !link.stopped() {
        if let Some(at) = published_at {
            let since = at.elapsed();
            if since < timings.min_interval && !link.pause(timings.min_interval - since) {
                break;
            }
        }
        link.take_dirty();
        let publication = build_device_publication(app.as_ref(), kind, &link.watch());
        let answer =
            tauri::async_runtime::block_on(publish_to_host(&client, &link.host, &publication));
        published_at = Some(Instant::now());
        if link.stopped() {
            break;
        }
        let go_on = match answer {
            HostAnswer::Ok(said) => {
                link.set_state(PublishState::Publishing, None);
                if link.set_watch(watched_from(&said)) {
                    // Someone opened (or left) a conversation: its details go out at once.
                    link.mark_dirty();
                }
                if !link.inbox_running.swap(true, Ordering::SeqCst) {
                    let (inbox_app, inbox_link) = (app.clone(), link.clone());
                    let spawned = std::thread::Builder::new()
                        .name("brulion-device-inbox".to_owned())
                        .spawn(move || run_inbox_loop(inbox_app, inbox_link, timings));
                    if spawned.is_err() {
                        link.inbox_running.store(false, Ordering::SeqCst);
                    }
                }
                link.wait_changed(timings.republish)
            }
            HostAnswer::Old => {
                link.set_state(PublishState::OldHost, None);
                link.pause(timings.retry_old)
            }
            HostAnswer::Unpaired(why) => {
                link.set_state(PublishState::Unpaired, Some(why));
                link.stop();
                false
            }
            HostAnswer::Failed(why) => {
                link.set_state(PublishState::Offline, Some(why));
                link.pause(timings.retry)
            }
        };
        if !go_on {
            break;
        }
    }
}

/// Takes what other devices ask of this one from the host's inbox, one long poll after another,
/// runs each request and tells the host what came of it.
fn run_inbox_loop(app: Arc<dyn PublisherApp>, link: Arc<PublishLink>, timings: PublisherTimings) {
    let wait_secs = timings.inbox_wait_secs;
    let Ok(client) = build_no_redirect_http_client(5, u64::from(wait_secs) + 15) else {
        link.inbox_running.store(false, Ordering::SeqCst);
        return;
    };
    while !link.stopped() {
        let asked_at = Instant::now();
        let answer =
            tauri::async_runtime::block_on(poll_host_inbox(&client, &link.host, wait_secs));
        if link.stopped() {
            break;
        }
        let go_on = match answer {
            HostAnswer::Ok(said) => {
                if link.set_watch(watched_from(&said)) {
                    link.mark_dirty();
                }
                let items = inbox_items(&said);
                let idle = items.is_empty();
                for item in items {
                    let done = answer_inbox_request(app.as_ref(), &link.host.id, &item);
                    let _ = tauri::async_runtime::block_on(report_inbox_done(
                        &client,
                        &link.host,
                        &item.id,
                        &item.endpoint,
                        &done,
                    ));
                    // What it did shows in this device's conversations: published at once.
                    if item.endpoint != "chats/page" {
                        link.mark_dirty();
                    }
                }
                // A host that answers an empty poll at once is not asked in a tight loop.
                if idle && asked_at.elapsed() < Duration::from_millis(250) {
                    link.pause(Duration::from_millis(250))
                } else {
                    true
                }
            }
            HostAnswer::Unpaired(why) => {
                link.set_state(PublishState::Unpaired, Some(why));
                link.stop();
                false
            }
            HostAnswer::Old => link.pause(timings.retry_old),
            HostAnswer::Failed(_) => link.pause(timings.retry.min(Duration::from_secs(5))),
        };
        if !go_on {
            break;
        }
    }
    link.inbox_running.store(false, Ordering::SeqCst);
}

/// What the publisher's threads share with the app.
#[derive(Default)]
struct PublisherShared {
    enabled: AtomicBool,
    stop: AtomicBool,
    kind: Mutex<Option<DeviceKind>>,
    links: Mutex<Vec<Arc<PublishLink>>>,
}

impl PublisherShared {
    fn links(&self) -> Vec<Arc<PublishLink>> {
        self.links.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}

fn same_pairing(a: &PersistedAcpDevice, b: &PersistedAcpDevice) -> bool {
    a.id == b.id && a.url == b.url && a.token == b.token
}

/// One link per paired host: a host unpaired here (or paired anew: another token) loses its
/// link, a new one gets a link and its first publication.
fn reconcile_publish_links(
    app: &Arc<dyn PublisherApp>,
    shared: &PublisherShared,
    kind: DeviceKind,
    timings: PublisherTimings,
) {
    let hosts: Vec<PersistedAcpDevice> = app
        .hosts()
        .into_iter()
        .filter(|h| !h.url.trim().is_empty() && !h.token.trim().is_empty())
        .collect();
    let mut links = shared.links.lock().unwrap_or_else(|e| e.into_inner());
    links.retain(|link| {
        let kept = hosts.iter().any(|h| same_pairing(h, &link.host));
        if !kept {
            link.stop();
        }
        kept
    });
    for host in hosts {
        if links.iter().any(|link| same_pairing(&host, &link.host)) {
            continue;
        }
        let link = Arc::new(PublishLink::new(host));
        let (loop_app, loop_link) = (app.clone(), link.clone());
        let spawned = std::thread::Builder::new()
            .name("brulion-device-publish".to_owned())
            .spawn(move || run_publish_loop(loop_app, loop_link, kind, timings));
        if spawned.is_ok() {
            links.push(link);
        }
    }
}

/// The publisher's own loop: follows the paired hosts and tells every link when this device's
/// conversations changed.
fn run_device_publisher(
    app: Arc<dyn PublisherApp>,
    shared: Arc<PublisherShared>,
    kind: DeviceKind,
    timings: PublisherTimings,
) {
    let mut revision = app.revision();
    let mut hosts_read: Option<Instant> = None;
    while !shared.stop.load(Ordering::SeqCst) {
        if hosts_read.is_none_or(|at| at.elapsed() >= timings.hosts_refresh) {
            hosts_read = Some(Instant::now());
            reconcile_publish_links(&app, &shared, kind, timings);
        }
        let links = shared.links();
        let now = app.revision();
        if now != revision {
            revision = now;
            for link in &links {
                link.mark_dirty();
            }
        }
        // With no host to publish to there is nothing to follow closely.
        std::thread::sleep(if links.is_empty() {
            timings.hosts_refresh.min(Duration::from_secs(2))
        } else {
            timings.tick
        });
    }
    for link in shared.links() {
        link.stop();
    }
}

/// The app's device publisher (`start_device_publisher`), for `acp_device_publish_status`.
#[derive(Default)]
pub struct DevicePublisherRuntime {
    shared: Arc<PublisherShared>,
}

/// Whether this app publishes its conversations to the hosts it is paired with: a phone always
/// (it cannot serve), a computer only when asked to ([`DEVICE_PUBLISH_VARIABLE`]).
fn device_publish_kind() -> Option<DeviceKind> {
    if cfg!(any(target_os = "android", target_os = "ios")) {
        return Some(DeviceKind::Phone);
    }
    std::env::var(DEVICE_PUBLISH_VARIABLE)
        .is_ok_and(|v| v.trim() == "1")
        .then_some(DeviceKind::Computer)
}

/// Starts publishing this device's conversations to every host it is paired with, for as long as
/// the app runs (a phone; see [`device_publish_kind`]). Called once the app's runtimes are
/// managed.
pub(crate) fn start_device_publisher<R: Runtime>(app: &AppHandle<R>) {
    let shared = Arc::new(PublisherShared::default());
    app.manage(DevicePublisherRuntime {
        shared: shared.clone(),
    });
    let Some(kind) = device_publish_kind() else {
        return;
    };
    shared.enabled.store(true, Ordering::SeqCst);
    *shared.kind.lock().unwrap_or_else(|e| e.into_inner()) = Some(kind);
    let publisher_app: Arc<dyn PublisherApp> = Arc::new(TauriPublisherApp { app: app.clone() });
    let spawned = std::thread::Builder::new()
        .name("brulion-device-publisher".to_owned())
        .spawn(move || {
            run_device_publisher(publisher_app, shared, kind, PublisherTimings::default());
        });
    if let Err(e) = spawned {
        log::warn!("cannot start the device publisher: {e}");
    }
}

/// How publishing this device's conversations to one paired host goes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DevicePublishLinkDto {
    /// The paired host's id (`acp_devices_manage`'s).
    pub device_id: String,
    pub name: String,
    /// "connecting" | "publishing" | "oldHost" | "unpaired" | "offline".
    pub state: String,
    /// How many of this device's conversations another device follows there now.
    pub watched: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_published: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DevicePublishStatusDto {
    /// Whether this device publishes its conversations (a phone; a computer serves instead).
    pub enabled: bool,
    /// What it publishes as: "phone" or "computer" ("" when it does not publish).
    pub kind: String,
    pub links: Vec<DevicePublishLinkDto>,
}

/// Whether this device publishes its own conversations to the hosts it is paired with, and how
/// that goes per host (`POST /acp/v1/devices/publish`, `GET /acp/v1/devices/inbox`).
#[tauri::command]
pub async fn acp_device_publish_status<R: Runtime>(
    app: AppHandle<R>,
) -> Result<DevicePublishStatusDto, String> {
    let Some(runtime) = app.try_state::<DevicePublisherRuntime>() else {
        return Ok(DevicePublishStatusDto {
            enabled: false,
            kind: String::new(),
            links: Vec::new(),
        });
    };
    let shared = &runtime.shared;
    let kind = *shared.kind.lock().unwrap_or_else(|e| e.into_inner());
    Ok(DevicePublishStatusDto {
        enabled: shared.enabled.load(Ordering::SeqCst),
        kind: kind.map(device_kind_name).unwrap_or_default().to_owned(),
        links: shared.links().iter().map(|link| link.dto()).collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::acp_agents::{AcpConfigChoiceDto, AcpConfigOptionDto, AcpPermissionOptionDto};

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

        let empty_mirrored = HashSet::new();
        let summary = build_acp_remote_chat(
            &session,
            acp_session_path(&session.session_id),
            None,
            &empty_mirrored,
        );
        assert_eq!(summary.state, "asking");
        assert_eq!(summary.project, "brulion");
        assert_eq!(summary.waiting, 1);

        let detail = build_acp_remote_detail(
            &session,
            acp_session_path(&session.session_id),
            None,
            &empty_mirrored,
        );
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

    // ---- A fake host: the device publisher (a phone's side) and the devices a host lists ----

    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::sync::atomic::AtomicU64;

    const THREAD_PATH: &str = "AI/thread--zakupy.md";

    #[derive(Debug, Clone)]
    struct HostRequest {
        method: String,
        /// The path with its query, without the `/acp/v1/` in front.
        target: String,
        auth: String,
        body: Value,
    }

    fn read_host_request(stream: &mut TcpStream) -> Option<HostRequest> {
        let mut buf: Vec<u8> = Vec::new();
        let mut chunk = [0u8; 8192];
        let head_end = loop {
            if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                break pos;
            }
            let n = stream.read(&mut chunk).ok()?;
            if n == 0 {
                return None;
            }
            buf.extend_from_slice(&chunk[..n]);
        };
        let head = String::from_utf8_lossy(&buf[..head_end]).into_owned();
        let mut lines = head.lines();
        let mut first = lines.next()?.split(' ');
        let method = first.next()?.to_owned();
        let target = first.next()?.trim_start_matches("/acp/v1/").to_owned();
        let mut auth = String::new();
        let mut length = 0usize;
        for line in lines {
            let Some((name, value)) = line.split_once(':') else {
                continue;
            };
            match name.trim().to_ascii_lowercase().as_str() {
                "authorization" => auth = value.trim().to_owned(),
                "content-length" => length = value.trim().parse().unwrap_or(0),
                _ => {}
            }
        }
        while buf.len() < head_end + 4 + length {
            let n = stream.read(&mut chunk).ok()?;
            if n == 0 {
                break;
            }
            buf.extend_from_slice(&chunk[..n]);
        }
        let body = serde_json::from_slice(&buf[head_end + 4..]).unwrap_or(Value::Null);
        Some(HostRequest {
            method,
            target,
            auth,
            body,
        })
    }

    /// An `acp serve` of a test: answers each request with what `handler` says (which may take
    /// its time, as a long poll does) and remembers what it was asked.
    struct FakeHost {
        url: String,
        log: Arc<Mutex<Vec<HostRequest>>>,
    }

    impl FakeHost {
        fn start(handler: impl Fn(&HostRequest) -> (u16, Value) + Send + Sync + 'static) -> Self {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let url = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
            let log: Arc<Mutex<Vec<HostRequest>>> = Arc::default();
            let handler = Arc::new(handler);
            let server_log = log.clone();
            std::thread::spawn(move || {
                for stream in listener.incoming() {
                    let Ok(mut stream) = stream else {
                        continue;
                    };
                    let (log, handler) = (server_log.clone(), handler.clone());
                    std::thread::spawn(move || {
                        let Some(request) = read_host_request(&mut stream) else {
                            return;
                        };
                        log.lock().unwrap().push(request.clone());
                        let (status, body) = handler(&request);
                        if body == no_answer() {
                            return;
                        }
                        let response = if status == 204 {
                            b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n".to_vec()
                        } else if let Some(raw) = body.get("__raw").and_then(Value::as_str) {
                            // (A body that is no JSON: `raw_body`.)
                            let bytes = base64::decode_strict(raw.as_bytes()).unwrap_or_default();
                            let kind = body["__type"].as_str().unwrap_or_default();
                            let mut response = format!(
                                "HTTP/1.1 {status} X\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                                bytes.len()
                            )
                            .into_bytes();
                            response.extend_from_slice(&bytes);
                            response
                        } else {
                            let body = body.to_string();
                            format!(
                                "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                                body.len()
                            )
                            .into_bytes()
                        };
                        let _ = stream.write_all(&response);
                    });
                }
            });
            Self { url, log }
        }

        fn device(&self, id: &str, name: &str) -> PersistedAcpDevice {
            PersistedAcpDevice {
                id: id.to_owned(),
                name: name.to_owned(),
                host: "127.0.0.1".to_owned(),
                url: self.url.clone(),
                token: "bat_phone_token".to_owned(),
                tailnet_trusted: false,
                trust_reason: String::new(),
                device_kind: "computer".to_owned(),
                agents: Vec::new(),
                paired_at: "2026-12-15T10:00:00Z".to_owned(),
            }
        }

        /// What was asked so far of `endpoint` (its query aside), in order.
        fn asked(&self, method: &str, endpoint: &str) -> Vec<HostRequest> {
            self.log
                .lock()
                .unwrap()
                .iter()
                .filter(|r| {
                    r.method == method && r.target.split('?').next().unwrap_or_default() == endpoint
                })
                .cloned()
                .collect()
        }
    }

    /// What a [`FakeHost`]'s handler says when its answer is lost on the way.
    fn no_answer() -> Value {
        json!({ "__lost": true })
    }

    /// A message with no id of its own.
    fn plain(text: &str) -> RemoteMessage<'_> {
        RemoteMessage { text, id: None }
    }

    fn api_error_body(code: &str, message: &str) -> Value {
        json!({ "error": { "code": code, "message": message } })
    }

    /// What a [`FakeHost`]'s handler answers with bytes that are no JSON.
    fn raw_body(content_type: &str, bytes: &[u8]) -> Value {
        json!({ "__raw": base64::encode(bytes), "__type": content_type })
    }

    fn wait_for<T>(what: &str, mut check: impl FnMut() -> Option<T>) -> T {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(value) = check() {
                return value;
            }
            assert!(Instant::now() < deadline, "not within 10 s: {what}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// A phone's app: one running conversation, and what it was asked to do.
    #[derive(Default)]
    struct FakePhoneApp {
        hosts: Mutex<Vec<PersistedAcpDevice>>,
        revision: AtomicU64,
        calls: Mutex<Vec<(String, Value)>>,
    }

    impl PublisherApp for FakePhoneApp {
        fn hosts(&self) -> Vec<PersistedAcpDevice> {
            self.hosts.lock().unwrap().clone()
        }

        fn revision(&self) -> u64 {
            self.revision.load(Ordering::SeqCst)
        }

        fn live(&self, watch_path: Option<&str>) -> Value {
            let mut live = json!({
                "revision": self.revision(),
                "chats": [{
                    "path": THREAD_PATH,
                    "name": "Zakupy na święta — żółć",
                    "partner": "",
                    "partnerName": "Assistant",
                    "state": "running",
                    "status": "Pisze listę",
                    "messages": 3,
                }],
                "agents": [{ "id": "", "name": "Assistant", "running": 1 }],
            });
            if watch_path == Some(THREAD_PATH) {
                live["detail"] = json!({
                    "path": THREAD_PATH,
                    "state": "running",
                    "partial": "Mąka, jajka, masło…",
                    "messages": 3,
                });
            }
            live
        }

        fn call(&self, method: &str, params: &Value) -> Result<Value, (String, String)> {
            self.calls
                .lock()
                .unwrap()
                .push((method.to_owned(), params.clone()));
            match method {
                "chatSend" if params["text"] == "zajęty" => Err((
                    "busy".to_owned(),
                    "A turn is already running in this conversation".to_owned(),
                )),
                // (the real handler answers with the whole thread as well)
                "chatSend" => Ok(json!({
                    "path": params["path"],
                    "thread": { "id": "zakupy", "messages": ["x".repeat(64 * 1024)] },
                })),
                "chatStop" => Ok(json!({ "path": params["path"], "stopped": true })),
                _ => Err(("not_found".to_owned(), "No such request here".to_owned())),
            }
        }
    }

    fn test_timings() -> PublisherTimings {
        PublisherTimings {
            min_interval: Duration::from_millis(20),
            republish: Duration::from_secs(60),
            retry: Duration::from_millis(50),
            retry_old: Duration::from_secs(60),
            inbox_wait_secs: 1,
            tick: Duration::from_millis(10),
            hosts_refresh: Duration::from_millis(50),
        }
    }

    /// The publisher of `app`, running until the value returned is dropped.
    struct RunningPublisher {
        shared: Arc<PublisherShared>,
    }

    impl RunningPublisher {
        fn start(app: &Arc<FakePhoneApp>, timings: PublisherTimings) -> Self {
            let shared = Arc::new(PublisherShared::default());
            let (publisher_app, publisher_shared): (Arc<dyn PublisherApp>, _) =
                (app.clone(), shared.clone());
            std::thread::spawn(move || {
                run_device_publisher(publisher_app, publisher_shared, DeviceKind::Phone, timings);
            });
            Self { shared }
        }

        fn state_of(&self, host_id: &str) -> Option<PublishState> {
            self.shared
                .links()
                .iter()
                .find(|l| l.host.id == host_id)
                .map(|l| l.state())
        }
    }

    impl Drop for RunningPublisher {
        fn drop(&mut self) {
            self.shared.stop.store(true, Ordering::SeqCst);
        }
    }

    #[test]
    fn a_phone_publishes_its_threads_and_the_details_of_those_followed() {
        // The host says another device follows the conversation from its second answer on.
        let host = FakeHost::start(|request| match request.target.as_str() {
            "devices/publish" => (200, json!({ "watch": [THREAD_PATH] })),
            t if t.starts_with("devices/inbox") => {
                std::thread::sleep(Duration::from_millis(300));
                (200, json!({ "requests": [], "watch": [THREAD_PATH] }))
            }
            _ => (404, api_error_body("not_found", "Not found")),
        });
        let app = Arc::new(FakePhoneApp::default());
        app.revision.store(7, Ordering::SeqCst);
        *app.hosts.lock().unwrap() = vec![host.device("dev_nixos", "nixos")];
        let publisher = RunningPublisher::start(&app, test_timings());

        let first = wait_for("the first publication", || {
            host.asked("POST", "devices/publish").into_iter().next()
        });
        assert_eq!(first.auth, "Bearer bat_phone_token");
        assert_eq!(first.body["revision"], 7);
        assert_eq!(first.body["kind"], "phone");
        assert_eq!(first.body["active"], true);
        assert_eq!(first.body["chats"][0]["path"], THREAD_PATH);
        assert_eq!(first.body["chats"][0]["name"], "Zakupy na święta — żółć");
        assert_eq!(first.body["chats"][0]["state"], "running");
        assert_eq!(first.body["agents"][0]["name"], "Assistant");
        assert_eq!(
            first.body["allow"]["*"],
            json!(["see", "steer", "start"]),
            "every device paired with the host, within what the host lets it do"
        );
        assert!(
            first.body.get("details").is_none(),
            "nobody follows a conversation yet: {}",
            first.body
        );
        assert!(
            first.body.get("detail").is_none(),
            "a publication carries `details`, not chatLive's `detail`"
        );

        // The host's answer named the conversation someone follows: its details go out at once.
        let second = wait_for("the publication with details", || {
            host.asked("POST", "devices/publish").into_iter().nth(1)
        });
        assert_eq!(second.body["details"][0]["path"], THREAD_PATH);
        assert_eq!(second.body["details"][0]["partial"], "Mąka, jajka, masło…");
        assert_eq!(
            publisher.state_of("dev_nixos"),
            Some(PublishState::Publishing)
        );

        // Nothing changed: nothing more is published (the next one is a minute away) …
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(host.asked("POST", "devices/publish").len(), 2);
        // … until the conversations change.
        app.revision.store(8, Ordering::SeqCst);
        let third = wait_for("the publication after a change", || {
            host.asked("POST", "devices/publish").into_iter().nth(2)
        });
        assert_eq!(third.body["revision"], 8);

        // The inbox is a long poll with the device's token.
        let poll = wait_for("an inbox poll", || {
            host.asked("GET", "devices/inbox").into_iter().next()
        });
        assert_eq!(poll.target, "devices/inbox?wait=1");
        assert_eq!(poll.auth, "Bearer bat_phone_token");
    }

    #[test]
    fn a_phone_runs_what_its_inbox_brings_and_reports_each_request() {
        let polls = Arc::new(AtomicU64::new(0));
        let host_polls = polls.clone();
        let host = FakeHost::start(move |request| match request.target.as_str() {
            "devices/publish" => (200, json!({ "watch": [] })),
            "devices/done" => (200, json!({})),
            t if t.starts_with("devices/inbox") => {
                // A long poll: the first one is answered when a computer asks something.
                std::thread::sleep(Duration::from_millis(250));
                if host_polls.fetch_add(1, Ordering::SeqCst) > 0 {
                    return (200, json!({ "requests": [], "watch": [] }));
                }
                (
                    200,
                    json!({
                        "watch": [],
                        "requests": [
                            {
                                "id": "req_1",
                                "endpoint": "chats/send",
                                "body": { "path": THREAD_PATH, "text": "Dopisz mąkę i jajka", "mode": "queue", "from": "dev_computer" },
                            },
                            {
                                "id": "req_2",
                                "endpoint": "chats/send",
                                "body": { "path": THREAD_PATH, "text": "zajęty", "from": "dev_computer" },
                            },
                            {
                                "id": "req_3",
                                "endpoint": "chats/stop",
                                "body": { "path": THREAD_PATH, "from": "dev_computer" },
                            },
                            { "id": "req_4", "endpoint": "chats/erase", "body": {} },
                        ],
                    }),
                )
            }
            _ => (404, api_error_body("not_found", "Not found")),
        });
        let app = Arc::new(FakePhoneApp::default());
        *app.hosts.lock().unwrap() = vec![host.device("dev_nixos", "nixos")];
        let _publisher = RunningPublisher::start(&app, test_timings());

        let done = wait_for("every request answered", || {
            let done = host.asked("POST", "devices/done");
            (done.len() == 4).then_some(done)
        });
        // Each request ran as the phone's own user's would: the handler of its endpoint, with
        // the body the computer sent — without who sent it.
        let calls = app.calls.lock().unwrap().clone();
        assert_eq!(
            calls,
            vec![
                (
                    "chatSend".to_owned(),
                    json!({ "path": THREAD_PATH, "text": "Dopisz mąkę i jajka", "mode": "queue" })
                ),
                (
                    "chatSend".to_owned(),
                    json!({ "path": THREAD_PATH, "text": "zajęty" })
                ),
                ("chatStop".to_owned(), json!({ "path": THREAD_PATH })),
            ]
        );
        // The host hears what came of each: done with the conversation's path (not the whole
        // thread the handler answered with), refused in the handler's words, or no such request.
        assert_eq!(
            done[0].body,
            json!({ "id": "req_1", "ok": true, "result": { "path": THREAD_PATH } })
        );
        assert_eq!(done[0].auth, "Bearer bat_phone_token");
        assert_eq!(
            done[1].body,
            json!({
                "id": "req_2",
                "ok": false,
                "code": "busy",
                "message": "A turn is already running in this conversation",
            })
        );
        assert_eq!(
            done[2].body,
            json!({ "id": "req_3", "ok": true, "result": { "path": THREAD_PATH, "stopped": true } })
        );
        assert_eq!(
            done[3].body,
            json!({ "id": "req_4", "ok": false, "code": "not_found", "message": "No such request here" })
        );

        // What the phone did shows in its conversations: published again, and the inbox asked
        // again after the answer.
        wait_for("a publication after the requests", || {
            (host.asked("POST", "devices/publish").len() >= 2).then_some(())
        });
        wait_for("the next inbox poll", || {
            (host.asked("GET", "devices/inbox").len() >= 2).then_some(())
        });
    }

    #[test]
    fn a_host_that_unpaired_the_device_or_let_its_pairing_run_out_is_asked_no_more() {
        // Unpaired (or the token ran out) before the first publication.
        let refusing = FakeHost::start(|_| {
            (
                401,
                api_error_body("unauthorized", "This device is not paired (any more)"),
            )
        });
        // Unpaired while the phone waits at its inbox.
        let unpairing = FakeHost::start(|request| match request.target.as_str() {
            "devices/publish" => (200, json!({ "watch": [] })),
            _ => (
                401,
                api_error_body("unpaired", "This device is not paired any more"),
            ),
        });
        let app = Arc::new(FakePhoneApp::default());
        *app.hosts.lock().unwrap() = vec![
            refusing.device("dev_refusing", "stary"),
            unpairing.device("dev_unpairing", "nixos"),
        ];
        let publisher = RunningPublisher::start(&app, test_timings());

        wait_for("both hosts refused the phone", || {
            (publisher.state_of("dev_refusing") == Some(PublishState::Unpaired)
                && publisher.state_of("dev_unpairing") == Some(PublishState::Unpaired))
            .then_some(())
        });
        assert_eq!(refusing.asked("POST", "devices/publish").len(), 1);
        assert_eq!(
            refusing.asked("GET", "devices/inbox").len(),
            0,
            "no inbox without a publication the host took"
        );
        let status = publisher
            .shared
            .links()
            .iter()
            .find(|l| l.host.id == "dev_unpairing")
            .map(|l| l.dto())
            .unwrap();
        assert_eq!(status.state, "unpaired");
        assert_eq!(
            status.error.as_deref(),
            Some("This device is not paired any more")
        );

        // The conversations change, time passes: neither host hears of the phone again.
        let (published, polled) = (
            unpairing.asked("POST", "devices/publish").len(),
            unpairing.asked("GET", "devices/inbox").len(),
        );
        app.revision.store(5, Ordering::SeqCst);
        std::thread::sleep(Duration::from_millis(400));
        assert_eq!(refusing.asked("POST", "devices/publish").len(), 1);
        assert_eq!(unpairing.asked("POST", "devices/publish").len(), published);
        assert_eq!(unpairing.asked("GET", "devices/inbox").len(), polled);
        assert_eq!(app.calls.lock().unwrap().len(), 0);

        // Paired again (another token): published anew.
        let mut again = refusing.device("dev_refusing", "stary");
        again.token = "bat_new_token".to_owned();
        *app.hosts.lock().unwrap() = vec![again];
        wait_for("the publication with the new pairing", || {
            refusing
                .asked("POST", "devices/publish")
                .iter()
                .any(|r| r.auth == "Bearer bat_new_token")
                .then_some(())
        });
        assert_eq!(publisher.shared.links().len(), 1);
    }

    #[test]
    fn an_older_host_and_one_not_reached_are_tried_again_without_an_inbox() {
        let old = FakeHost::start(|_| (404, api_error_body("not_found", "Not found")));
        let failing = FakeHost::start(|_| (500, api_error_body("failed", "Disk full")));
        let app = Arc::new(FakePhoneApp::default());
        *app.hosts.lock().unwrap() = vec![
            old.device("dev_old", "stary"),
            failing.device("dev_failing", "pełny"),
        ];
        let publisher = RunningPublisher::start(&app, test_timings());

        wait_for("the failing host is tried again", || {
            (failing.asked("POST", "devices/publish").len() >= 3).then_some(())
        });
        assert_eq!(
            publisher.state_of("dev_failing"),
            Some(PublishState::Offline)
        );
        assert_eq!(publisher.state_of("dev_old"), Some(PublishState::OldHost));
        // An older host is asked again much later (10 minutes), not with every change.
        app.revision.store(9, Ordering::SeqCst);
        std::thread::sleep(Duration::from_millis(150));
        assert_eq!(old.asked("POST", "devices/publish").len(), 1);
        assert_eq!(old.asked("GET", "devices/inbox").len(), 0);
        assert_eq!(failing.asked("GET", "devices/inbox").len(), 0);
    }

    #[test]
    fn a_host_lists_the_devices_that_publish_through_it_with_their_threads() {
        let now = iso_ms(current_utc_ms());
        let devices = json!({
            "you": "dev_me",
            "devices": [
                { "id": "host", "name": "nixos", "kind": "computer", "scopes": ["see", "steer", "start"] },
                { "id": "dev_me", "name": "Ten laptop", "kind": "computer", "lastSeen": now, "scopes": ["see", "steer", "start"] },
                { "id": "dev_phone", "name": "Pixel Żanety", "kind": "phone", "active": true, "lastSeen": now, "features": ["chats"], "scopes": ["see", "steer"] },
                { "id": "dev_tablet", "name": "Tablet", "kind": "phone", "active": false, "lastSeen": now, "scopes": ["see", "steer", "start"] },
                { "id": "dev_hidden", "name": "Cudzy", "kind": "browser", "lastSeen": now, "scopes": [] },
                { "id": "dev_gone", "name": "Odparowany", "kind": "phone", "lastSeen": now, "scopes": ["see"] },
            ],
        });
        let host = FakeHost::start(move |request| {
            let target = request.target.as_str();
            if target == "info" {
                return (
                    200,
                    json!({ "protocol": 1, "host": "nixos", "features": ["chats", "devices"], "agents": [] }),
                );
            }
            if target == "devices" {
                return (200, devices.clone());
            }
            if target == "projects" {
                return (200, json!({ "projects": [] }));
            }
            if target.starts_with("chats?") && target.contains("device=dev_phone") {
                let mut chats = json!({
                    "revision": 12,
                    "chats": [{
                        "path": THREAD_PATH,
                        "name": "Zakupy na święta — żółć",
                        "partnerName": "Assistant",
                        "state": "asking",
                        "question": "Dopisać masło?",
                        "messages": 4,
                    }],
                    "agents": [{ "id": "", "name": "Assistant", "running": 0 }],
                });
                if target.contains("path=AI%2Fthread--zakupy.md") {
                    chats["detail"] = json!({
                        "path": THREAD_PATH,
                        "state": "asking",
                        "question": { "text": "Dopisać masło?", "options": ["Tak", "Nie"] },
                        "messages": 4,
                    });
                }
                return (200, chats);
            }
            if target.starts_with("chats?") && target.contains("device=dev_tablet") {
                return (200, json!({ "revision": 1, "chats": [] }));
            }
            if target.starts_with("chats?") && target.contains("device=dev_gone") {
                return (
                    404,
                    api_error_body("no_device", "No such device publishes here"),
                );
            }
            if target.starts_with("chats?") {
                return (200, json!({ "revision": 3, "chats": [] }));
            }
            (404, api_error_body("not_found", "Not found"))
        });
        let dev = host.device("dev_nixos", "nixos");
        let watch = RemoteWatch::new(Some("dev_nixos~dev_phone"), Some(THREAD_PATH));
        assert_eq!(
            watch.as_ref().and_then(|w| w.published_on("dev_nixos")),
            Some(("dev_phone".to_owned(), THREAD_PATH.to_owned()))
        );
        let listed = tauri::async_runtime::block_on(fetch_host_with_published(dev, watch));

        let ids: Vec<&str> = listed.iter().map(|d| d.device_id.as_str()).collect();
        assert_eq!(
            ids,
            vec!["dev_nixos", "dev_nixos~dev_phone", "dev_nixos~dev_tablet"],
            "the host, then what publishes through it: not the host again, not this device \
             (`you`), not one it may not see, not one unpaired meanwhile"
        );
        assert!(listed[0].via_device_id.is_none());
        assert!(
            listed[0].detail.is_none(),
            "the host's own app is not watched"
        );

        let phone = &listed[1];
        assert_eq!(phone.name, "Pixel Żanety");
        assert_eq!(phone.via_device_id.as_deref(), Some("dev_nixos"));
        assert_eq!(phone.via_name.as_deref(), Some("nixos"));
        assert_eq!(phone.kind.as_deref(), Some("phone"));
        assert_eq!(phone.connection.as_deref(), Some("online"));
        assert_eq!(phone.last_seen.as_deref(), Some(now.as_str()));
        assert_eq!(phone.can_steer, Some(true));
        assert_eq!(phone.can_start, Some(false));
        assert!(phone.online && phone.app_available);
        assert_eq!(phone.revision, 12);
        assert_eq!(phone.chats.len(), 1);
        assert_eq!(phone.chats[0].name, "Zakupy na święta — żółć");
        assert_eq!(phone.chats[0].state, "asking");
        assert_eq!(phone.agents[0].name, "Assistant");
        let detail = phone.detail.as_ref().expect("the followed thread's detail");
        assert_eq!(
            detail.question.as_ref().map(|q| q.options.clone()),
            Some(vec!["Tak".to_owned(), "Nie".to_owned()])
        );
        // The host was asked for that device's conversations, the followed one named.
        let asked = host.asked("GET", "chats");
        assert!(
            asked.iter().any(|r| r.target
                == "chats?since=-1&wait=0&path=AI%2Fthread--zakupy.md&device=dev_phone"),
            "{asked:?}"
        );

        let tablet = &listed[2];
        assert_eq!(
            tablet.connection.as_deref(),
            Some("asleep"),
            "it went to the background"
        );
        assert_eq!(tablet.can_start, Some(true));
        assert!(tablet.chats.is_empty());
    }

    #[test]
    fn a_published_thread_is_followed_and_steered_through_its_host() {
        let host = FakeHost::start(|request| {
            let target = request.target.as_str();
            if target.starts_with("chats?") {
                // A long poll of the phone's conversation, answered when the phone publishes.
                std::thread::sleep(Duration::from_millis(100));
                return (
                    200,
                    json!({
                        "revision": 13,
                        "chats": [{ "path": THREAD_PATH, "name": "Zakupy", "state": "running", "messages": 5 }],
                        "detail": { "path": THREAD_PATH, "state": "running", "partial": "Dopisuję masło…", "messages": 5 },
                    }),
                );
            }
            if target.starts_with("chats/page") {
                return (
                    200,
                    json!({
                        "path": THREAD_PATH,
                        "text": "---\ntasks: ignore\n---\n- 🧑 Zrób listę zakupów na święta\n- 🤖 Masło, mąka i żurawina.\n"
                    }),
                );
            }
            if target == "chats/stop" {
                return (
                    504,
                    api_error_body(
                        "device_asleep",
                        "The device did not answer: it may be asleep",
                    ),
                );
            }
            (200, json!({ "done": true, "path": THREAD_PATH }))
        });
        let (host_id, relay) = split_remote_device_id(" dev_nixos~dev_phone ").unwrap();
        assert_eq!((host_id, relay), ("dev_nixos", Some("dev_phone")));
        let target = RemoteTarget {
            host: host.device(host_id, "nixos"),
            relay: relay.map(str::to_owned),
        };
        assert_eq!(target.device_id(), "dev_nixos~dev_phone");

        // Following: the host's long poll for that device AND its transcript relayed via
        // `GET chats/page?path=...&device=dev_phone` (no vault-sync dependency).
        let snapshot = tauri::async_runtime::block_on(read_remote_thread(
            &target,
            THREAD_PATH,
            Some(12),
            Some(5),
            Some(true),
        ))
        .unwrap();
        assert_eq!(snapshot.device_id, "dev_nixos~dev_phone");
        assert_eq!(snapshot.revision, 13);
        assert_eq!(
            snapshot.detail.as_ref().map(|d| d.partial.as_str()),
            Some("Dopisuję masło…")
        );
        assert_eq!(snapshot.chat.as_ref().map(|c| c.messages), Some(5));
        assert!(snapshot.page_loaded);
        assert_eq!(snapshot.messages.len(), 2);
        assert_eq!(snapshot.messages[0].text, "Zrób listę zakupów na święta");
        assert_eq!(snapshot.messages[1].text, "Masło, mąka i żurawina.");
        assert_eq!(
            host.asked("GET", "chats")[0].target,
            "chats?since=12&wait=5&path=AI%2Fthread--zakupy.md&device=dev_phone"
        );
        assert_eq!(
            host.asked("GET", "chats/page")[0].target,
            "chats/page?path=AI%2Fthread--zakupy.md&device=dev_phone"
        );

        // When `include_page` is false, `chats/page` is skipped while live detail still updates.
        let bare = tauri::async_runtime::block_on(read_remote_thread(
            &target,
            THREAD_PATH,
            None,
            None,
            Some(false),
        ))
        .unwrap();
        assert!(!bare.page_loaded && bare.messages.is_empty());
        assert_eq!(host.asked("GET", "chats/page").len(), 1);

        // Steering names the device: the host hands the request to its inbox.
        let client = build_no_redirect_http_client(5, 10).unwrap();
        let mut body = serde_json::Map::new();
        body.insert("path".to_owned(), json!(THREAD_PATH));
        body.insert("text".to_owned(), json!("Jeszcze masło"));
        target.name_in(&mut body);
        let (status, _) = tauri::async_runtime::block_on(http_post_json_bounded(
            &client,
            &endpoint_url(&target.host.url, "chats/send"),
            &target.host.token,
            &Value::Object(body),
            10,
        ))
        .unwrap();
        assert_eq!(status, 200);
        assert_eq!(
            host.asked("POST", "chats/send")[0].body,
            json!({ "path": THREAD_PATH, "text": "Jeszcze masło", "device": "dev_phone" })
        );
        // A phone asleep: the host's words reach the user.
        let (status, refused) = tauri::async_runtime::block_on(http_post_json_bounded(
            &client,
            &endpoint_url(&target.host.url, "chats/stop"),
            &target.host.token,
            &target.named(json!({ "path": THREAD_PATH })),
            10,
        ))
        .unwrap();
        assert_eq!(
            host.asked("POST", "chats/stop")[0].body,
            json!({ "path": THREAD_PATH, "device": "dev_phone" })
        );
        assert_eq!(
            extract_api_error_message(status, &refused),
            (
                "device_asleep".to_owned(),
                "The device did not answer: it may be asleep".to_owned()
            )
        );

        // A host's own thread is asked as before: no device named.
        let own = RemoteTarget {
            host: target.host.clone(),
            relay: None,
        };
        assert_eq!(own.device_id(), "dev_nixos");
        assert_eq!(
            own.named(json!({ "path": THREAD_PATH })),
            json!({ "path": THREAD_PATH })
        );
        assert_eq!(
            own.chats_endpoint("chats?since=-1".to_owned()),
            "chats?since=-1"
        );
        // Ids that are no device's are refused before anything is sent.
        assert!(split_remote_device_id("dev_nixos~").is_err());
        assert!(split_remote_device_id("~dev_phone").is_err());
        assert!(split_remote_device_id("dev_nixos~dev phone&x=1").is_err());
        assert!(split_remote_device_id("  ").is_err());
        assert_eq!(
            split_remote_device_id("self~dev_phone").unwrap(),
            ("self", Some("dev_phone"))
        );
    }

    const PNG_BYTES: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";
    const JPEG_BYTES: &[u8] = b"\xff\xd8\xff\xe0\0\x10JFIF\0\x01";
    const SVG_BYTES: &[u8] =
        b"<svg xmlns=\"http://www.w3.org/2000/svg\"><script>alert(1)</script></svg>";

    fn picture_input(name: &str, bytes: &[u8]) -> RemotePictureInput {
        RemotePictureInput {
            name: name.to_owned(),
            data: base64::encode(bytes),
        }
    }

    #[test]
    fn a_message_goes_to_its_host_with_its_pictures_or_is_refused_before_it_leaves() {
        let _isolated = brulion_tr::isolate_thread();
        let host = FakeHost::start(|request| {
            if request.target != "chats/send" {
                return (404, api_error_body("not_found", "Not found"));
            }
            match request.body["text"].as_str() {
                Some("odrzuć") => (
                    400,
                    api_error_body("bad_pictures", "a picture is a PNG, JPEG, WebP or GIF file"),
                ),
                Some("za dużo") => (413, json!("The request body is too large")),
                Some("zajęty") => (
                    409,
                    api_error_body("busy", "A turn is already running in this conversation"),
                ),
                _ => (200, json!({ "path": THREAD_PATH })),
            }
        });
        let own = RemoteTarget {
            host: host.device("dev_nixos", "nixos"),
            relay: None,
        };
        let send = |text: &str, mode: Option<&str>, pictures: &[RemotePictureInput]| {
            tauri::async_runtime::block_on(send_remote_message(
                &own,
                THREAD_PATH,
                plain(text),
                mode,
                pictures,
            ))
            .map_err(|failure| failure.text("nixos", "nixos"))
        };

        // Text alone: the request as it always was — no `pictures` named.
        assert!(send("Jeszcze masło", None, &[]).unwrap().ok);
        // With pictures, queued: each by its name and its bytes in base64; one called after
        // another format goes named after what it is.
        let pictures = [
            picture_input("Paragon żabki.jpg", JPEG_BYTES),
            picture_input("C:\\Zdjęcia\\zrzut ekranu.png", JPEG_BYTES),
            picture_input("ekran.PNG", PNG_BYTES),
        ];
        assert!(send("Co tu widać?", Some("queue"), &pictures).unwrap().ok);
        // Pictures alone are a message.
        assert!(send("", None, &pictures[..1]).unwrap().ok);
        let asked = host.asked("POST", "chats/send");
        assert_eq!(asked.len(), 3);
        assert_eq!(asked[0].auth, "Bearer bat_phone_token");
        assert_eq!(
            asked[0].body,
            json!({ "path": THREAD_PATH, "text": "Jeszcze masło" })
        );
        assert_eq!(
            asked[1].body,
            json!({
                "path": THREAD_PATH,
                "text": "Co tu widać?",
                "mode": "queue",
                "pictures": [
                    { "name": "Paragon żabki.jpg", "data": base64::encode(JPEG_BYTES) },
                    { "name": "zrzut ekranu.jpg", "data": base64::encode(JPEG_BYTES) },
                    { "name": "ekran.PNG", "data": base64::encode(PNG_BYTES) },
                ],
            })
        );
        assert_eq!(
            asked[2].body,
            json!({
                "path": THREAD_PATH,
                "text": "",
                "pictures": [{ "name": "Paragon żabki.jpg", "data": base64::encode(JPEG_BYTES) }],
            })
        );

        // What the host would refuse does not leave: said as the host says it.
        let large = {
            let mut bytes = PNG_BYTES.to_vec();
            bytes.resize(brulion_acp::MAX_REMOTE_PICTURE_BYTES + 1, b'x');
            bytes
        };
        let nine: Vec<RemotePictureInput> = (0..9)
            .map(|i| picture_input(&format!("a{i}.png"), PNG_BYTES))
            .collect();
        let refused: Vec<(&str, Vec<RemotePictureInput>)> = vec![
            ("a drawing", vec![picture_input("a.svg", SVG_BYTES)]),
            (
                "a drawing called a picture",
                vec![picture_input("a.png", SVG_BYTES)],
            ),
            (
                "a page called a picture",
                vec![picture_input("a.jpg", b"<!DOCTYPE html><html></html>")],
            ),
            ("a script", vec![picture_input("skrypt.sh", PNG_BYTES)]),
            ("too large", vec![picture_input("a.png", &large)]),
            ("too many", nine),
            (
                "no base64",
                vec![RemotePictureInput {
                    name: "a.png".to_owned(),
                    data: "!!!*".to_owned(),
                }],
            ),
        ];
        for (what, pictures) in refused {
            let error = send("Co tu widać?", None, &pictures).unwrap_err();
            assert!(error.starts_with("bad_pictures: "), "{what}: {error}");
        }
        assert_eq!(
            send("  ", None, &[]).unwrap_err(),
            "Message text cannot be empty"
        );
        assert_eq!(host.asked("POST", "chats/send").len(), 3);

        // The host's own refusal of pictures — or of a body larger than it reads — is told
        // apart from any other.
        let picture = [picture_input("a.png", PNG_BYTES)];
        assert_eq!(
            send("odrzuć", None, &picture).unwrap_err(),
            "bad_pictures: a picture is a PNG, JPEG, WebP or GIF file"
        );
        assert!(
            send("za dużo", None, &picture)
                .unwrap_err()
                .starts_with("bad_pictures: ")
        );
        assert_eq!(
            send("zajęty", None, &picture).unwrap_err(),
            "The agent on “nixos” is still working in this thread. Queue the message, or wait until it is done."
        );
        assert_eq!(
            send("za dużo", None, &[]).unwrap_err(),
            "“nixos” refused the message: HTTP 413"
        );

        // A device that publishes through the host takes none: nothing is asked of the host.
        let relayed = RemoteTarget {
            host: own.host.clone(),
            relay: Some("dev_phone".to_owned()),
        };
        let before = host.asked("POST", "chats/send").len();
        let error = tauri::async_runtime::block_on(send_remote_message(
            &relayed,
            THREAD_PATH,
            plain("Co tu widać?"),
            None,
            &picture,
        ))
        .unwrap_err()
        .text("nixos", "Pixel Żanety");
        assert!(error.starts_with("bad_pictures: "), "{error}");
        assert_eq!(host.asked("POST", "chats/send").len(), before);
        // (Its text goes as before, the device named.)
        assert_eq!(
            Value::Object(
                remote_send_body(
                    &relayed,
                    THREAD_PATH,
                    &plain("Jeszcze masło"),
                    Some("steer"),
                    &[]
                )
                .unwrap()
            ),
            json!({ "path": THREAD_PATH, "text": "Jeszcze masło", "mode": "steer", "device": "dev_phone" })
        );
    }

    #[test]
    fn a_message_or_start_not_taken_says_why_in_the_users_language() {
        let _isolated = brulion_tr::isolate_thread();
        brulion_tr::set_translator(brulion_tr::catalog_translator("pl"));
        const PROMPT: &str = "Popraw testy żółwia";
        let answers: Vec<(u16, Value, &str)> = vec![
            (0, no_answer(), "Utracono połączenie z „nixos”."),
            (
                401,
                api_error_body("unauthorized", "Pair this device"),
                "„nixos” nie przyjmuje już tego urządzenia. Sparuj je ponownie.",
            ),
            (
                503,
                api_error_body("app_unavailable", "The app does not answer"),
                "Brulion na „nixos” nie odpowiada. Sprawdź, czy jest uruchomiony.",
            ),
            (
                502,
                api_error_body("failed", "Agent  się\nzepsuł"),
                "„nixos” odrzucił wiadomość: Agent się zepsuł",
            ),
            (
                400,
                api_error_body("bad_request", "bat_phone_token is refused"),
                "„nixos” odrzucił wiadomość: HTTP 400",
            ),
            (
                400,
                api_error_body("bad_request", "Not taken: Popraw testy żółwia"),
                "„nixos” odrzucił wiadomość: HTTP 400",
            ),
            (
                502,
                json!("Bad gateway"),
                "„nixos” odrzucił wiadomość: HTTP 502",
            ),
        ];
        let text_of = |host: &FakeHost, is_start: bool| {
            let target = RemoteTarget {
                host: host.device("dev_nixos", "nixos"),
                relay: None,
            };
            let failure = if is_start {
                tauri::async_runtime::block_on(start_remote_thread(
                    &target,
                    start_of(plain(PROMPT), false),
                ))
                .unwrap_err()
            } else {
                tauri::async_runtime::block_on(send_remote_message(
                    &target,
                    THREAD_PATH,
                    plain(PROMPT),
                    None,
                    &[],
                ))
                .unwrap_err()
            };
            failure.text("nixos", "nixos")
        };
        for (status, body, want) in answers {
            let host = FakeHost::start(move |_| (status, body.clone()));
            assert_eq!(text_of(&host, false), want);
            assert_eq!(text_of(&host, true), want);
        }

        // Nobody listens there.
        let port = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let gone = FakeHost {
            url: format!("http://127.0.0.1:{port}"),
            log: Arc::default(),
        };
        let want = "Nie udało się połączyć z „nixos”. Wiadomość nie została wysłana.";
        assert_eq!(text_of(&gone, false), want);
        assert_eq!(text_of(&gone, true), want);

        // A host whose answer names no thread.
        let odd = FakeHost::start(|_| (200, json!({})));
        assert_eq!(
            text_of(&odd, true),
            "Brulion na „nixos” jest za stary albo za nowy dla tego. Zaktualizuj oba."
        );
    }

    fn start_of(message: RemoteMessage<'_>, create_worktree: bool) -> RemoteStart<'_> {
        RemoteStart {
            message,
            project: Some("sklep"),
            partner: Some("acp:claude"),
            worktree: None,
            branch: Some("main"),
            create_worktree,
        }
    }

    #[test]
    fn a_message_and_a_start_carry_their_id_to_the_host() {
        const ID: &str = "0123456789abcdef";
        let host = FakeHost::start(|request| match request.target.as_str() {
            "projects/sklep/worktrees" => (
                201,
                json!({ "folder": "/drzewa/sklep/rabat", "branch": "brulion/rabat" }),
            ),
            _ => (200, json!({ "path": THREAD_PATH })),
        });
        let target = RemoteTarget {
            host: host.device("dev_nixos", "nixos"),
            relay: None,
        };
        let message = |id| RemoteMessage {
            text: "Dodaj rabat — żółć",
            id: Some(id),
        };
        tauri::async_runtime::block_on(send_remote_message(
            &target,
            THREAD_PATH,
            message(ID),
            None,
            &[],
        ))
        .unwrap();
        assert_eq!(host.asked("POST", "chats/send")[0].body["id"], ID);

        let started = tauri::async_runtime::block_on(start_remote_thread(
            &target,
            start_of(message(ID), true),
        ))
        .unwrap();
        assert_eq!(started.path, THREAD_PATH);
        assert_eq!(started.worktree.as_deref(), Some("/drzewa/sklep/rabat"));
        assert_eq!(started.branch.as_deref(), Some("brulion/rabat"));
        assert_eq!(
            host.asked("POST", "projects/sklep/worktrees")[0].body,
            json!({ "title": "Dodaj rabat — żółć", "base": "main", "id": ID })
        );
        assert_eq!(
            host.asked("POST", "chats/start")[0].body,
            json!({
                "text": "Dodaj rabat — żółć",
                "project": "sklep",
                "partner": "acp:claude",
                "worktree": "/drzewa/sklep/rabat",
                "branch": "brulion/rabat",
                "id": ID,
            })
        );

        // An id that is none does not leave.
        let failure = tauri::async_runtime::block_on(send_remote_message(
            &target,
            THREAD_PATH,
            message("krótki"),
            None,
            &[],
        ))
        .unwrap_err();
        assert!(matches!(failure, SendFailure::Invalid(_)), "{failure:?}");
        assert_eq!(host.asked("POST", "chats/send").len(), 1);
    }

    #[test]
    fn an_inbox_request_with_an_id_names_who_asked_through_which_host() {
        let app = FakePhoneApp::default();
        let ask = |host: &str, endpoint: &str, body: Value| {
            answer_inbox_request(
                &app,
                host,
                &InboxItem {
                    id: "req_1".to_owned(),
                    endpoint: endpoint.to_owned(),
                    body,
                },
            );
            app.calls.lock().unwrap().pop().unwrap().1
        };
        let message = json!({ "path": THREAD_PATH, "text": "Kup ser", "from": "dev_laptop", "id": "0123456789" });
        assert_eq!(
            ask("dev_nixos", "chats/send", message),
            json!({ "path": THREAD_PATH, "text": "Kup ser", "from": "dev_nixos/dev_laptop", "id": "0123456789" })
        );
        let start = json!({ "text": "Kup ser", "from": "dev_laptop", "id": "0123456789" });
        assert_eq!(ask("self", "chats/start", start)["from"], "self/dev_laptop");
        // Without one, and for anything else, the handlers are not told who asked.
        let plain = json!({ "path": THREAD_PATH, "text": "Kup ser", "from": "dev_laptop" });
        assert!(ask("dev_nixos", "chats/send", plain).get("from").is_none());
    }

    /// An app with a notebook and no AI set up: its own assistant answers at once.
    fn app_with_a_notebook(dir: &Path) -> tauri::App<tauri::test::MockRuntime> {
        let vault = dir.join("Notatnik ąćę");
        let docs = dir.join("docs");
        fs::create_dir_all(&vault).unwrap();
        fs::create_dir_all(&docs).unwrap();
        let app = tauri::test::mock_app();
        app.manage(Mutex::new(AppBackend::with_paths(
            Some(dir.join("shell-state.json")),
            Some(vault),
            Some(docs),
        )));
        app
    }

    #[test]
    fn a_start_and_a_message_asked_again_under_their_id_are_done_once() {
        let dir = tempfile::tempdir().unwrap();
        let app = app_with_a_notebook(dir.path());
        let app = app.handle();
        let ask = |from: &str| json!({ "text": "Zrób listę — żółty ser", "id": "start-0001", "from": from });

        let first = host_chat_start(app, &ask("dev_laptop")).unwrap();
        let again = host_chat_start(app, &ask("dev_laptop")).unwrap();
        assert_eq!(first["path"], again["path"]);
        assert_eq!(load_saved_threads(app).len(), 1);
        // The same id of another device is that device's.
        let other = host_chat_start(app, &ask("dev_telefon")).unwrap();
        assert_ne!(first["path"], other["path"]);
        assert_eq!(load_saved_threads(app).len(), 2);

        let path = first["path"].as_str().unwrap().to_owned();
        let sent_of = |text: &str| {
            load_saved_threads(app)
                .iter()
                .flat_map(|t| &t.messages)
                .filter(|m| m.role == AgentMessageRole::User && m.text == text)
                .count()
        };
        let message = |mode: &str| {
            json!({
                "path": path, "text": "Jeszcze masło", "mode": mode,
                "id": "send-0001", "from": "dev_laptop",
            })
        };
        // (Its mode may be another one by the time it is sent again.)
        for mode in ["now", "queue"] {
            assert_eq!(host_chat_send(app, &message(mode)).unwrap()["path"], path);
        }
        assert_eq!(sent_of("Jeszcze masło"), 1);

        // One that failed did nothing: it goes under the same id once it can.
        let mut lost = message("now");
        lost["id"] = json!("send-0002");
        lost["text"] = json!("I mąkę");
        lost["path"] = json!("AI/thread--nie-ma.md");
        assert_eq!(
            host_chat_send(app, &lost).unwrap_err().0,
            control_error::NOT_FOUND
        );
        lost["path"] = json!(path);
        host_chat_send(app, &lost).unwrap();
        assert_eq!(sent_of("I mąkę"), 1);

        // No id is taken for one: neither done nor remembered.
        for bad in [
            json!("krótki"),
            json!("../../ucieczka"),
            json!("a".repeat(65)),
            json!(7),
        ] {
            let mut odd = message("now");
            odd["id"] = bad;
            assert_eq!(
                host_chat_send(app, &odd).unwrap_err().0,
                control_error::BAD_PARAMS
            );
        }
        assert_eq!(sent_of("Jeszcze masło"), 1);
    }

    #[test]
    fn a_threads_pictures_are_told_from_its_text_and_read_from_its_host() {
        const PICTURE: &str = "assets/chat-0123456789abcdef-Paragon żabki.jpg";
        const DRAWING: &str = "assets/chat-0123456789abcdef-rysunek.png";

        // The page of a thread: a message's pictures apart from its text.
        let page = format!(
            "---\ntasks: ignore\n---\n{}{}{}",
            format_message(
                ChatRole::User,
                &with_chat_pictures(
                    "Co tu widać?\nI ile to kosztowało?",
                    &[PICTURE, "Załączniki/chat-fedcba9876543210-ekran.png"]
                ),
                "\n",
                None,
                "en"
            ),
            format_message(ChatRole::Assistant, "Paragon z Żabki.", "\n", None, "en"),
            format_message(
                ChatRole::User,
                &with_chat_pictures("", &[PICTURE]),
                "\n",
                None,
                "en"
            ),
        );
        let messages = parse_markdown_messages(&page);
        assert_eq!(messages.len(), 3, "{messages:?}");
        assert_eq!(messages[0].text, "Co tu widać?\nI ile to kosztowało?");
        assert_eq!(
            messages[0].pictures,
            vec![
                RemoteThreadPictureDto {
                    path: PICTURE.to_owned(),
                    name: "Paragon żabki.jpg".to_owned(),
                },
                RemoteThreadPictureDto {
                    path: "Załączniki/chat-fedcba9876543210-ekran.png".to_owned(),
                    name: "ekran.png".to_owned(),
                },
            ]
        );
        assert_eq!(messages[1].text, "Paragon z Żabki.");
        assert!(messages[1].pictures.is_empty());
        assert_eq!(messages[2].text, "");
        assert_eq!(messages[2].pictures.len(), 1);
        // A name as a camera or a screenshot gives it comes back from the page as it went in.
        let dated = format!(
            "assets/{}",
            chat_picture_file_name(
                "0123456789abcdef",
                "Zrzut ekranu 2026-12-15 10.30.45 (@jutro) ⏰.png"
            )
        );
        let page = format_message(
            ChatRole::User,
            &with_chat_pictures("", &[dated.as_str()]),
            "\n",
            None,
            "pl",
        );
        assert_eq!(
            parse_markdown_messages(&page)[0].pictures,
            vec![RemoteThreadPictureDto {
                name: "Zrzut ekranu 2026-12-15 10.30.45 (jutro).png".to_owned(),
                path: dated,
            }]
        );
        // (A message without pictures is serialized as it always was.)
        assert_eq!(
            serde_json::to_value(&messages[1]).unwrap(),
            json!({ "id": "remote-msg-2", "role": "assistant", "text": "Paragon z Żabki.", "timestamp": "" })
        );
        assert_eq!(
            serde_json::to_value(&messages[2]).unwrap()["pictures"],
            json!([{ "path": PICTURE, "name": "Paragon żabki.jpg" }])
        );
        // A message that waits its turn names its pictures in its line.
        assert_eq!(
            waiting_line(&with_chat_pictures("Co tu widać?", &[PICTURE])),
            "Co tu widać? (Paragon żabki.jpg)"
        );
        assert_eq!(
            waiting_line(&with_chat_pictures("", &[PICTURE])),
            "Paragon żabki.jpg"
        );
        assert_eq!(waiting_line("Jeszcze masło"), "Jeszcze masło");

        // Its bytes: asked of the host by the name the notebook keeps it under.
        let host = FakeHost::start(|request| {
            if request.target.contains("rysunek") {
                return (200, raw_body("image/png", SVG_BYTES));
            }
            if request.target.contains("brak") {
                return (
                    404,
                    api_error_body("not_found", "No such picture of a conversation here"),
                );
            }
            (200, raw_body("image/jpeg", JPEG_BYTES))
        });
        let own = RemoteTarget {
            host: host.device("dev_nixos", "nixos"),
            relay: None,
        };
        let fetch = |target: &RemoteTarget, path: &str| {
            tauri::async_runtime::block_on(fetch_remote_picture(target, path))
        };
        assert_eq!(
            fetch(&own, PICTURE).unwrap(),
            RemotePictureDto {
                path: PICTURE.to_owned(),
                mime_type: "image/jpeg".to_owned(),
                data: base64::encode(JPEG_BYTES),
            }
        );
        let asked = host.asked("GET", "chats/picture");
        assert_eq!(asked.len(), 1);
        assert_eq!(
            asked[0].target,
            "chats/picture?name=assets%2Fchat-0123456789abcdef-Paragon%20%C5%BCabki.jpg"
        );
        assert_eq!(asked[0].auth, "Bearer bat_phone_token");
        // What the host gives is taken for a picture only when it is one, whatever it is called.
        assert_eq!(
            fetch(&own, DRAWING).unwrap_err(),
            "The host's answer is no picture"
        );
        assert_eq!(
            fetch(&own, "assets/chat-0123456789abcdef-brak.png").unwrap_err(),
            "No such picture of a conversation here"
        );
        // Nothing but a conversation's picture is asked for at all.
        let before = host.asked("GET", "chats/picture").len();
        for path in [
            "assets/photo.png",
            "Notatka.md",
            "../chat-0123456789abcdef-a.png",
            ".brulion/chat-0123456789abcdef-a.png",
            "",
        ] {
            assert!(fetch(&own, path).is_err(), "{path:?}");
        }
        let relayed = RemoteTarget {
            host: own.host.clone(),
            relay: Some("dev_phone".to_owned()),
        };
        assert!(fetch(&relayed, PICTURE).is_err());
        assert_eq!(host.asked("GET", "chats/picture").len(), before);
    }

    #[test]
    fn a_kept_picture_is_linked_for_an_agent_by_its_file_where_the_notebook_is_a_folder() {
        let path = "assets/chat-0123456789abcdef-Paragon żabki.jpg";
        assert_eq!(
            notebook_file_uri(Some("/home/jan/Notatki żółwia/"), path),
            "file:///home/jan/Notatki%20%C5%BC%C3%B3%C5%82wia/assets/chat-0123456789abcdef-Paragon%20%C5%BCabki.jpg"
        );
        assert_eq!(
            notebook_file_uri(
                Some("C:\\Users\\Jan\\Notes"),
                "assets/chat-0123456789abcdef-a.png"
            ),
            "file:///C:/Users/Jan/Notes/assets/chat-0123456789abcdef-a.png"
        );
        // (Android's document tree, no notebook: no link — the picture goes as a picture.)
        for root in [
            Some("content://com.android.externalstorage.documents/tree/primary%3ANotes"),
            Some("Notes"),
            Some(" "),
            None,
        ] {
            assert_eq!(notebook_file_uri(root, path), "", "{root:?}");
        }
    }

    #[test]
    fn remote_terminal_open_stream_input_resize_and_close_round_trip() {
        // Output chunks intentionally split a multi-byte Polish UTF-8 character (`ż` = C5 BC)
        // across two separate HTTP responses, include ANSI color, and send a DSR `6n` query.
        let full_output: Vec<u8> =
            b"\x1b[32mza\xc5\xbc\xc3\xb3\xc5\x82\xc4\x87\x1b[0m\x1b[6n\r\n".to_vec();
        let split_at = 8; // splits right inside `ż` (`\xc5` | `\xbc`)
        let part1 = full_output[..split_at].to_vec();
        let part2 = full_output[split_at..].to_vec();

        let step = Arc::new(AtomicU64::new(0));
        let received_inputs: Arc<Mutex<Vec<Vec<u8>>>> = Arc::default();
        let received_resizes: Arc<Mutex<Vec<(u64, u64)>>> = Arc::default();
        let deleted = Arc::new(AtomicBool::new(false));

        let step_h = Arc::clone(&step);
        let inputs_h = Arc::clone(&received_inputs);
        let resizes_h = Arc::clone(&received_resizes);
        let deleted_h = Arc::clone(&deleted);

        let host = FakeHost::start(move |req| {
            let path = req.target.split('?').next().unwrap_or_default();
            match (req.method.as_str(), path) {
                ("POST", "projects/brulion/terminals") => {
                    assert_eq!(req.auth, "Bearer bat_phone_token");
                    assert_eq!(req.body["columns"], 90);
                    assert_eq!(req.body["rows"], 25);
                    assert_eq!(req.body["worktree"], "/home/jan/brulion");
                    (201, json!({ "terminal": "t_7" }))
                }
                ("GET", "terminals/t_7/output") => {
                    let s = step_h.fetch_add(1, Ordering::SeqCst);
                    if s == 0 {
                        (
                            200,
                            json!({
                                "from": 0,
                                "data": base64::encode(&part1),
                                "next": part1.len(),
                                "exited": false,
                            }),
                        )
                    } else if s == 1 {
                        (
                            200,
                            json!({
                                "from": part1.len(),
                                "data": base64::encode(&part2),
                                "next": part1.len() + part2.len(),
                                "exited": false,
                            }),
                        )
                    } else {
                        std::thread::sleep(Duration::from_millis(25));
                        (
                            200,
                            json!({
                                "from": part1.len() + part2.len(),
                                "data": "",
                                "next": part1.len() + part2.len(),
                                "exited": false,
                            }),
                        )
                    }
                }
                ("POST", "terminals/t_7/input") => {
                    let b64 = req.body["data"].as_str().unwrap_or("");
                    let raw = base64::decode_lenient(b64.as_bytes());
                    inputs_h.lock().unwrap().push(raw);
                    (204, Value::Null)
                }
                ("POST", "terminals/t_7/resize") => {
                    let c = req.body["columns"].as_u64().unwrap_or(0);
                    let r = req.body["rows"].as_u64().unwrap_or(0);
                    resizes_h.lock().unwrap().push((c, r));
                    (204, Value::Null)
                }
                ("DELETE", "terminals/t_7") => {
                    deleted_h.store(true, Ordering::SeqCst);
                    (204, Value::Null)
                }
                _ => (404, api_error_body("not_found", "Not found")),
            }
        });

        let runtime = RemoteTerminalRuntime::with_timings(1, vec![20, 40], 3);
        let dev = host.device("dev_nixos", "nixos");
        let updates: Arc<Mutex<Vec<RemoteTerminalSnapshotDto>>> = Arc::default();
        let updates_cb = Arc::clone(&updates);

        let opened = tauri::async_runtime::block_on(runtime.open_session(
            dev,
            "brulion",
            Some("/home/jan/brulion"),
            None,
            Some(90),
            Some(25),
            None,
            Some(Arc::new(move |snap| {
                updates_cb.lock().unwrap().push(snap);
            })),
        ))
        .expect("open remote terminal");
        assert_eq!(opened.remote_terminal_id, "t_7");
        assert_eq!(opened.state, "running");
        assert_eq!(opened.cols, 90);
        assert_eq!(opened.rows, 25);

        // Wait until split UTF-8 Polish word `zażółć` is cleanly decoded with ANSI green fg.
        let decoded_snap = wait_for("decoded zażółć snapshot", || {
            let guard = updates.lock().unwrap();
            guard
                .iter()
                .rev()
                .find(|s| s.screen_rows.iter().any(|r| r.text.contains("zażółć")))
                .cloned()
        });
        assert!(
            decoded_snap
                .screen_rows
                .iter()
                .flat_map(|r| r.spans.iter())
                .any(|sp| sp.text.contains("zażółć") && sp.fg.as_deref() == Some("ansi-2")),
            "expected green ANSI span for zażółć: {:?}",
            decoded_snap.screen_rows
        );

        // Wait for automatic DSR `6n` reply write-back (`\x1b[1;7R`).
        wait_for("DSR cursor position reply sent to host", || {
            let guard = received_inputs.lock().unwrap();
            guard
                .iter()
                .any(|b| b.starts_with(b"\x1b[") && b.ends_with(b"R"))
                .then_some(())
        });

        // Send Polish AltGr character, Ctrl+C, and paste in strict FIFO order.
        let altgr = PtyKeyModifiersDto {
            shift: false,
            ctrl: true,
            alt: true,
            meta: false,
        };
        let ctrl_only = PtyKeyModifiersDto {
            shift: false,
            ctrl: true,
            alt: false,
            meta: false,
        };
        tauri::async_runtime::block_on(async {
            runtime
                .send_input(&opened.session_id, None, Some("ż"), Some(&altgr), false)
                .await
                .expect("send AltGr ż");
            runtime
                .send_input(&opened.session_id, Some("gęślą"), None, None, true)
                .await
                .expect("send paste");
            runtime
                .send_input(&opened.session_id, None, Some("c"), Some(&ctrl_only), false)
                .await
                .expect("send Ctrl+C");
        });
        let user_inputs: Vec<Vec<u8>> = received_inputs
            .lock()
            .unwrap()
            .iter()
            .filter(|b| !(b.starts_with(b"\x1b[") && b.ends_with(b"R")))
            .cloned()
            .collect();
        assert_eq!(
            user_inputs,
            vec![
                "ż".as_bytes().to_vec(),
                "gęślą".as_bytes().to_vec(),
                vec![0x03],
            ]
        );

        // Resize updates both local terminal grid and remote host.
        let resized =
            tauri::async_runtime::block_on(runtime.resize_session(&opened.session_id, 120, 40))
                .expect("resize remote terminal");
        assert_eq!(resized.cols, 120);
        assert_eq!(resized.rows, 40);
        assert_eq!(*received_resizes.lock().unwrap(), vec![(120, 40)]);

        // Close sends DELETE and is idempotent.
        assert!(tauri::async_runtime::block_on(
            runtime.close_session(&opened.session_id)
        ));
        assert!(deleted.load(Ordering::SeqCst));
        assert!(!tauri::async_runtime::block_on(
            runtime.close_session(&opened.session_id)
        ));
        assert!(runtime.snapshot(&opened.session_id).is_err());
    }

    #[test]
    fn remote_terminal_reconnects_after_transient_drop_and_reports_host_restart() {
        let poll_count = Arc::new(AtomicU64::new(0));
        let seen_froms: Arc<Mutex<Vec<String>>> = Arc::default();
        let poll_c = Arc::clone(&poll_count);
        let froms_h = Arc::clone(&seen_froms);

        let host = FakeHost::start(move |req| {
            let path = req.target.split('?').next().unwrap_or_default();
            match (req.method.as_str(), path) {
                ("POST", "projects/brulion/terminals") => (201, json!({ "terminal": "t_reconn" })),
                ("GET", "terminals/t_reconn/output") => {
                    if let Some(q) = req.target.split('?').nth(1) {
                        froms_h.lock().unwrap().push(q.to_owned());
                    }
                    match poll_c.fetch_add(1, Ordering::SeqCst) {
                        0 => (
                            200,
                            json!({
                                "from": 0,
                                "data": base64::encode(b"before-drop\r\n"),
                                "next": 13,
                                "exited": false,
                            }),
                        ),
                        // Transient 503 outage -> runtime transitions to `reconnecting` and retries.
                        1 => (
                            503,
                            api_error_body("unavailable", "Temporarily unavailable"),
                        ),
                        // Recovered -> resumes cleanly from `from=13`.
                        2 => (
                            200,
                            json!({
                                "from": 13,
                                "data": base64::encode(b"after-recover\r\n"),
                                "next": 28,
                                "exited": false,
                            }),
                        ),
                        // Host restarted -> 404 no_terminal -> runtime transitions to `disconnected`.
                        _ => (
                            404,
                            api_error_body(
                                "no_terminal",
                                "No such terminal: its program ended here",
                            ),
                        ),
                    }
                }
                ("DELETE", "terminals/t_reconn") => (204, Value::Null),
                _ => (404, api_error_body("not_found", "Not found")),
            }
        });

        let runtime = RemoteTerminalRuntime::with_timings(1, vec![15, 25], 4);
        let updates: Arc<Mutex<Vec<RemoteTerminalSnapshotDto>>> = Arc::default();
        let updates_cb = Arc::clone(&updates);

        let opened = tauri::async_runtime::block_on(runtime.open_session(
            host.device("dev_nixos", "nixos"),
            "brulion",
            None,
            None,
            Some(80),
            Some(24),
            None,
            Some(Arc::new(move |snap| {
                updates_cb.lock().unwrap().push(snap);
            })),
        ))
        .expect("open remote terminal");

        // Wait for final `disconnected` transition after recovery + host restart.
        let final_snap = wait_for("disconnected after host restart", || {
            let guard = updates.lock().unwrap();
            guard
                .iter()
                .rev()
                .find(|s| s.state == "disconnected")
                .cloned()
        });
        assert_eq!(final_snap.error_code.as_deref(), Some("no_terminal"));
        assert!(!final_snap.running);
        let screen_text: String = final_snap
            .screen_rows
            .iter()
            .map(|r| r.text.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(screen_text.contains("before-drop"), "{screen_text}");
        assert!(screen_text.contains("after-recover"), "{screen_text}");

        // Verify transient `reconnecting` state was observed and resumed at `from=13`.
        let states: Vec<String> = updates
            .lock()
            .unwrap()
            .iter()
            .map(|s| s.state.clone())
            .collect();
        assert!(states.iter().any(|s| s == "reconnecting"), "{states:?}");
        let froms = seen_froms.lock().unwrap().clone();
        assert!(
            froms.iter().any(|q| q.starts_with("from=13&")),
            "expected resume from byte offset 13: {froms:?}"
        );
        let _ = tauri::async_runtime::block_on(runtime.close_session(&opened.session_id));
    }

    #[test]
    fn remote_terminal_handles_exit_scope_errors_validation_and_close_all() {
        let deleted_ids: Arc<Mutex<Vec<String>>> = Arc::default();
        let del_h = Arc::clone(&deleted_ids);

        let host = FakeHost::start(move |req| {
            let path = req.target.split('?').next().unwrap_or_default();
            match (req.method.as_str(), path) {
                ("POST", "projects/denied/terminals") => (403, api_error_body("scope", "start")),
                ("POST", "projects/oldhost/terminals") => (
                    404,
                    api_error_body("no_terminals", "This computer runs no terminals"),
                ),
                ("POST", "projects/exiting/terminals") => (201, json!({ "terminal": "t_exit" })),
                ("GET", "terminals/t_exit/output") => (
                    200,
                    json!({
                        "from": 0,
                        "data": base64::encode(b"done\r\n"),
                        "next": 6,
                        "exited": true,
                        "exitCode": 7,
                    }),
                ),
                ("POST", "projects/live/terminals") => (201, json!({ "terminal": "t_live" })),
                ("GET", "terminals/t_live/output") => {
                    std::thread::sleep(Duration::from_millis(30));
                    (
                        200,
                        json!({ "from": 0, "data": "", "next": 0, "exited": false }),
                    )
                }
                ("DELETE", p) if p.starts_with("terminals/") => {
                    let id = p.trim_start_matches("terminals/").to_owned();
                    del_h.lock().unwrap().push(id);
                    (204, Value::Null)
                }
                _ => (404, api_error_body("not_found", "Not found")),
            }
        });

        // Project path validation rejects traversal and separators.
        assert!(validate_remote_project_id("").is_err());
        assert!(validate_remote_project_id("../etc").is_err());
        assert!(validate_remote_project_id("a/b").is_err());
        assert_eq!(validate_remote_project_id("brulion").unwrap(), "brulion");

        let runtime = RemoteTerminalRuntime::with_timings(1, vec![15], 2);
        let dev = host.device("dev_nixos", "nixos");

        // Scope denial & unsupported host errors are surfaced with their code.
        let scope_err = tauri::async_runtime::block_on(runtime.open_session(
            dev.clone(),
            "denied",
            None,
            None,
            None,
            None,
            None,
            None,
        ))
        .unwrap_err();
        assert!(scope_err.contains("scope"), "{scope_err}");

        let old_err = tauri::async_runtime::block_on(runtime.open_session(
            dev.clone(),
            "oldhost",
            None,
            None,
            None,
            None,
            None,
            None,
        ))
        .unwrap_err();
        assert!(old_err.contains("no_terminals"), "{old_err}");

        // Exiting terminal delivers exitCode and frees the host slot via DELETE.
        let exit_updates: Arc<Mutex<Vec<RemoteTerminalSnapshotDto>>> = Arc::default();
        let exit_cb = Arc::clone(&exit_updates);
        let exiting = tauri::async_runtime::block_on(runtime.open_session(
            dev.clone(),
            "exiting",
            None,
            None,
            None,
            None,
            None,
            Some(Arc::new(move |snap| {
                exit_updates.lock().unwrap().push(snap);
            })),
        ))
        .expect("open exiting terminal");
        let exited = wait_for("exited snapshot", || {
            exit_cb
                .lock()
                .unwrap()
                .iter()
                .rev()
                .find(|s| s.state == "exited")
                .cloned()
        });
        assert_eq!(exited.exit_code, Some(7));
        assert!(!exited.running);
        wait_for("host DELETE sent after exit", || {
            deleted_ids
                .lock()
                .unwrap()
                .iter()
                .any(|id| id == "t_exit")
                .then_some(())
        });

        // `close_all()` flushes DELETE for every open remote terminal (app shutdown cleanup).
        let _live = tauri::async_runtime::block_on(
            runtime.open_session(dev, "live", None, None, None, None, None, None),
        )
        .expect("open live terminal");
        runtime.close_all();
        assert!(
            deleted_ids.lock().unwrap().iter().any(|id| id == "t_live"),
            "expected close_all() to DELETE t_live: {:?}",
            *deleted_ids.lock().unwrap()
        );
        let _ = tauri::async_runtime::block_on(runtime.close_session(&exiting.session_id));
    }

    fn make_saved_thread_for_orchestrator(
        id: &str,
        title: &str,
        project: &str,
        mode: AgentMode,
        messages: Vec<brulion_app_shell::AgentMessage>,
    ) -> AgentThread {
        AgentThread {
            id: id.to_owned(),
            title: title.to_owned(),
            project: project.to_owned(),
            branch: None,
            model: "Claude Code".to_owned(),
            mode,
            state: AgentThreadState::Idle,
            updated_ago: "now".to_owned(),
            unread: Some(false),
            changed_files_count: 0,
            messages,
            parent_thread_id: None,
            fork_from_message_id: None,
            branch_label: None,
            updated_at_ms: 1_700_000_000_000,
            notes_access: None,
            acp_agent_id: None,
            acp_session_id: None,
            worktree_path: None,
            env_mode: None,
            target_device_id: None,
        }
    }

    fn make_agent_msg(
        id: &str,
        role: AgentMessageRole,
        text: &str,
    ) -> brulion_app_shell::AgentMessage {
        brulion_app_shell::AgentMessage {
            id: id.to_owned(),
            role,
            text: text.to_owned(),
            timestamp: "12:00".to_owned(),
            thinking: None,
            work_log: None,
            plan: None,
            approval: None,
            changed_files: None,
            proposed_changes: None,
            question: None,
            drawings: None,
        }
    }

    fn make_discovered_agent(id: &str, name: &str, installed: bool) -> AcpAgentInfoDto {
        AcpAgentInfoDto {
            id: id.to_owned(),
            name: name.to_owned(),
            command: id.to_owned(),
            args: Vec::new(),
            installed,
            resolved_path: installed.then(|| format!("/usr/bin/{id}")),
            protocol: "acp".to_owned(),
            note: None,
        }
    }

    #[test]
    fn slugify_thread_title_folds_polish_diacritics_and_handles_empty() {
        assert_eq!(
            slugify_thread_title("Dodaj żółty moduł ąćęłńóśźż"),
            "dodaj-zolty-modul-acelnoszz"
        );
        assert_eq!(
            slugify_thread_title("  Zażółć gęślą jaźń!\nDruga linia ignorowana"),
            "zazolc-gesla-jazn"
        );
        assert_eq!(slugify_thread_title("!!!   ---"), "thread");
    }

    #[test]
    fn handoff_and_delegation_context_preserve_polish_utf8_and_truncate_safely() {
        let mut thread = make_saved_thread_for_orchestrator(
            "th-1",
            "Refaktoryzacja żółwia ąćęłńóśźż",
            "sklep",
            AgentMode::Build,
            vec![
                make_agent_msg("m1", AgentMessageRole::User, "Pierwsze pytanie: zażółć"),
                make_agent_msg("m2", AgentMessageRole::Assistant, "Odpowiedź z gęślą jaźń"),
                make_agent_msg("m3", AgentMessageRole::User, "Kolejny krok po m2"),
            ],
        );

        let handoff = build_handoff_context(&thread).expect("handoff context");
        assert!(handoff.contains("Refaktoryzacja żółwia ąćęłńóśźż"));
        assert!(handoff.contains("USER: Pierwsze pytanie: zażółć"));
        assert!(handoff.contains("ASSISTANT: Odpowiedź z gęślą jaźń"));
        assert!(handoff.contains("USER: Kolejny krok po m2"));
        assert!(handoff.chars().count() <= MAX_HANDOFF_CONTEXT_CHARS + 1);

        // Delegation truncated at m2 must omit m3.
        let delegated = build_delegation_context(&thread, Some("m2")).expect("delegation context");
        assert!(delegated.contains("sklep"));
        assert!(delegated.contains("Odpowiedź z gęślą jaźń"));
        assert!(!delegated.contains("Kolejny krok po m2"));

        // Very long multi-byte Polish messages must truncate cleanly on UTF-8 char boundaries.
        let huge_polish = "żółć ".repeat(1500);
        thread.messages.push(make_agent_msg(
            "m4",
            AgentMessageRole::Assistant,
            &huge_polish,
        ));
        let capped = build_handoff_context(&thread).expect("capped handoff");
        assert!(capped.chars().count() <= MAX_HANDOFF_CONTEXT_CHARS + 1);
        assert!(capped.contains("żółć"));
    }

    #[test]
    fn auto_worktree_base_branch_validation_and_scratch_dir_creation() {
        // Base branch validation rejects flag injection, NUL/control chars, and traversal.
        for bad in [
            "",
            "-evil",
            "--upload-pack=sh",
            "main\0evil",
            "main\nevil",
            "../etc",
            "main@{0}",
            "a b",
            "bad:ref",
        ] {
            assert!(
                validate_base_branch_ref(bad).is_err(),
                "expected base branch '{bad:?}' to be rejected"
            );
        }
        for good in ["main", "origin/main", "HEAD", "feat/zażółć"] {
            assert_eq!(validate_base_branch_ref(good).unwrap(), good);
        }

        // Real temporary git repo for worktree creation + deduplication + flag rejection.
        let tmp = tempfile::tempdir().unwrap();
        let repo = tmp.path().join("repo");
        let wt_root = tmp.path().join("worktrees");
        let scratch_root = tmp.path().join("scratch");
        std::fs::create_dir_all(&repo).unwrap();

        let run_git = |args: &[&str]| {
            let out = std::process::Command::new("git")
                .args(args)
                .current_dir(&repo)
                .output()
                .expect("run git");
            assert!(
                out.status.success(),
                "git {:?} failed: {}",
                args,
                String::from_utf8_lossy(&out.stderr)
            );
        };
        run_git(&["init", "-b", "main"]);
        run_git(&["config", "user.email", "test@brulion.local"]);
        run_git(&["config", "user.name", "Test"]);
        std::fs::write(repo.join("README.md"), "# Test\n").unwrap();
        run_git(&["add", "README.md"]);
        run_git(&["commit", "-m", "init"]);

        // Reject flag injection before touching git.
        let err = create_auto_worktree_in_root(
            &repo,
            &wt_root,
            "Sklep Żółw",
            "Dodaj żółty moduł",
            Some("-evil"),
        )
        .unwrap_err();
        assert!(err.contains("Invalid base branch"), "{err}");

        // First auto-worktree folds Polish diacritics cleanly.
        let (wt1, br1) = create_auto_worktree_in_root(
            &repo,
            &wt_root,
            "Sklep Żółw",
            "Dodaj żółty moduł ąćęłńóśźż",
            Some("main"),
        )
        .expect("create first worktree");
        assert!(Path::new(&wt1).is_dir(), "worktree dir missing: {wt1}");
        assert!(
            wt1.ends_with("sklep-zolw/dodaj-zolty-modul-acelnoszz"),
            "{wt1}"
        );
        assert_eq!(br1, "brulion/dodaj-zolty-modul-acelnoszz");

        // Second worktree for the same prompt deduplicates to `-2`.
        let (wt2, br2) = create_auto_worktree_in_root(
            &repo,
            &wt_root,
            "Sklep Żółw",
            "Dodaj żółty moduł ąćęłńóśźż",
            None,
        )
        .expect("create deduplicated worktree");
        assert!(Path::new(&wt2).is_dir());
        assert!(
            wt2.ends_with("sklep-zolw/dodaj-zolty-modul-acelnoszz-2"),
            "{wt2}"
        );
        assert_eq!(br2, "brulion/dodaj-zolty-modul-acelnoszz-2");

        // Scratch directory auto-creation & deduplication.
        let s1 = create_scratch_dir_in_root(&scratch_root, "2026-12-19", "Notatka żółwia")
            .expect("scratch 1");
        let s2 = create_scratch_dir_in_root(&scratch_root, "2026-12-19", "Notatka żółwia")
            .expect("scratch 2");
        assert!(Path::new(&s1).is_dir());
        assert!(Path::new(&s2).is_dir());
        assert!(s1.ends_with("2026-12-19-notatka-zolwia"), "{s1}");
        assert!(s2.ends_with("2026-12-19-notatka-zolwia-2"), "{s2}");
    }

    #[test]
    fn auto_start_routing_notes_isolation_agent_priority_and_workspace_resolution() {
        // 1. Notes mode defaults notes_access = true; T3Code build/plan defaults false;
        //    explicit notes_access = Some(true) on T3Code project enables BOTH code cwd + notes MCP.
        assert_eq!(
            resolve_effective_mode_and_notes_access(None, None, Some("Notes"), None),
            ("notes", true)
        );
        assert_eq!(
            resolve_effective_mode_and_notes_access(None, None, Some("brulion"), None),
            ("build", false)
        );
        assert_eq!(
            resolve_effective_mode_and_notes_access(Some("plan"), None, Some("brulion"), None),
            ("plan", false)
        );
        assert_eq!(
            resolve_effective_mode_and_notes_access(
                Some("build"),
                Some(true),
                Some("brulion"),
                None
            ),
            ("build", true)
        );
        let mut saved_code_with_notes = make_saved_thread_for_orchestrator(
            "th-code",
            "Kod + Notatki",
            "brulion",
            AgentMode::Build,
            Vec::new(),
        );
        saved_code_with_notes.notes_access = Some(true);
        assert_eq!(
            resolve_effective_mode_and_notes_access(None, None, None, Some(&saved_code_with_notes)),
            ("build", true)
        );

        // 2. Agent selection priority: explicit -> model -> saved -> priority list -> custom -> NeedsSetup.
        let agents = vec![
            make_discovered_agent("gemini", "Gemini CLI", true),
            make_discovered_agent("codex", "Codex", true),
            make_discovered_agent("claude", "Claude Code", false),
            make_discovered_agent("my-custom", "My Custom ACP", true),
        ];
        // Priority picks codex over gemini/custom when claude is not installed.
        assert_eq!(
            resolve_target_acp_agent(&agents, None, None, None, None, true),
            AgentResolutionOutcome::Selected(ResolvedAgentChoice {
                agent_id: "codex".to_owned(),
                agent_name: "Codex".to_owned(),
                explicit: false,
            })
        );
        // Model hint with `acp:` prefix selects matching installed agent.
        assert_eq!(
            resolve_target_acp_agent(&agents, None, Some("acp:my-custom"), None, None, true),
            AgentResolutionOutcome::Selected(ResolvedAgentChoice {
                agent_id: "my-custom".to_owned(),
                agent_name: "My Custom ACP".to_owned(),
                explicit: true,
            })
        );
        // Uninstalled explicit agent returns NeedsSetup.
        assert!(matches!(
            resolve_target_acp_agent(&agents, Some("claude"), None, None, None, true),
            AgentResolutionOutcome::NeedsSetup(_)
        ));
        // Remote device allows starting even when nothing is installed locally.
        let none_installed = vec![make_discovered_agent("claude", "Claude Code", false)];
        assert!(matches!(
            resolve_target_acp_agent(&none_installed, None, None, None, None, true),
            AgentResolutionOutcome::NeedsSetup(_)
        ));
        assert!(matches!(
            resolve_target_acp_agent(&none_installed, Some("claude"), None, None, Some("dev-1"), true),
            AgentResolutionOutcome::Selected(ResolvedAgentChoice { ref agent_id, .. }) if agent_id == "claude"
        ));

        // 3. T3Code project with notes_access=true STILL resolves cwd to the project folder (not vault).
        let tmp = tempfile::tempdir().unwrap();
        let proj_dir = tmp.path().join("my-repo");
        let vault_dir = tmp.path().join("my-vault");
        std::fs::create_dir_all(&proj_dir).unwrap();
        std::fs::create_dir_all(&vault_dir).unwrap();
        let proj_str = proj_dir.to_string_lossy().into_owned();
        let vault_str = vault_dir.to_string_lossy().into_owned();

        let ws_code = resolve_thread_workspace_in_roots(
            None,
            "my-repo",
            Some(("my-repo", "My Repo", &proj_str)),
            Some("local"),
            None,
            "Sprawdź kod i notatki",
            None,
            "build",
            Some(&vault_str),
            &tmp.path().join("wt"),
            &tmp.path().join("scratch"),
            "2026-12-19",
        )
        .expect("code workspace");
        assert_eq!(ws_code.working_dir, proj_str);
        assert_eq!(ws_code.env_mode, "local");

        let ws_notes = resolve_thread_workspace_in_roots(
            None,
            "Notes",
            None,
            None,
            None,
            "Podsumuj notatki",
            None,
            "notes",
            Some(&vault_str),
            &tmp.path().join("wt"),
            &tmp.path().join("scratch"),
            "2026-12-19",
        )
        .expect("notes workspace");
        assert_eq!(ws_notes.working_dir, vault_str);
        assert_eq!(ws_notes.env_mode, "notes");

        // 4. Notes mismatch detection strictly enforces isolation.
        assert!(!session_notes_mismatch(false, Some(false), false));
        assert!(session_notes_mismatch(false, Some(false), true));
        assert!(session_notes_mismatch(true, Some(true), false));
        assert!(session_notes_mismatch(true, None, false));
        assert!(!session_notes_mismatch(false, Some(true), true));
        assert!(session_notes_mismatch(false, Some(true), false));
    }

    #[cfg(unix)]
    #[test]
    fn acp_thread_orchestrator_end_to_end_send_notes_toggle_handoff_and_delegate() {
        let dir = tempfile::tempdir().unwrap();
        let vault_dir = dir.path().join("vault");
        let docs_dir = dir.path().join("docs");
        let repo_dir = dir.path().join("repo");
        let state_path = dir.path().join("shell-state.json");
        std::fs::create_dir_all(&vault_dir).unwrap();
        std::fs::create_dir_all(&docs_dir).unwrap();
        std::fs::create_dir_all(&repo_dir).unwrap();

        // Initialize a real git repo for the registered Code project.
        for args in [
            vec!["init", "-b", "main"],
            vec!["config", "user.email", "test@brulion.local"],
            vec!["config", "user.name", "Test"],
        ] {
            let out = std::process::Command::new("git")
                .args(&args)
                .current_dir(&repo_dir)
                .output()
                .expect("git init");
            assert!(out.status.success());
        }
        std::fs::write(repo_dir.join("lib.rs"), "pub fn ok() {}\n").unwrap();
        for args in [vec!["add", "lib.rs"], vec!["commit", "-m", "init"]] {
            let out = std::process::Command::new("git")
                .args(&args)
                .current_dir(&repo_dir)
                .output()
                .expect("git commit");
            assert!(out.status.success());
        }

        // Write a tiny real mock ACP agent script supporting initialize, session/new, session/prompt.
        let log_a = dir.path().join("wire-a.jsonl");
        let log_b = dir.path().join("wire-b.jsonl");
        let script_path = dir.path().join("mock-acp-orch.py");
        let script = r#"import json, sys

log_path = sys.argv[1]
agent_label = sys.argv[2]

def log(obj):
    with open(log_path, "a", encoding="utf-8") as f:
        f.write(json.dumps(obj, ensure_ascii=False) + "\n")

def send(obj):
    sys.stdout.write(json.dumps(obj, ensure_ascii=False) + "\n")
    sys.stdout.flush()

for raw in sys.stdin:
    line = raw.strip()
    if not line:
        continue
    msg = json.loads(line)
    log(msg)
    method = msg.get("method")
    req_id = msg.get("id")
    params = msg.get("params") or {}
    if method == "initialize":
        send({
            "jsonrpc": "2.0",
            "id": req_id,
            "result": {
                "protocolVersion": 1,
                "agentInfo": {"name": agent_label, "version": "1.0.0"},
                "agentCapabilities": {"loadSession": True},
            },
        })
    elif method == "session/new":
        send({
            "jsonrpc": "2.0",
            "id": req_id,
            "result": {"sessionId": f"acp_sess_{agent_label}"},
        })
    elif method == "session/prompt":
        text = " ".join(b.get("text", "") for b in params.get("prompt", []))
        send({
            "jsonrpc": "2.0",
            "method": "session/update",
            "params": {
                "sessionId": params.get("sessionId", "s1"),
                "update": {
                    "sessionUpdate": "agent_message_chunk",
                    "content": {"type": "text", "text": f"[{agent_label}] OK: {text}"},
                },
            },
        })
        send({"jsonrpc": "2.0", "id": req_id, "result": {"stopReason": "end_turn"}})
"#;
        std::fs::write(&script_path, script).unwrap();

        let app = tauri::test::mock_app();
        let backend = AppBackend::with_paths(
            Some(state_path.clone()),
            Some(vault_dir.clone()),
            Some(docs_dir),
        );
        let code_mode = CodeModeRuntime::from_persisted(
            Some(state_path.clone()),
            crate::paths::PersistedCodeModeState {
                code_projects: vec![crate::paths::PersistedCodeProject {
                    id: "sklep".to_owned(),
                    name: "Sklep".to_owned(),
                    root_path: repo_dir.to_string_lossy().into_owned(),
                    added_at: "2026-12-19T00:00:00Z".to_owned(),
                }],
            },
        );
        let acp_rt = AcpAgentsRuntime::with_paths(Some(state_path), None, None);
        acp_rt
            .manage_custom_agents(
                "add",
                Some("mock-a".to_owned()),
                Some("Mock A".to_owned()),
                Some("python3".to_owned()),
                Some(vec![
                    script_path.to_string_lossy().into_owned(),
                    log_a.to_string_lossy().into_owned(),
                    "MockA".to_owned(),
                ]),
            )
            .expect("register custom mock-a");
        acp_rt
            .manage_custom_agents(
                "add",
                Some("mock-b".to_owned()),
                Some("Mock B".to_owned()),
                Some("python3".to_owned()),
                Some(vec![
                    script_path.to_string_lossy().into_owned(),
                    log_b.to_string_lossy().into_owned(),
                    "MockB".to_owned(),
                ]),
            )
            .expect("register custom mock-b");

        app.manage(Mutex::new(backend));
        app.manage(code_mode);
        app.manage(acp_rt);

        let handle = app.handle().clone();

        // 1. Auto-start a T3Code project thread with mock-a (notes_access defaults to false).
        let sent = tauri::async_runtime::block_on(acp_thread_send(
            handle.clone(),
            None,
            "Sprawdź kod żółwia".to_owned(),
            Some("sklep".to_owned()),
            Some("build".to_owned()),
            None,
            Some("mock-a".to_owned()),
            None,
            Some("local".to_owned()),
            None,
            None,
            None,
            Some(true),
            None,
        ))
        .expect("acp_thread_send auto-start");

        assert!(sent.routed);
        assert!(!sent.needs_acp_setup);
        let thread_id = sent.thread_id.clone().expect("thread_id");
        let first_session_id = sent.session_id.clone().expect("session_id");
        assert_eq!(sent.agent_id.as_deref(), Some("mock-a"));
        assert_eq!(sent.notes_access, Some(false));
        assert_eq!(
            sent.working_dir.as_deref(),
            Some(repo_dir.to_string_lossy().as_ref())
        );
        assert_eq!(sent.env_mode.as_deref(), Some("local"));

        // Wait until first turn finishes and mirrors into the saved thread.
        wait_for("first turn ready and mirrored", || {
            let acp = handle.state::<AcpAgentsRuntime>();
            let poll = acp.session_poll_by_id(&first_session_id)?;
            if poll.status != "ready" {
                return None;
            }
            let _ = mirror_acp_session(&handle, &first_session_id);
            let saved = load_saved_threads(&handle)
                .into_iter()
                .find(|t| t.id == thread_id)?;
            (saved.messages.len() >= 2 && saved.acp_session_id.as_deref() == Some("acp_sess_MockA"))
                .then_some(())
        });

        // 2. Verify acp_thread_session surfaces enriched metadata including acp_session_id & working_dir.
        let sess_dto = tauri::async_runtime::block_on(acp_thread_session(
            handle.clone(),
            thread_id.clone(),
            Some("sklep".to_owned()),
            Some("build".to_owned()),
            None,
            Some(true),
        ))
        .expect("acp_thread_session");
        assert!(sess_dto.linked);
        assert_eq!(sess_dto.acp_session_id.as_deref(), Some("acp_sess_MockA"));
        assert_eq!(
            sess_dto.working_dir.as_deref(),
            Some(repo_dir.to_string_lossy().as_ref())
        );

        // 3. Toggle notes_access mid-thread via acp_thread_set_notes_access -> restarts cleanly!
        let toggled = tauri::async_runtime::block_on(acp_thread_set_notes_access(
            handle.clone(),
            thread_id.clone(),
            true,
        ))
        .expect("acp_thread_set_notes_access");
        assert!(toggled.ok);
        assert!(toggled.notes_access);
        assert!(toggled.restarted);
        let restarted_sid = toggled.session_id.clone().expect("restarted session_id");
        assert_ne!(restarted_sid, first_session_id);

        let saved_after_toggle = load_saved_threads(&handle)
            .into_iter()
            .find(|t| t.id == thread_id)
            .expect("saved thread");
        assert_eq!(saved_after_toggle.notes_access, Some(true));

        // Wait until restarted session handshake completes (`ready`).
        wait_for("restarted session ready", || {
            let acp = handle.state::<AcpAgentsRuntime>();
            let poll = acp.session_poll_by_id(&restarted_sid)?;
            (poll.status == "ready").then_some(())
        });

        // 4. Delegate from parent thread to mock-b (inheriting workspace & notes_access=true).
        let delegated = tauri::async_runtime::block_on(acp_thread_delegate(
            handle.clone(),
            thread_id.clone(),
            None,
            "mock-b".to_owned(),
            "Napisz testy dla żółwia".to_owned(),
            None,
            Some("same".to_owned()),
            None,
            None,
        ))
        .expect("acp_thread_delegate");
        assert!(delegated.routed);
        let child_id = delegated.thread_id.clone().expect("child_id");
        let child_sid = delegated.session_id.clone().expect("child_sid");
        assert_ne!(child_id, thread_id);
        assert_eq!(delegated.agent_id.as_deref(), Some("mock-b"));
        assert_eq!(
            delegated.working_dir.as_deref(),
            Some(repo_dir.to_string_lossy().as_ref())
        );

        let child_thread = load_saved_threads(&handle)
            .into_iter()
            .find(|t| t.id == child_id)
            .expect("child thread persisted");
        assert_eq!(
            child_thread.parent_thread_id.as_deref(),
            Some(thread_id.as_str())
        );
        assert_eq!(child_thread.notes_access, Some(true));
        assert!(
            child_thread
                .branch_label
                .as_deref()
                .is_some_and(|l| l.starts_with("Delegated → ")),
            "{:?}",
            child_thread.branch_label
        );

        // Wait for delegated child prompt to arrive at mock-b with parent delegation context.
        wait_for("mock-b received delegation context", || {
            let raw = std::fs::read_to_string(&log_b).ok()?;
            (raw.contains("Delegated task from parent thread")
                && raw.contains("Sprawdź kod żółwia")
                && raw.contains("Napisz testy dla żółwia"))
            .then_some(())
        });

        // 5. Switch agent mid-thread on parent thread from mock-a to mock-b via acp_thread_send
        //    -> stops restarted mock-a session and starts mock-b with conversation handoff context.
        let switched = tauri::async_runtime::block_on(acp_thread_send(
            handle.clone(),
            Some(thread_id.clone()),
            "Przejmij wątek w mock-b".to_owned(),
            Some("sklep".to_owned()),
            Some("build".to_owned()),
            None,
            Some("mock-b".to_owned()),
            None,
            None,
            None,
            None,
            None,
            Some(true),
            None,
        ))
        .expect("mid-thread agent switch");
        assert!(switched.routed);
        let switched_sid = switched.session_id.clone().expect("switched_sid");
        assert_ne!(switched_sid, restarted_sid);
        assert_eq!(switched.agent_id.as_deref(), Some("mock-b"));

        wait_for("mock-b received conversation handoff context", || {
            let raw = std::fs::read_to_string(&log_b).ok()?;
            (raw.contains("Conversation handoff from previous session")
                && raw.contains("Przejmij wątek w mock-b"))
            .then_some(())
        });

        // Cleanly stop spawned test sessions.
        let acp = handle.state::<AcpAgentsRuntime>();
        let _ = acp.stop_session_sync(&switched_sid);
        let _ = acp.stop_session_sync(&child_sid);
    }

    #[test]
    fn scratch_project_labels_en_pl_de_and_session_option_extraction() {
        for label in [
            "scratch",
            "Scratch",
            "No project",
            "No project (Scratch)",
            "  no project (scratch)  ",
            "Bez projektu",
            "Bez projektu (Scratch)",
            "Ohne Projekt",
            "Ohne Projekt (Scratch)",
            "OHNE PROJEKT",
        ] {
            assert!(
                is_scratch_project_label(label),
                "expected scratch label: {label:?}"
            );
        }
        for non_scratch in ["", "brulion", "Notes", "Notatki", "Notizen", "Projekt Żółć"] {
            assert!(
                !is_scratch_project_label(non_scratch),
                "unexpected scratch match: {non_scratch:?}"
            );
        }

        // Empty / None session info yields empty maps.
        assert_eq!(
            extract_initial_config_from_session_info(None),
            (BTreeMap::new(), BTreeMap::new())
        );

        let info = AcpSessionInfoDto {
            title: "Sesja żółć".to_owned(),
            options: vec![
                AcpConfigOptionDto {
                    id: "model".to_owned(),
                    name: "Model".to_owned(),
                    description: String::new(),
                    category: "model".to_owned(),
                    boolean: false,
                    current_value: json!("beta"),
                    choices: vec![AcpConfigChoiceDto {
                        value: "beta".to_owned(),
                        name: "Beta".to_owned(),
                        description: String::new(),
                        group: String::new(),
                    }],
                    via: "config".to_owned(),
                },
                AcpConfigOptionDto {
                    id: "mode".to_owned(),
                    name: "Mode".to_owned(),
                    description: String::new(),
                    category: "mode".to_owned(),
                    boolean: false,
                    current_value: json!("tryb-żółć"),
                    choices: Vec::new(),
                    via: "mode".to_owned(),
                },
                AcpConfigOptionDto {
                    id: "thinking".to_owned(),
                    name: "Thinking".to_owned(),
                    description: String::new(),
                    category: String::new(),
                    boolean: true,
                    current_value: json!(true),
                    choices: Vec::new(),
                    via: "config".to_owned(),
                },
                AcpConfigOptionDto {
                    id: "verbose".to_owned(),
                    name: "Verbose".to_owned(),
                    description: String::new(),
                    category: String::new(),
                    boolean: true,
                    current_value: json!(false),
                    choices: Vec::new(),
                    via: "config".to_owned(),
                },
                AcpConfigOptionDto {
                    id: "   ".to_owned(),
                    name: "Blank".to_owned(),
                    description: String::new(),
                    category: String::new(),
                    boolean: false,
                    current_value: json!("ignored"),
                    choices: Vec::new(),
                    via: "config".to_owned(),
                },
            ],
            commands: Vec::new(),
            usage: None,
        };
        let (str_cfg, bool_cfg) = extract_initial_config_from_session_info(Some(&info));
        assert_eq!(str_cfg.get("model").map(String::as_str), Some("beta"));
        assert_eq!(str_cfg.get("mode").map(String::as_str), Some("tryb-żółć"));
        assert_eq!(str_cfg.len(), 2);
        assert_eq!(bool_cfg.get("thinking"), Some(&true));
        assert_eq!(bool_cfg.get("verbose"), Some(&false));
        assert_eq!(bool_cfg.len(), 2);
    }

    #[test]
    fn cleanup_created_workspace_removes_new_worktree_and_scratch_but_preserves_reused() {
        let tmp = tempfile::tempdir().unwrap();
        let repo = tmp.path().join("repo");
        let wt_root = tmp.path().join("worktrees");
        let scratch_root = tmp.path().join("scratch");
        std::fs::create_dir_all(&repo).unwrap();

        let run_git = |args: &[&str]| {
            let out = std::process::Command::new("git")
                .args(args)
                .current_dir(&repo)
                .output()
                .expect("run git");
            assert!(
                out.status.success(),
                "git {:?} failed: {}",
                args,
                String::from_utf8_lossy(&out.stderr)
            );
        };
        run_git(&["init", "-b", "main"]);
        run_git(&["config", "user.email", "test@brulion.local"]);
        run_git(&["config", "user.name", "Test"]);
        std::fs::write(repo.join("README.md"), "# Test\n").unwrap();
        run_git(&["add", "README.md"]);
        run_git(&["commit", "-m", "init"]);

        let repo_str = repo.to_string_lossy().into_owned();

        // 1. Newly created git worktree + branch are both removed by cleanup_created_workspace.
        let fresh_wt = resolve_thread_workspace_in_roots(
            None,
            "sklep",
            Some(("sklep", "Sklep", &repo_str)),
            Some("worktree"),
            Some("main"),
            "Wyciek worktree żółć",
            None,
            "build",
            None,
            &wt_root,
            &scratch_root,
            "2026-12-19",
        )
        .expect("fresh worktree");
        let wt_path = fresh_wt.worktree_path.clone().expect("wt_path");
        let wt_branch = fresh_wt.branch.clone().expect("wt_branch");
        assert!(fresh_wt.created_worktree.is_some());
        assert!(Path::new(&wt_path).is_dir());
        assert!(list_local_git_branches(&repo).contains(&wt_branch));

        cleanup_created_workspace(&fresh_wt);
        assert!(
            !Path::new(&wt_path).exists(),
            "fresh worktree dir leaked: {wt_path}"
        );
        assert!(
            !list_local_git_branches(&repo).contains(&wt_branch),
            "fresh worktree branch leaked: {wt_branch}"
        );

        // 2. Reused existing saved worktree is NEVER deleted on cleanup.
        let keep_wt = resolve_thread_workspace_in_roots(
            None,
            "sklep",
            Some(("sklep", "Sklep", &repo_str)),
            Some("worktree"),
            Some("main"),
            "Istniejący worktree",
            None,
            "build",
            None,
            &wt_root,
            &scratch_root,
            "2026-12-19",
        )
        .expect("keep worktree");
        let mut saved = make_saved_thread_for_orchestrator(
            "th-existing-wt",
            "Existing",
            "sklep",
            AgentMode::Build,
            Vec::new(),
        );
        saved.worktree_path = keep_wt.worktree_path.clone();
        saved.branch = keep_wt.branch.clone();
        saved.env_mode = Some("worktree".to_owned());

        let reused = resolve_thread_workspace_in_roots(
            Some(&saved),
            "sklep",
            Some(("sklep", "Sklep", &repo_str)),
            Some("worktree"),
            None,
            "Kolejny prompt",
            None,
            "build",
            None,
            &wt_root,
            &scratch_root,
            "2026-12-19",
        )
        .expect("reused worktree");
        assert!(reused.created_worktree.is_none());
        cleanup_created_workspace(&reused);
        assert!(
            Path::new(keep_wt.worktree_path.as_deref().unwrap()).is_dir(),
            "reused worktree must be preserved"
        );

        // 3. German scratch label creates a scratch dir that cleanup_created_workspace removes.
        let scratch_ws = resolve_thread_workspace_in_roots(
            None,
            "Ohne Projekt (Scratch)",
            None,
            None,
            None,
            "Szybki szkic żółć",
            None,
            "build",
            None,
            &wt_root,
            &scratch_root,
            "2026-12-19",
        )
        .expect("german scratch workspace");
        assert_eq!(scratch_ws.env_mode, "scratch");
        assert!(scratch_ws.created_scratch_dir.is_some());
        let scratch_path = scratch_ws.working_dir.clone();
        assert!(Path::new(&scratch_path).is_dir());
        cleanup_created_workspace(&scratch_ws);
        assert!(
            !Path::new(&scratch_path).exists(),
            "fresh scratch dir leaked: {scratch_path}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn acp_notes_toggle_preserves_options_error_rollback_stops_sessions_and_remote_notes_access() {
        let dir = tempfile::tempdir().unwrap();
        let vault_dir = dir.path().join("vault");
        let docs_dir = dir.path().join("docs");
        let repo_dir = dir.path().join("repo");
        let state_path = dir.path().join("shell-state.json");
        std::fs::create_dir_all(&vault_dir).unwrap();
        std::fs::create_dir_all(&docs_dir).unwrap();
        std::fs::create_dir_all(&repo_dir).unwrap();

        let log_path = dir.path().join("wire-opts.jsonl");
        let script_path = dir.path().join("mock-acp-opts.py");
        let script = r#"import json, sys

log_path = sys.argv[1]
state = {"model": "alpha", "effort": "low", "thinking": False}

def log(obj):
    with open(log_path, "a", encoding="utf-8") as f:
        f.write(json.dumps(obj, ensure_ascii=False) + "\n")

def send(obj):
    sys.stdout.write(json.dumps(obj, ensure_ascii=False) + "\n")
    sys.stdout.flush()

def config_options():
    return [
        {
            "id": "model",
            "name": "Model",
            "category": "model",
            "type": "select",
            "currentValue": state["model"],
            "options": [
                {"value": "alpha", "name": "Alpha"},
                {"value": "beta", "name": "Beta"},
            ],
        },
        {
            "id": "effort",
            "name": "Effort",
            "category": "thought_level",
            "type": "select",
            "currentValue": state["effort"],
            "options": [
                {"value": "low", "name": "Low"},
                {"value": "high", "name": "High"},
            ],
        },
        {
            "id": "thinking",
            "name": "Thinking",
            "type": "boolean",
            "currentValue": state["thinking"],
        },
    ]

for raw in sys.stdin:
    line = raw.strip()
    if not line:
        continue
    msg = json.loads(line)
    log(msg)
    method = msg.get("method")
    req_id = msg.get("id")
    params = msg.get("params") or {}
    if method == "initialize":
        send({
            "jsonrpc": "2.0",
            "id": req_id,
            "result": {
                "protocolVersion": 1,
                "agentInfo": {"name": "MockOpts", "version": "1.0.0"},
                "agentCapabilities": {"loadSession": True},
            },
        })
    elif method == "session/new":
        send({
            "jsonrpc": "2.0",
            "id": req_id,
            "result": {"sessionId": "acp_opts_sess", "configOptions": config_options()},
        })
    elif method == "session/set_config_option":
        cid = params.get("configId")
        val = params.get("value")
        if cid in state:
            state[cid] = val
        send({
            "jsonrpc": "2.0",
            "id": req_id,
            "result": {"configOptions": config_options()},
        })
    elif method == "session/prompt":
        send({
            "jsonrpc": "2.0",
            "method": "session/update",
            "params": {
                "sessionId": params.get("sessionId", "s1"),
                "update": {
                    "sessionUpdate": "agent_message_chunk",
                    "content": {"type": "text", "text": "OK żółć"},
                },
            },
        })
        send({"jsonrpc": "2.0", "id": req_id, "result": {"stopReason": "end_turn"}})
"#;
        std::fs::write(&script_path, script).unwrap();

        let app = tauri::test::mock_app();
        let backend = AppBackend::with_paths(
            Some(state_path.clone()),
            Some(vault_dir.clone()),
            Some(docs_dir),
        );
        let code_mode = CodeModeRuntime::from_persisted(
            Some(state_path.clone()),
            crate::paths::PersistedCodeModeState {
                code_projects: vec![crate::paths::PersistedCodeProject {
                    id: "sklep".to_owned(),
                    name: "Sklep".to_owned(),
                    root_path: repo_dir.to_string_lossy().into_owned(),
                    added_at: "2026-12-19T00:00:00Z".to_owned(),
                }],
            },
        );
        let acp_rt = AcpAgentsRuntime::with_paths(Some(state_path.clone()), None, None);
        acp_rt
            .manage_custom_agents(
                "add",
                Some("mock-opts".to_owned()),
                Some("Mock Opts".to_owned()),
                Some("python3".to_owned()),
                Some(vec![
                    script_path.to_string_lossy().into_owned(),
                    log_path.to_string_lossy().into_owned(),
                ]),
            )
            .expect("register mock-opts");

        app.manage(Mutex::new(backend));
        app.manage(code_mode);
        app.manage(acp_rt);
        let handle = app.handle().clone();

        // 1. Start a thread, change model=beta, effort=high, thinking=true, then toggle notes_access.
        let sent = tauri::async_runtime::block_on(acp_thread_send(
            handle.clone(),
            None,
            "Test zachowania opcji żółć".to_owned(),
            Some("sklep".to_owned()),
            Some("build".to_owned()),
            None,
            Some("mock-opts".to_owned()),
            None,
            Some("local".to_owned()),
            None,
            None,
            None,
            Some(true),
            None,
        ))
        .expect("start thread");
        let thread_id = sent.thread_id.expect("thread_id");
        let sid1 = sent.session_id.expect("session_id");

        wait_for("first session ready with configOptions", || {
            let acp = handle.state::<AcpAgentsRuntime>();
            let poll = acp.session_poll_by_id(&sid1)?;
            (poll.status == "ready" && poll.session_info.is_some()).then_some(())
        });

        let acp = handle.state::<AcpAgentsRuntime>();
        acp.session_set_option_sync(&sid1, "model".to_owned(), "beta".to_owned())
            .expect("set model");
        acp.session_set_option_sync(&sid1, "effort".to_owned(), "high".to_owned())
            .expect("set effort");
        acp.session_set_option_sync(&sid1, "thinking".to_owned(), "true".to_owned())
            .expect("set thinking");

        wait_for("options updated on live session", || {
            let poll = acp.session_poll_by_id(&sid1)?;
            let opts = &poll.session_info.as_ref()?.options;
            let model_ok = opts
                .iter()
                .any(|o| o.id == "model" && o.current_value == json!("beta"));
            let effort_ok = opts
                .iter()
                .any(|o| o.id == "effort" && o.current_value == json!("high"));
            let thinking_ok = opts
                .iter()
                .any(|o| o.id == "thinking" && o.current_value == json!(true));
            (model_ok && effort_ok && thinking_ok).then_some(())
        });

        // Toggle notes_access -> restarts session and MUST preserve model=beta, effort=high, thinking=true.
        let toggled = tauri::async_runtime::block_on(acp_thread_set_notes_access(
            handle.clone(),
            thread_id,
            true,
        ))
        .expect("toggle notes access");
        assert!(toggled.restarted);
        let sid2 = toggled.session_id.expect("restarted sid");
        assert_ne!(sid2, sid1);

        wait_for("restarted session preserves all options", || {
            let poll = acp.session_poll_by_id(&sid2)?;
            if poll.status != "ready" {
                return None;
            }
            let opts = &poll.session_info.as_ref()?.options;
            let model_ok = opts
                .iter()
                .any(|o| o.id == "model" && o.current_value == json!("beta"));
            let effort_ok = opts
                .iter()
                .any(|o| o.id == "effort" && o.current_value == json!("high"));
            let thinking_ok = opts
                .iter()
                .any(|o| o.id == "thinking" && o.current_value == json!(true));
            (model_ok && effort_ok && thinking_ok).then_some(())
        });
        let _ = acp.stop_session_sync(&sid2);

        // 2. host_chat_start wires notes_access=true for Notes threads and false by default for Code projects.
        let notes_res = host_chat_start(
            &handle,
            &json!({
                "partner": "acp:mock-opts",
                "project": "Notatki",
                "text": "Sprawdź notatkę żółć",
            }),
        )
        .expect("host_chat_start notes");
        assert_eq!(notes_res["thread"]["notesAccess"], json!(true));
        if let Some(sid) = notes_res["sessionId"].as_str() {
            let _ = acp.stop_session_sync(sid);
        }

        let code_res = host_chat_start(
            &handle,
            &json!({
                "partner": "acp:mock-opts",
                "project": "sklep",
                "text": "Sprawdź kod",
            }),
        )
        .expect("host_chat_start code");
        assert_eq!(code_res["thread"]["notesAccess"], json!(false));
        if let Some(sid) = code_res["sessionId"].as_str() {
            let _ = acp.stop_session_sync(sid);
        }

        // 3. Error rollback in acp_thread_send: when record_turn fails (no AppBackend managed),
        //    the newly spawned ACP session MUST be stopped so zero processes leak.
        let state_path2 = dir.path().join("shell-state-2.json");
        let no_backend_app = tauri::test::mock_app();
        let code_mode2 = CodeModeRuntime::from_persisted(
            Some(state_path2.clone()),
            crate::paths::PersistedCodeModeState {
                code_projects: vec![crate::paths::PersistedCodeProject {
                    id: "sklep".to_owned(),
                    name: "Sklep".to_owned(),
                    root_path: repo_dir.to_string_lossy().into_owned(),
                    added_at: "2026-12-19T00:00:00Z".to_owned(),
                }],
            },
        );
        let acp_rt2 = AcpAgentsRuntime::with_paths(Some(state_path2), None, None);
        acp_rt2
            .manage_custom_agents(
                "add",
                Some("mock-opts-rollback".to_owned()),
                Some("Mock Opts Rollback".to_owned()),
                Some("python3".to_owned()),
                Some(vec![
                    script_path.to_string_lossy().into_owned(),
                    log_path.to_string_lossy().into_owned(),
                ]),
            )
            .expect("register mock-opts-rollback on app2");
        no_backend_app.manage(code_mode2);
        no_backend_app.manage(acp_rt2);

        let err = tauri::async_runtime::block_on(acp_thread_send(
            no_backend_app.handle().clone(),
            None,
            "Prompt wywołujący błąd record_turn".to_owned(),
            Some("sklep".to_owned()),
            Some("build".to_owned()),
            None,
            Some("mock-opts-rollback".to_owned()),
            None,
            Some("local".to_owned()),
            None,
            None,
            None,
            Some(true),
            None,
        ))
        .expect_err("must fail when AppBackend is missing");
        assert!(!err.is_empty());

        let acp2 = no_backend_app.handle().state::<AcpAgentsRuntime>();
        let leaked: Vec<_> = acp2
            .all_sessions_live()
            .into_iter()
            .filter(|s| s.status != "stopped")
            .collect();
        assert!(
            leaked.is_empty(),
            "spawned ACP session leaked after record_turn failure: {leaked:?}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn host_chat_ipc_orchestrates_worktree_page_notes_access_thread_options_delegate_and_wake() {
        let dir = tempfile::tempdir().unwrap();
        let vault_dir = dir.path().join("vault");
        let docs_dir = dir.path().join("docs");
        let repo_dir = dir.path().join("repo-zolty-sklep");
        let state_path = dir.path().join("shell-state.json");
        std::fs::create_dir_all(vault_dir.join("Notatki")).unwrap();
        std::fs::create_dir_all(&docs_dir).unwrap();
        std::fs::create_dir_all(&repo_dir).unwrap();
        std::fs::write(
            vault_dir.join("Notatki/Żółw.md"),
            "# Specyfikacja żółwia\n- Wymóg: ąćęłńóśźż\n",
        )
        .unwrap();

        for args in [
            vec!["init", "-b", "main"],
            vec!["config", "user.email", "test@brulion.local"],
            vec!["config", "user.name", "Test"],
        ] {
            let out = std::process::Command::new("git")
                .args(&args)
                .current_dir(&repo_dir)
                .output()
                .expect("git init");
            assert!(out.status.success());
        }
        std::fs::write(repo_dir.join("lib.rs"), "pub fn zolw() {}\n").unwrap();
        for args in [vec!["add", "lib.rs"], vec!["commit", "-m", "init"]] {
            let out = std::process::Command::new("git")
                .args(&args)
                .current_dir(&repo_dir)
                .output()
                .expect("git commit");
            assert!(out.status.success());
        }

        // Mock ACP agent supporting initialize, session/new (with configOptions),
        // session/set_config_option, and session/prompt.
        let log_a = dir.path().join("ipc-wire-a.jsonl");
        let log_b = dir.path().join("ipc-wire-b.jsonl");
        let script_path = dir.path().join("mock-acp-ipc.py");
        let script = r#"import json, sys

log_path = sys.argv[1]
agent_label = sys.argv[2]
current_mode = "code"

def log(obj):
    with open(log_path, "a", encoding="utf-8") as f:
        f.write(json.dumps(obj, ensure_ascii=False) + "\n")

def send(obj):
    sys.stdout.write(json.dumps(obj, ensure_ascii=False) + "\n")
    sys.stdout.flush()

for raw in sys.stdin:
    line = raw.strip()
    if not line:
        continue
    msg = json.loads(line)
    log(msg)
    method = msg.get("method")
    req_id = msg.get("id")
    params = msg.get("params") or {}
    if method == "initialize":
        send({
            "jsonrpc": "2.0",
            "id": req_id,
            "result": {
                "protocolVersion": 1,
                "agentInfo": {"name": agent_label, "version": "1.0.0"},
                "agentCapabilities": {"loadSession": True},
            },
        })
    elif method == "session/new":
        send({
            "jsonrpc": "2.0",
            "id": req_id,
            "result": {
                "sessionId": f"acp_sess_{agent_label}",
                "configOptions": [
                    {
                        "id": "mode",
                        "name": "Mode",
                        "type": "select",
                        "currentValue": current_mode,
                        "options": [
                            {"value": "code", "name": "Code"},
                            {"value": "plan", "name": "Plan"},
                        ],
                    }
                ],
            },
        })
    elif method == "session/set_config_option":
        current_mode = params.get("value", current_mode)
        send({
            "jsonrpc": "2.0",
            "id": req_id,
            "result": {
                "configOptions": [
                    {
                        "id": "mode",
                        "name": "Mode",
                        "type": "select",
                        "currentValue": current_mode,
                        "options": [
                            {"value": "code", "name": "Code"},
                            {"value": "plan", "name": "Plan"},
                        ],
                    }
                ],
            },
        })
    elif method == "session/prompt":
        text = " ".join(b.get("text", "") for b in params.get("prompt", []))
        send({
            "jsonrpc": "2.0",
            "method": "session/update",
            "params": {
                "sessionId": params.get("sessionId", "s1"),
                "update": {
                    "sessionUpdate": "agent_message_chunk",
                    "content": {"type": "text", "text": f"[{agent_label}:{current_mode}] OK: {text}"},
                },
            },
        })
        send({"jsonrpc": "2.0", "id": req_id, "result": {"stopReason": "end_turn"}})
"#;
        std::fs::write(&script_path, script).unwrap();

        let app = tauri::test::mock_app();
        let backend = AppBackend::with_paths(
            Some(state_path.clone()),
            Some(vault_dir.clone()),
            Some(docs_dir),
        );
        let code_mode = CodeModeRuntime::from_persisted(
            Some(state_path.clone()),
            crate::paths::PersistedCodeModeState {
                code_projects: vec![crate::paths::PersistedCodeProject {
                    id: "zolty-sklep".to_owned(),
                    name: "Żółty Sklep".to_owned(),
                    root_path: repo_dir.to_string_lossy().into_owned(),
                    added_at: "2026-12-19T00:00:00Z".to_owned(),
                }],
            },
        );
        let acp_rt = AcpAgentsRuntime::with_paths(Some(state_path), None, None);
        acp_rt
            .manage_custom_agents(
                "add",
                Some("mock-a".to_owned()),
                Some("Mock A".to_owned()),
                Some("python3".to_owned()),
                Some(vec![
                    script_path.to_string_lossy().into_owned(),
                    log_a.to_string_lossy().into_owned(),
                    "MockA".to_owned(),
                ]),
            )
            .expect("register mock-a");
        acp_rt
            .manage_custom_agents(
                "add",
                Some("mock-b".to_owned()),
                Some("Mock B".to_owned()),
                Some("python3".to_owned()),
                Some(vec![
                    script_path.to_string_lossy().into_owned(),
                    log_b.to_string_lossy().into_owned(),
                    "MockB".to_owned(),
                ]),
            )
            .expect("register mock-b");

        app.manage(Mutex::new(backend));
        app.manage(code_mode);
        app.manage(acp_rt);
        let handle = app.handle().clone();

        // 1. Validation errors: bad envMode, missing parent, missing page.
        let bad_env =
            host_chat_start(&handle, &json!({ "text": "Test", "envMode": "docker" })).unwrap_err();
        assert_eq!(bad_env.0, control_error::BAD_PARAMS);

        let bad_parent = host_chat_start(
            &handle,
            &json!({ "text": "Test", "parent": "AI/thread--nie-ma.md" }),
        )
        .unwrap_err();
        assert_eq!(bad_parent.0, control_error::NOT_FOUND);

        let bad_page = host_chat_start(
            &handle,
            &json!({ "text": "Test", "page": "Notatki/NieMa.md" }),
        )
        .unwrap_err();
        assert_eq!(bad_page.0, control_error::NOT_FOUND);

        // 2. Start a Code project ACP conversation with `envMode: "worktree"`, `notesAccess: false`,
        //    and Polish `page: "Notatki/Żółw.md"`.
        let started = host_chat_start(
            &handle,
            &json!({
                "text": "Sprawdź żółty sklep",
                "partner": "acp:mock-a",
                "project": "Żółty Sklep",
                "envMode": "worktree",
                "notesAccess": false,
                "page": "Notatki/Żółw.md"
            }),
        )
        .expect("host_chat_start worktree");
        let first_sid = started["sessionId"].as_str().expect("sessionId").to_owned();
        let thread_path = started["threadPath"]
            .as_str()
            .expect("threadPath")
            .to_owned();
        let thread_id = started["thread"]["id"]
            .as_str()
            .expect("thread id")
            .to_owned();
        let wt_path = started["worktreePath"]
            .as_str()
            .expect("worktreePath")
            .to_owned();
        let wt_branch = started["branch"].as_str().expect("branch").to_owned();
        assert_eq!(started["envMode"], "worktree");
        assert_eq!(started["notesAccess"], false);
        assert_eq!(started["page"], "Notatki/Żółw.md");
        assert!(
            Path::new(&wt_path).is_dir(),
            "worktree should exist at {wt_path}"
        );

        wait_for("first worktree turn completes", || {
            let acp = handle.state::<AcpAgentsRuntime>();
            let poll = acp.session_poll_by_id(&first_sid)?;
            if poll.status != "ready" {
                return None;
            }
            let _ = mirror_acp_session(&handle, &first_sid);
            let saved = load_saved_threads(&handle)
                .into_iter()
                .find(|t| t.id == thread_id)?;
            (saved.messages.len() >= 2).then_some(())
        });

        // Verify the attached Polish page context reached mock-a's first prompt.
        let wire_a = std::fs::read_to_string(&log_a).unwrap_or_default();
        assert!(
            wire_a.contains("Specyfikacja żółwia") && wire_a.contains("ąćęłńóśźż"),
            "expected attached Polish page context in ACP wire log: {wire_a}"
        );

        // 3. `host_chat_option` MUST accept `AI/thread--*.md` (linked to live ACP session)
        //    for an ACP config option (`mode` -> `plan`).
        let opt_res = host_chat_option(
            &handle,
            &json!({
                "path": thread_path,
                "option": "mode",
                "value": "plan"
            }),
        )
        .expect("chatOption on AI/thread--*.md");
        assert_eq!(opt_res["path"], thread_path);
        assert_eq!(opt_res["option"], "mode");
        assert_eq!(opt_res["value"], "plan");

        // 4. `host_chat_option` with `option: "notesAccess", value: "true"` restarts the idle
        //    ACP session cleanly with handoff context!
        let notes_res = host_chat_option(
            &handle,
            &json!({
                "path": thread_path,
                "option": "notesAccess",
                "value": "true"
            }),
        )
        .expect("chatOption notesAccess=true");
        assert_eq!(notes_res["ok"], true);
        assert_eq!(notes_res["notesAccess"], true);
        assert_eq!(notes_res["restarted"], true);
        let restarted_sid = notes_res["sessionId"]
            .as_str()
            .expect("restarted sessionId")
            .to_owned();
        assert_ne!(restarted_sid, first_sid);

        wait_for("restarted parent ACP session ready", || {
            let acp = handle.state::<AcpAgentsRuntime>();
            let poll = acp.session_poll_by_id(&restarted_sid)?;
            (poll.status == "ready").then_some(())
        });

        // 5. Delegate via `host_chat_start` with `parent` (using `AI/thread--*.md`),
        //    `partner: "acp:mock-b"`, `envMode: "same"`, and `wake: true`.
        let child = host_chat_start(
            &handle,
            &json!({
                "text": "Napisz testy dla żółtego sklepu",
                "parent": thread_path,
                "partner": "acp:mock-b",
                "envMode": "same",
                "wake": true
            }),
        )
        .expect("host_chat_start delegated child");
        let child_sid = child["sessionId"]
            .as_str()
            .expect("child sessionId")
            .to_owned();
        let child_path = child["path"].as_str().expect("child path").to_owned();
        let child_tid = child["thread"]["id"]
            .as_str()
            .expect("child thread id")
            .to_owned();
        assert_eq!(child["parentThreadId"], thread_id);
        assert_eq!(child["parent"], thread_path);
        assert_eq!(child["notesAccess"], true);
        assert_eq!(child["workingDir"], wt_path);

        // 6. `host_chat_list` with `parent` returns ONLY the delegated child (both when queried
        //    by `AI/thread--*.md` and by `AI/acp--*.md`).
        for parent_ref in [
            thread_path.as_str(),
            acp_session_path(&restarted_sid).as_str(),
        ] {
            let listed = host_chat_list(&handle, &json!({ "parent": parent_ref }))
                .expect("host_chat_list parent filter");
            let convs = listed["conversations"].as_array().expect("conversations");
            assert_eq!(convs.len(), 1, "parent_ref={parent_ref}: {convs:?}");
            assert_eq!(convs[0]["path"], child_path);
            assert_eq!(convs[0]["parent"], thread_path);
            assert_eq!(convs[0]["parentThreadId"], thread_id);
            assert_eq!(convs[0]["notesAccess"], true);
            assert_eq!(listed["total"], 1);
            let threads_arr = listed["threads"].as_array().expect("threads");
            assert_eq!(threads_arr.len(), 1);
            assert_eq!(threads_arr[0]["id"], child_tid);
        }

        // 7. Once mock-b completes its turn, `wake: true` automatically wakes the parent
        //    restarted ACP session (`restarted_sid`) with a summary referencing `child_path`!
        wait_for("child completes and wakes parent ACP session", || {
            let acp = handle.state::<AcpAgentsRuntime>();
            let child_poll = acp.session_poll_by_id(&child_sid)?;
            if child_poll.status != "ready" {
                return None;
            }
            let _ = mirror_acp_session(&handle, &child_sid);
            let parent_live = acp.session_live_by_id(&restarted_sid)?;
            parent_live
                .messages
                .iter()
                .any(|m| m.role == "user" && m.text.contains(&child_path))
                .then_some(())
        });

        // Clean up live ACP sessions and created git worktree cleanly.
        let acp = handle.state::<AcpAgentsRuntime>();
        let _ = acp.stop_session_sync(&child_sid);
        let _ = acp.stop_session_sync(&restarted_sid);
        let _ = std::process::Command::new("git")
            .args(["worktree", "remove", "--force", &wt_path])
            .current_dir(&repo_dir)
            .output();
        let _ = std::process::Command::new("git")
            .args(["branch", "-D", &wt_branch])
            .current_dir(&repo_dir)
            .output();
    }

    #[test]
    fn host_chat_send_resumes_stopped_acp_thread_with_merged_history_and_stable_path() {
        let dir = tempfile::tempdir().unwrap();
        let vault_dir = dir.path().join("vault");
        let docs_dir = dir.path().join("docs");
        let repo_dir = dir.path().join("repo-resume");
        let state_path = dir.path().join("state.json");
        std::fs::create_dir_all(&vault_dir).unwrap();
        std::fs::create_dir_all(&docs_dir).unwrap();
        std::fs::create_dir_all(&repo_dir).unwrap();

        let script_path = dir.path().join("mock_resume_acp.py");
        let log_path = dir.path().join("mock_resume_wire.jsonl");
        let script = r#"import json, sys
log_path = sys.argv[1]
def log(ev):
    with open(log_path, "a", encoding="utf-8") as f:
        f.write(json.dumps(ev, ensure_ascii=False) + "\n")
def send(msg):
    sys.stdout.write(json.dumps(msg, ensure_ascii=False) + "\n")
    sys.stdout.flush()
for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    req = json.loads(line)
    log(req)
    req_id = req.get("id")
    method = req.get("method", "")
    params = req.get("params") or {}
    if method == "initialize":
        send({
            "jsonrpc": "2.0",
            "id": req_id,
            "result": {
                "protocolVersion": 1,
                "agentInfo": {"name": "MockResume", "version": "1.0"},
                "agentCapabilities": {"loadSession": True},
            },
        })
    elif method in ("session/new", "session/load", "session/resume"):
        sid = params.get("sessionId") or "acp-resume-sid-1"
        send({"jsonrpc": "2.0", "id": req_id, "result": {"sessionId": sid}})
    elif method == "session/prompt":
        text = " ".join(b.get("text", "") for b in params.get("prompt", []))
        send({
            "jsonrpc": "2.0",
            "method": "session/update",
            "params": {
                "sessionId": params.get("sessionId", "acp-resume-sid-1"),
                "update": {
                    "sessionUpdate": "agent_message_chunk",
                    "content": {"type": "text", "text": f"[MockResume] Odpowiedź: {text}"},
                },
            },
        })
        send({"jsonrpc": "2.0", "id": req_id, "result": {"stopReason": "end_turn"}})
"#;
        std::fs::write(&script_path, script).unwrap();

        let app = tauri::test::mock_app();
        let backend = AppBackend::with_paths(
            Some(state_path.clone()),
            Some(vault_dir.clone()),
            Some(docs_dir),
        );
        let code_mode = CodeModeRuntime::from_persisted(
            Some(state_path.clone()),
            crate::paths::PersistedCodeModeState {
                code_projects: vec![crate::paths::PersistedCodeProject {
                    id: "projekt-zolw".to_owned(),
                    name: "Projekt Żółw".to_owned(),
                    root_path: repo_dir.to_string_lossy().into_owned(),
                    added_at: "2026-12-20T00:00:00Z".to_owned(),
                }],
            },
        );
        let acp_rt = AcpAgentsRuntime::with_paths(Some(state_path), None, None);
        acp_rt
            .manage_custom_agents(
                "add",
                Some("mock-resume".to_owned()),
                Some("MockResume".to_owned()),
                Some("python3".to_owned()),
                Some(vec![
                    script_path.to_string_lossy().into_owned(),
                    log_path.to_string_lossy().into_owned(),
                ]),
            )
            .expect("register mock-resume");
        app.manage(Mutex::new(backend));
        app.manage(code_mode);
        app.manage(acp_rt);
        let handle = app.handle().clone();

        // 1. Start ACP conversation; verify canonical AI/thread-- path (not AI/acp--).
        let started = host_chat_start(
            &handle,
            &json!({
                "text": "Pierwsza tura: sprawdź żółwia",
                "partner": "acp:mock-resume",
                "project": "Projekt Żółw",
                "notesAccess": false
            }),
        )
        .expect("host_chat_start");
        let first_sid = started["sessionId"].as_str().unwrap().to_owned();
        let thread_id = started["thread"]["id"].as_str().unwrap().to_owned();
        let canonical = saved_thread_path(&thread_id);
        assert_eq!(started["path"], canonical);
        assert_eq!(started["threadPath"], canonical);

        wait_for("turn 1 mirrored into saved thread", || {
            let acp = handle.state::<AcpAgentsRuntime>();
            let poll = acp.session_poll_by_id(&first_sid)?;
            if poll.status != "ready" {
                return None;
            }
            let _ = mirror_acp_session(&handle, &first_sid);
            let saved = load_saved_threads(&handle)
                .into_iter()
                .find(|t| t.id == thread_id)?;
            (saved.messages.len() >= 2).then_some(())
        });

        // Watching canonical path while ACP session is live returns live detail with canonical path.
        let live_while_running = host_chat_live(&handle, Some(&canonical));
        assert_eq!(live_while_running["chats"][0]["path"], canonical);
        assert_eq!(live_while_running["detail"]["path"], canonical);

        // 2. Stop live ACP session and clear its link (simulating desktop restart).
        {
            let acp = handle.state::<AcpAgentsRuntime>();
            let _ = acp.stop_session_sync(&first_sid);
        }
        unregister_acp_thread_link(&handle, &first_sid);

        // Saved thread keeps the EXACT same canonical path and preserves partner metadata!
        let live_after_stop = host_chat_live(&handle, Some(&canonical));
        let stopped_entry = live_after_stop["chats"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["path"] == canonical)
            .expect("saved thread listed under canonical path after stop");
        assert_eq!(stopped_entry["partner"], "acp:mock-resume");

        // 3. `host_chat_send` on the stopped ACP thread MUST resume/restart via ACP (NOT built-in AI/stub)!
        let resumed = host_chat_send(
            &handle,
            &json!({
                "path": canonical,
                "text": "Druga tura: zażółć gęślą jaźń"
            }),
        )
        .expect("host_chat_send resumes stopped ACP thread");
        assert_eq!(resumed["path"], canonical);
        let second_sid = resumed["sessionId"]
            .as_str()
            .expect("host_chat_send must spawn/resume ACP session")
            .to_owned();
        assert_ne!(second_sid, first_sid);

        wait_for("turn 2 completes on resumed ACP session", || {
            let acp = handle.state::<AcpAgentsRuntime>();
            let poll = acp.session_poll_by_id(&second_sid)?;
            if poll.status != "ready" {
                return None;
            }
            let _ = mirror_acp_session(&handle, &second_sid);
            let saved = load_saved_threads(&handle)
                .into_iter()
                .find(|t| t.id == thread_id)?;
            (saved.messages.len() >= 4).then_some(())
        });

        // 4. `host_chat_read` via BOTH canonical `AI/thread--` AND live `AI/acp--` returns
        //    FULL merged history (turn 1 + turn 2, 4 messages, no lost turns, canonical path).
        for query_path in [canonical.as_str(), acp_session_path(&second_sid).as_str()] {
            let read = host_chat_read(&handle, &json!({ "path": query_path }))
                .expect("host_chat_read merged history");
            assert_eq!(read["path"], canonical);
            let text = read["text"].as_str().unwrap();
            assert!(
                text.contains("Pierwsza tura: sprawdź żółwia")
                    && text.contains("Druga tura: zażółć gęślą jaźń")
                    && text.contains("[MockResume] Odpowiedź:"),
                "expected full merged history for {query_path}, got:\n{text}"
            );
            let msgs = read["messages"].as_array().unwrap();
            assert_eq!(msgs.len(), 4, "expected 4 merged messages: {msgs:?}");
        }

        // 5. `host_chat_rename` updates the title shown in `host_chat_live` without changing path.
        let renamed = host_chat_rename(
            &handle,
            &json!({ "path": canonical, "title": "Żółty tytuł wątku" }),
        )
        .expect("host_chat_rename");
        assert_eq!(renamed["path"], canonical);
        assert_eq!(renamed["title"], "Żółty tytuł wątku");
        let live_renamed = host_chat_live(&handle, None);
        let entry = live_renamed["chats"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["path"] == canonical)
            .expect("renamed thread present");
        assert_eq!(entry["name"], "Żółty tytuł wątku");

        // 6. `host_chat_delete` stops the live ACP session AND removes the thread.
        let deleted =
            host_chat_delete(&handle, &json!({ "path": canonical })).expect("host_chat_delete");
        assert_eq!(deleted["deleted"], true);
        assert_eq!(deleted["path"], canonical);
        {
            let acp = handle.state::<AcpAgentsRuntime>();
            let snap = acp.session_live_by_id(&second_sid);
            assert!(
                snap.is_none() || snap.as_ref().is_some_and(|s| s.status == "stopped"),
                "live ACP session must be stopped when thread is deleted: {snap:?}"
            );
        }
        assert!(
            load_saved_threads(&handle)
                .iter()
                .all(|t| t.id != thread_id),
            "deleted thread must be gone from saved threads"
        );
    }

    /// An app with one project and an agent that writes half an answer to "DŁUGO …" and then waits:
    /// for `session/cancel`, for the file `end` (it writes the rest) or for `die` (it is gone).
    /// Any other message is answered at once. Another agent, "drugi", is the same.
    struct HalfAnswerStage {
        dir: tempfile::TempDir,
        handle: AppHandle<tauri::test::MockRuntime>,
        thread_id: String,
        session_id: String,
        _app: tauri::App<tauri::test::MockRuntime>,
    }

    const HALF_ANSWER_AGENT: &str = r#"import json, os, sys, threading, time
folder = sys.argv[1]
lock = threading.Lock()
def send(msg):
    with lock:
        sys.stdout.write(json.dumps({"jsonrpc": "2.0", **msg}, ensure_ascii=False) + "\n")
        sys.stdout.flush()
def say(sid, text):
    send({"method": "session/update", "params": {"sessionId": sid, "update": {
        "sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": text}}}})
cancelled = threading.Event()
def half(req_id, sid):
    say(sid, "Połowa")
    while not cancelled.is_set():
        if os.path.exists(os.path.join(folder, "die")):
            os._exit(1)
        if os.path.exists(os.path.join(folder, "fail")):
            send({"id": req_id, "error": {"code": -32603, "message": "Limit"}})
            return
        if os.path.exists(os.path.join(folder, "end")):
            say(sid, " i reszta.")
            send({"id": req_id, "result": {"stopReason": "end_turn"}})
            return
        time.sleep(0.01)
    send({"id": req_id, "result": {"stopReason": "cancelled"}})
for line in sys.stdin:
    req = json.loads(line)
    req_id, method, params = req.get("id"), req.get("method", ""), req.get("params") or {}
    if method == "initialize":
        send({"id": req_id, "result": {"protocolVersion": 1,
            "agentInfo": {"name": "Pół", "version": "1.0"}, "agentCapabilities": {}}})
    elif method == "session/new" and os.path.exists(os.path.join(folder, "signed-out")):
        time.sleep(4.5)
        send({"id": req_id, "error": {"code": -32000, "message": "Authentication required"}})
    elif method == "session/new":
        send({"id": req_id, "result": {"sessionId": "pol-1"}})
    elif method == "session/cancel":
        cancelled.set()
    elif method == "session/prompt":
        text = params["prompt"][-1]["text"]
        cancelled.clear()
        if text.startswith("DŁUGO"):
            threading.Thread(target=half, args=(req_id, "pol-1"), daemon=True).start()
        else:
            say("pol-1", "Odpowiedź: " + text)
            send({"id": req_id, "result": {"stopReason": "end_turn"}})
"#;

    impl HalfAnswerStage {
        /// The app with its thread, half an answer written in it.
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let folder = |name: &str| {
                let path = dir.path().join(name);
                std::fs::create_dir_all(&path).unwrap();
                path
            };
            let (vault, docs, repo) = (folder("notatnik"), folder("docs"), folder("sklep"));
            folder("inny");
            let state_path = dir.path().join("state.json");
            let script = dir.path().join("agent.py");
            std::fs::write(&script, HALF_ANSWER_AGENT).unwrap();

            let app = tauri::test::mock_app();
            let acp = AcpAgentsRuntime::with_paths(Some(state_path.clone()), None, None);
            for (id, name) in [("pol", "Pół"), ("drugi", "Drugi")] {
                acp.manage_custom_agents(
                    "add",
                    Some(id.to_owned()),
                    Some(name.to_owned()),
                    Some("python3".to_owned()),
                    Some(vec![
                        script.to_string_lossy().into_owned(),
                        dir.path().to_string_lossy().into_owned(),
                    ]),
                )
                .expect("register the agent");
            }
            app.manage(Mutex::new(AppBackend::with_paths(
                Some(state_path.clone()),
                Some(vault),
                Some(docs),
            )));
            app.manage(CodeModeRuntime::from_persisted(
                Some(state_path),
                crate::paths::PersistedCodeModeState {
                    code_projects: vec![crate::paths::PersistedCodeProject {
                        id: "sklep".to_owned(),
                        name: "Sklep".to_owned(),
                        root_path: repo.to_string_lossy().into_owned(),
                        added_at: "2026-12-24T00:00:00Z".to_owned(),
                    }],
                },
            ));
            app.manage(acp);
            let handle = app.handle().clone();
            let started = host_chat_start(
                &handle,
                &json!({ "text": "DŁUGO żółw", "partner": "acp:pol", "project": "Sklep" }),
            )
            .expect("host_chat_start");
            let stage = Self {
                dir,
                handle,
                thread_id: started["thread"]["id"].as_str().unwrap().to_owned(),
                session_id: started["sessionId"].as_str().unwrap().to_owned(),
                _app: app,
            };
            wait_for("half an answer", || {
                let session = stage.acp().session_live_by_id(&stage.session_id)?;
                (session.messages.last()?.text == "Połowa").then_some(())
            });
            stage
        }

        fn acp(&self) -> tauri::State<'_, AcpAgentsRuntime> {
            self.handle.state::<AcpAgentsRuntime>()
        }

        fn rpc(&self, method: &str, params: Value) {
            dispatch_backend_json(&self.handle, method, params).expect(method);
        }

        fn open(&self, notebook: &str) {
            let path = self.dir.path().join(notebook);
            self.rpc("vault.open", json!({ "path": path.to_string_lossy() }));
        }

        fn tell_agent(&self, file: &str) {
            std::fs::write(self.dir.path().join(file), "").unwrap();
        }

        /// A message sent while the agent still answers: it waits for the end of the answer.
        fn queue(&self, message: &str) {
            self.acp()
                .session_send_with_mode(&self.session_id, message.to_owned(), "queue")
                .unwrap();
        }

        fn session_is_ready(&self) {
            wait_for("the turn's end", || {
                let session = self.acp().session_live_by_id(&self.session_id)?;
                (session.status == "ready").then_some(())
            });
        }

        /// Waits until the follower of the session has written these messages, and no other, into
        /// the thread.
        fn thread_becomes(&self, expected: &[&str]) {
            let mut seen = Vec::new();
            let end = Instant::now() + Duration::from_secs(10);
            while seen != expected && Instant::now() < end {
                std::thread::sleep(Duration::from_millis(20));
                seen = self.thread_texts();
            }
            assert_eq!(seen, expected);
        }

        fn thread_texts(&self) -> Vec<String> {
            load_saved_threads(&self.handle)
                .into_iter()
                .find(|t| t.id == self.thread_id)
                .map(|t| t.messages.into_iter().map(|m| m.text).collect())
                .unwrap_or_default()
        }
    }

    #[test]
    fn a_stopped_answer_and_what_is_said_after_it_are_kept_in_the_thread() {
        let stage = HalfAnswerStage::new();
        stage.acp().session_cancel(&stage.session_id).unwrap();
        stage.thread_becomes(&["DŁUGO żółw", "Połowa"]);
        stage
            .acp()
            .session_send_with_mode(&stage.session_id, "Dalej — zażółć".to_owned(), "")
            .unwrap();
        stage.thread_becomes(&[
            "DŁUGO żółw",
            "Połowa",
            "Dalej — zażółć",
            "Odpowiedź: Dalej — zażółć",
        ]);
        let live = stage.acp().session_live_by_id(&stage.session_id).unwrap();
        assert!(
            live.messages
                .iter()
                .all(|m| m.status.as_deref() != Some("streaming")),
            "no answer is being written any more: {:?}",
            live.messages
        );
    }

    #[test]
    fn an_answer_stopped_by_the_message_sent_at_once_is_kept_in_the_thread() {
        let stage = HalfAnswerStage::new();
        stage
            .acp()
            .session_send_with_mode(&stage.session_id, "Inaczej — gęślą".to_owned(), "steer")
            .unwrap();
        stage.thread_becomes(&[
            "DŁUGO żółw",
            "Połowa",
            "Inaczej — gęślą",
            "Odpowiedź: Inaczej — gęślą",
        ]);
    }

    #[test]
    fn an_answer_stopped_together_with_its_agent_is_kept_with_the_message_waiting_for_its_end() {
        let stage = HalfAnswerStage::new();
        stage.queue("Czekam — jaźń");
        tauri::async_runtime::block_on(crate::acp_agents::acp_session_stop(
            stage.handle.clone(),
            stage.session_id.clone(),
        ))
        .unwrap();
        assert_eq!(
            stage.thread_texts(),
            ["DŁUGO żółw", "Połowa", "Czekam — jaźń"]
        );
    }

    #[test]
    fn a_message_held_after_a_stop_is_kept_when_the_agent_gets_the_notes() {
        let stage = HalfAnswerStage::new();
        stage.queue("Czekam — jaźń");
        stage.acp().session_cancel(&stage.session_id).unwrap();
        let switched =
            acp_thread_set_notes_access_blocking(&stage.handle, &stage.thread_id, true).unwrap();
        assert!(switched.restarted, "the agent starts anew: {switched:?}");
        assert_eq!(
            stage.thread_texts(),
            ["DŁUGO żółw", "Połowa", "Czekam — jaźń"]
        );
    }

    #[test]
    fn a_message_held_after_a_stop_is_kept_when_another_agent_takes_the_thread_over() {
        let stage = HalfAnswerStage::new();
        stage.queue("Czekam — jaźń");
        stage.acp().session_cancel(&stage.session_id).unwrap();
        let sent = acp_thread_send_blocking(
            &stage.handle,
            Some(&stage.thread_id),
            "Przejmij — gęślą",
            Some("Sklep"),
            Some("build"),
            None,
            Some("drugi"),
            None,
            None,
            None,
            None,
            None,
            Some(true),
            None,
            Vec::new(),
            None,
            false,
        )
        .unwrap();
        assert_eq!(sent.agent_id.as_deref(), Some("drugi"));
        stage.thread_becomes(&[
            "DŁUGO żółw",
            "Połowa",
            "Czekam — jaźń",
            "Przejmij — gęślą",
            "Odpowiedź: Przejmij — gęślą",
        ]);
    }

    #[test]
    fn an_agent_gone_in_the_middle_leaves_its_words_the_waiting_message_and_the_reason() {
        let stage = HalfAnswerStage::new();
        stage.queue("Czekam — jaźń");
        stage.tell_agent("die");
        let texts = wait_for("the agent's end in the thread", || {
            let texts = stage.thread_texts();
            (texts.len() > 3).then_some(texts)
        });
        assert_eq!(texts[..3], ["DŁUGO żółw", "Połowa", "Czekam — jaźń"]);
        // (Other tests change the process's language: only the reason itself is the same in all.)
        assert!(
            texts[3].ends_with(": ACP agent closed its standard output"),
            "{texts:?}"
        );
        assert_eq!(texts.len(), 4, "{texts:?}");
    }

    #[test]
    fn a_failed_answer_is_told_in_the_interface_language() {
        let _isolated = brulion_tr::isolate_thread();
        for (language, text) in [
            ("en", "AI provider error: brak sieci"),
            ("pl", "Błąd dostawcy AI: brak sieci"),
            ("de", "KI-Anbieterfehler: brak sieci"),
        ] {
            brulion_tr::set_translator(brulion_tr::catalog_translator(language));
            assert_eq!(failed_ai_reply_text("brak sieci"), text);
        }
    }

    #[test]
    fn an_answer_cut_by_the_end_of_the_app_is_kept_with_the_message_waiting_for_its_end() {
        let stage = HalfAnswerStage::new();
        stage.queue("Czekam — jaźń");
        stage.handle.manage(RemoteTerminalRuntime::new());
        crate::cleanup_on_exit(&stage.handle);
        assert_eq!(
            stage.thread_texts(),
            ["DŁUGO żółw", "Połowa", "Czekam — jaźń"]
        );
    }

    /// The agent is gone while another notebook is open: the thread is told once its own is.
    #[test]
    fn what_waited_for_an_agent_that_ended_waits_for_its_notebook() {
        let stage = HalfAnswerStage::new();
        stage.queue("Czekam — jaźń");
        stage.open("inny");
        stage.tell_agent("die");
        wait_for("the session's end", || {
            stage
                .acp()
                .session_poll_by_id(&stage.session_id)
                .is_none()
                .then_some(())
        });
        assert!(load_saved_threads(&stage.handle).is_empty());
        stage.open("notatnik");
        stage.thread_becomes(&[
            "DŁUGO żółw",
            "Połowa",
            "Czekam — jaźń",
            "Błąd dostawcy AI: ACP agent closed its standard output",
        ]);
    }

    /// An agent that starts slowly and then asks for a sign-in: once the user has signed in, it is
    /// written to again in the same thread.
    #[test]
    fn an_agent_that_wanted_a_sign_in_takes_the_next_message() {
        let stage = HalfAnswerStage::new();
        stage.tell_agent("signed-out");
        let started = host_chat_start(
            &stage.handle,
            &json!({ "text": "Dzień dobry", "partner": "acp:drugi", "project": "Sklep" }),
        )
        .expect("host_chat_start");
        let session_id = started["sessionId"].as_str().unwrap().to_owned();
        wait_for("the wish for a sign-in", || {
            let session = stage.acp().session_live_by_id(&session_id)?;
            (session.status == "error").then_some(())
        });
        std::fs::remove_file(stage.dir.path().join("signed-out")).unwrap();
        host_chat_send(
            &stage.handle,
            &json!({ "path": started["path"], "text": "Już — żółw" }),
        )
        .expect("the next message is taken");
        wait_for("its answer", || {
            let session = stage.acp().session_live_by_id(&session_id)?;
            (session.messages.last()?.text == "Odpowiedź: Już — żółw").then_some(())
        });
    }

    /// What waited behind the message that met the wish for a sign-in does not go by itself later.
    #[test]
    fn a_line_behind_a_wish_for_a_sign_in_is_held() {
        let stage = HalfAnswerStage::new();
        stage.tell_agent("signed-out");
        let started = host_chat_start(
            &stage.handle,
            &json!({ "text": "Pierwsza", "partner": "acp:drugi", "project": "Sklep" }),
        )
        .expect("host_chat_start");
        let session_id = started["sessionId"].as_str().unwrap().to_owned();
        stage
            .acp()
            .session_send_with_mode(&session_id, "Druga — żółw".to_owned(), "queue")
            .unwrap();
        wait_for("the wish for a sign-in", || {
            let session = stage.acp().session_live_by_id(&session_id)?;
            (session.status == "error").then_some(())
        });
        let poll = stage.acp().session_poll_by_id(&session_id).unwrap();
        assert_eq!(poll.queued_prompts, ["Druga — żółw"]);
        assert!(poll.queue_held);
    }

    #[test]
    fn a_message_after_a_turn_that_failed_unseen_keeps_the_reason() {
        let stage = HalfAnswerStage::new();
        let path = saved_thread_path(&stage.thread_id);
        stage.open("inny");
        stage.tell_agent("fail");
        wait_for("the turn's end", || {
            let session = stage.acp().session_live_by_id(&stage.session_id)?;
            (session.status == "error").then_some(())
        });
        host_chat_send(&stage.handle, &json!({ "path": path, "text": "Dalej" })).unwrap();
        wait_for("its answer", || {
            let session = stage.acp().session_live_by_id(&stage.session_id)?;
            (session.messages.last()?.text == "Odpowiedź: Dalej").then_some(())
        });
        stage.open("notatnik");
        stage.thread_becomes(&[
            "DŁUGO żółw",
            "Połowa",
            "Błąd dostawcy AI: Limit",
            "Dalej",
            "Odpowiedź: Dalej",
        ]);
    }

    /// The turn failed unseen, and the next one wipes its reason in the session.
    #[test]
    fn a_line_let_go_from_another_notebook_keeps_the_reason_for_its_own() {
        let stage = HalfAnswerStage::new();
        stage.queue("Czekam — jaźń");
        stage.open("inny");
        stage.tell_agent("fail");
        wait_for("the turn's end", || {
            let session = stage.acp().session_live_by_id(&stage.session_id)?;
            (session.status == "error").then_some(())
        });
        assert!(resume_acp_queue(&stage.handle, &stage.session_id).unwrap());
        wait_for("the answer to what waited", || {
            let session = stage.acp().session_live_by_id(&stage.session_id)?;
            (session.messages.last()?.text == "Odpowiedź: Czekam — jaźń").then_some(())
        });
        stage.open("notatnik");
        stage.thread_becomes(&[
            "DŁUGO żółw",
            "Połowa",
            "Błąd dostawcy AI: Limit",
            "Czekam — jaźń",
            "Odpowiedź: Czekam — jaźń",
        ]);
    }

    /// What is written for a thread goes into its own notebook, and makes none anew.
    #[test]
    fn a_turn_is_recorded_in_the_notebook_of_its_thread_alone() {
        let stage = HalfAnswerStage::new();
        let vault = read_active_vault_path_from_backend(&stage.handle);
        let record = |thread_id: &str| {
            let params = json!({ "threadId": thread_id, "userMessage": "Zażółć" });
            record_turn_in(&stage.handle, vault.as_deref(), params)
        };
        assert!(matches!(record(&stage.thread_id), Recorded::Written(_)));
        assert!(matches!(record("usunięty"), Recorded::Gone));
        assert_eq!(load_saved_threads(&stage.handle).len(), 1);
        stage.open("inny");
        assert!(matches!(record(&stage.thread_id), Recorded::NotNow));
        assert!(load_saved_threads(&stage.handle).is_empty());
        stage.open("notatnik");
        stage.rpc("lock.configure", json!({ "newPassphrase": "4829" }));
        stage.rpc("lock.lock", json!({}));
        assert!(matches!(record(&stage.thread_id), Recorded::NotNow));
    }

    /// A turn failed: its session stays, with what waits for it, and is followed again.
    #[test]
    fn a_line_let_go_after_a_failed_turn_is_answered_in_its_thread() {
        let stage = HalfAnswerStage::new();
        stage.queue("Czekam — jaźń");
        stage.tell_agent("fail");
        let failed = "Błąd dostawcy AI: Limit";
        stage.thread_becomes(&["DŁUGO żółw", "Połowa", failed]);
        tauri::async_runtime::block_on(crate::acp_agents::acp_discover_agents(
            stage.handle.clone(),
        ))
        .unwrap();
        // (Its follower has let go of it by then.)
        std::thread::sleep(ACP_THREAD_MIRROR_POLL * 3);
        tauri::async_runtime::block_on(crate::acp_agents::acp_session_resume_queue(
            stage.handle.clone(),
            stage.session_id.clone(),
        ))
        .unwrap();
        stage.thread_becomes(&[
            "DŁUGO żółw",
            "Połowa",
            failed,
            "Czekam — jaźń",
            "Odpowiedź: Czekam — jaźń",
        ]);
    }

    #[test]
    fn an_answer_ended_while_another_notebook_is_open_waits_for_its_own() {
        let stage = HalfAnswerStage::new();
        stage.open("inny");
        stage.tell_agent("end");
        stage.session_is_ready();
        // (The follower looks at the session several times meanwhile.)
        std::thread::sleep(ACP_THREAD_MIRROR_POLL * 3);
        assert!(
            load_saved_threads(&stage.handle).is_empty(),
            "nothing of the thread is written into the other notebook"
        );
        stage.open("notatnik");
        stage.thread_becomes(&["DŁUGO żółw", "Połowa i reszta."]);
    }

    #[test]
    fn a_thread_of_another_notebook_does_not_take_over_the_session_of_the_same_project() {
        let stage = HalfAnswerStage::new();
        let session_for = |thread_id: &str| {
            resolve_live_acp_session_for_thread(
                &stage.handle,
                Some(thread_id),
                Some("Sklep"),
                Some("build"),
                Some("Pół"),
            )
        };
        assert_eq!(session_for("nowy-wątek"), None, "it is the first thread's");
        stage.open("inny");
        assert_eq!(session_for("nowy-wątek"), None, "it still is");
        stage.open("notatnik");
        assert_eq!(
            session_for(&stage.thread_id).map(|s| s.session_id),
            Some(stage.session_id.clone())
        );
    }

    #[test]
    fn p3_fault3_acp_thread_send_during_busy_turn_joins_queue_instead_of_refusing() {
        let stage = HalfAnswerStage::new();
        stage.queue("Czekam — jaźń");
        let res = acp_thread_send_blocking(
            &stage.handle,
            Some(&stage.thread_id),
            "Trzecia — ąćęłńóśźż",
            Some("Sklep"),
            Some("build"),
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            Some(true),
            None,
            Vec::new(),
            None,
            false,
        )
        .expect("default UI send during turn-end race must join the queue instead of refusing");
        assert!(res.routed);
        assert!(res.queued);
        assert_eq!(
            res.queued_prompts,
            vec!["Czekam — jaźń".to_owned(), "Trzecia — ąćęłńóśźż".to_owned()]
        );
        stage.tell_agent("end");
        stage.thread_becomes(&[
            "DŁUGO żółw",
            "Połowa i reszta.",
            "Czekam — jaźń",
            "Odpowiedź: Czekam — jaźń",
            "Trzecia — ąćęłńóśźż",
            "Odpowiedź: Trzecia — ąćęłńóśźż",
        ]);
    }

    #[test]
    fn an_answer_ended_while_the_app_is_locked_waits_for_the_unlock() {
        let stage = HalfAnswerStage::new();
        stage.rpc("lock.configure", json!({ "newPassphrase": "4829" }));
        stage.rpc("lock.lock", json!({}));
        stage.tell_agent("end");
        stage.session_is_ready();
        std::thread::sleep(ACP_THREAD_MIRROR_POLL * 3);
        stage.rpc("lock.unlock", json!({ "passphrase": "4829" }));
        stage.thread_becomes(&["DŁUGO żółw", "Połowa i reszta."]);
    }

    #[test]
    fn diacritic_thread_id_watch_lookup_and_delete_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let vault_dir = dir.path().join("vault");
        let docs_dir = dir.path().join("docs");
        let state_path = dir.path().join("state.json");
        std::fs::create_dir_all(&vault_dir).unwrap();
        std::fs::create_dir_all(&docs_dir).unwrap();

        let app = tauri::test::mock_app();
        let backend =
            AppBackend::with_paths(Some(state_path.clone()), Some(vault_dir), Some(docs_dir));
        app.manage(Mutex::new(backend));
        let handle = app.handle().clone();

        let raw_id = "wątek-żółw-ąćęłńóśźż";
        let _ = record_turn(
            &handle,
            json!({
                "threadId": raw_id,
                "title": "Plan żółwia",
                "userMessage": "Cześć żółwiu!",
                "assistantMessage": "Gotowe ąćęłńóśźż.",
                "acpAgentId": "claude",
                "worktreePath": "/tmp/wt-żółw",
                "branch": "brulion/zolw"
            }),
        )
        .expect("record diacritic thread");

        let path = saved_thread_path(raw_id);
        let live = host_chat_live(&handle, Some(&path));
        let chat = live["chats"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["path"] == path)
            .expect("diacritic thread listed");
        assert_eq!(chat["partner"], "acp:claude");
        assert_eq!(chat["worktree"], "/tmp/wt-żółw");
        assert_eq!(
            live["detail"]["path"], path,
            "watch_target must match diacritic thread id via sanitized path"
        );

        let read = host_chat_read(&handle, &json!({ "path": path })).expect("host_chat_read");
        assert_eq!(read["path"], path);
        let md = read["text"].as_str().unwrap();
        assert!(md.contains("partner: acp:claude"));
        assert!(md.contains("worktree: \"/tmp/wt-żółw\""));
        assert!(md.contains("Cześć żółwiu!"));

        let renamed = host_chat_rename(
            &handle,
            &json!({ "path": path, "title": "Nowa nazwa żółwia" }),
        )
        .expect("rename diacritic thread");
        assert_eq!(renamed["title"], "Nowa nazwa żółwia");

        let deleted =
            host_chat_delete(&handle, &json!({ "path": path })).expect("delete diacritic thread");
        assert_eq!(deleted["deleted"], true);
        assert!(load_saved_threads(&handle).is_empty());
    }

    #[test]
    fn remote_workspace_resolution_sets_code_project_slug_scratch_notes_and_worktree() {
        let tmp = tempfile::tempdir().unwrap();
        let saved = AgentThread {
            id: "t-remote".to_owned(),
            title: "Remote work".to_owned(),
            project: "Żółty Sklep".to_owned(),
            mode: AgentMode::Build,
            model: "Claude Code".to_owned(),
            state: AgentThreadState::Idle,
            updated_ago: String::new(),
            updated_at_ms: 0,
            unread: Some(false),
            changed_files_count: 0,
            messages: Vec::new(),
            parent_thread_id: None,
            fork_from_message_id: None,
            branch_label: None,
            acp_agent_id: Some("claude".to_owned()),
            notes_access: Some(false),
            env_mode: Some("worktree".to_owned()),
            worktree_path: Some("/srv/worktrees/zolty-sklep/feat-1".to_owned()),
            branch: Some("brulion/feat-1".to_owned()),
            acp_session_id: None,
            target_device_id: Some("dev_desktop".to_owned()),
        };

        let code_ws = resolve_thread_workspace_in_roots(
            Some(&saved),
            "Żółty Sklep",
            None,
            None,
            None,
            "Fix bug",
            Some("dev_desktop"),
            "build",
            None,
            tmp.path(),
            tmp.path(),
            "2026-12-20",
        )
        .unwrap();
        assert_eq!(code_ws.project_slug, "zolty-sklep");
        assert_eq!(code_ws.working_dir, "/srv/worktrees/zolty-sklep/feat-1");
        assert_eq!(code_ws.branch.as_deref(), Some("brulion/feat-1"));

        let notes_ws = resolve_thread_workspace_in_roots(
            None,
            "Notatki",
            None,
            None,
            None,
            "Podsumuj",
            Some("dev_desktop"),
            "notes",
            None,
            tmp.path(),
            tmp.path(),
            "2026-12-20",
        )
        .unwrap();
        assert_eq!(notes_ws.project_slug, "");
        assert_eq!(notes_ws.env_mode, "notes");

        let scratch_ws = resolve_thread_workspace_in_roots(
            None,
            "Bez projektu (scratch)",
            None,
            Some("scratch"),
            None,
            "Eksperyment",
            Some("dev_desktop"),
            "build",
            None,
            tmp.path(),
            tmp.path(),
            "2026-12-20",
        )
        .unwrap();
        assert_eq!(scratch_ws.project_slug, SCRATCH_PROJECT);
        assert_eq!(scratch_ws.env_mode, "scratch");
    }

    #[test]
    fn phone_publisher_answers_chats_page_delete_and_rename_with_page_size_limit() {
        struct PagePhoneApp {
            page_text: String,
        }
        impl PublisherApp for PagePhoneApp {
            fn hosts(&self) -> Vec<PersistedAcpDevice> {
                Vec::new()
            }
            fn revision(&self) -> u64 {
                1
            }
            fn live(&self, _watch_path: Option<&str>) -> Value {
                json!({ "revision": 1, "chats": [], "agents": [] })
            }
            fn call(&self, method: &str, params: &Value) -> Result<Value, (String, String)> {
                match method {
                    "chatRead" => Ok(json!({
                        "path": params["path"],
                        "text": self.page_text,
                        "thread": { "id": "secret-internal" },
                        "messages": [],
                    })),
                    "chatDelete" => Ok(json!({
                        "path": params["path"],
                        "deleted": true,
                    })),
                    "chatRename" => Ok(json!({
                        "path": params["path"],
                        "title": params["title"],
                    })),
                    other => Err(("not_found".to_owned(), format!("unexpected {other}"))),
                }
            }
        }

        // Large transcript (> MAX_INBOX_RESULT_BYTES = 8 KiB, <= MAX_REMOTE_PAGE_BYTES = 512 KiB).
        let big_transcript = format!(
            "---\ntasks: ignore\n---\n- 🧑 Zażółć gęślą jaźń\n- 🤖 {}\n",
            "żółw ".repeat(3_000)
        );
        assert!(big_transcript.len() > MAX_INBOX_RESULT_BYTES);
        assert!(big_transcript.len() < MAX_REMOTE_PAGE_BYTES);
        let app = PagePhoneApp {
            page_text: big_transcript.clone(),
        };

        let page_ans = answer_inbox_request(
            &app,
            "dev_nixos",
            &InboxItem {
                id: "req_page".to_owned(),
                endpoint: "chats/page".to_owned(),
                body: json!({ "path": THREAD_PATH, "from": "dev_laptop" }),
            },
        );
        assert!(page_ans.ok);
        assert_eq!(page_ans.result["path"], THREAD_PATH);
        assert_eq!(page_ans.result["text"], big_transcript);
        assert!(
            page_ans.result.get("thread").is_none(),
            "internal thread object must not leak through inbox result"
        );

        // `report_inbox_done` for `chats/page` accepts results up to MAX_INBOX_PAGE_RESULT_BYTES!
        let host = FakeHost::start(|_| (200, json!({ "ok": true })));
        let dev = host.device("dev_host", "nixos");
        let client = build_no_redirect_http_client(5, 10).unwrap();
        let reported = tauri::async_runtime::block_on(report_inbox_done(
            &client,
            &dev,
            "req_page",
            "chats/page",
            &page_ans,
        ));
        assert!(matches!(reported, HostAnswer::Ok(_)));
        let posted = host.asked("POST", "devices/done");
        assert_eq!(posted.len(), 1);
        assert_eq!(posted[0].body["result"]["text"], big_transcript);

        // Oversized transcript (> MAX_REMOTE_PAGE_BYTES) is refused explicitly with `too_large`.
        let oversized_app = PagePhoneApp {
            page_text: "a".repeat(MAX_REMOTE_PAGE_BYTES + 16),
        };
        let too_large = answer_inbox_request(
            &oversized_app,
            "dev_nixos",
            &InboxItem {
                id: "req_big".to_owned(),
                endpoint: "chats/page".to_owned(),
                body: json!({ "path": THREAD_PATH }),
            },
        );
        assert!(!too_large.ok);
        assert_eq!(too_large.code, "too_large");

        // Transcript under raw MAX_REMOTE_PAGE_BYTES whose JSON-escaped payload exceeds
        // MAX_INBOX_PAGE_RESULT_BYTES (e.g. heavy newline escaping) must also return `too_large`
        // rather than silently dropping `result` in `report_inbox_done`.
        let escaped_oversized_app = PagePhoneApp {
            page_text: "\n".repeat(MAX_REMOTE_PAGE_BYTES - 1024),
        };
        let escaped_too_large = answer_inbox_request(
            &escaped_oversized_app,
            "dev_nixos",
            &InboxItem {
                id: "req_big_escaped".to_owned(),
                endpoint: "chats/page".to_owned(),
                body: json!({ "path": THREAD_PATH }),
            },
        );
        assert!(!escaped_too_large.ok);
        assert_eq!(escaped_too_large.code, "too_large");

        // `chats/delete` and `chats/rename` return `{path, deleted}` and `{path, title}`.
        let del_ans = answer_inbox_request(
            &app,
            "dev_nixos",
            &InboxItem {
                id: "req_del".to_owned(),
                endpoint: "chats/delete".to_owned(),
                body: json!({ "path": THREAD_PATH }),
            },
        );
        assert!(del_ans.ok);
        assert_eq!(del_ans.result["deleted"], true);

        let ren_ans = answer_inbox_request(
            &app,
            "dev_nixos",
            &InboxItem {
                id: "req_ren".to_owned(),
                endpoint: "chats/rename".to_owned(),
                body: json!({ "path": THREAD_PATH, "title": "Nowa nazwa żółwia" }),
            },
        );
        assert!(ren_ans.ok);
        assert_eq!(ren_ans.result["title"], "Nowa nazwa żółwia");
    }

    #[test]
    fn remote_threads_offline_cache_persists_hydrates_bounds_diacritics_and_purges_on_unpair() {
        let dir = tempfile::tempdir().unwrap();
        let cache_path = dir.path().join("remote-threads-cache.json");

        let make_chat = |path: &str, name: &str| RemoteThreadSummaryDto {
            path: path.to_owned(),
            name: name.to_owned(),
            partner: "acp:claude".to_owned(),
            partner_name: "Claude Code".to_owned(),
            state: "idle".to_owned(),
            status: String::new(),
            question: String::new(),
            failure: String::new(),
            project: "brulion".to_owned(),
            worktree: "/home/user/brulion".to_owned(),
            branch: "main".to_owned(),
            messages: 2,
            waiting: 0,
            held: false,
            ended: "2026-12-20T12:00:00Z".to_owned(),
            changed: 1,
        };

        // 1. Online overview persists both host and published phone, setting `cached = false`.
        let mut online_states = vec![
            RemoteHostStateDto {
                device_id: "dev_desk".to_owned(),
                name: "NixOS".to_owned(),
                host: "100.64.0.2".to_owned(),
                url: "http://100.64.0.2:9000".to_owned(),
                online: true,
                app_available: true,
                features: vec!["app".to_owned(), "devices".to_owned()],
                revision: 7,
                chats: vec![make_chat("AI/thread--zolw.md", "Zażółć gęślą jaźń")],
                detail: None,
                agents: vec![RemoteChatPartnerDto {
                    id: "acp:claude".to_owned(),
                    name: "Claude Code".to_owned(),
                    running: 0,
                }],
                projects: vec![RemoteProjectDto {
                    id: "brulion".to_owned(),
                    name: "Brulion".to_owned(),
                    path: "/home/user/brulion".to_owned(),
                }],
                error: None,
                via_device_id: None,
                via_name: None,
                kind: Some("computer".to_owned()),
                connection: None,
                last_seen: None,
                can_steer: None,
                can_start: None,
                cached: false,
                last_synced_at: None,
            },
            RemoteHostStateDto {
                device_id: "dev_desk~dev_phone".to_owned(),
                name: "Pixel".to_owned(),
                host: "100.64.0.2".to_owned(),
                url: String::new(),
                online: true,
                app_available: true,
                features: Vec::new(),
                revision: 3,
                chats: vec![make_chat("AI/thread--zakupy.md", "Zakupy żółwia")],
                detail: None,
                agents: Vec::new(),
                projects: Vec::new(),
                error: None,
                via_device_id: Some("dev_desk".to_owned()),
                via_name: Some("NixOS".to_owned()),
                kind: Some("phone".to_owned()),
                connection: Some("online".to_owned()),
                last_seen: None,
                can_steer: Some(true),
                can_start: Some(false),
                cached: false,
                last_synced_at: None,
            },
        ];
        cache_apply_overview(
            Some(&cache_path),
            &mut online_states,
            &["dev_desk".to_owned()],
        );
        assert!(!online_states[0].cached);
        assert!(online_states[0].last_synced_at.is_some());
        assert!(cache_path.is_file());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = fs::metadata(&cache_path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600, "cache file must have 0600 permissions");
        }

        // 2. Offline host hydrates chats/projects/agents AND restores cached published phone!
        let mut offline_states = vec![RemoteHostStateDto {
            device_id: "dev_desk".to_owned(),
            name: "NixOS".to_owned(),
            host: "100.64.0.2".to_owned(),
            url: "http://100.64.0.2:9000".to_owned(),
            online: false,
            app_available: false,
            features: Vec::new(),
            revision: 0,
            chats: Vec::new(),
            detail: None,
            agents: Vec::new(),
            projects: Vec::new(),
            error: Some("connection refused".to_owned()),
            via_device_id: None,
            via_name: None,
            kind: None,
            connection: None,
            last_seen: None,
            can_steer: None,
            can_start: None,
            cached: false,
            last_synced_at: None,
        }];
        cache_apply_overview(
            Some(&cache_path),
            &mut offline_states,
            &["dev_desk".to_owned()],
        );
        assert_eq!(offline_states.len(), 2, "desktop + cached published phone");
        assert!(!offline_states[0].online);
        assert!(offline_states[0].cached);
        assert!(offline_states[0].last_synced_at.is_some());
        assert_eq!(offline_states[0].chats.len(), 1);
        assert_eq!(offline_states[0].chats[0].name, "Zażółć gęślą jaźń");
        assert_eq!(offline_states[0].projects.len(), 1);
        assert_eq!(offline_states[0].agents.len(), 1);
        assert_eq!(offline_states[1].device_id, "dev_desk~dev_phone");
        assert!(offline_states[1].cached && !offline_states[1].online);
        assert_eq!(offline_states[1].chats[0].name, "Zakupy żółwia");

        // 3. Host reachable but `appAvailable: false` hydrates cached chats with `online: false, cached: true`.
        let mut app_closed = vec![RemoteHostStateDto {
            online: true,
            app_available: false,
            chats: Vec::new(),
            projects: Vec::new(),
            agents: Vec::new(),
            cached: false,
            last_synced_at: None,
            ..offline_states[0].clone()
        }];
        cache_apply_overview(Some(&cache_path), &mut app_closed, &["dev_desk".to_owned()]);
        assert!(!app_closed[0].online);
        assert!(app_closed[0].cached);
        assert_eq!(app_closed[0].chats.len(), 1);

        // 4. Transcript persistence + offline load + remote rename/delete cache updates.
        let mut snap = RemoteThreadSnapshotDto {
            device_id: "dev_desk".to_owned(),
            path: "AI/thread--zolw.md".to_owned(),
            revision: 7,
            chat: Some(make_chat("AI/thread--zolw.md", "Zażółć gęślą jaźń")),
            detail: None,
            messages: vec![
                remote_thread_message(
                    "m1".to_owned(),
                    "user",
                    "Sprawdź ąćęłńóśźż",
                    "12:00".to_owned(),
                ),
                remote_thread_message("m2".to_owned(), "assistant", "Gotowe!", "12:01".to_owned()),
            ],
            page_loaded: true,
            error: None,
            cached: false,
            last_synced_at: None,
        };
        cache_record_transcript(Some(&cache_path), &mut snap);
        assert!(!snap.cached && snap.last_synced_at.is_some());

        let loaded = cache_load_transcript(Some(&cache_path), "dev_desk", "AI/thread--zolw.md")
            .expect("cached transcript present");
        assert!(loaded.cached && loaded.page_loaded);
        assert_eq!(loaded.messages.len(), 2);
        assert_eq!(loaded.messages[0].text, "Sprawdź ąćęłńóśźż");

        let host = FakeHost::start(|req| match req.target.as_str() {
            "chats/rename" => (
                200,
                json!({ "path": req.body["path"], "title": req.body["title"] }),
            ),
            "chats/delete" => (200, json!({ "path": req.body["path"], "deleted": true })),
            _ => (200, json!({})),
        });
        let target = RemoteTarget {
            host: host.device("dev_desk", "NixOS"),
            relay: None,
        };
        let ren = tauri::async_runtime::block_on(rename_remote_thread(
            &target,
            "AI/thread--zolw.md",
            "Przemianowany żółw",
            Some(&cache_path),
        ))
        .expect("rename_remote_thread");
        assert_eq!(ren.message.as_deref(), Some("Przemianowany żółw"));
        let after_ren =
            cache_load_transcript(Some(&cache_path), "dev_desk", "AI/thread--zolw.md").unwrap();
        assert_eq!(
            after_ren.chat.as_ref().map(|c| c.name.as_str()),
            Some("Przemianowany żółw")
        );

        let del = tauri::async_runtime::block_on(delete_remote_thread(
            &target,
            "AI/thread--zolw.md",
            Some(&cache_path),
        ))
        .expect("delete_remote_thread");
        assert_eq!(del.flag, Some(true));
        assert!(
            cache_load_transcript(Some(&cache_path), "dev_desk", "AI/thread--zolw.md").is_none()
        );

        // 5. Strict size and count bounds: 60 hosts -> <= 50, 60 chats -> <= 50, 400 KiB transcript -> <= 256 KiB.
        {
            let _guard = REMOTE_CACHE_LOCK.lock().unwrap();
            let mut big_cache = load_remote_cache_locked(&cache_path);
            for i in 0..60 {
                let id = format!("dev_extra_{i:02}");
                let mut chats = Vec::new();
                let mut transcripts = BTreeMap::new();
                for c in 0..60 {
                    let p = format!("AI/thread--c{c:02}.md");
                    chats.push(make_chat(&p, &format!("Wątek {c}")));
                    let mut msgs = Vec::new();
                    if i == 59 && c == 59 {
                        for m in 0..20 {
                            msgs.push(remote_thread_message(
                                format!("m{m}"),
                                "assistant",
                                &"żółw_12345".repeat(2_000),
                                "12:00".to_owned(),
                            ));
                        }
                    }
                    transcripts.insert(
                        p.to_ascii_lowercase(),
                        CachedRemoteTranscript {
                            path: p,
                            revision: 1,
                            chat: None,
                            detail: None,
                            messages: msgs,
                            last_synced_at: iso_ms(1_700_000_000_000 + c as i64),
                            last_synced_ms: 1_700_000_000_000 + c as i64,
                        },
                    );
                }
                big_cache.hosts.insert(
                    id.clone(),
                    CachedRemoteHostEntry {
                        device_id: id,
                        name: format!("Host {i}"),
                        host: "100.64.0.9".to_owned(),
                        url: "http://100.64.0.9:9000".to_owned(),
                        features: Vec::new(),
                        revision: 1,
                        chats,
                        agents: Vec::new(),
                        projects: Vec::new(),
                        via_device_id: None,
                        via_name: None,
                        kind: None,
                        last_seen: None,
                        can_steer: None,
                        can_start: None,
                        last_synced_at: iso_ms(1_700_000_100_000 + i as i64),
                        last_synced_ms: 1_700_000_100_000 + i as i64,
                        transcripts,
                    },
                );
            }
            save_remote_cache_locked(&cache_path, &mut big_cache).unwrap();
            let reloaded = load_remote_cache_locked(&cache_path);
            assert!(reloaded.hosts.len() <= REMOTE_CACHE_MAX_HOSTS);
            let h59 = reloaded.hosts.get("dev_extra_59").unwrap();
            assert!(h59.chats.len() <= REMOTE_CACHE_MAX_CHATS_PER_HOST);
            assert!(h59.transcripts.len() <= REMOTE_CACHE_MAX_CHATS_PER_HOST);
            let t59 = h59.transcripts.get("ai/thread--c59.md").unwrap();
            let tr_bytes = serde_json::to_vec(t59).unwrap().len();
            assert!(
                tr_bytes <= REMOTE_CACHE_MAX_TRANSCRIPT_BYTES,
                "transcript must stay <= 256 KiB (got {tr_bytes})"
            );
        }

        // 6. Unpair purge removes the device AND its relayed published devices while keeping others.
        let mut re_seed = vec![
            RemoteHostStateDto {
                device_id: "dev_keep".to_owned(),
                name: "Keep".to_owned(),
                host: "100.64.0.3".to_owned(),
                url: "http://100.64.0.3:9000".to_owned(),
                online: true,
                app_available: true,
                features: Vec::new(),
                revision: 1,
                chats: vec![make_chat("AI/thread--keep.md", "Keep")],
                detail: None,
                agents: Vec::new(),
                projects: Vec::new(),
                error: None,
                via_device_id: None,
                via_name: None,
                kind: None,
                connection: None,
                last_seen: None,
                can_steer: None,
                can_start: None,
                cached: false,
                last_synced_at: None,
            },
            online_states[0].clone(),
            online_states[1].clone(),
        ];
        cache_apply_overview(
            Some(&cache_path),
            &mut re_seed,
            &["dev_keep".to_owned(), "dev_desk".to_owned()],
        );
        purge_remote_threads_cache_for_device(Some(&cache_path), "dev_desk");
        let after_purge = {
            let _guard = REMOTE_CACHE_LOCK.lock().unwrap();
            load_remote_cache_locked(&cache_path)
        };
        assert!(!after_purge.hosts.contains_key("dev_desk"));
        assert!(!after_purge.hosts.contains_key("dev_desk~dev_phone"));
        assert!(after_purge.hosts.contains_key("dev_keep"));
    }

    fn reload_threads_from_disk(vault_dir: &Path, device_data: &Path) -> Vec<AgentThread> {
        let cfg = crate::backend::device_state_config_for_platform(
            brulion_app_shell::PlatformKind::Linux,
            &device_data.to_string_lossy(),
            None,
        );
        let mut fresh = AppBackend::with_shell_config(
            Arc::new(brulion_vault::StdFs::new()),
            Arc::new(crate::backend::SystemHostClock::new()),
            brulion_app_shell::ShellConfig {
                platform: brulion_app_shell::PlatformKind::Linux,
                language: brulion_app_shell::UiLanguage::Pl,
                vault_path: Some(vault_dir.to_string_lossy().into_owned()),
                device_state: cfg,
                ..brulion_app_shell::ShellConfig::default()
            },
            None,
        );
        let listed = fresh
            .dispatch("agents.list", json!({}))
            .expect("agents.list");
        serde_json::from_value::<AgentsListResult>(listed)
            .expect("parse agents.list")
            .threads
    }

    fn reload_threads_after_unlock(
        vault_dir: &Path,
        device_data: &Path,
        passphrase: &str,
    ) -> Vec<AgentThread> {
        let cfg = crate::backend::device_state_config_for_platform(
            brulion_app_shell::PlatformKind::Linux,
            &device_data.to_string_lossy(),
            None,
        );
        let mut fresh = AppBackend::with_shell_config(
            Arc::new(brulion_vault::StdFs::new()),
            Arc::new(crate::backend::SystemHostClock::new()),
            brulion_app_shell::ShellConfig {
                platform: brulion_app_shell::PlatformKind::Linux,
                language: brulion_app_shell::UiLanguage::Pl,
                vault_path: Some(vault_dir.to_string_lossy().into_owned()),
                device_state: cfg,
                ..brulion_app_shell::ShellConfig::default()
            },
            None,
        );
        assert!(fresh.is_locked(), "reloaded locked vault must start locked");
        fresh
            .dispatch("lock.unlock", json!({ "passphrase": passphrase }))
            .expect("unlock");
        let listed = fresh
            .dispatch("agents.list", json!({}))
            .expect("agents.list");
        serde_json::from_value::<AgentsListResult>(listed)
            .expect("parse agents.list")
            .threads
    }

    #[test]
    fn quit_persists_waiting_partial_and_owed_turns_while_another_notebook_is_open() {
        let dir = tempfile::tempdir().unwrap();
        let vault_a = dir.path().join("notatnik-a");
        let vault_b = dir.path().join("notatnik-b");
        let device_data = dir.path().join("device-data");
        std::fs::create_dir_all(&vault_a).unwrap();
        std::fs::create_dir_all(&vault_b).unwrap();
        std::fs::create_dir_all(&device_data).unwrap();

        let cfg = crate::backend::device_state_config_for_platform(
            brulion_app_shell::PlatformKind::Linux,
            &device_data.to_string_lossy(),
            None,
        );
        let backend = AppBackend::with_shell_config(
            Arc::new(brulion_vault::StdFs::new()),
            Arc::new(crate::backend::SystemHostClock::new()),
            brulion_app_shell::ShellConfig {
                platform: brulion_app_shell::PlatformKind::Linux,
                language: brulion_app_shell::UiLanguage::Pl,
                vault_path: Some(vault_a.to_string_lossy().into_owned()),
                device_state: cfg,
                ..brulion_app_shell::ShellConfig::default()
            },
            None,
        );
        let acp = AcpAgentsRuntime::with_paths(None, None, None);
        let app = tauri::test::mock_app();
        app.manage(Mutex::new(backend));
        app.manage(acp);
        let handle = app.handle().clone();

        // Create a thread in Notebook A with Polish UTF-8 text.
        let created = dispatch_backend_json(
            &handle,
            "agents.recordTurn",
            json!({
                "threadId": "wątek-żółwia",
                "title": "Wątek żółwia",
                "userMessage": "Pierwsze pytanie — zażółć gęślą jaźń",
                "assistantMessage": "Pierwsza odpowiedź",
            }),
        )
        .expect("record initial turn");
        let thread_id = created["thread"]["id"].as_str().unwrap().to_owned();

        // Leave a sync conflict copy beside the thread file; it must stay untouched.
        let chats_a = vault_a.join(".brulion/chats");
        let orig_file = std::fs::read_dir(&chats_a)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .find(|n| n.ends_with(".json"))
            .expect("thread file");
        let conflict_name = orig_file.replace(".json", ".conflict-phone-20261225.json");
        let conflict_bytes =
            b"{\"id\":\"conflict-copy-untouched\",\"marker\":\"\xc5\xbc\xc3\xb3\xc5\x82w\"}";
        std::fs::write(chats_a.join(&conflict_name), conflict_bytes).unwrap();

        // Also create a second thread that will be deleted while Notebook B is open.
        let deleted_res = dispatch_backend_json(
            &handle,
            "agents.recordTurn",
            json!({
                "threadId": "thread-do-usuniecia",
                "userMessage": "Do usunięcia",
            }),
        )
        .expect("record deletable thread");
        let deleted_id = deleted_res["thread"]["id"].as_str().unwrap().to_owned();

        // Link live sessions to Notebook A while Notebook A is open.
        let session_id = "acp_quit_other_vault";
        let deleted_sid = "acp_quit_deleted";
        register_acp_thread_link_with_notes(&handle, session_id, &thread_id, HashSet::new(), None);
        register_acp_thread_link_with_notes(
            &handle,
            deleted_sid,
            &deleted_id,
            HashSet::new(),
            None,
        );

        handle.state::<AcpAgentsRuntime>().insert_test_session(
            session_id,
            "working",
            "acp_proto_żółć",
            vec![AcpMessageDto {
                id: "m_partial".to_owned(),
                role: "assistant".to_owned(),
                text: "Połowa odpowiedzi — ąćęłńóśźż…".to_owned(),
                thoughts: Some("Myślę o żółwiu".to_owned()),
                status: Some("streaming".to_owned()),
                turn_id: Some("t1".to_owned()),
                timestamp_ms: 1_700_000_001_000,
            }],
            vec!["Wiadomość w kolejce — źdźbło".to_owned()],
            None,
        );
        handle.state::<AcpAgentsRuntime>().insert_test_session(
            deleted_sid,
            "working",
            "",
            vec![],
            vec!["Nie wskrzeszaj usuniętego wątku".to_owned()],
            None,
        );

        // Queue an already-owed notification turn for Notebook A's thread.
        {
            let links = acp_thread_links(&handle);
            links.owed.lock().unwrap().push(OwedTurn {
                vault: Some(vault_a.to_string_lossy().into_owned()),
                thread_id: thread_id.clone(),
                session_id: session_id.to_owned(),
                message_id: None,
                params: json!({
                    "threadId": thread_id,
                    "assistantMessage": "Powiadomienie oczekujące — łódź",
                }),
            });
        }

        // Switch to Notebook B.
        dispatch_backend_json(
            &handle,
            "vault.open",
            json!({ "path": vault_b.to_string_lossy() }),
        )
        .expect("open notebook B");

        // While Notebook B is open, sync brings a newer edit to Notebook A's thread file
        // and deletes `thread-do-usuniecia.json`.
        {
            let mut synced: AgentThread =
                serde_json::from_slice(&std::fs::read(chats_a.join(&orig_file)).unwrap()).unwrap();
            synced.title = "Przemianowany przez sync — ęą".to_owned();
            synced.updated_at_ms += 10_000;
            synced.messages.push(brulion_app_shell::AgentMessage {
                id: "sync-msg-1".to_owned(),
                role: AgentMessageRole::Assistant,
                text: "Wiadomość z telefonu — zażółć".to_owned(),
                timestamp: "12:05".to_owned(),
                thinking: None,
                work_log: None,
                plan: None,
                approval: None,
                changed_files: None,
                proposed_changes: None,
                question: None,
                drawings: None,
            });
            std::fs::write(
                chats_a.join(&orig_file),
                serde_json::to_vec_pretty(&synced).unwrap(),
            )
            .unwrap();
            let _ = std::fs::remove_file(chats_a.join("thread-do-usuniecia.json"));
        }

        // Simulate app quit.
        handle
            .state::<AcpAgentsRuntime>()
            .keep_conversations_on_exit(&handle);

        // Notebook B must stay completely empty (no cross-vault leak).
        assert!(reload_threads_from_disk(&vault_b, &device_data).is_empty());

        // Restart & read Notebook A from disk.
        let reloaded_a = reload_threads_from_disk(&vault_a, &device_data);
        assert_eq!(
            reloaded_a.len(),
            1,
            "deleted thread must not be resurrected; found {reloaded_a:?}"
        );
        let t = &reloaded_a[0];
        assert_eq!(t.id, thread_id);
        assert_eq!(t.title, "Przemianowany przez sync — ęą");
        assert_eq!(t.acp_session_id.as_deref(), Some("acp_proto_żółć"));
        let texts: Vec<&str> = t.messages.iter().map(|m| m.text.as_str()).collect();
        assert_eq!(
            texts,
            vec![
                "Pierwsze pytanie — zażółć gęślą jaźń",
                "Pierwsza odpowiedź",
                "Wiadomość z telefonu — zażółć",
                "Powiadomienie oczekujące — łódź",
                "Połowa odpowiedzi — ąćęłńóśźż…",
                "Wiadomość w kolejce — źdźbło",
            ]
        );
        // Conflict copy must be byte-for-byte untouched.
        assert_eq!(
            std::fs::read(chats_a.join(&conflict_name)).unwrap(),
            conflict_bytes
        );
    }

    #[test]
    fn quit_persists_behind_app_lock_and_refuses_encrypted_thread_files() {
        let dir = tempfile::tempdir().unwrap();
        let vault_a = dir.path().join("notatnik-locked");
        let device_data = dir.path().join("device-data");
        std::fs::create_dir_all(&vault_a).unwrap();
        std::fs::create_dir_all(&device_data).unwrap();

        let cfg = crate::backend::device_state_config_for_platform(
            brulion_app_shell::PlatformKind::Linux,
            &device_data.to_string_lossy(),
            None,
        );
        let backend = AppBackend::with_shell_config(
            Arc::new(brulion_vault::StdFs::new()),
            Arc::new(crate::backend::SystemHostClock::new()),
            brulion_app_shell::ShellConfig {
                platform: brulion_app_shell::PlatformKind::Linux,
                language: brulion_app_shell::UiLanguage::Pl,
                vault_path: Some(vault_a.to_string_lossy().into_owned()),
                device_state: cfg,
                ..brulion_app_shell::ShellConfig::default()
            },
            None,
        );
        let acp = AcpAgentsRuntime::with_paths(None, None, None);
        let app = tauri::test::mock_app();
        app.manage(Mutex::new(backend));
        app.manage(acp);
        let handle = app.handle().clone();

        // Configure App Lock with Polish passphrase.
        dispatch_backend_json(
            &handle,
            "lock.configure",
            json!({ "newPassphrase": "źdźbło" }),
        )
        .expect("configure lock");

        // Thread 1: regular plain `.brulion/chats/*.json` thread.
        let t_plain = dispatch_backend_json(
            &handle,
            "agents.recordTurn",
            json!({
                "threadId": "thread-plain",
                "userMessage": "Start za blokadą",
            }),
        )
        .expect("create plain thread")["thread"]["id"]
            .as_str()
            .unwrap()
            .to_owned();

        // Thread 2: encrypted on disk (Meld Encrypt payload replacing `.json`).
        let t_enc = dispatch_backend_json(
            &handle,
            "agents.recordTurn",
            json!({
                "threadId": "thread-encrypted",
                "userMessage": "Tajny początek",
            }),
        )
        .expect("create enc thread")["thread"]["id"]
            .as_str()
            .unwrap()
            .to_owned();
        let chats_dir = vault_a.join(".brulion/chats");
        let enc_path = chats_dir.join("thread-encrypted.json");
        let meld_ciphertext = "{\n  \"version\": \"3.0\",\n  \"hint\": \"hint\",\n  \"encodedData\": \"AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=\",\n  \"kdf\": {\n    \"name\": \"PBKDF2\",\n    \"hash\": \"SHA-512\",\n    \"iterations\": 1000,\n    \"salt\": \"AAAAAAAAAAAAAAAAAAAAAA==\"\n  },\n  \"cipher\": {\n    \"name\": \"AES-GCM\",\n    \"keyLength\": 256,\n    \"iv\": \"AAAAAAAAAAAAAAAA\"\n  }\n}";
        std::fs::write(&enc_path, meld_ciphertext.as_bytes()).unwrap();

        register_acp_thread_link_with_notes(&handle, "sid_plain", &t_plain, HashSet::new(), None);
        register_acp_thread_link_with_notes(&handle, "sid_enc", &t_enc, HashSet::new(), None);

        handle.state::<AcpAgentsRuntime>().insert_test_session(
            "sid_plain",
            "working",
            "",
            vec![AcpMessageDto {
                id: "m_lock_partial".to_owned(),
                role: "assistant".to_owned(),
                text: "Część odpowiedzi za blokadą — ąćęłńóśźż".to_owned(),
                thoughts: None,
                status: Some("streaming".to_owned()),
                turn_id: Some("t1".to_owned()),
                timestamp_ms: 1_700_000_002_000,
            }],
            vec!["W kolejce za blokadą — żółć".to_owned()],
            None,
        );
        handle.state::<AcpAgentsRuntime>().insert_test_session(
            "sid_enc",
            "working",
            "",
            vec![],
            vec!["SEKRET-NIE-ZAPISYWAC-JAWNIE-ąćęłńóśźż".to_owned()],
            None,
        );

        // Engage App Lock before quitting.
        dispatch_backend_json(&handle, "lock.lock", json!({})).expect("lock app");

        // Quit while locked.
        handle
            .state::<AcpAgentsRuntime>()
            .keep_conversations_on_exit(&handle);

        // Encrypted thread file must be byte-for-byte intact and no plaintext leak anywhere!
        assert_eq!(
            std::fs::read(&enc_path).unwrap(),
            meld_ciphertext.as_bytes()
        );
        for entry in std::fs::read_dir(&chats_dir).unwrap() {
            let entry = entry.unwrap();
            let raw = std::fs::read(entry.path()).unwrap();
            let text = String::from_utf8_lossy(&raw);
            assert!(
                !text.contains("SEKRET-NIE-ZAPISYWAC-JAWNIE"),
                "plaintext leaked into {:?}: {text}",
                entry.path()
            );
        }

        // Restart fresh backend, unlock, and read the plain thread back.
        let reloaded = reload_threads_after_unlock(&vault_a, &device_data, "źdźbło");
        let plain = reloaded
            .iter()
            .find(|t| t.id == t_plain)
            .expect("plain thread present after unlock");
        let texts: Vec<&str> = plain.messages.iter().map(|m| m.text.as_str()).collect();
        assert_eq!(
            texts,
            vec![
                "Start za blokadą",
                "Część odpowiedzi za blokadą — ąćęłńóśźż",
                "W kolejce za blokadą — żółć",
            ]
        );
    }
}
