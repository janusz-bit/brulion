//! Remote control controller (`src/app/shell/remotecontrol.{h,cpp}`, docs/CLI.md "Remote
//! control"): drives the running app over an abstract [`ControlTransport`] (independent of
//! `brulion-ipc` until wired) and in-process via [`RemoteControl::dispatch`].
//!
//! Covers:
//! - Protocol v1 request/response envelopes, error codes, and per-method scope checks
//!   ([`GrantScope::Full`], [`GrantScope::Chat`], [`GrantScope::Hook`], [`GrantScope::Share`]);
//! - Socket activation rules (forced `--remote-control`, `devtools/remoteControl` setting, and
//!   active socket grants);
//! - Stable opaque UI item handles (`"h1"`, `"h2"`, ...) with `stale_handle` vs `not_found`,
//!   password/secret field redaction, topmost-first selector matching, and off-screen checks;
//! - 5-step `open(target)` resolution (automation URI, item reference, date/period, exact or
//!   case-insensitive vault page/link, fallback);
//! - Serialized gesture [`InputQueue`] (one gesture at a time, client disconnect cancellation,
//!   settled-window gating);
//! - Polled `waitFor` queue (`route`, `view`, item selector, `gone`, `idle`, `timeoutMs`);
//! - Bounded [`EventBuffer`] (`MAX_EVENTS = 500`, recorded only while listening) with long-poll
//!   `events(since, waitMs)`;
//! - Live changes (`eval`, `extensions`, `load`, `unload`, `reload`, `console`, `settings`, `set`,
//!   `theme`, `contributions`, `inspect`, `setProperty`, `changes`, `revert`) attributed to
//!   `"live:<client>"`;
//! - AI chat dispatch (`chats`, `chatRead`, `chatStart`, `chatSend`, `chatWait`, `chatStop`,
//!   `chatPartners`, `chatLive`, `chatAnswer`, `chatNotify`, `chatSchedule*`, `chatRequestSecret`)
//!   and webhook dispatch (`chatHook`, strictly `GrantScope::Hook` only, body cut via
//!   [`brulion_webhook`]);
//! - In-process `dispatch()` (no `quit`, inline base64 PNG `screenshot` bounded by
//!   [`brulion_acp::MAX_APP_PNG_BYTES`]).

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::fmt;
use std::rc::Rc;
use std::sync::Arc;

use brulion_acp::MAX_APP_PNG_BYTES;
use brulion_automation::is_automation_uri;
use brulion_dates::{Now, TimeZone, Weekday, parse_iso_date, parse_natural_date, ui_locale_or};
use brulion_host::Clock;
use brulion_notebook::itemref::parse_item_ref;
use brulion_periodic::{Period, date_from_name, default_file_format};
use brulion_qt::base64;
use brulion_qtjson::{JsonFormat, Object, Value, parse, to_json};
use brulion_util::paths;
use brulion_util::unicode::to_lower;
use brulion_webhook::{Body as HookBody, BodyKind, MAX_TEXT_BYTES, cut_utf8, kind_from_name};
use jiff::civil::{Date, DateTime};

use crate::navigation::{ROUTE_VIEWS, Route, normalize_route, same_route};

/// Remote control protocol version (`hello.protocol`).
pub const CONTROL_PROTOCOL_VERSION: i32 = 1;
/// Device setting key controlling open remote-control access.
pub const REMOTE_CONTROL_SETTING_KEY: &str = "devtools/remoteControl";
/// Maximum events kept in the remote-control ring buffer.
pub const MAX_EVENTS: usize = 500;
/// Maximum recent toasts kept in `state().lastToasts`.
pub const MAX_LAST_TOASTS: usize = 10;
/// Default quiet window (ms) after the last frame before considering the UI settled.
pub const SETTLE_QUIET_MS: u64 = 100;
/// Maximum wait (ms) for a window to settle before running input anyway.
pub const SETTLE_MAX_MS: u64 = 2_000;
/// Default `waitFor` timeout (ms).
pub const DEFAULT_WAIT_TIMEOUT_MS: u64 = 5_000;
/// Maximum `waitFor` / `events` long-poll timeout (ms).
pub const MAX_WAIT_TIMEOUT_MS: u64 = 60_000;

/// Stable remote-control protocol error codes (`src/ipc/controlprotocol.h`).
pub mod error_code {
    pub const PARSE_ERROR: &str = "parse_error";
    pub const INVALID_REQUEST: &str = "invalid_request";
    pub const UNKNOWN_METHOD: &str = "unknown_method";
    pub const BAD_PARAMS: &str = "bad_params";
    pub const NOT_READY: &str = "not_ready";
    pub const NOT_FOUND: &str = "not_found";
    pub const STALE_HANDLE: &str = "stale_handle";
    pub const OFF_SCREEN: &str = "off_screen";
    pub const AMBIGUOUS: &str = "ambiguous_ref";
    pub const REFUSED: &str = "refused";
    pub const TIMEOUT: &str = "timeout";
    pub const FAILED: &str = "failed";
    pub const BUSY: &str = "busy";
    pub const UNAUTHORIZED: &str = "unauthorized";
}

/// Scope of a grant token.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GrantScope {
    /// Full remote control (everything except `chatHook`).
    Full,
    /// Chat-only grant (`hello` + chat methods).
    Chat,
    /// Webhook server grant (`hello` + `chatHook` ONLY).
    Hook,
    /// Agent-sharing grant (`hello` + methods needed for remote device chat steering).
    Share,
}

/// Static specification of one control protocol method.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MethodSpec {
    pub name: &'static str,
    pub chat: bool,
    pub hook: bool,
    pub share: bool,
}

/// All remote-control methods and their scope flags.
pub const CONTROL_METHODS: &[MethodSpec] = &[
    MethodSpec {
        name: "hello",
        chat: true,
        hook: true,
        share: true,
    },
    MethodSpec {
        name: "state",
        chat: false,
        hook: false,
        share: false,
    },
    MethodSpec {
        name: "navigate",
        chat: false,
        hook: false,
        share: false,
    },
    MethodSpec {
        name: "open",
        chat: false,
        hook: false,
        share: false,
    },
    MethodSpec {
        name: "commands",
        chat: false,
        hook: false,
        share: false,
    },
    MethodSpec {
        name: "command",
        chat: false,
        hook: false,
        share: false,
    },
    MethodSpec {
        name: "capture",
        chat: false,
        hook: false,
        share: false,
    },
    MethodSpec {
        name: "screenshot",
        chat: false,
        hook: false,
        share: false,
    },
    MethodSpec {
        name: "find",
        chat: false,
        hook: false,
        share: false,
    },
    MethodSpec {
        name: "click",
        chat: false,
        hook: false,
        share: false,
    },
    MethodSpec {
        name: "longPress",
        chat: false,
        hook: false,
        share: false,
    },
    MethodSpec {
        name: "doubleClick",
        chat: false,
        hook: false,
        share: false,
    },
    MethodSpec {
        name: "scroll",
        chat: false,
        hook: false,
        share: false,
    },
    MethodSpec {
        name: "drag",
        chat: false,
        hook: false,
        share: false,
    },
    MethodSpec {
        name: "type",
        chat: false,
        hook: false,
        share: false,
    },
    MethodSpec {
        name: "key",
        chat: false,
        hook: false,
        share: false,
    },
    MethodSpec {
        name: "waitFor",
        chat: false,
        hook: false,
        share: false,
    },
    MethodSpec {
        name: "quit",
        chat: false,
        hook: false,
        share: false,
    },
    MethodSpec {
        name: "eval",
        chat: false,
        hook: false,
        share: false,
    },
    MethodSpec {
        name: "extensions",
        chat: false,
        hook: false,
        share: false,
    },
    MethodSpec {
        name: "load",
        chat: false,
        hook: false,
        share: false,
    },
    MethodSpec {
        name: "unload",
        chat: false,
        hook: false,
        share: false,
    },
    MethodSpec {
        name: "reload",
        chat: false,
        hook: false,
        share: false,
    },
    MethodSpec {
        name: "console",
        chat: false,
        hook: false,
        share: false,
    },
    MethodSpec {
        name: "settings",
        chat: false,
        hook: false,
        share: false,
    },
    MethodSpec {
        name: "set",
        chat: false,
        hook: false,
        share: false,
    },
    MethodSpec {
        name: "theme",
        chat: false,
        hook: false,
        share: false,
    },
    MethodSpec {
        name: "contributions",
        chat: false,
        hook: false,
        share: false,
    },
    MethodSpec {
        name: "inspect",
        chat: false,
        hook: false,
        share: false,
    },
    MethodSpec {
        name: "setProperty",
        chat: false,
        hook: false,
        share: false,
    },
    MethodSpec {
        name: "events",
        chat: false,
        hook: false,
        share: false,
    },
    MethodSpec {
        name: "changes",
        chat: false,
        hook: false,
        share: false,
    },
    MethodSpec {
        name: "revert",
        chat: false,
        hook: false,
        share: false,
    },
    MethodSpec {
        name: "chats",
        chat: true,
        hook: false,
        share: true,
    },
    MethodSpec {
        name: "chatRead",
        chat: true,
        hook: false,
        share: true,
    },
    MethodSpec {
        name: "chatStart",
        chat: true,
        hook: false,
        share: true,
    },
    MethodSpec {
        name: "chatSend",
        chat: true,
        hook: false,
        share: true,
    },
    MethodSpec {
        name: "chatWait",
        chat: true,
        hook: false,
        share: true,
    },
    MethodSpec {
        name: "chatStop",
        chat: true,
        hook: false,
        share: true,
    },
    MethodSpec {
        name: "chatPartners",
        chat: true,
        hook: false,
        share: true,
    },
    MethodSpec {
        name: "chatLive",
        chat: false,
        hook: false,
        share: true,
    },
    MethodSpec {
        name: "chatAnswer",
        chat: false,
        hook: false,
        share: true,
    },
    MethodSpec {
        name: "chatNotify",
        chat: true,
        hook: false,
        share: false,
    },
    MethodSpec {
        name: "chatScheduleList",
        chat: true,
        hook: false,
        share: false,
    },
    MethodSpec {
        name: "chatScheduleSave",
        chat: true,
        hook: false,
        share: false,
    },
    MethodSpec {
        name: "chatScheduleDelete",
        chat: true,
        hook: false,
        share: false,
    },
    MethodSpec {
        name: "chatScheduleRun",
        chat: true,
        hook: false,
        share: false,
    },
    MethodSpec {
        name: "chatRequestSecret",
        chat: true,
        hook: false,
        share: true,
    },
    MethodSpec {
        name: "chatHook",
        chat: false,
        hook: true,
        share: false,
    },
];

