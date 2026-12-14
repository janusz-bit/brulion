//! Ported from tests/core/dates/tst_dates.cpp (every row): local dates, names, languages,
//! vocabulary, human formats and query date expressions. "Today" is Wednesday 14 October 2026.

use brulion_dates::vocabulary::{
    ALL_LANGS, MonthWord, WeekdayWord, collapse_spaces, lookup_month, lookup_weekday, number_words,
    ordinal_words, phrase_alternation,
};
use brulion_dates::*;
use std::cmp::Ordering;
use std::collections::HashSet;

fn date(y: i16, m: i8, d: i8) -> Date {
    Date::new(y, m, d).unwrap()
}

fn today() -> Date {
    date(2026, 10, 14)
}

fn d(iso: &str) -> Date {
    parse_iso_date(iso).unwrap()
}

fn spec(text: &str) -> Option<DateSpec> {
    parse_date_spec(text)
}

fn describe(e: Option<DateExpr>) -> String {
    match e {
        None => "null".into(),
        Some(DateExpr::Range(r)) => format!("{}..{}", iso_date(r.from), iso_date(r.to)),
        Some(DateExpr::Special(SpecialDate::Overdue)) => "overdue".into(),
        Some(DateExpr::Special(SpecialDate::None)) => "none".into(),
        Some(DateExpr::Special(SpecialDate::Any)) => "any".into(),
    }
}

fn expr_at(text: &str, today: Date, week_start: Weekday) -> String {
    describe(resolve_date_expr(text, today, week_start))
}

fn expr(text: &str) -> String {
    expr_at(text, today(), Weekday::Monday)
}

fn day_range(iso: &str) -> String {
    format!("{iso}..{iso}")
}

#[test]
fn parse_date_spec_rows() {
    let rows: &[(&str, &str, &str)] = &[
        ("date", "2026-10-14", "2026-10-14"),
        ("space", "2026-10-14 18:30", "2026-10-14 18:30"),
        ("T", "2026-10-14T18:30", "2026-10-14 18:30"),
        ("one-digit hour", "2026-10-15 9:05", "2026-10-15 09:05"),
        ("seconds", "2026-10-15T09:00:59", "2026-10-15 09:00"),
        ("fraction", "2026-10-15T09:00:59.123", "2026-10-15 09:00"),
        ("whitespace", "  2026-10-15   18:30 ", "2026-10-15 18:30"),
        ("leap day", "2028-02-29", "2028-02-29"),
        ("small year kept literal", "0099-03-01", "0099-03-01"),
        ("last day", "9999-12-31 23:59", "9999-12-31 23:59"),
        ("empty", "", "null"),
        ("Feb 30", "2026-02-30", "null"),
        ("month 13", "2026-13-01", "null"),
        ("polish order", "14.10.2026", "null"),
        ("hour 25", "2026-10-14T25:00", "null"),
        ("hour 24", "2026-10-15 24:00", "null"),
        ("minute 60", "2026-10-15 10:60", "null"),
        ("word", "jutro", "null"),
        ("short month", "2026-1-01", "null"),
        ("no minutes", "2026-10-14T9", "null"),
        ("trailing junk", "2026-10-14 18:30x", "null"),
        ("year 0", "0000-01-01", "null"),
        ("bad seconds", "2026-10-14 18:30:5", "null"),
        ("glued", "2026-10-1418:30", "null"),
    ];
    for (name, input, expected) in rows {
        let got = parse_date_spec(input).map_or("null".to_string(), |s| s.to_string());
        assert_eq!(got, *expected, "{name}");
    }
}

#[test]
fn parse_iso_date_rows() {
    let rows: &[(&str, &str, bool)] = &[
        ("plain", "2026-10-14", true),
        ("leap", "2028-02-29", true),
        ("not leap", "2026-02-29", false),
        ("century", "2100-02-29", false),
        ("400", "2000-02-29", true),
        ("month 13", "2026-13-01", false),
        ("month 0", "2026-00-10", false),
        ("Apr 31", "2026-04-31", false),
        ("short", "2026-1-01", false),
        ("space", " 2026-10-14", false),
        ("date-time", "2026-10-14T09:00", false),
        ("empty", "", false),
        ("unicode digits", "٢٠٢٦-10-14", false),
    ];
    for (name, input, valid) in rows {
        assert_eq!(parse_iso_date(input).is_some(), *valid, "{name}");
    }
}

#[test]
fn parse_clock_time_rows() {
    let rows: &[(&str, &str, &str)] = &[
        ("HH:mm", "09:30", "09:30"),
        ("H:mm", "9:30", "09:30"),
        ("max", "23:59", "23:59"),
        ("spaces", " 7:05 ", "07:05"),
        ("minute 60", "23:60", ""),
        ("hour 24", "24:00", ""),
        ("word", "rano", ""),
        ("one-digit minute", "7:5", ""),
        ("three-digit hour", "123:00", ""),
        ("seconds", "09:30:00", ""),
    ];
    for (name, input, expected) in rows {
        assert_eq!(
            parse_clock_time(input).map(clock_time).unwrap_or_default(),
            *expected,
            "{name}"
        );
    }
}

#[test]
fn supported_range() {
    assert!(is_supported_date(date(1, 1, 1)));
    assert!(is_supported_date(date(9999, 12, 31)));
    // (jiff ends at 9999; QDate(10000, 1, 1) is the C++'s row: unrepresentable here.)
    assert!(make_date(10000, 1, 1).is_none());
    assert!(!is_supported_date(date(-1, 12, 31)));
    assert!(!is_supported_date(date(0, 12, 31)));
}

