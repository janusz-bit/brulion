//! End-to-end tests for Wave 10 Obsidian parity features in `brulion-app-shell`:
//! lossless JSON Canvas 1.0, Obsidian Bases (`.base` + inline + Kanban moves),
//! typed YAML properties & vault-wide Properties View, hierarchical Bookmarks,
//! Note Composer (merge + extract), Unique Note Creator, Random Note, Link Unlinked Mention,
//! Base64 attachment saving, Templates Insert with Moment.js tokens & `{{cursor}}`,
//! CSS Snippets, Hotkeys, Workspaces, Graph color groups & Local Graph,
//! Obsidian Search Operators, Format Converter, Tab Pinning, and Backup Restore.

use std::sync::Arc;

use brulion_app_shell::{
    AppShell, BackupsCreateResult, BackupsRestoreResult, BasesEvaluateResult, BasesListResult,
    BasesSaveResult, BookmarksListResult, CanvasDocument, CanvasListResult, CanvasSaveResult,
    EncryptionNoteTransformResult, EncryptionUnlockNoteResult, FormatConvertResult,
    GraphDataResult, HotkeysListResult, PageBacklinksResult, PageDetail, PageExtractResult,
    PageLinkMentionResult, PageMergeResult, PageRandomResult, PageRichBlocksResult,
    PageSaveAttachmentResult, PlatformKind, PropertiesListResult, PropertiesManageResult,
    SearchQueryResult, ShellConfig, SnippetsListResult, TabsState, TemplatesInsertResult,
    UiLanguage, WorkspacesListResult,
};
use brulion_host::Clock;
use brulion_vault::memfs::MemFs;
use jiff::civil::{DateTime, date};
use jiff::tz::TimeZone;
use serde_json::json;

struct FixedClock {
    utc_ms: i64,
    local: DateTime,
}

impl Clock for FixedClock {
    fn now_utc_ms(&self) -> i64 {
        self.utc_ms
    }

    fn now_local(&self) -> DateTime {
        self.local
    }

    fn monotonic_ms(&self) -> u64 {
        42_000
    }
}

fn seeded_obsidian_shell() -> (AppShell, MemFs) {
    let fs = MemFs::new();
    fs.mkdir_p("/vault");
    fs.mkdir_p("/vault/Projekty");
    fs.mkdir_p("/vault/Szablony");
    fs.mkdir_p("/vault/.obsidian");
    fs.mkdir_p("/vault/.obsidian/snippets");
    fs.mkdir_p("/backups");

    fs.write_file(
        "/vault/Projekty/Żółć.md",
        concat!(
            "---\n",
            "status: todo\n",
            "budget: 1500\n",
            "done: false\n",
            "tag: projekt/alfa\n",
            "---\n",
            "# Projekt Żółć\n\n",
            "Omawiamy [[Architektura]] oraz zadania:\n",
            "- [ ] Zbudować bazę #projekt/alfa\n",
            "- [x] Zatwierdzić budżet\n\n",
            "Przypis badawczy[^1] oraz inline^[Notatka w locie].\n\n",
            "[^1]: Pełny opis przypisu ze znakami ąćęłńóśźż.\n\n",
            "```base\n",
            "views:\n",
            "  - type: kanban\n",
            "    name: Tablica\n",
            "    groupBy: status\n",
            "    order:\n",
            "      - file.name\n",
            "      - note.status\n",
            "      - note.budget\n",
            "```\n"
        )
        .as_bytes(),
        None,
    );

    fs.write_file(
        "/vault/Architektura.md",
        concat!(
            "---\n",
            "status: done\n",
            "budget: 3200\n",
            "---\n",
            "# Architektura\n\n",
            "Wspominamy Żółć bez linku w tym wierszu.\n",
            "Link markdown do [Żółć](Projekty/Żółć.md).\n"
        )
        .as_bytes(),
        None,
    );

    fs.write_file(
        "/vault/Szablony/Spotkanie.md",
        b"# {{title}} ({{date:YYYY-MM-DD}})\n\nNotatki: {{cursor}}\n",
        None,
    );

    fs.write_file(
        "/vault/Tablica.canvas",
        r##"{
  "nodes": [
    {"id":"g1","type":"group","x":0,"y":0,"width":600,"height":400,"label":"Grupa","background":"assets/bg.png","backgroundStyle":"cover","styleAttributes":{"shape":"pill"}},
    {"id":"f1","type":"file","x":20,"y":40,"width":220,"height":120,"file":"Projekty/Żółć.md","subpath":"#Projekt Żółć"},
    {"id":"l1","type":"link","x":300,"y":40,"width":220,"height":120,"url":"https://example.org"}
  ],
  "edges": [
    {"id":"e1","fromNode":"f1","fromSide":"right","toNode":"l1","toSide":"left","toEnd":"arrow","color":"4","label":"link"}
  ]
}"##
        .as_bytes(),
        None,
    );

    fs.write_file(
        "/vault/Projekty.base",
        b"views:\n  - type: table\n    name: Tabela\n    order:\n      - file.name\n      - note.status\n      - note.budget\n  - type: kanban\n    name: Board\n    groupBy: status\n",
        None,
    );

    fs.write_file(
        "/vault/.obsidian/snippets/custom.css",
        b".note-canvas { letter-spacing: 0.01em; }\n",
        None,
    );
    fs.write_file(
        "/vault/.obsidian/appearance.json",
        br#"{"enabledCssSnippets":["custom"]}"#,
        None,
    );

    let clock = Arc::new(FixedClock {
        utc_ms: 1_780_000_000_000,
        local: date(2026, 6, 15).at(14, 30, 0, 0),
    });

    let shell = AppShell::new(
        Arc::new(fs.clone()),
        clock,
        ShellConfig {
            platform: PlatformKind::Linux,
            language: UiLanguage::Pl,
            vault_path: Some("/vault".to_string()),
            backups_folder: Some("/backups".to_string()),
            time_zone: TimeZone::UTC,
            ..ShellConfig::default()
        },
    );
    (shell, fs)
}

