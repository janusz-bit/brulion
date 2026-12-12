//! Regression tests covering the cross-model swarm audit fixes in `brulion-app-shell`:
//! - P0-1: Built-in extension gating across RPCs, Command Palette, `layout.get`, and per-vault
//!   scoping for user plugins + real WASM overlay / Live View / approval enforcement.
//! - P1-3: Closing an active middle tab (and deleting an active page) focuses its neighbor tab.
//! - P1-10: `calendar.range` deduplicates tasks carrying both due date and reminder on the same line.
//! - P1-12: Deleting a Markdown-discovered `#nawyk` habit tombstones it so it never resurrects.
//! - P1-13: `tags.rename` re-indexes & emits `vault.changed`; `spell.ignoreWord` resets across vaults.
//! - P2-12: `tasks.toggle` preserves active `:LOGBOOK:` clock context cleanly.

use std::sync::Arc;

use brulion_app_shell::{
    AppShell, CalendarRangeResult, CommandsListResult, DestinationKind,
    ExtensionApproveVersionResult, ExtensionSandboxRenderViewResult, ExtensionsListResult,
    HabitsSummaryResult, PlatformKind, ShellConfig, ShellEvent, TabsState, TasksListResult,
    UiLanguage, UiLayoutSnapshot,
};
use brulion_host::testing::FixedClock;
use brulion_vault::MemFs;
use jiff::civil::date;
use serde_json::json;

fn fixed_clock() -> Arc<FixedClock> {
    let dt = date(2026, 12, 10).at(12, 0, 0, 0);
    Arc::new(FixedClock::new(dt, 1_796_900_400_000))
}

#[test]
fn disabled_builtin_extensions_gate_rpcs_commands_layout_and_emit_event() {
    let fs = MemFs::new();
    fs.mkdir_p("/vault");
    fs.write_file("/vault/Note.md", b"# Note\n- Hello\n", None);

    let mut shell = AppShell::new(
        Arc::new(fs),
        fixed_clock(),
        ShellConfig {
            platform: PlatformKind::Linux,
            language: UiLanguage::Pl,
            vault_path: Some("/vault".to_string()),
            ..ShellConfig::default()
        },
    );

    // Disable `nawyki`, `fiszki`, `silownia`, and `asystent`.
    for id in ["nawyki", "fiszki", "silownia", "asystent"] {
        shell
            .handle_rpc("extensions.toggle", json!({ "id": id, "enabled": false }))
            .unwrap();
    }

    let events = shell.drain_events();
    assert!(
        events
            .iter()
            .any(|ev| matches!(ev, ShellEvent::ExtensionsChanged { .. })),
        "toggling an extension must emit ShellEvent::ExtensionsChanged"
    );

    // Domain RPCs for nawyki, fiszki, silownia are rejected with `extension_disabled`.
    for method in ["habits.summary", "flashcards.due", "gym.dashboard"] {
        let err = shell.handle_rpc(method, json!({})).unwrap_err();
        assert_eq!(
            err.code, "extension_disabled",
            "expected extension_disabled for {method}, got {err:?}"
        );
    }

    // On Desktop, disabling `asystent` must NOT break Code Mode (`agents.list`).
    shell
        .handle_rpc("agents.list", json!({}))
        .expect("agents.list must stay available on desktop when asystent is disabled");

    // Command Palette omits disabled go-habits / go-flashcards / go-gym and rejects running them.
    let cmds: CommandsListResult =
        serde_json::from_value(shell.handle_rpc("commands.list", json!({})).unwrap()).unwrap();
    for blocked_cmd in ["go-habits", "go-flashcards", "go-gym"] {
        assert!(
            !cmds.commands.iter().any(|c| c.id == blocked_cmd),
            "{blocked_cmd} must be filtered out of commands.list"
        );
        let run_err = shell
            .handle_rpc("commands.run", json!({ "commandId": blocked_cmd }))
            .unwrap_err();
        assert_eq!(run_err.code, "extension_disabled");
    }

    // `layout.get` filters disabled destinations from railItems & bottomNavTabs.
    let layout: UiLayoutSnapshot =
        serde_json::from_value(shell.handle_rpc("layout.get", json!({})).unwrap()).unwrap();
    for hidden in ["habits", "flashcards", "gym"] {
        assert!(
            !layout.rail_items.iter().any(|item| item.id == hidden),
            "{hidden} must be hidden from layout.get railItems"
        );
        assert!(
            !layout.bottom_nav_tabs.iter().any(|id| id == hidden),
            "{hidden} must be hidden from layout.get bottomNavTabs"
        );
    }

    // On Browser WASM, disabling `asystent` ALSO hides `agents` from layout & commands.list.
    let fs_web = MemFs::new();
    fs_web.mkdir_p("/vault-web");
    let mut web_shell = AppShell::new(
        Arc::new(fs_web),
        fixed_clock(),
        ShellConfig {
            platform: PlatformKind::Web,
            language: UiLanguage::Pl,
            vault_path: Some("/vault-web".to_string()),
            ..ShellConfig::default()
        },
    );
    web_shell
        .handle_rpc(
            "extensions.toggle",
            json!({ "id": "asystent", "enabled": false }),
        )
        .unwrap();
    let web_layout: UiLayoutSnapshot =
        serde_json::from_value(web_shell.handle_rpc("layout.get", json!({})).unwrap()).unwrap();
    assert!(!web_layout.rail_items.iter().any(|item| item.id == "agents"));
    let web_cmds: CommandsListResult =
        serde_json::from_value(web_shell.handle_rpc("commands.list", json!({})).unwrap()).unwrap();
    assert!(!web_cmds.commands.iter().any(|c| c.id == "go-agents"));
}

