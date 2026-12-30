//! End-to-end integration tests for `page.richBlocks` over `MemFs` + `FixedClock`:
//! - `calc` fenced blocks with shared page scope, currencies, units, and errors
//! - Inline `{= expr}` and `` `= expr` `` calculations
//! - GFM Markdown tables with spreadsheet formulas (`=SUM(...)`, `=B1*C1`, errors)
//! - Live Dataview `TABLE`, `LIST`, `TASK`, and `CALENDAR` queries with clickable `pageId`
//! - Mermaid diagrams (`flowchart`, `sequenceDiagram`, `pie`) rendered to theme-matched SVG
//! - Charts (`bar` from table, `line` from calc) rendered to theme-matched SVG
//! - Block references `((block-id))` & Markdown page transclusions `![[Page]]`

use std::sync::Arc;

use brulion_app_shell::{
    AppShell, PageRichBlocksResult, PlatformKind, RichDataviewKind, RichMediaEmbedProvider,
    RichMediaEmbedSourceKind, RichSocialEmbedProvider, RichSocialEmbedRun,
    RichSocialEmbedSourceKind, RichTransclusionKind, RichXEmbedRun, RichXEmbedSourceKind,
    RichYouTubeEmbedSourceKind, ShellConfig, UiLanguage,
};
use brulion_host::testing::FixedClock;
use brulion_vault::MemFs;
use serde_json::{Value, json};

fn make_clock() -> Arc<FixedClock> {
    let dt = jiff::civil::date(2026, 12, 7).at(14, 0, 0, 0);
    Arc::new(FixedClock::new(dt, 1_796_652_000_000))
}

fn seed_rich_vault(fs: &MemFs) {
    fs.mkdir_p("/vault");
    fs.write_file(
        "/vault/Projekty/Brulion.md",
        concat!(
            "---\n",
            "status: aktywny\n",
            "priority: 1\n",
            "due: 2026-12-10\n",
            "tags: [projekt]\n",
            "---\n",
            "- ## Architektura\n",
            "- Rdzeń działa w czystym Ruście na desktopie, Androidzie i WASM ^rust-core\n",
            "- [ ] Dokończyć Rich Note Blocks 📅 2026-12-08 #projekt\n",
            "- [x] Wydać wersję 0.40.0 ✅ 2026-12-07 #projekt\n",
        )
        .as_bytes(),
        None,
    );
    fs.write_file(
        "/vault/Projekty/Nocny 2.md",
        concat!(
            "---\n",
            "status: gotowy\n",
            "priority: 2\n",
            "due: 2026-12-12\n",
            "tags: [projekt]\n",
            "---\n",
            "- Ciemny interfejs oparty wyłącznie o tokeny CSS.\n",
        )
        .as_bytes(),
        None,
    );
    fs.write_file(
        "/vault/assets/diagram.png",
        b"\x89PNG\r\n\x1a\n123456",
        None,
    );
    fs.write_file(
        "/vault/Panel.md",
        concat!(
            "---\n",
            "vat: 23%\n",
            "---\n",
            "# Panel analityczny\n",
            "\n",
            "```calc\n",
            "netto = 100 PLN\n",
            "netto + vat\n",
            "0,5 km to m\n",
            "```\n",
            "\n",
            "Kolejny blok korzysta ze zmiennej z góry:\n",
            "```calc\n",
            "brutto = netto + 23%\n",
            "5 km to mi\n",
            "```\n",
            "\n",
            "Podsumowanie w tekście: {= netto * 2} oraz `= 10 + 5` (a w kodzie `{= 999}`).\n",
            "\n",
            "| Pozycja | Kwota | Podwójna |\n",
            "| --- | ---: | ---: |\n",
            "| Hosting | 100 | =B1*2 |\n",
            "| Domena | 250 | =B2*2 |\n",
            "| Razem | =SUM(B1:B2) | =SUM(C1:C2) |\n",
            "\n",
            "```chart\n",
            "type: bar\n",
            "table: above\n",
            "title: Koszty projektu\n",
            "```\n",
            "\n",
            "```dataview\n",
            "TABLE status, priority AS Priorytet\n",
            "FROM #projekt\n",
            "SORT priority ASC\n",
            "```\n",
            "\n",
            "```dataview\n",
            "LIST\n",
            "FROM #projekt\n",
            "SORT file.name ASC\n",
            "```\n",
            "\n",
            "```dataview\n",
            "TASK\n",
            "FROM #projekt\n",
            "WHERE !completed\n",
            "```\n",
            "\n",
            "```mermaid\n",
            "flowchart TD\n",
            "  A[Notatka] --> B[Rust Shell]\n",
            "  B --> C[SVG]\n",
            "```\n",
            "\n",
            "Cytat z bloku: ((rust-core))\n",
            "Transkluzja strony: ![[Nocny 2]]\n",
            "Brakująca transkluzja: ![[Nieistniejaca]]\n",
            "Obrazek (nie jest transkluzją strony): ![[diagram.png]]\n",
        )
        .as_bytes(),
        None,
    );
}

