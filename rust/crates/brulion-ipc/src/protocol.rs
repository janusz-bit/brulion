//! The remote control protocol of the running app (`controlprotocol.h`; docs/CLI.md "Remote
//! control"): JSON lines on a socket of its own, for AI agents and scripts through
//! `brulion-cli app …`.
//!
//! ```text
//! request   {"id": 1, "method": "state", "params": {}}       id: a number or a string; params optional
//! response  {"id": 1, "ok": true, "result": {…}}
//!           {"id": 1, "ok": false, "error": {"code": "bad_params", "message": "…", "details"?: {…}}}
//! ```
//!
//! One request per line (UTF-8, at most [`MAX_LINE_BYTES`]); a line that is no request gets a
//! response with the id it had, else `null`. Error codes are stable ([`control_error`]); the
//! messages are for people (English) and are the C++'s, character for character. This module
//! holds what both ends share: parsing and encoding, the methods and their parameters
//! ([`check_request`] refuses unknown methods, unknown parameters and wrong types before the app
//! runs anything), targets (`{handle}` | `{x, y}` | `{text, objectName, type}`), modifiers, route
//! matching, and the checks of who is at the other end ([`trusted_peer`], [`listener_problem`])
//! and where a socket may be ([`folder_problem`]).

use std::sync::OnceLock;

use brulion_qtjson::{JsonFormat, Object, Value, parse, to_json, value_eq};
use brulion_util::strings::utf16_len;
use unicode_properties::{GeneralCategory, UnicodeGeneralCategory};

/// The protocol's version (`hello`: "protocol"); bumped when a method changes incompatibly.
pub const CONTROL_PROTOCOL_VERSION: i64 = 1;
/// The longest request line accepted (a longer one closes the connection after an error): ACP's.
pub const MAX_LINE_BYTES: usize = 16 * 1024 * 1024;
/// The longest client name `hello` takes (longer is cut).
pub const MAX_CLIENT_NAME: usize = 64;

/// The control socket's name for the single-instance key: the same folder, `-control` appended.
pub fn control_key_for(single_instance_key: &str) -> String {
    format!("{single_instance_key}-control")
}

// ---- Who is at the other end, and where a socket may be --------------------------------------

/// What a folder is, as `lstat` says (a symbolic link is not followed).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FolderFacts {
    pub is_dir: bool,
    /// The owner's uid.
    pub uid: i64,
    /// `st_mode`.
    pub mode: u32,
}

/// `QDir::isAbsolutePath` of a socket key.
fn is_absolute(key: &str) -> bool {
    let b = key.as_bytes();
    key.starts_with('/')
        || (b.len() >= 3
            && b[0].is_ascii_alphabetic()
            && b[1] == b':'
            && (b[2] == b'/' || b[2] == b'\\'))
}

/// Why a socket of the app must not be at `key` ("" when it may): it lives only in a folder of
/// this user that nobody else can write to (a real folder, not a symbolic link) — never a bare
/// name, which would go into the shared temp folder, where another user could take the name
/// first. `what` names the socket in the reason; `facts` is the folder's `lstat` (`None`: it
/// cannot be told, which is a refusal), `own_uid` this process's effective uid. Windows has no
/// folder to check (`facts` is not asked for there: pass `None` and `check_folder = false`).
pub fn folder_problem(
    key: &str,
    what: &str,
    facts: Option<FolderFacts>,
    own_uid: i64,
    check_folder: bool,
) -> String {
    if !is_absolute(key) {
        return format!(
            "There is no private runtime folder ($XDG_RUNTIME_DIR): {what} does not listen in the shared temporary folder"
        );
    }
    if !check_folder {
        return String::new();
    }
    let folder = match key.rfind('/') {
        Some(0) => "/".to_owned(),
        Some(slash) => key[..slash].to_owned(),
        None => ".".to_owned(),
    };
    let Some(facts) = facts.filter(|f| f.is_dir) else {
        return format!("{folder} is not a folder (a symbolic link is not used for {what})");
    };
    if facts.uid != own_uid {
        return format!(
            "{folder} belongs to another user: {what} listens only in the user's own runtime folder"
        );
    }
    if facts.mode & 0o077 != 0 {
        return format!(
            "Others can access {folder}: {what} listens only in a folder only the user can access"
        );
    }
    String::new()
}

/// [`folder_problem`] of the control socket.
pub fn control_folder_problem(
    key: &str,
    facts: Option<FolderFacts>,
    own_uid: i64,
    check_folder: bool,
) -> String {
    folder_problem(key, "the remote control", facts, own_uid, check_folder)
}

/// May the process at the other end of a connection (`uid`: its peer uid, -1 when it could not be
/// told) talk with this user's (`own`)? Only the same user — credentials that cannot be read
/// count as a stranger's (Linux and Windows; on another system uids are not known and the socket
/// file's permissions decide: see [`trusted_peer_lenient`]).
pub fn trusted_peer(uid: i64, own: i64) -> bool {
    uid >= 0 && uid == own
}

/// The rule of a system that cannot tell uids (`uid` or `own` below 0): trusted.
pub fn trusted_peer_lenient(uid: i64, own: i64) -> bool {
    uid < 0 || own < 0 || uid == own
}

/// Why a client must not talk to the process listening at `key` (`uid`: its peer uid), "" when
/// it may ([`trusted_peer`]).
pub fn listener_problem(uid: i64, own: i64, key: &str) -> String {
    if trusted_peer(uid, own) {
        String::new()
    } else if uid < 0 {
        format!("Could not tell who listens at {key}")
    } else {
        format!("Another user (uid {uid}) listens at {key}: not this user's Brulion")
    }
}

// ---- Requests and responses ----------------------------------------------------------------------

/// A request that passed [`parse_request`].
#[derive(Clone, Debug, PartialEq)]
pub struct ControlRequest {
    /// A number or a string (null when the line had none).
    pub id: Value,
    pub method: String,
    pub params: Object,
    /// Who the connection is (the server fills it in): its grant's client name, else what its
    /// `hello {client}` said ("" when nothing named it).
    pub client: String,
    /// The connection showed a grant's token (`hello {token}`).
    pub granted: bool,
    /// That token ("" none).
    pub grant: String,
    /// The grant covers only the chat's methods.
    pub chat_only: bool,
    /// The grant covers only the webhooks' method.
    pub hook_only: bool,
    /// The grant covers only the methods a device of the agent sharing needs.
    pub share_only: bool,
}

