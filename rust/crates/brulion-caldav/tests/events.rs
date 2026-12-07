//! Events of calendars Brulion shows: VEVENTs parsed within limits and expanded into a range's
//! occurrences on the device's clock — time zones (UTC, IANA, a VTIMEZONE of the file's own,
//! Windows names, floating), all-day and multi-day events, recurrence with EXDATE, RDATE, moved
//! and cancelled instances, daylight-saving changes on both sides, Polish text, malformed and
//! hostile data (`tst_caldav_events`).

use brulion_caldav::events::{
    CalendarData, MAX_ADDRESS_LENGTH, MAX_ATTENDEES, Occurrence, ParseLimits, Participation,
    append_calendar_data, normalized_color, occurrences, parse_calendar_data,
};
use brulion_caldav::rrule::{ExpandLimits, NaiveDateTime};
use brulion_caldav::zones::parse_utc_offset;
use jiff::Timestamp;
use jiff::civil::{Date, Time, date};
use jiff::tz::TimeZone;
use proptest::prelude::*;

fn warsaw() -> TimeZone {
    TimeZone::get("Europe/Warsaw").expect("the time zone database is bundled for the tests")
}

fn calendar(body: &str, extra: &str) -> Vec<u8> {
    format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Test//EN\r\nX-WR-CALNAME:Święta i spotkania\r\n{extra}{body}END:VCALENDAR\r\n"
    )
    .into_bytes()
}

fn vevent(uid: &str, lines: &str) -> String {
    format!("BEGIN:VEVENT\r\nUID:{uid}\r\n{lines}END:VEVENT\r\n")
}

fn stamp(t: &NaiveDateTime) -> String {
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}",
        t.date.year(),
        t.date.month(),
        t.date.day(),
        t.time.hour(),
        t.time.minute()
    )
}

fn starts(data: &CalendarData, from: Date, to: Date) -> Vec<String> {
    occurrences(data, from, to, &warsaw(), &ExpandLimits::default())
        .0
        .iter()
        .map(|o| format!("{} {}", stamp(&o.start), data.events[o.event].summary))
        .collect()
}

fn list_of(data: &CalendarData, from: Date, to: Date) -> Vec<Occurrence> {
    occurrences(data, from, to, &warsaw(), &ExpandLimits::default()).0
}

const CUSTOM_ZONE: &str = "BEGIN:VTIMEZONE\r\nTZID:Customized Time Zone\r\n\
BEGIN:STANDARD\r\nDTSTART:16010101T030000\r\nTZOFFSETFROM:+0200\r\nTZOFFSETTO:+0100\r\n\
RRULE:FREQ=YEARLY;BYDAY=-1SU;BYMONTH=10\r\nEND:STANDARD\r\n\
BEGIN:DAYLIGHT\r\nDTSTART:16010101T020000\r\nTZOFFSETFROM:+0100\r\nTZOFFSETTO:+0200\r\n\
RRULE:FREQ=YEARLY;BYDAY=-1SU;BYMONTH=3\r\nEND:DAYLIGHT\r\nEND:VTIMEZONE\r\n\
BEGIN:VTIMEZONE\r\nTZID:Brulion/Indie\r\n\
BEGIN:STANDARD\r\nDTSTART:19700101T000000\r\nTZOFFSETFROM:+0530\r\nTZOFFSETTO:+0530\r\n\
END:STANDARD\r\nEND:VTIMEZONE\r\n";

#[test]
fn zones() {
    let rows = [
        ("utc winter", "DTSTART:20261120T170000Z", "2026-11-20 18:00"),
        ("utc summer", "DTSTART:20260715T160000Z", "2026-07-15 18:00"),
        (
            "new york",
            "DTSTART;TZID=America/New_York:20261120T120000",
            "2026-11-20 18:00",
        ),
        (
            "mozilla prefix",
            "DTSTART;TZID=/mozilla.org/20050126_1/Europe/London:20261120T120000",
            "2026-11-20 13:00",
        ),
        (
            "windows name",
            "DTSTART;TZID=\"Central European Standard Time\":20261120T100000",
            "2026-11-20 10:00",
        ),
        (
            "own vtimezone winter",
            "DTSTART;TZID=\"Customized Time Zone\":20261120T100000",
            "2026-11-20 10:00",
        ),
        (
            "own vtimezone summer",
            "DTSTART;TZID=\"Customized Time Zone\":20260715T100000",
            "2026-07-15 10:00",
        ),
        (
            "own fixed offset",
            "DTSTART;TZID=Brulion/Indie:20261120T120000",
            "2026-11-20 07:30",
        ),
        ("floating", "DTSTART:20261120T100000", "2026-11-20 10:00"),
        (
            "unknown zone",
            "DTSTART;TZID=Nigdzie/Nic:20261120T100000",
            "2026-11-20 10:00",
        ),
        (
            "date across midnight",
            "DTSTART;TZID=Pacific/Auckland:20261121T080000",
            "2026-11-20 20:00",
        ),
    ];
    for (name, start, expected) in rows {
        let data = parse_calendar_data(
            &calendar(
                &vevent("a", &format!("{start}\r\nSUMMARY:Spotkanie\r\n")),
                CUSTOM_ZONE,
            ),
            &ParseLimits::default(),
        );
        assert_eq!(data.events.len(), 1, "{name}");
        let list = list_of(&data, date(2026, 7, 1), date(2026, 12, 31));
        assert_eq!(list.len(), 1, "{name}");
        assert_eq!(stamp(&list[0].start), expected, "{name}");
        assert!(!list[0].all_day, "{name}");
    }
}

