//! The running app (`commands_app.cpp`, docs/CLI.md "Remote control", "Live changes",
//! "Conversations"): `app open | today | capture` through the single-instance socket
//! (`brulion-ipc`'s app messages), remote control (`app state | navigate | commands | command |
//! screenshot | find | click | long-press | double-click | drag | scroll | type | key | wait |
//! quit`), live changes (`app eval | extensions | load | unload | reload | console | settings |
//! set | theme | contributions | inspect | set-property | events | changes | revert`), AI chat
//! (`app chat …`), and `app hooks serve`.

use std::path::Path;
#[cfg(any(unix, windows))]
use std::time::Duration;

use brulion_acp::appchats::{
    MAX_REMOTE_PICTURE_BYTES, RemotePicture, pictures_json, remote_pictures_from_json,
};
use brulion_dates::iso_date;
use brulion_extensions::appapi::{contribution_slots, is_contribution_slot, theme_layer_from};
use brulion_extensions::host::{Variant, VariantMap};
use brulion_ipc::client::{CHAT_TOKEN_VARIABLE, DEVICE_VARIABLE, Response, SOCKET_VARIABLE};
use brulion_ipc::instance::{
    key_for, runtime_folder_for, single_instance_key as ipc_single_instance_key,
};
use brulion_ipc::{
    Platform, check_target, control_error, control_key_for, encode_message, open_message,
};
use brulion_notebook::{dialect_config, resolve};
use brulion_qt::{clean_path, left, simplified};
use brulion_qtjson::{Object, Value, parse};
use brulion_tr::tr;
use brulion_vault::{StdFs, Vault};
use jiff::tz::TimeZone;

use crate::commands::common::int;
use crate::context::{Call, Context};
use crate::notes::trimmed;
use crate::types::{
    CommandResult, EXIT_CONFLICT, EXIT_INTERNAL, EXIT_NOT_FOUND, EXIT_PARSE, EXIT_REFUSED,
    EXIT_UNAVAILABLE, EXIT_USAGE,
};

// ---- Platform transport wrappers (Unix sockets + Windows named pipes via brulion-ipc) ----------

#[cfg(unix)]
struct ControlConn(brulion_ipc::transport::ControlClient);

#[cfg(windows)]
struct ControlConn(brulion_ipc::windows_transport::ControlClient);

#[cfg(not(any(unix, windows)))]
struct ControlConn;

impl ControlConn {
    fn new(key: &str, call: &Call<'_>) -> Self {
        #[cfg(unix)]
        {
            Self(brulion_ipc::transport::ControlClient::with_environment(
                key,
                |name| call.ctx.env(name),
            ))
        }
        #[cfg(windows)]
        {
            Self(
                brulion_ipc::windows_transport::ControlClient::with_environment(key, |name| {
                    call.ctx.env(name)
                }),
            )
        }
        #[cfg(not(any(unix, windows)))]
        {
            let _ = (key, call);
            Self
        }
    }

    fn set_identity(&mut self, token: &str, client: &str) {
        #[cfg(any(unix, windows))]
        self.0.set_identity(token, client);
        #[cfg(not(any(unix, windows)))]
        let _ = (token, client);
    }

    fn token(&self) -> &str {
        #[cfg(any(unix, windows))]
        {
            self.0.token()
        }
        #[cfg(not(any(unix, windows)))]
        {
            ""
        }
    }

    fn client(&self) -> &str {
        #[cfg(any(unix, windows))]
        {
            self.0.client()
        }
        #[cfg(not(any(unix, windows)))]
        {
            ""
        }
    }

    fn error_string(&self) -> &str {
        #[cfg(any(unix, windows))]
        {
            self.0.error_string()
        }
        #[cfg(not(any(unix, windows)))]
        {
            ""
        }
    }

    fn connect(&mut self, timeout_ms: u64) -> bool {
        #[cfg(any(unix, windows))]
        {
            self.0.connect(Duration::from_millis(timeout_ms))
        }
        #[cfg(not(any(unix, windows)))]
        {
            let _ = timeout_ms;
            false
        }
    }

    fn call(&mut self, method: &str, params: &Object, timeout_ms: u64) -> Response {
        #[cfg(any(unix, windows))]
        {
            self.0
                .call(method, params, Duration::from_millis(timeout_ms))
        }
        #[cfg(not(any(unix, windows)))]
        {
            let _ = (method, params, timeout_ms);
            Response::transport_failure(
                "disconnected",
                "IPC transport is not available on this platform",
            )
        }
    }
}

#[cfg(unix)]
struct InstanceConn(brulion_ipc::transport::SingleInstance);

#[cfg(windows)]
struct InstanceConn(brulion_ipc::windows_transport::SingleInstance);

#[cfg(not(any(unix, windows)))]
struct InstanceConn;

impl InstanceConn {
    fn new(key: &str) -> Self {
        #[cfg(unix)]
        {
            Self(brulion_ipc::transport::SingleInstance::new(key))
        }
        #[cfg(windows)]
        {
            Self(brulion_ipc::windows_transport::SingleInstance::new(key))
        }
        #[cfg(not(any(unix, windows)))]
        {
            let _ = key;
            Self
        }
    }

    fn is_primary_running(&mut self) -> bool {
        #[cfg(any(unix, windows))]
        {
            self.0.is_primary_running(Duration::from_millis(300))
        }
        #[cfg(not(any(unix, windows)))]
        {
            false
        }
    }

    fn send_to_primary(&mut self, message: &[u8]) -> bool {
        #[cfg(any(unix, windows))]
        {
            self.0.send_to_primary(message, Duration::from_millis(1000))
        }
        #[cfg(not(any(unix, windows)))]
        {
            let _ = message;
            false
        }
    }

    fn error_string(&self) -> &str {
        #[cfg(any(unix, windows))]
        {
            self.0.error_string()
        }
        #[cfg(not(any(unix, windows)))]
        {
            ""
        }
    }
}

/// Whether the desktop app is currently listening on its single-instance socket for `ctx`'s data
/// folder. Shared with `info` and `calendar`.
pub(crate) fn is_app_running(ctx: &Context) -> bool {
    let runtime = runtime_folder_for(Platform::current(), |name| ctx.env(name));
    let key = key_for(&ctx.app_data_dir(), &runtime);
    let mut app = InstanceConn::new(&key);
    app.is_primary_running()
}

// ---- Connection, errors and helpers -------------------------------------------------------------

/// The exit code of a remote control error (`control_error`).
fn exit_for(code: &str) -> i32 {
    match code {
        control_error::PARSE_ERROR
        | control_error::INVALID_REQUEST
        | control_error::UNKNOWN_METHOD
        | control_error::BAD_PARAMS
        | "bad_option"
        | "bad_pictures" => EXIT_USAGE,
        control_error::NOT_FOUND | control_error::TIMEOUT | control_error::OFF_SCREEN => {
            EXIT_NOT_FOUND
        }
        control_error::STALE_HANDLE
        | control_error::AMBIGUOUS
        | control_error::BUSY
        | control_error::NOTE_LOCKED
        | control_error::NOTE_ENCRYPTED
        | control_error::CONFLICT
        | "no_question"
        | "not_held" => EXIT_CONFLICT,
        control_error::NOT_READY | control_error::UNAUTHORIZED => EXIT_UNAVAILABLE,
        control_error::REFUSED => EXIT_REFUSED,
        _ => EXIT_INTERNAL,
    }
}

fn single_instance_key(call: &Call<'_>) -> String {
    ipc_single_instance_key(
        Platform::current(),
        |name| call.ctx.env(name),
        &call.ctx.profile_name(),
    )
}

fn tunnel_socket(call: &Call<'_>) -> String {
    call.ctx
        .env(SOCKET_VARIABLE)
        .map(|s| trimmed(&s).to_owned())
        .unwrap_or_default()
}

fn tunnelled(call: &Call<'_>) -> bool {
    !tunnel_socket(call).is_empty()
}

