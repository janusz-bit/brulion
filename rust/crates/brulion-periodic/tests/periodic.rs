//! Ported from tests/core/periodic/tst_periodic.cpp (every row): ISO weeks and their year
//! boundaries, period starts, ends and shifts, file names both ways (defaults, custom formats,
//! nested folders, Polish and English month names, unusable formats), paths, malformed names,
//! labels and typed phrases.

use brulion_dates::{Date, Now, QtLocale, UiLocale, Weekday, add_days};
use brulion_periodic::*;

fn d(y: i16, m: i8, day: i8) -> Date {
    Date::new(y, m, day).unwrap()
}

/// A Tuesday of ISO week 45.
fn now() -> Now {
    Now::floating(d(2026, 11, 3).at(10, 0, 0, 0))
}

#[test]
fn iso_weeks() {
    let rows = [
        (
            "an ordinary Tuesday",
            d(2026, 11, 3),
            2026,
            45,
            d(2026, 11, 2),
        ),
        (
            "a Sunday ends its week",
            d(2026, 11, 8),
            2026,
            45,
            d(2026, 11, 2),
        ),
        (
            "1 Jan in the previous year's week 53",
            d(2027, 1, 1),
            2026,
            53,
            d(2026, 12, 28),
        ),
        (
            "3 Jan still week 53",
            d(2027, 1, 3),
            2026,
            53,
            d(2026, 12, 28),
        ),
        ("4 Jan always week 1", d(2027, 1, 4), 2027, 1, d(2027, 1, 4)),
        (
            "30 Dec in the next year's week 1",
            d(2024, 12, 30),
            2025,
            1,
            d(2024, 12, 30),
        ),
        (
            "31 Dec 2025 in 2026-W01",
            d(2025, 12, 31),
            2026,
            1,
            d(2025, 12, 29),
        ),
        (
            "leap year 2020 has week 53",
            d(2020, 12, 31),
            2020,
            53,
            d(2020, 12, 28),
        ),
        (
            "3 Jan 2021 in 2020-W53",
            d(2021, 1, 3),
            2020,
            53,
            d(2020, 12, 28),
        ),
        ("29 Feb", d(2024, 2, 29), 2024, 9, d(2024, 2, 26)),
        ("year 1", d(1, 1, 8), 1, 2, d(1, 1, 8)),
    ];
    for (name, date, year, week, monday) in rows {
        assert_eq!(iso_week(date), IsoWeek { year, week }, "{name}");
        assert_eq!(
            iso_week_start(i64::from(year), i64::from(week)),
            Some(monday),
            "{name}"
        );
        assert_eq!(period_start(Period::Week, date), Some(monday), "{name}");
        assert_eq!(
            period_end(Period::Week, date),
            add_days(monday, 6),
            "{name}"
        );
    }
}

#[test]
fn weeks_in_year() {
    assert_eq!(iso_weeks_in_year(2026), 53);
    assert_eq!(iso_weeks_in_year(2020), 53);
    assert_eq!(iso_weeks_in_year(2027), 52);
    assert_eq!(iso_weeks_in_year(2025), 52);
    assert_eq!(iso_weeks_in_year(2032), 53);
    assert_eq!(iso_weeks_in_year(0), 0);
    assert_eq!(iso_weeks_in_year(10000), 0);
    assert!(iso_week_start(2027, 53).is_none());
    assert!(iso_week_start(2026, 54).is_none());
    assert!(iso_week_start(2026, 0).is_none());
    assert!(iso_week_start(2026, -1).is_none());
}

