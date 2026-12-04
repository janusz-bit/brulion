//! Calendar dates across the bridge: `QDate` ↔ [`jiff::civil::Date`]. C++: `bridge/dates.h`
//! (`bridge::toRust(QDate)`, `bridge::toQDate(rs::Date)`).
//!
//! A [`ffi::Date`] counts years as `QDate` does — no year 0, 1 BC is -1 — while jiff counts
//! astronomically (1 BC is 0); the conversion is here and nowhere else. jiff's range is the years
//! -9999 … 9999: a date outside it, and `{0, 0, 0}` (an invalid `QDate`), is no date in Rust.

use crate::status::{Status, StatusCode};
use jiff::civil;

#[cxx::bridge(namespace = "brulion::rs")]
mod ffi {
    /// A calendar date with QDate's years (no year 0). {0, 0, 0}: none.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    struct Date {
        year: i32,
        month: u8,
        day: u8,
    }

    /// A date or why there is none.
    #[derive(Debug, Clone, PartialEq, Eq)]
    struct DateResult {
        status: Status,
        date: Date,
    }

    extern "C++" {
        include!("brulion-bridge/status.rs.h");
        type Status = crate::status::Status;
    }

    extern "Rust" {
        /// `date` moved by `days` (negative: back).
        fn date_add_days(date: Date, days: i64) -> DateResult;
        /// The ISO weekday: 1 Monday … 7 Sunday; 0 for no date.
        fn date_iso_weekday(date: Date) -> u8;
        /// A date written exactly "yyyy-MM-dd" (ISO 8601's calendar date, ASCII digits; years
        /// 0001 … 9999). Stricter than QDate::fromString(…, Qt::ISODate), which also takes other
        /// punctuation for the dashes and text after the date.
        fn date_from_iso(text: &str) -> DateResult;
    }
}

pub use ffi::{Date, DateResult};

impl Date {
    /// No date (an invalid QDate).
    pub const NONE: Date = Date {
        year: 0,
        month: 0,
        day: 0,
    };

    /// The date in jiff's terms; `None` for no date or one outside jiff's years.
    pub fn to_jiff(self) -> Option<civil::Date> {
        if self.year == 0 {
            return None;
        }
        // QDate: … -2 (2 BC), -1 (1 BC), 1, 2 …; jiff: … -1 (2 BC), 0 (1 BC), 1, 2 …
        let year = if self.year < 0 {
            self.year + 1
        } else {
            self.year
        };
        let year = i16::try_from(year).ok()?;
        let month = i8::try_from(self.month).ok()?;
        let day = i8::try_from(self.day).ok()?;
        civil::Date::new(year, month, day).ok()
    }

    pub fn from_jiff(date: civil::Date) -> Self {
        let year = i32::from(date.year());
        Date {
            year: if year <= 0 { year - 1 } else { year },
            month: date.month() as u8,
            day: date.day() as u8,
        }
    }
}

impl DateResult {
    fn ok(date: civil::Date) -> Self {
        Self {
            status: Status::ok(),
            date: Date::from_jiff(date),
        }
    }

    fn error(code: StatusCode, message: impl Into<String>) -> Self {
        Self {
            status: Status::error(code, message),
            date: Date::NONE,
        }
    }
}

fn date_add_days(date: Date, days: i64) -> DateResult {
    let Some(start) = date.to_jiff() else {
        return DateResult::error(StatusCode::Invalid, format!("no date: {date:?}"));
    };
    let moved = jiff::Span::new()
        .try_days(days)
        .ok()
        .and_then(|span| start.checked_add(span).ok());
    match moved {
        Some(moved) => DateResult::ok(moved),
        None => DateResult::error(
            StatusCode::OutOfRange,
            format!("{date:?} + {days} days is past the years -9999 … 9999"),
        ),
    }
}

fn date_iso_weekday(date: Date) -> u8 {
    date.to_jiff()
        .map_or(0, |d| d.weekday().to_monday_one_offset() as u8)
}

fn date_from_iso(text: &str) -> DateResult {
    let bytes = text.as_bytes();
    let shape = bytes.len() == 10
        && bytes[4] == b'-'
        && bytes[7] == b'-'
        && bytes
            .iter()
            .enumerate()
            .all(|(i, b)| i == 4 || i == 7 || b.is_ascii_digit());
    if !shape {
        return DateResult::error(StatusCode::Invalid, format!("not yyyy-MM-dd: {text:?}"));
    }
    let number = |range: std::ops::Range<usize>| text[range].parse::<i32>().unwrap_or(-1);
    let date = Date {
        year: number(0..4),
        month: number(5..7) as u8,
        day: number(8..10) as u8,
    };
    match date.to_jiff() {
        Some(d) => DateResult::ok(d),
        None => DateResult::error(StatusCode::Invalid, format!("no such date: {text:?}")),
    }
}
