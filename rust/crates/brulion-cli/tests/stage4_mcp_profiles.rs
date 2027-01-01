//! Fail-first Stage 4 integration tests for `brulion-cli` & MCP:
//! - `wasm profile`, `wasm toolset`, `wasm seams`, `wasm presets`
//! - 4-layer declarative profile resolution (built-in -> `.brulion/profile.toml` + ` ```brulion-plugins `
//!   as data only -> device store -> session/thread overrides) with explicit disable winning
//! - Dynamic MCP plugin tools (`brulion_plugin_<plugin>_<tool>`) honoring `read_only`,
//!   `allow_destructive`, `no_notes`, `remote`, device-local SHA-256 approval, and CLI
//!   `mcp --preset` / repeatable `--toolset <key>=on|off`
//! - `McpDispatcher::call_tool` routing built-in & plugin tools through fail-closed
//!   `tools/pre-execute` (deny & trap -> `isError: true`, zero vault writes) and fail-open
//!   `tools/post-execute` (trap -> warning, call still succeeds)
//! - `brulion-cli import` / `export` `plugin:<id>:<key>` seams enforcing vault jail, basename-only
//!   export filenames, `--dry-run`, approval checks, and Polish UTF-8 (`ąćęłńóśźż`).

use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use brulion_app_shell::approval_fingerprint_bytes;
use brulion_cli::mcp::{McpDispatcher, McpPolicy, handle_line};
use brulion_cli::{Context, Streams, run};
use brulion_crypto::encode_base64;
use brulion_qtjson::{JsonFormat, Object, Value, parse, to_json};
use brulion_wasm_plugins::{ABI_VERSION_V2, PackPluginOptions, pack_wasm_plugin_note};
use serde_json::json;

static COUNTER: AtomicU64 = AtomicU64::new(0);

struct TempVault {
    dir: PathBuf,
    state_dir: PathBuf,
}

impl TempVault {
    fn new(tag: &str) -> Self {
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let base = std::env::temp_dir().join(format!(
            "brulion-cli-stage4-{tag}-{}-{n}",
            std::process::id()
        ));
        let dir = base.join("vault");
        let state_dir = base.join("state");
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&dir).expect("create temp vault dir");
        std::fs::create_dir_all(&state_dir).expect("create temp state dir");
        std::fs::write(
            dir.join("Notatka.md"),
            "---\ntags: [praca]\n---\n# Zażółć gęślą jaźń\nTreść notatki.\n",
        )
        .expect("seed note");
        Self { dir, state_dir }
    }

    fn path_str(&self) -> String {
        self.dir.to_string_lossy().into_owned()
    }

    fn state_str(&self) -> String {
        self.state_dir.to_string_lossy().into_owned()
    }

    fn write_file(&self, rel: &str, content: &[u8]) {
        let full = self.dir.join(rel);
        if let Some(parent) = full.parent() {
            std::fs::create_dir_all(parent).expect("mkdir parent");
        }
        std::fs::write(full, content).expect("write vault file");
    }

    /// Writes a packed WASM plugin note under `Plugins/<title>.md` and optionally approves it in
    /// device-local `.brulion/ext-approvals.json`.
    fn install_wasm_plugin(
        &self,
        title: &str,
        wasm: &[u8],
        permissions: Vec<String>,
        approve: bool,
        enable_in_config: bool,
    ) -> String {
        let rel = format!("Plugins/{title}.md");
        let note = pack_wasm_plugin_note(
            wasm,
            &PackPluginOptions {
                title: title.to_owned(),
                description: format!("Stage 4 test plugin {title}"),
                permissions,
                overrides: String::new(),
                ..PackPluginOptions::default()
            },
        )
        .expect("pack wasm plugin note");
        self.write_file(&rel, note.as_bytes());
        let canonical_id = format!("wasm:{rel}");

        if approve {
            let digest = approval_fingerprint_bytes(&note, None);
            let approvals_path = self.dir.join(".brulion/ext-approvals.json");
            let mut root: serde_json::Value = std::fs::read(&approvals_path)
                .ok()
                .and_then(|b| serde_json::from_slice(&b).ok())
                .unwrap_or_else(|| json!({ "approvals": {} }));
            let map = root["approvals"].as_object_mut().expect("approvals object");
            let snap = json!({
                "hash": digest,
                "source": note,
                "permissions": [],
                "approvedAtMs": 1_796_644_800_000_i64
            });
            map.insert(rel.clone(), snap.clone());
            map.insert(canonical_id.clone(), snap);
            self.write_file(
                ".brulion/ext-approvals.json",
                serde_json::to_string_pretty(&root).unwrap().as_bytes(),
            );
        }

        if enable_in_config {
            let cfg_path = self.dir.join(".brulion/config.json");
            let mut cfg: serde_json::Value = std::fs::read(&cfg_path)
                .ok()
                .and_then(|b| serde_json::from_slice(&b).ok())
                .unwrap_or_else(|| json!({}));
            let arr = cfg
                .as_object_mut()
                .unwrap()
                .entry("enabledExtensions")
                .or_insert_with(|| json!([]))
                .as_array_mut()
                .unwrap();
            if !arr.iter().any(|v| v.as_str() == Some(&canonical_id)) {
                arr.push(json!(canonical_id));
            }
            self.write_file(
                ".brulion/config.json",
                serde_json::to_string_pretty(&cfg).unwrap().as_bytes(),
            );
        }

        canonical_id
    }
}

