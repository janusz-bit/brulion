//! GUI↔CLI IPC server backed by [`brulion_ipc`].
//!
//! Exposes both:
//! 1. The single-instance socket (`brulion-ipc::transport::SingleInstance` on Unix) so
//!    `brulion-cli app open|today|capture`, `brulion-cli uri open`, and `brulion-cli info`
//!    detect and address the running Tauri desktop app.
//! 2. The remote-control JSON-lines transport (`brulion-ipc::transport::ControlSocketServer` on
//!    Unix; `WindowsPipeControl` over `\\.\pipe\...` derived via
//!    `brulion_ipc::windows_transport::pipe_path_for_key` on Windows) answering all `brulion-ipc`
//!    `app.*` control methods:
//!    - Direct Rust-backed commands (`hello`, `state`, `navigate`, `open`, `commands`, `command`,
//!      `capture`, `quit`, `settings`, `set`, `theme`, `extensions`, `load`, `unload`, `reload`,
//!      `eval`, `console`, `contributions`, `events`, `changes`, `revert`, `chats`, `chatRead`,
//!      `chatStart`, `chatSend`, `chatOption`, `chatResume`, `chatWait`, `chatStop`,
//!      `chatPartners`, `chatLive`, `chatSchedules`, `chatScheduleAdd`, `chatScheduleSet`,
//!      `chatScheduleRemove`, `chatScheduleRun`, `chatRequestSecret`, `chatNotify`, `chatAnswer`,
//!      `chatHook`).
//!    - The window's commands ([`UI_CONTROL_METHODS`]: `find`, `click`, `longPress`,
//!      `doubleClick`, `drag`, `scroll`, `type`, `paste`, `key`, `waitFor`, `inspect`,
//!      `setProperty`),
//!      passed to the frontend under the same names as an [`IPC_UI_REQUEST_EVENT`]
//!      (`web/src/shell/ipcDomBridge.ts`) and answered when its `ipc_ui_reply` comes — the socket
//!      keeps serving meanwhile (a long `waitFor` does not hold up a `state`).
//!    - `screenshot`: the WebView's own picture ([`crate::webview_capture`]) once the page
//!      settled, written as a PNG; `state`: what the shell knows plus what the window shows.

#![forbid(unsafe_code)]
#![cfg_attr(
    not(all(unix, not(any(target_os = "android", target_os = "ios")))),
    allow(dead_code, unused_imports)
)]

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, mpsc};
use std::time::{Duration, Instant};

use brulion_app_shell::{
    AppSettingsPatch, NotificationKind, RpcError, ShellEvent, ToastTone, UiLanguage,
};
use brulion_dates::{Freq, UiLocale};
use brulion_extensions::appapi::{
    ThemeLayer, ThemeTokenKind, contribution_slots, is_contribution_slot, theme_layer_from,
    theme_tokens,
};
use brulion_extensions::events::Origin;
use brulion_extensions::host::{Variant, VariantMap};
use brulion_ipc::Platform;
use brulion_ipc::protocol::{
    CONTROL_PROTOCOL_VERSION, ControlRequest, control_error, control_key_for,
};
use brulion_ipc::server::{ControlReply, GrantScope};
use brulion_ipc::{AppMessage, parse_message};
use brulion_qtjson::{Object as QtObject, Value as QtValue, parse as parse_qt_json};
use brulion_schedule::{When, WhenError, describe_when, parse_when};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, Runtime, State};

use crate::automation::{
    AutomationRuntime, ScheduleRuleDto, ScheduleRuleInput, WebhookTriggerContext, current_now,
    current_now_ms, run_webhook_trigger_pipeline, to_brulion_schedule,
};
use crate::backend::AppBackend;
use crate::extensions_vm::{
    ExtensionRuntimeDto, ExtensionsVmRuntime, LiveExtensionSnapshot, VmNotebook,
    parse_luau_error_line, show_extension_writes,
};
use crate::paths::{
    AutomationTargetMode, ScheduleCadenceKind, load_desktop_config, save_desktop_config,
    vault_state_path,
};
use crate::platform_desktop::{DEEP_LINK_EVENT, DeepLinkAction, handle_incoming_urls};
use crate::rpc::SHELL_EVENT;
use crate::tray::reveal_main_window;

/// Emitted when an IPC client asks something of the window: `{ reqId, method, params }` with one
/// of [`UI_CONTROL_METHODS`] (or [`UI_INTERNAL_METHODS`]) under the control protocol's own name.
/// The main window's `web/src/shell/ipcDomBridge.ts` answers through `ipc_ui_reply`.
pub const IPC_UI_REQUEST_EVENT: &str = "brulion://ipc-ui-request";

/// The control methods the window answers, passed on under these names. The page's list is
/// `web/src/shell/ipcUiMethods.json` (`control`); a test on each side keeps the two the same.
pub const UI_CONTROL_METHODS: &[&str] = &[
    "find",
    "click",
    "longPress",
    "doubleClick",
    "drag",
    "scroll",
    "type",
    "paste",
    "key",
    "waitFor",
    "inspect",
    "setProperty",
];

/// What the shell itself asks of the window: what it shows (for `state`), to wait until it
/// settled (before a screenshot), to drop the input of a client that left, and to open the
/// documentation or leave it (for `command`).
pub const UI_INTERNAL_METHODS: &[&str] = &[
    UI_STATE_METHOD,
    UI_SETTLE_METHOD,
    UI_CANCEL_METHOD,
    UI_DOCS_METHOD,
];
const UI_STATE_METHOD: &str = "uiState";
const UI_SETTLE_METHOD: &str = "settle";
const UI_CANCEL_METHOD: &str = "cancel";
const UI_DOCS_METHOD: &str = "toggleDocs";

/// The palette's command that opens the documentation, and leads back from it.
const DOCS_COMMAND: &str = "open-docs";

/// Emitted to the main window when an IPC client triggers a navigation or shell command.
pub const IPC_ACTION_EVENT: &str = "brulion://ipc-action";

/// CLI flag that enables remote control for this launch without flipping the saved preference.
pub const REMOTE_CONTROL_FLAG: &str = "--remote-control";

const MAX_EVENT_LOG: usize = 500;
const MAX_CHANGE_LOG: usize = 100;
/// At most 10 notifications per conversation (or client) within a rolling 1-hour window.
const CHAT_NOTIFY_MAX_PER_HOUR: usize = 10;
const CHAT_NOTIFY_WINDOW: Duration = Duration::from_secs(3600);
/// At most this many of the shell's `open` and `navigate` are kept for the page
/// ([`IpcRuntime::take_pending_actions`]): only where they lead matters, and the last ones say it.
const MAX_PENDING_ACTIONS: usize = 32;

/// Returns `true` when argv contains `--remote-control`.
pub fn has_remote_control_flag<S: AsRef<str>>(args: &[S]) -> bool {
    args.iter()
        .skip(1)
        .any(|a| a.as_ref() == REMOTE_CONTROL_FLAG)
}

/// Converts a `serde_json::Value` into a `brulion_qtjson::Value`.
pub fn serde_to_qt(v: &serde_json::Value) -> QtValue {
    match serde_json::to_vec(v) {
        Ok(bytes) => parse_qt_json(&bytes).unwrap_or(QtValue::Null),
        Err(_) => QtValue::Null,
    }
}

/// Converts a `brulion_qtjson::Object` into a `serde_json::Value`.
pub fn qt_object_to_serde(obj: &QtObject) -> serde_json::Value {
    let text = brulion_qtjson::to_json(
        &QtValue::Object(obj.clone()),
        brulion_qtjson::JsonFormat::Compact,
    );
    serde_json::from_str(&text).unwrap_or_else(|_| serde_json::json!({}))
}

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
struct ChangeRecord {
    id: u64,
    at: String,
    method: String,
    kind: String,
    client: String,
    who: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    key: Option<String>,
    before: serde_json::Value,
    after: serde_json::Value,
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

fn effective_who(client: &str) -> String {
    let trimmed = client.trim();
    if trimmed.is_empty() {
        "agent".to_owned()
    } else {
        trimmed.to_owned()
    }
}

enum GrantCommand {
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
    enabled: AtomicBool,
    running: AtomicBool,
    started_by_flag: AtomicBool,
    stop_requested: AtomicBool,
    active_grants: AtomicUsize,
    next_ui_req_id: AtomicU64,
    next_change_id: AtomicU64,
    next_event_id: AtomicU64,
    last_event_id: AtomicU64,
    instance_key: Mutex<String>,
    socket_path: Mutex<String>,
    last_error: Mutex<Option<String>>,
    ui_state: Mutex<UiLiveState>,
    /// The window's answers not yet taken by the control loop.
    ui_replies: Mutex<Vec<IpcUiReplyPayload>>,
    /// Direct synchronous UI round-trip waiters (e.g. `brulion.app` bridge calls that run even
    /// when the remote-control socket loop is disabled or blocked inside `eval`).
    direct_ui_waiters: Mutex<HashMap<u64, mpsc::Sender<IpcUiReplyPayload>>>,
    /// Scoped grant requests queued for the control transport (`acp serve`, etc.).
    grant_commands: Mutex<Vec<GrantCommand>>,
    events: Mutex<VecDeque<serde_json::Value>>,
    changes: Mutex<VecDeque<ChangeRecord>>,
    live_theme_tokens: Mutex<Option<(String, serde_json::Value)>>,
    /// The shell's `open` and `navigate` the page has not taken yet (`ipc_take_pending_actions`).
    pending_actions: Mutex<PendingActions>,
    /// Sliding 1-hour notification timestamps per conversation/client bucket (`chatNotify`).
    chat_notify_history: Mutex<HashMap<String, VecDeque<Instant>>>,
    /// What the app was when a test harness first reset it ([`POOL_RESET_COMMAND`]): what each
    /// later reset gives back.
    pool_baseline: Mutex<Option<PoolBaseline>>,
    /// How often the page asked for what the app kept for it (`ipc_take_pending_actions`): it does
    /// so once a page has loaded and its notebook is open, which a reset waits for.
    page_loads: AtomicU64,
    /// The number of the last reload a reset asked for.
    pool_epoch: AtomicU64,
}

/// The app as it was when it first started for a test harness that resets it: the settings, and
/// today's journal of the notebook it made for itself (the welcome note a first start writes).
#[derive(Clone, Debug)]
struct PoolBaseline {
    settings: serde_json::Value,
    /// The desktop settings (the window's, the tray's, "onboarding completed": `desktop_get_settings`).
    desktop: serde_json::Value,
    welcome: Option<String>,
}

/// The shell's `open` and `navigate` as they were emitted, kept for a page that was not
/// listening yet: an event emitted to no listener is lost, while the client was answered `ok`.
#[derive(Debug, Default)]
struct PendingActions {
    /// The number the last kept action got (`seq`: 1, 2, … in the order they were emitted).
    last_seq: u64,
    actions: VecDeque<serde_json::Value>,
}

impl IpcShared {
    fn new(instance_key: String, socket_path: String, started_by_flag: bool) -> Self {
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
    fn keep_action(&self, mut payload: serde_json::Value) -> serde_json::Value {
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
    fn take_pending_actions(&self) -> Vec<serde_json::Value> {
        self.page_loads.fetch_add(1, Ordering::SeqCst);
        let mut kept = self
            .pending_actions
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        kept.actions.drain(..).collect()
    }

    fn record_event(&self, kind: &str, detail: serde_json::Value) -> u64 {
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

    fn last_event_id(&self) -> u64 {
        self.last_event_id.load(Ordering::SeqCst)
    }

    fn events_since(&self, since: Option<u64>) -> serde_json::Value {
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

    fn record_change(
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

    fn changes_snapshot(&self) -> serde_json::Value {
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
    fn check_chat_notify_rate_limit(&self, bucket: &str, now: Instant) -> Result<(), u64> {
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
    shared: Arc<IpcShared>,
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

// ---------------------------------------------------------------------------
// The control protocol's loop
// ---------------------------------------------------------------------------

/// A way control requests reach the app: the user's socket (Unix), or — in builds for the app's
/// own end-to-end tests — a loopback port (`crate::e2e_control`).
#[cfg(any(
    all(unix, not(any(target_os = "android", target_os = "ios"))),
    windows,
    test,
    feature = "e2e"
))]
pub(crate) trait ControlTransport: Send {
    /// Whether it is to listen now.
    fn wanted(&self, shared: &IpcShared) -> bool;
    /// The app's own remote control, whose state the settings show (`ipc_get_status`).
    fn is_main(&self) -> bool;
    /// Starts listening; false with [`ControlTransport::error`].
    fn listen(&mut self) -> bool;
    /// Stops listening and drops every connection.
    fn close(&mut self);
    /// Where it listens (a socket's path, a port), for the event log.
    fn address(&self) -> String;
    fn error(&self) -> String;
    /// Reads and writes what is due; the requests the app is to answer.
    fn poll(&mut self) -> Vec<(Box<ControlRequest>, ControlReply)>;
    fn answer_ok(&mut self, reply: &ControlReply, result: &QtValue) -> bool;
    fn answer_fail(
        &mut self,
        reply: &ControlReply,
        code: &str,
        message: &str,
        details: &QtObject,
    ) -> bool;
    /// The client of `reply` is still there.
    fn is_connected(&self, reply: &ControlReply) -> bool;
    /// Updates open/closed status (general remote control vs grant-only) before/during listening.
    fn sync_open(&mut self, _shared: &IpcShared) {}
    /// Applies queued scoped grant add/revoke operations while listening.
    fn process_grant_commands(&mut self, _shared: &IpcShared) {}
    /// It serves the grants of [`IpcRuntime::issue_share_grant`]: when it cannot listen, the
    /// grants asked for are refused at once instead of waiting out their time.
    fn issues_grants(&self) -> bool {
        false
    }
}

/// The remote control's socket in the user's runtime folder, open while the setting (or
/// `--remote-control`) says so, or listening in grant-only mode while scoped share grants are
/// active.
#[cfg(all(unix, not(any(target_os = "android", target_os = "ios"))))]
struct UnixControl {
    server: brulion_ipc::transport::ControlSocketServer,
    key: String,
}

#[cfg(all(unix, not(any(target_os = "android", target_os = "ios"))))]
impl ControlTransport for UnixControl {
    fn wanted(&self, shared: &IpcShared) -> bool {
        shared.enabled.load(Ordering::Relaxed) || shared.active_grants.load(Ordering::SeqCst) > 0
    }

    fn is_main(&self) -> bool {
        true
    }

    fn listen(&mut self) -> bool {
        self.server.listen(&self.key)
    }

    fn sync_open(&mut self, shared: &IpcShared) {
        self.server.set_open(shared.enabled.load(Ordering::Relaxed));
    }

    fn issues_grants(&self) -> bool {
        true
    }

    fn process_grant_commands(&mut self, shared: &IpcShared) {
        let cmds = std::mem::take(
            &mut *shared
                .grant_commands
                .lock()
                .unwrap_or_else(|e| e.into_inner()),
        );
        for cmd in cmds {
            match cmd {
                GrantCommand::Add {
                    client,
                    scope,
                    reply,
                } => {
                    let token = self.server.add_grant(&client, scope);
                    let sock = self.server.socket_path().to_owned();
                    let _ = reply.send(Ok((sock, token)));
                }
                GrantCommand::Revoke { token } => {
                    let _ = self.server.revoke_grant(&token);
                }
            }
        }
    }

    fn close(&mut self) {
        self.server.close();
    }

    fn address(&self) -> String {
        self.server.socket_path().to_owned()
    }

    fn error(&self) -> String {
        self.server.error_string().to_owned()
    }

    fn poll(&mut self) -> Vec<(Box<ControlRequest>, ControlReply)> {
        use brulion_ipc::transport::ControlEvent;

        self.server
            .poll()
            .into_iter()
            .filter_map(|event| match event {
                ControlEvent::Request { request, reply } => Some((request, reply)),
                ControlEvent::Refused(_) => None,
            })
            .collect()
    }

    fn answer_ok(&mut self, reply: &ControlReply, result: &QtValue) -> bool {
        self.server.answer_ok(reply, result)
    }

    fn answer_fail(
        &mut self,
        reply: &ControlReply,
        code: &str,
        message: &str,
        details: &QtObject,
    ) -> bool {
        self.server.answer_fail(reply, code, message, details)
    }

    fn is_connected(&self, reply: &ControlReply) -> bool {
        self.server.is_connected(reply)
    }
}

/// The scheme of a loopback address in `BRULION_APP_SOCKET` (`tcp://127.0.0.1:<port>`), which
/// `brulion-cli acp serve` (`serve_runtime.rs`, `AppSocketBridge`) connects to instead of a Unix
/// socket's path.
pub const LOOPBACK_SHARE_SCHEME: &str = "tcp://";

/// 256 random bits from the system (a share grant's token).
#[cfg(any(windows, test))]
fn loopback_random_words() -> [u32; 8] {
    let bytes = brulion_crypto::random_bytes(32, None);
    let mut words = [0u32; 8];
    let (quads, _) = bytes.as_chunks::<4>();
    for (word, quad) in words.iter_mut().zip(quads) {
        *word = u32::from_be_bytes(*quad);
    }
    words
}

/// The connections of a control server on a loopback port — the agent sharing's
/// ([`LoopbackShareControl`]) and the end-to-end tests' (`crate::e2e_control`) — and the limits
/// that keep any local user from making the app hold what it pleases: every local user can reach
/// a loopback port before showing a token.
///
/// * At most [`loopback::MAX_CONNECTIONS`] connections at once; more are closed as they come.
/// * At most [`loopback::MAX_READ_PER_POLL`] bytes read from a connection in one turn.
/// * At most [`loopback::MAX_PENDING_OUT`] bytes of a slow reader's unsent output (beyond it the
///   connection is dropped; only a granted connection's single answer may be larger, when nothing
///   else waits).
/// * Before its token is shown a connection is closed after
///   [`loopback::MAX_UNAUTHENTICATED_ERRORS`] errors, after [`loopback::AUTH_DEADLINE`], or once
///   a line it has not ended passes [`loopback::MAX_UNAUTHENTICATED_LINE`].
#[cfg(any(windows, test, feature = "e2e"))]
pub(crate) mod loopback {
    use std::collections::HashMap;
    use std::io::{ErrorKind, Read, Write};
    use std::net::{Shutdown, TcpListener, TcpStream};
    use std::time::{Duration, Instant};

    use brulion_ipc::protocol::ControlRequest;
    use brulion_ipc::server::{ConnId, ControlReply, ControlServer, ServerAction};

    /// Connections served at once.
    pub(crate) const MAX_CONNECTIONS: usize = 64;
    /// A slow reader's unsent output.
    pub(crate) const MAX_PENDING_OUT: usize = 1024 * 1024;
    /// Bytes read from one connection in one turn.
    pub(crate) const MAX_READ_PER_POLL: usize = 256 * 1024;
    /// Errors answered to a connection that has not shown its token.
    pub(crate) const MAX_UNAUTHENTICATED_ERRORS: u32 = 16;
    /// A line not ended yet, before the token was shown (`hello {token}` is far shorter).
    pub(crate) const MAX_UNAUTHENTICATED_LINE: usize = 64 * 1024;
    /// How long a connection may stay without showing its token.
    pub(crate) const AUTH_DEADLINE: Duration = Duration::from_secs(10);

    const CHUNK: usize = 16 * 1024;

    /// Sends what fits now; false when the connection is gone.
    fn flush(stream: &mut TcpStream, out: &mut Vec<u8>) -> bool {
        while !out.is_empty() {
            match stream.write(out) {
                Ok(0) => return false,
                Ok(n) => {
                    out.drain(..n);
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => return true,
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(_) => return false,
            }
        }
        true
    }

    pub(crate) struct Connection {
        stream: TcpStream,
        /// What a slow reader has not taken yet.
        pub(crate) out: Vec<u8>,
        /// Its token was shown (a request of a grant reached the app).
        authenticated: bool,
        /// Errors answered before the token was shown.
        errors: u32,
        accepted: Instant,
        /// Bytes read after its last line break (a line not ended yet).
        open_line: usize,
        /// Bytes read in the last turn.
        pub(crate) read_last_poll: usize,
    }

    /// A transport's connections; [`ControlServer`] is told of each one that comes and goes.
    pub(crate) struct Connections {
        map: HashMap<ConnId, Connection>,
        next: ConnId,
    }

    impl Connections {
        pub(crate) fn new() -> Connections {
            Connections {
                map: HashMap::new(),
                next: 1,
            }
        }

        #[cfg(test)]
        pub(crate) fn len(&self) -> usize {
            self.map.len()
        }

        #[cfg(test)]
        pub(crate) fn is_empty(&self) -> bool {
            self.map.is_empty()
        }

        #[cfg(test)]
        pub(crate) fn values(&self) -> impl Iterator<Item = &Connection> {
            self.map.values()
        }

        /// Drops every connection (the server forgets them by itself).
        pub(crate) fn clear(&mut self) {
            self.map.clear();
        }

        /// Closes a connection: what is due is sent if it fits, the server forgets it.
        fn drop_conn(&mut self, conn: ConnId, server: &mut ControlServer) {
            if let Some(mut c) = self.map.remove(&conn) {
                let _ = flush(&mut c.stream, &mut c.out);
                let _ = c.stream.shutdown(Shutdown::Both);
            }
            server.disconnect(conn);
        }

        /// Takes in the connections waiting on `listener`, refusing those over the cap.
        pub(crate) fn accept(&mut self, listener: &TcpListener, server: &mut ControlServer) {
            loop {
                match listener.accept() {
                    Ok((stream, peer)) => {
                        if !peer.ip().is_loopback() {
                            continue;
                        }
                        if self.map.len() >= MAX_CONNECTIONS {
                            let _ = stream.shutdown(Shutdown::Both);
                            continue;
                        }
                        if stream.set_nonblocking(true).is_err() {
                            continue;
                        }
                        let _ = stream.set_nodelay(true);
                        let conn = self.next;
                        self.next += 1;
                        self.map.insert(
                            conn,
                            Connection {
                                stream,
                                out: Vec::new(),
                                authenticated: false,
                                errors: 0,
                                accepted: Instant::now(),
                                open_line: 0,
                                read_last_poll: 0,
                            },
                        );
                        // Who connects cannot be told on a port: the token lets it in.
                        server.accept(conn, 0, 0);
                    }
                    Err(e) if e.kind() == ErrorKind::Interrupted => {}
                    Err(_) => break,
                }
            }
        }

        /// Reads what came (at most [`MAX_READ_PER_POLL`] a connection) into the server; the
        /// connections that ended are returned.
        pub(crate) fn read(&mut self, server: &mut ControlServer) -> Vec<ConnId> {
            let mut conns: Vec<ConnId> = self.map.keys().copied().collect();
            conns.sort_unstable();
            let mut gone = Vec::new();
            let mut chunk = [0u8; CHUNK];
            for conn in conns {
                let Some(c) = self.map.get_mut(&conn) else {
                    continue;
                };
                let mut data = Vec::new();
                let closed = loop {
                    let room = MAX_READ_PER_POLL - data.len();
                    if room == 0 {
                        break false;
                    }
                    match c.stream.read(&mut chunk[..room.min(CHUNK)]) {
                        Ok(0) => break true,
                        Ok(n) => data.extend_from_slice(&chunk[..n]),
                        Err(e) if e.kind() == ErrorKind::WouldBlock => break false,
                        Err(e) if e.kind() == ErrorKind::Interrupted => {}
                        Err(_) => break true,
                    }
                };
                c.read_last_poll = data.len();
                if !data.is_empty() {
                    c.open_line = match data.iter().rposition(|&b| b == b'\n') {
                        Some(end) => data.len() - end - 1,
                        None => c.open_line.saturating_add(data.len()),
                    };
                    server.receive(conn, &data);
                }
                if closed {
                    gone.push(conn);
                }
            }
            gone
        }

        /// Does what the server asked: writes and closes; the requests for the app are returned.
        pub(crate) fn carry_out(
            &mut self,
            server: &mut ControlServer,
        ) -> Vec<(Box<ControlRequest>, ControlReply)> {
            let mut requests = Vec::new();
            for action in server.take_actions() {
                match action {
                    ServerAction::Write { conn, bytes } => {
                        let Some(c) = self.map.get_mut(&conn) else {
                            continue;
                        };
                        // Before the token nothing is written but errors.
                        if !c.authenticated {
                            c.errors += 1;
                        }
                        let mut alive = c.out.is_empty() || flush(&mut c.stream, &mut c.out);
                        // A slow reader holds no more than the cap (one granted answer may be
                        // larger when nothing else waits).
                        let fits = c.out.len() + bytes.len() <= MAX_PENDING_OUT
                            || (c.authenticated && c.out.is_empty());
                        if alive && fits {
                            c.out.extend_from_slice(&bytes);
                            alive = flush(&mut c.stream, &mut c.out);
                        }
                        let too_many = !c.authenticated && c.errors >= MAX_UNAUTHENTICATED_ERRORS;
                        if !alive || !fits || too_many {
                            self.drop_conn(conn, server);
                        }
                    }
                    ServerAction::Close { conn } => {
                        if let Some(mut c) = self.map.remove(&conn) {
                            let _ = flush(&mut c.stream, &mut c.out);
                            let _ = c.stream.shutdown(Shutdown::Both);
                        }
                    }
                    ServerAction::Request { request, reply } => {
                        if request.granted
                            && let Some(c) = self.map.get_mut(&reply.conn())
                        {
                            c.authenticated = true;
                        }
                        requests.push((request, reply));
                    }
                    ServerAction::Refused { .. } => {}
                }
            }
            for c in self.map.values_mut() {
                if !c.out.is_empty() {
                    let _ = flush(&mut c.stream, &mut c.out);
                }
            }
            requests
        }

        /// The connection ended.
        pub(crate) fn forget(&mut self, conn: ConnId, server: &mut ControlServer) {
            server.disconnect(conn);
            self.map.remove(&conn);
        }

        /// Closes the connections that have not shown their token by [`AUTH_DEADLINE`] (as of
        /// `now`) or hold a longer line not ended than [`MAX_UNAUTHENTICATED_LINE`].
        pub(crate) fn expire(&mut self, server: &mut ControlServer, now: Instant) {
            let mut due: Vec<ConnId> = self
                .map
                .iter()
                .filter(|(_, c)| {
                    !c.authenticated
                        && (now.saturating_duration_since(c.accepted) >= AUTH_DEADLINE
                            || c.open_line > MAX_UNAUTHENTICATED_LINE)
                })
                .map(|(conn, _)| *conn)
                .collect();
            due.sort_unstable();
            for conn in due {
                self.drop_conn(conn, server);
            }
        }

        /// One turn: connections taken in, read, answered, and the stale ones closed; the
        /// requests for the app are returned.
        pub(crate) fn poll(
            &mut self,
            listener: Option<&TcpListener>,
            server: &mut ControlServer,
        ) -> Vec<(Box<ControlRequest>, ControlReply)> {
            if let Some(listener) = listener {
                self.accept(listener, server);
            }
            let gone = self.read(server);
            let requests = self.carry_out(server);
            for conn in gone {
                self.forget(conn, server);
            }
            self.expire(server, Instant::now());
            requests
        }
    }
}

/// The agent sharing's grants where the app has no control socket (Windows): the control
/// protocol on `127.0.0.1:<a free port>`, listening only while a share grant is held
/// ([`IpcRuntime::issue_share_grant`]) and closed again when the last one is revoked.
///
/// Every local user can reach a loopback port and who connects cannot be told there, so the
/// server is never open: a connection is answered nothing but `unauthorized` until its
/// `hello {token}` shows a live grant's token (256 random bits, compared in constant time), and
/// the grants are of [`GrantScope::Share`] alone — `hello` and the methods marked `share`, as on
/// the Unix socket. A revoked grant's connections are dropped and its token refused. The general
/// remote control (the setting, `--remote-control`) is never served here.
#[cfg(any(windows, test))]
pub(crate) struct LoopbackShareControl {
    server: brulion_ipc::server::ControlServer,
    listener: Option<std::net::TcpListener>,
    connections: loopback::Connections,
    port: u16,
    error: String,
}

#[cfg(any(windows, test))]
impl LoopbackShareControl {
    pub(crate) fn new() -> LoopbackShareControl {
        let mut server = brulion_ipc::server::ControlServer::new();
        server.set_has_handler(true);
        // Never open: only a share grant's holder is answered.
        server.set_open(false);
        LoopbackShareControl {
            server,
            listener: None,
            connections: loopback::Connections::new(),
            port: 0,
            error: String::new(),
        }
    }

    /// Where `brulion-cli acp serve` connects (`BRULION_APP_SOCKET`): "" when not listening.
    fn share_address(&self) -> String {
        if self.listener.is_none() {
            return String::new();
        }
        format!("{LOOPBACK_SHARE_SCHEME}127.0.0.1:{}", self.port)
    }

    /// Does what the server asked: writes and closes; the requests for the app are returned.
    fn carry_out(&mut self) -> Vec<(Box<ControlRequest>, ControlReply)> {
        self.connections.carry_out(&mut self.server)
    }
}

#[cfg(any(windows, test))]
impl ControlTransport for LoopbackShareControl {
    fn wanted(&self, shared: &IpcShared) -> bool {
        shared.active_grants.load(Ordering::SeqCst) > 0
    }

    fn is_main(&self) -> bool {
        false
    }

    fn listen(&mut self) -> bool {
        self.close();
        let bound =
            std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).and_then(|listener| {
                listener.set_nonblocking(true)?;
                let port = listener.local_addr()?.port();
                Ok((listener, port))
            });
        match bound {
            Ok((listener, port)) => {
                self.listener = Some(listener);
                self.port = port;
                self.error.clear();
                true
            }
            Err(e) => {
                self.error = format!("the agent sharing's loopback port: {e}");
                false
            }
        }
    }

    fn process_grant_commands(&mut self, shared: &IpcShared) {
        let cmds = std::mem::take(
            &mut *shared
                .grant_commands
                .lock()
                .unwrap_or_else(|e| e.into_inner()),
        );
        for cmd in cmds {
            match cmd {
                GrantCommand::Add {
                    client,
                    scope,
                    reply,
                } => {
                    // Whatever is asked, a loopback port carries the agent sharing alone.
                    let scope = match scope {
                        GrantScope::Share => GrantScope::Share,
                        _ => {
                            let _ = reply
                                .send(Err("only the agent sharing is served on the loopback port"
                                    .to_owned()));
                            continue;
                        }
                    };
                    let token = self
                        .server
                        .add_grant(&client, scope, loopback_random_words());
                    let _ = reply.send(Ok((self.share_address(), token)));
                }
                GrantCommand::Revoke { token } => {
                    let _ = self.server.revoke_grant(&token);
                }
            }
        }
    }

    fn issues_grants(&self) -> bool {
        true
    }

    fn close(&mut self) {
        self.connections.clear();
        self.server.close_all();
        let _ = self.server.take_actions();
        self.listener = None;
        self.port = 0;
    }

    fn address(&self) -> String {
        self.share_address()
    }

    fn error(&self) -> String {
        self.error.clone()
    }

    fn poll(&mut self) -> Vec<(Box<ControlRequest>, ControlReply)> {
        self.connections
            .poll(self.listener.as_ref(), &mut self.server)
    }

    fn answer_ok(&mut self, reply: &ControlReply, result: &QtValue) -> bool {
        let sent = self.server.answer_ok(reply, result);
        let _ = self.carry_out();
        sent
    }

    fn answer_fail(
        &mut self,
        reply: &ControlReply,
        code: &str,
        message: &str,
        details: &QtObject,
    ) -> bool {
        let sent = self.server.answer_fail(reply, code, message, details);
        let _ = self.carry_out();
        sent
    }

    fn is_connected(&self, reply: &ControlReply) -> bool {
        self.server.is_connected(reply)
    }
}

/// Safe Windows named-pipe remote-control transport (`\\.\pipe\brulion-<hash>-control`) matching
/// `brulion-cli app …`'s [`brulion_ipc::windows_transport::ControlClient`].
///
/// [`PipeControlCore`] is platform-independent so the `ControlServer` event/action bridge,
/// write-before-close ordering, and backpressure accounting are unit-tested on Linux as well as
/// Windows. On Windows, [`WindowsPipeControl`] pairs it with a dedicated `tokio` `current_thread`
/// runtime serving `ServerOptions::new().first_pipe_instance(true).reject_remote_clients(true)`
/// (`PipeMode::Byte`, zero `unsafe`).
#[cfg(any(windows, test))]
pub(crate) mod windows_pipe {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use brulion_ipc::protocol::ControlRequest;
    use brulion_ipc::server::{ConnId, ControlReply, ControlServer, ServerAction};
    use brulion_qtjson::{Object as QtObject, Value as QtValue};

    /// Maximum simultaneous named-pipe client connections accepted at once.
    pub(crate) const MAX_CONNECTIONS: usize = 64;
    /// Maximum unread bytes buffered in flight per connection before the reader yields.
    pub(crate) const MAX_INFLIGHT_BYTES: usize = 2 * 1024 * 1024;
    /// Maximum queued outgoing bytes per slow reader before dropping the connection.
    pub(crate) const MAX_PENDING_OUT: usize = 4 * 1024 * 1024;
    /// Read buffer chunk size per pipe read.
    pub(crate) const READ_CHUNK: usize = 8 * 1024;

    /// Events pushed from the Windows named-pipe I/O worker to the `ControlPump` thread.
    #[derive(Debug)]
    pub(crate) enum PipeWorkerEvent {
        Connected {
            conn_id: ConnId,
        },
        Received {
            conn_id: ConnId,
            bytes: Vec<u8>,
            in_flight: Option<Arc<AtomicUsize>>,
        },
        Disconnected {
            conn_id: ConnId,
        },
    }

    /// Commands pushed from the `ControlPump` thread to the Windows named-pipe I/O worker.
    #[derive(Debug, PartialEq, Eq)]
    pub(crate) enum PipeWorkerCmd {
        Write { conn_id: ConnId, bytes: Vec<u8> },
        Close { conn_id: ConnId },
    }

    /// Platform-independent bridge between pipe worker events/commands and `brulion-ipc`'s
    /// [`ControlServer`] state machine.
    pub(crate) struct PipeControlCore {
        server: ControlServer,
    }

    impl PipeControlCore {
        pub(crate) fn new() -> Self {
            let mut server = ControlServer::new();
            server.set_has_handler(true);
            server.set_open(true);
            Self { server }
        }

        fn carry_out(
            &mut self,
            out_cmds: &mut Vec<PipeWorkerCmd>,
        ) -> Vec<(Box<ControlRequest>, ControlReply)> {
            let mut requests = Vec::new();
            for action in self.server.take_actions() {
                match action {
                    ServerAction::Write { conn, bytes } => {
                        out_cmds.push(PipeWorkerCmd::Write {
                            conn_id: conn,
                            bytes,
                        });
                    }
                    ServerAction::Close { conn } => {
                        out_cmds.push(PipeWorkerCmd::Close { conn_id: conn });
                    }
                    ServerAction::Request { request, reply } => {
                        requests.push((request, reply));
                    }
                    ServerAction::Refused { .. } => {}
                }
            }
            requests
        }

        pub(crate) fn drain_events<I>(
            &mut self,
            events: I,
            out_cmds: &mut Vec<PipeWorkerCmd>,
        ) -> Vec<(Box<ControlRequest>, ControlReply)>
        where
            I: IntoIterator<Item = PipeWorkerEvent>,
        {
            let mut requests = Vec::new();
            for event in events {
                match event {
                    PipeWorkerEvent::Connected { conn_id } => {
                        self.server.accept(conn_id, 0, 0);
                    }
                    PipeWorkerEvent::Received {
                        conn_id,
                        bytes,
                        in_flight,
                    } => {
                        let len = bytes.len();
                        self.server.receive(conn_id, &bytes);
                        if let Some(counter) = in_flight {
                            counter.fetch_sub(len, Ordering::AcqRel);
                        }
                    }
                    PipeWorkerEvent::Disconnected { conn_id } => {
                        self.server.disconnect(conn_id);
                    }
                }
                requests.extend(self.carry_out(out_cmds));
            }
            requests
        }

        pub(crate) fn answer_ok(
            &mut self,
            reply: &ControlReply,
            result: &QtValue,
            out_cmds: &mut Vec<PipeWorkerCmd>,
        ) -> bool {
            let sent = self.server.answer_ok(reply, result);
            let _ = self.carry_out(out_cmds);
            sent
        }

        pub(crate) fn answer_fail(
            &mut self,
            reply: &ControlReply,
            code: &str,
            message: &str,
            details: &QtObject,
            out_cmds: &mut Vec<PipeWorkerCmd>,
        ) -> bool {
            let sent = self.server.answer_fail(reply, code, message, details);
            let _ = self.carry_out(out_cmds);
            sent
        }

        pub(crate) fn is_connected(&self, reply: &ControlReply) -> bool {
            self.server.is_connected(reply)
        }

        pub(crate) fn close_all(&mut self) {
            self.server.close_all();
            let _ = self.server.take_actions();
        }
    }

    #[cfg(windows)]
    mod win {
        use std::collections::BTreeMap;
        use std::sync::Arc;
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::mpsc as std_mpsc;
        use std::time::Duration;

        use brulion_ipc::protocol::ControlRequest;
        use brulion_ipc::server::{ConnId, ControlReply};
        use brulion_qtjson::{Object as QtObject, Value as QtValue};
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::windows::named_pipe::{PipeMode, ServerOptions};
        use tokio::sync::{mpsc as tokio_mpsc, oneshot};

        use super::{
            MAX_CONNECTIONS, MAX_INFLIGHT_BYTES, MAX_PENDING_OUT, PipeControlCore, PipeWorkerCmd,
            PipeWorkerEvent, READ_CHUNK,
        };
        use crate::ipc_server::{ControlTransport, IpcShared};

        const PEER_WRITE_QUEUE_CAP: usize = 128;

        enum PeerWriteCmd {
            Write(Vec<u8>),
            Close,
        }

        struct PeerHandle {
            write_tx: tokio_mpsc::Sender<PeerWriteCmd>,
            pending_out: Arc<AtomicUsize>,
            task: tokio::task::JoinHandle<()>,
        }

        struct ActivePipeWorker {
            cmd_tx: tokio_mpsc::UnboundedSender<PipeWorkerCmd>,
            evt_rx: std_mpsc::Receiver<PipeWorkerEvent>,
            shutdown_tx: Option<oneshot::Sender<()>>,
            join: Option<std::thread::JoinHandle<()>>,
        }

        /// Main remote-control transport on Windows (`\\.\pipe\brulion-<hash>-control`),
        /// listening while remote control is enabled (`Settings` or `--remote-control`).
        pub(crate) struct WindowsPipeControl {
            pipe_name: String,
            core: PipeControlCore,
            error: String,
            active: Option<ActivePipeWorker>,
        }

        impl WindowsPipeControl {
            pub(crate) fn new(control_key: String) -> Self {
                Self {
                    pipe_name: brulion_ipc::windows_transport::pipe_path_for_key(&control_key),
                    core: PipeControlCore::new(),
                    error: String::new(),
                    active: None,
                }
            }

            fn forward_cmds(&self, cmds: Vec<PipeWorkerCmd>) {
                let Some(active) = &self.active else {
                    return;
                };
                for cmd in cmds {
                    let _ = active.cmd_tx.send(cmd);
                }
            }
        }

        impl Drop for WindowsPipeControl {
            fn drop(&mut self) {
                self.close();
            }
        }

        impl ControlTransport for WindowsPipeControl {
            fn wanted(&self, shared: &IpcShared) -> bool {
                shared.enabled.load(Ordering::Relaxed)
            }

            fn is_main(&self) -> bool {
                true
            }

            fn issues_grants(&self) -> bool {
                false
            }

            fn listen(&mut self) -> bool {
                self.close();
                if self.pipe_name.is_empty() {
                    self.error = "Empty Windows named pipe path".to_owned();
                    return false;
                }

                let pipe_name = self.pipe_name.clone();
                let (cmd_tx, mut cmd_rx) = tokio_mpsc::unbounded_channel::<PipeWorkerCmd>();
                let (evt_tx, evt_rx) = std_mpsc::channel::<PipeWorkerEvent>();
                let (shutdown_tx, mut shutdown_rx) = oneshot::channel::<()>();
                let (ready_tx, ready_rx) = std_mpsc::channel::<Result<(), String>>();

                let spawned = std::thread::Builder::new()
                    .name("brulion-win-pipe".to_owned())
                    .spawn(move || {
                        let rt = match tokio::runtime::Builder::new_current_thread()
                            .enable_io()
                            .enable_time()
                            .build()
                        {
                            Ok(rt) => rt,
                            Err(e) => {
                                let _ = ready_tx.send(Err(format!("tokio runtime: {e}")));
                                return;
                            }
                        };

                        rt.block_on(async move {
                            // Bind the first pipe instance synchronously before signalling ready,
                            // preventing pipe squatting (`first_pipe_instance(true)`) and blocking
                            // remote SMB clients (`reject_remote_clients(true)`).
                            let mut current_server = match ServerOptions::new()
                                .first_pipe_instance(true)
                                .reject_remote_clients(true)
                                .pipe_mode(PipeMode::Byte)
                                .create(&pipe_name)
                            {
                                Ok(srv) => srv,
                                Err(e) => {
                                    let _ = ready_tx.send(Err(e.to_string()));
                                    return;
                                }
                            };
                            let _ = ready_tx.send(Ok(()));

                            let mut peers: BTreeMap<ConnId, PeerHandle> = BTreeMap::new();
                            let mut next_conn_id: ConnId = 1;
                            let (peer_done_tx, mut peer_done_rx) =
                                tokio_mpsc::unbounded_channel::<ConnId>();

                            loop {
                                tokio::select! {
                                    _ = &mut shutdown_rx => {
                                        break;
                                    }
                                    accept_res = current_server.connect() => {
                                        let accepted_ok = accept_res.is_ok();
                                        let next = ServerOptions::new()
                                            .first_pipe_instance(false)
                                            .reject_remote_clients(true)
                                            .pipe_mode(PipeMode::Byte)
                                            .create(&pipe_name);
                                        let accepted = match next {
                                            Ok(replacement) => {
                                                std::mem::replace(&mut current_server, replacement)
                                            }
                                            Err(_) => {
                                                break;
                                            }
                                        };
                                        if !accepted_ok {
                                            drop(accepted);
                                            continue;
                                        }
                                        if peers.len() >= MAX_CONNECTIONS {
                                            drop(accepted);
                                            continue;
                                        }

                                        let conn_id = next_conn_id;
                                        next_conn_id = next_conn_id.wrapping_add(1).max(1);
                                        if evt_tx.send(PipeWorkerEvent::Connected { conn_id }).is_err() {
                                            drop(accepted);
                                            break;
                                        }

                                        let (write_tx, mut write_rx) =
                                            tokio_mpsc::channel::<PeerWriteCmd>(PEER_WRITE_QUEUE_CAP);
                                        let pending_out = Arc::new(AtomicUsize::new(0));
                                        let pending_out_task = Arc::clone(&pending_out);
                                        let in_flight = Arc::new(AtomicUsize::new(0));
                                        let evt_tx_task = evt_tx.clone();
                                        let done_tx_task = peer_done_tx.clone();

                                        let task = tokio::spawn(async move {
                                            let (mut reader, mut writer) = tokio::io::split(accepted);
                                            let mut read_buf = [0u8; READ_CHUNK];
                                            loop {
                                                let paused = in_flight.load(Ordering::Acquire)
                                                    >= MAX_INFLIGHT_BYTES;
                                                tokio::select! {
                                                    read_res = async {
                                                        if paused {
                                                            tokio::time::sleep(Duration::from_millis(5)).await;
                                                            None
                                                        } else {
                                                            Some(reader.read(&mut read_buf).await)
                                                        }
                                                    } => {
                                                        match read_res {
                                                            None => {}
                                                            Some(Ok(0)) => break,
                                                            Some(Ok(n)) => {
                                                                in_flight.fetch_add(n, Ordering::AcqRel);
                                                                if evt_tx_task.send(PipeWorkerEvent::Received {
                                                                    conn_id,
                                                                    bytes: read_buf[..n].to_vec(),
                                                                    in_flight: Some(Arc::clone(&in_flight)),
                                                                }).is_err() {
                                                                    break;
                                                                }
                                                            }
                                                            Some(Err(_)) => break,
                                                        }
                                                    }
                                                    cmd = write_rx.recv() => {
                                                        match cmd {
                                                            Some(PeerWriteCmd::Write(bytes)) => {
                                                                pending_out_task.fetch_sub(
                                                                    bytes.len(),
                                                                    Ordering::AcqRel,
                                                                );
                                                                if writer.write_all(&bytes).await.is_err()
                                                                    || writer.flush().await.is_err()
                                                                {
                                                                    break;
                                                                }
                                                            }
                                                            Some(PeerWriteCmd::Close) | None => {
                                                                let _ = writer.flush().await;
                                                                break;
                                                            }
                                                        }
                                                    }
                                                }
                                            }
                                            let _ = evt_tx_task
                                                .send(PipeWorkerEvent::Disconnected { conn_id });
                                            let _ = done_tx_task.send(conn_id);
                                        });

                                        peers.insert(
                                            conn_id,
                                            PeerHandle {
                                                write_tx,
                                                pending_out,
                                                task,
                                            },
                                        );
                                    }
                                    cmd = cmd_rx.recv() => {
                                        let Some(cmd) = cmd else {
                                            break;
                                        };
                                        match cmd {
                                            PipeWorkerCmd::Write { conn_id, bytes } => {
                                                if let Some(peer) = peers.get(&conn_id) {
                                                    let len = bytes.len();
                                                    let queued = peer.pending_out.load(Ordering::Acquire);
                                                    let fits = queued.saturating_add(len) <= MAX_PENDING_OUT
                                                        || queued == 0;
                                                    if fits {
                                                        peer.pending_out.fetch_add(len, Ordering::AcqRel);
                                                        if peer
                                                            .write_tx
                                                            .try_send(PeerWriteCmd::Write(bytes))
                                                            .is_err()
                                                        {
                                                            peer.pending_out
                                                                .fetch_sub(len, Ordering::AcqRel);
                                                            if let Some(dropped) = peers.remove(&conn_id) {
                                                                dropped.task.abort();
                                                                let _ = evt_tx.send(
                                                                    PipeWorkerEvent::Disconnected { conn_id },
                                                                );
                                                            }
                                                        }
                                                    } else if let Some(dropped) = peers.remove(&conn_id) {
                                                        dropped.task.abort();
                                                        let _ = evt_tx.send(
                                                            PipeWorkerEvent::Disconnected { conn_id },
                                                        );
                                                    }
                                                }
                                            }
                                            PipeWorkerCmd::Close { conn_id } => {
                                                if let Some(peer) = peers.get(&conn_id)
                                                    && peer.write_tx.try_send(PeerWriteCmd::Close).is_err()
                                                    && let Some(dropped) = peers.remove(&conn_id)
                                                {
                                                    dropped.task.abort();
                                                    let _ = evt_tx.send(
                                                        PipeWorkerEvent::Disconnected { conn_id },
                                                    );
                                                }
                                            }
                                        }
                                    }
                                    done = peer_done_rx.recv() => {
                                        if let Some(done_id) = done {
                                            peers.remove(&done_id);
                                        }
                                    }
                                }
                            }

                            // Drop the listening instance and abort/await every peer task so zero
                            // OS named-pipe handles remain open when `close()` returns.
                            drop(current_server);
                            for peer in peers.into_values() {
                                peer.task.abort();
                                let _ = peer.task.await;
                            }
                        });
                    });

                let join = match spawned {
                    Ok(j) => j,
                    Err(e) => {
                        self.error = format!("named pipe thread {}: {e}", self.pipe_name);
                        return false;
                    }
                };

                match ready_rx.recv_timeout(Duration::from_secs(5)) {
                    Ok(Ok(())) => {
                        self.error.clear();
                        self.active = Some(ActivePipeWorker {
                            cmd_tx,
                            evt_rx,
                            shutdown_tx: Some(shutdown_tx),
                            join: Some(join),
                        });
                        true
                    }
                    Ok(Err(msg)) => {
                        let _ = join.join();
                        self.error = format!("named pipe {}: {msg}", self.pipe_name);
                        false
                    }
                    Err(_) => {
                        let _ = shutdown_tx.send(());
                        let _ = join.join();
                        self.error =
                            format!("named pipe {}: timed out starting listener", self.pipe_name);
                        false
                    }
                }
            }

            fn close(&mut self) {
                if let Some(mut active) = self.active.take() {
                    if let Some(tx) = active.shutdown_tx.take() {
                        let _ = tx.send(());
                    }
                    drop(active.cmd_tx);
                    if let Some(join) = active.join.take() {
                        let _ = join.join();
                    }
                }
                self.core.close_all();
            }

            fn address(&self) -> String {
                self.pipe_name.clone()
            }

            fn error(&self) -> String {
                self.error.clone()
            }

            fn poll(&mut self) -> Vec<(Box<ControlRequest>, ControlReply)> {
                let events: Vec<PipeWorkerEvent> = match &self.active {
                    Some(active) => active.evt_rx.try_iter().collect(),
                    None => return Vec::new(),
                };
                if events.is_empty() {
                    return Vec::new();
                }
                let mut cmds = Vec::new();
                let requests = self.core.drain_events(events, &mut cmds);
                self.forward_cmds(cmds);
                requests
            }

            fn answer_ok(&mut self, reply: &ControlReply, result: &QtValue) -> bool {
                let mut cmds = Vec::new();
                let sent = self.core.answer_ok(reply, result, &mut cmds);
                self.forward_cmds(cmds);
                sent
            }

            fn answer_fail(
                &mut self,
                reply: &ControlReply,
                code: &str,
                message: &str,
                details: &QtObject,
            ) -> bool {
                let mut cmds = Vec::new();
                let sent = self
                    .core
                    .answer_fail(reply, code, message, details, &mut cmds);
                self.forward_cmds(cmds);
                sent
            }

            fn is_connected(&self, reply: &ControlReply) -> bool {
                self.core.is_connected(reply)
            }
        }
    }

    #[cfg(windows)]
    pub(crate) use win::WindowsPipeControl;
}

#[cfg(any(
    all(unix, not(any(target_os = "android", target_os = "ios"))),
    windows,
    test,
    feature = "e2e"
))]
struct ControlLine {
    transport: Box<dyn ControlTransport>,
    listening: bool,
}

/// A request passed on to the window, waiting for its answer.
#[cfg(any(
    all(unix, not(any(target_os = "android", target_os = "ios"))),
    windows,
    test,
    feature = "e2e"
))]
struct PendingUi {
    /// The transport it came on (an index into [`ControlPump::lines`]).
    line: usize,
    reply: ControlReply,
    deadline: Instant,
    /// The control method asked for (for the message when the window does not answer).
    method: String,
    then: UiThen,
}

/// A `chatLive` long-poll request held until `chat_live_revision() > since` or its deadline.
#[cfg(any(
    all(unix, not(any(target_os = "android", target_os = "ios"))),
    windows,
    test,
    feature = "e2e"
))]
struct PendingChatLive {
    line: usize,
    reply: ControlReply,
    since: i64,
    path: Option<String>,
    deadline: Instant,
}

/// How long `chatWait` waits for a turn's end when the request names no time, and at most.
#[cfg(any(
    all(unix, not(any(target_os = "android", target_os = "ios"))),
    windows,
    test,
    feature = "e2e"
))]
const CHAT_WAIT_DEFAULT_MS: u64 = 120_000;
#[cfg(any(
    all(unix, not(any(target_os = "android", target_os = "ios"))),
    windows,
    test,
    feature = "e2e"
))]
const CHAT_WAIT_MAX_MS: u64 = 600_000;

/// A `chatWait` request held until the turn of its conversation has ended or its deadline.
#[cfg(any(
    all(unix, not(any(target_os = "android", target_os = "ios"))),
    windows,
    test,
    feature = "e2e"
))]
struct PendingChatWait {
    line: usize,
    reply: ControlReply,
    path: String,
    /// The `chat_live_revision()` the conversation was last looked at with.
    seen: u64,
    waited: Duration,
    deadline: Instant,
}

/// An `events` long-poll request held until `shared.last_event_id() > since` or its deadline.
#[cfg(any(
    all(unix, not(any(target_os = "android", target_os = "ios"))),
    windows,
    test,
    feature = "e2e"
))]
struct PendingEvents {
    line: usize,
    reply: ControlReply,
    since: u64,
    deadline: Instant,
}

/// Multi-step `revert` waiting on window `setProperty` replies without blocking other IPC clients.
#[cfg(any(
    all(unix, not(any(target_os = "android", target_os = "ios"))),
    windows,
    test,
    feature = "e2e"
))]
struct PendingRevert {
    line: usize,
    reply: ControlReply,
    deadline: Instant,
    current_record: ChangeRecord,
    remaining_ui: VecDeque<ChangeRecord>,
    undone: usize,
    reverted_ids: Vec<u64>,
    warnings: Vec<String>,
    timed_out_steps: usize,
}

/// A `revert` plan carrying backend-reverted totals plus queued `setProperty` records to restore
/// in the window and verify via `ipc_ui_reply`.
#[derive(Debug)]
struct RevertPlan {
    undone: usize,
    reverted_ids: Vec<u64>,
    warnings: Vec<String>,
    ui_queue: VecDeque<ChangeRecord>,
}

/// The control protocol's transports and the requests the window has not answered yet. One turn
/// ([`ControlPump::tick`]) never waits for the window: a request for it is passed on and
/// answered in a later turn, so a `waitFor` of two minutes does not hold up a `state`.
#[cfg(any(
    all(unix, not(any(target_os = "android", target_os = "ios"))),
    windows,
    test,
    feature = "e2e"
))]
pub(crate) struct ControlPump {
    lines: Vec<ControlLine>,
    pending: HashMap<u64, PendingUi>,
    pending_chat_live: Vec<PendingChatLive>,
    pending_chat_wait: Vec<PendingChatWait>,
    pending_events: Vec<PendingEvents>,
    pending_reverts: HashMap<u64, PendingRevert>,
    /// Tests: the longest the window is waited for, whatever the method allows.
    max_wait: Option<Duration>,
}

#[cfg(any(
    all(unix, not(any(target_os = "android", target_os = "ios"))),
    windows,
    test,
    feature = "e2e"
))]
impl ControlPump {
    pub(crate) fn new() -> Self {
        Self {
            lines: Vec::new(),
            pending: HashMap::new(),
            pending_chat_live: Vec::new(),
            pending_chat_wait: Vec::new(),
            pending_events: Vec::new(),
            pending_reverts: HashMap::new(),
            max_wait: None,
        }
    }

    pub(crate) fn add(&mut self, transport: Box<dyn ControlTransport>) {
        self.lines.push(ControlLine {
            transport,
            listening: false,
        });
    }

    /// With the user's socket at `key`.
    #[cfg(all(unix, not(any(target_os = "android", target_os = "ios"))))]
    fn with_socket(key: String) -> Self {
        let mut pump = Self::new();
        pump.add(Box::new(UnixControl {
            server: brulion_ipc::transport::ControlSocketServer::new(),
            key,
        }));
        pump
    }

    /// One turn: start or stop listening as each transport wants, take the requests that came
    /// and the answers of the window, give up on requests whose time is over or whose client
    /// left.
    pub(crate) fn tick<R: Runtime>(&mut self, app: &AppHandle<R>, shared: &IpcShared) {
        for index in 0..self.lines.len() {
            self.keep_listening(index, shared);
            if !self.lines[index].listening {
                continue;
            }
            for (request, reply) in self.lines[index].transport.poll() {
                let params = qt_object_to_serde(&request.params);
                match dispatch_control_method(
                    app,
                    shared,
                    &request.method,
                    &request.client,
                    &params,
                ) {
                    Dispatched::Ready(Ok(value)) => {
                        let _ = self.lines[index]
                            .transport
                            .answer_ok(&reply, &serde_to_qt(&value));
                    }
                    Dispatched::Ready(Err(failure)) => self.answer_fail(index, &reply, &failure),
                    Dispatched::Events { since, wait } => {
                        let current_last = shared.last_event_id();
                        let wait_since = since.unwrap_or(current_last);
                        if wait.is_zero() || since.is_some_and(|s| current_last > s) {
                            let val = shared.events_since(since);
                            let _ = self.lines[index]
                                .transport
                                .answer_ok(&reply, &serde_to_qt(&val));
                        } else {
                            let capped = self
                                .max_wait
                                .map_or(wait, |most| wait.min(most))
                                .min(Duration::from_secs(30));
                            self.pending_events.push(PendingEvents {
                                line: index,
                                reply,
                                since: wait_since,
                                deadline: Instant::now() + capped,
                            });
                        }
                    }
                    Dispatched::RevertUi(plan) => {
                        self.start_or_finish_revert(app, shared, index, reply, plan);
                    }
                    Dispatched::ChatLive {
                        since,
                        timeout,
                        path,
                    } => {
                        let rev = crate::acp_agents::chat_live_revision() as i64;
                        if timeout.is_zero() || rev > since {
                            let val = crate::remote_threads::host_chat_live(app, path.as_deref());
                            let _ = self.lines[index]
                                .transport
                                .answer_ok(&reply, &serde_to_qt(&val));
                        } else {
                            let capped = timeout.min(Duration::from_secs(30));
                            self.pending_chat_live.push(PendingChatLive {
                                line: index,
                                reply,
                                since,
                                path,
                                deadline: Instant::now() + capped,
                            });
                        }
                    }
                    Dispatched::ChatWait { path, timeout } => {
                        // (Read before the look: a change during it is seen in the next turn.)
                        let seen = crate::acp_agents::chat_live_revision();
                        match crate::remote_threads::host_chat_wait_outcome(app, &path) {
                            Ok(Some(outcome)) => {
                                let _ = self.lines[index]
                                    .transport
                                    .answer_ok(&reply, &serde_to_qt(&outcome));
                            }
                            Ok(None) => {
                                let waited =
                                    self.max_wait.map_or(timeout, |most| timeout.min(most));
                                self.pending_chat_wait.push(PendingChatWait {
                                    line: index,
                                    reply,
                                    path,
                                    seen,
                                    waited,
                                    deadline: Instant::now() + waited,
                                });
                            }
                            Err(failure) => self.answer_fail(index, &reply, &failure.into()),
                        }
                    }
                    Dispatched::Window(call) => {
                        match emit_ui_request(app, shared, call.method, &call.params) {
                            Ok(req_id) => {
                                let patience = self
                                    .max_wait
                                    .map_or(call.timeout, |most| call.timeout.min(most));
                                self.pending.insert(
                                    req_id,
                                    PendingUi {
                                        line: index,
                                        reply,
                                        deadline: Instant::now() + patience,
                                        method: request.method.clone(),
                                        then: call.then,
                                    },
                                );
                            }
                            Err(failure) => self.answer_fail(index, &reply, &failure),
                        }
                    }
                }
            }
        }

        self.refuse_held_when_locked(app, shared);

        let replies =
            std::mem::take(&mut *shared.ui_replies.lock().unwrap_or_else(|e| e.into_inner()));
        for answer in replies {
            if let Some(waiting) = self.pending.remove(&answer.req_id) {
                self.finish(app, shared, waiting, Some(answer));
            } else if let Some(pending_revert) = self.pending_reverts.remove(&answer.req_id) {
                self.advance_revert(app, shared, pending_revert, Some(answer));
            }
        }

        let now = Instant::now();
        let current_event_id = shared.last_event_id();
        let waiting_events = std::mem::take(&mut self.pending_events);
        for item in waiting_events {
            let connected = self
                .lines
                .get(item.line)
                .is_some_and(|l| l.listening && l.transport.is_connected(&item.reply));
            if !connected {
                continue;
            }
            if current_event_id > item.since || now >= item.deadline {
                let val = shared.events_since(Some(item.since));
                if let Some(line) = self.lines.get_mut(item.line) {
                    let _ = line.transport.answer_ok(&item.reply, &serde_to_qt(&val));
                }
            } else {
                self.pending_events.push(item);
            }
        }

        let current_rev = crate::acp_agents::chat_live_revision() as i64;
        let waiting_live = std::mem::take(&mut self.pending_chat_live);
        for item in waiting_live {
            let connected = self
                .lines
                .get(item.line)
                .is_some_and(|l| l.listening && l.transport.is_connected(&item.reply));
            if !connected {
                continue;
            }
            if current_rev > item.since || now >= item.deadline {
                let val = crate::remote_threads::host_chat_live(app, item.path.as_deref());
                if let Some(line) = self.lines.get_mut(item.line) {
                    let _ = line.transport.answer_ok(&item.reply, &serde_to_qt(&val));
                }
            } else {
                self.pending_chat_live.push(item);
            }
        }

        let waiting_turns = std::mem::take(&mut self.pending_chat_wait);
        for mut item in waiting_turns {
            let connected = self
                .lines
                .get(item.line)
                .is_some_and(|l| l.listening && l.transport.is_connected(&item.reply));
            if !connected {
                continue;
            }
            // The conversation is looked at again only when one of them changed, and once more
            // at the deadline.
            let revision = crate::acp_agents::chat_live_revision();
            let late = now >= item.deadline;
            if revision == item.seen && !late {
                self.pending_chat_wait.push(item);
                continue;
            }
            item.seen = revision;
            match crate::remote_threads::host_chat_wait_outcome(app, &item.path) {
                Ok(Some(outcome)) => {
                    if let Some(line) = self.lines.get_mut(item.line) {
                        let _ = line
                            .transport
                            .answer_ok(&item.reply, &serde_to_qt(&outcome));
                    }
                }
                Ok(None) if late => {
                    let failure = MethodFailure::new(
                        control_error::TIMEOUT,
                        format!(
                            "The turn of {} did not end within {} ms",
                            item.path,
                            item.waited.as_millis()
                        ),
                    );
                    self.answer_fail(item.line, &item.reply, &failure);
                }
                Ok(None) => self.pending_chat_wait.push(item),
                Err(failure) => self.answer_fail(item.line, &item.reply, &failure.into()),
            }
        }

        let over: Vec<u64> = self
            .pending
            .iter()
            .filter(|(_, p)| now >= p.deadline || !self.is_connected(p))
            .map(|(id, _)| *id)
            .collect();
        for req_id in over {
            let Some(waiting) = self.pending.remove(&req_id) else {
                continue;
            };
            if self.is_connected(&waiting) {
                self.finish(app, shared, waiting, None);
            } else {
                // Nobody wants that input any more: the window drops it, its typing stops.
                let _ = emit_ui_request(
                    app,
                    shared,
                    UI_CANCEL_METHOD,
                    &serde_json::json!({ "reqId": req_id }),
                );
            }
        }

        let over_reverts: Vec<u64> = self
            .pending_reverts
            .iter()
            .filter(|(_, p)| {
                now >= p.deadline
                    || !self
                        .lines
                        .get(p.line)
                        .is_some_and(|l| l.listening && l.transport.is_connected(&p.reply))
            })
            .map(|(id, _)| *id)
            .collect();
        for req_id in over_reverts {
            let Some(pending_revert) = self.pending_reverts.remove(&req_id) else {
                continue;
            };
            let connected = self
                .lines
                .get(pending_revert.line)
                .is_some_and(|l| l.listening && l.transport.is_connected(&pending_revert.reply));
            if connected {
                self.advance_revert(app, shared, pending_revert, None);
            } else {
                let _ = emit_ui_request(
                    app,
                    shared,
                    UI_CANCEL_METHOD,
                    &serde_json::json!({ "reqId": req_id }),
                );
            }
        }
    }

    /// The app may be locked while a request waits — for a wait of two minutes, a conversation's
    /// next words, the letters still to be typed. It is refused then like one that comes now, and
    /// the window drops the input it was giving. (`state` is let in and told what it may hear.)
    fn refuse_held_when_locked<R: Runtime>(&mut self, app: &AppHandle<R>, shared: &IpcShared) {
        let asked_of_window: Vec<u64> = self
            .pending
            .iter()
            .filter(|(_, p)| !method_allowed_when_locked(&p.method))
            .map(|(id, _)| *id)
            .chain(self.pending_reverts.keys().copied())
            .collect();
        let holds = !(asked_of_window.is_empty()
            && self.pending_events.is_empty()
            && self.pending_chat_live.is_empty()
            && self.pending_chat_wait.is_empty());
        if !holds || !backend_is_locked(app) {
            return;
        }
        let mut refused: Vec<(usize, ControlReply)> = Vec::new();
        for req_id in asked_of_window {
            let _ = emit_ui_request(
                app,
                shared,
                UI_CANCEL_METHOD,
                &serde_json::json!({ "reqId": req_id }),
            );
            refused.extend(self.pending.remove(&req_id).map(|p| (p.line, p.reply)));
            let revert = self.pending_reverts.remove(&req_id);
            refused.extend(revert.map(|p| (p.line, p.reply)));
        }
        refused.extend(self.pending_events.drain(..).map(|p| (p.line, p.reply)));
        refused.extend(self.pending_chat_live.drain(..).map(|p| (p.line, p.reply)));
        refused.extend(self.pending_chat_wait.drain(..).map(|p| (p.line, p.reply)));
        for (line, reply) in refused {
            self.answer_fail(line, &reply, &locked_failure());
        }
    }

    fn start_or_finish_revert<R: Runtime>(
        &mut self,
        app: &AppHandle<R>,
        shared: &IpcShared,
        line_index: usize,
        reply: ControlReply,
        mut plan: RevertPlan,
    ) {
        if let Some(first) = plan.ui_queue.pop_front() {
            match emit_ui_request(app, shared, "setProperty", &first.before) {
                Ok(req_id) => {
                    let patience = self.max_wait.map_or(Duration::from_secs(5), |most| {
                        Duration::from_secs(5).min(most)
                    });
                    self.pending_reverts.insert(
                        req_id,
                        PendingRevert {
                            line: line_index,
                            reply,
                            deadline: Instant::now() + patience,
                            current_record: first,
                            remaining_ui: plan.ui_queue,
                            undone: plan.undone,
                            reverted_ids: plan.reverted_ids,
                            warnings: plan.warnings,
                            timed_out_steps: 0,
                        },
                    );
                }
                Err(failure) => {
                    self.answer_fail(line_index, &reply, &failure);
                }
            }
        } else {
            self.finish_revert_response(
                shared,
                line_index,
                &reply,
                plan.undone,
                &plan.reverted_ids,
                &plan.warnings,
                0,
            );
        }
    }

    fn advance_revert<R: Runtime>(
        &mut self,
        app: &AppHandle<R>,
        shared: &IpcShared,
        mut state: PendingRevert,
        answer: Option<IpcUiReplyPayload>,
    ) {
        match answer {
            Some(a) if a.ok => {
                state.undone += 1;
                state.reverted_ids.push(state.current_record.id);
            }
            Some(a) => {
                let code = a.error_code.as_deref().unwrap_or(control_error::FAILED);
                let msg = a
                    .error_message
                    .as_deref()
                    .unwrap_or("The window could not revert setProperty");
                if code == control_error::NOT_FOUND || code == control_error::STALE_HANDLE {
                    state.warnings.push(format!(
                        "Property change #{} skipped (element no longer present): {msg}",
                        state.current_record.id
                    ));
                } else {
                    state.warnings.push(format!(
                        "Property change #{} failed ({code}): {msg}",
                        state.current_record.id
                    ));
                }
            }
            None => {
                state.timed_out_steps += 1;
                state.warnings.push(format!(
                    "Property change #{} timed out waiting for the window",
                    state.current_record.id
                ));
            }
        }

        if let Some(next_rec) = state.remaining_ui.pop_front() {
            match emit_ui_request(app, shared, "setProperty", &next_rec.before) {
                Ok(req_id) => {
                    let patience = self.max_wait.map_or(Duration::from_secs(5), |most| {
                        Duration::from_secs(5).min(most)
                    });
                    state.current_record = next_rec;
                    state.deadline = Instant::now() + patience;
                    self.pending_reverts.insert(req_id, state);
                    return;
                }
                Err(failure) => {
                    state.warnings.push(failure.message);
                }
            }
        }

        self.finish_revert_response(
            shared,
            state.line,
            &state.reply,
            state.undone,
            &state.reverted_ids,
            &state.warnings,
            state.timed_out_steps,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn finish_revert_response(
        &mut self,
        shared: &IpcShared,
        line_index: usize,
        reply: &ControlReply,
        undone: usize,
        reverted_ids: &[u64],
        warnings: &[String],
        timed_out_steps: usize,
    ) {
        if undone == 0 && timed_out_steps > 0 {
            let failure = MethodFailure::new(
                control_error::TIMEOUT,
                "The window did not confirm reverting setProperty in time",
            )
            .with_details(serde_json::json!({ "warnings": warnings }));
            self.answer_fail(line_index, reply, &failure);
            return;
        }
        shared.record_event(
            "live",
            serde_json::json!({ "action": "revert", "undone": undone }),
        );
        let remaining = shared
            .changes
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .cloned()
            .collect::<Vec<_>>();
        let mut out = serde_json::json!({
            "ok": true,
            "undone": undone,
            "revertedIds": reverted_ids,
            "changes": remaining,
        });
        if let Some(&first_id) = reverted_ids.first() {
            out["revertedId"] = serde_json::Value::from(first_id);
        }
        if !warnings.is_empty() {
            out["warnings"] = serde_json::json!(warnings);
        }
        if let Some(line) = self.lines.get_mut(line_index) {
            let _ = line.transport.answer_ok(reply, &serde_to_qt(&out));
        }
    }

    /// Starts or stops one transport as it wants; the main one's state is the settings'.
    fn keep_listening(&mut self, index: usize, shared: &IpcShared) {
        let line = &mut self.lines[index];
        let want = line.transport.wanted(shared);
        let main = line.transport.is_main();
        if want && !line.listening {
            line.transport.sync_open(shared);
            if line.transport.listen() {
                line.listening = true;
                if main {
                    shared.running.store(true, Ordering::Relaxed);
                    *shared.last_error.lock().unwrap_or_else(|e| e.into_inner()) = None;
                }
                line.transport.process_grant_commands(shared);
                shared.record_event(
                    "ipc.started",
                    serde_json::json!({ "socketPath": line.transport.address() }),
                );
            } else {
                let err_msg = line.transport.error();
                if main {
                    shared.running.store(false, Ordering::Relaxed);
                    *shared.last_error.lock().unwrap_or_else(|e| e.into_inner()) =
                        Some(err_msg.clone());
                }
                if line.transport.issues_grants() {
                    // The grants asked for are refused now; a revocation stays queued, so a
                    // token never outlives its revocation when the transport listens again.
                    let mut cmds = shared
                        .grant_commands
                        .lock()
                        .unwrap_or_else(|e| e.into_inner());
                    cmds.retain(|cmd| match cmd {
                        GrantCommand::Add { reply, .. } => {
                            let _ = reply.send(Err(err_msg.clone()));
                            false
                        }
                        GrantCommand::Revoke { .. } => true,
                    });
                }
                std::thread::sleep(Duration::from_millis(500));
            }
        } else if want && line.listening {
            line.transport.sync_open(shared);
            line.transport.process_grant_commands(shared);
        } else if !want && line.listening {
            self.close_line(index, shared);
            shared.record_event("ipc.stopped", serde_json::json!({}));
        }
    }

    fn is_connected(&self, waiting: &PendingUi) -> bool {
        self.lines
            .get(waiting.line)
            .is_some_and(|line| line.listening && line.transport.is_connected(&waiting.reply))
    }

    /// Answers a request the window answered (`answer`) or did not answer in time (`None`).
    fn finish<R: Runtime>(
        &mut self,
        app: &AppHandle<R>,
        shared: &IpcShared,
        waiting: PendingUi,
        answer: Option<IpcUiReplyPayload>,
    ) {
        match finish_ui_call(app, shared, &waiting.method, waiting.then, answer) {
            Ok(value) => {
                if let Some(line) = self.lines.get_mut(waiting.line) {
                    let _ = line
                        .transport
                        .answer_ok(&waiting.reply, &serde_to_qt(&value));
                }
            }
            Err(failure) => self.answer_fail(waiting.line, &waiting.reply, &failure),
        }
    }

    fn answer_fail(&mut self, index: usize, reply: &ControlReply, failure: &MethodFailure) {
        let details = match serde_to_qt(&failure.details) {
            QtValue::Object(object) => object,
            _ => QtObject::new(),
        };
        if let Some(line) = self.lines.get_mut(index) {
            let _ = line
                .transport
                .answer_fail(reply, &failure.code, &failure.message, &details);
        }
    }

    /// Stops one transport; what the window still owed its clients is forgotten with them.
    fn close_line(&mut self, index: usize, shared: &IpcShared) {
        let line = &mut self.lines[index];
        line.transport.close();
        line.listening = false;
        if line.transport.is_main() {
            shared.running.store(false, Ordering::Relaxed);
        }
        self.pending.retain(|_, waiting| waiting.line != index);
        self.pending_chat_live
            .retain(|waiting| waiting.line != index);
        self.pending_chat_wait
            .retain(|waiting| waiting.line != index);
        self.pending_events.retain(|waiting| waiting.line != index);
        self.pending_reverts
            .retain(|_, waiting| waiting.line != index);
    }

    /// Stops every transport.
    pub(crate) fn close(&mut self, shared: &IpcShared) {
        for index in 0..self.lines.len() {
            self.close_line(index, shared);
        }
        shared
            .ui_replies
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
    }
}

// ---------------------------------------------------------------------------
// Single-instance AppMessage handling (`activate`, `capture`, `today`, `open`, `uri`)
// ---------------------------------------------------------------------------

fn percent_encode_query_value(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for byte in raw.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            use std::fmt::Write;
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}

/// Emits the shell's `open` or `navigate` to the page and keeps it, numbered, until the page takes
/// it (`ipc_take_pending_actions`): a page that is not listening yet — still starting, or loading
/// again — acts on it once it is.
fn emit_kept_action<R: Runtime>(
    app: &AppHandle<R>,
    shared: &IpcShared,
    payload: serde_json::Value,
) {
    let _ = app.emit(IPC_ACTION_EVENT, shared.keep_action(payload));
}

#[cfg(any(all(unix, not(any(target_os = "android", target_os = "ios"))), test))]
fn handle_app_message<R: Runtime>(app: &AppHandle<R>, shared: &IpcShared, msg: &AppMessage) {
    shared.record_event(
        "ipc.appMessage",
        serde_json::json!({ "verb": msg.verb, "payload": qt_object_to_serde(&msg.payload) }),
    );
    match msg.verb.as_str() {
        "hidden" => {}
        "activate" => reveal_main_window(app),
        "today" => {
            {
                let mut ui = shared.ui_state.lock().unwrap_or_else(|e| e.into_inner());
                ui.destination = "journal".to_owned();
                ui.page_id.clear();
                ui.page_title.clear();
            }
            reveal_main_window(app);
            let _ = handle_incoming_urls(app, &["brulion://today".to_owned()]);
        }
        "capture" => {
            let text = msg.payload.value("text").to_qstring();
            let uri = if text.trim().is_empty() {
                "brulion://capture".to_owned()
            } else {
                format!(
                    "brulion://capture?text={}",
                    percent_encode_query_value(&text)
                )
            };
            let _ = handle_incoming_urls(app, &[uri]);
        }
        "uri" => {
            let uri = msg.payload.value("uri").to_qstring();
            if !uri.trim().is_empty() {
                let _ = handle_incoming_urls(app, &[uri]);
            }
        }
        "open" => {
            reveal_main_window(app);
            let route = msg.payload.value("route");
            let path = route.get("path").to_qstring();
            let page = route.get("page").to_qstring();
            let raw_dest = route.get("destination").to_qstring();
            let raw_view = route.get("view").to_qstring();
            let date = route.get("date").to_qstring();
            let block_id = route.get("blockId").to_qstring();
            let dest_input = if !raw_dest.is_empty() {
                raw_dest
            } else {
                raw_view
            };
            let mapped_dest = map_view_to_destination(&dest_input);
            let is_journal_nav = mapped_dest == Some("journal")
                && (!date.is_empty() || (path.is_empty() && page.is_empty()));
            if is_journal_nav {
                {
                    let mut ui = shared.ui_state.lock().unwrap_or_else(|e| e.into_inner());
                    ui.destination = "journal".to_owned();
                    ui.page_id.clear();
                    ui.page_title.clear();
                }
                let mut target = serde_json::json!({ "destination": "journal" });
                if !date.is_empty() {
                    target["date"] = serde_json::Value::String(date.clone());
                }
                emit_kept_action(
                    app,
                    shared,
                    serde_json::json!({
                        "action": "navigate",
                        "destination": "journal",
                        "target": target,
                        "params": qt_object_to_serde(&msg.payload),
                    }),
                );
            } else {
                let effective_path = if !path.is_empty() {
                    path.clone()
                } else {
                    page.clone()
                };
                if !effective_path.is_empty() {
                    let mut ui = shared.ui_state.lock().unwrap_or_else(|e| e.into_inner());
                    ui.destination = "page".to_owned();
                    ui.page_id = effective_path.clone();
                } else if let Some(d) = mapped_dest {
                    let mut ui = shared.ui_state.lock().unwrap_or_else(|e| e.into_inner());
                    ui.destination = d.to_owned();
                    ui.page_id.clear();
                }
                let action = DeepLinkAction {
                    raw_url: "brulion://open".to_owned(),
                    kind: if mapped_dest.is_some()
                        && mapped_dest != Some("page")
                        && path.is_empty()
                        && page.is_empty()
                    {
                        "navigate".to_owned()
                    } else {
                        "open".to_owned()
                    },
                    path: (!path.is_empty()).then_some(path),
                    page: (!page.is_empty()).then_some(page),
                    title: None,
                    folder: None,
                    content: None,
                    text: None,
                    target: (!block_id.is_empty()).then_some(block_id),
                    code: None,
                    host: None,
                    destination: mapped_dest.map(str::to_owned),
                    seq: 0,
                };
                let _ = app.emit(DEEP_LINK_EVENT, &action);
            }
        }
        _ => {}
    }
}

// ---------------------------------------------------------------------------
// Pure Parameter Mapping & Response Formatting Helpers (unit-tested)
// ---------------------------------------------------------------------------

/// Maps a CLI/protocol view name (including Qt aliases such as `"journals"` and `"home"`) to
/// the frontend's `DestinationKind` string (`web/src/rpc/protocol.ts`).
pub fn map_view_to_destination(raw: &str) -> Option<&'static str> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "journal" | "journals" | "home" | "today" => Some("journal"),
        "calendar" => Some("calendar"),
        "tasks" => Some("tasks"),
        "flashcards" | "cards" => Some("flashcards"),
        "habits" => Some("habits"),
        "gym" => Some("gym"),
        "canvas" => Some("canvas"),
        "bases" => Some("bases"),
        "allpages" | "all-pages" | "all_pages" | "pages" => Some("allPages"),
        "tags" | "tag" => Some("tags"),
        "graph" => Some("graph"),
        "search" => Some("search"),
        "attachments" => Some("attachments"),
        "agents" | "chat" | "chats" | "code" => Some("agents"),
        "projects" => Some("projects"),
        "extensions" => Some("extensions"),
        "extension" | "ext" => Some("extension"),
        "settings" => Some("settings"),
        "page" => Some("page"),
        "pdf" => Some("pdf"),
        "webviewer" | "web-viewer" | "web_viewer" | "web" => Some("webViewer"),
        _ => None,
    }
}

/// Parsed `navigate` request parameters.
#[derive(Debug, Clone, PartialEq)]
pub struct ParsedNavigate {
    pub destination: &'static str,
    pub side: bool,
    pub page_id: Option<String>,
    pub date: Option<String>,
    pub tag: Option<String>,
    pub block_id: Option<String>,
    pub line: Option<i64>,
    pub heading: Option<String>,
    pub thread_id: Option<String>,
    pub project: Option<String>,
    pub canvas_id: Option<String>,
    pub base_id: Option<String>,
    pub file_path: Option<String>,
    pub url: Option<String>,
    pub query: Option<String>,
    pub extension_id: Option<String>,
    pub view_id: Option<String>,
}

impl ParsedNavigate {
    /// Builds the `NavigateTarget` JSON object understood by `web/src/store/appStore.ts`.
    pub fn to_target_json(&self) -> serde_json::Value {
        let mut obj = serde_json::Map::new();
        obj.insert(
            "destination".to_owned(),
            serde_json::Value::String(self.destination.to_owned()),
        );
        if let Some(v) = &self.page_id {
            obj.insert("pageId".to_owned(), serde_json::Value::String(v.clone()));
        }
        if let Some(v) = &self.block_id {
            obj.insert("blockId".to_owned(), serde_json::Value::String(v.clone()));
        }
        if let Some(v) = self.line {
            obj.insert("line".to_owned(), serde_json::Value::from(v));
        }
        if let Some(v) = &self.heading {
            obj.insert("heading".to_owned(), serde_json::Value::String(v.clone()));
        }
        if let Some(v) = &self.thread_id {
            obj.insert("threadId".to_owned(), serde_json::Value::String(v.clone()));
        }
        if let Some(v) = &self.project {
            obj.insert("project".to_owned(), serde_json::Value::String(v.clone()));
        }
        if let Some(v) = &self.tag {
            obj.insert("tag".to_owned(), serde_json::Value::String(v.clone()));
        }
        if let Some(v) = &self.date {
            obj.insert("date".to_owned(), serde_json::Value::String(v.clone()));
        }
        if let Some(v) = &self.canvas_id {
            obj.insert("canvasId".to_owned(), serde_json::Value::String(v.clone()));
        }
        if let Some(v) = &self.base_id {
            obj.insert("baseId".to_owned(), serde_json::Value::String(v.clone()));
        }
        if let Some(v) = &self.file_path {
            obj.insert("filePath".to_owned(), serde_json::Value::String(v.clone()));
        }
        if let Some(v) = &self.url {
            obj.insert("url".to_owned(), serde_json::Value::String(v.clone()));
        }
        if let Some(v) = &self.query {
            obj.insert("query".to_owned(), serde_json::Value::String(v.clone()));
        }
        if let Some(v) = &self.extension_id {
            obj.insert(
                "extensionId".to_owned(),
                serde_json::Value::String(v.clone()),
            );
        }
        if let Some(v) = &self.view_id {
            obj.insert("viewId".to_owned(), serde_json::Value::String(v.clone()));
        }
        serde_json::Value::Object(obj)
    }

    /// Builds the canonical route object returned to `brulion-cli`.
    pub fn to_route_json(&self) -> serde_json::Value {
        let mut obj = serde_json::Map::new();
        obj.insert(
            "view".to_owned(),
            serde_json::Value::String(self.destination.to_owned()),
        );
        if let Some(v) = &self.page_id {
            obj.insert("path".to_owned(), serde_json::Value::String(v.clone()));
        }
        if let Some(v) = &self.date {
            obj.insert("date".to_owned(), serde_json::Value::String(v.clone()));
        }
        if let Some(v) = &self.tag {
            obj.insert("tag".to_owned(), serde_json::Value::String(v.clone()));
        }
        if let Some(v) = &self.block_id {
            obj.insert("blockId".to_owned(), serde_json::Value::String(v.clone()));
        }
        if let Some(v) = self.line {
            obj.insert("line".to_owned(), serde_json::Value::from(v));
        }
        if let Some(v) = &self.heading {
            obj.insert("heading".to_owned(), serde_json::Value::String(v.clone()));
        }
        if let Some(v) = &self.query {
            obj.insert("query".to_owned(), serde_json::Value::String(v.clone()));
        }
        if let Some(v) = &self.project {
            obj.insert("project".to_owned(), serde_json::Value::String(v.clone()));
        }
        if let Some(v) = &self.thread_id {
            obj.insert("threadId".to_owned(), serde_json::Value::String(v.clone()));
        }
        if let Some(v) = &self.extension_id {
            obj.insert(
                "extensionId".to_owned(),
                serde_json::Value::String(v.clone()),
            );
        }
        if let Some(v) = &self.view_id {
            obj.insert("viewId".to_owned(), serde_json::Value::String(v.clone()));
        }
        serde_json::Value::Object(obj)
    }
}

fn opt_trimmed_str(
    obj: &serde_json::Map<String, serde_json::Value>,
    keys: &[&str],
) -> Option<String> {
    for &k in keys {
        if let Some(s) = obj.get(k).and_then(serde_json::Value::as_str) {
            let trimmed = s.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_owned());
            }
        }
    }
    None
}

/// Parses `navigate` parameters (`route` as a view name or `{view, …}` object, plus optional
/// `side`; falls back to top-level `to`/`destination`/`view` if `route` is omitted).
pub fn parse_navigate_params(
    params: &serde_json::Value,
) -> Result<ParsedNavigate, (String, String)> {
    let side = params
        .get("side")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false);

    if let Some(route) = params.get("route") {
        match route {
            serde_json::Value::String(raw) => {
                let trimmed = raw.trim();
                let Some(dest) = map_view_to_destination(trimmed) else {
                    return Err((
                        control_error::BAD_PARAMS.to_owned(),
                        format!("Unknown view `{trimmed}`"),
                    ));
                };
                return Ok(ParsedNavigate {
                    destination: dest,
                    side,
                    page_id: None,
                    date: None,
                    tag: None,
                    block_id: None,
                    line: None,
                    heading: None,
                    thread_id: None,
                    project: None,
                    canvas_id: None,
                    base_id: None,
                    file_path: None,
                    url: None,
                    query: None,
                    extension_id: None,
                    view_id: None,
                });
            }
            serde_json::Value::Object(obj) => {
                let raw_view = opt_trimmed_str(obj, &["view", "destination"]).ok_or_else(|| {
                    (
                        control_error::BAD_PARAMS.to_owned(),
                        "navigate route object requires `view`".to_owned(),
                    )
                })?;
                let Some(dest) = map_view_to_destination(&raw_view) else {
                    return Err((
                        control_error::BAD_PARAMS.to_owned(),
                        format!("Unknown view `{raw_view}`"),
                    ));
                };
                let page_id = opt_trimmed_str(obj, &["pageId", "path", "page"]);
                let date = opt_trimmed_str(obj, &["date"]);
                let tag =
                    opt_trimmed_str(obj, &["tag"]).map(|t| t.trim_start_matches('#').to_owned());
                let block_id = opt_trimmed_str(obj, &["blockId"])
                    .map(|b| b.trim_start_matches('^').to_owned())
                    .filter(|b| !b.is_empty());
                let line = obj.get("line").and_then(serde_json::Value::as_i64);
                let heading = opt_trimmed_str(obj, &["heading"]);
                let thread_id = opt_trimmed_str(obj, &["threadId"]);
                let project = opt_trimmed_str(obj, &["project"]);
                let canvas_id = opt_trimmed_str(obj, &["canvasId"]);
                let base_id = opt_trimmed_str(obj, &["baseId"]);
                let file_path = opt_trimmed_str(obj, &["filePath"]);
                let url = opt_trimmed_str(obj, &["url"]);
                let query = opt_trimmed_str(obj, &["query"]);
                let extension_id = opt_trimmed_str(obj, &["extensionId", "extension", "ext"]);
                let view_id =
                    opt_trimmed_str(obj, &["viewId", "extensionView", "viewName", "name"]);
                return Ok(ParsedNavigate {
                    destination: dest,
                    side,
                    page_id,
                    date,
                    tag,
                    block_id,
                    line,
                    heading,
                    thread_id,
                    project,
                    canvas_id,
                    base_id,
                    file_path,
                    url,
                    query,
                    extension_id,
                    view_id,
                });
            }
            _ => {
                return Err((
                    control_error::BAD_PARAMS.to_owned(),
                    "navigate `route` must be a view name or an object".to_owned(),
                ));
            }
        }
    }

    // Legacy fallback if called directly without `route` wrapper.
    let fallback = params
        .get("to")
        .or_else(|| params.get("destination"))
        .or_else(|| params.get("view"))
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            (
                control_error::BAD_PARAMS.to_owned(),
                "navigate requires `route`".to_owned(),
            )
        })?;
    let Some(dest) = map_view_to_destination(fallback) else {
        return Err((
            control_error::BAD_PARAMS.to_owned(),
            format!("Unknown view `{fallback}`"),
        ));
    };
    Ok(ParsedNavigate {
        destination: dest,
        side,
        page_id: None,
        date: None,
        tag: None,
        block_id: None,
        line: None,
        heading: None,
        thread_id: None,
        project: None,
        canvas_id: None,
        base_id: None,
        file_path: None,
        url: None,
        query: None,
        extension_id: None,
        view_id: None,
    })
}

/// Parsed `open` request parameters (`ref` default `"today"`, `line`, `blockId`, `heading`, `side`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedOpenParams {
    pub raw_ref: String,
    pub line: Option<i64>,
    pub block_id: Option<String>,
    pub heading: Option<String>,
    pub side: bool,
}

/// Parses `open` parameters from the CLI protocol (`ref`, `line`, `blockId`, `heading`, `side`),
/// defaulting `ref` to `"today"` and accepting legacy `path`/`page` aliases.
pub fn parse_open_params(params: &serde_json::Value) -> ParsedOpenParams {
    let raw_ref = params
        .get("ref")
        .or_else(|| params.get("path"))
        .or_else(|| params.get("page"))
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("today")
        .to_owned();
    let line = params.get("line").and_then(serde_json::Value::as_i64);
    let block_id = params
        .get("blockId")
        .and_then(serde_json::Value::as_str)
        .map(|s| s.trim().trim_start_matches('^').to_owned())
        .filter(|s| !s.is_empty());
    let heading = params
        .get("heading")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let side = params
        .get("side")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false);
    ParsedOpenParams {
        raw_ref,
        line,
        block_id,
        heading,
        side,
    }
}

#[derive(Debug, Clone, Deserialize)]
struct UiOnlyCommandsFile {
    commands: Vec<UiOnlyCommandEntry>,
}

#[derive(Debug, Clone, Deserialize)]
struct UiOnlyCommandEntry {
    id: String,
    title: String,
    subtitle: String,
    shortcut: String,
    group: String,
    #[serde(default)]
    aliases: Vec<String>,
}

/// Canonical UI-only commands shared with `web/src/shell/uiPaletteActions.ts` and
/// `web/src/shell/CommandPalette.tsx` (`web/src/shell/ipcUiCommands.json`).
fn ui_only_commands() -> &'static [UiOnlyCommandEntry] {
    static CATALOG: OnceLock<Vec<UiOnlyCommandEntry>> = OnceLock::new();
    CATALOG.get_or_init(|| {
        let parsed: UiOnlyCommandsFile =
            serde_json::from_str(include_str!("../../web/src/shell/ipcUiCommands.json"))
                .expect("web/src/shell/ipcUiCommands.json must be valid JSON");
        parsed.commands
    })
}

/// Returns `true` when `canonical_id` is a WebView UI-only command listed in
/// `web/src/shell/ipcUiCommands.json`.
pub fn is_ui_only_command(canonical_id: &str) -> bool {
    let trimmed = canonical_id.trim();
    ui_only_commands().iter().any(|c| c.id == trimmed)
}

const DESKTOP_IMAGE_COMMANDS: &[(&str, &str, &str)] = &[
    (
        "vault-copy-image",
        "Copy notebook image to clipboard",
        "Copy a vault-relative image to the OS clipboard (arg: vault-relative path)",
    ),
    (
        "vault-reveal-image",
        "Reveal notebook image in folder",
        "Show a vault-relative image in the OS file manager (arg: vault-relative path)",
    ),
];

/// Parses `vault-copy-image` / `vault-reveal-image` in either structured form
/// (`{ id: "vault-copy-image", arg: "assets/pic.png" }`) or inline prefix form
/// (`{ id: "vault-copy-image:assets/pic.png" }`).
pub fn parse_ipc_image_command<'a>(
    raw_id: &'a str,
    raw_arg: Option<&'a str>,
) -> Option<(&'static str, Option<&'a str>)> {
    let trimmed = raw_id.trim();
    if trimmed == "vault-copy-image" {
        return Some(("vault-copy-image", raw_arg));
    }
    if let Some(rest) = trimmed.strip_prefix("vault-copy-image:") {
        let path = rest.trim();
        return Some((
            "vault-copy-image",
            (!path.is_empty()).then_some(path).or(raw_arg),
        ));
    }
    if trimmed == "vault-reveal-image" {
        return Some(("vault-reveal-image", raw_arg));
    }
    if let Some(rest) = trimmed.strip_prefix("vault-reveal-image:") {
        let path = rest.trim();
        return Some((
            "vault-reveal-image",
            (!path.is_empty()).then_some(path).or(raw_arg),
        ));
    }
    None
}

/// Maps `crate::image_actions` error prefixes (`ENOENT:`, `EINVAL:`, `EFBIG:`) onto control
/// protocol error codes without swallowing vault-jail rejections.
fn map_image_action_error(err: String) -> MethodFailure {
    let trimmed = err.trim();
    if trimmed.starts_with("ENOENT:") {
        MethodFailure::new(control_error::NOT_FOUND, trimmed)
            .with_details(serde_json::json!({ "param": "arg" }))
    } else if trimmed.starts_with("EINVAL:") || trimmed.starts_with("EFBIG:") {
        MethodFailure::new(control_error::BAD_PARAMS, trimmed)
            .with_details(serde_json::json!({ "param": "arg" }))
    } else if trimmed.contains("No active notebook is open")
        || trimmed.contains("Backend state is not initialized")
    {
        MethodFailure::new(control_error::NOT_READY, trimmed)
    } else {
        MethodFailure::new(control_error::FAILED, trimmed)
    }
}

/// Maps legacy Qt dotted palette command IDs (e.g. `journal.today`, `go.calendar`, `theme.toggle`)
/// and UI-only palette option aliases (`lifecycle-weekly`, `restored-toggle-inspector`, …) to
/// their canonical command IDs.
pub fn resolve_command_id(raw: &str) -> &str {
    let trimmed = raw.trim();
    match trimmed {
        "journal.today" | "go.journal" | "go.journals" | "journals.today" => "go-journal",
        "go.calendar" => "go-calendar",
        "go.tasks" => "go-tasks",
        "go.flashcards" | "go.cards" => "go-flashcards",
        "go.habits" => "go-habits",
        "go.gym" => "go-gym",
        "go.canvas" => "go-canvas",
        "go.bases" => "go-bases",
        "go.pages" | "go.allPages" | "go.all-pages" => "go-all-pages",
        "go.tags" => "go-tags",
        "go.graph" => "go-graph",
        "go.search" => "go-search",
        "go.attachments" => "go-attachments",
        "go.agents" | "go.chat" | "go.code" => "go-agents",
        "go.projects" => "go-projects",
        "go.extensions" => "go-extensions",
        "go.settings" => "go-settings",
        "go.web" | "go.webViewer" | "go.web-viewer" => "go-web-viewer",
        "theme.toggle" => "toggle-theme",
        "outline.toggle" => "toggle-outline-style",
        "focus.toggle" | "view.focus" => "toggle-focus",
        "page.new" => "new-page",
        "folder.new" => "new-folder",
        "tab.new" => "new-tab",
        "page.move" => "move-page",
        "note.unique" | "page.unique" => "unique-note",
        "note.random" | "page.random" => "random-note",
        "sync.now" => "sync-now",
        "backup.now" => "backup-now",
        "vault.switch" => "switch-vault",
        "docs.open" | "help.docs" | "toggle-docs" => DOCS_COMMAND,
        other => {
            for entry in ui_only_commands() {
                if entry.id == other || entry.aliases.iter().any(|a| a == other) {
                    return entry.id.as_str();
                }
            }
            other
        }
    }
}

/// Shapes `commands.list` output from `brulion-app-shell` into the CLI's expected
/// `{ commands: [{ id, title, subtitle, shortcut, enabled, ... }] }` contract, including all
/// UI-only `CommandPalette` actions and desktop vault-image commands.
pub fn format_commands_response(raw: &serde_json::Value) -> serde_json::Value {
    let mut seen = std::collections::HashSet::<String>::new();
    let mut entries = raw
        .get("commands")
        .and_then(serde_json::Value::as_array)
        .map(|list| {
            list.iter()
                .map(|cmd| {
                    let id = cmd
                        .get("id")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("");
                    if !id.is_empty() {
                        seen.insert(id.to_owned());
                    }
                    let title = cmd
                        .get("title")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("");
                    let subtitle = cmd
                        .get("description")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("");
                    let shortcut = cmd
                        .get("shortcut")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("");
                    let group = cmd.get("group").cloned().unwrap_or(serde_json::Value::Null);
                    serde_json::json!({
                        "id": id,
                        "title": title,
                        "subtitle": subtitle,
                        "shortcut": shortcut,
                        "enabled": true,
                        "group": group,
                    })
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    for ui in ui_only_commands() {
        if seen.insert(ui.id.clone()) {
            entries.push(serde_json::json!({
                "id": ui.id,
                "title": ui.title,
                "subtitle": ui.subtitle,
                "shortcut": ui.shortcut,
                "enabled": true,
                "group": ui.group,
                "uiOnly": true,
            }));
        }
    }

    for (id, title, subtitle) in DESKTOP_IMAGE_COMMANDS {
        if seen.insert((*id).to_owned()) {
            entries.push(serde_json::json!({
                "id": id,
                "title": title,
                "subtitle": subtitle,
                "shortcut": "",
                "enabled": true,
                "group": "actions",
            }));
        }
    }

    let recent_ids = raw
        .get("recentIds")
        .cloned()
        .unwrap_or_else(|| serde_json::json!([]));
    serde_json::json!({
        "commands": entries,
        "recentIds": recent_ids,
    })
}

/// The palette's commands and views of extensions, from `extensions.list`: a command as
/// `ext.<extension>.<name>`, a view as `extview.<extension>.<name>` (docs/EXTENSIONS.md
/// "Commands", "Views"). Only what may run is there: a built-in or an extension of the notebook
/// that is switched on, and approved in the version on disk, or one loaded with `app load`.
fn extension_palette_entries(list: &serde_json::Value) -> Vec<serde_json::Value> {
    let text = |v: &serde_json::Value, key: &str| -> String {
        v.get(key)
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_owned()
    };
    let items = |v: &serde_json::Value, key: &str| -> Vec<serde_json::Value> {
        v.get(key)
            .and_then(serde_json::Value::as_array)
            .cloned()
            .unwrap_or_default()
    };
    let entry = |kind: &str, extension: &str, name: &str, title: &str, subtitle: &str| {
        let target = if kind == "ext" { "commandId" } else { "viewId" };
        serde_json::json!({
            "id": format!("{kind}.{extension}.{name}"),
            "title": title,
            "subtitle": subtitle,
            "shortcut": "",
            "enabled": true,
            "group": "extensions",
            "extensionId": extension,
            target: name,
        })
    };
    let mut out = Vec::new();
    for ext in items(list, "extensions") {
        let flag = |key: &str| ext.get(key).and_then(serde_json::Value::as_bool) == Some(true);
        if !flag("builtIn") || !flag("enabled") {
            continue;
        }
        for command in items(&ext, "commands") {
            out.push(entry(
                "ext",
                &text(&ext, "id"),
                &text(&command, "id"),
                &text(&command, "title"),
                &text(&ext, "name"),
            ));
        }
    }
    let overlay = list.get("overlay").unwrap_or(&serde_json::Value::Null);
    for (kind, key, name) in [
        ("ext", "commands", "commandId"),
        ("extview", "destinations", "viewId"),
    ] {
        for item in items(overlay, key) {
            out.push(entry(
                kind,
                &text(&item, "extension"),
                &text(&item, name),
                &text(&item, "label"),
                &text(&item, "extensionTitle"),
            ));
        }
    }
    out
}

/// Maps a CLI setting key (including Qt aliases and snake_case) to its canonical
/// `AppSettingsPatch` camelCase field name.
pub fn canonical_setting_key(raw: &str) -> Option<&'static str> {
    match raw.trim() {
        "language" | "ui/language" => Some("language"),
        "dark" => Some("dark"),
        "themeMode" | "theme_mode" | "theme" => Some("themeMode"),
        "newLook" | "new_look" => Some("newLook"),
        "accent" => Some("accent"),
        "customAccent" | "custom_accent" | "accentColor" => Some("customAccent"),
        "lightSurface" | "light_surface" => Some("lightSurface"),
        "darkSurface" | "dark_surface" => Some("darkSurface"),
        "outlineStyle" | "outline_style" => Some("outlineStyle"),
        "reduceMotion" | "reduce_motion" => Some("reduceMotion"),
        "interfaceScale" | "interface_scale" => Some("interfaceScale"),
        "density" => Some("density"),
        "uiFont" | "ui_font" | "fontUi" => Some("uiFont"),
        "readingFont" | "reading_font" | "fontEditor" => Some("readingFont"),
        "monoFont" | "mono_font" | "fontMono" => Some("monoFont"),
        "defaultNoteMode" | "default_note_mode" => Some("defaultNoteMode"),
        "remindersEnabled" | "reminders_enabled" => Some("remindersEnabled"),
        "snoozeMinutes" | "snooze_minutes" => Some("snoozeMinutes"),
        "alarmRingMinutes" | "alarm_ring_minutes" => Some("alarmRingMinutes"),
        "notifyMissed" | "notify_missed" => Some("notifyMissed"),
        "backgroundCheckMinutes" | "background_check_minutes" => Some("backgroundCheckMinutes"),
        "reminderSound" | "reminder_sound" => Some("reminderSound"),
        "alarmSound" | "alarm_sound" => Some("alarmSound"),
        "editorSourceMode" | "editor_source_mode" | "sourceMode" => Some("editorSourceMode"),
        "editorFont" | "editor_font" => Some("editorFont"),
        "editorFontSize" | "editor_font_size" => Some("editorFontSize"),
        "editorLineSpacing" | "editor_line_spacing" | "lineSpacing" => Some("editorLineSpacing"),
        "editorWidth" | "editor_width" => Some("editorWidth"),
        "taskStatusHistory" | "task_status_history" => Some("taskStatusHistory"),
        "wordCountShown" | "word_count_shown" => Some("wordCountShown"),
        "typewriterScrolling" | "typewriter_scrolling" => Some("typewriterScrolling"),
        "pictureFrames" | "picture_frames" => Some("pictureFrames"),
        "lightPictureBacking" | "light_picture_backing" => Some("lightPictureBacking"),
        "codeLineNumbers" | "code_line_numbers" => Some("codeLineNumbers"),
        "webPicturesShown" | "web_pictures_shown" => Some("webPicturesShown"),
        "autoLoadXEmbeds" | "auto_load_x_embeds" => Some("autoLoadXEmbeds"),
        "autoLoadYouTubeEmbeds" | "auto_load_youtube_embeds" | "autoLoadYoutubeEmbeds" => {
            Some("autoLoadYouTubeEmbeds")
        }
        "propertiesExpanded" | "properties_expanded" => Some("propertiesExpanded"),
        "vimMode" | "vim_mode" | "vim" => Some("vimMode"),
        "ocrEnabled" | "ocr_enabled" => Some("ocrEnabled"),
        "ocrFormats" | "ocr_formats" => Some("ocrFormats"),
        "ocrLanguages" | "ocr_languages" => Some("ocrLanguages"),
        "semanticModel" | "semantic_model" => Some("semanticModel"),
        "semanticAutoIndex" | "semantic_auto_index" => Some("semanticAutoIndex"),
        "whisperModel" | "whisper_model" => Some("whisperModel"),
        "whisperLanguage" | "whisper_language" => Some("whisperLanguage"),
        "whisperAutoTranscribe" | "whisper_auto_transcribe" => Some("whisperAutoTranscribe"),
        "whisperLiveDictation" | "whisper_live_dictation" => Some("whisperLiveDictation"),
        "extensionNotifications" | "extension_notifications" => Some("extensionNotifications"),
        "biometricUnlock" | "biometric_unlock" => Some("biometricUnlock"),
        "screenSecurity" | "screen_security" => Some("screenSecurity"),
        "backgroundLockMinutes" | "background_lock_minutes" => Some("backgroundLockMinutes"),
        "encryptionKeyTimeoutMinutes" | "encryption_key_timeout_minutes" => {
            Some("encryptionKeyTimeoutMinutes")
        }
        _ => None,
    }
}

/// Validates `{ key, value }` for `app set` against [`AppSettingsPatch`] and returns the
/// canonical key and patch payload `{ "patch": { key: value } }`.
pub fn parse_set_params(
    params: &serde_json::Value,
) -> Result<(&'static str, serde_json::Value), (String, String)> {
    let raw_key = params
        .get("key")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            (
                control_error::BAD_PARAMS.to_owned(),
                "set requires `key`".to_owned(),
            )
        })?;
    let value = params.get("value").cloned().ok_or_else(|| {
        (
            control_error::BAD_PARAMS.to_owned(),
            "set requires `value`".to_owned(),
        )
    })?;
    let Some(canonical) = canonical_setting_key(raw_key) else {
        return Err((
            control_error::BAD_PARAMS.to_owned(),
            format!("Unknown setting `{raw_key}`"),
        ));
    };
    let mut patch_obj = serde_json::Map::new();
    patch_obj.insert(canonical.to_owned(), value);
    let patch_val = serde_json::Value::Object(patch_obj);
    if let Err(err) = serde_json::from_value::<AppSettingsPatch>(patch_val.clone()) {
        return Err((
            control_error::BAD_PARAMS.to_owned(),
            format!("Invalid value for setting `{canonical}`: {err}"),
        ));
    }
    Ok((canonical, patch_val))
}

/// Formats `settings.get` (`AppSettingsSnapshot`) into the CLI's `{ settings: [...] }` list.
pub fn format_settings_response(snapshot: &serde_json::Value) -> serde_json::Value {
    struct EntryMeta {
        key: &'static str,
        group: &'static str,
        kind: &'static str,
        label: &'static str,
        options: &'static [&'static str],
    }
    const META: &[EntryMeta] = &[
        EntryMeta {
            key: "language",
            group: "general",
            kind: "enum",
            label: "Language",
            options: &["pl", "en", "de"],
        },
        EntryMeta {
            key: "themeMode",
            group: "appearance",
            kind: "enum",
            label: "Theme mode",
            options: &["system", "light", "dark"],
        },
        EntryMeta {
            key: "dark",
            group: "appearance",
            kind: "bool",
            label: "Dark theme",
            options: &[],
        },
        EntryMeta {
            key: "accent",
            group: "appearance",
            kind: "enum",
            label: "Accent color",
            options: &[
                "coral", "red", "blue", "green", "teal", "violet", "graphite", "custom",
            ],
        },
        EntryMeta {
            key: "customAccent",
            group: "appearance",
            kind: "string",
            label: "Custom accent color",
            options: &[],
        },
        EntryMeta {
            key: "lightSurface",
            group: "appearance",
            kind: "string",
            label: "Light surface",
            options: &[],
        },
        EntryMeta {
            key: "darkSurface",
            group: "appearance",
            kind: "string",
            label: "Dark surface",
            options: &[],
        },
        EntryMeta {
            key: "newLook",
            group: "appearance",
            kind: "bool",
            label: "New look",
            options: &[],
        },
        EntryMeta {
            key: "density",
            group: "appearance",
            kind: "enum",
            label: "Density",
            options: &["compact", "comfortable", "spacious"],
        },
        EntryMeta {
            key: "interfaceScale",
            group: "appearance",
            kind: "integer",
            label: "Interface scale",
            options: &[],
        },
        EntryMeta {
            key: "outlineStyle",
            group: "appearance",
            kind: "enum",
            label: "Outline style",
            options: &["dots", "lines"],
        },
        EntryMeta {
            key: "reduceMotion",
            group: "appearance",
            kind: "bool",
            label: "Reduce motion",
            options: &[],
        },
        EntryMeta {
            key: "uiFont",
            group: "appearance",
            kind: "string",
            label: "UI font",
            options: &[],
        },
        EntryMeta {
            key: "readingFont",
            group: "appearance",
            kind: "string",
            label: "Reading font",
            options: &[],
        },
        EntryMeta {
            key: "monoFont",
            group: "appearance",
            kind: "string",
            label: "Monospace font",
            options: &[],
        },
        EntryMeta {
            key: "defaultNoteMode",
            group: "editor",
            kind: "enum",
            label: "Default note mode",
            options: &["outline", "document"],
        },
        EntryMeta {
            key: "editorSourceMode",
            group: "editor",
            kind: "bool",
            label: "Editor source mode",
            options: &[],
        },
        EntryMeta {
            key: "editorFont",
            group: "editor",
            kind: "string",
            label: "Editor font",
            options: &[],
        },
        EntryMeta {
            key: "editorFontSize",
            group: "editor",
            kind: "integer",
            label: "Editor font size",
            options: &[],
        },
        EntryMeta {
            key: "editorLineSpacing",
            group: "editor",
            kind: "integer",
            label: "Editor line spacing",
            options: &[],
        },
        EntryMeta {
            key: "editorWidth",
            group: "editor",
            kind: "string",
            label: "Editor width",
            options: &[],
        },
        EntryMeta {
            key: "taskStatusHistory",
            group: "editor",
            kind: "bool",
            label: "Task status history",
            options: &[],
        },
        EntryMeta {
            key: "vimMode",
            group: "editor",
            kind: "bool",
            label: "Vim mode",
            options: &[],
        },
        EntryMeta {
            key: "wordCountShown",
            group: "editor",
            kind: "bool",
            label: "Show word count",
            options: &[],
        },
        EntryMeta {
            key: "typewriterScrolling",
            group: "editor",
            kind: "bool",
            label: "Typewriter scrolling",
            options: &[],
        },
        EntryMeta {
            key: "pictureFrames",
            group: "editor",
            kind: "bool",
            label: "Picture frames",
            options: &[],
        },
        EntryMeta {
            key: "lightPictureBacking",
            group: "editor",
            kind: "bool",
            label: "Light picture backing",
            options: &[],
        },
        EntryMeta {
            key: "codeLineNumbers",
            group: "editor",
            kind: "bool",
            label: "Code line numbers",
            options: &[],
        },
        EntryMeta {
            key: "webPicturesShown",
            group: "editor",
            kind: "bool",
            label: "Show remote web pictures",
            options: &[],
        },
        EntryMeta {
            key: "autoLoadXEmbeds",
            group: "editor",
            kind: "bool",
            label: "Auto-load embedded X posts",
            options: &[],
        },
        EntryMeta {
            key: "autoLoadYouTubeEmbeds",
            group: "editor",
            kind: "bool",
            label: "Auto-load embedded YouTube videos",
            options: &[],
        },
        EntryMeta {
            key: "propertiesExpanded",
            group: "editor",
            kind: "bool",
            label: "Expand note properties",
            options: &[],
        },
        EntryMeta {
            key: "remindersEnabled",
            group: "reminders",
            kind: "bool",
            label: "Reminders enabled",
            options: &[],
        },
        EntryMeta {
            key: "snoozeMinutes",
            group: "reminders",
            kind: "integer",
            label: "Snooze minutes",
            options: &[],
        },
        EntryMeta {
            key: "alarmRingMinutes",
            group: "reminders",
            kind: "integer",
            label: "Alarm ring minutes",
            options: &[],
        },
        EntryMeta {
            key: "notifyMissed",
            group: "reminders",
            kind: "bool",
            label: "Notify missed reminders",
            options: &[],
        },
        EntryMeta {
            key: "backgroundCheckMinutes",
            group: "reminders",
            kind: "integer",
            label: "Background reminder check minutes",
            options: &[],
        },
        EntryMeta {
            key: "reminderSound",
            group: "reminders",
            kind: "object",
            label: "Reminder sound",
            options: &[],
        },
        EntryMeta {
            key: "alarmSound",
            group: "reminders",
            kind: "object",
            label: "Alarm sound",
            options: &[],
        },
        EntryMeta {
            key: "ocrEnabled",
            group: "search",
            kind: "bool",
            label: "Attachment OCR enabled",
            options: &[],
        },
        EntryMeta {
            key: "ocrFormats",
            group: "search",
            kind: "array",
            label: "Attachment OCR formats",
            options: &[],
        },
        EntryMeta {
            key: "ocrLanguages",
            group: "search",
            kind: "string",
            label: "Attachment OCR languages",
            options: &[],
        },
        EntryMeta {
            key: "semanticModel",
            group: "search",
            kind: "string",
            label: "Semantic search model",
            options: &[],
        },
        EntryMeta {
            key: "semanticAutoIndex",
            group: "search",
            kind: "bool",
            label: "Semantic search auto-index",
            options: &[],
        },
        EntryMeta {
            key: "whisperModel",
            group: "speech",
            kind: "string",
            label: "Whisper speech model",
            options: &[],
        },
        EntryMeta {
            key: "whisperLanguage",
            group: "speech",
            kind: "string",
            label: "Whisper speech language",
            options: &[],
        },
        EntryMeta {
            key: "whisperAutoTranscribe",
            group: "speech",
            kind: "bool",
            label: "Auto-transcribe audio recordings",
            options: &[],
        },
        EntryMeta {
            key: "whisperLiveDictation",
            group: "speech",
            kind: "bool",
            label: "Whisper live dictation",
            options: &[],
        },
        EntryMeta {
            key: "extensionNotifications",
            group: "extensions",
            kind: "bool",
            label: "Extension notifications",
            options: &[],
        },
        EntryMeta {
            key: "biometricUnlock",
            group: "security",
            kind: "bool",
            label: "Biometric unlock",
            options: &[],
        },
        EntryMeta {
            key: "screenSecurity",
            group: "security",
            kind: "enum",
            label: "Screen security",
            options: &["off", "whileLocked", "always"],
        },
        EntryMeta {
            key: "backgroundLockMinutes",
            group: "security",
            kind: "integer",
            label: "Background lock timeout minutes",
            options: &[],
        },
        EntryMeta {
            key: "encryptionKeyTimeoutMinutes",
            group: "security",
            kind: "integer",
            label: "Encryption key timeout minutes",
            options: &[],
        },
    ];

    let mut list = Vec::with_capacity(META.len());
    for meta in META {
        if let Some(value) = snapshot.get(meta.key) {
            let mut item = serde_json::Map::new();
            item.insert("key".to_owned(), serde_json::Value::from(meta.key));
            item.insert("scope".to_owned(), serde_json::Value::from("device"));
            item.insert("group".to_owned(), serde_json::Value::from(meta.group));
            item.insert("kind".to_owned(), serde_json::Value::from(meta.kind));
            item.insert("label".to_owned(), serde_json::Value::from(meta.label));
            item.insert("value".to_owned(), value.clone());
            if !meta.options.is_empty() {
                item.insert(
                    "options".to_owned(),
                    serde_json::Value::Array(
                        meta.options
                            .iter()
                            .map(|o| serde_json::Value::from(*o))
                            .collect(),
                    ),
                );
            }
            list.push(serde_json::Value::Object(item));
        }
    }
    serde_json::json!({ "settings": list })
}

fn serde_to_variant(v: &serde_json::Value) -> Variant {
    match v {
        serde_json::Value::Null => Variant::Null,
        serde_json::Value::Bool(b) => Variant::Bool(*b),
        serde_json::Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                Variant::Int(i)
            } else {
                Variant::Double(n.as_f64().unwrap_or(0.0))
            }
        }
        serde_json::Value::String(s) => Variant::String(s.clone()),
        serde_json::Value::Array(arr) => Variant::List(arr.iter().map(serde_to_variant).collect()),
        serde_json::Value::Object(map) => {
            let mut out = VariantMap::new();
            for (k, val) in map {
                out.insert(k.clone(), serde_to_variant(val));
            }
            Variant::Map(out)
        }
    }
}

fn variant_to_serde(v: &Variant) -> serde_json::Value {
    match v {
        Variant::Null => serde_json::Value::Null,
        Variant::Bool(b) => serde_json::Value::Bool(*b),
        Variant::Int(i) => serde_json::Value::from(*i),
        Variant::Double(d) => serde_json::Value::from(*d),
        Variant::String(s) => serde_json::Value::String(s.clone()),
        Variant::StringList(list) => serde_json::Value::Array(
            list.iter()
                .cloned()
                .map(serde_json::Value::String)
                .collect(),
        ),
        Variant::List(list) => {
            serde_json::Value::Array(list.iter().map(variant_to_serde).collect())
        }
        Variant::Map(map) => {
            let mut obj = serde_json::Map::new();
            for (k, val) in map {
                obj.insert(k.clone(), variant_to_serde(val));
            }
            serde_json::Value::Object(obj)
        }
        Variant::Date(d) => serde_json::Value::String(d.to_string()),
        Variant::DateTime(dt) => serde_json::Value::String(dt.to_string()),
    }
}

fn variant_map_to_serde(map: &VariantMap) -> serde_json::Value {
    let mut obj = serde_json::Map::new();
    for (k, val) in map {
        obj.insert(k.clone(), variant_to_serde(val));
    }
    serde_json::Value::Object(obj)
}

/// Parses a `theme` `tokens` object into a validated [`ThemeLayer`].
pub fn parse_theme_tokens(tokens: &serde_json::Value) -> Result<ThemeLayer, (String, String)> {
    let Some(obj) = tokens.as_object() else {
        return Err((
            control_error::BAD_PARAMS.to_owned(),
            "theme `tokens` must be an object".to_owned(),
        ));
    };
    let mut map = VariantMap::new();
    for (k, v) in obj {
        map.insert(k.clone(), serde_to_variant(v));
    }
    theme_layer_from(&map).map_err(|why| (control_error::BAD_PARAMS.to_owned(), why))
}

/// The commands or views of an extension as `extensions.list` gives them: `{id, title}`.
fn pairs<'a>(of: impl Iterator<Item = (&'a String, &'a String)>) -> serde_json::Value {
    of.map(|(id, title)| serde_json::json!({ "id": id, "title": title }))
        .collect()
}

/// Adds to the answer of `extensions.list` what only the VM knows of each: whether it runs and what
/// is wrong with it, and what the code of a page registered.
fn add_what_the_vm_knows(answer: &mut serde_json::Value, known: &[ExtensionRuntimeDto]) {
    let listed = answer
        .get_mut("extensions")
        .and_then(serde_json::Value::as_array_mut);
    for entry in listed.into_iter().flatten() {
        let Some(vm) = known.iter().find(|k| entry["id"] == k.id.as_str()) else {
            continue;
        };
        let kind = match &vm.path {
            _ if vm.live.is_some() => "live",
            _ if vm.builtin => "builtin",
            Some(path) if brulion_util::paths::is_markdown(path) => "page",
            _ => "file",
        };
        entry["title"] = vm.name.as_str().into();
        entry["kind"] = kind.into();
        entry["state"] = vm.state.as_str().into();
        entry["message"] = vm.errors.join("\n").into();
        entry["permissions"] = serde_json::json!(vm.permissions);
        // (What the list knows of a built-in one or a plugin stays: it has descriptions and icons.)
        let of_vm = [
            (
                "commands",
                pairs(vm.commands.iter().map(|c| (&c.id, &c.label))),
            ),
            ("views", pairs(vm.views.iter().map(|v| (&v.id, &v.title)))),
        ];
        for (key, known) in of_vm {
            let listed = entry[key].as_array().is_some_and(|of| !of.is_empty());
            if !listed || vm.live.is_some() {
                entry[key] = known;
            }
        }
        entry["hooks"] = serde_json::json!(vm.hooks);
        if let Some(path) = &vm.path {
            entry["path"] = path.as_str().into();
        }
        if let Some(why) = &vm.reactions_stopped {
            entry["reactionsStopped"] = why.as_str().into();
        }
    }
    // (One that takes the place of a page or of a built-in one is told of in that one's row.)
    let live = answer
        .get_mut("live")
        .and_then(serde_json::Value::as_array_mut);
    for entry in live.into_iter().flatten() {
        let of = |k: &&ExtensionRuntimeDto| k.live.is_some() && entry["id"] == k.id.as_str();
        let Some(vm) = known.iter().find(of) else {
            continue;
        };
        entry["hooks"] = serde_json::json!(vm.hooks);
        if let Some(why) = &vm.reactions_stopped {
            entry["reactionsStopped"] = why.as_str().into();
        }
    }
}

fn theme_catalog_json() -> serde_json::Value {
    serde_json::Value::Array(
        theme_tokens()
            .into_iter()
            .map(|tok| {
                let kind = match tok.kind {
                    ThemeTokenKind::Color => "color",
                    ThemeTokenKind::Number => "number",
                    ThemeTokenKind::Font => "font",
                };
                let mut obj = serde_json::Map::new();
                obj.insert("name".to_owned(), serde_json::Value::from(tok.name));
                obj.insert("kind".to_owned(), serde_json::Value::from(kind));
                if tok.kind == ThemeTokenKind::Number {
                    obj.insert("min".to_owned(), serde_json::Value::from(tok.min));
                    obj.insert("max".to_owned(), serde_json::Value::from(tok.max));
                }
                serde_json::Value::Object(obj)
            })
            .collect(),
    )
}

fn map_rpc_error(err: RpcError) -> (String, String) {
    let code = match err.code.as_str() {
        "not_found" | "vault_not_found" => control_error::NOT_FOUND,
        "invalid_params" => control_error::BAD_PARAMS,
        "vault_not_open" => control_error::NOT_READY,
        "refused" => control_error::REFUSED,
        "unknown_method" => control_error::UNKNOWN_METHOD,
        "note_locked" => control_error::NOTE_LOCKED,
        "note_encrypted" => control_error::NOTE_ENCRYPTED,
        "conflict" => control_error::CONFLICT,
        _ => control_error::FAILED,
    };
    (code.to_owned(), err.message)
}

// ---------------------------------------------------------------------------
// Remote Control Method Dispatcher (all ~50 `brulion-ipc` control methods)
// ---------------------------------------------------------------------------

fn dispatch_backend_rpc<R: Runtime>(
    app: &AppHandle<R>,
    method: &str,
    params: serde_json::Value,
) -> Result<serde_json::Value, (String, String)> {
    let state = app.state::<Mutex<AppBackend>>();
    let mut backend = state.lock().unwrap_or_else(|e| e.into_inner());
    let res = backend.dispatch(method, params).map_err(map_rpc_error)?;
    for ev in backend.drain_events() {
        let _ = app.emit(SHELL_EVENT, ev);
    }
    Ok(res)
}

/// Shared backend RPC dispatcher for `extensions_vm` (`brulion.app`), emitting all resulting
/// `ShellEvent`s immediately.
pub(crate) fn app_dispatch_backend_rpc<R: Runtime>(
    app: &AppHandle<R>,
    method: &str,
    params: serde_json::Value,
) -> Result<serde_json::Value, String> {
    dispatch_backend_rpc(app, method, params).map_err(|(_, msg)| msg)
}

/// Collects the live command palette entries (backend commands + UI-only commands + offered
/// extension commands/views), excluding desktop vault-image commands that take raw path args.
pub(crate) fn collect_palette_commands<R: Runtime>(
    app: &AppHandle<R>,
) -> Result<Vec<serde_json::Value>, String> {
    let raw = app_dispatch_backend_rpc(app, "commands.list", serde_json::json!({}))?;
    let extensions = app_dispatch_backend_rpc(app, "extensions.list", serde_json::json!({}))?;
    let mut formatted = format_commands_response(&raw);
    let mut entries = formatted["commands"]
        .as_array_mut()
        .map(std::mem::take)
        .unwrap_or_default();
    entries.retain(|cmd| {
        let id = cmd
            .get("id")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("");
        !matches!(id, "vault-copy-image" | "vault-reveal-image")
    });
    entries.extend(extension_palette_entries(&extensions));
    Ok(entries)
}

/// Applies a validated `brulion.app.navigate(...)` request through the same window bridge used
/// by remote control and waits briefly for the window to reflect the route when a WebView exists.
pub(crate) fn app_dispatch_navigate<R: Runtime>(
    app: &AppHandle<R>,
    mut parsed: ParsedNavigate,
    raw_params: &serde_json::Value,
) -> Result<(), String> {
    if parsed.destination == "page"
        && let Some(raw_page) = parsed.page_id.clone()
        && let Some(state) = app.try_state::<Mutex<AppBackend>>()
    {
        let mut backend = state.lock().unwrap_or_else(|e| e.into_inner());
        if let Ok(resolved) = backend.resolve_open_ref(
            &raw_page,
            parsed.line,
            parsed.block_id.as_deref(),
            parsed.heading.as_deref(),
        ) {
            parsed.page_id = Some(resolved.path);
            if parsed.date.is_none() {
                parsed.date = resolved.date;
            }
            if parsed.block_id.is_none() {
                parsed.block_id = resolved.block_id;
            }
            if parsed.line.is_none() {
                parsed.line = resolved.line;
            }
            if parsed.heading.is_none() {
                parsed.heading = resolved.heading;
            }
        }
    }
    let route_json = parsed.to_route_json();
    let target_json = parsed.to_target_json();
    if let Some(ipc) = app.try_state::<IpcRuntime>() {
        if !parsed.side {
            let mut ui = ipc
                .shared
                .ui_state
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            ui.destination = parsed.destination.to_owned();
            ui.page_id = parsed.page_id.clone().unwrap_or_default();
            if parsed.destination != "page" {
                ui.page_title.clear();
            }
            ui.date = parsed.date.clone();
            ui.tag = parsed.tag.clone();
            ui.extension_id = parsed.extension_id.clone();
            ui.view_id = parsed.view_id.clone();
        }
        reveal_main_window(app);
        emit_kept_action(
            app,
            &ipc.shared,
            serde_json::json!({
                "action": "navigate",
                "destination": parsed.destination,
                "side": parsed.side,
                "target": target_json,
                "params": raw_params,
            }),
        );
        ipc.shared.record_event("route", route_json);
        if app.get_webview_window(crate::tray::MAIN_WINDOW).is_some() {
            if !parsed.side {
                let _ = ipc.request_ui_blocking(
                    app,
                    "waitFor",
                    serde_json::json!({ "route": target_json, "ms": 1500 }),
                    Duration::from_millis(2000),
                );
            } else {
                let _ = ipc.request_ui_blocking(
                    app,
                    UI_SETTLE_METHOD,
                    serde_json::json!({ "quietMs": 50, "maxMs": 800 }),
                    Duration::from_millis(1200),
                );
            }
        }
    } else {
        reveal_main_window(app);
        let _ = app.emit(
            IPC_ACTION_EVENT,
            serde_json::json!({
                "action": "navigate",
                "destination": parsed.destination,
                "side": parsed.side,
                "target": target_json,
                "params": raw_params,
            }),
        );
    }
    Ok(())
}

/// Applies `brulion.app.open(page, { line?, side? })`: resolves an existing page (or creates a
/// missing one via `page.followLink`, respecting encrypted pages), emits the window open action,
/// and settles when a live WebView is present.
pub(crate) fn app_dispatch_open<R: Runtime>(
    app: &AppHandle<R>,
    page: &str,
    line: Option<i64>,
    side: bool,
) -> Result<(), String> {
    let resolved = {
        let state = app.state::<Mutex<AppBackend>>();
        let mut backend = state.lock().unwrap_or_else(|e| e.into_inner());
        match backend.resolve_open_ref(page, line, None, None) {
            Ok(found) => found,
            Err(_) => {
                // Create missing note as a wikilink would (refusing collisions with encrypted notes).
                let followed = backend
                    .dispatch(
                        "page.followLink",
                        serde_json::json!({ "target": page, "createIfMissing": true }),
                    )
                    .map_err(|e| e.message)?;
                for ev in backend.drain_events() {
                    let _ = app.emit(SHELL_EVENT, ev);
                }
                let created_path = followed
                    .get("pageId")
                    .or_else(|| followed.get("path"))
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or(page)
                    .to_owned();
                backend
                    .resolve_open_ref(&created_path, line, None, None)
                    .map_err(|e| e.message)?
            }
        }
    };

    let mut target = if resolved.view == "journal" {
        let mut t = serde_json::json!({ "destination": "journal" });
        if let Some(date) = &resolved.date {
            t["date"] = serde_json::Value::String(date.clone());
        }
        t
    } else {
        let mut t = serde_json::json!({
            "destination": resolved.view,
            "pageId": resolved.path,
        });
        if let Some(block_id) = &resolved.block_id {
            t["blockId"] = serde_json::Value::String(block_id.clone());
        }
        if let Some(l) = resolved.line {
            t["line"] = serde_json::Value::from(l);
        }
        if let Some(heading) = &resolved.heading {
            t["heading"] = serde_json::Value::String(heading.clone());
        }
        t
    };

    let action_payload = if resolved.view == "journal" {
        serde_json::json!({
            "action": "navigate",
            "destination": "journal",
            "side": side,
            "target": target,
            "params": { "page": page, "line": line, "side": side },
        })
    } else {
        serde_json::json!({
            "action": "open",
            "id": resolved.path,
            "path": resolved.path,
            "side": side,
            "target": target,
            "params": { "page": page, "line": line, "side": side },
        })
    };

    if let Some(ipc) = app.try_state::<IpcRuntime>() {
        if !side {
            let mut ui = ipc
                .shared
                .ui_state
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            ui.destination = resolved.view.clone();
            if resolved.view == "page" {
                ui.page_id = resolved.path.clone();
                ui.page_title = resolved.title.clone();
            } else {
                ui.page_id.clear();
                ui.page_title.clear();
            }
            ui.date = resolved.date.clone();
        }
        reveal_main_window(app);
        emit_kept_action(app, &ipc.shared, action_payload);
        if app.get_webview_window(crate::tray::MAIN_WINDOW).is_some() {
            if !side {
                let wait_route = if resolved.view == "page" {
                    serde_json::json!({ "destination": "page", "pageId": resolved.path })
                } else {
                    target.take()
                };
                let _ = ipc.request_ui_blocking(
                    app,
                    "waitFor",
                    serde_json::json!({ "route": wait_route, "ms": 1500 }),
                    Duration::from_millis(2000),
                );
            } else {
                let _ = ipc.request_ui_blocking(
                    app,
                    UI_SETTLE_METHOD,
                    serde_json::json!({ "quietMs": 50, "maxMs": 800 }),
                    Duration::from_millis(1200),
                );
            }
        }
    } else {
        reveal_main_window(app);
        let _ = app.emit(IPC_ACTION_EVENT, action_payload);
    }
    Ok(())
}

/// Applies `brulion.app.back()` via the window's `nav-back` command and settles when a WebView
/// is present.
pub(crate) fn app_dispatch_back<R: Runtime>(app: &AppHandle<R>) -> Result<(), String> {
    let _ = app.emit(
        IPC_ACTION_EVENT,
        serde_json::json!({
            "action": "command",
            "id": "nav-back",
            "params": {},
        }),
    );
    if let Some(ipc) = app.try_state::<IpcRuntime>()
        && app.get_webview_window(crate::tray::MAIN_WINDOW).is_some()
    {
        let _ = ipc.request_ui_blocking(
            app,
            UI_SETTLE_METHOD,
            serde_json::json!({ "quietMs": 80, "maxMs": 1200 }),
            Duration::from_millis(1600),
        );
    }
    Ok(())
}

/// Applies `brulion.app.run(id)` through the same palette command dispatch as remote control.
pub(crate) fn app_dispatch_run_command<R: Runtime>(
    app: &AppHandle<R>,
    raw_id: &str,
) -> Result<(), String> {
    let raw_id = raw_id.trim();
    if raw_id.is_empty() {
        return Err("brulion.app.run: command id is empty".to_owned());
    }
    if parse_ipc_image_command(raw_id, None).is_some() {
        return Err(format!(
            "brulion.app.run: command “{raw_id}” cannot be run from an extension"
        ));
    }

    if raw_id.starts_with("ext.") || raw_id.starts_with("extview.") {
        let list = app_dispatch_backend_rpc(app, "extensions.list", serde_json::json!({}))?;
        let Some(entry) = extension_palette_entries(&list)
            .into_iter()
            .find(|e| e["id"] == raw_id)
        else {
            return Err(format!("No extension offers “{raw_id}” now"));
        };
        let _ = app.emit(
            IPC_ACTION_EVENT,
            serde_json::json!({
                "action": "extension",
                "id": raw_id,
                "params": {
                    "extensionId": entry["extensionId"],
                    "commandId": entry["commandId"],
                    "viewId": entry["viewId"],
                },
            }),
        );
        return Ok(());
    }

    let canonical_id = resolve_command_id(raw_id);
    if canonical_id == DOCS_COMMAND {
        if let Some(ipc) = app.try_state::<IpcRuntime>()
            && app.get_webview_window(crate::tray::MAIN_WINDOW).is_some()
        {
            let _ = ipc.request_ui_blocking(
                app,
                UI_DOCS_METHOD,
                serde_json::json!({}),
                Duration::from_secs(5),
            )?;
            return Ok(());
        }
        let _ = app.emit(
            IPC_ACTION_EVENT,
            serde_json::json!({
                "action": "command",
                "id": DOCS_COMMAND,
                "params": {},
            }),
        );
        return Ok(());
    }

    if is_ui_only_command(canonical_id) || canonical_id == "sync-now" {
        let _ = app.emit(
            IPC_ACTION_EVENT,
            serde_json::json!({
                "action": "command",
                "id": canonical_id,
                "params": {},
            }),
        );
        if let Some(ipc) = app.try_state::<IpcRuntime>()
            && app.get_webview_window(crate::tray::MAIN_WINDOW).is_some()
        {
            let _ = ipc.request_ui_blocking(
                app,
                UI_SETTLE_METHOD,
                serde_json::json!({ "quietMs": 80, "maxMs": 1200 }),
                Duration::from_millis(1600),
            );
        }
        return Ok(());
    }

    let res = app_dispatch_backend_rpc(
        app,
        "commands.run",
        serde_json::json!({ "commandId": canonical_id }),
    )?;
    if matches!(
        canonical_id,
        "toggle-focus" | "switch-vault" | "move-page" | "new-folder"
    ) {
        let _ = app.emit(
            IPC_ACTION_EVENT,
            serde_json::json!({
                "action": "command",
                "id": canonical_id,
                "params": {},
            }),
        );
    }

    let nav_dest = res
        .get("navigate")
        .and_then(|nav| nav.get("destination"))
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned);
    let nav_page_id = res
        .get("navigate")
        .and_then(|nav| nav.get("pageId"))
        .and_then(serde_json::Value::as_str)
        .unwrap_or("")
        .to_owned();

    if let Some(ipc) = app.try_state::<IpcRuntime>() {
        if let Some(dest) = nav_dest.as_deref() {
            let mut ui = ipc
                .shared
                .ui_state
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            ui.destination = dest.to_owned();
            ui.page_id = nav_page_id.clone();
            if dest != "page" {
                ui.page_title.clear();
            }
        }
        if app.get_webview_window(crate::tray::MAIN_WINDOW).is_some() {
            if let Some(dest) = nav_dest {
                let mut route = serde_json::json!({ "destination": dest });
                if !nav_page_id.is_empty() {
                    route["pageId"] = serde_json::Value::String(nav_page_id);
                }
                let _ = ipc.request_ui_blocking(
                    app,
                    "waitFor",
                    serde_json::json!({ "route": route, "ms": 1500 }),
                    Duration::from_millis(2000),
                );
            } else {
                let _ = ipc.request_ui_blocking(
                    app,
                    UI_SETTLE_METHOD,
                    serde_json::json!({ "quietMs": 60, "maxMs": 1000 }),
                    Duration::from_millis(1400),
                );
            }
        }
    }
    Ok(())
}

/// Applies `brulion.app.toast(text, { tone?, button? })` via `ShellEvent::Toast`.
pub(crate) fn app_dispatch_toast<R: Runtime>(
    app: &AppHandle<R>,
    extension: &str,
    text: &str,
    tone: Option<&str>,
    button: Option<(&str, &str)>,
) -> Result<(), String> {
    static NEXT_TOAST_ID: AtomicU64 = AtomicU64::new(1);
    let mapped_tone = match tone.unwrap_or("") {
        "success" => ToastTone::Success,
        "warning" => ToastTone::Warning,
        "danger" | "error" => ToastTone::Danger,
        _ => ToastTone::Neutral,
    };
    let (action_label, action_command_id) = match button {
        Some((label, command)) if !label.is_empty() && !command.is_empty() => (
            Some(label.to_owned()),
            Some(format!("ext-cmd:{extension}\t{command}")),
        ),
        _ => (None, None),
    };
    let ev = ShellEvent::Toast {
        id: format!(
            "ext-app-toast-{}",
            NEXT_TOAST_ID.fetch_add(1, Ordering::Relaxed)
        ),
        message: text.to_owned(),
        tone: Some(mapped_tone),
        action_label,
        action_command_id,
    };
    app.emit(SHELL_EVENT, ev)
        .map_err(|e| format!("Failed to emit extension toast: {e}"))?;
    Ok(())
}

/// An error answer of the control protocol: its code, message and details.
#[derive(Debug, Clone, PartialEq)]
pub struct MethodFailure {
    pub code: String,
    pub message: String,
    pub details: serde_json::Value,
}

impl MethodFailure {
    fn new(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.to_owned(),
            message: message.into(),
            details: serde_json::Value::Null,
        }
    }

    fn with_details(mut self, details: serde_json::Value) -> Self {
        self.details = details;
        self
    }
}

impl From<(String, String)> for MethodFailure {
    fn from((code, message): (String, String)) -> Self {
        Self {
            code,
            message,
            details: serde_json::Value::Null,
        }
    }
}

/// What the answer of the window is turned into.
#[derive(Debug, Clone, PartialEq)]
enum UiThen {
    /// The request's answer, as it is.
    Answer,
    /// `state`: what the window shows goes into what the shell knows (answered without it when
    /// the window does not answer: the page may still be loading).
    State(serde_json::Value),
    /// `screenshot`: the page settled, its picture is written to this file.
    Screenshot(PathBuf),
    /// `setProperty`: the change is noted for `changes` and `revert`.
    SetProperty { client: String },
    /// `command` with [`DOCS_COMMAND`], asked for as `id`: the answer of every command, with the
    /// view the window shows then.
    Docs { id: String },
}

/// A request passed on to the window.
#[derive(Debug, Clone, PartialEq)]
struct UiCall {
    method: &'static str,
    params: serde_json::Value,
    /// How long the window has to answer.
    timeout: Duration,
    then: UiThen,
}

/// What a control request leads to: its answer at once, an `events` long-poll, a multi-step UI
/// `revert`, a long-poll `chatLive`, a `chatWait` for the end of a conversation's turn, or a
/// request for the window.
#[derive(Debug)]
enum Dispatched {
    Ready(Result<serde_json::Value, MethodFailure>),
    Events {
        since: Option<u64>,
        wait: Duration,
    },
    RevertUi(RevertPlan),
    ChatLive {
        since: i64,
        timeout: Duration,
        path: Option<String>,
    },
    ChatWait {
        path: String,
        timeout: Duration,
    },
    Window(UiCall),
}

/// Passes a request on to the window (`web/src/shell/ipcDomBridge.ts`): its number, which the
/// answer (`ipc_ui_reply`) carries.
fn emit_ui_request<R: Runtime>(
    app: &AppHandle<R>,
    shared: &IpcShared,
    method: &str,
    params: &serde_json::Value,
) -> Result<u64, MethodFailure> {
    let req_id = shared.next_ui_req_id.fetch_add(1, Ordering::Relaxed);
    let payload = IpcUiRequestPayload {
        req_id,
        method: method.to_owned(),
        params: params.clone(),
    };
    app.emit(IPC_UI_REQUEST_EVENT, &payload).map_err(|e| {
        MethodFailure::new(
            control_error::NOT_READY,
            format!("The window cannot be reached: {e}"),
        )
    })?;
    Ok(req_id)
}

/// How long the window has for a method: a little less than `brulion-cli` waits itself (20 s; a
/// wait its own time, typing by its length), so the client hears `timeout` from the app.
pub fn ui_timeout(method: &str, params: &serde_json::Value) -> Duration {
    let ms = |key: &str, default: u64| {
        params
            .get(key)
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(default)
    };
    let millis = match method {
        "waitFor" => ms("ms", 5000).min(120_000) + 5_000,
        "type" => {
            let chars = params
                .get("text")
                .and_then(serde_json::Value::as_str)
                .map_or(0, |t| u64::try_from(t.chars().count()).unwrap_or(u64::MAX));
            chars.saturating_mul(30).saturating_add(25_000).min(900_000)
        }
        "longPress" => ms("ms", 800).min(10_000) + 15_000,
        "drag" => ms("holdMs", 0).min(10_000) + 15_000,
        _ => 15_000,
    };
    Duration::from_millis(millis)
}

/// A control request's parameters as the window takes them: a `waitFor` route becomes the
/// frontend's `NavigateTarget` (`{destination, pageId, tag, date}`), its page resolved in the
/// notebook as `navigate` resolves it.
fn window_params<R: Runtime>(
    app: &AppHandle<R>,
    method: &str,
    params: &serde_json::Value,
) -> Result<serde_json::Value, MethodFailure> {
    if method != "waitFor" {
        return Ok(params.clone());
    }
    let Some(route) = params.get("route") else {
        return Ok(params.clone());
    };
    let mut parsed =
        parse_navigate_params(&serde_json::json!({ "route": route })).map_err(|f| {
            MethodFailure::from(f).with_details(serde_json::json!({ "param": "route" }))
        })?;
    if parsed.destination == "page"
        && let Some(raw_page) = parsed.page_id.clone()
        && let Some(state) = app.try_state::<Mutex<AppBackend>>()
    {
        let mut backend = state.lock().unwrap_or_else(|e| e.into_inner());
        if let Ok(resolved) = backend.resolve_open_ref(&raw_page, None, None, None) {
            parsed.page_id = Some(resolved.path);
        }
    }
    let mut out = params.clone();
    out["route"] = parsed.to_target_json();
    Ok(out)
}

/// The window's answer as the request's: its result, its error, or `timeout` without one.
fn window_result(
    method: &str,
    answer: Option<IpcUiReplyPayload>,
) -> Result<serde_json::Value, MethodFailure> {
    match answer {
        Some(a) if a.ok => Ok(a.result),
        Some(a) => Err(MethodFailure {
            code: a
                .error_code
                .unwrap_or_else(|| control_error::FAILED.to_owned()),
            message: a
                .error_message
                .unwrap_or_else(|| "The window could not do that".to_owned()),
            details: a.error_details.unwrap_or(serde_json::Value::Null),
        }),
        None => Err(MethodFailure::new(
            control_error::TIMEOUT,
            format!("The window did not answer `{method}` in time"),
        )),
    }
}

/// What the window shows (`uiState`) put into what the shell knows of the app.
pub fn merge_window_state(
    mut base: serde_json::Value,
    window: Option<&serde_json::Value>,
) -> serde_json::Value {
    let Some(shown) = window.and_then(serde_json::Value::as_object) else {
        return base;
    };
    for key in [
        "currentRoute",
        "canGoBack",
        "focusedItem",
        "openPopups",
        "lastToasts",
        "window",
        "touchUi",
        "qaCoverage",
        "layoutHealth",
    ] {
        if let Some(value) = shown.get(key) {
            base[key] = value.clone();
        }
    }
    if let Some(errors) = shown.get("jsErrors") {
        base["jsErrors"] = redact_js_errors(errors);
    }
    base
}

/// The page's uncaught errors (`jsErrors`) with the event log's redaction applied to every
/// message: an error's text can quote an address or a header, and `state` holds nothing secret.
fn redact_js_errors(errors: &serde_json::Value) -> serde_json::Value {
    let mut errors = errors.clone();
    if let Some(entries) = errors
        .get_mut("entries")
        .and_then(serde_json::Value::as_array_mut)
    {
        for entry in entries {
            let redacted = entry
                .get("message")
                .and_then(serde_json::Value::as_str)
                .map(brulion_log::redact);
            if let Some(message) = redacted {
                entry["message"] = message.into();
            }
        }
    }
    errors
}

/// The file a screenshot goes to: the path asked for (absolute, `.png`, in a folder that
/// exists) or a new file in `<runtime>/brulion-screenshots/` — the user's private runtime
/// folder, never the shared temp folder, where another user could read the notes shown.
pub fn screenshot_file(
    params: &serde_json::Value,
    runtime: &str,
    stamp: &str,
) -> Result<PathBuf, MethodFailure> {
    let bad = |message: String| {
        MethodFailure::new(control_error::BAD_PARAMS, message)
            .with_details(serde_json::json!({ "param": "path" }))
    };
    let asked = params
        .get("path")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    if asked.is_empty() {
        if runtime.is_empty() {
            return Err(bad(
                "There is no private runtime folder ($XDG_RUNTIME_DIR): give a path".to_owned(),
            ));
        }
        return Ok(Path::new(runtime)
            .join("brulion-screenshots")
            .join(format!("screenshot-{stamp}.png")));
    }
    let path = Path::new(asked);
    if !path.is_absolute() {
        return Err(bad("The path is absolute".to_owned()));
    }
    if !asked.to_ascii_lowercase().ends_with(".png") {
        return Err(bad("The path ends with .png".to_owned()));
    }
    let folder = path.parent().unwrap_or(Path::new("/"));
    if !folder.is_dir() {
        return Err(bad(format!(
            "The folder {} does not exist",
            folder.display()
        )));
    }
    Ok(path.to_path_buf())
}

/// Writes a screenshot: a folder of its own in the runtime folder is made owner-only, the file
/// replaces one that is there in one step.
fn write_screenshot(path: &Path, png: &[u8]) -> Result<(), MethodFailure> {
    let failed = |e: std::io::Error| {
        MethodFailure::new(
            control_error::FAILED,
            format!("Could not write {}: {e}", path.display()),
        )
        .with_details(serde_json::json!({ "path": path }))
    };
    if let Some(folder) = path.parent()
        && !folder.is_dir()
    {
        std::fs::create_dir_all(folder).map_err(failed)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o700));
        }
    }
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let partial = path.with_file_name(format!(".{name}.{}.part", std::process::id()));
    std::fs::write(&partial, png).map_err(failed)?;
    std::fs::rename(&partial, path).map_err(|e| {
        let _ = std::fs::remove_file(&partial);
        failed(e)
    })
}

/// The main window's picture written to `path`: `{path, width, height, devicePixelRatio}`.
fn take_screenshot<R: Runtime>(
    app: &AppHandle<R>,
    path: &Path,
    pixel_ratio: Option<f64>,
) -> Result<serde_json::Value, MethodFailure> {
    use crate::webview_capture::CaptureError;

    let Some(window) = app.get_webview_window(crate::tray::MAIN_WINDOW) else {
        return Err(MethodFailure::new(
            control_error::NOT_READY,
            "The window is not there yet",
        ));
    };
    if !window.is_visible().unwrap_or(false) {
        return Err(MethodFailure::new(
            control_error::NOT_READY,
            "The window is not on screen (Brulion is hidden in the tray): it can be captured once \
             it is shown",
        )
        .with_details(serde_json::json!({ "reason": "not_visible" })));
    }
    let picture = crate::webview_capture::capture_window(&window, Duration::from_secs(10))
        .map_err(|e| match e {
            CaptureError::Unsupported => MethodFailure::new(
                control_error::FAILED,
                "Screenshots are not available on this platform yet",
            )
            .with_details(serde_json::json!({ "reason": "unsupported" })),
            other => MethodFailure::new(
                control_error::FAILED,
                format!("The window could not be captured: {other}"),
            ),
        })?;
    write_screenshot(path, &picture.png)?;
    let ratio = pixel_ratio
        .or_else(|| window.scale_factor().ok())
        .unwrap_or(1.0);
    Ok(serde_json::json!({
        "path": path,
        "width": picture.width,
        "height": picture.height,
        "devicePixelRatio": ratio,
    }))
}

/// Turns the window's answer (`None`: none came in time) into the request's.
fn finish_ui_call<R: Runtime>(
    app: &AppHandle<R>,
    shared: &IpcShared,
    method: &str,
    then: UiThen,
    answer: Option<IpcUiReplyPayload>,
) -> Result<serde_json::Value, MethodFailure> {
    match then {
        UiThen::Answer => window_result(method, answer),
        UiThen::State(base) => {
            let shown = answer.filter(|a| a.ok).map(|a| a.result);
            Ok(state_told(
                merge_window_state(base, shown.as_ref()),
                backend_is_locked(app),
            ))
        }
        UiThen::Screenshot(path) => {
            let ratio = answer
                .as_ref()
                .filter(|a| a.ok)
                .and_then(|a| a.result.get("devicePixelRatio"))
                .and_then(serde_json::Value::as_f64);
            take_screenshot(app, &path, ratio)
        }
        UiThen::SetProperty { client } => {
            let result = window_result(method, answer)?;
            let side = |key: &str| {
                serde_json::json!({
                    "handle": result.get("handle"),
                    "name": result.get("name"),
                    "value": result.get(key),
                })
            };
            let prop_key = result
                .get("name")
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned);
            shared.record_change(
                "setProperty",
                &client,
                prop_key,
                side("before"),
                side("after"),
            );
            shared.record_event(
                "live",
                serde_json::json!({ "action": "setProperty", "client": client }),
            );
            Ok(result)
        }
        UiThen::Docs { id } => {
            let result = window_result(method, answer)?;
            Ok(serde_json::json!({
                "ok": true,
                "id": id,
                "commandId": DOCS_COMMAND,
                "route": result.get("route"),
                "message": serde_json::Value::Null,
                "navigate": serde_json::Value::Null,
            }))
        }
    }
}

/// What the shell knows of the app for `state` (the window adds what it shows).
fn state_base<R: Runtime>(app: &AppHandle<R>, shared: &IpcShared) -> serde_json::Value {
    let ui = shared
        .ui_state
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    let boot = dispatch_backend_rpc(app, "app.bootstrap", serde_json::json!({}))
        .unwrap_or_else(|_| serde_json::json!({}));
    let vault_path = boot
        .get("vaultPath")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("");
    let vault_name = boot
        .get("vaultName")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("");
    let is_docs = boot
        .get("isDocsVault")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false);
    let destination = if ui.destination.is_empty() {
        "journal"
    } else {
        ui.destination.as_str()
    };
    let mut current_route = serde_json::json!({ "view": destination });
    if !ui.page_id.is_empty() {
        current_route["path"] = serde_json::Value::String(ui.page_id.clone());
    }
    let blood_engine = app
        .try_state::<Mutex<AppBackend>>()
        .map(|state| {
            let backend = state.lock().unwrap_or_else(|e| e.into_inner());
            serde_json::to_value(backend.blood_engine_status()).unwrap_or(serde_json::Value::Null)
        })
        .unwrap_or(serde_json::Value::Null);
    serde_json::json!({
        "status": "ready",
        "ready": true,
        "version": env!("CARGO_PKG_VERSION"),
        "platform": std::env::consts::OS,
        "bloodEngine": blood_engine,
        "vault": {
            "path": vault_path,
            "name": vault_name,
            "documentation": is_docs,
        },
        "vaultPath": vault_path,
        "vaultName": vault_name,
        "currentRoute": current_route,
        "destination": destination,
        "pageId": ui.page_id,
        "pageTitle": ui.page_title,
        "focused": ui.focused,
        "theme": {
            "dark": boot.get("dark").and_then(serde_json::Value::as_bool).unwrap_or(true),
            "accent": boot.get("accent").and_then(serde_json::Value::as_str).unwrap_or("coral"),
        },
        "language": boot.get("language").and_then(serde_json::Value::as_str).unwrap_or("pl"),
    })
}

/// What `state` tells of a locked app as it is; `state_told` adds what it tells in part. A list of
/// what may be told, not of what may not: what `state` learns later stays behind the lock until it
/// is written here.
const STATE_WHEN_LOCKED: &[&str] = &[
    "status",
    "ready",
    "version",
    "platform",
    "vault",
    "vaultPath",
    "vaultName",
    "destination",
    "focused",
    "theme",
    "language",
    "window",
    "touchUi",
];

/// `state` as a script hears it, with `locked`. Of a locked app neither names nor texts of notes:
/// not the open page, nor what stands behind the lock (a dialog's title, a toast, the field that
/// had the focus, the elements a layout check names). Of the page's errors it hears how many there
/// were: their text may hold a note's.
fn state_told(mut state: serde_json::Value, locked: bool) -> serde_json::Value {
    if locked {
        let mut told = serde_json::Map::new();
        for key in STATE_WHEN_LOCKED {
            if let Some(value) = state.get(*key) {
                told.insert((*key).to_owned(), value.clone());
            }
        }
        told.insert("pageId".to_owned(), "".into());
        told.insert("pageTitle".to_owned(), "".into());
        let view = state
            .pointer("/currentRoute/view")
            .cloned()
            .unwrap_or_default();
        told.insert(
            "currentRoute".to_owned(),
            serde_json::json!({ "view": view }),
        );
        if let Some(popups) = state
            .get("openPopups")
            .and_then(serde_json::Value::as_array)
        {
            let lock: Vec<_> = popups
                .iter()
                .filter(|p| p.get("objectName").is_some_and(|n| n == LOCK_SCREEN_OBJECT))
                .cloned()
                .collect();
            told.insert("openPopups".to_owned(), lock.into());
        }
        if let Some(errors) = state.get("jsErrors") {
            told.insert(
                "jsErrors".to_owned(),
                serde_json::json!({
                    "since": errors["since"],
                    "count": errors["count"],
                    "ignored": errors["ignored"],
                    "entries": [],
                }),
            );
        }
        state = told.into();
    }
    state["locked"] = locked.into();
    state
}

/// The lock screen's object name (`web/src/shell/LockScreenOverlay.tsx`).
const LOCK_SCREEN_OBJECT: &str = "lock-screen-overlay";

/// Whether App Lock is in front of the app.
pub(crate) fn backend_is_locked<R: Runtime>(app: &AppHandle<R>) -> bool {
    app.try_state::<Mutex<AppBackend>>()
        .is_some_and(|state| state.lock().unwrap_or_else(|e| e.into_inner()).is_locked())
}

/// Whether the app may be locked, for what must not wait: a backend at work counts as locked.
#[cfg(any(desktop, test))]
pub(crate) fn backend_may_be_locked<R: Runtime>(app: &AppHandle<R>) -> bool {
    use std::sync::TryLockError;
    app.try_state::<Mutex<AppBackend>>()
        .is_some_and(|state| match state.try_lock() {
            Ok(backend) => backend.is_locked(),
            Err(TryLockError::Poisoned(e)) => e.into_inner().is_locked(),
            Err(TryLockError::WouldBlock) => true,
        })
}

fn method_allowed_when_locked(method: &str) -> bool {
    matches!(method, "hello" | "state" | "quit")
}

fn locked_failure() -> MethodFailure {
    MethodFailure::new(
        "locked",
        "Brulion is locked; unlock the app before invoking IPC commands",
    )
}

/// The command a `command` request names, as it was written.
fn command_id(params: &serde_json::Value) -> &str {
    params
        .get("id")
        .or_else(|| params.get("command"))
        .and_then(serde_json::Value::as_str)
        .map_or("", str::trim)
}

// ---------------------------------------------------------------------------
// Test-harness pool reset (`command test-pool-reset <folder>`)
// ---------------------------------------------------------------------------

/// The `command` a test harness runs to give an app that is already running to the next test:
/// it leaves the open notebook for a new, empty folder and forgets what the last test left in the
/// app (`tests/desktop/lib/app.mjs`, "pooled" suites). Refused unless the process was started with
/// [`POOL_ENV`] set.
#[cfg(any(
    all(unix, not(any(target_os = "android", target_os = "ios"))),
    windows,
    test,
    feature = "e2e"
))]
const POOL_RESET_COMMAND: &str = "test-pool-reset";

/// The environment variable of the process that is run by a test harness which resets it between
/// tests. Nothing but that process's parent can set it, so the reset is no remote-control
/// capability of a client that connects later.
#[cfg(any(
    all(unix, not(any(target_os = "android", target_os = "ios"))),
    windows,
    test,
    feature = "e2e"
))]
const POOL_ENV: &str = "BRULION_E2E_POOL";

/// How long a reset waits for the reloaded page to be listening again.
#[cfg(any(
    all(unix, not(any(target_os = "android", target_os = "ios"))),
    windows,
    test,
    feature = "e2e"
))]
const POOL_RELOAD_TIMEOUT: Duration = Duration::from_secs(60);

/// The folder a reset moves the app to, if `arg` names an acceptable one: an absolute path of an
/// existing, empty folder inside `temp_root` (a harness makes it for the test; nobody's notebook
/// is ever taken, nor is anything put into a folder that holds something), and only when the
/// process was started for it (`enabled`).
#[cfg(any(
    all(unix, not(any(target_os = "android", target_os = "ios"))),
    windows,
    test,
    feature = "e2e"
))]
fn pool_reset_target(
    enabled: bool,
    arg: Option<&str>,
    temp_root: &Path,
) -> Result<PathBuf, MethodFailure> {
    if !enabled {
        return Err(MethodFailure::new(
            control_error::REFUSED,
            format!("{POOL_RESET_COMMAND} is off: start the app with {POOL_ENV}=1"),
        ));
    }
    let bad = |message: &str| {
        MethodFailure::new(control_error::BAD_PARAMS, message)
            .with_details(serde_json::json!({ "param": "arg" }))
    };
    let Some(raw) = arg.map(str::trim).filter(|s| !s.is_empty()) else {
        return Err(bad(&format!(
            "{POOL_RESET_COMMAND} requires the new notebook's folder in `arg`"
        )));
    };
    let path = Path::new(raw);
    if !path.is_absolute() {
        return Err(bad("the new notebook's folder must be an absolute path"));
    }
    let Ok(canonical) = path.canonicalize() else {
        return Err(bad("the new notebook's folder does not exist"));
    };
    if !canonical.is_dir() {
        return Err(bad("the new notebook's folder is not a folder"));
    }
    let root = temp_root
        .canonicalize()
        .unwrap_or_else(|_| temp_root.to_path_buf());
    if canonical == root || !canonical.starts_with(&root) {
        return Err(MethodFailure::new(
            control_error::REFUSED,
            "the new notebook's folder must lie inside the temporary folder",
        )
        .with_details(serde_json::json!({ "param": "arg" })));
    }
    let empty = std::fs::read_dir(&canonical).is_ok_and(|mut entries| entries.next().is_none());
    if !empty {
        return Err(MethodFailure::new(
            control_error::REFUSED,
            "the new notebook's folder must be empty",
        )
        .with_details(serde_json::json!({ "param": "arg" })));
    }
    Ok(path.to_path_buf())
}

/// One request of the page's own RPC (`crate::commands::rpc`, as the main window makes it): with
/// what a notebook change needs besides the backend — the watcher, the asset scope, the notes'
/// windows, the reminders.
#[cfg(any(
    all(unix, not(any(target_os = "android", target_os = "ios"))),
    windows,
    test,
    feature = "e2e"
))]
fn pool_rpc<R: Runtime>(
    app: &AppHandle<R>,
    window: &tauri::WebviewWindow<R>,
    method: &str,
    params: serde_json::Value,
) -> Result<serde_json::Value, MethodFailure> {
    tauri::async_runtime::block_on(crate::commands::rpc(
        app.clone(),
        window.clone(),
        method.to_owned(),
        Some(params),
    ))
    .map_err(|e| MethodFailure::from(map_rpc_error(e)))
}

/// The desktop settings of the app as `desktop_get_settings` gives them.
#[cfg(any(
    all(unix, not(any(target_os = "android", target_os = "ios"))),
    windows,
    test,
    feature = "e2e"
))]
fn pool_desktop_settings<R: Runtime>(
    app: &AppHandle<R>,
) -> Result<serde_json::Value, MethodFailure> {
    crate::platform_desktop::desktop_get_settings(app.clone())
        .map_err(|e| MethodFailure::new(control_error::FAILED, e))
        .and_then(|dto| {
            serde_json::to_value(dto)
                .map_err(|e| MethodFailure::new(control_error::FAILED, e.to_string()))
        })
}

/// The desktop settings a test may have changed, as they were at first (`desktop_save_settings`).
/// Only what differs is written, and not what has an effect beyond the app's own files — the
/// start at login, the global shortcut, the remote control itself, which a suite that changes it
/// must not share the app for.
#[cfg(any(
    all(unix, not(any(target_os = "android", target_os = "ios"))),
    windows,
    test,
    feature = "e2e"
))]
fn pool_restore_desktop_settings<R: Runtime>(
    app: &AppHandle<R>,
    baseline: &serde_json::Value,
) -> Result<(), MethodFailure> {
    const KEYS: &[&str] = &[
        "closeToTray",
        "trayClick",
        "checkUpdates",
        "dismissedUpdateVersion",
        "detailedLog",
        "onboardingCompleted",
        "trayLanguage",
    ];
    let now = pool_desktop_settings(app)?;
    let patch: serde_json::Map<String, serde_json::Value> = KEYS
        .iter()
        .filter(|key| now.get(**key) != baseline.get(**key))
        .filter_map(|key| Some(((*key).to_owned(), baseline.get(*key)?.clone())))
        .collect();
    if patch.is_empty() {
        return Ok(());
    }
    let patch = serde_json::from_value(serde_json::Value::Object(patch))
        .map_err(|e| MethodFailure::new(control_error::FAILED, e.to_string()))?;
    crate::platform_desktop::desktop_save_settings(app.clone(), patch)
        .map(|_| ())
        .map_err(|e| MethodFailure::new(control_error::FAILED, e))
}

/// Today's journal of the open notebook, as its page id and text (empty while it has no file).
#[cfg(any(
    all(unix, not(any(target_os = "android", target_os = "ios"))),
    windows,
    test,
    feature = "e2e"
))]
fn pool_today<R: Runtime>(
    app: &AppHandle<R>,
    window: &tauri::WebviewWindow<R>,
) -> Option<(String, String)> {
    let listed = pool_rpc(
        app,
        window,
        "journal.list",
        serde_json::json!({ "limit": 1 }),
    )
    .ok()?;
    let days = listed.get("days")?.as_array()?;
    let today = days
        .iter()
        .find(|day| day.get("isToday").and_then(serde_json::Value::as_bool) == Some(true))
        .or_else(|| days.first())?;
    let page_id = today.get("pageId")?.as_str()?.trim().to_owned();
    if page_id.is_empty() {
        return None;
    }
    let text = pool_rpc(
        app,
        window,
        "page.read",
        serde_json::json!({ "pageId": page_id }),
    )
    .ok()
    .and_then(|page| page.get("content")?.as_str().map(str::to_owned))
    .unwrap_or_default();
    Some((page_id, text))
}

/// Moves the app to the empty notebook `target` and puts back what a test may have changed in it
/// besides the notebook: the settings it had when it was first reset, the list of notebooks, and
/// what the control protocol kept. The notebook that was open is deleted with the state the app
/// kept of it, if it lies in `temp_root` (a notebook elsewhere is left where it is, and only
/// forgotten).
#[cfg(any(
    all(unix, not(any(target_os = "android", target_os = "ios"))),
    windows,
    test,
    feature = "e2e"
))]
fn pool_reset_notebook<R: Runtime>(
    app: &AppHandle<R>,
    shared: &IpcShared,
    window: &tauri::WebviewWindow<R>,
    target: &Path,
    temp_root: &Path,
) -> Result<(), MethodFailure> {
    let target = target.to_str().ok_or_else(|| {
        MethodFailure::new(control_error::BAD_PARAMS, "the folder is not valid UTF-8")
    })?;
    let known = shared
        .pool_baseline
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    let baseline = match known {
        Some(baseline) => baseline,
        None => {
            let first = PoolBaseline {
                settings: pool_rpc(app, window, "settings.get", serde_json::json!({}))?,
                desktop: pool_desktop_settings(app)?,
                welcome: pool_today(app, window)
                    .map(|(_, text)| text)
                    .filter(|text| !text.trim().is_empty()),
            };
            *shared
                .pool_baseline
                .lock()
                .unwrap_or_else(|e| e.into_inner()) = Some(first.clone());
            first
        }
    };

    let status = pool_rpc(app, window, "vault.status", serde_json::json!({}))?;
    let open_path = status
        .get("path")
        .and_then(serde_json::Value::as_str)
        .filter(|path| !path.is_empty());
    if status.get("open").and_then(serde_json::Value::as_bool) == Some(true)
        && let Some(open_path) = open_path
    {
        if status
            .get("isDocsVault")
            .and_then(serde_json::Value::as_bool)
            == Some(true)
        {
            pool_rpc(app, window, "vault.close", serde_json::json!({}))?;
        } else {
            let root = temp_root
                .canonicalize()
                .unwrap_or_else(|_| temp_root.to_path_buf());
            let ours = Path::new(open_path)
                .canonicalize()
                .is_ok_and(|open| open != root && open.starts_with(&root));
            pool_rpc(
                app,
                window,
                "vault.delete",
                serde_json::json!({ "path": open_path, "deleteFiles": ours }),
            )?;
        }
    }

    pool_rpc(
        app,
        window,
        "settings.set",
        serde_json::json!({ "patch": baseline.settings }),
    )?;
    pool_restore_desktop_settings(app, &baseline.desktop)?;
    pool_rpc(
        app,
        window,
        "vault.create",
        serde_json::json!({ "name": "Brulion", "path": target }),
    )?;
    // A first start leaves today's journal as a file with the welcome note in it; so does this.
    if let Some(welcome) = &baseline.welcome
        && let Some((page_id, _)) = pool_today(app, window)
    {
        pool_rpc(
            app,
            window,
            "page.write",
            serde_json::json!({ "pageId": page_id, "content": welcome }),
        )?;
    }

    // What the control protocol kept for the page that is gone: its actions, where it was, the
    // changes a client could still revert, the live theme.
    shared
        .pending_actions
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .actions
        .clear();
    *shared.ui_state.lock().unwrap_or_else(|e| e.into_inner()) = UiLiveState {
        destination: "journal".to_owned(),
        ..UiLiveState::default()
    };
    shared
        .changes
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clear();
    *shared
        .live_theme_tokens
        .lock()
        .unwrap_or_else(|e| e.into_inner()) = None;
    Ok(())
}

/// Reloads the main window's page — with nothing of what it held: no tabs, toasts, dialogs,
/// search or draft, and an empty `localStorage` — and waits until the new page is up with its
/// notebook open. The new page is told by its address (`poolEpoch`): the old page is gone once
/// that is the window's, and what the app is asked for after that comes from the new one.
#[cfg(any(
    all(unix, not(any(target_os = "android", target_os = "ios"))),
    windows,
    test,
    feature = "e2e"
))]
fn pool_reload_window<R: Runtime>(
    shared: &IpcShared,
    window: &tauri::WebviewWindow<R>,
) -> Result<(), MethodFailure> {
    // Capture the counter before navigating so a fast reload cannot increment it before we look.
    let seen = shared.page_loads.load(Ordering::SeqCst);
    let epoch = shared.pool_epoch.fetch_add(1, Ordering::SeqCst) + 1;
    let script = format!(
        "(function () {{\n\
           try {{ localStorage.clear(); sessionStorage.clear(); }} catch (_) {{}}\n\
           var next = new URL(location.href);\n\
           next.searchParams.set('poolEpoch', '{epoch}');\n\
           location.replace(next.toString());\n\
         }})();"
    );
    window.eval(script).map_err(|e| {
        MethodFailure::new(
            control_error::FAILED,
            format!("the window cannot be reloaded: {e}"),
        )
    })?;
    let give_up = Instant::now() + POOL_RELOAD_TIMEOUT;
    let timeout = |what: &str| {
        MethodFailure::new(
            control_error::TIMEOUT,
            format!(
                "{what} within {} s of a reset",
                POOL_RELOAD_TIMEOUT.as_secs()
            ),
        )
    };
    let reloaded = |window: &tauri::WebviewWindow<R>| {
        window.url().is_ok_and(|url| {
            url.query_pairs()
                .any(|(key, value)| key == "poolEpoch" && value == epoch.to_string())
        })
    };
    while !reloaded(window) {
        if Instant::now() >= give_up {
            return Err(timeout("the window did not load the new page"));
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    while shared.page_loads.load(Ordering::SeqCst) == seen {
        if Instant::now() >= give_up {
            return Err(timeout("the new page did not open its notebook"));
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    Ok(())
}

/// The `command test-pool-reset <folder>`: gives the app, which a harness started with
/// [`POOL_ENV`], to the next suite as an app that has just started.
#[cfg(any(
    all(unix, not(any(target_os = "android", target_os = "ios"))),
    windows,
    test,
    feature = "e2e"
))]
fn execute_pool_reset<R: Runtime>(
    app: &AppHandle<R>,
    shared: &IpcShared,
    arg: Option<&str>,
) -> Result<serde_json::Value, MethodFailure> {
    let temp_root = std::env::temp_dir();
    let enabled = std::env::var_os(POOL_ENV).is_some_and(|value| value == "1");
    let target = pool_reset_target(enabled, arg, &temp_root)?;
    let Some(window) = app.get_webview_window(crate::tray::MAIN_WINDOW) else {
        return Err(MethodFailure::new(
            control_error::NOT_READY,
            "The window is not there yet",
        ));
    };
    // A note's own window belongs to the notebook that is left, and so does what it holds.
    for (label, other) in app.webview_windows() {
        if label != crate::tray::MAIN_WINDOW {
            let _ = other.destroy();
        }
    }
    pool_reset_notebook(app, shared, &window, &target, &temp_root)?;
    pool_reload_window(shared, &window)?;
    shared.record_event(
        "live",
        serde_json::json!({ "action": POOL_RESET_COMMAND, "vault": target }),
    );
    Ok(serde_json::json!({
        "ok": true,
        "id": POOL_RESET_COMMAND,
        "commandId": POOL_RESET_COMMAND,
        "uiOnly": false,
        "vault": target,
        "route": serde_json::Value::Null,
        "message": serde_json::Value::Null,
        "navigate": serde_json::Value::Null,
    }))
}

/// Answers a control request, or names the request for the window that answers it.
#[cfg(any(
    all(unix, not(any(target_os = "android", target_os = "ios"))),
    windows,
    test,
    feature = "e2e"
))]
fn dispatch_control_method<R: Runtime>(
    app: &AppHandle<R>,
    shared: &IpcShared,
    method: &str,
    client: &str,
    params: &serde_json::Value,
) -> Dispatched {
    // Do not record an `ipc.call` event for `events` or the connection handshake `hello` so
    // long-polling (`events --since N --wait`) waits for genuine app/IPC activity instead of
    // waking immediately on its own poll or connection setup.
    if !matches!(method, "events" | "hello") {
        shared.record_event(
            "ipc.call",
            serde_json::json!({ "method": method, "client": client }),
        );
    }
    if !method_allowed_when_locked(method) && backend_is_locked(app) {
        return Dispatched::Ready(Err(locked_failure()));
    }
    if method == "events" {
        let since = params.get("since").and_then(serde_json::Value::as_u64);
        let wait_ms = params
            .get("wait")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(0)
            .min(30_000);
        return Dispatched::Events {
            since,
            wait: Duration::from_millis(wait_ms),
        };
    }
    if method == "revert" {
        return execute_revert(app, shared, params);
    }
    if method == "chatLive" {
        let since = params
            .get("since")
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(-1);
        let timeout_ms = params
            .get("timeout")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(0)
            .min(30_000);
        let path = params
            .get("path")
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        return Dispatched::ChatLive {
            since,
            timeout: Duration::from_millis(timeout_ms),
            path,
        };
    }
    if method == "chatWait" {
        let Some(path) = params
            .get("path")
            .or_else(|| params.get("threadId"))
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            return Dispatched::Ready(Err(MethodFailure::new(
                control_error::BAD_PARAMS,
                "path is required",
            )));
        };
        let timeout_ms = params
            .get("ms")
            .or_else(|| params.get("timeout"))
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(CHAT_WAIT_DEFAULT_MS)
            .min(CHAT_WAIT_MAX_MS);
        return Dispatched::ChatWait {
            path: path.to_owned(),
            timeout: Duration::from_millis(timeout_ms),
        };
    }
    if method == "state" {
        return Dispatched::Window(UiCall {
            method: UI_STATE_METHOD,
            params: serde_json::json!({}),
            timeout: Duration::from_millis(1500),
            then: UiThen::State(state_base(app, shared)),
        });
    }
    if method == "screenshot" {
        let now = jiff::tz::TimeZone::system().to_datetime(jiff::Timestamp::now());
        let stamp = format!(
            "{:04}{:02}{:02}-{:02}{:02}{:02}-{:03}",
            now.year(),
            now.month(),
            now.day(),
            now.hour(),
            now.minute(),
            now.second(),
            now.millisecond()
        );
        return match screenshot_file(params, &brulion_ipc::instance::runtime_folder(), &stamp) {
            Ok(path) => Dispatched::Window(UiCall {
                method: UI_SETTLE_METHOD,
                params: serde_json::json!({ "quietMs": 100, "maxMs": 2000 }),
                timeout: Duration::from_secs(4),
                then: UiThen::Screenshot(path),
            }),
            Err(failure) => Dispatched::Ready(Err(failure)),
        };
    }
    if method == "command" && resolve_command_id(command_id(params)) == DOCS_COMMAND {
        // Another notebook: the window opens it, which saves what is typed there and in the notes'
        // windows first ([`crate::notebook_windows`]).
        return Dispatched::Window(UiCall {
            method: UI_DOCS_METHOD,
            params: serde_json::json!({}),
            timeout: ui_timeout(UI_DOCS_METHOD, params),
            then: UiThen::Docs {
                id: command_id(params).to_owned(),
            },
        });
    }
    if let Some(name) = UI_CONTROL_METHODS.iter().copied().find(|m| *m == method) {
        return match window_params(app, name, params) {
            Ok(prepared) => Dispatched::Window(UiCall {
                method: name,
                timeout: ui_timeout(name, &prepared),
                params: prepared,
                then: if name == "setProperty" {
                    UiThen::SetProperty {
                        client: client.to_owned(),
                    }
                } else {
                    UiThen::Answer
                },
            }),
            Err(failure) => Dispatched::Ready(Err(failure)),
        };
    }
    Dispatched::Ready(dispatch_sync_method(app, shared, method, client, params))
}

/// Pushes an updated host extension overlay into `AppBackend` and emits resulting `ShellEvent`s.
#[cfg(any(
    all(unix, not(any(target_os = "android", target_os = "ios"))),
    windows,
    test,
    feature = "e2e"
))]
fn push_overlay_to_backend<R: Runtime>(
    app: &AppHandle<R>,
    overlay: brulion_app_shell::ExtensionAppOverlayDto,
) {
    let Some(state) = app.try_state::<Mutex<AppBackend>>() else {
        return;
    };
    let events = {
        let mut backend = state.lock().unwrap_or_else(|e| e.into_inner());
        backend.set_host_extension_overlay(Some(overlay))
    };
    for ev in events {
        let _ = app.emit(SHELL_EVENT, ev);
    }
}

/// Parses optional `permissions` parameter (`"write, ai"` or `["write", "ai"]`) for `app load`.
#[cfg(any(
    all(unix, not(any(target_os = "android", target_os = "ios"))),
    windows,
    test,
    feature = "e2e"
))]
fn parse_permissions_param(params: &serde_json::Value) -> Result<Vec<String>, MethodFailure> {
    let Some(raw) = params.get("permissions") else {
        return Ok(Vec::new());
    };
    if raw.is_null() {
        return Ok(Vec::new());
    }
    let mut tokens: Vec<String> = Vec::new();
    match raw {
        serde_json::Value::String(s) => {
            for part in s.split(|c: char| c == ',' || c == ';' || c.is_whitespace()) {
                let t = part.trim().to_ascii_lowercase();
                if !t.is_empty() {
                    tokens.push(t);
                }
            }
        }
        serde_json::Value::Array(arr) => {
            for item in arr {
                let Some(s) = item.as_str() else {
                    return Err(MethodFailure::new(
                        control_error::BAD_PARAMS,
                        "permissions array entries must be strings",
                    )
                    .with_details(serde_json::json!({ "param": "permissions" })));
                };
                let t = s.trim().to_ascii_lowercase();
                if !t.is_empty() {
                    tokens.push(t);
                }
            }
        }
        _ => {
            return Err(MethodFailure::new(
                control_error::BAD_PARAMS,
                "permissions must be a string or an array of strings",
            )
            .with_details(serde_json::json!({ "param": "permissions" })));
        }
    }
    let mut out = Vec::new();
    for tok in tokens {
        if !matches!(tok.as_str(), "write" | "ai" | "app") {
            return Err(MethodFailure::new(
                control_error::BAD_PARAMS,
                format!("Unknown extension permission `{tok}` (expected write, ai, or app)"),
            )
            .with_details(serde_json::json!({ "param": "permissions", "value": tok })));
        }
        if !out.iter().any(|existing| existing == &tok) {
            out.push(tok);
        }
    }
    out.sort();
    Ok(out)
}

#[cfg(any(
    all(unix, not(any(target_os = "android", target_os = "ios"))),
    windows,
    test,
    feature = "e2e"
))]
fn ui_locale_from_language(lang: UiLanguage) -> UiLocale {
    match lang {
        UiLanguage::Pl => UiLocale::Polish,
        UiLanguage::En => UiLocale::English,
        UiLanguage::De => UiLocale::German,
    }
}

#[cfg(any(
    all(unix, not(any(target_os = "android", target_os = "ios"))),
    windows,
    test,
    feature = "e2e"
))]
fn parse_when_multi_locale(
    text: &str,
    now: &brulion_dates::Now,
    primary: UiLocale,
) -> Result<When, WhenError> {
    let locales = match primary {
        UiLocale::Polish => [UiLocale::Polish, UiLocale::English, UiLocale::German],
        UiLocale::English => [UiLocale::English, UiLocale::Polish, UiLocale::German],
        UiLocale::German => [UiLocale::German, UiLocale::English, UiLocale::Polish],
    };
    let mut first_err = WhenError::NotUnderstood;
    for (idx, loc) in locales.into_iter().enumerate() {
        match parse_when(text, now, loc) {
            Ok(when) => return Ok(when),
            Err(err) => {
                if idx == 0 {
                    first_err = err;
                }
                // Deterministic rejections (empty, too often, past, when-done) do not depend on locale.
                if !matches!(err, WhenError::NotUnderstood) {
                    return Err(err);
                }
            }
        }
    }
    Err(first_err)
}

#[cfg(any(
    all(unix, not(any(target_os = "android", target_os = "ios"))),
    windows,
    test,
    feature = "e2e"
))]
fn apply_when_to_schedule_input(
    input: &mut ScheduleRuleInput,
    when_text: &str,
    now: &brulion_dates::Now,
    locale: UiLocale,
) -> Result<(), MethodFailure> {
    let parsed = parse_when_multi_locale(when_text, now, locale).map_err(|err| {
        let msg = match err {
            WhenError::Empty => "Schedule `when` must not be empty".to_owned(),
            WhenError::TooOften => {
                "Schedule interval must be between 15 minutes and 31 days".to_owned()
            }
            WhenError::Past => "Schedule time is in the past".to_owned(),
            WhenError::WhenDone => {
                "A scheduled conversation cannot use a 'when done' rule".to_owned()
            }
            WhenError::NotUnderstood => format!("Could not understand schedule rule `{when_text}`"),
        };
        MethodFailure::new(control_error::BAD_PARAMS, msg)
            .with_details(serde_json::json!({ "param": "when" }))
    })?;
    match parsed {
        When::Interval { minutes } => {
            input.kind = ScheduleCadenceKind::Interval;
            input.interval_minutes = u32::try_from(minutes).unwrap_or(60);
        }
        When::Repeat { rule, time } => {
            input.hour = u8::try_from(time.hour()).unwrap_or(9);
            input.minute = u8::try_from(time.minute()).unwrap_or(0);
            match rule.freq {
                Freq::Day => {
                    input.kind = ScheduleCadenceKind::Daily;
                }
                Freq::Week => {
                    input.kind = ScheduleCadenceKind::Weekly;
                    let wd = rule
                        .weekdays
                        .first()
                        .copied()
                        .unwrap_or_else(|| i64::from(brulion_dates::day_of_week(now.date())));
                    input.weekday = u8::try_from(wd.clamp(1, 7)).unwrap_or(1);
                }
                Freq::Month => {
                    input.kind = ScheduleCadenceKind::Monthly;
                    let dom = rule
                        .month_day
                        .unwrap_or_else(|| i64::from(now.date().day()));
                    input.day_of_month = u8::try_from(dom.clamp(1, 31)).unwrap_or(1);
                }
                Freq::Year => {
                    return Err(MethodFailure::new(
                        control_error::BAD_PARAMS,
                        "Yearly schedules are not yet supported; use daily, weekly, monthly, or interval rules",
                    )
                    .with_details(serde_json::json!({ "param": "when" })));
                }
            }
        }
        When::Once { .. } | When::None => {
            return Err(MethodFailure::new(
                control_error::BAD_PARAMS,
                "One-shot schedules are not persisted by the desktop scheduler yet; use a recurring or interval rule (for example \"every day at 8:00\" or \"every 2 hours\")",
            )
            .with_details(serde_json::json!({ "param": "when" })));
        }
    }
    Ok(())
}

#[cfg(any(
    all(unix, not(any(target_os = "android", target_os = "ios"))),
    windows,
    test,
    feature = "e2e"
))]
fn format_schedule_entry(
    dto: &ScheduleRuleDto,
    now: &brulion_dates::Now,
    locale: UiLocale,
) -> serde_json::Value {
    let persisted = crate::paths::PersistedScheduleRule {
        id: dto.id.clone(),
        name: dto.name.clone(),
        enabled: dto.enabled,
        prompt: dto.prompt.clone(),
        kind: dto.kind,
        hour: dto.hour,
        minute: dto.minute,
        weekday: dto.weekday,
        day_of_month: dto.day_of_month,
        interval_minutes: dto.interval_minutes,
        target_mode: dto.target_mode,
        target_page_title: dto.target_page_title.clone(),
        created_at: String::new(),
        last_run_at: dto.last_run_at.clone(),
        last_status: dto.last_status.clone(),
        last_error: dto.last_error.clone(),
    };
    let when_label = to_brulion_schedule(&persisted, brulion_schedule::wall_clock(now))
        .map(|s| describe_when(&s.when, locale, Some(now.date())))
        .unwrap_or_default();
    let destination = match dto.target_mode {
        AutomationTargetMode::Page => "continue",
        AutomationTargetMode::Journal => "new",
    };
    serde_json::json!({
        "id": dto.id,
        "title": dto.name,
        "name": dto.name,
        "prompt": dto.prompt,
        "partner": "",
        "when": when_label,
        "rule": when_label,
        "next": dto.next_run_at,
        "nextRunAt": dto.next_run_at,
        "isDue": dto.is_due,
        "destination": destination,
        "targetMode": dto.target_mode,
        "targetPageTitle": dto.target_page_title,
        "enabled": dto.enabled,
        "lastRunAt": dto.last_run_at,
        "lastStatus": dto.last_status,
        "lastError": dto.last_error,
    })
}

/// Executes `revert` (`who?`), undoing matching live changes in newest-first order and queueing
/// any `setProperty` undo steps for verified window execution in `ControlPump`.
#[cfg(any(
    all(unix, not(any(target_os = "android", target_os = "ios"))),
    windows,
    test,
    feature = "e2e"
))]
fn execute_revert<R: Runtime>(
    app: &AppHandle<R>,
    shared: &IpcShared,
    params: &serde_json::Value,
) -> Dispatched {
    let target_who = params
        .get("who")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());

    // Pop matching changes in newest-first order (leaving other clients' changes untouched).
    let popped: Vec<ChangeRecord> = {
        let mut q = shared.changes.lock().unwrap_or_else(|e| e.into_inner());
        let mut removed = Vec::new();
        let mut kept = VecDeque::with_capacity(q.len());
        while let Some(rec) = q.pop_back() {
            let matches = match target_who {
                Some(w) => rec.who == w || rec.client == w,
                None => true,
            };
            if matches {
                removed.push(rec);
            } else {
                kept.push_front(rec);
            }
        }
        *q = kept;
        removed
    };

    let mut undone = 0usize;
    let mut reverted_ids: Vec<u64> = Vec::new();
    let mut warnings: Vec<String> = Vec::new();
    let mut ui_queue: VecDeque<ChangeRecord> = VecDeque::new();

    for rec in popped {
        match rec.method.as_str() {
            "set" => {
                match dispatch_backend_rpc(
                    app,
                    "settings.set",
                    serde_json::json!({ "patch": rec.before }),
                ) {
                    Ok(_) => {
                        undone += 1;
                        reverted_ids.push(rec.id);
                    }
                    Err((_, msg)) => {
                        warnings.push(format!(
                            "Failed reverting setting change #{}: {msg}",
                            rec.id
                        ));
                    }
                }
            }
            "theme" => {
                let restored_layer = if rec.before.is_object() {
                    parse_theme_tokens(&rec.before).ok()
                } else {
                    None
                };
                if let Some(state) = app.try_state::<Mutex<AppBackend>>() {
                    let events = {
                        let mut backend = state.lock().unwrap_or_else(|e| e.into_inner());
                        backend.set_live_theme_layer(restored_layer).1
                    };
                    for ev in events {
                        let _ = app.emit(SHELL_EVENT, ev);
                    }
                }
                *shared
                    .live_theme_tokens
                    .lock()
                    .unwrap_or_else(|e| e.into_inner()) = if rec.before.is_object() {
                    Some((rec.who.clone(), rec.before.clone()))
                } else {
                    None
                };
                undone += 1;
                reverted_ids.push(rec.id);
            }
            "load" => {
                let (notebook, dark) = app
                    .try_state::<Mutex<AppBackend>>()
                    .map(|state| {
                        let backend = state.lock().unwrap_or_else(|e| e.into_inner());
                        (
                            VmNotebook::of_backend(&backend),
                            backend.settings_snapshot().dark,
                        )
                    })
                    .unwrap_or((None, true));
                match (app.try_state::<ExtensionsVmRuntime>(), notebook) {
                    (Some(vm), Some(notebook)) => {
                        if let Ok(prev_spec) =
                            serde_json::from_value::<LiveExtensionSnapshot>(rec.before.clone())
                        {
                            match vm.load_live_blocking(&notebook, dark, prev_spec) {
                                Ok(outcome) if outcome.result.ok => {
                                    push_overlay_to_backend(app, outcome.overlay);
                                    undone += 1;
                                    reverted_ids.push(rec.id);
                                }
                                Ok(outcome) => {
                                    warnings.push(format!(
                                        "Failed restoring previous live extension #{}: {}",
                                        rec.id,
                                        outcome.result.error.unwrap_or_default()
                                    ));
                                }
                                Err(msg) => {
                                    warnings.push(format!(
                                        "Failed restoring live extension #{}: {msg}",
                                        rec.id
                                    ));
                                }
                            }
                        } else if let Some(ext_id) =
                            rec.after.get("id").and_then(serde_json::Value::as_str)
                        {
                            match vm.unload_live_blocking(&notebook, dark, ext_id) {
                                Ok((_, overlay)) => {
                                    push_overlay_to_backend(app, overlay);
                                    undone += 1;
                                    reverted_ids.push(rec.id);
                                }
                                Err(msg) => {
                                    warnings.push(format!(
                                        "Failed unloading live extension `{ext_id}`: {msg}"
                                    ));
                                }
                            }
                        }
                    }
                    _ => {
                        warnings.push(format!(
                            "Skipped reverting live extension #{}: VM or vault unavailable",
                            rec.id
                        ));
                    }
                }
            }
            "setProperty" => {
                ui_queue.push_back(rec);
            }
            other => {
                warnings.push(format!("Change #{} ({other}) cannot be reverted", rec.id));
            }
        }
    }

    if !ui_queue.is_empty() {
        return Dispatched::RevertUi(RevertPlan {
            undone,
            reverted_ids,
            warnings,
            ui_queue,
        });
    }

    if undone > 0 {
        shared.record_event(
            "live",
            serde_json::json!({ "action": "revert", "undone": undone }),
        );
    }
    let remaining = shared
        .changes
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .cloned()
        .collect::<Vec<_>>();
    let mut out = serde_json::json!({
        "ok": true,
        "undone": undone,
        "revertedIds": reverted_ids,
        "changes": remaining,
    });
    if let Some(&first_id) = reverted_ids.first() {
        out["revertedId"] = serde_json::Value::from(first_id);
    }
    if !warnings.is_empty() {
        out["warnings"] = serde_json::json!(warnings);
    }
    Dispatched::Ready(Ok(out))
}

/// The control methods the shell answers itself, at once.
#[cfg(any(
    all(unix, not(any(target_os = "android", target_os = "ios"))),
    windows,
    test,
    feature = "e2e"
))]
fn dispatch_sync_method<R: Runtime>(
    app: &AppHandle<R>,
    shared: &IpcShared,
    method: &str,
    client: &str,
    params: &serde_json::Value,
) -> Result<serde_json::Value, MethodFailure> {
    if !method_allowed_when_locked(method) && backend_is_locked(app) {
        return Err(locked_failure());
    }
    match method {
        "hello" => Ok(serde_json::json!({
            "app": "Brulion",
            "version": env!("CARGO_PKG_VERSION"),
            "protocol": CONTROL_PROTOCOL_VERSION,
            "platform": std::env::consts::OS,
            "shell": "tauri-v2",
            "client": client,
        })),

        "navigate" => {
            let mut parsed = parse_navigate_params(params).map_err(MethodFailure::from)?;
            // If navigating directly to a `page` with a title/ref, resolve it against the vault.
            if parsed.destination == "page"
                && let Some(raw_page) = parsed.page_id.clone()
                && let Some(state) = app.try_state::<Mutex<AppBackend>>()
            {
                let mut backend = state.lock().unwrap_or_else(|e| e.into_inner());
                if let Ok(resolved) = backend.resolve_open_ref(
                    &raw_page,
                    parsed.line,
                    parsed.block_id.as_deref(),
                    parsed.heading.as_deref(),
                ) {
                    parsed.page_id = Some(resolved.path);
                    if parsed.date.is_none() {
                        parsed.date = resolved.date;
                    }
                    if parsed.block_id.is_none() {
                        parsed.block_id = resolved.block_id;
                    }
                    if parsed.line.is_none() {
                        parsed.line = resolved.line;
                    }
                    if parsed.heading.is_none() {
                        parsed.heading = resolved.heading;
                    }
                }
            }
            let route_json = parsed.to_route_json();
            let target_json = parsed.to_target_json();
            if !parsed.side {
                let mut ui = shared.ui_state.lock().unwrap_or_else(|e| e.into_inner());
                ui.destination = parsed.destination.to_owned();
                ui.page_id = parsed.page_id.clone().unwrap_or_default();
                if parsed.destination != "page" {
                    ui.page_title.clear();
                }
            }
            reveal_main_window(app);
            emit_kept_action(
                app,
                shared,
                serde_json::json!({
                    "action": "navigate",
                    "destination": parsed.destination,
                    "side": parsed.side,
                    "target": target_json,
                    "params": params,
                }),
            );
            shared.record_event("route", route_json.clone());
            Ok(serde_json::json!({
                "ok": true,
                "destination": parsed.destination,
                "route": route_json,
                "side": parsed.side,
                "sidePanelRoute": if parsed.side { route_json } else { serde_json::Value::Null },
            }))
        }

        "open" => {
            let parsed = parse_open_params(params);
            let resolved = {
                let state = app.state::<Mutex<AppBackend>>();
                let mut backend = state.lock().unwrap_or_else(|e| e.into_inner());
                backend
                    .resolve_open_ref(
                        &parsed.raw_ref,
                        parsed.line,
                        parsed.block_id.as_deref(),
                        parsed.heading.as_deref(),
                    )
                    .map_err(map_rpc_error)
                    .map_err(MethodFailure::from)?
            };

            let mut route_obj = serde_json::Map::new();
            route_obj.insert(
                "view".to_owned(),
                serde_json::Value::String(resolved.view.clone()),
            );
            route_obj.insert(
                "path".to_owned(),
                serde_json::Value::String(resolved.path.clone()),
            );
            if let Some(date) = &resolved.date {
                route_obj.insert("date".to_owned(), serde_json::Value::String(date.clone()));
            }
            if let Some(line) = resolved.line {
                route_obj.insert("line".to_owned(), serde_json::Value::from(line));
            }
            if let Some(block_id) = &resolved.block_id {
                route_obj.insert(
                    "blockId".to_owned(),
                    serde_json::Value::String(block_id.clone()),
                );
            }
            if let Some(heading) = &resolved.heading {
                route_obj.insert(
                    "heading".to_owned(),
                    serde_json::Value::String(heading.clone()),
                );
            }
            let route_json = serde_json::Value::Object(route_obj);

            if !parsed.side {
                let mut ui = shared.ui_state.lock().unwrap_or_else(|e| e.into_inner());
                ui.destination = resolved.view.clone();
                if resolved.view == "page" {
                    ui.page_id = resolved.path.clone();
                    ui.page_title = resolved.title.clone();
                } else {
                    ui.page_id.clear();
                    ui.page_title.clear();
                }
            }

            reveal_main_window(app);
            if resolved.view == "journal" {
                let mut target = serde_json::json!({ "destination": "journal" });
                if let Some(date) = &resolved.date {
                    target["date"] = serde_json::Value::String(date.clone());
                }
                emit_kept_action(
                    app,
                    shared,
                    serde_json::json!({
                        "action": "navigate",
                        "destination": "journal",
                        "side": parsed.side,
                        "target": target,
                        "params": params,
                    }),
                );
            } else {
                let mut target = serde_json::json!({
                    "destination": resolved.view,
                    "pageId": resolved.path,
                });
                if let Some(block_id) = &resolved.block_id {
                    target["blockId"] = serde_json::Value::String(block_id.clone());
                }
                if let Some(line) = resolved.line {
                    target["line"] = serde_json::Value::from(line);
                }
                if let Some(heading) = &resolved.heading {
                    target["heading"] = serde_json::Value::String(heading.clone());
                }
                emit_kept_action(
                    app,
                    shared,
                    serde_json::json!({
                        "action": "open",
                        "id": resolved.path,
                        "path": resolved.path,
                        "side": parsed.side,
                        "target": target,
                        "params": params,
                    }),
                );
            }
            shared.record_event("route", route_json.clone());

            Ok(serde_json::json!({
                "ok": true,
                "path": resolved.path,
                "route": route_json,
                "currentRoute": route_json,
            }))
        }

        "commands" => {
            let raw = dispatch_backend_rpc(app, "commands.list", serde_json::json!({}))
                .map_err(MethodFailure::from)?;
            let extensions = dispatch_backend_rpc(app, "extensions.list", serde_json::json!({}))
                .map_err(MethodFailure::from)?;
            let mut out = format_commands_response(&raw);
            if let Some(entries) = out["commands"].as_array_mut() {
                entries.extend(extension_palette_entries(&extensions));
            }
            Ok(out)
        }

        "command" => {
            let raw_id = command_id(params);
            if raw_id.is_empty() {
                return Err(MethodFailure::new(
                    control_error::BAD_PARAMS,
                    "command requires id",
                ));
            }
            let raw_arg = params
                .get("arg")
                .or_else(|| params.get("argument"))
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty());

            // A test harness hands the running app to its next suite (refused unless the app was
            // started for it; and, as everything that is no `hello`, `state` or `quit`, while
            // it is locked).
            if raw_id == POOL_RESET_COMMAND {
                return execute_pool_reset(app, shared, raw_arg);
            }

            // A command or a view of an extension: the window runs it as its palette does, with
            // the questions it asks (and refuses it in Restricted Mode).
            if raw_id.starts_with("ext.") || raw_id.starts_with("extview.") {
                let list = dispatch_backend_rpc(app, "extensions.list", serde_json::json!({}))
                    .map_err(MethodFailure::from)?;
                let Some(entry) = extension_palette_entries(&list)
                    .into_iter()
                    .find(|e| e["id"] == raw_id)
                else {
                    return Err(MethodFailure::new(
                        control_error::NOT_FOUND,
                        format!("No extension offers `{raw_id}` now (see `app commands`)"),
                    ));
                };
                let _ = app.emit(
                    IPC_ACTION_EVENT,
                    serde_json::json!({
                        "action": "extension",
                        "id": raw_id,
                        "params": {
                            "extensionId": entry["extensionId"],
                            "commandId": entry["commandId"],
                            "viewId": entry["viewId"],
                        },
                    }),
                );
                return Ok(serde_json::json!({
                    "ok": true,
                    "id": raw_id,
                    "commandId": raw_id,
                    "uiOnly": true,
                    "route": serde_json::Value::Null,
                    "message": serde_json::Value::Null,
                    "navigate": serde_json::Value::Null,
                }));
            }

            // PR #913 vault-jailed desktop image actions (`vault-copy-image` / `vault-reveal-image`).
            if let Some((img_cmd, rel_path_opt)) = parse_ipc_image_command(raw_id, raw_arg) {
                let Some(rel_path) = rel_path_opt else {
                    return Err(MethodFailure::new(
                        control_error::BAD_PARAMS,
                        format!("{img_cmd} requires a vault-relative image path in `arg`"),
                    )
                    .with_details(serde_json::json!({ "param": "arg" })));
                };
                match img_cmd {
                    "vault-copy-image" => {
                        let copied =
                            tauri::async_runtime::block_on(crate::image_actions::vault_copy_image(
                                app.clone(),
                                rel_path.to_owned(),
                                None,
                            ))
                            .map_err(map_image_action_error)?;
                        if !copied.ok {
                            return Err(MethodFailure::new(
                                control_error::FAILED,
                                copied.error.unwrap_or_else(|| {
                                    format!("Image copy returned status `{}`", copied.status)
                                }),
                            )
                            .with_details(serde_json::json!({
                                "status": copied.status,
                                "path": copied.path,
                                "needsFallbackPng": copied.needs_fallback_png,
                            })));
                        }
                        return Ok(serde_json::json!({
                            "ok": true,
                            "id": raw_id,
                            "commandId": img_cmd,
                            "status": copied.status,
                            "path": copied.path,
                            "needsFallbackPng": copied.needs_fallback_png,
                            "route": serde_json::Value::Null,
                            "message": serde_json::Value::Null,
                            "navigate": serde_json::Value::Null,
                        }));
                    }
                    "vault-reveal-image" => {
                        let revealed = tauri::async_runtime::block_on(
                            crate::image_actions::vault_reveal_image(
                                app.clone(),
                                rel_path.to_owned(),
                            ),
                        )
                        .map_err(map_image_action_error)?;
                        if !revealed {
                            return Err(MethodFailure::new(
                                control_error::FAILED,
                                "Revealing images in the file manager is not supported on this platform",
                            ));
                        }
                        return Ok(serde_json::json!({
                            "ok": true,
                            "id": raw_id,
                            "commandId": img_cmd,
                            "revealed": true,
                            "path": rel_path,
                            "route": serde_json::Value::Null,
                            "message": serde_json::Value::Null,
                            "navigate": serde_json::Value::Null,
                        }));
                    }
                    _ => {}
                }
            }

            let canonical_id = resolve_command_id(raw_id);
            let action_params = match raw_arg {
                Some(arg) => serde_json::json!({ "arg": arg }),
                None => serde_json::json!({}),
            };

            // UI-only CommandPalette actions (shared via `web/src/shell/ipcUiCommands.json`) and
            // `sync-now` (which triggers native WebDAV/Syncthing sync in the store) are executed
            // by the WebView via `IPC_ACTION_EVENT` -> `useNativeAppEvents.ts`.
            if is_ui_only_command(canonical_id) || canonical_id == "sync-now" {
                let _ = app.emit(
                    IPC_ACTION_EVENT,
                    serde_json::json!({
                        "action": "command",
                        "id": canonical_id,
                        "params": action_params,
                    }),
                );
                return Ok(serde_json::json!({
                    "ok": true,
                    "id": raw_id,
                    "commandId": canonical_id,
                    "uiOnly": is_ui_only_command(canonical_id),
                    "route": serde_json::Value::Null,
                    "message": serde_json::Value::Null,
                    "navigate": serde_json::Value::Null,
                }));
            }

            let mut rpc_params = serde_json::json!({ "commandId": canonical_id });
            if let Some(arg) = raw_arg {
                rpc_params["argument"] = serde_json::Value::String(arg.to_owned());
            }
            let res = dispatch_backend_rpc(app, "commands.run", rpc_params)
                .map_err(MethodFailure::from)?;
            // Forward backend-registered commands whose UI modal/toggle lives in the WebView.
            if matches!(canonical_id, "toggle-focus" | "switch-vault" | "move-page")
                || (canonical_id == "new-folder" && raw_arg.is_none())
            {
                let _ = app.emit(
                    IPC_ACTION_EVENT,
                    serde_json::json!({
                        "action": "command",
                        "id": canonical_id,
                        "params": action_params,
                    }),
                );
            }
            let mut route_out = serde_json::Value::Null;
            if let Some(nav) = res.get("navigate")
                && let Some(dest) = nav.get("destination").and_then(serde_json::Value::as_str)
            {
                let page_id = nav
                    .get("pageId")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("");
                {
                    let mut ui = shared.ui_state.lock().unwrap_or_else(|e| e.into_inner());
                    ui.destination = dest.to_owned();
                    ui.page_id = page_id.to_owned();
                    if dest != "page" {
                        ui.page_title.clear();
                    }
                }
                let mut r = serde_json::json!({ "view": dest });
                if !page_id.is_empty() {
                    r["path"] = serde_json::Value::String(page_id.to_owned());
                }
                route_out = r;
            }
            Ok(serde_json::json!({
                "ok": res.get("ok").and_then(serde_json::Value::as_bool).unwrap_or(true),
                "id": raw_id,
                "commandId": canonical_id,
                "route": route_out,
                "message": res.get("message").cloned().unwrap_or(serde_json::Value::Null),
                "navigate": res.get("navigate").cloned().unwrap_or(serde_json::Value::Null),
            }))
        }

        "capture" => {
            let text = params
                .get("text")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("")
                .trim();
            if text.is_empty() {
                #[cfg(desktop)]
                let _ = crate::platform_desktop::open_quick_capture_window(app, None);
                return Ok(serde_json::json!({ "ok": true, "opened": true }));
            }
            let (captured, events) = {
                let state = app.state::<Mutex<AppBackend>>();
                let mut backend = state.lock().unwrap_or_else(|e| e.into_inner());
                backend.quick_capture(text)
            };
            for ev in events {
                let _ = app.emit(SHELL_EVENT, ev);
            }
            let captured = captured
                .map_err(map_rpc_error)
                .map_err(MethodFailure::from)?;
            let val = serde_json::to_value(&captured)
                .map_err(|e| MethodFailure::new(control_error::FAILED, e.to_string()))?;
            shared.record_event("notes", serde_json::json!({ "paths": [captured.path] }));
            Ok(val)
        }

        "quit" => {
            #[cfg(desktop)]
            crate::tray::request_quit(app);
            Ok(serde_json::json!({ "ok": true, "quitting": true }))
        }

        "settings" => {
            let snapshot = dispatch_backend_rpc(app, "settings.get", serde_json::json!({}))
                .map_err(MethodFailure::from)?;
            Ok(format_settings_response(&snapshot))
        }

        "set" => {
            let (canonical_key, patch_obj) =
                parse_set_params(params).map_err(MethodFailure::from)?;
            let before_snapshot = dispatch_backend_rpc(app, "settings.get", serde_json::json!({}))
                .unwrap_or_else(|_| serde_json::json!({}));
            let prev_value = before_snapshot
                .get(canonical_key)
                .cloned()
                .unwrap_or(serde_json::Value::Null);
            let after_snapshot = dispatch_backend_rpc(
                app,
                "settings.set",
                serde_json::json!({ "patch": patch_obj }),
            )
            .map_err(MethodFailure::from)?;
            let new_value = after_snapshot
                .get(canonical_key)
                .cloned()
                .unwrap_or(serde_json::Value::Null);
            shared.record_change(
                "set",
                client,
                Some(canonical_key.to_owned()),
                serde_json::json!({ canonical_key: prev_value }),
                serde_json::json!({ canonical_key: new_value }),
            );
            shared.record_event(
                "live",
                serde_json::json!({ "action": "set", "key": canonical_key, "client": client }),
            );
            Ok(serde_json::json!({
                "ok": true,
                "key": canonical_key,
                "value": new_value,
            }))
        }

        "theme" => {
            let clear = params
                .get("clear")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false);
            let want_catalog = params
                .get("catalog")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false);
            let tokens_param = params.get("tokens");
            if clear && tokens_param.is_some() {
                return Err(MethodFailure::new(
                    control_error::BAD_PARAMS,
                    "theme takes tokens or clear, not both",
                ));
            }

            let prev_tokens = shared
                .live_theme_tokens
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .as_ref()
                .map(|(_, t)| t.clone())
                .unwrap_or(serde_json::Value::Null);

            if let Some(tokens_val) = tokens_param {
                let layer = parse_theme_tokens(tokens_val).map_err(MethodFailure::from)?;
                let events = {
                    let state = app.state::<Mutex<AppBackend>>();
                    let mut backend = state.lock().unwrap_or_else(|e| e.into_inner());
                    backend.set_live_theme_layer(Some(layer)).1
                };
                for ev in events {
                    let _ = app.emit(SHELL_EVENT, ev);
                }
                let who = effective_who(client);
                *shared
                    .live_theme_tokens
                    .lock()
                    .unwrap_or_else(|e| e.into_inner()) = Some((who, tokens_val.clone()));
                shared.record_change("theme", client, None, prev_tokens, tokens_val.clone());
                shared.record_event(
                    "live",
                    serde_json::json!({ "action": "theme", "client": client }),
                );
            } else if clear {
                let events = {
                    let state = app.state::<Mutex<AppBackend>>();
                    let mut backend = state.lock().unwrap_or_else(|e| e.into_inner());
                    backend.set_live_theme_layer(None).1
                };
                for ev in events {
                    let _ = app.emit(SHELL_EVENT, ev);
                }
                *shared
                    .live_theme_tokens
                    .lock()
                    .unwrap_or_else(|e| e.into_inner()) = None;
                shared.record_change("theme", client, None, prev_tokens, serde_json::Value::Null);
                shared.record_event(
                    "live",
                    serde_json::json!({ "action": "theme_clear", "client": client }),
                );
            }

            let (light_map, dark_map, dark_flag, accent_val) = {
                let state = app.state::<Mutex<AppBackend>>();
                let backend = state.lock().unwrap_or_else(|e| e.into_inner());
                let snap = backend.settings_snapshot();
                let (l, d) = match backend.active_theme_layer() {
                    Some(layer) => (
                        variant_map_to_serde(&layer.for_mode(false)),
                        variant_map_to_serde(&layer.for_mode(true)),
                    ),
                    None => (serde_json::json!({}), serde_json::json!({})),
                };
                (
                    l,
                    d,
                    snap.dark,
                    serde_json::to_value(snap.accent)
                        .unwrap_or_else(|_| serde_json::json!("coral")),
                )
            };
            let live_list = match shared
                .live_theme_tokens
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .as_ref()
            {
                Some((who, tokens)) => vec![serde_json::json!({ "who": who, "tokens": tokens })],
                None => Vec::new(),
            };
            let mut out = serde_json::json!({
                "extensions": [],
                "live": live_list,
                "light": light_map,
                "dark": dark_map,
                "theme": {
                    "dark": dark_flag,
                    "accent": accent_val,
                },
            });
            if want_catalog {
                out["catalog"] = theme_catalog_json();
            }
            Ok(out)
        }

        "extensions" => {
            let mut out = dispatch_backend_rpc(app, "extensions.list", serde_json::json!({}))
                .map_err(MethodFailure::from)?;
            let live = app
                .try_state::<ExtensionsVmRuntime>()
                .map(|vm| vm.list_live_blocking())
                .unwrap_or_default();
            if let Some(obj) = out.as_object_mut() {
                obj.insert(
                    "live".to_owned(),
                    serde_json::to_value(live).unwrap_or_else(|_| serde_json::json!([])),
                );
            }
            if app.try_state::<ExtensionsVmRuntime>().is_some() {
                let known = crate::extensions_vm::list_blocking(app, None)
                    .map_err(|e| MethodFailure::new(control_error::FAILED, e))?;
                add_what_the_vm_knows(&mut out, &known.extensions);
            }
            Ok(out)
        }

        "contributions" => {
            let slot = params
                .get("slot")
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty());
            if let Some(s) = slot
                && !is_contribution_slot(s)
            {
                return Err(MethodFailure::new(
                    control_error::BAD_PARAMS,
                    format!("Unknown contribution slot `{s}`"),
                )
                .with_details(serde_json::json!({
                    "param": "slot",
                    "slots": contribution_slots(),
                })));
            }
            let rpc_params = match slot {
                Some(s) => serde_json::json!({ "slot": s }),
                None => serde_json::json!({}),
            };
            let raw = dispatch_backend_rpc(app, "extensions.contributions", rpc_params)
                .map_err(MethodFailure::from)?;
            let mut items = raw
                .get("items")
                .and_then(serde_json::Value::as_array)
                .cloned()
                .unwrap_or_default();
            if let Some(vm) = app.try_state::<ExtensionsVmRuntime>() {
                for live_item in vm.live_contributions(slot) {
                    let already_present = items.iter().any(|existing| {
                        existing
                            .get("extension")
                            .and_then(serde_json::Value::as_str)
                            == Some(live_item.extension.as_str())
                            && existing.get("id").and_then(serde_json::Value::as_str)
                                == Some(live_item.id.as_str())
                    });
                    if !already_present && let Ok(val) = serde_json::to_value(&live_item) {
                        items.push(val);
                    }
                }
            }
            let items_val = serde_json::Value::Array(items);
            let revision = raw
                .get("revision")
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(0);
            Ok(serde_json::json!({
                "contributions": items_val.clone(),
                "items": items_val,
                "revision": revision,
            }))
        }

        "load" => {
            let id = params
                .get("id")
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    MethodFailure::new(control_error::BAD_PARAMS, "load requires non-empty `id`")
                        .with_details(serde_json::json!({ "param": "id" }))
                })?;
            if id == "*console*" {
                return Err(MethodFailure::new(
                    control_error::BAD_PARAMS,
                    "Extension id `*console*` is reserved",
                )
                .with_details(serde_json::json!({ "param": "id" })));
            }
            let source = params
                .get("source")
                .or_else(|| params.get("code"))
                .and_then(serde_json::Value::as_str)
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| {
                    MethodFailure::new(
                        control_error::BAD_PARAMS,
                        "load requires non-empty `source`",
                    )
                    .with_details(serde_json::json!({ "param": "source" }))
                })?;
            let title = params
                .get("title")
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .unwrap_or("")
                .to_owned();
            let permissions = parse_permissions_param(params)?;

            let Some(vm) = app.try_state::<ExtensionsVmRuntime>() else {
                return Err(MethodFailure::new(
                    control_error::NOT_READY,
                    "Extensions VM runtime is not ready",
                ));
            };
            vm.attach_app(app);
            let (notebook, dark) = {
                let state = app.state::<Mutex<AppBackend>>();
                let backend = state.lock().unwrap_or_else(|e| e.into_inner());
                (
                    VmNotebook::of_backend(&backend),
                    backend.settings_snapshot().dark,
                )
            };
            let Some(notebook) = notebook else {
                return Err(MethodFailure::new(
                    control_error::NOT_READY,
                    "Open a notebook before loading a live extension",
                ));
            };

            let spec = LiveExtensionSnapshot {
                id: id.to_owned(),
                title,
                source: source.to_owned(),
                permissions,
                who: effective_who(client),
            };
            let outcome = vm
                .load_live_blocking(&notebook, dark, spec)
                .map_err(|e| MethodFailure::new(control_error::FAILED, e))?;
            push_overlay_to_backend(app, outcome.overlay);

            if outcome.result.ok {
                let before_val = outcome
                    .previous
                    .as_ref()
                    .and_then(|p| serde_json::to_value(p).ok())
                    .unwrap_or(serde_json::Value::Null);
                let after_val = serde_json::json!({
                    "id": outcome.result.id,
                    "title": outcome.result.title,
                    "permissions": outcome.result.permissions,
                });
                shared.record_change(
                    "load",
                    client,
                    Some(outcome.result.id.clone()),
                    before_val,
                    after_val,
                );
                shared.record_event(
                    "extensions",
                    serde_json::json!({ "action": "load", "id": outcome.result.id }),
                );
                shared.record_event(
                    "live",
                    serde_json::json!({ "action": "load", "id": outcome.result.id, "client": client }),
                );
            } else {
                shared.record_event(
                    "console",
                    serde_json::json!({
                        "kind": "error",
                        "source": outcome.result.id,
                        "error": outcome.result.error,
                    }),
                );
            }
            serde_json::to_value(&outcome.result)
                .map_err(|e| MethodFailure::new(control_error::FAILED, e.to_string()))
        }

        "unload" => {
            let id = params
                .get("id")
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    MethodFailure::new(control_error::BAD_PARAMS, "unload requires non-empty `id`")
                        .with_details(serde_json::json!({ "param": "id" }))
                })?;
            let Some(vm) = app.try_state::<ExtensionsVmRuntime>() else {
                return Err(MethodFailure::new(
                    control_error::NOT_READY,
                    "Extensions VM runtime is not ready",
                ));
            };
            vm.attach_app(app);
            let (notebook, dark) = {
                let state = app.state::<Mutex<AppBackend>>();
                let backend = state.lock().unwrap_or_else(|e| e.into_inner());
                (
                    VmNotebook::of_backend(&backend),
                    backend.settings_snapshot().dark,
                )
            };
            let Some(notebook) = notebook else {
                return Err(MethodFailure::new(
                    control_error::NOT_READY,
                    "Open a notebook before unloading a live extension",
                ));
            };
            let (res, overlay) = vm
                .unload_live_blocking(&notebook, dark, id)
                .map_err(|e| MethodFailure::new(control_error::FAILED, e))?;
            if !res.unloaded {
                return Err(MethodFailure::new(
                    control_error::NOT_FOUND,
                    format!("No live extension `{id}`"),
                )
                .with_details(serde_json::json!({ "live": res.live })));
            }
            push_overlay_to_backend(app, overlay);
            shared.record_event(
                "extensions",
                serde_json::json!({ "action": "unload", "id": res.id }),
            );
            Ok(serde_json::json!({
                "ok": true,
                "id": res.id,
                "unloaded": true,
                "live": res.live,
            }))
        }

        "reload" => {
            let Some(vm) = app.try_state::<ExtensionsVmRuntime>() else {
                return Err(MethodFailure::new(
                    control_error::NOT_READY,
                    "Extensions VM runtime is not ready",
                ));
            };
            vm.attach_app(app);
            let (notebook, dark) = {
                let state = app.state::<Mutex<AppBackend>>();
                let backend = state.lock().unwrap_or_else(|e| e.into_inner());
                (
                    VmNotebook::of_backend(&backend),
                    backend.settings_snapshot().dark,
                )
            };
            let Some(notebook) = notebook else {
                return Err(MethodFailure::new(
                    control_error::NOT_READY,
                    "Open a notebook before reloading extensions",
                ));
            };
            let (res, overlay) = vm
                .reload_blocking(&notebook, dark)
                .map_err(|e| MethodFailure::new(control_error::FAILED, e))?;
            push_overlay_to_backend(app, overlay);
            shared.record_event(
                "extensions",
                serde_json::json!({ "action": "reload", "reloaded": res.reloaded }),
            );
            Ok(serde_json::json!({
                "ok": true,
                "reloaded": res.reloaded,
                "live": res.live,
            }))
        }

        "console" => {
            let since = params.get("since").and_then(serde_json::Value::as_u64);
            let limit = params
                .get("limit")
                .and_then(serde_json::Value::as_u64)
                .map(|v| usize::try_from(v).unwrap_or(1000))
                .unwrap_or(200)
                .clamp(1, 1000);
            let history = match app.try_state::<ExtensionsVmRuntime>() {
                Some(vm) => vm.console_lines(since, limit),
                None => crate::extensions_vm::ExtConsoleHistoryDto {
                    lines: Vec::new(),
                    next: 0,
                    first: 0,
                    last: 0,
                },
            };
            serde_json::to_value(history)
                .map_err(|e| MethodFailure::new(control_error::FAILED, e.to_string()))
        }

        "eval" => {
            let code = params
                .get("code")
                .or_else(|| params.get("source"))
                .and_then(serde_json::Value::as_str)
                .unwrap_or("");
            if code.trim().is_empty() {
                return Err(MethodFailure::new(
                    control_error::BAD_PARAMS,
                    "eval requires code",
                ));
            }
            let extension_id = params
                .get("extension")
                .or_else(|| params.get("extensionId"))
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned);
            let Some(vm) = app.try_state::<ExtensionsVmRuntime>() else {
                return Err(MethodFailure::new(
                    control_error::NOT_READY,
                    "Extensions VM runtime is not ready",
                ));
            };
            vm.attach_app(app);
            let notebook = {
                let backend = app.state::<Mutex<AppBackend>>();
                VmNotebook::of_backend(&backend.lock().unwrap_or_else(|e| e.into_inner()))
            };
            let (res, app_actions) = vm.eval_console_with_actions_blocking(
                notebook.as_ref(),
                code,
                extension_id.as_deref(),
            );
            if !res.mutated_paths.is_empty()
                && let Some(notebook) = notebook.as_ref()
            {
                show_extension_writes(app, &notebook.root, &res.mutated_paths);
                shared.record_event("notes", serde_json::json!({ "paths": res.mutated_paths }));
            }
            if res.ok
                && !app_actions.is_empty()
                && let Err(err) = crate::extensions_vm::apply_pending_app_actions(app, app_actions)
            {
                log::warn!("brulion.app action after eval failed: {err}");
            }
            if !res.logs.is_empty() || res.error.is_some() {
                shared.record_event(
                    "console",
                    serde_json::json!({
                        "ok": res.ok,
                        "printed": res.logs.len(),
                        "error": res.error,
                    }),
                );
            }
            let err_line = res.error.as_deref().and_then(parse_luau_error_line);
            let mut out = serde_json::json!({
                "ok": res.ok,
                "status": res.status,
                "value": res.value,
                "output": res.output,
                "printed": res.logs,
                "logs": res.logs,
                "elapsedMs": res.elapsed_ms,
                "mutatedPaths": res.mutated_paths,
            });
            if let Some(err) = res.error {
                out["error"] = serde_json::Value::String(err);
            }
            if let Some(line) = err_line {
                out["line"] = serde_json::Value::from(line);
            }
            Ok(out)
        }

        "events" => {
            let since = params.get("since").and_then(serde_json::Value::as_u64);
            Ok(shared.events_since(since))
        }

        "changes" => Ok(shared.changes_snapshot()),

        // Chat / Agent methods backed by `brulion-app-shell` + live ACP / AI runtime (`remote_threads`).
        "chats" => crate::remote_threads::host_chat_list(app, params).map_err(MethodFailure::from),
        "chatRead" => {
            crate::remote_threads::host_chat_read(app, params).map_err(MethodFailure::from)
        }
        "chatStart" => {
            crate::remote_threads::host_chat_start(app, params).map_err(MethodFailure::from)
        }
        "chatSend" => {
            crate::remote_threads::host_chat_send(app, params).map_err(MethodFailure::from)
        }
        "chatStop" => {
            crate::remote_threads::host_chat_stop(app, params).map_err(MethodFailure::from)
        }
        "chatAnswer" => {
            crate::remote_threads::host_chat_answer(app, params).map_err(MethodFailure::from)
        }
        "chatOption" => {
            crate::remote_threads::host_chat_option(app, params).map_err(MethodFailure::from)
        }
        "chatResume" => {
            crate::remote_threads::host_chat_resume(app, params).map_err(MethodFailure::from)
        }
        "chatDelete" => {
            crate::remote_threads::host_chat_delete(app, params).map_err(MethodFailure::from)
        }
        "chatRename" => {
            crate::remote_threads::host_chat_rename(app, params).map_err(MethodFailure::from)
        }
        "chatPartners" => {
            crate::remote_threads::host_chat_partners(app).map_err(MethodFailure::from)
        }
        "chatLive" => {
            let path = params
                .get("path")
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty());
            Ok(crate::remote_threads::host_chat_live(app, path))
        }

        "chatSchedules" => {
            let Some(automation) = app.try_state::<AutomationRuntime>() else {
                return Err(MethodFailure::new(
                    control_error::NOT_READY,
                    "Automation runtime is not ready",
                ));
            };
            let locale = app
                .try_state::<Mutex<AppBackend>>()
                .map(|s| {
                    ui_locale_from_language(
                        s.lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .settings_snapshot()
                            .language,
                    )
                })
                .unwrap_or(UiLocale::Polish);
            let now = current_now();
            let state_arc = automation.state_arc();
            let list = state_arc
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .schedule_list_dto(&now);
            let schedules: Vec<serde_json::Value> = list
                .rules
                .iter()
                .map(|r| format_schedule_entry(r, &now, locale))
                .collect();
            Ok(serde_json::json!({
                "schedules": schedules,
                "dueCount": list.due_count,
                "available": true,
            }))
        }

        "chatScheduleAdd" => {
            let Some(automation) = app.try_state::<AutomationRuntime>() else {
                return Err(MethodFailure::new(
                    control_error::NOT_READY,
                    "Automation runtime is not ready",
                ));
            };
            let prompt = params
                .get("prompt")
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    MethodFailure::new(
                        control_error::BAD_PARAMS,
                        "chatScheduleAdd requires non-empty `prompt`",
                    )
                    .with_details(serde_json::json!({ "param": "prompt" }))
                })?;
            let when_text = params
                .get("when")
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    MethodFailure::new(
                        control_error::BAD_PARAMS,
                        "chatScheduleAdd requires non-empty `when`",
                    )
                    .with_details(serde_json::json!({ "param": "when" }))
                })?;
            let title = params
                .get("title")
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .unwrap_or_else(|| {
                    let first_line = prompt.lines().next().unwrap_or(prompt).trim();
                    first_line.chars().take(48).collect()
                });
            let destination = params
                .get("destination")
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .unwrap_or("new");
            let target_mode = match destination {
                "new" | "" => AutomationTargetMode::Journal,
                "continue" => AutomationTargetMode::Page,
                other => {
                    return Err(MethodFailure::new(
                        control_error::BAD_PARAMS,
                        format!("Unknown destination `{other}` (expected `new` or `continue`)"),
                    )
                    .with_details(serde_json::json!({ "param": "destination" })));
                }
            };
            let enabled = params
                .get("enabled")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(true);
            let locale = app
                .try_state::<Mutex<AppBackend>>()
                .map(|s| {
                    ui_locale_from_language(
                        s.lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .settings_snapshot()
                            .language,
                    )
                })
                .unwrap_or(UiLocale::Polish);
            let now = current_now();
            let mut input = ScheduleRuleInput {
                id: None,
                name: title.clone(),
                enabled,
                prompt: prompt.to_owned(),
                kind: ScheduleCadenceKind::Daily,
                hour: 9,
                minute: 0,
                weekday: 1,
                day_of_month: 1,
                interval_minutes: 60,
                target_mode,
                target_page_title: if target_mode == AutomationTargetMode::Page {
                    title
                } else {
                    String::new()
                },
            };
            apply_when_to_schedule_input(&mut input, when_text, &now, locale)?;
            let state_arc = automation.state_arc();
            let saved = state_arc
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .save_schedule(input, &now)
                .map_err(|e| MethodFailure::new(control_error::BAD_PARAMS, e))?;
            Ok(format_schedule_entry(&saved, &now, locale))
        }

        "chatScheduleSet" => {
            let Some(automation) = app.try_state::<AutomationRuntime>() else {
                return Err(MethodFailure::new(
                    control_error::NOT_READY,
                    "Automation runtime is not ready",
                ));
            };
            let id = params
                .get("id")
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    MethodFailure::new(
                        control_error::BAD_PARAMS,
                        "chatScheduleSet requires non-empty `id`",
                    )
                    .with_details(serde_json::json!({ "param": "id" }))
                })?;
            let locale = app
                .try_state::<Mutex<AppBackend>>()
                .map(|s| {
                    ui_locale_from_language(
                        s.lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .settings_snapshot()
                            .language,
                    )
                })
                .unwrap_or(UiLocale::Polish);
            let now = current_now();
            let state_arc = automation.state_arc();
            let mut guard = state_arc.lock().unwrap_or_else(|e| e.into_inner());
            let Some(existing) = guard.find_schedule(id) else {
                return Err(MethodFailure::new(
                    control_error::NOT_FOUND,
                    format!("Schedule `{id}` not found"),
                ));
            };
            let mut input = ScheduleRuleInput {
                id: Some(existing.id),
                name: existing.name,
                enabled: existing.enabled,
                prompt: existing.prompt,
                kind: existing.kind,
                hour: existing.hour,
                minute: existing.minute,
                weekday: existing.weekday,
                day_of_month: existing.day_of_month,
                interval_minutes: existing.interval_minutes,
                target_mode: existing.target_mode,
                target_page_title: existing.target_page_title,
            };
            if let Some(prompt) = params.get("prompt").and_then(serde_json::Value::as_str) {
                let p = prompt.trim();
                if p.is_empty() {
                    return Err(MethodFailure::new(
                        control_error::BAD_PARAMS,
                        "prompt must not be empty",
                    )
                    .with_details(serde_json::json!({ "param": "prompt" })));
                }
                input.prompt = p.to_owned();
            }
            if let Some(title) = params.get("title").and_then(serde_json::Value::as_str) {
                let t = title.trim();
                if !t.is_empty() {
                    input.name = t.to_owned();
                }
            }
            if let Some(enabled) = params.get("enabled").and_then(serde_json::Value::as_bool) {
                input.enabled = enabled;
            }
            if let Some(dest) = params
                .get("destination")
                .and_then(serde_json::Value::as_str)
            {
                match dest.trim() {
                    "new" => {
                        input.target_mode = AutomationTargetMode::Journal;
                        input.target_page_title.clear();
                    }
                    "continue" => {
                        input.target_mode = AutomationTargetMode::Page;
                        if input.target_page_title.is_empty() {
                            input.target_page_title = input.name.clone();
                        }
                    }
                    other => {
                        return Err(MethodFailure::new(
                            control_error::BAD_PARAMS,
                            format!("Unknown destination `{other}` (expected `new` or `continue`)"),
                        )
                        .with_details(serde_json::json!({ "param": "destination" })));
                    }
                }
            }
            if let Some(when_text) = params.get("when").and_then(serde_json::Value::as_str) {
                apply_when_to_schedule_input(&mut input, when_text, &now, locale)?;
            }
            let saved = guard
                .save_schedule(input, &now)
                .map_err(|e| MethodFailure::new(control_error::BAD_PARAMS, e))?;
            Ok(format_schedule_entry(&saved, &now, locale))
        }

        "chatScheduleRemove" => {
            let Some(automation) = app.try_state::<AutomationRuntime>() else {
                return Err(MethodFailure::new(
                    control_error::NOT_READY,
                    "Automation runtime is not ready",
                ));
            };
            let id = params
                .get("id")
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    MethodFailure::new(
                        control_error::BAD_PARAMS,
                        "chatScheduleRemove requires non-empty `id`",
                    )
                    .with_details(serde_json::json!({ "param": "id" }))
                })?;
            let state_arc = automation.state_arc();
            let removed = state_arc
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .delete_schedule(id)
                .map_err(|e| MethodFailure::new(control_error::FAILED, e))?;
            if !removed {
                return Err(MethodFailure::new(
                    control_error::NOT_FOUND,
                    format!("Schedule `{id}` not found"),
                ));
            }
            Ok(serde_json::json!({ "id": id, "removed": true }))
        }

        "chatScheduleRun" => {
            let Some(automation) = app.try_state::<AutomationRuntime>() else {
                return Err(MethodFailure::new(
                    control_error::NOT_READY,
                    "Automation runtime is not ready",
                ));
            };
            let id = params
                .get("id")
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    MethodFailure::new(
                        control_error::BAD_PARAMS,
                        "chatScheduleRun requires non-empty `id`",
                    )
                    .with_details(serde_json::json!({ "param": "id" }))
                })?;
            let exists = automation
                .state_arc()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .find_schedule(id)
                .is_some();
            if !exists {
                return Err(MethodFailure::new(
                    control_error::NOT_FOUND,
                    format!("Schedule `{id}` not found"),
                ));
            }
            let has_vault = app.try_state::<Mutex<AppBackend>>().is_some_and(|s| {
                s.lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .active_vault_path()
                    .is_some()
            });
            if !has_vault {
                return Err(MethodFailure::new(
                    control_error::NOT_READY,
                    "Open a notebook before running a scheduled conversation",
                ));
            }
            let run_res = tauri::async_runtime::block_on(crate::automation::schedule_run_now(
                app.clone(),
                id.to_owned(),
            ))
            .map_err(|e| MethodFailure::new(control_error::FAILED, e))?;
            if !run_res.ok {
                return Err(MethodFailure::new(control_error::FAILED, run_res.message));
            }
            let locale = app
                .try_state::<Mutex<AppBackend>>()
                .map(|s| {
                    ui_locale_from_language(
                        s.lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .settings_snapshot()
                            .language,
                    )
                })
                .unwrap_or(UiLocale::Polish);
            let now = current_now();
            let updated_schedule = automation
                .state_arc()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .schedule_list_dto(&now)
                .rules
                .into_iter()
                .find(|r| r.id == id)
                .map(|r| format_schedule_entry(&r, &now, locale));
            let mut out = serde_json::json!({
                "ok": true,
                "id": id,
                "path": run_res.output_page_path,
                "replyPreview": run_res.reply_preview,
                "message": run_res.message,
            });
            if let Some(sched) = updated_schedule {
                out["schedule"] = sched;
            }
            Ok(out)
        }

        "chatNotify" => {
            let text = params
                .get("text")
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    MethodFailure::new(
                        control_error::BAD_PARAMS,
                        "chatNotify requires non-empty `text`",
                    )
                    .with_details(serde_json::json!({ "param": "text" }))
                })?;
            let title = params
                .get("title")
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("Brulion");
            let conversation = params
                .get("path")
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty());
            let page_ref = params
                .get("page")
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty());

            // Check user setting before rate-limiting or dispatching.
            let notifications_enabled = app.try_state::<Mutex<AppBackend>>().is_none_or(|s| {
                s.lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .settings_snapshot()
                    .extension_notifications
            });
            if !notifications_enabled {
                return Err(MethodFailure::new(
                    control_error::REFUSED,
                    "Notifications are disabled in settings",
                )
                .with_details(serde_json::json!({ "reason": "off" })));
            }

            // Resolve optional target page first so an invalid page does not burn rate-limit quota.
            let resolved_page = if let Some(raw_page) = page_ref {
                let state = app.state::<Mutex<AppBackend>>();
                let mut backend = state.lock().unwrap_or_else(|e| e.into_inner());
                let resolved = backend
                    .resolve_open_ref(raw_page, None, None, None)
                    .map_err(map_rpc_error)
                    .map_err(MethodFailure::from)?;
                Some(resolved.path)
            } else {
                None
            };

            let bucket = conversation
                .map(str::to_owned)
                .unwrap_or_else(|| format!("client:{}", effective_who(client)));
            if let Err(retry_after_ms) =
                shared.check_chat_notify_rate_limit(&bucket, Instant::now())
            {
                return Err(MethodFailure::new(
                    control_error::REFUSED,
                    "Notification rate limit reached (at most 10 per hour)",
                )
                .with_details(serde_json::json!({
                    "reason": "limit",
                    "retryAfterMs": retry_after_ms,
                })));
            }

            let notif_id = format!("chat-notify-{}", jiff::Timestamp::now().as_millisecond());
            let toast_message = if title == "Brulion" {
                text.to_owned()
            } else {
                format!("{title}: {text}")
            };
            let _ = app.emit(
                SHELL_EVENT,
                ShellEvent::Toast {
                    id: notif_id.clone(),
                    message: toast_message,
                    tone: Some(ToastTone::Neutral),
                    action_label: None,
                    action_command_id: None,
                },
            );

            if let Some(state) = app.try_state::<Mutex<AppBackend>>() {
                let events = {
                    let mut backend = state.lock().unwrap_or_else(|e| e.into_inner());
                    backend.record_runtime_notification(
                        notif_id,
                        NotificationKind::Agent,
                        title.to_owned(),
                        text.to_owned(),
                        resolved_page.clone(),
                    );
                    backend.drain_events()
                };
                for ev in events {
                    let _ = app.emit(SHELL_EVENT, ev);
                }
            }

            shared.record_event(
                "toast",
                serde_json::json!({
                    "title": title,
                    "text": text,
                    "conversation": conversation,
                    "opens": resolved_page,
                }),
            );

            let mut out = serde_json::json!({
                "sent": true,
                "title": title,
                "text": text,
            });
            if let Some(conv) = conversation {
                out["conversation"] = serde_json::Value::String(conv.to_owned());
            }
            if let Some(opens) = resolved_page {
                out["opens"] = serde_json::Value::String(opens);
            }
            Ok(out)
        }

        "chatHook" => {
            let token = params
                .get("token")
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    MethodFailure::new(
                        control_error::BAD_PARAMS,
                        "chatHook requires non-empty `token`",
                    )
                    .with_details(serde_json::json!({ "param": "token" }))
                })?;
            let Some(automation) = app.try_state::<AutomationRuntime>() else {
                return Err(MethodFailure::new(
                    control_error::NOT_READY,
                    "Automation runtime is not ready",
                ));
            };
            let state_arc = automation.state_arc();
            let matched = state_arc
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .find_enabled_webhook_by_token(token);
            let Some(hook) = matched else {
                return Ok(serde_json::json!({ "status": "unknown" }));
            };

            let vault_root = app.try_state::<Mutex<AppBackend>>().and_then(|s| {
                s.lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .active_vault_path()
                    .map(str::to_owned)
            });
            let Some(vault_root) = vault_root else {
                return Ok(serde_json::json!({ "status": "unavailable" }));
            };

            let text = params
                .get("text")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("");
            let kind = params
                .get("kind")
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .unwrap_or("text");
            let content_type = match kind {
                "json" => "application/json; charset=utf-8",
                "form" => "application/x-www-form-urlencoded; charset=utf-8",
                "empty" | "text" | "" => "text/plain; charset=utf-8",
                other => {
                    return Err(MethodFailure::new(
                        control_error::BAD_PARAMS,
                        format!("Unknown chatHook payload kind `{other}` (expected empty, text, json, or form)"),
                    )
                    .with_details(serde_json::json!({ "param": "kind" })));
                }
            };

            let now = current_now();
            let now_ms = current_now_ms();
            let ctx = WebhookTriggerContext {
                payload: text.as_bytes(),
                content_type,
                vault_root: &vault_root,
                now: &now,
                now_ms,
                ai_reply: None,
            };
            let res = run_webhook_trigger_pipeline(&state_arc, &hook, &ctx);
            if res.status_code == 429 {
                let wait_ms = state_arc
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .webhook_wait_ms(&hook.id, hook.min_interval_seconds, now_ms)
                    .max(1000);
                return Ok(serde_json::json!({
                    "status": "busy",
                    "retryAfterMs": wait_ms,
                    "message": res.message,
                }));
            }
            if !res.ok {
                return Err(MethodFailure::new(control_error::FAILED, res.message));
            }
            if let Some(state) = app.try_state::<Mutex<AppBackend>>() {
                let events = {
                    let mut backend = state.lock().unwrap_or_else(|e| e.into_inner());
                    backend.on_external_change(&vault_root, Origin::App);
                    backend.drain_events()
                };
                for ev in events {
                    let _ = app.emit(SHELL_EVENT, ev);
                }
            }
            shared.record_event(
                "notes",
                serde_json::json!({ "paths": [res.output_page_path] }),
            );
            Ok(serde_json::json!({
                "status": "started",
                "conversation": res.output_page_path,
                "outputPagePath": res.output_page_path,
                "bodyKind": res.body_kind,
            }))
        }

        "chatRequestSecret" => {
            let label = params
                .get("label")
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    MethodFailure::new(
                        control_error::BAD_PARAMS,
                        "chatRequestSecret requires non-empty `label`",
                    )
                    .with_details(serde_json::json!({ "param": "label" }))
                })?;
            if let Some(url) = params
                .get("url")
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                && !(url.starts_with("http://") || url.starts_with("https://"))
            {
                return Err(MethodFailure::new(
                    control_error::BAD_PARAMS,
                    "chatRequestSecret `url` must use http:// or https://",
                )
                .with_details(serde_json::json!({ "param": "url" })));
            }
            let delivery = params
                .get("delivery")
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .unwrap_or("file");
            if !matches!(delivery, "file" | "value") {
                return Err(MethodFailure::new(
                    control_error::BAD_PARAMS,
                    format!("Unknown delivery `{delivery}` (expected `file` or `value`)"),
                )
                .with_details(serde_json::json!({ "param": "delivery" })));
            }
            if let Some(ms) = params.get("ms").and_then(serde_json::Value::as_i64)
                && !(0..=900_000).contains(&ms)
            {
                return Err(MethodFailure::new(
                    control_error::BAD_PARAMS,
                    "chatRequestSecret `ms` must be between 0 and 900000",
                )
                .with_details(serde_json::json!({ "param": "ms" })));
            }
            // The Tauri desktop shell does not yet render an interactive conversation secret card
            // awaiting user input: fail explicitly instead of faking success.
            Err(MethodFailure::new(
                control_error::REFUSED,
                "Interactive chatRequestSecret cards are not yet supported in this Tauri desktop shell; create an ephemeral Secret Drop from Agents -> Security instead",
            )
            .with_details(serde_json::json!({
                "reason": "unavailable",
                "label": label,
                "delivery": delivery,
            })))
        }

        other => Err(MethodFailure::new(
            control_error::UNKNOWN_METHOD,
            format!("Unknown IPC control method `{other}`"),
        )),
    }
}

// ---------------------------------------------------------------------------
// Tauri Commands
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn ipc_get_status(rt: State<'_, IpcRuntime>) -> Result<IpcStatusDto, String> {
    Ok(rt.status())
}

#[tauri::command]
pub fn ipc_set_enabled<R: Runtime>(
    app: AppHandle<R>,
    rt: State<'_, IpcRuntime>,
    enabled: bool,
) -> Result<IpcStatusDto, String> {
    rt.set_enabled(app.clone(), enabled);
    if let Ok(dir) = app
        .path()
        .app_config_dir()
        .or_else(|_| app.path().app_data_dir())
    {
        let sp = vault_state_path(&dir);
        let mut cfg = load_desktop_config(&sp);
        cfg.remote_control = enabled;
        let _ = save_desktop_config(&sp, &cfg);
    }
    Ok(rt.status())
}

#[tauri::command]
pub fn ipc_ui_reply(rt: State<'_, IpcRuntime>, reply: IpcUiReplyPayload) -> Result<(), String> {
    rt.deliver_ui_reply(reply);
    Ok(())
}

/// The shell's `open` and `navigate` the page has not taken yet (it may not have been listening
/// when they were emitted), each with its `seq`; they are no longer kept afterwards.
#[tauri::command]
pub fn ipc_take_pending_actions(
    rt: State<'_, IpcRuntime>,
) -> Result<Vec<serde_json::Value>, String> {
    Ok(rt.take_pending_actions())
}

#[tauri::command]
pub fn ipc_report_ui_state(rt: State<'_, IpcRuntime>, state: UiLiveState) -> Result<(), String> {
    rt.report_ui_state(state);
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use brulion_ipc::transport::{ControlClient, ControlEvent, ControlSocketServer};

    #[test]
    fn unix_control_socket_server_answers_hello_from_real_cli_client() {
        use std::os::unix::fs::PermissionsExt;

        let tmp = tempfile::tempdir().unwrap();
        std::fs::set_permissions(tmp.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
        let sock_path = tmp.path().join("brulion-test-control");
        let sock_str = sock_path.to_string_lossy().into_owned();

        let mut server = ControlSocketServer::new();
        server.set_open(true);
        assert!(
            server.listen(&sock_str),
            "control server should bind temp private dir: {}",
            server.error_string()
        );

        let sock_client = sock_str.clone();
        let client_thread = std::thread::spawn(move || {
            let mut client = ControlClient::with_environment(&sock_client, |_| None);
            assert!(
                client.connect(Duration::from_secs(2)),
                "connect failed: {}",
                client.error_string()
            );
            client.call("hello", &QtObject::new(), Duration::from_secs(2))
        });

        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        let mut answered = false;
        while std::time::Instant::now() < deadline && !answered {
            for ev in server.poll() {
                if let ControlEvent::Request { request, reply } = ev {
                    assert_eq!(request.method, "hello");
                    let val = serde_to_qt(&serde_json::json!({
                        "app": "Brulion",
                        "version": env!("CARGO_PKG_VERSION"),
                        "protocol": CONTROL_PROTOCOL_VERSION,
                    }));
                    assert!(server.answer_ok(&reply, &val));
                    answered = true;
                }
            }
            std::thread::sleep(Duration::from_millis(5));
        }

        let resp = client_thread.join().unwrap();
        assert!(answered);
        assert!(resp.ok, "unexpected error: {}", resp.message);
        assert_eq!(resp.result.get("app").to_qstring(), "Brulion");
        server.close();
    }

    #[test]
    fn detects_remote_control_cli_flag() {
        assert!(has_remote_control_flag(&["brulion", "--remote-control"]));
        assert!(!has_remote_control_flag(&["brulion", "--hidden"]));
        assert!(!has_remote_control_flag(&["--remote-control"]));
    }

    #[test]
    fn key_derivation_matches_brulion_cli_across_platforms_and_profiles() {
        let linux_env = |k: &str| match k {
            "XDG_DATA_HOME" => Some("/tmp/iso/data".to_owned()),
            "XDG_RUNTIME_DIR" => Some("/tmp/iso/run".to_owned()),
            _ => None,
        };
        let (inst, ctrl) = compute_keys_from_env(Platform::Linux, linux_env, "");
        let expected_data = brulion_ipc::profile::app_data_dir(Platform::Linux, linux_env, "");
        assert_eq!(expected_data, "/tmp/iso/data/Brulion/Brulion");
        assert_eq!(
            inst,
            brulion_ipc::instance::key_for(&expected_data, "/tmp/iso/run")
        );
        assert_eq!(ctrl, control_key_for(&inst));

        // Named profile produces distinct socket key.
        let (inst_prof, _) = compute_keys_from_env(Platform::Linux, linux_env, "praca");
        assert_ne!(inst, inst_prof);

        // macOS falls back to TMPDIR when XDG_RUNTIME_DIR is absent.
        let mac_env = |k: &str| match k {
            "HOME" => Some("/Users/jan".to_owned()),
            "TMPDIR" => Some("/var/folders/12/34/T/".to_owned()),
            _ => None,
        };
        let (mac_inst, mac_ctrl) = compute_keys_from_env(Platform::MacOs, mac_env, "");
        assert!(mac_inst.starts_with("/var/folders/12/34/T/brulion-"));
        assert_eq!(mac_ctrl, format!("{mac_inst}-control"));

        // Windows derives canonical named pipe path.
        let win_env = |k: &str| match k {
            "LOCALAPPDATA" => Some(r"C:\Users\Jan\AppData\Local".to_owned()),
            _ => None,
        };
        let (win_inst, win_ctrl) = compute_keys_from_env(Platform::Windows, win_env, "");
        assert!(win_inst.starts_with("brulion-"));
        assert_eq!(win_ctrl, format!(r"\\.\pipe\{win_inst}-control"));
    }

    #[test]
    fn navigate_params_parse_views_routes_and_reject_unknown() {
        // Plain view string
        let p = parse_navigate_params(&serde_json::json!({ "route": "calendar" })).unwrap();
        assert_eq!(p.destination, "calendar");
        assert!(!p.side);

        // CLI alias "journals" & "home" -> "journal"; "all-pages" -> "allPages"
        assert_eq!(
            parse_navigate_params(&serde_json::json!({ "route": "journals" }))
                .unwrap()
                .destination,
            "journal"
        );
        assert_eq!(
            parse_navigate_params(&serde_json::json!({ "route": "home" }))
                .unwrap()
                .destination,
            "journal"
        );
        assert_eq!(
            parse_navigate_params(&serde_json::json!({ "route": "all-pages" }))
                .unwrap()
                .destination,
            "allPages"
        );
        assert_eq!(
            parse_navigate_params(&serde_json::json!({ "route": "web-viewer" }))
                .unwrap()
                .destination,
            "webViewer"
        );

        // Route object with page/date/tag/blockId + side
        let p = parse_navigate_params(&serde_json::json!({
            "route": {
                "view": "calendar",
                "date": "2026-12-10",
                "tag": "#zażółć",
                "page": "Notatka.md",
                "blockId": "^b1"
            },
            "side": true
        }))
        .unwrap();
        assert_eq!(p.destination, "calendar");
        assert!(p.side);
        assert_eq!(p.date.as_deref(), Some("2026-12-10"));
        assert_eq!(p.tag.as_deref(), Some("zażółć"));
        assert_eq!(p.page_id.as_deref(), Some("Notatka.md"));
        assert_eq!(p.block_id.as_deref(), Some("b1"));
        let target = p.to_target_json();
        assert_eq!(target["destination"], "calendar");
        assert_eq!(target["date"], "2026-12-10");
        assert_eq!(target["tag"], "zażółć");

        // Unknown view returns bad_params (never silently falls back to journal)
        let (code, _) =
            parse_navigate_params(&serde_json::json!({ "route": "nonexistent_view" })).unwrap_err();
        assert_eq!(code, control_error::BAD_PARAMS);

        // Missing route returns bad_params
        let (code, _) = parse_navigate_params(&serde_json::json!({})).unwrap_err();
        assert_eq!(code, control_error::BAD_PARAMS);
    }

    #[test]
    fn open_params_parse_ref_defaults_and_locations() {
        let def = parse_open_params(&serde_json::json!({}));
        assert_eq!(def.raw_ref, "today");
        assert_eq!(def.line, None);
        assert_eq!(def.block_id, None);
        assert_eq!(def.heading, None);
        assert!(!def.side);

        let full = parse_open_params(&serde_json::json!({
            "ref": "Projekty/Zażółć",
            "line": 12,
            "blockId": "^abc123",
            "heading": "Zakupy",
            "side": true
        }));
        assert_eq!(full.raw_ref, "Projekty/Zażółć");
        assert_eq!(full.line, Some(12));
        assert_eq!(full.block_id.as_deref(), Some("abc123"));
        assert_eq!(full.heading.as_deref(), Some("Zakupy"));
        assert!(full.side);
    }

    #[test]
    fn command_id_aliases_and_commands_list_shape() {
        assert_eq!(resolve_command_id("journal.today"), "go-journal");
        assert_eq!(resolve_command_id("go.calendar"), "go-calendar");
        assert_eq!(resolve_command_id("theme.toggle"), "toggle-theme");
        assert_eq!(resolve_command_id("go-calendar"), "go-calendar");
        assert_eq!(resolve_command_id("unknown.cmd"), "unknown.cmd");

        let shaped = format_commands_response(&serde_json::json!({
            "commands": [{
                "id": "go-journal",
                "title": "Go to Journal",
                "description": "Today",
                "shortcut": "Ctrl+J",
                "group": "goTo"
            }],
            "recentIds": ["go-journal"]
        }));
        let cmd = &shaped["commands"][0];
        assert_eq!(cmd["id"], "go-journal");
        assert_eq!(cmd["title"], "Go to Journal");
        assert_eq!(cmd["subtitle"], "Today");
        assert_eq!(cmd["shortcut"], "Ctrl+J");
        assert_eq!(cmd["enabled"], true);
    }

    #[test]
    fn set_and_theme_param_parsing() {
        let (key, patch) = parse_set_params(&serde_json::json!({
            "key": "density",
            "value": "compact"
        }))
        .unwrap();
        assert_eq!(key, "density");
        assert_eq!(patch["density"], "compact");

        let (key, patch) = parse_set_params(&serde_json::json!({
            "key": "theme",
            "value": "light"
        }))
        .unwrap();
        assert_eq!(key, "themeMode");
        assert_eq!(patch["themeMode"], "light");

        let (code, _) = parse_set_params(&serde_json::json!({
            "key": "density",
            "value": "not-a-density"
        }))
        .unwrap_err();
        assert_eq!(code, control_error::BAD_PARAMS);

        let (code, _) = parse_set_params(&serde_json::json!({
            "key": "noSuchKey",
            "value": true
        }))
        .unwrap_err();
        assert_eq!(code, control_error::BAD_PARAMS);

        let layer = parse_theme_tokens(&serde_json::json!({
            "accent": "#3a7",
            "radius": 4,
            "dark": { "bg": "#0b0d10" }
        }))
        .unwrap();
        assert!(!layer.is_empty());

        let (code, _) = parse_theme_tokens(&serde_json::json!({
            "accent": "not-a-color"
        }))
        .unwrap_err();
        assert_eq!(code, control_error::BAD_PARAMS);
    }

    #[test]
    fn backend_open_ref_capture_and_live_theme_end_to_end() {
        let tmp = tempfile::tempdir().unwrap();
        let vault = tmp.path().join("Notatnik");
        std::fs::create_dir_all(&vault).unwrap();
        std::fs::write(
            vault.join("Zażółć.md"),
            "---\naliases: [Żółw]\n---\n# Zażółć gęślą jaźń\n- blok testowy ^blk42\n",
        )
        .unwrap();

        let mut backend = AppBackend::new();
        backend
            .dispatch("vault.open", serde_json::json!({ "path": vault }))
            .unwrap();
        let _ = backend.drain_events();

        // `open` resolves title, path without .md, alias, blockId, today, and rejects missing.
        let by_title = backend
            .resolve_open_ref("Zażółć", None, None, None)
            .unwrap();
        assert_eq!(by_title.view, "page");
        assert_eq!(by_title.path, "Zażółć.md");

        let by_alias = backend.resolve_open_ref("Żółw", None, None, None).unwrap();
        assert_eq!(by_alias.path, "Zażółć.md");

        let by_block = backend
            .resolve_open_ref("^blk42", None, None, None)
            .unwrap();
        assert_eq!(by_block.path, "Zażółć.md");
        assert_eq!(by_block.block_id.as_deref(), Some("blk42"));

        let today = backend.resolve_open_ref("today", None, None, None).unwrap();
        assert_eq!(today.view, "journal");
        assert!(today.date.is_some());

        let missing = backend
            .resolve_open_ref("NieMaTakiejStrony", None, None, None)
            .unwrap_err();
        assert_eq!(map_rpc_error(missing).0, control_error::NOT_FOUND);
        for code in ["note_locked", "note_encrypted", "conflict"] {
            let answer = map_rpc_error(RpcError::new(code, "Strona „Żółw”"));
            assert_eq!(answer, (code.to_owned(), "Strona „Żółw”".to_owned()));
        }

        // `capture` appends a line to today's journal and emits VaultChanged.
        let (cap, events) = backend.quick_capture("Kupić żółty ser");
        let cap = cap.unwrap();
        assert_eq!(cap.kind, "note");
        assert_eq!(cap.text, "Kupić żółty ser");
        assert!(!cap.path.is_empty());
        assert!(!events.is_empty());
        let written = std::fs::read_to_string(vault.join(&cap.path)).unwrap();
        assert!(written.contains("Kupić żółty ser"), "written: {written}");

        // `theme` sets and clears live theme tokens and emits ThemeChanged.
        let layer = parse_theme_tokens(&serde_json::json!({
            "accent": "#3a7",
            "dark": { "bg": "#0b0d10" }
        }))
        .unwrap();
        let (res, events) = backend.set_live_theme_layer(Some(layer));
        assert!(!res.css_vars.is_empty());
        assert!(!events.is_empty());
        assert!(backend.active_theme_layer().is_some());

        let (_res, events) = backend.set_live_theme_layer(None);
        assert!(!events.is_empty());
        assert!(backend.active_theme_layer().is_none());

        // `settings.get` + `format_settings_response` includes density & language.
        let snap = backend
            .dispatch("settings.get", serde_json::json!({}))
            .unwrap();
        let formatted = format_settings_response(&snap);
        let keys: Vec<&str> = formatted["settings"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|e| e["key"].as_str())
            .collect();
        assert!(keys.contains(&"density"));
        assert!(keys.contains(&"language"));
    }

    // ---- The window's methods: the socket, the shell and a window that answers ----------------

    type WindowScript = dyn Fn(&IpcUiRequestPayload) -> Option<Result<serde_json::Value, MethodFailure>>
        + Send
        + Sync;

    /// A real control socket served by [`ControlPump`] for an app on Tauri's mock runtime, and a
    /// stand-in for the window: what it is asked is noted in `asked`, and answered as `script`
    /// says (`None`: no answer at all).
    struct Stage {
        _app: tauri::App<tauri::test::MockRuntime>,
        handle: AppHandle<tauri::test::MockRuntime>,
        runtime: IpcRuntime,
        pump: ControlPump,
        socket: String,
        asked: Arc<Mutex<Vec<IpcUiRequestPayload>>>,
        _dir: tempfile::TempDir,
    }

    impl Stage {
        fn new(script: Box<WindowScript>) -> Stage {
            use std::os::unix::fs::PermissionsExt;
            use tauri::Listener;

            let dir = tempfile::tempdir().unwrap();
            std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
            let socket = dir
                .path()
                .join("brulion-test-control")
                .to_string_lossy()
                .into_owned();
            let app = tauri::test::mock_app();
            app.manage(Mutex::new(AppBackend::new()));
            let runtime = IpcRuntime {
                shared: Arc::new(IpcShared::new("test".to_owned(), socket.clone(), true)),
            };
            app.manage(runtime.clone());
            let asked = Arc::new(Mutex::new(Vec::new()));
            let (noted, answers) = (Arc::clone(&asked), runtime.clone());
            app.listen_any(IPC_UI_REQUEST_EVENT, move |event| {
                let request: IpcUiRequestPayload = serde_json::from_str(event.payload()).unwrap();
                noted.lock().unwrap().push(request.clone());
                let Some(answer) = script(&request) else {
                    return;
                };
                answers.deliver_ui_reply(match answer {
                    Ok(result) => IpcUiReplyPayload {
                        req_id: request.req_id,
                        ok: true,
                        result,
                        error_code: None,
                        error_message: None,
                        error_details: None,
                    },
                    Err(failure) => IpcUiReplyPayload {
                        req_id: request.req_id,
                        ok: false,
                        result: serde_json::Value::Null,
                        error_code: Some(failure.code),
                        error_message: Some(failure.message),
                        error_details: Some(failure.details),
                    },
                });
            });
            let mut stage = Stage {
                handle: app.handle().clone(),
                _app: app,
                pump: ControlPump::with_socket(socket.clone()),
                runtime,
                socket,
                asked,
                _dir: dir,
            };
            stage.turn();
            assert!(
                stage.pump.lines[0].listening,
                "{}",
                stage.pump.lines[0].transport.error()
            );
            stage
        }

        fn turn(&mut self) {
            self.pump.tick(&self.handle, &self.runtime.shared);
        }

        /// Runs `client` on a thread of its own while the socket is served.
        fn serve<T: Send + 'static>(
            &mut self,
            client: impl FnOnce(String) -> T + Send + 'static,
        ) -> T {
            let socket = self.socket.clone();
            let worker = std::thread::spawn(move || client(socket));
            while !worker.is_finished() {
                self.turn();
                std::thread::sleep(Duration::from_millis(2));
            }
            worker.join().unwrap()
        }

        /// One call of a client that connects, asks and leaves.
        fn call(&mut self, method: &'static str, params: serde_json::Value) -> Answer {
            self.serve(move |socket| ask(&socket, method, &params, Duration::from_secs(10)))
        }

        fn asked(&self) -> Vec<(String, serde_json::Value)> {
            self.asked
                .lock()
                .unwrap()
                .iter()
                .map(|r| (r.method.clone(), r.params.clone()))
                .collect()
        }
    }

    /// A control answer as plain JSON.
    #[derive(Debug)]
    struct Answer {
        ok: bool,
        result: serde_json::Value,
        code: String,
        message: String,
        details: serde_json::Value,
    }

    fn ask(socket: &str, method: &str, params: &serde_json::Value, wait: Duration) -> Answer {
        let mut client = ControlClient::with_environment(socket, |name| {
            (name == brulion_ipc::client::CLIENT_VARIABLE).then(|| "test-client".to_owned())
        });
        assert!(
            client.connect(Duration::from_secs(5)),
            "{}",
            client.error_string()
        );
        let QtValue::Object(object) = serde_to_qt(params) else {
            panic!("params are an object");
        };
        let response = client.call(method, &object, wait);
        let result = match &response.result {
            QtValue::Object(o) => qt_object_to_serde(o),
            _ => serde_json::Value::Null,
        };
        Answer {
            ok: response.ok,
            result,
            code: response.code,
            message: response.message,
            details: qt_object_to_serde(&response.details),
        }
    }

    fn silent() -> Box<WindowScript> {
        Box::new(|_| None)
    }

    #[test]
    fn the_page_and_the_shell_name_the_windows_methods_alike() {
        let page: serde_json::Value =
            serde_json::from_str(include_str!("../../web/src/shell/ipcUiMethods.json")).unwrap();
        let names = |key: &str| -> Vec<String> {
            page[key]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_str().unwrap().to_owned())
                .collect()
        };
        assert_eq!(names("control"), UI_CONTROL_METHODS);
        assert_eq!(names("internal"), UI_INTERNAL_METHODS);
        // Each is a method of the control protocol, which checks its parameters first.
        for name in UI_CONTROL_METHODS {
            assert!(
                brulion_ipc::find_control_method(name).is_some(),
                "{name} is no control method"
            );
        }
    }

    #[test]
    fn every_method_of_the_protocol_has_an_answer() {
        let stage = Stage::new(silent());
        for spec in brulion_ipc::control_methods() {
            // (Quitting needs the real app; the conversations' own methods are tested with them.)
            if spec.name == "quit" || spec.name.starts_with("chat") {
                continue;
            }
            let outcome = dispatch_control_method(
                &stage.handle,
                &stage.runtime.shared,
                spec.name,
                "test",
                &serde_json::json!({}),
            );
            if let Dispatched::Ready(Err(failure)) = &outcome {
                assert_ne!(
                    failure.code,
                    control_error::UNKNOWN_METHOD,
                    "{} has no answer",
                    spec.name
                );
            }
        }
    }

    #[test]
    fn a_window_method_reaches_the_window_under_its_own_name() {
        let mut stage = Stage::new(Box::new(|request| {
            Some(Ok(serde_json::json!({
                "items": [{ "handle": "h1", "text": "Zażółć gęślą jaźń" }],
                "total": 1,
                "echo": request.method,
            })))
        }));
        let params = serde_json::json!({ "text": "Zażółć", "exact": true, "limit": 5 });
        let answer = stage.call("find", params.clone());
        assert!(answer.ok, "{} {}", answer.code, answer.message);
        assert_eq!(answer.result["total"], 1);
        assert_eq!(answer.result["items"][0]["text"], "Zażółć gęślą jaźń");
        // Not `ui.find`, not `app.ui.find`: the name the page's bridge answers to.
        assert_eq!(stage.asked(), vec![("find".to_owned(), params)]);

        for method in UI_CONTROL_METHODS {
            let params = match *method {
                "type" => serde_json::json!({ "text": "ąę" }),
                "paste" => serde_json::json!({ "html": "<b>ąę</b>", "text": "ąę" }),
                "key" => serde_json::json!({ "sequence": "Ctrl+K" }),
                "drag" => {
                    serde_json::json!({ "from": { "x": 1, "y": 1 }, "to": { "x": 9, "y": 9 } })
                }
                "click" | "longPress" | "doubleClick" => serde_json::json!({ "x": 1, "y": 1 }),
                "setProperty" => {
                    serde_json::json!({ "handle": "h1", "name": "opacity", "value": 1 })
                }
                "find" => serde_json::json!({ "text": "x" }),
                "scroll" => serde_json::json!({ "dy": 120 }),
                "waitFor" => serde_json::json!({ "idle": true }),
                _ => serde_json::json!({}),
            };
            let answer = stage.call(method, params);
            assert!(answer.ok, "{method}: {} {}", answer.code, answer.message);
            assert_eq!(answer.result["echo"], *method);
        }
    }

    #[test]
    fn the_windows_error_comes_back_with_its_details() {
        let mut stage = Stage::new(Box::new(|_| {
            Some(Err(MethodFailure::new(
                control_error::OFF_SCREEN,
                "The item is outside the window",
            )
            .with_details(
                serde_json::json!({ "item": { "handle": "h7" }, "param": "to" }),
            )))
        }));
        let answer = stage.call("click", serde_json::json!({ "text": "Zapisz" }));
        assert!(!answer.ok);
        assert_eq!(answer.code, control_error::OFF_SCREEN);
        assert_eq!(answer.message, "The item is outside the window");
        assert_eq!(answer.details["item"]["handle"], "h7");
        assert_eq!(answer.details["param"], "to");
    }

    #[test]
    fn a_window_that_does_not_answer_is_a_timeout() {
        let mut stage = Stage::new(silent());
        stage.pump.max_wait = Some(Duration::from_millis(60));
        let answer = stage.call("find", serde_json::json!({ "text": "x" }));
        assert!(!answer.ok);
        assert_eq!(answer.code, control_error::TIMEOUT);
        assert_eq!(answer.message, "The window did not answer `find` in time");
        assert!(stage.pump.pending.is_empty());
    }

    #[test]
    fn a_long_wait_does_not_hold_up_other_requests_and_ends_when_its_client_leaves() {
        let mut stage = Stage::new(silent());
        let waited = stage.serve(|socket| {
            let waiting_socket = socket.clone();
            // This client gives up after a moment; the window never answers its wait.
            let waiter = std::thread::spawn(move || {
                ask(
                    &waiting_socket,
                    "waitFor",
                    &serde_json::json!({ "text": "Nigdy", "ms": 60_000 }),
                    Duration::from_millis(600),
                )
            });
            std::thread::sleep(Duration::from_millis(150));
            let started = Instant::now();
            let hello = ask(
                &socket,
                "hello",
                &serde_json::json!({}),
                Duration::from_secs(5),
            );
            let took = started.elapsed();
            (waiter.join().unwrap(), hello, took)
        });
        let (waited, hello, took) = (waited.0, waited.1, waited.2);
        assert!(hello.ok, "{}", hello.message);
        // Answered while the other client still waited (it gives up 450 ms later).
        assert!(took < Duration::from_millis(300), "hello waited {took:?}");
        assert!(!waited.ok);

        // The waiting client is gone: the window is told to drop what it was doing for it.
        for _ in 0..50 {
            stage.turn();
            std::thread::sleep(Duration::from_millis(2));
        }
        let asked = stage.asked.lock().unwrap().clone();
        assert_eq!(asked[0].method, "waitFor");
        let cancel = asked.iter().find(|r| r.method == UI_CANCEL_METHOD).unwrap();
        assert_eq!(cancel.params["reqId"], asked[0].req_id);
        assert!(stage.pump.pending.is_empty());
    }

    #[test]
    fn wait_for_gets_its_route_as_the_page_names_routes() {
        let mut stage = Stage::new(Box::new(|_| Some(Ok(serde_json::json!({ "waitedMs": 0 })))));
        let answer = stage.call(
            "waitFor",
            serde_json::json!({ "route": "all-pages", "ms": 100 }),
        );
        assert!(answer.ok, "{}", answer.message);
        let answer = stage.call(
            "waitFor",
            serde_json::json!({ "route": { "view": "tags", "tag": "#zażółć" }, "idle": true }),
        );
        assert!(answer.ok, "{}", answer.message);
        let asked = stage.asked();
        assert_eq!(
            asked[0].1["route"],
            serde_json::json!({ "destination": "allPages" })
        );
        assert_eq!(asked[0].1["ms"], 100);
        assert_eq!(
            asked[1].1["route"],
            serde_json::json!({ "destination": "tags", "tag": "zażółć" })
        );
        assert_eq!(asked[1].1["idle"], true);

        let answer = stage.call("waitFor", serde_json::json!({ "route": "nie-ma-takiego" }));
        assert_eq!(answer.code, control_error::BAD_PARAMS);
        assert_eq!(answer.details["param"], "route");
        assert_eq!(stage.asked().len(), 2);
    }

    #[test]
    fn state_holds_what_the_shell_knows_and_what_the_window_shows() {
        let mut stage = Stage::new(Box::new(|request| {
            assert_eq!(request.method, UI_STATE_METHOD);
            Some(Ok(serde_json::json!({
                "currentRoute": { "view": "calendar", "date": "2026-12-11" },
                "focusedItem": { "handle": "h3", "text": "Szukaj…" },
                "openPopups": [{ "type": "dialog", "objectName": "palette" }],
                "lastToasts": [{ "text": "Zapisano żółć", "kind": "success" }],
                "window": { "width": 1200, "height": 800, "active": true },
                "somethingElse": "is not passed on",
            })))
        }));
        let answer = stage.call("state", serde_json::json!({}));
        assert!(answer.ok, "{}", answer.message);
        assert_eq!(answer.result["status"], "ready");
        assert_eq!(answer.result["version"], env!("CARGO_PKG_VERSION"));
        assert_eq!(answer.result["currentRoute"]["view"], "calendar");
        assert_eq!(answer.result["focusedItem"]["text"], "Szukaj…");
        assert_eq!(answer.result["openPopups"][0]["objectName"], "palette");
        assert_eq!(answer.result["lastToasts"][0]["text"], "Zapisano żółć");
        assert_eq!(answer.result["window"]["width"], 1200);
        assert!(answer.result.get("somethingElse").is_none());

        // A window that is still loading: the state is the shell's alone, not an error.
        let mut stage = Stage::new(silent());
        stage.pump.max_wait = Some(Duration::from_millis(60));
        let answer = stage.call("state", serde_json::json!({}));
        assert!(answer.ok, "{}", answer.message);
        assert_eq!(answer.result["currentRoute"]["view"], "journal");
        assert!(answer.result.get("window").is_none());
    }

    #[test]
    fn a_screenshot_waits_for_the_page_to_settle_and_needs_a_window() {
        let dir = tempfile::tempdir().unwrap();
        let mut stage = Stage::new(Box::new(|_| {
            Some(Ok(
                serde_json::json!({ "settled": true, "devicePixelRatio": 2.0 }),
            ))
        }));

        let answer = stage.call("screenshot", serde_json::json!({ "path": "zrzut.png" }));
        assert_eq!(answer.code, control_error::BAD_PARAMS);
        assert_eq!(answer.message, "The path is absolute");
        assert_eq!(answer.details["param"], "path");
        // A path that will not do never reaches the window.
        assert!(stage.asked().is_empty());

        let target = dir.path().join("zrzut żółć.png");
        let answer = stage.call("screenshot", serde_json::json!({ "path": target }));
        assert_eq!(stage.asked()[0].0, UI_SETTLE_METHOD);
        // (The mock runtime has no window: with one the picture is written — the real app's
        // test, tests/desktop, checks the file.)
        assert_eq!(answer.code, control_error::NOT_READY);
        assert_eq!(answer.message, "The window is not there yet");
        assert!(!target.exists());
    }

    #[test]
    fn a_property_written_is_a_change_that_revert_writes_back() {
        let mut stage = Stage::new(Box::new(|request| {
            Some(Ok(serde_json::json!({
                "handle": request.params["handle"],
                "name": request.params["name"],
                "before": "1",
                "after": request.params["value"],
            })))
        }));
        let answer = stage.call(
            "setProperty",
            serde_json::json!({ "handle": "h4", "name": "opacity", "value": "0.5" }),
        );
        assert!(answer.ok, "{}", answer.message);
        assert_eq!(answer.result["after"], "0.5");

        let changes = stage.call("changes", serde_json::json!({}));
        let change = &changes.result["changes"][0];
        assert_eq!(change["method"], "setProperty");
        assert_eq!(change["client"], "test-client");
        assert_eq!(
            change["before"],
            serde_json::json!({ "handle": "h4", "name": "opacity", "value": "1" })
        );

        let reverted = stage.call("revert", serde_json::json!({}));
        assert!(reverted.ok, "{}", reverted.message);
        assert_eq!(
            stage.asked().last().unwrap(),
            &(
                "setProperty".to_owned(),
                serde_json::json!({ "handle": "h4", "name": "opacity", "value": "1" })
            )
        );
    }

    #[test]
    fn the_window_gets_as_long_as_the_method_takes() {
        let ms = |method: &str, params: serde_json::Value| ui_timeout(method, &params).as_millis();
        assert_eq!(ms("find", serde_json::json!({})), 15_000);
        assert_eq!(ms("waitFor", serde_json::json!({})), 10_000);
        assert_eq!(ms("waitFor", serde_json::json!({ "ms": 60_000 })), 65_000);
        assert_eq!(
            ms("waitFor", serde_json::json!({ "ms": 999_999_999 })),
            125_000
        );
        assert_eq!(ms("type", serde_json::json!({ "text": "żółć" })), 25_120);
        assert_eq!(
            ms("type", serde_json::json!({ "text": "x".repeat(100_000) })),
            900_000
        );
        assert_eq!(ms("longPress", serde_json::json!({ "ms": 3000 })), 18_000);
        assert_eq!(ms("drag", serde_json::json!({ "holdMs": 500 })), 15_500);
    }

    #[test]
    fn a_screenshot_goes_where_asked_or_into_the_private_runtime_folder() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().to_string_lossy().into_owned();
        let file = |params: serde_json::Value, runtime: &str| {
            screenshot_file(&params, runtime, "20261211-183000-007")
        };

        assert_eq!(
            file(serde_json::json!({}), &folder).unwrap(),
            dir.path()
                .join("brulion-screenshots")
                .join("screenshot-20261211-183000-007.png")
        );
        let none = file(serde_json::json!({ "path": "  " }), "").unwrap_err();
        assert_eq!(none.code, control_error::BAD_PARAMS);
        assert!(none.message.contains("XDG_RUNTIME_DIR"), "{}", none.message);

        let given = dir.path().join("Zrzut ekranu.PNG");
        assert_eq!(
            file(serde_json::json!({ "path": given }), "").unwrap(),
            given
        );
        for (path, why) in [
            ("zrzut.png".to_owned(), "The path is absolute"),
            (format!("{folder}/zrzut.jpg"), "The path ends with .png"),
            (format!("{folder}/nie-ma/zrzut.png"), "does not exist"),
        ] {
            let refused = file(serde_json::json!({ "path": path }), &folder).unwrap_err();
            assert_eq!(refused.code, control_error::BAD_PARAMS);
            assert!(refused.message.contains(why), "{}", refused.message);
            assert_eq!(refused.details["param"], "path");
        }
    }

    #[test]
    fn a_screenshot_file_replaces_the_one_before_in_a_folder_of_the_users_own() {
        use std::os::unix::fs::PermissionsExt;

        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("brulion-screenshots").join("a.png");
        write_screenshot(&file, b"first").unwrap();
        write_screenshot(&file, b"second picture").unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), b"second picture");
        let folder = file.parent().unwrap();
        assert_eq!(
            std::fs::metadata(folder).unwrap().permissions().mode() & 0o777,
            0o700
        );
        // Nothing half written is left beside it.
        let names: Vec<_> = std::fs::read_dir(folder)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(names, vec![std::ffi::OsString::from("a.png")]);

        let blocked = dir.path().join("a-file");
        std::fs::write(&blocked, b"x").unwrap();
        let failure = write_screenshot(&blocked.join("b.png"), b"x").unwrap_err();
        assert_eq!(failure.code, control_error::FAILED);
    }

    #[test]
    fn chats_ipc_methods_dispatch_real_agents_rpcs() {
        let mut stage = Stage::new(Box::new(|_| None));

        // Start a new chat thread via `chatStart` -> `agents.send`.
        let started = stage.call(
            "chatStart",
            serde_json::json!({ "text": "Summarize my notes", "project": "Notebook" }),
        );
        assert!(started.ok, "chatStart failed: {}", started.message);
        let thread_id = started.result["thread"]["id"]
            .as_str()
            .expect("created thread id")
            .to_owned();
        assert!(!thread_id.is_empty());

        // List chats via `chats` -> `agents.list`.
        let listed = stage.call("chats", serde_json::json!({}));
        assert!(listed.ok, "chats failed: {}", listed.message);
        let threads = listed.result["threads"].as_array().expect("threads array");
        assert!(threads.iter().any(|t| t["id"] == thread_id));

        // Send a follow-up message via `chatSend` -> `agents.send`.
        let sent = stage.call(
            "chatSend",
            serde_json::json!({ "path": thread_id, "text": "Follow up question" }),
        );
        assert!(sent.ok, "chatSend failed: {}", sent.message);

        // Read the thread via `chatRead` -> `agents.list` filtered by path/threadId.
        let read = stage.call("chatRead", serde_json::json!({ "path": thread_id }));
        assert!(read.ok, "chatRead failed: {}", read.message);
        assert_eq!(read.result["thread"]["id"], thread_id);
        assert!(
            !read.result["messages"]
                .as_array()
                .expect("messages")
                .is_empty()
        );
    }

    #[test]
    fn chat_live_and_remote_thread_steering_round_trip() {
        let mut stage = Stage::new(Box::new(|_| None));

        // 1. Start a thread with Polish diacritics; verify canonical `AI/thread--...md` path.
        let started = stage.call(
            "chatStart",
            serde_json::json!({ "text": "Zażółć gęślą jaźń — podsumuj zadania" }),
        );
        assert!(started.ok, "chatStart failed: {}", started.message);
        let canonical_path = started.result["path"]
            .as_str()
            .expect("canonical AI/*.md path")
            .to_owned();
        assert!(
            brulion_acp::is_remote_chat_path(&canonical_path),
            "expected valid remote chat path, got: {canonical_path}"
        );

        // 2. Query `chatLive` watching that path: verify valid `RemoteChats` payload with detail & agents.
        let live = stage.call(
            "chatLive",
            serde_json::json!({ "since": -1, "timeout": 0, "path": canonical_path }),
        );
        assert!(live.ok, "chatLive failed: {}", live.message);
        assert!(
            live.result["revision"].as_i64().unwrap_or(0) >= 1,
            "revision must be >= 1: {}",
            live.result
        );
        let chats = live.result["chats"].as_array().expect("chats array");
        assert!(
            chats.iter().any(|c| c["path"] == canonical_path),
            "created thread missing from chatLive: {chats:?}"
        );
        assert_eq!(live.result["detail"]["path"], canonical_path);
        assert!(
            !live.result["agents"]
                .as_array()
                .expect("agents array")
                .is_empty()
        );

        // 3. Read canonical path via `chatRead` and verify `brulion-chat` Markdown transcript.
        let page = stage.call("chatRead", serde_json::json!({ "path": canonical_path }));
        assert!(page.ok, "chatRead failed: {}", page.message);
        let md = page.result["text"].as_str().expect("markdown text");
        let parsed = brulion_chat::parse(md);
        assert!(
            parsed
                .messages
                .iter()
                .any(|m| m.text.contains("Zażółć gęślą jaźń")),
            "parsed chat Markdown should preserve Polish text, got: {md}"
        );

        // 4. Send follow-up via canonical path and verify `chatLive` revision increments.
        let rev_before = live.result["revision"].as_i64().unwrap_or(0);
        let sent = stage.call(
            "chatSend",
            serde_json::json!({ "path": canonical_path, "text": "Dodaj priorytety" }),
        );
        assert!(sent.ok, "chatSend failed: {}", sent.message);
        let live_after = stage.call(
            "chatLive",
            serde_json::json!({ "since": rev_before, "timeout": 0, "path": canonical_path }),
        );
        assert!(live_after.ok);
        assert!(
            live_after.result["revision"].as_i64().unwrap_or(0) > rev_before,
            "chatSend must advance chatLive revision"
        );

        // 5. `chatPartners` and `chatStop` answer cleanly.
        let partners = stage.call("chatPartners", serde_json::json!({}));
        assert!(partners.ok, "chatPartners failed: {}", partners.message);
        assert!(
            !partners.result["partners"]
                .as_array()
                .expect("partners array")
                .is_empty()
        );
        let stopped = stage.call("chatStop", serde_json::json!({ "path": canonical_path }));
        assert!(stopped.ok, "chatStop failed: {}", stopped.message);
    }

    /// A stand-in for an AI agent: a shell script that speaks just enough of the Agent Client
    /// Protocol. It answers `initialize` and `session/new`, and a prompt with one chunk and the
    /// end of its turn — but a prompt that says "czekaj" never.
    const SCRIPTED_AGENT: &str = r#"#!/bin/sh
while IFS= read -r line; do
  id=$(printf '%s\n' "$line" | sed -n 's/^{"id": *\([0-9][0-9]*\).*/\1/p')
  case "$line" in
    *'"initialize"'*)
      printf '{"jsonrpc":"2.0","id":%s,"result":{"protocolVersion":1,"agentCapabilities":{},"authMethods":[]}}\n' "$id" ;;
    *'"session/new"'*)
      printf '{"jsonrpc":"2.0","id":%s,"result":{"sessionId":"s1"}}\n' "$id" ;;
    *'"session/prompt"'*)
      case "$line" in *czekaj*) continue ;; esac
      printf '{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s1","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"Zażółć gęślą jaźń: gotowe."}}}}\n'
      printf '{"jsonrpc":"2.0","id":%s,"result":{"stopReason":"end_turn"}}\n' "$id" ;;
    *'"method"'*)
      [ -z "$id" ] || printf '{"jsonrpc":"2.0","id":%s,"error":{"code":-32601,"message":"method not found"}}\n' "$id" ;;
  esac
done
"#;

    /// A stage whose app has the Code project "Spiżarnia" (a folder of `dir`) and the scripted
    /// agent `acp:skrypt`.
    fn stage_with_project_and_agent(dir: &std::path::Path) -> Stage {
        use std::os::unix::fs::PermissionsExt;

        let agent = dir.join("agent.sh");
        std::fs::write(&agent, SCRIPTED_AGENT).unwrap();
        std::fs::set_permissions(&agent, std::fs::Permissions::from_mode(0o755)).unwrap();
        let project = dir.join("spiżarnia");
        std::fs::create_dir(&project).unwrap();
        let state = dir.join("shell-state.json");
        std::fs::write(
            &state,
            serde_json::json!({
                "acpAgents": [{ "id": "skrypt", "name": "Skrypt", "command": agent, "args": [] }],
            })
            .to_string(),
        )
        .unwrap();

        let stage = Stage::new(Box::new(|_| None));
        stage
            .handle
            .manage(crate::acp_agents::AcpAgentsRuntime::with_paths(
                Some(state),
                Some(dir.join("secret-drops")),
                None,
            ));
        stage
            .handle
            .manage(crate::code_mode::CodeModeRuntime::from_persisted(
                None,
                crate::paths::PersistedCodeModeState {
                    code_projects: vec![crate::paths::PersistedCodeProject {
                        id: "proj_1".to_owned(),
                        name: "Spiżarnia".to_owned(),
                        root_path: project.to_string_lossy().into_owned(),
                        added_at: "2026-12-15 10:00".to_owned(),
                    }],
                },
            ));
        stage
    }

    /// The conversations `chats` lists that are named `name`.
    fn conversations_named(stage: &mut Stage, name: &str) -> Vec<serde_json::Value> {
        let listed = stage.call("chats", serde_json::json!({}));
        assert!(listed.ok, "chats failed: {}", listed.message);
        let all = listed.result["conversations"]
            .as_array()
            .expect("conversations array");
        assert_eq!(listed.result["total"], all.len());
        all.iter().filter(|c| c["name"] == name).cloned().collect()
    }

    #[test]
    fn chat_start_in_a_project_with_an_agent_makes_a_listed_thread_that_gets_the_answer() {
        let dir = tempfile::tempdir().unwrap();
        let mut stage = stage_with_project_and_agent(dir.path());
        let text = "Zażółć gęślą jaźń — dodaj łyżkę";

        let started = stage.call(
            "chatStart",
            serde_json::json!({ "text": text, "project": "Spiżarnia", "partner": "acp:skrypt" }),
        );
        assert!(started.ok, "chatStart failed: {}", started.message);
        let path = started.result["path"].as_str().expect("path").to_owned();
        assert!(path.starts_with("AI/thread--"), "{path}");
        assert!(brulion_acp::is_remote_chat_path(&path), "{path}");
        let thread_id = started.result["thread"]["id"]
            .as_str()
            .expect("the thread of the Agents view")
            .to_owned();
        assert_eq!(started.result["thread"]["title"], text);
        assert_eq!(started.result["thread"]["project"], "Spiżarnia");
        assert_eq!(started.result["thread"]["mode"], "build");
        let thread_path = started.result["threadPath"]
            .as_str()
            .expect("threadPath")
            .to_owned();
        assert_eq!(path, thread_path);

        // `agents.list` — what the Agents view's sidebar shows — has the thread, and the
        // conversation is listed once, by the path `chatStart` gave.
        let listed = stage.call("chats", serde_json::json!({}));
        assert!(listed.ok, "chats failed: {}", listed.message);
        assert!(
            listed.result["threads"]
                .as_array()
                .expect("threads array")
                .iter()
                .any(|t| t["id"] == thread_id.as_str() && t["title"] == text),
            "no thread {thread_id} in {}",
            listed.result["threads"]
        );
        let mine = conversations_named(&mut stage, text);
        assert_eq!(mine.len(), 1, "listed once: {mine:?}");
        assert_eq!(mine[0]["path"], path.as_str());
        assert_eq!(mine[0]["partner"], "acp:skrypt");
        // (The thread names who answers as the conversation does.)
        assert_eq!(started.result["thread"]["model"], mine[0]["partnerName"]);
        assert_ne!(mine[0]["partnerName"], "");
        assert_eq!(
            mine[0]["project"],
            brulion_acp::project_slug("Spiżarnia").as_str()
        );

        // `chatWait` answers when the agent's turn has ended, with what it said.
        let waited = stage.call("chatWait", serde_json::json!({ "path": path, "ms": 9000 }));
        assert!(waited.ok, "chatWait failed: {}", waited.message);
        assert_eq!(waited.result["state"], "idle");
        assert_eq!(waited.result["answer"], "Zażółć gęślą jaźń: gotowe.");

        // The turn is written into the thread: the user's message and the answer.
        let deadline = Instant::now() + Duration::from_secs(10);
        let messages = loop {
            let read = stage.call("chatRead", serde_json::json!({ "path": thread_path }));
            assert!(read.ok, "chatRead failed: {}", read.message);
            let messages = read.result["messages"].as_array().cloned().unwrap();
            if messages.len() >= 2 {
                break messages;
            }
            assert!(
                Instant::now() < deadline,
                "the turn is not in the thread: {messages:?}"
            );
            std::thread::sleep(Duration::from_millis(20));
        };
        assert_eq!(messages.len(), 2, "{messages:?}");
        assert_eq!(messages[0]["role"], "user");
        assert_eq!(messages[0]["text"], text);
        assert_eq!(messages[1]["role"], "assistant");
        assert_eq!(messages[1]["text"], "Zażółć gęślą jaźń: gotowe.");
        // Still one conversation, not its session and its thread.
        assert_eq!(conversations_named(&mut stage, text).len(), 1);

        // A second message goes through the session and into the thread as well.
        let sent = stage.call(
            "chatSend",
            serde_json::json!({ "path": path, "text": "A teraz szklankę" }),
        );
        assert!(sent.ok, "chatSend failed: {}", sent.message);
        let waited = stage.call("chatWait", serde_json::json!({ "path": path, "ms": 9000 }));
        assert!(waited.ok, "chatWait failed: {}", waited.message);
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let read = stage.call("chatRead", serde_json::json!({ "path": thread_path }));
            let messages = read.result["messages"].as_array().cloned().unwrap();
            if messages.len() == 4 {
                assert_eq!(messages[2]["text"], "A teraz szklankę");
                break;
            }
            assert!(
                Instant::now() < deadline,
                "the second turn is not in the thread: {messages:?}"
            );
            std::thread::sleep(Duration::from_millis(20));
        }

        // `chatRename` and `chatDelete` work over desktop IPC using the canonical path.
        let renamed = stage.call(
            "chatRename",
            serde_json::json!({ "path": path, "title": "Przemianowany wątek żółwia" }),
        );
        assert!(renamed.ok, "chatRename failed: {}", renamed.message);
        assert_eq!(renamed.result["title"], "Przemianowany wątek żółwia");
        assert_eq!(
            conversations_named(&mut stage, "Przemianowany wątek żółwia").len(),
            1
        );

        let deleted = stage.call("chatDelete", serde_json::json!({ "path": path }));
        assert!(deleted.ok, "chatDelete failed: {}", deleted.message);
        assert_eq!(deleted.result["deleted"], true);
        assert!(conversations_named(&mut stage, "Przemianowany wątek żółwia").is_empty());
    }

    const PNG_BYTES: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";
    const JPEG_BYTES: &[u8] = b"\xff\xd8\xff\xe0\0\x10JFIF\0\x01";

    fn picture_param(name: &str, bytes: &[u8]) -> serde_json::Value {
        serde_json::json!({ "name": name, "data": brulion_qt::base64::encode(bytes) })
    }

    /// Opens a new notebook (a folder of `dir`) in the stage's app.
    fn open_notebook(stage: &Stage, dir: &std::path::Path) {
        let state = stage.handle.state::<Mutex<AppBackend>>();
        let mut backend = state.lock().unwrap();
        backend
            .dispatch(
                "vault.create",
                serde_json::json!({ "name": "Notes", "path": dir.join("Notes") }),
            )
            .expect("vault.create");
        let _ = backend.drain_events();
    }

    /// The pictures sent to conversations that the notebook [`open_notebook`] made keeps among
    /// its attachments, as the notebook names them.
    fn kept_chat_pictures(dir: &std::path::Path) -> Vec<String> {
        let Ok(entries) = std::fs::read_dir(dir.join("Notes").join("assets")) else {
            return Vec::new();
        };
        let mut kept: Vec<String> = entries
            .filter_map(Result::ok)
            .map(|e| format!("assets/{}", e.file_name().to_string_lossy()))
            .filter(|p| brulion_acp::is_chat_picture_path(p))
            .collect();
        kept.sort();
        kept
    }

    #[test]
    fn chat_send_keeps_a_messages_pictures_in_the_notebook_and_names_them_in_the_message() {
        let dir = tempfile::tempdir().unwrap();
        let mut stage = Stage::new(Box::new(|_| None));
        open_notebook(&stage, dir.path());
        let started = stage.call("chatStart", serde_json::json!({ "text": "Zakupy" }));
        assert!(started.ok, "chatStart failed: {}", started.message);
        let path = started.result["path"].as_str().expect("path").to_owned();
        let messages = |stage: &mut Stage| {
            let read = stage.call("chatRead", serde_json::json!({ "path": path }));
            assert!(read.ok, "chatRead failed: {}", read.message);
            (
                read.result["messages"].as_array().cloned().unwrap(),
                read.result["text"].as_str().unwrap_or_default().to_owned(),
            )
        };
        let (before, _) = messages(&mut stage);
        assert!(kept_chat_pictures(dir.path()).is_empty());

        // A message with two pictures: each is kept among the attachments under a name of its
        // own, and the message names them after its text, a line each.
        let sent = stage.call(
            "chatSend",
            serde_json::json!({
                "path": path,
                "text": "Co tu widać?",
                "pictures": [
                    picture_param("Paragon żabki.jpg", JPEG_BYTES),
                    // (Called a PNG, a JPEG by its bytes: kept as what it is.)
                    picture_param("zrzut ekranu.png", JPEG_BYTES),
                ],
            }),
        );
        assert!(sent.ok, "chatSend failed: {}", sent.message);
        let kept = kept_chat_pictures(dir.path());
        assert_eq!(kept.len(), 2, "{kept:?}");
        let (after, text) = messages(&mut stage);
        let message = after
            .iter()
            .rev()
            .find(|m| m["role"] == "user")
            .and_then(|m| m["text"].as_str())
            .expect("the user's message")
            .to_owned();
        let (said, pictures) = brulion_acp::split_chat_pictures(&message);
        assert_eq!(said, "Co tu widać?");
        assert_eq!(pictures.len(), 2, "{message}");
        assert_eq!(
            pictures
                .iter()
                .map(|p| brulion_acp::chat_picture_display_name(p))
                .collect::<Vec<_>>(),
            ["Paragon żabki.jpg", "zrzut ekranu.jpg"]
        );
        for picture in &pictures {
            assert!(kept.contains(picture), "{picture} is not among {kept:?}");
            // The page another device reads (`chats/page`) names it too.
            assert!(text.contains(&format!("![[{picture}]]")), "{text}");
        }

        // A picture alone is a message.
        let sent = stage.call(
            "chatSend",
            serde_json::json!({ "path": path, "text": "", "pictures": [picture_param("ekran.png", PNG_BYTES)] }),
        );
        assert!(sent.ok, "chatSend failed: {}", sent.message);
        assert_eq!(kept_chat_pictures(dir.path()).len(), 3);
        let (with_picture_alone, _) = messages(&mut stage);
        let alone = with_picture_alone
            .iter()
            .rev()
            .find(|m| m["role"] == "user")
            .and_then(|m| m["text"].as_str())
            .unwrap()
            .to_owned();
        let (said, pictures) = brulion_acp::split_chat_pictures(&alone);
        assert_eq!((said.as_str(), pictures.len()), ("", 1), "{alone}");

        // What is no picture is refused whole: no message, nothing kept.
        let count = with_picture_alone.len();
        let svg = b"<svg xmlns=\"http://www.w3.org/2000/svg\"><script>alert(1)</script></svg>";
        for (what, pictures) in [
            (
                "a drawing called a picture",
                serde_json::json!([picture_param("a.png", svg)]),
            ),
            (
                "a drawing",
                serde_json::json!([picture_param("a.svg", svg)]),
            ),
            (
                "a picture and a page",
                serde_json::json!([
                    picture_param("a.png", PNG_BYTES),
                    picture_param("b.jpg", b"<!DOCTYPE html><script>alert(1)</script>"),
                ]),
            ),
            ("no list", serde_json::json!("a.png")),
            (
                "too many",
                serde_json::Value::Array(
                    (0..9)
                        .map(|i| picture_param(&format!("a{i}.png"), PNG_BYTES))
                        .collect(),
                ),
            ),
        ] {
            let refused = stage.call(
                "chatSend",
                serde_json::json!({ "path": path, "text": "Co tu widać?", "pictures": pictures }),
            );
            assert!(!refused.ok, "{what}");
            assert_eq!(refused.code, "bad_pictures", "{what}: {}", refused.message);
        }
        let refused = stage.call("chatSend", serde_json::json!({ "path": path, "text": " " }));
        assert_eq!(refused.code, control_error::BAD_PARAMS);
        // A conversation that is not there keeps no picture either.
        let refused = stage.call(
            "chatSend",
            serde_json::json!({
                "path": "AI/thread--nie-ma.md",
                "text": "",
                "pictures": [picture_param("a.png", PNG_BYTES)],
            }),
        );
        assert_eq!(refused.code, control_error::NOT_FOUND);
        assert_eq!(messages(&mut stage).0.len(), count);
        assert_eq!(kept_chat_pictures(dir.path()).len(), 3);
        assert!(before.len() < count);

        // A conversation's first message takes none — said, not dropped: no thread is made.
        let threads = |stage: &mut Stage| {
            stage.call("chats", serde_json::json!({})).result["threads"]
                .as_array()
                .map_or(0, Vec::len)
        };
        let threads_before = threads(&mut stage);
        let refused = stage.call(
            "chatStart",
            serde_json::json!({ "text": "Jak na zdjęciu", "pictures": [picture_param("a.png", PNG_BYTES)] }),
        );
        assert!(!refused.ok);
        assert_eq!(refused.code, "bad_pictures", "{}", refused.message);
        assert_eq!(threads(&mut stage), threads_before);
        assert_eq!(kept_chat_pictures(dir.path()).len(), 3);
    }

    /// [`SCRIPTED_AGENT`] that takes pictures, writes every prompt it gets into `prompts.log`
    /// beside itself and takes a second over a prompt that says "powoli".
    const PICTURE_AGENT: &str = r#"#!/bin/sh
log="$(dirname "$0")/prompts.log"
while IFS= read -r line; do
  id=$(printf '%s\n' "$line" | sed -n 's/^{"id": *\([0-9][0-9]*\).*/\1/p')
  case "$line" in
    *'"initialize"'*)
      printf '{"jsonrpc":"2.0","id":%s,"result":{"protocolVersion":1,"agentCapabilities":{"promptCapabilities":{"image":true}},"authMethods":[]}}\n' "$id" ;;
    *'"session/new"'*)
      printf '{"jsonrpc":"2.0","id":%s,"result":{"sessionId":"s1"}}\n' "$id" ;;
    *'"session/prompt"'*)
      printf '%s\n' "$line" >> "$log"
      case "$line" in *powoli*) sleep 1 ;; esac
      printf '{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s1","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"Widzę."}}}}\n'
      printf '{"jsonrpc":"2.0","id":%s,"result":{"stopReason":"end_turn"}}\n' "$id" ;;
    *'"method"'*)
      [ -z "$id" ] || printf '{"jsonrpc":"2.0","id":%s,"error":{"code":-32601,"message":"method not found"}}\n' "$id" ;;
  esac
done
"#;

    #[test]
    fn chat_send_gives_an_agent_the_pictures_with_the_prompt_also_from_the_queue() {
        let dir = tempfile::tempdir().unwrap();
        let mut stage = stage_with_project_and_agent(dir.path());
        open_notebook(&stage, dir.path());
        std::fs::write(dir.path().join("agent.sh"), PICTURE_AGENT).unwrap();
        let prompts = |dir: &std::path::Path| -> Vec<serde_json::Value> {
            std::fs::read_to_string(dir.join("prompts.log"))
                .unwrap_or_default()
                .lines()
                .map(|l| serde_json::from_str::<serde_json::Value>(l).unwrap())
                .map(|v| v["params"]["prompt"].clone())
                .collect()
        };
        let wait_prompts = |dir: &std::path::Path, count: usize| {
            let deadline = Instant::now() + Duration::from_secs(15);
            loop {
                let got = prompts(dir);
                if got.len() >= count {
                    return got;
                }
                assert!(Instant::now() < deadline, "{count} prompts, got {got:?}");
                std::thread::sleep(Duration::from_millis(20));
            }
        };

        let started = stage.call(
            "chatStart",
            serde_json::json!({ "text": "Zakupy", "project": "Spiżarnia", "partner": "acp:skrypt" }),
        );
        assert!(started.ok, "chatStart failed: {}", started.message);
        let path = started.result["path"].as_str().expect("path").to_owned();
        let waited = stage.call("chatWait", serde_json::json!({ "path": path, "ms": 9000 }));
        assert!(waited.ok, "chatWait failed: {}", waited.message);
        assert_eq!(wait_prompts(dir.path(), 1).len(), 1);

        // A message with a picture, said slowly: the agent gets its text — which names the
        // picture as the notebook keeps it — and the picture itself.
        let sent = stage.call(
            "chatSend",
            serde_json::json!({
                "path": path,
                "text": "Co tu widać? powoli",
                "pictures": [picture_param("Paragon żabki.jpg", JPEG_BYTES)],
            }),
        );
        assert!(sent.ok, "chatSend failed: {}", sent.message);
        // While it answers, another one waits its turn with a picture of its own.
        let queued = stage.call(
            "chatSend",
            serde_json::json!({
                "path": path,
                "text": "",
                "mode": "queue",
                "pictures": [picture_param("ekran.png", PNG_BYTES)],
            }),
        );
        assert!(queued.ok, "chatSend (queue) failed: {}", queued.message);

        let got = wait_prompts(dir.path(), 3);
        let kept = kept_chat_pictures(dir.path());
        assert_eq!(kept.len(), 2, "{kept:?}");
        let first = got[1].as_array().expect("blocks");
        assert_eq!(first.len(), 2, "{first:?}");
        assert_eq!(first[0]["type"], "text");
        let (said, named) =
            brulion_acp::split_chat_pictures(first[0]["text"].as_str().unwrap_or_default());
        assert_eq!(said, "Co tu widać? powoli");
        assert_eq!(named.len(), 1);
        assert!(kept.contains(&named[0]), "{named:?} not among {kept:?}");
        assert_eq!(first[1]["type"], "image");
        assert_eq!(first[1]["mimeType"], "image/jpeg");
        assert_eq!(
            first[1]["data"],
            brulion_qt::base64::encode(JPEG_BYTES).as_str()
        );
        // The one from the queue: its picture went with it.
        let second = got[2].as_array().expect("blocks");
        assert_eq!(second.len(), 2, "{second:?}");
        let (said, named) =
            brulion_acp::split_chat_pictures(second[0]["text"].as_str().unwrap_or_default());
        assert_eq!((said.as_str(), named.len()), ("", 1));
        assert_eq!(second[1]["type"], "image");
        assert_eq!(second[1]["mimeType"], "image/png");
        assert_eq!(
            second[1]["data"],
            brulion_qt::base64::encode(PNG_BYTES).as_str()
        );
    }

    #[test]
    fn chat_start_refuses_an_agent_in_a_project_nobody_registered() {
        let dir = tempfile::tempdir().unwrap();
        let mut stage = stage_with_project_and_agent(dir.path());
        let refused = stage.call(
            "chatStart",
            serde_json::json!({ "text": "Policz", "project": "nie-ma", "partner": "acp:skrypt" }),
        );
        assert!(!refused.ok);
        assert_eq!(refused.code, control_error::NOT_FOUND);
        let listed = stage.call("chats", serde_json::json!({}));
        assert_eq!(listed.result["threads"], serde_json::json!([]));
        assert_eq!(listed.result["conversations"], serde_json::json!([]));
        assert_eq!(listed.result["total"], 0);
    }

    #[test]
    fn chat_wait_times_out_while_the_turn_runs_and_refuses_what_it_cannot_wait_for() {
        let dir = tempfile::tempdir().unwrap();
        let mut stage = stage_with_project_and_agent(dir.path());

        let missing = stage.call("chatWait", serde_json::json!({ "ms": 100 }));
        assert!(!missing.ok);
        assert_eq!(missing.code, control_error::BAD_PARAMS);
        let unknown = stage.call(
            "chatWait",
            serde_json::json!({ "path": "AI/thread--nie-ma.md", "ms": 100 }),
        );
        assert!(!unknown.ok);
        assert_eq!(unknown.code, control_error::NOT_FOUND);

        // The scripted agent never ends a turn that says "czekaj".
        let started = stage.call(
            "chatStart",
            serde_json::json!({ "text": "czekaj", "project": "Spiżarnia", "partner": "acp:skrypt" }),
        );
        assert!(started.ok, "chatStart failed: {}", started.message);
        let path = started.result["path"].as_str().expect("path").to_owned();
        let asked = Instant::now();
        let late = stage.call("chatWait", serde_json::json!({ "path": path, "ms": 300 }));
        assert!(!late.ok);
        assert_eq!(late.code, control_error::TIMEOUT);
        assert!(
            asked.elapsed() >= Duration::from_millis(300),
            "{:?}",
            asked.elapsed()
        );
        let mine = conversations_named(&mut stage, "czekaj");
        assert_eq!(mine.len(), 1, "{mine:?}");
        assert_eq!(mine[0]["state"], "running");

        // A conversation without an agent has no turn to wait for: its answer at once.
        let plain = stage.call(
            "chatStart",
            serde_json::json!({ "text": "Podsumuj notatki" }),
        );
        assert!(plain.ok, "chatStart failed: {}", plain.message);
        let waited = stage.call(
            "chatWait",
            serde_json::json!({ "path": plain.result["path"], "ms": 5000 }),
        );
        assert!(waited.ok, "chatWait failed: {}", waited.message);
        assert_eq!(waited.result["state"], "idle");
        assert!(
            !waited.result["answer"]
                .as_str()
                .unwrap_or_default()
                .is_empty()
        );
    }

    #[test]
    fn app_lock_rejects_ipc_note_search_vault_and_mutation_commands() {
        let mut stage = Stage::new(Box::new(|_| None));
        {
            let state = stage.handle.state::<Mutex<AppBackend>>();
            let mut backend = state.lock().unwrap();
            backend
                .dispatch(
                    "lock.configure",
                    serde_json::json!({ "newPassphrase": "test-pin-1234" }),
                )
                .expect("configure lock pin");
            backend
                .dispatch("lock.lock", serde_json::json!({}))
                .expect("lock app");
        }

        // `hello` stays allowed while locked.
        let hello = stage.call("hello", serde_json::json!({}));
        assert!(hello.ok, "hello should remain allowed when locked");

        // Vault, note, chat, settings, eval, and UI mutation commands MUST fail with code `"locked"`.
        for (method, params) in [
            ("chats", serde_json::json!({})),
            ("chatStart", serde_json::json!({ "text": "secret" })),
            ("open", serde_json::json!({ "ref": "SecretNote" })),
            ("capture", serde_json::json!({ "text": "quick note" })),
            ("navigate", serde_json::json!({ "route": "journal" })),
            ("settings", serde_json::json!({})),
            ("eval", serde_json::json!({ "code": "return 1" })),
            ("screenshot", serde_json::json!({})),
        ] {
            let reply = stage.call(method, params);
            assert!(
                !reply.ok,
                "IPC method `{method}` must be rejected while app is locked"
            );
            assert_eq!(
                reply.code, "locked",
                "IPC method `{method}` should fail with code 'locked', got: {}",
                reply.code
            );
        }
    }

    fn set_pin(handle: &AppHandle<tauri::test::MockRuntime>) {
        let state = handle.state::<Mutex<AppBackend>>();
        let mut backend = state.lock().unwrap();
        backend
            .dispatch(
                "lock.configure",
                serde_json::json!({ "newPassphrase": "źdźbło" }),
            )
            .unwrap();
    }

    fn lock_app(handle: &AppHandle<tauri::test::MockRuntime>) {
        let state = handle.state::<Mutex<AppBackend>>();
        let mut backend = state.lock().unwrap();
        backend
            .dispatch("lock.lock", serde_json::json!({}))
            .unwrap();
        assert!(backend.is_locked());
    }

    #[test]
    fn state_of_a_locked_app_tells_neither_names_nor_texts_of_notes() {
        const LOCK: &str = "lock-screen-overlay";
        let popup = |name: &str, text: &str| serde_json::json!({ "type": "dialog", "objectName": name, "handle": "h1", "text": text });
        let shown = serde_json::json!({
            "currentRoute": { "view": "page", "path": "Zażółć.md", "tag": "gęślą" },
            "canGoBack": true,
            "focusedItem": { "objectName": "block-editor", "text": "gęślą jaźń" },
            "openPopups": [popup("rename-dialog", "Zmień nazwę: Zażółć"), popup(LOCK, "Zablokowane")],
            "lastToasts": [{ "text": "Zapisano „Zażółć”", "kind": "success" }],
            "window": { "width": 1280, "height": 800, "visible": true, "active": true },
            "touchUi": false,
            "qaCoverage": { "destinations": ["page"] },
            "layoutHealth": { "findings": [{ "text": "gęślą jaźń" }] },
            "jsErrors": {
                "since": "2026-07-01T08:00:00.000Z",
                "count": 1,
                "ignored": 0,
                "entries": [{ "message": "Error: Zażółć.md" }],
            },
        });
        let answer = shown.clone();
        let mut stage = Stage::new(Box::new(move |_| Some(Ok(answer.clone()))));
        stage.runtime.report_ui_state(UiLiveState {
            destination: "page".to_owned(),
            page_id: "Zażółć.md".to_owned(),
            page_title: "Zażółć".to_owned(),
            focused: true,
            ..UiLiveState::default()
        });
        set_pin(&stage.handle);

        let open = stage.call("state", serde_json::json!({}));
        assert_eq!(open.result["locked"], false);
        assert_eq!(open.result["pageId"], "Zażółć.md");
        assert_eq!(open.result["pageTitle"], "Zażółć");
        assert_eq!(open.result["openPopups"], shown["openPopups"]);
        assert_eq!(open.result["layoutHealth"], shown["layoutHealth"]);

        lock_app(&stage.handle);
        let locked = stage.call("state", serde_json::json!({}));
        assert!(locked.ok, "{} {}", locked.code, locked.message);
        let told = locked.result.to_string();
        for secret in ["Zażółć", "gęślą", "jaźń"] {
            assert!(!told.contains(secret), "{secret} in {told}");
        }
        // What the script needs to know: that it is locked, in which window and which language.
        let result = &locked.result;
        assert_eq!(result["locked"], true);
        assert_eq!(result["status"], "ready");
        assert_eq!(result["pageId"], "");
        assert_eq!(result["pageTitle"], "");
        assert_eq!(
            result["currentRoute"],
            serde_json::json!({ "view": "page" })
        );
        assert_eq!(
            result["openPopups"],
            serde_json::json!([popup(LOCK, "Zablokowane")])
        );
        assert_eq!(
            result["jsErrors"],
            serde_json::json!({ "since": "2026-07-01T08:00:00.000Z", "count": 1, "ignored": 0, "entries": [] })
        );
        assert_eq!(result["window"], shown["window"]);
        assert_eq!(result["language"], open.result["language"]);
        assert_eq!(result["vault"], open.result["vault"]);
        for left_out in ["focusedItem", "lastToasts", "layoutHealth", "qaCoverage"] {
            assert!(result.get(left_out).is_none(), "{left_out}: {told}");
        }
    }

    /// Asked for while the app was open and answered once it is locked, each of these would tell
    /// a script what the lock hides.
    #[test]
    fn requests_that_wait_are_refused_when_the_app_locks() {
        let mut stage = Stage::new(silent());
        set_pin(&stage.handle);
        let since = stage.runtime.shared.last_event_id() + 1_000_000;
        let handle = stage.handle.clone();
        let answers = stage.serve(move |socket| {
            let waiting: Vec<_> = [
                (
                    "events",
                    serde_json::json!({ "since": since, "wait": 20_000 }),
                ),
                (
                    "chatLive",
                    serde_json::json!({ "since": 1_000_000_000, "timeout": 20_000 }),
                ),
                (
                    "waitFor",
                    serde_json::json!({ "text": "Zażółć", "ms": 20_000 }),
                ),
            ]
            .into_iter()
            .map(|(method, params)| {
                let socket = socket.clone();
                std::thread::spawn(move || {
                    (
                        method,
                        ask(&socket, method, &params, Duration::from_secs(10)),
                    )
                })
            })
            .collect();
            std::thread::sleep(Duration::from_millis(200));
            assert!(waiting.iter().all(|w| !w.is_finished()), "all of them wait");
            lock_app(&handle);
            waiting
                .into_iter()
                .map(|w| w.join().unwrap())
                .collect::<Vec<_>>()
        });
        for (method, answer) in answers {
            assert_eq!(answer.code, "locked", "{method}: {answer:?}");
        }
        // The window gives up what it was asked for as well.
        let asked: Vec<String> = stage
            .asked()
            .into_iter()
            .map(|(method, _)| method)
            .collect();
        assert_eq!(asked, ["waitFor", UI_CANCEL_METHOD]);
    }

    #[test]
    fn ipc_open_passes_through_base_and_canvas_files_to_frontend() {
        use tauri::Listener;

        let mut stage = Stage::new(Box::new(|_| None));
        let vault_dir = tempfile::tempdir().unwrap();
        std::fs::write(
            vault_dir.path().join("Projekty.base"),
            "views:\n  - type: table\n    name: Projekty\n",
        )
        .unwrap();
        std::fs::create_dir_all(vault_dir.path().join("canvases")).unwrap();
        std::fs::write(
            vault_dir.path().join("canvases").join("Mapa.canvas"),
            r#"{"nodes":[],"edges":[]}"#,
        )
        .unwrap();

        {
            let state = stage.handle.state::<Mutex<AppBackend>>();
            let mut backend = state.lock().unwrap();
            backend
                .dispatch(
                    "vault.open",
                    serde_json::json!({ "path": vault_dir.path().to_string_lossy() }),
                )
                .expect("open temp vault");
        }

        let actions: Arc<Mutex<Vec<serde_json::Value>>> = Arc::new(Mutex::new(Vec::new()));
        let captured = Arc::clone(&actions);
        stage._app.listen_any(IPC_ACTION_EVENT, move |event| {
            let payload: serde_json::Value = serde_json::from_str(event.payload()).unwrap();
            captured.lock().unwrap().push(payload);
        });

        // Open `.base` directly by filename.
        let open_base = stage.call("open", serde_json::json!({ "ref": "Projekty.base" }));
        assert!(
            open_base.ok,
            "open Projekty.base failed: {}",
            open_base.message
        );
        assert_eq!(open_base.result["path"], "Projekty.base");
        assert_eq!(open_base.result["route"]["path"], "Projekty.base");

        // Open `.canvas` located inside `canvases/` by basename.
        let open_canvas = stage.call("open", serde_json::json!({ "ref": "Mapa.canvas" }));
        assert!(
            open_canvas.ok,
            "open Mapa.canvas failed: {}",
            open_canvas.message
        );
        assert_eq!(open_canvas.result["path"], "canvases/Mapa.canvas");
        assert_eq!(open_canvas.result["route"]["path"], "canvases/Mapa.canvas");

        let emitted = actions.lock().unwrap();
        assert_eq!(emitted.len(), 2);
        assert_eq!(emitted[0]["action"], "open");
        assert_eq!(emitted[0]["path"], "Projekty.base");
        assert_eq!(emitted[0]["target"]["pageId"], "Projekty.base");
        assert_eq!(emitted[1]["action"], "open");
        assert_eq!(emitted[1]["path"], "canvases/Mapa.canvas");
        assert_eq!(emitted[1]["target"]["pageId"], "canvases/Mapa.canvas");
    }

    #[test]
    fn ipc_open_emits_resolved_destination_for_pdf_drawing_attachments_and_encrypted_notes() {
        use tauri::Listener;

        let mut stage = Stage::new(Box::new(|_| None));
        let vault_dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(vault_dir.path().join("zasoby")).unwrap();
        std::fs::create_dir_all(vault_dir.path().join("assets")).unwrap();
        std::fs::write(vault_dir.path().join("zasoby/raport.pdf"), b"%PDF-1.4\n").unwrap();
        std::fs::write(vault_dir.path().join("zasoby/dane.geojson"), b"{}").unwrap();
        std::fs::write(vault_dir.path().join("zasoby/kopia.7z"), b"7z").unwrap();
        std::fs::write(
            vault_dir.path().join("assets/logo.svg"),
            b"<svg xmlns=\"http://www.w3.org/2000/svg\"></svg>",
        )
        .unwrap();
        std::fs::write(vault_dir.path().join("Sejf.mdenc"), b"BRL1").unwrap();

        {
            let state = stage.handle.state::<Mutex<AppBackend>>();
            let mut backend = state.lock().unwrap();
            backend
                .dispatch(
                    "vault.open",
                    serde_json::json!({ "path": vault_dir.path().to_string_lossy() }),
                )
                .expect("open temp vault");
            backend
                .dispatch(
                    "drawing.save",
                    serde_json::json!({ "name": "szkic", "width": 800.0, "height": 600.0, "elements": [] }),
                )
                .expect("save drawing");
        }

        let actions: Arc<Mutex<Vec<serde_json::Value>>> = Arc::new(Mutex::new(Vec::new()));
        let captured = Arc::clone(&actions);
        stage._app.listen_any(IPC_ACTION_EVENT, move |event| {
            let payload: serde_json::Value = serde_json::from_str(event.payload()).unwrap();
            captured.lock().unwrap().push(payload);
        });

        assert!(
            stage
                .call("open", serde_json::json!({ "ref": "raport.pdf#page=3" }))
                .ok
        );
        assert!(
            stage
                .call("open", serde_json::json!({ "ref": "szkic.svg" }))
                .ok
        );
        assert!(
            stage
                .call("open", serde_json::json!({ "ref": "logo.svg" }))
                .ok
        );
        assert!(
            stage
                .call("open", serde_json::json!({ "ref": "dane.geojson" }))
                .ok
        );
        assert!(
            stage
                .call("open", serde_json::json!({ "ref": "kopia.7z" }))
                .ok
        );
        assert!(
            stage
                .call("open", serde_json::json!({ "ref": "Sejf.mdenc" }))
                .ok
        );

        let emitted = actions.lock().unwrap();
        assert_eq!(emitted.len(), 6);
        assert_eq!(emitted[0]["target"]["destination"], "pdf");
        assert_eq!(emitted[0]["target"]["heading"], "page=3");
        assert_eq!(emitted[1]["target"]["destination"], "drawing");
        assert_eq!(emitted[2]["target"]["destination"], "attachments");
        assert_eq!(emitted[3]["target"]["destination"], "attachments");
        assert_eq!(emitted[4]["target"]["destination"], "attachments");
        assert_eq!(emitted[5]["target"]["destination"], "page");
    }

    #[test]
    fn open_and_navigate_sent_before_the_page_listens_are_kept_for_it_numbered() {
        use tauri::Listener;

        let mut stage = Stage::new(silent());
        let vault_dir = tempfile::tempdir().unwrap();
        std::fs::write(
            vault_dir.path().join("Żółta łąka nad rzeką.md"),
            "- Kaczeńce i źdźbła traw\n",
        )
        .unwrap();
        {
            let state = stage.handle.state::<Mutex<AppBackend>>();
            let mut backend = state.lock().unwrap();
            backend
                .dispatch(
                    "vault.open",
                    serde_json::json!({ "path": vault_dir.path().to_string_lossy() }),
                )
                .expect("open temp vault");
        }

        // Nobody listens yet, as while the page starts: the client is answered all the same.
        let tasks = stage.call("navigate", serde_json::json!({ "route": "tasks" }));
        assert!(tasks.ok, "{}", tasks.message);
        let page = stage.call("open", serde_json::json!({ "ref": "Żółta łąka nad rzeką" }));
        assert!(page.ok, "{}", page.message);
        // A palette command is not kept: only where the window goes is.
        let _ = stage.call("command", serde_json::json!({ "id": "toggle-focus" }));

        let kept = stage.runtime.take_pending_actions();
        assert_eq!(kept.len(), 2, "{kept:#?}");
        assert_eq!(kept[0]["action"], "navigate");
        assert_eq!(kept[0]["destination"], "tasks");
        assert_eq!(kept[0]["seq"], 1);
        assert_eq!(kept[1]["action"], "open");
        assert_eq!(kept[1]["path"], "Żółta łąka nad rzeką.md");
        assert_eq!(kept[1]["seq"], 2);
        // Taken once.
        assert!(stage.runtime.take_pending_actions().is_empty());

        // A page that listens hears the action with the number it is kept under.
        let heard: Arc<Mutex<Vec<serde_json::Value>>> = Arc::new(Mutex::new(Vec::new()));
        let noted = Arc::clone(&heard);
        stage._app.listen_any(IPC_ACTION_EVENT, move |event| {
            noted
                .lock()
                .unwrap()
                .push(serde_json::from_str(event.payload()).unwrap());
        });
        let calendar = stage.call("navigate", serde_json::json!({ "route": "calendar" }));
        assert!(calendar.ok, "{}", calendar.message);
        let heard = heard.lock().unwrap().clone();
        let kept = stage.runtime.take_pending_actions();
        assert_eq!(heard.len(), 1, "{heard:#?}");
        // Numbers go on, taken or not, and what is heard is what is kept.
        assert_eq!(heard[0]["seq"], 3);
        assert_eq!(kept, heard);
    }

    #[test]
    fn the_kept_actions_are_few_and_the_oldest_go_first() {
        let shared = IpcShared::new("test".to_owned(), String::new(), true);
        for i in 0..40 {
            let emitted = shared.keep_action(serde_json::json!({
                "action": "navigate",
                "destination": if i % 2 == 0 { "tasks" } else { "calendar" },
            }));
            assert_eq!(emitted["seq"], i + 1);
        }
        let kept = shared.take_pending_actions();
        assert_eq!(kept.len(), MAX_PENDING_ACTIONS);
        assert_eq!(kept.first().map(|a| a["seq"].clone()), Some(9.into()));
        assert_eq!(kept.last().map(|a| a["seq"].clone()), Some(40.into()));
        assert!(shared.take_pending_actions().is_empty());
    }

    #[test]
    fn merge_window_state_forwards_qa_coverage_and_layout_health() {
        let base = serde_json::json!({ "status": "ready" });
        let window = serde_json::json!({
            "qaCoverage": {
                "destinations": ["journal", "settings"],
                "settingsSections": ["appearance"],
            },
            "layoutHealth": {
                "scrollWidth": 1200,
                "clientWidth": 1200,
                "overflow": false,
                "renderError": null,
            },
            "ignoredExtra": true,
        });
        let merged = merge_window_state(base, Some(&window));
        let expected = serde_json::json!(["journal", "settings"]);
        assert_eq!(merged["qaCoverage"]["destinations"], expected);
        assert_eq!(merged["layoutHealth"]["overflow"], false);
        assert!(merged.get("ignoredExtra").is_none());
    }

    #[test]
    fn merge_window_state_forwards_js_errors_with_secrets_masked() {
        let base = serde_json::json!({ "status": "ready" });
        let window = serde_json::json!({
            "jsErrors": {
                "since": "2026-12-21T00:00:00.000Z",
                "count": 2,
                "ignored": 0,
                "entries": [
                    {
                        "kind": "unhandledrejection",
                        "message": "Error: PROPFIND https://anna:tajne-haslo@chmura.example/dav/Zażółć nie powiodło się",
                        "source": "index.js",
                        "line": 12,
                        "column": 34,
                        "at": "2026-12-21T00:00:01.000Z"
                    },
                    {
                        "kind": "error",
                        "message": "TypeError: żółw is undefined",
                        "source": "index.js",
                        "line": 56,
                        "column": 7,
                        "at": "2026-12-21T00:00:02.000Z"
                    },
                    "not an entry"
                ]
            }
        });
        let merged = merge_window_state(base, Some(&window));
        assert_eq!(merged["jsErrors"]["count"], 2);
        let first_message = merged["jsErrors"]["entries"][0]["message"]
            .as_str()
            .expect("first message string");
        assert!(!first_message.contains("tajne-haslo"));
        assert!(first_message.contains("https://***@chmura.example/dav/Zażółć"));
        assert_eq!(
            merged["jsErrors"]["entries"][1]["message"],
            "TypeError: żółw is undefined"
        );
        assert_eq!(merged["jsErrors"]["entries"][2], "not an entry");

        let malformed = merge_window_state(
            serde_json::json!({}),
            Some(&serde_json::json!({ "jsErrors": 7 })),
        );
        assert_eq!(malformed["jsErrors"], 7);
    }

    fn ask_as(
        socket: &str,
        client_name: &str,
        method: &str,
        params: &serde_json::Value,
        wait: Duration,
    ) -> Answer {
        let name = client_name.to_owned();
        let mut client = ControlClient::with_environment(socket, move |var| {
            (var == brulion_ipc::client::CLIENT_VARIABLE).then(|| name.clone())
        });
        assert!(
            client.connect(Duration::from_secs(5)),
            "{}",
            client.error_string()
        );
        let QtValue::Object(object) = serde_to_qt(params) else {
            panic!("params are an object");
        };
        let response = client.call(method, &object, wait);
        let result = match &response.result {
            QtValue::Object(o) => qt_object_to_serde(o),
            _ => serde_json::Value::Null,
        };
        Answer {
            ok: response.ok,
            result,
            code: response.code,
            message: response.message,
            details: qt_object_to_serde(&response.details),
        }
    }

    impl Stage {
        fn with_full_runtimes(script: Box<WindowScript>) -> (Stage, tempfile::TempDir) {
            let stage = Stage::new(script);
            let vault_dir = tempfile::tempdir().unwrap();
            let vault_str = vault_dir.path().to_string_lossy().into_owned();
            {
                let backend_state = stage.handle.state::<Mutex<AppBackend>>();
                let mut backend = backend_state.lock().unwrap();
                backend
                    .dispatch("vault.open", serde_json::json!({ "path": vault_str }))
                    .unwrap();
            }
            stage._app.manage(ExtensionsVmRuntime::new());
            stage._app.manage(AutomationRuntime::with_state_path(None));
            (stage, vault_dir)
        }

        fn call_as(
            &mut self,
            client_name: &'static str,
            method: &'static str,
            params: serde_json::Value,
        ) -> Answer {
            self.serve(move |socket| {
                ask_as(
                    &socket,
                    client_name,
                    method,
                    &params,
                    Duration::from_secs(10),
                )
            })
        }
    }

    #[test]
    fn navigate_supports_extension_and_preserves_line_heading_query_in_target_json() {
        assert_eq!(map_view_to_destination("extension"), Some("extension"));
        assert_eq!(map_view_to_destination("ext"), Some("extension"));

        let ext_nav = parse_navigate_params(&serde_json::json!({
            "route": { "view": "extension", "extensionId": "silownia", "viewId": "progress" }
        }))
        .unwrap();
        assert_eq!(ext_nav.destination, "extension");
        assert_eq!(ext_nav.extension_id.as_deref(), Some("silownia"));
        assert_eq!(ext_nav.view_id.as_deref(), Some("progress"));
        assert_eq!(
            ext_nav.to_target_json(),
            serde_json::json!({
                "destination": "extension",
                "extensionId": "silownia",
                "viewId": "progress",
            })
        );
        assert_eq!(
            ext_nav.to_route_json(),
            serde_json::json!({
                "view": "extension",
                "extensionId": "silownia",
                "viewId": "progress",
            })
        );

        let page_nav = parse_navigate_params(&serde_json::json!({
            "route": {
                "view": "page",
                "path": "Zażółć.md",
                "line": 42,
                "heading": "Żółty nagłówek"
            }
        }))
        .unwrap();
        let target = page_nav.to_target_json();
        assert_eq!(target["pageId"], "Zażółć.md");
        assert_eq!(target["line"], 42);
        assert_eq!(target["heading"], "Żółty nagłówek");

        let search_nav = parse_navigate_params(&serde_json::json!({
            "route": { "view": "search", "query": "zażółć gęślą" }
        }))
        .unwrap();
        assert_eq!(search_nav.to_target_json()["query"], "zażółć gęślą");
    }

    #[test]
    fn an_extension_is_listed_with_its_state_and_the_events_it_hears() {
        use crate::extensions_vm::{ExtensionCommandRefDto, ExtensionViewRefDto};
        let extension = |id: &str, path: Option<&str>| ExtensionRuntimeDto {
            id: id.to_owned(),
            name: "Żółw".to_owned(),
            description: String::new(),
            builtin: path.is_none(),
            enabled: true,
            state: "running".to_owned(),
            permissions: vec!["write".to_owned()],
            path: path.map(str::to_owned),
            commands: vec![ExtensionCommandRefDto {
                id: "licz".to_owned(),
                label: "Policz żółwie".to_owned(),
            }],
            views: vec![ExtensionViewRefDto {
                id: "panel".to_owned(),
                title: "Staw".to_owned(),
            }],
            errors: Vec::new(),
            hooks: vec!["change".to_owned(), "open".to_owned()],
            reactions_stopped: None,
            live: None,
        };
        let mut stopped = extension("page:Zbieg.md", Some("Zbieg.md"));
        stopped.hooks.clear();
        stopped.reactions_stopped = Some("model".to_owned());
        stopped.errors = vec!["pierwszy".to_owned(), "drugi".to_owned()];
        let mut live = extension("żywe", None);
        live.live = Some("agent".to_owned());
        live.hooks.clear();
        live.reactions_stopped = Some("writes".to_owned());
        let known = [
            live,
            extension("fiszki", None),
            stopped,
            extension("plik", Some(".brulion/extensions/plik.luau")),
        ];
        let mut answer = serde_json::json!({ "extensions": [
            { "id": "fiszki", "trusted": true,
              "commands": [{ "id": "powtorki", "title": "Powtórki", "description": "Zacznij" }],
              "views": [{ "id": "talia", "title": "Talia", "icon": "layers" }] }, { "id": "page:Zbieg.md" }, { "id": "plik" },
            { "id": "nieznane" }
        ], "live": [{ "id": "żywe", "state": "running" }, { "id": "fiszki" }] });
        add_what_the_vm_knows(&mut answer, &known);
        let all = &answer["extensions"];
        assert_eq!(
            all[0],
            serde_json::json!({
                "id": "fiszki", "trusted": true, "title": "Żółw", "kind": "builtin",
                "state": "running", "message": "", "permissions": ["write"],
                "commands": [{ "id": "powtorki", "title": "Powtórki", "description": "Zacznij" }],
                "views": [{ "id": "talia", "title": "Talia", "icon": "layers" }],
                "hooks": ["change", "open"]
            })
        );
        assert_eq!(all[1]["kind"], "page");
        // What only the VM knows has the same shape.
        for page in [&all[1], &all[2]] {
            let commands = serde_json::json!([{ "id": "licz", "title": "Policz żółwie" }]);
            assert_eq!(page["commands"], commands);
            let views = serde_json::json!([{ "id": "panel", "title": "Staw" }]);
            assert_eq!(page["views"], views);
        }
        assert_eq!(all[1]["path"], "Zbieg.md");
        assert_eq!(all[1]["message"], "pierwszy\ndrugi");
        assert_eq!(all[1]["hooks"], serde_json::json!([]));
        assert_eq!(all[1]["reactionsStopped"], "model");
        assert_eq!(all[2]["kind"], "file");
        assert_eq!(all[3], serde_json::json!({ "id": "nieznane" }));
        assert_eq!(
            answer["live"],
            serde_json::json!([
                { "id": "żywe", "state": "running", "hooks": [], "reactionsStopped": "writes" },
                { "id": "fiszki" }
            ])
        );
    }

    #[test]
    fn settings_and_set_cover_all_desktop_app_settings_fields() {
        let mut backend = AppBackend::new();
        let snapshot = backend
            .dispatch("settings.get", serde_json::json!({}))
            .unwrap();
        let formatted = format_settings_response(&snapshot);
        let listed_keys: std::collections::BTreeSet<String> = formatted["settings"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|e| e["key"].as_str().map(str::to_owned))
            .collect();

        let desktop_snapshot_keys: std::collections::BTreeSet<String> = snapshot
            .as_object()
            .unwrap()
            .keys()
            .filter(|k| !k.starts_with("android"))
            .cloned()
            .collect();

        // Every single non-Android key from AppSettingsSnapshot must be listed AND settable.
        assert_eq!(listed_keys, desktop_snapshot_keys);
        assert!(listed_keys.len() >= 51, "got {} keys", listed_keys.len());
        for key in &desktop_snapshot_keys {
            assert_eq!(
                canonical_setting_key(key),
                Some(key.as_str()),
                "missing canonical_setting_key for `{key}`"
            );
        }

        // Verify newly added structured keys validate against AppSettingsPatch.
        let (k1, _) = parse_set_params(&serde_json::json!({
            "key": "ocrFormats",
            "value": ["png", "pdf"]
        }))
        .unwrap();
        assert_eq!(k1, "ocrFormats");
        let (k2, _) = parse_set_params(&serde_json::json!({
            "key": "reminder_sound",
            "value": { "mode": "default", "uri": "", "title": "" }
        }))
        .unwrap();
        assert_eq!(k2, "reminderSound");
        let (k3, _) = parse_set_params(&serde_json::json!({
            "key": "alarmSound",
            "value": { "mode": "silent", "uri": "", "title": "" }
        }))
        .unwrap();
        assert_eq!(k3, "alarmSound");
    }

    #[test]
    fn eval_console_load_unload_reload_and_contributions_work_end_to_end() {
        let (mut stage, _vault) = Stage::with_full_runtimes(silent());

        // 1. `eval` prints Polish text and returns a computed value.
        let eval_res = stage.call(
            "eval",
            serde_json::json!({ "code": "print('Zażółć gęślą jaźń'); return 40 + 2" }),
        );
        assert!(eval_res.ok, "{} {}", eval_res.code, eval_res.message);
        assert_eq!(eval_res.result["ok"], true);
        assert_eq!(eval_res.result["value"], 42);
        assert_eq!(
            eval_res.result["printed"],
            serde_json::json!(["Zażółć gęślą jaźń"])
        );

        // 2. `console` returns the numbered console ring buffer and paginates with `since`.
        let console1 = stage.call("console", serde_json::json!({}));
        assert!(console1.ok, "{} {}", console1.code, console1.message);
        let lines = console1.result["lines"].as_array().unwrap();
        assert!(
            lines
                .iter()
                .any(|l| l["text"].as_str() == Some("Zażółć gęślą jaźń")),
            "console lines: {lines:?}"
        );
        let cursor = console1.result["next"].as_u64().unwrap();
        assert!(cursor >= 1);
        let console2 = stage.call("console", serde_json::json!({ "since": cursor }));
        assert!(console2.ok);
        assert_eq!(console2.result["lines"].as_array().unwrap().len(), 0);

        // 3. `load` loads a live Luau extension registering a command, view, and toolbar contribution.
        let luau_src = r#"
            brulion.command("policz", function() return 7 end)
            brulion.view("panel", function()
                return brulion.ui.column({ brulion.ui.heading("Zażółć") })
            end)
            brulion.app.contribute("toolbar", {
                id = "btn-zolc",
                label = "Żółć",
                command = "policz",
            })
        "#;
        let loaded = stage.call(
            "load",
            serde_json::json!({
                "id": "licznik-live",
                "title": "Licznik Żółć",
                "source": luau_src,
                "permissions": "write, app"
            }),
        );
        assert!(loaded.ok, "{} {}", loaded.code, loaded.message);
        assert_eq!(loaded.result["ok"], true);
        assert_eq!(loaded.result["id"], "licznik-live");
        assert_eq!(loaded.result["commands"], serde_json::json!(["policz"]));
        assert_eq!(loaded.result["views"], serde_json::json!(["panel"]));
        assert_eq!(loaded.result["contributions"], 1);

        // 4. `extensions` reports the live extension, and `contributions` exposes its toolbar button.
        let exts = stage.call("extensions", serde_json::json!({}));
        assert!(exts.ok, "{} {}", exts.code, exts.message);
        let listed = exts.result["extensions"].as_array().unwrap();
        assert!(!listed.is_empty());
        for ext in listed {
            assert_eq!(ext["kind"], "builtin", "{ext}");
            assert!(ext["state"].is_string() && ext["hooks"].is_array(), "{ext}");
        }
        assert!(
            exts.result["live"]
                .as_array()
                .unwrap()
                .iter()
                .any(|e| e["id"] == "licznik-live")
        );

        let contribs = stage.call("contributions", serde_json::json!({ "slot": "toolbar" }));
        assert!(contribs.ok, "{} {}", contribs.code, contribs.message);
        assert!(
            contribs.result["contributions"]
                .as_array()
                .unwrap()
                .iter()
                .any(|c| c["extension"] == "licznik-live" && c["id"] == "btn-zolc"),
            "contributions: {}",
            contribs.result
        );

        let bad_slot = stage.call(
            "contributions",
            serde_json::json!({ "slot": "nieistniejacy" }),
        );
        assert!(!bad_slot.ok);
        assert_eq!(bad_slot.code, control_error::BAD_PARAMS);

        // The window's list has it (it asks after the `extensions.changed` the load emitted), the
        // palette's commands too, and one of them goes to the window to run.
        let overlay = {
            let state = stage.handle.state::<Mutex<AppBackend>>();
            let mut backend = state.lock().unwrap();
            backend
                .dispatch("extensions.list", serde_json::json!({}))
                .unwrap()["overlay"]
                .clone()
        };
        assert_eq!(overlay["live"], serde_json::json!(["licznik-live"]));
        assert_eq!(overlay["commands"][0]["commandId"], "policz");
        assert_eq!(overlay["contributions"][0]["id"], "btn-zolc");
        let palette = stage.call("commands", serde_json::json!({}));
        let entry = |id: &str| -> Option<serde_json::Value> {
            palette.result["commands"]
                .as_array()?
                .iter()
                .find(|c| c["id"] == id)
                .cloned()
        };
        let command = entry("ext.licznik-live.policz").expect("the live command");
        assert_eq!(command["subtitle"], "Licznik Żółć");
        assert!(entry("extview.licznik-live.panel").is_some());
        assert!(entry("ext.silownia.start").is_some());
        assert!(entry("ext.silownia.log-workout").is_none());
        let asked = Arc::new(Mutex::new(Vec::<serde_json::Value>::new()));
        let sink = Arc::clone(&asked);
        tauri::Listener::listen_any(&stage._app, IPC_ACTION_EVENT, move |event| {
            sink.lock()
                .unwrap()
                .push(serde_json::from_str(event.payload()).unwrap());
        });
        let ran = stage.call(
            "command",
            serde_json::json!({ "id": "ext.licznik-live.policz" }),
        );
        assert!(ran.ok, "{} {}", ran.code, ran.message);
        assert_eq!(
            asked.lock().unwrap()[0]["params"],
            serde_json::json!({
                "extensionId": "licznik-live", "commandId": "policz", "viewId": null
            })
        );
        let unknown = stage.call(
            "command",
            serde_json::json!({ "id": "ext.licznik-live.nic" }),
        );
        assert!(!unknown.ok);
        assert_eq!(unknown.code, control_error::NOT_FOUND);

        // 5. Loading invalid Luau returns `ok: false` with `error` & `line`, keeping previous version intact.
        let broken = stage.call(
            "load",
            serde_json::json!({
                "id": "licznik-live",
                "source": "local x = 1\nfunction broken("
            }),
        );
        assert!(broken.ok);
        assert_eq!(broken.result["ok"], false);
        assert!(
            broken.result["error"]
                .as_str()
                .is_some_and(|s| !s.is_empty())
        );
        let still_live = stage.call("extensions", serde_json::json!({}));
        assert!(
            still_live.result["live"]
                .as_array()
                .unwrap()
                .iter()
                .any(|e| e["id"] == "licznik-live")
        );

        // 6. `reload` reloads vault extensions while preserving live extensions.
        let reloaded = stage.call("reload", serde_json::json!({}));
        assert!(reloaded.ok, "{} {}", reloaded.code, reloaded.message);
        assert_eq!(reloaded.result["live"], serde_json::json!(["licznik-live"]));

        // 7. `unload` removes the live extension; a second unload returns `not_found`.
        let unloaded = stage.call("unload", serde_json::json!({ "id": "licznik-live" }));
        assert!(unloaded.ok, "{} {}", unloaded.code, unloaded.message);
        assert_eq!(unloaded.result["unloaded"], true);

        let gone = stage.call(
            "command",
            serde_json::json!({ "id": "ext.licznik-live.policz" }),
        );
        assert_eq!(gone.code, control_error::NOT_FOUND);

        let missing = stage.call("unload", serde_json::json!({ "id": "licznik-live" }));
        assert!(!missing.ok);
        assert_eq!(missing.code, control_error::NOT_FOUND);
        assert_eq!(missing.details["live"], serde_json::json!([]));
    }

    #[test]
    fn events_since_and_wait_wakes_on_new_event_without_self_triggering() {
        let (mut stage, _vault) = Stage::with_full_runtimes(silent());

        let initial = stage.call("events", serde_json::json!({}));
        assert!(initial.ok, "{} {}", initial.code, initial.message);
        let since = initial.result["next"].as_u64().unwrap();

        // Calling `events` with `since == next` and a short `wait` must NOT self-trigger on its own poll.
        let empty = stage.call("events", serde_json::json!({ "since": since, "wait": 40 }));
        assert!(empty.ok);
        assert_eq!(empty.result["events"].as_array().unwrap().len(), 0);
        assert_eq!(empty.result["next"].as_u64().unwrap(), since);

        // Long-poll wakes up as soon as another client triggers a change.
        let (waited, set_ans) = stage.serve(move |socket| {
            let sock_wait = socket.clone();
            let waiter = std::thread::spawn(move || {
                ask(
                    &sock_wait,
                    "events",
                    &serde_json::json!({ "since": since, "wait": 5000 }),
                    Duration::from_secs(5),
                )
            });
            std::thread::sleep(Duration::from_millis(50));
            let setter = ask(
                &socket,
                "set",
                &serde_json::json!({ "key": "density", "value": "compact" }),
                Duration::from_secs(5),
            );
            (waiter.join().unwrap(), setter)
        });
        assert!(set_ans.ok, "{} {}", set_ans.code, set_ans.message);
        assert!(waited.ok, "{} {}", waited.code, waited.message);
        let new_events = waited.result["events"].as_array().unwrap();
        assert!(!new_events.is_empty());
        assert!(
            new_events
                .iter()
                .all(|ev| ev["id"].as_u64().unwrap_or(0) > since)
        );
    }

    #[test]
    fn revert_filters_by_who_undoes_lifo_and_reports_timeout_when_window_is_silent() {
        let (mut stage, _vault) = Stage::with_full_runtimes(Box::new(|request| {
            Some(Ok(serde_json::json!({
                "handle": request.params["handle"],
                "name": request.params["name"],
                "before": "1",
                "after": request.params["value"],
            })))
        }));

        assert!(
            stage
                .call_as(
                    "agent-a",
                    "set",
                    serde_json::json!({ "key": "density", "value": "compact" })
                )
                .ok
        );
        assert!(
            stage
                .call_as(
                    "agent-b",
                    "set",
                    serde_json::json!({ "key": "vimMode", "value": true })
                )
                .ok
        );
        assert!(
            stage
                .call_as(
                    "agent-a",
                    "setProperty",
                    serde_json::json!({ "handle": "h9", "name": "opacity", "value": "0.3" })
                )
                .ok
        );

        let changes = stage.call("changes", serde_json::json!({}));
        assert!(changes.ok);
        assert_eq!(changes.result["changes"].as_array().unwrap().len(), 3);
        assert!(changes.result["revision"].as_u64().unwrap() >= 3);

        // Revert only `agent-a`: restores density + writes back opacity, leaves `agent-b` untouched.
        let rev_a = stage.call("revert", serde_json::json!({ "who": "agent-a" }));
        assert!(rev_a.ok, "{} {}", rev_a.code, rev_a.message);
        assert_eq!(rev_a.result["undone"], 2);
        assert_eq!(rev_a.result["changes"].as_array().unwrap().len(), 1);
        assert_eq!(rev_a.result["changes"][0]["who"], "agent-b");

        let snap = {
            let state = stage.handle.state::<Mutex<AppBackend>>();
            let backend = state.lock().unwrap();
            backend.settings_snapshot()
        };
        assert_eq!(
            serde_json::to_value(snap.density).unwrap(),
            serde_json::json!("comfortable")
        );
        assert!(snap.vim_mode, "agent-b's change must still be active");

        // Now revert remaining changes (agent-b).
        let rev_all = stage.call("revert", serde_json::json!({}));
        assert!(rev_all.ok);
        assert_eq!(rev_all.result["undone"], 1);
        assert_eq!(rev_all.result["changes"].as_array().unwrap().len(), 0);
        let snap_after = {
            let state = stage.handle.state::<Mutex<AppBackend>>();
            let backend = state.lock().unwrap();
            backend.settings_snapshot()
        };
        assert!(!snap_after.vim_mode);

        // If the window does not answer setProperty during revert, return TIMEOUT instead of fake ok.
        let mut silent_stage = Stage::new(silent());
        silent_stage.pump.max_wait = Some(Duration::from_millis(40));
        silent_stage.runtime.shared.record_change(
            "setProperty",
            "agent-x",
            Some("opacity".to_owned()),
            serde_json::json!({ "handle": "h1", "name": "opacity", "value": "1" }),
            serde_json::json!({ "handle": "h1", "name": "opacity", "value": "0.2" }),
        );
        let timed_out = silent_stage.call("revert", serde_json::json!({}));
        assert!(!timed_out.ok);
        assert_eq!(timed_out.code, control_error::TIMEOUT);
    }

    #[test]
    fn chat_schedules_crud_and_run_use_real_automation_runtime() {
        let (mut stage, _vault) = Stage::with_full_runtimes(silent());

        let initial = stage.call("chatSchedules", serde_json::json!({}));
        assert!(initial.ok, "{} {}", initial.code, initial.message);
        assert_eq!(initial.result["available"], true);
        assert_eq!(initial.result["schedules"].as_array().unwrap().len(), 0);

        // Add with Polish natural-language cadence.
        let added = stage.call(
            "chatScheduleAdd",
            serde_json::json!({
                "title": "Poranny przegląd żółć",
                "prompt": "Podsumuj moje zadania ąćęłńóśźż",
                "when": "codziennie o 7:30",
                "destination": "continue"
            }),
        );
        assert!(added.ok, "{} {}", added.code, added.message);
        let sched_id = added.result["id"].as_str().unwrap().to_owned();
        assert_eq!(added.result["title"], "Poranny przegląd żółć");
        assert_eq!(added.result["destination"], "continue");
        assert_eq!(added.result["enabled"], true);
        assert!(added.result["next"].as_str().is_some_and(|s| !s.is_empty()));

        // Reject intervals under 15 min and unparseable rules with `bad_params`.
        let too_often = stage.call(
            "chatScheduleAdd",
            serde_json::json!({ "prompt": "Ping", "when": "co 5 minut" }),
        );
        assert!(!too_often.ok);
        assert_eq!(too_often.code, control_error::BAD_PARAMS);

        let bad_when = stage.call(
            "chatScheduleAdd",
            serde_json::json!({ "prompt": "Ping", "when": "całkowita bzdura" }),
        );
        assert!(!bad_when.ok);
        assert_eq!(bad_when.code, control_error::BAD_PARAMS);

        // Update via `chatScheduleSet`.
        let updated = stage.call(
            "chatScheduleSet",
            serde_json::json!({
                "id": sched_id,
                "enabled": false,
                "when": "every 2 hours"
            }),
        );
        assert!(updated.ok, "{} {}", updated.code, updated.message);
        assert_eq!(updated.result["enabled"], false);

        // Missing schedule returns `not_found`.
        let missing_set = stage.call(
            "chatScheduleSet",
            serde_json::json!({ "id": "nonexistent", "enabled": true }),
        );
        assert!(!missing_set.ok);
        assert_eq!(missing_set.code, control_error::NOT_FOUND);

        // `chatScheduleRun` with no AI provider returns explicit `failed` (never fakes ok).
        let run_err = stage.call("chatScheduleRun", serde_json::json!({ "id": sched_id }));
        assert!(!run_err.ok);
        assert_eq!(run_err.code, control_error::FAILED);

        // Remove via `chatScheduleRemove`.
        let removed = stage.call("chatScheduleRemove", serde_json::json!({ "id": sched_id }));
        assert!(removed.ok, "{} {}", removed.code, removed.message);
        assert_eq!(removed.result["removed"], true);

        let missing_rm = stage.call("chatScheduleRemove", serde_json::json!({ "id": sched_id }));
        assert!(!missing_rm.ok);
        assert_eq!(missing_rm.code, control_error::NOT_FOUND);
    }

    #[test]
    fn chat_notify_emits_toast_records_notification_and_enforces_settings_and_rate_limit() {
        use tauri::Listener;

        let (mut stage, vault_dir) = Stage::with_full_runtimes(silent());
        std::fs::write(vault_dir.path().join("Żółta strona.md"), "# Żółta strona\n").unwrap();
        {
            let state = stage.handle.state::<Mutex<AppBackend>>();
            let mut backend = state.lock().unwrap();
            backend.on_external_change(&vault_dir.path().to_string_lossy(), Origin::Other);
        }

        let toasts = Arc::new(Mutex::new(Vec::<String>::new()));
        let toasts_capture = Arc::clone(&toasts);
        stage._app.listen_any(SHELL_EVENT, move |ev| {
            if let Ok(parsed) = serde_json::from_str::<serde_json::Value>(ev.payload())
                && parsed.get("type").and_then(serde_json::Value::as_str) == Some("toast")
                && let Some(msg) = parsed.get("message").and_then(serde_json::Value::as_str)
            {
                toasts_capture.lock().unwrap().push(msg.to_owned());
            }
        });

        let sent = stage.call(
            "chatNotify",
            serde_json::json!({
                "title": "Agent",
                "text": "Gotowe zażółć gęślą jaźń",
                "page": "Żółta strona",
                "path": "Czaty/demo.md"
            }),
        );
        assert!(sent.ok, "{} {}", sent.code, sent.message);
        assert_eq!(sent.result["sent"], true);
        assert_eq!(sent.result["opens"], "Żółta strona.md");
        assert!(
            toasts
                .lock()
                .unwrap()
                .iter()
                .any(|m| m.contains("Gotowe zażółć gęślą jaźń"))
        );

        // Missing page returns `not_found`.
        let missing_page = stage.call(
            "chatNotify",
            serde_json::json!({
                "text": "Test",
                "page": "NieIstniejacaStrona",
                "path": "Czaty/demo.md"
            }),
        );
        assert!(!missing_page.ok);
        assert_eq!(missing_page.code, control_error::NOT_FOUND);

        // Disabling `extensionNotifications` refuses with `reason: "off"`.
        assert!(
            stage
                .call(
                    "set",
                    serde_json::json!({ "key": "extensionNotifications", "value": false })
                )
                .ok
        );
        let off = stage.call(
            "chatNotify",
            serde_json::json!({ "text": "Cicho", "path": "Czaty/demo.md" }),
        );
        assert!(!off.ok);
        assert_eq!(off.code, control_error::REFUSED);
        assert_eq!(off.details["reason"], "off");

        // Re-enable and hit the 10/hour rate limit on the 11th call for the same conversation.
        assert!(
            stage
                .call(
                    "set",
                    serde_json::json!({ "key": "extensionNotifications", "value": true })
                )
                .ok
        );
        for i in 2..=10 {
            let ok = stage.call(
                "chatNotify",
                serde_json::json!({ "text": format!("Ping {i}"), "path": "Czaty/demo.md" }),
            );
            assert!(ok.ok, "call #{i} failed: {} {}", ok.code, ok.message);
        }
        let limited = stage.call(
            "chatNotify",
            serde_json::json!({ "text": "Ping 11", "path": "Czaty/demo.md" }),
        );
        assert!(!limited.ok);
        assert_eq!(limited.code, control_error::REFUSED);
        assert_eq!(limited.details["reason"], "limit");
        assert!(limited.details["retryAfterMs"].as_u64().unwrap_or(0) > 0);
    }

    #[test]
    fn chat_hook_executes_real_webhook_pipeline_and_enforces_token_and_rate_limit() {
        let (mut stage, vault_dir) = Stage::with_full_runtimes(silent());

        // Over the regular control socket without a Hook grant, `chatHook` is refused as unauthorized.
        let unauth = stage.call(
            "chatHook",
            serde_json::json!({ "token": "abc", "text": "hi" }),
        );
        assert!(!unauth.ok);
        assert_eq!(unauth.code, control_error::UNAUTHORIZED);

        // Register a real webhook rule in `AutomationRuntime` and obtain its secret token.
        let token = {
            let auto = stage.handle.state::<AutomationRuntime>();
            let state_arc = auto.state_arc();
            let mut guard = state_arc.lock().unwrap();
            let saved = guard
                .save_webhook(crate::automation::WebhookRuleInput {
                    id: None,
                    name: "Hook Żółć".to_owned(),
                    enabled: true,
                    prompt: "Zapisz wiadomość".to_owned(),
                    target_mode: AutomationTargetMode::Page,
                    target_page_title: "Webhooki Żółć".to_owned(),
                    min_interval_seconds: 60,
                    rotate_token: false,
                })
                .unwrap();
            saved.created_token.expect("fresh webhook token")
        };

        // Unknown token returns `{ status: "unknown" }`.
        let Dispatched::Ready(Ok(unknown)) = dispatch_control_method(
            &stage.handle,
            &stage.runtime.shared,
            "chatHook",
            "hooks",
            &serde_json::json!({ "token": "wrong-token", "text": "x" }),
        ) else {
            panic!("expected Ready(Ok) for unknown token");
        };
        assert_eq!(unknown["status"], "unknown");

        // Valid token writes the payload to the vault note and returns `status: "started"`.
        let Dispatched::Ready(Ok(started)) = dispatch_control_method(
            &stage.handle,
            &stage.runtime.shared,
            "chatHook",
            "hooks",
            &serde_json::json!({
                "token": token,
                "text": "Zażółć gęślą jaźń z webhooka",
                "kind": "text"
            }),
        ) else {
            panic!("expected Ready(Ok) for valid hook trigger");
        };
        assert_eq!(started["status"], "started");
        let output_path = started["outputPagePath"].as_str().unwrap();
        let written = std::fs::read_to_string(vault_dir.path().join(output_path)).unwrap();
        assert!(
            written.contains("Zażółć gęślą jaźń z webhooka"),
            "{written}"
        );

        // Immediate repeat trigger hits rate limit and returns `status: "busy"`.
        let Dispatched::Ready(Ok(busy)) = dispatch_control_method(
            &stage.handle,
            &stage.runtime.shared,
            "chatHook",
            "hooks",
            &serde_json::json!({ "token": token, "text": "again", "kind": "text" }),
        ) else {
            panic!("expected Ready(Ok) busy response");
        };
        assert_eq!(busy["status"], "busy");
        assert!(busy["retryAfterMs"].as_u64().unwrap_or(0) > 0);
    }

    #[test]
    fn chat_request_secret_validates_params_and_refuses_explicitly_without_faking_ok() {
        let (mut stage, _vault) = Stage::with_full_runtimes(silent());

        let bad_url = stage.call(
            "chatRequestSecret",
            serde_json::json!({
                "label": "API Token",
                "url": "javascript:alert(1)"
            }),
        );
        assert!(!bad_url.ok);
        assert_eq!(bad_url.code, control_error::BAD_PARAMS);
        assert_eq!(bad_url.details["param"], "url");

        let bad_delivery = stage.call(
            "chatRequestSecret",
            serde_json::json!({
                "label": "API Token",
                "delivery": "clipboard"
            }),
        );
        assert!(!bad_delivery.ok);
        assert_eq!(bad_delivery.code, control_error::BAD_PARAMS);

        let refused = stage.call(
            "chatRequestSecret",
            serde_json::json!({
                "label": "Klucz API żółć",
                "url": "https://example.com/tokens",
                "delivery": "file"
            }),
        );
        assert!(!refused.ok);
        assert_eq!(refused.code, control_error::REFUSED);
        assert_eq!(refused.details["reason"], "unavailable");
    }

    #[test]
    fn commands_list_and_command_run_expose_all_ui_only_palette_actions_and_aliases() {
        let mut stage = Stage::new(silent());
        let vault_dir = tempfile::tempdir().unwrap();
        let vault_str = vault_dir.path().to_string_lossy().into_owned();
        {
            let state = stage.handle.state::<Mutex<AppBackend>>();
            let mut backend = state.lock().unwrap();
            backend
                .dispatch("vault.open", serde_json::json!({ "path": vault_str }))
                .expect("open temp vault");
        }

        // Capture every emitted `IPC_ACTION_EVENT` payload.
        let emitted = Arc::new(Mutex::new(Vec::<serde_json::Value>::new()));
        let emitted_clone = Arc::clone(&emitted);
        tauri::Listener::listen_any(&stage._app, IPC_ACTION_EVENT, move |ev| {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(ev.payload()) {
                emitted_clone.lock().unwrap().push(v);
            }
        });

        let listed = stage.call("commands", serde_json::json!({}));
        assert!(listed.ok, "{} {}", listed.code, listed.message);
        let cmds = listed.result["commands"]
            .as_array()
            .expect("commands array");
        let ids: std::collections::HashSet<&str> =
            cmds.iter().filter_map(|c| c["id"].as_str()).collect();
        // Zero duplicates across backend + UI-only + desktop image commands.
        assert_eq!(ids.len(), cmds.len(), "duplicate command IDs in commands");

        for expected in [
            "open-weekly",
            "open-monthly",
            "open-backups",
            "open-trash",
            "open-drawing",
            "toggle-split",
            "toggle-inspector",
            "toggle-chat-pane",
            "logs-open",
            "page-history",
            "page-qr",
            "show-shortcuts",
            "shortcuts-sheet",
            "resolve-conflicts",
            "global-replace",
            "lock-vault",
            "open-notifications",
            "new-folder",
            "sync-now",
            "vault-copy-image",
            "vault-reveal-image",
        ] {
            assert!(
                ids.contains(expected),
                "app commands must list `{expected}`"
            );
        }

        // Every single UI-only command from `ipcUiCommands.json` must succeed (not `not_found`)
        // and emit an `IPC_ACTION_EVENT` to the WebView.
        for entry in ui_only_commands() {
            let res = stage.call("command", serde_json::json!({ "id": entry.id }));
            assert!(
                res.ok,
                "UI-only command `{}` failed: {} {}",
                entry.id, res.code, res.message
            );
            assert_eq!(res.result["commandId"], entry.id);
            assert_eq!(res.result["uiOnly"], true);
        }

        // Palette aliases resolve to canonical IDs and forward Polish `arg` in `params.arg`.
        let alias_res = stage.call("command", serde_json::json!({ "id": "lifecycle-weekly" }));
        assert!(alias_res.ok, "{} {}", alias_res.code, alias_res.message);
        assert_eq!(alias_res.result["commandId"], "open-weekly");

        let sync_res = stage.call("command", serde_json::json!({ "id": "sync-now" }));
        assert!(sync_res.ok, "{} {}", sync_res.code, sync_res.message);
        assert_eq!(sync_res.result["commandId"], "sync-now");

        // `new-folder` with Polish `arg` creates the folder directly in the vault.
        let folder_res = stage.call(
            "command",
            serde_json::json!({ "id": "new-folder", "arg": "Projekty żółwia" }),
        );
        assert!(folder_res.ok, "{} {}", folder_res.code, folder_res.message);
        assert!(vault_dir.path().join("Projekty żółwia").is_dir());

        // `new-folder` without `arg` forwards the modal trigger to WebView.
        let before_len = emitted.lock().unwrap().len();
        let modal_res = stage.call("command", serde_json::json!({ "id": "new-folder" }));
        assert!(modal_res.ok, "{} {}", modal_res.code, modal_res.message);
        let events = emitted.lock().unwrap();
        assert!(
            events.len() > before_len,
            "new-folder without arg should emit IPC_ACTION_EVENT"
        );
        assert_eq!(events.last().unwrap()["id"], "new-folder");
        assert!(
            events
                .iter()
                .any(|e| e["action"] == "command" && e["id"] == "open-weekly"),
            "expected open-weekly event in {events:?}"
        );
        assert!(
            events
                .iter()
                .any(|e| e["action"] == "command" && e["id"] == "sync-now"),
            "expected sync-now event in {events:?}"
        );
    }

    /// It is another notebook, which only the window may open: it saves what is typed first.
    #[test]
    fn the_documentation_is_opened_by_the_window() {
        let mut stage = Stage::new(Box::new(|_| {
            Some(Ok(serde_json::json!({
                "route": { "view": "page", "path": "Spis treści.md" },
            })))
        }));
        let vault_dir = tempfile::tempdir().unwrap();
        let vault = vault_dir.path().to_string_lossy().into_owned();
        let handle = stage.handle.clone();
        let backend = |method: &str, params: serde_json::Value| {
            let state = handle.state::<Mutex<AppBackend>>();
            let mut backend = state.lock().unwrap();
            backend.dispatch(method, params).expect(method)
        };
        backend("vault.open", serde_json::json!({ "path": vault }));
        let before = backend("vault.status", serde_json::json!({}));

        let ids = ["open-docs", "docs.open", "help.docs", "toggle-docs"];
        for id in ids {
            let answer = stage.call("command", serde_json::json!({ "id": id }));
            assert!(answer.ok, "{id}: {} {}", answer.code, answer.message);
            assert_eq!(
                answer.result,
                serde_json::json!({
                    "ok": true,
                    "id": id,
                    "commandId": "open-docs",
                    "route": { "view": "page", "path": "Spis treści.md" },
                    "message": null,
                    "navigate": null,
                })
            );
        }
        let asked = ("toggleDocs".to_owned(), serde_json::json!({}));
        assert_eq!(stage.asked(), vec![asked; ids.len()]);
        let after = backend("vault.status", serde_json::json!({}));
        assert_eq!(after, before, "the shell itself left the notebook");
    }

    #[test]
    fn a_documentation_the_window_did_not_open_is_a_failure() {
        let mut stage = Stage::new(Box::new(|_| {
            Some(Err(MethodFailure::new(
                control_error::FAILED,
                "The notebook that is open was not left",
            )))
        }));
        let answer = stage.call("command", serde_json::json!({ "id": "open-docs" }));
        assert!(!answer.ok);
        assert_eq!(answer.code, control_error::FAILED);
        assert_eq!(answer.message, "The notebook that is open was not left");
    }

    #[test]
    fn command_vault_image_actions_enforce_vault_jail_and_polish_paths() {
        let mut stage = Stage::new(silent());
        let outer = tempfile::tempdir().unwrap();
        let vault_dir = outer.path().join("vault");
        let attachments_dir = vault_dir.join("Załączniki");
        std::fs::create_dir_all(&attachments_dir).unwrap();
        std::fs::create_dir_all(vault_dir.join(".brulion")).unwrap();

        let outside_secret = outer.path().join("secret.png");
        std::fs::write(&outside_secret, b"outside").unwrap();
        std::fs::write(vault_dir.join(".brulion/cache.png"), b"hidden").unwrap();
        std::fs::write(vault_dir.join("Notatka.md"), b"# Notatka").unwrap();
        // A valid vault-relative `.jxl` passes the entire vault jail and reaches the real
        // native copy routine (which returns `needs_fallback_png` cleanly without requiring an
        // X11 display or GTK initialization on headless CI).
        let jxl_rel = "Załączniki/szkic żółwia.jxl";
        std::fs::write(vault_dir.join(jxl_rel), b"not-a-pixbuf").unwrap();

        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&outside_secret, attachments_dir.join("symlink_escape.png"))
                .unwrap();
        }

        let vault_str = vault_dir.to_string_lossy().into_owned();
        {
            let state = stage.handle.state::<Mutex<AppBackend>>();
            let mut backend = state.lock().unwrap();
            backend
                .dispatch("vault.open", serde_json::json!({ "path": vault_str }))
                .expect("open temp vault");
        }

        // Missing `arg` is rejected cleanly.
        for cmd in ["vault-copy-image", "vault-reveal-image"] {
            let missing = stage.call("command", serde_json::json!({ "id": cmd }));
            assert!(!missing.ok);
            assert_eq!(missing.code, control_error::BAD_PARAMS);
            assert_eq!(missing.details["param"], "arg");
        }

        // Vault-jail attacks MUST be refused with `bad_params` (never `ok`).
        for bad_path in [
            "../secret.png",
            "/etc/passwd",
            ".brulion/cache.png",
            "Notatka.md",
            "Załączniki/symlink_escape.png",
        ] {
            let copy_bad = stage.call(
                "command",
                serde_json::json!({ "id": "vault-copy-image", "arg": bad_path }),
            );
            assert!(!copy_bad.ok, "copy should reject `{bad_path}`");
            assert_eq!(
                copy_bad.code,
                control_error::BAD_PARAMS,
                "{bad_path}: {copy_bad:?}"
            );

            let reveal_bad = stage.call(
                "command",
                serde_json::json!({ "id": "vault-reveal-image", "arg": bad_path }),
            );
            assert!(!reveal_bad.ok, "reveal should reject `{bad_path}`");
            assert_eq!(
                reveal_bad.code,
                control_error::BAD_PARAMS,
                "{bad_path}: {reveal_bad:?}"
            );
        }

        // Inline prefix form (`vault-copy-image:<relPath>`) also enforces the same vault jail.
        let prefix_bad = stage.call(
            "command",
            serde_json::json!({ "id": "vault-copy-image:../secret.png" }),
        );
        assert!(!prefix_bad.ok);
        assert_eq!(prefix_bad.code, control_error::BAD_PARAMS);

        // Non-existent Polish image maps ENOENT -> `not_found`.
        let enoent = stage.call(
            "command",
            serde_json::json!({
                "id": "vault-copy-image",
                "arg": "Załączniki/nie-ma-żółwia.png"
            }),
        );
        assert!(!enoent.ok);
        assert_eq!(enoent.code, control_error::NOT_FOUND, "{enoent:?}");

        // Valid Polish path inside vault passes vault jail and reaches `vault_copy_image`,
        // reporting `needs_fallback_png` honestly as `failed` (never a fake `{ ok: true }`).
        let jxl = stage.call(
            "command",
            serde_json::json!({ "id": "vault-copy-image", "arg": jxl_rel }),
        );
        assert!(!jxl.ok, "un-decodable .jxl must not fake ok=true");
        assert_eq!(jxl.code, control_error::FAILED, "{jxl:?}");
        assert_eq!(jxl.details["status"], "needs_fallback_png");
        assert_eq!(jxl.details["needsFallbackPng"], true);
        assert_eq!(jxl.details["path"], jxl_rel);
    }

    #[test]
    fn live_ipc_chat_orchestration_parent_filter_page_context_and_notes_access_option() {
        let mut stage = Stage::new(silent());
        let vault_dir = tempfile::tempdir().unwrap();
        let notes_dir = vault_dir.path().join("Notatki");
        std::fs::create_dir_all(&notes_dir).unwrap();
        std::fs::write(
            notes_dir.join("Żółw.md"),
            "# Plan żółwia\n- Sprawdzić moduł IPC\n",
        )
        .unwrap();
        let vault_str = vault_dir.path().to_string_lossy().into_owned();
        {
            let state = stage.handle.state::<Mutex<AppBackend>>();
            let mut backend = state.lock().unwrap();
            backend
                .dispatch("vault.open", serde_json::json!({ "path": vault_str }))
                .expect("open temp vault");
        }

        // 1. Start parent thread with Polish page context, notesAccess=false, envMode="local".
        let parent = stage.call(
            "chatStart",
            serde_json::json!({
                "text": "Główny wątek żółwia",
                "page": "Notatki/Żółw.md",
                "notesAccess": false,
                "envMode": "local"
            }),
        );
        assert!(
            parent.ok,
            "parent chatStart failed: {} {}",
            parent.code, parent.message
        );
        let parent_path = parent.result["path"]
            .as_str()
            .expect("parent path")
            .to_owned();
        let parent_tid = parent.result["thread"]["id"]
            .as_str()
            .expect("parent thread id")
            .to_owned();
        assert_eq!(parent.result["page"], "Notatki/Żółw.md");
        assert_eq!(parent.result["notesAccess"], false);
        assert_eq!(parent.result["envMode"], "local");

        // 2. Toggle `notesAccess` on the saved thread via `chatOption` using `AI/thread--*.md`.
        let toggled = stage.call(
            "chatOption",
            serde_json::json!({
                "path": parent_path,
                "option": "notesAccess",
                "value": "true"
            }),
        );
        assert!(
            toggled.ok,
            "chatOption notesAccess failed: {} {}",
            toggled.code, toggled.message
        );
        assert_eq!(toggled.result["notesAccess"], true);
        assert_eq!(toggled.result["threadId"], parent_tid);

        // Invalid boolean for `notesAccess` fails with `bad_option`.
        let bad_bool = stage.call(
            "chatOption",
            serde_json::json!({
                "path": parent_path,
                "option": "notesAccess",
                "value": "może"
            }),
        );
        assert!(!bad_bool.ok);
        assert_eq!(bad_bool.code, "bad_option");

        // 3. Start a sub-conversation with `parent` and `wake: true`.
        let child = stage.call(
            "chatStart",
            serde_json::json!({
                "text": "Podwątek z polskimi znakami ąćęłńóśźż",
                "parent": parent_path,
                "wake": true
            }),
        );
        assert!(
            child.ok,
            "child chatStart failed: {} {}",
            child.code, child.message
        );
        assert_eq!(child.result["parentThreadId"], parent_tid);
        assert_eq!(child.result["parent"], parent_path);
        let child_path = child.result["path"]
            .as_str()
            .expect("child path")
            .to_owned();

        // 4. `chats` with `parent` returns ONLY the sub-conversation and annotates `parent`.
        let filtered = stage.call("chats", serde_json::json!({ "parent": parent_path }));
        assert!(filtered.ok, "{} {}", filtered.code, filtered.message);
        let convs = filtered.result["conversations"]
            .as_array()
            .expect("conversations");
        assert_eq!(
            convs.len(),
            1,
            "expected only 1 child conversation: {convs:?}"
        );
        assert_eq!(convs[0]["path"], child_path);
        assert_eq!(convs[0]["parent"], parent_path);
        assert_eq!(convs[0]["parentThreadId"], parent_tid);
        assert_eq!(filtered.result["total"], 1);

        // 5. `wake: true` woke the parent conversation with the child's completion summary.
        let parent_read = stage.call("chatRead", serde_json::json!({ "path": parent_path }));
        assert!(
            parent_read.ok,
            "{} {}",
            parent_read.code, parent_read.message
        );
        let parent_text = parent_read.result["text"].as_str().unwrap_or("");
        assert!(
            parent_text.contains(&child_path),
            "expected parent conversation to receive wake summary naming `{child_path}`, got:\n{parent_text}"
        );
    }

    #[test]
    fn brulion_app_eval_reads_live_state_commands_settings_and_applies_actions() {
        let (mut stage, vault_dir) = Stage::with_full_runtimes(Box::new(|request| {
            if request.method == UI_STATE_METHOD {
                return Some(Ok(serde_json::json!({
                    "currentRoute": { "view": "page", "path": "Żółw.md" },
                    "window": { "width": 1280, "height": 800, "visible": true, "active": true },
                    "touchUi": false,
                })));
            }
            None
        }));
        // Seed a Polish page and report live UI state as the main window does.
        std::fs::write(vault_dir.path().join("Żółw.md"), "# Żółw\nLinia druga\n")
            .expect("write Polish page");
        {
            let backend = stage.handle.state::<Mutex<AppBackend>>();
            let mut b = backend.lock().unwrap();
            b.on_extension_writes(&vault_dir.path().to_string_lossy(), &["Żółw.md".to_owned()]);
            let _ = b.drain_events();
        }
        stage.runtime.report_ui_state(UiLiveState {
            destination: "page".to_owned(),
            page_id: "Żółw.md".to_owned(),
            page_title: "Żółw".to_owned(),
            focused: true,
            ..UiLiveState::default()
        });

        let emitted_actions = Arc::new(Mutex::new(Vec::<serde_json::Value>::new()));
        let emitted_shell = Arc::new(Mutex::new(Vec::<serde_json::Value>::new()));
        {
            let sink = Arc::clone(&emitted_actions);
            tauri::Listener::listen_any(&stage._app, IPC_ACTION_EVENT, move |ev| {
                if let Ok(v) = serde_json::from_str::<serde_json::Value>(ev.payload()) {
                    sink.lock().unwrap().push(v);
                }
            });
        }
        {
            let sink = Arc::clone(&emitted_shell);
            tauri::Listener::listen_any(&stage._app, SHELL_EVENT, move |ev| {
                if let Ok(v) = serde_json::from_str::<serde_json::Value>(ev.payload()) {
                    sink.lock().unwrap().push(v);
                }
            });
        }

        // 1. `brulion.app.state()` must reflect live view, page, dark flag, and language — not constants.
        let st = stage.call(
            "eval",
            serde_json::json!({ "code": "return brulion.app.state()" }),
        );
        assert!(
            st.ok && st.result["ok"] == true,
            "state eval failed: {st:?}"
        );
        let state_val = &st.result["value"];
        assert_eq!(
            state_val["view"], "page",
            "expected live view, got: {state_val}"
        );
        assert_eq!(
            state_val["path"], "Żółw.md",
            "expected live path, got: {state_val}"
        );
        assert_eq!(
            state_val["page"], "Żółw",
            "expected live page, got: {state_val}"
        );
        assert_eq!(
            state_val["dark"], true,
            "expected live dark=true, got: {state_val}"
        );

        // 2. `brulion.app.commands()` must return live palette commands (non-empty).
        let cmds = stage.call(
            "eval",
            serde_json::json!({ "code": "return brulion.app.commands()" }),
        );
        assert!(
            cmds.ok && cmds.result["ok"] == true,
            "commands eval failed: {cmds:?}"
        );
        let cmd_arr = cmds.result["value"].as_array().expect("commands array");
        assert!(
            !cmd_arr.is_empty() && cmd_arr.iter().any(|c| c["id"] == "go-tasks"),
            "expected live palette commands including go-tasks, got: {cmd_arr:?}"
        );

        // 3. `brulion.app.settings()` must include device (`theme`) AND notebook (`weekStartsOn`)
        //    settings, while excluding App Lock / encryption / remote control / secrets.
        let settings = stage.call(
            "eval",
            serde_json::json!({ "code": "return brulion.app.settings()" }),
        );
        assert!(
            settings.ok && settings.result["ok"] == true,
            "settings eval failed: {settings:?}"
        );
        let list = settings.result["value"].as_array().expect("settings array");
        assert!(
            list.iter()
                .any(|s| s["key"] == "theme" && s["scope"] == "device"),
            "expected device setting `theme`, got: {list:?}"
        );
        assert!(
            list.iter()
                .any(|s| s["key"] == "weekStartsOn" && s["scope"] == "notebook"),
            "expected notebook setting `weekStartsOn`, got: {list:?}"
        );
        for forbidden in [
            "biometricUnlock",
            "screenSecurity",
            "backgroundLockMinutes",
            "encryptionKeyTimeoutMinutes",
            "webPicturesShown",
            "autoLoadXEmbeds",
            "autoLoadYouTubeEmbeds",
            "followsOutsideLinks",
        ] {
            assert!(
                !list.iter().any(|s| s["key"] == forbidden),
                "sensitive setting `{forbidden}` must not appear in brulion.app.settings()"
            );
        }

        // 4. `get("theme")` and `set("theme", "light")` must read & apply to real AppBackend.
        let before_theme = stage.call(
            "eval",
            serde_json::json!({ "code": "return brulion.app.get(\"theme\")" }),
        );
        assert!(
            before_theme.ok && before_theme.result["ok"] == true,
            "get(theme) failed: {before_theme:?}"
        );

        let set_theme = stage.call(
            "eval",
            serde_json::json!({
                "code": "brulion.app.set(\"theme\", \"light\")\nreturn brulion.app.get(\"theme\") .. \"|\" .. tostring(brulion.app.state().dark)"
            }),
        );
        assert!(
            set_theme.ok && set_theme.result["ok"] == true,
            "set(theme) failed: {set_theme:?}"
        );
        assert_eq!(set_theme.result["value"], "light|false");
        let app_settings = stage.call("settings", serde_json::json!({}));
        assert!(app_settings.ok);
        let mode_row = app_settings.result["settings"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["key"] == "themeMode")
            .expect("themeMode row");
        assert_eq!(mode_row["value"], "light");

        // 5. `navigate("calendar")`, `open("Żółw", { line = 2 })`, `run("go.tasks")`, `back()`,
        //    and `toast(...)` must all take effect after the call returns.
        let nav = stage.call(
            "eval",
            serde_json::json!({ "code": "brulion.app.navigate(\"calendar\")" }),
        );
        assert!(
            nav.ok && nav.result["ok"] == true,
            "navigate failed: {nav:?}"
        );

        let opened = stage.call(
            "eval",
            serde_json::json!({ "code": "brulion.app.open(\"Żółw\", { line = 2 })" }),
        );
        assert!(
            opened.ok && opened.result["ok"] == true,
            "open failed: {opened:?}"
        );

        let ran = stage.call(
            "eval",
            serde_json::json!({ "code": "brulion.app.run(\"go.tasks\")" }),
        );
        assert!(ran.ok && ran.result["ok"] == true, "run failed: {ran:?}");

        let went_back = stage.call("eval", serde_json::json!({ "code": "brulion.app.back()" }));
        assert!(
            went_back.ok && went_back.result["ok"] == true,
            "back failed: {went_back:?}"
        );

        let toasted = stage.call(
            "eval",
            serde_json::json!({ "code": "brulion.app.toast(\"Gotowe żółw\", { tone = \"success\" })" }),
        );
        assert!(
            toasted.ok && toasted.result["ok"] == true,
            "toast failed: {toasted:?}"
        );

        let actions = emitted_actions.lock().unwrap().clone();
        assert!(
            actions
                .iter()
                .any(|a| a["action"] == "navigate" && a["destination"] == "calendar"),
            "expected navigate calendar action, got: {actions:?}"
        );
        assert!(
            actions
                .iter()
                .any(|a| a["action"] == "open" && a["path"] == "Żółw.md"),
            "expected open Żółw.md action, got: {actions:?}"
        );
        assert!(
            actions
                .iter()
                .any(|a| a["action"] == "command" && a["id"] == "nav-back"),
            "expected nav-back action, got: {actions:?}"
        );

        let shell_events = emitted_shell.lock().unwrap().clone();
        assert!(
            shell_events
                .iter()
                .any(|e| e["type"] == "navigate" && e["target"]["destination"] == "tasks"),
            "expected ShellEvent::Navigate to tasks from run(\"go.tasks\"), got: {shell_events:?}"
        );
        assert!(
            shell_events.iter().any(|e| e["type"] == "toast"
                && e["message"] == "Gotowe żółw"
                && e["tone"] == "success"),
            "expected ShellEvent::Toast with tone success, got: {shell_events:?}"
        );

        // 6. Unknown command in `run` must error with a nearest-command suggestion.
        let bad_run = stage.call(
            "eval",
            serde_json::json!({ "code": "brulion.app.run(\"go.task\")" }),
        );
        assert!(
            bad_run.ok && bad_run.result["ok"] == false,
            "unknown command must fail: {bad_run:?}"
        );
        assert!(
            bad_run.result["error"]
                .as_str()
                .unwrap_or("")
                .contains("go-tasks")
                || bad_run.result["error"]
                    .as_str()
                    .unwrap_or("")
                    .contains("go.tasks"),
            "expected nearest command suggestion, got: {bad_run:?}"
        );
    }
}

/// The agent sharing's loopback grants (Windows' transport, tested on every platform).
#[cfg(test)]
mod loopback_share_tests {
    use std::io::{BufRead, BufReader, Write};
    use std::net::{SocketAddr, TcpStream};

    use super::*;

    /// A JSON-lines client of the loopback port.
    struct Client {
        reader: BufReader<TcpStream>,
        next_id: i64,
    }

    impl Client {
        fn connect(address: &str) -> Client {
            let addr: SocketAddr = address
                .strip_prefix(LOOPBACK_SHARE_SCHEME)
                .expect("a loopback share address")
                .parse()
                .expect("an IP address and a port");
            assert!(addr.ip().is_loopback(), "{addr}");
            let stream = TcpStream::connect(addr).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_millis(20)))
                .unwrap();
            Client {
                reader: BufReader::new(stream),
                next_id: 1,
            }
        }

        fn send(&mut self, method: &str, params: serde_json::Value) -> i64 {
            let id = self.next_id;
            self.next_id += 1;
            let line = serde_json::json!({ "id": id, "method": method, "params": params });
            let _ = self
                .reader
                .get_mut()
                .write_all(format!("{line}\n").as_bytes());
            id
        }

        /// The next response line while `turn` keeps the server going; `None` when the server
        /// closed the connection.
        fn receive(&mut self, mut turn: impl FnMut()) -> Option<serde_json::Value> {
            let deadline = Instant::now() + Duration::from_secs(5);
            let mut line = String::new();
            loop {
                turn();
                match self.reader.read_line(&mut line) {
                    Ok(0) => return None,
                    Ok(_) if line.ends_with('\n') => {
                        return Some(serde_json::from_str(&line).unwrap());
                    }
                    Ok(_) => {}
                    Err(e)
                        if matches!(
                            e.kind(),
                            std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                        ) => {}
                    Err(_) => return None,
                }
                assert!(Instant::now() < deadline, "no response line");
            }
        }
    }

    fn shared() -> IpcShared {
        IpcShared::new("test".to_owned(), String::new(), false)
    }

    /// A grant asked of the transport as [`IpcRuntime::issue_share_grant`] asks it.
    fn grant(
        transport: &mut LoopbackShareControl,
        shared: &IpcShared,
        scope: GrantScope,
    ) -> Result<(String, String), String> {
        let (tx, rx) = mpsc::channel();
        shared
            .grant_commands
            .lock()
            .unwrap()
            .push(GrantCommand::Add {
                client: "acp-serve".to_owned(),
                scope,
                reply: tx,
            });
        transport.process_grant_commands(shared);
        rx.recv_timeout(Duration::from_secs(1)).unwrap()
    }

    /// One turn of the transport: every request that reaches the app is answered with
    /// `answer`, its method noted in `reached`.
    fn serve_turn(
        transport: &mut LoopbackShareControl,
        reached: &mut Vec<String>,
        answer: &serde_json::Value,
    ) {
        for (request, reply) in transport.poll() {
            reached.push(request.method.clone());
            assert!(
                request.share_only,
                "{} without the share scope",
                request.method
            );
            assert!(transport.answer_ok(&reply, &serde_to_qt(answer)));
        }
        std::thread::sleep(Duration::from_millis(1));
    }

    #[test]
    fn a_share_grant_lets_in_its_holder_alone_and_only_for_the_shared_methods() {
        let shared = shared();
        let mut transport = LoopbackShareControl::new();
        assert!(
            !transport.wanted(&shared),
            "nothing to serve without a grant"
        );
        assert!(transport.listen(), "{}", transport.error());
        let (address, token) = grant(&mut transport, &shared, GrantScope::Share).unwrap();
        assert!(
            address.starts_with("tcp://127.0.0.1:"),
            "bound to the loopback address alone: {address}"
        );
        assert_eq!(address, transport.address());
        assert_eq!(token.len(), 64, "256 bits in hexadecimal");
        let answer = serde_json::json!({ "chats": [{ "name": "Zażółć gęślą jaźń" }] });
        let mut reached = Vec::new();

        // No token: refused, and the app never hears of it.
        let mut client = Client::connect(&address);
        let id = client.send("chats", serde_json::json!({}));
        let refused = client
            .receive(|| serve_turn(&mut transport, &mut reached, &answer))
            .unwrap();
        assert_eq!(refused["id"], id);
        assert_eq!(refused["ok"], false);
        assert_eq!(refused["error"]["code"], "unauthorized");

        // A wrong token is no grant either, nor one a single character off.
        let mut off_by_one = token.clone();
        let last = if off_by_one.ends_with('0') { "1" } else { "0" };
        off_by_one.replace_range(63.., last);
        for wrong in ["0".repeat(64), off_by_one, String::new()] {
            client.send("hello", serde_json::json!({ "token": wrong }));
            let answered = client
                .receive(|| serve_turn(&mut transport, &mut reached, &answer))
                .unwrap();
            assert_eq!(answered["error"]["code"], "unauthorized", "{answered}");
            client.send("chats", serde_json::json!({}));
            let answered = client
                .receive(|| serve_turn(&mut transport, &mut reached, &answer))
                .unwrap();
            assert_eq!(answered["error"]["code"], "unauthorized", "{answered}");
        }
        assert!(reached.is_empty(), "nothing reached the app: {reached:?}");

        // The grant's token: `hello` and the shared methods reach the app.
        client.send("hello", serde_json::json!({ "token": token }));
        let hello = client
            .receive(|| serve_turn(&mut transport, &mut reached, &answer))
            .unwrap();
        assert_eq!(hello["ok"], true, "{hello}");
        let id = client.send("chats", serde_json::json!({}));
        let chats = client
            .receive(|| serve_turn(&mut transport, &mut reached, &answer))
            .unwrap();
        assert_eq!(chats["id"], id);
        assert_eq!(chats["result"]["chats"][0]["name"], "Zażółć gęślą jaźń");
        assert_eq!(reached, ["hello", "chats"]);

        // Out of the grant's scope: the remote control's other methods are refused.
        for (method, params) in [
            ("state", serde_json::json!({})),
            ("quit", serde_json::json!({})),
            ("commands", serde_json::json!({})),
            ("settings", serde_json::json!({})),
            ("changes", serde_json::json!({})),
            ("eval", serde_json::json!({ "code": "return 1" })),
            ("chatSchedules", serde_json::json!({})),
        ] {
            client.send(method, params);
            let answered = client
                .receive(|| serve_turn(&mut transport, &mut reached, &answer))
                .unwrap();
            assert_eq!(answered["ok"], false, "{method}: {answered}");
            assert_eq!(
                answered["error"]["code"], "unauthorized",
                "{method}: {answered}"
            );
        }
        assert_eq!(
            reached,
            ["hello", "chats"],
            "nothing out of scope reached the app"
        );

        // Another connection starts without the grant again.
        let mut other = Client::connect(&address);
        other.send("chats", serde_json::json!({}));
        let answered = other
            .receive(|| serve_turn(&mut transport, &mut reached, &answer))
            .unwrap();
        assert_eq!(answered["error"]["code"], "unauthorized");
    }

    #[test]
    fn a_revoked_grant_drops_its_connections_and_its_token_is_refused() {
        let shared = shared();
        let mut transport = LoopbackShareControl::new();
        assert!(transport.listen(), "{}", transport.error());
        let (address, first) = grant(&mut transport, &shared, GrantScope::Share).unwrap();
        let (_, second) = grant(&mut transport, &shared, GrantScope::Share).unwrap();
        assert_ne!(first, second);
        let answer = serde_json::json!({});
        let mut reached = Vec::new();

        let mut client = Client::connect(&address);
        client.send("hello", serde_json::json!({ "token": first }));
        let hello = client
            .receive(|| serve_turn(&mut transport, &mut reached, &answer))
            .unwrap();
        assert_eq!(hello["ok"], true, "{hello}");

        // Revoked (the share stopped): its connection is dropped…
        shared
            .grant_commands
            .lock()
            .unwrap()
            .push(GrantCommand::Revoke {
                token: first.clone(),
            });
        transport.process_grant_commands(&shared);
        client.send("chats", serde_json::json!({}));
        assert_eq!(
            client.receive(|| serve_turn(&mut transport, &mut reached, &answer)),
            None,
            "the revoked grant's connection is closed"
        );

        // …and its token lets no new connection in, while the other grant still does.
        let mut again = Client::connect(&address);
        again.send("hello", serde_json::json!({ "token": first }));
        let refused = again
            .receive(|| serve_turn(&mut transport, &mut reached, &answer))
            .unwrap();
        assert_eq!(refused["error"]["code"], "unauthorized", "{refused}");
        again.send("hello", serde_json::json!({ "token": second }));
        let hello = again
            .receive(|| serve_turn(&mut transport, &mut reached, &answer))
            .unwrap();
        assert_eq!(hello["ok"], true, "{hello}");
    }

    #[test]
    fn only_the_agent_sharing_is_granted_on_the_loopback_port() {
        let shared = shared();
        let mut transport = LoopbackShareControl::new();
        assert!(transport.listen(), "{}", transport.error());
        for scope in [GrantScope::Full, GrantScope::Chat, GrantScope::Hook] {
            assert!(grant(&mut transport, &shared, scope).is_err(), "{scope:?}");
        }
        assert_eq!(transport.server.grant_count(), 0);
    }

    use super::loopback::{
        AUTH_DEADLINE, MAX_CONNECTIONS as CONNECTION_CAP, MAX_PENDING_OUT as OUT_CAP,
        MAX_READ_PER_POLL, MAX_UNAUTHENTICATED_ERRORS, MAX_UNAUTHENTICATED_LINE,
    };

    #[test]
    fn the_limits_are_the_documented_ones() {
        assert_eq!(OUT_CAP, 1024 * 1024);
        assert_eq!(CONNECTION_CAP, 64);
        assert_eq!(MAX_UNAUTHENTICATED_ERRORS, 16);
    }

    fn out_lens(transport: &LoopbackShareControl) -> Vec<usize> {
        transport
            .connections
            .values()
            .map(|c| c.out.len())
            .collect()
    }

    fn raw_connect(address: &str) -> TcpStream {
        let addr: SocketAddr = address
            .strip_prefix(LOOPBACK_SHARE_SCHEME)
            .unwrap()
            .parse()
            .unwrap();
        TcpStream::connect(addr).unwrap()
    }

    /// Writes `payload` over and over without ever reading, while the transport turns, until the
    /// connection is dropped (true) or `limit` bytes went out (false); the unsent output of every
    /// connection stays under the cap all along.
    fn flood(
        transport: &mut LoopbackShareControl,
        stream: &mut TcpStream,
        payload: &[u8],
        limit: usize,
        answer: &serde_json::Value,
    ) -> bool {
        use std::io::ErrorKind;
        stream.set_nonblocking(true).unwrap();
        let deadline = Instant::now() + Duration::from_secs(20);
        let mut sent = 0;
        while sent < limit {
            match stream.write(payload) {
                Ok(n) => sent += n,
                Err(e) if e.kind() == ErrorKind::WouldBlock => {}
                Err(_) => return true,
            }
            for (_, reply) in transport.poll() {
                let _ = transport.answer_ok(&reply, &serde_to_qt(answer));
            }
            for len in out_lens(transport) {
                assert!(len <= OUT_CAP, "{len} unsent bytes held for one connection");
            }
            if transport.connections.is_empty() {
                return true;
            }
            assert!(Instant::now() < deadline, "the flood never ended");
        }
        false
    }

    #[test]
    fn an_unauthorized_flooder_that_never_reads_is_dropped_with_its_output_bounded() {
        let shared = shared();
        for payload in [&b"x\n"[..], "błąd-zażółć\n".as_bytes()] {
            let mut transport = LoopbackShareControl::new();
            assert!(transport.listen(), "{}", transport.error());
            let (address, _token) = grant(&mut transport, &shared, GrantScope::Share).unwrap();
            let mut flooder = raw_connect(&address);
            let payload = payload.repeat(4096);
            assert!(
                flood(
                    &mut transport,
                    &mut flooder,
                    &payload,
                    50 * 1024 * 1024,
                    &serde_json::json!({})
                ),
                "the flooder is still connected"
            );
        }
    }

    #[test]
    fn a_granted_client_that_never_reads_its_answers_is_dropped_at_the_output_cap() {
        let shared = shared();
        let mut transport = LoopbackShareControl::new();
        assert!(transport.listen(), "{}", transport.error());
        let (address, token) = grant(&mut transport, &shared, GrantScope::Share).unwrap();
        let mut client = Client::connect(&address);
        client.send("hello", serde_json::json!({ "token": token }));
        let mut reached = Vec::new();
        let hello = client
            .receive(|| serve_turn(&mut transport, &mut reached, &serde_json::json!({})))
            .unwrap();
        assert_eq!(hello["ok"], true, "{hello}");
        // Every answer is 64 KiB of Polish text; the client asks on and never reads.
        let big = serde_json::json!({ "text": "zażółć gęślą jaźń — ąćęłńóśźż ".repeat(1800) });
        let mut stream = client.reader.get_ref().try_clone().unwrap();
        let line = format!(
            "{}\n",
            serde_json::json!({ "id": 7, "method": "chats", "params": {} })
        );
        assert!(
            flood(
                &mut transport,
                &mut stream,
                line.repeat(64).as_bytes(),
                usize::MAX,
                &big
            ),
            "the client that never reads is still connected"
        );
    }

    #[test]
    fn unauthorized_errors_end_the_connection_after_a_few() {
        let shared = shared();
        let mut transport = LoopbackShareControl::new();
        assert!(transport.listen(), "{}", transport.error());
        let (address, _token) = grant(&mut transport, &shared, GrantScope::Share).unwrap();
        let mut client = Client::connect(&address);
        let mut burst = String::new();
        for i in 0..100 {
            burst.push_str(if i % 2 == 0 {
                "{\"id\":1,\"method\":\"chats\",\"params\":{}}\n"
            } else {
                "błąd-zażółć\n"
            });
        }
        client.reader.get_mut().write_all(burst.as_bytes()).unwrap();
        let mut reached = Vec::new();
        let mut errors = 0;
        while let Some(answer) =
            client.receive(|| serve_turn(&mut transport, &mut reached, &serde_json::json!({})))
        {
            assert_eq!(answer["ok"], false, "{answer}");
            errors += 1;
            assert!(errors <= 16, "{errors} errors answered and still connected");
        }
        assert!(reached.is_empty(), "{reached:?}");
    }

    #[test]
    fn a_connection_without_its_token_is_closed_after_the_deadline() {
        let shared = shared();
        let mut transport = LoopbackShareControl::new();
        assert!(transport.listen(), "{}", transport.error());
        let (address, token) = grant(&mut transport, &shared, GrantScope::Share).unwrap();
        let mut reached = Vec::new();
        let answer = serde_json::json!({ "text": "zażółć gęślą jaźń" });
        let mut granted = Client::connect(&address);
        granted.send("hello", serde_json::json!({ "token": token }));
        assert_eq!(
            granted
                .receive(|| serve_turn(&mut transport, &mut reached, &answer))
                .unwrap()["ok"],
            true
        );
        let mut silent = Client::connect(&address);
        serve_turn(&mut transport, &mut reached, &answer);
        assert_eq!(transport.connections.len(), 2);

        // Before the deadline both stay; past it, only the granted one.
        let now = Instant::now();
        transport
            .connections
            .expire(&mut transport.server, now + AUTH_DEADLINE / 2);
        assert_eq!(transport.connections.len(), 2);
        transport
            .connections
            .expire(&mut transport.server, now + AUTH_DEADLINE);
        assert_eq!(transport.connections.len(), 1);
        assert_eq!(
            silent.receive(|| serve_turn(&mut transport, &mut reached, &answer)),
            None
        );
        transport
            .connections
            .expire(&mut transport.server, now + AUTH_DEADLINE * 1000);
        granted.send("chats", serde_json::json!({}));
        assert_eq!(
            granted
                .receive(|| serve_turn(&mut transport, &mut reached, &answer))
                .unwrap()["result"]["text"],
            "zażółć gęślą jaźń"
        );
    }

    #[test]
    fn one_turn_reads_a_bounded_amount_and_long_granted_requests_still_arrive_whole() {
        let shared = shared();
        let mut transport = LoopbackShareControl::new();
        assert!(transport.listen(), "{}", transport.error());
        let (address, token) = grant(&mut transport, &shared, GrantScope::Share).unwrap();
        let mut client = Client::connect(&address);
        client.send("hello", serde_json::json!({ "token": token }));
        let mut reached = Vec::new();
        assert_eq!(
            client
                .receive(|| serve_turn(&mut transport, &mut reached, &serde_json::json!({})))
                .unwrap()["ok"],
            true
        );
        // A 3 MiB request of Polish text, written by a thread while the server turns.
        let text = "zażółć gęślą jaźń — ąćęłńóśźż ".repeat(100_000);
        let line = format!(
            "{}\n",
            serde_json::json!({ "id": 9, "method": "chatSend", "params": { "path": "Czaty/żółw.md", "text": text } })
        );
        let mut writer = client.reader.get_ref().try_clone().unwrap();
        let sender = std::thread::spawn(move || writer.write_all(line.as_bytes()).unwrap());
        let deadline = Instant::now() + Duration::from_secs(20);
        let request = loop {
            let mut got = transport.poll();
            for c in transport.connections.values() {
                assert!(
                    c.read_last_poll <= MAX_READ_PER_POLL,
                    "{}",
                    c.read_last_poll
                );
            }
            if let Some((request, reply)) = got.pop() {
                assert!(transport.answer_ok(&reply, &QtValue::Null));
                break request;
            }
            assert!(Instant::now() < deadline, "the long request never arrived");
        };
        sender.join().unwrap();
        assert_eq!(request.method, "chatSend");
        assert_eq!(
            request.params.value("text").to_qstring(),
            text,
            "the request arrived whole"
        );
    }

    #[test]
    fn a_long_unended_line_before_the_token_closes_the_connection() {
        let shared = shared();
        let mut transport = LoopbackShareControl::new();
        assert!(transport.listen(), "{}", transport.error());
        let (address, _token) = grant(&mut transport, &shared, GrantScope::Share).unwrap();
        let mut stream = raw_connect(&address);
        stream
            .write_all("ż".repeat(MAX_UNAUTHENTICATED_LINE).as_bytes())
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        let _ = transport.poll();
        while !transport.connections.is_empty() {
            let _ = transport.poll();
            assert!(
                Instant::now() < deadline,
                "the unended line is still taken in"
            );
        }
    }

    #[test]
    fn several_answers_in_a_row_reach_a_granted_client_intact() {
        let shared = shared();
        let mut transport = LoopbackShareControl::new();
        assert!(transport.listen(), "{}", transport.error());
        let (address, token) = grant(&mut transport, &shared, GrantScope::Share).unwrap();
        let mut client = Client::connect(&address);
        let answer = serde_json::json!({ "text": "zażółć gęślą jaźń — ąćęłńóśźż" });
        let mut reached = Vec::new();
        // hello and five requests in one write: all answered, in order.
        let mut ids = vec![client.send("hello", serde_json::json!({ "token": token }))];
        for _ in 0..5 {
            ids.push(client.send("chats", serde_json::json!({})));
        }
        for (i, id) in ids.iter().enumerate() {
            let line = client
                .receive(|| serve_turn(&mut transport, &mut reached, &answer))
                .unwrap();
            assert_eq!(line["id"], *id);
            assert_eq!(line["ok"], true, "{line}");
            if i > 0 {
                assert_eq!(line["result"]["text"], "zażółć gęślą jaźń — ąćęłńóśźż");
            }
        }
        assert_eq!(reached.len(), 6);
    }

    #[test]
    fn connections_over_the_cap_are_refused_until_one_leaves() {
        let shared = shared();
        let mut transport = LoopbackShareControl::new();
        assert!(transport.listen(), "{}", transport.error());
        let (address, token) = grant(&mut transport, &shared, GrantScope::Share).unwrap();
        let answer = serde_json::json!({ "chats": [{ "name": "zażółć gęślą jaźń — ąćęłńóśźż" }] });
        let mut reached = Vec::new();
        let mut legit = Client::connect(&address);
        legit.send("hello", serde_json::json!({ "token": token }));
        let hello = legit
            .receive(|| serve_turn(&mut transport, &mut reached, &answer))
            .unwrap();
        assert_eq!(hello["ok"], true, "{hello}");
        let mut idle: Vec<TcpStream> = (1..CONNECTION_CAP).map(|_| raw_connect(&address)).collect();
        serve_turn(&mut transport, &mut reached, &answer);
        assert_eq!(transport.connections.len(), CONNECTION_CAP);

        // One more: closed at once, and the transport holds no more than the cap.
        let mut excess = Client::connect(&address);
        excess.send("chats", serde_json::json!({}));
        assert_eq!(
            excess.receive(|| serve_turn(&mut transport, &mut reached, &answer)),
            None,
            "the connection over the cap was served"
        );
        assert_eq!(transport.connections.len(), CONNECTION_CAP);

        // The granted connection keeps working.
        legit.send("chats", serde_json::json!({}));
        let chats = legit
            .receive(|| serve_turn(&mut transport, &mut reached, &answer))
            .unwrap();
        assert_eq!(
            chats["result"]["chats"][0]["name"],
            "zażółć gęślą jaźń — ąćęłńóśźż"
        );

        // Once one leaves, a new connection is served again.
        drop(idle.pop());
        let deadline = Instant::now() + Duration::from_secs(5);
        while transport.connections.len() == CONNECTION_CAP {
            serve_turn(&mut transport, &mut reached, &answer);
            assert!(Instant::now() < deadline, "the closed connection stayed");
        }
        let mut next = Client::connect(&address);
        next.send("chats", serde_json::json!({}));
        let refused = next
            .receive(|| serve_turn(&mut transport, &mut reached, &answer))
            .unwrap();
        assert_eq!(refused["error"]["code"], "unauthorized", "{refused}");
    }

    /// [`IpcRuntime`] and [`ControlPump`] for an app on Tauri's mock runtime, its pump holding the
    /// loopback transport alone (as on Windows).
    struct Stage {
        _app: tauri::App<tauri::test::MockRuntime>,
        handle: AppHandle<tauri::test::MockRuntime>,
        runtime: IpcRuntime,
        pump: ControlPump,
    }

    impl Stage {
        fn new() -> Stage {
            let app = tauri::test::mock_app();
            app.manage(Mutex::new(AppBackend::new()));
            let mut pump = ControlPump::new();
            pump.add(Box::new(LoopbackShareControl::new()));
            Stage {
                handle: app.handle().clone(),
                _app: app,
                runtime: IpcRuntime {
                    shared: Arc::new(shared()),
                },
                pump,
            }
        }

        fn turn(&mut self) {
            self.pump.tick(&self.handle, &self.runtime.shared);
            std::thread::sleep(Duration::from_millis(1));
        }

        fn listening(&self) -> bool {
            self.pump.lines[0].listening
        }

        /// [`IpcRuntime::issue_share_grant`] on a thread of its own while the pump turns.
        fn issue(&mut self) -> Option<(String, String)> {
            let runtime = self.runtime.clone();
            let worker = std::thread::spawn(move || runtime.issue_share_grant("acp-serve"));
            while !worker.is_finished() {
                self.turn();
            }
            worker.join().unwrap()
        }
    }

    #[test]
    fn issue_share_grant_opens_the_loopback_port_until_the_last_grant_is_revoked() {
        let mut stage = Stage::new();
        stage.turn();
        assert!(!stage.listening(), "no port without a grant");

        let (address, token) = stage.issue().expect("a loopback grant");
        assert!(stage.listening());
        assert!(address.starts_with("tcp://127.0.0.1:"), "{address}");
        let (same_port, second) = stage.issue().expect("a second grant");
        assert_eq!(same_port, address, "one port for every grant");

        // The holder says hello through the real dispatch; another method is out of scope.
        let mut client = Client::connect(&address);
        client.send("hello", serde_json::json!({ "token": token }));
        let hello = client.receive(|| stage.turn()).unwrap();
        assert_eq!(hello["ok"], true, "{hello}");
        assert_eq!(hello["result"]["client"], "acp-serve");
        client.send("state", serde_json::json!({}));
        let state = client.receive(|| stage.turn()).unwrap();
        assert_eq!(state["error"]["code"], "unauthorized", "{state}");

        // The first share stops: its token is refused, the port stays for the second.
        stage.runtime.revoke_share_grant(&token);
        stage.turn();
        assert!(stage.listening());
        let mut late = Client::connect(&address);
        late.send("hello", serde_json::json!({ "token": token }));
        let refused = late.receive(|| stage.turn()).unwrap();
        assert_eq!(refused["error"]["code"], "unauthorized", "{refused}");

        // The last one stops: the port closes.
        stage.runtime.revoke_share_grant(&second);
        stage.turn();
        assert!(!stage.listening(), "the port closes with the last grant");
        let addr: SocketAddr = address
            .strip_prefix(LOOPBACK_SHARE_SCHEME)
            .unwrap()
            .parse()
            .unwrap();
        assert!(
            TcpStream::connect(addr).is_err(),
            "nothing listens at {addr}"
        );

        // A new share opens a port again, and the old tokens are none of its grants.
        let (address, fresh) = stage.issue().expect("a grant after the port closed");
        assert_ne!(fresh, token);
        let mut client = Client::connect(&address);
        for old in [&token, &second] {
            client.send("hello", serde_json::json!({ "token": old }));
            let refused = client.receive(|| stage.turn()).unwrap();
            assert_eq!(refused["error"]["code"], "unauthorized", "{refused}");
        }
        client.send("hello", serde_json::json!({ "token": fresh }));
        assert_eq!(client.receive(|| stage.turn()).unwrap()["ok"], true);
    }
}

/// Cross-platform bridge tests for [`windows_pipe::PipeControlCore`] plus Windows end-to-end
/// tests of [`windows_pipe::WindowsPipeControl`] against
/// [`brulion_ipc::windows_transport::ControlClient`].
#[cfg(test)]
mod windows_pipe_tests {
    use super::windows_pipe::{
        MAX_CONNECTIONS, MAX_INFLIGHT_BYTES, MAX_PENDING_OUT, PipeControlCore, PipeWorkerCmd,
        PipeWorkerEvent, READ_CHUNK,
    };
    use super::*;

    #[test]
    fn pipe_control_core_bridges_polish_requests_backpressure_and_disconnects() {
        const {
            assert!(MAX_CONNECTIONS >= 16);
            assert!(MAX_INFLIGHT_BYTES >= 64 * 1024);
            assert!(MAX_PENDING_OUT >= 1024 * 1024);
            assert!(READ_CHUNK >= 1024);
        }

        let mut core = PipeControlCore::new();
        let mut cmds = Vec::new();
        let in_flight = Arc::new(AtomicUsize::new(0));

        // Deliver a Polish UTF-8 JSON-lines request split across two pipe chunks (splitting
        // across multi-byte UTF-8 boundaries is valid in PipeMode::Byte).
        let req_line =
            r#"{"id":7,"method":"capture","params":{"text":"Zażółć gęślą jaźń"}}"#.as_bytes();
        let mut framed = req_line.to_vec();
        framed.push(b'\n');
        let split_at = framed.len() / 2;
        let first_half = framed[..split_at].to_vec();
        let second_half = framed[split_at..].to_vec();

        in_flight.fetch_add(first_half.len() + second_half.len(), Ordering::AcqRel);
        let reqs = core.drain_events(
            [
                PipeWorkerEvent::Connected { conn_id: 1 },
                PipeWorkerEvent::Received {
                    conn_id: 1,
                    bytes: first_half,
                    in_flight: Some(Arc::clone(&in_flight)),
                },
                PipeWorkerEvent::Received {
                    conn_id: 1,
                    bytes: second_half,
                    in_flight: Some(Arc::clone(&in_flight)),
                },
            ],
            &mut cmds,
        );
        assert_eq!(
            in_flight.load(Ordering::Acquire),
            0,
            "all drained bytes must be released from the in-flight counter"
        );
        assert!(cmds.is_empty(), "valid request emits no immediate writes");
        assert_eq!(reqs.len(), 1);
        let (req, reply) = &reqs[0];
        assert_eq!(req.method, "capture");
        assert_eq!(qt_object_to_serde(&req.params)["text"], "Zażółć gęślą jaźń");
        assert!(core.is_connected(reply));

        // Answer ok with Polish text and verify the outgoing JSON-line command.
        let mut payload = QtObject::new();
        payload.insert("saved", "Zażółć gęślą jaźń");
        assert!(core.answer_ok(reply, &QtValue::Object(payload), &mut cmds));
        assert_eq!(cmds.len(), 1);
        let PipeWorkerCmd::Write { conn_id, bytes } = &cmds[0] else {
            panic!("expected Write command, got {:?}", cmds[0]);
        };
        assert_eq!(*conn_id, 1);
        assert!(bytes.ends_with(b"\n"));
        let resp: serde_json::Value = serde_json::from_slice(bytes).expect("valid JSON response");
        assert_eq!(resp["id"], 7);
        assert_eq!(resp["ok"], true);
        assert_eq!(resp["result"]["saved"], "Zażółć gęślą jaźń");

        // Second request answered via `answer_fail`.
        cmds.clear();
        let req2_bytes = br#"{"id":8,"method":"state","params":{}}"#.to_vec();
        let mut req2_framed = req2_bytes;
        req2_framed.push(b'\n');
        let reqs2 = core.drain_events(
            [PipeWorkerEvent::Received {
                conn_id: 1,
                bytes: req2_framed,
                in_flight: None,
            }],
            &mut cmds,
        );
        assert_eq!(reqs2.len(), 1);
        let mut details = QtObject::new();
        details.insert("field", "żółć");
        assert!(core.answer_fail(
            &reqs2[0].1,
            control_error::BAD_PARAMS,
            "Zły parametr",
            &details,
            &mut cmds
        ));
        let PipeWorkerCmd::Write { bytes, .. } = cmds.last().expect("error write") else {
            panic!("expected Write for answer_fail");
        };
        let err_json: serde_json::Value =
            serde_json::from_slice(bytes).expect("valid JSON error response");
        assert_eq!(err_json["id"], 8);
        assert_eq!(err_json["ok"], false);
        assert_eq!(err_json["error"]["code"], control_error::BAD_PARAMS);
        assert_eq!(err_json["error"]["details"]["field"], "żółć");

        // Malformed JSON line yields an immediate parse_error write.
        cmds.clear();
        let bad_reqs = core.drain_events(
            [PipeWorkerEvent::Received {
                conn_id: 1,
                bytes: b"{not valid json\n".to_vec(),
                in_flight: None,
            }],
            &mut cmds,
        );
        assert!(bad_reqs.is_empty());
        assert!(
            cmds.iter().any(|c| matches!(c, PipeWorkerCmd::Write { conn_id: 1, bytes } if String::from_utf8_lossy(bytes).contains("parse_error"))),
            "expected parse_error write in {cmds:?}"
        );

        // Disconnect clears `is_connected`.
        cmds.clear();
        let _ = core.drain_events([PipeWorkerEvent::Disconnected { conn_id: 1 }], &mut cmds);
        assert!(!core.is_connected(reply));

        // `close_all` clears any remaining live connection cleanly.
        let _ = core.drain_events([PipeWorkerEvent::Connected { conn_id: 2 }], &mut cmds);
        let reqs3 = core.drain_events(
            [PipeWorkerEvent::Received {
                conn_id: 2,
                bytes: b"{\"id\":9,\"method\":\"hello\",\"params\":{}}\n".to_vec(),
                in_flight: None,
            }],
            &mut cmds,
        );
        assert_eq!(reqs3.len(), 1);
        assert!(core.is_connected(&reqs3[0].1));
        core.close_all();
        assert!(!core.is_connected(&reqs3[0].1));
    }

    #[cfg(windows)]
    #[test]
    fn windows_pipe_control_serves_control_client_polish_reopen_and_blocks_squatting() {
        use brulion_ipc::windows_transport::{ControlClient, pipe_path_for_key};

        let rand = brulion_crypto::random_bytes(8, None);
        let suffix: String = rand.iter().map(|b| format!("{b:02x}")).collect();
        let raw_key = format!(
            "brulion-test-winpipe-{}-{suffix}-control",
            std::process::id()
        );
        let pipe_path = pipe_path_for_key(&raw_key);

        let app = tauri::test::mock_app();
        app.manage(Mutex::new(AppBackend::new()));
        let handle = app.handle().clone();
        let shared = Arc::new(IpcShared::new(
            format!("brulion-test-winpipe-{suffix}"),
            pipe_path.clone(),
            true,
        ));
        let runtime = IpcRuntime {
            shared: Arc::clone(&shared),
        };

        let mut pump = ControlPump::new();
        pump.add(Box::new(windows_pipe::WindowsPipeControl::new(
            pipe_path.clone(),
        )));
        pump.add(Box::new(LoopbackShareControl::new()));

        // 1. First tick binds the named pipe and marks `ipc_get_status().running == true`.
        pump.tick(&handle, &shared);
        let status = runtime.status();
        assert!(
            status.running,
            "WindowsPipeControl should be running; error={:?}",
            status.error
        );
        assert_eq!(status.socket_path, pipe_path);
        assert!(status.error.is_none());

        // 2. Pipe squatting protection: a second WindowsPipeControl on the same pipe name MUST
        //    fail synchronously in `listen()` (`first_pipe_instance(true)`).
        let mut squatter = windows_pipe::WindowsPipeControl::new(pipe_path.clone());
        assert!(
            !squatter.listen(),
            "first_pipe_instance(true) must refuse a duplicate listener on {pipe_path}"
        );
        assert!(!squatter.error().is_empty());

        // Helper: run a closure on a worker thread while pumping `ControlPump`.
        let serve = |pump: &mut ControlPump, f: Box<dyn FnOnce() + Send>| {
            let worker = std::thread::spawn(f);
            let deadline = Instant::now() + Duration::from_secs(10);
            while !worker.is_finished() {
                assert!(
                    Instant::now() < deadline,
                    "timed out serving Windows pipe client"
                );
                pump.tick(&handle, &shared);
                std::thread::sleep(Duration::from_millis(2));
            }
            worker.join().unwrap();
        };

        // 3. Real `brulion_ipc::windows_transport::ControlClient`: `hello`, `commands`, and
        //    Polish UTF-8 `command` (`toggle-inspector`).
        let pipe_for_client = pipe_path.clone();
        serve(
            &mut pump,
            Box::new(move || {
                let mut client = ControlClient::with_environment(&pipe_for_client, |k| {
                    (k == brulion_ipc::client::CLIENT_VARIABLE).then(|| "win-pipe-test".to_owned())
                });
                assert!(
                    client.connect(Duration::from_secs(5)),
                    "connect failed: {}",
                    client.error_string()
                );

                let hello = client.call("hello", &QtObject::new(), Duration::from_secs(5));
                assert!(hello.ok, "hello failed: {} {}", hello.code, hello.message);

                let mut cmd_params = QtObject::new();
                cmd_params.insert("id", "toggle-inspector");
                cmd_params.insert("arg", "zażółć gęślą jaźń");
                let cmd = client.call("command", &cmd_params, Duration::from_secs(5));
                assert!(cmd.ok, "command failed: {} {}", cmd.code, cmd.message);
                let QtValue::Object(obj) = &cmd.result else {
                    panic!("expected object result");
                };
                assert_eq!(obj.value("commandId").to_qstring(), "toggle-inspector");
                assert!(obj.value("uiOnly").to_bool());

                // Concurrent second client while first is still connected (proves zero-gap accept).
                let mut client2 = ControlClient::with_environment(&pipe_for_client, |_| None);
                assert!(
                    client2.connect(Duration::from_secs(5)),
                    "second concurrent client failed: {}",
                    client2.error_string()
                );
                let hello2 = client2.call("hello", &QtObject::new(), Duration::from_secs(5));
                assert!(hello2.ok, "second client hello failed");
            }),
        );

        // 4. Toggling Remote Control OFF closes the pipe completely so `ControlClient::connect`
        //    returns `false` with an EMPTY `error_string()` (enabling `app_not_running`).
        shared.enabled.store(false, Ordering::Relaxed);
        pump.tick(&handle, &shared);
        assert!(!runtime.status().running);

        let mut probe = ControlClient::with_environment(&pipe_path, |_| None);
        assert!(
            !probe.connect(Duration::from_millis(200)),
            "pipe must refuse connections when Remote Control is OFF"
        );
        assert_eq!(
            probe.error_string(),
            "",
            "missing pipe should leave error_string empty so CLI reports app_not_running"
        );

        // 5. Toggling Remote Control back ON cleanly reopens the exact same pipe name without
        //    `ERROR_ACCESS_DENIED` or `ERROR_PIPE_BUSY`.
        shared.enabled.store(true, Ordering::Relaxed);
        pump.tick(&handle, &shared);
        let reopened = runtime.status();
        assert!(
            reopened.running,
            "reopening WindowsPipeControl failed: {:?}",
            reopened.error
        );
        assert!(reopened.error.is_none());

        let pipe_after_reopen = pipe_path.clone();
        serve(
            &mut pump,
            Box::new(move || {
                let mut client = ControlClient::with_environment(&pipe_after_reopen, |_| None);
                assert!(
                    client.connect(Duration::from_secs(5)),
                    "reconnect after reopen failed: {}",
                    client.error_string()
                );
                let hello = client.call("hello", &QtObject::new(), Duration::from_secs(5));
                assert!(hello.ok, "hello after reopen failed");
            }),
        );

        pump.close(&shared);
    }
}

#[cfg(test)]
mod pool_reset_tests {
    use tauri::WebviewWindowBuilder;
    use tauri::test::{MockRuntime, mock_builder, mock_context, noop_assets};

    use super::*;

    /// What the page's own RPC needs of an app, and its main window.
    struct Stage {
        app: tauri::App<MockRuntime>,
        window: tauri::WebviewWindow<MockRuntime>,
        shared: IpcShared,
    }

    fn stage() -> Stage {
        let gate = crate::startup::StartupGate::new();
        gate.mark_ready();
        let app = mock_builder()
            .manage(gate)
            .manage(crate::watch::Watchers::default())
            .manage(crate::automation::AutomationRuntime::default())
            .manage(crate::notebook_windows::NotebookWindows::default())
            .manage(Mutex::new(AppBackend::new()))
            .build(mock_context(noop_assets()))
            .unwrap();
        let window = WebviewWindowBuilder::new(&app, crate::tray::MAIN_WINDOW, Default::default())
            .build()
            .unwrap();
        let shared = IpcShared::new("test".to_owned(), String::new(), true);
        Stage {
            app,
            window,
            shared,
        }
    }

    impl Stage {
        fn rpc(&self, method: &str, params: serde_json::Value) -> serde_json::Value {
            pool_rpc(self.app.handle(), &self.window, method, params)
                .unwrap_or_else(|e| panic!("{method}: {} {}", e.code, e.message))
        }

        fn reset(&self, target: &Path, root: &Path) -> Result<(), MethodFailure> {
            pool_reset_notebook(self.app.handle(), &self.shared, &self.window, target, root)
        }
    }

    fn temp_root(dir: &tempfile::TempDir) -> PathBuf {
        dir.path().canonicalize().unwrap()
    }

    #[test]
    fn the_reset_is_refused_unless_the_process_was_started_for_it() {
        let dir = tempfile::tempdir().unwrap();
        let fresh = dir.path().join("fresh");
        std::fs::create_dir(&fresh).unwrap();
        let failure = pool_reset_target(false, fresh.to_str(), &temp_root(&dir)).unwrap_err();
        assert_eq!(failure.code, control_error::REFUSED);
        assert!(failure.message.contains(POOL_ENV), "{}", failure.message);
        assert!(pool_reset_target(true, fresh.to_str(), &temp_root(&dir)).is_ok());
    }

    #[test]
    fn the_reset_takes_only_an_empty_folder_inside_the_temporary_folder() {
        let dir = tempfile::tempdir().unwrap();
        let root = temp_root(&dir);
        let code = |arg: Option<&str>| pool_reset_target(true, arg, &root).unwrap_err().code;

        assert_eq!(code(None), control_error::BAD_PARAMS);
        assert_eq!(code(Some("  ")), control_error::BAD_PARAMS);
        assert_eq!(code(Some("relative/Żółć")), control_error::BAD_PARAMS);
        assert_eq!(
            code(dir.path().join("none").to_str()),
            control_error::BAD_PARAMS,
            "a folder that is not there"
        );

        let file = dir.path().join("plik.md");
        std::fs::write(&file, "x").unwrap();
        assert_eq!(code(file.to_str()), control_error::BAD_PARAMS, "a file");

        let used = dir.path().join("Żółć");
        std::fs::create_dir(&used).unwrap();
        std::fs::write(used.join("Żółć.md"), "- notatka").unwrap();
        assert_eq!(
            code(used.to_str()),
            control_error::REFUSED,
            "a folder with a note"
        );

        let elsewhere = dir.path().canonicalize().unwrap().join("gdzie-indziej");
        std::fs::create_dir(&elsewhere).unwrap();
        let narrow = root.join("tests");
        std::fs::create_dir(&narrow).unwrap();
        let failure = pool_reset_target(true, elsewhere.to_str(), &narrow).unwrap_err();
        assert_eq!(failure.code, control_error::REFUSED);
        assert!(failure.message.contains("temporary"), "{}", failure.message);
    }

    #[test]
    fn a_dot_dot_cannot_leave_the_temporary_folder() {
        let dir = tempfile::tempdir().unwrap();
        let root = temp_root(&dir).join("tests");
        std::fs::create_dir(&root).unwrap();
        let sibling = temp_root(&dir).join("sibling");
        std::fs::create_dir(&sibling).unwrap();
        let sneaky = root.join("..").join("sibling");
        let failure = pool_reset_target(true, sneaky.to_str(), &root).unwrap_err();
        assert_eq!(failure.code, control_error::REFUSED);
    }

    #[test]
    fn the_reset_leaves_the_notebook_its_files_its_settings_and_what_the_protocol_kept() {
        let dir = tempfile::tempdir().unwrap();
        let root = temp_root(&dir);
        let first = root.join("pierwszy");
        let second = root.join("drugi");
        let third = root.join("trzeci");
        for folder in [&first, &second, &third] {
            std::fs::create_dir(folder).unwrap();
        }
        let stage = stage();

        // Test A: a notebook with a Polish note, a changed setting, a theme, a kept action.
        stage.reset(&first, &root).unwrap();
        let baseline = stage.rpc("settings.get", serde_json::json!({}));
        std::fs::write(first.join("Żółć.md"), "- Zażółć gęślą jaźń 🙂\n").unwrap();
        stage.rpc(
            "settings.set",
            serde_json::json!({ "patch": { "dark": !baseline["dark"].as_bool().unwrap() } }),
        );
        *stage.shared.live_theme_tokens.lock().unwrap() =
            Some(("a".to_owned(), serde_json::json!({ "accent": "#3a7" })));
        stage
            .shared
            .keep_action(serde_json::json!({ "action": "navigate", "destination": "tasks" }));
        stage.shared.record_change(
            "set",
            "test",
            None,
            serde_json::json!({}),
            serde_json::json!({}),
        );
        stage.shared.ui_state.lock().unwrap().destination = "tasks".to_owned();
        assert_ne!(
            stage.rpc("settings.get", serde_json::json!({}))["dark"],
            baseline["dark"]
        );

        // Test B starts: nothing of A is there.
        stage.reset(&second, &root).unwrap();
        let status = stage.rpc("vault.status", serde_json::json!({}));
        assert_eq!(status["open"], true);
        assert_eq!(
            Path::new(status["path"].as_str().unwrap())
                .canonicalize()
                .unwrap(),
            second.canonicalize().unwrap()
        );
        assert_eq!(status["pageCount"], 0, "{status}");
        assert!(
            !first.exists(),
            "the notebook of test A is deleted with its device state"
        );
        let recent = status["recentVaults"].to_string();
        assert!(
            !recent.contains("pierwszy"),
            "the notebook list still names test A: {recent}"
        );
        assert_eq!(stage.rpc("settings.get", serde_json::json!({})), baseline);
        assert!(stage.shared.live_theme_tokens.lock().unwrap().is_none());
        assert!(stage.shared.take_pending_actions().is_empty());
        assert_eq!(stage.shared.ui_state.lock().unwrap().destination, "journal");
        assert!(stage.shared.changes.lock().unwrap().is_empty());

        // And a third: B's files go as well.
        std::fs::write(second.join("B.md"), "- b").unwrap();
        stage.reset(&third, &root).unwrap();
        assert!(!second.exists());
        assert!(third.exists());
    }

    #[test]
    fn a_notebook_outside_the_temporary_folder_is_left_in_its_place() {
        // The notebook that is open when a harness takes over is not its own to delete when it
        // lies where a user's notebooks do: its files stay, it only leaves the list.
        let dir = tempfile::tempdir().unwrap();
        let root = temp_root(&dir).join("tmp");
        let fresh = root.join("swiezy");
        let user = temp_root(&dir).join("Dokumenty");
        std::fs::create_dir_all(&fresh).unwrap();
        std::fs::create_dir(&user).unwrap();
        std::fs::write(user.join("Żółć.md"), "- moja notatka").unwrap();
        let stage = stage();
        stage.rpc("vault.open", serde_json::json!({ "path": user }));

        stage.reset(&fresh, &root).unwrap();

        assert!(user.join("Żółć.md").exists());
        let status = stage.rpc("vault.status", serde_json::json!({}));
        assert!(!status["recentVaults"].to_string().contains("Dokumenty"));
    }

    #[test]
    fn the_welcome_note_of_the_first_notebook_is_in_each_new_one() {
        let dir = tempfile::tempdir().unwrap();
        let root = temp_root(&dir);
        let (first, second, third) = (root.join("a"), root.join("b"), root.join("c"));
        for folder in [&first, &second, &third] {
            std::fs::create_dir(folder).unwrap();
        }
        let stage = stage();
        // The notebook the app made for itself, with the note a first start writes.
        stage.rpc(
            "vault.create",
            serde_json::json!({ "name": "Brulion", "path": first }),
        );
        let (page_id, _) = pool_today(stage.app.handle(), &stage.window).expect("today's journal");
        let welcome = "- Witaj w Brulionie — Zażółć gęślą jaźń #start\n";
        stage.rpc(
            "page.write",
            serde_json::json!({ "pageId": page_id, "content": welcome }),
        );

        stage.reset(&second, &root).unwrap();
        let (page_id, text) = pool_today(stage.app.handle(), &stage.window).unwrap();
        assert_eq!(text, welcome);
        assert!(
            second.join(&page_id).is_file(),
            "a file, from the first moment"
        );

        // What a test wrote into it is not what the next one is given.
        stage.rpc(
            "page.write",
            serde_json::json!({ "pageId": page_id, "content": "- coś innego\n" }),
        );
        stage.reset(&third, &root).unwrap();
        assert_eq!(
            pool_today(stage.app.handle(), &stage.window).unwrap().1,
            welcome
        );
    }

    #[test]
    fn the_command_is_refused_in_a_process_that_was_not_started_for_it() {
        // (The tests' process has no BRULION_E2E_POOL: a client of the remote control cannot
        // switch the app to another folder by naming one.)
        assert!(std::env::var_os(POOL_ENV).is_none());
        let dir = tempfile::tempdir().unwrap();
        let fresh = temp_root(&dir).join("swiezy");
        std::fs::create_dir(&fresh).unwrap();
        let stage = stage();
        let params = serde_json::json!({ "id": POOL_RESET_COMMAND, "arg": fresh });
        let Dispatched::Ready(Err(failure)) = dispatch_control_method(
            stage.app.handle(),
            &stage.shared,
            "command",
            "test",
            &params,
        ) else {
            panic!("the command was not refused");
        };
        assert_eq!(failure.code, control_error::REFUSED);
        assert!(failure.message.contains(POOL_ENV), "{}", failure.message);
        let status = stage.rpc("vault.status", serde_json::json!({}));
        assert_eq!(status["open"], false, "nothing was opened: {status}");
    }
}