#[test]
fn page_rich_blocks_evaluates_calc_tables_dataview_mermaid_charts_and_transclusions() {
    let fs = MemFs::new();
    seed_rich_vault(&fs);

    let mut shell = AppShell::new(
        Arc::new(fs),
        make_clock(),
        ShellConfig {
            platform: PlatformKind::Web,
            language: UiLanguage::Pl,
            vault_path: Some("/vault".to_owned()),
            ..ShellConfig::default()
        },
    );

    let raw: Value = shell
        .handle_rpc("page.richBlocks", json!({ "pageId": "Panel.md" }))
        .unwrap();

    // Verify exact camelCase wire keys expected by web/src/rpc/protocol.ts.
    assert_eq!(raw["pageId"], "Panel.md");
    assert!(raw.get("calcBlocks").is_some());
    assert!(raw.get("inlineCalcs").is_some());
    assert!(raw.get("tables").is_some());
    assert!(raw.get("dataviews").is_some());
    assert!(raw.get("diagrams").is_some());
    assert!(raw.get("charts").is_some());
    assert!(raw.get("transclusions").is_some());

    let rich: PageRichBlocksResult = serde_json::from_value(raw).unwrap();
    assert_eq!(rich.page_id, "Panel.md");

    // 1. Calc blocks share page scope (frontmatter `vat: 23%` + block 1 -> block 2)
    assert_eq!(rich.calc_blocks.len(), 2);
    assert_eq!(rich.calc_blocks[0].lines.len(), 3);
    assert_eq!(
        rich.calc_blocks[0].lines[0].result.as_deref(),
        Some("100 PLN")
    );
    assert_eq!(
        rich.calc_blocks[0].lines[1].result.as_deref(),
        Some("123 PLN")
    );
    assert_eq!(
        rich.calc_blocks[0].lines[2].result.as_deref(),
        Some("500 m")
    );

    assert_eq!(rich.calc_blocks[1].lines.len(), 2);
    assert_eq!(
        rich.calc_blocks[1].lines[0].result.as_deref(),
        Some("123 PLN")
    );
    assert_eq!(
        rich.calc_blocks[1].lines[1].result.as_deref(),
        Some("3,11 mi")
    );

    // 2. Inline `{= expr}` and `` `= expr` `` calculations (backtick `{= 999}` ignored)
    assert_eq!(rich.inline_calcs.len(), 2);
    assert_eq!(rich.inline_calcs[0].token, "{= netto * 2}");
    assert_eq!(rich.inline_calcs[0].result.as_deref(), Some("200 PLN"));
    assert_eq!(rich.inline_calcs[1].token, "`= 10 + 5`");
    assert_eq!(rich.inline_calcs[1].result.as_deref(), Some("15"));

    // 3. GFM formula table
    assert_eq!(rich.tables.len(), 1);
    let table = &rich.tables[0];
    assert!(table.has_formulas);
    assert_eq!(table.headers, vec!["Pozycja", "Kwota", "Podwójna"]);
    assert_eq!(table.evaluated_cells[0][2].value, "200");
    assert!(table.evaluated_cells[0][2].is_formula);
    assert_eq!(table.evaluated_cells[1][2].value, "500");
    assert_eq!(table.evaluated_cells[2][1].value, "350");
    assert_eq!(table.evaluated_cells[2][2].value, "700");

    // 4. Charts rendered to self-contained SVG
    assert_eq!(rich.charts.len(), 1);
    let chart = &rich.charts[0];
    assert_eq!(chart.title.as_deref(), Some("Koszty projektu"));
    assert!(chart.error.is_none());
    let chart_svg = chart.svg.as_deref().expect("chart SVG");
    assert!(chart_svg.contains("<svg"));
    assert!(chart_svg.contains("</svg>"));

    // 5. Live Dataview TABLE, LIST, and TASK queries
    assert_eq!(rich.dataviews.len(), 3);

    let dv_table = &rich.dataviews[0];
    assert_eq!(dv_table.kind, RichDataviewKind::Table);
    assert_eq!(dv_table.columns, vec!["File", "status", "Priorytet"]);
    assert_eq!(dv_table.rows.len(), 2);
    assert_eq!(dv_table.rows[0][0].text, "Brulion");
    assert_eq!(
        dv_table.rows[0][0].page_id.as_deref(),
        Some("Projekty/Brulion.md")
    );
    assert_eq!(dv_table.rows[0][1].text, "aktywny");
    assert_eq!(dv_table.rows[1][0].text, "Nocny 2");
    assert_eq!(
        dv_table.rows[1][0].page_id.as_deref(),
        Some("Projekty/Nocny 2.md")
    );

    let dv_list = &rich.dataviews[1];
    assert_eq!(dv_list.kind, RichDataviewKind::List);
    assert_eq!(dv_list.items.len(), 2);
    assert_eq!(dv_list.items[0].text, "Brulion");
    assert_eq!(
        dv_list.items[0].page_id.as_deref(),
        Some("Projekty/Brulion.md")
    );

    let dv_task = &rich.dataviews[2];
    assert_eq!(dv_task.kind, RichDataviewKind::Task);
    assert_eq!(dv_task.items.len(), 1);
    assert!(dv_task.items[0].text.contains("Rich Note Blocks"));
    assert_eq!(dv_task.items[0].done, Some(false));
    assert_eq!(
        dv_task.items[0].page_id.as_deref(),
        Some("Projekty/Brulion.md")
    );

    // 6. Mermaid SVG diagram
    assert_eq!(rich.diagrams.len(), 1);
    let diagram = &rich.diagrams[0];
    assert!(diagram.error.is_none());
    let diagram_svg = diagram.svg.as_deref().expect("diagram SVG");
    assert!(diagram_svg.contains("<svg"));
    assert!(diagram_svg.contains("Rust Shell"));

    // 7. Block references `((rust-core))` and Markdown page transclusions `![[Nocny 2]]`
    // (image embed `![[diagram.png]]` must be excluded)
    assert_eq!(rich.transclusions.len(), 3);

    let block_ref = &rich.transclusions[0];
    assert_eq!(block_ref.kind, RichTransclusionKind::Block);
    assert!(block_ref.found);
    assert_eq!(
        block_ref.target_page_id.as_deref(),
        Some("Projekty/Brulion.md")
    );
    assert!(block_ref.snippet.contains("czystym Ruście"));

    let page_embed = &rich.transclusions[1];
    assert_eq!(page_embed.kind, RichTransclusionKind::Page);
    assert!(page_embed.found);
    assert_eq!(
        page_embed.target_page_id.as_deref(),
        Some("Projekty/Nocny 2.md")
    );
    assert_eq!(page_embed.target_title, "Nocny 2");
    assert!(page_embed.snippet.contains("tokeny CSS"));

    let missing_embed = &rich.transclusions[2];
    assert_eq!(missing_embed.kind, RichTransclusionKind::Page);
    assert!(!missing_embed.found);
    assert!(missing_embed.target_page_id.is_none());
    assert_eq!(missing_embed.target_title, "Nieistniejaca");
}

