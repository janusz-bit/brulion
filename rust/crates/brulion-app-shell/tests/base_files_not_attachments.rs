//! Standalone Obsidian Bases (`.base` files) are database views of the notebook, like notes,
//! canvases and encrypted notes — never attachments. `attachments.list` must not show them and
//! `cleanup.scan` must never offer an unlinked one for the trash, while unlinked pictures and PDFs
//! beside them are still reported; `bases.list` keeps finding them.

use std::sync::Arc;

use brulion_app_shell::{
    AppShell, AttachmentsListResult, BasesListResult, CleanupItemKind, CleanupScanResult,
    PlatformKind, ShellConfig, StatsSummaryResult, UiLanguage,
};
use brulion_host::testing::FixedClock;
use brulion_vault::MemFs;
use serde_json::json;

const BASE_YAML: &[u8] = b"views:\n  - type: table\n    name: Tabela\n";

fn shell_with_bases() -> AppShell {
    let fs = MemFs::new();
    fs.mkdir_p("/vault/Żółć");
    fs.mkdir_p("/vault/Duże");
    fs.mkdir_p("/vault/attachments");
    fs.write_file("/vault/Strona.md", b"- [[Inna]]\n", None);
    fs.write_file("/vault/Inna.md", b"- [[Strona]]\n", None);
    fs.write_file("/vault/Żółć/QA-Tablica.base", BASE_YAML, None);
    fs.write_file("/vault/Duże/PROJEKTY.BASE", BASE_YAML, None);
    fs.write_file("/vault/attachments/nieużyte.png", b"\x89PNG-UNUSED", None);
    fs.write_file("/vault/attachments/umowa.pdf", b"%PDF-1.4\n%%EOF\n", None);
    let dt = jiff::civil::date(2026, 12, 7).at(14, 0, 0, 0);
    AppShell::new(
        Arc::new(fs),
        Arc::new(FixedClock::new(dt, 1_796_652_000_000)),
        ShellConfig {
            platform: PlatformKind::Linux,
            language: UiLanguage::Pl,
            vault_path: Some("/vault".to_string()),
            ..ShellConfig::default()
        },
    )
}

#[test]
fn attachments_list_leaves_out_base_files() {
    let mut shell = shell_with_bases();
    let list: AttachmentsListResult =
        serde_json::from_value(shell.handle_rpc("attachments.list", json!({})).unwrap()).unwrap();
    let paths: Vec<&str> = list.items.iter().map(|i| i.path.as_str()).collect();
    assert_eq!(paths, ["attachments/nieużyte.png", "attachments/umowa.pdf"]);
    // A search for the base's name finds no attachment either.
    let found: AttachmentsListResult = serde_json::from_value(
        shell
            .handle_rpc("attachments.list", json!({ "query": "tablica" }))
            .unwrap(),
    )
    .unwrap();
    assert!(found.items.is_empty(), "{:?}", found.items);
}

#[test]
fn cleanup_scan_never_offers_base_files() {
    let mut shell = shell_with_bases();
    let scan: CleanupScanResult =
        serde_json::from_value(shell.handle_rpc("cleanup.scan", json!({})).unwrap()).unwrap();
    let mut offered: Vec<(&str, CleanupItemKind)> = scan
        .items
        .iter()
        .map(|i| (i.path.as_str(), i.kind))
        .collect();
    offered.sort_by(|a, b| a.0.cmp(b.0));
    assert_eq!(
        offered,
        [
            ("attachments/nieużyte.png", CleanupItemKind::Attachment),
            ("attachments/umowa.pdf", CleanupItemKind::Attachment),
        ]
    );
}

#[test]
fn bases_list_still_finds_every_base_file() {
    let mut shell = shell_with_bases();
    let bases: BasesListResult =
        serde_json::from_value(shell.handle_rpc("bases.list", json!({})).unwrap()).unwrap();
    let mut paths: Vec<&str> = bases.bases.iter().map(|b| b.path.as_str()).collect();
    paths.sort_unstable();
    assert_eq!(paths, ["Duże/PROJEKTY.BASE", "Żółć/QA-Tablica.base"]);
}

#[test]
fn stats_summary_does_not_count_base_files_as_attachments() {
    let mut shell = shell_with_bases();
    let summary: StatsSummaryResult =
        serde_json::from_value(shell.handle_rpc("stats.summary", json!({})).unwrap()).unwrap();
    assert_eq!(summary.vault.total_attachments, 2);
}
