//! Time zones of iCalendar data: a TZID is resolved to a zone of the system's database (IANA ids,
//! "/mozilla.org/…" prefixes, Windows names), else to the calendar's own VTIMEZONE definition
//! (STANDARD / DAYLIGHT observances with their DTSTART, RRULE, RDATE and offsets — the only way on
//! builds without a time zone database: WebAssembly), else the time is floating (taken as
//! written). Converted to the device's wall clock only for display: the notes keep wall-clock
//! times (`DateSpec`) and never go through UTC (`zones.h`, `zones.cpp`).

use std::collections::HashMap;

use brulion_io::ical::{Component, DateTimeValue, Property, parse_date_time};
use brulion_qt::windows_id_to_default_iana_id;
use jiff::Timestamp;
use jiff::civil::{Date, Time};
use jiff::tz::TimeZone;

use crate::rrule::{
    ExpandLimits, NaiveDateTime, RRule, expand_rrule, naive_from_utc_ms, naive_utc_ms, parse_rrule,
};

const MS_PER_SEC: i64 = 1000;

/// One observance of a zone.
#[derive(Debug, Clone, PartialEq)]
pub struct Observance {
    pub daylight: bool,
    /// DTSTART: local time in the offset before (`offset_from`).
    pub start: NaiveDateTime,
    /// Seconds east of UTC.
    pub offset_from: i32,
    pub offset_to: i32,
    pub rule: Option<RRule>,
    /// Local times, like DTSTART.
    pub rdates: Vec<NaiveDateTime>,
}

impl Default for Observance {
    fn default() -> Self {
        Observance {
            daylight: false,
            start: NaiveDateTime::midnight(Date::new(1970, 1, 1).expect("a date")),
            offset_from: 0,
            offset_to: 0,
            rule: None,
            rdates: Vec::new(),
        }
    }
}

/// One VTIMEZONE: its observances.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ZoneDefinition {
    pub tzid: String,
    pub observances: Vec<Observance>,
}

fn naive_of(p: &Property) -> Option<NaiveDateTime> {
    let v = parse_date_time(p)?;
    Some(NaiveDateTime {
        date: v.date,
        time: v.time.unwrap_or(Time::midnight()),
    })
}

/// The onsets (UTC ms, offset after) of `zone`'s observances within the years [from_year, to_year].
fn transitions(zone: &ZoneDefinition, from_year: i64, to_year: i64) -> Vec<(i64, i32)> {
    let mut out: Vec<(i64, i32)> = Vec::new();
    let year_start = |year: i64| -> NaiveDateTime {
        let date = i16::try_from(year)
            .ok()
            .and_then(|y| Date::new(y, 1, 1).ok())
            .unwrap_or(if year < 0 { Date::MIN } else { Date::MAX });
        NaiveDateTime::midnight(date)
    };
    let window_from = year_start(from_year);
    let window_to = year_start(to_year + 1);
    let limits = ExpandLimits {
        max_occurrences: 400,
        max_periods: 2000,
        max_candidates: 20_000,
    };
    for o in &zone.observances {
        let mut onsets: Vec<NaiveDateTime> = Vec::new();
        if let Some(rule) = &o.rule {
            let mut until: Option<NaiveDateTime> = None;
            if let Some(u) = &rule.until {
                let mut moment = NaiveDateTime {
                    date: u.date,
                    time: u
                        .time
                        .unwrap_or_else(|| Time::new(23, 59, 59, 0).expect("a time")),
                };
                if u.utc {
                    moment = moment.add_secs(i64::from(o.offset_from)).unwrap_or(moment);
                }
                until = Some(moment);
            }
            if o.start < window_to {
                onsets = expand_rrule(
                    rule,
                    &o.start,
                    false,
                    &window_from,
                    &window_to,
                    until.as_ref(),
                    &limits,
                )
                .0;
            }
        } else if o.start >= window_from && o.start < window_to {
            onsets.push(o.start);
        }
        for r in &o.rdates {
            if *r >= window_from && *r < window_to {
                onsets.push(*r);
            }
        }
        for local in &onsets {
            out.push((
                naive_utc_ms(local) - i64::from(o.offset_from) * MS_PER_SEC,
                o.offset_to,
            ));
        }
    }
    out.sort_unstable();
    out
}

