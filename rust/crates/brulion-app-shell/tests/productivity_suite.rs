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
fn a_journal_check_the_view_does_not_know_moves_no_start() {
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
    assert_eq!(summary.habits[0].streak, 3);
    assert_eq!(summary.habits[0].completion_rate, Some(100));
}

#[test]
fn a_habit_in_the_first_line_of_its_block_takes_no_start_from_the_block_above() {
    let (mut shell, fs) = make_shell_with_vault_on(UiLanguage::Pl, date(2026, 12, 22));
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
    let run = summary.habits.iter().find(|h| h.name == "Bieg").unwrap();
    // Nothing recorded and no `start::`: it starts today, so there is no rate yet.
    assert_eq!(run.completion_rate, None);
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
            .any(|v| v.muscle == "Quads" && v.this_week_sets >= 6.0)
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