fn tunnel_device(call: &Call<'_>) -> String {
    let raw = call.ctx.env(DEVICE_VARIABLE).unwrap_or_default();
    let simple = simplified(&raw);
    let name = left(&simple, 80);
    if name.is_empty() {
        tr!(
            "brulion::cli",
            "the device",
            disambiguation = "after “on”: the app on the device"
        )
    } else {
        name.to_owned()
    }
}

fn control_key(call: &Call<'_>) -> String {
    let tunnel = tunnel_socket(call);
    if !tunnel.is_empty() {
        tunnel
    } else {
        control_key_for(&single_instance_key(call))
    }
}

fn remote_control_hint() -> String {
    tr!(
        "brulion::cli",
        "Allow it in the app: Settings → System → Remote control (CLI / IPC) → “Allow the CLI and agents to control the app” (in Polish: Ustawienia → System → Zdalne sterowanie (CLI / IPC) → „Pozwól CLI i agentom sterować aplikacją”), or start Brulion with --remote-control"
    )
}

fn connect_app(call: &mut Call<'_>, chat: bool) -> Option<ControlConn> {
    let key = control_key(call);
    let mut client = ControlConn::new(&key, call);
    if chat
        && let Some(token) = call
            .ctx
            .env(CHAT_TOKEN_VARIABLE)
            .map(|s| trimmed(&s).to_owned())
            .filter(|s| !s.is_empty())
    {
        let name = client.client().to_owned();
        client.set_identity(&token, &name);
    }
    if !client.connect(1000) {
        if tunnelled(call) {
            let reason = if client.error_string().is_empty() {
                tr!("brulion::cli", "nothing listens")
            } else {
                client.error_string().to_owned()
            };
            let mut details = Object::new();
            details.insert("reason", "no_tunnel");
            call.set_error(
                EXIT_UNAVAILABLE,
                "app_not_reached",
                &tr!(
                    "brulion::cli",
                    "The app on %1 cannot be reached: acp serve's tunnel to it is not there (%2)",
                    tunnel_device(call),
                    reason
                ),
                details,
            );
            return None;
        }
        if !client.error_string().is_empty() {
            let mut details = Object::new();
            details.insert("reason", "foreign_socket");
            call.set_error(
                EXIT_UNAVAILABLE,
                "app_not_reached",
                &tr!(
                    "brulion::cli",
                    "The running app did not answer: %1",
                    client.error_string()
                ),
                details,
            );
            return None;
        }
        let mut instance = InstanceConn::new(&single_instance_key(call));
        let running = instance.is_primary_running();
        let mut gui = Object::new();
        gui.insert("running", running);
        gui.insert("remoteControl", false);
        let mut details = Object::new();
        details.insert("gui", gui);
        if !running {
            details.insert(
                "hint",
                tr!("brulion::cli", "Start Brulion with --remote-control"),
            );
            call.set_error(
                EXIT_UNAVAILABLE,
                "app_not_running",
                &tr!(
                    "brulion::cli",
                    "Brulion is not running on this desktop (the app must run in this user session)"
                ),
                details,
            );
        } else {
            let hint = remote_control_hint();
            details.insert("hint", hint.as_str());
            call.set_error(
                EXIT_UNAVAILABLE,
                "remote_control_off",
                &tr!(
                    "brulion::cli",
                    "The running app does not allow remote control. %1",
                    hint
                ),
                details,
            );
        }
        return None;
    }
    Some(client)
}

fn call_app(
    call: &mut Call<'_>,
    client: &mut ControlConn,
    method: &str,
    params: &Object,
    timeout_ms: u64,
) -> Option<Value> {
    let response = client.call(method, params, timeout_ms);
    if response.transport_error {
        let mut details = Object::new();
        details.insert("reason", response.code.as_str());
        call.set_error(
            EXIT_UNAVAILABLE,
            "app_not_reached",
            &tr!(
                "brulion::cli",
                "The running app did not answer: %1",
                response.message
            ),
            details,
        );
        return None;
    }
    if !response.ok && response.code == control_error::UNAUTHORIZED && client.token().is_empty() {
        let hint = remote_control_hint();
        let mut gui = Object::new();
        gui.insert("running", true);
        gui.insert("remoteControl", false);
        let mut details = Object::new();
        details.insert("gui", gui);
        details.insert("hint", hint.as_str());
        call.set_error(
            EXIT_UNAVAILABLE,
            "remote_control_off",
            &tr!(
                "brulion::cli",
                "The running app does not allow remote control. %1",
                hint
            ),
            details,
        );
        return None;
    }
    if !response.ok {
        call.set_error(
            exit_for(&response.code),
            &response.code,
            &response.message,
            response.details,
        );
        return None;
    }
    Some(response.result)
}

fn ask_app(call: &mut Call<'_>, method: &str, params: &Object, timeout_ms: u64) -> Option<Value> {
    let mut client = connect_app(call, false)?;
    call_app(call, &mut client, method, params, timeout_ms)
}

pub(crate) fn app_result(
    call: &mut Call<'_>,
    method: &str,
    params: &Object,
    timeout_ms: u64,
) -> CommandResult {
    if call.dry_run() {
        let mut o = Object::new();
        o.insert("dryRun", true);
        o.insert("method", method);
        o.insert("params", params.clone());
        return call.ok(o, "");
    }
    let Some(result) = ask_app(call, method, params, timeout_ms) else {
        return call.failed();
    };
    call.ok(result, "")
}

fn copy_given(call: &Call<'_>, params: &mut Object, keys: &[&str]) {
    for &key in keys {
        if call.has(key) {
            params.insert(key, call.str(key));
        }
    }
}

/// Parses a decimal number `^-?\d+(?:\.\d+)?` at the start of `s`, returning `(value, rest)`.
fn take_number(s: &str) -> Option<(f64, &str)> {
    let bytes = s.as_bytes();
    let mut i = 0;
    if bytes.first() == Some(&b'-') {
        i += 1;
    }
    let int_start = i;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
    }
    if i == int_start {
        return None;
    }
    if bytes.get(i) == Some(&b'.') {
        let frac_start = i + 1;
        let mut j = frac_start;
        while j < bytes.len() && bytes[j].is_ascii_digit() {
            j += 1;
        }
        if j == frac_start {
            return None;
        }
        i = j;
    }
    let value: f64 = s[..i].parse().ok()?;
    Some((value, &s[i..]))
}

fn is_ascii_ws(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c)
}

/// Parses `^\s*(-?\d+(?:\.\d+)?)\s*[,x ]\s*(-?\d+(?:\.\d+)?)\s*$`.
fn parse_point_word(word: &str) -> Option<(f64, f64)> {
    let s = word.trim_start_matches(|c: char| c.is_ascii() && is_ascii_ws(c as u8));
    let (x, rest) = take_number(s)?;
    let ws_len = rest.bytes().take_while(|&b| is_ascii_ws(b)).count();
    let had_space = rest.as_bytes()[..ws_len].contains(&b' ');
    let after_ws = &rest[ws_len..];
    let after_sep = if let Some(stripped) = after_ws.strip_prefix([',', 'x']) {
        stripped.trim_start_matches(|c: char| c.is_ascii() && is_ascii_ws(c as u8))
    } else if had_space {
        after_ws
    } else {
        return None;
    };
    let (y, tail) = take_number(after_sep)?;
    if tail.bytes().all(is_ascii_ws) {
        Some((x, y))
    } else {
        None
    }
}

/// A target word: `"h12"` a handle from find, `"120,340"` a point in window coordinates, anything
/// else the text of an item (`{}` for `""`).
fn target_from_word(word: &str) -> Object {
    let mut o = Object::new();
    if word.is_empty() {
        return o;
    }
    if let Some(digits) = word.strip_prefix('h')
        && !digits.is_empty()
        && digits.bytes().all(|b| b.is_ascii_digit())
    {
        o.insert("handle", word);
        return o;
    }
    if let Some((x, y)) = parse_point_word(word) {
        o.insert("x", x);
        o.insert("y", y);
        return o;
    }
    o.insert("text", word);
    o
}

