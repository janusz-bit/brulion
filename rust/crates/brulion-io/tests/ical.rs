//! iCalendar reading and writing (the iCalendar functions of `tst_io_formats.cpp`).

mod common;

use brulion_dates::{UiLocale, format_recurrence, parse_recurrence};
use brulion_io::ical::{self, Property};
use common::strings;
use jiff::civil::{date, datetime, time};
use jiff::tz::TimeZone;

fn warsaw() -> TimeZone {
    TimeZone::get("Europe/Warsaw").expect("the time zone database has Warsaw")
}

fn parse(data: &[u8]) -> Vec<ical::Component> {
    ical::parse(data, &mut Vec::new())
}

#[test]
fn parse_calendar() {
    let data = "BEGIN:VCALENDAR\r\n\
                VERSION:2.0\r\n\
                X-WR-CALNAME:Praca\r\n\
                BEGIN:VEVENT\r\n\
                UID:1@x\r\n\
                SUMMARY:Spotkanie\\, ważne\\; pokój 5\\nDruga linia\r\n\
                DESCRIPTION:Bardzo długi opis który został złamany w środku sł\r\n\
                \x20owa i jeszcze raz\r\n\
                \ttabem\r\n\
                DTSTART;TZID=\"Europe/Warsaw\":20261014T100000\r\n\
                BEGIN:VALARM\r\n\
                TRIGGER:-PT15M\r\n\
                END:VALARM\r\n\
                END:VEVENT\r\n\
                END:VCALENDAR\r\n";
    let mut warnings = Vec::new();
    let roots = ical::parse(data.as_bytes(), &mut warnings);
    assert!(warnings.is_empty());
    assert_eq!(roots.len(), 1);
    let cal = &roots[0];
    assert_eq!(cal.name, "VCALENDAR");
    assert_eq!(cal.text("X-WR-CALNAME"), "Praca");
    let events = cal.children_named("VEVENT");
    assert_eq!(events.len(), 1);
    let ev = events[0];
    assert_eq!(ev.text("SUMMARY"), "Spotkanie, ważne; pokój 5\nDruga linia");
    assert_eq!(
        ev.text("DESCRIPTION"),
        "Bardzo długi opis który został złamany w środku słowa i jeszcze raztabem"
    );
    assert_eq!(
        ev.property("DTSTART").unwrap().param("TZID"),
        "Europe/Warsaw"
    );
    assert_eq!(ev.children_named("VALARM").len(), 1);
    assert!(ev.property("LOCATION").is_none());
}

#[test]
fn parse_byte_order_mark() {
    let mut warnings = Vec::new();
    let roots = ical::parse(
        b"\xEF\xBB\xBFBEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nSUMMARY:Zebranie\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n",
        &mut warnings,
    );
    assert!(warnings.is_empty());
    assert_eq!(roots.len(), 1);
    assert_eq!(roots[0].name, "VCALENDAR");
    assert_eq!(roots[0].children_named("VEVENT").len(), 1);
}

#[test]
fn parse_legacy_encoding() {
    // Not UTF-8 (old Outlook exports on Polish Windows): read like other text files.
    let roots = parse(
        b"BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nSUMMARY:Spotkanie zespo\xB3u w \xA3odzi\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n",
    );
    assert_eq!(roots.len(), 1);
    assert_eq!(
        roots[0].children_named("VEVENT")[0].text("SUMMARY"),
        "Spotkanie zespołu w Łodzi"
    );
}

#[test]
fn parse_fold_inside_utf8() {
    // A producer folded inside the two bytes of "ż": unfolding on bytes repairs it.
    let roots = parse(b"BEGIN:VEVENT\nSUMMARY:\xC5\xBBa\xC5\n \xBC\x62\nEND:VEVENT\n");
    assert_eq!(roots.len(), 1);
    assert_eq!(roots[0].text("SUMMARY"), "Żażb");
}

#[test]
fn parse_malformed() {
    let mut warnings = Vec::new();
    let roots = ical::parse(
        b"garbage line\nBEGIN:VCALENDAR\nBEGIN:VEVENT\nSUMMARY:x\nEND:VTODO\n:novalue\n",
        &mut warnings,
    );
    assert_eq!(warnings.len(), 1);
    assert_eq!(roots.len(), 1); // unterminated components are closed
    assert_eq!(roots[0].children.len(), 1);
    assert_eq!(roots[0].children[0].text("SUMMARY"), "x");
    assert!(parse(b"").is_empty());
    let deep = "BEGIN:X\n".repeat(100);
    assert_eq!(parse(deep.as_bytes()).len(), 1); // nesting is limited, no crash
}

#[test]
fn escape() {
    let text = "Zażółć, gęślą; jaźń\\ \nnowa\r\nlinia";
    let escaped = ical::escape_text(text);
    assert_eq!(escaped, "Zażółć\\, gęślą\\; jaźń\\\\ \\nnowa\\nlinia");
    assert_eq!(
        ical::unescape_text(&escaped),
        "Zażółć, gęślą; jaźń\\ \nnowa\nlinia"
    );
    assert_eq!(ical::unescape_text("a\\Nb\\"), "a\nb\\");
    // TEXT values cannot carry control characters (RFC 5545 3.3.11); tabs are allowed.
    assert_eq!(ical::escape_text("a\u{1}b\u{1B}c\td\u{7F}"), "abc\td");
}

