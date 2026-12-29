//! Live remote PTY terminal streaming runtime and Tauri commands.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use brulion_acp::MAX_TERMINAL_INPUT_BYTES;
use brulion_qt::{base64, percent_encoded};
use brulion_term::keys::encode_paste;
use brulion_term::{Event as TermEvent, Terminal};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tauri::{AppHandle, Emitter, Manager, Runtime};

use super::client_http::*;
use super::dto::*;
use super::{DEFAULT_ACTION_TIMEOUT_SECS, EVENT_REMOTE_TERMINAL_OUTPUT};
use crate::acp_agents::build_no_redirect_http_client;
use crate::code_mode::CodeOkDto;
use crate::code_pty::{PtyKeyModifiersDto, PtyRowDto, encode_dom_key_input, snapshot_screen};
use crate::paths::PersistedAcpDevice;

// ---------------------------------------------------------------------------
// Live Remote PTY Terminal Streaming (Client Side — Desktop & Android)
// ---------------------------------------------------------------------------

pub(super) const REMOTE_TERMINAL_DEFAULT_COLS: u16 = 100;
pub(super) const REMOTE_TERMINAL_DEFAULT_ROWS: u16 = 28;
pub(super) const REMOTE_TERMINAL_MIN_COLS: u16 = 20;
pub(super) const REMOTE_TERMINAL_MAX_COLS: u16 = 300;
pub(super) const REMOTE_TERMINAL_MIN_ROWS: u16 = 5;
pub(super) const REMOTE_TERMINAL_MAX_ROWS: u16 = 120;
pub(super) const REMOTE_TERMINAL_SCROLLBACK_LIMIT: i32 = 5_000;
pub(super) const MAX_REMOTE_TERMINAL_SESSIONS: usize = 16;
pub(super) const DEFAULT_REMOTE_TERM_POLL_WAIT_SECS: u32 = 15;
pub(super) const DEFAULT_REMOTE_TERM_MAX_RECONNECTS: u32 = 12;
pub(super) const DEFAULT_REMOTE_TERM_RETRY_DELAYS_MS: &[u64] =
    &[500, 1_000, 2_000, 4_000, 8_000, 10_000];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteTerminalSnapshotDto {
    pub session_id: String,
    pub remote_terminal_id: String,
    pub device_id: String,
    pub project: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worktree: Option<String>,
    pub title: String,
    pub cwd: String,
    pub cols: u16,
    pub rows: u16,
    /// `"running"` | `"reconnecting"` | `"exited"` | `"disconnected"` | `"failed"` | `"closed"`
    pub state: String,
    pub running: bool,
    pub exit_code: Option<i32>,
    pub reconnect_attempt: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_code: Option<String>,
    pub alt_screen: bool,
    pub cursor_row: usize,
    pub cursor_col: usize,
    pub cursor_visible: bool,
    pub cursor_shape: String,
    pub history_size: usize,
    pub history_rows: Vec<PtyRowDto>,
    pub screen_rows: Vec<PtyRowDto>,
}

#[derive(Debug, Clone)]
struct RemoteTerminalLiveState {
    status: String,
    running: bool,
    exit_code: Option<i32>,
    reconnect_attempt: u32,
    error: Option<String>,
    error_code: Option<String>,
}

enum RemoteTerminalWriteOp {
    Input {
        bytes: Vec<u8>,
        reply: Option<tauri::async_runtime::Sender<Result<(), String>>>,
    },
    Resize {
        cols: u16,
        rows: u16,
        reply: Option<tauri::async_runtime::Sender<Result<(), String>>>,
    },
}

struct RemoteTerminalHandle {
    session_id: String,
    remote_terminal_id: String,
    device_id: String,
    host_url: String,
    host_token: String,
    project: String,
    worktree: Option<String>,
    title: String,
    cwd: String,
    closed: Arc<AtomicBool>,
    wake: Arc<(Mutex<bool>, Condvar)>,
    live: Arc<Mutex<RemoteTerminalLiveState>>,
    terminal: Arc<Mutex<Terminal>>,
    writer_tx: Mutex<Option<tauri::async_runtime::Sender<RemoteTerminalWriteOp>>>,
    poll_task: Mutex<Option<tauri::async_runtime::JoinHandle<()>>>,
    writer_task: Mutex<Option<tauri::async_runtime::JoinHandle<()>>>,
}

