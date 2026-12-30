//! Native integration tests for `brulion-wasm`'s platform-neutral [`BrowserShell`],
//! [`BrowserClock`], demo notebook seeding, end-to-end JSON-RPC dispatch, `ShellEvent`
//! serialization, and vault snapshot round-trip persistence.

use std::collections::HashSet;
use std::sync::Arc;

use brulion_app_shell::{
    AccentName, AttachmentKind, AttachmentsListResult, BackupsCreateResult, BackupsListResult,
    BootstrapResult, CanvasDocument, CanvasFileChange, CanvasSaveResult, CleanupScanResult,
    CleanupTrashResult, CommentListResult, ConflictsListResult, ConflictsResolveResult,
    DatesParseResult, DrawingImportExcalidrawResult, DrawingListResult, DrawingSaveResult,
    DrawingSceneDto, EditorStateResult, EncryptionDecryptInlineResult,
    EncryptionEncryptInlineResult, EncryptionLockNoteResult, EncryptionNoteTransformResult,
    EncryptionStatusResult, EncryptionUnlockNoteResult, ExtensionsListResult,
    FlashcardReviewResult, FlashcardsDueResult, GraphDataResult, HabitsSummaryResult,
    HabitsToggleResult, HistoryListResult, HistoryReadResult, IoFormatsResult, JournalListResult,
    LockLockResult, LockStatus, LockUnlockResult, NoteMode, NotificationKind,
    NotificationsListResult, NotificationsMarkAllReadResult, OutlineStyle, PageDetail,
    PageQrResult, PageRichBlocksResult, PeriodicListResult, PeriodicOpenResult, PlatformKind,
    RPC_METHODS, ReplaceApplyResult, ReplacePreviewResult, SearchQueryResult, ShellEvent,
    StatsSummaryResult, TagsListResult, TaskMutationResult, TasksListResult,
    TemplateCreatePageResult, TemplateSaveFromPageResult, TemplatesListResult, ThemesApplyResult,
    ThemesListResult, TrashListResult, TrashRestoreResult, TreeListResult, UiLanguage,
    VaultChangeReason, VaultStatus, VimFeedResult, VimResetResult,
};
use brulion_host::Clock;
use brulion_wasm::clock::LiveTime;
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

    // The wall clock set back an hour does not hold the time still; a computer that slept is
    // told by it alone.
    let start = LiveTime {
        utc_ms: 1_796_652_000_000,
        run_ms: 20.0,
    };
    let later = |utc_ms, run_ms| LiveTime { utc_ms, run_ms }.since(start);
    assert_eq!(later(start.utc_ms - 3_600_000, 300_020.0), 300_000);
    assert_eq!(later(start.utc_ms + 3_600_000, 1_020.0), 3_600_000);
    assert_eq!(later(start.utc_ms - 1, f64::NAN), 0);

    assert_eq!(parse_language(None), UiLanguage::Pl);
    assert_eq!(parse_language(Some("pl-PL")), UiLanguage::Pl);
    assert_eq!(parse_language(Some("en-US")), UiLanguage::En);
    assert_eq!(parse_language(Some("de-DE")), UiLanguage::De);
}

