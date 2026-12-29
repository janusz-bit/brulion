//! Fail-first regression tests for companion `.wasm` TOCTOU, size bounds (`MAX_WASM_BYTES`),
//! and `WasmPluginPage::verify_bytes` enforcement across `brulion-app-shell`
//! (`ext_overlay.rs`, `views.rs`, `shell.rs`, and `extensions_m9b.rs`).

use std::collections::BTreeMap;
use std::io::Read;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use brulion_app_shell::{
    AppShell, ExtensionApproveVersionResult, ExtensionSandboxRenderViewResult,
    ExtensionsListResult, ExtensionsRunCommandResult, PlatformKind, ShellConfig, UiLanguage,
    approval_fingerprint_bytes,
};
use brulion_host::testing::FixedClock;
use brulion_vault::{CreateError, FsWriter, MemFs, Meta, Replaced, VaultFs};
use brulion_wasm_plugins::{MAX_WASM_BYTES, PackPluginOptions, pack_wasm_plugin_note};
use jiff::civil::date;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

fn example_hello_wasm() -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../brulion-wasm-plugins/tests/fixtures/example_hello.wasm");
    std::fs::read(&path).expect("read example_hello.wasm fixture")
}

fn nawyki_wasm() -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../brulion-wasm-plugins/builtin/nawyki.wasm");
    std::fs::read(&path).expect("read nawyki.wasm fixture")
}

/// Custom `VaultFs` wrapper around [`MemFs`] that counts reads of one watched companion `.wasm`
/// path and replaces the returned bytes starting at the `swap_on_read`-th read (simulating a
/// sync replacing a companion `.wasm` binary between approval verification and module loading).
struct SwappingVaultFs {
    inner: Arc<MemFs>,
    watch_path: String,
    replacement: Vec<u8>,
    reads: AtomicUsize,
    /// When non-zero, reads with 1-based count `>= swap_on_read` return `replacement`.
    swap_on_read: AtomicUsize,
}

impl SwappingVaultFs {
    fn new(inner: Arc<MemFs>, watch_path: impl Into<String>, replacement: Vec<u8>) -> Arc<Self> {
        Arc::new(Self {
            inner,
            watch_path: watch_path.into(),
            replacement,
            reads: AtomicUsize::new(0),
            swap_on_read: AtomicUsize::new(0),
        })
    }

    fn reset_reads(&self) {
        self.reads.store(0, Ordering::SeqCst);
    }

    fn arm_swap_on_read(&self, nth: usize) {
        self.swap_on_read.store(nth, Ordering::SeqCst);
    }

    fn read_count(&self) -> usize {
        self.reads.load(Ordering::SeqCst)
    }

    fn maybe_intercept(
        &self,
        path: &str,
        limit: Option<u64>,
    ) -> Option<Result<Option<Vec<u8>>, String>> {
        if path != self.watch_path {
            return None;
        }
        let n = self.reads.fetch_add(1, Ordering::SeqCst) + 1;
        let swap_at = self.swap_on_read.load(Ordering::SeqCst);
        if swap_at > 0 && n >= swap_at {
            if let Some(lim) = limit
                && (self.replacement.len() as u64) > lim
            {
                return Some(Ok(None));
            }
            return Some(Ok(Some(self.replacement.clone())));
        }
        None
    }
}

impl VaultFs for SwappingVaultFs {
    fn metadata(&self, path: &str) -> Option<Meta> {
        self.inner.metadata(path)
    }

    fn canonical_path(&self, path: &str) -> Option<String> {
        self.inner.canonical_path(path)
    }

    fn read_dir(&self, path: &str) -> Result<Vec<String>, String> {
        self.inner.read_dir(path)
    }

    fn read(&self, path: &str, limit: u64) -> Result<Option<Vec<u8>>, String> {
        if let Some(swapped) = self.maybe_intercept(path, Some(limit)) {
            return swapped;
        }
        self.inner.read(path, limit)
    }

