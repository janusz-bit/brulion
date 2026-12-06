//! The ISO instants of the devices' JSON: `QDateTime::fromString(text, Qt::ISODateWithMs)` →
//! `toUTC()` and `toString(Qt::ISODateWithMs)` of a UTC time, as milliseconds since the epoch. A
//! text without a zone is local time to Qt; this crate reads no system zone (R7), so it is read as
//! UTC (a known difference).

use brulion_qt::{IsoZone, date_time_from_iso};

/// Days from 1970-01-01 to the civil date (proleptic Gregorian).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The civil date of a day count (the inverse of [`days_from_civil`]).
fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// The instant a text names, in milliseconds since the epoch (UTC); `None`: not an ISO date and
/// time (or beyond year 9999).
pub fn parse_iso_ms(text: &str) -> Option<i64> {
    let t = date_time_from_iso(text)?;
    if t.year > 9999 {
        return None;
    }
    let days = days_from_civil(i64::from(t.year), i64::from(t.month), i64::from(t.day));
    let seconds =
        days * 86_400 + i64::from(t.hour) * 3600 + i64::from(t.minute) * 60 + i64::from(t.second);
    let offset = match t.zone {
        IsoZone::Local | IsoZone::Utc => 0,
        IsoZone::Offset(s) => i64::from(s),
    };
    Some((seconds - offset) * 1000 + i64::from(t.msec))
}

/// `toString(Qt::ISODateWithMs)` of the UTC instant: "2026-12-03T10:00:00.000Z".
pub fn iso_ms(ms: i64) -> String {
    let secs = ms.div_euclid(1000);
    let msec = ms.rem_euclid(1000);
    let days = secs.div_euclid(86_400);
    let rest = secs.rem_euclid(86_400);
    let (y, m, d) = civil_from_days(days);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.{msec:03}Z",
        rest / 3600,
        rest % 3600 / 60,
        rest % 60
    )
}
