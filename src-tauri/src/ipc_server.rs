//! GUI↔CLI IPC server backed by [`brulion_ipc`].
//!
//! Exposes both:
//! 1. The single-instance socket (`brulion-ipc::transport::SingleInstance` on Unix) so
//!    `brulion-cli app open|today|capture`, `brulion-cli uri open`, and `brulion-cli info`
//!    detect and address the running Tauri desktop app.
//! 2. The remote-control JSON-lines socket (`brulion-ipc::transport::ControlSocketServer` on Unix;
//!    canonical pipe path derived via `brulion_ipc::windows_transport::pipe_path_for_key` on
//!    Windows) answering all `brulion-ipc` `app.*` control methods:
//!    - Direct Rust-backed commands (`hello`, `state`, `navigate`, `open`, `commands`, `command`,
//!      `capture`, `quit`, `settings`, `set`, `theme`, `extensions`, `load`, `unload`, `reload`,
//!      `eval`, `console`, `contributions`, `events`, `changes`, `revert`, `chats`, `chatRead`,
//!      `chatStart`, `chatSend`, `chatOption`, `chatResume`, `chatWait`, `chatStop`,
//!      `chatPartners`, `chatLive`, `chatSchedules`, `chatScheduleAdd`, `chatScheduleSet`,
//!      `chatScheduleRemove`, `chatScheduleRun`, `chatRequestSecret`, `chatNotify`, `chatAnswer`,
//!      `chatHook`).
//!    - WebView UI-automation commands (`screenshot`, `find`, `click`, `longPress`, `doubleClick`,
//!      `drag`, `scroll`, `type`, `key`, `waitFor`, `inspect`, `setProperty`) bridged to the
//!      frontend via [`IPC_UI_REQUEST_EVENT`] and answered via `ipc_ui_reply`.

#![forbid(unsafe_code)]
#![cfg_attr(
    not(all(unix, not(any(target_os = "android", target_os = "ios")))),
    allow(dead_code, unused_imports)
)]

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

use brulion_app_shell::{AppSettingsPatch, RpcError};
use brulion_extensions::appapi::{ThemeLayer, ThemeTokenKind, theme_layer_from, theme_tokens};
use brulion_extensions::host::{Variant, VariantMap};
use brulion_ipc::Platform;
use brulion_ipc::protocol::{CONTROL_PROTOCOL_VERSION, control_error, control_key_for};
use brulion_ipc::{AppMessage, parse_message};
use brulion_qtjson::{Object as QtObject, Value as QtValue, parse as parse_qt_json};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, Runtime, State};

use crate::backend::AppBackend;
use crate::extensions_vm::ExtensionsVmRuntime;
use crate::paths::{load_desktop_config, save_desktop_config, vault_state_path};
use crate::platform_desktop::{DEEP_LINK_EVENT, DeepLinkAction, handle_incoming_urls};
use crate::rpc::SHELL_EVENT;
use crate::tray::reveal_main_window;

/// Emitted to the main window when an IPC client requests a UI automation action (`find`, `click`,
/// `type`, `key`, `screenshot`, `inspect`, `setProperty`, `scroll`, `drag`, `waitFor`, etc.).
pub const IPC_UI_REQUEST_EVENT: &str = "brulion://ipc-ui-request";

/// Emitted to the main window when an IPC client triggers a navigation or shell command.
pub const IPC_ACTION_EVENT: &str = "brulion://ipc-action";

/// CLI flag that enables remote control for this launch without flipping the saved preference.
pub const REMOTE_CONTROL_FLAG: &str = "--remote-control";

const MAX_EVENT_LOG: usize = 200;
const MAX_CHANGE_LOG: usize = 100;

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
    method: String,
    client: String,
    before: serde_json::Value,
    after: serde_json::Value,
}