impl ControlRequest {
    /// A request with no connection's facts (what `checkRequest` is given).
    pub fn new(id: Value, method: &str, params: Object) -> ControlRequest {
        ControlRequest {
            id,
            method: method.to_owned(),
            params,
            client: String::new(),
            granted: false,
            grant: String::new(),
            chat_only: false,
            hook_only: false,
            share_only: false,
        }
    }
}

/// Stable error codes.
pub mod control_error {
    /// The line is no JSON.
    pub const PARSE_ERROR: &str = "parse_error";
    /// No object, no method, a bad id or params.
    pub const INVALID_REQUEST: &str = "invalid_request";
    pub const UNKNOWN_METHOD: &str = "unknown_method";
    /// Unknown parameter, wrong type, missing one.
    pub const BAD_PARAMS: &str = "bad_params";
    /// No notebook open, no window yet.
    pub const NOT_READY: &str = "not_ready";
    /// No such item, page, block, command.
    pub const NOT_FOUND: &str = "not_found";
    /// The item of a handle is gone.
    pub const STALE_HANDLE: &str = "stale_handle";
    /// The item cannot be scrolled into the window.
    pub const OFF_SCREEN: &str = "off_screen";
    /// Several pages have that name.
    pub const AMBIGUOUS: &str = "ambiguous_ref";
    /// A disabled command, another notebook.
    pub const REFUSED: &str = "refused";
    /// `waitFor`'s condition was not met in time.
    pub const TIMEOUT: &str = "timeout";
    /// Could not be done (a screenshot not saved).
    pub const FAILED: &str = "failed";
    /// A conversation's turn runs: wait for it or stop it first.
    pub const BUSY: &str = "busy";
    /// The page is encrypted and locked: the user unlocks it in the app, then try again.
    pub const NOTE_LOCKED: &str = "note_locked";
    /// The page is encrypted, and whoever would write has no key to it.
    pub const NOTE_ENCRYPTED: &str = "note_encrypted";
    /// The note changed while it was written: nothing was written, try again.
    pub const CONFLICT: &str = "conflict";
    /// The connection is not let in.
    pub const UNAUTHORIZED: &str = "unauthorized";
}

/// Why a line is no request, or a request is refused: what goes into an error response.
#[derive(Clone, Debug, PartialEq)]
pub struct ControlFailure {
    pub id: Value,
    pub code: String,
    pub message: String,
    pub details: Object,
}

impl ControlFailure {
    fn new(id: Value, code: &str, message: String) -> ControlFailure {
        ControlFailure {
            id,
            code: code.to_owned(),
            message,
            details: Object::new(),
        }
    }

    /// The response line (without the line break) for this failure.
    pub fn encode(&self) -> Vec<u8> {
        encode_error(&self.id, &self.code, &self.message, &self.details)
    }
}

/// Parses one request line (without the line break). A failure carries the request's id when it
/// had one (`parse_error` / `invalid_request`).
pub fn parse_request(raw_line: &[u8]) -> Result<ControlRequest, Box<ControlFailure>> {
    let fail = |id: Value, code: &str, message: String| {
        Err(Box::new(ControlFailure::new(id, code, message)))
    };
    if raw_line.len() > MAX_LINE_BYTES {
        return fail(
            Value::Null,
            control_error::INVALID_REQUEST,
            format!("The request is longer than {MAX_LINE_BYTES} bytes"),
        );
    }
    let doc = match parse(trim_ascii(raw_line)) {
        Ok(doc) => doc,
        Err(e) => {
            return fail(
                Value::Null,
                control_error::PARSE_ERROR,
                format!("Not JSON: {}", e.error_string()),
            );
        }
    };
    let Value::Object(o) = doc else {
        return fail(
            Value::Null,
            control_error::INVALID_REQUEST,
            "A request is one JSON object".to_owned(),
        );
    };
    let id = o.value("id");
    if !id.is_undefined() && !id.is_null() && !id.is_string() && !id.is_double() {
        return fail(
            Value::Null,
            control_error::INVALID_REQUEST,
            "The id is a number or a string".to_owned(),
        );
    }
    let id = if id.is_undefined() {
        Value::Null
    } else {
        id.clone()
    };
    let method = o.value("method");
    if !method.is_string() || method.to_qstring().is_empty() {
        return fail(
            id,
            control_error::INVALID_REQUEST,
            "The request has no method".to_owned(),
        );
    }
    let params = o.value("params");
    if !params.is_undefined() && !params.is_null() && !params.is_object() {
        return fail(
            id,
            control_error::INVALID_REQUEST,
            "params is an object".to_owned(),
        );
    }
    for key in o.keys() {
        if !matches!(key, "id" | "method" | "params" | "jsonrpc") {
            return fail(
                id,
                control_error::INVALID_REQUEST,
                format!("Unknown request field {key}"),
            );
        }
    }
    Ok(ControlRequest::new(
        id,
        &method.to_qstring(),
        params.as_object().cloned().unwrap_or_default(),
    ))
}

/// `QByteArray::trimmed()`.
fn trim_ascii(bytes: &[u8]) -> &[u8] {
    let is_space = |b: &u8| matches!(*b, b' ' | b'\t' | b'\n' | 0x0B | 0x0C | b'\r');
    let start = bytes
        .iter()
        .position(|b| !is_space(b))
        .unwrap_or(bytes.len());
    let end = bytes
        .iter()
        .rposition(|b| !is_space(b))
        .map_or(start, |p| p + 1);
    &bytes[start..end]
}

fn compact(o: Object) -> Vec<u8> {
    to_json(&Value::Object(o), JsonFormat::Compact).into_bytes()
}

/// A request line (without the line break).
pub fn encode_request(id: &Value, method: &str, params: &Object) -> Vec<u8> {
    let mut o = Object::new();
    o.insert("id", id.clone());
    o.insert("method", method);
    if !params.is_empty() {
        o.insert("params", Value::Object(params.clone()));
    }
    compact(o)
}

/// A success response line (without the line break).
pub fn encode_result(id: &Value, result: &Value) -> Vec<u8> {
    let mut o = Object::new();
    o.insert("id", id.clone());
    o.insert("ok", true);
    o.insert("result", result.clone());
    compact(o)
}

