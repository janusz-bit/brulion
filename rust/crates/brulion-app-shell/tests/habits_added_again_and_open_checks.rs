//! Regression and parity tests for:
//! 1. Deleting a habit and adding it again (`habits.delete` -> `habits.create` with
//!    `writeToMarkdown: true`): one definition in the notes with every surrounding byte intact
//!    (CRLF, UTF-8 BOM, no trailing newline, tables, fenced code blocks), and subsequent edits of
//!    `habit::` / `start::` / invalid schedules followed across restarts.
//! 2. Two habits of one name: deleting either leaves the other linked to its note.
//! 3. Without `start::`, the first day with a check of any state (`[ ]`, `[/]`, `[>]`, `TODO`,
//!    numeric value below target) starts the habit (whether stored or not), clearing the earliest
//!    tick does not move the start, and encrypted/locked notes neither move a start nor erase one.
//! 4. Parity between `habits.summary` and the built-in `nawyki` WASM plugin (`brulion-cli habit
//!    list`) on a table of notebooks in Polish and English (daily, `co 2 dni`, weekdays, times per
//!    week, open checks, `TODO`, skips, `start::`, and delete + re-add).

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::rc::Rc;
use std::sync::Arc;

use brulion_app_shell::{
    AppShell, HabitEntry, HabitScheduleKind, HabitStreakUnit, HabitsSummaryResult,
    HabitsToggleResult, PlatformKind, ShellConfig, UiLanguage,
};
use brulion_extensions::notebookhost::{NotebookHost, Options as HostOptions};
use brulion_extensions::{Host, Variant, VariantExt, VariantMap, vtext};
use brulion_host::testing::FixedClock;
use brulion_index::VaultIndex;
use brulion_notebook::dialect_config;
use brulion_vault::{MemFs, Vault, VaultClock, VaultFs};
use brulion_wasm_plugins::{WasmEngine, WasmLimits, builtin_wasm_plugin};
use jiff::civil::{Date, date};
use jiff::tz::TimeZone;
use serde_json::{Value, json};

fn make_shell_on(lang: UiLanguage, today: Date) -> (AppShell, MemFs) {
    let fs = MemFs::new();
    let clock = Arc::new(FixedClock::new(today.at(12, 0, 0, 0), 1_797_530_400_000));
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
    shell.open_vault("/vault").expect("open vault");
    (shell, fs)
}

fn rpc(shell: &mut AppShell, method: &str, params: Value) -> Value {
    shell
        .handle_rpc(method, params)
        .unwrap_or_else(|e| panic!("{method} failed: {e:?}"))
}

fn reopen(shell: &mut AppShell) {
    rpc(shell, "vault.open", json!({ "path": "/vault" }));
}

fn summary(shell: &mut AppShell) -> HabitsSummaryResult {
    serde_json::from_value(rpc(shell, "habits.summary", json!({}))).expect("habits.summary")
}

fn only_habit(shell: &mut AppShell) -> HabitEntry {
    let s = summary(shell);
    assert_eq!(s.habits.len(), 1, "expected 1 habit, got {:?}", s.habits);
    s.habits.into_iter().next().unwrap()
}

fn find_habit<'a>(sum: &'a HabitsSummaryResult, name: &str) -> &'a HabitEntry {
    sum.habits
        .iter()
        .find(|h| h.name == name)
        .unwrap_or_else(|| panic!("missing habit {name} in {:?}", sum.habits))
}

fn read_text(fs: &MemFs, path: &str) -> String {
    String::from_utf8(fs.read(path, 1_000_000).unwrap().unwrap()).unwrap()
}

#[derive(Debug)]
struct TestVaultClock;

impl VaultClock for TestVaultClock {
    fn now_ms(&self) -> i64 {
        1_797_530_400_000
    }
    fn time_zone(&self) -> TimeZone {
        TimeZone::UTC
    }
}

/// Runs the built-in `nawyki` WASM plugin's `list` command (the same code path as
/// `brulion-cli habit list`) against `files` on `today`.
fn run_nawyki_list(files: &[(&str, &str)], today: Date, lang: &str, days: i64) -> Variant {
    let fs = MemFs::new();
    assert!(fs.mkdir_p("/vault/journals"));
    for &(path, content) in files {
        assert!(fs.write_file(&format!("/vault/{path}"), content.as_bytes(), None));
    }
    let mut vault = Vault::new("/vault", "/state", Arc::new(fs), Arc::new(TestVaultClock));
    vault.open().expect("open mem vault");
    let cfg = dialect_config(vault.config());
    let mut index = VaultIndex::new(cfg);
    for &(path, content) in files {
        index.update(path, content);
    }
    vault.take_events();

    let vault = Rc::new(RefCell::new(vault));
    let index = Rc::new(RefCell::new(index));
    let now = today.at(12, 0, 0, 0);
    let options = HostOptions {
        now: Some(Rc::new(move || now)),
        language: lang.into(),
        ui_language: lang.into(),
        update_index: true,
        ..HostOptions::default()
    };
    let host = Rc::new(RefCell::new(NotebookHost::new(vault, index, options)));
    let engine = WasmEngine::new();
    engine
        .start(
            Rc::clone(&host) as Rc<RefCell<dyn Host>>,
            WasmLimits::default(),
        )
        .expect("start wasm engine");
    let plugin = builtin_wasm_plugin("nawyki").expect("built-in nawyki.wasm embedded");
    let loaded = engine.load(&plugin);
    assert!(loaded.ok(), "failed to load nawyki.wasm: {loaded:?}");

    let mut args = VariantMap::new();
    args.insert("days".into(), Variant::Int(days));
    let mut ctx = VariantMap::new();
    ctx.insert("page".into(), vtext(""));
    ctx.insert("selection".into(), vtext(""));
    ctx.insert("args".into(), Variant::Map(args));

    let res = engine.run_command("nawyki", "list", &ctx);
    assert!(res.ok(), "nawyki list failed: {}", res.error);
    res.value
}

