//! Stage 4 ACP plugin hooks: untrusted-fenced `prompt-sections`, `agent/pre-step`,
//! veto-only fail-closed `tools/pre-execute` on `PermissionAsked`, bounded `agent/turn-stopping`,
//! and redacted `pluginAudit` transcript event emission/persistence.

use std::sync::Mutex;

use tauri::{AppHandle, Manager, Runtime};

use super::current_utc_ms;
use super::dto::{AcpApprovalRequestDto, AcpEventDto};
use super::session::{SessionThreadCtx, TurnTracker, emit_and_buffer_event};

/// Converts a raw [`brulion_wasm_plugins::MiddlewareAuditEvent`] into a redacted
/// [`brulion_app_shell::PluginTranscriptEventDto`] (`brulion_log::redact` applied).
pub(super) fn middleware_event_to_transcript_dto(
    ev: &brulion_wasm_plugins::MiddlewareAuditEvent,
) -> brulion_app_shell::PluginTranscriptEventDto {
    let scrubbed = brulion_log::redact(&ev.summary);
    brulion_app_shell::PluginTranscriptEventDto {
        plugin_id: ev.plugin_id.clone(),
        generation: ev.generation,
        stage: ev.stage.clone(),
        outcome: ev.outcome.clone(),
        summary: brulion_wasm_plugins::sanitize_audit_summary(&scrubbed),
        tool_name: ev.tool_name.clone(),
        elapsed_ms: ev.elapsed_ms,
        timestamp_ms: current_utc_ms(),
    }
}

/// Emits a redacted `AcpEventDto { kind: "pluginAudit", .. }` and appends it to `tracker.plugin_events`.
pub(super) fn emit_plugin_audit_event<R: Runtime>(
    ctx: &SessionThreadCtx<R>,
    tracker: &mut TurnTracker,
    turn_id: Option<String>,
    ev: &brulion_wasm_plugins::MiddlewareAuditEvent,
) {
    let dto = middleware_event_to_transcript_dto(ev);
    let msg = format!(
        "[{}] {} ({}): {}",
        dto.plugin_id, dto.stage, dto.outcome, dto.summary
    );
    tracker.plugin_events.push(dto.clone());
    let event = AcpEventDto {
        session_id: ctx.session_id.clone(),
        kind: "pluginAudit".to_owned(),
        turn_id,
        text: None,
        delta: None,
        thoughts: None,
        status: None,
        message: Some(msg),
        stop_reason: None,
        error: None,
        approval: None,
        session_info: None,
        activity: None,
        plugin_event: Some(dto),
        timestamp_ms: current_utc_ms(),
    };
    emit_and_buffer_event(&ctx.app, &ctx.snapshot, event);
}

fn read_acp_plugin_host_context<R: Runtime>(
    app: &AppHandle<R>,
) -> Option<(crate::extensions_vm::VmNotebook, bool, String)> {
    let backend_state = app.try_state::<Mutex<crate::backend::AppBackend>>()?;
    let backend = backend_state.lock().unwrap_or_else(|e| e.into_inner());
    if backend.is_locked() {
        return None;
    }
    let notebook = crate::extensions_vm::VmNotebook::of_backend(&backend)?;
    let restricted = backend.is_restricted_mode()
        || app
            .try_state::<crate::extensions_vm::ExtensionsVmRuntime>()
            .is_some_and(|vm| vm.feed().is_restricted());
    let lang = format!("{:?}", backend.settings_snapshot().language).to_ascii_lowercase();
    Some((notebook, restricted, lang))
}

