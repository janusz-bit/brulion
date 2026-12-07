//! Real Nextcloud/WebDAV and Local Folder synchronization backed by [`brulion_sync`] and
//! [`tauri_plugin_http::reqwest`].
//!
//! `brulion-sync` is single-threaded (`Rc`, `!Send` callbacks), so every connection test and
//! sync run executes on a dedicated blocking OS thread via [`tauri::async_runtime::spawn_blocking`]
//! with a local FIFO event loop. Network requests bridge synchronously to async
//! `tauri_plugin_http::reqwest::Client` through [`tauri::async_runtime::RuntimeHandle::block_on`],
//! preserving same-server redirect safety ([`is_same_server`]), response body size limits, and
//! per-request timeouts without needing extra Cargo features.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use brulion_app_shell::{ShellEvent, SyncStateKind, SyncStatus};
use brulion_qt::{IsoDateTime, IsoZone};
use brulion_sync::errors::{WebDavError, WebDavErrorCode};
use brulion_sync::folderstorage::{FolderStorage, LocalFolderStorage};
use brulion_sync::foldertransport::{FolderDavTransport, device_folder_id, device_folder_url};
use brulion_sync::http::{
    HttpTransport, TransportRequest, TransportResponse, body_limit, is_same_server, timeout_text,
};
use brulion_sync::remote::{Callback, Post, Remote, SyncTime, Task};
use brulion_sync::request::NowMs;
use brulion_sync::syncengine::SyncEngine;
use brulion_sync::synctypes::{SyncReport, SyncRunOptions, SyncTrigger};
use brulion_sync::url::{join_url, nextcloud_dav_url, trim_trailing_slashes};
use brulion_sync::webdavclient::{WebDavClient, WebDavTestResult};
use brulion_vault::{LocalStore, StdFs, SystemClock, Vault, VaultClock, VaultEvent, VaultFs};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, Runtime};
use tauri_plugin_http::reqwest;

use crate::backend::AppBackend;
use crate::paths::{PersistedSyncConfig, SyncProviderKind, normalize_root_str, validate_root};
use crate::rpc::SHELL_EVENT;
use crate::shell::dir_is_writable;

/// Maximum same-server redirect hops followed for a single WebDAV request.
const MAX_REDIRECTS: usize = 5;

/// Connection test request timeout in milliseconds.
const TEST_CONNECTION_TIMEOUT_MS: i32 = 20_000;

/// Serializes concurrent `sync_run_now` invocations from the UI.
static SYNC_IN_FLIGHT: AtomicBool = AtomicBool::new(false);

struct SyncRunGuard;

impl Drop for SyncRunGuard {
    fn drop(&mut self) {
        SYNC_IN_FLIGHT.store(false, Ordering::Release);
    }
}

// ---------------------------------------------------------------------------
// Public IPC DTOs
// ---------------------------------------------------------------------------

/// Public sync configuration returned to the webview (never contains the plaintext password).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncConfigDto {
    pub provider: SyncProviderKind,
    pub server_url: String,
    pub remote_folder: String,
    pub username: String,
    pub has_password: bool,
    pub local_folder: String,
}

impl From<&PersistedSyncConfig> for SyncConfigDto {
    fn from(cfg: &PersistedSyncConfig) -> Self {
        Self {
            provider: cfg.provider,
            server_url: cfg.server_url.clone(),
            remote_folder: cfg.remote_folder.clone(),
            username: cfg.username.clone(),
            has_password: !cfg.password.is_empty(),
            local_folder: cfg.local_folder.clone(),
        }
    }
}

/// Payload accepted by `sync_save_config` and optional draft override for `sync_test_connection`.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveSyncConfigArgs {
    #[serde(default)]
    pub provider: SyncProviderKind,
    #[serde(default)]
    pub server_url: String,
    #[serde(default)]
    pub remote_folder: String,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub password: Option<String>,
    #[serde(default)]
    pub clear_password: bool,
    #[serde(default)]
    pub local_folder: String,
}

impl fmt::Debug for SaveSyncConfigArgs {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SaveSyncConfigArgs")
            .field("provider", &self.provider)
            .field("server_url", &self.server_url)
            .field("remote_folder", &self.remote_folder)
            .field("username", &self.username)
            .field(
                "has_password_input",
                &self.password.as_deref().is_some_and(|p| !p.is_empty()),
            )
            .field("clear_password", &self.clear_password)
            .field("local_folder", &self.local_folder)
            .finish()
    }
}

/// Result of `sync_test_connection`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncTestResultDto {
    pub ok: bool,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolved_url: Option<String>,
}

/// Result of `sync_run_now`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncRunResultDto {
    pub ok: bool,
    pub state: SyncStateKind,
    pub provider: String,
    pub last_synced_at: String,
    pub uploaded: u32,
    pub downloaded: u32,
    pub deleted: u32,
    pub merged: u32,
    pub conflicts: u32,
    pub message: String,
}

// ---------------------------------------------------------------------------
// Config merging & validation
// ---------------------------------------------------------------------------

/// Merges a UI update into `existing`, keeping the stored password when `args.password` is
/// omitted or blank unless `args.clear_password` is explicitly set.
pub fn merge_sync_config(
    existing: &PersistedSyncConfig,
    args: SaveSyncConfigArgs,
) -> PersistedSyncConfig {
    let password = if args.clear_password {
        String::new()
    } else {
        match args.password {
            Some(pwd) if !pwd.is_empty() => pwd,
            _ => existing.password.clone(),
        }
    };
    let mut merged = PersistedSyncConfig {
        provider: args.provider,
        server_url: args.server_url,
        remote_folder: args.remote_folder,
        username: args.username,
        password,
        local_folder: args.local_folder,
    };
    merged.normalize();
    merged
}