/// Look up a method specification by name.
pub fn find_method(name: &str) -> Option<&'static MethodSpec> {
    CONTROL_METHODS.iter().find(|m| m.name == name)
}

/// Whether `method` is a chat method delegated to the host's chat handler.
pub fn is_chat_method(method: &str) -> bool {
    matches!(
        method,
        "chats"
            | "chatRead"
            | "chatStart"
            | "chatSend"
            | "chatWait"
            | "chatStop"
            | "chatPartners"
            | "chatLive"
            | "chatAnswer"
            | "chatNotify"
            | "chatScheduleList"
            | "chatScheduleSave"
            | "chatScheduleDelete"
            | "chatScheduleRun"
            | "chatRequestSecret"
    )
}

/// Whether `method` is permitted under `scope`.
pub fn method_allowed_for_scope(method: &str, scope: GrantScope) -> bool {
    let Some(spec) = find_method(method) else {
        return false;
    };
    if method == "hello" {
        return true;
    }
    match scope {
        GrantScope::Hook => spec.hook,
        GrantScope::Share => spec.share,
        GrantScope::Chat => !spec.hook && spec.chat,
        GrantScope::Full => !spec.hook,
    }
}

/// Incoming remote-control request (`ipc::ControlRequest`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ControlRequest {
    pub id: Value,
    pub method: String,
    pub params: Object,
    pub client: String,
    pub granted: bool,
    pub grant: String,
    pub scope: Option<GrantScope>,
    /// True when invoked in-process via [`RemoteControl::dispatch`].
    pub in_process: bool,
}

impl ControlRequest {
    pub fn effective_scope(&self) -> GrantScope {
        self.scope.unwrap_or(GrantScope::Full)
    }

    pub fn is_hook_only(&self) -> bool {
        self.scope == Some(GrantScope::Hook)
    }

    pub fn is_share_only(&self) -> bool {
        self.scope == Some(GrantScope::Share)
    }

    pub fn is_chat_only(&self) -> bool {
        self.scope == Some(GrantScope::Chat)
    }
}

/// Error payload for a failed remote-control request.
#[derive(Debug, Clone, PartialEq)]
pub struct ControlErrorPayload {
    pub code: String,
    pub message: String,
    pub details: Object,
}

/// Response to a remote-control request.
#[derive(Debug, Clone, PartialEq)]
pub enum ControlResponse {
    Ok(Object),
    Err(ControlErrorPayload),
}

impl ControlResponse {
    pub fn ok(result: Object) -> Self {
        Self::Ok(result)
    }

    pub fn err(code: &str, message: impl Into<String>) -> Self {
        Self::Err(ControlErrorPayload {
            code: code.to_owned(),
            message: message.into(),
            details: Object::new(),
        })
    }

    pub fn err_with_details(code: &str, message: impl Into<String>, details: Object) -> Self {
        Self::Err(ControlErrorPayload {
            code: code.to_owned(),
            message: message.into(),
            details,
        })
    }

    pub fn is_ok(&self) -> bool {
        matches!(self, Self::Ok(_))
    }

    pub fn result(&self) -> Option<&Object> {
        match self {
            Self::Ok(o) => Some(o),
            Self::Err(_) => None,
        }
    }

    pub fn error(&self) -> Option<&ControlErrorPayload> {
        match self {
            Self::Ok(_) => None,
            Self::Err(e) => Some(e),
        }
    }
}

/// Parse one JSON-lines request (`{"id": ..., "method": "...", "params": {...}}`).
pub fn parse_request_line(line: &[u8]) -> Result<ControlRequest, (Value, ControlErrorPayload)> {
    let parsed = parse(line).map_err(|e| {
        (
            Value::Null,
            ControlErrorPayload {
                code: error_code::PARSE_ERROR.to_owned(),
                message: e.error_string().to_owned(),
                details: Object::new(),
            },
        )
    })?;
    let Some(obj) = parsed.as_object() else {
        return Err((
            Value::Null,
            ControlErrorPayload {
                code: error_code::INVALID_REQUEST.to_owned(),
                message: "Request must be a JSON object".to_owned(),
                details: Object::new(),
            },
        ));
    };
    let id = obj.get("id").cloned().unwrap_or(Value::Null);
    if !matches!(
        id,
        Value::Integer(_) | Value::Double(_) | Value::String(_) | Value::Null
    ) {
        return Err((
            Value::Null,
            ControlErrorPayload {
                code: error_code::INVALID_REQUEST.to_owned(),
                message: "Request id must be a number or string".to_owned(),
                details: Object::new(),
            },
        ));
    }
    let method = obj.value("method").to_qstring();
    if method.is_empty() {
        return Err((
            id,
            ControlErrorPayload {
                code: error_code::INVALID_REQUEST.to_owned(),
                message: "Missing method".to_owned(),
                details: Object::new(),
            },
        ));
    }
    let params = match obj.get("params") {
        None | Some(Value::Undefined) | Some(Value::Null) => Object::new(),
        Some(Value::Object(o)) => o.clone(),
        Some(_) => {
            return Err((
                id,
                ControlErrorPayload {
                    code: error_code::INVALID_REQUEST.to_owned(),
                    message: "params must be a JSON object".to_owned(),
                    details: Object::new(),
                },
            ));
        }
    };
    Ok(ControlRequest {
        id,
        method,
        params,
        ..ControlRequest::default()
    })
}

/// Encode a [`ControlResponse`] as a compact JSON line (without trailing newline).
pub fn encode_response_line(id: &Value, response: &ControlResponse) -> Vec<u8> {
    let mut root = Object::new();
    root.insert(
        "id",
        if id.is_undefined() {
            Value::Null
        } else {
            id.clone()
        },
    );
    match response {
        ControlResponse::Ok(result) => {
            root.insert("ok", true);
            root.insert("result", Value::Object(result.clone()));
        }
        ControlResponse::Err(err) => {
            root.insert("ok", false);
            let mut e = Object::new();
            e.insert("code", err.code.clone());
            e.insert("message", err.message.clone());
            if !err.details.is_empty() {
                e.insert("details", Value::Object(err.details.clone()));
            }
            root.insert("error", Value::Object(e));
        }
    }
    to_json(&Value::Object(root), JsonFormat::Compact).into_bytes()
}

type ReplyCallback = Box<dyn FnOnce(ControlResponse)>;

/// Reply sink for async or sync remote-control commands.
pub struct ControlReply {
    connected: Box<dyn Fn() -> bool>,
    respond: Rc<RefCell<Option<ReplyCallback>>>,
}

impl fmt::Debug for ControlReply {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ControlReply")
            .field("connected", &(self.connected)())
            .field("pending", &self.respond.borrow().is_some())
            .finish()
    }
}

impl ControlReply {
    pub fn new(
        connected: impl Fn() -> bool + 'static,
        respond: impl FnOnce(ControlResponse) + 'static,
    ) -> Self {
        Self {
            connected: Box::new(connected),
            respond: Rc::new(RefCell::new(Some(Box::new(respond)))),
        }
    }

    /// Convenience helper for synchronous callers / tests that capture the response in a cell.
    pub fn capture() -> (Self, Rc<RefCell<Option<ControlResponse>>>) {
        let slot: Rc<RefCell<Option<ControlResponse>>> = Rc::new(RefCell::new(None));
        let out = Rc::clone(&slot);
        let reply = Self::new(
            || true,
            move |resp| {
                *slot.borrow_mut() = Some(resp);
            },
        );
        (reply, out)
    }

    pub fn connected(&self) -> bool {
        (self.connected)()
    }

    pub fn send(&self, response: ControlResponse) {
        if let Some(cb) = self.respond.borrow_mut().take() {
            cb(response);
        }
    }

    pub fn ok(&self, result: Object) {
        self.send(ControlResponse::ok(result));
    }

    pub fn fail(&self, code: &str, message: impl Into<String>) {
        self.send(ControlResponse::err(code, message));
    }

    pub fn fail_details(&self, code: &str, message: impl Into<String>, details: Object) {
        self.send(ControlResponse::err_with_details(code, message, details));
    }
}

/// Narrow IPC transport trait so `brulion-app-services` stays independent of `brulion-ipc`.
pub trait ControlTransport: fmt::Debug {
    /// Start listening on `key` (returning `Ok(socket_path)` or `Err(message)`).
    fn listen(&mut self, key: &str) -> Result<String, String>;
    /// Stop listening and close connections.
    fn close(&mut self);
    fn is_listening(&self) -> bool;
    fn socket_path(&self) -> String;
    /// Whether non-granted (open) connections from this user are accepted.
    fn set_open(&mut self, open: bool);
    fn is_open(&self) -> bool;
    /// Register a socket grant token with its client label and scope.
    fn add_grant(&mut self, token: &str, client: &str, scope: GrantScope);
    /// Remove a socket grant token and drop its connections.
    fn remove_grant(&mut self, token: &str);
}

/// In-memory [`ControlTransport`] double for unit tests and headless/WASM hosts.
#[derive(Debug, Default)]
pub struct FakeControlTransport {
    pub listening: bool,
    pub open: bool,
    pub socket_path: String,
    pub fail_listen: Option<String>,
    pub grants: HashMap<String, (String, GrantScope)>,
    pub revoked: Vec<String>,
}

impl FakeControlTransport {
    pub fn new() -> Self {
        Self::default()
    }
}

impl ControlTransport for FakeControlTransport {
    fn listen(&mut self, key: &str) -> Result<String, String> {
        if let Some(err) = self.fail_listen.clone() {
            return Err(err);
        }
        self.listening = true;
        self.socket_path = format!("{key}.sock");
        Ok(self.socket_path.clone())
    }

