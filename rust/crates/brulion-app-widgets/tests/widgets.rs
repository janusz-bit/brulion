//! Port of `tests/app/widgets/tst_widgets.cpp` (15/15 test functions, every `_data()` row from
//! `snapshot-v1.json`, `refile-cases.json`, and `journal-cases.json`, including byte-for-byte
//! golden JSON comparison).

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use brulion_app_planning::host::PlanningHost;
use brulion_app_planning::tasks::{SECTION_KEYS, TaskListModel};
use brulion_app_planning::util::parse_iso_date;
use brulion_app_widgets::{
    CaptureDay, IndexPlanningHost, PageRef, SNAPSHOT_VERSION, SnapshotCaches, SnapshotOptions,
    WidgetActionKind, build_snapshot, capture_days, empty_snapshot, locked_snapshot,
    snapshot_to_json_compact, snapshot_to_json_indented, widget_action_block,
    widget_action_failed_message, widget_action_from_json, widget_action_to_json, widget_actions,
    widget_actions_added_message,
};
use brulion_dates::{DateSpec, Now, UiLocale, weekday_of};
use brulion_index::{Links, VaultIndex};
use brulion_markdown::{Reminder, Task, VaultConfig as DialectConfig};
use brulion_notebook::journals::append_block;
use brulion_qtjson::{Object, Value, parse};
use brulion_vault::{MemFs, Vault, VaultClock, VaultFs};
use jiff::civil::{Date, DateTime, Weekday, date};
use jiff::tz::TimeZone;

fn data_path(name: &str) -> String {
    format!(
        "{}/../../../tests/data/widgets/{name}",
        env!("CARGO_MANIFEST_DIR")
    )
}

fn read_data_bytes(name: &str) -> Vec<u8> {
    let path = data_path(name);
    std::fs::read(&path).unwrap_or_else(|e| panic!("{path}: {e}"))
}

fn read_json(name: &str) -> Object {
    let bytes = read_data_bytes(name);
    let value = parse(&bytes).unwrap_or_else(|e| panic!("{name}: {e}"));
    value
        .as_object()
        .unwrap_or_else(|| panic!("{name}: root is not an object"))
        .clone()
}

fn make_index(files: &[(&str, &str)]) -> Rc<RefCell<VaultIndex>> {
    let mut index = VaultIndex::new(DialectConfig::default());
    index.begin_batch(Links::Now);
    for &(path, content) in files {
        index.update(path, content);
    }
    index.end_batch(Links::Now);
    index.take_changed();
    Rc::new(RefCell::new(index))
}

fn fixture_files() -> &'static [(&'static str, &'static str)] {
    &[
        (
            "journals/2026-10-26.md",
            "- [ ] Zadzwonić do hydraulika 📅 2026-10-26 #dom\n\
             - [x] Zrobione wczoraj ✅ 2026-10-26\n",
        ),
        (
            "journals/2026-10-27.md",
            "# wtorek, 27 października\n\
             \n\
             - [ ] [[Spotkanie z Łucją]] **pilne** #praca 📅 2026-10-27\n\
             - [ ] Kupić żółte jabłka ⏰ 2026-10-27 09:00\n\
             - [ ] Odebrać paczkę ⏳ 2026-10-20\n\
             - [ ] <script>alert(1)</script> & <b>x</b> 📅 2026-10-27\n\
             - przypomnienie bez zadania ⏰ 2026-10-27 18:00\n",
        ),
        (
            "Projekty/Dom.md",
            "# Dom\n\
             \n\
             - [ ] Zapłacić rachunki 📅 2026-10-28 ⏫\n\
             - [ ] Pobudka na pociąg ⏰! 2026-10-28 06:30\n\
             - [ ] Wymienić filtr 📅 2026-11-05\n\
             - [ ] Malowanie 📅 2026-12-15\n\
             - [ ] Bez terminu\n\
             - [ ] Podlać kwiaty 📅 2026-10-27 🔁 every day\n\
             - [/] W trakcie 📅 2026-10-29 18:30\n\
             - [-] Anulowane 📅 2026-10-27\n\
             - [ ] Zły termin 📅 2026-13-45\n",
        ),
    ]
}

fn k_now() -> DateTime {
    date(2026, 10, 27).at(14, 5, 0, 0)
}

