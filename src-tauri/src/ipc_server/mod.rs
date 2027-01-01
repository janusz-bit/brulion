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

use std::time::Duration;

use brulion_qtjson::{Object as QtObject, Value as QtValue, parse as parse_qt_json};

mod app_message;
mod bridge;
mod commands;
mod dispatch;
mod dispatch_chat;
mod dispatch_extensions;
#[cfg(any(windows, test, feature = "e2e"))]
pub(crate) mod loopback;
mod params;
mod pool_reset;
mod pump;
mod runtime;
mod settings;
mod transport;
#[cfg(any(windows, test))]
pub(crate) mod windows_pipe;

#[cfg(test)]
mod tests;

#[cfg(any(desktop, test))]
pub(crate) use self::bridge::backend_may_be_locked;
pub use self::bridge::{MethodFailure, merge_window_state, screenshot_file, ui_timeout};
pub(crate) use self::bridge::{
    app_dispatch_back, app_dispatch_backend_rpc, app_dispatch_navigate, app_dispatch_open,
    app_dispatch_run_command, app_dispatch_toast, backend_is_locked, collect_palette_commands,
};
// Re-export Tauri commands via glob so `#[tauri::command]` macro-generated `__cmd__*` and
// `__tauri_command_name_*` items remain visible to `tauri::generate_handler!` in `lib.rs`.
pub use self::commands::*;
#[cfg(any(
    all(unix, not(any(target_os = "android", target_os = "ios"))),
    windows,
    test,
    feature = "e2e"
))]
pub(crate) use self::dispatch_extensions::record_approved_ephemeral_load;
pub use self::params::{
    ParsedNavigate, ParsedOpenParams, format_commands_response, is_ui_only_command,
    map_view_to_destination, parse_ipc_image_command, parse_navigate_params, parse_open_params,
    parse_theme_tokens, resolve_command_id,
};
#[cfg(test)]
pub(crate) use self::pump::ControlPump;
#[cfg(any(windows, feature = "e2e"))]
pub(crate) use self::runtime::IpcShared;
pub use self::runtime::{
    IpcRuntime, IpcStatusDto, IpcUiReplyPayload, IpcUiRequestPayload, UiLiveState, compute_keys,
    compute_keys_from_env,
};
pub use self::settings::{canonical_setting_key, format_settings_response, parse_set_params};
#[cfg(any(windows, test, feature = "e2e"))]
pub(crate) use self::transport::ControlTransport;
pub use self::transport::LOOPBACK_SHARE_SCHEME;
#[cfg(any(windows, test))]
pub(crate) use self::transport::LoopbackShareControl;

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