fn utc_ms(y: i16, m: i8, d: i8, h: i8, min: i8) -> i64 {
    date(y, m, d)
        .at(h, min, 0, 0)
        .to_zoned_datetime(TimeZone::UTC)
        .unwrap()
        .timestamp()
        .as_millisecond()
}

fn utc_of_ms(ms: i64) -> jiff::civil::DateTime {
    Timestamp::from_millisecond(ms)
        .unwrap()
        .to_zoned_datetime(TimeZone::UTC)
        .datetime()
}

fn naive(y: i16, m: i8, d: i8, h: i8, min: i8) -> NaiveDateTime {
    NaiveDateTime {
        date: date(y, m, d),
        time: Time::new(h, min, 0, 0).unwrap(),
    }
}

#[test]
fn vtimezone_gap_and_repeat() {
    let data = parse_calendar_data(&calendar("", CUSTOM_ZONE), &ParseLimits::default());
    let zone = data
        .zones
        .definition("Customized Time Zone")
        .expect("the zone is defined");
    // 02:30 on the last Sunday of March does not exist: it is taken in the offset before (+1), so
    // it lands at 03:30 summer time.
    let gap = zone.to_utc(&naive(2026, 3, 29, 2, 30)).expect("a gap");
    assert_eq!(utc_of_ms(gap), date(2026, 3, 29).at(1, 30, 0, 0));
    // 02:30 on the last Sunday of October happens twice: the first one (summer time) is taken.
    let repeated = zone.to_utc(&naive(2026, 10, 25, 2, 30)).expect("a repeat");
    assert_eq!(utc_of_ms(repeated), date(2026, 10, 25).at(0, 30, 0, 0));
    // Offsets on both sides of the changes.
    assert_eq!(zone.offset_at_utc(utc_ms(2026, 3, 29, 0, 59)), Some(3600));
    assert_eq!(zone.offset_at_utc(utc_ms(2026, 3, 29, 1, 0)), Some(7200));
    assert_eq!(zone.offset_at_utc(utc_ms(2026, 10, 25, 1, 0)), Some(3600));
    assert_eq!(parse_utc_offset("-0330"), Some(-12600));
    assert_eq!(parse_utc_offset("+013045"), Some(5445));
    assert_eq!(parse_utc_offset("0100"), None);
    assert_eq!(parse_utc_offset("+2500"), None);
}

#[test]
fn all_day_and_multi_day() {
    let data = parse_calendar_data(
        &calendar(
            &(vevent(
                "urlop",
                "DTSTART;VALUE=DATE:20261120\r\nDTEND;VALUE=DATE:20261123\r\nSUMMARY:Urlop w górach\r\n",
            ) + &vevent(
                "jeden",
                "DTSTART;VALUE=DATE:20261125\r\nSUMMARY:Imieniny\r\n",
            ) + &vevent(
                "noc",
                "DTSTART:20261121T220000\r\nDTEND:20261122T020000\r\nSUMMARY:Nocna zmiana\r\n",
            ) + &vevent(
                "dwa",
                "DTSTART;VALUE=DATE:20261127\r\nDURATION:P2D\r\nSUMMARY:Konferencja\r\n",
            )),
            "",
        ),
        &ParseLimits::default(),
    );
    assert_eq!(data.events.len(), 4);
    assert!(data.events[0].all_day());
    // Shown on every day it covers: a window of the third day still has it.
    let mut list = list_of(&data, date(2026, 11, 22), date(2026, 11, 22));
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].last_day(), date(2026, 11, 22));
    assert!(list[0].all_day);
    assert_eq!(data.events[list[1].event].summary, "Nocna zmiana");
    assert_eq!(list[1].last_day(), date(2026, 11, 22));
    // The day after the exclusive end has none of them.
    list = list_of(&data, date(2026, 11, 23), date(2026, 11, 24));
    assert!(list.is_empty());
    // A date without an end lasts one day; a duration of days, as many.
    list = list_of(&data, date(2026, 11, 25), date(2026, 11, 30));
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].end.date, date(2026, 11, 26));
    assert_eq!(list[1].last_day(), date(2026, 11, 28));
}

#[test]
fn recurrence_with_exceptions() {
    let series = vevent(
        "stand-up",
        "DTSTART;TZID=Europe/Warsaw:20261102T090000\r\n\
         DTEND;TZID=Europe/Warsaw:20261102T091500\r\n\
         RRULE:FREQ=WEEKLY;COUNT=5\r\n\
         EXDATE;TZID=Europe/Warsaw:20261109T090000\r\n\
         SUMMARY:Stand-up\r\n",
    ) + &vevent(
        "stand-up",
        "RECURRENCE-ID;TZID=Europe/Warsaw:20261116T090000\r\n\
         DTSTART;TZID=Europe/Warsaw:20261116T140000\r\n\
         DTEND;TZID=Europe/Warsaw:20261116T143000\r\n\
         SUMMARY:Stand-up (przeniesiony)\r\n",
    ) + &vevent(
        "stand-up",
        "RECURRENCE-ID:20261123T080000Z\r\n\
         DTSTART:20261123T080000Z\r\nSTATUS:CANCELLED\r\nSUMMARY:Stand-up\r\n",
    );
    let data = parse_calendar_data(&calendar(&series, ""), &ParseLimits::default());
    assert_eq!(data.events.len(), 3);
    assert_eq!(
        starts(&data, date(2026, 11, 1), date(2026, 12, 31)),
        vec![
            "2026-11-02 09:00 Stand-up",
            "2026-11-16 14:00 Stand-up (przeniesiony)",
            "2026-11-30 09:00 Stand-up"
        ]
    );
    let list = list_of(&data, date(2026, 11, 1), date(2026, 11, 3));
    assert_eq!(list.len(), 1);
    assert!(list[0].recurring);
    assert!(list[0].instance.is_some());
    assert_eq!(list[0].end.time, Time::new(9, 15, 0, 0).unwrap());
    // A cancelled series shows nothing.
    let cancelled = parse_calendar_data(
        &calendar(
            &vevent(
                "x",
                "DTSTART:20261102T090000Z\r\nRRULE:FREQ=DAILY\r\nSTATUS:CANCELLED\r\nSUMMARY:Nie\r\n",
            ),
            "",
        ),
        &ParseLimits::default(),
    );
    assert!(list_of(&cancelled, date(2026, 11, 1), date(2026, 11, 30)).is_empty());
    // An override without its series (an invitation to one meeting of a series) shows alone.
    let orphan = parse_calendar_data(
        &calendar(
            &vevent(
                "o",
                "RECURRENCE-ID:20261105T100000Z\r\nDTSTART:20261105T110000Z\r\nSUMMARY:Jedno spotkanie\r\n",
            ),
            "",
        ),
        &ParseLimits::default(),
    );
    assert_eq!(
        starts(&orphan, date(2026, 11, 1), date(2026, 11, 30)),
        vec!["2026-11-05 12:00 Jedno spotkanie"]
    );
}