fn fixture_options() -> SnapshotOptions {
    let mut o = SnapshotOptions::new(k_now());
    o.week_start = Weekday::Monday;
    o.locale = "pl".to_owned();
    o.vault_id = "brulion-test".to_owned();
    o.vault_name = "Brulion".to_owned();
    o.vault_root = "/storage/emulated/0/Brulion".to_owned();
    o.favorites = vec![
        PageRef {
            path: "Projekty/Dom.md".to_owned(),
            title: "Dom".to_owned(),
        },
        PageRef {
            path: String::new(),
            title: "pusta".to_owned(),
        },
        PageRef {
            path: "Zakupy ąę.md".to_owned(),
            title: "Zakupy ąę".to_owned(),
        },
    ];
    o.recent = vec![PageRef {
        path: "journals/2026-10-27.md".to_owned(),
        title: "2026-10-27".to_owned(),
    }];
    o.capture_days = vec![
        CaptureDay {
            date: date(2026, 10, 27),
            path: "journals/2026-10-27.md".to_owned(),
            exists: true,
            new_text: "# wtorek, 27 października\n\n- ".to_owned(),
        },
        CaptureDay {
            date: date(2026, 10, 28),
            path: "journals/2026-10-28.md".to_owned(),
            exists: false,
            new_text: "# środa, 28 października\n\n- ".to_owned(),
        },
    ];
    o
}

fn planning_host(index: Rc<RefCell<VaultIndex>>) -> Rc<dyn PlanningHost> {
    Rc::new(IndexPlanningHost::new(index, k_now()))
}

fn task_by_text(snapshot: &Object, text: &str) -> Option<Object> {
    let arr = snapshot.value("tasks").as_array()?;
    for v in arr {
        if let Some(obj) = v.as_object()
            && obj.value("text").to_qstring() == text
        {
            return Some(obj.clone());
        }
    }
    None
}

fn parse_spec(text: &str) -> Option<DateSpec> {
    if text.len() < 10 {
        return None;
    }
    let d = parse_iso_date(&text[..10])?;
    let time = if text.len() > 10 {
        brulion_qt::time_from_hh_mm(&text[11..])
            .map(|(h, m)| jiff::civil::time(h as i8, m as i8, 0, 0))
    } else {
        None
    };
    Some(DateSpec { date: d, time })
}

fn reminders_of(array: &[Value]) -> Vec<Reminder> {
    let mut out = Vec::new();
    for v in array {
        let (at, alarm) = if let Some(obj) = v.as_object() {
            (obj.value("at").to_qstring(), obj.value("alarm").to_bool())
        } else {
            (v.to_qstring(), false)
        };
        if let Some(s) = parse_spec(&at) {
            out.push(Reminder {
                at: s,
                alarm,
                recurrence: String::new(),
                text: String::new(),
                line: 0,
            });
        }
    }
    out
}

fn reminder_date(c: &Object, today: Date) -> (Option<Date>, String) {
    if c.contains_key("reminders") {
        let list = c
            .value("reminders")
            .as_array()
            .map(|a| reminders_of(a))
            .unwrap_or_default();
        let next = TaskListModel::next_reminder(&list, today);
        let next_str = next.as_ref().map(|r| r.at.to_string()).unwrap_or_default();
        return (next.map(|r| r.at.date), next_str);
    }
    if let Some(s) = parse_spec(&c.value("reminder").to_qstring()) {
        return (Some(s.date), s.to_string());
    }
    (None, String::new())
}

#[derive(Debug)]
struct TestClock;

impl VaultClock for TestClock {
    fn now_ms(&self) -> i64 {
        1_793_109_900_000
    }
    fn time_zone(&self) -> TimeZone {
        TimeZone::UTC
    }
}

#[test]
fn snapshot_golden() {
    let index = make_index(fixture_files());
    let snapshot = build_snapshot(planning_host(index), &fixture_options());
    let golden_bytes = read_data_bytes("snapshot-v1.json");
    let golden_obj = parse(&golden_bytes)
        .expect("golden parses")
        .as_object()
        .expect("golden object")
        .clone();
    assert_eq!(snapshot, golden_obj);
    // Byte-for-byte match against Qt's QJsonDocument::Indented output (R8).
    let serialized = snapshot_to_json_indented(&snapshot);
    assert_eq!(serialized.as_bytes(), golden_bytes.as_slice());
}

