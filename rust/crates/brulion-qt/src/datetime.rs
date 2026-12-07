//! `QDate::fromString(text, Qt::ISODate)` and `QDateTime::fromString(text, Qt::ISODate)`, ported
//! from Qt 6.12's `qdatetime.cpp` (`fromIsoTimeString`, `fromOffsetString`, `readInt`): the
//! fields as written and the zone the text names, no time zone database.
//!
//! Positions count UTF-16 units, as Qt's do: "2026—11—29" (an em dash is punctuation) is a date.
//!
//! What needs the system's zone is left to the caller: a local time is [`IsoZone::Local`] with
//! its fields as written (Qt moves a local time inside a daylight-saving gap on by the gap), and
//! "…T24:00" is the next day's 00:00, which Qt takes as the start of that day in the zone (a gap at
//! midnight would make it later).

use crate::number::{string_to_i32, strntoull};
use crate::text::utf16_to_latin1;

/// The zone a date-time text names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IsoZone {
    /// None: local wall-clock time (`Qt::LocalTime`).
    Local,
    /// "Z", or an offset of 0 (`QTimeZone::fromSecondsAheadOfUtc(0)` is `Qt::UTC`).
    Utc,
    /// "±hh[:mm]": seconds ahead of UTC (`Qt::OffsetFromUTC`, never 0).
    Offset(i32),
}

/// A date and time as `QDateTime::fromString(…, Qt::ISODate)` gives it: its fields (in its own
/// zone, as `toString()` writes them) and its zone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IsoDateTime {
    /// 1 … 9999, or 10000 for "9999-12-31T24:00" (`QDate` goes on).
    pub year: i32,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
    pub msec: u16,
    pub zone: IsoZone,
}

impl IsoDateTime {
    /// Seconds ahead of UTC the text named (`None` for local time).
    pub fn offset_seconds(&self) -> Option<i32> {
        match self.zone {
            IsoZone::Local => None,
            IsoZone::Utc => Some(0),
            IsoZone::Offset(s) => Some(s),
        }
    }

    /// `QDateTime::toMSecsSinceEpoch()`: milliseconds since 1970-01-01 00:00 UTC. A local time
    /// (no zone in the text) is taken to be `local_offset_seconds` ahead of UTC — what the
    /// system's zone says in the C++; a caller with no zone passes 0 (and lists the difference).
    pub fn utc_ms(&self, local_offset_seconds: i32) -> i64 {
        let offset = i64::from(self.offset_seconds().unwrap_or(local_offset_seconds));
        let days = days_from_civil(
            i64::from(self.year),
            i64::from(self.month),
            i64::from(self.day),
        );
        let seconds = days * 86_400
            + i64::from(self.hour) * 3_600
            + i64::from(self.minute) * 60
            + i64::from(self.second)
            - offset;
        seconds * 1000 + i64::from(self.msec)
    }
}

/// Days from 1970-01-01 to a proleptic Gregorian date (Hinnant's `days_from_civil`).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn days_in_month(year: i32, month: u8) -> u8 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        // (Proleptic Gregorian, as QDate.)
        _ if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 => 29,
        _ => 28,
    }
}

/// Qt's `readInt`: ASCII digits only (no sign, no white space), the whole text, no overflow.
fn read_int(units: &[u16]) -> Option<u64> {
    if units.is_empty() {
        return None;
    }
    let latin1 = utf16_to_latin1(units);
    if !latin1[0].is_ascii_digit() {
        return None;
    }
    match strntoull(&latin1, 10) {
        Some((value, used)) if used == latin1.len() => Some(value),
        _ => None,
    }
}

fn unit_char(u: u16) -> Option<char> {
    char::from_u32(u32::from(u))
}

fn index_of(units: &[u16], c: u8) -> Option<usize> {
    units.iter().position(|&u| u == u16::from(c))
}

