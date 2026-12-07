//! Changes of CalDAV events as one decision (`eventchange`): an edit's times resolved against the
//! event (moved keeping its length, a day or a time alone, all-day and timed both ways, across a
//! daylight-saving change), the event's fields as the dialog shows them (a series, an occurrence,
//! a moved one, a left-out one, another zone, all-day, a rule Brulion cannot show), the change an
//! intent makes of a calendar (created — twice is once —, changed, one occurrence changed or left
//! out, deleted; what a subscription, a read-only, a tasks-only or a hidden calendar refuses), the
//! outbox's bookkeeping, intents as JSON (malformed ones refused) and the inbox's files. Polish
//! text (`tst_caldav_eventchange`).

use brulion_caldav::eventchange::{
    EventFields, EventIntent, EventMoment, EventPatch, EventProblem, IntentKind,
    MAX_ANSWER_ADDRESSES, add_to_outbox, edited_fields, event_fields, events_of, inbox_folder,
    instance_from_text, instance_text, new_event_path, new_event_uid, new_intent_id,
    pending_intents, planned_change, post_intent, problem_code, problem_text, with_intents,
    writable_problem,
};
use brulion_caldav::eventedit::{
    EventEdit, answer_invitation, answer_occurrence, exclude_occurrence, new_event, patch_event,
};
use brulion_caldav::events::{
    MAX_ADDRESS_LENGTH, MAX_ATTENDEES, Participation, occurrences, parse_calendar_data,
};
use brulion_caldav::files::MemFiles;
use brulion_caldav::store::{
    CalendarEntry, CalendarSettings, CalendarState, CalendarStore, EventChange, EventChangeKind,
    Resource, Subscription,
};
use brulion_caldav::taskmap::TodoContext;
use brulion_dates::DateSpec;
use brulion_io::ical::DateTimeValue;
use brulion_qtjson::{JsonFormat, Object, Value, parse, to_json};
use jiff::Timestamp;
use jiff::civil::{Date, Time, date};
use jiff::tz::TimeZone;
use proptest::prelude::*;

const HOME: &str = "/dav/praca/";

fn warsaw() -> TimeZone {
    TimeZone::get("Europe/Warsaw").expect("the time zone database is bundled for the tests")
}

fn hm(h: i8, m: i8) -> Time {
    Time::new(h, m, 0, 0).unwrap()
}

fn iso(d: Date) -> String {
    format!("{:04}-{:02}-{:02}", d.year(), d.month(), d.day())
}

fn clock(t: Time) -> String {
    format!("{:02}:{:02}", t.hour(), t.minute())
}

/// "2026-11-20 09:30/2026-11-20 10:15" (timed) or "2026-11-20/2026-11-22" (all-day, last day).
fn describe(e: &EventEdit) -> String {
    let end_date = e.end_date.unwrap_or(e.start_date);
    match e.start_time {
        None => format!("{}/{}", iso(e.start_date), iso(end_date)),
        Some(start) => format!(
            "{} {}/{} {}",
            iso(e.start_date),
            clock(start),
            iso(end_date),
            clock(e.end_time.unwrap_or(Time::midnight()))
        ),
    }
}

fn parse_day(text: &str) -> Date {
    Date::new(
        text[..4].parse().unwrap(),
        text[5..7].parse().unwrap(),
        text[8..10].parse().unwrap(),
    )
    .unwrap()
}

fn parse_clock(text: &str) -> Time {
    hm(text[..2].parse().unwrap(), text[3..5].parse().unwrap())
}

/// The fields of an event as `describe` writes them ("" none).
fn fields_of(spec: &str) -> Option<EventFields> {
    if spec.is_empty() {
        return None;
    }
    let parts: Vec<&str> = spec.split('/').collect();
    let a: Vec<&str> = parts[0].split(' ').collect();
    let b: Vec<&str> = parts[1].split(' ').collect();
    let mut edit = EventEdit::new("Spotkanie zespołu", parse_day(a[0]));
    edit.rule_changed = false;
    edit.reminder_changed = false;
    edit.end_date = Some(parse_day(b[0]));
    if a.len() > 1 {
        edit.start_time = Some(parse_clock(a[1]));
        edit.end_time = Some(parse_clock(b[1]));
    }
    Some(EventFields {
        edit,
        rule_text: String::new(),
        path: String::new(),
        event: 0,
        recurring: false,
    })
}

/// "" none, "14:00" a time alone, "2026-11-23" a day, "2026-11-23 14:00" both.
fn moment_of(text: &str) -> Option<EventMoment> {
    if text.is_empty() {
        return None;
    }
    if !text.contains('-') {
        return Some(EventMoment::Time(parse_clock(text)));
    }
    let parts: Vec<&str> = text.split(' ').collect();
    let mut d = DateSpec::day(parse_day(parts[0]));
    if parts.len() > 1 {
        d.time = Some(parse_clock(parts[1]));
    }
    Some(EventMoment::Day(d))
}

fn vevent(uid: &str, lines: &str) -> String {
    format!("BEGIN:VEVENT\r\nUID:{uid}\r\nDTSTAMP:20261001T000000Z\r\n{lines}END:VEVENT\r\n")
}

fn ics(body: &str) -> Vec<u8> {
    format!("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Test//EN\r\n{body}END:VCALENDAR\r\n")
        .into_bytes()
}

fn resource(etag: &str, uid: &str, body: &str) -> Resource {
    Resource {
        etag: etag.to_owned(),
        uid: uid.to_owned(),
        kind: "VEVENT".to_owned(),
        data: ics(body),
    }
}

/// A weekly stand-up from 14 October (10:00–10:15 in Warsaw) with its 21 October occurrence moved
/// to the 23rd and its 28 October one left out, a call set in New York's time, a holiday of three
/// days, a series Brulion's rules cannot show, a coffee just before the clocks change.
fn praca() -> CalendarState {
    let mut s = CalendarState::default();
    let mut add = |name: &str, uid: &str, body: String| {
        s.resources
            .insert(format!("{HOME}{name}"), resource("\"1\"", uid, &body));
    };
    add(
        "stand.ics",
        "stand",
        vevent(
            "stand",
            "DTSTART;TZID=Europe/Warsaw:20261014T100000\r\nDTEND;TZID=Europe/Warsaw:20261014T101500\r\n\
             RRULE:FREQ=WEEKLY\r\nEXDATE;TZID=Europe/Warsaw:20261028T100000\r\n\
             SUMMARY:Zażółć gęślą jaźń\r\nLOCATION:Sala B\r\n\
             BEGIN:VALARM\r\nACTION:DISPLAY\r\nTRIGGER:-PT10M\r\nEND:VALARM\r\n",
        ) + &vevent(
            "stand",
            "RECURRENCE-ID;TZID=Europe/Warsaw:20261021T100000\r\n\
             DTSTART;TZID=Europe/Warsaw:20261023T120000\r\nDTEND;TZID=Europe/Warsaw:20261023T130000\r\n\
             SUMMARY:Zażółć (przeniesione)\r\n",
        ),
    );
    add(
        "nowy-jork.ics",
        "nowy-jork",
        vevent(
            "nowy-jork",
            "DTSTART;TZID=America/New_York:20261120T090000\r\n\
             DTEND;TZID=America/New_York:20261120T100000\r\nSUMMARY:Rozmowa z Nowym Jorkiem\r\n",
        ),
    );
    add(
        "urlop.ics",
        "urlop",
        vevent(
            "urlop",
            "DTSTART;VALUE=DATE:20261123\r\nDTEND;VALUE=DATE:20261126\r\nSUMMARY:Urlop w Zakopanem\r\n\
             BEGIN:VALARM\r\nACTION:DISPLAY\r\nTRIGGER:-P1D\r\nEND:VALARM\r\n",
        ),
    );
    add(
        "dziwny.ics",
        "dziwny",
        vevent(
            "dziwny",
            "DTSTART:20261001T080000Z\r\nDTEND:20261001T090000Z\r\nRRULE:FREQ=WEEKLY;COUNT=4\r\n\
             SUMMARY:Cztery razy\r\n",
        ),
    );
    add(
        "pierwszy.ics",
        "pierwszy",
        vevent(
            "pierwszy",
            "DTSTART:20261005T080000\r\nDTEND:20261005T083000\r\nRRULE:FREQ=WEEKLY\r\n\
             EXDATE:20261005T080000,20261012T080000\r\nSUMMARY:Bez pierwszego\r\n",
        ),
    );
    add(
        "odwolane.ics",
        "odwolane",
        vevent(
            "odwolane",
            "DTSTART:20261106T120000\r\nSTATUS:CANCELLED\r\nSUMMARY:Odwołane\r\n",
        ),
    );
    add(
        "zaproszenie.ics",
        "zaproszenie",
        vevent(
            "zaproszenie",
            "RECURRENCE-ID:20261110T100000\r\nDTSTART:20261110T110000\r\n\
             DTEND:20261110T120000\r\nSUMMARY:Jedno spotkanie z serii\r\n",
        ),
    );
    add(
        "kawa.ics",
        "kawa",
        vevent(
            "kawa",
            "DTSTART;TZID=Europe/Warsaw:20261021T100000\r\nDTEND;TZID=Europe/Warsaw:20261021T103000\r\n\
             SUMMARY:Kawa z Łucją\r\n",
        ),
    );
    s
}

fn praca_entry() -> CalendarEntry {
    CalendarEntry {
        id: "c-1".to_owned(),
        account: "a-1".to_owned(),
        url: "https://dav.example.pl/dav/praca/".to_owned(),
        name: "Praca".to_owned(),
        ..CalendarEntry::default()
    }
}

fn context() -> TodoContext {
    TodoContext::new(
        date(2026, 11, 20)
            .at(10, 0, 0, 0)
            .to_zoned_datetime(warsaw())
            .unwrap(),
        Some(warsaw()),
    )
}

fn utc(y: i16, mo: i8, d: i8, h: i8, mi: i8) -> Timestamp {
    date(y, mo, d)
        .at(h, mi, 0, 0)
        .to_zoned_datetime(TimeZone::UTC)
        .unwrap()
        .timestamp()
}

fn intent(kind: IntentKind, uid: &str, instance: &str) -> EventIntent {
    EventIntent {
        kind,
        id: new_intent_id(utc(2026, 11, 20, 9, 0)),
        calendar_id: "c-1".to_owned(),
        uid: uid.to_owned(),
        instance: instance_from_text(instance),
        at: Some(utc(2026, 11, 20, 9, 0)),
        ..EventIntent::default()
    }
}

/// The occurrences of `uid` in [from, to] as "2026-10-23 12:00 Title".
fn shown(state: &CalendarState, uid: &str, from: Date, to: Date) -> Vec<String> {
    let data = events_of(state);
    occurrences(&data, from, to, &warsaw(), &Default::default())
        .0
        .iter()
        .filter(|o| o.uid == uid)
        .map(|o| {
            format!(
                "{} {} {}",
                iso(o.start.date),
                clock(o.start.time),
                data.events[o.event].summary
            )
        })
        .collect()
}

