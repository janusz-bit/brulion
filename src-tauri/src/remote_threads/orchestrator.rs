//! ACP-first thread orchestration Tauri commands (`acp_thread_*`).

use std::collections::{BTreeMap, HashSet};
use std::path::Path;

use brulion_acp::{default_scratch_root, default_worktrees_root};
use brulion_app_shell::AgentMode;
use serde_json::{Value, json};
use tauri::{AppHandle, Manager, Runtime};

use super::dto::*;
use super::links::*;
use super::orchestrator_workspace::*;
use super::paths::*;
use crate::acp_agents::{AcpAgentsRuntime, AcpPromptPicture, LocalAcpSessionStartSpec};
use crate::acp_delivery::Ticket;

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
pub(super) fn delivery_ticket(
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
pub(super) fn acp_thread_send_blocking<R: Runtime>(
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
            thread_id: saved_latest
                .map(|t| t.id.clone())
                .or_else(|| trimmed_tid.clone()),
            preset_id: saved_latest.and_then(|t| t.preset_id.clone()),
            switched_tools: saved_latest
                .map(|t| t.switched_tools.clone())
                .unwrap_or_default(),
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

pub(super) fn acp_thread_set_notes_access_blocking<R: Runtime>(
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
                    thread_id: Some(trimmed_tid.to_owned()),
                    preset_id: latest_saved.preset_id.clone(),
                    switched_tools: latest_saved.switched_tools.clone(),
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
pub(super) fn acp_thread_delegate_blocking<R: Runtime>(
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
            thread_id: None,
            preset_id: None,
            switched_tools: BTreeMap::new(),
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
