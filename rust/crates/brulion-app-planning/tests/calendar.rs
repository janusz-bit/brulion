//! `tst_planning_calendar`: CalendarModel — month / week / agenda ranges for both week starts,
//! Polish and English titles, entries per day (journals, due / scheduled / reminders / alarms /
//! done, timed first), overdue tasks, recurring series, a month with a DST change, marks for the
//! date picker, navigation and how the model updates (`dataChanged` instead of resets, only for
//! the days that changed; edits of notes without entries compute nothing; a hidden model only goes
//! stale); kept across random edits, its entries and overdue list equal what `calendar_items()`
//! and a scan of every task give, and a view reading only the signalled days shows the same.

mod common;

use std::cell::RefCell;
use std::rc::Rc;

use brulion_app_planning::calendar::{
    CalendarEntry, CalendarEvent, CalendarModel, CalendarRole, MAX_OVERDUE, OverdueCache,
    all_day_entries, open_entries_first, timed_lanes,
};
use brulion_app_planning::events::ModelEvent;
use brulion_app_planning::eventsource::{EventSource, ExternalEvent};
use brulion_app_planning::fake_host::FakePlanningHost;
use brulion_markdown::{TaskStatus, VaultConfig};
use brulion_reminders::{CalendarCache, CalendarKind, calendar_items};
use common::{Mirror, Rng, host};
use jiff::civil::{Date, Weekday, date, time};

fn new_model(host: &Rc<FakePlanningHost>) -> CalendarModel {
    CalendarModel::new(host.clone())
}

/// A model of `today` with the Monday week start.
fn model_on(host: &Rc<FakePlanningHost>, today: &str) -> CalendarModel {
    let mut m = new_model(host);
    m.set_today(today);
    m.set_week_start(1);
    m
}

fn items_on(m: &CalendarModel, day: &str) -> Vec<CalendarEntry> {
    m.row_for_date(day)
        .map(|r| m.items_of(r).to_vec())
        .unwrap_or_default()
}

fn field(items: &[CalendarEntry], f: impl Fn(&CalendarEntry) -> String) -> Vec<String> {
    items.iter().map(f).collect()
}

fn variants(items: &[CalendarEntry]) -> Vec<String> {
    field(items, |e| e.variant.clone())
}

fn kinds_field(items: &[CalendarEntry]) -> Vec<String> {
    field(items, |e| e.kind.clone())
}

fn titles(items: &[CalendarEntry]) -> Vec<String> {
    field(items, |e| e.title.clone())
}

