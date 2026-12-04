//! Ported from tests/core/schedule/tst_schedule.cpp (every row): Polish, English and German
//! phrases, what is refused, the rules in words, next runs, the catch-up of missed runs,
//! daylight-saving edges in Central European time and the JSON kept on the device.

use brulion_dates::{Date, DateSpec, Now, TimeZone, UiLocale, parse_date_spec, ui_locale_or};
use brulion_schedule::*;
use serde_json::{Value, json};

fn warsaw() -> TimeZone {
    TimeZone::get("Europe/Warsaw").unwrap()
}

fn local(y: i16, m: i8, d: i8, h: i8, mi: i8) -> Now {
    Now::new(Date::new(y, m, d).unwrap().at(h, mi, 0, 0), warsaw())
}

/// Sunday 2026-11-22, 10:00 local.
fn now() -> Now {
    local(2026, 11, 22, 10, 0)
}

fn at(text: &str) -> DateSpec {
    parse_date_spec(text).unwrap()
}

fn next(when: &When, after: &str) -> String {
    next_run(when, &at(after), &warsaw()).map_or("none".to_string(), |n| n.to_string())
}

fn parse(text: &str) -> When {
    parse_when(text, &now(), UiLocale::Polish).unwrap_or_else(|e| panic!("{text}: {e:?}"))
}