fn target_of(call: &mut Call<'_>, required: bool) -> Option<Object> {
    let mut target = target_from_word(trimmed(&call.str("target")));
    copy_given(call, &mut target, &["handle", "text", "objectName", "type"]);
    if call.has("x") || call.has("y") {
        target.insert("x", call.integer("x", 0));
        target.insert("y", call.integer("y", 0));
    }
    if call.flag("exact") {
        target.insert("exact", true);
    }
    let why = check_target(&target, required);
    if !why.is_empty() {
        let mut details = Object::new();
        details.insert(
            "examples",
            vec![
                Value::from("h12"),
                Value::from("120,340"),
                Value::from("Zapisz"),
                Value::from("--object-name shellPalette"),
            ],
        );
        call.set_error(EXIT_USAGE, "bad_target", &why, details);
        return None;
    }
    Some(target)
}

fn pointer_options(call: &Call<'_>, params: &mut Object) {
    copy_given(call, params, &["button", "modifiers", "device"]);
}

// ---- Through the single-instance socket ---------------------------------------------------------

fn send_to_app(call: &Call<'_>, message: &[u8], mut result: Object) -> CommandResult {
    let mut app = InstanceConn::new(&single_instance_key(call));
    let foreign = |err: &str| {
        let mut details = Object::new();
        details.insert("reason", "foreign_socket");
        call.fail(
            EXIT_UNAVAILABLE,
            "app_not_reached",
            &tr!("brulion::cli", "The running app did not answer: %1", err),
            details,
        )
    };
    if !app.is_primary_running() {
        if !app.error_string().is_empty() {
            return foreign(app.error_string());
        }
        let mut gui = Object::new();
        gui.insert("running", false);
        let mut details = Object::new();
        details.insert("gui", gui);
        return call.fail(
            EXIT_UNAVAILABLE,
            "app_not_running",
            &tr!(
                "brulion::cli",
                "Brulion is not running on this desktop (the app must run in this user session)"
            ),
            details,
        );
    }
    if !app.send_to_primary(message) {
        if !app.error_string().is_empty() {
            return foreign(app.error_string());
        }
        let mut gui = Object::new();
        gui.insert("running", true);
        let mut details = Object::new();
        details.insert("gui", gui);
        return call.fail(
            EXIT_UNAVAILABLE,
            "app_not_reached",
            &tr!("brulion::cli", "The running app did not take the message"),
            details,
        );
    }
    let mut gui = Object::new();
    gui.insert("running", true);
    result.insert("gui", gui);
    result.insert("via", "message");
    call.ok(result, "")
}

fn send_verb(call: &Call<'_>, verb: &str) -> CommandResult {
    let mut result = Object::new();
    result.insert("sent", verb);
    send_to_app(call, &encode_message(verb, &Object::new()), result)
}

fn open_by_message(call: &mut Call<'_>, target: &str) -> CommandResult {
    if target.is_empty() || target == "today" {
        return send_verb(call, "today");
    }
    if let Err(err) = call.ctx.resolve_vault() {
        return CommandResult::failure(err);
    }
    let Some(reference) = call.page_to_open(target, false) else {
        return call.failed();
    };
    let place = call.has("line") || call.has("blockId") || call.has("heading");
    let mut route = Object::new();
    if let Some(day) = reference.journal
        && reference.item.is_none()
        && !(place && reference.exists)
    {
        route.insert("view", "journal");
        route.insert("date", iso_date(day));
        route.insert("path", reference.path.as_str());
    } else {
        if !reference.exists {
            let mut details = Object::new();
            details.insert("path", reference.path.as_str());
            return call.fail(
                EXIT_NOT_FOUND,
                "page_not_found",
                &tr!("brulion::cli", "No page %1", reference.path),
                details,
            );
        }
        route.insert("view", "page");
        route.insert("path", reference.path.as_str());
        if place {
            if call.has("line") {
                route.insert("line", call.integer("line", 0));
            }
            if call.has("blockId") {
                route.insert("blockId", call.str("blockId").replace('^', ""));
            }
            copy_given(call, &mut route, &["heading"]);
        } else if let Some(item) = &reference.item {
            if item.has_block() {
                route.insert("blockId", item.block_id.as_str());
            } else if item.has_line() {
                let Some(text) = call.read_note(&reference.path).map(|current| current.text) else {
                    return call.failed();
                };
                let Some(nb) = call.nb() else {
                    return call.failed();
                };
                let dialect = dialect_config(nb.vault().config());
                let resolved = resolve(&text, item, &dialect, &TimeZone::system());
                let line = resolved.line.or(item.line).map_or(-1_i64, int);
                route.insert("line", line);
            }
        }
    }
    let current = call.ctx.settings_value("vaults/current");
    let vault_root = call.ctx.vault_root().to_owned();
    let fs = StdFs::new();
    if !current.is_empty()
        && Vault::id_for_path(&fs, &current) != Vault::id_for_path(&fs, &vault_root)
    {
        call.warn(
            "other_notebook",
            &tr!(
                "brulion::cli",
                "The app's notebook is %1: it will not open a page of %2",
                current,
                vault_root
            ),
            Object::new(),
        );
    }
    let mut out = Object::new();
    out.insert("sent", "open");
    out.insert("route", route.clone());
    send_to_app(call, &open_message(&route, &vault_root), out)
}

// ---- Remote control commands --------------------------------------------------------------------

/// `app open`.
pub(super) fn app_open(call: &mut Call<'_>) -> CommandResult {
    let target = trimmed(&call.str("target")).to_owned();
    if target == "capture" {
        if !tunnelled(call) {
            return send_verb(call, "capture");
        }
        let mut details = Object::new();
        details.insert("param", "text");
        return call.fail(
            EXIT_USAGE,
            "bad_params",
            &tr!(
                "brulion::cli",
                "Give the text to capture: the app on %1 writes it into today's journal",
                tunnel_device(call)
            ),
            details,
        );
    }
    let key = control_key(call);
    let mut probe = ControlConn::new(&key, call);
    if !tunnelled(call) && !probe.connect(500) {
        return open_by_message(call, &target);
    }
    let mut params = Object::new();
    params.insert("ref", if target.is_empty() { "today" } else { &target });
    if call.has("line") {
        params.insert("line", call.integer("line", 0));
    }
    copy_given(call, &mut params, &["blockId", "heading"]);
    if call.flag("side") {
        params.insert("side", true);
    }
    if !tunnelled(call)
        && (!call.ctx.globals.vault.is_empty() || call.ctx.env("BRULION_VAULT").is_some())
    {
        if let Err(err) = call.ctx.resolve_vault() {
            return CommandResult::failure(err);
        }
        let state = ask_app(call, "state", &Object::new(), 20_000);
        if state.is_none()
            && call
                .error
                .as_ref()
                .is_some_and(|e| e.code == "remote_control_off")
        {
            call.error = None;
            return open_by_message(call, &target);
        }
        let Some(state) = state else {
            return call.failed();
        };
        let app_vault = state.get("vault").get("path").to_qstring();
        let vault_root = call.ctx.vault_root().to_owned();
        let fs = StdFs::new();
        if !app_vault.is_empty()
            && Vault::id_for_path(&fs, &app_vault) != Vault::id_for_path(&fs, &vault_root)
        {
            let mut details = Object::new();
            details.insert("appVault", app_vault.as_str());
            details.insert("vault", vault_root.as_str());
            return call.fail(
                EXIT_CONFLICT,
                "other_notebook",
                &tr!(
                    "brulion::cli",
                    "The app shows the notebook %1, not %2",
                    app_vault,
                    vault_root
                ),
                details,
            );
        }
    }
    if call.dry_run() {
        return app_result(call, "open", &params, 20_000);
    }
    let result = ask_app(call, "open", &params, 20_000);
    let Some(result) = result else {
        if !tunnelled(call)
            && call.error.as_ref().is_some_and(|e| {
                e.code == control_error::NOT_READY || e.code == "remote_control_off"
            })
        {
            call.error = None;
            return open_by_message(call, &target);
        }
        return call.failed();
    };
    let mut out = result.to_object();
    out.insert("via", "control");
    let mut gui = Object::new();
    gui.insert("running", true);
    gui.insert("remoteControl", true);
    out.insert("gui", gui);
    call.ok(out, "")
}