#[test]
fn snapshots_keep_caches() {
    let index = make_index(fixture_files());
    let host = planning_host(index.clone());
    let mut options = fixture_options();
    let caches = SnapshotCaches::create();
    options.caches = Some(caches.clone());

    assert_eq!(
        build_snapshot(host.clone(), &options),
        build_snapshot(host.clone(), &fixture_options())
    );
    assert!(caches.tasks.borrow().last_sync().full);
    assert!(caches.calendar.borrow().last_sync().full);

    {
        let mut idx = index.borrow_mut();
        let old = idx
            .content("journals/2026-10-27.md")
            .expect("existing journal");
        idx.update(
            "journals/2026-10-27.md",
            &format!("{old}\n- [ ] Nowe z widżetu 📅 2026-10-28 ⏰ 2026-10-28 08:00\n"),
        );
    }

    let cached = build_snapshot(host.clone(), &options);
    assert_eq!(cached, build_snapshot(host, &fixture_options()));
    let added = task_by_text(&cached, "Nowe z widżetu").expect("added task");
    assert_eq!(added.value("section").to_qstring(), "tomorrow");

    let task_changed: Vec<String> = caches
        .tasks
        .borrow()
        .last_sync()
        .changed
        .iter()
        .map(ToString::to_string)
        .collect();
    assert_eq!(task_changed, vec!["journals/2026-10-27.md"]);

    let cal_changed: Vec<String> = caches
        .calendar
        .borrow()
        .last_sync()
        .changed
        .iter()
        .map(ToString::to_string)
        .collect();
    assert_eq!(cal_changed, vec!["journals/2026-10-27.md"]);
    assert!(!caches.overdue.borrow().last_sync().full);
}

#[test]
fn snapshot_tasks_rows() {
    let rows: &[(&str, &str, &str)] = &[
        ("yesterday's due", "Zadzwonić do hydraulika #dom", "overdue"),
        (
            "due today, plain text",
            "Spotkanie z Łucją pilne #praca",
            "today",
        ),
        ("reminder today, no date", "Kupić żółte jabłka", "today"),
        (
            "scheduled in the past rolls over",
            "Odebrać paczkę",
            "today",
        ),
        (
            "tags as text, HTML literal",
            "<script>alert(1)</script> & <b>x</b>",
            "today",
        ),
        ("tomorrow", "Zapłacić rachunki", "tomorrow"),
        ("alarm tomorrow", "Pobudka na pociąg", "tomorrow"),
        ("this week, in progress", "W trakcie", "thisWeek"),
        ("within 14 days", "Wymienić filtr", "later"),
        ("recurring", "Podlać kwiaty", "today"),
        ("beyond 14 days", "Malowanie", ""),
        ("no date", "Bez terminu", ""),
        ("malformed date: no date", "Zły termin 📅 2026-13-45", ""),
        ("done", "Zrobione wczoraj", ""),
        ("cancelled", "Anulowane", ""),
        ("a reminder outside tasks", "przypomnienie bez zadania", ""),
    ];
    let index = make_index(fixture_files());
    let snapshot = build_snapshot(planning_host(index), &fixture_options());
    for &(name, text, expected_section) in rows {
        let got = task_by_text(&snapshot, text)
            .map(|t| t.value("section").to_qstring())
            .unwrap_or_default();
        assert_eq!(got, expected_section, "{name}");
    }
}