#[test]
fn months() {
    assert_eq!(
        period_start(Period::Month, d(2026, 11, 30)),
        Some(d(2026, 11, 1))
    );
    assert_eq!(
        period_end(Period::Month, d(2024, 2, 3)),
        Some(d(2024, 2, 29))
    );
    assert_eq!(
        period_end(Period::Month, d(2026, 12, 1)),
        Some(d(2026, 12, 31))
    );
    assert_eq!(
        shift_period(Period::Month, d(2026, 1, 31), 1),
        Some(d(2026, 2, 1))
    );
    assert_eq!(
        shift_period(Period::Month, d(2026, 12, 15), 1),
        Some(d(2027, 1, 1))
    );
    assert_eq!(
        shift_period(Period::Month, d(2026, 1, 15), -1),
        Some(d(2025, 12, 1))
    );
    assert_eq!(
        shift_period(Period::Week, d(2026, 12, 31), 1),
        Some(d(2027, 1, 4))
    );
    assert_eq!(
        shift_period(Period::Week, d(2027, 1, 4), -1),
        Some(d(2026, 12, 28))
    );
    assert_eq!(
        shift_period(Period::Week, d(2026, 11, 4), 0),
        Some(d(2026, 11, 2))
    );
    assert!(shift_period(Period::Month, d(9999, 12, 5), 1).is_none());
}

#[test]
fn names() {
    let rows = [
        (
            "week default",
            Period::Week,
            "yyyy-'W'ww",
            d(2026, 11, 3),
            "2026-W45",
        ),
        (
            "week 53 named by its week-year",
            Period::Week,
            "yyyy-'W'ww",
            d(2027, 1, 2),
            "2026-W53",
        ),
        (
            "week 1 of next year",
            Period::Week,
            "yyyy-'W'ww",
            d(2024, 12, 31),
            "2025-W01",
        ),
        (
            "week without padding",
            Period::Week,
            "yyyy-'W'w",
            d(2026, 1, 7),
            "2026-W2",
        ),
        (
            "Polish words",
            Period::Week,
            "'Tydzień' ww yyyy",
            d(2026, 3, 4),
            "Tydzień 10 2026",
        ),
        (
            "quote in a literal",
            Period::Week,
            "yyyy-'W'ww 'o''k'",
            d(2026, 3, 4),
            "2026-W10 o'k",
        ),
        (
            "nested folders",
            Period::Week,
            "yyyy/'W'ww",
            d(2026, 11, 3),
            "2026/W45",
        ),
        (
            "two-digit year",
            Period::Week,
            "yy'w'ww",
            d(2026, 11, 3),
            "26w45",
        ),
        (
            "month default",
            Period::Month,
            "yyyy-MM",
            d(2026, 11, 30),
            "2026-11",
        ),
        (
            "month name",
            Period::Month,
            "MMMM yyyy",
            d(2026, 2, 14),
            "February 2026",
        ),
        (
            "month nested",
            Period::Month,
            "yyyy/MM",
            d(2026, 2, 14),
            "2026/02",
        ),
        (
            "month with literal",
            Period::Month,
            "yyyy-MM 'miesiąc'",
            d(2026, 5, 1),
            "2026-05 miesiąc",
        ),
    ];
    for (name, period, format, date, expected) in rows {
        assert!(is_usable_format(period, format), "{name}");
        assert_eq!(
            name_for(period, date, format, QtLocale::C),
            expected,
            "{name}"
        );
        assert_eq!(
            date_from_name(period, expected, format),
            period_start(period, date),
            "{name}"
        );
        // Letter case aside (a file system that ignores it, a name typed by hand).
        assert_eq!(
            date_from_name(period, &expected.to_lowercase(), format),
            period_start(period, date),
            "{name}"
        );
    }
}

#[test]
fn unusable_formats() {
    let rows = [
        ("week empty", Period::Week, ""),
        ("week blank", Period::Week, "   "),
        ("no week", Period::Week, "yyyy"),
        ("no year", Period::Week, "'W'ww"),
        ("unquoted W", Period::Week, "yyyy-Www"),
        ("Qt day token", Period::Week, "yyyy-ww-dd"),
        ("three w", Period::Week, "yyyy-'W'www"),
        ("three y", Period::Week, "yyy-'W'ww"),
        ("unclosed quote", Period::Week, "yyyy-'Period::Week ww"),
        ("leading slash", Period::Week, "/yyyy-'W'ww"),
        ("dot folder", Period::Week, "'.'yyyy/'W'ww"),
        ("month empty", Period::Month, ""),
        ("month with day", Period::Month, "yyyy-MM-dd"),
        ("month with weekday", Period::Month, "yyyy-MM ddd"),
        ("year alone", Period::Month, "yyyy"),
        ("month alone", Period::Month, "MM"),
        ("month backslash", Period::Month, "yyyy\\MM"),
    ];
    for (name, period, format) in rows {
        assert!(!is_usable_format(period, format), "{name}");
        // The default is used instead.
        let mut c = PeriodicSettings::default();
        *(if period == Period::Week {
            &mut c.weekly_file_format
        } else {
            &mut c.monthly_file_format
        }) = format.to_string();
        assert_eq!(
            file_format(period, &c),
            default_file_format(period),
            "{name}"
        );
    }
}