#[test]
fn m3_m4_rpc_methods_work_end_to_end_and_catalog_names_each_method_once() {
    let unique_methods: HashSet<&str> = RPC_METHODS.iter().copied().collect();
    assert_eq!(unique_methods.len(), RPC_METHODS.len());
    for method in [
        "folder.create",
        "page.move",
        "vault.delete",
        "vault.openDocs",
        "page.richBlocks",
        "flashcards.due",
        "flashcards.review",
        "flashcards.undo",
        "habits.summary",
        "habits.toggle",
        "canvas.list",
        "canvas.save",
        "canvas.read",
        "bases.list",
        "bases.evaluate",
        "bases.save",
        "properties.list",
        "properties.manage",
        "bookmarks.list",
        "bookmarks.save",
        "page.merge",
        "page.extract",
        "page.createUnique",
        "page.random",
        "page.linkMention",
        "page.saveAttachment",
        "templates.insert",
        "snippets.list",
        "snippets.save",
        "snippets.toggle",
        "snippets.delete",
        "hotkeys.list",
        "hotkeys.set",
        "workspaces.list",
        "workspaces.save",
        "graph.saveConfig",
        "format.convert",
        "tabs.pin",
        "backups.restore",
        "conflicts.list",
        "conflicts.resolve",
        "replace.preview",
        "replace.apply",
        "replace.undo",
        "attachments.list",
        "lock.status",
        "lock.lock",
        "lock.unlock",
        "lock.configure",
        "lock.activity",
        "encryption.status",
        "encryption.unlockNote",
        "encryption.lockNote",
        "encryption.encryptNote",
        "encryption.decryptNotePermanently",
        "encryption.encryptInline",
        "encryption.decryptInline",
        "notifications.list",
        "notifications.markAllRead",
        "trash.list",
        "trash.restore",
        "trash.deletePermanent",
        "trash.empty",
        "history.list",
        "history.read",
        "history.restore",
        "cleanup.scan",
        "cleanup.trash",
        "periodic.list",
        "periodic.open",
        "templates.list",
        "templates.createPage",
        "templates.saveFromPage",
        "stats.summary",
        "page.qr",
        "dates.parse",
        "vim.feed",
        "vim.reset",
        "writing.request",
        "writing.finish",
        "comments.list",
        "comments.add",
        "comments.resolve",
        "comments.delete",
        "themes.list",
        "themes.apply",
        "drawing.list",
        "drawing.read",
        "drawing.save",
        "drawing.importExcalidraw",
        "tasks.update",
        "tasks.timeSummary",
        "tasks.savedQueries",
        "tasks.saveQuery",
        "tasks.deleteQuery",
        "habits.create",
        "habits.update",
        "habits.delete",
        "habits.log",
        "flashcards.stats",
        "flashcards.getSettings",
        "flashcards.saveSettings",
        "flashcards.fitFsrs",
        "gym.summary",
        "gym.logSet",
        "gym.startPlan",
        "gym.toggleExercise",
        "gym.logWeight",
        "backups.saveConfig",
        "backups.delete",
        "backups.runScheduled",
        "backups.restoreFromFile",
        "qr.encode",
        "qr.receive",
        "io.analyzeCsv",
        "io.importFiles",
        "io.exportPage",
    ] {
        assert!(
            unique_methods.contains(method),
            "RPC_METHODS missing expected method '{method}'"
        );
    }

    let dt = jiff::civil::date(2026, 12, 7).at(14, 0, 0, 0);
    let clock = Arc::new(BrowserClock::fixed(
        dt,
        1_796_652_000_000,
        jiff::tz::TimeZone::UTC,
    ));
    let mut shell = BrowserShell::new_demo_with_clock("pl", clock);

    // Seed flashcards, habits, sync conflict, and binary attachments into MemFs, then reopen.
    assert!(
        shell.fs().write_file(
            "/brulion-web/Fiszki WASM.md",
            concat!(
                "---\n",
                "tags: [fiszki/wasm]\n",
                "---\n",
                "- Co uruchamia rdzeń Bruliona w przeglądarce? :: WebAssembly\n",
                "- Stolicą Peru jest {{c1::Lima}}.\n",
            )
            .as_bytes(),
            None,
        )
    );
    assert!(shell.fs().write_file(
        "/brulion-web/Nawyki WASM.md",
        "- Czytanie notatek\n  nawyk:: codziennie\n".as_bytes(),
        None,
    ));
    assert!(shell.fs().write_file(
        "/brulion-web/Plan.md",
        "- Lokalny plan WASM\n".as_bytes(),
        None,
    ));
    assert!(shell.fs().write_file(
        "/brulion-web/Plan.sync-conflict-20261207-131500-DEV0001.md",
        "- Zdalny plan WASM\n".as_bytes(),
        None,
    ));
    assert!(shell.fs().write_file(
        "/brulion-web/assets/diagram.png",
        b"\x89PNG\r\n\x1a\n123456",
        None,
    ));
    assert!(shell.fs().write_file(
        "/brulion-web/assets/spec.pdf",
        b"%PDF-1.7\n1 0 obj << /Type /Page >> endobj\n2 0 obj << /Type /Page >> endobj\n",
        None,
    ));
    assert!(shell.fs().write_file(
        "/brulion-web/Załączniki.md",
        "- Diagram: ![[diagram.png]]\n- Dokument: [[spec.pdf]]\n".as_bytes(),
        None,
    ));

    let reopened: VaultStatus = rpc(
        &mut shell,
        "vault.open",
        json!({ "path": DEFAULT_VAULT_PATH }),
    );
    assert!(reopened.open);

    // 1–2. flashcards.due + flashcards.review (FSRS-6)
    let due: FlashcardsDueResult = rpc(&mut shell, "flashcards.due", json!({}));
    assert_eq!(due.due_count, 2);
    assert_eq!(due.reviewed_today, 0);
    assert_eq!(due.cards.len(), 2);
    assert!(due.cards.iter().all(|c| c.deck == "wasm"));

    let reviewed: FlashcardReviewResult = rpc(
        &mut shell,
        "flashcards.review",
        json!({ "cardId": due.cards[0].id, "rating": 3 }),
    );
    assert_eq!(reviewed.card_id, due.cards[0].id);
    // Brand-new card rated Good (3) enters a short FSRS-6 learning step (0 days), matching m3_m4_parity.rs.
    assert_eq!(reviewed.next_interval_days, 0);
    assert!(!reviewed.undo_steps.is_empty());
    assert_eq!(reviewed.remaining, 1);

    let due_after: FlashcardsDueResult = rpc(&mut shell, "flashcards.due", json!({}));
    assert_eq!(due_after.due_count, 1);
    assert_eq!(due_after.reviewed_today, 1);

    // 3–4. habits.summary + habits.toggle
    let habits: HabitsSummaryResult = rpc(&mut shell, "habits.summary", json!({}));
    assert_eq!(habits.today, "2026-12-07");
    assert_eq!(habits.habits.len(), 1);
    let habit = &habits.habits[0];
    assert_eq!(habit.name, "Czytanie notatek");
    assert_eq!(habit.target_per_week, 7);
    assert!(!habit.completed_today);
    assert_eq!(habit.last14_days.len(), 14);

    let toggled_habit: HabitsToggleResult =
        rpc(&mut shell, "habits.toggle", json!({ "habitId": habit.id }));
    assert!(toggled_habit.habit.completed_today);
    assert_eq!(toggled_habit.habit.streak, 1);
    assert!(toggled_habit.habit.last14_days[13]);
    assert!(
        shell
            .fs()
            .file("/brulion-web/.brulion/habits.json")
            .is_some()
    );

    // 5–6. canvas.save + canvas.read
    let CanvasSaveResult {
        canvas: saved_canvas,
        change,
    } = rpc(
        &mut shell,
        "canvas.save",
        json!({
            "canvas": {
                "id": "mapa-wasm",
                "title": "Mapa WASM",
                "nodes": [
                    {
                        "id": "n1",
                        "x": 10.0,
                        "y": 20.0,
                        "width": 220.0,
                        "height": 100.0,
                        "text": "Start",
                        "color": "1"
                    },
                    {
                        "id": "n2",
                        "x": 320.0,
                        "y": 20.0,
                        "width": 240.0,
                        "height": 120.0,
                        "text": "Witaj w Brulionie",
                        "pageId": "Witaj w Brulionie.md"
                    }
                ],
                "edges": [
                    {
                        "id": "e1",
                        "fromNode": "n1",
                        "toNode": "n2",
                        "label": "łączy"
                    }
                ]
            }
        }),
    );
    assert_eq!(change, CanvasFileChange::Created);
    assert_eq!(saved_canvas.id, "mapa-wasm");
    assert_eq!(saved_canvas.title, "Mapa WASM");
    assert_eq!(saved_canvas.nodes.len(), 2);
    assert_eq!(saved_canvas.edges.len(), 1);

    let loaded_canvas: CanvasDocument = rpc(
        &mut shell,
        "canvas.read",
        json!({ "canvasId": "mapa-wasm" }),
    );
    assert_eq!(loaded_canvas.id, "mapa-wasm");
    assert_eq!(loaded_canvas.title, "Mapa WASM");
    assert_eq!(loaded_canvas.nodes.len(), 2);
    assert_eq!(
        loaded_canvas.nodes[1].page_id.as_deref(),
        Some("Witaj w Brulionie.md")
    );
    assert_eq!(loaded_canvas.edges.len(), 1);
    assert_eq!(loaded_canvas.edges[0].label.as_deref(), Some("łączy"));

    let again: CanvasSaveResult = rpc(
        &mut shell,
        "canvas.save",
        json!({ "canvas": loaded_canvas, "base": loaded_canvas }),
    );
    assert_eq!(again.change, CanvasFileChange::None);
    assert_eq!(again.canvas, loaded_canvas);

    // 7–8. notifications.list + notifications.markAllRead
    let notifs: NotificationsListResult = rpc(&mut shell, "notifications.list", json!({}));
    assert!(notifs.items.len() >= 2);
    assert_eq!(notifs.unread_count, notifs.items.len());
    assert!(
        notifs
            .items
            .iter()
            .any(|item| item.kind == NotificationKind::Reminder)
    );
    assert!(
        notifs
            .items
            .iter()
            .any(|item| item.kind == NotificationKind::Sync)
    );

    let marked: NotificationsMarkAllReadResult =
        rpc(&mut shell, "notifications.markAllRead", json!({}));
    assert_eq!(marked.unread_count, 0);

    let notifs_after: NotificationsListResult = rpc(&mut shell, "notifications.list", json!({}));
    assert_eq!(notifs_after.unread_count, 0);
    assert!(notifs_after.items.iter().all(|item| item.read));

    // 9–10. conflicts.list + conflicts.resolve
    let conflicts: ConflictsListResult = rpc(&mut shell, "conflicts.list", json!({}));
    assert_eq!(conflicts.conflicts.len(), 1);
    let conflict = &conflicts.conflicts[0];
    assert_eq!(conflict.path, "Plan.md");
    assert!(conflict.local_preview.contains("Lokalny plan WASM"));
    assert!(conflict.remote_preview.contains("Zdalny plan WASM"));

    let resolved: ConflictsResolveResult = rpc(
        &mut shell,
        "conflicts.resolve",
        json!({ "conflictId": conflict.id, "choice": "both" }),
    );
    assert!(resolved.resolved);
    assert_eq!(resolved.remaining, 0);

    // 11–12. replace.preview + replace.apply
    let preview: ReplacePreviewResult = rpc(
        &mut shell,
        "replace.preview",
        json!({
            "find": "plan WASM",
            "replace": "plan WebAssembly",
            "caseSensitive": false
        }),
    );
    assert_eq!(preview.total_matches, 2);
    assert_eq!(preview.files.len(), 1);
    assert_eq!(preview.files[0].page_id, "Plan.md");
    assert_eq!(preview.files[0].count, 2);

    let applied: ReplaceApplyResult = rpc(
        &mut shell,
        "replace.apply",
        json!({
            "find": "plan WASM",
            "replace": "plan WebAssembly",
            "caseSensitive": false,
            "pageIds": ["Plan.md"]
        }),
    );
    assert_eq!(applied.replaced_count, 2);
    assert_eq!(applied.modified_pages, 1);

    let updated_plan: PageDetail = rpc(&mut shell, "page.read", json!({ "pageId": "Plan.md" }));
    assert!(updated_plan.content.contains("Lokalny plan WebAssembly"));
    assert!(updated_plan.content.contains("Zdalny plan WebAssembly"));

    // 13. attachments.list
    let attachments: AttachmentsListResult = rpc(&mut shell, "attachments.list", json!({}));
    assert_eq!(attachments.items.len(), 2);
    assert!(attachments.total_bytes > 0);
    let img = attachments
        .items
        .iter()
        .find(|item| item.path == "assets/diagram.png")
        .expect("expected diagram.png attachment");
    assert_eq!(img.kind, AttachmentKind::Image);
    assert!(
        img.referenced_by
            .iter()
            .any(|r| r.page_id == "Załączniki.md")
    );
    let pdf = attachments
        .items
        .iter()
        .find(|item| item.path == "assets/spec.pdf")
        .expect("expected spec.pdf attachment");
    assert_eq!(pdf.kind, AttachmentKind::Pdf);
    assert_eq!(pdf.page_count, Some(2));
    assert!(
        pdf.referenced_by
            .iter()
            .any(|r| r.page_id == "Załączniki.md")
    );

    let pdf_only: AttachmentsListResult =
        rpc(&mut shell, "attachments.list", json!({ "kind": "pdf" }));
    assert_eq!(pdf_only.items.len(), 1);
    assert_eq!(pdf_only.items[0].path, "assets/spec.pdf");

    // 14–16. lock.status + lock.configure + lock.activity + lock.lock + lock.unlock
    let status_before: LockStatus = rpc(&mut shell, "lock.status", json!({}));
    assert!(!status_before.enabled);
    assert!(!status_before.locked);
    assert!(!status_before.encrypted_vault);
    assert!(!status_before.pin_configured);

    let configured_lock: LockStatus = rpc(
        &mut shell,
        "lock.configure",
        json!({
            "newPassphrase": "4829",
            "idleTimeoutMinutes": 10,
            "lockOnBackground": true
        }),
    );
    assert!(configured_lock.pin_configured);
    assert!(configured_lock.enabled);

    let activity_status: LockStatus =
        rpc(&mut shell, "lock.activity", json!({ "event": "activity" }));
    assert!(!activity_status.locked);

    let locked: LockLockResult = rpc(&mut shell, "lock.lock", json!({}));
    assert!(locked.locked);
    let status_locked: LockStatus = rpc(&mut shell, "lock.status", json!({}));
    assert!(status_locked.enabled);
    assert!(status_locked.locked);

    let wrong: LockUnlockResult = rpc(
        &mut shell,
        "lock.unlock",
        json!({ "passphrase": "zle-haslo" }),
    );
    assert!(!wrong.unlocked);
    assert!(wrong.error.is_some());

    let unlocked: LockUnlockResult =
        rpc(&mut shell, "lock.unlock", json!({ "passphrase": "4829" }));
    assert!(unlocked.unlocked);
    assert!(unlocked.error.is_none());

    let status_after: LockStatus = rpc(&mut shell, "lock.status", json!({}));
    assert!(!status_after.locked);

    let disabled_lock: LockStatus = rpc(
        &mut shell,
        "lock.configure",
        json!({ "currentPassphrase": "4829", "removePin": true }),
    );
    assert!(!disabled_lock.pin_configured);

    // 17. page.richBlocks (calc + mermaid SVG + page transclusion in browser WASM shell)
    let rich_page: PageDetail = rpc(
        &mut shell,
        "page.create",
        json!({ "title": "Rich WASM", "mode": "document" }),
    );
    let _written_rich: PageDetail = rpc(
        &mut shell,
        "page.write",
        json!({
            "pageId": rich_page.id,
            "content": "```calc\n100 PLN + 23%\n```\n\n```mermaid\nflowchart TD\n  A[WASM] --> B[SVG]\n```\n\n![[Witaj w Brulionie]]\n"
        }),
    );
    let rich: PageRichBlocksResult = rpc(
        &mut shell,
        "page.richBlocks",
        json!({ "pageId": rich_page.id }),
    );
    assert_eq!(rich.calc_blocks.len(), 1);
    assert_eq!(
        rich.calc_blocks[0].lines[0].result.as_deref(),
        Some("123 PLN")
    );
    assert_eq!(rich.diagrams.len(), 1);
    assert!(
        rich.diagrams[0]
            .svg
            .as_deref()
            .is_some_and(|svg| svg.contains("<svg"))
    );
    assert_eq!(rich.transclusions.len(), 1);
    assert!(rich.transclusions[0].found);

    // 18. Wave 7A: History, Trash, Cleanup, Periodic Notes, Templates, Stats & QR in WASM shell
    let _updated_rich: PageDetail = rpc(
        &mut shell,
        "page.write",
        json!({
            "pageId": rich_page.id,
            "content": "Zaktualizowana notatka WASM — Zażółć gęślą jaźń.\n"
        }),
    );
    let hist: HistoryListResult = rpc(
        &mut shell,
        "history.list",
        json!({ "pageId": rich_page.id }),
    );
    assert!(!hist.entries.is_empty());
    let hist_diff: HistoryReadResult = rpc(
        &mut shell,
        "history.read",
        json!({ "pageId": rich_page.id, "snapshotId": hist.entries[0].id }),
    );
    assert!(!hist_diff.diff_lines.is_empty());

    let stats: StatsSummaryResult = rpc(
        &mut shell,
        "stats.summary",
        json!({ "pageId": rich_page.id }),
    );
    assert!(stats.page.is_some_and(|p| p.words >= 6));
    assert!(stats.vault.total_pages > 0);

    let qr: PageQrResult = rpc(&mut shell, "page.qr", json!({ "pageId": rich_page.id }));
    assert_eq!(qr.parts.len(), 1);
    assert!(qr.parts[0].size >= 21);

    let periodic_before: PeriodicListResult = rpc(&mut shell, "periodic.list", json!({}));
    assert!(!periodic_before.current_weekly.path.is_empty());
    // Opening a week's note makes nothing: its page is shown as what the week starts with, and
    // its first change writes it.
    let periodic_open: PeriodicOpenResult =
        rpc(&mut shell, "periodic.open", json!({ "period": "weekly" }));
    assert!(!periodic_open.created);
    assert_eq!(periodic_open.page_id, periodic_before.current_weekly.path);
    let week_page: PageDetail = rpc(
        &mut shell,
        "page.read",
        json!({ "pageId": periodic_open.page_id }),
    );
    assert_eq!(week_page.unwritten, Some(true));
    let _: EditorStateResult = rpc(
        &mut shell,
        "editor.command",
        json!({ "pageId": periodic_open.page_id, "command": { "type": "appendBlock", "text": "Przegląd: żółw" } }),
    );
    let periodic_after: PeriodicListResult = rpc(&mut shell, "periodic.list", json!({}));
    assert!(periodic_after.current_weekly.exists);

    let tpl_saved: TemplateSaveFromPageResult = rpc(
        &mut shell,
        "templates.saveFromPage",
        json!({ "pageId": rich_page.id, "templateName": "Wasm Template" }),
    );
    let tpl_list: TemplatesListResult = rpc(&mut shell, "templates.list", json!({}));
    assert!(
        tpl_list
            .templates
            .iter()
            .any(|t| t.path == tpl_saved.template_path)
    );
    let from_tpl: TemplateCreatePageResult = rpc(
        &mut shell,
        "templates.createPage",
        json!({ "templatePath": tpl_saved.template_path, "title": "From Wasm Template" }),
    );
    assert!(!from_tpl.page_id.is_empty());

    let cleanup: CleanupScanResult = rpc(&mut shell, "cleanup.scan", json!({}));
    assert!(cleanup.items.iter().any(|i| i.path == from_tpl.page_id));
    let cleaned: CleanupTrashResult = rpc(
        &mut shell,
        "cleanup.trash",
        json!({ "paths": [from_tpl.page_id] }),
    );
    assert_eq!(cleaned.trashed_count, 1);

    let trash: TrashListResult = rpc(&mut shell, "trash.list", json!({}));
    assert!(!trash.items.is_empty());
    let restored: TrashRestoreResult = rpc(
        &mut shell,
        "trash.restore",
        json!({ "trashPath": trash.items[0].trash_path }),
    );
    assert!(!restored.restored_path.is_empty());

    // 19. Wave 8: Real Encrypted Notes (.mdenc + inline Meld Encrypt) in WASM shell
    let sec_page: PageDetail = rpc(
        &mut shell,
        "page.create",
        json!({ "title": "Sekret WASM", "mode": "document" }),
    );
    let inline_enc: EncryptionEncryptInlineResult = rpc(
        &mut shell,
        "encryption.encryptInline",
        json!({
            "pageId": sec_page.id,
            "text": "Tajny fragment WASM",
            "password": "wasm-inline-pass",
            "hint": "podpowiedz",
            "hidden": true
        }),
    );
    assert!(inline_enc.ok);
    let enc_status: EncryptionStatusResult = rpc(
        &mut shell,
        "encryption.status",
        json!({ "pageId": sec_page.id }),
    );
    assert_eq!(enc_status.inline_spans.len(), 1);
    let inline_dec: EncryptionDecryptInlineResult = rpc(
        &mut shell,
        "encryption.decryptInline",
        json!({
            "pageId": sec_page.id,
            "spanIndex": 0,
            "password": "wasm-inline-pass",
            "permanent": true
        }),
    );
    assert!(inline_dec.ok);
    assert_eq!(inline_dec.plaintext.as_deref(), Some("Tajny fragment WASM"));

    let full_enc: EncryptionNoteTransformResult = rpc(
        &mut shell,
        "encryption.encryptNote",
        json!({
            "pageId": sec_page.id,
            "password": "wasm-note-pass",
            "hint": "klucz"
        }),
    );
    assert!(full_enc.ok);
    let locked_note: EncryptionLockNoteResult = rpc(
        &mut shell,
        "encryption.lockNote",
        json!({ "pageId": full_enc.page_id }),
    );
    assert!(locked_note.ok);
    let unlocked_note: EncryptionUnlockNoteResult = rpc(
        &mut shell,
        "encryption.unlockNote",
        json!({
            "pageId": full_enc.page_id,
            "password": "wasm-note-pass"
        }),
    );
    assert!(unlocked_note.ok);
    let dec_perm: EncryptionNoteTransformResult = rpc(
        &mut shell,
        "encryption.decryptNotePermanently",
        json!({
            "pageId": full_enc.page_id,
            "password": "wasm-note-pass"
        }),
    );
    assert!(dec_perm.ok);

    // 20. Wave 9: Natural-language dates, Vim engine, comments, custom theme pages & SVG drawings
    let date_parsed: DatesParseResult = rpc(
        &mut shell,
        "dates.parse",
        json!({ "phrase": "jutro o 9", "locale": "pl" }),
    );
    assert!(date_parsed.matched);
    assert_eq!(date_parsed.iso_date.as_deref(), Some("2026-12-08"));

    let vim_step: VimFeedResult = rpc(
        &mut shell,
        "vim.feed",
        json!({ "text": "brulion wasm", "line": 0, "column": 0, "key": "w" }),
    );
    assert!(vim_step.handled);
    assert_eq!(vim_step.column, 8);
    let vim_reset: VimResetResult = rpc(&mut shell, "vim.reset", json!({}));
    assert_eq!(vim_reset.mode, "normal");

    let c_added: CommentListResult = rpc(
        &mut shell,
        "comments.add",
        json!({
            "pageId": "Witaj w Brulionie.md",
            "author": "WASM",
            "body": "Komentarz w przeglądarce"
        }),
    );
    assert_eq!(c_added.open_count, 1);
    let c_id = c_added.threads[0].root.id.clone();
    let c_listed: CommentListResult = rpc(
        &mut shell,
        "comments.list",
        json!({ "pageId": "Witaj w Brulionie.md" }),
    );
    assert_eq!(c_listed.threads.len(), 1);
    let c_resolved: CommentListResult = rpc(
        &mut shell,
        "comments.resolve",
        json!({ "pageId": "Witaj w Brulionie.md", "commentId": c_id, "resolved": true }),
    );
    assert_eq!(c_resolved.open_count, 0);
    let c_deleted: CommentListResult = rpc(
        &mut shell,
        "comments.delete",
        json!({ "pageId": "Witaj w Brulionie.md", "commentId": c_id }),
    );
    assert!(c_deleted.threads.is_empty());

    let theme_note: PageDetail = rpc(
        &mut shell,
        "page.create",
        json!({ "title": "Motyw WASM", "mode": "document" }),
    );
    let _written_theme: PageDetail = rpc(
        &mut shell,
        "page.write",
        json!({
            "pageId": theme_note.id,
            "content": "---\ntags: [theme]\n---\n```theme\naccent: #1f8a80\ndark:\n  bg: #14110c\n```\n"
        }),
    );
    let themes_list: ThemesListResult = rpc(&mut shell, "themes.list", json!({}));
    assert!(themes_list.pages.iter().any(|p| p.path == theme_note.id));
    let theme_applied: ThemesApplyResult = rpc(
        &mut shell,
        "themes.apply",
        json!({ "themePath": theme_note.id }),
    );
    assert!(theme_applied.applied_tokens >= 2);
    let _: ThemesApplyResult = rpc(&mut shell, "themes.apply", json!({}));

    let drawing_saved: DrawingSaveResult = rpc(
        &mut shell,
        "drawing.save",
        json!({
            "name": "Wasm Szkic",
            "width": 600.0,
            "height": 400.0,
            "darkBacking": true,
            "elements": [
                {
                    "id": "w1",
                    "kind": "rect",
                    "x": 10.0,
                    "y": 10.0,
                    "width": 100.0,
                    "height": 60.0,
                    "points": [],
                    "strokeColor": "#ff7a66",
                    "strokeWidth": 2.0
                }
            ]
        }),
    );
    let drawing_read: DrawingSceneDto = rpc(
        &mut shell,
        "drawing.read",
        json!({ "path": drawing_saved.path }),
    );
    assert_eq!(drawing_read.elements.len(), 1);
    let drawing_list: DrawingListResult = rpc(&mut shell, "drawing.list", json!({}));
    assert!(
        drawing_list
            .drawings
            .iter()
            .any(|d| d.path == drawing_saved.path)
    );

    assert!(shell.fs().write_file(
        "/brulion-web/WasmImport.excalidraw.md",
        concat!(
            "---\n",
            "excalidraw-plugin: parsed\n",
            "---\n\n",
            "%%\n",
            "## Drawing\n",
            "```json\n",
            "{\"type\":\"excalidraw\",\"version\":2,\"elements\":[{\"id\":\"e1\",\"type\":\"rectangle\",\"x\":10,\"y\":10,\"width\":80,\"height\":50,\"angle\":0,\"strokeColor\":\"#1e1e1e\",\"backgroundColor\":\"transparent\",\"fillStyle\":\"solid\",\"strokeWidth\":2,\"strokeStyle\":\"solid\",\"roughness\":0,\"opacity\":100,\"groupIds\":[],\"frameId\":null,\"roundness\":null,\"seed\":1,\"version\":1,\"versionNonce\":1,\"isDeleted\":false,\"boundElements\":null,\"updated\":1761600000000,\"link\":null,\"locked\":false}],\"appState\":{},\"files\":{}}\n",
            "```\n",
            "%%\n",
        )
        .as_bytes(),
        None,
    ));
    let imported: DrawingImportExcalidrawResult = rpc(
        &mut shell,
        "drawing.importExcalidraw",
        json!({ "sourcePath": "WasmImport.excalidraw.md", "targetName": "WasmImported" }),
    );
    assert_eq!(imported.path, "assets/WasmImported.svg");
    assert_eq!(imported.element_count, 1);
}