/// Validates and resolves the target WebDAV URL for `Nextcloud` or `Webdav` providers.
///
/// Only `https://` and `http://` schemes are permitted; `file://`, `ftp://`, and path traversal
/// (`..`) in `remote_folder` are rejected.
pub fn resolve_remote_url(cfg: &PersistedSyncConfig) -> Result<String, String> {
    let server = cfg.server_url.trim();
    if server.is_empty() {
        return Err("Server URL is required".to_owned());
    }

    if let Some((scheme, _)) = server.split_once("://")
        && !scheme.eq_ignore_ascii_case("https")
        && !scheme.eq_ignore_ascii_case("http")
    {
        return Err(format!(
            "Unsupported URL scheme '{scheme}://': only https:// and http:// are allowed"
        ));
    }

    let folder = cfg.remote_folder.trim();
    if folder.replace('\\', "/").split('/').any(|seg| seg == "..") {
        return Err("Remote folder must not contain '..'".to_owned());
    }

    let resolved = match cfg.provider {
        SyncProviderKind::Nextcloud => {
            let username = cfg.username.trim();
            if username.is_empty() {
                return Err("Username is required for Nextcloud sync".to_owned());
            }
            nextcloud_dav_url(server, username, folder)
        }
        SyncProviderKind::Webdav => {
            let lowered = server.to_ascii_lowercase();
            if !server.contains("://")
                && (lowered.starts_with("file:")
                    || lowered.starts_with("ftp:")
                    || lowered.starts_with("javascript:")
                    || lowered.starts_with("data:"))
            {
                return Err("Only https:// and http:// URLs are allowed".to_owned());
            }
            let with_scheme = if server.contains("://") {
                server.to_owned()
            } else {
                format!("https://{}", server.trim_start_matches('/'))
            };
            let base = trim_trailing_slashes(&with_scheme);
            if folder.is_empty() {
                base.to_owned()
            } else {
                join_url(base, folder, false)
            }
        }
        SyncProviderKind::Local | SyncProviderKind::Folder => {
            return Err("Remote URL is only used for Nextcloud and WebDAV providers".to_owned());
        }
    };

    let parsed = reqwest::Url::parse(&resolved).map_err(|e| format!("Invalid server URL ({e})"))?;
    if !matches!(parsed.scheme(), "https" | "http") {
        return Err(format!(
            "Unsupported URL scheme '{}': only https:// and http:// are allowed",
            parsed.scheme()
        ));
    }
    if parsed.host_str().is_none_or(str::is_empty) {
        return Err("Server URL must include a host name".to_owned());
    }

    Ok(trim_trailing_slashes(&resolved).to_owned())
}

/// Resolves and validates the target sync folder path for `SyncProviderKind::Folder`.
pub fn resolve_local_folder(cfg: &PersistedSyncConfig) -> Result<String, String> {
    let raw = cfg.local_folder.trim();
    if raw.is_empty() {
        return Err("Local sync folder path is required".to_owned());
    }
    let expanded = expand_tilde_dir(raw).unwrap_or_else(|| raw.to_owned());
    let validated = validate_root(&expanded)?;
    let normalized = normalize_root_str(&validated.to_string_lossy());
    if normalized.is_empty() {
        return Err("Local sync folder path is invalid".to_owned());
    }
    Ok(normalized)
}

/// Validates `cfg` before saving it to `shell-state.json`.
pub fn validate_sync_config(cfg: &PersistedSyncConfig) -> Result<(), String> {
    match cfg.provider {
        SyncProviderKind::Local => Ok(()),
        SyncProviderKind::Nextcloud | SyncProviderKind::Webdav => {
            resolve_remote_url(cfg).map(|_| ())
        }
        SyncProviderKind::Folder => resolve_local_folder(cfg).map(|_| ()),
    }
}

fn expand_tilde_dir(raw: &str) -> Option<String> {
    let rest = if raw == "~" {
        ""
    } else {
        raw.strip_prefix("~/")
            .or_else(|| raw.strip_prefix("~\\"))?
            .trim_start_matches(['/', '\\'])
    };
    let home = std::env::var_os("HOME")
        .filter(|v| !v.is_empty())
        .or_else(|| std::env::var_os("USERPROFILE").filter(|v| !v.is_empty()))
        .map(PathBuf::from)?;
    let joined = if rest.is_empty() {
        home
    } else {
        home.join(rest)
    };
    joined.to_str().map(str::to_owned)
}

// ---------------------------------------------------------------------------
// Single-threaded event loop & reqwest HttpTransport adapter
// ---------------------------------------------------------------------------

#[derive(Default)]
struct SyncEventLoop {
    queue: RefCell<VecDeque<Task>>,
}

impl SyncEventLoop {
    fn new() -> Rc<Self> {
        Rc::new(Self::default())
    }

    fn post(self: &Rc<Self>) -> Post {
        let me = Rc::clone(self);
        Rc::new(move |task| me.queue.borrow_mut().push_back(task))
    }

    fn run_until(&self, done: impl Fn() -> bool) -> bool {
        for _ in 0..10_000_000 {
            if done() {
                return true;
            }
            let next = self.queue.borrow_mut().pop_front();
            match next {
                Some(task) => task(),
                None => return done(),
            }
        }
        done()
    }
}

struct ReqwestHttpTransport {
    client: reqwest::Client,
    handle: tauri::async_runtime::RuntimeHandle,
}

impl ReqwestHttpTransport {
    fn new(client: reqwest::Client, handle: tauri::async_runtime::RuntimeHandle) -> Self {
        Self { client, handle }
    }
}

impl HttpTransport for ReqwestHttpTransport {
    fn send(&self, request: TransportRequest, done: Callback<TransportResponse>) {
        if request.abort.as_ref().is_some_and(|a| a.aborted()) {
            done(TransportResponse {
                network_error: "Stopped".to_owned(),
                ..TransportResponse::default()
            });
            return;
        }
        let client = self.client.clone();
        let response = self.handle.block_on(execute_http_request(
            client,
            request.method,
            request.url,
            request.headers,
            request.body,
            request.timeout_ms,
            request.max_body_bytes,
        ));
        done(response);
    }
}