    fn open_read(&self, path: &str) -> Result<Box<dyn Read + Send>, String> {
        if let Some(swapped) = self.maybe_intercept(path, None) {
            let bytes = swapped?.unwrap_or_default();
            return Ok(Box::new(std::io::Cursor::new(bytes)));
        }
        self.inner.open_read(path)
    }

    fn create_new(&self, path: &str) -> Result<Box<dyn FsWriter>, CreateError> {
        self.inner.create_new(path)
    }

    fn create_truncate(&self, path: &str) -> Result<Box<dyn FsWriter>, String> {
        self.inner.create_truncate(path)
    }

    fn sync_file(&self, path: &str) -> Result<(), String> {
        self.inner.sync_file(path)
    }

    fn copy_permissions(&self, from: &str, to: &str) {
        self.inner.copy_permissions(from, to)
    }

    fn rename(&self, from: &str, to: &str) -> bool {
        self.inner.rename(from, to)
    }

    fn replace(&self, from: &str, to: &str) -> Replaced {
        self.inner.replace(from, to)
    }

    fn remove_file(&self, path: &str) -> bool {
        self.inner.remove_file(path)
    }

    fn remove_dir(&self, path: &str) -> bool {
        self.inner.remove_dir(path)
    }

    fn remove_dir_all(&self, path: &str) -> bool {
        self.inner.remove_dir_all(path)
    }

    fn create_dir(&self, path: &str) -> bool {
        self.inner.create_dir(path)
    }

    fn create_dir_all(&self, path: &str) -> bool {
        self.inner.create_dir_all(path)
    }

    fn storage_id(&self, path: &str) -> String {
        self.inner.storage_id(path)
    }

    fn syncs(&self) -> bool {
        self.inner.syncs()
    }

    fn monotonic_ns(&self) -> u64 {
        self.inner.monotonic_ns()
    }

    fn sleep_ms(&self, ms: u64) {
        self.inner.sleep_ms(ms)
    }
}

fn new_shell(fs: Arc<dyn VaultFs>, language: UiLanguage) -> AppShell {
    let now = date(2026, 12, 29).at(10, 0, 0, 0);
    AppShell::new(
        fs,
        Arc::new(FixedClock::new(now, 1_798_534_800_000)),
        ShellConfig {
            platform: PlatformKind::Web,
            language,
            vault_path: Some("/vault".to_owned()),
            ..ShellConfig::default()
        },
    )
}

fn rpc<T: DeserializeOwned>(shell: &mut AppShell, method: &str, params: Value) -> T {
    let answer = shell
        .handle_rpc(method, params)
        .unwrap_or_else(|e| panic!("{method}: {e:?}"));
    serde_json::from_value(answer).unwrap_or_else(|e| panic!("{method}: {e}"))
}

/// Seeds a Polish companion plugin note `Wtyczki/Zażółć.md` pointing to `Wtyczki/zażółć.wasm`
/// holding `example_hello.wasm`, approves and enables it, and returns the backing `MemFs` plus
/// the enabled-extensions map ready to mount on a cold `AppShell`.
fn setup_approved_polish_companion() -> (Arc<MemFs>, BTreeMap<String, bool>, String) {
    let fs = Arc::new(MemFs::new());
    fs.mkdir_p("/vault/Wtyczki");
    fs.mkdir_p("/vault/journals");
    fs.write_file("/vault/journals/2026-12-29.md", b"- Start dnia\n", None);

    let approved_wasm = example_hello_wasm();
    fs.write_file("/vault/Wtyczki/zażółć.wasm", &approved_wasm, None);
    let note_md = pack_wasm_plugin_note(
        &approved_wasm,
        &PackPluginOptions {
            title: "Zażółć".into(),
            description: "Wtyczka testowa z polskimi znakami".into(),
            permissions: vec!["write".into()],
            overrides: String::new(),
            gzip: false,
            companion_file: Some("Wtyczki/zażółć.wasm".into()),
            ui_lang: "pl".into(),
        },
    )
    .expect("pack Polish companion note");
    fs.write_file("/vault/Wtyczki/Zażółć.md", note_md.as_bytes(), None);

    let ext_id = "wasm:Wtyczki/Zażółć.md".to_owned();
    let mut setup_shell = new_shell(Arc::clone(&fs) as Arc<dyn VaultFs>, UiLanguage::Pl);
    let _: Value = rpc(
        &mut setup_shell,
        "extensions.toggle",
        json!({ "id": ext_id, "enabled": true }),
    );
    let approved: ExtensionApproveVersionResult = rpc(
        &mut setup_shell,
        "extensions.approveVersion",
        json!({ "id": ext_id, "expectedHash": "" }),
    );
    assert_eq!(approved.outcome, "ok");

    let enabled = setup_shell.extension_enabled_snapshot();
    (fs, enabled, ext_id)
}