struct FutureRow {
    name: &'static str,
    body: String,
    from: Date,
    to: Date,
    expected: Vec<&'static str>,
}

fn future_rows() -> Vec<FutureRow> {
    let weekly = vevent(
        "s",
        "DTSTART;TZID=Europe/Warsaw:20261102T090000\r\n\
         DTEND;TZID=Europe/Warsaw:20261102T094500\r\n\
         RRULE:FREQ=WEEKLY;COUNT=6\r\nEXDATE;TZID=Europe/Warsaw:20261123T090000\r\n\
         SUMMARY:Stand-up\r\n",
    );
    // From 16 November on: another hour and title, 45 minutes became one hour.
    let later = vevent(
        "s",
        "RECURRENCE-ID;TZID=Europe/Warsaw;RANGE=THISANDFUTURE:20261116T090000\r\n\
         DTSTART;TZID=Europe/Warsaw:20261116T103000\r\n\
         DTEND;TZID=Europe/Warsaw:20261116T113000\r\n\
         SUMMARY:Stand-up (nowa pora)\r\n",
    );
    let one = vevent(
        "s",
        "RECURRENCE-ID;TZID=Europe/Warsaw:20261130T090000\r\n\
         DTSTART;TZID=Europe/Warsaw:20261130T150000\r\n\
         SUMMARY:Tylko ten\r\n",
    );
    let tuesday = vevent(
        "s",
        "RECURRENCE-ID;TZID=Europe/Warsaw;RANGE=THISANDFUTURE:20261116T090000\r\n\
         DTSTART;TZID=Europe/Warsaw:20261117T090000\r\n\
         DTEND;TZID=Europe/Warsaw:20261117T094500\r\nSUMMARY:Stand-up (wtorek)\r\n",
    );
    let dst = vevent(
        "d",
        "DTSTART;TZID=Europe/Warsaw:20261017T200000\r\nDTEND;TZID=Europe/Warsaw:20261017T210000\r\n\
         RRULE:FREQ=WEEKLY;COUNT=4\r\nSUMMARY:Próba chóru\r\n",
    ) + &vevent(
        "d",
        "RECURRENCE-ID;RANGE=THISANDFUTURE;TZID=Europe/Warsaw:20261024T200000\r\n\
         DTSTART;TZID=Europe/Warsaw:20261024T210000\r\nDTEND;TZID=Europe/Warsaw:20261024T223000\r\n\
         SUMMARY:Próba chóru (później)\r\n",
    );
    let fortnightly = vevent(
        "s",
        "RECURRENCE-ID;TZID=Europe/Warsaw;RANGE=THISANDFUTURE:20261116T090000\r\n\
         DTSTART;TZID=Europe/Warsaw:20261117T080000\r\n\
         DTEND;TZID=Europe/Warsaw:20261117T083000\r\n\
         RRULE:FREQ=WEEKLY;INTERVAL=2;COUNT=4\r\n\
         EXDATE;TZID=Europe/Warsaw:20261229T080000\r\nSUMMARY:Co dwa tygodnie\r\n",
    );
    let last = vevent(
        "s",
        "RECURRENCE-ID;RANGE=THISANDFUTURE;TZID=Europe/Warsaw:20261207T090000\r\n\
         DTSTART;TZID=Europe/Warsaw:20261207T120000\r\nSUMMARY:Ostatni\r\n",
    );
    vec![
        FutureRow {
            name: "moved to another hour",
            body: format!("{weekly}{later}"),
            from: date(2026, 11, 1),
            to: date(2026, 12, 31),
            expected: vec![
                "2026-11-02 09:00 Stand-up",
                "2026-11-09 09:00 Stand-up",
                "2026-11-16 10:30 Stand-up (nowa pora)",
                "2026-11-30 10:30 Stand-up (nowa pora)",
                "2026-12-07 10:30 Stand-up (nowa pora)",
            ],
        },
        // An EXDATE of a later instance still takes it out (23 November above); a plain override
        // of one instance beats the range it falls in.
        FutureRow {
            name: "one instance in the range",
            body: format!("{weekly}{later}{one}"),
            from: date(2026, 11, 20),
            to: date(2026, 12, 31),
            expected: vec![
                "2026-11-30 15:00 Tylko ten",
                "2026-12-07 10:30 Stand-up (nowa pora)",
            ],
        },
        // Cancelled from the second instance on: the series ends there.
        FutureRow {
            name: "cancelled from a day on",
            body: format!(
                "{weekly}{}",
                vevent(
                    "s",
                    "RECURRENCE-ID;RANGE=THISANDFUTURE;TZID=Europe/Warsaw:20261109T090000\r\n\
                     DTSTART;TZID=Europe/Warsaw:20261109T090000\r\nSTATUS:CANCELLED\r\nSUMMARY:Stand-up\r\n"
                )
            ),
            from: date(2026, 11, 1),
            to: date(2026, 12, 31),
            expected: vec!["2026-11-02 09:00 Stand-up"],
        },
        // Moved a day later: Tuesdays from then on, one of them coming into a window that the
        // original Monday is outside of.
        FutureRow {
            name: "a day later, window after the original",
            body: format!("{weekly}{tuesday}"),
            from: date(2026, 12, 1),
            to: date(2026, 12, 1),
            expected: vec!["2026-12-01 09:00 Stand-up (wtorek)"],
        },
        // Wall-clock time over a daylight-saving change: 20:00 -> 21:00 stays 21:00 after 25 October.
        FutureRow {
            name: "across the end of daylight saving",
            body: dst,
            from: date(2026, 10, 1),
            to: date(2026, 11, 30),
            expected: vec![
                "2026-10-17 20:00 Próba chóru",
                "2026-10-24 21:00 Próba chóru (później)",
                "2026-10-31 21:00 Próba chóru (później)",
                "2026-11-07 21:00 Próba chóru (później)",
            ],
        },
        // A series in UTC, shown in Warsaw: the shift is an hour of the series' clock.
        FutureRow {
            name: "UTC series",
            body: vevent(
                "u",
                "DTSTART:20261102T080000Z\r\nDTEND:20261102T090000Z\r\nRRULE:FREQ=WEEKLY;COUNT=3\r\nSUMMARY:Zażółć\r\n",
            ) + &vevent(
                "u",
                "RECURRENCE-ID;RANGE=THISANDFUTURE:20261109T080000Z\r\n\
                 DTSTART:20261109T090000Z\r\nDTEND:20261109T093000Z\r\nSUMMARY:Gęślą\r\n",
            ),
            from: date(2026, 11, 1),
            to: date(2026, 11, 30),
            expected: vec![
                "2026-11-02 09:00 Zażółć",
                "2026-11-09 10:00 Gęślą",
                "2026-11-16 10:00 Gęślą",
            ],
        },
        // All-day: three days later from then on.
        FutureRow {
            name: "all-day series",
            body: vevent(
                "a",
                "DTSTART;VALUE=DATE:20261102\r\nRRULE:FREQ=WEEKLY;COUNT=3\r\nSUMMARY:Urlop\r\n",
            ) + &vevent(
                "a",
                "RECURRENCE-ID;VALUE=DATE;RANGE=THISANDFUTURE:20261109\r\n\
                 DTSTART;VALUE=DATE:20261112\r\nSUMMARY:Urlop (czwartek)\r\n",
            ),
            from: date(2026, 11, 1),
            to: date(2026, 11, 30),
            expected: vec![
                "2026-11-02 00:00 Urlop",
                "2026-11-12 00:00 Urlop (czwartek)",
                "2026-11-19 00:00 Urlop (czwartek)",
            ],
        },
        // Two ranges: the later one rules from its instance on.
        FutureRow {
            name: "two ranges",
            body: format!("{weekly}{later}{last}"),
            from: date(2026, 11, 25),
            to: date(2026, 12, 31),
            expected: vec![
                "2026-11-30 10:30 Stand-up (nowa pora)",
                "2026-12-07 12:00 Ostatni",
            ],
        },
        // A range with a rule of its own (another app split the series in one component): from the
        // instance it names on, its own instances (from its DTSTART, with its EXDATEs) replace the
        // series'; until the next range begins.
        FutureRow {
            name: "a range with its own rule",
            body: format!("{weekly}{fortnightly}"),
            from: date(2026, 11, 1),
            to: date(2027, 1, 31),
            expected: vec![
                "2026-11-02 09:00 Stand-up",
                "2026-11-09 09:00 Stand-up",
                "2026-11-17 08:00 Co dwa tygodnie",
                "2026-12-01 08:00 Co dwa tygodnie",
                "2026-12-15 08:00 Co dwa tygodnie",
            ],
        },
        FutureRow {
            name: "its own rule, the window after its start",
            body: format!("{weekly}{fortnightly}"),
            from: date(2026, 12, 10),
            to: date(2026, 12, 20),
            expected: vec!["2026-12-15 08:00 Co dwa tygodnie"],
        },
        FutureRow {
            name: "its own rule until the next range",
            body: format!("{weekly}{fortnightly}{last}"),
            from: date(2026, 11, 1),
            to: date(2027, 1, 31),
            expected: vec![
                "2026-11-02 09:00 Stand-up",
                "2026-11-09 09:00 Stand-up",
                "2026-11-17 08:00 Co dwa tygodnie",
                "2026-12-01 08:00 Co dwa tygodnie",
                "2026-12-07 12:00 Ostatni",
            ],
        },
        FutureRow {
            name: "its own rule, cancelled",
            body: format!(
                "{weekly}{}",
                vevent(
                    "s",
                    "RECURRENCE-ID;TZID=Europe/Warsaw;RANGE=THISANDFUTURE:20261116T090000\r\n\
                     DTSTART;TZID=Europe/Warsaw:20261117T080000\r\nRRULE:FREQ=DAILY\r\n\
                     STATUS:CANCELLED\r\nSUMMARY:Odwołane\r\n"
                )
            ),
            from: date(2026, 11, 1),
            to: date(2026, 12, 31),
            expected: vec!["2026-11-02 09:00 Stand-up", "2026-11-09 09:00 Stand-up"],
        },
        // A range with its own rule naming an instance the series does not have: its instances once.
        FutureRow {
            name: "its own rule at no instance",
            body: format!(
                "{weekly}{}",
                vevent(
                    "s",
                    "RECURRENCE-ID;TZID=Europe/Warsaw;RANGE=THISANDFUTURE:20261117T090000\r\n\
                     DTSTART;TZID=Europe/Warsaw:20261118T090000\r\nRRULE:FREQ=WEEKLY;COUNT=2\r\n\
                     SUMMARY:Środa\r\n"
                )
            ),
            from: date(2026, 11, 14),
            to: date(2026, 12, 31),
            expected: vec![
                "2026-11-16 09:00 Stand-up",
                "2026-11-18 09:00 Środa",
                "2026-11-25 09:00 Środa",
            ],
        },
        // The next range begins at one of its own instances: that instance is the next range's.
        FutureRow {
            name: "its own rule meets the next range",
            body: format!(
                "{weekly}{fortnightly}{}",
                vevent(
                    "s",
                    "RECURRENCE-ID;RANGE=THISANDFUTURE;TZID=Europe/Warsaw:20261201T080000\r\n\
                     DTSTART;TZID=Europe/Warsaw:20261201T100000\r\nSUMMARY:Inny\r\n"
                )
            ),
            from: date(2026, 11, 14),
            to: date(2026, 12, 31),
            expected: vec![
                "2026-11-17 08:00 Co dwa tygodnie",
                "2026-12-01 10:00 Inny",
                "2026-12-07 11:00 Inny",
            ],
        },
        // THISANDPRIOR is deprecated and unsupported: the override is one occurrence, like any other.
        FutureRow {
            name: "THISANDPRIOR is one instance",
            body: format!(
                "{weekly}{}",
                vevent(
                    "s",
                    "RECURRENCE-ID;RANGE=THISANDPRIOR;TZID=Europe/Warsaw:20261116T090000\r\n\
                     DTSTART;TZID=Europe/Warsaw:20261116T120000\r\nSUMMARY:Jedno\r\n"
                )
            ),
            from: date(2026, 11, 14),
            to: date(2026, 11, 30),
            expected: vec!["2026-11-16 12:00 Jedno", "2026-11-30 09:00 Stand-up"],
        },
        // Without its series the override shows alone, once.
        FutureRow {
            name: "range without a series",
            body: later.clone(),
            from: date(2026, 11, 1),
            to: date(2026, 12, 31),
            expected: vec!["2026-11-16 10:30 Stand-up (nowa pora)"],
        },
        // An instance the series does not have: the override is shown at its own start, and the
        // later instances take its properties.
        FutureRow {
            name: "range at no instance",
            body: format!(
                "{weekly}{}",
                vevent(
                    "s",
                    "RECURRENCE-ID;RANGE=THISANDFUTURE;TZID=Europe/Warsaw:20261117T090000\r\n\
                     DTSTART;TZID=Europe/Warsaw:20261117T090000\r\nSUMMARY:Wtorek\r\n"
                )
            ),
            from: date(2026, 11, 14),
            to: date(2026, 12, 1),
            expected: vec![
                "2026-11-16 09:00 Stand-up",
                "2026-11-17 09:00 Wtorek",
                "2026-11-30 09:00 Wtorek",
            ],
        },
        // Lower-case range and a floating start.
        FutureRow {
            name: "lower case, floating",
            body: vevent(
                "f",
                "DTSTART:20261102T090000\r\nRRULE:FREQ=DAILY;COUNT=3\r\nSUMMARY:Zwykłe\r\n",
            ) + &vevent(
                "f",
                "RECURRENCE-ID;RANGE=thisandfuture:20261103T090000\r\n\
                 DTSTART:20261103T100000\r\nSUMMARY:Późniejsze\r\n",
            ),
            from: date(2026, 11, 1),
            to: date(2026, 11, 30),
            expected: vec![
                "2026-11-02 09:00 Zwykłe",
                "2026-11-03 10:00 Późniejsze",
                "2026-11-04 10:00 Późniejsze",
            ],
        },
    ]
}