#[test]
fn page_rich_blocks_reports_errors_cleanly_and_adapts_svg_palette_to_theme() {
    let fs = MemFs::new();
    fs.mkdir_p("/vault");
    fs.write_file(
        "/vault/Bledy.md",
        concat!(
            "```dataview\n",
            "INVALID QUERY\n",
            "```\n",
            "\n",
            "```mermaid\n",
            "flowchart LR\n",
            "  X[Start] --> Y[End]\n",
            "```\n",
            "\n",
            "```mermaid\n",
            "notADiagram\n",
            "```\n",
            "\n",
            "```chart\n",
            "type: bar\n",
            "table: above\n",
            "```\n",
        )
        .as_bytes(),
        None,
    );

    let mut shell = AppShell::new(
        Arc::new(fs),
        make_clock(),
        ShellConfig {
            platform: PlatformKind::Linux,
            language: UiLanguage::En,
            vault_path: Some("/vault".to_owned()),
            ..ShellConfig::default()
        },
    );

    let dark_rich: PageRichBlocksResult = serde_json::from_value(
        shell
            .handle_rpc("page.richBlocks", json!({ "pageId": "Bledy.md" }))
            .unwrap(),
    )
    .unwrap();

    assert_eq!(dark_rich.dataviews.len(), 1);
    assert_eq!(dark_rich.dataviews[0].kind, RichDataviewKind::Error);
    assert!(dark_rich.dataviews[0].error.is_some());

    assert_eq!(dark_rich.diagrams.len(), 2);
    let dark_svg = dark_rich.diagrams[0].svg.as_deref().unwrap().to_owned();
    assert!(dark_rich.diagrams[1].svg.is_none());
    assert!(dark_rich.diagrams[1].error.is_some());

    assert_eq!(dark_rich.charts.len(), 1);
    assert!(dark_rich.charts[0].svg.is_none());
    assert!(dark_rich.charts[0].error.is_some());

    // Switch to light mode (Papier 2) and confirm diagram SVG palette updates.
    let _ = shell
        .handle_rpc("theme.setAppearance", json!({ "dark": false }))
        .unwrap();
    let light_rich: PageRichBlocksResult = serde_json::from_value(
        shell
            .handle_rpc("page.richBlocks", json!({ "pageId": "Bledy.md" }))
            .unwrap(),
    )
    .unwrap();
    let light_svg = light_rich.diagrams[0].svg.as_deref().unwrap();
    assert_ne!(dark_svg, light_svg);
}