impl RemoteTerminalHandle {
    fn snapshot(&self) -> RemoteTerminalSnapshotDto {
        let live = self.live.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let term = self.terminal.lock().unwrap_or_else(|e| e.into_inner());
        let base = snapshot_screen(
            &self.session_id,
            &self.project,
            &self.title,
            &self.cwd,
            true,
            live.running,
            live.exit_code,
            &term,
        );
        RemoteTerminalSnapshotDto {
            session_id: base.session_id,
            remote_terminal_id: self.remote_terminal_id.clone(),
            device_id: self.device_id.clone(),
            project: self.project.clone(),
            worktree: self.worktree.clone(),
            title: base.title,
            cwd: base.cwd,
            cols: base.cols,
            rows: base.rows,
            state: live.status,
            running: base.running,
            exit_code: base.exit_code,
            reconnect_attempt: live.reconnect_attempt,
            error: live.error,
            error_code: live.error_code,
            alt_screen: base.alt_screen,
            cursor_row: base.cursor_row,
            cursor_col: base.cursor_col,
            cursor_visible: base.cursor_visible,
            cursor_shape: base.cursor_shape,
            history_size: base.history_size,
            history_rows: base.history_rows,
            screen_rows: base.screen_rows,
        }
    }

    fn stop_local_tasks(&self) -> bool {
        let was_closed = self.closed.swap(true, Ordering::SeqCst);
        {
            let (lock, cv) = &*self.wake;
            *lock.lock().unwrap_or_else(|e| e.into_inner()) = true;
            cv.notify_all();
        }
        self.writer_tx
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        if let Some(handle) = self
            .poll_task
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        {
            handle.abort();
        }
        if let Some(handle) = self
            .writer_task
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        {
            handle.abort();
        }
        {
            let mut live = self.live.lock().unwrap_or_else(|e| e.into_inner());
            live.running = false;
            if live.status == "running" || live.status == "reconnecting" {
                live.status = "closed".to_owned();
            }
        }
        !was_closed
    }
}

async fn sleep_interruptible(
    wake: Arc<(Mutex<bool>, Condvar)>,
    closed: Arc<AtomicBool>,
    delay: Duration,
) -> bool {
    if closed.load(Ordering::SeqCst) {
        return false;
    }
    let closed_bg = Arc::clone(&closed);
    let _ = tauri::async_runtime::spawn_blocking(move || {
        let (lock, cv) = &*wake;
        let guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        if *guard || closed_bg.load(Ordering::SeqCst) {
            return;
        }
        let _ = cv.wait_timeout_while(guard, delay, |woken| {
            !*woken && !closed_bg.load(Ordering::SeqCst)
        });
    })
    .await;
    !closed.load(Ordering::SeqCst)
}

pub(super) fn validate_remote_project_id(raw: &str) -> Result<&str, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("project is required".to_owned());
    }
    if trimmed == "."
        || trimmed == ".."
        || trimmed
            .chars()
            .any(|c| matches!(c, '/' | '\\' | '?' | '#') || c.is_control())
    {
        return Err(format!("Invalid remote project id '{trimmed}'"));
    }
    Ok(trimmed)
}

pub(super) fn find_remote_terminal_host<R: Runtime>(
    app: &AppHandle<R>,
    device_id: &str,
) -> Result<PersistedAcpDevice, String> {
    let (host_id, relay) = split_remote_device_id(device_id)?;
    if relay.is_some() {
        return Err(
            "This device relays through another computer and has no remote terminal".to_owned(),
        );
    }
    if host_id == OWN_HOST_ID {
        return Err("Use the local terminal for this computer".to_owned());
    }
    find_paired_device(app, host_id)
}

pub(super) async fn delete_remote_terminal_best_effort(
    host_url: &str,
    host_token: &str,
    remote_terminal_id: &str,
    timeout_secs: u64,
) {
    let Ok(client) = build_no_redirect_http_client(3, timeout_secs) else {
        return;
    };
    let url = endpoint_url(
        host_url,
        &format!("terminals/{}", percent_encoded(remote_terminal_id)),
    );
    let _ = http_delete_bounded(&client, &url, host_token, timeout_secs).await;
}

pub struct RemoteTerminalRuntime {
    next_id: AtomicU64,
    sessions: Arc<Mutex<HashMap<String, Arc<RemoteTerminalHandle>>>>,
    poll_wait_secs: u32,
    retry_delays_ms: Vec<u64>,
    max_reconnect_attempts: u32,
}

impl Default for RemoteTerminalRuntime {
    fn default() -> Self {
        Self::new()
    }
}

impl RemoteTerminalRuntime {
    pub fn new() -> Self {
        Self {
            next_id: AtomicU64::new(1),
            sessions: Arc::new(Mutex::new(HashMap::new())),
            poll_wait_secs: DEFAULT_REMOTE_TERM_POLL_WAIT_SECS,
            retry_delays_ms: DEFAULT_REMOTE_TERM_RETRY_DELAYS_MS.to_vec(),
            max_reconnect_attempts: DEFAULT_REMOTE_TERM_MAX_RECONNECTS,
        }
    }