/// `app today`.
pub(super) fn app_today(call: &mut Call<'_>) -> CommandResult {
    if tunnelled(call) {
        let mut params = Object::new();
        params.insert("ref", "today");
        return app_result(call, "open", &params, 20_000);
    }
    send_verb(call, "today")
}

/// `app capture`.
pub(super) fn app_capture(call: &mut Call<'_>) -> CommandResult {
    let text = call.text("text");
    if !trimmed(&text).is_empty() {
        let mut params = Object::new();
        params.insert("text", text);
        return app_result(call, "capture", &params, 20_000);
    }
    if tunnelled(call) {
        let mut details = Object::new();
        details.insert("param", "text");
        return call.fail(
            EXIT_USAGE,
            "bad_params",
            &tr!(
                "brulion::cli",
                "Give the text to capture: the app on %1 writes it into today's journal",
                tunnel_device(call)
            ),
            details,
        );
    }
    if call.dry_run() {
        let mut out = Object::new();
        out.insert("dryRun", true);
        out.insert("sent", "capture");
        return call.ok(out, "");
    }
    send_verb(call, "capture")
}

/// `app state`.
pub(super) fn app_state(call: &mut Call<'_>) -> CommandResult {
    app_result(call, "state", &Object::new(), 20_000)
}

/// `app navigate`.
pub(super) fn app_navigate(call: &mut Call<'_>) -> CommandResult {
    let raw = trimmed(&call.str("route")).to_owned();
    let mut params = Object::new();
    if raw.starts_with('{') {
        match parse(raw.as_bytes()) {
            Ok(Value::Object(obj)) => params.insert("route", obj),
            Ok(_) => {
                return call.fail(
                    EXIT_USAGE,
                    "bad_route",
                    &tr!(
                        "brulion::cli",
                        "The route is a view name or a JSON object: %1",
                        "expected JSON object"
                    ),
                    Object::new(),
                );
            }
            Err(err) => {
                return call.fail(
                    EXIT_USAGE,
                    "bad_route",
                    &tr!(
                        "brulion::cli",
                        "The route is a view name or a JSON object: %1",
                        err.error_string()
                    ),
                    Object::new(),
                );
            }
        }
    } else {
        params.insert("route", raw);
    }
    if call.flag("side") {
        params.insert("side", true);
    }
    app_result(call, "navigate", &params, 20_000)
}

/// `app commands`.
pub(super) fn app_commands(call: &mut Call<'_>) -> CommandResult {
    app_result(call, "commands", &Object::new(), 20_000)
}

/// `app command`.
pub(super) fn app_command(call: &mut Call<'_>) -> CommandResult {
    let mut params = Object::new();
    params.insert("id", trimmed(&call.str("id")));
    app_result(call, "command", &params, 20_000)
}

/// `app screenshot`.
pub(super) fn app_screenshot(call: &mut Call<'_>) -> CommandResult {
    let mut params = Object::new();
    let path = trimmed(&call.str("path")).to_owned();
    if !path.is_empty() {
        if call.ctx.globals.read_only {
            return call.fail(
                EXIT_REFUSED,
                "read_only",
                &tr!(
                    "brulion::cli",
                    "A screenshot path writes a file there: refused in read-only mode (without a path the screenshot goes to the runtime folder)"
                ),
                Object::new(),
            );
        }
        let expanded = call.ctx.expand_home(&path);
        let abs = clean_path(&call.ctx.absolute_file_path(&expanded).replace('\\', "/"));
        params.insert("path", abs);
    }
    app_result(call, "screenshot", &params, 20_000)
}

/// `app find`.
pub(super) fn app_find(call: &mut Call<'_>) -> CommandResult {
    let mut params = Object::new();
    copy_given(call, &mut params, &["text", "objectName", "type", "within"]);
    if call.flag("exact") {
        params.insert("exact", true);
    }
    if call.flag("includeHidden") {
        params.insert("visibleOnly", false);
    }
    if call.has("limit") {
        params.insert("limit", call.integer("limit", 50));
    }
    if !params.contains_key("text")
        && !params.contains_key("objectName")
        && !params.contains_key("type")
    {
        return call.fail(
            EXIT_USAGE,
            "missing_argument",
            &tr!("brulion::cli", "find needs a text, --object-name or --type"),
            Object::new(),
        );
    }
    app_result(call, "find", &params, 20_000)
}

fn pointer_command(call: &mut Call<'_>, method: &str, target_required: bool) -> CommandResult {
    let Some(mut params) = target_of(call, target_required) else {
        return call.failed();
    };
    pointer_options(call, &mut params);
    if method == "longPress" && call.has("ms") {
        params.insert("ms", call.integer("ms", 800));
    }
    if method == "scroll" {
        if !call.has("dx") && !call.has("dy") {
            return call.fail(
                EXIT_USAGE,
                "missing_argument",
                &tr!(
                    "brulion::cli",
                    "scroll needs --dy (or --dx): pixels, positive down"
                ),
                Object::new(),
            );
        }
        params.insert("dx", call.integer("dx", 0));
        params.insert("dy", call.integer("dy", 0));
    }
    app_result(call, method, &params, 20_000)
}

/// `app click`.
pub(super) fn app_click(call: &mut Call<'_>) -> CommandResult {
    pointer_command(call, "click", true)
}

/// `app long-press`.
pub(super) fn app_long_press(call: &mut Call<'_>) -> CommandResult {
    pointer_command(call, "longPress", true)
}

/// `app double-click`.
pub(super) fn app_double_click(call: &mut Call<'_>) -> CommandResult {
    pointer_command(call, "doubleClick", true)
}

/// `app scroll`.
pub(super) fn app_scroll(call: &mut Call<'_>) -> CommandResult {
    pointer_command(call, "scroll", false)
}

/// `app drag`.
pub(super) fn app_drag(call: &mut Call<'_>) -> CommandResult {
    let mut params = Object::new();
    for end in ["from", "to"] {
        let target = target_from_word(trimmed(&call.str(end)));
        let why = check_target(&target, true);
        if !why.is_empty() {
            return call.fail(
                EXIT_USAGE,
                "bad_target",
                &format!("{end}: {why}"),
                Object::new(),
            );
        }
        params.insert(end, target);
    }
    pointer_options(call, &mut params);
    if call.has("holdMs") {
        params.insert("holdMs", call.integer("holdMs", 0));
    }
    app_result(call, "drag", &params, 20_000)
}

/// `app type`.
pub(super) fn app_type(call: &mut Call<'_>) -> CommandResult {
    let text = call.text("text");
    if text.is_empty() {
        return call.fail(
            EXIT_USAGE,
            "missing_argument",
            &tr!("brulion::cli", "Nothing to type"),
            Object::new(),
        );
    }
    let timeout_ms = u64::try_from(text.chars().count())
        .unwrap_or(0)
        .saturating_mul(30)
        .saturating_add(30_000)
        .min(900_000);
    let mut params = Object::new();
    params.insert("text", text);
    app_result(call, "type", &params, timeout_ms)
}

/// `app paste`: what a paste from the clipboard gives the focused item (`--html` and `--text`, or
/// the HTML from standard input with `--stdin`; `--plain`: the text alone, as Ctrl+Shift+V).
pub(super) fn app_paste(call: &mut Call<'_>) -> CommandResult {
    let html = call.text("html");
    let text = call.str("text");
    let plain = call.flag("plain");
    if html.is_empty() && text.is_empty() {
        return call.fail(
            EXIT_USAGE,
            "missing_argument",
            &tr!(
                "brulion::cli",
                "Nothing to paste: give --html (or --stdin) and/or --text"
            ),
            Object::new(),
        );
    }
    if plain && text.is_empty() {
        return call.fail(
            EXIT_USAGE,
            "missing_argument",
            &tr!("brulion::cli", "A plain paste pastes --text"),
            Object::new(),
        );
    }
    let mut params = Object::new();
    if !html.is_empty() {
        params.insert("html", html);
    }
    if !text.is_empty() {
        params.insert("text", text);
    }
    if plain {
        params.insert("plain", true);
    }
    app_result(call, "paste", &params, 20_000)
}

