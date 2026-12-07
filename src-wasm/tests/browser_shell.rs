//! Native integration tests for `brulion-wasm`'s platform-neutral [`BrowserShell`],
//! [`BrowserClock`], demo notebook seeding, end-to-end JSON-RPC dispatch, `ShellEvent`
//! serialization, and vault snapshot round-trip persistence.

use std::sync::Arc;

use brulion_app_shell::{
    AccentName, BackupsCreateResult, BackupsListResult, BootstrapResult, EditorStateResult,
    ExtensionsListResult, GraphDataResult, IoFormatsResult, JournalListResult, NoteMode,
    OutlineStyle, PageDetail, PlatformKind, SearchQueryResult, ShellEvent, TagsListResult,
    TaskMutationResult, TasksListResult, TreeListResult, UiLanguage, VaultChangeReason,
    VaultStatus,
};
use brulion_host::Clock;
use brulion_wasm::{
    BrowserClock, BrowserShell, DEFAULT_VAULT_PATH, SNAPSHOT_VERSION, SnapshotEntry, VaultSnapshot,
    parse_language,
};
use serde_json::{Value, json};

fn rpc<T: serde::de::DeserializeOwned>(shell: &mut BrowserShell, method: &str, params: Value) -> T {
    let raw = shell
        .rpc_json(method, &params.to_string())
        .unwrap_or_else(|err| panic!("RPC '{method}' failed: {err}"));
    serde_json::from_str(&raw)
        .unwrap_or_else(|err| panic!("Failed to deserialize '{method}' response ({raw}): {err}"))
}

#[test]
fn demo_pl_bootstrap_returns_web_platform_and_nocny2_css_variables() {
    let mut shell = BrowserShell::new_demo("pl");
    let raw = shell.rpc_json("app.bootstrap", "{}").unwrap();
    let val: Value = serde_json::from_str(&raw).unwrap();

    // Exact camelCase JSON fields expected by web/src/rpc/protocol.ts.
    assert_eq!(val["platform"], "web");
    assert_eq!(val["language"], "pl");
    assert_eq!(val["dark"], true);
    assert_eq!(val["newLook"], true);
    assert_eq!(val["vaultPath"], DEFAULT_VAULT_PATH);
    assert!(val["themeCssVars"].is_object());

    let boot: BootstrapResult = serde_json::from_value(val).unwrap();
    assert_eq!(boot.platform, PlatformKind::Web);
    assert_eq!(boot.language, UiLanguage::Pl);
    assert_eq!(boot.accent, AccentName::Coral);
    assert_eq!(boot.outline_style, OutlineStyle::Dots);
    assert_eq!(
        boot.theme_css_vars.get("--brulion-bg").map(String::as_str),
        Some("#000000")
    );
    assert_eq!(
        boot.theme_css_vars
            .get("--brulion-bg-rail")
            .map(String::as_str),
        Some("#08080a")
    );
    assert_eq!(
        boot.theme_css_vars
            .get("--brulion-bg-pane")
            .map(String::as_str),
        Some("#0e0e11")
    );
    assert_eq!(
        boot.theme_css_vars
            .get("--brulion-accent")
            .map(String::as_str),
        Some("#ff7a66")
    );
    assert_eq!(
        boot.theme_css_vars
            .get("--brulion-focus-ring")
            .map(String::as_str),
        Some("#9fc3e6")
    );
    assert_eq!(
        boot.theme_css_vars
            .get("--brulion-danger")
            .map(String::as_str),
        Some("#ff5d7a")
    );

    // English BCP-47 tag seeds the English starter notebook.
    let mut en_shell = BrowserShell::new_demo("en-US");
    let en_boot: BootstrapResult = rpc(&mut en_shell, "app.bootstrap", json!({}));
    assert_eq!(en_boot.platform, PlatformKind::Web);
    assert_eq!(en_boot.language, UiLanguage::En);
    let en_welcome: PageDetail = rpc(
        &mut en_shell,
        "page.read",
        json!({ "pageId": "Welcome to Brulion.md" }),
    );
    assert_eq!(en_welcome.title, "Welcome to Brulion");
}

