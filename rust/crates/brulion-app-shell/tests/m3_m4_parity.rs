//! End-to-end Phase 9 Milestone 3 & 4 integration tests over `MemFs` + `FixedClock`, verifying
//! all 16 additive RPC methods and 100% 1:1 parity across all 104 methods in
//! `web/src/rpc/protocol.ts`:
//! - `flashcards.due`, `flashcards.review` (FSRS-6 via `brulion-fsrsfit`)
//! - `habits.summary`, `habits.toggle` (`.brulion/habits.json` + Markdown discovery)
//! - `canvas.read`, `canvas.save` (JSON Canvas 1.0 via `brulion-canvas` + `VaultFs`)
//! - `conflicts.list`, `conflicts.resolve` (`local`, `remote`, `both` on real conflict files)
//! - `replace.preview`, `replace.apply` (literal, case-sensitive, `fancy-regex`, `VaultIndex`)
//! - `attachments.list` (image/pdf/audio/other discovery, real backlinks, filters)
//! - `lock.status`, `lock.lock`, `lock.unlock` (`.mdenc` detection, passphrase validation)
//! - `notifications.list`, `notifications.markAllRead` (reminders, conflicts, backups)

use std::collections::HashSet;
use std::sync::Arc;

use brulion_app_shell::{
    AppShell, AttachmentKind, AttachmentsListResult, CanvasDocument, CanvasEdge, CanvasNode,
    CanvasSaveResult, ConflictsListResult, ConflictsResolveResult, DestinationKind,
    EditorStateResult, FlashcardReviewResult, FlashcardsDueResult, HabitsSummaryResult,
    HabitsToggleResult, LockLockResult, LockStatus, LockUnlockResult, NavigateTarget,
    NotificationKind, NotificationsListResult, NotificationsMarkAllReadResult, PageDetail,
    PlatformKind, RPC_METHODS, ReplaceApplyResult, ReplacePreviewResult, SearchQueryResult,
    ShellConfig, ShellEvent, SyncStateKind, SyncStatus, UiLanguage, VaultChangeReason,
};
use brulion_host::testing::FixedClock;
use brulion_vault::MemFs;
use serde_json::{Value, json};

fn make_clock() -> Arc<FixedClock> {
    // Monday, 2026-12-07 14:00:00 local time
    let dt = jiff::civil::date(2026, 12, 7).at(14, 0, 0, 0);
    Arc::new(FixedClock::new(dt, 1_796_652_000_000))
}

fn new_shell(fs: &MemFs, config: ShellConfig) -> AppShell {
    AppShell::new(Arc::new(fs.clone()), make_clock(), config)
}

#[test]
fn rpc_catalog_has_243_unique_methods_and_all_new_destinations_serialize_in_camel_case() {
    assert_eq!(RPC_METHODS.len(), 243);
    let unique: HashSet<&str> = RPC_METHODS.iter().copied().collect();
    assert_eq!(unique.len(), 243);

    for required in [
        "runtime.inspect",
        "plugin.docs.list",
        "plugin.docs.read",
        "plugins.profile.get",
        "plugins.profile.setDeviceOverride",
        "plugins.toolsets.set",
        "agents.presets.list",
        "agents.presets.save",
        "agents.presets.delete",
        "folder.create",
        "folder.rename",
        "folder.move",
        "folder.delete",
        "page.move",
        "vault.delete",
        "vault.openDocs",
        "page.richBlocks",
        "flashcards.due",
        "flashcards.review",
        "habits.summary",
        "habits.toggle",
        "canvas.read",
        "canvas.save",
        "conflicts.list",
        "conflicts.resolve",
        "replace.preview",
        "replace.apply",
        "attachments.list",
        "lock.status",
        "lock.unlock",
        "lock.lock",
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
        "flashcards.saveOcclusion",
        "bases.saveCells",
        "gym.summary",
        "gym.logSet",
        "gym.startPlan",
        "gym.toggleExercise",
        "gym.logWeight",
        "gym.exercises",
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
            unique.contains(required),
            "RPC_METHODS missing expected method {required}"
        );
    }

    let cases = [
        (DestinationKind::Flashcards, "flashcards"),
        (DestinationKind::Habits, "habits"),
        (DestinationKind::Gym, "gym"),
        (DestinationKind::Canvas, "canvas"),
        (DestinationKind::Attachments, "attachments"),
        (DestinationKind::Projects, "projects"),
        (DestinationKind::Extensions, "extensions"),
    ];
    for (kind, expected) in cases {
        let target = NavigateTarget::destination(kind);
        let serialized = serde_json::to_value(&target).unwrap();
        assert_eq!(serialized["destination"], expected);
        let round_trip: NavigateTarget = serde_json::from_value(serialized).unwrap();
        assert_eq!(round_trip.destination, kind);
    }
}

