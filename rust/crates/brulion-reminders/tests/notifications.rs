//! `tst_reminders_notifications`: upcoming_notifications(), notifications_between(), ids and
//! native ids.

mod common;

use std::collections::HashSet;
use std::time::Instant;

use brulion_dates::UiLocale;
use brulion_markdown::{TaskStatus, VaultConfig};
use brulion_reminders::*;
use common::*;
use jiff::ZonedDateTime;
use jiff::civil::{date, time};
use jiff::tz::{Offset, TimeZone};

fn now() -> ZonedDateTime {
    dt(2026, 10, 14, 8, 0)
}

fn upcoming_full(
    files: &Files,
    now: &ZonedDateTime,
    horizon: i32,
    max: i32,
    locale: UiLocale,
) -> Upcoming {
    upcoming_notifications(&index_of(files), now, horizon, max, locale)
}

fn upcoming(files: &Files) -> Vec<ScheduledNotification> {
    upcoming_full(files, &now(), 14, 64, UiLocale::Polish).notifications
}

fn upcoming_of_at(content: &str, now: &ZonedDateTime, horizon: i32) -> Vec<ScheduledNotification> {
    upcoming_full(
        &files(&[("Notatka.md", content)]),
        now,
        horizon,
        64,
        UiLocale::Polish,
    )
    .notifications
}

fn upcoming_of(content: &str) -> Vec<ScheduledNotification> {
    upcoming_of_at(content, &now(), 14)
}

fn with_title(list: &[ScheduledNotification], title: &str) -> Vec<ScheduledNotification> {
    list.iter().filter(|n| n.title == title).cloned().collect()
}

#[test]
fn fixture_vault() {
    let list = upcoming(&vault());
    // 1 parcel + 1 alarm + 1 date-only + 15 daily + 4 weekly + 1 painting + 1 (@…) = 24.
    assert_eq!(list.len(), 24);
    let expected = [
        "2026-10-14 08:00 Łyknąć witaminy",
        "2026-10-14 17:30 Odebrać paczkę",
        "2026-10-15 06:30 Pobudka na lotnisko",
        "2026-10-15 08:00 Łyknąć witaminy",
        "2026-10-15 12:00 Malowanie salonu",
        "2026-10-16 08:00 Łyknąć witaminy",
        "2026-10-16 09:00 Bez godziny",
        "2026-10-16 18:00 Siłownia z Łukaszem",
        "2026-10-17 08:00 Łyknąć witaminy",
        "2026-10-18 08:00 Łyknąć witaminy",
        "2026-10-19 08:00 Łyknąć witaminy",
        "2026-10-19 18:00 Siłownia z Łukaszem",
        "2026-10-20 07:30 Spotkanie z ekipą",
        "2026-10-20 08:00 Łyknąć witaminy",
    ];
    let k = keys(&list);
    assert_eq!(k[..expected.len()], expected);
    assert_eq!(k.last().unwrap(), "2026-10-28 08:00 Łyknąć witaminy");
    assert_eq!(with_title(&list, "Łyknąć witaminy").len(), 15);
    assert_eq!(with_title(&list, "Siłownia z Łukaszem").len(), 4);
    for n in &list {
        for word in ["hydraulika", "Anulowane", "Wczorajsze", "w kodzie"] {
            assert!(!n.title.contains(word), "{}", n.title);
        }
        assert_eq!(n.ring_minutes, DEFAULT_RING_MINUTES);
    }
}

#[test]
fn fields() {
    let list = upcoming(&vault());
    let parcel = &with_title(&list, "Odebrać paczkę")[0];
    assert_eq!(parcel.path, "journals/2026-10-14.md");
    assert_eq!(parcel.line, 0);
    assert_eq!(parcel.at, dt(2026, 10, 14, 17, 30));
    assert!(!parcel.alarm);
    assert_eq!(parcel.body, "2026-10-14 · termin: dziś");
    let alarm = &with_title(&list, "Pobudka na lotnisko")[0];
    assert!(alarm.alarm);
    assert_eq!(alarm.line, 3);
    assert_eq!(alarm.body, "2026-10-14");
    let painting = &with_title(&list, "Malowanie salonu")[0];
    assert_eq!(painting.body, "Dom · termin: jutro");
    assert_eq!(painting.path, "Projekty/Dom.md");
    let compat = &with_title(&list, "Spotkanie z ekipą")[0];
    assert_eq!(compat.at, dt(2026, 10, 20, 7, 30));
    assert_eq!(compat.line, 1);
    assert!(!compat.alarm);
    assert_eq!(
        with_title(&list, "Bez godziny")[0].at,
        dt(2026, 10, 16, 9, 0)
    );
}

#[test]
fn english_body() {
    let list = upcoming_full(&vault(), &now(), 14, 64, UiLocale::English).notifications;
    assert_eq!(
        with_title(&list, "Odebrać paczkę")[0].body,
        "2026-10-14 · due today"
    );
    assert_eq!(
        with_title(&list, "Malowanie salonu")[0].body,
        "Dom · due tomorrow"
    );
}

