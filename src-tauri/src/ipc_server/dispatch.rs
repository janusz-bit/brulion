//! Remote control method dispatcher (`dispatch_control_method`, `execute_revert`, core methods).

use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::Duration;

use brulion_ipc::protocol::{CONTROL_PROTOCOL_VERSION, control_error};
use tauri::{AppHandle, Emitter, Manager, Runtime};

use crate::backend::AppBackend;
use crate::extensions_vm::{ExtensionsVmRuntime, LiveExtensionSnapshot, VmNotebook};
use crate::rpc::SHELL_EVENT;
use crate::tray::reveal_main_window;

use super::app_message::emit_kept_action;
use super::bridge::{
    Dispatched, MethodFailure, UiCall, UiThen, backend_is_locked, command_id, dispatch_backend_rpc,
    locked_failure, method_allowed_when_locked, screenshot_file, state_base, ui_timeout,
    window_params,
};
#[cfg(any(
    all(unix, not(any(target_os = "android", target_os = "ios"))),
    windows,
    test,
    feature = "e2e"
))]
use super::dispatch_chat::dispatch_chat_method;
#[cfg(any(
    all(unix, not(any(target_os = "android", target_os = "ios"))),
    windows,
    test,
    feature = "e2e"
))]
use super::dispatch_extensions::{dispatch_extension_method, push_overlay_to_backend};
use super::params::{
    extension_palette_entries, format_commands_response, is_ui_only_command,
    map_image_action_error, map_rpc_error, map_vault_os_action_error, parse_ipc_image_command,
    parse_ipc_vault_os_command, parse_navigate_params, parse_open_params, parse_theme_tokens,
    resolve_command_id, theme_catalog_json, variant_map_to_serde,
};
#[cfg(any(
    all(unix, not(any(target_os = "android", target_os = "ios"))),
    windows,
    test,
    feature = "e2e"
))]
use super::pool_reset::{POOL_RESET_COMMAND, execute_pool_reset};
use super::pump::RevertPlan;
#[cfg(any(
    all(unix, not(any(target_os = "android", target_os = "ios"))),
    windows,
    test,
    feature = "e2e"
))]
use super::pump::{CHAT_WAIT_DEFAULT_MS, CHAT_WAIT_MAX_MS};
use super::runtime::{ChangeRecord, IpcShared, effective_who};
use super::settings::{format_settings_response, parse_set_params};
use super::{
    DOCS_COMMAND, IPC_ACTION_EVENT, UI_CONTROL_METHODS, UI_DOCS_METHOD, UI_SETTLE_METHOD,
    UI_STATE_METHOD,
};

