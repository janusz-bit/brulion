//! Regression tests: an interval in the autumn's repeated hour runs about once per interval (never
//! every tick), a catch-up run never brings a second run on a day the series does not have, and
//! yearly, weekly and n-daily series keep their anchor day.

use brulion_dates::{
    Date, DateSpec, Now, TimeZone, UiLocale, compare_date_specs, day_of_week, parse_date_spec,
};
use brulion_schedule::*;
use jiff::{SignedDuration, Timestamp};

fn warsaw() -> TimeZone {
    TimeZone::get("Europe/Warsaw").unwrap()
}

fn at(text: &str) -> DateSpec {
    parse_date_spec(text).unwrap()
}

fn local(y: i16, m: i8, d: i8, h: i8, mi: i8) -> Now {
    Now::new(Date::new(y, m, d).unwrap().at(h, mi, 0, 0), warsaw())
}

/// The clock reading at an instant (as the app's timer reads it).
fn reading(ts: Timestamp) -> Now {
    Now::from(&ts.to_zoned_datetime(warsaw()))
}

/// An instant written with its offset ("2026-10-25T02:05:00+02:00").
fn instant(text: &str) -> Timestamp {
    text.parse().unwrap()
}

/// Ticks once a minute from `start` to `end` (real time), running the schedule whenever it is
/// due and noting the run as the app does (its own wall-clock minute). The instants it ran at.
fn simulate(s: &mut Schedule, start: Timestamp, end: Timestamp) -> Vec<Timestamp> {
    let mut runs = Vec::new();
    let mut t = start;
    while t <= end {
        let now = reading(t);
        if s.is_due(&now) {
            s.last_run = Some(wall_clock(&now));
            runs.push(t);
        }
        t = t.checked_add(SignedDuration::from_mins(1)).unwrap();
    }
    runs
}

fn interval_schedule(minutes: i64, created: &str) -> Schedule {
    Schedule {
        id: "co-ile".into(),
        prompt: "Sprawdź skrzynkę".into(),
        when: When::Interval { minutes },
        created: Some(at(created)),
        ..Schedule::default()
    }
}

/// 2026-10-25 in Warsaw: 03:00 CEST becomes 02:00 CET (02:00–02:59 shows twice).
#[test]
fn interval_in_the_repeated_hour_runs_once_per_interval() {
    let end = instant("2026-10-25T04:00:00+01:00");
    for minutes in [15i64, 30, 60] {
        for last in ["02:05", "02:50", "02:59"] {
            let mut s = interval_schedule(minutes, "2026-10-24 12:00");
            s.last_run = Some(at(&format!("2026-10-25 {last}")));
            // The last run was the first copy of that minute (summer time).
            let start = instant(&format!("2026-10-25T{last}:00+02:00"));
            let runs = simulate(&mut s, start, end);
            let elapsed = end.duration_since(start).as_mins();
            let expected = elapsed / minutes;
            let count = runs.len() as i64;
            assert!(
                (count - expected).abs() <= 1,
                "every {minutes} min after {last}: {count} runs, expected {expected} ± 1: {runs:?}"
            );
            // Never earlier than the interval after the run before it (in real time).
            let mut prev = start;
            for run in &runs {
                let gap = run.duration_since(prev).as_mins();
                assert!(
                    gap >= minutes,
                    "every {minutes} min after {last}: a run {gap} min after the one before: {runs:?}"
                );
                prev = *run;
            }
        }
    }
}

/// The whole night, 01:00 CEST – 04:00 CET (four real hours), from a schedule set up at 01:00.
#[test]
fn interval_over_the_whole_autumn_night() {
    let start = instant("2026-10-25T01:00:00+02:00");
    let end = instant("2026-10-25T04:00:00+01:00");
    for minutes in [15i64, 30, 60] {
        let mut s = interval_schedule(minutes, "2026-10-25 01:00");
        let runs = simulate(&mut s, start, end);
        let expected = end.duration_since(start).as_mins() / minutes;
        let count = runs.len() as i64;
        assert!(
            (count - expected).abs() <= 1,
            "every {minutes} min: {count} runs, expected {expected} ± 1: {runs:?}"
        );
    }
}

