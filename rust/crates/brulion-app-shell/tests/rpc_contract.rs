//! End-to-end JSON-RPC & ShellEvent contract tests covering the RPC catalog (104 methods across
//! core + M2 + M3/M4 + Phase 12 + Wave 7A + Wave 8 + Wave 9), exact camelCase JSON serialization, theme CSS custom properties,
//! and structured error handling over `MemFs` + `FixedClock`.

use std::sync::Arc;

use brulion_app_shell::{
    AccentName, AgentMode, AgentsListResult, AgentsSendResult, AppSettingsSnapshot, AppShell,
    BackupsCreateResult, BackupsListResult, BootstrapResult, CalendarRangeResult,
    CodeProjectSummary, CommandRunResult, CommandsListResult, DestinationKind, EditorStateResult,
    ExtensionsListResult, ExtensionsRunCommandResult, ExtensionsToggleResult, GraphDataResult,
    IoExportPlanResult, IoFormatsResult, JournalListResult, OutlineStyle, PageBacklinksResult,
    PageDeleteResult, PageDetail, PageOutlineResult, PagePropertiesResult, PageRichBlocksResult,
    PageToggleFavoriteResult, PlatformKind, ProjectsListResult, RPC_METHODS, RpcError, RpcMethod,
    RpcMethodVisitor, SearchQueryResult, ShellConfig, ShellEvent, SyncStatus, TabsState,
    TagsListResult, TaskMutationResult, TasksListResult, ThemeResponse, UiLanguage,
    VaultChangeReason, VaultCloseResult, VaultStatus, visit_rpc_methods,
};
use brulion_host::testing::FixedClock;
use brulion_vault::MemFs;
use serde_json::{Value, json};

fn make_clock() -> Arc<FixedClock> {
    // Monday, 2026-12-07 14:00:00 local time
    let dt = jiff::civil::date(2026, 12, 7).at(14, 0, 0, 0);
    // 2026-12-07T14:00:00Z in ms
    let utc_ms = 1_796_652_000_000_i64;
    Arc::new(FixedClock::new(dt, utc_ms))
}

fn seed_vault(fs: &MemFs, root: &str) {
    fs.mkdir_p(root);
    fs.write_file(
        &format!("{root}/journals/2026-12-07.md"),
        concat!(
            "- Poranny przegląd tokenów z [[Nocny 2 — założenia]] #design\n",
            "  - Sprawdzić warstwy powierzchni bez linii 1 px\n",
            "- [ ] Sprawdzić połączenie RPC w Tauri v2 📅 2026-12-07 ⏰! 2026-12-07 17:30 ⏫ #rust/tauri\n",
            "- [ ] Domknąć kontrast etykiet 📅 2026-12-06 #design\n",
        )
        .as_bytes(),
        None,
    );
    fs.write_file(
        &format!("{root}/journals/2026-12-06.md"),
        b"- Wczorajszy wpis o [[Architektura Tauri]] #rust\n",
        None,
    );
    fs.write_file(
        &format!("{root}/Nocny 2 — założenia.md"),
        concat!(
            "---\n",
            "status: aktywny\n",
            "---\n",
            "- ## Warstwy powierzchni\n",
            "- Ciemny motyw Nocny 2 oraz jasny Papier 2 #design #rust\n",
            "- Link do [[Architektura Tauri]]\n",
        )
        .as_bytes(),
        None,
    );
    fs.write_file(
        &format!("{root}/Architektura Tauri.md"),
        concat!(
            "- ## Kontrakt RPC\n",
            "- Wspólna warstwa dla Tauri v2 i WASM #rust/tauri\n",
            "- Wspomnienie bez linku: Nocny 2 — założenia opisuje kolory.\n",
            "- [ ] Napisać testy integracyjne 📅 2026-12-08 #rust\n",
            "- [x] Zmapować zmienne CSS ✅ 2026-12-07 #design\n",
        )
        .as_bytes(),
        None,
    );
    fs.write_file(
        &format!("{root}/templates/Szablon dnia.md"),
        "---\ntasks: ignore\n---\n- ## Priorytety na dziś\n- [ ] Jedno najważniejsze zadanie\n"
            .as_bytes(),
        None,
    );
}

fn new_seeded_shell() -> (AppShell, MemFs, Arc<FixedClock>) {
    let fs = MemFs::new();
    seed_vault(&fs, "/vault");
    let clock = make_clock();
    let config = ShellConfig {
        platform: PlatformKind::Web,
        language: UiLanguage::Pl,
        vault_path: Some("/vault".to_string()),
        backups_folder: Some("/backups".to_string()),
        projects: vec![CodeProjectSummary {
            id: "proj-brulion".to_string(),
            name: "brulion".to_string(),
            path: "/repo/brulion".to_string(),
            branch: "main".to_string(),
            dirty_count: 2,
            worktree_count: 1,
            open_threads: 3,
        }],
        ..ShellConfig::default()
    };
    let shell = AppShell::new(Arc::new(fs.clone()), clock.clone(), config);
    (shell, fs, clock)
}

