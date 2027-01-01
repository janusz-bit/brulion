//! Remote control dispatch handlers for Luau extensions (`extensions`, `contributions`, `load`,
//! `unload`, `reload`, `console`, `eval`).

use std::sync::Mutex;

use brulion_extensions::appapi::{contribution_slots, is_contribution_slot};
use brulion_ipc::protocol::control_error;
use tauri::{AppHandle, Emitter, Manager, Runtime};

use crate::backend::AppBackend;
use crate::extensions_vm::{
    EPHEMERAL_PLUGIN_APPROVAL_EVENT, ExtensionsVmRuntime, LiveExtensionSnapshot, VmNotebook,
    show_extension_writes,
};
use crate::rpc::SHELL_EVENT;

use super::bridge::{MethodFailure, dispatch_backend_rpc};
use super::params::add_what_the_vm_knows;
use super::runtime::{IpcRuntime, IpcShared, effective_who};

/// Records an approved ephemeral plugin activation in `IpcShared` so `app revert` and `app events`
/// observe it identically to a read-only `load`.
#[cfg(any(
    all(unix, not(any(target_os = "android", target_os = "ios"))),
    windows,
    test,
    feature = "e2e"
))]
pub(crate) fn record_approved_ephemeral_load<R: Runtime>(
    app: &AppHandle<R>,
    id: &str,
    title: &str,
    permissions: &[String],
    who: &str,
    previous: Option<&LiveExtensionSnapshot>,
) {
    let Some(ipc) = app.try_state::<IpcRuntime>() else {
        return;
    };
    let before_val = previous
        .and_then(|p| serde_json::to_value(p).ok())
        .unwrap_or(serde_json::Value::Null);
    let after_val = serde_json::json!({
        "id": id,
        "title": title,
        "permissions": permissions,
    });
    ipc.shared
        .record_change("load", who, Some(id.to_owned()), before_val, after_val);
    ipc.shared.record_event(
        "extensions",
        serde_json::json!({ "action": "load", "id": id }),
    );
    ipc.shared.record_event(
        "live",
        serde_json::json!({ "action": "load", "id": id, "client": who, "approved": true }),
    );
}

/// Pushes an updated host extension overlay into `AppBackend` and emits resulting `ShellEvent`s.
#[cfg(any(
    all(unix, not(any(target_os = "android", target_os = "ios"))),
    windows,
    test,
    feature = "e2e"
))]
pub(super) fn push_overlay_to_backend<R: Runtime>(
    app: &AppHandle<R>,
    overlay: brulion_app_shell::ExtensionAppOverlayDto,
) {
    let Some(state) = app.try_state::<Mutex<AppBackend>>() else {
        return;
    };
    let events = {
        let mut backend = state.lock().unwrap_or_else(|e| e.into_inner());
        backend.set_host_extension_overlay(Some(overlay))
    };
    for ev in events {
        let _ = app.emit(SHELL_EVENT, ev);
    }
}

/// Parses optional `permissions` parameter (`"write, ai"` or `["write", "ai"]`) for `app load`.
#[cfg(any(
    all(unix, not(any(target_os = "android", target_os = "ios"))),
    windows,
    test,
    feature = "e2e"
))]
fn parse_permissions_param(params: &serde_json::Value) -> Result<Vec<String>, MethodFailure> {
    let Some(raw) = params.get("permissions") else {
        return Ok(Vec::new());
    };
    if raw.is_null() {
        return Ok(Vec::new());
    }
    let mut tokens: Vec<String> = Vec::new();
    match raw {
        serde_json::Value::String(s) => {
            for part in s.split(|c: char| c == ',' || c == ';' || c.is_whitespace()) {
                let t = part.trim().to_ascii_lowercase();
                if !t.is_empty() {
                    tokens.push(t);
                }
            }
        }
        serde_json::Value::Array(arr) => {
            for item in arr {
                let Some(s) = item.as_str() else {
                    return Err(MethodFailure::new(
                        control_error::BAD_PARAMS,
                        "permissions array entries must be strings",
                    )
                    .with_details(serde_json::json!({ "param": "permissions" })));
                };
                let t = s.trim().to_ascii_lowercase();
                if !t.is_empty() {
                    tokens.push(t);
                }
            }
        }
        _ => {
            return Err(MethodFailure::new(
                control_error::BAD_PARAMS,
                "permissions must be a string or an array of strings",
            )
            .with_details(serde_json::json!({ "param": "permissions" })));
        }
    }
    let mut out = Vec::new();
    for tok in tokens {
        if !matches!(tok.as_str(), "write" | "ai" | "app") {
            return Err(MethodFailure::new(
                control_error::BAD_PARAMS,
                format!("Unknown extension permission `{tok}` (expected write, ai, or app)"),
            )
            .with_details(serde_json::json!({ "param": "permissions", "value": tok })));
        }
        if !out.iter().any(|existing| existing == &tok) {
            out.push(tok);
        }
    }
    out.sort();
    Ok(out)
}

