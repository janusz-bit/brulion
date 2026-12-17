//! The VALARMs of events as notifications (`eventalarms`): triggers relative to the start and the
//! end, absolute ones, DISPLAY and AUDIO, series (every occurrence, exceptions, EXDATE), exact time
//! across daylight-saving changes, limits, malformed alarms, a calendar's switch, Polish text
//! (`tst_caldav_alarms`).

use std::collections::HashSet;

use brulion_caldav::eventalarms::{
    AlarmQuery, EventAlarmLimits, event_notifications, event_notifications_of_store,
};
use brulion_caldav::events::{CalendarData, parse_calendar_data};
use brulion_caldav::store::{
    Account, CalendarEntry, CalendarSettings, CalendarState, CalendarStore, ConflictPolicy,
    FeedMeta, Resource, Subscription,
};
use brulion_dates::UiLocale;
use brulion_qtjson::{Value, parse};
use brulion_reminders::{MAX_TITLE_LENGTH, ScheduledNotification};
use jiff::ZonedDateTime;
use jiff::tz::TimeZone;

fn warsaw() -> TimeZone {
    TimeZone::get("Europe/Warsaw").expect("the time zone database is bundled for the tests")
}

fn local(y: i16, m: i8, d: i8, h: i8, min: i8) -> ZonedDateTime {
    jiff::civil::date(y, m, d)
        .at(h, min, 0, 0)
        .to_zoned_datetime(warsaw())
        .unwrap()
}

fn calendar(body: &str) -> Vec<u8> {
    format!("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Test//EN\r\n{body}END:VCALENDAR\r\n")
        .into_bytes()
}

fn vevent(uid: &str, lines: &str) -> String {
    format!("BEGIN:VEVENT\r\nUID:{uid}\r\n{lines}END:VEVENT\r\n")
}

fn alarm(trigger: &str, action: &str) -> String {
    format!("BEGIN:VALARM\r\nACTION:{action}\r\n{trigger}\r\nEND:VALARM\r\n")
}

fn display(trigger: &str) -> String {
    alarm(trigger, "DISPLAY")
}

/// "2026-11-20 08:45 Zebranie" (+ "!" for an alarm) of every notification.
fn keys(list: &[ScheduledNotification]) -> Vec<String> {
    list.iter()
        .map(|n| {
            let t = n.at.datetime();
            format!(
                "{:04}-{:02}-{:02} {:02}:{:02} {}{}",
                t.year(),
                t.month(),
                t.day(),
                t.hour(),
                t.minute(),
                n.title,
                if n.alarm { "!" } else { "" }
            )
        })
        .collect()
}

fn ring_with(
    body: &str,
    from: &ZonedDateTime,
    to: &ZonedDateTime,
    locale: UiLocale,
    limits: EventAlarmLimits,
) -> Vec<ScheduledNotification> {
    let zone = warsaw();
    event_notifications(
        &parse_calendar_data(&calendar(body), &Default::default()),
        "c-1",
        "Praca",
        &AlarmQuery {
            from,
            to,
            zone: &zone,
            locale,
            limits,
        },
    )
}

fn ring(body: &str, from: &ZonedDateTime, to: &ZonedDateTime) -> Vec<ScheduledNotification> {
    ring_with(
        body,
        from,
        to,
        UiLocale::Polish,
        EventAlarmLimits::default(),
    )
}