/// `app key`.
pub(super) fn app_key(call: &mut Call<'_>) -> CommandResult {
    let mut params = Object::new();
    params.insert("sequence", call.str("sequence"));
    if call.has("count") {
        params.insert("count", call.integer("count", 1));
    }
    app_result(call, "key", &params, 20_000)
}

/// `app wait`.
pub(super) fn app_wait(call: &mut Call<'_>) -> CommandResult {
    let mut params = Object::new();
    if call.has("route") {
        let raw = trimmed(&call.str("route")).to_owned();
        if raw.starts_with('{') {
            match parse(raw.as_bytes()) {
                Ok(Value::Object(obj)) => params.insert("route", obj),
                _ => {
                    return call.fail(
                        EXIT_USAGE,
                        "bad_route",
                        &tr!("brulion::cli", "The route is a view name or a JSON object"),
                        Object::new(),
                    );
                }
            }
        } else {
            params.insert("route", raw);
        }
    }
    copy_given(call, &mut params, &["text", "objectName", "type", "handle"]);
    for key in ["exact", "idle", "gone"] {
        if call.flag(key) {
            params.insert(key, true);
        }
    }
    let ms = call.integer("timeout", 5000).clamp(0, 120_000);
    params.insert("ms", ms);
    let timeout_ms = u64::try_from(ms).unwrap_or(5000) + 10_000;
    app_result(call, "waitFor", &params, timeout_ms)
}

/// `app quit`.
pub(super) fn app_quit(call: &mut Call<'_>) -> CommandResult {
    app_result(call, "quit", &Object::new(), 20_000)
}

// ---- Live changes (docs/CLI.md "Live changes") --------------------------------------------------

/// A JSON value from the command line: JSON (a number, true, "text", [..], {..}), else the word
/// itself as a string (`"compact"`). `None` for `""`.
fn json_word(word: &str) -> Option<Value> {
    let t = trimmed(word);
    if t.is_empty() {
        return None;
    }
    if let Ok(Value::Array(arr)) = parse(format!("[{t}]").as_bytes())
        && arr.len() == 1
    {
        return arr.into_iter().next();
    }
    Some(Value::from(t))
}

fn json_to_variant(value: &Value) -> Variant {
    match value {
        Value::Null | Value::Undefined => Variant::Null,
        Value::Bool(b) => Variant::Bool(*b),
        Value::Integer(n) => Variant::Int(*n),
        Value::Double(d) => Variant::Double(*d),
        Value::String(s) => Variant::String(s.as_str().to_owned()),
        Value::Array(list) => Variant::List(list.iter().map(json_to_variant).collect()),
        Value::Object(obj) => Variant::Map(json_object_to_variant_map(obj)),
    }
}

fn json_object_to_variant_map(obj: &Object) -> VariantMap {
    let mut map = VariantMap::new();
    for (k, v) in obj.iter() {
        map.insert(k.as_str().to_owned(), json_to_variant(v));
    }
    map
}

fn luau_result(
    call: &mut Call<'_>,
    method: &str,
    params: &Object,
    format_failure: fn(&str) -> String,
) -> CommandResult {
    if call.dry_run() {
        return app_result(call, method, params, 60_000);
    }
    let Some(result) = ask_app(call, method, params, 60_000) else {
        return call.failed();
    };
    let out = result.to_object();
    if !out.value("ok").to_bool() {
        let status = out.value("status").to_qstring();
        let err_text = out.value("error").to_qstring();
        if status == brulion_wasm_plugins::BLOOD_TOOLCHAIN_UNAVAILABLE_CODE {
            return call.fail(
                EXIT_PARSE,
                brulion_wasm_plugins::BLOOD_TOOLCHAIN_UNAVAILABLE_CODE,
                &err_text,
                out,
            );
        }
        let message = format_failure(&err_text);
        return call.fail(EXIT_PARSE, "extension_error", &message, out);
    }
    call.ok(out, "")
}

/// Shared helper for `brulion-cli plugin apply --app` -> IPC `pluginApply`.
pub(crate) fn app_plugin_apply(call: &mut Call<'_>, params: &Object) -> CommandResult {
    luau_result(call, "pluginApply", params, |err| {
        tr!("brulion::cli", "The live WASM plugin apply failed: %1", err)
    })
}

/// `app eval` — evaluates a Blood Scratch / REPL snippet in the running desktop app
/// (read-only by default; returns `blood_toolchain_unavailable` when Blood is absent).
pub(super) fn app_eval(call: &mut Call<'_>) -> CommandResult {
    let code = call.text("code");
    let mut params = Object::new();
    params.insert("code", code);
    copy_given(call, &mut params, &["extension"]);
    if call.flag("allowWrite") {
        params.insert("allowWrite", true);
    }
    luau_result(call, "eval", &params, |err| {
        tr!("brulion::cli", "Blood Scratch eval failed: %1", err)
    })
}

/// `app extensions`.
pub(super) fn app_extensions(call: &mut Call<'_>) -> CommandResult {
    app_result(call, "extensions", &Object::new(), 20_000)
}

/// `app load`.
pub(super) fn app_load(call: &mut Call<'_>) -> CommandResult {
    let from_wasm = call.has("wasm");
    let from_project = call.has("project");
    let from_file = call.has("file");
    let from_code = call.has("code") || call.ctx.globals.stdin_text;
    if (from_file || from_code) && !from_wasm && !from_project {
        return call.fail(
            EXIT_USAGE,
            "luau_removed",
            &tr!(
                "brulion::cli",
                "Luau scripting was removed in Plugin Kernel Stage 2; load WebAssembly plugins with `app load --wasm <file.wasm>` or `--project <dir>`"
            ),
            Object::new(),
        );
    }
    let sources_count =
        u8::from(from_wasm) + u8::from(from_project) + u8::from(from_file) + u8::from(from_code);
    if sources_count != 1 {
        return call.fail(
            EXIT_USAGE,
            "missing_argument",
            &tr!(
                "brulion::cli",
                "Give the plugin with `--wasm <file.wasm>` or `--project <dir>`"
            ),
            Object::new(),
        );
    }
    if call.ctx.serving {
        return call.fail(
            EXIT_USAGE,
            "bad_arguments",
            &tr!("brulion::cli", "File paths are not allowed when serving"),
            Object::new(),
        );
    }

    let bytes = if from_project {
        let project_raw = trimmed(&call.str("project")).to_owned();
        let expanded = call.ctx.expand_home(&project_raw);
        let abs = call.ctx.absolute_file_path(&expanded);
        let perms_raw = trimmed(&call.str("permissions")).to_owned();
        let perms_words: Vec<String> = perms_raw
            .split(|c: char| c == ',' || c.is_whitespace())
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .collect();
        let perms = brulion_extensions::pageextension::permissions_from(&perms_words, None);
        match crate::commands::plugin::compile_project_to_wasm_bytes(
            std::path::Path::new(&abs),
            &perms,
        ) {
            Ok(b) => b,
            Err(err) => return call.fail(err.exit, err.code, &err.message, err.details),
        }
    } else {
        let path = trimmed(&call.str("wasm")).to_owned();
        let expanded = call.ctx.expand_home(&path);
        let abs = call.ctx.absolute_file_path(&expanded);
        let Ok(meta) = std::fs::metadata(&abs) else {
            let mut details = Object::new();
            details.insert("wasm", path.as_str());
            return call.fail(
                EXIT_NOT_FOUND,
                "file_not_found",
                &tr!("brulion::cli", "Cannot read %1", path),
                details,
            );
        };
        if meta.len() > brulion_wasm_plugins::MAX_WASM_BYTES as u64 {
            return call.fail(
                EXIT_USAGE,
                "too_large",
                &tr!(
                    "brulion::cli",
                    "A WASM plugin is at most %1 bytes",
                    brulion_wasm_plugins::MAX_WASM_BYTES.to_string()
                ),
                Object::new(),
            );
        }
        let Ok(bytes) = std::fs::read(&abs) else {
            let mut details = Object::new();
            details.insert("wasm", path.as_str());
            return call.fail(
                EXIT_NOT_FOUND,
                "file_not_found",
                &tr!("brulion::cli", "Cannot read %1", path),
                details,
            );
        };
        if bytes.len() < 8 || &bytes[..4] != brulion_wasm_plugins::WASM_MAGIC {
            return call.fail(
                EXIT_USAGE,
                "invalid_wasm",
                &tr!(
                    "brulion::cli",
                    "File %1 is not a valid WebAssembly binary (missing \\0asm header)",
                    path
                ),
                Object::new(),
            );
        }
        if let Err(err) = brulion_wasm_plugins::validate_zero_wasi(&bytes) {
            return call.fail(
                EXIT_PARSE,
                "disallowed_import",
                &format!("Zero-WASI import validation failed for {path}: {err}"),
                Object::new(),
            );
        }
        bytes
    };

    let b64 = brulion_crypto::encode_base64(&bytes);
    let mut params = Object::new();
    params.insert("id", trimmed(&call.str("id")));
    params.insert("wasmBase64", b64);
    copy_given(call, &mut params, &["title", "permissions"]);
    luau_result(call, "load", &params, |err| {
        tr!(
            "brulion::cli",
            "The live WASM plugin does not load: %1",
            err
        )
    })
}

