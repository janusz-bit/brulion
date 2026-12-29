//! Live ACP session-to-thread links, mirroring, and owed-turn persistence.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use brulion_app_shell::{AgentMessageRole, AgentMode, AgentThread, AgentsListResult, ShellEvent};
use brulion_ipc::protocol::control_error;
use brulion_tr::tr;
use serde_json::{Value, json};
use tauri::{AppHandle, Emitter, Manager, Runtime};

use super::host_start_send::host_chat_send;
use super::orchestrator_workspace::{
    build_handoff_context, read_active_vault_path_from_backend, truncate_chars_utf8,
};
use super::paths::*;
use super::{ACP_THREAD_MIRROR_POLL, ACP_THREAD_MIRROR_RETRY, MAX_ACP_THREAD_LINKS};
use crate::acp_agents::{
    AcpAgentsRuntime, AcpLiveSessionSnapshot, AcpMessageDto, bump_chat_live_revision,
    chat_live_revision,
};
use crate::acp_delivery::Offer;
use crate::ai::AiStreamRuntime;
use crate::backend::AppBackend;
use crate::rpc::SHELL_EVENT;

// ---------------------------------------------------------------------------
// The Agents view's threads of conversations with an AI agent
// ---------------------------------------------------------------------------

/// A conversation `chatStart` began with an AI agent — a live ACP session — and the thread of
/// the Agents view that keeps it. The session answers and is what `chatLive` follows; the thread
/// is what the sidebar and `agents.list` show, with every message of the session written into
/// it once it is whole, and what stays when the session is gone.
#[derive(Debug, Clone)]
pub(super) struct AcpThreadLink {
    pub(super) session_id: String,
    pub(super) thread_id: String,
    /// The notebook the thread is in: nothing is written, nor missed, while another one is open.
    pub(super) vault: Option<String>,
    /// The session's messages the thread holds already (their ids).
    pub(super) mirrored: HashSet<String>,
    /// The user's messages of the session, each with its id in the thread.
    pub(super) user_messages: HashMap<String, String>,
    /// The session's failure is written into the thread.
    pub(super) failure_noted: bool,
    /// A [`ensure_acp_thread_mirror`] thread follows the session.
    pub(super) watched: bool,
    /// The session goes on: its follower does not end with what it saw before.
    pub(super) watch_on: bool,
    /// The `notes_access` policy requested when this session was spawned/linked by the orchestrator.
    pub(super) requested_notes_access: Option<bool>,
    /// The last ACP protocol session ID (`acp_session_id`) persisted onto the saved thread.
    pub(super) mirrored_acp_session_id: Option<String>,
    /// Optional parent thread ID to wake once the current child turn finishes.
    pub(super) wake_parent: Option<String>,
}

/// Managed state: the threads of the conversations with AI agents ([`AcpThreadLink`]).
#[derive(Default)]
pub(crate) struct AcpThreadLinks {
    pub(super) links: Mutex<Vec<AcpThreadLink>>,
    /// Serializes [`mirror_acp_session`] so synchronous flushes and the background watcher never
    /// mirror the same message into a thread twice. Whoever changes `owed` holds it, too.
    pub(super) mirror_lock: Mutex<()>,
    pub(super) owed: Mutex<Vec<OwedTurn>>,
    /// A [`follow_owed`] thread waits for the notebooks of `owed`.
    pub(super) owed_followed: AtomicBool,
}

/// What a thread is still to be told ([`record_turn`]) about a session that may be gone by then: its
/// notebook is not open now, or the app is locked. Kept in memory alone, as nothing of such a
/// notebook may be written elsewhere.
#[derive(Debug, Clone)]
pub(super) struct OwedTurn {
    pub(super) vault: Option<String>,
    pub(super) thread_id: String,
    pub(super) session_id: String,
    /// The message of the session it is ([`AcpMessageDto::id`]).
    pub(super) message_id: Option<String>,
    pub(super) params: Value,
}