#[test]
fn page_rich_blocks_evaluates_native_query_blocks_alongside_dataview() {
    let fs = MemFs::new();
    fs.mkdir_p("/vault");
    fs.write_file(
        "/vault/Zadania/Zażółć.md",
        concat!(
            "---\n",
            "status: aktywny\n",
            "tags: [projekt, start]\n",
            "---\n",
            "- [ ] Zażółć gęślą jaźń — ąćęłńóśźż 📅 2026-12-09 #start\n",
            "- [x] Zamknięte zadanie źrebię ✅ 2026-12-06 #start\n",
            "- Zwykły blok z tagiem #start i polskimi znakami ąćęłńóśźż\n",
        )
        .as_bytes(),
        None,
    );
    fs.write_file(
        "/vault/Projekty/Alfa.md",
        concat!(
            "---\n",
            "status: gotowy\n",
            "tags: [projekt]\n",
            "---\n",
            "- [ ] Przejrzeć dokumentację #projekt\n",
        )
        .as_bytes(),
        None,
    );
    fs.write_file(
        "/vault/QueryPanel.md",
        concat!(
            "# Panel zapytań\n",
            "\n",
            "```query\n",
            "type:tasks status:open\n",
            "```\n",
            "\n",
            "```query\n",
            "typ:zadania status:otwarte\n",
            "```\n",
            "\n",
            "```query\n",
            "type:tasks status:done\n",
            "```\n",
            "\n",
            "```query\n",
            "tag:start\n",
            "```\n",
            "\n",
            "```query\n",
            "type:pages tag:projekt sort:page\n",
            "```\n",
            "\n",
            "```query\n",
            "type:pages tag:projekt view:table columns:title,status\n",
            "```\n",
            "\n",
            "```query\n",
            "type:tasks tag:brak_takiego_tagu\n",
            "```\n",
            "\n",
            "```query\n",
            "nieznanyklucz:foo\n",
            "```\n",
            "\n",
            "```dataview\n",
            "LIST\n",
            "FROM #projekt\n",
            "SORT file.name ASC\n",
            "```\n",
        )
        .as_bytes(),
        None,
    );

    let mut shell = AppShell::new(
        Arc::new(fs),
        make_clock(),
        ShellConfig {
            platform: PlatformKind::Web,
            language: UiLanguage::Pl,
            vault_path: Some("/vault".to_owned()),
            ..ShellConfig::default()
        },
    );

    let rich: PageRichBlocksResult = serde_json::from_value(
        shell
            .handle_rpc("page.richBlocks", json!({ "pageId": "QueryPanel.md" }))
            .unwrap(),
    )
    .unwrap();

    // All 8 ```query blocks + 1 ```dataview block must be evaluated (never omitted).
    assert_eq!(rich.dataviews.len(), 9);
    for (idx, dv) in rich.dataviews.iter().enumerate() {
        assert_eq!(dv.index, idx);
    }

    // 0: `type:tasks status:open` with Polish diacritics preserved
    let q_open = &rich.dataviews[0];
    assert_eq!(q_open.kind, RichDataviewKind::Task);
    assert!(q_open.error.is_none());
    assert_eq!(q_open.total, 2);
    assert_eq!(q_open.items.len(), 2);
    let pl_task = q_open
        .items
        .iter()
        .find(|item| item.text.contains("ąćęłńóśźż"))
        .expect("Polish open task must be returned");
    assert_eq!(pl_task.done, Some(false));
    assert_eq!(pl_task.date.as_deref(), Some("2026-12-09"));
    assert_eq!(pl_task.page_id.as_deref(), Some("Zadania/Zażółć.md"));
    assert_eq!(pl_task.group_label.as_deref(), Some("Zażółć"));

    // 1: Polish keywords `typ:zadania status:otwarte` return the same open tasks
    let q_pl_open = &rich.dataviews[1];
    assert_eq!(q_pl_open.kind, RichDataviewKind::Task);
    assert!(q_pl_open.error.is_none());
    assert_eq!(q_pl_open.total, 2);
    assert_eq!(q_pl_open.items.len(), 2);

    // 2: `type:tasks status:done` returns completed tasks with done = Some(true)
    let q_done = &rich.dataviews[2];
    assert_eq!(q_done.kind, RichDataviewKind::Task);
    assert!(q_done.error.is_none());
    assert_eq!(q_done.total, 1);
    assert_eq!(q_done.items.len(), 1);
    assert!(q_done.items[0].text.contains("Zamknięte zadanie źrebię"));
    assert_eq!(q_done.items[0].done, Some(true));
    assert_eq!(
        q_done.items[0].page_id.as_deref(),
        Some("Zadania/Zażółć.md")
    );

    // 3: `tag:start` (inferred type:blocks) returns matching blocks
    let q_tag = &rich.dataviews[3];
    assert_eq!(q_tag.kind, RichDataviewKind::List);
    assert!(q_tag.error.is_none());
    assert!(q_tag.total >= 1);
    assert!(!q_tag.items.is_empty());
    assert!(
        q_tag
            .items
            .iter()
            .any(|item| item.text.contains("ąćęłńóśźż"))
    );

    // 4: `type:pages tag:projekt sort:page` returns page list with clickable page_id
    let q_pages = &rich.dataviews[4];
    assert_eq!(q_pages.kind, RichDataviewKind::List);
    assert!(q_pages.error.is_none());
    assert_eq!(q_pages.total, 2);
    assert_eq!(q_pages.items.len(), 2);
    assert!(
        q_pages
            .items
            .iter()
            .any(|item| item.text == "Alfa" && item.page_id.as_deref() == Some("Projekty/Alfa.md"))
    );
    assert!(
        q_pages
            .items
            .iter()
            .any(|item| item.text == "Zażółć"
                && item.page_id.as_deref() == Some("Zadania/Zażółć.md"))
    );

    // 5: `type:pages tag:projekt view:table columns:title,status` renders as Table
    let q_table = &rich.dataviews[5];
    assert_eq!(q_table.kind, RichDataviewKind::Table);
    assert!(q_table.error.is_none());
    assert_eq!(q_table.total, 2);
    assert_eq!(q_table.columns.len(), 2);
    assert_eq!(q_table.rows.len(), 2);

    // 6: Empty query results return total = 0 and empty items (never omitted)
    let q_empty = &rich.dataviews[6];
    assert_eq!(q_empty.kind, RichDataviewKind::Task);
    assert!(q_empty.error.is_none());
    assert_eq!(q_empty.total, 0);
    assert!(q_empty.items.is_empty());

    // 7: Invalid query returns Error kind with helpful message
    let q_err = &rich.dataviews[7];
    assert_eq!(q_err.kind, RichDataviewKind::Error);
    assert!(q_err.error.is_some());
    assert_eq!(q_err.total, 0);

    // 8: Coexisting ```dataview block still evaluates cleanly
    let dv = &rich.dataviews[8];
    assert_eq!(dv.kind, RichDataviewKind::List);
    assert!(dv.error.is_none());
    assert_eq!(dv.items.len(), 2);
}

