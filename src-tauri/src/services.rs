//! Remote MCP Server Supervisor (`brulion_app_services::mcpserver`) and Chat Hooks
//! Server (`brulion_app_services::hookserver`) for the native Tauri shell (desktop + Android).
//!
//! Security and cross-platform invariants:
//! * Zero unsafe code (`#![forbid(unsafe_code)]`) — builds cleanly on Linux, Windows, macOS, and
//!   `aarch64-linux-android`.
//! * Uses `brulion_app_services::mcpserver::{DEFAULT_MCP_PORT, MAX_LOG_LINES, McpConfig,
//!   mcp_arguments, restart_delay_ms}` and `brulion_app_services::hookserver::{DEFAULT_HOOK_PORT,
//!   HOOK_TOKEN_VARIABLE, HookConfig, HookLaunch, hook_arguments}` directly.
//! * Passwords and hook grant tokens are never echoed in logs, CLI arguments, or `Debug` output;
//!   when a password is configured in the app, it is written to an owner-only (`0o600` on Unix)
//!   file passed via `--password-file` and securely wiped/removed when the supervisor stops.
//! * Supervises the real `brulion-cli mcp serve` process (full 86/97 `brulion_*` MCP tools,
//!   OAuth 2.1, Streamable HTTP protocol versions `2024-11-05`..`2026-07-28`) with startup JSON
//!   parsing, stderr log streaming, and exponential backoff (`1s, 2s, 4s ... 60s`, max 5 failures).
//! * Fails closed with an explicit `error` state when `brulion-cli` is unavailable, no notebook is
//!   open, the application is locked, or `brulion-cli mcp serve` refuses to start — never falls
//!   back to a partial stub pretending to serve full MCP.

#![forbid(unsafe_code)]

use std::collections::VecDeque;
use std::fmt;
use std::fs::OpenOptions;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{IpAddr, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use brulion_app_services::hookserver::{
    HOOK_TOKEN_VARIABLE, HookConfig, HookLaunch, hook_arguments,
};
use brulion_app_services::mcpserver::{MAX_LOG_LINES, McpConfig, mcp_arguments, restart_delay_ms};
use brulion_webhook::{masked, new_token, same_token};
use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::{Value as JsonValue, json};
use tauri::{AppHandle, Emitter, Manager, Runtime};

use crate::automation::{AutomationRuntime, current_now, write_automation_output_to_vault};
use crate::backend::AppBackend;
use crate::paths::{
    AutomationTargetMode, PersistedAutomationState, PersistedHookServerConfig,
    PersistedMcpServerConfig, load_automation_state, save_automation_state,
};

/// Tauri event emitted whenever the Remote MCP Server Supervisor changes state or appends a log.
pub const MCP_STATUS_EVENT: &str = "brulion://mcp-status";

/// Tauri event emitted whenever the Chat Hooks Server changes state or appends a log.
pub const HOOK_SERVER_STATUS_EVENT: &str = "brulion://hook-server-status";

const HTTP_IO_TIMEOUT: Duration = Duration::from_secs(5);
const ACCEPT_POLL_INTERVAL: Duration = Duration::from_millis(45);
const MAX_HTTP_BYTES: usize = 256 * 1024;
const MAX_CONSECUTIVE_FAILURES: i32 = 5;
const MCP_STABLE_DURATION: Duration = Duration::from_secs(60);
const MCP_STARTUP_WAIT: Duration = Duration::from_millis(1200);
const MCP_POLL_INTERVAL: Duration = Duration::from_millis(25);
static NEXT_MCP_SECRET_SEQ: AtomicU64 = AtomicU64::new(1);

fn now_iso_stamp() -> String {
    let ts = Timestamp::now().to_string();
    ts.chars().take(19).collect()
}

fn push_bounded_log(log: &mut VecDeque<String>, line: impl Into<String>) {
    let text = line.into();
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return;
    }
    let stamped = format!("[{}] {}", now_iso_stamp(), trimmed);
    log.push_back(stamped);
    while log.len() > MAX_LOG_LINES {
        log.pop_front();
    }
}

fn default_mcp_endpoint(cfg: &PersistedMcpServerConfig) -> String {
    if !cfg.public_url.trim().is_empty() {
        let base = cfg.public_url.trim().trim_end_matches('/');
        if base.ends_with("/mcp") {
            base.to_owned()
        } else {
            format!("{base}/mcp")
        }
    } else {
        format!("http://127.0.0.1:{}/mcp", cfg.port)
    }
}

fn default_hook_base_url(
    cfg: &PersistedHookServerConfig,
    tailnet_name: &str,
    bound_addr: Option<SocketAddr>,
) -> String {
    if !cfg.public_url.trim().is_empty() {
        return cfg.public_url.trim().trim_end_matches('/').to_owned();
    }
    if cfg.address == "tailnet" {
        if let Some(addr) = bound_addr {
            if !tailnet_name.trim().is_empty() {
                return format!("http://{}:{}", tailnet_name.trim(), addr.port());
            }
            return match addr.ip() {
                IpAddr::V4(v4) => format!("http://{v4}:{}", addr.port()),
                IpAddr::V6(v6) => format!("http://[{v6}]:{}", addr.port()),
            };
        }
        if !tailnet_name.trim().is_empty() {
            return format!("http://{}:{}", tailnet_name.trim(), cfg.port);
        }
    }
    if let Some(addr) = bound_addr {
        return match addr.ip() {
            IpAddr::V4(v4) => format!("http://{v4}:{}", addr.port()),
            IpAddr::V6(v6) => format!("http://[{v6}]:{}", addr.port()),
        };
    }
    format!("http://127.0.0.1:{}", cfg.port)
}

#[cfg(any(not(any(target_os = "android", target_os = "ios")), test))]
fn parse_tailscale_status_self(json_bytes: &[u8]) -> (String, Option<IpAddr>) {
    let Ok(parsed) = serde_json::from_slice::<JsonValue>(json_bytes) else {
        return (String::new(), None);
    };
    let dns = parsed
        .pointer("/Self/DNSName")
        .and_then(JsonValue::as_str)
        .unwrap_or("")
        .trim()
        .trim_end_matches('.')
        .to_owned();
    let mut ipv4: Option<IpAddr> = None;
    let mut ipv6: Option<IpAddr> = None;
    if let Some(ips) = parsed
        .pointer("/Self/TailscaleIPs")
        .and_then(JsonValue::as_array)
    {
        for item in ips {
            if let Some(s) = item.as_str()
                && let Ok(ip) = s.trim().parse::<IpAddr>()
            {
                match ip {
                    IpAddr::V4(_) if ipv4.is_none() => ipv4 = Some(ip),
                    IpAddr::V6(_) if ipv6.is_none() => ipv6 = Some(ip),
                    _ => {}
                }
            }
        }
    }
    (dns, ipv4.or(ipv6))
}

fn detect_tailnet_info_with<F>(probe_disabled: bool, probe: F) -> (String, Option<IpAddr>)
where
    F: FnOnce() -> (String, Option<IpAddr>),
{
    if probe_disabled {
        return (String::new(), None);
    }
    probe()
}

fn detect_tailnet_info() -> (String, Option<IpAddr>) {
    detect_tailnet_info_with(
        crate::acp_agents::is_host_tailscale_probe_disabled(),
        || {
            #[cfg(not(any(target_os = "android", target_os = "ios")))]
            {
                if let Ok(output) = std::process::Command::new("tailscale")
                    .args(["status", "--json"])
                    .output()
                    && output.status.success()
                {
                    return parse_tailscale_status_self(&output.stdout);
                }
            }
            (String::new(), None)
        },
    )
}

fn resolve_hook_bind_addr(
    address: &str,
    port: u16,
    tailnet_ip: Option<IpAddr>,
) -> Result<SocketAddr, String> {
    if address.trim() == "tailnet" {
        let ip = tailnet_ip.ok_or_else(|| {
            "Tailnet binding requested, but no active Tailscale IP address was detected on this device"
                .to_owned()
        })?;
        Ok(SocketAddr::new(ip, port))
    } else {
        Ok(SocketAddr::from(([127, 0, 0, 1], port)))
    }
}

fn extract_host_from_url(url_str: &str) -> Option<String> {
    let trimmed = url_str.trim();
    if trimmed.is_empty() {
        return None;
    }
    let rest = trimmed
        .split_once("://")
        .map_or(trimmed, |(_, after)| after);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("").trim();
    let host_port = authority
        .rsplit_once('@')
        .map_or(authority, |(_, hp)| hp)
        .trim();
    normalize_host_header_hostname(host_port)
}

fn normalize_host_header_hostname(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().any(char::is_whitespace) {
        return None;
    }
    let host_only = if let Some(rest) = trimmed.strip_prefix('[') {
        let end = rest.find(']')?;
        let inner = &rest[..end];
        let after = &rest[end + 1..];
        if !after.is_empty() {
            let port_str = after.strip_prefix(':')?;
            if port_str.is_empty() || !port_str.chars().all(|c| c.is_ascii_digit()) {
                return None;
            }
        }
        inner
    } else if let Some((h, p)) = trimmed.rsplit_once(':') {
        if h.contains(':') {
            // Bare unbracketed IPv6 address.
            trimmed
        } else {
            if p.is_empty() || !p.chars().all(|c| c.is_ascii_digit()) {
                return None;
            }
            h
        }
    } else {
        trimmed
    };
    let clean = host_only.trim().trim_end_matches('.').to_ascii_lowercase();
    if clean.is_empty() { None } else { Some(clean) }
}

