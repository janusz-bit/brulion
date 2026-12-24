//! A habit and its definition in the notes, and the days with an open check (docs/SYNTAX.md
//! "Habits"):
//! 1. A deleted habit that is added again brings its definition in line, in place and with every
//!    other byte as it was, and follows it from then on; where the note cannot be brought in line,
//!    the habit keeps what was chosen. Text that only looks like a definition is never changed.
//! 2. Nothing done to one habit changes what another one shows, nor does an update from 0.53.0 or
//!    0.54.0.
//! 3. Without `start::` the first day with a check of any state starts the habit. An open check goes
//!    with its note, except for one that is there and cannot be read (it is encrypted).
//! 4. The Habits view and the built-in `nawyki` plugin (`brulion-cli habit list`) agree on a table
//!    of notebooks in Polish and English.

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

const STORE: &str = ".brulion/habits.json";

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
    let new = json!({ "name": "Zeszyt", "path": "/vault" });
    shell.handle_rpc("vault.create", new).expect("new notebook");
    (shell, fs)
}

/// The notebook with these files, open on Tuesday, 22 December 2026.
fn notebook(files: &[(&str, &str)]) -> (AppShell, MemFs) {
    let (mut shell, fs) = make_shell_on(UiLanguage::Pl, date(2026, 12, 22));
    for (path, text) in files {
        put(&fs, path, text);
    }
    reopen(&mut shell);
    (shell, fs)
}

/// Writes a file of the notebook as another program does; [`reopen`] takes it in.
fn put(fs: &MemFs, path: &str, text: &str) {
    let path = format!("/vault/{path}");
    fs.mkdir_p(path.rsplit_once('/').unwrap().0);
    assert!(fs.write_file(&path, text.as_bytes(), None), "{path}");
}

fn note(fs: &MemFs, path: &str) -> String {
    read_text(fs, &format!("/vault/{path}"))
}

fn store(fs: &MemFs) -> Value {
    serde_json::from_str(&note(fs, STORE)).unwrap()
}

/// What the view shows of a habit: its name, schedule, start, streak, rate and ticks. The first
/// scheduled day is the start of a habit due every day.
fn shows(habit: &HabitEntry) -> String {
    let schedule = match habit.schedule_kind {
        HabitScheduleKind::Daily => "daily".to_string(),
        HabitScheduleKind::Weekdays => format!("on {:?}", habit.weekdays),
        HabitScheduleKind::EveryNDays => format!("every {:?} days", habit.schedule_interval),
        kind => format!("{kind:?} {}", habit.target_per_week),
    };
    let first = habit.scheduled_dates.as_deref().and_then(<[_]>::first);
    format!(
        "{}: {schedule}, from {}, streak {}, {:?} %, done {:?}",
        habit.name,
        first.map_or("-", String::as_str),
        habit.streak,
        habit.completion_rate,
        habit.completed_dates
    )
}

/// What the view shows of every habit, now and after the notebook was opened again.
fn shown(shell: &mut AppShell) -> Vec<String> {
    let now: Vec<_> = summary(shell).habits.iter().map(shows).collect();
    reopen(shell);
    let again: Vec<_> = summary(shell).habits.iter().map(shows).collect();
    assert_eq!(now, again, "opened again");
    now
}

fn shown_of(shell: &mut AppShell, name: &str) -> String {
    let all = shown(shell);
    let of = |shown: &&String| shown.starts_with(&format!("{name}: "));
    let found = all.iter().find(of);
    found
        .unwrap_or_else(|| panic!("no {name:?} in {all:?}"))
        .clone()
}

fn id_of(shell: &mut AppShell, name: &str) -> String {
    find_habit(&summary(shell), name).id.clone()
}

fn delete(shell: &mut AppShell, id: &str) {
    rpc(shell, "habits.delete", json!({ "habitId": id }));
}

/// Adds a habit in the form, due on `weekdays` or, without any, every day.
fn add(shell: &mut AppShell, name: &str, weekdays: &[u8], write_to_markdown: bool) -> HabitEntry {
    let kind = if weekdays.is_empty() {
        "daily"
    } else {
        "weekdays"
    };
    let params = json!({
        "name": name, "scheduleKind": kind, "weekdays": weekdays,
        "writeToMarkdown": write_to_markdown,
    });
    let added: HabitsToggleResult =
        serde_json::from_value(rpc(shell, "habits.create", params)).unwrap();
    added.habit
}