    #[cfg(test)]
    pub(super) fn with_timings(
        poll_wait_secs: u32,
        retry_delays_ms: Vec<u64>,
        max_reconnect_attempts: u32,
    ) -> Self {
        Self {
            next_id: AtomicU64::new(1),
            sessions: Arc::new(Mutex::new(HashMap::new())),
            poll_wait_secs,
            retry_delays_ms,
            max_reconnect_attempts,
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn open_session(
        &self,
        dev: PersistedAcpDevice,
        project: &str,
        worktree: Option<&str>,
        thread: Option<&str>,
        cols: Option<u16>,
        rows: Option<u16>,
        title_override: Option<&str>,
        on_update: Option<Arc<dyn Fn(RemoteTerminalSnapshotDto) + Send + Sync>>,
    ) -> Result<RemoteTerminalSnapshotDto, String> {
        let proj = validate_remote_project_id(project)?;
        {
            let mut guard = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
            if guard.len() >= MAX_REMOTE_TERMINAL_SESSIONS {
                guard.retain(|_, h| h.live.lock().unwrap_or_else(|e| e.into_inner()).running);
            }
            if guard.len() >= MAX_REMOTE_TERMINAL_SESSIONS {
                return Err(format!(
                    "Maximum number of concurrent remote terminal sessions ({MAX_REMOTE_TERMINAL_SESSIONS}) reached"
                ));
            }
        }

        let cols = cols
            .unwrap_or(REMOTE_TERMINAL_DEFAULT_COLS)
            .clamp(REMOTE_TERMINAL_MIN_COLS, REMOTE_TERMINAL_MAX_COLS);
        let rows = rows
            .unwrap_or(REMOTE_TERMINAL_DEFAULT_ROWS)
            .clamp(REMOTE_TERMINAL_MIN_ROWS, REMOTE_TERMINAL_MAX_ROWS);

        let clean_worktree = worktree
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        let clean_thread = thread
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);

        let mut body = serde_json::Map::new();
        body.insert("columns".to_owned(), json!(cols));
        body.insert("rows".to_owned(), json!(rows));
        if let Some(ref wt) = clean_worktree {
            body.insert("worktree".to_owned(), Value::String(wt.clone()));
        }
        if let Some(ref th) = clean_thread {
            body.insert("thread".to_owned(), Value::String(th.clone()));
        }

        let client = build_no_redirect_http_client(5, DEFAULT_ACTION_TIMEOUT_SECS)?;
        let open_url = endpoint_url(
            &dev.url,
            &format!("projects/{}/terminals", percent_encoded(proj)),
        );
        let (status, resp_body) = http_post_json_bounded(
            &client,
            &open_url,
            &dev.token,
            &Value::Object(body),
            DEFAULT_ACTION_TIMEOUT_SECS,
        )
        .await?;
        if status != 200 && status != 201 {
            let (code, msg) = extract_api_error_message(status, &resp_body);
            if status == 404 && matches!(code.as_str(), "no_terminals" | "not_found") {
                return Err(format!("no_terminals: {msg}"));
            }
            return Err(format!("{code}: {msg}"));
        }
        let parsed: Value = serde_json::from_slice(&resp_body)
            .map_err(|_| "Malformed JSON in remote terminal open response".to_owned())?;
        let remote_terminal_id = parsed
            .get("terminal")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| "Remote host returned no terminal id".to_owned())?
            .to_owned();

        let seq = self.next_id.fetch_add(1, Ordering::SeqCst);
        let session_id = format!("rpty-{seq}");
        let title = title_override
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| {
                if dev.name.trim().is_empty() {
                    proj.to_owned()
                } else {
                    format!("{} · {proj}", dev.name.trim())
                }
            });
        let cwd = clean_worktree.clone().unwrap_or_else(|| proj.to_owned());
        let term = Terminal::new(
            i32::from(cols),
            i32::from(rows),
            REMOTE_TERMINAL_SCROLLBACK_LIMIT,
        );