/// Validates HTTP `Host` header against loopback (`localhost`, `127.0.0.1`, `::1`) and explicitly
/// configured/bound hosts (such as the device's tailnet name/IP or configured `public_url` host)
/// to mitigate DNS rebinding attacks.
fn is_allowed_http_host(host_header: Option<&str>, extra_allowed_hosts: &[String]) -> bool {
    let Some(raw) = host_header else {
        return false;
    };
    let Some(host) = normalize_host_header_hostname(raw) else {
        return false;
    };
    if host == "localhost" {
        return true;
    }
    if let Ok(ip) = host.parse::<IpAddr>()
        && ip.is_loopback()
    {
        return true;
    }
    extra_allowed_hosts.iter().any(|allowed| {
        let norm = allowed.trim().trim_end_matches('.').to_ascii_lowercase();
        !norm.is_empty() && norm == host
    })
}

// ---------------------------------------------------------------------------
// Public IPC DTOs
// ---------------------------------------------------------------------------

/// Live status and configuration of the built-in Remote MCP Server Supervisor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpSupervisorStatusDto {
    pub available: bool,
    pub enabled: bool,
    /// `"off" | "starting" | "running" | "restarting" | "error"`
    pub state: String,
    pub port: u16,
    pub public_url: String,
    pub endpoint: String,
    pub read_only: bool,
    pub has_password: bool,
    pub vault_path: String,
    pub failures: i32,
    pub max_failures: i32,
    pub next_restart_delay_ms: i32,
    pub cli_command_preview: String,
    pub error: String,
    pub log: Vec<String>,
}

/// Configuration input accepted by `mcp_supervisor_configure`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpSupervisorConfigInput {
    #[serde(default)]
    pub enabled: Option<bool>,
    #[serde(default)]
    pub port: Option<u16>,
    #[serde(default)]
    pub public_url: Option<String>,
    #[serde(default)]
    pub read_only: Option<bool>,
    /// `Some("")` clears password only when `clear_password` is true; non-empty updates it.
    #[serde(default)]
    pub password: Option<String>,
    #[serde(default)]
    pub clear_password: bool,
}

/// Live status and configuration of the built-in Chat Hooks Server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HookServerStatusDto {
    pub available: bool,
    pub enabled: bool,
    /// `"off" | "starting" | "running" | "error"`
    pub state: String,
    /// `"local"` (`127.0.0.1`) or `"tailnet"`
    pub address: String,
    pub port: u16,
    pub public_url: String,
    pub base_url: String,
    pub tailnet_name: String,
    pub token_env_var: String,
    pub masked_token: String,
    /// Returned only right after token creation/rotation so the user can copy it once.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub revealed_token: Option<String>,
    pub cli_command_preview: String,
    pub error: String,
    pub log: Vec<String>,
}

/// Configuration input accepted by `hook_server_configure`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HookServerConfigInput {
    #[serde(default)]
    pub enabled: Option<bool>,
    #[serde(default)]
    pub address: Option<String>,
    #[serde(default)]
    pub port: Option<u16>,
    #[serde(default)]
    pub public_url: Option<String>,
}

// ---------------------------------------------------------------------------
// Internal Server Handles & Managed Runtime
// ---------------------------------------------------------------------------

struct LoopbackServerHandle {
    stop: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
}

impl LoopbackServerHandle {
    fn stop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

impl Drop for LoopbackServerHandle {
    fn drop(&mut self) {
        self.stop();
    }
}

impl fmt::Debug for LoopbackServerHandle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LoopbackServerHandle")
            .field("stopped", &self.stop.load(Ordering::SeqCst))
            .finish()
    }
}

#[derive(Debug)]
struct ServicesInner {
    state_path: Option<PathBuf>,
    mcp_config: PersistedMcpServerConfig,
    mcp_state: String,
    mcp_live_endpoint: String,
    mcp_error: String,
    mcp_failures: i32,
    mcp_log: VecDeque<String>,
    hook_config: PersistedHookServerConfig,
    hook_state: String,
    hook_error: String,
    hook_tailnet_name: String,
    hook_bound_addr: Option<SocketAddr>,
    hook_log: VecDeque<String>,
}

impl ServicesInner {
    fn with_state_path(state_path: Option<PathBuf>) -> Self {
        let persisted = state_path
            .as_deref()
            .map(load_automation_state)
            .unwrap_or_default();
        Self::from_persisted(state_path, persisted)
    }

    fn from_persisted(state_path: Option<PathBuf>, persisted: PersistedAutomationState) -> Self {
        let mut mcp_config = persisted.mcp_server;
        mcp_config.normalize();
        let mut hook_config = persisted.hook_server;
        hook_config.normalize();
        if hook_config.token.is_empty() {
            hook_config.token = new_token();
        }
        Self {
            state_path,
            mcp_config,
            mcp_state: "off".to_owned(),
            mcp_live_endpoint: String::new(),
            mcp_error: String::new(),
            mcp_failures: 0,
            mcp_log: VecDeque::with_capacity(MAX_LOG_LINES),
            hook_config,
            hook_state: "off".to_owned(),
            hook_error: String::new(),
            hook_tailnet_name: String::new(),
            hook_bound_addr: None,
            hook_log: VecDeque::with_capacity(MAX_LOG_LINES),
        }
    }

    fn persist_configs(&self) -> Result<(), String> {
        let Some(path) = self.state_path.as_deref() else {
            return Ok(());
        };
        let mut auto_state = load_automation_state(path);
        auto_state.mcp_server = self.mcp_config.clone();
        auto_state.hook_server = self.hook_config.clone();
        auto_state.normalize();
        save_automation_state(path, &auto_state)
    }

    fn mcp_dto(&self, vault_path: &str) -> McpSupervisorStatusDto {
        let cfg = &self.mcp_config;
        let svc_cfg = McpConfig {
            enabled: cfg.enabled,
            vault: vault_path.to_owned(),
            port: i32::from(cfg.port),
            public_url: cfg.public_url.clone(),
            read_only: cfg.read_only,
            password_file: if cfg.password.is_empty() {
                String::new()
            } else {
                "<secret-password-file>".to_owned()
            },
        };
        let args = mcp_arguments(&svc_cfg);
        let cli_preview = format!("brulion-cli {}", args.join(" "));
        let endpoint = if !self.mcp_live_endpoint.is_empty() {
            self.mcp_live_endpoint.clone()
        } else {
            default_mcp_endpoint(cfg)
        };
        McpSupervisorStatusDto {
            available: is_desktop_mcp_platform() && find_brulion_cli().is_some(),
            enabled: cfg.enabled,
            state: self.mcp_state.clone(),
            port: cfg.port,
            public_url: cfg.public_url.clone(),
            endpoint,
            read_only: cfg.read_only,
            has_password: !cfg.password.is_empty(),
            vault_path: vault_path.to_owned(),
            failures: self.mcp_failures,
            max_failures: MAX_CONSECUTIVE_FAILURES,
            next_restart_delay_ms: if self.mcp_failures > 0 {
                restart_delay_ms(self.mcp_failures - 1)
            } else {
                0
            },
            cli_command_preview: cli_preview,
            error: self.mcp_error.clone(),
            log: self.mcp_log.iter().cloned().collect(),
        }
    }

    fn hook_dto(&self, revealed_token: Option<String>) -> HookServerStatusDto {
        let cfg = &self.hook_config;
        let hook_cfg = HookConfig {
            enabled: cfg.enabled,
            address: cfg.address.clone(),
            port: i32::from(cfg.port),
            public_url: cfg.public_url.clone(),
        };
        let listen = if hook_cfg.address == "tailnet" && !self.hook_tailnet_name.is_empty() {
            self.hook_tailnet_name.clone()
        } else {
            "127.0.0.1".to_owned()
        };
        let launch = HookLaunch {
            listen,
            port: hook_cfg.port,
            public_url: hook_cfg.public_url.clone(),
        };
        let args = hook_arguments(&launch);
        let cli_preview = format!("brulion-cli {}", args.join(" "));
        HookServerStatusDto {
            available: true,
            enabled: cfg.enabled,
            state: self.hook_state.clone(),
            address: if cfg.address == "tailnet" {
                "tailnet".to_owned()
            } else {
                "local".to_owned()
            },
            port: cfg.port,
            public_url: cfg.public_url.clone(),
            base_url: default_hook_base_url(cfg, &self.hook_tailnet_name, self.hook_bound_addr),
            tailnet_name: self.hook_tailnet_name.clone(),
            token_env_var: HOOK_TOKEN_VARIABLE.to_owned(),
            masked_token: if cfg.token.is_empty() {
                String::new()
            } else {
                masked(&cfg.token)
            },
            revealed_token,
            cli_command_preview: cli_preview,
            error: self.hook_error.clone(),
            log: self.hook_log.iter().cloned().collect(),
        }
    }
}

/// Managed Tauri state supervising both the Remote MCP Server and the Chat Hooks Server.
#[derive(Debug)]
pub struct ServicesRuntime {
    inner: Arc<Mutex<ServicesInner>>,
    mcp_handle: Mutex<Option<McpSupervisorHandle>>,
    hook_handle: Mutex<Option<LoopbackServerHandle>>,
}

impl Default for ServicesRuntime {
    fn default() -> Self {
        Self::with_state_path(None)
    }
}

impl ServicesRuntime {
    pub fn with_state_path(state_path: Option<PathBuf>) -> Self {
        Self::from_inner(ServicesInner::with_state_path(state_path))
    }

    /// Builds the runtime from the already loaded automation section (`mcpServer`,
    /// `hookServer`; `crate::paths::StartupShellState`).
    pub fn from_persisted(
        state_path: Option<PathBuf>,
        persisted: PersistedAutomationState,
    ) -> Self {
        Self::from_inner(ServicesInner::from_persisted(state_path, persisted))
    }

    fn from_inner(inner: ServicesInner) -> Self {
        Self {
            inner: Arc::new(Mutex::new(inner)),
            mcp_handle: Mutex::new(None),
            hook_handle: Mutex::new(None),
        }
    }