#[test]
fn due_with_time() {
    let list = upcoming_of("- [ ] Oddać raport 📅 2026-10-20 15:00 ⏰ 2026-10-20 09:00");
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].body, "Notatka · termin: dziś 15:00");
}

#[test]
fn configured_default_time() {
    let config = VaultConfig {
        default_reminder_time: time(7, 15, 0, 0),
        ..VaultConfig::default()
    };
    let mut index = brulion_index::VaultIndex::new(config);
    index.set_time_zone(warsaw());
    fill(&mut index, &vault());
    let list = upcoming_notifications(&index, &now(), 14, 64, UiLocale::Polish).notifications;
    assert_eq!(
        with_title(&list, "Bez godziny")[0].at,
        dt(2026, 10, 16, 7, 15)
    );
}

#[test]
fn window() {
    let rows: &[(&str, ZonedDateTime, i32, bool)] = &[
        ("exactly now", dt(2026, 10, 14, 8, 0), 14, true),
        (
            "59 s ago (grace minute)",
            dts(2026, 10, 14, 8, 0, 59, 0),
            14,
            true,
        ),
        ("60 s ago", dts(2026, 10, 14, 8, 1, 0, 0), 14, true),
        ("61 s ago", dts(2026, 10, 14, 8, 1, 1, 0), 14, false),
        ("yesterday", dt(2026, 10, 15, 8, 0), 14, false),
        ("at the horizon", dt(2026, 10, 4, 8, 0), 10, true),
        ("just beyond the horizon", dt(2026, 10, 4, 7, 59), 10, false),
        ("horizon 0, now", dt(2026, 10, 14, 8, 0), 0, true),
        ("horizon 0, later", dt(2026, 10, 14, 7, 0), 0, false),
        ("negative horizon = 0", dt(2026, 10, 14, 8, 0), -5, true),
    ];
    for (name, now, horizon, included) in rows {
        let list = upcoming_of_at("- Termin ⏰ 2026-10-14 08:00", now, *horizon);
        assert_eq!(list.len(), usize::from(*included), "{name}");
    }
}

#[test]
fn done_and_cancelled_skipped() {
    let rows = [
        ("todo", "- [ ] Zadanie ⏰ 2026-10-14 12:00", 1),
        ("doing", "- [/] Zadanie ⏰ 2026-10-14 12:00", 1),
        ("deferred", "- [>] Zadanie ⏰ 2026-10-14 12:00", 1),
        ("done", "- [x] Zadanie ⏰ 2026-10-14 12:00", 0),
        ("done X", "- [X] Zadanie ⏰ 2026-10-14 12:00", 0),
        ("cancelled", "- [-] Zadanie ⏰ 2026-10-14 12:00", 0),
        ("Logseq DONE", "- DONE Zadanie ⏰ 2026-10-14 12:00", 0),
        (
            "Logseq CANCELED",
            "- CANCELED Zadanie ⏰ 2026-10-14 12:00",
            0,
        ),
        ("Logseq LATER", "- LATER Zadanie ⏰ 2026-10-14 12:00", 1),
        (
            "done recurring",
            "- [x] Zadanie 🔁 every day ⏰ 2026-10-14 12:00",
            0,
        ),
        ("paragraph", "Akapit ⏰ 2026-10-14 12:00", 1),
        ("heading", "# Nagłówek ⏰ 2026-10-14 12:00", 1),
        ("inline code", "- Kod `⏰ 2026-10-14 12:00`", 0),
        ("fenced code", "```\n⏰ 2026-10-14 12:00\n```", 0),
        ("hidden comment", "- Zadanie %%⏰ 2026-10-14 12:00%%", 0),
        ("malformed date", "- Zadanie ⏰ 2026-13-45 12:00", 0),
    ];
    for (name, content, count) in rows {
        assert_eq!(upcoming_of(content).len(), count, "{name}");
    }
}

#[test]
fn recurring_daily() {
    let list = upcoming_of_at("- [ ] Leki 🔁 codziennie ⏰ 2026-10-01 21:00", &now(), 3);
    assert_eq!(
        keys(&list),
        [
            "2026-10-14 21:00 Leki",
            "2026-10-15 21:00 Leki",
            "2026-10-16 21:00 Leki"
        ]
    );
    let ids: HashSet<_> = list.iter().map(|n| n.id.clone()).collect();
    assert_eq!(ids.len(), 3);
}

#[test]
fn recurring_weekly() {
    let list = upcoming_of_at(
        "- Basen 🔁 co tydzień w poniedziałek, piątek ⏰ 2026-10-05 07:00",
        &now(),
        14,
    );
    assert_eq!(
        keys(&list),
        [
            "2026-10-16 07:00 Basen",
            "2026-10-19 07:00 Basen",
            "2026-10-23 07:00 Basen",
            "2026-10-26 07:00 Basen"
        ]
    );
}