#[test]
fn demo_pl_exercises_full_rpc_surface_end_to_end() {
    let mut shell = BrowserShell::new_demo("pl");

    // 1. tree.list
    let tree: TreeListResult = rpc(&mut shell, "tree.list", json!({}));
    assert_eq!(tree.total_pages, 5);
    assert!(tree.open_tasks >= 4);

    // 2. journal.list
    let journal: JournalListResult = rpc(&mut shell, "journal.list", json!({ "limit": 5 }));
    assert_eq!(journal.days.len(), 2);
    assert!(journal.days[0].is_today);
    assert!(journal.today_summary.overdue_count >= 1);

    // 3. page.read
    let welcome: PageDetail = rpc(
        &mut shell,
        "page.read",
        json!({ "pageId": "Witaj w Brulionie.md" }),
    );
    assert_eq!(welcome.title, "Witaj w Brulionie");
    assert!(
        welcome
            .properties
            .iter()
            .any(|p| p.key == "status" && p.value == "aktywny")
    );
    assert!(!welcome.blocks.is_empty());

    // 4. page.create + page.write + editor.command (appendBlock, splitBlock, indentBlock, undo)
    let created: PageDetail = rpc(
        &mut shell,
        "page.create",
        json!({ "title": "Notatka przeglądarkowa", "mode": "outline" }),
    );
    assert_eq!(created.id, "Notatka przeglądarkowa.md");
    assert_eq!(created.mode, NoteMode::Outline);

    let _written: PageDetail = rpc(
        &mut shell,
        "page.write",
        json!({ "pageId": created.id, "content": "- Pierwszy punkt\n" }),
    );

    let appended: EditorStateResult = rpc(
        &mut shell,
        "editor.command",
        json!({
            "pageId": created.id,
            "command": {
                "type": "appendBlock",
                "text": "Drugi blok z podziałem #notatka",
                "indent": 0
            }
        }),
    );
    assert_eq!(appended.blocks.len(), 2);
    let second_id = appended.blocks[1].id.clone();

    let split_offset = "Drugi blok ".len();
    let split: EditorStateResult = rpc(
        &mut shell,
        "editor.command",
        json!({
            "pageId": created.id,
            "command": {
                "type": "splitBlock",
                "blockId": second_id,
                "offset": split_offset
            }
        }),
    );
    assert_eq!(split.blocks.len(), 3);
    assert_eq!(split.blocks[1].text, "Drugi blok ");
    assert_eq!(split.blocks[2].text, "z podziałem #notatka");
    let third_id = split.blocks[2].id.clone();

    let indented: EditorStateResult = rpc(
        &mut shell,
        "editor.command",
        json!({
            "pageId": created.id,
            "command": {
                "type": "indentBlock",
                "blockId": third_id
            }
        }),
    );
    assert_eq!(indented.blocks[2].indent, 1);

    let undone: EditorStateResult = rpc(
        &mut shell,
        "editor.command",
        json!({
            "pageId": created.id,
            "command": { "type": "undo" }
        }),
    );
    assert_eq!(undone.blocks[2].indent, 0);

    // 5. tasks.list + tasks.toggle
    let tasks: TasksListResult = rpc(&mut shell, "tasks.list", json!({ "filter": "all" }));
    let initial_open = tasks.counts.open;
    let initial_done = tasks.counts.done;
    assert!(initial_open >= 4);
    assert!(initial_done >= 2);
    let open_task_id = tasks
        .sections
        .iter()
        .flat_map(|section| section.items.iter())
        .find(|item| !item.done)
        .expect("demo vault should contain an open task")
        .id
        .clone();

    let toggled: TaskMutationResult = rpc(
        &mut shell,
        "tasks.toggle",
        json!({ "taskId": open_task_id, "done": true }),
    );
    assert!(toggled.task.done);
    assert_eq!(toggled.counts.open, initial_open - 1);
    assert_eq!(toggled.counts.done, initial_done + 1);

    // 6. search.query (diacritic-insensitive Polish search)
    let search: SearchQueryResult = rpc(
        &mut shell,
        "search.query",
        json!({ "query": "przegladarce" }),
    );
    assert!(
        search
            .results
            .iter()
            .any(|r| r.page_id == "Witaj w Brulionie.md")
    );

    // 7. tags.list
    let tags: TagsListResult = rpc(&mut shell, "tags.list", json!({}));
    let nested_tag = tags
        .tags
        .iter()
        .find(|t| t.name == "brulion/wasm")
        .expect("expected nested #brulion/wasm tag");
    assert_eq!(nested_tag.parent.as_deref(), Some("brulion"));

    // 8. graph.data
    let graph: GraphDataResult = rpc(
        &mut shell,
        "graph.data",
        json!({ "centerPageId": "Witaj w Brulionie.md" }),
    );
    assert!(graph.nodes.len() >= 5);
    assert!(!graph.edges.is_empty());

    // 9. extensions.list
    let extensions: ExtensionsListResult = rpc(&mut shell, "extensions.list", json!({}));
    assert!(extensions.extensions.len() >= 4);
    assert!(
        extensions
            .extensions
            .iter()
            .any(|ext| ext.id == "silownia" && ext.built_in && ext.trusted)
    );

    // 10. backups.create + backups.list
    let created_backup: BackupsCreateResult = rpc(&mut shell, "backups.create", json!({}));
    assert!(created_backup.created);
    assert!(
        created_backup
            .backup
            .as_ref()
            .is_some_and(|b| b.complete && b.size_bytes > 0)
    );
    let backups: BackupsListResult = rpc(&mut shell, "backups.list", json!({}));
    assert_eq!(backups.backups.len(), 1);
    assert!(backups.backups[0].complete);

    // 11. io.formats
    let formats: IoFormatsResult = rpc(&mut shell, "io.formats", json!({}));
    assert_eq!(formats.import_formats.len(), 19);
    assert_eq!(formats.export_formats.len(), 11);
}

