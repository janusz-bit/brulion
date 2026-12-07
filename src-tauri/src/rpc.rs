//! Typed RPC envelopes, errors, shell events and JSON conversion helpers.
//!
//! Pure Rust (no Tauri dependency), so the backend can be unit-tested directly without
//! starting a webview or runtime.

#![forbid(unsafe_code)]

use std::fmt;

use brulion_qtjson::{Object as QtObject, Value as QtValue};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Number, Value};

/// Tauri event name on which the backend emits [`ShellEvent`] payloads to the webview.
pub const SHELL_EVENT: &str = "brulion:event";

/// Structured error returned by the `rpc` Tauri command.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RpcError {
    pub code: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details: Option<Value>,
}

impl RpcError {
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
            details: None,
        }
    }

    pub fn with_details(mut self, details: Value) -> Self {
        self.details = Some(details);
        self
    }

    pub fn invalid_params(message: impl Into<String>) -> Self {
        Self::new("INVALID_PARAMS", message)
    }

    pub fn method_not_found(method: &str) -> Self {
        Self::new("METHOD_NOT_FOUND", format!("Unknown RPC method: {method}"))
    }

    pub fn no_vault() -> Self {
        Self::new("NO_VAULT", "No notebook is currently open")
    }

    pub fn not_found(message: impl Into<String>) -> Self {
        Self::new("NOT_FOUND", message)
    }

    pub fn conflict(message: impl Into<String>) -> Self {
        Self::new("CONFLICT", message)
    }

    pub fn io(message: impl Into<String>) -> Self {
        Self::new("IO_ERROR", message)
    }
}

impl fmt::Display for RpcError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for RpcError {}

/// A push notification emitted from the Rust backend to the webview over [`SHELL_EVENT`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShellEvent {
    pub event: String,
    pub payload: Value,
}

impl ShellEvent {
    pub fn new(event: impl Into<String>, payload: Value) -> Self {
        Self {
            event: event.into(),
            payload,
        }
    }
}

/// Converts a [`brulion_qtjson::Value`] into a [`serde_json::Value`].
pub fn qtjson_to_serde(value: &QtValue) -> Value {
    match value {
        QtValue::Null | QtValue::Undefined => Value::Null,
        QtValue::Bool(b) => Value::Bool(*b),
        QtValue::Integer(n) => Value::from(*n),
        QtValue::Double(d) => Number::from_f64(*d).map_or(Value::Null, Value::Number),
        QtValue::String(s) => Value::String(s.as_str().to_owned()),
        QtValue::Array(items) => Value::Array(items.iter().map(qtjson_to_serde).collect()),
        QtValue::Object(obj) => qtjson_object_to_serde(obj),
    }
}

/// Converts a [`brulion_qtjson::Object`] into a [`serde_json::Value::Object`].
pub fn qtjson_object_to_serde(obj: &QtObject) -> Value {
    let mut map = Map::with_capacity(obj.len());
    for (k, v) in obj.iter() {
        map.insert(k.as_str().to_owned(), qtjson_to_serde(v));
    }
    Value::Object(map)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn rpc_error_serializes_without_empty_details() {
        let e = RpcError::no_vault();
        assert_eq!(
            serde_json::to_value(&e).unwrap(),
            json!({ "code": "NO_VAULT", "message": "No notebook is currently open" })
        );
        let detailed = RpcError::conflict("stale").with_details(json!({ "path": "a.md" }));
        assert_eq!(
            serde_json::to_value(&detailed).unwrap(),
            json!({
                "code": "CONFLICT",
                "message": "stale",
                "details": { "path": "a.md" }
            })
        );
    }

    #[test]
    fn qtjson_converts_losslessly_to_serde() {
        let mut obj = QtObject::new();
        obj.insert("title", "Zażółć");
        obj.insert("count", 42_i64);
        obj.insert("ok", true);
        obj.insert("ratio", 1.5_f64);
        obj.insert("list", vec![QtValue::from("a"), QtValue::Null]);
        assert_eq!(
            qtjson_object_to_serde(&obj),
            json!({
                "title": "Zażółć",
                "count": 42,
                "ok": true,
                "ratio": 1.5,
                "list": ["a", null]
            })
        );
    }
}
