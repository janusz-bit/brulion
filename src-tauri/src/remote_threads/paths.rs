//! Path encoding, Qt JSON bridge, and saved-thread/project lookups.

use std::sync::Mutex;

use brulion_app_shell::{AgentMode, AgentThread, AgentsListResult};
use brulion_ipc::protocol::control_error;
use brulion_qtjson::{JsonFormat, Value as QtValue, to_json as qt_to_json};
use serde_json::{Value, json};
use tauri::{AppHandle, Emitter, Manager, Runtime};

use super::{ACP_PATH_PREFIX, THREAD_PATH_PREFIX};
use crate::backend::AppBackend;
use crate::code_mode::CodeModeRuntime;
use crate::rpc::SHELL_EVENT;

// ---------------------------------------------------------------------------
// Path encoding & Qt JSON bridge
// ---------------------------------------------------------------------------

pub(super) fn sanitize_path_token(raw: &str) -> String {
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
pub(super) enum ChatTarget {
    AcpSession(String),
    SavedThread(String),
}

pub(super) fn parse_chat_target(raw: &str) -> Option<ChatTarget> {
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
pub(super) fn thread_id_matches_ref(thread_id: &str, raw_ref: &str) -> bool {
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
pub(super) fn acp_session_matches_ref(
    session_id: &str,
    linked_tid: Option<&str>,
    raw_ref: &str,
) -> bool {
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

pub(super) fn qt_to_serde(value: &QtValue) -> Value {
    let raw = qt_to_json(value, JsonFormat::Compact);
    serde_json::from_str(&raw).unwrap_or(Value::Null)
}

pub(super) fn is_notes_project_label(project: &str) -> bool {
    let trimmed = project.trim();
    trimmed.is_empty()
        || trimmed.eq_ignore_ascii_case("notes")
        || trimmed.eq_ignore_ascii_case("notatki")
        || trimmed.eq_ignore_ascii_case("notizen")
}

pub(super) fn first_line_trimmed(text: &str, max_chars: usize) -> String {
    let line = text
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or_default();
    line.chars().take(max_chars).collect()
}

pub(super) fn current_utc_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(0))
}

pub(super) fn dispatch_backend_json<R: Runtime>(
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

pub(super) fn load_saved_threads<R: Runtime>(app: &AppHandle<R>) -> Vec<AgentThread> {
    read_saved_threads(app).unwrap_or_default()
}

/// The open notebook's threads; `None` when they cannot be read now (App Lock is engaged).
pub(super) fn read_saved_threads<R: Runtime>(app: &AppHandle<R>) -> Option<Vec<AgentThread>> {
    let state = app.try_state::<Mutex<AppBackend>>()?;
    let mut backend = state.lock().unwrap_or_else(|e| e.into_inner());
    let val = backend.dispatch("agents.list", json!({})).ok()?;
    serde_json::from_value::<AgentsListResult>(val)
        .map(|r| r.threads)
        .ok()
}

pub(super) fn resolve_project_slug_for_thread<R: Runtime>(
    app: &AppHandle<R>,
    thread: &AgentThread,
) -> String {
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
pub(super) fn resolve_code_project<R: Runtime>(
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