/// The bug as reported: "co godzinę" ran at 02:10 CEST; at 02:11 it must not be due (nor at any
/// later minute of either copy of the hour before 02:10 CET).
#[test]
fn hourly_does_not_refire_every_tick() {
    let mut s = interval_schedule(60, "2026-10-24 12:00");
    s.last_run = Some(at("2026-10-25 02:10"));
    let mut t = instant("2026-10-25T02:11:00+02:00");
    let until = instant("2026-10-25T02:10:00+01:00");
    while t < until {
        assert!(!s.is_due(&reading(t)), "due at {t}");
        t = t.checked_add(SignedDuration::from_mins(1)).unwrap();
    }
}

/// Spring forward still counts elapsed time (01:30 CET + 1 h = 03:30 CEST).
#[test]
fn interval_over_the_spring_gap() {
    let mut s = interval_schedule(60, "2026-03-28 12:00");
    s.last_run = Some(at("2026-03-29 01:30"));
    assert!(!s.is_due(&local(2026, 3, 29, 3, 29)));
    assert!(s.is_due(&local(2026, 3, 29, 3, 30)));
}

fn repeat_schedule(text: &str, created: &Now) -> Schedule {
    Schedule {
        id: "s1".into(),
        prompt: "Plan".into(),
        when: parse_when(text, created, UiLocale::Polish).unwrap(),
        created: Some(wall_clock(created)),
        ..Schedule::default()
    }
}