#[test]
fn transclusions_preserve_structured_markdown_and_scope_headings() {
    let fs = MemFs::new();
    fs.mkdir_p("/vault");
    fs.write_file(
        "/vault/Specyfikacja.md",
        concat!(
            "---\n",
            "status: aktywny\n",
            "tags: [spec]\n",
            "---\n",
            "# Specyfikacja główna\n",
            "\n",
            "Wstęp przed sekcją docelową.\n",
            "\n",
            "## Architektura\n",
            "\n",
            "id:: 672a1b2c-0000-0000-0000-000000000001\n",
            "\n",
            "- **Rdzeń** w czystym Ruście z [[VaultIndex]] #rust ^arch-core\n",
            "  - Podpunkt z *kursywą* i `cargo test`\n",
            "- [ ] Dokończyć **transkluzje** #projekt\n",
            "- [x] Gotowy parser #done\n",
            "\n",
            "### Szczegóły implementacji\n",
            "\n",
            "Podsekcja należąca do `## Architektura`.\n",
            "\n",
            "## Kolejna sekcja\n",
            "\n",
            "Ta treść NIE może przeciekać do wycinka nagłówka Architektura.\n",
        )
        .as_bytes(),
        None,
    );
    fs.write_file(
        "/vault/Dluga.md",
        concat!(
            "# Długa strona\n",
            "- Linia 01\n",
            "- Linia 02\n",
            "- Linia 03\n",
            "- Linia 04\n",
            "- Linia 05\n",
            "- Linia 06\n",
            "- Linia 07\n",
            "- Linia 08\n",
            "- Linia 09\n",
            "- Linia 10\n",
            "- Linia 11\n",
            "- Linia 12\n",
            "- Linia 13\n",
            "- Linia 14\n",
            "- Linia 15\n",
            "- Linia 16\n",
            "- Linia 17\n",
            "- Linia 18\n",
        )
        .as_bytes(),
        None,
    );
    fs.write_file(
        "/vault/Przeglad.md",
        concat!(
            "Pełna strona: ![[Specyfikacja]]\n",
            "Wycinek nagłówka: ![[Specyfikacja#Architektura]]\n",
            "Blok z formatowaniem: ((arch-core))\n",
            "Długa strona: ![[Dluga]]\n",
        )
        .as_bytes(),
        None,
    );

    let mut shell = AppShell::new(
        Arc::new(fs),
        make_clock(),
        ShellConfig {
            platform: PlatformKind::Linux,
            language: UiLanguage::Pl,
            vault_path: Some("/vault".to_owned()),
            ..ShellConfig::default()
        },
    );

    let rich: PageRichBlocksResult = serde_json::from_value(
        shell
            .handle_rpc("page.richBlocks", json!({ "pageId": "Przeglad.md" }))
            .unwrap(),
    )
    .unwrap();

    assert_eq!(rich.transclusions.len(), 4);

    // 1. Full page transclusion skips frontmatter & id:: lines and preserves structured Markdown lines.
    let full = &rich.transclusions[0];
    assert_eq!(full.kind, RichTransclusionKind::Page);
    assert!(full.found);
    assert!(
        full.snippet.contains('\n'),
        "snippet must preserve newlines: {}",
        full.snippet
    );
    assert!(
        !full.snippet.contains(" · "),
        "snippet must not flatten with middle dots"
    );
    assert!(!full.snippet.contains("status: aktywny"));
    assert!(!full.snippet.contains("id::"));
    assert!(!full.snippet.contains("^arch-core"));
    assert!(full.snippet.contains("# Specyfikacja główna"));
    assert!(full.snippet.contains("## Architektura"));
    assert!(
        full.snippet
            .contains("- **Rdzeń** w czystym Ruście z [[VaultIndex]] #rust")
    );
    assert!(
        full.snippet
            .contains("  - Podpunkt z *kursywą* i `cargo test`")
    );
    assert!(
        full.snippet
            .contains("- [ ] Dokończyć **transkluzje** #projekt")
    );
    assert!(full.snippet.contains("- [x] Gotowy parser #done"));

    // 2. Heading-scoped transclusion starts at `## Architektura`, includes `###` subheading,
    //    and stops before the next `## Kolejna sekcja`.
    let scoped = &rich.transclusions[1];
    assert_eq!(scoped.kind, RichTransclusionKind::Page);
    assert!(scoped.found);
    assert!(
        scoped.snippet.starts_with("## Architektura\n"),
        "got: {}",
        scoped.snippet
    );
    assert!(
        scoped
            .snippet
            .contains("- **Rdzeń** w czystym Ruście z [[VaultIndex]] #rust")
    );
    assert!(
        scoped
            .snippet
            .contains("  - Podpunkt z *kursywą* i `cargo test`")
    );
    assert!(scoped.snippet.contains("### Szczegóły implementacji"));
    assert!(!scoped.snippet.contains("Wstęp przed sekcją"));
    assert!(!scoped.snippet.contains("Kolejna sekcja"));
    assert!(!scoped.snippet.contains("NIE może przeciekać"));

    // 3. Block reference preserves inline Markdown (**bold**, [[link]], #tag) while stripping ^id.
    let blk = &rich.transclusions[2];
    assert_eq!(blk.kind, RichTransclusionKind::Block);
    assert!(blk.found);
    assert!(blk.snippet.contains("**Rdzeń**"));
    assert!(blk.snippet.contains("[[VaultIndex]]"));
    assert!(blk.snippet.contains("#rust"));
    assert!(!blk.snippet.contains("^arch-core"));

    // 4. Long page caps at 16 non-empty lines and appends ellipsis.
    let long = &rich.transclusions[3];
    assert_eq!(long.kind, RichTransclusionKind::Page);
    assert!(long.found);
    assert_eq!(long.snippet.lines().count(), 16);
    assert!(long.snippet.ends_with('…'));
    assert!(!long.snippet.contains("Linia 17"));
}

