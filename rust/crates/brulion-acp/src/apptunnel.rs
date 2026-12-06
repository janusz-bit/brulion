//! The running app's tools for an AI agent on another computer (`apptunnel.h`, docs/CLI.md "AI
//! agents for other devices" → "The app's live tools"): `brulion-cli acp serve` there gives such
//! an agent's session Brulion's MCP server in a mode whose `brulion_app_*` tools call back into the
//! server, and the server hands each call to the device over the device's stream — a JSON-RPC
//! request of its own (`_brulion/app`, an extension method of the Agent Client Protocol) among the
//! agent's messages —, which the app answers like its remote control's methods, in process.
//!
//! ```text
//! device → host   POST streams {agent, features: ["app"]}
//!                 session/new | load | resume  params._meta["brulion/app"] = {handle, control, chat}
//! host → device   {"jsonrpc": "2.0", "id": "_brulion/app#…", "method": "_brulion/app",
//!                  "params": {handle, scope: "control" | "chat", method, params}}
//! device → host   {"jsonrpc": "2.0", "id": "_brulion/app#…", "result": {ok: true, result}}
//!                 {"jsonrpc": "2.0", "id": "_brulion/app#…",
//!                  "result": {ok: false, error: {code, message, details?}}}
//! ```
//!
//! Pure: the messages and their checks; `acp serve` and the app carry them.

use brulion_qtjson::{Object, Value};
use brulion_util::strings::utf16_len;

use crate::json::{compact, obj, object, string};
use crate::text::left;

/// The feature a stream's request names when the device answers the app's calls.
pub const APP_FEATURE: &str = "app";
/// The method of a call to the device's app.
pub const APP_METHOD: &str = "_brulion/app";
/// The key of a session's [`AppSession`] in its request's params' `_meta`.
pub const APP_META_KEY: &str = "brulion/app";
/// The scopes of a call: the app's live tools, the chat's alone.
pub const APP_SCOPE_CONTROL: &str = "control";
pub const APP_SCOPE_CHAT: &str = "chat";
/// The largest call the device takes (the control protocol's request line is 1 MiB at most).
pub const MAX_APP_CALL_BYTES: usize = 1024 * 1024 + 4096;
/// The largest answer the device sends (a screenshot's PNG in base64 fits).
pub const MAX_APP_ANSWER_BYTES: usize = 12 * 1024 * 1024;
/// The largest screenshot sent as a picture.
pub const MAX_APP_PNG_BYTES: usize = 8 * 1024 * 1024;
/// The longest handle and method name.
pub const MAX_APP_HANDLE_CHARS: usize = 64;
pub const MAX_APP_METHOD_CHARS: usize = 64;

fn valid_handle(handle: &str) -> bool {
    if handle.is_empty() || utf16_len(handle) > MAX_APP_HANDLE_CHARS {
        return false;
    }
    handle
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// A method name of the control protocol: ASCII letters, at most [`MAX_APP_METHOD_CHARS`].
fn valid_method(method: &str) -> bool {
    if method.is_empty() || utf16_len(method) > MAX_APP_METHOD_CHARS {
        return false;
    }
    method.chars().all(|c| c.is_ascii_alphabetic())
}

fn compact_size(o: &Object) -> usize {
    compact(o).len()
}

/// What a session asks of the device's app (its request's `_meta`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AppSession {
    /// The device's name of the session's grants (letters, digits, "-", "_").
    pub handle: String,
    /// The live tools (the app driven and changed).
    pub control: bool,
    /// The chat's tools (brulion_app_chat_*: sub-conversations of its conversation).
    pub chat: bool,
}

impl AppSession {
    pub fn is_empty(&self) -> bool {
        self.handle.is_empty() || (!self.control && !self.chat)
    }

    pub fn to_json(&self) -> Object {
        obj([
            ("handle", self.handle.as_str().into()),
            ("control", self.control.into()),
            ("chat", self.chat.into()),
        ])
    }