#[test]
fn companion_wasm_list_and_overlay_read_once_and_never_inspect_swapped_binary() {
    let (mem, enabled, ext_id) = setup_approved_polish_companion();
    let swapping = SwappingVaultFs::new(mem, "/vault/Wtyczki/zażółć.wasm", nawyki_wasm());

    let mut shell = new_shell(Arc::clone(&swapping) as Arc<dyn VaultFs>, UiLanguage::Pl);
    shell.restore_extension_enabled(enabled);

    swapping.reset_reads();
    swapping.arm_swap_on_read(2);

    let listed: ExtensionsListResult = rpc(&mut shell, "extensions.list", json!({}));
    assert_eq!(
        swapping.read_count(),
        1,
        "extensions.list must read companion .wasm at most once (no double-read TOCTOU)"
    );

    let ext = listed
        .extensions
        .iter()
        .find(|e| e.id == ext_id)
        .expect("Polish companion plugin listed");
    assert!(ext.trusted, "approved companion plugin must stay trusted");
    assert!(ext.enabled, "enabled companion plugin must stay enabled");
    assert!(
        ext.commands.iter().any(|c| c.id == "hello"),
        "expected approved example_hello command 'hello', got: {:?}",
        ext.commands
    );
    assert!(
        !ext.commands
            .iter()
            .any(|c| c.id == "add" || c.id == "toggle"),
        "unapproved replacement nawyki.wasm commands leaked into extensions.list: {:?}",
        ext.commands
    );

    let overlay = listed.overlay.expect("overlay present");
    let own_cmds: Vec<&str> = overlay
        .commands
        .iter()
        .filter(|c| c.extension == ext_id)
        .map(|c| c.command_id.as_str())
        .collect();
    assert!(
        own_cmds.contains(&"hello"),
        "expected approved overlay command 'hello', got: {own_cmds:?}"
    );
    assert!(
        !own_cmds.contains(&"add") && !own_cmds.contains(&"toggle"),
        "unapproved replacement nawyki.wasm commands leaked into overlay: {own_cmds:?}"
    );
}

#[test]
fn companion_wasm_sandbox_render_view_reads_once_and_never_executes_swapped_binary() {
    let (mem, enabled, ext_id) = setup_approved_polish_companion();
    let swapping = SwappingVaultFs::new(mem, "/vault/Wtyczki/zażółć.wasm", nawyki_wasm());

    let mut shell = new_shell(Arc::clone(&swapping) as Arc<dyn VaultFs>, UiLanguage::Pl);
    shell.restore_extension_enabled(enabled);

    swapping.reset_reads();
    swapping.arm_swap_on_read(2);

    let rendered: ExtensionSandboxRenderViewResult = rpc(
        &mut shell,
        "extensions.sandboxRenderView",
        json!({ "extensionId": ext_id, "viewId": "overview" }),
    );
    assert_eq!(
        swapping.read_count(),
        1,
        "extensions.sandboxRenderView must read companion .wasm at most once (no double-read TOCTOU)"
    );
    assert!(
        rendered.ok,
        "expected approved example_hello 'overview' view to succeed, got error: {:?}",
        rendered.error
    );
    let root_text = rendered.root.to_string();
    assert!(
        root_text.contains("Hello") || root_text.contains("Runs") || root_text.contains("Pages"),
        "expected approved example_hello view output, got: {root_text}"
    );
}

