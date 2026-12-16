//! Built-in Remote MCP Server Supervisor (`brulion_app_services::mcpserver`) and Chat Hooks
//! Server (`brulion_app_services::hookserver`) for the native Tauri shell (desktop + Android).
//!
//! Security and cross-platform invariants:
//! * Zero unsafe code (`#![forbid(unsafe_code)]`) and zero desktop-only APIs — builds cleanly on
//!   Linux, Windows, macOS, and `aarch64-linux-android`.
//! * Uses `brulion_app_services::mcpserver::{DEFAULT_MCP_PORT, MAX_LOG_LINES, McpConfig,
//!   mcp_arguments, restart_delay_ms}` and `brulion_app_services::hookserver::{DEFAULT_HOOK_PORT,
//!   HOOK_TOKEN_VARIABLE, HookConfig, HookLaunch, hook_arguments}` directly.
//! * Passwords and hook grant tokens are never echoed in logs or `Debug` output; hook tokens are
//!   compared in constant time via `brulion_webhook::same_token`.
//! * When `brulion-cli` is present alongside the app or on `PATH` (desktop), the supervisor can
//!   spawn `brulion-cli mcp serve` with exponential backoff (`1s, 2s, 4s ... 60s`, max 5 failures);
//!   otherwise an integrated pure-Rust loopback HTTP MCP JSON-RPC / Chat Hooks server provides
//!   immediate zero-setup operation on `127.0.0.1:<port>`.

#![forbid(unsafe_code)]