    fn close(&mut self) {
        self.listening = false;
        self.socket_path.clear();
    }

    fn is_listening(&self) -> bool {
        self.listening
    }

    fn socket_path(&self) -> String {
        self.socket_path.clone()
    }

    fn set_open(&mut self, open: bool) {
        self.open = open;
    }

    fn is_open(&self) -> bool {
        self.open
    }

    fn add_grant(&mut self, token: &str, client: &str, scope: GrantScope) {
        self.grants
            .insert(token.to_owned(), (client.to_owned(), scope));
    }

    fn remove_grant(&mut self, token: &str) {
        self.grants.remove(token);
        self.revoked.push(token.to_owned());
    }
}

/// Opaque UI node identifier used by [`HandleTable`] and [`RemoteControlHost`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct UiItemId(pub u64);

/// Bounding box of a UI node in logical window pixels.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct UiRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl UiRect {
    pub fn center(self) -> (f64, f64) {
        (self.x + self.width / 2.0, self.y + self.height / 2.0)
    }

    pub fn is_empty(self) -> bool {
        self.width <= 0.0 || self.height <= 0.0
    }
}

/// UI-free representation of one widget/item in the active window (Tauri DOM or QML tree).
#[derive(Debug, Clone, PartialEq)]
pub struct UiNode {
    pub id: UiItemId,
    pub item_type: String,
    pub object_name: String,
    pub text: String,
    pub placeholder: String,
    pub visible: bool,
    pub enabled: bool,
    pub focused: bool,
    /// Password / secret input field: `text` is NEVER returned or matched by `find`/`inspect`.
    pub secret: bool,
    /// On-screen after scrolling (when `false`, targeting fails with `off_screen`).
    pub on_screen: bool,
    pub rect: UiRect,
    pub parent: Option<UiItemId>,
    pub children: Vec<UiItemId>,
    pub properties: Object,
}

impl Default for UiNode {
    fn default() -> Self {
        Self {
            id: UiItemId(0),
            item_type: String::new(),
            object_name: String::new(),
            text: String::new(),
            placeholder: String::new(),
            visible: true,
            enabled: true,
            focused: false,
            secret: false,
            on_screen: true,
            rect: UiRect::default(),
            parent: None,
            children: Vec::new(),
            properties: Object::new(),
        }
    }
}

/// Window metrics reported in `state().window`.
#[derive(Debug, Clone, PartialEq)]
pub struct WindowSnapshot {
    pub width: i32,
    pub height: i32,
    pub visible: bool,
    pub active: bool,
    pub device_pixel_ratio: f64,
    pub open_popups: Vec<(String, String)>,
    pub focused_item: Option<UiItemId>,
    pub editing: Option<Object>,
    pub transition_running: bool,
}

impl Default for WindowSnapshot {
    fn default() -> Self {
        Self {
            width: 1280,
            height: 800,
            visible: true,
            active: true,
            device_pixel_ratio: 1.0,
            open_popups: Vec::new(),
            focused_item: None,
            editing: None,
            transition_running: false,
        }
    }
}

/// Captured window PNG image returned by [`RemoteControlHost::capture_screenshot`].
#[derive(Debug, Clone, PartialEq)]
pub struct CapturedPng {
    pub png_bytes: Vec<u8>,
    pub width: i32,
    pub height: i32,
    pub device_pixel_ratio: f64,
}

/// Result of a webhook execution (`chatHook`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct HookOutcome {
    pub status: String,
    pub conversation: String,
    pub retry_after_ms: i64,
}

/// Parsed pointer/keyboard gesture handed to [`RemoteControlHost::perform_gesture`].
#[derive(Debug, Clone, PartialEq)]
pub enum UiGesture {
    Click {
        x: f64,
        y: f64,
        button: String,
        modifiers: Vec<String>,
    },
    DoubleClick {
        x: f64,
        y: f64,
    },
    LongPress {
        x: f64,
        y: f64,
        duration_ms: i32,
    },
    Scroll {
        x: f64,
        y: f64,
        dx: f64,
        dy: f64,
    },
    Drag {
        from_x: f64,
        from_y: f64,
        to_x: f64,
        to_y: f64,
        duration_ms: i32,
    },
    TypeText {
        text: String,
    },
    KeyPress {
        key: String,
        modifiers: Vec<String>,
    },
}

/// Stable handle table mapping opaque [`UiItemId`]s ↔ `"h<n>"` strings.
#[derive(Debug)]
pub struct HandleTable {
    next: u64,
    by_id: HashMap<UiItemId, u64>,
    by_num: HashMap<u64, UiItemId>,
}

impl Default for HandleTable {
    fn default() -> Self {
        Self::new()
    }
}

/// Result of looking up a `"h<n>"` handle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HandleLookup {
    Alive(UiItemId),
    Stale,
    NotFound,
}

impl HandleTable {
    pub fn new() -> Self {
        Self {
            next: 1,
            by_id: HashMap::new(),
            by_num: HashMap::new(),
        }
    }

    pub fn handle_for(&mut self, id: UiItemId) -> String {
        if let Some(&n) = self.by_id.get(&id) {
            return format!("h{n}");
        }
        let n = self.next;
        self.next += 1;
        self.by_id.insert(id, n);
        self.by_num.insert(n, id);
        format!("h{n}")
    }

    pub fn lookup(&self, handle: &str, is_alive: impl Fn(UiItemId) -> bool) -> HandleLookup {
        let Some(rest) = handle.strip_prefix('h') else {
            return HandleLookup::NotFound;
        };
        let Ok(num) = rest.parse::<u64>() else {
            return HandleLookup::NotFound;
        };
        let Some(&id) = self.by_num.get(&num) else {
            return HandleLookup::NotFound;
        };
        if is_alive(id) {
            HandleLookup::Alive(id)
        } else {
            HandleLookup::Stale
        }
    }
}

/// Resolved target for `click` / `doubleClick` / `longPress` / `scroll` / `drag`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ResolvedTarget {
    Point(f64, f64),
    Item(UiItemId),
}

/// Remote control status snapshot reported to `AppController::remoteControl`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RemoteControlInfo {
    pub available: bool,
    pub setting: bool,
    pub active: bool,
    pub forced: bool,
    pub socket: String,
    pub error: String,
}

/// Configuration options for [`RemoteControl`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RemoteControlOptions {
    /// Control socket key (`""` = in-process dispatch only, e.g. Android/WASM).
    pub key: String,
    /// `--remote-control` flag: always open regardless of `devtools/remoteControl`.
    pub forced: bool,
}

/// Narrow host interface bridging [`RemoteControl`] to the app, UI tree, scripting, and chat.
pub trait RemoteControlHost {
    fn version(&self) -> String;
    fn platform(&self) -> String;
    fn language(&self) -> String;
    fn app_status(&self) -> String;
    fn workspace_ready(&self) -> bool;
    fn workspace_open(&self) -> bool;
    fn workspace_indexing(&self) -> bool;
    fn vault_root(&self) -> String;
    fn vault_name(&self) -> String;
    fn in_docs_vault(&self) -> bool;
    fn current_route(&self) -> Route;
    fn side_panel_route(&self) -> Route;
    fn side_panel_visible(&self) -> bool;
    fn can_go_back(&self) -> bool;
    fn remote_control_setting(&self) -> bool;
    fn theme_dark(&self) -> bool;
    fn theme_mode(&self) -> String;
    fn touch_ui(&self) -> bool;
    fn appearance(&self) -> Option<Object> {
        None
    }
    fn sync_conflicts(&self) -> i32 {
        0
    }
    fn page_conflicts(&self) -> Vec<String> {
        Vec::new()
    }
    fn all_editors_saved(&self) -> bool {
        true
    }

    fn report_remote_control_info(&mut self, info: RemoteControlInfo);
    fn navigate(&mut self, route: &Route, side: bool);
    fn request_quit(&mut self);

    // ---- Open / command / capture
    fn open_automation_uri(&mut self, uri: &str) -> Result<Object, (String, String)>;
    fn open_item_ref(&mut self, raw_ref: &str) -> Result<Object, (String, String)>;
    fn open_date(&mut self, date: Date) -> Result<Object, (String, String)>;
    fn open_period(&mut self, period: &str) -> Result<Object, (String, String)>;
    fn open_page_or_link(&mut self, target: &str) -> Result<Object, (String, String)>;
    fn commands(&self) -> Vec<Value>;
    fn run_command(&mut self, id: &str) -> Result<Object, (String, String)>;
    fn capture(&mut self, text: &str, as_task: bool) -> Result<Object, (String, String)>;

    // ---- Window / UI tree / input / screenshot
    fn window(&self) -> Option<WindowSnapshot>;
    fn prepare_input(&mut self);
    fn ui_nodes(&self) -> Vec<UiNode>;
    fn scroll_into_view(&mut self, id: UiItemId) -> bool;
    fn perform_gesture(&mut self, gesture: UiGesture) -> Result<(), (String, String)>;
    fn capture_screenshot(&mut self) -> Result<CapturedPng, (String, String)>;
    fn save_screenshot_file(
        &mut self,
        png: &CapturedPng,
        requested_path: &str,
    ) -> Result<String, (String, String)>;

    // ---- Live changes & scripting
    fn eval_script(&mut self, code: &str) -> Result<Object, (String, String)>;
    fn extension_list(&self) -> Object;
    fn load_live(&mut self, who: &str, params: &Object) -> Result<Object, (String, String)>;
    fn unload_live(&mut self, params: &Object) -> Result<Object, (String, String)>;
    fn reload_extensions(&mut self) -> Vec<Value>;
    fn console_lines(&self, limit: usize) -> Object;
    fn settings_list(&self) -> Vec<Value>;
    fn set_setting(
        &mut self,
        who: &str,
        key: &str,
        value: &Value,
    ) -> Result<Object, (String, String)>;
    fn set_theme(&mut self, who: &str, params: &Object) -> Result<Object, (String, String)>;
    fn contributions(&self, slot: &str) -> Result<Object, (String, String)>;
    fn set_item_property(
        &mut self,
        who: &str,
        id: UiItemId,
        property: &str,
        value: &Value,
    ) -> Result<Object, (String, String)>;
    fn live_changes(&self) -> (Vec<Value>, Vec<Value>, i32);
    fn revert_live(&mut self, who: &str) -> (i32, Vec<Value>);

