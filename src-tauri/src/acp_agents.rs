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

use std::collections::{BTreeMap, HashMap};
use std::env;
use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, BufReader, Read, Write};
#[cfg(unix)]
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
#[cfg(unix)]
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use brulion_acp::{
    Block, Client, ClientEvent, Failure as AcpFailure, LineSink, PROTOCOL_VERSION, Permission,
    TurnInput, devices, hostoffer, remote,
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

use crate::backend::AppBackend;
use crate::paths::{
    PersistedAcpAgentConfig, PersistedAcpDevice, PersistedAcpState, load_acp_state, save_acp_state,
};
use crate::sync::{build_http_client, execute_http_request};

/// Tauri event name emitted for live ACP session updates (`delta`, `toolApproval`, `status`,
/// `done`, `error`).
pub const ACP_EVENT: &str = "acp.event";

/// Maximum duration `acp_session_start` waits synchronously for the ACP `initialize` +
/// `session/new` handshake before returning `"starting"` and continuing asynchronously.
const STARTUP_HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(4);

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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_device_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_device_name: Option<String>,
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

/// Live event emitted on `"acp.event"` and buffered for `acp_session_poll`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AcpEventDto {
    pub session_id: String,
    /// `"delta" | "toolApproval" | "status" | "done" | "error"`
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
    pub timestamp_ms: i64,
}

/// Response of `acp_session_poll`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AcpSessionPollDto {
    pub session_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub acp_session_id: Option<String>,
    pub agent_id: String,
    pub agent_name: String,
    pub working_dir: String,
    pub status: String,
    pub capabilities: AcpCapabilitiesDto,
    pub messages: Vec<AcpMessageDto>,
    pub pending_approvals: Vec<AcpApprovalRequestDto>,
    pub events: Vec<AcpEventDto>,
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

impl OsSecretFs {
    fn lock_pid_is_stale(path: &str) -> bool {
        let Ok(raw) = fs::read_to_string(path) else {
            return false;
        };
        let Ok(pid) = raw.trim().parse::<u32>() else {
            return false;
        };
        if pid == std::process::id() {
            return false;
        }
        #[cfg(any(target_os = "linux", target_os = "android"))]
        {
            !Path::new(&format!("/proc/{pid}")).exists()
        }
        #[cfg(not(any(target_os = "linux", target_os = "android")))]
        {
            let _ = pid;
            false
        }
    }