/// Collects untrusted-fenced `prompt-sections` and runs `agent/pre-step` middleware before
/// dispatching an ACP prompt turn.
///
/// Invariant: returns purely advisory untrusted-fenced blocks; NEVER modifies or drops the user's
/// prompt or elevates `notes_access`.
pub(super) fn collect_acp_turn_plugin_context<R: Runtime>(
    ctx: &SessionThreadCtx<R>,
    tracker: &mut TurnTracker,
    turn_id: &str,
    user_prompt: &str,
    mode: &str,
) -> Vec<String> {
    let Some(vm) = ctx
        .app
        .try_state::<crate::extensions_vm::ExtensionsVmRuntime>()
    else {
        return Vec::new();
    };
    let Some((notebook, restricted_mode, language)) = read_acp_plugin_host_context(&ctx.app) else {
        return Vec::new();
    };
    let project = ctx
        .snapshot
        .lock()
        .map(|g| g.project.clone())
        .unwrap_or_default();
    let thread_id = ctx
        .thread_id
        .clone()
        .unwrap_or_else(|| ctx.session_id.clone());

    let mut blocks = Vec::new();
    let mut prompt_sections_fenced = Vec::new();
    let sec_input = brulion_wasm_plugins::PromptSectionInput {
        thread_id: thread_id.clone(),
        mode: mode.to_owned(),
        project,
        active_page: None,
        notes_access: ctx.notes_access,
        language,
    };
    let allowed_prompt_sections: Option<Vec<String>> = ctx.preset_id.as_deref().and_then(|pid| {
        let state = ctx.app.try_state::<Mutex<crate::backend::AppBackend>>()?;
        let mut backend = state.lock().unwrap_or_else(|e| e.into_inner());
        if backend.is_locked() {
            return None;
        }
        let val = backend
            .dispatch("agents.presets.list", serde_json::json!({}))
            .ok()?;
        let parsed: brulion_app_shell::AgentsPresetsListResult =
            serde_json::from_value(val).ok()?;
        parsed
            .presets
            .into_iter()
            .find(|p| p.id == pid)
            .filter(|p| !p.prompt_sections.is_empty())
            .map(|p| p.prompt_sections)
    });
    if let Ok(collected) = vm.collect_prompt_sections_blocking(
        &notebook,
        None,
        None,
        allowed_prompt_sections,
        sec_input,
        restricted_mode,
    ) {
        for ev in &collected.events {
            emit_plugin_audit_event(ctx, tracker, Some(turn_id.to_owned()), ev);
        }
        for sec in collected.sections {
            if !sec.fenced_markdown.trim().is_empty() {
                prompt_sections_fenced.push(sec.fenced_markdown.clone());
                blocks.push(sec.fenced_markdown);
            }
        }
    }

    let pre_input = brulion_wasm_plugins::AgentPreStepInput {
        thread_id,
        turn_id: turn_id.to_owned(),
        mode: mode.to_owned(),
        notes_access: ctx.notes_access,
        user_prompt: user_prompt.to_owned(),
        prompt_sections: prompt_sections_fenced,
        annotations: Vec::new(),
    };
    if let Ok(crate::extensions_vm::MiddlewareRunOutcome::AgentPreStep(pre)) = vm
        .run_middleware_blocking(
            &notebook,
            None,
            None,
            crate::extensions_vm::MiddlewareRunRequest::AgentPreStep(pre_input),
            restricted_mode,
        )
    {
        for ev in &pre.events {
            emit_plugin_audit_event(ctx, tracker, Some(turn_id.to_owned()), ev);
        }
        blocks.extend(pre.extra_contexts);
    }

    blocks
}

/// Runs `tools/pre-execute` veto-only middleware on an incoming ACP `PermissionAsked` request.
///
/// Security invariants:
/// - **Fail-closed**: returns `Some(deny_reason)` if any middleware denies or fails/traps/times out.
/// - **Never auto-approves**: returning `None` means "not vetoed by middleware"; the caller MUST
///   still present `PermissionAsked` (`toolApproval`) to the user unconditionally.
pub(super) fn evaluate_acp_permission_middleware<R: Runtime>(
    ctx: &SessionThreadCtx<R>,
    tracker: &mut TurnTracker,
    dto: &AcpApprovalRequestDto,
) -> Option<String> {
    let vm = ctx
        .app
        .try_state::<crate::extensions_vm::ExtensionsVmRuntime>()?;
    let (notebook, restricted_mode, _lang) = read_acp_plugin_host_context(&ctx.app)?;
    let thread_id = ctx
        .thread_id
        .clone()
        .unwrap_or_else(|| ctx.session_id.clone());
    let turn_id = tracker.turn_id.clone().unwrap_or_default();
    let tool_source = if ctx.notes_access && dto.title.to_ascii_lowercase().contains("brulion") {
        "mcp"
    } else {
        "builtin"
    };
    let input = brulion_wasm_plugins::ToolsPreExecuteInput {
        thread_id,
        turn_id,
        tool_name: dto.title.clone(),
        tool_source: tool_source.to_owned(),
        toolset_key: None,
        mutates: true,
        args: serde_json::json!({
            "kind": dto.kind,
            "details": dto.details,
        }),
        notes_access: ctx.notes_access,
        read_only: false,
        requires_user_confirmation: true,
    };
    match vm.run_middleware_blocking(
        &notebook,
        None,
        None,
        crate::extensions_vm::MiddlewareRunRequest::ToolsPreExecute(input),
        restricted_mode,
    ) {
        Ok(crate::extensions_vm::MiddlewareRunOutcome::ToolsPreExecute(res)) => {
            for ev in &res.events {
                emit_plugin_audit_event(ctx, tracker, tracker.turn_id.clone(), ev);
            }
            if !res.allowed {
                let reason = res
                    .deny_reason
                    .unwrap_or_else(|| "Denied by plugin middleware".to_owned());
                Some(brulion_log::redact(&reason))
            } else {
                None
            }
        }
        Ok(_) => None,
        Err(err) => {
            let reason = format!("middleware_error: {err}");
            Some(brulion_log::redact(&reason))
        }
    }
}