#[test]
fn triggers() {
    let when = "DTSTART;TZID=Europe/Warsaw:20261120T090000\r\nDTEND;TZID=Europe/Warsaw:20261120T103000\r\nSUMMARY:Zażółć gęślą jaźń\r\n";
    let rows: Vec<(&str, String, Vec<&str>)> = vec![
        (
            "before the start",
            format!("{when}{}", display("TRIGGER:-PT15M")),
            vec!["2026-11-20 08:45 Zażółć gęślą jaźń"],
        ),
        (
            "at the start",
            format!("{when}{}", display("TRIGGER:PT0S")),
            vec!["2026-11-20 09:00 Zażółć gęślą jaźń"],
        ),
        (
            "after the start",
            format!("{when}{}", display("TRIGGER:PT5M")),
            vec!["2026-11-20 09:05 Zażółć gęślą jaźń"],
        ),
        (
            "related to the end",
            format!("{when}{}", display("TRIGGER;RELATED=END:-PT10M")),
            vec!["2026-11-20 10:20 Zażółć gęślą jaźń"],
        ),
        (
            "a day and hours before",
            format!("{when}{}", display("TRIGGER:-P1DT2H")),
            vec!["2026-11-19 07:00 Zażółć gęślą jaźń"],
        ),
        (
            "weeks before",
            format!("{when}{}", display("TRIGGER:-P1W")),
            vec!["2026-11-13 09:00 Zażółć gęślą jaźń"],
        ),
        (
            "audio is loud",
            format!("{when}{}", alarm("TRIGGER:-PT30M", "AUDIO")),
            vec!["2026-11-20 08:30 Zażółć gęślą jaźń!"],
        ),
        (
            "absolute in UTC",
            format!(
                "{when}{}",
                display("TRIGGER;VALUE=DATE-TIME:20261120T070000Z")
            ),
            vec!["2026-11-20 08:00 Zażółć gęślą jaźń"],
        ),
        (
            "absolute floating",
            format!(
                "{when}{}",
                display("TRIGGER;VALUE=DATE-TIME:20261119T180000")
            ),
            vec!["2026-11-19 18:00 Zażółć gęślą jaźń"],
        ),
        (
            "two alarms, in time order",
            format!(
                "{when}{}{}",
                display("TRIGGER:-PT5M"),
                alarm("TRIGGER:-PT1H", "AUDIO")
            ),
            vec![
                "2026-11-20 08:00 Zażółć gęślą jaźń!",
                "2026-11-20 08:55 Zażółć gęślą jaźń",
            ],
        ),
        (
            "EMAIL and PROCEDURE ring nothing",
            format!(
                "{when}{}{}",
                alarm("TRIGGER:-PT5M", "EMAIL"),
                alarm("TRIGGER:-PT6M", "PROCEDURE")
            ),
            vec![],
        ),
        (
            "no ACTION is a reminder",
            format!("{when}BEGIN:VALARM\r\nTRIGGER:-PT5M\r\nEND:VALARM\r\n"),
            vec!["2026-11-20 08:55 Zażółć gęślą jaźń"],
        ),
        ("no alarm", when.to_owned(), vec![]),
        (
            "malformed trigger",
            format!(
                "{when}{}{}",
                display("TRIGGER:-PT1X5M"),
                display("TRIGGER:")
            ),
            vec![],
        ),
        (
            "a trigger too far away",
            format!("{when}{}", display("TRIGGER:-P400D")),
            vec![],
        ),
        (
            "all-day: the evening before",
            format!(
                "DTSTART;VALUE=DATE:20261121\r\nSUMMARY:Urodziny\r\n{}",
                display("TRIGGER:-PT6H")
            ),
            vec!["2026-11-20 18:00 Urodziny"],
        ),
        (
            "all-day: at nine on the day",
            format!(
                "DTSTART;VALUE=DATE:20261121\r\nSUMMARY:Urodziny\r\n{}",
                display("TRIGGER:PT9H")
            ),
            vec!["2026-11-21 09:00 Urodziny"],
        ),
        (
            "a UTC event, shown in Warsaw",
            format!(
                "DTSTART:20261120T080000Z\r\nSUMMARY:UTC\r\n{}",
                display("TRIGGER:-PT15M")
            ),
            vec!["2026-11-20 08:45 UTC"],
        ),
        (
            "a floating event is on the device's clock",
            format!(
                "DTSTART:20261120T090000\r\nSUMMARY:Pływające\r\n{}",
                display("TRIGGER:-PT15M")
            ),
            vec!["2026-11-20 08:45 Pływające"],
        ),
        (
            "a cancelled event rings nothing",
            format!("{when}STATUS:CANCELLED\r\n{}", display("TRIGGER:-PT15M")),
            vec![],
        ),
        (
            "no title",
            format!(
                "DTSTART;TZID=Europe/Warsaw:20261120T090000\r\n{}",
                display("TRIGGER:-PT15M")
            ),
            vec!["2026-11-20 08:45 (bez tytułu)"],
        ),
    ];
    for (name, lines, expected) in rows {
        let list = ring(
            &vevent("u", &lines),
            &local(2026, 11, 1, 0, 0),
            &local(2026, 12, 31, 0, 0),
        );
        assert_eq!(keys(&list), expected, "{name}");
        for n in &list {
            assert!(!n.id.is_empty(), "{name}");
        }
    }
}

