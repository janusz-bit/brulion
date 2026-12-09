//! Cloud service importers (Microsoft To Do, Microsoft OneNote, Todoist, Airtable) driven by
//! the pure-Rust [`brulion_mstodo`] and [`brulion_cloudimport`] crates and imported into the
//! active vault through [`brulion_io`].
//!
//! Security:
//! - Access tokens and personal API tokens stay strictly in RAM for the duration of one import
//!   session and are NEVER persisted to disk, logged, or echoed back to the webview.
//! - OAuth 2.0 device-code sign-in uses [`brulion_mstodo::DeviceCodeLogin`] with `Tasks.Read`
//!   (MS To Do) or `Notes.Read` (OneNote) — no refresh tokens, no client secrets.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::collections::HashMap;
use std::fmt;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use brulion_app_shell::{ShellEvent, VaultChangeReason};
use brulion_cloudimport::{
    AirtableBase, AirtableDownload, AirtableTable, CloudHost, OneNoteDownload, OneNoteNotebook,
    PostAfter, TodoistDownload,
};
use brulion_host::{Header as HostHeader, HttpError, HttpRequest, HttpResponse, HttpResult};
use brulion_io::files::InputFile;
use brulion_mstodo::{
    DEFAULT_AUTHORITY, DeviceCodeLogin, DownloadEvent, LoginEvent, NOTES_SCOPE, SCOPE,
    TodoDownload, validate_authority, validate_client_id,
};
use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, Runtime};
use tauri_plugin_http::reqwest;

use crate::backend::{AppBackend, SystemHostClock};
use crate::integrations::QueuedReqwestHttpTransport;
use crate::io_publish::{ImportRunResult, import_entries_into_vault_blocking};
use crate::rpc::SHELL_EVENT;
use crate::sync::{SyncEventLoop, build_http_client, execute_http_request};

const MAX_CLOUD_HTTP_BYTES: i64 = 64 * 1024 * 1024;
const SESSION_TTL_SECS: u64 = 3600;

type AsyncSlot<T> = Rc<RefCell<Option<Result<T, String>>>>;
type DownloadedFiles = (Vec<InputFile>, Vec<String>);

static SESSION_SEQ: AtomicU64 = AtomicU64::new(1);

// ---------------------------------------------------------------------------
// RAM-only Microsoft Device-Code Session Runtime
// ---------------------------------------------------------------------------

#[derive(Clone)]
struct SessionSnapshot {
    status: String,
    user_code: String,
    verification_uri: String,
    expires_at: Instant,
    account: Option<String>,
    message: Option<String>,
    access_token: Option<String>,
    created_at: Instant,
}

impl fmt::Debug for SessionSnapshot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SessionSnapshot")
            .field("status", &self.status)
            .field("has_token", &self.access_token.is_some())
            .finish()
    }
}

struct ManagedSession {
    snapshot: Arc<Mutex<SessionSnapshot>>,
    cancelled: Arc<AtomicBool>,
}

/// Managed Tauri state keeping temporary Microsoft OAuth device-code sessions in RAM only.
#[derive(Default)]
pub struct CloudImportRuntime {
    sessions: Mutex<HashMap<String, ManagedSession>>,
}

impl CloudImportRuntime {
    pub fn new() -> Self {
        Self::default()
    }

    fn prune_expired(map: &mut HashMap<String, ManagedSession>) {
        let now = Instant::now();
        map.retain(|_, entry| {
            let snap = entry.snapshot.lock().unwrap_or_else(|e| e.into_inner());
            let alive = now.duration_since(snap.created_at) < Duration::from_secs(SESSION_TTL_SECS);
            if !alive {
                entry.cancelled.store(true, Ordering::Relaxed);
            }
            alive
        });
    }

    fn take_token(&self, session_id: &str) -> Result<String, String> {
        let map = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        let session = map
            .get(session_id.trim())
            .ok_or_else(|| "Microsoft sign-in session not found or expired".to_owned())?;
        let snap = session.snapshot.lock().unwrap_or_else(|e| e.into_inner());
        snap.access_token
            .clone()
            .filter(|t| !t.is_empty())
            .ok_or_else(|| "Microsoft sign-in has not completed yet".to_owned())
    }

    pub fn cancel_session(&self, session_id: &str) -> bool {
        let mut map = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(entry) = map.remove(session_id.trim()) {
            entry.cancelled.store(true, Ordering::Relaxed);
            let mut snap = entry.snapshot.lock().unwrap_or_else(|e| e.into_inner());
            snap.access_token = None;
            snap.status = "cancelled".to_owned();
            true
        } else {
            false
        }
    }
}

