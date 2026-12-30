//! The Habits view and the daily notes (docs/SYNTAX.md "Habits"): a day set in the view is a check
//! in that day's note, a check changed in the note shows in the view, and nothing that was ticked
//! before is lost — by an older version in `.brulion/habits.json` alone, on a day whose note is
//! encrypted, or on another device.

use std::sync::Arc;

use brulion_app_shell::{
    AppShell, HabitEntry, HabitsSummaryResult, HabitsToggleResult, PlatformKind, RpcError,
    ShellConfig, ShellEvent, UiLanguage,
};
use brulion_host::testing::FixedClock;
use brulion_vault::{MemFs, VaultFs};
use jiff::civil::date;
use jiff::tz::TimeZone;
use serde_json::{Value, json};

const STORE: &str = ".brulion/habits.json";
const DAY: &str = "journals/2026-12-09.md";
const DEFINED: &str = "- Medytacja\n  habit:: codziennie\n- Bieg\n  habit:: codziennie\n";

/// A device with the notebook open on Wednesday, 9 December 2026.
struct Device {
    shell: AppShell,
    fs: MemFs,
}

impl Device {
    fn with(notes: &[(&str, &str)]) -> Self {
        let fs = MemFs::new();
        let clock = FixedClock::new(date(2026, 12, 9).at(10, 0, 0, 0), 1_796_810_400_000);
        let config = ShellConfig {
            platform: PlatformKind::Linux,
            language: UiLanguage::Pl,
            time_zone: TimeZone::UTC,
            ..ShellConfig::default()
        };
        let mut shell = AppShell::new(Arc::new(fs.clone()), Arc::new(clock), config);
        let new = json!({ "name": "Zeszyt", "path": "/vault" });
        shell.handle_rpc("vault.create", new).unwrap();
        let mut device = Device { shell, fs };
        for (path, text) in notes {
            device.put(path, text);
        }
        device.open();
        device
    }

    /// Writes a file as another program or the sync does; [`Self::open`] takes it in.
    fn put(&self, path: &str, text: &str) {
        let path = format!("/vault/{path}");
        self.fs.mkdir_p(path.rsplit_once('/').unwrap().0);
        assert!(self.fs.write_file(&path, text.as_bytes(), None), "{path}");
    }

    fn open(&mut self) {
        self.call("vault.open", json!({ "path": "/vault" }));
    }

    fn text(&self, path: &str) -> Option<String> {
        let bytes = self.fs.file(&format!("/vault/{path}"))?;
        Some(String::from_utf8(bytes).unwrap())
    }

    /// What the sync does: the file as the other device has it.
    fn receive(&mut self, path: &str, from: &Device) {
        self.put(path, &from.text(path).unwrap());
        self.open();
    }

    fn call(&mut self, method: &str, params: Value) -> Value {
        let answer = self.shell.handle_rpc(method, params);
        answer.unwrap_or_else(|e| panic!("{method}: {e:?}"))
    }

    fn habits(&mut self) -> Vec<HabitEntry> {
        let summary = self.call("habits.summary", json!({}));
        let summary: HabitsSummaryResult = serde_json::from_value(summary).unwrap();
        summary.habits
    }

    fn habit(&mut self, name: &str) -> HabitEntry {
        let habits = self.habits();
        let names: Vec<_> = habits.iter().map(|h| h.name.clone()).collect();
        let found = habits.into_iter().find(|h| h.name == name);
        found.unwrap_or_else(|| panic!("no {name:?} in {names:?}"))
    }

    fn done(&mut self, name: &str) -> Vec<String> {
        self.habit(name).completed_dates
    }

    fn try_log(&mut self, name: &str, day: &str, state: &str) -> Result<HabitEntry, RpcError> {
        let id = self.habit(name).id;
        let params = json!({ "habitId": id, "date": day, "state": state });
        let answer = self.shell.handle_rpc("habits.log", params)?;
        let answer: HabitsToggleResult = serde_json::from_value(answer).unwrap();
        Ok(answer.habit)
    }

    /// Sets a day in the view. What the call answers is what the view shows then, also after the
    /// notebook is read again.
    fn log(&mut self, name: &str, day: &str, state: &str) -> HabitEntry {
        let answer = self.try_log(name, day, state).unwrap();
        assert_eq!(answer, self.habit(name), "{name} {day} {state}");
        self.open();
        assert_eq!(answer, self.habit(name), "{name} {day} {state}, read again");
        assert_eq!(
            (
                answer.completed_dates.iter().any(|d| d == day),
                answer.skipped_dates.iter().any(|d| d == day)
            ),
            (state == "done", state == "skipped"),
            "{name} {day} {state}"
        );
        answer
    }

    fn store(&self) -> Value {
        serde_json::from_str(&self.text(STORE).unwrap()).unwrap()
    }

    fn stored(&self, name: &str) -> Value {
        let store = self.store();
        let mut habits = store["habits"].as_array().unwrap().iter();
        habits.find(|h| h["name"] == name).unwrap().clone()
    }

    /// Brulion 0.53.0 saves the file: every field it does not know goes.
    fn saved_by_0_53_0(&self, change: impl Fn(&mut Value)) {
        let known = [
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
        ];
        let mut store = self.store();
        for habit in store["habits"].as_array_mut().unwrap() {
            let habit = habit.as_object_mut().unwrap();
            habit.retain(|field, _| known.contains(&field.as_str()));
        }
        change(&mut store);
        self.put(STORE, &store.to_string());
    }
}

/// `.brulion/habits.json` of 0.53.0 with one habit.
fn of_0_53_0(name: &str, fields: Value) -> String {
    let mut habit = json!({
        "id": "hab-stary", "name": name, "targetPerWeek": 7, "scheduleKind": "daily",
        "weekdays": [], "kind": "boolean", "targetValue": null, "unit": null,
        "completedDates": [], "skippedDates": [], "valuesByDate": {},
    });
    for (field, value) in fields.as_object().unwrap() {
        habit[field] = value.clone();
    }
    json!({ "habits": [habit] }).to_string()
}

fn days(range: std::ops::RangeInclusive<i32>) -> Vec<String> {
    range.map(|day| format!("2026-12-{day:02}")).collect()
}

// ---- Ticked before the notes had checks ----------------------------------------------------------

#[test]
fn an_open_check_takes_no_tick_of_an_older_version() {
    // A journal template puts an open check into every day, and older versions ticked beside it.
    for open_check in ["- [ ] Medytacja #nawyk\n", "- TODO Medytacja #nawyk\n"] {
        let store = of_0_53_0("Medytacja", json!({ "completedDates": days(1..=8) }));
        let mut device = Device::with(&[("Nawyki.md", DEFINED), (STORE, &store)]);
        for day in days(1..=9) {
            device.put(&format!("journals/{day}.md"), open_check);
        }
        device.open();
        assert_eq!(device.habit("Medytacja").streak, 8, "{open_check}");

        // Nor does it when another habit is ticked, added, changed or deleted.
        device.log("Bieg", "2026-12-09", "done");
        let id = device.habit("Bieg").id;
        let new = json!({ "name": "Łyżwy", "scheduleKind": "daily", "writeToMarkdown": false });
        device.call("habits.create", new);
        device.call("habits.update", json!({ "habitId": id, "name": "Marsz" }));
        device.call("habits.delete", json!({ "habitId": id }));
        device.open();
        assert_eq!(device.done("Medytacja"), days(1..=8));
        assert_eq!(
            device.stored("Medytacja")["completedDates"],
            json!(days(1..=8))
        );

        let habit = device.log("Medytacja", "2026-12-09", "done");
        assert_eq!((habit.streak, habit.completion_rate), (9, Some(100)));
        // Such a day is still taken back in the view.
        assert_eq!(device.log("Medytacja", "2026-12-08", "clear").streak, 1);
        let note = device.text("journals/2026-12-08.md").unwrap();
        assert_eq!(
            note, open_check,
            "there was nothing to take back in the note"
        );
    }
}

#[test]
fn an_update_from_0_53_0_changes_no_number_but_that_of_an_earlier_open_check() {
    let store = json!({ "habits": [
        {
            "id": "hab-1", "name": "Ćwiczenia", "targetPerWeek": 3, "scheduleKind": "weekdays",
            "weekdays": [1, 3, 5], "kind": "boolean", "targetValue": null, "unit": null,
            "completedDates": ["2026-11-30", "2026-12-02", "2026-12-07"],
            "skippedDates": ["2026-12-04"], "valuesByDate": {},
        },
        {
            "id": "hab-2", "name": "Źródlana woda", "targetPerWeek": 7, "scheduleKind": "daily",
            "weekdays": [], "kind": "numeric", "targetValue": 8.0, "unit": "szklanek",
            "completedDates": ["2026-12-06", "2026-12-08"], "skippedDates": [],
            "valuesByDate": { "2026-12-06": 9.5, "2026-12-07": 3.0, "2026-12-08": 8.0 },
        },
        {
            "id": "hab-3", "name": "Bieg", "targetPerWeek": 2, "scheduleKind": "timesPerWeek",
            "weekdays": [], "kind": "boolean", "targetValue": null, "unit": null,
            "completedDates": ["2026-11-24", "2026-11-26", "2026-12-01", "2026-12-03"],
            "skippedDates": [], "valuesByDate": {},
        },
    ] });
    let mut device = Device::with(&[(STORE, &store.to_string())]);
    for day in ["2026-12-02", "2026-12-06", "2026-12-07", "2026-12-08"] {
        let template = "- [ ] Ćwiczenia #nawyk\n- [ ] Źródlana woda #nawyk\n- [ ] Bieg #nawyk\n";
        device.put(&format!("journals/{day}.md"), template);
    }
    device.open();
    let numbers = |device: &mut Device| -> Vec<_> {
        let habits = device.habits().into_iter();
        habits
            .map(|h| (h.name, h.streak, h.best_streak, h.completion_rate))
            .collect()
    };
    let before = [
        ("Ćwiczenia".to_owned(), 3, 3, Some(100)),
        // The one number that is another one than in 0.53.0 and 0.54.0 (67 %): the open check of
        // 2 December is this habit's first recorded day, so it starts there and not at its first
        // tick on the 6th, as docs/SYNTAX.md says and `brulion-cli habit list` counts.
        ("Źródlana woda".to_owned(), 1, 1, Some(29)),
        ("Bieg".to_owned(), 2, 2, Some(100)),
    ];
    assert_eq!(numbers(&mut device), before);

    // The first tick writes the file: every day and number of it stays.
    device.log("Bieg", "2026-12-08", "done");
    device.log("Bieg", "2026-12-08", "clear");
    assert_eq!(numbers(&mut device), before);
    for (at, habit) in store["habits"].as_array().unwrap().iter().enumerate() {
        for field in ["completedDates", "skippedDates", "valuesByDate"] {
            let now = &device.store()["habits"][at][field];
            assert_eq!(now, &habit[field], "{} {field}", habit["name"]);
        }
    }
}

/// 0.53.0 and this version read `.brulion/habits.json` up to 4 MiB; past that every habit is gone.
#[test]
fn ten_years_of_thirty_habits_fit_in_the_file() {
    const DAYS: usize = 365;
    let names: Vec<_> = (0..30).map(|n| format!("Ćwiczenie {n}")).collect();
    let defined: String = names
        .iter()
        .map(|name| format!("- {name}\n  habit:: codziennie\n"))
        .collect();
    let checks: String = names
        .iter()
        .map(|name| format!("- [x] {name} #nawyk\n"))
        .collect();
    let mut device = Device::with(&[("Nawyki.md", &defined)]);
    for day in date(2026, 12, 8)
        .series(jiff::Span::new().days(-1))
        .take(DAYS)
    {
        device.put(&format!("journals/{day}.md"), &checks);
    }
    device.open();
    assert_eq!(device.log(&names[0], "2026-12-09", "done").streak, 366);
    let ten_years = device.text(STORE).unwrap().len() * 10;
    assert!(ten_years < 4 << 20, "{ten_years}");
}

// ---- What the notes say --------------------------------------------------------------------------

#[test]
fn a_check_changed_or_taken_out_by_hand_does_not_come_back_with_the_next_tick() {
    let mut device = Device::with(&[("Nawyki.md", DEFINED)]);
    for day in days(4..=7) {
        device.log("Medytacja", &day, "done");
        device.log("Bieg", &day, "done"); // Saves what the note says of Medytacja as well.
    }
    device.put("journals/2026-12-04.md", "- Zwykły dzień\n");
    device.put("journals/2026-12-05.md", "- [ ] Medytacja #nawyk\n");
    device.put("journals/2026-12-06.md", "- [-] Medytacja #nawyk\n");
    device.open();
    let habit = device.habit("Medytacja");
    assert_eq!(habit.completed_dates, ["2026-12-07"]);
    assert_eq!(habit.skipped_dates, ["2026-12-06"]);
    device.log("Bieg", "2026-12-09", "done");
    assert_eq!(device.done("Medytacja"), ["2026-12-07"]);
}