/// An error response line (without the line break).
pub fn encode_error(id: &Value, code: &str, message: &str, details: &Object) -> Vec<u8> {
    let mut error = Object::new();
    error.insert("code", code);
    error.insert("message", message);
    if !details.is_empty() {
        error.insert("details", Value::Object(details.clone()));
    }
    let mut o = Object::new();
    o.insert("id", id.clone());
    o.insert("ok", false);
    o.insert("error", Value::Object(error));
    compact(o)
}

// ---- Methods -------------------------------------------------------------------------------------

/// What a parameter holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParamType {
    String,
    Integer,
    Number,
    Bool,
    /// `navigate`'s route: a view name or a route object.
    StringOrObject,
    /// `"ctrl+shift"` or `["ctrl", "shift"]` ([`parse_modifiers`]).
    Modifiers,
    /// `drag`'s from/to: a target object.
    Target,
    /// Any JSON value (`set`'s and `setProperty`'s value; null too).
    Json,
    /// A JSON object (`theme`'s tokens).
    Object,
    /// `"a, b"` or `["a", "b"]` (`load`'s permissions).
    StringList,
}

/// A parameter of a method.
#[derive(Clone, Debug, PartialEq)]
pub struct ParamSpec {
    pub name: &'static str,
    pub kind: ParamType,
    pub required: bool,
    /// String: one of these (lower case).
    pub values: &'static [&'static str],
    /// Integer, Number.
    pub min: f64,
    pub max: f64,
}

/// A method of the protocol.
#[derive(Clone, Debug, PartialEq)]
pub struct MethodSpec {
    pub name: &'static str,
    pub params: Vec<ParamSpec>,
    /// Takes a target at the top level (`click` …); `target_required`: one must be given.
    pub target: bool,
    pub target_required: bool,
    /// One line, English.
    pub summary: &'static str,
    /// A method of the AI chat: one a chat grant may call.
    pub chat: bool,
    /// The webhooks' method (`chatHook`): only a connection with a hook grant may call it, and
    /// such a connection nothing else.
    pub hook: bool,
    /// A method of the AI chat the agent sharing's grant may call.
    pub share: bool,
}

fn param(name: &'static str, kind: ParamType, required: bool) -> ParamSpec {
    ParamSpec {
        name,
        kind,
        required,
        values: &[],
        min: -1e9,
        max: 1e9,
    }
}

fn range(name: &'static str, kind: ParamType, min: f64, max: f64) -> ParamSpec {
    ParamSpec {
        min,
        max,
        ..param(name, kind, false)
    }
}

fn one_of(name: &'static str, values: &'static [&'static str]) -> ParamSpec {
    ParamSpec {
        values,
        ..param(name, ParamType::String, false)
    }
}

const TARGET_FIELDS: [&str; 7] = ["handle", "x", "y", "text", "objectName", "type", "exact"];

fn target_params() -> Vec<ParamSpec> {
    vec![
        param("handle", ParamType::String, false),
        range("x", ParamType::Number, -100_000.0, 100_000.0),
        range("y", ParamType::Number, -100_000.0, 100_000.0),
        param("text", ParamType::String, false),
        param("objectName", ParamType::String, false),
        param("type", ParamType::String, false),
        param("exact", ParamType::Bool, false),
    ]
}

fn method(name: &'static str, summary: &'static str, params: Vec<ParamSpec>) -> MethodSpec {
    MethodSpec {
        name,
        params,
        target: false,
        target_required: false,
        summary,
        chat: false,
        hook: false,
        share: false,
    }
}

fn target_method(
    name: &'static str,
    summary: &'static str,
    params: Vec<ParamSpec>,
    required: bool,
) -> MethodSpec {
    let mut all = target_params();
    all.extend(params);
    MethodSpec {
        target: true,
        target_required: required,
        params: all,
        ..method(name, summary, Vec::new())
    }
}

fn chat_method(m: MethodSpec, share: bool) -> MethodSpec {
    MethodSpec {
        chat: true,
        share,
        ..m
    }
}

fn type_name(kind: ParamType) -> &'static str {
    match kind {
        ParamType::String => "a string",
        ParamType::Integer => "a whole number",
        ParamType::Number => "a number",
        ParamType::Bool => "true or false",
        ParamType::StringOrObject => "a string or an object",
        ParamType::Modifiers => "modifier names (\"ctrl+shift\" or [\"ctrl\", \"shift\"])",
        ParamType::Target => "a target object ({handle}, {x, y} or {text, objectName, type})",
        ParamType::Json => "a JSON value",
        ParamType::Object => "an object",
        ParamType::StringList => "names (\"a, b\" or [\"a\", \"b\"])",
    }
}

/// Every method of the protocol, in documentation order.
pub fn control_methods() -> &'static [MethodSpec] {
    static METHODS: OnceLock<Vec<MethodSpec>> = OnceLock::new();
    METHODS.get_or_init(build_methods)
}

/// The method of that name.
pub fn find_control_method(name: &str) -> Option<&'static MethodSpec> {
    control_methods().iter().find(|m| m.name == name)
}