/// "+0100", "-0530", "+013045" → seconds east of UTC; `None` when malformed.
pub fn parse_utc_offset(value: &str) -> Option<i32> {
    let b = value.trim().as_bytes();
    if !(b.len() == 5 || b.len() == 7) || !(b[0] == b'+' || b[0] == b'-') {
        return None;
    }
    if !b[1..].iter().all(u8::is_ascii_digit) {
        return None;
    }
    let two = |at: usize| -> i32 { i32::from(b[at] - b'0') * 10 + i32::from(b[at + 1] - b'0') };
    let h = two(1);
    let min = two(3);
    let s = if b.len() == 7 { two(5) } else { 0 };
    if h > 23 || min > 59 || s > 59 {
        return None;
    }
    let total = h * 3600 + min * 60 + s;
    Some(if b[0] == b'-' { -total } else { total })
}

/// A VTIMEZONE component → its definition (observances without DTSTART or offsets skipped; `None`
/// when nothing usable is left).
pub fn parse_vtimezone(component: &Component) -> Option<ZoneDefinition> {
    let mut zone = ZoneDefinition {
        tzid: component.text("TZID").trim().to_owned(),
        observances: Vec::new(),
    };
    if zone.tzid.is_empty() {
        return None;
    }
    for child in &component.children {
        if child.name != "STANDARD" && child.name != "DAYLIGHT" {
            continue;
        }
        let mut o = Observance {
            daylight: child.name == "DAYLIGHT",
            ..Observance::default()
        };
        let (Some(start), Some(to)) = (child.property("DTSTART"), child.property("TZOFFSETTO"))
        else {
            continue;
        };
        let from = child.property("TZOFFSETFROM");
        let (Some(s), Some(off_to)) = (naive_of(start), parse_utc_offset(&to.value)) else {
            continue;
        };
        let Some(off_from) = (match from {
            Some(from) => parse_utc_offset(&from.value),
            None => Some(off_to),
        }) else {
            continue;
        };
        o.start = s;
        o.offset_from = off_from;
        o.offset_to = off_to;
        if let Some(rrule) = child.property("RRULE") {
            o.rule = parse_rrule(&rrule.value).ok();
        }
        for p in &child.properties {
            if p.name != "RDATE" {
                continue;
            }
            for part in p.value.split(',').filter(|part| !part.is_empty()) {
                let mut single = p.clone();
                single.value = part.to_owned();
                if let Some(r) = naive_of(&single) {
                    o.rdates.push(r);
                }
            }
        }
        zone.observances.push(o);
    }
    if zone.observances.is_empty() {
        return None;
    }
    Some(zone)
}

impl ZoneDefinition {
    /// The UTC offset (seconds) in effect at the UTC instant `utc_ms`; `None` without observances.
    pub fn offset_at_utc(&self, utc_ms: i64) -> Option<i32> {
        if self.observances.is_empty() {
            return None;
        }
        let year = i64::from(naive_from_utc_ms(utc_ms).date.year());
        let list = transitions(self, year - 1, year);
        let mut offset = 0;
        let mut found = false;
        for &(at, off) in &list {
            if at > utc_ms {
                break;
            }
            offset = off;
            found = true;
        }
        if found {
            return Some(offset);
        }
        // Before every onset we know of: the earliest observance's offset, or — no onset within the
        // last two years, a zone that stopped changing — the latest one's.
        let mut earliest = &self.observances[0];
        let mut latest = &self.observances[0];
        for o in &self.observances[1..] {
            if o.start < earliest.start {
                earliest = o;
            }
            if o.start > latest.start {
                latest = o;
            }
        }
        if naive_utc_ms(&earliest.start) - i64::from(earliest.offset_from) * MS_PER_SEC > utc_ms {
            return Some(earliest.offset_from);
        }
        Some(latest.offset_to)
    }