#[test]
fn drain_events_json_emits_valid_protocol_shell_events() {
    let mut shell = BrowserShell::new_demo("pl");
    // Initial startup queue is clean.
    assert!(shell.drain_events_json().is_empty());

    // Trigger theme.changed.
    let _ = shell
        .rpc_json(
            "theme.setAppearance",
            &json!({ "dark": false, "accent": "blue", "outlineStyle": "lines" }).to_string(),
        )
        .unwrap();
    let theme_events = shell.drain_events_json();
    assert_eq!(theme_events.len(), 1);

    let ev_val: Value = serde_json::from_str(&theme_events[0]).unwrap();
    assert_eq!(ev_val["type"], "theme.changed");
    assert_eq!(ev_val["dark"], false);
    assert_eq!(ev_val["accent"], "blue");
    assert_eq!(ev_val["outlineStyle"], "lines");
    assert_eq!(ev_val["cssVars"]["--brulion-bg"], "#fbfcfd");

    let parsed: ShellEvent = serde_json::from_str(&theme_events[0]).unwrap();
    assert!(matches!(
        parsed,
        ShellEvent::ThemeChanged { dark: false, .. }
    ));

    // Trigger vault.changed via page.create.
    let _ = shell
        .rpc_json("page.create", &json!({ "title": "Zdarzenia" }).to_string())
        .unwrap();
    let vault_events = shell.drain_events_json();
    assert!(!vault_events.is_empty());
    let parsed_events: Vec<ShellEvent> = vault_events
        .iter()
        .map(|raw| serde_json::from_str::<ShellEvent>(raw).unwrap())
        .collect();
    assert!(parsed_events.iter().any(|ev| matches!(
        ev,
        ShellEvent::VaultChanged {
            vault_path,
            reason: VaultChangeReason::Pages
        } if vault_path == DEFAULT_VAULT_PATH
    )));

    // Queue is empty after draining.
    assert!(shell.drain_events_json().is_empty());
}

