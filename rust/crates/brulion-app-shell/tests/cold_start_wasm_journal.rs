//! Cold-start performance regression tests for `brulion-app-shell`:
//!
//! 1. `extensions.list` returns exact built-in metadata (`views`, `commands`) across `en`/`pl`/`de`
//!    with ZERO `wasmi` compilation on startup, while lazily compiling on `extensions.renderView`.
//! 2. `journal.list` reads at most `limit` journal files from `VaultFs` (verified with a counting
//!    `VaultFs` wrapper across default limit 14, custom limits, `beforeDate`, future-dated notes,
//!    and unwritten synthetic today).
//! 3. `ExtensionRuntimeState::collect_overlay` / `app.bootstrap` avoids repeated full-vault scans
//!    while preserving user WASM plugin discovery, approval, overlay contributions, and cache
//!    invalidation on plugin note changes.

use std::io::Read;
use std::sync::{Arc, Mutex};

use brulion_app_shell::{
    AppShell, ExtensionApproveVersionResult, ExtensionSandboxRenderViewResult,
    ExtensionsListResult, JournalListResult, PlatformKind, ShellConfig, UiLanguage,
};
use brulion_dates::{add_days, iso_date};
use brulion_host::Clock;
use brulion_vault::memfs::MemFs;
use brulion_vault::{CreateError, FsWriter, Meta, Replaced, VaultFs};
use jiff::civil::{DateTime, date};
use serde_json::json;

struct FixedClock(DateTime);

impl Clock for FixedClock {
    fn now_utc_ms(&self) -> i64 {
        1_797_336_000_000 // 2026-12-15T12:00:00Z
    }

    fn now_local(&self) -> DateTime {
        self.0
    }

    fn monotonic_ms(&self) -> u64 {
        42_000
    }
}

fn fixed_clock() -> Arc<dyn Clock> {
    Arc::new(FixedClock(date(2026, 12, 15).at(12, 0, 0, 0)))
}

/// Delegating `VaultFs` wrapper that records every `read` and `open_read` path.
struct CountingFs {
    inner: Arc<dyn VaultFs>,
    read_paths: Mutex<Vec<String>>,
}

impl CountingFs {
    fn new(inner: Arc<dyn VaultFs>) -> Self {
        Self {
            inner,
            read_paths: Mutex::new(Vec::new()),
        }
    }

    fn reset(&self) {
        self.read_paths.lock().expect("lock").clear();
    }

    fn take_reads(&self) -> Vec<String> {
        std::mem::take(&mut *self.read_paths.lock().expect("lock"))
    }

    fn record_read(&self, path: &str) {
        self.read_paths.lock().expect("lock").push(path.to_string());
    }
}

impl VaultFs for CountingFs {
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
        self.record_read(path);
        self.inner.read(path, limit)
    }

    fn open_read(&self, path: &str) -> Result<Box<dyn Read + Send>, String> {
        self.record_read(path);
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
        self.inner.copy_permissions(from, to);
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
        self.inner.sleep_ms(ms);
    }
}

fn journal_reads(paths: &[String]) -> Vec<String> {
    paths
        .iter()
        .filter(|p| p.contains("/journals/") && p.ends_with(".md"))
        .cloned()
        .collect()
}

