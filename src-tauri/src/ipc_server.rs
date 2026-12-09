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
            ui_state: Mutex::new(UiLiveState::default()),
            pending_ui: Mutex::new(HashMap::new()),
            events: Mutex::new(VecDeque::with_capacity(MAX_EVENT_LOG)),
            changes: Mutex::new(VecDeque::with_capacity(MAX_CHANGE_LOG)),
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
            reveal_main_window(app);
            let _ = handle_incoming_urls(app, &["brulion://today".to_owned()]);
        }
        "capture" => {
            let text = msg.payload.value("text").to_qstring();
            let uri = if text.trim().is_empty() {
                "brulion://capture".to_owned()
            } else {
                format!("brulion://capture?text={text}")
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
            let dest = route.get("destination").to_qstring();
            let action = DeepLinkAction {
                raw_url: "brulion://open".to_owned(),
                kind: if !dest.is_empty() && path.is_empty() && page.is_empty() {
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
                target: None,
                code: None,
                host: None,
                destination: (!dest.is_empty()).then_some(dest),
            };
            let _ = app.emit(DEEP_LINK_EVENT, &action);
        }
        _ => {}
    }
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
    let res = backend
        .dispatch(method, params)
        .map_err(|e| (control_error::FAILED.to_owned(), e.message))?;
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
            Ok(serde_json::json!({
                "ready": true,
                "version": env!("CARGO_PKG_VERSION"),
                "platform": std::env::consts::OS,
                "vault": boot.get("vaultPath").cloned().unwrap_or(serde_json::Value::Null),
                "vaultName": boot.get("vaultName").cloned().unwrap_or(serde_json::Value::Null),
                "destination": ui.destination,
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
            let dest = params
                .get("to")
                .or_else(|| params.get("destination"))
                .or_else(|| params.get("view"))
                .and_then(serde_json::Value::as_str)
                .unwrap_or("journal");
            reveal_main_window(app);
            let _ = app.emit(
                IPC_ACTION_EVENT,
                serde_json::json!({ "action": "navigate", "destination": dest, "params": params }),
            );
            Ok(serde_json::json!({ "ok": true, "destination": dest }))
        }

        "open" => {
            let path = params
                .get("path")
                .or_else(|| params.get("page"))
                .and_then(serde_json::Value::as_str)
                .unwrap_or("");
            if path.is_empty() {
                return Err((
                    control_error::BAD_PARAMS.to_owned(),
                    "open requires path or page".to_owned(),
                ));
            }
            reveal_main_window(app);
            let _ = app.emit(
                IPC_ACTION_EVENT,
                serde_json::json!({ "action": "open", "path": path, "params": params }),
            );
            Ok(serde_json::json!({ "ok": true, "path": path }))
        }

        "commands" => dispatch_backend_rpc(app, "command.list", serde_json::json!({})),

        "command" => {
            let id = params
                .get("id")
                .or_else(|| params.get("command"))
                .and_then(serde_json::Value::as_str)
                .unwrap_or("");
            if id.is_empty() {
                return Err((
                    control_error::BAD_PARAMS.to_owned(),
                    "command requires id".to_owned(),
                ));
            }
            let res = dispatch_backend_rpc(app, "command.run", serde_json::json!({ "id": id }))?;
            let _ = app.emit(
                IPC_ACTION_EVENT,
                serde_json::json!({ "action": "command", "id": id }),
            );
            Ok(res)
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
            let res =
                dispatch_backend_rpc(app, "journal.quickAdd", serde_json::json!({ "text": text }))?;
            shared.record_change(
                "capture",
                client,
                serde_json::json!({}),
                serde_json::json!({ "text": text }),
            );
            Ok(res)
        }

        "quit" => {
            #[cfg(desktop)]
            crate::tray::request_quit(app);
            Ok(serde_json::json!({ "ok": true }))
        }

        "settings" => {
            let boot = dispatch_backend_rpc(app, "app.bootstrap", serde_json::json!({}))?;
            Ok(boot
                .get("settings")
                .cloned()
                .unwrap_or_else(|| serde_json::json!({})))
        }

        "set" => {
            let before = dispatch_backend_rpc(app, "app.bootstrap", serde_json::json!({}))
                .ok()
                .and_then(|v| v.get("settings").cloned())
                .unwrap_or_else(|| serde_json::json!({}));
            let res = dispatch_backend_rpc(app, "settings.update", params.clone())?;
            shared.record_change("set", client, before, res.clone());
            Ok(res)
        }

        "theme" => {
            let before = dispatch_backend_rpc(app, "app.bootstrap", serde_json::json!({}))
                .ok()
                .map(|b| {
                    serde_json::json!({
                        "dark": b.get("dark").cloned(),
                        "accent": b.get("accent").cloned(),
                    })
                })
                .unwrap_or_else(|| serde_json::json!({}));
            if params.as_object().is_some_and(|m| !m.is_empty()) {
                let res = dispatch_backend_rpc(app, "appearance.set", params.clone())?;
                shared.record_change("theme", client, before, res.clone());
                Ok(res)
            } else {
                Ok(before)
            }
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
                let _ = dispatch_backend_rpc(app, "settings.update", rec.before.clone());
            } else if rec.method == "theme" {
                let _ = dispatch_backend_rpc(app, "appearance.set", rec.before.clone());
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
}