fn strs(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

fn iso(d: Date) -> String {
    brulion_dates::iso_date(d)
}

/// Applies one change to the index and tells the model (`changed()` at once: delay 0 rebuilds).
fn edit(
    host: &FakePlanningHost,
    m: &mut CalendarModel,
    f: impl FnOnce(&mut brulion_index::VaultIndex),
) {
    if host.edit(f) {
        m.index_changed();
    }
}

fn model_events(events: &[CalendarEvent]) -> Vec<&ModelEvent<CalendarRole>> {
    events
        .iter()
        .filter_map(|e| match e {
            CalendarEvent::Model(m) => Some(m),
            _ => None,
        })
        .collect()
}

fn count_resets(events: &[CalendarEvent]) -> usize {
    model_events(events)
        .iter()
        .filter(|e| matches!(e, ModelEvent::Reset))
        .count()
}

fn changed_rows(events: &[CalendarEvent]) -> Vec<usize> {
    let mut rows = Vec::new();
    for e in model_events(events) {
        if let ModelEvent::Changed { first, last, .. } = e {
            rows.extend(*first..=*last);
        }
    }
    rows
}

fn count_of(events: &[CalendarEvent], wanted: &CalendarEvent) -> usize {
    events.iter().filter(|e| *e == wanted).count()
}

/// The overdue list as the model computed it, "key due".
fn overdue_of(m: &CalendarModel) -> Vec<String> {
    m.overdue()
        .iter()
        .map(|e| format!("{} {}", e.key, e.due))
        .collect()
}

/// The overdue list as the model computed it before it kept a query: open (todo, doing) tasks due
/// before today from `index.tasks()`, stably sorted by the due date, at most `MAX_OVERDUE`.
fn overdue_by_scan(host: &FakePlanningHost, today: Date) -> (Vec<String>, usize) {
    host.read(|index| {
        let mut list: Vec<(brulion_dates::DateSpec, String, usize)> = Vec::new();
        for r in index.tasks().iter() {
            let t = &r.task;
            if matches!(t.status, TaskStatus::Todo | TaskStatus::Doing)
                && let Some(due) = t.due
                && due.date < today
            {
                list.push((due, r.path.to_string(), t.line));
            }
        }
        list.sort_by(|a, b| brulion_dates::compare_date_specs(&a.0, &b.0));
        let count = list.len();
        let out = list
            .iter()
            .take(MAX_OVERDUE)
            .map(|(due, path, line)| format!("overdue:{path}:{line} {due}"))
            .collect();
        (out, count)
    })
    .expect("an index")
}

/// Every day's entries of the model (date: keys).
fn entries_of(m: &CalendarModel) -> Vec<String> {
    (0..m.row_count())
        .map(|r| {
            let row = m.row(r).expect("a row");
            let keys: Vec<String> = row
                .items
                .iter()
                .map(|e| format!("{}={}", e.key, e.title))
                .collect();
            format!("{} {}: {}", row.date, row.journal_path, keys.join(", "))
        })
        .collect()
}

const RANDOM_LINES: [&str; 12] = [
    "- [ ] Zaległe 📅 2026-10-12",
    "- [/] W toku 📅 2026-10-12 18:00",
    "- [ ] Dawno 📅 2026-09-01 ⏰ 2026-10-14 08:00",
    "- [x] Zrobione 📅 2026-10-01 ✅ 2026-10-02",
    "- [-] Anulowane 📅 2026-10-03",
    "- [>] Odłożone 📅 2026-10-04",
    "- [ ] Na jutro ⏳ 2026-10-16 ⏰! 2026-10-16 06:00",
    "- [ ] Cykliczne 🔁 every week 📅 2026-10-08",
    "- Spotkanie ⏰ 2026-10-20 10:30",
    "- [ ] Żółw ((b1)) 📅 2026-10-13",
    "- blok o żółwiu ^b1",
    "- [ ] zepsute 📅 2026-13-45",
];

#[test]
fn month_grid_monday_start() {
    let h = host(&[]);
    let m = model_on(&h, "2026-10-15");
    assert_eq!(m.row_count(), 42);
    assert_eq!(m.range_start(), "2026-09-28"); // Monday before 1 October (a Thursday)
    assert_eq!(m.range_end(), "2026-11-08");
    assert_eq!(m.title(), "Październik 2026");
    assert_eq!(m.anchor_date(), "2026-10-15");
    assert!(m.showing_today());
    let first = m.row(0).unwrap();
    assert!(!first.in_month);
    assert_eq!(first.day_of_week, 1);
    let today = m.row_for_date("2026-10-15").unwrap();
    assert_eq!(today, 17);
    let row = m.row(today).unwrap();
    assert!(row.is_today && row.is_selected && row.in_month);
    assert!(m.row(today - 1).unwrap().is_past);
    assert_eq!(row.label, "czw 15 paź");
    assert_eq!(row.long_label, "czwartek, 15 października");
    assert_eq!(row.week_number, 42);
    assert!(
        m.row(m.row_for_date("2026-10-17").unwrap())
            .unwrap()
            .is_weekend
    );
}

#[test]
fn month_grid_sunday_start() {
    let h = host(&[]);
    let mut m = new_model(&h);
    m.set_today("2026-10-15");
    m.set_week_start(7);
    assert_eq!(m.effective_week_start(), 7);
    assert_eq!(m.range_start(), "2026-09-27");
    assert_eq!(m.row(0).unwrap().day_of_week, 7);
    // JavaScript's Sunday (0) is sanitised too; 0 itself means "the vault's setting".
    m.set_week_start(0);
    assert_eq!(m.effective_week_start(), 1);
}

#[test]
fn week_start_from_vault_config() {
    let config = VaultConfig {
        week_starts_on: Weekday::Sunday,
        ..VaultConfig::default()
    };
    let h = Rc::new(FakePlanningHost::with_config(&[], config));
    let mut m = new_model(&h);
    m.set_today("2026-10-15");
    assert_eq!(m.effective_week_start(), 7);
    assert_eq!(m.range_start(), "2026-09-27");
}

#[test]
fn month_starting_on_week_start() {
    // February 2027 starts on a Monday: the grid starts with that day (no leading week).
    let h = host(&[]);
    let m = model_on(&h, "2027-02-10");
    assert_eq!(m.range_start(), "2027-02-01");
    assert_eq!(m.title(), "Luty 2027");
}

#[test]
fn english_titles() {
    let h = host(&[]);
    let mut m = new_model(&h);
    m.set_locale("en");
    m.set_today("2026-10-15");
    m.set_week_start(1);
    assert_eq!(m.title(), "October 2026");
    m.set_mode("week");
    assert_eq!(m.title(), "October 12–18, 2026");
    m.set_anchor_date("2026-09-30");
    assert_eq!(m.title(), "September 28 – October 4, 2026");
    m.set_anchor_date("2026-12-31");
    assert_eq!(m.title(), "December 28, 2026 – January 3, 2027");
    assert_eq!(m.row(3).unwrap().label, "Thu, Dec 31");
}

#[test]
fn week_mode() {
    let h = host(&[]);
    let mut m = model_on(&h, "2026-10-15");
    m.set_mode("week");
    assert_eq!(m.row_count(), 7);
    assert_eq!(m.range_start(), "2026-10-12");
    assert_eq!(m.range_end(), "2026-10-18");
    assert_eq!(m.title(), "12–18 października 2026");
    assert!(m.row(0).unwrap().in_month);
    m.set_anchor_date("2026-09-30");
    assert_eq!(m.title(), "28 września – 4 października 2026");
    m.set_anchor_date("2026-12-31");
    assert_eq!(m.title(), "28 grudnia 2026 – 3 stycznia 2027");
    m.set_anchor_date("2026-10-15");
    assert_eq!(m.short_title(), "12–18 paź");
    m.set_anchor_date("2026-09-30");
    assert_eq!(m.short_title(), "28 wrz – 4 paź");
    m.set_anchor_date("2026-12-31");
    assert_eq!(m.short_title(), "28 gru – 3 sty 2027");
    m.set_mode("nonsense");
    assert_eq!(m.mode(), "month");
}

#[test]
fn entries_per_day() {
    let h = host(&[
        ("journals/2026-10-15.md", "- Dzisiejszy wpis\n"),
        (
            "Dom.md",
            "- [ ] Zamówić farbę 📅 2026-10-16\n\
             - [ ] Zaległa rata 📅 2026-10-10\n\
             - [x] Odebrać paczkę 📅 2026-10-14 ✅ 2026-10-14\n\
             - [ ] Zerwać panele ⏳ 2026-10-16\n\
             - Spotkanie z ekipą ⏰ 2026-10-16 17:30\n\
             - Pobudka na pociąg ⏰! 2026-10-16 05:45\n\
             - [ ] Zadzwonić do **Ani** [[Kontakty|w sprawie]] remontu 📅 2026-10-16 08:15\n",
        ),
    ]);
    let mut m = model_on(&h, "2026-10-15");

    let today = m.row_for_date("2026-10-15").unwrap();
    let row = m.row(today).unwrap();
    assert!(row.has_journal);
    assert_eq!(row.journal_path, "journals/2026-10-15.md");
    assert_eq!(row.item_count, 0); // journals are not items
    assert!(row.kinds.contains(&"journal".to_owned()));

    // The 16th: timed first by time (alarm 05:45, due 08:15, reminder 17:30), then all-day.
    let items = items_on(&m, "2026-10-16");
    assert_eq!(items.len(), 5);
    assert_eq!(
        field(&items, |e| e.time.clone()),
        strs(&["05:45", "08:15", "17:30", "", ""])
    );
    assert_eq!(
        variants(&items),
        strs(&["alarm", "due", "reminder", "due", "scheduled"])
    );
    let alarm = &items[0];
    assert_eq!(alarm.icon, "alarm-clock");
    assert_eq!(alarm.minutes, 5 * 60 + 45);
    assert!(!alarm.is_task);
    assert_eq!(alarm.page_title, "Dom");
    assert_eq!(alarm.line, 5);
    // Titles are plain text (no Markdown, link display text).
    assert_eq!(items[1].title, "Zadzwonić do Ani w sprawie remontu");
    assert_eq!(
        m.row(m.row_for_date("2026-10-16").unwrap())
            .unwrap()
            .timed_count,
        3
    );

    // Overdue: open task due before today; a done task's due date is "done".
    let tenth = items_on(&m, "2026-10-10");
    assert_eq!(variants(&tenth), strs(&["overdue"]));
    assert!(tenth[0].overdue);
    let fourteenth = items_on(&m, "2026-10-14");
    assert_eq!(variants(&fourteenth), strs(&["done", "done"]));
    assert_eq!(kinds_field(&fourteenth), strs(&["due", "done"]));

    // The month grid's marks: open entries only, the most urgent first, an alarm as a reminder.
    let open_kinds =
        |m: &CalendarModel, date: &str| m.row(m.row_for_date(date).unwrap()).unwrap().open_kinds;
    assert_eq!(
        open_kinds(&m, "2026-10-16"),
        strs(&["reminder", "due", "scheduled"])
    );
    assert_eq!(open_kinds(&m, "2026-10-10"), strs(&["overdue"]));
    assert!(open_kinds(&m, "2026-10-14").is_empty()); // done only
    assert!(open_kinds(&m, "2026-10-15").is_empty()); // a journal only
    assert!(open_kinds(&m, "2026-10-17").is_empty()); // nothing

    assert_eq!(m.overdue_count(), 1);
    let overdue = &m.overdue()[0];
    assert_eq!(overdue.title, "Zaległa rata");
    assert_eq!(overdue.due_label, "sob 10 paź");
    assert_eq!(overdue.line, 1);

    // Week mode hours follow the timed entries.
    m.set_mode("week");
    assert_eq!(m.first_hour(), 5);
    assert_eq!(m.last_hour(), 17);
    assert_eq!(m.item_count(), 7); // the 14th and the 16th are in this week
}

#[test]
fn day_items_and_marks() {
    let h = host(&[
        ("journals/2026-10-15.md", "- wpis ⏰ 2026-10-15 12:00\n"),
        (
            "Dom.md",
            "- [ ] Zamówić farbę 📅 2026-10-15\n- [ ] Stare 📅 2026-10-01\n",
        ),
    ]);
    let mut m = new_model(&h);
    m.set_today("2026-10-15");
    let day = m.day_items("2026-10-15");
    assert_eq!(kinds_field(&day), strs(&["journal", "reminder", "due"]));
    assert_eq!(day[0].path, "journals/2026-10-15.md");
    // Any day, also outside the range.
    assert_eq!(m.day_items("2027-01-01").len(), 0);
    assert_eq!(m.day_items("bogus").len(), 0);
    // The day panel's lists: no journal, open entries before closed ones (a stable partition).
    assert!(m.day_has_journal("2026-10-15"));
    assert!(!m.day_has_journal("2026-10-01"));
    assert!(!m.day_has_journal("bogus"));
    assert_eq!(
        kinds_field(&m.day_entries("2026-10-15")),
        strs(&["reminder", "due"])
    );
    assert_eq!(m.day_entries("bogus").len(), 0);

    let marks = m.marks("2026-10-01", "2026-10-31");
    let mut kinds = marks["2026-10-15"].clone();
    kinds.sort();
    assert_eq!(kinds, strs(&["due", "journal", "reminder"]));
    assert_eq!(marks["2026-10-01"], strs(&["overdue"]));
    assert!(m.marks("2026-10-31", "2026-10-01").is_empty());
}

// A task's reminder on a day the task has a date: one entry, the task's, at the reminder's time
// with its bell (UX benchmark round 8: two chips on one day).
#[test]
fn task_reminder_same_day() {
    // (name, note, day, entries "variant time withReminder alarm", the day's marks sorted)
    type Row<'a> = (&'a str, &'a str, &'a str, &'a [&'a str], &'a [&'a str]);
    let rows: [Row; 11] = [
        (
            "same day",
            "- [ ] Odebrać listwy ze sklepu 📅 2026-10-16 ⏰ 2026-10-16 16:00\n",
            "2026-10-16",
            &["due 16:00 1 0"],
            &["due", "reminder"],
        ),
        (
            "same day, alarm, scheduled",
            "- [ ] Zerwać panele ⏳ 2026-10-16 ⏰! 2026-10-16 06:00\n",
            "2026-10-16",
            &["scheduled 06:00 1 1"],
            &["alarm", "scheduled"],
        ),
        (
            "same day and time as the date",
            "- [ ] Wizyta u żółwia 📅 2026-10-16 09:00 ⏰ 2026-10-16 09:00\n",
            "2026-10-16",
            &["due 09:00 1 0"],
            &["due", "reminder"],
        ),
        (
            "another time than the date's",
            "- [ ] Wizyta u żółwia 📅 2026-10-16 09:00 ⏰ 2026-10-16 08:00\n",
            "2026-10-16",
            &["reminder 08:00 0 0", "due 09:00 0 0"],
            &["due", "reminder"],
        ),
        (
            "bare bullet under the task",
            "- [ ] Kupić łódź 📅 2026-10-16\n  - ⏰ 2026-10-16 07:30\n",
            "2026-10-16",
            &["due 07:30 1 0"],
            &["due", "reminder"],
        ),
        (
            "reminder the day before: its own day",
            "- [ ] Zapłacić ratę 📅 2026-10-16 ⏰ 2026-10-15 18:00\n",
            "2026-10-16",
            &["due  0 0"],
            &["due"],
        ),
        (
            "reminder the day before: the 15th",
            "- [ ] Zapłacić ratę 📅 2026-10-16 ⏰ 2026-10-15 18:00\n",
            "2026-10-15",
            &["reminder 18:00 0 0"],
            &["reminder"],
        ),
        (
            "reminder without a date",
            "- [ ] Zadzwonić do mamy ⏰ 2026-10-16 12:00\n",
            "2026-10-16",
            &["reminder 12:00 0 0"],
            &["reminder"],
        ),
        (
            "not a task",
            "- Spotkanie z ekipą 📅 2026-10-16 ⏰ 2026-10-16 17:30\n",
            "2026-10-16",
            &["reminder 17:30 0 0"],
            &["reminder"],
        ),
        (
            "another task's reminder",
            "- [ ] Pierwsze 📅 2026-10-16\n- [ ] Drugie ⏰ 2026-10-16 10:00\n",
            "2026-10-16",
            &["reminder 10:00 0 0", "due  0 0"],
            &["due", "reminder"],
        ),
        (
            "done task",
            "- [x] Odebrane 📅 2026-10-16 ⏰ 2026-10-16 16:00\n",
            "2026-10-16",
            &["done 16:00 1 0"],
            &["done"],
        ),
    ];
    let described = |items: &[CalendarEntry]| -> Vec<String> {
        items
            .iter()
            .map(|e| {
                format!(
                    "{} {} {} {}",
                    e.variant,
                    e.time,
                    i32::from(e.with_reminder),
                    i32::from(e.alarm)
                )
            })
            .collect()
    };
    for (name, note, day, entries, kinds) in rows {
        let h = host(&[("Dom.md", note)]);
        let mut m = new_model(&h);
        m.set_today("2026-10-14");
        m.set_anchor_date("2026-10-15");
        let items = items_on(&m, day);
        assert_eq!(described(&items), strs(entries), "{name}");
        // The week grid's timed entries and the day panel's lists agree.
        assert_eq!(described(&m.day_items(day)), strs(entries), "{name}");
        let row = m.row(m.row_for_date(day).unwrap()).unwrap();
        assert_eq!(row.item_count, entries.len(), "{name}");
        let mut marks = row.kinds.clone();
        marks.sort();
        assert_eq!(marks, strs(kinds), "{name}");
        for e in &items {
            if !e.with_reminder {
                continue;
            }
            assert!(e.is_task, "{name}");
            assert!(!e.all_day, "{name}");
            assert!(e.reminder_spec.starts_with(day), "{name}");
            assert!(!e.title.is_empty(), "{name}");
        }
        // Coming up (from the day before): the same entries of the day.
        let before =
            brulion_dates::add_days(brulion_dates::parse_iso_date(day).unwrap(), -1).unwrap();
        let mut upcoming = m.upcoming_entries(&iso(before), 10);
        upcoming.retain(|e| e.date == day);
        let open: Vec<&str> = entries
            .iter()
            .copied()
            .filter(|e| !e.starts_with("done"))
            .collect();
        assert_eq!(described(&upcoming), strs(&open), "{name}");
    }
}

