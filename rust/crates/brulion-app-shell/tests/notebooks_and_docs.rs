//! Integration tests for notebook lifecycle (`vault.create`, `vault.open`, `vault.delete`)
//! and the embedded offline Brulion Documentation notebook (`vault.openDocs`) across `en`/`pl`/`de`.

use std::sync::Arc;

use brulion_app_shell::{
    AgentMode, AgentsListResult, AppShell, CommandsListResult, PageDetail, PlatformKind,
    ShellConfig, ShellEvent, TreeListResult, UiLanguage, VaultChangeReason, VaultDeleteResult,
    VaultDocsResult, VaultStatus, embedded_guide_pages,
};
use brulion_host::Clock;
use brulion_vault::{MemFs, VaultFs};
use jiff::civil::{DateTime, date, time};
use jiff::tz::TimeZone;
use serde_json::json;

struct FixedClock(DateTime);

impl Clock for FixedClock {
    fn now_local(&self) -> DateTime {
        self.0
    }

    fn now_utc_ms(&self) -> i64 {
        1_796_644_800_000
    }

    fn monotonic_ms(&self) -> u64 {
        42_000
    }
}

fn new_shell(fs: &MemFs, language: UiLanguage) -> AppShell {
    fs.mkdir_p("/vaults/main");
    fs.write_file(
        "/vaults/main/Notatka.md",
        "- Pierwsza notatka z polskimi znakami: ąćęłńóśźż\n".as_bytes(),
        None,
    );
    let clock: Arc<dyn Clock> = Arc::new(FixedClock(DateTime::from_parts(
        date(2026, 12, 8),
        time(14, 0, 0, 0),
    )));
    AppShell::new(
        Arc::new(fs.clone()),
        clock,
        ShellConfig {
            platform: PlatformKind::Linux,
            language,
            vault_path: Some("/vaults/main".to_string()),
            docs_base_dir: Some("/app-data".to_string()),
            time_zone: TimeZone::UTC,
            ..ShellConfig::default()
        },
    )
}

#[test]
fn embedded_guides_unpack_all_three_languages_with_diacritics() {
    for (lang, welcome, needle) in [
        (UiLanguage::Pl, "Spis treści.md", "Dokumentacja Brulionu"),
        (UiLanguage::En, "Contents.md", "Brulion Documentation"),
        (UiLanguage::De, "Inhalt.md", "Brulion-Dokumentation"),
    ] {
        let pages = embedded_guide_pages(lang);
        assert!(
            pages.len() >= 30,
            "{lang:?} should embed full guide (got {})",
            pages.len()
        );
        let toc = pages
            .iter()
            .find(|p| p.path == welcome)
            .unwrap_or_else(|| panic!("missing welcome page {welcome} for {lang:?}"));
        assert!(
            toc.content.contains(needle),
            "{welcome} missing expected heading {needle}"
        );
    }
}