fn log(shell: &mut AppShell, name: &str, day: &str, state: &str) {
    let params = json!({ "habitId": id_of(shell, name), "date": day, "state": state });
    rpc(shell, "habits.log", params);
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

// ---- What older versions left --------------------------------------------------------------------

/// `.brulion/habits.json` as 0.54.0 wrote it after "Medytacja" was deleted and added again.
fn added_again_in_0_54_0(weekdays: &[u8]) -> Value {
    let (kind, target, memory) = if weekdays.is_empty() {
        ("daily", 7, "daily")
    } else {
        ("weekdays", 2, "2,4")
    };
    json!({
        "habits": [{
            "id": "hab-ef0ad8b3bade30c4", "name": "Medytacja", "targetPerWeek": target,
            "scheduleKind": kind, "weekdays": weekdays, "kind": "boolean", "targetValue": null,
            "unit": null, "completedDates": ["2026-12-17"], "skippedDates": [],
            "journalDates": { "2026-12": "17" }, "valuesByDate": {},
        }],
        "deletedIds": [
            "hab-efdf482569e6fa49", "name:medytacja",
            format!("schedule:hab-ef0ad8b3bade30c4:{memory}"),
        ],
    })
}

/// The same as 0.53.0 wrote it: no copies, no memory of the schedule, and the old id again.
fn added_again_in_0_53_0(weekdays: &[u8]) -> Value {
    let mut store = added_again_in_0_54_0(weekdays);
    let habit = store["habits"][0].as_object_mut().unwrap();
    habit.remove("journalDates");
    habit.insert("id".into(), json!("hab-efdf482569e6fa49"));
    store["deletedIds"] = json!(["hab-efdf482569e6fa49", "name:medytacja"]);
    store
}

#[test]
fn an_update_changes_nothing_of_a_habit_added_again_in_an_older_version() {
    let weekdays: &[u8] = &[2, 4];
    for (store_before, schedule, from) in [
        (added_again_in_0_54_0(weekdays), "on [2, 4]", "2026-12-17"),
        (added_again_in_0_54_0(&[]), "daily", "2026-12-17"),
        (added_again_in_0_53_0(weekdays), "on [2, 4]", "2026-12-17"),
        (added_again_in_0_53_0(&[]), "daily", "2026-12-17"),
    ] {
        let old = "- Medytacja\n  habit:: codziennie\n  start:: 2026-10-01\n";
        let second = if schedule == "daily" {
            "- Medytacja\n  habit:: codziennie\n"
        } else {
            "- Medytacja\n  habit:: wt, czw\n"
        };
        let defined = format!("{old}{second}");
        let text = store_before.to_string();
        let (mut shell, fs) = notebook(&[
            ("Nawyki.md", &defined),
            (
                "journals/2026-12-17.md",
                "- [x] Medytacja #nawyk ✅ 2026-12-17\n",
            ),
            (STORE, &text),
        ]);
        let start = format!("Medytacja: {schedule}, from {from}, ");
        let before = shown_of(&mut shell, "Medytacja");
        assert!(before.starts_with(&start), "{before}");
        let rate = if schedule == "daily" {
            "Some(20)"
        } else {
            "Some(100)"
        };
        assert!(before.contains(rate), "{before}");
        assert_eq!(note(&fs, STORE), text, "looking writes nothing");

        // A tick saves the file: the note still says nothing about this habit.
        log(&mut shell, "Medytacja", "2026-12-22", "done");
        let after = shown_of(&mut shell, "Medytacja");
        assert!(after.starts_with(&start), "{after}");
        assert_eq!(note(&fs, "Nawyki.md"), defined);
    }
}

/// Two habits "Bieg" in 0.54.0, of which the one the note is of was deleted: by its name, or after
/// it was renamed to "Marsz".
#[test]
fn an_update_changes_nothing_of_the_habit_left_of_two() {
    for hidden in ["name:bieg", "name:marsz"] {
        let store_before = json!({
            "habits": [{
                "id": "hab-faa12326cc7e016d", "name": "Bieg", "targetPerWeek": 2,
                "scheduleKind": "weekdays", "weekdays": [2, 4], "kind": "boolean",
                "targetValue": null, "unit": null, "completedDates": [], "skippedDates": [],
                "valuesByDate": {},
            }],
            "deletedIds": [
                "hab-dea43b9bd09c057c", hidden, "renamed:bieg",
                "schedule:hab-faa12326cc7e016d:2,4",
            ],
        });
        let first = "- Bieg\n  habit:: codziennie\n  start:: 2026-10-01\n";
        let (mut shell, _) = notebook(&[
            ("Nawyki.md", &format!("{first}- Bieg\n  habit:: wt, czw\n")),
            (STORE, &store_before.to_string()),
        ]);
        let expected = "Bieg: on [2, 4], from 2026-12-22, streak 0, None %, done []";
        assert_eq!(shown(&mut shell), [expected], "{hidden}");
        add(&mut shell, "Inny", &[], false);
        assert_eq!(shown_of(&mut shell, "Bieg"), expected, "{hidden}");
    }
}

const TWO_DEFINED: &str = "- Bieg\n  habit:: codziennie\n  start:: 2026-12-20\n\
                           - Marsz\n  habit:: wt, czw\n  start:: 2026-12-01\n";

/// "Bieg" renamed to "Marsz" in 0.54.0, where the first habit of a name took its definition.
#[test]
fn an_update_changes_nothing_of_a_habit_renamed_to_the_name_of_another() {
    let habit = |id: &str, kind: &str, weekdays: &[u8], start: &str| {
        json!({
            "id": id, "name": "Marsz", "targetPerWeek": if weekdays.is_empty() { 7 } else { 2 },
            "scheduleKind": kind, "weekdays": weekdays, "startDate": start, "kind": "boolean",
            "targetValue": null, "unit": null, "completedDates": [], "skippedDates": [],
            "valuesByDate": {},
        })
    };
    let store_before = json!({
        "habits": [
            habit("hab-dea43b9bd09c057c", "daily", &[], "2026-12-20"),
            habit("hab-90c9dba4e1b88436", "weekdays", &[2, 4], "2026-12-01"),
        ],
        "deletedIds": [
            "renamed:bieg", "schedule:hab-90c9dba4e1b88436:2,4",
            "schedule:hab-dea43b9bd09c057c:daily",
        ],
    });
    let text = store_before.to_string();
    let (mut shell, _) = notebook(&[("Nawyki.md", TWO_DEFINED), (STORE, &text)]);
    let marsz = "Marsz: on [2, 4], from 2026-12-01, streak 0, Some(0) %, done []";
    assert_eq!(shown(&mut shell), [marsz, marsz]);
}

// ---- One habit changed, the others not -----------------------------------------------------------

#[test]
fn a_habit_renamed_to_the_name_of_another_leaves_that_one_its_definition() {
    let (mut shell, fs) = notebook(&[("Nawyki.md", TWO_DEFINED)]);
    let before = shown(&mut shell);
    let id = id_of(&mut shell, "Bieg");
    let rename = json!({ "habitId": id, "name": "Marsz" });
    rpc(&mut shell, "habits.update", rename);
    let renamed = before[0].replace("Bieg", "Marsz");
    assert_eq!(shown(&mut shell), [renamed.clone(), before[1].clone()]);

    put(
        &fs,
        "Nawyki.md",
        &TWO_DEFINED.replace("wt, czw", "co 2 dni"),
    );
    reopen(&mut shell);
    let after = shown(&mut shell);
    assert_eq!(after[0], renamed);
    assert!(after[1].starts_with("Marsz: every Some(2) days, from 2026-12-01, "));
}

#[test]
fn a_new_habit_with_the_old_name_of_a_renamed_one_leaves_that_one_and_its_definition_alone() {
    // The definition stands in the page new habits go to, and in notes that sort after it.
    for page in [
        "Nawyki.md",
        "Zdrowie.md",
        "journals/2026-12-01.md",
        "templates/Dziennik.md",
    ] {
        let defined = "- Bieg\n  habit:: codziennie\n  start:: 2026-12-01\n";
        let (mut shell, fs) = notebook(&[(page, defined)]);
        let id = id_of(&mut shell, "Bieg");
        let rename = json!({ "habitId": id, "name": "Marsz" });
        rpc(&mut shell, "habits.update", rename);
        let marsz = shown_of(&mut shell, "Marsz");
        assert!(
            marsz.starts_with("Marsz: daily, from 2026-12-01, "),
            "{marsz}"
        );

        add(&mut shell, "Bieg", &[6], true);
        assert_eq!(shown_of(&mut shell, "Marsz"), marsz, "{page}");
        let bieg = shown_of(&mut shell, "Bieg");
        assert!(bieg.starts_with("Bieg: on [6], "), "{page}: {bieg}");
        // Nobody would read a second definition of the name: none is written.
        assert_eq!(note(&fs, page), defined, "{page}");
        let is_made = fs.file("/vault/Nawyki.md").is_some();
        assert_eq!(is_made, page == "Nawyki.md", "{page}");

        // Nor does deleting the new one: the first definition is still followed.
        let new = id_of(&mut shell, "Bieg");
        delete(&mut shell, &new);
        assert_eq!(shown(&mut shell), [marsz.as_str()], "{page}");
        put(&fs, page, &defined.replace("codziennie", "co 2 dni"));
        reopen(&mut shell);
        let marsz = shown(&mut shell);
        assert!(marsz[0].starts_with("Marsz: every Some(2) days, from 2026-12-01, "));
        assert_eq!(marsz.len(), 1, "{marsz:?}");
    }
}

#[test]
fn deleting_a_renamed_habit_changes_nothing_of_the_new_one_with_its_old_name() {
    let defined = "- Bieg\n  habit:: codziennie\n  start:: 2026-12-01\n";
    let (mut shell, _) = notebook(&[("Nawyki.md", defined)]);
    let id = id_of(&mut shell, "Bieg");
    let rename = json!({ "habitId": id, "name": "Marsz" });
    rpc(&mut shell, "habits.update", rename);
    add(&mut shell, "Bieg", &[6], true);
    let bieg = shown_of(&mut shell, "Bieg");
    delete(&mut shell, &id);
    assert_eq!(shown(&mut shell), [bieg]);
}

#[test]
fn deleting_one_of_two_habits_of_one_name_changes_nothing_of_the_other() {
    let defined = "- Ćwiczenia\n  habit:: codziennie\n  start:: 2026-12-01\n";
    for delete_first in [true, false] {
        let (mut shell, fs) = notebook(&[("Nawyki.md", defined)]);
        let first = only_habit(&mut shell);
        let second = add(&mut shell, "Ćwiczenia", &[2, 4], true);
        assert_eq!(note(&fs, "Nawyki.md"), defined, "one definition stays");
        let (gone, left) = if delete_first {
            (&first, &second)
        } else {
            (&second, &first)
        };
        assert_eq!(shown(&mut shell), [shows(&first), shows(&second)]);
        delete(&mut shell, &gone.id);
        assert_eq!(shown(&mut shell), [shows(left)], "{delete_first}");

        // The first one goes on following the note; the second one never did.
        put(&fs, "Nawyki.md", &defined.replace("codziennie", "co 2 dni"));
        reopen(&mut shell);
        let edited = shown(&mut shell);
        if delete_first {
            assert_eq!(edited, [shows(left)]);
        } else {
            assert!(edited[0].starts_with("Ćwiczenia: every Some(2) days, from 2026-12-01"));
            assert_eq!(edited.len(), 1, "{edited:?}");
        }
    }
}

#[test]
fn a_habit_added_again_and_renamed_follows_its_definition_as_any_other() {
    let (mut shell, fs) = notebook(&[("Nawyki.md", "- Bieg\n  habit:: codziennie\n")]);
    let id = id_of(&mut shell, "Bieg");
    delete(&mut shell, &id);
    let id = add(&mut shell, "Bieg", &[2, 4], true).id;
    let rename = json!({ "habitId": id, "name": "Marsz" });
    rpc(&mut shell, "habits.update", rename);
    put(&fs, "Nawyki.md", "- Bieg\n  habit:: pn, pt\n");
    reopen(&mut shell);
    let marsz = shown(&mut shell);
    assert!(marsz[0].starts_with("Marsz: on [1, 5], "), "{marsz:?}");
    delete(&mut shell, &id);
    assert_eq!(shown(&mut shell), Vec::<String>::new());
}

// ---- The definition brought in line --------------------------------------------------------------

/// Adds "Bieg" again, due on Tuesdays and Thursdays, over the note `before`; gives what is shown
/// then.
fn added_again_over(before: &str) -> (AppShell, MemFs, String) {
    let (mut shell, fs) = notebook(&[("Nawyki.md", before)]);
    let id = id_of(&mut shell, "Bieg");
    delete(&mut shell, &id);
    add(&mut shell, "Bieg", &[2, 4], true);
    let bieg = shown_of(&mut shell, "Bieg");
    assert!(
        bieg.starts_with("Bieg: on [2, 4], from 2026-12-22, "),
        "{bieg}"
    );
    (shell, fs, bieg)
}

#[test]
fn only_the_definition_itself_changes_when_a_habit_is_added_again() {
    for (before, after) in [
        // A block id stays, also one behind a `start::` that goes.
        (
            "- Bieg\n  habit:: codziennie ^bieg\n\nZobacz [[#^bieg]]\n",
            "- Bieg\n  habit:: wt, czw ^bieg\n\nZobacz [[#^bieg]]\n",
        ),
        (
            "- Bieg\r\n  habit:: codziennie\r\n  start:: 2026-10-01 ^bieg\r\n- Inne\r\n",
            "- Bieg\r\n  habit:: wt, czw ^bieg\r\n- Inne\r\n",
        ),
        (
            "- Bieg\n  habit:: codziennie\n  powód:: zdrowie\n  start:: 2026-10-01 ^bieg",
            "- Bieg\n  habit:: wt, czw\n  powód:: zdrowie ^bieg",
        ),
        // The `start::` below a child is its parent's.
        (
            "- Projekt\n  - Bieg\n    habit:: codziennie\n  start:: 2026-10-01\n",
            "- Projekt\n  - Bieg\n    habit:: wt, czw\n  start:: 2026-10-01\n",
        ),
        (
            "- Zdrowie\r\n\t- Bieg\r\n\t\thabit::   codziennie  \r\n\t\tod:: [[2026-10-01]]\r\n\t- Inne",
            "- Zdrowie\r\n\t- Bieg\r\n\t\thabit::   wt, czw  \r\n\t- Inne",
        ),
        // It says what was chosen already, in words of its own.
        (
            "- Bieg\n  habit:: wtorek i czwartek\n",
            "- Bieg\n  habit:: wtorek i czwartek\n",
        ),
        // Of two in one block the last counts, and `habit::` before `nawyk::`, as for the command line.
        (
            "- Bieg\n  habit:: codziennie\n  habit:: pn\n",
            "- Bieg\n  habit:: codziennie\n  habit:: wt, czw\n",
        ),
        (
            "- Bieg\n  habit:: codziennie\n  habit:: codziennie\n",
            "- Bieg\n  habit:: codziennie\n  habit:: wt, czw\n",
        ),
        (
            "- Bieg\r\n  nawyk:: codziennie\r\n  habit:: codziennie\r\n",
            "- Bieg\r\n  nawyk:: codziennie\r\n  habit:: wt, czw\r\n",
        ),
        (
            "- Bieg\n  habit:: codziennie\n  nawyk:: codziennie\n",
            "- Bieg\n  habit:: wt, czw\n  nawyk:: codziennie\n",
        ),
        // Their `start::` is one, on either side of both.
        (
            "- Bieg\n  start:: 2026-10-01\n  habit:: codziennie\n  habit:: pn\n",
            "- Bieg\n  habit:: codziennie\n  habit:: wt, czw\n",
        ),
        (
            "- Bieg\n  habit:: codziennie\n  nawyk:: pn\n  start:: 2026-10-01\n",
            "- Bieg\n  habit:: wt, czw\n  nawyk:: pn\n",
        ),
        // No schedule yet, and blanks behind the id.
        (
            "- Bieg\n  habit:: ^bieg  \n",
            "- Bieg\n  habit:: wt, czw ^bieg  \n",
        ),
        ("- Bieg\n  habit::  \n", "- Bieg\n  habit:: wt, czw\n"),
    ] {
        let (_, fs, _) = added_again_over(before);
        assert_eq!(note(&fs, "Nawyki.md"), after);
    }
}

#[test]
fn a_block_id_and_the_start_of_a_parent_are_no_part_of_a_definition() {
    let (mut shell, _) = notebook(&[(
        "Nawyki.md",
        "- Projekt\n  - Bieg\n    habit:: codziennie\n  start:: 2026-10-01\n- Joga\n  habit:: \
         codziennie ^joga\n- Łyżwy\n  habit:: codziennie\n  start:: 2026-12-20 ^zima\n",
    )]);
    let from = |day: &str| format!("daily, from {day}, streak 0, Some(0) %, done []");
    let today = "daily, from 2026-12-22, streak 0, None %, done []";
    assert_eq!(
        shown(&mut shell),
        [
            format!("Bieg: {today}"),
            format!("Joga: {today}"),
            format!("Łyżwy: {}", from("2026-12-20")),
        ]
    );
}

#[test]
fn a_definition_in_a_comment_is_neither_changed_nor_followed() {
    for (open, close) in [("<!--", "-->"), ("%%", "%%")] {
        // The second one says what is chosen in the form already.
        for schedule in ["codziennie", "wt, czw"] {
            let before = format!("{open}\n- Bieg\n  habit:: {schedule}\n{close}\n");
            let (mut shell, fs, bieg) = added_again_over(&before);
            assert_eq!(note(&fs, "Nawyki.md"), before);
            put(&fs, "Nawyki.md", &before.replace(schedule, "pn, pt"));
            reopen(&mut shell);
            assert_eq!(shown(&mut shell), [bieg], "{before}");
        }
    }
}

/// The view shows a habit for each of these, as it always has, but the text is the person's: the
/// command line finds none in it or another one, or a line that would change has a comment.
const NO_DEFINITIONS: &[&str] = &[
    "| Nawyk | Zapis | Uwagi |\n| --- | --- | --- |\n| Łyżwy | habit:: codziennie | ważne |\n",
    "- Łyżwy habit:: codziennie to tylko przykład zapisu, a dalej ważny tekst.\n",
    "- Łyżwy [habit:: codziennie]\n",
    "- Łyżwy habit:: codziennie\n",
    // Comments, on a line that would change or around it.
    "- Łyżwy\r\n  habit:: codziennie %%gęślą jaźń%%\r\n",
    "- Łyżwy\n  habit:: codziennie <!-- gęślą jaźń -->\n",
    "- Łyżwy\n  habit:: codziennie\n  powód:: zdrowie %%jaźń%%\n  start:: 2026-10-01 ^zima\n",
    "- Zimą\n  <!--\n  - Łyżwy\n    habit:: codziennie\n    start:: 2026-10-01\n  -->\n",
    "- Łyżwy\r\n  <!--\r\n  habit:: codziennie\r\n  -->\r\n",
    // Code and formulas.
    "- ```md\r\n  - Łyżwy\r\n    habit:: codziennie\r\n    start:: 2026-10-01\r\n  ```\r\n",
    "> ```md\n> - Łyżwy\n>   habit:: codziennie\n>   start:: 2026-10-01\n> ```\n",
    "$$\n- Łyżwy\n  habit:: codziennie\n  start:: 2026-10-01\n$$\n",
    // A heading has no properties, and the habit of the last one is "Zimą".
    "## Łyżwy\nhabit:: codziennie\n",
    "- Zimą\n  Łyżwy\n  habit:: codziennie\n",
    // A block without a name defines nothing, and the next one is called "powód:: zdrowie".
    "-\n  habit:: codziennie\n",
    "-\n  powód:: zdrowie\n  habit:: codziennie\n  start:: 2026-10-01\n",
    "- #zdrowie\n  habit:: codziennie\n",
    "- [ ] #nawyk\n  habit:: codziennie\n",
];

#[test]
fn text_that_only_looks_like_a_definition_is_never_changed() {
    let mut wrong = Vec::new();
    for text in NO_DEFINITIONS {
        let (mut shell, fs) = notebook(&[("Nawyki.md", text)]);
        let found = only_habit(&mut shell);
        delete(&mut shell, &found.id);
        let added = shows(&add(&mut shell, &found.name, &[2, 4], true));
        let chosen = ": on [2, 4], from 2026-12-22, streak 0, None %, done []";
        assert_eq!(added, format!("{}{chosen}", found.name));
        let after = (note(&fs, "Nawyki.md"), shown(&mut shell));
        if after != ((*text).to_string(), vec![added]) {
            wrong.push(after);
        }
    }
    assert!(wrong.is_empty(), "{} changed: {wrong:#?}", wrong.len());
}

#[test]
fn a_definition_goes_before_text_that_only_looks_like_one() {
    let example =
        "- ```md\r\n  - Łyżwy\r\n    habit:: codziennie\r\n    start:: 2026-10-01\r\n  ```\r\n";
    let heading = "## Łyżwy\nhabit:: codziennie\n\n";
    for (example, above) in [(example, ""), ("Nic.\n", heading)] {
        let real = |schedule: &str| format!("{above}- Łyżwy\n  habit:: {schedule}\n");
        let before = format!("{}  start:: 2026-12-18\n", real("co 2 dni"));
        // Notes count by path.
        let (mut shell, fs) = notebook(&[("Jak pisać.md", example), ("Nawyki.md", &before)]);
        let lyzwy = shown(&mut shell);
        assert_eq!(
            lyzwy,
            ["Łyżwy: every Some(2) days, from 2026-12-18, streak 0, Some(0) %, done []"]
        );
        let id = id_of(&mut shell, "Łyżwy");
        delete(&mut shell, &id);
        add(&mut shell, "Łyżwy", &[2, 4], true);
        assert_eq!(note(&fs, "Jak pisać.md"), example);
        assert_eq!(note(&fs, "Nawyki.md"), real("wt, czw"));

        put(&fs, "Nawyki.md", &real("pn, pt"));
        reopen(&mut shell);
        let lyzwy = shown(&mut shell);
        assert!(lyzwy[0].starts_with("Łyżwy: on [1, 5], "), "{lyzwy:?}");
        assert_eq!(lyzwy.len(), 1, "{lyzwy:?}");
    }
}

#[test]
fn an_id_in_the_middle_of_a_block_is_part_of_the_schedule() {
    let before = "- Bieg\n  habit:: codziennie ^mid\n  powód:: zdrowie\n";
    let (_, fs, _) = added_again_over(before);
    assert_eq!(
        note(&fs, "Nawyki.md"),
        "- Bieg\n  habit:: wt, czw\n  powód:: zdrowie\n"
    );
}

#[test]
fn a_note_that_comes_later_changes_nothing_of_a_habit_added_again_without_one() {
    let old = "- Łyżwy\n  habit:: codziennie\n  start:: 2026-10-01\n";
    let (mut shell, fs) = notebook(&[("Nawyki.md", old)]);
    let id = id_of(&mut shell, "Łyżwy");
    delete(&mut shell, &id);
    assert!(fs.remove_file("/vault/Nawyki.md"));
    reopen(&mut shell);
    let added = shows(&add(&mut shell, "Łyżwy", &[2, 4], false));
    assert_eq!(shown(&mut shell), [added.as_str()]);
    put(&fs, "Nawyki.md", old);
    reopen(&mut shell);
    assert_eq!(shown(&mut shell), [added]);
}

#[test]
fn a_note_that_is_not_brought_in_line_leaves_the_habit_as_it_was_chosen() {
    let old = "- Bieg\n  habit:: codziennie\n  start:: 2026-10-01\n";
    let chosen = "Bieg: on [2, 4], from 2026-12-22, streak 0, None %, done []";
    let start = || {
        let (mut shell, fs) = notebook(&[("Nawyki.md", old)]);
        let id = id_of(&mut shell, "Bieg");
        delete(&mut shell, &id);
        (shell, fs)
    };

    // The write is refused.
    let (mut shell, fs) = start();
    fs.refuse_replaces(Some("Nawyki.md"), 100, false, "dysk pełny", None);
    let added = add(&mut shell, "Bieg", &[2, 4], true);
    fs.refuse_replaces(None, 0, false, "", None);
    assert_eq!(shows(&added), chosen);
    assert_eq!(shown(&mut shell), [chosen], "the write was refused");
    assert_eq!(note(&fs, "Nawyki.md"), old);

    // Another program changes the note at that very moment: its text stays.
    let (mut shell, fs) = start();
    let theirs = format!("{old}- Z telefonu\n");
    let sync = {
        let (fs, theirs) = (fs.clone(), theirs.clone());
        move || {
            fs.write_file("/vault/Nawyki.md", theirs.as_bytes(), None);
        }
    };
    let sync = Some(Arc::new(sync) as Arc<dyn Fn() + Send + Sync>);
    fs.refuse_replaces(Some("Nawyki.md"), 1, true, "zajęty", sync);
    add(&mut shell, "Bieg", &[2, 4], true);
    fs.refuse_replaces(None, 0, false, "", None);
    assert_eq!(shown(&mut shell), [chosen], "the note had changed");
    assert_eq!(note(&fs, "Nawyki.md"), theirs);

    // The notes are not to be written.
    let (mut shell, fs) = start();
    let added = add(&mut shell, "Bieg", &[2, 4], false);
    assert_eq!(shows(&added), chosen);
    assert_eq!(shown(&mut shell), [chosen], "writeToMarkdown: false");
    assert_eq!(note(&fs, "Nawyki.md"), old);

    // Deleted and added once more, the note takes it.
    let id = id_of(&mut shell, "Bieg");
    delete(&mut shell, &id);
    add(&mut shell, "Bieg", &[2, 4], true);
    assert_eq!(shown(&mut shell), [chosen]);
    assert_eq!(note(&fs, "Nawyki.md"), "- Bieg\n  habit:: wt, czw\n");
}

#[test]
fn a_change_of_a_habit_reads_the_notes_once() {
    let texts: Vec<_> = (0..200).map(|n| format!("Notatka {n}.md")).collect();
    let mut files: Vec<_> = texts
        .iter()
        .map(|path| (path.as_str(), "- wpis\n"))
        .collect();
    files.push(("Nawyki.md", "- Bieg\n  habit:: codziennie\n"));
    let (mut shell, fs) = notebook(&files);
    let id = id_of(&mut shell, "Bieg");
    for change in ["delete", "add"] {
        let before = fs.reads();
        if change == "delete" {
            delete(&mut shell, &id);
        } else {
            add(&mut shell, "Bieg", &[2, 4], true);
        }
        let reads = fs.reads() - before;
        assert!(reads < 300, "{change}: {reads} reads of 201 notes");
    }
}

#[test]
fn days_in_the_notes_come_back_with_a_habit_added_again_and_those_of_the_file_do_not() {
    let habit = json!({
        "id": "hab-stary", "name": "Bieg", "targetPerWeek": 7, "scheduleKind": "daily",
        "weekdays": [], "completedDates": ["2026-12-20"], "skippedDates": [], "valuesByDate": {},
    });
    let (mut shell, _) = notebook(&[
        ("journals/2026-12-21.md", "- [x] Bieg #nawyk\n"),
        (STORE, &json!({ "habits": [habit] }).to_string()),
    ]);
    let before = only_habit(&mut shell);
    assert_eq!(before.completed_dates, ["2026-12-20", "2026-12-21"]);
    delete(&mut shell, "hab-stary");
    add(&mut shell, "Bieg", &[], true);
    assert_eq!(only_habit(&mut shell).completed_dates, ["2026-12-21"]);
}

// ---- The first recorded day ----------------------------------------------------------------------

const FIRST_OPEN: &[(&str, &str)] = &[
    (
        "Nawyki.md",
        "- Medytacja\n  habit:: codziennie\n- Bieg\n  habit:: codziennie\n",
    ),
    ("journals/2026-12-13.md", "- [ ] Medytacja #nawyk\n"),
    ("journals/2026-12-21.md", "- [x] Medytacja #nawyk\n"),
];
const FROM_13: &str =
    "Medytacja: daily, from 2026-12-13, streak 1, Some(11) %, done [\"2026-12-21\"]";
const FROM_21: &str =
    "Medytacja: daily, from 2026-12-21, streak 1, Some(100) %, done [\"2026-12-21\"]";

#[test]
fn an_open_check_goes_with_its_note() {
    // Deleted in the app, or by another program; the tick before it saves the copies.
    for in_the_app in [true, false] {
        let (mut shell, fs) = notebook(FIRST_OPEN);
        log(&mut shell, "Bieg", "2026-12-21", "done");
        assert_eq!(shown_of(&mut shell, "Medytacja"), FROM_13);
        let copies = &store(&fs)["habits"][0];
        assert_eq!(copies["openDates"], json!({ "2026-12": "13" }));
        assert_eq!(copies["journalDates"], json!({ "2026-12": "21" }));
        if in_the_app {
            let page = json!({ "pageId": "journals/2026-12-13.md" });
            rpc(&mut shell, "page.delete", page);
        } else {
            assert!(fs.remove_file("/vault/journals/2026-12-13.md"));
            reopen(&mut shell);
        }
        assert_eq!(shown_of(&mut shell, "Medytacja"), FROM_21, "{in_the_app}");
        log(&mut shell, "Bieg", "2026-12-22", "done");
        assert_eq!(shown_of(&mut shell, "Medytacja"), FROM_21, "{in_the_app}");
    }
}

#[test]
fn an_open_check_goes_with_its_line_after_a_save_by_0_54_0() {
    let (mut shell, fs) = notebook(FIRST_OPEN);
    log(&mut shell, "Bieg", "2026-12-21", "done");
    // 0.54.0 writes the lists it does not know back as they are, and its own from the notes.
    let mut saved = store(&fs);
    assert_eq!(saved["habits"][0]["openDates"], json!({ "2026-12": "13" }));
    saved["habits"][0]["journalDates"] = json!({ "2026-12": "21" });
    put(&fs, STORE, &saved.to_string());
    put(&fs, "journals/2026-12-13.md", "- zwykły dzień\n");
    reopen(&mut shell);
    assert_eq!(shown_of(&mut shell, "Medytacja"), FROM_21);
}

#[test]
fn open_checks_of_a_new_habit_with_other_tags_leave_the_one_they_counted_for() {
    let (mut shell, _) = notebook(&[
        ("Nawyki.md", "- Leki\n  habit:: codziennie\n"),
        ("journals/2026-12-13.md", "- [ ] Leki #wieczór #nawyk\n"),
        ("journals/2026-12-21.md", "- [x] Leki #nawyk\n"),
    ]);
    let leki = shown_of(&mut shell, "Leki");
    assert!(leki.starts_with("Leki: daily, from 2026-12-13, "), "{leki}");
    add(&mut shell, "Leki #wieczór", &[], false);
    let shown = shown(&mut shell);
    assert!(shown[0].starts_with("Leki: daily, from 2026-12-21, "));
    assert!(shown[1].starts_with("Leki #wieczór: daily, from 2026-12-13, "));
}

#[test]
fn a_renamed_habit_keeps_its_start() {
    let (mut shell, _) = notebook(FIRST_OPEN);
    let id = id_of(&mut shell, "Medytacja");
    let rename = json!({ "habitId": id, "name": "Cisza" });
    rpc(&mut shell, "habits.update", rename);
    let expected = FROM_13.replace("Medytacja", "Cisza");
    assert_eq!(shown_of(&mut shell, "Cisza"), expected);
}

#[test]
fn an_open_check_counts_while_its_note_is_encrypted() {
    // Nothing is looked at or saved before: the encryption alone keeps the copy.
    let (mut shell, fs) = notebook(FIRST_OPEN);
    let page = "journals/2026-12-13.md";
    let encrypt = json!({ "pageId": page, "password": "zażółć-gęślą-12" });
    rpc(&mut shell, "encryption.encryptNote", encrypt);
    let page = json!({ "pageId": "journals/2026-12-13.mdenc" });
    rpc(&mut shell, "encryption.lockNote", page);
    assert!(fs.file("/vault/journals/2026-12-13.md").is_none());
    assert!(fs.file("/vault/journals/2026-12-13.mdenc").is_some());
    assert_eq!(shown_of(&mut shell, "Medytacja"), FROM_13);
    // Another change saves the file: the copy stays as long as the note is there.
    log(&mut shell, "Bieg", "2026-12-22", "done");
    assert_eq!(shown_of(&mut shell, "Medytacja"), FROM_13);
    // Ticked and taken back, it is open as before.
    log(&mut shell, "Medytacja", "2026-12-13", "done");
    log(&mut shell, "Medytacja", "2026-12-13", "clear");
    assert_eq!(shown_of(&mut shell, "Medytacja"), FROM_13);
}

#[test]
fn a_partial_number_taken_back_does_not_move_the_start() {
    let (mut shell, _) = notebook(&[]);
    let new = json!({
        "name": "Woda", "scheduleKind": "daily", "kind": "numeric", "targetValue": 8.0,
        "unit": "szklanek", "writeToMarkdown": true,
    });
    rpc(&mut shell, "habits.create", new);
    let id = id_of(&mut shell, "Woda");
    for (day, value) in [("2026-12-13", 4.0), ("2026-12-21", 8.0)] {
        let params = json!({ "habitId": id, "date": day, "value": value });
        rpc(&mut shell, "habits.log", params);
    }
    let expected = FROM_13.replace("Medytacja", "Woda");
    assert_eq!(shown_of(&mut shell, "Woda"), expected);
    log(&mut shell, "Woda", "2026-12-13", "clear");
    assert_eq!(shown_of(&mut shell, "Woda"), expected);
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
        Case {
            label: "pl-two-schedules-and-one-start",
            lang: UiLanguage::Pl,
            lang_code: "pl",
            today: date(2026, 12, 10),
            files: &[
                (
                    "Nawyki.md",
                    "- Ćwiczenia\n  start:: 2026-12-06\n  habit:: pn\n  habit:: codziennie\n\
                     - Łyżwy\n  habit:: codziennie\n  nawyk:: pn\n  start:: 2026-12-07\n",
                ),
                (
                    "journals/2026-12-08.md",
                    "- [x] Ćwiczenia #nawyk\n- [x] Łyżwy #nawyk\n",
                ),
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
