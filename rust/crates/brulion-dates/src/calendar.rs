//! Calendar helpers for local, time-zone-less dates (`dates/local.h`), and the date arithmetic of
//! `QDate` the rest of the crate builds on.
//!
//! Dates are [`jiff::civil::Date`]. jiff's range is -9999 … 9999 with a year 0 (proleptic ISO);
//! `QDate` has no year 0 and reaches far beyond 9999. Every public result outside
//! [`MIN_SUPPORTED_YEAR`] … [`MAX_SUPPORTED_YEAR`] is rejected in both, so the two agree on
//! everything they return; arithmetic that leaves jiff's range gives `None` where `QDate` gives
//! a date the C++ rejects next.

use std::cmp::Ordering;

use jiff::Span;
use jiff::civil::{Date, Time, Weekday};

/// The first year a note can contain: tokens are written as four-digit "YYYY-MM-DD" (QDate has
/// no year 0, so 0001 is the first).
pub const MIN_SUPPORTED_YEAR: i32 = 1;
/// The last year a note can contain.
pub const MAX_SUPPORTED_YEAR: i32 = 9999;

/// A date and an optional wall-clock time, as notes write them (`types.h`'s `DateSpec`). Always
/// valid: what the C++ keeps as an invalid `DateSpec` is `None` here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct DateSpec {
    pub date: Date,
    pub time: Option<Time>,
}

impl DateSpec {
    pub fn new(date: Date, time: Option<Time>) -> Self {
        DateSpec { date, time }
    }

    /// A date without a time.
    pub fn day(date: Date) -> Self {
        DateSpec { date, time: None }
    }

    pub fn has_time(&self) -> bool {
        self.time.is_some()
    }
}

/// "YYYY-MM-DD" or "YYYY-MM-DD HH:mm" (the canonical on-disk form).
impl std::fmt::Display for DateSpec {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&iso_date(self.date))?;
        if let Some(t) = self.time {
            write!(f, " {:02}:{:02}", t.hour(), t.minute())?;
        }
        Ok(())
    }
}

/// "YYYY-MM-DD" (`QDate::toString("yyyy-MM-dd")`).
pub fn iso_date(date: Date) -> String {
    format!("{:04}-{:02}-{:02}", date.year(), date.month(), date.day())
}

/// "HH:mm".
pub fn clock_time(time: Time) -> String {
    format!("{:02}:{:02}", time.hour(), time.minute())
}

/// A date within [`MIN_SUPPORTED_YEAR`] … [`MAX_SUPPORTED_YEAR`].
pub fn is_supported_date(date: Date) -> bool {
    (MIN_SUPPORTED_YEAR..=MAX_SUPPORTED_YEAR).contains(&i32::from(date.year()))
}

/// The date of `year`-`month`-`day` (`QDate(y, m, d)` when valid).
pub fn make_date(year: i64, month: i64, day: i64) -> Option<Date> {
    Date::new(
        i16::try_from(year).ok()?,
        i8::try_from(month).ok()?,
        i8::try_from(day).ok()?,
    )
    .ok()
}

/// `QTime(hour, minute)` when valid.
pub fn make_time(hour: i64, minute: i64) -> Option<Time> {
    Time::new(i8::try_from(hour).ok()?, i8::try_from(minute).ok()?, 0, 0).ok()
}

/// `QDate::addDays`.
pub fn add_days(date: Date, days: i64) -> Option<Date> {
    date.checked_add(Span::new().try_days(days).ok()?).ok()
}

/// `QDate::addMonths` (the day clamped to the month's length).
pub fn add_months(date: Date, months: i64) -> Option<Date> {
    date.checked_add(Span::new().try_months(months).ok()?).ok()
}

/// `QDate::addYears` (29 February becomes the 28th in a common year).
pub fn add_years(date: Date, years: i64) -> Option<Date> {
    date.checked_add(Span::new().try_years(years).ok()?).ok()
}

/// `QDate::daysTo`: days from `from` to `to`.
pub fn days_to(from: Date, to: Date) -> i64 {
    from.until(to)
        .map(|span| i64::from(span.get_days()))
        .unwrap_or(0)
}

/// `QDate::dayOfWeek`: 1 = Monday … 7 = Sunday.
pub fn day_of_week(date: Date) -> i32 {
    i32::from(date.weekday().to_monday_one_offset())
}

/// The weekday of a number 1 = Monday … 7 = Sunday.
pub fn weekday_of(day: i32) -> Option<Weekday> {
    Weekday::from_monday_one_offset(i8::try_from(day).ok()?).ok()
}

fn is_ascii_digit(c: u8) -> bool {
    c.is_ascii_digit()
}

/// The value of `count` ASCII digits at `pos`, or None.
fn digits_at(s: &[u8], pos: usize, count: usize) -> Option<i64> {
    let digits = s.get(pos..pos + count)?;
    digits.iter().try_fold(0i64, |v, &c| {
        is_ascii_digit(c).then(|| v * 10 + i64::from(c - b'0'))
    })
}

