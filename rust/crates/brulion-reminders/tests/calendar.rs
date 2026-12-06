//! `tst_reminders_calendar`: calendar_items() — journals, task dates (with recurring expansion),
//! done dates and reminders, sorted by date, timed items first.

mod common;

use std::time::Instant;

use brulion_dates::DateSpec;
use brulion_markdown::TaskStatus;
use brulion_reminders::*;
use common::*;
use jiff::civil::{Date, date};

fn kind_name(kind: CalendarKind) -> &'static str {
    match kind {
        CalendarKind::Journal => "journal",
        CalendarKind::Due => "due",
        CalendarKind::Scheduled => "scheduled",
        CalendarKind::Start => "start",
        CalendarKind::Reminder => "reminder",
        CalendarKind::Done => "done",
    }
}

fn status_name(status: TaskStatus) -> &'static str {
    match status {
        TaskStatus::Todo => "todo",
        TaskStatus::Doing => "doing",
        TaskStatus::Done => "done",
        TaskStatus::Cancelled => "cancelled",
        TaskStatus::Deferred => "deferred",
    }
}

/// "2026-10-14 17:30 reminder Title (todo) 🔁 !"
fn describe_one(item: &CalendarItem) -> String {
    let mut s = brulion_dates::iso_date(item.date);
    if let Some(t) = item.time {
        s += &format!(" {:02}:{:02}", t.hour(), t.minute());
    }
    s += &format!(" {} {}", kind_name(item.kind), item.title);
    if let Some(st) = item.status {
        s += &format!(" ({})", status_name(st));
    }
    if item.recurring {
        s += " 🔁";
    }
    if item.alarm {
        s += " !";
    }
    s
}

fn describe(items: &[CalendarItem]) -> Vec<String> {
    items.iter().map(describe_one).collect()
}

fn october_vault() -> Files {
    files(&[
        ("journals/2026-10-12.md", "- Spotkanie zespołu #praca"),
        (
            "journals/2026-10-14.md",
            "- [ ] Odebrać paczkę 📅 2026-10-14 ⏰ 2026-10-14 17:30\n- [x] Zadzwonić do hydraulika 📅 2026-10-13 ✅ 2026-10-14\n- ⏰! 2026-10-15 06:30 Pobudka na lotnisko",
        ),
        ("journals/2026-11-02.md", "- listopad"),
        (
            "Projekty/Dom.md",
            "- [/] Malowanie salonu 📅 2026-10-16 ⏳ 2026-10-15 🛫 2026-10-14\n- [ ] Spotkanie z [[Jan Kowalski|Jankiem]] 📅 2026-10-20 18:00\n- [ ] Sprzątanie 🔁 every week 📅 2026-10-03\n- [x] Stara seria 🔁 every day 📅 2026-10-05 ✅ 2026-10-05\n- [-] Anulowane 📅 2026-10-22",
        ),
        (
            "Zdrowie.md",
            "- [ ] Leki 🔁 every day ⏰ 2026-10-28 08:00\n\t- ⏰ 2026-10-29 08:10",
        ),
    ])
}

fn calendar_of(files: &Files, from: Date, to: Date) -> Vec<CalendarItem> {
    calendar_items(&index_of(files), from, to)
}

fn calendar_of_content(content: &str) -> Vec<CalendarItem> {
    calendar_of_in(content, date(2026, 10, 1), date(2026, 10, 31))
}

fn calendar_of_in(content: &str, from: Date, to: Date) -> Vec<CalendarItem> {
    calendar_of(&files(&[("Notatka.md", content)]), from, to)
}