fn weekly() -> String {
    vevent(
        "s",
        &format!(
            "DTSTART;TZID=Europe/Warsaw:20261102T090000\r\nDTEND;TZID=Europe/Warsaw:20261102T094500\r\n\
             RRULE:FREQ=WEEKLY;COUNT=5\r\nEXDATE;TZID=Europe/Warsaw:20261116T090000\r\n\
             SUMMARY:Stand-up\r\n{}{}",
            display("TRIGGER:-PT10M"),
            // once: ignored here
            display("TRIGGER;VALUE=DATE-TIME:20261101T120000Z")
        ),
    )
}

#[test]
fn series() {
    let weekly = weekly();
    assert_eq!(
        keys(&ring(
            &weekly,
            &local(2026, 11, 1, 0, 0),
            &local(2026, 12, 31, 0, 0)
        )),
        vec![
            "2026-11-02 08:50 Stand-up",
            "2026-11-09 08:50 Stand-up",
            "2026-11-23 08:50 Stand-up",
            "2026-11-30 08:50 Stand-up"
        ]
    );
    // An exception has its own alarms (and a moved time).
    let moved = vevent(
        "s",
        &format!(
            "RECURRENCE-ID;TZID=Europe/Warsaw:20261123T090000\r\nDTSTART;TZID=Europe/Warsaw:20261123T140000\r\n\
             SUMMARY:Stand-up (po południu)\r\n{}",
            alarm("TRIGGER:-PT1H", "AUDIO")
        ),
    );
    assert_eq!(
        keys(&ring(
            &format!("{weekly}{moved}"),
            &local(2026, 11, 20, 0, 0),
            &local(2026, 12, 31, 0, 0)
        )),
        vec![
            "2026-11-23 13:00 Stand-up (po południu)!",
            "2026-11-30 08:50 Stand-up"
        ]
    );
    // Every occurrence has an id of its own; the same look gives the same ids.
    let a = ring(
        &weekly,
        &local(2026, 11, 1, 0, 0),
        &local(2026, 12, 31, 0, 0),
    );
    let b = ring(
        &weekly,
        &local(2026, 11, 1, 0, 0),
        &local(2026, 12, 31, 0, 0),
    );
    let ids: HashSet<&str> = a.iter().map(|n| n.id.as_str()).collect();
    assert_eq!(ids.len(), a.len());
    assert_eq!(a, b);
    // A THISANDFUTURE exception: the later occurrences ring by its alarms, at its time.
    let range = vevent(
        "s",
        &format!(
            "RECURRENCE-ID;RANGE=THISANDFUTURE;TZID=Europe/Warsaw:20261123T090000\r\n\
             DTSTART;TZID=Europe/Warsaw:20261123T100000\r\nSUMMARY:Stand-up (później)\r\n{}",
            display("TRIGGER:-PT30M")
        ),
    );
    assert_eq!(
        keys(&ring(
            &format!("{weekly}{range}"),
            &local(2026, 11, 20, 0, 0),
            &local(2026, 12, 31, 0, 0)
        )),
        vec![
            "2026-11-23 09:30 Stand-up (później)",
            "2026-11-30 09:30 Stand-up (później)"
        ]
    );
}

#[test]
fn exact_time_across_daylight_saving() {
    // 25 October 2026: the clocks go back at 03:00 (an hour is repeated). Eight hours before 06:00
    // that morning is 23:00 the evening before (not 22:00: nine hours of the wall clock).
    let night = vevent(
        "n",
        &format!(
            "DTSTART;TZID=Europe/Warsaw:20261025T060000\r\nSUMMARY:Lot\r\n{}",
            display("TRIGGER:-PT8H")
        ),
    );
    assert_eq!(
        keys(&ring(
            &night,
            &local(2026, 10, 1, 0, 0),
            &local(2026, 10, 31, 0, 0)
        )),
        vec!["2026-10-24 23:00 Lot"]
    );
    // A trigger in days is on the wall clock: a day before 09:00 is 09:00.
    let days = vevent(
        "d",
        &format!(
            "DTSTART;TZID=Europe/Warsaw:20261026T090000\r\nSUMMARY:Dzień\r\n{}",
            display("TRIGGER:-P1D")
        ),
    );
    assert_eq!(
        keys(&ring(
            &days,
            &local(2026, 10, 1, 0, 0),
            &local(2026, 10, 31, 0, 0)
        )),
        vec!["2026-10-25 09:00 Dzień"]
    );
    // A series over the change keeps its wall-clock time.
    let series = vevent(
        "w",
        &format!(
            "DTSTART;TZID=Europe/Warsaw:20261017T200000\r\nRRULE:FREQ=WEEKLY;COUNT=3\r\nSUMMARY:Chór\r\n{}",
            display("TRIGGER:-PT30M")
        ),
    );
    assert_eq!(
        keys(&ring(
            &series,
            &local(2026, 10, 1, 0, 0),
            &local(2026, 11, 1, 0, 0)
        )),
        vec![
            "2026-10-17 19:30 Chór",
            "2026-10-24 19:30 Chór",
            "2026-10-31 19:30 Chór"
        ]
    );
}