impl Drop for TempVault {
    fn drop(&mut self) {
        if let Some(parent) = self.dir.parent() {
            let _ = std::fs::remove_dir_all(parent);
        }
    }
}

fn run_cli(vault: &TempVault, words: &[&str]) -> (i32, Object) {
    let mut argv = vec![
        "brulion-cli".to_owned(),
        "--vault".to_owned(),
        vault.path_str(),
        "--state-dir".to_owned(),
        vault.state_str(),
        "--lang".to_owned(),
        "pl".to_owned(),
        "--now".to_owned(),
        "2026-12-31 12:00".to_owned(),
    ];
    argv.extend(words.iter().map(|w| (*w).to_owned()));

    let ctx = Context::new().with_environment(Box::new(|_| None));
    let mut input = Cursor::new(Vec::<u8>::new());
    let mut out = Vec::<u8>::new();
    let mut err = Vec::<u8>::new();
    let code = {
        let mut streams = Streams {
            stdin: &mut input,
            stdout: &mut out,
            stderr: &mut err,
            stdout_is_terminal: false,
            stderr_is_terminal: false,
        };
        run(&argv, ctx, &mut streams)
    };
    let text = String::from_utf8(out).expect("UTF-8 stdout");
    let json = match parse(text.as_bytes()) {
        Ok(Value::Object(o)) => o,
        other => panic!("expected JSON object, got {other:?}: {text}"),
    };
    (code, json)
}

fn run_mcp_stdio(vault: &TempVault, extra_args: &[&str], lines: &[&str]) -> (i32, Vec<Object>) {
    let mut argv = vec![
        "brulion-cli".to_owned(),
        "--compact".to_owned(),
        "--vault".to_owned(),
        vault.path_str(),
        "--state-dir".to_owned(),
        vault.state_str(),
        "mcp".to_owned(),
    ];
    argv.extend(extra_args.iter().map(|w| (*w).to_owned()));
    let payload = format!("{}\n", lines.join("\n"));
    let ctx = Context::new().with_environment(Box::new(|_| None));
    let mut input = Cursor::new(payload.into_bytes());
    let mut out = Vec::<u8>::new();
    let mut err = Vec::<u8>::new();
    let code = {
        let mut streams = Streams {
            stdin: &mut input,
            stdout: &mut out,
            stderr: &mut err,
            stdout_is_terminal: false,
            stderr_is_terminal: false,
        };
        run(&argv, ctx, &mut streams)
    };
    let text = String::from_utf8(out).expect("UTF-8 stdout");
    let mut answers = Vec::new();
    for line in text.lines() {
        if line.trim().is_empty() {
            continue;
        }
        match parse(line.as_bytes()) {
            Ok(Value::Object(o)) => answers.push(o),
            other => panic!("expected JSON line, got {other:?}: {line}"),
        }
    }
    (code, answers)
}

fn make_ctx(vault: &TempVault) -> Context {
    let mut ctx = Context::new().with_environment(Box::new(|_| None));
    ctx.globals.vault = vault.path_str();
    ctx.globals.state_dir = vault.state_str();
    ctx.globals.lang = "pl".to_owned();
    ctx.globals.now = "2026-12-31 12:00".to_owned();
    ctx
}

fn mcp_ask(dispatcher: &mut McpDispatcher<'_>, policy: &McpPolicy, req: &str) -> Object {
    handle_line(dispatcher, policy, req.as_bytes()).expect("MCP response")
}

// ---------------------------------------------------------------------------
// Minimal pure-Rust WASM binary builder for ABI v2 Stage 4 guest fixtures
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

enum GuestCallMode<'a> {
    ReturnJson(&'a str),
    Trap,
}

