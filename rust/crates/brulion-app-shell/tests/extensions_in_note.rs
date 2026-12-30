use std::sync::Arc;

use brulion_app_shell::{
    AppShell, ExtensionSandboxRenderViewParams, ExtensionSandboxRenderViewResult,
    ExtensionsListResult, JournalListParams, JournalListResult, MacrosExpandResult, PageDetail,
    PageRichBlocksResult, PlatformKind, ShellConfig, TemplateCreatePageParams,
    TemplateCreatePageResult, TemplatesInsertParams, TemplatesInsertResult, UiLanguage,
};
use brulion_host::testing::FixedClock;
use brulion_vault::MemFs;
use jiff::civil;
use jiff::tz::TimeZone;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

fn setup_shell(fs: Arc<MemFs>, lang: UiLanguage) -> AppShell {
    fs.mkdir_p("/vault");
    fs.mkdir_p("/vault/journals");
    fs.mkdir_p("/vault/templates");
    let clock = Arc::new(FixedClock::new(
        civil::date(2026, 12, 30).at(10, 0, 0, 0),
        1_798_624_800_000,
    ));
    let mut shell = AppShell::new(
        fs,
        clock,
        ShellConfig {
            platform: PlatformKind::Web,
            language: lang,
            vault_path: Some("/vault".to_string()),
            time_zone: TimeZone::UTC,
            ..ShellConfig::default()
        },
    );
    shell.open_vault("/vault").expect("open vault");
    shell
}

fn rpc<T: DeserializeOwned>(shell: &mut AppShell, method: &str, params: Value) -> T {
    let raw = shell
        .handle_rpc_json(method, &params.to_string())
        .unwrap_or_else(|e| panic!("RPC {method} failed: {e:?}"));
    serde_json::from_str(&raw).expect("decode RPC result")
}

#[test]
fn macro_expand_evaluates_real_wasm_builtin_and_handles_states() {
    let fs = Arc::new(MemFs::new());
    fs.mkdir_p("/vault/journals");
    fs.write_file(
        "/vault/Nawyki.md",
        "- Czytanie książek\n  habit:: codziennie\n".as_bytes(),
        None,
    );
    for day in ["2026-12-30", "2026-12-29", "2026-12-28"] {
        fs.write_file(
            &format!("/vault/journals/{day}.md"),
            "- [x] Czytanie książek #nawyk\n".as_bytes(),
            None,
        );
    }
    let mut shell = setup_shell(fs, UiLanguage::Pl);

    // Real streak calculation from WASM plugin (not a fake stub!)
    let ok: MacrosExpandResult = rpc(
        &mut shell,
        "macros.expand",
        json!({
            "source": "{{ext:nawyki/seria Czytanie książek}}",
            "pagePath": "Dom.md"
        }),
    );
    assert!(ok.ok, "expected ok, got: {ok:?}");
    assert_eq!(ok.state, "ok");
    assert!(
        ok.expanded.starts_with("Seria: 3 dni"),
        "expected real 3-day streak, got: {}",
        ok.expanded
    );

    // Unknown macro name inside a valid extension
    let unknown: MacrosExpandResult = rpc(
        &mut shell,
        "macros.expand",
        json!({ "source": "{{ext:nawyki/nieistniejace}}" }),
    );
    assert!(!unknown.ok);
    assert_eq!(unknown.state, "unknown");

    // Disabled extension returns explicit "off"
    let _: Value = rpc(
        &mut shell,
        "extensions.toggle",
        json!({ "id": "nawyki", "enabled": false }),
    );
    let off: MacrosExpandResult = rpc(
        &mut shell,
        "macros.expand",
        json!({ "source": "{{ext:nawyki/seria Czytanie książek}}" }),
    );
    assert!(!off.ok);
    assert_eq!(off.state, "off");
}

#[test]
fn rich_blocks_distinguishes_extension_view_from_base_and_preserves_polish_params() {
    let fs = Arc::new(MemFs::new());
    fs.write_file(
        "/vault/Trening.md",
        concat!(
            "# Trening\n\n",
            "```view\n",
            "silownia/progress\n",
            "exercise: Wyciskanie sztangą leżąc\n",
            "```\n\n",
            "```view\n",
            "bez_ukosnika\n",
            "```\n\n",
            "```base\n",
            "filters:\n  and:\n    - file.ext == \"md\"\n",
            "```\n",
        )
        .as_bytes(),
        None,
    );
    let mut shell = setup_shell(fs, UiLanguage::Pl);

    let rich: PageRichBlocksResult = rpc(
        &mut shell,
        "page.richBlocks",
        json!({ "pageId": "Trening.md" }),
    );
    assert_eq!(rich.bases.len(), 1, "only ```base``` should populate bases");
    assert_eq!(
        rich.extension_views.len(),
        2,
        "both ```view``` blocks should populate extension_views"
    );
    let first = &rich.extension_views[0];
    assert_eq!(first.extension_id, "silownia");
    assert_eq!(first.view_id, "progress");
    assert_eq!(
        first.params.get("exercise").map(String::as_str),
        Some("Wyciskanie sztangą leżąc")
    );
    assert!(first.error.is_none());
    let second = &rich.extension_views[1];
    assert!(second.error.is_some(), "missing slash must produce error");
}