#[test]
fn a_note_of_the_day_that_is_deleted_keeps_its_ticks_until_a_note_says_otherwise() {
    let mut device = Device::with(&[("Nawyki.md", DEFINED)]);
    device.log("Medytacja", "2026-12-08", "done");
    device.log("Bieg", "2026-12-08", "skipped");
    device.call("page.delete", json!({ "pageId": "journals/2026-12-08.md" }));
    device.open();
    assert_eq!(device.done("Medytacja"), ["2026-12-08"]);

    // The day gets a new note by a tick of another habit: that takes nothing from the first ones.
    let new = json!({ "name": "Łyżwy", "scheduleKind": "daily", "writeToMarkdown": false });
    device.call("habits.create", new);
    device.log("Łyżwy", "2026-12-08", "done");
    assert_eq!(
        device.text("journals/2026-12-08.md").unwrap(),
        "- [x] Łyżwy #nawyk ✅ 2026-12-09\n"
    );
    assert_eq!(device.done("Medytacja"), ["2026-12-08"]);
    assert_eq!(device.habit("Bieg").skipped_dates, ["2026-12-08"]);

    // Out of the trash again, the note says what the day is: also that the tick is taken back.
    let trash = device.call("trash.list", json!({}));
    let deleted = trash["items"][0]["trashPath"].clone();
    device.fs.remove_file("/vault/journals/2026-12-08.md");
    device.open();
    device.call("trash.restore", json!({ "trashPath": deleted }));
    assert_eq!(device.done("Medytacja"), ["2026-12-08"]);
    device.log("Medytacja", "2026-12-08", "clear");
    device.put("journals/2026-12-08.md", "- [x] Bieg #nawyk\n");
    device.open();
    assert_eq!(device.done("Medytacja"), Vec::<String>::new());
    assert_eq!(device.done("Bieg"), ["2026-12-08"]);
}

#[test]
fn a_block_that_defines_a_habit_is_no_check() {
    let note = "- [ ] Medytacja #nawyk\r\n  habit:: codziennie\r\n";
    let mut device = Device::with(&[("Nawyki.md", DEFINED), (DAY, note)]);
    device.log("Medytacja", "2026-12-09", "done");
    let line = "- [x] Medytacja #nawyk ✅ 2026-12-09\r\n";
    assert_eq!(device.text(DAY).unwrap(), format!("{note}{line}"));

    // Done as a task, it is still the definition and no tick.
    device.put(DAY, "- [x] Medytacja #nawyk\n  nawyk:: codziennie\n");
    device.open();
    assert_eq!(device.done("Medytacja"), Vec::<String>::new());
}

#[test]
fn skipping_a_day_leaves_none_of_its_checks_done() {
    for (note, other, after, other_after) in [
        (
            "- [ ] Medytacja #nawyk\n",
            "- [x] Medytacja #nawyk ✅ 2026-12-08\r\n- b\r\n",
            "- [ ] Medytacja #nawyk\n",
            "- [-] Medytacja #nawyk ❌ 2026-12-09\r\n- b\r\n",
        ),
        (
            "- [x] Medytacja #nawyk\n- [-] Medytacja #nawyk\n",
            "- DONE Medytacja #habit\n",
            "- [-] Medytacja #nawyk ❌ 2026-12-09\n- [-] Medytacja #nawyk\n",
            "- CANCELED Medytacja #habit ❌ 2026-12-09\n",
        ),
    ] {
        let two = "journals/2026_12_09.md";
        let mut device = Device::with(&[("Nawyki.md", DEFINED), (DAY, note), (two, other)]);
        device.log("Medytacja", "2026-12-09", "skipped");
        assert_eq!(device.text(DAY).unwrap(), after);
        assert_eq!(device.text(two).unwrap(), other_after);
        device.log("Medytacja", "2026-12-09", "done");
        device.log("Medytacja", "2026-12-09", "clear");
        assert!(!device.text(DAY).unwrap().contains("[x]"));
    }
}

// ---- Where a check cannot stand ------------------------------------------------------------------

#[test]
fn no_check_is_written_where_it_would_not_be_read() {
    for note in [
        "# Dzień\n\n```js\nlet a = 1;\n",
        "~~~\r\nkod\r\n",
        "<!-- otwarty\n",
    ] {
        let mut device = Device::with(&[("Nawyki.md", DEFINED), (DAY, note)]);
        for state in ["done", "done", "skipped", "clear", "done"] {
            device.log("Medytacja", "2026-12-09", state);
            assert_eq!(device.text(DAY).unwrap(), note, "{state}");
        }
        // The day is the file's own: the note, once whole again, takes nothing from it.
        device.put(DAY, "- [ ] Medytacja #nawyk\n");
        device.open();
        assert_eq!(device.done("Medytacja"), ["2026-12-09"], "{note}");
    }
}

#[test]
fn a_name_that_is_no_check_is_ticked_all_the_same() {
    for name in [
        "Joga 🔼",
        "Bieg 🔁 every day",
        "Pigułka 📅 2026-12-10",
        "Pigułka ✅ 2026-12-01",
        "[#A] Ważne",
        "Joga %%ukryte%%",
        "Bieg ⏳ 2026-12-09",
        "Siłownia 🆔 abc",
        "#sport",
    ] {
        let mut device = Device::with(&[(DAY, "- Zażółć gęślą jaźń\n")]);
        let new = json!({ "name": name, "scheduleKind": "daily" });
        device.call("habits.create", new);
        for state in ["done", "done", "skipped", "clear", "done"] {
            device.log(name, "2026-12-09", state);
        }
        assert_eq!(device.text(DAY).unwrap(), "- Zażółć gęślą jaźń\n", "{name}");
    }
    // Pages whose title is no link.
    for title in ["C#", "A [x]", "Joga | rano", "Joga.md"] {
        let page = format!("{title}.md");
        let mut device = Device::with(&[(&page, "habit:: codziennie\n")]);
        let name = device.habits()[0].name.clone();
        for state in ["done", "done", "clear"] {
            device.log(&name, "2026-12-09", state);
        }
        assert_eq!(device.text(DAY), None, "{title}");
    }
}

#[test]
fn a_habit_is_never_ticked_by_the_check_of_another() {
    let notes = "- Leki #rano\n  habit:: codziennie\n- Leki #wieczór\n  habit:: codziennie\n";
    let mut device = Device::with(&[("Nawyki.md", notes)]);
    device.log("Leki #wieczór", "2026-12-09", "done");
    assert_eq!(device.done("Leki #rano"), Vec::<String>::new());
    device.log("Leki #rano", "2026-12-09", "done");
    device.log("Leki #wieczór", "2026-12-09", "clear");
    assert_eq!(device.done("Leki #rano"), ["2026-12-09"]);
    assert_eq!(
        device.text(DAY).unwrap(),
        "- [ ] Leki #wieczór #nawyk\n- [x] Leki #rano #nawyk ✅ 2026-12-09\n"
    );

    // Two of one name: the checks are the first one's, the other has its days in the file.
    for name in ["Woda", "woda"] {
        let new = json!({ "name": name, "scheduleKind": "daily", "writeToMarkdown": false });
        device.call("habits.create", new);
    }
    device.log("woda", "2026-12-09", "done");
    assert_eq!(device.done("Woda"), Vec::<String>::new());
    device.log("Woda", "2026-12-09", "done");
    device.log("woda", "2026-12-09", "clear");
    assert_eq!(device.done("Woda"), ["2026-12-09"]);
}

#[test]
fn a_second_habit_that_differs_in_a_tag_takes_no_history_of_the_first() {
    // The journal template names the habit without its tag, as the extension writes it, too.
    let checks: Vec<_> = days(5..=8)
        .into_iter()
        .map(|day| (format!("journals/{day}.md"), "- [x] Medytacja #nawyk\n"))
        .collect();
    let mut notes = vec![("Nawyki.md", "- Medytacja #rano\n  habit:: codziennie\n")];
    notes.extend(checks.iter().map(|(path, text)| (path.as_str(), *text)));
    let mut device = Device::with(&notes);
    // Alone, it is shown without its tag, as `brulion-cli` names it.
    assert_eq!(device.done("Medytacja"), days(5..=8));

    let new = json!({ "name": "Medytacja #wieczór", "scheduleKind": "daily" });
    device.call("habits.create", new);
    device.log("Medytacja #wieczór", "2026-12-08", "done");
    assert_eq!(device.done("Medytacja #rano"), days(5..=8));
    assert_eq!(device.done("Medytacja #wieczór"), ["2026-12-08"]);
}

// ---- Encrypted days ------------------------------------------------------------------------------

#[test]
fn a_day_whose_note_is_encrypted_keeps_its_ticks_and_can_be_changed() {
    let mut device = Device::with(&[
        ("Nawyki.md", DEFINED),
        // Written by hand: no tick in the view has saved it yet.
        ("journals/2026-12-07.md", "- [x] Medytacja #nawyk\n- wpis\n"),
    ]);
    for day in ["2026-12-07", "2026-12-08", "2026-12-09"] {
        if day != "2026-12-07" {
            device.log("Medytacja", day, "done");
        }
        let page = format!("journals/{day}.md");
        let params = json!({ "pageId": page, "password": "zażółć-gęślą-12" });
        device.call("encryption.encryptNote", params);
        assert_eq!(device.text(&page), None);
    }
    assert_eq!(
        device.habit("Medytacja").streak,
        3,
        "the notes are unlocked"
    );
    let page = json!({ "pageId": "journals/2026-12-09.mdenc" });
    device.call("encryption.lockNote", page);
    device.open();
    assert_eq!(device.habit("Medytacja").streak, 3, "the notes are locked");

    for (state, streak) in [("clear", 2), ("skipped", 2), ("done", 3)] {
        assert_eq!(device.log("Medytacja", "2026-12-09", state).streak, streak);
        assert_eq!(device.text(DAY), None, "nothing plain beside the note");
    }
    let id = device.habit("Medytacja").id;
    let value = json!({ "habitId": id, "date": "2026-12-08", "value": 0.5 });
    device.call("habits.log", value);
    assert_eq!(device.habit("Medytacja").streak, 1);

    // Decrypted, the note says what the day is.
    let params = json!({ "pageId": "journals/2026-12-07.mdenc", "password": "zażółć-gęślą-12" });
    device.call("encryption.decryptNotePermanently", params);
    assert_eq!(device.done("Medytacja"), ["2026-12-07", "2026-12-09"]);
    device.put("journals/2026-12-07.md", "- wpis\n");
    device.open();
    assert_eq!(device.done("Medytacja"), ["2026-12-09"]);
}

/// The day's page can have come from another device a moment ago, under the name that one gave it.
#[test]
fn a_tick_makes_no_note_beside_an_encrypted_one_nobody_has_listed() {
    for name in [
        "journals/2026-12-09.mdenc",
        "journals/2026_12_09.mdenc",
        "journals/2026-12-09.MDENC",
        "Journals/2026-12-09.encrypted",
    ] {
        let mut device = Device::with(&[("Nawyki.md", DEFINED)]);
        device.put(name, "{}");
        assert_eq!(device.log("Medytacja", "2026-12-09", "done").streak, 1);
        assert_eq!(device.text(DAY), None, "{name}");
    }
}

#[test]
fn a_plain_note_beside_an_encrypted_one_takes_nothing_from_the_day() {
    let mut device = Device::with(&[("Nawyki.md", DEFINED)]);
    device.log("Medytacja", "2026-12-09", "done");
    let params = json!({ "pageId": DAY, "password": "zażółć-gęślą-12" });
    device.call("encryption.encryptNote", params);
    // Say, a quick note while the day was locked.
    let plain = "- szybka notatka\n- [ ] Medytacja #nawyk\n";
    device.put("journals/2026_12_09.md", plain);
    device.open();
    assert_eq!(device.done("Medytacja"), ["2026-12-09"]);

    // It gets no new line, but the one that is there is set.
    device.log("Bieg", "2026-12-09", "done");
    assert_eq!(device.text("journals/2026_12_09.md").unwrap(), plain);
    device.log("Medytacja", "2026-12-09", "clear");
    device.log("Medytacja", "2026-12-09", "done");
    assert_eq!(
        device.text("journals/2026_12_09.md").unwrap(),
        "- szybka notatka\n- [x] Medytacja #nawyk ✅ 2026-12-09\n"
    );
    assert_eq!(device.done("Bieg"), ["2026-12-09"]);
    assert_eq!(device.text(DAY), None);
}

// ---- A day made by a tick ------------------------------------------------------------------------