#[test]
fn month() {
    let items = calendar_of(&october_vault(), date(2026, 10, 1), date(2026, 10, 31));
    let expected = [
        "2026-10-03 due Sprzątanie (todo) 🔁",
        "2026-10-05 due Stara seria (done) 🔁",
        "2026-10-05 done Stara seria (done) 🔁",
        "2026-10-10 due Sprzątanie (todo) 🔁",
        "2026-10-12 journal 2026-10-12",
        "2026-10-13 due Zadzwonić do hydraulika (done)",
        "2026-10-14 17:30 reminder Odebrać paczkę (todo)",
        "2026-10-14 journal 2026-10-14",
        "2026-10-14 start Malowanie salonu (doing)",
        "2026-10-14 due Odebrać paczkę (todo)",
        "2026-10-14 done Zadzwonić do hydraulika (done)",
        "2026-10-15 06:30 reminder Pobudka na lotnisko !",
        "2026-10-15 scheduled Malowanie salonu (doing)",
        "2026-10-16 due Malowanie salonu (doing)",
        "2026-10-17 due Sprzątanie (todo) 🔁",
        "2026-10-20 18:00 due Spotkanie z Jankiem (todo)",
        "2026-10-22 due Anulowane (cancelled)",
        "2026-10-24 due Sprzątanie (todo) 🔁",
        "2026-10-28 08:00 reminder Leki (todo) 🔁",
        "2026-10-29 08:00 reminder Leki (todo) 🔁",
        "2026-10-29 08:10 reminder Leki (todo)",
        "2026-10-30 08:00 reminder Leki (todo) 🔁",
        "2026-10-31 08:00 reminder Leki (todo) 🔁",
        "2026-10-31 due Sprzątanie (todo) 🔁",
    ];
    assert_eq!(describe(&items), expected);
}

#[test]
fn locations() {
    let items = calendar_of(&october_vault(), date(2026, 10, 14), date(2026, 10, 15));
    assert_eq!(items.len(), 7);
    assert_eq!(items[0].kind, CalendarKind::Reminder);
    assert_eq!(&*items[0].path, "journals/2026-10-14.md");
    assert_eq!(items[0].line, 0);
    assert_eq!(items[1].kind, CalendarKind::Journal);
    assert_eq!(items[1].line, 0);
    assert!(items[1].status.is_none());
    assert!(items[1].time.is_none());
    assert_eq!(items[4].kind, CalendarKind::Done);
    assert_eq!(items[4].line, 1);
    assert_eq!(items[5].line, 2);
    assert_eq!(&*items[6].path, "Projekty/Dom.md");
    assert_eq!(items[6].line, 0);
}

#[test]
fn range_limits() {
    assert_eq!(
        describe(&calendar_of(
            &october_vault(),
            date(2026, 10, 12),
            date(2026, 10, 12)
        )),
        ["2026-10-12 journal 2026-10-12"]
    );
    assert_eq!(
        calendar_of(&october_vault(), date(2026, 10, 3), date(2026, 10, 5)).len(),
        3
    );
    assert_eq!(
        describe(&calendar_of(
            &october_vault(),
            date(2026, 11, 1),
            date(2026, 11, 30)
        ))[..2],
        [
            "2026-11-01 08:00 reminder Leki (todo) 🔁",
            "2026-11-02 08:00 reminder Leki (todo) 🔁"
        ]
    );
    assert!(calendar_of(&october_vault(), date(2026, 10, 31), date(2026, 10, 1)).is_empty());
    // (Invalid QDates have no counterpart.)
    assert!(calendar_of(&Files::new(), date(2026, 10, 1), date(2026, 10, 31)).is_empty());
}