#[test]
fn fold() {
    let lines = [
        ("short", "SUMMARY:krótko".to_owned()),
        ("ascii 200", format!("DESCRIPTION:{}", "a".repeat(200))),
        (
            "polish 200",
            format!("DESCRIPTION:{}{}", "ż".repeat(100), "ą".repeat(50)),
        ),
        (
            "emoji",
            format!("SUMMARY:{}{}", "x".repeat(40), "⏰📅🔁".repeat(20)),
        ),
        ("exactly 75", "x".repeat(75)),
        ("76", "x".repeat(76)),
    ];
    for (name, line) in lines {
        let folded = ical::fold_line(&line);
        for (k, part) in folded.split(|&b| b == b'\n').enumerate() {
            let part = part.strip_suffix(b"\r").unwrap_or(part);
            assert!(part.len() <= 75, "{name}: {}", part.len());
            if k > 0 {
                assert!(part.starts_with(b" "), "{name}");
            }
            // Every part is valid UTF-8 on its own (no split sequence).
            assert!(std::str::from_utf8(part).is_ok(), "{name}");
        }
        // Unfolding gives the line back.
        let mut data = b"BEGIN:X\r\nP:".to_vec();
        data.extend(&folded);
        data.extend_from_slice(b"\r\nEND:X\r\n");
        let roots = parse(&data);
        assert_eq!(roots[0].property("P").unwrap().value, line, "{name}");
    }
}

#[test]
fn date_time() {
    // value, VALUE parameter, TZID, expected wall clock in Europe/Warsaw ("" for invalid)
    let rows = [
        ("date", "20261014", "", "", "2026-10-14"),
        ("value=date", "20261014", "DATE", "", "2026-10-14"),
        ("floating", "20261014T100000", "", "", "2026-10-14 10:00"),
        ("utc summer", "20260714T080000Z", "", "", "2026-07-14 10:00"),
        ("utc winter", "20261214T080000Z", "", "", "2026-12-14 09:00"),
        (
            "utc across midnight",
            "20261231T233000Z",
            "",
            "",
            "2027-01-01 00:30",
        ),
        (
            "tzid new york",
            "20261014T100000",
            "",
            "America/New_York",
            "2026-10-14 16:00",
        ),
        (
            "tzid warsaw",
            "20261014T100000",
            "",
            "Europe/Warsaw",
            "2026-10-14 10:00",
        ),
        (
            "tzid mozilla prefix",
            "20261014T100000",
            "",
            "/mozilla.org/20050126_1/Europe/London",
            "2026-10-14 11:00",
        ),
        (
            "tzid windows",
            "20261014T100000",
            "",
            "Pacific Standard Time",
            "2026-10-14 19:00",
        ),
        // Also what every TZID gets where Qt has no time zone database (WebAssembly).
        (
            "unknown tzid -> floating",
            "20261014T100000",
            "",
            "Mars/Olympus",
            "2026-10-14 10:00",
        ),
        ("dashed", "2026-10-14T10:00:00Z", "", "", "2026-10-14 12:00"),
        ("bad date", "20261332", "", "", ""),
        ("bad time", "20261014T250000", "", "", ""),
        ("garbage", "tomorrow", "", "", ""),
    ];
    for (name, value, value_param, tzid, expected) in rows {
        let mut p = Property {
            name: "DTSTART".to_owned(),
            value: value.to_owned(),
            ..Default::default()
        };
        if !value_param.is_empty() {
            p.params.insert("VALUE".to_owned(), value_param.to_owned());
        }
        if !tzid.is_empty() {
            p.params.insert("TZID".to_owned(), tzid.to_owned());
        }
        let dt = ical::parse_date_time(&p);
        if expected.is_empty() {
            assert!(dt.is_none(), "{name}");
            continue;
        }
        let dt = dt.unwrap_or_else(|| panic!("{name}"));
        let (spec, unknown) = ical::to_wall_clock(&dt, &warsaw());
        assert_eq!(spec.to_string(), expected, "{name}");
        assert_eq!(unknown, tzid == "Mars/Olympus", "{name}");
    }
}

#[test]
fn duration() {
    let rows = [
        ("15 min before", "-PT15M", -900, true),
        ("1 day 2 h", "P1DT2H", 93600, true),
        ("2 weeks", "P2W", 1_209_600, true),
        ("plus seconds", "+PT30S", 30, true),
        ("zero", "PT0S", 0, true),
        ("empty P", "P", 0, false),
        ("dangling T", "P1DT", 0, false),
        ("garbage", "15 minutes", 0, false),
    ];
    for (name, value, seconds, valid) in rows {
        let d = ical::parse_duration(value);
        assert_eq!(d.is_some(), valid, "{name}");
        if valid {
            assert_eq!(d, Some(seconds), "{name}");
        }
    }
    // Weeks and days are nominal, hours and seconds exact; both carry the sign.
    let parts = ical::parse_duration_parts("-P1DT2H").unwrap();
    assert_eq!((parts.days, parts.seconds), (-1, -7200));
}