/// Answers a control request, or names the request for the window that answers it.
#[cfg(any(
    all(unix, not(any(target_os = "android", target_os = "ios"))),
    windows,
    test,
    feature = "e2e"
))]
pub(super) fn dispatch_control_method<R: Runtime>(
    app: &AppHandle<R>,
    shared: &IpcShared,
    method: &str,
    client: &str,
    params: &serde_json::Value,
) -> Dispatched {
    // Do not record an `ipc.call` event for `events` or the connection handshake `hello` so
    // long-polling (`events --since N --wait`) waits for genuine app/IPC activity instead of
    // waking immediately on its own poll or connection setup.
    if !matches!(method, "events" | "hello") {
        shared.record_event(
            "ipc.call",
            serde_json::json!({ "method": method, "client": client }),
        );
    }
    if !method_allowed_when_locked(method) && backend_is_locked(app) {
        return Dispatched::Ready(Err(locked_failure()));
    }
    if method == "events" {
        let since = params.get("since").and_then(serde_json::Value::as_u64);
        let wait_ms = params
            .get("wait")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(0)
            .min(30_000);
        return Dispatched::Events {
            since,
            wait: Duration::from_millis(wait_ms),
        };
    }
    if method == "revert" {
        return execute_revert(app, shared, params);
    }
    if method == "chatLive" {
        let since = params
            .get("since")
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(-1);
        let timeout_ms = params
            .get("timeout")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(0)
            .min(30_000);
        let path = params
            .get("path")
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        return Dispatched::ChatLive {
            since,
            timeout: Duration::from_millis(timeout_ms),
            path,
        };
    }
    if method == "chatWait" {
        let Some(path) = params
            .get("path")
            .or_else(|| params.get("threadId"))
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            return Dispatched::Ready(Err(MethodFailure::new(
                control_error::BAD_PARAMS,
                "path is required",
            )));
        };
        let timeout_ms = params
            .get("ms")
            .or_else(|| params.get("timeout"))
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(CHAT_WAIT_DEFAULT_MS)
            .min(CHAT_WAIT_MAX_MS);
        return Dispatched::ChatWait {
            path: path.to_owned(),
            timeout: Duration::from_millis(timeout_ms),
        };
    }
    if method == "state" {
        return Dispatched::Window(UiCall {
            method: UI_STATE_METHOD,
            params: serde_json::json!({}),
            timeout: Duration::from_millis(1500),
            then: UiThen::State(state_base(app, shared)),
        });
    }
    if method == "screenshot" {
        let now = jiff::tz::TimeZone::system().to_datetime(jiff::Timestamp::now());
        let stamp = format!(
            "{:04}{:02}{:02}-{:02}{:02}{:02}-{:03}",
            now.year(),
            now.month(),
            now.day(),
            now.hour(),
            now.minute(),
            now.second(),
            now.millisecond()
        );
        return match screenshot_file(params, &brulion_ipc::instance::runtime_folder(), &stamp) {
            Ok(path) => Dispatched::Window(UiCall {
                method: UI_SETTLE_METHOD,
                params: serde_json::json!({ "quietMs": 100, "maxMs": 2000 }),
                timeout: Duration::from_secs(4),
                then: UiThen::Screenshot(path),
            }),
            Err(failure) => Dispatched::Ready(Err(failure)),
        };
    }
    if method == "command" && resolve_command_id(command_id(params)) == DOCS_COMMAND {
        // Another notebook: the window opens it, which saves what is typed there and in the notes'
        // windows first ([`crate::notebook_windows`]).
        return Dispatched::Window(UiCall {
            method: UI_DOCS_METHOD,
            params: serde_json::json!({}),
            timeout: ui_timeout(UI_DOCS_METHOD, params),
            then: UiThen::Docs {
                id: command_id(params).to_owned(),
            },
        });
    }
    if let Some(name) = UI_CONTROL_METHODS.iter().copied().find(|m| *m == method) {
        return match window_params(app, name, params) {
            Ok(prepared) => Dispatched::Window(UiCall {
                method: name,
                timeout: ui_timeout(name, &prepared),
                params: prepared,
                then: if name == "setProperty" {
                    UiThen::SetProperty {
                        client: client.to_owned(),
                    }
                } else {
                    UiThen::Answer
                },
            }),
            Err(failure) => Dispatched::Ready(Err(failure)),
        };
    }
    Dispatched::Ready(dispatch_sync_method(app, shared, method, client, params))
}