fn text_of(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn planned(
    entry: &CalendarEntry,
    state: &CalendarState,
    i: &EventIntent,
) -> Result<brulion_caldav::eventchange::Planned, EventProblem> {
    planned_change(entry, state, i, &context())
}

#[test]
fn edited_times() {
    let timed = "2026-11-20 09:30/2026-11-20 10:15";
    let days = "2026-11-20/2026-11-22";
    let night = "2026-11-20 22:00/2026-11-21 02:00";
    // (name, current, start, end, allDay (-1: not given), expected: describe(), or a problem code)
    let rows: Vec<(&str, &str, &str, &str, i32, &str)> = vec![
        (
            "new at a time: an hour",
            "",
            "2026-12-01 10:00",
            "",
            -1,
            "2026-12-01 10:00/2026-12-01 11:00",
        ),
        (
            "new on a day: all-day",
            "",
            "2026-12-01",
            "",
            -1,
            "2026-12-01/2026-12-01",
        ),
        (
            "new over three days",
            "",
            "2026-12-01",
            "2026-12-03",
            -1,
            "2026-12-01/2026-12-03",
        ),
        (
            "new with an end time",
            "",
            "2026-12-01 10:00",
            "11:30",
            -1,
            "2026-12-01 10:00/2026-12-01 11:30",
        ),
        (
            "new over midnight",
            "",
            "2026-12-01 23:00",
            "01:00",
            -1,
            "2026-12-01 23:00/2026-12-02 01:00",
        ),
        (
            "new with an end day and time",
            "",
            "2026-12-01 22:00",
            "2026-12-02 02:00",
            -1,
            "2026-12-01 22:00/2026-12-02 02:00",
        ),
        (
            "new ending another day: an hour later then",
            "",
            "2026-12-01 10:00",
            "2026-12-02",
            -1,
            "2026-12-01 10:00/2026-12-02 11:00",
        ),
        (
            "new at a time by the flag",
            "",
            "2026-12-01",
            "",
            0,
            "2026-12-01 09:00/2026-12-01 10:00",
        ),
        ("new without a day", "", "", "", -1, "no_start"),
        ("new at a time alone", "", "10:00", "", -1, "no_start"),
        (
            "new ending before it starts",
            "",
            "2026-12-03",
            "2026-12-01",
            -1,
            "end_before_start",
        ),
        (
            "new ending before its time",
            "",
            "2026-12-01 10:00",
            "2026-12-01 09:00",
            -1,
            "end_before_start",
        ),
        (
            "new all-day at a time",
            "",
            "2026-12-01 10:00",
            "",
            1,
            "all_day_with_time",
        ),
        (
            "new all-day ending at a time",
            "",
            "2026-12-01",
            "2026-12-02 10:00",
            -1,
            "all_day_with_time",
        ),
        ("nothing given: kept", timed, "", "", -1, timed),
        (
            "moved to a day: its time and length",
            timed,
            "2026-11-23",
            "",
            -1,
            "2026-11-23 09:30/2026-11-23 10:15",
        ),
        (
            "moved to a time: its length",
            timed,
            "2026-11-23 14:00",
            "",
            -1,
            "2026-11-23 14:00/2026-11-23 14:45",
        ),
        (
            "a time alone: its day",
            timed,
            "08:00",
            "",
            -1,
            "2026-11-20 08:00/2026-11-20 08:45",
        ),
        (
            "late: over midnight",
            timed,
            "23:50",
            "",
            -1,
            "2026-11-20 23:50/2026-11-21 00:35",
        ),
        (
            "its end at its start: no length",
            timed,
            "",
            "09:30",
            -1,
            "2026-11-20 09:30/2026-11-20 09:30",
        ),
        (
            "its end alone",
            timed,
            "",
            "12:00",
            -1,
            "2026-11-20 09:30/2026-11-20 12:00",
        ),
        (
            "its end as a day: its end time",
            timed,
            "",
            "2026-11-21",
            -1,
            "2026-11-20 09:30/2026-11-21 10:15",
        ),
        (
            "its end before its start",
            timed,
            "",
            "2026-11-19 12:00",
            -1,
            "end_before_start",
        ),
        (
            "timed to all-day",
            timed,
            "",
            "",
            1,
            "2026-11-20/2026-11-20",
        ),
        (
            "all-day yet a time",
            timed,
            "10:00",
            "",
            1,
            "all_day_with_time",
        ),
        (
            "over the night, moved",
            night,
            "2026-11-27",
            "",
            -1,
            "2026-11-27 22:00/2026-11-28 02:00",
        ),
        (
            "over the night, all-day: both days",
            night,
            "",
            "",
            1,
            "2026-11-20/2026-11-21",
        ),
        ("all-day: kept", days, "", "", -1, days),
        (
            "all-day moved: its days",
            days,
            "2026-12-01",
            "",
            -1,
            "2026-12-01/2026-12-03",
        ),
        (
            "all-day at a time",
            days,
            "2026-11-20 10:00",
            "",
            -1,
            "2026-11-20 10:00/2026-11-20 11:00",
        ),
        (
            "all-day at a time alone",
            days,
            "10:00",
            "",
            -1,
            "2026-11-20 10:00/2026-11-20 11:00",
        ),
        (
            "all-day to timed by the flag",
            days,
            "",
            "",
            0,
            "2026-11-20 09:00/2026-11-20 10:00",
        ),
        (
            "all-day, a later last day",
            days,
            "",
            "2026-11-25",
            -1,
            "2026-11-20/2026-11-25",
        ),
        (
            "all-day, a last day before",
            days,
            "",
            "2026-11-19",
            -1,
            "end_before_start",
        ),
        // The wall clock, never an instant: a week later is 10:00 again although the clocks went back.
        (
            "across the clock change",
            "2026-10-21 10:00/2026-10-21 11:00",
            "2026-10-28",
            "",
            -1,
            "2026-10-28 10:00/2026-10-28 11:00",
        ),
    ];
    for (name, current, start, end, all_day, expected) in rows {
        let mut patch = EventPatch::default();
        if current.is_empty() {
            patch.title = Some("Wizyta u dentysty — ząb".to_owned());
        }
        patch.times.start = moment_of(start);
        patch.times.end = moment_of(end);
        if all_day >= 0 {
            patch.times.all_day = Some(all_day == 1);
        }
        let edit = edited_fields(fields_of(current).as_ref(), &patch);
        if expected.contains('_') {
            let problem = edit.expect_err(name);
            assert_eq!(problem_code(problem), expected, "{name}");
            continue;
        }
        let edit = edit.unwrap_or_else(|p| panic!("{name}: {}", problem_code(p)));
        assert_eq!(describe(&edit), expected, "{name}");
    }
}

#[test]
fn edited_texts() {
    let mut current = fields_of("2026-11-20 09:30/2026-11-20 10:15").unwrap();
    current.edit.location = "Sala B".to_owned();
    current.edit.description = "Plan na grudzień".to_owned();
    current.edit.rule = "every week".to_owned();
    current.rule_text = "FREQ=WEEKLY".to_owned();
    current.edit.reminder_minutes = 10;
    // Nothing given: all kept, the rule and reminder not rewritten.
    let mut edit = edited_fields(Some(&current), &EventPatch::default()).unwrap();
    assert_eq!(edit.title, "Spotkanie zespołu");
    assert_eq!(edit.location, "Sala B");
    assert_eq!(edit.rule, "every week");
    assert!(!edit.rule_changed);
    assert_eq!(edit.reminder_minutes, 10);
    assert!(!edit.reminder_changed);
    // Each one given is set: "" removes; the rule in its canonical form.
    let mut patch = EventPatch {
        title: Some("Zebranie: żółta kartka".to_owned()),
        location: Some(String::new()),
        description: Some("Druga linia\nżółw".to_owned()),
        rule: Some("co 2 tygodnie".to_owned()),
        reminder_minutes: Some(-1),
        ..EventPatch::default()
    };
    edit = edited_fields(Some(&current), &patch).unwrap();
    assert_eq!(edit.title, "Zebranie: żółta kartka");
    assert!(edit.location.is_empty());
    assert_eq!(edit.description, "Druga linia\nżółw");
    assert_eq!(edit.rule, "every 2 weeks");
    assert!(edit.rule_changed);
    assert_eq!(edit.reminder_minutes, -1);
    assert!(edit.reminder_changed);
    // The same rule given again is written again (a rule the server wrote in its own words, too).
    patch = EventPatch {
        rule: Some(String::new()),
        ..EventPatch::default()
    };
    edit = edited_fields(Some(&current), &patch).unwrap();
    assert!(edit.rule_changed && edit.rule.is_empty());
    // Refused: a title of spaces, a rule nobody understands, a reminder before the epoch.
    patch = EventPatch {
        title: Some("   ".to_owned()),
        ..EventPatch::default()
    };
    assert_eq!(
        edited_fields(Some(&current), &patch),
        Err(EventProblem::NoTitle)
    );
    patch = EventPatch {
        rule: Some("co kiedyś".to_owned()),
        ..EventPatch::default()
    };
    assert_eq!(
        edited_fields(Some(&current), &patch),
        Err(EventProblem::UnknownRule)
    );
    // A new event: its rule and reminder are what was given.
    patch = EventPatch {
        title: Some("Basen".to_owned()),
        reminder_minutes: Some(30),
        ..EventPatch::default()
    };
    patch.times.start = Some(EventMoment::Day(DateSpec::new(
        date(2026, 12, 2),
        Some(hm(7, 0)),
    )));
    let edit = edited_fields(None, &patch).unwrap();
    assert_eq!(edit.reminder_minutes, 30);
    assert!(edit.rule.is_empty());
}

#[test]
fn fields() {
    type FieldRow<'a> = (
        &'a str,
        &'a str,
        &'a str,
        &'a str,
        &'a str,
        &'a str,
        i32,
        bool,
    );
    // (name, uid, instance, expected: describe() or a problem code, title, rule, reminder, recurring)
    let rows: Vec<FieldRow<'_>> = vec![
        (
            "the series",
            "stand",
            "",
            "2026-10-14 10:00/2026-10-14 10:15",
            "Zażółć gęślą jaźń",
            "every week",
            10,
            true,
        ),
        (
            "an occurrence",
            "stand",
            "20261104T100000@Europe/Warsaw",
            "2026-11-04 10:00/2026-11-04 10:15",
            "Zażółć gęślą jaźń",
            "every week",
            10,
            true,
        ),
        (
            "the moved one",
            "stand",
            "20261021T100000@Europe/Warsaw",
            "2026-10-23 12:00/2026-10-23 13:00",
            "Zażółć (przeniesione)",
            "",
            -1,
            true,
        ),
        (
            "the left-out one",
            "stand",
            "20261028T100000@Europe/Warsaw",
            "no_occurrence",
            "",
            "",
            -1,
            false,
        ),
        (
            "never one",
            "stand",
            "20261015T100000@Europe/Warsaw",
            "no_occurrence",
            "",
            "",
            -1,
            false,
        ),
        (
            "New York's time on Warsaw's clock",
            "nowy-jork",
            "",
            "2026-11-20 15:00/2026-11-20 16:00",
            "Rozmowa z Nowym Jorkiem",
            "",
            -1,
            false,
        ),
        (
            "all-day: its last day",
            "urlop",
            "",
            "2026-11-23/2026-11-25",
            "Urlop w Zakopanem",
            "",
            1440,
            false,
        ),
        (
            "an occurrence of no series",
            "urlop",
            "20261123",
            "no_occurrence",
            "",
            "",
            -1,
            false,
        ),
        (
            "a rule Brulion cannot show",
            "dziwny",
            "",
            "2026-10-01 10:00/2026-10-01 11:00",
            "Cztery razy",
            "",
            -1,
            true,
        ),
        ("no such event", "brak", "", "not_found", "", "", -1, false),
        (
            "a series without its first day",
            "pierwszy",
            "",
            "2026-10-05 08:00/2026-10-05 08:30",
            "Bez pierwszego",
            "every week",
            -1,
            true,
        ),
        (
            "cancelled",
            "odwolane",
            "",
            "no_occurrence",
            "",
            "",
            -1,
            false,
        ),
        (
            "a lone exception: itself",
            "zaproszenie",
            "",
            "2026-11-10 11:00/2026-11-10 12:00",
            "Jedno spotkanie z serii",
            "",
            -1,
            true,
        ),
        (
            "a lone exception: another occurrence",
            "zaproszenie",
            "20261117T100000",
            "no_occurrence",
            "",
            "",
            -1,
            false,
        ),
    ];
    let data = events_of(&praca());
    for (name, uid, instance, expected, title, rule, reminder, recurring) in rows {
        let f = event_fields(&data, uid, instance_from_text(instance).as_ref(), &warsaw());
        if expected.contains('_') {
            let problem = f.expect_err(name);
            assert_eq!(problem_code(problem), expected, "{name}");
            continue;
        }
        let f = f.unwrap_or_else(|p| panic!("{name}: {}", problem_code(p)));
        assert_eq!(describe(&f.edit), expected, "{name}");
        assert_eq!(f.edit.title, title, "{name}");
        assert_eq!(f.edit.rule, rule, "{name}");
        assert_eq!(f.edit.reminder_minutes, reminder, "{name}");
        assert_eq!(f.recurring, recurring, "{name}");
        // what the event is, not an edit of it
        assert!(!f.edit.rule_changed, "{name}");
        assert!(!f.edit.reminder_changed, "{name}");
        assert_eq!(f.path, format!("{HOME}{uid}.ics"), "{name}");
        assert_eq!(data.events[f.event].uid, uid, "{name}");
        if uid == "dziwny" {
            assert_eq!(f.rule_text, "FREQ=WEEKLY;COUNT=4", "{name}");
        }
    }
}