#[test]
fn snapshot_export_and_import_preserve_notes_edits_and_binary_files_across_reloads() {
    let dt = jiff::civil::date(2026, 12, 7).at(11, 30, 0, 0);
    let clock = Arc::new(BrowserClock::fixed(
        dt,
        1_796_643_000_000,
        jiff::tz::TimeZone::UTC,
    ));
    let mut shell = BrowserShell::new_demo_with_clock("pl", clock.clone());

    // Create and edit a new note through RPC.
    let created: PageDetail = rpc(
        &mut shell,
        "page.create",
        json!({ "title": "Zapisana w migawce", "mode": "outline" }),
    );
    let _edited: EditorStateResult = rpc(
        &mut shell,
        "editor.command",
        json!({
            "pageId": created.id,
            "command": {
                "type": "appendBlock",
                "text": "Treść przetrwa przeładowanie karty [[Witaj w Brulionie]] #migawka"
            }
        }),
    );

    // Also add a non-UTF-8 binary attachment inside the vault to exercise base64 encoding.
    let binary_blob: &[u8] = &[0x00, 0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0xff];
    assert!(
        shell
            .fs()
            .write_file("/brulion-web/assets/preview.png", binary_blob, None)
    );

    let snapshot_json = shell.export_snapshot_json().unwrap();
    let snapshot: VaultSnapshot = serde_json::from_str(&snapshot_json).unwrap();
    assert_eq!(snapshot.version, SNAPSHOT_VERSION);
    assert_eq!(snapshot.vault_path, DEFAULT_VAULT_PATH);
    assert!(matches!(
        snapshot.files.get("Zapisana w migawce.md"),
        Some(SnapshotEntry::Utf8(_))
    ));
    assert!(matches!(
        snapshot.files.get("assets/preview.png"),
        Some(SnapshotEntry::Base64(_))
    ));

    // Simulate a browser page reload: start a brand-new empty BrowserShell and import snapshot.
    let mut reloaded = BrowserShell::new_empty("pl", clock);
    let before_status: VaultStatus = rpc(&mut reloaded, "vault.status", json!({}));
    assert!(before_status.open);
    assert_eq!(before_status.page_count, 0);

    reloaded.import_snapshot_json(&snapshot_json).unwrap();

    // Importing emits vault.changed (opened).
    let import_events: Vec<ShellEvent> = reloaded
        .drain_events_json()
        .into_iter()
        .map(|raw| serde_json::from_str(&raw).unwrap())
        .collect();
    assert!(import_events.iter().any(|ev| matches!(
        ev,
        ShellEvent::VaultChanged {
            vault_path,
            reason: VaultChangeReason::Opened
        } if vault_path == DEFAULT_VAULT_PATH
    )));

    let after_status: VaultStatus = rpc(&mut reloaded, "vault.status", json!({}));
    assert_eq!(after_status.page_count, 6);

    let restored_page: PageDetail = rpc(
        &mut reloaded,
        "page.read",
        json!({ "pageId": "Zapisana w migawce.md" }),
    );
    assert!(
        restored_page
            .blocks
            .iter()
            .any(|b| b.text.contains("Treść przetrwa przeładowanie karty"))
    );

    let search: SearchQueryResult =
        rpc(&mut reloaded, "search.query", json!({ "query": "migawka" }));
    assert!(
        search
            .results
            .iter()
            .any(|r| r.page_id == "Zapisana w migawce.md")
    );

    assert_eq!(
        reloaded
            .fs()
            .file("/brulion-web/assets/preview.png")
            .as_deref(),
        Some(binary_blob)
    );

    // Malformed / unsafe snapshots fail cleanly without destroying existing vault contents.
    assert!(reloaded.import_snapshot_json("not json").is_err());
    assert!(
        reloaded
            .import_snapshot_json(
                &json!({ "version": 99, "vaultPath": "/brulion-web", "files": {} }).to_string()
            )
            .is_err()
    );
    assert!(
        reloaded
            .import_snapshot_json(
                &json!({
                    "version": 1,
                    "vaultPath": "/brulion-web",
                    "files": {
                        "../escape.md": { "encoding": "utf8", "data": "nope" }
                    }
                })
                .to_string()
            )
            .is_err()
    );
    assert!(
        reloaded
            .import_snapshot_json(
                &json!({
                    "version": 1,
                    "vaultPath": "/brulion-web",
                    "files": {
                        "bad.bin": { "encoding": "base64", "data": "%%%invalid%%%" }
                    }
                })
                .to_string()
            )
            .is_err()
    );

    // Existing restored vault remains intact after rejected imports.
    let still_there: PageDetail = rpc(
        &mut reloaded,
        "page.read",
        json!({ "pageId": "Zapisana w migawce.md" }),
    );
    assert_eq!(still_there.title, "Zapisana w migawce");
}

#[test]
fn browser_clock_and_language_parsing_behave_deterministically() {
    let fixed = BrowserClock::fixed_utc_ms(1_796_652_000_000);
    assert_eq!(fixed.now_utc_ms(), 1_796_652_000_000);
    assert_eq!(fixed.now_local().date(), jiff::civil::date(2026, 12, 7));
    assert_eq!(fixed.monotonic_ms(), 0);
    fixed.advance_monotonic_ms(250);
    assert_eq!(fixed.monotonic_ms(), 250);

    let live = BrowserClock::new();
    assert!(live.now_utc_ms() > 0);
    let t0 = live.monotonic_ms();
    let t1 = live.monotonic_ms();
    assert!(t1 >= t0);

    assert_eq!(parse_language(None), UiLanguage::Pl);
    assert_eq!(parse_language(Some("pl-PL")), UiLanguage::Pl);
    assert_eq!(parse_language(Some("en-US")), UiLanguage::En);
    assert_eq!(parse_language(Some("de-DE")), UiLanguage::De);
}
