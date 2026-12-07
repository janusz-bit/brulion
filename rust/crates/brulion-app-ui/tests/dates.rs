use brulion_app_ui::dates::{DatesEvent, DatesHelper, RuleSpec, midnight_delay_ms};
use brulion_dates::{Date, Time};

#[test]
fn dates_natural() {
    let mut d = DatesHelper::new();
    assert_eq!(d.locale(), "en");
    assert_eq!(d.qt_locale(), "en_US");
    d.set_locale("pl");
    assert_eq!(d.qt_locale(), "pl_PL");
    d.set_fixed_now("2026-10-14 10:00"); // Wednesday
    assert_eq!(d.today(), "2026-10-14");
    assert_eq!(d.now(), "2026-10-14 10:00");
    assert_eq!(d.fixed_now(), "2026-10-14 10:00");

    let r = d
        .parse_natural("Zadzwonić jutro o 9")
        .expect("natural date");
    assert_eq!(r.date, "2026-10-15");
    assert_eq!(r.time, "09:00");
    assert!(r.has_time);
    assert_eq!(r.spec, "2026-10-15 09:00");
    assert_eq!(r.display, "czw, 15 paź 09:00");
    assert_eq!(r.human, "jutro 09:00");
    assert!(r.relative);
    assert_eq!(r.relative_word, "jutro");
    assert!(!d.parse_natural("za tydzień").unwrap().relative);
    assert_eq!(r.matched, "jutro o 9");
    assert_eq!(
        &"Zadzwonić jutro o 9"[r.start..r.start + r.length],
        "jutro o 9"
    );
    assert!(d.parse_natural("nic tu nie ma").is_none());

    d.set_locale("en");
    assert_eq!(
        d.parse_natural("next friday 6pm").unwrap().display,
        "Fri, Oct 23 18:00"
    );
    assert_eq!(d.format_short("2027-01-02"), "Sat, Jan 2, 2027");
    assert_eq!(d.format_long("2026-10-15"), "Thursday, October 15, 2026");
}

#[test]
fn dates_formatting() {
    let mut d = DatesHelper::new();
    d.set_fixed_now("2026-10-14 10:00");
    d.set_locale("pl");
    assert_eq!(d.format_human("2026-10-14 09:30"), "dziś 09:30");
    assert_eq!(
        d.format_short("2027-01-02 07:05"),
        format!("{}, 2 sty 2027 07:05", d.weekday_names("short", "")[5])
    );
    assert_eq!(d.format_short("2026-10-15"), "czw, 15 paź");
    assert_eq!(
        d.format_long("2026-10-15"),
        "czwartek, 15 października 2026"
    );
    assert_eq!(d.month_title(2026, 10), "październik 2026");
    assert_eq!(d.month_title(2026, 13), "");
    assert_eq!(d.format_human("bzdura"), "");
    assert_eq!(d.weekday_names("narrow", "")[0], "P");
    assert_eq!(d.weekday_names("full", "")[2], "środa");
    assert_eq!(d.month_names("genitive", "")[9], "października");
    assert_eq!(d.month_names("full", "en")[0], "January");
}

#[test]
fn dates_rules() {
    let mut d = DatesHelper::new();
    d.set_locale("pl");
    let weekly = RuleSpec {
        freq: "week".into(),
        interval: 1,
        weekdays: vec![1],
        ..RuleSpec::default()
    };
    assert_eq!(d.format_rule(&weekly, "en"), "every week on Monday");
    assert_eq!(d.format_rule(&weekly, ""), "co tydzień w poniedziałek");
    assert_eq!(
        d.format_rule(
            &RuleSpec {
                freq: "day".into(),
                weekdays_only: true,
                ..RuleSpec::default()
            },
            "en"
        ),
        "every weekday"
    );
    assert_eq!(
        d.format_rule(
            &RuleSpec {
                freq: "hour".into(),
                ..RuleSpec::default()
            },
            ""
        ),
        ""
    );
    assert_eq!(
        d.rule_label("every 2 weeks on Friday"),
        "co 2 tygodnie w piątek"
    );
    assert_eq!(d.canonical_rule("co tydzień w pn"), "every week on Monday");
    let parsed = d.parse_rule("co miesiąc").expect("rule");
    assert_eq!(parsed.rule.freq, "month");
    assert_eq!(parsed.canonical, "every month");
    assert!(d.parse_rule("kiedyś").is_none());
    assert_eq!(
        d.next_occurrences_text("every week on Monday", "2026-10-14 09:00", 2),
        vec!["2026-10-19 09:00", "2026-10-26 09:00"]
    );
    assert!(d.next_occurrences_rule(&weekly, "zła data", 2).is_empty());
}