#[test]
fn x_embeds_parsed_for_html_and_obsidian_syntax() {
    let fs = MemFs::new();
    fs.mkdir_p("/vault");
    fs.write_file(
        "/vault/XEmbeds.md",
        concat!(
            "# Wpisy z X\n\n",
            "<blockquote class=\"twitter-tweet\" data-theme=\"dark\"><p lang=\"en\" dir=\"ltr\">",
            "RCO (Riemannian Constrained Optimization) has been accepted to ICLR 2027.\n\n",
            "Want to see how we do state-of-the-art expert pruning and mixed-precision quantization for our GSQ-RCO models? https://t.co/SzGuBPL485",
            "</p>&mdash; Michael Helcig (@mhelcig) ",
            "<a href=\"https://x.com/mhelcig/status/2134274180698808668?ref_src=twsrc%5Etfw\">December 19, 2026</a>",
            "</blockquote>\n",
            "<script async src=\"https://platform.x.com/widgets.js\" charset=\"utf-8\"></script>\n\n",
            "![Praca RCO](https://x.com/mhelcig/status/2134274180698808668)\n\n",
            "- ![[https://twitter.com/janusz/status/1234567890123456789|Wątek z Twittera]]\n",
        )
        .as_bytes(),
        None,
    );

    let mut shell = AppShell::new(
        Arc::new(fs),
        make_clock(),
        ShellConfig {
            platform: PlatformKind::Linux,
            language: UiLanguage::Pl,
            vault_path: Some("/vault".to_owned()),
            ..ShellConfig::default()
        },
    );

    let rich: PageRichBlocksResult = serde_json::from_value(
        shell
            .handle_rpc("page.richBlocks", json!({ "pageId": "XEmbeds.md" }))
            .unwrap(),
    )
    .unwrap();

    // X embeds must NOT appear as broken page transclusions.
    assert!(
        rich.transclusions.is_empty(),
        "unexpected transclusions: {:?}",
        rich.transclusions
    );

    assert_eq!(rich.x_embeds.len(), 3);

    // 1. Official HTML blockquote + widgets.js folded into a single block.
    let html_embed = &rich.x_embeds[0];
    assert_eq!(html_embed.index, 0);
    assert_eq!(html_embed.source_kind, RichXEmbedSourceKind::Html);
    assert_eq!(html_embed.status_id, "2134274180698808668");
    assert_eq!(html_embed.author_handle.as_deref(), Some("mhelcig"));
    assert_eq!(html_embed.author_name.as_deref(), Some("Michael Helcig"));
    assert_eq!(html_embed.date_label.as_deref(), Some("December 19, 2026"));
    assert_eq!(html_embed.lang.as_deref(), Some("en"));
    assert_eq!(html_embed.dir.as_deref(), Some("ltr"));
    assert_eq!(html_embed.theme_hint.as_deref(), Some("dark"));
    assert_eq!(
        html_embed.url,
        "https://x.com/mhelcig/status/2134274180698808668"
    );
    assert_eq!(html_embed.paragraphs.len(), 2);
    assert!(html_embed.paragraphs[1].iter().any(|run| matches!(
        run,
        RichXEmbedRun::Link { href, .. } if href == "https://t.co/SzGuBPL485"
    )));

    // 2. Obsidian Markdown image embed.
    let md_embed = &rich.x_embeds[1];
    assert_eq!(md_embed.index, 1);
    assert_eq!(md_embed.source_kind, RichXEmbedSourceKind::MarkdownImage);
    assert_eq!(md_embed.status_id, "2134274180698808668");
    assert_eq!(md_embed.author_handle.as_deref(), Some("mhelcig"));
    assert_eq!(md_embed.caption.as_deref(), Some("Praca RCO"));

    // 3. Obsidian wiki-embed inside a list item.
    let wiki_embed = &rich.x_embeds[2];
    assert_eq!(wiki_embed.index, 2);
    assert_eq!(wiki_embed.source_kind, RichXEmbedSourceKind::MarkdownImage);
    assert_eq!(wiki_embed.status_id, "1234567890123456789");
    assert_eq!(wiki_embed.author_handle.as_deref(), Some("janusz"));
    assert_eq!(wiki_embed.caption.as_deref(), Some("Wątek z Twittera"));
    assert_eq!(
        wiki_embed.url,
        "https://x.com/janusz/status/1234567890123456789"
    );
}

#[test]
fn youtube_embeds_parsed_for_all_syntaxes_and_excluded_from_transclusions() {
    let fs = MemFs::new();
    fs.mkdir_p("/vault");
    fs.write_file(
        "/vault/YouTubeEmbeds.md",
        concat!(
            "# Filmy YouTube\n\n",
            "![Wykład z Rust](https://youtu.be/dQw4w9WgXcQ?t=1m23s)\n\n",
            "- ![[https://www.youtube.com/shorts/9bZkp7q19f0|Krótki filmik]]\n\n",
            "{{video https://www.youtube.com/watch?v=AbCdEf_12-9&list=PL999}}\n\n",
            "<iframe width=\"560\" height=\"315\" src=\"https://www.youtube.com/embed/ZyXwVu_98-1?start=42\" title=\"Demo wideo\" allowfullscreen></iframe>\n",
        )
        .as_bytes(),
        None,
    );

    let mut shell = AppShell::new(
        Arc::new(fs),
        make_clock(),
        ShellConfig {
            platform: PlatformKind::Linux,
            language: UiLanguage::Pl,
            vault_path: Some("/vault".to_owned()),
            ..ShellConfig::default()
        },
    );

    let rich: PageRichBlocksResult = serde_json::from_value(
        shell
            .handle_rpc("page.richBlocks", json!({ "pageId": "YouTubeEmbeds.md" }))
            .unwrap(),
    )
    .unwrap();

    assert!(
        rich.transclusions.is_empty(),
        "YouTube wiki embeds must not become broken transclusions: {:?}",
        rich.transclusions
    );
    assert!(rich.x_embeds.is_empty());
    assert_eq!(rich.youtube_embeds.len(), 4);

    let md = &rich.youtube_embeds[0];
    assert_eq!(md.index, 0);
    assert_eq!(md.source_kind, RichYouTubeEmbedSourceKind::MarkdownImage);
    assert_eq!(md.video_id, "dQw4w9WgXcQ");
    assert_eq!(md.start_seconds, Some(83));
    assert_eq!(md.caption.as_deref(), Some("Wykład z Rust"));
    assert_eq!(md.url, "https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=83s");
    assert_eq!(
        md.embed_url,
        "https://www.youtube-nocookie.com/embed/dQw4w9WgXcQ?rel=0&start=83"
    );

    let wiki = &rich.youtube_embeds[1];
    assert_eq!(wiki.index, 1);
    assert_eq!(wiki.source_kind, RichYouTubeEmbedSourceKind::MarkdownImage);
    assert_eq!(wiki.video_id, "9bZkp7q19f0");
    assert_eq!(wiki.is_shorts, Some(true));
    assert_eq!(wiki.caption.as_deref(), Some("Krótki filmik"));

    let mac = &rich.youtube_embeds[2];
    assert_eq!(mac.index, 2);
    assert_eq!(mac.source_kind, RichYouTubeEmbedSourceKind::Macro);
    assert_eq!(mac.video_id, "AbCdEf_12-9");
    assert_eq!(mac.playlist_id.as_deref(), Some("PL999"));

    let html = &rich.youtube_embeds[3];
    assert_eq!(html.index, 3);
    assert_eq!(html.source_kind, RichYouTubeEmbedSourceKind::Html);
    assert_eq!(html.video_id, "ZyXwVu_98-1");
    assert_eq!(html.start_seconds, Some(42));
    assert_eq!(html.caption.as_deref(), Some("Demo wideo"));
}

