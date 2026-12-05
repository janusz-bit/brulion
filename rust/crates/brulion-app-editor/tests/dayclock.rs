//! `DayClock`'s pure part: `tst_editor_controller`'s `dayClockFollowsMidnight` (the date seen last,
//! the change at midnight, a jump of the clock noticed, the timer's wait "by this clock: 2 s"); the
//! timer itself and `midnightRefreshesAnOpenPage` are the host's and the controller's.

use std::time::Duration;

use brulion_app_editor::dayclock::{DayClock, next_check_delay};
use jiff::civil::date;
use jiff::tz::TimeZone;

#[test]
fn day_clock_follows_midnight() {
    let now = date(2026, 10, 16).at(23, 59, 59, 0);
    let mut clock = DayClock::new(now);
    assert_eq!(clock.today(), date(2026, 10, 16));
    assert_eq!(clock.check(now), None);
    // The timer is armed for just after midnight (by this clock: 2 s).
    assert_eq!(
        next_check_delay(now, &TimeZone::UTC),
        Duration::from_secs(2)
    );
    let after = date(2026, 10, 17).at(0, 0, 1, 0);
    assert_eq!(clock.check(after), Some(date(2026, 10, 17)));
    assert_eq!(clock.check(after), None);
    // The clock jumps (travel, suspend): noticed at the next check.
    assert_eq!(
        clock.check(date(2026, 10, 15).at(12, 0, 0, 0)),
        Some(date(2026, 10, 15))
    );
    assert_eq!(clock.today(), date(2026, 10, 15));
}

#[test]
fn the_wait_is_clamped() {
    let utc = TimeZone::UTC;
    // At most an hour …
    assert_eq!(
        next_check_delay(date(2026, 10, 16).at(9, 0, 0, 0), &utc),
        Duration::from_secs(3600)
    );
    // Half a second before 00:00:01: the next midnight is tomorrow's (the C++'s `addDays(1)`).
    assert_eq!(
        next_check_delay(date(2026, 10, 17).at(0, 0, 0, 500_000_000), &utc),
        Duration::from_secs(3600)
    );
    // Just before midnight: what is left (never under a second in UTC).
    assert_eq!(
        next_check_delay(date(2026, 10, 16).at(23, 59, 59, 999_000_000), &utc),
        Duration::from_millis(1001)
    );
    assert_eq!(
        next_check_delay(date(2026, 10, 16).at(23, 59, 0, 500_000_000), &utc),
        Duration::from_millis(60_500)
    );
    // The last day jiff knows: the longest wait.
    assert_eq!(
        next_check_delay(date(9999, 12, 31).at(23, 59, 59, 0), &utc),
        Duration::from_secs(3600)
    );
}

#[test]
fn the_wait_counts_real_time_across_daylight_saving() {
    // Chile changes its clocks at midnight (2026-09-06 00:00 → 01:00, America/Santiago): from
    // 23:59:00 on the 5th, one second past "midnight" — a time that does not exist, read as
    // 01:00:01 — is 1 min 1 s of real time away.
    let zone = TimeZone::get("America/Santiago").unwrap();
    assert_eq!(
        next_check_delay(date(2026, 9, 5).at(23, 59, 0, 0), &zone),
        Duration::from_millis(61_000)
    );
}