#[test]
fn a_day_made_from_the_template_has_its_own_line_ticked() {
    let settings = json!({
        "journalsFolder": "Dziennik/Dni", "journalFileFormat": "yyyy_MM_dd",
        "journalTemplate": "Szablony/Dzień.md",
    });
    let listed = "# Dzień {{date}}\r\n\r\n- [ ] Medytacja #nawyk\r\n- [ ] Bieg #nawyk\r\n- \r\n";
    for (template, day, after) in [
        (
            listed,
            "2026-12-09",
            "# Dzień 2026-12-09\r\n\r\n- [x] Medytacja #nawyk ✅ 2026-12-09\r\n- [ ] Bieg #nawyk\r\n- \r\n",
        ),
        (
            "- [ ] Bieg #nawyk\n\n## Wpis\n- \n",
            "2026-12-08",
            "- [ ] Bieg #nawyk\n- [x] Medytacja #nawyk ✅ 2026-12-09\n\n## Wpis\n- \n",
        ),
        (
            "# Dzień {{date}}\n\n- \n",
            "2026-12-08",
            "# Dzień 2026-12-08\n\n- [x] Medytacja #nawyk ✅ 2026-12-09\n",
        ),
        // The template's own open code block: the day is the file's, and no note is made.
        ("```\n", "2026-12-09", ""),
    ] {
        let mut device = Device::with(&[
            (".brulion/config.json", &settings.to_string()),
            ("Szablony/Dzień.md", template),
            ("Nawyki.md", DEFINED),
        ]);
        let note = format!("Dziennik/Dni/{}.md", day.replace('-', "_"));
        device.log("Medytacja", day, "clear");
        assert_eq!(
            device.text(&note),
            None,
            "taking nothing back makes no note"
        );
        device.log("Medytacja", day, "done");
        assert_eq!(device.text(&note).unwrap_or_default(), after);
        assert_eq!(device.text("Szablony/Dzień.md").unwrap(), template);
    }
}

// ---- Other devices -------------------------------------------------------------------------------

#[test]
fn a_device_with_0_53_0_reads_every_tick_and_takes_none_away() {
    let old = of_0_53_0("Medytacja", json!({ "completedDates": days(1..=7) }));
    let mut device = Device::with(&[
        ("Nawyki.md", DEFINED),
        (STORE, &old),
        ("journals/2026-12-05.md", "- [ ] Medytacja #nawyk\n"),
    ]);
    device.log("Medytacja", "2026-12-08", "done");
    let there = &device.stored("Medytacja")["completedDates"];
    assert_eq!(there, &json!(days(1..=8)), "the newest one, too");

    // There today is ticked as well, and what this version has noted of the days is gone.
    device.put(DAY, "- [ ] Medytacja #nawyk\n");
    device.saved_by_0_53_0(|store| store["habits"][0]["completedDates"] = json!(days(1..=9)));
    device.open();
    assert_eq!(device.done("Medytacja"), days(1..=9));

    // Read again here, the note of the day it was ticked in still says what that day is.
    device.log("Bieg", "2026-12-09", "done");
    device.put("journals/2026-12-08.md", "- [ ] Medytacja #nawyk\n");
    device.open();
    let mut left = days(1..=9);
    left.remove(7);
    assert_eq!(device.done("Medytacja"), left);
}

#[test]
fn two_devices_lose_no_tick_whichever_file_comes_first() {
    let notebook = [("Nawyki.md", DEFINED), (DAY, "- [ ] Medytacja #nawyk\n")];
    let (mut a, mut b) = (Device::with(&notebook), Device::with(&notebook));
    let past = "journals/2026-12-08.md";

    // The file of the habits comes before the notes, one of which the other device has not at all.
    a.log("Medytacja", "2026-12-08", "done");
    a.log("Medytacja", "2026-12-09", "done");
    b.receive(STORE, &a);
    assert_eq!(b.done("Medytacja"), ["2026-12-08"], "today's note is here");
    // Ticks in between save the file and make a note of that day.
    b.log("Bieg", "2026-12-07", "done");
    b.log("Bieg", "2026-12-08", "done");
    assert_eq!(b.done("Medytacja"), ["2026-12-08"]);
    b.receive(DAY, &a);
    assert_eq!(b.done("Medytacja"), ["2026-12-08", "2026-12-09"]);

    // Back on the first device: its own notes have what the file lacked.
    a.receive(STORE, &b);
    a.receive("journals/2026-12-07.md", &b);
    assert_eq!(a.done("Medytacja"), ["2026-12-08", "2026-12-09"]);

    // Both have made a note of the 8th: whoever puts the two into one has all of it.
    let both = format!("{}{}", a.text(past).unwrap(), b.text(past).unwrap());
    for device in [&mut a, &mut b] {
        device.put(past, &both);
        device.open();
        assert_eq!(device.done("Medytacja"), ["2026-12-08", "2026-12-09"]);
        assert_eq!(device.done("Bieg"), ["2026-12-07", "2026-12-08"]);
    }

    // A tick taken back, the note or the file first.
    for file_first in [false, true] {
        a.log("Medytacja", "2026-12-09", "done");
        b.receive(DAY, &a);
        b.receive(STORE, &a);
        a.log("Medytacja", "2026-12-09", "clear");
        for path in if file_first {
            [STORE, DAY]
        } else {
            [DAY, STORE]
        } {
            b.receive(path, &a);
        }
        assert_eq!(b.done("Medytacja"), ["2026-12-08"], "{file_first}");
    }

    // Both ticked before a sync: one file wins, the notes of both have everything.
    a.log("Medytacja", "2026-12-06", "done");
    b.log("Bieg", "2026-12-05", "done");
    a.receive(STORE, &b);
    a.receive("journals/2026-12-05.md", &b);
    b.receive("journals/2026-12-06.md", &a);
    assert_eq!(a.habits(), b.habits());
    assert_eq!(a.done("Medytacja"), ["2026-12-06", "2026-12-08"]);
    assert_eq!(a.done("Bieg"), ["2026-12-05", "2026-12-07", "2026-12-08"]);
}

// ---- Renamed -------------------------------------------------------------------------------------

#[test]
fn a_renamed_habit_keeps_its_history() {
    // In the form: the checks in the notes keep the old name.
    let mut device = Device::with(&[("Nawyki.md", DEFINED)]);
    for day in days(7..=9) {
        device.log("Medytacja", &day, "done");
    }
    let id = device.habit("Medytacja").id;
    let name = json!({ "habitId": id, "name": "Medytacja #rano" });
    device.call("habits.update", name);
    let name = json!({ "habitId": id, "name": "Cisza" });
    device.call("habits.update", name);
    device.open();
    assert_eq!(device.done("Cisza"), days(7..=9));
    device.log("Cisza", "2026-12-09", "clear");
    let note = device.text(DAY).unwrap();
    assert_eq!(note, "- [x] Medytacja #nawyk ✅ 2026-12-09\n");

    // By hand in its note: the habit with the old name keeps the days.
    let mut device = Device::with(&[("Nawyki.md", DEFINED)]);
    device.log("Medytacja", "2026-12-09", "done");
    device.put("Nawyki.md", &DEFINED.replace("Medytacja", "Medytacja rano"));
    device.open();
    assert_eq!(device.done("Medytacja"), ["2026-12-09"]);
    device.log("Medytacja rano", "2026-12-08", "done");
    assert_eq!(device.done("Medytacja"), ["2026-12-09"]);
}

#[test]
fn a_new_or_renamed_habit_shows_the_checks_its_name_has_at_once() {
    let mut device = Device::with(&[
        (DAY, "- [x] Łyżwy #nawyk\n"),
        ("journals/2026-12-08.md", "- [-] Narty #nawyk\n"),
    ]);
    let new = json!({ "name": "łyżwy", "scheduleKind": "daily" });
    let made = device.call("habits.create", new)["habit"].clone();
    assert_eq!(made["completedDates"], json!(["2026-12-09"]));
    let renamed = json!({ "habitId": made["id"], "name": "Narty" });
    let renamed = device.call("habits.update", renamed)["habit"].clone();
    assert_eq!(renamed["skippedDates"], json!(["2026-12-08"]));
    assert_eq!(renamed["completedDates"], json!(["2026-12-09"]));
    assert_eq!(renamed, json!(device.habit("Narty")));
}

// ---- Failures, and the editor beside the view ----------------------------------------------------

#[test]
fn a_day_is_set_in_both_files_or_in_neither() {
    let note = "- [ ] Medytacja #nawyk\n";
    // `.brulion/habits.json` cannot be written.
    let mut device = Device::with(&[("Nawyki.md", DEFINED), (DAY, note)]);
    device.shell.drain_events();
    device
        .fs
        .refuse_replaces(Some("habits.json"), 100, false, "dysk pełny", None);
    device
        .try_log("Medytacja", "2026-12-09", "done")
        .unwrap_err();
    assert_eq!(device.text(STORE), None);
    assert_eq!(device.text(DAY).unwrap(), note);
    assert!(!device.habit("Medytacja").completed_today);
    assert_eq!(device.shell.drain_events(), []);

    // The note cannot be written: a file that was not there is not there.
    let mut device = Device::with(&[("Nawyki.md", DEFINED), (DAY, note)]);
    let name = Some("2026-12-09.md");
    device
        .fs
        .refuse_replaces(name, 100, false, "dysk pełny", None);
    device
        .try_log("Medytacja", "2026-12-09", "done")
        .unwrap_err();
    assert_eq!(device.text(STORE), None);

    // The second of the day's two notes cannot be written.
    let two = "journals/2026_12_09.md";
    let done = "- [x] Medytacja #nawyk ✅ 2026-12-08\r\n";
    let mut device = Device::with(&[("Nawyki.md", DEFINED), (DAY, done), (two, done)]);
    device.log("Bieg", "2026-12-07", "done");
    let store = device.text(STORE);
    let name = Some("2026_12_09.md");
    device
        .fs
        .refuse_replaces(name, 100, false, "dysk pełny", None);
    device
        .try_log("Medytacja", "2026-12-09", "clear")
        .unwrap_err();
    device.fs.refuse_replaces(None, 0, false, "", None);
    assert_eq!(device.text(DAY).unwrap(), done);
    assert_eq!(device.text(two).unwrap(), done);
    assert_eq!(device.text(STORE), store);
    assert!(device.habit("Medytacja").completed_today);
    assert!(
        !device
            .log("Medytacja", "2026-12-09", "clear")
            .completed_today
    );
}

#[test]
fn a_tick_changes_the_open_note_and_undoing_the_typing_leaves_it() {
    let note = "\u{feff}- dzień\r\n- [ ] Medytacja #nawyk\r\n";
    let mut device = Device::with(&[("Nawyki.md", DEFINED), (DAY, note)]);
    device.call("editor.open", json!({ "pageId": DAY }));
    let command = |device: &mut Device, command: Value| {
        device.call(
            "editor.command",
            json!({ "pageId": DAY, "command": command }),
        )
    };
    let typed = json!({ "type": "updateBlock", "blockId": "line-0", "text": "jaźń" });
    command(&mut device, typed);
    device.shell.drain_events();
    device.try_log("Medytacja", "2026-12-09", "done").unwrap();
    let told = |event: &ShellEvent| matches!(event, ShellEvent::VaultChanged { .. });
    assert!(device.shell.drain_events().iter().any(told));
    let ticked = "- [x] Medytacja #nawyk ✅ 2026-12-09\r\n";
    let after = format!("\u{feff}- jaźń\r\n{ticked}");
    assert_eq!(device.text(DAY).unwrap(), after);
    let blocks = device.call("editor.blocks", json!({ "pageId": DAY }));
    assert!(blocks["source"].as_str().unwrap().ends_with(ticked));
    command(&mut device, json!({ "type": "undo" }));
    assert!(device.text(DAY).unwrap().ends_with(ticked));
    assert!(device.habit("Medytacja").completed_today);

    // The same tick again writes nothing.
    let written = |device: &Device| device.fs.metadata(&format!("/vault/{STORE}"));
    device.fs.advance_ns(3_000_000_000);
    let before = written(&device);
    device.shell.drain_events();
    device.try_log("Medytacja", "2026-12-09", "done").unwrap();
    assert_eq!(device.shell.drain_events(), []);
    assert_eq!(written(&device), before);
}

// ---- Any note ------------------------------------------------------------------------------------