#[test]
fn media_embeds_parsed_for_all_providers_and_excluded_from_transclusions() {
    let fs = MemFs::new();
    fs.mkdir_p("/vault");
    fs.write_file(
        "/vault/MediaEmbeds.md",
        concat!(
            "# Media zewnętrzne — ąćęłńóśźż\n\n",
            "![Wykład z Vimeo](https://vimeo.com/76979871#t=1m30s)\n\n",
            "- ![[https://open.spotify.com/track/4uLU6hMCjMI75M1A2tKUQC|Ulubiony utwór — ąćęłńóśźż]]\n\n",
            "{{video https://www.loom.com/share/0123456789abcdef0123456789abcdef?t=45}}\n\n",
            "<iframe src=\"https://w.soundcloud.com/player/?url=https%3A%2F%2Fsoundcloud.com%2Fjanusz-bit%2Fodcinek-1\" title=\"Podcast Brulion\"></iframe>\n\n",
            "<iframe src=\"https://w.soundcloud.com/player/?url=https%3A%2F%2Fapi.soundcloud.com%2Ftracks%2F123456789&auto_play=true\" title=\"API Track\"></iframe>\n",
        )
        .as_bytes(),
        None,
    );

    let mut shell = AppShell::new(
        Arc::new(fs),
        make_clock(),
        ShellConfig {
            platform: PlatformKind::Linux,
            language: UiLanguage::Pl,
            vault_path: Some("/vault".to_owned()),
            ..ShellConfig::default()
        },
    );

    let raw = shell
        .handle_rpc("page.richBlocks", json!({ "pageId": "MediaEmbeds.md" }))
        .unwrap();
    let rich: PageRichBlocksResult = serde_json::from_value(raw.clone()).unwrap();

    assert!(
        rich.transclusions.is_empty(),
        "Media wiki embeds must not become broken transclusions: {:?}",
        rich.transclusions
    );
    assert!(rich.x_embeds.is_empty());
    assert!(rich.youtube_embeds.is_empty());
    assert_eq!(rich.media_embeds.len(), 5);

    // Ensure JSON serializes provider names lowercase (`soundcloud`, not `soundCloud`).
    assert_eq!(raw["mediaEmbeds"][3]["provider"], json!("soundcloud"));

    let vimeo = &rich.media_embeds[0];
    assert_eq!(vimeo.index, 0);
    assert_eq!(vimeo.provider, RichMediaEmbedProvider::Vimeo);
    assert_eq!(vimeo.source_kind, RichMediaEmbedSourceKind::MarkdownImage);
    assert_eq!(vimeo.item_id, "76979871");
    assert_eq!(vimeo.start_seconds, Some(90));
    assert_eq!(vimeo.caption.as_deref(), Some("Wykład z Vimeo"));
    assert_eq!(
        vimeo.embed_url,
        "https://player.vimeo.com/video/76979871?dnt=1#t=90s"
    );

    let spotify = &rich.media_embeds[1];
    assert_eq!(spotify.index, 1);
    assert_eq!(spotify.provider, RichMediaEmbedProvider::Spotify);
    assert_eq!(spotify.source_kind, RichMediaEmbedSourceKind::MarkdownImage);
    assert_eq!(spotify.resource_kind, "track");
    assert_eq!(
        spotify.caption.as_deref(),
        Some("Ulubiony utwór — ąćęłńóśźż")
    );
    assert_eq!(
        spotify.embed_url,
        "https://open.spotify.com/embed/track/4uLU6hMCjMI75M1A2tKUQC"
    );

    let loom = &rich.media_embeds[2];
    assert_eq!(loom.index, 2);
    assert_eq!(loom.provider, RichMediaEmbedProvider::Loom);
    assert_eq!(loom.source_kind, RichMediaEmbedSourceKind::Macro);
    assert_eq!(loom.start_seconds, Some(45));
    assert_eq!(
        loom.embed_url,
        "https://www.loom.com/embed/0123456789abcdef0123456789abcdef?t=45"
    );

    let sc = &rich.media_embeds[3];
    assert_eq!(sc.index, 3);
    assert_eq!(sc.provider, RichMediaEmbedProvider::SoundCloud);
    assert_eq!(sc.source_kind, RichMediaEmbedSourceKind::Html);
    assert_eq!(sc.item_id, "janusz-bit/odcinek-1");
    assert_eq!(sc.caption.as_deref(), Some("Podcast Brulion"));
    assert!(sc.embed_url.contains("auto_play=false"));

    let sc_api = &rich.media_embeds[4];
    assert_eq!(sc_api.index, 4);
    assert_eq!(sc_api.provider, RichMediaEmbedProvider::SoundCloud);
    assert_eq!(sc_api.item_id, "tracks/123456789");
    assert!(sc_api.embed_url.contains("auto_play=false"));
    assert!(!sc_api.embed_url.contains("auto_play=true"));
}