/// The instants (UTC) and titles of `body`'s notifications in [from, to], sorted.
fn instants(body: &str, from: &ZonedDateTime, to: &ZonedDateTime) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = ring(body, from, to)
        .iter()
        .map(|n| (n.at.timestamp().to_string(), n.title.clone()))
        .collect();
    out.sort();
    out
}

#[test]
fn exact_instant_inside_the_repeated_hour() {
    // 25 October 2026 in Warsaw: 03:00 CEST becomes 02:00 CET, so 02:00–02:59 happens twice
    // (00:00Z–00:59Z as CEST, 01:00Z–01:59Z as CET). An alarm that rings during the second 02:xx
    // must keep that offset, not fall back to the first.
    let (from, to) = (local(2026, 10, 24, 0, 0), local(2026, 10, 26, 0, 0));
    let title = "Spotkanie żółwia ąćęłńóśźż";
    let one = |uid: &str, start: &str, trigger: &str| {
        instants(
            &vevent(
                uid,
                &format!("DTSTART:{start}\r\nSUMMARY:{title}\r\n{}", display(trigger)),
            ),
            &from,
            &to,
        )
    };
    let at = |instant: &str| vec![(instant.to_owned(), title.to_owned())];
    // 03:30 CET (02:30Z), an hour before: 02:30 CET, the second 02:30.
    assert_eq!(
        one("a", "20261025T023000Z", "TRIGGER:-PT60M"),
        at("2026-10-25T01:30:00Z")
    );
    // 03:30 CET, 45 minutes before: 02:45 CET.
    assert_eq!(
        one("b", "20261025T023000Z", "TRIGGER:-PT45M"),
        at("2026-10-25T01:45:00Z")
    );
    // Seconds are dropped without moving the alarm to the other 02:xx: 02:29:30 CET → 02:29 CET.
    assert_eq!(
        one("c", "20261025T023000Z", "TRIGGER:-PT60M30S"),
        at("2026-10-25T01:29:00Z")
    );
    // The first 02:30 (CEST) stays the first: two hours before 03:30 CET ...
    assert_eq!(
        one("d", "20261025T023000Z", "TRIGGER:-PT120M"),
        at("2026-10-25T00:30:00Z")
    );
    // ... and an event at 02:30 CEST with a trigger of zero.
    assert_eq!(
        one("e", "20261025T003000Z", "TRIGGER:-PT0M"),
        at("2026-10-25T00:30:00Z")
    );
    // Just before the repeat: 01:59:45 CEST → 01:59 CEST.
    assert_eq!(
        one("f", "20261025T023000Z", "TRIGGER:-PT150M15S"),
        at("2026-10-24T23:59:00Z")
    );
    // 29 March 2026: 02:00 CET becomes 03:00 CEST. An hour before 03:30 CEST (01:30Z) is 01:30 CET.
    let (from, to) = (local(2026, 3, 28, 0, 0), local(2026, 3, 30, 0, 0));
    let spring = |trigger: &str| {
        instants(
            &vevent(
                "s",
                &format!(
                    "DTSTART;TZID=Europe/Warsaw:20260329T033000\r\nSUMMARY:{title}\r\n{}",
                    display(trigger)
                ),
            ),
            &from,
            &to,
        )
    };
    assert_eq!(spring("TRIGGER:-PT60M"), at("2026-03-29T00:30:00Z"));
    assert_eq!(spring("TRIGGER:-PT30M10S"), at("2026-03-29T00:59:00Z"));
    // An ordinary day: 14:00 CET, 15 minutes and 20 seconds before → 13:44 CET.
    let (from, to) = (local(2026, 11, 19, 0, 0), local(2026, 11, 21, 0, 0));
    assert_eq!(
        instants(
            &vevent(
                "o",
                &format!(
                    "DTSTART;TZID=Europe/Warsaw:20261120T140000\r\nSUMMARY:{title}\r\n{}",
                    display("TRIGGER:-PT15M20S")
                ),
            ),
            &from,
            &to,
        ),
        at("2026-11-20T12:44:00Z")
    );
}

