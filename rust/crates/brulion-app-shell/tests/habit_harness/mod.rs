//! What the tests of the Habits view share: a notebook in memory, its RPC and the built-in
//! `nawyki` plugin (`brulion-cli habit list`) over the same files.
// Each test binary uses its own part.
#![allow(dead_code)]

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

pub const STORE: &str = ".brulion/habits.json";

/// The day [`notebook`] is open on, a Tuesday.
pub const TODAY: Date = date(2026, 12, 22);

pub fn make_shell_on(lang: UiLanguage, today: Date) -> (AppShell, MemFs) {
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
pub fn notebook(files: &[(&str, &str)]) -> (AppShell, MemFs) {
    let (mut shell, fs) = make_shell_on(UiLanguage::Pl, TODAY);
    for (path, text) in files {
        put(&fs, path, text);
    }
    reopen(&mut shell);
    (shell, fs)
}

/// Writes a file of the notebook as another program does; [`reopen`] takes it in.
pub fn put(fs: &MemFs, path: &str, text: &str) {
    let path = format!("/vault/{path}");
    fs.mkdir_p(path.rsplit_once('/').unwrap().0);
    assert!(fs.write_file(&path, text.as_bytes(), None), "{path}");
}

pub fn note(fs: &MemFs, path: &str) -> String {
    read_text(fs, &format!("/vault/{path}"))
}

pub fn store(fs: &MemFs) -> Value {
    serde_json::from_str(&note(fs, STORE)).unwrap()
}

/// What the view shows of a habit: its name, schedule, start, streak, rate and ticks. The first
/// scheduled day is the start of a habit due every day.
pub fn shows(habit: &HabitEntry) -> String {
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
pub fn shown(shell: &mut AppShell) -> Vec<String> {
    let now: Vec<_> = summary(shell).habits.iter().map(shows).collect();
    reopen(shell);
    let again: Vec<_> = summary(shell).habits.iter().map(shows).collect();
    assert_eq!(now, again, "opened again");
    now
}

pub fn shown_of(shell: &mut AppShell, name: &str) -> String {
    let all = shown(shell);
    let of = |shown: &&String| shown.starts_with(&format!("{name}: "));
    let found = all.iter().find(of);
    found
        .unwrap_or_else(|| panic!("no {name:?} in {all:?}"))
        .clone()
}

pub fn id_of(shell: &mut AppShell, name: &str) -> String {
    find_habit(&summary(shell), name).id.clone()
}

pub fn delete(shell: &mut AppShell, id: &str) {
    rpc(shell, "habits.delete", json!({ "habitId": id }));
}

/// Adds a habit in the form, due on `weekdays` or, without any, every day.
pub fn add(
    shell: &mut AppShell,
    name: &str,
    weekdays: &[u8],
    write_to_markdown: bool,
) -> HabitEntry {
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

pub fn log(shell: &mut AppShell, name: &str, day: &str, state: &str) {
    let params = json!({ "habitId": id_of(shell, name), "date": day, "state": state });
    rpc(shell, "habits.log", params);
}

pub fn rpc(shell: &mut AppShell, method: &str, params: Value) -> Value {
    shell
        .handle_rpc(method, params)
        .unwrap_or_else(|e| panic!("{method} failed: {e:?}"))
}

pub fn reopen(shell: &mut AppShell) {
    rpc(shell, "vault.open", json!({ "path": "/vault" }));
}

pub fn summary(shell: &mut AppShell) -> HabitsSummaryResult {
    serde_json::from_value(rpc(shell, "habits.summary", json!({}))).expect("habits.summary")
}

pub fn only_habit(shell: &mut AppShell) -> HabitEntry {
    let s = summary(shell);
    assert_eq!(s.habits.len(), 1, "expected 1 habit, got {:?}", s.habits);
    s.habits.into_iter().next().unwrap()
}

pub fn find_habit<'a>(sum: &'a HabitsSummaryResult, name: &str) -> &'a HabitEntry {
    sum.habits
        .iter()
        .find(|h| h.name == name)
        .unwrap_or_else(|| panic!("missing habit {name} in {:?}", sum.habits))
}

pub fn read_text(fs: &MemFs, path: &str) -> String {
    String::from_utf8(fs.read(path, 1_000_000).unwrap().unwrap()).unwrap()
}

#[derive(Debug)]
pub struct TestVaultClock;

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
pub fn run_nawyki_list(files: &[(&str, &str)], today: Date, lang: &str, days: i64) -> Variant {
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

/// The view and `brulion-cli habit list` over the same files: the same habits by name, each as
/// understood, with the same streak, rate, ticks and, for a habit due by days, start.
pub fn agrees(label: &str, shell: &mut AppShell, files: &[(&str, &str)], lang: &str) {
    let view = summary(shell);
    let plugin = run_nawyki_list(files, TODAY, lang, 30);
    let plugin_habits = plugin.get("habits").to_list();
    let mut names: Vec<String> = view.habits.iter().map(|h| h.name.clone()).collect();
    let mut plugin_names: Vec<String> = plugin_habits
        .iter()
        .filter(|h| h.get("problem").to_qstring() != "duplicate")
        .map(|h| h.get("name").to_qstring())
        .collect();
    names.sort();
    plugin_names.sort();
    assert_eq!(names, plugin_names, "{label}: names");

    for ours in &view.habits {
        let name = &ours.name;
        let theirs = plugin_habits
            .iter()
            .find(|h| {
                h.get("problem").to_qstring() != "duplicate" && h.get("name").to_qstring() == *name
            })
            .unwrap_or_else(|| panic!("{label}: no {name:?}"));
        // The plugin lists the last 30 days.
        let days = theirs.get("days").to_list();
        let window: BTreeSet<String> = days
            .iter()
            .map(|day| day.get("date").to_qstring())
            .collect();
        let is_understood = ours.schedule_kind != HabitScheduleKind::Invalid;
        assert_eq!(
            is_understood,
            theirs.get("valid").to_bool(),
            "{label}: {name}: whether the schedule is understood"
        );
        let in_state = |state: &str| -> BTreeSet<String> {
            let days = days.iter().filter(|d| d.get("state").to_qstring() == state);
            days.map(|d| d.get("date").to_qstring()).collect()
        };
        let in_window = |days: &[String]| -> BTreeSet<String> {
            let days = days.iter().filter(|d| window.contains(*d));
            days.cloned().collect()
        };
        assert_eq!(
            in_window(&ours.completed_dates),
            in_state("done"),
            "{label}: {name}: done"
        );
        assert_eq!(
            in_window(&ours.skipped_dates),
            in_state("skipped"),
            "{label}: {name}: skipped"
        );
        if !is_understood {
            continue;
        }
        assert_eq!(
            i64::from(ours.streak),
            theirs.get("streak").get("current").to_i64(),
            "{label}: {name}: streak"
        );
        let (expected, met) = (theirs.get("expected").to_i64(), theirs.get("met").to_i64());
        let rate = (expected > 0).then(|| (met as f64 / expected as f64 * 100.0).round() as u32);
        assert_eq!(ours.completion_rate, rate, "{label}: {name}: rate");
        if matches!(
            ours.schedule_kind,
            HabitScheduleKind::Daily | HabitScheduleKind::EveryNDays
        ) {
            let due = ours.scheduled_dates.as_deref().and_then(<[_]>::first);
            let start = theirs.get("start").to_qstring();
            let start = start
                .as_str()
                .max(window.first().map_or("", String::as_str));
            assert_eq!(
                due.map(String::as_str),
                Some(start),
                "{label}: {name}: start"
            );
        }
    }
}

pub fn streak_unit_str(unit: Option<HabitStreakUnit>) -> &'static str {
    match unit {
        Some(HabitStreakUnit::Days) => "days",
        Some(HabitStreakUnit::Times) => "times",
        Some(HabitStreakUnit::Weeks) => "weeks",
        Some(HabitStreakUnit::Months) => "months",
        Some(HabitStreakUnit::Years) => "years",
        None => "",
    }
}