/// Executes `revert` (`who?`), undoing matching live changes in newest-first order and queueing
/// any `setProperty` undo steps for verified window execution in `ControlPump`.
#[cfg(any(
    all(unix, not(any(target_os = "android", target_os = "ios"))),
    windows,
    test,
    feature = "e2e"
))]
fn execute_revert<R: Runtime>(
    app: &AppHandle<R>,
    shared: &IpcShared,
    params: &serde_json::Value,
) -> Dispatched {
    let target_who = params
        .get("who")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());

    // Pop matching changes in newest-first order (leaving other clients' changes untouched).
    let popped: Vec<ChangeRecord> = {
        let mut q = shared.changes.lock().unwrap_or_else(|e| e.into_inner());
        let mut removed = Vec::new();
        let mut kept = VecDeque::with_capacity(q.len());
        while let Some(rec) = q.pop_back() {
            let matches = match target_who {
                Some(w) => rec.who == w || rec.client == w,
                None => true,
            };
            if matches {
                removed.push(rec);
            } else {
                kept.push_front(rec);
            }
        }
        *q = kept;
        removed
    };

    let mut undone = 0usize;
    let mut reverted_ids: Vec<u64> = Vec::new();
    let mut warnings: Vec<String> = Vec::new();
    let mut ui_queue: VecDeque<ChangeRecord> = VecDeque::new();

    for rec in popped {
        match rec.method.as_str() {
            "set" => {
                match dispatch_backend_rpc(
                    app,
                    "settings.set",
                    serde_json::json!({ "patch": rec.before }),
                ) {
                    Ok(_) => {
                        undone += 1;
                        reverted_ids.push(rec.id);
                    }
                    Err((_, msg)) => {
                        warnings.push(format!(
                            "Failed reverting setting change #{}: {msg}",
                            rec.id
                        ));
                    }
                }
            }
            "theme" => {
                let restored_layer = if rec.before.is_object() {
                    parse_theme_tokens(&rec.before).ok()
                } else {
                    None
                };
                if let Some(state) = app.try_state::<Mutex<AppBackend>>() {
                    let events = {
                        let mut backend = state.lock().unwrap_or_else(|e| e.into_inner());
                        backend.set_live_theme_layer(restored_layer).1
                    };
                    for ev in events {
                        let _ = app.emit(SHELL_EVENT, ev);
                    }
                }
                *shared
                    .live_theme_tokens
                    .lock()
                    .unwrap_or_else(|e| e.into_inner()) = if rec.before.is_object() {
                    Some((rec.who.clone(), rec.before.clone()))
                } else {
                    None
                };
                undone += 1;
                reverted_ids.push(rec.id);
            }
            "load" => {
                let (notebook, dark) = app
                    .try_state::<Mutex<AppBackend>>()
                    .map(|state| {
                        let backend = state.lock().unwrap_or_else(|e| e.into_inner());
                        (
                            VmNotebook::of_backend(&backend),
                            backend.settings_snapshot().dark,
                        )
                    })
                    .unwrap_or((None, true));
                match (app.try_state::<ExtensionsVmRuntime>(), notebook) {
                    (Some(vm), Some(notebook)) => {
                        if let Ok(prev_spec) =
                            serde_json::from_value::<LiveExtensionSnapshot>(rec.before.clone())
                        {
                            match vm.load_live_blocking(&notebook, dark, prev_spec) {
                                Ok(outcome) if outcome.result.ok => {
                                    push_overlay_to_backend(app, outcome.overlay);
                                    undone += 1;
                                    reverted_ids.push(rec.id);
                                }
                                Ok(outcome) => {
                                    warnings.push(format!(
                                        "Failed restoring previous live extension #{}: {}",
                                        rec.id,
                                        outcome.result.error.unwrap_or_default()
                                    ));
                                }
                                Err(msg) => {
                                    warnings.push(format!(
                                        "Failed restoring live extension #{}: {msg}",
                                        rec.id
                                    ));
                                }
                            }
                        } else if let Some(ext_id) =
                            rec.after.get("id").and_then(serde_json::Value::as_str)
                        {
                            match vm.unload_live_blocking(&notebook, dark, ext_id) {
                                Ok((_, overlay)) => {
                                    push_overlay_to_backend(app, overlay);
                                    undone += 1;
                                    reverted_ids.push(rec.id);
                                }
                                Err(msg) => {
                                    warnings.push(format!(
                                        "Failed unloading live extension `{ext_id}`: {msg}"
                                    ));
                                }
                            }
                        }
                    }
                    _ => {
                        warnings.push(format!(
                            "Skipped reverting live extension #{}: VM or vault unavailable",
                            rec.id
                        ));
                    }
                }
            }
            "setProperty" => {
                ui_queue.push_back(rec);
            }
            other => {
                warnings.push(format!("Change #{} ({other}) cannot be reverted", rec.id));
            }
        }
    }

    if !ui_queue.is_empty() {
        return Dispatched::RevertUi(RevertPlan {
            undone,
            reverted_ids,
            warnings,
            ui_queue,
        });
    }

    if undone > 0 {
        shared.record_event(
            "live",
            serde_json::json!({ "action": "revert", "undone": undone }),
        );
    }
    let remaining = shared
        .changes
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .cloned()
        .collect::<Vec<_>>();
    let mut out = serde_json::json!({
        "ok": true,
        "undone": undone,
        "revertedIds": reverted_ids,
        "changes": remaining,
    });
    if let Some(&first_id) = reverted_ids.first() {
        out["revertedId"] = serde_json::Value::from(first_id);
    }
    if !warnings.is_empty() {
        out["warnings"] = serde_json::json!(warnings);
    }
    Dispatched::Ready(Ok(out))
}