fn build_http_client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .user_agent(format!("Brulion/{}", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| format!("Cannot initialize HTTP client: {e}"))
}

async fn execute_http_request(
    client: reqwest::Client,
    method_str: String,
    initial_url: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
    timeout_ms: i32,
    max_body_bytes: i64,
) -> TransportResponse {
    let method = match reqwest::Method::from_bytes(method_str.as_bytes()) {
        Ok(m) => m,
        Err(e) => {
            return TransportResponse {
                network_error: format!("Invalid HTTP method {method_str}: {e}"),
                ..TransportResponse::default()
            };
        }
    };

    let limit = body_limit(max_body_bytes);
    let mut current_url = initial_url.clone();

    for hop in 0..=MAX_REDIRECTS {
        let mut builder = client.request(method.clone(), &current_url);
        for (name, value) in &headers {
            builder = builder.header(name.as_str(), value.as_str());
        }
        if !body.is_empty() || method_str.eq_ignore_ascii_case("PUT") {
            builder = builder.body(body.clone());
        }
        if let Ok(ms) = u64::try_from(timeout_ms)
            && ms > 0
        {
            builder = builder.timeout(Duration::from_millis(ms));
        }

        let mut resp = match builder.send().await {
            Ok(resp) => resp,
            Err(err) => {
                if err.is_timeout() {
                    return TransportResponse {
                        timed_out: true,
                        network_error: timeout_text(&method_str, &initial_url, timeout_ms),
                        ..TransportResponse::default()
                    };
                }
                return TransportResponse {
                    network_error: err.without_url().to_string(),
                    ..TransportResponse::default()
                };
            }
        };

        let status = i32::from(resp.status().as_u16());
        if matches!(status, 301 | 302 | 303 | 307 | 308)
            && hop < MAX_REDIRECTS
            && let Some(location) = resp
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|v| v.to_str().ok())
            && let Ok(base) = reqwest::Url::parse(&current_url)
            && let Ok(next) = base.join(location)
            && is_same_server(&current_url, next.as_str())
        {
            current_url = next.to_string();
            continue;
        }

        let version = resp.version();
        let protocol = if version == reqwest::Version::HTTP_2 {
            "h2"
        } else if version == reqwest::Version::HTTP_11 {
            "http/1.1"
        } else if version == reqwest::Version::HTTP_10 {
            "http/1.0"
        } else {
            ""
        }
        .to_owned();

        let mut resp_headers: HashMap<String, String> = HashMap::new();
        for (name, value) in resp.headers() {
            if let Ok(val) = value.to_str() {
                resp_headers.insert(name.as_str().to_ascii_lowercase(), val.to_owned());
            }
        }

        if let Some(len) = resp.content_length()
            && let Ok(limit_u64) = u64::try_from(limit)
            && len > limit_u64
        {
            return TransportResponse::oversized(&method_str, &initial_url, max_body_bytes);
        }

        let mut out_body = Vec::new();
        loop {
            match resp.chunk().await {
                Ok(Some(chunk)) => {
                    let next_len = (out_body.len() as i64).saturating_add(chunk.len() as i64);
                    if next_len > limit {
                        return TransportResponse::oversized(
                            &method_str,
                            &initial_url,
                            max_body_bytes,
                        );
                    }
                    out_body.extend_from_slice(&chunk);
                }
                Ok(None) => break,
                Err(err) => {
                    if err.is_timeout() {
                        return TransportResponse {
                            timed_out: true,
                            network_error: timeout_text(&method_str, &initial_url, timeout_ms),
                            ..TransportResponse::default()
                        };
                    }
                    return TransportResponse {
                        network_error: err.without_url().to_string(),
                        ..TransportResponse::default()
                    };
                }
            }
        }

        return TransportResponse {
            status,
            headers: resp_headers,
            body: out_body,
            protocol,
            ..TransportResponse::default()
        };
    }

    TransportResponse {
        network_error: format!("Too many redirects ({MAX_REDIRECTS})"),
        ..TransportResponse::default()
    }
}

// ---------------------------------------------------------------------------
// Clock, device identity, and error formatting
// ---------------------------------------------------------------------------

fn current_sync_time() -> SyncTime {
    let ts = Timestamp::now();
    let local = TimeZone::system().to_datetime(ts);
    SyncTime {
        local: IsoDateTime {
            year: i32::from(local.year()),
            month: u8::try_from(local.month()).unwrap_or(1),
            day: u8::try_from(local.day()).unwrap_or(1),
            hour: u8::try_from(local.hour()).unwrap_or(0),
            minute: u8::try_from(local.minute()).unwrap_or(0),
            second: u8::try_from(local.second()).unwrap_or(0),
            msec: u16::try_from(local.millisecond()).unwrap_or(0),
            zone: IsoZone::Local,
        },
        ms: ts.as_millisecond(),
    }
}

fn current_clock_label() -> String {
    let local = TimeZone::system().to_datetime(Timestamp::now());
    format!("{:02}:{:02}", local.hour(), local.minute())
}

fn current_device_name() -> String {
    if let Ok(name) = std::env::var("HOSTNAME").or_else(|_| std::env::var("COMPUTERNAME")) {
        let trimmed = name.trim();
        if !trimmed.is_empty() {
            return trimmed.to_owned();
        }
    }
    #[cfg(target_os = "android")]
    {
        "android".to_owned()
    }
    #[cfg(not(target_os = "android"))]
    {
        "desktop".to_owned()
    }
}