fn streak_unit_str(unit: Option<HabitStreakUnit>) -> &'static str {
    match unit {
        Some(HabitStreakUnit::Days) => "days",
        Some(HabitStreakUnit::Times) => "times",
        Some(HabitStreakUnit::Weeks) => "weeks",
        Some(HabitStreakUnit::Months) => "months",
        Some(HabitStreakUnit::Years) => "years",
        None => "",
    }
}

#[test]
fn deleted_habit_stays_hidden_until_added_again_then_updates_in_place_and_follows_note() {
    let today = date(2026, 12, 22);
    let (mut shell, fs) = make_shell_on(UiLanguage::Pl, today);

    // Note with UTF-8 BOM, CRLF, table, fenced code block containing a fake definition,
    // Polish diacritics, extra property, `start::`, and NO trailing newline at EOF.
    let initial_note = concat!(
        "\u{feff}| Dzień | Uwagi |\r\n",
        "| --- | --- |\r\n",
        "| Pn | zażółć gęślą jaźń |\r\n",
        "\r\n",
        "```markdown\r\n",
        "- Bieg żółwia\r\n",
        "  habit:: codziennie\r\n",
        "  start:: 2020-01-01\r\n",
        "```\r\n",
        "\r\n",
        "- Bieg żółwia\r\n",
        "  powód:: zdrowie\r\n",
        "  habit:: codziennie\r\n",
        "  start:: 2026-10-01",
    );
    fs.write_file("/vault/Nawyki.md", initial_note.as_bytes(), None);
    reopen(&mut shell);

    let first = summary(&mut shell);
    assert_eq!(first.habits.len(), 1);
    assert_eq!(first.habits[0].schedule_kind, HabitScheduleKind::Daily);
    let orig_id = first.habits[0].id.clone();

    // 1. Delete: stays hidden across restart AND after saving the note without changing the def.
    rpc(&mut shell, "habits.delete", json!({ "habitId": orig_id }));
    assert!(summary(&mut shell).habits.is_empty());
    reopen(&mut shell);
    assert!(summary(&mut shell).habits.is_empty());

    let saved_unchanged_def = initial_note.replace("zażółć gęślą jaźń", "zażółć gęślą jaźń 2");
    fs.write_file("/vault/Nawyki.md", saved_unchanged_def.as_bytes(), None);
    reopen(&mut shell);
    assert!(
        summary(&mut shell).habits.is_empty(),
        "deleted habit with unchanged definition must stay hidden"
    );

    // 2. Add again in the form with other weekdays (`wt, czw`): ONE definition in the note,
    //    `start:: 2026-10-01` removed, every surrounding byte (BOM, CRLF, table, code block,
    //    `powód::`, missing trailing newline) unchanged.
    let created: HabitsToggleResult = serde_json::from_value(rpc(
        &mut shell,
        "habits.create",
        json!({
            "name": "Bieg żółwia",
            "scheduleKind": "weekdays",
            "weekdays": [2, 4],
            "writeToMarkdown": true,
        }),
    ))
    .unwrap();
    assert_eq!(created.habit.schedule_kind, HabitScheduleKind::Weekdays);
    assert_eq!(created.habit.weekdays, vec![2, 4]);

    let expected_after_readd = concat!(
        "\u{feff}| Dzień | Uwagi |\r\n",
        "| --- | --- |\r\n",
        "| Pn | zażółć gęślą jaźń 2 |\r\n",
        "\r\n",
        "```markdown\r\n",
        "- Bieg żółwia\r\n",
        "  habit:: codziennie\r\n",
        "  start:: 2020-01-01\r\n",
        "```\r\n",
        "\r\n",
        "- Bieg żółwia\r\n",
        "  powód:: zdrowie\r\n",
        "  habit:: wt, czw",
    );
    assert_eq!(read_text(&fs, "/vault/Nawyki.md"), expected_after_readd);

    // Survives restart with the chosen weekdays and no stale `start::`.
    reopen(&mut shell);
    let after_reopen = summary(&mut shell);
    assert_eq!(after_reopen.habits.len(), 1);
    assert_eq!(
        after_reopen.habits[0].schedule_kind,
        HabitScheduleKind::Weekdays
    );
    assert_eq!(after_reopen.habits[0].weekdays, vec![2, 4]);
    assert_eq!(after_reopen.habits[0].completion_rate, None);

    // 3. Edit `habit::` in the note -> followed after reopening.
    let edit_every_2 = expected_after_readd.replace("  habit:: wt, czw", "  habit:: co 2 dni");
    fs.write_file("/vault/Nawyki.md", edit_every_2.as_bytes(), None);
    reopen(&mut shell);
    let s2 = summary(&mut shell);
    assert_eq!(s2.habits.len(), 1);
    assert_eq!(s2.habits[0].schedule_kind, HabitScheduleKind::EveryNDays);
    assert_eq!(s2.habits[0].schedule_interval, Some(2));

    // 4. Add `start::` in the note -> followed after reopening.
    let edit_start = format!("{edit_every_2}\r\n  start:: 2026-12-18");
    fs.write_file("/vault/Nawyki.md", edit_start.as_bytes(), None);
    reopen(&mut shell);
    let s3 = summary(&mut shell);
    assert_eq!(
        s3.habits[0]
            .scheduled_dates
            .as_deref()
            .and_then(|d| d.first())
            .map(String::as_str),
        Some("2026-12-18")
    );
    // Due 18 and 20 (both missed), 22 pending -> 0%.
    assert_eq!(s3.habits[0].completion_rate, Some(0));

    // 5. Edit `habit::` to a schedule not understood -> followed as Invalid after reopening.
    let edit_bad = edit_start.replace("  habit:: co 2 dni", "  habit:: every other Tuesday");
    fs.write_file("/vault/Nawyki.md", edit_bad.as_bytes(), None);
    reopen(&mut shell);
    let s4 = summary(&mut shell);
    assert_eq!(s4.habits[0].schedule_kind, HabitScheduleKind::Invalid);
    assert_eq!(
        s4.habits[0].schedule_raw.as_deref(),
        Some("every other Tuesday")
    );

    // 6. Fix `habit::` back to weekdays -> followed after reopening.
    let edit_fixed = edit_bad.replace("  habit:: every other Tuesday", "  habit:: pn, śr, pt");
    fs.write_file("/vault/Nawyki.md", edit_fixed.as_bytes(), None);
    reopen(&mut shell);
    let s5 = summary(&mut shell);
    assert_eq!(s5.habits[0].schedule_kind, HabitScheduleKind::Weekdays);
    assert_eq!(s5.habits[0].weekdays, vec![1, 3, 5]);
}