/// `QDate::fromString(text, Qt::ISODate)` on UTF-16 units: (year, month, day).
fn date_from_units(s: &[u16]) -> Option<(i32, u8, u8)> {
    let punct = |u: u16| unit_char(u).is_some_and(brulion_util::unicode::is_punct);
    let digit = |u: u16| unit_char(u).is_some_and(brulion_util::unicode::is_digit);
    if s.len() < 10 || !punct(s[4]) || !punct(s[7]) || (s.len() != 10 && digit(s[10])) {
        return None;
    }
    let year = read_int(&s[..4])?;
    let month = read_int(&s[5..7])?;
    let day = read_int(&s[8..10])?;
    if year == 0 || year > 9999 || !(1..=12).contains(&month) {
        return None;
    }
    let (year, month) = (year as i32, month as u8);
    (1..=u64::from(days_in_month(year, month)))
        .contains(&day)
        .then_some((year, month, day as u8))
}

/// `QDate::fromString(text, Qt::ISODate)`: "yyyy-MM-dd" with any punctuation as the separators,
/// years 1 … 9999; (year, month, day).
pub fn date_from_iso(text: &str) -> Option<(i32, u8, u8)> {
    let units: Vec<u16> = text.encode_utf16().collect();
    date_from_units(&units)
}

/// Qt's `fromOffsetString`: "±HH[[:]mm]" as seconds ahead of UTC.
fn offset_from_units(s: &[u16]) -> Option<i32> {
    if s.len() < 2 || s.len() > 6 {
        return None;
    }
    let sign = match s[0] {
        0x2b => 1,
        0x2d => -1,
        _ => return None,
    };
    let time = &s[1..];
    let (hh_len, mm_index) = match index_of(time, b':') {
        None => (2, 2),
        Some(i) => (i, i + 1),
    };
    let hh = &time[..hh_len.min(time.len())];
    let hour =
        string_to_i32(&String::from_utf16_lossy(hh)).filter(|_| hh.iter().all(|&u| u < 0x100))?;
    if hour > 23 {
        return None;
    }
    let mm = &time[mm_index.min(time.len())..];
    let minute = if mm.is_empty() {
        0
    } else {
        string_to_i32(&String::from_utf16_lossy(mm)).filter(|_| mm.iter().all(|&u| u < 0x100))?
    };
    if !(0..=59).contains(&minute) {
        return None;
    }
    Some(sign * (hour * 60 + minute) * 60)
}

/// Qt's `fromIsoTimeString` (ISO): "HH[:mm[:ss]][.fff]", the fraction in the unit it follows;
/// (hour, minute, second, msec, is 24:00).
fn time_from_units(mut s: &[u16]) -> Option<(u8, u8, u8, u16, bool)> {
    let mut tail: &[u16] = &[];
    let dot = index_of(s, b'.');
    let comma = index_of(s, b',');
    if let Some(dot) = dot {
        tail = &s[dot + 1..];
        if index_of(tail, b'.').is_some() {
            return None;
        }
        s = &s[..dot];
    } else if let Some(comma) = comma {
        tail = &s[comma + 1..];
        s = &s[..comma];
    }
    if index_of(tail, b',').is_some() {
        return None;
    }
    let frac = read_int(tail);
    if tail.is_empty() {
        if dot.is_some() || comma.is_some() {
            return None;
        }
    } else if frac.is_none() {
        return None;
    }
    let mut fraction = match frac {
        Some(f) => f as f64 * 0.1f64.powf(tail.len() as f64),
        None => 0.0,
    };
    if s.len() < 2 || s.len() > 8 {
        return None;
    }
    let mut hour = read_int(&s[..2])?;
    if hour > 24 {
        return None;
    }
    let mut minute = 0u64;
    if s.len() > 2 {
        let parsed = if s[2] == u16::from(b':') && s.len() > 4 {
            read_int(&s[3..5])
        } else {
            None
        };
        minute = parsed.filter(|&m| m < 60)?;
    } else if frac.is_some() {
        fraction *= 60.0;
        minute = fraction as u64;
        fraction -= minute as f64;
    }
    let mut second = 0u64;
    if s.len() > 5 {
        let parsed = if s[5] == u16::from(b':') && s.len() == 8 {
            read_int(&s[6..8])
        } else {
            None
        };
        second = parsed.filter(|&v| v < 60)?;
    } else if frac.is_some() {
        fraction *= 60.0;
        second = fraction as u64;
        fraction -= second as f64;
    }
    // Rounded to the nearest millisecond (qRound: a tie away from zero).
    let mut msec = if frac.is_some() {
        (1000.0 * fraction + 0.5).floor() as u64
    } else {
        0
    };
    if msec == 1000 {
        // (ISO: the overflow goes into the other fields.)
        msec = 0;
        second += 1;
        if second == 60 {
            second = 0;
            minute += 1;
            if minute == 60 {
                minute = 0;
                hour += 1;
            }
        }
    }
    let mut midnight24 = false;
    if hour == 24 && minute == 0 && second == 0 && msec == 0 {
        midnight24 = true;
        hour = 0;
    }
    // QTime(h, m, s, ms) is valid for 0–23, 0–59, 0–59, 0–999.
    if hour > 23 || minute > 59 || second > 59 {
        return None;
    }
    Some((
        hour as u8,
        minute as u8,
        second as u8,
        msec as u16,
        midnight24,
    ))
}

