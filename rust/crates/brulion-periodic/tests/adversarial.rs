//! Adversarial weekly formats and names: matching a name against a format with many
//! variable-width week tokens (`w`: one or two digits) must not backtrack exponentially, and odd
//! formats and names (overlong, non-ASCII, malformed) never panic. Each timed call runs under a
//! watchdog thread, so a regression fails instead of hanging the test run.

use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use brulion_dates::{Date, QtLocale};
use brulion_periodic::*;

fn d(y: i16, m: i8, day: i8) -> Date {
    Date::new(y, m, day).unwrap()
}

/// The time limit of one adversarial call (debug build included).
const LIMIT: Duration = Duration::from_millis(100);

/// Runs `f` on its own thread and fails when it takes longer than [`LIMIT`].
fn within_limit<T: Send + 'static>(what: &str, f: impl FnOnce() -> T + Send + 'static) -> T {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let started = Instant::now();
        let out = f();
        let _ = tx.send((out, started.elapsed()));
    });
    match rx.recv_timeout(LIMIT * 20) {
        Ok((out, took)) => {
            assert!(
                took < LIMIT,
                "{what}: took {took:?}, the limit is {LIMIT:?}"
            );
            out
        }
        // The worker thread is left behind: the test process ends with the failure.
        Err(_) => panic!("{what}: still running after {:?}", LIMIT * 20),
    }
}

fn repeat(s: &str, n: usize) -> String {
    s.repeat(n)
}

#[test]
fn many_one_digit_weeks_match_fast() {
    // 2027-01-04 is 2027-W01: "wyyyy" writes "12027", forty times over.
    let format = repeat("wyyyy", 40);
    let name = repeat("12027", 40);
    let (f, n) = (format.clone(), name.clone());
    let usable = within_limit("is_usable_format wyyyy×40", move || {
        is_usable_format(Period::Week, &f)
    });
    assert!(usable);
    let f = format.clone();
    let written = within_limit("name_for wyyyy×40", move || {
        name_for(Period::Week, d(2027, 1, 4), &f, QtLocale::C)
    });
    assert_eq!(written, name);
    let f = format.clone();
    let read = within_limit("date_from_name wyyyy×40", move || {
        date_from_name(Period::Week, &n, &f)
    });
    assert_eq!(read, Some(d(2027, 1, 4)));

    // All ones: week 1 of the year 1111, forty times over.
    let f = format.clone();
    assert_eq!(
        within_limit("date_from_name wyyyy×40 (ones)", move || {
            date_from_name(Period::Week, &repeat("1", 200), &f)
        }),
        Some(d(1111, 1, 2))
    );

    // Not matching: the last digit off, a two-digit week where one is written, a stray letter.
    for bad in [
        format!("{}12028", repeat("12027", 39)),
        format!("{}112027", repeat("12027", 39)),
        format!("{}x", name),
        format!("{}1202", repeat("12027", 39)),
        repeat("0", 200),
        repeat("0", 199),
        repeat("12027", 41),
    ] {
        let f = format.clone();
        let read = within_limit("date_from_name wyyyy×40 (no match)", move || {
            date_from_name(Period::Week, &bad, &f)
        });
        assert_eq!(read, None);
    }
}

#[test]
fn many_two_digit_weeks_match_fast() {
    let format = repeat("wwyyyy", 20);
    let name = repeat("012027", 20);
    let f = format.clone();
    assert!(within_limit("is_usable_format wwyyyy×20", move || {
        is_usable_format(Period::Week, &f)
    }));
    let (f, n) = (format.clone(), name.clone());
    assert_eq!(
        within_limit("date_from_name wwyyyy×20", move || {
            date_from_name(Period::Week, &n, &f)
        }),
        Some(d(2027, 1, 4))
    );
    let f = format.clone();
    let bad = format!("{}012028", repeat("012027", 19));
    assert_eq!(
        within_limit("date_from_name wwyyyy×20 (no match)", move || {
            date_from_name(Period::Week, &bad, &f)
        }),
        None
    );
}

#[test]
fn adjacent_one_digit_weeks_match_fast() {
    // Week tokens with nothing between them: "w" "w" … — every split of the digits is a try.
    for (format, name, want) in [
        (
            format!("yyyy{}", repeat("w", 1)),
            "20271".to_string(),
            Some(d(2027, 1, 4)),
        ),
        (
            format!("yyyy-{}", repeat("w-", 60)),
            format!("2027-{}", repeat("1-", 60)),
            Some(d(2027, 1, 4)),
        ),
        (
            format!("yyyy-{}", repeat("w-", 60)),
            format!("2027-{}2-", repeat("1-", 59)),
            None,
        ),
        (
            format!("{}yyyy", repeat("w'.'", 50)),
            format!("{}2027", repeat("1.", 50)),
            Some(d(2027, 1, 4)),
        ),
    ] {
        let read = within_limit("date_from_name adjacent weeks", move || {
            date_from_name(Period::Week, &name, &format)
        });
        assert_eq!(read, want);
    }
}