#[test]
fn readding_habit_defined_in_another_page_updates_that_page_without_creating_duplicate() {
    let (mut shell, fs) = make_shell_on(UiLanguage::Pl, date(2026, 12, 22));
    fs.write_file(
        "/vault/Zdrowie.md",
        "# Plan\n- Rozciąganie\n  start:: 2026-11-01\n  nawyk:: codziennie\n- Inne\n".as_bytes(),
        None,
    );
    reopen(&mut shell);
    let id = summary(&mut shell).habits[0].id.clone();

    rpc(&mut shell, "habits.delete", json!({ "habitId": id }));
    rpc(
        &mut shell,
        "habits.create",
        json!({
            "name": "Rozciąganie",
            "scheduleKind": "weekdays",
            "weekdays": [1, 5],
            "writeToMarkdown": true,
        }),
    );

    assert!(
        fs.file("/vault/Nawyki.md").is_none(),
        "must update the existing definition in Zdrowie.md instead of creating Nawyki.md"
    );
    assert_eq!(
        read_text(&fs, "/vault/Zdrowie.md"),
        "# Plan\n- Rozciąganie\n  nawyk:: pn, pt\n- Inne\n"
    );

    // Subsequent edit in Zdrowie.md is followed after restart.
    fs.write_file(
        "/vault/Zdrowie.md",
        "# Plan\n- Rozciąganie\n  nawyk:: 3 razy w tygodniu\n- Inne\n".as_bytes(),
        None,
    );
    reopen(&mut shell);
    let after = summary(&mut shell);
    assert_eq!(after.habits.len(), 1);
    assert_eq!(
        after.habits[0].schedule_kind,
        HabitScheduleKind::TimesPerWeek
    );
    assert_eq!(after.habits[0].target_per_week, 3);
}