    /// `None`: no object, or a handle that is none (empty, too long, other characters).
    pub fn from_json(value: &Value) -> Option<AppSession> {
        let o = value.as_object()?;
        let handle = string(o, "handle");
        if !valid_handle(&handle) {
            return None;
        }
        // (Only a true boolean asks: anything else is no.)
        Some(AppSession {
            handle,
            control: o.value("control").to_bool_or(false),
            chat: o.value("chat").to_bool_or(false),
        })
    }
}

/// `params` of a session's request with `session` in its `_meta` (other keys kept).
pub fn with_app_session(mut params: Object, session: &AppSession) -> Object {
    let mut meta = object(&params, "_meta");
    meta.insert(APP_META_KEY, session.to_json());
    params.insert("_meta", meta);
    params
}

/// The [`AppSession`] of a session/new, session/load or session/resume message, taken out of it
/// (its `_meta` left without it, dropped when nothing is left): what the host reads before the
/// agent gets the message. `None`: none (also a malformed one — taken out all the same).
pub fn take_app_session(message: &mut Object) -> Option<AppSession> {
    let method = string(message, "method");
    if method != "session/new" && method != "session/load" && method != "session/resume" {
        return None;
    }
    let mut params = object(message, "params");
    if !params.value("_meta").is_object() {
        return None;
    }
    let mut meta = object(&params, "_meta");
    if !meta.contains_key(APP_META_KEY) {
        return None;
    }
    let taken = meta.remove(APP_META_KEY).unwrap_or_default();
    let session = AppSession::from_json(&taken);
    if meta.is_empty() {
        params.remove("_meta");
    } else {
        params.insert("_meta", meta);
    }
    message.insert("params", params);
    session
}

/// A call to the device's app (the host's request).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct AppCall {
    /// The host's (a string or a number).
    pub id: Value,
    /// [`AppSession::handle`] of the session whose tools call.
    pub handle: String,
    /// [`APP_SCOPE_CONTROL`] or [`APP_SCOPE_CHAT`]: which of its grants.
    pub scope: String,
    /// A method of the remote control's protocol ("state", "theme", "chatStart" …).
    pub method: String,
    /// Its parameters (checked by the device as a socket's are).
    pub params: Object,
}

impl AppCall {
    pub fn to_message(&self) -> Object {
        let mut p = obj([
            ("handle", self.handle.as_str().into()),
            ("scope", self.scope.as_str().into()),
            ("method", self.method.as_str().into()),
        ]);
        if !self.params.is_empty() {
            p.insert("params", self.params.clone());
        }
        obj([
            ("jsonrpc", "2.0".into()),
            ("id", self.id.clone()),
            ("method", APP_METHOD.into()),
            ("params", p.into()),
        ])
    }

    /// The call of a JSON-RPC request of method [`APP_METHOD`]; `Err` with why when it is
    /// malformed (no id, no handle, another scope, no method, params no object, too large).
    pub fn from_message(message: &Object) -> Result<AppCall, String> {
        if string(message, "method") != APP_METHOD {
            return Err("not a call of the app".to_owned());
        }
        let id = message.value("id");
        if !id.is_string() && !id.is_double() {
            return Err("the call has no id".to_owned());
        }
        if compact_size(message) > MAX_APP_CALL_BYTES {
            return Err(format!(
                "the call is larger than {MAX_APP_CALL_BYTES} bytes"
            ));
        }
        let Some(p) = message.value("params").as_object() else {
            return Err("the call has no params".to_owned());
        };
        let handle = string(p, "handle");
        if !valid_handle(&handle) {
            return Err("the call names no session (handle)".to_owned());
        }
        let scope = string(p, "scope");
        if scope != APP_SCOPE_CONTROL && scope != APP_SCOPE_CHAT {
            return Err("the call's scope is neither control nor chat".to_owned());
        }
        let method = string(p, "method");
        if !valid_method(&method) {
            return Err("the call names no method of the app".to_owned());
        }
        let inner = p.value("params");
        if !inner.is_undefined() && !inner.is_null() && !inner.is_object() {
            return Err("the call's params are no object".to_owned());
        }
        Ok(AppCall {
            id: id.clone(),
            handle,
            scope,
            method,
            params: inner.to_object(),
        })
    }
}

