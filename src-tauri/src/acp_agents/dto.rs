//! Public IPC DTOs for ACP coding agents, usage/limits, secret drops, Tailscale pairing, and
//! GUI host sharing (`acpShare`).

use std::collections::BTreeMap;

use brulion_acp::devices;
use serde::{Deserialize, Serialize};

use crate::paths::PersistedAcpDevice;

/// Simple `{ ok: bool }` acknowledgment DTO.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AcpOkDto {
    pub ok: bool,
}

/// One discovered local ACP-capable coding agent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AcpAgentInfoDto {
    pub id: String,
    pub name: String,
    pub command: String,
    pub args: Vec<String>,
    pub installed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolved_path: Option<String>,
    pub protocol: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// Summary of the currently active ACP session returned by `acp_discover_agents`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AcpActiveSessionSummaryDto {
    pub session_id: String,
    pub agent_id: String,
    pub agent_name: String,
    pub working_dir: String,
    pub status: String,
}

/// Response of `acp_discover_agents`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AcpDiscoverResultDto {
    pub agents: Vec<AcpAgentInfoDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_session: Option<AcpActiveSessionSummaryDto>,
}

/// Capabilities reported by the ACP agent during `initialize`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AcpCapabilitiesDto {
    pub agent_name: String,
    pub agent_version: String,
    pub images: bool,
    pub embedded_context: bool,
    pub resumes: bool,
    pub protocol_version: i32,
}

/// Response of `acp_session_start`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AcpSessionStartDto {
    pub session_id: String,
    pub agent_id: String,
    pub working_dir: String,
    pub capabilities: AcpCapabilitiesDto,
    pub status: String,
    #[serde(default)]
    pub notes_access: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_device_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_device_name: Option<String>,
}

/// Persisted custom ACP agent entry returned by `acp_agents_manage`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PersistedAcpAgentDto {
    pub id: String,
    pub name: String,
    pub command: String,
    pub args: Vec<String>,
}

/// Response of `acp_agents_manage`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AcpAgentsManageDto {
    pub agents: Vec<AcpAgentInfoDto>,
    pub custom_agents: Vec<PersistedAcpAgentDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

/// Response of `acp_session_set_option`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AcpSessionOptionResultDto {
    pub ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_info: Option<AcpSessionInfoDto>,
}

/// Response of `acp_session_queue` and `acp_session_resume_queue`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AcpQueueResultDto {
    pub ok: bool,
    pub queued_prompts: Vec<String>,
    pub queue_held: bool,
    pub status: String,
}

/// Specification for starting a local or paired-remote ACP session bound to a thread.
#[derive(Debug, Clone, Default)]
pub struct LocalAcpSessionStartSpec {
    pub agent_id: String,
    pub working_dir: String,
    pub custom_command: Option<String>,
    pub custom_args: Option<Vec<String>>,
    pub target_device_id: Option<String>,
    pub project: String,
    pub branch: String,
    /// When `true`, attaches `brulion-cli mcp --vault <root>`; when `false`, strictly isolates
    /// the session from vault notes MCP access.
    pub notes_access: bool,
    pub resume_acp_session_id: Option<String>,
    /// Context prepended once to the first prompt turn of a fresh session (handoff history).
    pub first_prompt_context: Option<String>,
    /// Initial ACP config options (`option_id -> value`) applied on open / first prompt.
    pub initial_config: BTreeMap<String, String>,
    /// Initial boolean ACP config options (`option_id -> bool`) preserved across restarts.
    pub initial_bool_config: BTreeMap<String, bool>,
    /// Optional saved Brulion thread identifier for profile resolution & transcript audit logging.
    pub thread_id: Option<String>,
    /// Optional Agent Preset identifier (forwarded as `--preset` to MCP ONLY when `notes_access`).
    pub preset_id: Option<String>,
    /// Per-thread `switchedTools` overrides (forwarded as `--toolset` ONLY when `notes_access`).
    pub switched_tools: BTreeMap<String, bool>,
}

/// Response of `acp_session_send`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AcpSessionSendDto {
    pub ok: bool,
    pub turn_id: String,
}

/// One option offered by an ACP permission prompt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AcpPermissionOptionDto {
    pub id: String,
    pub name: String,
    pub kind: String,
}

/// Proposed file diff attached to an ACP permission prompt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AcpDiffDto {
    pub path: String,
    pub old_text: String,
    pub new_text: String,
}

/// Pending ACP tool-approval request presented as an interactive card in the UI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AcpApprovalRequestDto {
    pub request_id: String,
    pub title: String,
    pub kind: String,
    pub details: String,
    pub plan: String,
    pub options: Vec<AcpPermissionOptionDto>,
    pub diffs: Vec<AcpDiffDto>,
}