#[test]
fn utc_event_in_repeated_hour_preserves_offset() {
    // 25 October 2026 in Warsaw: 02:00–02:59 CEST is 00:00Z–00:59Z, and the second 02:00–02:59
    // CET is 01:00Z–01:59Z.
    let (from, to) = (local(2026, 10, 23, 0, 0), local(2026, 10, 26, 0, 0));

    // Second 02:45 (CET) in UTC.
    let second_utc = vevent(
        "second-utc",
        &format!(
            "DTSTART:20261025T014500Z\r\nSUMMARY:Spotkanie nocne — żółć ąćęłńóśźż\r\n{}",
            display("TRIGGER:-PT30M")
        ),
    );
    assert_eq!(
        instants(&second_utc, &from, &to),
        vec![(
            "2026-10-25T01:15:00Z".to_owned(),
            "Spotkanie nocne — żółć ąćęłńóśźż".to_owned(),
        )]
    );

    // First 02:45 (CEST) in UTC still rings in the first hour.
    let first_utc = vevent(
        "first-utc",
        &format!(
            "DTSTART:20261025T004500Z\r\nSUMMARY:Zmiana czasu — łąka\r\n{}",
            display("TRIGGER:-PT30M")
        ),
    );
    assert_eq!(
        instants(&first_utc, &from, &to),
        vec![(
            "2026-10-25T00:15:00Z".to_owned(),
            "Zmiana czasu — łąka".to_owned(),
        )]
    );
}

#[test]
fn tzid_event_in_second_repeated_hour_preserves_offset() {
    let (from, to) = (local(2026, 10, 23, 0, 0), local(2026, 10, 26, 0, 0));

    // Cross-timezone TZID whose unambiguous instant maps to Warsaw's second 02:45 CET (01:45Z).
    let ny_tzid = vevent(
        "ny-tzid",
        &format!(
            "DTSTART;TZID=America/New_York:20261024T214500\r\nSUMMARY:Nowy Jork — żółw\r\n{}",
            display("TRIGGER:-PT30M")
        ),
    );
    assert_eq!(
        instants(&ny_tzid, &from, &to),
        vec![(
            "2026-10-25T01:15:00Z".to_owned(),
            "Nowy Jork — żółw".to_owned(),
        )]
    );
}

#[test]
fn related_end_in_second_repeated_hour_preserves_offset() {
    let (from, to) = (local(2026, 10, 23, 0, 0), local(2026, 10, 26, 0, 0));

    // RELATED=END when DTEND falls in the second 02:45 CET (01:45Z).
    let related_end = vevent(
        "rel-end",
        &format!(
            "DTSTART:20261025T003000Z\r\nDTEND:20261025T014500Z\r\nSUMMARY:Koniec w powtórzonej godzinie\r\n{}",
            display("TRIGGER;RELATED=END:-PT30M")
        ),
    );
    assert_eq!(
        instants(&related_end, &from, &to),
        vec![(
            "2026-10-25T01:15:00Z".to_owned(),
            "Koniec w powtórzonej godzinie".to_owned(),
        )]
    );

    // DTSTART is 02:45 CEST (00:45Z) and DTEND is 02:15 CET (01:15Z): end wall clock < start
    // wall clock, yet end_instant is 30 minutes after start_instant.
    let related_end_after_first = vevent(
        "rel-end-2",
        &format!(
            "DTSTART:20261025T004500Z\r\nDTEND:20261025T011500Z\r\nSUMMARY:Krótki koniec po zmianie\r\n{}",
            display("TRIGGER;RELATED=END:-PT10M")
        ),
    );
    assert_eq!(
        instants(&related_end_after_first, &from, &to),
        vec![(
            "2026-10-25T01:05:00Z".to_owned(),
            "Krótki koniec po zmianie".to_owned(),
        )]
    );
}

#[test]
fn recurring_utc_event_crossing_dst_fallback_preserves_offset() {
    let (from, to) = (local(2026, 10, 23, 0, 0), local(2026, 10, 26, 0, 0));

    // Recurring UTC series crossing DST fall-back whose second occurrence lands in the second 02:45 CET.
    let recurring_utc = vevent(
        "rec-utc",
        &format!(
            "DTSTART:20261024T014500Z\r\nRRULE:FREQ=DAILY;COUNT=2\r\nSUMMARY:Seria UTC — źródło\r\n{}",
            display("TRIGGER:-PT30M")
        ),
    );
    assert_eq!(
        instants(&recurring_utc, &from, &to),
        vec![
            (
                "2026-10-24T01:15:00Z".to_owned(),
                "Seria UTC — źródło".to_owned(),
            ),
            (
                "2026-10-25T01:15:00Z".to_owned(),
                "Seria UTC — źródło".to_owned(),
            ),
        ]
    );
}