#[test]
fn created() {
    let mut i = intent(IntentKind::Create, "brulion-event-obiad", "");
    i.patch.title = Some("Obiad z Zosią".to_owned());
    i.patch.location = Some("Kraków, ul. Łobzowska".to_owned());
    i.patch.times.start = Some(EventMoment::Day(DateSpec::new(
        date(2026, 12, 1),
        Some(hm(13, 0)),
    )));
    i.patch.times.end = Some(EventMoment::Time(hm(14, 30)));
    i.patch.rule = Some("co tydzień".to_owned());
    i.patch.reminder_minutes = Some(15);
    let planned_change_ =
        planned(&praca_entry(), &praca(), &i).unwrap_or_else(|p| panic!("{}", problem_code(p)));
    let change = &planned_change_.change;
    assert_eq!(change.kind, EventChangeKind::Create);
    assert_eq!(change.uid, "brulion-event-obiad");
    assert_eq!(change.path, format!("{HOME}brulion-event-obiad.ics"));
    assert_eq!(change.at, i.at);
    let text = text_of(&change.data);
    assert!(text.contains("SUMMARY:Obiad z Zosią"), "{text}");
    assert!(text.contains("LOCATION:Kraków\\, ul. Łobzowska"));
    assert!(text.contains("DTSTART;TZID=Europe/Warsaw:20261201T130000"));
    assert!(text.contains("DTEND;TZID=Europe/Warsaw:20261201T143000"));
    assert!(text.contains("RRULE:FREQ=WEEKLY"));
    assert!(text.contains("TRIGGER:-PT15M"));
    assert!(text.contains("BEGIN:VTIMEZONE"));
    assert_eq!(
        describe(planned_change_.result.as_ref().unwrap()),
        "2026-12-01 13:00/2026-12-01 14:30"
    );
    // All-day: dates, no zone.
    i.patch = EventPatch {
        title: Some("Wigilia".to_owned()),
        ..EventPatch::default()
    };
    i.patch.times.start = Some(EventMoment::Day(DateSpec::day(date(2026, 12, 24))));
    let day = planned(&praca_entry(), &praca(), &i).unwrap();
    let day_text = text_of(&day.change.data);
    assert!(day_text.contains("DTSTART;VALUE=DATE:20261224"));
    assert!(day_text.contains("DTEND;VALUE=DATE:20261225"));
    // A device on UTC writes UTC; one without a zone the wall clock as it is (floating).
    i.patch.times.start = Some(EventMoment::Day(DateSpec::new(
        date(2026, 12, 1),
        Some(hm(13, 0)),
    )));
    let mut utc_ctx = context();
    utc_ctx.zone = Some(TimeZone::UTC);
    let in_utc = planned_change(&praca_entry(), &praca(), &i, &utc_ctx).unwrap();
    assert!(text_of(&in_utc.change.data).contains("DTSTART:20261201T130000Z"));
    let mut floating = context();
    floating.zone = None;
    let in_no_zone = planned_change(&praca_entry(), &praca(), &i, &floating).unwrap();
    assert!(text_of(&in_no_zone.change.data).contains("DTSTART:20261201T130000\r\n"));
}

#[test]
fn created_twice_is_once() {
    // The run took an intent, then could not delete its file: taken again, it changes the event it
    // made instead of making a second one.
    let mut i = intent(IntentKind::Create, "brulion-event-raz", "");
    i.patch.title = Some("Spacer nad Wisłą".to_owned());
    i.patch.times.start = Some(EventMoment::Day(DateSpec::new(
        date(2026, 12, 5),
        Some(hm(15, 0)),
    )));
    let mut state = praca();
    let first = planned(&praca_entry(), &state, &i).unwrap().change;
    add_to_outbox(&mut state, first.clone());
    let again = planned(&praca_entry(), &state, &i).unwrap().change;
    assert_eq!(again.kind, EventChangeKind::Update);
    assert_eq!(again.path, first.path);
    add_to_outbox(&mut state, again);
    assert_eq!(state.outbox.len(), 1);
    // still new to the server
    assert_eq!(state.outbox[0].kind, EventChangeKind::Create);
    assert_eq!(
        shown(
            &state,
            "brulion-event-raz",
            date(2026, 12, 1),
            date(2026, 12, 31)
        ),
        vec!["2026-12-05 15:00 Spacer nad Wisłą"]
    );
}

#[test]
fn changed() {
    // The title alone: the event stays at its instant (written on the device's clock now).
    let mut i = intent(IntentKind::Change, "nowy-jork", "");
    i.patch.title = Some("Rozmowa z Nowym Jorkiem (przełożona)".to_owned());
    let p = planned(&praca_entry(), &praca(), &i).unwrap();
    let result = p.result.as_ref().unwrap();
    assert_eq!(Some(result.title.clone()), i.patch.title);
    assert_eq!(describe(result), "2026-11-20 15:00/2026-11-20 16:00");
    assert_eq!(p.change.kind, EventChangeKind::Update);
    assert_eq!(p.change.path, format!("{HOME}nowy-jork.ics"));
    let data = text_of(&p.change.data);
    assert!(data.contains("SUMMARY:Rozmowa z Nowym Jorkiem (przełożona)"));
    assert!(data.contains("DTSTART;TZID=Europe/Warsaw:20261120T150000"));
    assert!(data.contains("DTEND;TZID=Europe/Warsaw:20261120T160000"));
    // The whole series moved by an hour: its rule, its exception and its left-out day stay.
    i = intent(IntentKind::Change, "stand", "");
    i.patch.times.start = Some(EventMoment::Time(hm(11, 0)));
    let mut state = praca();
    let change = planned(&praca_entry(), &state, &i).unwrap().change;
    add_to_outbox(&mut state, change.clone());
    assert_eq!(
        shown(&state, "stand", date(2026, 10, 14), date(2026, 11, 4)),
        vec![
            "2026-10-14 11:00 Zażółć gęślą jaźń",
            "2026-10-23 12:00 Zażółć (przeniesione)",
            "2026-11-04 11:00 Zażółć gęślą jaźń"
        ]
    );
    assert!(text_of(&change.data).contains("RRULE:FREQ=WEEKLY"));
    assert!(text_of(&change.data).contains("TRIGGER:-PT10M"));
    // A series renamed only: its left-out days stay as the server wrote them.
    i = intent(IntentKind::Change, "pierwszy", "");
    i.patch.title = Some("Bez dwóch pierwszych".to_owned());
    let change = planned(&praca_entry(), &praca(), &i).unwrap().change;
    let text = text_of(&change.data);
    assert!(
        text.contains("EXDATE:20261005T080000,20261012T080000"),
        "{text}"
    );
    // An event without a length moved: still without one.
    let mut chwila = CalendarState::default();
    chwila.resources.insert(
        format!("{HOME}chwila.ics"),
        resource(
            "\"1\"",
            "chwila",
            &vevent(
                "chwila",
                "DTSTART;TZID=Europe/Warsaw:20261021T100000\r\n\
                 DTEND;TZID=Europe/Warsaw:20261021T100000\r\nSUMMARY:Chwila\r\n",
            ),
        ),
    );
    i = intent(IntentKind::Change, "chwila", "");
    i.patch.times.start = Some(EventMoment::Day(DateSpec::day(date(2026, 10, 22))));
    let change = planned(&praca_entry(), &chwila, &i).unwrap().change;
    assert!(text_of(&change.data).contains("DTEND;TZID=Europe/Warsaw:20261022T100000\r\n"));
    // An all-day event made a timed one.
    i = intent(IntentKind::Change, "urlop", "");
    i.patch.times.start = Some(EventMoment::Time(hm(8, 0)));
    i.patch.times.end = Some(EventMoment::Day(DateSpec::new(
        date(2026, 11, 25),
        Some(hm(16, 0)),
    )));
    let change = planned(&praca_entry(), &praca(), &i).unwrap().change;
    let text = text_of(&change.data);
    assert!(text.contains("DTSTART;TZID=Europe/Warsaw:20261123T080000"));
    assert!(text.contains("DTEND;TZID=Europe/Warsaw:20261125T160000"));
    // Without an end: an hour, to the second.
    i.patch.times.end = None;
    let change = planned(&praca_entry(), &praca(), &i).unwrap().change;
    assert!(text_of(&change.data).contains("DTEND;TZID=Europe/Warsaw:20261123T090000\r\n"));
}