#[cfg(any(
    all(unix, not(any(target_os = "android", target_os = "ios"))),
    windows,
    test,
    feature = "e2e"
))]
pub(super) fn dispatch_extension_method<R: Runtime>(
    app: &AppHandle<R>,
    shared: &IpcShared,
    method: &str,
    client: &str,
    params: &serde_json::Value,
) -> Result<serde_json::Value, MethodFailure> {
    match method {
        "extensions" => {
            let mut out = dispatch_backend_rpc(app, "extensions.list", serde_json::json!({}))
                .map_err(MethodFailure::from)?;
            let live = app
                .try_state::<ExtensionsVmRuntime>()
                .map(|vm| vm.list_live_blocking())
                .unwrap_or_default();
            if let Some(obj) = out.as_object_mut() {
                obj.insert(
                    "live".to_owned(),
                    serde_json::to_value(live).unwrap_or_else(|_| serde_json::json!([])),
                );
            }
            if app.try_state::<ExtensionsVmRuntime>().is_some() {
                let known = crate::extensions_vm::list_blocking(app, None)
                    .map_err(|e| MethodFailure::new(control_error::FAILED, e))?;
                add_what_the_vm_knows(&mut out, &known.extensions);
            }
            Ok(out)
        }

        "contributions" => {
            let slot = params
                .get("slot")
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty());
            if let Some(s) = slot
                && !is_contribution_slot(s)
            {
                return Err(MethodFailure::new(
                    control_error::BAD_PARAMS,
                    format!("Unknown contribution slot `{s}`"),
                )
                .with_details(serde_json::json!({
                    "param": "slot",
                    "slots": contribution_slots(),
                })));
            }
            let rpc_params = match slot {
                Some(s) => serde_json::json!({ "slot": s }),
                None => serde_json::json!({}),
            };
            let raw = dispatch_backend_rpc(app, "extensions.contributions", rpc_params)
                .map_err(MethodFailure::from)?;
            let mut items = raw
                .get("items")
                .and_then(serde_json::Value::as_array)
                .cloned()
                .unwrap_or_default();
            if let Some(vm) = app.try_state::<ExtensionsVmRuntime>() {
                for live_item in vm.live_contributions(slot) {
                    let already_present = items.iter().any(|existing| {
                        existing
                            .get("extension")
                            .and_then(serde_json::Value::as_str)
                            == Some(live_item.extension.as_str())
                            && existing.get("id").and_then(serde_json::Value::as_str)
                                == Some(live_item.id.as_str())
                    });
                    if !already_present && let Ok(val) = serde_json::to_value(&live_item) {
                        items.push(val);
                    }
                }
            }
            let items_val = serde_json::Value::Array(items);
            let revision = raw
                .get("revision")
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(0);
            Ok(serde_json::json!({
                "contributions": items_val.clone(),
                "items": items_val,
                "revision": revision,
            }))
        }

        "load" => {
            let id = params
                .get("id")
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    MethodFailure::new(control_error::BAD_PARAMS, "load requires non-empty `id`")
                        .with_details(serde_json::json!({ "param": "id" }))
                })?;
            if id == "*console*" {
                return Err(MethodFailure::new(
                    control_error::BAD_PARAMS,
                    "Extension id `*console*` is reserved",
                )
                .with_details(serde_json::json!({ "param": "id" })));
            }
            let source_opt = params
                .get("source")
                .or_else(|| params.get("code"))
                .and_then(serde_json::Value::as_str)
                .filter(|s| !s.trim().is_empty());
            let wasm_opt = params
                .get("wasmBase64")
                .and_then(serde_json::Value::as_str)
                .filter(|s| !s.trim().is_empty());
            let (source, wasm_base64) = match (source_opt, wasm_opt) {
                (Some(_), Some(_)) => {
                    return Err(MethodFailure::new(
                        control_error::BAD_PARAMS,
                        "load accepts either `source`/`code` or `wasmBase64`, not both",
                    ));
                }
                (None, None) => {
                    return Err(MethodFailure::new(
                        control_error::BAD_PARAMS,
                        "load requires non-empty `source` or `wasmBase64`",
                    )
                    .with_details(serde_json::json!({ "param": "source" })));
                }
                (Some(s), None) => (s.to_owned(), None),
                (None, Some(w)) => (String::new(), Some(w.to_owned())),
            };
            let title = params
                .get("title")
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .unwrap_or("")
                .to_owned();
            let permissions = parse_permissions_param(params)?;

            let Some(vm) = app.try_state::<ExtensionsVmRuntime>() else {
                return Err(MethodFailure::new(
                    control_error::NOT_READY,
                    "Extensions VM runtime is not ready",
                ));
            };
            vm.attach_app(app);
            let (notebook, dark) = {
                let state = app.state::<Mutex<AppBackend>>();
                let backend = state.lock().unwrap_or_else(|e| e.into_inner());
                (
                    VmNotebook::of_backend(&backend),
                    backend.settings_snapshot().dark,
                )
            };
            let Some(notebook) = notebook else {
                return Err(MethodFailure::new(
                    control_error::NOT_READY,
                    "Open a notebook before loading a live extension",
                ));
            };

            let spec = LiveExtensionSnapshot {
                id: id.to_owned(),
                title,
                source,
                permissions,
                who: effective_who(client),
                wasm_base64,
            };
            let outcome = vm
                .load_live_blocking(&notebook, dark, spec)
                .map_err(|e| MethodFailure::new(control_error::FAILED, e))?;
            push_overlay_to_backend(app, outcome.overlay);

            if let Some(pending) = outcome.pending_approval {
                let _ = app.emit(EPHEMERAL_PLUGIN_APPROVAL_EVENT, &pending);
                shared.record_event(
                    "extensions",
                    serde_json::json!({
                        "action": "ephemeral_pending",
                        "id": pending.id,
                        "sha256": pending.sha256,
                    }),
                );
            } else if outcome.result.ok {
                let before_val = outcome
                    .previous
                    .as_ref()
                    .and_then(|p| serde_json::to_value(p).ok())
                    .unwrap_or(serde_json::Value::Null);
                let after_val = serde_json::json!({
                    "id": outcome.result.id,
                    "title": outcome.result.title,
                    "permissions": outcome.result.permissions,
                });
                shared.record_change(
                    "load",
                    client,
                    Some(outcome.result.id.clone()),
                    before_val,
                    after_val,
                );
                shared.record_event(
                    "extensions",
                    serde_json::json!({ "action": "load", "id": outcome.result.id }),
                );
                shared.record_event(
                    "live",
                    serde_json::json!({ "action": "load", "id": outcome.result.id, "client": client }),
                );
            } else {
                shared.record_event(
                    "console",
                    serde_json::json!({
                        "kind": "error",
                        "source": outcome.result.id,
                        "error": outcome.result.error,
                    }),
                );
            }
            serde_json::to_value(&outcome.result)
                .map_err(|e| MethodFailure::new(control_error::FAILED, e.to_string()))
        }

        "pluginApply" => {
            let id = params
                .get("id")
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    MethodFailure::new(
                        control_error::BAD_PARAMS,
                        "pluginApply requires non-empty `id`",
                    )
                    .with_details(serde_json::json!({ "param": "id" }))
                })?;
            if id == "*console*" {
                return Err(MethodFailure::new(
                    control_error::BAD_PARAMS,
                    "Extension id `*console*` is reserved",
                )
                .with_details(serde_json::json!({ "param": "id" })));
            }
            let wasm_base64 = params
                .get("wasmBase64")
                .and_then(serde_json::Value::as_str)
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| {
                    MethodFailure::new(
                        control_error::BAD_PARAMS,
                        "pluginApply requires non-empty `wasmBase64`",
                    )
                    .with_details(serde_json::json!({ "param": "wasmBase64" }))
                })?;
            let title = params
                .get("title")
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .unwrap_or("")
                .to_owned();
            let permissions = parse_permissions_param(params)?;

            let Some(vm) = app.try_state::<ExtensionsVmRuntime>() else {
                return Err(MethodFailure::new(
                    control_error::NOT_READY,
                    "Extensions VM runtime is not ready",
                ));
            };
            vm.attach_app(app);
            let (notebook, dark) = {
                let state = app.state::<Mutex<AppBackend>>();
                let backend = state.lock().unwrap_or_else(|e| e.into_inner());
                (
                    VmNotebook::of_backend(&backend),
                    backend.settings_snapshot().dark,
                )
            };
            let Some(notebook) = notebook else {
                return Err(MethodFailure::new(
                    control_error::NOT_READY,
                    "Open a notebook before applying a live plugin",
                ));
            };

            let spec = LiveExtensionSnapshot {
                id: id.to_owned(),
                title,
                source: String::new(),
                permissions,
                who: effective_who(client),
                wasm_base64: Some(wasm_base64.to_owned()),
            };
            let outcome = vm
                .apply_plugin_blocking(&notebook, dark, spec)
                .map_err(|e| MethodFailure::new(control_error::FAILED, e))?;
            push_overlay_to_backend(app, outcome.overlay);

            if let Some(pending) = outcome.pending_approval {
                let _ = app.emit(EPHEMERAL_PLUGIN_APPROVAL_EVENT, &pending);
                shared.record_event(
                    "extensions",
                    serde_json::json!({
                        "action": "ephemeral_pending",
                        "id": pending.id,
                        "sha256": pending.sha256,
                    }),
                );
            } else if outcome.result.ok {
                let before_val = outcome
                    .previous
                    .as_ref()
                    .and_then(|p| serde_json::to_value(p).ok())
                    .unwrap_or(serde_json::Value::Null);
                let after_val = serde_json::json!({
                    "id": outcome.result.id,
                    "title": outcome.result.title,
                    "permissions": outcome.result.permissions,
                });
                shared.record_change(
                    "load",
                    client,
                    Some(outcome.result.id.clone()),
                    before_val,
                    after_val,
                );
                shared.record_event(
                    "extensions",
                    serde_json::json!({ "action": "apply", "id": outcome.result.id }),
                );
                shared.record_event(
                    "live",
                    serde_json::json!({ "action": "apply", "id": outcome.result.id, "client": client }),
                );
            } else {
                shared.record_event(
                    "console",
                    serde_json::json!({
                        "kind": "error",
                        "source": outcome.result.id,
                        "error": outcome.result.error,
                    }),
                );
            }
            serde_json::to_value(&outcome.result)
                .map_err(|e| MethodFailure::new(control_error::FAILED, e.to_string()))
        }

        "pluginExport" => {
            let id = params
                .get("id")
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    MethodFailure::new(
                        control_error::BAD_PARAMS,
                        "pluginExport requires non-empty `id`",
                    )
                    .with_details(serde_json::json!({ "param": "id" }))
                })?;
            let title = params
                .get("title")
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty());
            let out_path = params
                .get("out")
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty());
            let raw = match params.get("raw") {
                None | Some(serde_json::Value::Null) => false,
                Some(serde_json::Value::Bool(b)) => *b,
                Some(_) => {
                    return Err(MethodFailure::new(
                        control_error::BAD_PARAMS,
                        "pluginExport `raw` must be a boolean",
                    )
                    .with_details(serde_json::json!({ "param": "raw" })));
                }
            };
            let link = match params.get("link") {
                None | Some(serde_json::Value::Null) => false,
                Some(serde_json::Value::Bool(b)) => *b,
                Some(_) => {
                    return Err(MethodFailure::new(
                        control_error::BAD_PARAMS,
                        "pluginExport `link` must be a boolean",
                    )
                    .with_details(serde_json::json!({ "param": "link" })));
                }
            };
            if raw && link {
                return Err(MethodFailure::new(
                    control_error::BAD_PARAMS,
                    "pluginExport takes `raw` or `link`, not both",
                ));
            }
            let Some(vm) = app.try_state::<ExtensionsVmRuntime>() else {
                return Err(MethodFailure::new(
                    control_error::NOT_READY,
                    "Extensions VM runtime is not ready",
                ));
            };
            vm.attach_app(app);
            let notebook = {
                let state = app.state::<Mutex<AppBackend>>();
                let backend = state.lock().unwrap_or_else(|e| e.into_inner());
                VmNotebook::of_backend(&backend)
            };
            let Some(notebook) = notebook else {
                return Err(MethodFailure::new(
                    control_error::NOT_READY,
                    "Open a notebook before exporting an ephemeral plugin",
                ));
            };
            let (dto, mutated) = vm
                .export_ephemeral_blocking(&notebook, None, None, id, title, out_path, raw, link)
                .map_err(|err| {
                    if err.starts_with("No active ephemeral plugin") {
                        MethodFailure::new(control_error::NOT_FOUND, err)
                    } else if err.starts_with("Export path") || err.contains("not both") {
                        MethodFailure::new(control_error::BAD_PARAMS, err)
                    } else {
                        MethodFailure::new(control_error::FAILED, err)
                    }
                })?;
            show_extension_writes(app, &notebook.root, &mutated);
            shared.record_event(
                "extensions",
                serde_json::json!({
                    "action": "export",
                    "id": id,
                    "path": dto.path,
                    "requiresApproval": true,
                }),
            );
            serde_json::to_value(&dto)
                .map_err(|e| MethodFailure::new(control_error::FAILED, e.to_string()))
        }

        "unload" => {
            let id = params
                .get("id")
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    MethodFailure::new(control_error::BAD_PARAMS, "unload requires non-empty `id`")
                        .with_details(serde_json::json!({ "param": "id" }))
                })?;
            let Some(vm) = app.try_state::<ExtensionsVmRuntime>() else {
                return Err(MethodFailure::new(
                    control_error::NOT_READY,
                    "Extensions VM runtime is not ready",
                ));
            };
            vm.attach_app(app);
            let (notebook, dark) = {
                let state = app.state::<Mutex<AppBackend>>();
                let backend = state.lock().unwrap_or_else(|e| e.into_inner());
                (
                    VmNotebook::of_backend(&backend),
                    backend.settings_snapshot().dark,
                )
            };
            let Some(notebook) = notebook else {
                return Err(MethodFailure::new(
                    control_error::NOT_READY,
                    "Open a notebook before unloading a live extension",
                ));
            };
            let (res, overlay) = vm
                .unload_live_blocking(&notebook, dark, id)
                .map_err(|e| MethodFailure::new(control_error::FAILED, e))?;
            if !res.unloaded {
                return Err(MethodFailure::new(
                    control_error::NOT_FOUND,
                    format!("No live extension `{id}`"),
                )
                .with_details(serde_json::json!({ "live": res.live })));
            }
            push_overlay_to_backend(app, overlay);
            shared.record_event(
                "extensions",
                serde_json::json!({ "action": "unload", "id": res.id }),
            );
            Ok(serde_json::json!({
                "ok": true,
                "id": res.id,
                "unloaded": true,
                "live": res.live,
            }))
        }

        "reload" => {
            let Some(vm) = app.try_state::<ExtensionsVmRuntime>() else {
                return Err(MethodFailure::new(
                    control_error::NOT_READY,
                    "Extensions VM runtime is not ready",
                ));
            };
            vm.attach_app(app);
            let (notebook, dark) = {
                let state = app.state::<Mutex<AppBackend>>();
                let backend = state.lock().unwrap_or_else(|e| e.into_inner());
                (
                    VmNotebook::of_backend(&backend),
                    backend.settings_snapshot().dark,
                )
            };
            let Some(notebook) = notebook else {
                return Err(MethodFailure::new(
                    control_error::NOT_READY,
                    "Open a notebook before reloading extensions",
                ));
            };
            let (res, overlay) = vm
                .reload_blocking(&notebook, dark)
                .map_err(|e| MethodFailure::new(control_error::FAILED, e))?;
            push_overlay_to_backend(app, overlay);
            shared.record_event(
                "extensions",
                serde_json::json!({ "action": "reload", "reloaded": res.reloaded }),
            );
            Ok(serde_json::json!({
                "ok": true,
                "reloaded": res.reloaded,
                "live": res.live,
            }))
        }

        "console" => {
            let since = params.get("since").and_then(serde_json::Value::as_u64);
            let limit = params
                .get("limit")
                .and_then(serde_json::Value::as_u64)
                .map(|v| usize::try_from(v).unwrap_or(1000))
                .unwrap_or(200)
                .clamp(1, 1000);
            let history = match app.try_state::<ExtensionsVmRuntime>() {
                Some(vm) => vm.console_lines(since, limit),
                None => crate::extensions_vm::ExtConsoleHistoryDto {
                    lines: Vec::new(),
                    next: 0,
                    first: 0,
                    last: 0,
                },
            };
            serde_json::to_value(history)
                .map_err(|e| MethodFailure::new(control_error::FAILED, e.to_string()))
        }

        "eval" => {
            let code = params
                .get("code")
                .and_then(serde_json::Value::as_str)
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| {
                    MethodFailure::new(control_error::BAD_PARAMS, "eval requires non-empty `code`")
                        .with_details(serde_json::json!({ "param": "code" }))
                })?;
            let extension = params
                .get("extension")
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty());
            let allow_write = match params.get("allowWrite") {
                None | Some(serde_json::Value::Null) => false,
                Some(serde_json::Value::Bool(b)) => *b,
                Some(_) => {
                    return Err(MethodFailure::new(
                        control_error::BAD_PARAMS,
                        "eval `allowWrite` must be a boolean",
                    )
                    .with_details(serde_json::json!({ "param": "allowWrite" })));
                }
            };
            let Some(vm) = app.try_state::<ExtensionsVmRuntime>() else {
                return Err(MethodFailure::new(
                    control_error::NOT_READY,
                    "Extensions VM runtime is not ready",
                ));
            };
            vm.attach_app(app);
            let notebook = {
                let state = app.state::<Mutex<AppBackend>>();
                let backend = state.lock().unwrap_or_else(|e| e.into_inner());
                VmNotebook::of_backend(&backend)
            };
            let configured_blood = crate::platform_desktop::configured_blood_toolchain_path(app);
            let result = vm.eval_console_blocking(
                notebook.as_ref(),
                code,
                extension,
                allow_write,
                configured_blood.as_deref(),
            );
            if let Some(ref nb) = notebook
                && !result.mutated_paths.is_empty()
            {
                show_extension_writes(app, &nb.root, &result.mutated_paths);
            }
            if !result.ok {
                shared.record_event(
                    "console",
                    serde_json::json!({
                        "kind": "error",
                        "source": "console",
                        "status": result.status,
                        "error": result.error,
                    }),
                );
            }
            serde_json::to_value(&result)
                .map_err(|e| MethodFailure::new(control_error::FAILED, e.to_string()))
        }

        "runtimeInspect" => {
            let notebook = app
                .try_state::<Mutex<AppBackend>>()
                .and_then(|s| VmNotebook::of_backend(&s.lock().unwrap_or_else(|e| e.into_inner())));
            let mut out = dispatch_backend_rpc(app, "runtime.inspect", serde_json::json!({}))
                .map_err(MethodFailure::from)?;
            if let (Some(vm), Some(notebook)) = (app.try_state::<ExtensionsVmRuntime>(), notebook)
                && let Ok(live) = vm.inspect_runtime_blocking(&notebook)
                && let Some(obj) = out.as_object_mut()
            {
                let mut by_id: std::collections::BTreeMap<String, serde_json::Value> =
                    std::collections::BTreeMap::new();
                if let Some(arr) = obj.get("plugins").and_then(serde_json::Value::as_array) {
                    for p in arr {
                        if let Some(id) = p.get("id").and_then(serde_json::Value::as_str) {
                            by_id.insert(id.to_owned(), p.clone());
                        }
                    }
                }
                for p in live.plugins {
                    if let Ok(val) = serde_json::to_value(&p) {
                        by_id.insert(p.id, val);
                    }
                }
                obj.insert("runtime".to_owned(), serde_json::json!(live.runtime));
                obj.insert(
                    "abiSupported".to_owned(),
                    serde_json::json!(live.abi_supported),
                );
                obj.insert(
                    "plugins".to_owned(),
                    serde_json::Value::Array(by_id.into_values().collect()),
                );
                if !live.seams.is_empty()
                    && let Ok(seams_val) = serde_json::to_value(&live.seams)
                {
                    let mut merged_seams = obj
                        .get("seams")
                        .and_then(serde_json::Value::as_array)
                        .cloned()
                        .unwrap_or_default();
                    if let Some(arr) = seams_val.as_array() {
                        for item in arr {
                            let exists = merged_seams.iter().any(|e| {
                                e.get("pluginId") == item.get("pluginId")
                                    && e.get("seam") == item.get("seam")
                                    && e.get("key") == item.get("key")
                            });
                            if !exists {
                                merged_seams.push(item.clone());
                            }
                        }
                    }
                    obj.insert("seams".to_owned(), serde_json::Value::Array(merged_seams));
                }
                if !live.middleware_chains.is_empty()
                    && let Ok(mw_val) = serde_json::to_value(&live.middleware_chains)
                {
                    let mut merged_mw = obj
                        .get("middlewareChains")
                        .and_then(serde_json::Value::as_array)
                        .cloned()
                        .unwrap_or_default();
                    if let Some(arr) = mw_val.as_array() {
                        for item in arr {
                            let exists = merged_mw.iter().any(|e| {
                                e.get("pluginId") == item.get("pluginId")
                                    && e.get("stage") == item.get("stage")
                            });
                            if !exists {
                                merged_mw.push(item.clone());
                            }
                        }
                    }
                    obj.insert(
                        "middlewareChains".to_owned(),
                        serde_json::Value::Array(merged_mw),
                    );
                }
            }
            Ok(out)
        }

        "pluginsProfileGet" => dispatch_backend_rpc(app, "plugins.profile.get", params.clone())
            .map_err(MethodFailure::from),

        "pluginsToolsetSet" => {
            let scope = params
                .get("scope")
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    MethodFailure::new(
                        control_error::BAD_PARAMS,
                        "pluginsToolsetSet requires non-empty `scope`",
                    )
                    .with_details(serde_json::json!({ "param": "scope" }))
                })?;
            let toolset_key = params
                .get("toolsetKey")
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    MethodFailure::new(
                        control_error::BAD_PARAMS,
                        "pluginsToolsetSet requires non-empty `toolsetKey`",
                    )
                    .with_details(serde_json::json!({ "param": "toolsetKey" }))
                })?;
            let enabled = match params.get("enabled") {
                None | Some(serde_json::Value::Null) => serde_json::Value::Null,
                Some(serde_json::Value::Bool(b)) => serde_json::Value::Bool(*b),
                Some(_) => {
                    return Err(MethodFailure::new(
                        control_error::BAD_PARAMS,
                        "pluginsToolsetSet `enabled` must be boolean or null",
                    )
                    .with_details(serde_json::json!({ "param": "enabled" })));
                }
            };
            let mut rpc_params = serde_json::json!({
                "scope": scope,
                "toolsetKey": toolset_key,
                "enabled": enabled,
            });
            if let Some(scope_id) = params
                .get("scopeId")
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                rpc_params["scopeId"] = serde_json::Value::String(scope_id.to_owned());
            }
            let out = dispatch_backend_rpc(app, "plugins.toolsets.set", rpc_params)
                .map_err(MethodFailure::from)?;
            shared.record_event(
                "extensions",
                serde_json::json!({
                    "action": "toolset",
                    "scope": scope,
                    "toolsetKey": toolset_key,
                    "enabled": enabled,
                }),
            );
            Ok(out)
        }

        "agentsPresetsList" => {
            dispatch_backend_rpc(app, "agents.presets.list", serde_json::json!({}))
                .map_err(MethodFailure::from)
        }

        "pluginDocsList" => {
            let notebook = app
                .try_state::<Mutex<AppBackend>>()
                .and_then(|s| VmNotebook::of_backend(&s.lock().unwrap_or_else(|e| e.into_inner())));
            let mut out = dispatch_backend_rpc(app, "plugin.docs.list", serde_json::json!({}))
                .map_err(MethodFailure::from)?;
            if let (Some(vm), Some(notebook)) = (app.try_state::<ExtensionsVmRuntime>(), notebook)
                && let Ok(live) = vm.list_plugin_docs_blocking(&notebook)
                && let Some(obj) = out.as_object_mut()
            {
                let mut by_id: std::collections::BTreeMap<String, serde_json::Value> =
                    std::collections::BTreeMap::new();
                if let Some(arr) = obj.get("plugins").and_then(serde_json::Value::as_array) {
                    for p in arr {
                        if let Some(id) = p.get("id").and_then(serde_json::Value::as_str) {
                            by_id.insert(id.to_owned(), p.clone());
                        }
                    }
                }
                for p in live.plugins {
                    if let Ok(val) = serde_json::to_value(&p) {
                        by_id.insert(p.id, val);
                    }
                }
                obj.insert(
                    "plugins".to_owned(),
                    serde_json::Value::Array(by_id.into_values().collect()),
                );
            }
            Ok(out)
        }

        "pluginDocsRead" => {
            let id = params
                .get("id")
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    MethodFailure::new(
                        control_error::BAD_PARAMS,
                        "pluginDocsRead requires non-empty `id`",
                    )
                    .with_details(serde_json::json!({ "param": "id" }))
                })?;
            let topic = params
                .get("topic")
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty());
            let outline = params
                .get("outline")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false);
            let section = params
                .get("section")
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty());
            let notebook = app
                .try_state::<Mutex<AppBackend>>()
                .and_then(|s| VmNotebook::of_backend(&s.lock().unwrap_or_else(|e| e.into_inner())));
            if let (Some(vm), Some(notebook)) = (app.try_state::<ExtensionsVmRuntime>(), notebook)
                && let Ok(doc) = vm.read_plugin_doc_blocking(&notebook, id, topic, outline, section)
            {
                return serde_json::to_value(&doc)
                    .map_err(|e| MethodFailure::new(control_error::FAILED, e.to_string()));
            }
            dispatch_backend_rpc(app, "plugin.docs.read", params.clone())
                .map_err(MethodFailure::from)
        }

        other => Err(MethodFailure::new(
            control_error::UNKNOWN_METHOD,
            format!("Unknown IPC extension method `{other}`"),
        )),
    }
}