#[test]
fn recurring_variants() {
    let rows: &[(&str, &str, i32, &[&str])] = &[
        (
            "every weekday",
            "- Praca 🔁 every weekday ⏰ 2026-10-16 09:00",
            8,
            &["2026-10-16", "2026-10-19", "2026-10-20", "2026-10-21"],
        ),
        (
            "every 2 days",
            "- Podlać 🔁 co 2 dni ⏰ 2026-10-13 10:00",
            6,
            &["2026-10-15", "2026-10-17", "2026-10-19"],
        ),
        (
            "monthly, last day",
            "- Czynsz 🔁 every month on the last ⏰ 2026-09-30 10:00",
            60,
            &["2026-10-31", "2026-11-30"],
        ),
        (
            "when done is ignored",
            "- [ ] Fryzjer 🔁 every day when done ⏰ 2026-10-13 10:00",
            1,
            &["2026-10-14"],
        ),
        (
            "anchor in the future",
            "- Urlop 🔁 every day ⏰ 2026-10-20 10:00",
            8,
            &["2026-10-20", "2026-10-21"],
        ),
        (
            "invalid rule = one-off",
            "- Dziwne 🔁 every month on the 2nd Tuesday ⏰ 2026-10-15 10:00",
            30,
            &["2026-10-15"],
        ),
        (
            "invalid rule, past",
            "- Dziwne 🔁 co jakiś czas ⏰ 2026-10-10 10:00",
            30,
            &[],
        ),
        (
            "Logseq repeater",
            "- TODO Podlać kwiaty ⏰ 2026-10-14 19:00\n  SCHEDULED: <2026-10-14 Wed .+1d>",
            2,
            &["2026-10-14", "2026-10-15"],
        ),
        (
            "recurring task rule on the line",
            "- [ ] Faktura 📅 2026-10-20 🔁 co miesiąc ⏰! 2026-10-19 08:00",
            40,
            &["2026-10-19", "2026-11-19"],
        ),
    ];
    for (name, content, horizon, dates) in rows {
        let got: Vec<String> = upcoming_of_at(content, &now(), *horizon)
            .iter()
            .map(|n| brulion_dates::iso_date(n.at.date()))
            .collect();
        assert_eq!(got, *dates, "{name}");
    }
}

#[test]
fn recurring_task_keeps_offset() {
    let rows: &[(&str, &str, i32, &[&str])] = &[
        (
            "monthly on the 15th, the evening before",
            "- [ ] Czynsz 📅 2026-10-15 🔁 co miesiąc 15. ⏰ 2026-10-14 18:00",
            60,
            &["2026-10-14 18:00", "2026-11-14 18:00"],
        ),
        (
            "Monday and Friday, the evening before",
            "- [ ] Basen 🔁 every week on Monday, Friday 📅 2026-10-16 ⏰ 2026-10-15 20:00",
            12,
            &[
                "2026-10-15 20:00",
                "2026-10-18 20:00",
                "2026-10-22 20:00",
                "2026-10-25 20:00",
            ],
        ),
        (
            "scheduled is the reference without a due date",
            "- [ ] Raport 🔁 every month on the last ⏳ 2026-10-31 ⏰ 2026-10-30 09:00",
            80,
            &["2026-10-30 09:00", "2026-11-29 09:00", "2026-12-30 09:00"],
        ),
        (
            "start is the reference without due or scheduled",
            "- [ ] Kurs 🔁 every week on Monday 🛫 2026-10-19 ⏰ 2026-10-18 19:00",
            12,
            &["2026-10-18 19:00", "2026-10-25 19:00"],
        ),
        (
            "Logseq DEADLINE is the reference",
            "- TODO Basen ⏰ 2026-10-15 20:00\n  DEADLINE: <2026-10-16 Fri .+1w>",
            9,
            &["2026-10-15 20:00", "2026-10-22 20:00"],
        ),
        (
            "several reminders, each with its own distance",
            "- [ ] Wywóz 📅 2026-10-16 🔁 every month on the 16th ⏰ 2026-10-15 19:00 ⏰ 2026-10-16 07:00",
            40,
            &[
                "2026-10-15 19:00",
                "2026-10-16 07:00",
                "2026-11-15 19:00",
                "2026-11-16 07:00",
            ],
        ),
        (
            "rule on a later line of a one-off task",
            "- [ ] Zadanie 📅 2026-10-16\n  przypomnij 🔁 every week on Friday ⏰ 2026-10-15 07:00",
            10,
            &["2026-10-15 07:00", "2026-10-16 07:00", "2026-10-23 07:00"],
        ),
    ];
    for (name, content, horizon, expected) in rows {
        let got: Vec<String> = upcoming_of_at(content, &now(), *horizon)
            .iter()
            .map(|n| minute(&n.at))
            .collect();
        assert_eq!(got, *expected, "{name}");
    }
}