#[test]
fn companion_wasm_run_command_reads_once_and_never_executes_swapped_binary() {
    let (mem, enabled, ext_id) = setup_approved_polish_companion();
    let swapping = SwappingVaultFs::new(mem, "/vault/Wtyczki/zażółć.wasm", nawyki_wasm());

    let mut shell = new_shell(Arc::clone(&swapping) as Arc<dyn VaultFs>, UiLanguage::Pl);
    shell.restore_extension_enabled(enabled);

    swapping.reset_reads();
    swapping.arm_swap_on_read(2);

    let ran: ExtensionsRunCommandResult = rpc(
        &mut shell,
        "extensions.runCommand",
        json!({ "extensionId": ext_id, "commandId": "hello" }),
    );
    assert_eq!(
        swapping.read_count(),
        1,
        "extensions.runCommand must read companion .wasm at most once (no double-read TOCTOU)"
    );
    assert!(
        ran.ok,
        "expected approved example_hello 'hello' command to succeed, got: {}",
        ran.message
    );
    assert!(
        ran.message.contains("run #1"),
        "expected approved example_hello command output, got: {}",
        ran.message
    );
}

fn seed_approval_file(fs: &MemFs, rel_path: &str, note_md: &str, companion_bytes: Option<&[u8]>) {
    fs.mkdir_p("/vault/.brulion");
    let hash = approval_fingerprint_bytes(note_md, companion_bytes);
    let id = format!("wasm:{rel_path}");
    let approvals = json!({
        "approvals": {
            rel_path: {
                "hash": hash,
                "source": note_md,
                "permissions": ["write"],
                "approvedAtMs": 1_798_534_800_000_i64
            },
            id: {
                "hash": hash,
                "source": note_md,
                "permissions": ["write"],
                "approvedAtMs": 1_798_534_800_000_i64
            }
        }
    });
    fs.write_file(
        "/vault/.brulion/ext-approvals.json",
        approvals.to_string().as_bytes(),
        None,
    );
}

#[test]
fn oversized_companion_wasm_exceeding_max_wasm_bytes_is_refused() {
    let fs = Arc::new(MemFs::new());
    fs.mkdir_p("/vault/Wtyczki");
    let rel_path = "Wtyczki/ZaDuża.md";
    let ext_id = format!("wasm:{rel_path}");
    let note_md =
        "---\ntags: [plugin, wasm]\nwasm: zaduża.wasm\npermissions: [write]\n---\n\n# ZaDuża\n";
    fs.write_file("/vault/Wtyczki/ZaDuża.md", note_md.as_bytes(), None);

    let mut oversized = vec![0u8; MAX_WASM_BYTES + 1];
    oversized[..8].copy_from_slice(&[0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]);
    fs.write_file("/vault/Wtyczki/zaduża.wasm", &oversized, None);

    // Even if `.brulion/ext-approvals.json` carries a note-only digest (which the old
    // `resolve_companion_wasm_bytes` matched when `fs.read` returned `Ok(None)`!) or the digest
    // of the oversized bytes, every shell entry point must refuse it cleanly.
    for companion_for_seed in [None, Some(oversized.as_slice())] {
        seed_approval_file(&fs, rel_path, note_md, companion_for_seed);

        let mut shell = new_shell(Arc::clone(&fs) as Arc<dyn VaultFs>, UiLanguage::Pl);
        let mut enabled = BTreeMap::new();
        enabled.insert(format!("/vault::{ext_id}"), true);
        shell.restore_extension_enabled(enabled);

        let listed: ExtensionsListResult = rpc(&mut shell, "extensions.list", json!({}));
        let ext = listed
            .extensions
            .iter()
            .find(|e| e.id == ext_id)
            .expect("oversized plugin listed");
        assert!(
            !ext.trusted,
            "oversized companion .wasm must never report trusted=true"
        );
        assert!(ext.commands.is_empty());

        let rendered: ExtensionSandboxRenderViewResult = rpc(
            &mut shell,
            "extensions.sandboxRenderView",
            json!({ "extensionId": ext_id, "viewId": "overview" }),
        );
        assert!(!rendered.ok, "oversized companion view must be refused");
        assert!(
            rendered
                .error
                .as_deref()
                .unwrap_or("")
                .contains("maximum size"),
            "expected maximum size error in sandboxRenderView, got: {:?}",
            rendered.error
        );

        let ran: ExtensionsRunCommandResult = rpc(
            &mut shell,
            "extensions.runCommand",
            json!({ "extensionId": ext_id, "commandId": "hello" }),
        );
        assert!(!ran.ok, "oversized companion command must be refused");
        assert!(
            ran.message.contains("maximum size"),
            "expected maximum size error in runCommand, got: {}",
            ran.message
        );

        let approve_err = shell.handle_rpc(
            "extensions.approveVersion",
            json!({ "id": ext_id, "expectedHash": "" }),
        );
        assert!(
            approve_err.is_err(),
            "extensions.approveVersion must refuse oversized companion .wasm"
        );
    }
}