#[test]
fn compare_date_specs_rows() {
    let s = |t: &str| spec(t).unwrap();
    assert_eq!(
        compare_date_specs(&s("2026-10-14"), &s("2026-10-15")),
        Ordering::Less
    );
    assert_eq!(
        compare_date_specs(&s("2026-10-15"), &s("2026-10-14")),
        Ordering::Greater
    );
    assert_eq!(
        compare_date_specs(&s("2026-10-14"), &s("2026-10-14")),
        Ordering::Equal
    );
    assert_eq!(
        compare_date_specs(&s("2026-10-14"), &s("2026-10-14 00:00")),
        Ordering::Less
    );
    assert_eq!(
        compare_date_specs(&s("2026-10-14 00:00"), &s("2026-10-14")),
        Ordering::Greater
    );
    assert_eq!(
        compare_date_specs(&s("2026-10-14 09:00"), &s("2026-10-14 18:00")),
        Ordering::Less
    );
    assert_eq!(
        compare_date_specs(&s("2026-10-14 23:59"), &s("2026-10-15")),
        Ordering::Less
    );
    assert_eq!(
        compare_date_specs(&s("2026-10-14 09:00"), &s("2026-10-14T09:00")),
        Ordering::Equal
    );
    // Invalid (missing) specs sort last.
    let mut list = vec![
        None,
        spec("2026-10-15"),
        spec("2026-10-14 10:00"),
        spec("2026-10-14"),
    ];
    list.sort_by(|a, b| compare_optional_date_specs(a.as_ref(), b.as_ref()));
    assert_eq!(
        list,
        vec![
            spec("2026-10-14"),
            spec("2026-10-14 10:00"),
            spec("2026-10-15"),
            None
        ]
    );
    assert_eq!(compare_optional_date_specs(None, None), Ordering::Equal);
}

#[test]
fn week_boundaries() {
    let rows: &[(&str, &str, i64, &str, &str)] = &[
        ("wed, monday", "2026-10-14", 1, "2026-10-12", "2026-10-18"),
        ("sun, monday", "2026-10-18", 1, "2026-10-12", "2026-10-18"),
        ("mon, monday", "2026-10-12", 1, "2026-10-12", "2026-10-18"),
        ("wed, sunday", "2026-10-14", 7, "2026-10-11", "2026-10-17"),
        ("sun, sunday", "2026-10-18", 7, "2026-10-18", "2026-10-24"),
        ("wed, saturday", "2026-10-14", 6, "2026-10-10", "2026-10-16"),
        ("across year", "2027-01-01", 1, "2026-12-28", "2027-01-03"),
        ("zero = sunday", "2026-10-14", 0, "2026-10-11", "2026-10-17"),
    ];
    for (name, day, start, first, last) in rows {
        let ws = sanitize_week_start(*start);
        assert_eq!(start_of_week(d(day), ws), Some(d(first)), "{name}");
        assert_eq!(end_of_week(d(day), ws), Some(d(last)), "{name}");
    }
}

#[test]
fn month_boundaries() {
    assert_eq!(start_of_month(d("2026-10-14")), d("2026-10-01"));
    assert_eq!(end_of_month(d("2026-10-14")), d("2026-10-31"));
    assert_eq!(end_of_month(d("2028-02-03")), d("2028-02-29"));
    assert_eq!(end_of_month(d("2026-02-03")), d("2026-02-28"));
    assert_eq!(end_of_month(d("2026-04-30")), d("2026-04-30"));
}

#[test]
fn sanitize_week_start_rows() {
    assert_eq!(sanitize_week_start(1), Weekday::Monday);
    assert_eq!(sanitize_week_start(0), Weekday::Sunday);
    assert_eq!(sanitize_week_start(7), Weekday::Sunday);
    assert_eq!(sanitize_week_start(6), Weekday::Saturday);
    for bad in [-1, 8, 42, -3] {
        assert_eq!(sanitize_week_start(bad), Weekday::Monday, "{bad}");
    }
}

#[test]
fn weekday_names() {
    assert_eq!(polish_weekday_name(3, NameForm::Nominative), "środa");
    assert_eq!(polish_weekday_name(3, NameForm::Accusative), "środę");
    assert_eq!(polish_weekday_name(3, NameForm::Genitive), "środy");
    assert_eq!(polish_weekday_name(3, NameForm::Short), "śr");
    assert_eq!(polish_weekday_name(7, NameForm::Accusative), "niedzielę");
    assert_eq!(polish_weekday_name(1, NameForm::Genitive), "poniedziałku");
    assert_eq!(polish_weekday_name(5, NameForm::Short), "pt");
    assert_eq!(
        weekday_name(5, UiLocale::Polish, NameForm::Nominative),
        "piątek"
    );
    assert_eq!(
        weekday_name(3, UiLocale::English, NameForm::Nominative),
        "Wednesday"
    );
    assert_eq!(
        weekday_name(3, UiLocale::English, NameForm::Genitive),
        "Wednesday"
    );
    assert_eq!(weekday_name(7, UiLocale::English, NameForm::Short), "Sun");
    assert_eq!(weekday_name(0, UiLocale::English, NameForm::Nominative), "");
    assert_eq!(polish_weekday_name(8, NameForm::Nominative), "");
    assert_eq!(
        weekday_name(3, UiLocale::German, NameForm::Nominative),
        "Mittwoch"
    );
    assert_eq!(
        weekday_name(3, UiLocale::German, NameForm::Accusative),
        "Mittwoch"
    );
    assert_eq!(weekday_name(4, UiLocale::German, NameForm::Short), "Do.");
    assert_eq!(
        weekday_name(7, UiLocale::German, NameForm::Nominative),
        "Sonntag"
    );
    assert_eq!(weekday_name(8, UiLocale::German, NameForm::Nominative), "");
}

#[test]
fn month_names() {
    assert_eq!(polish_month_name(10, NameForm::Nominative), "październik");
    assert_eq!(polish_month_name(10, NameForm::Genitive), "października");
    assert_eq!(polish_month_name(10, NameForm::Accusative), "październik");
    assert_eq!(polish_month_name(10, NameForm::Short), "paź");
    assert_eq!(polish_month_name(9, NameForm::Genitive), "września");
    assert_eq!(
        month_name(5, UiLocale::English, NameForm::Nominative),
        "May"
    );
    assert_eq!(month_name(10, UiLocale::English, NameForm::Short), "Oct");
    assert_eq!(month_name(13, UiLocale::English, NameForm::Short), "");
    assert_eq!(month_name(0, UiLocale::Polish, NameForm::Nominative), "");
    assert_eq!(
        month_name(3, UiLocale::German, NameForm::Nominative),
        "März"
    );
    assert_eq!(
        month_name(10, UiLocale::German, NameForm::Genitive),
        "Oktober"
    );
    assert_eq!(month_name(10, UiLocale::German, NameForm::Short), "Okt.");
    assert_eq!(month_name(5, UiLocale::German, NameForm::Short), "Mai");
    assert_eq!(month_name(13, UiLocale::German, NameForm::Nominative), "");
}