#[test]
fn recurring_task_matches_completion() {
    let content = "- [ ] Czynsz 📅 2026-10-15 🔁 co miesiąc 15. ⏰ 2026-10-14 18:00\n";
    let at = dt(2026, 10, 14, 19, 0);
    let before = upcoming_of_at(content, &at, 60);
    let completed =
        brulion_markdown::edit::set_task_status(content, 0, TaskStatus::Done, date(2026, 10, 14));
    assert!(completed.contains("⏰ 2026-11-14 18:00"), "{completed}");
    let after = upcoming_of_at(&completed, &at, 60);
    assert_eq!(keys(&after), keys(&before));
    assert_eq!(after[0].id, before[0].id);
}

#[test]
fn stable_ids() {
    let content = lines(&[
        "- [ ] Leki 🔁 every day ⏰ 2026-10-14 21:00",
        "- Zażółć gęślą jaźń ⏰ 2026-10-15 10:00",
    ]);
    let before = upcoming_of_at(&content, &now(), 2);
    let shifted = upcoming_of_at(&format!("# Nagłówek\n\nWstęp\n\n{content}"), &now(), 2);
    assert_eq!(shifted.len(), before.len());
    for (s, b) in shifted.iter().zip(&before) {
        assert_eq!(s.id, b.id);
        assert_eq!(s.native_id, b.native_id);
        assert_eq!(s.line, b.line + 4);
    }
    assert_eq!(
        keys(&before),
        [
            "2026-10-14 21:00 Leki",
            "2026-10-15 10:00 Zażółć gęślą jaźń",
            "2026-10-15 21:00 Leki"
        ]
    );
    let later = upcoming_of_at(&content, &dt(2026, 10, 14, 22, 0), 2);
    assert_eq!(later[0].at, dt(2026, 10, 15, 10, 0));
    assert_eq!(later[0].id, before[1].id);
    assert_eq!(
        upcoming_of("- Zażółć gęślą jaźń ⏰ 2026-10-15 10:00")[0].id,
        before[1].id
    );
    assert_ne!(
        upcoming_of("- Zażółć gęślą jaźń! ⏰ 2026-10-15 10:00")[0].id,
        before[1].id
    );
    assert_ne!(
        upcoming_of("- Zażółć gęślą jaźń ⏰ 2026-10-15 10:01")[0].id,
        before[1].id
    );
    let other = upcoming(&files(&[(
        "Inna.md",
        "- Zażółć gęślą jaźń ⏰ 2026-10-15 10:00",
    )]));
    assert_ne!(other[0].id, before[1].id);
}

#[test]
fn id_format() {
    let id = notification_id(
        "a/Notatka.md",
        &dts(2026, 10, 15, 9, 30, 45, 0),
        "Zażółć",
        &warsaw(),
    );
    let key = format!(
        "a/Notatka.md|2026-10-15T09:30|{}",
        brulion_text::content_hash("Zażółć")
    );
    assert_eq!(id, brulion_text::fnv1a64_hex(key.as_bytes()));
    assert_eq!(id.len(), 16);
    assert_eq!(
        upcoming_of("- Zażółć ⏰ 2026-10-15 09:30")[0].id,
        notification_id("Notatka.md", &dt(2026, 10, 15, 9, 30), "Zażółć", &warsaw())
    );
}

#[test]
fn native_ids_unique() {
    let many: Vec<String> = (0..1000)
        .map(|i| format!("- Przypomnienie nr {i} ⏰ 2026-10-14 12:00"))
        .collect();
    let index = index_of(&files(&[("Dużo.md", &many.join("\n"))]));
    let list = upcoming_notifications(&index, &now(), 14, 2000, UiLocale::Polish).notifications;
    assert_eq!(list.len(), 1000);
    let mut seen = HashSet::new();
    let mut ids = HashSet::new();
    for n in &list {
        assert!(n.native_id > 0);
        seen.insert(n.native_id);
        ids.insert(n.id.clone());
    }
    assert_eq!(seen.len(), 1000);
    assert_eq!(ids.len(), 1000);
}

#[test]
fn native_id_probing() {
    let mut list: Vec<ScheduledNotification> = ["abc", "abc", "abc", "xyz"]
        .iter()
        .map(|id| ScheduledNotification::new(*id, now()))
        .collect();
    assert_native_ids(&mut list);
    let base = native_id_for("abc");
    assert_eq!(base, (brulion_text::fnv1a64(b"abc") & 0x7FFF_FFFF) as i32);
    assert_eq!(list[0].native_id, base);
    assert_eq!(list[1].native_id, base + 1);
    assert_eq!(list[2].native_id, base + 2);
    assert_eq!(list[3].native_id, native_id_for("xyz"));
    let set = |v: &[i32]| v.iter().copied().collect::<HashSet<i32>>();
    assert_eq!(probe_native_id(5, &set(&[])), 5);
    assert_eq!(probe_native_id(5, &set(&[5, 6])), 7);
    assert_eq!(probe_native_id(0x7FFF_FFFF, &set(&[0x7FFF_FFFF])), 1);
    assert_eq!(probe_native_id(0x7FFF_FFFF, &set(&[0x7FFF_FFFF, 1, 2])), 3);
    assert_eq!(probe_native_id(0, &set(&[])), 1);
    assert_eq!(probe_native_id(-7, &set(&[1])), 2);
}