#[test]
fn extensions_list_skips_wasmi_compilation_on_cold_start_and_compiles_lazily_on_render() {
    for language in [UiLanguage::En, UiLanguage::Pl, UiLanguage::De] {
        let fs = MemFs::new();
        fs.mkdir_p("/vault");
        fs.write_file(
            "/vault/Notatka.md",
            b"# Notatka\n- Zaz\xc3\xb3\xc5\x82\xc4\x87\n",
            None,
        );

        let mut shell = AppShell::new(
            Arc::new(fs),
            fixed_clock(),
            ShellConfig {
                platform: PlatformKind::Android,
                language,
                vault_path: Some("/vault".to_string()),
                ..ShellConfig::default()
            },
        );

        let _ = shell.handle_rpc("app.bootstrap", json!({})).unwrap();
        let exts: ExtensionsListResult =
            serde_json::from_value(shell.handle_rpc("extensions.list", json!({})).unwrap())
                .unwrap();

        assert_eq!(
            shell.compiled_wasm_module_count(),
            0,
            "cold-start app.bootstrap + extensions.list ({language:?}) must compile 0 WASM modules"
        );

        // Verify built-in metadata is still returned completely and accurately.
        let silownia = exts
            .extensions
            .iter()
            .find(|e| e.id == "silownia")
            .expect("silownia built-in");
        let silownia_view_ids: Vec<&str> = silownia
            .views
            .as_deref()
            .unwrap_or(&[])
            .iter()
            .map(|v| v.id.as_str())
            .collect();
        assert_eq!(
            silownia_view_ids,
            vec![
                "catalog", "exercise", "progress", "today", "volume", "weight"
            ]
        );

        let nawyki = exts
            .extensions
            .iter()
            .find(|e| e.id == "nawyki")
            .expect("nawyki built-in");
        let nawyki_view_ids: Vec<&str> = nawyki
            .views
            .as_deref()
            .unwrap_or(&[])
            .iter()
            .map(|v| v.id.as_str())
            .collect();
        assert_eq!(nawyki_view_ids, vec!["dzien", "month"]);

        let fiszki = exts
            .extensions
            .iter()
            .find(|e| e.id == "fiszki")
            .expect("fiszki built-in");
        let fiszki_view_ids: Vec<&str> = fiszki
            .views
            .as_deref()
            .unwrap_or(&[])
            .iter()
            .map(|v| v.id.as_str())
            .collect();
        assert_eq!(fiszki_view_ids, vec!["decks", "notes", "review", "stats"]);

        let asystent = exts
            .extensions
            .iter()
            .find(|e| e.id == "asystent")
            .expect("asystent built-in");
        assert!(asystent.views.is_none());

        // So are the commands their plugins register for lists to offer (the flashcards and the
        // assistant register only commands of their own, `palette = false`): see
        // `brulion-wasm-plugins/tests/builtin_commands.rs` and `tests/extension_commands.rs`.
        let command_ids = |e: &brulion_app_shell::ExtensionSummary| -> Vec<String> {
            e.commands.iter().map(|c| c.id.clone()).collect()
        };
        assert_eq!(command_ids(silownia), ["from-catalog", "start", "weight"]);
        assert_eq!(command_ids(nawyki), ["add", "tick"]);
        assert!(fiszki.commands.is_empty());
        assert!(asystent.commands.is_empty());
    }

    // Lazy compilation on demand: once a user WASM plugin is enabled and approved, rendering its
    // view via `extensions.sandboxRenderView` compiles and caches exactly 1 module in `wasmi`.
    let wasm_path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../brulion-wasm-plugins/tests/fixtures/example_hello.wasm");
    let wasm_bytes = std::fs::read(&wasm_path).expect("example_hello.wasm fixture");
    let note_md = brulion_wasm_plugins::pack_wasm_plugin_note(
        &wasm_bytes,
        &brulion_wasm_plugins::PackPluginOptions {
            title: "Hello".into(),
            description: "Lazy compile test plugin".into(),
            permissions: vec!["write".into()],
            overrides: String::new(),
            gzip: true,
            companion_file: None,
            ui_lang: "en".into(),
        },
    )
    .expect("pack wasm plugin note");

    let fs = MemFs::new();
    fs.mkdir_p("/vault/Plugins");
    fs.write_file("/vault/Plugins/Hello.md", note_md.as_bytes(), None);
    let mut shell = AppShell::new(
        Arc::new(fs),
        fixed_clock(),
        ShellConfig {
            platform: PlatformKind::Android,
            language: UiLanguage::En,
            vault_path: Some("/vault".to_string()),
            ..ShellConfig::default()
        },
    );
    let _ = shell.handle_rpc("app.bootstrap", json!({})).unwrap();
    let _ = shell.handle_rpc("extensions.list", json!({})).unwrap();
    assert_eq!(
        shell.compiled_wasm_module_count(),
        0,
        "unapproved/disabled user WASM plugin + built-ins must compile 0 modules on startup"
    );

    let _ = shell
        .handle_rpc(
            "extensions.toggle",
            json!({ "id": "wasm:Plugins/Hello.md", "enabled": true }),
        )
        .unwrap();
    let _ = shell
        .handle_rpc(
            "extensions.approveVersion",
            json!({ "id": "wasm:Plugins/Hello.md", "expectedHash": "" }),
        )
        .unwrap();
    let rendered: ExtensionSandboxRenderViewResult = serde_json::from_value(
        shell
            .handle_rpc(
                "extensions.sandboxRenderView",
                json!({ "extensionId": "wasm:Plugins/Hello.md", "viewId": "overview" }),
            )
            .unwrap(),
    )
    .unwrap();
    assert!(rendered.ok, "lazy WASM render failed: {:?}", rendered.error);
    assert_eq!(
        shell.compiled_wasm_module_count(),
        1,
        "rendering user WASM plugin must lazily compile and cache exactly 1 module"
    );
}

