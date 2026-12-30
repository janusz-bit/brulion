//! End-to-end pure-Rust tests for Milestone 3 productivity parity:
//! - Tasks: disk-persisted `tasks.update` (Move to tomorrow, priority, status, reminder, `:LOGBOOK:`
//!   clock), advanced `tasks.list` filters/grouping/sorting/queryText, `tasks.timeSummary`, and
//!   saved task queries (`tasks.savedQueries` / `tasks.saveQuery` / `tasks.deleteQuery`).
//! - Habits: `habits.create` / `habits.update` / `habits.delete` / `habits.log` with flexible
//!   schedules (daily, N×/week, specific weekdays), numeric targets, skipped days preserving streak,
//!   and 365-day date exports.
//! - Flashcards: `flashcards.review` writing monthly review logs, `flashcards.stats`,
//!   `flashcards.getSettings` / `flashcards.saveSettings`, and `flashcards.fitFsrs` via
//!   `brulion-fsrsfit`.
//! - Gym: `gym.summary`, `gym.logSet`, `gym.startPlan` (auto-progression), `gym.toggleExercise`,
//!   `gym.logWeight` (Hacker's Diet trend), Epley 1RM, and weekly muscle volume.

use std::sync::Arc;

use brulion_app_shell::{
    AppShell, DestinationKind, FlashcardsDueResult, FlashcardsFitResult, FlashcardsSettingsDto,
    FlashcardsStatsResult, GymMutationResult, GymSummaryResult, HabitsDeleteResult,
    HabitsSummaryResult, HabitsToggleResult, PlatformKind, ShellConfig, TaskMutationResult,
    TasksDeleteQueryResult, TasksListResult, TasksSavedQueriesResult, TasksTimeSummaryResult,
    UiLanguage,
};
use brulion_host::testing::FixedClock;
use brulion_vault::{MemFs, VaultFs};
use jiff::civil::date;
use jiff::tz::TimeZone;
use serde_json::json;

fn make_shell_with_vault_on(lang: UiLanguage, today: jiff::civil::Date) -> (AppShell, MemFs) {
    let fs = MemFs::new();
    let clock = Arc::new(FixedClock::new(today.at(10, 0, 0, 0), 1_796_810_400_000));
    let mut shell = AppShell::new(
        Arc::new(fs.clone()),
        clock,
        ShellConfig {
            platform: PlatformKind::Linux,
            language: lang,
            time_zone: TimeZone::UTC,
            ..ShellConfig::default()
        },
    );
    shell
        .handle_rpc(
            "vault.create",
            json!({ "name": "ProdVault", "path": "/vault" }),
        )
        .unwrap();
    (shell, fs)
}

fn make_shell_with_vault(lang: UiLanguage) -> (AppShell, MemFs) {
    make_shell_with_vault_on(lang, date(2026, 12, 9))
}