#[test]
fn snapshot_fields() {
    let index = make_index(fixture_files());
    let host = planning_host(index);
    let snapshot = build_snapshot(host.clone(), &fixture_options());
    assert_eq!(snapshot.value("version").to_int(), 1);
    assert_eq!(snapshot.value("built").to_qstring(), "2026-10-27T14:05");
    assert_eq!(snapshot.value("today").to_qstring(), "2026-10-27");
    assert_eq!(
        snapshot.value("vault").get("root").to_qstring(),
        "/storage/emulated/0/Brulion"
    );

    let apples = task_by_text(&snapshot, "Kupić żółte jabłka").expect("apples");
    assert_eq!(apples.value("reminder").to_qstring(), "2026-10-27 09:00");
    assert_eq!(apples.value("path").to_qstring(), "journals/2026-10-27.md");
    assert_eq!(apples.value("line").to_int(), 3);
    assert_eq!(apples.value("key").to_qstring(), "journals/2026-10-27.md:3");
    assert_eq!(apples.value("page").to_qstring(), "2026-10-27");
    assert!(!apples.value("alarm").to_bool());

    assert!(
        task_by_text(&snapshot, "Pobudka na pociąg")
            .unwrap()
            .value("alarm")
            .to_bool()
    );
    let doing = task_by_text(&snapshot, "W trakcie").unwrap();
    assert_eq!(doing.value("due").to_qstring(), "2026-10-29 18:30");
    assert_eq!(doing.value("status").to_qstring(), "doing");
    assert_eq!(
        task_by_text(&snapshot, "Zapłacić rachunki")
            .unwrap()
            .value("priority")
            .to_int(),
        4
    );
    assert!(
        task_by_text(&snapshot, "Podlać kwiaty")
            .unwrap()
            .value("recurring")
            .to_bool()
    );
    assert_eq!(
        task_by_text(&snapshot, "Odebrać paczkę")
            .unwrap()
            .value("scheduled")
            .to_qstring(),
        "2026-10-20"
    );

    // TasksView's order: sections in SECTION_KEYS order.
    let order: Vec<String> = snapshot
        .value("tasks")
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.get("section").to_qstring())
        .collect();
    let mut sorted = order.clone();
    sorted.sort_by_key(|s| {
        SECTION_KEYS
            .iter()
            .position(|k| k == s)
            .unwrap_or(usize::MAX)
    });
    assert_eq!(order, sorted);

    let counts = snapshot.value("taskCounts").as_object().unwrap();
    assert_eq!(counts.value("overdue").to_int(), 1);
    assert_eq!(counts.value("today").to_int(), 5);
    assert_eq!(counts.value("tomorrow").to_int(), 2);

    // Never HTML of our own.
    let json = snapshot_to_json_compact(&snapshot);
    assert!(!json.contains("<a "));
    assert!(!json.contains("<span"));
    assert!(!json.contains("&amp;"));

    let notes = snapshot.value("notes").as_object().unwrap();
    assert_eq!(notes.value("favorites").as_array().unwrap().len(), 2); // empty path omitted
    assert_eq!(notes.value("recent").as_array().unwrap().len(), 1);

    let capture = snapshot.value("capture").get("days").as_array().unwrap();
    assert_eq!(capture.len(), 2);
    assert_eq!(
        capture[0].get("newText").to_qstring(),
        "# wtorek, 27 października\n\n- "
    );
    assert_eq!(
        capture[1].get("newText").to_qstring(),
        "# środa, 28 października\n\n- "
    );
    assert_eq!(snapshot.value("reminders"), &Value::Bool(true));

    let mut off = fixture_options();
    off.reminders = false;
    assert_eq!(
        build_snapshot(host, &off).value("reminders"),
        &Value::Bool(false)
    );
}

#[test]
fn snapshot_calendar() {
    let index = make_index(fixture_files());
    let snapshot = build_snapshot(planning_host(index), &fixture_options());
    let calendar = snapshot.value("calendar").as_object().unwrap();

    assert_eq!(calendar.value("from").to_qstring(), "2026-10-19");
    assert_eq!(calendar.value("to").to_qstring(), "2026-12-22");
    let days = calendar.value("days").as_object().unwrap();
    assert!(!days.contains_key("2026-10-21"));

    let today = days.value("2026-10-27").as_object().unwrap();
    assert_eq!(
        today.value("journal").to_qstring(),
        "journals/2026-10-27.md"
    );
    let kinds: Vec<String> = today
        .value("kinds")
        .as_array()
        .unwrap()
        .iter()
        .map(Value::to_qstring)
        .collect();
    assert!(kinds.contains(&"journal".to_owned()));
    assert!(kinds.contains(&"due".to_owned()));
    assert!(kinds.contains(&"reminder".to_owned()));

    // Timed entries first, then all-day.
    let items = today.value("items").as_array().unwrap();
    assert!(items.len() >= 4);
    assert_eq!(items[0].get("time").to_qstring(), "09:00");
    assert_eq!(items[0].get("title").to_qstring(), "Kupić żółte jabłka");
    assert!(items[0].get("isTask").to_bool());
    assert_eq!(items[1].get("time").to_qstring(), "18:00");
    assert!(!items[1].get("isTask").to_bool());
    assert_eq!(items[2].get("minutes").to_int(), -1);

    let alarm = days
        .value("2026-10-28")
        .get("items")
        .at(0)
        .as_object()
        .unwrap();
    assert!(alarm.value("alarm").to_bool());
    assert_eq!(alarm.value("variant").to_qstring(), "alarm");

    let closed_seen = items
        .iter()
        .any(|v| v.get("title").to_qstring() == "Anulowane" && v.get("closed").to_bool());
    assert!(closed_seen);

    let later = days.value("2026-11-03").get("items").as_array().unwrap();
    assert!(!later.is_empty());
    assert!(later[0].get("recurring").to_bool());

    let yesterday = days.value("2026-10-26").get("items").as_array().unwrap();
    assert_eq!(yesterday[0].get("variant").to_qstring(), "overdue");
}