use std::collections::VecDeque;
use std::fmt;
use std::io::{Read, Write};
use std::net::{IpAddr, SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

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
        McpSupervisorStatusDto {
            available: true,
            enabled: cfg.enabled,
            state: self.mcp_state.clone(),
            port: cfg.port,
            public_url: cfg.public_url.clone(),
            endpoint: default_mcp_endpoint(cfg),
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
    mcp_handle: Mutex<Option<LoopbackServerHandle>>,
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
        guard.hook_state = "off".to_owned();
        guard.hook_bound_addr = None;
    }

    pub fn apply_mcp<R: Runtime>(&self, app: &AppHandle<R>) -> McpSupervisorStatusDto {
        let vault_path = active_vault_path(app);
        // Stop existing listener first.
        if let Some(mut old) = self
            .mcp_handle
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        {
            old.stop();
        }

        let (enabled, port, read_only, password, allowed_hosts) = {
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if !guard.mcp_config.enabled {
                guard.mcp_state = "off".to_owned();
                guard.mcp_error.clear();
                guard.mcp_failures = 0;
                push_bounded_log(&mut guard.mcp_log, "MCP server stopped.");
                let dto = guard.mcp_dto(&vault_path);
                drop(guard);
                let _ = app.emit(MCP_STATUS_EVENT, &dto);
                return dto;
            }
            guard.mcp_state = "starting".to_owned();
            guard.mcp_error.clear();
            let mut allowed_hosts = Vec::new();
            if let Some(h) = extract_host_from_url(&guard.mcp_config.public_url) {
                allowed_hosts.push(h);
            }
            (
                guard.mcp_config.enabled,
                guard.mcp_config.port,
                guard.mcp_config.read_only,
                guard.mcp_config.password.clone(),
                allowed_hosts,
            )
        };

        if !enabled {
            let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            return guard.mcp_dto(&vault_path);
        }

        match spawn_mcp_http_server(
            app.clone(),
            Arc::clone(&self.inner),
            port,
            read_only,
            password,
            allowed_hosts,
        ) {
            Ok(handle) => {
                *self.mcp_handle.lock().unwrap_or_else(|e| e.into_inner()) = Some(handle);
                let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                guard.mcp_state = "running".to_owned();
                guard.mcp_error.clear();
                guard.mcp_failures = 0;
                let endpoint = default_mcp_endpoint(&guard.mcp_config);
                push_bounded_log(
                    &mut guard.mcp_log,
                    format!(
                        "MCP server listening at {endpoint} ({}).",
                        if read_only { "read-only" } else { "read-write" }
                    ),
                );
                let dto = guard.mcp_dto(&vault_path);
                drop(guard);
                let _ = app.emit(MCP_STATUS_EVENT, &dto);
                dto
            }
            Err(err) => {
                let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                guard.mcp_failures = (guard.mcp_failures + 1).min(MAX_CONSECUTIVE_FAILURES);
                guard.mcp_state = if guard.mcp_failures < MAX_CONSECUTIVE_FAILURES {
                    "restarting".to_owned()
                } else {
                    "error".to_owned()
                };
                guard.mcp_error = err.clone();
                push_bounded_log(&mut guard.mcp_log, format!("MCP start failed: {err}"));
                let dto = guard.mcp_dto(&vault_path);
                drop(guard);
                let _ = app.emit(MCP_STATUS_EVENT, &dto);
                dto
            }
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
    write_http_json_with_headers(stream, status, reason, "", payload);
}

/// [`write_http_json`] with extra header lines (each ending in `\r\n`).
fn write_http_json_with_headers(
    stream: &mut TcpStream,
    status: u16,
    reason: &str,
    extra_headers: &str,
    payload: &JsonValue,
) {
    let body = payload.to_string();
    let resp = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json; charset=utf-8\r\n{extra_headers}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(resp.as_bytes());
    let _ = stream.flush();
}

/// Pure JSON-RPC dispatcher for the integrated MCP server endpoint (`/mcp`).
pub fn handle_mcp_jsonrpc_request(
    req_json: &JsonValue,
    read_only: bool,
    vault_path: &str,
) -> JsonValue {
    handle_mcp_jsonrpc_request_with_backend(req_json, read_only, vault_path, None)
}

/// JSON-RPC dispatcher for the integrated MCP server endpoint (`/mcp`) wired to `AppBackend`
/// for real `search_notes` and `list_pages` execution.
pub fn handle_mcp_jsonrpc_request_with_backend(
    req_json: &JsonValue,
    read_only: bool,
    vault_path: &str,
    backend: Option<&mut AppBackend>,
) -> JsonValue {
    let id = req_json.get("id").cloned().unwrap_or(JsonValue::Null);
    let method = req_json
        .get("method")
        .and_then(JsonValue::as_str)
        .unwrap_or("");
    match method {
        "initialize" => json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": {
                "protocolVersion": "2024-11-05",
                "capabilities": { "tools": {} },
                "serverInfo": {
                    "name": "brulion-mcp",
                    "version": env!("CARGO_PKG_VERSION"),
                }
            }
        }),
        "notifications/initialized" | "ping" => json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": {}
        }),
        "tools/list" => {
            let mut tools = vec![
                json!({
                    "name": "search_notes",
                    "description": "Search pages in the active Brulion notebook",
                    "inputSchema": {
                        "type": "object",
                        "properties": {
                            "query": { "type": "string" },
                            "limit": { "type": "integer" }
                        },
                        "required": ["query"]
                    }
                }),
                json!({
                    "name": "list_pages",
                    "description": "List notebook pages",
                    "inputSchema": {
                        "type": "object",
                        "properties": {
                            "query": { "type": "string" }
                        }
                    }
                }),
            ];
            if !read_only {
                tools.push(json!({
                    "name": "append_daily",
                    "description": "Append a Markdown note into today's journal",
                    "inputSchema": {
                        "type": "object",
                        "properties": { "text": { "type": "string" } },
                        "required": ["text"]
                    }
                }));
            }
            json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": { "tools": tools }
            })
        }
        "tools/call" => {
            let name = req_json
                .pointer("/params/name")
                .and_then(JsonValue::as_str)
                .unwrap_or("");
            if name == "append_daily" && read_only {
                return json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "error": { "code": -32001, "message": "MCP server is in read-only mode" }
                });
            }
            if vault_path.is_empty() {
                return json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "error": { "code": -32002, "message": "No active notebook open" }
                });
            }
            // Every tool reads or writes the notebook: refuse them all while the app is locked.
            // `append_daily` writes through its own `Vault`, so the shell's lock does not cover
            // it; with no backend to ask, fail closed.
            let Some(backend) = backend else {
                return json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "error": { "code": -32002, "message": "Notebook backend is unavailable" }
                });
            };
            let locked = backend
                .dispatch("lock.status", json!({}))
                .map_or(true, |status| {
                    status.get("locked").and_then(JsonValue::as_bool) != Some(false)
                });
            if locked {
                return json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "error": { "code": -32004, "message": "Application is locked. Unlock Brulion before using MCP tools." }
                });
            }
            match name {
                "append_daily" => {
                    let text = req_json
                        .pointer("/params/arguments/text")
                        .and_then(JsonValue::as_str)
                        .unwrap_or("")
                        .trim();
                    let now = current_now();
                    match write_automation_output_to_vault(
                        vault_path,
                        AutomationTargetMode::Journal,
                        "",
                        "MCP Note",
                        text,
                        &now,
                    ) {
                        Ok(path) => json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "result": {
                                "content": [{ "type": "text", "text": format!("Appended to {path}") }]
                            }
                        }),
                        Err(e) => json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "error": { "code": -32003, "message": e }
                        }),
                    }
                }
                "search_notes" => {
                    let query = req_json
                        .pointer("/params/arguments/query")
                        .and_then(JsonValue::as_str)
                        .unwrap_or("")
                        .trim();
                    if query.is_empty() {
                        return json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "error": { "code": -32602, "message": "Missing required argument 'query'" }
                        });
                    }
                    let limit = req_json
                        .pointer("/params/arguments/limit")
                        .and_then(JsonValue::as_u64)
                        .map(|n| usize::try_from(n.clamp(1, 100)).unwrap_or(20))
                        .unwrap_or(20);
                    match backend
                        .dispatch("search.query", json!({ "query": query, "limit": limit }))
                    {
                        Ok(val) => {
                            let results = val
                                .get("results")
                                .and_then(JsonValue::as_array)
                                .cloned()
                                .unwrap_or_default();
                            let formatted = serde_json::to_string_pretty(&json!({
                                "query": query,
                                "total": val.get("total").and_then(JsonValue::as_u64).unwrap_or(results.len() as u64),
                                "results": results,
                            }))
                            .unwrap_or_else(|_| val.to_string());
                            json!({
                                "jsonrpc": "2.0",
                                "id": id,
                                "result": {
                                    "content": [{ "type": "text", "text": formatted }]
                                }
                            })
                        }
                        Err(e) => json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "error": { "code": -32003, "message": format!("{e:?}") }
                        }),
                    }
                }
                "list_pages" => {
                    let query = req_json
                        .pointer("/params/arguments/query")
                        .and_then(JsonValue::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty());
                    let params = match query {
                        Some(q) => json!({ "query": q }),
                        None => json!({}),
                    };
                    match backend.dispatch("pages.listMeta", params) {
                        Ok(val) => {
                            let pages = val
                                .get("pages")
                                .and_then(JsonValue::as_array)
                                .cloned()
                                .unwrap_or_default();
                            let formatted = serde_json::to_string_pretty(&json!({
                                "total": pages.len(),
                                "pages": pages,
                            }))
                            .unwrap_or_else(|_| val.to_string());
                            json!({
                                "jsonrpc": "2.0",
                                "id": id,
                                "result": {
                                    "content": [{ "type": "text", "text": formatted }]
                                }
                            })
                        }
                        Err(e) => json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "error": { "code": -32003, "message": format!("{e:?}") }
                        }),
                    }
                }
                other => json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "error": { "code": -32602, "message": format!("Unknown MCP tool: {other}") }
                }),
            }
        }
        _ => json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": { "code": -32601, "message": format!("Method not found: {method}") }
        }),
    }
}