fn assert_native_ids(list: &mut [ScheduledNotification]) {
    assign_native_ids(list);
}

#[test]
fn max_and_dropped() {
    let five = upcoming_full(&vault(), &now(), 14, 5, UiLocale::Polish);
    assert_eq!(five.notifications.len(), 5);
    assert_eq!(five.dropped, 19);
    assert_eq!(keys(&five.notifications), keys(&upcoming(&vault()))[..5]);
    let zero = upcoming_full(&vault(), &now(), 14, 0, UiLocale::Polish);
    assert_eq!(zero.notifications.len(), 0);
    assert_eq!(zero.dropped, 24);
    assert_eq!(
        upcoming_full(&vault(), &now(), 14, -1, UiLocale::Polish)
            .notifications
            .len(),
        0
    );
    assert_eq!(
        upcoming_full(&vault(), &now(), 14, 100, UiLocale::Polish).dropped,
        0
    );
}

#[test]
fn sorted_by_time_then_id() {
    let list = upcoming_of(&lines(&[
        "- Zet ⏰ 2026-10-14 12:00",
        "- Alfa ⏰ 2026-10-14 12:00",
        "- Wcześniej ⏰ 2026-10-14 11:59",
    ]));
    assert_eq!(list.len(), 3);
    assert_eq!(list[0].title, "Wcześniej");
    assert!(list[1].id < list[2].id);
}

#[test]
fn duplicates_merged() {
    let list = upcoming_of("- Pobudka ⏰ 2026-10-14 12:00 ⏰! 2026-10-14 12:00");
    assert_eq!(list.len(), 1);
    assert!(list[0].alarm);
    assert_eq!(
        upcoming_of("- Dwa ⏰ 2026-10-14 12:00 ⏰ 2026-10-14 13:00").len(),
        2
    );
}

#[test]
fn titles() {
    let rows = [
        (
            "tokens stripped",
            "- [ ] Kupić mleko 📅 2026-10-14 ⏫ #zakupy ⏰ 2026-10-14 12:00 ^abc123",
            "Kupić mleko #zakupy",
        ),
        (
            "wiki alias",
            "- Spotkanie z [[Jan Kowalski|Jankiem]] ⏰ 2026-10-14 12:00",
            "Spotkanie z Jankiem",
        ),
        (
            "wiki heading",
            "- Czytaj [[Projekty/Dom#Plan]] ⏰ 2026-10-14 12:00",
            "Czytaj Projekty/Dom > Plan",
        ),
        (
            "markdown link and url",
            "- Zobacz [stronę](https://example.com) i https://brulion.app ⏰ 2026-10-14 12:00",
            "Zobacz stronę i https://brulion.app",
        ),
        (
            "emphasis",
            "- **Ważne** ==bardzo== ~~nie~~ `kod` i 2*3 ⏰ 2026-10-14 12:00",
            "Ważne bardzo nie kod i 2*3",
        ),
        (
            "block ref",
            "- Patrz ((plan01)) ⏰ 2026-10-14 12:00\n\nPlan **remontu** ^plan01",
            "Patrz Plan remontu",
        ),
        (
            "unknown block ref",
            "- Patrz ((brak)) ⏰ 2026-10-14 12:00",
            "Patrz ((brak))",
        ),
        (
            "multi-line block",
            "- Pierwsza linia ⏰ 2026-10-14 12:00\n  druga   linia",
            "Pierwsza linia druga linia",
        ),
        ("empty text: page title", "- ⏰ 2026-10-14 12:00", "Notatka"),
        (
            "empty task: page title",
            "- [ ] ⏰ 2026-10-14 12:00",
            "Notatka",
        ),
        (
            "diacritics",
            "- Zażółć gęślą jaźń ĄĆĘŁŃÓŚŹŻ ⏰ 2026-10-14 12:00",
            "Zażółć gęślą jaźń ĄĆĘŁŃÓŚŹŻ",
        ),
        (
            "code spans kept verbatim",
            "- Uruchom `__init__` i `a**b**c` ⏰ 2026-10-14 12:00",
            "Uruchom __init__ i a**b**c",
        ),
        (
            "double backtick span",
            "- Znak ``a ` b`` ⏰ 2026-10-14 12:00",
            "Znak a ` b",
        ),
        (
            "intraword underscores",
            "- Plik snake__case__name.py ⏰ 2026-10-14 12:00",
            "Plik snake__case__name.py",
        ),
        (
            "nested emphasis",
            "- **==Pilne==** i ~~**stare**~~ ⏰ 2026-10-14 12:00",
            "Pilne i stare",
        ),
        (
            "urls kept verbatim",
            "- Pobierz https://example.com/?t=YWJj==&s=ZGVm== i <https://x.pl/**a**> ⏰ 2026-10-14 12:00",
            "Pobierz https://example.com/?t=YWJj==&s=ZGVm== i https://x.pl/**a**",
        ),
        (
            "link texts without markup",
            "- Zobacz [**ważne**](https://example.com/a==b==c) i [[Strona|==Ala==]] ⏰ 2026-10-14 12:00",
            "Zobacz ważne i Ala",
        ),
        (
            "page names kept verbatim",
            "- Czytaj [[__init__]] ⏰ 2026-10-14 12:00",
            "Czytaj __init__",
        ),
        (
            "unmatched markers",
            "- 2 ** 3 == 8 i a**b ⏰ 2026-10-14 12:00",
            "2 ** 3 == 8 i a**b",
        ),
    ];
    for (name, content, title) in rows {
        let list = upcoming_of(content);
        assert_eq!(list.len(), 1, "{name}");
        assert_eq!(list[0].title, title, "{name}");
    }
}