/// "YYYY-MM-DD" at the start of `s` (exactly 10 bytes consumed).
fn iso_date_prefix(s: &[u8]) -> Option<Date> {
    if s.len() < 10 || s[4] != b'-' || s[7] != b'-' {
        return None;
    }
    let date = make_date(
        digits_at(s, 0, 4)?,
        digits_at(s, 5, 2)?,
        digits_at(s, 8, 2)?,
    )?;
    is_supported_date(date).then_some(date)
}

/// "H:mm" / "HH:mm" with optional ":ss" or ":ss.fff" (dropped) covering all of `s`.
fn lenient_time(s: &[u8]) -> Option<Time> {
    let colon = s.iter().position(|&c| c == b':')?;
    if !(1..=2).contains(&colon) {
        return None;
    }
    let h = digits_at(s, 0, colon)?;
    let m = digits_at(s, colon + 1, 2)?;
    if h > 23 || m > 59 {
        return None;
    }
    let mut rest = &s[colon + 3..];
    if !rest.is_empty() {
        if rest.len() < 3 || rest[0] != b':' || digits_at(rest, 1, 2).is_none() {
            return None;
        }
        rest = &rest[3..];
        // Any number of fraction digits: only checked to be digits.
        if !rest.is_empty()
            && (rest.len() < 2 || rest[0] != b'.' || !rest[1..].iter().copied().all(is_ascii_digit))
        {
            return None;
        }
    }
    make_time(h, m)
}

/// A date as written in notes: "YYYY-MM-DD", "YYYY-MM-DD HH:mm" or "YYYY-MM-DDTHH:mm". Lenient
/// about what imported files hold: surrounding whitespace, several spaces before the time, a
/// one-digit hour ("9:05") and seconds ("09:00:59", dropped). None for anything else, including
/// impossible dates ("2026-02-30") and times ("24:00").
pub fn parse_date_spec(text: &str) -> Option<DateSpec> {
    let s = text.trim();
    let date = iso_date_prefix(s.as_bytes())?;
    if s.len() == 10 {
        return Some(DateSpec::day(date));
    }
    let rest = &s[10..];
    let rest = if let Some(r) = rest.strip_prefix('T') {
        r
    } else if rest.starts_with(char::is_whitespace) {
        rest.trim()
    } else {
        return None;
    };
    lenient_time(rest.as_bytes()).map(|time| DateSpec::new(date, Some(time)))
}

/// Strict "YYYY-MM-DD" (no whitespace, an existing day within the supported years).
pub fn parse_iso_date(text: &str) -> Option<Date> {
    if text.len() != 10 {
        return None;
    }
    iso_date_prefix(text.as_bytes())
}

/// A wall-clock time "H:mm" or "HH:mm" (00:00–23:59, surrounding whitespace allowed).
pub fn parse_clock_time(text: &str) -> Option<Time> {
    let s = text.trim().as_bytes();
    let colon = s.iter().position(|&c| c == b':')?;
    if !(1..=2).contains(&colon) || s.len() != colon + 3 {
        return None;
    }
    lenient_time(s)
}

/// Chronological order for sorting: a bare date before any date-time on the same day.
pub fn compare_date_specs(a: &DateSpec, b: &DateSpec) -> Ordering {
    a.date.cmp(&b.date).then_with(|| match (a.time, b.time) {
        (None, None) => Ordering::Equal,
        (None, Some(_)) => Ordering::Less,
        (Some(_), None) => Ordering::Greater,
        (Some(x), Some(y)) => x.cmp(&y),
    })
}

/// [`compare_date_specs`] for optional specs: a missing (the C++'s invalid) spec sorts after
/// every valid one.
pub fn compare_optional_date_specs(a: Option<&DateSpec>, b: Option<&DateSpec>) -> Ordering {
    match (a, b) {
        (Some(a), Some(b)) => compare_date_specs(a, b),
        (None, None) => Ordering::Equal,
        (None, Some(_)) => Ordering::Greater,
        (Some(_), None) => Ordering::Less,
    }
}

/// The first day of the week containing `date` for the given first weekday.
pub fn start_of_week(date: Date, week_start: Weekday) -> Option<Date> {
    let start = i64::from(week_start.to_monday_one_offset());
    add_days(date, -((i64::from(day_of_week(date)) - start + 7) % 7))
}

/// The last day of the week containing `date`.
pub fn end_of_week(date: Date, week_start: Weekday) -> Option<Date> {
    add_days(start_of_week(date, week_start)?, 6)
}

/// The first day of the month containing `date`.
pub fn start_of_month(date: Date) -> Date {
    date.first_of_month()
}

/// The last day of the month containing `date`.
pub fn end_of_month(date: Date) -> Date {
    date.last_of_month()
}

/// A week-start setting from untrusted input (synced config, QML): 1–6 are Monday–Saturday, 0
/// and 7 are Sunday (both the JavaScript and the Qt convention); anything else is Monday.
pub fn sanitize_week_start(value: i64) -> Weekday {
    match value {
        0 | 7 => Weekday::Sunday,
        1..=6 => weekday_of(value as i32).unwrap_or(Weekday::Monday),
        _ => Weekday::Monday,
    }
}