/// One user or assistant message in an ACP coding session transcript.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AcpMessageDto {
    pub id: String,
    pub role: String,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thoughts: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<String>,
    pub timestamp_ms: i64,
}

/// One selectable value of an ACP session config option (model, mode, effort, etc.).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AcpConfigChoiceDto {
    pub value: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub group: String,
}

/// One ACP session configuration option (model, mode, thought level, boolean flag).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AcpConfigOptionDto {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub category: String,
    pub boolean: bool,
    pub current_value: serde_json::Value,
    pub choices: Vec<AcpConfigChoiceDto>,
    pub via: String,
}

/// One slash command advertised by the ACP agent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AcpSlashCommandDto {
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub hint: String,
}

/// Context window & cost usage reported for an ACP session.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AcpSessionUsageDto {
    pub used: i64,
    pub size: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub currency: Option<String>,
}

/// Session-level metadata forwarded on `SessionChanged` (models, modes, configOptions, commands).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AcpSessionInfoDto {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
    pub options: Vec<AcpConfigOptionDto>,
    pub commands: Vec<AcpSlashCommandDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage: Option<AcpSessionUsageDto>,
}

/// One tool call observed during an ACP turn (`ActivityChanged`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AcpToolCallDto {
    pub id: String,
    pub title: String,
    pub kind: String,
    pub status: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub output: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diff: Option<AcpDiffDto>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub paths: Vec<String>,
    pub background: bool,
}

/// One plan entry observed during an ACP turn (`ActivityChanged`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AcpPlanEntryDto {
    pub content: String,
    pub status: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub priority: String,
}

/// Live tool calls and plan entries forwarded on `ActivityChanged`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AcpActivityDto {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub status: String,
    pub tools: Vec<AcpToolCallDto>,
    pub plan: Vec<AcpPlanEntryDto>,
}

/// Live event emitted on `"brulion://acp-event"` and buffered for `acp_session_poll`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AcpEventDto {
    pub session_id: String,
    /// `"delta" | "toolApproval" | "toolApprovalResolved" | "sessionInfo" | "activity" | "status" | "pluginAudit" | "done" | "error"`
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delta: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thoughts: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stop_reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approval: Option<AcpApprovalRequestDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_info: Option<AcpSessionInfoDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub activity: Option<AcpActivityDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin_event: Option<brulion_app_shell::PluginTranscriptEventDto>,
    pub timestamp_ms: i64,
}

/// Response of `acp_session_poll`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AcpSessionPollDto {
    pub session_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub acp_session_id: Option<String>,
    pub agent_id: String,
    pub agent_name: String,
    pub working_dir: String,
    pub status: String,
    #[serde(default)]
    pub notes_access: bool,
    pub capabilities: AcpCapabilitiesDto,
    pub messages: Vec<AcpMessageDto>,
    pub pending_approvals: Vec<AcpApprovalRequestDto>,
    pub events: Vec<AcpEventDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_info: Option<AcpSessionInfoDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub activity: Option<AcpActivityDto>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub queued_prompts: Vec<String>,
    #[serde(default)]
    pub queue_held: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Per-model token & API-equivalent USD cost breakdown from `brulion-agentusage`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentUsageModelDto {
    pub model: String,
    pub normalized_model: String,
    pub provider: String,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_read_tokens: u64,
    pub cache_write_tokens: u64,
    pub reasoning_tokens: u64,
    pub total_tokens: u64,
    pub requests: u64,
    pub estimated_cost_usd: f64,
    pub cost_known: bool,
}

/// Per-provider token & cost summary from `brulion-agentusage`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentUsageProviderDto {
    pub provider: String,
    pub found: bool,
    pub files: u32,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_read_tokens: u64,
    pub cache_write_tokens: u64,
    pub total_tokens: u64,
    pub requests: u64,
    pub estimated_cost_usd: f64,
}

/// Daily token & cost summary entry from `brulion-agentusage`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentUsageDayDto {
    pub date: String,
    pub total_tokens: u64,
    pub requests: u64,
    pub estimated_cost_usd: f64,
}

/// Response of `agent_usage_summary`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentUsageSummaryDto {
    pub days: u32,
    pub prices_as_of: String,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cached_tokens: u64,
    pub cache_read_tokens: u64,
    pub cache_write_tokens: u64,
    pub reasoning_tokens: u64,
    pub total_tokens: u64,
    pub requests: u64,
    pub estimated_cost_usd: f64,
    pub cost_known: bool,
    pub providers: Vec<AgentUsageProviderDto>,
    pub models: Vec<AgentUsageModelDto>,
    pub daily: Vec<AgentUsageDayDto>,
}

/// One subscription quota window from `brulion-agentlimits`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentLimitWindowDto {
    pub id: String,
    pub label: String,
    pub kind: String,
    pub used_percent: f64,
    pub level: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resets_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resets_at_ms: Option<i64>,
}

