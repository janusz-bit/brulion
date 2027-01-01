//! AI agent thread listing, sending, forking, renaming, deletion, and turn recording.

use brulion_dates::clock_time;
use serde_json::Value as JsonValue;

use crate::methods::rpc_method;
use crate::protocol::{
    AgentApprovalDecisionKind, AgentMessage, AgentMessageRole, AgentMode, AgentPlanStepStatus,
    AgentThread, AgentThreadState, AgentsDeleteParams, AgentsDeleteResult, AgentsForkParams,
    AgentsListResult, AgentsRecordTurnParams, AgentsRenameParams, AgentsSendParams,
    AgentsSendResult, CodeProjectSummary, ProjectsListResult, RpcError, ShellEvent, UiLanguage,
};

use super::*;

/// Applies `AgentsRecordTurnParams` mutations to `thread`, returning any withdrawn user message ID.
pub(super) fn apply_record_turn_to_thread(
    thread: &mut AgentThread,
    params: AgentsRecordTurnParams,
    now_ms: i64,
    now_label: String,
    next_msg_id: &mut impl FnMut() -> String,
) -> Option<String> {
    if let Some(title) = AppShell::non_empty_trimmed(params.title) {
        thread.title = title.chars().take(80).collect();
    }
    if let Some(project) = AppShell::non_empty_trimmed(params.project) {
        thread.project = project;
    }
    if let Some(m) = AppShell::non_empty_trimmed(params.model) {
        thread.model = m;
    }
    if let Some(mode) = params.mode {
        thread.mode = mode;
    }
    if let Some(notes_access) = params.notes_access {
        thread.notes_access = Some(notes_access);
    }
    AppShell::apply_opt_trimmed(&mut thread.acp_agent_id, params.acp_agent_id);
    AppShell::apply_opt_trimmed(&mut thread.acp_session_id, params.acp_session_id);
    AppShell::apply_opt_trimmed(&mut thread.worktree_path, params.worktree_path);
    AppShell::apply_opt_trimmed(&mut thread.branch, params.branch);
    AppShell::apply_opt_trimmed(&mut thread.env_mode, params.env_mode);
    AppShell::apply_opt_trimmed(&mut thread.target_device_id, params.target_device_id);
    AppShell::apply_opt_trimmed(&mut thread.parent_thread_id, params.parent_thread_id);
    AppShell::apply_opt_trimmed(
        &mut thread.fork_from_message_id,
        params.fork_from_message_id,
    );
    AppShell::apply_opt_trimmed(&mut thread.branch_label, params.branch_label);
    AppShell::apply_opt_trimmed(&mut thread.preset_id, params.preset_id);
    for (k, v) in params.switched_tools {
        if !k.trim().is_empty() {
            thread.switched_tools.insert(k, v);
        }
    }

    let withdrawn = params.withdraw_message_id.filter(|id| {
        thread
            .messages
            .iter()
            .find(|m| m.id == *id)
            .is_some_and(|m| m.role == AgentMessageRole::User)
    });
    if let Some(id) = &withdrawn {
        thread.messages.retain(|m| m.id != *id);
    }

    let user_text = params.user_message.filter(|s| !s.trim().is_empty());
    let has_assistant_payload = params
        .assistant_message
        .as_deref()
        .is_some_and(|s| !s.trim().is_empty())
        || params.proposed_changes.is_some()
        || params.question.is_some()
        || params.drawings.is_some()
        || params
            .plugin_events
            .as_ref()
            .is_some_and(|ev| !ev.is_empty());

    if let Some(user_text) = user_text {
        thread.messages.push(AgentMessage {
            id: next_msg_id(),
            role: AgentMessageRole::User,
            text: user_text,
            timestamp: now_label.clone(),
            thinking: None,
            work_log: None,
            plan: None,
            approval: None,
            changed_files: None,
            proposed_changes: None,
            question: None,
            drawings: None,
            plugin_events: None,
        });
    }
    if has_assistant_payload {
        let proposed = params.proposed_changes;
        if let Some(ref changes) = proposed {
            thread.changed_files_count = thread.changed_files_count.max(changes.len());
        }
        let plugin_events = params.plugin_events.filter(|ev| !ev.is_empty());
        thread.messages.push(AgentMessage {
            id: next_msg_id(),
            role: AgentMessageRole::Assistant,
            text: params.assistant_message.unwrap_or_default(),
            timestamp: now_label.clone(),
            thinking: params.thinking.filter(|s| !s.trim().is_empty()),
            work_log: params.work_log.filter(|s| !s.trim().is_empty()),
            plan: None,
            approval: None,
            changed_files: params.changed_files,
            proposed_changes: proposed,
            question: params.question,
            drawings: params.drawings,
            plugin_events,
        });
    }
    if let Some(upd) = params.change_status_update {
        for msg in &mut thread.messages {
            if msg.id == upd.message_id
                && let Some(changes) = msg.proposed_changes.as_mut()
            {
                for ch in changes.iter_mut() {
                    if ch.id == upd.change_id {
                        ch.status = upd.status.clone();
                    }
                }
            }
        }
    }
    if let Some(ans) = params.question_answer_update {
        for msg in &mut thread.messages {
            if msg.id == ans.message_id
                && let Some(q) = msg.question.as_mut()
            {
                q.selected_option_id = ans.option_id.clone();
                q.custom_answer = ans.custom_answer.clone();
            }
        }
    }
    thread.updated_ago = now_label;
    thread.updated_at_ms = now_ms;
    thread.state = AgentThreadState::Idle;
    withdrawn
}