#[test]
fn recurring_expansion() {
    let rows: &[(&str, &str, &[&str])] = &[
        (
            "deferred expands",
            "- [>] Odłożone 🔁 every 10 days 📅 2026-10-01",
            &[
                "2026-10-01 due Odłożone (deferred) 🔁",
                "2026-10-11 due Odłożone (deferred) 🔁",
                "2026-10-21 due Odłożone (deferred) 🔁",
                "2026-10-31 due Odłożone (deferred) 🔁",
            ],
        ),
        (
            "cancelled does not",
            "- [-] Anulowana seria 🔁 every 10 days 📅 2026-10-01 ❌ 2026-10-02",
            &["2026-10-01 due Anulowana seria (cancelled) 🔁"],
        ),
        (
            "all dates of a recurring task",
            "- [ ] Raport 🔁 co 2 tygodnie 📅 2026-10-09 ⏳ 2026-10-07",
            &[
                "2026-10-07 scheduled Raport (todo) 🔁",
                "2026-10-09 due Raport (todo) 🔁",
                "2026-10-21 scheduled Raport (todo) 🔁",
                "2026-10-23 due Raport (todo) 🔁",
            ],
        ),
        (
            "timed due date",
            "- [ ] Kino 🔁 every week on Friday 📅 2026-10-23 19:30",
            &[
                "2026-10-23 19:30 due Kino (todo) 🔁",
                "2026-10-30 19:30 due Kino (todo) 🔁",
            ],
        ),
        (
            "Logseq repeater",
            "- TODO Podlać kwiaty\n  SCHEDULED: <2026-10-29 Thu 10:00 .+1d>",
            &[
                "2026-10-29 10:00 scheduled Podlać kwiaty (todo) 🔁",
                "2026-10-30 10:00 scheduled Podlać kwiaty (todo) 🔁",
                "2026-10-31 10:00 scheduled Podlać kwiaty (todo) 🔁",
            ],
        ),
        (
            "monthly from an earlier month",
            "- [ ] Czynsz 🔁 every month on the last 📅 2026-08-31",
            &["2026-10-31 due Czynsz (todo) 🔁"],
        ),
        (
            "reminder on a done task: written date only",
            "- [x] Leki 🔁 every day ⏰ 2026-10-30 08:00 ✅ 2026-10-30",
            &[
                "2026-10-30 08:00 reminder Leki (done) 🔁",
                "2026-10-30 done Leki (done) 🔁",
            ],
        ),
        (
            "reminder series outside tasks",
            "## Basen 🔁 co tydzień w środę ⏰! 2026-10-14 07:00",
            &[
                "2026-10-14 07:00 reminder Basen 🔁 !",
                "2026-10-21 07:00 reminder Basen 🔁 !",
                "2026-10-28 07:00 reminder Basen 🔁 !",
            ],
        ),
        (
            "scheduled keeps its distance to the due date",
            "- [ ] Raport 🔁 every week on Friday 📅 2026-10-09 ⏳ 2026-10-07",
            &[
                "2026-10-07 scheduled Raport (todo) 🔁",
                "2026-10-09 due Raport (todo) 🔁",
                "2026-10-14 scheduled Raport (todo) 🔁",
                "2026-10-16 due Raport (todo) 🔁",
                "2026-10-21 scheduled Raport (todo) 🔁",
                "2026-10-23 due Raport (todo) 🔁",
                "2026-10-28 scheduled Raport (todo) 🔁",
                "2026-10-30 due Raport (todo) 🔁",
            ],
        ),
        (
            "start keeps its distance to the scheduled date",
            "- [ ] Kurs 🔁 every month on the last ⏳ 2026-09-30 🛫 2026-09-28",
            &[
                "2026-10-29 start Kurs (todo) 🔁",
                "2026-10-31 scheduled Kurs (todo) 🔁",
            ],
        ),
        (
            "reminder keeps its distance to the due date",
            "- [ ] Czynsz 🔁 co miesiąc 15. 📅 2026-10-15 ⏰ 2026-10-14 18:00",
            &[
                "2026-10-14 18:00 reminder Czynsz (todo) 🔁",
                "2026-10-15 due Czynsz (todo) 🔁",
            ],
        ),
        (
            "invalid rule: no expansion",
            "- [ ] Dziwne 🔁 co jakiś czas 📅 2026-10-14",
            &["2026-10-14 due Dziwne (todo)"],
        ),
    ];
    for (name, content, expected) in rows {
        assert_eq!(describe(&calendar_of_content(content)), *expected, "{name}");
    }
}