struct IpcShared {
    enabled: AtomicBool,
    running: AtomicBool,
    started_by_flag: AtomicBool,
    stop_requested: AtomicBool,
    next_ui_req_id: AtomicU64,
    next_change_id: AtomicU64,
    instance_key: Mutex<String>,
    socket_path: Mutex<String>,
    last_error: Mutex<Option<String>>,
    ui_state: Mutex<UiLiveState>,
    pending_ui: Mutex<HashMap<u64, mpsc::Sender<IpcUiReplyPayload>>>,
    events: Mutex<VecDeque<serde_json::Value>>,
    changes: Mutex<VecDeque<ChangeRecord>>,
    live_theme_tokens: Mutex<Option<(String, serde_json::Value)>>,
}

impl IpcShared {
    fn new(instance_key: String, socket_path: String, started_by_flag: bool) -> Self {
        Self {
            enabled: AtomicBool::new(started_by_flag),
            running: AtomicBool::new(false),
            started_by_flag: AtomicBool::new(started_by_flag),
            stop_requested: AtomicBool::new(false),
            next_ui_req_id: AtomicU64::new(1),
            next_change_id: AtomicU64::new(1),
            instance_key: Mutex::new(instance_key),
            socket_path: Mutex::new(socket_path),
            last_error: Mutex::new(None),
            ui_state: Mutex::new(UiLiveState {
                destination: "journal".to_owned(),
                ..UiLiveState::default()
            }),
            pending_ui: Mutex::new(HashMap::new()),
            events: Mutex::new(VecDeque::with_capacity(MAX_EVENT_LOG)),
            changes: Mutex::new(VecDeque::with_capacity(MAX_CHANGE_LOG)),
            live_theme_tokens: Mutex::new(None),
        }
    }

    fn record_event(&self, kind: &str, detail: serde_json::Value) {
        let mut q = self.events.lock().unwrap_or_else(|e| e.into_inner());
        if q.len() >= MAX_EVENT_LOG {
            q.pop_front();
        }
        q.push_back(serde_json::json!({
            "event": kind,
            "timestamp": jiff::Timestamp::now().to_string(),
            "detail": detail,
        }));
    }

    fn record_change(
        &self,
        method: &str,
        client: &str,
        before: serde_json::Value,
        after: serde_json::Value,
    ) -> u64 {
        let id = self.next_change_id.fetch_add(1, Ordering::Relaxed);
        let mut q = self.changes.lock().unwrap_or_else(|e| e.into_inner());
        if q.len() >= MAX_CHANGE_LOG {
            q.pop_front();
        }
        q.push_back(ChangeRecord {
            id,
            method: method.to_owned(),
            client: client.to_owned(),
            before,
            after,
        });
        id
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
        #[cfg(not(all(unix, not(any(target_os = "android", target_os = "ios")))))]
        let _ = app;
    }

    pub fn set_enabled<R: Runtime>(&self, _app: AppHandle<R>, enabled: bool) {
        self.shared.enabled.store(enabled, Ordering::Relaxed);
    }

    pub fn report_ui_state(&self, state: UiLiveState) {
        *self
            .shared
            .ui_state
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = state;
    }