#[test]
fn many_weeks_in_a_path_are_fast() {
    let settings = PeriodicSettings {
        weekly_file_format: repeat("wyyyy", 40),
        ..PeriodicSettings::default()
    };
    let path = format!("journals/{}.md", repeat("12027", 40));
    let wrong = format!("journals/{}12026.md", repeat("12027", 39));
    let s = settings.clone();
    let note = within_limit("periodic_note_from_path wyyyy×40", move || {
        periodic_note_from_path(&path, &s)
    });
    assert_eq!(
        note,
        Some(PeriodicNote {
            period: Period::Week,
            start: d(2027, 1, 4)
        })
    );
    assert_eq!(
        within_limit("periodic_note_from_path wyyyy×40 (no match)", move || {
            periodic_note_from_path(&wrong, &settings)
        }),
        None
    );
}

#[test]
fn overlong_formats_fall_back_to_the_default() {
    // A format far longer than any real one (here 50 000 tokens) is no usable format: the
    // default is used, quickly and without a deep recursion.
    for format in [
        format!("yyyy{}", repeat("-w", 25_000)),
        format!("yyyy-'W'ww{}", repeat("-", 100_000)),
        format!("yyyy-'W'ww'{}'", repeat("ż", 50_000)),
    ] {
        let f = format.clone();
        assert!(!within_limit("is_usable_format overlong", move || {
            is_usable_format(Period::Week, &f)
        }));
        let f = format.clone();
        assert_eq!(
            within_limit("name_for overlong", move || {
                name_for(Period::Week, d(2026, 11, 3), &f, QtLocale::C)
            }),
            "2026-W45"
        );
        let f = format.clone();
        assert_eq!(
            within_limit("date_from_name overlong", move || {
                date_from_name(Period::Week, "2026-W45", &f)
            }),
            Some(d(2026, 11, 2))
        );
    }
    let f = format!("yyyy-MM{}", repeat("'x'", 30_000));
    assert!(!within_limit(
        "is_usable_format overlong month",
        move || { is_usable_format(Period::Month, &f) }
    ));
}

#[test]
fn format_length_limit() {
    // The limit counts characters, not bytes: Polish letters in a quoted literal count once.
    let fill = |n: usize| format!("yyyy-'W'ww '{}'", "ż".repeat(n));
    let at_limit = fill(MAX_FORMAT_CHARS - "yyyy-'W'ww ''".chars().count());
    assert_eq!(at_limit.chars().count(), MAX_FORMAT_CHARS);
    assert!(is_usable_format(Period::Week, &at_limit));
    let over = fill(MAX_FORMAT_CHARS + 1 - "yyyy-'W'ww ''".chars().count());
    assert!(!is_usable_format(Period::Week, &over));
    // Blanks around the format are trimmed before counting.
    assert!(is_usable_format(Period::Week, &format!("  {at_limit}  ")));
}

#[test]
fn long_names_are_fast() {
    // A long note name against the default formats and a many-token one.
    let name = repeat("2026-W45", 2_000);
    for format in ["yyyy-'W'ww".to_string(), repeat("wyyyy", 40)] {
        let n = name.clone();
        assert_eq!(
            within_limit("date_from_name long name", move || {
                date_from_name(Period::Week, &n, &format)
            }),
            None
        );
    }
    let name = repeat("październik 2026 ", 1_000);
    for format in ["yyyy-MM", "MMMM yyyy"] {
        let n = name.clone();
        assert_eq!(
            within_limit("date_from_name long month name", move || {
                date_from_name(Period::Month, &n, format)
            }),
            None
        );
    }
}

#[test]
fn iso_week_year_boundary() {
    // 2026 has 53 ISO weeks: 2026-12-28 … 2027-01-03 is 2026-W53, 2027-01-04 starts 2027-W01.
    for day in 28..=31 {
        let date = d(2026, 12, day);
        assert_eq!(
            iso_week(date),
            IsoWeek {
                year: 2026,
                week: 53
            }
        );
        assert_eq!(
            name_for(Period::Week, date, "yyyy-'W'ww", QtLocale::C),
            "2026-W53"
        );
        assert_eq!(
            name_for(Period::Week, date, "'Tydzień' w, yyyy", QtLocale::C),
            "Tydzień 53, 2026"
        );
    }
    for day in 1..=3 {
        let date = d(2027, 1, day);
        assert_eq!(
            iso_week(date),
            IsoWeek {
                year: 2026,
                week: 53
            }
        );
        assert_eq!(
            name_for(Period::Week, date, "yyyy-'W'ww", QtLocale::C),
            "2026-W53"
        );
        assert_eq!(name_for(Period::Week, date, "wyyyy", QtLocale::C), "532026");
    }
    assert_eq!(
        date_from_name(Period::Week, "2026-W53", "yyyy-'W'ww"),
        Some(d(2026, 12, 28))
    );
    assert_eq!(
        date_from_name(Period::Week, "532026", "wyyyy"),
        Some(d(2026, 12, 28))
    );
    assert_eq!(
        date_from_name(Period::Week, "2027-W01", "yyyy-'W'ww"),
        Some(d(2027, 1, 4))
    );
    assert_eq!(
        date_from_name(Period::Week, "12027", "wyyyy"),
        Some(d(2027, 1, 4))
    );
    // A one-digit-or-two week right before the year: two digits are tried first.
    assert_eq!(
        date_from_name(Period::Week, "122027", "wyyyy"),
        Some(d(2027, 3, 22))
    );
    assert_eq!(
        date_from_name(Period::Week, "2027-W1", "yyyy-'W'w"),
        Some(d(2027, 1, 4))
    );
    // 2027 has 52 weeks only.
    assert_eq!(date_from_name(Period::Week, "2027-W53", "yyyy-'W'ww"), None);
    assert_eq!(date_from_name(Period::Week, "532027", "wyyyy"), None);
}