#[test]
fn occurrence_changed() {
    // 4 November alone, an hour later: an override of its own; the series unchanged.
    let mut i = intent(IntentKind::Change, "stand", "20261104T100000@Europe/Warsaw");
    i.patch.times.start = Some(EventMoment::Time(hm(11, 0)));
    i.patch.title = Some("Zażółć — wyjątkowo później".to_owned());
    let mut state = praca();
    let change = planned(&praca_entry(), &state, &i).unwrap().change;
    assert_eq!(change.kind, EventChangeKind::Update);
    let text = text_of(&change.data);
    assert!(text.contains("RECURRENCE-ID;TZID=Europe/Warsaw:20261104T100000"));
    assert!(text.contains("DTSTART;TZID=Europe/Warsaw:20261104T110000"));
    add_to_outbox(&mut state, change);
    assert_eq!(
        shown(&state, "stand", date(2026, 11, 1), date(2026, 11, 11)),
        vec![
            "2026-11-04 11:00 Zażółć — wyjątkowo później",
            "2026-11-11 10:00 Zażółć gęślą jaźń"
        ]
    );
    // The moved one again: its override changes, no second one.
    i = intent(IntentKind::Change, "stand", "20261021T100000@Europe/Warsaw");
    i.patch.title = Some("Zażółć (przeniesione na piątek)".to_owned());
    let change = planned(&praca_entry(), &state, &i).unwrap().change;
    assert_eq!(
        text_of(&change.data)
            .matches("RECURRENCE-ID;TZID=Europe/Warsaw:20261021T100000")
            .count(),
        1
    );
    add_to_outbox(&mut state, change);
    assert_eq!(
        shown(&state, "stand", date(2026, 10, 19), date(2026, 10, 25)),
        vec!["2026-10-23 12:00 Zażółć (przeniesione na piątek)"]
    );
}

#[test]
fn occurrence_of_the_first_event() {
    // The series is the calendar's only event: still an exception of its own, the series kept.
    let mut state = CalendarState::default();
    let stand = praca().resources[&format!("{HOME}stand.ics")].clone();
    state.resources.insert(format!("{HOME}stand.ics"), stand);
    let mut i = intent(IntentKind::Change, "stand", "20261111T100000@Europe/Warsaw");
    i.patch.title = Some("Tylko ten jeden".to_owned());
    let change = planned(&praca_entry(), &state, &i).unwrap().change;
    let text = text_of(&change.data);
    assert!(text.contains("RECURRENCE-ID;TZID=Europe/Warsaw:20261111T100000"));
    assert!(text.contains("SUMMARY:Zażółć gęślą jaźń\r\n"));
    // A lone exception (an invitation to one meeting) changed as it is.
    i = intent(IntentKind::Change, "zaproszenie", "20261110T100000");
    i.patch.title = Some("Jedno spotkanie — przeniesione".to_owned());
    i.patch.times.start = Some(EventMoment::Time(hm(15, 0)));
    let lone = planned(&praca_entry(), &praca(), &i).unwrap().change;
    let text = text_of(&lone.data);
    assert_eq!(text.matches("BEGIN:VEVENT").count(), 1);
    assert!(text.contains("SUMMARY:Jedno spotkanie — przeniesione"));
    assert!(text.contains("DTSTART;TZID=Europe/Warsaw:20261110T150000"));
}

#[test]
fn series_made_all_day() {
    // The stand-up's series all-day from now on: its left-out day and its exception become days.
    let mut i = intent(IntentKind::Change, "stand", "");
    i.patch.times.all_day = Some(true);
    let mut state = praca();
    let change = planned(&praca_entry(), &state, &i).unwrap().change;
    let text = text_of(&change.data);
    assert!(text.contains("DTSTART;VALUE=DATE:20261014"));
    assert!(text.contains("EXDATE;VALUE=DATE:20261028"));
    assert!(text.contains("RECURRENCE-ID;VALUE=DATE:20261021"));
    add_to_outbox(&mut state, change);
    assert_eq!(
        shown(&state, "stand", date(2026, 10, 14), date(2026, 11, 4)),
        vec![
            "2026-10-14 00:00 Zażółć gęślą jaźń",
            "2026-10-23 12:00 Zażółć (przeniesione)",
            "2026-11-04 00:00 Zażółć gęślą jaźń"
        ]
    );
    // And back at 08:15, a day later: they follow again, at the new time.
    i = intent(IntentKind::Change, "stand", "");
    i.patch.times.start = Some(EventMoment::Day(DateSpec::new(
        date(2026, 10, 15),
        Some(hm(8, 15)),
    )));
    let change = planned(&praca_entry(), &state, &i).unwrap().change;
    let text = text_of(&change.data);
    assert!(text.contains("EXDATE;TZID=Europe/Warsaw:20261029T081500"));
    assert!(text.contains("RECURRENCE-ID;TZID=Europe/Warsaw:20261022T081500"));
    add_to_outbox(&mut state, change);
    assert_eq!(
        shown(&state, "stand", date(2026, 10, 14), date(2026, 11, 5)),
        vec![
            "2026-10-15 08:15 Zażółć gęślą jaźń",
            "2026-10-23 12:00 Zażółć (przeniesione)",
            "2026-11-05 08:15 Zażółć gęślą jaźń"
        ]
    );
}

#[test]
fn paths() {
    let long = "a".repeat(200);
    let long_path = format!("/dav/praca/{}.ics", "a".repeat(120));
    let rows: Vec<(&str, &str, &str, &str)> = vec![
        (
            "as it is",
            "https://dav.example.pl/dav/praca/",
            "brulion-event-a1_b.2",
            "/dav/praca/brulion-event-a1_b.2.ics",
        ),
        (
            "no slash",
            "https://dav.example.pl/dav/praca",
            "x",
            "/dav/praca/x.ics",
        ),
        (
            "unsafe letters",
            "https://dav.example.pl/dav/praca/",
            "spotkanie@serwer.pl/1 ż",
            "/dav/praca/spotkanie-serwer.pl-1-ż.ics",
        ),
        (
            "encoded folder",
            "https://dav.example.pl/dav/m%C3%B3j/",
            "x",
            "/dav/mój/x.ics",
        ),
        (
            "no uid",
            "https://dav.example.pl/dav/praca/",
            "",
            "/dav/praca/event.ics",
        ),
        (
            "a long uid",
            "https://dav.example.pl/dav/praca/",
            &long,
            &long_path,
        ),
    ];
    for (name, url, uid, path) in rows {
        let c = CalendarEntry {
            url: url.to_owned(),
            ..praca_entry()
        };
        assert_eq!(new_event_path(&c, uid), path, "{name}");
    }
}

fn is_id(text: &str, prefix: &str, length: usize) -> bool {
    text.strip_prefix(prefix).is_some_and(|rest| {
        rest.len() == length
            && rest
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
    })
}

#[test]
fn uids() {
    let a = new_event_uid();
    let b = new_event_uid();
    assert!(is_id(&a, "brulion-event-", 16), "{a}");
    assert_ne!(a, b);
    // 10:01:02.003 in Warsaw is 09:01:02.003 UTC
    let at = date(2026, 11, 20)
        .at(10, 1, 2, 3_000_000)
        .to_zoned_datetime(warsaw())
        .unwrap()
        .timestamp();
    let i = new_intent_id(at);
    assert!(
        is_id(&i.replacen("20261120T090102003-", "", 1), "", 8)
            && i.starts_with("20261120T090102003-"),
        "{i}"
    );
    assert!(is_id(&CalendarStore::new_id('c'), "c-", 10));
}

#[test]
fn across_the_clock_change() {
    // A coffee on 21 October moved a week on, past the change to winter time: still 10:00.
    let mut i = intent(IntentKind::Change, "kawa", "");
    i.patch.times.start = Some(EventMoment::Day(DateSpec::day(date(2026, 10, 28))));
    let mut state = praca();
    let change = planned(&praca_entry(), &state, &i).unwrap().change;
    let text = text_of(&change.data);
    assert!(text.contains("DTSTART;TZID=Europe/Warsaw:20261028T100000"));
    assert!(text.contains("DTEND;TZID=Europe/Warsaw:20261028T103000"));
    add_to_outbox(&mut state, change);
    assert_eq!(
        shown(&state, "kawa", date(2026, 10, 1), date(2026, 10, 31)),
        vec!["2026-10-28 10:00 Kawa z Łucją"]
    );
}

#[test]
fn deleted() {
    let mut state = praca();
    // One occurrence left out: an EXDATE; leaving it out again changes nothing.
    let mut i = intent(IntentKind::Delete, "stand", "20261104T100000@Europe/Warsaw");
    let change = planned(&praca_entry(), &state, &i).unwrap().change;
    assert_eq!(change.kind, EventChangeKind::Update);
    assert!(text_of(&change.data).contains("EXDATE;TZID=Europe/Warsaw:20261104T100000"));
    let twice = exclude_occurrence(
        &change.data,
        "stand",
        i.instance.as_ref().unwrap(),
        &context(),
    );
    assert_eq!(text_of(&twice).matches("20261104T100000").count(), 1);
    add_to_outbox(&mut state, change);
    assert_eq!(
        shown(&state, "stand", date(2026, 11, 1), date(2026, 11, 11)),
        vec!["2026-11-11 10:00 Zażółć gęślą jaźń"]
    );
    assert_eq!(
        planned(&praca_entry(), &state, &i).map(|_| ()),
        Err(EventProblem::NoOccurrence)
    );
    // The moved occurrence left out: its override goes too.
    i = intent(IntentKind::Delete, "stand", "20261021T100000@Europe/Warsaw");
    let change = planned(&praca_entry(), &state, &i).unwrap().change;
    let text = text_of(&change.data);
    assert!(!text.contains("RECURRENCE-ID"));
    assert!(text.contains("EXDATE;TZID=Europe/Warsaw:20261021T100000"));
    // The whole event: its member deleted.
    i = intent(IntentKind::Delete, "urlop", "");
    let change = planned(&praca_entry(), &state, &i).unwrap().change;
    assert_eq!(change.kind, EventChangeKind::Delete);
    assert_eq!(change.path, format!("{HOME}urlop.ics"));
    assert_eq!(change.uid, "urlop");
    add_to_outbox(&mut state, change);
    assert!(shown(&state, "urlop", date(2026, 11, 1), date(2026, 11, 30)).is_empty());
    assert_eq!(
        planned(&praca_entry(), &state, &i).map(|_| ()),
        Err(EventProblem::NotFound)
    );
}

#[derive(Default)]
struct Refused {
    name: &'static str,
    kind: IntentKind,
    uid: &'static str,
    instance: &'static str,
    /// "", "read-only", "tasks", "hidden".
    calendar: &'static str,
    title: Option<&'static str>,
    start: &'static str,
    end: &'static str,
    rule: Option<&'static str>,
    problem: &'static str,
}

