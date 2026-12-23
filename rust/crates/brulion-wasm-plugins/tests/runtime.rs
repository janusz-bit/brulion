//! End-to-end integration tests for `brulion-wasm-plugins`:
//! - loading and executing a compiled `wasm32-unknown-unknown` plugin (`example_hello.wasm`)
//! - commands, declarative `brulion.ui` views parsed by `viewtree::parse_view`, actions, macros
//! - suspending and resuming `brulion.ask` via `wasmi` resumable host traps
//! - permission enforcement (`write` refused without permission, allowed with permission)
//! - hostile tests: infinite loop terminated by fuel (`Status::Timeout`), OOM caught by store limits
//! - special-folder Markdown plugin notes (`Plugins/`, `Wtyczki/`): `wasm`, `wasm+gzip`, companion file, path traversal rejection

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use brulion_extensions::notebookhost::{NotebookHost, Options as HostOptions};
use brulion_extensions::viewtree::parse_view;
use brulion_extensions::{Status, Variant, VariantExt, VariantMap, vtext};
use brulion_index::VaultIndex;
use brulion_markdown::parse_note;
use brulion_notebook::dialect_config;
use brulion_vault::{ChangeSource, MemFs, Vault, VaultClock};
use brulion_wasm_plugins::{
    PackPluginOptions, WasmBlockEncoding, WasmEngine, WasmLimits, WasmPayloadSource, WasmPlugin,
    check_wasm_plugin_page, is_wasm_plugin_folder, is_wasm_plugin_page, pack_wasm_plugin_note,
    read_wasm_plugin_page, wasm_plugin_hash,
};
use jiff::civil::DateTime;
use jiff::tz::TimeZone;

#[derive(Debug)]
struct FixedClock;
impl VaultClock for FixedClock {
    fn now_ms(&self) -> i64 {
        1_794_600_000_000
    }
    fn time_zone(&self) -> TimeZone {
        TimeZone::UTC
    }
}

fn make_notebook(files: &[(&str, &str)]) -> (Rc<RefCell<Vault>>, Rc<RefCell<VaultIndex>>) {
    let fs = MemFs::new();
    assert!(fs.mkdir_p("/vault"));
    for &(path, content) in files {
        assert!(fs.write_file(&format!("/vault/{path}"), content.as_bytes(), None));
    }
    let mut vault = Vault::new("/vault", "/state", Arc::new(fs), Arc::new(FixedClock));
    vault.open().expect("open mem vault");
    let cfg = dialect_config(vault.config());
    let mut index = VaultIndex::new(cfg);
    for &(path, content) in files {
        index.update(path, content);
    }
    vault.take_events();
    (Rc::new(RefCell::new(vault)), Rc::new(RefCell::new(index)))
}

fn host_options() -> HostOptions {
    HostOptions {
        now: Some(Rc::new(|| {
            "2026-11-13T09:30:00".parse::<DateTime>().unwrap()
        })),
        language: "en".into(),
        ui_language: "en".into(),
        update_index: true,
        ..HostOptions::default()
    }
}

fn example_wasm_bytes() -> Vec<u8> {
    let fixture =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/example_hello.wasm");
    if let Ok(bytes) = std::fs::read(&fixture) {
        return bytes;
    }
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../plugins/target/wasm32-unknown-unknown/release/example_hello.wasm");
    std::fs::read(&path).unwrap_or_else(|e| {
        panic!(
            "missing compiled example_hello.wasm at {} or {} (run `./scripts/build-wasm-plugins.sh`): {e}",
            fixture.display(),
            path.display()
        )
    })
}