    // ---- Chat & webhooks
    fn handle_chat(&mut self, request: &ControlRequest, reply: ControlReply);
    fn run_hook(&mut self, token: &str, body: HookBody) -> HookOutcome;
}

#[derive(Debug, Clone)]
struct LocalGrant {
    client: String,
    scope: GrantScope,
}

#[derive(Debug, Clone)]
struct ToastRecord {
    text: String,
    kind: String,
    at: DateTime,
}

#[derive(Debug, Clone)]
struct RecordedEvent {
    id: i64,
    data: Object,
}

struct EventWait {
    since: i64,
    deadline_ms: u64,
    reply: ControlReply,
}

struct WaitSpec {
    route: Option<Route>,
    view: String,
    selector: Option<Object>,
    gone: bool,
    idle: bool,
    started_ms: u64,
    deadline_ms: u64,
    reply: ControlReply,
}

struct QueuedInput {
    reply: ControlReply,
    action: PendingInputAction,
}

#[derive(Debug, Clone)]
enum PendingInputAction {
    Pointer {
        method: String,
        params: Object,
    },
    Drag {
        params: Object,
    },
    TypeText {
        text: String,
    },
    KeyPress {
        key: String,
        modifiers: Vec<String>,
    },
    Screenshot {
        requested_path: String,
        inline_data: bool,
    },
}

fn generate_token() -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut raw = [0u8; 32];
    getrandom::fill(&mut raw).expect("system random generator failed");
    let mut out = String::with_capacity(64);
    for b in raw {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

fn format_dt_space(dt: DateTime) -> String {
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        dt.year(),
        dt.month(),
        dt.day(),
        dt.hour(),
        dt.minute(),
        dt.second(),
    )
}

fn format_dt_iso(dt: DateTime) -> String {
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
        dt.year(),
        dt.month(),
        dt.day(),
        dt.hour(),
        dt.minute(),
        dt.second(),
    )
}

fn parse_modifiers(value: &Value) -> Vec<String> {
    if let Some(s) = value.as_str() {
        return s
            .split('+')
            .map(str::trim)
            .filter(|m| !m.is_empty())
            .map(to_lower)
            .collect();
    }
    if let Some(arr) = value.as_array() {
        return arr
            .iter()
            .filter_map(|v| v.as_str())
            .map(str::trim)
            .filter(|m| !m.is_empty())
            .map(to_lower)
            .collect();
    }
    Vec::new()
}

/// Client attribution string `"live:<client>"` (`"live:agent"` when unnamed).
pub fn client_who(request: &ControlRequest) -> String {
    let name = request.client.trim();
    if name.is_empty() {
        "live:agent".to_owned()
    } else {
        format!("live:{name}")
    }
}

/// Remote control controller (`src/app/shell/remotecontrol.h`).
pub struct RemoteControl {
    options: RemoteControlOptions,
    transport: Rc<RefCell<dyn ControlTransport>>,
    clock: Arc<dyn Clock>,
    socket_grants: HashMap<String, (String, GrantScope)>,
    local_grants: HashMap<String, LocalGrant>,
    handles: HandleTable,
    toasts: VecDeque<ToastRecord>,
    events: VecDeque<RecordedEvent>,
    next_event_id: i64,
    event_waits: Vec<EventWait>,
    waits: Vec<WaitSpec>,
    input_queue: VecDeque<QueuedInput>,
    last_frame_ms: Option<u64>,
    last_route: Option<Route>,
    extensions_event_due: bool,
    last_listen_error: String,
}

impl fmt::Debug for RemoteControl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RemoteControl")
            .field("options", &self.options)
            .field("active", &self.is_active())
            .field("socket_grants", &self.socket_grants.len())
            .field("local_grants", &self.local_grants.len())
            .field("events", &self.events.len())
            .field("waits", &self.waits.len())
            .field("input_queue", &self.input_queue.len())
            .finish_non_exhaustive()
    }
}