#[test]
fn lossless_canvas_roundtrip_preserves_groups_links_subpaths_edges_and_style_attributes() {
    let (mut shell, fs) = seeded_obsidian_shell();

    let list: CanvasListResult =
        serde_json::from_value(shell.handle_rpc("canvas.list", json!({})).unwrap()).unwrap();
    assert_eq!(list.canvases.len(), 1);
    assert_eq!(list.canvases[0].node_count, 3);
    assert_eq!(list.canvases[0].edge_count, 1);

    let mut doc: CanvasDocument = serde_json::from_value(
        shell
            .handle_rpc("canvas.read", json!({ "canvasId": "Tablica.canvas" }))
            .unwrap(),
    )
    .unwrap();
    assert_eq!(doc.nodes[0].kind.as_deref(), Some("group"));
    assert_eq!(doc.nodes[0].background.as_deref(), Some("assets/bg.png"));
    assert_eq!(doc.nodes[1].subpath.as_deref(), Some("#Projekt Żółć"));
    assert_eq!(doc.nodes[2].url.as_deref(), Some("https://example.org"));
    assert_eq!(doc.edges[0].from_side.as_deref(), Some("right"));
    assert_eq!(doc.edges[0].to_end.as_deref(), Some("arrow"));

    // Move only node 2 and save back — node 0's unknown `styleAttributes` must survive byte-for-byte!
    doc.nodes[2].x = 340.0;
    let _: CanvasSaveResult = serde_json::from_value(
        shell
            .handle_rpc("canvas.save", json!({ "canvas": doc }))
            .unwrap(),
    )
    .unwrap();

    let raw = String::from_utf8(fs.file("/vault/Tablica.canvas").unwrap()).unwrap();
    assert!(
        raw.contains("\"styleAttributes\""),
        "lost styleAttributes:\n{raw}"
    );
    assert!(
        raw.contains("\"subpath\":\"#Projekt Żółć\""),
        "lost subpath:\n{raw}"
    );
    assert!(
        raw.contains("\"fromSide\":\"right\""),
        "lost fromSide:\n{raw}"
    );
}