#[test]
fn plain_text_is_linear() {
    let text = "**a ".repeat(50_000);
    let start = Instant::now();
    let plain = plain_text(&text, None);
    assert!(
        start.elapsed().as_millis() < 2000,
        "plain_text took {:?}",
        start.elapsed()
    );
    assert_eq!(plain, text.trim());
}

#[test]
fn many_reminders_in_one_huge_block() {
    let mut content = "- ".to_owned() + &"słowo ".repeat(20_000);
    for i in 0..5_000i64 {
        let day = date(2026, 10, 14)
            .checked_add(jiff::Span::new().days(i / 600))
            .unwrap();
        let at = day.at(8, 0, 0, 0) + jiff::SignedDuration::from_secs(60 * (i % 600));
        content += &format!(
            "⏰ {} {:02}:{:02} ",
            brulion_dates::iso_date(at.date()),
            at.hour(),
            at.minute()
        );
    }
    let index = index_of(&files(&[("Duży.md", &content)]));
    assert_eq!(index.note("Duży.md").unwrap().reminders.len(), 5_000);
    let start = Instant::now();
    let list = upcoming_notifications(&index, &now(), 14, 1000, UiLocale::Polish).notifications;
    assert!(
        start.elapsed().as_millis() < 2000,
        "took {:?}",
        start.elapsed()
    );
    assert_eq!(list.len(), 1000);
    assert_eq!(list[0].title.encode_utf16().count(), MAX_TITLE_LENGTH);
}

#[test]
fn block_ref_text_is_bounded() {
    let big = "ż".repeat(20_000);
    let refs = "((duzy)) ".repeat(2_000);
    let index = index_of(&files(&[
        ("Duży.md", &format!("{big} ^duzy")),
        ("a.md", &format!("- {refs}⏰ 2026-10-14 12:00")),
    ]));
    let plain = plain_text(&index.note("a.md").unwrap().blocks[0].text, Some(&index));
    let units = plain.encode_utf16().count();
    assert!(units < 2_000 * (MAX_TITLE_LENGTH + 2), "{units}");
    assert!(plain.starts_with(&("ż".repeat(MAX_TITLE_LENGTH - 1) + "…")));
    let list = upcoming_notifications(&index, &now(), 14, 64, UiLocale::Polish).notifications;
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].title.encode_utf16().count(), MAX_TITLE_LENGTH);
}

#[test]
fn long_title_elided() {
    let list = upcoming_of(&format!("- {} ⏰ 2026-10-14 12:00", "ż".repeat(200)));
    let title = &list[0].title;
    assert_eq!(title.encode_utf16().count(), MAX_TITLE_LENGTH);
    assert!(title.ends_with('…'));
    assert_eq!(title.trim_end_matches('…'), "ż".repeat(119));
    // Never split a surrogate pair.
    let cut = &upcoming_of(&format!("- {} ⏰ 2026-10-14 12:00", "😀".repeat(100)))[0].title;
    let units: Vec<u16> = cut.encode_utf16().collect();
    assert!(units.len() <= MAX_TITLE_LENGTH);
    assert!(cut.ends_with('…'));
    assert!((0xDC00..0xE000).contains(&units[units.len() - 2]));
    assert_eq!(elide("abc def", 5), "abc…");
    assert_eq!(elide("abc", 3), "abc");
    assert_eq!(elide("abc", 0), "");
}

#[test]
fn bare_bullet_belongs_to_parent() {
    let content = lines(&[
        "- [ ] Leki 🔁 every day ⏰ 2026-10-13 08:00",
        "\t- ⏰ 2026-10-14 08:10",
        "- Akapit **nadrzędny**",
        "  - ⏰! 2026-10-14 09:00",
    ]);
    assert_eq!(
        keys(&upcoming_of_at(&content, &now(), 0)),
        ["2026-10-14 08:00 Leki"]
    );
    let day = upcoming_of_at(&content, &now(), 1);
    assert_eq!(
        keys(&day),
        [
            "2026-10-14 08:00 Leki",
            "2026-10-14 08:10 Leki",
            "2026-10-14 09:00 Akapit nadrzędny",
            "2026-10-15 08:00 Leki"
        ]
    );
    assert_eq!(day[1].line, 1);
    assert_ne!(day[1].id, day[0].id);
    assert!(day[2].alarm);
    let done = content.replace("- [ ] Leki", "- [x] Leki");
    assert_eq!(
        keys(&upcoming_of_at(&done, &now(), 1)),
        ["2026-10-14 09:00 Akapit nadrzędny"]
    );
}