// ---------------------------------------------------------------------------
// Public IPC DTOs
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MsAuthStartRequest {
    pub client_id: String,
    #[serde(default)]
    pub authority: Option<String>,
    #[serde(default)]
    pub scope: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MsAuthStartResult {
    pub session_id: String,
    pub user_code: String,
    pub verification_uri: String,
    pub expires_in_seconds: i32,
    pub interval_seconds: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MsAuthPollResult {
    /// `"pending" | "signed_in" | "expired" | "declined" | "error"`
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    pub expires_in_seconds: i32,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudMsTodoImportRequest {
    pub session_id: String,
    #[serde(default)]
    pub target_folder: Option<String>,
    #[serde(default)]
    pub dry_run: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudOneNoteNotebookDto {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudOneNoteImportRequest {
    pub session_id: String,
    #[serde(default)]
    pub notebook_ids: Vec<String>,
    #[serde(default)]
    pub target_folder: Option<String>,
    #[serde(default)]
    pub dry_run: bool,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudTokenRequest {
    pub token: String,
}

impl fmt::Debug for CloudTokenRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CloudTokenRequest")
            .field("has_token", &!self.token.trim().is_empty())
            .finish()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudVerifyResult {
    pub ok: bool,
    pub message: String,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudTodoistImportRequest {
    pub token: String,
    #[serde(default)]
    pub target_folder: Option<String>,
    #[serde(default)]
    pub dry_run: bool,
}

impl fmt::Debug for CloudTodoistImportRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CloudTodoistImportRequest")
            .field("has_token", &!self.token.trim().is_empty())
            .field("target_folder", &self.target_folder)
            .field("dry_run", &self.dry_run)
            .finish()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudAirtableBaseDto {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudAirtableTableDto {
    pub id: String,
    pub name: String,
    pub fields: usize,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudAirtableTablesRequest {
    pub token: String,
    pub base_id: String,
}

impl fmt::Debug for CloudAirtableTablesRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CloudAirtableTablesRequest")
            .field("has_token", &!self.token.trim().is_empty())
            .field("base_id", &self.base_id)
            .finish()
    }
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudAirtableImportRequest {
    pub token: String,
    pub base_id: String,
    #[serde(default)]
    pub base_name: String,
    #[serde(default)]
    pub table_ids: Vec<String>,
    #[serde(default)]
    pub target_folder: Option<String>,
    #[serde(default)]
    pub dry_run: bool,
}

impl fmt::Debug for CloudAirtableImportRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CloudAirtableImportRequest")
            .field("has_token", &!self.token.trim().is_empty())
            .field("base_id", &self.base_id)
            .field("base_name", &self.base_name)
            .field("table_ids", &self.table_ids)
            .field("dry_run", &self.dry_run)
            .finish()
    }
}

// ---------------------------------------------------------------------------
// Blocking HTTP Helpers
// ---------------------------------------------------------------------------

fn run_single_host_http(
    client: &reqwest::Client,
    handle: &tauri::async_runtime::RuntimeHandle,
    request: HttpRequest,
) -> HttpResult {
    let headers: Vec<(String, String)> = request
        .headers
        .into_iter()
        .map(|h| (h.name, h.value))
        .collect();
    let timeout_ms = i32::try_from(request.timeout_ms).unwrap_or(60_000);
    let resp = handle.block_on(execute_http_request(
        client.clone(),
        request.method,
        request.url,
        headers,
        request.body,
        timeout_ms,
        MAX_CLOUD_HTTP_BYTES,
    ));
    if resp.timed_out {
        return Err(HttpError::Timeout);
    }
    if resp.too_large {
        return Err(HttpError::Network("Response body too large".to_owned()));
    }
    if resp.status == 0 {
        let msg = if resp.network_error.is_empty() {
            "Network request failed".to_owned()
        } else {
            resp.network_error
        };
        return Err(HttpError::Network(msg));
    }
    Ok(HttpResponse {
        status: u16::try_from(resp.status).unwrap_or(0),
        headers: resp
            .headers
            .into_iter()
            .map(|(k, v)| HostHeader::new(k, v))
            .collect(),
        body: resp.body,
    })
}

fn build_cloud_host(
    client: reqwest::Client,
    handle: Rc<tauri::async_runtime::RuntimeHandle>,
    lp: &Rc<SyncEventLoop>,
) -> CloudHost {
    let transport = Rc::new(QueuedReqwestHttpTransport::new(
        client,
        handle,
        lp.post(),
        None,
    ));
    let post = lp.post();
    let post_after: PostAfter = Rc::new(move |delay_ms, task| {
        if delay_ms > 0 {
            std::thread::sleep(Duration::from_millis(delay_ms.min(60_000)));
        }
        post(task);
    });
    let now_ms = Rc::new(|| Timestamp::now().as_millisecond());
    CloudHost {
        transport,
        post_after,
        now_ms,
    }
}

fn refresh_vault_after_import<R: Runtime>(app: &AppHandle<R>, vault_root: String) {
    let app_clone = app.clone();
    let res = tauri::async_runtime::spawn_blocking(move || {
        let state = app_clone.state::<Mutex<AppBackend>>();
        let mut backend = state.lock().unwrap_or_else(|e| e.into_inner());
        backend.on_external_change(&vault_root);
        let mut drained = backend.drain_events();
        if !drained
            .iter()
            .any(|ev| matches!(ev, ShellEvent::VaultChanged { .. }))
        {
            drained.push(ShellEvent::VaultChanged {
                vault_path: vault_root,
                reason: VaultChangeReason::Pages,
            });
        }
        drained
    });
    let app_emit = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Ok(events) = res.await {
            for ev in events {
                let _ = app_emit.emit(SHELL_EVENT, ev);
            }
        }
    });
}

fn active_vault_root<R: Runtime>(app: &AppHandle<R>) -> Result<String, String> {
    let state = app.state::<Mutex<AppBackend>>();
    let backend = state.lock().unwrap_or_else(|e| e.into_inner());
    backend
        .active_vault_path()
        .map(str::to_owned)
        .ok_or_else(|| "No vault is currently open".to_owned())
}

// ---------------------------------------------------------------------------
// Microsoft OAuth 2.0 Device Code Commands (MS To Do & OneNote)
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn cloud_mstodo_start_auth<R: Runtime>(
    app: AppHandle<R>,
    request: MsAuthStartRequest,
) -> Result<MsAuthStartResult, String> {
    let client_id = request.client_id.trim().to_owned();
    let authority = request
        .authority
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(DEFAULT_AUTHORITY)
        .to_owned();
    let scope = match request.scope.as_deref().map(str::trim) {
        Some(s) if s.eq_ignore_ascii_case("onenote") || s.eq_ignore_ascii_case(NOTES_SCOPE) => {
            NOTES_SCOPE.to_owned()
        }
        Some(s) if !s.is_empty() => s.to_owned(),
        _ => SCOPE.to_owned(),
    };

    let err_cid = validate_client_id(&client_id);
    if !err_cid.is_empty() {
        return Err(err_cid);
    }
    let err_auth = validate_authority(&authority);
    if !err_auth.is_empty() {
        return Err(err_auth);
    }

    let handle = tauri::async_runtime::handle();
    let client = build_http_client()?;
    let session_id = format!("ms-{}", SESSION_SEQ.fetch_add(1, Ordering::Relaxed));
    let snapshot = Arc::new(Mutex::new(SessionSnapshot {
        status: "pending".to_owned(),
        user_code: String::new(),
        verification_uri: String::new(),
        expires_at: Instant::now() + Duration::from_secs(900),
        account: None,
        message: None,
        access_token: None,
        created_at: Instant::now(),
    }));
    let cancelled = Arc::new(AtomicBool::new(false));
    let (ready_tx, ready_rx) = mpsc::sync_channel::<Result<MsAuthStartResult, String>>(1);

    let thread_snap = Arc::clone(&snapshot);
    let thread_cancel = Arc::clone(&cancelled);
    let thread_sid = session_id.clone();

    std::thread::Builder::new()
        .name("brulion-ms-oauth".to_owned())
        .spawn(move || {
            let clock = Arc::new(SystemHostClock::new());
            let mut login = DeviceCodeLogin::new(clock);
            login.set_scope(&scope);
            login.start(&client_id, &authority);

            let mut ready_sent = false;
            loop {
                if thread_cancel.load(Ordering::Relaxed) {
                    login.cancel();
                    return;
                }

                for (tag, req) in login.take_requests() {
                    let resp = run_single_host_http(&client, &handle, req);
                    if thread_cancel.load(Ordering::Relaxed) {
                        login.cancel();
                        return;
                    }
                    login.handle_response(tag, resp);
                }

                for event in login.take_events() {
                    match event {
                        LoginEvent::CodeReady {
                            user_code,
                            verification_uri,
                            expires_in_seconds,
                        } => {
                            let ttl = u64::try_from(expires_in_seconds.max(60)).unwrap_or(900);
                            {
                                let mut st = thread_snap.lock().unwrap_or_else(|e| e.into_inner());
                                st.status = "pending".to_owned();
                                st.user_code.clone_from(&user_code);
                                st.verification_uri.clone_from(&verification_uri);
                                st.expires_at = Instant::now() + Duration::from_secs(ttl);
                            }
                            if !ready_sent {
                                ready_sent = true;
                                let _ = ready_tx.send(Ok(MsAuthStartResult {
                                    session_id: thread_sid.clone(),
                                    user_code,
                                    verification_uri,
                                    expires_in_seconds,
                                    interval_seconds: login.interval_seconds(),
                                }));
                            }
                        }
                        LoginEvent::SignedIn { access_token } => {
                            let mut st = thread_snap.lock().unwrap_or_else(|e| e.into_inner());
                            st.status = "signed_in".to_owned();
                            st.account = Some("Microsoft Account".to_owned());
                            st.access_token = Some(access_token);
                            st.message = None;
                            return;
                        }
                        LoginEvent::Failed { code, message } => {
                            let mapped = match code.as_str() {
                                "expired" => "expired",
                                "declined" => "declined",
                                _ => "error",
                            };
                            {
                                let mut st = thread_snap.lock().unwrap_or_else(|e| e.into_inner());
                                st.status = mapped.to_owned();
                                st.message = Some(message.clone());
                                st.access_token = None;
                            }
                            if !ready_sent {
                                let _ = ready_tx.send(Err(message));
                            }
                            return;
                        }
                    }
                }

                if !login.active() {
                    if !ready_sent {
                        let _ =
                            ready_tx.send(Err("Microsoft sign-in ended unexpectedly".to_owned()));
                    }
                    return;
                }

                if let Some(timer) = login.take_timer() {
                    let wait_ms = u64::try_from(timer.after_ms.max(200)).unwrap_or(5_000);
                    let deadline = Instant::now() + Duration::from_millis(wait_ms);
                    while Instant::now() < deadline {
                        if thread_cancel.load(Ordering::Relaxed) {
                            login.cancel();
                            return;
                        }
                        std::thread::sleep(Duration::from_millis(200));
                    }
                    login.timer_fired(timer.ticket);
                } else {
                    return;
                }
            }
        })
        .map_err(|e| format!("Failed to start Microsoft auth thread: {e}"))?;

    let start_res = tauri::async_runtime::spawn_blocking(move || {
        ready_rx
            .recv_timeout(Duration::from_secs(35))
            .map_err(|_| "Timed out waiting for Microsoft device code".to_owned())?
    })
    .await
    .map_err(|e| format!("Microsoft auth task failed: {e}"))??;

    {
        let runtime = app.state::<CloudImportRuntime>();
        let mut sessions = runtime.sessions.lock().unwrap_or_else(|e| e.into_inner());
        CloudImportRuntime::prune_expired(&mut sessions);
        sessions.insert(
            session_id,
            ManagedSession {
                snapshot,
                cancelled,
            },
        );
    }

    Ok(start_res)
}

#[tauri::command]
pub fn cloud_mstodo_poll_auth<R: Runtime>(
    app: AppHandle<R>,
    session_id: String,
) -> Result<MsAuthPollResult, String> {
    let runtime = app.state::<CloudImportRuntime>();
    let sessions = runtime.sessions.lock().unwrap_or_else(|e| e.into_inner());
    let session = sessions
        .get(session_id.trim())
        .ok_or_else(|| "Sign-in session not found".to_owned())?;
    let snap = session.snapshot.lock().unwrap_or_else(|e| e.into_inner());
    let remaining = snap
        .expires_at
        .saturating_duration_since(Instant::now())
        .as_secs();
    Ok(MsAuthPollResult {
        status: snap.status.clone(),
        account: snap.account.clone(),
        message: snap.message.clone(),
        expires_in_seconds: i32::try_from(remaining).unwrap_or(0),
    })
}

#[tauri::command]
pub fn cloud_mstodo_cancel_auth<R: Runtime>(
    app: AppHandle<R>,
    session_id: String,
) -> Result<bool, String> {
    let runtime = app.state::<CloudImportRuntime>();
    Ok(runtime.cancel_session(&session_id))
}

#[tauri::command]
pub async fn cloud_mstodo_import<R: Runtime>(
    app: AppHandle<R>,
    request: CloudMsTodoImportRequest,
) -> Result<ImportRunResult, String> {
    let vault_root = active_vault_root(&app)?;
    let token = {
        let runtime = app.state::<CloudImportRuntime>();
        runtime.take_token(&request.session_id)?
    };
    let handle = tauri::async_runtime::handle();
    let client = build_http_client()?;
    let target_folder = request
        .target_folder
        .clone()
        .unwrap_or_else(|| "Microsoft To Do".to_owned());
    let dry_run = request.dry_run;

    let vault_for_work = vault_root.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let clock = Arc::new(SystemHostClock::new());
        let mut download = TodoDownload::new(clock);
        download.start(&token);

        let mut bundle_bytes: Option<Vec<u8>> = None;
        let mut dl_warnings: Vec<String> = Vec::new();
        while download.active() {
            for (tag, req) in download.take_requests() {
                let resp = run_single_host_http(&client, &handle, req);
                download.handle_response(tag, resp);
            }
            for event in download.take_events() {
                match event {
                    DownloadEvent::Progress { .. } => {}
                    DownloadEvent::Finished { bundle, warnings } => {
                        bundle_bytes = Some(bundle);
                        dl_warnings = warnings;
                    }
                    DownloadEvent::Failed { message, .. } => {
                        return Err(message);
                    }
                }
            }
            for timer in download.take_timers() {
                let wait_ms = u64::try_from(timer.after_ms.max(0)).unwrap_or(1_000);
                std::thread::sleep(Duration::from_millis(wait_ms.min(60_000)));
                download.timer_fired(timer.ticket);
            }
        }
        let bundle =
            bundle_bytes.ok_or_else(|| "Microsoft To Do download returned no data".to_owned())?;
        let inputs = vec![InputFile::new("mstodo.json", bundle)];
        let mut res = import_entries_into_vault_blocking(
            &vault_for_work,
            "mstodo",
            &inputs,
            Some(&target_folder),
            dry_run,
            None,
        )?;
        res.warnings.extend(dl_warnings);
        Ok::<ImportRunResult, String>(res)
    })
    .await
    .map_err(|e| format!("Microsoft To Do import task failed: {e}"))??;

    if !dry_run {
        refresh_vault_after_import(&app, vault_root);
    }
    Ok(result)
}

// ---------------------------------------------------------------------------
// Microsoft OneNote Commands
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn cloud_onenote_list_notebooks<R: Runtime>(
    app: AppHandle<R>,
    session_id: String,
) -> Result<Vec<CloudOneNoteNotebookDto>, String> {
    let token = {
        let runtime = app.state::<CloudImportRuntime>();
        runtime.take_token(&session_id)?
    };
    let handle = tauri::async_runtime::handle();
    let client = build_http_client()?;

    tauri::async_runtime::spawn_blocking(move || {
        let lp = SyncEventLoop::new();
        let host = build_cloud_host(client, Rc::new(handle), &lp);
        let dl = OneNoteDownload::new(host);

        let result: AsyncSlot<Vec<OneNoteNotebook>> = Rc::new(RefCell::new(None));
        let ok_res = Rc::clone(&result);
        dl.on_notebooks_listed(move |list| {
            *ok_res.borrow_mut() = Some(Ok(list.to_vec()));
        });
        let err_res = Rc::clone(&result);
        dl.on_failed(move |_code, msg| {
            *err_res.borrow_mut() = Some(Err(msg.to_owned()));
        });

        dl.list_notebooks(&token);
        lp.run_until(|| result.borrow().is_some());

        let notebooks = result.borrow_mut().take().unwrap_or_else(|| {
            Err("OneNote notebook listing ended without a response".to_owned())
        })?;
        Ok(notebooks
            .into_iter()
            .map(|n| CloudOneNoteNotebookDto {
                id: n.id,
                name: n.name,
            })
            .collect())
    })
    .await
    .map_err(|e| format!("OneNote list task failed: {e}"))?
}

#[tauri::command]
pub async fn cloud_onenote_import<R: Runtime>(
    app: AppHandle<R>,
    request: CloudOneNoteImportRequest,
) -> Result<ImportRunResult, String> {
    let vault_root = active_vault_root(&app)?;
    let token = {
        let runtime = app.state::<CloudImportRuntime>();
        runtime.take_token(&request.session_id)?
    };
    let handle = tauri::async_runtime::handle();
    let client = build_http_client()?;
    let target_folder = request
        .target_folder
        .clone()
        .unwrap_or_else(|| "OneNote".to_owned());
    let notebook_ids = request.notebook_ids.clone();
    let dry_run = request.dry_run;
    let vault_for_work = vault_root.clone();

    let result = tauri::async_runtime::spawn_blocking(move || {
        let lp = SyncEventLoop::new();
        let host = build_cloud_host(client, Rc::new(handle), &lp);
        let dl = OneNoteDownload::new(host);

        let outcome: AsyncSlot<DownloadedFiles> = Rc::new(RefCell::new(None));
        let ok_out = Rc::clone(&outcome);
        dl.on_finished(move |files, warnings| {
            *ok_out.borrow_mut() = Some(Ok((files.to_vec(), warnings.to_vec())));
        });
        let err_out = Rc::clone(&outcome);
        dl.on_failed(move |_code, msg| {
            *err_out.borrow_mut() = Some(Err(msg.to_owned()));
        });

        dl.start(&token, &notebook_ids);
        lp.run_until(|| outcome.borrow().is_some());

        let (files, dl_warnings) = outcome
            .borrow_mut()
            .take()
            .unwrap_or_else(|| Err("OneNote download ended without a response".to_owned()))?;
        let mut res = import_entries_into_vault_blocking(
            &vault_for_work,
            "onenote",
            &files,
            Some(&target_folder),
            dry_run,
            None,
        )?;
        res.warnings.extend(dl_warnings);
        Ok::<ImportRunResult, String>(res)
    })
    .await
    .map_err(|e| format!("OneNote import task failed: {e}"))??;

    if !dry_run {
        refresh_vault_after_import(&app, vault_root);
    }
    Ok(result)
}

// ---------------------------------------------------------------------------
// Todoist Commands
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn cloud_todoist_verify(request: CloudTokenRequest) -> Result<CloudVerifyResult, String> {
    let token = request.token.trim().to_owned();
    if token.is_empty() {
        return Ok(CloudVerifyResult {
            ok: false,
            message: "Enter the Todoist API token first.".to_owned(),
        });
    }
    let handle = tauri::async_runtime::handle();
    let client = build_http_client()?;

    tauri::async_runtime::spawn_blocking(move || {
        let resp = handle.block_on(execute_http_request(
            client,
            "POST".to_owned(),
            "https://api.todoist.com/api/v1/sync".to_owned(),
            vec![
                ("Authorization".to_owned(), format!("Bearer {token}")),
                (
                    "Content-Type".to_owned(),
                    "application/x-www-form-urlencoded".to_owned(),
                ),
                ("Accept".to_owned(), "application/json".to_owned()),
            ],
            b"sync_token=*&resource_types=[\"projects\"]".to_vec(),
            20_000,
            2 * 1024 * 1024,
        ));
        if (200..300).contains(&resp.status) {
            Ok(CloudVerifyResult {
                ok: true,
                message: "Todoist token accepted".to_owned(),
            })
        } else if resp.status == 401 || resp.status == 403 {
            Ok(CloudVerifyResult {
                ok: false,
                message: "Todoist rejected the API token (401/403)".to_owned(),
            })
        } else if resp.status == 0 {
            Ok(CloudVerifyResult {
                ok: false,
                message: if resp.network_error.is_empty() {
                    "Could not reach Todoist".to_owned()
                } else {
                    resp.network_error
                },
            })
        } else {
            Ok(CloudVerifyResult {
                ok: false,
                message: format!("Todoist returned HTTP {}", resp.status),
            })
        }
    })
    .await
    .map_err(|e| format!("Todoist verify task failed: {e}"))?
}

#[tauri::command]
pub async fn cloud_todoist_import<R: Runtime>(
    app: AppHandle<R>,
    request: CloudTodoistImportRequest,
) -> Result<ImportRunResult, String> {
    let vault_root = active_vault_root(&app)?;
    let token = request.token.trim().to_owned();
    if token.is_empty() {
        return Err("Enter the Todoist API token first.".to_owned());
    }
    let handle = tauri::async_runtime::handle();
    let client = build_http_client()?;
    let target_folder = request
        .target_folder
        .clone()
        .unwrap_or_else(|| "Todoist".to_owned());
    let dry_run = request.dry_run;
    let vault_for_work = vault_root.clone();

    let result = tauri::async_runtime::spawn_blocking(move || {
        let lp = SyncEventLoop::new();
        let host = build_cloud_host(client, Rc::new(handle), &lp);
        let dl = TodoistDownload::new(host);

        let outcome: AsyncSlot<DownloadedFiles> = Rc::new(RefCell::new(None));
        let ok_out = Rc::clone(&outcome);
        dl.on_finished(move |files, warnings| {
            *ok_out.borrow_mut() = Some(Ok((files.to_vec(), warnings.to_vec())));
        });
        let err_out = Rc::clone(&outcome);
        dl.on_failed(move |_code, msg| {
            *err_out.borrow_mut() = Some(Err(msg.to_owned()));
        });

        dl.start(&token);
        lp.run_until(|| outcome.borrow().is_some());

        let (files, dl_warnings) = outcome
            .borrow_mut()
            .take()
            .unwrap_or_else(|| Err("Todoist download ended without a response".to_owned()))?;
        let mut res = import_entries_into_vault_blocking(
            &vault_for_work,
            "todoist",
            &files,
            Some(&target_folder),
            dry_run,
            None,
        )?;
        res.warnings.extend(dl_warnings);
        Ok::<ImportRunResult, String>(res)
    })
    .await
    .map_err(|e| format!("Todoist import task failed: {e}"))??;

    if !dry_run {
        refresh_vault_after_import(&app, vault_root);
    }
    Ok(result)
}

// ---------------------------------------------------------------------------
// Airtable Commands
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn cloud_airtable_list_bases(
    request: CloudTokenRequest,
) -> Result<Vec<CloudAirtableBaseDto>, String> {
    let token = request.token.trim().to_owned();
    if token.is_empty() {
        return Err("Enter your Airtable personal access token first.".to_owned());
    }
    let handle = tauri::async_runtime::handle();
    let client = build_http_client()?;

    tauri::async_runtime::spawn_blocking(move || {
        let lp = SyncEventLoop::new();
        let host = build_cloud_host(client, Rc::new(handle), &lp);
        let dl = AirtableDownload::new(host);

        let result: AsyncSlot<Vec<AirtableBase>> = Rc::new(RefCell::new(None));
        let ok_res = Rc::clone(&result);
        dl.on_bases_listed(move |bases| {
            *ok_res.borrow_mut() = Some(Ok(bases.to_vec()));
        });
        let err_res = Rc::clone(&result);
        dl.on_failed(move |_code, msg| {
            *err_res.borrow_mut() = Some(Err(msg.to_owned()));
        });

        dl.list_bases(&token);
        lp.run_until(|| result.borrow().is_some());

        let bases = result
            .borrow_mut()
            .take()
            .unwrap_or_else(|| Err("Airtable base listing ended without a response".to_owned()))?;
        Ok(bases
            .into_iter()
            .map(|b| CloudAirtableBaseDto {
                id: b.id,
                name: b.name,
            })
            .collect())
    })
    .await
    .map_err(|e| format!("Airtable bases task failed: {e}"))?
}

#[tauri::command]
pub async fn cloud_airtable_list_tables(
    request: CloudAirtableTablesRequest,
) -> Result<Vec<CloudAirtableTableDto>, String> {
    let token = request.token.trim().to_owned();
    let base_id = request.base_id.trim().to_owned();
    if token.is_empty() || base_id.is_empty() {
        return Err("Airtable token and base ID are required.".to_owned());
    }
    let handle = tauri::async_runtime::handle();
    let client = build_http_client()?;

    tauri::async_runtime::spawn_blocking(move || {
        let lp = SyncEventLoop::new();
        let host = build_cloud_host(client, Rc::new(handle), &lp);
        let dl = AirtableDownload::new(host);

        let result: AsyncSlot<Vec<AirtableTable>> = Rc::new(RefCell::new(None));
        let ok_res = Rc::clone(&result);
        dl.on_tables_listed(move |_bid, tables| {
            *ok_res.borrow_mut() = Some(Ok(tables.to_vec()));
        });
        let err_res = Rc::clone(&result);
        dl.on_failed(move |_code, msg| {
            *err_res.borrow_mut() = Some(Err(msg.to_owned()));
        });

        dl.list_tables(&token, &base_id);
        lp.run_until(|| result.borrow().is_some());

        let tables = result
            .borrow_mut()
            .take()
            .unwrap_or_else(|| Err("Airtable table listing ended without a response".to_owned()))?;
        Ok(tables
            .into_iter()
            .map(|t| CloudAirtableTableDto {
                id: t.id,
                name: t.name,
                fields: t.fields,
            })
            .collect())
    })
    .await
    .map_err(|e| format!("Airtable tables task failed: {e}"))?
}

#[tauri::command]
pub async fn cloud_airtable_import<R: Runtime>(
    app: AppHandle<R>,
    request: CloudAirtableImportRequest,
) -> Result<ImportRunResult, String> {
    let vault_root = active_vault_root(&app)?;
    let token = request.token.trim().to_owned();
    let base_id = request.base_id.trim().to_owned();
    if token.is_empty() || base_id.is_empty() {
        return Err("Airtable token and base ID are required.".to_owned());
    }
    let handle = tauri::async_runtime::handle();
    let client = build_http_client()?;
    let base_name = if request.base_name.trim().is_empty() {
        base_id.clone()
    } else {
        request.base_name.trim().to_owned()
    };
    let table_ids = request.table_ids.clone();
    let target_folder = request
        .target_folder
        .clone()
        .unwrap_or_else(|| "Airtable".to_owned());
    let dry_run = request.dry_run;
    let vault_for_work = vault_root.clone();

    let result = tauri::async_runtime::spawn_blocking(move || {
        let lp = SyncEventLoop::new();
        let host = build_cloud_host(client, Rc::new(handle), &lp);
        let dl = AirtableDownload::new(host);

        let outcome: AsyncSlot<DownloadedFiles> = Rc::new(RefCell::new(None));
        let ok_out = Rc::clone(&outcome);
        dl.on_finished(move |files, warnings| {
            *ok_out.borrow_mut() = Some(Ok((files.to_vec(), warnings.to_vec())));
        });
        let err_out = Rc::clone(&outcome);
        dl.on_failed(move |_code, msg| {
            *err_out.borrow_mut() = Some(Err(msg.to_owned()));
        });

        dl.start(&token, &base_id, &base_name, &table_ids);
        lp.run_until(|| outcome.borrow().is_some());

        let (files, dl_warnings) = outcome
            .borrow_mut()
            .take()
            .unwrap_or_else(|| Err("Airtable download ended without a response".to_owned()))?;
        let mut res = import_entries_into_vault_blocking(
            &vault_for_work,
            "airtable",
            &files,
            Some(&target_folder),
            dry_run,
            None,
        )?;
        res.warnings.extend(dl_warnings);
        Ok::<ImportRunResult, String>(res)
    })
    .await
    .map_err(|e| format!("Airtable import task failed: {e}"))??;

    if !dry_run {
        refresh_vault_after_import(&app, vault_root);
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cloud_runtime_redacts_tokens_and_cancels_cleanly() {
        let rt = CloudImportRuntime::new();
        let snap = Arc::new(Mutex::new(SessionSnapshot {
            status: "signed_in".to_owned(),
            user_code: "ABCD-1234".to_owned(),
            verification_uri: "https://microsoft.com/devicelogin".to_owned(),
            expires_at: Instant::now() + Duration::from_secs(600),
            account: Some("jan@example.com".to_owned()),
            message: None,
            access_token: Some("secret-ms-token-xyz".to_owned()),
            created_at: Instant::now(),
        }));
        let debug_str = format!("{:?}", *snap.lock().unwrap());
        assert!(!debug_str.contains("secret-ms-token-xyz"));
        assert!(debug_str.contains("has_token: true"));

        rt.sessions.lock().unwrap().insert(
            "ms-test".to_owned(),
            ManagedSession {
                snapshot: snap,
                cancelled: Arc::new(AtomicBool::new(false)),
            },
        );
        assert_eq!(rt.take_token("ms-test").unwrap(), "secret-ms-token-xyz");
        assert!(rt.cancel_session("ms-test"));
        assert!(rt.take_token("ms-test").is_err());
    }

    #[test]
    fn token_request_debug_redacts_secret() {
        let req = CloudTokenRequest {
            token: "pat-super-secret".to_owned(),
        };
        let dbg = format!("{req:?}");
        assert!(!dbg.contains("pat-super-secret"));
        assert!(dbg.contains("has_token: true"));
    }
}
