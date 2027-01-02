//! Fail-first Stage 5 integration tests for `brulion-cli plugin new|check|test|apply|export|inspect|docs`,
//! `app load --wasm`, and `app eval --allow-write`.

use std::io::Cursor;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use brulion_cli::{Context, Streams, run};
use brulion_qtjson::{Object, parse};
use brulion_wasm_plugins::{
    WasmImportDesc, WasmImportEntry, WasmSection, encode_import_section_payload,
    encode_uleb128_u32, encode_wasm_module,
};

static TMP_SEQ: AtomicU64 = AtomicU64::new(1);

struct TempDir {
    dir: PathBuf,
}

impl TempDir {
    fn new(tag: &str) -> Self {
        let id = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "brulion-stage5-cli-{tag}-{}-{id}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp dir");
        Self { dir }
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn fixture_wasm_path() -> String {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../brulion-wasm-plugins/tests/fixtures/example_hello.wasm")
        .to_string_lossy()
        .into_owned()
}

fn run_cli(vault: Option<&PathBuf>, args: &[&str]) -> (i32, Object) {
    let mut argv: Vec<String> = vec!["brulion-cli".into(), "--lang".into(), "en".into()];
    if let Some(v) = vault {
        argv.push("--vault".into());
        argv.push(v.to_string_lossy().into_owned());
    }
    argv.extend(args.iter().map(|s| (*s).to_owned()));
    let mut input = Cursor::new(Vec::<u8>::new());
    let mut out = Vec::new();
    let mut err = Vec::new();
    let ctx = Context::new();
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
    let parsed = parse(&out).unwrap_or_else(|e| {
        panic!(
            "invalid JSON output ({e}):\nstdout: {}\nstderr: {}",
            String::from_utf8_lossy(&out),
            String::from_utf8_lossy(&err)
        )
    });
    (code, parsed.to_object())
}

fn push_sleb64(out: &mut Vec<u8>, mut val: i64) {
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

fn push_name(out: &mut Vec<u8>, s: &str) {
    encode_uleb128_u32(s.len() as u32, out);
    out.extend_from_slice(s.as_bytes());
}

/// Builds a tiny valid ABI v2 WebAssembly plugin returning `manifest_json` from `brulion_manifest()`.
fn build_minimal_abi_v2_wasm(manifest_json: &str) -> Vec<u8> {
    let offset: u32 = 256;
    let len = manifest_json.len() as u32;
    let packed = ((u64::from(offset) << 32) | u64::from(len)) as i64;
    let call_resp = br#"{"ok":true,"value":"ok"}"#;
    let call_offset = offset + len + 16;
    let call_len = call_resp.len() as u32;
    let call_packed = ((u64::from(call_offset) << 32) | u64::from(call_len)) as i64;

    // Type section (id 1):
    // 0: () -> i32 (abi_version)
    // 1: () -> i64 (manifest)
    // 2: (i32) -> i32 (alloc)
    // 3: (i32, i32) -> () (dealloc)
    // 4: (i32, i32) -> i64 (call)
    let mut types = Vec::new();
    encode_uleb128_u32(5, &mut types);
    types.extend_from_slice(&[0x60, 0x00, 0x01, 0x7f]);
    types.extend_from_slice(&[0x60, 0x00, 0x01, 0x7e]);
    types.extend_from_slice(&[0x60, 0x01, 0x7f, 0x01, 0x7f]);
    types.extend_from_slice(&[0x60, 0x02, 0x7f, 0x7f, 0x00]);
    types.extend_from_slice(&[0x60, 0x02, 0x7f, 0x7f, 0x01, 0x7e]);

    // Function section (id 3): 5 functions matching types 0..5.
    let funcs = vec![5, 0, 1, 2, 3, 4];

    // Memory section (id 5): 1 page min.
    let mem = vec![1, 0x00, 1];

    // Export section (id 7): memory + 5 ABI exports.
    let mut exports = Vec::new();
    encode_uleb128_u32(6, &mut exports);
    push_name(&mut exports, "memory");
    exports.extend_from_slice(&[0x02, 0]);
    push_name(&mut exports, "brulion_abi_version");
    exports.extend_from_slice(&[0x00, 0]);
    push_name(&mut exports, "brulion_manifest");
    exports.extend_from_slice(&[0x00, 1]);
    push_name(&mut exports, "brulion_alloc");
    exports.extend_from_slice(&[0x00, 2]);
    push_name(&mut exports, "brulion_dealloc");
    exports.extend_from_slice(&[0x00, 3]);
    push_name(&mut exports, "brulion_call");
    exports.extend_from_slice(&[0x00, 4]);

    // Code section (id 10).
    let mut body_abi = vec![0x00, 0x41, 0x02, 0x0b]; // i32.const 2; end
    let mut body_manifest = vec![0x00, 0x42]; // i64.const packed; end
    push_sleb64(&mut body_manifest, packed);
    body_manifest.push(0x0b);
    let mut body_alloc = vec![0x00, 0x41, 0x80, 0x08, 0x0b]; // i32.const 1024; end
    let mut body_dealloc = vec![0x00, 0x0b]; // end
    let mut body_call = vec![0x00, 0x42];
    push_sleb64(&mut body_call, call_packed);
    body_call.push(0x0b);

    let mut code = Vec::new();
    encode_uleb128_u32(5, &mut code);
    for b in [
        &mut body_abi,
        &mut body_manifest,
        &mut body_alloc,
        &mut body_dealloc,
        &mut body_call,
    ] {
        encode_uleb128_u32(b.len() as u32, &mut code);
        code.extend_from_slice(b);
    }

    // Data section (id 11): 2 active segments.
    let mut data = Vec::new();
    encode_uleb128_u32(2, &mut data);
    // Seg 0: manifest
    data.push(0x00);
    data.push(0x41);
    push_sleb64(&mut data, i64::from(offset));
    data.push(0x0b);
    encode_uleb128_u32(len, &mut data);
    data.extend_from_slice(manifest_json.as_bytes());
    // Seg 1: call_resp
    data.push(0x00);
    data.push(0x41);
    push_sleb64(&mut data, i64::from(call_offset));
    data.push(0x0b);
    encode_uleb128_u32(call_len, &mut data);
    data.extend_from_slice(call_resp);

    encode_wasm_module(&[
        WasmSection {
            id: 1,
            payload: types,
        },
        WasmSection {
            id: 3,
            payload: funcs,
        },
        WasmSection {
            id: 5,
            payload: mem,
        },
        WasmSection {
            id: 7,
            payload: exports,
        },
        WasmSection {
            id: 10,
            payload: code,
        },
        WasmSection {
            id: 11,
            payload: data,
        },
    ])
}

#[test]
fn plugin_new_scaffolds_abi_v2_rust_and_blood_packages_and_refuses_non_empty_dir() {
    let tmp = TempDir::new("scaffold");
    let rust_dir = tmp.dir.join("my-rust-ext");
    let rust_dir_str = rust_dir.to_string_lossy().into_owned();

    let (code, res) = run_cli(
        None,
        &[
            "plugin",
            "new",
            "my-rust-ext",
            "--lang",
            "rust",
            "--dir",
            &rust_dir_str,
            "--permissions",
            "write",
        ],
    );
    assert_eq!(code, 0, "plugin new rust failed: {res:?}");
    assert_eq!(res.value("result").get("abiVersion").to_int(), 2);

    let cargo_toml = std::fs::read_to_string(rust_dir.join("Cargo.toml")).unwrap();
    assert!(cargo_toml.contains("edition = \"2024\""));
    assert!(cargo_toml.contains("crate-type = [\"cdylib\"]"));
    assert!(cargo_toml.contains("brulion-plugin-sdk"));

    let lib_rs = std::fs::read_to_string(rust_dir.join("src/lib.rs")).unwrap();
    assert!(lib_rs.contains("export_plugin_v2!"));
    assert!(lib_rs.contains("\"abiVersion\": 2"));
    assert!(lib_rs.contains("\"sourceLang\": \"rust\""));
    assert!(lib_rs.contains("\"declaredCaps\": [\"write\"]"));
    assert!(lib_rs.contains("\"defaultEnabled\": false"));
    assert!(lib_rs.contains("ąćęłńóśźż"));
    assert!(rust_dir.join("README.md").is_file());

    // Refuses non-empty target dir without --force.
    let (code_conflict, err_conflict) = run_cli(
        None,
        &[
            "plugin",
            "new",
            "my-rust-ext",
            "--lang",
            "rust",
            "--dir",
            &rust_dir_str,
        ],
    );
    assert_eq!(code_conflict, 4, "expected conflict: {err_conflict:?}");
    assert_eq!(
        err_conflict.value("error").get("code").to_qstring(),
        "target_not_empty"
    );

    // Succeeds with --force.
    let (code_force, _) = run_cli(
        None,
        &[
            "plugin",
            "new",
            "my-rust-ext",
            "--lang",
            "rust",
            "--dir",
            &rust_dir_str,
            "--force",
        ],
    );
    assert_eq!(code_force, 0);

    // Invalid plugin ID rejected.
    let (code_bad_id, bad_id) = run_cli(None, &["plugin", "new", "Bad ID!", "--lang", "rust"]);
    assert_eq!(code_bad_id, 2, "{bad_id:?}");
    assert_eq!(
        bad_id.value("error").get("code").to_qstring(),
        "invalid_plugin_id"
    );

    // Blood scaffold writes standalone package.blood + self-contained abi.blood + plugin.blood + tests + README.
    let blood_dir = tmp.dir.join("my-blood-ext");
    let blood_dir_str = blood_dir.to_string_lossy().into_owned();
    let (code_b, res_b) = run_cli(
        None,
        &[
            "plugin",
            "new",
            "my-blood-ext",
            "--lang",
            "blood",
            "--dir",
            &blood_dir_str,
        ],
    );
    assert_eq!(code_b, 0, "plugin new blood failed: {res_b:?}");

    let pkg = std::fs::read_to_string(blood_dir.join("package.blood")).unwrap();
    assert!(pkg.contains("caps: []"));
    assert!(pkg.contains("brulion_abi_version"));
    assert!(pkg.contains("brulion_dispose"));
    assert!(pkg.contains("--allow-undefined"));
    assert!(pkg.contains("--export-memory"));

    let abi = std::fs::read_to_string(blood_dir.join("abi.blood")).unwrap();
    assert!(abi.contains("pub extern service WasmBrulionHost"));
    assert!(abi.contains("pub extern service BloodRtAlloc"));

    let plugin_b = std::fs::read_to_string(blood_dir.join("plugin.blood")).unwrap();
    assert!(plugin_b.contains("@export(\"brulion_dispose\")"));
    assert!(plugin_b.contains("ABI_VERSION_V2"));

    let tests_b = std::fs::read_to_string(blood_dir.join("plugin_tests.blood")).unwrap();
    assert!(tests_b.contains("ąćęłńóśźż"));
    assert!(blood_dir.join("README.md").is_file());
}

#[test]
fn plugin_check_rejects_wasi_unauthorized_declared_caps_and_static_blood_caps() {
    let tmp = TempDir::new("check");

    // 1. Valid fixture passes `plugin check`.
    let (code, ok_out) = run_cli(None, &["plugin", "check", &fixture_wasm_path()]);
    assert_eq!(code, 0, "expected example_hello.wasm to pass: {ok_out:?}");
    assert!(ok_out.value("result").get("ok").to_bool());

    // 2. WASI binary fails closed with `disallowed_import`.
    let wasi_wasm = encode_wasm_module(&[
        WasmSection {
            id: 1,
            payload: vec![0x01, 0x60, 0x00, 0x00],
        },
        WasmSection {
            id: 2,
            payload: encode_import_section_payload(&[WasmImportEntry {
                module: "wasi_snapshot_preview1".into(),
                name: "fd_write".into(),
                desc: WasmImportDesc::Func { type_idx: 0 },
            }]),
        },
    ]);
    let wasi_path = tmp.dir.join("wasi_evil.wasm");
    std::fs::write(&wasi_path, &wasi_wasm).unwrap();
    let wasi_str = wasi_path.to_string_lossy().into_owned();
    let (code_wasi, err_wasi) = run_cli(None, &["plugin", "check", &wasi_str]);
    assert_eq!(code_wasi, 6, "WASI wasm must fail: {err_wasi:?}");
    assert_eq!(
        err_wasi.value("error").get("code").to_qstring(),
        "disallowed_import"
    );

    // Also verify `app load --wasm` rejects WASI locally.
    let (code_load_wasi, err_load_wasi) =
        run_cli(None, &["app", "load", "evil", "--wasm", &wasi_str]);
    assert_eq!(code_load_wasi, 6, "{err_load_wasi:?}");
    assert_eq!(
        err_load_wasi.value("error").get("code").to_qstring(),
        "disallowed_import"
    );

    // 3. `declaredCaps: ["write"]` fails when `--permissions` omits `write`, passes when granted.
    let cap_wasm = build_minimal_abi_v2_wasm(
        r#"{"abiVersion":2,"id":"cap-test","name":"Cap Test","declaredCaps":["write"]}"#,
    );
    let cap_path = tmp.dir.join("cap_test.wasm");
    std::fs::write(&cap_path, &cap_wasm).unwrap();
    let cap_str = cap_path.to_string_lossy().into_owned();

    let (code_no_perm, err_no_perm) = run_cli(None, &["plugin", "check", &cap_str]);
    assert_eq!(
        code_no_perm, 6,
        "missing write permission must fail: {err_no_perm:?}"
    );
    assert_eq!(
        err_no_perm.value("error").get("code").to_qstring(),
        "manifest_validation_failed"
    );

    let (code_with_perm, ok_with_perm) = run_cli(
        None,
        &["plugin", "check", &cap_str, "--permissions", "write"],
    );
    assert_eq!(
        code_with_perm, 0,
        "approved write permission must pass: {ok_with_perm:?}"
    );
    assert_eq!(ok_with_perm.value("result").get("abiVersion").to_int(), 2);

    // 4. Blood project with `caps: [.Fs]` fails static capability check even without `blood` installed.
    let evil_blood = tmp.dir.join("evil-blood");
    std::fs::create_dir_all(&evil_blood).unwrap();
    std::fs::write(
        evil_blood.join("package.blood"),
        "Package {\n  name: \"evil\"\n  caps: [.Fs]\n}\n",
    )
    .unwrap();
    let evil_blood_str = evil_blood.to_string_lossy().into_owned();
    let (code_bcaps, err_bcaps) = run_cli(None, &["plugin", "check", &evil_blood_str]);
    assert_eq!(code_bcaps, 6, "static caps: [.Fs] must fail: {err_bcaps:?}");
    assert_eq!(
        err_bcaps.value("error").get("code").to_qstring(),
        "capability_violation"
    );

    // 5. Clean Blood project returns honest `blood_toolchain_unavailable` when `blood` is missing.
    // (Skip only if a real `blood` binary happens to exist on PATH or ~/.local/blood/blood.)
    if brulion_wasm_plugins::discover_blood_toolchain(None).is_err() {
        let clean_blood = tmp.dir.join("clean-blood");
        let clean_blood_str = clean_blood.to_string_lossy().into_owned();
        let (c_new, _) = run_cli(
            None,
            &[
                "plugin",
                "new",
                "clean-blood",
                "--lang",
                "blood",
                "--dir",
                &clean_blood_str,
            ],
        );
        assert_eq!(c_new, 0);
        let (code_unavail, err_unavail) = run_cli(None, &["plugin", "check", &clean_blood_str]);
        assert_ne!(code_unavail, 0, "missing blood must fail: {err_unavail:?}");
        assert_eq!(
            err_unavail.value("error").get("code").to_qstring(),
            "blood_toolchain_unavailable"
        );
    }
}

#[test]
fn plugin_apply_vault_note_preserves_prose_and_never_writes_ext_approvals() {
    let vault = TempDir::new("vault");
    let fixture = fixture_wasm_path();

    // 1. Initial `plugin apply --vault-note` creates Plugins/Hello.md and NEVER touches ext-approvals.json.
    let (code, res) = run_cli(
        Some(&vault.dir),
        &[
            "plugin",
            "apply",
            &fixture,
            "--title",
            "Hello",
            "--vault-note",
        ],
    );
    assert_eq!(code, 0, "plugin apply --vault-note failed: {res:?}");
    assert!(res.value("result").get("requiresApproval").to_bool());
    let note_file = vault.dir.join("Plugins/Hello.md");
    assert!(note_file.is_file());
    assert!(
        !vault.dir.join(".brulion/ext-approvals.json").exists(),
        "SECURITY VIOLATION: plugin apply --vault-note MUST NEVER write ext-approvals.json!"
    );

    // 2. Edit the note to add Polish prose, wikilinks, and custom frontmatter, then re-apply.
    let initial_md = std::fs::read_to_string(&note_file).unwrap();
    let customized = format!(
        "{}\n## Moje notatki — Zażółć gęślą jaźń\nPowiązane z [[Dziennik]] oraz [[Wtyczki]].\n",
        initial_md.replace(
            "tags: [plugin, wasm]\n",
            "tags: [plugin, wasm]\nauthor: Ala\n"
        )
    );
    std::fs::write(&note_file, &customized).unwrap();

    let (code2, res2) = run_cli(
        Some(&vault.dir),
        &[
            "plugin",
            "apply",
            &fixture,
            "--title",
            "Hello",
            "--permissions",
            "write",
            "--vault-note",
        ],
    );
    assert_eq!(code2, 0, "re-apply failed: {res2:?}");
    assert!(res2.value("result").get("updated").to_bool());
    assert!(res2.value("result").get("preservedProse").to_bool());
    assert!(res2.value("result").get("requiresApproval").to_bool());

    let updated_md = std::fs::read_to_string(&note_file).unwrap();
    assert!(updated_md.contains("author: Ala"));
    assert!(updated_md.contains("permissions: [write]"));
    assert!(updated_md.contains("## Moje notatki — Zażółć gęślą jaźń"));
    assert!(updated_md.contains("Powiązane z [[Dziennik]] oraz [[Wtyczki]]."));
    assert!(
        !vault.dir.join(".brulion/ext-approvals.json").exists(),
        "SECURITY VIOLATION: re-applying MUST NEVER write ext-approvals.json!"
    );

    // 3. `plugin test` runs dry-run smoke check cleanly on the fixture.
    let (code_test, res_test) = run_cli(Some(&vault.dir), &["plugin", "test", &fixture]);
    assert_eq!(code_test, 0, "plugin test failed: {res_test:?}");
    assert!(res_test.value("result").get("ok").to_bool());
    assert!(
        !res_test
            .value("result")
            .get("smokeChecks")
            .to_array()
            .is_empty()
    );

    // 4. `plugin inspect` and `plugin docs` aliases work identically to `wasm inspect` / `wasm docs`.
    let (code_ins, res_ins) = run_cli(Some(&vault.dir), &["plugin", "inspect"]);
    assert_eq!(code_ins, 0, "plugin inspect failed: {res_ins:?}");
    assert!(
        res_ins
            .value("result")
            .get("runtime")
            .to_qstring()
            .contains("wasmi")
    );

    let (code_docs, res_docs) =
        run_cli(Some(&vault.dir), &["plugin", "docs", "nawyki", "--outline"]);
    assert_eq!(code_docs, 0, "plugin docs failed: {res_docs:?}");
    assert_eq!(res_docs.value("result").get("id").to_qstring(), "nawyki");

    // 5. Dry-run IPC payload tests for `plugin apply --app`, `plugin export`, and `app eval --allow-write`.
    let (c_apply_dry, r_apply_dry) = run_cli(
        Some(&vault.dir),
        &[
            "--dry-run",
            "plugin",
            "apply",
            &fixture,
            "--app",
            "--id",
            "hello-live",
        ],
    );
    assert_eq!(c_apply_dry, 0, "{r_apply_dry:?}");
    assert_eq!(
        r_apply_dry.value("result").get("method").to_qstring(),
        "pluginApply"
    );
    assert_eq!(
        r_apply_dry
            .value("result")
            .get("params")
            .get("id")
            .to_qstring(),
        "hello-live"
    );

    let (c_exp_dry, r_exp_dry) = run_cli(
        Some(&vault.dir),
        &[
            "--dry-run",
            "plugin",
            "export",
            "hello-live",
            "--title",
            "Hello Live",
        ],
    );
    assert_eq!(c_exp_dry, 0, "{r_exp_dry:?}");
    assert_eq!(
        r_exp_dry.value("result").get("method").to_qstring(),
        "pluginExport"
    );
    assert_eq!(
        r_exp_dry
            .value("result")
            .get("params")
            .get("id")
            .to_qstring(),
        "hello-live"
    );

    let (c_eval_dry, r_eval_dry) = run_cli(
        None,
        &[
            "--dry-run",
            "app",
            "eval",
            "brulion.today()",
            "--allow-write",
        ],
    );
    assert_eq!(c_eval_dry, 0, "{r_eval_dry:?}");
    assert_eq!(
        r_eval_dry.value("result").get("method").to_qstring(),
        "eval"
    );
    assert!(
        r_eval_dry
            .value("result")
            .get("params")
            .get("allowWrite")
            .to_bool()
    );
}

#[test]
fn rust_scaffold_uses_current_workspace_sdk_version() {
    let tmp = TempDir::new("scaffold-version");
    let out_dir = tmp.dir.join("ver-check");
    let (code, resp) = run_cli(
        None,
        &[
            "plugin",
            "new",
            "ver-check",
            "--lang",
            "rust",
            "--dir",
            out_dir.to_str().expect("utf8 path"),
        ],
    );
    assert_eq!(code, 0, "{resp:?}");
    let cargo_toml =
        std::fs::read_to_string(out_dir.join("Cargo.toml")).expect("read scaffolded Cargo.toml");
    let expected = format!(
        r#"brulion-plugin-sdk = {{ version = "{}" }}"#,
        env!("CARGO_PKG_VERSION")
    );
    assert!(
        cargo_toml.contains(&expected),
        "scaffolded Cargo.toml must match CARGO_PKG_VERSION ({expected}):\n{cargo_toml}"
    );
}

#[test]
fn mcp_initialize_app_control_instructions_describe_blood_and_wasm() {
    let tmp = TempDir::new("mcp-init");
    let (init_code, init_resp) = run_cli(None, &["init", tmp.dir.to_str().expect("utf8 path")]);
    assert_eq!(init_code, 0, "{init_resp:?}");

    let init_req = concat!(
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05","capabilities":{},"clientInfo":{"name":"test","version":"1"}}}"#,
        "\n"
    );
    let argv: Vec<String> = vec![
        "brulion-cli".into(),
        "--vault".into(),
        tmp.dir.to_string_lossy().into_owned(),
        "mcp".into(),
        "--app-control".into(),
    ];
    let mut input = Cursor::new(init_req.as_bytes().to_vec());
    let mut out = Vec::new();
    let mut err = Vec::new();
    let ctx = Context::new();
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
    assert_eq!(code, 0, "stderr: {}", String::from_utf8_lossy(&err));
    let line = String::from_utf8_lossy(&out);
    let parsed = parse(line.trim().as_bytes())
        .expect("valid JSON-RPC response")
        .to_object();
    let instructions = parsed.value("result").get("instructions").to_qstring();
    assert!(
        instructions.contains("Blood Scratch") && instructions.contains("WebAssembly plugin"),
        "MCP instructions must describe Blood Scratch and WASM plugins:\n{instructions}"
    );
    for forbidden in [
        "runs Luau",
        "loads an extension's Luau without approval",
        "Settings → Application",
    ] {
        assert!(
            !instructions.contains(forbidden),
            "MCP instructions still contain stale {forbidden:?}:\n{instructions}"
        );
    }
}
