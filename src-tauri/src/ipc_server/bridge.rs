//! App dispatch helpers, window round-trip bridge types, screenshots, state, and App Lock guards.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use brulion_app_shell::{ShellEvent, ToastTone};
use brulion_ipc::protocol::control_error;
use tauri::{AppHandle, Emitter, Manager, Runtime};

use crate::backend::AppBackend;
use crate::rpc::SHELL_EVENT;
use crate::tray::reveal_main_window;

use super::app_message::emit_kept_action;
use super::params::{
    ParsedNavigate, extension_palette_entries, format_commands_response, is_ui_only_command,
    map_rpc_error, parse_ipc_image_command, parse_navigate_params, resolve_command_id,
};
use super::pump::RevertPlan;
use super::runtime::{IpcRuntime, IpcShared, IpcUiReplyPayload, IpcUiRequestPayload};
use super::{
    DOCS_COMMAND, IPC_ACTION_EVENT, IPC_UI_REQUEST_EVENT, UI_DOCS_METHOD, UI_SETTLE_METHOD,
};

// ---------------------------------------------------------------------------
// Remote Control Method Dispatcher (all ~50 `brulion-ipc` control methods)
// ---------------------------------------------------------------------------

pub(super) fn dispatch_backend_rpc<R: Runtime>(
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
        !matches!(
            id,
            "vault-copy-image"
                | "vault-reveal-image"
                | "vault-reveal-path"
                | "vault-open-external-file"
        )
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
    pub(super) fn new(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.to_owned(),
            message: message.into(),
            details: serde_json::Value::Null,
        }
    }

    pub(super) fn with_details(mut self, details: serde_json::Value) -> Self {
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
pub(super) enum UiThen {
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
pub(super) struct UiCall {
    pub(super) method: &'static str,
    pub(super) params: serde_json::Value,
    /// How long the window has to answer.
    pub(super) timeout: Duration,
    pub(super) then: UiThen,
}

/// What a control request leads to: its answer at once, an `events` long-poll, a multi-step UI
/// `revert`, a long-poll `chatLive`, a `chatWait` for the end of a conversation's turn, or a
/// request for the window.
#[derive(Debug)]
pub(super) enum Dispatched {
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
pub(super) fn emit_ui_request<R: Runtime>(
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
pub(super) fn window_params<R: Runtime>(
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
pub(super) fn write_screenshot(path: &Path, png: &[u8]) -> Result<(), MethodFailure> {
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
pub(super) fn take_screenshot<R: Runtime>(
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
pub(super) fn finish_ui_call<R: Runtime>(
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
pub(super) fn state_base<R: Runtime>(app: &AppHandle<R>, shared: &IpcShared) -> serde_json::Value {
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
pub(super) fn state_told(mut state: serde_json::Value, locked: bool) -> serde_json::Value {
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

pub(super) fn method_allowed_when_locked(method: &str) -> bool {
    matches!(method, "hello" | "state" | "quit")
}

pub(super) fn locked_failure() -> MethodFailure {
    MethodFailure::new(
        "locked",
        "Brulion is locked; unlock the app before invoking IPC commands",
    )
}

/// The command a `command` request names, as it was written.
pub(super) fn command_id(params: &serde_json::Value) -> &str {
    params
        .get("id")
        .or_else(|| params.get("command"))
        .and_then(serde_json::Value::as_str)
        .map_or("", str::trim)
}
