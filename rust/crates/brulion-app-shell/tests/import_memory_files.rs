//! `io.importFiles` counts a page or an asset as imported only after its write succeeded, every
//! file the importer produced is either imported or skipped (never both), and `vault.changed` is
//! emitted only when something was actually written.

#![forbid(unsafe_code)]

use std::sync::Arc;

use brulion_app_shell::{
    AppShell, IoImportFilesResult, PlatformKind, ShellConfig, ShellEvent, VaultChangeReason,
};
use brulion_crypto::encode_base64;
use brulion_host::Clock;
use brulion_vault::{MemFs, VaultFs};
use serde_json::{Value, json};

const VAULT: &str = "/vault";

struct FixedClock;

impl Clock for FixedClock {
    fn now_local(&self) -> jiff::civil::DateTime {
        jiff::civil::date(2026, 12, 16).at(9, 0, 0, 0)
    }

    fn now_utc_ms(&self) -> i64 {
        1_797_411_600_000
    }

    fn monotonic_ms(&self) -> u64 {
        1_000
    }
}

/// A shell over a fresh notebook at [`VAULT`], with the events of its creation drained.
fn open_shell() -> (AppShell, MemFs) {
    let mem = MemFs::new();
    let fs: Arc<dyn VaultFs> = Arc::new(mem.clone());
    let mut shell = AppShell::new(
        fs,
        Arc::new(FixedClock),
        ShellConfig {
            platform: PlatformKind::Web,
            ..ShellConfig::default()
        },
    );
    shell
        .handle_rpc("vault.create", json!({ "name": "Import", "path": VAULT }))
        .expect("vault.create");
    let _ = shell.drain_events();
    (shell, mem)
}

/// Put a regular file at `rel` (inside the notebook) so nothing can be written under it.
fn block_with_file(mem: &MemFs, rel: &str) {
    assert!(mem.write_file(&format!("{VAULT}/{rel}"), b"not a folder", None));
}

fn file(path: &str, bytes: &[u8]) -> Value {
    json!({ "path": path, "contentBase64": encode_base64(bytes) })
}

fn import(shell: &mut AppShell, params: Value) -> IoImportFilesResult {
    serde_json::from_value(
        shell
            .handle_rpc("io.importFiles", params)
            .expect("io.importFiles"),
    )
    .expect("IoImportFilesResult")
}

fn vault_changed_count(shell: &mut AppShell) -> usize {
    shell
        .drain_events()
        .iter()
        .filter(|e| {
            matches!(
                e,
                ShellEvent::VaultChanged {
                    reason: VaultChangeReason::Pages,
                    ..
                }
            )
        })
        .count()
}

fn read_page(shell: &mut AppShell, page_id: &str) -> Option<String> {
    shell
        .handle_rpc("page.read", json!({ "pageId": page_id }))
        .ok()
        .and_then(|v| v["content"].as_str().map(str::to_owned))
}

const PNG: &[u8] = b"\x89PNG\r\n\x1a\nzdj\xc4\x99cie";

/// The importer's planned output for `files` into `folder` (a dry run in a notebook nobody
/// blocks): the total every real run must account for.
fn planned_total(files: &Value, folder: &str) -> usize {
    let (mut shell, _mem) = open_shell();
    let plan = import(
        &mut shell,
        json!({
            "importerId": "markdown",
            "files": files,
            "targetFolder": folder,
            "dryRun": true,
        }),
    );
    plan.imported_pages + plan.imported_assets + plan.skipped
}

#[test]
fn import_memory_files_every_write_failing_imports_nothing_and_emits_no_vault_changed() {
    let (mut shell, mem) = open_shell();
    // Notes go under `Imported/`, attachments under `assets/Imported/`: both are blocked.
    block_with_file(&mem, "Imported");
    block_with_file(&mem, "assets");

    let files = json!([
        file("x.md", "# x\n- blok\n".as_bytes()),
        file(
            "Zażółć gęślą jaźń.md",
            "# Zażółć gęślą jaźń\n- ąćęłńóśźż ![](zdjęcie-ąćęłńóśźż.png)\n".as_bytes()
        ),
        file("zdjęcie-ąćęłńóśźż.png", PNG),
    ]);
    let total = planned_total(&files, "Imported");
    assert!(total >= 3, "the importer plans every input: {total}");

    let result = import(
        &mut shell,
        json!({ "importerId": "markdown", "files": files, "targetFolder": "Imported" }),
    );

    assert!(!result.dry_run);
    assert_eq!(result.imported_pages, 0, "{result:?}");
    assert_eq!(result.imported_assets, 0, "{result:?}");
    assert_eq!(result.skipped, total, "{result:?}");
    assert!(
        result
            .warnings
            .iter()
            .any(|w| w.starts_with("Cannot write")),
        "{result:?}"
    );
    assert_eq!(vault_changed_count(&mut shell), 0, "nothing was written");
    assert!(read_page(&mut shell, "Imported/x.md").is_none());
}