fn build_methods() -> Vec<MethodSpec> {
    use ParamType as T;
    let devices: &'static [&'static str] = &["mouse", "touch"];
    let buttons: &'static [&'static str] = &["left", "right", "middle"];
    let destinations: &'static [&'static str] = &["new", "continue"];
    let mut out = vec![
        method(
            "hello",
            "The protocol version, the app's version and the methods; names the client, shows a grant's token",
            vec![
                param("client", T::String, false),
                param("token", T::String, false),
            ],
        ),
        method(
            "state",
            "What the app shows: status, notebook, routes, focus, the edited block, toasts, window",
            vec![],
        ),
        method(
            "navigate",
            "Show a route ({view, …} or a view name); side: in the side panel",
            vec![
                param("route", T::StringOrObject, true),
                param("side", T::Bool, false),
            ],
        ),
        method(
            "open",
            "Open a page, a line, a block or a daily note by a ref as brulion-cli takes it (default: today)",
            vec![
                param("ref", T::String, false),
                range("line", T::Integer, 0.0, 1e7),
                param("blockId", T::String, false),
                param("heading", T::String, false),
                param("side", T::Bool, false),
            ],
        ),
        method(
            "commands",
            "The command palette's commands (id, title, enabled, shortcut)",
            vec![],
        ),
        method(
            "command",
            "Run a command of the palette by its id (arg: optional command argument)",
            vec![param("id", T::String, true), param("arg", T::String, false)],
        ),
        method(
            "capture",
            "Save a text with quick capture (today's journal; a date makes a task)",
            vec![param("text", T::String, true)],
        ),
        method(
            "screenshot",
            "Save the window as a PNG (path: absolute, .png; default: the runtime folder)",
            vec![param("path", T::String, false)],
        ),
        method(
            "find",
            "Items by text, objectName or QML type, topmost first, with handles",
            vec![
                param("text", T::String, false),
                param("objectName", T::String, false),
                param("type", T::String, false),
                param("exact", T::Bool, false),
                param("visibleOnly", T::Bool, false),
                param("within", T::String, false),
                range("limit", T::Integer, 1.0, 1000.0),
            ],
        ),
        target_method(
            "click",
            "Click (or tap) a target",
            vec![
                one_of("button", buttons),
                param("modifiers", T::Modifiers, false),
                one_of("device", devices),
            ],
            true,
        ),
        target_method(
            "longPress",
            "Press and hold a target",
            vec![
                range("ms", T::Integer, 100.0, 10000.0),
                one_of("device", devices),
            ],
            true,
        ),
        target_method(
            "doubleClick",
            "Double-click (or double-tap) a target",
            vec![
                one_of("button", buttons),
                param("modifiers", T::Modifiers, false),
                one_of("device", devices),
            ],
            true,
        ),
        method(
            "drag",
            "Drag from one target to another",
            vec![
                param("from", T::Target, true),
                param("to", T::Target, true),
                range("holdMs", T::Integer, 0.0, 10000.0),
                one_of("button", buttons),
                param("modifiers", T::Modifiers, false),
                one_of("device", devices),
            ],
        ),
        target_method(
            "scroll",
            "Scroll at a target (default: the window's middle) by dx, dy pixels",
            vec![
                range("dx", T::Number, -100_000.0, 100_000.0),
                range("dy", T::Number, -100_000.0, 100_000.0),
                one_of("device", devices),
            ],
            false,
        ),
        method(
            "type",
            "Type text with key events into the focused item",
            vec![param("text", T::String, true)],
        ),
        method(
            "paste",
            "Paste into the focused item as from the clipboard: html (text/html, converted to Markdown in a note) and text (text/plain); plain: the text alone, as Ctrl+Shift+V",
            vec![
                param("html", T::String, false),
                param("text", T::String, false),
                param("plain", T::Bool, false),
            ],
        ),
        method(
            "key",
            "Press keys: \"Ctrl+K\", \"Escape\", \"Shift+Tab, Return\"",
            vec![
                param("sequence", T::String, true),
                range("count", T::Integer, 1.0, 100.0),
            ],
        ),
        method(
            "waitFor",
            "Wait until a route shows, an item (text, objectName, type, handle) is shown or gone, or the app is idle",
            vec![
                param("route", T::StringOrObject, false),
                param("text", T::String, false),
                param("objectName", T::String, false),
                param("type", T::String, false),
                param("exact", T::Bool, false),
                param("handle", T::String, false),
                param("idle", T::Bool, false),
                param("gone", T::Bool, false),
                range("ms", T::Integer, 0.0, 120_000.0),
            ],
        ),
        method("quit", "Quit the app", vec![]),
        // Live changes (docs/CLI.md "Live changes").
        method(
            "eval",
            "Evaluate a Blood Scratch / REPL snippet in the running desktop app (read-only by default; returns blood_toolchain_unavailable when no Blood toolchain is installed)",
            vec![
                param("code", T::String, true),
                param("extension", T::String, false),
                param("allowWrite", T::Bool, false),
            ],
        ),
        method(
            "extensions",
            "Every plugin with its state (builtin, page, live), and the live ones",
            vec![],
        ),
        method(
            "load",
            "Load a WASM module (wasmBase64) as a live plugin for this run (privileged permissions stage for explicit UI approval; source/Luau is rejected with luau_removed)",
            vec![
                param("id", T::String, true),
                param("source", T::String, false),
                param("wasmBase64", T::String, false),
                param("title", T::String, false),
                param("permissions", T::StringList, false),
            ],
        ),
        method(
            "unload",
            "Take out a live plugin or discard a pending ephemeral approval (the page or built-in of its id runs again)",
            vec![param("id", T::String, true)],
        ),
        method(
            "pluginApply",
            "Atomically hot-swap a compiled WASM plugin (wasmBase64) in the running app with rollback on failure (privileged permissions still require explicit UI approval)",
            vec![
                param("id", T::String, true),
                param("wasmBase64", T::String, true),
                param("title", T::String, false),
                param("permissions", T::StringList, false),
            ],
        ),
        method(
            "pluginExport",
            "Export an active ephemeral session WASM plugin into a durable vault note under Plugins/ (never auto-approves in ext-approvals.json)",
            vec![
                param("id", T::String, true),
                param("title", T::String, false),
                param("out", T::String, false),
                param("raw", T::Bool, false),
                param("link", T::Bool, false),
            ],
        ),
        method(
            "runtimeInspect",
            "Inspect loaded plugins, generations, ABI support, and active effects",
            vec![],
        ),
        method(
            "pluginDocsList",
            "List embedded README and topic documentation summaries for loaded plugins",
            vec![],
        ),
        method(
            "pluginDocsRead",
            "Read a plugin's embedded README or topic markdown (or heading outline/section) without executing guest code",
            vec![
                param("id", T::String, true),
                param("topic", T::String, false),
                param("outline", T::Bool, false),
                param("section", T::String, false),
            ],
        ),
        method(
            "pluginsProfileGet",
            "Inspect the resolved 4-layer plugin profile, switchedTools, seams, middleware chains, and presets",
            vec![
                param("projectId", T::String, false),
                param("threadId", T::String, false),
                param("presetId", T::String, false),
                param("notesAccess", T::Bool, false),
                param("readOnly", T::Bool, false),
                param("restrictedMode", T::Bool, false),
            ],
        ),
        method(
            "pluginsToolsetSet",
            "Set or clear a scoped plugin toolset override (global, notebook, project, or thread)",
            vec![
                ParamSpec {
                    values: &["global", "notebook", "project", "thread"],
                    ..param("scope", T::String, true)
                },
                param("scopeId", T::String, false),
                param("toolsetKey", T::String, true),
                param("enabled", T::Json, false),
            ],
        ),
        method(
            "agentsPresetsList",
            "List resolved built-in, notebook, device, and session agent presets",
            vec![],
        ),
        method("reload", "Load every plugin again (live ones stay)", vec![]),
        method(
            "console",
            "The plugin console's log lines after a line number",
            vec![
                range("since", T::Integer, 0.0, 1e15),
                range("limit", T::Integer, 1.0, 1000.0),
            ],
        ),
        method(
            "settings",
            "The device settings a live client may read and change",
            vec![],
        ),
        method(
            "set",
            "Change a setting (settings lists them)",
            vec![param("key", T::String, true), param("value", T::Json, true)],
        ),
        method(
            "theme",
            "The theme's overrides: set this client's tokens, clear them, or the token catalog",
            vec![
                param("tokens", T::Object, false),
                param("clear", T::Bool, false),
                param("catalog", T::Bool, false),
            ],
        ),
        method(
            "contributions",
            "The items extensions put into the UI (all, or one slot's)",
            vec![param("slot", T::String, false)],
        ),
        method(
            "inspect",
            "The window's item tree (or an item's) with handles, geometry and optionally properties",
            vec![
                param("handle", T::String, false),
                range("depth", T::Integer, 0.0, 8.0),
                param("properties", T::Bool, false),
                range("limit", T::Integer, 1.0, 2000.0),
            ],
        ),
        method(
            "setProperty",
            "Write a property of an item (its binding is removed; revert writes the old value)",
            vec![
                param("handle", T::String, true),
                param("name", T::String, true),
                param("value", T::Json, true),
            ],
        ),
        method(
            "events",
            "What happened in the app after an event id (routes, toasts, console, live changes, notes); waits up to wait ms for one",
            vec![
                range("since", T::Integer, 0.0, 1e15),
                range("wait", T::Integer, 0.0, 30000.0),
            ],
        ),
        method(
            "changes",
            "The live changes not reverted, oldest first",
            vec![],
        ),
        method(
            "revert",
            "Undo the live changes (of one client, or everyone's)",
            vec![param("who", T::String, false)],
        ),
    ];
    // The AI chat (docs/CLI.md "Conversations"): what an AI agent's chat grant may call — and,
    // `share`, the agent sharing's for the user's phone.
    out.push(chat_method(
        method(
            "chats",
            "The conversations, newest change first: path, name, partner, state, parent (parent: only its sub-conversations)",
            vec![param("parent", T::String, false), range("limit", T::Integer, 1.0, 500.0)],
        ),
        true,
    ));
    out.push(chat_method(
        method(
            "chatRead",
            "A conversation's messages from a position (0 the first), long texts cut with the offset to go on from",
            vec![
                param("path", T::String, true),
                range("from", T::Integer, 0.0, 1e7),
                range("limit", T::Integer, 1.0, 200.0),
                range("offset", T::Integer, 0.0, 1e9),
            ],
        ),
        true,
    ));
    out.push(chat_method(
        method(
            "chatStart",
            "Start a conversation with a partner (\"\" the assistant, acp:<id>, an extension's); its turn runs (wake: its end wakes the parent conversation; project: a thread of Code mode, in its folder or a worktree of it; notesAccess: grant Brulion notes MCP access; envMode: local, worktree, scratch, or same; id: taken once, a repeated one gets the first answer; from: the device that asks)",
            vec![
                param("text", T::String, true),
                param("partner", T::String, false),
                param("page", T::String, false),
                param("parent", T::String, false),
                param("wake", T::Bool, false),
                param("project", T::String, false),
                param("worktree", T::String, false),
                param("branch", T::String, false),
                param("notesAccess", T::Bool, false),
                one_of("envMode", &["local", "worktree", "scratch", "same"]),
                param("pictures", T::Json, false),
                param("id", T::String, false),
                param("from", T::String, false),
            ],
        ),
        true,
    ));
    out.push(chat_method(
        method(
            "chatSend",
            "Send a message into a conversation whose turn does not run (mode queue: in line after it; steer: now, its turn stopped first); its turn runs (wake: its end wakes the parent conversation; id: taken once, a repeated one gets the first answer; from: the device that asks)",
            vec![
                param("path", T::String, true),
                param("text", T::String, true),
                param("queue", T::Bool, false),
                one_of("mode", &["now", "queue", "steer"]),
                param("wake", T::Bool, false),
                param("pictures", T::Json, false),
                param("id", T::String, false),
                param("from", T::String, false),
            ],
        ),
        true,
    ));
    out.push(chat_method(
        method(
            "chatOption",
            "Set one of the AI agent's options of a conversation (its model, mode …) to a value of its choices (\"true\" / \"false\" for one that is on or off)",
            vec![param("path", T::String, true), param("option", T::String, true), param("value", T::String, true)],
        ),
        true,
    ));
    out.push(chat_method(
        method(
            "chatResume",
            "The messages held after a conversation's turn stopped or failed go on: the first is sent now",
            vec![param("path", T::String, true)],
        ),
        true,
    ));
    out.push(chat_method(
        method(
            "chatWait",
            "Wait up to ms for a conversation's turn to end: its answer, the question it waits on, or why it failed",
            vec![param("path", T::String, true), range("ms", T::Integer, 0.0, 600_000.0)],
        ),
        true,
    ));
    out.push(chat_method(
        method(
            "chatStop",
            "Stop a conversation's turn (nothing of it is written)",
            vec![param("path", T::String, true)],
        ),
        true,
    ));
    out.push(chat_method(
        method(
            "chatPartners",
            "Who may answer a conversation here: id, name, kind",
            vec![],
        ),
        true,
    ));
    out.push(chat_method(
        method(
            "chatLive",
            "The conversations whose turn runs, waits or asks (and those that ended lately), newest activity first, one in full (path): its answer being written, tools, plan, question; waits up to timeout ms for a revision past since",
            vec![
                range("since", T::Integer, -1.0, 1e15),
                range("timeout", T::Integer, 0.0, 60000.0),
                param("path", T::String, false),
            ],
        ),
        true,
    ));
    out.push(chat_method(
        method(
            "chatSchedules",
            "The scheduled conversations of the open notebook, with their next run",
            vec![],
        ),
        false,
    ));
    out.push(chat_method(
        method(
            "chatScheduleAdd",
            "Schedule a conversation: a prompt sent when the rule says (\"codziennie o 7:30\", \"co 3 godziny\", \"jutro o 8\")",
            vec![
                param("prompt", T::String, true),
                param("when", T::String, true),
                param("title", T::String, false),
                param("partner", T::String, false),
                one_of("destination", destinations),
                param("enabled", T::Bool, false),
            ],
        ),
        false,
    ));
    out.push(chat_method(
        method(
            "chatScheduleSet",
            "Change a scheduled conversation (the fields given)",
            vec![
                param("id", T::String, true),
                param("prompt", T::String, false),
                param("when", T::String, false),
                param("title", T::String, false),
                param("partner", T::String, false),
                one_of("destination", destinations),
                param("enabled", T::Bool, false),
            ],
        ),
        false,
    ));
    out.push(chat_method(
        method(
            "chatScheduleRemove",
            "Delete a scheduled conversation",
            vec![param("id", T::String, true)],
        ),
        false,
    ));
    out.push(chat_method(
        method(
            "chatScheduleRun",
            "Run a scheduled conversation now",
            vec![param("id", T::String, true)],
        ),
        false,
    ));
    out.push(chat_method(
        method(
            "chatRequestSecret",
            "Ask the user for a secret (a token, a password, a PIN) in a private card of the conversation; waits up to ms for it: an owner-only file holding it (delivery file) or the value itself (delivery value)",
            vec![
                param("label", T::String, true),
                param("reason", T::String, false),
                param("placeholder", T::String, false),
                param("url", T::String, false),
                one_of("delivery", &["file", "value"]),
                range("ms", T::Integer, 0.0, 900_000.0),
                param("path", T::String, false),
            ],
        ),
        false,
    ));
    out.push(chat_method(
        method(
            "chatNotify",
            "Show the user a notification: text, a title, the page a click opens (default the conversation); at most 10 of a conversation an hour",
            vec![
                param("text", T::String, true),
                param("title", T::String, false),
                param("page", T::String, false),
                param("path", T::String, false),
            ],
        ),
        false,
    ));
    // The user's answer to the question a conversation's turn waits on: never an AI agent's.
    out.push(MethodSpec {
        share: true,
        ..method(
            "chatAnswer",
            "Answer the question a conversation's turn waits on with one of its options",
            vec![
                param("path", T::String, true),
                param("option", T::String, true),
            ],
        )
    });
    // Deleting or renaming a conversation: allowed for the user and paired remote devices (share),
    // never for an AI agent's own chat grant.
    out.push(MethodSpec {
        share: true,
        ..method(
            "chatDelete",
            "Stop any live agent session for a conversation and delete the thread",
            vec![param("path", T::String, true)],
        )
    });
    out.push(MethodSpec {
        share: true,
        ..method(
            "chatRename",
            "Rename a conversation thread",
            vec![
                param("path", T::String, true),
                param("title", T::String, true),
            ],
        )
    });
    // A webhook's request: only for the app's own hook server.
    out.push(MethodSpec {
        hook: true,
        ..method(
            "chatHook",
            "A webhook's request for a scheduled conversation (brulion-cli app hooks serve, with the app's hook grant)",
            vec![
                param("token", T::String, true),
                param("text", T::String, false),
                one_of("kind", &["empty", "text", "json", "form"]),
                range("bytes", T::Integer, 0.0, 1e9),
                param("cut", T::Bool, false),
            ],
        )
    });
    out
}