#[test]
fn dates_grid_and_arithmetic() {
    let mut d = DatesHelper::new();
    d.set_fixed_now("2026-10-14 10:00");
    let cells = d.month_grid(2026, 10, 1);
    assert_eq!(cells.len(), 42);
    assert_eq!(cells[0].date, "2026-09-28");
    assert!(!cells[0].in_month);
    assert!(cells[16].is_today);
    assert_eq!(d.month_grid(2026, 10, 7)[0].date, "2026-09-27");
    assert!(d.month_grid(2026, 13, 1).is_empty());

    assert_eq!(d.add_days("2026-12-31", 1), "2027-01-01");
    assert_eq!(d.add_months("2026-01-31", 1), "2026-02-28");
    assert_eq!(d.add_minutes("2026-10-14 23:55", 10), "2026-10-15 00:05");
    assert_eq!(d.day_of_week("2026-10-14"), 3);
    assert_eq!(d.day_of_week("2026-02-30"), 0);
    assert_eq!(d.iso_week("2027-01-01"), 53);
    assert_eq!(d.iso_week("2026-02-30"), 0);
    assert_eq!(d.start_of_week("2026-10-14"), "2026-10-12");
    assert!(d.is_valid_date("2026-10-14"));
    assert!(!d.is_valid_date("2026-02-30"));
    assert!(d.compare("2026-10-14", "2026-10-14 08:00") < 0);
}

#[test]
fn dates_normalize_time() {
    let d = DatesHelper::new();
    let rows = [
        ("9", "09:00"),
        ("9:30", "09:30"),
        ("18.30", "18:30"),
        ("930", "09:30"),
        ("1845", "18:45"),
        (" 07:05 ", "07:05"),
        ("24:00", ""),
        ("12:60", ""),
        ("9:5", ""),
        ("rano", ""),
        ("", ""),
    ];
    for (input, expected) in rows {
        assert_eq!(d.normalize_time(input), expected, "input={input:?}");
    }
}

#[test]
fn dates_spec_parts() {
    let d = DatesHelper::new();
    assert_eq!(d.spec_date("2026-10-15 09:30"), "2026-10-15");
    assert_eq!(d.spec_time("2026-10-15 09:30"), "09:30");
    assert_eq!(d.spec_date("2026-10-15"), "2026-10-15");
    assert_eq!(d.spec_time("2026-10-15"), "");
    assert_eq!(d.spec_date("jutro"), "");
    assert_eq!(d.spec_time("jutro"), "");
    let split = d.split_spec("2026-02-28 23:59");
    assert!(split.ok);
    assert_eq!(d.spec_date("2026-02-28 23:59"), split.date);
    assert_eq!(d.spec_time("2026-02-28 23:59"), split.time);
}