#[test]
fn two_habits_of_one_name_deleting_either_leaves_the_other_with_its_note() {
    for delete_first in [true, false] {
        let (mut shell, fs) = make_shell_on(UiLanguage::Pl, date(2026, 12, 22));
        fs.write_file(
            "/vault/Nawyki.md",
            "- Ćwiczenia\n  habit:: codziennie\n".as_bytes(),
            None,
        );
        reopen(&mut shell);

        let first_id = summary(&mut shell).habits[0].id.clone();
        let second: HabitsToggleResult = serde_json::from_value(rpc(
            &mut shell,
            "habits.create",
            json!({
                "name": "Ćwiczenia",
                "scheduleKind": "daily",
                "writeToMarkdown": true,
            }),
        ))
        .unwrap();
        let second_id = second.habit.id;
        assert_ne!(first_id, second_id);

        // Still one definition in the note (no duplicate created).
        assert_eq!(
            read_text(&fs, "/vault/Nawyki.md")
                .matches("habit::")
                .count(),
            1,
            "delete_first={delete_first}"
        );

        let to_delete = if delete_first { &first_id } else { &second_id };
        let survivor = if delete_first { &second_id } else { &first_id };
        rpc(&mut shell, "habits.delete", json!({ "habitId": to_delete }));

        let after_del = summary(&mut shell);
        assert_eq!(after_del.habits.len(), 1, "delete_first={delete_first}");
        assert_eq!(after_del.habits[0].id, *survivor);

        // Editing the note's `habit::` and `start::` is followed by the surviving habit.
        fs.write_file(
            "/vault/Nawyki.md",
            "- Ćwiczenia\n  habit:: co 2 dni\n  start:: 2026-12-18\n".as_bytes(),
            None,
        );
        reopen(&mut shell);
        let edited = summary(&mut shell);
        assert_eq!(edited.habits.len(), 1, "delete_first={delete_first}");
        assert_eq!(edited.habits[0].id, *survivor);
        assert_eq!(
            edited.habits[0].schedule_kind,
            HabitScheduleKind::EveryNDays,
            "delete_first={delete_first}"
        );
        assert_eq!(edited.habits[0].schedule_interval, Some(2));
        assert_eq!(
            edited.habits[0]
                .scheduled_dates
                .as_deref()
                .and_then(|d| d.first())
                .map(String::as_str),
            Some("2026-12-18"),
            "delete_first={delete_first}"
        );

        // Deleting the surviving habit as well hides the definition across restart.
        rpc(&mut shell, "habits.delete", json!({ "habitId": survivor }));
        reopen(&mut shell);
        assert!(
            summary(&mut shell).habits.is_empty(),
            "delete_first={delete_first}"
        );
    }
}