/// Notes put together at random from what a daily note may have, always the same ones: a day set in
/// the view is set there, once, and no other line of the note is touched.
#[test]
fn a_day_of_any_note_can_be_set() {
    const LINES: [&str; 35] = [
        "- a",
        "  - b",
        "\t- ć",
        "- [ ] Inny #nawyk",
        "\t- [x] Inny #habit ✅ 2026-12-09",
        "- [ ] Medytacja #nawyk",
        "  - [x] medytacja #habit",
        "- [-] Medytacja #nawyk ❌ 2026-12-08",
        "- TODO Medytacja #nawyk",
        "- [ ] Medytacja #nawyk 🔁 every day",
        "- [ ] Medytacja 📅 2026-12-10 #nawyk",
        "```",
        "~~~",
        "> [!note] x",
        "> - [ ] Medytacja #nawyk",
        "> - [ ] Inny #nawyk",
        "",
        "  ",
        "# Nagłówek",
        "zwykły tekst",
        "  dalszy tekst",
        "---",
        "%%",
        "$$",
        "1. [ ] Inny #nawyk",
        "* [ ] Inny #nawyk ^id1",
        "<!--",
        "-->",
        "| a | b |",
        "|---|---|",
        "- ",
        "  habit:: codziennie",
        "  :LOGBOOK:",
        "  :END:",
        "    kod",
    ];
    let mut seed: u64 = 0x9E37_79B9_7F4A_7C15;
    let mut below = |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        usize::try_from(seed % n as u64).unwrap()
    };
    // The lines of the person; a tick fills an empty bullet at the end or takes blank lines there.
    let others = |note: &str| {
        let lines = note.trim_start_matches('\u{feff}').split_inclusive('\n');
        let lines = lines.filter(|line| !line.to_lowercase().contains("medytacja"));
        let kept: String = lines.collect();
        let end = |c: char| c.is_whitespace() || c == '-';
        kept.trim_end_matches(end).to_owned()
    };
    let mut device = Device::with(&[("Nawyki.md", DEFINED), (DAY, "x\n")]);
    let id = device.habit("Medytacja").id;
    for _ in 0..500 {
        let crlf = below(2) == 0;
        let mut note = String::from(if below(4) == 0 { "\u{feff}" } else { "" });
        for _ in 0..=below(8) {
            note.push_str(LINES[below(LINES.len())]);
            note.push_str(if crlf { "\r\n" } else { "\n" });
        }
        if below(3) == 0 {
            note.truncate(note.trim_end_matches(['\r', '\n']).len());
        }
        device.call("page.write", json!({ "pageId": DAY, "content": note }));
        let note = device.text(DAY).unwrap();
        device.put(STORE, "{}");
        let state = ["done", "skipped", "clear"][below(3)];
        let set = json!({ "habitId": id, "date": "2026-12-09", "state": state });
        let answer = device.call("habits.log", set.clone());
        let shown = device.habit("Medytacja");
        let after = device.text(DAY).unwrap();
        let what = format!("{state}: {note:?} -> {after:?}");
        assert_eq!(answer["habit"], json!(shown), "{what}");
        assert_eq!(shown.completed_today, state == "done", "{what}");
        assert_eq!(
            !shown.skipped_dates.is_empty(),
            state == "skipped",
            "{what}"
        );
        assert_eq!(others(&after), others(&note), "{what}");
        let bom = |text: &str| text.starts_with('\u{feff}');
        assert_eq!(bom(&after), bom(&note), "{what}");
        device.call("habits.log", set);
        assert_eq!(device.text(DAY).unwrap(), after, "{what}, once more");
    }
}

// ---- Days nobody took back -----------------------------------------------------------------------

#[test]
fn a_day_outlives_its_note_deleted_or_given_another_name_in_the_app() {
    let page = "Zebrane.md";
    // One day ticked in the view, one skipped by hand since: no tick has saved it yet.
    let note = "- [x] Medytacja #nawyk ✅ 2026-12-09\n- [-] Bieg #nawyk\n";
    for (method, params) in [
        ("page.delete", json!({ "pageId": DAY })),
        (
            "pages.bulkAction",
            json!({ "action": "delete", "pageIds": [DAY] }),
        ),
        ("page.rename", json!({ "pageId": DAY, "title": "Dzień" })),
        (
            "page.write",
            json!({ "pageId": DAY, "title": "Dzień", "content": note }),
        ),
        (
            "page.move",
            json!({ "pageId": DAY, "folderId": "Archiwum" }),
        ),
        (
            "page.merge",
            json!({ "sourcePageId": DAY, "targetPageId": page }),
        ),
    ] {
        let mut device = Device::with(&[("Nawyki.md", DEFINED), (page, "- a\n")]);
        device.log("Medytacja", "2026-12-09", "done");
        device.put(DAY, note);
        device.open();
        device.call(method, params);
        assert_eq!(device.text(DAY), None, "{method}");
        assert_eq!(device.done("Medytacja"), ["2026-12-09"], "{method}");

        // The day gets a new note: a plain one, and one of the journal template.
        for text in ["- wpis\n", "- [ ] Medytacja #nawyk\n"] {
            device.put(DAY, text);
            device.open();
            assert_eq!(device.done("Medytacja"), ["2026-12-09"], "{method} {text}");
        }
        assert_eq!(device.habit("Bieg").skipped_dates.len(), 1, "{method}");
        device.log("Medytacja", "2026-12-09", "clear");
    }
}

#[test]
fn a_day_outlives_one_of_its_two_notes() {
    let two = "journals/2026_12_09.md";
    let notes = [
        ("Nawyki.md", DEFINED),
        (DAY, "- [x] Medytacja #nawyk\n"),
        (two, "- wpis\n"),
    ];
    let mut device = Device::with(&notes);
    device.call("page.delete", json!({ "pageId": DAY }));
    device.open();
    assert_eq!(device.done("Medytacja"), ["2026-12-09"]);

    // The check taken out of the one that is left takes no day that was ticked in the other.
    device.put(two, "- [x] Medytacja #nawyk\n");
    device.open();
    device.put(two, "- wpis\n");
    device.open();
    assert_eq!(device.done("Medytacja"), ["2026-12-09"]);

    // A rename that is refused takes nothing over: the note still says what the day is.
    let mut device = Device::with(&[("journals/Dzień.md", "- a\n"), notes[0], notes[1]]);
    device.log("Bieg", "2026-12-08", "done");
    let store = device.text(STORE);
    let name = json!({ "pageId": DAY, "title": "Dzień" });
    device.shell.handle_rpc("page.rename", name).unwrap_err();
    assert_eq!(device.text(STORE), store);
}

#[test]
fn a_check_taken_back_by_hand_does_not_return_when_its_note_is_deleted() {
    for text in ["- [ ] Medytacja #nawyk\n", "- wpis\n"] {
        for (method, params) in [
            ("page.delete", json!({ "pageId": DAY })),
            ("page.rename", json!({ "pageId": DAY, "title": "Dzień" })),
        ] {
            let mut device = Device::with(&[("Nawyki.md", DEFINED)]);
            device.log("Medytacja", "2026-12-09", "done");
            // No tick has saved the file since.
            device.put(DAY, text);
            device.open();
            device.call(method, params);
            let done = device.done("Medytacja");
            assert_eq!(done, Vec::<String>::new(), "{method} {text}");
        }
    }
}

#[test]
fn days_whose_notes_are_deleted_at_once_are_written_once() {
    let mut device = Device::with(&[("Nawyki.md", DEFINED), ("Lista.md", "- a\n")]);
    let mut paths = vec!["Lista.md".to_string(), "Nie ma.md".to_string()];
    for day in days(1..=8) {
        let path = format!("journals/{day}.md");
        device.put(&path, "- [x] Medytacja #nawyk\n- wpis\n");
        paths.push(path);
    }
    device.put(DAY, "- wpis\n");
    device.open();
    // Counts how often the file is written, and refuses nothing.
    let count = |device: &Device| {
        let file = Some("habits.json");
        device.fs.refuse_replaces(file, 0, false, "", None);
    };
    count(&device);
    let delete = json!({ "action": "delete", "pageIds": paths });
    let answer = device.call("pages.bulkAction", delete);
    assert_eq!(answer["affected"], json!(10));
    assert_eq!(device.fs.replace_calls(), 1);
    assert!(paths.iter().all(|path| device.text(path).is_none()));
    assert_eq!(device.done("Medytacja"), days(1..=8));
    device.put("journals/2026-12-08.md", "- wpis\n");
    device.open();
    assert_eq!(device.done("Medytacja"), days(1..=8));

    // A day without a tick has nothing for the file: the other notes are not read for it.
    for page in 0..20 {
        device.put(&format!("Strona {page}.md"), "- a\n");
    }
    device.open();
    count(&device);
    let reads = device.fs.reads();
    device.call("page.delete", json!({ "pageId": DAY }));
    assert_eq!(device.fs.replace_calls(), 0);
    assert!(device.fs.reads() - reads < 20, "every note was read");
}

#[test]
fn a_day_outlives_its_encrypted_note() {
    let encrypted = "journals/2026-12-09.mdenc";
    let title = json!({ "pageId": encrypted, "title": "Sekret" });
    let mut written = title.clone();
    written["content"] = json!("- tajne\n");
    for (method, params) in [
        ("page.delete", json!({ "pageId": encrypted })),
        ("page.rename", title),
        ("page.write", written),
    ] {
        // The day has a plain note, too, which says nothing of what was ticked in the other.
        let note = "- [x] Medytacja #nawyk\n";
        let two = "journals/2026_12_09.md";
        let mut device = Device::with(&[("Nawyki.md", DEFINED), (DAY, note), (two, "- a\n")]);
        let password = "zażółć-gęślą-12";
        let encrypt = json!({ "pageId": DAY, "password": password });
        device.call("encryption.encryptNote", encrypt);
        let unlock = json!({ "pageId": encrypted, "password": password });
        device.call("encryption.unlockNote", unlock);
        device.call(method, params);
        assert_eq!(device.text(encrypted), None, "{method}");
        device.open();
        assert_eq!(device.done("Medytacja"), ["2026-12-09"], "{method}");
        device.log("Bieg", "2026-12-09", "done");
        assert_eq!(device.done("Medytacja"), ["2026-12-09"], "{method}");
    }
}

#[test]
fn a_skipped_check_takes_no_day_that_is_done_in_the_file() {
    let skipped = "- [-] Medytacja #nawyk\n";
    // A device with 0.53.0 ticks the day over the skip: it writes the file alone.
    let mut device = Device::with(&[("Nawyki.md", DEFINED), (DAY, skipped)]);
    device.log("Bieg", "2026-12-08", "done");
    device.saved_by_0_53_0(|store| {
        let habits = store["habits"].as_array_mut().unwrap();
        let habit = habits.iter_mut().find(|h| h["name"] == "Medytacja");
        let habit = habit.unwrap();
        habit["skippedDates"] = json!([]);
        habit["completedDates"] = json!(["2026-12-09"]);
    });
    device.open();
    assert_eq!(device.done("Medytacja"), ["2026-12-09"]);
    device.log("Bieg", "2026-12-07", "done");
    assert_eq!(device.done("Medytacja"), ["2026-12-09"]);
    device.log("Medytacja", "2026-12-09", "skipped");

    // Ticked while the note is encrypted, and the note decrypted.
    let mut device = Device::with(&[("Nawyki.md", DEFINED), (DAY, skipped)]);
    let password = "zażółć-gęślą-12";
    let params = json!({ "pageId": DAY, "password": password });
    device.call("encryption.encryptNote", params);
    device.log("Medytacja", "2026-12-09", "done");
    let params = json!({ "pageId": "journals/2026-12-09.mdenc", "password": password });
    device.call("encryption.decryptNotePermanently", params);
    device.open();
    assert_eq!(device.done("Medytacja"), ["2026-12-09"]);

    // Done in the encrypted one of the day's two notes, skipped in the other.
    let two = "journals/2026_12_09.md";
    let mut device = Device::with(&[("Nawyki.md", DEFINED), (DAY, "- [x] Medytacja #nawyk\n")]);
    let params = json!({ "pageId": DAY, "password": password });
    device.call("encryption.encryptNote", params);
    device.put(two, skipped);
    device.open();
    assert_eq!(device.done("Medytacja"), ["2026-12-09"]);
}

#[test]
fn encrypting_a_note_puts_no_more_of_it_into_the_file_than_the_day() {
    let note = "- [x] Medytacja #nawyk\n- Terapia u dr Nowak\n  habit:: co 3 dni\n  \
                start:: 2026-11-02\n- [x] Terapia u dr Nowak #nawyk\n- tajne\n";
    let mut device = Device::with(&[("Nawyki.md", DEFINED), (DAY, note)]);
    let encrypt = json!({ "pageId": DAY, "password": "zażółć-gęślą-12" });
    device.call("encryption.encryptNote", encrypt.clone());
    let store = device.text(STORE).unwrap();
    for secret in ["Terapia", "co 3 dni", "2026-11-02", "tajne"] {
        assert!(!store.contains(secret), "{secret} in {store}");
    }
    assert_eq!(device.done("Medytacja"), ["2026-12-09"]);

    // A tick taken out by hand does not come back with the encryption.
    let mut device = Device::with(&[("Nawyki.md", DEFINED)]);
    device.log("Medytacja", "2026-12-09", "done");
    device.put(DAY, "- wpis\n");
    device.open();
    device.call("encryption.encryptNote", encrypt.clone());
    assert_eq!(device.done("Medytacja"), Vec::<String>::new());

    // A note without habits makes no file.
    let mut device = Device::with(&[("Nawyki.md", DEFINED), (DAY, "- wpis\n")]);
    device.call("encryption.encryptNote", encrypt);
    assert_eq!(device.text(STORE), None);
}

#[test]
fn a_tick_in_a_sync_conflict_copy_of_the_day_counts() {
    for copy in [
        "journals/2026-12-09.sync-conflict-20261209-101010-ABCDEFG.md",
        "journals/2026-12-09.conflict-laptop-20261209-101010.md",
    ] {
        let mut device = Device::with(&[("Nawyki.md", DEFINED)]);
        device.log("Medytacja", "2026-12-09", "done");
        let ticked = device.text(DAY).unwrap();
        // The note of the other device wins, this one's lies beside it.
        device.put(DAY, "- wpis\n");
        device.put(copy, &ticked);
        device.open();
        assert_eq!(device.done("Medytacja"), ["2026-12-09"], "{copy}");

        // A new line goes into the note, never into the copy.
        device.log("Bieg", "2026-12-09", "done");
        assert_eq!(device.text(copy).unwrap(), ticked);
        assert_eq!(
            device.text(DAY).unwrap(),
            "- wpis\n- [x] Bieg #nawyk ✅ 2026-12-09\n"
        );
        assert_eq!(device.done("Medytacja"), ["2026-12-09"], "{copy}");
        device.log("Medytacja", "2026-12-09", "clear");
        device.log("Medytacja", "2026-12-09", "done");
        assert_eq!(
            device.text(copy).unwrap(),
            "- [ ] Medytacja #nawyk\n",
            "taken back there"
        );
        assert_eq!(
            device.text(DAY).unwrap(),
            "- wpis\n- [x] Bieg #nawyk ✅ 2026-12-09\n- [x] Medytacja #nawyk ✅ 2026-12-09\n"
        );

        // The copy comes before the note, or the note is gone: it says nothing against the file.
        device.fs.remove_file(&format!("/vault/{DAY}"));
        device.open();
        assert_eq!(device.done("Medytacja"), ["2026-12-09"], "{copy}");
    }
}