#[test]
fn multi_vault_create_delete_snapshot_and_offline_docs_work_in_wasm() {
    use brulion_app_shell::{VaultDeleteResult, VaultDocsResult};
    use brulion_vault::VaultFs;

    let dt = jiff::civil::date(2026, 12, 8).at(15, 0, 0, 0);
    let clock = Arc::new(BrowserClock::fixed(
        dt,
        1_796_742_000_000,
        jiff::tz::TimeZone::UTC,
    ));
    let mut shell = BrowserShell::new_demo_with_clock("pl", clock.clone());

    // Create a second browser notebook and write a page in it.
    let created: VaultStatus = rpc(
        &mut shell,
        "vault.create",
        json!({ "name": "Notatki osobiste", "path": "/osobiste" }),
    );
    assert!(created.open);
    assert_eq!(created.path, "/osobiste");
    assert_eq!(created.name, "Notatki osobiste");
    assert_eq!(created.recent_vaults.len(), 2);

    let created_page: PageDetail = rpc(
        &mut shell,
        "page.create",
        json!({ "title": "Pomysły żółte" }),
    );
    assert_eq!(created_page.title, "Pomysły żółte");

    // Open offline documentation in Polish — must work in MemFs and not pollute recentVaults.
    let docs: VaultDocsResult = rpc(&mut shell, "vault.openDocs", json!({}));
    assert!(docs.is_docs_vault);
    assert_eq!(docs.welcome_page_id.as_deref(), Some("Spis treści.md"));
    assert_eq!(docs.previous_vault_path.as_deref(), Some("/osobiste"));
    assert_eq!(docs.status.recent_vaults.len(), 2);

    let toc: PageDetail = rpc(
        &mut shell,
        "page.read",
        json!({ "pageId": "Spis treści.md" }),
    );
    assert!(toc.content.contains("Dokumentacja Brulionu"));

    // Snapshot exported while reading documentation persists user notebooks (NOT docs!).
    let snapshot_json = shell.export_snapshot_json().unwrap();
    let parsed_snap: VaultSnapshot = serde_json::from_str(&snapshot_json).unwrap();
    assert_eq!(parsed_snap.version, SNAPSHOT_VERSION);
    assert_eq!(parsed_snap.vault_path, "/osobiste");
    assert!(parsed_snap.extra_vaults.contains_key(DEFAULT_VAULT_PATH));
    assert_eq!(parsed_snap.recent_vaults.len(), 2);

    // Reload into a brand-new BrowserShell -> lands on user's /osobiste and preserves /brulion-web.
    let mut reloaded = BrowserShell::new_empty("pl", clock.clone());
    reloaded.import_snapshot_json(&snapshot_json).unwrap();
    let status_after: VaultStatus = rpc(&mut reloaded, "vault.status", json!({}));
    assert_eq!(status_after.path, "/osobiste");
    assert_eq!(status_after.name, "Notatki osobiste");
    assert_eq!(status_after.recent_vaults.len(), 2);

    let persisted_page: PageDetail = rpc(
        &mut reloaded,
        "page.read",
        json!({ "pageId": created_page.id }),
    );
    assert_eq!(persisted_page.title, "Pomysły żółte");

    // Permanently delete the active notebook (/osobiste) -> auto-switches to /brulion-web.
    let deleted: VaultDeleteResult = rpc(
        &mut reloaded,
        "vault.delete",
        json!({ "path": "/osobiste", "deleteFiles": true }),
    );
    assert!(deleted.files_deleted);
    assert!(deleted.status.open);
    assert_eq!(deleted.status.path, DEFAULT_VAULT_PATH);
    assert_eq!(deleted.status.recent_vaults.len(), 1);
    assert!(reloaded.fs().metadata("/osobiste").is_none());

    // Snapshot after delete restores only /brulion-web.
    let after_delete_snap = reloaded.export_snapshot_json().unwrap();
    let mut final_shell = BrowserShell::new_empty("pl", clock);
    final_shell
        .import_snapshot_json(&after_delete_snap)
        .unwrap();
    let final_status: VaultStatus = rpc(&mut final_shell, "vault.status", json!({}));
    assert_eq!(final_status.path, DEFAULT_VAULT_PATH);
    assert_eq!(final_status.recent_vaults.len(), 1);
    assert!(final_shell.fs().metadata("/osobiste").is_none());
}