    pub fn persisted_enabled_flags(&self) -> (bool, bool) {
        let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        (guard.mcp_config.enabled, guard.hook_config.enabled)
    }

    pub fn stop_all(&self) {
        if let Some(mut h) = self
            .mcp_handle
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        {
            h.stop();
        }
        if let Some(mut h) = self
            .hook_handle
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        {
            h.stop();
        }
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard.mcp_state = "off".to_owned();
        guard.mcp_live_endpoint.clear();
        guard.hook_state = "off".to_owned();
        guard.hook_bound_addr = None;
    }

    pub fn apply_mcp<R: Runtime>(&self, app: &AppHandle<R>) -> McpSupervisorStatusDto {
        self.apply_mcp_with_cli(app, find_brulion_cli(), None)
    }

    fn apply_mcp_with_cli<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        cli_path: Option<PathBuf>,
        test_restart_delay_ms: Option<i32>,
    ) -> McpSupervisorStatusDto {
        let (vault_path, device_state_dir, is_locked) = active_vault_context(app);
        // Stop existing supervised process first.
        if let Some(mut old) = self
            .mcp_handle
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        {
            old.stop();
        }

        let (enabled, cfg_snapshot, state_dir_for_secret) = {
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if !guard.mcp_config.enabled {
                guard.mcp_state = "off".to_owned();
                guard.mcp_live_endpoint.clear();
                guard.mcp_error.clear();
                guard.mcp_failures = 0;
                push_bounded_log(&mut guard.mcp_log, "Remote MCP server stopped.");
                let dto = guard.mcp_dto(&vault_path);
                drop(guard);
                let _ = app.emit(MCP_STATUS_EVENT, &dto);
                return dto;
            }
            guard.mcp_live_endpoint.clear();
            guard.mcp_error.clear();
            let secret_dir = guard
                .state_path
                .as_deref()
                .and_then(Path::parent)
                .map(Path::to_path_buf);
            (
                guard.mcp_config.enabled,
                guard.mcp_config.clone(),
                secret_dir,
            )
        };

        if !enabled {
            let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            return guard.mcp_dto(&vault_path);
        }

        let fail_mcp = |msg: String| -> McpSupervisorStatusDto {
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            guard.mcp_state = "error".to_owned();
            guard.mcp_live_endpoint.clear();
            guard.mcp_error = msg.clone();
            push_bounded_log(&mut guard.mcp_log, format!("Remote MCP unavailable: {msg}"));
            let dto = guard.mcp_dto(&vault_path);
            drop(guard);
            let _ = app.emit(MCP_STATUS_EVENT, &dto);
            dto
        };

        if !is_desktop_mcp_platform() {
            return fail_mcp(
                "Remote MCP server requires desktop brulion-cli and is not available on mobile."
                    .to_owned(),
            );
        }
        if vault_path.trim().is_empty() {
            return fail_mcp("Open a notebook before starting the Remote MCP server.".to_owned());
        }
        if is_locked {
            return fail_mcp(
                "Application is locked. Unlock Brulion before starting the Remote MCP server."
                    .to_owned(),
            );
        }
        let Some(cli_bin) = cli_path else {
            return fail_mcp(
                "brulion-cli binary was not found on PATH or next to the application. Install or bundle brulion-cli to run the Remote MCP server."
                    .to_owned(),
            );
        };

        {
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            guard.mcp_state = "starting".to_owned();
            guard.mcp_error.clear();
            push_bounded_log(
                &mut guard.mcp_log,
                format!(
                    "Starting brulion-cli mcp serve on port {} ({}).",
                    cfg_snapshot.port,
                    if cfg_snapshot.read_only {
                        "read-only"
                    } else {
                        "read-write"
                    }
                ),
            );
            let dto = guard.mcp_dto(&vault_path);
            drop(guard);
            let _ = app.emit(MCP_STATUS_EVENT, &dto);
        }

        match spawn_mcp_cli_supervisor(
            app.clone(),
            Arc::clone(&self.inner),
            cli_bin,
            cfg_snapshot,
            vault_path.clone(),
            device_state_dir,
            state_dir_for_secret,
            test_restart_delay_ms,
        ) {
            Ok(handle) => {
                *self.mcp_handle.lock().unwrap_or_else(|e| e.into_inner()) = Some(handle);
                // Give the child a short window to print its startup JSON line (or fail fast) so
                // synchronous callers see the immediate transition to `running` or `error`.
                let wait_until = Instant::now() + MCP_STARTUP_WAIT;
                while Instant::now() < wait_until {
                    let state = self
                        .inner
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .mcp_state
                        .clone();
                    if state != "starting" {
                        break;
                    }
                    thread::sleep(MCP_POLL_INTERVAL);
                }
                let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                guard.mcp_dto(&vault_path)
            }
            Err(err) => fail_mcp(err),
        }
    }

    pub fn apply_hook_server<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        revealed_token: Option<String>,
    ) -> HookServerStatusDto {
        if let Some(mut old) = self
            .hook_handle
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        {
            old.stop();
        }

        let (enabled, address, port, token, tailnet_ip, allowed_hosts) = {
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if guard.hook_config.token.is_empty() {
                guard.hook_config.token = new_token();
            }
            if !guard.hook_config.enabled {
                guard.hook_state = "off".to_owned();
                guard.hook_error.clear();
                guard.hook_bound_addr = None;
                push_bounded_log(&mut guard.hook_log, "Chat Hooks server stopped.");
                let dto = guard.hook_dto(revealed_token);
                drop(guard);
                let _ = app.emit(HOOK_SERVER_STATUS_EVENT, &dto);
                return dto;
            }
            guard.hook_state = "starting".to_owned();
            guard.hook_error.clear();
            guard.hook_bound_addr = None;
            let mut allowed_hosts = Vec::new();
            let mut detected_ip: Option<IpAddr> = None;
            if guard.hook_config.address == "tailnet" {
                let (dns, ip) = detect_tailnet_info();
                guard.hook_tailnet_name = dns.clone();
                detected_ip = ip;
                if !dns.is_empty() {
                    allowed_hosts.push(dns);
                }
                if let Some(addr_ip) = ip {
                    allowed_hosts.push(addr_ip.to_string());
                }
            }
            if let Some(h) = extract_host_from_url(&guard.hook_config.public_url) {
                allowed_hosts.push(h);
            }
            (
                guard.hook_config.enabled,
                guard.hook_config.address.clone(),
                guard.hook_config.port,
                guard.hook_config.token.clone(),
                detected_ip,
                allowed_hosts,
            )
        };

        if !enabled {
            let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            return guard.hook_dto(revealed_token);
        }

        let bind_result =
            resolve_hook_bind_addr(&address, port, tailnet_ip).and_then(|bind_addr| {
                spawn_hook_http_server(
                    app.clone(),
                    Arc::clone(&self.inner),
                    bind_addr,
                    token,
                    allowed_hosts,
                )
                .map(|handle| (handle, bind_addr))
            });

        match bind_result {
            Ok((handle, bound_addr)) => {
                *self.hook_handle.lock().unwrap_or_else(|e| e.into_inner()) = Some(handle);
                let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                guard.hook_state = "running".to_owned();
                guard.hook_error.clear();
                guard.hook_bound_addr = Some(bound_addr);
                let base_url = default_hook_base_url(
                    &guard.hook_config,
                    &guard.hook_tailnet_name,
                    guard.hook_bound_addr,
                );
                push_bounded_log(
                    &mut guard.hook_log,
                    format!("Chat Hooks server listening at {base_url} (bound: {bound_addr})."),
                );
                let dto = guard.hook_dto(revealed_token);
                drop(guard);
                let _ = app.emit(HOOK_SERVER_STATUS_EVENT, &dto);
                dto
            }
            Err(err) => {
                let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                guard.hook_state = "error".to_owned();
                guard.hook_error = err.clone();
                guard.hook_bound_addr = None;
                push_bounded_log(
                    &mut guard.hook_log,
                    format!("Chat Hooks start failed: {err}"),
                );
                let dto = guard.hook_dto(revealed_token);
                drop(guard);
                let _ = app.emit(HOOK_SERVER_STATUS_EVENT, &dto);
                dto
            }
        }
    }
}

fn active_vault_path<R: Runtime>(app: &AppHandle<R>) -> String {
    let state = app.state::<Mutex<AppBackend>>();
    let backend = state.lock().unwrap_or_else(|e| e.into_inner());
    backend.active_vault_path().unwrap_or("").to_owned()
}

/// Returns `(active_vault_path, device_state_dir, app_is_locked)` from `AppBackend`.
fn active_vault_context<R: Runtime>(app: &AppHandle<R>) -> (String, Option<String>, bool) {
    let Some(state) = app.try_state::<Mutex<AppBackend>>() else {
        return (String::new(), None, false);
    };
    let mut backend = state.lock().unwrap_or_else(|e| e.into_inner());
    let vault = backend.active_vault_path().unwrap_or("").to_owned();
    let device_state_dir = backend.device_state_dir().map(str::to_owned);
    let locked = backend
        .dispatch("lock.status", json!({}))
        .is_ok_and(|status| status.get("locked").and_then(JsonValue::as_bool) == Some(true));
    (vault, device_state_dir, locked)
}

// ---------------------------------------------------------------------------
// Minimal Loopback HTTP Helpers (MCP JSON-RPC & Chat Hooks)
// ---------------------------------------------------------------------------

struct ParsedHttp {
    method: String,
    path: String,
    headers: Vec<(String, String)>,
    body: String,
}