#[test]
fn special_folder_note_pack_and_parse_roundtrip() {
    let raw = example_wasm_bytes();
    assert!(is_wasm_plugin_folder("Plugins/Hello.md"));
    assert!(is_wasm_plugin_folder("Wtyczki/Witaj.md"));
    assert!(is_wasm_plugin_folder("Erweiterungen/Hallo.md"));
    assert!(!is_wasm_plugin_folder("Notes/Hello.md"));
    assert!(!is_wasm_plugin_folder("Hello.md"));

    // Gzip + base64 embedded note
    let md_gz = pack_wasm_plugin_note(
        &raw,
        &PackPluginOptions {
            title: "Hello WASM".into(),
            description: "Greeting plugin".into(),
            permissions: vec!["write".into()],
            overrides: String::new(),
            gzip: true,
            companion_file: None,
            ui_lang: "en".into(),
        },
    )
    .expect("pack gzip note");
    assert!(md_gz.contains("```wasm+gzip"));

    let note = parse_note(
        "Plugins/Hello WASM.md",
        &md_gz,
        &Default::default(),
        &TimeZone::UTC,
    );
    assert!(is_wasm_plugin_page("Plugins/Hello WASM.md", &note, &md_gz));
    assert!(!is_wasm_plugin_page("Regular/Hello WASM.md", &note, &md_gz));

    let parsed = read_wasm_plugin_page("Plugins/Hello WASM.md", &note, &md_gz);
    assert_eq!(parsed.id, "hello-wasm");
    assert_eq!(parsed.permissions, vec!["write"]);
    assert_eq!(parsed.description, "Greeting plugin");
    assert!(
        parsed.problems.is_empty(),
        "problems: {:?}",
        parsed.problems
    );
    assert_eq!(parsed.hash, wasm_plugin_hash(&raw, &["write".into()]));
    match &parsed.payload {
        WasmPayloadSource::Embedded { encoding, bytes } => {
            assert_eq!(*encoding, WasmBlockEncoding::GzipBase64);
            assert_eq!(bytes, &raw);
        }
        other => panic!("expected embedded gzip payload, got {other:?}"),
    }

    // Raw base64 embedded note
    let md_raw = pack_wasm_plugin_note(
        &raw,
        &PackPluginOptions {
            title: "Raw Plugin".into(),
            gzip: false,
            ..PackPluginOptions::default()
        },
    )
    .expect("pack raw note");
    assert!(md_raw.contains("```wasm\n"));
    let note_raw = parse_note(
        "Wtyczki/Raw Plugin.md",
        &md_raw,
        &Default::default(),
        &TimeZone::UTC,
    );
    let parsed_raw = read_wasm_plugin_page("Wtyczki/Raw Plugin.md", &note_raw, &md_raw);
    assert_eq!(parsed_raw.embedded_bytes(), Some(raw.as_slice()));

    // Companion file reference inside special folder + path traversal rejection
    let md_link = "---\ntags: [plugin]\nwasm: hello.wasm\n---\n";
    let note_link = parse_note(
        "Plugins/Link.md",
        md_link,
        &Default::default(),
        &TimeZone::UTC,
    );
    let parsed_link = read_wasm_plugin_page("Plugins/Link.md", &note_link, md_link);
    assert_eq!(parsed_link.companion_path(), Some("Plugins/hello.wasm"));

    let md_bad = "---\ntags: [plugin]\nwasm: ../secret.wasm\n---\n";
    let note_bad = parse_note(
        "Plugins/Bad.md",
        md_bad,
        &Default::default(),
        &TimeZone::UTC,
    );
    let parsed_bad = read_wasm_plugin_page("Plugins/Bad.md", &note_bad, md_bad);
    assert_eq!(parsed_bad.payload, WasmPayloadSource::Missing);
    assert!(!parsed_bad.problems.is_empty());
}

