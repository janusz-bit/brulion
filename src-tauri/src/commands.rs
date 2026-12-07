//! Tauri IPC command entrypoints backed by [`crate::backend::AppBackend`].
//!
//! Kept in a submodule rather than crate root so `#[tauri::command]`'s crate-root
//! `#[macro_export]` helpers (`__cmd__rpc`, `__tauri_command_name_rpc`) do not collide with
//! the module-local `pub use` re-exports (`E0255`).

#![forbid(unsafe_code)]

use std::sync::Mutex;

use tauri::{AppHandle, Emitter, Manager, Runtime};

use crate::backend::AppBackend;
use crate::rpc::{RpcError, SHELL_EVENT};

/// Typed JSON-RPC entrypoint backed by [`AppBackend`].
///
/// Runs off the async executor via `spawn_blocking`, then emits any drained
/// [`crate::rpc::ShellEvent`]s on [`SHELL_EVENT`] (`"brulion:event"`).
#[tauri::command]
pub async fn rpc<R: Runtime>(
    app: AppHandle<R>,
    method: String,
    params: Option<serde_json::Value>,
) -> Result<serde_json::Value, RpcError> {
    let app_for_work = app.clone();
    let params = params.unwrap_or(serde_json::Value::Null);
    let (result, events) = tauri::async_runtime::spawn_blocking(move || {
        let state = app_for_work.state::<Mutex<AppBackend>>();
        let mut backend = state.lock().unwrap_or_else(|e| e.into_inner());
        let res = backend.dispatch(&method, params);
        let events = backend.take_events();
        (res, events)
    })
    .await
    .map_err(|e| RpcError::io(format!("RPC worker task failed: {e}")))?;

    for ev in events {
        if let Err(e) = app.emit(SHELL_EVENT, ev) {
            log::warn!("cannot emit {SHELL_EVENT}: {e}");
        }
    }
    result
}