    pub fn deliver_ui_reply(&self, reply: IpcUiReplyPayload) {
        let tx = self
            .shared
            .pending_ui
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&reply.req_id);
        if let Some(sender) = tx {
            let _ = sender.send(reply);
        }
    }

    #[cfg(all(unix, not(any(target_os = "android", target_os = "ios"))))]
    fn spawn_unix_loop<R: Runtime>(&self, app: AppHandle<R>) {
        use brulion_ipc::transport::{
            ControlEvent, ControlSocketServer, SingleInstance, SingleInstanceEvent,
        };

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

                let mut control = ControlSocketServer::new();
                let mut listening = false;

                while !shared.stop_requested.load(Ordering::Relaxed) {
                    // 1. Poll single-instance messages (`app open | today | capture`, `uri open`).
                    if single.is_listening() {
                        for ev in single.poll() {
                            if let SingleInstanceEvent::Message(raw) = ev
                                && let Some(msg) = parse_message(&raw)
                            {
                                handle_app_message(&app, &shared, &msg);
                            }
                        }
                    }

                    // 2. Start or stop the remote-control socket when `enabled` toggles.
                    let want = shared.enabled.load(Ordering::Relaxed);
                    if want && !listening {
                        control.set_open(true);
                        if control.listen(&control_key) {
                            listening = true;
                            shared.running.store(true, Ordering::Relaxed);
                            *shared.last_error.lock().unwrap_or_else(|e| e.into_inner()) = None;
                            shared.record_event(
                                "ipc.started",
                                serde_json::json!({ "socketPath": control.socket_path() }),
                            );
                        } else {
                            let err = control.error_string().to_owned();
                            shared.running.store(false, Ordering::Relaxed);
                            *shared.last_error.lock().unwrap_or_else(|e| e.into_inner()) =
                                Some(err);
                            std::thread::sleep(Duration::from_millis(500));
                        }
                    } else if !want && listening {
                        control.close();
                        listening = false;
                        shared.running.store(false, Ordering::Relaxed);
                        shared.record_event("ipc.stopped", serde_json::json!({}));
                    }

                    // 3. Poll incoming control requests and dispatch answers.
                    if listening {
                        for ev in control.poll() {
                            if let ControlEvent::Request { request, reply } = ev {
                                let params_json = qt_object_to_serde(&request.params);
                                match dispatch_control_method(
                                    &app,
                                    &shared,
                                    &request.method,
                                    &request.client,
                                    &params_json,
                                ) {
                                    Ok(val) => {
                                        let qt = serde_to_qt(&val);
                                        let _ = control.answer_ok(&reply, &qt);
                                    }
                                    Err((code, msg)) => {
                                        let _ = control.answer_fail(
                                            &reply,
                                            &code,
                                            &msg,
                                            &QtObject::new(),
                                        );
                                    }
                                }
                            }
                        }
                    }

                    std::thread::sleep(Duration::from_millis(15));
                }

                control.close();
                shared.running.store(false, Ordering::Relaxed);
            });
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
                let _ = app.emit(
                    IPC_ACTION_EVENT,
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

/// Maps legacy Qt dotted palette command IDs (e.g. `journal.today`, `go.calendar`, `theme.toggle`)
/// to `brulion-app-shell`'s canonical command IDs (`go-journal`, `go-calendar`, `toggle-theme`).
pub fn resolve_command_id(raw: &str) -> &str {
    match raw.trim() {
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
        "docs.open" | "help.docs" => "open-docs",
        other => other,
    }
}

/// Shapes `commands.list` output from `brulion-app-shell` into the CLI's expected
/// `{ commands: [{ id, title, subtitle, shortcut, enabled, ... }] }` contract.
pub fn format_commands_response(raw: &serde_json::Value) -> serde_json::Value {
    let entries = raw
        .get("commands")
        .and_then(serde_json::Value::as_array)
        .map(|list| {
            list.iter()
                .map(|cmd| {
                    let id = cmd
                        .get("id")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("");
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
    let recent_ids = raw
        .get("recentIds")
        .cloned()
        .unwrap_or_else(|| serde_json::json!([]));
    serde_json::json!({
        "commands": entries,
        "recentIds": recent_ids,
    })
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
        "propertiesExpanded" | "properties_expanded" => Some("propertiesExpanded"),
        "vimMode" | "vim_mode" | "vim" => Some("vimMode"),
        "ocrEnabled" | "ocr_enabled" => Some("ocrEnabled"),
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
            key: "codeLineNumbers",
            group: "editor",
            kind: "bool",
            label: "Code line numbers",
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
            key: "extensionNotifications",
            group: "extensions",
            kind: "bool",
            label: "Extension notifications",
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

fn call_frontend_ui<R: Runtime>(
    app: &AppHandle<R>,
    shared: &IpcShared,
    method: &str,
    params: &serde_json::Value,
    timeout: Duration,
) -> Result<serde_json::Value, (String, String)> {
    let req_id = shared.next_ui_req_id.fetch_add(1, Ordering::Relaxed);
    let (tx, rx) = mpsc::channel();
    shared
        .pending_ui
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(req_id, tx);

    let payload = IpcUiRequestPayload {
        req_id,
        method: method.to_owned(),
        params: params.clone(),
    };
    if let Err(e) = app.emit(IPC_UI_REQUEST_EVENT, &payload) {
        shared
            .pending_ui
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&req_id);
        return Err((
            control_error::NOT_READY.to_owned(),
            format!("UI bridge unavailable: {e}"),
        ));
    }

    match rx.recv_timeout(timeout) {
        Ok(reply) if reply.ok => Ok(reply.result),
        Ok(reply) => Err((
            reply
                .error_code
                .unwrap_or_else(|| control_error::FAILED.to_owned()),
            reply
                .error_message
                .unwrap_or_else(|| "UI action failed".to_owned()),
        )),
        Err(_) => {
            shared
                .pending_ui
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&req_id);
            Err((
                control_error::TIMEOUT.to_owned(),
                format!("UI did not answer `{method}` in time"),
            ))
        }
    }
}

#[cfg(any(all(unix, not(any(target_os = "android", target_os = "ios"))), test))]
fn dispatch_control_method<R: Runtime>(
    app: &AppHandle<R>,
    shared: &IpcShared,
    method: &str,
    client: &str,
    params: &serde_json::Value,
) -> Result<serde_json::Value, (String, String)> {
    shared.record_event(
        "ipc.call",
        serde_json::json!({ "method": method, "client": client }),
    );

    match method {
        "hello" => Ok(serde_json::json!({
            "app": "Brulion",
            "version": env!("CARGO_PKG_VERSION"),
            "protocol": CONTROL_PROTOCOL_VERSION,
            "platform": std::env::consts::OS,
            "shell": "tauri-v2",
            "client": client,
        })),

        "state" => {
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
            Ok(serde_json::json!({
                "status": "ready",
                "ready": true,
                "version": env!("CARGO_PKG_VERSION"),
                "platform": std::env::consts::OS,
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
            }))
        }

        "navigate" => {
            let mut parsed = parse_navigate_params(params)?;
            // If navigating directly to a `page` with a title/ref, resolve it against the vault.
            if parsed.destination == "page"
                && let Some(raw_page) = parsed.page_id.clone()
            {
                let state = app.state::<Mutex<AppBackend>>();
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
            let _ = app.emit(
                IPC_ACTION_EVENT,
                serde_json::json!({
                    "action": "navigate",
                    "destination": parsed.destination,
                    "side": parsed.side,
                    "target": target_json,
                    "params": params,
                }),
            );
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
                    .map_err(map_rpc_error)?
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
                let _ = app.emit(
                    IPC_ACTION_EVENT,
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
                    "destination": "page",
                    "pageId": resolved.path,
                });
                if let Some(block_id) = &resolved.block_id {
                    target["blockId"] = serde_json::Value::String(block_id.clone());
                }
                let _ = app.emit(
                    IPC_ACTION_EVENT,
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

            Ok(serde_json::json!({
                "ok": true,
                "path": resolved.path,
                "route": route_json,
                "currentRoute": route_json,
            }))
        }

        "commands" => {
            let raw = dispatch_backend_rpc(app, "commands.list", serde_json::json!({}))?;
            Ok(format_commands_response(&raw))
        }

        "command" => {
            let raw_id = params
                .get("id")
                .or_else(|| params.get("command"))
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .unwrap_or("");
            if raw_id.is_empty() {
                return Err((
                    control_error::BAD_PARAMS.to_owned(),
                    "command requires id".to_owned(),
                ));
            }
            let canonical_id = resolve_command_id(raw_id);
            let res = dispatch_backend_rpc(
                app,
                "commands.run",
                serde_json::json!({ "commandId": canonical_id }),
            )?;
            // Only forward pure UI-only palette commands to the WebView; commands executed by
            // `commands.run` already emit `ShellEvent`s (`navigate`, `theme.changed`, etc.).
            if matches!(canonical_id, "toggle-focus" | "switch-vault" | "move-page") {
                let _ = app.emit(
                    IPC_ACTION_EVENT,
                    serde_json::json!({ "action": "command", "id": canonical_id }),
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
                backend.quick_capture(text).map_err(map_rpc_error)?
            };
            for ev in events {
                let _ = app.emit(SHELL_EVENT, ev);
            }
            let val = serde_json::to_value(&captured)
                .map_err(|e| (control_error::FAILED.to_owned(), e.to_string()))?;
            shared.record_change("capture", client, serde_json::json!({}), val.clone());
            Ok(val)
        }

        "quit" => {
            #[cfg(desktop)]
            crate::tray::request_quit(app);
            Ok(serde_json::json!({ "ok": true, "quitting": true }))
        }

        "settings" => {
            let snapshot = dispatch_backend_rpc(app, "settings.get", serde_json::json!({}))?;
            Ok(format_settings_response(&snapshot))
        }

        "set" => {
            let (canonical_key, patch_obj) = parse_set_params(params)?;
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
            )?;
            let new_value = after_snapshot
                .get(canonical_key)
                .cloned()
                .unwrap_or(serde_json::Value::Null);
            shared.record_change(
                "set",
                client,
                serde_json::json!({ canonical_key: prev_value }),
                serde_json::json!({ canonical_key: new_value }),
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
                return Err((
                    control_error::BAD_PARAMS.to_owned(),
                    "theme takes tokens or clear, not both".to_owned(),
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
                let layer = parse_theme_tokens(tokens_val)?;
                let events = {
                    let state = app.state::<Mutex<AppBackend>>();
                    let mut backend = state.lock().unwrap_or_else(|e| e.into_inner());
                    backend.set_live_theme_layer(Some(layer)).1
                };
                for ev in events {
                    let _ = app.emit(SHELL_EVENT, ev);
                }
                let who = if client.is_empty() { "agent" } else { client };
                *shared
                    .live_theme_tokens
                    .lock()
                    .unwrap_or_else(|e| e.into_inner()) =
                    Some((who.to_owned(), tokens_val.clone()));
                shared.record_change("theme", client, prev_tokens, tokens_val.clone());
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
                shared.record_change("theme", client, prev_tokens, serde_json::Value::Null);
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

        "extensions" | "load" | "unload" | "reload" | "contributions" => {
            if let Some(vm) = app.try_state::<ExtensionsVmRuntime>() {
                let state = app.state::<Mutex<AppBackend>>();
                let vault_root = state
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .active_vault_path()
                    .map(str::to_owned);
                let _ = (vm, vault_root);
            }
            dispatch_backend_rpc(app, "extensions.list", serde_json::json!({}))
        }

        "eval" | "console" => {
            let code = params
                .get("code")
                .or_else(|| params.get("source"))
                .and_then(serde_json::Value::as_str)
                .unwrap_or("");
            if code.trim().is_empty() {
                return Err((
                    control_error::BAD_PARAMS.to_owned(),
                    "eval requires code".to_owned(),
                ));
            }
            let extension_id = params
                .get("extension")
                .or_else(|| params.get("extensionId"))
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned);
            let vm = app.state::<ExtensionsVmRuntime>();
            let backend = app.state::<Mutex<AppBackend>>();
            let vault_root = backend
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .active_vault_path()
                .map(str::to_owned);
            let res =
                vm.eval_console_blocking(vault_root.as_deref(), code, extension_id.as_deref());
            serde_json::to_value(res).map_err(|e| (control_error::FAILED.to_owned(), e.to_string()))
        }

        "events" => {
            let list: Vec<serde_json::Value> = shared
                .events
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .iter()
                .cloned()
                .collect();
            Ok(serde_json::json!({ "events": list }))
        }

        "changes" => {
            let list: Vec<ChangeRecord> = shared
                .changes
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .iter()
                .cloned()
                .collect();
            Ok(serde_json::json!({ "changes": list }))
        }

        "revert" => {
            let target_id = params.get("id").and_then(serde_json::Value::as_u64);
            let popped = {
                let mut q = shared.changes.lock().unwrap_or_else(|e| e.into_inner());
                match target_id {
                    Some(id) => q
                        .iter()
                        .position(|c| c.id == id)
                        .and_then(|idx| q.remove(idx)),
                    None => q.pop_back(),
                }
            };
            let Some(rec) = popped else {
                return Err((
                    control_error::NOT_FOUND.to_owned(),
                    "No recorded live change to revert".to_owned(),
                ));
            };
            if rec.method == "set" {
                let _ = dispatch_backend_rpc(
                    app,
                    "settings.set",
                    serde_json::json!({ "patch": rec.before }),
                );
            } else if rec.method == "theme" {
                let restored_layer = if rec.before.is_object() {
                    parse_theme_tokens(&rec.before).ok()
                } else {
                    None
                };
                let events = {
                    let state = app.state::<Mutex<AppBackend>>();
                    let mut backend = state.lock().unwrap_or_else(|e| e.into_inner());
                    backend.set_live_theme_layer(restored_layer).1
                };
                for ev in events {
                    let _ = app.emit(SHELL_EVENT, ev);
                }
                *shared
                    .live_theme_tokens
                    .lock()
                    .unwrap_or_else(|e| e.into_inner()) = if rec.before.is_object() {
                    Some((rec.client.clone(), rec.before.clone()))
                } else {
                    None
                };
            }
            Ok(serde_json::json!({ "ok": true, "revertedId": rec.id, "method": rec.method }))
        }

        // Chat / Agent methods backed by `brulion-app-shell` + `AutomationRuntime`
        "chats" => dispatch_backend_rpc(app, "agent.threads", serde_json::json!({})),
        "chatRead" => dispatch_backend_rpc(app, "agent.messages", params.clone()),
        "chatStart" => dispatch_backend_rpc(app, "agent.createThread", params.clone()),
        "chatSend" => dispatch_backend_rpc(app, "agent.sendMessage", params.clone()),
        "chatOption" | "chatResume" | "chatWait" | "chatStop" | "chatPartners" | "chatLive"
        | "chatRequestSecret" | "chatNotify" | "chatAnswer" | "chatHook" => {
            let _ = app.emit(
                IPC_ACTION_EVENT,
                serde_json::json!({ "action": method, "params": params }),
            );
            Ok(serde_json::json!({ "ok": true, "method": method }))
        }
        "chatSchedules" | "chatScheduleAdd" | "chatScheduleSet" | "chatScheduleRemove"
        | "chatScheduleRun" => {
            let _ = app.emit(
                IPC_ACTION_EVENT,
                serde_json::json!({ "action": method, "params": params }),
            );
            Ok(serde_json::json!({ "ok": true, "method": method }))
        }

        // UI automation methods bridged live to the WebView DOM
        "screenshot" | "find" | "click" | "longPress" | "doubleClick" | "drag" | "scroll"
        | "type" | "key" | "waitFor" | "inspect" | "setProperty" => {
            let timeout_ms = params
                .get("timeoutMs")
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(5000)
                .clamp(250, 30_000);
            call_frontend_ui(
                app,
                shared,
                method,
                params,
                Duration::from_millis(timeout_ms),
            )
        }

        other => Err((
            control_error::UNKNOWN_METHOD.to_owned(),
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
        let tmp = tempfile::tempdir().unwrap();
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

        // `capture` appends a line to today's journal and emits VaultChanged.
        let (cap, events) = backend.quick_capture("Kupić żółty ser").unwrap();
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
}