#[test]
fn dates_repeat_kind() {
    let d = DatesHelper::new();
    let rows: &[(&str, &str, &str, i64, &[i64])] = &[
        ("", "none", "", 0, &[]),
        ("kiedyś", "none", "", 0, &[]),
        ("every day", "daily", "day", 1, &[]),
        ("codziennie", "daily", "day", 1, &[]),
        ("every weekday", "weekdays", "day", 1, &[]),
        ("every week on Monday, Friday", "weekly", "week", 1, &[1, 5]),
        ("co tydzień w poniedziałek", "weekly", "week", 1, &[1]),
        ("every month", "monthly", "month", 1, &[]),
        ("every year", "yearly", "year", 1, &[]),
        ("every 2 weeks on Friday", "custom", "week", 2, &[5]),
        ("every month on the 15th", "custom", "month", 1, &[]),
        ("every day when done", "custom", "day", 1, &[]),
    ];
    for &(rule, kind, freq, interval, weekdays) in rows {
        assert_eq!(d.repeat_kind(rule), kind, "rule={rule:?}");
        assert_eq!(d.rule_freq(rule), freq, "rule={rule:?}");
        assert_eq!(d.rule_interval(rule), interval, "rule={rule:?}");
        assert_eq!(d.rule_weekdays(rule), weekdays, "rule={rule:?}");
    }
}

#[test]
fn dates_make_rule() {
    let d = DatesHelper::new();
    assert_eq!(
        d.format_rule(&d.make_rule("week", 1, vec![1, 3], false), "en"),
        "every week on Monday, Wednesday"
    );
    assert_eq!(
        d.format_rule(&d.make_rule("day", 1, vec![], true), "en"),
        "every weekday"
    );
    assert_eq!(
        d.format_rule(&d.make_rule("month", 3, vec![], false), "en"),
        "every 3 months"
    );
    assert_eq!(
        d.format_rule(&d.make_rule("week", 2, vec![5], false), "pl"),
        d.format_rule(&d.parse_rule("every 2 weeks on Friday").unwrap().rule, "pl")
    );
    assert_eq!(
        d.format_rule(&d.make_rule("hour", 1, vec![], false), "en"),
        ""
    );
    assert_eq!(
        d.next_occurrences_rule(&d.make_rule("day", 1, vec![], false), "2026-10-15 09:00", 2),
        vec!["2026-10-16 09:00", "2026-10-17 09:00"]
    );
}

#[test]
fn dates_toggled_weekday() {
    let d = DatesHelper::new();
    assert_eq!(d.toggled_weekday(&[1, 5], 3), vec![1, 3, 5]);
    assert_eq!(d.toggled_weekday(&[5, 1], 3), vec![1, 3, 5]);
    assert_eq!(d.toggled_weekday(&[1, 3, 5], 3), vec![1, 5]);
    assert_eq!(d.toggled_weekday(&[4], 4), vec![4]);
    assert_eq!(d.toggled_weekday(&[], 7), vec![7]);
}

#[test]
fn dates_weekday_names_from() {
    let d = DatesHelper::new();
    let names = d.weekday_names("short", "pl");
    assert_eq!(d.weekday_names_from(1, "short", "pl"), names);
    let from_sunday = d.weekday_names_from(7, "short", "pl");
    assert_eq!(from_sunday.len(), 7);
    assert_eq!(from_sunday[0], names[6]);
    assert_eq!(from_sunday[1], names[0]);
    assert_eq!(d.weekday_names_from(6, "full", "en")[0], "Saturday");
}

#[test]
fn dates_events_and_midnight_delay() {
    let mut d = DatesHelper::new();
    d.set_locale("pl");
    d.set_locale("pl"); // idempotent
    d.set_week_start(7);
    d.set_week_start(0); // Sunday again -> idempotent
    d.set_fixed_now("2026-10-14 23:59");
    d.fire_midnight();
    assert_eq!(
        d.take_events(),
        vec![
            DatesEvent::LocaleChanged,
            DatesEvent::WeekStartChanged,
            DatesEvent::TodayChanged,
            DatesEvent::TodayChanged,
        ]
    );
    let near_midnight = Date::constant(2026, 10, 14).to_datetime(Time::constant(23, 59, 50, 0));
    assert_eq!(midnight_delay_ms(near_midnight), 11_000);
    let noon = Date::constant(2026, 10, 14).to_datetime(Time::constant(12, 0, 0, 0));
    assert_eq!(midnight_delay_ms(noon), 3_600_000);
}
