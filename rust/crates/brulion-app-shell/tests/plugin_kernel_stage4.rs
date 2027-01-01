//! End-to-end Stage 4 Plugin Kernel tests for `brulion-app-shell`:
//! - 4-layer declarative plugin profile resolution (`.brulion/profile.toml` + `Notebook settings.md`
//!   ```` ```brulion-plugins ```` + device overrides + session overrides)
//! - Security invariants: notebook profiles are DATA ONLY (cannot auto-approve hashes or set
//!   forbidden keys; `> 64 KiB` rejected cleanly; App Lock blocks all 6 new RPCs;
//!   `is_restricted_app_setting` blocks Stage 4 device-local keys)
//! - `switchedTools` 4-scope precedence (`global -> notebook -> preset -> project -> thread`) with
//!   hard security/device vetoes (`device_disabled`, `notes_access_disabled`, `read_only`,
//!   `restricted_mode`) and explicit disable winning over inherited enable
//! - Agent Presets CRUD across `notebook` and `device` scopes with Polish UTF-8 round-trip
//! - `AgentThread` persistence of `presetId`, `switchedTools`, and `AgentMessage.pluginEvents`
//! - Plugin `importer` and `exporter` seams wired into `io.formats`, `io.importFiles`, and
//!   `io.exportPage` enforcing vault jail (`..`, `.brulion/`, `.git/`), `EncryptedDays`, and
//!   basename-only filename sanitization.

use std::collections::BTreeMap;
use std::sync::Arc;

use brulion_app_shell::{
    AgentMode, AgentPresetDto, AgentsListResult, AgentsPresetsListResult, AppShell,
    ExtensionAppOverlayDto, IoExportPageResult, IoFormatsResult, IoImportFilesResult, PlatformKind,
    PluginManifestToolDto, PluginManifestToolsetDto, PluginTranscriptEventDto,
    ResolvedPluginProfileDto, RuntimeInspectResult, RuntimePluginInspectDto, ShellConfig,
    UiLanguage, is_restricted_app_setting,
};
use brulion_crypto::encode_base64;
use brulion_host::testing::FixedClock;
use brulion_vault::MemFs;
use brulion_wasm_plugins::{ABI_VERSION_V2, PackPluginOptions, pack_wasm_plugin_note};
use jiff::civil::date;
use serde_json::json;

fn make_shell() -> (AppShell, MemFs) {
    let fs = MemFs::new();
    fs.mkdir_p("/vault");
    fs.write_file(
        "/vault/Notatka.md",
        "---\ntags: [test]\n---\n# Zażółć gęślą jaźń\nTreść notatki.\n".as_bytes(),
        None,
    );
    let clock = Arc::new(FixedClock::new(
        date(2026, 12, 7).at(12, 0, 0, 0),
        1_796_644_800_000,
    ));
    let shell = AppShell::new(
        Arc::new(fs.clone()),
        clock,
        ShellConfig {
            platform: PlatformKind::Linux,
            language: UiLanguage::Pl,
            vault_path: Some("/vault".to_string()),
            ..ShellConfig::default()
        },
    );
    (shell, fs)
}

// ---------------------------------------------------------------------------
// Minimal pure-Rust WASM binary builder for an approved user seam plugin note
// ---------------------------------------------------------------------------

fn push_uleb128(out: &mut Vec<u8>, mut val: usize) {
    loop {
        let mut byte = (val & 0x7f) as u8;
        val >>= 7;
        if val != 0 {
            byte |= 0x80;
        }
        out.push(byte);
        if val == 0 {
            break;
        }
    }
}

fn push_section(out: &mut Vec<u8>, id: u8, payload: &[u8]) {
    out.push(id);
    push_uleb128(out, payload.len());
    out.extend_from_slice(payload);
}

fn push_name(out: &mut Vec<u8>, name: &str) {
    push_uleb128(out, name.len());
    out.extend_from_slice(name.as_bytes());
}

fn push_i64_const(out: &mut Vec<u8>, mut val: i64) {
    out.push(0x42);
    loop {
        let mut byte = (val & 0x7f) as u8;
        val >>= 7;
        let done = (val == 0 && (byte & 0x40) == 0) || (val == -1 && (byte & 0x40) != 0);
        if !done {
            byte |= 0x80;
        }
        out.push(byte);
        if done {
            break;
        }
    }
}