/// Evaluates bounded `agent/turn-stopping` middleware at the end of an ACP turn.
/// Strictly capped at `MAX_TURN_CONTINUATIONS = 2` and never continues cancelled/errored turns.
pub(super) fn evaluate_acp_turn_stopping<R: Runtime>(
    ctx: &SessionThreadCtx<R>,
    tracker: &mut TurnTracker,
    stop_reason: &str,
    assistant_text: &str,
) -> Option<String> {
    let cancelled = stop_reason.eq_ignore_ascii_case("cancelled")
        || stop_reason.eq_ignore_ascii_case("canceled");
    if cancelled || tracker.continuation_count >= brulion_wasm_plugins::MAX_TURN_CONTINUATIONS {
        return None;
    }
    let vm = ctx
        .app
        .try_state::<crate::extensions_vm::ExtensionsVmRuntime>()?;
    let (notebook, restricted_mode, _lang) = read_acp_plugin_host_context(&ctx.app)?;
    let thread_id = ctx
        .thread_id
        .clone()
        .unwrap_or_else(|| ctx.session_id.clone());
    let input = brulion_wasm_plugins::AgentTurnStoppingInput {
        thread_id,
        turn_id: tracker.turn_id.clone().unwrap_or_default(),
        stop_reason: stop_reason.to_owned(),
        assistant_text: assistant_text.to_owned(),
        continuation_count: tracker.continuation_count,
        max_continuations: brulion_wasm_plugins::MAX_TURN_CONTINUATIONS,
        cancelled,
        errored: false,
    };
    if let Ok(crate::extensions_vm::MiddlewareRunOutcome::AgentTurnStopping(res)) = vm
        .run_middleware_blocking(
            &notebook,
            None,
            None,
            crate::extensions_vm::MiddlewareRunRequest::AgentTurnStopping(input),
            restricted_mode,
        )
    {
        for ev in &res.events {
            emit_plugin_audit_event(ctx, tracker, tracker.turn_id.clone(), ev);
        }
        if res.should_continue {
            return res.follow_up_prompt;
        }
    }
    None
}

/// Persists any collected model-visible plugin audit events onto the thread via `agents.recordTurn`.
pub(super) fn record_acp_plugin_audit_events<R: Runtime>(
    ctx: &SessionThreadCtx<R>,
    events: &[brulion_app_shell::PluginTranscriptEventDto],
) {
    if events.is_empty() {
        return;
    }
    let Some(tid) = ctx.thread_id.as_deref().filter(|s| !s.trim().is_empty()) else {
        return;
    };
    let Some(backend_state) = ctx.app.try_state::<Mutex<crate::backend::AppBackend>>() else {
        return;
    };
    let summary_lines: Vec<String> = events
        .iter()
        .map(|e| {
            format!(
                "[plugin:{}] {} ({}): {}",
                e.plugin_id, e.stage, e.outcome, e.summary
            )
        })
        .collect();
    let mut backend = backend_state.lock().unwrap_or_else(|e| e.into_inner());
    if backend.is_locked() {
        return;
    }
    let _ = backend.dispatch(
        "agents.recordTurn",
        serde_json::json!({
            "threadId": tid,
            "workLog": summary_lines.join("\n"),
            "pluginEvents": events,
        }),
    );
}