impl ParsedHttp {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HttpReadError {
    Invalid,
    PayloadTooLarge,
}

fn read_http_request(stream: &mut TcpStream) -> Result<ParsedHttp, HttpReadError> {
    let _ = stream.set_read_timeout(Some(HTTP_IO_TIMEOUT));
    let _ = stream.set_write_timeout(Some(HTTP_IO_TIMEOUT));
    let mut buf = Vec::with_capacity(4096);
    let mut tmp = [0u8; 4096];
    let mut header_end: Option<usize> = None;
    let mut declared_content_len: Option<usize> = None;

    loop {
        match stream.read(&mut tmp) {
            Ok(0) => break,
            Ok(n) => {
                if buf.len().saturating_add(n) > MAX_HTTP_BYTES {
                    return Err(HttpReadError::PayloadTooLarge);
                }
                buf.extend_from_slice(&tmp[..n]);
                if header_end.is_none()
                    && let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n")
                {
                    let hend = pos + 4;
                    header_end = Some(hend);
                    let head_str = String::from_utf8_lossy(&buf[..hend]);
                    let cl = head_str
                        .lines()
                        .find_map(|line| {
                            let (k, v) = line.split_once(':')?;
                            if k.trim().eq_ignore_ascii_case("content-length") {
                                v.trim().parse::<usize>().ok()
                            } else {
                                None
                            }
                        })
                        .unwrap_or(0);
                    if cl > MAX_HTTP_BYTES || hend.saturating_add(cl) > MAX_HTTP_BYTES {
                        return Err(HttpReadError::PayloadTooLarge);
                    }
                    declared_content_len = Some(cl);
                }
                if let (Some(hend), Some(content_len)) = (header_end, declared_content_len) {
                    if buf.len().saturating_sub(hend) > MAX_HTTP_BYTES {
                        return Err(HttpReadError::PayloadTooLarge);
                    }
                    if buf.len() >= hend + content_len {
                        break;
                    }
                }
            }
            Err(_) => break,
        }
    }

    let hend = header_end.ok_or(HttpReadError::Invalid)?;
    let content_len = declared_content_len.unwrap_or(0);
    if buf.len().saturating_sub(hend) > MAX_HTTP_BYTES {
        return Err(HttpReadError::PayloadTooLarge);
    }
    let head_str = String::from_utf8_lossy(&buf[..hend]);
    let mut lines = head_str.lines();
    let request_line = lines.next().ok_or(HttpReadError::Invalid)?;
    let mut parts = request_line.split_whitespace();
    let method = parts.next().ok_or(HttpReadError::Invalid)?.to_owned();
    let path = parts.next().ok_or(HttpReadError::Invalid)?.to_owned();
    let mut headers = Vec::new();
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            headers.push((k.trim().to_owned(), v.trim().to_owned()));
        }
    }
    let body_slice = if content_len > 0 && buf.len() >= hend + content_len {
        &buf[hend..hend + content_len]
    } else {
        &buf[hend..]
    };
    let body = String::from_utf8_lossy(body_slice).into_owned();
    Ok(ParsedHttp {
        method,
        path,
        headers,
        body,
    })
}

fn write_http_json(stream: &mut TcpStream, status: u16, reason: &str, payload: &JsonValue) {
    let body = payload.to_string();
    let resp = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(resp.as_bytes());
    let _ = stream.flush();
}

// ---------------------------------------------------------------------------
// Remote MCP Server Process Supervisor (`brulion-cli mcp serve`)
// ---------------------------------------------------------------------------

fn is_desktop_mcp_platform() -> bool {
    !cfg!(any(target_os = "android", target_os = "ios"))
}

/// Searches `dirs` in order for the `brulion-cli` executable.
fn find_brulion_cli_in_dirs(dirs: &[PathBuf]) -> Option<PathBuf> {
    let names: &[&str] = if cfg!(windows) {
        &["brulion-cli.exe", "brulion-cli"]
    } else {
        &["brulion-cli"]
    };
    for dir in dirs {
        for name in names {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

/// Locates `brulion-cli` via `BRULION_CLI_BIN`, alongside the current executable, in the workspace
/// `rust/target` directories (dev runs), or on `PATH`.
pub fn find_brulion_cli() -> Option<PathBuf> {
    if !is_desktop_mcp_platform() {
        return None;
    }
    if let Some(raw) = std::env::var_os("BRULION_CLI_BIN") {
        let p = PathBuf::from(raw);
        if p.is_file() {
            return Some(p);
        }
    }
    let mut dirs = Vec::new();
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        dirs.push(dir.to_path_buf());
        // Dev layout: `src-tauri/target/{debug,release}/brulion` -> `rust/target/{debug,release}/`.
        if let Some(profile) = dir.file_name().and_then(|n| n.to_str())
            && let Some(repo_root) = dir.parent().and_then(Path::parent).and_then(Path::parent)
        {
            dirs.push(repo_root.join("rust").join("target").join(profile));
            dirs.push(repo_root.join("rust").join("target").join("release"));
            dirs.push(repo_root.join("rust").join("target").join("debug"));
        }
    }
    if let Some(path_var) = std::env::var_os("PATH") {
        dirs.extend(std::env::split_paths(&path_var));
    }
    find_brulion_cli_in_dirs(&dirs)
}

/// Owner-only (`0o600` on Unix) temporary password file passed to `brulion-cli mcp serve
/// --password-file` so the password never appears in process argv or logs; wiped on `Drop`.
struct McpPasswordFile {
    path: PathBuf,
}

impl McpPasswordFile {
    fn create(base_dir: Option<&Path>, password: &str) -> Result<Self, String> {
        let dir = match base_dir {
            Some(d) => {
                std::fs::create_dir_all(d)
                    .map_err(|e| format!("Cannot create MCP secret dir: {e}"))?;
                d.to_path_buf()
            }
            None => std::env::temp_dir(),
        };
        let seq = NEXT_MCP_SECRET_SEQ.fetch_add(1, Ordering::Relaxed);
        let path = dir.join(format!(
            "brulion-mcp-pw-{}-{seq}.secret",
            std::process::id()
        ));

        let mut opts = OpenOptions::new();
        opts.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut file = opts
            .open(&path)
            .map_err(|e| format!("Cannot create MCP password file: {e}"))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
        }
        file.write_all(password.as_bytes())
            .and_then(|()| file.write_all(b"\n"))
            .and_then(|()| file.flush())
            .map_err(|e| {
                let _ = std::fs::remove_file(&path);
                format!("Cannot write MCP password file: {e}")
            })?;
        Ok(Self { path })
    }

    fn path_str(&self) -> String {
        self.path.to_string_lossy().into_owned()
    }
}

impl Drop for McpPasswordFile {
    fn drop(&mut self) {
        // Best-effort overwrite before unlinking so the secret does not linger on disk.
        if let Ok(meta) = std::fs::metadata(&self.path) {
            let zeros = vec![0u8; usize::try_from(meta.len().min(4096)).unwrap_or(64)];
            if let Ok(mut f) = OpenOptions::new().write(true).open(&self.path) {
                let _ = f.write_all(&zeros);
                let _ = f.flush();
            }
        }
        let _ = std::fs::remove_file(&self.path);
    }
}

impl fmt::Debug for McpPasswordFile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("McpPasswordFile")
            .field("path", &"<redacted>")
            .finish()
    }
}

/// Parsed first stdout JSON line emitted by `brulion-cli --compact ... mcp serve`.
#[derive(Debug, Clone, PartialEq, Eq)]
enum McpStartupLine {
    Ok {
        endpoint: String,
        port: Option<u16>,
        tls: bool,
    },
    Refused(String),
    Invalid(String),
}

fn parse_mcp_startup_line(line: &str) -> McpStartupLine {
    let trimmed = line.trim();
    let Ok(val) = serde_json::from_str::<JsonValue>(trimmed) else {
        return McpStartupLine::Invalid(trimmed.chars().take(200).collect());
    };
    if val.get("ok").and_then(JsonValue::as_bool) == Some(true) {
        let endpoint = val
            .pointer("/result/endpoint")
            .and_then(JsonValue::as_str)
            .unwrap_or("")
            .trim()
            .to_owned();
        let port = val
            .pointer("/result/port")
            .and_then(JsonValue::as_u64)
            .and_then(|p| u16::try_from(p).ok());
        let tls = val
            .pointer("/result/tls")
            .and_then(JsonValue::as_bool)
            .unwrap_or(false);
        return McpStartupLine::Ok {
            endpoint,
            port,
            tls,
        };
    }
    if val.get("ok").and_then(JsonValue::as_bool) == Some(false) {
        let msg = val
            .pointer("/error/message")
            .and_then(JsonValue::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("Remote MCP server refused to start.")
            .to_owned();
        return McpStartupLine::Refused(msg);
    }
    McpStartupLine::Invalid(trimmed.chars().take(200).collect())
}

/// Builds the full `brulion-cli` argument vector via `brulion_app_services::mcpserver::mcp_arguments`,
/// prepending `--state-dir` when the app has an explicit device state folder.
fn build_mcp_cli_args(
    cfg: &PersistedMcpServerConfig,
    vault_path: &str,
    device_state_dir: Option<&str>,
    password_file: &str,
) -> Vec<String> {
    let svc_cfg = McpConfig {
        enabled: cfg.enabled,
        vault: vault_path.to_owned(),
        port: i32::from(cfg.port),
        public_url: cfg.public_url.clone(),
        read_only: cfg.read_only,
        password_file: password_file.to_owned(),
    };
    let mut args = Vec::new();
    if let Some(dir) = device_state_dir
        && !dir.trim().is_empty()
    {
        args.push("--state-dir".to_owned());
        args.push(dir.trim().to_owned());
    }
    args.extend(mcp_arguments(&svc_cfg));
    args
}

struct McpSupervisorHandle {
    stop: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
}

impl McpSupervisorHandle {
    fn stop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

impl Drop for McpSupervisorHandle {
    fn drop(&mut self) {
        self.stop();
    }
}

impl fmt::Debug for McpSupervisorHandle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("McpSupervisorHandle")
            .field("stopped", &self.stop.load(Ordering::SeqCst))
            .finish()
    }
}