#[test]
fn snapshot_limits() {
    let index = make_index(fixture_files());
    let host = planning_host(index);
    let mut options = fixture_options();
    options.max_tasks = 2;
    options.max_pages = 1;
    options.max_day_items = 1;
    let snapshot = build_snapshot(host.clone(), &options);
    assert_eq!(snapshot.value("tasks").as_array().unwrap().len(), 2);
    assert_eq!(snapshot.value("taskCounts").get("today").to_int(), 5); // counts stay full
    assert_eq!(
        snapshot
            .value("notes")
            .get("favorites")
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        snapshot
            .value("calendar")
            .get("days")
            .get("2026-10-27")
            .get("items")
            .as_array()
            .unwrap()
            .len(),
        1
    );

    let mut zero_days = fixture_options();
    zero_days.task_days = 0;
    let snap0 = build_snapshot(host, &zero_days);
    assert!(task_by_text(&snap0, "Zapłacić rachunki").is_none());
    assert!(task_by_text(&snap0, "Zadzwonić do hydraulika #dom").is_some());
}

#[test]
fn snapshot_empty() {
    let index = make_index(&[]);
    let snapshot = build_snapshot(planning_host(index), &fixture_options());
    assert!(snapshot.value("tasks").as_array().unwrap().is_empty());
    assert!(
        snapshot
            .value("calendar")
            .get("days")
            .as_object()
            .unwrap()
            .is_empty()
    );
    assert!(snapshot.value("vault").is_object());

    let none = empty_snapshot(k_now(), "en");
    assert!(none.value("vault").is_null());
    assert_eq!(none.value("version").to_int(), SNAPSHOT_VERSION);
    assert_eq!(none.value("locale").to_qstring(), "en");
    assert_eq!(none.value("today").to_qstring(), "2026-10-27");
    // Unknown language falls back to English.
    assert_eq!(
        empty_snapshot(k_now(), "xx").value("locale").to_qstring(),
        "en"
    );
}

#[test]
fn snapshot_locked() {
    let index = make_index(&[(
        "journals/2026-10-27.md",
        "- [ ] Tajne zadanie 📅 2026-10-27\n",
    )]);
    let mut options = fixture_options();
    options.favorites = vec![PageRef {
        path: "Sejf.md".to_owned(),
        title: "Sejf".to_owned(),
    }];
    let full = build_snapshot(planning_host(index), &options);
    assert!(snapshot_to_json_indented(&full).contains("Tajne zadanie"));

    let locked = locked_snapshot(&full);
    let json = snapshot_to_json_indented(&locked);
    assert!(locked.value("locked").to_bool());
    assert!(!json.contains("Tajne zadanie"));
    assert!(!json.contains("Sejf"));
    assert!(locked.value("tasks").is_undefined());
    assert!(locked.value("notes").is_undefined());
    assert_eq!(locked.value("taskCounts").get("overdue").to_int(), 0);
    assert!(locked.value("vault").get("name").to_qstring().is_empty());
    assert_eq!(locked.value("capture"), full.value("capture"));
    assert_eq!(locked.value("version").to_int(), SNAPSHOT_VERSION);
    assert!(!full.value("locked").to_bool());
}