        let (writer_tx, mut writer_rx) =
            tauri::async_runtime::channel::<RemoteTerminalWriteOp>(256);
        let handle = Arc::new(RemoteTerminalHandle {
            session_id: session_id.clone(),
            remote_terminal_id: remote_terminal_id.clone(),
            device_id: dev.id.clone(),
            host_url: dev.url.clone(),
            host_token: dev.token.clone(),
            project: proj.to_owned(),
            worktree: clean_worktree,
            title,
            cwd,
            closed: Arc::new(AtomicBool::new(false)),
            wake: Arc::new((Mutex::new(false), Condvar::new())),
            live: Arc::new(Mutex::new(RemoteTerminalLiveState {
                status: "running".to_owned(),
                running: true,
                exit_code: None,
                reconnect_attempt: 0,
                error: None,
                error_code: None,
            })),
            terminal: Arc::new(Mutex::new(term)),
            writer_tx: Mutex::new(Some(writer_tx)),
            poll_task: Mutex::new(None),
            writer_task: Mutex::new(None),
        });

        // Dedicated FIFO input + resize writer task.
        let writer_handle = {
            let h = Arc::clone(&handle);
            tauri::async_runtime::spawn(async move {
                let Ok(write_client) =
                    build_no_redirect_http_client(5, DEFAULT_ACTION_TIMEOUT_SECS)
                else {
                    return;
                };
                let input_url = endpoint_url(
                    &h.host_url,
                    &format!("terminals/{}/input", percent_encoded(&h.remote_terminal_id)),
                );
                let resize_url = endpoint_url(
                    &h.host_url,
                    &format!(
                        "terminals/{}/resize",
                        percent_encoded(&h.remote_terminal_id)
                    ),
                );
                while let Some(op) = writer_rx.recv().await {
                    if h.closed.load(Ordering::SeqCst) {
                        break;
                    }
                    match op {
                        RemoteTerminalWriteOp::Input { bytes, reply } => {
                            let mut outcome: Result<(), String> = Ok(());
                            for chunk in bytes.chunks(MAX_TERMINAL_INPUT_BYTES) {
                                if h.closed.load(Ordering::SeqCst) {
                                    outcome = Err("Remote terminal session closed".to_owned());
                                    break;
                                }
                                let encoded = base64::encode(chunk);
                                let payload = json!({ "data": encoded });
                                let mut sent = false;
                                for attempt in 0..3_u32 {
                                    match http_post_json_bounded(
                                        &write_client,
                                        &input_url,
                                        &h.host_token,
                                        &payload,
                                        DEFAULT_ACTION_TIMEOUT_SECS,
                                    )
                                    .await
                                    {
                                        Ok((200..=299, _)) => {
                                            sent = true;
                                            break;
                                        }
                                        Ok((status, body)) if status >= 500 && attempt < 2 => {
                                            let _ = (status, body);
                                            if !sleep_interruptible(
                                                Arc::clone(&h.wake),
                                                Arc::clone(&h.closed),
                                                Duration::from_millis(250 * u64::from(attempt + 1)),
                                            )
                                            .await
                                            {
                                                outcome = Err(
                                                    "Remote terminal session closed".to_owned()
                                                );
                                                break;
                                            }
                                        }
                                        Ok((status, body)) => {
                                            let (code, msg) =
                                                extract_api_error_message(status, &body);
                                            outcome = Err(format!("{code}: {msg}"));
                                            break;
                                        }
                                        Err(err) if attempt < 2 => {
                                            let _ = err;
                                            if !sleep_interruptible(
                                                Arc::clone(&h.wake),
                                                Arc::clone(&h.closed),
                                                Duration::from_millis(250 * u64::from(attempt + 1)),
                                            )
                                            .await
                                            {
                                                outcome = Err(
                                                    "Remote terminal session closed".to_owned()
                                                );
                                                break;
                                            }
                                        }
                                        Err(err) => {
                                            outcome = Err(err);
                                            break;
                                        }
                                    }
                                }
                                if !sent {
                                    break;
                                }
                            }
                            if let Some(tx) = reply {
                                let _ = tx.send(outcome).await;
                            }
                        }
                        RemoteTerminalWriteOp::Resize { cols, rows, reply } => {
                            let payload = json!({ "columns": cols, "rows": rows });
                            let outcome = match http_post_json_bounded(
                                &write_client,
                                &resize_url,
                                &h.host_token,
                                &payload,
                                DEFAULT_ACTION_TIMEOUT_SECS,
                            )
                            .await
                            {
                                Ok((200..=299, _)) => Ok(()),
                                Ok((status, body)) => {
                                    let (code, msg) = extract_api_error_message(status, &body);
                                    Err(format!("{code}: {msg}"))
                                }
                                Err(err) => Err(err),
                            };
                            if let Some(tx) = reply {
                                let _ = tx.send(outcome).await;
                            }
                        }
                    }
                }
            })
        };