#[test]
fn open_checks_and_partial_numbers_start_habit_and_clearing_earliest_tick_keeps_start() {
    let today = date(2026, 12, 10);

    // Test both never-stored (no `.brulion/habits.json`) and already-stored habits.
    for already_stored in [false, true] {
        let (mut shell, fs) = make_shell_on(UiLanguage::Pl, today);
        fs.write_file(
            "/vault/Nawyki.md",
            concat!(
                "- Medytacja\n",
                "  habit:: codziennie\n",
                "- Podlewanie\n",
                "  habit:: co 2 dni\n",
                "- Czytanie\n",
                "  habit:: codziennie\n",
            )
            .as_bytes(),
            None,
        );
        fs.mkdir_p("/vault/journals");
        // Days 07 and 08: open checks (`[ ]`, `[/]`, `TODO`); days 09 and 10: done.
        fs.write_file(
            "/vault/journals/2026-12-07.md",
            concat!(
                "- [ ] Medytacja #nawyk\n",
                "- [/] Podlewanie #nawyk\n",
                "- TODO Czytanie #nawyk\n",
            )
            .as_bytes(),
            None,
        );
        fs.write_file(
            "/vault/journals/2026-12-08.md",
            concat!(
                "- [ ] Medytacja #nawyk\n",
                "- [ ] Podlewanie #nawyk\n",
                "- [>] Czytanie #nawyk\n",
            )
            .as_bytes(),
            None,
        );
        fs.write_file(
            "/vault/journals/2026-12-09.md",
            concat!(
                "- [x] Medytacja #nawyk\n",
                "- [x] Podlewanie #nawyk\n",
                "- [x] Czytanie #nawyk\n",
            )
            .as_bytes(),
            None,
        );
        fs.write_file(
            "/vault/journals/2026-12-10.md",
            concat!(
                "- [x] Medytacja #nawyk\n",
                "- [x] Podlewanie #nawyk\n",
                "- [x] Czytanie #nawyk\n",
            )
            .as_bytes(),
            None,
        );
        reopen(&mut shell);

        if already_stored {
            // Persist into `.brulion/habits.json` via a toggle off+on of an unrelated habit.
            rpc(
                &mut shell,
                "habits.create",
                json!({ "name": "Inny", "scheduleKind": "daily", "writeToMarkdown": false }),
            );
            reopen(&mut shell);
        }

        let before_notes = read_text(&fs, "/vault/Nawyki.md");
        let sum = summary(&mut shell);
        assert_eq!(
            read_text(&fs, "/vault/Nawyki.md"),
            before_notes,
            "opening habits.summary must not write into notes"
        );
        if !already_stored {
            assert!(
                fs.file("/vault/.brulion/habits.json").is_none(),
                "opening habits.summary must not create habits.json"
            );
        }

        // Daily: 07 (missed), 08 (missed), 09 (done), 10 (done) -> 2/4 = 50%, streak 2.
        for daily_name in ["Medytacja", "Czytanie"] {
            let h = find_habit(&sum, daily_name);
            assert_eq!(
                (h.streak, h.best_streak, h.completion_rate),
                (2, 2, Some(50)),
                "{daily_name} already_stored={already_stored}"
            );
            assert_eq!(
                h.scheduled_dates
                    .as_deref()
                    .and_then(|d| d.first())
                    .map(String::as_str),
                Some("2026-12-07"),
                "{daily_name} already_stored={already_stored}"
            );
        }

        // `co 2 dni`: anchored on 07 (`[/]`): due on 07 (missed), 09 (done); 10 is off-schedule.
        let water = find_habit(&sum, "Podlewanie");
        assert_eq!(
            (water.streak, water.best_streak, water.completion_rate),
            (1, 1, Some(50)),
            "Podlewanie already_stored={already_stored}"
        );
        assert_eq!(
            water.scheduled_dates.as_deref().map(|d| d
                .iter()
                .take(3)
                .map(String::as_str)
                .collect::<Vec<_>>()),
            Some(vec!["2026-12-07", "2026-12-09", "2026-12-11"]),
            "Podlewanie already_stored={already_stored}"
        );
    }

    // Numeric habit: a number below target starts the habit.
    let (mut shell, _fs) = make_shell_on(UiLanguage::Pl, today);
    let created: HabitsToggleResult = serde_json::from_value(rpc(
        &mut shell,
        "habits.create",
        json!({
            "name": "Woda",
            "scheduleKind": "daily",
            "kind": "numeric",
            "targetValue": 8.0,
            "unit": "szklanek",
            "writeToMarkdown": false,
        }),
    ))
    .unwrap();
    let water_id = created.habit.id;
    rpc(
        &mut shell,
        "habits.log",
        json!({ "habitId": &water_id, "date": "2026-12-08", "value": 4.0 }),
    );
    let logged: HabitsToggleResult = serde_json::from_value(rpc(
        &mut shell,
        "habits.log",
        json!({ "habitId": &water_id, "date": "2026-12-10", "value": 8.0 }),
    ))
    .unwrap();
    // 08 (missed: 4 < 8), 09 (missed), 10 (done: 8 >= 8) -> 1/3 = 33%, start = 2026-12-08.
    assert_eq!(logged.habit.completion_rate, Some(33));
    assert_eq!(
        logged
            .habit
            .scheduled_dates
            .as_deref()
            .and_then(|d| d.first())
            .map(String::as_str),
        Some("2026-12-08")
    );

    // Clearing the earliest tick keeps the start (both with a journal note and legacy-only).
    let (mut shell, fs) = make_shell_on(UiLanguage::Pl, today);
    fs.write_file(
        "/vault/Nawyki.md",
        "- Spacer\n  habit:: co 2 dni\n".as_bytes(),
        None,
    );
    reopen(&mut shell);
    let walk_id = summary(&mut shell).habits[0].id.clone();
    rpc(
        &mut shell,
        "habits.log",
        json!({ "habitId": &walk_id, "date": "2026-12-06", "state": "done" }),
    );
    rpc(
        &mut shell,
        "habits.log",
        json!({ "habitId": &walk_id, "date": "2026-12-08", "state": "done" }),
    );
    rpc(
        &mut shell,
        "habits.log",
        json!({ "habitId": &walk_id, "date": "2026-12-10", "state": "done" }),
    );

    // Clearing a blank earlier day (2026-12-04) does NOT pull the start backwards.
    let noop: HabitsToggleResult = serde_json::from_value(rpc(
        &mut shell,
        "habits.log",
        json!({ "habitId": &walk_id, "date": "2026-12-04", "state": "clear" }),
    ))
    .unwrap();
    assert_eq!(
        noop.habit
            .scheduled_dates
            .as_deref()
            .and_then(|d| d.first())
            .map(String::as_str),
        Some("2026-12-06")
    );

    // Clearing the earliest tick (2026-12-06) leaves `- [ ]` in the note and keeps start = 12-06.
    let cleared: HabitsToggleResult = serde_json::from_value(rpc(
        &mut shell,
        "habits.log",
        json!({ "habitId": &walk_id, "date": "2026-12-06", "state": "clear" }),
    ))
    .unwrap();
    assert_eq!(
        cleared
            .habit
            .scheduled_dates
            .as_deref()
            .and_then(|d| d.first())
            .map(String::as_str),
        Some("2026-12-06")
    );
    // Due 06 (missed), 08 (done), 10 (done) -> 2/3 = 67%, streak 2.
    assert_eq!(
        (cleared.habit.streak, cleared.habit.completion_rate),
        (2, Some(67))
    );
    reopen(&mut shell);
    let after_reopen = only_habit(&mut shell);
    assert_eq!(
        (after_reopen.streak, after_reopen.completion_rate),
        (2, Some(67))
    );

    // Removing the `- [ ]` line from 2026-12-06 moves the start to 2026-12-08.
    fs.write_file(
        "/vault/journals/2026-12-06.md",
        "- zwykły dzień\n".as_bytes(),
        None,
    );
    reopen(&mut shell);
    let after_remove = only_habit(&mut shell);
    assert_eq!(
        after_remove
            .scheduled_dates
            .as_deref()
            .and_then(|d| d.first())
            .map(String::as_str),
        Some("2026-12-08")
    );
    assert_eq!(after_remove.completion_rate, Some(100));

    // Legacy 0.53.0 tick with NO journal note: clearing the earliest tick still keeps the start.
    let (mut shell, fs) = make_shell_on(UiLanguage::Pl, today);
    fs.mkdir_p("/vault/.brulion");
    fs.write_file(
        "/vault/.brulion/habits.json",
        serde_json::to_vec_pretty(&json!({
            "habits": [{
                "id": "hab-legacy",
                "name": "Joga",
                "targetPerWeek": 7,
                "scheduleKind": "daily",
                "weekdays": [],
                "completedDates": ["2026-12-07", "2026-12-09", "2026-12-10"],
                "skippedDates": [],
                "valuesByDate": {}
            }]
        }))
        .unwrap()
        .as_slice(),
        None,
    );
    reopen(&mut shell);
    let cleared_legacy: HabitsToggleResult = serde_json::from_value(rpc(
        &mut shell,
        "habits.log",
        json!({ "habitId": "hab-legacy", "date": "2026-12-07", "state": "clear" }),
    ))
    .unwrap();
    // 07 (missed), 08 (missed), 09 (done), 10 (done) -> 2/4 = 50%, start still 2026-12-07.
    assert_eq!(
        (
            cleared_legacy.habit.streak,
            cleared_legacy.habit.completion_rate
        ),
        (2, Some(50))
    );
    assert!(fs.file("/vault/journals/2026-12-07.md").is_none());
    reopen(&mut shell);
    let after_legacy_reopen = only_habit(&mut shell);
    assert_eq!(
        (
            after_legacy_reopen.streak,
            after_legacy_reopen.completion_rate
        ),
        (2, Some(50))
    );
}