#[test]
fn this_and_future() {
    for row in future_rows() {
        let data = parse_calendar_data(&calendar(&row.body, ""), &ParseLimits::default());
        assert_eq!(
            starts(&data, row.from, row.to),
            row.expected,
            "{}",
            row.name
        );
        let (list, truncated) =
            occurrences(&data, row.from, row.to, &warsaw(), &ExpandLimits::default());
        assert!(!truncated, "{}", row.name);
        // A range's occurrences recur (every one of a series does, a lone override's does not).
        let has_series = data.events.iter().any(|e| e.recurrence_id.is_none());
        for o in &list {
            assert_eq!(o.recurring, has_series, "{}", row.name);
        }
        // The instance an occurrence of the range reports is the series' own (what editing it names).
        for o in &list {
            if data.events[o.event].this_and_future && o.recurring {
                assert!(o.instance.is_some(), "{}", row.name);
            }
        }
    }
}

#[test]
fn rdates_and_until() {
    let data = parse_calendar_data(
        &calendar(
            &vevent(
                "r",
                "DTSTART;TZID=Europe/Warsaw:20261103T180000\r\nRRULE:FREQ=WEEKLY;UNTIL=20261117T170000Z\r\n\
                 RDATE;TZID=Europe/Warsaw:20261121T120000,20261128T120000\r\n\
                 RDATE;VALUE=PERIOD:20261205T100000Z/PT1H\r\nSUMMARY:Chór\r\n",
            ),
            "",
        ),
        &ParseLimits::default(),
    );
    assert_eq!(
        starts(&data, date(2026, 11, 1), date(2026, 12, 31)),
        vec![
            "2026-11-03 18:00 Chór",
            "2026-11-10 18:00 Chór",
            "2026-11-17 18:00 Chór",
            "2026-11-21 12:00 Chór",
            "2026-11-28 12:00 Chór",
            "2026-12-05 11:00 Chór"
        ]
    );
    // UNTIL as a date (its whole day), as a local time (that very minute, not after), and in UTC
    // for an all-day series (the day it is in the device's zone).
    let until_starts = |start: &str, until: &str| -> Vec<String> {
        starts(
            &parse_calendar_data(
                &calendar(
                    &vevent(
                        "u",
                        &format!("{start}\r\nRRULE:FREQ=WEEKLY;UNTIL={until}\r\nSUMMARY:Basen\r\n"),
                    ),
                    "",
                ),
                &ParseLimits::default(),
            ),
            date(2026, 11, 1),
            date(2026, 12, 31),
        )
    };
    assert_eq!(
        until_starts("DTSTART;TZID=Europe/Warsaw:20261102T180000", "20261116"),
        vec![
            "2026-11-02 18:00 Basen",
            "2026-11-09 18:00 Basen",
            "2026-11-16 18:00 Basen"
        ]
    );
    assert_eq!(
        until_starts("DTSTART:20261102T180000", "20261116T175900"),
        vec!["2026-11-02 18:00 Basen", "2026-11-09 18:00 Basen"]
    );
    assert_eq!(
        until_starts("DTSTART:20261102T180000", "20261116T180000").len(),
        3
    );
    // (Nov 16, 00:00 in Warsaw)
    assert_eq!(
        until_starts("DTSTART;VALUE=DATE:20261102", "20261115T230000Z"),
        vec![
            "2026-11-02 00:00 Basen",
            "2026-11-09 00:00 Basen",
            "2026-11-16 00:00 Basen"
        ]
    );
    // An unparseable RRULE: DTSTART only.
    let broken = parse_calendar_data(
        &calendar(
            &vevent(
                "b",
                "DTSTART:20261103T180000Z\r\nRRULE:FREQ=CO-TYDZIEŃ\r\nSUMMARY:Zepsute\r\n",
            ),
            "",
        ),
        &ParseLimits::default(),
    );
    assert_eq!(broken.events[0].rrule_text, "FREQ=CO-TYDZIEŃ");
    assert_eq!(
        starts(&broken, date(2026, 11, 1), date(2026, 12, 31)).len(),
        1
    );
    // A series from 1995 asked for 2026 only computes the window.
    let old = parse_calendar_data(
        &calendar(
            &vevent(
                "o",
                "DTSTART;VALUE=DATE:19950321\r\nRRULE:FREQ=YEARLY\r\nSUMMARY:Urodziny Ani\r\n",
            ),
            "",
        ),
        &ParseLimits::default(),
    );
    assert_eq!(
        starts(&old, date(2026, 1, 1), date(2026, 12, 31)),
        vec!["2026-03-21 00:00 Urodziny Ani"]
    );
}