#[test]
fn notification_fields() {
    let event = vevent(
        "x",
        &format!(
            "DTSTART;TZID=Europe/Warsaw:20261120T090000\r\nSUMMARY:Spotkanie z Łucją\r\nLOCATION:Sala Żółta\r\n{}",
            display("TRIGGER:-PT15M")
        ),
    );
    let list = ring(
        &event,
        &local(2026, 11, 20, 0, 0),
        &local(2026, 11, 20, 23, 59),
    );
    assert_eq!(list.len(), 1);
    let n = &list[0];
    assert_eq!(n.title, "Spotkanie z Łucją");
    assert!(n.body.starts_with("Praca · "), "{}", n.body);
    assert!(
        n.body.contains("09:00") && n.body.ends_with(" · Sala Żółta"),
        "{}",
        n.body
    );
    assert_eq!(n.path, "calendar:2026-11-20");
    assert_eq!(n.task_line, None);
    assert!(!n.alarm);
    assert_eq!(n.at, local(2026, 11, 20, 8, 45));
    // English.
    let en = ring_with(
        &vevent(
            "y",
            &format!(
                "DTSTART;TZID=Europe/Warsaw:20261120T090000\r\n{}",
                display("TRIGGER:-PT15M")
            ),
        ),
        &local(2026, 11, 20, 0, 0),
        &local(2026, 11, 20, 23, 59),
        UiLocale::English,
        EventAlarmLimits::default(),
    );
    assert_eq!(en[0].title, "(no title)");
    // A long title is cut.
    let long_title = ring(
        &vevent(
            "z",
            &format!(
                "DTSTART;TZID=Europe/Warsaw:20261120T090000\r\nSUMMARY:{}\r\n{}",
                "ż".repeat(300),
                display("TRIGGER:-PT15M")
            ),
        ),
        &local(2026, 11, 20, 0, 0),
        &local(2026, 11, 20, 23, 59),
    );
    assert_eq!(long_title[0].title.chars().count(), MAX_TITLE_LENGTH);
}

#[test]
fn limits_and_broken() {
    // The window is inclusive at both ends.
    let event = vevent(
        "w",
        &format!(
            "DTSTART;TZID=Europe/Warsaw:20261120T090000\r\nSUMMARY:Okno\r\n{}",
            display("TRIGGER:-PT15M")
        ),
    );
    assert_eq!(
        ring(
            &event,
            &local(2026, 11, 20, 8, 45),
            &local(2026, 11, 20, 8, 45)
        )
        .len(),
        1
    );
    assert_eq!(
        ring(
            &event,
            &local(2026, 11, 20, 8, 46),
            &local(2026, 11, 21, 0, 0)
        )
        .len(),
        0
    );
    assert_eq!(
        ring(
            &event,
            &local(2026, 11, 1, 0, 0),
            &local(2026, 11, 20, 8, 44)
        )
        .len(),
        0
    );
    // backwards
    assert_eq!(
        ring(
            &event,
            &local(2026, 11, 21, 0, 0),
            &local(2026, 11, 1, 0, 0)
        )
        .len(),
        0
    );
    // At most a few alarms of one event, at most so many in all.
    let mut many = "DTSTART;TZID=Europe/Warsaw:20261120T090000\r\nSUMMARY:Dużo\r\n".to_owned();
    for i in 1..=9 {
        many.push_str(&display(&format!("TRIGGER:-PT{i}M")));
    }
    let mut limits = EventAlarmLimits {
        max_per_event: 3,
        ..EventAlarmLimits::default()
    };
    assert_eq!(
        ring_with(
            &vevent("m", &many),
            &local(2026, 11, 1, 0, 0),
            &local(2026, 12, 1, 0, 0),
            UiLocale::Polish,
            limits
        )
        .len(),
        3
    );
    let daily = vevent(
        "d",
        &format!(
            "DTSTART;TZID=Europe/Warsaw:20261101T090000\r\nRRULE:FREQ=DAILY\r\nSUMMARY:Codziennie\r\n{}",
            display("TRIGGER:-PT5M")
        ),
    );
    limits.max_total = 10;
    assert_eq!(
        ring_with(
            &daily,
            &local(2026, 11, 1, 0, 0),
            &local(2027, 11, 1, 0, 0),
            UiLocale::Polish,
            limits
        )
        .len(),
        10
    );
    // Broken data: an unparseable RRULE, a series without alarms, garbage — nothing, no crash.
    assert!(
        ring(
            &vevent(
                "b",
                &format!(
                    "DTSTART;TZID=Europe/Warsaw:20261120T090000\r\nRRULE:FREQ=NIGDY\r\nSUMMARY:Zły\r\n{}",
                    display("TRIGGER:-PT5M")
                )
            ),
            &local(2026, 11, 1, 0, 0),
            &local(2026, 12, 1, 0, 0)
        )
        .len()
            <= 1
    );
    let zone = warsaw();
    let from = local(2026, 11, 1, 0, 0);
    let to = local(2026, 12, 1, 0, 0);
    let query = AlarmQuery {
        from: &from,
        to: &to,
        zone: &zone,
        locale: UiLocale::Polish,
        limits: EventAlarmLimits::default(),
    };
    assert!(
        event_notifications(
            &parse_calendar_data(b"not a calendar", &Default::default()),
            "c",
            "C",
            &query
        )
        .is_empty()
    );
    assert!(event_notifications(&CalendarData::default(), "c", "C", &query).is_empty());
}