#[test]
fn capture_days_of_vault() {
    let fs = MemFs::new();
    let root = "/tmp/widgets-vault";
    assert!(fs.mkdir_p(root));
    assert!(fs.write_file(
        &format!("{root}/journals/2026_10_27.md"),
        b"- Logseq\n",
        None,
    ));
    assert!(fs.write_file(
        &format!("{root}/templates/journal.md"),
        b"# {{weekday}}, {{date}}\n\n- ",
        None,
    ));

    let mut vault = Vault::new(
        root,
        "/tmp/widgets-state",
        Arc::new(fs.clone()),
        Arc::new(TestClock),
    );
    vault.open().expect("vault opens");

    let now = Now::floating(k_now());
    let days = capture_days(&mut vault, date(2026, 10, 27), 3, &now, UiLocale::Polish);
    assert_eq!(days.len(), 3);
    assert_eq!(days[0].path, "journals/2026_10_27.md");
    assert!(days[0].exists);
    assert_eq!(days[0].new_text, "# wtorek, 2026-10-27\n\n- ");
    assert_eq!(days[1].path, "journals/2026-10-28.md");
    assert!(!days[1].exists);
    assert_eq!(days[1].new_text, "# środa, 2026-10-28\n\n- ");
    assert_eq!(days[2].date, date(2026, 10, 29));

    let en = capture_days(&mut vault, date(2026, 10, 28), 1, &now, UiLocale::English);
    assert_eq!(en[0].new_text, "# Wednesday, 2026-10-28\n\n- ");
    // Never writes to disk.
    assert!(
        fs.metadata(&format!("{root}/journals/2026-10-28.md"))
            .is_none_or(|m| !m.exists())
    );
}

#[test]
fn refile_cases() {
    let root = read_json("refile-cases.json");
    let cases = root.value("cases").as_array().expect("cases array");
    assert!(cases.len() >= 20);
    for v in cases {
        let c = v.as_object().expect("case object");
        let name = c.value("name").to_qstring();
        let task = Task {
            due: parse_spec(&c.value("due").to_qstring()),
            scheduled: parse_spec(&c.value("scheduled").to_qstring()),
            start: parse_spec(&c.value("start").to_qstring()),
            ..Task::default()
        };
        let today = parse_iso_date(&c.value("today").to_qstring()).expect("today");
        let (reminder, next) = reminder_date(c, today);
        if c.contains_key("next") {
            assert_eq!(next, c.value("next").to_qstring(), "{name}");
        }
        let ws = weekday_of(c.value("weekStart").to_int()).unwrap_or(Weekday::Monday);
        assert_eq!(
            TaskListModel::section_of(&task, today, ws, reminder),
            c.value("section").to_qstring(),
            "{name}"
        );
    }
}

#[test]
fn snapshot_several_reminders() {
    let index = make_index(&[(
        "Ogród.md",
        "- [ ] Podlać storczyki ⏰ 2026-10-27 09:00 ⏰! 2026-10-30 07:15\n\
         - [ ] Przyciąć róże ⏰ 2026-11-25 10:00 ⏰ 2026-10-29 08:00\n",
    )]);
    let snapshot = build_snapshot(planning_host(index), &fixture_options());

    let orchids = task_by_text(&snapshot, "Podlać storczyki").expect("orchids");
    assert_eq!(orchids.value("reminder").to_qstring(), "2026-10-27 09:00");
    assert_eq!(orchids.value("section").to_qstring(), "today");
    let reminders = orchids.value("reminders").as_array().unwrap();
    assert_eq!(reminders.len(), 2);
    assert_eq!(reminders[1].get("at").to_qstring(), "2026-10-30 07:15");
    assert!(reminders[1].get("alarm").to_bool());

    let (next_day, _) = reminder_date(&orchids, date(2026, 10, 28));
    assert_eq!(next_day, Some(date(2026, 10, 30)));
    assert_eq!(
        TaskListModel::section_of(
            &Task::default(),
            date(2026, 10, 28),
            Weekday::Monday,
            next_day
        ),
        "thisWeek"
    );

    // Filed by its next reminder (the 29th, within 14 days), not its first one (beyond).
    let roses = task_by_text(&snapshot, "Przyciąć róże").expect("roses");
    assert_eq!(roses.value("section").to_qstring(), "thisWeek");
    assert_eq!(roses.value("reminder").to_qstring(), "2026-10-29 08:00");
}

#[test]
fn golden_sections_are_section_of() {
    let golden = read_json("snapshot-v1.json");
    let today = parse_iso_date(&golden.value("today").to_qstring()).expect("today");
    let tasks = golden.value("tasks").as_array().expect("tasks");
    assert!(!tasks.is_empty());
    for v in tasks {
        let t = v.as_object().unwrap();
        let task = Task {
            due: parse_spec(&t.value("due").to_qstring()),
            scheduled: parse_spec(&t.value("scheduled").to_qstring()),
            start: parse_spec(&t.value("start").to_qstring()),
            ..Task::default()
        };
        let (rem, _) = reminder_date(t, today);
        assert_eq!(
            TaskListModel::section_of(&task, today, Weekday::Monday, rem),
            t.value("section").to_qstring()
        );
    }
}