fn format_webdav_error(err: &WebDavError) -> String {
    match err.code {
        WebDavErrorCode::Auth => {
            "Authentication failed (401): check username and app password".to_owned()
        }
        WebDavErrorCode::Forbidden => {
            "Access denied (403): insufficient permissions for remote folder".to_owned()
        }
        WebDavErrorCode::NotFound => {
            "Remote folder not found (404): verify server URL and folder path".to_owned()
        }
        WebDavErrorCode::Timeout => "Connection timed out".to_owned(),
        WebDavErrorCode::Parse => {
            "Server did not return a valid WebDAV response (verify URL)".to_owned()
        }
        WebDavErrorCode::Network => {
            if err.message.is_empty() {
                "Network error: unable to reach server".to_owned()
            } else {
                format!("Network error: {}", err.message)
            }
        }
        _ => {
            if err.message.is_empty() {
                format!("WebDAV error (HTTP {})", err.status)
            } else {
                err.message.clone()
            }
        }
    }
}

fn paths_overlap(a: &Path, b: &Path) -> bool {
    let canon_a = fs::canonicalize(a).unwrap_or_else(|_| a.to_path_buf());
    let canon_b = fs::canonicalize(b).unwrap_or_else(|_| b.to_path_buf());
    canon_a == canon_b || canon_a.starts_with(&canon_b) || canon_b.starts_with(&canon_a)
}

// ---------------------------------------------------------------------------
// Blocking sync & connection test runners
// ---------------------------------------------------------------------------

/// Runs a connection/folder check synchronously on the current blocking thread.
pub fn test_connection_blocking(cfg: &PersistedSyncConfig) -> SyncTestResultDto {
    match cfg.provider {
        SyncProviderKind::Local => SyncTestResultDto {
            ok: true,
            message: "Local mode active — notes stay on this device".to_owned(),
            resolved_url: None,
        },
        SyncProviderKind::Folder => {
            let folder = match resolve_local_folder(cfg) {
                Ok(f) => f,
                Err(message) => {
                    return SyncTestResultDto {
                        ok: false,
                        message,
                        resolved_url: None,
                    };
                }
            };
            let path = Path::new(&folder);
            if !path.exists() {
                return SyncTestResultDto {
                    ok: false,
                    message: format!("Folder does not exist: {folder}"),
                    resolved_url: Some(folder),
                };
            }
            if !path.is_dir() {
                return SyncTestResultDto {
                    ok: false,
                    message: format!("Path is not a directory: {folder}"),
                    resolved_url: Some(folder),
                };
            }
            if let Err(e) = fs::read_dir(path) {
                return SyncTestResultDto {
                    ok: false,
                    message: format!("Folder is not readable: {e}"),
                    resolved_url: Some(folder),
                };
            }
            if !dir_is_writable(path) {
                return SyncTestResultDto {
                    ok: false,
                    message: format!("Folder is not writable: {folder}"),
                    resolved_url: Some(folder),
                };
            }
            SyncTestResultDto {
                ok: true,
                message: "Sync folder is readable and writable".to_owned(),
                resolved_url: Some(folder),
            }
        }
        SyncProviderKind::Nextcloud | SyncProviderKind::Webdav => {
            let resolved_url = match resolve_remote_url(cfg) {
                Ok(u) => u,
                Err(message) => {
                    return SyncTestResultDto {
                        ok: false,
                        message,
                        resolved_url: None,
                    };
                }
            };
            let client = match build_http_client() {
                Ok(c) => c,
                Err(message) => {
                    return SyncTestResultDto {
                        ok: false,
                        message,
                        resolved_url: Some(resolved_url),
                    };
                }
            };
            let handle = tauri::async_runtime::handle();
            let lp = SyncEventLoop::new();
            let started = Instant::now();
            let now_ms: NowMs =
                Rc::new(move || i64::try_from(started.elapsed().as_millis()).unwrap_or(i64::MAX));
            let transport: Rc<dyn HttpTransport> =
                Rc::new(ReqwestHttpTransport::new(client, handle));
            let dav = WebDavClient::new(
                &resolved_url,
                &cfg.username,
                &cfg.password,
                Some(transport),
                lp.post(),
                now_ms,
            );
            dav.set_timeout(TEST_CONNECTION_TIMEOUT_MS);

            let slot: Rc<RefCell<Option<WebDavTestResult>>> = Rc::new(RefCell::new(None));
            let sink = Rc::clone(&slot);
            dav.test(Box::new(move |res| {
                *sink.borrow_mut() = Some(res);
            }));
            let completed = lp.run_until(|| slot.borrow().is_some());
            let result = slot.borrow_mut().take();
            match result {
                Some(res) if res.ok => SyncTestResultDto {
                    ok: true,
                    message: "Connection successful".to_owned(),
                    resolved_url: Some(resolved_url),
                },
                Some(res) => SyncTestResultDto {
                    ok: false,
                    message: format_webdav_error(&res.error),
                    resolved_url: Some(resolved_url),
                },
                None => SyncTestResultDto {
                    ok: false,
                    message: if completed {
                        "Connection test returned no response".to_owned()
                    } else {
                        "Connection test did not complete".to_owned()
                    },
                    resolved_url: Some(resolved_url),
                },
            }
        }
    }
}

