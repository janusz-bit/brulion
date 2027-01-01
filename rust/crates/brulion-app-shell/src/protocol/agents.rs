//! Agent thread, message, approval, linked device, and Code project RPC payloads.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum AgentThreadState {
    #[default]
    Idle,
    Working,
    Waiting,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum AgentMode {
    #[default]
    Notes,
    Plan,
    Build,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum AgentPlanStepStatus {
    Pending,
    Active,
    Done,
    Waiting,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct AgentPlanStep {
    pub id: String,
    pub label: String,
    pub status: AgentPlanStepStatus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum AgentApprovalDecisionKind {
    Once,
    Always,
    Reject,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct AgentApproval {
    pub id: String,
    pub summary: String,
    pub reason: String,
    pub command: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolved: Option<AgentApprovalDecisionKind>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum AgentMessageRole {
    User,
    Assistant,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct AgentProposedChange {
    pub id: String,
    pub page_id: String,
    pub title: String,
    /// `"edit"` or `"create"`
    #[serde(default)]
    pub action: String,
    #[serde(default)]
    pub before: String,
    #[serde(default)]
    pub after: String,
    #[serde(default)]
    pub added_lines: usize,
    #[serde(default)]
    pub removed_lines: usize,
    #[serde(default)]
    pub summary: String,
    /// `"pending" | "applied" | "rejected"`
    #[serde(default)]
    pub status: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct AgentQuestionOption {
    pub id: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct AgentQuestionCard {
    pub id: String,
    pub prompt: String,
    #[serde(default)]
    pub options: Vec<AgentQuestionOption>,
    #[serde(default)]
    pub allow_custom: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected_option_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_answer: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct AgentDrawingPreview {
    pub id: String,
    pub title: String,
    pub svg: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caption: Option<String>,
}

/// Transcript audit log entry recording any model-visible plugin mutation, denial, or warning
/// ("Model-visible means logged").
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PluginTranscriptEventDto {
    pub plugin_id: String,
    pub generation: u64,
    /// `"prompt-section" | "agent/pre-step" | "tools/pre-execute" | "tools/post-execute" | "agent/turn-stopping" | "tool-call"`
    pub stage: String,
    /// `"applied" | "denied" | "annotated" | "mutated" | "continued" | "warning" | "error"`
    pub outcome: String,
    /// Sanitized one-line summary (`<= 300` chars, secrets redacted).
    pub summary: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_name: Option<String>,
    pub elapsed_ms: u64,
    pub timestamp_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct AgentMessage {
    pub id: String,
    pub role: AgentMessageRole,
    pub text: String,
    pub timestamp: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thinking: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub work_log: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan: Option<Vec<AgentPlanStep>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approval: Option<AgentApproval>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub changed_files: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proposed_changes: Option<Vec<AgentProposedChange>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub question: Option<AgentQuestionCard>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drawings: Option<Vec<AgentDrawingPreview>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin_events: Option<Vec<PluginTranscriptEventDto>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct AgentThread {
    pub id: String,
    pub title: String,
    pub project: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    pub model: String,
    pub mode: AgentMode,
    pub state: AgentThreadState,
    pub updated_ago: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unread: Option<bool>,
    pub changed_files_count: usize,
    pub messages: Vec<AgentMessage>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_thread_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fork_from_message_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch_label: Option<String>,
    #[serde(default)]
    pub updated_at_ms: i64,
    /// Explicit flag controlling whether the ACP agent gets Brulion Notes MCP access
    /// (`Some(true)` in Notes mode or when toggled on in a T3Code project thread;
    /// `Some(false)` or `None` in pure T3Code mode).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes_access: Option<bool>,
    /// Stable ACP agent identifier (e.g. `"claude"`, `"codex"`, `"opencode"`, `"antigravity"`,
    /// `"gemini"`, or a custom agent id).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub acp_agent_id: Option<String>,
    /// Persisted ACP session identifier from the agent for resuming sessions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub acp_session_id: Option<String>,
    /// Isolated git worktree (or scratch folder) path bound to this thread.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worktree_path: Option<String>,
    /// Execution environment mode: `"local"` | `"worktree"` | `"scratch"` | `"notes"`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub env_mode: Option<String>,
    /// Paired remote computer identifier when this thread runs remotely.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_device_id: Option<String>,
    /// Selected Agent Preset identifier bound to this thread.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preset_id: Option<String>,
    /// Thread-scoped plugin toolset overrides (`"<plugin_id>:<toolset_id>" -> enabled`).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub switched_tools: BTreeMap<String, bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum LinkedDeviceKind {
    Desktop,
    Laptop,
    Phone,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct LinkedDevice {
    pub id: String,
    pub name: String,
    pub kind: LinkedDeviceKind,
    pub online: bool,
    pub running_count: usize,
    pub waiting_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct AgentsListResult {
    pub threads: Vec<AgentThread>,
    pub waiting_count: usize,
    pub running_count: usize,
    pub devices: Vec<LinkedDevice>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct AgentApprovalDecision {
    pub approval_id: String,
    pub decision: AgentApprovalDecisionKind,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct AgentsSendParams {
    #[serde(default)]
    pub thread_id: Option<String>,
    #[serde(default)]
    pub message: Option<String>,
    #[serde(default)]
    pub project: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub mode: Option<AgentMode>,
    #[serde(default)]
    pub approval_decision: Option<AgentApprovalDecision>,
    #[serde(default)]
    pub notes_access: Option<bool>,
    #[serde(default)]
    pub acp_agent_id: Option<String>,
    #[serde(default)]
    pub acp_session_id: Option<String>,
    #[serde(default)]
    pub worktree_path: Option<String>,
    #[serde(default)]
    pub branch: Option<String>,
    #[serde(default)]
    pub env_mode: Option<String>,
    #[serde(default)]
    pub target_device_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preset_id: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub switched_tools: BTreeMap<String, bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct AgentsSendResult {
    pub thread: AgentThread,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct AgentsForkParams {
    pub thread_id: String,
    #[serde(default)]
    pub from_message_id: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct AgentsRenameParams {
    pub thread_id: String,
    pub title: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct AgentsDeleteParams {
    pub thread_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct AgentsDeleteResult {
    pub deleted: bool,
    pub thread_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct AgentChangeStatusUpdate {
    pub message_id: String,
    pub change_id: String,
    /// `"applied" | "rejected" | "pending"`
    pub status: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct AgentQuestionAnswerUpdate {
    pub message_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub option_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_answer: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct AgentsRecordTurnParams {
    #[serde(default)]
    pub thread_id: Option<String>,
    /// The user's message with this id leaves the thread: it was not sent, and is in its field again.
    #[serde(default)]
    pub withdraw_message_id: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub project: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub mode: Option<AgentMode>,
    #[serde(default)]
    pub user_message: Option<String>,
    #[serde(default)]
    pub assistant_message: Option<String>,
    #[serde(default)]
    pub thinking: Option<String>,
    #[serde(default)]
    pub work_log: Option<String>,
    #[serde(default)]
    pub changed_files: Option<Vec<String>>,
    #[serde(default)]
    pub proposed_changes: Option<Vec<AgentProposedChange>>,
    #[serde(default)]
    pub question: Option<AgentQuestionCard>,
    #[serde(default)]
    pub drawings: Option<Vec<AgentDrawingPreview>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin_events: Option<Vec<PluginTranscriptEventDto>>,
    #[serde(default)]
    pub change_status_update: Option<AgentChangeStatusUpdate>,
    #[serde(default)]
    pub question_answer_update: Option<AgentQuestionAnswerUpdate>,
    #[serde(default)]
    pub notes_access: Option<bool>,
    #[serde(default)]
    pub acp_agent_id: Option<String>,
    #[serde(default)]
    pub acp_session_id: Option<String>,
    #[serde(default)]
    pub worktree_path: Option<String>,
    #[serde(default)]
    pub branch: Option<String>,
    #[serde(default)]
    pub env_mode: Option<String>,
    #[serde(default)]
    pub target_device_id: Option<String>,
    #[serde(default)]
    pub parent_thread_id: Option<String>,
    #[serde(default)]
    pub fork_from_message_id: Option<String>,
    #[serde(default)]
    pub branch_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preset_id: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub switched_tools: BTreeMap<String, bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct CodeProjectSummary {
    pub id: String,
    pub name: String,
    pub path: String,
    pub branch: String,
    pub dirty_count: usize,
    pub worktree_count: usize,
    pub open_threads: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ProjectsListResult {
    pub projects: Vec<CodeProjectSummary>,
}