#[test]
fn long_date_rows() {
    let (pl, en, de) = (UiLocale::Polish, UiLocale::English, UiLocale::German);
    let rows = [
        ("pl", date(2026, 10, 27), pl, "wtorek, 27 października 2026"),
        (
            "pl, genitive of a soft month",
            date(2026, 3, 1),
            pl,
            "niedziela, 1 marca 2026",
        ),
        (
            "pl, diacritics",
            date(2027, 9, 15),
            pl,
            "środa, 15 września 2027",
        ),
        (
            "pl, February 29",
            date(2028, 2, 29),
            pl,
            "wtorek, 29 lutego 2028",
        ),
        ("en", date(2026, 10, 27), en, "Tuesday, October 27, 2026"),
        (
            "en, January 1",
            date(2027, 1, 1),
            en,
            "Friday, January 1, 2027",
        ),
        ("de", date(2026, 10, 27), de, "Dienstag, 27. Oktober 2026"),
        ("de, Umlaut", date(2026, 3, 1), de, "Sonntag, 1. März 2026"),
    ];
    for (name, day, locale, expected) in rows {
        assert_eq!(long_date(day, locale), expected, "{name}");
    }
    // (The C++'s invalid dates, "2026-02-30" among them, cannot be made here.)
    assert!(make_date(2026, 2, 30).is_none());
}

#[test]
fn english_ordinal_rows() {
    let got: Vec<String> = [1, 2, 3, 4, 11, 12, 13, 21, 22, 23, 31, 101, 111, 112]
        .map(english_ordinal)
        .to_vec();
    assert_eq!(
        got,
        [
            "1st", "2nd", "3rd", "4th", "11th", "12th", "13th", "21st", "22nd", "23rd", "31st",
            "101st", "111th", "112th"
        ]
    );
}

#[test]
fn polish_plural_rows() {
    let rows: &[(&str, i64, &str)] = &[
        ("1", 1, "tydzień"),
        ("2", 2, "tygodnie"),
        ("4", 4, "tygodnie"),
        ("5", 5, "tygodni"),
        ("0", 0, "tygodni"),
        ("12", 12, "tygodni"),
        ("14", 14, "tygodni"),
        ("22", 22, "tygodnie"),
        ("25", 25, "tygodni"),
        ("104", 104, "tygodnie"),
        ("112", 112, "tygodni"),
    ];
    for (name, n, expected) in rows {
        assert_eq!(
            polish_plural(*n, "tydzień", "tygodnie", "tygodni"),
            *expected,
            "{name}"
        );
    }
}

#[test]
fn language_codes() {
    let rows: &[(&str, &str, &str, bool)] = &[
        ("en", "en", "en", true),
        ("pl", "pl", "pl", true),
        ("PL", "PL", "pl", true),
        ("pl-PL", "pl-PL", "pl", true),
        ("pl_PL", "pl_PL", "pl", true),
        ("de", "de", "de", true),
        ("de-AT", "de-AT", "de", true),
        ("de_CH.UTF-8", "de_CH.UTF-8", "de", true),
        ("en_GB", "en_GB", "en", true),
        (" pl ", " pl ", "pl", true),
        ("empty", "", "en", false),
        ("xx", "xx", "en", false),
        ("plx", "plx", "en", false),
        ("p", "p", "en", false),
        ("C", "C", "en", false),
    ];
    for (name, code, language, known) in rows {
        assert_eq!(language_code(ui_locale_or(code)), *language, "{name}");
        assert_eq!(ui_locale_for(code).is_some(), *known, "{name}");
        assert_eq!(ui_language(code), *language, "{name}");
    }
}

#[test]
fn ui_language_ignores_the_system() {
    // (There is no system locale here at all; the rows that matter of the C++ test.)
    assert_eq!(ui_language(""), "en");
    assert_eq!(ui_language("pl"), "pl");
    assert_eq!(ui_language("Polski"), "en");
}

#[test]
fn languages_listed() {
    assert_eq!(ui_locales()[0], UiLocale::English);
    let codes: Vec<&str> = ui_locales().iter().map(|&l| language_code(l)).collect();
    for locale in ui_locales() {
        assert_eq!(ui_locale_for(language_code(locale)), Some(locale));
        assert!(!language_name(locale).is_empty());
    }
    assert!(codes.contains(&"en") && codes.contains(&"pl") && codes.contains(&"de"));
    assert_eq!(codes.iter().collect::<HashSet<_>>().len(), codes.len());
    assert_eq!(language_name(UiLocale::Polish), "Polski");
    assert_eq!(language_name(UiLocale::English), "English");
    assert_eq!(qt_locale_name(UiLocale::Polish), "pl_PL");
    assert_eq!(qt_locale_name(UiLocale::English), "en_US");
    assert_eq!(language_name(UiLocale::German), "Deutsch");
    assert_eq!(qt_locale_name(UiLocale::German), "de_DE");
    assert!(decimal_comma(UiLocale::German));
    assert!(decimal_comma(UiLocale::Polish));
    assert!(!decimal_comma(UiLocale::English));
}

#[test]
fn vocabulary_weekdays() {
    assert_eq!(
        lookup_weekday("srode", ALL_LANGS),
        Some(WeekdayWord {
            day: 3,
            abbr: false,
            plural: false
        })
    );
    assert_eq!(lookup_weekday("niedziele", ALL_LANGS).unwrap().day, 7);
    assert_eq!(
        lookup_weekday("pt", ALL_LANGS),
        Some(WeekdayWord {
            day: 5,
            abbr: true,
            plural: false
        })
    );
    assert_eq!(
        lookup_weekday("poniedzialki", ALL_LANGS),
        Some(WeekdayWord {
            day: 1,
            abbr: false,
            plural: true
        })
    );
    assert_eq!(lookup_weekday("thurs", ALL_LANGS).unwrap().day, 4);
    assert!(lookup_weekday("środę", ALL_LANGS).is_none());
    assert!(lookup_weekday("", ALL_LANGS).is_none());
}

