//! `QDateTime::fromString(text, Qt::ISODate)` read into an instant (`brulion_qt::date_time_from_iso`
//! gives the fields and the zone the text names; the importers need the instant, to write it as a
//! wall-clock time in the import's zone). A text without a zone is local time to Qt — the system's
//! zone.

use brulion_qt::{IsoDateTime, IsoZone, date_time_from_iso};
use jiff::Timestamp;
use jiff::civil::{DateTime, date};
use jiff::tz::{Offset, TimeZone};

/// The instant of a parsed ISO date and time; `None` beyond year 9999.
pub fn instant_of(t: &IsoDateTime) -> Option<Timestamp> {
    if t.year > 9999 {
        return None;
    }
    let day24 = t.hour >= 24;
    let mut dt: DateTime = date(t.year as i16, t.month as i8, t.day as i8).at(
        if day24 { 0 } else { t.hour as i8 },
        t.minute as i8,
        t.second as i8,
        i32::from(t.msec) * 1_000_000,
    );
    // "T24:00" is the next day's 00:00 (Qt's `fromIsoTimeString`).
    if day24 {
        dt = dt.tomorrow().ok()?;
    }
    match t.zone {
        IsoZone::Utc => Offset::UTC.to_timestamp(dt).ok(),
        IsoZone::Offset(seconds) => Offset::from_seconds(seconds).ok()?.to_timestamp(dt).ok(),
        IsoZone::Local => TimeZone::system().to_timestamp(dt).ok(),
    }
}

/// The instant a text names (`QDateTime::fromString(text, Qt::ISODate)` / `Qt::ISODateWithMs`);
/// `None` for anything else.
pub fn iso_instant(text: &str) -> Option<Timestamp> {
    instant_of(&date_time_from_iso(text)?)
}