#[cfg(all(
    test,
    any(
        all(unix, not(any(target_os = "android", target_os = "ios"))),
        windows,
        feature = "e2e"
    )
))]
mod stage4_ipc_tests {
    use std::sync::Mutex;

    use brulion_ipc::protocol::control_error;
    use brulion_ipc::{ControlServer, GrantScope, ServerAction};
    use serde_json::json;
    use tauri::Manager;

    use crate::backend::AppBackend;
    use crate::ipc_server::bridge::Dispatched;
    use crate::ipc_server::dispatch::dispatch_control_method;
    use crate::ipc_server::runtime::IpcShared;

    #[test]
    fn ipc_grant_scope_isolation_and_app_lock_for_stage4_methods() {
        // 1. GrantScope::Chat, Hook, and Share MUST be refused for all 3 Stage 4 IPC methods;
        //    only GrantScope::Full is authorized by ControlServer.
        let stage4_calls = [
            ("pluginsProfileGet", json!({})),
            (
                "pluginsToolsetSet",
                json!({ "scope": "global", "toolsetKey": "nawyki:tracker", "enabled": false }),
            ),
            ("agentsPresetsList", json!({})),
        ];
        for scope in [
            GrantScope::Chat,
            GrantScope::Hook,
            GrantScope::Share,
            GrantScope::Full,
        ] {
            let mut server = ControlServer::new();
            server.set_has_handler(true);
            server.set_open(false);
            let token = server.add_grant("client", scope, [1, 2, 3, 4, 5, 6, 7, 8]);
            let conn = 1u64;
            server.accept(conn, 1000, 1000);
            let hello = format!(
                "{{\"id\":\"h\",\"method\":\"hello\",\"params\":{{\"token\":\"{token}\",\"client\":\"client\"}}}}\n"
            );
            server.receive(conn, hello.as_bytes());
            let _ = server.take_actions();

            for (idx, (method, params)) in stage4_calls.iter().enumerate() {
                let req = json!({
                    "id": format!("r{idx}"),
                    "method": method,
                    "params": params,
                });
                let line = format!("{req}\n");
                server.receive(conn, line.as_bytes());
                let actions = server.take_actions();
                if scope == GrantScope::Full {
                    assert!(
                        actions
                            .iter()
                            .any(|a| matches!(a, ServerAction::Request { request, .. } if request.method == *method)),
                        "GrantScope::Full must authorize {method}: {actions:?}"
                    );
                } else {
                    let saw_unauth = actions.iter().any(|a| match a {
                        ServerAction::Write { bytes, .. } => {
                            let s = String::from_utf8_lossy(bytes);
                            s.contains(control_error::UNAUTHORIZED)
                        }
                        _ => false,
                    });
                    assert!(
                        saw_unauth,
                        "GrantScope::{scope:?} must reject {method} as unauthorized: {actions:?}"
                    );
                }
            }
        }

        // 2. Under App Lock, dispatch_control_method refuses all 3 Stage 4 IPC methods;
        //    after unlock, all 3 succeed.
        let tmp = tempfile::tempdir().unwrap();
        let vault_dir = tmp.path().join("IpcStage4Vault");
        std::fs::create_dir_all(&vault_dir).unwrap();
        let app = tauri::test::mock_app();
        let mut backend = AppBackend::with_state_path_and_default_vault(
            Some(tmp.path().join("shell-state.json")),
            Some(vault_dir),
        );
        backend
            .dispatch(
                "lock.configure",
                json!({ "enabled": true, "passphrase": "ipc-stage4-pin", "autoLockMinutes": 15 }),
            )
            .unwrap();
        backend.dispatch("lock.lock", json!({})).unwrap();
        app.manage(Mutex::new(backend));
        let shared = IpcShared::new("stage4-test".to_owned(), String::new(), true);

        for (method, params) in &stage4_calls {
            match dispatch_control_method(app.handle(), &shared, method, "test", params) {
                Dispatched::Ready(Err(failure)) => {
                    assert_eq!(
                        failure.code, "locked",
                        "{method} must return locked under App Lock, got {failure:?}"
                    );
                }
                other => panic!("{method} must be refused under App Lock, got {other:?}"),
            }
        }

        // Unlock and verify all 3 methods succeed.
        app.state::<Mutex<AppBackend>>()
            .lock()
            .unwrap()
            .dispatch("lock.unlock", json!({ "passphrase": "ipc-stage4-pin" }))
            .unwrap();
        for (method, params) in &stage4_calls {
            match dispatch_control_method(app.handle(), &shared, method, "test", params) {
                Dispatched::Ready(Ok(val)) => {
                    assert!(val.is_object(), "{method} must return JSON object: {val}");
                }
                other => panic!("{method} failed after unlock: {other:?}"),
            }
        }
    }
}