/// `app unload`.
pub(super) fn app_unload(call: &mut Call<'_>) -> CommandResult {
    let mut params = Object::new();
    params.insert("id", trimmed(&call.str("id")));
    app_result(call, "unload", &params, 20_000)
}

/// `app reload`.
pub(super) fn app_reload(call: &mut Call<'_>) -> CommandResult {
    app_result(call, "reload", &Object::new(), 20_000)
}

/// `app console`.
pub(super) fn app_console(call: &mut Call<'_>) -> CommandResult {
    let mut params = Object::new();
    if call.has("since") {
        params.insert("since", call.integer("since", 0).max(0));
    }
    if call.has("limit") {
        params.insert("limit", call.integer("limit", 200).clamp(1, 1000));
    }
    app_result(call, "console", &params, 20_000)
}

/// `app settings`.
pub(super) fn app_settings(call: &mut Call<'_>) -> CommandResult {
    app_result(call, "settings", &Object::new(), 20_000)
}

/// `app set`.
pub(super) fn app_set(call: &mut Call<'_>) -> CommandResult {
    let Some(value) = json_word(&call.str("value")) else {
        return call.fail(
            EXIT_USAGE,
            "missing_argument",
            &tr!(
                "brulion::cli",
                "set needs a value (JSON; a bare word is a string)"
            ),
            Object::new(),
        );
    };
    let mut params = Object::new();
    params.insert("key", trimmed(&call.str("key")));
    params.insert("value", value);
    app_result(call, "set", &params, 20_000)
}

/// `app theme`.
pub(super) fn app_theme(call: &mut Call<'_>) -> CommandResult {
    let mut params = Object::new();
    let raw = trimmed(&call.text("tokens")).to_owned();
    if !raw.is_empty() {
        let obj = match parse(raw.as_bytes()) {
            Ok(Value::Object(obj)) => obj,
            _ => {
                return call.fail(
                    EXIT_USAGE,
                    "bad_tokens",
                    &tr!(
                        "brulion::cli",
                        "The tokens are a JSON object ({\"accent\": \"#3a7\", \"dark\": {\"bg\": \"#0b0d10\"}})"
                    ),
                    Object::new(),
                );
            }
        };
        if let Err(why) = theme_layer_from(&json_object_to_variant_map(&obj)) {
            return call.fail(EXIT_USAGE, "bad_tokens", &why, Object::new());
        }
        if call.flag("clear") {
            return call.fail(
                EXIT_USAGE,
                "bad_arguments",
                &tr!("brulion::cli", "Give tokens or --clear, not both"),
                Object::new(),
            );
        }
        params.insert("tokens", obj);
    }
    if call.flag("clear") {
        params.insert("clear", true);
    }
    if call.flag("catalog") {
        params.insert("catalog", true);
    }
    app_result(call, "theme", &params, 20_000)
}

/// `app contributions`.
pub(super) fn app_contributions(call: &mut Call<'_>) -> CommandResult {
    let mut params = Object::new();
    let slot = trimmed(&call.str("slot")).to_owned();
    if !slot.is_empty() {
        if !is_contribution_slot(&slot) {
            let mut details = Object::new();
            details.insert(
                "slots",
                Value::Array(
                    contribution_slots()
                        .iter()
                        .map(|&s| Value::from(s))
                        .collect(),
                ),
            );
            return call.fail(
                EXIT_USAGE,
                "bad_slot",
                &tr!("brulion::cli", "Unknown slot %1", slot),
                details,
            );
        }
        params.insert("slot", slot);
    }
    app_result(call, "contributions", &params, 20_000)
}

/// `app inspect`.
pub(super) fn app_inspect(call: &mut Call<'_>) -> CommandResult {
    let mut params = Object::new();
    let handle = trimmed(&call.str("handle")).to_owned();
    if !handle.is_empty() {
        params.insert("handle", handle);
    }
    if call.has("depth") {
        params.insert("depth", call.integer("depth", 3).clamp(0, 8));
    }
    if call.flag("properties") {
        params.insert("properties", true);
    }
    if call.has("limit") {
        params.insert("limit", call.integer("limit", 500).clamp(1, 2000));
    }
    app_result(call, "inspect", &params, 20_000)
}

/// `app set-property`.
pub(super) fn app_set_property(call: &mut Call<'_>) -> CommandResult {
    let Some(value) = json_word(&call.str("value")) else {
        return call.fail(
            EXIT_USAGE,
            "missing_argument",
            &tr!(
                "brulion::cli",
                "set-property needs a value (JSON; a bare word is a string)"
            ),
            Object::new(),
        );
    };
    let mut params = Object::new();
    params.insert("handle", trimmed(&call.str("handle")));
    params.insert("name", trimmed(&call.str("name")));
    params.insert("value", value);
    app_result(call, "setProperty", &params, 20_000)
}

/// `app events`.
pub(super) fn app_events(call: &mut Call<'_>) -> CommandResult {
    let mut params = Object::new();
    if call.has("since") {
        params.insert("since", call.integer("since", 0).max(0));
    }
    let wait = call.integer("wait", 0).clamp(0, 30_000);
    if wait > 0 {
        params.insert("wait", wait);
    }
    let timeout_ms = u64::try_from(wait).unwrap_or(0) + 15_000;
    app_result(call, "events", &params, timeout_ms)
}

/// `app changes`.
pub(super) fn app_changes(call: &mut Call<'_>) -> CommandResult {
    app_result(call, "changes", &Object::new(), 20_000)
}

/// `app revert`.
pub(super) fn app_revert(call: &mut Call<'_>) -> CommandResult {
    let mut params = Object::new();
    copy_given(call, &mut params, &["who"]);
    app_result(call, "revert", &params, 20_000)
}

// ---- The AI chat (docs/CLI.md "Conversations") --------------------------------------------------

fn chat_wait_ms(call: &Call<'_>) -> i32 {
    call.integer("timeout", 60_000).clamp(0, 600_000)
}

fn chat_wait_result(call: &Call<'_>, outcome: Object) -> CommandResult {
    let state = outcome.value("state").to_qstring();
    if state == "failed" {
        let failure = outcome.value("failure").to_qstring();
        return call.fail(
            EXIT_INTERNAL,
            "turn_failed",
            &tr!(
                "brulion::cli",
                "The conversation's turn failed: %1",
                failure
            ),
            outcome,
        );
    }
    if state == "asking" {
        let question = outcome.value("question").get("text").to_qstring();
        return call.fail(
            EXIT_UNAVAILABLE,
            "waiting_for_user",
            &tr!(
                "brulion::cli",
                "The conversation waits for the user's answer in the app: %1",
                question
            ),
            outcome,
        );
    }
    call.ok(outcome, "")
}