// ---- The grids' lists (pure functions) --------------------------------------------------------

fn entry(title: &str, minutes: i32, closed: bool) -> CalendarEntry {
    CalendarEntry {
        title: title.to_owned(),
        minutes,
        closed,
        ..CalendarEntry::default()
    }
}

#[test]
fn grid_lists() {
    let items = vec![
        entry("Śniadanie", 8 * 60, true),
        entry("Spotkanie", 8 * 60 + 30, false),
        entry("Zadzwonić", 9 * 60 + 10, false),
        entry("Żaglówka", -1, false),
        entry("Rachunek", -1, true),
        entry("Kolacja", 19 * 60, false),
    ];
    assert_eq!(
        titles(&open_entries_first(&items)),
        strs(&[
            "Spotkanie",
            "Zadzwonić",
            "Żaglówka",
            "Kolacja",
            "Śniadanie",
            "Rachunek"
        ])
    );
    assert_eq!(
        titles(&all_day_entries(&items)),
        strs(&["Żaglówka", "Rachunek"])
    );
    assert!(open_entries_first(&[]).is_empty());
    assert!(all_day_entries(&[]).is_empty());

    // Lanes: 8:00 and 8:30 share (< 45 min after the group's first), 9:10 starts a group (70
    // minutes after 8:00), 19:00 is alone.
    let lanes = timed_lanes(&items);
    assert_eq!(lanes.len(), 4);
    let names: Vec<String> = lanes.iter().map(|l| l.entry.title.clone()).collect();
    assert_eq!(
        names,
        strs(&["Śniadanie", "Spotkanie", "Zadzwonić", "Kolacja"])
    );
    assert_eq!(
        lanes.iter().map(|l| l.lane).collect::<Vec<_>>(),
        [0, 1, 0, 0]
    );
    assert_eq!(
        lanes.iter().map(|l| l.lanes).collect::<Vec<_>>(),
        [2, 2, 1, 1]
    );
    // 44 minutes after the first still share, 45 do not.
    let edge = [
        entry("a", 600, false),
        entry("b", 644, false),
        entry("c", 645, false),
    ];
    let edge_lanes = timed_lanes(&edge);
    assert_eq!(edge_lanes[1].lanes, 2);
    assert_eq!(edge_lanes[2].lane, 0);
    assert_eq!(edge_lanes[2].lanes, 1);
    assert!(timed_lanes(&[]).is_empty());
}

#[test]
fn grid_roles() {
    let h = host(&[(
        "Dom.md",
        "- [ ] Farba 📅 2026-10-15\n- [ ] Rata 📅 2026-10-15\n- przypomnienie ⏰ 2026-10-15 12:00\n",
    )]);
    let mut m = new_model(&h);
    m.set_today("2026-10-15");
    m.set_mode("week");
    assert_eq!(m.max_all_day(), 2);
    let row = m.row(m.row_for_date("2026-10-15").unwrap()).unwrap();
    assert_eq!(row.all_day.len(), 2);
    assert_eq!(row.timed.len(), 1);
    assert_eq!(row.ordered_items.len(), 3);
    let names: Vec<&str> = CalendarRole::ALL.iter().map(|r| r.name()).collect();
    assert_eq!(names.len(), 23);
    for wanted in ["orderedItems", "allDay", "timed", "openKinds", "isSelected"] {
        assert!(names.contains(&wanted), "{wanted}");
    }
}