#[test]
fn daylight_saving_on_both_sides() {
    // Europe changes on Oct 25, America on Nov 1: a New York meeting at noon is 18:00, then 17:00
    // for a week, then 18:00 again in Warsaw.
    let ny = parse_calendar_data(
        &calendar(
            &vevent(
                "ny",
                "DTSTART;TZID=America/New_York:20261014T120000\r\nRRULE:FREQ=WEEKLY;COUNT=4\r\nSUMMARY:NY\r\n",
            ),
            "",
        ),
        &ParseLimits::default(),
    );
    assert_eq!(
        starts(&ny, date(2026, 10, 1), date(2026, 11, 30)),
        vec![
            "2026-10-14 18:00 NY",
            "2026-10-21 18:00 NY",
            "2026-10-28 17:00 NY",
            "2026-11-04 18:00 NY"
        ]
    );
    // A Warsaw series keeps its wall-clock time across the change.
    let local = parse_calendar_data(
        &calendar(
            &vevent(
                "w",
                "DTSTART;TZID=Europe/Warsaw:20261019T090000\r\nRRULE:FREQ=WEEKLY;COUNT=2\r\nSUMMARY:Basen\r\n",
            ),
            "",
        ),
        &ParseLimits::default(),
    );
    assert_eq!(
        starts(&local, date(2026, 10, 1), date(2026, 11, 30)),
        vec!["2026-10-19 09:00 Basen", "2026-10-26 09:00 Basen"]
    );
    // The file's own VTIMEZONE does the same without the system's database.
    let own = parse_calendar_data(
        &calendar(
            &vevent(
                "c",
                "DTSTART;TZID=\"Customized Time Zone\":20261019T090000\r\nRRULE:FREQ=WEEKLY;COUNT=2\r\nSUMMARY:Basen\r\n",
            ),
            CUSTOM_ZONE,
        ),
        &ParseLimits::default(),
    );
    assert_eq!(
        starts(&own, date(2026, 10, 1), date(2026, 11, 30)),
        vec!["2026-10-19 09:00 Basen", "2026-10-26 09:00 Basen"]
    );
}

