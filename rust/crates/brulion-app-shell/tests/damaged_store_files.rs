//! The files Brulion keeps beside the notes — `.brulion/habits.json`, `macros.json`,
//! `ext-approvals.json` and this device's `applock.json` — when they are damaged: a file that is
//! there and cannot be read is never taken for one that is not there, so nothing is written over
//! it, and the user is told. One value that is not understood costs that value alone.

use std::io::Read;
use std::sync::{Arc, Mutex};

use brulion_app_shell::{
    AppShell, ExtensionApprovalReviewResult, ExtensionApproveVersionResult, ExtensionsListResult,
    HabitScheduleKind, HabitsSummaryResult, HabitsToggleResult, LockStatus, LockUnlockResult,
    MacrosDeleteResult, MacrosExpandResult, MacrosListResult, MacrosSaveResult, PlatformKind,
    RpcError, ShellConfig, UiLanguage,
};
use brulion_host::testing::FixedClock;
use brulion_vault::{CreateError, FsWriter, MemFs, Meta, Replaced, VaultFs};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

const HABITS: &str = "/vault/.brulion/habits.json";
const MACROS: &str = "/vault/.brulion/macros.json";
const APPROVALS: &str = "/vault/.brulion/ext-approvals.json";
const APPLOCK: &str = "/vault/.brulion/state/applock.json";

const PLUGIN: &str = "wasm:Plugins/Żółw.md";
const PLUGIN_NOTE: &str = concat!(
    "tags:: #plugin\n\n# Żółw\n\n```wat\n(module\n  (memory (export \"memory\") 1)\n",
    "  (func (export \"brulion_abi_version\") (result i32) (i32.const 1)))\n```\n",
);

fn notebook() -> MemFs {
    let fs = MemFs::new();
    fs.mkdir_p("/vault/.brulion/state");
    fs.write_file(
        "/vault/Nawyki.md",
        "- Medytacja\n  habit:: codziennie\n".as_bytes(),
        None,
    );
    fs.write_file("/vault/Plugins/Żółw.md", PLUGIN_NOTE.as_bytes(), None);
    fs
}

/// The app started with the notebook of `fs`, as it opens the last one at every start: Monday
/// 2026-12-07, 10:30.
fn start(fs: Arc<dyn VaultFs>) -> AppShell {
    let dt = jiff::civil::date(2026, 12, 7).at(10, 30, 0, 0);
    AppShell::new(
        fs,
        Arc::new(FixedClock::new(dt, 1_796_639_400_000)),
        ShellConfig {
            platform: PlatformKind::Linux,
            language: UiLanguage::Pl,
            vault_path: Some("/vault".to_owned()),
            ..ShellConfig::default()
        },
    )
}

fn open(fs: &MemFs) -> AppShell {
    start(Arc::new(fs.clone()))
}