#[test]
fn vault_create_preserves_custom_name_and_delete_supports_list_only_and_disk_removal() {
    let fs = MemFs::new();
    let mut shell = new_shell(&fs, UiLanguage::Pl);

    // Create two extra notebooks with Polish diacritics in their display names.
    let created_work: VaultStatus = serde_json::from_value(
        shell
            .handle_rpc(
                "vault.create",
                json!({ "name": "Praca i źródła", "path": "/vaults/praca" }),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(created_work.name, "Praca i źródła");
    assert_eq!(created_work.path, "/vaults/praca");
    assert_eq!(created_work.recent_vaults.len(), 2);

    fs.write_file("/vaults/praca/Plan.md", b"- Zadanie robocze\n", None);

    let created_hobby: VaultStatus = serde_json::from_value(
        shell
            .handle_rpc(
                "vault.create",
                json!({ "name": "Książki", "path": "/vaults/ksiazki" }),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(created_hobby.name, "Książki");
    assert_eq!(created_hobby.recent_vaults.len(), 3);

    // Reopening /vaults/praca by path preserves its custom display name.
    let reopened: VaultStatus = serde_json::from_value(
        shell
            .handle_rpc("vault.open", json!({ "path": "/vaults/praca" }))
            .unwrap(),
    )
    .unwrap();
    assert_eq!(reopened.name, "Praca i źródła");

    // 1) Remove non-active vault from list ONLY (deleteFiles: false) — directory must stay intact.
    let removed_list: VaultDeleteResult = serde_json::from_value(
        shell
            .handle_rpc(
                "vault.delete",
                json!({ "path": "/vaults/ksiazki", "deleteFiles": false }),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(removed_list.deleted_path, "/vaults/ksiazki");
    assert!(!removed_list.files_deleted);
    assert!(removed_list.status.open);
    assert_eq!(removed_list.status.path, "/vaults/praca");
    assert_eq!(removed_list.status.recent_vaults.len(), 2);
    assert!(
        fs.metadata("/vaults/ksiazki").is_some_and(|m| m.is_dir()),
        "list-only removal must keep folder on disk"
    );

    // 2) Permanently delete the currently active vault (/vaults/praca) — folder removed, auto-switches to /vaults/main.
    let deleted_active: VaultDeleteResult = serde_json::from_value(
        shell
            .handle_rpc(
                "vault.delete",
                json!({ "path": "/vaults/praca", "deleteFiles": true }),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(deleted_active.deleted_path, "/vaults/praca");
    assert!(deleted_active.files_deleted);
    assert!(deleted_active.status.open);
    assert_eq!(deleted_active.status.path, "/vaults/main");
    assert_eq!(deleted_active.status.recent_vaults.len(), 1);
    assert!(
        fs.metadata("/vaults/praca").is_none(),
        "deleteFiles: true must remove the notebook directory"
    );

    // 3) Delete the final remaining notebook -> leaves shell cleanly closed (open: false).
    let deleted_last: VaultDeleteResult = serde_json::from_value(
        shell
            .handle_rpc(
                "vault.delete",
                json!({ "path": "/vaults/main", "deleteFiles": true }),
            )
            .unwrap(),
    )
    .unwrap();
    assert!(deleted_last.files_deleted);
    assert!(!deleted_last.status.open);
    assert!(deleted_last.status.path.is_empty());
    assert!(deleted_last.status.recent_vaults.is_empty());
    assert!(fs.metadata("/vaults/main").is_none());
}

#[test]
fn vault_delete_refuses_dangerous_and_unknown_directories() {
    let fs = MemFs::new();
    fs.mkdir_p("/home/alice");
    fs.mkdir_p("/vaults/untracked");
    let mut shell = new_shell(&fs, UiLanguage::En);

    for bad_path in ["/", "/home/alice", "/app-data", "/vaults/untracked"] {
        let err = shell
            .handle_rpc(
                "vault.delete",
                json!({ "path": bad_path, "deleteFiles": true }),
            )
            .unwrap_err();
        assert_eq!(
            err.code, "invalid_params",
            "expected invalid_params for {bad_path}"
        );
    }
    assert!(fs.metadata("/home/alice").is_some());
    assert!(fs.metadata("/vaults/untracked").is_some());
}

#[test]
fn open_docs_vault_seeds_preserves_edits_skips_recent_and_toggles_back() {
    let fs = MemFs::new();
    let mut shell = new_shell(&fs, UiLanguage::Pl);
    let _ = shell.drain_events();

    // Open Polish documentation notebook.
    let docs: VaultDocsResult =
        serde_json::from_value(shell.handle_rpc("vault.openDocs", json!({})).unwrap()).unwrap();
    assert!(docs.is_docs_vault);
    assert_eq!(docs.welcome_page_id.as_deref(), Some("Spis treści.md"));
    assert_eq!(docs.previous_vault_path.as_deref(), Some("/vaults/main"));
    assert_eq!(docs.status.path, "/app-data/Dokumentacja Brulionu");
    assert_eq!(docs.status.name, "Dokumentacja Brulionu");
    assert_eq!(docs.status.is_docs_vault, Some(true));
    assert_eq!(
        docs.status.recent_vaults.len(),
        1,
        "documentation notebook must never be added to recentVaults"
    );
    assert_eq!(docs.status.recent_vaults[0].path, "/vaults/main");

    // Verify tree and welcome page are readable and indexed.
    let tree: TreeListResult =
        serde_json::from_value(shell.handle_rpc("tree.list", json!({})).unwrap()).unwrap();
    assert!(tree.total_pages >= 30);

    let toc: PageDetail = serde_json::from_value(
        shell
            .handle_rpc("page.read", json!({ "pageId": "Spis treści.md" }))
            .unwrap(),
    )
    .unwrap();
    assert!(toc.content.contains("Dokumentacja Brulionu"));

    // Command palette command adapts title when inside documentation.
    let cmds: CommandsListResult =
        serde_json::from_value(shell.handle_rpc("commands.list", json!({})).unwrap()).unwrap();
    let open_docs_cmd = cmds.commands.iter().find(|c| c.id == "open-docs").unwrap();
    assert_eq!(open_docs_cmd.title, "Wróć do mojego notatnika");

    // Deleting the built-in documentation notebook is rejected.
    let del_err = shell
        .handle_rpc(
            "vault.delete",
            json!({ "path": "/app-data/Dokumentacja Brulionu", "deleteFiles": true }),
        )
        .unwrap_err();
    assert_eq!(del_err.code, "invalid_params");

    // Edit one page in the documentation notebook — reopening must preserve the user's edit.
    let custom_content = format!("{}\n\nMoja własna notatka testowa.\n", toc.content);
    shell
        .handle_rpc(
            "page.write",
            json!({ "pageId": "Spis treści.md", "content": custom_content }),
        )
        .unwrap();

    // Toggle back to user's own notebook.
    let back: VaultDocsResult = serde_json::from_value(
        shell
            .handle_rpc("vault.openDocs", json!({ "toggle": true }))
            .unwrap(),
    )
    .unwrap();
    assert!(!back.is_docs_vault);
    assert_eq!(back.status.path, "/vaults/main");
    assert_eq!(back.status.is_docs_vault, None);

    // Reopen Polish documentation -> user edit is preserved!
    shell.handle_rpc("vault.openDocs", json!({})).unwrap();
    let toc_after: PageDetail = serde_json::from_value(
        shell
            .handle_rpc("page.read", json!({ "pageId": "Spis treści.md" }))
            .unwrap(),
    )
    .unwrap();
    assert!(toc_after.content.contains("Moja własna notatka testowa."));

    // Open English documentation explicitly -> separate folder with Contents.md.
    let docs_en: VaultDocsResult = serde_json::from_value(
        shell
            .handle_rpc("vault.openDocs", json!({ "language": "en" }))
            .unwrap(),
    )
    .unwrap();
    assert!(docs_en.is_docs_vault);
    assert_eq!(docs_en.welcome_page_id.as_deref(), Some("Contents.md"));
    assert_eq!(docs_en.status.path, "/app-data/Brulion Documentation");
    assert_eq!(docs_en.previous_vault_path.as_deref(), Some("/vaults/main"));

    // Taking a non-active vault off the list emits VaultChanged(Removed) for WASM persistence.
    let _ = shell.drain_events();
    shell
        .handle_rpc("vault.openDocs", json!({ "toggle": true }))
        .unwrap();
    shell
        .handle_rpc(
            "vault.create",
            json!({ "name": "Temp", "path": "/vaults/temp" }),
        )
        .unwrap();
    let _ = shell.drain_events();
    shell
        .handle_rpc(
            "vault.delete",
            json!({ "path": "/vaults/main", "deleteFiles": false }),
        )
        .unwrap();
    let events = shell.drain_events();
    assert!(events.iter().any(|ev| matches!(
        ev,
        ShellEvent::VaultChanged {
            vault_path,
            reason: VaultChangeReason::Removed
        } if vault_path == "/vaults/main"
    )));
}

/// The windows hear that the open notebook was deleted before the next one is opened: what they keep
/// for it, a draft among it, is for nobody.
#[test]
fn a_deleted_notebook_that_was_open_is_told_before_the_next_one() {
    let fs = MemFs::new();
    let mut shell = new_shell(&fs, UiLanguage::Pl);
    for path in ["/vaults/Żółty", "/vaults/temp"] {
        let create = json!({ "name": "Notatnik", "path": path });
        shell.handle_rpc("vault.create", create).unwrap();
    }
    let _ = shell.drain_events();
    for delete_files in [false, true] {
        let open = shell.active_vault_path().expect("one is open").to_owned();
        let delete = json!({ "path": open, "deleteFiles": delete_files });
        shell.handle_rpc("vault.delete", delete).unwrap();
        let told: Vec<_> = shell
            .drain_events()
            .into_iter()
            .filter_map(|event| match event {
                ShellEvent::VaultChanged { vault_path, reason } => Some((vault_path, reason)),
                _ => None,
            })
            .collect();
        let next = shell.active_vault_path().expect("the next one").to_owned();
        assert_eq!(
            told,
            [
                (open.clone(), VaultChangeReason::Closed),
                (
                    open,
                    if delete_files {
                        VaultChangeReason::Deleted
                    } else {
                        VaultChangeReason::Removed
                    }
                ),
                (next, VaultChangeReason::Opened),
            ]
        );
    }
}

/// The windows forget what they keep for a notebook that is made anew at its path. One "made" in a
/// folder that has notes is that notebook, opened.
#[test]
fn a_notebook_made_where_notes_are_is_opened() {
    let fs = MemFs::new();
    fs.write_file("/vaults/Żółty/Dom.md", "- Zażółć\n".as_bytes(), None);
    fs.mkdir_p("/vaults/pusty");
    let mut shell = new_shell(&fs, UiLanguage::Pl);
    let _ = shell.drain_events();
    for (path, reason) in [
        ("/vaults/Żółty", VaultChangeReason::Opened),
        ("/vaults/pusty", VaultChangeReason::Created),
        ("/vaults/nowy", VaultChangeReason::Created),
        ("/vaults/nowy", VaultChangeReason::Opened),
    ] {
        let create = json!({ "name": "Notatnik", "path": path });
        shell.handle_rpc("vault.create", create).unwrap();
        let told: Vec<_> = shell
            .drain_events()
            .into_iter()
            .filter_map(|event| match event {
                ShellEvent::VaultChanged { vault_path, reason } if vault_path == path => {
                    Some(reason)
                }
                _ => None,
            })
            .collect();
        assert_eq!(told, [reason], "{path}");
    }
}

/// "Create" in the folder of a notebook opens it, with the settings it has.
#[test]
fn a_notebook_made_where_one_is_keeps_its_settings() {
    let config = r#"{"journalsFolder": "dziennik", "journalFileFormat": "dd.MM.yyyy"}"#;
    let fs = MemFs::new();
    fs.write_file(
        "/vaults/Żółty/.brulion/config.json",
        config.as_bytes(),
        None,
    );
    let mut shell = new_shell(&fs, UiLanguage::Pl);
    let create = json!({ "name": "Żółty", "path": "/vaults/Żółty" });
    shell.handle_rpc("vault.create", create).unwrap();
    let kept = fs.file("/vaults/Żółty/.brulion/config.json").unwrap();
    assert_eq!(String::from_utf8(kept).unwrap(), config);
}

/// A window saves what is typed before a `vault` method opens another notebook; nothing asks it to
/// for a command.
#[test]
fn no_command_leaves_the_open_notebook() {
    let fs = MemFs::new();
    let mut shell = new_shell(&fs, UiLanguage::Pl);
    let open_notebook = |shell: &mut AppShell| -> VaultStatus {
        serde_json::from_value(shell.handle_rpc("vault.status", json!({})).unwrap()).unwrap()
    };
    let cmds: CommandsListResult =
        serde_json::from_value(shell.handle_rpc("commands.list", json!({})).unwrap()).unwrap();
    assert!(cmds.commands.iter().any(|c| c.id == "open-docs"));
    for command in cmds.commands {
        let answer = shell.handle_rpc("commands.run", json!({ "commandId": command.id }));
        let status = open_notebook(&mut shell);
        assert_eq!(status.path, "/vaults/main", "{} left it", command.id);
        if command.id == "open-docs" {
            assert_eq!(answer.unwrap_err().code, "refused");
        }
    }
}

#[test]
fn legacy_ai_markdown_conversations_load_and_recent_vault_availability_tracks_disk() {
    let fs = MemFs::new();
    fs.mkdir_p("/vaults/main/AI");
    fs.write_file(
        "/vaults/main/AI/2026-11-28 Plan nauki.md",
        concat!(
            "---\n",
            "zadania: ignoruj\n",
            "partner: Claude\n",
            "project: brulion\n",
            "branch: main\n",
            "---\n\n",
            "- 🧑 Jak zaplanować migrację notatek?\n",
            "  czas:: 2026-11-28 09:15\n",
            "- 🤖 Zacznij od kopii zapasowej i testu synchronizacji.\n",
            "  czas:: 2026-11-28 09:16\n"
        )
        .as_bytes(),
        Some(1_795_857_360_000),
    );
    fs.write_file(
        "/vaults/main/AI/2026-11-20 Archiwalny.md",
        concat!(
            "---\n",
            "zarchiwizowana: tak\n",
            "---\n\n",
            "- 🧑 Stare pytanie\n",
            "- 🤖 Stara odpowiedź\n"
        )
        .as_bytes(),
        Some(1_795_100_000_000),
    );

    let mut shell = new_shell(&fs, UiLanguage::Pl);

    let list: AgentsListResult =
        serde_json::from_value(shell.handle_rpc("agents.list", json!({})).unwrap()).unwrap();
    let imported = list
        .threads
        .iter()
        .find(|t| t.title == "Plan nauki")
        .expect("non-archived legacy AI/*.md conversation must be imported into agents.list");
    assert_eq!(imported.mode, AgentMode::Build);
    assert_eq!(imported.model, "Claude");
    assert_eq!(imported.project, "brulion");
    assert_eq!(imported.branch.as_deref(), Some("main"));
    assert_eq!(imported.messages.len(), 2);
    assert_eq!(imported.messages[0].timestamp, "2026-11-28 09:15");
    assert!(imported.messages[1].text.contains("kopii zapasowej"));
    assert!(
        !list.threads.iter().any(|t| t.title == "Archiwalny"),
        "archived legacy AI/*.md conversations must be skipped"
    );

    // Recent vault availability reflects whether the folder exists on disk.
    shell
        .handle_rpc(
            "vault.create",
            json!({ "name": "Tymczasowy", "path": "/vaults/temp" }),
        )
        .unwrap();
    shell
        .handle_rpc("vault.open", json!({ "path": "/vaults/main" }))
        .unwrap();
    assert!(fs.remove_dir_all("/vaults/temp"));

    let status: VaultStatus =
        serde_json::from_value(shell.handle_rpc("vault.status", json!({})).unwrap()).unwrap();
    let main_entry = status
        .recent_vaults
        .iter()
        .find(|rv| rv.path == "/vaults/main")
        .unwrap();
    let missing_entry = status
        .recent_vaults
        .iter()
        .find(|rv| rv.path == "/vaults/temp")
        .unwrap();
    assert_eq!(main_entry.available, Some(true));
    assert_eq!(missing_entry.available, Some(false));
}