        // Long-polling output streaming + automatic reconnect task.
        let poll_wait_secs = self.poll_wait_secs;
        let retry_delays_ms = self.retry_delays_ms.clone();
        let max_reconnect_attempts = self.max_reconnect_attempts;
        let poll_handle = {
            let h = Arc::clone(&handle);
            tauri::async_runtime::spawn(async move {
                let poll_timeout = u64::from(poll_wait_secs) + 10;
                let Ok(poll_client) = build_no_redirect_http_client(5, poll_timeout) else {
                    return;
                };
                let mut next_offset: i64 = 0;
                let mut reconnect_attempts: u32 = 0;

                while !h.closed.load(Ordering::SeqCst) {
                    let out_url = endpoint_url(
                        &h.host_url,
                        &format!(
                            "terminals/{}/output?from={next_offset}&wait={poll_wait_secs}",
                            percent_encoded(&h.remote_terminal_id)
                        ),
                    );
                    match http_get_bounded(&poll_client, &out_url, &h.host_token, poll_timeout)
                        .await
                    {
                        Ok((200, body)) => {
                            if h.closed.load(Ordering::SeqCst) {
                                break;
                            }
                            let Ok(parsed) = serde_json::from_slice::<Value>(&body) else {
                                // Malformed response: treat as transient server glitch.
                                reconnect_attempts += 1;
                                if reconnect_attempts > max_reconnect_attempts {
                                    {
                                        let mut live =
                                            h.live.lock().unwrap_or_else(|e| e.into_inner());
                                        live.status = "disconnected".to_owned();
                                        live.running = false;
                                        live.error =
                                            Some("Invalid JSON in terminal output".to_owned());
                                        live.error_code = Some("bad_answer".to_owned());
                                    }
                                    if let Some(ref emit) = on_update {
                                        emit(h.snapshot());
                                    }
                                    break;
                                }
                                let delay_ms = retry_delays_ms
                                    .get((reconnect_attempts - 1) as usize)
                                    .or_else(|| retry_delays_ms.last())
                                    .copied()
                                    .unwrap_or(1_000);
                                if !sleep_interruptible(
                                    Arc::clone(&h.wake),
                                    Arc::clone(&h.closed),
                                    Duration::from_millis(delay_ms),
                                )
                                .await
                                {
                                    break;
                                }
                                continue;
                            };

                            let was_reconnecting = reconnect_attempts > 0;
                            reconnect_attempts = 0;

                            let b64 = parsed.get("data").and_then(Value::as_str).unwrap_or("");
                            let raw_bytes = if b64.is_empty() {
                                Vec::new()
                            } else {
                                base64::decode_lenient(b64.as_bytes())
                            };
                            if let Some(n) = parsed.get("next").and_then(Value::as_i64) {
                                next_offset = next_offset.max(n);
                            }
                            let exited = parsed
                                .get("exited")
                                .and_then(Value::as_bool)
                                .unwrap_or(false);
                            let exit_code = parsed
                                .get("exitCode")
                                .and_then(Value::as_i64)
                                .map(|c| c as i32);

                            let mut reply_bytes = Vec::new();
                            if !raw_bytes.is_empty() {
                                let mut term = h.terminal.lock().unwrap_or_else(|e| e.into_inner());
                                term.feed(&raw_bytes);
                                for ev in term.take_events() {
                                    if let TermEvent::Reply(r) = ev {
                                        reply_bytes.push(r);
                                    }
                                }
                            }
                            for reply in reply_bytes {
                                let tx_opt = h
                                    .writer_tx
                                    .lock()
                                    .unwrap_or_else(|e| e.into_inner())
                                    .clone();
                                if let Some(tx) = tx_opt {
                                    let _ = tx.try_send(RemoteTerminalWriteOp::Input {
                                        bytes: reply,
                                        reply: None,
                                    });
                                }
                            }

                            if exited {
                                {
                                    let mut live = h.live.lock().unwrap_or_else(|e| e.into_inner());
                                    live.status = "exited".to_owned();
                                    live.running = false;
                                    live.exit_code = exit_code.or(Some(0));
                                    live.reconnect_attempt = 0;
                                    live.error = None;
                                    live.error_code = None;
                                }
                                if let Some(ref emit) = on_update {
                                    emit(h.snapshot());
                                }
                                // Free the host's terminal slot now that all trailing bytes arrived.
                                if !h.closed.swap(true, Ordering::SeqCst) {
                                    delete_remote_terminal_best_effort(
                                        &h.host_url,
                                        &h.host_token,
                                        &h.remote_terminal_id,
                                        5,
                                    )
                                    .await;
                                }
                                break;
                            }

                            if was_reconnecting {
                                let mut live = h.live.lock().unwrap_or_else(|e| e.into_inner());
                                live.status = "running".to_owned();
                                live.running = true;
                                live.reconnect_attempt = 0;
                                live.error = None;
                                live.error_code = None;
                            }

                            if (!raw_bytes.is_empty() || was_reconnecting)
                                && let Some(ref emit) = on_update
                            {
                                emit(h.snapshot());
                            }
                        }
                        Ok((404, body)) => {
                            if h.closed.load(Ordering::SeqCst) {
                                break;
                            }
                            let (code, msg) = extract_api_error_message(404, &body);
                            {
                                let mut live = h.live.lock().unwrap_or_else(|e| e.into_inner());
                                live.status = "disconnected".to_owned();
                                live.running = false;
                                live.reconnect_attempt = 0;
                                live.error = Some(msg);
                                live.error_code = Some(code);
                            }
                            if let Some(ref emit) = on_update {
                                emit(h.snapshot());
                            }
                            break;
                        }
                        Ok((status, body)) if status == 401 || status == 403 => {
                            if h.closed.load(Ordering::SeqCst) {
                                break;
                            }
                            let (code, msg) = extract_api_error_message(status, &body);
                            {
                                let mut live = h.live.lock().unwrap_or_else(|e| e.into_inner());
                                live.status = "failed".to_owned();
                                live.running = false;
                                live.reconnect_attempt = 0;
                                live.error = Some(msg);
                                live.error_code = Some(code);
                            }
                            if let Some(ref emit) = on_update {
                                emit(h.snapshot());
                            }
                            break;
                        }
                        Ok((status, body)) if status >= 500 => {
                            if h.closed.load(Ordering::SeqCst) {
                                break;
                            }
                            let (code, msg) = extract_api_error_message(status, &body);
                            reconnect_attempts += 1;
                            if reconnect_attempts > max_reconnect_attempts {
                                {
                                    let mut live = h.live.lock().unwrap_or_else(|e| e.into_inner());
                                    live.status = "disconnected".to_owned();
                                    live.running = false;
                                    live.reconnect_attempt = reconnect_attempts;
                                    live.error = Some(msg);
                                    live.error_code = Some(code);
                                }
                                if let Some(ref emit) = on_update {
                                    emit(h.snapshot());
                                }
                                break;
                            }
                            {
                                let mut live = h.live.lock().unwrap_or_else(|e| e.into_inner());
                                live.status = "reconnecting".to_owned();
                                live.running = true;
                                live.reconnect_attempt = reconnect_attempts;
                                live.error = Some(msg);
                                live.error_code = Some(code);
                            }
                            if let Some(ref emit) = on_update {
                                emit(h.snapshot());
                            }
                            let delay_ms = retry_delays_ms
                                .get((reconnect_attempts - 1) as usize)
                                .or_else(|| retry_delays_ms.last())
                                .copied()
                                .unwrap_or(1_000);
                            if !sleep_interruptible(
                                Arc::clone(&h.wake),
                                Arc::clone(&h.closed),
                                Duration::from_millis(delay_ms),
                            )
                            .await
                            {
                                break;
                            }
                        }
                        Ok((status, body)) => {
                            if h.closed.load(Ordering::SeqCst) {
                                break;
                            }
                            let (code, msg) = extract_api_error_message(status, &body);
                            {
                                let mut live = h.live.lock().unwrap_or_else(|e| e.into_inner());
                                live.status = "failed".to_owned();
                                live.running = false;
                                live.error = Some(msg);
                                live.error_code = Some(code);
                            }
                            if let Some(ref emit) = on_update {
                                emit(h.snapshot());
                            }
                            break;
                        }
                        Err(err) => {
                            if h.closed.load(Ordering::SeqCst) {
                                break;
                            }
                            reconnect_attempts += 1;
                            if reconnect_attempts > max_reconnect_attempts {
                                {
                                    let mut live = h.live.lock().unwrap_or_else(|e| e.into_inner());
                                    live.status = "disconnected".to_owned();
                                    live.running = false;
                                    live.reconnect_attempt = reconnect_attempts;
                                    live.error = Some(err);
                                    live.error_code = Some("unreachable".to_owned());
                                }
                                if let Some(ref emit) = on_update {
                                    emit(h.snapshot());
                                }
                                break;
                            }
                            {
                                let mut live = h.live.lock().unwrap_or_else(|e| e.into_inner());
                                live.status = "reconnecting".to_owned();
                                live.running = true;
                                live.reconnect_attempt = reconnect_attempts;
                                live.error = Some(err);
                                live.error_code = Some("network".to_owned());
                            }
                            if let Some(ref emit) = on_update {
                                emit(h.snapshot());
                            }
                            let delay_ms = retry_delays_ms
                                .get((reconnect_attempts - 1) as usize)
                                .or_else(|| retry_delays_ms.last())
                                .copied()
                                .unwrap_or(1_000);
                            if !sleep_interruptible(
                                Arc::clone(&h.wake),
                                Arc::clone(&h.closed),
                                Duration::from_millis(delay_ms),
                            )
                            .await
                            {
                                break;
                            }
                        }
                    }
                }
            })
        };