#[test]
fn polish_week_names_and_diacritics() {
    let format = "'Tydzień' w 'roku' yyyy, 'źdźbło'";
    assert!(is_usable_format(Period::Week, format));
    let name = name_for(Period::Week, d(2027, 1, 4), format, QtLocale::C);
    assert_eq!(name, "Tydzień 1 roku 2027, źdźbło");
    for text in [
        "Tydzień 1 roku 2027, źdźbło",
        "TYDZIEŃ 1 ROKU 2027, ŹDŹBŁO",
        "tYdZiEń 1 rOkU 2027, źDŹbŁo",
    ] {
        assert_eq!(
            date_from_name(Period::Week, text, format),
            Some(d(2027, 1, 4)),
            "{text}"
        );
    }
    for text in [
        "Tydzien 1 roku 2027, zdzbło",
        "Tydzień 01 roku 2027, źdźbło",
        "Tydzień 1 roku 2027, źdźbł",
        "Tydzień 1 roku 2027, źdźbłoą",
        "Tydzień\u{0301} 1 roku 2027, źdźbło",
        "ąćęłńóśźż",
        "Tydzień ١ roku 2027, źdźbło",
    ] {
        assert_eq!(date_from_name(Period::Week, text, format), None, "{text}");
    }
    // Monthly names in Polish: standalone and genitive, any letter case.
    for (text, want) in [
        ("styczeń 2027", d(2027, 1, 1)),
        ("STYCZEŃ 2027", d(2027, 1, 1)),
        ("październik 2026", d(2026, 10, 1)),
        ("PaŹdZiErNiK 2026", d(2026, 10, 1)),
        ("października 2026", d(2026, 10, 1)),
        ("grudzień 2026", d(2026, 12, 1)),
    ] {
        assert_eq!(
            date_from_name(Period::Month, text, "MMMM yyyy"),
            Some(want),
            "{text}"
        );
    }
    for text in [
        "styczen 2027",
        "tydzień 2027",
        "październik",
        "ąćęłńóśźż 2026",
    ] {
        assert_eq!(
            date_from_name(Period::Month, text, "MMMM yyyy"),
            None,
            "{text}"
        );
    }
}

#[test]
fn odd_formats_and_names_never_panic() {
    let formats = [
        "",
        "'",
        "''",
        "w'",
        "'w",
        "yyyy-'W'ww'",
        "ąćęłńóśźż",
        "'ąćęłńóśźż' w yyyy",
        "yyyyw",
        "wwww yyyy",
        "w w w w yyyy",
        "yyyy\u{0}w",
        "yyyy/w/",
        "yyyy-'\u{1F600}'ww",
        "MMMM yyyy",
        "MMMM yyyy 'ż'",
        "yyyy-MM'",
        "dddd",
    ];
    let names = [
        "",
        "/",
        "\u{0}",
        "ąćęłńóśźż",
        "2026-W45",
        "2026-W45/",
        "2026-Wż5",
        "ż026-W45",
        "2026-W4\u{0301}5",
        "\u{1F600}2026",
        "styczeń 2027",
        "październik/2026",
        "12027",
        "1ż2027",
        "\u{FFFD}\u{FFFD}",
        "2026-W45.md",
    ];
    for format in formats {
        for name in names {
            for period in [Period::Week, Period::Month] {
                let _ = is_usable_format(period, format);
                let _ = date_from_name(period, name, format);
                let _ = name_for(period, d(2026, 12, 31), format, QtLocale::Polish);
                let settings = PeriodicSettings {
                    weekly_file_format: format.to_string(),
                    monthly_file_format: format.to_string(),
                    ..PeriodicSettings::default()
                };
                let _ = periodic_note_from_path(&format!("{name}.md"), &settings);
            }
        }
    }
    // Malformed UTF-8 never reaches here as `&str`; its lossy form (U+FFFD) is an ordinary name.
    let lossy = String::from_utf8_lossy(&[0x32, 0xff, 0x30, 0xc5, 0x32, 0x36]).into_owned();
    assert_eq!(date_from_name(Period::Week, &lossy, "yyyy-'W'ww"), None);
    assert_eq!(date_from_name(Period::Month, &lossy, "yyyy-MM"), None);
}