#[test]
fn written_dates() {
    let items = calendar_of_in(
        "- [ ] Śmieci 🔁 every week 📅 2026-10-06 ⏳ 2026-10-05\n- Leki ⏰ 2026-10-07 🔁 every day\n- [x] Zrobione 📅 2026-10-02 ✅ 2026-10-03\n",
        date(2026, 10, 1),
        date(2026, 10, 14),
    );
    let mut occurrences = 0;
    for item in &items {
        let written = item.written.expect("written");
        match item.kind {
            CalendarKind::Due => {
                let d = if item.title == "Zrobione" {
                    date(2026, 10, 2)
                } else {
                    date(2026, 10, 6)
                };
                assert_eq!(written, DateSpec::day(d));
            }
            CalendarKind::Scheduled => assert_eq!(written, DateSpec::day(date(2026, 10, 5))),
            CalendarKind::Reminder => {
                assert_eq!(written.date, date(2026, 10, 7));
                assert!(written.time.is_some());
            }
            CalendarKind::Done => assert_eq!(written, DateSpec::day(date(2026, 10, 3))),
            _ => {}
        }
        if item.date != written.date {
            occurrences += 1;
        }
    }
    assert_eq!(occurrences, 1 + 1 + 7);
    let journals = calendar_of(
        &files(&[("journals/2026-10-05.md", "- dzień")]),
        date(2026, 10, 5),
        date(2026, 10, 5),
    );
    assert_eq!(journals.len(), 1);
    assert!(journals[0].written.is_none());
}

#[test]
fn series_are_capped() {
    let items = calendar_of_in(
        "- [ ] Codziennie 🔁 every day 📅 2026-01-01",
        date(2026, 1, 1),
        date(2030, 12, 31),
    );
    assert_eq!(items.len(), 500);
    assert_eq!(items[0].date, date(2026, 1, 1));
    assert_eq!(
        items[499].date,
        date(2026, 1, 1)
            .checked_add(jiff::Span::new().days(499))
            .unwrap()
    );
}

#[test]
fn sorting_is_stable() {
    let content = lines(&[
        "- [ ] Pierwsze 📅 2026-10-14",
        "- Drugie ⏰ 2026-10-14 12:00",
        "- [ ] Trzecie 📅 2026-10-14",
        "- Czwarte ⏰ 2026-10-14 12:00",
        "- [ ] Piąte 📅 2026-10-14 08:00",
        "- Szóste ⏰ 2026-10-14 07:00",
    ]);
    assert_eq!(
        describe(&calendar_of_content(&content)),
        [
            "2026-10-14 07:00 reminder Szóste",
            "2026-10-14 08:00 due Piąte (todo)",
            "2026-10-14 12:00 reminder Drugie",
            "2026-10-14 12:00 reminder Czwarte",
            "2026-10-14 due Pierwsze (todo)",
            "2026-10-14 due Trzecie (todo)",
        ]
    );
}

#[test]
fn titles() {
    let long = "ź".repeat(150);
    let rows: &[(&str, String, String)] = &[
        (
            "plain text",
            "- [ ] Zadzwonić do **[[Ludzie/Łucja|Łucji]]** #praca 📅 2026-10-14".into(),
            "Zadzwonić do Łucji #praca".into(),
        ),
        (
            "empty task text",
            "- [ ] 📅 2026-10-14".into(),
            "Notatka".into(),
        ),
        (
            "bare reminder bullet",
            "- ⏰ 2026-10-14 09:00".into(),
            "Notatka".into(),
        ),
        (
            "long titles are not elided",
            format!("- {long} ⏰ 2026-10-14 09:00"),
            long.clone(),
        ),
    ];
    for (name, content, title) in rows {
        let items = calendar_of_content(content);
        assert_eq!(items.len(), 1, "{name}");
        assert_eq!(&items[0].title, title, "{name}");
    }
}

/// One block of `reminders` reminders in a text that grows with them (20 000 words for 3 000),
/// spread over October 2026 (100 a day).
fn huge_block(reminders: i64) -> String {
    let mut content =
        "- ".to_owned() + &"słowo ".repeat(usize::try_from(reminders).unwrap() * 20 / 3);
    for i in 0..reminders {
        let at = date(2026, 10, (1 + i / 100) as i8).at(8, 0, 0, 0)
            + jiff::SignedDuration::from_secs(60 * (i % 100));
        content += &format!(
            "⏰ {} {:02}:{:02} ",
            brulion_dates::iso_date(at.date()),
            at.hour(),
            at.minute()
        );
    }
    content
}