#[test]
fn vocabulary_months() {
    assert_eq!(
        lookup_month("pazdziernika", ALL_LANGS),
        Some(MonthWord {
            month: 10,
            english: false,
            abbr: false
        })
    );
    assert_eq!(
        lookup_month("paz", ALL_LANGS),
        Some(MonthWord {
            month: 10,
            english: false,
            abbr: true
        })
    );
    assert_eq!(
        lookup_month("oct", ALL_LANGS),
        Some(MonthWord {
            month: 10,
            english: true,
            abbr: true
        })
    );
    assert_eq!(lookup_month("maj", ALL_LANGS).unwrap().month, 5);
    assert_eq!(lookup_month("may", ALL_LANGS).unwrap().month, 5);
    assert_eq!(lookup_month("sept", ALL_LANGS).unwrap().month, 9);
    assert!(lookup_month("constructor", ALL_LANGS).is_none());
}

#[test]
fn vocabulary_helpers() {
    assert_eq!(
        phrase_alternation(&["rano", "w nocy", "po poludniu"]),
        r"po\s+poludniu|w\s+nocy|rano"
    );
    assert_eq!(collapse_spaces("w \t ciagu  godziny"), "w ciagu godziny");
    assert_eq!(collapse_spaces(" a "), " a ");
    assert_eq!(number_words(ALL_LANGS)["dwie"], 2);
    assert_eq!(ordinal_words(ALL_LANGS)["other"], 2);
}

fn human_rows(rows: &[(&str, &str, &str)], locale: UiLocale) {
    for (name, input, expected) in rows {
        assert_eq!(
            format_human(&spec(input).unwrap(), locale, Some(today())),
            *expected,
            "{name}"
        );
    }
}

#[test]
fn format_human_polish() {
    human_rows(
        &[
            ("today", "2026-10-14", "dziś"),
            ("tomorrow", "2026-10-15", "jutro"),
            ("yesterday", "2026-10-13", "wczoraj"),
            ("today time", "2026-10-14 09:00", "dziś 09:00"),
            ("tomorrow time", "2026-10-15 18:30", "jutro 18:30"),
            ("yesterday time", "2026-10-13 23:59", "wczoraj 23:59"),
            ("fri", "2026-10-16", "pt 16 paź"),
            ("sat", "2026-10-17", "sob 17 paź"),
            ("sun", "2026-10-18", "nd 18 paź"),
            ("mon", "2026-10-19", "pn 19 paź"),
            ("tue", "2026-10-20", "wt 20 paź"),
            ("wed", "2026-10-21", "śr 21 paź"),
            ("thu", "2026-10-22", "czw 22 paź"),
            ("fri time", "2026-10-16 09:00", "pt 16 paź 09:00"),
            ("january", "2026-01-05", "pn 5 sty"),
            ("may", "2026-05-01", "pt 1 maj"),
            ("next year", "2027-10-17", "17 paź 2027"),
            ("last year", "2025-12-31", "31 gru 2025"),
            ("next year time", "2027-01-01 00:30", "1 sty 2027 00:30"),
        ],
        UiLocale::Polish,
    );
}

#[test]
fn format_human_english() {
    human_rows(
        &[
            ("today", "2026-10-14", "today"),
            ("tomorrow", "2026-10-15", "tomorrow"),
            ("yesterday", "2026-10-13", "yesterday"),
            ("today time", "2026-10-14 09:00", "today 09:00"),
            ("fri", "2026-10-16", "Fri, Oct 16"),
            ("sat time", "2026-10-17 18:30", "Sat, Oct 17 18:30"),
            ("next year", "2027-10-17", "Oct 17, 2027"),
            ("september", "2026-09-01", "Tue, Sep 1"),
        ],
        UiLocale::English,
    );
}

#[test]
fn format_human_german() {
    human_rows(
        &[
            ("today", "2026-10-14", "heute"),
            ("tomorrow", "2026-10-15", "morgen"),
            ("yesterday", "2026-10-13", "gestern"),
            ("today time", "2026-10-14 09:00", "heute 09:00"),
            ("fri", "2026-10-16", "Fr., 16. Okt."),
            ("sat time", "2026-10-17 18:30", "Sa., 17. Okt. 18:30"),
            ("next year", "2027-10-17", "17. Okt. 2027"),
            ("march", "2027-03-02", "2. März 2027"),
            ("may", "2026-05-01", "Fr., 1. Mai"),
        ],
        UiLocale::German,
    );
}

#[test]
fn format_human_edges() {
    let new_years_eve = date(2026, 12, 31);
    let s = |t: &str| spec(t).unwrap();
    assert_eq!(
        format_human(&s("2027-01-01"), UiLocale::Polish, Some(new_years_eve)),
        "jutro"
    );
    assert_eq!(
        format_human(&s("2027-01-02"), UiLocale::Polish, Some(new_years_eve)),
        "2 sty 2027"
    );
    assert_eq!(
        format_human(&s("2026-10-14"), UiLocale::Polish, None),
        "14 paź 2026"
    );
    assert_eq!(
        format_human(&s("2026-10-16 09:00"), UiLocale::English, None),
        "Oct 16, 2026 09:00"
    );
}

#[test]
fn format_date_short_rows() {
    assert_eq!(
        format_date_short(d("2026-10-14"), UiLocale::Polish, Some(2026)),
        "śr 14 paź"
    );
    assert_eq!(
        format_date_short(d("2026-10-14"), UiLocale::English, None),
        "Wed, Oct 14"
    );
    assert_eq!(
        format_date_short(d("2026-10-14"), UiLocale::English, Some(2025)),
        "Oct 14, 2026"
    );
    assert_eq!(
        format_date_short(d("2026-10-18"), UiLocale::Polish, Some(2026)),
        "nd 18 paź"
    );
    assert_eq!(
        format_date_short(d("2026-09-30"), UiLocale::Polish, Some(2027)),
        "30 wrz 2026"
    );
}

#[test]
fn format_date_with_weekday_rows() {
    assert_eq!(
        format_date_with_weekday(d("2026-10-16"), UiLocale::Polish, 2026),
        "pt, 16 paź"
    );
    assert_eq!(
        format_date_with_weekday(d("2026-10-16"), UiLocale::English, 2026),
        "Fri, Oct 16"
    );
    assert_eq!(
        format_date_with_weekday(d("2027-10-15"), UiLocale::Polish, 2026),
        "pt, 15 paź 2027"
    );
    assert_eq!(
        format_date_with_weekday(d("2027-10-15"), UiLocale::English, 2026),
        "Fri, Oct 15, 2027"
    );
    assert_eq!(
        format_date_with_weekday(d("2026-10-16"), UiLocale::German, 2026),
        "Fr., 16. Okt."
    );
    assert_eq!(
        format_date_with_weekday(d("2027-10-15"), UiLocale::German, 2026),
        "Fr., 15. Okt. 2027"
    );
}

