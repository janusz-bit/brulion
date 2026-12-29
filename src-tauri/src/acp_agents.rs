//! Wave 12B: Real ACP Coding Agents (`brulion-acp`), Token Usage & API-Equivalent Cost Tracking
//! (`brulion-agentusage`), Subscription Rate Limits (`brulion-agentlimits`), Ephemeral Secret Drop
//! Cards (`brulion-secretdrop`), and Remote ACP Device Pairing / Tailscale Trust
//! (`brulion-tailscale`).
//!
//! Security and cross-platform invariants:
//! * Zero unsafe code (`#![forbid(unsafe_code)]`) and compiles cleanly with `-D warnings` on both
//!   `x86_64-unknown-linux-gnu` and `aarch64-linux-android`.
//! * Ephemeral Secret Drop files are created owner-only (`0o600` inside a `0o700` run folder on
//!   Unix) via [`brulion_secretdrop::SecretDrop`] with lifetimes bounded to
//!   [`brulion_secretdrop::MAX_LIFETIME_MS`], never persisted in `shell-state.json`, never logged
//!   or echoed in `Debug` output, and swept on expiry, session stop, or explicit discard.
//! * Paired remote ACP device bearer tokens live exclusively in `shell-state.json` (`0o600` on
//!   Unix) with redacted `Debug` output and masked DTOs (`hasToken: bool`).
//! * Because [`brulion_acp::Client`] uses a `!Send` line sink, every live ACP subprocess session
//!   owns its [`Client`] on a dedicated OS worker thread bridged by `std::sync::mpsc`.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::env;
use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::UdpSocket;
#[cfg(unix)]
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
#[cfg(unix)]
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use brulion_acp::{
    Block, CODE_META_KEY, Client, ClientEvent, CodeSession, Failure as AcpFailure, LineSink,
    McpServer, PROTOCOL_VERSION, Permission, SCRATCH_PROJECT, SessionInfo, TurnInput, TurnState,
    Via, devices, hostoffer, is_project_id, project_slug,
    remote::{self, End, RemoteTurnState, StreamEvent},
};
use brulion_agentlimits::{
    Failure as LimitsFailure, Kind as LimitWindowKind, Level as LimitLevel, Limits, MAX_BODY_BYTES,
    Provider, credentials_file, failure_code, level_of, read_credentials, usage_from_result,
    usage_request,
};
use brulion_agentusage::{
    PRICES_AS_OF, ReadOptions, cache_file_for, last_days, normalized_model, price_of, read_history,
    report, source_of,
};
use brulion_host::{Clock, Header as HostHeader, HttpError, HttpResponse, HttpResult};
use brulion_qtjson::{Object as QtObject, Value as QtValue, parse as parse_qtjson};
use brulion_qurl::{ParsingMode, Url as QUrl, UrlQuery};
use brulion_secretdrop::{MAX_LIFETIME_MS, SecretDrop, SecretFs, sweep as sweep_secret_drops};
use brulion_tailscale::local_api::{
    Environment as TailscaleEnvironment, LocalApi, LocalSocket, ProgramOutput, SocketError,
    SpawnError, Spawner as TailscaleSpawner, default_program as default_tailscale_program,
    default_socket_path as default_tailscale_socket_path,
};
use brulion_tailscale::{
    HostAddress, Identity as TailscaleIdentity, PeerFacts, Status as TailscaleStatus, TrustPlan,
    decide, is_tailnet_host, is_tailnet_name, plan_trust,
};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, Runtime};

use crate::acp_delivery::{AcpDeliveryDto, Deliveries, Offer, Ticket};
use crate::acp_remote_stream::{
    AnswerSink, HttpAnswer, LinkFailure, RemoteAgentTarget, RemoteLink, UNSENT_LIMIT_MS,
};
use crate::backend::AppBackend;
use crate::paths::{
    PersistedAcpAgentConfig, PersistedAcpDevice, PersistedAcpShareConfig, PersistedAcpState,
    load_acp_state, save_acp_state,
};
use crate::sync::{build_http_client, execute_http_request};

/// Tauri event name emitted for live ACP session updates (`delta`, `toolApproval`, `status`,
/// `done`, `error`).
pub const ACP_EVENT: &str = "brulion://acp-event";

/// Maximum duration `acp_session_start` waits synchronously for the ACP `initialize` +
/// `session/new` handshake before returning `"starting"` and continuing asynchronously.
const STARTUP_HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(4);

/// The `stopReason` of an `error` event whose message is offered back to its window.
const UNSENT_STOP_REASON: &str = "unsent";

/// How long a window has to take a message back; then its thread says why it was not sent.
const TAKE_BACK_LIMIT: Duration = Duration::from_secs(10);

/// How long the computer waits for the end of a turn before it says that it still runs.
const TURN_WAIT_SECONDS: i32 = 25;

/// How long a session that is stopped still tries to say so to a paired computer.
const REMOTE_FLUSH_LIMIT: Duration = Duration::from_secs(2);

/// Maximum buffered ACP events kept per session for `acp_session_poll`.
const MAX_BUFFERED_EVENTS: usize = 500;

/// Maximum buffered chat messages kept per ACP session.
const MAX_SESSION_MESSAGES: usize = 400;

/// Default lifetime for an ephemeral Secret Drop when the caller omits `lifetimeSeconds` (5 min).
const DEFAULT_SECRET_LIFETIME_SECONDS: u64 = 5 * 60;

/// Default lookback window in days for `agent_usage_summary`.
const DEFAULT_USAGE_DAYS: u32 = 30;

/// Maximum lookback window in days for `agent_usage_summary`.
const MAX_USAGE_DAYS: u32 = 400;

/// HTTP timeout in milliseconds for subscription rate-limit probes.
const LIMITS_HTTP_TIMEOUT_MS: i32 = 12_000;

/// Global monotonic counter for session, turn, permission, and drop IDs.
static ID_SEQ: AtomicU64 = AtomicU64::new(1);

/// Global monotonic revision counter bumped whenever any live chat/ACP thread state changes,
/// waking long-polling `GET /acp/v1/chats?since=...` clients immediately.
static CHAT_LIVE_REVISION: AtomicU64 = AtomicU64::new(1);

/// Returns the current live-chat revision counter.
pub fn chat_live_revision() -> u64 {
    CHAT_LIVE_REVISION.load(Ordering::SeqCst)
}

/// Increments and returns the live-chat revision counter.
pub fn bump_chat_live_revision() -> u64 {
    CHAT_LIVE_REVISION.fetch_add(1, Ordering::SeqCst) + 1
}

type SessionRegistry = Arc<Mutex<HashMap<String, Arc<AcpSessionHandle>>>>;
type StartupReply = mpsc::Sender<Result<(), String>>;

fn next_id(prefix: &str) -> String {
    let seq = ID_SEQ.fetch_add(1, Ordering::Relaxed);
    let rand_tail = brulion_util::strings::random_text("0123456789abcdef", 8);
    format!("{prefix}_{seq}_{rand_tail}")
}

fn current_utc_ms() -> i64 {
    Timestamp::now().as_millisecond()
}

fn format_utc_iso(ms: i64) -> Option<String> {
    Timestamp::from_millisecond(ms)
        .ok()
        .map(|ts| ts.to_string())
}

fn i64_to_u64_clamped(v: i64) -> u64 {
    u64::try_from(v.max(0)).unwrap_or(0)
}

fn truncate_str(text: &str, max_chars: usize) -> String {
    let mut iter = text.chars();
    let collected: String = iter.by_ref().take(max_chars).collect();
    if iter.next().is_some() {
        format!("{collected}…")
    } else {
        collected
    }
}

/// Host wall-clock and monotonic clock implementation for `brulion_acp::Client`.
struct HostClock {
    started: Instant,
}

impl HostClock {
    fn new() -> Self {
        Self {
            started: Instant::now(),
        }
    }
}

impl Clock for HostClock {
    fn now_local(&self) -> jiff::civil::DateTime {
        let tz = TimeZone::system();
        tz.to_datetime(Timestamp::now())
    }

    fn now_utc_ms(&self) -> i64 {
        current_utc_ms()
    }

    fn monotonic_ms(&self) -> u64 {
        u64::try_from(self.started.elapsed().as_millis()).unwrap_or(u64::MAX)
    }
}

// ---------------------------------------------------------------------------
// Public IPC DTOs
// ---------------------------------------------------------------------------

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
    /// `"delta" | "toolApproval" | "toolApprovalResolved" | "sessionInfo" | "activity" | "status" | "done" | "error"`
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

// ---------------------------------------------------------------------------
// OS SecretFs implementation for brulion-secretdrop
// ---------------------------------------------------------------------------

#[derive(Default)]
struct OsSecretFs {
    locks: HashMap<String, File>,
}

impl fmt::Debug for OsSecretFs {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OsSecretFs")
            .field("held_locks", &self.locks.len())
            .finish()
    }
}

impl Drop for OsSecretFs {
    fn drop(&mut self) {
        // Explicitly release every held lock without removing its file: on Unix, a concurrent
        // `fork()` before `execve()` duplicates open fds referencing the same open file
        // description, so closing only this handle's fd would not release `flock` until the child
        // runs `execve()`. Leaving the lock file on disk preserves the invariant that a dropped
        // holder's run is still discovered and cleaned up by `sweep_secret_drops`.
        for (_, file) in self.locks.drain() {
            let _ = file.unlock();
        }
    }
}

/// `FILE_SHARE_READ | FILE_SHARE_WRITE` and no `FILE_SHARE_DELETE`: while any handle of a lock
/// file is open, nobody removes or renames it, so the file a handle locked is the one at its path.
#[cfg(windows)]
const LOCK_FILE_SHARE_MODE: u32 = 0x1 | 0x2;

impl OsSecretFs {
    /// Opens (creating it owner-only when missing) the lock file `path`, a link never.
    fn open_lock_file(path: &str) -> io::Result<File> {
        if fs::symlink_metadata(path).is_ok_and(|m| !m.file_type().is_file()) {
            return Err(io::Error::other("not a plain file"));
        }
        let mut opts = OpenOptions::new();
        opts.read(true).write(true).create(true);
        #[cfg(unix)]
        opts.mode(0o600);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt as _;
            opts.share_mode(LOCK_FILE_SHARE_MODE);
        }
        opts.open(path)
    }

    /// Whether the lock file `file` (locked) is still the file at `path`: a holder removes its
    /// lock file while it still holds it (Unix), so a handle opened before that removal locks a
    /// file no longer there; a link put in its place is never one.
    #[cfg(unix)]
    fn is_still_at(file: &File, path: &str) -> bool {
        use std::os::unix::fs::MetadataExt as _;
        match (file.metadata(), fs::symlink_metadata(path)) {
            (Ok(held), Ok(at_path)) => {
                at_path.file_type().is_file()
                    && held.dev() == at_path.dev()
                    && held.ino() == at_path.ino()
            }
            _ => false,
        }
    }

    /// Windows: no handle opened with [`LOCK_FILE_SHARE_MODE`] lets its file be removed or
    /// renamed, so the locked file is the one at `path` while it is open.
    #[cfg(not(unix))]
    fn is_still_at(_file: &File, path: &str) -> bool {
        fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_file())
    }
}

impl SecretFs for OsSecretFs {
    fn exists(&self, path: &str) -> bool {
        fs::symlink_metadata(path).is_ok()
    }

    fn is_dir(&self, path: &str) -> bool {
        fs::symlink_metadata(path).is_ok_and(|m| m.is_dir())
    }

    fn is_symlink(&self, path: &str) -> bool {
        fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink())
    }

    fn make_path(&mut self, path: &str) -> bool {
        fs::create_dir_all(path).is_ok()
    }

    fn make_dir(&mut self, path: &str) -> bool {
        fs::create_dir(path).is_ok()
    }

    fn make_private(&mut self, path: &str) -> bool {
        if self.is_symlink(path) {
            return false;
        }
        #[cfg(unix)]
        {
            fs::set_permissions(path, fs::Permissions::from_mode(0o700)).is_ok()
        }
        #[cfg(not(unix))]
        {
            self.is_dir(path)
        }
    }

    fn write_new_private_file(&mut self, path: &str, bytes: &[u8]) -> Result<bool, String> {
        let mut opts = OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        opts.mode(0o600);
        let mut file = opts.open(path).map_err(|e| e.to_string())?;
        #[cfg(unix)]
        if let Err(e) = file.set_permissions(fs::Permissions::from_mode(0o600)) {
            drop(file);
            let _ = fs::remove_file(path);
            return Err(e.to_string());
        }
        Ok(file.write_all(bytes).is_ok() && file.flush().is_ok())
    }

    fn remove_file(&mut self, path: &str) -> bool {
        fs::remove_file(path).is_ok()
    }

    fn remove_recursively(&mut self, path: &str) -> bool {
        fs::remove_dir_all(path).is_ok()
    }

    /// The system's own lock (`flock` on Unix, `LockFileEx` on Windows) on a handle of the lock
    /// file: the system lets go of it when its process ends however it ends (a crash, a kill, a
    /// power cut), so a lock file nobody holds — this version's, an earlier version's PID file —
    /// is free, with no PID to read or reuse. It is held per handle: another [`OsSecretFs`]
    /// of this process does not get a lock this one holds either.
    fn try_lock(&mut self, path: &str) -> bool {
        if self.locks.contains_key(path) {
            return false;
        }
        let Ok(file) = Self::open_lock_file(path) else {
            return false;
        };
        if file.try_lock().is_err() {
            return false;
        }
        if !Self::is_still_at(&file, path) {
            let _ = file.unlock();
            return false;
        }
        // Who holds it, for a person looking at the folder; nothing reads it back.
        if file.set_len(0).is_ok() {
            let _ = write!(&file, "{}", std::process::id());
        }
        self.locks.insert(path.to_owned(), file);
        true
    }

    fn unlock(&mut self, path: &str) {
        let held = self.locks.remove(path);
        // Unix: removed while still held, so whoever locks the file next finds it gone from its
        // path (`is_still_at`), then explicitly unlocked before closing the fd so a duplicate fd
        // inherited across a concurrent `fork()` before `execve()` cannot keep `flock` held.
        // Windows: unlock and close the handle before removing, since an open handle keeps the
        // file from being deleted.
        #[cfg(unix)]
        {
            let _ = fs::remove_file(path);
            if let Some(ref file) = held {
                let _ = file.unlock();
            }
            drop(held);
        }
        #[cfg(not(unix))]
        {
            if let Some(ref file) = held {
                let _ = file.unlock();
            }
            drop(held);
            let _ = fs::remove_file(path);
        }
    }

    fn run_folders(&self, base: &str) -> Vec<String> {
        let Ok(entries) = fs::read_dir(base) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with("run-")
                && !name.ends_with(".lock")
                && entry.file_type().is_ok_and(|ft| ft.is_dir())
            {
                out.push(name);
            }
        }
        out.sort();
        out
    }

    fn run_locks(&self, base: &str) -> Vec<String> {
        let Ok(entries) = fs::read_dir(base) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with("run-")
                && name.ends_with(".lock")
                && entry.file_type().is_ok_and(|ft| ft.is_file())
            {
                out.push(name);
            }
        }
        out.sort();
        out
    }
}

/// Manages ephemeral Secret Drop files for this process run without ever storing plaintext values.
struct SecretDropManager {
    drop: SecretDrop<OsSecretFs>,
    started: Instant,
    metas: Vec<SecretDropInfoDto>,
    /// The sweeper thread of [`SecretDropStore`] runs.
    sweeping: bool,
    /// The app ends: what is written from now on nobody would wipe.
    closed: bool,
}

impl fmt::Debug for SecretDropManager {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SecretDropManager")
            .field("base", &self.drop.base())
            .field("active_count", &self.metas.len())
            .finish()
    }
}

fn redact_secret_preview(secret_value: &str) -> String {
    let char_count = secret_value.chars().count();
    if char_count < 8 {
        "••••••".to_owned()
    } else {
        let prefix: String = secret_value.chars().take(2).collect();
        format!("{prefix}•••••• ({char_count} chars)")
    }
}

#[derive(Debug, Clone, Copy)]
struct DropClock {
    mono_ms: i64,
    wall_ms: i64,
}

impl SecretDropManager {
    fn new(base_dir: &str) -> Self {
        let mut sweeper = OsSecretFs::default();
        let _ = sweep_secret_drops(&mut sweeper, base_dir);
        Self {
            drop: SecretDrop::new(OsSecretFs::default(), base_dir),
            started: Instant::now(),
            metas: Vec::new(),
            sweeping: false,
            closed: false,
        }
    }

    fn mono_now_ms(&self) -> i64 {
        i64::try_from(self.started.elapsed().as_millis()).unwrap_or(i64::MAX)
    }

    fn tick_at(&mut self, mono_now: i64) -> usize {
        self.drop.tick(mono_now);
        let expired = self.drop.take_expired();
        let count = expired.len();
        if count > 0 {
            self.metas.retain(|meta| {
                !expired
                    .iter()
                    .any(|(owner, path)| owner == &meta.owner && path == &meta.file_path)
            });
        }
        self.metas
            .retain(|meta| self.drop.files(&meta.owner).contains(&meta.file_path));
        count
    }

    fn create_at(
        &mut self,
        owner: &str,
        label: &str,
        secret_value: &str,
        lifetime_seconds: Option<u64>,
        clock: DropClock,
    ) -> Result<SecretDropInfoDto, String> {
        let _ = self.tick_at(clock.mono_ms);
        let owner = owner.trim();
        let label = label.trim();
        if owner.is_empty() {
            return Err("Secret drop owner must not be empty".to_owned());
        }
        if secret_value.is_empty() {
            return Err("Secret value must not be empty".to_owned());
        }
        let secs = lifetime_seconds.unwrap_or(DEFAULT_SECRET_LIFETIME_SECONDS);
        let requested_ms = i64::try_from(secs.saturating_mul(1000)).unwrap_or(MAX_LIFETIME_MS);
        let lifetime_ms = requested_ms.clamp(1_000, MAX_LIFETIME_MS);
        let file_path = self
            .drop
            .write(owner, secret_value, lifetime_ms, clock.mono_ms)?;
        let info = SecretDropInfoDto {
            id: next_id("drop"),
            owner: owner.to_owned(),
            label: if label.is_empty() {
                "Secret".to_owned()
            } else {
                truncate_str(label, 80)
            },
            file_path,
            created_at_ms: clock.wall_ms,
            expires_at_ms: clock.wall_ms.saturating_add(lifetime_ms),
            masked_preview: redact_secret_preview(secret_value),
        };
        self.metas.push(info.clone());
        Ok(info)
    }

    fn list_at(&mut self, owner_filter: Option<&str>, mono_now: i64) -> SecretDropListDto {
        let expired = self.tick_at(mono_now);
        let filter = owner_filter.map(str::trim).filter(|s| !s.is_empty());
        let drops = self
            .metas
            .iter()
            .filter(|m| filter.is_none_or(|o| m.owner == o))
            .cloned()
            .collect();
        SecretDropListDto {
            drops,
            discarded_count: expired,
        }
    }

    fn discard_owner_at(&mut self, owner: &str, mono_now: i64) -> SecretDropListDto {
        let expired = self.tick_at(mono_now);
        let owner = owner.trim();
        let gone = self.drop.discard(owner);
        self.metas.retain(|m| m.owner != owner);
        SecretDropListDto {
            drops: self.metas.clone(),
            discarded_count: expired + gone,
        }
    }

    fn discard_all_at(&mut self, mono_now: i64) -> SecretDropListDto {
        let expired = self.tick_at(mono_now);
        let active = self.metas.len();
        self.drop.discard_all();
        self.metas.clear();
        SecretDropListDto {
            drops: Vec::new(),
            discarded_count: expired + active,
        }
    }

    /// Wipes every file of this run with the run's folder and lock, and takes no more secrets.
    fn close(&mut self) {
        self.closed = true;
        self.metas.clear();
        let base = self.drop.base().to_owned();
        // (The old one removes its files, its folder and its lock as it is dropped.)
        self.drop = SecretDrop::new(OsSecretFs::default(), &base);
    }
}

/// The Secret Drops of this run, with the thread that deletes each when its time is up. The
/// thread lives only while a secret does: it is started by the first one, sleeps until the
/// nearest deadline and ends with the last one.
#[derive(Debug)]
struct SecretDropStore {
    manager: Mutex<SecretDropManager>,
    /// A secret came (perhaps with a nearer deadline) or the store was closed.
    changed: Condvar,
}

impl SecretDropStore {
    fn new(base_dir: &str) -> Self {
        Self {
            manager: Mutex::new(SecretDropManager::new(base_dir)),
            changed: Condvar::new(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, SecretDropManager> {
        self.manager.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn create(
        self: &Arc<Self>,
        owner: &str,
        label: &str,
        secret_value: &str,
        lifetime_seconds: Option<u64>,
    ) -> Result<SecretDropInfoDto, String> {
        let mut manager = self.lock();
        if manager.closed {
            return Err("Brulion is closing: the secret was not written".to_owned());
        }
        // Before the file: a secret nobody would delete in time is not written at all.
        if !manager.sweeping {
            let store = Arc::clone(self);
            thread::Builder::new()
                .name("brulion-secret-sweeper".to_owned())
                .spawn(move || store.sweep_until_empty())
                .map_err(|e| format!("Cannot start the Secret Drop sweeper: {e}"))?;
            manager.sweeping = true;
        }
        let clock = DropClock {
            mono_ms: manager.mono_now_ms(),
            wall_ms: current_utc_ms(),
        };
        let created = manager.create_at(owner, label, secret_value, lifetime_seconds, clock);
        self.changed.notify_all();
        created
    }

    fn sweep_until_empty(&self) {
        let mut manager = self.lock();
        loop {
            let now = manager.mono_now_ms();
            manager.tick_at(now);
            let Some(deadline) = manager.drop.next_deadline() else {
                manager.sweeping = false;
                return;
            };
            let wait = u64::try_from(deadline.saturating_sub(now)).unwrap_or(0);
            manager = self
                .changed
                .wait_timeout(manager, Duration::from_millis(wait.max(1)))
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
    }

    fn close(&self) {
        self.lock().close();
        self.changed.notify_all();
    }
}

// ---------------------------------------------------------------------------
// Live ACP Session Runtime (dedicated OS worker thread per session)
// ---------------------------------------------------------------------------

#[cfg_attr(
    not(any(
        all(unix, not(any(target_os = "android", target_os = "ios"))),
        test,
        feature = "e2e"
    )),
    allow(dead_code)
)]
enum SessionMsg {
    /// The answer to a request of the stream to a paired computer ([`RemoteLink`]).
    Http(HttpAnswer),
    StdoutBytes(Vec<u8>),
    StdoutEof(String),
    StderrLine(String),
    Prompt {
        turn_id: String,
        prompt: String,
        pictures: Vec<AcpPromptPicture>,
        mode: Option<String>,
        ticket: Option<Ticket>,
        /// `Ok(true)` if the prompt joined the session queue; `Ok(false)` if dispatched immediately.
        reply: mpsc::Sender<Result<bool, String>>,
    },
    QueuePrompt {
        prompt: String,
        pictures: Vec<AcpPromptPicture>,
        ticket: Option<Ticket>,
        /// `Ok(true)` if queued; `Ok(false)` if dispatched immediately on an idle session.
        reply: mpsc::Sender<Result<bool, String>>,
    },
    SteerPrompt {
        prompt: String,
        pictures: Vec<AcpPromptPicture>,
        ticket: Option<Ticket>,
        /// `Ok(true)` if queued at the front; `Ok(false)` if dispatched immediately.
        reply: mpsc::Sender<Result<bool, String>>,
    },
    ResumeQueue {
        reply: mpsc::Sender<Result<bool, String>>,
    },
    SetOption {
        option_id: String,
        value: String,
        reply: mpsc::Sender<Result<(), String>>,
    },
    PermissionResponse {
        request_id: String,
        approved: bool,
        option_id: Option<String>,
        reply: mpsc::Sender<Result<(), String>>,
    },
    Cancel {
        reply: mpsc::Sender<Result<(), String>>,
    },
    Stop {
        reply: mpsc::Sender<()>,
    },
}

/// A picture that goes to the agent with a prompt: an image block where the agent takes pictures,
/// else a link to its file (`uri`, "" none).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AcpPromptPicture {
    pub name: String,
    pub mime_type: String,
    pub uri: String,
    pub data: Vec<u8>,
}

/// Snapshot of one live desktop ACP session exposed to `remote_threads` for `chatLive` / `chatRead`.
///
/// NOTE: Field layout is intentionally kept backward-compatible for struct-literal callers in
/// `remote_threads.rs` (Wave 1). Use [`AcpAgentsRuntime::session_poll_by_id`],
/// [`AcpAgentsRuntime::session_notes_access`], or [`AcpAgentsRuntime::session_acp_session_id`]
/// to inspect `notes_access` and `acp_session_id`.
#[cfg_attr(
    not(any(
        all(unix, not(any(target_os = "android", target_os = "ios"))),
        test,
        feature = "e2e"
    )),
    allow(dead_code)
)]
#[derive(Debug, Clone)]
pub(crate) struct AcpLiveSessionSnapshot {
    pub session_id: String,
    pub agent_id: String,
    pub agent_name: String,
    pub working_dir: String,
    pub project: String,
    pub branch: String,
    pub status: String,
    pub messages: Vec<AcpMessageDto>,
    pub pending_approvals: Vec<AcpApprovalRequestDto>,
    pub session_info: Option<AcpSessionInfoDto>,
    pub activity: Option<AcpActivityDto>,
    pub error: Option<String>,
    pub ended_at_ms: Option<i64>,
    pub queued_prompts: Vec<String>,
    pub queue_held: bool,
}

#[cfg_attr(
    not(any(
        all(unix, not(any(target_os = "android", target_os = "ios"))),
        test,
        feature = "e2e"
    )),
    allow(dead_code)
)]
#[derive(Debug, Clone)]
struct AcpSessionSnapshot {
    session_id: String,
    agent_id: String,
    agent_name: String,
    working_dir: String,
    project: String,
    branch: String,
    status: String,
    notes_access: bool,
    acp_session_id: String,
    capabilities: AcpCapabilitiesDto,
    messages: Vec<AcpMessageDto>,
    pending_approvals: Vec<AcpApprovalRequestDto>,
    events: Vec<AcpEventDto>,
    session_info: Option<AcpSessionInfoDto>,
    activity: Option<AcpActivityDto>,
    last_stderr: Option<String>,
    error: Option<String>,
    ended_at_ms: Option<i64>,
    queued_prompts: VecDeque<String>,
    queue_held: bool,
    /// Set by [`AcpAgentsRuntime::end_conversation`] once waiting prompts have been moved into
    /// `messages` for shutdown/handoff so turn-end queue draining never loses or duplicates them.
    conversation_ended: bool,
    /// The prompts of the queue that joined the conversation unanswered: their ids and texts.
    kept_prompts: Vec<(String, String)>,
}

impl AcpSessionSnapshot {
    fn push_event(&mut self, event: AcpEventDto) {
        self.events.push(event);
        if self.events.len() > MAX_BUFFERED_EVENTS {
            let excess = self.events.len() - MAX_BUFFERED_EVENTS;
            self.events.drain(0..excess);
        }
    }

    fn push_message(&mut self, msg: AcpMessageDto) {
        self.messages.push(msg);
        if self.messages.len() > MAX_SESSION_MESSAGES {
            let excess = self.messages.len() - MAX_SESSION_MESSAGES;
            self.messages.drain(0..excess);
        }
    }

    /// The answer being written ends as it stands: its turn was stopped or failed, and nothing
    /// tells its end any more ([`Client::cancel`]). Left as one still being written it would keep
    /// itself and everything said after it out of the saved thread, which waits for its end.
    fn end_unfinished_answer(&mut self) {
        let unfinished = |m: &AcpMessageDto| m.status.as_deref() == Some("streaming");
        self.messages
            .retain(|m| !unfinished(m) || !m.text.trim().is_empty());
        for message in self.messages.iter_mut().filter(|m| unfinished(m)) {
            message.status = Some("done".to_owned());
        }
    }

    /// The messages still waiting in line join the conversation unanswered: its agent is gone and
    /// the line goes with it, but not what the user wrote.
    fn keep_waiting_prompts(&mut self) {
        for prompt in std::mem::take(&mut self.queued_prompts) {
            let id = next_id("acp_msg");
            self.kept_prompts.push((id.clone(), prompt.clone()));
            self.push_message(AcpMessageDto {
                id,
                role: "user".to_owned(),
                text: prompt,
                thoughts: None,
                status: Some("done".to_owned()),
                turn_id: None,
                timestamp_ms: current_utc_ms(),
            });
        }
    }

    fn to_poll_dto(&self) -> AcpSessionPollDto {
        AcpSessionPollDto {
            session_id: self.session_id.clone(),
            acp_session_id: (!self.acp_session_id.is_empty()).then(|| self.acp_session_id.clone()),
            agent_id: self.agent_id.clone(),
            agent_name: self.agent_name.clone(),
            working_dir: self.working_dir.clone(),
            status: self.status.clone(),
            notes_access: self.notes_access,
            capabilities: self.capabilities.clone(),
            messages: self.messages.clone(),
            pending_approvals: self.pending_approvals.clone(),
            events: self.events.clone(),
            session_info: self.session_info.clone(),
            activity: self.activity.clone(),
            queued_prompts: self.queued_prompts.iter().cloned().collect(),
            queue_held: self.queue_held,
            error: self.error.clone(),
        }
    }

    fn to_summary_dto(&self) -> AcpActiveSessionSummaryDto {
        AcpActiveSessionSummaryDto {
            session_id: self.session_id.clone(),
            agent_id: self.agent_id.clone(),
            agent_name: self.agent_name.clone(),
            working_dir: self.working_dir.clone(),
            status: self.status.clone(),
        }
    }

    #[cfg_attr(
        not(any(
            all(unix, not(any(target_os = "android", target_os = "ios"))),
            test,
            feature = "e2e"
        )),
        allow(dead_code)
    )]
    fn to_live_snapshot(&self) -> AcpLiveSessionSnapshot {
        AcpLiveSessionSnapshot {
            session_id: self.session_id.clone(),
            agent_id: self.agent_id.clone(),
            agent_name: self.agent_name.clone(),
            working_dir: self.working_dir.clone(),
            project: self.project.clone(),
            branch: self.branch.clone(),
            status: self.status.clone(),
            messages: self.messages.clone(),
            pending_approvals: self.pending_approvals.clone(),
            session_info: self.session_info.clone(),
            activity: self.activity.clone(),
            error: self.error.clone(),
            ended_at_ms: self.ended_at_ms,
            queued_prompts: self.queued_prompts.iter().cloned().collect(),
            queue_held: self.queue_held,
        }
    }
}

pub(crate) fn build_no_redirect_http_client(
    connect_secs: u64,
    total_secs: u64,
) -> Result<tauri_plugin_http::reqwest::Client, String> {
    tauri_plugin_http::reqwest::Client::builder()
        .redirect(tauri_plugin_http::reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(connect_secs))
        .timeout(Duration::from_secs(total_secs))
        .build()
        .map_err(|e| format!("Cannot build HTTP client for remote ACP: {e}"))
}

struct AcpSessionHandle {
    snapshot: Arc<Mutex<AcpSessionSnapshot>>,
    tx: Mutex<mpsc::Sender<SessionMsg>>,
    child: Arc<Mutex<Option<Child>>>,
    #[cfg(test)]
    stdin_writer: Arc<Mutex<Option<ChildStdin>>>,
    /// Its agent runs on a paired computer: the stream to it ends with the session's thread.
    is_remote: bool,
}

impl fmt::Debug for AcpSessionHandle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let status = self
            .snapshot
            .lock()
            .map(|s| s.status.clone())
            .unwrap_or_else(|_| "locked".to_owned());
        f.debug_struct("AcpSessionHandle")
            .field("status", &status)
            .finish()
    }
}

impl AcpSessionHandle {
    fn send_msg(&self, msg: SessionMsg) -> Result<(), String> {
        let tx = self.tx.lock().unwrap_or_else(|e| e.into_inner());
        tx.send(msg)
            .map_err(|_| "ACP session worker is no longer running".to_owned())
    }

    fn kill_child(&self) {
        if self.is_remote {
            // (Nobody waits for the reply; a thread that is over already hears nothing.)
            let (reply, _) = mpsc::channel();
            let _ = self.send_msg(SessionMsg::Stop { reply });
        }
        let mut guard = self.child.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(mut child) = guard.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

struct SessionThreadCtx<R: Runtime> {
    app: AppHandle<R>,
    sessions: SessionRegistry,
    session_id: String,
    agent_id: String,
    working_dir: String,
    mcp_servers: Vec<McpServer>,
    session_meta: QtObject,
    resume_acp_session_id: Option<String>,
    /// Prepended once on the very first prompt turn of a fresh session (handoff history); cleared
    /// once dispatched.
    first_prompt_context: Option<String>,
    /// Initial ACP config options (`option_id -> value`) applied on open / first prompt when
    /// non-empty; cleared once applied.
    initial_config: BTreeMap<String, String>,
    /// Initial boolean ACP config options (`option_id -> bool`) preserved across restarts.
    initial_bool_config: BTreeMap<String, bool>,
    /// Set to `true` when `ClientEvent::SessionStarted` reports `resumed == true`.
    session_resumed: bool,
    snapshot: Arc<Mutex<AcpSessionSnapshot>>,
    rx: mpsc::Receiver<SessionMsg>,
    stdin_writer: Arc<Mutex<Option<ChildStdin>>>,
    child: Arc<Mutex<Option<Child>>>,
    /// The paired computer whose agent this is; `None`: one of this computer.
    remote: Option<RemoteAgentTarget>,
    /// Where the answers to the stream's requests go.
    http_answers: AnswerSink,
    /// The message its computer does not have yet ([`reconnect_with_prompt`]).
    unsent_prompt: Option<UnsentPrompt>,
    /// Those before it whose turns were stopped before the computer had them.
    stopped_unsent: Vec<UnsentPrompt>,
    startup_tx: Option<StartupReply>,
    /// The pictures of the prompts that wait in the queue, by the prompt's text (which names
    /// them: `remote_threads::keep_chat_pictures`).
    queued_pictures: HashMap<String, Vec<AcpPromptPicture>>,
    /// The tickets of the prompts that wait in the queue, by the prompt's text.
    queued_tickets: HashMap<String, VecDeque<Ticket>>,
}

impl<R: Runtime> SessionThreadCtx<R> {
    fn keep_queued_pictures(&mut self, prompt: &str, pictures: Vec<AcpPromptPicture>) {
        if !pictures.is_empty() {
            self.queued_pictures.insert(prompt.to_owned(), pictures);
        }
    }

    fn peek_queued_pictures(&self, prompt: &str) -> Vec<AcpPromptPicture> {
        self.queued_pictures
            .get(prompt)
            .cloned()
            .unwrap_or_default()
    }

    fn take_queued_pictures(&mut self, prompt: &str) -> Vec<AcpPromptPicture> {
        self.queued_pictures.remove(prompt).unwrap_or_default()
    }

    fn keep_queued_ticket(&mut self, prompt: &str, ticket: Option<Ticket>) {
        if let Some(ticket) = ticket {
            let tickets = self.queued_tickets.entry(prompt.to_owned()).or_default();
            tickets.push_back(ticket);
        }
    }

    fn take_queued_ticket(&mut self, prompt: &str) -> Option<Ticket> {
        let tickets = self.queued_tickets.get_mut(prompt)?;
        let ticket = tickets.pop_front();
        if tickets.is_empty() {
            self.queued_tickets.remove(prompt);
        }
        ticket
    }

    /// The prompt waits for its turn; `is_next`: before all others, and the line is let go.
    fn line_up(
        &mut self,
        prompt: String,
        pictures: Vec<AcpPromptPicture>,
        ticket: Option<Ticket>,
        is_next: bool,
    ) {
        {
            let mut guard = self.snapshot.lock().unwrap_or_else(|e| e.into_inner());
            if is_next {
                guard.queued_prompts.push_front(prompt.clone());
                guard.queue_held = false;
            } else {
                guard.queued_prompts.push_back(prompt.clone());
            }
        }
        self.keep_queued_pictures(&prompt, pictures);
        self.keep_queued_ticket(&prompt, ticket);
        bump_chat_live_revision();
    }

    /// As [`Self::give_back`]; where no window waits, what the thread is to say in its place.
    fn give_back_or_tell(
        &self,
        ticket: Option<Ticket>,
        message_id: String,
        reason: &str,
    ) -> Option<Offer> {
        (!self.give_back(ticket, &message_id, reason)).then(|| Offer {
            session_id: self.session_id.clone(),
            message_id,
            reason: reason.to_owned(),
        })
    }

    /// Offers the message `message_id` of the session back to its window, for `reason`. False: none
    /// waits for it.
    fn give_back(&self, ticket: Option<Ticket>, message_id: &str, reason: &str) -> bool {
        let offered = ticket.and_then(|ticket| {
            ticket.give_back(Offer {
                session_id: self.session_id.clone(),
                message_id: message_id.to_owned(),
                reason: reason.to_owned(),
            })
        });
        let Some(id) = offered else {
            return false;
        };
        let app = self.app.clone();
        thread::spawn(move || {
            thread::sleep(TAKE_BACK_LIMIT);
            // (The window was closed, or its page loaded anew.)
            let runtime = app.try_state::<AcpAgentsRuntime>();
            if let Some(offer) = runtime.and_then(|acp| acp.deliveries.take_back(&id)) {
                crate::remote_threads::tell_why_unsent(&app, &offer);
            }
        });
        true
    }
}

/// A message on its way to an agent of a paired computer.
#[derive(Debug)]
struct UnsentPrompt {
    turn_id: String,
    /// The message in the session ([`AcpMessageDto::id`]).
    message_id: String,
    prompt: String,
    pictures: Vec<AcpPromptPicture>,
    mode: Option<String>,
    /// The window that sent it waits to hear whether it is there.
    ticket: Option<Ticket>,
    /// It goes through a second stream already.
    is_second_try: bool,
    /// Its line in the stream, of one whose turn is over ([`set_aside_unsent`]).
    line: i64,
}

struct TurnTracker {
    turn_id: Option<String>,
    assistant_msg_id: Option<String>,
    prev_text: String,
    /// The stream to a paired computer's agent (it lives on the session's thread, as this does).
    link: Option<Rc<RemoteLink>>,
    /// The session with a paired computer's agent cannot go on, for this reason.
    end_reason: Option<String>,
}

impl TurnTracker {
    fn new() -> Self {
        Self {
            turn_id: None,
            assistant_msg_id: None,
            prev_text: String::new(),
            link: None,
            end_reason: None,
        }
    }

    fn reset(&mut self) {
        self.turn_id = None;
        self.assistant_msg_id = None;
        self.prev_text.clear();
    }
}

fn permission_to_dto(request_id: String, perm: &Permission) -> AcpApprovalRequestDto {
    AcpApprovalRequestDto {
        request_id,
        title: if perm.title.is_empty() {
            "Tool permission".to_owned()
        } else {
            perm.title.clone()
        },
        kind: perm.kind.clone(),
        details: perm.details.clone(),
        plan: perm.plan.clone(),
        options: perm
            .options
            .iter()
            .map(|opt| AcpPermissionOptionDto {
                id: opt.id.clone(),
                name: opt.name.clone(),
                kind: opt.kind.clone(),
            })
            .collect(),
        diffs: perm
            .diffs
            .iter()
            .map(|d| AcpDiffDto {
                path: d.path.clone(),
                old_text: d.old_text.clone(),
                new_text: d.new_text.clone(),
            })
            .collect(),
    }
}

fn choose_permission_option(
    approval: &AcpApprovalRequestDto,
    approved: bool,
    explicit_option_id: Option<&str>,
) -> String {
    if let Some(opt) = explicit_option_id.map(str::trim).filter(|s| !s.is_empty()) {
        return opt.to_owned();
    }
    if approved {
        approval
            .options
            .iter()
            .find(|o| o.kind.starts_with("allow"))
            .or_else(|| approval.options.first())
            .map(|o| o.id.clone())
            .unwrap_or_default()
    } else {
        approval
            .options
            .iter()
            .find(|o| o.kind.starts_with("reject"))
            .map(|o| o.id.clone())
            .unwrap_or_default()
    }
}

fn format_acp_failure(failure: &AcpFailure, stderr_hint: Option<&str>) -> String {
    let base = if failure.detail.trim().is_empty() {
        format!("{:?}", failure.kind)
    } else {
        failure.detail.trim().to_owned()
    };
    match stderr_hint.map(str::trim).filter(|s| !s.is_empty()) {
        Some(hint) if !base.contains(hint) => format!("{base} ({hint})"),
        _ => base,
    }
}

fn emit_and_buffer_event<R: Runtime>(
    app: &AppHandle<R>,
    snapshot: &Arc<Mutex<AcpSessionSnapshot>>,
    event: AcpEventDto,
) {
    {
        let mut guard = snapshot.lock().unwrap_or_else(|e| e.into_inner());
        guard.push_event(event.clone());
    }
    bump_chat_live_revision();
    if let Err(err) = app.emit(ACP_EVENT, &event) {
        log::warn!("Failed to emit {ACP_EVENT}: {err}");
    }
}

fn qt_value_to_serde(val: &QtValue) -> serde_json::Value {
    match val {
        QtValue::Null | QtValue::Undefined => serde_json::Value::Null,
        QtValue::Bool(b) => serde_json::Value::Bool(*b),
        QtValue::Integer(n) => serde_json::Value::Number((*n).into()),
        QtValue::Double(n) => serde_json::Number::from_f64(*n)
            .map_or(serde_json::Value::Null, serde_json::Value::Number),
        QtValue::String(s) => serde_json::Value::String(s.as_str().to_owned()),
        QtValue::Array(items) => {
            serde_json::Value::Array(items.iter().map(qt_value_to_serde).collect())
        }
        QtValue::Object(map) => {
            let mut out = serde_json::Map::new();
            for (k, v) in map.iter() {
                out.insert(k.as_str().to_owned(), qt_value_to_serde(v));
            }
            serde_json::Value::Object(out)
        }
    }
}

fn session_info_to_dto(info: &SessionInfo) -> AcpSessionInfoDto {
    let options = info
        .options
        .iter()
        .map(|opt| AcpConfigOptionDto {
            id: opt.id.clone(),
            name: opt.name.clone(),
            description: opt.description.clone(),
            category: opt.category.clone(),
            boolean: opt.boolean,
            current_value: qt_value_to_serde(&opt.current),
            choices: opt
                .choices
                .iter()
                .map(|c| AcpConfigChoiceDto {
                    value: c.value.clone(),
                    name: c.name.clone(),
                    description: c.description.clone(),
                    group: c.group.clone(),
                })
                .collect(),
            via: match opt.via {
                Via::Config => "config".to_owned(),
                Via::Mode => "mode".to_owned(),
                Via::Model => "model".to_owned(),
            },
        })
        .collect();
    let commands = info
        .commands
        .iter()
        .map(|c| AcpSlashCommandDto {
            name: c.name.clone(),
            description: c.description.clone(),
            hint: c.hint.clone(),
        })
        .collect();
    let usage = if info.usage.used > 0 || info.usage.size > 0 || info.usage.cost >= 0.0 {
        Some(AcpSessionUsageDto {
            used: info.usage.used,
            size: info.usage.size,
            cost: (info.usage.cost >= 0.0).then_some(info.usage.cost),
            currency: (!info.usage.currency.is_empty()).then(|| info.usage.currency.clone()),
        })
    } else {
        None
    };
    AcpSessionInfoDto {
        title: info.title.clone(),
        options,
        commands,
        usage,
    }
}

fn turn_state_to_activity_dto(state: &TurnState) -> AcpActivityDto {
    let tools = state
        .tools
        .iter()
        .map(|t| AcpToolCallDto {
            id: t.id.clone(),
            title: t.title.clone(),
            kind: t.kind.clone(),
            status: t.status.clone(),
            output: t.output.clone(),
            diff: t.diff.as_ref().map(|d| AcpDiffDto {
                path: d.path.clone(),
                old_text: d.old_text.clone(),
                new_text: d.new_text.clone(),
            }),
            paths: t.paths.clone(),
            background: t.background,
        })
        .collect();
    let plan = state
        .plan
        .iter()
        .map(|p| AcpPlanEntryDto {
            content: p.content.clone(),
            status: p.status.clone(),
            priority: p.priority.clone(),
        })
        .collect();
    AcpActivityDto {
        status: state.status.clone(),
        tools,
        plan,
    }
}

fn make_status_event(
    session_id: &str,
    status: &str,
    message: Option<String>,
    turn_id: Option<String>,
) -> AcpEventDto {
    AcpEventDto {
        session_id: session_id.to_owned(),
        kind: "status".to_owned(),
        turn_id,
        text: None,
        delta: None,
        thoughts: None,
        status: Some(status.to_owned()),
        message,
        stop_reason: None,
        error: None,
        approval: None,
        session_info: None,
        activity: None,
        timestamp_ms: current_utc_ms(),
    }
}

/// The agent of the paired computer has the message of the turn, and those before it.
fn let_go_of_unsent<R: Runtime>(ctx: &mut SessionThreadCtx<R>, tracker: &TurnTracker) {
    if let Some(link) = &tracker.link {
        link.forget_prompt();
    }
    ctx.unsent_prompt = None;
    ctx.stopped_unsent.clear();
}

/// The turn is stopped while its message is on its way: it is still followed, and one that was not
/// even written into the stream goes back at once. Answers as [`settle_stopped`].
fn set_aside_unsent<R: Runtime>(
    ctx: &mut SessionThreadCtx<R>,
    tracker: &TurnTracker,
) -> Option<Offer> {
    let link = tracker.link.as_ref()?;
    let mut unsent = ctx.unsent_prompt.take()?;
    if let Some(line) = link.prompt_line() {
        unsent.line = line;
        ctx.stopped_unsent.push(unsent);
        return None;
    }
    link.forget_prompt();
    let reason = LinkFailure::Stopped.text(link.target());
    ctx.give_back_or_tell(unsent.ticket, unsent.message_id, &reason)
}

fn handle_client_events<R: Runtime>(
    ctx: &mut SessionThreadCtx<R>,
    client: &mut Client,
    tracker: &mut TurnTracker,
) {
    let events = client.take_events();
    for ev in events {
        match ev {
            ClientEvent::SessionStarted {
                session_id,
                resumed,
                ..
            } => {
                ctx.session_resumed = resumed;
                if !session_id.is_empty() {
                    let mut guard = ctx.snapshot.lock().unwrap_or_else(|e| e.into_inner());
                    guard.acp_session_id = session_id;
                }
                let event = make_status_event(
                    &ctx.session_id,
                    "ready",
                    Some(if resumed {
                        "ACP session resumed".to_owned()
                    } else {
                        "ACP session established".to_owned()
                    }),
                    tracker.turn_id.clone(),
                );
                emit_and_buffer_event(&ctx.app, &ctx.snapshot, event);
            }
            ClientEvent::Opened { .. } => {
                ctx.initial_config.clear();
                ctx.initial_bool_config.clear();
                let real_sid = client.session_id(&ctx.session_id);
                let caps = AcpCapabilitiesDto {
                    agent_name: if client.agent_name().is_empty() {
                        ctx.agent_id.clone()
                    } else {
                        client.agent_name().to_owned()
                    },
                    agent_version: client.agent_version().to_owned(),
                    images: client.takes_images(),
                    embedded_context: client.takes_embedded(),
                    resumes: client.resumes(),
                    protocol_version: PROTOCOL_VERSION,
                };
                {
                    let mut guard = ctx.snapshot.lock().unwrap_or_else(|e| e.into_inner());
                    if !caps.agent_name.is_empty() {
                        guard.agent_name = caps.agent_name.clone();
                    }
                    if !real_sid.is_empty() {
                        guard.acp_session_id = real_sid;
                    }
                    guard.capabilities = caps;
                    if guard.status == "starting" {
                        guard.status = "ready".to_owned();
                    }
                }
                if let Some(reply) = ctx.startup_tx.take() {
                    let _ = reply.send(Ok(()));
                }
                let event = make_status_event(
                    &ctx.session_id,
                    "ready",
                    Some("ACP agent ready".to_owned()),
                    None,
                );
                emit_and_buffer_event(&ctx.app, &ctx.snapshot, event);
            }
            ClientEvent::Progress { text, thoughts, .. } => {
                let_go_of_unsent(ctx, tracker);
                let delta = text
                    .strip_prefix(&tracker.prev_text)
                    .unwrap_or(&text)
                    .to_owned();
                tracker.prev_text.clone_from(&text);
                let msg_id = tracker
                    .assistant_msg_id
                    .get_or_insert_with(|| next_id("acp_msg"))
                    .clone();
                let thoughts_opt = if thoughts.is_empty() {
                    None
                } else {
                    Some(thoughts.clone())
                };
                {
                    let mut guard = ctx.snapshot.lock().unwrap_or_else(|e| e.into_inner());
                    if let Some(existing) = guard.messages.iter_mut().find(|m| m.id == msg_id) {
                        existing.text = text.clone();
                        existing.thoughts = thoughts_opt.clone();
                        existing.status = Some("streaming".to_owned());
                    } else {
                        guard.push_message(AcpMessageDto {
                            id: msg_id,
                            role: "assistant".to_owned(),
                            text: text.clone(),
                            thoughts: thoughts_opt.clone(),
                            status: Some("streaming".to_owned()),
                            turn_id: tracker.turn_id.clone(),
                            timestamp_ms: current_utc_ms(),
                        });
                    }
                }
                let event = AcpEventDto {
                    session_id: ctx.session_id.clone(),
                    kind: "delta".to_owned(),
                    turn_id: tracker.turn_id.clone(),
                    text: Some(text),
                    delta: Some(delta),
                    thoughts: thoughts_opt,
                    status: Some("working".to_owned()),
                    message: None,
                    stop_reason: None,
                    error: None,
                    approval: None,
                    session_info: None,
                    activity: None,
                    timestamp_ms: current_utc_ms(),
                };
                emit_and_buffer_event(&ctx.app, &ctx.snapshot, event);
            }
            ClientEvent::Status { text, .. } => {
                let event = make_status_event(
                    &ctx.session_id,
                    "working",
                    if text.is_empty() { None } else { Some(text) },
                    tracker.turn_id.clone(),
                );
                emit_and_buffer_event(&ctx.app, &ctx.snapshot, event);
            }
            ClientEvent::PermissionAsked { permission, .. } => {
                let_go_of_unsent(ctx, tracker);
                let req_id = next_id("perm");
                let dto = permission_to_dto(req_id, &permission);
                {
                    let mut guard = ctx.snapshot.lock().unwrap_or_else(|e| e.into_inner());
                    guard.status = "waiting_approval".to_owned();
                    guard.pending_approvals.push(dto.clone());
                }
                let event = AcpEventDto {
                    session_id: ctx.session_id.clone(),
                    kind: "toolApproval".to_owned(),
                    turn_id: tracker.turn_id.clone(),
                    text: None,
                    delta: None,
                    thoughts: None,
                    status: Some("waiting_approval".to_owned()),
                    message: Some(dto.title.clone()),
                    stop_reason: None,
                    error: None,
                    approval: Some(dto),
                    session_info: None,
                    activity: None,
                    timestamp_ms: current_utc_ms(),
                };
                emit_and_buffer_event(&ctx.app, &ctx.snapshot, event);
            }
            ClientEvent::Finished {
                text, stop_reason, ..
            } => {
                let_go_of_unsent(ctx, tracker);
                let turn_id = tracker.turn_id.clone();
                let msg_id = tracker
                    .assistant_msg_id
                    .clone()
                    .unwrap_or_else(|| next_id("acp_msg"));
                {
                    let mut guard = ctx.snapshot.lock().unwrap_or_else(|e| e.into_inner());
                    if let Some(existing) = guard.messages.iter_mut().find(|m| m.id == msg_id) {
                        if !text.is_empty() {
                            existing.text = text.clone();
                        }
                        existing.status = Some("done".to_owned());
                    } else if !text.is_empty() {
                        guard.push_message(AcpMessageDto {
                            id: msg_id,
                            role: "assistant".to_owned(),
                            text: text.clone(),
                            thoughts: None,
                            status: Some("done".to_owned()),
                            turn_id: turn_id.clone(),
                            timestamp_ms: current_utc_ms(),
                        });
                    }
                    guard.status = "ready".to_owned();
                    guard.ended_at_ms = Some(current_utc_ms());
                }
                tracker.reset();
                let event = AcpEventDto {
                    session_id: ctx.session_id.clone(),
                    kind: "done".to_owned(),
                    turn_id,
                    text: Some(text),
                    delta: None,
                    thoughts: None,
                    status: Some("ready".to_owned()),
                    message: None,
                    stop_reason: Some(stop_reason),
                    error: None,
                    approval: None,
                    session_info: None,
                    activity: None,
                    timestamp_ms: current_utc_ms(),
                };
                emit_and_buffer_event(&ctx.app, &ctx.snapshot, event);
                // If messages were queued while this turn ran and queue is not held, start the next.
                // Peek first and pop atomically with `messages.push` inside `begin_turn_from_queue`
                // so exiting the app at turn-end never loses the prompt in neither place.
                let _ = dispatch_next_queued_prompt(ctx, client, tracker, false);
            }
            ClientEvent::Failed { failure, .. } => {
                let stderr_hint = ctx.snapshot.lock().ok().and_then(|g| g.last_stderr.clone());
                let mut detail = format_acp_failure(&failure, stderr_hint.as_deref());
                let turn_id = tracker.turn_id.clone();
                let unsent = ctx.unsent_prompt.take();
                if let Some(link) = &tracker.link
                    && !link.is_ended()
                {
                    detail = if unsent.is_some() {
                        // (Said by the computer of what goes before the message: of its session.)
                        link.refusal_text(&detail)
                    } else {
                        link.error_text(&detail)
                    };
                    link.forget_prompt();
                }
                let is_given_back = unsent.is_some_and(|unsent| {
                    ctx.give_back(unsent.ticket, &unsent.message_id, &detail)
                });
                {
                    let mut guard = ctx.snapshot.lock().unwrap_or_else(|e| e.into_inner());
                    guard.end_unfinished_answer();
                    guard.status = "error".to_owned();
                    // (The reason is told with a message given back, not in the thread.)
                    guard.error = (!is_given_back).then(|| detail.clone());
                    guard.ended_at_ms = Some(current_utc_ms());
                    guard.pending_approvals.clear();
                    if !guard.queued_prompts.is_empty() {
                        guard.queue_held = true;
                    }
                }
                if let Some(reply) = ctx.startup_tx.take() {
                    let _ = reply.send(Err(detail.clone()));
                }
                tracker.reset();
                let event = AcpEventDto {
                    session_id: ctx.session_id.clone(),
                    kind: "error".to_owned(),
                    turn_id,
                    text: None,
                    delta: None,
                    thoughts: None,
                    status: Some("error".to_owned()),
                    message: None,
                    stop_reason: is_given_back.then(|| UNSENT_STOP_REASON.to_owned()),
                    error: Some(detail),
                    approval: None,
                    session_info: None,
                    activity: None,
                    timestamp_ms: current_utc_ms(),
                };
                emit_and_buffer_event(&ctx.app, &ctx.snapshot, event);
            }
            ClientEvent::AuthRequired {
                message, methods, ..
            } => {
                let method_names: Vec<&str> = methods.iter().map(|m| m.name.as_str()).collect();
                let mut detail = if !message.trim().is_empty() {
                    message
                } else if !method_names.is_empty() {
                    format!(
                        "Authentication required by ACP agent ({})",
                        method_names.join(", ")
                    )
                } else {
                    "Authentication required by ACP agent".to_owned()
                };
                if ctx.agent_id == "antigravity" && !detail.contains("agy login") {
                    detail.push_str(" — run `agy login` in a terminal to sign in.");
                }
                if tracker.link.is_some() {
                    // (Nobody signs in on another computer from here.)
                    tracker.end_reason = Some(detail);
                    continue;
                }
                {
                    let mut guard = ctx.snapshot.lock().unwrap_or_else(|e| e.into_inner());
                    guard.status = "error".to_owned();
                    guard.error = Some(detail.clone());
                    if !guard.queued_prompts.is_empty() {
                        guard.queue_held = true;
                    }
                }
                if let Some(reply) = ctx.startup_tx.take() {
                    let _ = reply.send(Err(detail.clone()));
                }
                let event = AcpEventDto {
                    session_id: ctx.session_id.clone(),
                    kind: "error".to_owned(),
                    turn_id: tracker.turn_id.clone(),
                    text: None,
                    delta: None,
                    thoughts: None,
                    status: Some("error".to_owned()),
                    message: None,
                    stop_reason: None,
                    error: Some(detail),
                    approval: None,
                    session_info: None,
                    activity: None,
                    timestamp_ms: current_utc_ms(),
                };
                emit_and_buffer_event(&ctx.app, &ctx.snapshot, event);
                // (The turn is over, as after any failure: the next message is taken, by an agent
                // that may be signed in by then.)
                client.cancel(&ctx.session_id);
                tracker.reset();
            }
            ClientEvent::SessionChanged { key } => {
                let dto = session_info_to_dto(&client.session(&key));
                let real_sid = client.session_id(&ctx.session_id);
                {
                    let mut guard = ctx.snapshot.lock().unwrap_or_else(|e| e.into_inner());
                    if !real_sid.is_empty() {
                        guard.acp_session_id = real_sid;
                    }
                    guard.session_info = Some(dto.clone());
                }
                let event = AcpEventDto {
                    session_id: ctx.session_id.clone(),
                    kind: "sessionInfo".to_owned(),
                    turn_id: tracker.turn_id.clone(),
                    text: None,
                    delta: None,
                    thoughts: None,
                    status: None,
                    message: (!dto.title.is_empty()).then(|| dto.title.clone()),
                    stop_reason: None,
                    error: None,
                    approval: None,
                    session_info: Some(dto),
                    activity: None,
                    timestamp_ms: current_utc_ms(),
                };
                emit_and_buffer_event(&ctx.app, &ctx.snapshot, event);
            }
            ClientEvent::ActivityChanged { key } => {
                if let Some(state) = client.turn(&key).or_else(|| client.last_turn(&key)) {
                    let dto = turn_state_to_activity_dto(state);
                    {
                        let mut guard = ctx.snapshot.lock().unwrap_or_else(|e| e.into_inner());
                        guard.activity = Some(dto.clone());
                    }
                    let event = AcpEventDto {
                        session_id: ctx.session_id.clone(),
                        kind: "activity".to_owned(),
                        turn_id: tracker.turn_id.clone(),
                        text: None,
                        delta: None,
                        thoughts: None,
                        status: Some("working".to_owned()),
                        message: (!dto.status.is_empty()).then(|| dto.status.clone()),
                        stop_reason: None,
                        error: None,
                        approval: None,
                        session_info: None,
                        activity: Some(dto),
                        timestamp_ms: current_utc_ms(),
                    };
                    emit_and_buffer_event(&ctx.app, &ctx.snapshot, event);
                }
            }
            ClientEvent::OwnTurnStarted { .. }
            | ClientEvent::BackgroundChanged { .. }
            | ClientEvent::ExtensionNotified { .. }
            | ClientEvent::Request { .. }
            | ClientEvent::ExtensionRequest { .. } => {}
        }
    }
}

/// Most files a message's @-mentions hand to the agent as links (docs/CODE-FILES.md).
const MAX_MENTIONED_FILES: usize = 10;

/// Links to the files of a code thread's `folder` the prompt names with "@": the text keeps the
/// "@path" itself.
fn mentioned_file_blocks(folder: &str, prompt: &str) -> Vec<Block> {
    crate::code_mode::mentioned_project_files(Path::new(folder), prompt, MAX_MENTIONED_FILES)
        .into_iter()
        .filter_map(|relative| {
            let uri = crate::remote_threads::notebook_file_uri(Some(folder), &relative);
            let name = relative.rsplit('/').next().unwrap_or(&relative);
            (!uri.is_empty()).then(|| Block::link(&uri, name, ""))
        })
        .collect()
}

/// A prompt's blocks: its text, then its pictures.
fn prompt_blocks(prompt: &str, pictures: &[AcpPromptPicture]) -> Vec<Block> {
    let mut blocks = vec![Block::text_block(prompt)];
    blocks.extend(
        pictures
            .iter()
            .map(|p| Block::image(&p.data, &p.mime_type, &p.uri, &p.name)),
    );
    blocks
}

fn build_turn_config(
    initial_config: &BTreeMap<String, String>,
    mode: Option<&str>,
) -> BTreeMap<String, QtValue> {
    let mut config = BTreeMap::new();
    for (k, v) in initial_config {
        let key = k.trim();
        let val = v.trim();
        if !key.is_empty() && !val.is_empty() {
            config.insert(key.to_owned(), QtValue::from(val));
        }
    }
    if let Some(m) = mode.map(str::trim).filter(|m| !m.is_empty()) {
        config.insert("mode".to_owned(), QtValue::from(m));
    }
    config
}

fn apply_bool_config(config: &mut BTreeMap<String, QtValue>, bool_config: &BTreeMap<String, bool>) {
    for (k, v) in bool_config {
        let key = k.trim();
        if !key.is_empty() && !config.contains_key(key) {
            config.insert(key.to_owned(), QtValue::Bool(*v));
        }
    }
}

fn build_open_turn_input(
    working_dir: &str,
    mcp_servers: &[McpServer],
    resume_acp_session_id: Option<&str>,
    initial_config: &BTreeMap<String, String>,
) -> TurnInput {
    let resume = resume_acp_session_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("")
        .to_owned();
    TurnInput {
        cwd: working_dir.to_owned(),
        mcp_servers: mcp_servers.to_vec(),
        resume,
        config: build_turn_config(initial_config, None),
        ..TurnInput::default()
    }
}

#[allow(clippy::too_many_arguments)]
fn build_prompt_turn_input(
    working_dir: &str,
    mcp_servers: &[McpServer],
    session_already_open: bool,
    session_resumed: bool,
    resume_acp_session_id: Option<&str>,
    first_prompt_context: Option<&str>,
    initial_config: &BTreeMap<String, String>,
    turn_id: &str,
    prompt: &str,
    pictures: &[AcpPromptPicture],
    mentions: Vec<Block>,
    mode: Option<&str>,
) -> TurnInput {
    let mut blocks = prompt_blocks(prompt, pictures);
    blocks.extend(mentions);
    let prefix = first_prompt_context
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let first_prompt = match prefix {
        Some(ctx_prefix) => {
            let mut out = Vec::with_capacity(blocks.len() + 1);
            out.push(Block::text_block(ctx_prefix));
            out.extend(blocks.iter().cloned());
            out
        }
        None => blocks.clone(),
    };
    // When `client.open()` already finished establishing a fresh (non-resumed) session,
    // `brulion_acp::Client::send_prompt` sends `input.prompt` rather than `input.first_prompt`
    // because `t.fresh` was cleared when the `open_only` turn ended. Include the handoff context
    // in `prompt` in that case so it is delivered exactly once on the first user turn.
    let prompt_for_wire = if session_already_open && !session_resumed && prefix.is_some() {
        first_prompt.clone()
    } else {
        blocks
    };
    let resume = if session_already_open {
        String::new()
    } else {
        resume_acp_session_id
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("")
            .to_owned()
    };
    TurnInput {
        cwd: working_dir.to_owned(),
        mcp_servers: mcp_servers.to_vec(),
        first_prompt,
        prompt: prompt_for_wire,
        resume,
        config: build_turn_config(initial_config, mode),
        turn_id: turn_id.to_owned(),
        ..TurnInput::default()
    }
}

/// Hands the turn's message to the client; false when a turn runs in the session already.
fn start_prompt_turn<R: Runtime>(
    ctx: &mut SessionThreadCtx<R>,
    client: &mut Client,
    turn_id: &str,
    prompt: &str,
    pictures: &[AcpPromptPicture],
    mode: Option<&str>,
) -> bool {
    let session_already_open = !client.session_id(&ctx.session_id).is_empty();
    // A project's thread of this computer: a paired device's files are not here, and a thread of
    // the notes has no project folder.
    let in_project = {
        let guard = ctx.snapshot.lock().unwrap_or_else(|e| e.into_inner());
        !guard.project.is_empty()
    };
    let mentions = if in_project && ctx.remote.is_none() {
        mentioned_file_blocks(&ctx.working_dir, prompt)
    } else {
        Vec::new()
    };
    let mut input = build_prompt_turn_input(
        &ctx.working_dir,
        &ctx.mcp_servers,
        session_already_open,
        ctx.session_resumed,
        ctx.resume_acp_session_id.as_deref(),
        ctx.first_prompt_context.as_deref(),
        &ctx.initial_config,
        turn_id,
        prompt,
        pictures,
        mentions,
        mode,
    );
    apply_bool_config(&mut input.config, &ctx.initial_bool_config);
    input.session_meta = ctx.session_meta.clone();
    if !client.prompt(&ctx.session_id, input) {
        return false;
    }
    // Consume one-shot handoff context and initial config only once accepted.
    ctx.first_prompt_context = None;
    ctx.initial_config.clear();
    ctx.initial_bool_config.clear();
    true
}

#[allow(clippy::too_many_arguments)]
fn dispatch_prompt_turn<R: Runtime>(
    ctx: &mut SessionThreadCtx<R>,
    client: &mut Client,
    tracker: &mut TurnTracker,
    turn_id: String,
    prompt: String,
    pictures: Vec<AcpPromptPicture>,
    mode: Option<String>,
    ticket: Option<Ticket>,
) -> Result<(), String> {
    if let Some(link) = tracker
        .link
        .as_ref()
        .filter(|_| !client.running(&ctx.session_id))
    {
        // (Before the client: it may write the message at once.)
        link.expect_prompt();
    }
    if start_prompt_turn(ctx, client, &turn_id, &prompt, &pictures, mode.as_deref()) {
        begin_turn(ctx, tracker, turn_id, prompt, pictures, mode, ticket);
        Ok(())
    } else {
        Err("A turn is already in progress in this ACP session".to_owned())
    }
}

/// Enqueues `prompt` onto the session's queue while a turn is already active.
fn enqueue_session_prompt<R: Runtime>(
    ctx: &mut SessionThreadCtx<R>,
    prompt: String,
    pictures: Vec<AcpPromptPicture>,
    ticket: Option<Ticket>,
) -> Result<(), String> {
    {
        let mut guard = ctx.snapshot.lock().unwrap_or_else(|e| e.into_inner());
        if guard.queued_prompts.len() >= 20 {
            return Err("Too many queued messages".to_owned());
        }
        guard.queued_prompts.push_back(prompt.clone());
    }
    ctx.keep_queued_pictures(&prompt, pictures);
    ctx.keep_queued_ticket(&prompt, ticket);
    bump_chat_live_revision();
    Ok(())
}

/// Atomically pops `prompt` from the front of `queued_prompts` and appends it to `messages` under
/// the same snapshot lock so app exit (`end_conversation`) never observes a gap where `prompt` is
/// in neither place. Returns `false` if `end_conversation` already drained the queue into
/// `messages` (preventing duplicates).
fn begin_turn_from_queue<R: Runtime>(
    ctx: &mut SessionThreadCtx<R>,
    tracker: &mut TurnTracker,
    turn_id: String,
    prompt: String,
    pictures: Vec<AcpPromptPicture>,
    ticket: Option<Ticket>,
) -> bool {
    let message_id = next_id("acp_msg");
    {
        let mut guard = ctx.snapshot.lock().unwrap_or_else(|e| e.into_inner());
        if guard.conversation_ended
            || guard.queued_prompts.front().map(String::as_str) != Some(prompt.as_str())
        {
            return false;
        }
        guard.queued_prompts.pop_front();
        guard.status = "working".to_owned();
        guard.error = None;
        guard.ended_at_ms = None;
        guard.push_message(AcpMessageDto {
            id: message_id.clone(),
            role: "user".to_owned(),
            text: prompt.clone(),
            thoughts: None,
            status: Some("done".to_owned()),
            turn_id: Some(turn_id.clone()),
            timestamp_ms: current_utc_ms(),
        });
    }
    ctx.unsent_prompt = tracker.link.is_some().then(|| UnsentPrompt {
        turn_id: turn_id.clone(),
        message_id,
        prompt,
        pictures,
        mode: None,
        ticket,
        is_second_try: false,
        line: 0,
    });
    tracker.turn_id = Some(turn_id.clone());
    tracker.assistant_msg_id = Some(next_id("acp_msg"));
    tracker.prev_text.clear();
    let event = make_status_event(&ctx.session_id, "working", None, Some(turn_id));
    emit_and_buffer_event(&ctx.app, &ctx.snapshot, event);
    true
}

/// Peeks the next queued prompt, dispatches it to the agent, and only removes it from
/// `queued_prompts` in the same lock acquisition that appends it to `messages`.
fn dispatch_next_queued_prompt<R: Runtime>(
    ctx: &mut SessionThreadCtx<R>,
    client: &mut Client,
    tracker: &mut TurnTracker,
    unhold: bool,
) -> Result<bool, String> {
    let next_prompt = {
        let mut guard = ctx.snapshot.lock().unwrap_or_else(|e| e.into_inner());
        if unhold {
            guard.queue_held = false;
        }
        if guard.queue_held || guard.conversation_ended || client.running(&ctx.session_id) {
            return Ok(false);
        }
        guard.queued_prompts.front().cloned()
    };
    let Some(next_prompt) = next_prompt else {
        return Ok(false);
    };
    let next_turn = next_id("turn");
    let pictures = ctx.peek_queued_pictures(&next_prompt);
    if let Some(link) = tracker
        .link
        .as_ref()
        .filter(|_| !client.running(&ctx.session_id))
    {
        link.expect_prompt();
    }
    {
        let guard = ctx.snapshot.lock().unwrap_or_else(|e| e.into_inner());
        if guard.conversation_ended
            || guard.queued_prompts.front().map(String::as_str) != Some(next_prompt.as_str())
        {
            if let Some(link) = tracker.link.as_ref() {
                link.forget_prompt();
            }
            return Ok(false);
        }
    }
    if !start_prompt_turn(ctx, client, &next_turn, &next_prompt, &pictures, None) {
        if let Some(link) = tracker.link.as_ref() {
            link.forget_prompt();
        }
        return Err("A turn is already in progress in this ACP session".to_owned());
    }
    let pictures = ctx.take_queued_pictures(&next_prompt);
    let ticket = ctx.take_queued_ticket(&next_prompt);
    Ok(begin_turn_from_queue(
        ctx,
        tracker,
        next_turn,
        next_prompt,
        pictures,
        ticket,
    ))
}

/// The turn of `prompt` runs from now on, or is about to: the conversation has the message.
fn begin_turn<R: Runtime>(
    ctx: &mut SessionThreadCtx<R>,
    tracker: &mut TurnTracker,
    turn_id: String,
    prompt: String,
    pictures: Vec<AcpPromptPicture>,
    mode: Option<String>,
    ticket: Option<Ticket>,
) {
    let message_id = next_id("acp_msg");
    ctx.unsent_prompt = tracker.link.is_some().then(|| UnsentPrompt {
        turn_id: turn_id.clone(),
        message_id: message_id.clone(),
        prompt: prompt.clone(),
        pictures,
        mode,
        ticket,
        is_second_try: false,
        line: 0,
    });
    tracker.turn_id = Some(turn_id.clone());
    tracker.assistant_msg_id = Some(next_id("acp_msg"));
    tracker.prev_text.clear();
    {
        let mut guard = ctx.snapshot.lock().unwrap_or_else(|e| e.into_inner());
        guard.status = "working".to_owned();
        guard.error = None;
        guard.ended_at_ms = None;
        guard.push_message(AcpMessageDto {
            id: message_id,
            role: "user".to_owned(),
            text: prompt,
            thoughts: None,
            status: Some("done".to_owned()),
            turn_id: Some(turn_id.clone()),
            timestamp_ms: current_utc_ms(),
        });
    }
    let event = make_status_event(&ctx.session_id, "working", None, Some(turn_id));
    emit_and_buffer_event(&ctx.app, &ctx.snapshot, event);
}

/// The client of the session, its session being made: its lines go to the program, or through
/// `link` to the paired computer.
fn open_session_client<R: Runtime>(
    ctx: &SessionThreadCtx<R>,
    link: Option<&Rc<RemoteLink>>,
) -> Client {
    let sink: LineSink = if let Some(link) = link {
        let link = Rc::clone(link);
        Box::new(move |bytes: &[u8]| link.write(bytes))
    } else {
        let writer = Arc::clone(&ctx.stdin_writer);
        Box::new(move |bytes: &[u8]| {
            let mut guard = writer.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(stdin) = guard.as_mut()
                && let Err(err) = stdin.write_all(bytes).and_then(|()| stdin.flush())
            {
                log::warn!("Local ACP stdin write failed: {err}");
            }
        })
    };

    let mut client = Client::new(sink, env!("CARGO_PKG_VERSION"));
    let clock: Arc<dyn Clock + Send + Sync> = Arc::new(HostClock::new());
    client.set_clock(clock);

    let mut open_input = build_open_turn_input(
        &ctx.working_dir,
        &ctx.mcp_servers,
        ctx.resume_acp_session_id.as_deref(),
        &ctx.initial_config,
    );
    apply_bool_config(&mut open_input.config, &ctx.initial_bool_config);
    open_input.session_meta = ctx.session_meta.clone();
    client.open(&ctx.session_id, open_input);
    client
}

fn open_remote_link<R: Runtime>(
    ctx: &SessionThreadCtx<R>,
    target: &RemoteAgentTarget,
) -> Result<Rc<RemoteLink>, String> {
    let clock: Arc<dyn Clock + Send + Sync> = Arc::new(HostClock::new());
    let answers = Arc::clone(&ctx.http_answers);
    RemoteLink::open(target.clone(), answers, clock).map(Rc::new)
}

/// The messages whose turns were stopped before the computer had them, now that `link` is over: those
/// that did not leave go back, for `reason`. Answers what is left for the thread to say
/// ([`tell_untold`]).
fn settle_stopped<R: Runtime>(
    ctx: &mut SessionThreadCtx<R>,
    link: &RemoteLink,
    reason: &str,
) -> Vec<Offer> {
    let mut untold = Vec::new();
    for stopped in std::mem::take(&mut ctx.stopped_unsent) {
        if link.has_taken(stopped.line) {
            continue;
        }
        if link.may_have_line(stopped.line) {
            untold.push(Offer {
                session_id: ctx.session_id.clone(),
                message_id: stopped.message_id,
                reason: LinkFailure::Doubtful.text(link.target()),
            });
        } else {
            untold.extend(ctx.give_back_or_tell(stopped.ticket, stopped.message_id, reason));
        }
    }
    untold
}

/// The prompts that wait in the queue join the conversation, and are offered back to their windows.
/// Answers as [`settle_stopped`].
fn give_back_waiting<R: Runtime>(ctx: &mut SessionThreadCtx<R>, reason: &str) -> Vec<Offer> {
    let waiting = {
        let mut guard = ctx.snapshot.lock().unwrap_or_else(|e| e.into_inner());
        guard.end_unfinished_answer();
        guard.keep_waiting_prompts();
        std::mem::take(&mut guard.kept_prompts)
    };
    let mut untold = Vec::new();
    for (message_id, prompt) in waiting {
        let ticket = ctx.take_queued_ticket(&prompt);
        untold.extend(ctx.give_back_or_tell(ticket, message_id, reason));
    }
    untold
}

/// No window waits for these messages: they stay in the thread, which says why they were not sent.
fn tell_untold<R: Runtime>(ctx: &SessionThreadCtx<R>, untold: &[Offer]) {
    for offer in untold {
        crate::remote_threads::tell_why_unsent(&ctx.app, offer);
    }
}

/// The session is over, for `reason`: what was being written stays as it stands, a turn that runs
/// fails, and the thread gets it all.
fn end_session<R: Runtime>(
    ctx: &mut SessionThreadCtx<R>,
    client: &mut Client,
    tracker: &mut TurnTracker,
    mut reason: String,
) {
    // What did not leave this device does not hear that it may have arrived.
    let mut for_waiting = reason.clone();
    let mut untold = Vec::new();
    let is_remote = tracker.link.is_some();
    if let Some(link) = tracker.link.clone() {
        if link.may_have_arrived() && ctx.unsent_prompt.take().is_some() {
            // (Sent again it might be done twice: the thread keeps it, and says so.)
            link.forget_prompt();
            reason = LinkFailure::Doubtful.text(link.target());
        }
        let is_about_one = [LinkFailure::Doubtful, LinkFailure::AnswerLost]
            .iter()
            .any(|failure| failure.text(link.target()) == reason);
        if is_about_one {
            for_waiting = LinkFailure::connection_lost().text(link.target());
        }
        // (What waits in it goes nowhere any more.)
        link.stop();
        untold = settle_stopped(ctx, &link, &for_waiting);
    }
    if let Some(unsent) = ctx
        .unsent_prompt
        .take_if(|_| !client.running(&ctx.session_id))
    {
        // (No turn of the client's tells of it below.)
        untold.extend(ctx.give_back_or_tell(unsent.ticket, unsent.message_id, &for_waiting));
    }
    let waiting = give_back_waiting(ctx, &for_waiting);
    if is_remote {
        untold.extend(waiting);
    }
    client.closed(&reason);
    handle_client_events(ctx, client, tracker);
    let mut guard = ctx.snapshot.lock().unwrap_or_else(|e| e.into_inner());
    if guard.status != "stopped" && guard.status != "error" {
        guard.status = "stopped".to_owned();
    }
    guard.pending_approvals.clear();
    drop(guard);
    // (The session is forgotten by its thread, before its follower would look again.)
    crate::remote_threads::keep_ended_acp_session(&ctx.app, &ctx.session_id);
    tell_untold(ctx, &untold);
    if let Some(reply) = ctx.startup_tx.take() {
        let _ = reply.send(Err(reason));
    }
}

/// The computer gave up the stream while nothing was said in it (it was started again, the phone
/// slept for long, another thread took its agent), which this side learns from the message it sends:
/// the message goes through a new stream, into the same session of the agent. False: it cannot.
fn reconnect_with_prompt<R: Runtime>(
    ctx: &mut SessionThreadCtx<R>,
    client: &mut Client,
    tracker: &mut TurnTracker,
) -> bool {
    let acp_session_id = {
        let guard = ctx.snapshot.lock().unwrap_or_else(|e| e.into_inner());
        guard.acp_session_id.clone()
    };
    let Some(target) = ctx.remote.clone() else {
        return false;
    };
    let may_try = |unsent: &mut UnsentPrompt| !unsent.is_second_try && !acp_session_id.is_empty();
    let Some(unsent) = ctx.unsent_prompt.take_if(may_try) else {
        return false;
    };
    let link = match open_remote_link(ctx, &target) {
        Ok(link) => link,
        Err(err) => {
            log::warn!("{err}");
            ctx.unsent_prompt = Some(unsent);
            return false;
        }
    };
    if let Some(old) = tracker.link.clone() {
        let untold = settle_stopped(ctx, &old, &LinkFailure::Stopped.text(old.target()));
        tell_untold(ctx, &untold);
    }
    ctx.resume_acp_session_id = Some(acp_session_id);
    ctx.first_prompt_context =
        crate::remote_threads::handoff_before_prompt(&ctx.app, &ctx.session_id, &unsent.prompt);
    ctx.session_resumed = false;
    *client = open_session_client(ctx, Some(&link));
    link.expect_prompt();
    tracker.link = Some(link);
    let is_started = start_prompt_turn(
        ctx,
        client,
        &unsent.turn_id,
        &unsent.prompt,
        &unsent.pictures,
        unsent.mode.as_deref(),
    );
    ctx.unsent_prompt = Some(UnsentPrompt {
        is_second_try: true,
        ..unsent
    });
    is_started
}

/// The computer ended the stream in a turn (another thread here took its agent), or while it may have
/// had the message already, its word of it lost: it is asked for the turn, which goes on there. `None`: it knows of none, and the message may go again.
fn ask_for_turn<R: Runtime>(
    ctx: &mut SessionThreadCtx<R>,
    link: &RemoteLink,
    turn_id: &str,
    why: End,
) -> Option<LostTurn> {
    let acp_session_id = {
        let guard = ctx.snapshot.lock().unwrap_or_else(|e| e.into_inner());
        guard.acp_session_id.clone()
    };
    let mut failing_since: Option<Instant> = None;
    let mut is_there = false;
    let limit = Duration::from_millis(link.target().unsent_limit_ms);
    loop {
        let asked_at = Instant::now();
        let answer = Rc::new(RefCell::new(None));
        let heard = Rc::clone(&answer);
        // (First whether it is there, then for its end.)
        let wait = if is_there && failing_since.is_none() {
            TURN_WAIT_SECONDS
        } else {
            0
        };
        link.ask_turn(&acp_session_id, wait, move |turn| {
            *heard.borrow_mut() = Some(turn);
        });
        let mut is_stopped = false;
        let turn = loop {
            if let Some(turn) = answer.borrow_mut().take() {
                break turn;
            }
            match ctx.rx.recv() {
                Ok(SessionMsg::Http(answer)) => link.answered(answer),
                Ok(SessionMsg::Cancel { reply }) => {
                    let _ = reply.send(Ok(()));
                    is_stopped = true;
                }
                Ok(SessionMsg::Stop { reply }) => {
                    let _ = reply.send(());
                    is_stopped = true;
                }
                Ok(
                    SessionMsg::QueuePrompt {
                        prompt,
                        pictures,
                        ticket,
                        reply,
                    }
                    | SessionMsg::Prompt {
                        prompt,
                        pictures,
                        ticket,
                        reply,
                        ..
                    },
                ) => {
                    ctx.line_up(prompt, pictures, ticket, false);
                    let _ = reply.send(Ok(true));
                }
                Ok(SessionMsg::SteerPrompt {
                    prompt,
                    pictures,
                    ticket,
                    reply,
                }) => {
                    ctx.line_up(prompt, pictures, ticket, true);
                    let _ = reply.send(Ok(true));
                    link.cancel_turn(&acp_session_id);
                    return Some(LostTurn::Overtaken);
                }
                Ok(
                    SessionMsg::SetOption { reply, .. }
                    | SessionMsg::PermissionResponse { reply, .. },
                ) => {
                    let lost = LinkFailure::connection_lost().text(link.target());
                    let _ = reply.send(Err(lost));
                }
                Ok(SessionMsg::ResumeQueue { reply }) => {
                    let _ = reply.send(Ok(false));
                }
                Ok(
                    SessionMsg::StdoutBytes(_)
                    | SessionMsg::StdoutEof(_)
                    | SessionMsg::StderrLine(_),
                ) => {}
                Err(_) => is_stopped = true,
            }
            if is_stopped {
                link.cancel_turn(&acp_session_id);
                return Some(LostTurn::Stopped);
            }
        };
        match turn {
            Ok(Some(turn)) if turn.id == turn_id => {
                // (It is there: its window waits no longer.)
                link.forget_prompt();
                ctx.unsent_prompt = None;
                is_there = true;
                match turn.state {
                    RemoteTurnState::Running if !turn.asking => {
                        failing_since = None;
                        if asked_at.elapsed() < Duration::from_secs(1) {
                            // (One that answers without waiting is not asked at full speed.)
                            thread::sleep(Duration::from_millis(500));
                        }
                    }
                    RemoteTurnState::Done => return Some(LostTurn::Answered(turn.text)),
                    RemoteTurnState::Failed => return Some(LostTurn::Failed),
                    RemoteTurnState::Running => return Some(LostTurn::Unheard),
                }
            }
            Ok(_) if is_there => return Some(LostTurn::Unheard),
            // (Started again, it has forgotten what it did.)
            Ok(_) if why == End::Gone && link.may_have_arrived() => return Some(LostTurn::Unknown),
            Ok(_) => return None,
            Err(()) => {
                let since = *failing_since.get_or_insert_with(Instant::now);
                if since.elapsed() >= limit {
                    return Some(if is_there {
                        LostTurn::Unheard
                    } else {
                        LostTurn::Unknown
                    });
                }
                thread::sleep(Duration::from_millis(500));
            }
        }
    }
}

/// What a paired computer tells of a turn whose stream is gone.
enum LostTurn {
    Answered(String),
    /// It ended without one: the agent's end tells why.
    Failed,
    /// It ran, or runs; its answer is not to be had from here.
    Unheard,
    Stopped,
    /// Another message took its place.
    Overtaken,
    /// The computer cannot be asked, or started again and does not remember.
    Unknown,
}

/// What [`settle_lost_turn`] made of the session.
#[derive(PartialEq, Eq)]
enum Settled {
    /// The computer has no such turn, or it failed.
    No,
    /// The session is over.
    Over,
    /// The next message in line goes through a stream of its own.
    GoesOn,
}

/// The turn may go on at the computer: its message does not go again, and the thread gets its answer or
/// says what is known.
fn settle_lost_turn<R: Runtime>(
    ctx: &mut SessionThreadCtx<R>,
    client: &mut Client,
    tracker: &mut TurnTracker,
    link: &RemoteLink,
    why: End,
) -> Settled {
    let Some(turn_id) = tracker.turn_id.clone() else {
        return Settled::No;
    };
    let Some(turn) = ask_for_turn(ctx, link, &turn_id, why) else {
        return Settled::No;
    };
    let failure = match turn {
        LostTurn::Failed => return Settled::No,
        LostTurn::Unknown => LinkFailure::Doubtful,
        LostTurn::Unheard => LinkFailure::AnswerLost,
        // (What waits behind it hears why it does not go.)
        LostTurn::Stopped | LostTurn::Overtaken | LostTurn::Answered(_) => {
            LinkFailure::connection_lost()
        }
    };
    if !matches!(turn, LostTurn::Unknown) {
        // (Those stopped before it are settled as the link ends.)
        link.forget_prompt();
        ctx.unsent_prompt = None;
    }
    let is_over = !matches!(turn, LostTurn::Unheard | LostTurn::Unknown);
    if matches!(turn, LostTurn::Stopped) {
        let mut guard = ctx.snapshot.lock().unwrap_or_else(|e| e.into_inner());
        guard.queue_held = !guard.queued_prompts.is_empty();
    }
    if is_over {
        client.cancel(&ctx.session_id);
        let text = match turn {
            LostTurn::Answered(text) => text,
            _ => String::new(),
        };
        let mut guard = ctx.snapshot.lock().unwrap_or_else(|e| e.into_inner());
        guard.status = "ready".to_owned();
        guard.ended_at_ms = Some(current_utc_ms());
        let answer_id = tracker.assistant_msg_id.clone();
        let answer_id = answer_id.unwrap_or_else(|| next_id("acp_msg"));
        if let Some(begun) = guard.messages.iter_mut().find(|m| m.id == answer_id) {
            if !text.trim().is_empty() {
                begun.text.clone_from(&text);
            }
            begun.status = Some("done".to_owned());
        } else if !text.trim().is_empty() {
            guard.push_message(AcpMessageDto {
                id: answer_id,
                role: "assistant".to_owned(),
                text: text.clone(),
                thoughts: None,
                status: Some("done".to_owned()),
                turn_id: Some(turn_id.clone()),
                timestamp_ms: current_utc_ms(),
            });
        }
        drop(guard);
        let mut event = make_status_event(&ctx.session_id, "ready", None, Some(turn_id));
        event.kind = "done".to_owned();
        event.text = Some(text);
        emit_and_buffer_event(&ctx.app, &ctx.snapshot, event);
        tracker.reset();
    }
    if is_over && go_on_with_queue(ctx, client, tracker) {
        return Settled::GoesOn;
    }
    end_session(ctx, client, tracker, failure.text(link.target()));
    Settled::Over
}

/// The turn whose stream was gone is over: the next message in line goes through a new one. False:
/// none waits, or it is held.
fn go_on_with_queue<R: Runtime>(
    ctx: &mut SessionThreadCtx<R>,
    client: &mut Client,
    tracker: &mut TurnTracker,
) -> bool {
    let next = {
        let guard = ctx.snapshot.lock().unwrap_or_else(|e| e.into_inner());
        if guard.queue_held || guard.conversation_ended {
            return false;
        }
        guard.queued_prompts.front().cloned()
    };
    let Some(prompt) = next else {
        return false;
    };
    let pictures = ctx.take_queued_pictures(&prompt);
    let ticket = ctx.take_queued_ticket(&prompt);
    if !begin_turn_from_queue(ctx, tracker, next_id("turn"), prompt, pictures, ticket) {
        return false;
    }
    // (One that cannot go is given back as its session ends.)
    reconnect_with_prompt(ctx, client, tracker)
}

/// Hears what came from the paired computer. False: the session is over.
fn follow_remote_link<R: Runtime>(
    ctx: &mut SessionThreadCtx<R>,
    client: &mut Client,
    tracker: &mut TurnTracker,
) -> bool {
    let Some(link) = tracker.link.clone() else {
        return true;
    };
    for event in link.poll() {
        if tracker.end_reason.is_some() {
            break;
        }
        match event {
            StreamEvent::Started { root } => {
                let mut guard = ctx.snapshot.lock().unwrap_or_else(|e| e.into_inner());
                if guard.working_dir.is_empty() {
                    guard.working_dir = root;
                }
            }
            StreamEvent::Received { bytes } => {
                client.received(&bytes);
                handle_client_events(ctx, client, tracker);
            }
            StreamEvent::Ended { why, detail, code } => {
                if matches!(why, End::Gone | End::AgentEnded) {
                    let may_run_there = if link.is_prompt_unsent() {
                        link.may_have_arrived()
                    } else {
                        client.running(&ctx.session_id)
                    };
                    if may_run_there {
                        match settle_lost_turn(ctx, client, tracker, &link, why) {
                            Settled::No => {}
                            Settled::Over => return false,
                            Settled::GoesOn => return true,
                        }
                    }
                    if link.is_prompt_unsent() && reconnect_with_prompt(ctx, client, tracker) {
                        return true;
                    }
                }
                let failure = LinkFailure::Ended { why, detail, code };
                end_session(ctx, client, tracker, failure.text(link.target()));
                return false;
            }
        }
    }
    if let Some(detail) = tracker.end_reason.take() {
        let failure = LinkFailure::Ended {
            why: End::AgentEnded,
            detail,
            code: String::new(),
        };
        end_session(ctx, client, tracker, failure.text(link.target()));
        return false;
    }
    if link.take_delivered() {
        let_go_of_unsent(ctx, tracker);
    } else if let Some(failure) = link.overdue() {
        end_session(ctx, client, tracker, failure.text(link.target()));
        return false;
    }
    true
}

/// What was written last (that a turn is stopped) still goes to the paired computer, for a moment.
fn flush_remote_link<R: Runtime>(ctx: &SessionThreadCtx<R>, link: &RemoteLink) {
    let until = Instant::now() + REMOTE_FLUSH_LIMIT;
    loop {
        link.poll();
        let left = until.saturating_duration_since(Instant::now());
        if link.is_flushed() || left.is_zero() {
            return;
        }
        let sleep = Duration::from_millis(link.sleep_ms(100)).min(left);
        match ctx.rx.recv_timeout(sleep) {
            Ok(SessionMsg::Http(answer)) => link.answered(answer),
            // (Whoever asks anything of a session that ends hears that it does.)
            Ok(_) | Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => return,
        }
    }
}

fn run_session_thread<R: Runtime>(mut ctx: SessionThreadCtx<R>) {
    let mut tracker = TurnTracker::new();
    if let Some(target) = ctx.remote.clone() {
        match open_remote_link(&ctx, &target) {
            Ok(link) => tracker.link = Some(link),
            Err(err) => {
                if let Some(reply) = ctx.startup_tx.take() {
                    let _ = reply.send(Err(err));
                }
                return;
            }
        }
    }
    let mut client = open_session_client(&ctx, tracker.link.as_ref());

    loop {
        if !follow_remote_link(&mut ctx, &mut client, &mut tracker) {
            break;
        }
        let sleep = tracker.link.as_ref().map_or(250, |link| link.sleep_ms(250));
        match ctx.rx.recv_timeout(Duration::from_millis(sleep)) {
            Ok(SessionMsg::Http(answer)) => {
                if let Some(link) = &tracker.link {
                    link.answered(answer);
                }
            }
            Ok(SessionMsg::StdoutBytes(bytes)) => {
                client.received(&bytes);
                handle_client_events(&mut ctx, &mut client, &mut tracker);
            }
            Ok(SessionMsg::StdoutEof(reason)) => {
                end_session(&mut ctx, &mut client, &mut tracker, reason);
                break;
            }
            Ok(SessionMsg::StderrLine(line)) => {
                let trimmed = line.trim();
                if !trimmed.is_empty() {
                    let mut guard = ctx.snapshot.lock().unwrap_or_else(|e| e.into_inner());
                    guard.last_stderr = Some(truncate_str(trimmed, 400));
                }
            }
            Ok(SessionMsg::Prompt {
                turn_id,
                prompt,
                pictures,
                mode,
                ticket,
                reply,
            }) => {
                // If another turn (such as the next queued prompt right after turn-end) is already
                // running by the time this message arrives, join the queue instead of rejecting.
                let res = if client.running(&ctx.session_id) {
                    enqueue_session_prompt(&mut ctx, prompt, pictures, ticket).map(|()| true)
                } else {
                    let r = dispatch_prompt_turn(
                        &mut ctx,
                        &mut client,
                        &mut tracker,
                        turn_id,
                        prompt,
                        pictures,
                        mode,
                        ticket,
                    );
                    if r.is_ok() {
                        handle_client_events(&mut ctx, &mut client, &mut tracker);
                    }
                    r.map(|()| false)
                };
                let _ = reply.send(res);
            }
            Ok(SessionMsg::QueuePrompt {
                prompt,
                pictures,
                ticket,
                reply,
            }) => {
                if !client.running(&ctx.session_id) {
                    let turn_id = next_id("turn");
                    let res = dispatch_prompt_turn(
                        &mut ctx,
                        &mut client,
                        &mut tracker,
                        turn_id,
                        prompt,
                        pictures,
                        None,
                        ticket,
                    );
                    if res.is_ok() {
                        handle_client_events(&mut ctx, &mut client, &mut tracker);
                    }
                    let _ = reply.send(res.map(|()| false));
                } else {
                    let res =
                        enqueue_session_prompt(&mut ctx, prompt, pictures, ticket).map(|()| true);
                    let _ = reply.send(res);
                }
            }
            Ok(SessionMsg::SteerPrompt {
                prompt,
                pictures,
                ticket,
                reply,
            }) => {
                if client.running(&ctx.session_id) {
                    client.cancel(&ctx.session_id);
                    let untold = set_aside_unsent(&mut ctx, &tracker);
                    tracker.reset();
                    {
                        let mut guard = ctx.snapshot.lock().unwrap_or_else(|e| e.into_inner());
                        guard.end_unfinished_answer();
                        guard.pending_approvals.clear();
                        guard.queue_held = false;
                    }
                    handle_client_events(&mut ctx, &mut client, &mut tracker);
                    tell_untold(&ctx, untold.as_slice());
                }
                let turn_id = next_id("turn");
                let res = if !client.running(&ctx.session_id) {
                    let r = dispatch_prompt_turn(
                        &mut ctx,
                        &mut client,
                        &mut tracker,
                        turn_id,
                        prompt,
                        pictures,
                        None,
                        ticket,
                    );
                    if r.is_ok() {
                        handle_client_events(&mut ctx, &mut client, &mut tracker);
                    }
                    r.map(|()| false)
                } else {
                    {
                        let mut guard = ctx.snapshot.lock().unwrap_or_else(|e| e.into_inner());
                        guard.queued_prompts.push_front(prompt.clone());
                        guard.queue_held = false;
                    }
                    ctx.keep_queued_pictures(&prompt, pictures);
                    ctx.keep_queued_ticket(&prompt, ticket);
                    bump_chat_live_revision();
                    Ok(true)
                };
                let _ = reply.send(res);
            }
            Ok(SessionMsg::ResumeQueue { reply }) => {
                let res = dispatch_next_queued_prompt(&mut ctx, &mut client, &mut tracker, true);
                bump_chat_live_revision();
                if matches!(res, Ok(true)) {
                    handle_client_events(&mut ctx, &mut client, &mut tracker);
                }
                let _ = reply.send(res);
            }
            Ok(SessionMsg::SetOption {
                option_id,
                value,
                reply,
            }) => {
                let is_bool = {
                    let guard = ctx.snapshot.lock().unwrap_or_else(|e| e.into_inner());
                    guard
                        .session_info
                        .as_ref()
                        .and_then(|info| info.options.iter().find(|o| o.id == option_id))
                        .is_some_and(|o| o.boolean)
                };
                let qt_val = if is_bool {
                    QtValue::Bool(value.eq_ignore_ascii_case("true"))
                } else {
                    QtValue::from(value.as_str())
                };
                if client.set_option(&ctx.session_id, &option_id, qt_val) {
                    handle_client_events(&mut ctx, &mut client, &mut tracker);
                    bump_chat_live_revision();
                    let _ = reply.send(Ok(()));
                } else {
                    let _ = reply.send(Err(format!(
                        "ACP session rejected option '{option_id}' = '{value}'"
                    )));
                }
            }
            Ok(SessionMsg::PermissionResponse {
                request_id,
                approved,
                option_id,
                reply,
            }) => {
                let found = {
                    let mut guard = ctx.snapshot.lock().unwrap_or_else(|e| e.into_inner());
                    if let Some(pos) = guard
                        .pending_approvals
                        .iter()
                        .position(|p| p.request_id == request_id)
                    {
                        let approval = guard.pending_approvals.remove(pos);
                        let next_status = if guard.pending_approvals.is_empty() {
                            if guard.status == "waiting_approval" {
                                guard.status = "working".to_owned();
                            }
                            guard.status.clone()
                        } else {
                            "waiting_approval".to_owned()
                        };
                        Some((approval, next_status))
                    } else {
                        None
                    }
                };
                if let Some((approval, next_status)) = found {
                    let chosen =
                        choose_permission_option(&approval, approved, option_id.as_deref());
                    let resolved_event = AcpEventDto {
                        session_id: ctx.session_id.clone(),
                        kind: "toolApprovalResolved".to_owned(),
                        turn_id: tracker.turn_id.clone(),
                        text: None,
                        delta: None,
                        thoughts: None,
                        status: Some(next_status),
                        message: Some(if approved {
                            format!("Approved: {}", approval.title)
                        } else {
                            format!("Rejected: {}", approval.title)
                        }),
                        stop_reason: None,
                        error: None,
                        approval: Some(approval),
                        session_info: None,
                        activity: None,
                        timestamp_ms: current_utc_ms(),
                    };
                    emit_and_buffer_event(&ctx.app, &ctx.snapshot, resolved_event);
                    client.answer(&ctx.session_id, &chosen);
                    handle_client_events(&mut ctx, &mut client, &mut tracker);
                    let _ = reply.send(Ok(()));
                } else {
                    let _ = reply.send(Err(format!(
                        "No pending permission request with id '{request_id}'"
                    )));
                }
            }
            Ok(SessionMsg::Cancel { reply }) => {
                client.cancel(&ctx.session_id);
                let untold = set_aside_unsent(&mut ctx, &tracker);
                tracker.reset();
                {
                    let mut guard = ctx.snapshot.lock().unwrap_or_else(|e| e.into_inner());
                    if guard.status == "working" || guard.status == "waiting_approval" {
                        guard.status = "ready".to_owned();
                    }
                    guard.end_unfinished_answer();
                    guard.ended_at_ms = Some(current_utc_ms());
                    guard.pending_approvals.clear();
                    if !guard.queued_prompts.is_empty() {
                        guard.queue_held = true;
                    }
                }
                handle_client_events(&mut ctx, &mut client, &mut tracker);
                tell_untold(&ctx, untold.as_slice());
                let event = make_status_event(
                    &ctx.session_id,
                    "ready",
                    Some("ACP turn cancelled".to_owned()),
                    None,
                );
                emit_and_buffer_event(&ctx.app, &ctx.snapshot, event);
                let _ = reply.send(Ok(()));
            }
            Ok(SessionMsg::Stop { reply }) => {
                if client.running(&ctx.session_id) {
                    client.cancel(&ctx.session_id);
                }
                client.close(&ctx.session_id);
                if let Some(link) = tracker.link.clone() {
                    flush_remote_link(&ctx, &link);
                    if !link.is_flushed() {
                        // (That the turn is stopped waits behind lines whose answer is late.)
                        let guard = ctx.snapshot.lock().unwrap_or_else(|e| e.into_inner());
                        link.cancel_turn(&guard.acp_session_id);
                    }
                    let reason = LinkFailure::Stopped.text(link.target());
                    if let Some(mut unsent) = ctx.unsent_prompt.take() {
                        // (`i64::MAX`: it was not written into the stream.)
                        unsent.line = link.prompt_line().unwrap_or(i64::MAX);
                        ctx.stopped_unsent.push(unsent);
                    }
                    let mut untold = settle_stopped(&mut ctx, &link, &reason);
                    untold.extend(give_back_waiting(&mut ctx, &reason));
                    tell_untold(&ctx, &untold);
                } else {
                    thread::sleep(Duration::from_millis(40));
                }
                {
                    let mut stdin_guard =
                        ctx.stdin_writer.lock().unwrap_or_else(|e| e.into_inner());
                    let _ = stdin_guard.take();
                }
                {
                    let mut child_guard = ctx.child.lock().unwrap_or_else(|e| e.into_inner());
                    if let Some(mut child) = child_guard.take() {
                        let _ = child.kill();
                        let _ = child.wait();
                    }
                }
                {
                    let mut guard = ctx.snapshot.lock().unwrap_or_else(|e| e.into_inner());
                    guard.status = "stopped".to_owned();
                    guard.pending_approvals.clear();
                }
                let event = make_status_event(
                    &ctx.session_id,
                    "stopped",
                    Some("ACP session stopped".to_owned()),
                    None,
                );
                emit_and_buffer_event(&ctx.app, &ctx.snapshot, event);
                let _ = reply.send(());
                break;
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                client.run_timers();
                handle_client_events(&mut ctx, &mut client, &mut tracker);
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }

    // Prune dead/EOF session from the live registry so it does not leak or report active.
    {
        let mut sessions = ctx.sessions.lock().unwrap_or_else(|e| e.into_inner());
        sessions.remove(&ctx.session_id);
    }

    // Ensure child process / remote stream is terminated and reaped when worker exits.
    if let Some(link) = &tracker.link {
        link.stop();
    }
    let mut child_guard = ctx.child.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(mut child) = child_guard.take() {
        let _ = child.kill();
        let _ = child.wait();
    }
}

// ---------------------------------------------------------------------------
// Managed Tauri runtime state
// ---------------------------------------------------------------------------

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

struct AcpShareHostState {
    running: bool,
    port: u16,
    use_tailscale: bool,
    trust_tailnet: bool,
    /// The server. It holds its standard input: the server ends with the app, however that ends.
    child: Option<Child>,
    /// The notebook it serves, whose `config.json` has the offer, whichever is open since.
    vault_root: Option<String>,
    /// The app quits: nothing is shared any more, also by a start that is under way.
    is_over: bool,
    /// The running share host's stderr, drained from its start.
    child_stderr: Option<ShareHostStderr>,
    share_grant_token: Option<String>,
    own_token: Option<String>,
    projects_file: Option<PathBuf>,
    pairing_code: Option<String>,
    pairing_expires_at_ms: Option<i64>,
    paired_clients: Vec<AcpShareClientDto>,
    error: Option<String>,
}

impl Default for AcpShareHostState {
    fn default() -> Self {
        Self {
            running: false,
            port: 8790,
            use_tailscale: false,
            trust_tailnet: true,
            child: None,
            vault_root: None,
            is_over: false,
            child_stderr: None,
            share_grant_token: None,
            own_token: None,
            projects_file: None,
            pairing_code: None,
            pairing_expires_at_ms: None,
            paired_clients: Vec::new(),
            error: None,
        }
    }
}

impl fmt::Debug for AcpShareHostState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AcpShareHostState")
            .field("running", &self.running)
            .field("port", &self.port)
            .field("use_tailscale", &self.use_tailscale)
            .field("trust_tailnet", &self.trust_tailnet)
            .field("paired_clients_len", &self.paired_clients.len())
            .finish()
    }
}

impl Drop for AcpShareHostState {
    fn drop(&mut self) {
        self.end_child();
    }
}

impl AcpShareHostState {
    /// The server ends by itself once its standard input does, and its agents with it; one that
    /// does not is killed.
    fn end_child(&mut self) {
        const PATIENCE: Duration = Duration::from_secs(2);
        if let Some(mut child) = self.child.take() {
            drop(child.stdin.take());
            let until = Instant::now() + PATIENCE;
            while matches!(child.try_wait(), Ok(None)) && Instant::now() < until {
                thread::sleep(Duration::from_millis(20));
            }
            let _ = child.kill();
            let _ = child.wait();
        }
        self.child_stderr = None;
    }
}

/// Set by isolated profile launchers (e.g. `scripts/app-control.sh`) to prevent leaking host
/// network identity (such as host Tailscale tailnet info) into isolated instances.
pub(crate) const ISOLATED_PROFILE_ENV: &str = "BRULION_ISOLATED_PROFILE";

/// Explicit toggle for host `tailscaled` probing:
/// - truthy (`1`, `true`, `yes`, `on`): disables host `tailscaled` probing;
/// - falsy (`0`, `false`, `no`, `off`): allows probing even if `BRULION_ISOLATED_PROFILE` is set.
pub(crate) const NO_TAILSCALE_PROBE_ENV: &str = "BRULION_NO_TAILSCALE_PROBE";

fn parse_env_bool(raw: &str) -> Option<bool> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Some(true),
        "0" | "false" | "no" | "off" => Some(false),
        _ => None,
    }
}

/// Pure env check for whether host `tailscaled` probing is suppressed by process environment.
pub(crate) fn host_tailscale_probe_disabled_in_env(
    get_env: impl Fn(&str) -> Option<String>,
) -> bool {
    if let Some(flag) = get_env(NO_TAILSCALE_PROBE_ENV).and_then(|v| parse_env_bool(&v)) {
        return flag;
    }
    if let Some(isolated) = get_env(ISOLATED_PROFILE_ENV).and_then(|v| parse_env_bool(&v)) {
        return isolated;
    }
    false
}

/// Returns `true` when host `tailscaled` probing is disabled for this process environment.
pub(crate) fn is_host_tailscale_probe_disabled() -> bool {
    host_tailscale_probe_disabled_in_env(|name| env::var(name).ok())
}

/// Inputs governing whether host `tailscaled` may be probed for a given request.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct TailscaleProbeContext {
    /// Host `tailscaled` probing is blocked by env (`BRULION_ISOLATED_PROFILE` or
    /// `BRULION_NO_TAILSCALE_PROBE`).
    env_disabled: bool,
    /// This profile has at least one persisted paired remote ACP device.
    has_paired_devices: bool,
    /// The active notebook advertises at least one synced remote host offer.
    has_notebook_offers: bool,
    /// Host sharing (`acpShare`) is running, configured for Tailscale, or has paired clients.
    has_share_activity: bool,
    /// The user explicitly opted in during this session (e.g. via `inspectOffer`/`pair` or host
    /// sharing).
    session_opted_in: bool,
    /// The current call is an explicit user action requesting Tailscale inspection.
    explicit_request: bool,
}

fn should_probe_host_tailscale(ctx: TailscaleProbeContext) -> bool {
    if ctx.env_disabled {
        return false;
    }
    ctx.has_paired_devices
        || ctx.has_notebook_offers
        || ctx.has_share_activity
        || ctx.session_opted_in
        || ctx.explicit_request
}

fn tailscale_probe_skipped_dto() -> TailscaleStatusDto {
    TailscaleStatusDto {
        available: false,
        running: false,
        backend_state: "Disabled".to_owned(),
        error: None,
        ..TailscaleStatusDto::default()
    }
}

fn probe_tailscale_status_with<F>(
    ctx: TailscaleProbeContext,
    probe: F,
) -> (Option<TailscaleStatus>, TailscaleStatusDto)
where
    F: FnOnce() -> (Option<TailscaleStatus>, TailscaleStatusDto),
{
    if !should_probe_host_tailscale(ctx) {
        return (None, tailscale_probe_skipped_dto());
    }
    probe()
}

/// Managed Tauri state owning active local/remote ACP sessions, GUI host sharing, ephemeral secret
/// drops, and state paths.
#[derive(Debug)]
pub struct AcpAgentsRuntime {
    state_path: Option<PathBuf>,
    cache_dir: Option<PathBuf>,
    sessions: SessionRegistry,
    secret_drops: Arc<SecretDropStore>,
    share_host: Arc<Mutex<AcpShareHostState>>,
    /// Held while sharing starts or stops and while the shared agents are written, so that the
    /// file and the notebook's offer are of the latest agents and of a share that runs.
    share_agents_lock: Mutex<()>,
    tailscale_probe_enabled: AtomicBool,
    /// [`UNSENT_LIMIT_MS`] but in tests.
    pub(crate) unsent_limit_ms: u64,
    /// The messages for paired computers' agents whose windows wait to hear of them.
    pub(crate) deliveries: Deliveries,
}

impl AcpAgentsRuntime {
    pub fn with_paths(
        state_path: Option<PathBuf>,
        secret_base_dir: Option<PathBuf>,
        cache_dir: Option<PathBuf>,
    ) -> Self {
        let persisted_share = state_path
            .as_deref()
            .map(load_acp_state)
            .map(|s| s.acp_share)
            .unwrap_or_default();
        let mut initial_host = AcpShareHostState::default();
        initial_host.port = persisted_share.port;
        initial_host.use_tailscale = persisted_share.use_tailscale;
        initial_host.trust_tailnet = persisted_share.trust_tailnet;
        let base_dir = secret_base_dir
            .or_else(|| {
                state_path
                    .as_deref()
                    .and_then(Path::parent)
                    .map(|p| p.join("secret-drops"))
            })
            .unwrap_or_else(|| env::temp_dir().join("brulion-secret-drops"));
        let base_str = base_dir.to_string_lossy().into_owned();
        Self {
            state_path,
            cache_dir,
            sessions: Arc::new(Mutex::new(HashMap::new())),
            secret_drops: Arc::new(SecretDropStore::new(&base_str)),
            share_host: Arc::new(Mutex::new(initial_host)),
            share_agents_lock: Mutex::new(()),
            tailscale_probe_enabled: AtomicBool::new(false),
            unsent_limit_ms: UNSENT_LIMIT_MS,
            deliveries: Deliveries::default(),
        }
    }

    /// Wipes every Secret Drop file now, whatever is left of its time, and refuses new ones: the
    /// app ends.
    pub(crate) fn close_secret_drops(&self) {
        self.secret_drops.close();
    }

    fn is_tailscale_probe_opted_in(&self) -> bool {
        self.tailscale_probe_enabled.load(Ordering::Acquire)
    }

    fn set_tailscale_probe_opted_in(&self, enabled: bool) {
        self.tailscale_probe_enabled
            .store(enabled, Ordering::Release);
    }

    fn has_share_activity(&self) -> bool {
        let persisted_clients = load_share_clients_from_file(&self.acp_remote_state_path());
        if !persisted_clients.is_empty() {
            return true;
        }
        let host = self.share_host.lock().unwrap_or_else(|e| e.into_inner());
        host.running || host.use_tailscale
    }

    fn load_persisted_state(&self) -> PersistedAcpState {
        self.state_path
            .as_deref()
            .map(load_acp_state)
            .unwrap_or_default()
    }

    fn save_persisted_state(&self, state: &PersistedAcpState) -> Result<(), String> {
        let Some(path) = self.state_path.as_deref() else {
            return Err("Persisted shell state directory is unavailable".to_owned());
        };
        save_acp_state(path, state)
    }

    fn save_share_config(&self, config: PersistedAcpShareConfig) -> Result<(), String> {
        if self.state_path.is_none() {
            return Ok(());
        }
        let mut persisted = self.load_persisted_state();
        persisted.acp_share = config;
        self.save_persisted_state(&persisted)
    }

    fn acp_remote_state_path(&self) -> PathBuf {
        self.state_path
            .as_deref()
            .and_then(Path::parent)
            .map(|p| p.join("acp-remote.json"))
            .unwrap_or_else(|| env::temp_dir().join("brulion-acp-remote.json"))
    }

    pub(crate) fn share_projects_path(&self) -> PathBuf {
        self.state_path
            .as_deref()
            .and_then(Path::parent)
            .map(|p| p.join("agent-share").join("projects.json"))
            .unwrap_or_else(|| env::temp_dir().join("brulion-acp-projects.json"))
    }

    fn share_agents_path(&self) -> PathBuf {
        self.state_path
            .as_deref()
            .and_then(Path::parent)
            .map(|p| p.join("agent-share").join("agents.json"))
            .unwrap_or_else(|| env::temp_dir().join("brulion-acp-agents.json"))
    }

    fn shared_vault_root(&self) -> Option<String> {
        let host = self.share_host.lock().unwrap_or_else(|e| e.into_inner());
        host.vault_root.clone()
    }

    /// The app quits: nobody reaches its agents any more, and the file with their commands goes.
    /// (The offer stays in the notebook: this computer is still paired.)
    pub(crate) fn end_sharing_on_exit(&self) {
        let mut host = self.share_host.lock().unwrap_or_else(|e| e.into_inner());
        host.is_over = true;
        host.end_child();
        host.running = false;
        let _ = fs::remove_file(self.share_agents_path());
    }

    fn is_sharing(&self) -> bool {
        self.share_host
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .running
    }

    /// Writes the installed agents for `brulion-cli acp serve --agents`, unless the file has them
    /// already (`anew`: also then, with the rights of a file that is the owner's only). Returns them,
    /// and whether the file changed. The caller holds `share_agents_lock`.
    fn write_shared_agents(&self, anew: bool) -> Result<(Vec<ShareAgent>, bool), String> {
        let agents = select_share_agents(&self.discover_local_agents_live());
        let bytes = serde_json::to_vec_pretty(&agents)
            .map_err(|e| format!("Cannot serialize the shared agents: {e}"))?;
        let path = self.share_agents_path();
        let host = self.share_host.lock().unwrap_or_else(|e| e.into_inner());
        if host.is_over {
            return Err("Brulion is closing".to_owned());
        }
        let changed = anew || fs::read(&path).map_or(true, |old| old != bytes);
        if changed {
            write_private_file_atomic(&path, &bytes)?;
        }
        Ok((agents, changed))
    }

    /// Location of the persistent device-local offline cache for Tailscale/ACP remote threads
    /// (`<app_data>/remote-threads-cache.json`).
    pub(crate) fn remote_threads_cache_path(&self) -> Option<PathBuf> {
        self.state_path
            .as_deref()
            .and_then(Path::parent)
            .map(|p| p.join("remote-threads-cache.json"))
    }

    pub(crate) fn paired_devices_raw(&self) -> Vec<PersistedAcpDevice> {
        self.load_persisted_state().acp_devices
    }

    /// The app's own `acp serve` while it runs: its loopback address and the token that server
    /// knows the app by (`BRULION_ACP_OWN_TOKEN`). The app asks it, as any other host, for the
    /// devices that publish through it (`GET devices`, `chats…?device=`).
    pub(crate) fn own_share_host(&self) -> Option<(String, String)> {
        let host = self.share_host.lock().unwrap_or_else(|e| e.into_inner());
        if !host.running {
            return None;
        }
        let token = host.own_token.clone().filter(|t| !t.is_empty())?;
        Some((format!("http://127.0.0.1:{}", host.port), token))
    }
}

impl Drop for AcpAgentsRuntime {
    fn drop(&mut self) {
        self.close_secret_drops();
    }
}

#[cfg_attr(
    not(any(
        all(unix, not(any(target_os = "android", target_os = "ios"))),
        test,
        feature = "e2e"
    )),
    allow(dead_code)
)]
impl AcpAgentsRuntime {
    pub(crate) fn discover_installed_agents(&self) -> Vec<AcpAgentInfoDto> {
        let home = current_home_dir();
        let dirs = standard_search_dirs(&home);
        let persisted = self.load_persisted_state();
        discover_agents_in_dirs(&dirs, &persisted.acp_agents)
            .into_iter()
            .filter(|a| a.installed)
            .collect()
    }

    pub(crate) fn all_sessions_live(&self) -> Vec<AcpLiveSessionSnapshot> {
        let sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        sessions
            .values()
            .map(|handle| {
                handle
                    .snapshot
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .to_live_snapshot()
            })
            .collect()
    }

    pub(crate) fn session_send_with_mode(
        &self,
        session_id: &str,
        prompt: String,
        mode: &str,
    ) -> Result<(), String> {
        self.session_send_with_pictures(session_id, prompt, mode, Vec::new())
    }

    /// [`Self::session_send_with_mode`] with the pictures the prompt comes with.
    pub(crate) fn session_send_with_pictures(
        &self,
        session_id: &str,
        prompt: String,
        mode: &str,
        pictures: Vec<AcpPromptPicture>,
    ) -> Result<(), String> {
        self.session_send_with_ticket(session_id, prompt, mode, pictures, None)
    }

    fn forget_message(&self, session_id: &str, message_id: &str) {
        let sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(handle) = sessions.get(session_id) {
            let mut guard = handle.snapshot.lock().unwrap_or_else(|e| e.into_inner());
            guard.messages.retain(|m| m.id != message_id);
        }
    }

    /// Exposes the session's stdin writer mutex in tests so race tests can pause `start_prompt_turn`.
    #[cfg(test)]
    pub(crate) fn session_stdin_writer(
        &self,
        session_id: &str,
    ) -> Option<Arc<Mutex<Option<ChildStdin>>>> {
        let sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        sessions
            .get(session_id.trim())
            .map(|h| Arc::clone(&h.stdin_writer))
    }

    /// The session ends in the moment in which the next message comes to it.
    #[cfg(test)]
    pub(crate) fn end_with_the_next_message(&self, session_id: &str) {
        let handle = Arc::clone(&self.sessions.lock().unwrap()[session_id]);
        let (tx, rx) = mpsc::channel();
        *handle.tx.lock().unwrap() = tx;
        let (sessions, id) = (Arc::clone(&self.sessions), session_id.to_owned());
        thread::spawn(move || {
            let message = rx.recv();
            sessions.lock().unwrap().remove(&id);
            drop(message);
        });
    }

    /// The agent of this session runs on a paired computer.
    pub(crate) fn is_session_remote(&self, session_id: &str) -> bool {
        let sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        sessions
            .get(session_id.trim())
            .is_some_and(|handle| handle.is_remote)
    }

    /// [`Self::session_send_with_pictures`]; the window that sends it hears with `ticket` whether
    /// it is there.
    pub(crate) fn session_send_with_ticket(
        &self,
        session_id: &str,
        prompt: String,
        mode: &str,
        pictures: Vec<AcpPromptPicture>,
        ticket: Option<Ticket>,
    ) -> Result<(), String> {
        self.session_send_with_ticket_status(session_id, prompt, mode, pictures, ticket)
            .map(|_| ())
    }

    /// Like [`Self::session_send_with_ticket`], returning `Ok(true)` if the prompt joined the
    /// session queue (e.g. a turn was already running) and `Ok(false)` if it started immediately.
    pub(crate) fn session_send_with_ticket_status(
        &self,
        session_id: &str,
        prompt: String,
        mode: &str,
        pictures: Vec<AcpPromptPicture>,
        ticket: Option<Ticket>,
    ) -> Result<bool, String> {
        let handle = {
            let sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
            sessions
                .get(session_id.trim())
                .cloned()
                .ok_or_else(|| format!("Unknown ACP session '{session_id}'"))?
        };
        let (reply_tx, reply_rx) = mpsc::channel();
        let msg = match mode.trim() {
            "queue" => SessionMsg::QueuePrompt {
                prompt,
                pictures,
                ticket,
                reply: reply_tx,
            },
            "steer" => SessionMsg::SteerPrompt {
                prompt,
                pictures,
                ticket,
                reply: reply_tx,
            },
            _ => SessionMsg::Prompt {
                turn_id: next_id("turn"),
                prompt,
                pictures,
                mode: None,
                ticket,
                reply: reply_tx,
            },
        };
        handle.send_msg(msg)?;
        reply_rx
            .recv_timeout(Duration::from_secs(5))
            .map_err(|_| "Timed out waiting for ACP session prompt".to_owned())?
    }

    pub(crate) fn session_cancel(&self, session_id: &str) -> Result<bool, String> {
        let handle = {
            let sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
            sessions.get(session_id.trim()).cloned()
        };
        let Some(handle) = handle else {
            return Ok(false);
        };
        let (reply_tx, reply_rx) = mpsc::channel();
        handle.send_msg(SessionMsg::Cancel { reply: reply_tx })?;
        reply_rx
            .recv_timeout(Duration::from_secs(5))
            .map_err(|_| "Timed out waiting for ACP cancel".to_owned())??;
        Ok(true)
    }

    pub(crate) fn session_answer_by_option(
        &self,
        session_id: &str,
        option_label_or_id: &str,
    ) -> Result<bool, String> {
        let handle = {
            let sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
            sessions.get(session_id.trim()).cloned()
        };
        let Some(handle) = handle else {
            return Ok(false);
        };
        let trimmed = option_label_or_id.trim();
        let matched = {
            let guard = handle.snapshot.lock().unwrap_or_else(|e| e.into_inner());
            guard.pending_approvals.first().map(|approval| {
                let opt = approval
                    .options
                    .iter()
                    .find(|o| {
                        o.id == trimmed || o.name == trimmed || o.name.eq_ignore_ascii_case(trimmed)
                    })
                    .or_else(|| {
                        if trimmed.eq_ignore_ascii_case("allow")
                            || trimmed.eq_ignore_ascii_case("approve")
                        {
                            approval
                                .options
                                .iter()
                                .find(|o| o.kind.starts_with("allow"))
                        } else if trimmed.eq_ignore_ascii_case("reject")
                            || trimmed.eq_ignore_ascii_case("deny")
                        {
                            approval
                                .options
                                .iter()
                                .find(|o| o.kind.starts_with("reject"))
                        } else {
                            None
                        }
                    });
                let approved = opt
                    .map(|o| !o.kind.starts_with("reject"))
                    .unwrap_or_else(|| !trimmed.eq_ignore_ascii_case("reject"));
                (
                    approval.request_id.clone(),
                    approved,
                    opt.map(|o| o.id.clone()),
                )
            })
        };
        let Some((request_id, approved, option_id)) = matched else {
            return Ok(false);
        };
        let (reply_tx, reply_rx) = mpsc::channel();
        handle.send_msg(SessionMsg::PermissionResponse {
            request_id,
            approved,
            option_id,
            reply: reply_tx,
        })?;
        reply_rx
            .recv_timeout(Duration::from_secs(5))
            .map_err(|_| "Timed out waiting for ACP permission response".to_owned())??;
        Ok(true)
    }

    pub(crate) fn session_set_option(
        &self,
        session_id: &str,
        option_id: &str,
        value: String,
    ) -> Result<(), String> {
        let handle = {
            let sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
            sessions
                .get(session_id.trim())
                .cloned()
                .ok_or_else(|| format!("Unknown ACP session '{session_id}'"))?
        };
        let (reply_tx, reply_rx) = mpsc::channel();
        handle.send_msg(SessionMsg::SetOption {
            option_id: option_id.trim().to_owned(),
            value,
            reply: reply_tx,
        })?;
        reply_rx
            .recv_timeout(Duration::from_secs(5))
            .map_err(|_| "Timed out waiting for ACP option update".to_owned())?
    }

    pub(crate) fn session_resume_queue(&self, session_id: &str) -> Result<bool, String> {
        let handle = {
            let sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
            sessions.get(session_id.trim()).cloned()
        };
        let Some(handle) = handle else {
            return Ok(false);
        };
        let (reply_tx, reply_rx) = mpsc::channel();
        handle.send_msg(SessionMsg::ResumeQueue { reply: reply_tx })?;
        reply_rx
            .recv_timeout(Duration::from_secs(5))
            .map_err(|_| "Timed out waiting for ACP queue resume".to_owned())?
    }

    /// Returns all discovered built-in and persisted custom ACP agents (both installed and missing).
    pub fn discover_local_agents_live(&self) -> Vec<AcpAgentInfoDto> {
        let home = current_home_dir();
        let dirs = standard_search_dirs(&home);
        let persisted = self.load_persisted_state();
        discover_agents_in_dirs(&dirs, &persisted.acp_agents)
    }

    /// Lists, adds, or removes persisted custom ACP agents in `shell-state.json`.
    pub fn manage_custom_agents(
        &self,
        action: &str,
        id: Option<String>,
        name: Option<String>,
        command: Option<String>,
        args: Option<Vec<String>>,
    ) -> Result<AcpAgentsManageDto, String> {
        let home = current_home_dir();
        let dirs = standard_search_dirs(&home);
        self.manage_custom_agents_in_dirs(&dirs, action, id, name, command, args)
    }

    fn manage_custom_agents_in_dirs(
        &self,
        dirs: &[PathBuf],
        action: &str,
        id: Option<String>,
        name: Option<String>,
        command: Option<String>,
        args: Option<Vec<String>>,
    ) -> Result<AcpAgentsManageDto, String> {
        let mut persisted = self.load_persisted_state();
        let message = match action.trim() {
            "list" => None,
            "add" => {
                let agent_id = validate_custom_agent_id(id.as_deref().unwrap_or(""))?;
                if persisted.acp_agents.iter().any(|a| a.id == agent_id) {
                    return Err(format!("Custom ACP agent '{agent_id}' already exists"));
                }
                let raw_cmd = command.unwrap_or_default();
                let trimmed_cmd = raw_cmd.trim();
                if trimmed_cmd.is_empty() {
                    return Err("Custom ACP command must not be empty".to_owned());
                }
                let parts = split_acp_command(trimmed_cmd)?;
                if parts.is_empty() {
                    return Err("Custom ACP command must not be empty".to_owned());
                }
                let clean_args: Vec<String> = args.unwrap_or_default();
                if clean_args.iter().any(|a| a.contains('\0')) {
                    return Err("Custom ACP argument contains NUL byte".to_owned());
                }
                let display_name = name
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or(&agent_id)
                    .to_owned();
                if display_name.contains('\0') {
                    return Err("Custom ACP agent name contains NUL byte".to_owned());
                }
                persisted.acp_agents.push(PersistedAcpAgentConfig {
                    id: agent_id,
                    name: display_name.clone(),
                    command: trimmed_cmd.to_owned(),
                    args: clean_args,
                });
                self.save_persisted_state(&persisted)?;
                Some(format!("Added custom ACP agent '{display_name}'"))
            }
            "remove" => {
                let agent_id = id.as_deref().map(str::trim).unwrap_or("");
                if agent_id.is_empty() {
                    return Err("Custom ACP agent id must not be empty".to_owned());
                }
                if BUILTIN_AGENTS.iter().any(|spec| spec.id == agent_id) {
                    return Err(format!("Cannot remove built-in ACP agent '{agent_id}'"));
                }
                let before = persisted.acp_agents.len();
                persisted.acp_agents.retain(|a| a.id != agent_id);
                if persisted.acp_agents.len() == before {
                    return Err(format!("Custom ACP agent '{agent_id}' not found"));
                }
                self.save_persisted_state(&persisted)?;
                Some(format!("Removed custom ACP agent '{agent_id}'"))
            }
            other => {
                return Err(format!(
                    "Unsupported acp_agents_manage action '{other}' (expected 'list', 'add', or 'remove')"
                ));
            }
        };

        let agents = discover_agents_in_dirs(dirs, &persisted.acp_agents);
        let custom_agents = persisted
            .acp_agents
            .iter()
            .map(|a| PersistedAcpAgentDto {
                id: a.id.clone(),
                name: a.name.clone(),
                command: a.command.clone(),
                args: a.args.clone(),
            })
            .collect();
        Ok(AcpAgentsManageDto {
            agents,
            custom_agents,
            message,
        })
    }

    /// Stops and removes a live ACP session, killing its child process / remote stream and
    /// discarding any ephemeral Secret Drops owned by that session.
    pub fn stop_session_sync(&self, session_id: &str) -> Result<bool, String> {
        let sid = session_id.trim().to_owned();
        let handle = {
            let mut sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
            sessions.remove(&sid)
        };
        let existed = handle.is_some();
        if let Some(handle) = handle {
            let (reply_tx, reply_rx) = mpsc::channel();
            if handle
                .send_msg(SessionMsg::Stop { reply: reply_tx })
                .is_ok()
            {
                let _ = reply_rx.recv_timeout(Duration::from_secs(3));
            }
            handle.kill_child();
            bump_chat_live_revision();
        }
        // Always discard any ephemeral Secret Drops owned by this session.
        {
            let mut drops = self.secret_drops.lock();
            let now = drops.mono_now_ms();
            let _ = drops.discard_owner_at(&sid, now);
        }
        Ok(existed)
    }

    /// Nothing more is said in this session: the answer being written ends as it stands, and the
    /// messages still waiting in line join the conversation.
    pub(crate) fn end_conversation(&self, session_id: &str) {
        let snapshot = {
            let sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
            sessions
                .get(session_id.trim())
                .map(|handle| Arc::clone(&handle.snapshot))
        };
        if let Some(snapshot) = snapshot {
            let mut guard = snapshot.lock().unwrap_or_else(|e| e.into_inner());
            guard.conversation_ended = true;
            guard.end_unfinished_answer();
            guard.keep_waiting_prompts();
        }
    }

    /// The app quits and its agents end with it: what they were still writing, and what still
    /// waits for them, goes into the threads now.
    pub(crate) fn keep_conversations_on_exit<R: Runtime>(&self, app: &AppHandle<R>) {
        let session_ids: Vec<String> = {
            let sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
            sessions.keys().cloned().collect()
        };
        for session_id in &session_ids {
            self.end_conversation(session_id);
        }
        crate::remote_threads::write_owed_on_exit(app);
    }

    /// Inserts a deterministic in-memory live ACP session for unit tests.
    #[cfg(test)]
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn insert_test_session(
        &self,
        session_id: &str,
        status: &str,
        acp_session_id: &str,
        messages: Vec<AcpMessageDto>,
        queued_prompts: Vec<String>,
        error: Option<String>,
    ) {
        let (tx, _rx) = mpsc::channel();
        let snap = Arc::new(Mutex::new(AcpSessionSnapshot {
            session_id: session_id.to_owned(),
            agent_id: "test-agent".to_owned(),
            agent_name: "Test Agent".to_owned(),
            working_dir: String::new(),
            project: String::new(),
            branch: String::new(),
            status: status.to_owned(),
            notes_access: true,
            acp_session_id: acp_session_id.to_owned(),
            capabilities: AcpCapabilitiesDto::default(),
            messages,
            pending_approvals: Vec::new(),
            events: Vec::new(),
            session_info: None,
            activity: None,
            last_stderr: None,
            error,
            ended_at_ms: None,
            queued_prompts: VecDeque::from(queued_prompts),
            queue_held: false,
            conversation_ended: false,
            kept_prompts: Vec::new(),
        }));
        self.sessions
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(
                session_id.to_owned(),
                Arc::new(AcpSessionHandle {
                    snapshot: snap,
                    tx: Mutex::new(tx),
                    child: Arc::new(Mutex::new(None)),
                    #[cfg(test)]
                    stdin_writer: Arc::new(Mutex::new(None)),
                    is_remote: false,
                }),
            );
    }

    /// Applies a session config option (model, mode, effort, boolean flag) and returns the latest
    /// `AcpSessionInfoDto` snapshot.
    pub fn session_set_option_sync(
        &self,
        session_id: &str,
        option_id: String,
        value: String,
    ) -> Result<Option<AcpSessionInfoDto>, String> {
        let trimmed_id = session_id.trim();
        let handle = {
            let sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
            sessions
                .get(trimmed_id)
                .cloned()
                .ok_or_else(|| format!("Unknown ACP session '{session_id}'"))?
        };
        let (reply_tx, reply_rx) = mpsc::channel();
        handle.send_msg(SessionMsg::SetOption {
            option_id: option_id.trim().to_owned(),
            value,
            reply: reply_tx,
        })?;
        reply_rx
            .recv_timeout(Duration::from_secs(5))
            .map_err(|_| "Timed out waiting for ACP option update".to_owned())??;
        let info = handle
            .snapshot
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .session_info
            .clone();
        Ok(info)
    }

    /// Queues or steers a prompt in an active ACP session and returns the updated queue state.
    pub fn session_queue_sync(
        &self,
        session_id: &str,
        prompt: String,
        steer: bool,
    ) -> Result<AcpQueueResultDto, String> {
        let trimmed_prompt = prompt.trim();
        if trimmed_prompt.is_empty() {
            return Err("Prompt must not be empty".to_owned());
        }
        let trimmed_id = session_id.trim();
        let handle = {
            let sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
            sessions
                .get(trimmed_id)
                .cloned()
                .ok_or_else(|| format!("Unknown ACP session '{session_id}'"))?
        };
        let (reply_tx, reply_rx) = mpsc::channel();
        let msg = if steer {
            SessionMsg::SteerPrompt {
                prompt: trimmed_prompt.to_owned(),
                pictures: Vec::new(),
                ticket: None,
                reply: reply_tx,
            }
        } else {
            SessionMsg::QueuePrompt {
                prompt: trimmed_prompt.to_owned(),
                pictures: Vec::new(),
                ticket: None,
                reply: reply_tx,
            }
        };
        handle.send_msg(msg)?;
        reply_rx
            .recv_timeout(Duration::from_secs(5))
            .map_err(|_| "Timed out waiting for ACP queue update".to_owned())??;
        let guard = handle.snapshot.lock().unwrap_or_else(|e| e.into_inner());
        Ok(AcpQueueResultDto {
            ok: true,
            queued_prompts: guard.queued_prompts.iter().cloned().collect(),
            queue_held: guard.queue_held,
            status: guard.status.clone(),
        })
    }

    /// Releases a held prompt queue and starts the next queued prompt if idle.
    pub fn session_resume_queue_sync(&self, session_id: &str) -> Result<bool, String> {
        self.session_resume_queue(session_id)
    }

    /// Returns the live snapshot for a single ACP session by ID.
    pub(crate) fn session_live_by_id(&self, session_id: &str) -> Option<AcpLiveSessionSnapshot> {
        let sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        let handle = sessions.get(session_id.trim())?;
        let guard = handle.snapshot.lock().unwrap_or_else(|e| e.into_inner());
        Some(guard.to_live_snapshot())
    }

    /// Returns the poll DTO (including `notes_access`, `acp_session_id`, `queued_prompts`,
    /// `queue_held`, and `session_info`) for a single ACP session by ID.
    pub fn session_poll_by_id(&self, session_id: &str) -> Option<AcpSessionPollDto> {
        let sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        let handle = sessions.get(session_id.trim())?;
        let guard = handle.snapshot.lock().unwrap_or_else(|e| e.into_inner());
        Some(guard.to_poll_dto())
    }

    /// Returns whether a live ACP session has vault notes MCP access enabled.
    pub fn session_notes_access(&self, session_id: &str) -> Option<bool> {
        let sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        let handle = sessions.get(session_id.trim())?;
        let guard = handle.snapshot.lock().unwrap_or_else(|e| e.into_inner());
        Some(guard.notes_access)
    }

    /// Returns the underlying agent ACP session ID if established.
    pub fn session_acp_session_id(&self, session_id: &str) -> Option<String> {
        let sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        let handle = sessions.get(session_id.trim())?;
        let guard = handle.snapshot.lock().unwrap_or_else(|e| e.into_inner());
        (!guard.acp_session_id.is_empty()).then(|| guard.acp_session_id.clone())
    }

    /// Spawns a local ACP subprocess OR opens a paired remote ACP HTTPS stream configured by
    /// `spec`, performs the handshake, and returns the started session descriptor.
    pub fn start_session_for_thread<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        spec: LocalAcpSessionStartSpec,
    ) -> Result<AcpSessionStartDto, String> {
        let persisted = self.load_persisted_state();
        let trimmed_agent = spec.agent_id.trim();
        let trimmed_target = spec
            .target_device_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());

        let (
            resolved_cwd,
            agent_name,
            mcp_servers,
            session_meta,
            effective_notes_access,
            child_arc,
            stdin_writer,
            remote,
            target_dev_id,
            target_dev_name,
            tx,
            rx,
        ) = if let Some(dev_id) = trimmed_target {
            let device = persisted
                .acp_devices
                .iter()
                .find(|d| d.id == dev_id)
                .ok_or_else(|| format!("Paired remote ACP device '{dev_id}' not found"))?;
            let remote_agent_id = if trimmed_agent.is_empty() {
                device
                    .agents
                    .first()
                    .map(String::as_str)
                    .unwrap_or("claude")
            } else {
                trimmed_agent
            };
            let label = format!("{remote_agent_id} @ {}", device.name);

            if !remote::normalize_remote_base(&device.url).is_valid() {
                return Err(format!("Invalid remote ACP host URL: {}", device.url));
            }
            // (Empty: the computer's notebook, named once its agent runs.)
            let cwd = spec.working_dir.trim().to_owned();
            let remote_meta = build_remote_session_meta(
                &spec.project,
                &spec.working_dir,
                &spec.branch,
                spec.notes_access,
            );
            let (tx, rx) = mpsc::channel::<SessionMsg>();
            (
                cwd,
                label,
                Vec::new(),
                remote_meta,
                spec.notes_access,
                Arc::new(Mutex::new(None)),
                Arc::new(Mutex::new(None)),
                Some(RemoteAgentTarget {
                    base_url: device.url.clone(),
                    token: device.token.clone(),
                    agent_id: remote_agent_id.to_owned(),
                    device_name: device.name.clone(),
                    unsent_limit_ms: self.unsent_limit_ms,
                }),
                Some(device.id.clone()),
                Some(device.name.clone()),
                tx,
                rx,
            )
        } else {
            let home = current_home_dir();
            let dirs = standard_search_dirs(&home);
            let discovered = discover_agents_in_dirs(&dirs, &persisted.acp_agents);

            let (program, args, agent_name) = if let Some(cmd) = spec
                .custom_command
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                let mut parts = split_acp_command(cmd)?;
                if parts.is_empty() {
                    return Err("Custom ACP command must not be empty".to_owned());
                }
                let prog_token = parts.remove(0);
                let resolved = find_executable_in_dirs(&prog_token, &dirs).ok_or_else(|| {
                    format!("Custom ACP command '{prog_token}' was not found or is not executable")
                })?;
                if let Some(extra) = spec.custom_args.clone() {
                    parts.extend(extra);
                }
                let label = if trimmed_agent.is_empty() {
                    prog_token
                } else {
                    trimmed_agent.to_owned()
                };
                (resolved, parts, label)
            } else {
                let info = discovered
                    .iter()
                    .find(|a| a.id == trimmed_agent)
                    .ok_or_else(|| format!("Unknown ACP agent '{trimmed_agent}'"))?;
                let resolved = info.resolved_path.clone().ok_or_else(|| {
                    if let Some(note) = &info.note {
                        format!("ACP agent '{}' is not ready: {note}", info.name)
                    } else {
                        format!(
                            "ACP agent '{}' ({}) is not installed on PATH",
                            info.name, info.command
                        )
                    }
                })?;
                let effective_args = spec
                    .custom_args
                    .clone()
                    .unwrap_or_else(|| info.args.clone());
                (resolved, effective_args, info.name.clone())
            };

            let active_vault = read_active_vault_path(app);
            let resolved_cwd = {
                if spec.working_dir.contains('\0') {
                    return Err("Working directory contains NUL byte".to_owned());
                }
                let trimmed = spec.working_dir.trim();
                if trimmed.is_empty() {
                    active_vault
                        .clone()
                        .or_else(|| {
                            env::current_dir()
                                .ok()
                                .map(|p| p.to_string_lossy().into_owned())
                        })
                        .unwrap_or_else(|| ".".to_owned())
                } else {
                    trimmed.to_owned()
                }
            };
            if !Path::new(&resolved_cwd).is_dir() {
                return Err(format!("Working directory does not exist: {resolved_cwd}"));
            }
            let local_mcp_servers = build_local_mcp_servers(
                find_brulion_cli().as_deref(),
                active_vault.as_deref(),
                spec.notes_access,
            );
            let notes_attached = !local_mcp_servers.is_empty();

            let mut child = Command::new(&program)
                .args(&args)
                .current_dir(&resolved_cwd)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .map_err(|e| format!("Failed to spawn ACP agent '{program}': {e}"))?;

            let child_stdin = child.stdin.take();
            let child_stdout = child
                .stdout
                .take()
                .ok_or_else(|| "Failed to capture ACP agent stdout".to_owned())?;
            let child_stderr = child.stderr.take();

            let (tx, rx) = mpsc::channel::<SessionMsg>();
            let tx_stdout = tx.clone();
            thread::spawn(move || {
                let mut reader = child_stdout;
                let mut buf = [0u8; 8192];
                loop {
                    match reader.read(&mut buf) {
                        Ok(0) => {
                            let _ = tx_stdout.send(SessionMsg::StdoutEof(
                                "ACP agent closed its standard output".to_owned(),
                            ));
                            break;
                        }
                        Ok(n) => {
                            if tx_stdout
                                .send(SessionMsg::StdoutBytes(buf[..n].to_vec()))
                                .is_err()
                            {
                                break;
                            }
                        }
                        Err(e) => {
                            let _ = tx_stdout
                                .send(SessionMsg::StdoutEof(format!("ACP stdout read error: {e}")));
                            break;
                        }
                    }
                }
            });

            if let Some(stderr) = child_stderr {
                let tx_stderr = tx.clone();
                thread::spawn(move || {
                    drain_stderr_lines(stderr, |line| {
                        tx_stderr.send(SessionMsg::StderrLine(line)).is_ok()
                    });
                });
            }

            (
                resolved_cwd,
                agent_name,
                local_mcp_servers,
                QtObject::new(),
                notes_attached,
                Arc::new(Mutex::new(Some(child))),
                Arc::new(Mutex::new(child_stdin)),
                None,
                None,
                None,
                tx,
                rx,
            )
        };

        let session_id = next_id("acp");
        let resolved_project = if !spec.project.trim().is_empty() {
            spec.project.trim().to_owned()
        } else {
            app.try_state::<crate::code_mode::CodeModeRuntime>()
                .map(|cm| {
                    cm.host_projects()
                        .into_iter()
                        .find(|p| {
                            resolved_cwd == p.path
                                || resolved_cwd
                                    .starts_with(&format!("{}/", p.path.trim_end_matches('/')))
                        })
                        .map(|p| p.id)
                        .unwrap_or_default()
                })
                .unwrap_or_default()
        };
        let resolved_agent_id = if trimmed_agent.is_empty() {
            "custom".to_owned()
        } else {
            trimmed_agent.to_owned()
        };
        let snapshot = Arc::new(Mutex::new(AcpSessionSnapshot {
            session_id: session_id.clone(),
            agent_id: resolved_agent_id.clone(),
            agent_name: agent_name.clone(),
            working_dir: resolved_cwd.clone(),
            project: resolved_project,
            branch: spec.branch.trim().to_owned(),
            status: "starting".to_owned(),
            notes_access: effective_notes_access,
            acp_session_id: String::new(),
            capabilities: AcpCapabilitiesDto {
                agent_name,
                agent_version: String::new(),
                images: false,
                embedded_context: false,
                resumes: false,
                protocol_version: PROTOCOL_VERSION,
            },
            messages: Vec::new(),
            pending_approvals: Vec::new(),
            events: Vec::new(),
            session_info: None,
            activity: None,
            last_stderr: None,
            error: None,
            ended_at_ms: None,
            queued_prompts: VecDeque::new(),
            queue_held: false,
            conversation_ended: false,
            kept_prompts: Vec::new(),
        }));

        let (startup_tx, startup_rx) = mpsc::channel::<Result<(), String>>();
        let is_remote = remote.is_some();
        let answers_tx = Mutex::new(tx.clone());
        let handle = Arc::new(AcpSessionHandle {
            snapshot: Arc::clone(&snapshot),
            tx: Mutex::new(tx),
            child: Arc::clone(&child_arc),
            #[cfg(test)]
            stdin_writer: Arc::clone(&stdin_writer),
            is_remote,
        });
        {
            let mut sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
            sessions.insert(session_id.clone(), Arc::clone(&handle));
        }

        let ctx = SessionThreadCtx {
            app: app.clone(),
            sessions: Arc::clone(&self.sessions),
            session_id: session_id.clone(),
            agent_id: resolved_agent_id,
            working_dir: resolved_cwd,
            mcp_servers,
            session_meta,
            resume_acp_session_id: spec
                .resume_acp_session_id
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty()),
            first_prompt_context: spec
                .first_prompt_context
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty()),
            initial_config: spec.initial_config,
            initial_bool_config: spec.initial_bool_config,
            session_resumed: false,
            snapshot: Arc::clone(&snapshot),
            rx,
            stdin_writer,
            child: child_arc,
            remote,
            http_answers: Arc::new(move |answer| {
                let tx = answers_tx.lock().unwrap_or_else(|e| e.into_inner());
                // (The session is over: nobody waits for it.)
                let _ = tx.send(SessionMsg::Http(answer));
            }),
            unsent_prompt: None,
            stopped_unsent: Vec::new(),
            startup_tx: Some(startup_tx),
            queued_pictures: HashMap::new(),
            queued_tickets: HashMap::new(),
        };
        thread::spawn(move || run_session_thread(ctx));

        match startup_rx.recv_timeout(STARTUP_HANDSHAKE_TIMEOUT) {
            Ok(Ok(())) | Err(mpsc::RecvTimeoutError::Timeout) => {
                bump_chat_live_revision();
            }
            Ok(Err(err_msg)) => {
                handle.kill_child();
                let mut sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
                sessions.remove(&session_id);
                return Err(if is_remote {
                    err_msg
                } else {
                    format!("ACP handshake failed: {err_msg}")
                });
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                handle.kill_child();
                let mut sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
                sessions.remove(&session_id);
                return Err("ACP session worker exited during handshake".to_owned());
            }
        }

        let guard = snapshot.lock().unwrap_or_else(|e| e.into_inner());
        Ok(AcpSessionStartDto {
            session_id: guard.session_id.clone(),
            agent_id: guard.agent_id.clone(),
            working_dir: guard.working_dir.clone(),
            capabilities: guard.capabilities.clone(),
            status: guard.status.clone(),
            notes_access: guard.notes_access,
            target_device_id: target_dev_id,
            target_device_name: target_dev_name,
        })
    }

    pub(crate) fn start_local_session_for_remote<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        agent_id: &str,
        working_dir: String,
        project: String,
        branch: String,
        notes_access: bool,
    ) -> Result<String, String> {
        let trimmed_agent = agent_id.trim();
        let chosen_id = if trimmed_agent.is_empty() {
            let discovered = self.discover_local_agents_live();
            discovered
                .into_iter()
                .find(|a| a.installed)
                .map(|a| a.id)
                .ok_or_else(|| "No installed ACP agent available on this computer".to_owned())?
        } else {
            trimmed_agent.to_owned()
        };
        let started = self.start_session_for_thread(
            app,
            LocalAcpSessionStartSpec {
                agent_id: chosen_id,
                working_dir,
                project,
                branch,
                notes_access,
                ..LocalAcpSessionStartSpec::default()
            },
        )?;
        Ok(started.session_id)
    }

    fn active_session_summary(&self) -> Option<AcpActiveSessionSummaryDto> {
        // (One whose turn failed is still there, with what waits for it: its own thread ends it.)
        let sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        for handle in sessions.values() {
            let guard = handle.snapshot.lock().unwrap_or_else(|e| e.into_inner());
            if guard.status != "stopped" && guard.status != "error" {
                return Some(guard.to_summary_dto());
            }
        }
        None
    }
}

// ---------------------------------------------------------------------------
// Agent discovery (PATH + standard install locations)
// ---------------------------------------------------------------------------

struct BuiltinAgentSpec {
    id: &'static str,
    name: &'static str,
    default_command: &'static str,
    default_args: &'static [&'static str],
    probe_binaries: &'static [&'static str],
    /// Bare non-ACP CLI binary name that requires an ACP adapter (e.g. `claude`, `codex`).
    bare_cli_binary: Option<&'static str>,
    /// npm package invoked via `npx -y <pkg>` when only `bare_cli_binary` is installed.
    npx_adapter_package: Option<&'static str>,
}

const BUILTIN_AGENTS: &[BuiltinAgentSpec] = &[
    BuiltinAgentSpec {
        id: "antigravity",
        name: "Antigravity",
        default_command: "agy",
        default_args: &["acp"],
        probe_binaries: &["agy", "antigravity"],
        bare_cli_binary: None,
        npx_adapter_package: None,
    },
    BuiltinAgentSpec {
        id: "claude",
        name: "Claude Code",
        default_command: "claude-agent-acp",
        default_args: &[],
        probe_binaries: &["claude-agent-acp", "claude-code-acp"],
        bare_cli_binary: Some("claude"),
        npx_adapter_package: Some("@agentclientprotocol/claude-agent-acp"),
    },
    BuiltinAgentSpec {
        id: "codex",
        name: "Codex",
        default_command: "codex-acp",
        default_args: &[],
        probe_binaries: &["codex-acp"],
        bare_cli_binary: Some("codex"),
        npx_adapter_package: Some("@agentclientprotocol/codex-acp"),
    },
    BuiltinAgentSpec {
        id: "gemini",
        name: "Gemini CLI",
        default_command: "gemini",
        default_args: &["--acp"],
        probe_binaries: &["gemini"],
        bare_cli_binary: None,
        npx_adapter_package: None,
    },
    BuiltinAgentSpec {
        id: "opencode",
        name: "OpenCode",
        default_command: "opencode",
        default_args: &["acp"],
        probe_binaries: &["opencode"],
        bare_cli_binary: None,
        npx_adapter_package: None,
    },
];

fn current_home_dir() -> String {
    env::var("HOME")
        .or_else(|_| env::var("USERPROFILE"))
        .unwrap_or_default()
}

fn current_env_map() -> HashMap<String, String> {
    env::vars().collect()
}

fn is_executable_file(path: &Path) -> bool {
    let Ok(meta) = fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        (meta.permissions().mode() & 0o111) != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

fn standard_search_dirs(home: &str) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Some(path_var) = env::var_os("PATH") {
        dirs.extend(env::split_paths(&path_var));
    }
    if !home.is_empty() {
        let home_path = PathBuf::from(home);
        for rel in [
            ".antigravity/antigravity/bin",
            ".local/bin",
            ".npm-global/bin",
            ".cargo/bin",
            ".bun/bin",
            ".claude/local",
            "bin",
        ] {
            let candidate = home_path.join(rel);
            if !dirs.contains(&candidate) {
                dirs.push(candidate);
            }
        }
    }
    for sys in [
        "/usr/local/bin",
        "/opt/homebrew/bin",
        "/run/current-system/sw/bin",
    ] {
        let p = PathBuf::from(sys);
        if !dirs.contains(&p) {
            dirs.push(p);
        }
    }
    dirs
}

fn find_executable_in_dirs(binary: &str, dirs: &[PathBuf]) -> Option<String> {
    let trimmed = binary.trim();
    if trimmed.is_empty() || trimmed.contains('\0') {
        return None;
    }
    let direct = Path::new(trimmed);
    if direct.is_absolute() || trimmed.contains('/') || trimmed.contains('\\') {
        return is_executable_file(direct).then(|| direct.to_string_lossy().into_owned());
    }
    for dir in dirs {
        let candidate = dir.join(trimmed);
        if is_executable_file(&candidate) {
            return Some(candidate.to_string_lossy().into_owned());
        }
        #[cfg(windows)]
        {
            for ext in [".exe", ".cmd", ".bat"] {
                let win_candidate = dir.join(format!("{trimmed}{ext}"));
                if is_executable_file(&win_candidate) {
                    return Some(win_candidate.to_string_lossy().into_owned());
                }
            }
        }
    }
    None
}

/// Splits a shell-style command string into `[program, args...]` respecting single quotes,
/// double quotes, and backslash escapes without spawning a shell.
fn split_acp_command(input: &str) -> Result<Vec<String>, String> {
    if input.contains('\0') {
        return Err("ACP command contains NUL byte".to_owned());
    }
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut in_token = false;
    let mut in_single = false;
    let mut in_double = false;
    let mut chars = input.chars().peekable();

    while let Some(c) = chars.next() {
        if in_single {
            if c == '\'' {
                in_single = false;
            } else {
                current.push(c);
            }
        } else if in_double {
            if c == '"' {
                in_double = false;
            } else if c == '\\' {
                match chars.peek().copied() {
                    Some(next @ ('"' | '\\' | '$' | '`')) => {
                        chars.next();
                        current.push(next);
                    }
                    Some('\n') => {
                        chars.next();
                    }
                    _ => current.push('\\'),
                }
            } else {
                current.push(c);
            }
        } else {
            match c {
                '\'' => {
                    in_single = true;
                    in_token = true;
                }
                '"' => {
                    in_double = true;
                    in_token = true;
                }
                '\\' => {
                    if let Some(next) = chars.next() {
                        if next != '\n' {
                            current.push(next);
                            in_token = true;
                        }
                    } else {
                        current.push('\\');
                        in_token = true;
                    }
                }
                ch if ch.is_whitespace() => {
                    if in_token {
                        tokens.push(std::mem::take(&mut current));
                        in_token = false;
                    }
                }
                other => {
                    current.push(other);
                    in_token = true;
                }
            }
        }
    }

    if in_single || in_double {
        return Err("ACP command contains an unclosed quote".to_owned());
    }
    if in_token {
        tokens.push(current);
    }
    Ok(tokens)
}

fn discover_agents_in_dirs(
    dirs: &[PathBuf],
    custom_agents: &[PersistedAcpAgentConfig],
) -> Vec<AcpAgentInfoDto> {
    let mut out = Vec::with_capacity(BUILTIN_AGENTS.len() + custom_agents.len());
    for spec in BUILTIN_AGENTS {
        let mut resolved = None;
        let mut chosen_cmd = spec.default_command.to_owned();
        let mut chosen_args: Vec<String> =
            spec.default_args.iter().map(|s| (*s).to_owned()).collect();
        let mut note: Option<String> = None;

        for bin in spec.probe_binaries {
            if let Some(found) = find_executable_in_dirs(bin, dirs) {
                resolved = Some(found);
                chosen_cmd = (*bin).to_owned();
                break;
            }
        }

        if resolved.is_none()
            && let Some(bare) = spec.bare_cli_binary
            && find_executable_in_dirs(bare, dirs).is_some()
        {
            if let Some(pkg) = spec.npx_adapter_package
                && let Some(npx_path) = find_executable_in_dirs("npx", dirs)
            {
                resolved = Some(npx_path);
                chosen_cmd = "npx".to_owned();
                chosen_args = vec!["-y".to_owned(), pkg.to_owned()];
                note = Some(format!(
                    "Using npx {pkg} ACP adapter (bare '{bare}' CLI detected)"
                ));
            } else {
                note = Some(format!(
                    "Found bare '{bare}' CLI, which does not speak ACP directly; install '{}' or Node.js 'npx'",
                    spec.default_command
                ));
            }
        }

        out.push(AcpAgentInfoDto {
            id: spec.id.to_owned(),
            name: spec.name.to_owned(),
            command: chosen_cmd,
            args: chosen_args,
            installed: resolved.is_some(),
            resolved_path: resolved,
            protocol: "acp".to_owned(),
            note,
        });
    }
    for custom in custom_agents {
        if custom.id.is_empty() || custom.command.is_empty() {
            continue;
        }
        let (prog, mut args) = match split_acp_command(&custom.command) {
            Ok(mut parts) if !parts.is_empty() => {
                let prog = parts.remove(0);
                parts.extend(custom.args.iter().cloned());
                (prog, parts)
            }
            _ => (custom.command.clone(), custom.args.clone()),
        };
        let resolved = find_executable_in_dirs(&prog, dirs);
        if args.is_empty() && !custom.args.is_empty() {
            args.clone_from(&custom.args);
        }
        out.push(AcpAgentInfoDto {
            id: custom.id.clone(),
            name: if custom.name.is_empty() {
                custom.id.clone()
            } else {
                custom.name.clone()
            },
            command: prog,
            args,
            installed: resolved.is_some(),
            resolved_path: resolved,
            protocol: "acp".to_owned(),
            note: None,
        });
    }
    out
}

fn validate_custom_agent_id(raw_id: &str) -> Result<String, String> {
    let id = raw_id.trim();
    if id.is_empty() {
        return Err("Custom ACP agent id must not be empty".to_owned());
    }
    if id.len() > 64 {
        return Err("Custom ACP agent id must be 64 characters or fewer".to_owned());
    }
    if !id
        .bytes()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
    {
        return Err(
            "Custom ACP agent id may only contain lowercase letters, digits, '-' and '_'"
                .to_owned(),
        );
    }
    if BUILTIN_AGENTS.iter().any(|spec| spec.id == id) {
        return Err(format!("Cannot overwrite built-in ACP agent '{id}'"));
    }
    Ok(id.to_owned())
}

fn build_local_mcp_servers(
    cli_path: Option<&Path>,
    vault_root: Option<&str>,
    notes_access: bool,
) -> Vec<McpServer> {
    if !notes_access {
        return Vec::new();
    }
    let Some(cli) = cli_path else {
        return Vec::new();
    };
    let Some(vault) = vault_root.map(str::trim).filter(|s| !s.is_empty()) else {
        return Vec::new();
    };
    vec![McpServer {
        name: "brulion".to_owned(),
        command: cli.to_string_lossy().into_owned(),
        args: vec!["mcp".to_owned(), "--vault".to_owned(), vault.to_owned()],
        env: Vec::new(),
    }]
}

// ---------------------------------------------------------------------------
// Usage & Limits helpers (brulion-agentusage + brulion-agentlimits)
// ---------------------------------------------------------------------------

fn scan_usage_for_home(
    home: &str,
    env_map: &HashMap<String, String>,
    cache_dir: &str,
    days: u32,
    now_ms: i64,
    tz: TimeZone,
) -> AgentUsageSummaryDto {
    let clamped_days = days.clamp(1, MAX_USAGE_DAYS);
    let today = Timestamp::from_millisecond(now_ms)
        .map(|ts| tz.to_datetime(ts).date())
        .unwrap_or_else(|_| tz.to_datetime(Timestamp::now()).date());
    let query = last_days(today, i32::try_from(clamped_days).unwrap_or(30), "");

    let mut total_input: u64 = 0;
    let mut total_output: u64 = 0;
    let mut total_cache_read: u64 = 0;
    let mut total_cache_write: u64 = 0;
    let mut total_reasoning: u64 = 0;
    let mut total_requests: u64 = 0;
    let mut total_cost: f64 = 0.0;
    let mut all_costs_known = true;

    let mut providers_out: Vec<AgentUsageProviderDto> = Vec::new();
    let mut models_out: Vec<AgentUsageModelDto> = Vec::new();
    let mut daily_map: BTreeMap<String, (u64, u64, f64)> = BTreeMap::new();

    for provider in [Provider::Claude, Provider::Codex] {
        let empty_cmd: [&str; 0] = [];
        let src = source_of(provider, &empty_cmd, env_map, home);
        let mut opts = ReadOptions::new(now_ms);
        opts.time_zone = tz.clone();
        if !cache_dir.is_empty() && src.valid() {
            opts.cache_file = cache_file_for(cache_dir, &src);
        }
        let history = read_history(&src, &opts);
        let rep = report(&history, &query);

        let p_in = i64_to_u64_clamped(rep.total.tokens.input);
        let p_out = i64_to_u64_clamped(rep.total.tokens.output);
        let p_cr = i64_to_u64_clamped(rep.total.tokens.cache_read);
        let p_cw = i64_to_u64_clamped(rep.total.tokens.cache_write());
        let p_reas = i64_to_u64_clamped(rep.total.tokens.reasoning);
        let p_req = i64_to_u64_clamped(rep.total.tokens.requests);
        let p_tot = i64_to_u64_clamped(rep.total.tokens.total());

        total_input = total_input.saturating_add(p_in);
        total_output = total_output.saturating_add(p_out);
        total_cache_read = total_cache_read.saturating_add(p_cr);
        total_cache_write = total_cache_write.saturating_add(p_cw);
        total_reasoning = total_reasoning.saturating_add(p_reas);
        total_requests = total_requests.saturating_add(p_req);
        total_cost += rep.total.cost;
        if !rep.total.cost_known() {
            all_costs_known = false;
        }

        providers_out.push(AgentUsageProviderDto {
            provider: provider.name().to_owned(),
            found: history.found,
            files: u32::try_from(history.files.max(0)).unwrap_or(0),
            input_tokens: p_in,
            output_tokens: p_out,
            cache_read_tokens: p_cr,
            cache_write_tokens: p_cw,
            total_tokens: p_tot,
            requests: p_req,
            estimated_cost_usd: rep.total.cost,
        });

        for m in rep.models {
            let norm = normalized_model(&m.name);
            let known = m.totals.cost_known() || price_of(&m.name).is_some();
            models_out.push(AgentUsageModelDto {
                model: if m.name.is_empty() {
                    "unknown".to_owned()
                } else {
                    m.name
                },
                normalized_model: norm,
                provider: provider.name().to_owned(),
                input_tokens: i64_to_u64_clamped(m.totals.tokens.input),
                output_tokens: i64_to_u64_clamped(m.totals.tokens.output),
                cache_read_tokens: i64_to_u64_clamped(m.totals.tokens.cache_read),
                cache_write_tokens: i64_to_u64_clamped(m.totals.tokens.cache_write()),
                reasoning_tokens: i64_to_u64_clamped(m.totals.tokens.reasoning),
                total_tokens: i64_to_u64_clamped(m.totals.tokens.total()),
                requests: i64_to_u64_clamped(m.totals.tokens.requests),
                estimated_cost_usd: m.totals.cost,
                cost_known: known,
            });
        }

        for d in rep.days {
            let key = d.date.to_string();
            let entry = daily_map.entry(key).or_insert((0, 0, 0.0));
            entry.0 = entry
                .0
                .saturating_add(i64_to_u64_clamped(d.totals.tokens.total()));
            entry.1 = entry
                .1
                .saturating_add(i64_to_u64_clamped(d.totals.tokens.requests));
            entry.2 += d.totals.cost;
        }
    }

    models_out.sort_by(|a, b| {
        b.estimated_cost_usd
            .total_cmp(&a.estimated_cost_usd)
            .then_with(|| b.total_tokens.cmp(&a.total_tokens))
            .then_with(|| a.model.cmp(&b.model))
    });

    let daily = daily_map
        .into_iter()
        .map(
            |(date, (total_tokens, requests, estimated_cost_usd))| AgentUsageDayDto {
                date,
                total_tokens,
                requests,
                estimated_cost_usd,
            },
        )
        .collect();

    let cached_tokens = total_cache_read.saturating_add(total_cache_write);
    let total_tokens = total_input
        .saturating_add(total_output)
        .saturating_add(cached_tokens);

    AgentUsageSummaryDto {
        days: clamped_days,
        prices_as_of: PRICES_AS_OF.to_owned(),
        input_tokens: total_input,
        output_tokens: total_output,
        cached_tokens,
        cache_read_tokens: total_cache_read,
        cache_write_tokens: total_cache_write,
        reasoning_tokens: total_reasoning,
        total_tokens,
        requests: total_requests,
        estimated_cost_usd: total_cost,
        cost_known: all_costs_known,
        providers: providers_out,
        models: models_out,
        daily,
    }
}

fn provider_display_name(provider: Provider) -> &'static str {
    match provider {
        Provider::Claude => "Claude Code",
        Provider::Codex => "Codex",
        Provider::None => "Unknown",
    }
}

fn limit_kind_name(kind: LimitWindowKind) -> &'static str {
    match kind {
        LimitWindowKind::Session => "session",
        LimitWindowKind::Weekly => "weekly",
        LimitWindowKind::Model => "model",
        LimitWindowKind::Monthly => "monthly",
    }
}

fn limit_level_name(level: LimitLevel) -> &'static str {
    match level {
        LimitLevel::Normal => "normal",
        LimitLevel::Warning => "warning",
        LimitLevel::Danger => "danger",
    }
}

fn limit_window_label(kind: LimitWindowKind, model: &str, id: &str) -> String {
    match kind {
        LimitWindowKind::Session => "5h Session".to_owned(),
        LimitWindowKind::Weekly => "7d Weekly".to_owned(),
        LimitWindowKind::Model => {
            if model.is_empty() {
                format!("Model ({id})")
            } else {
                format!("{model} (Weekly)")
            }
        }
        LimitWindowKind::Monthly => {
            if id == "extra_usage" {
                "Extra Usage (Monthly)".to_owned()
            } else {
                "Monthly".to_owned()
            }
        }
    }
}

fn limits_to_account_dto(
    provider: Provider,
    fallback_plan: &str,
    signed_in: bool,
    limits: &Limits,
) -> AgentLimitAccountDto {
    let plan = if limits.plan.is_empty() {
        fallback_plan.to_owned()
    } else {
        limits.plan.clone()
    };
    let display = provider_display_name(provider);
    let account_label = if plan.is_empty() {
        display.to_owned()
    } else {
        format!("{display} ({plan})")
    };
    let status = if limits.ok() {
        "ok".to_owned()
    } else {
        failure_code(limits.failure).to_owned()
    };
    let windows = limits
        .windows
        .iter()
        .map(|w| AgentLimitWindowDto {
            id: w.id.clone(),
            label: limit_window_label(w.kind, &w.model, &w.id),
            kind: limit_kind_name(w.kind).to_owned(),
            used_percent: w.used_percent,
            level: limit_level_name(level_of(w.used_percent)).to_owned(),
            resets_at: w.resets_at_ms.and_then(format_utc_iso),
            resets_at_ms: w.resets_at_ms,
        })
        .collect();
    AgentLimitAccountDto {
        provider: provider.name().to_owned(),
        account_label,
        plan,
        signed_in,
        status,
        windows,
    }
}

#[cfg(test)]
fn inspect_limits_local_for_home(
    home: &str,
    env_map: &HashMap<String, String>,
    now_ms: i64,
) -> AgentLimitsStatusDto {
    let mut accounts = Vec::new();
    let empty_cmd: [&str; 0] = [];
    for provider in [Provider::Claude, Provider::Codex] {
        let cred_path = credentials_file(provider, &empty_cmd, env_map, home);
        let creds = read_credentials(provider, &cred_path);
        let expired = creds.expires_at_ms.is_some_and(|at| at <= now_ms);
        let failure = if !creds.ok() {
            if creds.failure == LimitsFailure::None {
                LimitsFailure::NoCredentials
            } else {
                creds.failure
            }
        } else if expired {
            LimitsFailure::Expired
        } else {
            LimitsFailure::None
        };
        let limits = Limits {
            provider,
            plan: creds.plan.clone(),
            windows: Vec::new(),
            checked_at_ms: Some(now_ms),
            failure,
            status: 0,
        };
        accounts.push(limits_to_account_dto(
            provider,
            &creds.plan,
            creds.ok() && !expired,
            &limits,
        ));
    }
    AgentLimitsStatusDto { accounts }
}

async fn inspect_limits_live_for_home(
    home: &str,
    env_map: &HashMap<String, String>,
    now_ms: i64,
) -> AgentLimitsStatusDto {
    let client = build_http_client().ok();
    let mut accounts = Vec::new();
    let empty_cmd: [&str; 0] = [];

    for provider in [Provider::Claude, Provider::Codex] {
        let cred_path = credentials_file(provider, &empty_cmd, env_map, home);
        let creds = read_credentials(provider, &cred_path);
        let expired = creds.expires_at_ms.is_some_and(|at| at <= now_ms);
        if !creds.ok() || expired {
            let failure = if !creds.ok() {
                if creds.failure == LimitsFailure::None {
                    LimitsFailure::NoCredentials
                } else {
                    creds.failure
                }
            } else {
                LimitsFailure::Expired
            };
            let limits = Limits {
                provider,
                plan: creds.plan.clone(),
                windows: Vec::new(),
                checked_at_ms: Some(now_ms),
                failure,
                status: 0,
            };
            accounts.push(limits_to_account_dto(provider, &creds.plan, false, &limits));
            continue;
        }

        let Some(http_client) = client.as_ref() else {
            let limits = Limits {
                provider,
                plan: creds.plan.clone(),
                windows: Vec::new(),
                checked_at_ms: Some(now_ms),
                failure: LimitsFailure::Offline,
                status: 0,
            };
            accounts.push(limits_to_account_dto(provider, &creds.plan, true, &limits));
            continue;
        };

        let req = usage_request(provider, &creds);
        let headers: Vec<(String, String)> =
            req.headers.into_iter().map(|h| (h.name, h.value)).collect();
        let max_bytes = i64::try_from(MAX_BODY_BYTES).unwrap_or(1024 * 1024);
        let resp = execute_http_request(
            http_client.clone(),
            req.method,
            req.url,
            headers,
            req.body,
            LIMITS_HTTP_TIMEOUT_MS,
            max_bytes,
        )
        .await;

        let http_result: HttpResult = if resp.timed_out {
            Err(HttpError::Timeout)
        } else if resp.too_large || resp.status == 0 {
            Err(HttpError::Network(resp.network_error))
        } else {
            Ok(HttpResponse {
                status: u16::try_from(resp.status).unwrap_or(0),
                headers: resp
                    .headers
                    .into_iter()
                    .map(|(k, v)| HostHeader::new(k, v))
                    .collect(),
                body: resp.body,
            })
        };

        let limits = usage_from_result(provider, &http_result, Some(now_ms));
        let signed_in = limits.failure != LimitsFailure::SignedOut;
        accounts.push(limits_to_account_dto(
            provider,
            &creds.plan,
            signed_in,
            &limits,
        ));
    }

    AgentLimitsStatusDto { accounts }
}

// ---------------------------------------------------------------------------
// Tailscale LocalAPI adapters & Host Offer / Device Pairing
// ---------------------------------------------------------------------------

struct OsTailscaleEnv {
    search_dirs: Vec<PathBuf>,
}

impl OsTailscaleEnv {
    fn new() -> Self {
        let home = current_home_dir();
        Self {
            search_dirs: standard_search_dirs(&home),
        }
    }
}

impl TailscaleEnvironment for OsTailscaleEnv {
    fn var(&self, name: &str) -> Option<String> {
        env::var(name).ok()
    }

    fn exists(&self, path: &str) -> bool {
        Path::new(path).exists()
    }

    fn is_executable(&self, path: &str) -> bool {
        is_executable_file(Path::new(path))
    }

    fn find_executable(&self, name: &str) -> Option<String> {
        find_executable_in_dirs(name, &self.search_dirs)
    }

    fn is_windows(&self) -> bool {
        cfg!(windows)
    }
}

struct OsTailscaleSocket;

impl LocalSocket for OsTailscaleSocket {
    fn exchange(
        &mut self,
        path: &str,
        request: &[u8],
        max_bytes: u64,
        timeout_ms: u64,
    ) -> Result<Vec<u8>, SocketError> {
        #[cfg(unix)]
        {
            let timeout = Some(Duration::from_millis(timeout_ms.max(100)));
            let mut stream =
                UnixStream::connect(path).map_err(|e| SocketError::NotReached(e.to_string()))?;
            let _ = stream.set_read_timeout(timeout);
            let _ = stream.set_write_timeout(timeout);
            stream.write_all(request).map_err(|e| {
                if e.kind() == io::ErrorKind::TimedOut || e.kind() == io::ErrorKind::WouldBlock {
                    SocketError::Timeout
                } else {
                    SocketError::NotReached(e.to_string())
                }
            })?;
            let _ = stream.flush();
            let mut out = Vec::new();
            let limit = usize::try_from(max_bytes).unwrap_or(usize::MAX);
            let mut buf = [0u8; 8192];
            loop {
                match stream.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        if out.len().saturating_add(n) > limit {
                            return Err(SocketError::TooLarge);
                        }
                        out.extend_from_slice(&buf[..n]);
                    }
                    Err(e)
                        if e.kind() == io::ErrorKind::TimedOut
                            || e.kind() == io::ErrorKind::WouldBlock =>
                    {
                        return Err(SocketError::Timeout);
                    }
                    Err(e) => return Err(SocketError::NotReached(e.to_string())),
                }
            }
            Ok(out)
        }
        #[cfg(not(unix))]
        {
            let _ = (path, request, max_bytes, timeout_ms);
            Err(SocketError::NotReached(
                "Unix local socket unavailable on this platform".to_owned(),
            ))
        }
    }
}

struct OsTailscaleSpawner;

impl TailscaleSpawner for OsTailscaleSpawner {
    fn run(
        &mut self,
        program: &str,
        arguments: &[String],
        timeout_ms: u64,
    ) -> Result<ProgramOutput, SpawnError> {
        let mut child = Command::new(program)
            .args(arguments)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| SpawnError::FailedToStart(e.to_string()))?;

        let mut stdout_pipe = child.stdout.take();
        let mut stderr_pipe = child.stderr.take();
        let stdout_thread = thread::spawn(move || {
            let mut buf = Vec::new();
            if let Some(mut reader) = stdout_pipe.take() {
                let _ = reader.read_to_end(&mut buf);
            }
            buf
        });
        let stderr_thread = thread::spawn(move || {
            let mut buf = Vec::new();
            if let Some(mut reader) = stderr_pipe.take() {
                let _ = reader.read_to_end(&mut buf);
            }
            buf
        });

        let deadline = Instant::now() + Duration::from_millis(timeout_ms.max(200));
        loop {
            match child.try_wait() {
                Ok(Some(status)) => {
                    let stdout = stdout_thread.join().unwrap_or_default();
                    let stderr = stderr_thread.join().unwrap_or_default();
                    return Ok(ProgramOutput {
                        normal_exit: status.code().is_some(),
                        exit_code: status.code().unwrap_or(-1),
                        stdout,
                        stderr,
                    });
                }
                Ok(None) => {
                    if Instant::now() >= deadline {
                        let _ = child.kill();
                        let _ = child.wait();
                        let _ = stdout_thread.join();
                        let _ = stderr_thread.join();
                        return Err(SpawnError::Timeout);
                    }
                    thread::sleep(Duration::from_millis(25));
                }
                Err(e) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    let _ = stdout_thread.join();
                    let _ = stderr_thread.join();
                    return Err(SpawnError::FailedToStart(e.to_string()));
                }
            }
        }
    }
}

fn tailscale_status_to_dto(status: &TailscaleStatus) -> TailscaleStatusDto {
    let peers = status
        .peers
        .iter()
        .map(|p| TailscalePeerDto {
            dns_name: p.dns_name.clone(),
            host_name: p.host_name.clone(),
            os: p.os.clone(),
            online: p.online,
            is_own_device: status.user_id != 0 && p.user_id == status.user_id,
        })
        .collect();
    TailscaleStatusDto {
        available: true,
        running: status.running(),
        backend_state: status.backend_state.clone(),
        dns_name: status.dns_name.clone(),
        host_name: status.host_name.clone(),
        ipv4: status.ipv4().map(|addr| addr.to_string()),
        login: status.login.clone(),
        display_name: status.display_name.clone(),
        tailnet: status.tailnet.clone(),
        peers,
        error: None,
    }
}

fn probe_tailscale_status() -> (Option<TailscaleStatus>, TailscaleStatusDto) {
    let ts_env = OsTailscaleEnv::new();
    let socket_path = default_tailscale_socket_path(&ts_env);
    let program_path = default_tailscale_program(&ts_env);
    if socket_path.is_empty() && program_path.is_empty() {
        return (
            None,
            TailscaleStatusDto {
                available: false,
                running: false,
                backend_state: "Offline".to_owned(),
                error: Some("Tailscale is not installed or running on this device".to_owned()),
                ..TailscaleStatusDto::default()
            },
        );
    }
    let mut api = LocalApi::new(socket_path, program_path);
    api.set_timeout_ms(2_500);
    let mut socket = OsTailscaleSocket;
    let mut spawner = OsTailscaleSpawner;
    match api.status(&mut socket, &mut spawner) {
        Ok(status) => {
            let dto = tailscale_status_to_dto(&status);
            (Some(status), dto)
        }
        Err(err_msg) => (
            None,
            TailscaleStatusDto {
                available: false,
                running: false,
                backend_state: "Offline".to_owned(),
                error: Some(err_msg),
                ..TailscaleStatusDto::default()
            },
        ),
    }
}

/// Internal parsed host offer before redaction (token is never logged or exposed in `Debug`).
struct ParsedOffer {
    dto: AcpInspectedOfferDto,
    token: String,
    pairing_code: String,
}

fn evaluate_offer_trust(
    host: &str,
    local_status: Option<&TailscaleStatus>,
) -> (bool, TrustPlan, bool, String) {
    let tailnet_host = is_tailnet_host(host);
    let trimmed_host = host.trim().trim_start_matches('[').trim_end_matches(']');
    let parsed_addr = HostAddress::parse(trimmed_host);
    let peer_addr = if !parsed_addr.is_null() {
        parsed_addr
    } else if is_tailnet_name(trimmed_host) {
        // MagicDNS `.ts.net` routes exclusively over Tailscale's CGNAT WireGuard tunnel.
        HostAddress::parse("100.64.0.1")
    } else {
        HostAddress::default()
    };

    let facts = PeerFacts {
        peer: peer_addr,
        listens_on_loopback_only: false,
        behind_serve: false,
        has_serve_header: false,
        serve_login: String::new(),
    };
    let plan = plan_trust(&facts);

    let lower_host = trimmed_host.trim_end_matches('.').to_ascii_lowercase();
    let matched_peer = local_status.and_then(|st| {
        st.peers
            .iter()
            .find(|p| p.dns_name.eq_ignore_ascii_case(&lower_host))
    });

    let whois_identity = match (local_status, matched_peer) {
        (Some(st), Some(peer)) => {
            let login = if st.user_id != 0 && peer.user_id == st.user_id {
                st.login.clone()
            } else {
                String::new()
            };
            Some(TailscaleIdentity {
                login,
                display_name: st.display_name.clone(),
                node: peer.host_name.clone(),
                node_dns_name: peer.dns_name.clone(),
                tags: Vec::new(),
                user_id: peer.user_id,
            })
        }
        (Some(st), None)
            if tailnet_host
                && st.running()
                && !st.dns_name.is_empty()
                && lower_host == st.dns_name =>
        {
            Some(TailscaleIdentity {
                login: st.login.clone(),
                display_name: st.display_name.clone(),
                node: st.host_name.clone(),
                node_dns_name: st.dns_name.clone(),
                tags: Vec::new(),
                user_id: st.user_id,
            })
        }
        _ => None,
    };

    let allowed_logins: Vec<String> = local_status
        .filter(|st| !st.login.trim().is_empty())
        .map(|st| vec![st.login.clone()])
        .unwrap_or_default();
    let this_node = local_status.map_or("", |st| st.dns_name.as_str());

    let judgement = decide(&facts, whois_identity.as_ref(), &allowed_logins, this_node);
    let reason = if judgement.trusted {
        judgement.why
    } else if tailnet_host && local_status.is_none_or(|st| !st.running()) {
        "Tailnet host verified (WireGuard address); local Tailscale daemon offline".to_owned()
    } else {
        judgement.why
    };
    (tailnet_host, plan, judgement.trusted, reason)
}

fn inspect_offer_input(
    raw: &str,
    override_name: Option<&str>,
    local_status: Option<&TailscaleStatus>,
) -> ParsedOffer {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return ParsedOffer {
            dto: AcpInspectedOfferDto {
                valid: false,
                url: String::new(),
                host: String::new(),
                display_name: String::new(),
                is_tailnet_host: false,
                ask_whois: false,
                serve_header: false,
                trusted: false,
                trust_reason: String::new(),
                has_pairing_code: false,
                has_token: false,
                agents: Vec::new(),
                error: Some("Offer or host URL must not be empty".to_owned()),
            },
            token: String::new(),
            pairing_code: String::new(),
        };
    }

    let mut url_candidate = String::new();
    let mut display_name = String::new();
    let mut pairing_code = String::new();
    let mut token = String::new();
    let mut agents: Vec<String> = Vec::new();

    if trimmed.starts_with('{') {
        if let Ok(QtValue::Object(obj)) = parse_qtjson(trimmed.as_bytes()) {
            let wrapped = if obj.contains_key(hostoffer::HOST_OFFERS_KEY) {
                obj
            } else {
                let mut container = QtObject::new();
                container.insert(
                    hostoffer::HOST_OFFERS_KEY,
                    QtValue::Array(vec![QtValue::Object(obj)]),
                );
                container
            };
            if let Some(offer) = hostoffer::host_offers(&wrapped).into_iter().next() {
                url_candidate = offer.url;
                display_name = offer.host;
                agents = offer.agents.into_iter().map(|a| a.id).collect();
            }
        }
    } else if trimmed.to_ascii_lowercase().starts_with("brulion://") {
        let parsed = QUrl::parse(trimmed, ParsingMode::Tolerant);
        let query = UrlQuery::from_url(&parsed);
        let q_url = query.query_item_value_decoded("url");
        if !q_url.trim().is_empty() {
            url_candidate = q_url.trim().to_owned();
        } else {
            let h = parsed.host();
            let port = parsed.port();
            if !h.is_empty() && !h.eq_ignore_ascii_case("pair") && !h.eq_ignore_ascii_case("acp") {
                url_candidate = if port > 0 {
                    format!("https://{h}:{port}")
                } else {
                    format!("https://{h}")
                };
            }
        }
        let q_host = query.query_item_value_decoded("host");
        let q_name = query.query_item_value_decoded("name");
        if !q_name.trim().is_empty() {
            display_name = q_name.trim().to_owned();
        } else if !q_host.trim().is_empty() {
            display_name = q_host.trim().to_owned();
        }
        let q_code = query.query_item_value_decoded("code");
        if !q_code.trim().is_empty() {
            pairing_code = remote::normalize_pairing_code(&q_code);
        }
        let q_token = query.query_item_value_decoded("token");
        if !q_token.trim().is_empty() {
            token = q_token.trim().to_owned();
        }
        let q_agents = query.query_item_value_decoded("agents");
        if !q_agents.trim().is_empty() {
            agents = q_agents
                .split(',')
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty())
                .collect();
        }
    } else {
        url_candidate = trimmed.to_owned();
    }

    let base = remote::normalize_remote_base(&url_candidate);
    if !base.is_valid() {
        return ParsedOffer {
            dto: AcpInspectedOfferDto {
                valid: false,
                url: String::new(),
                host: String::new(),
                display_name: String::new(),
                is_tailnet_host: false,
                ask_whois: false,
                serve_header: false,
                trusted: false,
                trust_reason: String::new(),
                has_pairing_code: !pairing_code.is_empty(),
                has_token: !token.is_empty(),
                agents,
                error: Some(
                    "Invalid host offer or URL (expected https://, http://, brulion://, or HostOffer JSON)"
                        .to_owned(),
                ),
            },
            token: String::new(),
            pairing_code: String::new(),
        };
    }

    let host = base.host();
    let normalized_url = base.to_display_string();
    if let Some(name) = override_name.map(str::trim).filter(|s| !s.is_empty()) {
        display_name = name.to_owned();
    }
    if display_name.is_empty() {
        display_name = host.split('.').next().unwrap_or(&host).to_owned();
    }

    let (tailnet_host, plan, trusted, trust_reason) = evaluate_offer_trust(&host, local_status);

    ParsedOffer {
        dto: AcpInspectedOfferDto {
            valid: true,
            url: normalized_url,
            host,
            display_name,
            is_tailnet_host: tailnet_host,
            ask_whois: plan.ask_whois,
            serve_header: plan.serve_header,
            trusted,
            trust_reason,
            has_pairing_code: !pairing_code.is_empty(),
            has_token: !token.is_empty(),
            agents,
            error: None,
        },
        token,
        pairing_code,
    }
}

fn read_notebook_host_offers(vault_root: Option<&str>) -> Vec<AcpNotebookOfferDto> {
    let Some(root) = vault_root.filter(|s| !s.trim().is_empty()) else {
        return Vec::new();
    };
    let config_path = Path::new(root).join(".brulion").join("config.json");
    let Ok(bytes) = fs::read(config_path) else {
        return Vec::new();
    };
    let Ok(QtValue::Object(obj)) = parse_qtjson(&bytes) else {
        return Vec::new();
    };
    hostoffer::host_offers(&obj)
        .into_iter()
        .map(|offer| AcpNotebookOfferDto {
            url: offer.url,
            host: offer.host,
            agents: offer.agents.into_iter().map(|a| a.id).collect(),
        })
        .collect()
}

fn read_active_vault_path<R: Runtime>(app: &AppHandle<R>) -> Option<String> {
    let backend = app.state::<Mutex<AppBackend>>();
    let guard = backend.lock().unwrap_or_else(|e| e.into_inner());
    guard.active_vault_path().map(str::to_owned)
}

// ---------------------------------------------------------------------------
// 11 Registered Tauri Commands
// ---------------------------------------------------------------------------

/// 1. Probes PATH and standard install locations for local ACP coding agents (`antigravity`,
/// `claude`, `codex`, `gemini`, `opencode`, plus saved custom binaries) and returns active session
/// summary if any.
#[tauri::command]
pub async fn acp_discover_agents<R: Runtime>(
    app: AppHandle<R>,
) -> Result<AcpDiscoverResultDto, String> {
    let app_for_work = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let runtime = app_for_work.state::<AcpAgentsRuntime>();
        let persisted = runtime.load_persisted_state();
        let home = current_home_dir();
        let dirs = standard_search_dirs(&home);
        let agents = discover_agents_in_dirs(&dirs, &persisted.acp_agents);
        let active_session = runtime.active_session_summary();
        // An agent may have been installed since the share wrote them.
        refresh_shared_agents(&app_for_work);
        Ok::<_, String>(AcpDiscoverResultDto {
            agents,
            active_session,
        })
    })
    .await
    .map_err(|e| format!("ACP discovery task failed: {e}"))?
}

/// 2. Spawns a local ACP coding agent subprocess over stdio OR opens a remote ACP HTTPS stream on a
/// paired linked device (`target_device_id`), performs the ACP `initialize` + `session/new` (or
/// `session/resume` / `session/load` when `resume_session_id` is supplied) handshake, emits live
/// `"brulion://acp-event"` events, and returns the session descriptor.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn acp_session_start<R: Runtime>(
    app: AppHandle<R>,
    agent_id: String,
    working_dir: String,
    custom_command: Option<String>,
    custom_args: Option<Vec<String>>,
    target_device_id: Option<String>,
    notes_access: Option<bool>,
    resume_session_id: Option<String>,
    project: Option<String>,
    branch: Option<String>,
) -> Result<AcpSessionStartDto, String> {
    let app_for_work = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let runtime = app_for_work.state::<AcpAgentsRuntime>();
        runtime.start_session_for_thread(
            &app_for_work,
            LocalAcpSessionStartSpec {
                agent_id,
                working_dir,
                custom_command,
                custom_args,
                target_device_id,
                project: project.unwrap_or_default(),
                branch: branch.unwrap_or_default(),
                notes_access: notes_access.unwrap_or(false),
                resume_acp_session_id: resume_session_id,
                first_prompt_context: None,
                initial_config: BTreeMap::new(),
                initial_bool_config: BTreeMap::new(),
            },
        )
    })
    .await
    .map_err(|e| format!("ACP session start task failed: {e}"))?
}

/// 3. Sends a live prompt turn to an active ACP coding session.
#[tauri::command]
pub async fn acp_session_send<R: Runtime>(
    app: AppHandle<R>,
    session_id: String,
    prompt: String,
    mode: Option<String>,
) -> Result<AcpSessionSendDto, String> {
    let app_for_work = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let trimmed_prompt = prompt.trim();
        if trimmed_prompt.is_empty() {
            return Err("Prompt must not be empty".to_owned());
        }
        let runtime = app_for_work.state::<AcpAgentsRuntime>();
        let handle = {
            let sessions = runtime.sessions.lock().unwrap_or_else(|e| e.into_inner());
            sessions
                .get(session_id.trim())
                .cloned()
                .ok_or_else(|| format!("Unknown ACP session '{session_id}'"))?
        };
        let turn_id = next_id("turn");
        let (reply_tx, reply_rx) = mpsc::channel();
        handle.send_msg(SessionMsg::Prompt {
            turn_id: turn_id.clone(),
            prompt: trimmed_prompt.to_owned(),
            pictures: Vec::new(),
            mode,
            ticket: None,
            reply: reply_tx,
        })?;
        reply_rx
            .recv_timeout(Duration::from_secs(5))
            .map_err(|_| "Timed out dispatching ACP prompt".to_owned())??;
        Ok::<_, String>(AcpSessionSendDto { ok: true, turn_id })
    })
    .await
    .map_err(|e| format!("ACP send task failed: {e}"))?
}

/// 4. Answers a pending ACP tool-approval request (`allow` / `reject`).
#[tauri::command]
pub async fn acp_session_respond_permission<R: Runtime>(
    app: AppHandle<R>,
    session_id: String,
    request_id: String,
    approved: bool,
    option_id: Option<String>,
) -> Result<AcpOkDto, String> {
    let app_for_work = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let runtime = app_for_work.state::<AcpAgentsRuntime>();
        let handle = {
            let sessions = runtime.sessions.lock().unwrap_or_else(|e| e.into_inner());
            sessions
                .get(session_id.trim())
                .cloned()
                .ok_or_else(|| format!("Unknown ACP session '{session_id}'"))?
        };
        let (reply_tx, reply_rx) = mpsc::channel();
        handle.send_msg(SessionMsg::PermissionResponse {
            request_id,
            approved,
            option_id,
            reply: reply_tx,
        })?;
        reply_rx
            .recv_timeout(Duration::from_secs(5))
            .map_err(|_| "Timed out answering ACP permission request".to_owned())??;
        Ok::<_, String>(AcpOkDto { ok: true })
    })
    .await
    .map_err(|e| format!("ACP permission task failed: {e}"))?
}

/// 5a. Gracefully cancels the active turn in an ACP session (`session/cancel`) without killing the
/// underlying agent process.
#[tauri::command]
pub async fn acp_session_cancel<R: Runtime>(
    app: AppHandle<R>,
    session_id: String,
) -> Result<AcpOkDto, String> {
    let app_for_work = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let runtime = app_for_work.state::<AcpAgentsRuntime>();
        let handle = {
            let sessions = runtime.sessions.lock().unwrap_or_else(|e| e.into_inner());
            sessions
                .get(session_id.trim())
                .cloned()
                .ok_or_else(|| format!("Unknown ACP session '{session_id}'"))?
        };
        let (reply_tx, reply_rx) = mpsc::channel();
        handle.send_msg(SessionMsg::Cancel { reply: reply_tx })?;
        reply_rx
            .recv_timeout(Duration::from_secs(5))
            .map_err(|_| "Timed out cancelling ACP turn".to_owned())??;
        Ok::<_, String>(AcpOkDto { ok: true })
    })
    .await
    .map_err(|e| format!("ACP cancel task failed: {e}"))?
}

/// 5. Cancels and terminates an active ACP child process and discards any secret drops owned by
/// that session.
#[tauri::command]
pub async fn acp_session_stop<R: Runtime>(
    app: AppHandle<R>,
    session_id: String,
) -> Result<AcpOkDto, String> {
    let app_for_work = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let runtime = app_for_work.state::<AcpAgentsRuntime>();
        // The answer it was writing stays in the thread, as far as it got, and so does what waited
        // for its end.
        let _ = runtime.session_cancel(&session_id);
        crate::remote_threads::keep_ended_acp_session(&app_for_work, &session_id);
        let _ = runtime.stop_session_sync(&session_id)?;
        Ok::<_, String>(AcpOkDto { ok: true })
    })
    .await
    .map_err(|e| format!("ACP stop task failed: {e}"))?
}

/// 6. Polls buffered events, messages, pending tool-approval requests, and state for an ACP
/// session.
#[tauri::command]
pub async fn acp_session_poll<R: Runtime>(
    app: AppHandle<R>,
    session_id: String,
) -> Result<AcpSessionPollDto, String> {
    let app_for_work = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let runtime = app_for_work.state::<AcpAgentsRuntime>();
        runtime
            .session_poll_by_id(&session_id)
            .ok_or_else(|| format!("Unknown ACP session '{session_id}'"))
    })
    .await
    .map_err(|e| format!("ACP poll task failed: {e}"))?
}

/// 6a. Lists, adds, or removes custom ACP agent definitions persisted in `shell-state.json`.
#[tauri::command]
pub async fn acp_agents_manage<R: Runtime>(
    app: AppHandle<R>,
    action: String,
    id: Option<String>,
    name: Option<String>,
    command: Option<String>,
    args: Option<Vec<String>>,
) -> Result<AcpAgentsManageDto, String> {
    let app_for_work = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let runtime = app_for_work.state::<AcpAgentsRuntime>();
        let managed = runtime.manage_custom_agents(&action, id, name, command, args)?;
        refresh_shared_agents(&app_for_work);
        Ok::<_, String>(managed)
    })
    .await
    .map_err(|e| format!("ACP agents manage task failed: {e}"))?
}

/// 6b. Sets an ACP session config option (model, mode, effort, boolean flag) and returns the
/// updated session info snapshot.
#[tauri::command]
pub async fn acp_session_set_option<R: Runtime>(
    app: AppHandle<R>,
    session_id: String,
    option_id: String,
    value: String,
) -> Result<AcpSessionOptionResultDto, String> {
    let app_for_work = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let runtime = app_for_work.state::<AcpAgentsRuntime>();
        let session_info = runtime.session_set_option_sync(&session_id, option_id, value)?;
        Ok::<_, String>(AcpSessionOptionResultDto {
            ok: true,
            session_info,
        })
    })
    .await
    .map_err(|e| format!("ACP set option task failed: {e}"))?
}

/// 6c. Queues or steers a prompt in an active ACP coding session.
#[tauri::command]
pub async fn acp_session_queue<R: Runtime>(
    app: AppHandle<R>,
    session_id: String,
    prompt: String,
    steer: Option<bool>,
) -> Result<AcpQueueResultDto, String> {
    let app_for_work = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let runtime = app_for_work.state::<AcpAgentsRuntime>();
        runtime.session_queue_sync(&session_id, prompt, steer.unwrap_or(false))
    })
    .await
    .map_err(|e| format!("ACP queue task failed: {e}"))?
}

/// 6e. Waits until it is known what became of a message sent to an agent of a paired computer
/// (`deliveryId` of `acp_thread_send` and `acp_thread_delegate`): the computer has it, or it is
/// given back, and the window puts it into its field again.
#[tauri::command]
pub async fn acp_message_delivery<R: Runtime>(
    app: AppHandle<R>,
    delivery_id: String,
) -> Result<AcpDeliveryDto, String> {
    let runtime = app.state::<AcpAgentsRuntime>();
    Ok(runtime.deliveries.outcome(&delivery_id).await)
}

/// 6f. The window takes a message that was given back into its field: it leaves its thread. False:
/// the thread keeps it (the window came too late, or the thread's notebook is not open).
#[tauri::command]
pub async fn acp_message_take_back<R: Runtime>(
    app: AppHandle<R>,
    delivery_id: String,
) -> Result<bool, String> {
    let app_for_work = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let runtime = app_for_work.state::<AcpAgentsRuntime>();
        let Some(offer) = runtime.deliveries.take_back(&delivery_id) else {
            return false;
        };
        let is_taken = crate::remote_threads::take_message_out(&app_for_work, &offer);
        if is_taken {
            runtime.forget_message(&offer.session_id, &offer.message_id);
        } else {
            crate::remote_threads::tell_why_unsent(&app_for_work, &offer);
        }
        is_taken
    })
    .await
    .map_err(|e| format!("Taking the message back failed: {e}"))
}

/// 6d. Resumes a held prompt queue for an active ACP coding session.
#[tauri::command]
pub async fn acp_session_resume_queue<R: Runtime>(
    app: AppHandle<R>,
    session_id: String,
) -> Result<AcpQueueResultDto, String> {
    let app_for_work = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let runtime = app_for_work.state::<AcpAgentsRuntime>();
        let ok = crate::remote_threads::resume_acp_queue(&app_for_work, &session_id)?;
        let snapshot = runtime.session_poll_by_id(&session_id);
        let (queued_prompts, queue_held, status) = snapshot
            .map(|s| (s.queued_prompts, s.queue_held, s.status))
            .unwrap_or_else(|| (Vec::new(), false, "stopped".to_owned()));
        Ok::<_, String>(AcpQueueResultDto {
            ok,
            queued_prompts,
            queue_held,
            status,
        })
    })
    .await
    .map_err(|e| format!("ACP resume queue task failed: {e}"))?
}

/// 7. Scans local Claude Code and Codex session logs via `brulion-agentusage` and returns token
/// totals, per-model breakdown, and API-equivalent USD cost.
#[tauri::command]
pub async fn agent_usage_summary<R: Runtime>(
    app: AppHandle<R>,
    days: Option<u32>,
) -> Result<AgentUsageSummaryDto, String> {
    let app_for_work = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let runtime = app_for_work.state::<AcpAgentsRuntime>();
        let cache_dir = runtime
            .cache_dir
            .as_deref()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        let home = current_home_dir();
        let env_map = current_env_map();
        let tz = TimeZone::system();
        let now_ms = current_utc_ms();
        Ok::<_, String>(scan_usage_for_home(
            &home,
            &env_map,
            &cache_dir,
            days.unwrap_or(DEFAULT_USAGE_DAYS),
            now_ms,
            tz,
        ))
    })
    .await
    .map_err(|e| format!("Agent usage scan task failed: {e}"))?
}

/// 8. Inspects local Claude Code and Codex sign-in files and fetches subscription rate-limit
/// quota windows via `brulion-agentlimits` (gracefully returning empty windows when signed out).
#[tauri::command]
pub async fn agent_limits_status() -> Result<AgentLimitsStatusDto, String> {
    let home = current_home_dir();
    let env_map = current_env_map();
    let now_ms = current_utc_ms();
    Ok(inspect_limits_live_for_home(&home, &env_map, now_ms).await)
}

/// 9. Creates an owner-only (`0o600` on Unix) ephemeral Secret Drop file backed by
/// `brulion_secretdrop::SecretDrop` with bounded lifetime (`<= MAX_LIFETIME_MS`), deleted when
/// that is up by a thread of its own and at the latest when the app ends. Never returns or
/// persists the secret value.
#[tauri::command]
pub async fn secret_drop_create<R: Runtime>(
    app: AppHandle<R>,
    owner: String,
    label: String,
    secret_value: String,
    lifetime_seconds: Option<u64>,
) -> Result<SecretDropInfoDto, String> {
    let app_for_work = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let runtime = app_for_work.state::<AcpAgentsRuntime>();
        runtime
            .secret_drops
            .create(&owner, &label, &secret_value, lifetime_seconds)
    })
    .await
    .map_err(|e| format!("Secret drop create task failed: {e}"))?
}

/// 10. Sweeps expired ephemeral secret drops via `SecretDrop::tick`, lists active drops
/// (metadata only), or discards drops for `owner` or all active drops immediately.
#[tauri::command]
pub async fn secret_drop_list_or_discard<R: Runtime>(
    app: AppHandle<R>,
    action: String,
    owner: Option<String>,
) -> Result<SecretDropListDto, String> {
    let app_for_work = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let runtime = app_for_work.state::<AcpAgentsRuntime>();
        let mut drops = runtime.secret_drops.lock();
        let mono_now = drops.mono_now_ms();
        match action.trim() {
            "list" => Ok(drops.list_at(owner.as_deref(), mono_now)),
            "discard" => {
                let target = owner
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| "Owner is required for secret_drop discard".to_owned())?;
                Ok(drops.discard_owner_at(target, mono_now))
            }
            "discardAll" => Ok(drops.discard_all_at(mono_now)),
            other => Err(format!(
                "Unsupported secret_drop action '{other}' (expected list, discard, or discardAll)"
            )),
        }
    })
    .await
    .map_err(|e| format!("Secret drop management task failed: {e}"))?
}

#[allow(clippy::too_many_arguments)]
fn execute_acp_devices_manage<F>(
    runtime: &AcpAgentsRuntime,
    vault_root: Option<&str>,
    action: &str,
    offer_or_url: Option<&str>,
    device_id: Option<&str>,
    name: Option<&str>,
    env_disabled: bool,
    probe_ts: F,
) -> Result<AcpDevicesManageDto, String>
where
    F: FnOnce() -> (Option<TailscaleStatus>, TailscaleStatusDto),
{
    let notebook_offers = read_notebook_host_offers(vault_root);
    let mut persisted = runtime.load_persisted_state();
    let has_share_activity = runtime.has_share_activity();
    let action_str = action.trim();

    match action_str {
        "status" => {
            let probe_ctx = TailscaleProbeContext {
                env_disabled,
                has_paired_devices: !persisted.acp_devices.is_empty(),
                has_notebook_offers: !notebook_offers.is_empty(),
                has_share_activity,
                session_opted_in: runtime.is_tailscale_probe_opted_in(),
                explicit_request: false,
            };
            let (_ts_raw, ts_dto) = probe_tailscale_status_with(probe_ctx, probe_ts);
            let devices_out = persisted
                .acp_devices
                .iter()
                .map(AcpPairedDeviceDto::from)
                .collect();
            Ok(AcpDevicesManageDto {
                ok: true,
                action: "status".to_owned(),
                tailscale: ts_dto,
                devices: devices_out,
                notebook_offers,
                inspected_offer: None,
                message: None,
            })
        }
        "inspectOffer" => {
            if !env_disabled {
                runtime.set_tailscale_probe_opted_in(true);
            }
            let probe_ctx = TailscaleProbeContext {
                env_disabled,
                has_paired_devices: !persisted.acp_devices.is_empty(),
                has_notebook_offers: !notebook_offers.is_empty(),
                has_share_activity,
                session_opted_in: runtime.is_tailscale_probe_opted_in(),
                explicit_request: true,
            };
            let (ts_raw, ts_dto) = probe_tailscale_status_with(probe_ctx, probe_ts);
            let raw = offer_or_url.unwrap_or_default();
            let parsed = inspect_offer_input(raw, name, ts_raw.as_ref());
            let ok = parsed.dto.valid;
            let msg = parsed.dto.error.clone();
            let devices_out = persisted
                .acp_devices
                .iter()
                .map(AcpPairedDeviceDto::from)
                .collect();
            Ok(AcpDevicesManageDto {
                ok,
                action: "inspectOffer".to_owned(),
                tailscale: ts_dto,
                devices: devices_out,
                notebook_offers,
                inspected_offer: Some(parsed.dto),
                message: msg,
            })
        }
        "pair" => {
            if !env_disabled {
                runtime.set_tailscale_probe_opted_in(true);
            }
            let probe_ctx = TailscaleProbeContext {
                env_disabled,
                has_paired_devices: !persisted.acp_devices.is_empty(),
                has_notebook_offers: !notebook_offers.is_empty(),
                has_share_activity,
                session_opted_in: runtime.is_tailscale_probe_opted_in(),
                explicit_request: true,
            };
            let (ts_raw, ts_dto) = probe_tailscale_status_with(probe_ctx, probe_ts);
            let raw = offer_or_url.unwrap_or_default();
            let parsed = inspect_offer_input(raw, name, ts_raw.as_ref());
            if !parsed.dto.valid {
                return Err(parsed
                    .dto
                    .error
                    .unwrap_or_else(|| "Invalid remote ACP offer or URL".to_owned()));
            }
            let paired_at = format_utc_iso(current_utc_ms()).unwrap_or_else(|| "now".to_owned());
            let new_id = device_id
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .unwrap_or_else(|| next_id("dev"));

            let existing_idx = persisted
                .acp_devices
                .iter()
                .position(|d| hostoffer::same_host(&d.url, &parsed.dto.url) || d.id == new_id);

            let local_dev_name = env::var("HOSTNAME")
                .or_else(|_| env::var("COMPUTERNAME"))
                .ok()
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "Brulion Desktop".to_owned());

            let (effective_token, remote_device_id) = if !parsed.token.is_empty() {
                (parsed.token, None)
            } else if parsed.pairing_code.is_empty()
                && existing_idx.is_some_and(|idx| !persisted.acp_devices[idx].token.is_empty())
            {
                let idx = existing_idx.expect("checked");
                (persisted.acp_devices[idx].token.clone(), None)
            } else {
                let exchanged = exchange_remote_pairing_code(
                    &parsed.dto.url,
                    &parsed.pairing_code,
                    &local_dev_name,
                )?;
                (exchanged.token, exchanged.device_id)
            };

            let entry_id = device_id
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .or(remote_device_id)
                .or_else(|| existing_idx.map(|idx| persisted.acp_devices[idx].id.clone()))
                .unwrap_or(new_id);

            let mut entry = PersistedAcpDevice {
                id: entry_id,
                name: parsed.dto.display_name.clone(),
                host: parsed.dto.host.clone(),
                url: parsed.dto.url.clone(),
                token: effective_token,
                tailnet_trusted: parsed.dto.trusted,
                trust_reason: parsed.dto.trust_reason.clone(),
                device_kind: devices::device_kind_name(devices::DeviceKind::Computer).to_owned(),
                agents: parsed.dto.agents.clone(),
                paired_at,
            };
            entry.normalize();

            if let Some(idx) = existing_idx {
                persisted.acp_devices[idx] = entry;
            } else {
                persisted.acp_devices.push(entry);
            }
            runtime.save_persisted_state(&persisted)?;

            let message = if parsed.pairing_code.is_empty() {
                format!("Paired remote ACP host '{}'", parsed.dto.display_name)
            } else {
                format!(
                    "Paired remote ACP host '{}' with pairing code",
                    parsed.dto.display_name
                )
            };
            let devices_out = persisted
                .acp_devices
                .iter()
                .map(AcpPairedDeviceDto::from)
                .collect();
            Ok(AcpDevicesManageDto {
                ok: true,
                action: "pair".to_owned(),
                tailscale: ts_dto,
                devices: devices_out,
                notebook_offers,
                inspected_offer: Some(parsed.dto),
                message: Some(message),
            })
        }
        "remove" => {
            let target_id = device_id
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| "deviceId is required for action 'remove'".to_owned())?;
            let before = persisted.acp_devices.len();
            persisted.acp_devices.retain(|d| d.id != target_id);
            let removed = persisted.acp_devices.len() < before;
            if removed {
                runtime.save_persisted_state(&persisted)?;
                crate::remote_threads::purge_remote_threads_cache_for_device(
                    runtime.remote_threads_cache_path().as_deref(),
                    target_id,
                );
            }
            if persisted.acp_devices.is_empty() && notebook_offers.is_empty() && !has_share_activity
            {
                runtime.set_tailscale_probe_opted_in(false);
            }
            let probe_ctx = TailscaleProbeContext {
                env_disabled,
                has_paired_devices: !persisted.acp_devices.is_empty(),
                has_notebook_offers: !notebook_offers.is_empty(),
                has_share_activity,
                session_opted_in: runtime.is_tailscale_probe_opted_in(),
                explicit_request: false,
            };
            let (_ts_raw, ts_dto) = probe_tailscale_status_with(probe_ctx, probe_ts);
            let devices_out = persisted
                .acp_devices
                .iter()
                .map(AcpPairedDeviceDto::from)
                .collect();
            Ok(AcpDevicesManageDto {
                ok: removed,
                action: "remove".to_owned(),
                tailscale: ts_dto,
                devices: devices_out,
                notebook_offers,
                inspected_offer: None,
                message: Some(if removed {
                    format!("Removed remote device '{target_id}'")
                } else {
                    format!("Remote device '{target_id}' was not found")
                }),
            })
        }
        other => Err(format!(
            "Unsupported acp_devices_manage action '{other}' (expected status, pair, remove, or inspectOffer)"
        )),
    }
}

/// 11. Inspects local Tailscale status (`brulion-tailscale`), parses & evaluates trust plans for
/// remote Brulion ACP host offers (`brulion-acp::{devices, hostoffer}`), and persists or removes
/// paired remote devices in `shell-state.json` (`0o600` on Unix).
#[tauri::command]
pub async fn acp_devices_manage<R: Runtime>(
    app: AppHandle<R>,
    action: String,
    offer_or_url: Option<String>,
    device_id: Option<String>,
    name: Option<String>,
) -> Result<AcpDevicesManageDto, String> {
    let app_for_work = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let runtime = app_for_work.state::<AcpAgentsRuntime>();
        let vault_root = read_active_vault_path(&app_for_work);
        execute_acp_devices_manage(
            &runtime,
            vault_root.as_deref(),
            &action,
            offer_or_url.as_deref(),
            device_id.as_deref(),
            name.as_deref(),
            is_host_tailscale_probe_disabled(),
            probe_tailscale_status,
        )
    })
    .await
    .map_err(|e| format!("ACP devices management task failed: {e}"))?
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct RemotePairResponse {
    token: String,
    device_id: Option<String>,
}

/// Exchanges a pairing code (or trusted tailnet peer identity) against `POST /acp/v1/pair` and
/// returns the issued bearer token. Disables cross-host redirects to avoid leaking credentials.
fn exchange_remote_pairing_code(
    base_url_str: &str,
    pairing_code: &str,
    device_name: &str,
) -> Result<RemotePairResponse, String> {
    let base = remote::normalize_remote_base(base_url_str);
    if !base.is_valid() {
        return Err(format!("Invalid remote ACP host URL: {base_url_str}"));
    }
    let pair_url = remote::remote_url(&base, "pair").to_encoded();
    let normalized_code = remote::normalize_pairing_code(pairing_code);
    let body = serde_json::json!({
        "code": normalized_code,
        "device": device_name.trim(),
    });
    let client = build_no_redirect_http_client(10, 15)?;
    tauri::async_runtime::block_on(async move {
        let resp = client
            .post(&pair_url)
            .header("Content-Type", "application/json")
            .body(body.to_string())
            .send()
            .await
            .map_err(|e| format!("Cannot reach remote ACP host for pairing ({pair_url}): {e}"))?;
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        if !status.is_success() {
            let api_msg = serde_json::from_str::<serde_json::Value>(&text)
                .ok()
                .and_then(|v| {
                    v.get("error")
                        .and_then(|e| e.get("message"))
                        .and_then(serde_json::Value::as_str)
                        .map(str::to_owned)
                })
                .unwrap_or_else(|| truncate_str(text.trim(), 200));
            return Err(format!(
                "Remote ACP pairing failed (HTTP {}): {api_msg}",
                status.as_u16()
            ));
        }
        let val: serde_json::Value = serde_json::from_str(&text)
            .map_err(|e| format!("Invalid JSON response from remote ACP pairing: {e}"))?;
        let token = val
            .get("token")
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .unwrap_or("")
            .to_owned();
        if token.is_empty() {
            return Err("Remote ACP host did not return a pairing bearer token".to_owned());
        }
        let device_id = val
            .get("device")
            .and_then(|d| d.get("id"))
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        Ok(RemotePairResponse { token, device_id })
    })
}

// ---------------------------------------------------------------------------
// GUI Host Sharing (`acpShare`): supervise `brulion-cli acp serve`, publish
// notebook host offers, generate pairing codes/QR, and manage paired clients
// ---------------------------------------------------------------------------

const PAIRING_CODE_ALPHABET: &[u8] = b"ABCDEFGHJKMNPQRSTUVWXYZ23456789";

fn find_brulion_cli() -> Option<PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(exe) = env::current_exe()
        && let Some(parent) = exe.parent()
    {
        dirs.push(parent.to_path_buf());
        // Dev build convenience: src-tauri/target/{debug,release} -> ../../rust/target/{debug,release}
        if let Some(profile) = parent.file_name().and_then(|n| n.to_str())
            && let Some(repo_root) = parent
                .parent()
                .and_then(Path::parent)
                .and_then(Path::parent)
        {
            dirs.push(repo_root.join("rust").join("target").join(profile));
            dirs.push(repo_root.join("rust").join("target").join("release"));
            dirs.push(repo_root.join("rust").join("target").join("debug"));
        }
    }
    if let Some(path_var) = env::var_os("PATH") {
        dirs.extend(env::split_paths(&path_var));
    }
    #[cfg(windows)]
    let names = ["brulion-cli.exe", "brulion-cli"];
    #[cfg(not(windows))]
    let names = ["brulion-cli"];
    for d in dirs {
        for n in names {
            let p = d.join(n);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
}

fn qr_svg_for_uri(uri: &str) -> Option<String> {
    let code = brulion_qr::encode(uri)?;
    let size = code.size;
    let pad = 2;
    let total = size + pad * 2;
    let mut paths = String::new();
    for y in 0..size {
        for x in 0..size {
            if code.dark(x, y) {
                paths.push_str(&format!("M{},{}h1v1h-1z", x + pad, y + pad));
            }
        }
    }
    Some(format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {total} {total}\" shape-rendering=\"crispEdges\"><rect width=\"{total}\" height=\"{total}\" fill=\"currentColor\" fill-opacity=\"0\"/><path d=\"{paths}\" fill=\"currentColor\"/></svg>"
    ))
}

fn generate_pairing_code_8() -> String {
    let alpha_len = PAIRING_CODE_ALPHABET.len();
    let max_unbiased = (256 / alpha_len) * alpha_len;
    let mut out = String::with_capacity(9);
    let mut buf = [0u8; 32];
    let mut chars_picked = 0usize;
    while chars_picked < 8 {
        brulion_crypto::system_random(&mut buf);
        for &byte in &buf {
            if usize::from(byte) >= max_unbiased {
                continue;
            }
            if chars_picked == 4 {
                out.push('-');
            }
            out.push(PAIRING_CODE_ALPHABET[usize::from(byte) % alpha_len] as char);
            chars_picked += 1;
            if chars_picked == 8 {
                break;
            }
        }
    }
    out
}

fn write_private_file_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Cannot create directory {}: {e}", parent.display()))?;
    }
    let tmp_name = format!(
        ".{}.tmp.{}",
        path.file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("acp-remote.json"),
        next_id("w")
    );
    let tmp_path = path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join(tmp_name);
    let mut opts = OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    opts.mode(0o600);
    let mut file = opts
        .open(&tmp_path)
        .map_err(|e| format!("Cannot create temp file {}: {e}", tmp_path.display()))?;
    #[cfg(unix)]
    let _ = file.set_permissions(fs::Permissions::from_mode(0o600));
    if let Err(e) = file.write_all(bytes).and_then(|()| file.flush()) {
        drop(file);
        let _ = fs::remove_file(&tmp_path);
        return Err(format!("Cannot write {}: {e}", tmp_path.display()));
    }
    drop(file);
    fs::rename(&tmp_path, path).map_err(|e| {
        let _ = fs::remove_file(&tmp_path);
        format!("Cannot replace {}: {e}", path.display())
    })
}

fn load_or_init_acp_remote_json(path: &Path) -> serde_json::Map<String, serde_json::Value> {
    if let Ok(raw) = fs::read_to_string(path)
        && let Ok(serde_json::Value::Object(map)) = serde_json::from_str(&raw)
        && map.get("format").and_then(serde_json::Value::as_str) == Some("brulion-acp-host")
    {
        return map;
    }
    let mut map = serde_json::Map::new();
    map.insert(
        "format".to_owned(),
        serde_json::Value::String("brulion-acp-host".to_owned()),
    );
    map.insert("version".to_owned(), serde_json::Value::Number(1.into()));
    map.insert("devices".to_owned(), serde_json::Value::Array(Vec::new()));
    map
}

fn persist_pairing_code_to_file(
    path: &Path,
    display_code: &str,
    expires_at_ms: i64,
) -> Result<(), String> {
    let raw_code = remote::normalize_pairing_code(display_code);
    if raw_code.len() != 8 {
        return Err("Pairing code must contain 8 alphanumeric characters".to_owned());
    }
    let expires_iso = format_utc_iso(expires_at_ms)
        .ok_or_else(|| "Invalid pairing expiry timestamp".to_owned())?;
    let mut map = load_or_init_acp_remote_json(path);
    let hash = brulion_crypto::sha256_hex(raw_code.as_bytes());
    map.insert(
        "pairing".to_owned(),
        serde_json::json!({
            "hash": hash,
            "expires": expires_iso,
            "attempts": 0,
        }),
    );
    let json = serde_json::to_string_pretty(&serde_json::Value::Object(map))
        .map_err(|e| format!("Cannot serialize acp-remote.json: {e}"))?;
    write_private_file_atomic(path, json.as_bytes())
}

fn load_share_clients_from_file(path: &Path) -> Vec<AcpShareClientDto> {
    let Ok(raw) = fs::read_to_string(path) else {
        return Vec::new();
    };
    let Ok(serde_json::Value::Object(map)) = serde_json::from_str(&raw) else {
        return Vec::new();
    };
    if map.get("format").and_then(serde_json::Value::as_str) != Some("brulion-acp-host") {
        return Vec::new();
    }
    let Some(devices) = map.get("devices").and_then(serde_json::Value::as_array) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in devices {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let id = obj
            .get("id")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("")
            .trim()
            .to_owned();
        if id.is_empty() {
            continue;
        }
        let name = obj
            .get("name")
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&id)
            .to_owned();
        let last_used = obj
            .get("lastUsed")
            .and_then(serde_json::Value::as_str)
            .or_else(|| obj.get("created").and_then(serde_json::Value::as_str))
            .unwrap_or("")
            .to_owned();
        let scopes = obj
            .get("scopes")
            .and_then(serde_json::Value::as_array)
            .map(|arr| {
                let raw_scopes: Vec<String> = arr
                    .iter()
                    .filter_map(serde_json::Value::as_str)
                    .map(str::to_owned)
                    .collect();
                normalize_share_scopes(&raw_scopes)
            })
            .unwrap_or_else(|| vec!["see".to_owned(), "steer".to_owned(), "start".to_owned()]);
        out.push(AcpShareClientDto {
            id,
            name,
            last_used,
            scopes,
        });
    }
    out
}

fn update_device_scopes_in_file(
    path: &Path,
    device_id: &str,
    scopes: &[String],
) -> Result<bool, String> {
    let mut map = load_or_init_acp_remote_json(path);
    let mut changed = false;
    if let Some(devices) = map
        .get_mut("devices")
        .and_then(serde_json::Value::as_array_mut)
    {
        for item in devices.iter_mut() {
            if let Some(obj) = item.as_object_mut()
                && obj.get("id").and_then(serde_json::Value::as_str) == Some(device_id)
            {
                obj.insert(
                    "scopes".to_owned(),
                    serde_json::Value::Array(
                        scopes
                            .iter()
                            .map(|s| serde_json::Value::String(s.clone()))
                            .collect(),
                    ),
                );
                changed = true;
            }
        }
    }
    if changed {
        let json = serde_json::to_string_pretty(&serde_json::Value::Object(map))
            .map_err(|e| format!("Cannot serialize acp-remote.json: {e}"))?;
        write_private_file_atomic(path, json.as_bytes())?;
    }
    Ok(changed)
}

fn remove_device_from_file(path: &Path, device_id: &str) -> Result<bool, String> {
    let mut map = load_or_init_acp_remote_json(path);
    let mut removed = false;
    if let Some(devices) = map
        .get_mut("devices")
        .and_then(serde_json::Value::as_array_mut)
    {
        let before = devices.len();
        devices.retain(|item| {
            item.as_object()
                .and_then(|o| o.get("id"))
                .and_then(serde_json::Value::as_str)
                != Some(device_id)
        });
        removed = devices.len() < before;
    }
    if removed {
        let json = serde_json::to_string_pretty(&serde_json::Value::Object(map))
            .map_err(|e| format!("Cannot serialize acp-remote.json: {e}"))?;
        write_private_file_atomic(path, json.as_bytes())?;
    }
    Ok(removed)
}

/// Normalizes client scopes to valid `brulion-cli acp grant` scopes (`see`, `steer`, `start`),
/// mapping legacy UI names (`notes` -> `see`, `code` -> `steer`, `agents` -> `start`).
fn normalize_share_scopes(scopes: &[String]) -> Vec<String> {
    let mut see = false;
    let mut steer = false;
    let mut start = false;
    for s in scopes {
        match s.trim().to_ascii_lowercase().as_str() {
            "see" | "notes" => see = true,
            "steer" | "code" => steer = true,
            "start" | "agents" => start = true,
            "all" => {
                see = true;
                steer = true;
                start = true;
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    if see {
        out.push("see".to_owned());
    }
    if steer {
        out.push("steer".to_owned());
    }
    if start {
        out.push("start".to_owned());
    }
    out
}

#[cfg(test)]
fn build_acp_share_serve_args(
    port: u16,
    state_file: &Path,
    vault_root: Option<&str>,
    use_tailscale: bool,
    trust_tailnet: bool,
    agents_file: &Path,
) -> Vec<String> {
    build_acp_share_serve_args_full(
        port,
        state_file,
        vault_root,
        agents_file,
        None,
        None,
        use_tailscale,
        trust_tailnet,
    )
}

#[allow(clippy::too_many_arguments)]
fn build_acp_share_serve_args_full(
    port: u16,
    state_file: &Path,
    vault_root: Option<&str>,
    agents_file: &Path,
    projects_file: Option<&Path>,
    lan_public_url: Option<&str>,
    use_tailscale: bool,
    trust_tailnet: bool,
) -> Vec<String> {
    let mut args = vec![
        "acp".to_owned(),
        "serve".to_owned(),
        "--port".to_owned(),
        port.to_string(),
        "--state-file".to_owned(),
        state_file.to_string_lossy().into_owned(),
        "--stop-on-eof".to_owned(),
    ];
    if let Some(root) = vault_root.map(str::trim).filter(|s| !s.is_empty()) {
        args.push("--vault".to_owned());
        args.push(root.to_owned());
    }
    args.push("--agents".to_owned());
    args.push(agents_file.to_string_lossy().into_owned());
    if let Some(pf) = projects_file {
        args.push("--projects".to_owned());
        args.push(pf.to_string_lossy().into_owned());
    }
    if use_tailscale {
        args.push("--tailscale".to_owned());
    } else if let Some(pub_url) = lan_public_url.map(str::trim).filter(|s| !s.is_empty()) {
        args.push("--listen".to_owned());
        args.push("0.0.0.0".to_owned());
        args.push("--public-url".to_owned());
        args.push(pub_url.to_owned());
        args.push("--allow-http".to_owned());
    }
    if !use_tailscale || !trust_tailnet {
        args.push("--no-tailnet-trust".to_owned());
    }
    args
}

/// Writes the current Code mode projects to `<app_data>/agent-share/projects.json` for
/// `brulion-cli acp serve --projects`. Returns `Some(path)` on success.
pub(crate) fn export_shared_projects_file<R: Runtime>(app: &AppHandle<R>) -> Option<PathBuf> {
    let acp = app.try_state::<AcpAgentsRuntime>()?;
    let projects = app
        .try_state::<crate::code_mode::CodeModeRuntime>()
        .map(|cm| cm.host_projects())
        .unwrap_or_default();
    let path = acp.share_projects_path();
    let bytes = brulion_acp::host_projects_json(&projects);
    if write_private_file_atomic(&path, &bytes).is_ok() {
        Some(path)
    } else {
        None
    }
}

fn generate_hex_token_256() -> String {
    let mut bytes = [0u8; 32];
    brulion_crypto::system_random(&mut bytes);
    let mut out = String::with_capacity(64);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

fn build_acp_share_grant_args(
    device_id: &str,
    scopes: &[String],
    state_file: &Path,
) -> Vec<String> {
    let mut args = vec![
        "acp".to_owned(),
        "grant".to_owned(),
        "--state-file".to_owned(),
        state_file.to_string_lossy().into_owned(),
        device_id.to_owned(),
    ];
    let scope_arg = if scopes.is_empty() {
        "none".to_owned()
    } else {
        scopes.join(",")
    };
    args.push(scope_arg);
    args
}

/// An agent as `brulion-cli acp serve --agents` reads it.
#[derive(Clone, PartialEq, Eq, Serialize)]
struct ShareAgent {
    id: String,
    name: String,
    command: String,
}

/// Without the command: a key may be among its arguments.
impl fmt::Debug for ShareAgent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ShareAgent")
            .field("id", &self.id)
            .field("name", &self.name)
            .finish_non_exhaustive()
    }
}

/// Every installed agent, built in or the user's own, with the command the app itself would run.
fn select_share_agents(discovered: &[AcpAgentInfoDto]) -> Vec<ShareAgent> {
    let mut selected: Vec<ShareAgent> = Vec::new();
    for agent in discovered.iter().filter(|a| a.installed) {
        // One id the server refuses would refuse the whole file.
        let valid = !agent.id.is_empty()
            && agent.id.len() <= 64
            && agent
                .id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
        if !valid || selected.iter().any(|a| a.id == agent.id) {
            log::warn!(
                "An agent with an unusable or repeated id is not shared: {:?}",
                agent.id
            );
            continue;
        }
        let program = agent.resolved_path.as_deref().unwrap_or(&agent.command);
        // The server starts agents in the notebook's folder, where a relative path is another.
        let program = if program.contains(['/', '\\']) {
            std::path::absolute(program).map_or_else(
                |_| program.to_owned(),
                |path| path.to_string_lossy().into_owned(),
            )
        } else {
            program.to_owned()
        };
        selected.push(ShareAgent {
            id: agent.id.clone(),
            name: agent.name.clone(),
            command: join_share_command(
                std::iter::once(program.as_str()).chain(agent.args.iter().map(String::as_str)),
            ),
        });
    }
    selected
}

/// Joins words into a command line that `split_command` of `brulion-cli acp serve` splits into
/// the same words: there whitespace separates, `"` quotes, and within quotes `""` and `\"` are a
/// quote. So backslashes stay outside of the quotes, where they are always themselves.
fn join_share_command<'a>(words: impl Iterator<Item = &'a str>) -> String {
    let mut out = String::new();
    for (i, word) in words.enumerate() {
        if i > 0 {
            out.push(' ');
        }
        if word.is_empty() {
            out.push_str("\"\"");
        }
        // Parts end after a run of backslashes, so two quoted ones never touch.
        let mut rest = word;
        while !rest.is_empty() {
            let text_end = rest.find('\\').unwrap_or(rest.len());
            let (text, tail) = rest.split_at(text_end);
            if text.contains(|c: char| c == '"' || c.is_whitespace()) {
                out.push('"');
                out.push_str(&text.replace('"', "\"\""));
                out.push('"');
            } else {
                out.push_str(text);
            }
            rest = tail.trim_start_matches('\\');
            out.push_str(&tail[..tail.len() - rest.len()]);
        }
    }
    out
}

/// Tells the running share of agents that were added, removed or installed since: the server
/// reads the file again by itself, and the notebook's offer names the same agents. Does nothing
/// while the app shares nothing.
fn refresh_shared_agents<R: Runtime>(app: &AppHandle<R>) {
    let Some(runtime) = app.try_state::<AcpAgentsRuntime>() else {
        return;
    };
    if !runtime.is_sharing() {
        return;
    }
    let _guard = runtime
        .share_agents_lock
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if !runtime.is_sharing() {
        return;
    }
    match runtime.write_shared_agents(false) {
        Ok((agents, true)) => {
            let status = build_share_status(app);
            if status.running
                && let Some(root) = runtime.shared_vault_root()
            {
                publish_share_host_offer_to_vault(&root, None, &status, &agents);
            }
        }
        Ok((_, false)) => {}
        // (Not why: that names a folder.)
        Err(_) => log::warn!("The list of the shared agents could not be written"),
    }
}

/// [`refresh_shared_agents`] on a thread of its own, for callers on the control loop: starting
/// the share holds the lock while it waits for that loop.
#[cfg_attr(
    not(any(
        all(unix, not(any(target_os = "android", target_os = "ios"))),
        test,
        feature = "e2e"
    )),
    allow(dead_code)
)]
pub(crate) fn refresh_shared_agents_later<R: Runtime>(app: &AppHandle<R>) {
    if !app
        .try_state::<AcpAgentsRuntime>()
        .is_some_and(|runtime| runtime.is_sharing())
    {
        return;
    }
    let app = app.clone();
    thread::spawn(move || refresh_shared_agents(&app));
}

fn detect_lan_ipv4() -> Option<String> {
    let sock = UdpSocket::bind("0.0.0.0:0").ok()?;
    sock.connect("1.1.1.1:80").ok()?;
    let addr = sock.local_addr().ok()?;
    let ip = addr.ip();
    if ip.is_ipv4() && !ip.is_loopback() && !ip.is_unspecified() {
        Some(ip.to_string())
    } else {
        None
    }
}

fn detect_local_host_url(port: u16) -> String {
    let host = detect_lan_ipv4()
        .or_else(|| {
            env::var("HOSTNAME")
                .or_else(|_| env::var("COMPUTERNAME"))
                .ok()
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty())
        })
        .unwrap_or_else(|| "127.0.0.1".to_owned());
    format!("http://{host}:{port}")
}

fn build_share_status<R: Runtime>(app: &AppHandle<R>) -> AcpShareStatusDto {
    build_share_status_explicit(app, false)
}

fn build_share_status_explicit<R: Runtime>(
    app: &AppHandle<R>,
    explicit_probe: bool,
) -> AcpShareStatusDto {
    build_share_status_with_explicit(
        app,
        is_host_tailscale_probe_disabled(),
        explicit_probe,
        probe_tailscale_status,
    )
}

#[cfg(test)]
fn build_share_status_with<R: Runtime, F>(
    app: &AppHandle<R>,
    env_disabled: bool,
    probe_ts: F,
) -> AcpShareStatusDto
where
    F: FnOnce() -> (Option<TailscaleStatus>, TailscaleStatusDto),
{
    build_share_status_with_explicit(app, env_disabled, false, probe_ts)
}

fn build_share_status_with_explicit<R: Runtime, F>(
    app: &AppHandle<R>,
    env_disabled: bool,
    explicit_probe: bool,
    probe_ts: F,
) -> AcpShareStatusDto
where
    F: FnOnce() -> (Option<TailscaleStatus>, TailscaleStatusDto),
{
    let runtime = app.state::<AcpAgentsRuntime>();
    let state_file = runtime.acp_remote_state_path();
    let cli_available = find_brulion_cli().is_some();
    let persisted_clients = load_share_clients_from_file(&state_file);
    let persisted_devices = runtime.load_persisted_state().acp_devices;
    let vault_root = read_active_vault_path(app);
    let notebook_offers = read_notebook_host_offers(vault_root.as_deref());

    let (
        running,
        port,
        use_tailscale,
        trust_tailnet,
        pairing_code,
        pairing_expires_at_ms,
        paired_clients,
        error,
    ) = {
        let mut host = runtime.share_host.lock().unwrap_or_else(|e| e.into_inner());
        host.paired_clients = persisted_clients;
        if let Some(child) = host.child.as_mut()
            && let Ok(Some(exit)) = child.try_wait()
        {
            let detail = host
                .child_stderr
                .take()
                .map(|mut stderr| stderr.detail_after_exit())
                .unwrap_or_default();
            host.running = false;
            host.child = None;
            host.own_token = None;
            if let Some(old_token) = host.share_grant_token.take()
                && let Some(ipc) = app.try_state::<crate::ipc_server::IpcRuntime>()
            {
                ipc.revoke_share_grant(&old_token);
            }
            if !exit.success() {
                host.error = Some(share_host_exit_error(
                    "brulion-cli acp serve exited",
                    exit,
                    &detail,
                ));
            }
        }

        let now_ms = current_utc_ms();
        if let Some(exp) = host.pairing_expires_at_ms
            && exp <= now_ms
        {
            host.pairing_code = None;
            host.pairing_expires_at_ms = None;
        }

        (
            host.running,
            host.port,
            host.use_tailscale,
            host.trust_tailnet,
            host.pairing_code.clone(),
            host.pairing_expires_at_ms,
            host.paired_clients.clone(),
            host.error.clone(),
        )
    };

    if explicit_probe && !env_disabled {
        runtime.set_tailscale_probe_opted_in(true);
    }

    let probe_ctx = TailscaleProbeContext {
        env_disabled,
        has_paired_devices: !persisted_devices.is_empty(),
        has_notebook_offers: !notebook_offers.is_empty(),
        has_share_activity: running || use_tailscale || !paired_clients.is_empty(),
        session_opted_in: runtime.is_tailscale_probe_opted_in(),
        explicit_request: explicit_probe,
    };
    let (_ts_raw, ts_dto) = probe_tailscale_status_with(probe_ctx, probe_ts);

    let lan_url = detect_local_host_url(port);
    let trimmed_dns = ts_dto.dns_name.trim();
    let tailscale_url = if !trimmed_dns.is_empty() {
        Some(format!(
            "http://{}:{}",
            trimmed_dns.trim_end_matches('.'),
            port
        ))
    } else {
        None
    };
    let effective_url = if use_tailscale {
        tailscale_url.clone().unwrap_or_else(|| lan_url.clone())
    } else {
        lan_url.clone()
    };

    let pairing_uri = pairing_code.as_ref().map(|code| {
        format!(
            "brulion://pair?url={}&code={code}",
            brulion_qt::percent_encoded(&effective_url)
        )
    });
    let pairing_qr_svg = pairing_uri.as_deref().and_then(qr_svg_for_uri);

    let state = if error.is_some() && !running {
        "error".to_owned()
    } else if running {
        "running".to_owned()
    } else {
        "stopped".to_owned()
    };

    AcpShareStatusDto {
        running,
        state,
        port,
        lan_url,
        tailscale_url,
        tailscale_available: ts_dto.running,
        use_tailscale,
        trust_tailnet,
        cli_available,
        pairing_code,
        pairing_uri,
        pairing_expires_at_ms,
        pairing_qr_svg,
        paired_clients,
        error,
    }
}

/// Builds `_meta` sent on `session/new` / `session/resume` / `session/load` for a paired remote
/// ACP host stream (`target_device_id`): attaches `CODE_META_KEY` (`"brulion/code"`) whenever a
/// Code or scratch project is set so the host runs in that project/worktree rather than its vault
/// root, and explicitly records `"brulion/notes"` so `notes_access` is respected on the host.
fn build_remote_session_meta(
    project: &str,
    working_dir: &str,
    branch: &str,
    notes_access: bool,
) -> QtObject {
    const NOTES_META_KEY: &str = "brulion/notes";
    let mut meta = QtObject::new();
    meta.insert(NOTES_META_KEY, QtValue::Bool(notes_access));

    let trimmed_proj = project.trim();
    let is_notes_label = trimmed_proj.is_empty()
        || trimmed_proj.eq_ignore_ascii_case("notes")
        || trimmed_proj.eq_ignore_ascii_case("notatki")
        || trimmed_proj.eq_ignore_ascii_case("notizen");
    if !is_notes_label {
        let code_session = if trimmed_proj.eq_ignore_ascii_case(SCRATCH_PROJECT) {
            let thread_name = Path::new(working_dir.trim())
                .file_name()
                .and_then(|n| n.to_str())
                .map(str::trim)
                .filter(|s| is_project_id(s))
                .unwrap_or("scratch")
                .to_owned();
            CodeSession {
                project: SCRATCH_PROJECT.to_owned(),
                worktree: String::new(),
                branch: String::new(),
                thread: thread_name,
            }
        } else {
            let proj_id = if is_project_id(trimmed_proj) {
                trimmed_proj.to_owned()
            } else {
                project_slug(trimmed_proj)
            };
            let wt = working_dir.trim();
            let is_abs = wt.starts_with('/')
                || (wt.len() >= 3
                    && wt.as_bytes()[0].is_ascii_alphabetic()
                    && wt.as_bytes()[1] == b':');
            CodeSession {
                project: proj_id,
                worktree: if is_abs { wt.to_owned() } else { String::new() },
                branch: branch.trim().to_owned(),
                thread: String::new(),
            }
        };
        if !code_session.project.is_empty() {
            meta.insert(CODE_META_KEY, code_session.to_json());
        }
    }
    meta
}

/// Writes `.brulion/config.json` atomically via a `.brulion-tmp-*` sibling file, skipping the
/// write completely when the parsed JSON object or serialized bytes did not change (preventing
/// spurious filesystem-watcher full reloads).
fn write_vault_config_atomic_if_changed(
    cfg_path: &Path,
    original_obj: &QtObject,
    existing_raw: &[u8],
    updated_obj: &QtObject,
) {
    if updated_obj == original_obj {
        return;
    }
    let out = brulion_qtjson::to_json(
        &QtValue::Object(updated_obj.clone()),
        brulion_qtjson::JsonFormat::Indented,
    );
    if out.as_bytes() == existing_raw {
        return;
    }
    let Some(parent) = cfg_path.parent() else {
        return;
    };
    let tmp_name = format!(
        ".brulion-tmp-config-{}-{}.json",
        std::process::id(),
        next_id("cfg")
    );
    let tmp_path = parent.join(tmp_name);
    let write_ok = fs::File::create(&tmp_path)
        .and_then(|mut file| {
            file.write_all(out.as_bytes())?;
            file.sync_all()
        })
        .is_ok();
    if write_ok {
        if fs::rename(&tmp_path, cfg_path).is_err() {
            let _ = fs::remove_file(&tmp_path);
        }
    } else {
        let _ = fs::remove_file(&tmp_path);
    }
}

fn remove_share_host_offer_from_vault(vault_root: &str, prev_status: &AcpShareStatusDto) {
    let cfg_path = Path::new(vault_root).join(".brulion").join("config.json");
    if let Ok(raw) = fs::read(&cfg_path)
        && let Ok(QtValue::Object(obj)) = parse_qtjson(&raw)
    {
        let mut updated = hostoffer::without_host_offer(&obj, &prev_status.lan_url);
        if let Some(ref ts_url) = prev_status.tailscale_url {
            updated = hostoffer::without_host_offer(&updated, ts_url);
        }
        write_vault_config_atomic_if_changed(&cfg_path, &obj, &raw, &updated);
    }
}

fn publish_share_host_offer_to_vault(
    vault_root: &str,
    prev_status: Option<&AcpShareStatusDto>,
    status: &AcpShareStatusDto,
    share_agents: &[ShareAgent],
) {
    let offer_url = if status.use_tailscale {
        status
            .tailscale_url
            .clone()
            .unwrap_or_else(|| status.lan_url.clone())
    } else {
        status.lan_url.clone()
    };
    let cfg_path = Path::new(vault_root).join(".brulion").join("config.json");
    if let Ok(raw) = fs::read(&cfg_path)
        && let Ok(QtValue::Object(obj)) = parse_qtjson(&raw)
    {
        let mut base = obj.clone();
        if let Some(prev) = prev_status {
            base = hostoffer::without_host_offer(&base, &prev.lan_url);
            if let Some(ref ts_url) = prev.tailscale_url {
                base = hostoffer::without_host_offer(&base, ts_url);
            }
        }
        let offered_agents: Vec<remote::RemoteAgent> = share_agents
            .iter()
            .map(|agent| remote::RemoteAgent {
                id: agent.id.clone(),
                name: agent.name.clone(),
                command: String::new(),
            })
            .collect();
        let offer = hostoffer::HostOffer {
            url: offer_url,
            host: env::var("HOSTNAME")
                .or_else(|_| env::var("COMPUTERNAME"))
                .unwrap_or_else(|_| "Brulion Host".to_owned()),
            agents: offered_agents,
        };
        let updated = hostoffer::with_host_offer(&base, &offer);
        write_vault_config_atomic_if_changed(&cfg_path, &obj, &raw, &updated);
    }
}

/// 12. Returns current GUI Host Sharing (`acpShare`) server status, Tailscale/LAN URLs, active
/// pairing code/QR, and paired client scopes.
///
/// On fresh unenabled profiles `tailscaled` is not probed automatically unless `probe_tailscale`
/// is explicitly `Some(true)` (and probing is not blocked by process environment).
#[tauri::command]
pub async fn acp_share_status<R: Runtime>(
    app: AppHandle<R>,
    probe_tailscale: Option<bool>,
) -> Result<AcpShareStatusDto, String> {
    let explicit_probe = probe_tailscale.unwrap_or(false);
    tauri::async_runtime::spawn_blocking(move || build_share_status_explicit(&app, explicit_probe))
        .await
        .map_err(|e| format!("ACP share status task failed: {e}"))
}

/// 12b. Persists GUI Host Sharing (`acpShare`) preferences (`port`, `useTailscale`,
/// `trustTailnet`) without starting or stopping the server, returning the refreshed status.
#[tauri::command]
pub async fn acp_share_configure<R: Runtime>(
    app: AppHandle<R>,
    port: Option<u16>,
    use_tailscale: Option<bool>,
    trust_tailnet: Option<bool>,
) -> Result<AcpShareStatusDto, String> {
    let app_for_work = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let runtime = app_for_work.state::<AcpAgentsRuntime>();
        let next_config = {
            let mut host = runtime.share_host.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(p) = port {
                host.port = p.clamp(1024, 65535);
            }
            if let Some(ts) = use_tailscale {
                host.use_tailscale = ts;
            }
            if let Some(trust) = trust_tailnet {
                host.trust_tailnet = trust;
            }
            PersistedAcpShareConfig {
                port: host.port,
                use_tailscale: host.use_tailscale,
                trust_tailnet: host.trust_tailnet,
            }
        };
        if next_config.use_tailscale && !is_host_tailscale_probe_disabled() {
            runtime.set_tailscale_probe_opted_in(true);
        }
        runtime.save_share_config(next_config)?;
        Ok::<_, String>(build_share_status(&app_for_work))
    })
    .await
    .map_err(|e| format!("ACP share configure task failed: {e}"))?
}

/// 13. Starts sharing this computer's ACP agents (`brulion-cli acp serve` + vault host-offer
/// publication). Fails cleanly instead of faking a running state when `brulion-cli` is missing or
/// exits immediately.
#[tauri::command]
pub async fn acp_share_start<R: Runtime>(
    app: AppHandle<R>,
    port: Option<u16>,
    use_tailscale: Option<bool>,
    trust_tailnet: Option<bool>,
) -> Result<AcpShareStatusDto, String> {
    let app_for_work = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let runtime = app_for_work.state::<AcpAgentsRuntime>();
        let state_file = runtime.acp_remote_state_path();
        let cli_path = find_brulion_cli();
        let _guard = runtime
            .share_agents_lock
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let (share_agents, agents_error) = match runtime.write_shared_agents(true) {
            Ok((agents, _)) => (agents, None),
            Err(why) => (Vec::new(), Some(why)),
        };

        let prev_status = {
            // (Of one that ended by itself the offer is still in its notebook.)
            let is_offered = {
                let host = runtime.share_host.lock().unwrap_or_else(|e| e.into_inner());
                host.running || host.vault_root.is_some()
            };
            if is_offered {
                Some(build_share_status(&app_for_work))
            } else {
                None
            }
        };

        let prev_root = runtime.shared_vault_root();
        // (Started again, for another port say, it goes on with the notebook it serves.)
        let vault_root = prev_root
            .clone()
            .filter(|_| prev_status.as_ref().is_some_and(|prev| prev.running))
            .or_else(|| read_active_vault_path(&app_for_work));

        let projects_file = export_shared_projects_file(&app_for_work);
        let share_grant = app_for_work
            .try_state::<crate::ipc_server::IpcRuntime>()
            .and_then(|ipc| ipc.issue_share_grant("acp-serve"));

        let (started_ok, saved_config) = {
            let mut host = runtime.share_host.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(p) = port {
                host.port = p.clamp(1024, 65535);
            }
            if let Some(ts) = use_tailscale {
                host.use_tailscale = ts;
            }
            if let Some(trust) = trust_tailnet {
                host.trust_tailnet = trust;
            }
            let next_config = PersistedAcpShareConfig {
                port: host.port,
                use_tailscale: host.use_tailscale,
                trust_tailnet: host.trust_tailnet,
            };
            let agents_error = agents_error
                .or_else(|| host.is_over.then(|| "Brulion is closing".to_owned()));
            host.error = None;
            host.running = false;
            host.own_token = None;
            host.projects_file = projects_file.clone();

            if let Some(old_token) = host.share_grant_token.take()
                && let Some(ipc) = app_for_work.try_state::<crate::ipc_server::IpcRuntime>()
            {
                ipc.revoke_share_grant(&old_token);
            }

            host.end_child();

            let ok = if let Some(why) = agents_error {
                host.error = Some(why);
                if let Some((_, ref grant_token)) = share_grant
                    && let Some(ipc) = app_for_work.try_state::<crate::ipc_server::IpcRuntime>()
                {
                    ipc.revoke_share_grant(grant_token);
                }
                false
            } else if let Some(cli) = cli_path {
                if share_agents.is_empty() && share_grant.is_none() {
                    host.error = Some(
                        "No installed ACP coding agent found and desktop share bridge is unavailable"
                            .to_owned(),
                    );
                    false
                } else {
                    let lan_url = detect_local_host_url(host.port);
                    let serve_args = build_acp_share_serve_args_full(
                        host.port,
                        &state_file,
                        vault_root.as_deref(),
                        &runtime.share_agents_path(),
                        projects_file.as_deref(),
                        Some(&lan_url),
                        host.use_tailscale,
                        host.trust_tailnet,
                    );
                    let own_token = generate_hex_token_256();
                    let mut cmd = Command::new(&cli);
                    cmd.args(&serve_args)
                        .env(brulion_acp::OWN_APP_TOKEN_VARIABLE, &own_token)
                        .stdin(Stdio::piped())
                        .stdout(Stdio::null())
                        .stderr(Stdio::piped());
                    // The app's share grant: a Unix socket's path, or on Windows its loopback
                    // port (`tcp://127.0.0.1:<port>`), with the grant's token.
                    if let Some((ref app_address, ref grant_token)) = share_grant {
                        cmd.env(brulion_ipc::client::SOCKET_VARIABLE, app_address)
                            .env(brulion_ipc::client::SHARE_TOKEN_VARIABLE, grant_token);
                    }
                    match cmd.spawn() {
                        Ok(mut child) => {
                            // Drain stderr from the start: a share host that fills the pipe
                            // would otherwise block for ever in `write(2)`.
                            let mut child_stderr = ShareHostStderr::start(&mut child);
                            // Briefly verify the child did not fail immediately (bad flag/port/etc.).
                            thread::sleep(Duration::from_millis(120));
                            match child.try_wait() {
                                Ok(Some(exit)) => {
                                    host.error = Some(share_host_exit_error(
                                        "brulion-cli acp serve exited immediately",
                                        exit,
                                        &child_stderr.detail_after_exit(),
                                    ));
                                    host.running = false;
                                    if let Some((_, ref grant_token)) = share_grant
                                        && let Some(ipc) =
                                            app_for_work.try_state::<crate::ipc_server::IpcRuntime>()
                                    {
                                        ipc.revoke_share_grant(grant_token);
                                    }
                                    false
                                }
                                Ok(None) => {
                                    host.child = Some(child);
                                    host.child_stderr = Some(child_stderr);
                                    host.running = true;
                                    host.own_token = Some(own_token);
                                    host.share_grant_token =
                                        share_grant.as_ref().map(|(_, tok)| tok.clone());
                                    true
                                }
                                Err(e) => {
                                    let _ = child.kill();
                                    let _ = child.wait();
                                    host.error = Some(format!(
                                        "Failed checking brulion-cli acp serve process: {e}"
                                    ));
                                    host.running = false;
                                    if let Some((_, ref grant_token)) = share_grant
                                        && let Some(ipc) =
                                            app_for_work.try_state::<crate::ipc_server::IpcRuntime>()
                                    {
                                        ipc.revoke_share_grant(grant_token);
                                    }
                                    false
                                }
                            }
                        }
                        Err(e) => {
                            host.running = false;
                            host.error = Some(format!("Cannot spawn brulion-cli acp serve: {e}"));
                            if let Some((_, ref grant_token)) = share_grant
                                && let Some(ipc) =
                                    app_for_work.try_state::<crate::ipc_server::IpcRuntime>()
                            {
                                ipc.revoke_share_grant(grant_token);
                            }
                            false
                        }
                    }
                }
            } else {
                host.running = false;
                host.error = Some(
                    "brulion-cli binary was not found on PATH or next to the application".to_owned(),
                );
                if let Some((_, ref grant_token)) = share_grant
                    && let Some(ipc) = app_for_work.try_state::<crate::ipc_server::IpcRuntime>()
                {
                    ipc.revoke_share_grant(grant_token);
                }
                false
            };
            host.vault_root = vault_root.clone().filter(|_| ok);
            (ok, next_config)
        };

        if !started_ok {
            let _ = fs::remove_file(runtime.share_agents_path());
        }
        let _ = runtime.save_share_config(saved_config.clone());

        // Publish/update host offer inside `<vault>/.brulion/config.json` only when actually running.
        if (started_ok || saved_config.use_tailscale) && !is_host_tailscale_probe_disabled() {
            runtime.set_tailscale_probe_opted_in(true);
        }
        let served = vault_root.as_ref().filter(|_| started_ok);
        if let (Some(prev), Some(root)) = (&prev_status, &prev_root)
            && served != Some(root)
        {
            remove_share_host_offer_from_vault(root, prev);
        }
        if let Some(root) = served {
            let status = build_share_status(&app_for_work);
            publish_share_host_offer_to_vault(root, prev_status.as_ref(), &status, &share_agents);
        }

        build_share_status(&app_for_work)
    })
    .await
    .map_err(|e| format!("ACP share start task failed: {e}"))
}

/// 14. Stops GUI Host Sharing (`acpShare`) and removes this host's offer from the vault.
#[tauri::command]
pub async fn acp_share_stop<R: Runtime>(app: AppHandle<R>) -> Result<AcpShareStatusDto, String> {
    let app_for_work = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let runtime = app_for_work.state::<AcpAgentsRuntime>();
        let _guard = runtime
            .share_agents_lock
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let prev_status = build_share_status(&app_for_work);
        let served = {
            let mut host = runtime.share_host.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(old_token) = host.share_grant_token.take()
                && let Some(ipc) = app_for_work.try_state::<crate::ipc_server::IpcRuntime>()
            {
                ipc.revoke_share_grant(&old_token);
            }
            host.end_child();
            host.running = false;
            host.own_token = None;
            host.pairing_code = None;
            host.pairing_expires_at_ms = None;
            host.error = None;
            host.vault_root.take()
        };
        let _ = fs::remove_file(runtime.share_agents_path());
        // (Not started by this run of the app: an offer may be left from the one before.)
        if let Some(root) = served.or_else(|| read_active_vault_path(&app_for_work)) {
            remove_share_host_offer_from_vault(&root, &prev_status);
        }
        build_share_status(&app_for_work)
    })
    .await
    .map_err(|e| format!("ACP share stop task failed: {e}"))
}

/// 15. Generates a cryptographically random 10-minute one-time pairing code (`ABCD-EFGH`),
/// persists its SHA-256 hash into `acp-remote.json` so `acp serve` accepts it, and returns the
/// `brulion://pair` URI and QR SVG.
#[tauri::command]
pub async fn acp_share_create_pairing_code<R: Runtime>(
    app: AppHandle<R>,
) -> Result<AcpShareStatusDto, String> {
    let app_for_work = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let runtime = app_for_work.state::<AcpAgentsRuntime>();
        let state_file = runtime.acp_remote_state_path();
        let code = generate_pairing_code_8();
        let expires_at_ms = current_utc_ms() + 10 * 60 * 1000;
        persist_pairing_code_to_file(&state_file, &code, expires_at_ms)?;
        {
            let mut host = runtime.share_host.lock().unwrap_or_else(|e| e.into_inner());
            host.pairing_code = Some(code);
            host.pairing_expires_at_ms = Some(expires_at_ms);
        }
        Ok::<_, String>(build_share_status(&app_for_work))
    })
    .await
    .map_err(|e| format!("ACP share pairing code task failed: {e}"))?
}

/// 16. Revokes a paired client device from GUI Host Sharing.
#[tauri::command]
pub async fn acp_share_revoke_device<R: Runtime>(
    app: AppHandle<R>,
    device_id: String,
) -> Result<AcpShareStatusDto, String> {
    let app_for_work = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let trimmed = device_id.trim();
        let runtime = app_for_work.state::<AcpAgentsRuntime>();
        let state_file = runtime.acp_remote_state_path();
        if !trimmed.is_empty() {
            let cli_ok = if let Some(cli) = find_brulion_cli() {
                Command::new(cli)
                    .args([
                        "acp",
                        "revoke",
                        "--state-file",
                        &state_file.to_string_lossy(),
                        trimmed,
                    ])
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status()
                    .is_ok_and(|s| s.success())
            } else {
                false
            };
            if !cli_ok {
                let _ = remove_device_from_file(&state_file, trimmed);
            }
        }
        {
            let mut host = runtime.share_host.lock().unwrap_or_else(|e| e.into_inner());
            host.paired_clients.retain(|c| c.id != trimmed);
        }
        build_share_status(&app_for_work)
    })
    .await
    .map_err(|e| format!("ACP share revoke task failed: {e}"))
}

/// 17. Updates allowed scopes (`see`, `steer`, `start`, also mapping legacy UI names `notes`,
/// `code`, `agents`) for a paired client device.
#[tauri::command]
pub async fn acp_share_update_scopes<R: Runtime>(
    app: AppHandle<R>,
    device_id: String,
    scopes: Vec<String>,
) -> Result<AcpShareStatusDto, String> {
    let app_for_work = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let trimmed = device_id.trim();
        let clean_scopes = normalize_share_scopes(&scopes);
        let runtime = app_for_work.state::<AcpAgentsRuntime>();
        let state_file = runtime.acp_remote_state_path();
        if !trimmed.is_empty() {
            let cli_ok = if let Some(cli) = find_brulion_cli() {
                let grant_args = build_acp_share_grant_args(trimmed, &clean_scopes, &state_file);
                Command::new(cli)
                    .args(&grant_args)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status()
                    .is_ok_and(|s| s.success())
            } else {
                false
            };
            if !cli_ok {
                let _ = update_device_scopes_in_file(&state_file, trimmed, &clean_scopes);
            }
        }
        {
            let mut host = runtime.share_host.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(client) = host.paired_clients.iter_mut().find(|c| c.id == trimmed) {
                client.scopes = clean_scopes;
            }
        }
        build_share_status(&app_for_work)
    })
    .await
    .map_err(|e| format!("ACP share update scopes task failed: {e}"))
}

// ---------------------------------------------------------------------------
// Unit tests
// ---------------------------------------------------------------------------

/// The longest stderr line (in bytes, before decoding) handed on; the rest of a longer line is
/// read and dropped.
const STDERR_LINE_CAP: usize = 64 * 1024;

/// Reads an agent's stderr to EOF, handing each line to `on_line` without its `\n` / `\r\n`.
///
/// Never stops early, whatever the agent writes: bytes that are not UTF-8 are decoded lossily
/// (U+FFFD), a line longer than [`STDERR_LINE_CAP`] is cut there, and once `on_line` returns
/// `false` (its receiver is gone) further lines are read and dropped. A reader that stops early
/// leaves the pipe full, and the agent then blocks for ever in `write(2)`.
fn drain_stderr_lines<R: Read, F: FnMut(String) -> bool>(reader: R, mut on_line: F) {
    let mut reader = BufReader::new(reader);
    let mut line: Vec<u8> = Vec::new();
    let mut wanted = true;
    let mut cut = false;
    loop {
        let (used, ended) = {
            let buf = match reader.fill_buf() {
                Ok(buf) => buf,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(_) => break,
            };
            if buf.is_empty() {
                break;
            }
            let (chunk, used, ended) = match buf.iter().position(|&b| b == b'\n') {
                Some(i) => (&buf[..i], i + 1, true),
                None => (buf, buf.len(), false),
            };
            if wanted {
                let room = STDERR_LINE_CAP.saturating_sub(line.len());
                cut |= chunk.len() > room;
                line.extend_from_slice(&chunk[..chunk.len().min(room)]);
            }
            (used, ended)
        };
        reader.consume(used);
        if ended {
            if wanted {
                // The `\r` of a cut line was dropped with its tail; a kept one is its own.
                if !cut && line.last() == Some(&b'\r') {
                    line.pop();
                }
                wanted = on_line(String::from_utf8_lossy(&line).into_owned());
            }
            line.clear();
            cut = false;
        }
    }
    if wanted && !line.is_empty() {
        on_line(String::from_utf8_lossy(&line).into_owned());
    }
}

/// How many of the share host's last stderr lines are kept for an error message.
const SHARE_STDERR_TAIL_LINES: usize = 16;

/// The longest share host stderr line kept in the tail (in bytes; cut at a char boundary).
const SHARE_STDERR_TAIL_LINE_BYTES: usize = 1024;

/// How long an exit's error message waits for the drainer to read the pipe to its end.
const SHARE_STDERR_SETTLE: Duration = Duration::from_millis(500);

/// The most characters of the share host's stderr shown in an error message (its end).
const SHARE_STDERR_DETAIL_CHARS: usize = 240;

/// The `brulion-cli acp serve` share host's stderr, drained for as long as the process runs.
///
/// A thread reads the pipe to EOF with [`drain_stderr_lines`] from the moment the process starts,
/// so the share host never blocks in `write(2)` on a full pipe, and keeps only its last
/// [`SHARE_STDERR_TAIL_LINES`] lines (each at most [`SHARE_STDERR_TAIL_LINE_BYTES`]) for the error
/// message of an unexpected exit. Dropping it detaches the thread, which ends at EOF once the
/// process (and anything that inherited the pipe) is gone.
struct ShareHostStderr {
    tail: Arc<Mutex<VecDeque<String>>>,
    drainer: Option<thread::JoinHandle<()>>,
}

impl ShareHostStderr {
    /// Starts draining `child`'s piped stderr (none when it is not piped).
    fn start(child: &mut Child) -> Self {
        let tail = Arc::new(Mutex::new(VecDeque::new()));
        let drainer = child.stderr.take().and_then(|pipe| {
            let tail = Arc::clone(&tail);
            thread::Builder::new()
                .name("acp-share-stderr".to_owned())
                .spawn(move || {
                    drain_stderr_lines(pipe, |line| {
                        push_share_stderr_line(&tail, line);
                        true
                    })
                })
                .ok()
        });
        Self { tail, drainer }
    }

    /// The tail's lines as they are now.
    fn lines(&self) -> Vec<String> {
        self.tail
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .cloned()
            .collect()
    }

    /// The stderr detail for an exited share host: waits (at most [`SHARE_STDERR_SETTLE`]) for
    /// the drainer to reach EOF so the last lines are not lost to a race, then returns the end of
    /// the tail's non-empty lines, at most [`SHARE_STDERR_DETAIL_CHARS`] characters.
    fn detail_after_exit(&mut self) -> String {
        if let Some(drainer) = self.drainer.take() {
            let deadline = Instant::now() + SHARE_STDERR_SETTLE;
            while !drainer.is_finished() && Instant::now() < deadline {
                thread::sleep(Duration::from_millis(5));
            }
            if drainer.is_finished() {
                let _ = drainer.join();
            }
        }
        let lines = self.lines();
        let text = lines
            .iter()
            .map(|line| line.trim())
            .filter(|line| !line.is_empty())
            .collect::<Vec<_>>()
            .join("\n");
        tail_chars(&text, SHARE_STDERR_DETAIL_CHARS)
    }
}

fn push_share_stderr_line(tail: &Mutex<VecDeque<String>>, mut line: String) {
    if line.len() > SHARE_STDERR_TAIL_LINE_BYTES {
        let mut end = SHARE_STDERR_TAIL_LINE_BYTES;
        while !line.is_char_boundary(end) {
            end -= 1;
        }
        line.truncate(end);
        line.push('…');
    }
    let mut tail = tail.lock().unwrap_or_else(|e| e.into_inner());
    if tail.len() == SHARE_STDERR_TAIL_LINES {
        tail.pop_front();
    }
    tail.push_back(line);
}

/// The last `max_chars` characters of `text`, with a leading `…` when some were dropped.
fn tail_chars(text: &str, max_chars: usize) -> String {
    let count = text.chars().count();
    if count <= max_chars {
        return text.to_owned();
    }
    let kept: String = text.chars().skip(count - max_chars).collect();
    format!("…{kept}")
}

/// The share host's error message for an exit: `what ({exit})`, with its stderr's end if any.
fn share_host_exit_error(what: &str, exit: std::process::ExitStatus, detail: &str) -> String {
    if detail.is_empty() {
        format!("{what} ({exit})")
    } else {
        format!("{what} ({exit}): {detail}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use brulion_tailscale::parse_status;

    fn drained_lines(input: &[u8]) -> Vec<String> {
        let mut lines = Vec::new();
        drain_stderr_lines(input, |line| {
            lines.push(line);
            true
        });
        lines
    }

    /// Starts `sh -c script` the way the share host is started (stderr piped) and drains it.
    #[cfg(unix)]
    fn spawn_share_like(script: &str) -> (Child, ShareHostStderr) {
        let mut child = Command::new("sh")
            .arg("-c")
            .arg(script)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn sh");
        let stderr = ShareHostStderr::start(&mut child);
        (child, stderr)
    }

    /// Waits for `child` to exit; kills it and fails when it is still running at `timeout`
    /// (a share host blocked in `write(2)` on a full stderr pipe never exits).
    #[cfg(unix)]
    fn wait_exit(child: &mut Child, timeout: Duration) -> std::process::ExitStatus {
        let deadline = Instant::now() + timeout;
        loop {
            if let Some(exit) = child.try_wait().expect("try_wait") {
                return exit;
            }
            if Instant::now() >= deadline {
                let _ = child.kill();
                let _ = child.wait();
                panic!("the child was still running after {timeout:?}: blocked writing stderr?");
            }
            thread::sleep(Duration::from_millis(10));
        }
    }

    /// 256 KiB of stderr lines, invalid UTF-8, then the Polish diagnostic as the last line.
    #[cfg(unix)]
    const SHARE_BIG_STDERR_SCRIPT: &str = "yes 'acp serve: verbose log line, padding padding padding' \
         | head -c 262144 >&2; printf '\\377\\376 broken bytes\\n' >&2; \
         printf 'Zażółć gęślą jaźń — błąd serwera\\n' >&2";

    #[cfg(unix)]
    #[test]
    fn share_host_stderr_over_64k_does_not_block_and_keeps_polish_diagnostic() {
        let (mut child, mut stderr) =
            spawn_share_like(&format!("{SHARE_BIG_STDERR_SCRIPT}; exit 3"));
        let exit = wait_exit(&mut child, Duration::from_secs(10));
        assert_eq!(exit.code(), Some(3));
        let detail = stderr.detail_after_exit();
        assert!(
            detail.ends_with("Zażółć gęślą jaźń — błąd serwera"),
            "detail: {detail:?}"
        );
        assert!(
            detail.contains("\u{fffd}\u{fffd} broken bytes"),
            "detail: {detail:?}"
        );
        assert!(detail.chars().count() <= SHARE_STDERR_DETAIL_CHARS + 1);
        let message = share_host_exit_error("brulion-cli acp serve exited", exit, &detail);
        assert!(message.starts_with("brulion-cli acp serve exited ("));
        assert!(message.ends_with("Zażółć gęślą jaźń — błąd serwera"));
    }

    #[cfg(unix)]
    #[test]
    fn share_host_stderr_keeps_draining_a_running_host_with_bounded_tail() {
        let (mut child, stderr) = spawn_share_like(&format!(
            "{SHARE_BIG_STDERR_SCRIPT}; echo 'still serving' >&2; exec sleep 30"
        ));
        let deadline = Instant::now() + Duration::from_secs(10);
        let lines = loop {
            let lines = stderr.lines();
            if lines.last().is_some_and(|l| l == "still serving") {
                break lines;
            }
            if Instant::now() >= deadline {
                let _ = child.kill();
                let _ = child.wait();
                panic!("the running host's stderr was not drained: {lines:?}");
            }
            thread::sleep(Duration::from_millis(10));
        };
        assert!(
            child.try_wait().expect("try_wait").is_none(),
            "host should still run"
        );
        assert!(lines.len() <= SHARE_STDERR_TAIL_LINES);
        assert!(
            lines
                .iter()
                .all(|l| l.len() <= SHARE_STDERR_TAIL_LINE_BYTES + '…'.len_utf8())
        );
        assert!(
            lines
                .iter()
                .any(|l| l == "Zażółć gęślą jaźń — błąd serwera")
        );
        let _ = child.kill();
        let _ = child.wait();
        drop(stderr);
    }

    #[cfg(unix)]
    #[test]
    fn share_host_stderr_invalid_utf8_keeps_polish_diagnostic() {
        let (mut child, mut stderr) = spawn_share_like(
            "printf '\\377\\376 x\\n' >&2; printf 'Zażółć gęślą jaźń — błąd serwera\\n' >&2; exit 1",
        );
        let exit = wait_exit(&mut child, Duration::from_secs(10));
        assert_eq!(exit.code(), Some(1));
        assert_eq!(
            stderr.detail_after_exit(),
            "\u{fffd}\u{fffd} x\nZażółć gęślą jaźń — błąd serwera"
        );
    }

    #[cfg(unix)]
    #[test]
    fn share_host_stderr_empty_gives_no_detail() {
        let (mut child, mut stderr) = spawn_share_like("exit 1");
        let exit = wait_exit(&mut child, Duration::from_secs(10));
        assert_eq!(stderr.detail_after_exit(), "");
        assert_eq!(
            share_host_exit_error("brulion-cli acp serve exited immediately", exit, ""),
            format!("brulion-cli acp serve exited immediately ({exit})")
        );
    }

    #[cfg(unix)]
    #[test]
    fn share_host_stderr_huge_line_without_newline_does_not_block() {
        let (mut child, mut stderr) =
            spawn_share_like("head -c 300000 /dev/zero | tr '\\000' a >&2; exit 2");
        let exit = wait_exit(&mut child, Duration::from_secs(10));
        assert_eq!(exit.code(), Some(2));
        let detail = stderr.detail_after_exit();
        assert_eq!(detail.chars().count(), SHARE_STDERR_DETAIL_CHARS + 1);
        assert!(
            detail.starts_with('…') && detail.ends_with("aaa…"),
            "{detail:?}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn share_host_stderr_immediate_exit_reports_its_diagnostic_line() {
        let (mut child, mut stderr) = spawn_share_like("echo 'błąd: port 8790 zajęty' >&2; exit 1");
        let exit = wait_exit(&mut child, Duration::from_secs(10));
        let message = share_host_exit_error(
            "brulion-cli acp serve exited immediately",
            exit,
            &stderr.detail_after_exit(),
        );
        assert_eq!(
            message,
            format!("brulion-cli acp serve exited immediately ({exit}): błąd: port 8790 zajęty")
        );
    }

    #[test]
    fn share_host_stderr_tail_keeps_last_lines_and_cuts_at_char_boundary() {
        let tail = Mutex::new(VecDeque::new());
        for i in 0..(SHARE_STDERR_TAIL_LINES + 5) {
            push_share_stderr_line(&tail, format!("linia {i}"));
        }
        let mut long = "x".to_owned();
        long.push_str(&"ż".repeat(SHARE_STDERR_TAIL_LINE_BYTES));
        push_share_stderr_line(&tail, long);
        let tail = tail.into_inner().unwrap();
        assert_eq!(tail.len(), SHARE_STDERR_TAIL_LINES);
        assert_eq!(tail[0], "linia 6");
        let last = tail.back().unwrap();
        assert!(last.ends_with('…'));
        assert!(last.len() <= SHARE_STDERR_TAIL_LINE_BYTES + '…'.len_utf8());
        assert_eq!(tail_chars("zażółć", 3), "…ółć");
        assert_eq!(tail_chars("zażółć", 6), "zażółć");
    }

    #[test]
    fn drain_stderr_lines_keeps_reading_after_invalid_utf8() {
        let mut input = b"ok\n\xff\xfe bad\nafter\n".to_vec();
        input.extend_from_slice(b"za\xc5\xbc\xc3\xb3\xc5\x82\xc4\x87\r\n");
        assert_eq!(
            drained_lines(&input),
            vec!["ok", "\u{fffd}\u{fffd} bad", "after", "zażółć"]
        );
    }

    #[test]
    fn drain_stderr_lines_strips_crlf_and_keeps_unterminated_tail() {
        assert_eq!(
            drained_lines(b"a\r\n\x80b\r\ntail"),
            vec!["a", "\u{fffd}b", "tail"]
        );
    }

    #[test]
    fn drain_stderr_lines_mixes_polish_utf8_and_cp1250_bytes() {
        let mut input = "zażółć gęślą jaźń ąćęłńóśźż\n".as_bytes().to_vec();
        input.extend_from_slice(b"\xb1\xe6\xea\xb3\xf1\xf3\x9c\x9f\xbf\n");
        input.extend_from_slice("ĄĆĘŁŃÓŚŹŻ\n".as_bytes());
        let lines = drained_lines(&input);
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0], "zażółć gęślą jaźń ąćęłńóśźż");
        // Lossy decoding: the stray bytes become U+FFFD (`\xf3\x9c\x9f\xbf` happens to be one
        // valid four-byte sequence), and the line around them survives.
        let cp1250 = b"\xb1\xe6\xea\xb3\xf1\xf3\x9c\x9f\xbf";
        assert_eq!(lines[1], String::from_utf8_lossy(cp1250));
        assert!(lines[1].starts_with('\u{fffd}') && lines[1].contains('\u{dc7ff}'));
        assert_eq!(lines[2], "ĄĆĘŁŃÓŚŹŻ");
    }

    #[test]
    fn drain_stderr_lines_caps_overlong_line_and_reads_on() {
        let mut input = vec![b'a'; 200 * 1024];
        input.extend_from_slice(b"\nafter\n");
        let lines = drained_lines(&input);
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].len(), STDERR_LINE_CAP);
        assert!(lines[0].bytes().all(|b| b == b'a'));
        assert_eq!(lines[1], "after");
    }

    #[test]
    fn drain_stderr_lines_empty_input_yields_nothing() {
        assert!(drained_lines(b"").is_empty());
        assert_eq!(drained_lines(b"\n\r\n"), vec!["", ""]);
    }

    #[test]
    fn drain_stderr_lines_retries_interrupted_reads() {
        struct Flaky<'a> {
            data: &'a [u8],
            interrupt_next: bool,
        }
        impl Read for Flaky<'_> {
            fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
                self.interrupt_next = !self.interrupt_next;
                if !self.interrupt_next {
                    return Err(io::Error::from(io::ErrorKind::Interrupted));
                }
                let n = buf.len().min(3).min(self.data.len());
                buf[..n].copy_from_slice(&self.data[..n]);
                self.data = &self.data[n..];
                Ok(n)
            }
        }
        let mut data = "łódź\n".as_bytes().to_vec();
        data.extend_from_slice(b"\xffx\nend");
        let mut lines = Vec::new();
        drain_stderr_lines(
            Flaky {
                data: &data,
                interrupt_next: true,
            },
            |line| {
                lines.push(line);
                true
            },
        );
        assert_eq!(lines, vec!["łódź", "\u{fffd}x", "end"]);
    }

    #[test]
    fn drain_stderr_lines_stops_on_real_read_error() {
        struct Broken(bool);
        impl Read for Broken {
            fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
                if std::mem::replace(&mut self.0, true) {
                    return Err(io::Error::other("pipe gone"));
                }
                buf[..4].copy_from_slice(b"x\nyz");
                Ok(4)
            }
        }
        let mut lines = Vec::new();
        drain_stderr_lines(Broken(false), |line| {
            lines.push(line);
            true
        });
        // The unterminated tail read before the error is still handed on.
        assert_eq!(lines, vec!["x", "yz"]);
    }

    #[test]
    fn drain_stderr_lines_reads_to_eof_after_consumer_stops() {
        let mut input = b"first\n".to_vec();
        input.extend(std::iter::repeat_n(b'x', 200 * 1024));
        input.extend_from_slice(b"\nsecond\n");
        let mut cursor = io::Cursor::new(input);
        let mut seen = Vec::new();
        drain_stderr_lines(&mut cursor, |line| {
            seen.push(line);
            false
        });
        assert_eq!(seen, vec!["first"]);
        assert_eq!(cursor.position(), cursor.get_ref().len() as u64);
    }

    /// Runs `script` under `sh` with its stderr drained by [`drain_stderr_lines`] (whose
    /// callback answers `keep`), and returns its stdout once it exits — or `None` when it is
    /// still running after five seconds (blocked writing to a full stderr pipe).
    #[cfg(unix)]
    fn run_with_drained_stderr(
        script: &str,
        keep: impl FnMut(String) -> bool + Send + 'static,
    ) -> Option<String> {
        let mut child = Command::new("sh")
            .arg("-c")
            .arg(script)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn sh");
        let stderr = child.stderr.take().unwrap();
        let drain = thread::spawn(move || drain_stderr_lines(stderr, keep));
        let deadline = Instant::now() + Duration::from_secs(5);
        let status = loop {
            if let Some(status) = child.try_wait().unwrap() {
                break status;
            }
            if Instant::now() >= deadline {
                let _ = child.kill();
                let _ = child.wait();
                let _ = drain.join();
                return None;
            }
            thread::sleep(Duration::from_millis(20));
        };
        drain.join().unwrap();
        assert!(status.success(), "sh exited with {status}");
        let mut out = String::new();
        child
            .stdout
            .take()
            .unwrap()
            .read_to_string(&mut out)
            .unwrap();
        Some(out)
    }

    #[cfg(unix)]
    #[test]
    fn drain_stderr_lines_child_does_not_block_after_invalid_utf8() {
        let lines = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&lines);
        let out = run_with_drained_stderr(
            r#"printf '\377\n' >&2; head -c 200000 /dev/zero | tr '\0' x >&2; printf '\nlast\n' >&2; echo done"#,
            move |line| {
                sink.lock().unwrap().push(line);
                true
            },
        );
        assert_eq!(
            out.as_deref(),
            Some("done\n"),
            "the agent blocked writing to its stderr"
        );
        let lines = lines.lock().unwrap();
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0], "\u{fffd}");
        assert_eq!(lines[1].len(), STDERR_LINE_CAP);
        assert_eq!(lines[2], "last");
    }

    #[cfg(unix)]
    #[test]
    fn drain_stderr_lines_child_does_not_block_after_receiver_closes() {
        let (tx, rx) = mpsc::channel::<String>();
        drop(rx);
        let out = run_with_drained_stderr(
            r#"echo first >&2; head -c 200000 /dev/zero | tr '\0' '\n' >&2; echo last >&2; echo done"#,
            move |line| tx.send(line).is_ok(),
        );
        assert_eq!(
            out.as_deref(),
            Some("done\n"),
            "the agent blocked writing to its stderr"
        );
    }

    #[test]
    fn secret_drop_writes_owner_only_file_and_expires_and_discards() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().join("drops");
        let mut mgr = SecretDropManager::new(&base.to_string_lossy());

        let secret_val = "ghp_super_secret_token_9876543210";
        let created = mgr
            .create_at(
                "session-alpha",
                "GitHub Token",
                secret_val,
                Some(60),
                DropClock {
                    mono_ms: 1_000,
                    wall_ms: 1_765_000_000_000,
                },
            )
            .expect("secret drop created");

        assert_eq!(created.owner, "session-alpha");
        assert_eq!(created.label, "GitHub Token");
        assert_eq!(created.expires_at_ms, 1_765_000_060_000);
        assert!(!created.masked_preview.contains("super_secret"));
        assert!(!created.masked_preview.contains("9876543210"));
        let dto_debug = format!("{created:?}");
        assert!(!dto_debug.contains(secret_val));

        let path = PathBuf::from(&created.file_path);
        assert!(path.exists(), "secret file must exist on disk");
        assert_eq!(fs::read_to_string(&path).unwrap(), secret_val);

        #[cfg(unix)]
        {
            let file_mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            assert_eq!(file_mode, 0o600, "secret file must be owner-only (0600)");
            let run_dir_mode = fs::metadata(path.parent().unwrap())
                .unwrap()
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(run_dir_mode, 0o700, "run dir must be owner-only (0700)");
        }

        // Advance past the 60s lifetime: tick sweeps and deletes the file from disk.
        let after_expiry = mgr.list_at(None, 61_500);
        assert_eq!(after_expiry.discarded_count, 1);
        assert!(after_expiry.drops.is_empty());
        assert!(!path.exists(), "expired secret file must be deleted");

        // Create another drop and verify explicit owner discard removes it immediately.
        let second = mgr
            .create_at(
                "session-beta",
                "API Key",
                "sk-live-another-secret-value",
                Some(900),
                DropClock {
                    mono_ms: 70_000,
                    wall_ms: 1_765_000_070_000,
                },
            )
            .expect("second secret drop created");
        let second_path = PathBuf::from(&second.file_path);
        assert!(second_path.exists());

        let discarded = mgr.discard_owner_at("session-beta", 71_000);
        assert_eq!(discarded.discarded_count, 1);
        assert!(discarded.drops.is_empty());
        assert!(
            !second_path.exists(),
            "discarded secret file must be deleted from disk"
        );
    }

    /// Waits (at most `limit`) until `path` is gone from the disk, asking nothing of the app.
    fn wait_until_gone(path: &Path, limit: Duration) -> bool {
        let started = Instant::now();
        while path.exists() {
            if started.elapsed() >= limit {
                return false;
            }
            thread::sleep(Duration::from_millis(20));
        }
        true
    }

    fn app_with_secret_drops(base: &Path) -> tauri::App<tauri::test::MockRuntime> {
        let app = tauri::test::mock_app();
        app.manage(AcpAgentsRuntime::with_paths(
            None,
            Some(base.to_path_buf()),
            None,
        ));
        app
    }

    fn drop_secret(
        app: &tauri::App<tauri::test::MockRuntime>,
        owner: &str,
        value: &str,
        lifetime_seconds: u64,
    ) -> Result<SecretDropInfoDto, String> {
        tauri::async_runtime::block_on(secret_drop_create(
            app.handle().clone(),
            owner.to_owned(),
            "Hasło do źródła — żółw".to_owned(),
            value.to_owned(),
            Some(lifetime_seconds),
        ))
    }

    #[test]
    fn secret_drop_sweeper_purges_an_expired_file_without_any_list_or_create() {
        // Values of this test alone: while a secret lives the process's log redaction masks it,
        // in the lines of the tests running beside this one too.
        let short_value = "Zażółć gęślą jaźń — sekret krótki";
        let long_value = "Pchnąć w tę łódź jeża — sekret długi";
        let dir = tempfile::tempdir().unwrap();
        let app = app_with_secret_drops(&dir.path().join("drops"));

        // The long-lived one comes first: the sweeper already waits for its far deadline when
        // the short one arrives, and has to be told of the nearer one.
        let long = drop_secret(&app, "sesja-długa", long_value, 600)
            .expect("long-lived secret drop created");
        let long_path = PathBuf::from(&long.file_path);
        let short = drop_secret(&app, "sesja-krótka", short_value, 1)
            .expect("short-lived secret drop created");
        let short_path = PathBuf::from(&short.file_path);
        assert_eq!(fs::read_to_string(&short_path).unwrap(), short_value);

        assert!(
            wait_until_gone(&short_path, Duration::from_secs(10)),
            "the expired secret must leave the disk with nobody listing or creating drops"
        );
        assert_eq!(
            fs::read_to_string(&long_path).unwrap(),
            long_value,
            "a secret whose time is not up stays"
        );

        // A sweeper that ran out of work serves the next secret too.
        tauri::async_runtime::block_on(secret_drop_list_or_discard(
            app.handle().clone(),
            "discardAll".to_owned(),
            None,
        ))
        .expect("discarded");
        assert!(!long_path.exists());
        let again =
            drop_secret(&app, "sesja-krótka", short_value, 1).expect("a later secret drop created");
        assert!(
            wait_until_gone(Path::new(&again.file_path), Duration::from_secs(10)),
            "a secret created after the sweeper went idle must be purged as well"
        );
    }

    /// What a run of an earlier version left: a `run-*` folder holding a secret.
    fn leave_run_folder(base: &Path, name: &str, secret: &str) -> PathBuf {
        let folder = base.join(name);
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("secret-0123456789abcdef01234567"), secret).unwrap();
        folder
    }

    fn lock_of(folder: &Path) -> PathBuf {
        let mut name = folder.file_name().unwrap().to_os_string();
        name.push(".lock");
        folder.with_file_name(name)
    }

    #[test]
    fn secret_drop_start_removes_what_a_crashed_run_left_on_every_platform() {
        let secret = "Zażółć gęślą jaźń — zostawione po awarii";
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().join("drops");

        // An earlier version's lock: its PID as text, no system lock (the PID is this
        // process's own, as when a dead run's PID was given to a new process).
        let legacy = leave_run_folder(&base, "run-1111111111111111", secret);
        fs::write(lock_of(&legacy), std::process::id().to_string()).unwrap();
        // A lock whose holder is gone without unlocking (a crash closes its handles).
        let crashed = leave_run_folder(&base, "run-2222222222222222", secret);
        {
            let mut holder = OsSecretFs::default();
            assert!(holder.try_lock(&lock_of(&crashed).to_string_lossy()));
        }
        assert!(lock_of(&crashed).exists());
        // A lock file holding no PID at all.
        let garbled = leave_run_folder(&base, "run-3333333333333333", secret);
        fs::write(lock_of(&garbled), "żółw").unwrap();
        // A lock whose folder is already gone.
        let orphan_lock = base.join("run-4444444444444444.lock");
        fs::write(&orphan_lock, "1").unwrap();

        let app = app_with_secret_drops(&base);

        for folder in [&legacy, &crashed, &garbled] {
            assert!(!folder.exists(), "{} must be swept", folder.display());
            assert!(!lock_of(folder).exists(), "its lock must be removed too");
        }
        assert!(
            !orphan_lock.exists(),
            "a free lock with no folder is removed"
        );
        assert_eq!(
            fs::read_dir(&base).unwrap().count(),
            0,
            "nothing of the crashed runs is left"
        );
        drop(app);
    }

    #[test]
    fn secret_drop_sweep_keeps_a_lock_held_in_this_process_until_it_is_let_go() {
        let secret = "Zażółć gęślą jaźń — żywy przebieg";
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().join("drops");
        let base_str = base.to_string_lossy().into_owned();

        // A live run of this process (its own handle): kept by a second start's sweep.
        let mut live = SecretDropManager::new(&base_str);
        let created = live
            .create_at(
                "sesja-żywa",
                "Żeton",
                secret,
                Some(600),
                DropClock {
                    mono_ms: 0,
                    wall_ms: 1_765_000_000_000,
                },
            )
            .expect("secret drop created");
        let live_file = PathBuf::from(&created.file_path);
        let live_folder = live_file.parent().unwrap().to_path_buf();
        // Another handle of this process holding a lock.
        let held = leave_run_folder(&base, "run-5555555555555555", secret);
        let mut holder = OsSecretFs::default();
        assert!(holder.try_lock(&lock_of(&held).to_string_lossy()));

        assert_eq!(sweep_secret_drops(&mut OsSecretFs::default(), &base_str), 0);
        let again = SecretDropManager::new(&base_str);
        assert_eq!(fs::read_to_string(&live_file).unwrap(), secret);
        assert!(lock_of(&live_folder).exists());
        assert!(held.exists() && lock_of(&held).exists());
        // The holder itself cannot take its lock twice.
        assert!(!holder.try_lock(&lock_of(&held).to_string_lossy()));

        // Let go without unlocking (as a crash does): the next sweep removes it.
        drop(holder);
        assert_eq!(sweep_secret_drops(&mut OsSecretFs::default(), &base_str), 1);
        assert!(!held.exists() && !lock_of(&held).exists());
        assert_eq!(fs::read_to_string(&live_file).unwrap(), secret);

        drop(again);
        drop(live);
        assert!(!live_folder.exists() && !lock_of(&live_folder).exists());
    }

    #[cfg(unix)]
    #[test]
    fn secret_drop_lock_is_owner_only_and_never_one_removed_from_its_path_or_a_link() {
        let dir = tempfile::tempdir().unwrap();
        let lock = dir.path().join("run-7777777777777777.lock");
        let lock_str = lock.to_string_lossy().into_owned();
        let mut holder = OsSecretFs::default();
        assert!(holder.try_lock(&lock_str));
        assert_eq!(
            fs::metadata(&lock).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(
            fs::read_to_string(&lock).unwrap(),
            std::process::id().to_string()
        );

        // A handle opened before the holder removed its file (it does so while holding it) locks
        // a file no longer at the path once the holder lets go: it is no lock of that path.
        let early = OsSecretFs::open_lock_file(&lock_str).unwrap();
        holder.unlock(&lock_str);
        assert!(!lock.exists());
        early.try_lock().expect("the removed file is free");
        assert!(!OsSecretFs::is_still_at(&early, &lock_str));
        fs::write(&lock, "żółw").unwrap();
        assert!(!OsSecretFs::is_still_at(&early, &lock_str));
        drop(early);

        // A link in a lock's place is never taken (nor is what it points at created).
        let target = dir.path().join("cel-łącza");
        let link = dir.path().join("run-8888888888888888.lock");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        assert!(!OsSecretFs::default().try_lock(&link.to_string_lossy()));
        assert!(!target.exists());
    }

    #[cfg(unix)]
    #[test]
    fn secret_drop_unlock_releases_flock_despite_inherited_fd() {
        let dir = tempfile::tempdir().unwrap();

        // `OsSecretFs::unlock` must call `File::unlock()` explicitly after unlinking so a
        // duplicate fd referencing the same open file description (as held transiently by a
        // `fork()`ed child before `execve()` closes `FD_CLOEXEC`) cannot keep `flock` held.
        let lock = dir.path().join("run-zamek-aaaa1111bbbb2222.lock");
        let lock_str = lock.to_string_lossy().into_owned();
        let mut holder = OsSecretFs::default();
        assert!(holder.try_lock(&lock_str));
        let early = OsSecretFs::open_lock_file(&lock_str).unwrap();
        let inherited_unlock_fd = holder.locks.get(&lock_str).unwrap().try_clone().unwrap();

        holder.unlock(&lock_str);
        assert!(
            !lock.exists(),
            "Unix unlock must remove the lock file while still holding the lock"
        );
        early
            .try_lock()
            .expect("explicit File::unlock must release flock even while an inherited fd is open");
        assert!(!OsSecretFs::is_still_at(&early, &lock_str));
        drop(early);
        drop(inherited_unlock_fd);
    }

    #[cfg(unix)]
    #[test]
    fn secret_drop_drop_releases_flock_despite_inherited_fd() {
        let secret = "Zażółć gęślą jaźń — zamek";
        let dir = tempfile::tempdir().unwrap();

        // Dropping `OsSecretFs` without calling `unlock` must also call `File::unlock()` on
        // held lock handles (while leaving the lock file on disk for `sweep_secret_drops`).
        let base = dir.path().join("drops-zamek");
        let base_str = base.to_string_lossy().into_owned();
        let held = leave_run_folder(&base, "run-cccc3333dddd4444", secret);
        let held_lock = lock_of(&held);
        let held_lock_str = held_lock.to_string_lossy().into_owned();
        let mut holder = OsSecretFs::default();
        assert!(holder.try_lock(&held_lock_str));
        let inherited_drop_fd = holder
            .locks
            .get(&held_lock_str)
            .unwrap()
            .try_clone()
            .unwrap();

        drop(holder);
        assert!(
            held_lock.exists(),
            "dropping OsSecretFs without unlock must leave the lock file on disk for sweep"
        );
        assert_eq!(
            sweep_secret_drops(&mut OsSecretFs::default(), &base_str),
            1,
            "sweep must reclaim the dropped lock even while an inherited fd is open"
        );
        assert!(!held.exists() && !held_lock.exists());
        drop(inherited_drop_fd);
    }

    #[cfg(unix)]
    #[test]
    fn secret_drop_unlock_and_drop_sweep_are_race_free_under_concurrent_subprocesses() {
        let secret = "Zażółć gęślą jaźń — zamek równoległy";
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().join("drops-concurrent");
        let base_str = base.to_string_lossy().into_owned();
        let stop = Arc::new(AtomicBool::new(false));
        let spawned = Arc::new(AtomicU64::new(0));

        let spawners: Vec<_> = (0..2)
            .map(|_| {
                let stop = Arc::clone(&stop);
                let spawned = Arc::clone(&spawned);
                thread::spawn(move || {
                    while !stop.load(Ordering::Relaxed) {
                        let status = Command::new("sh")
                            .args(["-c", ":"])
                            .stdin(Stdio::null())
                            .stdout(Stdio::null())
                            .stderr(Stdio::null())
                            .status()
                            .expect("spawn sh");
                        assert!(status.success());
                        spawned.fetch_add(1, Ordering::Relaxed);
                    }
                })
            })
            .collect();

        // Wait briefly for the sibling threads to begin spawning so `fork()`/`exec()` overlaps
        // our lock/unlock/drop cycles.
        let wait_start = Instant::now();
        while spawned.load(Ordering::Relaxed) == 0 && wait_start.elapsed() < Duration::from_secs(2)
        {
            thread::yield_now();
        }

        for i in 0..64u64 {
            let lock = dir.path().join(format!("run-unlock-{i:016x}.lock"));
            let lock_str = lock.to_string_lossy().into_owned();
            let mut holder = OsSecretFs::default();
            assert!(holder.try_lock(&lock_str));
            let early = OsSecretFs::open_lock_file(&lock_str).unwrap();
            holder.unlock(&lock_str);
            assert!(!lock.exists());
            early.try_lock().unwrap_or_else(|e| {
                panic!("unlock leaked flock under concurrent fork/exec (iter {i}): {e}")
            });
            assert!(!OsSecretFs::is_still_at(&early, &lock_str));
            drop(early);

            let held = leave_run_folder(&base, &format!("run-drop-{i:016x}"), secret);
            let mut holder = OsSecretFs::default();
            assert!(holder.try_lock(&lock_of(&held).to_string_lossy()));
            drop(holder);
            assert_eq!(
                sweep_secret_drops(&mut OsSecretFs::default(), &base_str),
                1,
                "drop+sweep raced with concurrent fork/exec (iter {i})"
            );
            assert!(!held.exists() && !lock_of(&held).exists());
        }

        stop.store(true, Ordering::Relaxed);
        for handle in spawners {
            handle.join().expect("spawner thread finished cleanly");
        }
    }

    const LOCK_HOLDER_ENV: &str = "BRULION_TEST_SECRET_DROP_LOCK";
    const LOCK_HELD_LINE: &str = "secret-drop-lock-held";

    /// Run by [`secret_drop_sweep_keeps_a_lock_a_live_child_process_holds_until_it_is_killed`]
    /// as a child process: takes the lock it is given and waits to be killed.
    #[test]
    #[ignore = "a helper the cross-process sweep test starts as a child process"]
    fn secret_drop_lock_holder_child() {
        let Some(lock) = env::var_os(LOCK_HOLDER_ENV) else {
            return;
        };
        let mut holder = OsSecretFs::default();
        assert!(holder.try_lock(&lock.to_string_lossy()));
        println!("{LOCK_HELD_LINE}");
        io::stdout().flush().unwrap();
        let _ = io::stdin().read_to_end(&mut Vec::new());
    }

    #[test]
    fn secret_drop_sweep_keeps_a_lock_a_live_child_process_holds_until_it_is_killed() {
        let secret = "Zażółć gęślą jaźń — proces potomny";
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().join("drops");
        let base_str = base.to_string_lossy().into_owned();
        let folder = leave_run_folder(&base, "run-6666666666666666", secret);

        let mut child = Command::new(env::current_exe().unwrap())
            .args([
                "--exact",
                "acp_agents::tests::secret_drop_lock_holder_child",
                "--ignored",
                "--nocapture",
                "--test-threads=1",
            ])
            .env(LOCK_HOLDER_ENV, lock_of(&folder))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("start the lock holder");
        let stdout = BufReader::new(child.stdout.take().unwrap());
        let held = stdout
            .lines()
            .map_while(Result::ok)
            // (libtest writes the test's name before its output, on the same line)
            .any(|line| line.contains(LOCK_HELD_LINE));
        if !held {
            let _ = child.kill();
            let _ = child.wait();
            panic!("the child process never took the lock");
        }

        // The child lives (its PID is not this one's): its folder stays.
        let kept = sweep_secret_drops(&mut OsSecretFs::default(), &base_str);
        let kept_by_start = SecretDropManager::new(&base_str);
        let still_there = folder.exists() && lock_of(&folder).exists();

        // Killed (no clean-up of its own): the system lets go of its lock.
        child.kill().unwrap();
        child.wait().unwrap();
        assert_eq!(kept, 0);
        assert!(still_there, "a live process's folder must be kept");
        assert_eq!(
            fs::read_to_string(folder.join("secret-0123456789abcdef01234567")).unwrap(),
            secret
        );
        assert_eq!(sweep_secret_drops(&mut OsSecretFs::default(), &base_str), 1);
        assert!(!folder.exists() && !lock_of(&folder).exists());
        drop(kept_by_start);
    }

    #[test]
    fn tailscale_status_and_trust_plan_parsing() {
        let mock_status_json = br#"{
            "BackendState": "Running",
            "Self": {
                "DNSName": "laptop.tail1ea20e.ts.net.",
                "HostName": "laptop",
                "TailscaleIPs": ["100.98.93.10", "fd7a:115c:a1e0::10"],
                "UserID": 42
            },
            "CurrentTailnet": {
                "Name": "jan.github"
            },
            "User": {
                "42": {
                    "LoginName": "jan@github",
                    "DisplayName": "Jan Kowalski"
                }
            },
            "Peer": {
                "node-workstation": {
                    "DNSName": "nixos.tail1ea20e.ts.net.",
                    "HostName": "nixos",
                    "OS": "linux",
                    "Online": true,
                    "UserID": 42
                },
                "node-colleague": {
                    "DNSName": "friend.tail1ea20e.ts.net.",
                    "HostName": "friend",
                    "OS": "macos",
                    "Online": false,
                    "UserID": 99
                }
            }
        }"#;

        let status = parse_status(mock_status_json).expect("valid Tailscale status JSON");
        assert!(status.running());
        assert_eq!(status.dns_name, "laptop.tail1ea20e.ts.net");
        assert_eq!(status.login, "jan@github");
        assert_eq!(status.tailnet, "jan.github");
        assert_eq!(status.peers.len(), 2);

        // Tailnet host detection (MagicDNS, IPv4 CGNAT, IPv6 tailnet, vs public/LAN).
        assert!(is_tailnet_host("nixos.tail1ea20e.ts.net"));
        assert!(is_tailnet_host("100.98.93.11"));
        assert!(is_tailnet_host("[fd7a:115c:a1e0::11]"));
        assert!(!is_tailnet_host("example.com"));
        assert!(!is_tailnet_host("192.168.1.50"));

        // Trust plan & decision for tailnet peer of same user.
        let tailnet_facts = PeerFacts {
            peer: HostAddress::parse("100.98.93.11"),
            listens_on_loopback_only: false,
            behind_serve: false,
            has_serve_header: false,
            serve_login: String::new(),
        };
        let plan = plan_trust(&tailnet_facts);
        assert!(plan.ask_whois);
        assert!(!plan.serve_header);
        assert!(!plan.header_ignored);

        let peer_identity = TailscaleIdentity {
            login: "jan@github".to_owned(),
            display_name: "Jan Kowalski".to_owned(),
            node: "nixos".to_owned(),
            node_dns_name: "nixos.tail1ea20e.ts.net".to_owned(),
            tags: Vec::new(),
            user_id: 42,
        };
        let allowed = ["jan@github"];
        let ok_judgement = decide(
            &tailnet_facts,
            Some(&peer_identity),
            &allowed,
            &status.dns_name,
        );
        assert!(ok_judgement.trusted, "{ok_judgement:?}");

        // Self node must be refused even when login matches.
        let self_identity = TailscaleIdentity {
            node_dns_name: "laptop.tail1ea20e.ts.net".to_owned(),
            ..peer_identity
        };
        let self_judgement = decide(
            &tailnet_facts,
            Some(&self_identity),
            &allowed,
            &status.dns_name,
        );
        assert!(!self_judgement.trusted);

        // Inspect a brulion:// host offer pointing at the user's own tailnet peer.
        let offer = inspect_offer_input(
            "brulion://pair?url=https%3A%2F%2Fnixos.tail1ea20e.ts.net%3A8790&host=nixos&code=ABCD-EFGH&agents=claude,codex",
            None,
            Some(&status),
        );
        assert!(offer.dto.valid);
        assert_eq!(offer.dto.url, "https://nixos.tail1ea20e.ts.net:8790");
        assert!(offer.dto.is_tailnet_host);
        assert!(offer.dto.ask_whois);
        assert!(offer.dto.trusted);
        assert!(offer.dto.has_pairing_code);
        assert_eq!(offer.pairing_code, "ABCDEFGH");
        assert_eq!(offer.dto.agents, vec!["claude", "codex"]);

        // Inspect a JSON HostOffer via brulion_acp::hostoffer::host_offers.
        let json_offer = inspect_offer_input(
            r#"{"url":"http://nixos.tail1ea20e.ts.net:8790","host":"nixos","agents":[{"id":"claude","name":"Claude Code"}]}"#,
            None,
            Some(&status),
        );
        assert!(json_offer.dto.valid);
        assert!(json_offer.dto.trusted);
        assert_eq!(json_offer.dto.agents, vec!["claude"]);
    }

    #[test]
    fn agent_usage_and_limits_graceful_on_empty_dirs() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().to_string_lossy().into_owned();
        let env_map: HashMap<String, String> = HashMap::new();
        let now_ms = brulion_agentlimits::iso_text_ms("2026-12-08T12:00:00Z").unwrap();

        // Empty home directory produces graceful zeros and unsigned-in accounts.
        let empty_usage = scan_usage_for_home(&home, &env_map, "", 30, now_ms, TimeZone::UTC);
        assert_eq!(empty_usage.total_tokens, 0);
        assert_eq!(empty_usage.requests, 0);
        assert_eq!(empty_usage.estimated_cost_usd, 0.0);
        assert!(empty_usage.models.is_empty());
        assert_eq!(empty_usage.providers.len(), 2);

        let empty_limits = inspect_limits_local_for_home(&home, &env_map, now_ms);
        assert_eq!(empty_limits.accounts.len(), 2);
        for acc in &empty_limits.accounts {
            assert!(!acc.signed_in);
            assert!(acc.windows.is_empty());
            assert_eq!(acc.status, "no_credentials");
        }

        // Write a real Claude Code JSONL usage entry and verify tokens + API-equivalent USD cost.
        let claude_proj = dir.path().join(".claude").join("projects").join("demo");
        fs::create_dir_all(&claude_proj).unwrap();
        let log_line = concat!(
            r#"{"type":"assistant","timestamp":"2026-12-08T10:15:00Z","cwd":"/work/demo","#,
            r#""requestId":"req_1","message":{"id":"msg_1","model":"claude-sonnet-4-5","#,
            r#""usage":{"input_tokens":10000,"output_tokens":2000,"cache_read_input_tokens":5000}}}"#,
            "\n"
        );
        fs::write(claude_proj.join("session.jsonl"), log_line).unwrap();

        let populated_usage = scan_usage_for_home(&home, &env_map, "", 30, now_ms, TimeZone::UTC);
        assert_eq!(populated_usage.input_tokens, 10_000);
        assert_eq!(populated_usage.output_tokens, 2_000);
        assert_eq!(populated_usage.cache_read_tokens, 5_000);
        assert_eq!(populated_usage.total_tokens, 17_000);
        assert_eq!(populated_usage.requests, 1);
        assert!(populated_usage.estimated_cost_usd > 0.0);
        assert_eq!(populated_usage.models.len(), 1);
        assert_eq!(populated_usage.models[0].model, "claude-sonnet-4-5");
    }

    #[test]
    fn acp_client_protocol_handshake_prompt_and_permission_flow() {
        let sent_lines: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let sent_ref = Arc::clone(&sent_lines);
        let sink: LineSink = Box::new(move |bytes: &[u8]| {
            sent_ref
                .lock()
                .unwrap()
                .push(String::from_utf8_lossy(bytes).into_owned());
        });

        let mut client = Client::new(sink, "0.40.0");
        client.open(
            "conv-1",
            TurnInput {
                cwd: "/tmp/demo".to_owned(),
                ..TurnInput::default()
            },
        );
        assert_eq!(sent_lines.lock().unwrap().len(), 1);
        assert!(sent_lines.lock().unwrap()[0].contains("\"method\":\"initialize\""));

        // Reply to initialize (id 1) -> client requests session/new (id 2).
        client.received(
            br#"{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1,"agentInfo":{"name":"mock-acp","title":"Mock ACP","version":"1.0"},"agentCapabilities":{"promptCapabilities":{"image":true,"embeddedContext":true}}}}"#,
        );
        client.received(b"\n");
        assert!(client.ready());
        assert_eq!(client.agent_name(), "Mock ACP");
        assert!(sent_lines.lock().unwrap()[1].contains("\"method\":\"session/new\""));

        // Reply to session/new (id 2) -> emits SessionStarted + Opened.
        client.received(br#"{"jsonrpc":"2.0","id":2,"result":{"sessionId":"s_mock_1"}}"#);
        client.received(b"\n");
        let open_events = client.take_events();
        assert!(
            open_events
                .iter()
                .any(|e| matches!(e, ClientEvent::Opened { key } if key == "conv-1"))
        );

        // Send a prompt -> agent streams text, asks permission, receives answer, finishes turn.
        let block = Block::text_block("Run cargo check");
        assert!(client.prompt(
            "conv-1",
            TurnInput {
                cwd: "/tmp/demo".to_owned(),
                first_prompt: vec![block.clone()],
                prompt: vec![block],
                turn_id: "t_1".to_owned(),
                ..TurnInput::default()
            },
        ));

        client.received(
            br#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s_mock_1","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"Checking workspace..."}}}}"#,
        );
        client.received(b"\n");
        client.received(
            br#"{"jsonrpc":"2.0","id":99,"method":"session/request_permission","params":{"sessionId":"s_mock_1","toolCall":{"toolCallId":"tc_1","title":"Run git status","kind":"execute"},"options":[{"optionId":"allow_once","name":"Allow once","kind":"allow_once"},{"optionId":"reject_once","name":"Reject","kind":"reject_once"}]}}"#,
        );
        client.received(b"\n");

        let mid_events = client.take_events();
        assert!(mid_events.iter().any(|e| matches!(
            e,
            ClientEvent::Progress { text, .. } if text == "Checking workspace..."
        )));
        let asked_perm = mid_events.iter().find_map(|e| match e {
            ClientEvent::PermissionAsked { permission, .. } => Some(permission.clone()),
            _ => None,
        });
        let perm = asked_perm.expect("permission asked event");
        let dto = permission_to_dto("perm_1".to_owned(), &perm);
        let chosen = choose_permission_option(&dto, true, None);
        assert_eq!(chosen, "allow_once");

        client.answer("conv-1", &chosen);
        let last_sent: serde_json::Value =
            serde_json::from_str(sent_lines.lock().unwrap().last().unwrap()).unwrap();
        assert_eq!(last_sent["result"]["outcome"]["optionId"], "allow_once");

        // Reply to session/prompt (id 3) -> Finished.
        client.received(br#"{"jsonrpc":"2.0","id":3,"result":{"stopReason":"end_turn"}}"#);
        client.received(b"\n");
        let end_events = client.take_events();
        assert!(end_events.iter().any(|e| matches!(
            e,
            ClientEvent::Finished { text, stop_reason, .. }
                if text == "Checking workspace..." && stop_reason == "end_turn"
        )));
    }

    #[test]
    fn antigravity_discovery_gemini_flag_claude_codex_adapters_and_command_splitting() {
        let dir = tempfile::tempdir().unwrap();
        let bin_dir = dir.path().join("bin");
        fs::create_dir_all(&bin_dir).unwrap();

        let make_exec = |name: &str| {
            let p = bin_dir.join(name);
            fs::write(&p, "#!/bin/sh\nexit 0\n").unwrap();
            #[cfg(unix)]
            fs::set_permissions(&p, fs::Permissions::from_mode(0o755)).unwrap();
            p
        };

        // 1. standard_search_dirs includes ~/.antigravity/antigravity/bin.
        let search_dirs = standard_search_dirs("/home/alice");
        assert!(
            search_dirs.contains(&PathBuf::from("/home/alice/.antigravity/antigravity/bin")),
            "expected ~/.antigravity/antigravity/bin in search dirs"
        );

        // 2. Discover Antigravity (`agy acp`), Gemini (`--acp`), bare `claude` without `npx`,
        // and custom agent with multi-word command string.
        make_exec("agy");
        make_exec("gemini");
        make_exec("claude");
        let custom = vec![PersistedAcpAgentConfig {
            id: "my-custom".to_owned(),
            name: "Custom Agent".to_owned(),
            command: "agy acp --verbose".to_owned(),
            args: vec!["--extra".to_owned()],
        }];
        let agents = discover_agents_in_dirs(std::slice::from_ref(&bin_dir), &custom);

        let agy = agents
            .iter()
            .find(|a| a.id == "antigravity")
            .expect("antigravity preset");
        assert_eq!(agy.name, "Antigravity");
        assert_eq!(agy.command, "agy");
        assert_eq!(agy.args, vec!["acp"]);
        assert!(agy.installed);

        let gemini = agents
            .iter()
            .find(|a| a.id == "gemini")
            .expect("gemini preset");
        assert_eq!(gemini.args, vec!["--acp"]);
        assert!(gemini.installed);

        // Bare `claude` without `claude-agent-acp` or `npx` must NOT falsely report installed
        // and must include an explanatory note.
        let claude_no_npx = agents
            .iter()
            .find(|a| a.id == "claude")
            .expect("claude preset");
        assert!(!claude_no_npx.installed);
        assert!(claude_no_npx.note.as_deref().unwrap_or("").contains("ACP"));

        // Custom command with inline args splits cleanly.
        let custom_info = agents
            .iter()
            .find(|a| a.id == "my-custom")
            .expect("custom agent");
        assert!(custom_info.installed);
        assert_eq!(custom_info.command, "agy");
        assert_eq!(custom_info.args, vec!["acp", "--verbose", "--extra"]);

        // 3. When `npx` IS present alongside bare `claude` / `codex`, resolve through npx adapter.
        make_exec("npx");
        make_exec("codex");
        let with_npx = discover_agents_in_dirs(std::slice::from_ref(&bin_dir), &[]);
        let claude_npx = with_npx.iter().find(|a| a.id == "claude").unwrap();
        assert!(claude_npx.installed);
        assert_eq!(claude_npx.command, "npx");
        assert_eq!(
            claude_npx.args,
            vec!["-y", "@agentclientprotocol/claude-agent-acp"]
        );
        let codex_npx = with_npx.iter().find(|a| a.id == "codex").unwrap();
        assert!(codex_npx.installed);
        assert_eq!(codex_npx.command, "npx");
        assert_eq!(codex_npx.args, vec!["-y", "@agentclientprotocol/codex-acp"]);

        // 4. Dedicated `claude-agent-acp` / `codex-acp` takes priority over bare CLI + npx.
        make_exec("claude-agent-acp");
        make_exec("codex-acp");
        let with_adapters = discover_agents_in_dirs(std::slice::from_ref(&bin_dir), &[]);
        let claude_direct = with_adapters.iter().find(|a| a.id == "claude").unwrap();
        assert!(claude_direct.installed);
        assert_eq!(claude_direct.command, "claude-agent-acp");
        assert!(claude_direct.args.is_empty());
        let codex_direct = with_adapters.iter().find(|a| a.id == "codex").unwrap();
        assert!(codex_direct.installed);
        assert_eq!(codex_direct.command, "codex-acp");

        // 5. Shell-quote-aware custom command splitting.
        assert_eq!(
            split_acp_command(
                "node '/path/with spaces/fake-agent.mjs' --flag \"hello \\\"world\\\"\""
            )
            .unwrap(),
            vec![
                "node",
                "/path/with spaces/fake-agent.mjs",
                "--flag",
                "hello \"world\""
            ]
        );
        assert_eq!(split_acp_command("agy acp").unwrap(), vec!["agy", "acp"]);
        assert!(split_acp_command("node 'unclosed").is_err());
        assert!(split_acp_command("node\0arg").is_err());
    }

    #[test]
    fn rich_acp_session_and_activity_events_mcp_wiring_and_error_summary_pruning() {
        let sent_lines: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let sent_ref = Arc::clone(&sent_lines);
        let sink: LineSink = Box::new(move |bytes: &[u8]| {
            sent_ref
                .lock()
                .unwrap()
                .push(String::from_utf8_lossy(bytes).into_owned());
        });

        let mcp = build_local_mcp_servers(
            Some(Path::new("/usr/bin/brulion-cli")),
            Some("/vault"),
            true,
        );
        assert_eq!(mcp.len(), 1);
        assert_eq!(mcp[0].name, "brulion");
        assert_eq!(mcp[0].args, vec!["mcp", "--vault", "/vault"]);
        assert!(build_local_mcp_servers(None, Some("/vault"), true).is_empty());
        assert!(
            build_local_mcp_servers(
                Some(Path::new("/usr/bin/brulion-cli")),
                Some("/vault"),
                false
            )
            .is_empty()
        );

        let mut client = Client::new(sink, "0.46.2");
        client.open(
            "conv-rich",
            TurnInput {
                cwd: "/tmp/demo".to_owned(),
                mcp_servers: mcp,
                ..TurnInput::default()
            },
        );
        client.received(
            br#"{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1,"agentInfo":{"name":"antigravity","title":"Antigravity","version":"2.0"},"agentCapabilities":{}}}"#,
        );
        client.received(b"\n");
        let sent = sent_lines.lock().unwrap().clone();
        assert!(
            sent.iter()
                .any(|l| l.contains("\"mcpServers\"") && l.contains("\"brulion\"")),
            "session/new should include Brulion MCP server: {sent:?}"
        );

        // session/new returns models, modes, and configOptions -> SessionChanged.
        client.received(
            br#"{"jsonrpc":"2.0","id":2,"result":{"sessionId":"s_rich","modes":{"currentModeId":"code","availableModes":[{"id":"code","name":"Code"},{"id":"plan","name":"Plan"}]},"models":{"currentModelId":"gemini-2.5-pro","availableModels":[{"modelId":"gemini-2.5-pro","name":"Gemini 2.5 Pro"}]}}}"#,
        );
        client.received(b"\n");
        client.received(
            br#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s_rich","update":{"sessionUpdate":"available_commands_update","availableCommands":[{"name":"review","description":"Review changes"}]}}}"#,
        );
        client.received(b"\n");
        let sess_events = client.take_events();
        assert!(
            sess_events
                .iter()
                .any(|e| matches!(e, ClientEvent::SessionChanged { key } if key == "conv-rich"))
        );
        let sess_dto = session_info_to_dto(&client.session("conv-rich"));
        assert!(sess_dto.options.iter().any(|o| o.category == "model"));
        assert!(sess_dto.options.iter().any(|o| o.category == "mode"));
        assert!(sess_dto.commands.iter().any(|c| c.name == "review"));

        // Send a prompt and emit tool_call + diff + plan -> ActivityChanged.
        let block = Block::text_block("Refactor");
        assert!(client.prompt(
            "conv-rich",
            TurnInput {
                cwd: "/tmp/demo".to_owned(),
                first_prompt: vec![block.clone()],
                prompt: vec![block],
                turn_id: "t_rich".to_owned(),
                ..TurnInput::default()
            }
        ));
        client.received(
            br#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s_rich","update":{"sessionUpdate":"tool_call","toolCallId":"tc_edit","title":"Edit main.rs","kind":"edit","status":"in_progress","content":[{"type":"diff","path":"src/main.rs","oldText":"old","newText":"new"}]}}}"#,
        );
        client.received(b"\n");
        client.received(
            br#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s_rich","update":{"sessionUpdate":"plan","entries":[{"content":"Update handler","status":"in_progress","priority":"high"}]}}}"#,
        );
        client.received(b"\n");
        let act_events = client.take_events();
        assert!(
            act_events
                .iter()
                .any(|e| matches!(e, ClientEvent::ActivityChanged { key } if key == "conv-rich"))
        );
        let act_dto = turn_state_to_activity_dto(client.turn("conv-rich").expect("active turn"));
        assert_eq!(act_dto.tools.len(), 1);
        assert_eq!(act_dto.tools[0].title, "Edit main.rs");
        assert_eq!(act_dto.tools[0].kind, "edit");
        assert_eq!(
            act_dto.tools[0].diff.as_ref().map(|d| d.path.as_str()),
            Some("src/main.rs")
        );
        assert_eq!(act_dto.plan.len(), 1);
        assert_eq!(act_dto.plan[0].content, "Update handler");

        // Error sessions must NOT be counted in active_session_summary, and stay: their agents still run.
        let runtime = AcpAgentsRuntime::with_paths(None, None, None);
        let (tx, _rx) = mpsc::channel();
        let err_snap = Arc::new(Mutex::new(AcpSessionSnapshot {
            session_id: "acp_err".to_owned(),
            agent_id: "antigravity".to_owned(),
            agent_name: "Antigravity".to_owned(),
            working_dir: "/tmp".to_owned(),
            project: String::new(),
            branch: String::new(),
            status: "error".to_owned(),
            notes_access: false,
            acp_session_id: String::new(),
            capabilities: AcpCapabilitiesDto::default(),
            messages: Vec::new(),
            pending_approvals: Vec::new(),
            events: Vec::new(),
            session_info: None,
            activity: None,
            last_stderr: None,
            error: Some("boom".to_owned()),
            ended_at_ms: None,
            queued_prompts: VecDeque::new(),
            queue_held: false,
            conversation_ended: false,
            kept_prompts: Vec::new(),
        }));
        runtime.sessions.lock().unwrap().insert(
            "acp_err".to_owned(),
            Arc::new(AcpSessionHandle {
                snapshot: err_snap,
                tx: Mutex::new(tx),
                child: Arc::new(Mutex::new(None)),
                stdin_writer: Arc::new(Mutex::new(None)),
                is_remote: false,
            }),
        );
        assert!(runtime.active_session_summary().is_none());
        assert!(runtime.sessions.lock().unwrap().contains_key("acp_err"));
    }

    #[test]
    fn acp_share_args_csprng_pairing_state_and_scope_mapping() {
        let dir = tempfile::tempdir().unwrap();
        let state_file = dir.path().join("acp-remote.json");

        // 1. Trust tailnet enabled -> MUST NOT emit non-existent `--trust-tailnet`.
        let args_trusted = build_acp_share_serve_args(
            8790,
            &state_file,
            Some("/vault"),
            true,
            true,
            Path::new("/app data/agent-share/agents.json"),
        );
        assert!(!args_trusted.iter().any(|a| a == "--trust-tailnet"));
        // It ends with the app that holds its input.
        assert!(args_trusted.iter().any(|a| a == "--stop-on-eof"));
        assert!(!args_trusted.iter().any(|a| a == "--no-tailnet-trust"));
        assert!(
            args_trusted
                .windows(2)
                .any(|w| w == ["--agents", "/app data/agent-share/agents.json"])
        );
        assert!(!args_trusted.iter().any(|a| a == "--agent"));

        // 2. Trust tailnet disabled -> MUST pass `--no-tailnet-trust`.
        let args_untrusted = build_acp_share_serve_args(
            8790,
            &state_file,
            None,
            false,
            false,
            Path::new("/agents.json"),
        );
        assert!(args_untrusted.iter().any(|a| a == "--no-tailnet-trust"));
        assert!(!args_untrusted.iter().any(|a| a == "--trust-tailnet"));

        // 3. CSPRNG pairing code format + persistence into acp-remote.json matching host.rs hash.
        let code1 = generate_pairing_code_8();
        let code2 = generate_pairing_code_8();
        assert_eq!(code1.len(), 9);
        assert_eq!(&code1[4..5], "-");
        assert_ne!(code1, code2);
        let exp = current_utc_ms() + 600_000;
        persist_pairing_code_to_file(&state_file, &code1, exp).unwrap();
        let saved: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&state_file).unwrap()).unwrap();
        assert_eq!(saved["format"], "brulion-acp-host");
        let raw_code = remote::normalize_pairing_code(&code1);
        assert_eq!(
            saved["pairing"]["hash"],
            brulion_crypto::sha256_hex(raw_code.as_bytes())
        );

        // 4. Loading paired clients from acp-remote.json and positional scope grant args.
        let populated = serde_json::json!({
            "format": "brulion-acp-host",
            "version": 1,
            "devices": [{
                "id": "dev_phone",
                "name": "Pixel",
                "tokenHash": "a".repeat(64),
                "lastUsed": "2026-12-13T10:00:00Z",
                "scopes": ["see", "steer"]
            }]
        });
        fs::write(&state_file, populated.to_string()).unwrap();
        let clients = load_share_clients_from_file(&state_file);
        assert_eq!(clients.len(), 1);
        assert_eq!(clients[0].id, "dev_phone");
        assert_eq!(clients[0].scopes, vec!["see", "steer"]);

        // Scope normalization accepts CLI names and maps legacy UI names cleanly.
        let mapped = normalize_share_scopes(&[
            "notes".to_owned(),
            "code".to_owned(),
            "start".to_owned(),
            "bogus".to_owned(),
        ]);
        assert_eq!(mapped, vec!["see", "steer", "start"]);
        let grant_args = build_acp_share_grant_args("dev_phone", &mapped, &state_file);
        assert!(!grant_args.iter().any(|a| a == "--scopes"));
        assert_eq!(grant_args[grant_args.len() - 2], "dev_phone");
        assert_eq!(grant_args[grant_args.len() - 1], "see,steer,start");

        update_device_scopes_in_file(&state_file, "dev_phone", &["see".to_owned()]).unwrap();
        let after = load_share_clients_from_file(&state_file);
        assert_eq!(after[0].scopes, vec!["see"]);
    }

    #[test]
    fn remote_pairing_exchanges_token_blocks_redirects_and_tailnet_trust_never_bypasses() {
        use std::net::TcpListener;

        // 1. Security: a tailnet host with NO verified local Tailscale status MUST NOT be trusted.
        let unverified = inspect_offer_input("https://stranger.tail1234.ts.net:8790", None, None);
        assert!(unverified.dto.is_tailnet_host);
        assert!(!unverified.dto.trusted);

        // 2. Real POST /acp/v1/pair exchange returns bearer token and rejects HTTP 302 redirect.
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = thread::spawn(move || {
            for i in 0..2 {
                let (mut stream, _) = listener.accept().unwrap();
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                assert!(req.starts_with("POST /acp/v1/pair "));
                let resp = if i == 0 {
                    let body = r#"{"token":"tok_secret_pair_123","device":{"id":"dev_99","name":"Desktop"}}"#;
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    )
                } else {
                    "HTTP/1.1 302 Found\r\nLocation: http://evil.example/steal\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_owned()
                };
                let _ = stream.write_all(resp.as_bytes());
            }
        });

        let base = format!("http://127.0.0.1:{port}");
        let ok_pair = exchange_remote_pairing_code(&base, "ABCD-EFGH", "Desktop").unwrap();
        assert_eq!(ok_pair.token, "tok_secret_pair_123");
        assert_eq!(ok_pair.device_id.as_deref(), Some("dev_99"));

        let redir_err = exchange_remote_pairing_code(&base, "ABCD-EFGH", "Desktop");
        assert!(
            redir_err.is_err(),
            "302 redirect must be rejected instead of followed"
        );
        server.join().unwrap();
    }

    #[test]
    fn fresh_unenabled_profile_does_not_probe_or_surface_host_tailscale_identity() {
        let dir = tempfile::tempdir().unwrap();
        let state_path = dir.path().join("shell-state.json");
        let app = tauri::test::mock_app();
        app.manage(Mutex::new(AppBackend::new()));
        app.manage(AcpAgentsRuntime::with_paths(
            Some(state_path),
            Some(dir.path().join("secret-drops")),
            Some(dir.path().join("cache")),
        ));

        let devices_res = tauri::async_runtime::block_on(acp_devices_manage(
            app.handle().clone(),
            "status".to_owned(),
            None,
            None,
            None,
        ))
        .expect("acp_devices_manage status must succeed");

        assert!(
            !devices_res.tailscale.running,
            "fresh unenabled profile must not surface host tailscale as running: {:?}",
            devices_res.tailscale
        );
        assert!(
            devices_res.tailscale.tailnet.is_empty(),
            "fresh unenabled profile must not leak host tailnet name: {:?}",
            devices_res.tailscale.tailnet
        );
        assert!(
            devices_res.tailscale.dns_name.is_empty(),
            "fresh unenabled profile must not leak host tailscale DNS name: {:?}",
            devices_res.tailscale.dns_name
        );

        let share_res =
            tauri::async_runtime::block_on(acp_share_status(app.handle().clone(), None))
                .expect("acp_share_status must succeed");
        assert!(
            !share_res.tailscale_available,
            "fresh unenabled profile share status must not probe host tailscale"
        );
        assert!(
            share_res.tailscale_url.is_none(),
            "fresh unenabled profile share status must not leak host tailscale URL: {:?}",
            share_res.tailscale_url
        );
    }

    #[test]
    fn host_tailscale_probe_env_guard_parses_isolated_and_override_vars() {
        let lookup = |pairs: &[(&str, &str)]| {
            let map: HashMap<String, String> = pairs
                .iter()
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                .collect();
            move |name: &str| map.get(name).cloned()
        };

        assert!(!host_tailscale_probe_disabled_in_env(lookup(&[])));
        assert!(host_tailscale_probe_disabled_in_env(lookup(&[(
            ISOLATED_PROFILE_ENV,
            "1"
        )])));
        assert!(host_tailscale_probe_disabled_in_env(lookup(&[(
            ISOLATED_PROFILE_ENV,
            " TRUE "
        )])));
        assert!(host_tailscale_probe_disabled_in_env(lookup(&[(
            ISOLATED_PROFILE_ENV,
            "yes"
        )])));
        assert!(host_tailscale_probe_disabled_in_env(lookup(&[(
            ISOLATED_PROFILE_ENV,
            "on"
        )])));
        assert!(!host_tailscale_probe_disabled_in_env(lookup(&[(
            ISOLATED_PROFILE_ENV,
            "0"
        )])));
        assert!(!host_tailscale_probe_disabled_in_env(lookup(&[(
            ISOLATED_PROFILE_ENV,
            "false"
        )])));
        assert!(host_tailscale_probe_disabled_in_env(lookup(&[(
            NO_TAILSCALE_PROBE_ENV,
            "1"
        )])));
        // Explicit BRULION_NO_TAILSCALE_PROBE=0 overrides BRULION_ISOLATED_PROFILE=1.
        assert!(!host_tailscale_probe_disabled_in_env(lookup(&[
            (ISOLATED_PROFILE_ENV, "1"),
            (NO_TAILSCALE_PROBE_ENV, "0"),
        ])));
        // Explicit BRULION_NO_TAILSCALE_PROBE=1 overrides BRULION_ISOLATED_PROFILE=0.
        assert!(host_tailscale_probe_disabled_in_env(lookup(&[
            (ISOLATED_PROFILE_ENV, "0"),
            (NO_TAILSCALE_PROBE_ENV, "1"),
        ])));
    }

    #[test]
    fn isolated_and_fresh_profiles_skip_host_tailscaled_probe_while_enabled_profiles_discover_devices()
     {
        use std::sync::atomic::AtomicUsize;

        let mock_status_json = br#"{
            "BackendState": "Running",
            "Self": {
                "DNSName": "laptop.tail1ea20e.ts.net.",
                "HostName": "laptop",
                "TailscaleIPs": ["100.98.93.10"],
                "UserID": 42
            },
            "CurrentTailnet": { "Name": "jan.github" },
            "User": { "42": { "LoginName": "jan@github", "DisplayName": "Jan" } },
            "Peer": {
                "node-workstation": {
                    "DNSName": "nixos.tail1ea20e.ts.net.",
                    "HostName": "nixos",
                    "OS": "linux",
                    "Online": true,
                    "UserID": 42
                }
            }
        }"#;
        let sample_status = parse_status(mock_status_json).expect("valid mock status");
        let make_probe = |counter: &Arc<AtomicUsize>, st: &TailscaleStatus| {
            let counter = Arc::clone(counter);
            let st = st.clone();
            move || {
                counter.fetch_add(1, Ordering::SeqCst);
                let dto = tailscale_status_to_dto(&st);
                (Some(st), dto)
            }
        };

        let dir = tempfile::tempdir().unwrap();
        let state_path = dir.path().join("shell-state.json");
        let runtime = AcpAgentsRuntime::with_paths(
            Some(state_path.clone()),
            Some(dir.path().join("secret-drops")),
            Some(dir.path().join("cache")),
        );

        // 1. Fresh unenabled profile -> status MUST NOT probe host tailscaled.
        let calls = Arc::new(AtomicUsize::new(0));
        let fresh = execute_acp_devices_manage(
            &runtime,
            None,
            "status",
            None,
            None,
            None,
            false,
            make_probe(&calls, &sample_status),
        )
        .unwrap();
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        assert!(!fresh.tailscale.running);
        assert!(fresh.tailscale.tailnet.is_empty());
        assert!(fresh.tailscale.dns_name.is_empty());
        assert!(fresh.tailscale.peers.is_empty());

        // 2. Explicit user inspectOffer on non-isolated profile opts in and probes tailscaled.
        let inspect = execute_acp_devices_manage(
            &runtime,
            None,
            "inspectOffer",
            Some("brulion://pair?url=https%3A%2F%2Fnixos.tail1ea20e.ts.net%3A8790&code=ABCD-EFGH"),
            None,
            None,
            false,
            make_probe(&calls, &sample_status),
        )
        .unwrap();
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert!(inspect.tailscale.running);
        assert_eq!(inspect.tailscale.tailnet, "jan.github");
        assert!(inspect.inspected_offer.as_ref().unwrap().trusted);

        // Subsequent status in the same opted-in session continues probing normally.
        let after_opt_in = execute_acp_devices_manage(
            &runtime,
            None,
            "status",
            None,
            None,
            None,
            false,
            make_probe(&calls, &sample_status),
        )
        .unwrap();
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        assert!(after_opt_in.tailscale.running);

        // 3. Persist a paired device (with Polish diacritics) -> a fresh runtime probes on status.
        let mut persisted = PersistedAcpState::default();
        persisted.acp_devices.push(PersistedAcpDevice {
            id: "dev_pl_1".to_owned(),
            name: "Stacja robocza zażółć".to_owned(),
            host: "nixos.tail1ea20e.ts.net".to_owned(),
            url: "https://nixos.tail1ea20e.ts.net:8790".to_owned(),
            token: "tok_test_123".to_owned(),
            tailnet_trusted: true,
            trust_reason: "a device of jan@github in the tailnet".to_owned(),
            device_kind: "computer".to_owned(),
            agents: vec!["claude".to_owned()],
            paired_at: "2026-12-14T10:00:00Z".to_owned(),
        });
        save_acp_state(&state_path, &persisted).unwrap();

        let reloaded_runtime = AcpAgentsRuntime::with_paths(
            Some(state_path.clone()),
            Some(dir.path().join("secret-drops")),
            Some(dir.path().join("cache")),
        );
        let calls_paired = Arc::new(AtomicUsize::new(0));
        let paired_status = execute_acp_devices_manage(
            &reloaded_runtime,
            None,
            "status",
            None,
            None,
            None,
            false,
            make_probe(&calls_paired, &sample_status),
        )
        .unwrap();
        assert_eq!(calls_paired.load(Ordering::SeqCst), 1);
        assert!(paired_status.tailscale.running);
        assert_eq!(paired_status.tailscale.tailnet, "jan.github");
        assert_eq!(paired_status.devices.len(), 1);
        assert_eq!(paired_status.devices[0].name, "Stacja robocza zażółć");

        // 4. Isolated profile (env_disabled = true) MUST NEVER probe even with paired devices
        //    or explicit inspectOffer.
        let calls_iso = Arc::new(AtomicUsize::new(0));
        let iso_status = execute_acp_devices_manage(
            &reloaded_runtime,
            None,
            "status",
            None,
            None,
            None,
            true,
            make_probe(&calls_iso, &sample_status),
        )
        .unwrap();
        assert_eq!(calls_iso.load(Ordering::SeqCst), 0);
        assert!(!iso_status.tailscale.running);
        assert!(iso_status.tailscale.tailnet.is_empty());

        let iso_inspect = execute_acp_devices_manage(
            &reloaded_runtime,
            None,
            "inspectOffer",
            Some("brulion://pair?url=https%3A%2F%2Fnixos.tail1ea20e.ts.net%3A8790&code=ABCD-EFGH"),
            None,
            None,
            true,
            make_probe(&calls_iso, &sample_status),
        )
        .unwrap();
        assert_eq!(calls_iso.load(Ordering::SeqCst), 0);
        assert!(!iso_inspect.tailscale.running);
        assert!(iso_inspect.tailscale.tailnet.is_empty());
        assert!(!iso_inspect.inspected_offer.as_ref().unwrap().trusted);

        // 5. Removing the last paired device returns the profile to unenabled state (no probe).
        let calls_remove = Arc::new(AtomicUsize::new(0));
        let removed = execute_acp_devices_manage(
            &reloaded_runtime,
            None,
            "remove",
            None,
            Some("dev_pl_1"),
            None,
            false,
            make_probe(&calls_remove, &sample_status),
        )
        .unwrap();
        assert!(removed.ok);
        assert!(removed.devices.is_empty());
        assert_eq!(calls_remove.load(Ordering::SeqCst), 0);
        assert!(!removed.tailscale.running);
        assert!(removed.tailscale.tailnet.is_empty());

        // 6. Synced notebook host offer enables normal Tailscale probing on non-isolated profiles.
        let vault_dir = dir.path().join("vault");
        fs::create_dir_all(vault_dir.join(".brulion")).unwrap();
        let offer_cfg = hostoffer::with_host_offer(
            &QtObject::new(),
            &hostoffer::HostOffer {
                url: "https://nixos.tail1ea20e.ts.net:8790".to_owned(),
                host: "nixos".to_owned(),
                agents: vec![remote::RemoteAgent {
                    id: "claude".to_owned(),
                    name: "Claude".to_owned(),
                    command: String::new(),
                }],
            },
        );
        fs::write(
            vault_dir.join(".brulion").join("config.json"),
            brulion_qtjson::to_json(
                &QtValue::Object(offer_cfg),
                brulion_qtjson::JsonFormat::Indented,
            ),
        )
        .unwrap();
        let calls_offer = Arc::new(AtomicUsize::new(0));
        let with_offer = execute_acp_devices_manage(
            &reloaded_runtime,
            Some(vault_dir.to_str().unwrap()),
            "status",
            None,
            None,
            None,
            false,
            make_probe(&calls_offer, &sample_status),
        )
        .unwrap();
        assert_eq!(calls_offer.load(Ordering::SeqCst), 1);
        assert!(with_offer.tailscale.running);
        assert_eq!(with_offer.notebook_offers.len(), 1);

        // 7. Share status respects both fresh-profile gating and isolated-profile hard block.
        let app = tauri::test::mock_app();
        app.manage(Mutex::new(AppBackend::new()));
        let share_dir = tempfile::tempdir().unwrap();
        let share_state_path = share_dir.path().join("shell-state.json");
        let share_remote_path = share_dir.path().join("acp-remote.json");
        app.manage(AcpAgentsRuntime::with_paths(
            Some(share_state_path),
            Some(share_dir.path().join("secret-drops")),
            Some(share_dir.path().join("cache")),
        ));

        let calls_share_fresh = Arc::new(AtomicUsize::new(0));
        let share_fresh = build_share_status_with(
            app.handle(),
            false,
            make_probe(&calls_share_fresh, &sample_status),
        );
        assert_eq!(calls_share_fresh.load(Ordering::SeqCst), 0);
        assert!(!share_fresh.tailscale_available);
        assert!(share_fresh.tailscale_url.is_none());

        // Add a persisted share client -> non-isolated probes, isolated still skips.
        fs::write(
            &share_remote_path,
            serde_json::json!({
                "format": "brulion-acp-host",
                "version": 1,
                "devices": [{
                    "id": "dev_phone",
                    "name": "Telefon",
                    "tokenHash": "a".repeat(64),
                    "lastUsed": "2026-12-14T10:00:00Z",
                    "scopes": ["see"]
                }]
            })
            .to_string(),
        )
        .unwrap();

        let calls_share_enabled = Arc::new(AtomicUsize::new(0));
        let share_enabled = build_share_status_with(
            app.handle(),
            false,
            make_probe(&calls_share_enabled, &sample_status),
        );
        assert_eq!(calls_share_enabled.load(Ordering::SeqCst), 1);
        assert!(share_enabled.tailscale_available);
        assert_eq!(
            share_enabled.tailscale_url.as_deref(),
            Some("http://laptop.tail1ea20e.ts.net:8790")
        );

        let calls_share_iso = Arc::new(AtomicUsize::new(0));
        let share_iso = build_share_status_with(
            app.handle(),
            true,
            make_probe(&calls_share_iso, &sample_status),
        );
        assert_eq!(calls_share_iso.load(Ordering::SeqCst), 0);
        assert!(!share_iso.tailscale_available);
        assert!(share_iso.tailscale_url.is_none());
    }

    #[test]
    fn tailscale_share_uses_http_for_status_pairing_uri_and_host_offer() {
        let mock_status_json = br#"{
            "BackendState": "Running",
            "Self": {
                "DNSName": "laptop.tail1ea20e.ts.net.",
                "HostName": "laptop",
                "TailscaleIPs": ["100.98.93.10"],
                "UserID": 42
            },
            "CurrentTailnet": { "Name": "jan.github" },
            "User": { "42": { "LoginName": "jan@github", "DisplayName": "Jan" } }
        }"#;
        let sample_status = parse_status(mock_status_json).expect("valid mock status");

        let dir = tempfile::tempdir().unwrap();
        let state_path = dir.path().join("shell-state.json");
        let vault_dir = dir.path().join("vault");
        fs::create_dir_all(vault_dir.join(".brulion")).unwrap();
        fs::write(vault_dir.join(".brulion").join("config.json"), "{}").unwrap();

        let app = tauri::test::mock_app();
        app.manage(Mutex::new(AppBackend::new()));
        app.manage(AcpAgentsRuntime::with_paths(
            Some(state_path),
            Some(dir.path().join("secret-drops")),
            Some(dir.path().join("cache")),
        ));

        {
            let rt = app.state::<AcpAgentsRuntime>();
            let mut host = rt.share_host.lock().unwrap();
            host.port = 8790;
            host.use_tailscale = true;
            host.trust_tailnet = true;
            host.pairing_code = Some("ABCD-EFGH".to_owned());
            host.pairing_expires_at_ms = Some(current_utc_ms() + 600_000);
        }

        let status = build_share_status_with_explicit(app.handle(), false, false, || {
            let dto = tailscale_status_to_dto(&sample_status);
            (Some(sample_status.clone()), dto)
        });
        assert!(status.tailscale_available);
        assert_eq!(
            status.tailscale_url.as_deref(),
            Some("http://laptop.tail1ea20e.ts.net:8790")
        );
        assert_eq!(
            status.pairing_uri.as_deref(),
            Some("brulion://pair?url=http%3A%2F%2Flaptop.tail1ea20e.ts.net%3A8790&code=ABCD-EFGH")
        );
        assert!(status.pairing_qr_svg.is_some());

        // Host offer published into `<vault>/.brulion/config.json` uses `http://` too.
        let discovered = vec![AcpAgentInfoDto {
            id: "claude".to_owned(),
            name: "Claude Code".to_owned(),
            command: "claude".to_owned(),
            args: Vec::new(),
            installed: true,
            resolved_path: Some("/usr/bin/claude".to_owned()),
            protocol: "acp".to_owned(),
            note: None,
        }];
        publish_share_host_offer_to_vault(
            vault_dir.to_str().unwrap(),
            None,
            &status,
            &select_share_agents(&discovered),
        );
        let offers = read_notebook_host_offers(vault_dir.to_str());
        assert_eq!(offers.len(), 1);
        assert_eq!(offers[0].url, "http://laptop.tail1ea20e.ts.net:8790");
    }

    #[test]
    fn shared_command_splits_into_the_same_words() {
        use brulion_cli_serve::acp::host::split_command;

        for words in [
            vec!["/usr/bin/agent"],
            vec!["/opt/my tools/agent", "--flag", "two words", ""],
            vec!["", "", "x"],
            vec![
                "C:\\Program Files\\Agent\\agent.exe",
                "C:\\dir with space\\",
                "C:\\dir\\",
            ],
            vec!["\\\\server\\share\\a b\\", "\\", "\\\\", "\\ \\"],
            vec!["\"", "\"\"", "a\"b", "\"a b\"", "a\" \"b"],
            vec!["\\\"", "\"\\", "a\\\"b c\\\"", "\\\\\"\\\\\" "],
            vec!["{\"key\": \"C:\\\\x y\"}", "a=b;c:d", "'single' $HOME `x`"],
            vec![
                "zażółć gęślą\\",
                "tab\there",
                "line\nbreak",
                "\u{a0}nbsp\u{2003}",
            ],
        ] {
            let line = join_share_command(words.iter().copied());
            assert_eq!(split_command(&line), words, "{line}");
        }
        // Every word of up to five of the characters that matter, beside a neighbour.
        let mut all = vec![String::new()];
        let mut last = all.clone();
        for _ in 0..5 {
            last = last
                .iter()
                .flat_map(|w| ['"', '\\', ' ', 'a'].map(|c| format!("{w}{c}")))
                .collect();
            all.extend(last.iter().cloned());
        }
        for word in &all {
            let words = [word.as_str(), word.as_str(), "z"];
            let line = join_share_command(words.into_iter());
            assert_eq!(split_command(&line), words, "{line}");
        }
    }

    #[cfg(unix)]
    fn write_program(path: &Path) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "#!/bin/sh\n").unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    }

    /// The agents as the server that is given the app's file has them.
    #[cfg(unix)]
    fn served_agents(path: &Path) -> Vec<(String, String, Vec<String>)> {
        use brulion_cli_serve::acp::host::{load_host_agents, split_command};
        use brulion_cli_serve::host::StdStateFs;

        load_host_agents(path.to_str().unwrap(), &[], &StdStateFs::new())
            .expect("the server takes the app's file")
            .into_iter()
            .map(|a| (a.id, a.name, split_command(&a.command)))
            .collect()
    }

    #[cfg(unix)]
    #[test]
    fn every_installed_agent_is_shared_with_its_found_program() {
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("moje programy");
        write_program(&bin.join("claude-agent-acp"));
        write_program(&bin.join("agent"));
        let own = |id: &str, name: &str, command: &str, args: &[&str]| PersistedAcpAgentConfig {
            id: id.to_owned(),
            name: name.to_owned(),
            command: command.to_owned(),
            args: args.iter().map(|a| (*a).to_owned()).collect(),
        };
        let long_id = "a".repeat(64);
        let discovered = discover_agents_in_dirs(
            std::slice::from_ref(&bin),
            &[
                own(
                    "moj",
                    "Mój: a=b",
                    "agent",
                    &["--dir", "C:\\a b\\", "k=\"v\""],
                ),
                own(&long_id, "", "agent", &[]),
                own("brak", "Nie ma", "nie-ma-takiego", &[]),
                own("claude", "Podwójny", "agent", &[]),
                own("zły id", "Zły", "agent", &[]),
            ],
        );
        let shared = select_share_agents(&discovered);
        let file = dir.path().join("agents.json");
        fs::write(&file, serde_json::to_vec(&shared).unwrap()).unwrap();
        let program = |name: &str| bin.join(name).to_string_lossy().into_owned();
        assert_eq!(
            served_agents(&file),
            vec![
                (
                    "claude".to_owned(),
                    "Claude Code".to_owned(),
                    vec![program("claude-agent-acp")]
                ),
                (
                    "moj".to_owned(),
                    "Mój: a=b".to_owned(),
                    vec![
                        program("agent"),
                        "--dir".to_owned(),
                        "C:\\a b\\".to_owned(),
                        "k=\"v\"".to_owned(),
                    ]
                ),
                (long_id.clone(), long_id, vec![program("agent")]),
            ]
        );
    }

    #[cfg(unix)]
    #[test]
    fn running_share_hears_of_agents_that_change() {
        let dir = tempfile::tempdir().unwrap();
        let vault = dir.path().join("vault");
        fs::create_dir_all(vault.join(".brulion")).unwrap();
        let config = vault.join(".brulion").join("config.json");
        fs::write(&config, "{}").unwrap();
        let program = dir.path().join("bin").join("agent");
        write_program(&program);

        let app = tauri::test::mock_app();
        let backend = AppBackend::with_paths(
            Some(dir.path().join("app").join("shell-state.json")),
            Some(vault.clone()),
            Some(dir.path().join("docs")),
        );
        app.manage(Mutex::new(backend));
        app.manage(AcpAgentsRuntime::with_paths(
            Some(dir.path().join("app").join("shell-state.json")),
            Some(dir.path().join("secret-drops")),
            Some(dir.path().join("cache")),
        ));
        let runtime = app.state::<AcpAgentsRuntime>();
        let file = dir
            .path()
            .join("app")
            .join("agent-share")
            .join("agents.json");
        let manage = |action: &str, id: &str| {
            tauri::async_runtime::block_on(acp_agents_manage(
                app.handle().clone(),
                action.to_owned(),
                Some(id.to_owned()),
                Some("Mój".to_owned()),
                Some(program.to_string_lossy().into_owned()),
                Some(vec!["--key".to_owned(), "s3cret".to_owned()]),
            ))
            .expect("manage the agents");
        };
        let is_served = |id: &str| served_agents(&file).iter().any(|(i, ..)| i == id);
        let is_offered = |id: &str| {
            let raw = fs::read_to_string(&config).unwrap();
            assert!(
                !raw.contains("s3cret") && !raw.contains("bin/agent"),
                "{raw}"
            );
            raw.contains(&format!("\"{id}\""))
        };

        // Nothing is written while nothing is shared.
        manage("add", "pierwszy");
        assert!(!file.exists());

        {
            let mut host = runtime.share_host.lock().unwrap();
            host.running = true;
            host.vault_root = Some(vault.to_string_lossy().into_owned());
        }
        manage("add", "drugi");
        assert!(is_served("pierwszy") && is_served("drugi"));
        assert!(is_offered("pierwszy") && is_offered("drugi"));
        assert_eq!(
            fs::metadata(&file).unwrap().permissions().mode() & 0o777,
            0o600
        );
        manage("remove", "drugi");
        assert!(is_served("pierwszy") && !is_served("drugi"));
        assert!(!is_offered("drugi"));

        // An agent whose program went away or came is noticed when the app looks for agents.
        let discover = || {
            tauri::async_runtime::block_on(acp_discover_agents(app.handle().clone()))
                .expect("discover the agents");
        };
        fs::remove_file(&program).unwrap();
        discover();
        assert!(!is_served("pierwszy"));
        write_program(&program);
        discover();
        assert!(is_served("pierwszy"));

        // Another notebook is opened: the offer stays with the one that is served.
        let other = dir.path().join("inny żółw");
        fs::create_dir_all(other.join(".brulion")).unwrap();
        let other_config = other.join(".brulion").join("config.json");
        fs::write(&other_config, "{}").unwrap();
        app.state::<Mutex<AppBackend>>()
            .lock()
            .unwrap()
            .dispatch(
                "vault.open",
                serde_json::json!({ "path": other.to_string_lossy() }),
            )
            .expect("open the other notebook");
        let others = fs::read(&other_config).unwrap();
        manage("add", "trzeci");
        assert!(is_offered("trzeci"));
        assert_eq!(fs::read(&other_config).unwrap(), others);

        // Sharing turned off leaves no commands behind, and no offer.
        tauri::async_runtime::block_on(acp_share_stop(app.handle().clone())).expect("stop");
        assert!(!file.exists());
        assert!(!is_offered("trzeci") && !is_offered("pierwszy"));
        assert_eq!(fs::read(&other_config).unwrap(), others);

        // The app quits while sharing is being turned on: nothing is written after that.
        runtime.end_sharing_on_exit();
        let start = acp_share_start(app.handle().clone(), None, Some(false), Some(false));
        let status = tauri::async_runtime::block_on(start).expect("start");
        assert!(!status.running && !file.exists());
        assert_eq!(fs::read(&other_config).unwrap(), others);
    }

    #[test]
    fn acp_share_configure_persists_across_reloads_and_explicit_probe_unlocks_fresh_profile() {
        use std::sync::atomic::AtomicUsize;

        let mock_status_json = br#"{
            "BackendState": "Running",
            "Self": {
                "DNSName": "nixos.tail1ea20e.ts.net.",
                "HostName": "nixos",
                "TailscaleIPs": ["100.108.227.25"],
                "UserID": 42
            },
            "CurrentTailnet": { "Name": "jan.github" },
            "User": { "42": { "LoginName": "jan@github", "DisplayName": "Jan" } }
        }"#;
        let sample_status = parse_status(mock_status_json).expect("valid mock status");
        let make_probe = |counter: &Arc<AtomicUsize>, st: &TailscaleStatus| {
            let counter = Arc::clone(counter);
            let st = st.clone();
            move || {
                counter.fetch_add(1, Ordering::SeqCst);
                let dto = tailscale_status_to_dto(&st);
                (Some(st), dto)
            }
        };

        let dir = tempfile::tempdir().unwrap();
        let state_path = dir.path().join("shell-state.json");

        let app = tauri::test::mock_app();
        app.manage(Mutex::new(AppBackend::new()));
        app.manage(AcpAgentsRuntime::with_paths(
            Some(state_path.clone()),
            Some(dir.path().join("secret-drops")),
            Some(dir.path().join("cache")),
        ));

        // 1. Fresh profile with default non-probing status skips tailscaled probe.
        let calls = Arc::new(AtomicUsize::new(0));
        let fresh = build_share_status_with_explicit(
            app.handle(),
            false,
            false,
            make_probe(&calls, &sample_status),
        );
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        assert!(!fresh.tailscale_available);
        assert!(fresh.tailscale_url.is_none());

        // 2. Isolated profile (env_disabled=true) skips even when explicit_probe=true.
        let iso_calls = Arc::new(AtomicUsize::new(0));
        let iso = build_share_status_with_explicit(
            app.handle(),
            true,
            true,
            make_probe(&iso_calls, &sample_status),
        );
        assert_eq!(iso_calls.load(Ordering::SeqCst), 0);
        assert!(!iso.tailscale_available);

        // 3. Explicit user request on non-isolated fresh profile probes tailscaled and opts in.
        let explicit = build_share_status_with_explicit(
            app.handle(),
            false,
            true,
            make_probe(&calls, &sample_status),
        );
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert!(explicit.tailscale_available);
        assert_eq!(
            explicit.tailscale_url.as_deref(),
            Some("http://nixos.tail1ea20e.ts.net:8790")
        );

        // Subsequent non-explicit status in the same session remains opted in.
        let followup = build_share_status_with_explicit(
            app.handle(),
            false,
            false,
            make_probe(&calls, &sample_status),
        );
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        assert!(followup.tailscale_available);

        // 4. `acp_share_configure` persists port, use_tailscale, and trust_tailnet to disk.
        let configured = tauri::async_runtime::block_on(acp_share_configure(
            app.handle().clone(),
            Some(8891),
            Some(true),
            Some(false),
        ))
        .expect("acp_share_configure must succeed");
        assert_eq!(configured.port, 8891);
        assert!(configured.use_tailscale);
        assert!(!configured.trust_tailnet);

        // 5. Reloading into a brand-new AcpAgentsRuntime hydrates the persisted share config.
        let reloaded_app = tauri::test::mock_app();
        reloaded_app.manage(Mutex::new(AppBackend::new()));
        reloaded_app.manage(AcpAgentsRuntime::with_paths(
            Some(state_path),
            Some(dir.path().join("secret-drops")),
            Some(dir.path().join("cache")),
        ));
        let reload_calls = Arc::new(AtomicUsize::new(0));
        let reloaded = build_share_status_with_explicit(
            reloaded_app.handle(),
            false,
            false,
            make_probe(&reload_calls, &sample_status),
        );
        assert_eq!(reloaded.port, 8891);
        assert!(reloaded.use_tailscale);
        assert!(!reloaded.trust_tailnet);
        assert_eq!(reload_calls.load(Ordering::SeqCst), 1);
        assert!(reloaded.tailscale_available);
        assert_eq!(
            reloaded.tailscale_url.as_deref(),
            Some("http://nixos.tail1ea20e.ts.net:8891")
        );
    }

    #[test]
    fn notes_mcp_isolation_strictly_gates_vault_server_including_polish_paths() {
        let cli = Path::new("/usr/local/bin/brulion-cli");
        let polish_vault = "/home/janusz/notatki-żółć";

        // Strict isolation: notes_access=false must never attach the vault MCP server.
        assert!(build_local_mcp_servers(Some(cli), Some(polish_vault), false).is_empty());
        assert!(build_local_mcp_servers(Some(cli), Some("/vault"), false).is_empty());

        // notes_access=true attaches brulion-cli mcp --vault <root> preserving Unicode paths.
        let attached = build_local_mcp_servers(Some(cli), Some(polish_vault), true);
        assert_eq!(attached.len(), 1);
        assert_eq!(attached[0].name, "brulion");
        assert_eq!(attached[0].command, "/usr/local/bin/brulion-cli");
        assert_eq!(attached[0].args, vec!["mcp", "--vault", polish_vault]);
        assert!(attached[0].env.is_empty());

        // Missing CLI or empty/blank vault returns empty even when notes_access=true.
        assert!(build_local_mcp_servers(None, Some(polish_vault), true).is_empty());
        assert!(build_local_mcp_servers(Some(cli), None, true).is_empty());
        assert!(build_local_mcp_servers(Some(cli), Some("   "), true).is_empty());
    }

    #[test]
    fn custom_agents_manage_crud_persistence_validation_and_polish_names() {
        let dir = tempfile::tempdir().unwrap();
        let state_path = dir.path().join("shell-state.json");
        let bin_dir = dir.path().join("bin");
        fs::create_dir_all(&bin_dir).unwrap();
        let exec_path = bin_dir.join("my-custom-acp");
        fs::write(&exec_path, "#!/bin/sh\nexit 0\n").unwrap();
        #[cfg(unix)]
        fs::set_permissions(&exec_path, fs::Permissions::from_mode(0o755)).unwrap();

        let runtime = AcpAgentsRuntime::with_paths(Some(state_path.clone()), None, None);

        // Initial list contains built-ins and no custom agents.
        let initial = runtime
            .manage_custom_agents_in_dirs(
                std::slice::from_ref(&bin_dir),
                "list",
                None,
                None,
                None,
                None,
            )
            .expect("list");
        assert!(initial.custom_agents.is_empty());
        assert!(initial.agents.iter().any(|a| a.id == "antigravity"));
        assert!(initial.agents.iter().any(|a| a.id == "claude"));

        // Reject invalid IDs, built-in overwrites, empty/malformed commands, and NUL bytes.
        assert!(
            runtime
                .manage_custom_agents_in_dirs(
                    std::slice::from_ref(&bin_dir),
                    "add",
                    Some("".to_owned()),
                    Some("Empty".to_owned()),
                    Some("my-custom-acp".to_owned()),
                    None,
                )
                .is_err()
        );
        assert!(
            runtime
                .manage_custom_agents_in_dirs(
                    std::slice::from_ref(&bin_dir),
                    "add",
                    Some("Bad ID!".to_owned()),
                    Some("Bad".to_owned()),
                    Some("my-custom-acp".to_owned()),
                    None,
                )
                .is_err()
        );
        for builtin in ["antigravity", "claude", "codex", "gemini", "opencode"] {
            assert!(
                runtime
                    .manage_custom_agents_in_dirs(
                        std::slice::from_ref(&bin_dir),
                        "add",
                        Some(builtin.to_owned()),
                        Some("Override".to_owned()),
                        Some("my-custom-acp".to_owned()),
                        None,
                    )
                    .is_err()
            );
        }
        assert!(
            runtime
                .manage_custom_agents_in_dirs(
                    std::slice::from_ref(&bin_dir),
                    "add",
                    Some("unclosed".to_owned()),
                    None,
                    Some("my-custom-acp 'unclosed".to_owned()),
                    None,
                )
                .is_err()
        );
        assert!(
            runtime
                .manage_custom_agents_in_dirs(
                    std::slice::from_ref(&bin_dir),
                    "add",
                    Some("nul-cmd".to_owned()),
                    None,
                    Some("my-custom-acp\0--acp".to_owned()),
                    None,
                )
                .is_err()
        );
        assert!(
            runtime
                .manage_custom_agents_in_dirs(
                    std::slice::from_ref(&bin_dir),
                    "add",
                    Some("nul-arg".to_owned()),
                    None,
                    Some("my-custom-acp".to_owned()),
                    Some(vec!["--flag\0bad".to_owned()]),
                )
                .is_err()
        );
        assert!(
            runtime
                .manage_custom_agents_in_dirs(
                    std::slice::from_ref(&bin_dir),
                    "add",
                    Some("empty-cmd".to_owned()),
                    None,
                    Some("   ".to_owned()),
                    None,
                )
                .is_err()
        );

        // Add valid custom agent with Polish display name.
        let added = runtime
            .manage_custom_agents_in_dirs(
                std::slice::from_ref(&bin_dir),
                "add",
                Some("moj-agent".to_owned()),
                Some("Mój agent żółć".to_owned()),
                Some("my-custom-acp --stdio".to_owned()),
                Some(vec!["--mode".to_owned(), "acp".to_owned()]),
            )
            .expect("add custom agent");
        assert_eq!(added.custom_agents.len(), 1);
        assert_eq!(added.custom_agents[0].id, "moj-agent");
        assert_eq!(added.custom_agents[0].name, "Mój agent żółć");
        let discovered = added
            .agents
            .iter()
            .find(|a| a.id == "moj-agent")
            .expect("custom agent discovered");
        assert!(discovered.installed);
        assert_eq!(discovered.name, "Mój agent żółć");
        assert_eq!(discovered.args, vec!["--stdio", "--mode", "acp"]);

        // Reject duplicate custom agent ID.
        assert!(
            runtime
                .manage_custom_agents_in_dirs(
                    std::slice::from_ref(&bin_dir),
                    "add",
                    Some("moj-agent".to_owned()),
                    Some("Dup".to_owned()),
                    Some("my-custom-acp".to_owned()),
                    None,
                )
                .is_err()
        );

        // Reload from disk and verify persistence.
        let reloaded = AcpAgentsRuntime::with_paths(Some(state_path.clone()), None, None);
        let listed = reloaded
            .manage_custom_agents_in_dirs(
                std::slice::from_ref(&bin_dir),
                "list",
                None,
                None,
                None,
                None,
            )
            .expect("reloaded list");
        assert_eq!(listed.custom_agents.len(), 1);
        assert_eq!(listed.custom_agents[0].name, "Mój agent żółć");

        // Reject removing built-in or unknown custom agents, and unsupported actions.
        assert!(
            reloaded
                .manage_custom_agents_in_dirs(
                    std::slice::from_ref(&bin_dir),
                    "remove",
                    Some("claude".to_owned()),
                    None,
                    None,
                    None,
                )
                .is_err()
        );
        assert!(
            reloaded
                .manage_custom_agents_in_dirs(
                    std::slice::from_ref(&bin_dir),
                    "remove",
                    Some("missing".to_owned()),
                    None,
                    None,
                    None,
                )
                .is_err()
        );
        assert!(
            reloaded
                .manage_custom_agents_in_dirs(
                    std::slice::from_ref(&bin_dir),
                    "explode",
                    None,
                    None,
                    None,
                    None,
                )
                .is_err()
        );

        // Remove persisted custom agent and verify it stays gone after reload.
        let removed = reloaded
            .manage_custom_agents_in_dirs(
                std::slice::from_ref(&bin_dir),
                "remove",
                Some("moj-agent".to_owned()),
                None,
                None,
                None,
            )
            .expect("remove custom agent");
        assert!(removed.custom_agents.is_empty());
        let reloaded2 = AcpAgentsRuntime::with_paths(Some(state_path), None, None);
        let listed2 = reloaded2
            .manage_custom_agents_in_dirs(
                std::slice::from_ref(&bin_dir),
                "list",
                None,
                None,
                None,
                None,
            )
            .expect("reloaded2 list");
        assert!(listed2.custom_agents.is_empty());
    }

    #[test]
    fn turn_input_resume_initial_config_and_first_prompt_context_handoff() {
        let mut init_cfg = BTreeMap::new();
        init_cfg.insert("model".to_owned(), "gemini-2.5-pro".to_owned());
        init_cfg.insert("  ".to_owned(), "ignored".to_owned());
        let open = build_open_turn_input("/repo", &[], Some("  sess_resume_1  "), &init_cfg);
        assert_eq!(open.resume, "sess_resume_1");
        assert_eq!(
            open.config.get("model"),
            Some(&QtValue::from("gemini-2.5-pro"))
        );
        assert_eq!(open.config.len(), 1);

        // While opening (`session_already_open == false`), prefix goes ONLY in first_prompt.
        let before_open = build_prompt_turn_input(
            "/repo",
            &[],
            false,
            false,
            Some("sess_resume_1"),
            Some("Handoff: zażółć gęślą jaźń"),
            &init_cfg,
            "t1",
            "User prompt",
            &[],
            Vec::new(),
            Some("plan"),
        );
        assert_eq!(before_open.resume, "sess_resume_1");
        assert_eq!(before_open.first_prompt.len(), 2);
        assert_eq!(
            before_open.first_prompt[0].text,
            "Handoff: zażółć gęślą jaźń"
        );
        assert_eq!(before_open.first_prompt[1].text, "User prompt");
        assert_eq!(before_open.prompt.len(), 1);
        assert_eq!(before_open.prompt[0].text, "User prompt");
        assert_eq!(before_open.config.get("mode"), Some(&QtValue::from("plan")));

        // After open on a fresh session, wire prompt carries prefix so Client::send_prompt sends it.
        let after_open_fresh = build_prompt_turn_input(
            "/repo",
            &[],
            true,
            false,
            Some("sess_ignored"),
            Some("Handoff: zażółć gęślą jaźń"),
            &BTreeMap::new(),
            "t2",
            "User prompt",
            &[],
            Vec::new(),
            None,
        );
        assert!(after_open_fresh.resume.is_empty());
        assert_eq!(after_open_fresh.prompt.len(), 2);
        assert_eq!(
            after_open_fresh.prompt[0].text,
            "Handoff: zażółć gęślą jaźń"
        );
        assert_eq!(after_open_fresh.prompt[1].text, "User prompt");

        // After open on a resumed session, wire prompt stays clean (history already lives in session).
        let after_open_resumed = build_prompt_turn_input(
            "/repo",
            &[],
            true,
            true,
            Some("sess_resume_1"),
            Some("Handoff ignored on resumed"),
            &BTreeMap::new(),
            "t3",
            "Follow up",
            &[],
            Vec::new(),
            None,
        );
        assert_eq!(after_open_resumed.prompt.len(), 1);
        assert_eq!(after_open_resumed.prompt[0].text, "Follow up");

        // Boolean options preserved across restarts merge as QtValue::Bool without overwriting strings.
        let mut cfg = open.config.clone();
        let mut bools = BTreeMap::new();
        bools.insert("thinking".to_owned(), true);
        bools.insert("auto_approve".to_owned(), false);
        bools.insert("model".to_owned(), true); // must not clobber string "model"
        bools.insert("  ".to_owned(), true); // ignored blank key
        apply_bool_config(&mut cfg, &bools);
        assert_eq!(cfg.get("thinking"), Some(&QtValue::Bool(true)));
        assert_eq!(cfg.get("auto_approve"), Some(&QtValue::Bool(false)));
        assert_eq!(cfg.get("model"), Some(&QtValue::from("gemini-2.5-pro")));
        assert!(!cfg.contains_key("  "));
    }

    #[cfg(unix)]
    #[test]
    fn a_prompt_links_the_project_files_it_names() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("mój projekt");
        fs::create_dir_all(folder.join("docs")).unwrap();
        fs::write(folder.join("docs/żółw a.md"), "x").unwrap();
        let folder = folder.to_string_lossy().into_owned();

        let prompt = "Popraw @\"docs/żółw a.md\" i @docs/brak.md";
        let links = mentioned_file_blocks(&folder, prompt);
        assert_eq!(links.len(), 1);
        assert_eq!(links[0].name, "żółw a.md");
        assert!(
            links[0]
                .uri
                .ends_with("/m%C3%B3j%20projekt/docs/%C5%BC%C3%B3%C5%82w%20a.md"),
            "{}",
            links[0].uri
        );

        let input = build_prompt_turn_input(
            &folder,
            &[],
            true,
            true,
            None,
            None,
            &BTreeMap::new(),
            "t1",
            prompt,
            &[],
            links.clone(),
            None,
        );
        assert_eq!(input.prompt[0].text, prompt);
        assert_eq!(input.prompt[1..], links[..]);
        assert_eq!(input.first_prompt, input.prompt);
    }

    #[cfg(unix)]
    #[test]
    fn live_session_option_queue_steer_resume_handoff_and_notes_access_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let cwd = dir.path().join("repo");
        fs::create_dir_all(&cwd).unwrap();
        let log_path = dir.path().join("wire.jsonl");
        let release_path = dir.path().join("release");
        let script_path = dir.path().join("mock-acp.py");

        let script = r#"import json, os, sys, threading, time

log_path = sys.argv[1]
release_path = sys.argv[2]
lock = threading.Lock()
state = {"model": "alpha", "effort": "low", "cancelled": False}

def log(obj):
    with lock:
        with open(log_path, "a", encoding="utf-8") as f:
            f.write(json.dumps(obj, ensure_ascii=False) + "\n")

def send(obj):
    with lock:
        sys.stdout.write(json.dumps(obj, ensure_ascii=False) + "\n")
        sys.stdout.flush()

def config_options():
    return [
        {
            "id": "model",
            "name": "Model",
            "category": "model",
            "type": "select",
            "currentValue": state["model"],
            "options": [
                {"value": "alpha", "name": "Alpha"},
                {"value": "beta", "name": "Beta"},
            ],
        },
        {
            "id": "effort",
            "name": "Effort",
            "category": "thought_level",
            "type": "select",
            "currentValue": state["effort"],
            "options": [
                {"value": "low", "name": "Low"},
                {"value": "high", "name": "High"},
            ],
        },
    ]

def handle_prompt(req_id, params):
    text = " ".join(b.get("text", "") for b in params.get("prompt", []))
    send({
        "jsonrpc": "2.0",
        "method": "session/update",
        "params": {
            "sessionId": params.get("sessionId", "s1"),
            "update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": f"ACK:{text}"}},
        },
    })
    if "HOLD" in text:
        deadline = time.time() + 10.0
        while time.time() < deadline and not state["cancelled"] and not os.path.exists(release_path):
            time.sleep(0.02)
        stop = "cancelled" if state["cancelled"] else "end_turn"
        state["cancelled"] = False
        send({"jsonrpc": "2.0", "id": req_id, "result": {"stopReason": stop}})
    else:
        send({"jsonrpc": "2.0", "id": req_id, "result": {"stopReason": "end_turn"}})

for raw in sys.stdin:
    line = raw.strip()
    if not line:
        continue
    msg = json.loads(line)
    log(msg)
    method = msg.get("method")
    req_id = msg.get("id")
    params = msg.get("params") or {}
    if method == "initialize":
        send({
            "jsonrpc": "2.0",
            "id": req_id,
            "result": {
                "protocolVersion": 1,
                "agentInfo": {"name": "Mock ACP", "version": "1.0.0"},
                "agentCapabilities": {"loadSession": True, "sessionCapabilities": {"resume": {}}},
            },
        })
    elif method == "session/new":
        send({
            "jsonrpc": "2.0",
            "id": req_id,
            "result": {"sessionId": "acp_fresh_żółć", "configOptions": config_options()},
        })
    elif method == "session/resume":
        send({
            "jsonrpc": "2.0",
            "id": req_id,
            "result": {"sessionId": params.get("sessionId", "res_123"), "configOptions": config_options()},
        })
    elif method == "session/set_config_option":
        cid = params.get("configId")
        val = params.get("value")
        if cid in state and isinstance(val, str):
            state[cid] = val
        send({
            "jsonrpc": "2.0",
            "id": req_id,
            "result": {"configOptions": config_options()},
        })
    elif method == "session/prompt":
        state["cancelled"] = False
        threading.Thread(target=handle_prompt, args=(req_id, params), daemon=True).start()
    elif method == "session/cancel":
        state["cancelled"] = True
"#;
        fs::write(&script_path, script).unwrap();

        let state_path = dir.path().join("shell-state.json");
        let runtime = AcpAgentsRuntime::with_paths(Some(state_path), None, None);
        let app = tauri::test::mock_app();
        app.manage(Mutex::new(AppBackend::default()));

        let wait_until = |pred: &dyn Fn() -> bool| {
            let deadline = Instant::now() + Duration::from_secs(5);
            while Instant::now() < deadline {
                if pred() {
                    return true;
                }
                thread::sleep(Duration::from_millis(20));
            }
            false
        };

        // 1. Fresh session with notes_access=false, initial_config, and first_prompt_context handoff.
        let mut initial_config = BTreeMap::new();
        initial_config.insert("model".to_owned(), "beta".to_owned());
        let started = runtime
            .start_session_for_thread(
                app.handle(),
                LocalAcpSessionStartSpec {
                    agent_id: "mock-fresh".to_owned(),
                    working_dir: cwd.to_string_lossy().into_owned(),
                    custom_command: Some("python3".to_owned()),
                    custom_args: Some(vec![
                        script_path.to_string_lossy().into_owned(),
                        log_path.to_string_lossy().into_owned(),
                        release_path.to_string_lossy().into_owned(),
                    ]),
                    notes_access: false,
                    first_prompt_context: Some("Kontekst: zażółć gęślą jaźń".to_owned()),
                    initial_config,
                    ..LocalAcpSessionStartSpec::default()
                },
            )
            .expect("start fresh session");

        assert!(!started.notes_access);
        assert_eq!(
            runtime.session_notes_access(&started.session_id),
            Some(false)
        );
        assert!(wait_until(&|| {
            runtime
                .session_acp_session_id(&started.session_id)
                .as_deref()
                == Some("acp_fresh_żółć")
                && runtime
                    .session_poll_by_id(&started.session_id)
                    .is_some_and(|p| p.status == "ready" && p.session_info.is_some())
        }));

        // Verify initial_config applied model=beta and no vault MCP server was attached.
        let poll_ready = runtime.session_poll_by_id(&started.session_id).unwrap();
        assert!(!poll_ready.notes_access);
        let model_opt = poll_ready
            .session_info
            .as_ref()
            .unwrap()
            .options
            .iter()
            .find(|o| o.id == "model")
            .unwrap();
        assert_eq!(model_opt.current_value, serde_json::json!("beta"));

        // Switch effort option via session_set_option_sync.
        let updated_info = runtime
            .session_set_option_sync(&started.session_id, "effort".to_owned(), "high".to_owned())
            .expect("set option");
        assert!(updated_info.is_some());
        assert!(wait_until(&|| {
            runtime
                .session_poll_by_id(&started.session_id)
                .and_then(|p| p.session_info)
                .and_then(|info| info.options.into_iter().find(|o| o.id == "effort"))
                .is_some_and(|o| o.current_value == serde_json::json!("high"))
        }));

        // First prompt carries handoff context on wire, while UI transcript stays clean.
        runtime
            .session_send_with_mode(&started.session_id, "HOLD first".to_owned(), "prompt")
            .expect("send first prompt");
        assert!(wait_until(&|| {
            runtime
                .session_poll_by_id(&started.session_id)
                .is_some_and(|p| p.status == "working")
        }));
        let working_poll = runtime.session_poll_by_id(&started.session_id).unwrap();
        assert_eq!(
            working_poll.messages.first().map(|m| m.text.as_str()),
            Some("HOLD first")
        );

        // Queue a prompt while turn 1 is in flight.
        let queued = runtime
            .session_queue_sync(&started.session_id, "queued-next".to_owned(), false)
            .expect("queue prompt");
        assert!(queued.ok);
        assert_eq!(queued.queued_prompts, vec!["queued-next"]);
        assert!(!queued.queue_held);

        // Cancel holds the queue; session_resume_queue_sync releases and runs queued-next.
        assert!(runtime.session_cancel(&started.session_id).expect("cancel"));
        let held_poll = runtime.session_poll_by_id(&started.session_id).unwrap();
        assert!(held_poll.queue_held);
        assert_eq!(held_poll.queued_prompts, vec!["queued-next"]);
        assert!(
            runtime
                .session_resume_queue_sync(&started.session_id)
                .expect("resume queue")
        );
        assert!(wait_until(&|| {
            runtime
                .session_poll_by_id(&started.session_id)
                .is_some_and(|p| {
                    p.queued_prompts.is_empty()
                        && !p.queue_held
                        && p.messages.iter().any(|m| m.text == "queued-next")
                })
        }));

        // Steer while a HOLD prompt is running cancels it and dispatches the steer prompt.
        assert!(wait_until(&|| {
            runtime
                .session_poll_by_id(&started.session_id)
                .is_some_and(|p| p.status == "ready")
        }));
        runtime
            .session_send_with_mode(&started.session_id, "HOLD second".to_owned(), "prompt")
            .expect("send second HOLD");
        assert!(wait_until(&|| {
            runtime
                .session_poll_by_id(&started.session_id)
                .is_some_and(|p| p.status == "working")
        }));
        let steered = runtime
            .session_queue_sync(&started.session_id, "steer-now".to_owned(), true)
            .expect("steer prompt");
        assert!(steered.ok);
        assert!(wait_until(&|| {
            runtime
                .session_poll_by_id(&started.session_id)
                .is_some_and(|p| {
                    p.messages.iter().any(|m| m.text == "steer-now")
                        && p.messages
                            .iter()
                            .any(|m| m.role == "assistant" && m.text.contains("ACK:steer-now"))
                })
        }));

        assert!(
            runtime
                .stop_session_sync(&started.session_id)
                .expect("stop")
        );
        assert!(
            !runtime
                .stop_session_sync(&started.session_id)
                .expect("stop again")
        );

        // Verify wire log: no brulion MCP server, handoff context sent ONLY on first prompt.
        let wire = fs::read_to_string(&log_path).expect("read wire log");
        let lines: Vec<serde_json::Value> = wire
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        let new_req = lines
            .iter()
            .find(|v| v.get("method").and_then(|m| m.as_str()) == Some("session/new"))
            .expect("session/new request");
        assert_eq!(
            new_req["params"]["mcpServers"]
                .as_array()
                .map(|a| a.len())
                .unwrap_or(0),
            0
        );
        let prompt_reqs: Vec<&serde_json::Value> = lines
            .iter()
            .filter(|v| v.get("method").and_then(|m| m.as_str()) == Some("session/prompt"))
            .collect();
        assert!(prompt_reqs.len() >= 3);
        let first_wire_text = prompt_reqs[0]["params"]["prompt"].to_string();
        assert!(first_wire_text.contains("Kontekst: zażółć gęślą jaźń"));
        assert!(first_wire_text.contains("HOLD first"));
        let second_wire_text = prompt_reqs[1]["params"]["prompt"].to_string();
        assert!(!second_wire_text.contains("Kontekst: zażółć gęślą jaźń"));
        assert!(second_wire_text.contains("queued-next"));

        // 2. Verify resume_acp_session_id sends session/resume over the wire.
        let log_resume = dir.path().join("wire-resume.jsonl");
        let resumed = runtime
            .start_session_for_thread(
                app.handle(),
                LocalAcpSessionStartSpec {
                    agent_id: "mock-resume".to_owned(),
                    working_dir: cwd.to_string_lossy().into_owned(),
                    custom_command: Some("python3".to_owned()),
                    custom_args: Some(vec![
                        script_path.to_string_lossy().into_owned(),
                        log_resume.to_string_lossy().into_owned(),
                        release_path.to_string_lossy().into_owned(),
                    ]),
                    notes_access: false,
                    resume_acp_session_id: Some("res_123".to_owned()),
                    ..LocalAcpSessionStartSpec::default()
                },
            )
            .expect("start resumed session");
        assert!(wait_until(&|| {
            runtime
                .session_acp_session_id(&resumed.session_id)
                .as_deref()
                == Some("res_123")
        }));
        let resume_wire = fs::read_to_string(&log_resume).expect("read resume wire log");
        assert!(resume_wire.contains("\"session/resume\""));
        assert!(resume_wire.contains("\"res_123\""));
        assert!(
            runtime
                .stop_session_sync(&resumed.session_id)
                .expect("stop resumed")
        );
    }

    #[test]
    fn remote_session_meta_carries_code_project_worktree_branch_and_notes_access() {
        // 1. Code project with worktree + branch and notes_access=false
        let meta = build_remote_session_meta(
            "Spiżarnia",
            "/srv/worktrees/spizarnia/feat-zolw",
            "brulion/feat-zolw",
            false,
        );
        assert_eq!(meta.value("brulion/notes"), &QtValue::Bool(false));
        let code = CodeSession::from_json(meta.value(CODE_META_KEY)).expect("brulion/code present");
        assert_eq!(code.project, project_slug("Spiżarnia"));
        assert_eq!(code.worktree, "/srv/worktrees/spizarnia/feat-zolw");
        assert_eq!(code.branch, "brulion/feat-zolw");

        // 2. Code project with notes_access=true keeps both brulion/code and brulion/notes=true
        let meta_with_notes = build_remote_session_meta("brulion", "", "main", true);
        assert_eq!(meta_with_notes.value("brulion/notes"), &QtValue::Bool(true));
        let code2 = CodeSession::from_json(meta_with_notes.value(CODE_META_KEY)).expect("code");
        assert_eq!(code2.project, "brulion");
        assert!(code2.worktree.is_empty());
        assert_eq!(code2.branch, "main");

        // 3. Scratch project encodes SCRATCH_PROJECT with valid thread name
        let scratch =
            build_remote_session_meta("scratch", "/tmp/scratch/2026-12-20-test", "", false);
        let code_scratch =
            CodeSession::from_json(scratch.value(CODE_META_KEY)).expect("scratch code");
        assert!(code_scratch.is_scratch());
        assert_eq!(code_scratch.thread, "2026-12-20-test");

        // 4. Notes labels omit brulion/code while preserving explicit notes_access
        for label in ["", "Notes", "Notatki", "Notizen"] {
            let notes_meta = build_remote_session_meta(label, "", "", true);
            assert!(!notes_meta.contains_key(CODE_META_KEY), "label={label}");
            assert_eq!(notes_meta.value("brulion/notes"), &QtValue::Bool(true));
        }
    }

    #[test]
    fn write_vault_config_atomic_skips_unchanged_and_replaces_when_changed() {
        let dir = tempfile::tempdir().unwrap();
        let cfg_dir = dir.path().join(".brulion");
        fs::create_dir_all(&cfg_dir).unwrap();
        let cfg_path = cfg_dir.join("config.json");
        let initial = br#"{"language": "pl"}"#;
        fs::write(&cfg_path, initial).unwrap();
        let QtValue::Object(obj) = parse_qtjson(initial).unwrap() else {
            panic!("expected object");
        };

        // Unchanged object must not rewrite the file (exact bytes remain intact, no temp files).
        write_vault_config_atomic_if_changed(&cfg_path, &obj, initial, &obj);
        assert_eq!(fs::read(&cfg_path).unwrap(), initial);

        // Changed object atomically writes new content and leaves no .brulion-tmp-* leftovers.
        let mut updated = obj.clone();
        updated.insert("theme", QtValue::from("dark"));
        write_vault_config_atomic_if_changed(&cfg_path, &obj, initial, &updated);
        let written = fs::read(&cfg_path).unwrap();
        let QtValue::Object(parsed) = parse_qtjson(&written).unwrap() else {
            panic!("expected object");
        };
        assert_eq!(parsed.value("theme").to_qstring(), "dark");
        let leftovers: Vec<_> = fs::read_dir(&cfg_dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().contains(".brulion-tmp-"))
            .collect();
        assert!(leftovers.is_empty(), "temp file leaked: {leftovers:?}");
    }

    #[test]
    fn keep_conversations_on_exit_ends_partial_answers_and_flushes_waiting_prompts() {
        let dir = tempfile::tempdir().unwrap();
        let vault_a = dir.path().join("vault-a");
        let vault_b = dir.path().join("vault-b");
        fs::create_dir_all(&vault_a).unwrap();
        fs::create_dir_all(&vault_b).unwrap();

        let backend = AppBackend::with_shell_config(
            Arc::new(brulion_vault::StdFs::new()),
            Arc::new(crate::backend::SystemHostClock::new()),
            brulion_app_shell::ShellConfig {
                platform: brulion_app_shell::PlatformKind::Linux,
                language: brulion_app_shell::UiLanguage::Pl,
                vault_path: Some(vault_a.to_string_lossy().into_owned()),
                ..brulion_app_shell::ShellConfig::default()
            },
            None,
        );
        let runtime = AcpAgentsRuntime::with_paths(None, None, None);
        let app = tauri::test::mock_app();
        app.manage(Mutex::new(backend));
        app.manage(runtime);
        let handle = app.handle().clone();

        // Create thread in vault A, link a live session with streaming partial + queued prompts.
        let created = {
            let state = handle.state::<Mutex<AppBackend>>();
            let mut b = state.lock().unwrap();
            b.dispatch(
                "agents.recordTurn",
                serde_json::json!({
                    "threadId": "exit-thread-1",
                    "userMessage": "Start wątku",
                }),
            )
            .unwrap()
        };
        let thread_id = created["thread"]["id"].as_str().unwrap().to_owned();
        let session_id = "acp_exit_test_1";
        crate::remote_threads::register_test_acp_link(&handle, session_id, &thread_id);
        handle.state::<AcpAgentsRuntime>().insert_test_session(
            session_id,
            "working",
            "",
            vec![AcpMessageDto {
                id: "m_stream".to_owned(),
                role: "assistant".to_owned(),
                text: "Częściowa odpowiedź — żółć".to_owned(),
                thoughts: None,
                status: Some("streaming".to_owned()),
                turn_id: Some("t1".to_owned()),
                timestamp_ms: 1_700_000_010_000,
            }],
            vec![
                "Pierwsza w kolejce — ąćęłńóśźż".to_owned(),
                "Druga w kolejce".to_owned(),
            ],
            None,
        );

        // Switch to vault B before quitting.
        {
            let state = handle.state::<Mutex<AppBackend>>();
            let mut b = state.lock().unwrap();
            b.dispatch(
                "vault.open",
                serde_json::json!({ "path": vault_b.to_string_lossy() }),
            )
            .unwrap();
        }

        handle
            .state::<AcpAgentsRuntime>()
            .keep_conversations_on_exit(&handle);

        // Snapshot was finalized (queue drained, streaming marked done).
        let poll = handle
            .state::<AcpAgentsRuntime>()
            .session_poll_by_id(session_id)
            .unwrap();
        assert!(poll.queued_prompts.is_empty());
        assert!(
            poll.messages
                .iter()
                .all(|m| m.status.as_deref() != Some("streaming"))
        );

        // Reload vault A in a fresh backend and verify all messages persisted in order.
        let mut fresh = AppBackend::with_shell_config(
            Arc::new(brulion_vault::StdFs::new()),
            Arc::new(crate::backend::SystemHostClock::new()),
            brulion_app_shell::ShellConfig {
                platform: brulion_app_shell::PlatformKind::Linux,
                language: brulion_app_shell::UiLanguage::Pl,
                vault_path: Some(vault_a.to_string_lossy().into_owned()),
                ..brulion_app_shell::ShellConfig::default()
            },
            None,
        );
        let list = fresh
            .dispatch("agents.list", serde_json::json!({}))
            .unwrap();
        let threads: Vec<brulion_app_shell::AgentThread> =
            serde_json::from_value(list["threads"].clone()).unwrap();
        assert_eq!(threads.len(), 1);
        let texts: Vec<&str> = threads[0]
            .messages
            .iter()
            .map(|m| m.text.as_str())
            .collect();
        assert_eq!(
            texts,
            vec![
                "Start wątku",
                "Częściowa odpowiedź — żółć",
                "Pierwsza w kolejce — ąćęłńóśźż",
                "Druga w kolejce",
            ]
        );
    }

    #[test]
    fn p3_fault1_external_permission_answer_emits_tool_approval_resolved_event() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let finish_file = tmp.path().join("finish_turn");
        let script_path = tmp.path().join("perm_agent.py");
        let script = r#"import json, os, sys, threading, time
finish_file = sys.argv[1]
lock = threading.Lock()
def send(msg):
    with lock:
        sys.stdout.write(json.dumps({"jsonrpc": "2.0", **msg}, ensure_ascii=False) + "\n")
        sys.stdout.flush()
answered = threading.Event()
def run_turn(req_id):
    send({
        "id": 9001,
        "method": "session/request_permission",
        "params": {
            "sessionId": "perm-s1",
            "toolCall": {
                "toolCallId": "tc-1",
                "title": "Uruchom test: zażółć gęślą jaźń",
                "kind": "command",
            },
            "options": [
                {"optionId": "allow_once", "name": "Allow once", "kind": "allow_once"},
                {"optionId": "reject_once", "name": "Reject", "kind": "reject_once"},
            ],
        },
    })
    answered.wait(timeout=5.0)
    while not os.path.exists(finish_file):
        time.sleep(0.01)
    send({"id": req_id, "result": {"stopReason": "end_turn"}})
for line in sys.stdin:
    req = json.loads(line)
    req_id, method = req.get("id"), req.get("method", "")
    if req_id == 9001 and "result" in req:
        answered.set()
        continue
    if method == "initialize":
        send({"id": req_id, "result": {"protocolVersion": 1, "agentInfo": {"name": "Perm", "version": "1.0"}, "agentCapabilities": {}}})
    elif method == "session/new":
        send({"id": req_id, "result": {"sessionId": "perm-s1"}})
    elif method == "session/prompt":
        threading.Thread(target=run_turn, args=(req_id,), daemon=True).start()
"#;
        std::fs::write(&script_path, script).unwrap();

        let runtime = AcpAgentsRuntime::with_paths(Some(tmp.path().join("state.json")), None, None);
        runtime
            .manage_custom_agents(
                "add",
                Some("perm-agent".to_owned()),
                Some("Perm Agent".to_owned()),
                Some("python3".to_owned()),
                Some(vec![
                    script_path.to_string_lossy().into_owned(),
                    finish_file.to_string_lossy().into_owned(),
                ]),
            )
            .expect("register perm agent");

        let app = tauri::test::mock_app();
        app.manage(Mutex::new(AppBackend::default()));
        let started = runtime
            .start_session_for_thread(
                app.handle(),
                LocalAcpSessionStartSpec {
                    agent_id: "perm-agent".to_owned(),
                    working_dir: tmp.path().to_string_lossy().into_owned(),
                    project: String::new(),
                    branch: String::new(),
                    notes_access: false,
                    resume_acp_session_id: None,
                    first_prompt_context: None,
                    initial_config: BTreeMap::new(),
                    initial_bool_config: BTreeMap::new(),
                    target_device_id: None,
                    custom_command: None,
                    custom_args: None,
                },
            )
            .expect("start session");

        runtime
            .session_send_with_mode(&started.session_id, "Sprawdź ąćęłńóśźż".to_owned(), "")
            .expect("send prompt");

        let deadline = Instant::now() + Duration::from_secs(5);
        let perm_id = loop {
            if let Some(p) = runtime
                .session_poll_by_id(&started.session_id)
                .and_then(|poll| poll.pending_approvals.into_iter().next())
            {
                break p.request_id;
            }
            assert!(
                Instant::now() < deadline,
                "timed out waiting for permission"
            );
            thread::sleep(Duration::from_millis(15));
        };

        // External answer (phone / CLI path via session_answer_by_option) while turn is still running.
        assert!(
            runtime
                .session_answer_by_option(&started.session_id, "allow")
                .expect("answer permission")
        );

        let poll = runtime
            .session_poll_by_id(&started.session_id)
            .expect("poll after answer");
        assert!(poll.pending_approvals.is_empty());
        assert_eq!(poll.status, "working");
        assert!(
            poll.events.iter().any(|ev| {
                ev.kind == "toolApprovalResolved"
                    && ev.status.as_deref() == Some("working")
                    && ev
                        .approval
                        .as_ref()
                        .is_some_and(|a| a.request_id == perm_id)
            }),
            "expected toolApprovalResolved event for {perm_id}, got: {:?}",
            poll.events
                .iter()
                .map(|e| (
                    &e.kind,
                    &e.status,
                    e.approval.as_ref().map(|a| &a.request_id)
                ))
                .collect::<Vec<_>>()
        );

        std::fs::write(&finish_file, "").unwrap();
        let _ = runtime.stop_session_sync(&started.session_id);
    }

    #[test]
    fn p3_fault3_prompt_sent_while_turn_running_joins_queue_instead_of_refusing() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let finish_file = tmp.path().join("finish_hold");
        let script_path = tmp.path().join("hold_agent.py");
        let script = r#"import json, os, sys, threading, time
finish_file = sys.argv[1]
lock = threading.Lock()
def send(msg):
    with lock:
        sys.stdout.write(json.dumps({"jsonrpc": "2.0", **msg}, ensure_ascii=False) + "\n")
        sys.stdout.flush()
def say(text):
    send({"method": "session/update", "params": {"sessionId": "hold-s1", "update": {
        "sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": text}}}})
def hold(req_id):
    while not os.path.exists(finish_file):
        time.sleep(0.01)
    say("DONE-1")
    send({"id": req_id, "result": {"stopReason": "end_turn"}})
for line in sys.stdin:
    req = json.loads(line)
    req_id, method, params = req.get("id"), req.get("method", ""), req.get("params") or {}
    if method == "initialize":
        send({"id": req_id, "result": {"protocolVersion": 1, "agentInfo": {"name": "Hold", "version": "1.0"}, "agentCapabilities": {}}})
    elif method == "session/new":
        send({"id": req_id, "result": {"sessionId": "hold-s1"}})
    elif method == "session/prompt":
        text = params["prompt"][-1]["text"]
        if text.startswith("HOLD"):
            threading.Thread(target=hold, args=(req_id,), daemon=True).start()
        else:
            say("ACK:" + text)
            send({"id": req_id, "result": {"stopReason": "end_turn"}})
"#;
        std::fs::write(&script_path, script).unwrap();

        let runtime = AcpAgentsRuntime::with_paths(Some(tmp.path().join("state.json")), None, None);
        runtime
            .manage_custom_agents(
                "add",
                Some("hold-agent".to_owned()),
                Some("Hold Agent".to_owned()),
                Some("python3".to_owned()),
                Some(vec![
                    script_path.to_string_lossy().into_owned(),
                    finish_file.to_string_lossy().into_owned(),
                ]),
            )
            .expect("register hold agent");

        let app = tauri::test::mock_app();
        app.manage(Mutex::new(AppBackend::default()));
        let started = runtime
            .start_session_for_thread(
                app.handle(),
                LocalAcpSessionStartSpec {
                    agent_id: "hold-agent".to_owned(),
                    working_dir: tmp.path().to_string_lossy().into_owned(),
                    project: String::new(),
                    branch: String::new(),
                    notes_access: false,
                    resume_acp_session_id: None,
                    first_prompt_context: None,
                    initial_config: BTreeMap::new(),
                    initial_bool_config: BTreeMap::new(),
                    target_device_id: None,
                    custom_command: None,
                    custom_args: None,
                },
            )
            .expect("start session");

        runtime
            .session_send_with_mode(&started.session_id, "HOLD pierwsza".to_owned(), "")
            .expect("start first turn");

        let followup = "Kolejna — zażółć gęślą jaźń";
        // Sending with default mode ("") while a turn is already running must join the queue
        // rather than failing with "A turn is already in progress in this ACP session".
        runtime
            .session_send_with_mode(&started.session_id, followup.to_owned(), "")
            .expect("follow-up must join the queue instead of refusing");

        let poll = runtime.session_poll_by_id(&started.session_id).unwrap();
        assert_eq!(poll.queued_prompts, vec![followup]);

        // Once turn 1 finishes, the queued follow-up runs and completes automatically.
        std::fs::write(&finish_file, "").unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            if runtime
                .session_poll_by_id(&started.session_id)
                .is_some_and(|p| {
                    p.messages.iter().any(|m| {
                        m.role == "assistant" && m.text.contains(&format!("ACK:{followup}"))
                    })
                })
            {
                let _ = runtime.stop_session_sync(&started.session_id);
                return;
            }
            thread::sleep(Duration::from_millis(20));
        }
        let _ = runtime.stop_session_sync(&started.session_id);
        panic!("queued follow-up never completed after first turn ended");
    }

    #[test]
    fn p3_fault4_exit_during_turn_end_does_not_lose_next_queued_prompt() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let finish_file = tmp.path().join("finish_turn1");
        let script_path = tmp.path().join("exit_race_agent.py");
        let script = r#"import json, os, sys, threading, time
finish_file = sys.argv[1]
lock = threading.Lock()
def send(msg):
    with lock:
        sys.stdout.write(json.dumps({"jsonrpc": "2.0", **msg}, ensure_ascii=False) + "\n")
        sys.stdout.flush()
def say(text):
    send({"method": "session/update", "params": {"sessionId": "race-s1", "update": {
        "sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": text}}}})
def hold(req_id):
    while not os.path.exists(finish_file):
        time.sleep(0.01)
    say("Koniec pierwszej")
    send({"id": req_id, "result": {"stopReason": "end_turn"}})
for line in sys.stdin:
    req = json.loads(line)
    req_id, method, params = req.get("id"), req.get("method", ""), req.get("params") or {}
    if method == "initialize":
        send({"id": req_id, "result": {"protocolVersion": 1, "agentInfo": {"name": "Race", "version": "1.0"}, "agentCapabilities": {}}})
    elif method == "session/new":
        send({"id": req_id, "result": {"sessionId": "race-s1"}})
    elif method == "session/prompt":
        text = params["prompt"][-1]["text"]
        if text.startswith("HOLD"):
            threading.Thread(target=hold, args=(req_id,), daemon=True).start()
        else:
            say("ACK:" + text)
            send({"id": req_id, "result": {"stopReason": "end_turn"}})
"#;
        std::fs::write(&script_path, script).unwrap();

        let runtime = AcpAgentsRuntime::with_paths(Some(tmp.path().join("state.json")), None, None);
        runtime
            .manage_custom_agents(
                "add",
                Some("race-agent".to_owned()),
                Some("Race Agent".to_owned()),
                Some("python3".to_owned()),
                Some(vec![
                    script_path.to_string_lossy().into_owned(),
                    finish_file.to_string_lossy().into_owned(),
                ]),
            )
            .expect("register race agent");

        let app = tauri::test::mock_app();
        app.manage(Mutex::new(AppBackend::default()));
        let started = runtime
            .start_session_for_thread(
                app.handle(),
                LocalAcpSessionStartSpec {
                    agent_id: "race-agent".to_owned(),
                    working_dir: tmp.path().to_string_lossy().into_owned(),
                    project: String::new(),
                    branch: String::new(),
                    notes_access: false,
                    resume_acp_session_id: None,
                    first_prompt_context: None,
                    initial_config: BTreeMap::new(),
                    initial_bool_config: BTreeMap::new(),
                    target_device_id: None,
                    custom_command: None,
                    custom_args: None,
                },
            )
            .expect("start session");

        runtime
            .session_send_with_mode(&started.session_id, "HOLD pierwsza".to_owned(), "")
            .expect("start turn 1");
        let queued_text = "Wiadomość z kolejki — zażółć gęślą jaźń";
        runtime
            .session_queue_sync(&started.session_id, queued_text.to_owned(), false)
            .expect("queue second prompt");

        // Hold `stdin_writer` so the session worker blocks inside `start_prompt_turn` right after
        // `ClientEvent::Finished` takes `next_queued`, reproducing the exact app-exit window.
        let stdin_arc = runtime
            .session_stdin_writer(&started.session_id)
            .expect("stdin_writer");
        let stdin_guard = stdin_arc.lock().unwrap();

        std::fs::write(&finish_file, "").unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            if runtime
                .session_poll_by_id(&started.session_id)
                .is_some_and(|p| p.events.iter().any(|e| e.kind == "done"))
            {
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
        // Let the worker thread advance from emitting `done` into `next_queued` -> `start_prompt_turn`.
        thread::sleep(Duration::from_millis(80));

        // Simulate app exit right in that moment.
        runtime.end_conversation(&started.session_id);
        let poll_at_exit = runtime
            .session_poll_by_id(&started.session_id)
            .expect("poll at exit");
        let count_at_exit = poll_at_exit
            .messages
            .iter()
            .filter(|m| m.role == "user" && m.text == queued_text)
            .count();
        drop(stdin_guard);
        thread::sleep(Duration::from_millis(60));
        let poll_after_unblock = runtime
            .session_poll_by_id(&started.session_id)
            .expect("poll after unblock");
        let count_after = poll_after_unblock
            .messages
            .iter()
            .filter(|m| m.role == "user" && m.text == queued_text)
            .count();
        let _ = runtime.stop_session_sync(&started.session_id);

        assert_eq!(
            count_at_exit, 1,
            "queued prompt must be preserved in messages when app exits at turn-end (not lost in neither place); messages={:?}, queued={:?}",
            poll_at_exit.messages, poll_at_exit.queued_prompts
        );
        assert_eq!(
            count_after, 1,
            "queued prompt must not be duplicated after unblock; messages={:?}",
            poll_after_unblock.messages
        );
    }
}