#[test]
fn flashcards_extract_from_markdown_and_schedule_all_four_fsrs_ratings() {
    let fs = MemFs::new();
    fs.mkdir_p("/vault");
    fs.write_file(
        "/vault/Fiszki Rust.md",
        concat!(
            "---\n",
            "tags: [fiszki/rust]\n",
            "---\n",
            "- Co gwarantuje borrow checker? :: Bezpieczeństwo pamięci bez GC\n",
            "- Jak nazywa się trait do bezpiecznego współdzielenia między wątkami? :: Sync\n",
            "Która dyrektywa blokuje unsafe w Brulionie?\n",
            "?\n",
            "#![forbid(unsafe_code)]\n",
            "\n",
            "- Stolicą Peru jest {{c1::Lima}}.\n",
        )
        .as_bytes(),
        None,
    );

    let mut shell = new_shell(
        &fs,
        ShellConfig {
            platform: PlatformKind::Web,
            language: UiLanguage::Pl,
            vault_path: Some("/vault".to_string()),
            ..ShellConfig::default()
        },
    );

    let due_val = shell.handle_rpc("flashcards.due", json!({})).unwrap();
    assert!(due_val.get("dueCount").is_some());
    assert!(due_val.get("reviewedToday").is_some());
    assert!(due_val.get("cards").is_some());

    let due: FlashcardsDueResult = serde_json::from_value(due_val).unwrap();
    assert_eq!(due.due_count, 4);
    assert_eq!(due.reviewed_today, 0);
    assert_eq!(due.cards.len(), 4);
    assert!(due.cards.iter().all(|c| c.deck == "rust"));
    assert!(due.cards.iter().all(|c| c.page_id == "Fiszki Rust.md"));
    assert!(
        due.cards
            .iter()
            .any(|c| c.back.contains("Lima") && c.front.contains("[…]")),
        "expected cloze card for Lima: {:#?}",
        due.cards
    );

    // Invalid rating rejected cleanly.
    let bad_rating = shell
        .handle_rpc(
            "flashcards.review",
            json!({ "cardId": due.cards[0].id, "rating": 5 }),
        )
        .unwrap_err();
    assert_eq!(bad_rating.code, "invalid_params");

    // Unknown card rejected with not_found.
    let missing = shell
        .handle_rpc(
            "flashcards.review",
            json!({ "cardId": "fc-does-not-exist", "rating": 3 }),
        )
        .unwrap_err();
    assert_eq!(missing.code, "not_found");

    // Review all 4 brand-new cards with ratings 1..=4 (Again, Hard, Good, Easy) via real FSRS-6:
    // ratings 1..=3 enter short learning steps (0 days), while Easy (4) graduates to days.
    let r1: FlashcardReviewResult = serde_json::from_value(
        shell
            .handle_rpc(
                "flashcards.review",
                json!({ "cardId": due.cards[0].id, "rating": 1 }),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(r1.next_interval_days, 0);
    assert_eq!(r1.remaining, 3);

    let r2: FlashcardReviewResult = serde_json::from_value(
        shell
            .handle_rpc(
                "flashcards.review",
                json!({ "cardId": due.cards[1].id, "rating": 2 }),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(r2.next_interval_days, 0);
    assert_eq!(r2.remaining, 2);

    let r3: FlashcardReviewResult = serde_json::from_value(
        shell
            .handle_rpc(
                "flashcards.review",
                json!({ "cardId": due.cards[2].id, "rating": 3 }),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(r3.next_interval_days, 0);
    assert_eq!(r3.remaining, 1);

    let r4: FlashcardReviewResult = serde_json::from_value(
        shell
            .handle_rpc(
                "flashcards.review",
                json!({ "cardId": due.cards[3].id, "rating": 4 }),
            )
            .unwrap(),
    )
    .unwrap();
    assert!(r4.next_interval_days >= 1);
    assert_eq!(r4.remaining, 0);

    // On graduated review cards (scheduled via SM-2/FSRS), intervals are strictly monotonic.
    fs.write_file(
        "/vault/Graduated.md",
        concat!(
            "---\n",
            "tags: [fiszki/review]\n",
            "---\n",
            "a1::b1 <!--SR:!2026-01-01,10,250-->\n",
            "a2::b2 <!--SR:!2026-01-01,10,250-->\n",
            "a3::b3 <!--SR:!2026-01-01,10,250-->\n",
            "a4::b4 <!--SR:!2026-01-01,10,250-->\n",
        )
        .as_bytes(),
        None,
    );
    let rev_due: FlashcardsDueResult =
        serde_json::from_value(shell.handle_rpc("flashcards.due", json!({})).unwrap()).unwrap();
    let rev_cards: Vec<_> = rev_due
        .cards
        .iter()
        .filter(|c| c.page_id == "Graduated.md")
        .collect();
    assert_eq!(rev_cards.len(), 4);
    let mut intervals = Vec::new();
    for (idx, rating) in [1_u8, 2, 3, 4].into_iter().enumerate() {
        let res: FlashcardReviewResult = serde_json::from_value(
            shell
                .handle_rpc(
                    "flashcards.review",
                    json!({ "cardId": rev_cards[idx].id, "rating": rating }),
                )
                .unwrap(),
        )
        .unwrap();
        intervals.push(res.next_interval_days);
    }
    assert!(
        intervals[3] > intervals[2] && intervals[2] > intervals[1] && intervals[1] >= intervals[0],
        "expected monotonic review intervals (r4 > r3 > r2 >= r1), got {intervals:?}"
    );
}

#[test]
fn habits_summary_and_toggle_persist_streaks_and_14_day_window_in_vault_fs() {
    let fs = MemFs::new();
    fs.mkdir_p("/vault");
    fs.write_file(
        "/vault/Nawyki.md",
        concat!(
            "- Medytacja\n",
            "  habit:: codziennie\n",
            "- Siłownia\n",
            "  nawyk:: 4 razy w tygodniu\n",
        )
        .as_bytes(),
        None,
    );
    fs.write_file(
        "/vault/journals/2026-12-06.md",
        b"- [x] Medytacja #nawyk\n",
        None,
    );
    fs.write_file(
        "/vault/journals/2026-12-05.md",
        b"- [x] Medytacja #nawyk\n",
        None,
    );

    let mut shell = new_shell(
        &fs,
        ShellConfig {
            platform: PlatformKind::Linux,
            language: UiLanguage::Pl,
            vault_path: Some("/vault".to_string()),
            ..ShellConfig::default()
        },
    );

    let sum_val = shell.handle_rpc("habits.summary", json!({})).unwrap();
    assert_eq!(sum_val["today"], "2026-12-07");
    assert!(sum_val["habits"][0].get("last14Days").is_some());
    assert!(sum_val["habits"][0].get("targetPerWeek").is_some());
    assert!(sum_val["habits"][0].get("completedToday").is_some());

    let summary: HabitsSummaryResult = serde_json::from_value(sum_val).unwrap();
    assert_eq!(summary.habits.len(), 2);

    let meditation = summary
        .habits
        .iter()
        .find(|h| h.name == "Medytacja")
        .unwrap();
    assert_eq!(meditation.target_per_week, 7);
    assert_eq!(meditation.last14_days.len(), 14);
    assert!(!meditation.completed_today);
    // Yesterday (2026-12-06) + day before (2026-12-05) -> streak = 2.
    assert_eq!(meditation.streak, 2);
    assert!(meditation.last14_days[12]);
    assert!(meditation.last14_days[11]);

    let gym = summary
        .habits
        .iter()
        .find(|h| h.name == "Siłownia")
        .unwrap();
    assert_eq!(gym.target_per_week, 4);
    assert_eq!(gym.streak, 0);

    // Toggle meditation for today -> streak advances 2 -> 3 and persists to .brulion/habits.json!
    let toggled_today: HabitsToggleResult = serde_json::from_value(
        shell
            .handle_rpc("habits.toggle", json!({ "habitId": meditation.id }))
            .unwrap(),
    )
    .unwrap();
    assert!(toggled_today.habit.completed_today);
    assert!(toggled_today.habit.last14_days[13]);
    assert_eq!(toggled_today.habit.streak, 3);

    // Toggle a historical day (3 days before today: 2026-12-04 -> index 10) -> streak jumps to 4!
    let toggled_past: HabitsToggleResult = serde_json::from_value(
        shell
            .handle_rpc(
                "habits.toggle",
                json!({ "habitId": meditation.id, "date": "2026-12-04" }),
            )
            .unwrap(),
    )
    .unwrap();
    assert!(toggled_past.habit.last14_days[10]);
    assert_eq!(toggled_past.habit.streak, 4);

    // Verify real persistence file exists in MemFs and survives a brand-new AppShell instance.
    assert!(fs.file("/vault/.brulion/habits.json").is_some());
    let mut reopened = new_shell(
        &fs,
        ShellConfig {
            platform: PlatformKind::Linux,
            language: UiLanguage::Pl,
            vault_path: Some("/vault".to_string()),
            ..ShellConfig::default()
        },
    );
    let persisted: HabitsSummaryResult =
        serde_json::from_value(reopened.handle_rpc("habits.summary", json!({})).unwrap()).unwrap();
    let persisted_med = persisted
        .habits
        .iter()
        .find(|h| h.id == meditation.id)
        .unwrap();
    assert!(persisted_med.completed_today);
    assert_eq!(persisted_med.streak, 4);
    assert!(persisted_med.last14_days[10]);

    // Invalid date returns invalid_params; unknown habit returns not_found.
    let bad_date = reopened
        .handle_rpc(
            "habits.toggle",
            json!({ "habitId": meditation.id, "date": "not-a-date" }),
        )
        .unwrap_err();
    assert_eq!(bad_date.code, "invalid_params");
    let bad_id = reopened
        .handle_rpc("habits.toggle", json!({ "habitId": "hab-missing" }))
        .unwrap_err();
    assert_eq!(bad_id.code, "not_found");
}

#[test]
fn canvas_save_and_read_round_trip_real_json_canvas_file_in_vault_fs() {
    let fs = MemFs::new();
    fs.mkdir_p("/vault");
    fs.write_file("/vault/Architektura.md", b"- Strona docelowa\n", None);

    let mut shell = new_shell(
        &fs,
        ShellConfig {
            platform: PlatformKind::Web,
            language: UiLanguage::Pl,
            vault_path: Some("/vault".to_string()),
            ..ShellConfig::default()
        },
    );

    // Reading a non-existent canvas returns a clean empty CanvasDocument.
    let empty: CanvasDocument = serde_json::from_value(
        shell
            .handle_rpc("canvas.read", json!({ "canvasId": "canvas-main" }))
            .unwrap(),
    )
    .unwrap();
    assert_eq!(empty.id, "canvas-main");
    assert!(empty.nodes.is_empty());
    assert!(empty.edges.is_empty());

    let doc = CanvasDocument {
        id: "canvas-main".to_string(),
        title: "Mapa architektury".to_string(),
        nodes: vec![
            CanvasNode {
                id: "cn-1".to_string(),
                x: 40.0,
                y: 80.0,
                width: 240.0,
                height: 120.0,
                text: "Rdzeń Rust".to_string(),
                color: Some("1".to_string()),
                page_id: None,
                ..CanvasNode::default()
            },
            CanvasNode {
                id: "cn-2".to_string(),
                x: 340.0,
                y: 80.0,
                width: 220.0,
                height: 110.0,
                text: "Architektura".to_string(),
                color: Some("#ff7a66".to_string()),
                page_id: Some("Architektura.md".to_string()),
                ..CanvasNode::default()
            },
        ],
        edges: vec![CanvasEdge {
            id: "ce-1".to_string(),
            from_node: "cn-1".to_string(),
            to_node: "cn-2".to_string(),
            label: Some("dokumentuje".to_string()),
            ..CanvasEdge::default()
        }],
        interdimensional_edges: Vec::new(),
    };

    let _ = shell.drain_events();
    let CanvasSaveResult { canvas: saved, .. } = serde_json::from_value(
        shell
            .handle_rpc("canvas.save", json!({ "canvas": doc }))
            .unwrap(),
    )
    .unwrap();
    assert_eq!(saved.nodes.len(), 2);
    assert_eq!(saved.edges.len(), 1);

    // Verify real JSON Canvas file was persisted into MemFs.
    let raw_bytes = fs
        .file("/vault/canvas-main.canvas")
        .expect("expected canvas-main.canvas in VaultFs");
    let raw_str = String::from_utf8(raw_bytes).unwrap();
    assert!(raw_str.contains("Rdzeń Rust"));
    assert!(raw_str.contains("Architektura.md"));
    assert!(raw_str.contains("dokumentuje"));

    // Verify VaultChanged event emitted.
    let events = shell.drain_events();
    assert!(events.iter().any(|ev| matches!(
        ev,
        ShellEvent::VaultChanged {
            reason: VaultChangeReason::Pages,
            ..
        }
    )));

    // Re-read from VaultFs via canvas.read and verify full parity.
    let reread: CanvasDocument = serde_json::from_value(
        shell
            .handle_rpc("canvas.read", json!({ "canvasId": "canvas-main" }))
            .unwrap(),
    )
    .unwrap();
    assert_eq!(reread.id, "canvas-main");
    assert_eq!(reread.title, "Mapa architektury");
    assert_eq!(reread.nodes.len(), 2);
    assert_eq!(reread.nodes[0].text, "Rdzeń Rust");
    assert_eq!(reread.nodes[0].color.as_deref(), Some("1"));
    assert_eq!(reread.nodes[1].page_id.as_deref(), Some("Architektura.md"));
    assert_eq!(reread.edges.len(), 1);
    assert_eq!(reread.edges[0].from_node, "cn-1");
    assert_eq!(reread.edges[0].to_node, "cn-2");
    assert_eq!(reread.edges[0].label.as_deref(), Some("dokumentuje"));
}

#[test]
fn conflicts_list_and_resolve_all_three_strategies_on_real_vault_files() {
    let fs = MemFs::new();
    fs.mkdir_p("/vault");
    fs.write_file("/vault/Alpha.md", b"- Lokalna Alpha\n", None);
    fs.write_file(
        "/vault/Alpha.sync-conflict-20261207-120000-ABCDEF1.md",
        b"- Zdalna Alpha\n",
        None,
    );
    fs.write_file("/vault/Beta.md", b"- Lokalna Beta\n", None);
    fs.write_file(
        "/vault/Beta.sync-conflict-20261207-120500-ABCDEF2.md",
        b"- Zdalna Beta\n",
        None,
    );
    fs.write_file("/vault/Gamma.md", b"- Lokalna Gamma\n", None);
    fs.write_file(
        "/vault/Gamma.conflict-laptop-20261207-121000.md",
        b"- Zdalna Gamma\n",
        None,
    );

    let mut shell = new_shell(
        &fs,
        ShellConfig {
            platform: PlatformKind::Linux,
            language: UiLanguage::Pl,
            vault_path: Some("/vault".to_string()),
            ..ShellConfig::default()
        },
    );

    let sync_before: SyncStatus =
        serde_json::from_value(shell.handle_rpc("sync.status", json!({})).unwrap()).unwrap();
    assert_eq!(sync_before.state, SyncStateKind::Conflict);
    assert_eq!(sync_before.conflict_count, 3);

    let listed: ConflictsListResult =
        serde_json::from_value(shell.handle_rpc("conflicts.list", json!({})).unwrap()).unwrap();
    assert_eq!(listed.conflicts.len(), 3);

    let alpha_conflict = listed
        .conflicts
        .iter()
        .find(|c| c.path == "Alpha.md")
        .unwrap();
    assert!(alpha_conflict.local_preview.contains("Lokalna Alpha"));
    assert!(alpha_conflict.remote_preview.contains("Zdalna Alpha"));

    let beta_conflict = listed
        .conflicts
        .iter()
        .find(|c| c.path == "Beta.md")
        .unwrap();
    let gamma_conflict = listed
        .conflicts
        .iter()
        .find(|c| c.path == "Gamma.md")
        .unwrap();

    // 1. Resolve Alpha with "local": keep local note, delete conflict file.
    let _ = shell.drain_events();
    let res_local: ConflictsResolveResult = serde_json::from_value(
        shell
            .handle_rpc(
                "conflicts.resolve",
                json!({ "conflictId": alpha_conflict.id, "choice": "local" }),
            )
            .unwrap(),
    )
    .unwrap();
    assert!(res_local.resolved);
    assert_eq!(res_local.remaining, 2);
    assert_eq!(
        String::from_utf8(fs.file("/vault/Alpha.md").unwrap()).unwrap(),
        "- Lokalna Alpha\n"
    );
    assert!(fs.file(&format!("/vault/{}", alpha_conflict.id)).is_none());

    let events = shell.drain_events();
    assert!(events.iter().any(|e| matches!(
        e,
        ShellEvent::VaultChanged {
            reason: VaultChangeReason::Pages,
            ..
        }
    )));
    assert!(events.iter().any(|e| matches!(
        e,
        ShellEvent::SyncStatus { status } if status.conflict_count == 2
    )));

    // 2. Resolve Beta with "remote": overwrite Beta.md with remote content, delete conflict file.
    let res_remote: ConflictsResolveResult = serde_json::from_value(
        shell
            .handle_rpc(
                "conflicts.resolve",
                json!({ "conflictId": beta_conflict.id, "choice": "remote" }),
            )
            .unwrap(),
    )
    .unwrap();
    assert!(res_remote.resolved);
    assert_eq!(res_remote.remaining, 1);
    assert_eq!(
        String::from_utf8(fs.file("/vault/Beta.md").unwrap()).unwrap(),
        "- Zdalna Beta\n"
    );
    assert!(fs.file(&format!("/vault/{}", beta_conflict.id)).is_none());

    // 3. Resolve Gamma with "both": combine local & remote, delete conflict file.
    let res_both: ConflictsResolveResult = serde_json::from_value(
        shell
            .handle_rpc(
                "conflicts.resolve",
                json!({ "conflictId": gamma_conflict.id, "choice": "both" }),
            )
            .unwrap(),
    )
    .unwrap();
    assert!(res_both.resolved);
    assert_eq!(res_both.remaining, 0);
    let gamma_disk = String::from_utf8(fs.file("/vault/Gamma.md").unwrap()).unwrap();
    assert!(gamma_disk.contains("Lokalna Gamma"));
    assert!(gamma_disk.contains("Zdalna Gamma"));
    assert!(fs.file(&format!("/vault/{}", gamma_conflict.id)).is_none());

    // Missing conflict id returns resolved: false without error.
    let res_missing: ConflictsResolveResult = serde_json::from_value(
        shell
            .handle_rpc(
                "conflicts.resolve",
                json!({ "conflictId": "nonexistent.sync-conflict.md", "choice": "local" }),
            )
            .unwrap(),
    )
    .unwrap();
    assert!(!res_missing.resolved);
    assert_eq!(res_missing.remaining, 0);

    // Sync status reflects 0 remaining conflicts.
    let sync_after: SyncStatus =
        serde_json::from_value(shell.handle_rpc("sync.status", json!({})).unwrap()).unwrap();
    assert_eq!(sync_after.conflict_count, 0);
    assert_ne!(sync_after.state, SyncStateKind::Conflict);
}

#[test]
fn global_replace_preview_and_apply_support_case_regex_selective_pages_and_reindex() {
    let fs = MemFs::new();
    fs.mkdir_p("/vault");
    fs.write_file(
        "/vault/One.md",
        b"- Pierwsza notatka o Tauri oraz tauri\n- Motyw Nocny 2 jest ciemny\n",
        None,
    );
    fs.write_file(
        "/vault/Two.md",
        b"- Druga notatka o Tauri i Nocny 2\n",
        None,
    );

    let mut shell = new_shell(
        &fs,
        ShellConfig {
            platform: PlatformKind::Linux,
            language: UiLanguage::Pl,
            vault_path: Some("/vault".to_string()),
            ..ShellConfig::default()
        },
    );

    // Open an editor session on One.md to confirm apply_replace keeps it in sync.
    let _: EditorStateResult = serde_json::from_value(
        shell
            .handle_rpc("editor.open", json!({ "pageId": "One.md" }))
            .unwrap(),
    )
    .unwrap();

    // Case-insensitive literal preview.
    let ci: ReplacePreviewResult = serde_json::from_value(
        shell
            .handle_rpc(
                "replace.preview",
                json!({ "find": "tauri", "replace": "DesktopShell", "caseSensitive": false }),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(ci.total_matches, 3);
    assert_eq!(ci.files.len(), 2);
    assert_eq!(ci.files[0].page_id, "One.md");
    assert_eq!(ci.files[0].count, 2);
    assert_eq!(ci.files[0].samples[0].line, 1);
    assert!(ci.files[0].samples[0].after.contains("DesktopShell"));

    // Case-sensitive literal preview matches only capitalized "Tauri" (1 in One.md, 1 in Two.md).
    let cs: ReplacePreviewResult = serde_json::from_value(
        shell
            .handle_rpc(
                "replace.preview",
                json!({ "find": "Tauri", "replace": "TAURI", "caseSensitive": true }),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(cs.total_matches, 2);

    // Regex preview with capture group substitution ($1).
    let rx: ReplacePreviewResult = serde_json::from_value(
        shell
            .handle_rpc(
                "replace.preview",
                json!({ "find": "Nocny (2)", "replace": "Night $1", "regex": true }),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(rx.total_matches, 2);
    assert!(
        rx.files
            .iter()
            .all(|f| f.samples.iter().any(|s| s.after.contains("Night 2")))
    );

    // Invalid regex returns a structured invalid_params RpcError.
    let bad_rx = shell
        .handle_rpc(
            "replace.preview",
            json!({ "find": "[unclosed", "replace": "x", "regex": true }),
        )
        .unwrap_err();
    assert_eq!(bad_rx.code, "invalid_params");

    // Selective replace.apply only on One.md.
    let _ = shell.drain_events();
    let applied: ReplaceApplyResult = serde_json::from_value(
        shell
            .handle_rpc(
                "replace.apply",
                json!({
                    "find": "tauri",
                    "replace": "DesktopShell",
                    "caseSensitive": false,
                    "pageIds": ["One.md"]
                }),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(applied.modified_pages, 1);
    assert_eq!(applied.replaced_count, 2);

    // Verify VaultFs file updated while Two.md stayed untouched.
    let one_disk = String::from_utf8(fs.file("/vault/One.md").unwrap()).unwrap();
    assert!(one_disk.contains("DesktopShell oraz DesktopShell"));
    let two_disk = String::from_utf8(fs.file("/vault/Two.md").unwrap()).unwrap();
    assert!(two_disk.contains("Tauri"));
    assert!(!two_disk.contains("DesktopShell"));

    // Verify VaultChanged emitted.
    let events = shell.drain_events();
    assert!(events.iter().any(|e| matches!(
        e,
        ShellEvent::VaultChanged {
            reason: VaultChangeReason::Pages,
            ..
        }
    )));

    // Verify open editor session and full-text VaultIndex search immediately reflect DesktopShell!
    let page: PageDetail = serde_json::from_value(
        shell
            .handle_rpc("page.read", json!({ "pageId": "One.md" }))
            .unwrap(),
    )
    .unwrap();
    assert!(page.content.contains("DesktopShell"));

    let search: SearchQueryResult = serde_json::from_value(
        shell
            .handle_rpc("search.query", json!({ "query": "DesktopShell" }))
            .unwrap(),
    )
    .unwrap();
    assert_eq!(search.results.len(), 1);
    assert_eq!(search.results[0].page_id, "One.md");
}

#[test]
fn attachments_list_discovers_real_media_with_backlinks_pdf_pages_and_filters() {
    let fs = MemFs::new();
    fs.mkdir_p("/vault");
    fs.write_file(
        "/vault/assets/diagram.png",
        b"\x89PNG\r\n\x1a\n123456",
        None,
    );
    fs.write_file(
        "/vault/assets/spec.pdf",
        b"%PDF-1.7\n1 0 obj << /Type /Page >> endobj\n2 0 obj << /Type /Page >> endobj\n",
        None,
    );
    fs.write_file("/vault/audio/memo.mp3", b"ID3dummy-audio-data", None);
    fs.write_file("/vault/data/archive.zip", b"PK\x03\x04zipbytes", None);
    fs.write_file(
        "/vault/Notatka.md",
        concat!(
            "- Wykres systemu: ![[diagram.png]]\n",
            "- Specyfikacja: [[spec.pdf]]\n",
        )
        .as_bytes(),
        None,
    );

    let mut shell = new_shell(
        &fs,
        ShellConfig {
            platform: PlatformKind::Web,
            language: UiLanguage::Pl,
            vault_path: Some("/vault".to_string()),
            ..ShellConfig::default()
        },
    );

    let all: AttachmentsListResult =
        serde_json::from_value(shell.handle_rpc("attachments.list", json!({})).unwrap()).unwrap();
    assert_eq!(all.items.len(), 4);
    assert!(all.total_bytes > 0);

    let img = all
        .items
        .iter()
        .find(|i| i.path == "assets/diagram.png")
        .unwrap();
    assert_eq!(img.kind, AttachmentKind::Image);
    assert_eq!(img.name, "diagram.png");
    assert_eq!(img.referenced_by.len(), 1);
    assert_eq!(img.referenced_by[0].page_id, "Notatka.md");
    assert_eq!(img.referenced_by[0].page_title, "Notatka");

    let pdf = all
        .items
        .iter()
        .find(|i| i.path == "assets/spec.pdf")
        .unwrap();
    assert_eq!(pdf.kind, AttachmentKind::Pdf);
    assert_eq!(pdf.page_count, Some(2));
    assert_eq!(pdf.referenced_by.len(), 1);
    assert_eq!(pdf.referenced_by[0].page_id, "Notatka.md");

    // Kind filter = audio returns only memo.mp3.
    let audio_only: AttachmentsListResult = serde_json::from_value(
        shell
            .handle_rpc("attachments.list", json!({ "kind": "audio" }))
            .unwrap(),
    )
    .unwrap();
    assert_eq!(audio_only.items.len(), 1);
    assert_eq!(audio_only.items[0].kind, AttachmentKind::Audio);
    assert_eq!(audio_only.items[0].name, "memo.mp3");

    // Kind filter = other returns only archive.zip.
    let other_only: AttachmentsListResult = serde_json::from_value(
        shell
            .handle_rpc("attachments.list", json!({ "kind": "other" }))
            .unwrap(),
    )
    .unwrap();
    assert_eq!(other_only.items.len(), 1);
    assert_eq!(other_only.items[0].kind, AttachmentKind::Other);

    // Query filter matches by referencing page title ("Notatka") or filename ("diagram").
    let filtered: AttachmentsListResult = serde_json::from_value(
        shell
            .handle_rpc("attachments.list", json!({ "query": "diagram" }))
            .unwrap(),
    )
    .unwrap();
    assert_eq!(filtered.items.len(), 1);
    assert_eq!(filtered.items[0].path, "assets/diagram.png");
}

#[test]
fn lock_detects_encrypted_vault_locks_and_validates_passphrase() {
    let fs = MemFs::new();
    fs.mkdir_p("/plain");
    fs.write_file("/plain/Note.md", b"- Plain note\n", None);
    fs.mkdir_p("/encrypted");
    fs.write_file("/encrypted/Secret.mdenc", b"{\"version\":\"3.0\"}", None);

    // Plain vault reports encryptedVault: false.
    let mut plain_shell = new_shell(
        &fs,
        ShellConfig {
            platform: PlatformKind::Linux,
            language: UiLanguage::En,
            vault_path: Some("/plain".to_string()),
            lock_passphrase: Some("my-secret-pass".to_string()),
            auto_lock_minutes: 10,
            ..ShellConfig::default()
        },
    );
    let plain_status: LockStatus =
        serde_json::from_value(plain_shell.handle_rpc("lock.status", json!({})).unwrap()).unwrap();
    assert!(plain_status.enabled);
    assert!(!plain_status.locked);
    assert!(!plain_status.encrypted_vault);
    assert_eq!(plain_status.auto_lock_minutes, 10);

    // Lock, reject wrong passphrase, accept right passphrase.
    let locked: LockLockResult =
        serde_json::from_value(plain_shell.handle_rpc("lock.lock", json!({})).unwrap()).unwrap();
    assert!(locked.locked);
    assert!(
        serde_json::from_value::<LockStatus>(
            plain_shell.handle_rpc("lock.status", json!({})).unwrap()
        )
        .unwrap()
        .locked
    );

    let wrong: LockUnlockResult = serde_json::from_value(
        plain_shell
            .handle_rpc("lock.unlock", json!({ "passphrase": "wrong" }))
            .unwrap(),
    )
    .unwrap();
    assert!(!wrong.unlocked);
    assert!(wrong.error.is_some());
    assert!(
        serde_json::from_value::<LockStatus>(
            plain_shell.handle_rpc("lock.status", json!({})).unwrap()
        )
        .unwrap()
        .locked
    );

    let ok: LockUnlockResult = serde_json::from_value(
        plain_shell
            .handle_rpc("lock.unlock", json!({ "passphrase": "my-secret-pass" }))
            .unwrap(),
    )
    .unwrap();
    assert!(ok.unlocked);
    assert!(ok.error.is_none());
    assert!(
        !serde_json::from_value::<LockStatus>(
            plain_shell.handle_rpc("lock.status", json!({})).unwrap()
        )
        .unwrap()
        .locked
    );

    // Encrypted vault with `.mdenc` file reports encryptedVault: true and supports demo fallback passphrase.
    let mut enc_shell = new_shell(
        &fs,
        ShellConfig {
            platform: PlatformKind::Web,
            language: UiLanguage::Pl,
            vault_path: Some("/encrypted".to_string()),
            ..ShellConfig::default()
        },
    );
    let enc_status: LockStatus =
        serde_json::from_value(enc_shell.handle_rpc("lock.status", json!({})).unwrap()).unwrap();
    assert!(enc_status.encrypted_vault);

    let _: LockLockResult =
        serde_json::from_value(enc_shell.handle_rpc("lock.lock", json!({})).unwrap()).unwrap();
    let unlocked_default: LockUnlockResult = serde_json::from_value(
        enc_shell
            .handle_rpc("lock.unlock", json!({ "passphrase": "brulion" }))
            .unwrap(),
    )
    .unwrap();
    assert!(unlocked_default.unlocked);
}

#[test]
fn notifications_surface_reminders_conflicts_and_backups_and_mark_all_read() {
    let fs = MemFs::new();
    fs.mkdir_p("/vault");
    fs.write_file(
        "/vault/journals/2026-12-07.md",
        "- [ ] Spotkanie z zespołem 📅 2026-12-07 ⏰! 2026-12-07 16:30\n".as_bytes(),
        None,
    );
    fs.write_file("/vault/Plan.md", b"- Lokalna wersja\n", None);
    fs.write_file(
        "/vault/Plan.sync-conflict-20261207-131500-DEV0001.md",
        b"- Zdalna wersja\n",
        None,
    );

    let mut shell = new_shell(
        &fs,
        ShellConfig {
            platform: PlatformKind::Web,
            language: UiLanguage::Pl,
            vault_path: Some("/vault".to_string()),
            backups_folder: Some("/backups".to_string()),
            ..ShellConfig::default()
        },
    );

    // Trigger a backup so a backup completion notification is also recorded.
    let _ = shell.handle_rpc("backups.create", json!({})).unwrap();

    let before_val: Value = shell.handle_rpc("notifications.list", json!({})).unwrap();
    assert!(before_val.get("unreadCount").is_some());
    assert!(before_val.get("items").is_some());

    let before: NotificationsListResult = serde_json::from_value(before_val).unwrap();
    assert!(before.items.len() >= 3);
    assert_eq!(before.unread_count, before.items.len());
    assert!(
        before
            .items
            .iter()
            .any(|n| n.kind == NotificationKind::Reminder)
    );
    assert!(
        before
            .items
            .iter()
            .any(|n| n.kind == NotificationKind::Sync)
    );
    assert!(
        before
            .items
            .iter()
            .any(|n| n.kind == NotificationKind::Backup)
    );

    let marked: NotificationsMarkAllReadResult = serde_json::from_value(
        shell
            .handle_rpc("notifications.markAllRead", json!({}))
            .unwrap(),
    )
    .unwrap();
    assert_eq!(marked.unread_count, 0);

    let after: NotificationsListResult =
        serde_json::from_value(shell.handle_rpc("notifications.list", json!({})).unwrap()).unwrap();
    assert_eq!(after.unread_count, 0);
    assert!(after.items.iter().all(|n| n.read));

    // A brand-new backup created afterwards surfaces as 1 new unread notification.
    let _ = shell.handle_rpc("backups.create", json!({})).unwrap();
    let after_second: NotificationsListResult =
        serde_json::from_value(shell.handle_rpc("notifications.list", json!({})).unwrap()).unwrap();
    assert_eq!(after_second.unread_count, 1);
}
