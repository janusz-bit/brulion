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
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use brulion_app_shell::{ShellEvent, SyncStateKind, SyncStatus};
use brulion_extensions::events::Origin;
use brulion_qt::{IsoDateTime, IsoZone};
use brulion_sync::encryptingtransport::EncryptingTransport;
use brulion_sync::encryption::Keys;
use brulion_sync::encryptionkeys::{
    DEFAULT_ITERATIONS, KEY_FILE_PATH, MIN_PASSWORD_LENGTH, UnlockError, create_key_file,
    is_password_acceptable, parse_recovery_key, unlock_with_password, unlock_with_recovery_key,
};
use brulion_sync::errors::{WebDavError, WebDavErrorCode};
use brulion_sync::folderstorage::{FolderStorage, LocalFolderStorage};
use brulion_sync::foldertransport::{FolderDavTransport, device_folder_id, device_folder_url};
use brulion_sync::http::{
    HttpTransport, TransportRequest, TransportResponse, body_limit, is_same_server, timeout_text,
};
use brulion_sync::remote::{
    Callback, GetOptions, GetResult, Post, PutOptions, PutResult, Remote, SyncTime, Task,
};
use brulion_sync::request::NowMs;
use brulion_sync::syncengine::SyncEngine;
use brulion_sync::synchistory::{SyncHistory, SyncRunRecord, sync_outcome_name, time_text};
use brulion_sync::synctypes::{
    ProgressPhase, SyncAction, SyncChange, SyncProgress, SyncReport, SyncRunOptions, SyncTrigger,
    sync_action_name, sync_trigger_name,
};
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

/// Tauri event name emitting live file/byte sync progress updates.
pub const SYNC_PROGRESS_EVENT: &str = "brulion:sync-progress";

/// Serializes concurrent `sync_run_now` invocations from the UI.
static SYNC_IN_FLIGHT: AtomicBool = AtomicBool::new(false);

/// Requests cooperative cancellation of the currently running sync pass.
static SYNC_CANCEL_REQUESTED: AtomicBool = AtomicBool::new(false);

/// Epoch seconds of the most recent completed/attempted sync run (used by the background scheduler).
static LAST_SYNC_EPOCH_SECS: AtomicU64 = AtomicU64::new(0);

/// Pending mass-deletion items held back by the deletion guard, keyed by normalized vault root.
fn pending_deletions_store() -> &'static Mutex<HashMap<String, Vec<SyncDeletionItemDto>>> {
    static STORE: OnceLock<Mutex<HashMap<String, Vec<SyncDeletionItemDto>>>> = OnceLock::new();
    STORE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn set_pending_deletions_for_vault(vault_root: &str, items: Vec<SyncDeletionItemDto>) {
    let key = normalize_root_str(vault_root);
    if key.is_empty() {
        return;
    }
    let mut guard = pending_deletions_store()
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if items.is_empty() {
        guard.remove(&key);
    } else {
        guard.insert(key, items);
    }
}

fn get_pending_deletions_for_vault(vault_root: &str) -> Vec<SyncDeletionItemDto> {
    let key = normalize_root_str(vault_root);
    if key.is_empty() {
        return Vec::new();
    }
    let guard = pending_deletions_store()
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    guard.get(&key).cloned().unwrap_or_default()
}

fn epoch_secs_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Whether a sync pass runs now.
pub(crate) fn is_syncing() -> bool {
    SYNC_IN_FLIGHT.load(Ordering::Acquire)
}

struct SyncRunGuard;

impl Drop for SyncRunGuard {
    fn drop(&mut self) {
        // Record attempt completion time even when a sync pass errors (e.g. bad config/offline)
        // so the background ticker respects `sync_interval_minutes` instead of retrying every 30s.
        LAST_SYNC_EPOCH_SECS.store(epoch_secs_now(), Ordering::Release);
        SYNC_CANCEL_REQUESTED.store(false, Ordering::Release);
        SYNC_IN_FLIGHT.store(false, Ordering::Release);
    }
}

/// Optional live progress emitter for [`run_sync_blocking_with_options`].
pub type ProgressEmitFn = Arc<dyn Fn(SyncProgressDto) + Send + Sync>;

/// Parameters customizing a single sync run execution.
#[derive(Clone, Default)]
pub struct SyncExecutionRequest {
    pub trigger: SyncTrigger,
    pub confirm_deletions: bool,
    pub allow_empty_side: bool,
    /// With `confirm_deletions`: the approved deletions; any other plan deletes nothing.
    pub expected_deletions: Option<Vec<SyncChange>>,
    pub start_over: bool,
    /// The notebook's device state folder (`AppBackend::device_state_dir`), so the vault keeps
    /// replaced or merged files in its version history with reason `"sync"`.
    pub device_state_dir: Option<String>,
    pub on_progress: Option<ProgressEmitFn>,
}

impl SyncExecutionRequest {
    /// A plain run started by the user.
    fn manual() -> Self {
        Self {
            trigger: SyncTrigger::Manual,
            ..Self::default()
        }
    }
}

// ---------------------------------------------------------------------------
// Public IPC DTOs
// ---------------------------------------------------------------------------

/// Public sync configuration returned to the webview (never contains plaintext secrets).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncConfigDto {
    pub provider: SyncProviderKind,
    pub server_url: String,
    pub remote_folder: String,
    pub username: String,
    pub has_password: bool,
    pub local_folder: String,
    #[serde(default)]
    pub e2e_enabled: bool,
    #[serde(default)]
    pub has_e2e_passphrase: bool,
    #[serde(default)]
    pub sync_interval_minutes: u32,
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
            e2e_enabled: cfg.e2e_enabled,
            has_e2e_passphrase: !cfg.e2e_passphrase.is_empty(),
            sync_interval_minutes: cfg.sync_interval_minutes,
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
    #[serde(default)]
    pub e2e_enabled: bool,
    #[serde(default)]
    pub e2e_passphrase: Option<String>,
    #[serde(default)]
    pub clear_e2e_passphrase: bool,
    #[serde(default)]
    pub sync_interval_minutes: Option<u32>,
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
            .field("e2e_enabled", &self.e2e_enabled)
            .field(
                "has_e2e_passphrase_input",
                &self
                    .e2e_passphrase
                    .as_deref()
                    .is_some_and(|p| !p.is_empty()),
            )
            .field("clear_e2e_passphrase", &self.clear_e2e_passphrase)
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

/// One file held back by the mass-deletion safety guard.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncDeletionItemDto {
    pub path: String,
    /// `"local"` (would delete from this device) or `"remote"` (would delete from server).
    pub direction: String,
}

/// Live file/byte progress payload emitted over [`SYNC_PROGRESS_EVENT`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncProgressDto {
    pub running: bool,
    pub phase: String,
    pub done: u32,
    pub total: u32,
    pub path: String,
    pub bytes_done: u64,
    pub changes: u32,
    pub errors: u32,
    pub elapsed_ms: u64,
}

/// One file change entry inside a recorded sync history run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncHistoryChangeDto {
    pub action: String,
    pub path: String,
}

/// One file error entry inside a recorded sync history run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncHistoryErrorDto {
    pub path: String,
    pub message: String,
    pub code: String,
    pub status: i32,
}

/// One completed sync run exposed to `SyncHistoryList` and `SyncRunDetails`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncHistoryRunDto {
    pub run_number: i32,
    pub started_at: String,
    pub finished_at: String,
    pub duration_ms: i64,
    pub trigger: String,
    pub outcome: String,
    pub uploaded: u32,
    pub downloaded: u32,
    pub deleted_local: u32,
    pub deleted_remote: u32,
    pub merged: u32,
    pub conflicts: u32,
    pub file_errors: u32,
    pub pending_deletions: u32,
    pub repeats: i32,
    pub error_message: String,
    pub conflict_paths: Vec<String>,
    pub errors: Vec<SyncHistoryErrorDto>,
    pub changes: Vec<SyncHistoryChangeDto>,
}

/// Result of `sync_run_now` / `sync_resolve_deletion_guard`.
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
    #[serde(default)]
    pub encrypted: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recovery_key: Option<String>,
    #[serde(default)]
    pub needs_confirmation: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pending_deletions: Vec<SyncDeletionItemDto>,
}

// ---------------------------------------------------------------------------
// Config merging & validation
// ---------------------------------------------------------------------------

/// Returns the `(provider, normalized_origin)` secret binding for a remote Nextcloud/WebDAV sync
/// configuration, or `None` for non-remote providers (`Local`, `Folder`) or empty, malformed,
/// schemeless, or non-HTTP(S) `server_url` values.
fn sync_password_destination(
    provider: SyncProviderKind,
    server_url: &str,
) -> Option<(SyncProviderKind, String)> {
    match provider {
        SyncProviderKind::Nextcloud | SyncProviderKind::Webdav => {
            crate::integrations::http_origin(server_url).map(|origin| (provider, origin))
        }
        SyncProviderKind::Local | SyncProviderKind::Folder => None,
    }
}

