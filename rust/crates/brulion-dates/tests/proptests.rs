//! Property tests of the parsers: what they write they read back, and no input — Polish, emoji,
//! combining marks, malformed — makes them panic or return a position off a character boundary.

use brulion_dates::*;
use proptest::prelude::*;

fn any_date() -> impl Strategy<Value = Date> {
    (1i16..=9999, 1i8..=12, 1i8..=31)
        .prop_filter_map("a real day", |(y, m, d)| Date::new(y, m, d).ok())
}

fn any_time() -> impl Strategy<Value = Option<Time>> {
    proptest::option::of((0i8..24, 0i8..60).prop_map(|(h, m)| Time::new(h, m, 0, 0).unwrap()))
}

fn any_rule() -> impl Strategy<Value = RecurrenceRule> {
    (
        prop_oneof![
            Just(Freq::Day),
            Just(Freq::Week),
            Just(Freq::Month),
            Just(Freq::Year)
        ],
        1i64..=MAX_RECURRENCE_INTERVAL,
        proptest::collection::vec(1i64..=7, 0..4),
        proptest::option::of(1i64..=31),
        any::<bool>(),
        any::<bool>(),
        any::<bool>(),
    )
        .prop_map(
            |(freq, interval, weekdays, month_day, last, workdays, done)| {
                normalize_rule(&RecurrenceRule {
                    freq,
                    interval,
                    weekdays,
                    month_day,
                    last_day_of_month: last,
                    weekdays_only: workdays,
                    when_done: done,
                })
            },
        )
}

/// Text a note may hold: Polish words, date words, digits and separators, emoji, marks.
fn note_text() -> impl Strategy<Value = String> {
    proptest::collection::vec(
        prop_oneof![
            Just("jutro".to_string()),
            Just("o".to_string()),
            Just("w piątek".to_string()),
            Just("15.10".to_string()),
            Just("za 3 dni".to_string()),
            Just("🔁 co tydzień".to_string()),
            Just("https://x.pl/2026/10/15".to_string()),
            Just("[[Strona]]".to_string()),
            Just("#tag".to_string()),
            Just("😀".to_string()),
            Just("s\u{0301}rode\u{0328}".to_string()),
            Just("İ".to_string()),
            "[0-9]{1,4}".prop_map(|s| s),
            "[a-ząćęłńóśźż]{1,8}".prop_map(|s| s),
            "[ ,.:;\\-–()\"\n]{1,3}".prop_map(|s| s),
            "\\PC{1,3}".prop_map(|s| s),
        ],
        0..12,
    )
    .prop_map(|parts| parts.join(" "))
}

proptest! {
    #[test]
    fn date_specs_read_back(date in any_date(), time in any_time()) {
        let spec = DateSpec::new(date, time);
        prop_assert_eq!(parse_date_spec(&spec.to_string()), Some(spec));
        prop_assert_eq!(parse_iso_date(&iso_date(date)), Some(date));
    }

    #[test]
    fn rules_read_back_in_every_language(rule in any_rule()) {
        // (Business days of a weekly rule are written as Monday–Friday, as the C++ writes them:
        // they read back as those days, the same series.)
        let mut expected = rule.clone();
        if expected.freq == Freq::Week && expected.weekdays_only {
            expected.weekdays = vec![1, 2, 3, 4, 5];
            expected.weekdays_only = false;
        }
        for locale in [UiLocale::English, UiLocale::Polish, UiLocale::German] {
            let text = format_recurrence(&rule, locale);
            prop_assert_eq!(parse_recurrence(&text), Some(expected.clone()), "{:?}: {}", locale, text);
        }
        let repeater = rule_to_repeater(&rule);
        if !repeater.is_empty() {
            prop_assert_eq!(repeater_to_rule(&repeater), Some(rule.clone()));
        }
    }

    #[test]
    fn next_occurrence_is_later(rule in any_rule(), date in any_date()) {
        if let Some(next) = next_occurrence(&rule, &DateSpec::day(date), None) {
            prop_assert!(next.date > date);
            prop_assert!(is_supported_date(next.date));
        }
    }

    #[test]
    fn natural_dates_stay_on_boundaries(text in note_text()) {
        let now = Now::floating(Date::new(2026, 10, 14).unwrap().at(10, 0, 0, 0));
        let mut last = 0;
        for found in find_natural_dates(&text, &now, Weekday::Monday, UiLocale::Polish) {
            prop_assert!(found.start >= last && found.end() <= text.len());
            prop_assert!(text.is_char_boundary(found.start) && text.is_char_boundary(found.end()));
            prop_assert!(found.length > 0);
            prop_assert!(is_supported_date(found.spec.date));
            last = found.end();
            let _ = strip_natural_date(&text, &found);
        }
        let _ = find_natural_dates(&text, &now, Weekday::Sunday, UiLocale::German);
        let _ = parse_recurrence(&text);
        let _ = resolve_date_expr(&text, Date::new(2026, 10, 14).unwrap(), Weekday::Monday);
    }

    #[test]
    fn day_offsets_resolve_as_added_days(n in -3000i64..3000) {
        let today = Date::new(2026, 10, 14).unwrap();
        let expr = format!("{n:+}d");
        let day = add_days(today, n).unwrap();
        prop_assert_eq!(resolve_date_expr(&expr, today, Weekday::Monday), Some(DateExpr::Range(DateRange { from: day, to: day })));
    }
}

fn month_end_anchor() -> impl Strategy<Value = Date> {
    (1i16..=9998, 1i8..=12, 29i8..=31)
        .prop_filter_map("a real day", |(y, m, d)| Date::new(y, m, d).ok())
}

proptest! {
    /// Completing a task step by step lands on the calendar's dates when the series' anchor is
    /// given — for month-end and Feb 29 anchors, every interval 1–13.
    #[test]
    fn series_steps_match_the_calendar(
        freq in prop_oneof![Just(Freq::Day), Just(Freq::Week), Just(Freq::Month), Just(Freq::Year)],
        interval in 1i64..=13,
        month_day in proptest::option::of(28i64..=31),
        last in any::<bool>(),
        anchor in prop_oneof![
            month_end_anchor(),
            (0i16..2499).prop_map(|k| Date::new(4 + 4 * (k / 24 * 25 + k % 24), 2, 29).ok())
                .prop_filter_map("a leap day", |d| d),
        ],
    ) {
        let rule = normalize_rule(&RecurrenceRule {
            month_day,
            last_day_of_month: last,
            ..RecurrenceRule::new(freq, interval)
        });
        let calendar: Vec<Date> = occurrences_between(
            &rule,
            &DateSpec::day(anchor),
            anchor,
            Date::new(9999, 12, 31).unwrap(),
            25,
        )
        .iter()
        .map(|s| s.date)
        .collect();
        let mut steps = vec![anchor];
        let mut cur = DateSpec::day(anchor);
        while steps.len() < calendar.len() {
            let next = next_occurrence_in_series(&rule, anchor, &cur, None);
            prop_assert!(next.is_some(), "{:?} from {} after {}", rule, anchor, cur);
            let next = next.unwrap();
            steps.push(next.date);
            cur = next;
        }
        prop_assert_eq!(steps, calendar);
    }
}
