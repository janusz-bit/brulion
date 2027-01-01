//! Bounded `waterfall` middleware execution for ABI v2 Plugin Kernel Stage 4.
//!
//! Four ordered stages run around agent turns and tool execution:
//! - `agent/pre-step` — advisory context enrichment (fail OPEN with warning)
//! - `tools/pre-execute` — policy/veto hook (FAIL CLOSED on trap, timeout, OOM, invalid JSON, or
//!   unknown decision; can never auto-approve user confirmation or bypass host security gates)
//! - `tools/post-execute` — output redaction / spill truncation (fail OPEN with warning)
//! - `agent/turn-stopping` — bounded continuation check (`MAX_TURN_CONTINUATIONS = 2`, fail OPEN)

#![forbid(unsafe_code)]

use std::time::Instant;

use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;

use crate::abi::{
    DEFAULT_MIDDLEWARE_FUEL, MAX_FOLLOW_UP_PROMPT_BYTES, MAX_MIDDLEWARE_CHAIN,
    MAX_MIDDLEWARE_STEP_MS, MAX_PROMPT_SECTION_BYTES, MAX_TOOL_OUTPUT_BYTES,
    MAX_TURN_CONTINUATIONS, cut_utf8, strip_control_chars, variant_to_json,
    wrap_untrusted_plugin_data,
};
use crate::engine::WasmEngine;

/// Standardized waterfall middleware stages.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MiddlewareStage {
    #[serde(rename = "agent/pre-step")]
    AgentPreStep,
    #[serde(rename = "tools/pre-execute")]
    ToolsPreExecute,
    #[serde(rename = "tools/post-execute")]
    ToolsPostExecute,
    #[serde(rename = "agent/turn-stopping")]
    AgentTurnStopping,
}

impl MiddlewareStage {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::AgentPreStep => "agent/pre-step",
            Self::ToolsPreExecute => "tools/pre-execute",
            Self::ToolsPostExecute => "tools/post-execute",
            Self::AgentTurnStopping => "agent/turn-stopping",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim() {
            "agent/pre-step" => Some(Self::AgentPreStep),
            "tools/pre-execute" => Some(Self::ToolsPreExecute),
            "tools/post-execute" => Some(Self::ToolsPostExecute),
            "agent/turn-stopping" => Some(Self::AgentTurnStopping),
            _ => None,
        }
    }

    /// Whether errors/timeouts at this stage MUST fail closed (`true` for `tools/pre-execute`).
    pub const fn fails_closed(self) -> bool {
        matches!(self, Self::ToolsPreExecute)
    }
}

/// One registered plugin participating in a middleware stage.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MiddlewareParticipant {
    pub plugin_id: String,
    pub generation: u64,
    pub priority: i32,
}

/// Deterministically sorts participants by `(priority DESC, plugin_id ASC)` and caps the chain at
/// [`MAX_MIDDLEWARE_CHAIN`] (8), returning `(active, skipped_warnings)`.
pub fn order_and_cap_middleware_chain(
    stage: &str,
    mut participants: Vec<MiddlewareParticipant>,
) -> (Vec<MiddlewareParticipant>, Vec<String>) {
    participants.sort_by(|a, b| {
        b.priority
            .cmp(&a.priority)
            .then_with(|| a.plugin_id.cmp(&b.plugin_id))
    });
    let mut warnings = Vec::new();
    if participants.len() > MAX_MIDDLEWARE_CHAIN {
        let skipped = participants.split_off(MAX_MIDDLEWARE_CHAIN);
        for p in skipped {
            warnings.push(format!(
                "middleware `{}` skipped on `{stage}`: chain capped at {MAX_MIDDLEWARE_CHAIN} plugins",
                p.plugin_id
            ));
        }
    }
    (participants, warnings)
}

/// Sanitized one-line audit record produced by middleware/seam execution for session transcripts
/// (*"Model-visible means logged"*).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MiddlewareAuditEvent {
    pub plugin_id: String,
    pub generation: u64,
    pub stage: String,
    /// `"applied" | "denied" | "annotated" | "mutated" | "continued" | "warning" | "error"`
    pub outcome: String,
    pub summary: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_name: Option<String>,
    pub elapsed_ms: u64,
}