    /// The UTC instant (ms) of the local time `local`: a time in a gap (spring forward) is taken in
    /// the offset before it (so it lands after the gap), a repeated one (fall back) is the first of
    /// the two. `None` without observances.
    pub fn to_utc(&self, local: &NaiveDateTime) -> Option<i64> {
        if self.observances.is_empty() {
            return None;
        }
        let mut candidates: Vec<i32> = Vec::new();
        for o in &self.observances {
            if !candidates.contains(&o.offset_to) {
                candidates.push(o.offset_to);
            }
            if !candidates.contains(&o.offset_from) {
                candidates.push(o.offset_from);
            }
        }
        let as_utc = naive_utc_ms(local);
        let mut best: Option<i64> = None;
        for &o in &candidates {
            let u = as_utc - i64::from(o) * MS_PER_SEC;
            if self.offset_at_utc(u) == Some(o) && best.is_none_or(|b| u < b) {
                best = Some(u);
            }
        }
        if best.is_some() {
            return best;
        }
        // A gap: the offset before it.
        let max_offset = candidates.iter().copied().max().unwrap_or(0);
        let before = self
            .offset_at_utc(as_utc - i64::from(max_offset) * MS_PER_SEC - 3 * 3600 * MS_PER_SEC)
            .unwrap_or(0);
        Some(as_utc - i64::from(before) * MS_PER_SEC)
    }
}

/// The zone of the system's database a TZID names (IANA id, a "/mozilla.org/…/Europe/Warsaw" style
/// prefix, a Windows name); `None` when unknown — and always on builds without a time zone
/// database. A fixed-offset id Qt reads ("UTC+01:00") is unknown here.
pub fn system_zone_for(tzid: &str) -> Option<TimeZone> {
    let id = tzid.trim();
    if id.is_empty() {
        return None;
    }
    if id.eq_ignore_ascii_case("UTC")
        || id.eq_ignore_ascii_case("GMT")
        || id == "Etc/UTC"
        || id == "Z"
    {
        return Some(TimeZone::UTC);
    }
    if let Ok(zone) = TimeZone::get(id) {
        return Some(zone);
    }
    let parts: Vec<&str> = id.split('/').filter(|p| !p.is_empty()).collect();
    for k in parts.len().saturating_sub(3)..parts.len() {
        if let Ok(zone) = TimeZone::get(&parts[k..].join("/")) {
            return Some(zone);
        }
    }
    windows_id_to_default_iana_id(id).and_then(|iana| TimeZone::get(iana).ok())
}

/// The wall-clock time `ms` since the epoch has in `zone`.
pub(crate) fn local_in(ms: i64, zone: &TimeZone) -> Option<NaiveDateTime> {
    let local = Timestamp::from_millisecond(ms)
        .ok()?
        .to_zoned_datetime(zone.clone())
        .datetime();
    Some(NaiveDateTime {
        date: local.date(),
        time: local.time(),
    })
}

/// The instant (ms since the epoch) of a wall-clock time in `zone`: a time in a gap lands after
/// it, a repeated one is the first.
pub(crate) fn instant_in(local: &NaiveDateTime, zone: &TimeZone) -> Option<i64> {
    let zoned = local
        .date
        .to_datetime(local.time)
        .to_zoned_datetime(zone.clone())
        .ok()?;
    Some(zoned.timestamp().as_millisecond())
}

/// The TZIDs of one calendar and how to turn their local times into instants.
#[derive(Debug, Clone, Default)]
pub struct ZoneTable {
    zones: HashMap<String, ZoneDefinition>,
}

impl ZoneTable {
    pub fn new() -> Self {
        Self::default()
    }

    /// Add the VTIMEZONE components of a VCALENDAR (a later definition of a TZID replaces one).
    pub fn add_calendar(&mut self, vcalendar: &Component) {
        for c in &vcalendar.children {
            if c.name != "VTIMEZONE" {
                continue;
            }
            if let Some(zone) = parse_vtimezone(c) {
                self.add(zone);
            }
        }
    }