#[test]
fn polish_text() {
    let data = parse_calendar_data(
        &calendar(
            &vevent(
                "p",
                "DTSTART:20261120T170000Z\r\nSUMMARY:Spotkanie z Łukaszem\\, pokój 3\r\n\
                 DESCRIPTION:Zabrać:\\n- żółtą teczkę\\n- ćwiczenia\r\nLOCATION:Kraków\\; ul. Długa 5\r\n\
                 CATEGORIES:Praca,Ważne\r\nCOLOR:tomato\r\n",
            ),
            "",
        ),
        &ParseLimits::default(),
    );
    assert_eq!(data.name, "Święta i spotkania");
    let e = &data.events[0];
    assert_eq!(e.summary, "Spotkanie z Łukaszem, pokój 3");
    assert_eq!(e.description, "Zabrać:\n- żółtą teczkę\n- ćwiczenia");
    assert_eq!(e.location, "Kraków; ul. Długa 5");
    assert_eq!(e.categories, vec!["Praca", "Ważne"]);
    assert_eq!(e.color, "#ff6347");
}

#[test]
fn attendees() {
    // An invitation: its organizer and the people invited, by address (mailto: in any case, the
    // address in lower case), name, answer and role; an attendee without an address is left out.
    let data = parse_calendar_data(
        &calendar(
            &vevent(
                "z",
                "DTSTART:20261120T170000Z\r\nSUMMARY:Planowanie\r\n\
                 ORGANIZER;CN=\"Łucja Żółć\":MAILTO:Lucja@Example.PL\r\n\
                 ATTENDEE;CN=Jan Kowalski;PARTSTAT=ACCEPTED;ROLE=CHAIR:mailto:jan@example.pl\r\n\
                 ATTENDEE;PARTSTAT=tentative;RSVP=TRUE:mailto:ola@example.pl\r\n\
                 ATTENDEE;CN=Sala 3;CUTYPE=ROOM;ROLE=NON-PARTICIPANT:mailto:sala3@example.pl\r\n\
                 ATTENDEE;CN=Bez adresu:\r\n\
                 ATTENDEE:urn:uuid:7b7c\r\n",
            ),
            "",
        ),
        &ParseLimits::default(),
    );
    let e = &data.events[0];
    assert_eq!(e.organizer.address, "lucja@example.pl");
    assert_eq!(e.organizer.name, "Łucja Żółć");
    assert_eq!(e.attendees.len(), 4);
    assert_eq!(e.attendees[0].address, "jan@example.pl");
    assert_eq!(e.attendees[0].name, "Jan Kowalski");
    assert_eq!(e.attendees[0].status, Participation::Accepted);
    assert_eq!(e.attendees[0].role, "CHAIR");
    assert_eq!(e.attendees[1].status, Participation::Tentative);
    assert!(e.attendees[1].name.is_empty());
    // (the default)
    assert_eq!(e.attendees[1].role, "REQ-PARTICIPANT");
    assert_eq!(e.attendees[2].kind, "ROOM");
    // (no PARTSTAT)
    assert_eq!(e.attendees[2].status, Participation::NeedsAction);
    // (not an e-mail: as written)
    assert_eq!(e.attendees[3].address, "urn:uuid:7b7c");
    // A mailing list of 250 invited: the first MaxAttendees kept; an address too long is cut.
    let mut many = String::new();
    for i in 0..250 {
        many.push_str(&format!("ATTENDEE:mailto:osoba{i}@example.pl\r\n"));
    }
    many.push_str(&format!(
        "ORGANIZER:mailto:{}@example.pl\r\n",
        "ż".repeat(400)
    ));
    let listed = parse_calendar_data(
        &calendar(
            &vevent("l", &format!("DTSTART:20261120T170000Z\r\n{many}")),
            "",
        ),
        &ParseLimits::default(),
    );
    let list = &listed.events[0];
    assert_eq!(list.attendees.len(), MAX_ATTENDEES);
    assert_eq!(
        list.attendees.last().unwrap().address,
        "osoba199@example.pl"
    );
    assert_eq!(
        brulion_util::strings::utf16_len(&list.organizer.address),
        MAX_ADDRESS_LENGTH
    );
    // Without ORGANIZER and ATTENDEE: no invitation.
    let none = parse_calendar_data(
        &calendar(&vevent("p", "DTSTART:20261120T170000Z\r\n"), ""),
        &ParseLimits::default(),
    );
    assert!(none.events[0].organizer.address.is_empty());
    assert!(none.events[0].attendees.is_empty());
}