#[test]
fn day_entries_open_first() {
    let h = host(&[(
        "Dom.md",
        "- [x] Zrobione rano ⏳ 2026-10-15 08:00\n- [ ] Później ⏳ 2026-10-15 09:00\n\
         - [-] Odwołane ⏳ 2026-10-15 07:00\n- [ ] Całodzienne 📅 2026-10-15\n",
    )]);
    let mut m = new_model(&h);
    m.set_today("2026-10-15");
    let all = m.day_items("2026-10-15");
    let entries = m.day_entries("2026-10-15");
    assert_eq!(entries.len(), all.len());
    let open: Vec<String> = all
        .iter()
        .filter(|e| !e.closed)
        .map(|e| e.title.clone())
        .collect();
    let closed: Vec<String> = all
        .iter()
        .filter(|e| e.closed)
        .map(|e| e.title.clone())
        .collect();
    assert!(!open.is_empty());
    assert!(!closed.is_empty());
    assert_eq!(titles(&entries), [open.clone(), closed].concat());
    for (i, e) in entries.iter().enumerate() {
        assert_eq!(e.closed, i >= open.len());
    }
}

#[test]
fn upcoming_entries_after_an_empty_day() {
    let h = host(&[
        ("journals/2026-10-15.md", "- pusty dzień\n"),
        (
            "Dom.md",
            "- [ ] Kupić farbę 📅 2026-10-18\n- [x] Zrobione 📅 2026-10-16\n\
             - [ ] Zadzwonić do ekipy ⏳ 2026-10-17 09:30\n- [ ] Wcześniej 📅 2026-10-15\n\
             - przypomnienie ⏰ 2026-10-17 08:00\n- [ ] Daleko 📅 2027-02-01\n\
             - [-] Odwołane 📅 2026-10-16\n",
        ),
    ]);
    let mut m = new_model(&h);
    m.set_today("2026-10-15");
    // The days after the 15th, by day and time: no done, cancelled, journal, the day itself or
    // what lies past two months.
    let next = m.upcoming_entries("2026-10-15", 5);
    assert_eq!(
        titles(&next),
        strs(&["przypomnienie", "Zadzwonić do ekipy", "Kupić farbę"])
    );
    assert_eq!(
        field(&next, |e| e.date.clone()),
        strs(&["2026-10-17", "2026-10-17", "2026-10-18"])
    );
    assert_eq!(m.upcoming_entries("2026-10-15", 2).len(), 2);
    assert_eq!(m.upcoming_entries("2026-10-15", 0).len(), 0);
    assert_eq!(m.upcoming_entries("bogus", 5).len(), 0);
    assert_eq!(m.upcoming_entries("2026-10-18", 5).len(), 0);
}

// The month's week rows: a busy week grows over the empty ones (UX benchmark round 7, `tasks`:
// pills cut and behind "+3 more" beside empty weeks).
#[test]
fn week_loads_per_row() {
    let h = host(&[(
        "Dom.md",
        "- [ ] Kupić farbę 📅 2026-10-05\n- [ ] Zadzwonić do ekipy 📅 2026-10-05\n\
         - [ ] Żółta ściana 📅 2026-10-06\n- [ ] Odebrać półkę 📅 2026-10-21\n",
    )]);
    let mut m = new_model(&h);
    m.set_today("2026-10-15");
    m.set_anchor_date("2026-10-15");
    // October 2026 from Monday the 28th of September: the 5th in row 1, the 21st in row 3.
    assert_eq!(m.week_loads(), [0, 2, 0, 1, 0, 0]);
    // The keyboard's tooltip on a day: its entries whole, one a line.
    let fifth = m
        .row(m.row_for_date("2026-10-05").unwrap())
        .unwrap()
        .ordered_items;
    assert_eq!(
        CalendarModel::entry_lines(&fifth, "zrobione", "odwołane"),
        "Kupić farbę\nZadzwonić do ekipy"
    );
    let cancelled = CalendarEntry {
        time: "09:30".to_owned(),
        title: "Żółw".to_owned(),
        closed: true,
        status: "cancelled".to_owned(),
        ..CalendarEntry::default()
    };
    assert_eq!(
        CalendarModel::entry_lines(&[cancelled], "zrobione", "odwołane"),
        "09:30, Żółw, odwołane"
    );
    m.set_mode("week");
    assert!(m.week_loads().is_empty());
}

#[test]
fn month_row_heights() {
    // (minRow 56, header 36, 35 per entry.)
    let rows: [(&str, &[usize], f64, &[f64]); 6] = [
        (
            "all fit an equal row",
            &[0, 1, 2, 0, 1, 0],
            744.0,
            &[124.0, 124.0, 124.0, 124.0, 124.0, 124.0],
        ),
        (
            "two busy weeks grow over the empty ones",
            &[5, 4, 1, 0, 0, 1],
            744.0,
            &[228.0, 193.0, 88.0, 73.0, 73.0, 89.0],
        ),
        (
            "busy weeks share what the empty ones leave",
            &[9, 9, 0, 0, 0, 0],
            600.0,
            &[188.0, 188.0, 56.0, 56.0, 56.0, 56.0],
        ),
        (
            "every week busy: equal",
            &[9, 9, 9, 9, 9, 9],
            600.0,
            &[100.0, 100.0, 100.0, 100.0, 100.0, 100.0],
        ),
        ("no weeks", &[], 600.0, &[]),
        ("no room", &[1, 2], 0.0, &[]),
    ];
    for (name, loads, total, heights) in rows {
        let got = CalendarModel::row_heights_for(loads, total, 56.0, 36.0, 35.0);
        assert_eq!(
            got.len(),
            if total > 0.0 { loads.len() } else { 0 },
            "{name}"
        );
        let mut sum = 0.0;
        for h in &got {
            assert_eq!(*h, h.round(), "{name}");
            sum += h;
        }
        if !got.is_empty() {
            assert_eq!(sum, total, "{name}");
        }
        if !heights.is_empty() {
            assert_eq!(got, heights, "{name}");
        }
        // Max-min fair: a week that needs less than its share gets what it needs (at least the
        // smallest row); the busier ones share the rest, none under the smallest row.
        for (i, h) in got.iter().enumerate() {
            let need = f64::max(56.0, 36.0 + 35.0 * loads[i] as f64);
            assert!(
                *h >= need.min(total / got.len() as f64) - 1.0,
                "{name}: row {i}: {h} px for a need of {need}"
            );
        }
    }
}

#[test]
fn agenda_mode() {
    let h = host(&[(
        "Dom.md",
        "- [ ] A 📅 2026-10-13\n- [ ] B 📅 2026-10-20\n- [ ] C 📅 2026-11-20\n",
    )]);
    let mut m = model_on(&h, "2026-10-15");
    m.set_mode("agenda");
    assert_eq!(m.range_start(), "2026-10-12");
    assert_eq!(m.range_end(), "2026-11-08");
    // Days with entries, plus today (even when empty).
    assert_eq!(m.row_count(), 3);
    assert_eq!(m.row(0).unwrap().date, "2026-10-13");
    assert_eq!(m.row(1).unwrap().date, "2026-10-15");
    assert_eq!(m.row(1).unwrap().item_count, 0);
    assert_eq!(m.row(2).unwrap().date, "2026-10-20");
    m.next();
    assert_eq!(m.range_start(), "2026-11-09");
    assert_eq!(m.row_count(), 1); // only the 20th of November; today is outside
    assert_eq!(m.title(), "9 listopada – 6 grudnia 2026");
}

