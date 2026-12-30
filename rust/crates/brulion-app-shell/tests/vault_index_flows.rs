//! Integration tests covering vault/index workflows over `MemFs`:
//! - `page.rename` link-rewriting across notes via `VaultIndex::plan_relocation`
//! - `tasks.list` section bucketing, filtering, Polish diacritic queries, `tasks.toggle`, `tasks.add`
//! - `journal.list` + `TodaySummary` real alarm detection via `brulion-reminders`
//! - `calendar.range` events, tasks, overdue entries, reminders, and alarms
//! - `backups.create` + `backups.list` real ZIP archives + manifests over `VaultFs`
//! - `extensions.*` built-ins + user Luau page discovery
//! - `sync.status` conflict detection, `commands.run`, `io.exportPlan`, `page.*Property`, `favorites`

use std::sync::Arc;

use brulion_app_shell::{
    AppShell, BackupsCreateResult, BackupsListResult, CalendarItemKind, CalendarRangeResult,
    CommandRunResult, CommandsListResult, ExtensionsListResult, FolderCreateResult,
    FolderDeleteResult, FolderRelocateResult, IoExportPlanResult, JournalDayContextResult,
    JournalListResult, NotificationsListResult, PageDetail, PageFollowLinkResult,
    PagePropertiesResult, PlatformKind, SearchQueryResult, ShellConfig, ShellEvent, SyncStateKind,
    SyncStatus, TabsState, TaskMutationResult, TaskPriority, TaskSectionKey, TasksListResult,
    TreeFileKind, TreeListResult, UiLanguage, VaultChangeReason,
};
use brulion_host::testing::FixedClock;
use brulion_vault::{MemFs, VaultFs};
use serde_json::json;

fn make_clock() -> Arc<FixedClock> {
    // Monday, 2026-12-07 14:00:00
    let dt = jiff::civil::date(2026, 12, 7).at(14, 0, 0, 0);
    Arc::new(FixedClock::new(dt, 1_796_652_000_000))
}