        *handle.writer_task.lock().unwrap_or_else(|e| e.into_inner()) = Some(writer_handle);
        *handle.poll_task.lock().unwrap_or_else(|e| e.into_inner()) = Some(poll_handle);

        let snap = handle.snapshot();
        {
            let mut guard = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
            guard.insert(session_id, handle);
        }
        Ok(snap)
    }

    pub(crate) async fn send_input(
        &self,
        session_id: &str,
        data: Option<&str>,
        key_name: Option<&str>,
        modifiers: Option<&PtyKeyModifiersDto>,
        is_paste: bool,
    ) -> Result<(), String> {
        let handle = self.get_session(session_id)?;
        if handle.closed.load(Ordering::SeqCst) {
            return Err("Remote terminal session is closed".to_owned());
        }
        let bytes = if let Some(kname) = key_name.filter(|s| !s.is_empty()) {
            let term = handle.terminal.lock().unwrap_or_else(|e| e.into_inner());
            let modes = *term.modes();
            encode_dom_key_input(kname, data, modifiers, &modes)
        } else if let Some(raw) = data {
            if is_paste {
                let term = handle.terminal.lock().unwrap_or_else(|e| e.into_inner());
                encode_paste(raw, term.modes().bracketed_paste)
            } else {
                raw.as_bytes().to_vec()
            }
        } else {
            Vec::new()
        };
        if bytes.is_empty() {
            return Ok(());
        }
        let tx = handle
            .writer_tx
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
            .ok_or_else(|| "Remote terminal session is closed".to_owned())?;
        let (reply_tx, mut reply_rx) = tauri::async_runtime::channel::<Result<(), String>>(1);
        tx.send(RemoteTerminalWriteOp::Input {
            bytes,
            reply: Some(reply_tx),
        })
        .await
        .map_err(|_| "Remote terminal writer is closed".to_owned())?;
        reply_rx
            .recv()
            .await
            .unwrap_or(Err("Remote terminal session closed".to_owned()))
    }

    pub(crate) async fn resize_session(
        &self,
        session_id: &str,
        cols: u16,
        rows: u16,
    ) -> Result<RemoteTerminalSnapshotDto, String> {
        let handle = self.get_session(session_id)?;
        let cols = cols.clamp(REMOTE_TERMINAL_MIN_COLS, REMOTE_TERMINAL_MAX_COLS);
        let rows = rows.clamp(REMOTE_TERMINAL_MIN_ROWS, REMOTE_TERMINAL_MAX_ROWS);
        {
            let mut term = handle.terminal.lock().unwrap_or_else(|e| e.into_inner());
            term.resize(i32::from(cols), i32::from(rows));
        }
        let writer_tx = {
            handle
                .writer_tx
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone()
        };
        if !handle.closed.load(Ordering::SeqCst)
            && let Some(tx) = writer_tx
        {
            let (reply_tx, mut reply_rx) = tauri::async_runtime::channel::<Result<(), String>>(1);
            if tx
                .send(RemoteTerminalWriteOp::Resize {
                    cols,
                    rows,
                    reply: Some(reply_tx),
                })
                .await
                .is_ok()
            {
                let _ = reply_rx.recv().await;
            }
        }
        Ok(handle.snapshot())
    }

    pub(crate) fn snapshot(&self, session_id: &str) -> Result<RemoteTerminalSnapshotDto, String> {
        let handle = self.get_session(session_id)?;
        Ok(handle.snapshot())
    }

    pub(crate) async fn close_session(&self, session_id: &str) -> bool {
        let removed = {
            let mut guard = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
            guard.remove(session_id)
        };
        let Some(handle) = removed else {
            return false;
        };
        let needs_remote_delete = handle.stop_local_tasks();
        if needs_remote_delete {
            delete_remote_terminal_best_effort(
                &handle.host_url,
                &handle.host_token,
                &handle.remote_terminal_id,
                5,
            )
            .await;
        }
        true
    }

    /// Stops every open remote PTY session and best-effort sends `DELETE` to each host so no
    /// remote shell is orphaned when the app exits.
    pub fn close_all(&self) {
        let handles: Vec<Arc<RemoteTerminalHandle>> = {
            let mut guard = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
            guard.drain().map(|(_, h)| h).collect()
        };
        let mut to_delete: Vec<(String, String, String)> = Vec::new();
        for handle in handles {
            if handle.stop_local_tasks() {
                to_delete.push((
                    handle.host_url.clone(),
                    handle.host_token.clone(),
                    handle.remote_terminal_id.clone(),
                ));
            }
        }
        if to_delete.is_empty() {
            return;
        }
        let join = std::thread::spawn(move || {
            tauri::async_runtime::block_on(async move {
                let mut tasks = Vec::with_capacity(to_delete.len());
                for (url, token, tid) in to_delete {
                    tasks.push(tauri::async_runtime::spawn(async move {
                        delete_remote_terminal_best_effort(&url, &token, &tid, 2).await;
                    }));
                }
                for task in tasks {
                    let _ = task.await;
                }
            });
        });
        let _ = join.join();
    }

    fn get_session(&self, session_id: &str) -> Result<Arc<RemoteTerminalHandle>, String> {
        let guard = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        guard
            .get(session_id)
            .cloned()
            .ok_or_else(|| format!("ENOENT: remote terminal session not found: {session_id}"))
    }
}