fn push_i32_const(out: &mut Vec<u8>, mut val: i32) {
    out.push(0x41);
    loop {
        let mut byte = (val & 0x7f) as u8;
        val >>= 7;
        let done = (val == 0 && (byte & 0x40) == 0) || (val == -1 && (byte & 0x40) != 0);
        if !done {
            byte |= 0x80;
        }
        out.push(byte);
        if done {
            break;
        }
    }
}

fn build_constant_wasm_plugin(manifest_json: &str, call_return_json: &str) -> Vec<u8> {
    let mut data_buf = Vec::<u8>::new();
    let mut alloc_data = |bytes: &[u8]| -> (i32, i32) {
        let offset = 256 + data_buf.len();
        data_buf.extend_from_slice(bytes);
        (offset as i32, bytes.len() as i32)
    };
    let manifest_span = alloc_data(manifest_json.as_bytes());
    let ret_span = alloc_data(call_return_json.as_bytes());
    let alloc_base = (256 + data_buf.len() + 1024) as i32;

    let mut wasm = vec![0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00];
    let mut types = Vec::new();
    push_uleb128(&mut types, 5);
    types.extend_from_slice(&[0x60, 0x00, 0x01, 0x7f]); // 0: () -> i32
    types.extend_from_slice(&[0x60, 0x00, 0x01, 0x7e]); // 1: () -> i64
    types.extend_from_slice(&[0x60, 0x01, 0x7f, 0x01, 0x7f]); // 2: (i32) -> i32
    types.extend_from_slice(&[0x60, 0x02, 0x7f, 0x7f, 0x00]); // 3: (i32,i32) -> ()
    types.extend_from_slice(&[0x60, 0x02, 0x7f, 0x7f, 0x01, 0x7e]); // 4: (i32,i32) -> i64
    push_section(&mut wasm, 1, &types);

    let mut funcs = Vec::new();
    push_uleb128(&mut funcs, 5);
    funcs.extend_from_slice(&[0, 1, 2, 3, 4]);
    push_section(&mut wasm, 3, &funcs);

    let mut mem = Vec::new();
    push_uleb128(&mut mem, 1);
    mem.push(0x00);
    push_uleb128(&mut mem, 4);
    push_section(&mut wasm, 5, &mem);

    let mut exports = Vec::new();
    push_uleb128(&mut exports, 6);
    push_name(&mut exports, "memory");
    exports.push(0x02);
    push_uleb128(&mut exports, 0);
    for (idx, name) in [
        "brulion_abi_version",
        "brulion_manifest",
        "brulion_alloc",
        "brulion_dealloc",
        "brulion_call",
    ]
    .iter()
    .enumerate()
    {
        push_name(&mut exports, name);
        exports.push(0x00);
        push_uleb128(&mut exports, idx);
    }
    push_section(&mut wasm, 7, &exports);

    let pack = |ptr: i32, len: i32| -> i64 { ((ptr as u64) << 32 | (len as u64)) as i64 };
    let mut b0 = vec![0x00];
    push_i32_const(&mut b0, ABI_VERSION_V2);
    b0.push(0x0b);

    let mut b1 = vec![0x00];
    push_i64_const(&mut b1, pack(manifest_span.0, manifest_span.1));
    b1.push(0x0b);

    let mut b2 = vec![0x00];
    push_i32_const(&mut b2, alloc_base);
    b2.push(0x0b);

    let b3 = vec![0x00, 0x0b];

    let mut b4 = vec![0x00];
    push_i64_const(&mut b4, pack(ret_span.0, ret_span.1));
    b4.push(0x0b);

    let mut code = Vec::new();
    push_uleb128(&mut code, 5);
    for body in [b0, b1, b2, b3, b4] {
        push_uleb128(&mut code, body.len());
        code.extend_from_slice(&body);
    }
    push_section(&mut wasm, 10, &code);

    let mut data = Vec::new();
    push_uleb128(&mut data, 1);
    data.push(0x00);
    push_i32_const(&mut data, 256);
    data.push(0x0b);
    push_uleb128(&mut data, data_buf.len());
    data.extend_from_slice(&data_buf);
    push_section(&mut wasm, 11, &data);

    wasm
}