#[test]
fn page_rename_rewrites_wikilinks_across_vault_and_preserves_favorites_and_tabs() {
    let fs = MemFs::new();
    fs.mkdir_p("/vault");
    fs.write_file(
        "/vault/Stary Tytuł.md",
        "- Treść strony docelowej\n".as_bytes(),
        None,
    );
    fs.write_file(
        "/vault/Indeks.md",
        "- Odwołanie do [[Stary Tytuł]] w notatce głównej\n".as_bytes(),
        None,
    );

    let mut shell = AppShell::new(
        Arc::new(fs.clone()),
        make_clock(),
        ShellConfig {
            platform: PlatformKind::Linux,
            language: UiLanguage::Pl,
            vault_path: Some("/vault".to_string()),
            ..ShellConfig::default()
        },
    );

    // Mark favorite & open in a tab.
    shell
        .handle_rpc("page.toggleFavorite", json!({ "pageId": "Stary Tytuł.md" }))
        .unwrap();
    shell
        .handle_rpc(
            "tabs.open",
            json!({ "target": { "destination": "page", "pageId": "Stary Tytuł.md" } }),
        )
        .unwrap();
    let _ = shell.drain_events();

    // Rename page -> Indeks.md's [[Stary Tytuł]] MUST be rewritten to [[Nowy Tytuł]].
    let renamed: PageDetail = serde_json::from_value(
        shell
            .handle_rpc(
                "page.rename",
                json!({ "pageId": "Stary Tytuł.md", "title": "Nowy Tytuł" }),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(renamed.id, "Nowy Tytuł.md");
    assert_eq!(renamed.title, "Nowy Tytuł");
    assert!(renamed.favorite);

    let index_content = String::from_utf8(fs.file("/vault/Indeks.md").unwrap()).unwrap();
    assert!(
        index_content.contains("[[Nowy Tytuł]]"),
        "expected rewritten wikilink, got: {index_content}"
    );
    assert!(!index_content.contains("[[Stary Tytuł]]"));

    // Open tab retargeted to new path & title.
    let tabs = shell.handle_rpc("tabs.state", json!({})).unwrap();
    assert_eq!(tabs["tabs"][1]["target"]["pageId"], "Nowy Tytuł.md");
    assert_eq!(tabs["tabs"][1]["title"], "Nowy Tytuł");

    // Sidebar tree lists the renamed favorite.
    let tree: TreeListResult =
        serde_json::from_value(shell.handle_rpc("tree.list", json!({})).unwrap()).unwrap();
    assert_eq!(tree.favorites.len(), 1);
    assert_eq!(tree.favorites[0].id, "Nowy Tytuł.md");

    let events = shell.drain_events();
    assert!(events.iter().any(|e| matches!(
        e,
        ShellEvent::VaultChanged {
            reason: VaultChangeReason::Pages,
            ..
        }
    )));
}

#[test]
fn tasks_sections_filters_toggle_and_add_write_real_markdown() {
    let fs = MemFs::new();
    fs.mkdir_p("/vault");
    fs.write_file(
        "/vault/Zadania.md",
        concat!(
            "- [ ] Zaległe zadanie 📅 2026-12-05 ⏫ #pilne\n",
            "- [ ] Dzisiejsze zadanie 📅 2026-12-07 ⏰! 2026-12-07 17:30 #praca\n",
            "- [ ] Jutrzejsze zadanie 📅 2026-12-08 🔼 #praca\n",
            "- [ ] W tym tygodniu 📅 2026-12-11 🔁 every week #dom\n",
            "- [ ] Późniejsze zadanie 📅 2026-12-20 🔽\n",
            "- [x] Zrobione zadanie ✅ 2026-12-06\n",
        )
        .as_bytes(),
        None,
    );

    let mut shell = AppShell::new(
        Arc::new(fs.clone()),
        make_clock(),
        ShellConfig {
            platform: PlatformKind::Linux,
            language: UiLanguage::Pl,
            vault_path: Some("/vault".to_string()),
            ..ShellConfig::default()
        },
    );

    // Check all 5 sections and exact counts.
    let all: TasksListResult = serde_json::from_value(
        shell
            .handle_rpc("tasks.list", json!({ "filter": "all" }))
            .unwrap(),
    )
    .unwrap();
    assert_eq!(all.counts.all, 6);
    assert_eq!(all.counts.open, 5);
    assert_eq!(all.counts.overdue, 1);
    assert_eq!(all.counts.today, 1);
    assert_eq!(all.counts.reminder, 1);
    assert_eq!(all.counts.done, 1);

    let keys: Vec<TaskSectionKey> = all.sections.iter().map(|s| s.key).collect();
    assert_eq!(
        keys,
        vec![
            TaskSectionKey::Overdue,
            TaskSectionKey::Today,
            TaskSectionKey::Tomorrow,
            TaskSectionKey::ThisWeek,
            TaskSectionKey::Later,
        ]
    );
    assert_eq!(all.sections[0].items[0].priority, Some(TaskPriority::High));
    assert!(all.sections[3].items[0].recurrence_label.is_some());

    // Filter by reminder + diacritic-insensitive query ("dzisiejsze").
    let rem: TasksListResult = serde_json::from_value(
        shell
            .handle_rpc(
                "tasks.list",
                json!({ "filter": "reminder", "query": "dzisiejsze" }),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(rem.sections.len(), 1);
    assert_eq!(rem.sections[0].items.len(), 1);
    assert_eq!(
        rem.sections[0].items[0].reminder_label.as_deref(),
        Some("17:30")
    );

    // Toggle the overdue task to done -> writes [x] and ✅ 2026-12-07 to MemFs.
    let overdue_id = all.sections[0].items[0].id.clone();
    let toggled: TaskMutationResult = serde_json::from_value(
        shell
            .handle_rpc("tasks.toggle", json!({ "taskId": overdue_id }))
            .unwrap(),
    )
    .unwrap();
    assert!(toggled.task.done);
    assert_eq!(toggled.counts.overdue, 0);
    assert_eq!(toggled.counts.done, 2);

    let disk = String::from_utf8(fs.file("/vault/Zadania.md").unwrap()).unwrap();
    assert!(disk.contains("- [x] Zaległe zadanie 📅 2026-12-05 ⏫ #pilne ✅ 2026-12-07"));

    // Add a task with no explicit pageId -> creates today's journal and appends the task.
    let added: TaskMutationResult = serde_json::from_value(
        shell
            .handle_rpc(
                "tasks.add",
                json!({
                    "text": "Sprawdzić kopie zapasowe #bezpieczenstwo",
                    "due": "tomorrow",
                    "reminder": "09:30",
                    "priority": "medium"
                }),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(added.task.page_id, "journals/2026-12-07.md");
    assert_eq!(added.task.section, TaskSectionKey::Tomorrow);
    assert_eq!(added.task.priority, Some(TaskPriority::Medium));
    assert!(fs.file("/vault/journals/2026-12-07.md").is_some());

    // Journal summary detects the 17:30 alarm from Zadania.md.
    let journal: JournalListResult = serde_json::from_value(
        shell
            .handle_rpc("journal.list", json!({ "limit": 7 }))
            .unwrap(),
    )
    .unwrap();
    let alarm = journal
        .today_summary
        .next_alarm
        .expect("expected 17:30 alarm in TodaySummary");
    assert!(alarm.is_alarm);
    assert_eq!(alarm.time, "17:30");
    assert_eq!(alarm.page_id.as_deref(), Some("Zadania.md"));

    // Calendar range includes the journal event, alarm, and dated tasks.
    let cal: CalendarRangeResult = serde_json::from_value(
        shell
            .handle_rpc(
                "calendar.range",
                json!({ "start": "2026-12-01", "end": "2026-12-31" }),
            )
            .unwrap(),
    )
    .unwrap();
    assert!(cal.items.iter().any(|i| i.kind == CalendarItemKind::Alarm));
    assert!(cal.items.iter().any(|i| i.kind == CalendarItemKind::Event));
    assert!(cal.items.iter().any(|i| i.kind == CalendarItemKind::Task));
}

#[test]
fn backups_extensions_properties_io_and_sync_conflicts_work_over_memfs() {
    let fs = MemFs::new();
    fs.mkdir_p("/vault");
    fs.write_file(
        "/vault/Notatka.md",
        "---\nautor: Jan\n---\n- Tekst o żółwiu\n".as_bytes(),
        None,
    );
    fs.write_file(
        "/vault/MojaWtyczka.md",
        b"#extension\n```luau\nreturn {}\n```\n",
        None,
    );
    // Add a Syncthing/Brulion conflict copy to verify honest sync conflict detection.
    fs.write_file(
        "/vault/Notatka.conflict-laptop-20261207-130000.md",
        b"- Wersja z laptopa\n",
        None,
    );

    let mut shell = AppShell::new(
        Arc::new(fs.clone()),
        make_clock(),
        ShellConfig {
            platform: PlatformKind::Web,
            language: UiLanguage::Pl,
            vault_path: Some("/vault".to_string()),
            backups_folder: Some("/backups".to_string()),
            ..ShellConfig::default()
        },
    );

    // Sync detects real conflict copy.
    let sync: SyncStatus =
        serde_json::from_value(shell.handle_rpc("sync.status", json!({})).unwrap()).unwrap();
    assert_eq!(sync.state, SyncStateKind::Conflict);
    assert_eq!(sync.conflict_count, 1);

    // Properties set & delete round-trip through YAML frontmatter.
    let props: PagePropertiesResult = serde_json::from_value(
        shell
            .handle_rpc(
                "page.setProperty",
                json!({ "pageId": "Notatka.md", "key": "status", "value": "gotowe" }),
            )
            .unwrap(),
    )
    .unwrap();
    assert!(
        props
            .properties
            .iter()
            .any(|p| p.key == "autor" && p.value == "Jan")
    );
    assert!(
        props
            .properties
            .iter()
            .any(|p| p.key == "status" && p.value == "gotowe")
    );

    let props_after: PagePropertiesResult = serde_json::from_value(
        shell
            .handle_rpc(
                "page.deleteProperty",
                json!({ "pageId": "Notatka.md", "key": "autor" }),
            )
            .unwrap(),
    )
    .unwrap();
    assert!(props_after.properties.iter().all(|p| p.key != "autor"));
    assert!(props_after.properties.iter().any(|p| p.key == "status"));

    // Extensions list contains all 4 built-ins plus discovered user Luau extension page.
    let exts: ExtensionsListResult =
        serde_json::from_value(shell.handle_rpc("extensions.list", json!({})).unwrap()).unwrap();
    assert!(exts.extensions.iter().any(|e| e.id == "silownia"));
    assert!(exts.extensions.iter().any(|e| e.id == "asystent"));
    assert!(exts.extensions.iter().any(|e| e.id == "nawyki"));
    assert!(exts.extensions.iter().any(|e| e.id == "fiszki"));
    assert!(
        exts.extensions
            .iter()
            .any(|e| e.id == "page:MojaWtyczka.md" && !e.built_in && !e.trusted && !e.enabled)
    );

    // Create two backups at the same FixedClock timestamp -> second gets +1s name, both valid ZIPs!
    let b1: BackupsCreateResult =
        serde_json::from_value(shell.handle_rpc("backups.create", json!({})).unwrap()).unwrap();
    let b2: BackupsCreateResult =
        serde_json::from_value(shell.handle_rpc("backups.create", json!({})).unwrap()).unwrap();
    assert!(b1.created && b2.created);
    assert_ne!(
        b1.backup.as_ref().unwrap().name,
        b2.backup.as_ref().unwrap().name
    );

    let list: BackupsListResult =
        serde_json::from_value(shell.handle_rpc("backups.list", json!({})).unwrap()).unwrap();
    assert_eq!(list.backups.len(), 2);
    assert!(list.backups.iter().all(|b| b.complete && b.size_bytes > 0));

    // Single-page export plan via io.exportPlan.
    let page_plan: IoExportPlanResult = serde_json::from_value(
        shell
            .handle_rpc(
                "io.exportPlan",
                json!({ "format": "html-single", "scope": "page", "pageId": "Notatka.md" }),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(page_plan.file_count, 1);
    assert_eq!(page_plan.preview_path, "Notatka.html");

    // Command palette `new-page` creates a page and emits a Navigate event.
    let _ = shell.drain_events();
    let run: CommandRunResult = serde_json::from_value(
        shell
            .handle_rpc(
                "commands.run",
                json!({ "commandId": "new-page", "argument": "Nowy Szkic" }),
            )
            .unwrap(),
    )
    .unwrap();
    assert!(run.ok);
    assert_eq!(
        run.navigate.as_ref().and_then(|n| n.page_id.as_deref()),
        Some("Nowy Szkic.md")
    );
    let search: SearchQueryResult = serde_json::from_value(
        shell
            .handle_rpc("search.query", json!({ "query": "zolwiu" }))
            .unwrap(),
    )
    .unwrap();
    assert!(search.results.iter().any(|r| r.page_id == "Notatka.md"));
}

#[test]
fn special_folder_wasm_plugin_note_executes_live_on_memfs_shell() {
    let wasm_path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../brulion-wasm-plugins/tests/fixtures/example_hello.wasm");
    let wasm_bytes = std::fs::read(&wasm_path).expect("example_hello.wasm fixture");
    let note_md = brulion_wasm_plugins::pack_wasm_plugin_note(
        &wasm_bytes,
        &brulion_wasm_plugins::PackPluginOptions {
            title: "Hello".into(),
            description: "Browser WASM test plugin".into(),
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
    fs.write_file("/vault/Witaj.md", b"# Witaj\n- Tre\xc5\x9b\xc4\x87\n", None);
    fs.write_file("/vault/Plugins/Hello.md", note_md.as_bytes(), None);

    let mut shell = AppShell::new(
        Arc::new(fs),
        make_clock(),
        ShellConfig {
            platform: PlatformKind::Web,
            language: UiLanguage::En,
            vault_path: Some("/vault".to_string()),
            ..ShellConfig::default()
        },
    );

    let exts: ExtensionsListResult =
        serde_json::from_value(shell.handle_rpc("extensions.list", json!({})).unwrap()).unwrap();
    let wasm_ext = exts
        .extensions
        .iter()
        .find(|e| e.id == "wasm:Plugins/Hello.md")
        .expect("special-folder WASM plugin note must be listed");
    assert!(!wasm_ext.built_in);
    assert!(!wasm_ext.enabled);
    assert!(
        wasm_ext.commands.is_empty(),
        "unapproved/disabled WASM plugin must not be instantiated during extensions.list, got {:?}",
        wasm_ext.commands
    );

    // Disabled by default -> refused cleanly.
    let blocked: brulion_app_shell::ExtensionsRunCommandResult = serde_json::from_value(
        shell
            .handle_rpc(
                "extensions.runCommand",
                json!({ "extensionId": "wasm:Plugins/Hello.md", "commandId": "hello" }),
            )
            .unwrap(),
    )
    .unwrap();
    assert!(!blocked.ok);

    // Enabling without approving must still refuse execution until the plugin hash is approved.
    let _ = shell
        .handle_rpc(
            "extensions.toggle",
            json!({ "id": "wasm:Plugins/Hello.md", "enabled": true }),
        )
        .unwrap();
    let unapproved: brulion_app_shell::ExtensionsRunCommandResult = serde_json::from_value(
        shell
            .handle_rpc(
                "extensions.runCommand",
                json!({ "extensionId": "wasm:Plugins/Hello.md", "commandId": "hello" }),
            )
            .unwrap(),
    )
    .unwrap();
    assert!(
        !unapproved.ok,
        "unapproved WASM plugin must not execute before explicit approval"
    );

    // Approve the current plugin version and execute `hello` live inside wasmi on MemFs!
    let approved: brulion_app_shell::ExtensionApproveVersionResult = serde_json::from_value(
        shell
            .handle_rpc(
                "extensions.approveVersion",
                json!({ "id": "wasm:Plugins/Hello.md", "expectedHash": "" }),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(approved.outcome, "ok");

    let exts_after_approval: ExtensionsListResult =
        serde_json::from_value(shell.handle_rpc("extensions.list", json!({})).unwrap()).unwrap();
    let approved_ext = exts_after_approval
        .extensions
        .iter()
        .find(|e| e.id == "wasm:Plugins/Hello.md")
        .expect("approved WASM plugin must remain listed");
    assert!(
        approved_ext.commands.iter().any(|c| c.id == "hello"),
        "expected manifest command `hello` after approval in {:?}",
        approved_ext.commands
    );

    let ran: brulion_app_shell::ExtensionsRunCommandResult = serde_json::from_value(
        shell
            .handle_rpc(
                "extensions.runCommand",
                json!({ "extensionId": "wasm:Plugins/Hello.md", "commandId": "hello" }),
            )
            .unwrap(),
    )
    .unwrap();
    assert!(ran.ok, "unexpected failure: {}", ran.message);
    assert!(
        ran.message.contains("Hello from WASM!"),
        "expected live WASM output, got: {}",
        ran.message
    );
}

#[test]
fn vault_switch_and_create_clear_notifications_day_context_and_next_alarm() {
    let fs = MemFs::new();
    fs.mkdir_p("/vault-seeded");
    fs.write_file(
        "/vault-seeded/journals/2026-12-07.md",
        concat!(
            "- [ ] Explore outliner shortcuts 📅 2026-12-07 ⏰! 2026-12-07 18:00\n",
            "- [ ] Review roadmap 📅 2026-12-07\n",
        )
        .as_bytes(),
        None,
    );

    let mut shell = AppShell::new(
        Arc::new(fs.clone()),
        make_clock(),
        ShellConfig {
            platform: PlatformKind::Web,
            language: UiLanguage::Pl,
            vault_path: Some("/vault-seeded".to_string()),
            ..ShellConfig::default()
        },
    );

    // Record a runtime notification (e.g. from backup/extension) and open an extra tab in vault 1.
    shell.record_runtime_notification(
        "notif-runtime-vault1".to_string(),
        brulion_app_shell::NotificationKind::System,
        "Seeded vault notice".to_string(),
        "Should not leak to new empty vault".to_string(),
        Some("journals/2026-12-07.md".to_string()),
    );
    let _ = shell
        .handle_rpc(
            "tabs.open",
            json!({
                "target": { "destination": "page", "pageId": "journals/2026-12-07.md" },
                "activate": true
            }),
        )
        .unwrap();

    // Sanity check: seeded vault has notifications, dayContext, nextAlarm, and 2 tabs.
    let before_notifs: NotificationsListResult =
        serde_json::from_value(shell.handle_rpc("notifications.list", json!({})).unwrap()).unwrap();
    assert!(before_notifs.unread_count >= 2);

    let before_ctx: JournalDayContextResult = serde_json::from_value(
        shell
            .handle_rpc("journal.dayContext", json!({ "date": "2026-12-07" }))
            .unwrap(),
    )
    .unwrap();
    assert!(!before_ctx.day_plan.is_empty());
    assert_eq!(before_ctx.day_tasks.len(), 2);

    let before_journal: JournalListResult =
        serde_json::from_value(shell.handle_rpc("journal.list", json!({})).unwrap()).unwrap();
    assert_eq!(
        before_journal
            .today_summary
            .next_alarm
            .as_ref()
            .map(|r| r.time.as_str()),
        Some("18:00")
    );

    let before_tabs: TabsState =
        serde_json::from_value(shell.handle_rpc("tabs.state", json!({})).unwrap()).unwrap();
    assert_eq!(before_tabs.tabs.len(), 2);

    // Create and switch to a brand-new empty notebook with Polish diacritics.
    let _ = shell
        .handle_rpc(
            "vault.create",
            json!({
                "name": "Pusty Brulion ąćęłńóśźż",
                "path": "/vault-empty"
            }),
        )
        .unwrap();

    // Notifications, journal.dayContext, todaySummary.nextAlarm, calendar.range, and tabs must be clean.
    let after_notifs: NotificationsListResult =
        serde_json::from_value(shell.handle_rpc("notifications.list", json!({})).unwrap()).unwrap();
    assert!(
        after_notifs.items.is_empty(),
        "expected empty notifications in new empty vault, got: {:?}",
        after_notifs.items
    );
    assert_eq!(after_notifs.unread_count, 0);

    let after_ctx: JournalDayContextResult = serde_json::from_value(
        shell
            .handle_rpc("journal.dayContext", json!({ "date": "2026-12-07" }))
            .unwrap(),
    )
    .unwrap();
    assert!(after_ctx.day_plan.is_empty());
    assert!(after_ctx.day_tasks.is_empty());
    assert!(after_ctx.missed_reminders.is_empty());
    assert!(after_ctx.year_ago.is_empty());

    let after_journal: JournalListResult =
        serde_json::from_value(shell.handle_rpc("journal.list", json!({})).unwrap()).unwrap();
    assert!(after_journal.today_summary.next_alarm.is_none());

    let after_cal: CalendarRangeResult = serde_json::from_value(
        shell
            .handle_rpc(
                "calendar.range",
                json!({ "start": "2026-12-01", "end": "2026-12-31" }),
            )
            .unwrap(),
    )
    .unwrap();
    assert!(after_cal.items.is_empty());

    let after_tabs: TabsState =
        serde_json::from_value(shell.handle_rpc("tabs.state", json!({})).unwrap()).unwrap();
    assert_eq!(after_tabs.tabs.len(), 1);
}

#[test]
fn adding_task_and_nearer_reminder_updates_calendar_and_next_alarm() {
    // Thursday, 2026-12-10 11:42:00 UTC
    let dt = jiff::civil::date(2026, 12, 10).at(11, 42, 0, 0);
    let clock = Arc::new(FixedClock::new(dt, 1_796_902_920_000));

    let fs = MemFs::new();
    fs.mkdir_p("/vault");
    fs.write_file(
        "/vault/journals/2026-12-10.md",
        "- [ ] Explore outliner shortcuts 📅 2026-12-10 ⏰! 2026-12-10 18:00\n".as_bytes(),
        None,
    );

    let mut shell = AppShell::new(
        Arc::new(fs.clone()),
        clock,
        ShellConfig {
            platform: PlatformKind::Web,
            language: UiLanguage::Pl,
            vault_path: Some("/vault".to_string()),
            ..ShellConfig::default()
        },
    );

    // Initially the 18:00 alarm is the only upcoming notification.
    let initial_journal: JournalListResult =
        serde_json::from_value(shell.handle_rpc("journal.list", json!({})).unwrap()).unwrap();
    let initial_alarm = initial_journal
        .today_summary
        .next_alarm
        .expect("expected initial 18:00 alarm");
    assert_eq!(initial_alarm.time, "18:00");
    assert!(initial_alarm.is_alarm);

    // 1. Add a task due today with Polish diacritics (as Tasks view does).
    let _ = shell
        .handle_rpc(
            "tasks.add",
            json!({
                "text": "Przygotować raport kwartalny ąćęłńóśźż",
                "due": "today"
            }),
        )
        .unwrap();

    // 2. Add a nearer regular Reminder (⏰, alarm=false) at 12:00 (18 min away vs 18:00 alarm).
    let _ = shell
        .handle_rpc(
            "tasks.add",
            json!({
                "text": "Zadzwonić do klienta ąćęłńóśźż",
                "due": "2026-12-10",
                "reminder": "2026-12-10 12:00",
                "alarm": false,
                "journalDate": "2026-12-10"
            }),
        )
        .unwrap();

    // Both the due-today task and the 12:00 reminder appear in calendar.range.
    let cal: CalendarRangeResult = serde_json::from_value(
        shell
            .handle_rpc(
                "calendar.range",
                json!({ "start": "2026-12-01", "end": "2026-12-31" }),
            )
            .unwrap(),
    )
    .unwrap();
    assert!(
        cal.items.iter().any(|item| {
            item.date == "2026-12-10"
                && item.kind == CalendarItemKind::Task
                && item
                    .title
                    .contains("Przygotować raport kwartalny ąćęłńóśźż")
        }),
        "expected due-today task in calendar.range, got: {:?}",
        cal.items
    );
    assert!(
        cal.items.iter().any(|item| {
            item.date == "2026-12-10"
                && item.kind == CalendarItemKind::Reminder
                && item.time.as_deref() == Some("12:00")
                && item.title.contains("Zadzwonić do klienta ąćęłńóśźż")
        }),
        "expected 12:00 reminder in calendar.range, got: {:?}",
        cal.items
    );

    // todaySummary.nextAlarm must update to the nearer 12:00 reminder instead of staying stuck at 18:00.
    let updated_journal: JournalListResult =
        serde_json::from_value(shell.handle_rpc("journal.list", json!({})).unwrap()).unwrap();
    let next_alarm = updated_journal
        .today_summary
        .next_alarm
        .expect("expected nearer 12:00 reminder as nextAlarm");
    assert_eq!(next_alarm.time, "12:00");
    assert!(!next_alarm.is_alarm);
    assert!(next_alarm.title.contains("Zadzwonić do klienta ąćęłńóśźż"));
    assert_eq!(next_alarm.countdown, "za 18 min");

    // Tie-breaker: an alarm at the exact same 12:00 timestamp takes precedence over a plain reminder.
    let _ = shell
        .handle_rpc(
            "tasks.add",
            json!({
                "text": "Pilny alarm ąćęłńóśźż",
                "due": "2026-12-10",
                "reminder": "2026-12-10 12:00",
                "alarm": true,
                "journalDate": "2026-12-10"
            }),
        )
        .unwrap();
    let tied_journal: JournalListResult =
        serde_json::from_value(shell.handle_rpc("journal.list", json!({})).unwrap()).unwrap();
    let tied_alarm = tied_journal
        .today_summary
        .next_alarm
        .expect("expected 12:00 alarm on timestamp tie");
    assert_eq!(tied_alarm.time, "12:00");
    assert!(tied_alarm.is_alarm);
    assert!(tied_alarm.title.contains("Pilny alarm ąćęłńóśźż"));
}

#[test]
fn folder_create_and_page_move_update_tree_rewrite_links_and_preserve_favorites_and_tabs() {
    let fs = MemFs::new();
    fs.mkdir_p("/vault");
    // Hidden/system and attachments directories must not appear as empty page folders in tree.list.
    fs.mkdir_p("/vault/assets");
    fs.mkdir_p("/vault/.hidden-dir");
    fs.mkdir_p("/vault/.trash");
    fs.write_file(
        "/vault/Stare/Plan.md",
        "- Treść planu w starym folderze\n".as_bytes(),
        None,
    );
    fs.write_file(
        "/vault/Indeks.md",
        "- Zobacz [[Stare/Plan]] po przeniesieniu\n".as_bytes(),
        None,
    );

    let mut shell = AppShell::new(
        Arc::new(fs.clone()),
        make_clock(),
        ShellConfig {
            platform: PlatformKind::Web,
            language: UiLanguage::Pl,
            vault_path: Some("/vault".to_string()),
            ..ShellConfig::default()
        },
    );

    // Path traversal and hidden folder names must be rejected.
    assert!(
        shell
            .handle_rpc("folder.create", json!({ "name": "../escape" }))
            .is_err()
    );
    assert!(
        shell
            .handle_rpc("folder.create", json!({ "name": "/absolute" }))
            .is_err()
    );
    assert!(
        shell
            .handle_rpc("folder.create", json!({ "name": ".secret" }))
            .is_err()
    );
    assert!(
        shell
            .handle_rpc(
                "folder.create",
                json!({ "name": "child", "parentFolderId": "../escape" })
            )
            .is_err()
    );

    let _ = shell.drain_events();

    // 1. Create a folder with Polish diacritics; verify VaultChanged(Pages) and empty-folder tree listing.
    let created: FolderCreateResult = serde_json::from_value(
        shell
            .handle_rpc("folder.create", json!({ "name": "Projekty ąćęłńóśźż" }))
            .unwrap(),
    )
    .unwrap();
    assert_eq!(created.folder_id, "Projekty ąćęłńóśźż");
    assert_eq!(created.folder_name, "Projekty ąćęłńóśźż");
    assert_eq!(created.path, "Projekty ąćęłńóśźż");

    let events = shell.drain_events();
    assert!(events.iter().any(|e| matches!(
        e,
        ShellEvent::VaultChanged {
            reason: VaultChangeReason::Pages,
            ..
        }
    )));

    // Nested folder via parentFolderId (including `folder:` prefix).
    let nested: FolderCreateResult = serde_json::from_value(
        shell
            .handle_rpc(
                "folder.create",
                json!({
                    "name": "2026",
                    "parentFolderId": "folder:Projekty ąćęłńóśźż"
                }),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(nested.path, "Projekty ąćęłńóśźż/2026");

    let tree_before_move: TreeListResult =
        serde_json::from_value(shell.handle_rpc("tree.list", json!({})).unwrap()).unwrap();
    assert!(
        tree_before_move
            .folders
            .iter()
            .any(|f| f.id == "Projekty ąćęłńóśźż" && f.page_count == 0),
        "empty user folder must appear in tree.list, got: {:?}",
        tree_before_move
            .folders
            .iter()
            .map(|f| &f.id)
            .collect::<Vec<_>>()
    );
    assert!(
        tree_before_move
            .folders
            .iter()
            .any(|f| f.id == "Projekty ąćęłńóśźż/2026" && f.page_count == 0)
    );
    assert!(
        !tree_before_move
            .folders
            .iter()
            .any(|f| f.id == "assets" || f.id == ".hidden-dir" || f.id == ".trash"),
        "attachments and hidden/trash folders must not appear in tree.list"
    );

    // Favorite and open tab for `Stare/Plan.md` before moving it.
    let _ = shell
        .handle_rpc("page.toggleFavorite", json!({ "pageId": "Stare/Plan.md" }))
        .unwrap();
    let _ = shell
        .handle_rpc(
            "tabs.open",
            json!({
                "target": { "destination": "page", "pageId": "Stare/Plan.md" },
                "activate": true
            }),
        )
        .unwrap();
    let _ = shell.drain_events();

    // 2. Move `Stare/Plan.md` into `Projekty ąćęłńóśźż`.
    let moved: PageDetail = serde_json::from_value(
        shell
            .handle_rpc(
                "page.move",
                json!({
                    "pageId": "Stare/Plan.md",
                    "folderId": created.folder_id
                }),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(moved.id, "Projekty ąćęłńóśźż/Plan.md");
    assert_eq!(moved.folder_id, "Projekty ąćęłńóśźż");
    assert_eq!(moved.folder_name, "Projekty ąćęłńóśźż");
    assert!(moved.favorite);

    let move_events = shell.drain_events();
    assert!(move_events.iter().any(|e| matches!(
        e,
        ShellEvent::VaultChanged {
            reason: VaultChangeReason::Pages,
            ..
        }
    )));

    // Indeks.md wiki-link was rewritten to point to the moved path.
    let index_page: PageDetail = serde_json::from_value(
        shell
            .handle_rpc("page.read", json!({ "pageId": "Indeks.md" }))
            .unwrap(),
    )
    .unwrap();
    assert!(
        index_page.content.contains("[[Projekty ąćęłńóśźż/Plan]]"),
        "expected rewritten wiki-link in Indeks.md, got: {}",
        index_page.content
    );

    // tree.list reflects the moved page inside `Projekty ąćęłńóśźż` and preserves favorite.
    let tree_after_move: TreeListResult =
        serde_json::from_value(shell.handle_rpc("tree.list", json!({})).unwrap()).unwrap();
    let target_folder = tree_after_move
        .folders
        .iter()
        .find(|f| f.id == "Projekty ąćęłńóśźż")
        .expect("target folder must exist in tree.list");
    assert_eq!(target_folder.page_count, 1);
    assert_eq!(target_folder.pages[0].id, "Projekty ąćęłńóśźż/Plan.md");
    assert!(
        tree_after_move
            .favorites
            .iter()
            .any(|p| p.id == "Projekty ąćęłńóśźż/Plan.md")
    );

    // Open tab was retargeted to the moved page ID.
    let tabs: TabsState =
        serde_json::from_value(shell.handle_rpc("tabs.state", json!({})).unwrap()).unwrap();
    assert!(
        tabs.tabs
            .iter()
            .any(|t| t.target.page_id.as_deref() == Some("Projekty ąćęłńóśźż/Plan.md"))
    );

    // Moving back to vault root using `folder-pages` alias works and keeps favorite.
    let moved_root: PageDetail = serde_json::from_value(
        shell
            .handle_rpc(
                "page.move",
                json!({
                    "pageId": "Projekty ąćęłńóśźż/Plan.md",
                    "folderId": "folder-pages"
                }),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(moved_root.id, "Plan.md");
    assert_eq!(moved_root.folder_id, "pages");
    assert!(moved_root.favorite);
}

#[test]
fn commands_list_aligns_ctrl_t_to_new_tab_and_exposes_folder_and_move_commands() {
    let fs = MemFs::new();
    fs.mkdir_p("/vault");
    let mut shell = AppShell::new(
        Arc::new(fs),
        make_clock(),
        ShellConfig {
            platform: PlatformKind::Web,
            language: UiLanguage::En,
            vault_path: Some("/vault".to_string()),
            ..ShellConfig::default()
        },
    );

    let list: CommandsListResult =
        serde_json::from_value(shell.handle_rpc("commands.list", json!({})).unwrap()).unwrap();

    let go_tasks = list
        .commands
        .iter()
        .find(|c| c.id == "go-tasks")
        .expect("go-tasks command missing");
    assert_eq!(
        go_tasks.shortcut, None,
        "go-tasks must not claim Ctrl+T shortcut"
    );

    let new_tab = list
        .commands
        .iter()
        .find(|c| c.id == "new-tab")
        .expect("new-tab command missing");
    assert_eq!(new_tab.shortcut.as_deref(), Some("Ctrl+T"));

    let new_folder = list
        .commands
        .iter()
        .find(|c| c.id == "new-folder")
        .expect("new-folder command missing");
    assert_eq!(new_folder.title, "New folder");

    let move_page = list
        .commands
        .iter()
        .find(|c| c.id == "move-page")
        .expect("move-page command missing");
    assert_eq!(move_page.title, "Move page to folder…");

    // Running new-tab opens a second tab on the shell.
    let run_tab: CommandRunResult = serde_json::from_value(
        shell
            .handle_rpc("commands.run", json!({ "commandId": "new-tab" }))
            .unwrap(),
    )
    .unwrap();
    assert!(run_tab.ok);
    let tabs: TabsState =
        serde_json::from_value(shell.handle_rpc("tabs.state", json!({})).unwrap()).unwrap();
    assert!(tabs.tabs.len() >= 2);
}

#[test]
fn page_follow_link_opens_the_linked_note_or_creates_an_empty_one() {
    let fs = MemFs::new();
    fs.mkdir_p("/vault");
    fs.write_file(
        "/vault/Projekty/Dom.md",
        "- Remont łazienki\n".as_bytes(),
        None,
    );
    fs.write_file(
        "/vault/Ludzie/Jan Kowalski.md",
        "---\naliases: [Janek]\n---\n- Telefon\n".as_bytes(),
        None,
    );
    fs.write_file(
        "/vault/Indeks.md",
        "- [[Dom]] [[Janek]] [[Żółw zielony]] [[Projekty/Kuchnia]] [[2026-12-24]] [[skan.pdf]]\n"
            .as_bytes(),
        None,
    );
    let mut shell = AppShell::new(
        Arc::new(fs.clone()),
        make_clock(),
        ShellConfig {
            platform: PlatformKind::Web,
            language: UiLanguage::Pl,
            vault_path: Some("/vault".to_string()),
            ..ShellConfig::default()
        },
    );
    let _ = shell.drain_events();
    fn follow(
        shell: &mut AppShell,
        target: &str,
    ) -> Result<serde_json::Value, brulion_app_shell::RpcError> {
        shell.handle_rpc(
            "page.followLink",
            json!({ "target": target, "fromPageId": "Indeks.md" }),
        )
    }

    // An existing note by base name (with a heading and display text): opened, nothing written.
    let dom: PageFollowLinkResult =
        serde_json::from_value(follow(&mut shell, "Dom#Łazienka|dom").unwrap()).unwrap();
    assert_eq!(dom.page_id, "Projekty/Dom.md");
    assert_eq!(dom.title, "Dom");
    assert!(!dom.created);
    // By a frontmatter alias, which the web tree does not know.
    let janek: PageFollowLinkResult =
        serde_json::from_value(follow(&mut shell, "Janek").unwrap()).unwrap();
    assert_eq!(janek.page_id, "Ludzie/Jan Kowalski.md");
    assert!(!janek.created);
    assert!(shell.drain_events().is_empty());

    // A note that does not exist: an empty page in newPagesFolder (the root here).
    let turtle: PageFollowLinkResult =
        serde_json::from_value(follow(&mut shell, "Żółw zielony").unwrap()).unwrap();
    assert_eq!(turtle.page_id, "Żółw zielony.md");
    assert_eq!(turtle.title, "Żółw zielony");
    assert!(turtle.created);
    let text = String::from_utf8(fs.file("/vault/Żółw zielony.md").expect("page created")).unwrap();
    assert!(!text.contains("Żółw"), "the new page is empty: {text:?}");
    let events = shell.drain_events();
    assert!(events.iter().any(|e| matches!(
        e,
        ShellEvent::VaultChanged {
            reason: VaultChangeReason::Pages,
            ..
        }
    )));
    let read: PageDetail = serde_json::from_value(
        shell
            .handle_rpc("page.read", json!({ "pageId": "Żółw zielony.md" }))
            .unwrap(),
    )
    .unwrap();
    assert!(read.blocks.iter().all(|b| b.text.trim().is_empty()));
    // Following it again opens the same page: no "Żółw zielony 2".
    let again: PageFollowLinkResult =
        serde_json::from_value(follow(&mut shell, "żółw ZIELONY").unwrap()).unwrap();
    assert_eq!(again.page_id, "Żółw zielony.md");
    assert!(!again.created);
    assert_eq!(fs.files_below("/vault").len(), 4);

    // A path keeps its folders, spelled as the vault spells them.
    let kitchen: PageFollowLinkResult =
        serde_json::from_value(follow(&mut shell, "projekty/Kuchnia").unwrap()).unwrap();
    assert_eq!(kitchen.page_id, "Projekty/Kuchnia.md");
    assert!(kitchen.created);
    let tree: TreeListResult =
        serde_json::from_value(shell.handle_rpc("tree.list", json!({})).unwrap()).unwrap();
    assert!(
        tree.folders
            .iter()
            .flat_map(|f| f.pages.iter())
            .any(|p| p.id == "Projekty/Kuchnia.md")
    );

    // A date opens that day's journal page and makes nothing: a day's note is written by the
    // first change there, not by looking at the day (tests/unwritten_days.rs).
    let _ = shell.drain_events();
    let day: PageFollowLinkResult =
        serde_json::from_value(follow(&mut shell, "2026-12-24").unwrap()).unwrap();
    assert_eq!(day.page_id, "journals/2026-12-24.md");
    assert!(!day.created);
    assert!(fs.file("/vault/journals/2026-12-24.md").is_none());
    assert!(shell.drain_events().is_empty());

    // A missing attachment never becomes a page; a same-page heading names no page.
    let before = fs.files_below("/vault").len();
    assert_eq!(
        follow(&mut shell, "skan.pdf").unwrap_err().code,
        "not_found"
    );
    assert!(follow(&mut shell, "#Nagłówek").is_err());
    assert!(follow(&mut shell, "  ").is_err());
    assert_eq!(fs.files_below("/vault").len(), before);
    assert!(fs.file("/vault/skan.pdf.md").is_none());
}

#[test]
fn vault_refresh_reloads_synced_agent_threads_without_reopening() {
    let fs = MemFs::new();
    fs.mkdir_p("/vault");
    let mut shell = AppShell::new(
        Arc::new(fs.clone()),
        make_clock(),
        ShellConfig {
            platform: PlatformKind::Android,
            language: UiLanguage::Pl,
            vault_path: Some("/vault".to_string()),
            ..ShellConfig::default()
        },
    );

    let initial: brulion_app_shell::AgentsListResult =
        serde_json::from_value(shell.handle_rpc("agents.list", json!({})).unwrap()).unwrap();
    assert!(initial.threads.is_empty());

    // Simulate a desktop-authored thread arriving in `.brulion/chats/` via sync.
    fs.mkdir_p("/vault/.brulion/chats");
    let synced_thread = json!({
        "id": "thread-desktop-1",
        "title": "Refaktoryzacja żółwia",
        "project": "brulion",
        "branch": "brulion/refaktor",
        "model": "Claude Opus",
        "mode": "build",
        "state": "idle",
        "updatedAgo": "14:20",
        "changedFilesCount": 2,
        "messages": [
            {
                "id": "m1",
                "role": "user",
                "text": "Sprawdź testy ąćęłńóśźż",
                "timestamp": "14:19"
            },
            {
                "id": "m2",
                "role": "assistant",
                "text": "Gotowe — wszystkie przechodzą.",
                "timestamp": "14:20"
            }
        ],
        "updatedAtMs": 1_796_902_920_000_i64
    });
    fs.write_file(
        "/vault/.brulion/chats/thread-desktop-1.json",
        synced_thread.to_string().as_bytes(),
        None,
    );

    // Same-vault refresh (as triggered by watcher / sync via `open_vault` on the active root)
    // must merge the new thread immediately without closing/reopening the vault.
    let _ = shell
        .handle_rpc("vault.open", json!({ "path": "/vault" }))
        .unwrap();
    let after_sync: brulion_app_shell::AgentsListResult =
        serde_json::from_value(shell.handle_rpc("agents.list", json!({})).unwrap()).unwrap();
    assert_eq!(after_sync.threads.len(), 1);
    assert_eq!(after_sync.threads[0].id, "thread-desktop-1");
    assert_eq!(after_sync.threads[0].title, "Refaktoryzacja żółwia");
    assert_eq!(after_sync.threads[0].messages.len(), 2);

    // And `.brulion/chats/*.json` must NOT leak into pages/tree.
    let tree: TreeListResult =
        serde_json::from_value(shell.handle_rpc("tree.list", json!({})).unwrap()).unwrap();
    assert!(
        !tree
            .folders
            .iter()
            .any(|f| f.id.contains(".brulion") || f.id.contains("chats")),
        "chat thread folder must stay out of page tree"
    );
}

/// The desktop app starts its VM only for code that has something to do there: a plugin that does
/// nothing but react is told apart, once it is approved.
#[test]
fn an_approved_plugin_tells_what_it_reacts_to() {
    let note_md = brulion_wasm_plugins::pack_wasm_plugin_note(
        include_bytes!("../../brulion-wasm-plugins/tests/fixtures/listener.wasm"),
        &brulion_wasm_plugins::PackPluginOptions {
            title: "Słuchacz".into(),
            ..Default::default()
        },
    )
    .expect("pack wasm plugin note");
    let fs = MemFs::new();
    fs.mkdir_p("/vault/Wtyczki");
    fs.write_file("/vault/Wtyczki/Słuchacz.md", note_md.as_bytes(), None);
    let mut shell = AppShell::new(
        Arc::new(fs),
        make_clock(),
        ShellConfig {
            platform: PlatformKind::Web,
            language: UiLanguage::Pl,
            vault_path: Some("/vault".to_string()),
            ..ShellConfig::default()
        },
    );
    let id = "wasm:Wtyczki/Słuchacz.md";
    let reactions = |shell: &mut AppShell| {
        let list: ExtensionsListResult =
            serde_json::from_value(shell.handle_rpc("extensions.list", json!({})).unwrap())
                .unwrap();
        list.extensions
            .into_iter()
            .find(|e| e.id == id)
            .expect("the plugin is listed")
            .reactions
    };
    shell
        .handle_rpc("extensions.toggle", json!({ "id": id, "enabled": true }))
        .unwrap();
    assert!(
        reactions(&mut shell).is_empty(),
        "its code has not run to say"
    );
    shell
        .handle_rpc(
            "extensions.approveVersion",
            json!({ "id": id, "expectedHash": "" }),
        )
        .unwrap();
    assert_eq!(reactions(&mut shell), ["task", "save"]);
}

#[test]
fn folder_crud_polish_names_link_rewriting_guards_mdenc_and_trash() {
    let fs = MemFs::new();
    let root = "/vault";
    let ciphertext = "BRULION-ENC-V1-OPAQUE-CIPHERTEXT-DO-NOT-TOUCH\n";
    fs.write_file(
        &format!("{root}/Projekty/Żółw/Plan.md"),
        "# Plan\n\nSzczegóły projektu.\n".as_bytes(),
        None,
    );
    fs.write_file(
        &format!("{root}/Projekty/Żółw/Tajny.mdenc"),
        ciphertext.as_bytes(),
        None,
    );
    fs.write_file(
        &format!("{root}/Projekty/Żółw/Pod/Notatka.md"),
        "# Notatka\n".as_bytes(),
        None,
    );
    fs.write_file(
        &format!("{root}/Projekty/Inny/Keep.md"),
        "# Inny\n".as_bytes(),
        None,
    );
    fs.write_file(
        &format!("{root}/Projekty/inny_case/A.md"),
        "# A\n".as_bytes(),
        None,
    );
    fs.write_file(
        &format!("{root}/Index.md"),
        "# Index\n\nZobacz [[Projekty/Żółw/Plan]] oraz [[Projekty/Żółw/Pod/Notatka]].\n".as_bytes(),
        None,
    );
    fs.write_file(
        &format!("{root}/Board.canvas"),
        r#"{"nodes":[{"id":"n1","type":"file","file":"Projekty/Żółw/Plan.md","x":0,"y":0,"width":200,"height":100}],"edges":[]}"#
            .as_bytes(),
        None,
    );
    fs.write_file(
        &format!("{root}/Projekty.base"),
        "filters:\n  and:\n    - file.inFolder(\"Projekty/Żółw\")\n".as_bytes(),
        None,
    );
    fs.write_file(&format!("{root}/.git/config"), b"[core]\n", None);
    fs.write_file(&format!("{root}/.trash/old.md"), b"# Old\n", None);
    fs.write_file(&format!("{root}/.brulion/config.json"), b"{}", None);

    let mut shell = AppShell::new(
        Arc::new(fs.clone()),
        make_clock(),
        ShellConfig {
            platform: PlatformKind::Linux,
            language: UiLanguage::Pl,
            ..ShellConfig::default()
        },
    );
    shell
        .handle_rpc("vault.open", json!({ "path": root }))
        .unwrap();

    // Protected source directories MUST be refused with invalid_params (not not_found) for
    // rename, move, and delete.
    for protected in [
        "",
        "root",
        "pages",
        "folder-pages",
        ".brulion",
        ".brulion/sub",
        ".git",
        ".git/hooks",
        ".trash",
        ".trash/old",
        ".hidden",
        "../escape",
    ] {
        for (method, params) in [
            (
                "folder.rename",
                json!({ "folderId": protected, "name": "Nowy" }),
            ),
            (
                "folder.move",
                json!({ "folderId": protected, "targetFolderId": "Archiwum" }),
            ),
            ("folder.delete", json!({ "folderId": protected })),
        ] {
            let err = shell.handle_rpc(method, params).expect_err(&format!(
                "{method} must refuse protected source '{protected}'"
            ));
            assert_eq!(
                err.code, "invalid_params",
                "{method}('{protected}') returned wrong code: {:?}",
                err
            );
            if protected.starts_with('.') && !protected.contains("..") {
                assert!(
                    err.message.contains("protected directory"),
                    "{method}('{protected}') must explicitly reject protected directory, got: {}",
                    err.message
                );
            }
        }
    }

    // Protected target directories and cycles MUST be refused for folder.move.
    for bad_target in [".brulion", ".git", ".trash", ".secret", "../escape"] {
        assert!(
            shell
                .handle_rpc(
                    "folder.move",
                    json!({ "folderId": "Projekty/Żółw", "targetFolderId": bad_target })
                )
                .is_err(),
            "folder.move must refuse protected target '{bad_target}'"
        );
    }
    assert!(
        shell
            .handle_rpc(
                "folder.move",
                json!({ "folderId": "Projekty/Żółw", "targetFolderId": "Projekty/Żółw" })
            )
            .is_err(),
        "self-move cycle must be rejected"
    );
    assert!(
        shell
            .handle_rpc(
                "folder.move",
                json!({ "folderId": "Projekty/Żółw", "targetFolderId": "Projekty/Żółw/Pod" })
            )
            .is_err(),
        "descendant cycle must be rejected"
    );

    // Path separators and leading dot in rename MUST be rejected.
    assert!(
        shell
            .handle_rpc(
                "folder.rename",
                json!({ "folderId": "Projekty/Żółw", "name": "A/B" })
            )
            .is_err()
    );
    assert!(
        shell
            .handle_rpc(
                "folder.rename",
                json!({ "folderId": "Projekty/Żółw", "name": ".ukryty" })
            )
            .is_err()
    );

    // Case collision with sibling folder MUST be rejected.
    assert!(
        shell
            .handle_rpc(
                "folder.rename",
                json!({ "folderId": "Projekty/inny_case", "name": "INNY" })
            )
            .is_err(),
        "case collision must be rejected"
    );

    // Rename Projekty/Żółw -> Projekty/Łódź; verify wikilink, .canvas, .base rewrite & .mdenc untouched.
    let renamed: FolderRelocateResult = serde_json::from_value(
        shell
            .handle_rpc(
                "folder.rename",
                json!({ "folderId": "Projekty/Żółw", "name": "Łódź" }),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(renamed.old_path, "Projekty/Żółw");
    assert_eq!(renamed.path, "Projekty/Łódź");
    assert_eq!(renamed.folder_id, "Projekty/Łódź");

    let index_text = String::from_utf8(
        fs.read(&format!("{root}/Index.md"), 1 << 20)
            .unwrap()
            .unwrap(),
    )
    .unwrap();
    assert!(
        index_text.contains("Projekty/Łódź/Plan"),
        "wikilink must follow rename: {index_text}"
    );
    let canvas_text = String::from_utf8(
        fs.read(&format!("{root}/Board.canvas"), 1 << 20)
            .unwrap()
            .unwrap(),
    )
    .unwrap();
    assert!(
        canvas_text.contains("Projekty/Łódź/Plan.md"),
        ".canvas reference must follow rename: {canvas_text}"
    );
    let base_text = String::from_utf8(
        fs.read(&format!("{root}/Projekty.base"), 1 << 20)
            .unwrap()
            .unwrap(),
    )
    .unwrap();
    assert!(
        base_text.contains("Projekty/Łódź"),
        ".base filter must follow rename: {base_text}"
    );
    let enc_bytes = fs
        .read(&format!("{root}/Projekty/Łódź/Tajny.mdenc"), 1 << 20)
        .unwrap()
        .unwrap();
    assert_eq!(
        enc_bytes,
        ciphertext.as_bytes(),
        "encrypted .mdenc bytes must remain untouched"
    );

    // Move Projekty/Łódź -> vault root (folder-pages).
    let moved: FolderRelocateResult = serde_json::from_value(
        shell
            .handle_rpc(
                "folder.move",
                json!({ "folderId": "Projekty/Łódź", "targetFolderId": "folder-pages" }),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(moved.old_path, "Projekty/Łódź");
    assert_eq!(moved.path, "Łódź");
    let enc_after_move = fs
        .read(&format!("{root}/Łódź/Tajny.mdenc"), 1 << 20)
        .unwrap()
        .unwrap();
    assert_eq!(enc_after_move, ciphertext.as_bytes());
    let index_after_move = String::from_utf8(
        fs.read(&format!("{root}/Index.md"), 1 << 20)
            .unwrap()
            .unwrap(),
    )
    .unwrap();
    assert!(
        index_after_move.contains("Łódź/Plan"),
        "wikilink must follow move: {index_after_move}"
    );

    // Delete moves to .trash/ (never permanently wipes).
    let deleted: FolderDeleteResult = serde_json::from_value(
        shell
            .handle_rpc("folder.delete", json!({ "folderId": "Łódź" }))
            .unwrap(),
    )
    .unwrap();
    assert!(deleted.deleted);
    assert!(
        deleted.trash_path.starts_with(".trash/"),
        "delete must move folder into .trash/, got {}",
        deleted.trash_path
    );
    assert!(fs.metadata(&format!("{root}/Łódź/Plan.md")).is_none());
    assert!(
        fs.read_dir(&format!("{root}/.trash"))
            .unwrap()
            .iter()
            .any(|name| name.contains("Łódź")),
        "deleted folder must be preserved in .trash/"
    );

    // App Lock refuses folder mutations.
    shell
        .handle_rpc("lock.configure", json!({ "pin": "1234", "enabled": true }))
        .unwrap();
    shell.handle_rpc("lock.lock", json!({})).unwrap();
    assert!(
        shell
            .handle_rpc(
                "folder.rename",
                json!({ "folderId": "Projekty/Inny", "name": "Blocked" })
            )
            .is_err()
    );
    assert!(
        shell
            .handle_rpc(
                "folder.move",
                json!({ "folderId": "Projekty/Inny", "targetFolderId": "folder-pages" })
            )
            .is_err()
    );
    assert!(
        shell
            .handle_rpc("folder.delete", json!({ "folderId": "Projekty/Inny" }))
            .is_err()
    );
}

#[test]
fn tree_list_all_file_types_and_save_attachment_into_folder() {
    let fs = MemFs::new();
    let root = "/vault";
    fs.write_file(&format!("{root}/Projekty/Notatka.md"), b"# Notatka\n", None);
    fs.write_file(&format!("{root}/Projekty/Tablica.canvas"), b"{}", None);
    fs.write_file(&format!("{root}/Projekty/Baza.base"), b"views: []\n", None);
    fs.write_file(&format!("{root}/Projekty/Spec.pdf"), b"%PDF-1.4\n", None);
    fs.write_file(
        &format!("{root}/Projekty/Rysunek.excalidraw.md"),
        b"# Drawing\n",
        None,
    );
    fs.write_file(&format!("{root}/assets/logo.png"), b"\x89PNG", None);
    fs.write_file(&format!("{root}/.brulion/secret.json"), b"{}", None);
    fs.write_file(
        &format!("{root}/.git/HEAD"),
        b"ref: refs/heads/main\n",
        None,
    );
    fs.write_file(&format!("{root}/.trash/old.pdf"), b"%PDF-1.4\n", None);
    fs.write_file(&format!("{root}/.hidden/file.pdf"), b"%PDF-1.4\n", None);

    let mut shell = AppShell::new(
        Arc::new(fs.clone()),
        make_clock(),
        ShellConfig {
            platform: PlatformKind::Linux,
            language: UiLanguage::Pl,
            ..ShellConfig::default()
        },
    );
    shell
        .handle_rpc("vault.open", json!({ "path": root }))
        .unwrap();

    // Default showAllFileTypes = false hides non-note files.
    let tree_default: TreeListResult =
        serde_json::from_value(shell.handle_rpc("tree.list", json!({})).unwrap()).unwrap();
    let all_ids_default: Vec<&str> = tree_default
        .folders
        .iter()
        .flat_map(|f| f.pages.iter().map(|p| p.id.as_str()))
        .collect();
    assert!(all_ids_default.contains(&"Projekty/Notatka.md"));
    assert!(!all_ids_default.contains(&"Projekty/Tablica.canvas"));
    assert!(!all_ids_default.contains(&"Projekty/Baza.base"));
    assert!(!all_ids_default.contains(&"Projekty/Spec.pdf"));
    assert!(!all_ids_default.contains(&"assets/logo.png"));

    // Enable device-local showAllFileTypes = true.
    shell
        .handle_rpc(
            "settings.set",
            json!({ "patch": { "showAllFileTypes": true } }),
        )
        .unwrap();
    let tree_all: TreeListResult =
        serde_json::from_value(shell.handle_rpc("tree.list", json!({})).unwrap()).unwrap();
    let find_item = |id: &str| {
        tree_all
            .folders
            .iter()
            .flat_map(|f| f.pages.iter())
            .find(|p| p.id == id)
    };
    assert_eq!(
        find_item("Projekty/Tablica.canvas").and_then(|p| p.file_kind),
        Some(TreeFileKind::Canvas)
    );
    assert_eq!(
        find_item("Projekty/Baza.base").and_then(|p| p.file_kind),
        Some(TreeFileKind::Base)
    );
    assert_eq!(
        find_item("Projekty/Spec.pdf").and_then(|p| p.file_kind),
        Some(TreeFileKind::Pdf)
    );
    assert_eq!(
        find_item("Projekty/Rysunek.excalidraw.md").and_then(|p| p.file_kind),
        Some(TreeFileKind::Excalidraw)
    );
    assert_eq!(
        find_item("assets/logo.png").and_then(|p| p.file_kind),
        Some(TreeFileKind::Attachment)
    );
    // Ignored/hidden files MUST remain hidden even when showAllFileTypes is enabled.
    assert!(find_item(".brulion/secret.json").is_none());
    assert!(find_item(".git/HEAD").is_none());
    assert!(find_item(".trash/old.pdf").is_none());
    assert!(find_item(".hidden/file.pdf").is_none());

    // Dropping an OS file onto a folder uses page.saveAttachment with folderId.
    let saved = shell
        .handle_rpc(
            "page.saveAttachment",
            json!({
                "filename": "Załącznik.txt",
                "base64Data": "aGVsbG8=",
                "folderId": "Projekty"
            }),
        )
        .unwrap();
    assert_eq!(saved["path"], "Projekty/Załącznik.txt");
    assert_eq!(
        fs.read(&format!("{root}/Projekty/Załącznik.txt"), 1 << 20)
            .unwrap()
            .unwrap(),
        b"hello"
    );

    // Dropping into protected folder MUST be rejected.
    assert!(
        shell
            .handle_rpc(
                "page.saveAttachment",
                json!({
                    "filename": "evil.txt",
                    "base64Data": "aGVsbG8=",
                    "folderId": ".git"
                }),
            )
            .is_err()
    );
    assert!(
        shell
            .handle_rpc(
                "page.saveAttachment",
                json!({
                    "filename": "evil.txt",
                    "base64Data": "aGVsbG8=",
                    "folderId": ".trash"
                }),
            )
            .is_err()
    );
}