/// Runs a full bidirectional `brulion-sync` synchronization pass against `vault_root`.
pub fn run_sync_blocking(
    vault_root: &str,
    cfg: &PersistedSyncConfig,
    sync_state_dir: Option<&Path>,
) -> Result<SyncRunResultDto, String> {
    let provider_label = cfg.provider.display_name().to_owned();
    if cfg.provider == SyncProviderKind::Local {
        return Ok(SyncRunResultDto {
            ok: true,
            state: SyncStateKind::Local,
            provider: provider_label,
            last_synced_at: current_clock_label(),
            uploaded: 0,
            downloaded: 0,
            deleted: 0,
            merged: 0,
            conflicts: 0,
            message: "Local mode — no remote sync configured".to_owned(),
        });
    }

    let vault_path = validate_root(vault_root)?;
    let vault_root_norm = normalize_root_str(&vault_path.to_string_lossy());

    let fs: Arc<dyn VaultFs> = Arc::new(StdFs::new());
    let clock: Arc<dyn VaultClock> = Arc::new(SystemClock);
    let mut vault = Vault::new(&vault_root_norm, "", Arc::clone(&fs), clock);
    vault
        .open()
        .map_err(|e| format!("Cannot open vault for sync: {e}"))?;
    let vault_id = vault.id().to_owned();
    let vault = Rc::new(RefCell::new(vault));

    let store_path = sync_state_dir
        .map(|dir| {
            dir.join("sync")
                .join(&vault_id)
                .join("store.json")
                .to_string_lossy()
                .into_owned()
        })
        .unwrap_or_default();
    let store = Rc::new(RefCell::new(LocalStore::new(fs, &store_path)));

    let lp = SyncEventLoop::new();
    let started = Instant::now();
    let monotonic: NowMs =
        Rc::new(move || i64::try_from(started.elapsed().as_millis()).unwrap_or(i64::MAX));

    let dav = match cfg.provider {
        SyncProviderKind::Nextcloud | SyncProviderKind::Webdav => {
            let base_url = resolve_remote_url(cfg)?;
            let client = build_http_client()?;
            let handle = tauri::async_runtime::handle();
            let transport: Rc<dyn HttpTransport> =
                Rc::new(ReqwestHttpTransport::new(client, handle));
            Rc::new(WebDavClient::new(
                &base_url,
                &cfg.username,
                &cfg.password,
                Some(transport),
                lp.post(),
                Rc::clone(&monotonic),
            ))
        }
        SyncProviderKind::Folder => {
            let folder_path = resolve_local_folder(cfg)?;
            let target = Path::new(&folder_path);
            if !target.exists() {
                return Err(format!("Sync folder does not exist: {folder_path}"));
            }
            if !target.is_dir() {
                return Err(format!(
                    "Sync folder path is not a directory: {folder_path}"
                ));
            }
            if paths_overlap(&vault_path, target) {
                return Err(
                    "Sync folder cannot be the same as, inside, or an ancestor of the active vault"
                        .to_owned(),
                );
            }
            let storage: Rc<dyn FolderStorage> = Rc::new(LocalFolderStorage::new(&folder_path));
            let folder_id = device_folder_id(&folder_path);
            let base_url = device_folder_url(&folder_id);
            let transport: Rc<dyn HttpTransport> =
                Rc::new(FolderDavTransport::new(Some(storage), &base_url, lp.post()));
            let client = Rc::new(WebDavClient::new(
                &base_url,
                "",
                "",
                Some(transport),
                lp.post(),
                Rc::clone(&monotonic),
            ));
            client.set_list_concurrency(1);
            client
        }
        SyncProviderKind::Local => unreachable!("handled above"),
    };

    let remote: Rc<dyn Remote> = Rc::<WebDavClient>::clone(&dav);
    let device = current_device_name();
    let engine = SyncEngine::new(
        &vault,
        &remote,
        &store,
        &device,
        lp.post(),
        Rc::new(current_sync_time),
        monotonic,
    );
    if cfg.provider == SyncProviderKind::Folder {
        engine.set_concurrency(1);
    }
    dav.on_exchange(engine.exchange_sink());

    let report_slot: Rc<RefCell<Option<SyncReport>>> = Rc::new(RefCell::new(None));
    let report_sink = Rc::clone(&report_slot);
    let options = SyncRunOptions {
        trigger: SyncTrigger::Manual,
        ..SyncRunOptions::default()
    };
    engine.sync(
        options,
        Some(Box::new(move |report| {
            *report_sink.borrow_mut() = Some(report.clone());
        })),
    );

    let completed = lp.run_until(|| report_slot.borrow().is_some());
    for ev in vault.borrow_mut().take_events() {
        if let VaultEvent::Changed { changes, .. } = ev {
            engine.on_vault_changed(&changes);
        }
    }
    store.borrow_mut().flush();

    let Some(report) = report_slot.borrow_mut().take() else {
        return Err(if completed {
            "Sync did not produce a report".to_owned()
        } else {
            "Sync event loop did not complete".to_owned()
        });
    };

    Ok(summarize_sync_report(&report, provider_label))
}

fn summarize_sync_report(report: &SyncReport, provider: String) -> SyncRunResultDto {
    let uploaded = u32::try_from(report.uploaded).unwrap_or(0);
    let downloaded = u32::try_from(report.downloaded).unwrap_or(0);
    let deleted =
        u32::try_from(report.deleted_local.max(0) + report.deleted_remote.max(0)).unwrap_or(0);
    let merged = u32::try_from(report.merged).unwrap_or(0);
    let conflicts = u32::try_from(report.conflicts.len()).unwrap_or(u32::MAX);
    let last_synced_at = current_clock_label();

    if report.failed() {
        let message = if report.remote_error.is_error() {
            format_webdav_error(&report.remote_error)
        } else {
            report.sync_error.message.clone()
        };
        return SyncRunResultDto {
            ok: false,
            state: SyncStateKind::Offline,
            provider,
            last_synced_at,
            uploaded,
            downloaded,
            deleted,
            merged,
            conflicts,
            message,
        };
    }

    if report.needs_confirmation {
        return SyncRunResultDto {
            ok: false,
            state: SyncStateKind::Conflict,
            provider,
            last_synced_at,
            uploaded,
            downloaded,
            deleted,
            merged,
            conflicts,
            message: format!(
                "Sync paused: {} deletions held back by safety guard",
                report.pending_deletions.len()
            ),
        };
    }

    if !report.errors.is_empty() {
        let first = &report.errors[0];
        let state = if conflicts > 0 {
            SyncStateKind::Conflict
        } else {
            SyncStateKind::Offline
        };
        return SyncRunResultDto {
            ok: false,
            state,
            provider,
            last_synced_at,
            uploaded,
            downloaded,
            deleted,
            merged,
            conflicts,
            message: format!(
                "Sync finished with {} file error(s): {}",
                report.errors.len(),
                first.message
            ),
        };
    }

    let state = if conflicts > 0 {
        SyncStateKind::Conflict
    } else {
        SyncStateKind::Synced
    };
    let message = if conflicts > 0 {
        format!("Synced with {conflicts} conflict(s) (↑{uploaded} ↓{downloaded} ⇄{merged})")
    } else if uploaded == 0 && downloaded == 0 && deleted == 0 && merged == 0 {
        "Already up to date".to_owned()
    } else {
        format!("Synced (↑{uploaded} ↓{downloaded} ⇄{merged} −{deleted})")
    };

    SyncRunResultDto {
        ok: true,
        state,
        provider,
        last_synced_at,
        uploaded,
        downloaded,
        deleted,
        merged,
        conflicts,
        message,
    }
}