/// The app's [`AcpThreadLinks`], made at their first use.
pub(super) fn acp_thread_links<R: Runtime>(app: &AppHandle<R>) -> tauri::State<'_, AcpThreadLinks> {
    if app.try_state::<AcpThreadLinks>().is_none() {
        // (Another thread may have been first: then this one's is dropped.)
        app.manage(AcpThreadLinks::default());
    }
    app.state::<AcpThreadLinks>()
}

/// The thread that keeps the conversation of the ACP session `session_id`, if one is linked.
pub(super) fn linked_thread_id<R: Runtime>(app: &AppHandle<R>, session_id: &str) -> Option<String> {
    let links = app.try_state::<AcpThreadLinks>()?;
    let guard = links.links.lock().unwrap_or_else(|e| e.into_inner());
    guard
        .iter()
        .rev()
        .find(|l| l.session_id == session_id)
        .map(|l| l.thread_id.clone())
}

/// The latest ACP session linked to the saved thread `thread_id`, if any.
pub(super) fn linked_session_id_for_thread<R: Runtime>(
    app: &AppHandle<R>,
    thread_id: &str,
) -> Option<String> {
    let links = app.try_state::<AcpThreadLinks>()?;
    let guard = links.links.lock().unwrap_or_else(|e| e.into_inner());
    guard
        .iter()
        .rev()
        .find(|l| l.thread_id == thread_id)
        .map(|l| l.session_id.clone())
}

/// Returns the orchestrator-requested `notes_access` policy recorded on a session link, if any.
pub(super) fn linked_requested_notes_access<R: Runtime>(
    app: &AppHandle<R>,
    session_id: &str,
) -> Option<bool> {
    let links = app.try_state::<AcpThreadLinks>()?;
    let guard = links.links.lock().unwrap_or_else(|e| e.into_inner());
    guard
        .iter()
        .rev()
        .find(|l| l.session_id == session_id)
        .and_then(|l| l.requested_notes_access)
}

/// Thread id → the ACP session whose conversation it keeps.
pub(super) fn linked_sessions_by_thread<R: Runtime>(app: &AppHandle<R>) -> HashMap<String, String> {
    let Some(links) = app.try_state::<AcpThreadLinks>() else {
        return HashMap::new();
    };
    let guard = links.links.lock().unwrap_or_else(|e| e.into_inner());
    guard
        .iter()
        .map(|l| (l.thread_id.clone(), l.session_id.clone()))
        .collect()
}