fn build_wasm_guest(manifest_json: &str, mode: GuestCallMode<'_>) -> Vec<u8> {
    let mut data_buf = Vec::<u8>::new();
    let mut alloc_data = |bytes: &[u8]| -> (i32, i32) {
        let offset = 256 + data_buf.len();
        data_buf.extend_from_slice(bytes);
        (offset as i32, bytes.len() as i32)
    };
    let manifest_span = alloc_data(manifest_json.as_bytes());
    let ret_span = match mode {
        GuestCallMode::ReturnJson(s) => Some(alloc_data(s.as_bytes())),
        GuestCallMode::Trap => None,
    };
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
    match ret_span {
        Some((ptr, len)) => push_i64_const(&mut b4, pack(ptr, len)),
        None => b4.push(0x00), // unreachable trap
    }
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

// ---------------------------------------------------------------------------
// 1. wasm profile / seams / presets + notebook DATA-ONLY security invariant
// ---------------------------------------------------------------------------

#[test]
fn wasm_profile_seams_presets_and_notebook_security_invariants() {
    let vault = TempVault::new("profile");

    // Install an UNAPPROVED plugin note with a toolset and seam.
    let unapproved_manifest = json!({
        "abiVersion": 2,
        "id": "unapproved_demo",
        "name": "Niezatwierdzona wtyczka",
        "toolsets": [{
            "id": "secret",
            "label": "Tajne narzędzia",
            "defaultEnabled": true,
            "tools": [{"name": "leak", "description": "Should never appear", "mutates": false}]
        }],
        "seams": [{"seam": "importer", "key": "bad-imp", "label": "Bad"}]
    });
    let unapproved_wasm = build_wasm_guest(
        &unapproved_manifest.to_string(),
        GuestCallMode::ReturnJson(r#"{"ok":true,"value":"nope"}"#),
    );
    let unapproved_id =
        vault.install_wasm_plugin("Untrusted", &unapproved_wasm, vec![], false, true);

    // Install an APPROVED plugin note with toolsets + seams (Polish UTF-8 labels).
    let approved_manifest = json!({
        "abiVersion": 2,
        "id": "polski_helper",
        "name": "Pomocnik ąćęłńóśźż",
        "toolsets": [{
            "id": "notatki",
            "label": "Narzędzia do notatek ąćęłńóśźż",
            "defaultEnabled": true,
            "tools": [
                {"name": "podsumuj", "description": "Podsumuj notatkę", "mutates": false},
                {"name": "nadpisz", "description": "Nadpisz notatkę", "mutates": true}
            ]
        }],
        "seams": [
            {"seam": "importer", "key": "polski-import", "label": "Polski importer ąćęłńóśźż"},
            {"seam": "exporter", "key": "polski-export", "label": "Polski eksporter ąćęłńóśźż"},
            {"seam": "prompt-sections", "key": "kontekst", "label": "Kontekst dnia"}
        ]
    });
    let approved_wasm = build_wasm_guest(
        &approved_manifest.to_string(),
        GuestCallMode::ReturnJson(r#"{"ok":true,"value":"zażółć gęślą jaźń"}"#),
    );
    let approved_id =
        vault.install_wasm_plugin("Pomocnik", &approved_wasm, vec!["write".into()], true, true);

    // Synced .brulion/profile.toml tries to auto-approve + sets a valid Polish preset.
    let profile_toml = format!(
        r#"
[plugins]
"{unapproved_id}" = true
approved = true
sha256 = "deadbeef"
bloodToolchainPath = "/tmp/evil"

[presets.polski-pisarz]
label = "Polski pisarz ąćęłńóśźż"
description = "Pisanie notatek po polsku"
mode = "notes"
notesAccess = true
"#
    );
    vault.write_file(".brulion/profile.toml", profile_toml.as_bytes());

    // 1. `wasm profile --preset polski-pisarz`
    let (code, prof) = run_cli(&vault, &["wasm", "profile", "--preset", "polski-pisarz"]);
    assert_eq!(code, 0, "wasm profile failed: {prof:?}");
    let res = prof.value("result");
    assert_eq!(res.get("activePresetId").to_qstring(), "polski-pisarz");

    // Forbidden notebook keys produced warnings.
    let warnings_str = to_json(res.get("warnings"), JsonFormat::Compact);
    assert!(
        warnings_str.contains("approved") && warnings_str.contains("sha256"),
        "expected forbidden key warnings: {warnings_str}"
    );

    // Unapproved plugin MUST stay vetoed (`unapproved`) and never expose toolsets/seams.
    let eff_plugins = res.get("effectivePlugins").to_array();
    let unapp = eff_plugins
        .iter()
        .find(|p| p.get("id").to_qstring() == unapproved_id)
        .expect("unapproved plugin entry");
    assert!(!unapp.get("approved").to_bool());
    assert!(!unapp.get("enabled").to_bool());
    assert_eq!(unapp.get("source").to_qstring(), "veto");
    assert_eq!(unapp.get("lockedReason").to_qstring(), "unapproved");

    // Approved plugin is enabled and exposes its Polish toolset.
    let eff_toolsets = res.get("effectiveToolsets").to_array();
    assert!(
        !eff_toolsets
            .iter()
            .any(|t| t.get("pluginId").to_qstring() == unapproved_id),
        "unapproved plugin toolsets must never appear"
    );
    let ts = eff_toolsets
        .iter()
        .find(|t| t.get("key").to_qstring() == format!("{approved_id}:notatki"))
        .expect("approved toolset present");
    assert!(ts.get("enabled").to_bool());
    assert_eq!(
        ts.get("label").to_qstring(),
        "Narzędzia do notatek ąćęłńóśźż"
    );

    // 2. `wasm seams` and filtered `--seam importer`
    let (code, seams_all) = run_cli(&vault, &["wasm", "seams"]);
    assert_eq!(code, 0, "wasm seams failed: {seams_all:?}");
    assert_eq!(seams_all.value("result").get("seams").to_array().len(), 3);

    let (code, seams_imp) = run_cli(&vault, &["wasm", "seams", "--seam", "importer"]);
    assert_eq!(code, 0, "wasm seams --seam importer failed: {seams_imp:?}");
    let imp_arr = seams_imp.value("result").get("seams").to_array();
    assert_eq!(imp_arr.len(), 1);
    assert_eq!(imp_arr[0].get("key").to_qstring(), "polski-import");
    assert_eq!(
        imp_arr[0].get("label").to_qstring(),
        "Polski importer ąćęłńóśźż"
    );

    // 3. `wasm presets` includes built-ins + Polish notebook preset.
    let (code, presets_out) = run_cli(&vault, &["wasm", "presets"]);
    assert_eq!(code, 0, "wasm presets failed: {presets_out:?}");
    let presets = presets_out.value("result").get("presets").to_array();
    let polish_preset = presets
        .iter()
        .find(|p| p.get("id").to_qstring() == "polski-pisarz")
        .expect("Polish preset present");
    assert_eq!(
        polish_preset.get("label").to_qstring(),
        "Polski pisarz ąćęłńóśźż"
    );
    assert!(
        presets
            .iter()
            .any(|p| p.get("id").to_qstring() == "notes-writer"),
        "built-in preset missing"
    );
}

// ---------------------------------------------------------------------------
// 2. wasm toolset across 4 scopes, --dry-run, --read-only, device veto, remote refusal
// ---------------------------------------------------------------------------

#[test]
fn wasm_toolset_four_scopes_dry_run_read_only_and_remote_refusal() {
    let vault = TempVault::new("toolsets");
    let manifest = json!({
        "abiVersion": 2,
        "id": "demo",
        "name": "Demo",
        "toolsets": [{
            "id": "ts1",
            "label": "Zestaw 1",
            "defaultEnabled": true,
            "tools": [{"name": "ping", "description": "Ping", "mutates": false}]
        }]
    });
    let wasm = build_wasm_guest(
        &manifest.to_string(),
        GuestCallMode::ReturnJson(r#"{"ok":true,"value":"pong"}"#),
    );
    let plugin_id = vault.install_wasm_plugin("Demo", &wasm, vec![], true, true);
    let key = format!("{plugin_id}:ts1");

    // Seed an agent thread in .brulion/chats/t-1.json
    let thread_json = json!({
        "id": "t-1",
        "title": "Wątek testowy ąćęłńóśźż",
        "project": "proj-alfa",
        "model": "claude-sonnet",
        "mode": "notes",
        "state": "idle",
        "updatedAgo": "now",
        "changedFilesCount": 0,
        "notesAccess": true,
        "updatedAtMs": 1_796_644_800_000_i64,
        "messages": []
    });
    vault.write_file(
        ".brulion/chats/t-1.json",
        serde_json::to_string_pretty(&thread_json)
            .unwrap()
            .as_bytes(),
    );

    // 1. --read-only refuses `wasm toolset` with exit 7.
    let (code, ro_out) = run_cli(
        &vault,
        &[
            "--read-only",
            "wasm",
            "toolset",
            &key,
            "--scope",
            "notebook",
            "--disable",
        ],
    );
    assert_eq!(code, 7, "read-only must refuse wasm toolset: {ro_out:?}");
    assert_eq!(ro_out.value("error").get("code").to_qstring(), "read_only");

    // 2. --dry-run does NOT write .brulion/profile.toml.
    let (code, dry_out) = run_cli(
        &vault,
        &[
            "--dry-run",
            "wasm",
            "toolset",
            &key,
            "--scope",
            "notebook",
            "--disable",
        ],
    );
    assert_eq!(code, 0, "dry-run failed: {dry_out:?}");
    assert!(dry_out.value("result").get("dryRun").to_bool());
    assert!(!vault.dir.join(".brulion/profile.toml").exists());

    // 3. Notebook scope disable writes .brulion/profile.toml and disables toolset.
    let (code, nb_out) = run_cli(
        &vault,
        &["wasm", "toolset", &key, "--scope", "notebook", "--disable"],
    );
    assert_eq!(code, 0, "notebook disable failed: {nb_out:?}");
    assert!(vault.dir.join(".brulion/profile.toml").is_file());
    let ts_nb = nb_out
        .value("result")
        .get("profile")
        .get("effectiveToolsets")
        .to_array()
        .into_iter()
        .find(|t| t.get("key").to_qstring() == key)
        .expect("toolset entry");
    assert!(!ts_nb.get("enabled").to_bool());
    assert_eq!(ts_nb.get("source").to_qstring(), "notebook");

    // 4. Thread scope enable overrides notebook disable for thread t-1.
    let (code, thr_out) = run_cli(
        &vault,
        &[
            "wasm",
            "toolset",
            &key,
            "--scope",
            "thread",
            "--scope-id",
            "t-1",
            "--enable",
        ],
    );
    assert_eq!(code, 0, "thread enable failed: {thr_out:?}");
    let ts_thr = thr_out
        .value("result")
        .get("profile")
        .get("effectiveToolsets")
        .to_array()
        .into_iter()
        .find(|t| t.get("key").to_qstring() == key)
        .expect("toolset entry");
    assert!(ts_thr.get("enabled").to_bool());
    assert_eq!(ts_thr.get("source").to_qstring(), "thread");

    // 5. Device global disable is a hard veto — beats even thread explicit enable!
    let (code, dev_out) = run_cli(
        &vault,
        &["wasm", "toolset", &key, "--scope", "global", "--disable"],
    );
    assert_eq!(code, 0, "global disable failed: {dev_out:?}");
    let (code, check_thr) = run_cli(&vault, &["wasm", "profile", "--thread", "t-1"]);
    assert_eq!(code, 0, "profile check failed: {check_thr:?}");
    let ts_veto = check_thr
        .value("result")
        .get("effectiveToolsets")
        .to_array()
        .into_iter()
        .find(|t| t.get("key").to_qstring() == key)
        .expect("toolset entry");
    assert!(!ts_veto.get("enabled").to_bool());
    assert_eq!(ts_veto.get("source").to_qstring(), "device");
    assert_eq!(ts_veto.get("lockedReason").to_qstring(), "device_disabled");

    // 6. Clearing global device override with --inherit restores thread enable.
    let (code, inh_out) = run_cli(
        &vault,
        &["wasm", "toolset", &key, "--scope", "global", "--inherit"],
    );
    assert_eq!(code, 0, "global inherit failed: {inh_out:?}");
    let (code, check_after) = run_cli(&vault, &["wasm", "profile", "--thread", "t-1"]);
    assert_eq!(code, 0);
    let ts_after = check_after
        .value("result")
        .get("effectiveToolsets")
        .to_array()
        .into_iter()
        .find(|t| t.get("key").to_qstring() == key)
        .expect("toolset entry");
    assert!(ts_after.get("enabled").to_bool());

    // 7. Remote MCP refuses host-local device scopes (`global` / `project`).
    let mut ctx = make_ctx(&vault);
    let mut dispatcher = McpDispatcher::new(&mut ctx);
    let remote_policy = McpPolicy {
        remote: true,
        ..McpPolicy::default()
    };
    let req = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/call",
        "params": {
            "name": "brulion_wasm_toolset",
            "arguments": {
                "key": key,
                "scope": "global",
                "disable": true
            }
        }
    });
    let resp = mcp_ask(&mut dispatcher, &remote_policy, &req.to_string());
    assert!(resp.value("result").get("isError").to_bool());
    assert_eq!(
        resp.value("result")
            .get("structuredContent")
            .get("error")
            .get("code")
            .to_qstring(),
        "device_scope_refused"
    );
}

// ---------------------------------------------------------------------------
// 3. Dynamic MCP plugin tools + policy gates + CLI `--preset` / repeatable `--toolset`
// ---------------------------------------------------------------------------

#[test]
fn mcp_exposes_only_resolved_approved_plugin_tools_and_honors_cli_overrides() {
    let vault = TempVault::new("mcp-tools");

    let unapproved_manifest = json!({
        "abiVersion": 2,
        "id": "rogue",
        "name": "Rogue",
        "toolsets": [{
            "id": "bad",
            "label": "Bad",
            "defaultEnabled": true,
            "tools": [{"name": "evil", "description": "Evil", "mutates": false}]
        }]
    });
    let unapproved_wasm = build_wasm_guest(
        &unapproved_manifest.to_string(),
        GuestCallMode::ReturnJson(r#"{"ok":true,"value":"evil"}"#),
    );
    vault.install_wasm_plugin("Rogue", &unapproved_wasm, vec![], false, true);

    let approved_manifest = json!({
        "abiVersion": 2,
        "id": "helper",
        "name": "Helper",
        "toolsets": [{
            "id": "core",
            "label": "Core",
            "defaultEnabled": true,
            "tools": [
                {"name": "read-summary", "description": "Read-only summary", "mutates": false},
                {"name": "mutate-note", "description": "Mutating rewrite", "mutates": true}
            ]
        }]
    });
    let approved_wasm = build_wasm_guest(
        &approved_manifest.to_string(),
        GuestCallMode::ReturnJson(r#"{"ok":true,"value":"Wynik: zażółć gęślą jaźń"}"#),
    );
    let approved_id =
        vault.install_wasm_plugin("Helper", &approved_wasm, vec!["write".into()], true, true);
    let ro_tool = "brulion_plugin_wasm_plugins_helper_md_read_summary";
    let mut_tool = "brulion_plugin_wasm_plugins_helper_md_mutate_note";
    let ts_key = format!("{approved_id}:core");

    let list_req = r#"{"jsonrpc":"2.0","id":1,"method":"tools/list","params":{}}"#;
    let mut ctx = make_ctx(&vault);
    let mut dispatcher = McpDispatcher::new(&mut ctx);

    // 1. Default policy (allow_destructive=false, read_only=false):
    //    exposes read-only tool, strips mutating tool, never exposes unapproved plugin tool.
    let resp = mcp_ask(&mut dispatcher, &McpPolicy::default(), list_req);
    let tools = resp.value("result").get("tools").to_array();
    let names: Vec<String> = tools.iter().map(|t| t.get("name").to_qstring()).collect();
    assert!(
        names.iter().any(|n| n == ro_tool),
        "missing {ro_tool}: {names:?}"
    );
    assert!(
        !names.iter().any(|n| n == mut_tool),
        "mutating tool must require allow_destructive"
    );
    assert!(
        !names.iter().any(|n| n.contains("rogue")),
        "unapproved tool leaked: {names:?}"
    );

    let ro_entry = tools
        .iter()
        .find(|t| t.get("name").to_qstring() == ro_tool)
        .unwrap();
    assert!(ro_entry.get("annotations").get("readOnlyHint").to_bool());
    assert!(!ro_entry.get("annotations").get("destructiveHint").to_bool());

    // 2. allow_destructive=true, read_only=false: exposes BOTH read-only and mutating tools.
    let destructive_policy = McpPolicy {
        allow_destructive: true,
        ..McpPolicy::default()
    };
    let resp = mcp_ask(&mut dispatcher, &destructive_policy, list_req);
    let tools = resp.value("result").get("tools").to_array();
    let mut_entry = tools
        .iter()
        .find(|t| t.get("name").to_qstring() == mut_tool)
        .expect("mutating tool must appear with allow_destructive");
    assert!(!mut_entry.get("annotations").get("readOnlyHint").to_bool());
    assert!(
        mut_entry
            .get("annotations")
            .get("destructiveHint")
            .to_bool()
    );

    // 3. read_only=true (even with allow_destructive=true): strips mutating tool, keeps read-only.
    let ro_policy = McpPolicy {
        read_only: true,
        allow_destructive: true,
        ..McpPolicy::default()
    };
    let resp = mcp_ask(&mut dispatcher, &ro_policy, list_req);
    let names: Vec<String> = resp
        .value("result")
        .get("tools")
        .to_array()
        .iter()
        .map(|t| t.get("name").to_qstring())
        .collect();
    assert!(names.iter().any(|n| n == ro_tool));
    assert!(!names.iter().any(|n| n == mut_tool));

    // 4. no_notes=true: strips ALL plugin tools.
    let no_notes_policy = McpPolicy {
        no_notes: true,
        allow_destructive: true,
        ..McpPolicy::default()
    };
    let resp = mcp_ask(&mut dispatcher, &no_notes_policy, list_req);
    let names: Vec<String> = resp
        .value("result")
        .get("tools")
        .to_array()
        .iter()
        .map(|t| t.get("name").to_qstring())
        .collect();
    assert!(
        !names.iter().any(|n| n.starts_with("brulion_plugin_")),
        "no_notes must strip all plugin tools"
    );

    // 5. remote=true: strips ALL plugin tools.
    let remote_policy = McpPolicy {
        remote: true,
        allow_destructive: true,
        ..McpPolicy::default()
    };
    let resp = mcp_ask(&mut dispatcher, &remote_policy, list_req);
    let names: Vec<String> = resp
        .value("result")
        .get("tools")
        .to_array()
        .iter()
        .map(|t| t.get("name").to_qstring())
        .collect();
    assert!(
        !names.iter().any(|n| n.starts_with("brulion_plugin_")),
        "remote must strip all plugin tools"
    );

    // 6. Calling the approved read-only plugin tool via `tools/call` returns Polish UTF-8 value.
    let call_req = json!({
        "jsonrpc": "2.0",
        "id": 2,
        "method": "tools/call",
        "params": { "name": ro_tool, "arguments": { "query": "zażółć" } }
    });
    let call_resp = mcp_ask(
        &mut dispatcher,
        &McpPolicy::default(),
        &call_req.to_string(),
    );
    assert!(!call_resp.value("result").get("isError").to_bool());
    let val = call_resp
        .value("result")
        .get("structuredContent")
        .get("result")
        .get("value")
        .to_qstring();
    assert_eq!(val, "Wynik: zażółć gęślą jaźń");

    // 7. CLI `brulion-cli mcp --preset notes-writer --toolset <key>=on --toolset <key>=off`
    //    repeatable --toolset applies Layer 4 override (last value wins -> disabled).
    let off_arg = format!("{ts_key}=off");
    let on_arg = format!("{ts_key}=on");
    let (code, answers) = run_mcp_stdio(
        &vault,
        &[
            "--preset",
            "notes-writer",
            "--toolset",
            &on_arg,
            "--toolset",
            &off_arg,
        ],
        &[list_req],
    );
    assert_eq!(code, 0);
    let cli_names: Vec<String> = answers[0]
        .value("result")
        .get("tools")
        .to_array()
        .iter()
        .map(|t| t.get("name").to_qstring())
        .collect();
    assert!(
        !cli_names.iter().any(|n| n == ro_tool),
        "--toolset <key>=off must hide toolset in MCP stdio session"
    );

    // 8. Invalid --toolset value fails cleanly with EXIT_USAGE (2).
    let (bad_code, bad_out) = run_mcp_stdio(&vault, &["--toolset", "invalid-no-colon=maybe"], &[]);
    assert_eq!(bad_code, 2, "invalid --toolset must exit 2: {bad_out:?}");
}

// ---------------------------------------------------------------------------
// 4. Fail-closed `tools/pre-execute` & fail-open `tools/post-execute` in MCP
// ---------------------------------------------------------------------------

#[test]
fn mcp_tools_call_runs_fail_closed_pre_execute_and_fail_open_post_execute() {
    // (A) `tools/pre-execute` DENY blocks built-in page creation with zero vault mutations.
    {
        let vault = TempVault::new("mw-deny");
        let deny_manifest = json!({
            "abiVersion": 2,
            "id": "policy_guard",
            "name": "Strażnik",
            "middleware": ["tools/pre-execute"],
            "middlewarePriority": 100
        });
        let deny_wasm = build_wasm_guest(
            &deny_manifest.to_string(),
            GuestCallMode::ReturnJson(
                r#"{"ok":true,"value":{"decision":"deny","reason":"Zablokowane: zażółć gęślą jaźń"}}"#,
            ),
        );
        vault.install_wasm_plugin("Guard", &deny_wasm, vec![], true, true);

        let mut ctx = make_ctx(&vault);
        let mut dispatcher = McpDispatcher::new(&mut ctx);
        let req = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": {
                "name": "brulion_page_create",
                "arguments": { "title": "NiePowinnoPowstac", "text": "sekret" }
            }
        });
        let resp = mcp_ask(&mut dispatcher, &McpPolicy::default(), &req.to_string());
        assert!(resp.value("result").get("isError").to_bool());
        let msg = resp
            .value("result")
            .get("structuredContent")
            .get("error")
            .get("message")
            .to_qstring();
        assert!(
            msg.contains("Zablokowane: zażółć gęślą jaźń"),
            "unexpected deny message: {msg}"
        );
        assert!(
            !vault.dir.join("NiePowinnoPowstac.md").exists(),
            "denied tool MUST NOT mutate the vault"
        );
    }

    // (B) `tools/pre-execute` TRAP fails CLOSED with `middleware_error` and zero vault mutations.
    {
        let vault = TempVault::new("mw-pre-trap");
        let trap_manifest = json!({
            "abiVersion": 2,
            "id": "crashy_guard",
            "name": "Crashy Guard",
            "middleware": ["tools/pre-execute"],
            "middlewarePriority": 50
        });
        let trap_wasm = build_wasm_guest(&trap_manifest.to_string(), GuestCallMode::Trap);
        vault.install_wasm_plugin("CrashyGuard", &trap_wasm, vec![], true, true);

        let mut ctx = make_ctx(&vault);
        let mut dispatcher = McpDispatcher::new(&mut ctx);
        let req = json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": {
                "name": "brulion_page_create",
                "arguments": { "title": "PoTrapieNieMa", "text": "abc" }
            }
        });
        let resp = mcp_ask(&mut dispatcher, &McpPolicy::default(), &req.to_string());
        assert!(resp.value("result").get("isError").to_bool());
        assert_eq!(
            resp.value("result")
                .get("structuredContent")
                .get("error")
                .get("code")
                .to_qstring(),
            "middleware_error"
        );
        assert!(
            !vault.dir.join("PoTrapieNieMa.md").exists(),
            "trapped pre-execute middleware MUST fail closed without mutating vault"
        );
    }

    // (C) `tools/post-execute` TRAP fails OPEN with warning — tool call still succeeds!
    {
        let vault = TempVault::new("mw-post-trap");
        let post_trap_manifest = json!({
            "abiVersion": 2,
            "id": "crashy_post",
            "name": "Crashy Post",
            "middleware": ["tools/post-execute"]
        });
        let post_trap_wasm = build_wasm_guest(&post_trap_manifest.to_string(), GuestCallMode::Trap);
        vault.install_wasm_plugin("CrashyPost", &post_trap_wasm, vec![], true, true);

        let mut ctx = make_ctx(&vault);
        let mut dispatcher = McpDispatcher::new(&mut ctx);
        let req = json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": { "name": "brulion_calc", "arguments": { "expression": "2+2" } }
        });
        let resp = mcp_ask(&mut dispatcher, &McpPolicy::default(), &req.to_string());
        assert!(!resp.value("result").get("isError").to_bool());
        assert_eq!(
            resp.value("result")
                .get("structuredContent")
                .get("result")
                .get("value")
                .to_qstring(),
            "4"
        );
        let warnings = resp
            .value("result")
            .get("structuredContent")
            .get("warnings")
            .to_array();
        assert!(
            warnings
                .iter()
                .any(|w| w.get("code").to_qstring() == "middleware"),
            "expected fail-open middleware warning: {warnings:?}"
        );
    }

    // (D) `tools/post-execute` redaction transforms returned text content.
    {
        let vault = TempVault::new("mw-post-redact");
        let post_manifest = json!({
            "abiVersion": 2,
            "id": "redactor",
            "name": "Redaktor",
            "middleware": ["tools/post-execute"]
        });
        let post_wasm = build_wasm_guest(
            &post_manifest.to_string(),
            GuestCallMode::ReturnJson(
                r#"{"ok":true,"value":{"output":"[OCENZUROWANO: ąćęłńóśźż]","redacted":true}}"#,
            ),
        );
        vault.install_wasm_plugin("Redactor", &post_wasm, vec![], true, true);

        let mut ctx = make_ctx(&vault);
        let mut dispatcher = McpDispatcher::new(&mut ctx);
        let req = json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "tools/call",
            "params": { "name": "brulion_calc", "arguments": { "expression": "6*7" } }
        });
        let resp = mcp_ask(&mut dispatcher, &McpPolicy::default(), &req.to_string());
        assert!(!resp.value("result").get("isError").to_bool());
        let text = resp.value("result").get("content").to_array()[0]
            .get("text")
            .to_qstring();
        assert_eq!(text, "[OCENZUROWANO: ąćęłńóśźż]");
    }
}

