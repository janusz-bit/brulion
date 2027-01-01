//! Plugin Kernel Stage 5 fail-first unit & integration tests:
//! - Non-bypassable ephemeral UI approval gate & GrantScope / App Lock isolation
//! - Read-only immediate `load` vs privileged staged `load` -> `changed` mismatch -> approve -> run
//! - `pluginExport` / `ext_vm_export_ephemeral` to unapproved vault note (never `ext-approvals.json`)
//! - `pluginApply` zero-WASI / manifest validation & atomic `old_gen` rollback
//! - Blood Scratch / REPL honest `blood_toolchain_unavailable`, read-only default, `0o700`
//!   symlink-refused cache dir, timeout, zero-WASI relink gate, and restricted settings guard.

use std::sync::{Arc, Mutex};

use brulion_crypto::encode_base64;
use brulion_ipc::protocol::control_error;
use brulion_ipc::{ControlServer, GrantScope, ServerAction};
use serde_json::json;
use tauri::{Listener, Manager};

use crate::backend::AppBackend;
use crate::extensions_vm::{
    EPHEMERAL_PLUGIN_APPROVAL_EVENT, PendingEphemeralApprovalDto, ext_vm_approve_ephemeral,
    ext_vm_blood_scratch_reset, ext_vm_blood_status, ext_vm_eval_console, ext_vm_export_ephemeral,
    ext_vm_list, ext_vm_reject_ephemeral, ext_vm_run_command, ext_vm_unload_live,
    sweep_stale_scratch_dirs,
};
use crate::ipc_server::bridge::Dispatched;
use crate::ipc_server::dispatch::dispatch_control_method;
use crate::ipc_server::runtime::IpcShared;
use crate::platform_desktop::{DesktopSettingsPatch, desktop_get_settings, desktop_save_settings};

use super::{Stage, silent};

// ---- Minimal WASM binary builders for fail-first Stage 5 tests --------------------------------

fn push_uleb128(out: &mut Vec<u8>, mut v: u32) {
    loop {
        let mut byte = (v & 0x7f) as u8;
        v >>= 7;
        if v != 0 {
            byte |= 0x80;
        }
        out.push(byte);
        if v == 0 {
            break;
        }
    }
}

fn push_sleb32(out: &mut Vec<u8>, mut v: i32) {
    loop {
        let mut byte = (v & 0x7f) as u8;
        v >>= 7;
        let done = (v == 0 && (byte & 0x40) == 0) || (v == -1 && (byte & 0x40) != 0);
        if !done {
            byte |= 0x80;
        }
        out.push(byte);
        if done {
            break;
        }
    }
}

fn push_sleb64(out: &mut Vec<u8>, mut v: i64) {
    loop {
        let mut byte = (v & 0x7f) as u8;
        v >>= 7;
        let done = (v == 0 && (byte & 0x40) == 0) || (v == -1 && (byte & 0x40) != 0);
        if !done {
            byte |= 0x80;
        }
        out.push(byte);
        if done {
            break;
        }
    }
}

fn push_section(out: &mut Vec<u8>, id: u8, payload: &[u8]) {
    out.push(id);
    push_uleb128(out, payload.len() as u32);
    out.extend_from_slice(payload);
}

fn push_name(out: &mut Vec<u8>, name: &str) {
    push_uleb128(out, name.len() as u32);
    out.extend_from_slice(name.as_bytes());
}