/// Merges a UI update into `existing`, keeping the stored server `password` only when `args`
/// targets the same `(provider, HTTP(S) origin)` and no replacement or `clear_password` is set,
/// while preserving vault-local `e2e_passphrase` across server edits unless `clear_e2e_passphrase`
/// is set.
pub fn merge_sync_config(
    existing: &PersistedSyncConfig,
    args: SaveSyncConfigArgs,
) -> PersistedSyncConfig {
    let same_destination = matches!(
        (
            sync_password_destination(existing.provider, &existing.server_url),
            sync_password_destination(args.provider, &args.server_url),
        ),
        (Some(prev), Some(next)) if prev == next
    );
    let password = if args.clear_password
        || matches!(
            args.provider,
            SyncProviderKind::Local | SyncProviderKind::Folder
        ) {
        String::new()
    } else {
        match args.password {
            Some(pwd) if !pwd.is_empty() => pwd,
            _ if same_destination => existing.password.clone(),
            _ => String::new(),
        }
    };
    let e2e_passphrase = if args.clear_e2e_passphrase {
        String::new()
    } else {
        match args.e2e_passphrase {
            Some(pass) if !pass.is_empty() => pass,
            _ => existing.e2e_passphrase.clone(),
        }
    };
    let mut merged = PersistedSyncConfig {
        provider: args.provider,
        server_url: args.server_url,
        remote_folder: args.remote_folder,
        username: args.username,
        password,
        local_folder: args.local_folder,
        e2e_enabled: args.e2e_enabled,
        e2e_passphrase,
        sync_interval_minutes: args
            .sync_interval_minutes
            .unwrap_or(existing.sync_interval_minutes),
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

/// Validates an end-to-end encryption passphrase (non-empty and at least [`MIN_PASSWORD_LENGTH`]
/// trimmed UTF-16 units as required by [`brulion_sync::encryptionkeys`]).
pub fn validate_e2e_passphrase(passphrase: &str) -> Result<(), String> {
    if passphrase.trim().is_empty() {
        return Err("End-to-end encryption passphrase is required".to_owned());
    }
    if !is_password_acceptable(passphrase) {
        return Err(format!(
            "End-to-end encryption passphrase must be at least {MIN_PASSWORD_LENGTH} characters"
        ));
    }
    Ok(())
}

/// Validates `cfg` before saving it to `shell-state.json`.
pub fn validate_sync_config(cfg: &PersistedSyncConfig) -> Result<(), String> {
    match cfg.provider {
        SyncProviderKind::Local => return Ok(()),
        SyncProviderKind::Nextcloud | SyncProviderKind::Webdav => {
            resolve_remote_url(cfg)?;
        }
        SyncProviderKind::Folder => {
            resolve_local_folder(cfg)?;
        }
    }
    if cfg.e2e_enabled {
        validate_e2e_passphrase(&cfg.e2e_passphrase)?;
    }
    Ok(())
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
pub(crate) struct SyncEventLoop {
    queue: RefCell<VecDeque<Task>>,
}

impl SyncEventLoop {
    pub(crate) fn new() -> Rc<Self> {
        Rc::new(Self::default())
    }

    pub(crate) fn post(self: &Rc<Self>) -> Post {
        let me = Rc::clone(self);
        Rc::new(move |task| me.queue.borrow_mut().push_back(task))
    }

    pub(crate) fn run_until(&self, done: impl Fn() -> bool) -> bool {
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

pub(crate) fn build_http_client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .user_agent(format!("Brulion/{}", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| format!("Cannot initialize HTTP client: {e}"))
}

pub(crate) async fn execute_http_request(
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

pub(crate) fn current_sync_time() -> SyncTime {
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

pub(crate) fn current_clock_label() -> String {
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
// End-to-end encryption key-file lifecycle (.brulion/encryption.json)
// ---------------------------------------------------------------------------

enum E2eProbeOutcome {
    Unlocked(Keys),
    NeedsInitialization,
}

struct PreparedE2eKeys {
    keys: Keys,
    recovery_key: Option<String>,
}

fn dav_test_blocking(dav: &WebDavClient, lp: &SyncEventLoop) -> Result<(), String> {
    let slot: Rc<RefCell<Option<WebDavTestResult>>> = Rc::new(RefCell::new(None));
    let sink = Rc::clone(&slot);
    dav.test(Box::new(move |res| {
        *sink.borrow_mut() = Some(res);
    }));
    let completed = lp.run_until(|| slot.borrow().is_some());
    match slot.borrow_mut().take() {
        Some(res) if res.ok => Ok(()),
        Some(res) => Err(format_webdav_error(&res.error)),
        None => Err(if completed {
            "Connection test returned no response".to_owned()
        } else {
            "Connection test did not complete".to_owned()
        }),
    }
}

fn dav_get_blocking(
    dav: &WebDavClient,
    lp: &SyncEventLoop,
    path: &str,
) -> Result<GetResult, String> {
    let slot: Rc<RefCell<Option<GetResult>>> = Rc::new(RefCell::new(None));
    let sink = Rc::clone(&slot);
    dav.get(
        path,
        GetOptions::default(),
        Box::new(move |res| {
            *sink.borrow_mut() = Some(res);
        }),
    );
    let completed = lp.run_until(|| slot.borrow().is_some());
    slot.borrow_mut().take().ok_or_else(|| {
        if completed {
            format!("GET {path} returned no response")
        } else {
            format!("GET {path} did not complete")
        }
    })
}

fn dav_ensure_base_blocking(dav: &WebDavClient, lp: &SyncEventLoop) -> Result<WebDavError, String> {
    let slot: Rc<RefCell<Option<WebDavError>>> = Rc::new(RefCell::new(None));
    let sink = Rc::clone(&slot);
    dav.ensure_base(Box::new(move |err| {
        *sink.borrow_mut() = Some(err);
    }));
    let completed = lp.run_until(|| slot.borrow().is_some());
    slot.borrow_mut().take().ok_or_else(|| {
        if completed {
            "Creating remote sync folder returned no response".to_owned()
        } else {
            "Creating remote sync folder did not complete".to_owned()
        }
    })
}

fn dav_put_blocking(
    dav: &WebDavClient,
    lp: &SyncEventLoop,
    path: &str,
    data: Vec<u8>,
    options: PutOptions,
) -> Result<PutResult, String> {
    let slot: Rc<RefCell<Option<PutResult>>> = Rc::new(RefCell::new(None));
    let sink = Rc::clone(&slot);
    dav.put(
        path,
        data,
        options,
        Box::new(move |res| {
            *sink.borrow_mut() = Some(res);
        }),
    );
    let completed = lp.run_until(|| slot.borrow().is_some());
    slot.borrow_mut().take().ok_or_else(|| {
        if completed {
            format!("PUT {path} returned no response")
        } else {
            format!("PUT {path} did not complete")
        }
    })
}

fn unlock_e2e_key_file(key_file: &[u8], passphrase: &str) -> Result<Keys, String> {
    let unlocked = if parse_recovery_key(passphrase).is_some() {
        let by_recovery = unlock_with_recovery_key(key_file, passphrase);
        if by_recovery.error == UnlockError::WrongSecret {
            unlock_with_password(key_file, passphrase)
        } else {
            by_recovery
        }
    } else {
        unlock_with_password(key_file, passphrase)
    };
    match unlocked.error {
        UnlockError::None => {
            let keys = Keys::from_notebook_key(unlocked.notebook_key.as_slice());
            if keys.is_valid() {
                Ok(keys)
            } else {
                Err("Encryption key file yielded an invalid notebook key".to_owned())
            }
        }
        UnlockError::WrongSecret => Err(
            "Wrong encryption passphrase: cannot unlock remote .brulion/encryption.json".to_owned(),
        ),
        UnlockError::Malformed => {
            Err("Remote .brulion/encryption.json is malformed or corrupted".to_owned())
        }
        UnlockError::UnknownVersion => Err(
            "Remote .brulion/encryption.json uses a newer format version; please update Brulion"
                .to_owned(),
        ),
    }
}

/// Probes `.brulion/encryption.json` without mutating the remote target.
fn probe_e2e_keys_blocking(
    plain_dav: &WebDavClient,
    lp: &SyncEventLoop,
    passphrase: &str,
) -> Result<E2eProbeOutcome, String> {
    if passphrase.trim().is_empty() {
        return Err("End-to-end encryption passphrase is required".to_owned());
    }
    let fetched = dav_get_blocking(plain_dav, lp, KEY_FILE_PATH)?;
    if !fetched.error.is_error() {
        let keys = unlock_e2e_key_file(&fetched.data, passphrase)?;
        return Ok(E2eProbeOutcome::Unlocked(keys));
    }
    if fetched.error.is(WebDavErrorCode::NotFound) {
        if !is_password_acceptable(passphrase) {
            return Err(format!(
                "End-to-end encryption passphrase must be at least {MIN_PASSWORD_LENGTH} characters"
            ));
        }
        return Ok(E2eProbeOutcome::NeedsInitialization);
    }
    Err(format_webdav_error(&fetched.error))
}

/// Unlocks an existing remote `.brulion/encryption.json` or initializes a fresh one on first
/// encrypted sync (returning its one-time recovery key).
fn prepare_e2e_keys_blocking(
    plain_dav: &WebDavClient,
    lp: &SyncEventLoop,
    passphrase: &str,
) -> Result<PreparedE2eKeys, String> {
    match probe_e2e_keys_blocking(plain_dav, lp, passphrase)? {
        E2eProbeOutcome::Unlocked(keys) => Ok(PreparedE2eKeys {
            keys,
            recovery_key: None,
        }),
        E2eProbeOutcome::NeedsInitialization => {
            let created =
                create_key_file(passphrase, None, DEFAULT_ITERATIONS).ok_or_else(|| {
                    format!(
                        "End-to-end encryption passphrase must be at least {MIN_PASSWORD_LENGTH} characters"
                    )
                })?;
            let keys = Keys::from_notebook_key(created.notebook_key.as_slice());
            if !keys.is_valid() {
                return Err("Generated an invalid end-to-end encryption notebook key".to_owned());
            }

            let base_err = dav_ensure_base_blocking(plain_dav, lp)?;
            if base_err.is_error() {
                return Err(format_webdav_error(&base_err));
            }

            let put_res = dav_put_blocking(
                plain_dav,
                lp,
                KEY_FILE_PATH,
                created.key_file,
                PutOptions {
                    if_none_match: true,
                    ..PutOptions::default()
                },
            )?;
            if put_res.error.is_error() {
                if put_res.error.is(WebDavErrorCode::Precondition) {
                    let raced = dav_get_blocking(plain_dav, lp, KEY_FILE_PATH)?;
                    if !raced.error.is_error() {
                        let raced_keys = unlock_e2e_key_file(&raced.data, passphrase)?;
                        return Ok(PreparedE2eKeys {
                            keys: raced_keys,
                            recovery_key: None,
                        });
                    }
                }
                return Err(format_webdav_error(&put_res.error));
            }

            Ok(PreparedE2eKeys {
                keys,
                recovery_key: Some(created.recovery_key),
            })
        }
    }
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
            if !cfg.e2e_enabled {
                return SyncTestResultDto {
                    ok: true,
                    message: "Sync folder is readable and writable".to_owned(),
                    resolved_url: Some(folder),
                };
            }

            let lp = SyncEventLoop::new();
            let started = Instant::now();
            let now_ms: NowMs =
                Rc::new(move || i64::try_from(started.elapsed().as_millis()).unwrap_or(i64::MAX));
            let storage: Rc<dyn FolderStorage> = Rc::new(LocalFolderStorage::new(&folder));
            let folder_id = device_folder_id(&folder);
            let base_url = device_folder_url(&folder_id);
            let raw_transport: Rc<dyn HttpTransport> =
                Rc::new(FolderDavTransport::new(Some(storage), &base_url, lp.post()));
            let plain_dav = WebDavClient::new(
                &base_url,
                "",
                "",
                Some(Rc::clone(&raw_transport)),
                lp.post(),
                Rc::clone(&now_ms),
            );
            plain_dav.set_list_concurrency(1);

            match probe_e2e_keys_blocking(&plain_dav, &lp, &cfg.e2e_passphrase) {
                Err(message) => SyncTestResultDto {
                    ok: false,
                    message,
                    resolved_url: Some(folder),
                },
                Ok(E2eProbeOutcome::NeedsInitialization) => SyncTestResultDto {
                    ok: true,
                    message:
                        "Sync folder is readable and writable — encryption will be initialized on first sync"
                            .to_owned(),
                    resolved_url: Some(folder),
                },
                Ok(E2eProbeOutcome::Unlocked(keys)) => {
                    let enc_transport: Rc<dyn HttpTransport> =
                        Rc::new(EncryptingTransport::new(Some(raw_transport), &base_url, keys));
                    let enc_dav = WebDavClient::new(
                        &base_url,
                        "",
                        "",
                        Some(enc_transport),
                        lp.post(),
                        now_ms,
                    );
                    enc_dav.set_list_concurrency(1);
                    match dav_test_blocking(&enc_dav, &lp) {
                        Ok(()) => SyncTestResultDto {
                            ok: true,
                            message:
                                "Sync folder is readable and writable — encryption passphrase verified"
                                    .to_owned(),
                            resolved_url: Some(folder),
                        },
                        Err(message) => SyncTestResultDto {
                            ok: false,
                            message,
                            resolved_url: Some(folder),
                        },
                    }
                }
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
            if cfg.e2e_enabled && cfg.e2e_passphrase.trim().is_empty() {
                return SyncTestResultDto {
                    ok: false,
                    message: "End-to-end encryption passphrase is required".to_owned(),
                    resolved_url: Some(resolved_url),
                };
            }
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
            let raw_transport: Rc<dyn HttpTransport> =
                Rc::new(ReqwestHttpTransport::new(client, handle));
            let plain_dav = WebDavClient::new(
                &resolved_url,
                &cfg.username,
                &cfg.password,
                Some(Rc::clone(&raw_transport)),
                lp.post(),
                Rc::clone(&now_ms),
            );
            plain_dav.set_timeout(TEST_CONNECTION_TIMEOUT_MS);

            if let Err(message) = dav_test_blocking(&plain_dav, &lp) {
                return SyncTestResultDto {
                    ok: false,
                    message,
                    resolved_url: Some(resolved_url),
                };
            }
            if !cfg.e2e_enabled {
                return SyncTestResultDto {
                    ok: true,
                    message: "Connection successful".to_owned(),
                    resolved_url: Some(resolved_url),
                };
            }

            match probe_e2e_keys_blocking(&plain_dav, &lp, &cfg.e2e_passphrase) {
                Err(message) => SyncTestResultDto {
                    ok: false,
                    message,
                    resolved_url: Some(resolved_url),
                },
                Ok(E2eProbeOutcome::NeedsInitialization) => SyncTestResultDto {
                    ok: true,
                    message: "Connection successful — encryption will be initialized on first sync"
                        .to_owned(),
                    resolved_url: Some(resolved_url),
                },
                Ok(E2eProbeOutcome::Unlocked(keys)) => {
                    let enc_transport: Rc<dyn HttpTransport> = Rc::new(EncryptingTransport::new(
                        Some(raw_transport),
                        &resolved_url,
                        keys,
                    ));
                    let enc_dav = WebDavClient::new(
                        &resolved_url,
                        &cfg.username,
                        &cfg.password,
                        Some(enc_transport),
                        lp.post(),
                        now_ms,
                    );
                    enc_dav.set_timeout(TEST_CONNECTION_TIMEOUT_MS);
                    match dav_test_blocking(&enc_dav, &lp) {
                        Ok(()) => SyncTestResultDto {
                            ok: true,
                            message: "Connection successful — encryption passphrase verified"
                                .to_owned(),
                            resolved_url: Some(resolved_url),
                        },
                        Err(message) => SyncTestResultDto {
                            ok: false,
                            message,
                            resolved_url: Some(resolved_url),
                        },
                    }
                }
            }
        }
    }
}

fn progress_phase_name(phase: ProgressPhase) -> &'static str {
    match phase {
        ProgressPhase::Connecting => "connecting",
        ProgressPhase::Listing => "listing",
        ProgressPhase::ListingLocal => "listing-local",
        ProgressPhase::Comparing => "comparing",
        ProgressPhase::Syncing => "syncing",
        ProgressPhase::Saving => "saving",
        ProgressPhase::Done => "done",
    }
}

fn progress_to_dto(p: &SyncProgress, running: bool) -> SyncProgressDto {
    SyncProgressDto {
        running,
        phase: progress_phase_name(p.phase).to_string(),
        done: u32::try_from(p.done.max(0)).unwrap_or(0),
        total: u32::try_from(p.total.max(0)).unwrap_or(0),
        path: p.path.clone(),
        bytes_done: u64::try_from(p.bytes_done.max(0)).unwrap_or(0),
        changes: u32::try_from(p.changes.max(0)).unwrap_or(0),
        errors: u32::try_from(p.errors.max(0)).unwrap_or(0),
        elapsed_ms: u64::try_from(p.elapsed_ms.max(0)).unwrap_or(0),
    }
}

fn history_store_path(sync_state_dir: Option<&Path>, vault_id: &str) -> Option<PathBuf> {
    sync_state_dir.map(|dir| dir.join("sync").join(vault_id).join("history.json"))
}

fn history_changes_path(sync_state_dir: Option<&Path>, vault_id: &str) -> Option<PathBuf> {
    sync_state_dir.map(|dir| dir.join("sync").join(vault_id).join("history-changes.json"))
}

fn load_changes_map(path: &Path) -> HashMap<i32, Vec<SyncHistoryChangeDto>> {
    fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str::<HashMap<i32, Vec<SyncHistoryChangeDto>>>(&raw).ok())
        .unwrap_or_default()
}

fn save_changes_map(path: &Path, map: &HashMap<i32, Vec<SyncHistoryChangeDto>>) {
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string(map) {
        let _ = fs::write(path, json);
    }
}

fn record_sync_history(
    fs: Arc<dyn VaultFs>,
    sync_state_dir: Option<&Path>,
    vault_id: &str,
    report: &SyncReport,
) {
    let Some(hist_path) = history_store_path(sync_state_dir, vault_id) else {
        return;
    };
    if let Some(parent) = hist_path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let store = LocalStore::new(fs, &hist_path.to_string_lossy());
    let mut history = SyncHistory::new(Some(store), SyncHistory::DEFAULT_CAPACITY as i32);
    let mut report_with_num = report.clone();
    if report_with_num.run_number <= 0 {
        report_with_num.run_number = history.next_number();
    }
    let run_number = report_with_num.run_number;
    history.add_report(&report_with_num, false);
    if let Some(s) = history.store_mut() {
        s.flush();
    }
    if let Some(changes_path) = history_changes_path(sync_state_dir, vault_id) {
        let mut map = load_changes_map(&changes_path);
        let run_changes: Vec<SyncHistoryChangeDto> = report
            .changes
            .iter()
            .take(100)
            .map(|c| SyncHistoryChangeDto {
                action: sync_action_name(c.action).to_string(),
                path: c.path.clone(),
            })
            .collect();
        map.insert(run_number, run_changes);
        // Prune change details for runs no longer in SyncHistory
        let active_runs: std::collections::HashSet<i32> =
            history.runs().iter().map(|r| r.number).collect();
        map.retain(|k, _| active_runs.contains(k));
        save_changes_map(&changes_path, &map);
    }
}

fn record_to_dto(
    r: &SyncRunRecord,
    changes_map: &HashMap<i32, Vec<SyncHistoryChangeDto>>,
) -> SyncHistoryRunDto {
    SyncHistoryRunDto {
        run_number: r.number,
        started_at: time_text(r.started.as_ref()),
        finished_at: time_text(r.finished.as_ref()),
        duration_ms: r.duration_ms,
        trigger: sync_trigger_name(r.trigger).to_string(),
        outcome: sync_outcome_name(r.outcome).to_string(),
        uploaded: u32::try_from(r.uploaded.max(0)).unwrap_or(0),
        downloaded: u32::try_from(r.downloaded.max(0)).unwrap_or(0),
        deleted_local: u32::try_from(r.deleted_local.max(0)).unwrap_or(0),
        deleted_remote: u32::try_from(r.deleted_remote.max(0)).unwrap_or(0),
        merged: u32::try_from(r.merged.max(0)).unwrap_or(0),
        conflicts: u32::try_from(r.conflicts.max(0)).unwrap_or(0),
        file_errors: u32::try_from(r.file_errors.max(0)).unwrap_or(0),
        pending_deletions: u32::try_from(r.pending_deletions.max(0)).unwrap_or(0),
        repeats: r.repeats,
        error_message: r.error_message.clone(),
        conflict_paths: r.conflict_paths.clone(),
        errors: r
            .errors
            .iter()
            .map(|e| SyncHistoryErrorDto {
                path: e.path.clone(),
                message: e.message.clone(),
                code: e.code.clone(),
                status: e.status,
            })
            .collect(),
        changes: changes_map.get(&r.number).cloned().unwrap_or_default(),
    }
}

/// Loads recorded sync run history for the vault at `vault_root`.
pub fn load_sync_history_blocking(
    vault_root: &str,
    sync_state_dir: Option<&Path>,
) -> Result<Vec<SyncHistoryRunDto>, String> {
    load_sync_history_blocking_with_limit(vault_root, sync_state_dir, None)
}

/// Loads recorded sync run history for the vault at `vault_root`, optionally capped to `limit`
/// newest runs.
pub fn load_sync_history_blocking_with_limit(
    vault_root: &str,
    sync_state_dir: Option<&Path>,
    limit: Option<usize>,
) -> Result<Vec<SyncHistoryRunDto>, String> {
    let vault_path = validate_root(vault_root)?;
    let vault_root_norm = normalize_root_str(&vault_path.to_string_lossy());
    let fs: Arc<dyn VaultFs> = Arc::new(StdFs::new());
    let clock: Arc<dyn VaultClock> = Arc::new(SystemClock);
    let mut vault = Vault::new(&vault_root_norm, "", Arc::clone(&fs), clock);
    vault
        .open()
        .map_err(|e| format!("Cannot open vault for sync history: {e}"))?;
    let vault_id = vault.id().to_owned();
    let Some(hist_path) = history_store_path(sync_state_dir, &vault_id) else {
        return Ok(Vec::new());
    };
    let store = LocalStore::new(fs, &hist_path.to_string_lossy());
    let history = SyncHistory::new(Some(store), SyncHistory::DEFAULT_CAPACITY as i32);
    let changes_map = history_changes_path(sync_state_dir, &vault_id)
        .map(|p| load_changes_map(&p))
        .unwrap_or_default();
    let mut runs: Vec<SyncHistoryRunDto> = history
        .runs()
        .iter()
        .map(|r| record_to_dto(r, &changes_map))
        .collect();
    if let Some(max) = limit {
        runs.truncate(max);
    }
    Ok(runs)
}

/// Clears recorded sync run history for the vault at `vault_root`.
pub fn clear_sync_history_blocking(
    vault_root: &str,
    sync_state_dir: Option<&Path>,
) -> Result<bool, String> {
    let vault_path = validate_root(vault_root)?;
    let vault_root_norm = normalize_root_str(&vault_path.to_string_lossy());
    let fs: Arc<dyn VaultFs> = Arc::new(StdFs::new());
    let clock: Arc<dyn VaultClock> = Arc::new(SystemClock);
    let mut vault = Vault::new(&vault_root_norm, "", Arc::clone(&fs), clock);
    vault
        .open()
        .map_err(|e| format!("Cannot open vault for sync history: {e}"))?;
    let vault_id = vault.id().to_owned();
    let Some(hist_path) = history_store_path(sync_state_dir, &vault_id) else {
        return Ok(false);
    };
    let store = LocalStore::new(fs, &hist_path.to_string_lossy());
    let mut history = SyncHistory::new(Some(store), SyncHistory::DEFAULT_CAPACITY as i32);
    let cleared = history.clear();
    if let Some(s) = history.store_mut() {
        s.flush();
    }
    if let Some(changes_path) = history_changes_path(sync_state_dir, &vault_id) {
        let _ = fs::remove_file(changes_path);
    }
    Ok(cleared)
}

/// Runs a full bidirectional `brulion-sync` synchronization pass against `vault_root` with default
/// manual options.
pub fn run_sync_blocking(
    vault_root: &str,
    cfg: &PersistedSyncConfig,
    sync_state_dir: Option<&Path>,
) -> Result<SyncRunResultDto, String> {
    run_sync_blocking_with_options(
        vault_root,
        cfg,
        sync_state_dir,
        SyncExecutionRequest {
            trigger: SyncTrigger::Manual,
            ..SyncExecutionRequest::default()
        },
    )
}

/// Runs a full bidirectional `brulion-sync` synchronization pass against `vault_root` with
/// customizable trigger, deletion-guard confirmation, start-over recovery, and live progress hook.
pub fn run_sync_blocking_with_options(
    vault_root: &str,
    cfg: &PersistedSyncConfig,
    sync_state_dir: Option<&Path>,
    req: SyncExecutionRequest,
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
            encrypted: false,
            recovery_key: None,
            needs_confirmation: false,
            pending_deletions: Vec::new(),
        });
    }

    if cfg.e2e_enabled && cfg.e2e_passphrase.trim().is_empty() {
        return Err("End-to-end encryption passphrase is required".to_owned());
    }

    let vault_path = validate_root(vault_root)?;
    let vault_root_norm = normalize_root_str(&vault_path.to_string_lossy());

    let fs: Arc<dyn VaultFs> = Arc::new(StdFs::new());
    let clock: Arc<dyn VaultClock> = Arc::new(SystemClock);
    let device_state = req.device_state_dir.as_deref().unwrap_or("");
    let mut vault = Vault::new(&vault_root_norm, device_state, Arc::clone(&fs), clock);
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
    let store = Rc::new(RefCell::new(LocalStore::new(Arc::clone(&fs), &store_path)));

    let lp = SyncEventLoop::new();
    let started = Instant::now();
    let monotonic: NowMs =
        Rc::new(move || i64::try_from(started.elapsed().as_millis()).unwrap_or(i64::MAX));

    let (base_url, username, password, raw_transport): (String, &str, &str, Rc<dyn HttpTransport>) =
        match cfg.provider {
            SyncProviderKind::Nextcloud | SyncProviderKind::Webdav => {
                let base_url = resolve_remote_url(cfg)?;
                let client = build_http_client()?;
                let handle = tauri::async_runtime::handle();
                let transport: Rc<dyn HttpTransport> =
                    Rc::new(ReqwestHttpTransport::new(client, handle));
                (
                    base_url,
                    cfg.username.as_str(),
                    cfg.password.as_str(),
                    transport,
                )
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
                (base_url, "", "", transport)
            }
            SyncProviderKind::Local => unreachable!("handled above"),
        };

    let (transport, recovery_key) = if cfg.e2e_enabled {
        let plain_dav = WebDavClient::new(
            &base_url,
            username,
            password,
            Some(Rc::clone(&raw_transport)),
            lp.post(),
            Rc::clone(&monotonic),
        );
        if cfg.provider == SyncProviderKind::Folder {
            plain_dav.set_list_concurrency(1);
        }
        let prepared = prepare_e2e_keys_blocking(&plain_dav, &lp, &cfg.e2e_passphrase)?;
        let encrypting: Rc<dyn HttpTransport> = Rc::new(EncryptingTransport::new(
            Some(raw_transport),
            &base_url,
            prepared.keys,
        ));
        (encrypting, prepared.recovery_key)
    } else {
        (raw_transport, None)
    };

    let dav = Rc::new(WebDavClient::new(
        &base_url,
        username,
        password,
        Some(transport),
        lp.post(),
        Rc::clone(&monotonic),
    ));
    if cfg.provider == SyncProviderKind::Folder {
        dav.set_list_concurrency(1);
    }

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
    let progress_emit = req.on_progress.clone();
    let last_emit = Rc::new(RefCell::new(Instant::now() - Duration::from_secs(1)));
    let on_progress: Option<brulion_sync::synctypes::ProgressCallback> =
        progress_emit.clone().map(|emit| {
            let last_emit = Rc::clone(&last_emit);
            Rc::new(move |p: &SyncProgress| {
                let now = Instant::now();
                let is_terminal = p.phase == ProgressPhase::Done || p.done >= p.total;
                if is_terminal
                    || now.duration_since(*last_emit.borrow()) >= Duration::from_millis(120)
                {
                    *last_emit.borrow_mut() = now;
                    emit(progress_to_dto(p, p.phase != ProgressPhase::Done));
                }
            }) as brulion_sync::synctypes::ProgressCallback
        });

    let options = SyncRunOptions {
        trigger: req.trigger,
        confirm_deletions: req.confirm_deletions,
        allow_empty_side: req.allow_empty_side,
        expected_deletions: req.expected_deletions,
        start_over: req.start_over,
        on_progress,
    };
    engine.sync(
        options,
        Some(Box::new(move |report| {
            *report_sink.borrow_mut() = Some(report.clone());
        })),
    );

    let completed = lp.run_until(|| {
        if SYNC_CANCEL_REQUESTED.load(Ordering::Acquire) {
            engine.cancel();
        }
        report_slot.borrow().is_some()
    });
    for ev in vault.borrow_mut().take_events() {
        if let VaultEvent::Changed { changes, .. } = ev {
            engine.on_vault_changed(&changes);
        }
    }
    store.borrow_mut().flush();

    if let Some(emit) = progress_emit {
        emit(SyncProgressDto {
            running: false,
            phase: "done".to_string(),
            done: 0,
            total: 0,
            path: String::new(),
            bytes_done: 0,
            changes: 0,
            errors: 0,
            elapsed_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(0),
        });
    }

    let Some(report) = report_slot.borrow_mut().take() else {
        return Err(if completed {
            "Sync did not produce a report".to_owned()
        } else {
            "Sync event loop did not complete".to_owned()
        });
    };

    record_sync_history(Arc::clone(&fs), sync_state_dir, &vault_id, &report);

    let result = summarize_sync_report(&report, provider_label, cfg.e2e_enabled, recovery_key);
    if result.needs_confirmation {
        set_pending_deletions_for_vault(&vault_root_norm, result.pending_deletions.clone());
    } else {
        set_pending_deletions_for_vault(&vault_root_norm, Vec::new());
    }
    Ok(result)
}

fn summarize_sync_report(
    report: &SyncReport,
    provider: String,
    encrypted: bool,
    recovery_key: Option<String>,
) -> SyncRunResultDto {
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
            encrypted,
            recovery_key,
            needs_confirmation: false,
            pending_deletions: Vec::new(),
        };
    }

    if report.needs_confirmation || report.deletions_changed {
        let pending_deletions: Vec<SyncDeletionItemDto> = report
            .pending_deletions
            .iter()
            .map(|c| SyncDeletionItemDto {
                path: c.path.clone(),
                direction: match c.action {
                    SyncAction::DeleteRemote | SyncAction::DeleteFolderRemote => {
                        "remote".to_string()
                    }
                    _ => "local".to_string(),
                },
            })
            .collect();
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
            message: if report.deletions_changed {
                format!(
                    "The list of files to delete has changed since it was approved; nothing was deleted. Check the {} deletion(s) again.",
                    pending_deletions.len()
                )
            } else {
                format!(
                    "Sync paused: {} deletions held back by safety guard",
                    pending_deletions.len()
                )
            },
            encrypted,
            recovery_key,
            needs_confirmation: report.needs_confirmation,
            pending_deletions,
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
            encrypted,
            recovery_key,
            needs_confirmation: false,
            pending_deletions: Vec::new(),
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
        encrypted,
        recovery_key,
        needs_confirmation: false,
        pending_deletions: Vec::new(),
    }
}