#[test]
fn seeded_and_created_files_use_injected_browser_clock_timestamps_and_lock_starts_disabled() {
    use brulion_vault::VaultFs;

    // 2026-12-10 12:00:00 UTC
    let dec10_ms: i64 = 1_796_904_000_000;
    let dt = jiff::civil::date(2026, 12, 10).at(12, 0, 0, 0);
    let clock = Arc::new(BrowserClock::fixed(dt, dec10_ms, jiff::tz::TimeZone::UTC));
    let mut shell = BrowserShell::new_demo_with_clock("en", clock);

    // Browser WASM has no PIN by default -> lockStatus.enabled must start false.
    let lock_status: LockStatus = rpc(&mut shell, "lock.status", json!({}));
    assert!(!lock_status.enabled);
    assert!(!lock_status.pin_configured);
    assert!(!lock_status.locked);

    // Seeded demo files carry the injected 2026-12-10 timestamp (not hardcoded 2026-10-14).
    let seeded_meta = shell
        .fs()
        .metadata("/brulion-web/Welcome to Brulion.md")
        .expect("seeded welcome page metadata")
        .target
        .expect("seeded welcome page target");
    let seeded_date = jiff::tz::TimeZone::UTC
        .to_datetime(jiff::Timestamp::from_millisecond(seeded_meta.mtime_ms).unwrap())
        .date();
    assert_eq!(seeded_date, jiff::civil::date(2026, 12, 10));

    // Newly created pages via RPC also receive timestamps matching the injected clock.
    let created: PageDetail = rpc(
        &mut shell,
        "page.create",
        json!({ "title": "December Note", "mode": "outline" }),
    );
    let created_meta = shell
        .fs()
        .metadata(&format!("/brulion-web/{}", created.id))
        .expect("created page metadata")
        .target
        .expect("created page target");
    let created_date = jiff::tz::TimeZone::UTC
        .to_datetime(jiff::Timestamp::from_millisecond(created_meta.mtime_ms).unwrap())
        .date();
    assert_eq!(created_date, jiff::civil::date(2026, 12, 10));
    assert!(created_meta.mtime_ms >= seeded_meta.mtime_ms);
}