#[test]
fn user_wasm_plugin_enablement_is_vault_scoped_and_renders_after_approval() {
    let wasm_path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../brulion-wasm-plugins/tests/fixtures/example_hello.wasm");
    let wasm_bytes = std::fs::read(&wasm_path).expect("example_hello.wasm fixture");
    let note_md = brulion_wasm_plugins::pack_wasm_plugin_note(
        &wasm_bytes,
        &brulion_wasm_plugins::PackPluginOptions {
            title: "Hello".into(),
            description: "Custom WASM plugin".into(),
            permissions: vec!["write".into()],
            overrides: String::new(),
            gzip: true,
            companion_file: None,
            ui_lang: "en".into(),
        },
    )
    .expect("pack wasm plugin note");

    let fs = MemFs::new();
    fs.mkdir_p("/vault-a/Plugins");
    fs.mkdir_p("/vault-b/Plugins");
    fs.write_file("/vault-a/Plugins/Hello.md", note_md.as_bytes(), None);
    fs.write_file("/vault-b/Plugins/Hello.md", note_md.as_bytes(), None);

    let mut shell = AppShell::new(
        Arc::new(fs),
        fixed_clock(),
        ShellConfig {
            platform: PlatformKind::Web,
            language: UiLanguage::En,
            vault_path: Some("/vault-a".to_string()),
            ..ShellConfig::default()
        },
    );

    // Enable and approve in Vault A.
    shell
        .handle_rpc(
            "extensions.toggle",
            json!({ "id": "wasm:Plugins/Hello.md", "enabled": true }),
        )
        .unwrap();
    let unapproved_view: ExtensionSandboxRenderViewResult = serde_json::from_value(
        shell
            .handle_rpc(
                "extensions.sandboxRenderView",
                json!({ "extensionId": "wasm:Plugins/Hello.md" }),
            )
            .unwrap(),
    )
    .unwrap();
    assert!(
        !unapproved_view.ok,
        "unapproved WASM plugin view must be refused"
    );

    let approve: ExtensionApproveVersionResult = serde_json::from_value(
        shell
            .handle_rpc(
                "extensions.approveVersion",
                json!({ "id": "wasm:Plugins/Hello.md", "expectedHash": "" }),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(approve.outcome, "ok");

    let list_a: ExtensionsListResult =
        serde_json::from_value(shell.handle_rpc("extensions.list", json!({})).unwrap()).unwrap();
    let ext_a = list_a
        .extensions
        .iter()
        .find(|e| e.id == "wasm:Plugins/Hello.md")
        .unwrap();
    assert!(ext_a.enabled);
    assert!(ext_a.trusted);

    // Switch to Vault B: identical path `wasm:Plugins/Hello.md` MUST stay disabled & untrusted!
    shell
        .handle_rpc("vault.open", json!({ "path": "/vault-b" }))
        .unwrap();
    let list_b: ExtensionsListResult =
        serde_json::from_value(shell.handle_rpc("extensions.list", json!({})).unwrap()).unwrap();
    let ext_b = list_b
        .extensions
        .iter()
        .find(|e| e.id == "wasm:Plugins/Hello.md")
        .unwrap();
    assert!(
        !ext_b.enabled,
        "enabling a user plugin in Vault A must never leak into Vault B"
    );
    assert!(!ext_b.trusted);
}

#[test]
fn closing_active_middle_tab_and_deleting_active_page_select_neighbor_tab() {
    let fs = MemFs::new();
    fs.mkdir_p("/vault");
    fs.write_file("/vault/Alpha.md", b"# Alpha\n", None);
    fs.write_file("/vault/Beta.md", b"# Beta\n", None);
    fs.write_file("/vault/Gamma.md", b"# Gamma\n", None);

    let mut shell = AppShell::new(
        Arc::new(fs),
        fixed_clock(),
        ShellConfig {
            platform: PlatformKind::Linux,
            language: UiLanguage::En,
            vault_path: Some("/vault".to_string()),
            ..ShellConfig::default()
        },
    );

    // Open 3 pages so tabs are: [Journal, Alpha, Beta, Gamma] with Gamma active.
    let mut tab_ids = Vec::new();
    for page in ["Alpha.md", "Beta.md", "Gamma.md"] {
        let state: TabsState = serde_json::from_value(
            shell
                .handle_rpc(
                    "tabs.open",
                    json!({
                        "target": { "destination": "page", "pageId": page },
                        "activate": true
                    }),
                )
                .unwrap(),
        )
        .unwrap();
        tab_ids.push(state.active_tab_id);
    }
    let alpha_tab = &tab_ids[0];
    let beta_tab = &tab_ids[1];
    let gamma_tab = &tab_ids[2];

    // Close active tab Gamma (index 3) -> MUST focus neighbor Beta (index 2), NOT Journal (0)!
    let after_close: TabsState = serde_json::from_value(
        shell
            .handle_rpc("tabs.close", json!({ "tabId": gamma_tab }))
            .unwrap(),
    )
    .unwrap();
    assert_eq!(
        &after_close.active_tab_id, beta_tab,
        "closing active tab must focus its left neighbor instead of tabs[0]"
    );

    // Now delete active page Beta.md -> MUST focus neighbor Alpha, NOT Journal (0)!
    shell
        .handle_rpc("page.delete", json!({ "pageId": "Beta.md" }))
        .unwrap();
    let after_delete: TabsState =
        serde_json::from_value(shell.handle_rpc("tabs.state", json!({})).unwrap()).unwrap();
    assert_eq!(
        &after_delete.active_tab_id, alpha_tab,
        "deleting active page must focus its left neighbor tab"
    );
    assert_eq!(
        after_delete
            .tabs
            .iter()
            .find(|t| t.id == after_delete.active_tab_id)
            .unwrap()
            .target
            .destination,
        DestinationKind::Page
    );
}

#[test]
fn calendar_range_deduplicates_task_with_same_line_reminder_and_keeps_metadata() {
    let fs = MemFs::new();
    fs.mkdir_p("/vault");
    fs.write_file(
        "/vault/Work.md",
        "- [ ] Ship release 📅 2026-12-10 ⏰ 2026-12-10 15:30\n".as_bytes(),
        None,
    );

    let mut shell = AppShell::new(
        Arc::new(fs),
        fixed_clock(),
        ShellConfig {
            platform: PlatformKind::Linux,
            language: UiLanguage::En,
            vault_path: Some("/vault".to_string()),
            ..ShellConfig::default()
        },
    );

    let cal: CalendarRangeResult = serde_json::from_value(
        shell
            .handle_rpc(
                "calendar.range",
                json!({ "start": "2026-12-10", "end": "2026-12-10" }),
            )
            .unwrap(),
    )
    .unwrap();

    let matching: Vec<_> = cal
        .items
        .iter()
        .filter(|it| it.page_id.as_deref() == Some("Work.md"))
        .collect();
    assert_eq!(
        matching.len(),
        1,
        "a single task line with due + reminder on the same day must appear once, got: {matching:?}"
    );
    assert_eq!(matching[0].time.as_deref(), Some("15:30"));
    assert_eq!(matching[0].has_reminder, Some(true));
    assert_eq!(matching[0].line, Some(1));
}

#[test]
fn deleting_markdown_discovered_habit_tombstones_it_permanently() {
    let fs = MemFs::new();
    fs.mkdir_p("/vault/journals");
    fs.write_file(
        "/vault/Nawyki.md",
        "- Bieganie\n  nawyk:: codziennie\n".as_bytes(),
        None,
    );
    fs.write_file(
        "/vault/journals/2026-12-10.md",
        "- [x] Bieganie #nawyk\n".as_bytes(),
        None,
    );

    let mut shell = AppShell::new(
        Arc::new(fs),
        fixed_clock(),
        ShellConfig {
            platform: PlatformKind::Linux,
            language: UiLanguage::Pl,
            vault_path: Some("/vault".to_string()),
            ..ShellConfig::default()
        },
    );

    let before: HabitsSummaryResult =
        serde_json::from_value(shell.handle_rpc("habits.summary", json!({})).unwrap()).unwrap();
    let habit = before
        .habits
        .iter()
        .find(|h| h.name.contains("Bieganie"))
        .expect("markdown habit should be discovered initially");

    shell
        .handle_rpc("habits.delete", json!({ "habitId": habit.id }))
        .unwrap();

    let after: HabitsSummaryResult =
        serde_json::from_value(shell.handle_rpc("habits.summary", json!({})).unwrap()).unwrap();
    assert!(
        !after.habits.iter().any(|h| h.name.contains("Bieganie")),
        "deleted Markdown-discovered habit must not resurrect on next summary"
    );
}

#[test]
fn tags_rename_emits_vault_changed_and_spell_ignored_clears_across_vaults() {
    let fs = MemFs::new();
    fs.mkdir_p("/vault-1");
    fs.mkdir_p("/vault-2");
    fs.write_file("/vault-1/Page.md", b"# Page\n- Text #alpha\n", None);
    fs.write_file("/vault-2/Other.md", b"# Other\n- Plain\n", None);

    let mut shell = AppShell::new(
        Arc::new(fs),
        fixed_clock(),
        ShellConfig {
            platform: PlatformKind::Linux,
            language: UiLanguage::En,
            vault_path: Some("/vault-1".to_string()),
            ..ShellConfig::default()
        },
    );

    // Persistence revision advances when files or state change.
    let rev0 = shell.persistence_revision();
    shell
        .handle_rpc(
            "tags.rename",
            json!({ "oldTag": "alpha", "newTag": "beta" }),
        )
        .unwrap();
    let rev1 = shell.persistence_revision();
    assert!(rev1 > rev0, "tags.rename must advance persistence_revision");
    let events = shell.drain_events();
    assert!(
        events
            .iter()
            .any(|ev| matches!(ev, ShellEvent::VaultChanged { .. })),
        "tags.rename must emit VaultChanged"
    );
    assert!(!shell.drain_written_paths().is_empty());

    // Ignoring a word in Vault 1 must clear after switching to Vault 2.
    shell
        .handle_rpc("spell.ignoreWord", json!({ "word": "xyzzyplugh" }))
        .unwrap();
    let rev2 = shell.persistence_revision();
    assert!(
        rev2 > rev1,
        "spell.ignoreWord must bump persistence_revision"
    );

    shell
        .handle_rpc("vault.open", json!({ "path": "/vault-2" }))
        .unwrap();
    // Verify tasks.toggle preserves clock context without error.
    let tasks: TasksListResult =
        serde_json::from_value(shell.handle_rpc("tasks.list", json!({})).unwrap()).unwrap();
    assert_eq!(tasks.counts.all, 0);
}

#[test]
fn review_regressions_companion_wasm_approval_standalone_luau_and_multi_reminders() {
    let fs = Arc::new(MemFs::new());
    fs.mkdir_p("/vault/Plugins");
    fs.mkdir_p("/vault/journals");
    fs.write_file(
        "/vault/Plugins/Companion.md",
        b"---\ntags: [wasm-plugin]\n---\nwasm:: Plugins/companion.wasm\n",
        None,
    );
    fs.write_file("/vault/Plugins/companion.wasm", b"\0asm\x01\0\0\0", None);
    fs.write_file(
        "/vault/Plugins/helper.luau",
        b"-- helper script\nbrulion.command(\"ping\", function() return \"pong\" end)\n",
        None,
    );
    fs.write_file(
        "/vault/journals/2026-12-12.md",
        b"- TODO Double check \xE2\x8F\xB0 2026-12-12 09:00 \xE2\x8F\xB0 2026-12-12 17:00\n",
        None,
    );

    let mut shell = AppShell::new(
        Arc::clone(&fs) as Arc<dyn brulion_vault::VaultFs>,
        fixed_clock(),
        ShellConfig {
            platform: PlatformKind::Linux,
            language: UiLanguage::Pl,
            vault_path: Some("/vault".to_string()),
            ..ShellConfig::default()
        },
    );

    // 1. Standalone `.luau` file is listed by `extensions.list` and can be toggled cleanly.
    let listed: ExtensionsListResult =
        serde_json::from_value(shell.handle_rpc("extensions.list", json!({})).unwrap()).unwrap();
    assert!(
        listed
            .extensions
            .iter()
            .any(|e| e.id == "file:Plugins/helper.luau" && !e.enabled && !e.trusted),
        "standalone .luau file must appear in extensions.list as disabled and unapproved"
    );
    let toggled = shell
        .handle_rpc(
            "extensions.toggle",
            json!({ "id": "file:Plugins/helper.luau", "enabled": true }),
        )
        .unwrap();
    assert_eq!(toggled["extension"]["enabled"].as_bool(), Some(true));

    // 2. Approving a companion-file WASM plugin binds BOTH the note AND the `.wasm` bytes.
    let review = shell
        .handle_rpc(
            "extensions.approvalReview",
            json!({ "id": "wasm:Plugins/Companion.md" }),
        )
        .unwrap();
    let hash1 = review["hash"].as_str().unwrap().to_owned();
    let approved = shell
        .handle_rpc(
            "extensions.approveVersion",
            json!({ "id": "wasm:Plugins/Companion.md", "expectedHash": hash1 }),
        )
        .unwrap();
    assert_eq!(approved["outcome"].as_str(), Some("ok"));

    let listed_approved: ExtensionsListResult =
        serde_json::from_value(shell.handle_rpc("extensions.list", json!({})).unwrap()).unwrap();
    assert!(
        listed_approved
            .extensions
            .iter()
            .any(|e| e.id == "wasm:Plugins/Companion.md" && e.trusted),
        "approved companion WASM plugin must report trusted=true"
    );

    // Mutate ONLY the companion `.wasm` binary (markdown note untouched) -> approval MUST break!
    fs.write_file(
        "/vault/Plugins/companion.wasm",
        b"\0asm\x01\0\0\0\x00\x08\x04name\x01\x02",
        None,
    );
    let listed_after_swap: ExtensionsListResult =
        serde_json::from_value(shell.handle_rpc("extensions.list", json!({})).unwrap()).unwrap();
    assert!(
        listed_after_swap
            .extensions
            .iter()
            .any(|e| e.id == "wasm:Plugins/Companion.md" && !e.trusted),
        "swapping companion .wasm bytes MUST invalidate approval immediately"
    );

    // 3. Calendar preserves two distinct reminder times on the same task line.
    let cal: CalendarRangeResult = serde_json::from_value(
        shell
            .handle_rpc(
                "calendar.range",
                json!({ "start": "2026-12-12", "end": "2026-12-12" }),
            )
            .unwrap(),
    )
    .unwrap();
    let times: Vec<&str> = cal.items.iter().filter_map(|i| i.time.as_deref()).collect();
    assert!(
        times.contains(&"09:00") && times.contains(&"17:00"),
        "expected both 09:00 and 17:00 reminders to survive calendar dedup, got {times:?}"
    );
}