#[test]
fn a_check_in_a_conflict_copy_alone_makes_no_note_of_the_day() {
    let copy = "journals/2026-12-09.sync-conflict-20261209-101010-ABCDEFG.md";
    let ticked = "- [x] Medytacja #nawyk ✅ 2026-12-09\n";
    for (state, after) in [
        ("done", ticked),
        ("skipped", "- [-] Medytacja #nawyk ❌ 2026-12-09\n"),
        ("clear", "- [ ] Medytacja #nawyk\n"),
    ] {
        let mut device = Device::with(&[("Nawyki.md", DEFINED), (copy, ticked)]);
        device.log("Medytacja", "2026-12-09", state);
        assert_eq!(device.text(copy).unwrap(), after);
        assert_eq!(device.text(DAY), None, "{state}");
    }
    // Another habit's tick has no place there: the day gets its note.
    let mut device = Device::with(&[("Nawyki.md", DEFINED), (copy, ticked)]);
    device.log("Bieg", "2026-12-09", "done");
    assert_eq!(device.text(copy).unwrap(), ticked);
    assert_eq!(
        device.text(DAY).unwrap(),
        "- [x] Bieg #nawyk ✅ 2026-12-09\n"
    );
    assert_eq!(device.done("Medytacja"), ["2026-12-09"]);
}

#[test]
fn a_deleted_or_renamed_habit_leaves_its_checks_to_no_other() {
    let defined = "- Leki #rano\n  habit:: codziennie\n- Leki #wieczór\n  habit:: codziennie\n";
    // The new name of the one or the other; `None`: it is deleted.
    for (habit, other, new_name) in [
        ("Leki #rano", "Leki #wieczór", None),
        ("Leki #rano", "Leki #wieczór", Some("Witaminy")),
        ("Leki #wieczór", "Leki #rano", Some("Leki #noc")),
    ] {
        let mut device = Device::with(&[("Nawyki.md", defined)]);
        for day in days(5..=8) {
            device.log(habit, &day, "done");
        }
        device.log(other, "2026-12-08", "done");
        let id = device.habit(habit).id;
        if let Some(name) = new_name {
            let params = json!({ "habitId": id, "name": name });
            device.call("habits.update", params);
            assert_eq!(device.done(name), days(5..=8));
        } else {
            device.call("habits.delete", json!({ "habitId": id }));
        }
        device.open();
        assert_eq!(device.done(other), ["2026-12-08"], "{habit} {new_name:?}");
        let note = "journals/2026-12-05.md";
        let before = device.text(note);
        device.log(other, "2026-12-05", "clear");
        assert_eq!(device.text(note), before, "{habit} {new_name:?}");
    }

    // The checks without the tag stay the habit's own when it gets one.
    let mut device = Device::with(&[("Nawyki.md", DEFINED)]);
    let id = device.habit("Medytacja").id;
    let name = json!({ "habitId": id, "name": "Medytacja #rano" });
    device.call("habits.update", name);
    device.put(DAY, "- [x] Medytacja #nawyk\n");
    device.open();
    assert_eq!(device.done("Medytacja #rano"), ["2026-12-09"]);
}

#[test]
fn a_new_habit_with_the_tags_of_the_checks_takes_no_day_of_the_one_they_were_of() {
    for new_name in ["Leki #zdrowie", "Woda"] {
        let mut device = Device::with(&[
            ("Nawyki.md", "- Leki\n  habit:: codziennie\n"),
            (DAY, "- [x] Leki #zdrowie #nawyk\n"),
        ]);
        assert_eq!(device.done("Leki"), ["2026-12-09"]);
        let new = json!({ "name": new_name, "scheduleKind": "daily" });
        let made = device.call("habits.create", new)["habit"].clone();
        let name = json!({ "habitId": made["id"], "name": "Leki #zdrowie" });
        device.call("habits.update", name);
        device.open();
        assert_eq!(device.done("Leki"), ["2026-12-09"], "{new_name}");
        assert_eq!(device.done("Leki #zdrowie"), ["2026-12-09"], "{new_name}");
    }
}

// ---- The file of the habits ----------------------------------------------------------------------

/// Every call that changes the file, with the habit `id`: what it answers.
fn try_all_changes(device: &mut Device, id: &str) -> Vec<Result<Value, RpcError>> {
    [
        ("habits.log", json!({ "habitId": id, "state": "done" })),
        ("habits.toggle", json!({ "habitId": id })),
        (
            "habits.create",
            json!({ "name": "Woda", "scheduleKind": "daily" }),
        ),
        ("habits.update", json!({ "habitId": id, "name": "Cisza" })),
        ("habits.delete", json!({ "habitId": id })),
        (
            "encryption.encryptNote",
            json!({ "pageId": "journals/2026-12-08.md", "password": "zażółć-gęślą-12" }),
        ),
    ]
    .into_iter()
    .map(|(method, params)| device.shell.handle_rpc(method, params))
    .collect()
}

#[test]
fn a_file_that_cannot_be_read_is_never_written_over() {
    let whole = of_0_53_0("Medytacja", json!({ "completedDates": days(1..=5) }));
    let damaged = whole[..whole.len() - 20].to_string();
    let too_large = format!("{whole}{}", " ".repeat(4 << 20));
    for text in [damaged, too_large, "[1]".to_string()] {
        let note = "- [x] Medytacja #nawyk\n";
        let (past, plain) = ("journals/2026-12-08.md", "journals/2026-12-07.md");
        let mut device = Device::with(&[
            ("Nawyki.md", DEFINED),
            (past, note),
            (plain, "- [ ] Medytacja #nawyk\n"),
            (STORE, &whole),
        ]);
        let id = device.habit("Medytacja").id;
        device.put(STORE, &text);
        device.open();
        // Shown is no habit, rather than each without its days, and why.
        let summary = device.call("habits.summary", json!({}));
        assert_eq!(summary["habits"], json!([]));
        let why = summary["fileProblem"].as_str().unwrap();
        assert!(why.contains("habits.json"), "{why}");
        for answer in try_all_changes(&mut device, &id) {
            assert_eq!(answer.unwrap_err().code, "store_unreadable");
        }
        assert_eq!(device.text(past).unwrap(), note);
        // A note with no tick can be encrypted, and one with a tick deleted: it is in the trash.
        let encrypt = json!({ "pageId": plain, "password": "zażółć-gęślą-12" });
        device.call("encryption.encryptNote", encrypt);
        assert_eq!(device.text(DAY), None);
        device.call("page.delete", json!({ "pageId": past }));
        assert!(device.text(STORE).unwrap() == text, "the file was changed");
    }
}

#[test]
fn a_file_is_never_made_larger_than_is_read_of_it() {
    const LIMIT: usize = 4 << 20;
    let with_unit = |unit: &str| of_0_53_0("Medytacja", json!({ "unit": unit }));
    let room = LIMIT - with_unit("").len();
    let full = with_unit(&"a".repeat(room));
    assert_eq!(full.len(), LIMIT);
    let mut device = Device::with(&[("Nawyki.md", DEFINED), (STORE, &full)]);
    let refused = device.try_log("Medytacja", "2026-12-09", "done");
    assert_eq!(refused.unwrap_err().code, "store_too_large");
    assert!(device.text(STORE).unwrap() == full, "the file was changed");
    assert_eq!(device.text(DAY), None);
}

#[test]
fn a_write_refused_halfway_leaves_the_file_whole() {
    let store = of_0_53_0("Medytacja", json!({ "completedDates": days(1..=5) }));
    let past = "journals/2026-12-08.md";
    let notes = [("Nawyki.md", DEFINED), (past, "- [x] Medytacja #nawyk\n")];
    let mut device = Device::with(&[notes[0], notes[1], (STORE, &store)]);
    let refuse = Some("habits.json");
    device
        .fs
        .refuse_replaces(refuse, 1000, false, "dysk pełny", None);
    let id = device.habit("Medytacja").id;
    for answer in try_all_changes(&mut device, &id) {
        assert_eq!(answer.unwrap_err().code, "io_error");
    }
    device.fs.refuse_replaces(None, 0, false, "", None);
    assert_eq!(device.text(STORE).unwrap(), store);
    assert_eq!(device.text(DAY), None);
    let mut done = days(1..=5);
    done.push("2026-12-08".to_string());
    assert_eq!(device.done("Medytacja"), done);
}

#[test]
fn what_a_sync_brings_beside_a_change_stays() {
    let changes: [(&str, Value); 3] = [
        (
            "habits.log",
            json!({ "date": "2026-12-07", "state": "done" }),
        ),
        (
            "encryption.encryptNote",
            json!({ "pageId": DAY, "password": "zażółć-gęślą-12" }),
        ),
        ("page.delete", json!({ "pageId": DAY })),
    ];
    for (method, mut params) in changes {
        let mut device = Device::with(&[("Nawyki.md", DEFINED)]);
        device.log("Bieg", "2026-12-08", "done");
        device.put(DAY, "- [x] Medytacja #nawyk\n");
        device.open();
        let id = device.habit("Medytacja").id;
        let brought = json!({ "id": id, "completedDates": days(1..=5) });
        let brought = of_0_53_0("Medytacja", brought);
        params["habitId"] = json!(id);
        // Between the reading of the file and its writing.
        let sync = {
            let fs = device.fs.clone();
            move || {
                fs.write_file(&format!("/vault/{STORE}"), brought.as_bytes(), None);
            }
        };
        let name = Some("habits.json");
        device
            .fs
            .refuse_replaces(name, 1, true, "zajęty", Some(Arc::new(sync)));
        device.call(method, params);
        assert_ne!(
            device.fs.replace_calls(),
            0,
            "{method}: the sync never came"
        );
        device.fs.refuse_replaces(None, 0, false, "", None);
        let mut done = days(1..=5);
        if method == "habits.log" {
            done.push("2026-12-07".to_string());
        }
        done.push("2026-12-09".to_string());
        assert_eq!(device.done("Medytacja"), done, "{method}");
        assert_eq!(device.stored("Medytacja")["completedDates"], json!(done));
    }
}

// ---- Rare cases where journal and .brulion/habits.json differed ---------------------------------

#[test]
fn a_daily_note_renamed_to_another_day_moves_its_ticks_off_the_old_day() {
    let defined = concat!(
        "- Ćwiczenia\n  habit:: codziennie\n",
        "- Żółć\n  habit:: codziennie\n",
        "- Medytacja\n  habit:: codziennie\n",
    );
    let old_day = "journals/2026-12-08.md";
    let old_tick = "- [x] Ćwiczenia #nawyk ✅ 2026-12-08\r\n";

    // Case A: page.rename moves a plain daily note to another day; file-owned ticks on the old
    // day stay intact while the renamed note's own tick moves to the new day only.
    let seed = of_0_53_0("Żółć", json!({ "completedDates": ["2026-12-08"] }));
    let mut device = Device::with(&[("Nawyki.md", defined), (STORE, &seed)]);
    device.log("Ćwiczenia", "2026-12-08", "done");
    device.put(old_day, old_tick);
    device.open();
    assert_eq!(device.done("Ćwiczenia"), ["2026-12-08"]);
    assert_eq!(device.done("Żółć"), ["2026-12-08"]);
    device.call(
        "page.rename",
        json!({ "pageId": old_day, "title": "2026-12-09" }),
    );
    assert_eq!(device.done("Ćwiczenia"), ["2026-12-09"]);
    assert_eq!(device.done("Żółć"), ["2026-12-08"]);
    device.open();
    assert_eq!(device.done("Ćwiczenia"), ["2026-12-09"]);
    assert_eq!(device.done("Żółć"), ["2026-12-08"]);

    // Case B: page.write with a new date title moves the renamed note's tick while leaving ticks
    // from a sibling daily note for the old day untouched.
    let mut device = Device::with(&[("Nawyki.md", defined)]);
    device.log("Ćwiczenia", "2026-12-08", "done");
    device.put(old_day, old_tick);
    device.put("journals/2026_12_08.md", "- [x] Medytacja #nawyk\n");
    device.open();
    device.call(
        "page.write",
        json!({ "pageId": old_day, "title": "2026-12-09", "content": old_tick }),
    );
    assert_eq!(device.done("Ćwiczenia"), ["2026-12-09"]);
    assert_eq!(device.done("Medytacja"), ["2026-12-08"]);
    device.open();
    assert_eq!(device.done("Ćwiczenia"), ["2026-12-09"]);
    assert_eq!(device.done("Medytacja"), ["2026-12-08"]);

    // Case C: renaming to another filename format of the same day keeps the tick journal-owned.
    let mut device = Device::with(&[("Nawyki.md", defined)]);
    device.log("Ćwiczenia", "2026-12-08", "done");
    device.put(old_day, old_tick);
    device.open();
    device.call(
        "page.rename",
        json!({ "pageId": old_day, "title": "2026_12_08" }),
    );
    device.put("journals/2026_12_08.md", "- [ ] Ćwiczenia #nawyk\n");
    device.open();
    assert_eq!(device.done("Ćwiczenia"), Vec::<String>::new());
}