fn bad_params(request: &ControlRequest, message: String, param: &str) -> ControlFailure {
    let mut failure = ControlFailure::new(request.id.clone(), control_error::BAD_PARAMS, message);
    if !param.is_empty() {
        failure.details.insert("param", param);
    }
    failure
}

/// `QString::arg(double)`: six significant digits, `'g'`.
fn number_text(v: f64) -> String {
    brulion_qt::number_g(v, 6)
}

/// Why `v` is no valid value of the parameter `p` of `request`.
fn check_param(request: &ControlRequest, p: &ParamSpec, v: &Value) -> Option<ControlFailure> {
    let ok = match p.kind {
        ParamType::String => v.is_string(),
        ParamType::Integer => v.is_double() && v.to_double().floor() == v.to_double(),
        ParamType::Number => v.is_double() && v.to_double().is_finite(),
        ParamType::Bool => v.is_bool(),
        ParamType::StringOrObject => v.is_string() || v.is_object(),
        ParamType::Modifiers => parse_modifiers(v).is_some(),
        ParamType::Target | ParamType::Object => v.is_object(),
        ParamType::Json => !v.is_undefined(),
        ParamType::StringList => {
            v.is_string() || v.as_array().is_some_and(|a| a.iter().all(Value::is_string))
        }
    };
    if !ok {
        return Some(bad_params(
            request,
            format!("{} is {}", p.name, type_name(p.kind)),
            p.name,
        ));
    }
    if matches!(p.kind, ParamType::Integer | ParamType::Number)
        && (v.to_double() < p.min || v.to_double() > p.max)
    {
        return Some(bad_params(
            request,
            format!(
                "{} is between {} and {}",
                p.name,
                number_text(p.min),
                number_text(p.max)
            ),
            p.name,
        ));
    }
    if !p.values.is_empty()
        && !p
            .values
            .contains(&brulion_util::unicode::to_lower(&v.to_qstring()).as_str())
    {
        return Some(bad_params(
            request,
            format!("{} is one of: {}", p.name, p.values.join(", ")),
            p.name,
        ));
    }
    if p.kind == ParamType::Target {
        let target = v.as_object().cloned().unwrap_or_default();
        let why = check_target(&target, true);
        if !why.is_empty() {
            return Some(bad_params(request, format!("{}: {}", p.name, why), p.name));
        }
        for key in target.keys() {
            if !TARGET_FIELDS.contains(&key) {
                return Some(bad_params(
                    request,
                    format!("{} has no field {}", p.name, key),
                    p.name,
                ));
            }
        }
    }
    None
}