#[test]
fn malformed_names() {
    let rows = [
        ("week 54", Period::Week, "2026-W54"),
        ("week 53 of a 52-week year", Period::Week, "2027-W53"),
        ("week 0", Period::Week, "2026-W00"),
        ("unpadded week", Period::Week, "2026-W5"),
        ("three-digit week", Period::Week, "2026-W045"),
        ("no W", Period::Week, "2026-45"),
        ("a day", Period::Week, "2026-11-03"),
        ("trailing text", Period::Week, "2026-W45 kopia"),
        ("leading blank", Period::Week, " 2026-W45"),
        ("letters", Period::Week, "abcd-Wef"),
        ("empty", Period::Week, ""),
        ("Arabic-Indic digits", Period::Week, "٢٠٢٦-W45"),
        ("month 13", Period::Month, "2026-13"),
        ("month 00", Period::Month, "2026-00"),
        ("unpadded month", Period::Month, "2026-1"),
        ("a day, not a month", Period::Month, "2026-11-03"),
        ("a week, not a month", Period::Month, "2026-W45"),
        ("year 0", Period::Month, "0000-01"),
        ("month empty", Period::Month, ""),
    ];
    for (name, period, text) in rows {
        assert!(
            date_from_name(period, text, default_file_format(period)).is_none(),
            "{name}"
        );
    }
}

#[test]
fn inconsistent_parts() {
    assert!(date_from_name(Period::Week, "2026/2027-W45", "yyyy/yyyy-'W'ww").is_none());
    assert_eq!(
        date_from_name(Period::Week, "2026/2026-W45", "yyyy/yyyy-'W'ww"),
        Some(d(2026, 11, 2))
    );
    assert!(date_from_name(Period::Week, "2026-W45-W46", "yyyy-'W'ww-'W'ww").is_none());
    assert!(date_from_name(Period::Week, "2026 27-W45", "yyyy yy-'W'ww").is_none());
    assert!(date_from_name(Period::Month, "2026/2027-11", "yyyy/yyyy-MM").is_none());
    assert_eq!(
        date_from_name(Period::Month, "2026/2026-11", "yyyy/yyyy-MM"),
        Some(d(2026, 11, 1))
    );
}

#[test]
fn month_names_in_polish() {
    assert_eq!(
        name_for(Period::Month, d(2026, 10, 9), "MMMM yyyy", QtLocale::C),
        "October 2026"
    );
    assert_eq!(
        date_from_name(Period::Month, "październik 2026", "MMMM yyyy"),
        Some(d(2026, 10, 1))
    );
    assert_eq!(
        date_from_name(Period::Month, "października 2026", "MMMM yyyy"),
        Some(d(2026, 10, 1))
    );
    assert_eq!(
        date_from_name(Period::Month, "Październik 2026", "MMMM yyyy"),
        Some(d(2026, 10, 1))
    );
    assert_eq!(
        date_from_name(Period::Month, "Oct 2026", "MMM yyyy"),
        Some(d(2026, 10, 1))
    );
    assert!(date_from_name(Period::Month, "Pazdziernik 2026", "MMMM yyyy").is_none()); // a misspelled name
    assert!(date_from_name(Period::Month, "Smarch 2026", "MMMM yyyy").is_none());
    // Written in Polish when asked (the genitive Qt writes reads back).
    assert_eq!(
        name_for(Period::Month, d(2026, 11, 3), "MMMM yyyy", QtLocale::Polish),
        "listopada 2026"
    );
}