#[test]
fn refused() {
    let rows = [
        Refused {
            name: "read-only",
            kind: IntentKind::Create,
            uid: "x",
            calendar: "read-only",
            title: Some("Nowe"),
            start: "2026-12-01",
            problem: "read_only",
            ..Refused::default()
        },
        Refused {
            name: "tasks only",
            kind: IntentKind::Create,
            uid: "x",
            calendar: "tasks",
            title: Some("Nowe"),
            start: "2026-12-01",
            problem: "no_events",
            ..Refused::default()
        },
        Refused {
            name: "events hidden",
            kind: IntentKind::Change,
            uid: "stand",
            calendar: "hidden",
            title: Some("Inne"),
            problem: "events_hidden",
            ..Refused::default()
        },
        Refused {
            name: "no title",
            kind: IntentKind::Create,
            uid: "x",
            start: "2026-12-01",
            problem: "no_title",
            ..Refused::default()
        },
        Refused {
            name: "no day",
            kind: IntentKind::Create,
            uid: "x",
            title: Some("Nowe"),
            problem: "no_start",
            ..Refused::default()
        },
        Refused {
            name: "no such event",
            kind: IntentKind::Change,
            uid: "brak",
            title: Some("Inne"),
            problem: "not_found",
            ..Refused::default()
        },
        Refused {
            name: "no such event to delete",
            kind: IntentKind::Delete,
            uid: "brak",
            problem: "not_found",
            ..Refused::default()
        },
        Refused {
            name: "no such occurrence",
            kind: IntentKind::Change,
            uid: "stand",
            instance: "20261015T100000@Europe/Warsaw",
            title: Some("Inne"),
            problem: "no_occurrence",
            ..Refused::default()
        },
        Refused {
            name: "an occurrence's own rule",
            kind: IntentKind::Change,
            uid: "stand",
            instance: "20261104T100000@Europe/Warsaw",
            rule: Some("every day"),
            problem: "occurrence_rule",
            ..Refused::default()
        },
        Refused {
            name: "its end before its start",
            kind: IntentKind::Change,
            uid: "kawa",
            end: "2026-10-20 12:00",
            problem: "end_before_start",
            ..Refused::default()
        },
        Refused {
            name: "a rule nobody knows",
            kind: IntentKind::Create,
            uid: "x",
            title: Some("Nowe"),
            start: "2026-12-01",
            rule: Some("raz na ruski rok"),
            problem: "unknown_rule",
            ..Refused::default()
        },
    ];
    for r in rows {
        let mut entry = praca_entry();
        entry.read_only = r.calendar == "read-only";
        if r.calendar == "tasks" {
            entry.components = vec!["VTODO".to_owned()];
        }
        entry.show_events = r.calendar != "hidden";
        let mut i = intent(r.kind, r.uid, r.instance);
        i.patch.title = r.title.map(str::to_owned);
        i.patch.rule = r.rule.map(str::to_owned);
        i.patch.times.start = moment_of(r.start);
        i.patch.times.end = moment_of(r.end);
        let got = planned_change(&entry, &praca(), &i, &context()).expect_err(r.name);
        assert_eq!(problem_code(got), r.problem, "{}", r.name);
        assert!(!problem_text(got).is_empty(), "{}", r.name);
    }
}

#[test]
fn writable() {
    let ok = praca_entry();
    let ro = CalendarEntry {
        id: "c-2".to_owned(),
        read_only: true,
        ..praca_entry()
    };
    let tasks = CalendarEntry {
        id: "c-3".to_owned(),
        components: vec!["VTODO".to_owned()],
        ..praca_entry()
    };
    let hidden = CalendarEntry {
        id: "c-4".to_owned(),
        show_events: false,
        ..praca_entry()
    };
    let both = CalendarEntry {
        id: "c-5".to_owned(),
        components: vec!["VTODO".to_owned(), "VEVENT".to_owned()],
        ..praca_entry()
    };
    let s = CalendarSettings {
        calendars: vec![ok, ro, tasks, hidden, both],
        subscriptions: vec![Subscription {
            id: "s-1".to_owned(),
            name: "Święta".to_owned(),
            ..Subscription::default()
        }],
        ..CalendarSettings::default()
    };
    assert_eq!(writable_problem(&s, "c-1"), EventProblem::None);
    assert_eq!(writable_problem(&s, "c-2"), EventProblem::ReadOnly);
    assert_eq!(writable_problem(&s, "c-3"), EventProblem::NoEvents);
    assert_eq!(writable_problem(&s, "c-4"), EventProblem::EventsHidden);
    assert_eq!(writable_problem(&s, "c-5"), EventProblem::None);
    assert_eq!(writable_problem(&s, "s-1"), EventProblem::Subscription);
    assert_eq!(writable_problem(&s, "c-9"), EventProblem::NoCalendar);
    // One code and one text for every problem, in the enum's order.
    let problems = [
        (EventProblem::None, ""),
        (EventProblem::NoCalendar, "no_calendar"),
        (EventProblem::Subscription, "subscription"),
        (EventProblem::ReadOnly, "read_only"),
        (EventProblem::NoEvents, "no_events"),
        (EventProblem::EventsHidden, "events_hidden"),
        (EventProblem::NotFound, "not_found"),
        (EventProblem::NoOccurrence, "no_occurrence"),
        (EventProblem::NoTitle, "no_title"),
        (EventProblem::NoStart, "no_start"),
        (EventProblem::EndBeforeStart, "end_before_start"),
        (EventProblem::AllDayWithTime, "all_day_with_time"),
        (EventProblem::UnknownRule, "unknown_rule"),
        (EventProblem::OccurrenceRule, "occurrence_rule"),
        (EventProblem::NotInvited, "not_invited"),
        (EventProblem::NoAnswer, "no_answer"),
        (EventProblem::NotOrganizer, "not_organizer"),
        (EventProblem::NoAddress, "no_address"),
    ];
    for (p, (problem, code)) in problems.into_iter().enumerate() {
        assert_eq!(problem as usize, p);
        assert_eq!(problem_code(problem), code);
        assert_eq!(problem_text(problem).is_empty(), p == 0);
    }
}

#[test]
fn outbox() {
    let mut state = CalendarState::default();
    let create = EventChange {
        kind: EventChangeKind::Create,
        uid: "n".to_owned(),
        path: format!("{HOME}n.ics"),
        data: ics(&vevent(
            "n",
            "DTSTART:20261201T090000Z\r\nSUMMARY:Pierwsza\r\n",
        )),
        at: Some(utc(2026, 11, 20, 9, 0)),
        ..EventChange::default()
    };
    add_to_outbox(&mut state, create.clone());
    assert_eq!(state.outbox.len(), 1);
    assert_eq!(state.resources[&create.path].data, create.data);
    assert_eq!(state.resources[&create.path].kind, "VEVENT");
    // Changed before it was sent: still one creation, with the new text.
    let edit = EventChange {
        kind: EventChangeKind::Update,
        data: ics(&vevent(
            "n",
            "DTSTART:20261201T090000Z\r\nSUMMARY:Druga — źdźbło\r\n",
        )),
        ..create.clone()
    };
    add_to_outbox(&mut state, edit.clone());
    assert_eq!(state.outbox.len(), 1);
    assert_eq!(state.outbox[0].kind, EventChangeKind::Create);
    assert_eq!(state.outbox[0].data, edit.data);
    // Deleted before it was sent: nothing left to send or show.
    let del = EventChange {
        kind: EventChangeKind::Delete,
        data: Vec::new(),
        ..create.clone()
    };
    add_to_outbox(&mut state, del);
    assert!(state.outbox.is_empty());
    assert!(state.resources.is_empty());
    // A member the server has: changed twice, sent once with the server's ETag.
    state.resources.insert(
        format!("{HOME}s.ics"),
        Resource {
            etag: "\"7\"".to_owned(),
            uid: "s".to_owned(),
            kind: "VEVENT".to_owned(),
            data: create.data.clone(),
        },
    );
    let a = EventChange {
        kind: EventChangeKind::Update,
        uid: "s".to_owned(),
        path: format!("{HOME}s.ics"),
        data: edit.data.clone(),
        ..EventChange::default()
    };
    add_to_outbox(&mut state, a.clone());
    add_to_outbox(&mut state, a.clone());
    assert_eq!(state.outbox.len(), 1);
    assert_eq!(state.outbox[0].if_match, "\"7\"");
    assert_eq!(state.resources[&a.path].etag, "\"7\"");
    // An If-Match given is kept (the ETag the change was made from).
    let mut other = CalendarState::default();
    other.resources.insert(
        format!("{HOME}o.ics"),
        Resource {
            etag: "\"7\"".to_owned(),
            uid: "o".to_owned(),
            kind: "VEVENT".to_owned(),
            data: create.data.clone(),
        },
    );
    let preset = EventChange {
        path: format!("{HOME}o.ics"),
        if_match: "\"9\"".to_owned(),
        ..a.clone()
    };
    add_to_outbox(&mut other, preset);
    assert_eq!(other.outbox[0].if_match, "\"9\"");
    // Then deleted: the deletion waits, with that ETag.
    let gone = EventChange {
        kind: EventChangeKind::Delete,
        ..a.clone()
    };
    add_to_outbox(&mut state, gone);
    assert_eq!(state.outbox.len(), 1);
    assert_eq!(state.outbox[0].kind, EventChangeKind::Delete);
    assert_eq!(state.outbox[0].if_match, "\"7\"");
    assert!(!state.resources.contains_key(&a.path));
}

#[test]
fn pending_overlay() {
    // What brulion-cli left and the app has not taken yet, in its order: a new event then renamed,
    // one stand-up left out, a change of another calendar's event, one that cannot be made.
    let mut create = intent(IntentKind::Create, "brulion-event-nowe", "");
    create.patch.title = Some("Próba chóru".to_owned());
    create.patch.times.start = Some(EventMoment::Day(DateSpec::new(
        date(2026, 11, 26),
        Some(hm(18, 0)),
    )));
    let mut rename = intent(IntentKind::Change, "brulion-event-nowe", "");
    rename.patch.title = Some("Próba chóru — kolędy".to_owned());
    let skip = intent(IntentKind::Delete, "stand", "20261104T100000@Europe/Warsaw");
    let mut elsewhere = intent(IntentKind::Delete, "kawa", "");
    elsewhere.calendar_id = "c-2".to_owned();
    let mut broken = intent(IntentKind::Change, "brak", "");
    broken.patch.title = Some("Nic".to_owned());
    let after = with_intents(
        praca(),
        &praca_entry(),
        &[create, rename, skip, elsewhere, broken],
        &context(),
    );
    assert_eq!(
        shown(
            &after,
            "brulion-event-nowe",
            date(2026, 11, 1),
            date(2026, 11, 30)
        ),
        vec!["2026-11-26 18:00 Próba chóru — kolędy"]
    );
    assert_eq!(
        shown(&after, "stand", date(2026, 11, 1), date(2026, 11, 11)),
        vec!["2026-11-11 10:00 Zażółć gęślą jaźń"]
    );
    assert_eq!(
        shown(&after, "kawa", date(2026, 10, 1), date(2026, 10, 31)).len(),
        1
    );
    assert_eq!(after.outbox.len(), 2);
}