#[test]
fn tasks_update_persists_move_to_tomorrow_clock_filters_and_saved_queries() {
    let (mut shell, fs) = make_shell_with_vault(UiLanguage::En);

    // Seed two tasks across two pages.
    let added1: TaskMutationResult = serde_json::from_value(
        shell
            .handle_rpc(
                "tasks.add",
                json!({
                    "text": "Ship release notes #release",
                    "due": "today",
                    "priority": "high"
                }),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(added1.task.due_date.as_deref(), Some("2026-12-09"));

    // Move to tomorrow — must rewrite the Markdown file on disk!
    let moved: TaskMutationResult = serde_json::from_value(
        shell
            .handle_rpc(
                "tasks.update",
                json!({
                    "taskId": added1.task.id,
                    "due": "tomorrow",
                    "status": "doing",
                    "clockAction": "start"
                }),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(moved.task.due_date.as_deref(), Some("2026-12-10"));
    assert_eq!(moved.task.clock_running, Some(true));

    // Verify Markdown file on MemFs actually contains `📅 2026-12-10` and `:LOGBOOK:`.
    let raw_bytes = fs
        .read(&format!("/vault/{}", moved.task.page_id), 65536)
        .unwrap()
        .unwrap();
    let raw_md = String::from_utf8(raw_bytes).unwrap();
    assert!(raw_md.contains("📅 2026-12-10"), "disk content: {raw_md}");
    assert!(raw_md.contains(":LOGBOOK:"), "disk content: {raw_md}");

    // Advanced filtering + grouping + queryText generation.
    let listed: TasksListResult = serde_json::from_value(
        shell
            .handle_rpc(
                "tasks.list",
                json!({
                    "filter": "all",
                    "priorities": ["high"],
                    "tags": ["release"],
                    "groupBy": "priority",
                    "sortBy": "priority"
                }),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(listed.sections.len(), 1);
    assert_eq!(listed.sections[0].items.len(), 1);
    assert!(listed.available_tags.contains(&"release".to_string()));
    assert!(listed.query_text.contains("priority:high"));
    assert!(listed.query_text.contains("tag:release"));
    assert!(listed.query_text.contains("group:priority"));

    // Time summary reads the active clock cleanly.
    let time_sum: TasksTimeSummaryResult = serde_json::from_value(
        shell
            .handle_rpc(
                "tasks.timeSummary",
                json!({ "range": "today", "group": "task" }),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(time_sum.rows.len(), 0); // 0s elapsed at same instant

    // Save, list, and delete named task queries.
    let saved: TasksSavedQueriesResult = serde_json::from_value(
        shell
            .handle_rpc(
                "tasks.saveQuery",
                json!({
                    "name": "Release High",
                    "queryText": listed.query_text,
                    "priorities": ["high"],
                    "tags": ["release"]
                }),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(saved.queries.len(), 1);
    let qid = saved.queries[0].id.clone();

    let fetched: TasksSavedQueriesResult =
        serde_json::from_value(shell.handle_rpc("tasks.savedQueries", json!({})).unwrap()).unwrap();
    assert_eq!(fetched.queries.len(), 1);

    let del: TasksDeleteQueryResult = serde_json::from_value(
        shell
            .handle_rpc("tasks.deleteQuery", json!({ "id": qid }))
            .unwrap(),
    )
    .unwrap();
    assert!(del.deleted);
    assert!(del.queries.is_empty());
}

#[test]
fn habits_crud_flexible_schedules_numeric_values_and_skip_streaks() {
    let (mut shell, _fs) = make_shell_with_vault(UiLanguage::En);

    let created: HabitsToggleResult = serde_json::from_value(
        shell
            .handle_rpc(
                "habits.create",
                json!({
                    "name": "Drink Water",
                    "scheduleKind": "daily",
                    "kind": "numeric",
                    "targetValue": 2.0,
                    "unit": "L",
                    "writeToMarkdown": true
                }),
            )
            .unwrap(),
    )
    .unwrap();
    let hid = created.habit.id.clone();
    assert_eq!(created.habit.target_value, Some(2.0));
    assert_eq!(created.habit.unit.as_deref(), Some("L"));

    // Log 2 days ago (done), yesterday (skipped — preserves streak!), today (2.5 L >= 2.0 L => done).
    shell
        .handle_rpc(
            "habits.log",
            json!({ "habitId": &hid, "date": "2026-12-07", "value": 2.0 }),
        )
        .unwrap();
    shell
        .handle_rpc(
            "habits.log",
            json!({ "habitId": &hid, "date": "2026-12-08", "state": "skipped" }),
        )
        .unwrap();
    let logged: HabitsToggleResult = serde_json::from_value(
        shell
            .handle_rpc(
                "habits.log",
                json!({ "habitId": &hid, "date": "2026-12-09", "value": 2.5 }),
            )
            .unwrap(),
    )
    .unwrap();
    assert!(logged.habit.completed_today);
    assert_eq!(logged.habit.today_value, Some(2.5));
    // Streak bridges across skipped day: 2026-12-07 + 2026-12-09 = 2.
    assert_eq!(logged.habit.streak, 2);
    assert!(
        logged
            .habit
            .skipped_dates
            .contains(&"2026-12-08".to_string())
    );

    // Update schedule to Mon/Wed/Fri.
    let updated: HabitsToggleResult = serde_json::from_value(
        shell
            .handle_rpc(
                "habits.update",
                json!({
                    "habitId": &hid,
                    "scheduleKind": "weekdays",
                    "weekdays": [1, 3, 5]
                }),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(updated.habit.weekdays, vec![1, 3, 5]);
    assert_eq!(updated.habit.target_per_week, 3);

    // Delete habit.
    let del: HabitsDeleteResult = serde_json::from_value(
        shell
            .handle_rpc("habits.delete", json!({ "habitId": &hid }))
            .unwrap(),
    )
    .unwrap();
    assert!(del.deleted);

    let after: HabitsSummaryResult =
        serde_json::from_value(shell.handle_rpc("habits.summary", json!({})).unwrap()).unwrap();
    // Note: since `writeToMarkdown: true` wrote Habits.md, markdown discovery may re-surface it
    // unless removed from markdown; create a pure-JSON habit to verify pure deletion cleanly.
    let created2: HabitsToggleResult = serde_json::from_value(
        shell
            .handle_rpc(
                "habits.create",
                json!({ "name": "Stretch", "scheduleKind": "timesPerWeek", "targetPerWeek": 4 }),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(created2.habit.target_per_week, 4);
    let del2: HabitsDeleteResult = serde_json::from_value(
        shell
            .handle_rpc("habits.delete", json!({ "habitId": created2.habit.id }))
            .unwrap(),
    )
    .unwrap();
    assert!(del2.deleted);
    let after2: HabitsSummaryResult =
        serde_json::from_value(shell.handle_rpc("habits.summary", json!({})).unwrap()).unwrap();
    assert_eq!(after2.habits.len(), after.habits.len());
}

#[test]
fn markdown_habits_parse_monthly_and_interval_schedules_and_flag_invalid_ones() {
    let (mut shell, _fs) = make_shell_with_vault(UiLanguage::Pl);

    let created = shell
        .handle_rpc("page.create", json!({ "title": "Nawyki testowe" }))
        .unwrap();
    let page_id = created["id"].as_str().unwrap().to_owned();
    shell
        .handle_rpc(
            "page.write",
            json!({
                "pageId": &page_id,
                "content": concat!(
                    "- Płatności\n",
                    "  habit:: co miesiąc 15.\n",
                    "- Podsumowanie\n",
                    "  habit:: co miesiąc ostatniego\n",
                    "- Książka żółwia\n",
                    "  habit:: 5 razy na 2 tygodnie\n",
                    "- Zepsuty wtorek\n",
                    "  habit:: every other Tuesday\n",
                    "- Za dużo w tygodniu\n",
                    "  habit:: 8 razy w tygodniu\n",
                )
            }),
        )
        .unwrap();

    let summary: HabitsSummaryResult =
        serde_json::from_value(shell.handle_rpc("habits.summary", json!({})).unwrap()).unwrap();

    let by_name = |name: &str| {
        summary
            .habits
            .iter()
            .find(|h| h.name == name)
            .unwrap_or_else(|| panic!("missing habit {name:?}: {:?}", summary.habits))
    };

    let pay = by_name("Płatności");
    assert_eq!(
        pay.schedule_kind,
        brulion_app_shell::HabitScheduleKind::MonthDay
    );
    assert_eq!(pay.month_day, Some(15));
    assert!(pay.schedule_label.is_some());

    let eom = by_name("Podsumowanie");
    assert_eq!(
        eom.schedule_kind,
        brulion_app_shell::HabitScheduleKind::MonthDay
    );
    assert_eq!(eom.month_day, Some(0));

    let book = by_name("Książka żółwia");
    assert_eq!(
        book.schedule_kind,
        brulion_app_shell::HabitScheduleKind::TimesPerPeriod
    );
    assert_eq!(book.schedule_times, Some(5));
    assert_eq!(book.schedule_interval, Some(2));
    assert_eq!(
        book.schedule_period,
        Some(brulion_app_shell::HabitSchedulePeriod::Week)
    );

    for (name, raw) in [
        ("Zepsuty wtorek", "every other Tuesday"),
        ("Za dużo w tygodniu", "8 razy w tygodniu"),
    ] {
        let bad = by_name(name);
        assert_eq!(
            bad.schedule_kind,
            brulion_app_shell::HabitScheduleKind::Invalid
        );
        assert_eq!(bad.schedule_raw.as_deref(), Some(raw));
        assert_eq!(bad.target_per_week, 0);
        assert_eq!(bad.streak, 0);
        assert_eq!(bad.best_streak, 0);
        assert_eq!(bad.completion_rate_30d, 0);
        assert!(bad.last14_days.is_empty());

        // Toggling or logging an invalid habit must be refused rather than inventing statistics.
        assert!(
            shell
                .handle_rpc("habits.toggle", json!({ "habitId": bad.id }))
                .is_err()
        );
        assert!(
            shell
                .handle_rpc(
                    "habits.log",
                    json!({ "habitId": bad.id, "date": "2026-12-07", "state": "done" })
                )
                .is_err()
        );
    }
}

#[test]
fn habit_note_definition_wins_over_habits_json_and_preserves_compat_and_history() {
    use serde::Deserialize;

    #[derive(Debug, Deserialize)]
    #[serde(rename_all = "camelCase")]
    enum OldHabitScheduleKind {
        Daily,
        TimesPerWeek,
        Weekdays,
    }

    #[derive(Debug, Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct OldStoredHabit {
        #[allow(dead_code)]
        id: String,
        #[allow(dead_code)]
        name: String,
        #[serde(default)]
        schedule_kind: Option<OldHabitScheduleKind>,
    }

    #[derive(Debug, Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct OldHabitsStoreFile {
        habits: Vec<OldStoredHabit>,
    }

    let (mut shell, fs) = make_shell_with_vault(UiLanguage::Pl);

    // Seed a journal tick for a habit whose schedule starts out invalid, plus a monthly habit
    // and a daily habit.
    fs.mkdir_p("/vault/journals");
    fs.write_file(
        "/vault/journals/2026-12-01.md",
        "- [x] Zepsuty wtorek #nawyk\n- [x] Rachunki #nawyk\n".as_bytes(),
        None,
    );
    fs.write_file(
        "/vault/Nawyki.md",
        concat!(
            "- Medytacja\n",
            "  habit:: codziennie\n",
            "- Zepsuty wtorek\n",
            "  habit:: co drugi wtorek\n",
            "- Rachunki\n",
            "  habit:: co miesiąc 15.\n",
        )
        .as_bytes(),
        None,
    );
    shell
        .handle_rpc("vault.open", json!({ "path": "/vault" }))
        .unwrap();

    // Tick ANOTHER habit (`Medytacja`) — this writes `.brulion/habits.json`.
    let before: HabitsSummaryResult =
        serde_json::from_value(shell.handle_rpc("habits.summary", json!({})).unwrap()).unwrap();
    let med_id = before
        .habits
        .iter()
        .find(|h| h.name == "Medytacja")
        .unwrap()
        .id
        .clone();
    let rachunki_canonical_id = before
        .habits
        .iter()
        .find(|h| h.name == "Rachunki")
        .unwrap()
        .id
        .clone();
    shell
        .handle_rpc("habits.toggle", json!({ "habitId": &med_id }))
        .unwrap();

    // Point 2: `.brulion/habits.json` must deserialize cleanly with Brulion 0.53.0's 3-variant enum.
    let raw_store = fs
        .read("/vault/.brulion/habits.json", 1_000_000)
        .unwrap()
        .expect("habits.json should exist");
    let old_parsed: OldHabitsStoreFile = serde_json::from_slice(&raw_store)
        .expect("habits.json must stay readable by Brulion 0.53.0 (3-variant scheduleKind)");
    assert_eq!(old_parsed.habits.len(), 3);
    assert!(old_parsed.habits.iter().all(|h| h.schedule_kind.is_some()));

    // Point 1: Fix `Zepsuty wtorek` in the note to `co wtorek` after `habits.json` already exists.
    fs.write_file(
        "/vault/Nawyki.md",
        concat!(
            "- Medytacja\n",
            "  habit:: codziennie\n",
            "- Zepsuty wtorek\n",
            "  habit:: co wtorek\n",
            "- Rachunki\n",
            "  habit:: co miesiąc 15.\n",
        )
        .as_bytes(),
        None,
    );
    shell
        .handle_rpc("vault.open", json!({ "path": "/vault" }))
        .unwrap();

    let after_fix: HabitsSummaryResult =
        serde_json::from_value(shell.handle_rpc("habits.summary", json!({})).unwrap()).unwrap();
    let fixed = after_fix
        .habits
        .iter()
        .find(|h| h.name == "Zepsuty wtorek")
        .unwrap();
    assert_eq!(
        fixed.schedule_kind,
        brulion_app_shell::HabitScheduleKind::Weekdays
    );
    assert_eq!(fixed.weekdays, vec![2]);
    assert!(
        fixed.completed_dates.contains(&"2026-12-01".to_string()),
        "journal ticks from while the schedule was invalid must survive once the note is fixed"
    );

    // Point 1 (legacy habits.json): an old 0.53.0 habits.json that stored `daily` for
    // `co miesiąc 15.` and `weekdays [2]` for `every other Tuesday` must yield to the note.
    let legacy_json = json!({
        "habits": [
            {
                "id": &rachunki_canonical_id,
                "name": "Rachunki",
                "targetPerWeek": 7,
                "scheduleKind": "daily",
                "weekdays": [],
                "completedDates": ["2026-12-01"]
            },
            {
                "id": "hab-old-bad",
                "name": "Zły harmonogram",
                "targetPerWeek": 1,
                "scheduleKind": "weekdays",
                "weekdays": [2],
                "completedDates": ["2026-12-01"]
            }
        ]
    });
    fs.write_file(
        "/vault/.brulion/habits.json",
        serde_json::to_vec_pretty(&legacy_json).unwrap().as_slice(),
        None,
    );
    fs.write_file(
        "/vault/Nawyki.md",
        concat!(
            "- Rachunki\n",
            "  habit:: co miesiąc 15.\n",
            "- Zły harmonogram\n",
            "  habit:: every other Tuesday\n",
        )
        .as_bytes(),
        None,
    );
    shell
        .handle_rpc("vault.open", json!({ "path": "/vault" }))
        .unwrap();

    let legacy_summary: HabitsSummaryResult =
        serde_json::from_value(shell.handle_rpc("habits.summary", json!({})).unwrap()).unwrap();
    let rachunki = legacy_summary
        .habits
        .iter()
        .find(|h| h.name == "Rachunki")
        .unwrap();
    assert_eq!(
        rachunki.schedule_kind,
        brulion_app_shell::HabitScheduleKind::MonthDay
    );
    assert_eq!(rachunki.month_day, Some(15));
    let bad = legacy_summary
        .habits
        .iter()
        .find(|h| h.name == "Zły harmonogram")
        .unwrap();
    assert_eq!(
        bad.schedule_kind,
        brulion_app_shell::HabitScheduleKind::Invalid
    );

    // Point 3: Renaming a monthly habit without sending `scheduleKind` must preserve `MonthDay`
    // and NOT mark `scheduleEdited`, whereas editing the schedule in the form wins over the note.
    let renamed: HabitsToggleResult = serde_json::from_value(
        shell
            .handle_rpc(
                "habits.update",
                json!({ "habitId": &rachunki.id, "name": "Rachunki domowe" }),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(
        renamed.habit.schedule_kind,
        brulion_app_shell::HabitScheduleKind::MonthDay
    );
    assert_eq!(renamed.habit.month_day, Some(15));

    // Reading the summary again after renaming must still apply the note's schedule (not revert
    // to daily or mark the schedule as edited).
    let after_rename: HabitsSummaryResult =
        serde_json::from_value(shell.handle_rpc("habits.summary", json!({})).unwrap()).unwrap();
    let renamed_reloaded = after_rename
        .habits
        .iter()
        .find(|h| h.id == rachunki.id)
        .unwrap();
    assert_eq!(renamed_reloaded.name, "Rachunki domowe");
    assert_eq!(
        renamed_reloaded.schedule_kind,
        brulion_app_shell::HabitScheduleKind::MonthDay
    );
    assert_eq!(renamed_reloaded.month_day, Some(15));

    // Explicitly changing schedule in the form sets `scheduleEdited: true`, so the form wins.
    let edited: HabitsToggleResult = serde_json::from_value(
        shell
            .handle_rpc(
                "habits.update",
                json!({
                    "habitId": &rachunki.id,
                    "name": "Rachunki",
                    "scheduleKind": "timesPerWeek",
                    "targetPerWeek": 2
                }),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(
        edited.habit.schedule_kind,
        brulion_app_shell::HabitScheduleKind::TimesPerWeek
    );
    assert_eq!(edited.habit.target_per_week, 2);

    // Reloading does NOT clobber the user's explicit form schedule edit.
    let after_edit: HabitsSummaryResult =
        serde_json::from_value(shell.handle_rpc("habits.summary", json!({})).unwrap()).unwrap();
    let edited_again = after_edit
        .habits
        .iter()
        .find(|h| h.id == rachunki.id)
        .unwrap();
    assert_eq!(
        edited_again.schedule_kind,
        brulion_app_shell::HabitScheduleKind::TimesPerWeek
    );
    assert_eq!(edited_again.target_per_week, 2);
}

#[test]
fn habit_preserves_extended_and_invalid_schedule_when_note_definition_disappears() {
    let (mut shell, fs) = make_shell_with_vault(UiLanguage::Pl);

    fs.write_file(
        "/vault/journals/2026-12-01.md",
        b"- [x] Rachunki #nawyk\n- [x] Zepsuty wtorek #nawyk\n",
        None,
    );
    fs.write_file(
        "/vault/Nawyki.md",
        concat!(
            "- Medytacja\n",
            "  habit:: codziennie\n",
            "- Rachunki\n",
            "  habit:: co miesiąc 15.\n",
            "- Zepsuty wtorek\n",
            "  habit:: co drugi wtorek\n",
        )
        .as_bytes(),
        None,
    );
    shell
        .handle_rpc("vault.open", json!({ "path": "/vault" }))
        .unwrap();

    // Tick Medytacja so `.brulion/habits.json` is persisted.
    let initial: HabitsSummaryResult =
        serde_json::from_value(shell.handle_rpc("habits.summary", json!({})).unwrap()).unwrap();
    let med_id = initial
        .habits
        .iter()
        .find(|h| h.name == "Medytacja")
        .unwrap()
        .id
        .clone();
    shell
        .handle_rpc("habits.toggle", json!({ "habitId": &med_id }))
        .unwrap();

    // Remove the definitions of Rachunki and Zepsuty wtorek from the note (e.g. deleted, renamed,
    // or synced habits.json arriving before the note).
    fs.write_file(
        "/vault/Nawyki.md",
        b"- Medytacja\n  habit:: codziennie\n",
        None,
    );
    shell
        .handle_rpc("vault.open", json!({ "path": "/vault" }))
        .unwrap();

    let after_removal: HabitsSummaryResult =
        serde_json::from_value(shell.handle_rpc("habits.summary", json!({})).unwrap()).unwrap();
    let rachunki = after_removal
        .habits
        .iter()
        .find(|h| h.name == "Rachunki")
        .unwrap();
    assert_eq!(
        rachunki.schedule_kind,
        brulion_app_shell::HabitScheduleKind::MonthDay
    );
    assert_eq!(rachunki.month_day, Some(15));
    assert_eq!(rachunki.schedule_raw, None);

    let bad = after_removal
        .habits
        .iter()
        .find(|h| h.name == "Zepsuty wtorek")
        .unwrap();
    assert_eq!(
        bad.schedule_kind,
        brulion_app_shell::HabitScheduleKind::Invalid
    );
    assert_eq!(bad.schedule_raw.as_deref(), Some("co drugi wtorek"));
    assert!(bad.completed_dates.is_empty());
    assert_eq!(bad.completion_rate, None);

    // Restoring a valid definition brings the stored journal tick back.
    fs.write_file(
        "/vault/Nawyki.md",
        concat!(
            "- Medytacja\n",
            "  habit:: codziennie\n",
            "- Zepsuty wtorek\n",
            "  habit:: co wtorek\n",
        )
        .as_bytes(),
        None,
    );
    shell
        .handle_rpc("vault.open", json!({ "path": "/vault" }))
        .unwrap();
    let restored: HabitsSummaryResult =
        serde_json::from_value(shell.handle_rpc("habits.summary", json!({})).unwrap()).unwrap();
    let bad_fixed = restored
        .habits
        .iter()
        .find(|h| h.name == "Zepsuty wtorek")
        .unwrap();
    assert_eq!(
        bad_fixed.schedule_kind,
        brulion_app_shell::HabitScheduleKind::Weekdays
    );
    assert!(
        bad_fixed
            .completed_dates
            .contains(&"2026-12-01".to_string())
    );
}

#[test]
fn habits_update_refuses_extended_kinds_and_partial_edits_leaving_habit_unchanged() {
    let (mut shell, fs) = make_shell_with_vault(UiLanguage::Pl);

    fs.write_file(
        "/vault/Nawyki.md",
        concat!(
            "- Medytacja\n",
            "  habit:: codziennie\n",
            "- Rachunki\n",
            "  habit:: co miesiąc 15.\n",
            "- Co dwa tygodnie\n",
            "  habit:: every 2 weeks on Monday\n",
        )
        .as_bytes(),
        None,
    );
    shell
        .handle_rpc("vault.open", json!({ "path": "/vault" }))
        .unwrap();

    let summary: HabitsSummaryResult =
        serde_json::from_value(shell.handle_rpc("habits.summary", json!({})).unwrap()).unwrap();
    let med_id = summary
        .habits
        .iter()
        .find(|h| h.name == "Medytacja")
        .unwrap()
        .id
        .clone();
    let rachunki_id = summary
        .habits
        .iter()
        .find(|h| h.name == "Rachunki")
        .unwrap()
        .id
        .clone();
    let biweekly_id = summary
        .habits
        .iter()
        .find(|h| h.name == "Co dwa tygodnie")
        .unwrap()
        .id
        .clone();

    // Refuse unsupported schedule kinds in habits.update without mutating name or schedule.
    for kind in ["everyNDays", "monthDay", "timesPerPeriod", "invalid"] {
        let res = shell.handle_rpc(
            "habits.update",
            json!({
                "habitId": &med_id,
                "name": "Zmieniona nazwa",
                "scheduleKind": kind
            }),
        );
        assert!(
            res.is_err(),
            "habits.update must refuse scheduleKind={kind}"
        );
    }

    // Refuse weekdays / targetPerWeek without a basic scheduleKind on extended schedules.
    assert!(
        shell
            .handle_rpc(
                "habits.update",
                json!({ "habitId": &rachunki_id, "name": "Zmienione", "weekdays": [1] }),
            )
            .is_err(),
        "weekdays without basic scheduleKind must be refused on MonthDay"
    );
    assert!(
        shell
            .handle_rpc(
                "habits.update",
                json!({ "habitId": &rachunki_id, "targetPerWeek": 3 }),
            )
            .is_err(),
        "targetPerWeek without basic scheduleKind must be refused on MonthDay"
    );
    assert!(
        shell
            .handle_rpc(
                "habits.update",
                json!({ "habitId": &biweekly_id, "weekdays": [2] }),
            )
            .is_err(),
        "weekdays without basic scheduleKind must be refused on biweekly weekdays"
    );

    // Every refused habit stays untouched, and Rachunki still follows edits in the note.
    fs.write_file(
        "/vault/Nawyki.md",
        concat!(
            "- Medytacja\n",
            "  habit:: codziennie\n",
            "- Rachunki\n",
            "  habit:: co miesiąc 20.\n",
            "- Co dwa tygodnie\n",
            "  habit:: every 2 weeks on Monday\n",
        )
        .as_bytes(),
        None,
    );
    shell
        .handle_rpc("vault.open", json!({ "path": "/vault" }))
        .unwrap();

    let after: HabitsSummaryResult =
        serde_json::from_value(shell.handle_rpc("habits.summary", json!({})).unwrap()).unwrap();
    let med = after.habits.iter().find(|h| h.id == med_id).unwrap();
    assert_eq!(med.name, "Medytacja");
    assert_eq!(
        med.schedule_kind,
        brulion_app_shell::HabitScheduleKind::Daily
    );

    let rachunki = after.habits.iter().find(|h| h.id == rachunki_id).unwrap();
    assert_eq!(rachunki.name, "Rachunki");
    assert_eq!(
        rachunki.schedule_kind,
        brulion_app_shell::HabitScheduleKind::MonthDay
    );
    assert_eq!(rachunki.month_day, Some(20));

    let biweekly = after.habits.iter().find(|h| h.id == biweekly_id).unwrap();
    assert_eq!(
        biweekly.schedule_kind,
        brulion_app_shell::HabitScheduleKind::Weekdays
    );
    assert_eq!(biweekly.weekdays, vec![1]);
    assert_eq!(biweekly.schedule_interval, Some(2));
}

#[test]
fn habit_reads_start_property_before_habit_property() {
    let (mut shell, fs) = make_shell_with_vault_on(UiLanguage::Pl, date(2026, 12, 22));

    fs.write_file(
        "/vault/Nawyki.md",
        concat!(
            "- Bieganie\n",
            "  start:: 2026-12-16\n",
            "  habit:: co 2 dni\n",
            "- Pływanie\n",
            "  od:: [[2026-12-10]]\n",
            "  habit:: co miesiąc 15.\n",
        )
        .as_bytes(),
        None,
    );
    fs.write_file(
        "/vault/journals/2026-12-18.md",
        b"- [x] Bieganie #nawyk\n",
        None,
    );
    fs.write_file(
        "/vault/journals/2026-12-20.md",
        b"- [x] Bieganie #nawyk\n",
        None,
    );
    fs.write_file(
        "/vault/journals/2026-12-22.md",
        b"- [x] Bieganie #nawyk\n",
        None,
    );
    shell
        .handle_rpc("vault.open", json!({ "path": "/vault" }))
        .unwrap();

    let summary: HabitsSummaryResult =
        serde_json::from_value(shell.handle_rpc("habits.summary", json!({})).unwrap()).unwrap();
    let run = summary
        .habits
        .iter()
        .find(|h| h.name == "Bieganie")
        .unwrap();
    // 2026-12-16 missed, 18/20/22 done -> 3/4 = 75%, first scheduled date = 2026-12-16.
    assert_eq!(run.streak, 3);
    assert_eq!(run.completion_rate, Some(75));
    assert_eq!(
        run.scheduled_dates
            .as_deref()
            .and_then(|d| d.first())
            .map(String::as_str),
        Some("2026-12-16")
    );

    let swim = summary
        .habits
        .iter()
        .find(|h| h.name == "Pływanie")
        .unwrap();
    // 2026-12-15 was due after `od:: [[2026-12-10]]` and missed -> 0%, scheduled_dates = [2026-12-15].
    assert_eq!(swim.completion_rate, Some(0));
    assert_eq!(
        swim.scheduled_dates.as_deref(),
        Some(&["2026-12-15".to_string()][..])
    );
}

#[test]
fn a_habit_added_again_keeps_the_schedule_chosen_in_the_form() {
    let (mut shell, fs) = make_shell_with_vault(UiLanguage::Pl);
    fs.write_file(
        "/vault/Nawyki.md",
        "- Bieg żółwia\n  habit:: codziennie\n".as_bytes(),
        None,
    );
    shell
        .handle_rpc("vault.open", json!({ "path": "/vault" }))
        .unwrap();
    let habit = |shell: &mut AppShell| {
        let summary: HabitsSummaryResult =
            serde_json::from_value(shell.handle_rpc("habits.summary", json!({})).unwrap()).unwrap();
        summary.habits.into_iter().next()
    };

    let id = habit(&mut shell).unwrap().id;
    shell
        .handle_rpc("habits.delete", json!({ "habitId": id }))
        .unwrap();
    assert!(habit(&mut shell).is_none());

    // Its old definition is still in the note, before the one the form adds.
    shell
        .handle_rpc(
            "habits.create",
            json!({ "name": "Bieg żółwia", "scheduleKind": "weekdays", "weekdays": [1, 3] }),
        )
        .unwrap();
    let again = habit(&mut shell).unwrap();
    assert_eq!(
        again.schedule_kind,
        brulion_app_shell::HabitScheduleKind::Weekdays
    );
    assert_eq!(again.weekdays, vec![1, 3]);
}

#[test]
fn journal_checks_added_outside_the_view_count_towards_start_and_streak() {
    let (mut shell, fs) = make_shell_with_vault_on(UiLanguage::Pl, date(2026, 12, 9));
    shell
        .handle_rpc("vault.open", json!({ "path": "/vault" }))
        .unwrap();
    let made: HabitsToggleResult = serde_json::from_value(
        shell
            .handle_rpc(
                "habits.create",
                json!({ "name": "Joga", "scheduleKind": "daily" }),
            )
            .unwrap(),
    )
    .unwrap();
    for day in 7..=9 {
        shell
            .handle_rpc(
                "habits.log",
                json!({ "habitId": made.habit.id, "date": format!("2026-12-0{day}"), "state": "done" }),
            )
            .unwrap();
    }
    for day in 1..=6 {
        fs.write_file(
            &format!("/vault/journals/2026-12-0{day}.md"),
            b"- [x] Joga #nawyk\n",
            None,
        );
    }
    shell
        .handle_rpc("vault.open", json!({ "path": "/vault" }))
        .unwrap();

    let summary: HabitsSummaryResult =
        serde_json::from_value(shell.handle_rpc("habits.summary", json!({})).unwrap()).unwrap();
    // Days 1..=6 were written directly into the journal and days 7..=9 via habits.log: all 9 count.
    assert_eq!(summary.habits[0].streak, 9);
    assert_eq!(summary.habits[0].completion_rate, Some(100));
}

#[test]
fn a_habit_in_the_first_line_of_its_block_takes_no_start_from_the_block_above() {
    let (mut shell, fs) = make_shell_with_vault_on(UiLanguage::Pl, date(2026, 12, 22));
    fs.write_file(
        "/vault/Nawyki.md",
        "- Projekt\n  start:: 2026-01-01\n- Bieg\n  habit:: codziennie\n".as_bytes(),
        None,
    );
    shell
        .handle_rpc("vault.open", json!({ "path": "/vault" }))
        .unwrap();
    let summary: HabitsSummaryResult =
        serde_json::from_value(shell.handle_rpc("habits.summary", json!({})).unwrap()).unwrap();
    let run = summary.habits.iter().find(|h| h.name == "Bieg").unwrap();
    // Nothing recorded and no `start::`: it starts today, so there is no rate yet.
    assert_eq!(run.completion_rate, None);

    // Inline `habit::` in the first line of a block is prose, not a habit definition.
    fs.write_file(
        "/vault/Nawyki.md",
        "- Projekt\n  start:: 2026-01-01\n- Bieg habit:: codziennie\n".as_bytes(),
        None,
    );
    shell
        .handle_rpc("vault.open", json!({ "path": "/vault" }))
        .unwrap();
    let summary: HabitsSummaryResult =
        serde_json::from_value(shell.handle_rpc("habits.summary", json!({})).unwrap()).unwrap();
    assert!(summary.habits.is_empty(), "{:?}", summary.habits);
}

/// The habits of the notebook opened again, by name: kind, times a week, weekdays, interval.
fn schedules_after_opening(shell: &mut AppShell) -> Vec<(String, String)> {
    shell
        .handle_rpc("vault.open", json!({ "path": "/vault" }))
        .unwrap();
    let summary: HabitsSummaryResult =
        serde_json::from_value(shell.handle_rpc("habits.summary", json!({})).unwrap()).unwrap();
    let mut out: Vec<(String, String)> = summary
        .habits
        .into_iter()
        .map(|h| {
            let schedule = format!(
                "{:?} {}x {:?} {:?}",
                h.schedule_kind, h.target_per_week, h.weekdays, h.schedule_interval
            );
            (h.name, schedule)
        })
        .collect();
    out.sort();
    out
}

fn tick(shell: &mut AppShell, name: &str) {
    let summary: HabitsSummaryResult =
        serde_json::from_value(shell.handle_rpc("habits.summary", json!({})).unwrap()).unwrap();
    let habit = summary.habits.iter().find(|h| h.name == name).unwrap();
    shell
        .handle_rpc("habits.toggle", json!({ "habitId": habit.id }))
        .unwrap();
}

/// `.brulion/habits.json` written by a synced device with Brulion 0.53.0 after `change`: only the
/// fields that version knows are left of a habit, `deletedIds` stays as it was.
fn saved_by_0_53_0(fs: &MemFs, change: impl Fn(&mut serde_json::Value)) {
    let raw = fs
        .read("/vault/.brulion/habits.json", 1_000_000)
        .unwrap()
        .unwrap();
    let mut store: serde_json::Value = serde_json::from_slice(&raw).unwrap();
    for habit in store["habits"].as_array_mut().unwrap() {
        habit.as_object_mut().unwrap().retain(|field, _| {
            [
                "id",
                "name",
                "targetPerWeek",
                "scheduleKind",
                "weekdays",
                "kind",
                "targetValue",
                "unit",
                "completedDates",
                "skippedDates",
                "valuesByDate",
            ]
            .contains(&field.as_str())
        });
        change(habit);
    }
    store
        .as_object_mut()
        .unwrap()
        .retain(|field, _| field == "habits" || field == "deletedIds");
    fs.write_file(
        "/vault/.brulion/habits.json",
        &serde_json::to_vec_pretty(&store).unwrap(),
        None,
    );
}

fn expect_schedules(expected: &[(&str, &str)]) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = expected
        .iter()
        .map(|(name, schedule)| ((*name).to_string(), (*schedule).to_string()))
        .collect();
    out.sort();
    out
}

#[test]
fn a_schedule_chosen_in_the_form_of_0_53_0_survives_the_update() {
    // The note's text, what 0.53.0 (the last one: 0.43.0) kept for it, what counts now.
    let cases = [
        // Chosen in the form: 0.53.0 changed habits.json alone.
        (
            "Joga",
            "codziennie",
            ("weekdays", 3, json!([1, 3, 5])),
            "Weekdays 3x [1, 3, 5] None",
        ),
        (
            "Bieg żółwia",
            "pn, śr, pt",
            ("daily", 7, json!([])),
            "Daily 7x [] None",
        ),
        // (0.53.0 read "3 times a week" there.)
        (
            "Gęśla",
            "co 3 tygodnie",
            ("daily", 7, json!([])),
            "Daily 7x [] None",
        ),
        // Made in the form, with the same schedule in the note.
        (
            "Pływanie",
            "3 razy w tygodniu",
            ("timesPerWeek", 3, json!([])),
            "TimesPerWeek 3x [] None",
        ),
        // Found in the note and misread: the note counts, now that it is understood.
        (
            "Podlewanie",
            "co 2 dni",
            ("daily", 7, json!([])),
            "EveryNDays 0x [] Some(2)",
        ),
        (
            "Śmieci",
            "co 2 tygodnie w poniedziałek",
            ("timesPerWeek", 2, json!([])),
            "Weekdays 0x [1] Some(2)",
        ),
        (
            "Okna",
            "co 3 tygodnie",
            ("timesPerWeek", 3, json!([])),
            "TimesPerPeriod 0x [] Some(3)",
        ),
        (
            "Źle zapisane",
            "every other Tuesday",
            ("weekdays", 1, json!([2])),
            "Invalid 0x [] None",
        ),
        (
            "Czytanie",
            "2 razy w tygodniu",
            ("daily", 2, json!([])),
            "TimesPerWeek 2x [] None",
        ),
    ];
    let (mut shell, fs) = make_shell_with_vault(UiLanguage::Pl);
    let note: String = cases
        .iter()
        .map(|(name, text, ..)| format!("- {name}\n  habit:: {text}\n"))
        .collect();
    fs.write_file("/vault/Nawyki.md", note.as_bytes(), None);
    let habits: Vec<serde_json::Value> = cases
        .iter()
        .enumerate()
        .map(|(i, (name, _, (kind, target, weekdays), _))| {
            json!({
                "id": format!("hab-{i}"),
                "name": name,
                "targetPerWeek": target,
                "scheduleKind": kind,
                "weekdays": weekdays,
                "kind": "boolean",
                "targetValue": null,
                "unit": null,
                "completedDates": ["2026-12-07"],
                "skippedDates": [],
                "valuesByDate": {}
            })
        })
        .collect();
    fs.mkdir_p("/vault/.brulion");
    fs.write_file(
        "/vault/.brulion/habits.json",
        &serde_json::to_vec_pretty(&json!({ "habits": habits })).unwrap(),
        None,
    );
    let expected: Vec<(&str, &str)> = cases.iter().map(|c| (c.0, c.3)).collect();
    let expected = expect_schedules(&expected);

    assert_eq!(schedules_after_opening(&mut shell), expected);
    tick(&mut shell, "Joga");
    assert_eq!(schedules_after_opening(&mut shell), expected);
    // A synced device that still has 0.53.0 ticks too, again and again.
    for _ in 0..2 {
        saved_by_0_53_0(&fs, |_| {});
        assert_eq!(schedules_after_opening(&mut shell), expected);
        tick(&mut shell, "Joga");
        assert_eq!(schedules_after_opening(&mut shell), expected);
    }
    let after = fs.read("/vault/Nawyki.md", 1_000_000).unwrap().unwrap();
    assert_eq!(after, note.as_bytes());
}

#[test]
fn a_synced_0_53_0_undoes_neither_a_choice_in_the_form_nor_a_change_in_the_note() {
    let (mut shell, fs) = make_shell_with_vault(UiLanguage::Pl);
    let write_note = |jogging: &str| {
        let note = format!(
            "- Źle zapisane\n  habit:: every other Tuesday\n- Podlewanie\n  habit:: co 2 dni\n- Bieg żółwia\n  habit:: {jogging}\n"
        );
        fs.write_file("/vault/Nawyki.md", note.as_bytes(), None);
    };
    write_note("codziennie");
    shell
        .handle_rpc("vault.open", json!({ "path": "/vault" }))
        .unwrap();
    let summary: HabitsSummaryResult =
        serde_json::from_value(shell.handle_rpc("habits.summary", json!({})).unwrap()).unwrap();
    let id = |name: &str| {
        let habit = summary.habits.iter().find(|h| h.name == name).unwrap();
        habit.id.clone()
    };
    let (wrong, watering, jogging) = (id("Źle zapisane"), id("Podlewanie"), id("Bieg żółwia"));

    // Chosen here: what 0.53.0 itself reads in these texts, so only the choice tells them apart.
    let choose = |shell: &mut AppShell, id: &str, kind: &str, weekdays: serde_json::Value| {
        shell
            .handle_rpc(
                "habits.update",
                json!({ "habitId": id, "scheduleKind": kind, "weekdays": weekdays }),
            )
            .unwrap();
    };
    choose(&mut shell, &wrong, "weekdays", json!([2]));
    choose(&mut shell, &watering, "daily", json!([]));
    let tuesday = ("Źle zapisane", "Weekdays 1x [2] None");
    let every_day = ("Podlewanie", "Daily 7x [] None");
    saved_by_0_53_0(&fs, |_| {});
    assert_eq!(
        schedules_after_opening(&mut shell),
        expect_schedules(&[tuesday, every_day, ("Bieg żółwia", "Daily 7x [] None")])
    );

    // The note is changed while the record of the other device still has its old schedule.
    write_note("pn, śr, pt");
    let changed = expect_schedules(&[
        tuesday,
        every_day,
        ("Bieg żółwia", "Weekdays 3x [1, 3, 5] None"),
    ]);
    assert_eq!(schedules_after_opening(&mut shell), changed);
    tick(&mut shell, "Bieg żółwia");
    saved_by_0_53_0(&fs, |_| {});
    assert_eq!(schedules_after_opening(&mut shell), changed);

    // Chosen in the form of the other device.
    saved_by_0_53_0(&fs, |habit| {
        if habit["id"] == jogging.as_str() {
            habit["scheduleKind"] = json!("timesPerWeek");
            habit["targetPerWeek"] = json!(2);
            habit["weekdays"] = json!([]);
        }
    });
    let twice = expect_schedules(&[
        tuesday,
        every_day,
        ("Bieg żółwia", "TimesPerWeek 2x [] None"),
    ]);
    assert_eq!(schedules_after_opening(&mut shell), twice);
    tick(&mut shell, "Bieg żółwia");
    write_note("co 2 dni");
    assert_eq!(schedules_after_opening(&mut shell), twice);

    // The same as in the note again: from here on the note counts.
    write_note("wt, czw");
    choose(&mut shell, &jogging, "weekdays", json!([2, 4]));
    let note_again = expect_schedules(&[
        tuesday,
        every_day,
        ("Bieg żółwia", "Weekdays 2x [2, 4] None"),
    ]);
    assert_eq!(schedules_after_opening(&mut shell), note_again);
    tick(&mut shell, "Bieg żółwia");
    write_note("co 2 dni");
    assert_eq!(
        schedules_after_opening(&mut shell),
        expect_schedules(&[
            tuesday,
            every_day,
            ("Bieg żółwia", "EveryNDays 0x [] Some(2)")
        ])
    );

    // A deleted habit leaves only its tombstones.
    shell
        .handle_rpc("habits.delete", json!({ "habitId": jogging }))
        .unwrap();
    let raw = fs
        .read("/vault/.brulion/habits.json", 1_000_000)
        .unwrap()
        .unwrap();
    let store: serde_json::Value = serde_json::from_slice(&raw).unwrap();
    let mut left = [
        jogging,
        "name:bieg zolwia".to_string(),
        format!("schedule:{watering}:form"),
        format!("schedule:{wrong}:form"),
    ];
    left.sort();
    assert_eq!(store["deletedIds"], json!(left));
}

/// The file for 0.53.0 has the same days for "every 2 weeks on Monday" and "every Monday".
#[test]
fn every_monday_chosen_in_the_form_is_not_the_notes_every_second_one() {
    let (mut shell, fs) = make_shell_with_vault(UiLanguage::Pl);
    let note = "- Mycie okien w łazience\n  habit:: co 2 tygodnie w poniedziałek\n";
    fs.write_file("/vault/Nawyki.md", note.as_bytes(), None);
    shell
        .handle_rpc("vault.open", json!({ "path": "/vault" }))
        .unwrap();
    let name = "Mycie okien w łazience";
    let every_second = expect_schedules(&[(name, "Weekdays 0x [1] Some(2)")]);
    assert_eq!(schedules_after_opening(&mut shell), every_second);
    let summary: HabitsSummaryResult =
        serde_json::from_value(shell.handle_rpc("habits.summary", json!({})).unwrap()).unwrap();
    shell
        .handle_rpc(
            "habits.update",
            json!({ "habitId": summary.habits[0].id, "scheduleKind": "weekdays", "weekdays": [1] }),
        )
        .unwrap();
    let every_monday = expect_schedules(&[(name, "Weekdays 1x [1] None")]);
    assert_eq!(schedules_after_opening(&mut shell), every_monday);
    saved_by_0_53_0(&fs, |_| {});
    assert_eq!(schedules_after_opening(&mut shell), every_monday);
}

#[test]
fn a_habit_made_in_the_form_follows_its_note_from_the_start() {
    let (mut shell, fs) = make_shell_with_vault(UiLanguage::Pl);
    shell
        .handle_rpc("vault.open", json!({ "path": "/vault" }))
        .unwrap();
    shell
        .handle_rpc(
            "habits.create",
            json!({ "name": "Gęśla jaźń", "scheduleKind": "daily", "writeToMarkdown": true }),
        )
        .unwrap();
    // Changed in the note before anything else is written to habits.json.
    let made = fs.read("/vault/Nawyki.md", 1_000_000).unwrap().unwrap();
    let note = String::from_utf8(made).unwrap();
    assert!(note.contains("- Gęśla jaźń\n  habit:: codziennie"));
    fs.write_file(
        "/vault/Nawyki.md",
        note.replace("codziennie", "3 razy w tygodniu").as_bytes(),
        None,
    );
    let followed = ("Gęśla jaźń", "TimesPerWeek 3x [] None");
    assert_eq!(
        schedules_after_opening(&mut shell),
        expect_schedules(&[followed])
    );

    // Made in the form alone: a definition written later does not take its schedule away.
    shell
        .handle_rpc(
            "habits.create",
            json!({ "name": "Łyżwy", "scheduleKind": "weekdays", "weekdays": [6, 7] }),
        )
        .unwrap();
    fs.write_file(
        "/vault/Zima.md",
        "- Łyżwy\n  habit:: codziennie\n".as_bytes(),
        None,
    );
    assert_eq!(
        schedules_after_opening(&mut shell),
        expect_schedules(&[followed, ("Łyżwy", "Weekdays 2x [6, 7] None")])
    );
}

#[test]
fn a_property_with_polish_letters_hides_no_start() {
    // "powód" also as macOS writes it, the accent as a letter of its own.
    for reason in ["powód", "powo\u{301}d", "größe"] {
        for note in [
            format!("- Bieganie\n  habit:: co 2 dni\n  {reason}:: zdrowie\n  start:: 2026-12-16\n"),
            format!("- Bieganie\n  start:: 2026-12-16\n  {reason}:: zdrowie\n  habit:: co 2 dni\n"),
        ] {
            let (mut shell, fs) = make_shell_with_vault_on(UiLanguage::Pl, date(2026, 12, 23));
            fs.write_file("/vault/Nawyki.md", note.as_bytes(), None);
            fs.mkdir_p("/vault/journals");
            for day in [19, 21, 23] {
                fs.write_file(
                    &format!("/vault/journals/2026-12-{day}.md"),
                    b"- [x] Bieganie #nawyk\n",
                    None,
                );
            }
            shell
                .handle_rpc("vault.open", json!({ "path": "/vault" }))
                .unwrap();
            let summary: HabitsSummaryResult =
                serde_json::from_value(shell.handle_rpc("habits.summary", json!({})).unwrap())
                    .unwrap();
            assert_eq!(summary.habits.len(), 1, "{note}");
            let run = &summary.habits[0];
            // As the plugin counts it: due on 16, 18, 20 and 22 December, never done then.
            assert_eq!(
                (run.name.as_str(), run.streak, run.completion_rate),
                ("Bieganie", 0, Some(0)),
                "{note}"
            );
        }
    }
}

#[test]
fn a_day_with_a_done_and_a_skipped_check_is_a_done_day_only() {
    let (mut shell, fs) = make_shell_with_vault_on(UiLanguage::Pl, date(2026, 12, 23));
    fs.write_file(
        "/vault/Nawyki.md",
        "- Żeglarstwo\n  habit:: 2 razy w tygodniu\n  start:: 2026-12-07\n".as_bytes(),
        None,
    );
    fs.mkdir_p("/vault/journals");
    for day in ["08", "15"] {
        fs.write_file(
            &format!("/vault/journals/2026-12-{day}.md"),
            "- [x] Żeglarstwo #nawyk\n- [-] Żeglarstwo #nawyk\n".as_bytes(),
            None,
        );
    }
    fs.write_file(
        "/vault/journals/2026-12-22.md",
        "- [-] Żeglarstwo #nawyk\n".as_bytes(),
        None,
    );
    shell
        .handle_rpc("vault.open", json!({ "path": "/vault" }))
        .unwrap();
    let summary: HabitsSummaryResult =
        serde_json::from_value(shell.handle_rpc("habits.summary", json!({})).unwrap()).unwrap();
    let sail = &summary.habits[0];
    // Two weeks with one of the two times each: both missed.
    assert_eq!(
        (sail.streak, sail.best_streak, sail.completion_rate),
        (0, 0, Some(0))
    );
    assert_eq!(sail.completed_dates, ["2026-12-08", "2026-12-15"]);
    assert_eq!(sail.skipped_dates, ["2026-12-22"]);
}

#[test]
fn flashcards_settings_review_log_stats_and_fsrs_fit() {
    let (mut shell, _fs) = make_shell_with_vault(UiLanguage::En);

    // Configure bold cloze + type-answer mode.
    let saved_cfg: FlashcardsSettingsDto = serde_json::from_value(
        shell
            .handle_rpc(
                "flashcards.saveSettings",
                json!({ "typeAnswer": true, "clozeBold": true }),
            )
            .unwrap(),
    )
    .unwrap();
    assert!(saved_cfg.type_answer);
    assert!(saved_cfg.cloze_bold);

    // Create a note with basic `::` card and bold `**cloze**` card.
    let created = shell
        .handle_rpc("page.create", json!({ "title": "Geography" }))
        .unwrap();
    let page_id = created["id"].as_str().unwrap().to_owned();
    shell
        .handle_rpc(
            "page.write",
            json!({
                "pageId": &page_id,
                "content": "#flashcards/world\n\n- Capital of Peru :: Lima\n- The longest river in Africa is **Nile**\n"
            }),
        )
        .unwrap();

    let due: FlashcardsDueResult =
        serde_json::from_value(shell.handle_rpc("flashcards.due", json!({})).unwrap()).unwrap();
    assert_eq!(due.cards.len(), 2);
    assert_eq!(due.cards[0].interval_previews.len(), 4);

    // Review first card as Good (3) -> appends monthly review log & updates stats.
    shell
        .handle_rpc(
            "flashcards.review",
            json!({ "cardId": due.cards[0].id, "rating": 3 }),
        )
        .unwrap();

    let stats: FlashcardsStatsResult =
        serde_json::from_value(shell.handle_rpc("flashcards.stats", json!({})).unwrap()).unwrap();
    assert_eq!(stats.total_cards, 2);
    assert_eq!(stats.reviewed_today, 1);
    assert_eq!(stats.retention_30d_pct, 100.0);
    assert_eq!(stats.logged_reviews, 1);

    // Fitting with 1 review returns clear not-enough-reviews report without crashing.
    let fit_res: FlashcardsFitResult = serde_json::from_value(
        shell
            .handle_rpc("flashcards.fitFsrs", json!({ "fromDefaults": false }))
            .unwrap(),
    )
    .unwrap();
    assert!(!fit_res.fitted);
    assert_eq!(fit_res.needed, 64);

    // Resetting to defaults always succeeds cleanly.
    let reset_res: FlashcardsFitResult = serde_json::from_value(
        shell
            .handle_rpc("flashcards.fitFsrs", json!({ "resetToDefaults": true }))
            .unwrap(),
    )
    .unwrap();
    assert!(reset_res.reset);
    assert_eq!(reset_res.weights.len(), 21);
}

#[test]
fn gym_workouts_plans_auto_progression_1rm_volume_and_weight_trend() {
    let (mut shell, _fs) = make_shell_with_vault(UiLanguage::En);

    // Command `go-gym` navigates to DestinationKind::Gym.
    let nav = shell
        .handle_rpc("commands.run", json!({ "commandId": "go-gym" }))
        .unwrap();
    assert_eq!(
        serde_json::from_value::<DestinationKind>(nav["navigate"]["destination"].clone()).unwrap(),
        DestinationKind::Gym
    );

    // Create a workout plan page.
    let plan_page = shell
        .handle_rpc("page.create", json!({ "title": "Full Body A" }))
        .unwrap();
    let plan_id = plan_page["id"].as_str().unwrap().to_owned();
    shell
        .handle_rpc(
            "page.write",
            json!({
                "pageId": &plan_id,
                "content": "tags:: workout-plan\nrest:: 3 min\n\n- [[Back Squat]] 3×5\n  progression:: +2.5 kg\n- [[Bench Press]] 3×8\n"
            }),
        )
        .unwrap();

    // Log a historical session yesterday (2026-12-08) completing 3×5 at 100 kg so auto-progression
    // suggests 102.5 kg today!
    let hist: GymMutationResult = serde_json::from_value(
        shell
            .handle_rpc(
                "gym.logSet",
                json!({
                    "exercise": "Back Squat",
                    "weight": 100.0,
                    "reps": 5,
                    "setsCount": 3,
                    "date": "2026-12-08"
                }),
            )
            .unwrap(),
    )
    .unwrap();
    assert!(hist.ok);

    // Start plan today -> Back Squat should be prefilled at 102.5 kg!
    let started: GymMutationResult = serde_json::from_value(
        shell
            .handle_rpc("gym.startPlan", json!({ "planPageId": &plan_id }))
            .unwrap(),
    )
    .unwrap();
    assert_eq!(started.summary.today_workouts.len(), 1);
    let squat = started.summary.today_workouts[0]
        .exercises
        .iter()
        .find(|e| e.name == "Back Squat")
        .expect("Back Squat present in started plan");
    assert_eq!(squat.last_weight, Some(102.5));
    assert!(!squat.done);

    // Toggle exercise done and verify 1RM & muscle volume update.
    let toggled: GymMutationResult = serde_json::from_value(
        shell
            .handle_rpc(
                "gym.toggleExercise",
                json!({ "pageId": &squat.page_id, "line": squat.line, "done": true }),
            )
            .unwrap(),
    )
    .unwrap();
    assert!(
        toggled
            .summary
            .progress
            .iter()
            .any(|p| p.name == "Back Squat" && p.pr_weight >= 102.5 && p.pr_1rm > 115.0)
    );
    assert!(
        toggled
            .summary
            .volume
            .iter()
            .any(|v| v.muscle == "quadriceps" && v.this_week_sets >= 6.0)
    );

    // Log two weigh-ins and check Hacker's Diet trend.
    shell
        .handle_rpc(
            "gym.logWeight",
            json!({ "weight": 80.0, "date": "2026-12-08", "note": "morning" }),
        )
        .unwrap();
    let w2: GymMutationResult = serde_json::from_value(
        shell
            .handle_rpc(
                "gym.logWeight",
                json!({ "weight": 82.0, "bodyFatPct": 16.5, "date": "2026-12-09" }),
            )
            .unwrap(),
    )
    .unwrap();
    let summary: GymSummaryResult = w2.summary;
    assert_eq!(summary.weigh_ins.len(), 2);
    // 1 day gap: 80.0 + 0.1 * (82.0 - 80.0) = 80.2
    assert_eq!(summary.weigh_ins[1].trend, 80.2);
    assert_eq!(summary.weigh_ins[1].body_fat_pct, Some(16.5));
}

#[test]
fn gym_recognizes_german_trainingsplan_tag() {
    let (mut shell, _fs) = make_shell_with_vault(UiLanguage::De);
    let de_plan = shell
        .handle_rpc("page.create", json!({ "title": "Ganzkörper A" }))
        .unwrap();
    let de_plan_id = de_plan["id"].as_str().unwrap().to_owned();
    shell
        .handle_rpc(
            "page.write",
            json!({
                "pageId": &de_plan_id,
                "content": "tags:: #trainingsplan\nrest:: 2 min\n\n- [[Kniebeuge]] 3×5\n"
            }),
        )
        .unwrap();

    let summary: GymSummaryResult = serde_json::from_value(
        shell
            .handle_rpc("gym.summary", json!({ "weeks": 4 }))
            .unwrap(),
    )
    .unwrap();
    assert!(
        summary
            .plans
            .iter()
            .any(|p| p.page_id == de_plan_id && p.title == "Ganzkörper A"),
        "expected German #trainingsplan page to appear in gym.summary plans: {:?}",
        summary.plans
    );
}

#[test]
fn habit_tick_skip_clear_and_number_write_to_journal_and_preserve_bytes() {
    let (mut shell, fs) = make_shell_with_vault_on(UiLanguage::Pl, date(2026, 12, 9));
    fs.write_file(
        "/vault/Nawyki.md",
        "- Medytacja\n  habit:: codziennie\n".as_bytes(),
        None,
    );
    fs.write_file(
        "/vault/Czytanie.md",
        "habit:: codziennie\n".as_bytes(),
        None,
    );
    fs.mkdir_p("/vault/journals");
    fs.write_file(
        "/vault/journals/2026-12-09.md",
        "- Intro\r\n- [x] Inny #nawyk \u{2705} 2026-12-09\r\n- Footer\r\n".as_bytes(),
        None,
    );
    shell
        .handle_rpc("vault.open", json!({ "path": "/vault" }))
        .unwrap();

    // Open today's journal in an editor session so we verify it stays synchronized.
    shell
        .handle_rpc("editor.open", json!({ "pageId": "journals/2026-12-09.md" }))
        .unwrap();

    let summary: HabitsSummaryResult =
        serde_json::from_value(shell.handle_rpc("habits.summary", json!({})).unwrap()).unwrap();
    let med_id = summary
        .habits
        .iter()
        .find(|h| h.name == "Medytacja")
        .unwrap()
        .id
        .clone();
    let read_id = summary
        .habits
        .iter()
        .find(|h| h.name == "Czytanie")
        .unwrap()
        .id
        .clone();

    // 1. Tick today -> inserted right after the last habit check, CRLF and surrounding bytes intact.
    shell
        .handle_rpc(
            "habits.log",
            json!({ "habitId": &med_id, "date": "2026-12-09", "state": "done" }),
        )
        .unwrap();
    let read_text = |p: &str| String::from_utf8(fs.read(p, 1_000_000).unwrap().unwrap()).unwrap();
    assert_eq!(
        read_text("/vault/journals/2026-12-09.md"),
        "- Intro\r\n- [x] Inny #nawyk \u{2705} 2026-12-09\r\n- [x] Medytacja #nawyk \u{2705} 2026-12-09\r\n- Footer\r\n"
    );

    // 2. Idempotent done -> no duplicate line.
    shell
        .handle_rpc(
            "habits.log",
            json!({ "habitId": &med_id, "date": "2026-12-09", "state": "done" }),
        )
        .unwrap();
    assert_eq!(
        read_text("/vault/journals/2026-12-09.md")
            .matches("Medytacja")
            .count(),
        1
    );

    // 3. Page habit tick -> written as [[Czytanie]] after Medytacja.
    shell
        .handle_rpc("habits.toggle", json!({ "habitId": &read_id }))
        .unwrap();
    assert_eq!(
        read_text("/vault/journals/2026-12-09.md"),
        "- Intro\r\n- [x] Inny #nawyk \u{2705} 2026-12-09\r\n- [x] Medytacja #nawyk \u{2705} 2026-12-09\r\n- [x] [[Czytanie]] #nawyk \u{2705} 2026-12-09\r\n- Footer\r\n"
    );

    // Verify open editor session reflects the updated journal text.
    let editor_state = shell
        .handle_rpc(
            "editor.blocks",
            json!({ "pageId": "journals/2026-12-09.md" }),
        )
        .unwrap();
    assert!(
        editor_state["source"]
            .as_str()
            .is_some_and(|s| s.contains("- [x] [[Czytanie]] #nawyk")),
        "expected open editor session to contain synced page-habit check: {editor_state}"
    );

    // 4. Skip today -> updates existing check in place.
    let skipped: HabitsToggleResult = serde_json::from_value(
        shell
            .handle_rpc(
                "habits.log",
                json!({ "habitId": &med_id, "date": "2026-12-09", "state": "skipped" }),
            )
            .unwrap(),
    )
    .unwrap();
    assert!(
        skipped
            .habit
            .skipped_dates
            .contains(&"2026-12-09".to_string())
    );
    assert!(!skipped.habit.completed_today);
    assert_eq!(
        read_text("/vault/journals/2026-12-09.md"),
        "- Intro\r\n- [x] Inny #nawyk \u{2705} 2026-12-09\r\n- [-] Medytacja #nawyk \u{274c} 2026-12-09\r\n- [x] [[Czytanie]] #nawyk \u{2705} 2026-12-09\r\n- Footer\r\n"
    );

    // 5. Clear today -> sets check back to [ ] and removes date marker.
    let cleared: HabitsToggleResult = serde_json::from_value(
        shell
            .handle_rpc(
                "habits.log",
                json!({ "habitId": &med_id, "date": "2026-12-09", "state": "clear" }),
            )
            .unwrap(),
    )
    .unwrap();
    assert!(!cleared.habit.completed_today);
    assert!(
        !cleared
            .habit
            .skipped_dates
            .contains(&"2026-12-09".to_string())
    );
    assert_eq!(
        read_text("/vault/journals/2026-12-09.md"),
        "- Intro\r\n- [x] Inny #nawyk \u{2705} 2026-12-09\r\n- [ ] Medytacja #nawyk\r\n- [x] [[Czytanie]] #nawyk \u{2705} 2026-12-09\r\n- Footer\r\n"
    );

    // 6. Past day with no journal: clear writes nothing; done and skip create the daily note
    //    with today's date in the status marker per docs/SYNTAX.md.
    shell
        .handle_rpc(
            "habits.log",
            json!({ "habitId": &med_id, "date": "2026-12-05", "state": "clear" }),
        )
        .unwrap();
    assert!(fs.file("/vault/journals/2026-12-05.md").is_none());

    shell
        .handle_rpc(
            "habits.log",
            json!({ "habitId": &med_id, "date": "2026-12-05", "state": "done" }),
        )
        .unwrap();
    assert_eq!(
        read_text("/vault/journals/2026-12-05.md"),
        "- [x] Medytacja #nawyk \u{2705} 2026-12-09\n"
    );

    shell
        .handle_rpc(
            "habits.log",
            json!({ "habitId": &med_id, "date": "2026-12-04", "state": "skipped" }),
        )
        .unwrap();
    assert_eq!(
        read_text("/vault/journals/2026-12-04.md"),
        "- [-] Medytacja #nawyk \u{274c} 2026-12-09\n"
    );

    // 7. Numeric habit: partial value records value without marking done; meeting target writes
    //    [x] to journal; lowering below target or logging 0 clears the journal check back to [ ].
    let water: HabitsToggleResult = serde_json::from_value(
        shell
            .handle_rpc(
                "habits.create",
                json!({
                    "name": "Woda",
                    "scheduleKind": "daily",
                    "kind": "numeric",
                    "targetValue": 8,
                    "unit": "szklanek",
                }),
            )
            .unwrap(),
    )
    .unwrap();
    let water_id = water.habit.id;

    let partial: HabitsToggleResult = serde_json::from_value(
        shell
            .handle_rpc(
                "habits.log",
                json!({ "habitId": &water_id, "date": "2026-12-09", "value": 4 }),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(partial.habit.today_value, Some(4.0));
    assert!(!partial.habit.completed_today);
    assert!(!read_text("/vault/journals/2026-12-09.md").contains("Woda"));

    let full: HabitsToggleResult = serde_json::from_value(
        shell
            .handle_rpc(
                "habits.log",
                json!({ "habitId": &water_id, "date": "2026-12-09", "value": 8 }),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(full.habit.today_value, Some(8.0));
    assert!(full.habit.completed_today);
    assert!(
        read_text("/vault/journals/2026-12-09.md")
            .contains("- [x] Woda #nawyk \u{2705} 2026-12-09\r\n")
    );

    let lowered: HabitsToggleResult = serde_json::from_value(
        shell
            .handle_rpc(
                "habits.log",
                json!({ "habitId": &water_id, "date": "2026-12-09", "value": 6 }),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(lowered.habit.today_value, Some(6.0));
    assert!(!lowered.habit.completed_today);
    assert!(read_text("/vault/journals/2026-12-09.md").contains("- [ ] Woda #nawyk\r\n"));

    let reset: HabitsToggleResult = serde_json::from_value(
        shell
            .handle_rpc(
                "habits.log",
                json!({ "habitId": &water_id, "date": "2026-12-09", "value": 0 }),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(reset.habit.today_value, None);
    assert!(!reset.habit.completed_today);
    assert!(read_text("/vault/journals/2026-12-09.md").contains("- [ ] Woda #nawyk\r\n"));

    // 8. English UI language writes #habit.
    let (mut en_shell, en_fs) = make_shell_with_vault_on(UiLanguage::En, date(2026, 12, 9));
    en_fs.write_file(
        "/vault/Habits.md",
        "- Walk\n  habit:: every day\n".as_bytes(),
        None,
    );
    en_shell
        .handle_rpc("vault.open", json!({ "path": "/vault" }))
        .unwrap();
    let en_summary: HabitsSummaryResult =
        serde_json::from_value(en_shell.handle_rpc("habits.summary", json!({})).unwrap()).unwrap();
    en_shell
        .handle_rpc(
            "habits.toggle",
            json!({ "habitId": &en_summary.habits[0].id }),
        )
        .unwrap();
    let en_journal = String::from_utf8(
        en_fs
            .read("/vault/journals/2026-12-09.md", 1_000_000)
            .unwrap()
            .unwrap(),
    )
    .unwrap();
    assert_eq!(en_journal, "- [x] Walk #habit \u{2705} 2026-12-09\n");
}

#[test]
fn habit_journal_edits_and_deletions_reflect_in_view_and_legacy_habits_json_survives() {
    let (mut shell, fs) = make_shell_with_vault_on(UiLanguage::Pl, date(2026, 12, 9));
    fs.write_file(
        "/vault/Nawyki.md",
        "- Medytacja\n  habit:: codziennie\n".as_bytes(),
        None,
    );
    shell
        .handle_rpc("vault.open", json!({ "path": "/vault" }))
        .unwrap();
    let initial: HabitsSummaryResult =
        serde_json::from_value(shell.handle_rpc("habits.summary", json!({})).unwrap()).unwrap();
    let med_id = initial.habits[0].id.clone();

    // Seed an old `.brulion/habits.json` with three historical ticks that have no journal notes.
    fs.mkdir_p("/vault/.brulion");
    fs.write_file(
        "/vault/.brulion/habits.json",
        serde_json::to_vec_pretty(&json!({
            "habits": [{
                "id": &med_id,
                "name": "Medytacja",
                "targetPerWeek": 7,
                "scheduleKind": "daily",
                "weekdays": [],
                "completedDates": ["2026-12-01", "2026-12-02", "2026-12-03"],
                "skippedDates": [],
                "valuesByDate": {}
            }]
        }))
        .unwrap()
        .as_slice(),
        None,
    );

    // The journal adds 12-05 ([x]); 12-03, done in the view over the skip in its note, stays done.
    fs.mkdir_p("/vault/journals");
    fs.write_file(
        "/vault/journals/2026-12-02.md",
        "- [ ] Medytacja #nawyk\n".as_bytes(),
        None,
    );
    fs.write_file(
        "/vault/journals/2026-12-03.md",
        "- [-] Medytacja #nawyk \u{274c} 2026-12-03\n".as_bytes(),
        None,
    );
    fs.write_file(
        "/vault/journals/2026-12-05.md",
        "- [x] [[Medytacja]] #zdrowie #nawyk\n".as_bytes(),
        None,
    );
    shell
        .handle_rpc("vault.open", json!({ "path": "/vault" }))
        .unwrap();

    let merged: HabitsSummaryResult =
        serde_json::from_value(shell.handle_rpc("habits.summary", json!({})).unwrap()).unwrap();
    let med = &merged.habits[0];
    assert!(med.completed_dates.contains(&"2026-12-01".to_string()));
    // An open check takes no tick of the old file: a journal template that lists the habits puts
    // one into every day, also into those ticked in an older version, which wrote no notes.
    assert!(med.completed_dates.contains(&"2026-12-02".to_string()));
    assert!(!med.skipped_dates.contains(&"2026-12-02".to_string()));
    assert!(med.completed_dates.contains(&"2026-12-03".to_string()));
    assert!(!med.skipped_dates.contains(&"2026-12-03".to_string()));
    assert!(med.completed_dates.contains(&"2026-12-05".to_string()));

    // Tick 2026-12-06 from the view: stored in the journal, its copy in habits.json marked as one.
    shell
        .handle_rpc(
            "habits.toggle",
            json!({ "habitId": &med_id, "date": "2026-12-06" }),
        )
        .unwrap();
    assert!(
        fs.read("/vault/journals/2026-12-06.md", 1_000_000)
            .unwrap()
            .is_some()
    );
    let raw_store: serde_json::Value = serde_json::from_slice(
        &fs.read("/vault/.brulion/habits.json", 1_000_000)
            .unwrap()
            .unwrap(),
    )
    .unwrap();
    let stored_done = raw_store["habits"][0]["completedDates"].as_array().unwrap();
    assert!(stored_done.iter().any(|d| d == "2026-12-01"));
    assert!(stored_done.iter().any(|d| d == "2026-12-06"));
    assert_eq!(
        raw_store["habits"][0]["journalDates"],
        json!({ "2026-12": "05 06" })
    );

    // Deleting the check line in the journal removes 2026-12-06 from the view while legacy 12-01 stays.
    fs.write_file("/vault/journals/2026-12-06.md", b"- Just notes\n", None);
    shell
        .handle_rpc("vault.open", json!({ "path": "/vault" }))
        .unwrap();
    let after_del: HabitsSummaryResult =
        serde_json::from_value(shell.handle_rpc("habits.summary", json!({})).unwrap()).unwrap();
    assert!(
        after_del.habits[0]
            .completed_dates
            .contains(&"2026-12-01".to_string())
    );
    assert!(
        !after_del.habits[0]
            .completed_dates
            .contains(&"2026-12-06".to_string())
    );

    // Clearing a legacy-only date creates no journal file and removes it from habits.json.
    shell
        .handle_rpc(
            "habits.log",
            json!({ "habitId": &med_id, "date": "2026-12-01", "state": "clear" }),
        )
        .unwrap();
    assert!(fs.file("/vault/journals/2026-12-01.md").is_none());
    let after_clear: HabitsSummaryResult =
        serde_json::from_value(shell.handle_rpc("habits.summary", json!({})).unwrap()).unwrap();
    assert!(
        !after_clear.habits[0]
            .completed_dates
            .contains(&"2026-12-01".to_string())
    );
}

#[test]
fn habit_check_clear_updates_all_daily_notes_for_same_day() {
    let (mut shell, fs) = make_shell_with_vault_on(UiLanguage::Pl, date(2026, 12, 9));
    fs.write_file(
        "/vault/Nawyki.md",
        "- Medytacja\n  habit:: codziennie\n".as_bytes(),
        None,
    );
    fs.mkdir_p("/vault/journals");
    fs.mkdir_p("/vault/Journals");
    fs.write_file(
        "/vault/journals/2026-12-08.md",
        "- [x] Medytacja #nawyk \u{2705} 2026-12-08\n".as_bytes(),
        None,
    );
    fs.write_file(
        "/vault/Journals/2026-12-08.md",
        "- [-] Medytacja #nawyk \u{274c} 2026-12-08\n".as_bytes(),
        None,
    );
    shell
        .handle_rpc("vault.open", json!({ "path": "/vault" }))
        .unwrap();
    let summary: HabitsSummaryResult =
        serde_json::from_value(shell.handle_rpc("habits.summary", json!({})).unwrap()).unwrap();
    let med_id = summary.habits[0].id.clone();

    shell
        .handle_rpc(
            "habits.log",
            json!({ "habitId": &med_id, "date": "2026-12-08", "state": "clear" }),
        )
        .unwrap();

    for p in [
        "/vault/journals/2026-12-08.md",
        "/vault/Journals/2026-12-08.md",
    ] {
        let text = String::from_utf8(fs.read(p, 1_000_000).unwrap().unwrap()).unwrap();
        assert_eq!(text, "- [ ] Medytacja #nawyk\n", "{p}");
    }
}

#[test]
fn habit_tick_of_an_encrypted_day_writes_no_plaintext_note() {
    let (mut shell, fs) = make_shell_with_vault_on(UiLanguage::Pl, date(2026, 12, 9));
    fs.write_file(
        "/vault/Nawyki.md",
        "- Medytacja\n  habit:: codziennie\n".as_bytes(),
        None,
    );
    fs.mkdir_p("/vault/journals");
    fs.mkdir_p("/vault/Journals");
    fs.write_file("/vault/journals/2026-12-09.mdenc", b"ciphertext", None);
    fs.write_file("/vault/Journals/2026_12_07.encrypted", b"ciphertext", None);
    shell
        .handle_rpc("vault.open", json!({ "path": "/vault" }))
        .unwrap();
    let summary: HabitsSummaryResult =
        serde_json::from_value(shell.handle_rpc("habits.summary", json!({})).unwrap()).unwrap();
    let med_id = summary.habits[0].id.clone();

    for day in ["2026-12-09", "2026-12-07"] {
        shell
            .handle_rpc(
                "habits.log",
                json!({ "habitId": &med_id, "date": day, "state": "done" }),
            )
            .unwrap();
        assert!(
            fs.file(&format!("/vault/journals/{day}.md")).is_none(),
            "must never write plaintext beside encrypted daily note for {day}"
        );
    }
    // The day is ticked all the same, in habits.json as before: whoever encrypts each evening
    // would otherwise lose the view, and an older tick of such a day could not be taken back.
    let stored: serde_json::Value =
        serde_json::from_slice(&fs.file("/vault/.brulion/habits.json").unwrap()).unwrap();
    assert_eq!(
        stored["habits"][0]["completedDates"],
        json!(["2026-12-07", "2026-12-09"])
    );
}

#[test]
fn habit_deleted_and_readded_sees_existing_journal_checks() {
    let (mut shell, fs) = make_shell_with_vault_on(UiLanguage::Pl, date(2026, 12, 9));
    fs.write_file(
        "/vault/Nawyki.md",
        "- Medytacja\n  habit:: codziennie\n".as_bytes(),
        None,
    );
    shell
        .handle_rpc("vault.open", json!({ "path": "/vault" }))
        .unwrap();
    let initial: HabitsSummaryResult =
        serde_json::from_value(shell.handle_rpc("habits.summary", json!({})).unwrap()).unwrap();
    let med_id = initial.habits[0].id.clone();

    // Tick today into the journal, then delete and re-add the habit.
    shell
        .handle_rpc("habits.toggle", json!({ "habitId": &med_id }))
        .unwrap();
    shell
        .handle_rpc("habits.delete", json!({ "habitId": &med_id }))
        .unwrap();
    shell
        .handle_rpc(
            "habits.create",
            json!({ "name": "Medytacja", "scheduleKind": "daily" }),
        )
        .unwrap();

    let after: HabitsSummaryResult =
        serde_json::from_value(shell.handle_rpc("habits.summary", json!({})).unwrap()).unwrap();
    assert_eq!(after.habits.len(), 1);
    assert!(after.habits[0].completed_today);
    assert!(
        String::from_utf8(
            fs.read("/vault/journals/2026-12-09.md", 1_000_000)
                .unwrap()
                .unwrap()
        )
        .unwrap()
        .contains("- [x] Medytacja #nawyk")
    );
}

#[test]
fn habit_same_tick_from_two_devices_is_idempotent_and_done_wins_over_skipped() {
    let (mut shell, fs) = make_shell_with_vault_on(UiLanguage::Pl, date(2026, 12, 9));
    fs.write_file(
        "/vault/Nawyki.md",
        "- Medytacja\n  habit:: codziennie\n".as_bytes(),
        None,
    );
    fs.mkdir_p("/vault/journals");
    fs.mkdir_p("/vault/Journals");
    // Device A skipped and Device B completed on the same day.
    fs.write_file(
        "/vault/journals/2026-12-09.md",
        "- [-] Medytacja #nawyk \u{274c} 2026-12-09\n".as_bytes(),
        None,
    );
    fs.write_file(
        "/vault/Journals/2026-12-09.md",
        "- [x] Medytacja #nawyk \u{2705} 2026-12-09\n".as_bytes(),
        None,
    );
    shell
        .handle_rpc("vault.open", json!({ "path": "/vault" }))
        .unwrap();

    let summary: HabitsSummaryResult =
        serde_json::from_value(shell.handle_rpc("habits.summary", json!({})).unwrap()).unwrap();
    assert_eq!(summary.habits.len(), 1);
    let med = &summary.habits[0];
    assert!(med.completed_today);
    assert!(!med.skipped_dates.contains(&"2026-12-09".to_string()));

    // Ticking again writes no duplicate line into either note.
    shell
        .handle_rpc(
            "habits.log",
            json!({ "habitId": &med.id, "date": "2026-12-09", "state": "done" }),
        )
        .unwrap();
    for p in [
        "/vault/journals/2026-12-09.md",
        "/vault/Journals/2026-12-09.md",
    ] {
        let text = String::from_utf8(fs.read(p, 1_000_000).unwrap().unwrap()).unwrap();
        assert_eq!(text.matches("Medytacja").count(), 1, "{p}: {text}");
    }
}

#[test]
fn habit_tagged_and_linked_names_match_journal_checks() {
    let (mut shell, fs) = make_shell_with_vault_on(UiLanguage::Pl, date(2026, 12, 9));
    fs.write_file(
        "/vault/Nawyki.md",
        "- Medytacja #rano\n  habit:: codziennie\n- [[Nawyki/Joga|Joga]]\n  habit:: codziennie\n"
            .as_bytes(),
        None,
    );
    shell
        .handle_rpc("vault.open", json!({ "path": "/vault" }))
        .unwrap();

    let summary: HabitsSummaryResult =
        serde_json::from_value(shell.handle_rpc("habits.summary", json!({})).unwrap()).unwrap();
    let med = summary
        .habits
        .iter()
        .find(|h| h.name == "Medytacja")
        .unwrap();
    let yoga = summary.habits.iter().find(|h| h.name == "Joga").unwrap();

    // Ticking a tagged/linked habit must write to the journal AND immediately read back as done
    // (both in the toggle response and on a subsequent habits.summary, plus for a stored-only habit).
    for (id, expected_substr) in [
        (&med.id, "- [x] Medytacja #rano #nawyk \u{2705} 2026-12-09"),
        (
            &yoga.id,
            "- [x] [[Nawyki/Joga|Joga]] #nawyk \u{2705} 2026-12-09",
        ),
    ] {
        let toggled: HabitsToggleResult = serde_json::from_value(
            shell
                .handle_rpc("habits.toggle", json!({ "habitId": id }))
                .unwrap(),
        )
        .unwrap();
        assert!(toggled.habit.completed_today, "{id}: {toggled:?}");
        let journal = String::from_utf8(
            fs.read("/vault/journals/2026-12-09.md", 1_000_000)
                .unwrap()
                .unwrap(),
        )
        .unwrap();
        assert!(journal.contains(expected_substr), "{journal}");
    }

    // Stored-only (form-created, not in Markdown) habit with a tag.
    let created: HabitsToggleResult = serde_json::from_value(
        shell
            .handle_rpc(
                "habits.create",
                json!({ "name": "Rozciąganie #wieczór", "scheduleKind": "daily" }),
            )
            .unwrap(),
    )
    .unwrap();
    let toggled_form: HabitsToggleResult = serde_json::from_value(
        shell
            .handle_rpc("habits.toggle", json!({ "habitId": &created.habit.id }))
            .unwrap(),
    )
    .unwrap();
    assert!(toggled_form.habit.completed_today);

    let after: HabitsSummaryResult =
        serde_json::from_value(shell.handle_rpc("habits.summary", json!({})).unwrap()).unwrap();
    assert!(after.habits.iter().all(|h| h.completed_today));
}
