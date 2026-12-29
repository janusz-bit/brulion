//! Desktop host IPC handlers for starting threads, sending messages, and picture attachments.

use std::collections::HashSet;
use std::path::Path;
use std::sync::Mutex;

use brulion_acp::appchats::{
    CHAT_PICTURE_TOKEN_CHARS, RemotePicture, chat_picture_file_name, is_chat_picture_path,
    remote_picture_mime, remote_pictures_from_json, with_chat_pictures,
};
use brulion_acp::{default_scratch_root, default_worktrees_root};
use brulion_app_shell::{AgentMode, AgentThread};
use brulion_ipc::protocol::control_error;
use brulion_qt::{base64, percent_encoded};
use brulion_qtjson::parse as parse_qt_json;
use serde_json::{Value, json};
use tauri::{AppHandle, Manager, Runtime};

use super::BAD_PICTURES;
use super::host_chat::*;
use super::host_format::*;
use super::links::*;
use super::orchestrator::{acp_thread_delegate_blocking, acp_thread_send_blocking};
use super::orchestrator_workspace::*;
use super::paths::*;
use crate::acp_agents::{
    AcpAgentsRuntime, AcpPromptPicture, LocalAcpSessionStartSpec, bump_chat_live_revision,
};
use crate::ai::{AiChatMessageInput, AiStreamRuntime};
use crate::backend::AppBackend;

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

pub(super) fn start_chat<R: Runtime>(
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
pub(super) fn chat_pictures_of(params: &Value) -> Result<Vec<RemotePicture>, (String, String)> {
    let Some(value) = params.get("pictures").filter(|v| !v.is_null()) else {
        return Ok(Vec::new());
    };
    let refused = |why: String| (BAD_PICTURES.to_owned(), why);
    let bytes = serde_json::to_vec(value).map_err(|e| refused(e.to_string()))?;
    let value = parse_qt_json(&bytes).map_err(|_| refused("pictures is a list".to_owned()))?;
    remote_pictures_from_json(&value).map_err(refused)
}

/// A message's picture kept in the notebook: where, and what goes to an AI agent with the prompt.
pub(super) struct KeptPicture {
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
pub(super) fn keep_chat_pictures<R: Runtime>(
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
pub(super) fn message_with_pictures(
    text: &str,
    kept: Vec<KeptPicture>,
) -> (String, Vec<AcpPromptPicture>) {
    let paths: Vec<&str> = kept.iter().map(|k| k.path.as_str()).collect();
    let text = with_chat_pictures(text, &paths);
    (text, kept.into_iter().map(|k| k.prompt).collect())
}

pub(super) fn is_explicit_acp_thread(thread: &AgentThread) -> bool {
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

pub(super) fn is_acp_or_code_thread(thread: &AgentThread) -> bool {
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

pub(super) fn send_chat<R: Runtime>(
    app: &AppHandle<R>,
    params: &Value,
) -> Result<Value, (String, String)> {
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