#[test]
fn untagged_checks_follow_a_tagged_habit_unless_the_untagged_habit_was_deleted_or_renamed() {
    // Case A: without a deleted/renamed untagged habit, `- [x] Ćwiczenia #nawyk` counts for
    // `Ćwiczenia #sport` in the view (matching the extension).
    let mut device = Device::with(&[
        ("Nawyki.md", "- Ćwiczenia #sport\n  habit:: codziennie\n"),
        (DAY, "- [x] Ćwiczenia #nawyk\n"),
    ]);
    assert_eq!(device.done("Ćwiczenia"), ["2026-12-09"]);

    // Case B: once an untagged habit `Bieg` was deleted in the view, `- [x] Bieg #nawyk` cannot
    // be told apart from an old check of the deleted habit, so it does not count for `Bieg #sport`.
    let defined = "- Bieg\n  habit:: codziennie\n- Bieg #sport\n  habit:: codziennie\n";
    let mut device = Device::with(&[("Nawyki.md", defined)]);
    device.log("Bieg", "2026-12-08", "done");
    let bieg_id = device.habit("Bieg").id;
    device.call("habits.delete", json!({ "habitId": bieg_id }));
    device.put(DAY, "- [x] Bieg #nawyk\n");
    device.open();
    assert_eq!(device.done("Bieg #sport"), Vec::<String>::new());
}

#[test]
fn habits_toggle_keeps_its_intended_state_when_a_sync_brings_the_same_change() {
    let defined = concat!(
        "- Ćwiczenia\n  habit:: codziennie\n",
        "- Żółć\n  habit:: codziennie\n",
        "- Bieg\n  habit:: codziennie\n",
    );

    // Direction 1: undone -> done; sync brings the same day already done before the write.
    let mut device = Device::with(&[("Nawyki.md", defined)]);
    device.log("Bieg", "2026-12-08", "done");
    let id = device.habit("Ćwiczenia").id;
    let brought = of_0_53_0(
        "Ćwiczenia",
        json!({ "id": id, "completedDates": ["2026-12-05", "2026-12-09"] }),
    );
    let sync = {
        let fs = device.fs.clone();
        move || {
            fs.write_file(&format!("/vault/{STORE}"), brought.as_bytes(), None);
        }
    };
    device
        .fs
        .refuse_replaces(Some("habits.json"), 1, true, "zajęty", Some(Arc::new(sync)));
    device.call(
        "habits.toggle",
        json!({ "habitId": id, "date": "2026-12-09" }),
    );
    assert_ne!(device.fs.replace_calls(), 0, "the sync never came");
    device.fs.refuse_replaces(None, 0, false, "", None);
    assert_eq!(device.done("Ćwiczenia"), ["2026-12-05", "2026-12-09"]);
    assert!(
        device.text(DAY).unwrap().contains("- [x] Ćwiczenia #nawyk"),
        "expected done check in note, got {:?}",
        device.text(DAY)
    );

    // Direction 2: done -> clear; sync brings the same day already cleared before the write.
    let mut device = Device::with(&[("Nawyki.md", defined)]);
    device.log("Żółć", "2026-12-09", "done");
    let id = device.habit("Żółć").id;
    let brought = of_0_53_0(
        "Żółć",
        json!({ "id": id, "completedDates": ["2026-12-04"] }),
    );
    let sync = {
        let fs = device.fs.clone();
        move || {
            fs.write_file(&format!("/vault/{STORE}"), brought.as_bytes(), None);
        }
    };
    device
        .fs
        .refuse_replaces(Some("habits.json"), 1, true, "zajęty", Some(Arc::new(sync)));
    device.call(
        "habits.toggle",
        json!({ "habitId": id, "date": "2026-12-09" }),
    );
    assert_ne!(device.fs.replace_calls(), 0, "the sync never came");
    device.fs.refuse_replaces(None, 0, false, "", None);
    assert_eq!(device.done("Żółć"), ["2026-12-04"]);
    assert!(
        !device.text(DAY).unwrap().contains("[x] Żółć"),
        "expected cleared check in note, got {:?}",
        device.text(DAY)
    );
}

#[test]
fn deleting_a_conflict_copy_keeps_a_tick_only_that_copy_had() {
    let defined = "- Ćwiczenia\n  habit:: codziennie\n- Żółć\n  habit:: codziennie\n";
    let main_note = "- [x] Żółć #nawyk\r\n- [ ] Ćwiczenia #nawyk\r\n";
    let copy_note = "- [x] Ćwiczenia #nawyk ✅ 2026-12-09\r\n- [x] Żółć #nawyk\r\n";

    for (copy, method) in [
        (
            "journals/2026-12-09.sync-conflict-20261209-101010-ABCDEFG.md",
            "page.delete",
        ),
        (
            "journals/2026-12-09.conflict-laptop-20261209-101010.md",
            "pages.bulkAction",
        ),
    ] {
        let mut device =
            Device::with(&[("Nawyki.md", defined), (DAY, main_note), (copy, copy_note)]);
        assert_eq!(device.text(STORE), None);
        let params = if method == "page.delete" {
            json!({ "pageId": copy })
        } else {
            json!({ "action": "delete", "pageIds": [copy] })
        };
        device.call(method, params);
        assert_eq!(device.text(copy), None, "{copy} {method}");
        assert_eq!(device.done("Ćwiczenia"), ["2026-12-09"], "{copy} {method}");
        device.open();
        assert_eq!(device.done("Ćwiczenia"), ["2026-12-09"], "{copy} {method}");

        // Żółć remained in the main note, so opening it by hand there still clears Żółć while
        // keeping Ćwiczenia (which only the deleted conflict copy had).
        device.put(DAY, "- [ ] Żółć #nawyk\r\n- [ ] Ćwiczenia #nawyk\r\n");
        device.open();
        assert_eq!(device.done("Żółć"), Vec::<String>::new(), "{copy} {method}");
        assert_eq!(device.done("Ćwiczenia"), ["2026-12-09"], "{copy} {method}");
    }

    // A conflict copy with only open checks writes no `.brulion/habits.json`.
    let copy = "journals/2026-12-09.sync-conflict-20261209-101010-ABCDEFG.md";
    let mut device = Device::with(&[
        ("Nawyki.md", defined),
        (DAY, "- wpis\n"),
        (copy, "- [ ] Ćwiczenia #nawyk\n"),
    ]);
    device.call("page.delete", json!({ "pageId": copy }));
    assert_eq!(device.text(STORE), None);
}

#[test]
fn a_repeating_check_does_not_grow_lines_after_clearing_and_ticking_again() {
    let defined = concat!(
        "- Ćwiczenia\n  habit:: codziennie\n",
        "- Żółć\n  habit:: codziennie\n",
        "- Medytacja\n  habit:: codziennie\n",
    );
    for (habit, initial) in [
        ("Ćwiczenia", "- [ ] Ćwiczenia #nawyk 🔁 every day\n"),
        (
            "Żółć",
            "\u{feff}- [ ] Żółć #nawyk 📅 2026-12-09 🔁 co dzień\r\n- inny wpis\r\n",
        ),
        (
            "Medytacja",
            "- TODO Medytacja #nawyk\n  SCHEDULED: <2026-12-09 Wed +1d>\n",
        ),
    ] {
        let mut device = Device::with(&[("Nawyki.md", defined), (DAY, initial)]);
        let initial_lines = initial.lines().count();
        let had_bom = initial.starts_with('\u{feff}');
        let had_crlf = initial.contains("\r\n");
        for cycle in 0..4 {
            device.log(habit, "2026-12-09", "done");
            let after_done = device.text(DAY).unwrap();
            assert_eq!(
                after_done.lines().count(),
                initial_lines,
                "{habit} cycle {cycle} done: {after_done:?}"
            );
            assert_eq!(after_done.starts_with('\u{feff}'), had_bom, "{habit}");
            if had_crlf {
                assert!(after_done.contains("\r\n"), "{habit}: {after_done:?}");
                assert!(
                    after_done.contains("- inny wpis\r\n"),
                    "{habit}: {after_done:?}"
                );
            }
            device.log(habit, "2026-12-09", "clear");
            let after_clear = device.text(DAY).unwrap();
            assert_eq!(
                after_clear.lines().count(),
                initial_lines,
                "{habit} cycle {cycle} clear: {after_clear:?}"
            );
            device.log(habit, "2026-12-09", "done");
            let after_redone = device.text(DAY).unwrap();
            assert_eq!(
                after_redone.lines().count(),
                initial_lines,
                "{habit} cycle {cycle} redone: {after_redone:?}"
            );
        }
    }
}

#[test]
fn looking_at_the_habits_view_does_not_reread_unchanged_conflict_copies() {
    let defined = "- Żółć\n  habit:: codziennie\n";
    let mut device = Device::with(&[("Nawyki.md", defined)]);
    let start = jiff::civil::date(2026, 2, 12);
    let mut target_copy = String::new();
    for i in 0..300_i64 {
        let day = start.checked_add(jiff::Span::new().days(i)).unwrap();
        let copy = format!("journals/{day}.sync-conflict-20261209-101010-ABCDEFG.md");
        if day == jiff::civil::date(2026, 12, 8) {
            device.put(&copy, "- [x] Żółć #nawyk\n");
        } else {
            if day == jiff::civil::date(2026, 12, 7) {
                target_copy = copy.clone();
            }
            device.put(&copy, &format!("- wpis z dnia {day}\n"));
        }
    }
    assert!(!target_copy.is_empty());
    device.open();
    assert_eq!(device.done("Żółć"), ["2026-12-08"]);

    let reads_before = device.fs.reads();
    for _ in 0..5 {
        assert_eq!(device.done("Żółć"), ["2026-12-08"]);
    }
    let reread = device.fs.reads() - reads_before;
    assert!(
        reread <= 10,
        "expected cached conflict copies, but 5 views did {reread} reads"
    );

    // Updating one conflict copy picks up the new tick without re-reading the other 300+.
    device.put(&target_copy, "- [x] Żółć #nawyk\n");
    let reads_before = device.fs.reads();
    assert_eq!(device.done("Żółć"), ["2026-12-07", "2026-12-08"]);
    let reread_after_one = device.fs.reads() - reads_before;
    assert!(
        reread_after_one <= 10,
        "expected only changed conflict copy read, got {reread_after_one} reads"
    );
}