#[test]
fn encrypted_day_and_locked_notebook_neither_move_start_nor_erase_it() {
    let today = date(2026, 12, 10);
    let (mut shell, fs) = make_shell_on(UiLanguage::Pl, today);
    fs.write_file(
        "/vault/Nawyki.md",
        "- Medytacja\n  habit:: co 2 dni\n".as_bytes(),
        None,
    );
    fs.mkdir_p("/vault/journals");
    // 2026-12-06 has an open check; 08 and 10 are done.
    fs.write_file(
        "/vault/journals/2026-12-06.md",
        b"- [ ] Medytacja #nawyk\n- tajny wpis\n",
        None,
    );
    fs.write_file(
        "/vault/journals/2026-12-08.md",
        b"- [x] Medytacja #nawyk\n",
        None,
    );
    fs.write_file(
        "/vault/journals/2026-12-10.md",
        b"- [x] Medytacja #nawyk\n",
        None,
    );
    // An unreadable earlier encrypted day that was never recorded must NOT pull the start to 04.
    fs.write_file(
        "/vault/journals/2026-12-04.mdenc",
        b"opaque-ciphertext",
        None,
    );
    reopen(&mut shell);

    let before = only_habit(&mut shell);
    assert_eq!(
        before
            .scheduled_dates
            .as_deref()
            .and_then(|d| d.first())
            .map(String::as_str),
        Some("2026-12-06")
    );
    assert_eq!((before.streak, before.completion_rate), (2, Some(67)));

    // Encrypt 2026-12-06.md and lock it: start stays 2026-12-06 (neither moved nor forgotten).
    rpc(
        &mut shell,
        "encryption.encryptNote",
        json!({ "pageId": "journals/2026-12-06.md", "password": "zażółć-gęślą-12" }),
    );
    rpc(
        &mut shell,
        "encryption.lockNote",
        json!({ "pageId": "journals/2026-12-06.mdenc" }),
    );
    reopen(&mut shell);

    let after_encrypt = only_habit(&mut shell);
    assert_eq!(
        after_encrypt
            .scheduled_dates
            .as_deref()
            .and_then(|d| d.first())
            .map(String::as_str),
        Some("2026-12-06")
    );
    assert_eq!(
        (after_encrypt.streak, after_encrypt.completion_rate),
        (2, Some(67))
    );
    assert!(fs.file("/vault/journals/2026-12-06.md").is_none());

    // App lock blocks habits.summary without touching notes or `.brulion/habits.json`.
    let store_before = read_text(&fs, "/vault/.brulion/habits.json");
    rpc(&mut shell, "lock.lock", json!({}));
    let locked_err = shell
        .handle_rpc("habits.summary", json!({}))
        .expect_err("habits.summary must be blocked while app is locked");
    assert_eq!(locked_err.code, "locked");
    assert_eq!(read_text(&fs, "/vault/.brulion/habits.json"), store_before);

    rpc(&mut shell, "lock.unlock", json!({ "passphrase": "" }));
    let after_unlock = only_habit(&mut shell);
    assert_eq!(
        after_unlock
            .scheduled_dates
            .as_deref()
            .and_then(|d| d.first())
            .map(String::as_str),
        Some("2026-12-06")
    );
    assert_eq!(
        (after_unlock.streak, after_unlock.completion_rate),
        (2, Some(67))
    );
}