pub(super) fn snapshot_thread_links<R: Runtime>(app: &AppHandle<R>) -> Vec<(String, String)> {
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

pub(super) fn register_acp_thread_link_with_notes<R: Runtime>(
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

pub(super) fn set_acp_link_wake_parent<R: Runtime>(
    app: &AppHandle<R>,
    session_id: &str,
    parent_tid: &str,
) {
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

pub(super) fn unregister_acp_thread_link<R: Runtime>(app: &AppHandle<R>, session_id: &str) {
    if let Some(links) = app.try_state::<AcpThreadLinks>() {
        let mut guard = links.links.lock().unwrap_or_else(|e| e.into_inner());
        guard.retain(|l| l.session_id != session_id);
    }
}

/// Canonical stable remote chat path for a live ACP session: returns `AI/thread--<tid>.md` when
/// linked to a saved `AgentThread` so remote path identity never flip-flops across session stops
/// or restarts, falling back to `AI/acp--<sid>.md` for standalone unlinked sessions.
pub(super) fn canonical_acp_path<R: Runtime>(app: &AppHandle<R>, session_id: &str) -> String {
    linked_thread_id(app, session_id)
        .map(|tid| saved_thread_path(&tid))
        .unwrap_or_else(|| acp_session_path(session_id))
}

/// Returns the set of live ACP message IDs already mirrored into the linked saved thread for
/// `session_id`.
pub(super) fn linked_mirrored_ids<R: Runtime>(
    app: &AppHandle<R>,
    session_id: &str,
) -> HashSet<String> {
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

pub(super) fn reset_acp_link_failure<R: Runtime>(app: &AppHandle<R>, session_id: &str) {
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
pub(super) fn resolve_saved_thread_for_chat_ref<R: Runtime>(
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
pub(super) fn resolve_chat_page_context<R: Runtime>(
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
pub(super) fn wake_parent_conversation<R: Runtime>(
    app: &AppHandle<R>,
    parent_tid: &str,
    summary: &str,
) {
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

pub(super) fn working_dir_matches_project(working_dir: &str, project_root: &str) -> bool {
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
pub(super) struct ResolvedLiveAcpSession {
    pub(super) session_id: String,
    pub(super) already_linked: bool,
}

pub(super) fn session_matches_model_hint(
    session: &AcpLiveSessionSnapshot,
    model_hint: &str,
) -> bool {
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
pub(super) fn select_live_acp_session_for_thread(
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

pub(super) fn resolve_live_acp_session_for_thread<R: Runtime>(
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

pub(super) fn resolve_live_acp_session_for_chat_ref<R: Runtime>(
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
pub(super) fn notify_thread_changed<R: Runtime>(app: &AppHandle<R>, thread: &Value) {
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
pub(super) fn record_turn<R: Runtime>(
    app: &AppHandle<R>,
    params: Value,
) -> Result<Value, (String, String)> {
    let recorded = dispatch_backend_json(app, "agents.recordTurn", params)?;
    if let Some(thread) = recorded.get("thread") {
        notify_thread_changed(app, thread);
    }
    bump_chat_live_revision();
    Ok(recorded)
}

/// What became of a turn for a thread that is there already ([`record_turn_in`]).
pub(super) enum Recorded {
    Written(Value),
    /// The thread is not there any more: nothing makes it anew.
    Gone,
    /// Another notebook is open, or the app is locked. (A thread whose file cannot be written is
    /// `Written`: the shell has it in memory, and writes it with the next change.)
    NotNow,
}

/// As [`record_turn`], into the thread `threadId` of the notebook `vault` and no other: whether that
/// one is open, and has the thread, is asked in one go with the writing.
pub(super) fn record_turn_in<R: Runtime>(
    app: &AppHandle<R>,
    vault: Option<&str>,
    params: Value,
) -> Recorded {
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
pub(super) fn messages_to_mirror<'a>(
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
pub(super) fn message_turn(thread_id: &str, message: &AcpMessageDto) -> Option<Value> {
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
pub(super) fn recorded_message_id(recorded: &Value) -> Option<String> {
    let messages = recorded["thread"]["messages"].as_array()?;
    messages.last()?["id"].as_str().map(str::to_owned)
}

/// What a thread says in place of an answer that failed: the words the window writes there too.
pub(super) fn failed_ai_reply_text(reason: &str) -> String {
    tr!(
        "brulion::remote_threads",
        "AI provider error: %1",
        reason.to_owned()
    )
}

/// What is left to do for an ACP session after [`mirror_acp_session`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum AcpMirror {
    /// All it said is in its thread; it may say more.
    UpToDate,
    /// Something could not be written now — another notebook is open, or the app is locked.
    Pending,
    /// Nothing: no thread is kept for it (any more), or it has ended.
    Ended,
}

/// Writes what the ACP session `session_id` said since the last time into its thread.
pub(super) fn mirror_acp_session<R: Runtime>(app: &AppHandle<R>, session_id: &str) -> AcpMirror {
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
pub(super) fn mirror_or_owe<R: Runtime>(app: &AppHandle<R>, session_id: &str) {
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
pub(super) fn owe_the_rest<R: Runtime>(
    app: &AppHandle<R>,
    links: &AcpThreadLinks,
    session_id: &str,
) {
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
pub(super) fn write_owed<R: Runtime>(app: &AppHandle<R>, links: &AcpThreadLinks) -> bool {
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
pub(super) fn follow_owed<R: Runtime>(app: &AppHandle<R>) {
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
pub(super) fn ensure_acp_thread_mirror<R: Runtime>(app: &AppHandle<R>, session_id: &str) {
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