#[test]
fn instances() {
    let rows = [
        ("in a zone", "20261118T093000@Europe/Warsaw", true),
        ("UTC", "20261118T083000Z", true),
        ("floating", "20261118T093000", true),
        ("a day", "20261118", true),
        ("empty", "", false),
        ("words", "jutro", false),
        ("no month 13", "20261318", false),
        ("no hour 25", "20261118T253000", false),
    ];
    for (name, text, valid) in rows {
        let v = instance_from_text(text);
        assert_eq!(v.is_some(), valid, "{name}");
        if let Some(v) = v {
            assert_eq!(instance_text(&v), text, "{name}");
        }
    }
}

fn round_trip(json: &Object) -> Option<EventIntent> {
    let text = to_json(&Value::Object(json.clone()), JsonFormat::Indented);
    EventIntent::from_json(&parse(text.as_bytes()).unwrap().to_object())
}

#[test]
fn intent_json() {
    // Every field, Polish text, an occurrence in a zone, times as the wall clock.
    let mut i = intent(IntentKind::Change, "stand", "20261104T100000@Europe/Warsaw");
    i.patch.title = Some("Zażółć gęślą jaźń".to_owned());
    i.patch.location = Some(String::new());
    i.patch.description = Some("Dwie\nlinie".to_owned());
    i.patch.times.start = Some(EventMoment::Day(DateSpec::new(
        date(2026, 11, 4),
        Some(hm(11, 0)),
    )));
    i.patch.times.end = Some(EventMoment::Time(hm(12, 15)));
    i.patch.times.all_day = Some(false);
    i.patch.reminder_minutes = Some(-1);
    let json = i.to_json();
    assert_eq!(json.value("kind").to_qstring(), "change");
    assert_eq!(json.value("start").to_qstring(), "2026-11-04T11:00");
    assert_eq!(json.value("end").to_qstring(), "12:15");
    assert_eq!(
        json.value("instance").to_qstring(),
        "20261104T100000@Europe/Warsaw"
    );
    assert!(json.contains_key("location"));
    // not given: kept
    assert!(!json.contains_key("rule"));
    let back = round_trip(&json).unwrap();
    assert_eq!(back.to_json(), json);
    assert_eq!(back.patch, i.patch);
    assert_eq!(back.at, i.at);
    assert_eq!(
        instance_text(back.instance.as_ref().unwrap()),
        "20261104T100000@Europe/Warsaw"
    );
    // A new all-day event and a deletion.
    let mut c = intent(IntentKind::Create, "brulion-event-x", "");
    c.patch.title = Some("Wigilia".to_owned());
    c.patch.times.start = Some(EventMoment::Day(DateSpec::day(date(2026, 12, 24))));
    c.patch.rule = Some("every year".to_owned());
    assert_eq!(EventIntent::from_json(&c.to_json()).unwrap().patch, c.patch);
    assert_eq!(c.to_json().value("start").to_qstring(), "2026-12-24");
    // At the limits: still an intent.
    let mut longest = intent(IntentKind::Change, &"u".repeat(1000), "");
    longest.patch.title = Some("ż".repeat(2000));
    longest.patch.reminder_minutes = Some(366 * 1440);
    assert!(EventIntent::from_json(&longest.to_json()).is_some());
    let d = intent(IntentKind::Delete, "urlop", "");
    let d_back = EventIntent::from_json(&d.to_json()).unwrap();
    assert_eq!(d_back.kind, IntentKind::Delete);
    assert!(d_back.instance.is_none());
}

#[test]
fn malformed_intents() {
    // (name, key, value; None: the key removed)
    let rows: Vec<(&str, &str, Option<Value>)> = vec![
        ("an unknown kind", "kind", Some(Value::from("move"))),
        ("a later version", "version", Some(Value::from(2))),
        ("no calendar", "calendar", None),
        ("no UID", "uid", Some(Value::from(""))),
        (
            "a day that is none",
            "start",
            Some(Value::from("2026-13-45")),
        ),
        ("an hour that is none", "end", Some(Value::from("25:00"))),
        ("a time in words", "start", Some(Value::from("jutro o 10"))),
        (
            "a day at an hour that is none",
            "start",
            Some(Value::from("2026-11-04T25:61")),
        ),
        (
            "an occurrence that is none",
            "instance",
            Some(Value::from("wczoraj")),
        ),
        (
            "a title too long",
            "title",
            Some(Value::from("ż".repeat(2001))),
        ),
        ("a UID too long", "uid", Some(Value::from("u".repeat(1001)))),
        (
            "a description too long",
            "description",
            Some(Value::from("a".repeat(20_001))),
        ),
        ("a number for a title", "title", Some(Value::from(7))),
        (
            "a reminder of years",
            "reminderMinutes",
            Some(Value::from(10_000_000)),
        ),
        (
            "a reminder in words",
            "reminderMinutes",
            Some(Value::from("kwadrans")),
        ),
        ("no time it was asked", "at", Some(Value::from("kiedyś"))),
    ];
    for (name, key, value) in rows {
        let mut i = intent(IntentKind::Change, "stand", "20261104T100000@Europe/Warsaw");
        i.patch.title = Some("Zażółć".to_owned());
        i.patch.times.start = Some(EventMoment::Day(DateSpec::new(
            date(2026, 11, 4),
            Some(hm(11, 0)),
        )));
        i.patch.times.end = Some(EventMoment::Time(hm(12, 0)));
        let mut json = i.to_json();
        assert!(EventIntent::from_json(&json).is_some(), "{name}");
        match value {
            None => {
                json.remove(key);
            }
            Some(v) => json.insert(key, v),
        }
        assert!(EventIntent::from_json(&json).is_none(), "{name}");
    }
}

#[test]
fn inbox() {
    let files = MemFiles::new();
    let folder = "/tmp/dir/calendars";
    // no folder yet: nothing waits
    assert!(pending_intents(&files, folder, 1000).is_empty());
    let mut later = intent(IntentKind::Delete, "urlop", "");
    later.id = new_intent_id(utc(2026, 11, 20, 9, 5));
    let mut first = intent(IntentKind::Create, "brulion-event-ą", "");
    first.id = new_intent_id(utc(2026, 11, 20, 9, 1));
    first.patch.title = Some("Łąka".to_owned());
    first.patch.times.start = Some(EventMoment::Day(DateSpec::day(date(2026, 12, 1))));
    assert!(first.id.starts_with("20261120T090100000-"));
    assert_ne!(first.id, new_intent_id(utc(2026, 11, 20, 9, 1)));
    assert!(post_intent(&files, folder, &later));
    assert!(post_intent(&files, folder, &first));
    let file = format!("{}/{}.json", inbox_folder(folder), first.id);
    assert!(files.paths().contains(&file));
    // made private: the folders of the inbox
    assert!(files.has_folder(&inbox_folder(folder)));
    assert!(files.has_folder(folder));
    // A broken file and an unfinished one (no .json yet) beside them.
    files.put(
        &format!("{}/20261120T090300000-zepsuty.json", inbox_folder(folder)),
        b"{\"kind\": \"create\", \"calend",
    );
    files.put(
        &format!("{}/20261120T090400000-x.json.Ab12Cd", inbox_folder(folder)),
        b"",
    );
    let pending = pending_intents(&files, folder, 1000);
    assert_eq!(pending.len(), 3);
    assert_eq!(pending[0].file, format!("{}.json", first.id));
    assert_eq!(
        pending[0].intent.as_ref().unwrap().to_json(),
        first.to_json()
    );
    assert!(pending[1].intent.is_none());
    assert_eq!(pending[2].intent.as_ref().unwrap().uid, "urlop");
    assert_eq!(pending_intents(&files, folder, 1).len(), 1);
    // Reading takes nothing away; none asked: none (a negative number is no `usize`).
    assert_eq!(pending_intents(&files, folder, 1000).len(), 3);
    assert!(pending_intents(&files, folder, 0).is_empty());
    assert!(pending_intents(&files, "", 1000).is_empty());
    // Written once: the same id again, no folder, an id that is no file name, a folder that is a
    // file — refused.
    assert!(!post_intent(&files, folder, &first));
    assert!(!post_intent(&files, "", &later));
    let mut odd = later.clone();
    odd.id = "../poza".to_owned();
    assert!(!post_intent(&files, folder, &odd));
    files.put("/tmp/dir/plik", b"");
    odd.id = new_intent_id(utc(2026, 11, 20, 9, 6));
    assert!(!post_intent(&files, "/tmp/dir/plik", &odd));
    assert!(post_intent(&files, folder, &odd));
    // A full disk: refused.
    files.set_fail_writes(true);
    let mut full = later.clone();
    full.id = new_intent_id(utc(2026, 11, 20, 9, 7));
    assert!(!post_intent(&files, folder, &full));
}

const PARTSTATS: [(Participation, &str); 3] = [
    (Participation::Accepted, "ACCEPTED"),
    (Participation::Declined, "DECLINED"),
    (Participation::Tentative, "TENTATIVE"),
];