impl Drop for RemoteTerminalRuntime {
    fn drop(&mut self) {
        self.close_all();
    }
}

/// Opens a live remote PTY terminal session on a paired host (`POST /acp/v1/projects/<id>/terminals`)
/// and streams decoded `brulion-term` screen snapshots over `brulion://remote-terminal-output`.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn acp_remote_terminal_open<R: Runtime>(
    app: AppHandle<R>,
    device_id: String,
    project: String,
    worktree: Option<String>,
    thread: Option<String>,
    cols: Option<u16>,
    rows: Option<u16>,
    title: Option<String>,
) -> Result<RemoteTerminalSnapshotDto, String> {
    let dev = find_remote_terminal_host(&app, &device_id)?;
    let runtime = app.state::<RemoteTerminalRuntime>();
    let emit_app = app.clone();
    let on_update: Arc<dyn Fn(RemoteTerminalSnapshotDto) + Send + Sync> = Arc::new(move |snap| {
        let _ = emit_app.emit(EVENT_REMOTE_TERMINAL_OUTPUT, snap);
    });
    runtime
        .open_session(
            dev,
            &project,
            worktree.as_deref(),
            thread.as_deref(),
            cols,
            rows,
            title.as_deref(),
            Some(on_update),
        )
        .await
}

/// Sends keyboard input, paste, or raw UTF-8 text to a live remote PTY session in FIFO order.
#[tauri::command]
pub async fn acp_remote_terminal_input<R: Runtime>(
    app: AppHandle<R>,
    session_id: String,
    data: Option<String>,
    key_name: Option<String>,
    modifiers: Option<PtyKeyModifiersDto>,
    is_paste: Option<bool>,
) -> Result<CodeOkDto, String> {
    let runtime = app.state::<RemoteTerminalRuntime>();
    runtime
        .send_input(
            &session_id,
            data.as_deref(),
            key_name.as_deref(),
            modifiers.as_ref(),
            is_paste.unwrap_or(false),
        )
        .await?;
    Ok(CodeOkDto { ok: true })
}

