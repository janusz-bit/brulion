#![forbid(unsafe_code)]

use std::sync::Arc;

use brulion_app_shell::{
    AppShell, IoCsvAnalysisResult, IoExportPageResult, IoImportFilesResult, PageQrResult,
    PlatformKind, QrReceiveResult, ShellConfig,
};
use brulion_crypto::{Base64Mode, decode_base64, encode_base64};
use brulion_host::Clock;
use brulion_vault::{MemFs, VaultFs};
use serde_json::json;

struct FixedClock;

impl Clock for FixedClock {
    fn now_local(&self) -> jiff::civil::DateTime {
        jiff::civil::date(2026, 12, 9).at(12, 30, 0, 0)
    }

    fn now_utc_ms(&self) -> i64 {
        1_796_819_400_000
    }

    fn monotonic_ms(&self) -> u64 {
        1_000
    }
}

fn open_test_shell() -> (AppShell, String) {
    let fs: Arc<dyn VaultFs> = Arc::new(MemFs::new());
    let mut shell = AppShell::new(
        fs,
        Arc::new(FixedClock),
        ShellConfig {
            platform: PlatformKind::Web,
            ..ShellConfig::default()
        },
    );
    shell
        .handle_rpc(
            "vault.create",
            json!({ "name": "IO Test", "path": "/vault" }),
        )
        .unwrap();
    let created = shell
        .handle_rpc("page.create", json!({ "title": "Spec", "folder": "Notes" }))
        .unwrap();
    let page_id = created["id"].as_str().unwrap().to_string();
    shell
        .handle_rpc(
            "page.write",
            json!({
                "pageId": page_id,
                "content": "# Specyfikacja\n- Pierwszy blok\n- Drugi blok z zażółć gęślą jaźń\n"
            }),
        )
        .unwrap();
    (shell, page_id)
}

#[test]
fn qr_block_custom_and_receive_round_trip() {
    let (mut shell, page_id) = open_test_shell();

    // Single-block QR
    let block_qr: PageQrResult = serde_json::from_value(
        shell
            .handle_rpc(
                "page.qr",
                json!({ "pageId": page_id, "blockIndex": 1, "format": "plain" }),
            )
            .unwrap(),
    )
    .unwrap();
    assert!(!block_qr.parts.is_empty());
    assert!(block_qr.parts[0].size >= 21);

    // Arbitrary pairing / E2EE key QR
    let custom_qr: PageQrResult = serde_json::from_value(
        shell
            .handle_rpc(
                "qr.encode",
                json!({ "title": "E2EE Recovery Key", "text": "abcd-efgh-ijkl-mnop" }),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(custom_qr.title, "E2EE Recovery Key");
    assert_eq!(custom_qr.parts.len(), 1);

    // Receive scanned QR text into new page
    let recv_page: QrReceiveResult = serde_json::from_value(
        shell
            .handle_rpc(
                "qr.receive",
                json!({ "title": "Scanned Note", "text": "# Hello from QR\nBody text", "target": "page" }),
            )
            .unwrap(),
    )
    .unwrap();
    assert!(recv_page.ok);
    assert_eq!(recv_page.path, "Scanned Note.md");

    // Receive scanned QR text appended to today's journal
    let recv_journal: QrReceiveResult = serde_json::from_value(
        shell
            .handle_rpc(
                "qr.receive",
                json!({ "text": "- Scanned bullet item", "target": "journal" }),
            )
            .unwrap(),
    )
    .unwrap();
    assert!(recv_journal.ok);
    assert!(recv_journal.path.contains("2026-12-09.md"));
}

#[test]
fn csv_analysis_and_memory_import_dry_run_and_commit() {
    let (mut shell, _page_id) = open_test_shell();
    let csv_bytes =
        b"Title,Priority,Done,Tags\nBuy paint,1,true,\"home,diy\"\nRead docs,2,false,work\n";
    let b64 = encode_base64(csv_bytes);

    let analysis: IoCsvAnalysisResult = serde_json::from_value(
        shell
            .handle_rpc(
                "io.analyzeCsv",
                json!({
                    "files": [{ "path": "tasks.csv", "contentBase64": b64 }]
                }),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(analysis.files.len(), 1);
    assert_eq!(analysis.files[0].row_count, 2);
    assert_eq!(analysis.files[0].columns.len(), 4);
    assert_eq!(analysis.files[0].columns[0].name, "Title");

    // Dry-run import preview
    let dry: IoImportFilesResult = serde_json::from_value(
        shell
            .handle_rpc(
                "io.importFiles",
                json!({
                    "importerId": "csv",
                    "files": [{ "path": "tasks.csv", "contentBase64": b64 }],
                    "targetFolder": "CSVImport",
                    "dryRun": true,
                    "csvOptions": { "mode": "pages", "base": true }
                }),
            )
            .unwrap(),
    )
    .unwrap();
    assert!(dry.dry_run);
    assert_eq!(dry.imported_pages, 2);
    assert!(!dry.sample_paths.is_empty());

    // Actual commit import into vault
    let committed: IoImportFilesResult = serde_json::from_value(
        shell
            .handle_rpc(
                "io.importFiles",
                json!({
                    "importerId": "csv",
                    "files": [{ "path": "tasks.csv", "contentBase64": b64 }],
                    "targetFolder": "CSVImport",
                    "dryRun": false,
                    "csvOptions": { "mode": "pages", "base": false }
                }),
            )
            .unwrap(),
    )
    .unwrap();
    assert!(!committed.dry_run);
    assert_eq!(committed.imported_pages, 2);
}

#[test]
fn single_page_export_produces_native_pdf_and_brl1_protected_html() {
    let (mut shell, page_id) = open_test_shell();

    // Native binary PDF with TOC & Letter paper size
    let pdf_res: IoExportPageResult = serde_json::from_value(
        shell
            .handle_rpc(
                "io.exportPage",
                json!({
                    "pageId": page_id,
                    "format": "pdf",
                    "paperSize": "letter",
                    "marginMm": 18.0,
                    "includeToc": true,
                    "pageNumbers": true
                }),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(pdf_res.format, "pdf");
    assert_eq!(pdf_res.mime_type, "application/pdf");
    assert!(pdf_res.file_name.ends_with(".pdf"));
    let pdf_bytes = decode_base64(&pdf_res.content_base64, Base64Mode::Strict).unwrap();
    assert!(pdf_bytes.starts_with(b"%PDF-1.4\n"));
    assert!(pdf_bytes.ends_with(b"%%EOF\n"));

    // Password-protected single-file HTML (BRL1 WebCrypto lock)
    let html_res: IoExportPageResult = serde_json::from_value(
        shell
            .handle_rpc(
                "io.exportPage",
                json!({
                    "pageId": page_id,
                    "format": "html-single",
                    "password": "secret-export-passphrase",
                    "passwordHint": "office key"
                }),
            )
            .unwrap(),
    )
    .unwrap();
    assert!(html_res.protected);
    let html_bytes = decode_base64(&html_res.content_base64, Base64Mode::Strict).unwrap();
    let html_str = String::from_utf8_lossy(&html_bytes);
    assert!(html_str.contains("office key"));
    assert!(!html_str.contains("Drugi blok z zażółć"));
}