#[test]
fn relative_day_words() {
    let words = |l| [-2, -1, 0, 1, 2].map(|n| relative_day_word(n, l));
    assert_eq!(
        words(UiLocale::German),
        ["", "gestern", "heute", "morgen", ""]
    );
    assert_eq!(
        words(UiLocale::Polish),
        ["", "wczoraj", "dziś", "jutro", ""]
    );
    assert_eq!(
        words(UiLocale::English),
        ["", "yesterday", "today", "tomorrow", ""]
    );
}

#[test]
fn resolve_date_expr_rows() {
    let rows: Vec<(&str, &str, String)> = vec![
        ("today", "today", day_range("2026-10-14")),
        ("tomorrow", "tomorrow", day_range("2026-10-15")),
        ("yesterday", "yesterday", day_range("2026-10-13")),
        ("dziś", "dziś", day_range("2026-10-14")),
        ("dzis", "dzis", day_range("2026-10-14")),
        ("dzisiaj", "dzisiaj", day_range("2026-10-14")),
        ("DZIŚ", "DZIŚ", day_range("2026-10-14")),
        ("jutro", "jutro", day_range("2026-10-15")),
        ("wczoraj", "wczoraj", day_range("2026-10-13")),
        ("pojutrze", "pojutrze", day_range("2026-10-16")),
        ("przedwczoraj", "przedwczoraj", day_range("2026-10-12")),
        ("iso", "2026-10-20", day_range("2026-10-20")),
        ("iso T", "2026-10-20T09:00", day_range("2026-10-20")),
        ("iso space", "2026-10-20 09:00", day_range("2026-10-20")),
        ("+7d", "+7d", day_range("2026-10-21")),
        ("-2d", "-2d", day_range("2026-10-12")),
        ("7d", "7d", day_range("2026-10-21")),
        ("+7", "+7", day_range("2026-10-21")),
        ("-2w", "-2w", day_range("2026-09-30")),
        ("+2t", "+2t", day_range("2026-10-28")),
        ("+1m", "+1m", day_range("2026-11-14")),
        ("+1y", "+1y", day_range("2027-10-14")),
        ("+1r", "+1r", day_range("2027-10-14")),
        ("+0d", "+0d", day_range("2026-10-14")),
        ("+3 dni", "+3 dni", day_range("2026-10-17")),
        ("+2 tygodnie", "+2 tygodnie", day_range("2026-10-28")),
        (
            "this-week",
            "this-week",
            "2026-10-12..2026-10-18".to_string(),
        ),
        (
            "next-week",
            "next-week",
            "2026-10-19..2026-10-25".to_string(),
        ),
        (
            "last-week",
            "last-week",
            "2026-10-05..2026-10-11".to_string(),
        ),
        (
            "this-month",
            "this-month",
            "2026-10-01..2026-10-31".to_string(),
        ),
        (
            "next-month",
            "next-month",
            "2026-11-01..2026-11-30".to_string(),
        ),
        (
            "last-month",
            "last-month",
            "2026-09-01..2026-09-30".to_string(),
        ),
        (
            "this-year",
            "this-year",
            "2026-01-01..2026-12-31".to_string(),
        ),
        (
            "next-year",
            "next-year",
            "2027-01-01..2027-12-31".to_string(),
        ),
        (
            "last-year",
            "last-year",
            "2025-01-01..2025-12-31".to_string(),
        ),
        ("week", "week", "2026-10-12..2026-10-18".to_string()),
        (
            "this week",
            "this week",
            "2026-10-12..2026-10-18".to_string(),
        ),
        (
            "THIS_WEEK",
            "THIS_WEEK",
            "2026-10-12..2026-10-18".to_string(),
        ),
        (
            "ten-tydzień",
            "ten-tydzień",
            "2026-10-12..2026-10-18".to_string(),
        ),
        (
            "ten tydzien",
            "ten tydzien",
            "2026-10-12..2026-10-18".to_string(),
        ),
        (
            "tydzień-następny",
            "tydzień-następny",
            "2026-10-19..2026-10-25".to_string(),
        ),
        (
            "następny-tydzień",
            "następny-tydzień",
            "2026-10-19..2026-10-25".to_string(),
        ),
        (
            "przyszły-tydzień",
            "przyszły-tydzień",
            "2026-10-19..2026-10-25".to_string(),
        ),
        (
            "zeszły-tydzień",
            "zeszły-tydzień",
            "2026-10-05..2026-10-11".to_string(),
        ),
        (
            "ten-miesiąc",
            "ten-miesiąc",
            "2026-10-01..2026-10-31".to_string(),
        ),
        (
            "następny-miesiąc",
            "następny-miesiąc",
            "2026-11-01..2026-11-30".to_string(),
        ),
        ("ten-rok", "ten-rok", "2026-01-01..2026-12-31".to_string()),
        (
            "today..+7d",
            "today..+7d",
            "2026-10-14..2026-10-21".to_string(),
        ),
        (
            "today .. next-week",
            "today .. next-week",
            "2026-10-14..2026-10-25".to_string(),
        ),
        (
            "+7d..today",
            "+7d..today",
            "2026-10-14..2026-10-21".to_string(),
        ),
        (
            "iso range",
            "2026-10-01..2026-10-31",
            "2026-10-01..2026-10-31".to_string(),
        ),
        ("overdue", "overdue", "overdue".to_string()),
        ("zaległe", "zaległe", "overdue".to_string()),
        ("zalegle", "zalegle", "overdue".to_string()),
        ("none", "none", "none".to_string()),
        ("brak", "brak", "none".to_string()),
        ("any", "any", "any".to_string()),
        ("dowolna", "dowolna", "any".to_string()),
        ("ANY", "ANY", "any".to_string()),
    ];
    for (name, input, expected) in rows {
        assert_eq!(expr(input), expected, "{name}");
    }
    for bad in [
        "",
        "   ",
        "someday",
        "7",
        "+7q",
        "2026-13-01",
        "2026-02-30",
        "this-decade",
        "next-next-week",
        "constructor",
        "toString",
        "a..b..c",
        "today..",
        "..today",
        "overdue..today",
    ] {
        assert_eq!(expr(bad), "null", "null: '{bad}'");
    }
}