#[test]
fn read_backup_bytes_returns_zip_archive_and_rejects_unsafe_names() {
    let dt = jiff::civil::date(2026, 12, 10).at(14, 0, 0, 0);
    let clock = Arc::new(BrowserClock::fixed(
        dt,
        1_796_911_200_000,
        jiff::tz::TimeZone::UTC,
    ));
    let mut shell = BrowserShell::new_demo_with_clock("en", clock);

    let created: BackupsCreateResult = rpc(&mut shell, "backups.create", json!({}));
    assert!(created.created);
    let backup = created.backup.expect("backup metadata");
    assert!(backup.name.ends_with(".zip"));

    let bytes = shell
        .read_backup_bytes(&backup.name)
        .expect("should read created backup ZIP bytes");
    assert!(bytes.len() >= 4);
    assert_eq!(&bytes[..4], b"PK\x03\x04");
    assert_eq!(bytes.len() as u64, backup.size_bytes);

    // Path traversal, empty names, subdirectories, non-zip extensions, and missing files fail cleanly.
    for invalid in [
        "",
        "../secret.zip",
        "nested/backup.zip",
        "nested\\backup.zip",
        "backup..zip",
        "backup.txt",
        ".zip",
        "does-not-exist.zip",
    ] {
        assert!(
            shell.read_backup_bytes(invalid).is_err(),
            "Expected read_backup_bytes({invalid:?}) to return Err"
        );
    }
}

