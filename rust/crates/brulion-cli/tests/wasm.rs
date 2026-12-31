//! End-to-end tests for `brulion-cli wasm list | pack | check | run` over temporary notebooks.

use std::io::Cursor;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use brulion_cli::{Context, Streams, run};
use brulion_qtjson::{Object, Value, parse};

static COUNTER: AtomicU64 = AtomicU64::new(0);

struct TempVault {
    dir: PathBuf,
}

impl TempVault {
    fn new() -> Self {
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("brulion-cli-wasm-test-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp vault dir");
        std::fs::write(dir.join("Welcome.md"), "# Welcome\n- Hello world\n").expect("seed note");
        Self { dir }
    }

    fn path_str(&self) -> String {
        self.dir.to_string_lossy().into_owned()
    }
}

impl Drop for TempVault {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn run_cli(vault: &TempVault, words: &[&str]) -> (i32, Object) {
    let vault_path = vault.path_str();
    let mut argv = vec![
        "brulion-cli".to_owned(),
        "--vault".to_owned(),
        vault_path,
        "--lang".to_owned(),
        "en".to_owned(),
        "--now".to_owned(),
        "2026-11-13 09:30".to_owned(),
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

fn fixture_wasm_path() -> String {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../brulion-wasm-plugins/tests/fixtures/example_hello.wasm")
        .to_string_lossy()
        .into_owned()
}

#[test]
fn wasm_pack_list_check_and_run_end_to_end() {
    let vault = TempVault::new();
    let fixture = fixture_wasm_path();

    // 1. Pack example_hello.wasm into Plugins/Hello.md (embedded ```wasm+gzip).
    let (code, pack_out) = run_cli(
        &vault,
        &[
            "wasm",
            "pack",
            &fixture,
            "--title",
            "Hello",
            "--description",
            "Example plugin",
            "--permissions",
            "write",
        ],
    );
    assert_eq!(code, 0, "wasm pack failed: {pack_out:?}");
    let pack_res = pack_out.value("result");
    assert_eq!(pack_res.get("path").to_qstring(), "Plugins/Hello.md");
    assert!(vault.dir.join("Plugins/Hello.md").is_file());

    // 2. List shows the 4 built-ins plus the newly packed user plugin note.
    let (code, list_out) = run_cli(&vault, &["wasm", "list"]);
    assert_eq!(code, 0, "wasm list failed: {list_out:?}");
    let plugins = list_out.value("result").get("plugins");
    let list_json = format!("{plugins:?}");
    assert!(list_json.contains("nawyki"));
    assert!(list_json.contains("silownia"));
    assert!(list_json.contains("fiszki"));
    assert!(list_json.contains("asystent"));
    assert!(list_json.contains("Plugins/Hello.md"));

    // 3. Check validates both a built-in and the user special-folder WASM note.
    let (code, check_builtin) = run_cli(&vault, &["wasm", "check", "nawyki"]);
    assert_eq!(code, 0, "wasm check nawyki failed: {check_builtin:?}");
    assert_eq!(check_builtin.value("result").get("ok"), &Value::Bool(true));

    let (code, check_user) = run_cli(&vault, &["wasm", "check", "Hello"]);
    assert_eq!(code, 0, "wasm check Hello failed: {check_user:?}");
    assert_eq!(check_user.value("result").get("ok"), &Value::Bool(true));

    // 4. Run executes command + view + view action in a dry-run sandbox.
    let (code, run_cmd) = run_cli(&vault, &["wasm", "run", "Hello", "hello"]);
    assert_eq!(code, 0, "wasm run command failed: {run_cmd:?}");
    assert!(
        run_cmd
            .value("result")
            .get("value")
            .to_qstring()
            .contains("Hello from WASM!"),
        "unexpected value: {run_cmd:?}"
    );

    let (code, run_view) = run_cli(&vault, &["wasm", "run", "Hello", "--view", "summary"]);
    assert_eq!(code, 0, "wasm run view failed: {run_view:?}");
    assert_eq!(run_view.value("result").get("status").to_qstring(), "ok");

    // 5. Companion --link mode writes Plugins/Linked.md + Plugins/example_hello.wasm.
    let (code, link_out) = run_cli(
        &vault,
        &["wasm", "pack", &fixture, "--title", "Linked", "--link"],
    );
    assert_eq!(code, 0, "wasm pack --link failed: {link_out:?}");
    assert!(vault.dir.join("Plugins/Linked.md").is_file());
    assert!(vault.dir.join("Plugins/linked.wasm").is_file());
    let (code, check_linked) = run_cli(&vault, &["wasm", "check", "Linked"]);
    assert_eq!(code, 0, "wasm check Linked failed: {check_linked:?}");
    assert_eq!(check_linked.value("result").get("ok"), &Value::Bool(true));
}

#[test]
fn wasm_inspect_docs_and_app_load_wasm_validation() {
    let vault = TempVault::new();

    // 1. wasm inspect returns runtime metadata and ABI [1, 2].
    let (code, inspect_out) = run_cli(&vault, &["wasm", "inspect"]);
    assert_eq!(code, 0, "wasm inspect failed: {inspect_out:?}");
    let res = inspect_out.value("result");
    assert!(res.get("runtime").to_qstring().contains("wasmi"));
    let plugins_json = format!("{:?}", res.get("plugins"));
    assert!(plugins_json.contains("nawyki"));

    // 2. wasm docs lists plugins and reads outline + section for built-in plugin.
    let (code, list_out) = run_cli(&vault, &["wasm", "docs"]);
    assert_eq!(code, 0, "wasm docs list failed: {list_out:?}");
    assert!(format!("{:?}", list_out.value("result").get("plugins")).contains("nawyki"));

    let (code, outline_out) = run_cli(&vault, &["wasm", "docs", "nawyki", "--outline"]);
    assert_eq!(code, 0, "wasm docs outline failed: {outline_out:?}");
    assert_eq!(outline_out.value("result").get("id").to_qstring(), "nawyki");

    let (code, traversal_out) = run_cli(&vault, &["wasm", "docs", "nawyki", "--topic", "../x"]);
    assert_ne!(code, 0, "path traversal topic must fail: {traversal_out:?}");

    // 3. app load --wasm validates mutual exclusivity, missing file, and WASM magic header.
    let bad_wasm = vault.dir.join("not-wasm.bin");
    std::fs::write(&bad_wasm, b"not a wasm module at all").unwrap();
    let (code, bad_out) = run_cli(
        &vault,
        &[
            "app",
            "load",
            "test-bad",
            "--wasm",
            &bad_wasm.to_string_lossy(),
        ],
    );
    assert_ne!(code, 0, "invalid WASM header must fail: {bad_out:?}");
    assert_eq!(
        bad_out.value("error").get("code").to_qstring(),
        "invalid_wasm"
    );

    let (code, both_out) = run_cli(
        &vault,
        &[
            "app",
            "load",
            "test-both",
            "--wasm",
            &fixture_wasm_path(),
            "--code",
            "return 1",
        ],
    );
    assert_ne!(code, 0, "both --wasm and --code must fail: {both_out:?}");
}
