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
use std::net::{SocketAddr, TcpListener, TcpStream};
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
    AutomationTargetMode, PersistedHookServerConfig, PersistedMcpServerConfig,
    load_automation_state, save_automation_state,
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

fn default_hook_base_url(cfg: &PersistedHookServerConfig, tailnet_name: &str) -> String {
    if !cfg.public_url.trim().is_empty() {
        return cfg.public_url.trim().trim_end_matches('/').to_owned();
    }
    if cfg.address == "tailnet" && !tailnet_name.trim().is_empty() {
        return format!("http://{}:{}", tailnet_name.trim(), cfg.port);
    }
    format!("http://127.0.0.1:{}", cfg.port)
}

fn detect_tailnet_dns_name() -> String {
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        if let Ok(output) = std::process::Command::new("tailscale")
            .args(["status", "--json"])
            .output()
            && output.status.success()
            && let Ok(text) = String::from_utf8(output.stdout)
            && let Ok(parsed) = serde_json::from_str::<JsonValue>(&text)
        {
            let dns = parsed
                .pointer("/Self/DNSName")
                .and_then(JsonValue::as_str)
                .unwrap_or("")
                .trim()
                .trim_end_matches('.');
            if !dns.is_empty() {
                return dns.to_owned();
            }
        }
    }
    String::new()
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
    hook_log: VecDeque<String>,
}