fn next_day(year: i32, month: u8, day: u8) -> (i32, u8, u8) {
    if day < days_in_month(year, month) {
        (year, month, day + 1)
    } else if month < 12 {
        (year, month + 1, 1)
    } else {
        (year + 1, 1, 1)
    }
}

/// `QDateTime::fromString(text, Qt::ISODate)`: "yyyy-MM-dd" (the start of the day, local),
/// or with "T" (any case) or a space and a time ("HH[:mm[:ss]][.fff]", a fraction of the field it
/// follows), then "Z" (any case) or "±HH[[:]mm]" (the last sign in the text). `None` where Qt
/// gives an invalid `QDateTime` (an offset beyond ±16 hours included).
pub fn date_time_from_iso(text: &str) -> Option<IsoDateTime> {
    let units: Vec<u16> = text.encode_utf16().collect();
    if units.len() < 10 {
        return None;
    }
    let (year, month, day) = date_from_units(&units[..10])?;
    let at = |year, month, day, (hour, minute, second, msec), zone| IsoDateTime {
        year,
        month,
        day,
        hour,
        minute,
        second,
        msec,
        zone,
    };
    if units.len() == 10 {
        return Some(at(year, month, day, (0, 0, 0, 0), IsoZone::Local));
    }
    let mut iso = &units[10..];
    if iso.len() < 2 || !matches!(iso[0], 0x54 | 0x74 | 0x20) {
        return None;
    }
    iso = &iso[1..];
    let mut zone = IsoZone::Local;
    if matches!(iso.last(), Some(0x5a | 0x7a)) {
        zone = IsoZone::Utc;
        iso = &iso[..iso.len() - 1];
    } else if let Some(sign) = iso.iter().rposition(|&u| u == 0x2b || u == 0x2d) {
        let offset = offset_from_units(&iso[sign..])?;
        iso = &iso[..sign];
        // (QTimeZone::fromSecondsAheadOfUtc(): ±16 hours at most, 0 is UTC.)
        if !(-16 * 3600..=16 * 3600).contains(&offset) {
            return None;
        }
        zone = if offset == 0 {
            IsoZone::Utc
        } else {
            IsoZone::Offset(offset)
        };
    }
    let (hour, minute, second, msec, midnight24) = time_from_units(iso)?;
    if midnight24 {
        let (y, m, d) = next_day(year, month, day);
        return Some(at(y, m, d, (0, 0, 0, 0), zone));
    }
    Some(at(year, month, day, (hour, minute, second, msec), zone))
}

/// `QTime::fromString(text, u"HH:mm")`: exactly two ASCII digits of an hour 00 … 23, ':' and two
/// of a minute 00 … 59 — no other length, sign, space or digit (Qt 6.12, probed: "8:30",
/// " 08:30", "08:30:00" and "٠٨:٣٠" are invalid). `(hour, minute)`.
pub fn time_from_hh_mm(text: &str) -> Option<(u8, u8)> {
    let b = text.as_bytes();
    if b.len() != 5 || b[2] != b':' || ![0, 1, 3, 4].iter().all(|&i| b[i].is_ascii_digit()) {
        return None;
    }
    let hour = (b[0] - b'0') * 10 + (b[1] - b'0');
    let minute = (b[3] - b'0') * 10 + (b[4] - b'0');
    (hour < 24 && minute < 60).then_some((hour, minute))
}