// ---------------------------------------------------------------------------------------------
// The browser's real time-zone rules (docs/WASM.md "Local time zone").
// ---------------------------------------------------------------------------------------------

mod time_zone {
    use std::sync::{Arc, Mutex};

    use brulion_app_shell::TasksTimeSummaryResult;
    use brulion_wasm::BrowserShell;
    use brulion_wasm::clock::{BrowserClock, ZoneProbe};
    use jiff::tz::TimeZone;
    use serde_json::json;

    use super::rpc;

    /// 2026-11-01 12:00 UTC: after both 2026 daylight-saving changes in Warsaw.
    const NOW_MS: i64 = 1_793_534_400_000;

    /// A Polish note whose task clocked 01:30–03:30 local time on `day`.
    fn logbook_note(day: &str, weekday: &str) -> String {
        format!(
            "# Zażółć gęślą jaźń — ąćęłńóśźż\n\n\
             - DONE Nocna zmiana: łódź, żółw i źrebię\n  \
             :LOGBOOK:\n  \
             CLOCK: [{day} {weekday} 01:30:00]--[{day} {weekday} 03:30:00] =>  02:00:00\n  \
             :END:\n"
        )
    }

    /// A browser whose `Intl` / `Date` answers come from `probe`.
    fn browser_clock(probe: &Arc<Mutex<ZoneProbe>>) -> Arc<BrowserClock> {
        let probe = Arc::clone(probe);
        Arc::new(
            BrowserClock::fixed_utc_ms(NOW_MS)
                .with_zone_probe(move || probe.lock().unwrap().clone()),
        )
    }

    fn warsaw_probe() -> Arc<Mutex<ZoneProbe>> {
        // Intl names the zone; getTimezoneOffset() gives CET (UTC+1) on 2026-11-01.
        Arc::new(Mutex::new(ZoneProbe {
            iana_name: Some("Europe/Warsaw".into()),
            offset_minutes: -60.0,
        }))
    }

    /// Writes the two clock notes and returns each one's clocked seconds.
    fn clocked_seconds(shell: &mut BrowserShell) -> (i64, i64) {
        shell
            .write_vault_file_bytes(
                "Jesień — zmiana czasu.md",
                logbook_note("2026-10-25", "Sun").as_bytes(),
            )
            .unwrap();
        shell
            .write_vault_file_bytes(
                "Wiosna — zmiana czasu.md",
                logbook_note("2026-03-29", "Sun").as_bytes(),
            )
            .unwrap();
        shell.reload_active_vault().unwrap();
        let summary: TasksTimeSummaryResult = rpc(
            shell,
            "tasks.timeSummary",
            json!({ "range": "all", "group": "page", "filter": "done" }),
        );
        let seconds = |path: &str| {
            summary
                .rows
                .iter()
                .find(|row| row.path.as_deref() == Some(path))
                .unwrap_or_else(|| panic!("no row for {path}: {:?}", summary.rows))
                .seconds
        };
        (
            seconds("Jesień — zmiana czasu.md"),
            seconds("Wiosna — zmiana czasu.md"),
        )
    }

