//! Desktop host snapshot builders and Markdown transcript formatting.

use std::collections::HashSet;

use brulion_acp::appchats::{
    MAX_LIVE_TEXT_CHARS, MAX_LIVE_THOUGHTS_CHARS, RemoteChat, RemoteChatChoice, RemoteChatDetail,
    RemoteChatOption, RemoteChatQuestion, RemoteChatStep, RemoteChatTool, keep_end,
};
use brulion_acp::isotime::iso_ms;
use brulion_app_shell::{AgentMessageRole, AgentThread, AgentThreadState};
use brulion_chat::{Role as ChatRole, format_message};
use serde_json::Value;
use tauri::{AppHandle, Runtime};

use super::paths::*;
use crate::acp_agents::{AcpLiveSessionSnapshot, AcpMessageDto};

pub(super) fn acp_session_state(session: &AcpLiveSessionSnapshot) -> &'static str {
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

pub(super) fn acp_session_title(session: &AcpLiveSessionSnapshot) -> String {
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

pub(super) fn acp_session_status_line(session: &AcpLiveSessionSnapshot) -> String {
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

pub(super) fn unmirrored_completed_acp_messages<'a>(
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

pub(super) fn count_merged_completed_messages(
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

pub(super) fn build_acp_remote_chat(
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

pub(super) fn build_acp_remote_detail(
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

pub(super) fn build_saved_thread_question(thread: &AgentThread) -> RemoteChatQuestion {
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

pub(super) fn saved_thread_partner(thread: &AgentThread) -> String {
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

pub(super) fn build_saved_thread_remote_chat<R: Runtime>(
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

pub(super) fn build_saved_thread_remote_detail(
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

pub(super) fn format_acp_session_markdown(session: &AcpLiveSessionSnapshot) -> String {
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

pub(super) fn format_saved_thread_markdown<R: Runtime>(
    app: &AppHandle<R>,
    thread: &AgentThread,
) -> String {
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
pub(super) fn format_merged_acp_and_saved_markdown<R: Runtime>(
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

pub(super) fn chat_sort_rank(state: &str) -> u8 {
    match state {
        "asking" => 0,
        "running" | "queued" => 1,
        "failed" => 2,
        _ => 3,
    }
}
