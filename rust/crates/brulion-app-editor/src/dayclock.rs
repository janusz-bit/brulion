//! The local date for every open page (`dayclock.h`): the pure part of `DayClock` — the date seen
//! last, whether a new reading of the wall clock is another day (`dayChanged`), and how long the
//! host's one timer waits until it reads the clock again: until the next midnight (one second
//! past it), at least a second and at most an hour (the clock or the time zone may jump: suspend,
//! travel). The timer, the clock and the shared instance are the host's (R7): it calls
//! [`DayClock::check`] when its timer fires and starts the timer again for
//! [`next_check_delay`].
//!
//! ```
//! use brulion_app_editor::dayclock::{DayClock, next_check_delay};
//! use jiff::civil::date;
//! use jiff::tz::TimeZone;
//!
//! let mut clock = DayClock::new(date(2026, 12, 4).at(23, 59, 0, 0));
//! assert_eq!(next_check_delay(date(2026, 12, 4).at(23, 59, 0, 0), &TimeZone::UTC).as_millis(), 61_000);
//! assert_eq!(clock.check(date(2026, 12, 4).at(23, 59, 30, 0)), None);
//! assert_eq!(clock.check(date(2026, 12, 5).at(0, 0, 1, 0)), Some(date(2026, 12, 5)));
//! ```
//!
//! # Where it matches Qt on purpose
//!
//! * The wait is `QDateTime::msecsTo` between two local times: the milliseconds that really pass
//!   in `zone` (a daylight-saving change before midnight counts), a local time in a gap or a fold
//!   read as `QDateTime` reads it (jiff's "compatible" disambiguation, as
//!   `brulion_markdown::logbook`), clamped to 1 000 … 3 600 000 ms.
//!
//! # Differences
//!
//! * The zone is a parameter (the C++: the process's local zone), `now` a civil date-time.
//! * A date is always valid: the C++'s "an invalid date changes nothing" has no counterpart. On
//!   9999-12-31 (no next day in jiff) the wait is the longest, an hour.
//! * No timer, no signal: [`DayClock::check`] returns the new day.

use std::time::Duration;

use jiff::civil::{Date, DateTime, Time};
use jiff::tz::TimeZone;

/// The shortest wait (ms): never a busy loop.
pub const MIN_WAIT_MS: i64 = 1000;
/// The longest wait (ms): an hour.
pub const MAX_WAIT_MS: i64 = 3600 * 1000;

/// The date seen last ("today").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DayClock {
    day: Date,
}

impl DayClock {
    /// The date of `now`.
    pub fn new(now: DateTime) -> Self {
        DayClock { day: now.date() }
    }

    /// The date seen last.
    pub fn today(&self) -> Date {
        self.day
    }

    /// The wall clock read `now`: its date when it is another than the one seen last (the C++'s
    /// `dayChanged`), now seen; `None` otherwise.
    pub fn check(&mut self, now: DateTime) -> Option<Date> {
        let day = now.date();
        if day == self.day {
            return None;
        }
        self.day = day;
        Some(day)
    }
}

/// Milliseconds since the epoch of the local time `dt` in `zone`.
fn epoch_ms(dt: DateTime, zone: &TimeZone) -> Option<i64> {
    let ts = zone.to_ambiguous_timestamp(dt).compatible().ok()?;
    Some(ts.as_millisecond())
}

/// How long the timer waits after the wall clock read `now` (in `zone`): until one second past the
/// next midnight, at least [`MIN_WAIT_MS`], at most [`MAX_WAIT_MS`].
pub fn next_check_delay(now: DateTime, zone: &TimeZone) -> Duration {
    let next = now
        .date()
        .tomorrow()
        .ok()
        .map(|d| d.to_datetime(Time::constant(0, 0, 1, 0)));
    let ms = match (next.and_then(|n| epoch_ms(n, zone)), epoch_ms(now, zone)) {
        (Some(next), Some(now)) => next - now,
        _ => MAX_WAIT_MS,
    };
    Duration::from_millis(ms.clamp(MIN_WAIT_MS, MAX_WAIT_MS) as u64)
}