#[test]
fn habits_summary_and_nawyki_plugin_agree_on_table_of_notebooks_in_pl_and_en() {
    struct Case<'a> {
        label: &'a str,
        lang: UiLanguage,
        lang_code: &'a str,
        today: Date,
        files: &'a [(&'a str, &'a str)],
    }

    let cases: &[Case<'_>] = &[
        Case {
            label: "pl-daily-two-open-then-two-done",
            lang: UiLanguage::Pl,
            lang_code: "pl",
            today: date(2026, 12, 10),
            files: &[
                ("Nawyki.md", "- Medytacja\n  habit:: codziennie\n"),
                ("journals/2026-12-07.md", "- [ ] Medytacja #nawyk\n"),
                ("journals/2026-12-08.md", "- [ ] Medytacja #nawyk\n"),
                ("journals/2026-12-09.md", "- [x] Medytacja #nawyk\n"),
                ("journals/2026-12-10.md", "- [x] Medytacja #nawyk\n"),
            ],
        },
        Case {
            label: "en-daily-open-todo-skipped-done",
            lang: UiLanguage::En,
            lang_code: "en",
            today: date(2026, 12, 10),
            files: &[
                ("Habits.md", "- Reading\n  habit:: every day\n"),
                ("journals/2026-12-06.md", "- TODO Reading #habit\n"),
                ("journals/2026-12-07.md", "- [/] Reading #habit\n"),
                ("journals/2026-12-08.md", "- [-] Reading #habit\n"),
                ("journals/2026-12-09.md", "- [x] Reading #habit\n"),
                ("journals/2026-12-10.md", "- [ ] Reading #habit\n"),
            ],
        },
        Case {
            label: "pl-every-2-days-open-anchors-due-days",
            lang: UiLanguage::Pl,
            lang_code: "pl",
            today: date(2026, 12, 10),
            files: &[
                ("Nawyki.md", "- Podlewanie roślin\n  habit:: co 2 dni\n"),
                ("journals/2026-12-05.md", "- [ ] Podlewanie roślin #nawyk\n"),
                ("journals/2026-12-07.md", "- [x] Podlewanie roślin #nawyk\n"),
                ("journals/2026-12-08.md", "- [x] Podlewanie roślin #nawyk\n"),
                ("journals/2026-12-09.md", "- [-] Podlewanie roślin #nawyk\n"),
            ],
        },
        Case {
            label: "en-every-2-days-todo-and-done",
            lang: UiLanguage::En,
            lang_code: "en",
            today: date(2026, 12, 10),
            files: &[
                ("Habits.md", "- Water plants\n  habit:: every 2 days\n"),
                ("journals/2026-12-06.md", "- TODO Water plants #habit\n"),
                ("journals/2026-12-08.md", "- [x] Water plants #habit\n"),
                ("journals/2026-12-10.md", "- [x] Water plants #habit\n"),
            ],
        },
        Case {
            label: "pl-weekdays-with-open-skipped-and-off-day",
            lang: UiLanguage::Pl,
            lang_code: "pl",
            today: date(2026, 12, 14),
            files: &[
                ("Nawyki.md", "- Bieganie żółwia\n  habit:: pn, śr, pt\n"),
                // 2026-12-07 is Monday
                ("journals/2026-12-07.md", "- [ ] Bieganie żółwia #nawyk\n"),
                ("journals/2026-12-09.md", "- [-] Bieganie żółwia #nawyk\n"),
                ("journals/2026-12-10.md", "- [x] Bieganie żółwia #nawyk\n"),
                ("journals/2026-12-11.md", "- [x] Bieganie żółwia #nawyk\n"),
                ("journals/2026-12-14.md", "- [x] Bieganie żółwia #nawyk\n"),
            ],
        },
        Case {
            label: "en-times-per-week-with-earlier-open-check",
            lang: UiLanguage::En,
            lang_code: "en",
            today: date(2026, 12, 14),
            files: &[
                ("Habits.md", "- Stretch\n  habit:: 2 times a week\n"),
                // 2026-11-30 is Monday (full week 11-30..12-06 missed: only open checks)
                ("journals/2026-11-30.md", "- [ ] Stretch #habit\n"),
                ("journals/2026-12-07.md", "- [x] Stretch #habit\n"),
                ("journals/2026-12-09.md", "- [x] Stretch #habit\n"),
                ("journals/2026-12-14.md", "- [x] Stretch #habit\n"),
            ],
        },
        Case {
            label: "pl-explicit-start-overrides-earlier-open-check",
            lang: UiLanguage::Pl,
            lang_code: "pl",
            today: date(2026, 12, 10),
            files: &[
                (
                    "Nawyki.md",
                    "- Ćwiczenia\n  habit:: co 2 dni\n  start:: 2026-12-06\n",
                ),
                ("journals/2026-12-04.md", "- [ ] Ćwiczenia #nawyk\n"),
                ("journals/2026-12-06.md", "- [x] Ćwiczenia #nawyk\n"),
                ("journals/2026-12-08.md", "- [x] Ćwiczenia #nawyk\n"),
                ("journals/2026-12-10.md", "- [x] Ćwiczenia #nawyk\n"),
            ],
        },
    ];

    for case in cases {
        let (mut shell, fs) = make_shell_on(case.lang, case.today);
        fs.mkdir_p("/vault/journals");
        for &(path, content) in case.files {
            fs.write_file(&format!("/vault/{path}"), content.as_bytes(), None);
        }
        reopen(&mut shell);

        let view = summary(&mut shell);
        let plugin = run_nawyki_list(case.files, case.today, case.lang_code, 30);
        let plugin_habits = plugin.get("habits").to_list();

        assert_eq!(
            view.habits.len(),
            plugin_habits.len(),
            "{}: habit count mismatch",
            case.label
        );
        for (vh, ph) in view.habits.iter().zip(plugin_habits.iter()) {
            assert_eq!(
                vh.name,
                ph.get("name").to_qstring(),
                "{}: name mismatch",
                case.label
            );
            assert!(ph.get("valid").to_bool(), "{}: plugin invalid", case.label);

            let p_streak = ph.get("streak");
            assert_eq!(
                i64::from(vh.streak),
                p_streak.get("current").to_i64(),
                "{}: streak mismatch",
                case.label
            );
            assert_eq!(
                i64::from(vh.best_streak),
                p_streak.get("longest").to_i64(),
                "{}: best streak mismatch",
                case.label
            );
            assert_eq!(
                streak_unit_str(vh.streak_unit),
                p_streak.get("unit").to_qstring(),
                "{}: streak unit mismatch",
                case.label
            );

            let p_expected = ph.get("expected").to_i64();
            let p_met = ph.get("met").to_i64();
            let p_rate_pct = (p_expected > 0)
                .then(|| ((p_met as f64 / p_expected as f64) * 100.0).round() as u32);
            assert_eq!(
                vh.completion_rate, p_rate_pct,
                "{}: completion rate mismatch (plugin met={p_met}, expected={p_expected})",
                case.label
            );

            // Compare start and due days across the 30-day window for due-day schedules.
            if let Some(view_due) = vh.scheduled_dates.as_ref() {
                let p_start = ph.get("start").to_qstring();
                let view_due_set: BTreeSet<&str> = view_due.iter().map(String::as_str).collect();
                let p_days = ph.get("days").to_list();
                for day_entry in &p_days {
                    let d = day_entry.get("date").to_qstring();
                    let st = day_entry.get("state").to_qstring();
                    match st.as_str() {
                        "due" | "missed" => {
                            assert!(
                                view_due_set.contains(d.as_str()),
                                "{}: plugin due/missed day {d} missing from view scheduled_dates={view_due:?}",
                                case.label
                            );
                        }
                        "outside" | "rest" => {
                            assert!(
                                !view_due_set.contains(d.as_str()),
                                "{}: plugin outside/rest day {d} unexpectedly in view scheduled_dates={view_due:?}",
                                case.label
                            );
                        }
                        _ => {}
                    }
                }
                if matches!(
                    vh.schedule_kind,
                    HabitScheduleKind::Daily | HabitScheduleKind::EveryNDays
                ) {
                    assert_eq!(
                        view_due.first().map(String::as_str),
                        Some(p_start.as_str()),
                        "{}: start date mismatch",
                        case.label
                    );
                }
            }
        }
    }

    // Delete + re-add parity: after deleting and adding again with new weekdays in the view,
    // `habits.summary` and `nawyki` plugin agree on the single remaining definition and stats.
    let today = date(2026, 12, 14);
    let (mut shell, fs) = make_shell_on(UiLanguage::Pl, today);
    fs.write_file(
        "/vault/Nawyki.md",
        "- Medytacja\n  habit:: codziennie\n  start:: 2026-12-01\n".as_bytes(),
        None,
    );
    fs.mkdir_p("/vault/journals");
    fs.write_file(
        "/vault/journals/2026-12-07.md",
        b"- [ ] Medytacja #nawyk\n",
        None,
    );
    fs.write_file(
        "/vault/journals/2026-12-09.md",
        b"- [x] Medytacja #nawyk\n",
        None,
    );
    fs.write_file(
        "/vault/journals/2026-12-14.md",
        b"- [x] Medytacja #nawyk\n",
        None,
    );
    reopen(&mut shell);

    let orig_id = summary(&mut shell).habits[0].id.clone();
    rpc(&mut shell, "habits.delete", json!({ "habitId": orig_id }));
    rpc(
        &mut shell,
        "habits.create",
        json!({
            "name": "Medytacja",
            "scheduleKind": "weekdays",
            "weekdays": [1, 3],
            "writeToMarkdown": true,
        }),
    );
    reopen(&mut shell);

    let view = summary(&mut shell);
    let nawyki_md = read_text(&fs, "/vault/Nawyki.md");
    let files = [
        ("Nawyki.md", nawyki_md.as_str()),
        ("journals/2026-12-07.md", "- [ ] Medytacja #nawyk\n"),
        ("journals/2026-12-09.md", "- [x] Medytacja #nawyk\n"),
        ("journals/2026-12-14.md", "- [x] Medytacja #nawyk\n"),
    ];
    let plugin = run_nawyki_list(&files, today, "pl", 30);
    let plugin_habits = plugin.get("habits").to_list();
    assert_eq!(
        plugin_habits.len(),
        1,
        "plugin must see exactly one definition (no duplicate): {nawyki_md}"
    );
    assert!(plugin_habits[0].get("valid").to_bool());
    let vh = &view.habits[0];
    let ph = &plugin_habits[0];
    assert_eq!(
        i64::from(vh.streak),
        ph.get("streak").get("current").to_i64()
    );
    assert_eq!(
        i64::from(vh.best_streak),
        ph.get("streak").get("longest").to_i64()
    );
    let p_expected = ph.get("expected").to_i64();
    let p_met = ph.get("met").to_i64();
    let p_rate =
        (p_expected > 0).then(|| ((p_met as f64 / p_expected as f64) * 100.0).round() as u32);
    assert_eq!(vh.completion_rate, p_rate);
    assert_eq!(ph.get("start").to_qstring(), "2026-12-07");
}