/// The device's answer to a call: the remote control's, as its socket would give it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct AppAnswer {
    pub ok: bool,
    pub result: Value,
    /// A control error code ("bad_params", "unauthorized" …).
    pub code: String,
    pub message: String,
    pub details: Object,
}

impl AppAnswer {
    pub fn success(result: Value) -> AppAnswer {
        AppAnswer {
            ok: true,
            result: if result.is_undefined() {
                Value::Object(Object::new())
            } else {
                result
            },
            ..AppAnswer::default()
        }
    }

    pub fn failure(code: &str, message: &str, details: Object) -> AppAnswer {
        AppAnswer {
            code: if code.is_empty() { "failed" } else { code }.to_owned(),
            message: message.to_owned(),
            details,
            ..AppAnswer::default()
        }
    }

    /// {ok: true, result} | {ok: false, error: {code, message, details?}}.
    pub fn to_json(&self) -> Object {
        if self.ok {
            return obj([("ok", true.into()), ("result", self.result.clone())]);
        }
        let mut error = obj([
            ("code", self.code.as_str().into()),
            ("message", self.message.as_str().into()),
        ]);
        if !self.details.is_empty() {
            error.insert("details", self.details.clone());
        }
        obj([("ok", false.into()), ("error", error.into())])
    }

    /// The answer in a JSON-RPC response: its result as [`Self::to_json`] gives it; a JSON-RPC
    /// error (the device knows no such method: an older app) or anything else is a failure
    /// "failed" saying so.
    pub fn from_response(response: &Object) -> AppAnswer {
        if response.contains_key("error") {
            let e = object(response, "error");
            return AppAnswer::failure(
                "failed",
                &format!(
                    "The app on the device did not take the call ({}): {}",
                    e.value("code").to_int(),
                    left(&string(&e, "message"), 500)
                ),
                Object::new(),
            );
        }
        let r = object(response, "result");
        let ok = r.value("ok");
        if ok.is_bool() && ok.to_bool() && r.contains_key("result") {
            return AppAnswer::success(r.value("result").clone());
        }
        if ok.is_bool() && !ok.to_bool() && r.value("error").is_object() {
            let e = object(&r, "error");
            let code = string(&e, "code");
            if !code.is_empty() && utf16_len(&code) <= MAX_APP_METHOD_CHARS {
                return AppAnswer::failure(&code, &string(&e, "message"), object(&e, "details"));
            }
        }
        AppAnswer::failure(
            "failed",
            "The app on the device gave an answer that is none",
            Object::new(),
        )
    }
}

/// The device's JSON-RPC response to the call `id`: `answer`, or — larger than
/// [`MAX_APP_ANSWER_BYTES`] — a failure "failed" saying it was too large.
pub fn app_answer_message(id: &Value, answer: &AppAnswer) -> Object {
    let message = obj([
        ("jsonrpc", "2.0".into()),
        ("id", id.clone()),
        ("result", answer.to_json().into()),
    ]);
    if compact_size(&message) <= MAX_APP_ANSWER_BYTES {
        return message;
    }
    let too_large = AppAnswer::failure(
        "failed",
        &format!(
            "The app's answer is larger than {} MiB: ask for less",
            MAX_APP_ANSWER_BYTES >> 20
        ),
        Object::new(),
    );
    obj([
        ("jsonrpc", "2.0".into()),
        ("id", id.clone()),
        ("result", too_large.to_json().into()),
    ])
}