#[test]
fn invitation_answered() {
    // The invited person's answer in their copy (RFC 6638: the server sends the organizer the
    // reply): their PARTSTAT in the series and in its overrides that name them, RSVP dropped,
    // DTSTAMP now, SEQUENCE kept (only the organizer's changes count); the others' as they were.
    let ics = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:zaproszenie\r\n\
DTSTAMP:20261101T080000Z\r\nSEQUENCE:2\r\n\
DTSTART;TZID=Europe/Warsaw:20261123T100000\r\nRRULE:FREQ=WEEKLY;COUNT=3\r\nSUMMARY:Planowanie\r\n\
ORGANIZER;CN=Łucja Żółć:mailto:lucja@example.pl\r\n\
ATTENDEE;CN=Łucja Żółć;PARTSTAT=ACCEPTED:mailto:lucja@example.pl\r\n\
ATTENDEE;CN=Jan;PARTSTAT=NEEDS-ACTION;RSVP=TRUE:MAILTO:Jan@Example.PL\r\n\
ATTENDEE;PARTSTAT=TENTATIVE:mailto:ola@example.pl\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:zaproszenie\r\nRECURRENCE-ID;TZID=Europe/Warsaw:20261130T100000\r\n\
DTSTART;TZID=Europe/Warsaw:20261130T120000\r\nSUMMARY:Planowanie (później)\r\n\
ATTENDEE;PARTSTAT=NEEDS-ACTION;RSVP=TRUE:mailto:jan@example.pl\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:inne\r\nDTSTART:20261123T100000Z\r\n\
ATTENDEE;PARTSTAT=NEEDS-ACTION:mailto:jan@example.pl\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"
        .as_bytes();
    let me = [
        "jan@example.pl".to_owned(),
        "jan.kowalski@example.pl".to_owned(),
    ];
    for (answer, partstat) in PARTSTATS {
        let answered = answer_invitation(ics, "zaproszenie", &me, answer, &context());
        assert!(!answered.is_empty());
        let data = parse_calendar_data(&answered, &Default::default());
        assert_eq!(data.events.len(), 3);
        for e in &data.events {
            for a in &e.attendees {
                if e.uid == "inne" {
                    // another event: not answered
                    assert_eq!(a.status, Participation::NeedsAction);
                } else if a.address == "jan@example.pl" {
                    assert_eq!(a.status, answer);
                } else if a.address == "lucja@example.pl" {
                    assert_eq!(a.status, Participation::Accepted);
                } else {
                    assert_eq!(a.status, Participation::Tentative);
                }
            }
        }
        let text = text_of(&answered);
        assert!(text.contains(&format!("PARTSTAT={partstat}")));
        assert_eq!(text.matches("RSVP=TRUE").count(), 0);
        assert!(text.contains("SEQUENCE:2"));
        assert!(text.contains("DTSTAMP:20261120T090000Z"));
        assert!(text.contains("CN=Jan"));
        assert_eq!(data.events[0].organizer.name, "Łucja Żółć");
    }
    // Not invited, another UID, or nothing to answer with: nothing.
    let ctx = context();
    assert!(
        answer_invitation(
            ics,
            "zaproszenie",
            &["ktos@example.pl".to_owned()],
            Participation::Accepted,
            &ctx
        )
        .is_empty()
    );
    assert!(answer_invitation(ics, "nie-ma", &me, Participation::Accepted, &ctx).is_empty());
    assert!(answer_invitation(ics, "zaproszenie", &[], Participation::Accepted, &ctx).is_empty());
    assert!(
        answer_invitation(ics, "zaproszenie", &me, Participation::NeedsAction, &ctx).is_empty()
    );
}

fn instance_in_warsaw(d: Date, h: i8, m: i8) -> DateTimeValue {
    DateTimeValue {
        date: d,
        time: Some(hm(h, m)),
        utc: false,
        tzid: "Europe/Warsaw".to_owned(),
    }
}

#[test]
fn occurrence_answered() {
    // One occurrence of a series answered (RFC 5546: the attendee's reply with its RECURRENCE-ID):
    // an override of that occurrence made from the series, the account's PARTSTAT set there only;
    // an override already there answered in place; the series as it was.
    let ics = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:seria\r\n\
DTSTAMP:20261101T080000Z\r\nDTSTART;TZID=Europe/Warsaw:20261123T100000\r\n\
RRULE:FREQ=WEEKLY;COUNT=3\r\nRDATE;TZID=Europe/Warsaw:20261231T100000\r\n\
EXDATE;TZID=Europe/Warsaw:20261214T100000\r\nSUMMARY:Planowanie\r\n\
ORGANIZER:mailto:lucja@example.pl\r\n\
ATTENDEE;PARTSTAT=NEEDS-ACTION;RSVP=TRUE:mailto:jan@example.pl\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:inna\r\nRECURRENCE-ID;TZID=Europe/Warsaw:20261130T100000\r\n\
DTSTART;TZID=Europe/Warsaw:20261130T100000\r\nSUMMARY:Inna\r\n\
ATTENDEE;PARTSTAT=NEEDS-ACTION:mailto:jan@example.pl\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:seria\r\nRECURRENCE-ID;TZID=Europe/Warsaw:20261207T100000\r\n\
DTSTART;TZID=Europe/Warsaw:20261207T120000\r\nSUMMARY:Planowanie (później)\r\n\
ATTENDEE;PARTSTAT=NEEDS-ACTION:mailto:jan@example.pl\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"
        .as_bytes();
    let me = ["jan@example.pl".to_owned()];
    let ctx = context();
    let second = instance_in_warsaw(date(2026, 11, 30), 10, 0);
    let answered = answer_occurrence(ics, "seria", &second, &me, Participation::Declined, &ctx);
    assert!(!answered.is_empty());
    let text = text_of(&answered);
    assert!(
        text.contains("RECURRENCE-ID;TZID=Europe/Warsaw:20261130T100000"),
        "{text}"
    );
    assert_eq!(text.matches("PARTSTAT=DECLINED").count(), 1);
    // The override has no recurrence of its own and no RSVP left; stamped, its SEQUENCE as it was
    // (an attendee's answer is no change of the event: RFC 5546 §2.1.4).
    assert_eq!(text.matches("RRULE:").count(), 1);
    assert_eq!(text.matches("RDATE").count(), 1);
    assert_eq!(text.matches("EXDATE").count(), 1);
    assert_eq!(text.matches("RSVP=TRUE").count(), 1);
    assert_eq!(text.matches("LAST-MODIFIED:").count(), 1);
    assert!(!text.contains("SEQUENCE"));
    let data = parse_calendar_data(&answered, &Default::default());
    assert_eq!(data.events.len(), 4);
    for e in &data.events {
        let that_one = e.uid == "seria"
            && e.recurrence_id
                .as_ref()
                .is_some_and(|r| r.date == date(2026, 11, 30));
        assert_eq!(
            e.attendees[0].status,
            if that_one {
                Participation::Declined
            } else {
                Participation::NeedsAction
            }
        );
    }
    // An override already there: answered in place, no other added.
    let third = instance_in_warsaw(date(2026, 12, 7), 10, 0);
    let in_place = answer_occurrence(ics, "seria", &third, &me, Participation::Accepted, &ctx);
    assert_eq!(
        parse_calendar_data(&in_place, &Default::default())
            .events
            .len(),
        3
    );
    assert!(text_of(&in_place).contains("Planowanie (później)"));
    assert_eq!(text_of(&in_place).matches("PARTSTAT=ACCEPTED").count(), 1);
    // An event that is no series: answered itself (no override of an occurrence it has not).
    let single = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:raz\r\n\
DTSTART;TZID=Europe/Warsaw:20261130T100000\r\nSUMMARY:Raz\r\n\
ATTENDEE;PARTSTAT=NEEDS-ACTION:mailto:jan@example.pl\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"
        .as_bytes();
    let once = text_of(&answer_occurrence(
        single,
        "raz",
        &second,
        &me,
        Participation::Tentative,
        &ctx,
    ));
    assert!(once.contains("PARTSTAT=TENTATIVE"));
    assert!(!once.contains("RECURRENCE-ID"));
    // Not invited, no such event, no answer: nothing.
    assert!(
        answer_occurrence(
            ics,
            "seria",
            &second,
            &["ktos@example.pl".to_owned()],
            Participation::Accepted,
            &ctx
        )
        .is_empty()
    );
    assert!(
        answer_occurrence(ics, "nie-ma", &second, &me, Participation::Accepted, &ctx).is_empty()
    );
    assert!(
        answer_occurrence(ics, "seria", &second, &me, Participation::NeedsAction, &ctx).is_empty()
    );
}

// People invited from Brulion (RFC 5545 ORGANIZER / ATTENDEE; the server's scheduling sends them
// the invitation): a new event gets the account as its organizer and the invitees asked for an
// answer; a change keeps the answers of those still invited, drops the others, adds the new ones;
// the last one removed takes the organizer with it. Untouched when the dialog did not change them.
#[test]
fn invitees_written() {
    let mut edit = EventEdit::new("Przegląd", date(2026, 11, 30));
    edit.start_time = Some(hm(10, 0));
    edit.end_date = Some(edit.start_date);
    edit.end_time = Some(hm(11, 0));
    edit.organizer = "jan@example.pl".to_owned();
    edit.invitees = vec![
        "Ala@Example.pl".to_owned(),
        "mailto:ola@example.pl".to_owned(),
        "ala@example.pl".to_owned(),
        "jan@example.pl".to_owned(),
        " ".to_owned(),
    ];
    edit.invitees_changed = true;
    let ctx = context();
    let created = new_event("przeglad", &edit, &ctx);
    let mut data = parse_calendar_data(&created, &Default::default());
    assert_eq!(data.events.len(), 1);
    assert_eq!(data.events[0].organizer.address, "jan@example.pl");
    // (each once; the organizer is not invited)
    assert_eq!(data.events[0].attendees.len(), 2);
    assert_eq!(data.events[0].attendees[0].address, "ala@example.pl");
    assert_eq!(
        data.events[0].attendees[1].status,
        Participation::NeedsAction
    );
    assert!(text_of(&created).contains("ATTENDEE;"));
    assert!(text_of(&created).contains("RSVP=TRUE"));
    // Ala has accepted; Ola is no longer invited, Ewa is.
    let answered = answer_invitation(
        &created,
        "przeglad",
        &["ala@example.pl".to_owned()],
        Participation::Accepted,
        &ctx,
    );
    assert!(!answered.is_empty());
    edit.invitees = vec!["ala@example.pl".to_owned(), "ewa@example.pl".to_owned()];
    data = parse_calendar_data(
        &patch_event(&answered, "przeglad", &edit, &ctx),
        &Default::default(),
    );
    assert_eq!(data.events[0].attendees.len(), 2);
    assert_eq!(data.events[0].attendees[0].address, "ala@example.pl");
    assert_eq!(data.events[0].attendees[0].status, Participation::Accepted);
    assert_eq!(data.events[0].attendees[1].address, "ewa@example.pl");
    // Nobody: no invitation left.
    edit.invitees = Vec::new();
    let alone = text_of(&patch_event(&answered, "przeglad", &edit, &ctx));
    assert!(!alone.contains("ATTENDEE") && !alone.contains("ORGANIZER"));
    // Not changed by the dialog: as the server has them.
    edit.invitees_changed = false;
    assert_eq!(
        parse_calendar_data(
            &patch_event(&answered, "przeglad", &edit, &ctx),
            &Default::default()
        )
        .events[0]
            .attendees
            .len(),
        2
    );
    // No organizer address (the account names none): nobody can be invited.
    edit.invitees_changed = true;
    edit.organizer.clear();
    edit.invitees = vec!["ala@example.pl".to_owned()];
    assert!(!text_of(&new_event("x", &edit, &ctx)).contains("ATTENDEE"));
}