#[test]
fn store_and_switch() {
    let mut store = CalendarStore::in_memory();
    let account = Account {
        id: "a-1".to_owned(),
        ..Account::default()
    };
    let mut settings = CalendarSettings {
        accounts: vec![account.clone()],
        ..CalendarSettings::default()
    };
    for id in ["c-1", "c-2", "c-3"] {
        settings.calendars.push(CalendarEntry {
            id: id.to_owned(),
            account: account.id.clone(),
            name: format!("Kalendarz {id}"),
            ..CalendarEntry::default()
        });
    }
    // switched off
    settings.calendars[1].alarms = false;
    // events not shown: nothing rings either
    settings.calendars[2].show_events = false;
    assert!(store.save_settings(&settings));
    let body = vevent(
        "e",
        &format!(
            "DTSTART;TZID=Europe/Warsaw:20261120T090000\r\nSUMMARY:Wspólne\r\n{}",
            display("TRIGGER:-PT15M")
        ),
    );
    for id in ["c-1", "c-2", "c-3"] {
        let mut state = CalendarState::default();
        state.resources.insert(
            "/cal/e.ics".to_owned(),
            Resource {
                etag: "\"1\"".to_owned(),
                uid: "e".to_owned(),
                kind: "VEVENT".to_owned(),
                data: calendar(&body),
            },
        );
        state.resources.insert(
            "/cal/t.ics".to_owned(),
            Resource {
                etag: "\"2\"".to_owned(),
                uid: "t".to_owned(),
                kind: "VTODO".to_owned(),
                data: b"BEGIN:VCALENDAR\r\nEND:VCALENDAR\r\n".to_vec(),
            },
        );
        assert!(store.save_state(id, &state));
    }
    let zone = warsaw();
    let from = local(2026, 11, 1, 0, 0);
    let to = local(2026, 12, 1, 0, 0);
    let query = AlarmQuery {
        from: &from,
        to: &to,
        zone: &zone,
        locale: UiLocale::Polish,
        limits: EventAlarmLimits::default(),
    };
    let list = event_notifications_of_store(&store, &query);
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].path, "calendar:2026-11-20");
    assert!(list[0].body.starts_with("Kalendarz c-1 · "));
    // The switch is stored.
    let back = CalendarSettings::from_json(&settings.to_json());
    assert!(back.calendar("c-1").unwrap().alarms);
    assert!(!back.calendar("c-2").unwrap().alarms);
    // An older file without the key: on.
    let mut json = settings.to_json();
    let mut cals = json.value("calendars").to_array();
    let mut second = cals[1].to_object();
    second.remove("alarms");
    cals[1] = Value::Object(second);
    json.insert("calendars", Value::Array(cals));
    assert!(
        CalendarSettings::from_json(&json)
            .calendar("c-2")
            .unwrap()
            .alarms
    );
}