#[test]
fn malformed() {
    // Garbage lines, an event without a UID or a start, an unterminated event.
    let data = "BEGIN:VCALENDAR\r\nto nie jest linia\r\nBEGIN:VEVENT\r\nSUMMARY:Bez UID\r\n\
                DTSTART:20261120T100000Z\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:x\r\nSUMMARY:Bez daty\r\n\
                END:VEVENT\r\nBEGIN:VEVENT\r\nUID:y\r\nDTSTART:jutro\r\nEND:VEVENT\r\n\
                BEGIN:VEVENT\r\nUID:z\r\nDTSTART:20261121T100000Z\r\nSUMMARY:Niedokończone\r\n";
    let parsed = parse_calendar_data(data.as_bytes(), &ParseLimits::default());
    assert!(parsed.malformed);
    assert_eq!(parsed.skipped, 3);
    assert_eq!(parsed.events.len(), 1);
    assert_eq!(parsed.events[0].summary, "Niedokończone");
    // Not a calendar at all: nothing.
    assert!(
        parse_calendar_data(
            b"<html><body>Zaloguj si\xC4\x99</body></html>",
            &ParseLimits::default()
        )
        .events
        .is_empty()
    );
    assert!(
        parse_calendar_data(b"", &ParseLimits::default())
            .events
            .is_empty()
    );
    // Binary garbage does not crash.
    let noise: Vec<u8> = (0..4096usize).map(|i| ((i * 7919) % 256) as u8).collect();
    assert!(
        parse_calendar_data(&noise, &ParseLimits::default())
            .events
            .is_empty()
    );
    // An invalid range gives nothing.
    assert!(list_of(&parsed, date(2026, 12, 1), date(2026, 11, 1)).is_empty());
}