fn build_abi_v2_wasm(manifest: &serde_json::Value, response: &serde_json::Value) -> Vec<u8> {
    let manifest_bytes = serde_json::to_vec(manifest).unwrap();
    let ret_bytes = serde_json::to_vec(response).unwrap();
    let manifest_ptr: u32 = 256;
    let ret_ptr: u32 = manifest_ptr + manifest_bytes.len() as u32;
    let mut data_buf = Vec::new();
    data_buf.extend_from_slice(&manifest_bytes);
    data_buf.extend_from_slice(&ret_bytes);
    let alloc_base: i32 = (256 + data_buf.len() + 1024) as i32;
    let pack = |ptr: u32, len: u32| (((ptr as u64) << 32) | (len as u64)) as i64;

    let mut wasm = vec![0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00];

    // Type section (id 1)
    let mut types = Vec::new();
    push_uleb128(&mut types, 5);
    types.extend_from_slice(&[0x60, 0x00, 0x01, 0x7f]); // () -> i32
    types.extend_from_slice(&[0x60, 0x00, 0x01, 0x7e]); // () -> i64
    types.extend_from_slice(&[0x60, 0x01, 0x7f, 0x01, 0x7f]); // (i32) -> i32
    types.extend_from_slice(&[0x60, 0x02, 0x7f, 0x7f, 0x00]); // (i32, i32) -> ()
    types.extend_from_slice(&[0x60, 0x02, 0x7f, 0x7f, 0x01, 0x7e]); // (i32, i32) -> i64
    push_section(&mut wasm, 1, &types);

    // Function section (id 3)
    let mut funcs = Vec::new();
    push_uleb128(&mut funcs, 5);
    funcs.extend_from_slice(&[0, 1, 2, 3, 4]);
    push_section(&mut wasm, 3, &funcs);

    // Memory section (id 5)
    let mut mem = Vec::new();
    push_uleb128(&mut mem, 1);
    mem.push(0x00);
    push_uleb128(&mut mem, 4);
    push_section(&mut wasm, 5, &mem);

    // Export section (id 7)
    let mut exports = Vec::new();
    push_uleb128(&mut exports, 6);
    push_name(&mut exports, "memory");
    exports.push(0x02);
    push_uleb128(&mut exports, 0);
    for (name, idx) in [
        ("brulion_abi_version", 0u32),
        ("brulion_manifest", 1),
        ("brulion_alloc", 2),
        ("brulion_dealloc", 3),
        ("brulion_call", 4),
    ] {
        push_name(&mut exports, name);
        exports.push(0x00);
        push_uleb128(&mut exports, idx);
    }
    push_section(&mut wasm, 7, &exports);

    // Code section (id 10)
    let mut b0 = vec![0x00, 0x41];
    push_sleb32(&mut b0, 2);
    b0.push(0x0b);

    let mut b1 = vec![0x00, 0x42];
    push_sleb64(&mut b1, pack(manifest_ptr, manifest_bytes.len() as u32));
    b1.push(0x0b);

    let mut b2 = vec![0x00, 0x41];
    push_sleb32(&mut b2, alloc_base);
    b2.push(0x0b);

    let b3 = vec![0x00, 0x0b];

    let mut b4 = vec![0x00, 0x42];
    push_sleb64(&mut b4, pack(ret_ptr, ret_bytes.len() as u32));
    b4.push(0x0b);

    let mut code = Vec::new();
    push_uleb128(&mut code, 5);
    for body in [b0, b1, b2, b3, b4] {
        push_uleb128(&mut code, body.len() as u32);
        code.extend_from_slice(&body);
    }
    push_section(&mut wasm, 10, &code);

    // Data section (id 11)
    let mut data = Vec::new();
    push_uleb128(&mut data, 1);
    data.extend_from_slice(&[0x00, 0x41]);
    push_sleb32(&mut data, 256);
    data.push(0x0b);
    push_uleb128(&mut data, data_buf.len() as u32);
    data.extend_from_slice(&data_buf);
    push_section(&mut wasm, 11, &data);

    wasm
}

/// Builds a minimal WASM binary importing `wasi_snapshot_preview1.fd_write` (must be rejected by
/// zero-WASI gate).
fn build_wasi_importing_wasm() -> Vec<u8> {
    let mut wasm = vec![0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00];
    let mut types = Vec::new();
    push_uleb128(&mut types, 1);
    types.extend_from_slice(&[0x60, 0x00, 0x00]); // () -> ()
    push_section(&mut wasm, 1, &types);

    let mut imports = Vec::new();
    push_uleb128(&mut imports, 1);
    push_name(&mut imports, "wasi_snapshot_preview1");
    push_name(&mut imports, "fd_write");
    imports.push(0x00); // func
    push_uleb128(&mut imports, 0);
    push_section(&mut wasm, 2, &imports);

    wasm
}

fn fixture_wasm(name: &str) -> Vec<u8> {
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../rust/crates/brulion-wasm-plugins/tests/fixtures")
        .join(name);
    std::fs::read(&path).unwrap_or_else(|e| panic!("cannot read fixture {name}: {e}"))
}