/// Whether a browser `Origin` may call the MCP server: the desktop app's own webview, or an
/// `http(s)` origin whose host is one of the explicitly configured public hosts. Loopback web
/// origins are not allowed: any local web page could otherwise write into the notebook.
fn is_allowed_mcp_origin(origin: &str, allowed_hosts: &[String]) -> bool {
    let origin = origin.trim();
    if matches!(
        origin.to_ascii_lowercase().as_str(),
        "tauri://localhost" | "http://tauri.localhost" | "https://tauri.localhost"
    ) {
        return true;
    }
    let Some(rest) = origin
        .strip_prefix("https://")
        .or_else(|| origin.strip_prefix("http://"))
    else {
        return false;
    };
    if rest.is_empty() || rest.contains(['/', '@', '?', '#']) {
        return false;
    }
    let host = if let Some(bracketed) = rest.strip_prefix('[') {
        bracketed.split(']').next().unwrap_or("")
    } else {
        rest.rsplit_once(':').map_or(rest, |(h, _)| h)
    };
    !host.is_empty()
        && allowed_hosts
            .iter()
            .any(|allowed| allowed.eq_ignore_ascii_case(host))
}

/// Whether `Content-Type` is `application/json`, parameters (`; charset=utf-8`) allowed.
fn is_json_content_type(value: Option<&str>) -> bool {
    value
        .and_then(|v| v.split(';').next())
        .is_some_and(|media| media.trim().eq_ignore_ascii_case("application/json"))
}