/// What a target object names, after [`check_target`] accepted it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TargetKind {
    None,
    Handle,
    Point,
    Selector,
}

/// The kind of a target object.
pub fn target_kind(object: &Object) -> TargetKind {
    if object.contains_key("handle") {
        TargetKind::Handle
    } else if object.contains_key("x") || object.contains_key("y") {
        TargetKind::Point
    } else if object.contains_key("text")
        || object.contains_key("objectName")
        || object.contains_key("type")
    {
        TargetKind::Selector
    } else {
        TargetKind::None
    }
}

/// A target is `{handle}`, or `{x, y}` (window coordinates), or a selector with at least one of
/// `text`, `objectName`, `type` (plus `exact`); never two kinds at once. "" when fine, else why
/// not (`required`: an empty object is refused too).
pub fn check_target(object: &Object, required: bool) -> String {
    let handle = object.contains_key("handle");
    let point = object.contains_key("x") || object.contains_key("y");
    let selector = object.contains_key("text")
        || object.contains_key("objectName")
        || object.contains_key("type");
    if usize::from(handle) + usize::from(point) + usize::from(selector) > 1 {
        return "Give one target: a handle, x and y, or text / objectName / type".to_owned();
    }
    if point && !(object.value("x").is_double() && object.value("y").is_double()) {
        return "A point needs both x and y (numbers, window coordinates)".to_owned();
    }
    if handle
        && (!object.value("handle").is_string() || object.value("handle").to_qstring().is_empty())
    {
        return "handle is a string from find".to_owned();
    }
    for key in ["text", "objectName", "type"] {
        if object.contains_key(key)
            && (!object.value(key).is_string() || object.value(key).to_qstring().is_empty())
        {
            return format!("{key} is a non-empty string");
        }
    }
    if object.contains_key("exact") && !selector {
        return "exact goes with text / objectName / type".to_owned();
    }
    if required && !handle && !point && !selector {
        return "A target is needed: a handle (from find), x and y, or text / objectName / type"
            .to_owned();
    }
    String::new()
}