/// The control methods the shell answers itself, at once.
#[cfg(any(
    all(unix, not(any(target_os = "android", target_os = "ios"))),
    windows,
    test,
    feature = "e2e"
))]
fn dispatch_sync_method<R: Runtime>(
    app: &AppHandle<R>,
    shared: &IpcShared,
    method: &str,
    client: &str,
    params: &serde_json::Value,
) -> Result<serde_json::Value, MethodFailure> {
    if !method_allowed_when_locked(method) && backend_is_locked(app) {
        return Err(locked_failure());
    }
    match method {
        "hello" => Ok(serde_json::json!({
            "app": "Brulion",
            "version": env!("CARGO_PKG_VERSION"),
            "protocol": CONTROL_PROTOCOL_VERSION,
            "platform": std::env::consts::OS,
            "shell": "tauri-v2",
            "client": client,
        })),

        "navigate" => {
            let mut parsed = parse_navigate_params(params).map_err(MethodFailure::from)?;
            // If navigating directly to a `page` with a title/ref, resolve it against the vault.
            if parsed.destination == "page"
                && let Some(raw_page) = parsed.page_id.clone()
                && let Some(state) = app.try_state::<Mutex<AppBackend>>()
            {
                let mut backend = state.lock().unwrap_or_else(|e| e.into_inner());
                if let Ok(resolved) = backend.resolve_open_ref(
                    &raw_page,
                    parsed.line,
                    parsed.block_id.as_deref(),
                    parsed.heading.as_deref(),
                ) {
                    parsed.page_id = Some(resolved.path);
                    if parsed.date.is_none() {
                        parsed.date = resolved.date;
                    }
                    if parsed.block_id.is_none() {
                        parsed.block_id = resolved.block_id;
                    }
                    if parsed.line.is_none() {
                        parsed.line = resolved.line;
                    }
                    if parsed.heading.is_none() {
                        parsed.heading = resolved.heading;
                    }
                }
            }
            let route_json = parsed.to_route_json();
            let target_json = parsed.to_target_json();
            if !parsed.side {
                let mut ui = shared.ui_state.lock().unwrap_or_else(|e| e.into_inner());
                ui.destination = parsed.destination.to_owned();
                ui.page_id = parsed.page_id.clone().unwrap_or_default();
                if parsed.destination != "page" {
                    ui.page_title.clear();
                }
            }
            reveal_main_window(app);
            emit_kept_action(
                app,
                shared,
                serde_json::json!({
                    "action": "navigate",
                    "destination": parsed.destination,
                    "side": parsed.side,
                    "target": target_json,
                    "params": params,
                }),
            );
            shared.record_event("route", route_json.clone());
            Ok(serde_json::json!({
                "ok": true,
                "destination": parsed.destination,
                "route": route_json,
                "side": parsed.side,
                "sidePanelRoute": if parsed.side { route_json } else { serde_json::Value::Null },
            }))
        }

        "open" => {
            let parsed = parse_open_params(params);
            let resolved = {
                let state = app.state::<Mutex<AppBackend>>();
                let mut backend = state.lock().unwrap_or_else(|e| e.into_inner());
                backend
                    .resolve_open_ref(
                        &parsed.raw_ref,
                        parsed.line,
                        parsed.block_id.as_deref(),
                        parsed.heading.as_deref(),
                    )
                    .map_err(map_rpc_error)
                    .map_err(MethodFailure::from)?
            };

            let mut route_obj = serde_json::Map::new();
            route_obj.insert(
                "view".to_owned(),
                serde_json::Value::String(resolved.view.clone()),
            );
            route_obj.insert(
                "path".to_owned(),
                serde_json::Value::String(resolved.path.clone()),
            );
            if let Some(date) = &resolved.date {
                route_obj.insert("date".to_owned(), serde_json::Value::String(date.clone()));
            }
            if let Some(line) = resolved.line {
                route_obj.insert("line".to_owned(), serde_json::Value::from(line));
            }
            if let Some(block_id) = &resolved.block_id {
                route_obj.insert(
                    "blockId".to_owned(),
                    serde_json::Value::String(block_id.clone()),
                );
            }
            if let Some(heading) = &resolved.heading {
                route_obj.insert(
                    "heading".to_owned(),
                    serde_json::Value::String(heading.clone()),
                );
            }
            let route_json = serde_json::Value::Object(route_obj);

            if !parsed.side {
                let mut ui = shared.ui_state.lock().unwrap_or_else(|e| e.into_inner());
                ui.destination = resolved.view.clone();
                if resolved.view == "page" {
                    ui.page_id = resolved.path.clone();
                    ui.page_title = resolved.title.clone();
                } else {
                    ui.page_id.clear();
                    ui.page_title.clear();
                }
            }

            reveal_main_window(app);
            if resolved.view == "journal" {
                let mut target = serde_json::json!({ "destination": "journal" });
                if let Some(date) = &resolved.date {
                    target["date"] = serde_json::Value::String(date.clone());
                }
                emit_kept_action(
                    app,
                    shared,
                    serde_json::json!({
                        "action": "navigate",
                        "destination": "journal",
                        "side": parsed.side,
                        "target": target,
                        "params": params,
                    }),
                );
            } else {
                let mut target = serde_json::json!({
                    "destination": resolved.view,
                    "pageId": resolved.path,
                });
                if let Some(block_id) = &resolved.block_id {
                    target["blockId"] = serde_json::Value::String(block_id.clone());
                }
                if let Some(line) = resolved.line {
                    target["line"] = serde_json::Value::from(line);
                }
                if let Some(heading) = &resolved.heading {
                    target["heading"] = serde_json::Value::String(heading.clone());
                }
                emit_kept_action(
                    app,
                    shared,
                    serde_json::json!({
                        "action": "open",
                        "id": resolved.path,
                        "path": resolved.path,
                        "side": parsed.side,
                        "target": target,
                        "params": params,
                    }),
                );
            }
            shared.record_event("route", route_json.clone());

            Ok(serde_json::json!({
                "ok": true,
                "path": resolved.path,
                "route": route_json,
                "currentRoute": route_json,
            }))
        }

        "commands" => {
            let raw = dispatch_backend_rpc(app, "commands.list", serde_json::json!({}))
                .map_err(MethodFailure::from)?;
            let extensions = dispatch_backend_rpc(app, "extensions.list", serde_json::json!({}))
                .map_err(MethodFailure::from)?;
            let mut out = format_commands_response(&raw);
            if let Some(entries) = out["commands"].as_array_mut() {
                entries.extend(extension_palette_entries(&extensions));
            }
            Ok(out)
        }

        "command" => {
            let raw_id = command_id(params);
            if raw_id.is_empty() {
                return Err(MethodFailure::new(
                    control_error::BAD_PARAMS,
                    "command requires id",
                ));
            }
            let raw_arg = params
                .get("arg")
                .or_else(|| params.get("argument"))
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty());

            // A test harness hands the running app to its next suite (refused unless the app was
            // started for it; and, as everything that is no `hello`, `state` or `quit`, while
            // it is locked).
            if raw_id == POOL_RESET_COMMAND {
                return execute_pool_reset(app, shared, raw_arg);
            }

            // A command or a view of an extension: the window runs it as its palette does, with
            // the questions it asks (and refuses it in Restricted Mode).
            if raw_id.starts_with("ext.") || raw_id.starts_with("extview.") {
                let list = dispatch_backend_rpc(app, "extensions.list", serde_json::json!({}))
                    .map_err(MethodFailure::from)?;
                let Some(entry) = extension_palette_entries(&list)
                    .into_iter()
                    .find(|e| e["id"] == raw_id)
                else {
                    return Err(MethodFailure::new(
                        control_error::NOT_FOUND,
                        format!("No extension offers `{raw_id}` now (see `app commands`)"),
                    ));
                };
                let _ = app.emit(
                    IPC_ACTION_EVENT,
                    serde_json::json!({
                        "action": "extension",
                        "id": raw_id,
                        "params": {
                            "extensionId": entry["extensionId"],
                            "commandId": entry["commandId"],
                            "viewId": entry["viewId"],
                        },
                    }),
                );
                return Ok(serde_json::json!({
                    "ok": true,
                    "id": raw_id,
                    "commandId": raw_id,
                    "uiOnly": true,
                    "route": serde_json::Value::Null,
                    "message": serde_json::Value::Null,
                    "navigate": serde_json::Value::Null,
                }));
            }

            // PR #913 vault-jailed desktop image actions (`vault-copy-image` / `vault-reveal-image`).
            if let Some((img_cmd, rel_path_opt)) = parse_ipc_image_command(raw_id, raw_arg) {
                let Some(rel_path) = rel_path_opt else {
                    return Err(MethodFailure::new(
                        control_error::BAD_PARAMS,
                        format!("{img_cmd} requires a vault-relative image path in `arg`"),
                    )
                    .with_details(serde_json::json!({ "param": "arg" })));
                };
                match img_cmd {
                    "vault-copy-image" => {
                        let copied =
                            tauri::async_runtime::block_on(crate::image_actions::vault_copy_image(
                                app.clone(),
                                rel_path.to_owned(),
                                None,
                            ))
                            .map_err(map_image_action_error)?;
                        if !copied.ok {
                            return Err(MethodFailure::new(
                                control_error::FAILED,
                                copied.error.unwrap_or_else(|| {
                                    format!("Image copy returned status `{}`", copied.status)
                                }),
                            )
                            .with_details(serde_json::json!({
                                "status": copied.status,
                                "path": copied.path,
                                "needsFallbackPng": copied.needs_fallback_png,
                            })));
                        }
                        return Ok(serde_json::json!({
                            "ok": true,
                            "id": raw_id,
                            "commandId": img_cmd,
                            "status": copied.status,
                            "path": copied.path,
                            "needsFallbackPng": copied.needs_fallback_png,
                            "route": serde_json::Value::Null,
                            "message": serde_json::Value::Null,
                            "navigate": serde_json::Value::Null,
                        }));
                    }
                    "vault-reveal-image" => {
                        let revealed = tauri::async_runtime::block_on(
                            crate::image_actions::vault_reveal_image(
                                app.clone(),
                                rel_path.to_owned(),
                            ),
                        )
                        .map_err(map_image_action_error)?;
                        if !revealed {
                            return Err(MethodFailure::new(
                                control_error::FAILED,
                                "Revealing images in the file manager is not supported on this platform",
                            ));
                        }
                        return Ok(serde_json::json!({
                            "ok": true,
                            "id": raw_id,
                            "commandId": img_cmd,
                            "revealed": true,
                            "path": rel_path,
                            "route": serde_json::Value::Null,
                            "message": serde_json::Value::Null,
                            "navigate": serde_json::Value::Null,
                        }));
                    }
                    _ => {}
                }
            }

            if let Some((os_cmd, rel_path_opt)) = parse_ipc_vault_os_command(raw_id, raw_arg) {
                let Some(rel_path) = rel_path_opt else {
                    return Err(MethodFailure::new(
                        control_error::BAD_PARAMS,
                        format!("{os_cmd} requires a vault-relative path in `arg`"),
                    )
                    .with_details(serde_json::json!({ "param": "arg" })));
                };
                match os_cmd {
                    "vault-reveal-path" => {
                        let revealed = tauri::async_runtime::block_on(
                            crate::vault_os_actions::vault_reveal_path(
                                app.clone(),
                                rel_path.to_owned(),
                            ),
                        )
                        .map_err(map_vault_os_action_error)?;
                        return Ok(serde_json::json!({
                            "ok": true,
                            "id": raw_id,
                            "commandId": os_cmd,
                            "revealed": revealed,
                            "path": rel_path,
                            "route": serde_json::Value::Null,
                            "message": serde_json::Value::Null,
                            "navigate": serde_json::Value::Null,
                        }));
                    }
                    "vault-open-external-file" => {
                        let opened = tauri::async_runtime::block_on(
                            crate::vault_os_actions::vault_open_external_file(
                                app.clone(),
                                rel_path.to_owned(),
                            ),
                        )
                        .map_err(map_vault_os_action_error)?;
                        return Ok(serde_json::json!({
                            "ok": true,
                            "id": raw_id,
                            "commandId": os_cmd,
                            "opened": opened,
                            "path": rel_path,
                            "route": serde_json::Value::Null,
                            "message": serde_json::Value::Null,
                            "navigate": serde_json::Value::Null,
                        }));
                    }
                    _ => {}
                }
            }

            let canonical_id = resolve_command_id(raw_id);
            let action_params = match raw_arg {
                Some(arg) => serde_json::json!({ "arg": arg }),
                None => serde_json::json!({}),
            };

            // UI-only CommandPalette actions (shared via `web/src/shell/ipcUiCommands.json`) and
            // `sync-now` (which triggers native WebDAV/Syncthing sync in the store) are executed
            // by the WebView via `IPC_ACTION_EVENT` -> `useNativeAppEvents.ts`.
            if is_ui_only_command(canonical_id) || canonical_id == "sync-now" {
                let _ = app.emit(
                    IPC_ACTION_EVENT,
                    serde_json::json!({
                        "action": "command",
                        "id": canonical_id,
                        "params": action_params,
                    }),
                );
                return Ok(serde_json::json!({
                    "ok": true,
                    "id": raw_id,
                    "commandId": canonical_id,
                    "uiOnly": is_ui_only_command(canonical_id),
                    "route": serde_json::Value::Null,
                    "message": serde_json::Value::Null,
                    "navigate": serde_json::Value::Null,
                }));
            }

            let mut rpc_params = serde_json::json!({ "commandId": canonical_id });
            if let Some(arg) = raw_arg {
                rpc_params["argument"] = serde_json::Value::String(arg.to_owned());
            }
            let res = dispatch_backend_rpc(app, "commands.run", rpc_params)
                .map_err(MethodFailure::from)?;
            // Forward backend-registered commands whose UI modal/toggle lives in the WebView.
            if matches!(canonical_id, "toggle-focus" | "switch-vault" | "move-page")
                || (canonical_id == "new-folder" && raw_arg.is_none())
            {
                let _ = app.emit(
                    IPC_ACTION_EVENT,
                    serde_json::json!({
                        "action": "command",
                        "id": canonical_id,
                        "params": action_params,
                    }),
                );
            }
            let mut route_out = serde_json::Value::Null;
            if let Some(nav) = res.get("navigate")
                && let Some(dest) = nav.get("destination").and_then(serde_json::Value::as_str)
            {
                let page_id = nav
                    .get("pageId")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("");
                {
                    let mut ui = shared.ui_state.lock().unwrap_or_else(|e| e.into_inner());
                    ui.destination = dest.to_owned();
                    ui.page_id = page_id.to_owned();
                    if dest != "page" {
                        ui.page_title.clear();
                    }
                }
                let mut r = serde_json::json!({ "view": dest });
                if !page_id.is_empty() {
                    r["path"] = serde_json::Value::String(page_id.to_owned());
                }
                route_out = r;
            }
            Ok(serde_json::json!({
                "ok": res.get("ok").and_then(serde_json::Value::as_bool).unwrap_or(true),
                "id": raw_id,
                "commandId": canonical_id,
                "route": route_out,
                "message": res.get("message").cloned().unwrap_or(serde_json::Value::Null),
                "navigate": res.get("navigate").cloned().unwrap_or(serde_json::Value::Null),
            }))
        }

        "capture" => {
            let text = params
                .get("text")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("")
                .trim();
            if text.is_empty() {
                #[cfg(desktop)]
                let _ = crate::platform_desktop::open_quick_capture_window(app, None);
                return Ok(serde_json::json!({ "ok": true, "opened": true }));
            }
            let (captured, events) = {
                let state = app.state::<Mutex<AppBackend>>();
                let mut backend = state.lock().unwrap_or_else(|e| e.into_inner());
                backend.quick_capture(text)
            };
            for ev in events {
                let _ = app.emit(SHELL_EVENT, ev);
            }
            let captured = captured
                .map_err(map_rpc_error)
                .map_err(MethodFailure::from)?;
            let val = serde_json::to_value(&captured)
                .map_err(|e| MethodFailure::new(control_error::FAILED, e.to_string()))?;
            shared.record_event("notes", serde_json::json!({ "paths": [captured.path] }));
            Ok(val)
        }

        "quit" => {
            #[cfg(desktop)]
            crate::tray::request_quit(app);
            Ok(serde_json::json!({ "ok": true, "quitting": true }))
        }

        "settings" => {
            let snapshot = dispatch_backend_rpc(app, "settings.get", serde_json::json!({}))
                .map_err(MethodFailure::from)?;
            Ok(format_settings_response(&snapshot))
        }

        "set" => {
            let (canonical_key, patch_obj) =
                parse_set_params(params).map_err(MethodFailure::from)?;
            let before_snapshot = dispatch_backend_rpc(app, "settings.get", serde_json::json!({}))
                .unwrap_or_else(|_| serde_json::json!({}));
            let prev_value = before_snapshot
                .get(canonical_key)
                .cloned()
                .unwrap_or(serde_json::Value::Null);
            let after_snapshot = dispatch_backend_rpc(
                app,
                "settings.set",
                serde_json::json!({ "patch": patch_obj }),
            )
            .map_err(MethodFailure::from)?;
            let new_value = after_snapshot
                .get(canonical_key)
                .cloned()
                .unwrap_or(serde_json::Value::Null);
            shared.record_change(
                "set",
                client,
                Some(canonical_key.to_owned()),
                serde_json::json!({ canonical_key: prev_value }),
                serde_json::json!({ canonical_key: new_value }),
            );
            shared.record_event(
                "live",
                serde_json::json!({ "action": "set", "key": canonical_key, "client": client }),
            );
            Ok(serde_json::json!({
                "ok": true,
                "key": canonical_key,
                "value": new_value,
            }))
        }

        "theme" => {
            let clear = params
                .get("clear")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false);
            let want_catalog = params
                .get("catalog")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false);
            let tokens_param = params.get("tokens");
            if clear && tokens_param.is_some() {
                return Err(MethodFailure::new(
                    control_error::BAD_PARAMS,
                    "theme takes tokens or clear, not both",
                ));
            }

            let prev_tokens = shared
                .live_theme_tokens
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .as_ref()
                .map(|(_, t)| t.clone())
                .unwrap_or(serde_json::Value::Null);

            if let Some(tokens_val) = tokens_param {
                let layer = parse_theme_tokens(tokens_val).map_err(MethodFailure::from)?;
                let events = {
                    let state = app.state::<Mutex<AppBackend>>();
                    let mut backend = state.lock().unwrap_or_else(|e| e.into_inner());
                    backend.set_live_theme_layer(Some(layer)).1
                };
                for ev in events {
                    let _ = app.emit(SHELL_EVENT, ev);
                }
                let who = effective_who(client);
                *shared
                    .live_theme_tokens
                    .lock()
                    .unwrap_or_else(|e| e.into_inner()) = Some((who, tokens_val.clone()));
                shared.record_change("theme", client, None, prev_tokens, tokens_val.clone());
                shared.record_event(
                    "live",
                    serde_json::json!({ "action": "theme", "client": client }),
                );
            } else if clear {
                let events = {
                    let state = app.state::<Mutex<AppBackend>>();
                    let mut backend = state.lock().unwrap_or_else(|e| e.into_inner());
                    backend.set_live_theme_layer(None).1
                };
                for ev in events {
                    let _ = app.emit(SHELL_EVENT, ev);
                }
                *shared
                    .live_theme_tokens
                    .lock()
                    .unwrap_or_else(|e| e.into_inner()) = None;
                shared.record_change("theme", client, None, prev_tokens, serde_json::Value::Null);
                shared.record_event(
                    "live",
                    serde_json::json!({ "action": "theme_clear", "client": client }),
                );
            }

            let (light_map, dark_map, dark_flag, accent_val) = {
                let state = app.state::<Mutex<AppBackend>>();
                let backend = state.lock().unwrap_or_else(|e| e.into_inner());
                let snap = backend.settings_snapshot();
                let (l, d) = match backend.active_theme_layer() {
                    Some(layer) => (
                        variant_map_to_serde(&layer.for_mode(false)),
                        variant_map_to_serde(&layer.for_mode(true)),
                    ),
                    None => (serde_json::json!({}), serde_json::json!({})),
                };
                (
                    l,
                    d,
                    snap.dark,
                    serde_json::to_value(snap.accent)
                        .unwrap_or_else(|_| serde_json::json!("coral")),
                )
            };
            let live_list = match shared
                .live_theme_tokens
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .as_ref()
            {
                Some((who, tokens)) => vec![serde_json::json!({ "who": who, "tokens": tokens })],
                None => Vec::new(),
            };
            let mut out = serde_json::json!({
                "extensions": [],
                "live": live_list,
                "light": light_map,
                "dark": dark_map,
                "theme": {
                    "dark": dark_flag,
                    "accent": accent_val,
                },
            });
            if want_catalog {
                out["catalog"] = theme_catalog_json();
            }
            Ok(out)
        }

        "extensions" | "contributions" | "load" | "unload" | "reload" | "console" | "eval"
        | "pluginApply" | "pluginExport" | "runtimeInspect" | "pluginDocsList"
        | "pluginDocsRead" | "pluginsProfileGet" | "pluginsToolsetSet" | "agentsPresetsList" => {
            dispatch_extension_method(app, shared, method, client, params)
        }

        "events" => {
            let since = params.get("since").and_then(serde_json::Value::as_u64);
            Ok(shared.events_since(since))
        }

        "changes" => Ok(shared.changes_snapshot()),

        "chats" | "chatRead" | "chatStart" | "chatSend" | "chatStop" | "chatAnswer"
        | "chatOption" | "chatResume" | "chatDelete" | "chatRename" | "chatPartners"
        | "chatLive" | "chatSchedules" | "chatScheduleAdd" | "chatScheduleSet"
        | "chatScheduleRemove" | "chatScheduleRun" | "chatNotify" | "chatHook"
        | "chatRequestSecret" => dispatch_chat_method(app, shared, method, client, params),

        other => Err(MethodFailure::new(
            control_error::UNKNOWN_METHOD,
            format!("Unknown IPC control method `{other}`"),
        )),
    }
}