/// (rule, set up on, its run, the catch-up day (07:00), the next run expected)
type CatchUp = (&'static str, Day, &'static str, Day, &'static str);
type Day = (i16, i8, i8);

/// Each rule is set up, runs on its own day, misses runs while the app is closed, and is caught
/// up at 07:00 on a day outside its series: the next run is the series' next day, never later
/// that same day.
#[test]
fn catch_up_never_runs_twice_on_a_day_outside_the_series() {
    let rows: &[CatchUp] = &[
        // Set up on Sunday 2026-11-22: weekly on Sundays.
        (
            "co tydzień o 9",
            (2026, 11, 22),
            "2026-11-29 09:00",
            (2026, 12, 11), // a Friday
            "2026-12-13 09:00",
        ),
        // Every 2 days from Sunday 22nd: 22, 24, 26, … (25th is not in it).
        (
            "co 2 dni o 9",
            (2026, 11, 22),
            "2026-11-22 09:00",
            (2026, 11, 25),
            "2026-11-26 09:00",
        ),
        // Every year on 22 November.
        (
            "co roku o 9",
            (2026, 11, 22),
            "2026-11-22 09:00",
            (2027, 12, 3),
            "2028-11-22 09:00",
        ),
        // Every 2 weeks on Monday, set up on Sunday 22nd: Mondays 30 Nov, 14 Dec, 28 Dec, …
        (
            "co 2 tygodnie w poniedziałek o 9",
            (2026, 11, 22),
            "2026-11-30 09:00",
            (2026, 12, 21), // a Monday of a week between
            "2026-12-28 09:00",
        ),
        // Weekdays: caught up on Saturday.
        (
            "w dni robocze o 8",
            (2026, 11, 22),
            "2026-11-23 08:00",
            (2026, 11, 28),
            "2026-11-30 08:00",
        ),
    ];
    for &(rule, set_up, ran, catch_up, expected) in rows {
        let mut s = repeat_schedule(rule, &local(set_up.0, set_up.1, set_up.2, 10, 0));
        s.last_run = Some(at(ran));
        let morning = local(catch_up.0, catch_up.1, catch_up.2, 7, 0);
        assert!(
            s.is_due(&morning),
            "{rule}: a missed run is due at the catch-up"
        );
        s.last_run = Some(wall_clock(&morning));
        assert_eq!(
            s.next(&warsaw()).map(|n| n.to_string()).as_deref(),
            Some(expected),
            "{rule}: the run after the catch-up"
        );
        // Ticking through the rest of the catch-up day: never due again.
        let mut t = reading(instant(&format!(
            "{}-{:02}-{:02}T07:01:00+01:00",
            catch_up.0, catch_up.1, catch_up.2
        )))
        .datetime;
        while t.date() == morning.date() {
            assert!(
                !s.is_due(&Now::new(t, warsaw())),
                "{rule}: due again at {t} on the catch-up day"
            );
            t = t.checked_add(SignedDuration::from_mins(1)).unwrap();
        }
    }
}

/// Yearly, weekly and n-daily series keep the day they were set up on, whatever day a late run
/// lands on.
#[test]
fn series_keep_their_anchor_day() {
    let created = local(2026, 11, 22, 10, 0); // a Sunday
    let weekly = repeat_schedule("co tydzień o 9", &created);
    let yearly = repeat_schedule("co roku o 9", &created);
    let two_days = repeat_schedule("co 2 dni o 9", &created);
    let zone = warsaw();
    for (mut s, check) in [
        (
            weekly,
            Box::new(|d: Date| day_of_week(d) == 7) as Box<dyn Fn(Date) -> bool>,
        ),
        (yearly, Box::new(|d: Date| d.month() == 11 && d.day() == 22)),
        (
            two_days,
            Box::new(|d: Date| {
                brulion_dates::days_to(Date::new(2026, 11, 22).unwrap(), d) % 2 == 0
            }),
        ),
    ] {
        // Late runs on assorted days: the next run is back on the series' day.
        for late in [
            "2026-11-25 13:00",
            "2026-12-01 07:00",
            "2027-02-03 23:59",
            "2027-11-23 08:00",
            "2028-02-29 10:00",
        ] {
            s.last_run = Some(at(late));
            let next = s.next(&zone).unwrap();
            assert!(check(next.date), "{:?} after {late}: {next}", s.when);
            assert!(compare_date_specs(&next, &at(late)).is_gt());
        }
    }
}

/// Successive next runs only move forward in real time (a deterministic sweep: every rule, from
/// every hour of the autumn and spring days and some ordinary ones).
#[test]
fn successive_next_runs_move_forward_in_real_time() {
    let zone = warsaw();
    let rules = [
        "codziennie o 2:30",
        "co 2 dni o 9",
        "co tydzień o 9",
        "co 2 tygodnie w poniedziałek o 9",
        "w dni robocze o 8",
        "co miesiąc o 7",
        "co roku o 9",
        "co 15 minut",
        "co pół godziny",
        "co godzinę",
        "co 3 godziny",
        "co 90 minut",
    ];
    let created = local(2026, 10, 20, 10, 0);
    let starts: Vec<DateSpec> = (0..24)
        .flat_map(|h| {
            [
                format!("2026-10-25 {h:02}:00"),
                format!("2026-10-25 {h:02}:37"),
                format!("2026-03-29 {h:02}:15"),
                format!("2026-11-22 {h:02}:59"),
            ]
        })
        .map(|t| at(&t))
        .collect();
    for rule in rules {
        let when = parse_when(rule, &created, UiLocale::Polish).unwrap();
        for start in &starts {
            // The real instant of each run: the earliest one at or after the run before it.
            let mut prev_wall = *start;
            let mut prev = earliest_at_or_after(&prev_wall, None, &zone).unwrap();
            for _ in 0..40 {
                let next = next_run(&when, &prev_wall, &zone).unwrap();
                let real = earliest_at_or_after(&next, Some(prev), &zone);
                assert!(
                    real.is_some_and(|r| r > prev),
                    "{rule}: {next} after {prev_wall} ({prev}) is not later in real time"
                );
                prev = real.unwrap();
                prev_wall = next;
            }
        }
    }
}

/// The earliest instant after `after` (None: any) at which the clock reads `spec` (a time a
/// spring-forward skips: an instant after the gap).
fn earliest_at_or_after(
    spec: &DateSpec,
    after: Option<Timestamp>,
    zone: &TimeZone,
) -> Option<Timestamp> {
    let dt = spec.date.to_datetime(spec.time.unwrap());
    let amb = zone.to_ambiguous_timestamp(dt);
    let copies = [amb.earlier().ok()?, amb.later().ok()?];
    copies
        .into_iter()
        .filter(|c| after.is_none_or(|a| *c > a))
        .filter(|c| Now::from(&c.to_zoned_datetime(zone.clone())).datetime >= dt)
        .min()
}