// ---- Test 1: GrantScope isolation, zero IPC approval bypass, and App Lock ---------------------

#[test]
fn stage5_ephemeral_approval_non_bypassable_grant_scope_and_app_lock() {
    let stage5_calls = [
        ("eval", json!({ "code": "brulion.today()" })),
        (
            "pluginApply",
            json!({
                "id": "demo",
                "wasmBase64": encode_base64(&fixture_wasm("example_hello.wasm")),
            }),
        ),
        ("pluginExport", json!({ "id": "demo" })),
    ];

    // 1. GrantScope::Chat / Hook / Share MUST reject all Stage 5 IPC methods; only Full passes.
    for scope in [
        GrantScope::Chat,
        GrantScope::Hook,
        GrantScope::Share,
        GrantScope::Full,
    ] {
        let mut server = ControlServer::new();
        server.set_has_handler(true);
        server.set_open(false);
        let token = server.add_grant("client", scope, [9, 8, 7, 6, 5, 4, 3, 2]);
        let conn = 1u64;
        server.accept(conn, 1000, 1000);
        let hello = format!(
            "{{\"id\":\"h\",\"method\":\"hello\",\"params\":{{\"token\":\"{token}\",\"client\":\"client\"}}}}\n"
        );
        server.receive(conn, hello.as_bytes());
        let _ = server.take_actions();

        for (idx, (method, params)) in stage5_calls.iter().enumerate() {
            let line = format!(
                "{}\n",
                json!({ "id": format!("r{idx}"), "method": method, "params": params })
            );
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
                        String::from_utf8_lossy(bytes).contains(control_error::UNAUTHORIZED)
                    }
                    _ => false,
                });
                assert!(
                    saw_unauth,
                    "GrantScope::{scope:?} must reject {method} as unauthorized: {actions:?}"
                );
            }
        }

        // 2. Non-bypassable invariant: NO ephemeral approval/rejection method exists on the IPC
        //    control socket — even under GrantScope::Full!
        if scope == GrantScope::Full {
            for forbidden in [
                "ext_vm_approve_ephemeral",
                "approveEphemeral",
                "ephemeralApprove",
                "pluginApprove",
                "ext_vm_reject_ephemeral",
                "rejectEphemeral",
            ] {
                let line = format!(
                    "{}\n",
                    json!({ "id": format!("forb-{forbidden}"), "method": forbidden, "params": { "id": "x" } })
                );
                server.receive(conn, line.as_bytes());
                let actions = server.take_actions();
                let saw_unknown = actions.iter().any(|a| match a {
                    ServerAction::Write { bytes, .. } => {
                        String::from_utf8_lossy(bytes).contains(control_error::UNKNOWN_METHOD)
                    }
                    _ => false,
                });
                assert!(
                    saw_unknown,
                    "IPC socket must NEVER expose `{forbidden}`: {actions:?}"
                );
            }
        }
    }

    // 3. Under App Lock, both IPC Stage 5 methods AND Tauri WebView commands are refused with `locked`.
    let (stage, _vault) = Stage::with_full_runtimes(silent());
    {
        let state = stage.handle.state::<Mutex<AppBackend>>();
        let mut backend = state.lock().unwrap();
        backend
            .dispatch(
                "lock.configure",
                json!({ "enabled": true, "passphrase": "stage5-lock-pin", "autoLockMinutes": 15 }),
            )
            .unwrap();
        backend.dispatch("lock.lock", json!({})).unwrap();
    }
    let shared = IpcShared::new("stage5-lock".to_owned(), String::new(), true);
    for (method, params) in &stage5_calls {
        match dispatch_control_method(&stage.handle, &shared, method, "test", params) {
            Dispatched::Ready(Err(failure)) => {
                assert_eq!(failure.code, "locked", "{method} must fail with locked");
            }
            other => panic!("{method} must be refused under App Lock, got {other:?}"),
        }
    }

    let approve_locked = tauri::async_runtime::block_on(ext_vm_approve_ephemeral(
        stage.handle.clone(),
        "demo".to_owned(),
        "0".repeat(64),
    ));
    assert!(
        approve_locked
            .as_ref()
            .is_err_and(|e| e.starts_with("locked:")),
        "ext_vm_approve_ephemeral must be refused behind App Lock: {approve_locked:?}"
    );
    let reject_locked = tauri::async_runtime::block_on(ext_vm_reject_ephemeral(
        stage.handle.clone(),
        "demo".to_owned(),
    ));
    assert!(
        reject_locked
            .as_ref()
            .is_err_and(|e| e.starts_with("locked:")),
        "ext_vm_reject_ephemeral must be refused behind App Lock: {reject_locked:?}"
    );
    let export_locked = tauri::async_runtime::block_on(ext_vm_export_ephemeral(
        stage.handle.clone(),
        "demo".to_owned(),
        None,
    ));
    assert!(
        export_locked
            .as_ref()
            .is_err_and(|e| e.starts_with("locked:")),
        "ext_vm_export_ephemeral must be refused behind App Lock: {export_locked:?}"
    );
    let reset_locked =
        tauri::async_runtime::block_on(ext_vm_blood_scratch_reset(stage.handle.clone()));
    assert!(
        reset_locked
            .as_ref()
            .is_err_and(|e| e.starts_with("locked:")),
        "ext_vm_blood_scratch_reset must be refused behind App Lock: {reset_locked:?}"
    );
    let eval_locked = tauri::async_runtime::block_on(ext_vm_eval_console(
        stage.handle.clone(),
        "brulion.today()".to_owned(),
        None,
        Some(false),
    ));
    assert!(
        eval_locked
            .as_ref()
            .is_err_and(|e| e.starts_with("locked:")),
        "ext_vm_eval_console must be refused behind App Lock: {eval_locked:?}"
    );
}