    #[test]
    fn logbook_clocks_across_warsaw_dst_changes_count_the_hours_that_really_passed() {
        let mut shell = BrowserShell::new_empty("pl", browser_clock(&warsaw_probe()));
        let (fall_back, spring_forward) = clocked_seconds(&mut shell);
        // 01:30 CEST → 03:30 CET: three hours (a fixed UTC+1 offset counted two).
        assert_eq!(fall_back, 3 * 3600, "2026-10-25 fall-back night");
        // 01:30 CET → 03:30 CEST: one hour (a fixed UTC+1 offset counted two).
        assert_eq!(spring_forward, 3600, "2026-03-29 spring-forward night");
        assert_eq!(shell.time_zone().iana_name(), Some("Europe/Warsaw"));
        assert!(
            shell.time_zone().to_fixed_offset().is_err(),
            "the shell must not run on a fixed offset when Intl names the zone"
        );
    }

    #[test]
    fn unknown_intl_names_fall_back_to_the_date_offset() {
        for name in ["", "  ", "Europa/Żółw", "Invalid/Zone"] {
            let probe = Arc::new(Mutex::new(ZoneProbe {
                iana_name: Some(name.into()),
                offset_minutes: -60.0,
            }));
            let mut shell = BrowserShell::new_empty("pl", browser_clock(&probe));
            let offset = shell.time_zone().to_fixed_offset().unwrap();
            assert_eq!(offset.seconds(), 3600, "{name:?}");
            // The fallback has no rules: both nights count the two wall-clock hours.
            assert_eq!(
                clocked_seconds(&mut shell),
                (2 * 3600, 2 * 3600),
                "{name:?}"
            );
        }
    }

    #[test]
    fn a_running_shell_follows_the_browsers_zone_changes() {
        // The page opens where Intl gives no name: the offset fallback, UTC+2.
        let probe = Arc::new(Mutex::new(ZoneProbe {
            iana_name: None,
            offset_minutes: -120.0,
        }));
        let mut shell = BrowserShell::new_empty("pl", browser_clock(&probe));
        assert_eq!(shell.time_zone().to_fixed_offset().unwrap().seconds(), 7200);
        rpc::<serde_json::Value>(&mut shell, "vault.status", json!({}));
        assert_eq!(shell.time_zone().to_fixed_offset().unwrap().seconds(), 7200);

        // The tab stays open across the daylight-saving change: the next request takes UTC+1.
        probe.lock().unwrap().offset_minutes = -60.0;
        rpc::<serde_json::Value>(&mut shell, "vault.status", json!({}));
        assert_eq!(shell.time_zone().to_fixed_offset().unwrap().seconds(), 3600);

        // Intl starts naming the zone (or the OS switched to it): real rules from now on.
        *probe.lock().unwrap() = warsaw_probe().lock().unwrap().clone();
        rpc::<serde_json::Value>(&mut shell, "vault.status", json!({}));
        assert_eq!(shell.time_zone(), &TimeZone::get("Europe/Warsaw").unwrap());
        assert_eq!(clocked_seconds(&mut shell), (3 * 3600, 3600));

        // The OS moves to New York while the tab is open.
        *probe.lock().unwrap() = ZoneProbe {
            iana_name: Some("America/New_York".into()),
            offset_minutes: 300.0,
        };
        shell.reload_active_vault().unwrap();
        assert_eq!(shell.time_zone().iana_name(), Some("America/New_York"));
    }

    #[cfg(target_arch = "wasm32")]
    #[test]
    fn live_browser_clock_uses_intls_iana_zone_not_a_fixed_offset() {
        // Only built (`cargo check --target wasm32-unknown-unknown --all-targets`) — there is no
        // wasm test runner in this workspace; a browser with Intl names its zone.
        let zone = BrowserClock::new().time_zone();
        if zone.iana_name().is_some() {
            assert!(zone.to_fixed_offset().is_err() || zone.iana_name() == Some("UTC"));
        }
    }
}

