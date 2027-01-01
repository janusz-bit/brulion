//! Desktop host IPC handlers for listing, reading, controlling, and renaming chats.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Mutex;

use brulion_acp::appchats::{
    MAX_MESSAGE_ID_CHARS, MAX_REMOTE_CHATS, MIN_MESSAGE_ID_CHARS, RemoteChat, RemoteChatDetail,
    RemoteChatPartner, RemoteChats, is_message_id,
};
use brulion_app_shell::{AgentMessageRole, AgentMode, AgentThread};
use brulion_ipc::protocol::control_error;
use brulion_qtjson::Value as QtValue;
use serde_json::{Value, json};
use tauri::{AppHandle, Manager, Runtime};

use super::host_format::*;
use super::host_start_send::host_chat_send;
use super::links::*;
use super::orchestrator::acp_thread_set_notes_access_blocking;
use super::paths::*;
use crate::acp_agents::{AcpAgentsRuntime, bump_chat_live_revision, chat_live_revision};
use crate::ai::{AiChatMessageInput, AiStreamRuntime, AiStreamSendArgs, ai_send_message_stream};
use crate::asked_once::{AskedKey, AskedOnce};
use crate::backend::AppBackend;
use crate::code_mode::CodeModeRuntime;
use crate::paths::AiProviderKind;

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

fn read_thread_plugin_overrides<R: Runtime>(
    app: &AppHandle<R>,
    thread_id: &str,
) -> (
    Option<String>,
    std::collections::BTreeMap<String, bool>,
    Option<bool>,
) {
    load_saved_threads(app)
        .into_iter()
        .find(|t| t.id == thread_id)
        .map(|t| (t.preset_id, t.switched_tools, t.notes_access))
        .unwrap_or_default()
}

pub(super) fn spawn_builtin_ai_turn<R: Runtime>(
    app: AppHandle<R>,
    thread_id: String,
    stream_id: String,
    history: Vec<AiChatMessageInput>,
    mode: String,
    model_override: Option<String>,
    wake_parent: Option<String>,
) {
    tauri::async_runtime::spawn(async move {
        let (thread_preset_id, thread_switched_tools, thread_notes_access) =
            read_thread_plugin_overrides(&app, &thread_id);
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
                preset_id: thread_preset_id,
                switched_tools: thread_switched_tools,
                notes_access: thread_notes_access,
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
                        "pluginEvents": (!final_dto.plugin_events.is_empty()).then_some(final_dto.plugin_events),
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

pub(super) fn start_builtin_ai_followup<R: Runtime>(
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

pub(super) fn desktop_has_ai_provider<R: Runtime>(app: &AppHandle<R>) -> bool {
    app.try_state::<Mutex<AppBackend>>().is_some_and(|st| {
        st.lock()
            .unwrap_or_else(|e| e.into_inner())
            .ai_config()
            .provider
            != AiProviderKind::None
    })
}

pub(super) fn validate_remote_worktree_dir(
    project_root: &str,
    requested_worktree: &str,
) -> Option<String> {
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
pub(super) fn once_per_id<R: Runtime>(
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

pub(super) fn parse_chat_option_bool(raw: &str) -> Option<bool> {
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