/// `QTime::fromString(text, u"HH:mm:ss")`: as [`time_from_hh_mm`] with ':' and two ASCII digits
/// of a second 00 … 59 after it. `(hour, minute, second)`.
pub fn time_from_hh_mm_ss(text: &str) -> Option<(u8, u8, u8)> {
    let b = text.as_bytes();
    if b.len() != 8 || b[5] != b':' || !b[6].is_ascii_digit() || !b[7].is_ascii_digit() {
        return None;
    }
    let (hour, minute) = time_from_hh_mm(&text[..5])?;
    let second = (b[6] - b'0') * 10 + (b[7] - b'0');
    (second < 60).then_some((hour, minute, second))
}

const EN_SHORT_MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// The number of an RFC 2822 field: ASCII digits only, at most `max_len` of them.
fn rfc_number(text: &str, max_len: usize) -> Option<u32> {
    if text.is_empty() || text.len() > max_len || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

/// `QDateTime::fromString(text, Qt::RFC2822Date)`: "[ddd,] d MMM yyyy[ hh:mm[:ss]][ zone]" with
/// the words separated by blanks, an English month name (three letters, in any case), a four-digit
/// year and, if there is one, the zone as "±hhmm", "UT", "UTC", "GMT" or "Z" (an offset of 0 is
/// UTC, any other word is no zone: `None`). The fields as written, in the zone the text names (a
/// text without one is [`IsoZone::Local`]); `None` where Qt gives an invalid `QDateTime`.
///
/// Qt 6.12's own reader is not at hand: this follows the grammar its documentation gives and the
/// rows of `tests/rfc2822.rs`; the day of the week is skipped without being checked against the
/// date, as Qt does.
pub fn date_time_from_rfc2822(text: &str) -> Option<IsoDateTime> {
    let mut words: Vec<&str> = text.split(' ').filter(|w| !w.is_empty()).collect();
    if words.first().is_some_and(|w| w.ends_with(',')) {
        words.remove(0);
    }
    if !(3..=5).contains(&words.len()) {
        return None;
    }
    let day = rfc_number(words[0], 2)?;
    let month = EN_SHORT_MONTHS
        .iter()
        .position(|m| m.eq_ignore_ascii_case(words[1]))?
        + 1;
    let year = rfc_number(words[2], 4).filter(|_| words[2].len() == 4)?;
    if year == 0 || !(1..=days_in_month(year as i32, month as u8) as u32).contains(&day) {
        return None;
    }
    let (mut hour, mut minute, mut second) = (0, 0, 0);
    let mut zone = IsoZone::Local;
    let mut rest = &words[3..];
    if let Some(clock) = rest.first().filter(|w| w.contains(':')) {
        let parts: Vec<&str> = clock.split(':').collect();
        if !(2..=3).contains(&parts.len()) {
            return None;
        }
        hour = rfc_number(parts[0], 2)?;
        minute = rfc_number(parts[1], 2)?;
        second = match parts.get(2) {
            Some(s) => rfc_number(s, 2)?,
            None => 0,
        };
        if hour > 23 || minute > 59 || second > 59 {
            return None;
        }
        rest = &rest[1..];
    }
    match rest {
        [] => {}
        [word] => {
            zone = if ["UT", "UTC", "GMT", "Z"]
                .iter()
                .any(|z| z.eq_ignore_ascii_case(word))
            {
                IsoZone::Utc
            } else {
                let b = word.as_bytes();
                if b.len() != 5 || !matches!(b[0], b'+' | b'-') {
                    return None;
                }
                let hh = rfc_number(&word[1..3], 2)?;
                let mm = rfc_number(&word[3..5], 2)?;
                if hh > 23 || mm > 59 {
                    return None;
                }
                let offset = (hh * 60 + mm) as i32 * 60;
                match if b[0] == b'-' { -offset } else { offset } {
                    0 => IsoZone::Utc,
                    o => IsoZone::Offset(o),
                }
            };
        }
        _ => return None,
    }
    Some(IsoDateTime {
        year: year as i32,
        month: month as u8,
        day: day as u8,
        hour: hour as u8,
        minute: minute as u8,
        second: second as u8,
        msec: 0,
        zone,
    })
}