#[test]
fn social_embeds_parsed_for_all_providers_and_excluded_from_transclusions() {
    let fs = MemFs::new();
    fs.mkdir_p("/vault");
    fs.write_file(
        "/vault/SocialEmbeds.md",
        concat!(
            "# Społeczności i narzędzia — ąćęłńóśźż\n\n",
            "<blockquote class=\"bluesky-embed\" data-bluesky-uri=\"at://did:plc:z72i7hdynmk6r22z27h6tvur/app.bsky.feed.post/3l6oveex3ii2l\"><p lang=\"pl\">Cześć z Bluesky — ąćęłńóśźż <a href=\"https://brulion.app\">Brulion</a></p>&mdash; Bluesky (@bsky.app) <a href=\"https://bsky.app/profile/did:plc:z72i7hdynmk6r22z27h6tvur/post/3l6oveex3ii2l\">October 17, 2024</a></blockquote>\n",
            "<script async src=\"https://embed.bsky.app/static/embed.js\"></script>\n\n",
            "<blockquote class=\"reddit-embed-bq\"><a href=\"https://www.reddit.com/r/rust/comments/1abc2de/rust_2024_edition/\">Rust 2024</a><br>by <a href=\"https://www.reddit.com/user/janusz\">u/janusz</a> in <a href=\"https://www.reddit.com/r/rust/\">rust</a></blockquote>\n",
            "<script async src=\"https://embed.reddit.com/widgets.js\"></script>\n\n",
            "![[https://codepen.io/janusz/pen/AbCdEf12|Animacja CSS — ąćęłńóśźż]]\n\n",
            "<iframe src=\"https://www.figma.com/embed?embed_host=share&url=https%3A%2F%2Fwww.figma.com%2Fdesign%2FLKQ4FJ4bTnCSjedbRpk931%2FBrulion%3Fnode-id%3D1-2\" title=\"Makieta UI\"></iframe>\n",
        )
        .as_bytes(),
        None,
    );

    let mut shell = AppShell::new(
        Arc::new(fs),
        make_clock(),
        ShellConfig {
            platform: PlatformKind::Linux,
            language: UiLanguage::Pl,
            vault_path: Some("/vault".to_owned()),
            ..ShellConfig::default()
        },
    );

    let raw = shell
        .handle_rpc("page.richBlocks", json!({ "pageId": "SocialEmbeds.md" }))
        .unwrap();
    let rich: PageRichBlocksResult = serde_json::from_value(raw.clone()).unwrap();

    assert!(
        rich.transclusions.is_empty(),
        "Social wiki embeds must not become broken transclusions: {:?}",
        rich.transclusions
    );
    assert!(rich.x_embeds.is_empty());
    assert!(rich.youtube_embeds.is_empty());
    assert!(rich.media_embeds.is_empty());
    assert_eq!(rich.social_embeds.len(), 4);

    // Ensure JSON serializes provider names lowercase (`codepen`, not `codePen`).
    assert_eq!(raw["socialEmbeds"][2]["provider"], json!("codepen"));

    let bsky = &rich.social_embeds[0];
    assert_eq!(bsky.index, 0);
    assert_eq!(bsky.provider, RichSocialEmbedProvider::Bluesky);
    assert_eq!(bsky.source_kind, RichSocialEmbedSourceKind::Html);
    assert_eq!(bsky.author_name.as_deref(), Some("Bluesky"));
    assert_eq!(bsky.author_handle.as_deref(), Some("bsky.app"));
    assert_eq!(bsky.lang.as_deref(), Some("pl"));
    assert!(matches!(
        bsky.paragraphs.first().and_then(|p| p.first()),
        Some(RichSocialEmbedRun::Text { text }) if text.contains("ąćęłńóśźż")
    ));

    let reddit = &rich.social_embeds[1];
    assert_eq!(reddit.index, 1);
    assert_eq!(reddit.provider, RichSocialEmbedProvider::Reddit);
    assert_eq!(reddit.source_kind, RichSocialEmbedSourceKind::Html);
    assert_eq!(reddit.community.as_deref(), Some("r/rust"));
    assert_eq!(reddit.author_handle.as_deref(), Some("janusz"));
    assert_eq!(reddit.title.as_deref(), Some("Rust 2024"));

    let codepen = &rich.social_embeds[2];
    assert_eq!(codepen.index, 2);
    assert_eq!(codepen.provider, RichSocialEmbedProvider::CodePen);
    assert_eq!(
        codepen.source_kind,
        RichSocialEmbedSourceKind::MarkdownImage
    );
    assert_eq!(codepen.caption.as_deref(), Some("Animacja CSS — ąćęłńóśźż"));
    assert_eq!(
        codepen.embed_url,
        "https://codepen.io/janusz/embed/AbCdEf12?default-tab=result"
    );

    let figma = &rich.social_embeds[3];
    assert_eq!(figma.index, 3);
    assert_eq!(figma.provider, RichSocialEmbedProvider::Figma);
    assert_eq!(figma.source_kind, RichSocialEmbedSourceKind::Html);
    assert_eq!(figma.resource_kind, "design");
    assert_eq!(figma.caption.as_deref(), Some("Makieta UI"));
    assert_eq!(
        figma.embed_url,
        "https://embed.figma.com/design/LKQ4FJ4bTnCSjedbRpk931?embed-host=share&node-id=1-2"
    );
}