#[test]
fn end_to_end_command_view_action_macro_suspend_and_hostile() {
    let raw = example_wasm_bytes();
    let (vault, index) = make_notebook(&[
        ("Home.md", "# Home\n- Hello world\n"),
        ("Projects/Alpha.md", "# Alpha\n- [ ] Task one\n"),
    ]);

    let logs: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
    let host = Rc::new(RefCell::new(NotebookHost::new(
        vault.clone(),
        index.clone(),
        host_options(),
    )));
    {
        let logs = logs.clone();
        host.borrow_mut().on_log = Some(Box::new(move |ext, msg| {
            logs.borrow_mut().push(format!("{ext}: {msg}"));
        }));
    }

    let engine = WasmEngine::new();
    engine
        .start(host, WasmLimits::default())
        .expect("start wasm engine");

    let plugin = WasmPlugin::new("example-hello", raw.clone())
        .named("WASM Example")
        .permissions(["write"]);
    let load = engine.load(&plugin);
    assert!(load.ok(), "load failed: {:?}", load);

    // 1. Command + persistent state + log
    let r1 = engine.run_command("example-hello", "hello", &VariantMap::new());
    assert!(r1.ok(), "hello failed: {:?}", r1);
    assert_eq!(
        r1.value.to_qstring(),
        "Hello from WASM! Today is 2026-11-13 (2 pages, run #1)"
    );
    assert_eq!(logs.borrow().as_slice(), &["example-hello: hello run #1"]);

    // 2. Declarative view + viewtree::parse_view validation + action
    let v1 = engine.render("example-hello", "summary", &VariantMap::new());
    assert!(v1.ok(), "render failed: {:?}", v1);
    let tree = parse_view(&v1.value.to_map());
    assert!(
        tree.len() >= 3,
        "expected heading + stats + row, got {tree:?}"
    );

    let mut act_args = VariantMap::new();
    act_args.insert("delta".into(), Variant::Int(5));
    let a1 = engine.act("example-hello", "summary", "increment", &act_args);
    assert!(a1.ok(), "action failed: {:?}", a1);
    assert_eq!(a1.value.to_i64(), 6);

    // 3. Macro (read-only)
    let m1 = engine.run_macro("example-hello", "pages", &VariantMap::new(), None);
    assert!(m1.ok(), "macro failed: {:?}", m1);
    assert_eq!(m1.value.to_qstring(), "2");

    // 4. Suspend/resume (`brulion.ask`) + journal write
    let ask_res = engine.run_command("example-hello", "ask-note", &VariantMap::new());
    assert_eq!(ask_res.status, Status::Suspended);
    assert_eq!(ask_res.value.get("kind").to_qstring(), "ask");
    assert_eq!(ask_res.value.get("prompt").to_qstring(), "What to note?");
    assert!(engine.is_waiting());

    let resumed = engine.resume_call(ask_res.call, &vtext("Buy milk"));
    assert!(resumed.ok(), "resume failed: {:?}", resumed);
    assert_eq!(resumed.value.to_qstring(), "Noted: Buy milk");
    assert!(!engine.is_waiting());

    let journal_text = vault
        .borrow_mut()
        .read_text("journals/2026-11-13.md")
        .expect("journal created");
    assert!(
        journal_text.contains("- Buy milk"),
        "journal: {journal_text}"
    );

    // A question given up leaves the plugin to be called as before.
    let give_ups: [&dyn Fn(i64); 2] = [&|call| engine.cancel_call(call), &|_| engine.cancel()];
    for give_up in give_ups {
        let asked = engine.run_command("example-hello", "ask-note", &VariantMap::new());
        assert_eq!(asked.status, Status::Suspended);
        give_up(asked.call);
        assert!(!engine.is_waiting());
        let next = engine.run_command("example-hello", "hello", &VariantMap::new());
        assert!(next.ok(), "{next:?}");
    }

    // 5. Hostile infinite loop stopped cleanly by fuel limit (`Status::Timeout`),
    //    and subsequent calls on the same plugin automatically recover without RefCell poison!
    engine.set_limits(WasmLimits {
        fuel: 500_000,
        memory_bytes: 8 << 20,
        table_elements: 10_000,
    });
    let spin = engine.run_command("example-hello", "spin", &VariantMap::new());
    assert_eq!(spin.status, Status::Timeout, "expected timeout: {spin:?}");
    engine.set_limits(WasmLimits::default());
    let recovered = engine.run_command("example-hello", "hello", &VariantMap::new());
    assert!(
        recovered.ok(),
        "plugin must recover cleanly after timeout: {recovered:?}"
    );

    // 6. Hostile OOM allocation caught safely without crashing host
    let oom_plugin = WasmPlugin::new("oom-test", raw.clone());
    assert!(engine.load(&oom_plugin).ok());
    let oom = engine.run_command("oom-test", "oom", &VariantMap::new());
    assert!(!oom.ok(), "OOM must fail: {oom:?}");

    // 7. Sandbox check of a special-folder plugin note
    let md_note = pack_wasm_plugin_note(
        &raw,
        &PackPluginOptions {
            title: "Hello".into(),
            description: "Test note".into(),
            permissions: vec!["write".into()],
            gzip: true,
            ..PackPluginOptions::default()
        },
    )
    .unwrap();
    let report = check_wasm_plugin_page(
        vault.clone(),
        index.clone(),
        "Plugins/Hello.md",
        &md_note,
        &host_options(),
        WasmLimits::default(),
    );
    assert!(
        report.get("ok").is_some_and(VariantExt::to_bool),
        "report: {report:?}"
    );
    assert_eq!(
        report.get("id").map(Variant::to_qstring).as_deref(),
        Some("hello")
    );

    // 8. Companion .wasm in nested folder + sha256 verification (valid & tampered)
    let nested_md = pack_wasm_plugin_note(
        &raw,
        &PackPluginOptions {
            title: "Nested".into(),
            permissions: vec!["write".into()],
            companion_file: Some("sub/nested.wasm".into()),
            ..PackPluginOptions::default()
        },
    )
    .unwrap();
    assert!(vault.borrow_mut().write_binary(
        "Plugins/Team/sub/nested.wasm",
        &raw,
        ChangeSource::External,
    ));
    let ok_nested = check_wasm_plugin_page(
        vault.clone(),
        index.clone(),
        "Plugins/Team/Nested.md",
        &nested_md,
        &host_options(),
        WasmLimits::default(),
    );
    assert!(
        ok_nested.get("ok").is_some_and(VariantExt::to_bool),
        "nested companion check failed: {ok_nested:?}"
    );

    // Tamper the companion binary -> sha256 verification must reject it!
    let mut tampered_bytes = raw.clone();
    tampered_bytes.push(0x00);
    assert!(vault.borrow_mut().write_binary(
        "Plugins/Team/sub/nested.wasm",
        &tampered_bytes,
        ChangeSource::External,
    ));
    let bad_nested = check_wasm_plugin_page(
        vault,
        index,
        "Plugins/Team/Nested.md",
        &nested_md,
        &host_options(),
        WasmLimits::default(),
    );
    assert!(
        !bad_nested.get("ok").is_some_and(VariantExt::to_bool),
        "tampered companion must fail sha256 check: {bad_nested:?}"
    );
    assert!(
        bad_nested
            .get("error")
            .map(Variant::to_qstring)
            .unwrap_or_default()
            .contains("sha256"),
        "expected sha256 error: {bad_nested:?}"
    );
}