#[test]
fn agenda_keeps_its_range() {
    // A day picked in the agenda's list moves only the selection: the four weeks stay (they
    // started at the anchor's week once); next() / previous() go on from them.
    let h = host(&[("Dom.md", "- [ ] A 📅 2026-10-13\n- [ ] B 📅 2026-10-28\n")]);
    let mut m = model_on(&h, "2026-10-15");
    m.set_mode("agenda");
    assert_eq!(m.range_start(), "2026-10-12");
    m.take_events();
    m.set_anchor_date("2026-10-28"); // a day of the third week
    assert_eq!(m.range_start(), "2026-10-12");
    assert_eq!(m.range_end(), "2026-11-08");
    let events = m.take_events();
    assert_eq!(count_resets(&events), 0);
    assert_eq!(changed_rows(&events).len(), 2); // the old and the new selected day
    assert_eq!(m.row_count(), 3);
    assert!(!m.row(1).unwrap().is_selected); // today
    assert!(m.row(2).unwrap().is_selected);
    // An index change rebuilds the same weeks.
    m.refresh();
    assert_eq!(m.range_start(), "2026-10-12");
    assert_eq!(m.anchor_date(), "2026-10-28");
    // The next four weeks start right after these, on the anchor's weekday of their first week.
    m.next();
    assert_eq!(m.range_start(), "2026-11-09");
    assert_eq!(m.anchor_date(), "2026-11-11");
    m.previous();
    assert_eq!(m.range_start(), "2026-10-12");
    assert_eq!(m.anchor_date(), "2026-10-14");
    // A day outside them starts them at its week; another mode forgets them.
    m.set_anchor_date("2026-11-20");
    assert_eq!(m.range_start(), "2026-11-16");
    m.set_anchor_date("2026-12-02");
    assert_eq!(m.range_start(), "2026-11-16");
    m.set_mode("week");
    m.set_mode("agenda");
    assert_eq!(m.range_start(), "2026-11-30");
    // Weeks starting on Sunday: the days shown start on a Sunday again.
    m.set_week_start(7);
    assert_eq!(m.range_start(), "2026-11-29");

    // An anchor that follows today (none chosen) starts them at today's week, also when a new
    // week begins at midnight.
    let mut live = new_model(&h);
    live.set_today("2026-10-18"); // a Sunday
    live.set_week_start(1);
    live.set_mode("agenda");
    assert_eq!(live.range_start(), "2026-10-12");
    live.set_today("2026-10-19");
    assert_eq!(live.range_start(), "2026-10-19");
}

#[test]
fn navigation() {
    let h = host(&[]);
    let mut m = new_model(&h);
    m.set_today("2026-10-15");
    m.set_anchor_date("2026-01-31");
    m.next();
    assert_eq!(m.anchor_date(), "2026-02-28"); // clamped to the month's length
    m.previous();
    assert_eq!(m.anchor_date(), "2026-01-28");
    m.go_today();
    assert_eq!(m.anchor_date(), "2026-10-15");
    m.set_mode("week");
    m.next();
    assert_eq!(m.anchor_date(), "2026-10-22");
    assert!(!m.showing_today());
    m.move_anchor(-8);
    assert_eq!(m.anchor_date(), "2026-10-14");
    m.set_anchor_date("not a date");
    assert_eq!(m.anchor_date(), "2026-10-14");
}

#[test]
fn selection_inside_range_does_not_reset() {
    let h = host(&[]);
    let mut m = new_model(&h);
    m.set_today("2026-10-15");
    m.take_events();
    m.set_anchor_date("2026-10-20");
    let events = m.take_events();
    assert_eq!(count_resets(&events), 0);
    assert_eq!(changed_rows(&events).len(), 2); // the old and the new selected day
    assert!(
        m.row(m.row_for_date("2026-10-20").unwrap())
            .unwrap()
            .is_selected
    );
    assert!(
        !m.row(m.row_for_date("2026-10-15").unwrap())
            .unwrap()
            .is_selected
    );
    // Another month: a new range.
    m.set_anchor_date("2026-11-20");
    assert_eq!(count_resets(&m.take_events()), 1);
    assert_eq!(m.title(), "Listopad 2026");
}

#[test]
fn index_changes_update_rows() {
    let h = host(&[("Dom.md", "- [ ] A 📅 2026-10-16\n")]);
    let mut m = new_model(&h);
    m.set_refresh_delay(0);
    m.set_today("2026-10-15");
    assert_eq!(items_on(&m, "2026-10-16").len(), 1);
    m.take_events();
    edit(&h, &mut m, |i| {
        i.update("Dom.md", "- [ ] A 📅 2026-10-16\n- [ ] B 📅 2026-10-16\n");
    });
    assert_eq!(items_on(&m, "2026-10-16").len(), 2);
    let events = m.take_events();
    assert_eq!(count_resets(&events), 0);
    assert!(!changed_rows(&events).is_empty());
    // The index goes away (vault closed): empty days, no crash.
    h.close();
    m.refresh();
    assert_eq!(items_on(&m, "2026-10-16").len(), 0);
    assert_eq!(m.row_count(), 42);
}

#[test]
fn recurring_entries() {
    let h = host(&[(
        "Dom.md",
        "- [ ] Wynieść śmieci 🔁 every week on Monday 📅 2026-10-05\n\
         - Czynsz ⏰ 2026-10-01 08:00 🔁 co miesiąc\n\
         - [x] Zrobione cykliczne 🔁 every day 📅 2026-10-12 ✅ 2026-10-12\n",
    )]);
    let m = model_on(&h, "2026-10-15");
    // Weekly: 5, 12, 19, 26 October and 2 November are in the grid.
    for d in [
        "2026-10-05",
        "2026-10-12",
        "2026-10-19",
        "2026-10-26",
        "2026-11-02",
    ] {
        let items = items_on(&m, d);
        assert!(!items.is_empty(), "{d}");
        assert!(items[0].recurring, "{d}");
    }
    // Each entry names the token as written; the series' other dates are occurrences of it.
    assert_eq!(items_on(&m, "2026-10-05")[0].spec, "2026-10-05");
    assert!(!items_on(&m, "2026-10-05")[0].occurrence);
    assert_eq!(items_on(&m, "2026-10-12")[0].spec, "2026-10-05");
    assert!(items_on(&m, "2026-10-12")[0].occurrence);
    assert_eq!(items_on(&m, "2026-11-01")[0].spec, "2026-10-01 08:00");
    assert!(items_on(&m, "2026-11-01")[0].occurrence);
    // Only the written (current) instance is overdue, not the virtual 12 October one.
    assert_eq!(variants(&items_on(&m, "2026-10-05")), strs(&["overdue"]));
    assert_eq!(variants(&items_on(&m, "2026-10-12"))[0], "due");
    assert_eq!(m.overdue_count(), 1);
    // Monthly reminder with a Polish rule: 1 October and 1 November.
    assert_eq!(variants(&items_on(&m, "2026-10-01")), strs(&["reminder"]));
    assert_eq!(variants(&items_on(&m, "2026-11-01")), strs(&["reminder"]));
    // A done recurring task is not expanded: nothing on the 13th.
    assert!(items_on(&m, "2026-10-13").is_empty());
}

#[test]
fn dst_months() {
    // 02:30 does not exist on the spring day and exists twice on the autumn day: a wall-clock
    // reminder still shows once, on its day, at its written time.
    for (anchor, dst_day) in [("2026-03-10", "2026-03-29"), ("2026-10-10", "2026-10-25")] {
        let note = format!("- Nocna zmiana ⏰ {dst_day} 02:30\n- [ ] Termin 📅 {dst_day}\n");
        let h = host(&[("Zegar.md", note.as_str())]);
        let mut m = model_on(&h, anchor);
        assert_eq!(m.row_count(), 42);
        let mut expected = brulion_dates::parse_iso_date(&m.range_start()).unwrap();
        for row in 0..m.row_count() {
            assert_eq!(
                m.row(row).unwrap().date,
                iso(expected),
                "{anchor} row {row}"
            );
            expected = brulion_dates::add_days(expected, 1).unwrap();
        }
        let items = items_on(&m, dst_day);
        assert_eq!(items.len(), 2, "{anchor}");
        assert_eq!(items[0].time, "02:30");
        assert_eq!(items[0].minutes, 150);
        // Week mode around the change: 7 days, Monday to Sunday.
        m.set_mode("week");
        m.set_anchor_date(dst_day);
        assert_eq!(m.row_count(), 7);
        assert_eq!(m.row(6).unwrap().date, dst_day); // both changes are on a Sunday
    }
}

#[test]
fn empty_index_and_no_index() {
    let none_host = host(&[]);
    none_host.close();
    let none = new_model(&none_host);
    assert_eq!(none.row_count(), 42);
    assert_eq!(none.overdue_count(), 0);
    let h = host(&[]);
    let mut m = new_model(&h);
    assert_eq!(m.item_count(), 0);
    m.set_mode("agenda");
    assert_eq!(m.row_count(), 1); // today only
}

