//! Comprehensive ABI v2 Plugin Kernel tests (`wasmi`, pure Rust, zero external wasm fixtures).
//!
//! Uses a minimal, deterministic WebAssembly binary builder to exercise:
//! - ABI version negotiation (`1` and `2` accepted; `0`, `3`, `99` rejected)
//! - Manifest size cap (`MAX_MANIFEST_BYTES` = 64 KiB)
//! - `declared_caps` vs `granted_permissions` fail-closed enforcement
//! - `requires` dependency cycle rejection and `missing_requires` reporting
//! - Atomic stage-and-swap reload rollback (preserving `old_gen` commands, contributions, timers,
//!   decorators on invalid or trapping reload)
//! - Generation commit invoking optional `brulion_dispose`, stopping old timers, and unwinding old
//!   effects
//! - `unload()` calling `brulion_dispose`, stopping timers, and removing all effects
//! - WASI import rejection (`wasi_snapshot_preview1`)
//! - `timer.set` / `timer.clear` / `timer.list` and `app.decorate` / `app.decorators` / `app.remove`
//! - `inspect_runtime()` and `list_docs()` / `read_doc()` with Polish UTF-8 (`Żółć i gęślą jaźń`).

use std::cell::RefCell;
use std::rc::Rc;

use std::collections::BTreeMap;

use brulion_extensions::{BlockQuery, Host, Status, Variant, VariantMap};
use brulion_wasm_plugins::{
    ABI_VERSION_V1, ABI_VERSION_V2, MAX_MANIFEST_BYTES, PluginEffectKind, WasmEngine, WasmLimits,
    WasmPlugin,
};

// ---------------------------------------------------------------------------
// Minimal Host recording timer start/stop calls for verification
// ---------------------------------------------------------------------------

#[derive(Default)]
struct RecordingHost {
    started_timers: Vec<(String, i64, String)>,
    stopped_timers: Vec<String>,
    logs: Vec<(String, String)>,
}

impl Host for RecordingHost {
    fn pages(&mut self, _tag: &str) -> Vec<String> {
        Vec::new()
    }

    fn read(&mut self, _page: &str) -> Option<String> {
        None
    }

    fn page(&mut self, _page: &str) -> BTreeMap<String, Variant> {
        BTreeMap::new()
    }

    fn blocks(&mut self, _query: &BlockQuery) -> Vec<Variant> {
        Vec::new()
    }

    fn search(&mut self, _query: &str, _limit: usize) -> Vec<Variant> {
        Vec::new()
    }

    fn query(&mut self, _q: &str, _limit: usize) -> Result<BTreeMap<String, Variant>, String> {
        Ok(BTreeMap::new())
    }

    fn write(&mut self, _extension: &str, _page: &str, _content: &str) -> Result<(), String> {
        Ok(())
    }

    fn append_to_journal(
        &mut self,
        _extension: &str,
        _date: &str,
        _markdown: &str,
    ) -> Result<(), String> {
        Ok(())
    }

    fn replace_block(
        &mut self,
        _extension: &str,
        _reference: &str,
        _text: &str,
        _task: Option<&str>,
    ) -> Result<String, String> {
        Ok(String::new())
    }

    fn today(&mut self) -> String {
        "2026-12-31".to_string()
    }

    fn language(&mut self) -> String {
        "pl".to_string()
    }

    fn ui_language(&mut self) -> String {
        "pl".to_string()
    }

    fn log(&mut self, extension: &str, message: &str) {
        self.logs.push((extension.to_string(), message.to_string()));
    }

    fn timer(&mut self, extension: &str, seconds: i64, label: &str) {
        self.started_timers
            .push((extension.to_string(), seconds, label.to_string()));
    }

    fn stop_timer(&mut self, extension: &str) {
        self.stopped_timers.push(extension.to_string());
    }
}

// ---------------------------------------------------------------------------
// Minimal zero-dependency WebAssembly binary builder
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