#[test]
fn limits() {
    // More events than allowed: cut, and said.
    let mut many = String::new();
    for i in 0..300 {
        many.push_str(&vevent(
            &format!("e{i}"),
            &format!("DTSTART:20261120T100000Z\r\nSUMMARY:Zdarzenie {i}\r\n"),
        ));
    }
    let mut limits = ParseLimits {
        max_events: 100,
        ..ParseLimits::default()
    };
    let mut data = CalendarData::default();
    append_calendar_data(&mut data, &calendar(&many, ""), "", &limits);
    assert_eq!(data.events.len(), 100);
    assert!(data.truncated);
    // Larger than allowed: refused before parsing.
    limits.max_bytes = 1000;
    let mut big = CalendarData::default();
    append_calendar_data(&mut big, &calendar(&many, ""), "", &limits);
    assert!(big.events.is_empty());
    assert!(big.truncated);
    // A series every minute: at most maxOccurrences.
    let minutes = parse_calendar_data(
        &calendar(
            &vevent(
                "m",
                "DTSTART:20261101T000000Z\r\nRRULE:FREQ=MINUTELY\r\nSUMMARY:Co minutę\r\n",
            ),
            "",
        ),
        &ParseLimits::default(),
    );
    let expand = ExpandLimits {
        max_occurrences: 300,
        ..ExpandLimits::default()
    };
    let (list, truncated) = occurrences(
        &minutes,
        date(2026, 11, 1),
        date(2026, 11, 30),
        &warsaw(),
        &expand,
    );
    assert_eq!(list.len(), 300);
    assert!(truncated);
    // An event lasting fifty years counts as one year.
    let endless = parse_calendar_data(
        &calendar(
            &vevent(
                "l",
                "DTSTART;VALUE=DATE:20260101\r\nDTEND;VALUE=DATE:20760101\r\nSUMMARY:Długo\r\n",
            ),
            "",
        ),
        &ParseLimits::default(),
    );
    assert_eq!(
        list_of(&endless, date(2027, 6, 1), date(2027, 6, 2)).len(),
        0
    );
    assert_eq!(
        list_of(&endless, date(2026, 6, 1), date(2026, 6, 2)).len(),
        1
    );
    // A summary of a megabyte is cut.
    let huge = "ż".repeat(1_000_000);
    let long = parse_calendar_data(
        &calendar(
            &vevent(
                "h",
                &format!("DTSTART:20261120T100000Z\r\nSUMMARY:{huge}\r\n"),
            ),
            "",
        ),
        &ParseLimits::default(),
    );
    assert_eq!(long.events[0].summary.chars().count(), 20_000);
}

#[test]
fn colors() {
    let rows = [
        ("hex", "#1A2B3C", "#1a2b3c"),
        ("apple alpha", "#FF2968FF", "#ff2968"),
        ("short", "#f80", "#ff8800"),
        ("css name", "Turquoise", "#40e0d0"),
        ("garbage", "zielony", ""),
        ("empty", "", ""),
    ];
    for (name, value, expected) in rows {
        assert_eq!(normalized_color(value), expected, "{name}");
    }
}

#[test]
fn a_date_in_year_one_and_the_end_of_9999_expand_without_panics() {
    let data = parse_calendar_data(
        &calendar(
            &(vevent(
                "a",
                "DTSTART;VALUE=DATE:00010101\r\nRRULE:FREQ=YEARLY\r\nSUMMARY:Początek\r\n",
            ) + &vevent(
                "b",
                "DTSTART:99991231T230000Z\r\nDTEND:99991231T235900Z\r\nSUMMARY:Koniec\r\n",
            )),
            "",
        ),
        &ParseLimits::default(),
    );
    let _ = occurrences(
        &data,
        date(1, 1, 1),
        date(1, 12, 31),
        &warsaw(),
        &ExpandLimits::default(),
    );
    let _ = occurrences(
        &data,
        date(9999, 12, 1),
        date(9999, 12, 31),
        &TimeZone::UTC,
        &ExpandLimits::default(),
    );
}

proptest! {
    /// Garbage never panics the parser or the expansion, and what it expands is bounded.
    #[test]
    fn garbage_is_survived(text in "\\PC{0,300}") {
        let data = parse_calendar_data(
            format!("BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:x\r\nDTSTART:20261120T100000Z\r\n{text}\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n").as_bytes(),
            &ParseLimits::default(),
        );
        let (list, _) = occurrences(&data, date(2026, 11, 1), date(2026, 12, 31), &warsaw(), &ExpandLimits::default());
        prop_assert!(list.len() <= 20_000);
    }

    #[test]
    fn colors_are_hex_or_nothing(value in "\\PC{0,12}") {
        let color = normalized_color(&value);
        prop_assert!(color.is_empty() || (color.len() == 7 && color.starts_with('#')));
    }
}