#[test]
fn journal_list_reads_at_most_limit_files_across_pagination_and_future_days() {
    let today = date(2026, 12, 15);
    let mem = MemFs::new();
    mem.mkdir_p("/vault/journals");

    // Seed 65 past journal files (today - 1 ..= today - 65) + 3 future-dated notes.
    // Intentionally omit today so unwritten synthetic today is exercised too.
    for offset in [5_i64, 2, 1] {
        let d = add_days(today, offset).unwrap();
        let iso = iso_date(d);
        mem.write_file(
            &format!("/vault/journals/{iso}.md"),
            format!("# {iso}\n- Przyszły wpis zażółć {iso}\n").as_bytes(),
            None,
        );
    }
    for offset in 1_i64..=65 {
        let d = add_days(today, -offset).unwrap();
        let iso = iso_date(d);
        mem.write_file(
            &format!("/vault/journals/{iso}.md"),
            format!("# {iso}\n- Wpis dziennika gęślą jaźń {iso}\n").as_bytes(),
            None,
        );
    }

    let counting = Arc::new(CountingFs::new(Arc::new(mem.clone())));
    let mut shell = AppShell::new(
        counting.clone(),
        fixed_clock(),
        ShellConfig {
            platform: PlatformKind::Android,
            language: UiLanguage::Pl,
            vault_path: Some("/vault".to_string()),
            ..ShellConfig::default()
        },
    );

    // 1. Default limit (14): 3 future + synthetic today + 10 past = 14 days, only 13 disk reads.
    counting.reset();
    let res: JournalListResult =
        serde_json::from_value(shell.handle_rpc("journal.list", json!({})).unwrap()).unwrap();
    let reads = journal_reads(&counting.take_reads());
    assert_eq!(res.total_days_with_notes, 68);
    assert_eq!(res.days.len(), 14);
    assert_eq!(res.days[0].date, "2026-12-20");
    assert_eq!(res.days[1].date, "2026-12-17");
    assert_eq!(res.days[2].date, "2026-12-16");
    assert_eq!(res.days[3].date, "2026-12-15");
    assert!(res.days[3].is_today);
    assert_eq!(res.days[4].date, "2026-12-14");
    assert_eq!(res.days[13].date, "2026-12-05");
    assert!(
        reads.len() <= 14,
        "default journal.list must read at most 14 journal files, read {}: {:?}",
        reads.len(),
        reads
    );
    assert_eq!(
        reads.len(),
        13,
        "with synthetic today occupying 1 slot, only 13 historical/future files should be read"
    );

    // 2. Limit = 3 (filled entirely by the 3 future notes -> synthetic today truncated cleanly).
    counting.reset();
    let res3: JournalListResult = serde_json::from_value(
        shell
            .handle_rpc("journal.list", json!({ "limit": 3 }))
            .unwrap(),
    )
    .unwrap();
    let reads3 = journal_reads(&counting.take_reads());
    assert_eq!(
        res3.days
            .iter()
            .map(|d| d.date.as_str())
            .collect::<Vec<_>>(),
        vec!["2026-12-20", "2026-12-17", "2026-12-16"]
    );
    assert_eq!(reads3.len(), 3);

    // 3. Limit = 4 (3 future notes + synthetic today -> must NOT read 2026-12-14).
    counting.reset();
    let res4: JournalListResult = serde_json::from_value(
        shell
            .handle_rpc("journal.list", json!({ "limit": 4 }))
            .unwrap(),
    )
    .unwrap();
    let reads4 = journal_reads(&counting.take_reads());
    assert_eq!(
        res4.days
            .iter()
            .map(|d| d.date.as_str())
            .collect::<Vec<_>>(),
        vec!["2026-12-20", "2026-12-17", "2026-12-16", "2026-12-15"]
    );
    assert!(res4.days[3].is_today);
    assert_eq!(reads4.len(), 3);

    // 4. Pagination with beforeDate in the past: no synthetic today, reads at most limit (7).
    counting.reset();
    let res_page: JournalListResult = serde_json::from_value(
        shell
            .handle_rpc(
                "journal.list",
                json!({ "limit": 7, "beforeDate": "2026-12-05" }),
            )
            .unwrap(),
    )
    .unwrap();
    let reads_page = journal_reads(&counting.take_reads());
    assert_eq!(
        res_page
            .days
            .iter()
            .map(|d| d.date.as_str())
            .collect::<Vec<_>>(),
        vec![
            "2026-12-04",
            "2026-12-03",
            "2026-12-02",
            "2026-12-01",
            "2026-11-30",
            "2026-11-29",
            "2026-11-28",
        ]
    );
    assert_eq!(reads_page.len(), 7);

    // 5. Pagination with beforeDate in the future: includes 2026-12-16 + synthetic today + 3 past.
    counting.reset();
    let res_future_cutoff: JournalListResult = serde_json::from_value(
        shell
            .handle_rpc(
                "journal.list",
                json!({ "limit": 5, "beforeDate": "2026-12-17" }),
            )
            .unwrap(),
    )
    .unwrap();
    let reads_fc = journal_reads(&counting.take_reads());
    assert_eq!(
        res_future_cutoff
            .days
            .iter()
            .map(|d| d.date.as_str())
            .collect::<Vec<_>>(),
        vec![
            "2026-12-16",
            "2026-12-15",
            "2026-12-14",
            "2026-12-13",
            "2026-12-12",
        ]
    );
    assert_eq!(reads_fc.len(), 4);

    // 6. Limit = 0 reads 0 journal files.
    counting.reset();
    let res0: JournalListResult = serde_json::from_value(
        shell
            .handle_rpc("journal.list", json!({ "limit": 0 }))
            .unwrap(),
    )
    .unwrap();
    let reads0 = journal_reads(&counting.take_reads());
    assert!(res0.days.is_empty());
    assert_eq!(reads0.len(), 0);

    // 7. When today's note DOES exist on disk, default limit 14 reads exactly 14 files.
    shell
        .handle_rpc(
            "page.write",
            json!({ "pageId": "journals/2026-12-15.md", "content": "# 2026-12-15\n- Dzisiaj\n" }),
        )
        .unwrap();
    counting.reset();
    let res_written: JournalListResult =
        serde_json::from_value(shell.handle_rpc("journal.list", json!({})).unwrap()).unwrap();
    let reads_written = journal_reads(&counting.take_reads());
    assert_eq!(res_written.total_days_with_notes, 69);
    assert_eq!(res_written.days.len(), 14);
    assert_eq!(res_written.days[3].date, "2026-12-15");
    assert!(res_written.days[3].is_today);
    assert!(
        res_written.days[3]
            .blocks
            .iter()
            .any(|b| b.text.contains("Dzisiaj"))
    );
    assert_eq!(reads_written.len(), 14);
}