#[test]
fn import_snapshot_isolates_state_across_snapshots_at_same_vault_path() {
    use brulion_vault::VaultFs;

    let dt = jiff::civil::date(2026, 12, 22).at(12, 0, 0, 0);
    let clock = Arc::new(BrowserClock::fixed(
        dt,
        1_797_940_800_000,
        jiff::tz::TimeZone::UTC,
    ));
    let mut shell = BrowserShell::new_demo_with_clock("pl", clock);

    // Session A mutates settings, extra vaults, device store, editor undo stack, extensions,
    // spell preferences, and unlocks an encrypted `.mdenc` note at `/brulion-web`.
    rpc::<Value>(
        &mut shell,
        "settings.set",
        json!({ "patch": { "language": "de", "dark": false } }),
    );
    rpc::<Value>(
        &mut shell,
        "spell.setConfig",
        json!({ "enabled": true, "languages": ["de"] }),
    );
    rpc::<Value>(
        &mut shell,
        "extensions.toggle",
        json!({ "id": "silownia", "enabled": false }),
    );
    rpc::<Value>(
        &mut shell,
        "page.create",
        json!({ "title": "Wspólna strona", "mode": "outline" }),
    );
    rpc::<EditorStateResult>(
        &mut shell,
        "editor.command",
        json!({
            "pageId": "Wspólna strona.md",
            "command": { "type": "appendBlock", "text": "Stary blok z sesji A" }
        }),
    );
    rpc::<Value>(
        &mut shell,
        "page.toggleFavorite",
        json!({ "pageId": "Wspólna strona.md" }),
    );
    rpc::<Value>(
        &mut shell,
        "tasks.saveQuery",
        json!({ "name": "Stary filtr A", "queryText": "#sesjaA" }),
    );
    let secret_page: PageDetail = rpc(
        &mut shell,
        "page.create",
        json!({ "title": "Sejf A", "mode": "outline" }),
    );
    rpc::<Value>(
        &mut shell,
        "page.write",
        json!({ "pageId": secret_page.id, "content": "# Tajemnica z sesji A\n" }),
    );
    let enc: EncryptionNoteTransformResult = rpc(
        &mut shell,
        "encryption.encryptNote",
        json!({ "pageId": "Sejf A.md", "password": "haslo-sesji-a", "hint": "podpowiedz" }),
    );
    let unlocked: EncryptionUnlockNoteResult = rpc(
        &mut shell,
        "encryption.unlockNote",
        json!({ "pageId": enc.path, "password": "haslo-sesji-a" }),
    );
    assert!(unlocked.ok);
    let encrypted_mdenc_bytes = shell
        .fs()
        .file(&format!("/brulion-web/{}", enc.path))
        .expect("encrypted .mdenc file exists in MemFs");
    let encrypted_mdenc_text = String::from_utf8(encrypted_mdenc_bytes).unwrap();

    // Also create an extra vault in MemFs during Session A.
    rpc::<Value>(
        &mut shell,
        "vault.create",
        json!({ "path": "/brulion-extra-a", "name": "Extra A" }),
    );
    rpc::<Value>(&mut shell, "vault.open", json!({ "path": "/brulion-web" }));
    assert!(shell.fs().metadata("/brulion-extra-a").is_some());
    let rev_a = shell.persistence_revision();
    assert!(rev_a > 0);

    // Import clean Snapshot B at the SAME vault path (`/brulion-web`) with:
    // - no `settings` field (must reset to shell's initial language/defaults, NOT leak DE / light)
    // - no `extraVaults` (must remove `/brulion-extra-a` from MemFs)
    // - no device store (favorites & saved queries from A must NOT leak or overwrite B)
    // - the same note path `Wspólna strona.md` with fresh text (undo stack from A must NOT survive)
    // - the same encrypted `.mdenc` path (must start LOCKED, never inheriting A's unlocked key)
    let snapshot_b = json!({
        "version": SNAPSHOT_VERSION,
        "vaultPath": "/brulion-web",
        "files": {
            "Wspólna strona.md": { "encoding": "utf8", "data": "- Nowy blok z sesji B (ąćęłńóśźż)\n" },
            enc.path.clone(): { "encoding": "utf8", "data": encrypted_mdenc_text }
        }
    })
    .to_string();

    shell.import_snapshot_json(&snapshot_b).unwrap();

    // 1. Stale extra vault from Session A is gone from MemFs.
    assert!(
        shell.fs().metadata("/brulion-extra-a").is_none(),
        "stale extra vault /brulion-extra-a leaked into snapshot B"
    );

    // 2. Settings from Session A (`de`, `dark: false`) did NOT leak into Snapshot B.
    let boot_b: BootstrapResult = rpc(&mut shell, "app.bootstrap", json!({}));
    assert_eq!(boot_b.language, UiLanguage::Pl, "Session A language leaked");
    assert!(boot_b.dark, "Session A light theme leaked");

    // 3. Spell and extension overrides from Session A did NOT leak.
    let spell_cfg: brulion_app_shell::SpellConfigResult =
        rpc(&mut shell, "spell.getConfig", json!({}));
    assert!(!spell_cfg.enabled, "Session A spell.enabled leaked");
    let exts: ExtensionsListResult = rpc(&mut shell, "extensions.list", json!({}));
    assert!(
        exts.extensions
            .iter()
            .find(|e| e.id == "silownia")
            .unwrap()
            .enabled,
        "Session A disabled extension leaked"
    );

    // 4. Device store (favorites, saved task queries) from Session A did NOT leak into B.
    let tree_b: TreeListResult = rpc(&mut shell, "tree.list", json!({}));
    assert!(
        tree_b.favorites.is_empty(),
        "Session A favorites leaked into snapshot B: {:?}",
        tree_b.favorites
    );
    let saved_queries: Value = rpc(&mut shell, "tasks.savedQueries", json!({}));
    assert_eq!(
        saved_queries["queries"].as_array().unwrap().len(),
        0,
        "Session A saved task queries leaked into snapshot B: {saved_queries}"
    );

    // 5. Editor undo history from Session A did NOT survive for `Wspólna strona.md`.
    let after_undo: EditorStateResult = rpc(
        &mut shell,
        "editor.command",
        json!({
            "pageId": "Wspólna strona.md",
            "command": { "type": "undo" }
        }),
    );
    assert!(
        after_undo
            .blocks
            .iter()
            .any(|b| b.text.contains("Nowy blok z sesji B")),
        "Session A undo history leaked into snapshot B: {:?}",
        after_undo.blocks
    );

    // 6. Unlocked `.mdenc` note key from Session A did NOT survive into Snapshot B.
    let enc_status: EncryptionStatusResult = rpc(
        &mut shell,
        "encryption.status",
        json!({ "pageId": enc.path }),
    );
    assert!(enc_status.is_encrypted_note);
    assert!(
        !enc_status.is_unlocked,
        "Session A unlocked note key leaked into snapshot B: {enc_status:?}"
    );
    let locked_page: PageDetail = rpc(&mut shell, "page.read", json!({ "pageId": enc.path }));
    assert_eq!(locked_page.encrypted, Some(true));
    assert_eq!(locked_page.unlocked, Some(false));
    assert!(
        !locked_page.content.contains("Tajemnica z sesji A"),
        "Session A decrypted plaintext leaked into snapshot B"
    );

    // 7. Revision counter does not accumulate stale Session A writes.
    assert!(
        shell.persistence_revision() < rev_a,
        "expected fresh snapshot B revision (< {rev_a}), got {}",
        shell.persistence_revision()
    );
}

#[test]
fn browser_shell_set_fixed_clock_switches_journal_today_and_timezone_at_runtime() {
    let mut shell = BrowserShell::new_demo("pl");

    // 2026-12-22T23:30:00Z -> in UTC it's 2026-12-22, in Europe/Warsaw (UTC+1) it's 2026-12-23!
    let dec22_late_utc_ms: i64 = 1_797_982_200_000;
    shell
        .set_fixed_clock_utc_ms(Some(dec22_late_utc_ms), Some("UTC"))
        .unwrap();
    assert_eq!(shell.time_zone(), &jiff::tz::TimeZone::UTC);

    let snapshot = json!({
        "version": SNAPSHOT_VERSION,
        "vaultPath": "/brulion-web",
        "files": {
            "journals/2026-12-22.md": { "encoding": "utf8", "data": "- Dzień UTC (ąćęłńóśźż)\n" },
            "journals/2026-12-23.md": { "encoding": "utf8", "data": "- Dzień Warszawa (ąćęłńóśźż)\n" }
        }
    })
    .to_string();
    shell.import_snapshot_json(&snapshot).unwrap();

    let utc_journal: JournalListResult = rpc(&mut shell, "journal.list", json!({ "limit": 5 }));
    let utc_today = utc_journal
        .days
        .iter()
        .find(|d| d.is_today)
        .expect("today in UTC");
    assert_eq!(utc_today.date, "2026-12-22");

    // Switch timezone to Europe/Warsaw at the exact same UTC instant: today advances to 2026-12-23.
    shell
        .set_fixed_clock_utc_ms(Some(dec22_late_utc_ms), Some("Europe/Warsaw"))
        .unwrap();
    assert_eq!(shell.time_zone().iana_name(), Some("Europe/Warsaw"));
    let warsaw_journal: JournalListResult = rpc(&mut shell, "journal.list", json!({ "limit": 5 }));
    let warsaw_today = warsaw_journal
        .days
        .iter()
        .find(|d| d.is_today)
        .expect("today in Warsaw");
    assert_eq!(warsaw_today.date, "2026-12-23");

    // Reject invalid inputs cleanly without clobbering the active Warsaw clock.
    assert!(
        shell
            .set_fixed_clock_utc_ms_f64(Some(f64::NAN), Some("UTC"))
            .is_err()
    );
    assert!(
        shell
            .set_fixed_clock_utc_ms(Some(dec22_late_utc_ms), Some("Europa/Żółw"))
            .is_err()
    );
    assert_eq!(shell.time_zone().iana_name(), Some("Europe/Warsaw"));

    // Restore live clock cleanly.
    shell.set_fixed_clock_utc_ms(None, None).unwrap();
    assert!(!shell.clock().is_fixed());
}