#[test]
fn nested_bare_bullets() {
    let content = lines(&[
        "- [ ] Leki",
        "  - ⏰ 2026-10-14 08:00 🔁 every day",
        "    - ⏰ 2026-10-14 08:10",
    ]);
    assert_eq!(
        keys(&upcoming_of_at(&content, &now(), 1)),
        [
            "2026-10-14 08:00 Leki",
            "2026-10-14 08:10 Leki",
            "2026-10-15 08:00 Leki"
        ]
    );
    assert!(upcoming_of_at(&content.replace("- [ ]", "- [x]"), &now(), 1).is_empty());
}

#[test]
fn task_line() {
    let rows: &[(&str, String, &[i64])] = &[
        (
            "task",
            "- [ ] Zadzwonić do Żanety ⏰ 2026-10-14 09:00".into(),
            &[0],
        ),
        (
            "below a heading",
            lines(&["# Dom", "", "- [/] Pomalować ścianę ⏰ 2026-10-14 09:00"]),
            &[2],
        ),
        (
            "logseq",
            "- TODO Kupić żółty ser ⏰ 2026-10-14 09:00".into(),
            &[0],
        ),
        (
            "continuation line",
            lines(&["- [ ] Napisać raport", "  dla Łucji ⏰ 2026-10-14 09:00"]),
            &[0],
        ),
        (
            "nested task",
            lines(&[
                "- Projekt źródłowy",
                "  - [ ] Ułożyć plan ⏰ 2026-10-14 09:00",
            ]),
            &[1],
        ),
        (
            "bare bullet under a task",
            lines(&["- [ ] Leki", "  - ⏰ 2026-10-14 09:00"]),
            &[0],
        ),
        (
            "nested bare bullets",
            lines(&[
                "- Wstęp",
                "- [ ] Leki",
                "  - ⏰ 2026-10-14 09:00 🔁 every day",
                "    - ⏰ 2026-10-14 09:10",
            ]),
            &[1, 1],
        ),
        (
            "recurring task",
            lines(&[
                "Wstęp",
                "",
                "- [ ] Łyknąć witaminy 🔁 every day ⏰ 2026-10-10 12:00",
            ]),
            &[2],
        ),
        (
            "plain bullet",
            "- Kupić chleb ⏰ 2026-10-14 09:00".into(),
            &[-1],
        ),
        (
            "paragraph",
            "Akapit o źrebaku ⏰ 2026-10-14 09:00".into(),
            &[-1],
        ),
        (
            "bare bullet under a plain item",
            lines(&["- Akapit", "  - ⏰ 2026-10-14 09:00"]),
            &[-1],
        ),
        (
            "bare bullet in a quote",
            lines(&[
                "- [ ] Zadanie obok",
                "",
                "> Cytat o zadaniu",
                "> - ⏰ 2026-10-14 09:00",
            ]),
            &[-1],
        ),
        (
            "child with text under a task",
            lines(&["- [ ] Zadanie", "  - Osobna notatka ⏰ 2026-10-14 09:00"]),
            &[-1],
        ),
        (
            "crlf",
            "Wstęp\r\n\r\n- [ ] Żółw ⏰ 2026-10-14 09:00\r\n- Ćma ⏰ 2026-10-14 10:00\r\n".into(),
            &[2, -1],
        ),
    ];
    for (name, content, expected) in rows {
        let actual: Vec<i64> = upcoming_of_at(content, &now(), 1)
            .iter()
            .filter(|n| n.at.date() == TODAY)
            .map(|n| n.task_line.map_or(-1, |l| l as i64))
            .collect();
        assert_eq!(actual, *expected, "{name}");
    }
}

#[test]
fn bare_bullet_in_quote_is_independent() {
    assert_eq!(
        keys(&upcoming_of("> Cytat o zadaniu\n> - ⏰ 2026-10-14 12:00")),
        ["2026-10-14 12:00 Notatka"]
    );
}

#[test]
fn child_with_text_is_independent() {
    let content = lines(&[
        "- [x] Gotowe zadanie",
        "  - Osobna notatka ⏰ 2026-10-14 12:00",
    ]);
    assert_eq!(
        keys(&upcoming_of(&content)),
        ["2026-10-14 12:00 Osobna notatka"]
    );
}

#[test]
fn notifications_between_window() {
    let index = index_of(&vault());
    let list = notifications_between(
        &index,
        &dt(2026, 10, 13, 0, 0),
        &dt(2026, 10, 14, 23, 59),
        UiLocale::Polish,
    );
    let mut got = keys(&list);
    got.sort();
    assert_eq!(
        got,
        [
            "2026-10-13 08:00 Wczorajsze przypomnienie",
            "2026-10-13 08:00 Łyknąć witaminy",
            "2026-10-14 08:00 Łyknąć witaminy",
            "2026-10-14 17:30 Odebrać paczkę"
        ]
    );
    assert!(list.iter().all(|n| n.native_id > 0));
    assert!(
        notifications_between(
            &index,
            &dt(2026, 10, 15, 0, 0),
            &dt(2026, 10, 14, 0, 0),
            UiLocale::Polish
        )
        .is_empty()
    );
    // (An invalid QDateTime has no counterpart: a ZonedDateTime is always valid.)
}