/// Checks a request before running it: the method exists, its parameters are known, of the
/// right type and present when required, a target is well formed. `None` = fine.
pub fn check_request(request: &ControlRequest) -> Option<ControlFailure> {
    let Some(spec) = find_control_method(&request.method) else {
        let mut failure = ControlFailure::new(
            request.id.clone(),
            control_error::UNKNOWN_METHOD,
            format!("Unknown method {}", request.method),
        );
        let names: Vec<Value> = control_methods()
            .iter()
            .map(|m| Value::from(m.name))
            .collect();
        failure.details.insert("methods", Value::Array(names));
        return Some(failure);
    };
    let params = &request.params;
    for (key, value) in params.iter() {
        let key = key.as_str();
        let Some(p) = spec.params.iter().find(|p| p.name == key) else {
            return Some(bad_params(
                request,
                format!("{} takes no parameter {}", spec.name, key),
                key,
            ));
        };
        if let Some(problem) = check_param(request, p, value) {
            return Some(problem);
        }
    }
    for p in &spec.params {
        if p.required && !params.contains_key(p.name) {
            return Some(bad_params(
                request,
                format!("{} needs {}", spec.name, p.name),
                p.name,
            ));
        }
    }
    if spec.target {
        let why = check_target(params, spec.target_required);
        if !why.is_empty() {
            return Some(bad_params(request, why, ""));
        }
    }
    if spec.name == "find" {
        let why = check_target(params, false);
        if target_kind(params) != TargetKind::Selector || !why.is_empty() {
            let message = if why.is_empty() {
                "find needs text, objectName or type".to_owned()
            } else {
                why
            };
            return Some(bad_params(request, message, ""));
        }
    }
    if spec.name == "waitFor" {
        // The item's fields: all but route, idle, gone and ms.
        let mut item = params.clone();
        for key in ["route", "idle", "gone", "ms"] {
            item.remove(key);
        }
        let why = check_target(&item, false);
        if !why.is_empty() {
            return Some(bad_params(request, why, ""));
        }
        let has_item = target_kind(&item) != TargetKind::None;
        if !params.contains_key("route") && !params.value("idle").to_bool() && !has_item {
            return Some(bad_params(
                request,
                "waitFor needs a condition: route, text, objectName, type, handle or idle"
                    .to_owned(),
                "",
            ));
        }
        if params.contains_key("gone") && !has_item {
            return Some(bad_params(
                request,
                "gone goes with an item: text, objectName, type or handle".to_owned(),
                "gone",
            ));
        }
    }
    let text = |key: &str| params.value(key).to_qstring();
    if spec.name == "key" && text("sequence").trim().is_empty() {
        return Some(bad_params(
            request,
            "sequence names keys, e.g. \"Ctrl+K\" or \"Escape\"".to_owned(),
            "sequence",
        ));
    }
    if spec.name == "scroll"
        && params.value("dx").to_double() == 0.0
        && params.value("dy").to_double() == 0.0
    {
        return Some(bad_params(
            request,
            "scroll needs dx or dy: pixels, not 0 (positive: down, right)".to_owned(),
            "dy",
        ));
    }
    if spec.name == "type" && utf16_len(&text("text")) > 20000 {
        return Some(bad_params(
            request,
            "type takes at most 20000 characters at once".to_owned(),
            "text",
        ));
    }
    if spec.name == "eval" && text("code").trim().is_empty() {
        return Some(bad_params(request, "eval needs code".to_owned(), "code"));
    }
    if spec.name == "load" {
        let has_source = !text("source").trim().is_empty();
        let has_wasm = !text("wasmBase64").trim().is_empty();
        if has_source {
            return Some(bad_params(
                request,
                "luau_removed: load accepts wasmBase64 only (Luau source was removed in Plugin Kernel Stage 2)".to_owned(),
                "source",
            ));
        }
        if !has_wasm {
            return Some(bad_params(
                request,
                "load needs the plugin's wasmBase64".to_owned(),
                "wasmBase64",
            ));
        }
    }
    if spec.name == "pluginApply" {
        if text("id").trim().is_empty() {
            return Some(bad_params(
                request,
                "pluginApply needs the plugin's id".to_owned(),
                "id",
            ));
        }
        if text("wasmBase64").trim().is_empty() {
            return Some(bad_params(
                request,
                "pluginApply needs the plugin's wasmBase64".to_owned(),
                "wasmBase64",
            ));
        }
    }
    if spec.name == "pluginExport" {
        if text("id").trim().is_empty() {
            return Some(bad_params(
                request,
                "pluginExport needs the plugin's id".to_owned(),
                "id",
            ));
        }
        if params.value("raw").to_bool() && params.value("link").to_bool() {
            return Some(bad_params(
                request,
                "pluginExport takes raw or link, not both".to_owned(),
                "link",
            ));
        }
    }
    if spec.name == "pluginDocsRead" && text("id").trim().is_empty() {
        return Some(bad_params(
            request,
            "pluginDocsRead needs the plugin's id".to_owned(),
            "id",
        ));
    }
    if spec.name == "pluginsToolsetSet" {
        if text("toolsetKey").trim().is_empty() {
            return Some(bad_params(
                request,
                "pluginsToolsetSet needs toolsetKey".to_owned(),
                "toolsetKey",
            ));
        }
        if params.contains_key("enabled") {
            let v = params.value("enabled");
            if !v.is_null() && !v.is_bool() {
                return Some(bad_params(
                    request,
                    "enabled must be true, false, or null".to_owned(),
                    "enabled",
                ));
            }
        }
    }
    if spec.name == "theme" && params.contains_key("tokens") && params.value("clear").to_bool() {
        return Some(bad_params(
            request,
            "theme takes tokens or clear, not both".to_owned(),
            "clear",
        ));
    }
    if spec.name == "paste" {
        let html = text("html");
        let plain_text = text("text");
        if html.is_empty() && plain_text.is_empty() {
            return Some(bad_params(
                request,
                "paste needs html or text: what the clipboard holds".to_owned(),
                "text",
            ));
        }
        if params.value("plain").to_bool() && plain_text.is_empty() {
            return Some(bad_params(
                request,
                "a plain paste pastes text: give text".to_owned(),
                "text",
            ));
        }
    }
    if spec.name == "setProperty" && text("name").trim().is_empty() {
        return Some(bad_params(
            request,
            "name is a property's name (\"color\", \"font.pixelSize\")".to_owned(),
            "name",
        ));
    }
    None
}