#[allow(clippy::too_many_arguments)]
fn spawn_mcp_cli_supervisor<R: Runtime>(
    app: AppHandle<R>,
    inner: Arc<Mutex<ServicesInner>>,
    cli_path: PathBuf,
    cfg: PersistedMcpServerConfig,
    vault_path: String,
    device_state_dir: Option<String>,
    secret_dir: Option<PathBuf>,
    test_restart_delay_ms: Option<i32>,
) -> Result<McpSupervisorHandle, String> {
    let password_file = if cfg.password.trim().is_empty() {
        None
    } else {
        Some(McpPasswordFile::create(
            secret_dir.as_deref(),
            &cfg.password,
        )?)
    };
    let pw_path_str = password_file
        .as_ref()
        .map(McpPasswordFile::path_str)
        .unwrap_or_default();
    let args = build_mcp_cli_args(&cfg, &vault_path, device_state_dir.as_deref(), &pw_path_str);

    let stop = Arc::new(AtomicBool::new(false));
    let stop_flag = Arc::clone(&stop);

    let join = thread::Builder::new()
        .name(format!("brulion-mcp-sup-{}", cfg.port))
        .spawn(move || {
            // Keep password file alive for the supervisor's lifetime; wiped & unlinked on drop.
            let _password_guard = password_file;
            let mut consecutive_failures = 0i32;

            let emit_status = |inner: &Arc<Mutex<ServicesInner>>,
                               app: &AppHandle<R>,
                               vault_path: &str| {
                let dto = inner
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .mcp_dto(vault_path);
                let _ = app.emit(MCP_STATUS_EVENT, &dto);
            };

            while !stop_flag.load(Ordering::SeqCst) {
                let mut child = match Command::new(&cli_path)
                    .args(&args)
                    .stdin(Stdio::null())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped())
                    .spawn()
                {
                    Ok(c) => c,
                    Err(err) => {
                        let msg = format!("Cannot start {}: {err}", cli_path.display());
                        {
                            let mut guard = inner.lock().unwrap_or_else(|e| e.into_inner());
                            guard.mcp_state = "error".to_owned();
                            guard.mcp_live_endpoint.clear();
                            guard.mcp_error = msg.clone();
                            push_bounded_log(&mut guard.mcp_log, msg);
                        }
                        emit_status(&inner, &app, &vault_path);
                        break;
                    }
                };

                let last_stderr = Arc::new(Mutex::new(String::new()));
                let stderr_join = child.stderr.take().map(|stderr| {
                    let inner_err = Arc::clone(&inner);
                    let app_err = app.clone();
                    let vault_err = vault_path.clone();
                    let last_err = Arc::clone(&last_stderr);
                    thread::spawn(move || {
                        let reader = BufReader::new(stderr);
                        for line in reader.lines().map_while(Result::ok) {
                            let trimmed = line.trim();
                            if trimmed.is_empty() {
                                continue;
                            }
                            *last_err.lock().unwrap_or_else(|e| e.into_inner()) =
                                trimmed.to_owned();
                            {
                                let mut guard =
                                    inner_err.lock().unwrap_or_else(|e| e.into_inner());
                                push_bounded_log(&mut guard.mcp_log, trimmed);
                            }
                            let dto = inner_err
                                .lock()
                                .unwrap_or_else(|e| e.into_inner())
                                .mcp_dto(&vault_err);
                            let _ = app_err.emit(MCP_STATUS_EVENT, &dto);
                        }
                    })
                });

                let (startup_tx, startup_rx) = mpsc::channel::<McpStartupLine>();
                let stdout_join = child.stdout.take().map(|stdout| {
                    thread::spawn(move || {
                        let mut reader = BufReader::new(stdout);
                        let mut first_line = String::new();
                        if let Ok(n) = reader.read_line(&mut first_line)
                            && n > 0
                        {
                            let _ = startup_tx.send(parse_mcp_startup_line(&first_line));
                        }
                        // Drain remaining stdout so the child never blocks on a full pipe.
                        let mut sink = Vec::new();
                        let _ = reader.read_to_end(&mut sink);
                    })
                });

                let mut running_since: Option<Instant> = None;
                let mut refused = false;
                let handle_startup = |parsed: McpStartupLine,
                                      running_since: &mut Option<Instant>,
                                      refused: &mut bool| {
                    match parsed {
                        McpStartupLine::Ok { endpoint, tls, .. } => {
                            let effective = if endpoint.is_empty() {
                                default_mcp_endpoint(&cfg)
                            } else {
                                endpoint
                            };
                            *running_since = Some(Instant::now());
                            {
                                let mut guard = inner.lock().unwrap_or_else(|e| e.into_inner());
                                guard.mcp_state = "running".to_owned();
                                guard.mcp_live_endpoint = effective.clone();
                                guard.mcp_error.clear();
                                guard.mcp_failures = 0;
                                let mode = if cfg.read_only {
                                    "read-only"
                                } else {
                                    "read-write"
                                };
                                let proto = if tls { "HTTPS" } else { "HTTP" };
                                push_bounded_log(
                                    &mut guard.mcp_log,
                                    format!(
                                        "Remote MCP server running at {effective} ({proto}, {mode})."
                                    ),
                                );
                            }
                            emit_status(&inner, &app, &vault_path);
                        }
                        McpStartupLine::Refused(msg) => {
                            *refused = true;
                            {
                                let mut guard = inner.lock().unwrap_or_else(|e| e.into_inner());
                                guard.mcp_state = "error".to_owned();
                                guard.mcp_live_endpoint.clear();
                                guard.mcp_error = msg.clone();
                                push_bounded_log(
                                    &mut guard.mcp_log,
                                    format!("Remote MCP refused to start: {msg}"),
                                );
                            }
                            emit_status(&inner, &app, &vault_path);
                        }
                        McpStartupLine::Invalid(raw) => {
                            *refused = true;
                            let msg = format!(
                                "Remote MCP server returned unexpected startup output: {raw}"
                            );
                            {
                                let mut guard = inner.lock().unwrap_or_else(|e| e.into_inner());
                                guard.mcp_state = "error".to_owned();
                                guard.mcp_live_endpoint.clear();
                                guard.mcp_error = msg.clone();
                                push_bounded_log(&mut guard.mcp_log, msg);
                            }
                            emit_status(&inner, &app, &vault_path);
                        }
                    }
                };

                let exit_status = loop {
                    if let Ok(parsed) = startup_rx.try_recv() {
                        handle_startup(parsed, &mut running_since, &mut refused);
                        if refused {
                            let _ = child.kill();
                            let _ = child.wait();
                            break None;
                        }
                    }
                    if stop_flag.load(Ordering::SeqCst) {
                        let _ = child.kill();
                        let _ = child.wait();
                        break None;
                    }
                    match child.try_wait() {
                        Ok(Some(status)) => break Some(status),
                        Ok(None) => thread::sleep(MCP_POLL_INTERVAL),
                        Err(_) => break None,
                    }
                };

                if let Some(j) = stdout_join {
                    let _ = j.join();
                }
                if let Some(j) = stderr_join {
                    let _ = j.join();
                }
                if !refused
                    && let Ok(parsed) = startup_rx.try_recv()
                {
                    handle_startup(parsed, &mut running_since, &mut refused);
                }

                if stop_flag.load(Ordering::SeqCst) || refused {
                    break;
                }

                // Child exited unexpectedly while still enabled: apply exponential backoff.
                let ran_stably =
                    running_since.is_some_and(|started| started.elapsed() >= MCP_STABLE_DURATION);
                if ran_stably {
                    consecutive_failures = 0;
                }
                consecutive_failures += 1;

                let last_words = last_stderr
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .clone();
                let why = if !last_words.is_empty() {
                    last_words
                } else if let Some(status) = exit_status {
                    match status.code() {
                        Some(code) => format!("Remote MCP server exited (code {code})."),
                        None => "Remote MCP server terminated unexpectedly.".to_owned(),
                    }
                } else {
                    "Remote MCP server stopped unexpectedly.".to_owned()
                };

                if consecutive_failures >= MAX_CONSECUTIVE_FAILURES {
                    {
                        let mut guard = inner.lock().unwrap_or_else(|e| e.into_inner());
                        guard.mcp_failures = consecutive_failures;
                        guard.mcp_state = "error".to_owned();
                        guard.mcp_live_endpoint.clear();
                        guard.mcp_error = why.clone();
                        push_bounded_log(
                            &mut guard.mcp_log,
                            format!(
                                "Remote MCP stopped after {consecutive_failures} failures: {why}"
                            ),
                        );
                    }
                    emit_status(&inner, &app, &vault_path);
                    break;
                }

                let delay_ms = test_restart_delay_ms
                    .unwrap_or_else(|| restart_delay_ms(consecutive_failures - 1))
                    .max(1);
                {
                    let mut guard = inner.lock().unwrap_or_else(|e| e.into_inner());
                    guard.mcp_failures = consecutive_failures;
                    guard.mcp_state = "restarting".to_owned();
                    guard.mcp_live_endpoint.clear();
                    guard.mcp_error = why.clone();
                    push_bounded_log(
                        &mut guard.mcp_log,
                        format!(
                            "Remote MCP exited ({why}); restarting in {delay_ms} ms (attempt {consecutive_failures}/{MAX_CONSECUTIVE_FAILURES})."
                        ),
                    );
                }
                emit_status(&inner, &app, &vault_path);

                let sleep_until = Instant::now() + Duration::from_millis(delay_ms as u64);
                while Instant::now() < sleep_until && !stop_flag.load(Ordering::SeqCst) {
                    thread::sleep(MCP_POLL_INTERVAL);
                }
            }
        })
        .map_err(|e| format!("Failed to spawn Remote MCP supervisor thread: {e}"))?;

    Ok(McpSupervisorHandle {
        stop,
        join: Some(join),
    })
}