#[test]
fn unpinned_anchor_follows_today() {
    let h = host(&[]);
    let mut m = new_model(&h);
    m.set_today("2026-10-15");
    m.take_events();
    m.set_today("2026-10-14");
    assert_eq!(
        count_of(&m.take_events(), &CalendarEvent::AnchorDateChanged),
        1
    );
    assert_eq!(m.anchor_date(), "2026-10-14");
    // A chosen day stays.
    m.set_anchor_date("2026-10-20");
    m.take_events();
    m.set_today("2026-10-13");
    assert_eq!(
        count_of(&m.take_events(), &CalendarEvent::AnchorDateChanged),
        0
    );
    assert_eq!(m.anchor_date(), "2026-10-20");
}

#[test]
fn clock_when_today_is_empty() {
    let h = host(&[]);
    h.set_today(date(2030, 5, 20));
    let m = new_model(&h);
    assert_eq!(m.anchor_date(), "2030-05-20");
    assert_eq!(m.title(), "Maj 2030");
}

#[test]
fn midnight_moves_a_model_that_follows_the_clock() {
    let h = host(&[]);
    h.set_now(date(2026, 10, 15).at(23, 59, 0, 0));
    let mut m = new_model(&h);
    assert_eq!(m.anchor_date(), "2026-10-15");
    assert_eq!(m.midnight_timer_ms(), 65_000); // to 00:00:05
    h.set_now(date(2026, 10, 16).at(0, 0, 5, 0));
    m.take_events();
    m.fire_midnight();
    let events = m.take_events();
    assert_eq!(count_of(&events, &CalendarEvent::TodayChanged), 1);
    assert_eq!(count_of(&events, &CalendarEvent::AnchorDateChanged), 1);
    assert_eq!(m.anchor_date(), "2026-10-16");
    assert!(m.showing_today());
    assert_eq!(m.midnight_timer_ms(), 24 * 3600 * 1000 + 5000 - 5000);
    // A hidden model only goes stale; a model with a chosen day does not care.
    m.set_active(false);
    h.set_now(date(2026, 10, 17).at(0, 0, 5, 0));
    m.fire_midnight();
    assert!(m.is_stale());
    m.set_active(true);
    assert!(!m.is_stale());
    assert_eq!(m.anchor_date(), "2026-10-17");
    m.set_today("2026-10-01");
    m.take_events();
    m.fire_midnight();
    assert!(m.take_events().is_empty());
}

#[test]
fn created_from_qml_rebuilds_once() {
    // QML sets vaultIndex, mode, today, weekStart and locale one after another while it creates
    // the model: no rows meanwhile, one rebuild when the component is complete, the same days as
    // a model given the same properties directly.
    let h = host(&[
        (
            "journals/2026-10-15.md",
            "- [ ] Zadanie 📅 2026-10-16\n- Spotkanie ⏰ 2026-10-17 10:00\n",
        ),
        (
            "Projekt.md",
            "- [ ] Zaległe 📅 2026-10-01\n- [ ] Co tydzień 📅 2026-10-05 🔁 every week\n",
        ),
    ]);
    for mode in ["month", "week", "agenda"] {
        let mut direct = new_model(&h);
        direct.set_today("2026-10-15");
        direct.set_week_start(7);
        direct.set_mode(mode);

        let mut m = new_model(&h);
        m.class_begin();
        m.take_events();
        assert_eq!(m.row_count(), 0);
        m.vault_index_changed();
        m.set_mode(mode);
        m.set_today("2026-10-15");
        m.set_week_start(7);
        m.set_locale("pl");
        let during = m.take_events();
        assert_eq!(count_of(&during, &CalendarEvent::ItemsChanged), 0, "{mode}");
        assert_eq!(m.row_count(), 0);
        m.component_complete();
        assert_eq!(
            count_of(&m.take_events(), &CalendarEvent::ItemsChanged),
            1,
            "{mode}"
        );
        assert_eq!(m.row_count(), direct.row_count());
        assert_eq!(m.range_start(), direct.range_start());
        assert_eq!(m.range_end(), direct.range_end());
        assert_eq!(m.overdue(), direct.overdue());
        for r in 0..m.row_count() {
            let (a, b) = (m.row(r).unwrap(), direct.row(r).unwrap());
            assert_eq!(a.date, b.date);
            assert_eq!(a.items, b.items);
            assert_eq!(a.kinds, b.kinds);
        }
        // Afterwards every change rebuilds at once.
        m.set_week_start(1);
        assert_eq!(
            count_of(&m.take_events(), &CalendarEvent::ItemsChanged),
            1,
            "{mode}"
        );
    }
    // Nothing set: the default month comes back when the component is complete.
    let mut plain = new_model(&h);
    plain.class_begin();
    assert_eq!(plain.row_count(), 0);
    plain.component_complete();
    assert_eq!(plain.row_count(), 42);
}

#[test]
fn many_entries() {
    // Two years of daily notes and thousands of tasks (some recurring every day, reminders): the
    // month, week and agenda build, the counts add up, and a refresh after an edit stays cheap.
    let today = date(2026, 10, 15);
    let mut files: Vec<(String, String)> = Vec::new();
    for d in 0..730 {
        let day = brulion_dates::add_days(today, -d).unwrap();
        files.push((
            format!("journals/{}.md", iso(day)),
            format!("- dzień {d}\n"),
        ));
    }
    let mut recurring = 0;
    for p in 0..300 {
        let mut content = String::new();
        for t in 0..15 {
            let due = brulion_dates::add_days(date(2026, 9, 1), (p * 15 + t) % 120).unwrap();
            let mut line = format!("- [ ] Zadanie {t} na stronie {p} 📅 {}", iso(due));
            if t == 7 && p % 4 == 0 {
                line.push_str(" 🔁 every day");
                if due <= today {
                    recurring += 1; // a series from its due date on
                }
            }
            if t == 3 {
                line.push_str(&format!(" ⏰ {} 09:30", iso(due)));
            }
            content.push_str(&line);
            content.push('\n');
        }
        files.push((format!("Strony/Strona {p}.md"), content));
    }
    let refs: Vec<(&str, &str)> = files
        .iter()
        .map(|(a, b)| (a.as_str(), b.as_str()))
        .collect();
    let h = host(&refs);
    let mut m = new_model(&h);
    m.set_today(&iso(today));
    assert_eq!(m.row_count(), 42);
    assert!(m.overdue_count() > 1000);
    assert_eq!(m.overdue().len(), MAX_OVERDUE);
    // Every day of the grid has its journal (up to today) and the daily series.
    let today_row = m.row_for_date(&iso(today)).unwrap();
    let row = m.row(today_row).unwrap();
    assert!(row.has_journal);
    let series_today = row.items.iter().filter(|e| e.recurring).count();
    assert_eq!(series_today, recurring);

    let started = std::time::Instant::now();
    h.edit(|i| i.update("Strony/Strona 1.md", "- [ ] Nowe zadanie 📅 2026-10-16\n"));
    m.refresh();
    assert!(
        started.elapsed().as_millis() < 20_000,
        "a refresh of the month takes far too long"
    );
    m.set_mode("week");
    assert_eq!(m.row_count(), 7);
    m.set_mode("agenda");
    assert_eq!(m.row_count(), 28);
    let marks = m.marks("2026-01-01", "2026-12-31");
    assert!(marks.len() > 300);
}