#[test]
fn paths_rows() {
    let rows: [(&str, &str, i32, Option<Date>); 11] = [
        ("weekly", "journals/2026-W45.md", 0, Some(d(2026, 11, 2))),
        (
            "weekly, folder in another case",
            "Journals/2026-w45.md",
            0,
            Some(d(2026, 11, 2)),
        ),
        ("week 53", "journals/2020-W53.md", 0, Some(d(2020, 12, 28))),
        ("monthly", "journals/2026-11.md", 1, Some(d(2026, 11, 1))),
        ("a daily note", "journals/2026-11-03.md", -1, None),
        ("another folder", "notes/2026-W45.md", -1, None),
        ("a subfolder", "journals/stare/2026-W45.md", -1, None),
        ("not Markdown", "journals/2026-W45.txt", -1, None),
        ("a folder name alone", "journals.md", -1, None),
        ("a page", "journals/Żółw.md", -1, None),
        ("week 54", "journals/2026-W54.md", -1, None),
    ];
    let c = PeriodicSettings::default();
    for (name, path, period, start) in rows {
        let note = periodic_note_from_path(path, &c);
        assert_eq!(note.is_some(), period >= 0, "{name}");
        if let Some(note) = note {
            assert_eq!(
                note.period,
                if period == 0 {
                    Period::Week
                } else {
                    Period::Month
                },
                "{name}"
            );
            assert_eq!(Some(note.start), start, "{name}");
        }
    }
}

#[test]
fn paths_with_config() {
    let mut c = PeriodicSettings::default();
    assert_eq!(
        path_for(Period::Week, d(2027, 1, 1), &c),
        "journals/2026-W53.md"
    );
    assert_eq!(
        path_for(Period::Month, d(2027, 1, 1), &c),
        "journals/2027-01.md"
    );
    c.weekly_folder = "Dziennik/Tygodnie/".into();
    c.weekly_file_format = "yyyy/'Tydzień' ww".into();
    c.monthly_folder = String::new(); // the notebook's root
    c.monthly_file_format = "MMMM yyyy".into();
    assert_eq!(
        path_for(Period::Week, d(2026, 11, 3), &c),
        "Dziennik/Tygodnie/2026/Tydzień 45.md"
    );
    assert_eq!(
        date_from_path(Period::Week, "Dziennik/Tygodnie/2026/Tydzień 45.md", &c),
        Some(d(2026, 11, 2))
    );
    assert!(date_from_path(Period::Week, "journals/2026-W45.md", &c).is_none());
    assert_eq!(
        path_for(Period::Month, d(2026, 11, 3), &c),
        "November 2026.md"
    );
    assert_eq!(
        date_from_path(Period::Month, "listopad 2026.md", &c),
        Some(d(2026, 11, 1))
    );
    assert_eq!(folder(Period::Week, &c), "Dziennik/Tygodnie");
    // An unusable format falls back to the default.
    c.weekly_file_format = "ww".into();
    assert_eq!(
        path_for(Period::Week, d(2026, 11, 3), &c),
        "Dziennik/Tygodnie/2026-W45.md"
    );
    assert_eq!(
        template_path(Period::Month, &PeriodicSettings::default()),
        "templates/monthly.md"
    );
}

#[test]
fn period_names() {
    assert_eq!(parse_period_name("week"), Some(Period::Week));
    assert_eq!(parse_period_name(" Tydzień "), Some(Period::Week));
    assert_eq!(parse_period_name("tygodniowa"), Some(Period::Week));
    assert_eq!(parse_period_name("MONTH"), Some(Period::Month));
    assert_eq!(parse_period_name("miesiąc"), Some(Period::Month));
    assert_eq!(parse_period_name("miesięczna"), Some(Period::Month));
    assert!(parse_period_name("day").is_none());
    assert!(parse_period_name("").is_none());
    assert_eq!(period_name(Period::Week), "week");
    assert_eq!(period_name(Period::Month), "month");
}