#[test]
fn lines_cases() {
    let root = read_json("journal-cases.json");
    let cases = root.value("lines").as_array().expect("lines array");
    assert!(cases.len() >= 20);
    for v in cases {
        let c = v.as_object().unwrap();
        let name = c.value("name").to_qstring();
        let mut action = c.value("action").as_object().unwrap().clone();
        action.insert("id", "case");
        let parsed = widget_action_from_json(&action).unwrap_or_else(|| panic!("{name}: None"));
        assert_eq!(
            widget_action_block(&parsed),
            c.value("line").to_qstring(),
            "{name}"
        );
    }
}

#[test]
fn append_cases() {
    let root = read_json("journal-cases.json");
    let cases = root.value("append").as_array().expect("append array");
    assert!(cases.len() >= 15);
    for v in cases {
        let c = v.as_object().unwrap();
        let name = c.value("name").to_qstring();
        assert_eq!(
            append_block(
                &c.value("content").to_qstring(),
                &c.value("block").to_qstring()
            ),
            c.value("expected").to_qstring(),
            "{name}"
        );
    }
}

#[test]
fn queued_actions() {
    let make_obj = |pairs: &[(&str, Value)]| {
        let mut o = Object::new();
        for (k, v) in pairs {
            o.insert(*k, v.clone());
        }
        Value::Object(o)
    };

    let array = vec![
        make_obj(&[
            ("id", Value::from("a")),
            ("kind", Value::from("task")),
            ("text", Value::from("Kupić ser")),
            ("date", Value::from("2026-10-28")),
            ("time", Value::from("07:15")),
            ("alarm", Value::from(true)),
            ("vault", Value::from("v1")),
        ]),
        make_obj(&[
            ("id", Value::from("a")),
            ("kind", Value::from("task")),
            ("text", Value::from("duplikat")),
        ]),
        make_obj(&[
            ("kind", Value::from("task")),
            ("text", Value::from("bez id")),
        ]),
        make_obj(&[
            ("id", Value::from("c")),
            ("kind", Value::from("zadanie")),
            ("text", Value::from("zły rodzaj")),
        ]),
        Value::from("nie obiekt"),
        make_obj(&[
            ("id", Value::from("d")),
            ("kind", Value::from("note")),
            ("text", Value::from("Myśl")),
        ]),
        make_obj(&[
            ("id", Value::from("e")),
            ("text", Value::from("domyślnie zadanie")),
        ]),
    ];

    let actions = widget_actions(&array);
    assert_eq!(actions.len(), 3);
    assert_eq!(actions[0].id, "a");
    assert_eq!(actions[0].vault, "v1");
    assert_eq!(
        widget_action_block(&actions[0]),
        "- [ ] Kupić ser ⏰! 2026-10-28 07:15"
    );
    assert_eq!(widget_action_block(&actions[1]), "- Myśl");
    assert_eq!(actions[2].kind, WidgetActionKind::Task);

    // Round-trip matches WidgetInbox.kt's JSON unchanged.
    let mut note = Object::new();
    note.insert("id", "n-ż");
    note.insert("kind", "note");
    note.insert("text", "Myśl\ndruga linia");
    note.insert("date", "");
    note.insert("time", "");
    note.insert("alarm", false);
    note.insert("vault", "v1");
    note.insert("added", "2026-10-27T23:58");
    assert_eq!(
        widget_action_to_json(&widget_action_from_json(&note).unwrap()),
        note
    );

    let requeued = widget_action_to_json(&actions[0]);
    assert_eq!(requeued.value("date").to_qstring(), "2026-10-28");
    assert_eq!(requeued.value("time").to_qstring(), "07:15");
    assert!(requeued.value("alarm").to_bool());
    assert_eq!(
        widget_action_block(&widget_action_from_json(&requeued).unwrap()),
        widget_action_block(&actions[0])
    );
    assert!(widget_actions_added_message(3).contains('3'));
    assert!(widget_action_failed_message("Kupić\nser").contains("Kupić ser"));
}