    pub fn add(&mut self, zone: ZoneDefinition) {
        self.zones.insert(zone.tzid.clone(), zone);
    }

    pub fn merge(&mut self, other: &ZoneTable) {
        for zone in other.zones.values() {
            self.zones.insert(zone.tzid.clone(), zone.clone());
        }
    }

    pub fn is_empty(&self) -> bool {
        self.zones.is_empty()
    }

    pub fn definition(&self, tzid: &str) -> Option<&ZoneDefinition> {
        self.zones.get(tzid)
    }

    /// The instant (ms since epoch) of a DATE-TIME: UTC as written, a TZID through the system's
    /// zone or the calendar's definition. `None` for floating times, dates and unknown TZIDs.
    pub fn instant(&self, value: &DateTimeValue) -> Option<i64> {
        self.instant_checked(value).0
    }

    /// [`ZoneTable::instant`] and whether the TZID was unknown (no zone, no definition).
    pub fn instant_checked(&self, value: &DateTimeValue) -> (Option<i64>, bool) {
        let Some(time) = value.time else {
            return (None, false);
        };
        if value.utc {
            let at = NaiveDateTime {
                date: value.date,
                time,
            };
            return (Some(naive_utc_ms(&at)), false);
        }
        if value.tzid.is_empty() {
            return (None, false);
        }
        if let Some(zone) = system_zone_for(&value.tzid) {
            let local = NaiveDateTime {
                date: value.date,
                time,
            };
            if let Some(ms) = instant_in(&local, &zone) {
                return (Some(ms), false);
            }
        }
        if let Some(def) = self.definition(&value.tzid) {
            let local = NaiveDateTime {
                date: value.date,
                time,
            };
            return (def.to_utc(&local), false);
        }
        (None, true)
    }

    /// The local time of `value` in `target` (the device's zone): dates and floating times as
    /// written, the others converted. Seconds dropped.
    pub fn to_target(&self, value: &DateTimeValue, target: &TimeZone) -> NaiveDateTime {
        self.to_target_checked(value, target).0
    }

    /// [`ZoneTable::to_target`] and whether the TZID was unknown.
    pub fn to_target_checked(
        &self,
        value: &DateTimeValue,
        target: &TimeZone,
    ) -> (NaiveDateTime, bool) {
        let Some(time) = value.time else {
            return (NaiveDateTime::midnight(value.date), false);
        };
        let as_written = NaiveDateTime {
            date: value.date,
            time: Time::new(time.hour(), time.minute(), 0, 0).expect("a time"),
        };
        let (ms, unknown) = self.instant_checked(value);
        let Some(ms) = ms else {
            return (as_written, unknown);
        };
        match local_in(ms, target) {
            Some(local) => (
                NaiveDateTime {
                    date: local.date,
                    time: Time::new(local.time.hour(), local.time.minute(), 0, 0).expect("a time"),
                },
                unknown,
            ),
            None => (as_written, unknown),
        }
    }

    /// The wall-clock time an instant has in the zone of `like` (its TZID's, UTC's, or — floating —
    /// `target`'s): what UNTIL and RECURRENCE-ID values in UTC are compared as.
    pub fn in_zone_of(
        &self,
        utc_ms: i64,
        like: &DateTimeValue,
        target: &TimeZone,
    ) -> NaiveDateTime {
        if like.utc {
            return naive_from_utc_ms(utc_ms);
        }
        if !like.tzid.is_empty() {
            if let Some(zone) = system_zone_for(&like.tzid)
                && let Some(local) = local_in(utc_ms, &zone)
            {
                return local;
            }
            if let Some(def) = self.definition(&like.tzid) {
                return naive_from_utc_ms(
                    utc_ms + i64::from(def.offset_at_utc(utc_ms).unwrap_or(0)) * MS_PER_SEC,
                );
            }
        }
        local_in(utc_ms, target).unwrap_or_else(|| naive_from_utc_ms(utc_ms))
    }
}