// The overdue list, a query kept across index changes, equals the scan of every task it replaced;
// the range's entries equal calendar_items() — after every random edit.
#[test]
fn overdue_list_matches_the_task_scan() {
    for seed in [5u32, 77, 2026] {
        let mut rng = Rng::new(seed);
        let paths = [
            "journals/2026-10-14.md",
            "Dom.md",
            "Ż.md",
            "żółw.md",
            "x/Ala.md",
        ];
        let h = host(&[]);
        let mut m = new_model(&h);
        m.set_refresh_delay(0);
        m.set_today("2026-10-15");
        m.set_mode("month");
        for step in 0..60 {
            let path = paths[rng.bounded(paths.len())];
            if rng.bounded(100) < 80 {
                let mut content = String::new();
                for _ in 0..1 + rng.bounded(4) {
                    content.push_str(RANDOM_LINES[rng.bounded(RANDOM_LINES.len())]);
                    content.push('\n');
                }
                h.edit(|i| i.update(path, &content));
            } else {
                h.edit(|i| i.remove(path));
            }
            m.refresh();
            let (scan, count) = overdue_by_scan(&h, date(2026, 10, 15));
            assert_eq!(overdue_of(&m), scan, "seed {seed} step {step}");
            assert_eq!(m.overdue_count(), count, "seed {seed} step {step}");
            // A model built afresh shows the same days.
            let mut fresh = new_model(&h);
            fresh.set_today("2026-10-15");
            fresh.set_mode("month");
            assert_eq!(
                entries_of(&m),
                entries_of(&fresh),
                "seed {seed} step {step}"
            );
            assert_eq!(overdue_of(&fresh), scan, "seed {seed} step {step}");
        }
        // More than MAX_OVERDUE: the first ones, and the full count.
        let mut many = String::new();
        for i in 0..MAX_OVERDUE + 15 {
            many.push_str(&format!("- [ ] stare {i} 📅 2026-10-{:02}\n", 1 + i % 14));
        }
        h.edit(|i| i.update("Wiele.md", &many));
        m.refresh();
        let (scan, count) = overdue_by_scan(&h, date(2026, 10, 15));
        assert_eq!(overdue_of(&m), scan);
        assert_eq!(m.overdue_count(), count);
        assert_eq!(m.overdue().len(), MAX_OVERDUE);
    }
}

// A hidden calendar (CalendarView kept by ShellRouteView) computes nothing after index changes:
// it only goes stale, and is computed when active again.
#[test]
fn inactive_calendar_goes_stale() {
    let h = host(&[("Dom.md", "- [ ] A 📅 2026-10-16\n")]);
    let mut m = new_model(&h);
    m.set_refresh_delay(0);
    m.set_today("2026-10-15");
    m.set_active(false);
    m.vault_index_changed(); // the first fill
    assert_eq!(items_on(&m, "2026-10-16").len(), 1);
    let built = m.rebuild_count();
    edit(&h, &mut m, |i| {
        i.update("Dom.md", "- [ ] A 📅 2026-10-16\n- [ ] B 📅 2026-10-16\n");
    });
    assert_eq!(m.rebuild_count(), built);
    assert_eq!(items_on(&m, "2026-10-16").len(), 1);
    assert!(m.is_stale());
    m.take_events();
    m.set_active(true);
    assert_eq!(count_of(&m.take_events(), &CalendarEvent::ActiveChanged), 1);
    assert!(!m.is_stale());
    assert_eq!(items_on(&m, "2026-10-16").len(), 2);
    // A debounced change on its way when the view is hidden waits for it.
    m.set_refresh_delay(120);
    edit(&h, &mut m, |i| {
        i.update("Dom.md", "- [ ] A 📅 2026-10-17\n")
    });
    assert!(m.refresh_timer_active());
    m.set_active(false);
    assert!(!m.refresh_timer_active());
    m.fire_refresh_timer(); // the timer was stopped: nothing
    assert_eq!(items_on(&m, "2026-10-16").len(), 2);
    m.set_active(true);
    assert_eq!(items_on(&m, "2026-10-16").len(), 0);
    assert_eq!(items_on(&m, "2026-10-17").len(), 1);
    // The model's own properties are computed while inactive (the view's navigation).
    m.set_active(false);
    m.next();
    assert_eq!(m.range_start(), "2026-10-26");
}

// An autosave of a note without calendar entries (no journal date, task dates or reminders,
// before and after) computes nothing; an edit that keeps a day's entries signals nothing; a date
// moved signals only its two days.
#[test]
fn edits_without_dates_compute_nothing() {
    let h = host(&[
        ("Dom.md", "- [ ] A 📅 2026-10-16\n- [ ] B 📅 2026-10-20\n"),
        ("Notatka.md", "- zwykły tekst o żółwiu\n"),
        ("journals/2026-10-15.md", "- dziś\n"),
    ]);
    let mut m = new_model(&h);
    m.set_refresh_delay(0);
    m.set_today("2026-10-15");
    m.take_events();
    let built = m.rebuild_count();
    let revision = m.revision();
    edit(&h, &mut m, |i| {
        i.update(
            "Notatka.md",
            "- zwykły tekst o żółwiu, zmieniony\n- [[Dom]]\n",
        );
    });
    assert_eq!(m.rebuild_count(), built);
    // A daily note of the range: computed again, but its day shows the same.
    edit(&h, &mut m, |i| {
        i.update("journals/2026-10-15.md", "- dziś, więcej tekstu\n")
    });
    assert_eq!(m.rebuild_count(), built + 1);
    assert!(m.take_events().is_empty());
    assert_eq!(m.revision(), revision);
    // B moves to the next day: those two days.
    edit(&h, &mut m, |i| {
        i.update("Dom.md", "- [ ] A 📅 2026-10-16\n- [ ] B 📅 2026-10-21\n");
    });
    let events = m.take_events();
    assert_eq!(count_resets(&events), 0);
    let days: Vec<String> = changed_rows(&events)
        .iter()
        .map(|&r| m.row(r).unwrap().date)
        .collect();
    assert_eq!(days, strs(&["2026-10-20", "2026-10-21"]));
    assert_eq!(count_of(&events, &CalendarEvent::ItemsChanged), 1);
    assert_eq!(count_of(&events, &CalendarEvent::RangeChanged), 0);
    assert_eq!(m.revision(), revision + 1);
    // A note without entries gets one: computed.
    edit(&h, &mut m, |i| {
        i.update("Notatka.md", "- zwykły tekst ⏰ 2026-10-22 10:00\n")
    });
    assert_eq!(items_on(&m, "2026-10-22").len(), 1);
    // … and loses it again.
    edit(&h, &mut m, |i| i.update("Notatka.md", "- zwykły tekst\n"));
    assert_eq!(items_on(&m, "2026-10-22").len(), 0);
}

// Kept across random edits through the index's signal (notes without entries skipped, only
// changed days signalled), the days equal a model built afresh, and a view that reads only the
// days the model signals shows what the model holds.
#[test]
fn signalled_days_match_a_fresh_model() {
    for (seed, mode) in [(13u32, "month"), (31, "week"), (2026, "agenda")] {
        let mut rng = Rng::new(seed);
        let paths = [
            "journals/2026-10-14.md",
            "Dom.md",
            "Ż.md",
            "żółw.md",
            "x/Ala.md",
            "Notatka.md",
        ];
        let plain_lines = [
            "- zwykła notatka o żółwiu",
            "- link do [[Dom]]",
            "Akapit bez dat.",
            "- [ ] zadanie bez daty",
        ];
        let h = host(&[]);
        let mut m = new_model(&h);
        m.set_refresh_delay(0);
        m.set_today("2026-10-15");
        m.set_mode(mode);
        m.take_events();
        let day_text = |m: &CalendarModel, r: usize| {
            let row = m.row(r).unwrap();
            let keys: Vec<String> = row
                .items
                .iter()
                .map(|e| format!("{}={}/{}", e.key, e.title, e.variant))
                .collect();
            format!(
                "{} {} {}: {}",
                row.date,
                row.journal_path,
                row.kinds.join(","),
                keys.join(", ")
            )
        };
        let mut mirror = Mirror::new(m.row_count(), &|r| day_text(&m, r));
        let mut skipped = 0;
        for step in 0..80 {
            let path = paths[rng.bounded(paths.len())];
            let built = m.rebuild_count();
            let revision = m.revision();
            let mut content = String::new();
            let write = rng.bounded(100) < 85;
            if write {
                let plain = rng.bounded(3) == 0;
                let lines: &[&str] = if plain { &plain_lines } else { &RANDOM_LINES };
                for _ in 0..1 + rng.bounded(4) {
                    content.push_str(lines[rng.bounded(lines.len())]);
                    content.push('\n');
                }
            }
            edit(&h, &mut m, |i| {
                if write {
                    i.update(path, &content);
                } else {
                    i.remove(path);
                }
            });
            if m.rebuild_count() == built {
                skipped += 1;
            }
            let events = m.take_events();
            let models: Vec<ModelEvent<CalendarRole>> =
                model_events(&events).into_iter().cloned().collect();
            mirror.apply(&models, m.row_count(), &|r| day_text(&m, r));
            let ctx = format!("{mode} step {step}");
            assert_eq!(
                mirror.rows,
                Mirror::current(m.row_count(), &|r| day_text(&m, r)),
                "{ctx}"
            );
            assert_eq!(
                (m.revision() - revision) as usize,
                count_of(&events, &CalendarEvent::ItemsChanged),
                "{ctx}"
            );
            let mut fresh = new_model(&h);
            fresh.set_today("2026-10-15");
            fresh.set_mode(mode);
            assert_eq!(entries_of(&m), entries_of(&fresh), "{ctx}");
            assert_eq!(overdue_of(&m), overdue_of(&fresh), "{ctx}");
            assert_eq!(m.overdue_count(), fresh.overdue_count(), "{ctx}");
            assert_eq!(m.item_count(), fresh.item_count(), "{ctx}");
            assert_eq!(m.max_all_day(), fresh.max_all_day(), "{ctx}");
            assert_eq!(m.first_hour(), fresh.first_hour(), "{ctx}");
            assert_eq!(m.last_hour(), fresh.last_hour(), "{ctx}");
        }
        // (The C++ asks for 5: its random numbers differ.)
        assert!(skipped >= 3, "{mode}: {skipped}");
    }
}