#[test]
fn import_memory_files_mixed_batch_counts_each_file_once_and_emits_one_vault_changed() {
    let (mut shell, mem) = open_shell();
    // `Imported/Zablokowane` is a file: the notes under it cannot be written; `Imported/Dobre` can.
    // (and so are the attachments under `assets/Imported/Zablokowane`).
    assert!(mem.create_dir_all(&format!("{VAULT}/Imported")));
    assert!(mem.create_dir_all(&format!("{VAULT}/assets/Imported")));
    block_with_file(&mem, "Imported/Zablokowane");
    block_with_file(&mem, "assets/Imported/Zablokowane");

    let files = json!([
        file(
            "Dobre/Zażółć gęślą jaźń.md",
            "# Dobre\n- ąćęłńóśźż\n".as_bytes()
        ),
        file("Dobre/zdjęcie-ąćęłńóśźż.png", PNG),
        file("Zablokowane/x.md", "# x\n".as_bytes()),
        file("Zablokowane/Łódź.md", "# Łódź\n".as_bytes()),
        file("Zablokowane/obraz-źdźbło.png", PNG),
    ]);
    let total = planned_total(&files, "Imported");

    let result = import(
        &mut shell,
        json!({ "importerId": "markdown", "files": files, "targetFolder": "Imported" }),
    );

    assert_eq!(result.imported_pages, 1, "{result:?}");
    assert_eq!(result.imported_assets, 1, "{result:?}");
    assert_eq!(result.skipped, 3, "{result:?}");
    assert_eq!(
        result.imported_pages + result.imported_assets + result.skipped,
        total,
        "{result:?}"
    );
    assert_eq!(vault_changed_count(&mut shell), 1);

    let note = read_page(&mut shell, "Imported/Dobre/Zażółć gęślą jaźń.md").expect("note");
    assert!(note.contains("ąćęłńóśźż"), "{note}");
    assert_eq!(
        mem.read(
            &format!("{VAULT}/assets/Imported/Dobre/zdjęcie-ąćęłńóśźż.png"),
            u64::MAX
        )
        .expect("readable")
        .expect("asset on disk"),
        PNG
    );
}

#[test]
fn import_memory_files_dry_run_reports_the_plan_writes_nothing_and_emits_no_vault_changed() {
    let (mut shell, mem) = open_shell();
    let files = json!([
        file("Zażółć gęślą jaźń.md", "# Zażółć\n".as_bytes()),
        file("x.md", "# x\n".as_bytes()),
        file("zdjęcie-ąćęłńóśźż.png", PNG),
    ]);

    let plan = import(
        &mut shell,
        json!({
            "importerId": "markdown",
            "files": files,
            "targetFolder": "Imported",
            "dryRun": true,
        }),
    );

    assert!(plan.dry_run);
    assert_eq!(plan.imported_pages, 2, "{plan:?}");
    assert_eq!(plan.imported_assets, 1, "{plan:?}");
    assert_eq!(plan.skipped, 0, "{plan:?}");
    assert_eq!(vault_changed_count(&mut shell), 0);
    assert!(mem.metadata(&format!("{VAULT}/Imported")).is_none());
    assert!(mem.metadata(&format!("{VAULT}/assets")).is_none());

    // A dry run into a blocked folder still reports the plan: nothing is attempted.
    block_with_file(&mem, "Imported");
    block_with_file(&mem, "assets");
    let blocked_plan = import(
        &mut shell,
        json!({
            "importerId": "markdown",
            "files": files,
            "targetFolder": "Imported",
            "dryRun": true,
        }),
    );
    assert_eq!(
        (
            blocked_plan.imported_pages,
            blocked_plan.imported_assets,
            blocked_plan.skipped
        ),
        (2, 1, 0),
        "{blocked_plan:?}"
    );
    assert_eq!(vault_changed_count(&mut shell), 0);
}

#[test]
fn import_memory_files_malformed_input_is_rejected_without_events() {
    let (mut shell, _mem) = open_shell();
    for params in [
        json!({ "importerId": "markdown", "files": [] }),
        json!({ "importerId": "", "files": [file("x.md", b"# x\n")] }),
        json!({ "importerId": "nie-ma-takiego", "files": [file("x.md", b"# x\n")] }),
        json!({
            "importerId": "markdown",
            "files": [{ "path": "x.md", "contentBase64": "%%% nie base64 ąę" }],
        }),
    ] {
        assert!(
            shell.handle_rpc("io.importFiles", params.clone()).is_err(),
            "{params}"
        );
    }
    assert_eq!(vault_changed_count(&mut shell), 0);
}