#[test]
fn subscriptions_ring_when_asked() {
    // An ICS subscription's events ring once its alarms are on (off by default: someone else's
    // calendar), from the feed as last fetched.
    let mut store = CalendarStore::in_memory();
    let mut settings = CalendarSettings::default();
    // (s-3: alarms on, never fetched)
    for id in ["s-1", "s-2", "s-3"] {
        settings.subscriptions.push(Subscription {
            id: id.to_owned(),
            url: format!("https://example.pl/{id}.ics"),
            name: format!("Plan {id}"),
            ..Subscription::default()
        });
    }
    settings.subscriptions[0].alarms = true;
    settings.subscriptions[2].alarms = true;
    assert!(store.save_settings(&settings));
    let feed = calendar(&vevent(
        "lekcja",
        &format!(
            "DTSTART;TZID=Europe/Warsaw:20261120T080000\r\nSUMMARY:Łacina\r\n{}",
            display("TRIGGER:-PT10M")
        ),
    ));
    for id in ["s-1", "s-2"] {
        assert!(store.save_feed(id, Some(&feed), &FeedMeta::default()));
    }
    let zone = warsaw();
    let from = local(2026, 11, 1, 0, 0);
    let to = local(2026, 12, 1, 0, 0);
    let query = AlarmQuery {
        from: &from,
        to: &to,
        zone: &zone,
        locale: UiLocale::Polish,
        limits: EventAlarmLimits::default(),
    };
    let list = event_notifications_of_store(&store, &query);
    assert_eq!(keys(&list), vec!["2026-11-20 07:50 Łacina"]);
    assert!(list[0].body.starts_with("Plan s-1 · "));
    // The switch is stored; an older file without it: off.
    let back = CalendarSettings::from_json(&settings.to_json());
    assert!(back.subscription("s-1").unwrap().alarms);
    assert!(!back.subscription("s-2").unwrap().alarms);
    let mut json = settings.to_json();
    let mut subs = json.value("subscriptions").to_array();
    let mut first = subs[0].to_object();
    first.remove("alarms");
    subs[0] = Value::Object(first);
    json.insert("subscriptions", Value::Array(subs));
    assert!(
        !CalendarSettings::from_json(&json)
            .subscription("s-1")
            .unwrap()
            .alarms
    );
}

#[test]
fn settings_of_an_older_file() {
    // A calendars.json with only what an older version (or a hand) wrote: the defaults; values out
    // of range clamped; entries without what they need left out.
    let json = parse(
        br#"{
        "accounts": [{"id": "a-1"}, {"id": "a-2", "interval": 1, "conflicts": "both"}, {"id": "a-3", "interval": 99999}, {}],
        "calendars": [{"id": "c-1", "account": "a-1"}, {"id": "c-2", "account": "a-nie-ma"}, {"account": "a-1"}],
        "subscriptions": [{"id": "s-1", "url": "https://example.pl/a.ics"}, {"id": "s-2", "url": "https://example.pl/b.ics", "refresh": 1},
                          {"id": "s-3", "url": "https://example.pl/c.ics", "refresh": 99999}, {"id": "s-4"}, {"url": "https://example.pl/d.ics"}]
    }"#,
    )
    .unwrap()
    .to_object();
    let s = CalendarSettings::from_json(&json);
    assert_eq!(s.accounts.len(), 3);
    assert_eq!(s.accounts[0].interval_minutes, 15);
    assert_eq!(s.accounts[0].conflicts, ConflictPolicy::Newer);
    assert_eq!(s.accounts[1].interval_minutes, 5);
    assert_eq!(s.accounts[1].conflicts, ConflictPolicy::KeepBoth);
    assert_eq!(s.accounts[2].interval_minutes, 1440);
    assert!(s.accounts[0].addresses.is_empty());
    // The account's addresses are kept.
    let mut with_addresses = s.clone();
    with_addresses.accounts[0].addresses = vec![
        "jan@example.pl".to_owned(),
        "/dav/principals/jan/".to_owned(),
    ];
    assert_eq!(
        CalendarSettings::from_json(&with_addresses.to_json()).accounts[0].addresses,
        with_addresses.accounts[0].addresses
    );
    assert_eq!(s.calendars.len(), 1);
    let c = &s.calendars[0];
    assert!(c.show_events);
    assert!(c.alarms);
    assert!(c.visible);
    assert!(!c.read_only);
    assert!(!c.sync_tasks);
    assert_eq!(s.subscriptions.len(), 3);
    assert!(s.subscriptions[0].visible);
    assert!(!s.subscriptions[0].alarms);
    assert_eq!(s.subscriptions[0].refresh_minutes, 360);
    assert_eq!(s.subscriptions[1].refresh_minutes, 15);
    assert_eq!(s.subscriptions[2].refresh_minutes, 10_080);
}
