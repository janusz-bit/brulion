//! Shared live state, grant registry, event/change logs, UI round-trip bridge, and `IpcRuntime`.

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use brulion_ipc::Platform;
#[cfg(all(unix, not(any(target_os = "android", target_os = "ios"))))]
use brulion_ipc::parse_message;
use brulion_ipc::protocol::{CONTROL_PROTOCOL_VERSION, control_key_for};
use brulion_ipc::server::GrantScope;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, Runtime};

#[cfg(all(unix, not(any(target_os = "android", target_os = "ios"))))]
use super::app_message::handle_app_message;
#[cfg(any(
    all(unix, not(any(target_os = "android", target_os = "ios"))),
    windows,
    test,
    feature = "e2e"
))]
use super::pump::ControlPump;
#[cfg(windows)]
use super::transport::LoopbackShareControl;
#[cfg(windows)]
use super::windows_pipe;
use super::{
    CHAT_NOTIFY_MAX_PER_HOUR, CHAT_NOTIFY_WINDOW, IPC_UI_REQUEST_EVENT, MAX_CHANGE_LOG,
    MAX_EVENT_LOG, MAX_PENDING_ACTIONS,
};

// ---------------------------------------------------------------------------
// Shared Live State & UI Round-Trip Bridge
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UiLiveState {
    pub destination: String,
    pub page_id: String,
    pub page_title: String,
    pub focused: bool,
    #[serde(default)]
    pub side_panel: Option<bool>,
    #[serde(default)]
    pub width: Option<i64>,
    #[serde(default)]
    pub height: Option<i64>,
    #[serde(default)]
    pub touch: Option<bool>,
    #[serde(default)]
    pub date: Option<String>,
    #[serde(default)]
    pub tag: Option<String>,
    #[serde(default)]
    pub extension_id: Option<String>,
    #[serde(default)]
    pub view_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IpcUiRequestPayload {
    pub req_id: u64,
    pub method: String,
    pub params: serde_json::Value,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IpcUiReplyPayload {
    pub req_id: u64,
    pub ok: bool,
    #[serde(default)]
    pub result: serde_json::Value,
    #[serde(default)]
    pub error_code: Option<String>,
    #[serde(default)]
    pub error_message: Option<String>,
    /// The error's `details` (the item, the selector, the parameter at fault).
    #[serde(default)]
    pub error_details: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IpcStatusDto {
    pub enabled: bool,
    pub running: bool,
    pub started_by_flag: bool,
    pub instance_key: String,
    pub socket_path: String,
    pub platform: String,
    pub protocol_version: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct ChangeRecord {
    pub(super) id: u64,
    pub(super) at: String,
    pub(super) method: String,
    pub(super) kind: String,
    pub(super) client: String,
    pub(super) who: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) key: Option<String>,
    pub(super) before: serde_json::Value,
    pub(super) after: serde_json::Value,
}

fn change_kind_for(method: &str) -> &'static str {
    match method {
        "set" => "setting",
        "theme" => "theme",
        "load" => "extension",
        "setProperty" => "property",
        _ => "other",
    }
}

pub(super) fn effective_who(client: &str) -> String {
    let trimmed = client.trim();
    if trimmed.is_empty() {
        "agent".to_owned()
    } else {
        trimmed.to_owned()
    }
}

pub(super) enum GrantCommand {
    Add {
        client: String,
        scope: GrantScope,
        reply: mpsc::Sender<Result<(String, String), String>>,
    },
    Revoke {
        token: String,
    },
}

pub(crate) struct IpcShared {
    pub(super) enabled: AtomicBool,
    pub(super) running: AtomicBool,
    started_by_flag: AtomicBool,
    stop_requested: AtomicBool,
    pub(super) active_grants: AtomicUsize,
    pub(super) next_ui_req_id: AtomicU64,
    next_change_id: AtomicU64,
    next_event_id: AtomicU64,
    last_event_id: AtomicU64,
    instance_key: Mutex<String>,
    socket_path: Mutex<String>,
    pub(super) last_error: Mutex<Option<String>>,
    pub(super) ui_state: Mutex<UiLiveState>,
    /// The window's answers not yet taken by the control loop.
    pub(super) ui_replies: Mutex<Vec<IpcUiReplyPayload>>,
    /// Direct synchronous UI round-trip waiters (e.g. `brulion.app` bridge calls that run even
    /// when the remote-control socket loop is disabled or blocked inside `eval`).
    direct_ui_waiters: Mutex<HashMap<u64, mpsc::Sender<IpcUiReplyPayload>>>,
    /// Scoped grant requests queued for the control transport (`acp serve`, etc.).
    pub(super) grant_commands: Mutex<Vec<GrantCommand>>,
    events: Mutex<VecDeque<serde_json::Value>>,
    pub(super) changes: Mutex<VecDeque<ChangeRecord>>,
    pub(super) live_theme_tokens: Mutex<Option<(String, serde_json::Value)>>,
    /// The shell's `open` and `navigate` the page has not taken yet (`ipc_take_pending_actions`).
    pub(super) pending_actions: Mutex<PendingActions>,
    /// Sliding 1-hour notification timestamps per conversation/client bucket (`chatNotify`).
    chat_notify_history: Mutex<HashMap<String, VecDeque<Instant>>>,
    /// What the app was when a test harness first reset it ([`POOL_RESET_COMMAND`]): what each
    /// later reset gives back.
    pub(super) pool_baseline: Mutex<Option<PoolBaseline>>,
    /// How often the page asked for what the app kept for it (`ipc_take_pending_actions`): it does
    /// so once a page has loaded and its notebook is open, which a reset waits for.
    pub(super) page_loads: AtomicU64,
    /// The number of the last reload a reset asked for.
    pub(super) pool_epoch: AtomicU64,
}

/// The app as it was when it first started for a test harness that resets it: the settings, and
/// today's journal of the notebook it made for itself (the welcome note a first start writes).
#[derive(Clone, Debug)]
pub(super) struct PoolBaseline {
    pub(super) settings: serde_json::Value,
    /// The desktop settings (the window's, the tray's, "onboarding completed": `desktop_get_settings`).
    pub(super) desktop: serde_json::Value,
    pub(super) welcome: Option<String>,
}

/// The shell's `open` and `navigate` as they were emitted, kept for a page that was not
/// listening yet: an event emitted to no listener is lost, while the client was answered `ok`.
#[derive(Debug, Default)]
pub(super) struct PendingActions {
    /// The number the last kept action got (`seq`: 1, 2, … in the order they were emitted).
    pub(super) last_seq: u64,
    pub(super) actions: VecDeque<serde_json::Value>,
}

impl IpcShared {
    pub(super) fn new(instance_key: String, socket_path: String, started_by_flag: bool) -> Self {
        Self {
            enabled: AtomicBool::new(started_by_flag),
            running: AtomicBool::new(false),
            started_by_flag: AtomicBool::new(started_by_flag),
            stop_requested: AtomicBool::new(false),
            active_grants: AtomicUsize::new(0),
            next_ui_req_id: AtomicU64::new(1),
            next_change_id: AtomicU64::new(1),
            next_event_id: AtomicU64::new(1),
            last_event_id: AtomicU64::new(0),
            instance_key: Mutex::new(instance_key),
            socket_path: Mutex::new(socket_path),
            last_error: Mutex::new(None),
            ui_state: Mutex::new(UiLiveState {
                destination: "journal".to_owned(),
                ..UiLiveState::default()
            }),
            ui_replies: Mutex::new(Vec::new()),
            direct_ui_waiters: Mutex::new(HashMap::new()),
            grant_commands: Mutex::new(Vec::new()),
            events: Mutex::new(VecDeque::with_capacity(MAX_EVENT_LOG)),
            changes: Mutex::new(VecDeque::with_capacity(MAX_CHANGE_LOG)),
            live_theme_tokens: Mutex::new(None),
            pending_actions: Mutex::new(PendingActions::default()),
            chat_notify_history: Mutex::new(HashMap::new()),
            pool_baseline: Mutex::new(None),
            page_loads: AtomicU64::new(0),
            pool_epoch: AtomicU64::new(0),
        }
    }

    /// Keeps `payload` (an `open` or `navigate` for the page) until the page takes it and gives it
    /// its number, `seq`: what is returned is what to emit, so that a page that hears the action
    /// and later takes the kept ones acts on it once.
    pub(super) fn keep_action(&self, mut payload: serde_json::Value) -> serde_json::Value {
        let mut kept = self
            .pending_actions
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        kept.last_seq += 1;
        if let Some(object) = payload.as_object_mut() {
            object.insert("seq".to_owned(), serde_json::Value::from(kept.last_seq));
        }
        if kept.actions.len() >= MAX_PENDING_ACTIONS {
            kept.actions.pop_front();
        }
        kept.actions.push_back(payload.clone());
        payload
    }

    /// The kept `open` and `navigate`, oldest first; the list is empty afterwards.
    pub(super) fn take_pending_actions(&self) -> Vec<serde_json::Value> {
        self.page_loads.fetch_add(1, Ordering::SeqCst);
        let mut kept = self
            .pending_actions
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        kept.actions.drain(..).collect()
    }

    pub(super) fn record_event(&self, kind: &str, detail: serde_json::Value) -> u64 {
        let mut q = self.events.lock().unwrap_or_else(|e| e.into_inner());
        let id = self.next_event_id.fetch_add(1, Ordering::SeqCst);
        let ts = jiff::Timestamp::now().to_string();
        if q.len() >= MAX_EVENT_LOG {
            q.pop_front();
        }
        q.push_back(serde_json::json!({
            "id": id,
            "type": kind,
            "event": kind,
            "at": ts,
            "timestamp": ts,
            "detail": detail,
        }));
        self.last_event_id.store(id, Ordering::SeqCst);
        id
    }

    pub(super) fn last_event_id(&self) -> u64 {
        self.last_event_id.load(Ordering::SeqCst)
    }

    pub(super) fn events_since(&self, since: Option<u64>) -> serde_json::Value {
        let q = self.events.lock().unwrap_or_else(|e| e.into_inner());
        let first = q
            .front()
            .and_then(|ev| ev.get("id").and_then(serde_json::Value::as_u64))
            .unwrap_or(0);
        let last = self.last_event_id.load(Ordering::SeqCst);
        let list: Vec<serde_json::Value> = match since {
            Some(s) => q
                .iter()
                .filter(|ev| {
                    ev.get("id")
                        .and_then(serde_json::Value::as_u64)
                        .unwrap_or(0)
                        > s
                })
                .cloned()
                .collect(),
            None => q.iter().cloned().collect(),
        };
        let next = list
            .last()
            .and_then(|ev| ev.get("id").and_then(serde_json::Value::as_u64))
            .unwrap_or(last);
        serde_json::json!({
            "events": list,
            "next": next,
            "first": first,
        })
    }

    pub(super) fn record_change(
        &self,
        method: &str,
        client: &str,
        key: Option<String>,
        before: serde_json::Value,
        after: serde_json::Value,
    ) -> u64 {
        let id = self.next_change_id.fetch_add(1, Ordering::Relaxed);
        let who = effective_who(client);
        let mut q = self.changes.lock().unwrap_or_else(|e| e.into_inner());
        if q.len() >= MAX_CHANGE_LOG {
            q.pop_front();
        }
        q.push_back(ChangeRecord {
            id,
            at: jiff::Timestamp::now().to_string(),
            method: method.to_owned(),
            kind: change_kind_for(method).to_owned(),
            client: client.to_owned(),
            who,
            key,
            before,
            after,
        });
        id
    }

    pub(super) fn changes_snapshot(&self) -> serde_json::Value {
        let q = self.changes.lock().unwrap_or_else(|e| e.into_inner());
        let list: Vec<ChangeRecord> = q.iter().cloned().collect();
        let mut counts: std::collections::BTreeMap<String, usize> =
            std::collections::BTreeMap::new();
        for rec in &list {
            *counts.entry(rec.who.clone()).or_insert(0) += 1;
        }
        let clients: Vec<serde_json::Value> = counts
            .into_iter()
            .map(
                |(who, changes)| serde_json::json!({ "who": who, "name": who, "changes": changes }),
            )
            .collect();
        let revision = self
            .next_change_id
            .load(Ordering::Relaxed)
            .saturating_sub(1);
        serde_json::json!({
            "changes": list,
            "clients": clients,
            "revision": revision,
        })
    }

    /// Checks and records one `chatNotify` send for `bucket` (`Ok(())` when allowed, or
    /// `Err(retry_after_ms)` when the 10/hour limit is reached).
    pub(super) fn check_chat_notify_rate_limit(
        &self,
        bucket: &str,
        now: Instant,
    ) -> Result<(), u64> {
        let mut map = self
            .chat_notify_history
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let entry = map.entry(bucket.to_owned()).or_default();
        while let Some(&oldest) = entry.front() {
            if now.saturating_duration_since(oldest) >= CHAT_NOTIFY_WINDOW {
                entry.pop_front();
            } else {
                break;
            }
        }
        if entry.len() >= CHAT_NOTIFY_MAX_PER_HOUR {
            let oldest = *entry.front().unwrap_or(&now);
            let elapsed = now.saturating_duration_since(oldest);
            let remaining = CHAT_NOTIFY_WINDOW.saturating_sub(elapsed);
            let ms = u64::try_from(remaining.as_millis())
                .unwrap_or(u64::MAX)
                .max(1);
            return Err(ms);
        }
        entry.push_back(now);
        Ok(())
    }
}

/// Managed Tauri IPC runtime handle.
#[derive(Clone)]
pub struct IpcRuntime {
    pub(super) shared: Arc<IpcShared>,
}

impl std::fmt::Debug for IpcRuntime {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("IpcRuntime")
            .field("enabled", &self.shared.enabled.load(Ordering::Relaxed))
            .field("running", &self.shared.running.load(Ordering::Relaxed))
            .finish()
    }
}

/// Computes the single-instance key and control socket/pipe key matching `brulion-cli` for an
/// explicit `platform`, environment lookup, and profile name.
pub fn compute_keys_from_env(
    platform: Platform,
    get: impl Fn(&str) -> Option<String>,
    profile: &str,
) -> (String, String) {
    let instance_key = brulion_ipc::instance::single_instance_key(platform, get, profile);
    let raw_control = control_key_for(&instance_key);
    let control_key = if platform == Platform::Windows {
        brulion_ipc::windows_transport::pipe_path_for_key(&raw_control)
    } else {
        raw_control
    };
    (instance_key, control_key)
}

/// Computes the single-instance key and control socket/pipe key matching `brulion-cli`.
pub fn compute_keys(app_data_dir: &str) -> (String, String) {
    let instance_key = if let Ok(named) = std::env::var(brulion_ipc::client::INSTANCE_VARIABLE)
        && !named.trim().is_empty()
    {
        named.trim().to_owned()
    } else {
        let runtime = brulion_ipc::instance::runtime_folder();
        brulion_ipc::instance::key_for(app_data_dir, &runtime)
    };
    let raw_control = control_key_for(&instance_key);
    #[cfg(windows)]
    let control_key = brulion_ipc::windows_transport::pipe_path_for_key(&raw_control);
    #[cfg(not(windows))]
    let control_key = raw_control;
    (instance_key, control_key)
}

impl IpcRuntime {
    pub fn new(app_data_dir: &str, started_by_flag: bool) -> Self {
        let (instance_key, control_key) = compute_keys(app_data_dir);
        Self {
            shared: Arc::new(IpcShared::new(instance_key, control_key, started_by_flag)),
        }
    }

    pub fn status(&self) -> IpcStatusDto {
        IpcStatusDto {
            enabled: self.shared.enabled.load(Ordering::Relaxed),
            running: self.shared.running.load(Ordering::Relaxed),
            started_by_flag: self.shared.started_by_flag.load(Ordering::Relaxed),
            instance_key: self
                .shared
                .instance_key
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone(),
            socket_path: self
                .shared
                .socket_path
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone(),
            platform: std::env::consts::OS.to_owned(),
            protocol_version: CONTROL_PROTOCOL_VERSION,
            error: self
                .shared
                .last_error
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone(),
        }
    }

    /// Starts the single-instance & remote-control listener thread on Unix desktop.
    pub fn start_if_desktop<R: Runtime>(&self, app: AppHandle<R>, initial_enabled: bool) {
        let effective = initial_enabled || self.shared.started_by_flag.load(Ordering::Relaxed);
        self.shared.enabled.store(effective, Ordering::Relaxed);
        #[cfg(all(unix, not(any(target_os = "android", target_os = "ios"))))]
        self.spawn_unix_loop(app);
        #[cfg(windows)]
        self.spawn_windows_loop(app);
        #[cfg(all(
            feature = "e2e",
            not(any(all(unix, not(any(target_os = "android", target_os = "ios"))), windows))
        ))]
        self.spawn_e2e_loop(app);
        #[cfg(not(any(
            all(unix, not(any(target_os = "android", target_os = "ios"))),
            windows,
            feature = "e2e"
        )))]
        let _ = app;
    }

    /// Serves the remote-control protocol on Windows:
    /// 1. [`windows_pipe::WindowsPipeControl`] (`\\.\pipe\brulion-<hash>-control`, `is_main() == true`)
    ///    when remote control is enabled via Settings or `--remote-control`, matching
    ///    `brulion-cli app …`'s [`brulion_ipc::windows_transport::ControlClient`].
    /// 2. [`LoopbackShareControl`] (`tcp://127.0.0.1:<port>`, `issues_grants() == true`), listening
    ///    only while a scoped agent-sharing grant is active.
    /// 3. Optional `crate::e2e_control::TcpControl` in `e2e` test builds.
    #[cfg(windows)]
    fn spawn_windows_loop<R: Runtime>(&self, app: AppHandle<R>) {
        let shared = Arc::clone(&self.shared);
        let _ = std::thread::Builder::new()
            .name("brulion-ipc-srv".to_owned())
            .spawn(move || {
                let control_key = shared
                    .socket_path
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .clone();
                let mut pump = ControlPump::new();
                pump.add(Box::new(windows_pipe::WindowsPipeControl::new(control_key)));
                pump.add(Box::new(LoopbackShareControl::new()));
                #[cfg(feature = "e2e")]
                if let Some(port) = crate::e2e_control::TcpControl::from_environment() {
                    pump.add(Box::new(port));
                }
                while !shared.stop_requested.load(Ordering::Relaxed) {
                    pump.tick(&app, &shared);
                    std::thread::sleep(Duration::from_millis(15));
                }
                pump.close(&shared);
            });
    }

    /// Where the app has no control transport of its own (Android), a build for the end-to-end
    /// tests still serves the control protocol on its loopback port (`crate::e2e_control`).
    #[cfg(all(
        feature = "e2e",
        not(any(all(unix, not(any(target_os = "android", target_os = "ios"))), windows))
    ))]
    fn spawn_e2e_loop<R: Runtime>(&self, app: AppHandle<R>) {
        let Some(port) = crate::e2e_control::TcpControl::from_environment() else {
            return;
        };
        let shared = Arc::clone(&self.shared);
        let _ = std::thread::Builder::new()
            .name("brulion-e2e-control".to_owned())
            .spawn(move || {
                let mut pump = ControlPump::new();
                pump.add(Box::new(port));
                while !shared.stop_requested.load(Ordering::Relaxed) {
                    pump.tick(&app, &shared);
                    std::thread::sleep(Duration::from_millis(15));
                }
                pump.close(&shared);
            });
    }

    pub fn set_enabled<R: Runtime>(&self, _app: AppHandle<R>, enabled: bool) {
        self.shared.enabled.store(enabled, Ordering::Relaxed);
    }

    /// Issues a scoped [`GrantScope::Share`] token on the local control transport and returns
    /// `(address, token)` for `brulion-cli acp serve` (`BRULION_APP_SOCKET`,
    /// `BRULION_APP_SHARE_TOKEN`). On Unix the address is the control socket's path (the socket
    /// started in closed/grant-only mode if general remote control is disabled); on Windows it
    /// is [`LOOPBACK_SHARE_SCHEME`]`127.0.0.1:<port>` of [`LoopbackShareControl`], which
    /// answers the holders of a share grant alone. Either way the grant lasts until
    /// [`IpcRuntime::revoke_share_grant`], and the transport stops listening once no grant is
    /// left (unless the remote control's setting keeps the Unix socket open).
    pub fn issue_share_grant(&self, client: &str) -> Option<(String, String)> {
        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        {
            self.shared.active_grants.fetch_add(1, Ordering::SeqCst);
            let (tx, rx) = mpsc::channel();
            {
                let mut cmds = self
                    .shared
                    .grant_commands
                    .lock()
                    .unwrap_or_else(|e| e.into_inner());
                cmds.push(GrantCommand::Add {
                    client: client.to_owned(),
                    scope: GrantScope::Share,
                    reply: tx,
                });
            }
            match rx.recv_timeout(Duration::from_secs(2)) {
                Ok(Ok(pair)) => Some(pair),
                _ => {
                    let _ = self.shared.active_grants.try_update(
                        Ordering::SeqCst,
                        Ordering::SeqCst,
                        |n| Some(n.saturating_sub(1)),
                    );
                    None
                }
            }
        }
        #[cfg(any(target_os = "android", target_os = "ios"))]
        {
            let _ = client;
            None
        }
    }

    /// Revokes a previously issued share grant and drops the grant-only socket reference.
    pub fn revoke_share_grant(&self, token: &str) {
        let trimmed = token.trim();
        if trimmed.is_empty() {
            return;
        }
        let _ = self
            .shared
            .active_grants
            .try_update(Ordering::SeqCst, Ordering::SeqCst, |n| {
                Some(n.saturating_sub(1))
            });
        let mut cmds = self
            .shared
            .grant_commands
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        cmds.push(GrantCommand::Revoke {
            token: trimmed.to_owned(),
        });
    }

    /// The shell's `open` and `navigate` the page has not taken yet, oldest first, each with its
    /// `seq`; they are no longer kept afterwards.
    pub fn take_pending_actions(&self) -> Vec<serde_json::Value> {
        self.shared.take_pending_actions()
    }

    pub fn report_ui_state(&self, state: UiLiveState) {
        let mut guard = self
            .shared
            .ui_state
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        guard.destination = state.destination;
        guard.page_id = state.page_id;
        guard.page_title = state.page_title;
        guard.focused = state.focused;
        if state.side_panel.is_some() {
            guard.side_panel = state.side_panel;
        }
        if state.width.is_some() {
            guard.width = state.width;
        }
        if state.height.is_some() {
            guard.height = state.height;
        }
        if state.touch.is_some() {
            guard.touch = state.touch;
        }
        if state.date.is_some() {
            guard.date = state.date;
        }
        if state.tag.is_some() {
            guard.tag = state.tag;
        }
        if state.extension_id.is_some() {
            guard.extension_id = state.extension_id;
        }
        if state.view_id.is_some() {
            guard.view_id = state.view_id;
        }
    }

    pub(crate) fn snapshot_ui_state(&self) -> UiLiveState {
        self.shared
            .ui_state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// Sends one internal UI request (`uiState`, `waitFor`, `settle`) directly to the window and
    /// waits for its `ipc_ui_reply`, without needing the remote-control socket pump to be idle.
    pub(crate) fn request_ui_blocking<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        method: &str,
        params: serde_json::Value,
        timeout: Duration,
    ) -> Result<serde_json::Value, String> {
        let req_id = self.shared.next_ui_req_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = mpsc::channel();
        {
            let mut waiters = self
                .shared
                .direct_ui_waiters
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            waiters.insert(req_id, tx);
        }
        let payload = IpcUiRequestPayload {
            req_id,
            method: method.to_owned(),
            params,
        };
        if let Err(err) = app.emit(IPC_UI_REQUEST_EVENT, &payload) {
            self.shared
                .direct_ui_waiters
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&req_id);
            return Err(format!("The window cannot be reached: {err}"));
        }
        let reply = if app.get_webview_window(crate::tray::MAIN_WINDOW).is_some() {
            rx.recv_timeout(timeout).ok()
        } else {
            // In headless/mock tests without a real WebView window, a test listener answers
            // synchronously inside `app.emit`; avoid blocking when no listener exists.
            rx.try_recv().ok()
        };
        self.shared
            .direct_ui_waiters
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&req_id);
        match reply {
            Some(a) if a.ok => Ok(a.result),
            Some(a) => Err(a
                .error_message
                .unwrap_or_else(|| format!("Window request `{method}` failed"))),
            None => Err(format!("The window did not answer `{method}` in time")),
        }
    }

    /// An answer of the window: direct waiters take theirs immediately; otherwise the control loop
    /// takes it on its next turn (and drops one nobody waits for).
    pub fn deliver_ui_reply(&self, reply: IpcUiReplyPayload) {
        if let Some(tx) = self
            .shared
            .direct_ui_waiters
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&reply.req_id)
        {
            let _ = tx.send(reply);
            return;
        }
        let mut replies = self
            .shared
            .ui_replies
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        // Without a loop (a platform with no control transport) nothing takes them: never grow.
        if replies.len() >= 256 {
            replies.clear();
        }
        replies.push(reply);
    }

    #[cfg(all(unix, not(any(target_os = "android", target_os = "ios"))))]
    fn spawn_unix_loop<R: Runtime>(&self, app: AppHandle<R>) {
        use brulion_ipc::transport::{SingleInstance, SingleInstanceEvent};

        let shared = Arc::clone(&self.shared);
        let _ = std::thread::Builder::new()
            .name("brulion-ipc-srv".to_owned())
            .spawn(move || {
                let instance_key = shared
                    .instance_key
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .clone();
                let control_key = shared
                    .socket_path
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .clone();

                let mut single = SingleInstance::new(&instance_key);
                let _ = single.listen();

                let mut pump = ControlPump::with_socket(control_key);
                #[cfg(feature = "e2e")]
                if let Some(port) = crate::e2e_control::TcpControl::from_environment() {
                    pump.add(Box::new(port));
                }

                while !shared.stop_requested.load(Ordering::Relaxed) {
                    // Single-instance messages (`app open | today | capture`, `uri open`).
                    if single.is_listening() {
                        for ev in single.poll() {
                            if let SingleInstanceEvent::Message(raw) = ev
                                && let Some(msg) = parse_message(&raw)
                            {
                                handle_app_message(&app, &shared, &msg);
                            }
                        }
                    }
                    pump.tick(&app, &shared);
                    std::thread::sleep(Duration::from_millis(15));
                }

                pump.close(&shared);
            });
    }
}