#[test]
fn two_devices_random_sync_converges_without_losing_ticks() {
    let defined = concat!(
        "- Ćwiczenia\n  habit:: codziennie\n",
        "- Żółć\n  habit:: codziennie\n",
        "- Medytacja\n  habit:: codziennie\n",
    );
    let habit_names = ["Ćwiczenia", "Żółć", "Medytacja"];
    let day_list = days(5..=9);
    let mut seq_copy = 0_u64;

    let mut next_copy = |day: &str| {
        seq_copy += 1;
        format!("journals/{day}.sync-conflict-20261209-{seq_copy:06}-ABCDEFG.md")
    };

    for seed in 1_u64..=40 {
        let mut rng = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0xD1B5_4A32_D192_ED03;
        let mut below = |n: usize| {
            rng ^= rng << 13;
            rng ^= rng >> 7;
            rng ^= rng << 17;
            usize::try_from(rng % n as u64).unwrap()
        };

        let notebook = [("Nawyki.md", defined)];
        let (mut a, mut b) = (Device::with(&notebook), Device::with(&notebook));
        let mut all_paths: Vec<String> = Vec::new();
        let mut repeating_day = String::new();
        let mut repeating_initial_lines = 0_usize;

        for _ in 0..25 {
            let pick_a = below(2) == 0;
            let action = below(7);
            let habit = habit_names[below(habit_names.len())];
            let day = day_list[below(day_list.len())].clone();
            let note_path = format!("journals/{day}.md");

            match action {
                0 | 1 => {
                    let state = ["done", "skipped", "clear"][below(3)];
                    let dev = if pick_a { &mut a } else { &mut b };
                    dev.log(habit, &day, state);
                    if dev.text(&note_path).is_some() && !all_paths.contains(&note_path) {
                        all_paths.push(note_path.clone());
                    }
                }
                2 => {
                    let (dev, other_store) = if pick_a {
                        let s = b.text(STORE);
                        (&mut a, s)
                    } else {
                        let s = a.text(STORE);
                        (&mut b, s)
                    };
                    let id = dev.habit(habit).id;
                    if let Some(synced) = other_store
                        && below(2) == 0
                    {
                        let fs = dev.fs.clone();
                        let sync = move || {
                            fs.write_file(&format!("/vault/{STORE}"), synced.as_bytes(), None);
                        };
                        dev.fs.refuse_replaces(
                            Some("habits.json"),
                            1,
                            true,
                            "zajęty",
                            Some(Arc::new(sync)),
                        );
                        let _ = dev
                            .shell
                            .handle_rpc("habits.toggle", json!({ "habitId": id, "date": day }));
                        dev.fs.refuse_replaces(None, 0, false, "", None);
                    } else {
                        dev.call("habits.toggle", json!({ "habitId": id, "date": day }));
                    }
                    if dev.text(&note_path).is_some() && !all_paths.contains(&note_path) {
                        all_paths.push(note_path.clone());
                    }
                }
                3 => {
                    // Seed or exercise a repeating check in a daily note and assert no line growth.
                    let dev = if pick_a { &mut a } else { &mut b };
                    if repeating_day.is_empty() {
                        repeating_day = day.clone();
                        let line = format!("- [ ] {habit} #nawyk 🔁 every day\n");
                        repeating_initial_lines = line.lines().count();
                        dev.put(&note_path, &line);
                        dev.open();
                        if !all_paths.contains(&note_path) {
                            all_paths.push(note_path.clone());
                        }
                    } else {
                        let rep_path = format!("journals/{repeating_day}.md");
                        if let Some(text) = dev.text(&rep_path) {
                            assert!(
                                text.lines().count() <= repeating_initial_lines + 4,
                                "seed {seed}: repeating note grew: {text:?}"
                            );
                        }
                    }
                }
                4 => {
                    // Rename a daily note to an empty day if present.
                    let to_day = day_list[below(day_list.len())].clone();
                    let to_path = format!("journals/{to_day}.md");
                    let dev = if pick_a { &mut a } else { &mut b };
                    if day != to_day
                        && dev.text(&note_path).is_some()
                        && dev.text(&to_path).is_none()
                    {
                        dev.call(
                            "page.rename",
                            json!({ "pageId": note_path, "title": to_day }),
                        );
                        if !all_paths.contains(&to_path) {
                            all_paths.push(to_path);
                        }
                    }
                }
                5 => {
                    // Sync one daily note (creating a conflict copy if both changed it differently).
                    let (src, dst) = if pick_a { (&a, &mut b) } else { (&b, &mut a) };
                    if let Some(src_text) = src.text(&note_path) {
                        match dst.text(&note_path) {
                            Some(dst_text) if dst_text != src_text => {
                                let copy = next_copy(&day);
                                dst.put(&copy, &src_text);
                                dst.open();
                                all_paths.push(copy);
                            }
                            None => {
                                dst.put(&note_path, &src_text);
                                dst.open();
                                if !all_paths.contains(&note_path) {
                                    all_paths.push(note_path.clone());
                                }
                            }
                            Some(_) => {}
                        }
                    }
                }
                _ => {
                    // Delete a conflict copy in the app if any exists on this device.
                    let dev = if pick_a { &mut a } else { &mut b };
                    if let Some(copy) = all_paths
                        .iter()
                        .find(|p| p.contains(".sync-conflict-") && dev.text(p).is_some())
                        .cloned()
                    {
                        dev.call("page.delete", json!({ "pageId": copy }));
                    }
                }
            }

            let dev = if pick_a { &mut a } else { &mut b };
            let before_reopen = dev.habits();
            dev.open();
            assert_eq!(before_reopen, dev.habits(), "seed {seed} action {action}");
        }

        // Converge both devices: keep union of every daily note/conflict copy (turning differing
        // main notes into conflict copies on both sides) and share the final store from A so
        // merged notes + store agree strictly.
        for path in &all_paths {
            if path.contains(".sync-conflict-") {
                if let Some(text) = a.text(path).or_else(|| b.text(path)) {
                    a.put(path, &text);
                    b.put(path, &text);
                }
            } else {
                match (a.text(path), b.text(path)) {
                    (Some(ta), Some(tb)) if ta != tb => {
                        let day = path
                            .strip_prefix("journals/")
                            .and_then(|s| s.strip_suffix(".md"))
                            .unwrap();
                        let copy = next_copy(day);
                        a.put(&copy, &tb);
                        b.put(&copy, &tb);
                    }
                    (Some(ta), None) => b.put(path, &ta),
                    (None, Some(tb)) => a.put(path, &tb),
                    _ => {}
                }
            }
        }
        // Align main notes to A's snapshot and ensure both sides also share A's final habits.json.
        for path in &all_paths {
            if !path.contains(".sync-conflict-")
                && let Some(ta) = a.text(path)
            {
                b.put(path, &ta);
            }
        }
        if let Some(sa) = a.text(STORE) {
            b.put(STORE, &sa);
        } else if let Some(sb) = b.text(STORE) {
            a.put(STORE, &sb);
        }
        a.open();
        b.open();
        assert_eq!(a.habits(), b.habits(), "seed {seed}: devices diverged");
    }
}