/// One local coding-agent subscription account inspected via `brulion-agentlimits`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentLimitAccountDto {
    pub provider: String,
    pub account_label: String,
    pub plan: String,
    pub signed_in: bool,
    pub status: String,
    pub windows: Vec<AgentLimitWindowDto>,
}

/// Response of `agent_limits_status`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentLimitsStatusDto {
    pub accounts: Vec<AgentLimitAccountDto>,
}

/// Metadata for one active ephemeral Secret Drop file (never contains the secret value).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SecretDropInfoDto {
    pub id: String,
    pub owner: String,
    pub label: String,
    pub file_path: String,
    pub created_at_ms: i64,
    pub expires_at_ms: i64,
    pub masked_preview: String,
}

/// Response of `secret_drop_list_or_discard`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SecretDropListDto {
    pub drops: Vec<SecretDropInfoDto>,
    pub discarded_count: usize,
}

/// One Tailscale peer in the local tailnet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TailscalePeerDto {
    pub dns_name: String,
    pub host_name: String,
    pub os: String,
    pub online: bool,
    pub is_own_device: bool,
}

/// Local Tailscale status returned by `acp_devices_manage`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TailscaleStatusDto {
    pub available: bool,
    pub running: bool,
    pub backend_state: String,
    pub dns_name: String,
    pub host_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ipv4: Option<String>,
    pub login: String,
    pub display_name: String,
    pub tailnet: String,
    pub peers: Vec<TailscalePeerDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Public masked DTO for a paired remote ACP device (never exposes the bearer token).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AcpPairedDeviceDto {
    pub id: String,
    pub name: String,
    pub host: String,
    pub url: String,
    pub has_token: bool,
    pub tailnet_trusted: bool,
    pub trust_reason: String,
    pub device_kind: String,
    pub scopes: Vec<String>,
    pub agents: Vec<String>,
    pub paired_at: String,
}

impl From<&PersistedAcpDevice> for AcpPairedDeviceDto {
    fn from(dev: &PersistedAcpDevice) -> Self {
        let kind =
            devices::device_kind_from(&dev.device_kind).unwrap_or(devices::DeviceKind::Computer);
        Self {
            id: dev.id.clone(),
            name: if dev.name.is_empty() {
                dev.host.clone()
            } else {
                dev.name.clone()
            },
            host: dev.host.clone(),
            url: dev.url.clone(),
            has_token: !dev.token.is_empty(),
            tailnet_trusted: dev.tailnet_trusted,
            trust_reason: dev.trust_reason.clone(),
            device_kind: devices::device_kind_name(kind).to_owned(),
            scopes: devices::scope_names(devices::Scopes::ALL),
            agents: dev.agents.clone(),
            paired_at: dev.paired_at.clone(),
        }
    }
}

/// Result of parsing and trust-checking a remote Brulion ACP host offer (`brulion://`, URL, or
/// synced `.brulion/config.json` offer).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AcpInspectedOfferDto {
    pub valid: bool,
    pub url: String,
    pub host: String,
    pub display_name: String,
    pub is_tailnet_host: bool,
    pub ask_whois: bool,
    pub serve_header: bool,
    pub trusted: bool,
    pub trust_reason: String,
    pub has_pairing_code: bool,
    pub has_token: bool,
    pub agents: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// One notebook-advertised host offer parsed from `.brulion/config.json` via
/// `brulion_acp::hostoffer::host_offers`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AcpNotebookOfferDto {
    pub url: String,
    pub host: String,
    pub agents: Vec<String>,
}

/// Response of `acp_devices_manage`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AcpDevicesManageDto {
    pub ok: bool,
    pub action: String,
    pub tailscale: TailscaleStatusDto,
    pub devices: Vec<AcpPairedDeviceDto>,
    pub notebook_offers: Vec<AcpNotebookOfferDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inspected_offer: Option<AcpInspectedOfferDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

/// One paired client granted access to this computer's shared ACP agents (`acpShare`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AcpShareClientDto {
    pub id: String,
    pub name: String,
    pub last_used: String,
    pub scopes: Vec<String>,
}

/// Public snapshot of GUI Host Sharing (`acpShare`) returned by `acp_share_*` commands.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AcpShareStatusDto {
    pub running: bool,
    /// `"stopped" | "running" | "error"`
    pub state: String,
    pub port: u16,
    pub lan_url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tailscale_url: Option<String>,
    pub tailscale_available: bool,
    pub use_tailscale: bool,
    pub trust_tailnet: bool,
    pub cli_available: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pairing_code: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pairing_uri: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pairing_expires_at_ms: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pairing_qr_svg: Option<String>,
    pub paired_clients: Vec<AcpShareClientDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}