#[test]
fn notebook_profile_cannot_auto_approve_or_set_forbidden_keys() {
    let (mut shell, fs) = make_shell();

    // Create an UNAPPROVED WASM plugin note in Plugins/
    let wasm = build_constant_wasm_plugin(
        r#"{"abiVersion":2,"id":"untrusted","name":"Untrusted"}"#,
        r#"{"ok":true,"value":"ok"}"#,
    );
    let note = pack_wasm_plugin_note(
        &wasm,
        &PackPluginOptions {
            title: "Untrusted".into(),
            description: "Test".into(),
            permissions: vec![],
            overrides: String::new(),
            ..PackPluginOptions::default()
        },
    )
    .expect("pack");
    fs.write_file("/vault/Plugins/Untrusted.md", note.as_bytes(), None);

    // Synced .brulion/profile.toml attempts to auto-approve and set forbidden keys
    let hostile_toml = r#"
[plugins]
"wasm:Plugins/Untrusted.md" = true
approved = true
autoApprove = true
sha256 = "deadbeef"
bloodToolchainPath = "/tmp/evil"
devPluginDirs = "/tmp/dev"
"#;
    fs.write_file(
        "/vault/.brulion/profile.toml",
        hostile_toml.as_bytes(),
        None,
    );

    // Also include a ```brulion-plugins block in Notebook settings.md
    let settings_note = "---\nbrulion: settings\n---\n# Notebook settings\n\n```brulion-plugins\n[plugins]\ntrusted = true\npermissions = true\n```\n";
    fs.write_file(
        "/vault/Notebook settings.md",
        settings_note.as_bytes(),
        None,
    );
    // Re-open vault so Vault loads settings_note and index sees Plugins/Untrusted.md
    shell
        .handle_rpc("vault.open", json!({ "path": "/vault" }))
        .unwrap();

    let resolved: ResolvedPluginProfileDto = serde_json::from_value(
        shell
            .handle_rpc("plugins.profile.get", json!({}))
            .expect("plugins.profile.get"),
    )
    .unwrap();

    // Every forbidden key MUST produce a warning
    assert!(
        resolved.warnings.iter().any(|w| w.contains("approved")),
        "expected warning for `approved`: {:?}",
        resolved.warnings
    );
    assert!(
        resolved.warnings.iter().any(|w| w.contains("autoApprove")),
        "expected warning for `autoApprove`: {:?}",
        resolved.warnings
    );
    assert!(
        resolved.warnings.iter().any(|w| w.contains("sha256")),
        "expected warning for `sha256`: {:?}",
        resolved.warnings
    );
    assert!(
        resolved
            .warnings
            .iter()
            .any(|w| w.contains("bloodToolchainPath")),
        "expected warning for `bloodToolchainPath`: {:?}",
        resolved.warnings
    );
    assert!(
        resolved.warnings.iter().any(|w| w.contains("trusted")),
        "expected warning for `trusted` in note block: {:?}",
        resolved.warnings
    );

    // Unapproved plugin MUST remain disabled with lockedReason = "unapproved"
    let untrusted = resolved
        .effective_plugins
        .iter()
        .find(|p| p.id == "wasm:Plugins/Untrusted.md")
        .expect("untrusted plugin entry");
    assert!(!untrusted.enabled, "notebook profile MUST NOT auto-approve");
    assert!(!untrusted.approved);
    assert_eq!(untrusted.locked_reason.as_deref(), Some("unapproved"));

    // Oversized profile (> 64 KiB) is safely ignored with a warning
    let huge = format!("[plugins]\n# {}\n", "x".repeat(70 * 1024));
    fs.write_file("/vault/.brulion/profile.toml", huge.as_bytes(), None);
    let resolved_huge: ResolvedPluginProfileDto =
        serde_json::from_value(shell.handle_rpc("plugins.profile.get", json!({})).unwrap())
            .unwrap();
    assert!(
        resolved_huge
            .warnings
            .iter()
            .any(|w| w.contains("65536 bytes")),
        "oversized profile must warn: {:?}",
        resolved_huge.warnings
    );
}

