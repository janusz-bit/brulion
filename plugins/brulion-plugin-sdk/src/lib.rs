//! Guest SDK for writing Brulion WebAssembly plugins (`wasm32-unknown-unknown`).
//!
//! Implement [`Plugin`] on your plugin struct and call [`export_plugin!`] once in `src/lib.rs`:
//!
//! ```ignore
//! #![forbid(unsafe_code)]
//! use brulion_plugin_sdk::prelude::*;
//!
//! #[derive(Default)]
//! struct MyPlugin;
//!
//! impl Plugin for MyPlugin {
//!     fn manifest(&mut self) -> Value {
//!         json!({
//!             "commands": [{ "name": "hello", "label": "Hello" }]
//!         })
//!     }
//!     fn call(&mut self, req: CallRequest) -> Result<Value, String> {
//!         match (req.kind.as_str(), req.name.as_str()) {
//!             ("command", "hello") => Ok(json!(format!("Hello! Today is {}", brulion::today()?))),
//!             _ => Err(format!("unknown call {}/{}", req.kind, req.name)),
//!         }
//!     }
//! }
//!
//! brulion_plugin_sdk::export_plugin!(MyPlugin);
//! ```

pub mod brulion;
pub mod ffi;
pub mod ui;

pub use serde_json::{self, Map, Value, json};

/// Incoming dispatch request passed to [`Plugin::call`].
#[derive(Debug, Clone, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CallRequest {
    pub kind: String,
    pub name: String,
    #[serde(default)]
    pub action: String,
    #[serde(default)]
    pub params: Value,
}

/// Trait implemented by every Rust Brulion WASM plugin.
pub trait Plugin: Default + 'static {
    /// Returns the plugin's JSON manifest (`commands`, `views`, `hooks`, `macros`, `variables`,
    /// `settings`). May call read-only host functions such as `brulion::ui_lang()`.
    fn manifest(&mut self) -> Value;

    /// Handles a command, view render, view action, hook, macro, or template variable call.
    fn call(&mut self, req: CallRequest) -> Result<Value, String>;

    /// Optional ABI v2 cooperative cleanup hook invoked before generation swap or unload.
    fn dispose(&mut self) {}
}

/// An object with `fields` moved into it. (`json!` copies a [`Value`] it is given, with all that is
/// below it: a tree built with it is copied once more at every level.)
pub(crate) fn object<const N: usize>(fields: [(&str, Value); N]) -> Value {
    let mut map = Map::new();
    for (key, value) in fields {
        map.insert(key.into(), value);
    }
    Value::Object(map)
}

/// Internal trampoline invoked by [`export_plugin!`].
pub fn dispatch_manifest<P: Plugin>(plugin: &mut P) -> i64 {
    let manifest = plugin.manifest();
    let bytes = serde_json::to_vec(&manifest).unwrap_or_else(|_| b"{}".to_vec());
    ffi::leak_bytes(bytes)
}

/// The call the host asks for. (Read as a text, like the host's answers: `serde_json::from_slice`
/// would be a second JSON reader in every plugin, some 10 kB.)
fn request(raw: &[u8]) -> Result<CallRequest, String> {
    std::str::from_utf8(raw)
        .map_err(|err| err.to_string())
        .and_then(|json| serde_json::from_str(json).map_err(|err| err.to_string()))
        .map_err(|err| format!("invalid request JSON: {err}"))
}

/// What the host gets for a call.
fn response(result: Result<Value, String>) -> Value {
    match result {
        Ok(value) => object([("ok", true.into()), ("value", value)]),
        Err(error) => object([("ok", false.into()), ("error", error.into())]),
    }
}

/// Internal trampoline invoked by [`export_plugin!`].
pub fn dispatch_call<P: Plugin>(plugin: &mut P, raw_req: &[u8]) -> i64 {
    let result = request(raw_req).and_then(|req| plugin.call(req));
    let bytes =
        serde_json::to_vec(&response(result)).unwrap_or_else(|_| b"{\"ok\":false}".to_vec());
    ffi::leak_bytes(bytes)
}

/// Convenient prelude re-exporting common plugin types and helpers.
pub mod prelude {
    pub use crate::{CallRequest, Map, Plugin, Value, brulion, json, ui};
}

