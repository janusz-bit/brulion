//! Tauri IPC command entrypoints backed by [`crate::backend::AppBackend`].
//!
//! Kept in a submodule rather than crate root so `#[tauri::command]`'s crate-root
//! `#[macro_export]` helpers (`__cmd__rpc`, `__tauri_command_name_rpc`) do not collide with
//! the module-local `pub use` re-exports (`E0255`).

#![forbid(unsafe_code)]

use std::sync::Mutex;

use tauri::{AppHandle, Emitter, Manager, Runtime};

use crate::backend::{AppBackend, WatcherTransition};
use crate::reminders::ReminderRuntime;
use crate::rpc::{RpcError, SHELL_EVENT, ShellEvent};
use crate::{shell, watch};

/// Typed JSON-RPC entrypoint backed by [`AppBackend`] (`brulion-app-shell`).
///
/// Runs off the async executor via `spawn_blocking`, applies native host side-effects (updating
/// the asset-protocol scope and recursive vault watcher on `vault.open`/`vault.create`/`vault.close`),
/// and emits every drained [`crate::rpc::ShellEvent`] on [`SHELL_EVENT`] (`"brulion:event"`).
#[tauri::command]
pub async fn rpc<R: Runtime>(
    app: AppHandle<R>,
    method: String,
    params: Option<serde_json::Value>,
) -> Result<serde_json::Value, RpcError> {
    let app_for_work = app.clone();
    let params = params.unwrap_or(serde_json::Value::Null);

    // Release any OS directory watch before permanently deleting a notebook folder (especially
    // important on Windows where an open watch handle can block `remove_dir_all`).
    let pre_stopped_root = if method == "vault.delete"
        && params
            .get("deleteFiles")
            .and_then(serde_json::Value::as_bool)
            == Some(true)
    {
        let active = {
            let state = app.state::<Mutex<AppBackend>>();
            let backend = state.lock().unwrap_or_else(|e| e.into_inner());
            backend.active_vault_path().map(str::to_owned)
        };
        if let Some(ref root) = active {
            let _ = watch::stop_for_root(&app, root);
        }
        active
    } else {
        None
    };

    let method_for_reminders = method.clone();
    let outcome = tauri::async_runtime::spawn_blocking(move || {
        let state = app_for_work.state::<Mutex<AppBackend>>();
        let mut backend = state.lock().unwrap_or_else(|e| e.into_inner());
        backend.dispatch_with_effects(&method, params)
    })
    .await
    .map_err(|e| RpcError::internal(format!("RPC worker task failed: {e}")))?;

    let mut watcher = outcome.watcher;
    if outcome.result.is_err()
        && watcher.start.is_none()
        && let Some(prev_root) = pre_stopped_root
    {
        watcher.start = Some(prev_root);
    }
    apply_host_effects(&app, watcher).await;

    let mut vault_changed = false;
    for ev in outcome.events {
        if matches!(ev, ShellEvent::VaultChanged { .. }) {
            vault_changed = true;
        }
        if let Err(e) = app.emit(SHELL_EVENT, ev) {
            log::warn!("cannot emit {SHELL_EVENT}: {e}");
        }
    }
    if outcome.result.is_ok()
        && let Some(rt) = app.try_state::<ReminderRuntime>()
    {
        if matches!(
            method_for_reminders.as_str(),
            "vault.open"
                | "vault.create"
                | "vault.close"
                | "vault.delete"
                | "vault.openDocs"
                | "settings.set"
                | "theme.setAppearance"
        ) {
            rt.notify_settings_or_vault_changed(vault_changed);
        } else if vault_changed {
            rt.notify_index_changed();
        }
    }
    outcome.result
}

async fn apply_host_effects<R: Runtime>(app: &AppHandle<R>, watcher: WatcherTransition) {
    if let Some(old_root) = watcher.stop
        && let Err(e) = watch::stop_for_root(app, &old_root)
    {
        log::warn!("cannot stop watcher for {old_root}: {e}");
    }
    if let Some(new_root) = watcher.start {
        if let Err(e) = shell::allow_vault_assets_sync(app, &new_root) {
            log::warn!("cannot allow vault assets for {new_root}: {e}");
        }
        if let Err(e) = watch::start_for_root(app.clone(), new_root.clone()).await {
            log::warn!("cannot start watcher for {new_root}: {e}");
        }
    }
}