/// Linear, not quadratic, in the number of reminders of one block. No wall-clock limit (a shared
/// runner is slow by an unknown factor, 4 s against 1 s on 2026-12-06): the same process times the
/// calendar of 750 and of 3 000 reminders, each the fastest of a few runs (a pause of the runner
/// hits one run, not all), and the larger may take at most twice the 4× of linear time — a
/// quadratic calendar takes 16×.
#[test]
fn many_reminders_in_one_huge_block() {
    const SMALL: i64 = 750;
    const LARGE: i64 = 3_000;
    const RUNS: usize = 5;
    let small = index_of(&files(&[("Mały.md", &huge_block(SMALL))]));
    let large = index_of(&files(&[("Duży.md", &huge_block(LARGE))]));
    let mut fastest_small = std::time::Duration::MAX;
    let mut fastest_large = std::time::Duration::MAX;
    let mut items = Vec::new();
    for _ in 0..RUNS {
        let start = Instant::now();
        let found = calendar_items(&small, date(2026, 10, 1), date(2026, 10, 31));
        fastest_small = fastest_small.min(start.elapsed());
        assert_eq!(found.len(), usize::try_from(SMALL).unwrap());
        let start = Instant::now();
        items = calendar_items(&large, date(2026, 10, 1), date(2026, 10, 31));
        fastest_large = fastest_large.min(start.elapsed());
    }
    // (Under a millisecond the clock's resolution and the allocator decide, not the algorithm.)
    let floor = std::time::Duration::from_millis(1);
    assert!(
        fastest_large < 8 * fastest_small.max(floor),
        "750 reminders took {fastest_small:?}, 3 000 took {fastest_large:?}: not linear"
    );
    assert_eq!(items.len(), 3_000);
    assert!(items[0].title.starts_with("słowo słowo"));
}

#[test]
fn nested_bare_bullet() {
    let content = lines(&[
        "- [x] Leki ✅ 2026-10-13",
        "  - ⏰ 2026-10-14 08:00 🔁 every day",
        "    - ⏰ 2026-10-14 08:10",
    ]);
    assert_eq!(
        describe(&calendar_of_in(
            &content,
            date(2026, 10, 14),
            date(2026, 10, 14)
        )),
        [
            "2026-10-14 08:00 reminder Leki (done) 🔁",
            "2026-10-14 08:10 reminder Leki (done)"
        ]
    );
}

#[test]
fn ignored_page_tasks() {
    let ignored = lines(&[
        "zadania:: ignoruj",
        "",
        "- [ ] Mleko 📅 2026-10-14",
        "- Zadzwonić ⏰ 2026-10-14 18:00",
    ]);
    assert_eq!(
        describe(&calendar_of_in(
            &ignored,
            date(2026, 10, 14),
            date(2026, 10, 14)
        )),
        ["2026-10-14 18:00 reminder Zadzwonić"]
    );
    assert_eq!(
        describe(&calendar_of_in(
            "- [ ] Mleko 📅 2026-10-14",
            date(2026, 10, 14),
            date(2026, 10, 14)
        )),
        ["2026-10-14 due Mleko (todo)"]
    );
}

#[test]
fn journals_only() {
    let list: Vec<(String, String)> = (1..=31)
        .map(|d| (format!("journals/2026-10-{d:02}.md"), "- wpis".to_owned()))
        .collect();
    let items = calendar_of(&list, date(2026, 10, 10), date(2026, 10, 19));
    assert_eq!(items.len(), 10);
    for (i, item) in items.iter().enumerate() {
        assert_eq!(item.kind, CalendarKind::Journal);
        assert_eq!(
            item.date,
            date(2026, 10, 10)
                .checked_add(jiff::Span::new().days(i as i64))
                .unwrap()
        );
    }
}