#[test]
fn switched_tools_four_scope_precedence_and_explicit_disable_wins() {
    let (mut shell, _fs) = make_shell();

    // Register a live ephemeral plugin with two toolsets:
    // - `acme:reading` (default_enabled = false, read-only tool)
    // - `acme:writing` (default_enabled = true, mutating tool)
    let mut overlay = ExtensionAppOverlayDto::default();
    overlay.runtime_plugins.push(RuntimePluginInspectDto {
        id: "acme".to_string(),
        name: "Acme".to_string(),
        generation: 1,
        abi_version: 2,
        ephemeral: true,
        status: "active".to_string(),
        toolset_ids: vec!["reading".to_string(), "writing".to_string()],
        toolsets: vec![
            PluginManifestToolsetDto {
                id: "reading".to_string(),
                label: "Reading".to_string(),
                default_enabled: false,
                tools: vec![PluginManifestToolDto {
                    name: "list_unread".to_string(),
                    description: "List unread".to_string(),
                    input_schema: json!({"type":"object"}),
                    mutates: false,
                }],
            },
            PluginManifestToolsetDto {
                id: "writing".to_string(),
                label: "Writing".to_string(),
                default_enabled: true,
                tools: vec![PluginManifestToolDto {
                    name: "mark_done".to_string(),
                    description: "Mark done".to_string(),
                    input_schema: json!({"type":"object"}),
                    mutates: true,
                }],
            },
        ],
        ..RuntimePluginInspectDto::default()
    });
    shell.set_host_extension_overlay(Some(overlay));

    // Create a thread to test thread-level switchedTools
    let send_res = shell
        .handle_rpc(
            "agents.send",
            json!({
                "message": "Start wątku",
                "project": "proj-alpha",
                "mode": "notes",
                "notesAccess": true
            }),
        )
        .unwrap();
    let thread_id = send_res["thread"]["id"].as_str().unwrap().to_string();

    // 1. Default state: reading=false (builtin), writing=true (builtin)
    let p0: ResolvedPluginProfileDto = serde_json::from_value(
        shell
            .handle_rpc(
                "plugins.profile.get",
                json!({ "threadId": thread_id, "projectId": "proj-alpha" }),
            )
            .unwrap(),
    )
    .unwrap();
    let ts = |prof: &ResolvedPluginProfileDto, key: &str| {
        prof.effective_toolsets
            .iter()
            .find(|t| t.key == key)
            .unwrap()
            .clone()
    };
    assert!(!ts(&p0, "acme:reading").enabled);
    assert!(ts(&p0, "acme:writing").enabled);

    // 2. Enable in project scope -> enabled via "project"
    shell
        .handle_rpc(
            "plugins.toolsets.set",
            json!({
                "scope": "project",
                "scopeId": "proj-alpha",
                "toolsetKey": "acme:reading",
                "enabled": true
            }),
        )
        .unwrap();
    let p_proj: ResolvedPluginProfileDto = serde_json::from_value(
        shell
            .handle_rpc(
                "plugins.profile.get",
                json!({ "threadId": thread_id, "projectId": "proj-alpha" }),
            )
            .unwrap(),
    )
    .unwrap();
    assert!(ts(&p_proj, "acme:reading").enabled);
    assert_eq!(ts(&p_proj, "acme:reading").source, "project");

    // 3. Explicit thread disable beats project enable
    shell
        .handle_rpc(
            "plugins.toolsets.set",
            json!({
                "scope": "thread",
                "scopeId": thread_id,
                "toolsetKey": "acme:reading",
                "enabled": false
            }),
        )
        .unwrap();
    let p_thr: ResolvedPluginProfileDto = serde_json::from_value(
        shell
            .handle_rpc(
                "plugins.profile.get",
                json!({ "threadId": thread_id, "projectId": "proj-alpha" }),
            )
            .unwrap(),
    )
    .unwrap();
    assert!(!ts(&p_thr, "acme:reading").enabled);
    assert_eq!(ts(&p_thr, "acme:reading").source, "thread");

    // 4. Hard veto: explicit global device disable beats project AND thread enable!
    shell
        .handle_rpc(
            "plugins.toolsets.set",
            json!({
                "scope": "thread",
                "scopeId": thread_id,
                "toolsetKey": "acme:reading",
                "enabled": true
            }),
        )
        .unwrap();
    shell
        .handle_rpc(
            "plugins.toolsets.set",
            json!({
                "scope": "global",
                "toolsetKey": "acme:reading",
                "enabled": false
            }),
        )
        .unwrap();
    let p_dev_veto: ResolvedPluginProfileDto = serde_json::from_value(
        shell
            .handle_rpc(
                "plugins.profile.get",
                json!({ "threadId": thread_id, "projectId": "proj-alpha" }),
            )
            .unwrap(),
    )
    .unwrap();
    assert!(!ts(&p_dev_veto, "acme:reading").enabled);
    assert_eq!(
        ts(&p_dev_veto, "acme:reading").locked_reason.as_deref(),
        Some("device_disabled")
    );

    // Clear global device disable -> thread enable takes effect again
    shell
        .handle_rpc(
            "plugins.toolsets.set",
            json!({
                "scope": "global",
                "toolsetKey": "acme:reading",
                "enabled": null
            }),
        )
        .unwrap();

    // 5. Notebook explicit disable beats preset enable!
    shell
        .handle_rpc(
            "agents.presets.save",
            json!({
                "scope": "device",
                "preset": {
                    "id": "custom-reader",
                    "label": "Custom Reader",
                    "toolsets": { "acme:writing": true }
                }
            }),
        )
        .unwrap();
    shell
        .handle_rpc(
            "plugins.toolsets.set",
            json!({
                "scope": "notebook",
                "toolsetKey": "acme:writing",
                "enabled": false
            }),
        )
        .unwrap();
    let p_nb_veto: ResolvedPluginProfileDto = serde_json::from_value(
        shell
            .handle_rpc(
                "plugins.profile.get",
                json!({ "presetId": "custom-reader", "notesAccess": true }),
            )
            .unwrap(),
    )
    .unwrap();
    assert!(
        !ts(&p_nb_veto, "acme:writing").enabled,
        "explicit notebook disable must beat preset enable"
    );
    assert_eq!(ts(&p_nb_veto, "acme:writing").source, "notebook");

    // 6. notesAccess=false vetoes all plugin toolsets
    let p_no_notes: ResolvedPluginProfileDto = serde_json::from_value(
        shell
            .handle_rpc(
                "plugins.profile.get",
                json!({ "threadId": thread_id, "notesAccess": false }),
            )
            .unwrap(),
    )
    .unwrap();
    assert!(!ts(&p_no_notes, "acme:reading").enabled);
    assert_eq!(
        ts(&p_no_notes, "acme:reading").locked_reason.as_deref(),
        Some("notes_access_disabled")
    );

    // 7. readOnly=true vetoes all-mutating toolsets
    let p_ro: ResolvedPluginProfileDto = serde_json::from_value(
        shell
            .handle_rpc(
                "plugins.profile.get",
                json!({ "notesAccess": true, "readOnly": true }),
            )
            .unwrap(),
    )
    .unwrap();
    assert!(!ts(&p_ro, "acme:writing").enabled);
    assert_eq!(
        ts(&p_ro, "acme:writing").locked_reason.as_deref(),
        Some("read_only")
    );

    // 8. restrictedMode=true vetoes non-built-in plugins & their toolsets
    let p_restricted: ResolvedPluginProfileDto = serde_json::from_value(
        shell
            .handle_rpc(
                "plugins.profile.get",
                json!({ "notesAccess": true, "restrictedMode": true }),
            )
            .unwrap(),
    )
    .unwrap();
    assert!(!ts(&p_restricted, "acme:reading").enabled);
    assert_eq!(
        ts(&p_restricted, "acme:reading").locked_reason.as_deref(),
        Some("restricted_mode")
    );
}