#[test]
fn companion_wasm_failing_frontmatter_sha256_verify_bytes_is_refused() {
    let fs = Arc::new(MemFs::new());
    fs.mkdir_p("/vault/Wtyczki");
    let rel_path = "Wtyczki/ZłyHash.md";
    let ext_id = format!("wasm:{rel_path}");
    let wrong_sha = "0".repeat(64);
    let note_md = format!(
        "---\ntags: [plugin, wasm]\nwasm: złyhash.wasm\nsha256: {wrong_sha}\npermissions: [write]\n---\n\n# ZłyHash\n"
    );
    let wasm_bytes = example_hello_wasm();
    fs.write_file("/vault/Wtyczki/ZłyHash.md", note_md.as_bytes(), None);
    fs.write_file("/vault/Wtyczki/złyhash.wasm", &wasm_bytes, None);

    // Pre-seed a matching device approval hash so this specifically verifies
    // `WasmPluginPage::verify_bytes` enforcement even when device approval matches.
    seed_approval_file(&fs, rel_path, &note_md, Some(&wasm_bytes));

    let mut shell = new_shell(Arc::clone(&fs) as Arc<dyn VaultFs>, UiLanguage::Pl);
    let mut enabled = BTreeMap::new();
    enabled.insert(format!("/vault::{ext_id}"), true);
    shell.restore_extension_enabled(enabled);

    let listed: ExtensionsListResult = rpc(&mut shell, "extensions.list", json!({}));
    let ext = listed
        .extensions
        .iter()
        .find(|e| e.id == ext_id)
        .expect("mismatched-sha256 plugin listed");
    assert!(
        !ext.trusted,
        "companion .wasm failing verify_bytes must never report trusted=true"
    );
    assert!(
        ext.commands.is_empty(),
        "companion .wasm failing verify_bytes must never be inspected: {:?}",
        ext.commands
    );

    let rendered: ExtensionSandboxRenderViewResult = rpc(
        &mut shell,
        "extensions.sandboxRenderView",
        json!({ "extensionId": ext_id, "viewId": "overview" }),
    );
    assert!(
        !rendered.ok,
        "companion .wasm failing verify_bytes must be refused in sandboxRenderView"
    );
    assert!(
        rendered.error.as_deref().unwrap_or("").contains("sha256"),
        "expected sha256 error in sandboxRenderView, got: {:?}",
        rendered.error
    );

    let ran: ExtensionsRunCommandResult = rpc(
        &mut shell,
        "extensions.runCommand",
        json!({ "extensionId": ext_id, "commandId": "hello" }),
    );
    assert!(
        !ran.ok,
        "companion .wasm failing verify_bytes must be refused in runCommand"
    );
    assert!(
        ran.message.contains("sha256"),
        "expected sha256 error in runCommand, got: {}",
        ran.message
    );

    let approve_err = shell.handle_rpc(
        "extensions.approveVersion",
        json!({ "id": ext_id, "expectedHash": "" }),
    );
    assert!(
        approve_err.is_err(),
        "extensions.approveVersion must refuse companion .wasm failing verify_bytes"
    );
}