fn spawn_hook_http_server<R: Runtime>(
    app: AppHandle<R>,
    inner: Arc<Mutex<ServicesInner>>,
    bind_addr: SocketAddr,
    token: String,
    allowed_hosts: Vec<String>,
) -> Result<LoopbackServerHandle, String> {
    let listener =
        TcpListener::bind(bind_addr).map_err(|e| format!("Cannot bind {bind_addr}: {e}"))?;
    listener
        .set_nonblocking(true)
        .map_err(|e| format!("Cannot configure non-blocking Chat Hooks socket: {e}"))?;

    let stop = Arc::new(AtomicBool::new(false));
    let stop_flag = Arc::clone(&stop);
    let join = thread::Builder::new()
        .name(format!("brulion-hooks-{}", bind_addr.port()))
        .spawn(move || {
            while !stop_flag.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((mut stream, _peer)) => {
                        let req = match read_http_request(&mut stream) {
                            Ok(r) => r,
                            Err(HttpReadError::PayloadTooLarge) => {
                                write_http_json(
                                    &mut stream,
                                    413,
                                    "Payload Too Large",
                                    &json!({ "error": "Payload Too Large" }),
                                );
                                continue;
                            }
                            Err(HttpReadError::Invalid) => continue,
                        };
                        if !is_allowed_http_host(req.header("host"), &allowed_hosts) {
                            write_http_json(
                                &mut stream,
                                403,
                                "Forbidden",
                                &json!({ "error": "Forbidden Host header" }),
                            );
                            continue;
                        }
                        if req.method == "GET" && req.path == "/health" {
                            write_http_json(
                                &mut stream,
                                200,
                                "OK",
                                &json!({ "ok": true, "service": "brulion-chat-hooks" }),
                            );
                            continue;
                        }
                        let bearer = req
                            .header("authorization")
                            .and_then(|v| v.strip_prefix("Bearer "))
                            .or_else(|| req.header("x-brulion-hook-token"))
                            .unwrap_or("");
                        if !token.is_empty() && !same_token(bearer, &token) {
                            write_http_json(
                                &mut stream,
                                401,
                                "Unauthorized",
                                &json!({ "error": "Invalid hook token" }),
                            );
                            continue;
                        }
                        let vault = active_vault_path(&app);
                        if vault.is_empty() {
                            write_http_json(
                                &mut stream,
                                409,
                                "Conflict",
                                &json!({ "error": "No active vault open" }),
                            );
                            continue;
                        }
                        let body_trimmed = req.body.trim();
                        let text = if body_trimmed.is_empty() {
                            format!("Chat Hook ping on {}", req.path)
                        } else {
                            body_trimmed.to_owned()
                        };
                        let now = current_now();
                        match write_automation_output_to_vault(
                            &vault,
                            AutomationTargetMode::Journal,
                            "",
                            "Chat Hook",
                            &text,
                            &now,
                        ) {
                            Ok(path) => {
                                let _ = app.state::<AutomationRuntime>();
                                write_http_json(
                                    &mut stream,
                                    200,
                                    "OK",
                                    &json!({ "ok": true, "path": path }),
                                );
                                let mut guard = inner.lock().unwrap_or_else(|e| e.into_inner());
                                push_bounded_log(
                                    &mut guard.hook_log,
                                    format!("Hook {} {} -> {path}", req.method, req.path),
                                );
                            }
                            Err(err) => {
                                write_http_json(
                                    &mut stream,
                                    500,
                                    "Internal Server Error",
                                    &json!({ "error": err }),
                                );
                            }
                        }
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(ACCEPT_POLL_INTERVAL);
                    }
                    Err(_) => break,
                }
            }
        })
        .map_err(|e| format!("Failed to spawn Chat Hooks thread: {e}"))?;

    Ok(LoopbackServerHandle {
        stop,
        join: Some(join),
    })
}

// ---------------------------------------------------------------------------
// Tauri Commands — MCP Server Supervisor
// ---------------------------------------------------------------------------

/// Returns the current status, config, endpoint, and bounded log of the Remote MCP Server Supervisor.
#[tauri::command]
pub async fn mcp_supervisor_status<R: Runtime>(
    app: AppHandle<R>,
) -> Result<McpSupervisorStatusDto, String> {
    let app_clone = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let vault = active_vault_path(&app_clone);
        let runtime = app_clone.state::<ServicesRuntime>();
        let guard = runtime.inner.lock().unwrap_or_else(|e| e.into_inner());
        Ok::<_, String>(guard.mcp_dto(&vault))
    })
    .await
    .map_err(|e| format!("MCP status task failed: {e}"))?
}

/// Updates, persists, and applies Remote MCP Server Supervisor settings (starting/stopping as needed).
#[tauri::command]
pub async fn mcp_supervisor_configure<R: Runtime>(
    app: AppHandle<R>,
    input: McpSupervisorConfigInput,
) -> Result<McpSupervisorStatusDto, String> {
    if let Some(port) = input.port
        && port < 1024
    {
        return Err("MCP port must be between 1024 and 65535".to_owned());
    }
    let app_clone = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let runtime = app_clone.state::<ServicesRuntime>();
        {
            let mut guard = runtime.inner.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(enabled) = input.enabled {
                guard.mcp_config.enabled = enabled;
            }
            if let Some(port) = input.port {
                guard.mcp_config.port = port;
            }
            if let Some(public_url) = input.public_url {
                guard.mcp_config.public_url = public_url;
            }
            if let Some(read_only) = input.read_only {
                guard.mcp_config.read_only = read_only;
            }
            if input.clear_password {
                guard.mcp_config.password.clear();
            } else if let Some(pw) = input.password
                && !pw.trim().is_empty()
            {
                guard.mcp_config.password = pw.trim().to_owned();
            }
            guard.mcp_config.normalize();
            guard.persist_configs()?;
        }
        Ok::<_, String>(runtime.apply_mcp(&app_clone))
    })
    .await
    .map_err(|e| format!("MCP configure task failed: {e}"))?
}

/// Restarts the Remote MCP Server Supervisor and clears consecutive failure backoff.
#[tauri::command]
pub async fn mcp_supervisor_restart<R: Runtime>(
    app: AppHandle<R>,
) -> Result<McpSupervisorStatusDto, String> {
    let app_clone = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let runtime = app_clone.state::<ServicesRuntime>();
        {
            let mut guard = runtime.inner.lock().unwrap_or_else(|e| e.into_inner());
            guard.mcp_failures = 0;
            push_bounded_log(&mut guard.mcp_log, "Manual MCP restart requested.");
        }
        Ok::<_, String>(runtime.apply_mcp(&app_clone))
    })
    .await
    .map_err(|e| format!("MCP restart task failed: {e}"))?
}

/// Clears the bounded stderr/activity log buffer of the Remote MCP Server Supervisor.
#[tauri::command]
pub async fn mcp_supervisor_clear_log<R: Runtime>(
    app: AppHandle<R>,
) -> Result<McpSupervisorStatusDto, String> {
    let app_clone = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let vault = active_vault_path(&app_clone);
        let runtime = app_clone.state::<ServicesRuntime>();
        let mut guard = runtime.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard.mcp_log.clear();
        let dto = guard.mcp_dto(&vault);
        drop(guard);
        let _ = app_clone.emit(MCP_STATUS_EVENT, &dto);
        Ok::<_, String>(dto)
    })
    .await
    .map_err(|e| format!("MCP clear log task failed: {e}"))?
}

// ---------------------------------------------------------------------------
// Tauri Commands — Chat Hooks Server
// ---------------------------------------------------------------------------

/// Returns the current status, config, base URL, masked grant token, and log of the Chat Hooks Server.
#[tauri::command]
pub async fn hook_server_status<R: Runtime>(
    app: AppHandle<R>,
) -> Result<HookServerStatusDto, String> {
    let app_clone = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let runtime = app_clone.state::<ServicesRuntime>();
        let guard = runtime.inner.lock().unwrap_or_else(|e| e.into_inner());
        Ok::<_, String>(guard.hook_dto(None))
    })
    .await
    .map_err(|e| format!("Hook server status task failed: {e}"))?
}

/// Updates, persists, and applies Chat Hooks Server settings.
#[tauri::command]
pub async fn hook_server_configure<R: Runtime>(
    app: AppHandle<R>,
    input: HookServerConfigInput,
) -> Result<HookServerStatusDto, String> {
    if let Some(port) = input.port
        && port < 1024
    {
        return Err("Chat Hooks port must be between 1024 and 65535".to_owned());
    }
    let app_clone = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let runtime = app_clone.state::<ServicesRuntime>();
        {
            let mut guard = runtime.inner.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(enabled) = input.enabled {
                guard.hook_config.enabled = enabled;
            }
            if let Some(address) = input.address {
                guard.hook_config.address = if address.trim() == "tailnet" {
                    "tailnet".to_owned()
                } else {
                    String::new()
                };
            }
            if let Some(port) = input.port {
                guard.hook_config.port = port;
            }
            if let Some(public_url) = input.public_url {
                guard.hook_config.public_url = public_url;
            }
            if guard.hook_config.token.is_empty() {
                guard.hook_config.token = new_token();
            }
            guard.hook_config.normalize();
            guard.persist_configs()?;
        }
        Ok::<_, String>(runtime.apply_hook_server(&app_clone, None))
    })
    .await
    .map_err(|e| format!("Hook server configure task failed: {e}"))?
}