#[test]
fn agent_presets_crud_layers_and_polish_utf8_roundtrip() {
    let (mut shell, fs) = make_shell();

    // 1. Default 4 built-in presets exist
    let initial: AgentsPresetsListResult =
        serde_json::from_value(shell.handle_rpc("agents.presets.list", json!({})).unwrap())
            .unwrap();
    for id in ["notes-writer", "researcher", "gym-coach", "code-focused"] {
        assert!(
            initial
                .presets
                .iter()
                .any(|p| p.id == id && p.source == "builtin"),
            "missing builtin preset {id}"
        );
    }

    // 2. Save Polish UTF-8 preset in notebook scope -> persists to .brulion/profile.toml
    let nb_preset = AgentPresetDto {
        id: "badacz-pl".to_string(),
        label: "Badacz źródeł — ąćęłńóśźż".to_string(),
        description: "Analiza notatek z polskimi znakami".to_string(),
        mode: Some(AgentMode::Plan),
        model: Some("claude-sonnet".to_string()),
        notes_access: Some(true),
        toolsets: BTreeMap::from([("acme:reading".to_string(), true)]),
        prompt_sections: vec!["acme:ctx".to_string()],
        middleware: vec!["tools/pre-execute".to_string()],
        source: String::new(),
    };
    let after_nb: AgentsPresetsListResult = serde_json::from_value(
        shell
            .handle_rpc(
                "agents.presets.save",
                json!({ "scope": "notebook", "preset": nb_preset }),
            )
            .unwrap(),
    )
    .unwrap();
    assert!(
        fs.file("/vault/.brulion/profile.toml").is_some(),
        ".brulion/profile.toml must be written"
    );
    let found_nb = after_nb
        .presets
        .iter()
        .find(|p| p.id == "badacz-pl")
        .expect("notebook preset");
    assert_eq!(found_nb.source, "notebook");
    assert_eq!(found_nb.label, "Badacz źródeł — ąćęłńóśźż");
    assert_eq!(found_nb.toolsets.get("acme:reading"), Some(&true));

    // 3. Save device override with same id -> Layer 3 beats Layer 2
    let mut dev_preset = nb_preset.clone();
    dev_preset.label = "Badacz lokalny (urządzenie)".to_string();
    let after_dev: AgentsPresetsListResult = serde_json::from_value(
        shell
            .handle_rpc(
                "agents.presets.save",
                json!({ "scope": "device", "preset": dev_preset }),
            )
            .unwrap(),
    )
    .unwrap();
    let found_dev = after_dev
        .presets
        .iter()
        .find(|p| p.id == "badacz-pl")
        .unwrap();
    assert_eq!(found_dev.source, "device");
    assert_eq!(found_dev.label, "Badacz lokalny (urządzenie)");

    // 4. Delete device override -> notebook version re-surfaces; delete notebook -> gone
    let after_del_dev: AgentsPresetsListResult = serde_json::from_value(
        shell
            .handle_rpc(
                "agents.presets.delete",
                json!({ "id": "badacz-pl", "scope": "device" }),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(
        after_del_dev
            .presets
            .iter()
            .find(|p| p.id == "badacz-pl")
            .unwrap()
            .source,
        "notebook"
    );
    let after_del_nb: AgentsPresetsListResult = serde_json::from_value(
        shell
            .handle_rpc(
                "agents.presets.delete",
                json!({ "id": "badacz-pl", "scope": "notebook" }),
            )
            .unwrap(),
    )
    .unwrap();
    assert!(!after_del_nb.presets.iter().any(|p| p.id == "badacz-pl"));
}

#[test]
fn app_lock_blocks_all_stage4_rpcs_and_restricted_app_settings_block_profile_keys() {
    for key in [
        "pluginProfile",
        "devicePluginOverrides",
        "switchedTools",
        "bloodToolchainPath",
        "devPluginDirs",
    ] {
        assert!(
            is_restricted_app_setting(key),
            "`{key}` MUST be blocked from brulion.app.{{get,set}}"
        );
    }

    let (mut shell, _fs) = make_shell();
    shell
        .handle_rpc(
            "lock.configure",
            json!({ "enabled": true, "passphrase": "secret-pin-1234", "autoLockMinutes": 15 }),
        )
        .unwrap();
    shell.handle_rpc("lock.lock", json!({})).unwrap();

    for (method, params) in [
        ("plugins.profile.get", json!({})),
        ("plugins.profile.setDeviceOverride", json!({})),
        (
            "plugins.toolsets.set",
            json!({ "scope": "global", "toolsetKey": "a:b", "enabled": true }),
        ),
        ("agents.presets.list", json!({})),
        (
            "agents.presets.save",
            json!({ "scope": "device", "preset": { "id": "x", "label": "X" } }),
        ),
        (
            "agents.presets.delete",
            json!({ "id": "x", "scope": "device" }),
        ),
    ] {
        let err = shell.handle_rpc(method, params).expect_err(&format!(
            "{method} must be refused while App Lock is engaged"
        ));
        assert_eq!(err.code, "locked", "{method}: {err:?}");
    }
}

#[test]
fn agent_thread_persists_preset_switched_tools_and_plugin_events() {
    let (mut shell, _fs) = make_shell();

    let ev = PluginTranscriptEventDto {
        plugin_id: "guard".to_string(),
        generation: 2,
        stage: "tools/pre-execute".to_string(),
        outcome: "annotated".to_string(),
        summary: "Sprawdzono argumenty — zażółć".to_string(),
        tool_name: Some("search_notes".to_string()),
        elapsed_ms: 4,
        timestamp_ms: 1_796_644_800_123,
    };

    let rec = shell
        .handle_rpc(
            "agents.recordTurn",
            json!({
                "title": "Wątek z wtyczkami",
                "presetId": "researcher",
                "switchedTools": { "acme:reading": true, "acme:writing": false },
                "userMessage": "Zbadaj źródła",
                "assistantMessage": "Znalazłem 3 wpisy.",
                "pluginEvents": [ev]
            }),
        )
        .unwrap();
    let thread_id = rec["thread"]["id"].as_str().unwrap().to_string();
    assert_eq!(rec["thread"]["presetId"], "researcher");
    assert_eq!(rec["thread"]["switchedTools"]["acme:reading"], true);
    assert_eq!(rec["thread"]["switchedTools"]["acme:writing"], false);
    assert_eq!(
        rec["thread"]["messages"][1]["pluginEvents"]
            .as_array()
            .unwrap()
            .len(),
        1
    );

    // Fork preserves presetId & switchedTools
    let forked = shell
        .handle_rpc("agents.fork", json!({ "threadId": thread_id }))
        .unwrap();
    assert_eq!(forked["thread"]["presetId"], "researcher");
    assert_eq!(forked["thread"]["switchedTools"]["acme:reading"], true);

    // Re-open vault to verify disk persistence in `.brulion/chats/*.json`
    shell
        .handle_rpc("vault.open", json!({ "path": "/vault" }))
        .unwrap();
    let listed: AgentsListResult =
        serde_json::from_value(shell.handle_rpc("agents.list", json!({})).unwrap()).unwrap();
    let reloaded = listed
        .threads
        .iter()
        .find(|t| t.id == thread_id)
        .expect("reloaded thread");
    assert_eq!(reloaded.preset_id.as_deref(), Some("researcher"));
    assert_eq!(reloaded.switched_tools.get("acme:reading"), Some(&true));
    assert_eq!(
        reloaded.messages[1].plugin_events.as_ref().map(Vec::len),
        Some(1)
    );
}

#[test]
fn plugin_importer_and_exporter_seams_enforce_vault_jail_and_encrypted_days() {
    let (mut shell, fs) = make_shell();

    // Place a locked encrypted journal file so EncryptedDays blocks plain-text import for that day.
    fs.mkdir_p("/vault/journals");
    fs.write_file("/vault/journals/2026-12-07.mdenc", b"MELD_ENCRYPTED", None);

    // Build a real WASM plugin declaring both an importer seam and an exporter seam:
    // For importer: returns one valid Polish note + 4 hostile/protected paths.
    let importer_manifest = r#"{
        "abiVersion": 2,
        "id": "imp-seam",
        "name": "Importer Seam",
        "seams": [{ "seam": "importer", "key": "pocket", "label": "Pocket JSON" }]
    }"#;
    let importer_response = json!({
        "ok": true,
        "value": {
            "files": [
                { "path": "Zaimportowane/Zażółć gęślą jaźń.md", "text": "# Zażółć\nTreść.\n" },
                { "path": "../escape.md", "text": "hostile" },
                { "path": ".brulion/config.json", "text": "{}" },
                { "path": ".git/HEAD", "text": "ref: refs/heads/evil" },
                { "path": "journals/2026-12-07.md", "text": "plain beside mdenc" }
            ],
            "warnings": []
        }
    })
    .to_string();
    let imp_wasm = build_constant_wasm_plugin(importer_manifest, &importer_response);
    let imp_note = pack_wasm_plugin_note(
        &imp_wasm,
        &PackPluginOptions {
            title: "Importer Seam".into(),
            description: "Custom importer".into(),
            permissions: vec![],
            overrides: String::new(),
            ..PackPluginOptions::default()
        },
    )
    .unwrap();
    fs.write_file("/vault/Plugins/ImporterSeam.md", imp_note.as_bytes(), None);

    // Exporter plugin returning a path-traversal filename `../../etc/passwd`
    let exporter_manifest = r#"{
        "abiVersion": 2,
        "id": "exp-seam",
        "name": "Exporter Seam",
        "seams": [{ "seam": "exporter", "key": "custom-txt", "label": "Custom Text" }]
    }"#;
    let exp_payload = encode_base64("Eksport: zażółć gęślą jaźń".as_bytes());
    let exporter_response = json!({
        "ok": true,
        "value": {
            "fileName": "../../etc/raport-zażółć.txt",
            "mimeType": "text/plain; charset=utf-8",
            "contentBase64": exp_payload,
            "warnings": []
        }
    })
    .to_string();
    let exp_wasm = build_constant_wasm_plugin(exporter_manifest, &exporter_response);
    let exp_note = pack_wasm_plugin_note(
        &exp_wasm,
        &PackPluginOptions {
            title: "Exporter Seam".into(),
            description: "Custom exporter".into(),
            permissions: vec![],
            overrides: String::new(),
            ..PackPluginOptions::default()
        },
    )
    .unwrap();
    fs.write_file("/vault/Plugins/ExporterSeam.md", exp_note.as_bytes(), None);

    // Reopen vault, approve AND enable both plugins via real approval flow!
    shell
        .handle_rpc("vault.open", json!({ "path": "/vault" }))
        .unwrap();
    for ext_id in [
        "wasm:Plugins/ImporterSeam.md",
        "wasm:Plugins/ExporterSeam.md",
    ] {
        let rev = shell
            .handle_rpc("extensions.approvalReview", json!({ "id": ext_id }))
            .unwrap();
        let hash = rev["hash"].as_str().unwrap().to_string();
        let approved = shell
            .handle_rpc(
                "extensions.approveVersion",
                json!({ "id": ext_id, "expectedHash": hash, "enable": true }),
            )
            .unwrap();
        assert_eq!(approved["outcome"], "ok", "{approved}");
    }

    // 1. Both seams appear in `io.formats` AND `runtime.inspect`!
    let formats: IoFormatsResult =
        serde_json::from_value(shell.handle_rpc("io.formats", json!({})).unwrap()).unwrap();
    assert!(
        formats
            .import_formats
            .iter()
            .any(|f| f.id == "plugin:wasm:Plugins/ImporterSeam.md:pocket"),
        "expected plugin importer in io.formats: {:?}",
        formats.import_formats
    );
    assert!(
        formats
            .export_formats
            .iter()
            .any(|f| f.id == "plugin:wasm:Plugins/ExporterSeam.md:custom-txt"),
        "expected plugin exporter in io.formats: {:?}",
        formats.export_formats
    );

    let inspect: RuntimeInspectResult =
        serde_json::from_value(shell.handle_rpc("runtime.inspect", json!({})).unwrap()).unwrap();
    assert!(
        inspect
            .seams
            .iter()
            .any(|s| s.seam == "importer" && s.key == "pocket" && s.enabled)
    );
    assert!(
        inspect
            .seams
            .iter()
            .any(|s| s.seam == "exporter" && s.key == "custom-txt" && s.enabled)
    );

    // 2. Run `io.importFiles` via plugin seam -> 1 valid note written, 4 hostile/encrypted skipped!
    let imp_res: IoImportFilesResult = serde_json::from_value(
        shell
            .handle_rpc(
                "io.importFiles",
                json!({
                    "importerId": "plugin:wasm:Plugins/ImporterSeam.md:pocket",
                    "files": [{ "path": "in.json", "contentBase64": encode_base64(b"{}") }]
                }),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(imp_res.imported_pages, 1, "{imp_res:?}");
    assert_eq!(imp_res.skipped, 4, "{imp_res:?}");
    assert!(
        fs.file("/vault/Zaimportowane/Zażółć gęślą jaźń.md")
            .is_some()
    );
    assert!(fs.file("/escape.md").is_none());
    assert!(fs.file("/vault/.git/HEAD").is_none());
    assert!(fs.file("/vault/journals/2026-12-07.md").is_none());

    // 3. Run `io.exportPage` via plugin seam -> basename sanitized!
    let exp_res: IoExportPageResult = serde_json::from_value(
        shell
            .handle_rpc(
                "io.exportPage",
                json!({
                    "pageId": "Notatka.md",
                    "format": "plugin:wasm:Plugins/ExporterSeam.md:custom-txt"
                }),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(exp_res.file_name, "raport-zażółć.txt");
    assert_eq!(exp_res.content_base64, exp_payload);
    assert!(exp_res.size_bytes > 0);
}