impl RemoteControl {
    pub fn new(
        options: RemoteControlOptions,
        transport: Rc<RefCell<dyn ControlTransport>>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            options,
            transport,
            clock,
            socket_grants: HashMap::new(),
            local_grants: HashMap::new(),
            handles: HandleTable::new(),
            toasts: VecDeque::new(),
            events: VecDeque::new(),
            next_event_id: 1,
            event_waits: Vec::new(),
            waits: Vec::new(),
            input_queue: VecDeque::new(),
            last_frame_ms: None,
            last_route: None,
            extensions_event_due: false,
            last_listen_error: String::new(),
        }
    }

    /// Listening for open (non-granted) connections of this user.
    pub fn is_active(&self) -> bool {
        let t = self.transport.borrow();
        t.is_listening() && t.is_open()
    }

    pub fn is_listening(&self) -> bool {
        self.transport.borrow().is_listening()
    }

    pub fn socket_path(&self) -> String {
        self.transport.borrow().socket_path()
    }

    /// Re-evaluate whether the control transport should listen and report status to `host`.
    pub fn apply(&mut self, host: &mut dyn RemoteControlHost) {
        let setting = host.remote_control_setting();
        let want_open = self.options.forced || setting;
        let want_listen =
            !self.options.key.is_empty() && (want_open || !self.socket_grants.is_empty());

        self.last_listen_error.clear();
        {
            let mut t = self.transport.borrow_mut();
            t.set_open(want_open);
            if want_listen {
                if !t.is_listening()
                    && let Err(e) = t.listen(&self.options.key)
                {
                    self.last_listen_error = e;
                }
            } else if t.is_listening() {
                t.close();
            }
        }

        let info = RemoteControlInfo {
            available: !self.options.key.is_empty(),
            setting,
            active: self.is_active(),
            forced: self.options.forced,
            socket: self.socket_path(),
            error: self.last_listen_error.clone(),
        };
        host.report_remote_control_info(info);
    }

    // ---- Grants --------------------------------------------------------------------------------

    fn add_socket_grant(
        &mut self,
        host: &mut dyn RemoteControlHost,
        client: &str,
        scope: GrantScope,
    ) -> String {
        if self.options.key.is_empty() {
            return String::new();
        }
        let token = generate_token();
        self.socket_grants
            .insert(token.clone(), (client.to_owned(), scope));
        self.transport.borrow_mut().add_grant(&token, client, scope);
        self.apply(host);
        if !self.is_listening() {
            self.socket_grants.remove(&token);
            self.transport.borrow_mut().remove_grant(&token);
            return String::new();
        }
        token
    }

    pub fn grant(&mut self, host: &mut dyn RemoteControlHost, client: &str) -> String {
        self.add_socket_grant(host, client, GrantScope::Full)
    }

    pub fn chat_grant(&mut self, host: &mut dyn RemoteControlHost, client: &str) -> String {
        self.add_socket_grant(host, client, GrantScope::Chat)
    }

    pub fn hook_grant(&mut self, host: &mut dyn RemoteControlHost) -> String {
        self.add_socket_grant(host, "hooks", GrantScope::Hook)
    }

    pub fn share_grant(&mut self, host: &mut dyn RemoteControlHost) -> String {
        self.add_socket_grant(host, "share", GrantScope::Share)
    }

    pub fn local_grant(&mut self, client: &str, chat_only: bool) -> String {
        let token = generate_token();
        self.local_grants.insert(
            token.clone(),
            LocalGrant {
                client: client.to_owned(),
                scope: if chat_only {
                    GrantScope::Chat
                } else {
                    GrantScope::Full
                },
            },
        );
        token
    }

    pub fn local_share_grant(&mut self, client: &str) -> String {
        let token = generate_token();
        self.local_grants.insert(
            token.clone(),
            LocalGrant {
                client: client.to_owned(),
                scope: GrantScope::Share,
            },
        );
        token
    }

    pub fn revoke_grant(&mut self, host: &mut dyn RemoteControlHost, token: &str) {
        self.local_grants.remove(token);
        if self.socket_grants.remove(token).is_some() {
            self.transport.borrow_mut().remove_grant(token);
            self.apply(host);
        }
    }

    /// Answer an in-process request (`dispatch()`, no socket): checks grant token and scope,
    /// blocks `quit`, and returns `screenshot` inline as base64 PNG.
    pub fn dispatch(
        &mut self,
        host: &mut dyn RemoteControlHost,
        token: &str,
        method: &str,
        params: Object,
        reply: ControlReply,
    ) {
        let Some(grant) = self.local_grants.get(token).cloned() else {
            reply.fail(
                error_code::UNAUTHORIZED,
                "Invalid or revoked remote control grant",
            );
            return;
        };
        if method == "quit" {
            reply.fail(
                error_code::REFUSED,
                "In-process remote control cannot quit the app",
            );
            return;
        }
        if find_method(method).is_none() {
            reply.fail(
                error_code::UNKNOWN_METHOD,
                format!("Unknown method {method}"),
            );
            return;
        }
        if !method_allowed_for_scope(method, grant.scope) {
            reply.fail(
                error_code::UNAUTHORIZED,
                format!("Method {method} is not permitted for this grant"),
            );
            return;
        }
        let req = ControlRequest {
            id: Value::Null,
            method: method.to_owned(),
            params,
            client: grant.client,
            granted: true,
            grant: token.to_owned(),
            scope: Some(grant.scope),
            in_process: true,
        };
        self.handle(host, &req, reply);
    }

    /// Handle an authenticated request received over the transport or in-process.
    pub fn handle(
        &mut self,
        host: &mut dyn RemoteControlHost,
        request: &ControlRequest,
        reply: ControlReply,
    ) {
        let method = request.method.as_str();
        let p = &request.params;
        log::debug!("Remote control: {method}");

        if find_method(method).is_none() {
            reply.fail(
                error_code::UNKNOWN_METHOD,
                format!("Unknown method {method}"),
            );
            return;
        }
        if !method_allowed_for_scope(method, request.effective_scope()) {
            let msg = if method == "chatHook" {
                "Only the app's webhook server calls chatHook".to_owned()
            } else {
                format!("Method {method} is not permitted for this grant")
            };
            reply.fail(error_code::UNAUTHORIZED, msg);
            return;
        }

        match method {
            "hello" => reply.ok(self.hello(host, request)),
            "state" => reply.ok(self.state(host)),
            "navigate" => self.navigate(host, p, &reply),
            "open" => self.open(host, p, &reply),
            "commands" => {
                let mut res = Object::new();
                res.insert("commands", Value::Array(host.commands()));
                reply.ok(res);
            }
            "command" => self.run_command(host, p, &reply),
            "capture" => self.capture(host, p, &reply),
            "screenshot" => self.enqueue_screenshot(host, request.in_process, p, reply),
            "find" => self.find(host, p, &reply),
            "click" | "longPress" | "doubleClick" | "scroll" => {
                self.enqueue_input(
                    host,
                    reply,
                    PendingInputAction::Pointer {
                        method: method.to_owned(),
                        params: p.clone(),
                    },
                );
            }
            "drag" => {
                self.enqueue_input(host, reply, PendingInputAction::Drag { params: p.clone() });
            }
            "type" => {
                let text = p.value("text").to_qstring();
                if text.is_empty() {
                    reply.fail(error_code::BAD_PARAMS, "type requires non-empty text");
                    return;
                }
                self.enqueue_input(host, reply, PendingInputAction::TypeText { text });
            }
            "key" => {
                let key = p.value("key").to_qstring();
                if key.is_empty() {
                    reply.fail(error_code::BAD_PARAMS, "key requires a key name");
                    return;
                }
                let modifiers = parse_modifiers(p.value("modifiers"));
                self.enqueue_input(host, reply, PendingInputAction::KeyPress { key, modifiers });
            }
            "waitFor" => self.wait_for(host, p, reply),
            "quit" => {
                let mut res = Object::new();
                res.insert("quitting", true);
                reply.ok(res);
                host.request_quit();
            }
            "eval" => {
                let code = p.value("code").to_qstring();
                if code.is_empty() {
                    reply.fail(error_code::BAD_PARAMS, "eval requires code");
                    return;
                }
                match host.eval_script(&code) {
                    Ok(res) => reply.ok(res),
                    Err((c, m)) => reply.fail(&c, m),
                }
            }
            "extensions" => reply.ok(host.extension_list()),
            "load" => {
                let who = client_who(request);
                match host.load_live(&who, p) {
                    Ok(res) => reply.ok(res),
                    Err((c, m)) => reply.fail(&c, m),
                }
            }
            "unload" => match host.unload_live(p) {
                Ok(res) => reply.ok(res),
                Err((c, m)) => reply.fail(&c, m),
            },
            "reload" => {
                let live = host.reload_extensions();
                let mut res = Object::new();
                res.insert("reloaded", true);
                res.insert("live", Value::Array(live));
                reply.ok(res);
            }
            "console" => {
                let limit = p.value("limit").to_int_or(100).clamp(1, 1000) as usize;
                reply.ok(host.console_lines(limit));
            }
            "settings" => {
                let mut res = Object::new();
                res.insert("settings", Value::Array(host.settings_list()));
                reply.ok(res);
            }
            "set" => {
                let key = p.value("key").to_qstring();
                if key.is_empty() {
                    reply.fail(error_code::BAD_PARAMS, "set requires key");
                    return;
                }
                let who = client_who(request);
                match host.set_setting(&who, &key, p.value("value")) {
                    Ok(res) => reply.ok(res),
                    Err((c, m)) => reply.fail(&c, m),
                }
            }
            "theme" => {
                let who = client_who(request);
                match host.set_theme(&who, p) {
                    Ok(res) => reply.ok(res),
                    Err((c, m)) => reply.fail(&c, m),
                }
            }
            "contributions" => {
                let slot = p.value("slot").to_qstring();
                match host.contributions(&slot) {
                    Ok(res) => reply.ok(res),
                    Err((c, m)) => reply.fail(&c, m),
                }
            }
            "inspect" => self.inspect(host, p, &reply),
            "setProperty" => {
                let who = client_who(request);
                self.set_item_property(host, &who, p, &reply);
            }
            "events" => self.events_request(p, reply),
            "changes" => {
                let (changes, clients, revision) = host.live_changes();
                let mut res = Object::new();
                res.insert("changes", Value::Array(changes));
                res.insert("clients", Value::Array(clients));
                res.insert("revision", revision);
                reply.ok(res);
            }
            "revert" => {
                let target_who = p.value("who").to_qstring();
                let (undone, changes) = host.revert_live(target_who.trim());
                let mut res = Object::new();
                res.insert("undone", undone);
                res.insert("changes", Value::Array(changes));
                reply.ok(res);
            }
            "chatHook" => self.hook_request(host, request, &reply),
            m if is_chat_method(m) => host.handle_chat(request, reply),
            _ => reply.fail(
                error_code::UNKNOWN_METHOD,
                format!("Unknown method {method}"),
            ),
        }
    }

    // ---- Notifications & event buffer ----------------------------------------------------------

    /// Record a toast shown by the app (appears in `state().lastToasts` and `events`).
    pub fn on_toast_shown(&mut self, text: &str, kind: &str) {
        let now = self.clock.now_local();
        self.toasts.push_back(ToastRecord {
            text: text.to_owned(),
            kind: kind.to_owned(),
            at: now,
        });
        while self.toasts.len() > MAX_LAST_TOASTS {
            self.toasts.pop_front();
        }
        let mut data = Object::new();
        data.insert("text", text);
        data.insert("kind", kind);
        self.note_event("toast", data);
    }

    /// Notify that the active route changed (emits a `"route"` event when it actually changed).
    pub fn on_route_changed(&mut self, route: &Route) {
        if self
            .last_route
            .as_ref()
            .is_some_and(|prev| same_route(prev, route))
        {
            return;
        }
        self.last_route = Some(route.clone());
        let mut data = Object::new();
        data.insert("route", Value::Object(route.clone()));
        self.note_event("route", data);
    }

    /// Notify that a frame was rendered (resets the UI settle timer).
    pub fn on_frame_rendered(&mut self) {
        self.last_frame_ms = Some(self.clock.monotonic_ms());
    }

    /// Mark an extensions-changed burst to be coalesced on the next [`Self::on_tick`].
    pub fn note_extensions_changed(&mut self) {
        if self.is_listening() || !self.local_grants.is_empty() {
            self.extensions_event_due = true;
        }
    }

    /// Record an arbitrary event in the ring buffer (only while listening or local grants exist)
    /// and wake any pending `events` long-polls.
    pub fn note_event(&mut self, event_type: &str, mut data: Object) {
        if !self.is_listening() && self.local_grants.is_empty() {
            return;
        }
        let id = self.next_event_id;
        self.next_event_id += 1;
        data.insert("id", id);
        data.insert("type", event_type);
        data.insert("at", format_dt_iso(self.clock.now_local()));
        self.events.push_back(RecordedEvent { id, data });
        while self.events.len() > MAX_EVENTS {
            self.events.pop_front();
        }
        self.flush_event_waits();
    }

    /// Drive settled input queue, `waitFor` polling, `events` long-poll timeouts, and coalesced
    /// extension events.
    pub fn on_tick(&mut self, host: &mut dyn RemoteControlHost) {
        if std::mem::take(&mut self.extensions_event_due) {
            self.note_event("extensions", Object::new());
        }
        self.drain_input_queue(host);
        self.poll_waits(host);
        self.flush_event_waits();
    }

    // ---- Core methods --------------------------------------------------------------------------

    fn hello(&self, host: &dyn RemoteControlHost, request: &ControlRequest) -> Object {
        let scope = request.effective_scope();
        let mut methods = Vec::new();
        for m in CONTROL_METHODS {
            if method_allowed_for_scope(m.name, scope) && !(request.in_process && m.name == "quit")
            {
                methods.push(Value::from(m.name));
            }
        }
        let who = client_who(request);
        let client_name = who.strip_prefix("live:").unwrap_or(&who);
        let mut out = Object::new();
        out.insert("protocol", CONTROL_PROTOCOL_VERSION);
        out.insert("app", "Brulion");
        out.insert("version", host.version());
        out.insert("platform", host.platform());
        out.insert("methods", Value::Array(methods));
        out.insert("client", client_name);
        out.insert("granted", request.granted);
        out
    }

    fn state(&mut self, host: &dyn RemoteControlHost) -> Object {
        let status = host.app_status();
        let open = host.workspace_open();
        let mut out = Object::new();
        out.insert("status", status.clone());
        out.insert("ready", status == "ready" && host.workspace_ready());
        out.insert("indexing", open && host.workspace_indexing());
        out.insert("currentRoute", Value::Object(host.current_route()));
        out.insert("sidePanelRoute", Value::Object(host.side_panel_route()));
        out.insert("sidePanelVisible", host.side_panel_visible());
        out.insert("canGoBack", host.can_go_back());
        out.insert("version", host.version());

        if open {
            let mut v = Object::new();
            v.insert("path", host.vault_root());
            v.insert("name", host.vault_name());
            v.insert("documentation", host.in_docs_vault());
            out.insert("vault", Value::Object(v));
        } else {
            out.insert("vault", Value::Null);
        }

        let nodes = host.ui_nodes();
        if let Some(win) = host.window() {
            let mut w = Object::new();
            w.insert("width", win.width);
            w.insert("height", win.height);
            w.insert("visible", win.visible);
            w.insert("active", win.active);
            w.insert("devicePixelRatio", win.device_pixel_ratio);
            out.insert("window", Value::Object(w));

            let focused = win
                .focused_item
                .and_then(|id| nodes.iter().find(|n| n.id == id))
                .map(|n| Value::Object(self.describe_node(n)))
                .unwrap_or(Value::Null);
            out.insert("focusedItem", focused);
            out.insert(
                "editing",
                win.editing.map(Value::Object).unwrap_or(Value::Null),
            );
            let popups = win
                .open_popups
                .into_iter()
                .map(|(ty, name)| {
                    let mut p = Object::new();
                    p.insert("type", ty);
                    p.insert("objectName", name);
                    Value::Object(p)
                })
                .collect();
            out.insert("openPopups", Value::Array(popups));
        } else {
            out.insert("window", Value::Null);
            out.insert("focusedItem", Value::Null);
            out.insert("editing", Value::Null);
            out.insert("openPopups", Value::Array(Vec::new()));
        }

        let conflicts: Vec<Value> = host
            .page_conflicts()
            .into_iter()
            .map(|page| {
                let mut o = Object::new();
                o.insert("page", page);
                Value::Object(o)
            })
            .collect();
        out.insert("conflicts", Value::Array(conflicts));
        out.insert("syncConflicts", host.sync_conflicts());

        let toasts: Vec<Value> = self
            .toasts
            .iter()
            .map(|t| {
                let mut o = Object::new();
                o.insert("text", t.text.clone());
                o.insert("kind", t.kind.clone());
                o.insert("at", format_dt_space(t.at));
                Value::Object(o)
            })
            .collect();
        out.insert("lastToasts", Value::Array(toasts));

        out.insert("theme", if host.theme_dark() { "dark" } else { "light" });
        out.insert("themeSetting", host.theme_mode());
        out.insert("touchUi", host.touch_ui());
        if let Some(app) = host.appearance() {
            out.insert("appearance", Value::Object(app));
        }
        out.insert("language", host.language());
        out
    }

    fn navigate(&self, host: &mut dyn RemoteControlHost, params: &Object, reply: &ControlReply) {
        let status = host.app_status();
        if status != "ready" {
            reply.fail(
                error_code::NOT_READY,
                format!("No notebook is open (status {status})"),
            );
            return;
        }
        let raw = params.value("route");
        let route = if let Some(view) = raw.as_str() {
            let mut o = Object::new();
            o.insert("view", view);
            o
        } else if let Some(o) = raw.as_object() {
            o.clone()
        } else {
            Object::new()
        };
        let normalized = normalize_route(&route);
        if normalized.is_empty() {
            let mut details = Object::new();
            let views: Vec<Value> = ROUTE_VIEWS.iter().copied().map(Value::from).collect();
            details.insert("views", Value::Array(views));
            reply.fail_details(
                error_code::BAD_PARAMS,
                "Not a route: an unknown view or a missing parameter",
                details,
            );
            return;
        }
        host.navigate(&normalized, params.value("side").to_bool());
        let mut res = Object::new();
        res.insert("route", Value::Object(host.current_route()));
        res.insert("sidePanelRoute", Value::Object(host.side_panel_route()));
        reply.ok(res);
    }

    fn open(&self, host: &mut dyn RemoteControlHost, params: &Object, reply: &ControlReply) {
        let status = host.app_status();
        if status != "ready" {
            reply.fail(
                error_code::NOT_READY,
                format!("No notebook is open (status {status})"),
            );
            return;
        }
        let target = params.value("target").to_qstring();
        let target = target.trim();
        if target.is_empty() {
            reply.fail(error_code::BAD_PARAMS, "open requires a target");
            return;
        }
        // Step 1: automation URI (brulion://...)
        if is_automation_uri(target) {
            match host.open_automation_uri(target) {
                Ok(res) => reply.ok(res),
                Err((c, m)) => reply.fail(&c, m),
            }
            return;
        }
        // Step 2: item reference (Page.md#L12@hash, Page.md#^id, ^id, ((id)))
        if parse_item_ref(target).is_some() {
            match host.open_item_ref(target) {
                Ok(res) => reply.ok(res),
                Err((c, m)) => reply.fail(&c, m),
            }
            return;
        }
        // Step 3: date or periodic note ("today", "dziś", ISO date, natural date, "2026-W42", "2026-10")
        if let Some(date) = self.parse_open_date(host, target) {
            match host.open_date(date) {
                Ok(res) => reply.ok(res),
                Err((c, m)) => reply.fail(&c, m),
            }
            return;
        }
        if date_from_name(Period::Week, target, default_file_format(Period::Week)).is_some()
            || date_from_name(Period::Month, target, default_file_format(Period::Month)).is_some()
        {
            match host.open_period(target) {
                Ok(res) => reply.ok(res),
                Err((c, m)) => reply.fail(&c, m),
            }
            return;
        }
        // Step 4 & 5: exact / case-insensitive page path or link
        let normalized = paths::normalize(target);
        let lookup = if normalized.is_empty() {
            target
        } else {
            &normalized
        };
        match host.open_page_or_link(lookup) {
            Ok(res) => reply.ok(res),
            Err((c, m)) => reply.fail(&c, m),
        }
    }

    fn parse_open_date(&self, host: &dyn RemoteControlHost, target: &str) -> Option<Date> {
        if let Some(iso) = parse_iso_date(target) {
            return Some(iso);
        }
        let now = Now {
            datetime: self.clock.now_local(),
            time_zone: TimeZone::UTC,
        };
        let lang = host.language();
        let locale = ui_locale_or(&lang);
        parse_natural_date(target, &now, Weekday::Monday, locale)
            .filter(|r| r.start == 0 && r.length == target.len())
            .map(|r| r.spec.date)
    }

    fn run_command(&self, host: &mut dyn RemoteControlHost, params: &Object, reply: &ControlReply) {
        let id = params.value("id").to_qstring();
        if id.trim().is_empty() {
            reply.fail(error_code::BAD_PARAMS, "command requires id");
            return;
        }
        match host.run_command(id.trim()) {
            Ok(res) => reply.ok(res),
            Err((c, m)) => reply.fail(&c, m),
        }
    }

    fn capture(&self, host: &mut dyn RemoteControlHost, params: &Object, reply: &ControlReply) {
        let status = host.app_status();
        if status != "ready" {
            reply.fail(
                error_code::NOT_READY,
                format!("No notebook is open (status {status})"),
            );
            return;
        }
        let text = params.value("text").to_qstring();
        if text.trim().is_empty() {
            reply.fail(error_code::BAD_PARAMS, "capture requires non-empty text");
            return;
        }
        let as_task = params.value("task").to_bool();
        match host.capture(&text, as_task) {
            Ok(res) => reply.ok(res),
            Err((c, m)) => reply.fail(&c, m),
        }
    }

    fn hook_request(
        &self,
        host: &mut dyn RemoteControlHost,
        request: &ControlRequest,
        reply: &ControlReply,
    ) {
        if !request.is_hook_only() {
            reply.fail(
                error_code::UNAUTHORIZED,
                "Only the app's webhook server calls chatHook",
            );
            return;
        }
        let p = &request.params;
        let token = p.value("token").to_qstring();
        let raw_text = p.value("text").to_qstring();
        let kind =
            kind_from_name(&p.value("kind").to_qstring()).unwrap_or(if raw_text.is_empty() {
                BodyKind::Empty
            } else {
                BodyKind::Text
            });
        let bytes = p
            .value("bytes")
            .to_double_or(raw_text.len() as f64)
            .max(0.0) as usize;
        let was_cut = p.value("cut").to_bool();
        let (cut_text, truncated_here) = cut_utf8(&raw_text, MAX_TEXT_BYTES);
        let body = HookBody {
            kind,
            text: cut_text,
            bytes,
            cut: was_cut || truncated_here,
        };
        let out = host.run_hook(&token, body);
        let mut res = Object::new();
        res.insert("status", out.status);
        if !out.conversation.is_empty() {
            res.insert("conversation", out.conversation);
        }
        if out.retry_after_ms > 0 {
            res.insert("retryAfterMs", out.retry_after_ms as f64);
        }
        reply.ok(res);
    }

    // ---- UI items, handles, secret redaction, selectors ----------------------------------------

    fn describe_node(&mut self, node: &UiNode) -> Object {
        let handle = self.handles.handle_for(node.id);
        let mut out = Object::new();
        out.insert("handle", handle);
        out.insert("type", node.item_type.clone());
        if !node.object_name.is_empty() {
            out.insert("objectName", node.object_name.clone());
        }
        // Password / secret fields NEVER expose their text.
        if !node.secret && !node.text.is_empty() {
            out.insert("text", node.text.clone());
        }
        if !node.placeholder.is_empty() {
            out.insert("placeholder", node.placeholder.clone());
        }
        out.insert("visible", node.visible);
        out.insert("enabled", node.enabled);
        out.insert("focused", node.focused);
        if node.secret {
            out.insert("secret", true);
        }
        let mut rect = Object::new();
        rect.insert("x", node.rect.x);
        rect.insert("y", node.rect.y);
        rect.insert("width", node.rect.width);
        rect.insert("height", node.rect.height);
        out.insert("rect", Value::Object(rect));
        out
    }

    fn select_nodes(&self, nodes: &[UiNode], selector: &Object, shown_only: bool) -> Vec<UiNode> {
        let want_text = selector.value("text").to_qstring();
        let want_name = selector.value("objectName").to_qstring();
        let want_type = selector.value("type").to_qstring();
        let exact = selector.value("exact").to_bool();
        let within_handle = selector.value("within").to_qstring();

        let within_id = if within_handle.is_empty() {
            None
        } else {
            match self
                .handles
                .lookup(&within_handle, |id| nodes.iter().any(|n| n.id == id))
            {
                HandleLookup::Alive(id) => Some(id),
                _ => return Vec::new(),
            }
        };

        let is_descendant = |node: &UiNode, ancestor: UiItemId| -> bool {
            let mut cur = node.parent;
            let mut guard = 0usize;
            while let Some(pid) = cur {
                if pid == ancestor {
                    return true;
                }
                guard += 1;
                if guard > 256 {
                    break;
                }
                cur = nodes.iter().find(|n| n.id == pid).and_then(|n| n.parent);
            }
            false
        };

        let mut matches = Vec::new();
        for node in nodes {
            if shown_only && (!node.visible || node.rect.is_empty()) {
                continue;
            }
            if let Some(anc) = within_id
                && node.id != anc
                && !is_descendant(node, anc)
            {
                continue;
            }
            if !want_name.is_empty() && node.object_name != want_name {
                continue;
            }
            if !want_type.is_empty() && node.item_type != want_type {
                continue;
            }
            if !want_text.is_empty() {
                // Never match against a secret/password field's text!
                if node.secret {
                    continue;
                }
                let matched = if exact {
                    node.text == want_text
                } else {
                    to_lower(&node.text).contains(&to_lower(&want_text))
                };
                if !matched {
                    continue;
                }
            }
            matches.push(node.clone());
        }
        // Topmost first (reverse tree paint order).
        matches.reverse();
        matches
    }

    fn find(&mut self, host: &dyn RemoteControlHost, params: &Object, reply: &ControlReply) {
        if host.window().is_none() {
            reply.fail(error_code::NOT_READY, "No window is open");
            return;
        }
        let shown_only = params.value("shownOnly").to_bool_or(true);
        let limit = params.value("limit").to_int_or(50).clamp(1, 500) as usize;
        let nodes = host.ui_nodes();
        let matched = self.select_nodes(&nodes, params, shown_only);
        let items: Vec<Value> = matched
            .iter()
            .take(limit)
            .map(|n| Value::Object(self.describe_node(n)))
            .collect();
        let mut res = Object::new();
        res.insert("items", Value::Array(items));
        res.insert("count", matched.len() as i64);
        reply.ok(res);
    }

    fn resolve_target(
        &self,
        nodes: &[UiNode],
        obj: &Object,
    ) -> Result<ResolvedTarget, (String, String)> {
        let handle = obj.value("handle").to_qstring();
        if !handle.is_empty() {
            return match self
                .handles
                .lookup(&handle, |id| nodes.iter().any(|n| n.id == id))
            {
                HandleLookup::Alive(id) => Ok(ResolvedTarget::Item(id)),
                HandleLookup::Stale => Err((
                    error_code::STALE_HANDLE.to_owned(),
                    format!("Item {handle} no longer exists"),
                )),
                HandleLookup::NotFound => Err((
                    error_code::NOT_FOUND.to_owned(),
                    format!("Unknown handle {handle}"),
                )),
            };
        }
        if obj.contains_key("x") && obj.contains_key("y") {
            let x = obj.value("x").to_double();
            let y = obj.value("y").to_double();
            return Ok(ResolvedTarget::Point(x, y));
        }
        if obj.contains_key("text") || obj.contains_key("objectName") || obj.contains_key("type") {
            let matched = self.select_nodes(nodes, obj, true);
            if let Some(first) = matched.first() {
                return Ok(ResolvedTarget::Item(first.id));
            }
            return Err((
                error_code::NOT_FOUND.to_owned(),
                "No visible item matched the selector".to_owned(),
            ));
        }
        Err((
            error_code::BAD_PARAMS.to_owned(),
            "Target must specify handle, {x, y}, or a selector".to_owned(),
        ))
    }

    fn inspect(&mut self, host: &dyn RemoteControlHost, params: &Object, reply: &ControlReply) {
        if host.window().is_none() {
            reply.fail(error_code::NOT_READY, "No window is open");
            return;
        }
        let nodes = host.ui_nodes();
        let depth = params.value("depth").to_int_or(3).clamp(0, 12) as usize;
        let include_props = params.value("properties").to_bool();
        let limit = params.value("limit").to_int_or(200).clamp(1, 2000) as usize;

        let root_id = if let Some(handle) = params.value("handle").as_str()
            && !handle.is_empty()
        {
            match self
                .handles
                .lookup(handle, |id| nodes.iter().any(|n| n.id == id))
            {
                HandleLookup::Alive(id) => id,
                HandleLookup::Stale => {
                    reply.fail(
                        error_code::STALE_HANDLE,
                        format!("Item {handle} no longer exists"),
                    );
                    return;
                }
                HandleLookup::NotFound => {
                    reply.fail(error_code::NOT_FOUND, format!("Unknown handle {handle}"));
                    return;
                }
            }
        } else if let Some(root) = nodes.iter().find(|n| n.parent.is_none()).or(nodes.first()) {
            root.id
        } else {
            reply.fail(error_code::NOT_FOUND, "No items in window");
            return;
        };

        let mut count = 0usize;
        let mut truncated = false;
        let tree = self.inspect_node(
            &nodes,
            root_id,
            depth,
            include_props,
            limit,
            &mut count,
            &mut truncated,
        );
        let mut res = Object::new();
        res.insert("item", Value::Object(tree));
        res.insert("count", count as i64);
        res.insert("truncated", truncated);
        reply.ok(res);
    }

    #[allow(clippy::too_many_arguments)]
    fn inspect_node(
        &mut self,
        nodes: &[UiNode],
        id: UiItemId,
        depth: usize,
        include_props: bool,
        limit: usize,
        count: &mut usize,
        truncated: &mut bool,
    ) -> Object {
        let Some(node) = nodes.iter().find(|n| n.id == id) else {
            return Object::new();
        };
        *count += 1;
        let mut out = self.describe_node(node);
        if include_props {
            let mut props = Object::new();
            for (k, v) in node.properties.iter() {
                if node.secret && k.as_str() == "text" {
                    continue;
                }
                props.insert(k.as_str(), v.clone());
            }
            out.insert("properties", Value::Object(props));
        }
        if depth > 0 && !node.children.is_empty() {
            let mut kids = Vec::new();
            for &cid in &node.children {
                if *count >= limit {
                    *truncated = true;
                    break;
                }
                kids.push(Value::Object(self.inspect_node(
                    nodes,
                    cid,
                    depth - 1,
                    include_props,
                    limit,
                    count,
                    truncated,
                )));
            }
            out.insert("children", Value::Array(kids));
        }
        out
    }

    fn set_item_property(
        &self,
        host: &mut dyn RemoteControlHost,
        who: &str,
        params: &Object,
        reply: &ControlReply,
    ) {
        let handle = params.value("handle").to_qstring();
        let prop = params.value("property").to_qstring();
        if handle.is_empty() || prop.is_empty() {
            reply.fail(
                error_code::BAD_PARAMS,
                "setProperty requires handle and property",
            );
            return;
        }
        let nodes = host.ui_nodes();
        let id = match self
            .handles
            .lookup(&handle, |id| nodes.iter().any(|n| n.id == id))
        {
            HandleLookup::Alive(id) => id,
            HandleLookup::Stale => {
                reply.fail(
                    error_code::STALE_HANDLE,
                    format!("Item {handle} no longer exists"),
                );
                return;
            }
            HandleLookup::NotFound => {
                reply.fail(error_code::NOT_FOUND, format!("Unknown handle {handle}"));
                return;
            }
        };
        match host.set_item_property(who, id, &prop, params.value("value")) {
            Ok(res) => reply.ok(res),
            Err((c, m)) => reply.fail(&c, m),
        }
    }

    // ---- Serialized input queue & screenshots --------------------------------------------------

    fn enqueue_screenshot(
        &mut self,
        host: &mut dyn RemoteControlHost,
        in_process: bool,
        params: &Object,
        reply: ControlReply,
    ) {
        let requested_path = if in_process {
            String::new()
        } else {
            params.value("path").to_qstring()
        };
        self.enqueue_input(
            host,
            reply,
            PendingInputAction::Screenshot {
                requested_path,
                inline_data: in_process,
            },
        );
    }

    fn enqueue_input(
        &mut self,
        host: &mut dyn RemoteControlHost,
        reply: ControlReply,
        action: PendingInputAction,
    ) {
        self.input_queue.push_back(QueuedInput { reply, action });
        self.drain_input_queue(host);
    }

    fn is_window_settled(&self, host: &dyn RemoteControlHost) -> bool {
        let Some(win) = host.window() else {
            return true;
        };
        if win.transition_running {
            return false;
        }
        self.last_frame_ms
            .is_none_or(|last| self.clock.monotonic_ms().saturating_sub(last) >= SETTLE_QUIET_MS)
    }

    fn drain_input_queue(&mut self, host: &mut dyn RemoteControlHost) {
        while let Some(front) = self.input_queue.front() {
            if !front.reply.connected() {
                self.input_queue.pop_front();
                continue;
            }
            if !self.is_window_settled(host) {
                return;
            }
            let Some(item) = self.input_queue.pop_front() else {
                return;
            };
            self.run_input_action(host, item.action, &item.reply);
        }
    }

    fn run_input_action(
        &mut self,
        host: &mut dyn RemoteControlHost,
        action: PendingInputAction,
        reply: &ControlReply,
    ) {
        let Some(win) = host.window() else {
            reply.fail(error_code::NOT_READY, "No window is open");
            return;
        };
        match action {
            PendingInputAction::Screenshot {
                requested_path,
                inline_data,
            } => {
                if !win.visible {
                    let mut details = Object::new();
                    details.insert("reason", "not_visible");
                    reply.fail_details(
                        error_code::NOT_READY,
                        "Window is not visible on screen",
                        details,
                    );
                    return;
                }
                let png = match host.capture_screenshot() {
                    Ok(p) => p,
                    Err((c, m)) => {
                        reply.fail(&c, m);
                        return;
                    }
                };
                if inline_data {
                    if png.png_bytes.len() > MAX_APP_PNG_BYTES {
                        reply.fail(error_code::FAILED, "Screenshot exceeds maximum size");
                        return;
                    }
                    let mut res = Object::new();
                    res.insert("png", base64::encode(&png.png_bytes));
                    res.insert("width", png.width);
                    res.insert("height", png.height);
                    res.insert("devicePixelRatio", png.device_pixel_ratio);
                    reply.ok(res);
                } else {
                    match host.save_screenshot_file(&png, &requested_path) {
                        Ok(saved_path) => {
                            let mut res = Object::new();
                            res.insert("path", saved_path);
                            res.insert("width", png.width);
                            res.insert("height", png.height);
                            res.insert("devicePixelRatio", png.device_pixel_ratio);
                            reply.ok(res);
                        }
                        Err((c, m)) => reply.fail(&c, m),
                    }
                }
            }
            PendingInputAction::Pointer { method, params } => {
                host.prepare_input();
                let nodes = host.ui_nodes();
                let target = match self.resolve_target(&nodes, &params) {
                    Ok(t) => t,
                    Err((c, m)) => {
                        reply.fail(&c, m);
                        return;
                    }
                };
                let (x, y, described_item) = match self.reach_point(host, target) {
                    Ok(v) => v,
                    Err((c, m)) => {
                        reply.fail(&c, m);
                        return;
                    }
                };
                let gesture = match method.as_str() {
                    "doubleClick" => UiGesture::DoubleClick { x, y },
                    "longPress" => UiGesture::LongPress {
                        x,
                        y,
                        duration_ms: params.value("durationMs").to_int_or(600),
                    },
                    "scroll" => UiGesture::Scroll {
                        x,
                        y,
                        dx: params.value("dx").to_double(),
                        dy: params.value("dy").to_double(),
                    },
                    _ => UiGesture::Click {
                        x,
                        y,
                        button: {
                            let b = params.value("button").to_qstring();
                            if b.is_empty() { "left".to_owned() } else { b }
                        },
                        modifiers: parse_modifiers(params.value("modifiers")),
                    },
                };
                if let Err((c, m)) = host.perform_gesture(gesture) {
                    reply.fail(&c, m);
                    return;
                }
                let mut res = Object::new();
                res.insert("x", x);
                res.insert("y", y);
                if let Some(item) = described_item {
                    res.insert("item", Value::Object(item));
                }
                reply.ok(res);
            }
            PendingInputAction::Drag { params } => {
                host.prepare_input();
                let Some(from_obj) = params.value("from").as_object() else {
                    reply.fail(error_code::BAD_PARAMS, "drag requires from target");
                    return;
                };
                let Some(to_obj) = params.value("to").as_object() else {
                    reply.fail(error_code::BAD_PARAMS, "drag requires to target");
                    return;
                };
                let nodes = host.ui_nodes();
                let from_target = match self.resolve_target(&nodes, from_obj) {
                    Ok(t) => t,
                    Err((c, m)) => {
                        reply.fail(&c, m);
                        return;
                    }
                };
                let to_target = match self.resolve_target(&nodes, to_obj) {
                    Ok(t) => t,
                    Err((c, m)) => {
                        reply.fail(&c, m);
                        return;
                    }
                };
                let (from_x, from_y, _) = match self.reach_point(host, from_target) {
                    Ok(v) => v,
                    Err((c, m)) => {
                        reply.fail(&c, m);
                        return;
                    }
                };
                let (to_x, to_y, _) = match self.reach_point(host, to_target) {
                    Ok(v) => v,
                    Err((c, m)) => {
                        reply.fail(&c, m);
                        return;
                    }
                };
                let duration_ms = params.value("durationMs").to_int_or(200);
                if let Err((c, m)) = host.perform_gesture(UiGesture::Drag {
                    from_x,
                    from_y,
                    to_x,
                    to_y,
                    duration_ms,
                }) {
                    reply.fail(&c, m);
                    return;
                }
                let mut res = Object::new();
                res.insert("fromX", from_x);
                res.insert("fromY", from_y);
                res.insert("toX", to_x);
                res.insert("toY", to_y);
                reply.ok(res);
            }
            PendingInputAction::TypeText { text } => {
                host.prepare_input();
                if let Err((c, m)) =
                    host.perform_gesture(UiGesture::TypeText { text: text.clone() })
                {
                    reply.fail(&c, m);
                    return;
                }
                let mut res = Object::new();
                res.insert("typed", text.chars().count() as i64);
                reply.ok(res);
            }
            PendingInputAction::KeyPress { key, modifiers } => {
                host.prepare_input();
                if let Err((c, m)) = host.perform_gesture(UiGesture::KeyPress {
                    key: key.clone(),
                    modifiers: modifiers.clone(),
                }) {
                    reply.fail(&c, m);
                    return;
                }
                let mut res = Object::new();
                res.insert("key", key);
                reply.ok(res);
            }
        }
    }

    fn reach_point(
        &mut self,
        host: &mut dyn RemoteControlHost,
        target: ResolvedTarget,
    ) -> Result<(f64, f64, Option<Object>), (String, String)> {
        match target {
            ResolvedTarget::Point(x, y) => Ok((x, y, None)),
            ResolvedTarget::Item(id) => {
                if !host.scroll_into_view(id) {
                    return Err((
                        error_code::OFF_SCREEN.to_owned(),
                        "Item could not be scrolled into view".to_owned(),
                    ));
                }
                let nodes = host.ui_nodes();
                let Some(node) = nodes.iter().find(|n| n.id == id) else {
                    return Err((
                        error_code::STALE_HANDLE.to_owned(),
                        "Item disappeared before input".to_owned(),
                    ));
                };
                if !node.on_screen || !node.visible || node.rect.is_empty() {
                    return Err((
                        error_code::OFF_SCREEN.to_owned(),
                        "Item is outside the visible window".to_owned(),
                    ));
                }
                let (x, y) = node.rect.center();
                let described = self.describe_node(node);
                Ok((x, y, Some(described)))
            }
        }
    }

    // ---- waitFor & events long-poll ------------------------------------------------------------

    fn wait_for(&mut self, host: &dyn RemoteControlHost, params: &Object, reply: ControlReply) {
        let route = params
            .get("route")
            .and_then(Value::as_object)
            .map(normalize_route)
            .filter(|r| !r.is_empty());
        let view = params.value("view").to_qstring();
        let has_selector = params.contains_key("text")
            || params.contains_key("objectName")
            || params.contains_key("type");
        let selector = has_selector.then(|| params.clone());
        let gone = params.value("gone").to_bool();
        let idle = params.value("idle").to_bool();
        if route.is_none() && view.is_empty() && selector.is_none() && !idle {
            reply.fail(
                error_code::BAD_PARAMS,
                "waitFor requires a condition (route, view, selector, or idle)",
            );
            return;
        }
        let timeout_ms = params
            .value("timeoutMs")
            .to_integer_or(DEFAULT_WAIT_TIMEOUT_MS as i64)
            .clamp(0, MAX_WAIT_TIMEOUT_MS as i64) as u64;
        let now = self.clock.monotonic_ms();
        let spec = WaitSpec {
            route,
            view,
            selector,
            gone,
            idle,
            started_ms: now,
            deadline_ms: now.saturating_add(timeout_ms),
            reply,
        };
        if self.wait_satisfied(host, &spec) {
            let answer = self.wait_answer(host, &spec);
            spec.reply.ok(answer);
            return;
        }
        if timeout_ms == 0 {
            spec.reply.fail(error_code::TIMEOUT, "waitFor timed out");
            return;
        }
        self.waits.push(spec);
    }

    fn is_idle(&self, host: &dyn RemoteControlHost) -> bool {
        host.app_status() == "ready"
            && host.workspace_ready()
            && !host.workspace_indexing()
            && host.all_editors_saved()
            && host.page_conflicts().is_empty()
    }

    fn wait_satisfied(&self, host: &dyn RemoteControlHost, spec: &WaitSpec) -> bool {
        let current = host.current_route();
        if let Some(want) = &spec.route
            && !same_route(&current, want)
        {
            return false;
        }
        if !spec.view.is_empty() && current.value("view").to_qstring() != spec.view {
            return false;
        }
        if let Some(sel) = &spec.selector {
            let nodes = host.ui_nodes();
            let found = !self.select_nodes(&nodes, sel, true).is_empty();
            if found == spec.gone {
                return false;
            }
        }
        if spec.idle && !self.is_idle(host) {
            return false;
        }
        true
    }

    fn wait_answer(&mut self, host: &dyn RemoteControlHost, spec: &WaitSpec) -> Object {
        let waited_ms = self.clock.monotonic_ms().saturating_sub(spec.started_ms);
        let mut out = Object::new();
        out.insert("waitedMs", waited_ms as i64);
        out.insert("route", Value::Object(host.current_route()));
        if let Some(sel) = &spec.selector
            && !spec.gone
        {
            let nodes = host.ui_nodes();
            if let Some(first) = self.select_nodes(&nodes, sel, true).first() {
                out.insert("item", Value::Object(self.describe_node(first)));
            }
        }
        out
    }

    fn poll_waits(&mut self, host: &dyn RemoteControlHost) {
        let now = self.clock.monotonic_ms();
        let mut remaining = Vec::with_capacity(self.waits.len());
        let pending = std::mem::take(&mut self.waits);
        for spec in pending {
            if !spec.reply.connected() {
                continue;
            }
            if self.wait_satisfied(host, &spec) {
                let answer = self.wait_answer(host, &spec);
                spec.reply.ok(answer);
            } else if now >= spec.deadline_ms {
                spec.reply.fail(error_code::TIMEOUT, "waitFor timed out");
            } else {
                remaining.push(spec);
            }
        }
        self.waits = remaining;
    }

    fn events_after(&self, since: i64) -> Object {
        let mut list = Vec::new();
        let mut last = since;
        for ev in &self.events {
            if ev.id > since {
                list.push(Value::Object(ev.data.clone()));
                last = ev.id;
            }
        }
        let mut out = Object::new();
        out.insert("events", Value::Array(list));
        out.insert("lastId", last);
        out
    }

    fn events_request(&mut self, params: &Object, reply: ControlReply) {
        let since = params.value("since").to_integer_or(0);
        let wait_ms = params
            .value("waitMs")
            .to_integer_or(0)
            .clamp(0, MAX_WAIT_TIMEOUT_MS as i64) as u64;
        let has_newer = self.events.iter().any(|e| e.id > since);
        if has_newer || wait_ms == 0 {
            reply.ok(self.events_after(since));
            return;
        }
        let deadline_ms = self.clock.monotonic_ms().saturating_add(wait_ms);
        self.event_waits.push(EventWait {
            since,
            deadline_ms,
            reply,
        });
    }

    fn flush_event_waits(&mut self) {
        let now = self.clock.monotonic_ms();
        let mut remaining = Vec::with_capacity(self.event_waits.len());
        let pending = std::mem::take(&mut self.event_waits);
        for wait in pending {
            if !wait.reply.connected() {
                continue;
            }
            let has_newer = self.events.iter().any(|e| e.id > wait.since);
            if has_newer || now >= wait.deadline_ms {
                wait.reply.ok(self.events_after(wait.since));
            } else {
                remaining.push(wait);
            }
        }
        self.event_waits = remaining;
    }
}