#[test]
fn collect_overlay_caches_vault_scans_and_preserves_user_wasm_plugin_discovery() {
    let wasm_path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../brulion-wasm-plugins/tests/fixtures/example_hello.wasm");
    let wasm_bytes = std::fs::read(&wasm_path).expect("example_hello.wasm fixture");
    let note_md = brulion_wasm_plugins::pack_wasm_plugin_note(
        &wasm_bytes,
        &brulion_wasm_plugins::PackPluginOptions {
            title: "Hello".into(),
            description: "Overlay test plugin".into(),
            permissions: vec!["write".into()],
            overrides: String::new(),
            gzip: true,
            companion_file: None,
            ui_lang: "en".into(),
        },
    )
    .expect("pack wasm plugin note");

    let fs = MemFs::new();
    fs.mkdir_p("/vault");
    for i in 0..50 {
        fs.write_file(
            &format!("/vault/Note {i}.md"),
            format!("# Note {i}\n- Content {i}\n").as_bytes(),
            None,
        );
    }

    let mut shell = AppShell::new(
        Arc::new(fs),
        fixed_clock(),
        ShellConfig {
            platform: PlatformKind::Android,
            language: UiLanguage::En,
            vault_path: Some("/vault".to_string()),
            ..ShellConfig::default()
        },
    );

    // Repeated cold-start / theme / extension calls on a vault with no plugin notes must scan
    // the vault paths at most once.
    let _ = shell.handle_rpc("app.bootstrap", json!({})).unwrap();
    let _ = shell
        .handle_rpc("theme.getCssVariables", json!({}))
        .unwrap();
    let _ = shell.handle_rpc("extensions.list", json!({})).unwrap();
    let _ = shell
        .handle_rpc("extensions.contributions", json!({}))
        .unwrap();
    assert_eq!(
        shell.overlay_vault_scans(),
        1,
        "repeated overlay lookups on an unchanged vault must not re-scan every note"
    );

    // Editing an ordinary note outside Plugins/ / Wtyczki/ / Erweiterungen/ must NOT trigger a
    // full vault re-scan for WASM plugin overlays.
    shell
        .handle_rpc(
            "page.write",
            json!({ "pageId": "Note 0.md", "content": "# Note 0\n- Updated\n" }),
        )
        .unwrap();
    let _ = shell
        .handle_rpc("theme.getCssVariables", json!({}))
        .unwrap();
    assert_eq!(
        shell.overlay_vault_scans(),
        1,
        "editing a regular note outside plugin folders must not trigger a full overlay rescan"
    );

    // Writing a user WASM plugin note into Plugins/ MUST invalidate the cache and discover it!
    shell
        .handle_rpc(
            "page.create",
            json!({ "title": "Hello", "folderId": "Plugins" }),
        )
        .unwrap();
    shell
        .handle_rpc(
            "page.write",
            json!({ "pageId": "Plugins/Hello.md", "content": note_md }),
        )
        .unwrap();
    let _ = shell
        .handle_rpc(
            "extensions.toggle",
            json!({ "id": "wasm:Plugins/Hello.md", "enabled": true }),
        )
        .unwrap();
    let approved: ExtensionApproveVersionResult = serde_json::from_value(
        shell
            .handle_rpc(
                "extensions.approveVersion",
                json!({ "id": "wasm:Plugins/Hello.md", "expectedHash": "" }),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(approved.outcome, "ok");

    let exts: ExtensionsListResult =
        serde_json::from_value(shell.handle_rpc("extensions.list", json!({})).unwrap()).unwrap();
    let wasm_ext = exts
        .extensions
        .iter()
        .find(|e| e.id == "wasm:Plugins/Hello.md")
        .expect("newly written user WASM plugin must be discovered");
    assert!(wasm_ext.enabled && wasm_ext.trusted);
    assert!(wasm_ext.commands.iter().any(|c| c.id == "hello"));
    let overlay = exts.overlay.expect("overlay present");
    assert!(
        overlay
            .destinations
            .iter()
            .any(|d| d.extension == "wasm:Plugins/Hello.md"),
        "approved user WASM plugin views must surface in overlay destinations: {:?}",
        overlay.destinations
    );

    // Subsequent overlay lookups remain cached (no extra full scans).
    let scans_after_discovery = shell.overlay_vault_scans();
    let _ = shell.handle_rpc("app.bootstrap", json!({})).unwrap();
    let _ = shell
        .handle_rpc("theme.getCssVariables", json!({}))
        .unwrap();
    assert_eq!(
        shell.overlay_vault_scans(),
        scans_after_discovery,
        "overlay lookups after plugin discovery must stay cached"
    );

    // Deleting the plugin note invalidates the cache and removes it from the overlay.
    shell
        .handle_rpc("page.delete", json!({ "pageId": "Plugins/Hello.md" }))
        .unwrap();
    let exts_after_delete: ExtensionsListResult =
        serde_json::from_value(shell.handle_rpc("extensions.list", json!({})).unwrap()).unwrap();
    assert!(
        !exts_after_delete
            .extensions
            .iter()
            .any(|e| e.id == "wasm:Plugins/Hello.md")
    );
    assert!(
        !exts_after_delete
            .overlay
            .expect("overlay present")
            .destinations
            .iter()
            .any(|d| d.extension == "wasm:Plugins/Hello.md")
    );
}