/// Sanitizes an audit summary into a single line of at most 300 characters with control chars
/// stripped.
pub fn sanitize_audit_summary(raw: &str) -> String {
    let clean = strip_control_chars(raw).replace(['\n', '\r', '\t'], " ");
    let collapsed: String = clean.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out = String::new();
    for (i, ch) in collapsed.chars().enumerate() {
        if i >= 299 {
            out.push('…');
            break;
        }
        out.push(ch);
    }
    out
}

// ---- Stage 1: agent/pre-step -------------------------------------------------------------------

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentPreStepInput {
    pub thread_id: String,
    pub turn_id: String,
    pub mode: String,
    pub notes_access: bool,
    pub user_prompt: String,
    #[serde(default)]
    pub prompt_sections: Vec<String>,
    #[serde(default)]
    pub annotations: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawAgentPreStepOutput {
    #[serde(default)]
    extra_context: Option<String>,
    #[serde(default)]
    annotations: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentPreStepResult {
    /// Unmodified original user prompt (middleware can never drop or rewrite it).
    pub user_prompt: String,
    /// Unmodified `notes_access` flag (middleware can never elevate it).
    pub notes_access: bool,
    /// Untrusted-fenced extra context blocks appended by middleware plugins.
    pub extra_contexts: Vec<String>,
    pub annotations: Vec<String>,
    pub warnings: Vec<String>,
    pub events: Vec<MiddlewareAuditEvent>,
}

// ---- Stage 2: tools/pre-execute ----------------------------------------------------------------

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolsPreExecuteInput {
    pub thread_id: String,
    pub turn_id: String,
    pub tool_name: String,
    /// `"builtin" | "mcp" | "plugin"`
    pub tool_source: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub toolset_key: Option<String>,
    pub mutates: bool,
    #[serde(default)]
    pub args: JsonValue,
    pub notes_access: bool,
    pub read_only: bool,
    pub requires_user_confirmation: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawToolsPreExecuteOutput {
    #[serde(default)]
    decision: String,
    #[serde(default)]
    reason: Option<String>,
    #[serde(default)]
    annotations: Vec<String>,
    #[serde(default)]
    modified_args: Option<JsonValue>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolsPreExecuteResult {
    pub allowed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deny_code: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deny_reason: Option<String>,
    pub annotations: Vec<String>,
    pub args: JsonValue,
    /// Preserved unconditionally from the host input (middleware can NEVER auto-approve).
    pub requires_user_confirmation: bool,
    pub warnings: Vec<String>,
    pub events: Vec<MiddlewareAuditEvent>,
}

// ---- Stage 3: tools/post-execute ---------------------------------------------------------------

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolsPostExecuteInput {
    pub thread_id: String,
    pub turn_id: String,
    pub tool_name: String,
    pub ok: bool,
    pub output: String,
    pub truncated: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawToolsPostExecuteOutput {
    #[serde(default)]
    output: Option<String>,
    #[serde(default)]
    truncated: Option<bool>,
    #[serde(default)]
    annotations: Vec<String>,
    #[serde(default)]
    redacted: Option<bool>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolsPostExecuteResult {
    pub output: String,
    pub truncated: bool,
    pub annotations: Vec<String>,
    pub redacted: bool,
    pub warnings: Vec<String>,
    pub events: Vec<MiddlewareAuditEvent>,
}

// ---- Stage 4: agent/turn-stopping --------------------------------------------------------------

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentTurnStoppingInput {
    pub thread_id: String,
    pub turn_id: String,
    pub stop_reason: String,
    pub assistant_text: String,
    pub continuation_count: u8,
    pub max_continuations: u8,
    pub cancelled: bool,
    pub errored: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawAgentTurnStoppingOutput {
    #[serde(default)]
    action: String,
    #[serde(default)]
    follow_up_prompt: Option<String>,
    #[serde(default)]
    reason: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentTurnStoppingResult {
    pub should_continue: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub follow_up_prompt: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    pub warnings: Vec<String>,
    pub events: Vec<MiddlewareAuditEvent>,
}

// ---- Waterfall Execution Helpers ---------------------------------------------------------------

/// Runs `agent/pre-step` waterfall across registered middleware plugins in `engine` using
/// wall-clock timing from `Instant::now()`.
pub fn run_agent_pre_step(engine: &WasmEngine, input: &AgentPreStepInput) -> AgentPreStepResult {
    let start = Instant::now();
    run_agent_pre_step_with_clock(engine, input, || start.elapsed().as_millis() as u64)
}

/// Deterministic clock-injected runner for `agent/pre-step` waterfall (fail OPEN with warning).
pub fn run_agent_pre_step_with_clock<F: FnMut() -> u64>(
    engine: &WasmEngine,
    input: &AgentPreStepInput,
    mut now_ms: F,
) -> AgentPreStepResult {
    let stage = MiddlewareStage::AgentPreStep.as_str();
    let participants = engine.middleware_participants(stage);
    let (chain, mut warnings) = order_and_cap_middleware_chain(stage, participants);

    let mut result = AgentPreStepResult {
        user_prompt: input.user_prompt.clone(),
        notes_access: input.notes_access,
        extra_contexts: Vec::new(),
        annotations: input.annotations.clone(),
        warnings: Vec::new(),
        events: Vec::new(),
    };
    result.warnings.append(&mut warnings);

    let mut step_input = input.clone();
    for p in chain {
        let t0 = now_ms();
        let params = serde_json::to_value(&step_input).unwrap_or(JsonValue::Null);
        let call =
            engine.run_middleware(&p.plugin_id, stage, params, Some(DEFAULT_MIDDLEWARE_FUEL));
        let elapsed_ms = now_ms().saturating_sub(t0);

        if elapsed_ms > MAX_MIDDLEWARE_STEP_MS {
            let msg = format!(
                "{}: middleware `{stage}` exceeded {MAX_MIDDLEWARE_STEP_MS} ms deadline ({elapsed_ms} ms); failed open",
                p.plugin_id
            );
            result.warnings.push(msg.clone());
            result.events.push(MiddlewareAuditEvent {
                plugin_id: p.plugin_id,
                generation: p.generation,
                stage: stage.to_string(),
                outcome: "warning".to_string(),
                summary: sanitize_audit_summary(&msg),
                tool_name: None,
                elapsed_ms,
            });
            continue;
        }
        if !call.ok() {
            let msg = format!(
                "{}: middleware `{stage}` failed ({}): {}; failed open",
                p.plugin_id,
                call.status.name(),
                call.error
            );
            result.warnings.push(msg.clone());
            result.events.push(MiddlewareAuditEvent {
                plugin_id: p.plugin_id,
                generation: p.generation,
                stage: stage.to_string(),
                outcome: "warning".to_string(),
                summary: sanitize_audit_summary(&msg),
                tool_name: None,
                elapsed_ms,
            });
            continue;
        }
        let val_json = variant_to_json(&call.value);
        let parsed: RawAgentPreStepOutput = match serde_json::from_value(val_json) {
            Ok(v) => v,
            Err(e) => {
                let msg = format!(
                    "{}: middleware `{stage}` returned invalid JSON ({e}); failed open",
                    p.plugin_id
                );
                result.warnings.push(msg.clone());
                result.events.push(MiddlewareAuditEvent {
                    plugin_id: p.plugin_id,
                    generation: p.generation,
                    stage: stage.to_string(),
                    outcome: "warning".to_string(),
                    summary: sanitize_audit_summary(&msg),
                    tool_name: None,
                    elapsed_ms,
                });
                continue;
            }
        };

        let mut mutated = false;
        if let Some(ctx_text) = parsed.extra_context
            && !ctx_text.trim().is_empty()
        {
            let clean = strip_control_chars(&ctx_text);
            let (bounded, cut) = cut_utf8(&clean, MAX_PROMPT_SECTION_BYTES);
            if cut {
                result.warnings.push(format!(
                    "{}: `{stage}` extraContext truncated to {MAX_PROMPT_SECTION_BYTES} bytes",
                    p.plugin_id
                ));
            }
            let fenced = wrap_untrusted_plugin_data(&p.plugin_id, stage, bounded);
            result.extra_contexts.push(fenced.clone());
            step_input.prompt_sections.push(fenced);
            mutated = true;
        }
        for ann in parsed.annotations {
            let clean = sanitize_audit_summary(&ann);
            if !clean.is_empty() {
                result.annotations.push(clean.clone());
                step_input.annotations.push(clean);
                mutated = true;
            }
        }
        if mutated {
            result.events.push(MiddlewareAuditEvent {
                plugin_id: p.plugin_id,
                generation: p.generation,
                stage: stage.to_string(),
                outcome: "applied".to_string(),
                summary: sanitize_audit_summary("enriched pre-step context/annotations"),
                tool_name: None,
                elapsed_ms,
            });
        }
    }

    result
}

/// Runs `tools/pre-execute` waterfall across registered middleware plugins in `engine` using
/// wall-clock timing from `Instant::now()`.
pub fn run_tools_pre_execute(
    engine: &WasmEngine,
    input: &ToolsPreExecuteInput,
) -> ToolsPreExecuteResult {
    let start = Instant::now();
    run_tools_pre_execute_with_clock(engine, input, || start.elapsed().as_millis() as u64)
}

/// Deterministic clock-injected runner for `tools/pre-execute` waterfall (**FAIL CLOSED**).
pub fn run_tools_pre_execute_with_clock<F: FnMut() -> u64>(
    engine: &WasmEngine,
    input: &ToolsPreExecuteInput,
    mut now_ms: F,
) -> ToolsPreExecuteResult {
    let stage = MiddlewareStage::ToolsPreExecute.as_str();

    // Host security gates MUST run BEFORE any middleware and can NEVER be bypassed.
    if input.tool_source == "plugin" && !input.notes_access {
        return ToolsPreExecuteResult {
            allowed: false,
            deny_code: Some("notes_access_denied".to_string()),
            deny_reason: Some(format!(
                "tool `{}` blocked: notesAccess is disabled for this thread",
                input.tool_name
            )),
            annotations: Vec::new(),
            args: input.args.clone(),
            requires_user_confirmation: input.requires_user_confirmation,
            warnings: Vec::new(),
            events: Vec::new(),
        };
    }
    if input.read_only && input.mutates {
        return ToolsPreExecuteResult {
            allowed: false,
            deny_code: Some("read_only".to_string()),
            deny_reason: Some(format!(
                "mutating tool `{}` blocked: session is read-only",
                input.tool_name
            )),
            annotations: Vec::new(),
            args: input.args.clone(),
            requires_user_confirmation: input.requires_user_confirmation,
            warnings: Vec::new(),
            events: Vec::new(),
        };
    }

    let participants = engine.middleware_participants(stage);
    let (chain, warnings) = order_and_cap_middleware_chain(stage, participants);

    let mut result = ToolsPreExecuteResult {
        allowed: true,
        deny_code: None,
        deny_reason: None,
        annotations: Vec::new(),
        args: input.args.clone(),
        requires_user_confirmation: input.requires_user_confirmation,
        warnings,
        events: Vec::new(),
    };

    let mut step_input = input.clone();
    for p in chain {
        let t0 = now_ms();
        let params = serde_json::to_value(&step_input).unwrap_or(JsonValue::Null);
        let call =
            engine.run_middleware(&p.plugin_id, stage, params, Some(DEFAULT_MIDDLEWARE_FUEL));
        let elapsed_ms = now_ms().saturating_sub(t0);

        if elapsed_ms > MAX_MIDDLEWARE_STEP_MS {
            let reason = format!(
                "{}: middleware `{stage}` exceeded {MAX_MIDDLEWARE_STEP_MS} ms deadline ({elapsed_ms} ms)",
                p.plugin_id
            );
            result.allowed = false;
            result.deny_code = Some("middleware_error".to_string());
            result.deny_reason = Some(reason.clone());
            result.events.push(MiddlewareAuditEvent {
                plugin_id: p.plugin_id,
                generation: p.generation,
                stage: stage.to_string(),
                outcome: "error".to_string(),
                summary: sanitize_audit_summary(&reason),
                tool_name: Some(input.tool_name.clone()),
                elapsed_ms,
            });
            return result;
        }
        if !call.ok() {
            let reason = format!(
                "{}: middleware `{stage}` failed ({}): {}",
                p.plugin_id,
                call.status.name(),
                call.error
            );
            result.allowed = false;
            result.deny_code = Some("middleware_error".to_string());
            result.deny_reason = Some(reason.clone());
            result.events.push(MiddlewareAuditEvent {
                plugin_id: p.plugin_id,
                generation: p.generation,
                stage: stage.to_string(),
                outcome: "error".to_string(),
                summary: sanitize_audit_summary(&reason),
                tool_name: Some(input.tool_name.clone()),
                elapsed_ms,
            });
            return result;
        }

        let val_json = variant_to_json(&call.value);
        let parsed: RawToolsPreExecuteOutput = match serde_json::from_value(val_json) {
            Ok(v) => v,
            Err(e) => {
                let reason = format!(
                    "{}: middleware `{stage}` returned invalid JSON: {e}",
                    p.plugin_id
                );
                result.allowed = false;
                result.deny_code = Some("middleware_error".to_string());
                result.deny_reason = Some(reason.clone());
                result.events.push(MiddlewareAuditEvent {
                    plugin_id: p.plugin_id,
                    generation: p.generation,
                    stage: stage.to_string(),
                    outcome: "error".to_string(),
                    summary: sanitize_audit_summary(&reason),
                    tool_name: Some(input.tool_name.clone()),
                    elapsed_ms,
                });
                return result;
            }
        };

        for ann in parsed.annotations {
            let clean = sanitize_audit_summary(&ann);
            if !clean.is_empty() {
                result.annotations.push(clean);
            }
        }

        match parsed.decision.trim() {
            "allow" => {
                if let Some(mod_args) = parsed.modified_args {
                    if mod_args.is_object() {
                        result.args = mod_args.clone();
                        step_input.args = mod_args;
                        result.events.push(MiddlewareAuditEvent {
                            plugin_id: p.plugin_id,
                            generation: p.generation,
                            stage: stage.to_string(),
                            outcome: "mutated".to_string(),
                            summary: sanitize_audit_summary(&format!(
                                "modified args for `{}`",
                                input.tool_name
                            )),
                            tool_name: Some(input.tool_name.clone()),
                            elapsed_ms,
                        });
                    } else {
                        let reason = format!(
                            "{}: middleware `{stage}` modifiedArgs must be a JSON object",
                            p.plugin_id
                        );
                        result.allowed = false;
                        result.deny_code = Some("middleware_error".to_string());
                        result.deny_reason = Some(reason.clone());
                        result.events.push(MiddlewareAuditEvent {
                            plugin_id: p.plugin_id,
                            generation: p.generation,
                            stage: stage.to_string(),
                            outcome: "error".to_string(),
                            summary: sanitize_audit_summary(&reason),
                            tool_name: Some(input.tool_name.clone()),
                            elapsed_ms,
                        });
                        return result;
                    }
                }
            }
            "annotate" => {
                if let Some(mod_args) = parsed.modified_args {
                    if mod_args.is_object() {
                        result.args = mod_args.clone();
                        step_input.args = mod_args;
                    } else {
                        let reason = format!(
                            "{}: middleware `{stage}` modifiedArgs must be a JSON object",
                            p.plugin_id
                        );
                        result.allowed = false;
                        result.deny_code = Some("middleware_error".to_string());
                        result.deny_reason = Some(reason.clone());
                        result.events.push(MiddlewareAuditEvent {
                            plugin_id: p.plugin_id,
                            generation: p.generation,
                            stage: stage.to_string(),
                            outcome: "error".to_string(),
                            summary: sanitize_audit_summary(&reason),
                            tool_name: Some(input.tool_name.clone()),
                            elapsed_ms,
                        });
                        return result;
                    }
                }
                result.events.push(MiddlewareAuditEvent {
                    plugin_id: p.plugin_id,
                    generation: p.generation,
                    stage: stage.to_string(),
                    outcome: "annotated".to_string(),
                    summary: sanitize_audit_summary(
                        parsed.reason.as_deref().unwrap_or("annotated tool call"),
                    ),
                    tool_name: Some(input.tool_name.clone()),
                    elapsed_ms,
                });
            }
            "deny" => {
                let raw_reason = parsed
                    .reason
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or("denied by plugin middleware");
                let reason = format!("{}: {}", p.plugin_id, sanitize_audit_summary(raw_reason));
                result.allowed = false;
                result.deny_code = Some("middleware_denied".to_string());
                result.deny_reason = Some(reason.clone());
                result.events.push(MiddlewareAuditEvent {
                    plugin_id: p.plugin_id,
                    generation: p.generation,
                    stage: stage.to_string(),
                    outcome: "denied".to_string(),
                    summary: sanitize_audit_summary(&reason),
                    tool_name: Some(input.tool_name.clone()),
                    elapsed_ms,
                });
                return result;
            }
            other => {
                let reason = format!(
                    "{}: middleware `{stage}` returned unknown decision `{other}`",
                    p.plugin_id
                );
                result.allowed = false;
                result.deny_code = Some("middleware_error".to_string());
                result.deny_reason = Some(reason.clone());
                result.events.push(MiddlewareAuditEvent {
                    plugin_id: p.plugin_id,
                    generation: p.generation,
                    stage: stage.to_string(),
                    outcome: "error".to_string(),
                    summary: sanitize_audit_summary(&reason),
                    tool_name: Some(input.tool_name.clone()),
                    elapsed_ms,
                });
                return result;
            }
        }
    }

    // Invariant: `requires_user_confirmation` can NEVER be cleared by middleware.
    result.requires_user_confirmation = input.requires_user_confirmation;
    result
}

/// Runs `tools/post-execute` waterfall across registered middleware plugins in `engine` using
/// wall-clock timing from `Instant::now()`.
pub fn run_tools_post_execute(
    engine: &WasmEngine,
    input: &ToolsPostExecuteInput,
) -> ToolsPostExecuteResult {
    let start = Instant::now();
    run_tools_post_execute_with_clock(engine, input, || start.elapsed().as_millis() as u64)
}

/// Deterministic clock-injected runner for `tools/post-execute` waterfall (fail OPEN with warning,
/// capped at [`MAX_TOOL_OUTPUT_BYTES`]).
pub fn run_tools_post_execute_with_clock<F: FnMut() -> u64>(
    engine: &WasmEngine,
    input: &ToolsPostExecuteInput,
    mut now_ms: F,
) -> ToolsPostExecuteResult {
    let stage = MiddlewareStage::ToolsPostExecute.as_str();
    let participants = engine.middleware_participants(stage);
    let (chain, warnings) = order_and_cap_middleware_chain(stage, participants);

    let (initial_cut, initial_truncated) = cut_utf8(&input.output, MAX_TOOL_OUTPUT_BYTES);
    let mut result = ToolsPostExecuteResult {
        output: initial_cut.to_string(),
        truncated: input.truncated || initial_truncated,
        annotations: Vec::new(),
        redacted: false,
        warnings,
        events: Vec::new(),
    };

    let mut step_input = ToolsPostExecuteInput {
        output: result.output.clone(),
        truncated: result.truncated,
        ..input.clone()
    };

    for p in chain {
        let t0 = now_ms();
        let params = serde_json::to_value(&step_input).unwrap_or(JsonValue::Null);
        let call =
            engine.run_middleware(&p.plugin_id, stage, params, Some(DEFAULT_MIDDLEWARE_FUEL));
        let elapsed_ms = now_ms().saturating_sub(t0);

        if elapsed_ms > MAX_MIDDLEWARE_STEP_MS {
            let msg = format!(
                "{}: middleware `{stage}` exceeded {MAX_MIDDLEWARE_STEP_MS} ms deadline ({elapsed_ms} ms); failed open",
                p.plugin_id
            );
            result.warnings.push(msg.clone());
            result.events.push(MiddlewareAuditEvent {
                plugin_id: p.plugin_id,
                generation: p.generation,
                stage: stage.to_string(),
                outcome: "warning".to_string(),
                summary: sanitize_audit_summary(&msg),
                tool_name: Some(input.tool_name.clone()),
                elapsed_ms,
            });
            continue;
        }
        if !call.ok() {
            let msg = format!(
                "{}: middleware `{stage}` failed ({}): {}; failed open",
                p.plugin_id,
                call.status.name(),
                call.error
            );
            result.warnings.push(msg.clone());
            result.events.push(MiddlewareAuditEvent {
                plugin_id: p.plugin_id,
                generation: p.generation,
                stage: stage.to_string(),
                outcome: "warning".to_string(),
                summary: sanitize_audit_summary(&msg),
                tool_name: Some(input.tool_name.clone()),
                elapsed_ms,
            });
            continue;
        }

        let val_json = variant_to_json(&call.value);
        let parsed: RawToolsPostExecuteOutput = match serde_json::from_value(val_json) {
            Ok(v) => v,
            Err(e) => {
                let msg = format!(
                    "{}: middleware `{stage}` returned invalid JSON ({e}); failed open",
                    p.plugin_id
                );
                result.warnings.push(msg.clone());
                result.events.push(MiddlewareAuditEvent {
                    plugin_id: p.plugin_id,
                    generation: p.generation,
                    stage: stage.to_string(),
                    outcome: "warning".to_string(),
                    summary: sanitize_audit_summary(&msg),
                    tool_name: Some(input.tool_name.clone()),
                    elapsed_ms,
                });
                continue;
            }
        };

        let mut changed = false;
        if let Some(next_out) = parsed.output {
            let (bounded, was_cut) = cut_utf8(&next_out, MAX_TOOL_OUTPUT_BYTES);
            result.output = bounded.to_string();
            result.truncated = result.truncated || parsed.truncated.unwrap_or(false) || was_cut;
            step_input.output = result.output.clone();
            step_input.truncated = result.truncated;
            changed = true;
        } else if let Some(trunc) = parsed.truncated {
            result.truncated = result.truncated || trunc;
            step_input.truncated = result.truncated;
        }
        if parsed.redacted == Some(true) {
            result.redacted = true;
            changed = true;
        }
        for ann in parsed.annotations {
            let clean = sanitize_audit_summary(&ann);
            if !clean.is_empty() {
                result.annotations.push(clean);
                changed = true;
            }
        }
        if changed {
            result.events.push(MiddlewareAuditEvent {
                plugin_id: p.plugin_id,
                generation: p.generation,
                stage: stage.to_string(),
                outcome: "mutated".to_string(),
                summary: sanitize_audit_summary(if result.redacted {
                    "redacted/transformed tool output"
                } else {
                    "transformed tool output"
                }),
                tool_name: Some(input.tool_name.clone()),
                elapsed_ms,
            });
        }
    }

    result
}

/// Runs `agent/turn-stopping` waterfall across registered middleware plugins in `engine` using
/// wall-clock timing from `Instant::now()`.
pub fn run_agent_turn_stopping(
    engine: &WasmEngine,
    input: &AgentTurnStoppingInput,
) -> AgentTurnStoppingResult {
    let start = Instant::now();
    run_agent_turn_stopping_with_clock(engine, input, || start.elapsed().as_millis() as u64)
}

/// Deterministic clock-injected runner for `agent/turn-stopping` waterfall (fail OPEN, capped at
/// [`MAX_TURN_CONTINUATIONS`] = 2).
pub fn run_agent_turn_stopping_with_clock<F: FnMut() -> u64>(
    engine: &WasmEngine,
    input: &AgentTurnStoppingInput,
    mut now_ms: F,
) -> AgentTurnStoppingResult {
    let stage = MiddlewareStage::AgentTurnStopping.as_str();
    let participants = engine.middleware_participants(stage);
    let (chain, warnings) = order_and_cap_middleware_chain(stage, participants);

    let mut result = AgentTurnStoppingResult {
        should_continue: false,
        follow_up_prompt: None,
        reason: None,
        warnings,
        events: Vec::new(),
    };

    let effective_max = input.max_continuations.min(MAX_TURN_CONTINUATIONS);
    let cap_reached = input.cancelled || input.errored || input.continuation_count >= effective_max;

    let mut step_input = input.clone();
    step_input.max_continuations = effective_max;

    for p in chain {
        let t0 = now_ms();
        let params = serde_json::to_value(&step_input).unwrap_or(JsonValue::Null);
        let call =
            engine.run_middleware(&p.plugin_id, stage, params, Some(DEFAULT_MIDDLEWARE_FUEL));
        let elapsed_ms = now_ms().saturating_sub(t0);

        if elapsed_ms > MAX_MIDDLEWARE_STEP_MS {
            let msg = format!(
                "{}: middleware `{stage}` exceeded {MAX_MIDDLEWARE_STEP_MS} ms deadline ({elapsed_ms} ms); stopping",
                p.plugin_id
            );
            result.warnings.push(msg.clone());
            result.events.push(MiddlewareAuditEvent {
                plugin_id: p.plugin_id,
                generation: p.generation,
                stage: stage.to_string(),
                outcome: "warning".to_string(),
                summary: sanitize_audit_summary(&msg),
                tool_name: None,
                elapsed_ms,
            });
            continue;
        }
        if !call.ok() {
            let msg = format!(
                "{}: middleware `{stage}` failed ({}): {}; stopping",
                p.plugin_id,
                call.status.name(),
                call.error
            );
            result.warnings.push(msg.clone());
            result.events.push(MiddlewareAuditEvent {
                plugin_id: p.plugin_id,
                generation: p.generation,
                stage: stage.to_string(),
                outcome: "warning".to_string(),
                summary: sanitize_audit_summary(&msg),
                tool_name: None,
                elapsed_ms,
            });
            continue;
        }

        let val_json = variant_to_json(&call.value);
        let parsed: RawAgentTurnStoppingOutput = match serde_json::from_value(val_json) {
            Ok(v) => v,
            Err(e) => {
                let msg = format!(
                    "{}: middleware `{stage}` returned invalid JSON ({e}); stopping",
                    p.plugin_id
                );
                result.warnings.push(msg.clone());
                result.events.push(MiddlewareAuditEvent {
                    plugin_id: p.plugin_id,
                    generation: p.generation,
                    stage: stage.to_string(),
                    outcome: "warning".to_string(),
                    summary: sanitize_audit_summary(&msg),
                    tool_name: None,
                    elapsed_ms,
                });
                continue;
            }
        };

        match parsed.action.trim() {
            "stop" | "" => {}
            "continue" => {
                if cap_reached {
                    let msg = format!(
                        "{}: continuation refused (cancelled={}, errored={}, count={}/{MAX_TURN_CONTINUATIONS})",
                        p.plugin_id, input.cancelled, input.errored, input.continuation_count
                    );
                    result.warnings.push(msg.clone());
                    result.events.push(MiddlewareAuditEvent {
                        plugin_id: p.plugin_id,
                        generation: p.generation,
                        stage: stage.to_string(),
                        outcome: "warning".to_string(),
                        summary: sanitize_audit_summary(&msg),
                        tool_name: None,
                        elapsed_ms,
                    });
                    continue;
                }
                let raw_prompt = parsed.follow_up_prompt.unwrap_or_default();
                let clean = strip_control_chars(&raw_prompt);
                let (bounded, cut) = cut_utf8(clean.trim(), MAX_FOLLOW_UP_PROMPT_BYTES);
                if cut {
                    result.warnings.push(format!(
                        "{}: followUpPrompt truncated to {MAX_FOLLOW_UP_PROMPT_BYTES} bytes",
                        p.plugin_id
                    ));
                }
                if bounded.is_empty() {
                    let msg = format!(
                        "{}: middleware `{stage}` requested continue with empty followUpPrompt; stopping",
                        p.plugin_id
                    );
                    result.warnings.push(msg.clone());
                    result.events.push(MiddlewareAuditEvent {
                        plugin_id: p.plugin_id,
                        generation: p.generation,
                        stage: stage.to_string(),
                        outcome: "warning".to_string(),
                        summary: sanitize_audit_summary(&msg),
                        tool_name: None,
                        elapsed_ms,
                    });
                    continue;
                }
                let reason = parsed
                    .reason
                    .map(|r| sanitize_audit_summary(&r))
                    .filter(|s| !s.is_empty());
                result.should_continue = true;
                result.follow_up_prompt = Some(bounded.to_string());
                result.reason = reason.clone();
                result.events.push(MiddlewareAuditEvent {
                    plugin_id: p.plugin_id,
                    generation: p.generation,
                    stage: stage.to_string(),
                    outcome: "continued".to_string(),
                    summary: sanitize_audit_summary(
                        reason.as_deref().unwrap_or("requested turn continuation"),
                    ),
                    tool_name: None,
                    elapsed_ms,
                });
                return result;
            }
            other => {
                let msg = format!(
                    "{}: middleware `{stage}` returned unknown action `{other}`; stopping",
                    p.plugin_id
                );
                result.warnings.push(msg.clone());
                result.events.push(MiddlewareAuditEvent {
                    plugin_id: p.plugin_id,
                    generation: p.generation,
                    stage: stage.to_string(),
                    outcome: "warning".to_string(),
                    summary: sanitize_audit_summary(&msg),
                    tool_name: None,
                    elapsed_ms,
                });
            }
        }
    }

    result
}
