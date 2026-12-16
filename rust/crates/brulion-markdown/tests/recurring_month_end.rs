//! Completing a recurring task keeps the series' day of month (and month and day for yearly
//! rules) across month ends, exactly as the calendar's `occurrences_between` does.

use brulion_dates::{DateSpec, RecurrenceRule, occurrences_between, repeater_to_rule};
use brulion_markdown::*;
use jiff::civil::{Date, date};

fn done(src: &str, today: Date) -> String {
    set_task_status(src, 0, TaskStatus::Done, today)
}

/// The planning line of the new (open) instance, the second line of the result.
fn next_planning(src: &str, today: Date) -> String {
    done(src, today).split('\n').nth(1).unwrap().to_string()
}

/// The first occurrence of the calendar's series from `anchor` after `today`.
fn calendar_next(rule: &RecurrenceRule, anchor: Date, today: Date) -> Date {
    occurrences_between(
        rule,
        &DateSpec::new(anchor, None),
        today.tomorrow().unwrap(),
        date(9999, 12, 31),
        1,
    )[0]
    .date
}

#[test]
fn catch_up_monthly_keeps_the_31st() {
    // Due Jan 31, done on Mar 5: Feb 28 is past, the next one is Mar 31, not Mar 28.
    let src = "- TODO Zażółć gęślą jaźń\n  SCHEDULED: <2027-01-31 Sun ++1m>";
    assert_eq!(
        done(src, date(2027, 3, 5)),
        "- TODO Zażółć gęślą jaźń\n  SCHEDULED: <2027-03-31 Wed ++1m>\n- DONE Zażółć gęślą jaźń ✅ 2027-03-05\n  SCHEDULED: <2027-01-31 Sun ++1m>"
    );
    // Through several short months: Apr 30 and Jun 30 are passed, Jul 31 stays the 31st.
    assert_eq!(
        next_planning(src, date(2027, 7, 1)),
        "  SCHEDULED: <2027-07-31 Sat ++1m>"
    );
    // Done on Feb 10: the single step to Feb 28 is enough (clamped, as before).
    assert_eq!(
        next_planning(src, date(2027, 2, 10)),
        "  SCHEDULED: <2027-02-28 Sun ++1m>"
    );
}

#[test]
fn catch_up_monthly_30th_and_29th() {
    assert_eq!(
        next_planning(
            "- TODO a\n  DEADLINE: <2027-01-30 Sat ++1m>",
            date(2027, 3, 1)
        ),
        "  DEADLINE: <2027-03-30 Tue ++1m>"
    );
    assert_eq!(
        next_planning(
            "- TODO a\n  DEADLINE: <2027-01-29 Fri ++1m>",
            date(2027, 3, 1)
        ),
        "  DEADLINE: <2027-03-29 Mon ++1m>"
    );
}

#[test]
fn catch_up_yearly_keeps_leap_day() {
    // 2028-02-29 yearly, done in 2032 before the leap day: 2029–2031 are Feb 28, 2032 Feb 29.
    let src = "- TODO Urodziny\n  SCHEDULED: <2028-02-29 Tue ++1y>";
    assert_eq!(
        next_planning(src, date(2032, 1, 1)),
        "  SCHEDULED: <2032-02-29 Sun ++1y>"
    );
    assert_eq!(
        next_planning(src, date(2031, 3, 1)),
        "  SCHEDULED: <2032-02-29 Sun ++1y>"
    );
    // Multi-year catch-up past the leap day lands on the next year's Feb 28.
    assert_eq!(
        next_planning(src, date(2032, 3, 1)),
        "  SCHEDULED: <2033-02-28 Mon ++1y>"
    );
}

#[test]
fn single_step_monthly_is_unchanged() {
    // `+1m`: one step from the stored date (no catch-up), Jan 31 → Feb 28.
    assert_eq!(
        next_planning(
            "- TODO a\n  DEADLINE: <2027-01-31 Sun +1m>",
            date(2027, 3, 5)
        ),
        "  DEADLINE: <2027-02-28 Sun +1m>"
    );
    // A stored Feb 28 carries no memory of the 31st: Mar 28 (the series anchor is not stored).
    assert_eq!(
        next_planning(
            "- TODO a\n  DEADLINE: <2027-02-28 Sun ++1m>",
            date(2027, 3, 5)
        ),
        "  DEADLINE: <2027-03-28 Sun ++1m>"
    );
    // Obsidian Tasks: 🔁 every month, Jan 31 → Feb 28.
    assert_eq!(
        first_line(&done(
            "- [ ] Czynsz 📅 2027-01-31 🔁 every month",
            date(2027, 3, 5)
        )),
        "- [ ] Czynsz 📅 2027-02-28 🔁 every month"
    );
}