// ---------------------------------------------------------------------------
// Tauri commands
// ---------------------------------------------------------------------------

/// Returns the persisted sync configuration (with password redacted to `hasPassword`).
#[tauri::command]
pub async fn sync_get_config<R: Runtime>(app: AppHandle<R>) -> Result<SyncConfigDto, String> {
    let state = app.state::<Mutex<AppBackend>>();
    let backend = state.lock().unwrap_or_else(|e| e.into_inner());
    Ok(SyncConfigDto::from(&backend.sync_config()))
}

/// Validates and persists the sync configuration to `shell-state.json` (0600 on Unix) and emits
/// an updated `sync.status` event on `brulion:event`.
#[tauri::command]
pub async fn sync_save_config<R: Runtime>(
    app: AppHandle<R>,
    config: SaveSyncConfigArgs,
) -> Result<SyncConfigDto, String> {
    let app_for_work = app.clone();
    let (dto, sync_event) = tauri::async_runtime::spawn_blocking(move || {
        let state = app_for_work.state::<Mutex<AppBackend>>();
        let mut backend = state.lock().unwrap_or_else(|e| e.into_inner());
        let merged = merge_sync_config(&backend.sync_config(), config);
        validate_sync_config(&merged)?;
        backend.set_sync_config_persisted(merged.clone());
        let status = backend.current_sync_status_snapshot();
        Ok::<_, String>((
            SyncConfigDto::from(&merged),
            ShellEvent::SyncStatus { status },
        ))
    })
    .await
    .map_err(|e| format!("Sync config task failed: {e}"))??;

    if let Err(e) = app.emit(SHELL_EVENT, sync_event) {
        log::warn!("cannot emit {SHELL_EVENT}: {e}");
    }
    Ok(dto)
}

/// Tests connectivity to the configured (or draft) Nextcloud/WebDAV server or local sync folder.
#[tauri::command]
pub async fn sync_test_connection<R: Runtime>(
    app: AppHandle<R>,
    config: Option<SaveSyncConfigArgs>,
) -> Result<SyncTestResultDto, String> {
    let effective = {
        let state = app.state::<Mutex<AppBackend>>();
        let backend = state.lock().unwrap_or_else(|e| e.into_inner());
        let existing = backend.sync_config();
        match config {
            Some(args) => merge_sync_config(&existing, args),
            None => existing,
        }
    };

    tauri::async_runtime::spawn_blocking(move || test_connection_blocking(&effective))
        .await
        .map_err(|e| format!("Sync test task failed: {e}"))
}