// Invitations as intents (the dialog's and brulion-cli's --invite): kept as JSON with the
// account's addresses (its first one the organizer); a new event invites; an event someone else
// organizes cannot be given invitees; an account naming no address invites nobody. The fields of
// an event name whom it invites.
#[test]
fn invite_intent() {
    let mut state = praca();
    let mut create = intent(IntentKind::Create, "przeglad", "");
    create.patch.title = Some("Przegląd".to_owned());
    create.patch.times.start = Some(EventMoment::Day(DateSpec::new(
        date(2026, 11, 30),
        Some(hm(10, 0)),
    )));
    create.patch.invitees = Some(vec![
        "ala@example.pl".to_owned(),
        "ola@example.pl".to_owned(),
    ]);
    create.addresses = vec![
        "jan@example.pl".to_owned(),
        "jan.kowalski@example.pl".to_owned(),
    ];
    let json = create.to_json();
    assert_eq!(json.value("invitees").to_array().len(), 2);
    let back = round_trip(&json).unwrap();
    assert_eq!(back.patch, create.patch);
    assert_eq!(back.addresses, create.addresses);
    let p =
        planned(&praca_entry(), &state, &create).unwrap_or_else(|e| panic!("{}", problem_code(e)));
    let text = text_of(&p.change.data);
    assert!(text.contains("ORGANIZER:mailto:jan@example.pl"));
    assert_eq!(text.matches("ATTENDEE").count(), 2);
    assert_eq!(
        p.result.as_ref().unwrap().invitees,
        vec!["ala@example.pl", "ola@example.pl"]
    );
    add_to_outbox(&mut state, p.change);
    // Its fields name them; changed again, one stays.
    let fields = event_fields(&events_of(&state), "przeglad", None, &warsaw()).unwrap();
    assert_eq!(
        fields.edit.invitees,
        vec!["ala@example.pl", "ola@example.pl"]
    );
    assert_eq!(fields.edit.organizer, "jan@example.pl");
    assert!(!fields.edit.invitees_changed);
    let mut fewer = intent(IntentKind::Change, "przeglad", "");
    fewer.patch.invitees = Some(vec!["ola@example.pl".to_owned()]);
    fewer.addresses = create.addresses.clone();
    let change =
        planned(&praca_entry(), &state, &fewer).unwrap_or_else(|e| panic!("{}", problem_code(e)));
    assert_eq!(text_of(&change.change.data).matches("ATTENDEE").count(), 1);
    // Someone else's invitation: its invitees are the organizer's to change.
    state.resources.insert(
        format!("{HOME}cudze.ics"),
        resource(
            "\"3\"",
            "cudze",
            &vevent(
                "cudze",
                "DTSTART;TZID=Europe/Warsaw:20261125T100000\r\nSUMMARY:Cudze\r\n\
                 ORGANIZER:mailto:lucja@example.pl\r\n\
                 ATTENDEE;PARTSTAT=ACCEPTED:mailto:jan@example.pl\r\n",
            ),
        ),
    );
    let mut theirs = intent(IntentKind::Change, "cudze", "");
    theirs.patch.invitees = Some(vec!["ala@example.pl".to_owned()]);
    theirs.addresses = create.addresses.clone();
    let problem = planned(&praca_entry(), &state, &theirs)
        .map(|_| ())
        .unwrap_err();
    assert_eq!(problem, EventProblem::NotOrganizer);
    assert_eq!(problem_code(problem), "not_organizer");
    // Its title still can be changed (only the invitees are refused).
    theirs.patch.invitees = None;
    theirs.patch.title = Some("Cudze (moje notatki)".to_owned());
    assert!(planned(&praca_entry(), &state, &theirs).is_ok());
    // No address of the account: nobody can be invited.
    let mut nameless = create.clone();
    nameless.uid = "bez-adresu".to_owned();
    nameless.addresses.clear();
    assert_eq!(
        planned(&praca_entry(), &state, &nameless).map(|_| ()),
        Err(EventProblem::NoAddress)
    );
    // Malformed: invitees no list, too many, one too long.
    let mut bad = json.clone();
    bad.insert("invitees", "ala@example.pl");
    assert!(EventIntent::from_json(&bad).is_none());
    let many: Vec<Value> = (0..=MAX_ATTENDEES)
        .map(|i| Value::from(format!("o{i}@example.pl")))
        .collect();
    bad.insert("invitees", Value::Array(many));
    assert!(EventIntent::from_json(&bad).is_none());
    bad.insert(
        "invitees",
        Value::Array(vec![Value::from("a".repeat(MAX_ADDRESS_LENGTH + 1))]),
    );
    assert!(EventIntent::from_json(&bad).is_none());
}

#[test]
fn answer_intent() {
    // An answer to an invitation as an intent (the app's dialog, brulion-cli): the event changed
    // with the account's attendee answering, shown at once; refused when the account is not
    // invited or no answer is given. Kept as JSON with its answer and the account's addresses.
    let mut state = praca();
    state.resources.insert(
        format!("{HOME}zaproszenie.ics"),
        resource(
            "\"7\"",
            "zaproszenie",
            &vevent(
                "zaproszenie",
                "DTSTART;TZID=Europe/Warsaw:20261124T100000\r\nSUMMARY:Planowanie\r\n\
                 ORGANIZER;CN=Łucja:mailto:lucja@example.pl\r\n\
                 ATTENDEE;PARTSTAT=NEEDS-ACTION;RSVP=TRUE:mailto:jan@example.pl\r\n",
            ),
        ),
    );
    let mut i = intent(IntentKind::Answer, "zaproszenie", "");
    i.answer = Some(Participation::Declined);
    i.addresses = vec!["jan@example.pl".to_owned()];
    let change = planned(&praca_entry(), &state, &i)
        .unwrap_or_else(|e| panic!("{}", problem_code(e)))
        .change;
    assert_eq!(change.kind, EventChangeKind::Update);
    assert_eq!(change.path, format!("{HOME}zaproszenie.ics"));
    add_to_outbox(&mut state, change);
    assert_eq!(state.outbox.last().unwrap().if_match, "\"7\"");
    let shown_data = events_of(&state);
    let e = shown_data
        .events
        .iter()
        .find(|e| e.uid == "zaproszenie")
        .unwrap();
    assert_eq!(e.attendees[0].status, Participation::Declined);
    // Not invited; no answer; an event that is none.
    i.addresses = vec!["ktos@example.pl".to_owned()];
    let problem = planned(&praca_entry(), &state, &i).map(|_| ()).unwrap_err();
    assert_eq!(problem, EventProblem::NotInvited);
    assert_eq!(problem_code(problem), "not_invited");
    i.addresses = vec!["jan@example.pl".to_owned()];
    i.answer = None;
    assert_eq!(
        planned(&praca_entry(), &state, &i).map(|_| ()),
        Err(EventProblem::NoAnswer)
    );
    i.answer = Some(Participation::Accepted);
    i.uid = "nie-ma".to_owned();
    assert_eq!(
        planned(&praca_entry(), &state, &i).map(|_| ()),
        Err(EventProblem::NotFound)
    );
    // One occurrence of a series answered: its override, the series not.
    state.resources.insert(
        format!("{HOME}seria.ics"),
        resource(
            "\"8\"",
            "seria",
            &vevent(
                "seria",
                "DTSTART;TZID=Europe/Warsaw:20261123T100000\r\nRRULE:FREQ=WEEKLY;COUNT=3\r\n\
                 SUMMARY:Seria\r\nORGANIZER:mailto:lucja@example.pl\r\n\
                 ATTENDEE;PARTSTAT=NEEDS-ACTION;RSVP=TRUE:mailto:jan@example.pl\r\n",
            ),
        ),
    );
    let mut one = intent(IntentKind::Answer, "seria", "");
    one.answer = Some(Participation::Declined);
    one.addresses = vec!["jan@example.pl".to_owned()];
    one.instance = Some(instance_in_warsaw(date(2026, 11, 30), 10, 0));
    let occurrence =
        planned(&praca_entry(), &state, &one).unwrap_or_else(|e| panic!("{}", problem_code(e)));
    let written = text_of(&occurrence.change.data);
    assert!(
        written.contains("RECURRENCE-ID;TZID=Europe/Warsaw:20261130T100000"),
        "{written}"
    );
    assert_eq!(written.matches("PARTSTAT=DECLINED").count(), 1);
    assert_eq!(written.matches("PARTSTAT=NEEDS-ACTION").count(), 1);
    // JSON both ways; a broken answer is no intent.
    i.uid = "zaproszenie".to_owned();
    i.answer = Some(Participation::Tentative);
    let json = i.to_json();
    assert_eq!(json.value("kind").to_qstring(), "answer");
    assert_eq!(json.value("answer").to_qstring(), "tentative");
    let back = EventIntent::from_json(&json).unwrap();
    assert_eq!(back.kind, IntentKind::Answer);
    assert_eq!(back.answer, Some(Participation::Tentative));
    assert_eq!(back.addresses, i.addresses);
    for bad in [
        Value::from("maybe"),
        Value::from("needs-action"),
        Value::from(3),
    ] {
        let mut broken = json.clone();
        broken.insert("answer", bad);
        assert!(EventIntent::from_json(&broken).is_none());
    }
    let mut without_answer = json.clone();
    without_answer.remove("answer");
    assert!(EventIntent::from_json(&without_answer).is_none());
    let mut many_addresses = json.clone();
    let mut list: Vec<Value> = (0..MAX_ANSWER_ADDRESSES)
        .map(|n| Value::from(format!("a{n}@example.pl")))
        .collect();
    many_addresses.insert("addresses", Value::Array(list.clone()));
    // (at the limit)
    assert_eq!(
        EventIntent::from_json(&many_addresses)
            .unwrap()
            .addresses
            .len(),
        MAX_ANSWER_ADDRESSES
    );
    list.push(Value::from("jeszcze@example.pl"));
    many_addresses.insert("addresses", Value::Array(list));
    assert!(EventIntent::from_json(&many_addresses).is_none());
    for bad in [
        Value::from(7),
        Value::from("ż".repeat(MAX_ADDRESS_LENGTH + 1)),
    ] {
        let mut broken = json.clone();
        broken.insert(
            "addresses",
            Value::Array(vec![Value::from("jan@example.pl"), bad]),
        );
        assert!(EventIntent::from_json(&broken).is_none());
    }
}

proptest! {
    /// An edit of any times either gives an event that ends no earlier than it starts, or a problem.
    #[test]
    fn edited_times_are_consistent(
        start in prop::sample::select(vec!["", "2026-12-01", "2026-12-01 10:00", "08:00", "23:50"]),
        end in prop::sample::select(vec!["", "2026-12-03", "2026-11-30 12:00", "09:00", "01:00"]),
        all_day in prop::sample::select(vec![None, Some(false), Some(true)]),
        current in prop::sample::select(vec!["", "2026-11-20 09:30/2026-11-20 10:15", "2026-11-20/2026-11-22"]),
    ) {
        let mut patch = EventPatch { title: Some("T".to_owned()), ..EventPatch::default() };
        patch.times.start = moment_of(start);
        patch.times.end = moment_of(end);
        patch.times.all_day = all_day;
        if let Ok(edit) = edited_fields(fields_of(current).as_ref(), &patch) {
            let end_date = edit.end_date.unwrap();
            prop_assert!(end_date >= edit.start_date);
            if let (Some(s), Some(e)) = (edit.start_time, edit.end_time) {
                prop_assert!((end_date, e) >= (edit.start_date, s));
            }
        }
    }

    /// Whatever JSON an intent file holds, reading it never panics.
    #[test]
    fn intent_files_of_any_text_are_survived(text in "\\PC{0,200}") {
        let files = MemFiles::new();
        files.put("/c/inbox/x.json", text.as_bytes());
        let _ = pending_intents(&files, "/c", 10);
    }
}