/// [`MemFs`] with what can happen to one file between two steps of the app.
struct Meanwhile {
    fs: MemFs,
    /// The file system refuses this file and its `lstat` (a folder that may not be searched, a
    /// network folder that is gone for a moment), until the app writes.
    refused: Mutex<Option<&'static str>>,
    /// The file another program (a sync) writes, and with what, before each of the app's next
    /// writes: after the app has read it.
    synced: Mutex<Option<(&'static str, Vec<Value>)>>,
}

impl Meanwhile {
    fn new(fs: &MemFs) -> Arc<Self> {
        Arc::new(Self {
            fs: fs.clone(),
            refused: Mutex::new(None),
            synced: Mutex::new(None),
        })
    }
    fn sync_before_writes(&self, path: &'static str, mut contents: Vec<Value>) {
        contents.reverse();
        *self.synced.lock().unwrap() = Some((path, contents));
    }
    fn refuses(&self, path: &str) -> bool {
        *self.refused.lock().unwrap() == Some(path)
    }
}

impl VaultFs for Meanwhile {
    fn metadata(&self, path: &str) -> Option<Meta> {
        if self.refuses(path) {
            return None;
        }
        self.fs.metadata(path)
    }
    fn canonical_path(&self, path: &str) -> Option<String> {
        self.fs.canonical_path(path)
    }
    fn read_dir(&self, path: &str) -> Result<Vec<String>, String> {
        self.fs.read_dir(path)
    }
    fn read(&self, path: &str, limit: u64) -> Result<Option<Vec<u8>>, String> {
        if self.refuses(path) {
            return Err("Permission denied".to_owned());
        }
        self.fs.read(path, limit)
    }
    fn open_read(&self, path: &str) -> Result<Box<dyn Read + Send>, String> {
        self.fs.open_read(path)
    }
    fn create_new(&self, path: &str) -> Result<Box<dyn FsWriter>, CreateError> {
        self.fs.create_new(path)
    }
    fn create_truncate(&self, path: &str) -> Result<Box<dyn FsWriter>, String> {
        self.fs.create_truncate(path)
    }
    fn sync_file(&self, path: &str) -> Result<(), String> {
        self.fs.sync_file(path)
    }
    fn copy_permissions(&self, from: &str, to: &str) {
        self.fs.copy_permissions(from, to);
    }
    fn rename(&self, from: &str, to: &str) -> bool {
        self.fs.rename(from, to)
    }
    fn replace(&self, from: &str, to: &str) -> Replaced {
        self.fs.replace(from, to)
    }
    fn remove_file(&self, path: &str) -> bool {
        self.fs.remove_file(path)
    }
    fn remove_dir(&self, path: &str) -> bool {
        self.fs.remove_dir(path)
    }
    fn remove_dir_all(&self, path: &str) -> bool {
        self.fs.remove_dir_all(path)
    }
    fn create_dir(&self, path: &str) -> bool {
        self.fs.create_dir(path)
    }
    fn create_dir_all(&self, path: &str) -> bool {
        // The first step of every write of these files.
        *self.refused.lock().unwrap() = None;
        if let Some((synced, contents)) = self.synced.lock().unwrap().as_mut()
            && synced.rsplit_once('/').is_some_and(|(dir, _)| dir == path)
            && let Some(content) = contents.pop()
        {
            self.fs
                .write_file(synced, content.to_string().as_bytes(), None);
        }
        self.fs.create_dir_all(path)
    }
    fn storage_id(&self, path: &str) -> String {
        self.fs.storage_id(path)
    }
    fn syncs(&self) -> bool {
        self.fs.syncs()
    }
    fn monotonic_ns(&self) -> u64 {
        self.fs.monotonic_ns()
    }
    fn sleep_ms(&self, ms: u64) {
        self.fs.sleep_ms(ms);
    }
}

fn call<T: DeserializeOwned>(shell: &mut AppShell, method: &str, params: Value) -> T {
    let value = shell
        .handle_rpc(method, params)
        .unwrap_or_else(|e| panic!("{method} failed: {e:?}"));
    serde_json::from_value(value).unwrap_or_else(|e| panic!("{method}: unexpected result: {e}"))
}

fn fails(shell: &mut AppShell, method: &str, params: Value) -> RpcError {
    shell
        .handle_rpc(method, params)
        .expect_err("the call should have been refused")
}

fn json_of(fs: &MemFs, path: &str) -> Value {
    serde_json::from_slice(&fs.file(path).expect("the file is there")).expect("the file is JSON")
}

/// What a file can be damaged to: its first half, no JSON, and JSON of another shape.
fn damaged(whole: &[u8], list: &str) -> Vec<(&'static str, Vec<u8>)> {
    vec![
        ("cut off", whole[..whole.len() / 2].to_vec()),
        (
            "not JSON",
            b"\0\0\0\0 za\xc5\xbc\xc3\xb3\xc5\x82\xc4\x87".to_vec(),
        ),
        (
            "another shape",
            format!(r#"{{ "{list}": "wszystkie" }}"#).into_bytes(),
        ),
        ("no object", b"[1, 2]".to_vec()),
    ]
}

fn assert_told(problem: Option<&str>, file: &str, what: &str) {
    let problem = problem.unwrap_or_else(|| panic!("{what}: the view is told nothing"));
    assert!(problem.contains(file), "{what}: {problem}");
}

fn ticks(shell: &mut AppShell, name: &str) -> Vec<String> {
    let summary: HabitsSummaryResult = call(shell, "habits.summary", json!({}));
    assert_eq!(summary.file_problem, None);
    summary
        .habits
        .into_iter()
        .find(|h| h.name == name)
        .unwrap_or_else(|| panic!("no habit {name}"))
        .completed_dates
}

// ---- Habits -------------------------------------------------------------------------------------

#[test]
fn a_damaged_file_of_habits_is_told_and_never_written_over() {
    let fs = notebook();
    let mut shell = open(&fs);
    let summary: HabitsSummaryResult = call(&mut shell, "habits.summary", json!({}));
    let id = summary.habits[0].id.clone();
    let _: HabitsToggleResult = call(&mut shell, "habits.toggle", json!({ "habitId": &id }));
    let whole = fs.file(HABITS).expect("the tick is stored");

    for (what, bytes) in damaged(&whole, "habits") {
        fs.write_file(HABITS, &bytes, None);

        let summary: HabitsSummaryResult = call(&mut shell, "habits.summary", json!({}));
        assert_told(
            summary.file_problem.as_deref(),
            ".brulion/habits.json",
            what,
        );
        assert!(
            summary.habits.is_empty(),
            "{what}: a habit shown without its ticks looks like a lost history"
        );

        for (method, params) in [
            ("habits.toggle", json!({ "habitId": &id })),
            ("habits.log", json!({ "habitId": &id, "state": "done" })),
            (
                "habits.create",
                json!({ "name": "Spacer", "writeToMarkdown": true }),
            ),
            ("habits.update", json!({ "habitId": &id, "name": "Joga" })),
            ("habits.delete", json!({ "habitId": &id })),
        ] {
            let refused = fails(&mut shell, method, params);
            assert_eq!(refused.code, "store_unreadable", "{what}, {method}");
            assert!(
                refused.message.contains("habits.json"),
                "{}",
                refused.message
            );
        }
        assert_eq!(fs.file(HABITS), Some(bytes), "{what}: the bytes stay");
        assert!(
            !String::from_utf8(fs.file("/vault/Nawyki.md").unwrap())
                .unwrap()
                .contains("Spacer"),
            "{what}: a habit that was refused is not written into the note either"
        );
    }

    // The file as it was, and with it the tick.
    fs.write_file(HABITS, &whole, None);
    assert_eq!(ticks(&mut shell, "Medytacja"), ["2026-12-07"]);
}

#[test]
fn a_file_of_habits_that_cannot_be_read_now_is_not_written_over() {
    let fs = notebook();
    let stored = json!({ "habits": [
        { "id": "hab-1", "name": "Bieganie", "completedDates": ["2026-12-01"] },
    ] })
    .to_string();
    fs.write_file(HABITS, stored.as_bytes(), None);
    fs.set_permissions(HABITS, false, true, false);
    let mut shell = open(&fs);

    let summary: HabitsSummaryResult = call(&mut shell, "habits.summary", json!({}));
    assert_told(
        summary.file_problem.as_deref(),
        ".brulion/habits.json",
        "no permission",
    );
    let refused = fails(&mut shell, "habits.toggle", json!({ "habitId": "hab-1" }));
    assert_eq!(refused.code, "store_unreadable");

    fs.set_permissions(HABITS, true, true, false);
    assert_eq!(fs.file(HABITS).as_deref(), Some(stored.as_bytes()));
    assert_eq!(ticks(&mut shell, "Bieganie"), ["2026-12-01"]);
}

/// A file whose `lstat` fails too is not one that is not there.
#[test]
fn a_file_of_habits_the_file_system_says_nothing_about_is_not_written_over() {
    let fs = notebook();
    let stored = json!({ "habits": [
        { "id": "hab-1", "name": "Bieganie", "completedDates": ["2026-12-01"] },
    ] })
    .to_string();
    fs.write_file(HABITS, stored.as_bytes(), None);
    let meanwhile = Meanwhile::new(&fs);
    let mut shell = start(meanwhile.clone());
    let summary: HabitsSummaryResult = call(&mut shell, "habits.summary", json!({}));
    let of_the_note = summary.habits.iter().find(|h| h.name == "Medytacja");
    let id = of_the_note.expect("the note's habit").id.clone();

    *meanwhile.refused.lock().unwrap() = Some(HABITS);
    let summary: HabitsSummaryResult = call(&mut shell, "habits.summary", json!({}));
    assert_told(
        summary.file_problem.as_deref(),
        ".brulion/habits.json",
        "no answer",
    );
    let refused = fails(&mut shell, "habits.toggle", json!({ "habitId": id }));
    assert_eq!(refused.code, "store_unreadable");
    assert_eq!(fs.file(HABITS).as_deref(), Some(stored.as_bytes()));

    // Nor is a folder that is not there one that refuses.
    let fresh = MemFs::new();
    fresh.mkdir_p("/vault");
    let summary: HabitsSummaryResult = call(&mut open(&fresh), "habits.summary", json!({}));
    assert_eq!(summary.file_problem, None);
}

#[test]
fn ticks_a_sync_brings_between_the_read_and_the_write_stay() {
    let running = |ticks: &[&str]| {
        json!({ "habits": [
            { "id": "hab-1", "name": "Bieganie", "completedDates": ticks },
        ] })
    };
    // The file is there already, or the sync brings the first one.
    for (before, ticked) in [
        (Some(running(&["2026-12-01"])), "Bieganie"),
        (None, "Medytacja"),
    ] {
        let fs = notebook();
        if let Some(before) = &before {
            fs.write_file(HABITS, before.to_string().as_bytes(), None);
        }
        let meanwhile = Meanwhile::new(&fs);
        let mut shell = start(meanwhile.clone());
        let summary: HabitsSummaryResult = call(&mut shell, "habits.summary", json!({}));
        let habit = summary.habits.iter().find(|h| h.name == ticked);
        let params = json!({ "habitId": &habit.expect("the habit").id });

        let synced = running(&["2026-12-01", "2026-12-05", "2026-12-06"]);
        meanwhile.sync_before_writes(HABITS, vec![synced]);
        let _: HabitsToggleResult = call(&mut shell, "habits.toggle", params.clone());
        let kept = ticks(&mut shell, "Bieganie");
        assert_eq!(
            kept[..3],
            ["2026-12-01", "2026-12-05", "2026-12-06"],
            "{ticked}"
        );
        assert_eq!(ticks(&mut shell, ticked).last().unwrap(), "2026-12-07");

        // A file that keeps changing is left to the program that changes it.
        let last = running(&["2026-12-03"]);
        meanwhile.sync_before_writes(HABITS, vec![running(&["2026-12-02"]), last.clone()]);
        let refused = fails(&mut shell, "habits.toggle", params);
        assert_eq!(refused.code, "store_changed", "{ticked}");
        assert_eq!(json_of(&fs, HABITS), last, "{ticked}");
    }
}

#[test]
fn every_change_of_the_habits_is_made_to_what_a_sync_brought() {
    let running = json!({ "id": "hab-1", "name": "Bieganie", "completedDates": [] });
    let brought = json!({ "id": "hab-2", "name": "Z telefonu", "completedDates": ["2026-12-05"] });
    for (method, params) in [
        ("habits.toggle", json!({ "habitId": "hab-1" })),
        (
            "habits.log",
            json!({ "habitId": "hab-1", "state": "skipped" }),
        ),
        ("habits.create", json!({ "name": "Spacer" })),
        (
            "habits.update",
            json!({ "habitId": "hab-1", "name": "Joga" }),
        ),
        ("habits.delete", json!({ "habitId": "hab-1" })),
    ] {
        let fs = notebook();
        let before = json!({ "habits": [&running] }).to_string();
        fs.write_file(HABITS, before.as_bytes(), None);
        let meanwhile = Meanwhile::new(&fs);
        let mut shell = start(meanwhile.clone());
        let synced = json!({ "habits": [&running, &brought] });
        meanwhile.sync_before_writes(HABITS, vec![synced.clone()]);
        shell
            .handle_rpc(method, params)
            .unwrap_or_else(|e| panic!("{method}: {e:?}"));
        assert_ne!(json_of(&fs, HABITS), synced, "{method} is made");
        assert_eq!(ticks(&mut shell, "Z telefonu"), ["2026-12-05"], "{method}");
    }
}

/// Two entries with one id are what a file can hold (an earlier Brulion gave the same id twice).
#[test]
fn what_is_kept_of_a_habit_stays_with_it_and_not_with_its_id() {
    let fs = notebook();
    let stored = json!({ "habits": [
        { "id": "hab-1", "name": "Woda", "colour": "żółty",
          "completedDates": ["2026-12-01", 20_261_202] },
        { "id": "hab-1", "name": "Woda", "colour": "blue", "completedDates": ["2026-12-03"] },
        { "id": "hab-2", "name": "Bieganie" },
    ] });
    fs.write_file(HABITS, stored.to_string().as_bytes(), None);
    let mut shell = open(&fs);
    let _: HabitsToggleResult = call(&mut shell, "habits.toggle", json!({ "habitId": "hab-2" }));

    let file = json_of(&fs, HABITS);
    for at in [0, 1] {
        for key in ["id", "colour", "completedDates"] {
            assert_eq!(
                file["habits"][at][key], stored["habits"][at][key],
                "{at}, {key}"
            );
        }
    }
}

#[test]
fn a_new_habit_has_an_id_of_its_own() {
    let create = |shell: &mut AppShell| -> String {
        let new: HabitsToggleResult = call(shell, "habits.create", json!({ "name": "Woda" }));
        new.habit.id
    };
    let fs = notebook();
    let mut shell = open(&fs);
    let first = create(&mut shell);
    let second = create(&mut shell);
    let third = create(&mut shell);
    let _: HabitsToggleResult = call(&mut shell, "habits.toggle", json!({ "habitId": &third }));
    let delete = |shell: &mut AppShell, id: &str| {
        shell
            .handle_rpc("habits.delete", json!({ "habitId": id }))
            .expect("deleted");
    };
    delete(&mut shell, &second);
    let newest = create(&mut shell);
    assert!(
        ![&first, &second, &third].contains(&&newest),
        "{newest} is the id of another habit"
    );

    // Deleted, it takes no other one with it.
    delete(&mut shell, &newest);
    let summary: HabitsSummaryResult = call(&mut shell, "habits.summary", json!({}));
    let left: Vec<_> = summary.habits.iter().filter(|h| h.name == "Woda").collect();
    assert_eq!(left.len(), 2);
    assert_eq!(left[0].id, first);
    assert_eq!(left[1].id, third);
    assert_eq!(left[1].completed_dates, ["2026-12-07"]);

    // The id of an entry that could not be read is not free either.
    let fs = notebook();
    let unread = json!({ "habits": [{ "id": &first, "name": { "pl": "Woda" } }] });
    fs.write_file(HABITS, unread.to_string().as_bytes(), None);
    assert_ne!(create(&mut open(&fs)), first);
}

#[test]
fn a_value_of_a_habit_that_is_not_understood_costs_that_value_alone() {
    let fs = notebook();
    // As a later Brulion on another device might write it, and a hand might edit it.
    let stored = json!({
        "schemaVersion": 7,
        "habits": [
            {
                "id": "hab-1", "name": "Pełnia księżyca", "scheduleKind": "fullMoon",
                "colour": "żółty", "targetPerWeek": "siedem",
                "completedDates": ["2026-12-01", 20_261_202, "2026-12-03"],
                "valuesByDate": { "2026-12-01": 2.5, "2026-12-02": "dużo" },
            },
            { "id": "hab-2", "name": "Bieganie", "completedDates": ["2026-12-05"] },
            { "name": "Bez identyfikatora", "completedDates": ["2026-12-04"] },
            "ślad",
        ],
        "deletedIds": ["hab-9", 9],
    });
    fs.write_file(HABITS, stored.to_string().as_bytes(), None);
    let mut shell = open(&fs);

    assert_eq!(
        ticks(&mut shell, "Pełnia księżyca"),
        ["2026-12-01", "2026-12-03"]
    );
    assert_eq!(ticks(&mut shell, "Bieganie"), ["2026-12-05"]);

    // A tick of one habit leaves whatever was not understood as it was.
    let _: HabitsToggleResult = call(&mut shell, "habits.toggle", json!({ "habitId": "hab-2" }));
    let file = json_of(&fs, HABITS);
    let habit = |file: &Value, id: &str| {
        let habits = file["habits"].as_array().expect("habits").clone();
        habits
            .into_iter()
            .find(|h| h["id"] == id)
            .expect("the habit")
    };
    assert_eq!(
        habit(&file, "hab-2")["completedDates"],
        json!(["2026-12-05", "2026-12-07"])
    );
    let moon = habit(&file, "hab-1");
    for key in [
        "scheduleKind",
        "colour",
        "targetPerWeek",
        "completedDates",
        "valuesByDate",
    ] {
        assert_eq!(moon[key], stored["habits"][0][key], "{key}");
    }
    assert_eq!(file["schemaVersion"], 7);
    // (The list also has where the schedule of the note's habit comes from.)
    let deleted = file["deletedIds"].as_array().unwrap();
    for id in stored["deletedIds"].as_array().unwrap() {
        assert!(deleted.contains(id), "{id} is gone from {file}");
    }
    let habits = file["habits"].as_array().unwrap();
    for unread in &stored["habits"].as_array().unwrap()[2..] {
        assert!(habits.contains(unread), "{unread} is gone from {file}");
    }

    // What is changed here is written as it is here.
    let _: HabitsToggleResult = call(&mut shell, "habits.toggle", json!({ "habitId": "hab-1" }));
    let moon = habit(&json_of(&fs, HABITS), "hab-1");
    assert_eq!(
        moon["completedDates"],
        json!(["2026-12-01", "2026-12-03", "2026-12-07"])
    );
    assert_eq!(moon["scheduleKind"], "fullMoon");
}

/// What stands in for a schedule that is not understood is no choice made in the habit form, and
/// a choice stays one although it is not understood.
#[test]
fn a_schedule_that_is_not_understood_was_not_chosen_here() {
    let fs = notebook();
    let note = "- Medytacja\n  habit:: 3 razy w tygodniu\n";
    fs.write_file("/vault/Nawyki.md", note.as_bytes(), None);
    let mut shell = open(&fs);
    let habit = |shell: &mut AppShell| {
        let summary: HabitsSummaryResult = call(shell, "habits.summary", json!({}));
        summary.habits[0].clone()
    };
    let tick = json!({ "habitId": habit(&mut shell).id });
    let _: HabitsToggleResult = call(&mut shell, "habits.toggle", tick.clone());
    let whole = json_of(&fs, HABITS);
    let with = |values: &Value| {
        let mut file = whole.clone();
        for (key, value) in values.as_object().unwrap() {
            file["habits"][0][key] = value.clone();
        }
        file.to_string()
    };

    for values in [
        json!({ "scheduleKind": "fullMoon", "targetPerWeek": 7 }),
        json!({ "targetPerWeek": "trzy" }),
        json!({ "scheduleKind": "weekdays", "weekdays": "pełnia" }),
    ] {
        fs.write_file(HABITS, with(&values).as_bytes(), None);
        let habit = habit(&mut shell);
        assert_eq!(
            (habit.schedule_kind, habit.target_per_week),
            (HabitScheduleKind::TimesPerWeek, 3),
            "{values}: the note's schedule"
        );
    }

    // Chosen in the form of a later version, instead of what the note says: both stay.
    let chosen = json!({
        "scheduleKind": "fullMoon", "targetPerWeek": 7, "scheduleEdited": true,
    });
    fs.write_file(HABITS, with(&chosen).as_bytes(), None);
    let note = note.replace("3 razy w tygodniu", "codziennie");
    fs.write_file("/vault/Nawyki.md", note.as_bytes(), None);
    shell.open_vault("/vault").expect("read again");
    let _: HabitsToggleResult = call(&mut shell, "habits.toggle", tick);
    let habit = &json_of(&fs, HABITS)["habits"][0];
    for (key, value) in chosen.as_object().unwrap() {
        assert_eq!(&habit[key], value, "{key}");
    }
}

#[test]
fn no_file_of_habits_and_an_empty_one_are_an_empty_store() {
    for bytes in [None, Some(&b""[..]), Some(&b"\n"[..]), Some(&b"{}"[..])] {
        let fs = notebook();
        if let Some(bytes) = bytes {
            fs.write_file(HABITS, bytes, None);
        }
        let mut shell = open(&fs);
        let summary: HabitsSummaryResult = call(&mut shell, "habits.summary", json!({}));
        assert_eq!(summary.file_problem, None, "{bytes:?}");
        assert_eq!(summary.habits.len(), 1, "{bytes:?}: the note's habit");
        let id = &summary.habits[0].id;
        let _: HabitsToggleResult = call(&mut shell, "habits.toggle", json!({ "habitId": id }));
        assert_eq!(ticks(&mut shell, "Medytacja"), ["2026-12-07"], "{bytes:?}");
    }
}

// ---- The habits and the journal together ---------------------------------------------------------
//
// A day set in the Habits view is a check in the day's note and a marked copy in the file
// (docs/SYNTAX.md "Habits"): when the file cannot take the day, no note gets it either.

const TODAY: &str = "/vault/journals/2026-12-07.md";
const PASSWORD: &str = "zażółć-gęślą-12";

/// [`notebook`] with the notes of three days, and the app on it.
fn with_journal(fs: &MemFs) -> AppShell {
    fs.mkdir_p("/vault/journals");
    for (day, text) in [
        ("05", "- [x] Medytacja #nawyk\n"),
        ("06", "- zwykły dzień\n"),
        ("07", "- wpis\n- [ ] Medytacja #nawyk\n"),
    ] {
        let path = format!("/vault/journals/2026-12-{day}.md");
        assert!(fs.write_file(&path, text.as_bytes(), None), "{path}");
    }
    open(fs)
}

/// The notes of the days, with what they hold.
fn journal(fs: &MemFs) -> Vec<(String, String)> {
    let mut names = fs.read_dir("/vault/journals").unwrap();
    names.sort();
    let text = |name: &str| {
        let bytes = fs.file(&format!("/vault/journals/{name}")).unwrap();
        String::from_utf8(bytes).unwrap()
    };
    names
        .into_iter()
        .map(|name| (name.clone(), text(&name)))
        .collect()
}

fn id_of(shell: &mut AppShell, name: &str) -> String {
    let summary: HabitsSummaryResult = call(shell, "habits.summary", json!({}));
    let habit = summary.habits.into_iter().find(|h| h.name == name);
    habit.unwrap_or_else(|| panic!("no habit {name}")).id
}

fn stored_habit(fs: &MemFs, name: &str) -> Value {
    let file = json_of(fs, HABITS);
    let habit = file["habits"]
        .as_array()
        .unwrap()
        .iter()
        .find(|h| h["name"] == name);
    habit
        .unwrap_or_else(|| panic!("no {name} in {file}"))
        .clone()
}

fn encrypt(shell: &mut AppShell, day: &str) -> Result<Value, RpcError> {
    let params = json!({ "pageId": format!("journals/{day}.md"), "password": PASSWORD });
    shell.handle_rpc("encryption.encryptNote", params)
}

#[test]
fn a_tick_that_a_damaged_file_cannot_take_goes_into_no_note() {
    let fs = notebook();
    let mut shell = with_journal(&fs);
    let id = id_of(&mut shell, "Medytacja");
    let whole = json!({ "habits": [
        { "id": &id, "name": "Medytacja", "completedDates": ["2026-12-01"] },
    ] })
    .to_string();
    let notes = journal(&fs);
    shell.drain_events();

    let refused_everywhere = |shell: &mut AppShell, what: &str| {
        for (method, params) in [
            // Today's note has an open check, the 6th has a note without one, the 4th has none.
            ("habits.toggle", json!({ "habitId": &id })),
            (
                "habits.toggle",
                json!({ "habitId": &id, "date": "2026-12-06" }),
            ),
            (
                "habits.log",
                json!({ "habitId": &id, "date": "2026-12-04", "state": "done" }),
            ),
            ("habits.log", json!({ "habitId": &id, "state": "skipped" })),
            ("habits.log", json!({ "habitId": &id, "value": 2 })),
            // And the one of the 5th is done.
            (
                "habits.log",
                json!({ "habitId": &id, "date": "2026-12-05", "state": "clear" }),
            ),
        ] {
            let refused = fails(shell, method, params.clone());
            assert_eq!(
                refused.code, "store_unreadable",
                "{what}, {method} {params}"
            );
            assert_eq!(journal(&fs), notes, "{what}, {method} {params}");
        }
        assert_eq!(shell.drain_events(), [], "{what}");
    };
    for (what, bytes) in damaged(whole.as_bytes(), "habits") {
        fs.write_file(HABITS, &bytes, None);
        refused_everywhere(&mut shell, what);
        assert_eq!(fs.file(HABITS), Some(bytes), "{what}: the bytes stay");
    }
    fs.write_file(HABITS, whole.as_bytes(), None);
    fs.set_permissions(HABITS, false, true, false);
    refused_everywhere(&mut shell, "no permission");
    fs.set_permissions(HABITS, true, true, false);
    assert_eq!(fs.file(HABITS).as_deref(), Some(whole.as_bytes()));

    // The file can be read: the same tick is in both.
    let _: HabitsToggleResult = call(&mut shell, "habits.toggle", json!({ "habitId": &id }));
    let note = String::from_utf8(fs.file(TODAY).unwrap()).unwrap();
    assert_eq!(note, "- wpis\n- [x] Medytacja #nawyk ✅ 2026-12-07\n");
    let habit = stored_habit(&fs, "Medytacja");
    assert_eq!(
        habit["completedDates"],
        json!(["2026-12-01", "2026-12-05", "2026-12-07"])
    );
    assert_eq!(habit["journalDates"], json!({ "2026-12": "05 07" }));
}

/// Encrypted, the note shows its checks to nobody: the file must have its days before that.
#[test]
fn a_day_with_ticks_is_not_encrypted_while_the_file_is_damaged() {
    let fs = notebook();
    let mut shell = with_journal(&fs);
    let notes = journal(&fs);
    for (what, bytes) in damaged(br#"{ "habits": [], "deletedIds": [] }"#, "habits") {
        fs.write_file(HABITS, &bytes, None);
        let refused = encrypt(&mut shell, "2026-12-05").unwrap_err();
        assert_eq!(refused.code, "store_unreadable", "{what}");
        assert!(
            refused.message.contains("habits.json"),
            "{}",
            refused.message
        );
        assert_eq!(journal(&fs), notes, "{what}: the note stays as it is");
        assert_eq!(fs.file(HABITS), Some(bytes), "{what}: the bytes stay");
    }

    // A note with no tick to lose is encrypted all the same, and the file is left alone.
    let damaged = fs.file(HABITS);
    encrypt(&mut shell, "2026-12-07").unwrap();
    assert_eq!(fs.file(TODAY), None);
    assert!(fs.file("/vault/journals/2026-12-07.mdenc").is_some());
    assert_eq!(fs.file(HABITS), damaged);

    // With the file out of the way the day goes into a new one, and then the note is encrypted.
    fs.remove_file(HABITS);
    encrypt(&mut shell, "2026-12-05").unwrap();
    assert_eq!(fs.file("/vault/journals/2026-12-05.md"), None);
    assert_eq!(ticks(&mut shell, "Medytacja"), ["2026-12-05"]);
    let habit = stored_habit(&fs, "Medytacja");
    assert_eq!(habit["journalDates"], json!({ "2026-12": "05" }));
}

#[test]
fn a_sync_beside_a_tick_or_an_encryption_costs_neither() {
    let running = |ticks: &[&str]| {
        json!({ "habits": [
            { "id": "hab-1", "name": "Bieganie", "completedDates": ticks },
        ] })
    };
    // Once the file is read again, and what the sync brought is in it with the day.
    let fs = notebook();
    drop(with_journal(&fs));
    let meanwhile = Meanwhile::new(&fs);
    let mut shell = start(meanwhile.clone());
    let id = id_of(&mut shell, "Medytacja");
    meanwhile.sync_before_writes(HABITS, vec![running(&["2026-12-02"])]);
    let _: HabitsToggleResult = call(&mut shell, "habits.toggle", json!({ "habitId": &id }));
    let note = String::from_utf8(fs.file(TODAY).unwrap()).unwrap();
    assert_eq!(note, "- wpis\n- [x] Medytacja #nawyk ✅ 2026-12-07\n");
    assert_eq!(ticks(&mut shell, "Bieganie"), ["2026-12-02"]);

    fs.write_file(
        "/vault/journals/2026-12-08.md",
        "- [x] Bieganie #nawyk\n".as_bytes(),
        None,
    );
    let mut shell = start(meanwhile.clone());
    meanwhile.sync_before_writes(HABITS, vec![running(&["2026-12-02", "2026-12-03"])]);
    encrypt(&mut shell, "2026-12-08").unwrap();
    assert_eq!(
        ticks(&mut shell, "Bieganie"),
        ["2026-12-02", "2026-12-03", "2026-12-08"]
    );

    // A file that keeps changing takes no day: the notes stay as they are.
    let notes = journal(&fs);
    let last = running(&["2026-12-04"]);
    let changing = || vec![running(&["2026-12-01"]), last.clone()];
    for (method, params) in [
        ("habits.toggle", json!({ "habitId": &id })),
        (
            "encryption.encryptNote",
            json!({ "pageId": "journals/2026-12-05.md", "password": PASSWORD }),
        ),
    ] {
        meanwhile.sync_before_writes(HABITS, changing());
        let refused = fails(&mut shell, method, params);
        assert_eq!(refused.code, "store_changed", "{method}");
        assert_eq!(journal(&fs), notes, "{method}");
        assert_eq!(json_of(&fs, HABITS), last, "{method}");
    }
}

/// The file is written before the note: when the note cannot be, the file is as it was.
#[test]
fn a_tick_the_note_cannot_take_leaves_the_file_as_it_was() {
    // By hand, on one line, with what a newer Brulion wrote.
    let by_hand = "{\"habits\":[{\"name\":\"Medytacja\",\"colour\":\"żółty\",\"id\":\"hab-1\",\
                   \"completedDates\":[\"2026-12-06\",20261201]}],\"schemaVersion\":7}\n";
    let refuse_the_note = |fs: &MemFs, meanwhile: Option<Arc<dyn Fn() + Send + Sync>>| {
        fs.refuse_replaces(Some("2026-12-07.md"), 100, false, "dysk pełny", meanwhile);
    };
    let tick = |shell: &mut AppShell, fs: &MemFs| {
        let id = id_of(shell, "Medytacja");
        let refused = fails(shell, "habits.toggle", json!({ "habitId": id }));
        assert_eq!(refused.code, "io_error");
        fs.refuse_replaces(None, 0, false, "", None);
        id
    };

    let fs = notebook();
    let mut shell = with_journal(&fs);
    let notes = journal(&fs);
    fs.write_file(HABITS, by_hand.as_bytes(), None);
    refuse_the_note(&fs, None);
    let id = tick(&mut shell, &fs);
    assert_eq!(fs.file(HABITS).as_deref(), Some(by_hand.as_bytes()));
    assert_eq!(journal(&fs), notes);
    // Nothing is in the way of the next one.
    let _: HabitsToggleResult = call(&mut shell, "habits.toggle", json!({ "habitId": id }));
    assert_eq!(
        ticks(&mut shell, "Medytacja"),
        ["2026-12-05", "2026-12-06", "2026-12-07"]
    );

    // There was no file: there is none.
    let fs = notebook();
    let mut shell = with_journal(&fs);
    refuse_the_note(&fs, None);
    tick(&mut shell, &fs);
    assert_eq!(fs.file(HABITS), None);

    // The file is a link into another folder.
    let fs = notebook();
    let mut shell = with_journal(&fs);
    fs.mkdir_p("/dom");
    fs.write_file("/dom/habits.json", by_hand.as_bytes(), None);
    assert!(fs.symlink("/dom/habits.json", HABITS));
    refuse_the_note(&fs, None);
    tick(&mut shell, &fs);
    let there = fs.read(HABITS, 1 << 20).unwrap();
    assert_eq!(there.as_deref(), Some(by_hand.as_bytes()));

    // A sync brings a file of its own right then: it stays.
    let fs = notebook();
    let mut shell = with_journal(&fs);
    fs.write_file(HABITS, by_hand.as_bytes(), None);
    let brought = json!({ "habits": [
        { "id": "hab-2", "name": "Z telefonu", "completedDates": ["2026-12-03"] },
    ] })
    .to_string();
    let sync = {
        let (fs, brought) = (fs.clone(), brought.clone());
        move || {
            fs.write_file(HABITS, brought.as_bytes(), None);
        }
    };
    refuse_the_note(&fs, Some(Arc::new(sync)));
    tick(&mut shell, &fs);
    assert_eq!(fs.file(HABITS).as_deref(), Some(brought.as_bytes()));
}

/// The checks in the notes change a habit's days in the file with every tick, also of another
/// habit: nobody changed there what a newer Brulion wrote beside them.
#[test]
fn what_is_not_understood_among_the_days_stays_when_the_notes_bring_others() {
    let fs = notebook();
    let stored = json!({ "habits": [
        {
            "id": "hab-1", "name": "Pełnia", "colour": "żółty",
            "completedDates": ["2026-12-01", 20_261_202],
            "skippedDates": [{ "day": "2026-12-03" }],
            "journalDates": { "2026-11": "30", "2026-W49": [1, 2] },
        },
        { "id": "hab-2", "name": "Bieganie" },
        { "id": "hab-3", "name": "Nów", "journalDates": "05-06" },
    ] });
    fs.write_file(HABITS, stored.to_string().as_bytes(), None);
    fs.mkdir_p("/vault/journals");
    for (day, text) in [
        ("05", "- [x] Pełnia #nawyk\n"),
        ("06", "- [-] Pełnia #nawyk\n"),
    ] {
        let path = format!("/vault/journals/2026-12-{day}.md");
        fs.write_file(&path, text.as_bytes(), None);
    }
    let mut shell = open(&fs);
    let tick = json!({ "habitId": "hab-2" });
    let _: HabitsToggleResult = call(&mut shell, "habits.toggle", tick.clone());

    let habit = stored_habit(&fs, "Pełnia");
    assert_eq!(habit["colour"], "żółty");
    assert_eq!(
        habit["completedDates"],
        json!(["2026-12-01", "2026-12-05", 20_261_202])
    );
    assert_eq!(
        habit["skippedDates"],
        json!(["2026-12-06", { "day": "2026-12-03" }])
    );
    let marks = json!({ "2026-11": "30", "2026-12": "05 06", "2026-W49": [1, 2] });
    assert_eq!(habit["journalDates"], marks);
    assert_eq!(stored_habit(&fs, "Nów")["journalDates"], "05-06");

    // A check opened again takes its day alone with it.
    fs.write_file(
        "/vault/journals/2026-12-05.md",
        "- [ ] Pełnia #nawyk\n".as_bytes(),
        None,
    );
    let mut shell = open(&fs);
    let _: HabitsToggleResult = call(&mut shell, "habits.toggle", tick);
    let habit = stored_habit(&fs, "Pełnia");
    assert_eq!(habit["completedDates"], json!(["2026-12-01", 20_261_202]));
    let marks = json!({ "2026-11": "30", "2026-12": "06", "2026-W49": [1, 2] });
    assert_eq!(habit["journalDates"], marks);

    // Marks of checks under the old name say nothing of a habit that is renamed.
    let new = json!({ "habitId": "hab-3", "name": "Nowy księżyc" });
    let _: HabitsToggleResult = call(&mut shell, "habits.update", new);
    let renamed = stored_habit(&fs, "Nowy księżyc");
    assert_eq!(renamed.get("journalDates"), None);
}

/// The three together: a value that is not understood, ticks in the journal, and a day's note that
/// goes in the app. The days stay the habits', and what a newer Brulion wrote stays in the file.
#[test]
fn a_day_note_that_goes_in_the_app_takes_neither_its_days_nor_what_is_not_understood() {
    let day = "journals/2026-12-05.md";
    let encrypted = "journals/2026-12-05.mdenc";
    let renamed = json!({ "pageId": day, "title": "Zlot żółwi" });
    let together = json!({ "action": "delete", "pageIds": [day, "Plugins/Żółw.md"] });
    for (is_encrypted, method, params) in [
        (false, "page.delete", json!({ "pageId": day })),
        (false, "pages.bulkAction", together),
        (false, "page.rename", renamed),
        (true, "page.delete", json!({ "pageId": encrypted })),
    ] {
        let what = format!("{method} {params}");
        let fs = notebook();
        let not_whole = json!({ "name": "Bez id", "completedDates": ["2026-12-05"] });
        let stored = json!({ "schemaVersion": 7, "habits": [
            {
                "id": "hab-1", "name": "Pełnia", "colour": "żółty",
                "completedDates": ["2026-12-01", 20_261_202],
                "skippedDates": [{ "day": "2026-12-03" }],
                "journalDates": { "2026-11": "30", "2026-W49": [1, 2] },
                "valuesByDate": { "2026-12-01": 3.0, "2026-12-02": "dużo" },
            },
            { "id": "hab-2", "name": "Bieganie" },
            not_whole,
        ] });
        fs.write_file(HABITS, stored.to_string().as_bytes(), None);
        fs.mkdir_p("/vault/journals");
        for (name, text) in [
            ("05", "- [x] Pełnia #nawyk\n- [-] Bieganie #nawyk\n"),
            ("06", "- [x] Pełnia #nawyk\n"),
        ] {
            let path = format!("/vault/journals/2026-12-{name}.md");
            fs.write_file(&path, text.as_bytes(), None);
        }
        let mut shell = open(&fs);
        if is_encrypted {
            encrypt(&mut shell, "2026-12-05").unwrap();
        }
        let _: Value = call(&mut shell, method, params);
        for path in [day, encrypted] {
            assert_eq!(fs.file(&format!("/vault/{path}")), None, "{what}");
        }

        // The day belongs to the file now, and only its own mark is gone.
        let the_file_has_all = |when: &str| {
            let habit = stored_habit(&fs, "Pełnia");
            assert_eq!(
                habit["completedDates"],
                json!(["2026-12-01", "2026-12-05", "2026-12-06", 20_261_202]),
                "{what}, {when}"
            );
            let marks = json!({ "2026-11": "30", "2026-12": "06", "2026-W49": [1, 2] });
            assert_eq!(habit["journalDates"], marks, "{what}, {when}");
            for key in ["colour", "skippedDates", "valuesByDate"] {
                assert_eq!(habit[key], stored["habits"][0][key], "{what}, {when}");
            }
            assert_eq!(stored_habit(&fs, "Bez id"), not_whole, "{what}, {when}");
            assert_eq!(json_of(&fs, HABITS)["schemaVersion"], 7, "{what}, {when}");
        };
        the_file_has_all("gone");

        // The day gets a new note, by hand and with a tick of another habit, and says nothing.
        let new_note = "- wpis\n- [ ] Pełnia #nawyk\n".as_bytes();
        fs.write_file(&format!("/vault/{day}"), new_note, None);
        let mut shell = open(&fs);
        let tick = json!({ "habitId": "hab-2", "date": "2026-12-05", "state": "done" });
        let _: HabitsToggleResult = call(&mut shell, "habits.log", tick);
        the_file_has_all("a new note");
        assert_eq!(
            ticks(&mut shell, "Pełnia"),
            ["2026-12-01", "2026-12-05", "2026-12-06"],
            "{what}"
        );
    }
}

/// A new habit gets the checks that have its very tags. The days of the habit they were of are the
/// file's own then: a mark of copies left there would let a newer Brulion take them with the notes.
#[test]
fn a_habit_that_gives_its_checks_to_a_new_one_keeps_its_days_without_marks() {
    let fs = notebook();
    let stored = json!({ "habits": [
        {
            "id": "hab-1", "name": "Leki",
            "completedDates": ["2026-11-30", 20_261_202],
            "journalDates": { "2026-11": "30", "2026-W49": [3] },
        },
        { "id": "hab-2", "name": "Bieganie" },
    ] });
    fs.write_file(HABITS, stored.to_string().as_bytes(), None);
    fs.mkdir_p("/vault/journals");
    for (day, text) in [
        ("04", "- [x] Leki #nawyk\n"),
        ("05", "- [x] Leki #zdrowie #nawyk\n"),
    ] {
        let path = format!("/vault/journals/2026-12-{day}.md");
        fs.write_file(&path, text.as_bytes(), None);
    }
    let mut shell = open(&fs);
    let tick = json!({ "habitId": "hab-2" });
    let _: HabitsToggleResult = call(&mut shell, "habits.toggle", tick);
    let marks = json!({ "2026-11": "30", "2026-12": "04 05", "2026-W49": [3] });
    assert_eq!(stored_habit(&fs, "Leki")["journalDates"], marks);

    let new = json!({ "name": "Leki #zdrowie", "scheduleKind": "daily" });
    let _: HabitsToggleResult = call(&mut shell, "habits.create", new);
    let habit = stored_habit(&fs, "Leki");
    // The 4th is a check of its own still.
    assert_eq!(habit["journalDates"], json!({ "2026-12": "04" }));
    assert_eq!(
        habit["completedDates"],
        json!(["2026-11-30", "2026-12-04", "2026-12-05", 20_261_202])
    );
    assert_eq!(ticks(&mut shell, "Leki #zdrowie"), ["2026-12-05"]);
}

/// A locked app says nothing of the file, and neither a note nor the file is written.
#[test]
fn a_locked_app_refuses_the_habits_whatever_the_file_holds() {
    let fs = notebook();
    let mut shell = with_journal(&fs);
    let id = id_of(&mut shell, "Medytacja");
    let _: LockStatus = call(
        &mut shell,
        "lock.configure",
        json!({ "newPassphrase": "4829" }),
    );
    shell.handle_rpc("lock.lock", json!({})).unwrap();
    let notes = journal(&fs);
    for bytes in [&br#"{ "habits": ["#[..], &br#"{ "habits": [] }"#[..]] {
        fs.write_file(HABITS, bytes, None);
        for (method, params) in [
            ("habits.summary", json!({})),
            ("habits.toggle", json!({ "habitId": &id })),
            ("habits.log", json!({ "habitId": &id, "state": "done" })),
            ("habits.create", json!({ "name": "Spacer" })),
            ("habits.update", json!({ "habitId": &id, "name": "Joga" })),
            ("habits.delete", json!({ "habitId": &id })),
            (
                "encryption.encryptNote",
                json!({ "pageId": "journals/2026-12-05.md", "password": PASSWORD }),
            ),
        ] {
            assert_eq!(fails(&mut shell, method, params).code, "locked", "{method}");
        }
        assert_eq!(fs.file(HABITS).as_deref(), Some(bytes));
        assert_eq!(journal(&fs), notes);
    }
}

// ---- Macros -------------------------------------------------------------------------------------

fn save_macro(shell: &mut AppShell, name: &str) -> MacrosSaveResult {
    call(
        shell,
        "macros.save",
        json!({ "name": name, "body": "Zażółć {{date}}", "description": "" }),
    )
}

fn custom_macros(list: &MacrosListResult) -> Vec<&str> {
    let custom = list.macros.iter().filter(|m| !m.built_in);
    custom.map(|m| m.name.as_str()).collect()
}

#[test]
fn a_damaged_file_of_macros_is_told_and_never_written_over() {
    let fs = notebook();
    let mut shell = open(&fs);
    let saved = save_macro(&mut shell, "Podpis");
    let whole = fs.file(MACROS).expect("the macro is stored");

    for (what, bytes) in damaged(&whole, "macros") {
        fs.write_file(MACROS, &bytes, None);

        let list: MacrosListResult = call(&mut shell, "macros.list", json!({}));
        assert_told(list.file_problem.as_deref(), ".brulion/macros.json", what);
        assert!(custom_macros(&list).is_empty(), "{what}");
        assert!(
            !list.macros.is_empty(),
            "{what}: the built-in macros work on"
        );

        let expanded: MacrosExpandResult = call(
            &mut shell,
            "macros.expand",
            json!({ "source": "{{podpis}}" }),
        );
        assert!(!expanded.ok, "{what}");
        assert_told(expanded.message.as_deref(), ".brulion/macros.json", what);

        let new = json!({ "name": "Nowe", "body": "x", "description": "" });
        assert_eq!(
            fails(&mut shell, "macros.save", new).code,
            "store_unreadable",
            "{what}"
        );
        let delete = json!({ "id": &saved.entry.id });
        assert_eq!(
            fails(&mut shell, "macros.delete", delete).code,
            "store_unreadable",
            "{what}"
        );
        assert_eq!(fs.file(MACROS), Some(bytes), "{what}: the bytes stay");
    }

    fs.write_file(MACROS, &whole, None);
    let list: MacrosListResult = call(&mut shell, "macros.list", json!({}));
    assert_eq!(list.file_problem, None);
    assert_eq!(custom_macros(&list), ["Podpis"]);
}

/// What is written can be read again: the file never grows past what is read of it.
#[test]
fn a_macro_the_file_has_no_room_for_is_refused_and_the_others_stay() {
    let fs = notebook();
    let mut shell = open(&fs);
    let saved = save_macro(&mut shell, "Podpis");
    let whole = fs.file(MACROS).expect("the macro is stored");

    let huge = json!({ "name": "Ogromne", "body": "ż".repeat(1024 * 1024), "description": "" });
    let refused = fails(&mut shell, "macros.save", huge);
    assert_eq!(refused.code, "store_too_large");
    assert!(
        refused.message.contains(".brulion/macros.json"),
        "{}",
        refused.message
    );
    assert_eq!(fs.file(MACROS).as_deref(), Some(whole.as_slice()));
    let list: MacrosListResult = call(&mut shell, "macros.list", json!({}));
    assert_eq!(list.file_problem, None);
    assert_eq!(custom_macros(&list), ["Podpis"]);
    let delete = json!({ "id": &saved.entry.id });
    let deleted: MacrosDeleteResult = call(&mut shell, "macros.delete", delete);
    assert!(deleted.deleted);

    // One that is too large already (an earlier Brulion wrote it): what to do about it is said.
    fs.write_file(MACROS, &vec![b' '; 2 * 1024 * 1024 + 1], None);
    let list: MacrosListResult = call(&mut shell, "macros.list", json!({}));
    let problem = list.file_problem.expect("told");
    assert!(problem.contains("zmień jego nazwę"), "{problem}");
}

#[test]
fn a_macro_a_sync_brings_between_the_read_and_the_write_stays() {
    let fs = notebook();
    let meanwhile = Meanwhile::new(&fs);
    let mut shell = start(meanwhile.clone());
    let synced = json!({ "macros": [
        { "id": "m-1", "name": "Z telefonu", "trigger": "z-telefonu", "body": "śliwki" },
    ] });

    meanwhile.sync_before_writes(MACROS, vec![synced.clone()]);
    let saved = save_macro(&mut shell, "Podpis");
    let list: MacrosListResult = call(&mut shell, "macros.list", json!({}));
    assert_eq!(custom_macros(&list), ["Podpis", "Z telefonu"]);

    let mut two = json_of(&fs, MACROS);
    let another = json!({ "id": "m-2", "name": "Drugie", "trigger": "drugie", "body": "x" });
    two["macros"].as_array_mut().unwrap().push(another);
    meanwhile.sync_before_writes(MACROS, vec![two]);
    let delete = json!({ "id": &saved.entry.id });
    let _: MacrosDeleteResult = call(&mut shell, "macros.delete", delete);
    let list: MacrosListResult = call(&mut shell, "macros.list", json!({}));
    assert_eq!(custom_macros(&list), ["Z telefonu", "Drugie"]);
}

/// Some keep files of `.brulion` as links into a folder of their own.
#[test]
fn a_file_that_is_a_link_is_read_and_can_be_changed() {
    let fs = notebook();
    let stored = json!({ "macros": [
        { "id": "m-1", "name": "Podpis", "trigger": "podpis", "body": "Zofia" },
    ] });
    fs.mkdir_p("/dom");
    fs.write_file("/dom/macros.json", stored.to_string().as_bytes(), None);
    assert!(fs.symlink("/dom/macros.json", MACROS));
    let mut shell = open(&fs);
    save_macro(&mut shell, "Nowe");
    let list: MacrosListResult = call(&mut shell, "macros.list", json!({}));
    assert_eq!(custom_macros(&list), ["Nowe", "Podpis"]);
}

#[test]
fn a_macro_that_is_not_understood_stays_in_the_file() {
    let fs = notebook();
    let stored = json!({ "macros": [
        { "id": "m-1", "name": "Podpis", "trigger": "podpis", "body": "Zofia",
          "updatedAtMs": "wczoraj", "shortcut": "Ctrl+P" },
        { "id": "m-2", "name": "Bez treści", "trigger": "pusty" },
    ] });
    fs.write_file(MACROS, stored.to_string().as_bytes(), None);
    let mut shell = open(&fs);

    let list: MacrosListResult = call(&mut shell, "macros.list", json!({}));
    assert_eq!(list.file_problem, None);
    assert_eq!(custom_macros(&list), ["Podpis"]);

    let saved = save_macro(&mut shell, "Nowe");
    let file = json_of(&fs, MACROS);
    let macros = file["macros"].as_array().unwrap();
    for raw in stored["macros"].as_array().unwrap() {
        for (key, value) in raw.as_object().unwrap() {
            assert!(
                macros
                    .iter()
                    .any(|m| m["id"] == raw["id"] && &m[key] == value),
                "{key}"
            );
        }
    }

    let deleted: MacrosDeleteResult = call(
        &mut shell,
        "macros.delete",
        json!({ "id": &saved.entry.id }),
    );
    assert!(deleted.deleted);
    assert_eq!(json_of(&fs, MACROS)["macros"].as_array().unwrap().len(), 2);
}

// ---- Approvals of extensions --------------------------------------------------------------------

fn approve_for(id: &str, hash: &str) -> Value {
    json!({ "id": id, "expectedHash": hash, "enable": true })
}

fn approve(hash: &str) -> Value {
    approve_for(PLUGIN, hash)
}

fn trusts(shell: &mut AppShell, id: &str) -> bool {
    let list: ExtensionsListResult = call(shell, "extensions.list", json!({}));
    let ext = list.extensions.iter().find(|e| e.id == id);
    ext.expect("the plugin is listed").trusted
}

fn is_trusted(shell: &mut AppShell) -> bool {
    trusts(shell, PLUGIN)
}

fn review_of(shell: &mut AppShell, id: &str) -> ExtensionApprovalReviewResult {
    call(shell, "extensions.approvalReview", json!({ "id": id }))
}

#[test]
fn a_damaged_file_of_approvals_approves_nothing_and_is_never_written_over() {
    let fs = notebook();
    let mut shell = open(&fs);
    let review: ExtensionApprovalReviewResult = call(
        &mut shell,
        "extensions.approvalReview",
        json!({ "id": PLUGIN }),
    );
    let params = approve(&review.hash);
    let approved: ExtensionApproveVersionResult =
        call(&mut shell, "extensions.approveVersion", params.clone());
    assert_eq!(approved.outcome, "ok", "{}", approved.message);
    assert!(is_trusted(&mut shell));
    let whole = fs.file(APPROVALS).expect("the approval is stored");

    for (what, bytes) in damaged(&whole, "approvals") {
        fs.write_file(APPROVALS, &bytes, None);
        assert!(!is_trusted(&mut shell), "{what}");

        let review = fails(
            &mut shell,
            "extensions.approvalReview",
            json!({ "id": PLUGIN }),
        );
        assert_eq!(review.code, "store_unreadable", "{what}");
        assert_told(Some(&review.message), ".brulion/ext-approvals.json", what);
        let refused = fails(&mut shell, "extensions.approveVersion", params.clone());
        assert_eq!(refused.code, "store_unreadable", "{what}");
        // Built-in Luau source overrides were removed in Stage 2: nothing is written either.
        let source = json!({ "id": "nawyki", "source": "-- moje nawyki\n" });
        assert_eq!(
            fails(&mut shell, "extensions.saveSource", source).code,
            "invalid_params",
            "{what}"
        );
        assert_eq!(
            fs.files_below("/vault/.brulion/extensions"),
            Vec::<String>::new(),
            "{what}: no source is saved that nothing would run"
        );
        assert_eq!(fs.file(APPROVALS), Some(bytes), "{what}: the bytes stay");
    }

    fs.write_file(APPROVALS, &whole, None);
    assert!(is_trusted(&mut shell));
}

#[test]
fn an_approval_that_is_not_understood_leaves_the_others() {
    let fs = notebook();
    let other_path = "/vault/Plugins/Other.md";
    fs.write_file(other_path, format!("{PLUGIN_NOTE}Other\n").as_bytes(), None);
    let mut shell = open(&fs);
    let review: ExtensionApprovalReviewResult = call(
        &mut shell,
        "extensions.approvalReview",
        json!({ "id": PLUGIN }),
    );
    let params = approve(&review.hash);
    let _: ExtensionApproveVersionResult =
        call(&mut shell, "extensions.approveVersion", params.clone());

    let mut stored = json_of(&fs, APPROVALS);
    stored["approvals"]["page:Inne.md"] = json!({ "hash": 5, "source": "x" });
    stored["approvals"][PLUGIN]["approvedAtMs"] = json!("wczoraj");
    fs.write_file(APPROVALS, stored.to_string().as_bytes(), None);
    assert!(is_trusted(&mut shell));

    let other_id = "wasm:Plugins/Other.md";
    let other_hash = review_of(&mut shell, other_id).hash;
    let _: ExtensionApproveVersionResult = call(
        &mut shell,
        "extensions.approveVersion",
        approve_for(other_id, &other_hash),
    );
    let file = json_of(&fs, APPROVALS);
    assert!(file["approvals"][other_id]["hash"].is_string());
    for key in ["page:Inne.md", PLUGIN] {
        assert_eq!(file["approvals"][key], stored["approvals"][key], "{key}");
    }
}

#[test]
fn an_approval_a_sync_brings_between_the_read_and_the_write_stays() {
    let fs = notebook();
    let other_path = "/vault/Plugins/Other.md";
    fs.write_file(other_path, format!("{PLUGIN_NOTE}Other\n").as_bytes(), None);
    let meanwhile = Meanwhile::new(&fs);
    let mut shell = start(meanwhile.clone());
    let brought = |key: &str| {
        let approval =
            json!({ "hash": "abc", "source": "x", "permissions": [], "approvedAtMs": 1 });
        json!({ "approvals": { key: approval } })
    };
    let hash = review_of(&mut shell, PLUGIN).hash;
    meanwhile.sync_before_writes(APPROVALS, vec![brought("page:Pierwsze.md")]);
    let _: ExtensionApproveVersionResult =
        call(&mut shell, "extensions.approveVersion", approve(&hash));
    assert!(is_trusted(&mut shell));
    let mut stored = json_of(&fs, APPROVALS);
    assert_eq!(stored["approvals"]["page:Pierwsze.md"]["hash"], "abc");

    stored["approvals"]["page:Drugie.md"] = brought("x")["approvals"]["x"].clone();
    meanwhile.sync_before_writes(APPROVALS, vec![stored]);
    let other_id = "wasm:Plugins/Other.md";
    let other_hash = review_of(&mut shell, other_id).hash;
    let _: ExtensionApproveVersionResult = call(
        &mut shell,
        "extensions.approveVersion",
        approve_for(other_id, &other_hash),
    );
    let stored = json_of(&fs, APPROVALS);
    for key in ["page:Pierwsze.md", "page:Drugie.md", PLUGIN, other_id] {
        assert!(stored["approvals"][key]["hash"].is_string(), "{key}");
    }
}

/// The code of large plugins is not what keeps the next one from being approved.
#[test]
fn approvals_never_outgrow_what_is_read_of_their_file() {
    let fs = notebook();
    let large = |name: &str, line: &str| {
        let padding = format!("<!-- {line} -->\n").repeat(620 * 1024 / 100);
        let path = format!("/vault/Plugins/{name}.md");
        let text = format!("{PLUGIN_NOTE}{name}\n{padding}");
        fs.write_file(&path, text.as_bytes(), None);
        format!("wasm:Plugins/{name}.md")
    };
    let line = "ż".repeat(45);
    let ids: Vec<String> = ["Pierwszy", "Drugi", "Trzeci"]
        .iter()
        .map(|name| large(name, &line))
        .collect();
    let mut shell = open(&fs);
    for id in std::iter::once(PLUGIN).chain(ids.iter().map(String::as_str)) {
        let hash = review_of(&mut shell, id).hash;
        let params = json!({ "id": id, "expectedHash": hash });
        let approved: ExtensionApproveVersionResult =
            call(&mut shell, "extensions.approveVersion", params);
        assert_eq!(approved.outcome, "ok", "{id}: {}", approved.message);
    }
    for id in std::iter::once(PLUGIN).chain(ids.iter().map(String::as_str)) {
        assert!(trusts(&mut shell, id), "{id}");
        let review = review_of(&mut shell, id);
        assert!(review.approved && review.before, "{id}");
        assert_eq!((review.added, review.removed), (0, 0), "{id}");
    }

    // The small one still has the code it is compared with; the large one is shown whole.
    fs.write_file(
        "/vault/Plugins/Żółw.md",
        format!("{PLUGIN_NOTE}nowe\n").as_bytes(),
        None,
    );
    let review = review_of(&mut shell, PLUGIN);
    assert!(review.before && !review.approved && !review.approved_code_gone);
    assert_eq!((review.added, review.removed), (1, 0));
    large("Pierwszy", &"ź".repeat(45));
    let review = review_of(&mut shell, &ids[0]);
    assert!(!review.before && !review.approved);
    assert_eq!(review.added, review.diff_lines.len());
    assert!(review.approved_code_gone, "it is no new code");
}

#[test]
fn approved_code_is_kept_once_and_found_by_the_path_and_by_the_id() {
    // In a folder of a small letter the path sorts behind the id, which begins with "wasm:".
    for (folder, count, kib) in [("Plugins", 4, 150), ("wtyczki", 1, 600)] {
        let fs = notebook();
        let write = |n: usize, more: &str| {
            let padding = "<!-- zażółć gęślą jaźń -->\n".repeat(kib * 1024 / 36);
            let text = format!("{PLUGIN_NOTE}{n}\n{padding}{more}");
            fs.write_file(&format!("/vault/{folder}/P{n}.md"), text.as_bytes(), None);
            format!("wasm:{folder}/P{n}.md")
        };
        let ids: Vec<String> = (0..count).map(|n| write(n, "")).collect();
        let mut shell = open(&fs);
        for id in &ids {
            let hash = review_of(&mut shell, id).hash;
            let params = json!({ "id": id, "expectedHash": hash });
            let approved: ExtensionApproveVersionResult =
                call(&mut shell, "extensions.approveVersion", params);
            assert_eq!(approved.outcome, "ok", "{id}: {}", approved.message);
        }
        let stored = fs.file("/vault/.brulion/ext-approvals.json").unwrap();
        assert!(stored.len() < count * kib * 1024 * 5 / 4, "{folder}: once");

        for (n, id) in ids.iter().enumerate() {
            write(n, "nowe\n");
            let review = review_of(&mut shell, id);
            assert!(review.before && !review.approved, "{id}");
            assert!(!review.approved_code_gone, "{id}");
            assert_eq!((review.added, review.removed), (1, 0), "{id}");
        }
    }
}

// ---- The app lock -------------------------------------------------------------------------------

fn lock_status(shell: &mut AppShell) -> LockStatus {
    call(shell, "lock.status", json!({}))
}

fn set_pin(shell: &mut AppShell, pin: &str) {
    let _: LockStatus = call(shell, "lock.configure", json!({ "newPassphrase": pin }));
}

/// The file of a notebook with the PIN 4829.
fn applock_file(fs: &MemFs) -> Vec<u8> {
    set_pin(&mut open(fs), "4829");
    fs.file(APPLOCK).expect("the PIN is stored")
}

/// `whole` damaged, also to nothing at all and to a file without its PIN, which are not "no PIN".
fn damaged_applock(whole: &[u8]) -> Vec<(&'static str, Vec<u8>)> {
    let mut half_a_hash: Value = serde_json::from_slice(whole).unwrap();
    half_a_hash["pinHash"] = json!("pbkdf2-sha512$210000$obcięte");
    let mut cases = damaged(whole, "pinHash");
    cases.extend([
        ("half a hash", half_a_hash.to_string().into_bytes()),
        ("empty", Vec::new()),
        ("a line", b"\n".to_vec()),
        ("no values", b"{}".to_vec()),
        ("no hash", br#"{ "version": 1, "enabled": true }"#.to_vec()),
        (
            "an empty hash",
            br#"{ "enabled": true, "pinHash": "" }"#.to_vec(),
        ),
        ("a hash alone", {
            let hash = &half_a_hash["pinHash"];
            json!({ "pinHash": hash }).to_string().into_bytes()
        }),
    ]);
    cases
}

#[test]
fn a_damaged_file_of_the_app_lock_is_told_after_the_start() {
    let fs = notebook();
    let whole = applock_file(&fs);

    for (what, bytes) in damaged_applock(&whole) {
        // The notebook that is open keeps its PIN and stays locked.
        fs.write_file(APPLOCK, &whole, None);
        let mut running = open(&fs);
        assert!(lock_status(&mut running).locked);
        fs.write_file(APPLOCK, &bytes, None);
        running.open_vault("/vault").expect("read again");
        let status = lock_status(&mut running);
        assert!(status.pin_configured && status.locked, "{what}");
        assert_eq!(status.file_problem, None, "{what}");

        let mut started = open(&fs);
        let status = lock_status(&mut started);
        assert!(!status.locked && !status.pin_configured, "{what}");
        assert_told(status.file_problem.as_deref(), "PIN-u", what);
        assert_eq!(
            fs.file(APPLOCK),
            Some(bytes),
            "{what}: looking changes nothing"
        );

        // A new PIN takes the file's place.
        set_pin(&mut started, "1234");
        assert_eq!(lock_status(&mut started).file_problem, None, "{what}");
        let status = lock_status(&mut open(&fs));
        assert!(status.pin_configured && status.locked, "{what}");
        assert_eq!(status.file_problem, None, "{what}");
    }

    // A notebook without a PIN is not one with a damaged file, without a file and with one.
    let fresh = notebook();
    assert_eq!(lock_status(&mut open(&fresh)).file_problem, None);
    let mut shell = open(&fresh);
    set_pin(&mut shell, "4829");
    let remove = json!({ "removePin": true, "currentPassphrase": "4829" });
    let _: LockStatus = call(&mut shell, "lock.configure", remove);
    let status = lock_status(&mut open(&fresh));
    assert!(!status.pin_configured && !status.locked);
    assert_eq!(status.file_problem, None);
}

#[test]
fn a_lock_call_without_a_new_pin_writes_nothing_over_a_file_that_could_not_be_read() {
    let fs = notebook();
    let whole = applock_file(&fs);
    let try_all = |shell: &mut AppShell, what: &str| {
        for params in [
            json!({ "idleTimeoutMinutes": 7 }),
            json!({ "removePin": true }),
        ] {
            let refused = fails(shell, "lock.configure", params);
            assert_eq!(refused.code, "store_unreadable", "{what}");
            assert!(
                refused.message.contains("PIN"),
                "{what}: {}",
                refused.message
            );
        }
        let _: LockUnlockResult = call(shell, "lock.unlock", json!({ "biometricVerified": true }));
        assert_told(lock_status(shell).file_problem.as_deref(), "PIN-u", what);
    };
    for (what, bytes) in damaged_applock(&whole) {
        fs.write_file(APPLOCK, &bytes, None);
        try_all(&mut open(&fs), what);
        assert_eq!(fs.file(APPLOCK), Some(bytes), "{what}");
    }

    // Refused by the file system at the start alone: the PIN is there again with the file.
    fs.write_file(APPLOCK, &whole, None);
    fs.set_permissions(APPLOCK, false, true, false);
    let mut shell = open(&fs);
    fs.set_permissions(APPLOCK, true, true, false);
    try_all(&mut shell, "a moment without permission");
    assert_eq!(fs.file(APPLOCK), Some(whole));
    shell
        .handle_rpc("vault.open", json!({ "path": "/vault" }))
        .unwrap();
    let status = lock_status(&mut shell);
    assert!(status.pin_configured);
    assert_eq!(status.file_problem, None);
}

/// One value of a later version does not open the notebook.
#[test]
fn a_value_of_the_app_lock_that_is_not_understood_leaves_the_notebook_locked() {
    let fs = notebook();
    let whole: Value = serde_json::from_slice(&applock_file(&fs)).unwrap();
    let mut cases = vec![("idleTimeoutMinutes", json!("nigdy"))];
    cases.extend([json!("always"), json!(1), Value::Null].map(|value| ("lockOnStart", value)));
    for (key, value) in cases {
        let mut later = whole.clone();
        later[key] = value.clone();
        fs.write_file(APPLOCK, later.to_string().as_bytes(), None);
        let status = lock_status(&mut open(&fs));
        assert!(status.pin_configured && status.locked, "{key}: {value}");
        assert_eq!(status.file_problem, None, "{key}: {value}");
    }
}

/// What a restart would undo has not happened either: the app lock is as its file says.
#[test]
fn a_change_of_the_app_lock_that_cannot_be_written_did_not_happen() {
    let write = |fs: &MemFs, on: bool| {
        assert!(fs.set_permissions("/vault/.brulion/state", true, on, true));
    };
    let refused = |fs: &MemFs, shell: &mut AppShell, params: Value| {
        let before = (lock_status(shell), fs.file(APPLOCK));
        write(fs, false);
        let error = fails(shell, "lock.configure", params.clone());
        write(fs, true);
        assert_eq!(error.code, "io_error", "{params}: {error:?}");
        assert_eq!((lock_status(shell), fs.file(APPLOCK)), before, "{params}");
    };
    let fs = notebook();

    // A notebook without a PIN, then one whose file cannot be read: that is still told.
    let mut shell = open(&fs);
    refused(&fs, &mut shell, json!({ "newPassphrase": "1234" }));
    assert!(!lock_status(&mut shell).pin_configured);
    let whole = applock_file(&fs);
    for (what, bytes) in damaged_applock(&whole) {
        fs.write_file(APPLOCK, &bytes, None);
        let mut shell = open(&fs);
        refused(&fs, &mut shell, json!({ "newPassphrase": "1234" }));
        assert_told(
            lock_status(&mut shell).file_problem.as_deref(),
            "PIN-u",
            what,
        );
        set_pin(&mut shell, "1234");
        assert_eq!(lock_status(&mut shell).file_problem, None, "{what}");
    }

    // With a PIN nothing of the lock changes.
    fs.write_file(APPLOCK, &whole, None);
    let mut shell = open(&fs);
    let unlock = json!({ "passphrase": "4829" });
    let _: LockUnlockResult = call(&mut shell, "lock.unlock", unlock.clone());
    let new = json!({
        "newPassphrase": "1234", "currentPassphrase": "4829", "hint": "żółw",
        "idleTimeoutMinutes": 7, "lockOnBackground": true,
    });
    refused(&fs, &mut shell, new);
    let remove = json!({ "removePin": true, "currentPassphrase": "4829" });
    refused(&fs, &mut shell, remove);
    refused(
        &fs,
        &mut shell,
        json!({ "idleTimeoutMinutes": 7, "hint": "żółw" }),
    );
    // Nor by a call that is refused for its PIN alone.
    let before = (lock_status(&mut shell), fs.file(APPLOCK));
    let short = json!({
        "newPassphrase": "12", "currentPassphrase": "4829", "hint": "żółw",
        "idleTimeoutMinutes": 7, "lockOnBackground": true,
    });
    assert_eq!(
        fails(&mut shell, "lock.configure", short).code,
        "invalid_params"
    );
    assert_eq!((lock_status(&mut shell), fs.file(APPLOCK)), before);

    let _: Value = call(&mut shell, "lock.lock", json!({}));
    let wrong: LockUnlockResult = call(&mut shell, "lock.unlock", json!({ "passphrase": "1234" }));
    assert!(!wrong.unlocked);
    let right: LockUnlockResult = call(&mut shell, "lock.unlock", unlock);
    assert!(right.unlocked);
}
