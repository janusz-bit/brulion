//! End-to-end Wave 7A integration tests over `MemFs` + `FixedClock` covering all 16 new RPC
//! methods across Vault Lifecycle, Periodic Notes & Templates, Polish-aware Statistics, and
//! Multi-part QR Code Note Sharing:
//! - `trash.list`, `trash.restore`, `trash.deletePermanent`, `trash.empty`
//! - `history.list`, `history.read`, `history.restore`
//! - `cleanup.scan`, `cleanup.trash`
//! - `periodic.list`, `periodic.open`
//! - `templates.list`, `templates.createPage`, `templates.saveFromPage`
//! - `stats.summary`
//! - `page.qr`

use std::sync::Arc;

use brulion_app_shell::{
    AppShell, CleanupItemKind, CleanupScanResult, CleanupTrashResult, DiffLineKind,
    HistoryListResult, HistoryReadResult, PageDetail, PageQrResult, PagesBulkActionResult,
    PagesListMetaResult, PeriodicKind, PeriodicListResult, PeriodicOpenResult, PlatformKind,
    ShellConfig, ShellEvent, StatsSummaryResult, TemplateCreatePageResult,
    TemplateSaveFromPageResult, TemplatesListResult, TrashDeleteResult, TrashEmptyResult,
    TrashListResult, TrashRestoreResult, TreeListResult, UiLanguage, VaultChangeReason,
};
use brulion_host::testing::FixedClock;
use brulion_vault::MemFs;
use serde_json::json;

fn make_clock() -> Arc<FixedClock> {
    // Monday, 2026-12-07 14:00:00 local time (ISO week 2026-W50).
    let dt = jiff::civil::date(2026, 12, 7).at(14, 0, 0, 0);
    Arc::new(FixedClock::new(dt, 1_796_652_000_000))
}

fn new_shell(fs: &MemFs, vault_path: &str) -> AppShell {
    AppShell::new(
        Arc::new(fs.clone()),
        make_clock(),
        ShellConfig {
            platform: PlatformKind::Linux,
            language: UiLanguage::Pl,
            vault_path: Some(vault_path.to_string()),
            ..ShellConfig::default()
        },
    )
}

#[test]
fn deleting_several_notes_names_the_deleted_ones() {
    let fs = MemFs::new();
    for folder in ["/vault/Stałe", "/vault/.trash", "/poza"] {
        fs.mkdir_p(folder);
    }
    fs.write_file("/vault/Żółw.md", "- a\n".as_bytes(), None);
    fs.write_file("/vault/Stałe/Dąb.md", "- b\n".as_bytes(), None);
    // The way of this folder's notes to the trash leads out of the notebook: that is refused.
    assert!(fs.symlink("/poza", "/vault/.trash/Stałe"));
    let mut shell = new_shell(&fs, "/vault");

    let mut run = |action: &str| -> PagesBulkActionResult {
        let ids = ["Żółw.md", "Stałe/Dąb.md", "Nie ma.md"];
        let params = json!({ "action": action, "pageIds": ids });
        serde_json::from_value(shell.handle_rpc("pages.bulkAction", params).unwrap()).unwrap()
    };
    assert!(run("favorite").deleted_page_ids.is_empty());
    let deleted = run("delete");
    assert_eq!(deleted.deleted_page_ids, ["Żółw.md"]);
    assert_eq!(fs.file("/vault/Żółw.md"), None);
    assert!(fs.file("/vault/Stałe/Dąb.md").is_some());
}