#[test]
fn cleanup_trash_keeps_note_only_ticks_of_a_daily_conflict_copy() {
    let defined = "- Czytanie książek\n  habit:: codziennie\n- Ćwiczenia\n  habit:: codziennie\n";
    let plain = "journals/2026_12_08.md";
    let copy = "journals/2026_12_08.conflict.laptop.md";
    let mut device = Device::with(&[
        ("Nawyki.md", defined),
        (plain, "- zwykły wpis\n"),
        (
            copy,
            "- [x] Czytanie książek #nawyk\n- [-] Ćwiczenia #nawyk\n",
        ),
    ]);

    let scan = device.call("cleanup.scan", json!({}));
    let offered: Vec<&str> = scan["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|item| item["path"].as_str())
        .collect();
    assert!(
        offered.contains(&copy),
        "conflict copy offered: {offered:?}"
    );
    assert!(
        !offered.contains(&plain),
        "plain daily note must not be offered: {offered:?}"
    );
    // Sanity check: the ticks are visible from the conflict copy before cleanup.trash.
    assert_eq!(device.done("Czytanie książek"), ["2026-12-08"]);
    assert_eq!(device.habit("Ćwiczenia").skipped_dates, ["2026-12-08"]);

    let trashed = device.call("cleanup.trash", json!({ "paths": [copy, plain] }));
    assert_eq!(trashed["trashedPaths"], json!([copy]));
    assert_eq!(trashed["keptPaths"], json!([plain]));
    assert_eq!(device.text(copy), None);
    assert_eq!(device.text(plain).as_deref(), Some("- zwykły wpis\n"));

    assert_eq!(device.done("Czytanie książek"), ["2026-12-08"]);
    assert_eq!(device.habit("Ćwiczenia").skipped_dates, ["2026-12-08"]);
    assert_eq!(
        device.stored("Czytanie książek")["completedDates"],
        json!(["2026-12-08"])
    );
    assert_eq!(
        device.stored("Ćwiczenia")["skippedDates"],
        json!(["2026-12-08"])
    );

    device.open();
    assert_eq!(device.done("Czytanie książek"), ["2026-12-08"]);
    assert_eq!(device.habit("Ćwiczenia").skipped_dates, ["2026-12-08"]);
}

#[test]
fn cleanup_trash_preserves_ticks_across_multiple_daily_conflict_copies_and_an_orphan_note() {
    let defined = "- Czytanie książek\n  habit:: codziennie\n\
                   - Ćwiczenia\n  habit:: codziennie\n\
                   - Medytacja\n  habit:: codziennie\n";
    let copy_a = "journals/2026_12_07.conflict.phone.md";
    let copy_b = "journals/2026-12-08.conflict.laptop.md";
    let orphan = "Luźna notatka.md";
    let mut device = Device::with(&[("Nawyki.md", defined), (orphan, "- tylko notatka\n")]);
    device.log("Medytacja", "2026-12-06", "done");
    // Conflict copies arrive after the last save of `.brulion/habits.json`.
    device.put(copy_a, "- [x] Czytanie książek #nawyk\n");
    device.put(
        copy_b,
        "- [x] Ćwiczenia #nawyk\n- [x] Czytanie książek #nawyk\n",
    );
    device.open();

    device.call("editor.open", json!({ "pageId": orphan }));
    device.shell.drain_events();

    let trashed = device.call(
        "cleanup.trash",
        json!({ "paths": [copy_a, copy_b, orphan] }),
    );
    assert_eq!(trashed["trashedCount"], json!(3));
    assert!(
        device.shell.drain_events().iter().any(|event| matches!(
            event,
            ShellEvent::VaultChanged {
                reason: brulion_app_shell::VaultChangeReason::Pages,
                ..
            }
        )),
        "expected VaultChanged(Pages) after cleanup.trash"
    );
    for path in [copy_a, copy_b, orphan] {
        assert_eq!(device.text(path), None, "{path}");
    }

    assert_eq!(
        device.done("Czytanie książek"),
        ["2026-12-07", "2026-12-08"]
    );
    assert_eq!(device.done("Ćwiczenia"), ["2026-12-08"]);
    assert_eq!(device.done("Medytacja"), ["2026-12-06"]);
    assert_eq!(
        device.stored("Czytanie książek")["completedDates"],
        json!(["2026-12-07", "2026-12-08"])
    );
    assert_eq!(
        device.stored("Ćwiczenia")["completedDates"],
        json!(["2026-12-08"])
    );
    assert_eq!(
        device.stored("Medytacja")["completedDates"],
        json!(["2026-12-06"])
    );

    device.open();
    assert_eq!(
        device.done("Czytanie książek"),
        ["2026-12-07", "2026-12-08"]
    );
    assert_eq!(device.done("Ćwiczenia"), ["2026-12-08"]);
    assert_eq!(device.done("Medytacja"), ["2026-12-06"]);
}

// ---- Remaining shell.rs / workspace_tools.rs paths after #1193 ----------------------------------

#[test]
fn renaming_an_encrypted_daily_note_to_another_mdenc_keeps_days_consistent() {
    let defined = concat!(
        "- Ćwiczenia\n  habit:: codziennie\n",
        "- Czytanie książek\n  habit:: codziennie\n",
        "- Żółty dziennik\n  habit:: codziennie\n",
    );
    let password = "zażółć-gęślą-12";
    let old_plain = "journals/2026-12-08.md";
    let old_enc = "journals/2026-12-08.mdenc";
    let new_enc = "journals/2026-12-09.mdenc";
    let old_tick = "- [x] Ćwiczenia #nawyk ✅ 2026-12-08\r\n";

    // Case A: unlocked .mdenc -> another day's .mdenc via page.rename moves journal-backed ticks
    // off the old day onto the new day while keeping file-owned ticks on the old day.
    let seed = of_0_53_0(
        "Czytanie książek",
        json!({ "completedDates": ["2026-12-08"] }),
    );
    let mut device = Device::with(&[("Nawyki.md", defined), (STORE, &seed)]);
    device.log("Ćwiczenia", "2026-12-08", "done");
    device.put(old_plain, old_tick);
    device.open();
    device.call(
        "encryption.encryptNote",
        json!({ "pageId": old_plain, "password": password }),
    );
    device.call(
        "page.rename",
        json!({ "pageId": old_enc, "title": "2026-12-09" }),
    );
    assert_eq!(device.text(old_enc), None);
    assert!(device.text(new_enc).is_some());
    assert_eq!(device.done("Ćwiczenia"), ["2026-12-09"]);
    assert_eq!(device.done("Czytanie książek"), ["2026-12-08"]);
    assert_eq!(
        device.stored("Ćwiczenia")["completedDates"],
        json!(["2026-12-09"])
    );
    assert_eq!(
        device.stored("Czytanie książek")["completedDates"],
        json!(["2026-12-08"])
    );
    device.open();
    assert_eq!(device.done("Ćwiczenia"), ["2026-12-09"]);
    assert_eq!(device.done("Czytanie książek"), ["2026-12-08"]);
    device.call(
        "encryption.decryptNotePermanently",
        json!({ "pageId": new_enc, "password": password }),
    );
    assert_eq!(device.done("Ćwiczenia"), ["2026-12-09"]);
    assert_eq!(device.done("Czytanie książek"), ["2026-12-08"]);

    // Case B: unlocked .mdenc -> another day's .mdenc via page.write with title preserves ticks
    // from a sibling plain note on the old day.
    let mut device = Device::with(&[("Nawyki.md", defined)]);
    device.log("Ćwiczenia", "2026-12-08", "done");
    device.put(old_plain, old_tick);
    device.put("journals/2026_12_08.md", "- [x] Żółty dziennik #nawyk\n");
    device.open();
    device.call(
        "encryption.encryptNote",
        json!({ "pageId": old_plain, "password": password }),
    );
    device.call(
        "page.write",
        json!({ "pageId": old_enc, "title": "2026-12-09", "content": old_tick }),
    );
    assert_eq!(device.done("Ćwiczenia"), ["2026-12-09"]);
    assert_eq!(device.done("Żółty dziennik"), ["2026-12-08"]);
    device.open();
    assert_eq!(device.done("Ćwiczenia"), ["2026-12-09"]);
    assert_eq!(device.done("Żółty dziennik"), ["2026-12-08"]);

    // Case C: locked .mdenc -> another day's .mdenc via page.rename moves journal-backed ticks
    // and leaves file-owned ticks on the old day.
    let seed = of_0_53_0(
        "Czytanie książek",
        json!({ "completedDates": ["2026-12-08"] }),
    );
    let mut device = Device::with(&[("Nawyki.md", defined), (STORE, &seed)]);
    device.log("Ćwiczenia", "2026-12-08", "done");
    device.call(
        "encryption.encryptNote",
        json!({ "pageId": old_plain, "password": password }),
    );
    device.call("encryption.lockNote", json!({ "pageId": old_enc }));
    device.call(
        "page.rename",
        json!({ "pageId": old_enc, "title": "2026-12-09" }),
    );
    assert_eq!(device.done("Ćwiczenia"), ["2026-12-09"]);
    assert_eq!(device.done("Czytanie książek"), ["2026-12-08"]);
    device.call(
        "encryption.decryptNotePermanently",
        json!({ "pageId": new_enc, "password": password }),
    );
    assert_eq!(device.done("Ćwiczenia"), ["2026-12-09"]);
    assert_eq!(device.done("Czytanie książek"), ["2026-12-08"]);

    // Case D: renaming to another filename format of the same day keeps journal ownership intact.
    let mut device = Device::with(&[("Nawyki.md", defined)]);
    device.log("Ćwiczenia", "2026-12-08", "done");
    device.call(
        "encryption.encryptNote",
        json!({ "pageId": old_plain, "password": password }),
    );
    device.call(
        "page.rename",
        json!({ "pageId": old_enc, "title": "2026_12_08" }),
    );
    device.call(
        "encryption.decryptNotePermanently",
        json!({ "pageId": "journals/2026_12_08.mdenc", "password": password }),
    );
    device.put("journals/2026_12_08.md", "- [ ] Ćwiczenia #nawyk\n");
    device.open();
    assert_eq!(device.done("Ćwiczenia"), Vec::<String>::new());
    // Saving another habit persists the cleared journal-backed day to `.brulion/habits.json`.
    device.log("Żółty dziennik", "2026-12-09", "done");
    assert_eq!(device.done("Ćwiczenia"), Vec::<String>::new());
    assert_eq!(device.stored("Ćwiczenia")["completedDates"], json!([]));
}

#[test]
fn trash_restore_reconciles_journal_checks_immediately() {
    let defined = concat!(
        "- Ćwiczenia\n  habit:: codziennie\n",
        "- Czytanie książek\n  habit:: codziennie\n",
        "- Żółty dziennik\n  habit:: codziennie\n",
    );
    let note = "journals/2026-12-08.md";

    // Case A: after delete -> trash.restore, opening the check by hand clears it immediately on
    // reload without clicking in the Habits view or saving another tick first.
    let mut device = Device::with(&[("Nawyki.md", defined)]);
    device.log("Ćwiczenia", "2026-12-08", "done");
    device.log("Czytanie książek", "2026-12-08", "done");
    device.call("page.delete", json!({ "pageId": note }));
    assert_eq!(device.text(note), None);
    let trash = device.call("trash.list", json!({}));
    let trash_path = trash["items"][0]["trashPath"].clone();

    device.call("trash.restore", json!({ "trashPath": trash_path }));
    assert!(device.text(note).is_some());
    assert_eq!(device.done("Ćwiczenia"), ["2026-12-08"]);
    assert_eq!(
        device.stored("Ćwiczenia")["journalDates"],
        json!({ "2026-12": "08" }),
        "restored note should regain journal ownership in .brulion/habits.json"
    );

    // Open Ćwiczenia by hand and keep Czytanie książek checked.
    device.put(
        note,
        "- [ ] Ćwiczenia #nawyk\n- [x] Czytanie książek #nawyk\n- Żółty dziennik\n",
    );
    device.open();
    assert_eq!(device.done("Ćwiczenia"), Vec::<String>::new());
    assert_eq!(device.done("Czytanie książek"), ["2026-12-08"]);

    // Case B: a daily note with an open check restored while `.brulion/habits.json` still has a
    // stale journal-backed tick clears both the view and the store immediately on trash.restore.
    let mut device = Device::with(&[("Nawyki.md", defined)]);
    device.log("Czytanie książek", "2026-12-08", "done");
    let stale_store = device.text(STORE).unwrap();
    device.put(note, "- [ ] Czytanie książek #nawyk\n- Żółty dziennik\n");
    device.open();
    device.call("page.delete", json!({ "pageId": note }));
    device.put(STORE, &stale_store);
    let trash = device.call("trash.list", json!({}));
    let trash_path = trash["items"][0]["trashPath"].clone();
    device.call("trash.restore", json!({ "trashPath": trash_path }));
    assert_eq!(device.done("Czytanie książek"), Vec::<String>::new());
    assert_eq!(
        device.stored("Czytanie książek")["completedDates"],
        json!([])
    );
}

#[test]
fn decrypting_a_daily_note_permanently_does_not_resurrect_a_cleared_habit_day() {
    let defined = concat!(
        "- Ćwiczenia\n  habit:: codziennie\n",
        "- Czytanie książek\n  habit:: codziennie\n",
        "- Żółty dziennik\n  habit:: codziennie\n",
    );
    let password = "zażółć-gęślą-12";
    let enc = "journals/2026-12-09.mdenc";
    let initial = concat!(
        "- [x] Ćwiczenia #nawyk\n",
        "- [x] Czytanie książek #nawyk\n",
        "- Żółty dziennik\n",
    );
    let mut device = Device::with(&[("Nawyki.md", defined), (DAY, initial)]);
    device.call(
        "encryption.encryptNote",
        json!({ "pageId": DAY, "password": password }),
    );
    device.call("encryption.lockNote", json!({ "pageId": enc }));
    device.open();
    assert_eq!(device.done("Ćwiczenia"), ["2026-12-09"]);
    assert_eq!(device.done("Czytanie książek"), ["2026-12-09"]);

    // Take Ćwiczenia back while the note is encrypted and locked.
    device.log("Ćwiczenia", "2026-12-09", "clear");
    assert_eq!(device.done("Ćwiczenia"), Vec::<String>::new());
    assert_eq!(device.done("Czytanie książek"), ["2026-12-09"]);

    // Permanently decrypt: Ćwiczenia must stay cleared across view, note on disk, and habits.json.
    let decrypted = device.call(
        "encryption.decryptNotePermanently",
        json!({ "pageId": enc, "password": password }),
    );
    assert_eq!(decrypted["ok"], json!(true));
    assert_eq!(device.text(enc), None);
    let note_text = device.text(DAY).unwrap();
    assert!(
        note_text.contains("- [ ] Ćwiczenia #nawyk"),
        "expected unchecked Ćwiczenia in decrypted note, got: {note_text:?}"
    );
    assert!(
        note_text.contains("- [x] Czytanie książek #nawyk"),
        "expected checked Czytanie książek in decrypted note, got: {note_text:?}"
    );
    assert!(note_text.contains("Żółty dziennik"));
    assert_eq!(
        decrypted["page"]["content"].as_str(),
        Some(note_text.as_str())
    );
    assert_eq!(device.done("Ćwiczenia"), Vec::<String>::new());
    assert_eq!(device.done("Czytanie książek"), ["2026-12-09"]);
    assert_eq!(device.stored("Ćwiczenia")["completedDates"], json!([]));
    assert_eq!(
        device.stored("Czytanie książek")["completedDates"],
        json!(["2026-12-09"])
    );

    // Reloading confirms the cleared day never returns.
    device.open();
    assert_eq!(device.done("Ćwiczenia"), Vec::<String>::new());
    assert_eq!(device.done("Czytanie książek"), ["2026-12-09"]);
}

#[test]
fn resolving_a_sync_conflict_preserves_note_only_habit_ticks() {
    let defined = concat!(
        "- Ćwiczenia\n  habit:: codziennie\n",
        "- Czytanie książek\n  habit:: codziennie\n",
        "- Żółty dziennik\n  habit:: codziennie\n",
    );
    let main_note = "- [x] Żółty dziennik #nawyk\r\n- [ ] Ćwiczenia #nawyk\r\n";
    let copy_note = "- [x] Ćwiczenia #nawyk ✅ 2026-12-09\r\n- [x] Żółty dziennik #nawyk\r\n";
    let copy_a = "journals/2026-12-09.sync-conflict-20261209-101010-ABCDEFG.md";

    // Case A: choice = "local" keeps the tick that only the discarded conflict copy had.
    let mut device = Device::with(&[
        ("Nawyki.md", defined),
        (DAY, main_note),
        (copy_a, copy_note),
    ]);
    assert_eq!(device.text(STORE), None);
    let res = device.call(
        "conflicts.resolve",
        json!({ "conflictId": copy_a, "choice": "local" }),
    );
    assert_eq!(res["resolved"], json!(true));
    assert_eq!(device.text(copy_a), None);
    assert_eq!(device.done("Ćwiczenia"), ["2026-12-09"]);
    assert_eq!(device.done("Żółty dziennik"), ["2026-12-09"]);
    assert_eq!(
        device.stored("Ćwiczenia")["completedDates"],
        json!(["2026-12-09"])
    );
    device.open();
    assert_eq!(device.done("Ćwiczenia"), ["2026-12-09"]);
    assert_eq!(device.done("Żółty dziennik"), ["2026-12-09"]);
    // Opening Żółty dziennik in the surviving main note clears it while keeping Ćwiczenia.
    device.put(
        DAY,
        "- [ ] Żółty dziennik #nawyk\r\n- [ ] Ćwiczenia #nawyk\r\n",
    );
    device.open();
    assert_eq!(device.done("Żółty dziennik"), Vec::<String>::new());
    assert_eq!(device.done("Ćwiczenia"), ["2026-12-09"]);

    // Case B: choice = "merged" omitting the conflict copy's tick still preserves it in habits.json.
    let mut device = Device::with(&[
        ("Nawyki.md", defined),
        (DAY, main_note),
        (copy_a, copy_note),
    ]);
    let merged = "- [x] Czytanie książek #nawyk\n- [ ] Ćwiczenia #nawyk\n";
    let res = device.call(
        "conflicts.resolve",
        json!({ "conflictId": copy_a, "choice": "merged", "mergedContent": merged }),
    );
    assert_eq!(res["resolved"], json!(true));
    assert_eq!(device.done("Czytanie książek"), ["2026-12-09"]);
    assert_eq!(device.done("Ćwiczenia"), ["2026-12-09"]);
    assert_eq!(
        device.stored("Ćwiczenia")["completedDates"],
        json!(["2026-12-09"])
    );
    device.open();
    assert_eq!(device.done("Ćwiczenia"), ["2026-12-09"]);

    // Case C: choice = "both" keeps both notes' ticks in view, note, and store.
    let mut device = Device::with(&[
        ("Nawyki.md", defined),
        (DAY, main_note),
        (copy_a, copy_note),
    ]);
    let res = device.call(
        "conflicts.resolve",
        json!({ "conflictId": copy_a, "choice": "both" }),
    );
    assert_eq!(res["resolved"], json!(true));
    assert_eq!(device.done("Ćwiczenia"), ["2026-12-09"]);
    assert_eq!(device.done("Żółty dziennik"), ["2026-12-09"]);

    // Case D: choice = "remote" keeps the conflict copy's ticks and stays consistent after reload.
    let mut device = Device::with(&[
        ("Nawyki.md", defined),
        (DAY, "- [ ] Ćwiczenia #nawyk\n"),
        (copy_a, copy_note),
    ]);
    let res = device.call(
        "conflicts.resolve",
        json!({ "conflictId": copy_a, "choice": "remote" }),
    );
    assert_eq!(res["resolved"], json!(true));
    assert_eq!(device.done("Ćwiczenia"), ["2026-12-09"]);
    assert_eq!(device.done("Żółty dziennik"), ["2026-12-09"]);
    // After choosing remote, opening Ćwiczenia by hand in the resulting note clears it.
    device.put(
        DAY,
        "- [ ] Ćwiczenia #nawyk\r\n- [x] Żółty dziennik #nawyk\r\n",
    );
    device.open();
    assert_eq!(device.done("Ćwiczenia"), Vec::<String>::new());

    // Case E: choice = "local" on a *.conflict-laptop-* copy preserves a skipped note-only tick.
    let copy_b = "journals/2026-12-09.conflict-laptop-20261209-101010.md";
    let mut device = Device::with(&[
        ("Nawyki.md", defined),
        (DAY, "- Żółty dziennik\n"),
        (copy_b, "- [-] Czytanie książek #nawyk\n"),
    ]);
    let res = device.call(
        "conflicts.resolve",
        json!({ "conflictId": copy_b, "choice": "local" }),
    );
    assert_eq!(res["resolved"], json!(true));
    assert_eq!(
        device.habit("Czytanie książek").skipped_dates,
        ["2026-12-09"]
    );
    assert_eq!(
        device.stored("Czytanie książek")["skippedDates"],
        json!(["2026-12-09"])
    );
}