#[test]
fn tampered_or_missing_companion_wasm_is_refused_in_single_read() {
    let (mem, enabled, ext_id) = setup_approved_polish_companion();

    // 1. Replace companion `.wasm` on disk with unapproved binary before any RPC runs.
    mem.write_file("/vault/Wtyczki/zażółć.wasm", &nawyki_wasm(), None);
    let swapping = SwappingVaultFs::new(
        Arc::clone(&mem),
        "/vault/Wtyczki/zażółć.wasm",
        example_hello_wasm(),
    );
    let mut shell = new_shell(Arc::clone(&swapping) as Arc<dyn VaultFs>, UiLanguage::Pl);
    shell.restore_extension_enabled(enabled.clone());

    swapping.reset_reads();
    swapping.arm_swap_on_read(2);
    let listed: ExtensionsListResult = rpc(&mut shell, "extensions.list", json!({}));
    assert_eq!(swapping.read_count(), 1);
    let ext = listed
        .extensions
        .iter()
        .find(|e| e.id == ext_id)
        .expect("listed");
    assert!(!ext.trusted);
    assert!(ext.commands.is_empty());

    swapping.reset_reads();
    let rendered: ExtensionSandboxRenderViewResult = rpc(
        &mut shell,
        "extensions.sandboxRenderView",
        json!({ "extensionId": ext_id, "viewId": "overview" }),
    );
    assert_eq!(swapping.read_count(), 1);
    assert!(!rendered.ok);

    swapping.reset_reads();
    let ran: ExtensionsRunCommandResult = rpc(
        &mut shell,
        "extensions.runCommand",
        json!({ "extensionId": ext_id, "commandId": "hello" }),
    );
    assert_eq!(swapping.read_count(), 1);
    assert!(!ran.ok);

    // 2. Delete companion `.wasm` completely -> refused everywhere (never falls back to note-only hash).
    assert!(mem.remove_file("/vault/Wtyczki/zażółć.wasm"));
    let mut shell2 = new_shell(Arc::clone(&mem) as Arc<dyn VaultFs>, UiLanguage::Pl);
    shell2.restore_extension_enabled(enabled);

    let listed2: ExtensionsListResult = rpc(&mut shell2, "extensions.list", json!({}));
    let ext2 = listed2
        .extensions
        .iter()
        .find(|e| e.id == ext_id)
        .expect("listed");
    assert!(!ext2.trusted);
    assert!(ext2.commands.is_empty());

    let rendered2: ExtensionSandboxRenderViewResult = rpc(
        &mut shell2,
        "extensions.sandboxRenderView",
        json!({ "extensionId": ext_id, "viewId": "overview" }),
    );
    assert!(!rendered2.ok);
    assert!(
        rendered2
            .error
            .as_deref()
            .unwrap_or("")
            .contains("Companion .wasm file not found"),
        "expected missing companion error, got: {:?}",
        rendered2.error
    );

    let ran2: ExtensionsRunCommandResult = rpc(
        &mut shell2,
        "extensions.runCommand",
        json!({ "extensionId": ext_id, "commandId": "hello" }),
    );
    assert!(!ran2.ok);
    assert!(
        ran2.message.contains("Companion .wasm file not found"),
        "expected missing companion error, got: {}",
        ran2.message
    );
}