/// Exports the standard Brulion WASM ABI v1 entry points for a [`Plugin`] type.
#[macro_export]
macro_rules! export_plugin {
    ($plugin_ty:ident) => {
        #[allow(unsafe_code)]
        mod __brulion_wasm_exports {
            use ::std::cell::RefCell;

            type PluginTy = super::$plugin_ty;

            thread_local! {
                static INSTANCE: RefCell<Option<PluginTy>> = const { RefCell::new(None) };
            }

            fn with_plugin<R>(f: impl FnOnce(&mut PluginTy) -> R) -> R {
                INSTANCE.with(|cell| {
                    let mut borrow = cell.borrow_mut();
                    let plugin = borrow.get_or_insert_with(<PluginTy as Default>::default);
                    f(plugin)
                })
            }

            #[unsafe(no_mangle)]
            pub extern "C" fn brulion_abi_version() -> i32 {
                $crate::ffi::ABI_VERSION
            }

            #[unsafe(no_mangle)]
            pub extern "C" fn brulion_alloc(len: i32) -> i32 {
                $crate::ffi::alloc_guest(len)
            }

            #[unsafe(no_mangle)]
            pub extern "C" fn brulion_dealloc(ptr: i32, len: i32) {
                $crate::ffi::dealloc_guest(ptr, len)
            }

            #[unsafe(no_mangle)]
            pub extern "C" fn brulion_manifest() -> i64 {
                with_plugin(|p| $crate::dispatch_manifest(p))
            }

            #[unsafe(no_mangle)]
            pub extern "C" fn brulion_call(req_ptr: i32, req_len: i32) -> i64 {
                // SAFETY: Host passes a buffer allocated via `brulion_alloc`.
                let slice = unsafe { $crate::ffi::read_guest_slice(req_ptr, req_len) };
                with_plugin(|p| $crate::dispatch_call(p, slice))
            }
        }
    };
}

/// Exports Brulion WASM ABI v2 entry points (`brulion_abi_version() -> 2` and `brulion_dispose`).
#[macro_export]
macro_rules! export_plugin_v2 {
    ($plugin_ty:ident) => {
        #[allow(unsafe_code)]
        mod __brulion_wasm_exports_v2 {
            use ::std::cell::RefCell;

            type PluginTy = super::$plugin_ty;

            thread_local! {
                static INSTANCE: RefCell<Option<PluginTy>> = const { RefCell::new(None) };
            }

            fn with_plugin<R>(f: impl FnOnce(&mut PluginTy) -> R) -> R {
                INSTANCE.with(|cell| {
                    let mut borrow = cell.borrow_mut();
                    let plugin = borrow.get_or_insert_with(<PluginTy as Default>::default);
                    f(plugin)
                })
            }

            #[unsafe(no_mangle)]
            pub extern "C" fn brulion_abi_version() -> i32 {
                $crate::ffi::ABI_VERSION_V2
            }

            #[unsafe(no_mangle)]
            pub extern "C" fn brulion_alloc(len: i32) -> i32 {
                $crate::ffi::alloc_guest(len)
            }

            #[unsafe(no_mangle)]
            pub extern "C" fn brulion_dealloc(ptr: i32, len: i32) {
                $crate::ffi::dealloc_guest(ptr, len)
            }

            #[unsafe(no_mangle)]
            pub extern "C" fn brulion_manifest() -> i64 {
                with_plugin(|p| $crate::dispatch_manifest(p))
            }

            #[unsafe(no_mangle)]
            pub extern "C" fn brulion_call(req_ptr: i32, req_len: i32) -> i64 {
                // SAFETY: Host passes a buffer allocated via `brulion_alloc`.
                let slice = unsafe { $crate::ffi::read_guest_slice(req_ptr, req_len) };
                with_plugin(|p| $crate::dispatch_call(p, slice))
            }

            #[unsafe(no_mangle)]
            pub extern "C" fn brulion_dispose() -> i32 {
                INSTANCE.with(|cell| {
                    if let Some(mut plugin) = cell.borrow_mut().take() {
                        $crate::Plugin::dispose(&mut plugin);
                    }
                });
                0
            }
        }
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn call_request_deserializes_defaults_and_polish_params() {
        let minimal: CallRequest =
            serde_json::from_str(r#"{"kind":"command","name":"dodaj"}"#).expect("minimal req");
        assert_eq!(minimal.kind, "command");
        assert_eq!(minimal.name, "dodaj");
        assert_eq!(minimal.action, "");
        assert_eq!(minimal.params, Value::Null);

        let full: CallRequest = serde_json::from_str(
            r#"{"kind":"action","name":"widok","action":"zapisz","params":{"tytuł":"Zażółć gęślą jaźń","liczba":3}}"#,
        )
        .expect("full req");
        assert_eq!(full.action, "zapisz");
        assert_eq!(full.params["tytuł"], "Zażółć gęślą jaźń");
        assert_eq!(full.params["liczba"], 3);

        // Missing required `kind` or malformed JSON fails cleanly.
        assert!(serde_json::from_str::<CallRequest>(r#"{"name":"x"}"#).is_err());
        assert!(serde_json::from_str::<CallRequest>("{not-json").is_err());
    }

    #[test]
    fn a_response_has_the_value_itself_or_the_error() {
        let value = json!({ "text": "Zażółć gęślą jaźń" });
        let text = value["text"].as_str().map(str::as_ptr);
        let answer = response(Ok(value));
        assert_eq!(
            answer,
            json!({ "ok": true, "value": { "text": "Zażółć gęślą jaźń" } })
        );
        assert_eq!(answer["value"]["text"].as_str().map(str::as_ptr), text);
        assert_eq!(
            response(Err("nie ma nawyku „żółć”".into())),
            json!({ "ok": false, "error": "nie ma nawyku „żółć”" })
        );
    }
}