#[test]
fn bases_evaluate_and_kanban_card_move_updates_yaml_and_inline_rich_blocks() {
    let (mut shell, _) = seeded_obsidian_shell();

    let list: BasesListResult =
        serde_json::from_value(shell.handle_rpc("bases.list", json!({})).unwrap()).unwrap();
    assert_eq!(list.bases.len(), 1);
    assert_eq!(list.bases[0].view_count, 2);

    let eval: BasesEvaluateResult = serde_json::from_value(
        shell
            .handle_rpc(
                "bases.evaluate",
                json!({ "path": "Projekty.base", "viewName": "Board" }),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(eval.result.kind, "board");
    assert!(eval.result.groups.len() >= 2);
    assert_eq!(eval.result.group_property.as_deref(), Some("status"));

    // Move card Projekty/Żółć.md from status=todo -> status=in-progress via bases.save
    let saved: BasesSaveResult = serde_json::from_value(
        shell
            .handle_rpc(
                "bases.save",
                json!({
                    "rowPageId": "Projekty/Żółć.md",
                    "property": "status",
                    "value": "in-progress"
                }),
            )
            .unwrap(),
    )
    .unwrap();
    assert!(saved.ok);

    let page: PageDetail = serde_json::from_value(
        shell
            .handle_rpc("page.read", json!({ "pageId": "Projekty/Żółć.md" }))
            .unwrap(),
    )
    .unwrap();
    assert!(page.content.contains("status: in-progress"));

    // Check inline ```base block AND footnotes in page.richBlocks
    let rich: PageRichBlocksResult = serde_json::from_value(
        shell
            .handle_rpc("page.richBlocks", json!({ "pageId": "Projekty/Żółć.md" }))
            .unwrap(),
    )
    .unwrap();
    assert_eq!(rich.bases.len(), 1);
    assert_eq!(rich.footnotes.len(), 2);
}

#[test]
fn typed_properties_global_view_bookmarks_snippets_hotkeys_workspaces_and_search() {
    let (mut shell, _) = seeded_obsidian_shell();

    // Typed property write (checkbox + number)
    shell
        .handle_rpc(
            "page.setProperty",
            json!({
                "pageId": "Projekty/Żółć.md",
                "key": "done",
                "value": "true",
                "valueType": "checkbox"
            }),
        )
        .unwrap();

    let props: PropertiesListResult =
        serde_json::from_value(shell.handle_rpc("properties.list", json!({})).unwrap()).unwrap();
    assert!(
        props
            .properties
            .iter()
            .any(|p| p.key == "budget" && p.value_type == "number")
    );

    let managed: PropertiesManageResult = serde_json::from_value(
        shell
            .handle_rpc(
                "properties.manage",
                json!({ "action": "rename", "key": "budget", "newKey": "koszt" }),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(managed.modified_pages, 2);
    assert!(managed.properties.iter().any(|p| p.key == "koszt"));

    // Bookmarks save & list
    let saved_bm: BookmarksListResult = serde_json::from_value(
        shell
            .handle_rpc(
                "bookmarks.save",
                json!({
                    "items": [{
                        "id": "g1",
                        "kind": "group",
                        "title": "Ważne",
                        "items": [{ "id": "b1", "kind": "file", "title": "Żółć", "path": "Projekty/Żółć.md" }]
                    }]
                }),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(saved_bm.items.len(), 1);
    assert_eq!(saved_bm.items[0].items.len(), 1);

    // Snippets (reads .obsidian/snippets fallback + saves to .brulion/snippets)
    let snips: SnippetsListResult =
        serde_json::from_value(shell.handle_rpc("snippets.list", json!({})).unwrap()).unwrap();
    assert_eq!(snips.snippets.len(), 1);
    assert!(snips.snippets[0].enabled);

    let snips2: SnippetsListResult = serde_json::from_value(
        shell
            .handle_rpc(
                "snippets.save",
                json!({ "name": "polish-headers", "css": "h1 { font-weight: 700; }", "enabled": true }),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(snips2.snippets.len(), 2);

    // Hotkeys & Workspaces
    let hk: HotkeysListResult = serde_json::from_value(
        shell
            .handle_rpc(
                "hotkeys.set",
                json!({ "commandId": "go-bases", "keys": "Ctrl+Shift+B" }),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(hk.bindings.len(), 1);

    let ws: WorkspacesListResult = serde_json::from_value(
        shell
            .handle_rpc(
                "workspaces.save",
                json!({ "name": "Pisanie", "stateJson": "{\"split\":true}" }),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(ws.workspaces.len(), 1);

    // Obsidian search operators
    let sr: SearchQueryResult = serde_json::from_value(
        shell
            .handle_rpc(
                "search.query",
                json!({ "query": "path:Projekty task-todo:bazę [koszt:1500]" }),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(sr.total, 1);
    assert_eq!(sr.results[0].page_id, "Projekty/Żółć.md");
    assert!(sr.explain.is_some());

    // Graph with color groups & local depth
    shell
        .handle_rpc(
            "graph.saveConfig",
            json!({
                "config": {
                    "colorGroups": [{ "query": "path:Projekty", "color": "#ff7a66" }],
                    "showTags": true,
                    "showAttachments": false,
                    "showOrphans": true,
                    "showArrows": true,
                    "centerStrength": 0.5,
                    "repelStrength": 10.0,
                    "linkStrength": 0.8,
                    "linkDistance": 120.0
                }
            }),
        )
        .unwrap();
    let graph: GraphDataResult = serde_json::from_value(
        shell
            .handle_rpc(
                "graph.data",
                json!({ "centerPageId": "Projekty/Żółć.md", "depth": 1, "includeTags": true }),
            )
            .unwrap(),
    )
    .unwrap();
    assert!(
        graph
            .nodes
            .iter()
            .any(|n| n.id == "Projekty/Żółć.md" && n.group_color.as_deref() == Some("#ff7a66"))
    );
}

#[test]
fn graph_tags_switch_adds_tags_without_missing_pages() {
    let fs = MemFs::new();
    fs.mkdir_p("/vault");
    fs.write_file(
        "/vault/Notatka.md",
        "# Notatka\n\n- #projekt #żółć\n- [[Brakująca strona]]\n".as_bytes(),
        None,
    );
    let mut shell = AppShell::new(
        Arc::new(fs),
        Arc::new(FixedClock {
            utc_ms: 1_796_724_000_000,
            local: date(2026, 12, 8).at(10, 0, 0, 0),
        }),
        ShellConfig {
            platform: PlatformKind::Linux,
            language: UiLanguage::Pl,
            vault_path: Some("/vault".to_string()),
            ..ShellConfig::default()
        },
    );

    // Turning Tags on must add tag nodes and nothing else (never unresolved missing pages).
    let tags_only: GraphDataResult = serde_json::from_value(
        shell
            .handle_rpc("graph.data", json!({ "includeTags": true }))
            .unwrap(),
    )
    .unwrap();
    assert!(
        tags_only
            .nodes
            .iter()
            .any(|n| n.kind.as_deref() == Some("tag") && n.id == "#projekt"),
        "expected #projekt tag node, got: {:?}",
        tags_only.nodes
    );
    assert!(
        tags_only
            .nodes
            .iter()
            .any(|n| n.kind.as_deref() == Some("tag") && n.id == "#żółć"),
        "expected #żółć tag node, got: {:?}",
        tags_only.nodes
    );
    assert!(
        !tags_only
            .nodes
            .iter()
            .any(|n| n.kind.as_deref() == Some("missing")),
        "Tags switch must not include missing pages, got: {:?}",
        tags_only.nodes
    );

    // Asking for missing pages alone must include missing pages and no tag nodes.
    let missing_only: GraphDataResult = serde_json::from_value(
        shell
            .handle_rpc(
                "graph.data",
                json!({ "includeTags": false, "includeMissing": true }),
            )
            .unwrap(),
    )
    .unwrap();
    assert!(
        missing_only
            .nodes
            .iter()
            .any(|n| n.kind.as_deref() == Some("missing") && n.title == "Brakująca strona"),
        "expected missing page node, got: {:?}",
        missing_only.nodes
    );
    assert!(
        !missing_only
            .nodes
            .iter()
            .any(|n| n.kind.as_deref() == Some("tag")),
        "includeMissing alone must not include tag nodes, got: {:?}",
        missing_only.nodes
    );

    // Neither flag -> only existing note nodes (note nodes omit `kind`).
    let plain: GraphDataResult = serde_json::from_value(
        shell
            .handle_rpc(
                "graph.data",
                json!({ "includeTags": false, "includeMissing": false }),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(plain.nodes.len(), 1);
    assert_eq!(plain.nodes[0].id, "Notatka.md");
    assert_eq!(plain.nodes[0].kind, None);

    // Both flags -> note, tags, and missing page.
    let both: GraphDataResult = serde_json::from_value(
        shell
            .handle_rpc(
                "graph.data",
                json!({ "includeTags": true, "includeMissing": true }),
            )
            .unwrap(),
    )
    .unwrap();
    assert!(both.nodes.iter().any(|n| n.kind.as_deref() == Some("tag")));
    assert!(
        both.nodes
            .iter()
            .any(|n| n.kind.as_deref() == Some("missing"))
    );

    // Saved config showTags = true with no explicit param also adds tags only.
    shell
        .handle_rpc(
            "graph.saveConfig",
            json!({
                "config": {
                    "colorGroups": [],
                    "showTags": true,
                    "showAttachments": false,
                    "showOrphans": true,
                    "showArrows": true,
                    "centerStrength": 0.5,
                    "repelStrength": 10.0,
                    "linkStrength": 0.8,
                    "linkDistance": 120.0
                }
            }),
        )
        .unwrap();
    let from_config: GraphDataResult =
        serde_json::from_value(shell.handle_rpc("graph.data", json!({})).unwrap()).unwrap();
    assert!(
        from_config
            .nodes
            .iter()
            .any(|n| n.kind.as_deref() == Some("tag") && n.id == "#projekt")
    );
    assert!(
        !from_config
            .nodes
            .iter()
            .any(|n| n.kind.as_deref() == Some("missing"))
    );
}

#[test]
fn composer_unique_random_mentions_attachments_templates_format_tabs_and_backup_restore() {
    let (mut shell, _) = seeded_obsidian_shell();

    // Outgoing links on page.backlinks
    let bl: PageBacklinksResult = serde_json::from_value(
        shell
            .handle_rpc("page.backlinks", json!({ "pageId": "Projekty/Żółć.md" }))
            .unwrap(),
    )
    .unwrap();
    assert_eq!(bl.outgoing.len(), 1);
    assert_eq!(bl.outgoing[0].page_id, "Architektura.md");

    // Link unlinked mention of Żółć in Architektura.md
    let lm: PageLinkMentionResult = serde_json::from_value(
        shell
            .handle_rpc(
                "page.linkMention",
                json!({
                    "sourcePageId": "Architektura.md",
                    "targetPageId": "Projekty/Żółć.md",
                    "snippet": "bez linku"
                }),
            )
            .unwrap(),
    )
    .unwrap();
    assert!(lm.linked);

    // Format converter (tag -> tags, markdown link -> wikilink)
    let conv: FormatConvertResult = serde_json::from_value(
        shell
            .handle_rpc(
                "format.convert",
                json!({ "normalizeYamlProperties": true, "linksToWikilinks": true, "dryRun": false }),
            )
            .unwrap(),
    )
    .unwrap();
    assert!(conv.modified_pages >= 2);

    // Templates insert with Moment.js format + {{cursor}}
    let tmpl: TemplatesInsertResult = serde_json::from_value(
        shell
            .handle_rpc(
                "templates.insert",
                json!({ "templatePath": "Szablony/Spotkanie.md", "title": "Plan" }),
            )
            .unwrap(),
    )
    .unwrap();
    assert!(tmpl.expanded.contains("# Plan (2026-06-15)"));
    assert!(tmpl.cursor_offset.is_some());

    // Unique Note Creator + Random Note
    let uniq: PageDetail = serde_json::from_value(
        shell
            .handle_rpc("page.createUnique", json!({ "titleSuffix": "Pomysł" }))
            .unwrap(),
    )
    .unwrap();
    assert!(uniq.id.contains("202606151430"));

    let rand: PageRandomResult = serde_json::from_value(
        shell
            .handle_rpc("page.random", json!({ "excludePageId": uniq.id }))
            .unwrap(),
    )
    .unwrap();
    assert!(rand.page_id.is_some());

    // Note Composer: Extract & Merge
    let extracted: PageExtractResult = serde_json::from_value(
        shell
            .handle_rpc(
                "page.extract",
                json!({
                    "sourcePageId": "Projekty/Żółć.md",
                    "title": "Wydzielony Fragment",
                    "selection": "Omawiamy [[Architektura]] oraz zadania:"
                }),
            )
            .unwrap(),
    )
    .unwrap();
    assert!(
        extracted
            .source_page
            .content
            .contains("[[Wydzielony Fragment]]")
    );

    let merged: PageMergeResult = serde_json::from_value(
        shell
            .handle_rpc(
                "page.merge",
                json!({
                    "sourcePageId": extracted.created_page.id,
                    "targetPageId": "Architektura.md",
                    "deleteSource": true
                }),
            )
            .unwrap(),
    )
    .unwrap();
    assert!(merged.deleted_source);
    assert!(merged.target_page.content.contains("Wydzielony Fragment"));

    // Save Base64 attachment (e.g. Audio Recorder)
    let att: PageSaveAttachmentResult = serde_json::from_value(
        shell
            .handle_rpc(
                "page.saveAttachment",
                json!({ "filename": "nagranie.webm", "base64Data": "SGVsbG8=", "pageId": "Architektura.md" }),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(att.size_bytes, 5);
    assert!(att.embed_markdown.contains("nagranie.webm"));

    // Tab pinning & refusing to close pinned tabs
    let second_tabs: TabsState = serde_json::from_value(
        shell
            .handle_rpc(
                "tabs.open",
                json!({
                    "target": { "destination": "page", "pageId": "Architektura.md" },
                    "title": "Architektura"
                }),
            )
            .unwrap(),
    )
    .unwrap();
    let second_tab_id = second_tabs.active_tab_id.clone();
    assert_eq!(second_tabs.tabs.len(), 2);

    let tabs: TabsState = serde_json::from_value(
        shell
            .handle_rpc(
                "tabs.pin",
                json!({ "tabId": "tab-journal", "pinned": true }),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(tabs.tabs[0].pinned, Some(true));

    // Closing a pinned tab returns the tab list unchanged.
    let after_close_pinned: TabsState = serde_json::from_value(
        shell
            .handle_rpc("tabs.close", json!({ "tabId": "tab-journal" }))
            .unwrap(),
    )
    .unwrap();
    assert_eq!(after_close_pinned.tabs.len(), 2);
    assert!(
        after_close_pinned
            .tabs
            .iter()
            .any(|t| t.id == "tab-journal" && t.pinned == Some(true))
    );

    // Unpinning allows closing the tab normally.
    let _unpinned: TabsState = serde_json::from_value(
        shell
            .handle_rpc(
                "tabs.pin",
                json!({ "tabId": "tab-journal", "pinned": false }),
            )
            .unwrap(),
    )
    .unwrap();
    let after_close_unpinned: TabsState = serde_json::from_value(
        shell
            .handle_rpc("tabs.close", json!({ "tabId": "tab-journal" }))
            .unwrap(),
    )
    .unwrap();
    assert_eq!(after_close_unpinned.tabs.len(), 1);
    assert_eq!(after_close_unpinned.tabs[0].id, second_tab_id);

    // Create backup + dry-run verify + restore
    let created_bk: BackupsCreateResult =
        serde_json::from_value(shell.handle_rpc("backups.create", json!({})).unwrap()).unwrap();
    assert!(created_bk.created);
    let bk_name = created_bk.backup.unwrap().name;

    let restored: BackupsRestoreResult = serde_json::from_value(
        shell
            .handle_rpc(
                "backups.restore",
                json!({ "backupName": bk_name, "dryRun": false }),
            )
            .unwrap(),
    )
    .unwrap();
    assert!(restored.ok);
    assert!(restored.restored_files > 0);
}

// ---- page.extract / page.createUnique: no overwrite, folder slot, encrypted notes ---------------

const COMPOSER_VAULT: &str = "/vault";
const LIST: &str = "Lista dnia — ćma.md";
const SHOPPING: &str = "Zakupy.md";
const SHOPPING_TEXT: &str = "- mleko\n- chleb żytni ąę\n";
const PICKED: &str = "jajka, masło żółte";

fn composer_shell(pages: &[(&str, &str)]) -> (AppShell, MemFs) {
    let fs = MemFs::new();
    fs.mkdir_p(COMPOSER_VAULT);
    for (page, content) in pages {
        fs.write_file(
            &format!("{COMPOSER_VAULT}/{page}"),
            content.as_bytes(),
            None,
        );
    }
    let clock = Arc::new(FixedClock {
        utc_ms: 1_780_000_000_000,
        local: date(2026, 6, 15).at(14, 30, 0, 0),
    });
    let shell = AppShell::new(
        Arc::new(fs.clone()),
        clock,
        ShellConfig {
            platform: PlatformKind::Linux,
            language: UiLanguage::Pl,
            vault_path: Some(COMPOSER_VAULT.to_string()),
            time_zone: TimeZone::UTC,
            ..ShellConfig::default()
        },
    );
    (shell, fs)
}

fn shopping_shell() -> (AppShell, MemFs) {
    composer_shell(&[
        (SHOPPING, SHOPPING_TEXT),
        (LIST, "Dziś kupić: jajka, masło żółte\nKoniec listy\n"),
    ])
}

fn vault_bytes(fs: &MemFs, page: &str) -> Option<Vec<u8>> {
    fs.file(&format!("{COMPOSER_VAULT}/{page}"))
}

fn extract(shell: &mut AppShell, params: serde_json::Value) -> PageExtractResult {
    serde_json::from_value(
        shell
            .handle_rpc("page.extract", params.clone())
            .unwrap_or_else(|e| panic!("page.extract {params}: {e:?}")),
    )
    .unwrap()
}

/// The source links to the page `page.extract` created (and to no other).
fn assert_links_to_created(shell: &mut AppShell, extracted: &PageExtractResult) {
    let backlinks: PageBacklinksResult = serde_json::from_value(
        shell
            .handle_rpc("page.backlinks", json!({ "pageId": LIST }))
            .unwrap(),
    )
    .unwrap();
    let targets: Vec<&str> = backlinks
        .outgoing
        .iter()
        .map(|b| b.page_id.as_str())
        .collect();
    assert_eq!(
        targets,
        vec![extracted.created_page.id.as_str()],
        "the source links only to the created page: {:?}",
        extracted.source_page.content
    );
}

#[test]
fn extract_never_overwrites_a_page_differing_only_in_letter_case() {
    let (mut shell, fs) = shopping_shell();
    let extracted = extract(
        &mut shell,
        json!({ "sourcePageId": LIST, "title": "zakupy", "selection": PICKED }),
    );
    assert_eq!(
        vault_bytes(&fs, SHOPPING).as_deref(),
        Some(SHOPPING_TEXT.as_bytes()),
        "Zakupy.md is byte-for-byte unchanged"
    );
    assert_ne!(extracted.created_page.id, SHOPPING);
    assert!(
        !extracted.created_page.id.eq_ignore_ascii_case(SHOPPING),
        "a new page, not the case twin: {}",
        extracted.created_page.id
    );
    assert_eq!(extracted.created_page.content, format!("{PICKED}\n"));
    assert!(!extracted.source_page.content.contains(PICKED));
    assert_links_to_created(&mut shell, &extracted);
}

#[test]
fn extract_onto_an_existing_title_links_to_the_page_it_created() {
    let (mut shell, fs) = shopping_shell();
    let extracted = extract(
        &mut shell,
        json!({ "sourcePageId": LIST, "title": "Zakupy", "selection": PICKED }),
    );
    assert_eq!(
        vault_bytes(&fs, SHOPPING).as_deref(),
        Some(SHOPPING_TEXT.as_bytes()),
        "Zakupy.md is byte-for-byte unchanged"
    );
    assert_eq!(extracted.created_page.id, "Zakupy 2.md");
    assert_eq!(extracted.created_page.content, format!("{PICKED}\n"));
    assert_eq!(
        extracted.source_page.content,
        "Dziś kupić: [[Zakupy 2]]\nKoniec listy\n"
    );
    assert_links_to_created(&mut shell, &extracted);
}

#[test]
fn extract_puts_the_new_page_in_the_folder_asked_for_with_the_selection_as_its_text() {
    let (mut shell, fs) = shopping_shell();
    let extracted = extract(
        &mut shell,
        json!({
            "sourcePageId": LIST,
            "title": "Nabiał źdźbło",
            "selection": PICKED,
            "folderId": "Zapiski/Żółte"
        }),
    );
    assert_eq!(extracted.created_page.id, "Zapiski/Żółte/Nabiał źdźbło.md");
    assert_eq!(
        vault_bytes(&fs, "Zapiski/Żółte/Nabiał źdźbło.md").as_deref(),
        Some(format!("{PICKED}\n").as_bytes())
    );
    assert!(
        vault_bytes(&fs, "Nabiał źdźbło.md").is_none(),
        "nothing at the root"
    );
    assert_links_to_created(&mut shell, &extracted);
}

#[test]
fn create_unique_puts_the_note_in_the_folder_asked_for_without_the_folder_name_as_text() {
    let (mut shell, fs) = composer_shell(&[]);
    let uniq: PageDetail = serde_json::from_value(
        shell
            .handle_rpc(
                "page.createUnique",
                json!({ "titleSuffix": "Pomysł", "folder": "Zapiski/Żółte" }),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(uniq.id, "Zapiski/Żółte/202606151430 Pomysł.md");
    assert!(!uniq.content.contains("Zapiski"), "{:?}", uniq.content);
    let on_disk = vault_bytes(&fs, "Zapiski/Żółte/202606151430 Pomysł.md").expect("the note");
    assert!(
        !String::from_utf8(on_disk).unwrap().contains("Zapiski"),
        "the folder name is not the note's text"
    );
}

#[test]
fn extract_from_an_encrypted_note_is_refused_before_any_read_or_write() {
    const SECRET_PLAIN: &str = "Sekret gęślą.md";
    let (mut shell, fs) = composer_shell(&[(SECRET_PLAIN, "- PIN 1234 zażółć gęślą jaźń\n")]);
    let encrypted: EncryptionNoteTransformResult = serde_json::from_value(
        shell
            .handle_rpc(
                "encryption.encryptNote",
                json!({ "pageId": SECRET_PLAIN, "password": "zażółć" }),
            )
            .unwrap(),
    )
    .unwrap();
    assert!(encrypted.ok, "{encrypted:?}");
    let secret = encrypted.page_id;
    assert!(secret.ends_with(".mdenc"), "{secret}");
    let files_before = fs.files_below(COMPOSER_VAULT);
    let cipher_before = vault_bytes(&fs, &secret).expect("the encrypted note");

    let error = shell
        .handle_rpc(
            "page.extract",
            json!({
                "sourcePageId": secret,
                "title": "Wyciek",
                "selection": "PIN 1234 zażółć"
            }),
        )
        .expect_err("page.extract of an encrypted note is refused");
    assert_eq!(error.code, "invalid_params", "{error:?}");
    assert!(error.message.contains(".mdenc"), "{error:?}");
    assert_eq!(
        vault_bytes(&fs, &secret),
        Some(cipher_before),
        "the ciphertext is unchanged"
    );
    assert_eq!(
        fs.files_below(COMPOSER_VAULT),
        files_before,
        "no file created"
    );

    let _ = shell.handle_rpc("encryption.lockNote", json!({ "pageId": secret }));
    let unlocked: EncryptionUnlockNoteResult = serde_json::from_value(
        shell
            .handle_rpc(
                "encryption.unlockNote",
                json!({ "pageId": secret, "password": "zażółć" }),
            )
            .unwrap(),
    )
    .unwrap();
    assert!(unlocked.ok, "the note still unlocks");
    assert!(
        unlocked
            .page
            .expect("the unlocked page")
            .content
            .contains("PIN 1234 zażółć gęślą jaźń")
    );
}
