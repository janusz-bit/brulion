//! Small helpers shared by the module's files (the Qt string behaviours the crate needs and no
//! shared crate has yet).

use std::cmp::Ordering;

use brulion_util::strings::{cut_length, utf16_cmp};
use brulion_util::unicode::case_fold_char;
use jiff::civil::Date;

/// `QString::truncate(max)`: at most `max` UTF-16 units, never half of a surrogate pair.
pub(crate) fn cut(text: &str, max: usize) -> String {
    text[..cut_length(text, max)].to_owned()
}

/// `QString::compare(a, b, Qt::CaseInsensitive)` as an ordering (simple case folding of every
/// character, then UTF-16 order).
pub(crate) fn compare_ignoring_case(a: &str, b: &str) -> Ordering {
    let a: String = a.chars().map(case_fold_char).collect();
    let b: String = b.chars().map(case_fold_char).collect();
    utf16_cmp(&a, &b)
}

/// `QDate::toJulianDay`.
pub(crate) fn julian_day(date: Date) -> i64 {
    crate::rrule::epoch_days(date) + 2_440_588
}

/// `date` moved by `days`, or `date` itself when that leaves the years jiff holds.
pub(crate) fn add_days_or(date: Date, days: i64) -> Date {
    brulion_dates::add_days(date, days).unwrap_or(date)
}

/// `QString::trimmed().toUpper()`.
pub(crate) fn trimmed_upper(text: &str) -> String {
    brulion_util::unicode::to_upper(text.trim())
}

/// `QDateTime::toUTC().toString(Qt::ISODateWithMs)`: "2026-11-20T09:00:00.000Z".
pub(crate) fn format_iso_ms(at: jiff::Timestamp) -> String {
    let z = at.to_zoned_datetime(jiff::tz::TimeZone::UTC);
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z",
        z.year(),
        z.month(),
        z.day(),
        z.hour(),
        z.minute(),
        z.second(),
        z.millisecond()
    )
}

/// `QDateTime::fromString(text, Qt::ISODateWithMs)` as an instant (a time without a zone is read
/// as UTC: the crate reads no system zone, R7); `None` where Qt's date-time is invalid.
pub(crate) fn parse_iso_ms(text: &str) -> Option<jiff::Timestamp> {
    let parsed = brulion_qt::date_time_from_iso(text)?;
    jiff::Timestamp::from_millisecond(parsed.utc_ms(0)).ok()
}