#[test]
fn parses_rules() {
    let rows: &[(&str, &str, &str, &str, &str)] = &[
        (
            "codziennie o 7:30",
            "codziennie o 7:30",
            "pl",
            "codziennie o 7:30",
            "2026-11-23 07:30",
        ),
        (
            "codziennie o 18 (today)",
            "Codziennie o 18:00",
            "pl",
            "codziennie o 18:00",
            "2026-11-22 18:00",
        ),
        (
            "w poniedziałki",
            "w poniedziałki o 9:00",
            "pl",
            "co tydzień w poniedziałek o 9:00",
            "2026-11-23 09:00",
        ),
        (
            "without diacritics",
            "w poniedzialki i czwartki o 9",
            "pl",
            "co tydzień w poniedziałek, czwartek o 9:00",
            "2026-11-23 09:00",
        ),
        (
            "time first",
            "o 6:45 w dni robocze",
            "pl",
            "w dni robocze o 6:45",
            "2026-11-23 06:45",
        ),
        (
            "w każdy piątek wieczorem",
            "w każdy piątek o 20",
            "pl",
            "co tydzień w piątek o 20:00",
            "2026-11-27 20:00",
        ),
        (
            "co miesiąc 15.",
            "co miesiąc 15. o 8:00",
            "pl",
            "co miesiąc 15. o 8:00",
            "2026-12-15 08:00",
        ),
        (
            "a rule alone: at nine",
            "codziennie",
            "pl",
            "codziennie o 9:00",
            "2026-11-23 09:00",
        ),
        (
            "every day at",
            "every day at 7:30",
            "en",
            "every day at 7:30",
            "2026-11-23 07:30",
        ),
        (
            "daily 6pm",
            "daily at 6pm",
            "en",
            "every day at 18:00",
            "2026-11-22 18:00",
        ),
        (
            "on mondays",
            "on mondays and fridays at 9am",
            "en",
            "every week on Monday, Friday at 9:00",
            "2026-11-23 09:00",
        ),
        (
            "weekdays at 8",
            "weekdays at 8:00",
            "en",
            "every weekday at 8:00",
            "2026-11-23 08:00",
        ),
        (
            "co 3 godziny",
            "co 3 godziny",
            "pl",
            "co 3 godziny",
            "2026-11-22 13:00",
        ),
        (
            "co godzinę",
            "co godzinę",
            "pl",
            "co godzinę",
            "2026-11-22 11:00",
        ),
        (
            "co 5 godzin",
            "co 5 godzin",
            "pl",
            "co 5 godzin",
            "2026-11-22 15:00",
        ),
        (
            "co pół godziny",
            "co pół godziny",
            "pl",
            "co 30 minut",
            "2026-11-22 10:30",
        ),
        (
            "co 90 minut",
            "co 90 minut",
            "pl",
            "co 90 minut",
            "2026-11-22 11:30",
        ),
        ("co 2h", "co 2h", "pl", "co 2 godziny", "2026-11-22 12:00"),
        (
            "every 2 hours",
            "every 2 hours",
            "en",
            "every 2 hours",
            "2026-11-22 12:00",
        ),
        ("hourly", "hourly", "en", "every hour", "2026-11-22 11:00"),
        (
            "every 15 minutes",
            "every 15 minutes",
            "en",
            "every 15 minutes",
            "2026-11-22 10:15",
        ),
        (
            "jutro o 8",
            "jutro o 8",
            "pl",
            "jednorazowo: jutro o 8:00",
            "2026-11-23 08:00",
        ),
        (
            "w piątek o 18 (once)",
            "w piątek o 18",
            "pl",
            "jednorazowo: pt 27 lis o 18:00",
            "2026-11-27 18:00",
        ),
        (
            "a day alone: at nine",
            "pojutrze",
            "pl",
            "jednorazowo: wt 24 lis o 9:00",
            "2026-11-24 09:00",
        ),
        (
            "a date",
            "2026-12-01 18:00",
            "pl",
            "jednorazowo: wt 1 gru o 18:00",
            "2026-12-01 18:00",
        ),
        (
            "za 3 godziny",
            "za 3 godziny",
            "pl",
            "jednorazowo: dziś o 13:00",
            "2026-11-22 13:00",
        ),
        (
            "tomorrow 8am",
            "tomorrow at 8am",
            "en",
            "once: tomorrow at 8:00",
            "2026-11-23 08:00",
        ),
        (
            "on monday (once)",
            "on monday at 9",
            "en",
            "once: tomorrow at 9:00",
            "2026-11-23 09:00",
        ),
        (
            "täglich um 7:30",
            "täglich um 7:30",
            "de",
            "täglich um 7:30",
            "2026-11-23 07:30",
        ),
        (
            "montags und freitags",
            "montags und freitags um 9",
            "de",
            "jede Woche am Montag, Freitag um 9:00",
            "2026-11-23 09:00",
        ),
        (
            "werktags",
            "werktags um 8:00",
            "de",
            "werktags um 8:00",
            "2026-11-23 08:00",
        ),
        (
            "time first, German",
            "um 6:45 werktags",
            "de",
            "werktags um 6:45",
            "2026-11-23 06:45",
        ),
        (
            "jeden Freitag",
            "jeden Freitag um 20 Uhr",
            "de",
            "jede Woche am Freitag um 20:00",
            "2026-11-27 20:00",
        ),
        (
            "monatlich am 15.",
            "monatlich am 15. um 8:00",
            "de",
            "monatlich am 15. um 8:00",
            "2026-12-15 08:00",
        ),
        (
            "jeden Tag um 7:30",
            "jeden Tag um 7:30",
            "de",
            "täglich um 7:30",
            "2026-11-23 07:30",
        ),
        (
            "montags um 9:00",
            "montags um 9:00",
            "de",
            "jede Woche am Montag um 9:00",
            "2026-11-23 09:00",
        ),
        (
            "täglich alone",
            "täglich",
            "de",
            "täglich um 9:00",
            "2026-11-23 09:00",
        ),
        (
            "alle 3 Stunden",
            "alle 3 Stunden",
            "de",
            "alle 3 Stunden",
            "2026-11-22 13:00",
        ),
        (
            "stündlich",
            "stündlich",
            "de",
            "stündlich",
            "2026-11-22 11:00",
        ),
        (
            "jede Stunde",
            "jede Stunde",
            "de",
            "stündlich",
            "2026-11-22 11:00",
        ),
        (
            "jede halbe Stunde",
            "jede halbe Stunde",
            "de",
            "alle 30 Minuten",
            "2026-11-22 10:30",
        ),
        (
            "jede Viertelstunde",
            "jede Viertelstunde",
            "de",
            "alle 15 Minuten",
            "2026-11-22 10:15",
        ),
        (
            "alle 90 Minuten",
            "alle 90 Minuten",
            "de",
            "alle 90 Minuten",
            "2026-11-22 11:30",
        ),
        (
            "alle 2 Std.",
            "alle 2 Std.",
            "de",
            "alle 2 Stunden",
            "2026-11-22 12:00",
        ),
        (
            "morgen um 8",
            "morgen um 8",
            "de",
            "einmalig: morgen um 8:00",
            "2026-11-23 08:00",
        ),
        (
            "Freitag um 18 Uhr (once)",
            "Freitag um 18 Uhr",
            "de",
            "einmalig: Fr., 27. Nov. um 18:00",
            "2026-11-27 18:00",
        ),
        (
            "in 3 Stunden",
            "in 3 Stunden",
            "de",
            "einmalig: heute um 13:00",
            "2026-11-22 13:00",
        ),
    ];
    let mut failures = Vec::new();
    for (name, text, language, described, first) in rows {
        let locale = ui_locale_or(language);
        let when = match parse_when(text, &now(), locale) {
            Ok(w) => w,
            Err(e) => {
                failures.push(format!("{name}: {e:?}"));
                continue;
            }
        };
        assert!(when.is_valid(), "{name}");
        let got = (
            describe_when(&when, locale, Some(now().date())),
            next(&when, "2026-11-22 10:00"),
        );
        if got != (described.to_string(), first.to_string()) {
            failures.push(format!("{name}: {got:?}"));
        }
        // Kept and read back as it was.
        assert_eq!(
            when_from_json(&when_to_json(&when)),
            Some(when.clone()),
            "{name}"
        );
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn refuses() {
    let rows: &[(&str, &str, WhenError)] = &[
        ("nothing", "  ", WhenError::Empty),
        (
            "nonsense",
            "kiedyś, jak będzie ładna pogoda",
            WhenError::NotUnderstood,
        ),
        (
            "words after a date",
            "jutro o 8 i potem jeszcze",
            WhenError::NotUnderstood,
        ),
        ("co 5 minut", "co 5 minut", WhenError::TooOften),
        ("every minute", "every minute", WhenError::TooOften),
        ("co 0 godzin", "co 0 godzin", WhenError::TooOften),
        ("too long an interval", "co 800 godzin", WhenError::TooOften),
        ("passed", "dziś o 8", WhenError::Past),
        ("yesterday", "wczoraj o 20", WhenError::Past),
        ("when done", "codziennie po wykonaniu", WhenError::WhenDone),
        ("alle 5 Minuten", "alle 5 Minuten", WhenError::TooOften),
        (
            "nach Erledigung",
            "täglich nach Erledigung",
            WhenError::WhenDone,
        ),
    ];
    for (name, text, error) in rows {
        assert_eq!(
            parse_when(text, &now(), UiLocale::Polish),
            Err(*error),
            "{name}"
        );
    }
}

#[test]
fn month_without_day() {
    // "co miesiąc" runs on the day it was set up, not wherever the runs go.
    let when = parse("co miesiąc o 7");
    let When::Repeat { rule, .. } = &when else {
        panic!("{when:?}")
    };
    assert_eq!(rule.month_day, Some(22));
    assert_eq!(next(&when, "2026-11-22 10:00"), "2026-12-22 07:00");
    assert_eq!(next(&when, "2026-12-30 12:00"), "2027-01-22 07:00"); // (a late run: back on the 22nd)
    // The 31st in a short month: its last day.
    let last = parse_when(
        "co miesiąc o 7",
        &local(2026, 1, 31, 8, 0),
        UiLocale::Polish,
    )
    .unwrap();
    assert_eq!(next(&last, "2026-01-31 08:00"), "2026-02-28 07:00");
}

#[test]
fn next_runs() {
    let rows: &[(&str, &str, &str, &str)] = &[
        (
            "later today",
            "codziennie o 18",
            "2026-11-22 17:59",
            "2026-11-22 18:00",
        ),
        (
            "at the minute: tomorrow",
            "codziennie o 18",
            "2026-11-22 18:00",
            "2026-11-23 18:00",
        ),
        (
            "Friday after Friday's run",
            "w piątki o 7",
            "2026-11-27 07:00",
            "2026-12-04 07:00",
        ),
        (
            "weekdays over the weekend",
            "w dni robocze o 8",
            "2026-11-27 08:00",
            "2026-11-30 08:00",
        ),
        (
            "weekdays: Saturday's catch-up",
            "w dni robocze o 8",
            "2026-11-28 11:00",
            "2026-11-30 08:00",
        ),
        (
            "every 2 days",
            "co 2 dni o 9",
            "2026-11-22 09:00",
            "2026-11-24 09:00",
        ),
        (
            "New Year",
            "codziennie o 0:30",
            "2026-12-31 23:00",
            "2027-01-01 00:30",
        ),
        (
            "interval over midnight",
            "co 3 godziny",
            "2026-11-22 22:00",
            "2026-11-23 01:00",
        ),
    ];
    for (name, rule, after, expected) in rows {
        assert_eq!(next(&parse(rule), after), *expected, "{name}");
    }
}

#[test]
fn once() {
    let when = parse("jutro o 8");
    assert!(matches!(when, When::Once { .. }));
    assert_eq!(next(&when, "2026-11-22 10:00"), "2026-11-23 08:00");
    assert_eq!(next(&when, "2026-11-23 08:00"), "none"); // (it ran)
    assert_eq!(next(&when, "2026-11-25 10:00"), "none");
}

#[test]
fn missed_runs_catch_up_once() {
    let mut s = Schedule {
        id: "s1".into(),
        prompt: "Co mam dziś do zrobienia?".into(),
        when: parse("codziennie o 7:30"),
        created: Some(at("2026-11-22 10:00")),
        ..Schedule::default()
    };
    assert!(!s.is_due(&now()));
    assert!(!s.is_due(&local(2026, 11, 23, 7, 29)));
    assert!(s.is_due(&local(2026, 11, 23, 7, 30)));
    // It ran on Monday; the app was closed until Saturday: one run due, not five.
    s.last_run = Some(at("2026-11-23 07:30"));
    let saturday = local(2026, 11, 28, 12, 5);
    assert!(s.is_due(&saturday));
    s.last_run = Some(wall_clock(&saturday)); // (the runner notes the run's own time)
    let minute_later = Now::new(saturday.add_seconds(60).unwrap(), warsaw());
    assert!(!s.is_due(&minute_later));
    assert_eq!(s.next(&warsaw()).unwrap().to_string(), "2026-11-29 07:30");
    // Off: never due.
    s.enabled = false;
    assert!(!s.is_due(&local(2026, 12, 5, 8, 0)));
    // A single run missed while the app was closed: due once at the next start, then done.
    let mut one = s.clone();
    one.enabled = true;
    one.last_run = None;
    one.when = parse("jutro o 8");
    assert!(one.is_due(&local(2026, 11, 26, 9, 0)));
    one.last_run = Some(at("2026-11-26 09:00"));
    assert!(!one.is_due(&local(2026, 12, 26, 9, 0)));
    assert!(one.next(&warsaw()).is_none());
}

#[test]
fn daylight_saving() {
    // 2026-03-29: 02:00 CET becomes 03:00 CEST — 02:30 never shows on the clock.
    let night = parse_when(
        "codziennie o 2:30",
        &local(2026, 3, 27, 12, 0),
        UiLocale::Polish,
    )
    .unwrap();
    assert_eq!(next(&night, "2026-03-28 02:30"), "2026-03-29 02:30");
    let mut s = Schedule {
        id: "noc".into(),
        prompt: "Podsumuj dzień".into(),
        when: night,
        created: Some(at("2026-03-28 12:00")),
        ..Schedule::default()
    };
    // The clock shows 01:59, then 03:00: due at the first minute after the gap.
    assert!(!s.is_due(&local(2026, 3, 29, 1, 59)));
    let after_gap = Now::new(local(2026, 3, 29, 1, 59).add_seconds(60).unwrap(), warsaw());
    assert_eq!(
        (after_gap.datetime.hour(), after_gap.datetime.minute()),
        (3, 0)
    );
    assert!(s.is_due(&after_gap));
    // 2026-10-25: 03:00 CEST becomes 02:00 CET — 02:30 comes twice, it runs once.
    s.created = Some(at("2026-10-24 12:00"));
    let first = local(2026, 10, 25, 2, 30); // (the first of them)
    assert!(s.is_due(&first));
    s.last_run = Some(wall_clock(&first));
    let second = Now::new(first.add_seconds(3600).unwrap(), warsaw());
    assert_eq!((second.datetime.hour(), second.datetime.minute()), (2, 30));
    assert!(!s.is_due(&second));
    assert_eq!(s.next(&warsaw()).unwrap().to_string(), "2026-10-26 02:30");
    // An interval counts the hours that pass: 3 hours after 01:00 on the spring day is 05:00.
    let every = parse("co 3 godziny");
    assert_eq!(next(&every, "2026-03-29 01:00"), "2026-03-29 05:00");
    assert_eq!(next(&every, "2026-10-25 01:00"), "2026-10-25 03:00");
}

fn object(mut v: Value, f: impl FnOnce(&mut serde_json::Map<String, Value>)) -> Value {
    f(v.as_object_mut().unwrap());
    v
}

#[test]
fn kept_on_the_device() {
    let when_text = "w dni robocze o 7:30";
    let s = Schedule {
        id: "s7f3a".into(),
        title: "Plan dnia".into(),
        prompt: "Zaplanuj mi dzień: zadania, spotkania, przypomnienia.".into(),
        partner: "acp:claude".into(),
        when_text: when_text.into(),
        when: parse(when_text),
        continues: true,
        conversation: "AI/2026-11-23 Zaplanuj mi dzień.md".into(),
        created: Some(at("2026-11-22 10:00")),
        last_run: Some(at("2026-11-23 07:30")),
        last_conversation: "AI/2026-11-23 Zaplanuj mi dzień.md".into(),
        by: "Claude Code".into(),
        parent: "AI/2026-11-22 Plan tygodnia.md".into(),
        ..Schedule::default()
    };
    let off = Schedule {
        id: "s2".into(),
        enabled: false,
        continues: false,
        conversation: String::new(),
        last_run: None,
        when: parse("co 3 godziny"),
        ..s.clone()
    };
    let json = serialize_schedules(&[s.clone(), off.clone()]);
    assert_eq!(parse_schedules(&json), vec![s.clone(), off.clone()]);

    // Malformed rows left out, an id kept once; anything but an array: none.
    let Value::Array(mut rows) = serde_json::from_slice(&json).unwrap() else {
        panic!()
    };
    let no_prompt = object(schedule_to_json(&s), |o| {
        o.insert("id".into(), "s3".into());
        o.insert("prompt".into(), "   ".into());
    });
    let bad_rule = object(schedule_to_json(&s), |o| {
        o.insert("id".into(), "s4".into());
        o.insert("rule".into(), json!({"kind": "interval", "minutes": 1}));
    });
    let bad_id = object(schedule_to_json(&s), |o| {
        o.insert("id".into(), "../../etc".into());
    });
    let no_created = object(schedule_to_json(&s), |o| {
        o.insert("id".into(), "s5".into());
        o.insert("created".into(), "wczoraj".into());
    });
    rows.extend([
        no_prompt,
        bad_rule,
        bad_id,
        no_created,
        schedule_to_json(&s),
        "tekst".into(),
        7.into(),
    ]);
    let indented = serde_json::to_vec_pretty(&Value::Array(rows)).unwrap();
    assert_eq!(parse_schedules(&indented), vec![s.clone(), off.clone()]);
    assert!(parse_schedules(b"{\"id\": \"s1\"}").is_empty());
    assert!(parse_schedules(b"nie json").is_empty());
    // At most MAX_SCHEDULES.
    let many: Vec<Value> = (0..MAX_SCHEDULES + 5)
        .map(|i| {
            object(schedule_to_json(&off), |o| {
                o.insert("id".into(), format!("s{i}").into());
            })
        })
        .collect();
    assert_eq!(
        parse_schedules(&serde_json::to_vec(&many).unwrap()).len(),
        MAX_SCHEDULES
    );
}

#[test]
fn compact_json_as_qt_writes_it() {
    // Keys sorted, no spaces: QJsonDocument::Compact of the same object.
    let s = Schedule {
        id: "s1".into(),
        prompt: "Żółw \"cytat\" / \\".into(),
        when: parse("co 3 godziny"),
        created: Some(at("2026-11-22 10:00")),
        ..Schedule::default()
    };
    assert_eq!(
        String::from_utf8(serialize_schedules(&[s])).unwrap(),
        r#"[{"continues":false,"created":"2026-11-22 10:00","enabled":true,"id":"s1","partner":"","prompt":"Żółw \"cytat\" / \\","rule":{"kind":"interval","minutes":180},"title":"","when":""}]"#
    );
}

#[test]
fn webhooks() {
    let mut s = Schedule {
        id: "s9".into(),
        prompt: "Ktoś zadzwonił do drzwi: sprawdź kamerę.".into(),
        when: When::None,
        created: Some(at("2026-11-22 10:00")),
        hook: "x".repeat(43),
        ..Schedule::default()
    };
    assert!(s.when.is_valid());
    assert!(s.next(&warsaw()).is_none());
    assert!(!s.is_due(&local(2027, 11, 22, 10, 0)));
    assert_eq!(
        describe_when(&s.when, UiLocale::Polish, None),
        "tylko przez webhook"
    );
    assert_eq!(
        describe_when(&s.when, UiLocale::English, None),
        "only by its webhook"
    );
    assert_eq!(when_to_json(&s.when), json!({"kind": "none"}));
    assert_eq!(when_from_json(&when_to_json(&s.when)), Some(s.when.clone()));
    s.last_hook = Some(at("2026-11-23 18:05"));
    // A timed one with a webhook too; its runs by the webhook never move the rule.
    let mut timed = s.clone();
    timed.id = "s10".into();
    timed.when_text = "codziennie o 7:30".into();
    timed.when = parse(&timed.when_text);
    timed.hook = "Ab-_0123456789Ab-_0123456789Ab-_0123456789A".into();
    assert_eq!(
        timed.next(&warsaw()).unwrap().to_string(),
        "2026-11-23 07:30"
    );
    assert_eq!(
        parse_schedules(&serialize_schedules(&[s.clone(), timed.clone()])),
        vec![s.clone(), timed.clone()]
    );
    // A secret of another shape is none; a rule with no time and no webhook never runs: left out.
    let bad_hook = object(schedule_to_json(&timed), |o| {
        o.insert("hook".into(), "za krótki".into());
    });
    let read = parse_schedules(&serde_json::to_vec(&json!([bad_hook])).unwrap());
    assert_eq!(read.len(), 1);
    assert!(read[0].hook.is_empty());
    let no_hook = object(schedule_to_json(&s), |o| {
        o.remove("hook");
    });
    assert!(parse_schedules(&serde_json::to_vec(&json!([no_hook])).unwrap()).is_empty());
    // Nothing written is no rule.
    assert_eq!(
        parse_when("", &now(), UiLocale::Polish),
        Err(WhenError::Empty)
    );
}