fn chat_command(
    call: &mut Call<'_>,
    method: &str,
    params: &Object,
    can_wait: bool,
) -> CommandResult {
    let wait = can_wait && call.flag("wait");
    if call.dry_run() {
        let mut o = Object::new();
        o.insert("dryRun", true);
        o.insert("method", method);
        o.insert("params", params.clone());
        o.insert("wait", wait);
        return call.ok(o, "");
    }
    let Some(mut client) = connect_app(call, true) else {
        return call.failed();
    };
    let Some(result) = call_app(call, &mut client, method, params, 20_000) else {
        return call.failed();
    };
    if !wait {
        return call.ok(result, "");
    }
    let ms = chat_wait_ms(call);
    let mut wait_params = Object::new();
    wait_params.insert("path", result.get("path").to_qstring());
    wait_params.insert("ms", ms);
    let timeout_ms = u64::try_from(ms).unwrap_or(60_000) + 15_000;
    let Some(outcome) = call_app(call, &mut client, "chatWait", &wait_params, timeout_ms) else {
        return call.failed();
    };
    chat_wait_result(call, outcome.to_object())
}

/// `app chat list`.
pub(super) fn app_chat_list(call: &mut Call<'_>) -> CommandResult {
    let mut params = Object::new();
    copy_given(call, &mut params, &["parent"]);
    if call.has("limit") {
        params.insert("limit", call.integer("limit", 50).clamp(1, 500));
    }
    chat_command(call, "chats", &params, false)
}

/// `app chat read`.
pub(super) fn app_chat_read(call: &mut Call<'_>) -> CommandResult {
    let mut params = Object::new();
    params.insert("path", call.str("conversation"));
    for key in ["from", "limit", "offset"] {
        if call.has(key) {
            params.insert(key, call.integer(key, 0).max(0));
        }
    }
    if params.contains_key("limit") {
        let clamped = params.value("limit").to_int().clamp(1, 200);
        params.insert("limit", clamped);
    }
    chat_command(call, "chatRead", &params, false)
}

/// `--pictures`' file names: `"a.jpg,b.png"`, or a list (an MCP client's); blanks left out.
fn picture_files(given: &Value) -> Vec<String> {
    let mut files = Vec::new();
    if let Some(list) = given.as_array() {
        for v in list {
            let file = trimmed(&v.to_qstring()).to_owned();
            if !file.is_empty() {
                files.push(file);
            }
        }
    } else {
        for part in given.to_qstring().split(',') {
            let file = trimmed(part).to_owned();
            if !file.is_empty() {
                files.push(file);
            }
        }
    }
    files
}

fn read_pictures(call: &mut Call<'_>, params: &mut Object) -> bool {
    if !call.has("pictures") {
        return true;
    }
    let files = picture_files(call.args.value("pictures"));
    let mut pictures = Vec::new();
    let max_bytes = u64::try_from(MAX_REMOTE_PICTURE_BYTES).unwrap_or(4 * 1024 * 1024);
    for file in files {
        let ok = std::fs::metadata(&file).is_ok_and(|m| m.is_file() && m.len() <= max_bytes);
        let bytes = if ok { std::fs::read(&file).ok() } else { None };
        let Some(data) = bytes else {
            call.set_error(
                EXIT_USAGE,
                "bad_pictures",
                &tr!(
                    "brulion::cli",
                    "%1 cannot be sent: no such file, or larger than %2 bytes",
                    file,
                    MAX_REMOTE_PICTURE_BYTES
                ),
                Object::new(),
            );
            return false;
        };
        let name = Path::new(&file)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| file.clone());
        pictures.push(RemotePicture { name, data });
    }
    let list = pictures_json(&pictures);
    let list_value = Value::Array(list);
    if let Err(why) = remote_pictures_from_json(&list_value) {
        call.set_error(EXIT_USAGE, "bad_pictures", &why, Object::new());
        return false;
    }
    if let Value::Array(arr) = list_value
        && !arr.is_empty()
    {
        params.insert("pictures", arr);
    }
    true
}

/// `app chat start`.
pub(super) fn app_chat_start(call: &mut Call<'_>) -> CommandResult {
    let text = call.text("text");
    let mut params = Object::new();
    params.insert("text", text);
    copy_given(
        call,
        &mut params,
        &["partner", "page", "parent", "project", "worktree", "branch"],
    );
    if call.flag("wake") {
        params.insert("wake", true);
    }
    if !read_pictures(call, &mut params) {
        return call.failed();
    }
    chat_command(call, "chatStart", &params, true)
}

/// `app chat send`.
pub(super) fn app_chat_send(call: &mut Call<'_>) -> CommandResult {
    if call.flag("queue") && call.flag("steer") {
        return call.fail(
            EXIT_USAGE,
            "bad_args",
            &tr!("brulion::cli", "--queue and --steer exclude each other"),
            Object::new(),
        );
    }
    let text = call.text("text");
    let mut params = Object::new();
    params.insert("path", call.str("conversation"));
    params.insert("text", text);
    if call.flag("queue") {
        params.insert("queue", true);
    }
    if call.flag("steer") {
        params.insert("mode", "steer");
    }
    if call.flag("wake") {
        params.insert("wake", true);
    }
    if !read_pictures(call, &mut params) {
        return call.failed();
    }
    chat_command(call, "chatSend", &params, true)
}

/// `app chat option`.
pub(super) fn app_chat_option(call: &mut Call<'_>) -> CommandResult {
    let mut params = Object::new();
    params.insert("path", call.str("conversation"));
    params.insert("option", call.str("option"));
    params.insert("value", call.str("value"));
    chat_command(call, "chatOption", &params, false)
}

/// `app chat resume`.
pub(super) fn app_chat_resume(call: &mut Call<'_>) -> CommandResult {
    let mut params = Object::new();
    params.insert("path", call.str("conversation"));
    chat_command(call, "chatResume", &params, false)
}

/// `app chat wait`.
pub(super) fn app_chat_wait(call: &mut Call<'_>) -> CommandResult {
    let ms = chat_wait_ms(call);
    let mut params = Object::new();
    params.insert("path", call.str("conversation"));
    params.insert("ms", ms);
    if call.dry_run() {
        let mut o = Object::new();
        o.insert("dryRun", true);
        o.insert("method", "chatWait");
        o.insert("params", params);
        return call.ok(o, "");
    }
    let Some(mut client) = connect_app(call, true) else {
        return call.failed();
    };
    let timeout_ms = u64::try_from(ms).unwrap_or(60_000) + 15_000;
    let Some(outcome) = call_app(call, &mut client, "chatWait", &params, timeout_ms) else {
        return call.failed();
    };
    chat_wait_result(call, outcome.to_object())
}

/// `app chat stop`.
pub(super) fn app_chat_stop(call: &mut Call<'_>) -> CommandResult {
    let mut params = Object::new();
    params.insert("path", call.str("conversation"));
    chat_command(call, "chatStop", &params, false)
}

/// `app chat partners`.
pub(super) fn app_chat_partners(call: &mut Call<'_>) -> CommandResult {
    chat_command(call, "chatPartners", &Object::new(), false)
}

/// `app chat schedule list`.
pub(super) fn app_chat_schedules(call: &mut Call<'_>) -> CommandResult {
    chat_command(call, "chatSchedules", &Object::new(), false)
}

fn schedule_fields(call: &Call<'_>) -> Object {
    let mut params = Object::new();
    copy_given(
        call,
        &mut params,
        &["prompt", "when", "title", "partner", "destination"],
    );
    if call.flag("continue") {
        params.insert("destination", "continue");
    }
    if call.flag("enable") {
        params.insert("enabled", true);
    }
    if call.flag("disable") || call.flag("disabled") {
        params.insert("enabled", false);
    }
    params
}

/// `app chat schedule add`.
pub(super) fn app_chat_schedule_add(call: &mut Call<'_>) -> CommandResult {
    let params = schedule_fields(call);
    chat_command(call, "chatScheduleAdd", &params, false)
}

/// `app chat schedule set`.
pub(super) fn app_chat_schedule_set(call: &mut Call<'_>) -> CommandResult {
    let mut params = schedule_fields(call);
    params.insert("id", call.str("id"));
    chat_command(call, "chatScheduleSet", &params, false)
}