/// Restarts the Chat Hooks Server.
#[tauri::command]
pub async fn hook_server_restart<R: Runtime>(
    app: AppHandle<R>,
) -> Result<HookServerStatusDto, String> {
    let app_clone = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let runtime = app_clone.state::<ServicesRuntime>();
        {
            let mut guard = runtime.inner.lock().unwrap_or_else(|e| e.into_inner());
            push_bounded_log(&mut guard.hook_log, "Manual Chat Hooks restart requested.");
        }
        Ok::<_, String>(runtime.apply_hook_server(&app_clone, None))
    })
    .await
    .map_err(|e| format!("Hook server restart task failed: {e}"))?
}

/// Rotates the scoped `BRULION_APP_HOOK_TOKEN`, persists it, restarts if active, and returns the
/// fresh token once in `revealedToken`.
#[tauri::command]
pub async fn hook_server_rotate_token<R: Runtime>(
    app: AppHandle<R>,
) -> Result<HookServerStatusDto, String> {
    let app_clone = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let runtime = app_clone.state::<ServicesRuntime>();
        let fresh = new_token();
        {
            let mut guard = runtime.inner.lock().unwrap_or_else(|e| e.into_inner());
            guard.hook_config.token = fresh.clone();
            guard.persist_configs()?;
            push_bounded_log(&mut guard.hook_log, "Chat Hooks grant token rotated.");
        }
        Ok::<_, String>(runtime.apply_hook_server(&app_clone, Some(fresh)))
    })
    .await
    .map_err(|e| format!("Hook token rotate task failed: {e}"))?
}

/// Clears the bounded log buffer of the Chat Hooks Server.
#[tauri::command]
pub async fn hook_server_clear_log<R: Runtime>(
    app: AppHandle<R>,
) -> Result<HookServerStatusDto, String> {
    let app_clone = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let runtime = app_clone.state::<ServicesRuntime>();
        let mut guard = runtime.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard.hook_log.clear();
        let dto = guard.hook_dto(None);
        drop(guard);
        let _ = app_clone.emit(HOOK_SERVER_STATUS_EVENT, &dto);
        Ok::<_, String>(dto)
    })
    .await
    .map_err(|e| format!("Hook clear log task failed: {e}"))?
}

#[cfg(test)]
mod tests {
    use super::*;
    use brulion_app_services::hookserver::DEFAULT_HOOK_PORT;
    use brulion_app_services::mcpserver::DEFAULT_MCP_PORT;

    #[test]
    fn default_ports_match_brulion_app_services() {
        assert_eq!(DEFAULT_MCP_PORT, 8780);
        assert_eq!(DEFAULT_HOOK_PORT, 8791);
        assert_eq!(restart_delay_ms(0), 1000);
        assert_eq!(restart_delay_ms(1), 2000);
        assert_eq!(restart_delay_ms(10), 60_000);
    }

    #[test]
    fn services_inner_builds_cli_previews_and_masks_tokens() {
        let mut inner = ServicesInner::with_state_path(None);
        inner.mcp_config.password = "tajne-hasło-żółć-9876".to_owned();
        let mcp = inner.mcp_dto("/vault/demo");
        assert_eq!(mcp.port, 8780);
        assert!(mcp.cli_command_preview.contains("mcp serve"));
        assert!(
            !mcp.cli_command_preview.contains("tajne-hasło-żółć-9876"),
            "CLI preview must never leak the raw password"
        );
        assert!(mcp.has_password);
        assert_eq!(mcp.endpoint, "http://127.0.0.1:8780/mcp");

        let hook = inner.hook_dto(None);
        assert_eq!(hook.port, 8791);
        assert_eq!(hook.token_env_var, "BRULION_APP_HOOK_TOKEN");
        assert!(!hook.masked_token.is_empty());
        assert!(hook.cli_command_preview.contains("app hooks serve"));
    }

    #[test]
    fn host_header_validation_blocks_dns_rebinding() {
        assert!(is_allowed_http_host(Some("127.0.0.1:8791"), &[]));
        assert!(is_allowed_http_host(Some("localhost:8791"), &[]));
        assert!(is_allowed_http_host(Some("[::1]:8791"), &[]));
        assert!(is_allowed_http_host(
            Some("box.tail1234.ts.net:8791"),
            &["box.tail1234.ts.net".to_owned()]
        ));
        assert!(!is_allowed_http_host(Some("evil.attacker.com:8791"), &[]));
        assert!(!is_allowed_http_host(None, &[]));
    }

    #[test]
    fn mcp_cli_discovery_and_args_include_state_dir_and_never_leak_password() {
        let tmp = tempfile::tempdir().unwrap();
        let empty_dir = tmp.path().join("empty");
        let bin_dir = tmp.path().join("bin");
        std::fs::create_dir_all(&empty_dir).unwrap();
        std::fs::create_dir_all(&bin_dir).unwrap();
        let bin_name = if cfg!(windows) {
            "brulion-cli.exe"
        } else {
            "brulion-cli"
        };
        let cli_file = bin_dir.join(bin_name);
        std::fs::write(&cli_file, b"fake").unwrap();

        assert_eq!(
            find_brulion_cli_in_dirs(std::slice::from_ref(&empty_dir)),
            None
        );
        assert_eq!(
            find_brulion_cli_in_dirs(&[empty_dir, bin_dir]),
            Some(cli_file)
        );

        let cfg = PersistedMcpServerConfig {
            enabled: true,
            port: 9123,
            public_url: "https://notes.example.com".to_owned(),
            read_only: true,
            password: "sekret-zażółć-12345".to_owned(),
        };
        let args = build_mcp_cli_args(
            &cfg,
            "/tmp/Notatnik Żółć",
            Some("/tmp/state-dir"),
            "/tmp/pw.secret",
        );
        assert_eq!(&args[0..2], &["--state-dir", "/tmp/state-dir"]);
        assert!(args.contains(&"--compact".to_owned()));
        assert!(args.contains(&"--vault".to_owned()));
        assert!(args.contains(&"/tmp/Notatnik Żółć".to_owned()));
        assert!(args.contains(&"mcp".to_owned()));
        assert!(args.contains(&"serve".to_owned()));
        assert!(args.contains(&"--port".to_owned()));
        assert!(args.contains(&"9123".to_owned()));
        assert!(args.contains(&"--public-url".to_owned()));
        assert!(args.contains(&"https://notes.example.com".to_owned()));
        assert!(args.contains(&"--read-only".to_owned()));
        assert!(args.contains(&"--password-file".to_owned()));
        assert!(args.contains(&"/tmp/pw.secret".to_owned()));
        assert!(
            !args.iter().any(|a| a.contains("sekret-zażółć")),
            "raw password must never appear in argv: {args:?}"
        );
    }