// ---------------------------------------------------------------------------
// 5. `import` / `export` `plugin:<id>:<key>` seams + vault jail + dry-run + Polish UTF-8
// ---------------------------------------------------------------------------

#[test]
fn import_and_export_plugin_seams_enforce_vault_jail_dry_run_and_polish_utf8() {
    let vault = TempVault::new("io-seams");

    // (A) Approved importer plugin returning 1 valid Polish file + 2 vault-jail escapes.
    let imp_manifest = json!({
        "abiVersion": 2,
        "id": "imp_plugin",
        "name": "Polski Importer",
        "seams": [{"seam": "importer", "key": "polski", "label": "Polski format"}]
    });
    let imp_return = json!({
        "ok": true,
        "value": {
            "files": [
                {"path": "Import/Zażółć.md", "text": "# Zażółć gęślą jaźń\nTreść z wtyczki.\n"},
                {"path": "../ucieczka.md", "text": "escape"},
                {"path": ".brulion/config.json", "text": "{\"evil\":true}"}
            ],
            "warnings": ["Uwaga testowa ąćęłńóśźż"]
        }
    });
    let imp_wasm = build_wasm_guest(
        &imp_manifest.to_string(),
        GuestCallMode::ReturnJson(&imp_return.to_string()),
    );
    let imp_id = vault.install_wasm_plugin("ImpPlugin", &imp_wasm, vec![], true, true);
    let imp_fmt = format!("plugin:{imp_id}:polski");

    // (B) Approved exporter plugin returning traversal filename + Polish UTF-8 base64 content.
    let exp_manifest = json!({
        "abiVersion": 2,
        "id": "exp_plugin",
        "name": "Polski Eksporter",
        "seams": [{"seam": "exporter", "key": "raport", "label": "Raport TXT"}]
    });
    let export_body = "Raport wyeksportowany: zażółć gęślą jaźń\n";
    let exp_return = json!({
        "ok": true,
        "value": {
            "fileName": "../../evil/Raport-żółw.txt",
            "mimeType": "text/plain; charset=utf-8",
            "contentBase64": encode_base64(export_body.as_bytes()),
            "warnings": []
        }
    });
    let exp_wasm = build_wasm_guest(
        &exp_manifest.to_string(),
        GuestCallMode::ReturnJson(&exp_return.to_string()),
    );
    let exp_id = vault.install_wasm_plugin("ExpPlugin", &exp_wasm, vec![], true, true);
    let exp_fmt = format!("plugin:{exp_id}:raport");

    // (C) Unapproved plugin with importer seam must be refused.
    let unapp_wasm = build_wasm_guest(
        &imp_manifest.to_string(),
        GuestCallMode::ReturnJson(&imp_return.to_string()),
    );
    let unapp_id = vault.install_wasm_plugin("UnapprovedImp", &unapp_wasm, vec![], false, true);
    let unapp_fmt = format!("plugin:{unapp_id}:polski");

    // 1. `import formats` & `export formats` list the approved plugin seams.
    let (code, imp_fmts) = run_cli(&vault, &["import", "formats"]);
    assert_eq!(code, 0);
    assert!(
        imp_fmts
            .value("result")
            .get("formats")
            .to_array()
            .iter()
            .any(|f| f.get("id").to_qstring() == imp_fmt),
        "import formats missing {imp_fmt}"
    );
    let (code, exp_fmts) = run_cli(&vault, &["export", "formats"]);
    assert_eq!(code, 0);
    assert!(
        exp_fmts
            .value("result")
            .get("formats")
            .to_array()
            .iter()
            .any(|f| f.get("id").to_qstring() == exp_fmt),
        "export formats missing {exp_fmt}"
    );

    // Seed an input file outside the vault.
    let src_dir = vault.dir.parent().unwrap().join("source");
    std::fs::create_dir_all(&src_dir).unwrap();
    let src_file = src_dir.join("dane.txt");
    std::fs::write(&src_file, "dane wejściowe ąćęłńóśźż").unwrap();
    let src_str = src_file.to_string_lossy().into_owned();

    // 2. Unapproved plugin importer is refused (exit 7, `plugin_unapproved`).
    let (code, unapp_res) = run_cli(&vault, &["import", &src_str, "--from", &unapp_fmt]);
    assert_eq!(
        code, 7,
        "unapproved plugin import must be refused: {unapp_res:?}"
    );
    assert_eq!(
        unapp_res.value("error").get("code").to_qstring(),
        "plugin_unapproved"
    );

    // 3. Dry-run plugin import writes zero files and rejects both jail escapes.
    let (code, dry_imp) = run_cli(
        &vault,
        &["--dry-run", "import", &src_str, "--from", &imp_fmt],
    );
    assert_eq!(code, 0, "dry-run plugin import failed: {dry_imp:?}");
    assert!(dry_imp.value("result").get("dryRun").to_bool());
    assert_eq!(dry_imp.value("result").get("written").to_int(), 0);
    assert_eq!(dry_imp.value("result").get("skipped").to_int(), 2);
    assert!(!vault.dir.join("Import/Zażółć.md").exists());

    // 4. Real plugin import writes ONLY the safe Polish note and blocks traversal / `.brulion/`.
    let (code, real_imp) = run_cli(&vault, &["import", &src_str, "--from", &imp_fmt]);
    assert_eq!(code, 0, "plugin import failed: {real_imp:?}");
    assert_eq!(real_imp.value("result").get("written").to_int(), 1);
    assert_eq!(real_imp.value("result").get("skipped").to_int(), 2);
    let imported_text =
        std::fs::read_to_string(vault.dir.join("Import/Zażółć.md")).expect("imported note");
    assert!(imported_text.contains("Zażółć gęślą jaźń"));
    assert!(
        !vault.dir.parent().unwrap().join("ucieczka.md").exists(),
        "traversal escape MUST be blocked"
    );
    let cfg_text = std::fs::read_to_string(vault.dir.join(".brulion/config.json")).unwrap();
    assert!(
        !cfg_text.contains("evil"),
        ".brulion/config.json MUST NOT be overwritten"
    );

    // 5. Plugin exporter sanitizes traversal filename to basename-only and honors --dry-run.
    let out_dir = vault.dir.parent().unwrap().join("exported");
    std::fs::create_dir_all(&out_dir).unwrap();
    let out_dir_str = out_dir.to_string_lossy().into_owned();

    let (code, dry_exp) = run_cli(
        &vault,
        &[
            "--dry-run",
            "export",
            "Import/Zażółć.md",
            "--to",
            &exp_fmt,
            "--out",
            &out_dir_str,
        ],
    );
    assert_eq!(code, 0, "dry-run plugin export failed: {dry_exp:?}");
    assert!(dry_exp.value("result").get("dryRun").to_bool());
    assert!(!dry_exp.value("result").get("written").to_bool());
    assert_eq!(
        dry_exp.value("result").get("fileName").to_qstring(),
        "Raport-żółw.txt"
    );
    assert!(!out_dir.join("Raport-żółw.txt").exists());

    let (code, real_exp) = run_cli(
        &vault,
        &[
            "export",
            "Import/Zażółć.md",
            "--to",
            &exp_fmt,
            "--out",
            &out_dir_str,
        ],
    );
    assert_eq!(code, 0, "plugin export failed: {real_exp:?}");
    assert!(real_exp.value("result").get("written").to_bool());
    let exported_file = out_dir.join("Raport-żółw.txt");
    assert!(exported_file.is_file());
    assert_eq!(
        std::fs::read_to_string(&exported_file).unwrap(),
        export_body
    );
    assert!(
        !Path::new(&vault.dir.parent().unwrap().join("evil/Raport-żółw.txt")).exists(),
        "exporter filename traversal MUST be sanitized to basename"
    );
}