/// `app chat schedule remove`.
pub(super) fn app_chat_schedule_remove(call: &mut Call<'_>) -> CommandResult {
    let mut params = Object::new();
    params.insert("id", call.str("id"));
    chat_command(call, "chatScheduleRemove", &params, false)
}

/// `app chat schedule run`.
pub(super) fn app_chat_schedule_run(call: &mut Call<'_>) -> CommandResult {
    let mut params = Object::new();
    params.insert("id", call.str("id"));
    chat_command(call, "chatScheduleRun", &params, false)
}

fn secret_wait_ms(call: &Call<'_>) -> i32 {
    call.integer("timeout", 300_000).clamp(1000, 900_000)
}

/// `app chat request-secret`.
pub(super) fn app_chat_request_secret(call: &mut Call<'_>) -> CommandResult {
    let ms = secret_wait_ms(call);
    let mut params = Object::new();
    params.insert("label", call.str("label"));
    params.insert("ms", ms);
    copy_given(
        call,
        &mut params,
        &["reason", "placeholder", "url", "delivery"],
    );
    if call.has("conversation") {
        params.insert("path", call.str("conversation"));
    }
    if tunnelled(call) {
        if call.has("delivery") && call.str("delivery") == "file" {
            return call.fail(
                EXIT_USAGE,
                "no_file_here",
                &tr!(
                    "brulion::cli",
                    "The app runs on %1: a file of the secret would be written there; ask with --delivery value",
                    tunnel_device(call)
                ),
                Object::new(),
            );
        }
        params.insert("delivery", "value");
    }
    if call.dry_run() {
        let mut o = Object::new();
        o.insert("dryRun", true);
        o.insert("method", "chatRequestSecret");
        o.insert("params", params);
        return call.ok(o, "");
    }
    let Some(mut client) = connect_app(call, true) else {
        return call.failed();
    };
    let timeout_ms = u64::try_from(ms).unwrap_or(300_000) + 15_000;
    let Some(result) = call_app(call, &mut client, "chatRequestSecret", &params, timeout_ms) else {
        return call.failed();
    };
    call.ok(result, "")
}

/// `app chat live`.
pub(super) fn app_chat_live(call: &mut Call<'_>) -> CommandResult {
    let since = if call.has("since") {
        call.args.value("since").to_integer_or(-1)
    } else {
        -1
    };
    let timeout = call.integer("timeout", 30_000).clamp(0, 60_000);
    let mut params = Object::new();
    params.insert("since", since.clamp(-1, 1_000_000_000_000_000_i64));
    params.insert("timeout", timeout);
    if call.has("path") {
        params.insert("path", call.str("path"));
    }
    if call.dry_run() {
        let mut o = Object::new();
        o.insert("dryRun", true);
        o.insert("method", "chatLive");
        o.insert("params", params);
        return call.ok(o, "");
    }
    let Some(mut client) = connect_app(call, true) else {
        return call.failed();
    };
    let timeout_ms = u64::try_from(timeout).unwrap_or(30_000) + 15_000;
    let Some(result) = call_app(call, &mut client, "chatLive", &params, timeout_ms) else {
        return call.failed();
    };
    call.ok(result, "")
}

/// `app chat answer`.
pub(super) fn app_chat_answer(call: &mut Call<'_>) -> CommandResult {
    let mut params = Object::new();
    params.insert("path", call.str("conversation"));
    params.insert("option", call.str("option"));
    app_result(call, "chatAnswer", &params, 20_000)
}

/// `app chat notify`.
pub(super) fn app_chat_notify(call: &mut Call<'_>) -> CommandResult {
    let text = call.text("text");
    let mut params = Object::new();
    params.insert("text", text);
    copy_given(call, &mut params, &["title", "page"]);
    if call.has("conversation") {
        params.insert("path", call.str("conversation"));
    }
    chat_command(call, "chatNotify", &params, false)
}

/// `app hooks serve`.
pub(super) fn app_hooks_serve(call: &mut Call<'_>) -> CommandResult {
    call.fail(
        EXIT_USAGE,
        "not_a_tool",
        &tr!(
            "brulion::cli",
            "app hooks serve starts the server; it is no tool of its own"
        ),
        Object::new(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn target_words_recognize_handles_points_and_text() {
        assert!(target_from_word("").is_empty());
        assert_eq!(target_from_word("h12").value("handle").to_qstring(), "h12");
        assert_eq!(target_from_word("h0").value("handle").to_qstring(), "h0");
        assert_eq!(target_from_word("h").value("text").to_qstring(), "h");
        assert_eq!(target_from_word("h12a").value("text").to_qstring(), "h12a");

        for word in [
            "120,340",
            "120, 340",
            "120x340",
            "120 x 340",
            "120 340",
            "  120 , 340 ",
        ] {
            let obj = target_from_word(word);
            assert_eq!(obj.value("x").to_double(), 120.0, "{word:?}");
            assert_eq!(obj.value("y").to_double(), 340.0, "{word:?}");
        }
        let neg = target_from_word("-5.5, 3.25");
        assert_eq!(neg.value("x").to_double(), -5.5);
        assert_eq!(neg.value("y").to_double(), 3.25);
        assert_eq!(
            target_from_word("Zapisz").value("text").to_qstring(),
            "Zapisz"
        );
        assert_eq!(
            target_from_word("10\t20").value("text").to_qstring(),
            "10\t20"
        );
    }

    #[test]
    fn json_words_parse_json_or_keep_bare_string() {
        assert_eq!(json_word(""), None);
        assert_eq!(json_word("   "), None);
        assert_eq!(json_word("true"), Some(Value::Bool(true)));
        assert_eq!(json_word("42"), Some(Value::Integer(42)));
        assert_eq!(json_word("1.5"), Some(Value::Double(1.5)));
        assert_eq!(json_word("compact"), Some(Value::from("compact")));
        assert_eq!(json_word("\"42\""), Some(Value::from("42")));
        assert_eq!(
            json_word("[1, 2]"),
            Some(Value::Array(vec![Value::Integer(1), Value::Integer(2)]))
        );
    }

    #[test]
    fn picture_files_split_strings_and_read_arrays() {
        assert_eq!(
            picture_files(&Value::from("a.jpg, b.png , ,c.webp")),
            vec!["a.jpg", "b.png", "c.webp"]
        );
        assert_eq!(
            picture_files(&Value::Array(vec![
                Value::from(" one.png "),
                Value::from(""),
                Value::from("two.jpg"),
            ])),
            vec!["one.png", "two.jpg"]
        );
    }

    #[test]
    fn control_error_exit_codes() {
        assert_eq!(exit_for(control_error::BAD_PARAMS), EXIT_USAGE);
        assert_eq!(exit_for("bad_option"), EXIT_USAGE);
        assert_eq!(exit_for("bad_pictures"), EXIT_USAGE);
        assert_eq!(exit_for(control_error::NOT_FOUND), EXIT_NOT_FOUND);
        assert_eq!(exit_for(control_error::TIMEOUT), EXIT_NOT_FOUND);
        assert_eq!(exit_for(control_error::OFF_SCREEN), EXIT_NOT_FOUND);
        assert_eq!(exit_for(control_error::STALE_HANDLE), EXIT_CONFLICT);
        assert_eq!(exit_for(control_error::BUSY), EXIT_CONFLICT);
        assert_eq!(exit_for("no_question"), EXIT_CONFLICT);
        assert_eq!(exit_for("not_held"), EXIT_CONFLICT);
        assert_eq!(exit_for(control_error::NOTE_LOCKED), EXIT_CONFLICT);
        assert_eq!(exit_for(control_error::NOTE_ENCRYPTED), EXIT_CONFLICT);
        assert_eq!(exit_for(control_error::CONFLICT), EXIT_CONFLICT);
        assert_eq!(exit_for(control_error::NOT_READY), EXIT_UNAVAILABLE);
        assert_eq!(exit_for(control_error::UNAUTHORIZED), EXIT_UNAVAILABLE);
        assert_eq!(exit_for(control_error::REFUSED), EXIT_REFUSED);
        assert_eq!(exit_for(control_error::FAILED), EXIT_INTERNAL);
    }
}
