//! Qt's date formats, pinned against Qt 6.12 (`QLocale::c()` and `pl_PL`: toString, toDate with
//! base year 2000, the month and day names).

use brulion_dates::qt_format::{
    day_name, format_date, month_name, parse_date, standalone_month_name,
};
use brulion_dates::{Date, QtLocale, add_days, iso_date};

fn date(y: i16, m: i8, d: i8) -> Date {
    Date::new(y, m, d).unwrap()
}

#[test]
fn names_as_qt() {
    for m in 1..=12 {
        assert_eq!(
            month_name(QtLocale::C, m, true),
            standalone_month_name(QtLocale::C, m, true)
        );
        assert_eq!(
            month_name(QtLocale::Polish, m, false),
            standalone_month_name(QtLocale::Polish, m, false)
        );
    }
    assert_eq!(month_name(QtLocale::Polish, 11, true), "listopada");
    assert_eq!(
        standalone_month_name(QtLocale::Polish, 11, true),
        "listopad"
    );
    assert_eq!(month_name(QtLocale::Polish, 10, false), "paź");
    assert_eq!(standalone_month_name(QtLocale::Polish, 9, true), "wrzesień");
    assert_eq!(day_name(QtLocale::Polish, 7, false), "niedz.");
    assert_eq!(day_name(QtLocale::C, 2, true), "Tuesday");
    assert_eq!(month_name(QtLocale::C, 13, true), "");
}

#[test]
fn format_as_qt() {
    let d = date(2026, 11, 3);
    let rows: &[(&str, &str, &str)] = &[
        ("yyyy-MM", "2026-11", "2026-11"),
        ("MMMM yyyy", "November 2026", "listopada 2026"),
        ("MMM yyyy", "Nov 2026", "lis 2026"),
        ("d MMMM yyyy", "3 November 2026", "3 listopada 2026"),
        ("dd.MM.yy", "03.11.26", "03.11.26"),
        ("dddd, d MMMM", "Tuesday, 3 November", "wtorek, 3 listopada"),
        ("ddd d MMM", "Tue 3 Nov", "wt. 3 lis"),
        ("yyyy-'W'ww", "2026-Www", "2026-Www"),
        ("yyyy-MM 'miesiąc'", "2026-11 miesiąc", "2026-11 miesiąc"),
        ("M/yyyy", "11/2026", "11/2026"),
        ("y yy yyy yyyyy", "y 26 26y 2026y", "y 26 26y 2026y"),
        ("hh:mm ap t z", "hh:mm ap t z", "hh:mm ap t z"),
        ("Q", "Q", "Q"),
        ("yyyy\\MM", "2026\\11", "2026\\11"),
        ("'a''b' ''", "a'b '", "a'b '"),
        ("MMMMM", "November11", "listopada11"),
        ("ddddd", "Tuesday3", "wtorek3"),
        ("dddd MMMM", "Tuesday November", "wtorek listopada"),
        ("x M d", "x 11 3", "x 11 3"),
        ("yyyy年M月", "2026年11月", "2026年11月"),
    ];
    for (f, c, pl) in rows {
        assert_eq!(format_date(d, f, QtLocale::C), *c, "{f}");
        assert_eq!(format_date(d, f, QtLocale::Polish), *pl, "{f}");
    }
    assert_eq!(format_date(date(99, 1, 1), "yyyy", QtLocale::C), "0099");
    assert_eq!(format_date(date(99, 1, 1), "yy", QtLocale::C), "99");
}

#[test]
fn parse_as_qt() {
    let c = |t: &str, f: &str| parse_date(t, f, QtLocale::C, 2000).map(iso_date);
    let pl = |t: &str, f: &str| parse_date(t, f, QtLocale::Polish, 2000).map(iso_date);
    let some = |s: &str| Some(s.to_string());
    assert_eq!(c("2026-11", "yyyy-MM"), some("2026-11-01"));
    assert_eq!(c("2026-1", "yyyy-MM"), None);
    assert_eq!(c("November 2026", "MMMM yyyy"), some("2026-11-01"));
    assert_eq!(c("november 2026", "MMMM yyyy"), some("2026-11-01"));
    assert_eq!(c("listopada 2026", "MMMM yyyy"), None);
    assert_eq!(c("Nov 2026", "MMM yyyy"), some("2026-11-01"));
    assert_eq!(c("26-11", "yy-MM"), some("2026-11-01"));
    assert_eq!(c("2026/2026-11", "yyyy/yyyy-MM"), some("2026-11-01"));
    assert_eq!(
        c("2026-11 miesiąc", "yyyy-MM 'miesiąc'"),
        some("2026-11-01")
    );
    assert_eq!(c(" 2026-11", "yyyy-MM"), None);
    assert_eq!(c("2026-11 ", "yyyy-MM"), None);
    assert_eq!(c("0000-01", "yyyy-MM"), None);
    assert_eq!(c("12026", "Myyyy"), some("2026-01-01"));
    assert_eq!(c("2026-11-03", "yyyy-MM"), None);
    assert_eq!(pl("listopada 2026", "MMMM yyyy"), some("2026-11-01"));
    assert_eq!(pl("listopad 2026", "MMMM yyyy"), None);
    assert_eq!(pl("November 2026", "MMMM yyyy"), None);
    assert_eq!(pl("lis 2026", "MMM yyyy"), some("2026-11-01"));
    assert_eq!(pl("Października 2026", "MMMM yyyy"), some("2026-10-01"));
    assert_eq!(pl("październik 2026", "MMMM yyyy"), None);
    // (Qt rejects "2026/2027-11" in "yyyy/yyyy-MM"; here the later field wins, and the callers'
    // format-back check rejects it as Qt's callers do.)
    assert_eq!(c("2026/2027-11", "yyyy/yyyy-MM"), some("2027-11-01"));
}

#[test]
fn round_trip() {
    let mut d = date(1999, 12, 1);
    for _ in 0..400 {
        for f in [
            "yyyy-MM-dd",
            "dd.MM.yyyy",
            "d MMMM yyyy",
            "dddd, d MMM yyyy",
            "yyyy/MM/dd 'notatka'",
        ] {
            for locale in [QtLocale::C, QtLocale::Polish] {
                let text = format_date(d, f, locale);
                assert_eq!(parse_date(&text, f, locale, 2000), Some(d), "{f} {text}");
            }
        }
        d = add_days(d, 17).unwrap();
    }
}