fn handle_mcp_http_stream<F>(
    stream: &mut TcpStream,
    read_only: bool,
    password: &str,
    allowed_hosts: &[String],
    dispatch_jsonrpc: F,
) -> Option<String>
where
    F: FnOnce(&JsonValue) -> JsonValue,
{
    let req = match read_http_request(stream) {
        Ok(r) => r,
        Err(HttpReadError::PayloadTooLarge) => {
            write_http_json(
                stream,
                413,
                "Payload Too Large",
                &json!({ "error": "Payload Too Large" }),
            );
            return None;
        }
        Err(HttpReadError::Invalid) => return None,
    };

    if !is_allowed_http_host(req.header("host"), allowed_hosts) {
        write_http_json(
            stream,
            403,
            "Forbidden",
            &json!({ "error": "Forbidden Host header" }),
        );
        return None;
    }

    // CSRF: a browser always sends `Origin` on a cross-site POST (even a no-cors "simple"
    // request), while non-browser MCP clients send none. Only the app's own webview and
    // explicitly configured public origins may call the server from a browser.
    if let Some(origin) = req.header("origin")
        && !is_allowed_mcp_origin(origin, allowed_hosts)
    {
        write_http_json(
            stream,
            403,
            "Forbidden",
            &json!({ "error": "Forbidden Origin header" }),
        );
        return None;
    }

    let path = req.path.split(['?', '#']).next().unwrap_or("");
    let path = match path.trim_end_matches('/') {
        "" => "/",
        p => p,
    };

    if req.method == "GET" && path == "/health" {
        write_http_json(
            stream,
            200,
            "OK",
            &json!({ "ok": true, "service": "brulion-mcp", "readOnly": read_only }),
        );
        return None;
    }

    if path != "/mcp" {
        write_http_json(stream, 404, "Not Found", &json!({ "error": "Not Found" }));
        return None;
    }

    if !password.is_empty() {
        let auth = req.header("authorization").unwrap_or("");
        let given = auth.strip_prefix("Bearer ").unwrap_or("");
        if !same_token(given, password) {
            write_http_json(
                stream,
                401,
                "Unauthorized",
                &json!({ "error": "Unauthorized" }),
            );
            return None;
        }
    }

    if req.method != "POST" {
        write_http_json_with_headers(
            stream,
            405,
            "Method Not Allowed",
            "Allow: POST\r\n",
            &json!({ "error": "Method Not Allowed", "readOnly": read_only }),
        );
        return None;
    }

    // A JSON content type is not CORS-"simple": a browser must preflight it, and nothing here
    // answers a preflight, so a web page can never send one.
    if !is_json_content_type(req.header("content-type")) {
        write_http_json(
            stream,
            415,
            "Unsupported Media Type",
            &json!({ "error": "Content-Type must be application/json" }),
        );
        return None;
    }

    let parsed = serde_json::from_str::<JsonValue>(&req.body);
    match parsed {
        Ok(val) => {
            let method_name = val
                .get("method")
                .and_then(JsonValue::as_str)
                .unwrap_or("unknown")
                .to_owned();
            let resp = dispatch_jsonrpc(&val);
            write_http_json(stream, 200, "OK", &resp);
            Some(method_name)
        }
        Err(_) => {
            write_http_json(
                stream,
                400,
                "Bad Request",
                &json!({ "error": "Invalid JSON-RPC body" }),
            );
            None
        }
    }
}