#[test]
fn resolve_date_expr_week_start() {
    assert_eq!(
        expr_at("this-week", today(), Weekday::Sunday),
        "2026-10-11..2026-10-17"
    );
    assert_eq!(
        expr_at("next-week", today(), Weekday::Sunday),
        "2026-10-18..2026-10-24"
    );
    assert_eq!(
        expr_at("this-week", today(), sanitize_week_start(0)),
        "2026-10-11..2026-10-17"
    );
    assert_eq!(
        expr_at("next-week", today(), sanitize_week_start(0)),
        "2026-10-18..2026-10-24"
    );
}

#[test]
fn resolve_date_expr_boundaries() {
    let jan31 = date(2026, 1, 31);
    assert_eq!(
        expr_at("next-month", jan31, Weekday::Monday),
        "2026-02-01..2026-02-28"
    );
    assert_eq!(
        expr_at("last-month", jan31, Weekday::Monday),
        "2025-12-01..2025-12-31"
    );
    assert_eq!(
        expr_at("+1m", jan31, Weekday::Monday),
        day_range("2026-02-28")
    );
    let sunday = date(2026, 10, 18);
    assert_eq!(
        expr_at("this-week", sunday, Weekday::Monday),
        "2026-10-12..2026-10-18"
    );
    assert_eq!(
        expr_at("this-week", sunday, Weekday::Sunday),
        "2026-10-18..2026-10-24"
    );
    // (The C++'s invalid "today" is a date outside 1–9999 here.)
    assert_eq!(expr_at("today", date(0, 6, 1), Weekday::Monday), "null");
    assert_eq!(
        expr_at("overdue", date(0, 6, 1), Weekday::Monday),
        "overdue"
    );
}

#[test]
fn resolve_date_expr_range() {
    assert_eq!(expr("+9999y"), "null");
    assert_eq!(expr("+99999999999999999999d"), "null");
    assert_eq!(expr("-3000y"), "null");
    assert_eq!(expr("today..+9999y"), "null");
    assert_eq!(expr("+7973y"), day_range("9999-10-14"));
    let last_day = date(9999, 12, 31);
    assert_eq!(expr_at("tomorrow", last_day, Weekday::Monday), "null");
    assert_eq!(expr_at("next-week", last_day, Weekday::Monday), "null");
    assert_eq!(expr_at("next-year", last_day, Weekday::Monday), "null");
    assert_eq!(
        expr_at("today", last_day, Weekday::Monday),
        day_range("9999-12-31")
    );
    assert_eq!(
        expr_at("this-year", last_day, Weekday::Monday),
        "9999-01-01..9999-12-31"
    );
}

#[test]
fn resolve_date_expr_linear() {
    let start = std::time::Instant::now();
    assert_eq!(expr(&format!("a{}b", " ".repeat(40_000))), "null");
    assert_eq!(
        expr(&format!(
            "today{}..{}+7d",
            " ".repeat(40_000),
            " ".repeat(40_000)
        )),
        "2026-10-14..2026-10-21"
    );
    assert!(start.elapsed().as_secs() < 5);
}

#[test]
fn date_range_contains() {
    let r = DateRange {
        from: d("2026-10-12"),
        to: d("2026-10-18"),
    };
    assert!(r.contains(d("2026-10-12")));
    assert!(r.contains(d("2026-10-18")));
    assert!(!r.contains(d("2026-10-19")));
}

#[test]
fn date_spec_display() {
    assert_eq!(DateSpec::day(date(99, 3, 1)).to_string(), "0099-03-01");
    assert_eq!(
        DateSpec::new(date(2026, 10, 14), make_time(9, 5)).to_string(),
        "2026-10-14 09:05"
    );
}