#[test]
fn empty_and_invalid() {
    let mut index = new_index();
    assert!(
        upcoming_notifications(&index, &now(), 14, 64, UiLocale::Polish)
            .notifications
            .is_empty()
    );
    fill(&mut index, &vault());
    // (`now` cannot be invalid here; the C++'s second half has no counterpart.)
}

#[test]
fn other_time_zones() {
    let index = index_of(&files(&[(
        "a.md",
        &lines(&[
            "- Rano ⏰ 2026-10-28 07:30",
            "- Na początku ⏰ 2026-10-14 08:00",
        ]),
    )]));
    let local_list = upcoming_notifications(&index, &now(), 14, 64, UiLocale::Polish).notifications;
    assert_eq!(
        keys(&local_list),
        ["2026-10-14 08:00 Na początku", "2026-10-28 07:30 Rano"]
    );
    for hours in [-12i8, 14] {
        let zone = TimeZone::fixed(Offset::constant(hours));
        let other = now().with_time_zone(zone.clone());
        let list = upcoming_notifications(&index, &other, 14, 64, UiLocale::Polish).notifications;
        assert_eq!(list, local_list);
        assert_eq!(keys(&list), keys(&local_list));
        let between = notifications_between(
            &index,
            &dt(2026, 10, 28, 0, 0).with_time_zone(zone.clone()),
            &dt(2026, 10, 28, 23, 59).with_time_zone(zone.clone()),
            UiLocale::Polish,
        );
        assert_eq!(between, local_list[1..]);
        for n in &list {
            assert_eq!(n.at.time_zone().iana_name(), Some("Europe/Warsaw"));
        }
        assert_eq!(
            format_stamp(&dts(2026, 10, 14, 8, 5, 7, 123).with_time_zone(warsaw())),
            "2026-10-14T08:05:07.123"
        );
    }
}

#[test]
fn daylight_saving_time() {
    // Spring forward (2027-03-28 02:00 -> 03:00): the 02:30 occurrence in the gap still fires
    // once, at the end of the gap, between its neighbours.
    let spring = upcoming_of_at(
        "- Leki 🔁 every day ⏰ 2027-03-27 02:30",
        &dt(2027, 3, 27, 0, 0),
        3,
    );
    assert_eq!(spring.len(), 3);
    assert_eq!(spring[1].at.date(), date(2027, 3, 28));
    assert_eq!(
        spring[1].at.timestamp().as_second() - spring[0].at.timestamp().as_second(),
        24 * 3600
    );
    assert_eq!(spring[2].at, dt(2027, 3, 29, 2, 30));
    let ids: HashSet<_> = spring.iter().map(|n| n.id.clone()).collect();
    assert_eq!(ids.len(), 3);
    // Fall back (2026-10-25 03:00 -> 02:00): the repeated 02:30 fires once.
    assert_eq!(
        upcoming_of_at("- Noc ⏰ 2026-10-25 02:30", &dt(2026, 10, 25, 0, 0), 1).len(),
        1
    );
    // The horizon counts calendar days: 1 day from Saturday noon is Sunday noon (25 h).
    let horizon = upcoming_of_at("- Obiad ⏰ 2026-10-25 11:30", &dt(2026, 10, 24, 12, 0), 1);
    assert_eq!(keys(&horizon), ["2026-10-25 11:30 Obiad"]);
}

#[test]
fn stamps_round_trip() {
    let t = dts(2026, 10, 14, 8, 5, 7, 123);
    assert_eq!(format_stamp(&t), "2026-10-14T08:05:07.123");
    assert_eq!(parse_stamp(&format_stamp(&t), &warsaw()), Some(t));
    assert!(parse_stamp("wczoraj", &warsaw()).is_none());
    assert!(parse_stamp("2026-13-01T08:00:00.000", &warsaw()).is_none());
    assert!(parse_stamp("", &warsaw()).is_none());
}

#[test]
fn without_note_text_hides_the_note() {
    // (notifications.h's withoutNoteText; covered by the app's tests in C++.)
    let mut n = ScheduledNotification::new("x", now());
    n.title = "Zażółć".into();
    n.body = "Dom".into();
    assert_eq!(
        without_note_text(&n, UiLocale::Polish).title,
        "Przypomnienie"
    );
    assert_eq!(without_note_text(&n, UiLocale::English).title, "Reminder");
    assert_eq!(
        without_note_text(&n, UiLocale::German).title,
        "Przypomnienie"
    );
    n.alarm = true;
    let hidden = without_note_text(&n, UiLocale::English);
    assert_eq!(
        (hidden.title.as_str(), hidden.body.as_str()),
        ("Alarm", "Brulion")
    );
    assert_eq!(hidden.at, n.at);
}