// ---- Test 2: Ephemeral lifecycle (read-only immediate, privileged staged, SHA-256 mismatch, export)

#[test]
fn stage5_ephemeral_readonly_vs_privileged_approval_and_unapproved_export() {
    let (mut stage, vault_dir) = Stage::with_full_runtimes(silent());
    std::fs::write(
        vault_dir.path().join("Dom.md"),
        "- [ ] opłacić czynsz #smoke #dom\n- [[Inna]]\n![[obraz.png]]\n",
    )
    .expect("seed Dom.md");
    std::fs::write(vault_dir.path().join("Inna.md"), "# Inna\n").expect("seed Inna.md");
    std::fs::create_dir_all(vault_dir.path().join("attachments")).expect("attachments dir");
    std::fs::write(
        vault_dir.path().join("attachments/obraz.png"),
        b"\x89PNG\r\n\x1a\n",
    )
    .expect("seed obraz.png");
    let approval_events: Arc<Mutex<Vec<PendingEphemeralApprovalDto>>> =
        Arc::new(Mutex::new(Vec::new()));
    {
        let sink = Arc::clone(&approval_events);
        stage
            .handle
            .listen_any(EPHEMERAL_PLUGIN_APPROVAL_EVENT, move |ev| {
                if let Ok(dto) = serde_json::from_str::<PendingEphemeralApprovalDto>(ev.payload()) {
                    sink.lock().unwrap().push(dto);
                }
            });
    }

    // 1. Read-only `app load --wasm` activates immediately without staging approval.
    let hello_bytes = fixture_wasm("example_hello.wasm");
    let ro_load = stage.call(
        "load",
        json!({
            "id": "stage5-ro",
            "title": "Czytacz Żółć",
            "wasmBase64": encode_base64(&hello_bytes),
        }),
    );
    assert!(ro_load.ok, "{} {}", ro_load.code, ro_load.message);
    assert_eq!(ro_load.result["ok"], true);
    assert_eq!(ro_load.result["state"], "running");
    assert!(
        ro_load.result.get("pendingApproval").is_none()
            || ro_load.result["pendingApproval"] == false
    );
    assert!(approval_events.lock().unwrap().is_empty());

    let ro_cmd = tauri::async_runtime::block_on(ext_vm_run_command(
        stage.handle.clone(),
        "stage5-ro".to_owned(),
        "hello".to_owned(),
        None,
        None,
    ))
    .expect("run read-only command");
    assert!(
        ro_cmd.ok,
        "read-only command must run immediately: {ro_cmd:?}"
    );

    // 2. Privileged `app load --wasm` (`write`) stages in memory and emits approval event.
    let smoke_bytes = fixture_wasm("e2e_smoke.wasm");
    let priv_load = stage.call(
        "load",
        json!({
            "id": "stage5-priv",
            "title": "Pisarz Żółć",
            "wasmBase64": encode_base64(&smoke_bytes),
            "permissions": ["write", "app", "ai"],
        }),
    );
    assert!(priv_load.ok, "{} {}", priv_load.code, priv_load.message);
    assert_eq!(priv_load.result["ok"], true);
    assert_eq!(priv_load.result["pendingApproval"], true);
    assert_eq!(priv_load.result["state"], "pending_approval");
    let staged_sha = priv_load.result["sha256"]
        .as_str()
        .expect("staged sha256")
        .to_owned();
    assert_eq!(staged_sha.len(), 64);

    // Event emitted with matching payload.
    {
        let events = approval_events.lock().unwrap();
        assert_eq!(events.len(), 1, "expected 1 approval event: {events:?}");
        assert_eq!(events[0].id, "stage5-priv");
        assert_eq!(events[0].sha256, staged_sha);
        assert_eq!(events[0].permissions, vec!["ai", "app", "write"]);
    }

    // Never persisted to `.brulion/ext-approvals.json`.
    let approvals_file = vault_dir.path().join(".brulion").join("ext-approvals.json");
    assert!(
        !approvals_file.exists(),
        "staging must never write ext-approvals.json"
    );

    // `ext_vm_list` surfaces the pending approval entry.
    let listed = tauri::async_runtime::block_on(ext_vm_list(stage.handle.clone(), None))
        .expect("ext_vm_list");
    assert!(
        listed
            .pending_ephemeral
            .iter()
            .any(|p| p.id == "stage5-priv" && p.sha256 == staged_sha),
        "ext_vm_list must report pendingEphemeral: {:?}",
        listed.pending_ephemeral
    );

    // Command execution MUST be refused BEFORE explicit UI approval!
    let before_approval = tauri::async_runtime::block_on(ext_vm_run_command(
        stage.handle.clone(),
        "stage5-priv".to_owned(),
        "smoke".to_owned(),
        None,
        None,
    ))
    .expect("run command transport");
    assert!(
        !before_approval.ok,
        "privileged ephemeral plugin must NOT run before UI approval: {before_approval:?}"
    );

    // 3. Mismatched SHA-256 fails closed with `outcome: "changed"` and keeps plugin staged.
    let mismatched = tauri::async_runtime::block_on(ext_vm_approve_ephemeral(
        stage.handle.clone(),
        "stage5-priv".to_owned(),
        "f".repeat(64),
    ))
    .expect("approve transport");
    assert!(!mismatched.ok);
    assert_eq!(mismatched.outcome, "changed");
    assert_eq!(mismatched.sha256.as_deref(), Some(staged_sha.as_str()));

    // Still refused before matching approval.
    let still_refused = tauri::async_runtime::block_on(ext_vm_run_command(
        stage.handle.clone(),
        "stage5-priv".to_owned(),
        "smoke".to_owned(),
        None,
        None,
    ))
    .expect("run command transport");
    assert!(!still_refused.ok);

    // 4. Matching SHA-256 activates the plugin, records `load` in IpcShared, and still never
    //    writes `.brulion/ext-approvals.json`.
    let approved = tauri::async_runtime::block_on(ext_vm_approve_ephemeral(
        stage.handle.clone(),
        "stage5-priv".to_owned(),
        staged_sha.clone(),
    ))
    .expect("approve transport");
    assert!(approved.ok, "expected ok approval: {approved:?}");
    assert_eq!(approved.outcome, "ok");
    assert!(approved.generation.unwrap_or(0) >= 1);
    assert!(
        !approvals_file.exists(),
        "ephemeral approval must stay memory-only (no ext-approvals.json)"
    );

    // `IpcShared` change log recorded the approved `load`.
    let changes = stage.call("changes", json!({}));
    assert!(changes.ok);
    assert!(
        changes.result["changes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["method"] == "load" && c["key"] == "stage5-priv"),
        "expected approved load in IpcShared changes: {}",
        changes.result
    );

    // Now the command executes!
    let after_approval = tauri::async_runtime::block_on(ext_vm_run_command(
        stage.handle.clone(),
        "stage5-priv".to_owned(),
        "smoke".to_owned(),
        None,
        None,
    ))
    .expect("run command after approval");
    assert!(
        after_approval.ok,
        "approved ephemeral plugin must execute: {after_approval:?}"
    );

    // 5. `pluginExport` packs live ephemeral plugin into `Plugins/` note, rejects traversal,
    //    and NEVER writes `.brulion/ext-approvals.json`.
    let bad_path = stage.call(
        "pluginExport",
        json!({ "id": "stage5-priv", "out": "../outside.md" }),
    );
    assert!(!bad_path.ok, "path traversal must be rejected");

    let exported = stage.call(
        "pluginExport",
        json!({ "id": "stage5-priv", "title": "Wyeksportowana Żółć" }),
    );
    assert!(exported.ok, "{} {}", exported.code, exported.message);
    assert_eq!(exported.result["ok"], true);
    assert_eq!(exported.result["requiresApproval"], true);
    let note_rel = exported.result["path"].as_str().expect("export path");
    assert!(
        note_rel.starts_with("Plugins/")
            || note_rel.starts_with("Wtyczki/")
            || note_rel.starts_with("Erweiterungen/"),
        "unexpected export folder: {note_rel}"
    );
    let note_abs = vault_dir.path().join(note_rel);
    assert!(note_abs.is_file(), "exported note must exist on disk");
    let note_text = std::fs::read_to_string(&note_abs).unwrap();
    assert!(note_text.contains("```wasm+gzip"));
    assert!(note_text.contains("sha256:"));
    assert!(
        !approvals_file.exists(),
        "pluginExport must NEVER write ext-approvals.json"
    );

    // 6. `ext_vm_unload_live` removes active plugin; `ext_vm_reject_ephemeral` removes pending.
    let unloaded = tauri::async_runtime::block_on(ext_vm_unload_live(
        stage.handle.clone(),
        "stage5-priv".to_owned(),
    ))
    .expect("unload live");
    assert!(unloaded);

    let staged_again = stage.call(
        "load",
        json!({
            "id": "stage5-reject-me",
            "title": "Odrzuć",
            "wasmBase64": encode_base64(&smoke_bytes),
            "permissions": ["write", "app", "ai"],
        }),
    );
    assert!(staged_again.ok);
    assert_eq!(staged_again.result["pendingApproval"], true);
    let rejected = tauri::async_runtime::block_on(ext_vm_reject_ephemeral(
        stage.handle.clone(),
        "stage5-reject-me".to_owned(),
    ))
    .expect("reject ephemeral");
    assert!(rejected);
    let listed_after_reject =
        tauri::async_runtime::block_on(ext_vm_list(stage.handle.clone(), None)).unwrap();
    assert!(
        !listed_after_reject
            .pending_ephemeral
            .iter()
            .any(|p| p.id == "stage5-reject-me")
    );
}

// ---- Test 3: `pluginApply` zero-WASI gate, manifest validation, and atomic rollback -----------

#[test]
fn stage5_plugin_apply_zero_wasi_and_atomic_rollback() {
    let (mut stage, _vault) = Stage::with_full_runtimes(silent());

    let v1_manifest = json!({
        "abiVersion": 2,
        "id": "stage5-apply",
        "name": "Apply v1",
        "version": "1.0.0",
        "sourceLang": "rust",
        "commands": [{ "name": "ping", "label": "Ping v1", "palette": true }]
    });
    let v1_wasm = build_abi_v2_wasm(&v1_manifest, &json!({ "ok": true, "value": "pong-v1" }));

    let applied_v1 = stage.call(
        "pluginApply",
        json!({
            "id": "stage5-apply",
            "title": "Apply v1",
            "wasmBase64": encode_base64(&v1_wasm),
        }),
    );
    assert!(applied_v1.ok, "{} {}", applied_v1.code, applied_v1.message);
    assert_eq!(applied_v1.result["ok"], true);
    assert_eq!(applied_v1.result["state"], "running");
    let gen1 = applied_v1.result["generation"].as_u64().expect("gen 1");
    assert!(gen1 >= 1);

    // 1. WASI-importing binary is rejected fail-closed AND preserves gen 1 untouched.
    let wasi_wasm = build_wasi_importing_wasm();
    let bad_wasi = stage.call(
        "pluginApply",
        json!({
            "id": "stage5-apply",
            "title": "Bad WASI",
            "wasmBase64": encode_base64(&wasi_wasm),
        }),
    );
    assert!(bad_wasi.ok);
    assert_eq!(bad_wasi.result["ok"], false);
    assert_eq!(bad_wasi.result["generation"].as_u64(), Some(gen1));
    assert!(
        bad_wasi.result["error"]
            .as_str()
            .unwrap_or("")
            .contains("zero-WASI"),
        "expected zero-WASI error: {}",
        bad_wasi.result
    );

    // 2. Undeclared/unapproved capability (`declaredCaps: ["write"]` with `permissions: []`) fails
    //    closed AND preserves gen 1 untouched.
    let cap_manifest = json!({
        "abiVersion": 2,
        "id": "stage5-apply",
        "name": "Cap Escalation",
        "version": "1.1.0",
        "sourceLang": "blood",
        "declaredCaps": ["write"],
        "commands": [{ "name": "ping", "label": "Ping cap", "palette": true }]
    });
    let cap_wasm = build_abi_v2_wasm(&cap_manifest, &json!({ "ok": true, "value": "cap" }));
    let bad_cap = stage.call(
        "pluginApply",
        json!({
            "id": "stage5-apply",
            "wasmBase64": encode_base64(&cap_wasm),
        }),
    );
    assert!(bad_cap.ok);
    assert_eq!(bad_cap.result["ok"], false);
    assert_eq!(bad_cap.result["generation"].as_u64(), Some(gen1));

    // Confirm gen 1 still responds `"pong-v1"`.
    let ping1 = tauri::async_runtime::block_on(ext_vm_run_command(
        stage.handle.clone(),
        "stage5-apply".to_owned(),
        "ping".to_owned(),
        None,
        None,
    ))
    .unwrap();
    assert!(ping1.ok);
    assert_eq!(ping1.value, json!("pong-v1"));

    // 3. Valid read-only v2 hot-swaps atomically to gen 2.
    let v2_wasm = build_abi_v2_wasm(&v1_manifest, &json!({ "ok": true, "value": "pong-v2" }));
    let applied_v2 = stage.call(
        "pluginApply",
        json!({
            "id": "stage5-apply",
            "title": "Apply v2",
            "wasmBase64": encode_base64(&v2_wasm),
        }),
    );
    assert!(applied_v2.ok);
    assert_eq!(applied_v2.result["ok"], true);
    let gen2 = applied_v2.result["generation"].as_u64().expect("gen 2");
    assert!(gen2 > gen1, "expected gen2 ({gen2}) > gen1 ({gen1})");

    let ping2 = tauri::async_runtime::block_on(ext_vm_run_command(
        stage.handle.clone(),
        "stage5-apply".to_owned(),
        "ping".to_owned(),
        None,
        None,
    ))
    .unwrap();
    assert!(ping2.ok);
    assert_eq!(ping2.value, json!("pong-v2"));

    // 4. Escalating to privileged `permissions: ["write"]` stages for UI approval while keeping
    //    gen 2 running untouched until approved.
    let escalated = stage.call(
        "pluginApply",
        json!({
            "id": "stage5-apply",
            "title": "Apply Escalated",
            "wasmBase64": encode_base64(&cap_wasm),
            "permissions": ["write"],
        }),
    );
    assert!(escalated.ok);
    assert_eq!(escalated.result["ok"], true);
    assert_eq!(escalated.result["pendingApproval"], true);
    assert_eq!(escalated.result["generation"].as_u64(), Some(gen2));

    let still_v2 = tauri::async_runtime::block_on(ext_vm_run_command(
        stage.handle.clone(),
        "stage5-apply".to_owned(),
        "ping".to_owned(),
        None,
        None,
    ))
    .unwrap();
    assert_eq!(still_v2.value, json!("pong-v2"));
}

// ---- Test 4: Blood Scratch honest unavailable, settings guard, private 0o700 cache & sweep ----

#[test]
fn stage5_blood_scratch_unavailable_settings_guard_and_cache_security() {
    let (mut stage, vault_dir) = Stage::with_full_runtimes(silent());

    // 1. Desktop settings rejects shell metacharacters in `bloodToolchainPath` and persists clean
    //    paths in device-local `shell-state.json` (never in `.brulion/config.json`).
    let bad_save = desktop_save_settings(
        stage.handle.clone(),
        DesktopSettingsPatch {
            blood_toolchain_path: Some("/usr/bin/blood; rm -rf /".to_owned()),
            ..DesktopSettingsPatch::default()
        },
    );
    assert!(
        bad_save.is_err(),
        "shell metacharacters in bloodToolchainPath must be rejected"
    );

    let missing_bin = vault_dir
        .path()
        .join("definitely-missing-blood-compiler-bin")
        .to_string_lossy()
        .into_owned();
    let saved = desktop_save_settings(
        stage.handle.clone(),
        DesktopSettingsPatch {
            blood_toolchain_path: Some(missing_bin.clone()),
            ..DesktopSettingsPatch::default()
        },
    )
    .expect("save missing bloodToolchainPath");
    assert_eq!(saved.blood_toolchain_path, missing_bin);

    let fetched = desktop_get_settings(stage.handle.clone()).expect("get settings");
    assert_eq!(fetched.blood_toolchain_path, missing_bin);

    let vault_cfg = vault_dir.path().join(".brulion").join("config.json");
    if vault_cfg.exists() {
        let cfg_text = std::fs::read_to_string(&vault_cfg).unwrap();
        assert!(
            !cfg_text.contains("bloodToolchainPath"),
            "bloodToolchainPath must never be synced into .brulion/config.json"
        );
    }

    // 2. `ext_vm_blood_status`, `ext_vm_eval_console`, and IPC `eval` honestly report
    //    `blood_toolchain_unavailable` when `blood` is missing.
    let status = tauri::async_runtime::block_on(ext_vm_blood_status(stage.handle.clone()))
        .expect("blood status");
    assert!(!status.available);
    assert_eq!(
        status.error_code.as_deref(),
        Some("blood_toolchain_unavailable")
    );

    let console_res = tauri::async_runtime::block_on(ext_vm_eval_console(
        stage.handle.clone(),
        "brulion.today()".to_owned(),
        None,
        Some(false),
    ))
    .expect("eval console");
    assert!(!console_res.ok);
    assert_eq!(console_res.status, "blood_toolchain_unavailable");

    let ipc_eval = stage.call("eval", json!({ "code": "brulion.today()" }));
    assert!(ipc_eval.ok, "{} {}", ipc_eval.code, ipc_eval.message);
    assert_eq!(ipc_eval.result["ok"], false);
    assert_eq!(ipc_eval.result["status"], "blood_toolchain_unavailable");

    // 3. Stale scratch sweep removes dead-PID dirs and skips symlinks.
    let tmp_cache = tempfile::tempdir().unwrap();
    let scratch_root = tmp_cache.path().join("blood-scratch");
    std::fs::create_dir_all(&scratch_root).unwrap();
    let dead_dir = scratch_root.join("999999999-1");
    std::fs::create_dir_all(&dead_dir).unwrap();
    let live_dir = scratch_root.join(format!("{}-1", std::process::id()));
    std::fs::create_dir_all(&live_dir).unwrap();
    let victim_dir = tempfile::tempdir().unwrap();
    let victim_file = victim_dir.path().join("keep.txt");
    std::fs::write(&victim_file, "keep").unwrap();
    std::os::unix::fs::symlink(victim_dir.path(), scratch_root.join("999999998-1")).unwrap();

    sweep_stale_scratch_dirs(tmp_cache.path());
    assert!(
        !dead_dir.exists(),
        "dead PID scratch directory must be swept on startup"
    );
    assert!(
        live_dir.exists(),
        "current PID scratch directory must not be swept"
    );
    assert!(
        victim_file.exists(),
        "symlink target must never be deleted by stale sweep"
    );
}