impl AppShell {
    /// Register a code project summary surfaced by `projects.list`.
    pub fn register_project(&mut self, project: CodeProjectSummary) {
        if let Some(existing) = self.projects.iter_mut().find(|p| p.id == project.id) {
            *existing = project;
        } else {
            self.projects.push(project);
        }
    }

    pub(super) fn agents_list(&self) -> AgentsListResult {
        let (waiting_count, running_count) = self.agent_counts();
        AgentsListResult {
            threads: self.agent_threads.clone(),
            waiting_count,
            running_count,
            devices: self.linked_devices.clone(),
        }
    }

    pub(super) fn default_agent_project(&self, mode: AgentMode) -> String {
        let localized_notes = || match self.settings.language {
            UiLanguage::Pl => "Notatki".to_string(),
            UiLanguage::En => "Notes".to_string(),
            UiLanguage::De => "Notizen".to_string(),
        };
        if mode == AgentMode::Notes {
            localized_notes()
        } else {
            self.open
                .as_ref()
                .map(|o| o.name.clone())
                .filter(|n| !n.trim().is_empty())
                .unwrap_or_else(localized_notes)
        }
    }

    pub(super) fn non_empty_trimmed(value: Option<String>) -> Option<String> {
        value.and_then(|raw| {
            let trimmed = raw.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_owned())
        })
    }

    pub(super) fn apply_opt_trimmed(target: &mut Option<String>, incoming: Option<String>) {
        if let Some(raw) = incoming {
            let trimmed = raw.trim();
            *target = (!trimmed.is_empty()).then(|| trimmed.to_owned());
        }
    }

    pub(super) fn agents_send(&mut self, params: AgentsSendParams) -> AgentsSendResult {
        let now_ms = self.clock.now_utc_ms();
        let now_label = clock_time(self.clock.now_local().time());
        let existing_pos = params
            .thread_id
            .as_deref()
            .and_then(|id| self.agent_threads.iter().position(|t| t.id == id));

        let pos = match existing_pos {
            Some(idx) => {
                let thread = &mut self.agent_threads[idx];
                if let Some(project) = Self::non_empty_trimmed(params.project) {
                    thread.project = project;
                }
                if let Some(model) = Self::non_empty_trimmed(params.model) {
                    thread.model = model;
                }
                if let Some(mode) = params.mode {
                    thread.mode = mode;
                }
                if let Some(notes_access) = params.notes_access {
                    thread.notes_access = Some(notes_access);
                }
                Self::apply_opt_trimmed(&mut thread.branch, params.branch);
                Self::apply_opt_trimmed(&mut thread.acp_agent_id, params.acp_agent_id);
                Self::apply_opt_trimmed(&mut thread.acp_session_id, params.acp_session_id);
                Self::apply_opt_trimmed(&mut thread.worktree_path, params.worktree_path);
                Self::apply_opt_trimmed(&mut thread.env_mode, params.env_mode);
                Self::apply_opt_trimmed(&mut thread.target_device_id, params.target_device_id);
                Self::apply_opt_trimmed(&mut thread.preset_id, params.preset_id);
                for (k, v) in params.switched_tools {
                    if !k.trim().is_empty() {
                        thread.switched_tools.insert(k, v);
                    }
                }
                idx
            }
            None => {
                let id = self.next_thread_id();
                let raw_title = params
                    .message
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or(match self.settings.language {
                        UiLanguage::Pl => "Nowy wątek",
                        UiLanguage::En => "New thread",
                        UiLanguage::De => "Neuer Thread",
                    });
                let title: String = raw_title.chars().take(48).collect();
                let mode = params.mode.unwrap_or(AgentMode::Notes);
                let project = Self::non_empty_trimmed(params.project)
                    .unwrap_or_else(|| self.default_agent_project(mode));
                let notes_access = params
                    .notes_access
                    .or_else(|| (mode == AgentMode::Notes).then_some(true));
                self.agent_threads.insert(
                    0,
                    AgentThread {
                        id,
                        title,
                        project,
                        branch: Self::non_empty_trimmed(params.branch),
                        model: Self::non_empty_trimmed(params.model)
                            .unwrap_or_else(|| "local-shell".to_string()),
                        mode,
                        state: AgentThreadState::Idle,
                        updated_ago: now_label.clone(),
                        unread: Some(false),
                        changed_files_count: 0,
                        messages: Vec::new(),
                        parent_thread_id: None,
                        fork_from_message_id: None,
                        branch_label: None,
                        updated_at_ms: now_ms,
                        notes_access,
                        acp_agent_id: Self::non_empty_trimmed(params.acp_agent_id),
                        acp_session_id: Self::non_empty_trimmed(params.acp_session_id),
                        worktree_path: Self::non_empty_trimmed(params.worktree_path),
                        env_mode: Self::non_empty_trimmed(params.env_mode),
                        target_device_id: Self::non_empty_trimmed(params.target_device_id),
                        preset_id: Self::non_empty_trimmed(params.preset_id),
                        switched_tools: params
                            .switched_tools
                            .into_iter()
                            .filter(|(k, _)| !k.trim().is_empty())
                            .collect(),
                    },
                );
                0
            }
        };

        if let Some(decision) = params.approval_decision {
            let reply_id = self.next_message_id();
            let lang = self.settings.language;
            let thread = &mut self.agent_threads[pos];
            for msg in &mut thread.messages {
                if let Some(appr) = msg.approval.as_mut()
                    && appr.id == decision.approval_id
                {
                    appr.resolved = Some(decision.decision);
                    if let Some(plan) = msg.plan.as_mut() {
                        for step in plan {
                            if step.status == AgentPlanStepStatus::Waiting {
                                step.status =
                                    if decision.decision == AgentApprovalDecisionKind::Reject {
                                        AgentPlanStepStatus::Failed
                                    } else {
                                        AgentPlanStepStatus::Done
                                    };
                            }
                        }
                    }
                }
            }
            thread.state = AgentThreadState::Idle;
            thread.unread = Some(false);
            thread.updated_ago = now_label.clone();
            thread.updated_at_ms = now_ms;
            thread.messages.push(AgentMessage {
                id: reply_id,
                role: AgentMessageRole::Assistant,
                text: match (decision.decision, lang) {
                    (AgentApprovalDecisionKind::Reject, UiLanguage::Pl) => {
                        "Zatrzymano operację zgodnie z decyzją użytkownika."
                    }
                    (AgentApprovalDecisionKind::Reject, UiLanguage::De) => {
                        "Vorgang gemäß Benutzerentscheidung gestoppt."
                    }
                    (AgentApprovalDecisionKind::Reject, UiLanguage::En) => {
                        "Stopped operation per user decision."
                    }
                    (_, UiLanguage::Pl) => "Zatwierdzono decyzję w lokalnej sesji.",
                    (_, UiLanguage::De) => "Entscheidung in der lokalen Sitzung bestätigt.",
                    (_, UiLanguage::En) => "Decision recorded in local session.",
                }
                .to_string(),
                timestamp: now_label,
                thinking: None,
                work_log: None,
                plan: None,
                approval: None,
                changed_files: None,
                proposed_changes: None,
                question: None,
                drawings: None,
                plugin_events: None,
            });
        } else if let Some(raw_text) = params.message.as_deref()
            && !raw_text.trim().is_empty()
        {
            let text = raw_text.trim().to_string();
            let user_msg_id = self.next_message_id();
            let assistant_msg_id = self.next_message_id();
            let lang = self.settings.language;
            let page_count = self
                .open
                .as_ref()
                .map_or(0, |o| o.vault.markdown_files().len());
            let thread = &mut self.agent_threads[pos];
            thread.messages.push(AgentMessage {
                id: user_msg_id,
                role: AgentMessageRole::User,
                text: text.clone(),
                timestamp: now_label.clone(),
                thinking: None,
                work_log: None,
                plan: None,
                approval: None,
                changed_files: None,
                proposed_changes: None,
                question: None,
                drawings: None,
                plugin_events: None,
            });
            let reply_text = match lang {
                UiLanguage::Pl => format!(
                    "Zapisano wiadomość w wątku „{}” (tryb lokalny, {page_count} stron w notesie; brak zewnętrznego dostawcy AI).",
                    thread.project
                ),
                UiLanguage::En => format!(
                    "Recorded message in \"{}\" (local offline shell, {page_count} notes indexed; no external AI provider configured).",
                    thread.project
                ),
                UiLanguage::De => format!(
                    "Nachricht in „{}“ gespeichert (lokaler Offline-Modus, {page_count} Notizen; kein externer KI-Anbieter konfiguriert).",
                    thread.project
                ),
            };
            thread.messages.push(AgentMessage {
                id: assistant_msg_id,
                role: AgentMessageRole::Assistant,
                text: reply_text,
                timestamp: now_label.clone(),
                thinking: None,
                work_log: None,
                plan: None,
                approval: None,
                changed_files: None,
                proposed_changes: None,
                question: None,
                drawings: None,
                plugin_events: None,
            });
            thread.state = AgentThreadState::Idle;
            thread.unread = Some(false);
            thread.updated_ago = now_label;
            thread.updated_at_ms = now_ms;
        } else if existing_pos.is_some() {
            let thread = &mut self.agent_threads[pos];
            thread.updated_ago = now_label;
            thread.updated_at_ms = now_ms;
        }

        let thread_snapshot = self.agent_threads[pos].clone();
        let thread_snapshot = self.persist_agent_thread(&thread_snapshot);
        let (waiting_count, running_count) = self.agent_counts();
        self.emit(ShellEvent::AgentStatus {
            thread_id: thread_snapshot.id.clone(),
            state: thread_snapshot.state,
            waiting_count,
            running_count,
        });
        AgentsSendResult {
            thread: thread_snapshot,
        }
    }

    pub(super) fn agents_fork(
        &mut self,
        params: AgentsForkParams,
    ) -> Result<AgentsSendResult, RpcError> {
        let Some(src) = self
            .agent_threads
            .iter()
            .find(|t| t.id == params.thread_id)
            .cloned()
        else {
            return Err(RpcError::not_found(format!(
                "Agent thread not found: {}",
                params.thread_id
            )));
        };

        let messages = if let Some(msg_id) = params.from_message_id.as_deref() {
            if let Some(idx) = src.messages.iter().position(|m| m.id == msg_id) {
                src.messages[..=idx].to_vec()
            } else {
                src.messages.clone()
            }
        } else {
            src.messages.clone()
        };

        let now_ms = self.clock.now_utc_ms();
        let now_label = clock_time(self.clock.now_local().time());
        let id = self.next_thread_id();
        let title = params
            .title
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| format!("{} (fork)", src.title));

        let forked = AgentThread {
            id,
            title,
            project: src.project.clone(),
            branch: src.branch.clone(),
            model: src.model.clone(),
            mode: src.mode,
            state: AgentThreadState::Idle,
            updated_ago: now_label,
            unread: Some(false),
            changed_files_count: src.changed_files_count,
            messages,
            parent_thread_id: Some(src.id.clone()),
            fork_from_message_id: params.from_message_id,
            branch_label: Some(src.title),
            updated_at_ms: now_ms,
            notes_access: src.notes_access,
            acp_agent_id: src.acp_agent_id.clone(),
            acp_session_id: src.acp_session_id.clone(),
            worktree_path: src.worktree_path.clone(),
            env_mode: src.env_mode.clone(),
            target_device_id: src.target_device_id.clone(),
            preset_id: src.preset_id.clone(),
            switched_tools: src.switched_tools.clone(),
        };
        self.agent_threads.insert(0, forked.clone());
        let forked = self.persist_agent_thread(&forked);
        Ok(AgentsSendResult { thread: forked })
    }

    pub(super) fn agents_rename(
        &mut self,
        params: AgentsRenameParams,
    ) -> Result<AgentsSendResult, RpcError> {
        let trimmed = params.title.trim();
        if trimmed.is_empty() {
            return Err(RpcError::invalid_params("Thread title cannot be empty"));
        }
        let Some(thread) = self
            .agent_threads
            .iter_mut()
            .find(|t| t.id == params.thread_id)
        else {
            return Err(RpcError::not_found(format!(
                "Agent thread not found: {}",
                params.thread_id
            )));
        };
        thread.title = trimmed.chars().take(80).collect();
        thread.updated_at_ms = self.clock.now_utc_ms();
        let snapshot = thread.clone();
        let snapshot = self.persist_agent_thread(&snapshot);
        Ok(AgentsSendResult { thread: snapshot })
    }

    pub(super) fn agents_delete(&mut self, params: AgentsDeleteParams) -> AgentsDeleteResult {
        let before = self.agent_threads.len();
        self.agent_threads.retain(|t| t.id != params.thread_id);
        let deleted = self.agent_threads.len() != before;
        if deleted {
            self.delete_persisted_agent_thread(&params.thread_id);
        }
        AgentsDeleteResult {
            deleted,
            thread_id: params.thread_id,
        }
    }

    pub(super) fn agents_record_turn(
        &mut self,
        params: AgentsRecordTurnParams,
    ) -> AgentsSendResult {
        let now_ms = self.clock.now_utc_ms();
        let now_label = clock_time(self.clock.now_local().time());
        let existing_pos = params
            .thread_id
            .as_deref()
            .and_then(|id| self.agent_threads.iter().position(|t| t.id == id));

        let pos = match existing_pos {
            Some(idx) => idx,
            None => {
                let id = Self::non_empty_trimmed(params.thread_id.clone())
                    .unwrap_or_else(|| self.next_thread_id());
                let explicit_title = Self::non_empty_trimmed(params.title.clone());
                let title: String = if let Some(explicit) = explicit_title {
                    explicit.chars().take(80).collect()
                } else {
                    params
                        .user_message
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .unwrap_or("AI Chat")
                        .chars()
                        .take(60)
                        .collect()
                };
                let mode = params.mode.unwrap_or(AgentMode::Notes);
                let project = Self::non_empty_trimmed(params.project.clone())
                    .unwrap_or_else(|| self.default_agent_project(mode));
                let notes_access = params
                    .notes_access
                    .or_else(|| (mode == AgentMode::Notes).then_some(true));
                self.agent_threads.insert(
                    0,
                    AgentThread {
                        id,
                        title,
                        project,
                        branch: Self::non_empty_trimmed(params.branch.clone()),
                        model: Self::non_empty_trimmed(params.model.clone())
                            .unwrap_or_else(|| "ai".to_string()),
                        mode,
                        state: AgentThreadState::Idle,
                        updated_ago: now_label.clone(),
                        unread: Some(false),
                        changed_files_count: 0,
                        messages: Vec::new(),
                        parent_thread_id: Self::non_empty_trimmed(params.parent_thread_id.clone()),
                        fork_from_message_id: Self::non_empty_trimmed(
                            params.fork_from_message_id.clone(),
                        ),
                        branch_label: Self::non_empty_trimmed(params.branch_label.clone()),
                        updated_at_ms: now_ms,
                        notes_access,
                        acp_agent_id: Self::non_empty_trimmed(params.acp_agent_id.clone()),
                        acp_session_id: Self::non_empty_trimmed(params.acp_session_id.clone()),
                        worktree_path: Self::non_empty_trimmed(params.worktree_path.clone()),
                        env_mode: Self::non_empty_trimmed(params.env_mode.clone()),
                        target_device_id: Self::non_empty_trimmed(params.target_device_id.clone()),
                        preset_id: Self::non_empty_trimmed(params.preset_id.clone()),
                        switched_tools: params
                            .switched_tools
                            .iter()
                            .filter(|(k, _)| !k.trim().is_empty())
                            .map(|(k, v)| (k.clone(), *v))
                            .collect(),
                    },
                );
                0
            }
        };

        let mut next_ids: Vec<String> = Vec::new();
        let needs_user = params
            .user_message
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty());
        let needs_assistant = params
            .assistant_message
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty())
            || params.proposed_changes.is_some()
            || params.question.is_some()
            || params.drawings.is_some()
            || params
                .plugin_events
                .as_ref()
                .is_some_and(|ev| !ev.is_empty());
        if needs_user {
            next_ids.push(self.next_message_id());
        }
        if needs_assistant {
            next_ids.push(self.next_message_id());
        }
        let mut id_iter = next_ids.into_iter();
        let mut next_msg_id = || id_iter.next().unwrap_or_default();

        let withdrawn = apply_record_turn_to_thread(
            &mut self.agent_threads[pos],
            params,
            now_ms,
            now_label,
            &mut next_msg_id,
        );
        let snapshot = self.agent_threads[pos].clone();
        let snapshot = self.persist_agent_thread_without(&snapshot, withdrawn.as_deref());
        AgentsSendResult { thread: snapshot }
    }

    pub(super) fn agent_counts(&self) -> (usize, usize) {
        let waiting = self
            .agent_threads
            .iter()
            .filter(|t| t.state == AgentThreadState::Waiting)
            .count();
        let running = self
            .agent_threads
            .iter()
            .filter(|t| t.state == AgentThreadState::Working)
            .count();
        (waiting, running)
    }

    pub(super) fn dispatch_agents(
        &mut self,
        method: &str,
        params: JsonValue,
    ) -> Result<JsonValue, RpcError> {
        match method {
            "agents.list" => reply::<rpc_method::AgentsList>(method, self.agents_list()),
            "agents.send" => {
                let p: AgentsSendParams =
                    parse_optional_params::<rpc_method::AgentsSend>(method, params)?;
                reply::<rpc_method::AgentsSend>(method, self.agents_send(p))
            }
            "agents.fork" => {
                let p: AgentsForkParams = parse_params::<rpc_method::AgentsFork>(method, params)?;
                reply::<rpc_method::AgentsFork>(method, self.agents_fork(p)?)
            }
            "agents.rename" => {
                let p: AgentsRenameParams =
                    parse_params::<rpc_method::AgentsRename>(method, params)?;
                reply::<rpc_method::AgentsRename>(method, self.agents_rename(p)?)
            }
            "agents.delete" => {
                let p: AgentsDeleteParams =
                    parse_params::<rpc_method::AgentsDelete>(method, params)?;
                reply::<rpc_method::AgentsDelete>(method, self.agents_delete(p))
            }
            "agents.recordTurn" => {
                let p: AgentsRecordTurnParams =
                    parse_params::<rpc_method::AgentsRecordTurn>(method, params)?;
                reply::<rpc_method::AgentsRecordTurn>(method, self.agents_record_turn(p))
            }
            "projects.list" => reply::<rpc_method::ProjectsList>(
                method,
                ProjectsListResult {
                    projects: self.projects.clone(),
                },
            ),
            _ => Err(RpcError::unknown_method(method)),
        }
    }
}