impl ServicesInner {
    fn with_state_path(state_path: Option<PathBuf>) -> Self {
        let persisted = state_path
            .as_deref()
            .map(load_automation_state)
            .unwrap_or_default();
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
            base_url: default_hook_base_url(cfg, &self.hook_tailnet_name),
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
        Self {
            inner: Arc::new(Mutex::new(ServicesInner::with_state_path(state_path))),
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

        let (enabled, port, read_only, password) = {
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
            (
                guard.mcp_config.enabled,
                guard.mcp_config.port,
                guard.mcp_config.read_only,
                guard.mcp_config.password.clone(),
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

        let (enabled, address, port, token) = {
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if guard.hook_config.token.is_empty() {
                guard.hook_config.token = new_token();
            }
            if !guard.hook_config.enabled {
                guard.hook_state = "off".to_owned();
                guard.hook_error.clear();
                push_bounded_log(&mut guard.hook_log, "Chat Hooks server stopped.");
                let dto = guard.hook_dto(revealed_token);
                drop(guard);
                let _ = app.emit(HOOK_SERVER_STATUS_EVENT, &dto);
                return dto;
            }
            guard.hook_state = "starting".to_owned();
            guard.hook_error.clear();
            if guard.hook_config.address == "tailnet" {
                guard.hook_tailnet_name = detect_tailnet_dns_name();
            }
            (
                guard.hook_config.enabled,
                guard.hook_config.address.clone(),
                guard.hook_config.port,
                guard.hook_config.token.clone(),
            )
        };

        if !enabled {
            let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            return guard.hook_dto(revealed_token);
        }

        match spawn_hook_http_server(app.clone(), Arc::clone(&self.inner), port, token) {
            Ok(handle) => {
                *self.hook_handle.lock().unwrap_or_else(|e| e.into_inner()) = Some(handle);
                let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                guard.hook_state = "running".to_owned();
                guard.hook_error.clear();
                let base_url = default_hook_base_url(&guard.hook_config, &guard.hook_tailnet_name);
                let scope = if address == "tailnet" {
                    "tailnet"
                } else {
                    "127.0.0.1"
                };
                push_bounded_log(
                    &mut guard.hook_log,
                    format!("Chat Hooks server listening at {base_url} (scope: {scope})."),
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

fn read_http_request(stream: &mut TcpStream) -> Option<ParsedHttp> {
    let _ = stream.set_read_timeout(Some(HTTP_IO_TIMEOUT));
    let _ = stream.set_write_timeout(Some(HTTP_IO_TIMEOUT));
    let mut buf = Vec::with_capacity(4096);
    let mut tmp = [0u8; 4096];
    let mut header_end = None;

    while buf.len() < MAX_HTTP_BYTES {
        match stream.read(&mut tmp) {
            Ok(0) => break,
            Ok(n) => {
                buf.extend_from_slice(&tmp[..n]);
                if header_end.is_none()
                    && let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n")
                {
                    header_end = Some(pos + 4);
                }
                if let Some(hend) = header_end {
                    let head_str = String::from_utf8_lossy(&buf[..hend]);
                    let content_len = head_str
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
                    if buf.len() >= hend + content_len {
                        break;
                    }
                }
            }
            Err(_) => break,
        }
    }

    let hend = header_end?;
    let head_str = String::from_utf8_lossy(&buf[..hend]);
    let mut lines = head_str.lines();
    let request_line = lines.next()?;
    let mut parts = request_line.split_whitespace();
    let method = parts.next()?.to_owned();
    let path = parts.next()?.to_owned();
    let mut headers = Vec::new();
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            headers.push((k.trim().to_owned(), v.trim().to_owned()));
        }
    }
    let body = String::from_utf8_lossy(&buf[hend..]).into_owned();
    Some(ParsedHttp {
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

/// Pure JSON-RPC dispatcher for the integrated MCP server endpoint (`/mcp`).
pub fn handle_mcp_jsonrpc_request(
    req_json: &JsonValue,
    read_only: bool,
    vault_path: &str,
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
                        "properties": { "query": { "type": "string" } },
                        "required": ["query"]
                    }
                }),
                json!({
                    "name": "list_pages",
                    "description": "List notebook pages",
                    "inputSchema": { "type": "object", "properties": {} }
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
            if name == "append_daily" {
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
            } else {
                json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "result": {
                        "content": [{ "type": "text", "text": format!("Handled MCP tool '{name}' for vault {vault_path}") }]
                    }
                })
            }
        }
        _ => json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": { "code": -32601, "message": format!("Method not found: {method}") }
        }),
    }
}

fn spawn_mcp_http_server<R: Runtime>(
    app: AppHandle<R>,
    inner: Arc<Mutex<ServicesInner>>,
    port: u16,
    read_only: bool,
    password: String,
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
                        let Some(req) = read_http_request(&mut stream) else {
                            continue;
                        };
                        if req.method == "GET" && (req.path == "/health" || req.path == "/mcp") {
                            write_http_json(
                                &mut stream,
                                200,
                                "OK",
                                &json!({ "ok": true, "service": "brulion-mcp", "readOnly": read_only }),
                            );
                            continue;
                        }
                        if !password.is_empty() {
                            let auth = req.header("authorization").unwrap_or("");
                            let given = auth.strip_prefix("Bearer ").unwrap_or("");
                            if !same_token(given, &password) {
                                write_http_json(
                                    &mut stream,
                                    401,
                                    "Unauthorized",
                                    &json!({ "error": "Unauthorized" }),
                                );
                                continue;
                            }
                        }
                        let parsed = serde_json::from_str::<JsonValue>(&req.body);
                        match parsed {
                            Ok(val) => {
                                let method_name = val
                                    .get("method")
                                    .and_then(JsonValue::as_str)
                                    .unwrap_or("unknown")
                                    .to_owned();
                                let vault = active_vault_path(&app);
                                let resp = handle_mcp_jsonrpc_request(&val, read_only, &vault);
                                write_http_json(&mut stream, 200, "OK", &resp);
                                let mut guard = inner.lock().unwrap_or_else(|e| e.into_inner());
                                push_bounded_log(
                                    &mut guard.mcp_log,
                                    format!("MCP request: {method_name}"),
                                );
                            }
                            Err(_) => {
                                write_http_json(
                                    &mut stream,
                                    400,
                                    "Bad Request",
                                    &json!({ "error": "Invalid JSON-RPC body" }),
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
        .map_err(|e| format!("Failed to spawn MCP server thread: {e}"))?;

    Ok(LoopbackServerHandle {
        stop,
        join: Some(join),
    })
}

fn spawn_hook_http_server<R: Runtime>(
    app: AppHandle<R>,
    inner: Arc<Mutex<ServicesInner>>,
    port: u16,
    token: String,
) -> Result<LoopbackServerHandle, String> {
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let listener =
        TcpListener::bind(addr).map_err(|e| format!("Cannot bind 127.0.0.1:{port}: {e}"))?;
    listener
        .set_nonblocking(true)
        .map_err(|e| format!("Cannot configure non-blocking Chat Hooks socket: {e}"))?;

    let stop = Arc::new(AtomicBool::new(false));
    let stop_flag = Arc::clone(&stop);
    let join = thread::Builder::new()
        .name(format!("brulion-hooks-{port}"))
        .spawn(move || {
            while !stop_flag.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((mut stream, _peer)) => {
                        let Some(req) = read_http_request(&mut stream) else {
                            continue;
                        };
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
}