// ---------------------------------------------------------------------------
// Tauri commands
// ---------------------------------------------------------------------------

/// Returns the persisted sync configuration (with secrets redacted to boolean flags).
#[tauri::command]
pub async fn sync_get_config<R: Runtime>(app: AppHandle<R>) -> Result<SyncConfigDto, String> {
    crate::startup::wait_ready(&app).await?;
    let state = app
        .try_state::<Mutex<AppBackend>>()
        .ok_or_else(|| "Backend state is not initialized".to_owned())?;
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

/// Resolves the effective sync configuration for `sync_test_connection` without mutating
/// persisted state. Reuses the stored password only when `config` targets the same
/// `(provider, HTTP(S) origin)` as `existing` (via [`merge_sync_config`]), and omits any stored
/// password when the effective destination is non-remote, malformed, or non-HTTP(S).
pub fn resolve_sync_test_config(
    existing: &PersistedSyncConfig,
    config: Option<SaveSyncConfigArgs>,
) -> PersistedSyncConfig {
    match config {
        Some(args) => merge_sync_config(existing, args),
        None => {
            let mut effective = existing.clone();
            effective.normalize();
            if sync_password_destination(effective.provider, &effective.server_url).is_none() {
                effective.password.clear();
            }
            effective
        }
    }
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
        resolve_sync_test_config(&existing, config)
    };

    tauri::async_runtime::spawn_blocking(move || test_connection_blocking(&effective))
        .await
        .map_err(|e| format!("Sync test task failed: {e}"))
}