#[test]
fn labels() {
    assert_eq!(
        period_label(Period::Week, d(2026, 11, 3), UiLocale::Polish),
        "Tydzień 45 (2–8 listopada 2026)"
    );
    assert_eq!(
        period_label(Period::Week, d(2026, 11, 3), UiLocale::English),
        "Week 45 (Nov 2–8, 2026)"
    );
    assert_eq!(
        period_label(Period::Week, d(2026, 12, 10), UiLocale::German),
        "Woche 50 (7.–13. Dez. 2026)"
    );
    assert_eq!(
        period_label(Period::Week, d(2026, 10, 28), UiLocale::Polish),
        "Tydzień 44 (26 października – 1 listopada 2026)"
    );
    assert_eq!(
        period_label(Period::Week, d(2026, 10, 28), UiLocale::English),
        "Week 44 (Oct 26 – Nov 1, 2026)"
    );
    assert_eq!(
        period_label(Period::Week, d(2026, 12, 3), UiLocale::German),
        "Woche 49 (30. Nov. – 6. Dez. 2026)"
    );
    assert_eq!(
        period_label(Period::Week, d(2027, 1, 1), UiLocale::Polish),
        "Tydzień 53 (28 grudnia 2026 – 3 stycznia 2027)"
    );
    assert_eq!(
        period_label(Period::Week, d(2027, 1, 1), UiLocale::English),
        "Week 53 (Dec 28, 2026 – Jan 3, 2027)"
    );
    assert_eq!(
        period_label(Period::Week, d(2027, 1, 1), UiLocale::German),
        "Woche 53 (28. Dez. 2026 – 3. Jan. 2027)"
    );
    assert_eq!(
        period_label(Period::Month, d(2026, 11, 3), UiLocale::Polish),
        "Listopad 2026"
    );
    assert_eq!(
        period_label(Period::Month, d(2026, 11, 3), UiLocale::English),
        "November 2026"
    );
    assert_eq!(
        period_label(Period::Month, d(2026, 12, 10), UiLocale::German),
        "Dezember 2026"
    );
    assert_eq!(
        period_label(Period::Month, d(2026, 3, 10), UiLocale::German),
        "März 2026"
    );
    assert_eq!(
        period_label(Period::Month, d(2026, 6, 3), UiLocale::Polish),
        "Czerwiec 2026"
    );
}

