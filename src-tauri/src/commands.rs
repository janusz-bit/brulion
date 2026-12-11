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
    let params_for_automation = params.clone();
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

    // Dispatch reactive vault automation rules asynchronously without blocking the RPC response.
    if let Ok(ref res_val) = outcome.result {
        let maybe_event = match method_for_reminders.as_str() {
            "page.create" | "page.createUnique" => Some(crate::automation::VaultEventInput {
                trigger: crate::paths::VaultRuleTriggerKind::NoteCreated,
                page_path: res_val
                    .pointer("/page/path")
                    .or_else(|| res_val.get("path"))
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("")
                    .to_owned(),
                page_title: res_val
                    .pointer("/page/title")
                    .or_else(|| params_for_automation.get("title"))
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("")
                    .to_owned(),
                tag: String::new(),
                text: params_for_automation
                    .get("content")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("")
                    .to_owned(),
            }),
            // A clicked link to a page that did not exist made it (empty, or a journal day).
            "page.followLink"
                if res_val.get("created").and_then(serde_json::Value::as_bool) == Some(true) =>
            {
                Some(crate::automation::VaultEventInput {
                    trigger: crate::paths::VaultRuleTriggerKind::NoteCreated,
                    page_path: res_val
                        .get("pageId")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("")
                        .to_owned(),
                    page_title: res_val
                        .get("title")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("")
                        .to_owned(),
                    tag: String::new(),
                    text: String::new(),
                })
            }
            "page.save" => {
                let text = params_for_automation
                    .get("content")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("");
                let page_path = res_val
                    .pointer("/page/path")
                    .or_else(|| params_for_automation.get("pageId"))
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("")
                    .to_owned();
                let page_title = res_val
                    .pointer("/page/title")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("")
                    .to_owned();
                let first_tag = text
                    .split_whitespace()
                    .find(|w| w.starts_with('#') && w.len() > 1)
                    .map(|w| w.trim_start_matches('#').to_owned())
                    .unwrap_or_default();
                if !first_tag.is_empty() {
                    let tag_ev = crate::automation::VaultEventInput {
                        trigger: crate::paths::VaultRuleTriggerKind::TagAdded,
                        page_path: page_path.clone(),
                        page_title: page_title.clone(),
                        tag: first_tag.clone(),
                        text: text.to_owned(),
                    };
                    let app_tag = app.clone();
                    tauri::async_runtime::spawn(async move {
                        let _ =
                            crate::automation::dispatch_vault_event_for_app(app_tag, tag_ev).await;
                    });
                }
                Some(crate::automation::VaultEventInput {
                    trigger: crate::paths::VaultRuleTriggerKind::NoteEdited,
                    page_path,
                    page_title,
                    tag: first_tag,
                    text: text.to_owned(),
                })
            }
            "tasks.toggle"
                if params_for_automation
                    .get("done")
                    .and_then(serde_json::Value::as_bool)
                    == Some(true)
                    || res_val
                        .pointer("/task/done")
                        .and_then(serde_json::Value::as_bool)
                        == Some(true) =>
            {
                Some(crate::automation::VaultEventInput {
                    trigger: crate::paths::VaultRuleTriggerKind::TaskCompleted,
                    page_path: res_val
                        .pointer("/task/pagePath")
                        .or_else(|| params_for_automation.get("pageId"))
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("")
                        .to_owned(),
                    page_title: res_val
                        .pointer("/task/pageTitle")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("")
                        .to_owned(),
                    tag: String::new(),
                    text: res_val
                        .pointer("/task/text")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("")
                        .to_owned(),
                })
            }
            _ => None,
        };
        if let Some(ev) = maybe_event {
            let app_ev = app.clone();
            tauri::async_runtime::spawn(async move {
                let _ = crate::automation::dispatch_vault_event_for_app(app_ev, ev).await;
            });
        }
    }
    outcome.result
}

pub(crate) async fn apply_host_effects<R: Runtime>(app: &AppHandle<R>, watcher: WatcherTransition) {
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

/// Reveals a backup `.zip` file (or the backups folder itself) in the host OS file manager.
#[tauri::command]
pub async fn backup_reveal_file<R: Runtime>(
    app: AppHandle<R>,
    backup_name: Option<String>,
) -> Result<bool, String> {
    use tauri_plugin_opener::OpenerExt;

    let folder: String = {
        let state = app.state::<Mutex<AppBackend>>();
        let mut backend = state.lock().unwrap_or_else(|e| e.into_inner());
        let val = backend
            .dispatch("backups.list", serde_json::json!({}))
            .map_err(|e| e.message)?;
        val.get("folder")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_string()
    };
    if folder.is_empty() {
        return Err("No backup folder configured".to_string());
    }
    let target = match backup_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(name) => {
            if name.contains('/') || name.contains('\\') || name.contains("..") {
                return Err("Invalid backup filename".to_string());
            }
            std::path::PathBuf::from(&folder).join(name)
        }
        None => std::path::PathBuf::from(&folder),
    };
    let target_str = target.to_string_lossy().into_owned();
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    if target.is_file() {
        app.opener()
            .reveal_item_in_dir(&target)
            .map_err(|e| format!("Could not reveal backup file: {e}"))?;
    } else {
        app.opener()
            .open_path(&target_str, None::<&str>)
            .map_err(|e| format!("Could not open backup folder: {e}"))?;
    }
    #[cfg(any(target_os = "android", target_os = "ios"))]
    app.opener()
        .open_path(&target_str, None::<&str>)
        .map_err(|e| format!("Could not open backup file: {e}"))?;
    Ok(true)
}