/// A client name as the app notes it: control and format characters turned into spaces, spaces
/// simplified, at most [`MAX_CLIENT_NAME`] characters ("" when nothing is left).
pub fn clean_client_name(name: &str) -> String {
    let spaced: String = name
        .chars()
        .map(|c| {
            if matches!(
                c.general_category(),
                GeneralCategory::Control | GeneralCategory::Format
            ) {
                ' '
            } else {
                c
            }
        })
        .collect();
    let simplified = brulion_qt::simplified(&spaced);
    brulion_qt::left(&simplified, MAX_CLIENT_NAME)
        .trim()
        .to_owned()
}

/// The names of a `StringList` parameter: `"a, b"` split at commas, or the strings of an array
/// (trimmed, empty ones left out).
pub fn string_list(value: &Value) -> Vec<String> {
    let raw: Vec<String> = match value {
        Value::String(s) => s.as_str().split(',').map(str::to_owned).collect(),
        Value::Array(a) => a.iter().map(Value::to_qstring).collect(),
        _ => Vec::new(),
    };
    raw.iter()
        .map(|n| n.trim())
        .filter(|n| !n.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Qt's keyboard modifier flags (`Qt::KeyboardModifiers`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Modifiers(pub u32);

impl Modifiers {
    pub const SHIFT: Modifiers = Modifiers(0x0200_0000);
    pub const CONTROL: Modifiers = Modifiers(0x0400_0000);
    pub const ALT: Modifiers = Modifiers(0x0800_0000);
    pub const META: Modifiers = Modifiers(0x1000_0000);
}

impl std::ops::BitOr for Modifiers {
    type Output = Modifiers;
    fn bitor(self, rhs: Modifiers) -> Modifiers {
        Modifiers(self.0 | rhs.0)
    }
}

/// Modifier names (`ctrl`, `shift`, `alt`, `meta`; any case; a list or `"ctrl+shift"`) as Qt's
/// flags; `None` for an unknown name. Undefined / null: none.
pub fn parse_modifiers(value: &Value) -> Option<Modifiers> {
    if value.is_undefined() || value.is_null() {
        return Some(Modifiers::default());
    }
    let names: Vec<String> = match value {
        Value::String(s) => s
            .as_str()
            .split('+')
            .filter(|p| !p.is_empty())
            .map(str::to_owned)
            .collect(),
        Value::Array(a) => {
            let mut names = Vec::new();
            for v in a {
                names.push(v.as_str()?.to_owned());
            }
            names
        }
        _ => return None,
    };
    let mut out = Modifiers::default();
    for raw in &names {
        let name = brulion_util::unicode::to_lower(raw.trim());
        match name.as_str() {
            "ctrl" | "control" => out = out | Modifiers::CONTROL,
            "shift" => out = out | Modifiers::SHIFT,
            "alt" => out = out | Modifiers::ALT,
            "meta" | "super" => out = out | Modifiers::META,
            "" => {}
            _ => return None,
        }
    }
    Some(out)
}

/// Qt's mouse buttons (`Qt::MouseButton`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseButton {
    Left = 1,
    Right = 2,
    Middle = 4,
}

/// `left` (also ""), `right`, `middle` (any case, trimmed); `None` otherwise.
pub fn parse_mouse_button(name: &str) -> Option<MouseButton> {
    match brulion_util::unicode::to_lower(name.trim()).as_str() {
        "" | "left" => Some(MouseButton::Left),
        "right" => Some(MouseButton::Right),
        "middle" => Some(MouseButton::Middle),
        _ => None,
    }
}

/// Does `route` (the app's current route) show what `wanted` asks for: every key of `wanted`
/// equal (`view` alone, or with `path`, `date` …; numbers compared as numbers)? A string is the
/// view name (`home` is `journals`).
pub fn route_matches(route: &Object, wanted: &Value) -> bool {
    match wanted {
        Value::String(s) => {
            let view = if s.as_str() == "home" {
                "journals"
            } else {
                s.as_str()
            };
            route.value("view").to_qstring() == view
        }
        Value::Object(w) => w.iter().all(|(key, want)| {
            let have = route.value(key.as_str());
            if want.is_double() && have.is_double() {
                want.to_double() == have.to_double()
            } else {
                value_eq(want, have)
            }
        }),
        _ => false,
    }
}