    #[test]
    fn mcp_password_file_writes_owner_only_utf8_and_removes_on_drop() {
        let tmp = tempfile::tempdir().unwrap();
        let secret = "hasło-zażółć-gęślą-jaźń-2026";
        let path_copy = {
            let pf = McpPasswordFile::create(Some(tmp.path()), secret).unwrap();
            let p = pf.path.clone();
            assert!(p.is_file());
            let contents = std::fs::read_to_string(&p).unwrap();
            assert_eq!(contents.trim_end(), secret);
            assert!(format!("{pf:?}").contains("<redacted>"));
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let mode = std::fs::metadata(&p).unwrap().permissions().mode() & 0o777;
                assert_eq!(mode, 0o600, "password file must be 0600, got {:o}", mode);
            }
            p
        };
        assert!(
            !path_copy.exists(),
            "password file must be removed when guard drops"
        );
    }

    #[test]
    fn mcp_startup_line_parses_ok_refused_and_invalid_json() {
        let ok_line = r#"{"ok":true,"command":"mcp.serve","vault":"/v","result":{"endpoint":"https://notes.example.com/mcp","port":8780,"tls":true,"readOnly":false},"warnings":[]}"#;
        assert_eq!(
            parse_mcp_startup_line(ok_line),
            McpStartupLine::Ok {
                endpoint: "https://notes.example.com/mcp".to_owned(),
                port: Some(8780),
                tls: true,
            }
        );

        let refused_line = r#"{"ok":false,"command":"mcp.serve","error":{"code":"cannot_serve","message":"No password is set: run brulion-cli mcp password first"}}"#;
        assert_eq!(
            parse_mcp_startup_line(refused_line),
            McpStartupLine::Refused(
                "No password is set: run brulion-cli mcp password first".to_owned()
            )
        );

        assert!(matches!(
            parse_mcp_startup_line("not valid json"),
            McpStartupLine::Invalid(_)
        ));
    }

    #[test]
    fn mcp_supervisor_fails_closed_when_vault_closed_app_locked_or_cli_missing() {
        // 1. No vault open -> explicit `error`.
        let app_no_vault = tauri::test::mock_app();
        app_no_vault.manage(Mutex::new(AppBackend::new()));
        let rt_no_vault = ServicesRuntime::with_state_path(None);
        rt_no_vault.inner.lock().unwrap().mcp_config.enabled = true;
        let dto_no_vault = rt_no_vault.apply_mcp_with_cli(
            app_no_vault.handle(),
            Some(PathBuf::from("/bin/true")),
            None,
        );
        assert_eq!(dto_no_vault.state, "error");
        assert!(
            dto_no_vault.error.contains("notebook"),
            "{}",
            dto_no_vault.error
        );

        // 2. Open vault, missing `brulion-cli` -> explicit `error` (never falls back to a stub!).
        let tmp = tempfile::tempdir().unwrap();
        let vault_dir = tmp.path().join("vault");
        std::fs::create_dir_all(&vault_dir).unwrap();
        let app = tauri::test::mock_app();
        app.manage(Mutex::new(AppBackend::with_paths(
            None,
            Some(vault_dir),
            None,
        )));
        let rt = ServicesRuntime::with_state_path(None);
        rt.inner.lock().unwrap().mcp_config.enabled = true;
        let dto_no_cli = rt.apply_mcp_with_cli(app.handle(), None, None);
        assert_eq!(dto_no_cli.state, "error");
        assert!(
            dto_no_cli.error.contains("brulion-cli"),
            "{}",
            dto_no_cli.error
        );

        // 3. Open vault, app locked -> explicit `error` (fail closed!).
        {
            let state = app.state::<Mutex<AppBackend>>();
            let mut backend = state.lock().unwrap();
            backend
                .dispatch(
                    "lock.configure",
                    json!({ "newPassphrase": "hasło-ąćę-4829" }),
                )
                .unwrap();
            backend.dispatch("lock.lock", json!({})).unwrap();
        }
        let dto_locked =
            rt.apply_mcp_with_cli(app.handle(), Some(PathBuf::from("/bin/true")), None);
        assert_eq!(dto_locked.state, "error");
        assert!(dto_locked.error.contains("locked"), "{}", dto_locked.error);
    }

    #[cfg(unix)]
    fn write_exec_script(dir: &Path, name: &str, body: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let path = dir.join(name);
        std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    #[cfg(unix)]
    #[test]
    fn mcp_supervisor_spawns_parses_startup_streams_stderr_and_stops_cleanly() {
        let tmp = tempfile::tempdir().unwrap();
        let vault_dir = tmp.path().join("Notatnik Żółć");
        std::fs::create_dir_all(&vault_dir).unwrap();
        let args_dump = tmp.path().join("received-args.txt");
        let pw_dump = tmp.path().join("received-pw.txt");

        let script = write_exec_script(
            tmp.path(),
            "fake-brulion-cli",
            &format!(
                r#"printf '%s\n' "$@" > "{}"
prev=""
for a in "$@"; do
  if [ "$prev" = "--password-file" ]; then
    cat "$a" > "{}"
  fi
  prev="$a"
done
printf '%s\n' '{{"ok":true,"command":"mcp.serve","vault":"v","result":{{"endpoint":"https://mcp.example.test/mcp","port":9876,"tls":true,"readOnly":true}},"warnings":[]}}'
printf '%s\n' 'serving notebook (zażółć gęślą jaźń)' >&2
sleep 30"#,
                args_dump.display(),
                pw_dump.display()
            ),
        );

        let app = tauri::test::mock_app();
        app.manage(Mutex::new(AppBackend::with_paths(
            None,
            Some(vault_dir),
            None,
        )));
        let rt = ServicesRuntime::with_state_path(Some(tmp.path().join("shell-state.json")));
        {
            let mut guard = rt.inner.lock().unwrap();
            guard.mcp_config.enabled = true;
            guard.mcp_config.port = 9876;
            guard.mcp_config.read_only = true;
            guard.mcp_config.password = "sekret-żółć-9999".to_owned();
        }

        let dto = rt.apply_mcp_with_cli(app.handle(), Some(script), None);
        assert_eq!(dto.state, "running", "error: {}", dto.error);
        assert_eq!(dto.endpoint, "https://mcp.example.test/mcp");
        assert_eq!(dto.failures, 0);

        // Wait briefly for stderr drainer thread to flush the log line.
        let deadline = Instant::now() + Duration::from_secs(2);
        let mut saw_stderr = false;
        while Instant::now() < deadline {
            if rt
                .inner
                .lock()
                .unwrap()
                .mcp_log
                .iter()
                .any(|l| l.contains("zażółć gęślą jaźń"))
            {
                saw_stderr = true;
                break;
            }
            thread::sleep(Duration::from_millis(20));
        }
        assert!(saw_stderr, "expected stderr line in mcp_log");

        // Verify password reached `--password-file` cleanly and never leaked into argv.
        let recorded_args = std::fs::read_to_string(&args_dump).unwrap();
        assert!(recorded_args.contains("--password-file"));
        assert!(!recorded_args.contains("sekret-żółć-9999"));
        let recorded_pw = std::fs::read_to_string(&pw_dump).unwrap();
        assert_eq!(recorded_pw.trim(), "sekret-żółć-9999");

        // Stop cleanly kills child and clears live endpoint.
        rt.stop_all();
        let after = rt.inner.lock().unwrap().mcp_dto("");
        assert_eq!(after.state, "off");
        assert_eq!(after.endpoint, "http://127.0.0.1:9876/mcp");
    }

    #[cfg(unix)]
    #[test]
    fn mcp_supervisor_stops_without_looping_on_refusal_and_caps_crash_backoff() {
        let tmp = tempfile::tempdir().unwrap();
        let vault_dir = tmp.path().join("vault");
        std::fs::create_dir_all(&vault_dir).unwrap();
        let app = tauri::test::mock_app();
        app.manage(Mutex::new(AppBackend::with_paths(
            None,
            Some(vault_dir),
            None,
        )));

        // 1. Startup JSON refusal (`ok: false`) transitions immediately to `error` with 0 restarts.
        let count_refuse = tmp.path().join("refuse-count.txt");
        let refuse_script = write_exec_script(
            tmp.path(),
            "refuse-cli",
            &format!(
                r#"printf 'x\n' >> "{}"
printf '%s\n' '{{"ok":false,"command":"mcp.serve","error":{{"code":"cannot_serve","message":"No password is set"}}}}'
exit 5"#,
                count_refuse.display()
            ),
        );
        let rt = ServicesRuntime::with_state_path(None);
        rt.inner.lock().unwrap().mcp_config.enabled = true;
        let dto = rt.apply_mcp_with_cli(app.handle(), Some(refuse_script), Some(15));
        assert_eq!(dto.state, "error");
        assert!(dto.error.contains("No password is set"), "{}", dto.error);
        thread::sleep(Duration::from_millis(80));
        let launches = std::fs::read_to_string(&count_refuse)
            .unwrap()
            .lines()
            .count();
        assert_eq!(launches, 1, "refused server must not spin-restart");
        rt.stop_all();

        // 2. Repeated crashes back off and stop after MAX_CONSECUTIVE_FAILURES (5).
        let count_crash = tmp.path().join("crash-count.txt");
        let crash_script = write_exec_script(
            tmp.path(),
            "crash-cli",
            &format!(
                r#"printf 'x\n' >> "{}"
printf '%s\n' 'fatal crash żółć' >&2
exit 1"#,
                count_crash.display()
            ),
        );
        rt.inner.lock().unwrap().mcp_config.enabled = true;
        let _ = rt.apply_mcp_with_cli(app.handle(), Some(crash_script), Some(15));
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            let guard = rt.inner.lock().unwrap();
            if guard.mcp_state == "error" && guard.mcp_failures >= MAX_CONSECUTIVE_FAILURES {
                break;
            }
            drop(guard);
            thread::sleep(Duration::from_millis(20));
        }
        let final_guard = rt.inner.lock().unwrap();
        assert_eq!(final_guard.mcp_state, "error");
        assert_eq!(final_guard.mcp_failures, MAX_CONSECUTIVE_FAILURES);
        assert!(
            final_guard.mcp_error.contains("fatal crash żółć"),
            "{}",
            final_guard.mcp_error
        );
        drop(final_guard);
        let crash_runs = std::fs::read_to_string(&count_crash)
            .unwrap()
            .lines()
            .count();
        assert_eq!(crash_runs, MAX_CONSECUTIVE_FAILURES as usize);
        rt.stop_all();
    }

    #[test]
    fn hook_server_tailnet_bind_resolves_tailnet_ip_or_errors_cleanly() {
        // Without a detected Tailscale IP, tailnet mode MUST return an error (never silently bind 127.0.0.1).
        let missing = resolve_hook_bind_addr("tailnet", 8791, None);
        assert!(missing.is_err());

        // With a detected Tailscale status JSON, parses both DNS name and tailnet IP and binds that IP.
        let status_json = br#"{"Self":{"DNSName":"workstation.tail1234.ts.net.","TailscaleIPs":["100.64.10.5","fd7a:115c:a1e0::5"]}}"#;
        let (dns, ip) = parse_tailscale_status_self(status_json);
        assert_eq!(dns, "workstation.tail1234.ts.net");
        let bound = resolve_hook_bind_addr("tailnet", 8791, ip).unwrap();
        assert_eq!(bound, "100.64.10.5:8791".parse::<SocketAddr>().unwrap());

        // Local mode binds 127.0.0.1.
        let local = resolve_hook_bind_addr("local", 8791, None).unwrap();
        assert_eq!(local, "127.0.0.1:8791".parse::<SocketAddr>().unwrap());
    }

    #[test]
    fn hook_server_skips_tailscale_probe_when_isolated_profile_disables_probing() {
        let mut called = false;
        let disabled = detect_tailnet_info_with(true, || {
            called = true;
            (
                "host.tail0000.ts.net".to_owned(),
                Some("100.64.0.42".parse::<IpAddr>().unwrap()),
            )
        });
        assert!(
            !called,
            "isolated profile must never invoke tailscale probe"
        );
        assert_eq!(disabled, (String::new(), None));

        let enabled = detect_tailnet_info_with(false, || {
            called = true;
            (
                "host.tail0000.ts.net".to_owned(),
                Some("100.64.0.42".parse::<IpAddr>().unwrap()),
            )
        });
        assert!(called);
        assert_eq!(
            enabled,
            (
                "host.tail0000.ts.net".to_owned(),
                Some("100.64.0.42".parse::<IpAddr>().unwrap()),
            )
        );
    }
}