#[test]
fn phrases() {
    let this_week = Some(d(2026, 11, 2));
    let rows: Vec<(&str, Period, &str, Option<Date>)> = vec![
        ("empty", Period::Week, "", this_week),
        ("ten tydzień", Period::Week, "ten tydzień", this_week),
        ("bez znaków", Period::Week, "TEN TYDZIEN", this_week),
        ("tydzień", Period::Week, "tydzień", this_week),
        ("this week", Period::Week, "this week", this_week),
        ("w tym tygodniu", Period::Week, "w tym tygodniu", this_week),
        (
            "przyszły tydzień",
            Period::Week,
            "przyszły tydzień",
            Some(d(2026, 11, 9)),
        ),
        (
            "w przyszłym tygodniu",
            Period::Week,
            "w przyszłym tygodniu",
            Some(d(2026, 11, 9)),
        ),
        ("next week", Period::Week, "next week", Some(d(2026, 11, 9))),
        (
            "zeszły tydzień",
            Period::Week,
            "zeszły tydzień",
            Some(d(2026, 10, 26)),
        ),
        (
            "poprzedni tydzień",
            Period::Week,
            "poprzedni  tydzień",
            Some(d(2026, 10, 26)),
        ),
        (
            "last week",
            Period::Week,
            "last week",
            Some(d(2026, 10, 26)),
        ),
        ("ISO", Period::Week, "2026-W53", Some(d(2026, 12, 28))),
        (
            "ISO lower, no dash",
            Period::Week,
            "2025w01",
            Some(d(2024, 12, 30)),
        ),
        (
            "Period::Week alone",
            Period::Week,
            "W10",
            Some(d(2026, 3, 2)),
        ),
        ("w with year", Period::Week, "w1 2027", Some(d(2027, 1, 4))),
        ("tydzień 45", Period::Week, "tydzień 45", this_week),
        ("tydz. 45 2026", Period::Week, "tydz. 45 2026", this_week),
        ("week 45, 2026", Period::Week, "week 45, 2026", this_week),
        ("week 53 of a 52-week year", Period::Week, "2027-W53", None),
        ("week 0", Period::Week, "W0", None),
        (
            "a day: its week",
            Period::Week,
            "2027-01-01",
            Some(d(2026, 12, 28)),
        ),
        ("jutro", Period::Week, "jutro", this_week),
        (
            "za 2 tygodnie",
            Period::Week,
            "za 2 tygodnie",
            Some(d(2026, 11, 16)),
        ),
        (
            "15 października",
            Period::Week,
            "15 października",
            Some(d(2027, 10, 11)),
        ),
        (
            "text around a date",
            Period::Week,
            "jutro albo kiedyś",
            None,
        ),
        ("nonsense", Period::Week, "żółw", None),
        (
            "ten miesiąc",
            Period::Month,
            "ten miesiąc",
            Some(d(2026, 11, 1)),
        ),
        (
            "bieżący miesiąc",
            Period::Month,
            "bieżący miesiąc",
            Some(d(2026, 11, 1)),
        ),
        (
            "this month",
            Period::Month,
            "This Month",
            Some(d(2026, 11, 1)),
        ),
        (
            "następny miesiąc",
            Period::Month,
            "następny miesiąc",
            Some(d(2026, 12, 1)),
        ),
        (
            "w przyszłym miesiącu",
            Period::Month,
            "w przyszłym miesiącu",
            Some(d(2026, 12, 1)),
        ),
        (
            "last month",
            Period::Month,
            "last month",
            Some(d(2026, 10, 1)),
        ),
        (
            "ubiegły miesiąc",
            Period::Month,
            "ubiegły miesiąc",
            Some(d(2026, 10, 1)),
        ),
        ("2026-11", Period::Month, "2026-11", Some(d(2026, 11, 1))),
        ("11.2026", Period::Month, "11.2026", Some(d(2026, 11, 1))),
        ("3/2027", Period::Month, "3/2027", Some(d(2027, 3, 1))),
        ("listopad", Period::Month, "listopad", Some(d(2026, 11, 1))),
        (
            "styczeń 2027",
            Period::Month,
            "styczeń 2027",
            Some(d(2027, 1, 1)),
        ),
        (
            "stycznia 2027",
            Period::Month,
            "stycznia 2027",
            Some(d(2027, 1, 1)),
        ),
        ("Nov 2025", Period::Month, "Nov 2025", Some(d(2025, 11, 1))),
        ("paź.", Period::Month, "paź.", Some(d(2026, 10, 1))),
        ("February", Period::Month, "February", Some(d(2026, 2, 1))),
        ("month 13", Period::Month, "2026-13", None),
        (
            "a day: its month",
            Period::Month,
            "2026-02-14",
            Some(d(2026, 2, 1)),
        ),
        ("pojutrze", Period::Month, "pojutrze", Some(d(2026, 11, 1))),
        (
            "a week word for a month",
            Period::Month,
            "ten tydzień",
            None,
        ),
        ("nonsense month", Period::Month, "smarch", None),
    ];
    let mut failures = Vec::new();
    for (name, period, phrase, start) in rows {
        let got = parse_period_phrase(
            period,
            phrase,
            &now(),
            Weekday::Monday,
            UiLocale::Polish,
            None,
        );
        if got != start {
            failures.push(format!("{name}: {phrase:?} → {got:?}, expected {start:?}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn phrase_with_vault_format() {
    let mut c = PeriodicSettings {
        weekly_file_format: "'Tydzień' ww yyyy".into(),
        ..PeriodicSettings::default()
    };
    assert_eq!(
        parse_period_phrase(
            Period::Week,
            "Tydzień 10 2026",
            &now(),
            Weekday::Monday,
            UiLocale::Polish,
            Some(&c)
        ),
        Some(d(2026, 3, 2))
    );
    c.monthly_file_format = "MMMM yyyy".into();
    assert_eq!(
        parse_period_phrase(
            Period::Month,
            "październik 2026",
            &now(),
            Weekday::Monday,
            UiLocale::Polish,
            Some(&c)
        ),
        Some(d(2026, 10, 1))
    );
    // (The C++'s invalid "now": a date outside 1–9999 here.)
    let year0 = Now::floating(d(0, 6, 1).at(10, 0, 0, 0));
    assert!(
        parse_period_phrase(
            Period::Week,
            "x",
            &year0,
            Weekday::Monday,
            UiLocale::Polish,
            None
        )
        .is_none()
    );
}
