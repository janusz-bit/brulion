//! Remote control dispatch handlers for Luau extensions (`extensions`, `contributions`, `load`,
//! `unload`, `reload`, `console`, `eval`).

use std::sync::Mutex;

use brulion_extensions::appapi::{contribution_slots, is_contribution_slot};
use brulion_ipc::protocol::control_error;
use tauri::{AppHandle, Emitter, Manager, Runtime};

use crate::backend::AppBackend;
use crate::extensions_vm::{
    ExtensionsVmRuntime, LiveExtensionSnapshot, VmNotebook, parse_luau_error_line,
    show_extension_writes,
};
use crate::rpc::SHELL_EVENT;

use super::bridge::{MethodFailure, dispatch_backend_rpc};
use super::params::add_what_the_vm_knows;
use super::runtime::{IpcShared, effective_who};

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

            if outcome.result.ok {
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
                .or_else(|| params.get("source"))
                .and_then(serde_json::Value::as_str)
                .unwrap_or("");
            if code.trim().is_empty() {
                return Err(MethodFailure::new(
                    control_error::BAD_PARAMS,
                    "eval requires code",
                ));
            }
            let extension_id = params
                .get("extension")
                .or_else(|| params.get("extensionId"))
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned);
            let Some(vm) = app.try_state::<ExtensionsVmRuntime>() else {
                return Err(MethodFailure::new(
                    control_error::NOT_READY,
                    "Extensions VM runtime is not ready",
                ));
            };
            vm.attach_app(app);
            let notebook = {
                let backend = app.state::<Mutex<AppBackend>>();
                VmNotebook::of_backend(&backend.lock().unwrap_or_else(|e| e.into_inner()))
            };
            let (res, app_actions) = vm.eval_console_with_actions_blocking(
                notebook.as_ref(),
                code,
                extension_id.as_deref(),
            );
            if !res.mutated_paths.is_empty()
                && let Some(notebook) = notebook.as_ref()
            {
                show_extension_writes(app, &notebook.root, &res.mutated_paths);
                shared.record_event("notes", serde_json::json!({ "paths": res.mutated_paths }));
            }
            if res.ok
                && !app_actions.is_empty()
                && let Err(err) = crate::extensions_vm::apply_pending_app_actions(app, app_actions)
            {
                log::warn!("brulion.app action after eval failed: {err}");
            }
            if !res.logs.is_empty() || res.error.is_some() {
                shared.record_event(
                    "console",
                    serde_json::json!({
                        "ok": res.ok,
                        "printed": res.logs.len(),
                        "error": res.error,
                    }),
                );
            }
            let err_line = res.error.as_deref().and_then(parse_luau_error_line);
            let mut out = serde_json::json!({
                "ok": res.ok,
                "status": res.status,
                "value": res.value,
                "output": res.output,
                "printed": res.logs,
                "logs": res.logs,
                "elapsedMs": res.elapsed_ms,
                "mutatedPaths": res.mutated_paths,
            });
            if let Some(err) = res.error {
                out["error"] = serde_json::Value::String(err);
            }
            if let Some(line) = err_line {
                out["line"] = serde_json::Value::from(line);
            }
            Ok(out)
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
            }
            Ok(out)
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