#[test]
fn rpc_method_catalog_has_all_243_methods() {
    assert_eq!(RPC_METHODS.len(), 243);
    let unique: std::collections::BTreeSet<&str> = RPC_METHODS.iter().copied().collect();
    assert_eq!(unique.len(), RPC_METHODS.len(), "a method is listed twice");
    assert!(RPC_METHODS.contains(&"spell.checkBatch"));
    assert!(RPC_METHODS.contains(&"folder.create"));
    assert!(RPC_METHODS.contains(&"folder.rename"));
    assert!(RPC_METHODS.contains(&"folder.move"));
    assert!(RPC_METHODS.contains(&"folder.delete"));
    assert!(RPC_METHODS.contains(&"page.move"));
    assert!(RPC_METHODS.contains(&"page.followLink"));
    assert!(RPC_METHODS.contains(&"bases.saveCells"));
    assert!(RPC_METHODS.contains(&"reminders.snooze"));
    assert!(RPC_METHODS.contains(&"reminders.dismissMissed"));
    assert!(RPC_METHODS.contains(&"gym.exercises"));
    assert!(RPC_METHODS.contains(&"runtime.inspect"));
    assert!(RPC_METHODS.contains(&"plugin.docs.list"));
    assert!(RPC_METHODS.contains(&"plugin.docs.read"));
    assert!(RPC_METHODS.contains(&"plugins.profile.get"));
    assert!(RPC_METHODS.contains(&"plugins.profile.setDeviceOverride"));
    assert!(RPC_METHODS.contains(&"plugins.toolsets.set"));
    assert!(RPC_METHODS.contains(&"agents.presets.list"));
    assert!(RPC_METHODS.contains(&"agents.presets.save"));
    assert!(RPC_METHODS.contains(&"agents.presets.delete"));
}

/// Calls every method of the typed table (`brulion_app_shell::visit_rpc_methods`) on a seeded
/// notebook with empty params, and checks the table against what the dispatcher really does:
///
/// * the dispatcher answers the name (no `unknown_method`), and in debug builds its arm uses the
///   marker type of that same name (`parse_params`/`reply` assert it);
/// * the params type accepts `{}` exactly when the dispatcher does, and what it reads it writes
///   back as JSON it reads again;
/// * a result is the JSON of the table's result type: it reads into that type and writes back
///   unchanged.
///
/// The frontend's types are generated from this table (`brulion-rpc-tsgen`), so a table entry
/// that lied about a method would make the frontend's types lie too.
#[test]
fn every_rpc_method_of_the_typed_table_matches_the_dispatcher() {
    #[derive(Default)]
    struct Contract {
        answered: usize,
        failures: Vec<String>,
    }

    impl RpcMethodVisitor for Contract {
        fn visit<M: RpcMethod>(&mut self) {
            let name = M::NAME;
            let params_read = match serde_json::from_value::<M::Params>(json!({})) {
                Ok(params) => {
                    let written = serde_json::to_value(&params).expect("params serialize");
                    if serde_json::from_value::<M::Params>(written.clone()).is_err() {
                        self.failures
                            .push(format!("{name}: params write {written} they cannot read"));
                    }
                    true
                }
                Err(_) => false,
            };
            let (mut shell, _fs, _clock) = new_seeded_shell();
            match shell.handle_rpc(name, json!({})) {
                Ok(value) => {
                    self.answered += 1;
                    if !params_read {
                        self.failures.push(format!(
                            "{name}: the dispatcher accepted {{}} but the table's params type does not"
                        ));
                    }
                    match serde_json::from_value::<M::Result>(value.clone()) {
                        Ok(result) => {
                            let written = serde_json::to_value(&result).expect("result serializes");
                            if written != value {
                                self.failures.push(format!(
                                    "{name}: the result does not round-trip through the table's result type"
                                ));
                            }
                        }
                        Err(e) => self.failures.push(format!(
                            "{name}: the result is not the table's result type: {e}"
                        )),
                    }
                }
                Err(e) => {
                    if e.code == "unknown_method" {
                        self.failures
                            .push(format!("{name}: not answered by the dispatcher"));
                    }
                    let unreadable =
                        e.code == "invalid_params" && e.message.starts_with("Invalid RPC params");
                    if unreadable && params_read {
                        self.failures.push(format!(
                            "{name}: the table's params type reads {{}} but the dispatcher refused it: {}",
                            e.message
                        ));
                    }
                    if !unreadable && !params_read {
                        self.failures.push(format!(
                            "{name}: the dispatcher got past params the table's type cannot read ({})",
                            e.message
                        ));
                    }
                }
            }
        }
    }

    let mut contract = Contract::default();
    visit_rpc_methods(&mut contract);
    assert!(
        contract.failures.is_empty(),
        "the typed RPC table disagrees with the dispatcher:\n{}",
        contract.failures.join("\n")
    );
    // Most methods take `{}` (a fresh shell answers them); the rest refuse it as params.
    assert!(
        contract.answered > 50,
        "only {} methods answered {{}}",
        contract.answered
    );
}