#[test]
fn when_done_does_not_inherit_the_old_day() {
    // `.+1m` counts from the completion date: done Feb 10 → Mar 10, not Mar 31.
    assert_eq!(
        next_planning(
            "- TODO a\n  DEADLINE: <2027-01-31 Sun .+1m>",
            date(2027, 2, 10)
        ),
        "  DEADLINE: <2027-03-10 Wed .+1m>"
    );
    assert_eq!(
        first_line(&done(
            "- [ ] a 📅 2027-01-31 🔁 every month when done",
            date(2027, 2, 10)
        )),
        "- [ ] a 📅 2027-03-10 🔁 every month when done"
    );
}

#[test]
fn crlf_and_untouched_lines_preserved() {
    let src = "# Zadania\r\n- TODO Zażółć gęślą jaźń\r\n  SCHEDULED: <2027-01-31 Sun ++1m>\r\n- inne ąćęłńóśźż\r\n";
    let out = set_task_status(src, 1, TaskStatus::Done, date(2027, 3, 5));
    assert_eq!(
        out,
        "# Zadania\r\n- TODO Zażółć gęślą jaźń\r\n  SCHEDULED: <2027-03-31 Wed ++1m>\r\n- DONE Zażółć gęślą jaźń ✅ 2027-03-05\r\n  SCHEDULED: <2027-01-31 Sun ++1m>\r\n- inne ąćęłńóśźż\r\n"
    );
    assert_eq!(out.matches('\n').count(), out.matches("\r\n").count());
    // LF stays LF.
    let lf = src.replace("\r\n", "\n");
    let out = set_task_status(&lf, 1, TaskStatus::Done, date(2027, 3, 5));
    assert!(!out.contains('\r'));
    assert!(out.ends_with("- inne ąćęłńóśźż\n"));
}

#[test]
fn malformed_dates_do_not_panic() {
    for src in [
        "- TODO a\n  SCHEDULED: <2027-02-31 Wed ++1m>",
        "- TODO a\n  SCHEDULED: <2027-13-01 ++1m>",
        "- TODO a\n  SCHEDULED: <9999-12-31 Fri ++1m>",
        "- TODO a\n  SCHEDULED: <0000-01-31 ++1m>",
        "- [ ] a 📅 2027-01-32 🔁 every month",
        "- [ ] a 📅 9999-12-31 🔁 every month",
    ] {
        let _ = done(src, date(2027, 3, 5));
        let _ = done(src, date(9999, 12, 31));
    }
}

#[test]
fn catch_up_matches_the_calendar() {
    let cases = [
        ("2027-01-31", "1m"),
        ("2027-01-30", "1m"),
        ("2027-01-29", "1m"),
        ("2027-03-31", "2m"),
        ("2028-02-29", "1y"),
        ("2027-08-31", "1q"),
    ];
    let todays = [
        date(2027, 2, 27),
        date(2027, 3, 5),
        date(2027, 6, 30),
        date(2028, 2, 28),
        date(2031, 3, 1),
        date(2032, 1, 1),
        date(2035, 11, 30),
    ];
    for (due, unit) in cases {
        let Some(rule) = repeater_to_rule(&format!("++{unit}")) else {
            continue;
        };
        let anchor: Date = due.parse().unwrap();
        for today in todays {
            if today < anchor {
                continue;
            }
            let src = format!("- TODO a\n  SCHEDULED: <{due} ++{unit}>");
            let line = next_planning(&src, today);
            let got: Date = line["  SCHEDULED: <".len().."  SCHEDULED: <".len() + 10]
                .parse()
                .unwrap();
            assert_eq!(
                got,
                calendar_next(&rule, anchor, today),
                "{due} ++{unit} done on {today}"
            );
        }
    }
}

fn first_line(s: &str) -> &str {
    s.split('\n').next().unwrap()
}