/// Executes a real bidirectional sync pass against the active vault, refreshes `AppBackend`
/// afterwards, and emits `vault.changed` + `sync.status` events on `brulion:event`.
#[tauri::command]
pub async fn sync_run_now<R: Runtime>(app: AppHandle<R>) -> Result<SyncRunResultDto, String> {
    if SYNC_IN_FLIGHT
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return Err("Synchronization is already in progress".to_owned());
    }
    let _guard = SyncRunGuard;

    let (vault_root, cfg, state_dir) = {
        let state = app.state::<Mutex<AppBackend>>();
        let backend = state.lock().unwrap_or_else(|e| e.into_inner());
        let vault = backend
            .active_vault_path()
            .map(str::to_owned)
            .ok_or_else(|| "No vault is currently open".to_owned())?;
        let cfg = backend.sync_config();
        let state_dir = backend.state_dir().or_else(|| {
            app.path()
                .app_data_dir()
                .or_else(|_| app.path().app_config_dir())
                .ok()
        });
        (vault, cfg, state_dir)
    };

    let vault_for_sync = vault_root.clone();
    let mut result = tauri::async_runtime::spawn_blocking(move || {
        run_sync_blocking(&vault_for_sync, &cfg, state_dir.as_deref())
    })
    .await
    .map_err(|e| format!("Sync worker task failed: {e}"))??;

    let app_for_refresh = app.clone();
    let result_snapshot = result.clone();
    let (events, total_conflicts, effective_state) =
        tauri::async_runtime::spawn_blocking(move || {
            let state = app_for_refresh.state::<Mutex<AppBackend>>();
            let mut backend = state.lock().unwrap_or_else(|e| e.into_inner());
            backend.on_external_change(&vault_root);
            let total_conflicts = backend
                .current_vault_conflict_count()
                .max(usize::try_from(result_snapshot.conflicts).unwrap_or(usize::MAX));
            let effective_state = if !result_snapshot.ok {
                result_snapshot.state
            } else if total_conflicts > 0 {
                SyncStateKind::Conflict
            } else {
                result_snapshot.state
            };
            let status = SyncStatus {
                state: effective_state,
                last_synced_at: result_snapshot.last_synced_at,
                conflict_count: total_conflicts,
                provider: result_snapshot.provider,
            };
            backend.record_native_sync_status(status.clone());
            let mut events = backend.drain_events();
            events.push(ShellEvent::SyncStatus { status });
            (events, total_conflicts, effective_state)
        })
        .await
        .map_err(|e| format!("Sync refresh task failed: {e}"))?;

    result.conflicts = u32::try_from(total_conflicts).unwrap_or(u32::MAX);
    result.state = effective_state;

    for ev in events {
        if let Err(e) = app.emit(SHELL_EVENT, ev) {
            log::warn!("cannot emit {SHELL_EVENT}: {e}");
        }
    }

    Ok(result)
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use brulion_sync::conflicts::parse_brulion_conflict;

    use super::*;

    #[test]
    fn sync_config_dto_redacts_password_and_preserves_secret_on_update() {
        let initial = PersistedSyncConfig {
            provider: SyncProviderKind::Nextcloud,
            server_url: "https://cloud.example.com".to_owned(),
            remote_folder: "Brulion".to_owned(),
            username: "jan".to_owned(),
            password: "super-secret-app-password".to_owned(),
            local_folder: String::new(),
        };

        let dto = SyncConfigDto::from(&initial);
        assert!(dto.has_password);
        let json = serde_json::to_string(&dto).unwrap();
        assert!(json.contains("\"hasPassword\":true"));
        assert!(!json.contains("super-secret-app-password"));
        assert!(!json.contains("\"password\""));

        // Editing URL/folder with `password: None` preserves the existing secret.
        let updated = merge_sync_config(
            &initial,
            SaveSyncConfigArgs {
                provider: SyncProviderKind::Nextcloud,
                server_url: "https://next.example.com".to_owned(),
                remote_folder: "Notes/Brulion".to_owned(),
                username: "jan".to_owned(),
                password: None,
                clear_password: false,
                local_folder: String::new(),
            },
        );
        assert_eq!(updated.server_url, "https://next.example.com");
        assert_eq!(updated.remote_folder, "Notes/Brulion");
        assert_eq!(updated.password, "super-secret-app-password");
        assert!(SyncConfigDto::from(&updated).has_password);

        // Blank password string without `clear_password` also preserves the secret.
        let updated_blank = merge_sync_config(
            &updated,
            SaveSyncConfigArgs {
                provider: SyncProviderKind::Nextcloud,
                server_url: "https://next.example.com".to_owned(),
                remote_folder: "Notes/Brulion".to_owned(),
                username: "jan".to_owned(),
                password: Some(String::new()),
                clear_password: false,
                local_folder: String::new(),
            },
        );
        assert_eq!(updated_blank.password, "super-secret-app-password");

        // Providing a new password replaces it.
        let replaced = merge_sync_config(
            &updated_blank,
            SaveSyncConfigArgs {
                provider: SyncProviderKind::Nextcloud,
                server_url: "https://next.example.com".to_owned(),
                remote_folder: "Notes/Brulion".to_owned(),
                username: "jan".to_owned(),
                password: Some("rotated-password".to_owned()),
                clear_password: false,
                local_folder: String::new(),
            },
        );
        assert_eq!(replaced.password, "rotated-password");

        // Explicit `clear_password` removes the secret.
        let cleared = merge_sync_config(
            &replaced,
            SaveSyncConfigArgs {
                provider: SyncProviderKind::Nextcloud,
                server_url: "https://next.example.com".to_owned(),
                remote_folder: "Notes/Brulion".to_owned(),
                username: "jan".to_owned(),
                password: Some("ignored-when-clearing".to_owned()),
                clear_password: true,
                local_folder: String::new(),
            },
        );
        assert!(cleared.password.is_empty());
        assert!(!SyncConfigDto::from(&cleared).has_password);
    }

    #[test]
    fn resolve_remote_url_validates_nextcloud_and_webdav_and_rejects_unsafe_schemes() {
        let nc = PersistedSyncConfig {
            provider: SyncProviderKind::Nextcloud,
            server_url: "cloud.example.com/".to_owned(),
            remote_folder: "Notatki/Brulion".to_owned(),
            username: "jan".to_owned(),
            password: String::new(),
            local_folder: String::new(),
        };
        assert_eq!(
            resolve_remote_url(&nc).unwrap(),
            "https://cloud.example.com/remote.php/dav/files/jan/Notatki/Brulion"
        );

        let nc_webui = PersistedSyncConfig {
            server_url: "https://cloud.example.com/apps/files/".to_owned(),
            remote_folder: "Brulion".to_owned(),
            ..nc.clone()
        };
        assert_eq!(
            resolve_remote_url(&nc_webui).unwrap(),
            "https://cloud.example.com/remote.php/dav/files/jan/Brulion"
        );

        let dav = PersistedSyncConfig {
            provider: SyncProviderKind::Webdav,
            server_url: "https://dav.example.com/files/".to_owned(),
            remote_folder: "Brulion".to_owned(),
            username: "jan".to_owned(),
            password: String::new(),
            local_folder: String::new(),
        };
        assert_eq!(
            resolve_remote_url(&dav).unwrap(),
            "https://dav.example.com/files/Brulion"
        );

        let dav_http = PersistedSyncConfig {
            server_url: "http://127.0.0.1:8080/dav/".to_owned(),
            remote_folder: String::new(),
            ..dav.clone()
        };
        assert_eq!(
            resolve_remote_url(&dav_http).unwrap(),
            "http://127.0.0.1:8080/dav"
        );

        // Unsafe schemes, missing username, and traversal segments are rejected.
        for bad in [
            PersistedSyncConfig {
                server_url: "file:///etc/passwd".to_owned(),
                ..nc.clone()
            },
            PersistedSyncConfig {
                server_url: "ftp://cloud.example.com".to_owned(),
                ..nc.clone()
            },
            PersistedSyncConfig {
                username: String::new(),
                ..nc.clone()
            },
            PersistedSyncConfig {
                server_url: "file:///etc/passwd".to_owned(),
                ..dav.clone()
            },
            PersistedSyncConfig {
                remote_folder: "../escape".to_owned(),
                ..dav
            },
        ] {
            assert!(resolve_remote_url(&bad).is_err(), "should reject {bad:?}");
        }
    }

    #[test]
    fn folder_sync_rejects_same_or_nested_directory() {
        let tmp = tempfile::tempdir().unwrap();
        let vault_dir = tmp.path().join("vault");
        let nested_dir = vault_dir.join("sync-inside");
        let state_dir = tmp.path().join("state");
        fs::create_dir_all(&nested_dir).unwrap();

        let same_cfg = PersistedSyncConfig {
            provider: SyncProviderKind::Folder,
            local_folder: vault_dir.to_string_lossy().into_owned(),
            ..PersistedSyncConfig::default()
        };
        assert!(
            run_sync_blocking(
                &vault_dir.to_string_lossy(),
                &same_cfg,
                Some(state_dir.as_path())
            )
            .is_err()
        );

        let nested_cfg = PersistedSyncConfig {
            provider: SyncProviderKind::Folder,
            local_folder: nested_dir.to_string_lossy().into_owned(),
            ..PersistedSyncConfig::default()
        };
        assert!(
            run_sync_blocking(
                &vault_dir.to_string_lossy(),
                &nested_cfg,
                Some(state_dir.as_path())
            )
            .is_err()
        );
    }

    #[test]
    fn folder_sync_end_to_end_bidirectional_three_way_merge_and_conflict() {
        let tmp = tempfile::tempdir().unwrap();
        let vault_dir = tmp.path().join("vault");
        let remote_dir = tmp.path().join("remote");
        let state_dir = tmp.path().join("state");
        fs::create_dir_all(&vault_dir).unwrap();
        fs::create_dir_all(&remote_dir).unwrap();

        fs::write(vault_dir.join("A.md"), "Local note A\n").unwrap();
        fs::write(vault_dir.join("Shared.md"), "Line 1\nLine 2\nLine 3\n").unwrap();
        fs::write(remote_dir.join("B.md"), "Remote note B\n").unwrap();

        let cfg = PersistedSyncConfig {
            provider: SyncProviderKind::Folder,
            local_folder: remote_dir.to_string_lossy().into_owned(),
            ..PersistedSyncConfig::default()
        };

        let probe = test_connection_blocking(&cfg);
        assert!(probe.ok, "folder connection test failed: {}", probe.message);

        // Pass 1: initial bidirectional sync uploads A.md + Shared.md and downloads B.md.
        let vault_str = vault_dir.to_string_lossy().into_owned();
        let run1 = run_sync_blocking(&vault_str, &cfg, Some(state_dir.as_path())).unwrap();
        assert!(run1.ok, "run1 failed: {}", run1.message);
        assert_eq!(run1.state, SyncStateKind::Synced);
        assert_eq!(run1.provider, "Folder");
        assert!(run1.uploaded >= 2, "expected A.md and Shared.md uploaded");
        assert!(run1.downloaded >= 1, "expected B.md downloaded");
        assert_eq!(run1.conflicts, 0);
        assert_eq!(
            fs::read_to_string(remote_dir.join("A.md")).unwrap(),
            "Local note A\n"
        );
        assert_eq!(
            fs::read_to_string(remote_dir.join("Shared.md")).unwrap(),
            "Line 1\nLine 2\nLine 3\n"
        );
        assert_eq!(
            fs::read_to_string(vault_dir.join("B.md")).unwrap(),
            "Remote note B\n"
        );

        // Pass 2: non-overlapping edits on both sides trigger a clean 3-way merge.
        fs::write(
            vault_dir.join("Shared.md"),
            "Line 1 local edit\nLine 2\nLine 3\n",
        )
        .unwrap();
        fs::write(
            remote_dir.join("Shared.md"),
            "Line 1\nLine 2\nLine 3 remote edit\n",
        )
        .unwrap();

        let run2 = run_sync_blocking(&vault_str, &cfg, Some(state_dir.as_path())).unwrap();
        assert!(run2.ok, "run2 failed: {}", run2.message);
        assert_eq!(run2.state, SyncStateKind::Synced);
        assert!(run2.merged >= 1, "expected 3-way merge of Shared.md");
        assert_eq!(run2.conflicts, 0);
        let expected_merged = "Line 1 local edit\nLine 2\nLine 3 remote edit\n";
        assert_eq!(
            fs::read_to_string(vault_dir.join("Shared.md")).unwrap(),
            expected_merged
        );
        assert_eq!(
            fs::read_to_string(remote_dir.join("Shared.md")).unwrap(),
            expected_merged
        );

        // Pass 3: conflicting edits to the same line produce a Brulion conflict copy.
        let local_conflict = "Line 1 local edit\nLine 2 LOCAL CONFLICT\nLine 3 remote edit\n";
        let remote_conflict =
            "Line 1 local edit\nLine 2 REMOTE CONFLICT DIFFERENT LEN\nLine 3 remote edit\n";
        fs::write(vault_dir.join("Shared.md"), local_conflict).unwrap();
        fs::write(remote_dir.join("Shared.md"), remote_conflict).unwrap();

        let run3 = run_sync_blocking(&vault_str, &cfg, Some(state_dir.as_path())).unwrap();
        assert!(run3.ok, "run3 failed: {}", run3.message);
        assert_eq!(run3.state, SyncStateKind::Conflict);
        assert_eq!(run3.conflicts, 1);
        assert_eq!(
            fs::read_to_string(vault_dir.join("Shared.md")).unwrap(),
            local_conflict
        );

        let conflict_files: Vec<String> = fs::read_dir(&vault_dir)
            .unwrap()
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| parse_brulion_conflict(name).is_some())
            .collect();
        assert_eq!(
            conflict_files.len(),
            1,
            "expected one conflict copy in vault, found: {conflict_files:?}"
        );
        assert_eq!(
            fs::read_to_string(vault_dir.join(&conflict_files[0])).unwrap(),
            remote_conflict
        );
    }
}