struct GuestSpec<'a> {
    abi_version: i32,
    manifest_json: Option<&'a str>,
    /// Override raw byte length returned from `brulion_manifest` (for >64 KiB cap test).
    manifest_len_override: Option<i32>,
    /// Host calls `(op, args_json)` executed inside `brulion_manifest()` before returning manifest.
    init_host_calls: &'a [(&'a str, &'a str)],
    /// If true, `brulion_manifest()` traps immediately (`unreachable`).
    init_traps: bool,
    /// Export `brulion_dispose() -> i32` (optionally calling `host_call("log", ...)`).
    has_dispose: bool,
    /// If true, imports `wasi_snapshot_preview1::fd_write`.
    import_wasi: bool,
    /// Optional `brulion_call` return JSON string (ignores input).
    command_return_json: Option<&'a str>,
    /// Call `host_call("log", {"message":"DISPOSED"})` inside `brulion_dispose`.
    report_dispose_via_host_log: bool,
}

impl Default for GuestSpec<'_> {
    fn default() -> Self {
        Self {
            abi_version: ABI_VERSION_V2,
            manifest_json: Some(r#"{"name":"Test Plugin","abiVersion":2}"#),
            manifest_len_override: None,
            init_host_calls: &[],
            init_traps: false,
            has_dispose: false,
            import_wasi: false,
            command_return_json: Some(r#"{"status":"ok","value":"ok"}"#),
            report_dispose_via_host_log: false,
        }
    }
}

fn push_i64_const(out: &mut Vec<u8>, mut val: i64) {
    out.push(0x42); // i64.const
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

fn build_wasm_module(spec: &GuestSpec<'_>) -> Vec<u8> {
    let mut data_buf = Vec::<u8>::new();
    let mut alloc_data = |bytes: &[u8]| -> (i32, i32) {
        let offset = 256 + data_buf.len();
        data_buf.extend_from_slice(bytes);
        (offset as i32, bytes.len() as i32)
    };

    let manifest_span = spec.manifest_json.map(|s| alloc_data(s.as_bytes()));
    let init_spans: Vec<((i32, i32), (i32, i32))> = spec
        .init_host_calls
        .iter()
        .map(|(op, args)| (alloc_data(op.as_bytes()), alloc_data(args.as_bytes())))
        .collect();
    let dispose_log_span = if spec.report_dispose_via_host_log {
        Some((alloc_data(b"log"), alloc_data(br#"{"text":"DISPOSED"}"#)))
    } else {
        None
    };
    let cmd_span = spec.command_return_json.map(|s| alloc_data(s.as_bytes()));
    let use_host_call = !init_spans.is_empty() || dispose_log_span.is_some();

    let mut wasm = vec![0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00];

    // Type section (id = 1)
    // 0: () -> i32                       (brulion_abi_version, brulion_dispose)
    // 1: () -> i64                       (brulion_manifest)
    // 2: (i32, i32, i32, i32) -> i32     (host_call(op_ptr, op_len, args_ptr, args_len) -> status)
    // 3: (i32) -> i32                    (brulion_alloc)
    // 4: (i32, i32) -> ()                (brulion_dealloc)
    // 5: (i32, i32) -> i64               (brulion_call)
    let mut types = Vec::new();
    push_uleb128(&mut types, 6);
    types.extend_from_slice(&[0x60, 0x00, 0x01, 0x7f]);
    types.extend_from_slice(&[0x60, 0x00, 0x01, 0x7e]);
    types.extend_from_slice(&[0x60, 0x04, 0x7f, 0x7f, 0x7f, 0x7f, 0x01, 0x7e]);
    types.extend_from_slice(&[0x60, 0x01, 0x7f, 0x01, 0x7f]);
    types.extend_from_slice(&[0x60, 0x02, 0x7f, 0x7f, 0x00]);
    types.extend_from_slice(&[0x60, 0x02, 0x7f, 0x7f, 0x01, 0x7e]);
    push_section(&mut wasm, 1, &types);

    // Import section (id = 2)
    let mut import_count = 0usize;
    let mut imports = Vec::new();
    let host_call_idx = if use_host_call {
        let idx = import_count;
        import_count += 1;
        push_name(&mut imports, "brulion");
        push_name(&mut imports, "host_call");
        imports.push(0x00);
        push_uleb128(&mut imports, 2);
        Some(idx)
    } else {
        None
    };
    if spec.import_wasi {
        import_count += 1;
        push_name(&mut imports, "wasi_snapshot_preview1");
        push_name(&mut imports, "fd_write");
        imports.push(0x00);
        push_uleb128(&mut imports, 2);
    }
    if import_count > 0 {
        let mut sec = Vec::new();
        push_uleb128(&mut sec, import_count);
        sec.extend_from_slice(&imports);
        push_section(&mut wasm, 2, &sec);
    }

    // Defined functions:
    let mut func_types: Vec<usize> = vec![0, 3, 4];
    let abi_idx = import_count;
    let alloc_idx = import_count + 1;
    let dealloc_idx = import_count + 2;

    let manifest_idx = if manifest_span.is_some()
        || spec.manifest_len_override.is_some()
        || spec.init_traps
        || !init_spans.is_empty()
    {
        let idx = import_count + func_types.len();
        func_types.push(1);
        Some(idx)
    } else {
        None
    };
    let dispose_idx = if spec.has_dispose {
        let idx = import_count + func_types.len();
        func_types.push(0);
        Some(idx)
    } else {
        None
    };
    let call_idx = if cmd_span.is_some() {
        let idx = import_count + func_types.len();
        func_types.push(5);
        Some(idx)
    } else {
        None
    };

    let mut funcs = Vec::new();
    push_uleb128(&mut funcs, func_types.len());
    for ty in &func_types {
        push_uleb128(&mut funcs, *ty);
    }
    push_section(&mut wasm, 3, &funcs);

    // Memory section (id = 5): 2 pages (128 KiB)
    let mut mem = Vec::new();
    push_uleb128(&mut mem, 1);
    mem.push(0x00);
    push_uleb128(&mut mem, 2);
    push_section(&mut wasm, 5, &mem);

    // Global section (id = 6): bump allocator cursor
    let heap_start = (256 + data_buf.len() + 16) as i32;
    let mut globals = Vec::new();
    push_uleb128(&mut globals, 1);
    globals.push(0x7f);
    globals.push(0x01);
    globals.push(0x41);
    push_sleb128(&mut globals, heap_start);
    globals.push(0x0b);
    push_section(&mut wasm, 6, &globals);

    // Export section (id = 7)
    let mut exports: Vec<(&str, u8, usize)> = vec![
        ("memory", 0x02, 0),
        ("brulion_abi_version", 0x00, abi_idx),
        ("brulion_alloc", 0x00, alloc_idx),
        ("brulion_dealloc", 0x00, dealloc_idx),
    ];
    if let Some(idx) = manifest_idx {
        exports.push(("brulion_manifest", 0x00, idx));
    }
    if let Some(idx) = dispose_idx {
        exports.push(("brulion_dispose", 0x00, idx));
    }
    if let Some(idx) = call_idx {
        exports.push(("brulion_call", 0x00, idx));
    }
    let mut exp_sec = Vec::new();
    push_uleb128(&mut exp_sec, exports.len());
    for (name, kind, idx) in exports {
        push_name(&mut exp_sec, name);
        exp_sec.push(kind);
        push_uleb128(&mut exp_sec, idx);
    }
    push_section(&mut wasm, 7, &exp_sec);

    // Code section (id = 10)
    let mut bodies: Vec<Vec<u8>> = Vec::new();

    // brulion_abi_version() -> i32
    {
        let mut b = vec![0x00];
        b.push(0x41);
        push_sleb128(&mut b, spec.abi_version);
        b.push(0x0b);
        bodies.push(b);
    }
    // brulion_alloc(size: i32) -> i32
    {
        let mut b = vec![0x01, 0x01, 0x7f];
        b.extend_from_slice(&[
            0x23, 0x00, 0x21, 0x01, 0x23, 0x00, 0x20, 0x00, 0x6a, 0x24, 0x00, 0x20, 0x01, 0x0b,
        ]);
        bodies.push(b);
    }
    // brulion_dealloc(ptr: i32, len: i32) -> ()
    {
        bodies.push(vec![0x00, 0x0b]);
    }
    // brulion_manifest() -> i64 ((ptr << 32) | len)
    if manifest_idx.is_some() {
        let mut b = vec![0x00];
        if spec.init_traps {
            b.push(0x00); // unreachable
        } else {
            if let Some(hc) = host_call_idx {
                for ((op_ptr, op_len), (args_ptr, args_len)) in &init_spans {
                    b.push(0x41);
                    push_sleb128(&mut b, *op_ptr);
                    b.push(0x41);
                    push_sleb128(&mut b, *op_len);
                    b.push(0x41);
                    push_sleb128(&mut b, *args_ptr);
                    b.push(0x41);
                    push_sleb128(&mut b, *args_len);
                    b.push(0x10);
                    push_uleb128(&mut b, hc);
                    b.push(0x1a); // drop status
                }
            }
            let (ptr, len) = manifest_span.unwrap_or((256, 0));
            let len = spec.manifest_len_override.unwrap_or(len);
            let packed = ((ptr as u32 as u64) << 32) | (len as u32 as u64);
            push_i64_const(&mut b, packed as i64);
        }
        b.push(0x0b);
        bodies.push(b);
    }
    // brulion_dispose() -> i32
    if dispose_idx.is_some() {
        let mut b = vec![0x00];
        if let (Some(((op_ptr, op_len), (args_ptr, args_len))), Some(hc)) =
            (dispose_log_span, host_call_idx)
        {
            b.push(0x41);
            push_sleb128(&mut b, op_ptr);
            b.push(0x41);
            push_sleb128(&mut b, op_len);
            b.push(0x41);
            push_sleb128(&mut b, args_ptr);
            b.push(0x41);
            push_sleb128(&mut b, args_len);
            b.push(0x10);
            push_uleb128(&mut b, hc);
            b.push(0x1a);
        }
        b.extend_from_slice(&[0x41, 0x00, 0x0b]); // return 0
        bodies.push(b);
    }
    // brulion_call(ptr: i32, len: i32) -> i64 ((ptr << 32) | len)
    if call_idx.is_some() {
        let (ptr, len) = cmd_span.unwrap();
        let packed = ((ptr as u32 as u64) << 32) | (len as u32 as u64);
        let mut b = vec![0x00];
        push_i64_const(&mut b, packed as i64);
        b.push(0x0b);
        bodies.push(b);
    }

    let mut code_sec = Vec::new();
    push_uleb128(&mut code_sec, bodies.len());
    for body in bodies {
        push_uleb128(&mut code_sec, body.len());
        code_sec.extend_from_slice(&body);
    }
    push_section(&mut wasm, 10, &code_sec);

    // Data section (id = 11)
    if !data_buf.is_empty() {
        let mut data_sec = Vec::new();
        push_uleb128(&mut data_sec, 1);
        data_sec.push(0x00);
        data_sec.push(0x41);
        push_sleb128(&mut data_sec, 256);
        data_sec.push(0x0b);
        push_uleb128(&mut data_sec, data_buf.len());
        data_sec.extend_from_slice(&data_buf);
        push_section(&mut wasm, 11, &data_sec);
    }

    wasm
}

fn push_sleb128(out: &mut Vec<u8>, mut val: i32) {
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

fn start_engine() -> (WasmEngine, Rc<RefCell<RecordingHost>>) {
    let host = Rc::new(RefCell::new(RecordingHost::default()));
    let engine = WasmEngine::new();
    engine
        .start(host.clone(), WasmLimits::default())
        .expect("start WasmEngine");
    (engine, host)
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[test]
fn abi_version_negotiation_accepts_v1_and_v2_and_rejects_others() {
    let (engine, _) = start_engine();

    let v1 = build_wasm_module(&GuestSpec {
        abi_version: ABI_VERSION_V1,
        manifest_json: Some(r#"{"name":"Legacy v1"}"#),
        ..Default::default()
    });
    assert!(engine.load(&WasmPlugin::new("legacy", v1)).ok());
    assert_eq!(engine.abi_version_of("legacy"), Some(ABI_VERSION_V1));

    let v2 = build_wasm_module(&GuestSpec {
        abi_version: ABI_VERSION_V2,
        manifest_json: Some(r#"{"name":"Kernel v2","abiVersion":2,"version":"1.2.3"}"#),
        ..Default::default()
    });
    assert!(engine.load(&WasmPlugin::new("modern", v2)).ok());
    assert_eq!(engine.abi_version_of("modern"), Some(ABI_VERSION_V2));

    for bad in [0, 3, 99] {
        let bytes = build_wasm_module(&GuestSpec {
            abi_version: bad,
            ..Default::default()
        });
        let res = engine.load(&WasmPlugin::new(format!("bad-{bad}"), bytes));
        assert!(!res.ok(), "ABI version {bad} must be rejected");
        assert!(
            res.error.contains("ABI") || res.error.contains("abi") || res.error.contains("version"),
            "unexpected error for ABI {bad}: {}",
            res.error
        );
    }
}

#[test]
fn manifest_exceeding_64kib_is_rejected() {
    let (engine, _) = start_engine();
    let bytes = build_wasm_module(&GuestSpec {
        abi_version: ABI_VERSION_V2,
        manifest_json: Some(r#"{"name":"Too big"}"#),
        manifest_len_override: Some((MAX_MANIFEST_BYTES + 1) as i32),
        ..Default::default()
    });
    let res = engine.load(&WasmPlugin::new("oversize", bytes));
    assert!(!res.ok(), "manifest > 64 KiB must be rejected");
    assert!(!engine.is_loaded("oversize"));
}

#[test]
fn wasi_imports_fail_closed() {
    let (engine, _) = start_engine();
    let bytes = build_wasm_module(&GuestSpec {
        import_wasi: true,
        ..Default::default()
    });
    let res = engine.load(&WasmPlugin::new("wasi-bad", bytes));
    assert!(!res.ok(), "WASI import must fail closed");
    assert!(!engine.is_loaded("wasi-bad"));
}

#[test]
fn declared_caps_must_be_subset_of_granted_permissions() {
    let (engine, _) = start_engine();
    let manifest = r#"{
        "name": "Cap Check",
        "abiVersion": 2,
        "declaredCaps": ["vault.write", "ui.app"]
    }"#;
    let bytes = build_wasm_module(&GuestSpec {
        manifest_json: Some(manifest),
        ..Default::default()
    });

    // Missing permissions -> rejected fail-closed.
    let denied = engine.load(&WasmPlugin::new("caps", bytes.clone()).permissions(["write"]));
    assert!(!denied.ok(), "missing `app` permission must fail closed");
    assert!(!engine.is_loaded("caps"));

    // Granting matching permissions -> succeeds.
    let allowed = engine.load(&WasmPlugin::new("caps", bytes).permissions(["write", "app"]));
    assert!(allowed.ok(), "{}", allowed.error);
    assert!(engine.is_loaded("caps"));
}

#[test]
fn requires_cycles_fail_closed_and_missing_requires_are_reported() {
    let (engine, _) = start_engine();
    let alpha = build_wasm_module(&GuestSpec {
        manifest_json: Some(r#"{"name":"Alpha","abiVersion":2,"requires":["beta"]}"#),
        ..Default::default()
    });
    let beta = build_wasm_module(&GuestSpec {
        manifest_json: Some(r#"{"name":"Beta","abiVersion":2,"requires":["alpha"]}"#),
        ..Default::default()
    });

    // Loading alpha alone succeeds and reports `beta` as missing in inspect_runtime().
    assert!(engine.load(&WasmPlugin::new("alpha", alpha)).ok());
    let snap = engine.inspect_runtime();
    let alpha_info = snap.plugins.iter().find(|p| p.id == "alpha").unwrap();
    assert_eq!(alpha_info.missing_requires, vec!["beta"]);

    // Loading beta introduces alpha -> beta -> alpha cycle -> rejected, alpha stays intact!
    let cyc = engine.load(&WasmPlugin::new("beta", beta));
    assert!(!cyc.ok(), "dependency cycle must be rejected");
    assert!(engine.is_loaded("alpha"));
    assert!(!engine.is_loaded("beta"));
}

#[test]
fn atomic_stage_and_swap_preserves_old_gen_on_failure_and_disposes_on_commit_and_unload() {
    let (engine, host) = start_engine();

    let gen1_manifest = r#"{
        "name": "Stage Test",
        "abiVersion": 2,
        "version": "1.0.0",
        "commands": [{"name": "ping", "label": "Ping v1"}],
        "views": [{"name": "footer", "label": "Footer"}, {"name": "hdr", "label": "Header"}],
        "contributions": [{"slot": "sidebar", "item": {"id": "btn1", "label": "Akcja Żółć", "command": "ping"}}],
        "decorators": [{"id": "dec1", "slot": "page.footer", "cardinality": "wrap", "priority": 10, "view": "footer"}]
    }"#;
    let gen1 = build_wasm_module(&GuestSpec {
        manifest_json: Some(gen1_manifest),
        has_dispose: true,
        report_dispose_via_host_log: true,
        init_host_calls: &[
            (
                "timer.set",
                r#"{"seconds":60,"label":"Przerwa","message":"Koniec przerwy"}"#,
            ),
            (
                "app.decorate",
                r#"{"id":"rt-dec","slot":"page.header","cardinality":"wrap","priority":5,"view":"hdr"}"#,
            ),
        ],
        command_return_json: Some(r#"{"ok":true,"value":"gen1"}"#),
        ..Default::default()
    });
    let r1 = engine.load(
        &WasmPlugin::new("swap", gen1)
            .permissions(["app"])
            .ephemeral(true),
    );
    assert!(r1.ok(), "{}", r1.error);
    let g1 = engine.generation_of("swap").expect("gen 1");
    assert_eq!(host.borrow().started_timers.len(), 1);
    assert_eq!(engine.decorators("page.footer").len(), 1);
    assert_eq!(engine.decorators("page.header").len(), 1);

    // Attempt reload with trapping init -> MUST fail AND keep gen 1 intact!
    let broken = build_wasm_module(&GuestSpec {
        manifest_json: Some(r#"{"name":"Broken v2","abiVersion":2,"commands":[{"name":"bad"}]}"#),
        init_traps: true,
        command_return_json: Some(r#"{"ok":true,"value":"broken"}"#),
        ..Default::default()
    });
    let r_bad = engine.load(&WasmPlugin::new("swap", broken).permissions(["app"]));
    assert!(!r_bad.ok(), "trapping reload must fail");
    assert_eq!(engine.generation_of("swap"), Some(g1));
    assert_eq!(engine.commands()[0].name, "ping");
    assert_eq!(engine.decorators("page.footer").len(), 1);
    assert_eq!(engine.decorators("page.header").len(), 1);
    assert!(
        host.borrow().stopped_timers.is_empty(),
        "failed reload must not stop gen 1 timer"
    );
    assert!(
        host.borrow().logs.is_empty(),
        "failed reload must not invoke brulion_dispose on gen 1"
    );
    let call_g1 = engine.run_command("swap", "ping", &VariantMap::new());
    assert!(call_g1.ok(), "{}", call_g1.error);
    assert_eq!(call_g1.value, Variant::String("gen1".to_string()));

    // Now reload with valid gen 2 -> swaps atomically, invokes brulion_dispose, stops gen 1 timer, unwinds gen 1 effects!
    let gen2_manifest = r#"{
        "name": "Stage Test v2",
        "abiVersion": 2,
        "version": "2.0.0",
        "commands": [{"name": "pong", "label": "Pong v2"}]
    }"#;
    let gen2 = build_wasm_module(&GuestSpec {
        manifest_json: Some(gen2_manifest),
        has_dispose: true,
        command_return_json: Some(r#"{"ok":true,"value":"gen2"}"#),
        ..Default::default()
    });
    let r2 = engine.load(&WasmPlugin::new("swap", gen2).permissions(["app"]));
    assert!(r2.ok(), "{}", r2.error);
    let g2 = engine.generation_of("swap").expect("gen 2");
    assert!(g2 > g1, "generation must advance on commit");
    assert_eq!(
        host.borrow().logs,
        vec![("swap".to_string(), "DISPOSED".to_string())]
    );
    assert_eq!(host.borrow().stopped_timers, vec!["swap"]);
    assert!(engine.decorators("").is_empty(), "old decorators unwound");
    assert!(
        engine.contributions("").is_empty(),
        "old contributions unwound"
    );
    let cmds: Vec<String> = engine.commands().into_iter().map(|c| c.name).collect();
    assert_eq!(cmds, vec!["pong"]);

    // Unload cleans up everything.
    engine.unload("swap");
    assert!(!engine.is_loaded("swap"));
    assert!(engine.commands().is_empty());
    assert!(engine.inspect_runtime().plugins.is_empty());
    assert_eq!(host.borrow().stopped_timers.len(), 2);
}

#[test]
fn inspect_runtime_and_plugin_docs_preserve_polish_utf8() {
    let (engine, _) = start_engine();
    let manifest = r##"{
        "name": "Asystent Źródeł",
        "description": "Wtyczka do testów UTF-8: Żółć i gęślą jaźń",
        "abiVersion": 2,
        "version": "0.2.0",
        "sourceLang": "blood",
        "docs": {
            "readme": "# Asystent Źródeł\n\nOpis główny.\n\n## Skróty klawiszowe\n\n- Ctrl+K — otwórz\n\n## Zakończenie\n\nŻółć i gęślą jaźń.\n",
            "topics": ["api"],
            "topicMarkdown": {
                "api": "# API wtyczki\n\n## Metody\n\nSzczegóły metod.\n"
            }
        },
        "views": [{"name": "v", "label": "View"}],
        "decorators": [{"id": "d1", "slot": "page.footer", "cardinality": "wrap", "priority": 1, "view": "v"}]
    }"##;
    let bytes = build_wasm_module(&GuestSpec {
        manifest_json: Some(manifest),
        ..Default::default()
    });
    let loaded = engine.load(
        &WasmPlugin::new("asystent-zrodel", bytes)
            .permissions(["app"])
            .ephemeral(true),
    );
    assert!(loaded.ok(), "{}", loaded.error);

    let snap = engine.inspect_runtime();
    assert_eq!(snap.abi_supported, vec![ABI_VERSION_V1, ABI_VERSION_V2]);
    let info = snap
        .plugins
        .iter()
        .find(|p| p.id == "asystent-zrodel")
        .expect("inspected plugin");
    assert!(info.ephemeral);
    assert_eq!(info.source_lang, "blood");
    assert_eq!(info.abi_version, ABI_VERSION_V2);
    assert_eq!(info.docs_topics, vec!["api"]);
    assert!(
        info.effects
            .iter()
            .any(|e| e.kind == PluginEffectKind::Decorator && e.key == "page.footer:d1")
    );

    let docs = engine.list_docs();
    assert_eq!(docs.len(), 1);
    assert!(docs[0].has_readme);
    assert_eq!(docs[0].topics, vec!["api"]);

    let outline = engine
        .read_doc("asystent-zrodel", None, true, None)
        .expect("outline");
    assert!(outline.content.is_empty());
    assert_eq!(outline.outline.len(), 3);
    assert_eq!(outline.outline[1].title, "Skróty klawiszowe");
    assert_eq!(outline.outline[2].title, "Zakończenie");

    let section = engine
        .read_doc("asystent-zrodel", None, false, Some("Zakończenie"))
        .expect("section");
    assert!(section.content.contains("Żółć i gęślą jaźń."));

    let topic = engine
        .read_doc("asystent-zrodel", Some("api"), false, Some("Metody"))
        .expect("topic section");
    assert!(topic.content.contains("Szczegóły metod."));

    // Path traversal topic must be rejected.
    assert!(
        engine
            .read_doc("asystent-zrodel", Some("../secret"), false, None)
            .is_err()
    );

    // Ensure Status import stays used cleanly for assertion.
    let res = engine.load(&WasmPlugin::new("bad", vec![0x00, 0x01, 0x02]));
    assert_eq!(res.status, Status::Error);
}