async fn execute_sync_pass<R: Runtime>(
    app: AppHandle<R>,
    req: SyncExecutionRequest,
) -> Result<SyncRunResultDto, String> {
    if SYNC_IN_FLIGHT
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return Err("Synchronization is already in progress".to_owned());
    }
    SYNC_CANCEL_REQUESTED.store(false, Ordering::Release);
    let _guard = SyncRunGuard;

    let (vault_root, cfg, state_dir, device_state_dir) = {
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
        let device_state_dir = backend.device_state_dir().map(str::to_owned);
        (vault, cfg, state_dir, device_state_dir)
    };

    let app_for_progress = app.clone();
    let on_progress: ProgressEmitFn = Arc::new(move |dto: SyncProgressDto| {
        let _ = app_for_progress.emit(SYNC_PROGRESS_EVENT, dto);
    });

    let vault_for_sync = vault_root.clone();
    let mut result = tauri::async_runtime::spawn_blocking(move || {
        let device_state_dir = req.device_state_dir.or(device_state_dir);
        run_sync_blocking_with_options(
            &vault_for_sync,
            &cfg,
            state_dir.as_deref(),
            SyncExecutionRequest {
                device_state_dir,
                on_progress: Some(on_progress),
                ..req
            },
        )
    })
    .await
    .map_err(|e| format!("Sync worker task failed: {e}"))??;

    LAST_SYNC_EPOCH_SECS.store(epoch_secs_now(), Ordering::Release);

    let app_for_refresh = app.clone();
    let result_snapshot = result.clone();
    let (events, total_conflicts, effective_state) =
        tauri::async_runtime::spawn_blocking(move || {
            let state = app_for_refresh.state::<Mutex<AppBackend>>();
            let mut backend = state.lock().unwrap_or_else(|e| e.into_inner());
            backend.on_external_change(&vault_root, Origin::Sync);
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

/// Executes a real bidirectional sync pass against the active vault, refreshes `AppBackend`
/// afterwards, and emits `vault.changed`, `sync.status`, and `brulion:sync-progress` events.
#[tauri::command]
pub async fn sync_run_now<R: Runtime>(app: AppHandle<R>) -> Result<SyncRunResultDto, String> {
    execute_sync_pass(app, SyncExecutionRequest::manual()).await
}

/// Requests cooperative cancellation of the currently running sync pass.
#[tauri::command]
pub async fn sync_cancel() -> Result<bool, String> {
    if SYNC_IN_FLIGHT.load(Ordering::Acquire) {
        SYNC_CANCEL_REQUESTED.store(true, Ordering::Release);
        return Ok(true);
    }
    Ok(false)
}

/// Returns files currently held back by the mass-deletion safety guard for the active vault.
#[tauri::command]
pub async fn sync_get_pending_deletions<R: Runtime>(
    app: AppHandle<R>,
) -> Result<Vec<SyncDeletionItemDto>, String> {
    let vault = {
        let state = app.state::<Mutex<AppBackend>>();
        let backend = state.lock().unwrap_or_else(|e| e.into_inner());
        backend.active_vault_path().map(str::to_owned)
    };
    Ok(vault
        .as_deref()
        .map(get_pending_deletions_for_vault)
        .unwrap_or_default())
}

/// Resolves a paused mass-deletion guard (`"allow"` applies deletions; `"keep"` preserves files
/// and re-uploads via start-over reconciliation; `"cancel"` drops the held-back list and runs no
/// sync pass).
#[tauri::command]
pub async fn sync_resolve_deletion_guard<R: Runtime>(
    app: AppHandle<R>,
    decision: String,
    expected: Option<Vec<SyncDeletionItemDto>>,
) -> Result<SyncRunResultDto, String> {
    let vault_root = {
        let state = app.state::<Mutex<AppBackend>>();
        let backend = state.lock().unwrap_or_else(|e| e.into_inner());
        backend.active_vault_path().map(str::to_owned)
    }
    .ok_or_else(|| "No vault is currently open".to_owned())?;
    if is_cancel_decision(&decision) {
        let provider = {
            let state = app.state::<Mutex<AppBackend>>();
            let backend = state.lock().unwrap_or_else(|e| e.into_inner());
            backend.sync_config().provider.display_name().to_owned()
        };
        return Ok(resolve_deletion_guard_cancel(&vault_root, &provider));
    }
    let req = deletion_guard_request(&vault_root, &decision, expected)?;
    execute_sync_pass(app, req).await
}

/// Whether a deletion-guard `decision` is "Cancel" (pause: change nothing, run no sync).
fn is_cancel_decision(decision: &str) -> bool {
    decision.trim().eq_ignore_ascii_case("cancel")
}

/// Resolves "Cancel" in the deletion guard: nothing is deleted or synced; the held-back list for
/// `vault_root` is dropped, so the scheduled sync may run (and trip the guard again) later.
fn resolve_deletion_guard_cancel(vault_root: &str, provider: &str) -> SyncRunResultDto {
    set_pending_deletions_for_vault(vault_root, Vec::new());
    SyncRunResultDto {
        ok: true,
        state: SyncStateKind::Local,
        provider: provider.to_owned(),
        last_synced_at: current_clock_label(),
        uploaded: 0,
        downloaded: 0,
        deleted: 0,
        merged: 0,
        conflicts: 0,
        message: "Sync cancelled; no files were changed".to_owned(),
        encrypted: false,
        recovery_key: None,
        needs_confirmation: false,
        pending_deletions: Vec::new(),
    }
}

/// Builds the sync request a deletion-guard `decision` runs.
///
/// `"allow"` confirms exactly the deletions the user approved: `expected` (the list the guard
/// showed), or the list held back for `vault_root` when the caller sent none. The run applies them
/// only when its fresh plan has the same deletions; the empty-side guard stays on.
fn deletion_guard_request(
    vault_root: &str,
    decision: &str,
    expected: Option<Vec<SyncDeletionItemDto>>,
) -> Result<SyncExecutionRequest, String> {
    match decision.trim().to_ascii_lowercase().as_str() {
        "allow" | "allow-deletion" => {
            let approved = expected.unwrap_or_else(|| get_pending_deletions_for_vault(vault_root));
            if approved.is_empty() {
                return Err(
                    "No deletions are waiting for confirmation; sync again to review them"
                        .to_owned(),
                );
            }
            let expected = approved
                .into_iter()
                .map(|item| {
                    let action = match item.direction.as_str() {
                        "remote" => SyncAction::DeleteRemote,
                        "local" => SyncAction::DeleteLocal,
                        other => {
                            return Err(format!(
                                "Invalid deletion direction '{other}' for '{}'",
                                item.path
                            ));
                        }
                    };
                    Ok(SyncChange {
                        path: item.path,
                        action,
                    })
                })
                .collect::<Result<Vec<_>, String>>()?;
            Ok(SyncExecutionRequest {
                confirm_deletions: true,
                expected_deletions: Some(expected),
                ..SyncExecutionRequest::manual()
            })
        }
        "keep" | "keep-reupload" => Ok(SyncExecutionRequest {
            start_over: true,
            ..SyncExecutionRequest::manual()
        }),
        other => Err(format!(
            "Invalid deletion guard decision '{other}'; expected 'allow', 'keep' or 'cancel'"
        )),
    }
}

/// Returns recorded sync run history for the active vault (newest first), optionally capped to
/// `limit` entries.
#[tauri::command]
pub async fn sync_get_history<R: Runtime>(
    app: AppHandle<R>,
    limit: Option<usize>,
) -> Result<Vec<SyncHistoryRunDto>, String> {
    let (vault_root, state_dir) = {
        let state = app.state::<Mutex<AppBackend>>();
        let backend = state.lock().unwrap_or_else(|e| e.into_inner());
        let Some(vault) = backend.active_vault_path().map(str::to_owned) else {
            return Ok(Vec::new());
        };
        let state_dir = backend.state_dir().or_else(|| {
            app.path()
                .app_data_dir()
                .or_else(|_| app.path().app_config_dir())
                .ok()
        });
        (vault, state_dir)
    };
    tauri::async_runtime::spawn_blocking(move || {
        load_sync_history_blocking_with_limit(&vault_root, state_dir.as_deref(), limit)
    })
    .await
    .map_err(|e| format!("Sync history task failed: {e}"))?
}

/// Clears recorded sync run history for the active vault.
#[tauri::command]
pub async fn sync_clear_history<R: Runtime>(app: AppHandle<R>) -> Result<bool, String> {
    let (vault_root, state_dir) = {
        let state = app.state::<Mutex<AppBackend>>();
        let backend = state.lock().unwrap_or_else(|e| e.into_inner());
        let Some(vault) = backend.active_vault_path().map(str::to_owned) else {
            return Ok(false);
        };
        let state_dir = backend.state_dir().or_else(|| {
            app.path()
                .app_data_dir()
                .or_else(|_| app.path().app_config_dir())
                .ok()
        });
        (vault, state_dir)
    };
    tauri::async_runtime::spawn_blocking(move || {
        clear_sync_history_blocking(&vault_root, state_dir.as_deref())
    })
    .await
    .map_err(|e| format!("Sync clear history task failed: {e}"))?
}

/// Reports the active OS credential storage backend (OS keychain vs `0600` local fallback).
#[tauri::command]
pub async fn sync_keychain_status() -> Result<crate::keychain::KeychainStatusDto, String> {
    Ok(crate::keychain::status())
}

/// Background periodic sync ticker invoked by the desktop scheduler task in `lib.rs`.
pub async fn run_scheduled_sync_if_due<R: Runtime>(app: AppHandle<R>) {
    if SYNC_IN_FLIGHT.load(Ordering::Acquire) {
        return;
    }
    let (active_vault, interval_mins) = {
        let state = app.state::<Mutex<AppBackend>>();
        let backend = state.lock().unwrap_or_else(|e| e.into_inner());
        let cfg = backend.sync_config();
        let active_vault = backend.active_vault_path().map(str::to_owned);
        let interval = if cfg.provider == SyncProviderKind::Local || active_vault.is_none() {
            0
        } else {
            cfg.sync_interval_minutes
        };
        (active_vault, interval)
    };
    let Some(vault_root) = active_vault else {
        return;
    };
    if interval_mins == 0 {
        return;
    }
    if !get_pending_deletions_for_vault(&vault_root).is_empty() {
        return;
    }
    let interval_secs = u64::from(interval_mins) * 60;
    let now = epoch_secs_now();
    let last = LAST_SYNC_EPOCH_SECS.load(Ordering::Acquire);
    if last > 0 && now.saturating_sub(last) < interval_secs {
        return;
    }
    if let Err(err) = execute_sync_pass(
        app,
        SyncExecutionRequest {
            trigger: SyncTrigger::Timer,
            ..SyncExecutionRequest::default()
        },
    )
    .await
    {
        log::debug!("scheduled background sync skipped/failed: {err}");
    }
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
            e2e_enabled: true,
            e2e_passphrase: "correct-horse-battery-staple".to_owned(),
            sync_interval_minutes: 0,
        };

        let dto = SyncConfigDto::from(&initial);
        assert!(dto.has_password);
        assert!(dto.e2e_enabled);
        assert!(dto.has_e2e_passphrase);
        let json = serde_json::to_string(&dto).unwrap();
        assert!(json.contains("\"hasPassword\":true"));
        assert!(json.contains("\"e2eEnabled\":true"));
        assert!(json.contains("\"hasE2ePassphrase\":true"));
        assert!(!json.contains("super-secret-app-password"));
        assert!(!json.contains("correct-horse-battery-staple"));
        assert!(!json.contains("\"password\""));
        assert!(!json.contains("\"e2ePassphrase\""));

        // Editing path/folder on the same origin with `password: None` and `e2e_passphrase: None`
        // preserves both secrets.
        let updated = merge_sync_config(
            &initial,
            SaveSyncConfigArgs {
                provider: SyncProviderKind::Nextcloud,
                server_url: "https://cloud.example.com/nextcloud".to_owned(),
                remote_folder: "Notes/Brulion".to_owned(),
                username: "jan".to_owned(),
                password: None,
                clear_password: false,
                local_folder: String::new(),
                e2e_enabled: true,
                e2e_passphrase: None,
                clear_e2e_passphrase: false,
                sync_interval_minutes: None,
            },
        );
        assert_eq!(updated.server_url, "https://cloud.example.com/nextcloud");
        assert_eq!(updated.remote_folder, "Notes/Brulion");
        assert_eq!(updated.password, "super-secret-app-password");
        assert!(updated.e2e_enabled);
        assert_eq!(updated.e2e_passphrase, "correct-horse-battery-staple");
        assert!(SyncConfigDto::from(&updated).has_password);
        assert!(SyncConfigDto::from(&updated).has_e2e_passphrase);

        // Moving to a different server origin without a new password drops `password` while
        // preserving vault-local `e2e_passphrase`.
        let moved = merge_sync_config(
            &updated,
            SaveSyncConfigArgs {
                provider: SyncProviderKind::Nextcloud,
                server_url: "https://next.example.com".to_owned(),
                remote_folder: "Notes/Brulion".to_owned(),
                username: "jan".to_owned(),
                password: None,
                clear_password: false,
                local_folder: String::new(),
                e2e_enabled: true,
                e2e_passphrase: None,
                clear_e2e_passphrase: false,
                sync_interval_minutes: None,
            },
        );
        assert_eq!(moved.server_url, "https://next.example.com");
        assert!(moved.password.is_empty());
        assert_eq!(moved.e2e_passphrase, "correct-horse-battery-staple");

        // Blank secret strings on the same origin without explicit clear flags also preserve
        // existing secrets.
        let updated_blank = merge_sync_config(
            &updated,
            SaveSyncConfigArgs {
                provider: SyncProviderKind::Nextcloud,
                server_url: "https://cloud.example.com/nextcloud".to_owned(),
                remote_folder: "Notes/Brulion".to_owned(),
                username: "jan".to_owned(),
                password: Some(String::new()),
                clear_password: false,
                local_folder: String::new(),
                e2e_enabled: true,
                e2e_passphrase: Some(String::new()),
                clear_e2e_passphrase: false,
                sync_interval_minutes: None,
            },
        );
        assert_eq!(updated_blank.password, "super-secret-app-password");
        assert_eq!(updated_blank.e2e_passphrase, "correct-horse-battery-staple");

        // Providing new secrets replaces them.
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
                e2e_enabled: true,
                e2e_passphrase: Some("rotated-e2e-passphrase-value".to_owned()),
                clear_e2e_passphrase: false,
                sync_interval_minutes: Some(15),
            },
        );
        assert_eq!(replaced.password, "rotated-password");
        assert_eq!(replaced.e2e_passphrase, "rotated-e2e-passphrase-value");

        // Explicit clear flags remove the secrets.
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
                e2e_enabled: false,
                e2e_passphrase: Some("ignored-when-clearing".to_owned()),
                clear_e2e_passphrase: true,
                sync_interval_minutes: Some(0),
            },
        );
        assert!(cleared.password.is_empty());
        assert!(!cleared.e2e_enabled);
        assert!(cleared.e2e_passphrase.is_empty());
        assert!(!SyncConfigDto::from(&cleared).has_password);
        assert!(!SyncConfigDto::from(&cleared).has_e2e_passphrase);

        // Legacy `SaveSyncConfigArgs` payloads omitting E2E fields deserialize cleanly.
        let legacy_args: SaveSyncConfigArgs = serde_json::from_value(serde_json::json!({
            "provider": "webdav",
            "serverUrl": "https://dav.example.com/files",
            "remoteFolder": "Brulion",
            "username": "jan",
            "localFolder": ""
        }))
        .unwrap();
        assert!(!legacy_args.e2e_enabled);
        assert!(legacy_args.e2e_passphrase.is_none());
        assert!(!legacy_args.clear_e2e_passphrase);
    }

    #[test]
    fn validate_sync_config_requires_valid_e2e_passphrase_when_enabled() {
        let mut cfg = PersistedSyncConfig {
            provider: SyncProviderKind::Nextcloud,
            server_url: "https://cloud.example.com".to_owned(),
            remote_folder: "Brulion".to_owned(),
            username: "jan".to_owned(),
            e2e_enabled: true,
            e2e_passphrase: String::new(),
            ..PersistedSyncConfig::default()
        };
        assert!(validate_sync_config(&cfg).is_err());

        cfg.e2e_passphrase = "too-short".to_owned();
        assert!(validate_sync_config(&cfg).is_err());

        cfg.e2e_passphrase = "correct-horse-battery-staple".to_owned();
        assert!(validate_sync_config(&cfg).is_ok());

        // Local mode ignores E2E passphrase validation.
        let local_cfg = PersistedSyncConfig {
            provider: SyncProviderKind::Local,
            e2e_enabled: true,
            e2e_passphrase: String::new(),
            ..PersistedSyncConfig::default()
        };
        assert!(validate_sync_config(&local_cfg).is_ok());
    }

    #[test]
    fn resolve_remote_url_validates_nextcloud_and_webdav_and_rejects_unsafe_schemes() {
        let nc = PersistedSyncConfig {
            provider: SyncProviderKind::Nextcloud,
            server_url: "cloud.example.com/".to_owned(),
            remote_folder: "Notatki/Brulion".to_owned(),
            username: "jan".to_owned(),
            ..PersistedSyncConfig::default()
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
            ..PersistedSyncConfig::default()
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
        assert!(!run1.encrypted);
        assert!(run1.recovery_key.is_none());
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

    #[test]
    fn folder_sync_e2e_encrypted_round_trip_and_wrong_passphrase_rejection() {
        let tmp = tempfile::tempdir().unwrap();
        let vault_a = tmp.path().join("vault_a");
        let vault_b = tmp.path().join("vault_b");
        let remote_dir = tmp.path().join("remote");
        let state_a = tmp.path().join("state_a");
        let state_b = tmp.path().join("state_b");
        fs::create_dir_all(&vault_a).unwrap();
        fs::create_dir_all(&vault_b).unwrap();
        fs::create_dir_all(&remote_dir).unwrap();

        let plaintext = "Tajna notatka ąćęłńóśźż\n";
        fs::write(vault_a.join("Secret.md"), plaintext).unwrap();

        let cfg_right = PersistedSyncConfig {
            provider: SyncProviderKind::Folder,
            local_folder: remote_dir.to_string_lossy().into_owned(),
            e2e_enabled: true,
            e2e_passphrase: "correct-horse-battery-staple".to_owned(),
            ..PersistedSyncConfig::default()
        };

        // Connection test before first sync succeeds without creating `.brulion/encryption.json`.
        let pre_probe = test_connection_blocking(&cfg_right);
        assert!(
            pre_probe.ok,
            "pre-init connection test failed: {}",
            pre_probe.message
        );
        assert!(!remote_dir.join(".brulion").join("encryption.json").exists());

        // Missing passphrase is rejected cleanly.
        let cfg_missing = PersistedSyncConfig {
            e2e_passphrase: String::new(),
            ..cfg_right.clone()
        };
        let vault_a_str = vault_a.to_string_lossy().into_owned();
        assert!(run_sync_blocking(&vault_a_str, &cfg_missing, Some(state_a.as_path())).is_err());

        // Pass 1 on vault_a initializes `.brulion/encryption.json` and uploads encrypted Secret.md.
        let run1 = run_sync_blocking(&vault_a_str, &cfg_right, Some(state_a.as_path())).unwrap();
        assert!(run1.ok, "encrypted run1 failed: {}", run1.message);
        assert!(run1.encrypted);
        assert_eq!(run1.state, SyncStateKind::Synced);
        assert!(run1.uploaded >= 1, "expected Secret.md uploaded");

        let recovery_key = run1
            .recovery_key
            .expect("first encrypted sync must generate a recovery key");
        assert!(!recovery_key.is_empty());
        assert!(parse_recovery_key(&recovery_key).is_some());

        // Verify `.brulion/encryption.json` exists and NO plaintext names or bytes exist on remote.
        let key_file_path = remote_dir.join(".brulion").join("encryption.json");
        assert!(key_file_path.is_file());
        let key_file_text = fs::read_to_string(&key_file_path).unwrap();
        assert!(!key_file_text.contains("correct-horse-battery-staple"));

        let key_file_rel = Path::new(".brulion").join("encryption.json");
        let mut encrypted_files = 0usize;
        for entry in walkdir::WalkDir::new(&remote_dir) {
            let entry = entry.unwrap();
            let rel = entry.path().strip_prefix(&remote_dir).unwrap();
            if rel.as_os_str().is_empty() {
                continue;
            }
            let name = entry.file_name().to_string_lossy();
            assert!(
                !name.contains("Secret"),
                "plaintext filename leaked on remote: {}",
                rel.display()
            );
            if entry.file_type().is_file() {
                let bytes = fs::read(entry.path()).unwrap();
                assert!(
                    !bytes
                        .windows(b"Tajna notatka".len())
                        .any(|w| w == b"Tajna notatka".as_slice()),
                    "plaintext note text leaked in {}",
                    rel.display()
                );
                assert!(
                    !bytes
                        .windows("ąćęłńóśźż".len())
                        .any(|w| w == "ąćęłńóśźż".as_bytes()),
                    "plaintext UTF-8 text leaked in {}",
                    rel.display()
                );
                if rel != key_file_rel.as_path() {
                    encrypted_files += 1;
                }
            }
        }
        assert!(
            encrypted_files >= 1,
            "expected at least one encrypted file in remote folder"
        );

        // Connection test after initialization verifies right passphrase, recovery key, and rejects wrong one.
        let cfg_wrong = PersistedSyncConfig {
            e2e_passphrase: "wrong-horse-battery-staple".to_owned(),
            ..cfg_right.clone()
        };
        assert!(!test_connection_blocking(&cfg_wrong).ok);
        assert!(test_connection_blocking(&cfg_right).ok);
        let cfg_recovery = PersistedSyncConfig {
            e2e_passphrase: recovery_key,
            ..cfg_right.clone()
        };
        assert!(test_connection_blocking(&cfg_recovery).ok);

        // Pass 2 on vault_b with wrong passphrase fails cleanly without writing Secret.md.
        let vault_b_str = vault_b.to_string_lossy().into_owned();
        let wrong_err =
            run_sync_blocking(&vault_b_str, &cfg_wrong, Some(state_b.as_path())).unwrap_err();
        assert!(
            wrong_err.to_lowercase().contains("passphrase"),
            "expected clear wrong-passphrase error, got: {wrong_err}"
        );
        assert!(!vault_b.join("Secret.md").exists());

        // Pass 3 on vault_b with right passphrase downloads and decrypts Secret.md byte-for-byte.
        let run2 = run_sync_blocking(&vault_b_str, &cfg_right, Some(state_b.as_path())).unwrap();
        assert!(run2.ok, "encrypted run2 failed: {}", run2.message);
        assert!(run2.encrypted);
        assert!(run2.recovery_key.is_none());
        assert_eq!(run2.state, SyncStateKind::Synced);
        assert!(run2.downloaded >= 1, "expected Secret.md downloaded");
        assert_eq!(
            fs::read_to_string(vault_b.join("Secret.md")).unwrap(),
            plaintext
        );
    }

    #[test]
    fn pending_deletions_are_isolated_per_normalized_vault() {
        let vault_a = "/tmp/brulion-sync-test-vault-a";
        let vault_b = "/tmp/brulion-sync-test-vault-b";
        let item_a = SyncDeletionItemDto {
            path: "Notes/Alpha.md".to_owned(),
            direction: "local".to_owned(),
        };
        let item_b = SyncDeletionItemDto {
            path: "Notes/Beta.md".to_owned(),
            direction: "remote".to_owned(),
        };

        set_pending_deletions_for_vault(vault_a, vec![item_a.clone()]);
        set_pending_deletions_for_vault(vault_b, vec![item_b.clone()]);

        // Trailing slashes normalize to the same vault slot without leaking across vaults.
        assert_eq!(
            get_pending_deletions_for_vault("/tmp/brulion-sync-test-vault-a/"),
            vec![item_a]
        );
        assert_eq!(
            get_pending_deletions_for_vault(vault_b),
            vec![item_b.clone()]
        );

        // Clearing vault A leaves vault B untouched.
        set_pending_deletions_for_vault(vault_a, Vec::new());
        assert!(get_pending_deletions_for_vault(vault_a).is_empty());
        assert_eq!(get_pending_deletions_for_vault(vault_b), vec![item_b]);

        set_pending_deletions_for_vault(vault_b, Vec::new());
        assert!(get_pending_deletions_for_vault(vault_b).is_empty());
    }

    #[test]
    fn sync_run_guard_drop_records_attempt_timestamp() {
        LAST_SYNC_EPOCH_SECS.store(0, Ordering::Release);
        {
            let _guard = SyncRunGuard;
        }
        assert!(
            LAST_SYNC_EPOCH_SECS.load(Ordering::Acquire) > 0,
            "dropping SyncRunGuard must record LAST_SYNC_EPOCH_SECS even on error paths"
        );
    }

    #[test]
    fn load_sync_history_blocking_with_limit_truncates_results() {
        let tmp = tempfile::tempdir().unwrap();
        let vault_dir = tmp.path().join("vault");
        let remote_dir = tmp.path().join("remote");
        let state_dir = tmp.path().join("state");
        fs::create_dir_all(&vault_dir).unwrap();
        fs::create_dir_all(&remote_dir).unwrap();
        fs::create_dir_all(&state_dir).unwrap();

        let cfg = PersistedSyncConfig {
            provider: SyncProviderKind::Folder,
            server_url: String::new(),
            remote_folder: String::new(),
            username: String::new(),
            password: String::new(),
            local_folder: remote_dir.to_string_lossy().into_owned(),
            e2e_enabled: false,
            e2e_passphrase: String::new(),
            sync_interval_minutes: 0,
        };
        let vault_str = vault_dir.to_string_lossy().into_owned();

        fs::write(vault_dir.join("One.md"), "# One\n").unwrap();
        let run1 = run_sync_blocking(&vault_str, &cfg, Some(state_dir.as_path())).unwrap();
        assert!(run1.ok);

        fs::write(vault_dir.join("Two.md"), "# Two\n").unwrap();
        let run2 = run_sync_blocking(&vault_str, &cfg, Some(state_dir.as_path())).unwrap();
        assert!(run2.ok);

        let all =
            load_sync_history_blocking_with_limit(&vault_str, Some(state_dir.as_path()), None)
                .unwrap();
        assert!(
            all.len() >= 2,
            "expected at least 2 runs, got {}",
            all.len()
        );

        let capped =
            load_sync_history_blocking_with_limit(&vault_str, Some(state_dir.as_path()), Some(1))
                .unwrap();
        assert_eq!(capped.len(), 1);
        assert_eq!(capped[0].run_number, all[0].run_number);

        let zero =
            load_sync_history_blocking_with_limit(&vault_str, Some(state_dir.as_path()), Some(0))
                .unwrap();
        assert!(zero.is_empty());
    }

    // ---- Deletion guard "allow" -------------------------------------------------------------

    const GUARD_ARCHIVED: usize = 12;
    const GUARD_KEPT: usize = 28;

    fn archived_note(n: usize) -> String {
        format!("Archiwum/Zażółć-ąćęłńóśźż-{n}.md")
    }

    fn kept_note(n: usize) -> String {
        format!("Notatka-{n}.md")
    }

    struct GuardFixture {
        _tmp: tempfile::TempDir,
        vault: PathBuf,
        remote: PathBuf,
        state: PathBuf,
        cfg: PersistedSyncConfig,
    }

    impl GuardFixture {
        fn vault_str(&self) -> String {
            self.vault.to_string_lossy().into_owned()
        }

        fn sync(&self, req: SyncExecutionRequest) -> Result<SyncRunResultDto, String> {
            run_sync_blocking_with_options(&self.vault_str(), &self.cfg, Some(&self.state), req)
        }

        fn allow(
            &self,
            expected: Option<Vec<SyncDeletionItemDto>>,
        ) -> Result<SyncRunResultDto, String> {
            let req = deletion_guard_request(&self.vault_str(), "allow", expected)?;
            self.sync(req)
        }

        fn count(dir: &Path, names: impl Iterator<Item = String>) -> usize {
            names.filter(|n| dir.join(n).is_file()).count()
        }

        fn local_archived(&self) -> usize {
            Self::count(&self.vault, (0..GUARD_ARCHIVED).map(archived_note))
        }

        fn local_kept(&self) -> usize {
            Self::count(&self.vault, (0..GUARD_KEPT).map(kept_note))
        }

        fn remote_archived(&self) -> usize {
            Self::count(&self.remote, (0..GUARD_ARCHIVED).map(archived_note))
        }

        fn remote_kept(&self) -> usize {
            Self::count(&self.remote, (0..GUARD_KEPT).map(kept_note))
        }
    }

    /// Syncs 40 notes (12 under `Archiwum/`), deletes the 12 on `deleted_on_remote`'s side and
    /// trips the mass-deletion guard; returns the list the user is shown.
    fn tripped_guard(deleted_on_remote: bool) -> (GuardFixture, Vec<SyncDeletionItemDto>) {
        let tmp = tempfile::tempdir().unwrap();
        let vault = tmp.path().join("vault");
        let remote = tmp.path().join("remote");
        let state = tmp.path().join("state");
        fs::create_dir_all(vault.join("Archiwum")).unwrap();
        fs::create_dir_all(&remote).unwrap();
        for n in 0..GUARD_ARCHIVED {
            fs::write(vault.join(archived_note(n)), format!("# Archiwum {n} ąę\n")).unwrap();
        }
        for n in 0..GUARD_KEPT {
            fs::write(vault.join(kept_note(n)), format!("# Notatka {n} żółw\n")).unwrap();
        }
        let cfg = PersistedSyncConfig {
            provider: SyncProviderKind::Folder,
            local_folder: remote.to_string_lossy().into_owned(),
            ..PersistedSyncConfig::default()
        };
        let fx = GuardFixture {
            _tmp: tmp,
            vault,
            remote,
            state,
            cfg,
        };
        let first = fx.sync(SyncExecutionRequest::manual()).unwrap();
        assert!(first.ok, "first sync failed: {}", first.message);
        assert_eq!(fx.remote_archived(), GUARD_ARCHIVED);
        assert_eq!(fx.remote_kept(), GUARD_KEPT);

        let side = if deleted_on_remote {
            &fx.remote
        } else {
            &fx.vault
        };
        for n in 0..GUARD_ARCHIVED {
            fs::remove_file(side.join(archived_note(n))).unwrap();
        }
        let paused = fx.sync(SyncExecutionRequest::manual()).unwrap();
        assert!(paused.needs_confirmation, "guard did not trip: {paused:?}");
        assert_eq!(paused.deleted, 0);
        let direction = if deleted_on_remote { "local" } else { "remote" };
        let mut expected: Vec<SyncDeletionItemDto> = (0..GUARD_ARCHIVED)
            .map(|n| SyncDeletionItemDto {
                path: archived_note(n),
                direction: direction.to_owned(),
            })
            .collect();
        expected.sort_by(|a, b| a.path.cmp(&b.path));
        let mut shown = paused.pending_deletions.clone();
        shown.sort_by(|a, b| a.path.cmp(&b.path));
        assert_eq!(shown, expected);
        (fx, paused.pending_deletions)
    }

    fn assert_refused(result: Result<SyncRunResultDto, String>) {
        if let Ok(r) = result {
            assert!(!r.ok, "allow must be refused, got {r:?}");
            assert_eq!(r.deleted, 0, "nothing may be deleted: {r:?}");
        }
    }

    #[test]
    fn deletion_guard_allow_refuses_when_remote_was_emptied_meanwhile() {
        let (fx, approved) = tripped_guard(true);
        // The remote base folder is renamed away and recreated empty before "Allow".
        fs::rename(&fx.remote, fx.remote.with_extension("renamed")).unwrap();
        fs::create_dir_all(&fx.remote).unwrap();

        assert_refused(fx.allow(Some(approved)));
        assert_eq!(fx.local_kept(), GUARD_KEPT, "local notes were deleted");
        assert_eq!(fx.local_archived(), GUARD_ARCHIVED);
    }

    #[test]
    fn deletion_guard_allow_refuses_when_local_was_emptied_meanwhile() {
        let (fx, approved) = tripped_guard(false);
        for n in 0..GUARD_KEPT {
            fs::remove_file(fx.vault.join(kept_note(n))).unwrap();
        }

        assert_refused(fx.allow(Some(approved)));
        assert_eq!(fx.remote_kept(), GUARD_KEPT, "remote notes were wiped");
        assert_eq!(fx.remote_archived(), GUARD_ARCHIVED);
    }

    #[test]
    fn deletion_guard_allow_refuses_a_changed_deletion_list() {
        let (fx, approved) = tripped_guard(true);
        // One more note goes on the server: its local deletion was never approved.
        fs::remove_file(fx.remote.join(kept_note(0))).unwrap();

        let result = fx.allow(Some(approved)).unwrap();
        assert!(!result.ok);
        assert_eq!(result.deleted, 0);
        assert!(
            result.message.contains("changed"),
            "unclear message: {}",
            result.message
        );
        assert!(result.needs_confirmation);
        assert_eq!(result.pending_deletions.len(), GUARD_ARCHIVED + 1);
        assert_eq!(fx.local_kept(), GUARD_KEPT);
        assert_eq!(fx.local_archived(), GUARD_ARCHIVED);
        // The fresh list is what a later "Allow" is checked against.
        assert_eq!(
            get_pending_deletions_for_vault(&fx.vault_str()).len(),
            GUARD_ARCHIVED + 1
        );
    }

    #[test]
    fn deletion_guard_cancel_clears_pending_deletions_and_runs_no_sync() {
        let vault = "/tmp/brulion-guard-cancel-test-vault";
        let polish = SyncDeletionItemDto {
            path: "Notatki/Żółw — łąka.md".to_owned(),
            direction: "local".to_owned(),
        };
        set_pending_deletions_for_vault(vault, vec![polish]);
        assert_eq!(get_pending_deletions_for_vault(vault).len(), 1);

        let result = resolve_deletion_guard_cancel(vault, "Folder");

        assert!(is_cancel_decision(" Cancel "));
        assert!(!is_cancel_decision("allow"));
        assert!(get_pending_deletions_for_vault(vault).is_empty());
        assert!(result.ok, "cancel is not a failure: {result:?}");
        assert_eq!(result.provider, "Folder");
        assert_eq!(
            (
                result.uploaded,
                result.downloaded,
                result.deleted,
                result.merged
            ),
            (0, 0, 0, 0)
        );
        assert!(!result.needs_confirmation);
        assert!(result.pending_deletions.is_empty());
    }

    #[test]
    fn deletion_guard_cancel_deletes_no_files() {
        let (fx, _) = tripped_guard(true);
        assert!(!get_pending_deletions_for_vault(&fx.vault_str()).is_empty());

        let result = resolve_deletion_guard_cancel(&fx.vault_str(), "Folder");

        assert_eq!(result.deleted, 0);
        assert!(get_pending_deletions_for_vault(&fx.vault_str()).is_empty());
        assert_eq!(fx.local_kept(), GUARD_KEPT);
        assert_eq!(fx.remote_kept(), GUARD_KEPT);
        assert_eq!(fx.remote_archived(), 0);
    }

    #[test]
    fn deletion_guard_allow_deletes_exactly_the_approved_list() {
        let (fx, approved) = tripped_guard(true);

        let result = fx.allow(Some(approved)).unwrap();
        assert!(result.ok, "allow failed: {}", result.message);
        assert_eq!(result.deleted, GUARD_ARCHIVED as u32);
        assert_eq!(fx.local_archived(), 0);
        assert_eq!(fx.local_kept(), GUARD_KEPT);
        assert_eq!(fx.remote_kept(), GUARD_KEPT);
        assert!(get_pending_deletions_for_vault(&fx.vault_str()).is_empty());
    }

    #[test]
    fn deletion_guard_allow_without_a_list_checks_the_held_back_one() {
        let (fx, _) = tripped_guard(false);

        let result = fx.allow(None).unwrap();
        assert!(result.ok, "allow failed: {}", result.message);
        assert_eq!(fx.remote_archived(), 0);
        assert_eq!(fx.remote_kept(), GUARD_KEPT);
        assert_eq!(fx.local_kept(), GUARD_KEPT);

        // Nothing held back any more: a second "Allow" has nothing to approve.
        assert!(fx.allow(None).is_err());
    }

    #[test]
    fn sync_merge_and_test_bind_password_to_provider_and_origin() {
        for (provider, other_remote_provider) in [
            (SyncProviderKind::Nextcloud, SyncProviderKind::Webdav),
            (SyncProviderKind::Webdav, SyncProviderKind::Nextcloud),
        ] {
            let existing = PersistedSyncConfig {
                provider,
                server_url: "https://chmura.łąka.example/dav/".to_owned(),
                remote_folder: "Brulion".to_owned(),
                username: "jan".to_owned(),
                password: "hasło-tajne-żółć".to_owned(),
                local_folder: String::new(),
                e2e_enabled: true,
                e2e_passphrase: "lokalne-hasło-szyfrowania-żółć".to_owned(),
                sync_interval_minutes: 15,
            };

            // Same (provider, HTTP(S) origin) edits keep both `password` and `e2e_passphrase`.
            for same_url in [
                "https://chmura.łąka.example/dav/",
                "https://CHMURA.łąka.example:443/inna/ścieżka/",
                "https://chmura.łąka.example",
            ] {
                for input_pwd in [None, Some(String::new())] {
                    let args = SaveSyncConfigArgs {
                        provider,
                        server_url: same_url.to_owned(),
                        remote_folder: "Notatki żółć".to_owned(),
                        username: "użytkownik_ąćę".to_owned(),
                        password: input_pwd,
                        clear_password: false,
                        local_folder: String::new(),
                        e2e_enabled: false,
                        e2e_passphrase: None,
                        clear_e2e_passphrase: false,
                        sync_interval_minutes: Some(30),
                    };
                    let merged = merge_sync_config(&existing, args.clone());
                    assert_eq!(
                        merged.password, "hasło-tajne-żółć",
                        "merge must keep password for {provider:?} same origin {same_url:?}"
                    );
                    assert_eq!(merged.remote_folder, "Notatki żółć");
                    assert_eq!(merged.username, "użytkownik_ąćę");
                    assert_eq!(merged.sync_interval_minutes, 30);
                    assert_eq!(merged.e2e_passphrase, "lokalne-hasło-szyfrowania-żółć");

                    let tested = resolve_sync_test_config(&existing, Some(args));
                    assert_eq!(
                        tested.password, "hasło-tajne-żółć",
                        "test must keep password for {provider:?} same origin {same_url:?}"
                    );
                }
            }
            assert_eq!(
                resolve_sync_test_config(&existing, None).password,
                "hasło-tajne-żółć"
            );

            // Different origin (scheme, port, host) or empty/malformed/schemeless/non-HTTP(S) URL
            // drops `password` on save and omits it on connection test while keeping `e2e_passphrase`.
            for diff_url in [
                "http://chmura.łąka.example/dav/",
                "https://chmura.łąka.example:8443/dav/",
                "https://chmura.łąka.example.żółć.pl/dav/",
                "https://evil.example.net/dav/",
                "",
                "   ",
                "chmura.łąka.example",
                "nie adres",
                "https://",
                "file:///etc/passwd",
                "ftp://chmura.łąka.example/dav/",
                "javascript:alert(1)",
            ] {
                for input_pwd in [None, Some(String::new())] {
                    let args = SaveSyncConfigArgs {
                        provider,
                        server_url: diff_url.to_owned(),
                        remote_folder: "Notatki żółć".to_owned(),
                        username: "użytkownik_ąćę".to_owned(),
                        password: input_pwd,
                        clear_password: false,
                        local_folder: String::new(),
                        e2e_enabled: true,
                        e2e_passphrase: None,
                        clear_e2e_passphrase: false,
                        sync_interval_minutes: Some(15),
                    };
                    let merged = merge_sync_config(&existing, args.clone());
                    assert_eq!(
                        merged.password, "",
                        "merge must drop password for {provider:?} -> {diff_url:?}"
                    );
                    assert_eq!(
                        merged.e2e_passphrase, "lokalne-hasło-szyfrowania-żółć",
                        "merge must preserve vault-local e2e_passphrase for {diff_url:?}"
                    );

                    let tested = resolve_sync_test_config(&existing, Some(args));
                    assert_eq!(
                        tested.password, "",
                        "test must omit password for {provider:?} -> {diff_url:?}"
                    );
                    assert_eq!(tested.e2e_passphrase, "lokalne-hasło-szyfrowania-żółć");
                }
            }

            // Switching provider (Nextcloud <-> Webdav, or to Local / Folder) drops `password`
            // even if `server_url` is unchanged, while keeping `e2e_passphrase`.
            for switched_provider in [
                other_remote_provider,
                SyncProviderKind::Local,
                SyncProviderKind::Folder,
            ] {
                let switch_args = SaveSyncConfigArgs {
                    provider: switched_provider,
                    server_url: existing.server_url.clone(),
                    remote_folder: "Notatki żółć".to_owned(),
                    username: "użytkownik_ąćę".to_owned(),
                    password: None,
                    clear_password: false,
                    local_folder: "/tmp/brulion-folder".to_owned(),
                    e2e_enabled: true,
                    e2e_passphrase: None,
                    clear_e2e_passphrase: false,
                    sync_interval_minutes: None,
                };
                let merged = merge_sync_config(&existing, switch_args.clone());
                assert_eq!(
                    merged.password, "",
                    "merge must drop password on provider switch {provider:?} -> {switched_provider:?}"
                );
                assert_eq!(merged.e2e_passphrase, "lokalne-hasło-szyfrowania-żółć");
                let tested = resolve_sync_test_config(&existing, Some(switch_args));
                assert_eq!(
                    tested.password, "",
                    "test must omit password on provider switch {provider:?} -> {switched_provider:?}"
                );
            }

            // Explicit replacement password on a new origin or provider is kept; clear_password clears.
            let replaced_args = SaveSyncConfigArgs {
                provider: other_remote_provider,
                server_url: "https://nowa.żółć.example/dav/".to_owned(),
                remote_folder: "Notatki żółć".to_owned(),
                username: "użytkownik_ąćę".to_owned(),
                password: Some("nowe-hasło-ąćę".to_owned()),
                clear_password: false,
                ..SaveSyncConfigArgs::default()
            };
            assert_eq!(
                merge_sync_config(&existing, replaced_args.clone()).password,
                "nowe-hasło-ąćę"
            );
            assert_eq!(
                resolve_sync_test_config(&existing, Some(replaced_args)).password,
                "nowe-hasło-ąćę"
            );

            let cleared_args = SaveSyncConfigArgs {
                provider,
                server_url: existing.server_url.clone(),
                password: Some("ignored".to_owned()),
                clear_password: true,
                ..SaveSyncConfigArgs::default()
            };
            assert_eq!(
                merge_sync_config(&existing, cleared_args.clone()).password,
                ""
            );
            assert_eq!(
                resolve_sync_test_config(&existing, Some(cleared_args)).password,
                ""
            );
        }

        // Malformed or non-HTTP(S) stored `existing` must never preserve or send its password.
        for bad in [
            "",
            "nie adres",
            "cloud.example.org",
            "file:///etc/passwd",
            "ftp://cloud.example.org",
            "javascript:alert(1)",
        ] {
            let malformed = PersistedSyncConfig {
                provider: SyncProviderKind::Webdav,
                server_url: bad.to_owned(),
                username: "jan".to_owned(),
                password: "wyciek-starego-hasła".to_owned(),
                ..PersistedSyncConfig::default()
            };
            let same_bad = SaveSyncConfigArgs {
                provider: SyncProviderKind::Webdav,
                server_url: bad.to_owned(),
                username: "jan".to_owned(),
                password: None,
                ..SaveSyncConfigArgs::default()
            };
            assert_eq!(
                merge_sync_config(&malformed, same_bad.clone()).password,
                "",
                "malformed existing URL {bad:?} must not keep password on merge"
            );
            assert_eq!(
                resolve_sync_test_config(&malformed, Some(same_bad)).password,
                "",
                "malformed existing URL {bad:?} must not send password on draft test"
            );
            assert_eq!(
                resolve_sync_test_config(&malformed, None).password,
                "",
                "malformed existing URL {bad:?} must not send password on saved test"
            );
        }
    }

    #[test]
    fn execute_sync_pass_records_sync_version_history_without_watcher() {
        use brulion_app_shell::{HistoryListResult, HistoryReadResult, PlatformKind};
        use brulion_vault::History;
        use serde_json::json;

        for platform in [PlatformKind::Linux, PlatformKind::Android] {
            let tmp = tempfile::tempdir().unwrap();
            let vault_dir = tmp.path().join("Notatnik zażółć");
            let remote_dir = tmp.path().join("Zdalny folder");
            let state_path = tmp.path().join("config").join("shell-state.json");
            let docs_dir = tmp.path().join("docs");
            let shared_app_data = tmp.path().join("shared-app-data");
            let android_app_data = tmp.path().join("android-private-data");
            fs::create_dir_all(&vault_dir).unwrap();
            fs::create_dir_all(&remote_dir).unwrap();
            fs::create_dir_all(state_path.parent().unwrap()).unwrap();

            let replaced_page = "Zażółć gęślą.md";
            let replaced_original = "# Stara treść\nPierwszy wiersz: żółw\nDrugi wiersz: źdźbło\n";
            let replaced_remote = "# Jedna linia\n";

            let merged_page = "Wspólna ąę.md";
            let merged_base =
                "Wiersz 1: początkowy\nWiersz 2: środek ąćęłńóśźż\nWiersz 3: koniec\n";
            let merged_local =
                "Wiersz 1: zmiana lokalna żółć\nWiersz 2: środek ąćęłńóśźż\nWiersz 3: koniec\n";
            let merged_remote =
                "Wiersz 1: początkowy\nWiersz 2: środek ąćęłńóśźż\nWiersz 3: zmiana zdalna gęś\n";
            let merged_expected = "Wiersz 1: zmiana lokalna żółć\nWiersz 2: środek ąćęłńóśźż\nWiersz 3: zmiana zdalna gęś\n";

            let untouched_page = "Niezmieniona śńź.md";
            let untouched_text = "# Bez zmian\nTreść zostaje taka sama.\n";

            fs::write(vault_dir.join(replaced_page), replaced_original).unwrap();
            fs::write(vault_dir.join(merged_page), merged_base).unwrap();
            fs::write(vault_dir.join(untouched_page), untouched_text).unwrap();

            let shared_str = shared_app_data.to_string_lossy().into_owned();
            let device_state = crate::backend::device_state_config_for_platform(
                platform,
                &shared_str,
                Some(&android_app_data),
            );
            assert!(device_state.is_some());

            let mut backend = AppBackend::with_persisted_and_legacy(
                Some(state_path.clone()),
                crate::paths::load_vault_state(&state_path),
                Some(vault_dir.clone()),
                Some(docs_dir),
                None,
                device_state,
            );
            backend.set_sync_config_persisted(PersistedSyncConfig {
                provider: SyncProviderKind::Folder,
                local_folder: remote_dir.to_string_lossy().into_owned(),
                ..PersistedSyncConfig::default()
            });

            let expected_base = match platform {
                PlatformKind::Android => &android_app_data,
                _ => &shared_app_data,
            };
            let device_state_dir = backend
                .device_state_dir()
                .expect("open vault must have device_state_dir")
                .to_owned();
            assert!(
                Path::new(&device_state_dir).starts_with(expected_base),
                "platform {platform:?}: device_state_dir {device_state_dir} must live under {}",
                expected_base.display()
            );

            let app = tauri::test::mock_app();
            app.manage(Mutex::new(backend));
            let handle = app.handle().clone();

            let run_pass = || {
                tauri::async_runtime::block_on(execute_sync_pass(
                    handle.clone(),
                    SyncExecutionRequest::manual(),
                ))
                .expect("execute_sync_pass")
            };
            let list_history = |page_id: &str| -> HistoryListResult {
                let state = app.state::<Mutex<AppBackend>>();
                let mut backend = state.lock().unwrap_or_else(|e| e.into_inner());
                serde_json::from_value(
                    backend
                        .dispatch("history.list", json!({ "pageId": page_id }))
                        .expect("history.list"),
                )
                .expect("HistoryListResult")
            };
            let read_history = |page_id: &str, snapshot_id: &str| -> HistoryReadResult {
                let state = app.state::<Mutex<AppBackend>>();
                let mut backend = state.lock().unwrap_or_else(|e| e.into_inner());
                serde_json::from_value(
                    backend
                        .dispatch(
                            "history.read",
                            json!({ "pageId": page_id, "snapshotId": snapshot_id }),
                        )
                        .expect("history.read"),
                )
                .expect("HistoryReadResult")
            };

            // Pass 1: initial upload of all 3 pages.
            let run1 = run_pass();
            assert!(
                run1.ok,
                "platform {platform:?} run1 failed: {}",
                run1.message
            );
            assert!(list_history(replaced_page).entries.is_empty());
            assert!(list_history(merged_page).entries.is_empty());
            assert!(list_history(untouched_page).entries.is_empty());

            // Pass 2: unchanged sync adds no versions.
            let run2 = run_pass();
            assert!(
                run2.ok,
                "platform {platform:?} run2 failed: {}",
                run2.message
            );
            assert_eq!(run2.downloaded, 0);
            assert_eq!(run2.merged, 0);
            assert!(list_history(replaced_page).entries.is_empty());
            assert!(list_history(merged_page).entries.is_empty());
            assert!(list_history(untouched_page).entries.is_empty());

            // Pass 3: remote replaces one page with a single line; both sides edit another page
            // on non-overlapping lines so sync performs a 3-way merge.
            fs::write(remote_dir.join(replaced_page), replaced_remote).unwrap();
            fs::write(vault_dir.join(merged_page), merged_local).unwrap();
            fs::write(remote_dir.join(merged_page), merged_remote).unwrap();

            let run3 = run_pass();
            assert!(
                run3.ok,
                "platform {platform:?} run3 failed: {}",
                run3.message
            );
            assert_eq!(run3.conflicts, 0);
            assert!(run3.downloaded >= 1, "expected download of {replaced_page}");
            assert!(run3.merged >= 1, "expected merge of {merged_page}");
            assert_eq!(
                fs::read_to_string(vault_dir.join(replaced_page)).unwrap(),
                replaced_remote
            );
            assert_eq!(
                fs::read_to_string(vault_dir.join(merged_page)).unwrap(),
                merged_expected
            );

            // Both overwritten texts must be recorded with reason "sync" immediately (no watcher).
            let replaced_hist = list_history(replaced_page);
            assert_eq!(
                replaced_hist.entries.len(),
                1,
                "platform {platform:?}: expected 1 version for {replaced_page}, got {:?}",
                replaced_hist.entries
            );
            assert_eq!(replaced_hist.entries[0].reason, "sync");
            let replaced_snapshot = read_history(replaced_page, &replaced_hist.entries[0].id);
            assert_eq!(replaced_snapshot.content, replaced_original);

            let merged_hist = list_history(merged_page);
            assert_eq!(
                merged_hist.entries.len(),
                1,
                "platform {platform:?}: expected 1 version for {merged_page}, got {:?}",
                merged_hist.entries
            );
            assert_eq!(merged_hist.entries[0].reason, "sync");
            let merged_snapshot = read_history(merged_page, &merged_hist.entries[0].id);
            assert_eq!(merged_snapshot.content, merged_local);

            assert!(list_history(untouched_page).entries.is_empty());

            // Also verify directly on disk in the device state folder.
            let disk_history = History::new(
                Arc::new(StdFs::new()),
                Arc::new(SystemClock),
                &format!("{device_state_dir}/history"),
            );
            assert_eq!(disk_history.list(replaced_page).len(), 1);
            assert_eq!(disk_history.list(merged_page).len(), 1);
            assert!(disk_history.list(untouched_page).is_empty());

            // Pass 4: unchanged sync after download/merge adds no new versions.
            let run4 = run_pass();
            assert!(
                run4.ok,
                "platform {platform:?} run4 failed: {}",
                run4.message
            );
            assert_eq!(run4.downloaded, 0);
            assert_eq!(run4.merged, 0);
            assert_eq!(list_history(replaced_page).entries.len(), 1);
            assert_eq!(list_history(merged_page).entries.len(), 1);
            assert!(list_history(untouched_page).entries.is_empty());

            // History stays outside the notebook and is never synced.
            assert!(!vault_dir.join(".brulion/state").exists());
            assert!(!vault_dir.join("history").exists());
            assert!(!remote_dir.join(".brulion/state").exists());
            assert!(!remote_dir.join("history").exists());
        }
    }
}