#[test]
fn cached_range_matches_calendar_items() {
    let h = host(&[
        (
            "journals/2026-10-15.md",
            "- [ ] Dziś 📅 2026-10-15 ⏰ 2026-10-15 09:00\n",
        ),
        (
            "Dom.md",
            "- [ ] Remont 📅 2026-10-20\n- Wizyta ⏰ 2026-10-22 18:00\n",
        ),
    ]);
    // Caches shared with another model (as the widgets keep them across snapshots).
    let calendar = Rc::new(RefCell::new(CalendarCache::new()));
    let overdue = Rc::new(RefCell::new(OverdueCache::new()));
    let mut m = new_model(&h);
    m.set_caches(calendar.clone(), overdue.clone());
    m.set_refresh_delay(0);
    m.set_today("2026-10-15");
    assert!(calendar.borrow().last_sync().full);
    // (A task's reminder on the day of its date is one entry with it: task_reminder_same_day.)
    let expected = |m: &CalendarModel| -> Vec<String> {
        let from = brulion_dates::parse_iso_date(&m.range_start()).unwrap();
        let to = brulion_dates::parse_iso_date(&m.range_end()).unwrap();
        let items = h.read(|i| calendar_items(i, from, to)).unwrap();
        let mut out = Vec::new();
        for item in &items {
            let merged = item.kind == CalendarKind::Reminder
                && item.status.is_some()
                && items.iter().any(|o| {
                    o.kind == CalendarKind::Due && o.date == item.date && o.title == item.title
                });
            if item.kind != CalendarKind::Journal && !merged {
                out.push(format!("{} {}", iso(item.date), item.title));
            }
        }
        out
    };
    let shown = |m: &CalendarModel| -> Vec<String> {
        let mut out = Vec::new();
        for r in 0..m.row_count() {
            let row = m.row(r).unwrap();
            for e in &row.items {
                out.push(format!("{} {}", row.date, e.title));
            }
        }
        out
    };
    assert_eq!(shown(&m), expected(&m));
    edit(&h, &mut m, |i| {
        i.update(
            "Dom.md",
            "- [ ] Remont kuchni 📅 2026-10-21\n- Wizyta ⏰ 2026-10-22 18:00\n- [ ] Stare 📅 2026-10-01\n",
        );
    });
    assert_eq!(shown(&m), expected(&m));
    assert!(!calendar.borrow().last_sync().full);
    let changed: Vec<String> = calendar
        .borrow()
        .last_sync()
        .changed
        .iter()
        .map(|p| p.to_string())
        .collect();
    assert_eq!(changed, strs(&["Dom.md"]));
    assert_eq!(m.overdue_count(), 1);
    assert!(!overdue.borrow().last_sync().full);
    // Another month: the range's entries again.
    m.next();
    assert!(calendar.borrow().last_sync().full);
    assert_eq!(shown(&m), expected(&m));
    assert!(
        shown(&m)
            .first()
            .is_none_or(|s| !s.starts_with("2026-10-15"))
    );
}

struct Source {
    events: RefCell<Vec<ExternalEvent>>,
}

impl EventSource for Source {
    fn events_between(&self, from: Date, to: Date) -> Vec<ExternalEvent> {
        self.events
            .borrow()
            .iter()
            .filter(|e| e.date >= from && e.date <= to)
            .cloned()
            .collect()
    }
}

#[test]
fn events_of_other_calendars() {
    // Events of subscriptions and CalDAV calendars (an EventSource) among the notes' entries:
    // timed ones by their time, all-day ones last, a multi-day one on every day it covers.
    let event = |key: &str,
                 day: Date,
                 first: Date,
                 last: Date,
                 start: Option<(i8, i8)>,
                 end: Option<(i8, i8)>| {
        ExternalEvent {
            key: key.to_owned(),
            calendar_id: "c-1".to_owned(),
            calendar_name: "Praca".to_owned(),
            color: "#1e88e5".to_owned(),
            title: format!("Spotkanie zespołu — {key}"),
            location: "Sala Wisła".to_owned(),
            date: day,
            first_day: first,
            last_day: last,
            start: start.map(|(h, m)| time(h, m, 0, 0)),
            end: end.map(|(h, m)| time(h, m, 0, 0)),
            all_day: start.is_none(),
            recurring: false,
            read_only: true,
        }
    };
    let d = date(2026, 10, 15);
    let d1 = date(2026, 10, 16);
    let d2 = date(2026, 10, 17);
    let source = Rc::new(Source {
        events: RefCell::new(vec![
            event("rano", d, d, d, Some((9, 0)), Some((10, 30))),
            event("wyjazd", d, d, d2, None, None),
            event("wyjazd", d1, d, d2, None, None),
            event("wieczór", d, d, d1, Some((22, 0)), Some((1, 0))),
            event("wieczór", d1, d, d1, Some((22, 0)), Some((1, 0))),
        ]),
    });
    let h = host(&[(
        "journals/2026-10-15.md",
        "- [ ] Zadanie 📅 2026-10-15 12:00\n",
    )]);
    let mut m = model_on(&h, "2026-10-15");
    m.set_refresh_delay(0);
    m.set_events(Some(source.clone()));
    assert!(m.has_events_source());
    let items = items_on(&m, "2026-10-15");
    let order: Vec<String> = items
        .iter()
        .map(|e| format!("{}:{}", e.kind, e.time))
        .collect();
    assert_eq!(
        order,
        strs(&["event:09:00", "due:12:00", "event:22:00", "event:"])
    );
    let first = &items[0];
    assert_eq!(first.variant, "event");
    assert_eq!(first.color, "#1e88e5");
    assert_eq!(first.end_time, "10:30");
    assert_eq!(first.end_minutes, 10 * 60 + 30);
    assert_eq!(first.calendar_name, "Praca");
    assert_eq!(first.event_key, "rano");
    assert_eq!(first.path, "");
    assert!(!first.is_task);
    // The evening event goes on past midnight: no end on its first day, continued the next.
    assert_eq!(items[2].end_time, "");
    let next = items_on(&m, "2026-10-16");
    assert_eq!(next.len(), 2);
    assert!(next[0].continued);
    assert!(next[0].multi_day);
    assert!(
        m.row(m.row_for_date("2026-10-15").unwrap())
            .unwrap()
            .kinds
            .contains(&"event".to_owned())
    );
    assert!(
        m.row(m.row_for_date("2026-10-16").unwrap())
            .unwrap()
            .open_kinds
            .contains(&"event".to_owned())
    );
    // The day panel lists them too, the journal first.
    assert_eq!(m.day_entries("2026-10-15").len(), 4);
    // A change of the events (a refresh, a calendar hidden) rebuilds without an index change.
    let revision = m.revision();
    source.events.borrow_mut().clear();
    m.events_changed();
    assert!(m.revision() > revision);
    assert_eq!(items_on(&m, "2026-10-15").len(), 1);
    m.set_events(None);
    assert!(!m.has_events_source());
}
