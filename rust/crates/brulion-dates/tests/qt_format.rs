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

/// Runs `parse_date` on a worker thread and fails (instead of hanging) when it does not return
/// within `limit`: the old backtracking parser needed ~2^n steps on these formats.
fn parse_within(text: String, format: String, limit: std::time::Duration) -> Option<Date> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let start = std::time::Instant::now();
        let parsed = parse_date(&text, &format, QtLocale::C, 2000);
        let _ = tx.send((parsed, start.elapsed()));
    });
    let (parsed, took) = rx
        .recv_timeout(limit * 20)
        .unwrap_or_else(|_| panic!("parse_date did not return within {:?}", limit * 20));
    assert!(took < limit, "parse_date took {took:?} (limit {limit:?})");
    parsed
}

#[test]
fn adversarial_formats_parse_in_polynomial_time() {
    let limit = std::time::Duration::from_millis(100);
    // "Myyyy" × 40 against one-digit months: the only fit is the last path a 2-then-1 search
    // tries. The last month and year win, as in Qt.
    let format = "Myyyy".repeat(40);
    let text = "12026".repeat(39) + "32027";
    assert_eq!(
        parse_within(text, format.clone(), limit),
        Some(date(2027, 3, 1))
    );
    // No fit at all: every path must be ruled out.
    let text = "12026".repeat(39) + "1202";
    assert_eq!(parse_within(text, format, limit), None);
    // "dMdM…" over one-digit runs, and "MMdyyyy" × 20.
    let format = "dM".repeat(40);
    assert_eq!(
        parse_within("1".repeat(80), format.clone(), limit),
        Some(date(1900, 1, 1))
    );
    assert_eq!(
        parse_within("1".repeat(81), format.clone(), limit),
        Some(date(1900, 1, 1))
    );
    assert_eq!(parse_within("1".repeat(79) + "x", format, limit), None);
    let format = "MMdyyyy".repeat(20);
    let text = "1112026".repeat(19) + "0592028";
    assert_eq!(
        parse_within(text, format.clone(), limit),
        Some(date(2028, 5, 9))
    );
    let text = "1112026".repeat(20) + "x";
    assert_eq!(parse_within(text, format, limit), None);
}

#[test]
fn polish_names_with_variable_digits() {
    let pl = |t: &str, f: &str| parse_date(t, f, QtLocale::Polish, 2000).map(iso_date);
    assert_eq!(pl("31 stycznia", "d MMMM").as_deref(), Some("1900-01-31"));
    assert_eq!(
        pl("29 lutego 2028", "d MMMM yyyy").as_deref(),
        Some("2028-02-29")
    );
    assert_eq!(pl("29 lutego 2027", "d MMMM yyyy"), None);
    assert_eq!(
        pl("3października2026", "dMMMMyyyy").as_deref(),
        Some("2026-10-03")
    );
    assert_eq!(
        pl("ŚRODA, 1 PAŹDZIERNIKA 2025", "dddd, d MMMM yyyy").as_deref(),
        Some("2025-10-01")
    );
    assert_eq!(
        pl("12września2026", "dMMMMyyyy").as_deref(),
        Some("2026-09-12")
    );
    assert_eq!(pl("żółć ąćęłńóśźż", "d MMMM"), None);
}