    fn create_lock_file(path: &str) -> io::Result<File> {
        let mut opts = OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        opts.mode(0o600);
        let mut file = opts.open(path)?;
        let _ = write!(file, "{}", std::process::id());
        let _ = file.flush();
        Ok(file)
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

    fn try_lock(&mut self, path: &str) -> bool {
        if self.locks.contains_key(path) {
            return false;
        }
        match Self::create_lock_file(path) {
            Ok(file) => {
                self.locks.insert(path.to_owned(), file);
                true
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                if Self::lock_pid_is_stale(path)
                    && fs::remove_file(path).is_ok()
                    && let Ok(file) = Self::create_lock_file(path)
                {
                    self.locks.insert(path.to_owned(), file);
                    return true;
                }
                false
            }
            Err(_) => false,
        }
    }

    fn unlock(&mut self, path: &str) {
        self.locks.remove(path);
        let _ = fs::remove_file(path);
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
}

// ---------------------------------------------------------------------------
// Live ACP Session Runtime (dedicated OS worker thread per session)
// ---------------------------------------------------------------------------

enum SessionMsg {
    StdoutBytes(Vec<u8>),
    StdoutEof(String),
    StderrLine(String),
    Prompt {
        turn_id: String,
        prompt: String,
        mode: Option<String>,
        reply: mpsc::Sender<Result<(), String>>,
    },
    PermissionResponse {
        request_id: String,
        approved: bool,
        option_id: Option<String>,
        reply: mpsc::Sender<Result<(), String>>,
    },
    Stop {
        reply: mpsc::Sender<()>,
    },
}

#[derive(Debug, Clone)]
struct AcpSessionSnapshot {
    session_id: String,
    agent_id: String,
    agent_name: String,
    working_dir: String,
    status: String,
    acp_session_id: String,
    capabilities: AcpCapabilitiesDto,
    messages: Vec<AcpMessageDto>,
    pending_approvals: Vec<AcpApprovalRequestDto>,
    events: Vec<AcpEventDto>,
    last_stderr: Option<String>,
    error: Option<String>,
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

    fn to_poll_dto(&self) -> AcpSessionPollDto {
        AcpSessionPollDto {
            session_id: self.session_id.clone(),
            acp_session_id: (!self.acp_session_id.is_empty()).then(|| self.acp_session_id.clone()),
            agent_id: self.agent_id.clone(),
            agent_name: self.agent_name.clone(),
            working_dir: self.working_dir.clone(),
            status: self.status.clone(),
            capabilities: self.capabilities.clone(),
            messages: self.messages.clone(),
            pending_approvals: self.pending_approvals.clone(),
            events: self.events.clone(),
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
}

/// Remote HTTPS stream relay (`POST /acp/v1/streams/<id>/send` + long-poll `GET .../receive` +
/// `DELETE .../streams/<id>`) used when `acp_session_start` targets a paired remote device.
struct RemoteAcpStreamTransport {
    base_url: QUrl,
    token: String,
    stream_id: String,
    next_send_seq: AtomicU64,
    stopped: AtomicBool,
    client: tauri_plugin_http::reqwest::Client,
}

impl RemoteAcpStreamTransport {
    fn open(base_str: &str, token: &str, agent_id: &str) -> Result<(Arc<Self>, String), String> {
        let base_url = remote::normalize_remote_base(base_str);
        if !base_url.is_valid() {
            return Err(format!("Invalid remote ACP host URL: {base_str}"));
        }
        let client = tauri_plugin_http::reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(35))
            .build()
            .map_err(|e| format!("Cannot build HTTP client for remote ACP: {e}"))?;

        let open_url = remote::remote_url(&base_url, "streams").to_encoded();
        let body = serde_json::json!({
            "agent": agent_id,
            "features": ["app"],
        });

        let (stream_id, remote_root) = tauri::async_runtime::block_on(async {
            let mut req = client
                .post(&open_url)
                .header("Content-Type", "application/json")
                .body(body.to_string());
            if !token.trim().is_empty() {
                req = req.header("Authorization", format!("Bearer {}", token.trim()));
            }
            let resp = req
                .send()
                .await
                .map_err(|e| format!("Cannot reach remote ACP host ({open_url}): {e}"))?;
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            if !status.is_success() {
                return Err(format!(
                    "Remote ACP host returned HTTP {}: {}",
                    status.as_u16(),
                    truncate_str(text.trim(), 200)
                ));
            }
            let val: serde_json::Value = serde_json::from_str(&text)
                .map_err(|e| format!("Invalid JSON from remote ACP host: {e}"))?;
            let stream_id = val
                .get("stream")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("")
                .trim()
                .to_owned();
            if stream_id.is_empty() {
                return Err("Remote ACP host did not return a stream id".to_owned());
            }
            let root = val
                .get("root")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("")
                .to_owned();
            Ok::<_, String>((stream_id, root))
        })?;

        Ok((
            Arc::new(Self {
                base_url,
                token: token.trim().to_owned(),
                stream_id,
                next_send_seq: AtomicU64::new(1),
                stopped: AtomicBool::new(false),
                client,
            }),
            remote_root,
        ))
    }

    fn send_bytes(&self, bytes: &[u8]) {
        if self.stopped.load(Ordering::Relaxed) {
            return;
        }
        let text = String::from_utf8_lossy(bytes);
        let messages: Vec<serde_json::Value> = text
            .lines()
            .filter_map(|line| {
                let t = line.trim();
                if t.is_empty() {
                    None
                } else {
                    serde_json::from_str::<serde_json::Value>(t).ok()
                }
            })
            .collect();
        if messages.is_empty() {
            return;
        }
        let from = self
            .next_send_seq
            .fetch_add(messages.len() as u64, Ordering::Relaxed);
        let url = remote::remote_url(&self.base_url, &format!("streams/{}/send", self.stream_id))
            .to_encoded();
        let payload = serde_json::json!({ "from": from, "messages": messages });
        let client = self.client.clone();
        let token = self.token.clone();
        tauri::async_runtime::block_on(async move {
            let mut req = client
                .post(&url)
                .header("Content-Type", "application/json")
                .body(payload.to_string());
            if !token.is_empty() {
                req = req.header("Authorization", format!("Bearer {token}"));
            }
            let _ = req.send().await;
        });
    }

    fn close(&self) {
        if self.stopped.swap(true, Ordering::Relaxed) {
            return;
        }
        let url =
            remote::remote_url(&self.base_url, &format!("streams/{}", self.stream_id)).to_encoded();
        let client = self.client.clone();
        let token = self.token.clone();
        thread::spawn(move || {
            tauri::async_runtime::block_on(async move {
                let mut req = client.delete(&url);
                if !token.is_empty() {
                    req = req.header("Authorization", format!("Bearer {token}"));
                }
                let _ = req.send().await;
            });
        });
    }

    fn run_receive_loop(self: Arc<Self>, tx: mpsc::Sender<SessionMsg>) {
        let mut after: u64 = 0;
        let mut failures: u32 = 0;
        while !self.stopped.load(Ordering::Relaxed) {
            let ep = format!(
                "streams/{}/receive?after={after}&wait={}",
                self.stream_id,
                remote::REMOTE_WAIT_SECONDS
            );
            let url = remote::remote_url(&self.base_url, &ep).to_encoded();
            let res = tauri::async_runtime::block_on(async {
                let mut req = self.client.get(&url);
                if !self.token.is_empty() {
                    req = req.header("Authorization", format!("Bearer {}", self.token));
                }
                let resp = req.send().await.map_err(|e| e.to_string())?;
                let status = resp.status();
                let text = resp.text().await.unwrap_or_default();
                if !status.is_success() {
                    return Err(format!("HTTP {}", status.as_u16()));
                }
                serde_json::from_str::<serde_json::Value>(&text).map_err(|e| e.to_string())
            });
            match res {
                Ok(val) => {
                    failures = 0;
                    if let Some(list) = val.get("messages").and_then(serde_json::Value::as_array) {
                        for item in list {
                            if let Some(seq) = item.get("seq").and_then(serde_json::Value::as_u64) {
                                after = after.max(seq);
                            }
                            if let Some(msg) = item.get("message")
                                && let Ok(mut line) = serde_json::to_vec(msg)
                            {
                                line.push(b'\n');
                                if tx.send(SessionMsg::StdoutBytes(line)).is_err() {
                                    return;
                                }
                            }
                        }
                    }
                    if val
                        .get("closed")
                        .and_then(serde_json::Value::as_bool)
                        .unwrap_or(false)
                    {
                        let why = val
                            .get("why")
                            .and_then(serde_json::Value::as_str)
                            .unwrap_or("Remote ACP stream closed")
                            .to_owned();
                        let _ = tx.send(SessionMsg::StdoutEof(why));
                        return;
                    }
                }
                Err(err) => {
                    failures += 1;
                    if self.stopped.load(Ordering::Relaxed) || failures >= 5 {
                        let _ = tx.send(SessionMsg::StdoutEof(format!(
                            "Remote ACP stream error: {err}"
                        )));
                        return;
                    }
                    thread::sleep(Duration::from_millis(500));
                }
            }
        }
    }
}

struct AcpSessionHandle {
    snapshot: Arc<Mutex<AcpSessionSnapshot>>,
    tx: Mutex<mpsc::Sender<SessionMsg>>,
    child: Arc<Mutex<Option<Child>>>,
    remote_transport: Option<Arc<RemoteAcpStreamTransport>>,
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
        if let Some(rt) = &self.remote_transport {
            rt.close();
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
    session_id: String,
    agent_id: String,
    working_dir: String,
    snapshot: Arc<Mutex<AcpSessionSnapshot>>,
    rx: mpsc::Receiver<SessionMsg>,
    stdin_writer: Arc<Mutex<Option<ChildStdin>>>,
    child: Arc<Mutex<Option<Child>>>,
    remote_transport: Option<Arc<RemoteAcpStreamTransport>>,
    startup_tx: Option<StartupReply>,
}

struct TurnTracker {
    turn_id: Option<String>,
    assistant_msg_id: Option<String>,
    prev_text: String,
}

impl TurnTracker {
    fn new() -> Self {
        Self {
            turn_id: None,
            assistant_msg_id: None,
            prev_text: String::new(),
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
    let _ = app.emit(ACP_EVENT, &event);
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
        timestamp_ms: current_utc_ms(),
    }
}

fn handle_client_events<R: Runtime>(
    ctx: &mut SessionThreadCtx<R>,
    client: &mut Client,
    tracker: &mut TurnTracker,
) {
    let events = client.take_events();
    for ev in events {
        match ev {
            ClientEvent::SessionStarted { session_id, .. } => {
                {
                    let mut guard = ctx.snapshot.lock().unwrap_or_else(|e| e.into_inner());
                    guard.acp_session_id = session_id;
                }
                let event = make_status_event(
                    &ctx.session_id,
                    "ready",
                    Some("ACP session established".to_owned()),
                    tracker.turn_id.clone(),
                );
                emit_and_buffer_event(&ctx.app, &ctx.snapshot, event);
            }
            ClientEvent::Opened { .. } => {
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
                    timestamp_ms: current_utc_ms(),
                };
                emit_and_buffer_event(&ctx.app, &ctx.snapshot, event);
            }
            ClientEvent::Finished {
                text, stop_reason, ..
            } => {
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
                    timestamp_ms: current_utc_ms(),
                };
                emit_and_buffer_event(&ctx.app, &ctx.snapshot, event);
            }
            ClientEvent::Failed { failure, .. } => {
                let stderr_hint = ctx.snapshot.lock().ok().and_then(|g| g.last_stderr.clone());
                let detail = format_acp_failure(&failure, stderr_hint.as_deref());
                let turn_id = tracker.turn_id.clone();
                {
                    let mut guard = ctx.snapshot.lock().unwrap_or_else(|e| e.into_inner());
                    guard.status = "error".to_owned();
                    guard.error = Some(detail.clone());
                    guard.pending_approvals.clear();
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
                    stop_reason: None,
                    error: Some(detail),
                    approval: None,
                    timestamp_ms: current_utc_ms(),
                };
                emit_and_buffer_event(&ctx.app, &ctx.snapshot, event);
            }
            ClientEvent::AuthRequired {
                message, methods, ..
            } => {
                let method_names: Vec<&str> = methods.iter().map(|m| m.name.as_str()).collect();
                let detail = if !message.trim().is_empty() {
                    message
                } else if !method_names.is_empty() {
                    format!(
                        "Authentication required by ACP agent ({})",
                        method_names.join(", ")
                    )
                } else {
                    "Authentication required by ACP agent".to_owned()
                };
                {
                    let mut guard = ctx.snapshot.lock().unwrap_or_else(|e| e.into_inner());
                    guard.status = "error".to_owned();
                    guard.error = Some(detail.clone());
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
                    timestamp_ms: current_utc_ms(),
                };
                emit_and_buffer_event(&ctx.app, &ctx.snapshot, event);
            }
            ClientEvent::ActivityChanged { .. }
            | ClientEvent::SessionChanged { .. }
            | ClientEvent::OwnTurnStarted { .. }
            | ClientEvent::BackgroundChanged { .. }
            | ClientEvent::ExtensionNotified { .. }
            | ClientEvent::Request { .. }
            | ClientEvent::ExtensionRequest { .. } => {}
        }
    }
}

fn run_session_thread<R: Runtime>(mut ctx: SessionThreadCtx<R>) {
    let writer = Arc::clone(&ctx.stdin_writer);
    let remote_for_sink = ctx.remote_transport.clone();
    let sink: LineSink = Box::new(move |bytes: &[u8]| {
        if let Some(rt) = &remote_for_sink {
            rt.send_bytes(bytes);
            return;
        }
        let mut guard = writer.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(stdin) = guard.as_mut() {
            let _ = stdin.write_all(bytes);
            let _ = stdin.flush();
        }
    });

    let mut client = Client::new(sink, env!("CARGO_PKG_VERSION"));
    let clock: Arc<dyn Clock + Send + Sync> = Arc::new(HostClock::new());
    client.set_clock(clock);

    let open_input = TurnInput {
        cwd: ctx.working_dir.clone(),
        ..TurnInput::default()
    };
    client.open(&ctx.session_id, open_input);
    let mut tracker = TurnTracker::new();

    loop {
        match ctx.rx.recv_timeout(Duration::from_millis(250)) {
            Ok(SessionMsg::StdoutBytes(bytes)) => {
                client.received(&bytes);
                handle_client_events(&mut ctx, &mut client, &mut tracker);
            }
            Ok(SessionMsg::StdoutEof(reason)) => {
                client.closed(&reason);
                handle_client_events(&mut ctx, &mut client, &mut tracker);
                let mut guard = ctx.snapshot.lock().unwrap_or_else(|e| e.into_inner());
                if guard.status != "stopped" && guard.status != "error" {
                    guard.status = "stopped".to_owned();
                }
                guard.pending_approvals.clear();
                drop(guard);
                if let Some(reply) = ctx.startup_tx.take() {
                    let _ = reply.send(Err(reason));
                }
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
                mode,
                reply,
            }) => {
                let mut config = BTreeMap::new();
                if let Some(m) = mode.as_deref().map(str::trim).filter(|m| !m.is_empty()) {
                    config.insert("mode".to_owned(), QtValue::from(m));
                }
                let block = Block::text_block(&prompt);
                let input = TurnInput {
                    cwd: ctx.working_dir.clone(),
                    first_prompt: vec![block.clone()],
                    prompt: vec![block],
                    config,
                    turn_id: turn_id.clone(),
                    ..TurnInput::default()
                };
                if client.prompt(&ctx.session_id, input) {
                    tracker.turn_id = Some(turn_id.clone());
                    tracker.assistant_msg_id = Some(next_id("acp_msg"));
                    tracker.prev_text.clear();
                    {
                        let mut guard = ctx.snapshot.lock().unwrap_or_else(|e| e.into_inner());
                        guard.status = "working".to_owned();
                        guard.error = None;
                        guard.push_message(AcpMessageDto {
                            id: next_id("acp_msg"),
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
                    handle_client_events(&mut ctx, &mut client, &mut tracker);
                    let _ = reply.send(Ok(()));
                } else {
                    let _ = reply.send(Err(
                        "A turn is already in progress in this ACP session".to_owned()
                    ));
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
                        if guard.pending_approvals.is_empty() && guard.status == "waiting_approval"
                        {
                            guard.status = "working".to_owned();
                        }
                        Some(approval)
                    } else {
                        None
                    }
                };
                if let Some(approval) = found {
                    let chosen =
                        choose_permission_option(&approval, approved, option_id.as_deref());
                    client.answer(&ctx.session_id, &chosen);
                    handle_client_events(&mut ctx, &mut client, &mut tracker);
                    let event = make_status_event(
                        &ctx.session_id,
                        "working",
                        Some(if approved {
                            format!("Approved: {}", approval.title)
                        } else {
                            format!("Rejected: {}", approval.title)
                        }),
                        tracker.turn_id.clone(),
                    );
                    emit_and_buffer_event(&ctx.app, &ctx.snapshot, event);
                    let _ = reply.send(Ok(()));
                } else {
                    let _ = reply.send(Err(format!(
                        "No pending permission request with id '{request_id}'"
                    )));
                }
            }
            Ok(SessionMsg::Stop { reply }) => {
                client.close(&ctx.session_id);
                if let Some(rt) = &ctx.remote_transport {
                    rt.close();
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

    // Ensure child process / remote stream is terminated and reaped when worker exits.
    if let Some(rt) = &ctx.remote_transport {
        rt.close();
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
    child: Option<Child>,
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
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

/// Managed Tauri state owning active local/remote ACP sessions, GUI host sharing, ephemeral secret
/// drops, and state paths.
#[derive(Debug)]
pub struct AcpAgentsRuntime {
    state_path: Option<PathBuf>,
    cache_dir: Option<PathBuf>,
    sessions: SessionRegistry,
    secret_drops: Arc<Mutex<SecretDropManager>>,
    share_host: Arc<Mutex<AcpShareHostState>>,
}

impl AcpAgentsRuntime {
    pub fn with_paths(
        state_path: Option<PathBuf>,
        secret_base_dir: Option<PathBuf>,
        cache_dir: Option<PathBuf>,
    ) -> Self {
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
            secret_drops: Arc::new(Mutex::new(SecretDropManager::new(&base_str))),
            share_host: Arc::new(Mutex::new(AcpShareHostState::default())),
        }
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

    fn active_session_summary(&self) -> Option<AcpActiveSessionSummaryDto> {
        let sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        for handle in sessions.values() {
            let guard = handle.snapshot.lock().unwrap_or_else(|e| e.into_inner());
            if guard.status != "stopped" {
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
}

const BUILTIN_AGENTS: &[BuiltinAgentSpec] = &[
    BuiltinAgentSpec {
        id: "claude",
        name: "Claude Code",
        default_command: "claude",
        default_args: &[],
        probe_binaries: &["claude-agent-acp", "claude-code-acp", "claude"],
    },
    BuiltinAgentSpec {
        id: "codex",
        name: "Codex",
        default_command: "codex",
        default_args: &[],
        probe_binaries: &["codex-acp", "codex"],
    },
    BuiltinAgentSpec {
        id: "gemini",
        name: "Gemini CLI",
        default_command: "gemini",
        default_args: &["--experimental-acp"],
        probe_binaries: &["gemini"],
    },
    BuiltinAgentSpec {
        id: "opencode",
        name: "OpenCode",
        default_command: "opencode",
        default_args: &["acp"],
        probe_binaries: &["opencode"],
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

fn discover_agents_in_dirs(
    dirs: &[PathBuf],
    custom_agents: &[PersistedAcpAgentConfig],
) -> Vec<AcpAgentInfoDto> {
    let mut out = Vec::with_capacity(BUILTIN_AGENTS.len() + custom_agents.len());
    for spec in BUILTIN_AGENTS {
        let mut resolved = None;
        let mut chosen_cmd = spec.default_command.to_owned();
        for bin in spec.probe_binaries {
            if let Some(found) = find_executable_in_dirs(bin, dirs) {
                resolved = Some(found);
                chosen_cmd = (*bin).to_owned();
                break;
            }
        }
        out.push(AcpAgentInfoDto {
            id: spec.id.to_owned(),
            name: spec.name.to_owned(),
            command: chosen_cmd,
            args: spec.default_args.iter().map(|s| (*s).to_owned()).collect(),
            installed: resolved.is_some(),
            resolved_path: resolved,
            protocol: "acp".to_owned(),
        });
    }
    for custom in custom_agents {
        if custom.id.is_empty() || custom.command.is_empty() {
            continue;
        }
        let resolved = find_executable_in_dirs(&custom.command, dirs);
        out.push(AcpAgentInfoDto {
            id: custom.id.clone(),
            name: if custom.name.is_empty() {
                custom.id.clone()
            } else {
                custom.name.clone()
            },
            command: custom.command.clone(),
            args: custom.args.clone(),
            installed: resolved.is_some(),
            resolved_path: resolved,
            protocol: "acp".to_owned(),
        });
    }
    out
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

/// 1. Probes PATH and standard install locations for local ACP coding agents (`claude`, `codex`,
/// `gemini`, `opencode`, plus saved custom binaries) and returns active session summary if any.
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
        Ok::<_, String>(AcpDiscoverResultDto {
            agents,
            active_session,
        })
    })
    .await
    .map_err(|e| format!("ACP discovery task failed: {e}"))?
}

/// 2. Spawns a local ACP coding agent subprocess over stdio OR opens a remote ACP HTTPS stream on a
/// paired linked device (`target_device_id`), performs the ACP `initialize` + `session/new`
/// handshake, emits live `"acp.event"` events, and returns the session descriptor.
#[tauri::command]
pub async fn acp_session_start<R: Runtime>(
    app: AppHandle<R>,
    agent_id: String,
    working_dir: String,
    custom_command: Option<String>,
    custom_args: Option<Vec<String>>,
    target_device_id: Option<String>,
) -> Result<AcpSessionStartDto, String> {
    let app_for_work = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let runtime = app_for_work.state::<AcpAgentsRuntime>();
        let persisted = runtime.load_persisted_state();
        let trimmed_agent = agent_id.trim();
        let trimmed_target = target_device_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());

        let (
            resolved_cwd,
            agent_name,
            child_arc,
            stdin_writer,
            remote_transport,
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

            let (transport, remote_root) =
                RemoteAcpStreamTransport::open(&device.url, &device.token, remote_agent_id)?;
            let cwd = if !working_dir.trim().is_empty() {
                working_dir.trim().to_owned()
            } else if !remote_root.is_empty() {
                remote_root
            } else {
                ".".to_owned()
            };
            let (tx, rx) = mpsc::channel::<SessionMsg>();
            let recv_transport = Arc::clone(&transport);
            let tx_recv = tx.clone();
            thread::spawn(move || recv_transport.run_receive_loop(tx_recv));
            (
                cwd,
                label,
                Arc::new(Mutex::new(None)),
                Arc::new(Mutex::new(None)),
                Some(transport),
                Some(device.id.clone()),
                Some(device.name.clone()),
                tx,
                rx,
            )
        } else {
            let home = current_home_dir();
            let dirs = standard_search_dirs(&home);
            let discovered = discover_agents_in_dirs(&dirs, &persisted.acp_agents);

            let (program, args, agent_name) = if let Some(cmd) = custom_command
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                if cmd.contains('\0') {
                    return Err("Custom ACP command contains NUL byte".to_owned());
                }
                let resolved = find_executable_in_dirs(cmd, &dirs).ok_or_else(|| {
                    format!("Custom ACP command '{cmd}' was not found or is not executable")
                })?;
                let label = if trimmed_agent.is_empty() {
                    cmd.to_owned()
                } else {
                    trimmed_agent.to_owned()
                };
                (resolved, custom_args.unwrap_or_default(), label)
            } else {
                let info = discovered
                    .iter()
                    .find(|a| a.id == trimmed_agent)
                    .ok_or_else(|| format!("Unknown ACP agent '{trimmed_agent}'"))?;
                let resolved = info.resolved_path.clone().ok_or_else(|| {
                    format!(
                        "ACP agent '{}' ({}) is not installed on PATH",
                        info.name, info.command
                    )
                })?;
                let effective_args = custom_args.unwrap_or_else(|| info.args.clone());
                (resolved, effective_args, info.name.clone())
            };

            let resolved_cwd = {
                if working_dir.contains('\0') {
                    return Err("Working directory contains NUL byte".to_owned());
                }
                let trimmed = working_dir.trim();
                if trimmed.is_empty() {
                    read_active_vault_path(&app_for_work)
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
                    let reader = BufReader::new(stderr);
                    for line in reader.lines().map_while(Result::ok) {
                        if tx_stderr.send(SessionMsg::StderrLine(line)).is_err() {
                            break;
                        }
                    }
                });
            }

            (
                resolved_cwd,
                agent_name,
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
        let snapshot = Arc::new(Mutex::new(AcpSessionSnapshot {
            session_id: session_id.clone(),
            agent_id: if trimmed_agent.is_empty() {
                "custom".to_owned()
            } else {
                trimmed_agent.to_owned()
            },
            agent_name: agent_name.clone(),
            working_dir: resolved_cwd.clone(),
            status: "starting".to_owned(),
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
            last_stderr: None,
            error: None,
        }));

        let (startup_tx, startup_rx) = mpsc::channel::<Result<(), String>>();
        let handle = Arc::new(AcpSessionHandle {
            snapshot: Arc::clone(&snapshot),
            tx: Mutex::new(tx),
            child: Arc::clone(&child_arc),
            remote_transport: remote_transport.clone(),
        });
        {
            let mut sessions = runtime.sessions.lock().unwrap_or_else(|e| e.into_inner());
            sessions.insert(session_id.clone(), Arc::clone(&handle));
        }

        let ctx = SessionThreadCtx {
            app: app_for_work.clone(),
            session_id: session_id.clone(),
            agent_id: if trimmed_agent.is_empty() {
                "custom".to_owned()
            } else {
                trimmed_agent.to_owned()
            },
            working_dir: resolved_cwd.clone(),
            snapshot: Arc::clone(&snapshot),
            rx,
            stdin_writer,
            child: child_arc,
            remote_transport,
            startup_tx: Some(startup_tx),
        };
        thread::spawn(move || run_session_thread(ctx));

        match startup_rx.recv_timeout(STARTUP_HANDSHAKE_TIMEOUT) {
            Ok(Ok(())) | Err(mpsc::RecvTimeoutError::Timeout) => {}
            Ok(Err(err_msg)) => {
                handle.kill_child();
                let mut sessions = runtime.sessions.lock().unwrap_or_else(|e| e.into_inner());
                sessions.remove(&session_id);
                return Err(format!("ACP handshake failed: {err_msg}"));
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                handle.kill_child();
                let mut sessions = runtime.sessions.lock().unwrap_or_else(|e| e.into_inner());
                sessions.remove(&session_id);
                return Err("ACP session worker exited during handshake".to_owned());
            }
        }

        let guard = snapshot.lock().unwrap_or_else(|e| e.into_inner());
        Ok::<_, String>(AcpSessionStartDto {
            session_id: guard.session_id.clone(),
            agent_id: guard.agent_id.clone(),
            working_dir: guard.working_dir.clone(),
            capabilities: guard.capabilities.clone(),
            status: guard.status.clone(),
            target_device_id: target_dev_id,
            target_device_name: target_dev_name,
        })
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
            mode,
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
        let sid = session_id.trim().to_owned();
        let handle = {
            let mut sessions = runtime.sessions.lock().unwrap_or_else(|e| e.into_inner());
            sessions.remove(&sid)
        };
        if let Some(handle) = handle {
            let (reply_tx, reply_rx) = mpsc::channel();
            if handle
                .send_msg(SessionMsg::Stop { reply: reply_tx })
                .is_ok()
            {
                let _ = reply_rx.recv_timeout(Duration::from_secs(3));
            }
            handle.kill_child();
        }
        // Always discard any ephemeral Secret Drops owned by this session.
        {
            let mut drops = runtime
                .secret_drops
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            let now = drops.mono_now_ms();
            let _ = drops.discard_owner_at(&sid, now);
        }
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
        let handle = {
            let sessions = runtime.sessions.lock().unwrap_or_else(|e| e.into_inner());
            sessions
                .get(session_id.trim())
                .cloned()
                .ok_or_else(|| format!("Unknown ACP session '{session_id}'"))?
        };
        let guard = handle.snapshot.lock().unwrap_or_else(|e| e.into_inner());
        Ok::<_, String>(guard.to_poll_dto())
    })
    .await
    .map_err(|e| format!("ACP poll task failed: {e}"))?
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
/// `brulion_secretdrop::SecretDrop` with bounded lifetime (`<= MAX_LIFETIME_MS`). Never returns
/// or persists the secret value.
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
        let mut drops = runtime
            .secret_drops
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let clock = DropClock {
            mono_ms: drops.mono_now_ms(),
            wall_ms: current_utc_ms(),
        };
        drops.create_at(&owner, &label, &secret_value, lifetime_seconds, clock)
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
        let mut drops = runtime
            .secret_drops
            .lock()
            .unwrap_or_else(|e| e.into_inner());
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
        let notebook_offers = read_notebook_host_offers(vault_root.as_deref());
        let (ts_raw, ts_dto) = probe_tailscale_status();
        let mut persisted = runtime.load_persisted_state();

        let action_str = action.trim();
        match action_str {
            "status" => {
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
                let raw = offer_or_url.as_deref().unwrap_or_default();
                let parsed = inspect_offer_input(raw, name.as_deref(), ts_raw.as_ref());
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
                let raw = offer_or_url.as_deref().unwrap_or_default();
                let parsed = inspect_offer_input(raw, name.as_deref(), ts_raw.as_ref());
                if !parsed.dto.valid {
                    return Err(parsed
                        .dto
                        .error
                        .unwrap_or_else(|| "Invalid remote ACP offer or URL".to_owned()));
                }
                let paired_at =
                    format_utc_iso(current_utc_ms()).unwrap_or_else(|| "now".to_owned());
                let new_id = device_id
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
                    .unwrap_or_else(|| next_id("dev"));

                let existing_idx = persisted
                    .acp_devices
                    .iter()
                    .position(|d| hostoffer::same_host(&d.url, &parsed.dto.url) || d.id == new_id);

                let effective_token = if !parsed.token.is_empty() {
                    parsed.token
                } else if let Some(idx) = existing_idx {
                    persisted.acp_devices[idx].token.clone()
                } else {
                    String::new()
                };

                let mut entry = PersistedAcpDevice {
                    id: existing_idx
                        .map(|idx| persisted.acp_devices[idx].id.clone())
                        .unwrap_or(new_id),
                    name: parsed.dto.display_name.clone(),
                    host: parsed.dto.host.clone(),
                    url: parsed.dto.url.clone(),
                    token: effective_token,
                    tailnet_trusted: parsed.dto.trusted || parsed.dto.is_tailnet_host,
                    trust_reason: parsed.dto.trust_reason.clone(),
                    device_kind: devices::device_kind_name(devices::DeviceKind::Computer)
                        .to_owned(),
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
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| "deviceId is required for action 'remove'".to_owned())?;
                let before = persisted.acp_devices.len();
                persisted.acp_devices.retain(|d| d.id != target_id);
                let removed = persisted.acp_devices.len() < before;
                if removed {
                    runtime.save_persisted_state(&persisted)?;
                }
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
    })
    .await
    .map_err(|e| format!("ACP devices management task failed: {e}"))?
}

// ---------------------------------------------------------------------------
// GUI Host Sharing (`acpShare`): supervise `brulion-cli acp serve`, publish
// notebook host offers, generate pairing codes/QR, and manage paired clients
// ---------------------------------------------------------------------------

fn find_brulion_cli() -> Option<PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(exe) = env::current_exe()
        && let Some(parent) = exe.parent()
    {
        dirs.push(parent.to_path_buf());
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
    const ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
    let mut seed = current_utc_ms() as u64 ^ (std::process::id() as u64).rotate_left(17);
    let mut out = String::with_capacity(9);
    for i in 0..8 {
        if i == 4 {
            out.push('-');
        }
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let idx = ((seed >> 33) as usize) % ALPHABET.len();
        out.push(ALPHABET[idx] as char);
    }
    out
}

fn detect_local_host_url(port: u16) -> String {
    let host = env::var("HOSTNAME")
        .or_else(|_| env::var("COMPUTERNAME"))
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "127.0.0.1".to_owned());
    format!("http://{host}:{port}")
}

fn build_share_status<R: Runtime>(app: &AppHandle<R>) -> AcpShareStatusDto {
    let runtime = app.state::<AcpAgentsRuntime>();
    let (_ts_raw, ts_dto) = probe_tailscale_status();
    let cli_available = find_brulion_cli().is_some();

    let mut host = runtime.share_host.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(child) = host.child.as_mut()
        && let Ok(Some(exit)) = child.try_wait()
    {
        host.running = false;
        host.child = None;
        if !exit.success() {
            host.error = Some(format!("brulion-cli acp serve exited with {exit}"));
        }
    }

    let now_ms = current_utc_ms();
    if let Some(exp) = host.pairing_expires_at_ms
        && exp <= now_ms
    {
        host.pairing_code = None;
        host.pairing_expires_at_ms = None;
    }

    let lan_url = detect_local_host_url(host.port);
    let trimmed_dns = ts_dto.dns_name.trim();
    let tailscale_url = if !trimmed_dns.is_empty() {
        Some(format!(
            "https://{}:{}",
            trimmed_dns.trim_end_matches('.'),
            host.port
        ))
    } else {
        None
    };
    let effective_url = if host.use_tailscale {
        tailscale_url.clone().unwrap_or_else(|| lan_url.clone())
    } else {
        lan_url.clone()
    };

    let pairing_uri = host.pairing_code.as_ref().map(|code| {
        format!(
            "brulion://pair?url={}&code={code}",
            brulion_qt::percent_encoded(&effective_url)
        )
    });
    let pairing_qr_svg = pairing_uri.as_deref().and_then(qr_svg_for_uri);

    let state = if host.error.is_some() && !host.running {
        "error".to_owned()
    } else if host.running {
        "running".to_owned()
    } else {
        "stopped".to_owned()
    };

    AcpShareStatusDto {
        running: host.running,
        state,
        port: host.port,
        lan_url,
        tailscale_url,
        tailscale_available: ts_dto.running,
        use_tailscale: host.use_tailscale,
        trust_tailnet: host.trust_tailnet,
        cli_available,
        pairing_code: host.pairing_code.clone(),
        pairing_uri,
        pairing_expires_at_ms: host.pairing_expires_at_ms,
        pairing_qr_svg,
        paired_clients: host.paired_clients.clone(),
        error: host.error.clone(),
    }
}

/// 12. Returns current GUI Host Sharing (`acpShare`) server status, Tailscale/LAN URLs, active
/// pairing code/QR, and paired client scopes.
#[tauri::command]
pub async fn acp_share_status<R: Runtime>(app: AppHandle<R>) -> Result<AcpShareStatusDto, String> {
    tauri::async_runtime::spawn_blocking(move || build_share_status(&app))
        .await
        .map_err(|e| format!("ACP share status task failed: {e}"))
}

/// 13. Starts sharing this computer's ACP agents (`brulion-cli acp serve` when present + vault
/// host-offer publication).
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
        let vault_root = read_active_vault_path(&app_for_work);
        let cli_path = find_brulion_cli();

        {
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
            host.error = None;

            if let Some(mut old) = host.child.take() {
                let _ = old.kill();
                let _ = old.wait();
            }

            if let Some(cli) = cli_path {
                let mut cmd = Command::new(&cli);
                cmd.arg("acp")
                    .arg("serve")
                    .arg("--port")
                    .arg(host.port.to_string());
                if let Some(ref root) = vault_root {
                    cmd.arg("--vault").arg(root);
                }
                if host.use_tailscale {
                    cmd.arg("--tailscale");
                }
                if host.trust_tailnet {
                    cmd.arg("--trust-tailnet");
                }
                cmd.stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null());
                match cmd.spawn() {
                    Ok(child) => {
                        host.child = Some(child);
                        host.running = true;
                    }
                    Err(e) => {
                        host.running = false;
                        host.error = Some(format!("Cannot spawn brulion-cli acp serve: {e}"));
                    }
                }
            } else {
                // Keep GUI offer publication functional even when standalone `brulion-cli` isn't on PATH.
                host.running = true;
            }
        }

        // Publish/update host offer inside `<vault>/.brulion/config.json` when a vault is open.
        if let Some(ref root) = vault_root {
            let status = build_share_status(&app_for_work);
            let offer_url = if status.use_tailscale {
                status
                    .tailscale_url
                    .clone()
                    .unwrap_or(status.lan_url.clone())
            } else {
                status.lan_url.clone()
            };
            let cfg_path = Path::new(root).join(".brulion").join("config.json");
            if let Ok(raw) = fs::read(&cfg_path)
                && let Ok(QtValue::Object(obj)) = parse_qtjson(&raw)
            {
                let offer = hostoffer::HostOffer {
                    url: offer_url,
                    host: env::var("HOSTNAME")
                        .or_else(|_| env::var("COMPUTERNAME"))
                        .unwrap_or_else(|_| "Brulion Host".to_owned()),
                    agents: Vec::new(),
                };
                let updated = hostoffer::with_host_offer(&obj, &offer);
                let out = brulion_qtjson::to_json(
                    &QtValue::Object(updated),
                    brulion_qtjson::JsonFormat::Indented,
                );
                let _ = fs::write(&cfg_path, out);
            }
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
        let prev_status = build_share_status(&app_for_work);
        {
            let mut host = runtime.share_host.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(mut child) = host.child.take() {
                let _ = child.kill();
                let _ = child.wait();
            }
            host.running = false;
            host.pairing_code = None;
            host.pairing_expires_at_ms = None;
            host.error = None;
        }
        if let Some(root) = read_active_vault_path(&app_for_work) {
            let cfg_path = Path::new(&root).join(".brulion").join("config.json");
            if let Ok(raw) = fs::read(&cfg_path)
                && let Ok(QtValue::Object(obj)) = parse_qtjson(&raw)
            {
                let mut updated = hostoffer::without_host_offer(&obj, &prev_status.lan_url);
                if let Some(ref ts_url) = prev_status.tailscale_url {
                    updated = hostoffer::without_host_offer(&updated, ts_url);
                }
                let out = brulion_qtjson::to_json(
                    &QtValue::Object(updated),
                    brulion_qtjson::JsonFormat::Indented,
                );
                let _ = fs::write(&cfg_path, out);
            }
        }
        build_share_status(&app_for_work)
    })
    .await
    .map_err(|e| format!("ACP share stop task failed: {e}"))
}

/// 15. Generates a 10-minute one-time pairing code (`ABCD-EFGH`), `brulion://pair` URI, and QR SVG.
#[tauri::command]
pub async fn acp_share_create_pairing_code<R: Runtime>(
    app: AppHandle<R>,
) -> Result<AcpShareStatusDto, String> {
    let app_for_work = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let runtime = app_for_work.state::<AcpAgentsRuntime>();
        let code = generate_pairing_code_8();
        let expires_at_ms = current_utc_ms() + 10 * 60 * 1000;
        {
            let mut host = runtime.share_host.lock().unwrap_or_else(|e| e.into_inner());
            host.pairing_code = Some(code);
            host.pairing_expires_at_ms = Some(expires_at_ms);
        }
        build_share_status(&app_for_work)
    })
    .await
    .map_err(|e| format!("ACP share pairing code task failed: {e}"))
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
        if let Some(cli) = find_brulion_cli()
            && !trimmed.is_empty()
        {
            let _ = Command::new(cli)
                .args(["acp", "revoke", trimmed])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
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

/// 17. Updates allowed scopes (`notes`, `code`, `agents`) for a paired client device.
#[tauri::command]
pub async fn acp_share_update_scopes<R: Runtime>(
    app: AppHandle<R>,
    device_id: String,
    scopes: Vec<String>,
) -> Result<AcpShareStatusDto, String> {
    let app_for_work = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let trimmed = device_id.trim();
        let clean_scopes: Vec<String> = scopes
            .into_iter()
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| matches!(s.as_str(), "notes" | "code" | "agents"))
            .collect();
        let runtime = app_for_work.state::<AcpAgentsRuntime>();
        if let Some(cli) = find_brulion_cli()
            && !trimmed.is_empty()
        {
            let mut cmd = Command::new(cli);
            cmd.args(["acp", "grant", trimmed]);
            if !clean_scopes.is_empty() {
                cmd.arg("--scopes").arg(clean_scopes.join(","));
            }
            let _ = cmd
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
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

#[cfg(test)]
mod tests {
    use super::*;
    use brulion_tailscale::parse_status;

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
}