/// Resizes a live remote PTY session locally and on the paired host.
#[tauri::command]
pub async fn acp_remote_terminal_resize<R: Runtime>(
    app: AppHandle<R>,
    session_id: String,
    cols: u16,
    rows: u16,
) -> Result<RemoteTerminalSnapshotDto, String> {
    let runtime = app.state::<RemoteTerminalRuntime>();
    runtime.resize_session(&session_id, cols, rows).await
}

/// Returns the current screen snapshot and status of a live remote PTY session.
#[tauri::command]
pub fn acp_remote_terminal_snapshot<R: Runtime>(
    app: AppHandle<R>,
    session_id: String,
) -> Result<RemoteTerminalSnapshotDto, String> {
    let runtime = app.state::<RemoteTerminalRuntime>();
    runtime.snapshot(&session_id)
}

/// Stops streaming and closes a remote PTY session on the paired host (`DELETE /acp/v1/terminals/<t>`).
#[tauri::command]
pub async fn acp_remote_terminal_close<R: Runtime>(
    app: AppHandle<R>,
    session_id: String,
) -> Result<CodeOkDto, String> {
    let runtime = app.state::<RemoteTerminalRuntime>();
    let _ = runtime.close_session(&session_id).await;
    Ok(CodeOkDto { ok: true })
}