fn spawn_mcp_http_server<R: Runtime>(
    app: AppHandle<R>,
    inner: Arc<Mutex<ServicesInner>>,
    port: u16,
    read_only: bool,
    password: String,
    allowed_hosts: Vec<String>,
) -> Result<LoopbackServerHandle, String> {
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let listener =
        TcpListener::bind(addr).map_err(|e| format!("Cannot bind 127.0.0.1:{port}: {e}"))?;
    listener
        .set_nonblocking(true)
        .map_err(|e| format!("Cannot configure non-blocking MCP socket: {e}"))?;

    let stop = Arc::new(AtomicBool::new(false));
    let stop_flag = Arc::clone(&stop);
    let join = thread::Builder::new()
        .name(format!("brulion-mcp-{port}"))
        .spawn(move || {
            while !stop_flag.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((mut stream, _peer)) => {
                        let method_logged = handle_mcp_http_stream(
                            &mut stream,
                            read_only,
                            &password,
                            &allowed_hosts,
                            |val| {
                                let state = app.state::<Mutex<AppBackend>>();
                                let mut backend = state.lock().unwrap_or_else(|e| e.into_inner());
                                let vault = backend.active_vault_path().unwrap_or("").to_owned();
                                handle_mcp_jsonrpc_request_with_backend(
                                    val,
                                    read_only,
                                    &vault,
                                    Some(&mut backend),
                                )
                            },
                        );
                        if let Some(method_name) = method_logged {
                            let mut guard = inner.lock().unwrap_or_else(|e| e.into_inner());
                            push_bounded_log(
                                &mut guard.mcp_log,
                                format!("MCP request: {method_name}"),
                            );
                        }
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(ACCEPT_POLL_INTERVAL);
                    }
                    Err(_) => break,
                }
            }
        })
        .map_err(|e| format!("Failed to spawn MCP server thread: {e}"))?;

    Ok(LoopbackServerHandle {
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
    fn mcp_jsonrpc_handles_initialize_tools_and_readonly_guard() {
        let init = handle_mcp_jsonrpc_request(
            &json!({"jsonrpc": "2.0", "id": 1, "method": "initialize"}),
            true,
            "/tmp/vault",
        );
        assert_eq!(init["result"]["serverInfo"]["name"], "brulion-mcp");

        let tools_ro = handle_mcp_jsonrpc_request(
            &json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}),
            true,
            "/tmp/vault",
        );
        let arr_ro = tools_ro["result"]["tools"].as_array().unwrap();
        assert!(!arr_ro.iter().any(|t| t["name"] == "append_daily"));

        let tools_rw = handle_mcp_jsonrpc_request(
            &json!({"jsonrpc": "2.0", "id": 3, "method": "tools/list"}),
            false,
            "/tmp/vault",
        );
        let arr_rw = tools_rw["result"]["tools"].as_array().unwrap();
        assert!(arr_rw.iter().any(|t| t["name"] == "append_daily"));

        let denied = handle_mcp_jsonrpc_request(
            &json!({
                "jsonrpc": "2.0",
                "id": 4,
                "method": "tools/call",
                "params": { "name": "append_daily", "arguments": { "text": "test" } }
            }),
            true,
            "/tmp/vault",
        );
        assert!(denied.get("error").is_some());
    }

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
        let inner = ServicesInner::with_state_path(None);
        let mcp = inner.mcp_dto("/vault/demo");
        assert_eq!(mcp.port, 8780);
        assert!(mcp.cli_command_preview.contains("mcp serve"));
        assert_eq!(mcp.endpoint, "http://127.0.0.1:8780/mcp");

        let hook = inner.hook_dto(None);
        assert_eq!(hook.port, 8791);
        assert_eq!(hook.token_env_var, "BRULION_APP_HOOK_TOKEN");
        assert!(!hook.masked_token.is_empty());
        assert!(hook.cli_command_preview.contains("app hooks serve"));
    }

    #[test]
    fn mcp_http_enforces_get_auth_host_rebinding_413_and_real_vault_tools() {
        // 1. Host header validation (DNS rebinding protection).
        assert!(is_allowed_http_host(Some("127.0.0.1:8780"), &[]));
        assert!(is_allowed_http_host(Some("localhost:8780"), &[]));
        assert!(is_allowed_http_host(Some("[::1]:8780"), &[]));
        assert!(is_allowed_http_host(
            Some("box.tail1234.ts.net:8780"),
            &["box.tail1234.ts.net".to_owned()]
        ));
        assert!(!is_allowed_http_host(Some("evil.attacker.com:8780"), &[]));
        assert!(!is_allowed_http_host(None, &[]));

        // 2. Real HTTP checks over loopback socket: GET /mcp auth, 403 Host, 413 Payload Too Large.
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            for _ in 0..4 {
                let (mut stream, _) = listener.accept().unwrap();
                let _ = handle_mcp_http_stream(&mut stream, true, "s3cr3t", &[], |val| {
                    handle_mcp_jsonrpc_request(val, true, "")
                });
            }
        });

        let send_raw = |raw: &[u8]| -> String {
            let mut client = TcpStream::connect(addr).unwrap();
            client.write_all(raw).unwrap();
            let _ = client.shutdown(std::net::Shutdown::Write);
            let mut resp = String::new();
            let _ = client.read_to_string(&mut resp);
            resp
        };

        // Unauthenticated GET /mcp must return 401 (no auth bypass!).
        let unauth_get = send_raw(b"GET /mcp HTTP/1.1\r\nHost: 127.0.0.1:8780\r\n\r\n");
        assert!(
            unauth_get.starts_with("HTTP/1.1 401 "),
            "expected 401 on unauthenticated GET /mcp, got: {unauth_get}"
        );

        // Authenticated GET /mcp is not a JSON-RPC call: 405, only POST is dispatched.
        let auth_get = send_raw(
            b"GET /mcp HTTP/1.1\r\nHost: localhost:8780\r\nAuthorization: Bearer s3cr3t\r\n\r\n",
        );
        assert!(
            auth_get.starts_with("HTTP/1.1 405 ") && auth_get.contains("Allow: POST\r\n"),
            "expected 405 on authenticated GET /mcp, got: {auth_get}"
        );

        // DNS rebinding Host header must return 403.
        let bad_host = send_raw(b"GET /health HTTP/1.1\r\nHost: rebind.evil.test:8780\r\n\r\n");
        assert!(
            bad_host.starts_with("HTTP/1.1 403 "),
            "expected 403 on evil Host header, got: {bad_host}"
        );

        // Oversized payload (> MAX_HTTP_BYTES) must return 413 Payload Too Large.
        let big_cl = format!(
            "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:8780\r\nAuthorization: Bearer s3cr3t\r\nContent-Length: {}\r\n\r\n",
            MAX_HTTP_BYTES + 1024
        );
        let too_large = send_raw(big_cl.as_bytes());
        assert!(
            too_large.starts_with("HTTP/1.1 413 "),
            "expected 413 on oversized request, got: {too_large}"
        );
        server.join().unwrap();

        // 3. Real `search_notes` and `list_pages` return actual vault notes from AppBackend.
        let tmp = tempfile::tempdir().unwrap();
        let vault = tmp.path().join("vault");
        std::fs::create_dir_all(&vault).unwrap();
        std::fs::write(
            vault.join("AlphaPlan.md"),
            "# AlphaPlan\n\nQuantum telemetry roadmap details.\n",
        )
        .unwrap();
        let mut backend = AppBackend::with_paths(None, Some(vault.clone()), None);
        let vault_str = vault.to_string_lossy().into_owned();

        let search_resp = handle_mcp_jsonrpc_request_with_backend(
            &json!({
                "jsonrpc": "2.0",
                "id": 10,
                "method": "tools/call",
                "params": {
                    "name": "search_notes",
                    "arguments": { "query": "telemetry" }
                }
            }),
            true,
            &vault_str,
            Some(&mut backend),
        );
        let search_text = search_resp["result"]["content"][0]["text"]
            .as_str()
            .unwrap_or("");
        assert!(
            search_text.contains("AlphaPlan"),
            "search_notes must return real matching note, got: {search_resp}"
        );

        let list_resp = handle_mcp_jsonrpc_request_with_backend(
            &json!({
                "jsonrpc": "2.0",
                "id": 11,
                "method": "tools/call",
                "params": { "name": "list_pages", "arguments": {} }
            }),
            true,
            &vault_str,
            Some(&mut backend),
        );
        let list_text = list_resp["result"]["content"][0]["text"]
            .as_str()
            .unwrap_or("");
        assert!(
            list_text.contains("AlphaPlan"),
            "list_pages must return real vault pages, got: {list_resp}"
        );
    }

    /// Every Markdown file under `root` (relative path → content), to prove a refused request
    /// changed nothing in the notebook.
    fn markdown_snapshot(root: &std::path::Path) -> std::collections::BTreeMap<String, String> {
        fn walk(
            root: &std::path::Path,
            dir: &std::path::Path,
            out: &mut std::collections::BTreeMap<String, String>,
        ) {
            let Ok(entries) = std::fs::read_dir(dir) else {
                return;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    walk(root, &path, out);
                } else if path.extension().is_some_and(|e| e == "md") {
                    let rel = path
                        .strip_prefix(root)
                        .unwrap()
                        .to_string_lossy()
                        .into_owned();
                    out.insert(rel, std::fs::read_to_string(&path).unwrap_or_default());
                }
            }
        }
        let mut out = std::collections::BTreeMap::new();
        walk(root, root, &mut out);
        out
    }

    /// Serves one raw HTTP request through `handle_mcp_http_stream` over a loopback socket wired
    /// to the real `AppBackend` dispatcher (read-write, no password: the defaults), returning the
    /// raw response and whether the JSON-RPC dispatcher ran.
    fn serve_mcp_once(backend: &mut AppBackend, raw: &[u8]) -> (String, bool) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let mut dispatched = false;
        let resp = thread::scope(|scope| {
            let server = scope.spawn(|| {
                let (mut stream, _) = listener.accept().unwrap();
                handle_mcp_http_stream(&mut stream, false, "", &[], |val| {
                    dispatched = true;
                    let vault = backend.active_vault_path().unwrap_or("").to_owned();
                    handle_mcp_jsonrpc_request_with_backend(val, false, &vault, Some(backend))
                });
            });
            let mut client = TcpStream::connect(addr).unwrap();
            client.write_all(raw).unwrap();
            let _ = client.shutdown(std::net::Shutdown::Write);
            let mut resp = String::new();
            let _ = client.read_to_string(&mut resp);
            server.join().unwrap();
            resp
        });
        (resp, dispatched)
    }

    fn mcp_request(method: &str, path: &str, extra_headers: &str, body: &str) -> Vec<u8> {
        format!(
            "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:8780\r\n{extra_headers}Content-Length: {}\r\n\r\n{body}",
            body.len()
        )
        .into_bytes()
    }

    const CSRF_TEXT: &str = "Zażółć gęślą jaźń <img src=x onerror=alert(1)>";

    fn append_daily_body() -> String {
        json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": { "name": "append_daily", "arguments": { "text": CSRF_TEXT } }
        })
        .to_string()
    }

    fn mcp_test_vault() -> (tempfile::TempDir, PathBuf, AppBackend) {
        let tmp = tempfile::tempdir().unwrap();
        let vault = tmp.path().join("vault");
        std::fs::create_dir_all(&vault).unwrap();
        std::fs::write(vault.join("Start.md"), "# Start\n\nŁódź.\n").unwrap();
        let backend = AppBackend::with_paths(None, Some(vault.clone()), None);
        (tmp, vault, backend)
    }

    #[test]
    fn mcp_origin_and_content_type_checks() {
        let public = ["mcp.example.com".to_owned()];
        assert!(is_allowed_mcp_origin("tauri://localhost", &[]));
        assert!(is_allowed_mcp_origin("http://tauri.localhost", &[]));
        assert!(is_allowed_mcp_origin("https://mcp.example.com", &public));
        assert!(is_allowed_mcp_origin(
            "https://MCP.example.com:8443",
            &public
        ));
        assert!(!is_allowed_mcp_origin("https://evil.example", &public));
        assert!(!is_allowed_mcp_origin("http://127.0.0.1:3000", &public));
        assert!(!is_allowed_mcp_origin("http://localhost:8780", &[]));
        assert!(!is_allowed_mcp_origin("null", &public));
        assert!(!is_allowed_mcp_origin("", &public));
        assert!(!is_allowed_mcp_origin(
            "https://mcp.example.com.evil.test",
            &public
        ));
        assert!(!is_allowed_mcp_origin(
            "https://user@mcp.example.com",
            &public
        ));
        assert!(!is_allowed_mcp_origin("file://", &public));

        assert!(is_json_content_type(Some("application/json")));
        assert!(is_json_content_type(Some(
            "application/json; charset=utf-8"
        )));
        assert!(is_json_content_type(Some(
            " Application/JSON ;charset=UTF-8"
        )));
        assert!(!is_json_content_type(Some("text/plain")));
        assert!(!is_json_content_type(Some(
            "application/x-www-form-urlencoded"
        )));
        assert!(!is_json_content_type(Some(
            "multipart/form-data; boundary=x"
        )));
        assert!(!is_json_content_type(Some("application/jsonp")));
        assert!(!is_json_content_type(None));
    }

    #[test]
    fn mcp_http_refuses_cross_site_csrf_writes() {
        let (_tmp, vault, mut backend) = mcp_test_vault();
        let before = markdown_snapshot(&vault);
        let body = append_daily_body();

        // A web page's `fetch(…, {mode: "no-cors"})`: foreign Origin + a "simple" content type.
        let (resp, dispatched) = serve_mcp_once(
            &mut backend,
            &mcp_request(
                "POST",
                "/mcp",
                "Origin: https://evil.example\r\nContent-Type: text/plain;charset=UTF-8\r\n",
                &body,
            ),
        );
        assert!(resp.starts_with("HTTP/1.1 403 "), "got: {resp}");
        assert!(!dispatched);
        assert_eq!(
            markdown_snapshot(&vault),
            before,
            "journal must be unchanged"
        );

        // A foreign Origin is refused even with the right content type.
        let (resp, dispatched) = serve_mcp_once(
            &mut backend,
            &mcp_request(
                "POST",
                "/mcp",
                "Origin: https://evil.example\r\nContent-Type: application/json\r\n",
                &body,
            ),
        );
        assert!(resp.starts_with("HTTP/1.1 403 "), "got: {resp}");
        assert!(!dispatched);

        // `Origin: null` (sandboxed iframe, file://) is not an allowed origin either.
        let (resp, dispatched) = serve_mcp_once(
            &mut backend,
            &mcp_request(
                "POST",
                "/mcp",
                "Origin: null\r\nContent-Type: application/json\r\n",
                &body,
            ),
        );
        assert!(resp.starts_with("HTTP/1.1 403 "), "got: {resp}");
        assert!(!dispatched);

        // No Origin, but a non-JSON content type → 415.
        let (resp, dispatched) = serve_mcp_once(
            &mut backend,
            &mcp_request("POST", "/mcp", "Content-Type: text/plain\r\n", &body),
        );
        assert!(resp.starts_with("HTTP/1.1 415 "), "got: {resp}");
        assert!(!dispatched);

        // No Content-Type at all → 415.
        let (resp, dispatched) =
            serve_mcp_once(&mut backend, &mcp_request("POST", "/mcp", "", &body));
        assert!(resp.starts_with("HTTP/1.1 415 "), "got: {resp}");
        assert!(!dispatched);

        // Wrong path → 404, never dispatched.
        let (resp, dispatched) = serve_mcp_once(
            &mut backend,
            &mcp_request(
                "POST",
                "/other",
                "Content-Type: application/json\r\n",
                &body,
            ),
        );
        assert!(resp.starts_with("HTTP/1.1 404 "), "got: {resp}");
        assert!(!dispatched);

        // Wrong method with a JSON-RPC write body → 405, never dispatched.
        for method in ["GET", "PUT", "DELETE"] {
            let (resp, dispatched) = serve_mcp_once(
                &mut backend,
                &mcp_request(method, "/mcp", "Content-Type: application/json\r\n", &body),
            );
            assert!(resp.starts_with("HTTP/1.1 405 "), "{method}: {resp}");
            assert!(!dispatched, "{method} must not dispatch");
        }
        assert_eq!(
            markdown_snapshot(&vault),
            before,
            "journal must be unchanged"
        );
    }

    #[test]
    fn mcp_http_accepts_json_posts_from_non_browser_clients() {
        let (_tmp, vault, mut backend) = mcp_test_vault();
        let before = markdown_snapshot(&vault);

        let (resp, dispatched) = serve_mcp_once(
            &mut backend,
            &mcp_request(
                "POST",
                "/mcp",
                "Content-Type: application/json\r\n",
                &append_daily_body(),
            ),
        );
        assert!(resp.starts_with("HTTP/1.1 200 "), "got: {resp}");
        assert!(dispatched);
        assert!(resp.contains("Appended to"), "got: {resp}");
        let after = markdown_snapshot(&vault);
        assert_ne!(after, before);
        assert!(
            after.values().any(|c| c.contains(CSRF_TEXT)),
            "text must be appended: {after:?}"
        );

        // Parameters on the media type and a trailing slash/query are fine.
        let second = json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": { "name": "append_daily", "arguments": { "text": "Drugi wpis — źdźbło" } }
        })
        .to_string();
        let (resp, dispatched) = serve_mcp_once(
            &mut backend,
            &mcp_request(
                "POST",
                "/mcp/?session=1",
                "Content-Type: Application/JSON; charset=utf-8\r\n",
                &second,
            ),
        );
        assert!(resp.starts_with("HTTP/1.1 200 "), "got: {resp}");
        assert!(dispatched);
        assert!(
            markdown_snapshot(&vault)
                .values()
                .any(|c| c.contains("Drugi wpis — źdźbło"))
        );

        // The desktop app's own webview origin is allowed.
        let (resp, dispatched) = serve_mcp_once(
            &mut backend,
            &mcp_request(
                "POST",
                "/mcp",
                "Origin: tauri://localhost\r\nContent-Type: application/json\r\n",
                &json!({"jsonrpc": "2.0", "id": 3, "method": "ping"}).to_string(),
            ),
        );
        assert!(resp.starts_with("HTTP/1.1 200 "), "got: {resp}");
        assert!(dispatched);
    }

    #[test]
    fn mcp_http_refuses_tool_calls_while_the_app_is_locked() {
        let (_tmp, vault, mut backend) = mcp_test_vault();
        backend
            .dispatch(
                "lock.configure",
                json!({ "newPassphrase": "hasło-ąćę-4829" }),
            )
            .unwrap();
        backend.dispatch("lock.lock", json!({})).unwrap();
        assert_eq!(
            backend.dispatch("lock.status", json!({})).unwrap()["locked"],
            true
        );
        let before = markdown_snapshot(&vault);

        let (resp, dispatched) = serve_mcp_once(
            &mut backend,
            &mcp_request(
                "POST",
                "/mcp",
                "Content-Type: application/json\r\n",
                &append_daily_body(),
            ),
        );
        assert!(resp.starts_with("HTTP/1.1 200 "), "got: {resp}");
        assert!(dispatched);
        let body = resp.split("\r\n\r\n").nth(1).unwrap_or("");
        let val: JsonValue = serde_json::from_str(body).unwrap();
        assert!(val.get("error").is_some(), "locked write must fail: {val}");
        assert!(val.get("result").is_none());
        assert_eq!(
            markdown_snapshot(&vault),
            before,
            "journal must be unchanged"
        );

        // Reads are refused as well while locked.
        let (resp, _) = serve_mcp_once(
            &mut backend,
            &mcp_request(
                "POST",
                "/mcp",
                "Content-Type: application/json\r\n",
                &json!({
                    "jsonrpc": "2.0", "id": 2, "method": "tools/call",
                    "params": { "name": "list_pages", "arguments": {} }
                })
                .to_string(),
            ),
        );
        assert!(resp.contains("\"error\""), "got: {resp}");
        assert!(!resp.contains("Start.md"), "got: {resp}");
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