#[test]
fn extensions_list_exposes_panel_metadata_and_renders_real_builtin_panel_view() {
    let fs = Arc::new(MemFs::new());
    fs.write_file(
        "/vault/Nawyki.md",
        "- Spacer poranny\n  habit:: codziennie\n".as_bytes(),
        None,
    );
    fs.write_file(
        "/vault/journals/2026-12-30.md",
        "- [x] Spacer poranny #nawyk\n".as_bytes(),
        None,
    );
    let mut shell = setup_shell(fs, UiLanguage::Pl);

    let list: ExtensionsListResult = rpc(&mut shell, "extensions.list", json!({}));
    let nawyki = list
        .extensions
        .iter()
        .find(|e| e.id == "nawyki")
        .expect("nawyki present");
    let dzien = nawyki
        .views
        .as_ref()
        .expect("nawyki views")
        .iter()
        .find(|v| v.id == "dzien")
        .expect("dzien view");
    assert_eq!(dzien.panel.as_deref(), Some("journal"));

    // Explicit non-main view on built-in plugin renders real WASM view tree
    let rendered: ExtensionSandboxRenderViewResult = rpc(
        &mut shell,
        "extensions.sandboxRenderView",
        serde_json::to_value(ExtensionSandboxRenderViewParams {
            extension_id: "nawyki".into(),
            view_id: Some("dzien".into()),
            action: None,
            payload: Some(json!({ "date": "2026-12-30" })),
        })
        .expect("serialize params"),
    );
    assert!(rendered.ok, "render failed: {:?}", rendered.error);
    assert_eq!(rendered.runtime, "wasm");
    let root_text = rendered.root.to_string();
    assert!(
        root_text.contains("Spacer poranny"),
        "expected habit check in rendered nawyki/dzien view, got: {root_text}"
    );
}

#[test]
fn template_variables_expand_in_insert_create_page_and_journal_start() {
    let fs = Arc::new(MemFs::new());
    fs.mkdir_p("/vault/templates");
    fs.mkdir_p("/vault/journals");
    fs.write_file(
        "/vault/Góra.md",
        concat!(
            "---\n",
            "tags: [plan-treningowy]\n",
            "---\n",
            "- Przysiad 3×5 100 kg\n",
            "- Wiosłowanie 3×8 80 kg\n",
        )
        .as_bytes(),
        None,
    );
    fs.write_file(
        "/vault/templates/workout.md",
        concat!(
            "# {{title}} ({{date}})\n",
            "{{silownia/plan Góra}}\n",
            "Brak: {{silownia/nieistniejaca}}\n",
            "Makro: {{ext:silownia/rekord Przysiad}}\n",
        )
        .as_bytes(),
        None,
    );
    fs.write_file(
        "/vault/templates/journal.md",
        "## Dziennik {{date}}\n{{silownia/plan Góra}}\n".as_bytes(),
        None,
    );
    fs.write_file(
        "/vault/.brulion/config.json",
        br#"{"version":1,"journalTemplate":"templates/journal.md"}"#,
        None,
    );
    let mut shell = setup_shell(fs, UiLanguage::Pl);

    // 1. templates.insert
    let inserted: TemplatesInsertResult = rpc(
        &mut shell,
        "templates.insert",
        serde_json::to_value(TemplatesInsertParams {
            template_path: "templates/workout.md".into(),
            page_id: None,
            title: Some("Trening nóg".into()),
        })
        .expect("serialize"),
    );
    assert!(
        inserted.expanded.contains("Przysiad"),
        "expected expanded plan in templates.insert: {}",
        inserted.expanded
    );
    assert!(
        inserted.expanded.contains("{{silownia/nieistniejaca}}"),
        "unknown variable must remain untouched"
    );
    assert!(
        inserted
            .expanded
            .contains("{{ext:silownia/rekord Przysiad}}"),
        "live macro must remain untouched in template"
    );

    // 2. templates.createPage
    let created: TemplateCreatePageResult = rpc(
        &mut shell,
        "templates.createPage",
        serde_json::to_value(TemplateCreatePageParams {
            template_path: "templates/workout.md".into(),
            title: "Sesja poranna".into(),
            folder: None,
        })
        .expect("serialize"),
    );
    let created_page: PageDetail = rpc(
        &mut shell,
        "page.read",
        json!({ "pageId": created.page_id }),
    );
    assert!(
        created_page.content.contains("Przysiad"),
        "expected expanded plan in created page: {}",
        created_page.content
    );

    // 3. Starting a journal day from template
    let journals: JournalListResult = rpc(
        &mut shell,
        "journal.list",
        serde_json::to_value(JournalListParams::default()).expect("serialize"),
    );
    assert!(!journals.days.is_empty());
    let today_page: PageDetail = rpc(
        &mut shell,
        "page.read",
        json!({ "pageId": "journals/2026-12-30.md" }),
    );
    assert!(
        today_page.content.contains("Przysiad"),
        "expected expanded plan in journal start text: {}",
        today_page.content
    );
}