#[test]
fn bootstrap_and_theme_emit_exact_nocny2_and_papier2_css_variables() {
    let (mut shell, _fs, _clock) = new_seeded_shell();

    let boot_val = shell.handle_rpc("app.bootstrap", json!({})).unwrap();
    // Verify exact camelCase JSON keys expected by web/src/rpc/protocol.ts.
    assert!(boot_val.get("themeCssVars").is_some());
    assert!(boot_val.get("newLook").is_some());
    assert!(boot_val.get("outlineStyle").is_some());
    assert!(boot_val.get("reduceMotion").is_some());
    assert!(boot_val.get("vaultPath").is_some());
    assert!(boot_val.get("vaultName").is_some());
    assert!(boot_val.get("recentVaults").is_some());

    let boot: BootstrapResult = serde_json::from_value(boot_val).unwrap();
    assert_eq!(boot.platform, PlatformKind::Web);
    assert_eq!(boot.language, UiLanguage::Pl);
    assert!(boot.dark);
    assert!(boot.new_look);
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

    // Query theme.getCssVariables without mutating settings.
    let preview_val = shell
        .handle_rpc(
            "theme.getCssVariables",
            json!({ "dark": false, "newLook": true, "accent": "coral" }),
        )
        .unwrap();
    let preview: ThemeResponse = serde_json::from_value(preview_val).unwrap();
    assert!(!preview.dark);
    assert_eq!(
        preview.css_vars.get("--brulion-bg").map(String::as_str),
        Some("#fbfcfd")
    );
    assert_eq!(
        preview.css_vars.get("--brulion-accent").map(String::as_str),
        Some("#b8461c")
    );
    assert!(shell.drain_events().is_empty());

    // Mutate theme via theme.setAppearance and verify theme.changed event JSON shape.
    let changed_val = shell
        .handle_rpc(
            "theme.setAppearance",
            json!({ "dark": false, "outlineStyle": "lines", "accent": "blue", "reduceMotion": true }),
        )
        .unwrap();
    let changed: ThemeResponse = serde_json::from_value(changed_val).unwrap();
    assert!(!changed.dark);
    assert_eq!(changed.outline_style, OutlineStyle::Lines);
    assert_eq!(changed.accent, AccentName::Blue);
    assert!(changed.reduce_motion);
    assert_eq!(
        changed.css_vars.get("--brulion-bg").map(String::as_str),
        Some("#fbfcfd")
    );

    let events = shell.drain_events();
    assert_eq!(events.len(), 1);
    let ev_json = serde_json::to_value(&events[0]).unwrap();
    assert_eq!(ev_json["type"], "theme.changed");
    assert_eq!(ev_json["dark"], false);
    assert_eq!(ev_json["newLook"], true);
    assert_eq!(ev_json["accent"], "blue");
    assert_eq!(ev_json["outlineStyle"], "lines");
    assert_eq!(ev_json["reduceMotion"], true);
    assert_eq!(ev_json["cssVars"]["--brulion-bg"], "#fbfcfd");
}

