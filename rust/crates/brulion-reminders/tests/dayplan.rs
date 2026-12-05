//! `tst_reminders_dayplan`: day_plan() — one day's due / scheduled / reminder entries, one row
//! per block (the earliest time, all flags), timed rows first, journals / start / done dates
//! left out.

mod common;

use brulion_markdown::TaskStatus;
use brulion_reminders::*;
use common::*;
use jiff::civil::{Date, date, time};

/// "17:30 Odebrać paczkę [due reminder !] (todo) 🔁"
fn describe(e: &DayPlanEntry) -> String {
    let mut flags = Vec::new();
    if e.due {
        flags.push("due");
    }
    if e.scheduled {
        flags.push("scheduled");
    }
    if e.reminder {
        flags.push("reminder");
    }
    if e.alarm {
        flags.push("!");
    }
    let t = e.time.map_or("--:--".to_owned(), |t| {
        format!("{:02}:{:02}", t.hour(), t.minute())
    });
    let mut s = format!("{t} {} [{}]", e.title, flags.join(" "));
    if let Some(st) = e.status {
        s += match st {
            TaskStatus::Done => " (done)",
            TaskStatus::Cancelled => " (cancelled)",
            _ => " (open)",
        };
    }
    if e.recurring {
        s += " 🔁";
    }
    s
}

fn plan_of(files: &Files, day: Date) -> Vec<String> {
    let index = index_of(files);
    let items = calendar_items(&index, day.yesterday().unwrap(), day.tomorrow().unwrap());
    day_plan(&items, day).iter().map(describe).collect()
}

#[test]
fn day() {
    let rows: &[(&str, String, &[&str])] = &[
        ("empty", String::new(), &[]),
        (
            "only a journal and a start date",
            lines(&["- notatka", "- [ ] Malowanie 🛫 2026-10-14"]),
            &[],
        ),
        (
            "due and reminder of one task: one row at the reminder",
            "- [ ] Odebrać paczkę 📅 2026-10-14 ⏰ 2026-10-14 17:30".into(),
            &["17:30 Odebrać paczkę [due reminder] (open)"],
        ),
        (
            "timed first, by time; all-day after in document order",
            lines(&[
                "- [ ] Zakupy 📅 2026-10-14",
                "- ⏰! 2026-10-14 06:30 Pobudka",
                "- [ ] Spotkanie z ekipą 📅 2026-10-14 18:00",
                "- [ ] Faktura ⏳ 2026-10-14",
                "- ⏰ 2026-10-14 09:15 Zadzwonić do mamy",
            ]),
            &[
                "06:30 Pobudka [reminder !]",
                "09:15 Zadzwonić do mamy [reminder]",
                "18:00 Spotkanie z ekipą [due] (open)",
                "--:-- Zakupy [due] (open)",
                "--:-- Faktura [scheduled] (open)",
            ],
        ),
        (
            "two reminders on one block: the earlier time",
            "- [ ] Leki ⏰ 2026-10-14 20:00 ⏰ 2026-10-14 08:00".into(),
            &["08:00 Leki [reminder] (open)"],
        ),
        (
            "other days left out",
            lines(&[
                "- [ ] Wczoraj 📅 2026-10-13",
                "- [ ] Jutro 📅 2026-10-15 ⏰ 2026-10-15 10:00",
                "- [ ] Dziś ⏳ 2026-10-14 📅 2026-10-15",
            ]),
            &["--:-- Dziś [scheduled] (open)"],
        ),
        (
            "a done task stays, done dates do not",
            "- [x] Kupić taśmę 📅 2026-10-14 ✅ 2026-10-14".into(),
            &["--:-- Kupić taśmę [due] (done)"],
        ),
        (
            "a series on the day",
            "- [ ] Podlać kwiaty 🔁 every day ⏰ 2026-10-10 07:45".into(),
            &["07:45 Podlać kwiaty [reminder] (open) 🔁"],
        ),
        (
            "malformed dates are no entries",
            lines(&["- [ ] Zły termin 📅 2026-13-40", "- ⏰ jutro"]),
            &[],
        ),
    ];
    for (name, content, expected) in rows {
        assert_eq!(
            plan_of(&files(&[("Notatka.md", content)]), TODAY),
            *expected,
            "{name}"
        );
    }
}

#[test]
fn same_line_in_two_notes() {
    let plan = plan_of(
        &files(&[
            ("A.md", "- [ ] Ąę 📅 2026-10-14 09:00"),
            ("B.md", "- [ ] Źż ⏰ 2026-10-14 09:00"),
        ]),
        TODAY,
    );
    assert_eq!(plan.len(), 2);
}

#[test]
fn direct() {
    let reminder = CalendarItem {
        date: date(2026, 10, 14),
        time: Some(time(17, 30, 0, 0)),
        kind: CalendarKind::Reminder,
        title: "Odebrać paczkę".into(),
        path: "journals/2026-10-14.md".into(),
        alarm: true,
        ..CalendarItem::default()
    };
    let due = CalendarItem {
        kind: CalendarKind::Due,
        time: None,
        alarm: false,
        title: "inny tytuł".into(),
        status: Some(TaskStatus::Doing),
        ..reminder.clone()
    };
    let plan = day_plan(&[reminder.clone(), due.clone()], date(2026, 10, 14));
    assert_eq!(plan.len(), 1);
    assert_eq!(plan[0].title, "Odebrać paczkę");
    assert_eq!(plan[0].time, Some(time(17, 30, 0, 0)));
    assert!(plan[0].alarm && plan[0].due && plan[0].reminder && !plan[0].scheduled);
    assert_eq!(plan[0].status, Some(TaskStatus::Doing));
    // (An invalid QDate has no counterpart; another day gives nothing.)
    assert!(day_plan(&[reminder, due], date(2026, 10, 15)).is_empty());
}