#[test]
fn rrule() {
    // rrule, canonical ("" = not representable), dropped, formatted
    let rows: Vec<(&str, &str, Vec<&str>, &str)> = vec![
        ("FREQ=DAILY", "every day", vec![], "FREQ=DAILY"),
        (
            "FREQ=DAILY;INTERVAL=3",
            "every 3 days",
            vec![],
            "FREQ=DAILY;INTERVAL=3",
        ),
        (
            "FREQ=DAILY;BYDAY=MO,TU,WE,TH,FR",
            "every weekday",
            vec![],
            "FREQ=DAILY;BYDAY=MO,TU,WE,TH,FR",
        ),
        (
            "FREQ=WEEKLY;BYDAY=FR,MO;WKST=MO",
            "every week on Monday, Friday",
            vec![],
            "FREQ=WEEKLY;BYDAY=MO,FR",
        ),
        (
            "freq=weekly;interval=2",
            "every 2 weeks",
            vec![],
            "FREQ=WEEKLY;INTERVAL=2",
        ),
        (
            "FREQ=MONTHLY;BYMONTHDAY=15",
            "every month on the 15th",
            vec![],
            "FREQ=MONTHLY;BYMONTHDAY=15",
        ),
        (
            "FREQ=MONTHLY;BYMONTHDAY=-1",
            "every month on the last",
            vec![],
            "FREQ=MONTHLY;BYMONTHDAY=-1",
        ),
        (
            "FREQ=YEARLY;COUNT=5;BYMONTH=10",
            "every year",
            vec!["BYMONTH", "COUNT"],
            "FREQ=YEARLY",
        ),
        (
            "FREQ=WEEKLY;UNTIL=20271231T000000Z",
            "every week",
            vec!["UNTIL"],
            "FREQ=WEEKLY",
        ),
        ("FREQ=MONTHLY;BYDAY=2TU", "", vec![], ""),
        ("FREQ=HOURLY", "", vec![], ""),
        ("FREQ=MONTHLY;BYMONTHDAY=1,15", "", vec![], ""),
        ("INTERVAL=2", "", vec![], ""),
        ("every week", "", vec![], ""),
        ("FREQ=DAILY;INTERVAL=99999999", "", vec![], ""),
    ];
    for (text, canonical, dropped, formatted) in rows {
        let mut got_dropped = Vec::new();
        let rule = ical::parse_rrule(text, &mut got_dropped);
        assert_eq!(rule.is_some(), !canonical.is_empty(), "{text}");
        let Some(rule) = rule else { continue };
        assert_eq!(
            format_recurrence(&rule, UiLocale::English),
            canonical,
            "{text}"
        );
        assert_eq!(got_dropped, strings(&dropped), "{text}");
        assert_eq!(ical::format_rrule(&rule), formatted, "{text}");
    }
}

#[test]
fn format_rrule_from_text() {
    let rows = [
        (
            "polish weekly",
            "co tydzień w poniedziałek, piątek",
            "FREQ=WEEKLY;BYDAY=MO,FR",
        ),
        (
            "when done ignored",
            "every 2 days when done",
            "FREQ=DAILY;INTERVAL=2",
        ),
        ("every 2 years", "co 2 lata", "FREQ=YEARLY;INTERVAL=2"),
        (
            "weekdays of week",
            "every weekday",
            "FREQ=DAILY;BYDAY=MO,TU,WE,TH,FR",
        ),
    ];
    for (name, rule, rrule) in rows {
        let parsed = parse_recurrence(rule).unwrap_or_else(|| panic!("{name}"));
        assert_eq!(ical::format_rrule(&parsed), rrule, "{name}");
    }
}

#[test]
fn writer() {
    let mut w = ical::Writer::new();
    w.begin("VCALENDAR");
    w.property("VERSION", "2.0", &[]);
    w.text("SUMMARY", "Kup mleko, chleb; masło", &[]);
    w.property("DTSTART", "20261015", &[("VALUE", "DATE")]);
    w.property("X-TEST", "a\nb", &[("CN", "Kowalski, Jan: \"szef\"")]);
    w.end("VCALENDAR");
    assert_eq!(
        String::from_utf8(w.data().to_vec()).unwrap(),
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nSUMMARY:Kup mleko\\, chleb\\; masło\r\n\
         DTSTART;VALUE=DATE:20261015\r\nX-TEST;CN=\"Kowalski, Jan: szef\":a b\r\nEND:VCALENDAR\r\n"
    );
    assert_eq!(ical::format_date(date(2026, 1, 5)), "20260105");
    assert_eq!(
        ical::format_local_date_time(date(2026, 1, 5), time(9, 7, 0, 0)),
        "20260105T090700"
    );
    let local = datetime(2026, 10, 15, 12, 0, 0, 0)
        .to_zoned_datetime(warsaw())
        .unwrap();
    assert_eq!(ical::format_utc(&local), "20261015T100000Z");
}