#[test]
fn exercises_all_38_core_and_11_m2_rpc_methods_end_to_end() {
    let (mut shell, _fs, _clock) = new_seeded_shell();

    // 1. app.bootstrap
    let _: BootstrapResult =
        serde_json::from_value(shell.handle_rpc("app.bootstrap", json!({})).unwrap()).unwrap();

    // 2-3. theme.*
    let _: ThemeResponse = serde_json::from_value(
        shell
            .handle_rpc("theme.getCssVariables", json!({ "dark": true }))
            .unwrap(),
    )
    .unwrap();
    let _: ThemeResponse = serde_json::from_value(
        shell
            .handle_rpc("theme.setAppearance", json!({ "accent": "teal" }))
            .unwrap(),
    )
    .unwrap();

    // 4-7. vault.*
    let status: VaultStatus =
        serde_json::from_value(shell.handle_rpc("vault.status", json!({})).unwrap()).unwrap();
    assert!(status.open);
    assert_eq!(status.page_count, 5);

    let created_vault: VaultStatus = serde_json::from_value(
        shell
            .handle_rpc(
                "vault.create",
                json!({ "name": "Roboczy", "path": "/second" }),
            )
            .unwrap(),
    )
    .unwrap();
    assert!(created_vault.open);
    assert_eq!(created_vault.name, "Roboczy");

    let closed: VaultCloseResult =
        serde_json::from_value(shell.handle_rpc("vault.close", json!({})).unwrap()).unwrap();
    assert!(closed.closed);

    let reopened: VaultStatus = serde_json::from_value(
        shell
            .handle_rpc("vault.open", json!({ "path": "/vault" }))
            .unwrap(),
    )
    .unwrap();
    assert!(reopened.open);
    assert_eq!(reopened.page_count, 5);
    let _ = shell.drain_events();

    // 8. tree.list
    let tree_val = shell.handle_rpc("tree.list", json!({})).unwrap();
    assert_eq!(tree_val["totalPages"], 5);
    assert!(tree_val["openTasks"].as_u64().unwrap() >= 3);

    // 9. journal.list
    let journal: JournalListResult = serde_json::from_value(
        shell
            .handle_rpc("journal.list", json!({ "limit": 5 }))
            .unwrap(),
    )
    .unwrap();
    assert_eq!(journal.days.len(), 2);
    assert!(journal.days[0].is_today);
    assert_eq!(journal.today_summary.date, "2026-12-07");
    assert_eq!(journal.today_summary.overdue_count, 1);
    assert!(journal.today_summary.next_alarm.is_some());

    // 10-19. page.* (core 7 + M2 3)
    let created: PageDetail = serde_json::from_value(
        shell
            .handle_rpc(
                "page.create",
                json!({ "title": "Testowa strona", "mode": "outline" }),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(created.id, "Testowa strona.md");

    let written: PageDetail = serde_json::from_value(
        shell
            .handle_rpc(
                "page.write",
                json!({
                    "pageId": created.id,
                    "content": "- ## Nagłówek testu\n- Link do [[Nocny 2 — założenia]] #test\n"
                }),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(written.blocks.len(), 2);

    let read_back: PageDetail = serde_json::from_value(
        shell
            .handle_rpc("page.read", json!({ "pageId": written.id }))
            .unwrap(),
    )
    .unwrap();
    assert_eq!(read_back.title, "Testowa strona");

    let outline: PageOutlineResult = serde_json::from_value(
        shell
            .handle_rpc("page.outline", json!({ "pageId": written.id }))
            .unwrap(),
    )
    .unwrap();
    assert_eq!(outline.items.len(), 1);
    assert_eq!(outline.items[0].text, "Nagłówek testu");
    assert_eq!(outline.items[0].level, 2);

    let rich_blocks: PageRichBlocksResult = serde_json::from_value(
        shell
            .handle_rpc("page.richBlocks", json!({ "pageId": written.id }))
            .unwrap(),
    )
    .unwrap();
    assert_eq!(rich_blocks.page_id, written.id);

    let backlinks: PageBacklinksResult = serde_json::from_value(
        shell
            .handle_rpc(
                "page.backlinks",
                json!({ "pageId": "Nocny 2 — założenia.md" }),
            )
            .unwrap(),
    )
    .unwrap();
    assert!(backlinks.linked.iter().any(|b| b.page_id == written.id));
    assert!(
        backlinks
            .unlinked
            .iter()
            .any(|b| b.page_id == "Architektura Tauri.md")
    );

    let fav: PageToggleFavoriteResult = serde_json::from_value(
        shell
            .handle_rpc("page.toggleFavorite", json!({ "pageId": written.id }))
            .unwrap(),
    )
    .unwrap();
    assert!(fav.favorite);

    let set_prop: PagePropertiesResult = serde_json::from_value(
        shell
            .handle_rpc(
                "page.setProperty",
                json!({ "pageId": written.id, "key": "kategoria", "value": "architektura" }),
            )
            .unwrap(),
    )
    .unwrap();
    assert!(
        set_prop
            .properties
            .iter()
            .any(|p| p.key == "kategoria" && p.value == "architektura")
    );

    let del_prop: PagePropertiesResult = serde_json::from_value(
        shell
            .handle_rpc(
                "page.deleteProperty",
                json!({ "pageId": written.id, "key": "kategoria" }),
            )
            .unwrap(),
    )
    .unwrap();
    assert!(del_prop.properties.iter().all(|p| p.key != "kategoria"));

    let renamed: PageDetail = serde_json::from_value(
        shell
            .handle_rpc(
                "page.rename",
                json!({ "pageId": written.id, "title": "Zmieniona strona" }),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(renamed.id, "Zmieniona strona.md");
    assert!(renamed.favorite);

    // 20-22. editor.*
    let ed_open: EditorStateResult = serde_json::from_value(
        shell
            .handle_rpc("editor.open", json!({ "pageId": renamed.id }))
            .unwrap(),
    )
    .unwrap();
    assert_eq!(ed_open.blocks.len(), 2);

    let ed_cmd: EditorStateResult = serde_json::from_value(
        shell
            .handle_rpc(
                "editor.command",
                json!({
                    "pageId": renamed.id,
                    "command": { "type": "appendBlock", "text": "Nowy wiersz" }
                }),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(ed_cmd.blocks.len(), 3);

    let ed_blocks: EditorStateResult = serde_json::from_value(
        shell
            .handle_rpc("editor.blocks", json!({ "pageId": renamed.id }))
            .unwrap(),
    )
    .unwrap();
    assert_eq!(ed_blocks.blocks.len(), 3);

    let deleted: PageDeleteResult = serde_json::from_value(
        shell
            .handle_rpc("page.delete", json!({ "pageId": renamed.id }))
            .unwrap(),
    )
    .unwrap();
    assert!(deleted.deleted);

    // 23-25. tasks.*
    let tasks: TasksListResult = serde_json::from_value(
        shell
            .handle_rpc("tasks.list", json!({ "filter": "all" }))
            .unwrap(),
    )
    .unwrap();
    assert_eq!(tasks.counts.open, 3);
    assert_eq!(tasks.counts.done, 1);

    let added_task: TaskMutationResult = serde_json::from_value(
        shell
            .handle_rpc(
                "tasks.add",
                json!({
                    "text": "Sprawdzić brulion-app-shell #rust",
                    "due": "today",
                    "priority": "high"
                }),
            )
            .unwrap(),
    )
    .unwrap();
    assert!(!added_task.task.done);
    assert_eq!(added_task.counts.open, 4);

    let toggled_task: TaskMutationResult = serde_json::from_value(
        shell
            .handle_rpc(
                "tasks.toggle",
                json!({ "taskId": added_task.task.id, "done": true }),
            )
            .unwrap(),
    )
    .unwrap();
    assert!(toggled_task.task.done);
    assert_eq!(toggled_task.counts.done, 2);

    // 26. calendar.range
    let cal: CalendarRangeResult = serde_json::from_value(
        shell
            .handle_rpc(
                "calendar.range",
                json!({ "start": "2026-12-01", "end": "2026-12-31", "view": "month" }),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(cal.today, "2026-12-07");
    assert!(!cal.items.is_empty());

    // 27. search.query
    let search: SearchQueryResult = serde_json::from_value(
        shell
            .handle_rpc("search.query", json!({ "query": "zalozenia" }))
            .unwrap(),
    )
    .unwrap();
    assert!(
        search
            .results
            .iter()
            .any(|r| r.page_id == "Nocny 2 — założenia.md")
    );

    // 28. tags.list
    let tags: TagsListResult =
        serde_json::from_value(shell.handle_rpc("tags.list", json!({})).unwrap()).unwrap();
    let nested = tags.tags.iter().find(|t| t.name == "rust/tauri").unwrap();
    assert_eq!(nested.parent.as_deref(), Some("rust"));

    // 29. graph.data
    let graph: GraphDataResult = serde_json::from_value(
        shell
            .handle_rpc(
                "graph.data",
                json!({ "centerPageId": "Nocny 2 — założenia.md" }),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(graph.nodes.len(), 5);
    assert!(!graph.edges.is_empty());

    // 30-31. commands.*
    let cmds: CommandsListResult = serde_json::from_value(
        shell
            .handle_rpc("commands.list", json!({ "query": "motyw" }))
            .unwrap(),
    )
    .unwrap();
    assert!(cmds.commands.iter().any(|c| c.id == "toggle-theme"));

    let cmd_run: CommandRunResult = serde_json::from_value(
        shell
            .handle_rpc("commands.run", json!({ "commandId": "go-tasks" }))
            .unwrap(),
    )
    .unwrap();
    assert!(cmd_run.ok);
    assert_eq!(
        cmd_run.navigate.as_ref().map(|t| t.destination),
        Some(DestinationKind::Tasks)
    );

    // 32-35. tabs.*
    let tabs0: TabsState =
        serde_json::from_value(shell.handle_rpc("tabs.state", json!({})).unwrap()).unwrap();
    assert_eq!(tabs0.tabs.len(), 1);

    let tabs1: TabsState = serde_json::from_value(
        shell
            .handle_rpc(
                "tabs.open",
                json!({
                    "target": { "destination": "page", "pageId": "Architektura Tauri.md" }
                }),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(tabs1.tabs.len(), 2);
    let second_tab_id = tabs1.tabs[1].id.clone();

    let tabs2: TabsState = serde_json::from_value(
        shell
            .handle_rpc("tabs.select", json!({ "tabId": tabs0.tabs[0].id }))
            .unwrap(),
    )
    .unwrap();
    assert_eq!(tabs2.active_tab_id, tabs0.tabs[0].id);

    let tabs3: TabsState = serde_json::from_value(
        shell
            .handle_rpc("tabs.close", json!({ "tabId": second_tab_id }))
            .unwrap(),
    )
    .unwrap();
    assert_eq!(tabs3.tabs.len(), 1);

    // 36-37. sync.*
    let sync0: SyncStatus =
        serde_json::from_value(shell.handle_rpc("sync.status", json!({})).unwrap()).unwrap();
    assert_eq!(sync0.conflict_count, 0);

    let sync1: SyncStatus =
        serde_json::from_value(shell.handle_rpc("sync.trigger", json!({})).unwrap()).unwrap();
    assert_eq!(sync1.last_synced_at, "14:00");

    // 38-39. agents.*
    let agents0: AgentsListResult =
        serde_json::from_value(shell.handle_rpc("agents.list", json!({})).unwrap()).unwrap();
    assert!(agents0.threads.is_empty());

    let sent: AgentsSendResult = serde_json::from_value(
        shell
            .handle_rpc(
                "agents.send",
                json!({ "message": "Podsumuj notatki", "mode": "notes" }),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(sent.thread.mode, AgentMode::Notes);
    assert_eq!(sent.thread.messages.len(), 2);

    // 40-41. settings.*
    let s0: AppSettingsSnapshot =
        serde_json::from_value(shell.handle_rpc("settings.get", json!({})).unwrap()).unwrap();
    assert_eq!(s0.language, UiLanguage::Pl);

    let s1: AppSettingsSnapshot = serde_json::from_value(
        shell
            .handle_rpc(
                "settings.set",
                json!({ "patch": { "language": "en", "dark": false } }),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(s1.language, UiLanguage::En);
    assert!(!s1.dark);

    // 42-44. extensions.* (M2)
    let exts: ExtensionsListResult =
        serde_json::from_value(shell.handle_rpc("extensions.list", json!({})).unwrap()).unwrap();
    assert!(exts.extensions.len() >= 4);
    assert!(
        exts.extensions
            .iter()
            .any(|e| e.id == "silownia" && e.built_in && e.trusted)
    );

    let ext_run: ExtensionsRunCommandResult = serde_json::from_value(
        shell
            .handle_rpc(
                "extensions.runCommand",
                json!({ "extensionId": "silownia", "commandId": "start" }),
            )
            .unwrap(),
    )
    .unwrap();
    assert!(ext_run.ok);

    let ext_off: ExtensionsToggleResult = serde_json::from_value(
        shell
            .handle_rpc(
                "extensions.toggle",
                json!({ "id": "silownia", "enabled": false }),
            )
            .unwrap(),
    )
    .unwrap();
    assert!(!ext_off.extension.enabled);

    // 45-46. backups.* (M2)
    let b0: BackupsListResult =
        serde_json::from_value(shell.handle_rpc("backups.list", json!({})).unwrap()).unwrap();
    assert!(b0.backups.is_empty());

    let b_created: BackupsCreateResult =
        serde_json::from_value(shell.handle_rpc("backups.create", json!({})).unwrap()).unwrap();
    assert!(b_created.created);
    assert!(
        b_created
            .backup
            .as_ref()
            .is_some_and(|b| b.complete && b.size_bytes > 0)
    );

    let b1: BackupsListResult =
        serde_json::from_value(shell.handle_rpc("backups.list", json!({})).unwrap()).unwrap();
    assert_eq!(b1.backups.len(), 1);
    assert!(b1.backups[0].complete);

    // 47-48. io.* (M2)
    let formats: IoFormatsResult =
        serde_json::from_value(shell.handle_rpc("io.formats", json!({})).unwrap()).unwrap();
    assert_eq!(formats.import_formats.len(), 19);
    assert_eq!(formats.export_formats.len(), 11);

    let plan: IoExportPlanResult = serde_json::from_value(
        shell
            .handle_rpc(
                "io.exportPlan",
                json!({ "format": "markdown-zip", "scope": "vault" }),
            )
            .unwrap(),
    )
    .unwrap();
    assert!(plan.file_count >= 5);
    assert!(plan.preview_path.ends_with(".zip"));

    // 49. projects.list (M2)
    let projects: ProjectsListResult =
        serde_json::from_value(shell.handle_rpc("projects.list", json!({})).unwrap()).unwrap();
    assert_eq!(projects.projects.len(), 1);
    assert_eq!(projects.projects[0].id, "proj-brulion");
}

#[test]
fn handle_rpc_json_round_trips_and_serializes_shell_events_accurately() {
    let (mut shell, _fs, _clock) = new_seeded_shell();
    let raw = shell.handle_rpc_json("vault.status", "").unwrap();
    let parsed: Value = serde_json::from_str(&raw).unwrap();
    assert_eq!(parsed["open"], true);
    assert_eq!(parsed["pageCount"], 5);

    // Verify all 7 ShellEvent JSON tag names match web/src/rpc/protocol.ts.
    let samples = [
        (
            ShellEvent::VaultChanged {
                vault_path: "/vault".to_string(),
                reason: VaultChangeReason::Pages,
            },
            "vault.changed",
        ),
        (
            ShellEvent::SyncStatus {
                status: SyncStatus {
                    state: brulion_app_shell::SyncStateKind::Local,
                    last_synced_at: "14:00".to_string(),
                    conflict_count: 0,
                    provider: "Local".to_string(),
                },
            },
            "sync.status",
        ),
        (
            ShellEvent::ReminderUpcoming {
                reminder: brulion_app_shell::UpcomingReminder {
                    id: "r-1".to_string(),
                    title: "Spotkanie".to_string(),
                    time: "17:30".to_string(),
                    countdown: "za 3 godz.".to_string(),
                    is_alarm: true,
                    page_id: Some("journals/2026-12-07.md".to_string()),
                    block_id: None,
                },
            },
            "reminder.upcoming",
        ),
        (
            ShellEvent::AgentStatus {
                thread_id: "t-1".to_string(),
                state: brulion_app_shell::AgentThreadState::Idle,
                waiting_count: 0,
                running_count: 0,
            },
            "agent.status",
        ),
        (
            ShellEvent::Navigate {
                target: brulion_app_shell::NavigateTarget::destination(DestinationKind::Journal),
            },
            "navigate",
        ),
        (
            ShellEvent::Toast {
                id: "toast-1".to_string(),
                message: "Gotowe".to_string(),
                tone: Some(brulion_app_shell::ToastTone::Success),
                action_label: None,
                action_command_id: None,
            },
            "toast",
        ),
    ];

    for (ev, expected_type) in samples {
        let v = serde_json::to_value(&ev).unwrap();
        assert_eq!(v["type"], expected_type);
        let round_trip: ShellEvent = serde_json::from_value(v).unwrap();
        assert_eq!(round_trip, ev);
    }
}

#[test]
fn structured_errors_never_panic_on_unknown_method_bad_params_missing_page_or_closed_vault() {
    let fs = MemFs::new();
    let clock = make_clock();
    let mut shell = AppShell::new(Arc::new(fs), clock, ShellConfig::default());

    // Vault not open.
    let err: RpcError = shell.handle_rpc("tree.list", json!({})).unwrap_err();
    assert_eq!(err.code, "vault_not_open");
    assert!(!err.to_string().is_empty());

    // Unknown method.
    let err = shell.handle_rpc("nope.unknown", json!({})).unwrap_err();
    assert_eq!(err.code, "unknown_method");

    // Malformed JSON string.
    let err = shell
        .handle_rpc_json("vault.status", "{not valid")
        .unwrap_err();
    assert_eq!(err.code, "invalid_params");

    // Missing vault folder.
    let err = shell
        .handle_rpc("vault.open", json!({ "path": "/does-not-exist" }))
        .unwrap_err();
    assert_eq!(err.code, "vault_not_found");

    // Open a newly created vault and test missing params + missing page.
    shell
        .handle_rpc("vault.create", json!({ "name": "Test", "path": "/empty" }))
        .unwrap();

    let err = shell.handle_rpc("page.read", json!({})).unwrap_err();
    assert_eq!(err.code, "invalid_params");

    let err = shell
        .handle_rpc("page.read", json!({ "pageId": "Brak.md" }))
        .unwrap_err();
    assert_eq!(err.code, "not_found");

    let err = shell
        .handle_rpc(
            "io.exportPlan",
            json!({ "format": "nonexistent-format", "scope": "vault" }),
        )
        .unwrap_err();
    assert_eq!(err.code, "invalid_params");
}

#[test]
fn reminder_settings_backward_compat_clamping_and_note_mutations() {
    // Old persisted settings JSON without reminder fields deserializes with canonical defaults.
    let legacy: brulion_app_shell::AppSettingsSnapshot = serde_json::from_value(json!({
        "language": "pl",
        "dark": true,
        "newLook": true,
        "accent": "coral",
        "outlineStyle": "dots",
        "reduceMotion": false,
        "defaultNoteMode": "outline"
    }))
    .unwrap();
    assert!(legacy.reminders_enabled);
    assert_eq!(legacy.snooze_minutes, 10);
    assert_eq!(legacy.alarm_ring_minutes, 10);
    assert!(legacy.notify_missed);
    assert_eq!(legacy.background_check_minutes, 30);
    assert_eq!(
        legacy.reminder_sound.mode,
        brulion_app_shell::ReminderSoundMode::Default
    );
    assert_eq!(
        legacy.alarm_sound.mode,
        brulion_app_shell::ReminderSoundMode::Default
    );

    let fs = MemFs::new();
    fs.mkdir_p("/v");
    fs.write_file(
        "/v/Zadania.md",
        "- TODO Zażółć gęślą jaźń ⏰ 2026-12-07 14:30\n".as_bytes(),
        None,
    );
    let clock = make_clock();
    let mut shell = AppShell::new(
        Arc::new(fs),
        clock,
        ShellConfig {
            vault_path: Some("/v".to_string()),
            ..ShellConfig::default()
        },
    );

    // Clamping and normalization on settings.set.
    let updated: brulion_app_shell::AppSettingsSnapshot = serde_json::from_value(
        shell
            .handle_rpc(
                "settings.set",
                json!({
                    "patch": {
                        "remindersEnabled": false,
                        "snoozeMinutes": 500,
                        "alarmRingMinutes": 0,
                        "notifyMissed": false,
                        "backgroundCheckMinutes": 45,
                        "reminderSound": { "mode": "custom", "uri": "  ", "title": "  " },
                        "alarmSound": { "mode": "custom", "uri": " bell ", "title": "  Bell  " }
                    }
                }),
            )
            .unwrap(),
    )
    .unwrap();
    assert!(!updated.reminders_enabled);
    assert_eq!(updated.snooze_minutes, 120);
    assert_eq!(updated.alarm_ring_minutes, 1);
    assert!(!updated.notify_missed);
    // 45 is equidistant from 30 and 60: ties go to the longer interval (60).
    assert_eq!(updated.background_check_minutes, 60);
    // Custom with blank URI downgrades to Default.
    assert_eq!(
        updated.reminder_sound.mode,
        brulion_app_shell::ReminderSoundMode::Default
    );
    assert_eq!(
        updated.alarm_sound.mode,
        brulion_app_shell::ReminderSoundMode::Custom
    );
    assert_eq!(updated.alarm_sound.uri, "bell");
    assert_eq!(updated.alarm_sound.title, "Bell");

    // Snooze reminder moves the reminder forward in local wall-clock time while preserving Polish text.
    shell.drain_events();
    assert!(shell.snooze_reminder_at("Zadania.md", 0, 15).unwrap());
    let snoozed_page: brulion_app_shell::PageDetail = serde_json::from_value(
        shell
            .handle_rpc("page.read", json!({ "pageId": "Zadania.md" }))
            .unwrap(),
    )
    .unwrap();
    assert!(snoozed_page.content.contains("Zażółć gęślą jaźń"));
    assert!(snoozed_page.content.contains("⏰ 2026-12-07 14:15"));
    assert!(
        shell
            .drain_events()
            .iter()
            .any(|ev| matches!(ev, ShellEvent::VaultChanged { .. }))
    );

    // Complete task marks the line DONE with explicit completion date.
    let done_day = jiff::civil::date(2026, 12, 7);
    assert!(
        shell
            .complete_task_at("Zadania.md", 0, Some(done_day))
            .unwrap()
    );
    let done_page: brulion_app_shell::PageDetail = serde_json::from_value(
        shell
            .handle_rpc("page.read", json!({ "pageId": "Zadania.md" }))
            .unwrap(),
    )
    .unwrap();
    assert!(done_page.content.contains("DONE"));
    assert!(done_page.content.contains("✅ 2026-12-07"));
}

#[test]
fn agents_default_project_is_localized_and_preserves_explicit_project() {
    let fs = MemFs::new();
    fs.mkdir_p("/vault");
    let mut shell = AppShell::new(
        Arc::new(fs),
        make_clock(),
        ShellConfig {
            platform: PlatformKind::Linux,
            language: UiLanguage::Pl,
            vault_path: Some("/vault".to_string()),
            ..ShellConfig::default()
        },
    );

    // PL default
    let pl_sent: AgentsSendResult = serde_json::from_value(
        shell
            .handle_rpc(
                "agents.send",
                json!({ "message": "Cześć", "mode": "notes" }),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(pl_sent.thread.project, "Notatki");

    // EN default
    shell
        .handle_rpc("settings.set", json!({ "patch": { "language": "en" } }))
        .unwrap();
    let en_sent: AgentsSendResult = serde_json::from_value(
        shell
            .handle_rpc(
                "agents.send",
                json!({ "message": "Hello", "mode": "notes" }),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(en_sent.thread.project, "Notes");
    assert!(
        en_sent.thread.messages[1].text.contains("\"Notes\""),
        "expected localized Notes in assistant reply: {}",
        en_sent.thread.messages[1].text
    );

    // DE default (both agents.send and agents.recordTurn)
    shell
        .handle_rpc("settings.set", json!({ "patch": { "language": "de" } }))
        .unwrap();
    let de_sent: AgentsSendResult = serde_json::from_value(
        shell
            .handle_rpc(
                "agents.send",
                json!({ "message": "Hallo", "mode": "notes" }),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(de_sent.thread.project, "Notizen");
    assert!(
        de_sent.thread.messages[1].text.contains("„Notizen“"),
        "expected localized Notizen in assistant reply: {}",
        de_sent.thread.messages[1].text
    );

    let de_recorded: AgentsSendResult = serde_json::from_value(
        shell
            .handle_rpc(
                "agents.recordTurn",
                json!({
                    "mode": "notes",
                    "userMessage": "Zusammenfassen",
                    "assistantMessage": "Fertig"
                }),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(de_recorded.thread.project, "Notizen");

    // Explicit caller project is preserved intact regardless of language
    let explicit: AgentsSendResult = serde_json::from_value(
        shell
            .handle_rpc(
                "agents.send",
                json!({
                    "message": "Check repo",
                    "mode": "notes",
                    "project": "Custom Workspace"
                }),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(explicit.thread.project, "Custom Workspace");
}

#[test]
fn runtime_inspect_and_plugin_docs_respect_lock_and_polish_utf8() {
    use brulion_app_shell::{
        ExtensionAppOverlayDto, PluginDocsListResult, PluginDocsReadResult, PluginEffectDto,
        RuntimeInspectResult, RuntimePluginInspectDto,
    };

    let (mut shell, _fs, _clock) = new_seeded_shell();

    // 1. runtime.inspect returns runtime version, ABI [1, 2], and built-in plugins.
    let inspected: RuntimeInspectResult =
        serde_json::from_value(shell.handle_rpc("runtime.inspect", json!({})).unwrap()).unwrap();
    assert_eq!(inspected.abi_supported, vec![1, 2]);
    assert!(inspected.runtime.contains("wasmi"));
    assert!(
        inspected.plugins.iter().any(|p| p.id == "nawyki"),
        "expected built-in nawyki in runtime.inspect: {:?}",
        inspected.plugins
    );

    // 2. Live host overlay with Polish UTF-8 docs topics appears in runtime.inspect & plugin.docs.list.
    let mut overlay = ExtensionAppOverlayDto::default();
    overlay.runtime_plugins.push(RuntimePluginInspectDto {
        id: "zrodlami-pl".to_owned(),
        name: "Asystent Źródeł".to_owned(),
        version: "0.2.0".to_owned(),
        generation: 3,
        abi_version: 2,
        ephemeral: true,
        source_lang: "blood".to_owned(),
        declared_caps: vec!["notes.read".to_owned()],
        permissions: Vec::new(),
        requires: Vec::new(),
        missing_requires: Vec::new(),
        status: "active".to_owned(),
        error: None,
        effects: vec![PluginEffectDto {
            plugin_id: "zrodlami-pl".to_owned(),
            generation: 3,
            kind: "decorator".to_owned(),
            key: "page.footer:stopka".to_owned(),
        }],
        docs_topics: vec!["skroty".to_owned()],
        toolset_ids: Vec::new(),
        seam_keys: Vec::new(),
        middleware: Vec::new(),
        ..RuntimePluginInspectDto::default()
    });
    shell.set_host_extension_overlay(Some(overlay));

    let inspected2: RuntimeInspectResult =
        serde_json::from_value(shell.handle_rpc("runtime.inspect", json!({})).unwrap()).unwrap();
    let live = inspected2
        .plugins
        .iter()
        .find(|p| p.id == "zrodlami-pl")
        .expect("live overlay plugin");
    assert!(live.ephemeral);
    assert_eq!(live.generation, 3);
    assert_eq!(live.abi_version, 2);
    assert_eq!(live.source_lang, "blood");

    let docs_list: PluginDocsListResult =
        serde_json::from_value(shell.handle_rpc("plugin.docs.list", json!({})).unwrap()).unwrap();
    let entry = docs_list
        .plugins
        .iter()
        .find(|d| d.id == "zrodlami-pl")
        .expect("docs entry for live plugin");
    assert_eq!(entry.name, "Asystent Źródeł");
    assert_eq!(entry.topics, vec!["skroty"]);

    // 3. plugin.docs.read returns README outline and rejects path traversal topics.
    let read_outline: PluginDocsReadResult = serde_json::from_value(
        shell
            .handle_rpc(
                "plugin.docs.read",
                json!({ "id": "zrodlami-pl", "outline": true }),
            )
            .unwrap(),
    )
    .unwrap();
    assert!(read_outline.content.is_empty());
    assert!(
        read_outline
            .outline
            .iter()
            .any(|h| h.title == "Asystent Źródeł")
    );
    assert!(
        shell
            .handle_rpc(
                "plugin.docs.read",
                json!({ "id": "zrodlami-pl", "topic": "../secret" }),
            )
            .is_err()
    );

    // 4. App Lock blocks runtime.inspect and plugin.docs.*.
    shell
        .handle_rpc("lock.configure", json!({ "newPassphrase": "4829" }))
        .unwrap();
    shell.handle_rpc("lock.lock", json!({})).unwrap();
    for locked_method in ["runtime.inspect", "plugin.docs.list", "plugin.docs.read"] {
        let params = if locked_method == "plugin.docs.read" {
            json!({ "id": "nawyki" })
        } else {
            json!({})
        };
        let err = shell
            .handle_rpc(locked_method, params)
            .expect_err("locked app must refuse plugin kernel RPC");
        assert!(
            err.to_string().to_lowercase().contains("lock"),
            "unexpected error for {locked_method}: {err}"
        );
    }
}