#[test]
fn trash_list_restore_delete_permanent_and_empty() {
    let fs = MemFs::new();
    fs.mkdir_p("/vault");
    fs.write_file("/vault/Alpha.md", b"# Alpha\nFirst note\n", None);
    fs.write_file("/vault/Beta.md", b"# Beta\nSecond note\n", None);
    fs.write_file("/vault/Gamma.md", b"# Gamma\nThird note\n", None);

    let mut shell = new_shell(&fs, "/vault");

    // Delete Alpha and Beta -> moved into .trash/
    shell
        .handle_rpc("page.delete", json!({ "pageId": "Alpha.md" }))
        .unwrap();
    shell
        .handle_rpc("page.delete", json!({ "pageId": "Beta.md" }))
        .unwrap();
    let _ = shell.drain_events();

    let listed: TrashListResult =
        serde_json::from_value(shell.handle_rpc("trash.list", json!({})).unwrap()).unwrap();
    assert_eq!(listed.items.len(), 2);

    let alpha_item = listed
        .items
        .iter()
        .find(|i| i.original_path == "Alpha.md")
        .expect("Alpha.md in trash");
    assert_eq!(alpha_item.title, "Alpha");
    assert!(alpha_item.trash_path.starts_with(".trash/"));
    assert!(alpha_item.size_bytes > 0);
    assert!(!alpha_item.deleted_at.is_empty());

    // Restore Alpha from trash
    let restored: TrashRestoreResult = serde_json::from_value(
        shell
            .handle_rpc(
                "trash.restore",
                json!({ "trashPath": alpha_item.trash_path }),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(restored.restored_path, "Alpha.md");
    assert_eq!(restored.page_id.as_deref(), Some("Alpha.md"));
    assert!(shell.drain_events().iter().any(|e| matches!(
        e,
        ShellEvent::VaultChanged {
            reason: VaultChangeReason::Pages,
            ..
        }
    )));

    let reread: PageDetail = serde_json::from_value(
        shell
            .handle_rpc("page.read", json!({ "pageId": "Alpha.md" }))
            .unwrap(),
    )
    .unwrap();
    assert!(reread.content.contains("First note"));

    // Permanent delete refuses paths outside .trash/
    let rejected = shell
        .handle_rpc("trash.deletePermanent", json!({ "trashPath": "Gamma.md" }))
        .unwrap_err();
    assert_eq!(rejected.code, "invalid_params");

    // Permanently delete Beta from trash
    let beta_item = listed
        .items
        .iter()
        .find(|i| i.original_path == "Beta.md")
        .expect("Beta.md in trash");
    let deleted: TrashDeleteResult = serde_json::from_value(
        shell
            .handle_rpc(
                "trash.deletePermanent",
                json!({ "trashPath": beta_item.trash_path }),
            )
            .unwrap(),
    )
    .unwrap();
    assert!(deleted.ok);

    // Delete Gamma then empty trash
    shell
        .handle_rpc("page.delete", json!({ "pageId": "Gamma.md" }))
        .unwrap();
    let _ = shell.drain_events();

    let emptied: TrashEmptyResult =
        serde_json::from_value(shell.handle_rpc("trash.empty", json!({})).unwrap()).unwrap();
    assert_eq!(emptied.removed_count, 1);
    assert!(shell.drain_events().iter().any(|e| matches!(
        e,
        ShellEvent::VaultChanged {
            reason: VaultChangeReason::Pages,
            ..
        }
    )));

    let after_empty: TrashListResult =
        serde_json::from_value(shell.handle_rpc("trash.list", json!({})).unwrap()).unwrap();
    assert!(after_empty.items.is_empty());
}

#[test]
fn history_list_read_diff_and_restore() {
    let fs = MemFs::new();
    fs.mkdir_p("/vault");
    let v1 = "Line 1\nOriginal middle\nLine 3\n";
    let v2 = "Line 1\nSecond draft\nLine 3\n";
    let v3 = "Line 1\nFinal draft\nExtra line\nLine 3\n";
    fs.write_file("/vault/Notes.md", v1.as_bytes(), None);

    let mut shell = new_shell(&fs, "/vault");

    // Write v2 and v3 -> snapshots of v1 and v2 are recorded in History
    shell
        .handle_rpc("page.write", json!({ "pageId": "Notes.md", "content": v2 }))
        .unwrap();
    shell
        .handle_rpc("page.write", json!({ "pageId": "Notes.md", "content": v3 }))
        .unwrap();
    let _ = shell.drain_events();

    let list: HistoryListResult = serde_json::from_value(
        shell
            .handle_rpc("history.list", json!({ "pageId": "Notes.md" }))
            .unwrap(),
    )
    .unwrap();
    assert_eq!(list.page_id, "Notes.md");
    assert_eq!(list.path, "Notes.md");
    assert_eq!(list.entries.len(), 2);
    assert_eq!(list.entries[0].reason, "edit");
    assert_eq!(list.entries[1].reason, "edit");

    // Oldest entry is v1 (list is newest-first)
    let v1_id = &list.entries[1].id;
    let diff: HistoryReadResult = serde_json::from_value(
        shell
            .handle_rpc(
                "history.read",
                json!({ "pageId": "Notes.md", "snapshotId": v1_id }),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(diff.snapshot_id, *v1_id);
    assert_eq!(diff.content, v1);
    assert_eq!(diff.current_content, v3);
    assert!(
        diff.diff_lines
            .iter()
            .any(|l| l.kind == DiffLineKind::Context && l.text == "Line 1")
    );
    assert!(
        diff.diff_lines
            .iter()
            .any(|l| l.kind == DiffLineKind::Removed && l.text == "Original middle")
    );
    assert!(
        diff.diff_lines
            .iter()
            .any(|l| l.kind == DiffLineKind::Added && l.text == "Final draft")
    );

    // Restore v1 -> returns updated PageDetail and snapshots v3 with reason "restore"
    let restored: PageDetail = serde_json::from_value(
        shell
            .handle_rpc(
                "history.restore",
                json!({ "pageId": "Notes.md", "snapshotId": v1_id }),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(restored.content, v1);
    assert!(shell.drain_events().iter().any(|e| matches!(
        e,
        ShellEvent::VaultChanged {
            reason: VaultChangeReason::Pages,
            ..
        }
    )));

    let after_restore: HistoryListResult = serde_json::from_value(
        shell
            .handle_rpc("history.list", json!({ "pageId": "Notes.md" }))
            .unwrap(),
    )
    .unwrap();
    assert_eq!(after_restore.entries.len(), 3);
    assert_eq!(after_restore.entries[0].reason, "restore");
}

#[test]
fn cleanup_scan_detects_unreferenced_attachments_and_orphan_pages_and_safely_trashes() {
    let fs = MemFs::new();
    fs.mkdir_p("/vault/attachments");
    fs.mkdir_p("/vault/templates");
    fs.mkdir_p("/vault/journals");
    fs.write_file(
        "/vault/Hub.md",
        b"Links to [[Linked]] and embeds ![[used.png]].\n",
        None,
    );
    fs.write_file("/vault/Linked.md", b"Referenced from Hub.\n", None);
    fs.write_file(
        "/vault/OutboundOnly.md",
        b"Has outgoing link to [[Hub]].\n",
        None,
    );
    fs.write_file("/vault/Orphan.md", b"Completely isolated page.\n", None);
    fs.write_file("/vault/attachments/used.png", b"\x89PNGUSED", None);
    fs.write_file(
        "/vault/attachments/unused.png",
        b"\x89PNGUNUSED-BYTES",
        None,
    );
    fs.write_file("/vault/templates/Meeting.md", b"# {{title}}\n", None);
    fs.write_file("/vault/journals/2026-12-07.md", b"- Daily log\n", None);

    let mut shell = new_shell(&fs, "/vault");

    let scan: CleanupScanResult =
        serde_json::from_value(shell.handle_rpc("cleanup.scan", json!({})).unwrap()).unwrap();
    assert_eq!(scan.items.len(), 2);
    assert!(scan.total_bytes > 0);
    assert!(
        scan.items
            .iter()
            .any(|i| i.path == "Orphan.md" && i.kind == CleanupItemKind::OrphanPage)
    );
    assert!(
        scan.items.iter().any(|i| {
            i.path == "attachments/unused.png" && i.kind == CleanupItemKind::Attachment
        })
    );

    // Trash cleanup targets while attempting unsafe hidden/.trash paths -> only valid vault files
    // are safely moved to .trash/ (never permanent delete).
    let _ = shell.drain_events();
    let trashed: CleanupTrashResult = serde_json::from_value(
        shell
            .handle_rpc(
                "cleanup.trash",
                json!({
                    "paths": [
                        "Orphan.md",
                        "attachments/unused.png",
                        ".trash/forbidden.md",
                        ".brulion/config.json"
                    ]
                }),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(trashed.trashed_count, 2);
    assert_eq!(
        trashed.trashed_paths,
        vec![
            "Orphan.md".to_string(),
            "attachments/unused.png".to_string()
        ]
    );
    assert!(shell.drain_events().iter().any(|e| matches!(
        e,
        ShellEvent::VaultChanged {
            reason: VaultChangeReason::Pages,
            ..
        }
    )));

    let trash_list: TrashListResult =
        serde_json::from_value(shell.handle_rpc("trash.list", json!({})).unwrap()).unwrap();
    assert_eq!(trash_list.items.len(), 2);
}

/// A drawing of Obsidian's plugin.
const PLUGIN_DRAWING: &[u8] = b"---\nexcalidraw-plugin: parsed\n---\n# Excalidraw Data\n\n%%\n\
    ## Drawing\n```json\n{\"type\":\"excalidraw\",\"version\":2,\"elements\":[]}\n```\n%%\n";

/// (Encrypted notes: `cleanup_unread.rs`.)
#[test]
fn cleanup_scan_never_offers_non_note_files_as_orphans_or_attachments() {
    let fs = MemFs::new();
    fs.mkdir_p("/vault/Plany");
    fs.mkdir_p("/vault/Rysunki");
    fs.mkdir_p("/vault/assets");
    fs.write_file(
        "/vault/Plany/Tablica żółwia.canvas",
        br#"{"nodes":[],"edges":[]}"#,
        None,
    );
    fs.write_file(
        "/vault/Plany/BOARD.CANVAS",
        br#"{"nodes":[],"edges":[]}"#,
        None,
    );
    fs.write_file("/vault/Plany/Baza.base", b"views:\n  - type: table\n", None);
    fs.write_file(
        "/vault/Rysunki/Szkic.excalidraw",
        br#"{"type":"excalidraw","version":2,"elements":[]}"#,
        None,
    );
    fs.write_file("/vault/Rysunki/Diagram.excalidraw.md", PLUGIN_DRAWING, None);
    fs.write_file("/vault/Rysunki/NotatkaRysunek.md", PLUGIN_DRAWING, None);
    fs.write_file(
        "/vault/Sierota.md",
        "# Sierota\n\nIzolowana notatka bez linków.\n".as_bytes(),
        None,
    );
    fs.write_file(
        "/vault/assets/zwykła-ikona.svg",
        b"<svg xmlns=\"http://www.w3.org/2000/svg\"><circle r=\"4\"/></svg>",
        None,
    );
    fs.write_file("/vault/assets/nieużyte.png", b"\x89PNG-UNUSED", None);

    let mut shell = new_shell(&fs, "/vault");

    // Also save a real native Brulion SVG drawing without embedding it in any note.
    shell
        .handle_rpc(
            "drawing.save",
            json!({
                "name": "samodzielny-rysunek",
                "width": 400.0,
                "height": 300.0,
                "darkBacking": true,
                "elements": [{
                    "id": "s1",
                    "kind": "freedraw",
                    "x": 10.0,
                    "y": 10.0,
                    "width": 40.0,
                    "height": 30.0,
                    "points": [
                        { "x": 10.0, "y": 10.0, "pressure": 0.5 },
                        { "x": 50.0, "y": 40.0, "pressure": 0.5 }
                    ],
                    "strokeColor": "#ffffff",
                    "strokeWidth": 2.0,
                    "opacity": 100
                }]
            }),
        )
        .unwrap();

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
            ("Sierota.md", CleanupItemKind::OrphanPage),
            ("assets/nieużyte.png", CleanupItemKind::Attachment),
            ("assets/zwykła-ikona.svg", CleanupItemKind::Attachment),
        ]
    );
}

#[test]
fn cleanup_scan_never_offers_an_unreadable_svg_file() {
    let fs = MemFs::new();
    fs.mkdir_p("/vault/assets");
    fs.write_file(
        "/vault/assets/zwykła-ikona.svg",
        b"<svg xmlns=\"http://www.w3.org/2000/svg\"><circle r=\"4\"/></svg>",
        None,
    );
    fs.write_file(
        "/vault/assets/nieczytelny.svg",
        b"<svg xmlns=\"http://www.w3.org/2000/svg\"><circle r=\"8\"/></svg>",
        None,
    );

    let mut shell = new_shell(&fs, "/vault");

    // Simulate an `.svg` that is indexed but cannot be read when cleanup inspects it.
    assert!(brulion_vault::VaultFs::remove_file(
        &fs,
        "/vault/assets/nieczytelny.svg"
    ));

    let scan: CleanupScanResult =
        serde_json::from_value(shell.handle_rpc("cleanup.scan", json!({})).unwrap()).unwrap();
    let offered: Vec<&str> = scan.items.iter().map(|i| i.path.as_str()).collect();
    assert_eq!(offered, ["assets/zwykła-ikona.svg"]);
}

#[test]
fn cleanup_scan_never_offers_favorites() {
    let fs = MemFs::new();
    fs.mkdir_p("/vault/assets");
    for name in ["Ulubiona żaba", "Zwykła"] {
        fs.write_file(
            &format!("/vault/{name}.md"),
            "Notatka bez linków.\n".as_bytes(),
            None,
        );
    }
    for name in ["ulubiony-żółw", "zwykły"] {
        fs.write_file(
            &format!("/vault/assets/{name}.png"),
            b"\x89PNG-UNUSED",
            None,
        );
    }
    let mut shell = new_shell(&fs, "/vault");
    let offered = |shell: &mut AppShell| {
        let scan: CleanupScanResult =
            serde_json::from_value(shell.handle_rpc("cleanup.scan", json!({})).unwrap()).unwrap();
        let mut paths: Vec<String> = scan.items.into_iter().map(|i| i.path).collect();
        paths.sort();
        paths
    };
    assert_eq!(offered(&mut shell).len(), 4);

    let favorites = ["Ulubiona żaba.md", "assets/ulubiony-żółw.png"];
    for path in favorites {
        shell
            .handle_rpc("page.toggleFavorite", json!({ "pageId": path }))
            .unwrap();
    }
    assert_eq!(offered(&mut shell), ["Zwykła.md", "assets/zwykły.png"]);
    // Also after the notebook is opened again; a favourite no more is offered again.
    let mut shell = new_shell(&fs, "/vault");
    assert_eq!(offered(&mut shell), ["Zwykła.md", "assets/zwykły.png"]);
    for path in favorites {
        shell
            .handle_rpc("page.toggleFavorite", json!({ "pageId": path }))
            .unwrap();
    }
    assert_eq!(offered(&mut shell).len(), 4);
}

#[test]
fn cleanup_scan_excludes_canvas_group_backgrounds_and_plugin_folders() {
    let fs = MemFs::new();
    for dir in [
        "/vault/Plany",
        "/vault/assets",
        "/vault/a",
        "/vault/Plugins",
        "/vault/plugins",
        "/vault/Wtyczki/Sub",
        "/vault/Erweiterungen",
        "/vault/Plugins2",
        "/vault/Notes/Plugins",
    ] {
        fs.mkdir_p(dir);
    }
    let board = r##"{
	"nodes":[
		{"id":"g1","type":"group","x":0,"y":0,"width":400,"height":300,"label":"Plain","background":"assets/tło.png"},
		{"id":"g2","type":"group","x":420,"y":0,"width":400,"height":300,"background":"a/[Szkic] 1.png"},
		{"id":"g3","type":"group","x":840,"y":0,"width":400,"height":300,"background":"a/bg#1.png"},
		{"id":"g4","type":"group","x":1260,"y":0,"width":400,"height":300,"background":"./assets/rel.png"},
		{"id":"g5","type":"group","x":1680,"y":0,"width":400,"height":300,"background":"assets\\win.png"},
		{"id":"g6","type":"group","x":2100,"y":0,"width":400,"height":300,"background":"ASSETS/UPPER.PNG"}
	],
	"edges":[]
}"##;
    fs.write_file("/vault/Plany/Tło.canvas", board.as_bytes(), None);
    for pic in [
        "/vault/assets/tło.png",
        "/vault/a/[Szkic] 1.png",
        "/vault/a/bg#1.png",
        "/vault/assets/rel.png",
        "/vault/assets/win.png",
        "/vault/assets/upper.png",
        "/vault/assets/unused.png",
    ] {
        fs.write_file(pic, b"\x89PNG-DATA", None);
    }
    fs.write_file("/vault/Plugins/Hello.md", b"# Hello plugin\n", None);
    fs.write_file("/vault/Plugins/hello.wasm", b"\0asm\x01\0\0\0", None);
    fs.write_file("/vault/Plugins/helper.luau", b"return 1\n", None);
    fs.write_file("/vault/plugins/lower.md", b"# Lower plugin\n", None);
    fs.write_file("/vault/Wtyczki/Witaj.md", b"# Polska wtyczka\n", None);
    fs.write_file("/vault/Wtyczki/Sub/Modul.md", b"# Sub module\n", None);
    fs.write_file("/vault/Erweiterungen/Hallo.md", b"# Hallo plugin\n", None);
    fs.write_file("/vault/Orphan.md", b"# Real orphan\n", None);
    fs.write_file("/vault/Plugins.md", b"# Root note named Plugins\n", None);
    fs.write_file("/vault/Plugins2/Orphan.md", b"# Not plugin folder\n", None);
    fs.write_file(
        "/vault/Notes/Plugins/Orphan.md",
        b"# Nested not special\n",
        None,
    );

    let mut shell = new_shell(&fs, "/vault");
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
            ("Notes/Plugins/Orphan.md", CleanupItemKind::OrphanPage),
            ("Orphan.md", CleanupItemKind::OrphanPage),
            ("Plugins.md", CleanupItemKind::OrphanPage),
            ("Plugins2/Orphan.md", CleanupItemKind::OrphanPage),
            ("assets/unused.png", CleanupItemKind::Attachment),
        ]
    );
}

#[test]
fn cleanup_scan_never_offers_the_notebooks_extensions_and_its_theme() {
    let fs = MemFs::new();
    for dir in ["/vault/Rozszerzenia", "/vault/Motywy", "/vault/.brulion"] {
        fs.mkdir_p(dir);
    }
    let luau = "```luau\nbrulion.command('licz', function() end)\n```\n";
    for (path, text) in [
        (
            "/vault/.brulion/config.json",
            r#"{"themePage":"Motywy/Nocny.md"}"#.to_owned(),
        ),
        (
            "/vault/Rozszerzenia/Moje rozszerzenie.md",
            format!("---\ntags: [rozszerzenie]\n---\n{luau}"),
        ),
        (
            "/vault/Licznik.md",
            format!("- Licznik słów #rozszerzenie\n\n{luau}"),
        ),
        ("/vault/Motywy/Nocny.md", "# Nocny\n".to_owned()),
        ("/vault/Motywy/Dzienny.md", "# Dzienny\n".to_owned()),
        (
            "/vault/Notatka o Luau.md",
            format!("# Notatka o Luau\n\n{luau}"),
        ),
        ("/vault/Sierota.md", "# Sierota\n".to_owned()),
    ] {
        fs.write_file(path, text.as_bytes(), None);
    }

    let mut shell = new_shell(&fs, "/vault");
    let scan: CleanupScanResult =
        serde_json::from_value(shell.handle_rpc("cleanup.scan", json!({})).unwrap()).unwrap();
    let mut offered: Vec<&str> = scan.items.iter().map(|i| i.path.as_str()).collect();
    offered.sort_unstable();
    assert_eq!(
        offered,
        ["Motywy/Dzienny.md", "Notatka o Luau.md", "Sierota.md"]
    );
}

#[test]
fn periodic_weekly_and_monthly_list_and_open() {
    let fs = MemFs::new();
    fs.mkdir_p("/vault/templates");
    fs.write_file(
        "/vault/templates/weekly.md",
        b"# {{title}}\nPeriod: {{date}} .. {{end}} (W{{week}})\n",
        None,
    );
    fs.write_file("/vault/templates/monthly.md", b"# {{month}}\n", None);

    let mut shell = new_shell(&fs, "/vault");

    let initial: PeriodicListResult =
        serde_json::from_value(shell.handle_rpc("periodic.list", json!({})).unwrap()).unwrap();
    assert_eq!(initial.current_weekly.period, PeriodicKind::Weekly);
    assert_eq!(initial.current_weekly.date, "2026-12-07");
    assert_eq!(initial.current_weekly.path, "journals/2026-W50.md");
    assert!(!initial.current_weekly.exists);
    assert_eq!(initial.current_monthly.period, PeriodicKind::Monthly);
    assert_eq!(initial.current_monthly.date, "2026-12-01");
    assert_eq!(initial.current_monthly.path, "journals/2026-12.md");
    assert!(!initial.current_monthly.exists);
    assert!(initial.weekly.is_empty());
    assert!(initial.monthly.is_empty());

    // Open the current weekly note: its page, shown as what the week starts with (the weekly
    // template). Opening makes no file and tells of no change: the note is written by its
    // first change (tests/unwritten_days.rs).
    let _ = shell.drain_events();
    let opened_week: PeriodicOpenResult = serde_json::from_value(
        shell
            .handle_rpc("periodic.open", json!({ "period": "weekly" }))
            .unwrap(),
    )
    .unwrap();
    assert!(!opened_week.created);
    assert_eq!(opened_week.path, "journals/2026-W50.md");
    assert_eq!(opened_week.page_id, "journals/2026-W50.md");
    assert_eq!(opened_week.period, PeriodicKind::Weekly);
    assert!(shell.drain_events().is_empty());
    assert!(fs.file("/vault/journals/2026-W50.md").is_none());

    let week_page: PageDetail = serde_json::from_value(
        shell
            .handle_rpc("page.read", json!({ "pageId": opened_week.page_id }))
            .unwrap(),
    )
    .unwrap();
    assert_eq!(week_page.unwritten, Some(true));
    assert!(week_page.content.contains("2026-12-07 .. 2026-12-13"));
    assert!(week_page.content.contains("W50"));

    // Opening again is the same page, still not made.
    let reopened_week: PeriodicOpenResult = serde_json::from_value(
        shell
            .handle_rpc("periodic.open", json!({ "period": "weekly" }))
            .unwrap(),
    )
    .unwrap();
    assert!(!reopened_week.created);
    assert_eq!(reopened_week.page_id, opened_week.page_id);

    // Open an explicit monthly date
    let opened_month: PeriodicOpenResult = serde_json::from_value(
        shell
            .handle_rpc(
                "periodic.open",
                json!({ "period": "monthly", "date": "2026-11-15" }),
            )
            .unwrap(),
    )
    .unwrap();
    assert!(!opened_month.created);
    assert_eq!(opened_month.path, "journals/2026-11.md");
    assert!(fs.file("/vault/journals/2026-11.md").is_none());

    // Written in, each is a note: the template with what was written, and a change is told.
    for page_id in [&opened_week.page_id, &opened_month.page_id] {
        shell
            .handle_rpc(
                "editor.command",
                json!({ "pageId": page_id, "command": { "type": "appendBlock", "text": "Przegląd: żółw" } }),
            )
            .unwrap();
    }
    let week_file = String::from_utf8(fs.file("/vault/journals/2026-W50.md").unwrap()).unwrap();
    assert!(
        week_file.contains("Period: 2026-12-07 .. 2026-12-13 (W50)"),
        "{week_file}"
    );
    assert!(week_file.contains("Przegląd: żółw"), "{week_file}");
    assert!(
        shell
            .drain_events()
            .iter()
            .any(|e| matches!(e, ShellEvent::VaultChanged { .. }))
    );

    // Filtered periodic.list
    let weekly_only: PeriodicListResult = serde_json::from_value(
        shell
            .handle_rpc("periodic.list", json!({ "period": "weekly" }))
            .unwrap(),
    )
    .unwrap();
    assert!(weekly_only.current_weekly.exists);
    assert_eq!(weekly_only.weekly.len(), 1);
    assert!(weekly_only.monthly.is_empty());

    let all_periodic: PeriodicListResult =
        serde_json::from_value(shell.handle_rpc("periodic.list", json!({})).unwrap()).unwrap();
    assert_eq!(all_periodic.weekly.len(), 1);
    assert_eq!(all_periodic.monthly.len(), 1);
}

#[test]
fn templates_list_create_page_with_variable_expansion_and_save_from_page() {
    let fs = MemFs::new();
    fs.mkdir_p("/vault/Templates");
    fs.write_file(
        "/vault/Templates/Spotkanie.md",
        concat!(
            "---\n",
            "tags: [spotkanie]\n",
            "---\n",
            "# {{title}}\n",
            "Data: {{date}} {{time}} | Tydzień: {{week}} | Miesiąc: {{month}}\n",
        )
        .as_bytes(),
        None,
    );

    let mut shell = new_shell(&fs, "/vault");

    let listed: TemplatesListResult =
        serde_json::from_value(shell.handle_rpc("templates.list", json!({})).unwrap()).unwrap();
    assert_eq!(listed.templates.len(), 1);
    assert_eq!(listed.templates[0].name, "Spotkanie");
    assert_eq!(listed.templates[0].path, "Templates/Spotkanie.md");
    assert!(listed.templates[0].preview.contains("{{title}}"));

    let _ = shell.drain_events();
    let created: TemplateCreatePageResult = serde_json::from_value(
        shell
            .handle_rpc(
                "templates.createPage",
                json!({
                    "templatePath": "Templates/Spotkanie.md",
                    "title": "Plan Q1"
                }),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(created.page_id, created.path);
    assert!(created.path.ends_with("Plan Q1.md"));

    let detail: PageDetail = serde_json::from_value(
        shell
            .handle_rpc("page.read", json!({ "pageId": created.page_id }))
            .unwrap(),
    )
    .unwrap();
    assert!(detail.content.contains("# Plan Q1"));
    assert!(detail.content.contains("Data: 2026-12-07 14:00"));
    assert!(detail.content.contains("Tydzień: 50"));
    assert!(detail.content.contains("Miesiąc: grudzień"));

    // Save the created page as a new reusable template
    let saved: TemplateSaveFromPageResult = serde_json::from_value(
        shell
            .handle_rpc(
                "templates.saveFromPage",
                json!({
                    "pageId": created.page_id,
                    "templateName": "Projekt / Q1.md"
                }),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(saved.name, "Projekt Q1");
    assert_eq!(saved.template_path, "Templates/Projekt Q1.md");

    let after_save: TemplatesListResult =
        serde_json::from_value(shell.handle_rpc("templates.list", json!({})).unwrap()).unwrap();
    assert_eq!(after_save.templates.len(), 2);
}

#[test]
fn stats_summary_computes_polish_aware_page_and_vault_metrics_and_streaks() {
    let fs = MemFs::new();
    fs.mkdir_p("/vault/journals");
    fs.mkdir_p("/vault/attachments");
    fs.write_file(
        "/vault/Polski.md",
        concat!(
            "---\n",
            "tags: [polski, notatki]\n",
            "---\n",
            "# Zażółć gęślą jaźń\n",
            "- [ ] Przygotować 1\u{00A0}200 zł dla [[Cel]]\n",
            "- [x] Gotowe zadanie\n",
            "```rust\n",
            "fn ignored_in_stats() {}\n",
            "```\n",
        )
        .as_bytes(),
        None,
    );
    fs.write_file("/vault/Cel.md", b"Powrotny link do [[Polski]].\n", None);
    fs.write_file("/vault/attachments/diagram.png", b"\x89PNG", None);

    // Current 3-day journal streak ending today (2026-12-05..2026-12-07)
    for d in ["2026-12-05", "2026-12-06", "2026-12-07"] {
        fs.write_file(&format!("/vault/journals/{d}.md"), b"- Wpis\n", None);
    }
    // Earlier 4-day journal streak (2026-11-01..2026-11-04)
    for d in ["2026-11-01", "2026-11-02", "2026-11-03", "2026-11-04"] {
        fs.write_file(
            &format!("/vault/journals/{d}.md"),
            b"- Starszy wpis\n",
            None,
        );
    }

    let mut shell = new_shell(&fs, "/vault");

    let summary: StatsSummaryResult = serde_json::from_value(
        shell
            .handle_rpc("stats.summary", json!({ "pageId": "Polski.md" }))
            .unwrap(),
    )
    .unwrap();

    let page = summary.page.expect("page stats present");
    assert_eq!(page.page_id, "Polski.md");
    assert_eq!(page.title, "Polski");
    // "Zażółć gęślą jaźń" (3) + "Przygotować 1 200 zł dla Cel" (5, NBSP groups thousands) +
    // "Gotowe zadanie" (2) = 10 words; fenced code block and frontmatter excluded!
    assert_eq!(page.words, 10);
    assert!(page.characters > page.characters_no_spaces);
    assert_eq!(page.reading_minutes, 1);
    assert_eq!(page.open_tasks, 1);
    assert_eq!(page.done_tasks, 1);
    assert_eq!(page.outgoing_links, 1);
    assert_eq!(page.backlinks, 1);

    assert_eq!(summary.vault.total_pages, 9);
    assert_eq!(summary.vault.total_journal_days, 7);
    assert!(summary.vault.total_words >= page.words);
    assert!(summary.vault.total_chars >= page.characters);
    assert!(summary.vault.total_chars_no_spaces >= page.characters_no_spaces);
    assert!(summary.vault.total_reading_minutes >= 1);
    assert_eq!(summary.vault.total_tasks_open, 1);
    assert_eq!(summary.vault.total_tasks_done, 1);
    assert!(summary.vault.total_tags >= 2);
    assert_eq!(summary.vault.total_attachments, 1);
    assert_eq!(summary.vault.current_journal_streak_days, 3);
    assert_eq!(summary.vault.longest_journal_streak_days, 4);
}

#[test]
fn page_qr_encodes_short_and_multipart_notes() {
    let fs = MemFs::new();
    fs.mkdir_p("/vault");
    fs.write_file(
        "/vault/Krotka.md",
        b"Zaz\xc3\xb3\xc5\x82\xc4\x87 g\xc4\x99\xc5\x9bl\xc4\x85 ja\xc5\xba\xc5\x84.\n",
        None,
    );
    let long_body = "Wiersz notatki do podzialu na wiele kodow QR w Brulionie.\n".repeat(90);
    fs.write_file("/vault/Dluga.md", long_body.as_bytes(), None);

    let mut shell = new_shell(&fs, "/vault");

    let short_qr: PageQrResult = serde_json::from_value(
        shell
            .handle_rpc("page.qr", json!({ "pageId": "Krotka.md" }))
            .unwrap(),
    )
    .unwrap();
    assert_eq!(short_qr.page_id, "Krotka.md");
    assert_eq!(short_qr.title, "Krotka");
    assert!(!short_qr.truncated);
    assert_eq!(short_qr.parts.len(), 1);
    assert_eq!(short_qr.parts[0].index, 1);
    assert_eq!(short_qr.parts[0].total, 1);
    assert!(short_qr.parts[0].size >= 21);
    assert_eq!(short_qr.parts[0].rows.len(), short_qr.parts[0].size);
    for row in &short_qr.parts[0].rows {
        assert_eq!(row.len(), short_qr.parts[0].size);
        assert!(row.bytes().all(|b| b == b'0' || b == b'1'));
    }

    let long_qr: PageQrResult = serde_json::from_value(
        shell
            .handle_rpc("page.qr", json!({ "pageId": "Dluga.md" }))
            .unwrap(),
    )
    .unwrap();
    assert!(!long_qr.truncated);
    assert!(long_qr.parts.len() >= 2);
    for (idx, part) in long_qr.parts.iter().enumerate() {
        assert_eq!(part.index, idx + 1);
        assert_eq!(part.total, long_qr.parts.len());
        assert_eq!(part.rows.len(), part.size);
        assert!(part.size >= 21);
    }
}

#[test]
fn tasks_ignore_frontmatter_excluded_from_pages_meta_tree_and_stats() {
    let fs = MemFs::new();
    fs.mkdir_p("/vault/Templates");
    fs.write_file(
        "/vault/Templates/Daily Template.md",
        concat!(
            "---\n",
            "title: Daily Template\n",
            "tasks: ignore\n",
            "---\n",
            "# Daily Template\n",
            "- [ ] Template task ąćęłńóśźż\n",
            "- [ ] Another template item\n",
        )
        .as_bytes(),
        None,
    );
    fs.write_file(
        "/vault/Active.md",
        concat!("# Active\n", "- [ ] Real task ąćęłńóśźż\n").as_bytes(),
        None,
    );

    let mut shell = new_shell(&fs, "/vault");

    // 1. pages.listMeta (All Pages)
    let meta: PagesListMetaResult =
        serde_json::from_value(shell.handle_rpc("pages.listMeta", json!({})).unwrap()).unwrap();
    let tpl_meta = meta
        .pages
        .iter()
        .find(|p| p.id == "Templates/Daily Template.md")
        .expect("template page present in pages.listMeta");
    let active_meta = meta
        .pages
        .iter()
        .find(|p| p.id == "Active.md")
        .expect("active page present in pages.listMeta");
    assert_eq!(tpl_meta.open_tasks, 0);
    assert_eq!(active_meta.open_tasks, 1);

    // 2. tree.list (sidebar tree + total open_tasks)
    let tree: TreeListResult =
        serde_json::from_value(shell.handle_rpc("tree.list", json!({})).unwrap()).unwrap();
    let tpl_tree = tree
        .folders
        .iter()
        .flat_map(|f| f.pages.iter())
        .find(|p| p.id == "Templates/Daily Template.md")
        .expect("template page present in tree.list");
    let active_tree = tree
        .folders
        .iter()
        .flat_map(|f| f.pages.iter())
        .find(|p| p.id == "Active.md")
        .expect("active page present in tree.list");
    assert_eq!(tpl_tree.open_tasks, 0);
    assert_eq!(active_tree.open_tasks, 1);
    assert_eq!(tree.open_tasks, 1);

    // 3. stats.summary (page stats + vault total_tasks_open)
    let stats: StatsSummaryResult = serde_json::from_value(
        shell
            .handle_rpc(
                "stats.summary",
                json!({ "pageId": "Templates/Daily Template.md" }),
            )
            .unwrap(),
    )
    .unwrap();
    let tpl_stats = stats.page.expect("template page stats present");
    assert_eq!(tpl_stats.open_tasks, 0);
    assert_eq!(tpl_stats.done_tasks, 0);
    assert_eq!(stats.vault.total_tasks_open, 1);
}

#[test]
fn stats_summary_incremental_cache_recounts_only_changed_file_and_matches_full_recount() {
    let fs = MemFs::new();
    fs.mkdir_p("/vault/journals");
    fs.mkdir_p("/vault/Projekty");

    let note_count: u64 = 20;
    for i in 1..=note_count {
        let path = if i % 4 == 0 {
            format!("/vault/Projekty/Projekt {i:02} żółw.md")
        } else {
            format!("/vault/Notatka {i:02}.md")
        };
        let body = format!(
            "---\ntags: [notatka{i}, polski]\n---\n# Notatka {i} zażółć gęślą jaźń\n- [ ] Zadanie {i} za 1\u{00A0}250 zł\n- Zwykły akapit z ąćęłńóśźż numer {i}.\n"
        );
        fs.write_file(&path, body.as_bytes(), None);
    }

    // Helper: open a brand-new AppShell on the exact same MemFs to compute an independent,
    // cold full-vault recount for strict equality verification.
    let assert_matches_full_recount = |shell: &mut AppShell, page_id: Option<&str>| {
        let params = match page_id {
            Some(pid) => json!({ "pageId": pid }),
            None => json!({}),
        };
        let cached: StatsSummaryResult =
            serde_json::from_value(shell.handle_rpc("stats.summary", params.clone()).unwrap())
                .unwrap();

        let mut fresh = new_shell(&fs, "/vault");
        let full: StatsSummaryResult =
            serde_json::from_value(fresh.handle_rpc("stats.summary", params).unwrap()).unwrap();

        assert_eq!(
            cached.vault, full.vault,
            "vault totals must equal full recount"
        );
        assert_eq!(cached.page, full.page, "page stats must equal full recount");
        cached
    };

    let mut shell = new_shell(&fs, "/vault");

    // 1. Cold open must not eagerly count all notes (zero cold-start cost).
    assert_eq!(shell.stats_markdown_count_calls(), 0);

    // 2. First stats.summary populates the cache once (20 notes, active page reused -> 20, not 21).
    let before = shell.stats_markdown_count_calls();
    let initial = assert_matches_full_recount(&mut shell, Some("Notatka 01.md"));
    assert_eq!(
        shell.stats_markdown_count_calls() - before,
        note_count,
        "initial cold stats.summary should count each of the {note_count} markdown files once"
    );
    assert_eq!(initial.vault.total_pages, note_count as usize);

    // 3. Repeated stats.summary with no edits must perform 0 recounts.
    let before = shell.stats_markdown_count_calls();
    let _ = assert_matches_full_recount(&mut shell, Some("Notatka 01.md"));
    assert_eq!(shell.stats_markdown_count_calls() - before, 0);

    // 4. Editing ONE note via editor.command recounts ONLY that 1 file.
    shell
        .handle_rpc(
            "editor.command",
            json!({
                "pageId": "Notatka 01.md",
                "command": {
                    "type": "appendBlock",
                    "text": "Dopisany blok po polsku: ąćęłńóśźż źdźbło łąki",
                    "indent": 0
                }
            }),
        )
        .unwrap();
    let before = shell.stats_markdown_count_calls();
    let after_cmd = assert_matches_full_recount(&mut shell, Some("Notatka 01.md"));
    assert_eq!(
        shell.stats_markdown_count_calls() - before,
        1,
        "editor.command on 1 note must recount ONLY that 1 file"
    );
    assert!(after_cmd.vault.total_words > initial.vault.total_words);

    // 5. Editing ONE note via page.write with Polish diacritics recounts ONLY that 1 file.
    shell
        .handle_rpc(
            "page.write",
            json!({
                "pageId": "Notatka 02.md",
                "content": "# Zażółć gęślą jaźń\nNowe 2\u{00A0}000 słów: ąćęłńóśźż.\n"
            }),
        )
        .unwrap();
    let before = shell.stats_markdown_count_calls();
    let _ = assert_matches_full_recount(&mut shell, Some("Notatka 02.md"));
    assert_eq!(
        shell.stats_markdown_count_calls() - before,
        1,
        "page.write on 1 note must recount ONLY that 1 file"
    );

    // 6. Creating a new note recounts ONLY the 1 newly created file.
    let created: PageDetail = serde_json::from_value(
        shell
            .handle_rpc(
                "page.create",
                json!({
                    "title": "Świeża notatka",
                    "content": "# Świeża notatka\nŻółw i chrząszcz w trzcinie.\n"
                }),
            )
            .unwrap(),
    )
    .unwrap();
    let before = shell.stats_markdown_count_calls();
    let after_create = assert_matches_full_recount(&mut shell, Some(&created.id));
    assert_eq!(
        shell.stats_markdown_count_calls() - before,
        1,
        "page.create must count ONLY the new file"
    );
    assert_eq!(after_create.vault.total_pages, note_count as usize + 1);

    // 7. Renaming that note recounts at most 1 file and matches a full recount.
    let renamed: PageDetail = serde_json::from_value(
        shell
            .handle_rpc(
                "page.rename",
                json!({
                    "pageId": created.id,
                    "title": "Przeniesiona gęś"
                }),
            )
            .unwrap(),
    )
    .unwrap();
    let before = shell.stats_markdown_count_calls();
    let after_rename = assert_matches_full_recount(&mut shell, Some(&renamed.id));
    assert!(
        shell.stats_markdown_count_calls() - before <= 1,
        "page.rename must recount at most 1 file, got {}",
        shell.stats_markdown_count_calls() - before
    );
    assert_eq!(after_rename.vault.total_pages, note_count as usize + 1);

    // 8. Deleting that note requires 0 recounts and matches a full recount.
    shell
        .handle_rpc("page.delete", json!({ "pageId": renamed.id }))
        .unwrap();
    let before = shell.stats_markdown_count_calls();
    let after_delete = assert_matches_full_recount(&mut shell, None);
    assert_eq!(
        shell.stats_markdown_count_calls() - before,
        0,
        "page.delete must subtract cached counts without recounting any file"
    );
    assert_eq!(after_delete.vault.total_pages, note_count as usize);

    // 9. External change on disk (direct MemFs write + open_vault reload, matching
    //    AppBackend::on_external_change) recounts ONLY the 1 modified file.
    fs.write_file(
        "/vault/Notatka 05.md",
        "# Zmieniona z zewnątrz\nSyncthing dopisał cztery polskie słowa: ąćęłńóśźż.\n".as_bytes(),
        None,
    );
    shell.open_vault("/vault").unwrap();
    let before = shell.stats_markdown_count_calls();
    let _ = assert_matches_full_recount(&mut shell, Some("Notatka 05.md"));
    assert_eq!(
        shell.stats_markdown_count_calls() - before,
        1,
        "external single-file edit + reload must recount ONLY that 1 changed file"
    );

    // 10. Sync conflict copy (unindexed markdown file) added externally and then resolved via
    //     conflicts.resolve keeps vault totals equal to a full recount.
    let conflict_rel = "Notatka 03.sync-conflict-20261207-140000-ABCDEFG.md";
    fs.write_file(
        &format!("/vault/{conflict_rel}"),
        "Zewnętrzny konflikt: źdźbło.\n".as_bytes(),
        None,
    );
    shell.open_vault("/vault").unwrap();
    let before = shell.stats_markdown_count_calls();
    let after_conflict_add = assert_matches_full_recount(&mut shell, None);
    assert_eq!(shell.stats_markdown_count_calls() - before, 1);
    assert_eq!(
        after_conflict_add.vault.total_pages,
        note_count as usize + 1
    );

    shell
        .handle_rpc(
            "conflicts.resolve",
            json!({ "conflictId": conflict_rel, "choice": "local" }),
        )
        .unwrap();
    let before = shell.stats_markdown_count_calls();
    let after_conflict_resolve = assert_matches_full_recount(&mut shell, None);
    assert_eq!(
        shell.stats_markdown_count_calls() - before,
        0,
        "resolving conflict by removing conflict copy should reuse all unchanged file counts"
    );
    assert_eq!(
        after_conflict_resolve.vault.total_pages,
        note_count as usize
    );

    // 11. Unwritten journal day counts only its starting text and leaves vault totals untouched.
    let before = shell.stats_markdown_count_calls();
    let unwritten = assert_matches_full_recount(&mut shell, Some("journals/2026-12-07.md"));
    assert_eq!(shell.stats_markdown_count_calls() - before, 1);
    assert_eq!(unwritten.vault.total_pages, note_count as usize);
}