#[test]
fn resolve_date_expr_german_and_weekdays() {
    let rows: Vec<(&str, &str, String)> = vec![
        // German day words (umlauts, ASCII transliterations, uppercase, NFD)
        ("heute", "heute", day_range("2026-10-14")),
        ("HEUTE", "HEUTE", day_range("2026-10-14")),
        ("morgen", "morgen", day_range("2026-10-15")),
        ("gestern", "gestern", day_range("2026-10-13")),
        ("übermorgen", "übermorgen", day_range("2026-10-16")),
        ("ubermorgen", "ubermorgen", day_range("2026-10-16")),
        ("uebermorgen", "uebermorgen", day_range("2026-10-16")),
        ("ÜBERMORGEN", "ÜBERMORGEN", day_range("2026-10-16")),
        (
            "NFD übermorgen",
            "u\u{0308}bermorgen",
            day_range("2026-10-16"),
        ),
        ("vorgestern", "vorgestern", day_range("2026-10-12")),
        // German special keywords
        ("überfällig", "überfällig", "overdue".into()),
        ("uberfallig", "uberfallig", "overdue".into()),
        ("ueberfaellig", "ueberfaellig", "overdue".into()),
        ("uberfaellig", "uberfaellig", "overdue".into()),
        ("ueberfallig", "ueberfallig", "overdue".into()),
        ("ÜBERFÄLLIG", "ÜBERFÄLLIG", "overdue".into()),
        (
            "NFD überfällig",
            "u\u{0308}berfa\u{0308}llig",
            "overdue".into(),
        ),
        ("überfällige", "überfällige", "overdue".into()),
        ("ueberfaellige", "ueberfaellige", "overdue".into()),
        ("verspätet", "verspätet", "overdue".into()),
        ("verspaetet", "verspaetet", "overdue".into()),
        ("keine", "keine", "none".into()),
        ("kein", "kein", "none".into()),
        ("keines", "keines", "none".into()),
        ("keiner", "keiner", "none".into()),
        ("ohne", "ohne", "none".into()),
        ("KEINE", "KEINE", "none".into()),
        ("beliebig", "beliebig", "any".into()),
        ("beliebige", "beliebige", "any".into()),
        ("beliebiges", "beliebiges", "any".into()),
        ("vorhanden", "vorhanden", "any".into()),
        ("jedes", "jedes", "any".into()),
        ("jede", "jede", "any".into()),
        ("jeder", "jeder", "any".into()),
        ("irgendein", "irgendein", "any".into()),
        ("irgendeine", "irgendeine", "any".into()),
        // German periods: week, month, year (all genders/cases, umlauts & ASCII, separators)
        ("woche", "woche", "2026-10-12..2026-10-18".into()),
        (
            "diese-woche",
            "diese-woche",
            "2026-10-12..2026-10-18".into(),
        ),
        (
            "diese Woche",
            "diese Woche",
            "2026-10-12..2026-10-18".into(),
        ),
        (
            "DIESE_WOCHE",
            "DIESE_WOCHE",
            "2026-10-12..2026-10-18".into(),
        ),
        (
            "aktuelle-woche",
            "aktuelle-woche",
            "2026-10-12..2026-10-18".into(),
        ),
        (
            "laufende-woche",
            "laufende-woche",
            "2026-10-12..2026-10-18".into(),
        ),
        (
            "nächste-woche",
            "nächste-woche",
            "2026-10-19..2026-10-25".into(),
        ),
        (
            "naechste-woche",
            "naechste-woche",
            "2026-10-19..2026-10-25".into(),
        ),
        (
            "NÄCHSTE-WOCHE",
            "NÄCHSTE-WOCHE",
            "2026-10-19..2026-10-25".into(),
        ),
        (
            "NFD nächste-woche",
            "na\u{0308}chste-woche",
            "2026-10-19..2026-10-25".into(),
        ),
        (
            "kommende-woche",
            "kommende-woche",
            "2026-10-19..2026-10-25".into(),
        ),
        (
            "folgende-woche",
            "folgende-woche",
            "2026-10-19..2026-10-25".into(),
        ),
        (
            "letzte-woche",
            "letzte-woche",
            "2026-10-05..2026-10-11".into(),
        ),
        (
            "vorige-woche",
            "vorige-woche",
            "2026-10-05..2026-10-11".into(),
        ),
        (
            "vergangene-woche",
            "vergangene-woche",
            "2026-10-05..2026-10-11".into(),
        ),
        (
            "vorherige-woche",
            "vorherige-woche",
            "2026-10-05..2026-10-11".into(),
        ),
        ("vorwoche", "vorwoche", "2026-10-05..2026-10-11".into()),
        ("monat", "monat", "2026-10-01..2026-10-31".into()),
        (
            "dieser-monat",
            "dieser-monat",
            "2026-10-01..2026-10-31".into(),
        ),
        (
            "diesen-monat",
            "diesen-monat",
            "2026-10-01..2026-10-31".into(),
        ),
        (
            "diesem-monat",
            "diesem-monat",
            "2026-10-01..2026-10-31".into(),
        ),
        (
            "aktueller-monat",
            "aktueller-monat",
            "2026-10-01..2026-10-31".into(),
        ),
        (
            "nächster-monat",
            "nächster-monat",
            "2026-11-01..2026-11-30".into(),
        ),
        (
            "naechster-monat",
            "naechster-monat",
            "2026-11-01..2026-11-30".into(),
        ),
        (
            "nächsten-monat",
            "nächsten-monat",
            "2026-11-01..2026-11-30".into(),
        ),
        (
            "naechsten-monat",
            "naechsten-monat",
            "2026-11-01..2026-11-30".into(),
        ),
        (
            "kommender-monat",
            "kommender-monat",
            "2026-11-01..2026-11-30".into(),
        ),
        (
            "letzter-monat",
            "letzter-monat",
            "2026-09-01..2026-09-30".into(),
        ),
        (
            "letzten-monat",
            "letzten-monat",
            "2026-09-01..2026-09-30".into(),
        ),
        (
            "voriger-monat",
            "voriger-monat",
            "2026-09-01..2026-09-30".into(),
        ),
        (
            "vergangener-monat",
            "vergangener-monat",
            "2026-09-01..2026-09-30".into(),
        ),
        (
            "vorheriger-monat",
            "vorheriger-monat",
            "2026-09-01..2026-09-30".into(),
        ),
        ("vormonat", "vormonat", "2026-09-01..2026-09-30".into()),
        ("jahr", "jahr", "2026-01-01..2026-12-31".into()),
        (
            "dieses-jahr",
            "dieses-jahr",
            "2026-01-01..2026-12-31".into(),
        ),
        (
            "aktuelles-jahr",
            "aktuelles-jahr",
            "2026-01-01..2026-12-31".into(),
        ),
        (
            "nächstes-jahr",
            "nächstes-jahr",
            "2027-01-01..2027-12-31".into(),
        ),
        (
            "naechstes-jahr",
            "naechstes-jahr",
            "2027-01-01..2027-12-31".into(),
        ),
        (
            "kommendes-jahr",
            "kommendes-jahr",
            "2027-01-01..2027-12-31".into(),
        ),
        (
            "letztes-jahr",
            "letztes-jahr",
            "2025-01-01..2025-12-31".into(),
        ),
        (
            "voriges-jahr",
            "voriges-jahr",
            "2025-01-01..2025-12-31".into(),
        ),
        (
            "vergangenes-jahr",
            "vergangenes-jahr",
            "2025-01-01..2025-12-31".into(),
        ),
        (
            "vorheriges-jahr",
            "vorheriges-jahr",
            "2025-01-01..2025-12-31".into(),
        ),
        ("vorjahr", "vorjahr", "2025-01-01..2025-12-31".into()),
        // German offset units (`+2t` stays Polish +2 weeks!)
        ("+1tag", "+1tag", day_range("2026-10-15")),
        ("+3tage", "+3tage", day_range("2026-10-17")),
        ("3tage", "3tage", day_range("2026-10-17")),
        ("+3 Tage", "+3 Tage", day_range("2026-10-17")),
        ("-2tagen", "-2tagen", day_range("2026-10-12")),
        ("-1-tag", "-1-tag", day_range("2026-10-13")),
        ("+2w", "+2w", day_range("2026-10-28")),
        ("+1woche", "+1woche", day_range("2026-10-21")),
        ("-2wochen", "-2wochen", day_range("2026-09-30")),
        ("2 Wochen", "2 Wochen", day_range("2026-10-28")),
        ("+1monat", "+1monat", day_range("2026-11-14")),
        ("+2monate", "+2monate", day_range("2026-12-14")),
        ("-3 Monaten", "-3 Monaten", day_range("2026-07-14")),
        ("+1j", "+1j", day_range("2027-10-14")),
        ("-2j", "-2j", day_range("2024-10-14")),
        ("1j", "1j", day_range("2027-10-14")),
        ("+1jahr", "+1jahr", day_range("2027-10-14")),
        ("+2jahre", "+2jahre", day_range("2028-10-14")),
        ("-1jahren", "-1jahren", day_range("2025-10-14")),
        ("+2t stays Polish weeks", "+2t", day_range("2026-10-28")),
        // Weekdays (today = Wednesday 2026-10-14, week_start = Monday)
        ("montag", "montag", day_range("2026-10-19")),
        ("dienstag", "dienstag", day_range("2026-10-20")),
        ("mittwoch", "mittwoch", day_range("2026-10-21")),
        ("donnerstag", "donnerstag", day_range("2026-10-15")),
        ("freitag", "freitag", day_range("2026-10-16")),
        ("FREITAG", "FREITAG", day_range("2026-10-16")),
        ("samstag", "samstag", day_range("2026-10-17")),
        ("sonnabend", "sonnabend", day_range("2026-10-17")),
        ("sonntag", "sonntag", day_range("2026-10-18")),
        (
            "diesen-mittwoch",
            "diesen-mittwoch",
            day_range("2026-10-14"),
        ),
        (
            "dieser-mittwoch",
            "dieser-mittwoch",
            day_range("2026-10-14"),
        ),
        ("diesen-freitag", "diesen-freitag", day_range("2026-10-16")),
        (
            "kommenden-freitag",
            "kommenden-freitag",
            day_range("2026-10-16"),
        ),
        (
            "nächsten-montag",
            "nächsten-montag",
            day_range("2026-10-19"),
        ),
        (
            "nächsten-freitag",
            "nächsten-freitag",
            day_range("2026-10-23"),
        ),
        (
            "naechster-freitag",
            "naechster-freitag",
            day_range("2026-10-23"),
        ),
        (
            "nächster-mittwoch",
            "nächster-mittwoch",
            day_range("2026-10-21"),
        ),
        (
            "letzten-dienstag",
            "letzten-dienstag",
            day_range("2026-10-13"),
        ),
        (
            "letzten-mittwoch",
            "letzten-mittwoch",
            day_range("2026-10-07"),
        ),
        (
            "vergangenen-mittwoch",
            "vergangenen-mittwoch",
            day_range("2026-10-07"),
        ),
        (
            "letzten-freitag",
            "letzten-freitag",
            day_range("2026-10-09"),
        ),
        // English and Polish weekdays alongside German
        ("monday", "monday", day_range("2026-10-19")),
        ("wednesday", "wednesday", day_range("2026-10-21")),
        ("friday", "friday", day_range("2026-10-16")),
        ("this-wednesday", "this-wednesday", day_range("2026-10-14")),
        ("next-friday", "next-friday", day_range("2026-10-23")),
        ("last-tuesday", "last-tuesday", day_range("2026-10-13")),
        ("poniedziałek", "poniedziałek", day_range("2026-10-19")),
        ("środa", "środa", day_range("2026-10-21")),
        ("piątek", "piątek", day_range("2026-10-16")),
        ("ten-piątek", "ten-piątek", day_range("2026-10-16")),
        ("ta-środa", "ta-środa", day_range("2026-10-14")),
        (
            "przyszły-piątek",
            "przyszły-piątek",
            day_range("2026-10-23"),
        ),
        ("zeszły-piątek", "zeszły-piątek", day_range("2026-10-09")),
        // Ranges and mixed languages
        (
            "heute..+7tage",
            "heute..+7tage",
            "2026-10-14..2026-10-21".into(),
        ),
        (
            "heute..nächste-woche",
            "heute..nächste-woche",
            "2026-10-14..2026-10-25".into(),
        ),
        (
            "gestern..morgen",
            "gestern..morgen",
            "2026-10-13..2026-10-15".into(),
        ),
        (
            "donnerstag..sonntag",
            "donnerstag..sonntag",
            "2026-10-15..2026-10-18".into(),
        ),
        (
            "heute..friday",
            "heute..friday",
            "2026-10-14..2026-10-16".into(),
        ),
        (
            "wczoraj..übermorgen",
            "wczoraj..übermorgen",
            "2026-10-13..2026-10-16".into(),
        ),
    ];
    for (name, input, expected) in rows {
        assert_eq!(expr(input), expected, "{name}");
    }

    // Week start affects German periods and next-week weekdays.
    assert_eq!(
        expr_at("diese-woche", today(), Weekday::Sunday),
        "2026-10-11..2026-10-17"
    );
    assert_eq!(
        expr_at("nächste-woche", today(), Weekday::Sunday),
        "2026-10-18..2026-10-24"
    );
    assert_eq!(
        expr_at("nächster-sonntag", today(), Weekday::Sunday),
        day_range("2026-10-18")
    );
    assert_eq!(
        expr_at("nächster-samstag", today(), Weekday::Sunday),
        day_range("2026-10-24")
    );

    // Boundary dates stay within supported years 1..=9999.
    let last_day = date(9999, 12, 31);
    assert_eq!(expr_at("morgen", last_day, Weekday::Monday), "null");
    assert_eq!(expr_at("montag", last_day, Weekday::Monday), "null");
    assert_eq!(expr_at("nächste-woche", last_day, Weekday::Monday), "null");
    assert_eq!(
        expr_at("heute", last_day, Weekday::Monday),
        day_range("9999-12-31")
    );
    let first_day = date(1, 1, 1);
    assert_eq!(expr_at("gestern", first_day, Weekday::Monday), "null");
    assert_eq!(
        expr_at("letzten-montag", first_day, Weekday::Monday),
        "null"
    );
    assert_eq!(
        expr_at("überfällig", date(0, 6, 1), Weekday::Monday),
        "overdue"
    );

    // Unknown words, plural weekdays, and short abbreviations stay rejected.
    for bad in [
        "irgendwann",
        "nächste-dekade",
        "überfällig..heute",
        "montags",
        "mondays",
        "poniedziałki",
        "mo",
        "di",
        "mi",
        "do",
        "fr",
        "sa",
        "so",
        "mon",
        "fri",
        "sat",
        "sun",
        "pt",
        "heute..",
        "..heute",
        "+3q",
    ] {
        assert_eq!(expr(bad), "null", "null: '{bad}'");
    }
}
