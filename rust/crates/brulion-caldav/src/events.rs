//! Events of calendars Brulion shows but does not keep in notes (docs/UI.md "Calendars"): the
//! VEVENTs of an ICS subscription or of a CalDAV calendar, parsed within limits (a hostile or huge
//! feed cannot exhaust the device) and expanded into the occurrences of a range of days in the
//! device's wall clock — recurrence (RRULE, RDATE, EXDATE), exceptions (RECURRENCE-ID overrides,
//! cancelled instances), time zones (VTIMEZONE, IANA, Windows names), all-day and multi-day
//! events (`events.h`, `events.cpp`).

use std::collections::{HashMap, HashSet};

use brulion_dates::days_to;
use brulion_io::ical::{
    self, Component, DateTimeValue, Duration, Property, parse_date_time, parse_duration_parts,
    unescape_text,
};
use brulion_qt::{simplified, starts_with_ignoring_case, string_to_i32};
use brulion_util::unicode::to_lower;
use jiff::Timestamp;
use jiff::civil::{Date, Time};
use jiff::tz::TimeZone;

use crate::rrule::{ExpandLimits, NaiveDateTime, RRule, expand_rrule, naive_utc_ms, parse_rrule};
use crate::util::{add_days_or, compare_ignoring_case, cut, julian_day, trimmed_upper};
use crate::zones::{ZoneTable, instant_in, local_in};

/// A VALARM of an event (what a reminder of it would ring at).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct EventAlarm {
    /// TRIGGER as a duration.
    pub relative: Option<Duration>,
    /// RELATED=END.
    pub from_end: bool,
    pub absolute: Option<DateTimeValue>,
    /// ACTION:AUDIO.
    pub audio: bool,
    /// ACTION in upper case ("" when missing).
    pub action: String,
}

/// An attendee's answer to an invitation (PARTSTAT, RFC 5545 §3.2.12).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Participation {
    #[default]
    NeedsAction,
    Accepted,
    Declined,
    Tentative,
    Delegated,
}

/// ORGANIZER or ATTENDEE of an event (RFC 5545 §3.8.4.1, §3.8.4.3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Participant {
    /// Its calendar address: an e-mail ("mailto:" dropped, in lower case), else the URI as written.
    pub address: String,
    /// CN ("" none).
    pub name: String,
    /// PARTSTAT (an attendee's).
    pub status: Participation,
    /// ROLE in upper case.
    pub role: String,
    /// CUTYPE in upper case (ROOM, GROUP …).
    pub kind: String,
}

impl Default for Participant {
    fn default() -> Self {
        Participant {
            address: String::new(),
            name: String::new(),
            status: Participation::NeedsAction,
            role: "REQ-PARTICIPANT".to_owned(),
            kind: "INDIVIDUAL".to_owned(),
        }
    }
}

/// The attendees of one event kept at most (a mailing list invited: the rest left out).
pub const MAX_ATTENDEES: usize = 200;
/// A participant's address is cut here (an e-mail address has at most 254 characters).
pub const MAX_ADDRESS_LENGTH: usize = 320;

/// A calendar address as Brulion compares it: "mailto:" dropped and in lower case for an e-mail,
/// else as written (trimmed).
pub fn participant_address(value: &str) -> String {
    let v = value.trim();
    if starts_with_ignoring_case(v, "mailto:") {
        let rest: String = v.chars().skip(7).collect();
        return to_lower(rest.trim());
    }
    v.to_owned()
}

/// An address typed by a person ("Ala@Example.pl", "mailto:ala@example.pl") as
/// [`participant_address`] gives it (a bare address taken as an e-mail).
pub fn typed_address(value: &str) -> String {
    let v = value.trim();
    if v.contains(':') {
        participant_address(v)
    } else {
        participant_address(&format!("mailto:{v}"))
    }
}

/// The addresses of a typed list ("a@x, b@y; c@z"), each once, as [`typed_address`] gives them.
pub fn addresses_in(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    // PCRE's `\s` (no Unicode properties): ASCII white space.
    let separator = |c: char| {
        matches!(
            c,
            ',' | ';' | ' ' | '\t' | '\n' | '\u{0B}' | '\u{0C}' | '\r'
        )
    };
    for part in text.split(separator).filter(|p| !p.is_empty()) {
        let address = typed_address(part);
        if !out.contains(&address) {
            out.push(address);
        }
    }
    out
}

/// PARTSTAT's value (any case; unknown and "" are `NeedsAction`).
pub fn participation_of(partstat: &str) -> Participation {
    match trimmed_upper(partstat).as_str() {
        "ACCEPTED" => Participation::Accepted,
        "DECLINED" => Participation::Declined,
        "TENTATIVE" => Participation::Tentative,
        "DELEGATED" => Participation::Delegated,
        _ => Participation::NeedsAction,
    }
}

/// One VEVENT: a single event, a recurring series (its master) or an exception of a series (an
/// override with a RECURRENCE-ID).
#[derive(Debug, Clone, PartialEq)]
pub struct Event {
    pub uid: String,
    /// The CalDAV resource holding it ("" for a subscription's).
    pub href: String,
    pub summary: String,
    pub description: String,
    pub location: String,
    pub url: String,
    /// TENTATIVE, CONFIRMED, CANCELLED (upper case) or "".
    pub status: String,
    pub categories: Vec<String>,
    /// COLOR (RFC 7986), "" when none.
    pub color: String,
    pub start: DateTimeValue,
    pub end: Option<DateTimeValue>,
    pub duration: Option<Duration>,
    pub rrule: Option<RRule>,
    /// RRULE as written ("" none; set but `rrule` empty: not understood).
    pub rrule_text: String,
    pub rdates: Vec<DateTimeValue>,
    pub exdates: Vec<DateTimeValue>,
    pub recurrence_id: Option<DateTimeValue>,
    /// RECURRENCE-ID;RANGE=THISANDFUTURE.
    pub this_and_future: bool,
    pub sequence: i32,
    /// TRANSP:TRANSPARENT (free time).
    pub transparent: bool,
    pub alarms: Vec<EventAlarm>,
    /// ORGANIZER (address "" when the event is no invitation).
    pub organizer: Participant,
    /// ATTENDEEs with an address, in their order.
    pub attendees: Vec<Participant>,
}

impl Default for Event {
    fn default() -> Self {
        Event {
            uid: String::new(),
            href: String::new(),
            summary: String::new(),
            description: String::new(),
            location: String::new(),
            url: String::new(),
            status: String::new(),
            categories: Vec::new(),
            color: String::new(),
            start: DateTimeValue {
                date: Date::new(1970, 1, 1).expect("a date"),
                time: None,
                utc: false,
                tzid: String::new(),
            },
            end: None,
            duration: None,
            rrule: None,
            rrule_text: String::new(),
            rdates: Vec::new(),
            exdates: Vec::new(),
            recurrence_id: None,
            this_and_future: false,
            sequence: 0,
            transparent: false,
            alarms: Vec::new(),
            organizer: Participant::default(),
            attendees: Vec::new(),
        }
    }
}

impl Event {
    pub fn all_day(&self) -> bool {
        self.start.time.is_none()
    }

    pub fn cancelled(&self) -> bool {
        self.status == "CANCELLED"
    }
}

/// What a calendar holds that Brulion shows.
#[derive(Debug, Clone, Default)]
pub struct CalendarData {
    /// X-WR-CALNAME.
    pub name: String,
    /// X-WR-CALDESC.
    pub description: String,
    /// COLOR / X-APPLE-CALENDAR-COLOR as "#rrggbb", "" none.
    pub color: String,
    pub events: Vec<Event>,
    pub zones: ZoneTable,
    /// VEVENTs without UID or start, or beyond the limits.
    pub skipped: usize,
    /// The limits stopped the parse.
    pub truncated: bool,
    /// Lines or components were ignored.
    pub malformed: bool,
}

/// Bounds of one parse.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParseLimits {
    pub max_bytes: usize,
    pub max_events: usize,
    /// Summary, description, location are cut here.
    pub max_text_length: usize,
}

impl Default for ParseLimits {
    fn default() -> Self {
        ParseLimits {
            max_bytes: 32 * 1024 * 1024,
            max_events: 50_000,
            max_text_length: 20_000,
        }
    }
}

/// The values of a property holding a comma-separated list (RDATE, EXDATE), each as a property of
/// its own with the same parameters; a PERIOD's start only.
fn date_list(p: &Property) -> Vec<DateTimeValue> {
    let mut out = Vec::new();
    for part in p.value.split(',').filter(|part| !part.is_empty()) {
        let mut single = Property {
            name: p.name.clone(),
            params: p.params.clone(),
            value: String::new(),
        };
        let head = match part.find('/') {
            Some(slash) => &part[..slash],
            None => part,
        };
        single.value = head.trim().to_owned();
        if single.param("VALUE").eq_ignore_ascii_case("PERIOD") {
            single.params.remove("VALUE");
        }
        if let Some(v) = parse_date_time(&single) {
            out.push(v);
        }
    }
    out
}

/// A stable key of a start: the instant of a timed value, the date of an all-day one, the written
/// time of a floating one.
fn instance_key(v: &DateTimeValue, zones: &ZoneTable) -> String {
    let Some(time) = v.time else {
        return format!("d{}", julian_day(v.date));
    };
    if let Some(ms) = zones.instant(v) {
        return format!("i{ms}");
    }
    format!(
        "f{:04}{:02}{:02}{:02}{:02}{:02}",
        v.date.year(),
        v.date.month(),
        v.date.day(),
        time.hour(),
        time.minute(),
        time.second()
    )
}

/// The duration of an event: nominal days and exact seconds (RFC 5545 §3.3.6).
#[derive(Debug, Clone, Copy, Default)]
struct EventSpan {
    days: i64,
    secs: i64,
}

fn time_or_midnight(time: Option<Time>) -> Time {
    time.unwrap_or(Time::midnight())
}

fn span_of(e: &Event, zones: &ZoneTable) -> EventSpan {
    let mut s = EventSpan::default();
    if let Some(end) = &e.end {
        if e.all_day() {
            s.days = days_to(e.start.date, end.date).max(1);
        } else if let Some(end_time) = end.time {
            let a = zones.instant(&e.start);
            let b = zones.instant(end);
            if let (Some(a), Some(b)) = (a, b) {
                s.secs = ((b - a) / 1000).max(0);
            } else {
                let from = NaiveDateTime {
                    date: e.start.date,
                    time: time_or_midnight(e.start.time),
                };
                let to = NaiveDateTime {
                    date: end.date,
                    time: end_time,
                };
                s.secs = from.secs_to(&to).max(0);
            }
        } else {
            s.days = days_to(e.start.date, end.date).max(0);
        }
    } else if let Some(duration) = &e.duration {
        s.days = duration.days.max(0);
        s.secs = duration.seconds.max(0);
        if e.all_day() {
            s.days += s.secs / 86_400;
            s.secs = 0;
            s.days = s.days.max(1);
        }
    } else if e.all_day() {
        s.days = 1;
    }
    // A span of decades is a broken feed: a year at most (one occurrence per day of it).
    s.days = s.days.min(366);
    s.secs = s.secs.min(366 * 86_400);
    s
}

fn with_naive(like: &DateTimeValue, t: &NaiveDateTime) -> DateTimeValue {
    let mut v = like.clone();
    v.date = t.date;
    if like.time.is_some() {
        v.time = Some(t.time);
    }
    v
}

/// Where an instance stands in time, for comparing it with a RECURRENCE-ID: the instant of a timed
/// value (a floating one is read as UTC), the day of an all-day one.
fn order_key(v: &DateTimeValue, zones: &ZoneTable) -> i64 {
    let Some(time) = v.time else {
        return naive_utc_ms(&NaiveDateTime::midnight(v.date));
    };
    if let Some(ms) = zones.instant(v) {
        return ms;
    }
    naive_utc_ms(&NaiveDateTime { date: v.date, time })
}

/// A RECURRENCE-ID;RANGE=THISANDFUTURE override (RFC 5545 §3.8.4.4): from the instance it names
/// on, every instance of the series is replaced by this one's properties, its start and end moved
/// by as much as the override moved the named instance.
#[derive(Debug, Clone, Copy)]
struct FutureOverride {
    index: usize,
    /// Order key of the instance it names.
    from: i64,
    /// Wall-clock shift of the start on the series' clock.
    shift_secs: i64,
}

fn shifted(t: &NaiveDateTime, secs: i64) -> NaiveDateTime {
    t.add_secs(secs).unwrap_or(*t)
}

/// One occurrence of an event within a range, in the device's wall clock.
#[derive(Debug, Clone, PartialEq)]
pub struct Occurrence {
    /// Index into `CalendarData::events` (the master, or the override).
    pub event: usize,
    pub uid: String,
    /// The occurrence's original start in the series' own form (the RECURRENCE-ID an exception of
    /// it would carry); unset for events that do not recur.
    pub instance: Option<DateTimeValue>,
    pub start: NaiveDateTime,
    /// Exclusive: an all-day event of one day ends at 00:00 of the next day; an event without
    /// DTEND / DURATION ends where it starts (all-day ones after one day).
    pub end: NaiveDateTime,
    /// Exact start instant when the event carries UTC or a resolved TZID; `None` for all-day or
    /// floating/unknown-TZID times.
    pub start_instant: Option<Timestamp>,
    /// Exact end instant when the event carries UTC or a resolved TZID; `None` for all-day or
    /// floating/unknown-TZID times.
    pub end_instant: Option<Timestamp>,
    pub all_day: bool,
    /// Part of a series (also an override).
    pub recurring: bool,
}

impl Occurrence {
    /// The days this occurrence shows on: start's to the last day it covers.
    pub fn last_day(&self) -> Date {
        if self.all_day {
            return self.start.date.max(add_days_or(self.end.date, -1));
        }
        if self.end.date > self.start.date && self.end.time == Time::midnight() {
            return add_days_or(self.end.date, -1);
        }
        self.start.date.max(self.end.date)
    }
}

struct Builder<'a> {
    data: &'a CalendarData,
    target: &'a TimeZone,
    window_from: NaiveDateTime,
    window_to: NaiveDateTime,
    limits: ExpandLimits,
    truncated: bool,
    out: Vec<Occurrence>,
    /// THISANDFUTURE overrides that produced the instance they name.
    used_future: HashSet<usize>,
}

impl Builder<'_> {
    fn target_ms(&self, t: &NaiveDateTime) -> i64 {
        instant_in(t, self.target).unwrap_or_else(|| naive_utc_ms(t))
    }

    /// An occurrence of event `index` starting at `start_value` (the series' form), if it overlaps
    /// the window.
    fn add(
        &mut self,
        index: usize,
        start_value: &DateTimeValue,
        span: &EventSpan,
        instance: Option<DateTimeValue>,
        recurring: bool,
    ) {
        let data = self.data;
        let e = &data.events[index];
        let all_day = start_value.time.is_none();
        let (start, end, start_instant, end_instant) = if all_day {
            let Some(last) = brulion_dates::add_days(start_value.date, span.days.max(1)) else {
                return;
            };
            (
                NaiveDateTime::midnight(start_value.date),
                NaiveDateTime::midnight(last),
                None,
                None,
            )
        } else {
            let start = data.zones.to_target(start_value, self.target);
            let start_ms = data.zones.instant(start_value);
            let start_instant = start_ms.and_then(|ms| Timestamp::from_millisecond(ms).ok());
            // Nominal days on the series' clock, then exact seconds.
            let mut end_value = start_value.clone();
            let Some(end_date) = brulion_dates::add_days(start_value.date, span.days) else {
                return;
            };
            end_value.date = end_date;
            let (end, end_instant) = match data.zones.instant(&end_value) {
                Some(ms) => {
                    let raw_end_ms = ms + span.secs * 1000;
                    let clamped_end_ms = start_ms.map_or(raw_end_ms, |s| raw_end_ms.max(s));
                    match local_in(raw_end_ms, self.target) {
                        Some(t) => (
                            NaiveDateTime {
                                date: t.date,
                                time: Time::new(t.time.hour(), t.time.minute(), 0, 0)
                                    .expect("a time"),
                            }
                            .max(start),
                            Timestamp::from_millisecond(clamped_end_ms).ok(),
                        ),
                        None => (start, start_instant),
                    }
                }
                None => (
                    shifted(&data.zones.to_target(&end_value, self.target), span.secs).max(start),
                    None,
                ),
            };
            (start, end, start_instant, end_instant)
        };
        let overlaps = start < self.window_to
            && (end > self.window_from || (end == start && start >= self.window_from));
        if overlaps {
            self.out.push(Occurrence {
                event: index,
                uid: e.uid.clone(),
                instance,
                start,
                end,
                start_instant,
                end_instant,
                all_day,
                recurring,
            });
        }
    }

    /// The UNTIL of `e`'s rule on its own clock.
    fn until_of(&self, e: &Event) -> Option<NaiveDateTime> {
        let u = e.rrule.as_ref()?.until?;
        let Some(time) = u.time else {
            return Some(NaiveDateTime {
                date: u.date,
                time: Time::new(23, 59, 59, 0).expect("a time"),
            });
        };
        if !u.utc {
            return Some(NaiveDateTime { date: u.date, time });
        }
        let ms = naive_utc_ms(&NaiveDateTime { date: u.date, time });
        if e.all_day() {
            let date = local_in(ms, self.target).map_or(u.date, |t| t.date);
            Some(NaiveDateTime {
                date,
                time: Time::new(23, 59, 59, 0).expect("a time"),
            })
        } else {
            Some(self.data.zones.in_zone_of(ms, &e.start, self.target))
        }
    }

    /// The starts of `e` within [from, to) on its own clock: its rule's, else its DTSTART.
    fn rule_starts(
        &mut self,
        e: &Event,
        from: &NaiveDateTime,
        to: &NaiveDateTime,
    ) -> Vec<DateTimeValue> {
        let dtstart = NaiveDateTime {
            date: e.start.date,
            time: time_or_midnight(e.start.time),
        };
        let Some(rule) = &e.rrule else {
            if dtstart >= *from && dtstart < *to {
                return vec![e.start.clone()];
            }
            return Vec::new();
        };
        let (list, cut_short) = expand_rrule(
            rule,
            &dtstart,
            e.all_day(),
            from,
            to,
            self.until_of(e).as_ref(),
            &self.limits,
        );
        self.truncated = self.truncated || cut_short;
        list.iter().map(|t| with_naive(&e.start, t)).collect()
    }

    /// The instances of a range's own rule (`range`, the range after it `next` …): from its
    /// DTSTART, without its EXDATEs, until the next range begins.
    fn range_rule(
        &mut self,
        range: &FutureOverride,
        next: Option<&FutureOverride>,
        from: &NaiveDateTime,
        to: &NaiveDateTime,
    ) {
        let data = self.data;
        let o = &data.events[range.index];
        self.used_future.insert(range.index);
        if o.cancelled() {
            return;
        }
        let excluded: HashSet<String> = o
            .exdates
            .iter()
            .map(|ex| instance_key(ex, &data.zones))
            .collect();
        let span = span_of(o, &data.zones);
        for s in self.rule_starts(o, from, to) {
            if excluded.contains(&instance_key(&s, &data.zones))
                || next.is_some_and(|n| order_key(&s, &data.zones) >= n.from)
            {
                continue;
            }
            self.add(range.index, &s, &span, Some(s.clone()), true);
        }
    }

    fn series(&mut self, master: usize, overrides: &[usize]) {
        let data = self.data;
        let m = &data.events[master];
        if m.cancelled() {
            return;
        }
        let span = span_of(m, &data.zones);
        // The window on the series' own clock, wide enough for events that started before it.
        let (mut s_from, mut s_to) = if m.all_day() {
            (
                NaiveDateTime::midnight(add_days_or(self.window_from.date, -span.days - 1)),
                NaiveDateTime::midnight(add_days_or(self.window_to.date, 1)),
            )
        } else {
            (
                shifted(
                    &data.zones.in_zone_of(
                        self.target_ms(&self.window_from),
                        &m.start,
                        self.target,
                    ),
                    -span.secs - (span.days + 1) * 86_400,
                ),
                shifted(
                    &data
                        .zones
                        .in_zone_of(self.target_ms(&self.window_to), &m.start, self.target),
                    86_400,
                ),
            )
        };
        // THISANDFUTURE overrides, by the instance they name; a plain override of one instance
        // beats the range it falls in.
        let mut future: Vec<FutureOverride> = Vec::new();
        let mut overridden: HashSet<String> = HashSet::new();
        for &i in overrides {
            let o = &data.events[i];
            let Some(rid) = &o.recurrence_id else {
                continue;
            };
            if !o.this_and_future {
                overridden.insert(instance_key(rid, &data.zones));
                continue;
            }
            let mut f = FutureOverride {
                index: i,
                from: order_key(rid, &data.zones),
                shift_secs: 0,
            };
            if o.all_day() == m.all_day() && !m.all_day() {
                // On the series' clock: a move of the start by an hour stays an hour in summer.
                let ms = data.zones.instant(&o.start);
                let rms = data.zones.instant(rid);
                if let (Some(ms), Some(rms)) = (ms, rms) {
                    let a = data.zones.in_zone_of(ms, &m.start, self.target);
                    let r = data.zones.in_zone_of(rms, &m.start, self.target);
                    f.shift_secs = r.secs_to(&a);
                } else {
                    let from = NaiveDateTime {
                        date: rid.date,
                        time: time_or_midnight(rid.time),
                    };
                    let to = NaiveDateTime {
                        date: o.start.date,
                        time: time_or_midnight(o.start.time),
                    };
                    f.shift_secs = from.secs_to(&to);
                }
            } else if o.all_day() && m.all_day() {
                f.shift_secs = days_to(rid.date, o.start.date) * 86_400;
            }
            future.push(f);
        }
        future.sort_by_key(|f| f.from);
        // A shifted instance may come into the window from outside it.
        let mut widen = 0i64;
        for f in &future {
            widen = widen.max(f.shift_secs.abs().min(400 * 86_400));
        }
        if widen > 0 {
            s_from = shifted(&s_from, -widen);
            s_to = shifted(&s_to, widen);
        }
        let mut excluded: HashSet<String> = HashSet::new();
        // EXDATE;VALUE=DATE on a timed series: the whole day.
        let mut excluded_days: HashSet<i64> = HashSet::new();
        for ex in &m.exdates {
            if ex.time.is_none() && m.start.time.is_some() {
                excluded_days.insert(julian_day(ex.date));
            } else {
                excluded.insert(instance_key(ex, &data.zones));
            }
        }
        let recurring = m.rrule.is_some() || !m.rdates.is_empty() || !overrides.is_empty();
        let mut starts = self.rule_starts(m, &s_from, &s_to);
        for r in &m.rdates {
            let mut v = r.clone();
            if m.all_day() {
                v.time = None;
                v.utc = false;
                v.tzid.clear();
            } else if r.time.is_none() {
                let at = NaiveDateTime {
                    date: r.date,
                    time: time_or_midnight(m.start.time),
                };
                v = with_naive(&m.start, &at);
            } else if let Some(ms) = data.zones.instant(r)
                && (r.utc || r.tzid != m.start.tzid)
            {
                v = with_naive(&m.start, &data.zones.in_zone_of(ms, &m.start, self.target));
            }
            let n = NaiveDateTime {
                date: v.date,
                time: time_or_midnight(v.time),
            };
            if n >= s_from && n < s_to {
                starts.push(v);
            }
        }
        let mut seen: HashSet<String> = HashSet::new();
        for s in &starts {
            let key = instance_key(s, &data.zones);
            if seen.contains(&key)
                || overridden.contains(&key)
                || excluded.contains(&key)
                || excluded_days.contains(&julian_day(s.date))
            {
                continue;
            }
            seen.insert(key);
            let order = order_key(s, &data.zones);
            let mut range: Option<&FutureOverride> = None;
            for f in &future {
                if f.from <= order {
                    range = Some(f); // the last one that began at or before this instance
                }
            }
            if let Some(range) = range {
                let o = &data.events[range.index];
                if order == range.from {
                    self.used_future.insert(range.index);
                }
                if o.cancelled() || o.rrule.is_some() {
                    continue; // (a range with a rule of its own: range_rule())
                }
                let mut moved = s.clone();
                if range.shift_secs != 0 {
                    let n = NaiveDateTime {
                        date: s.date,
                        time: time_or_midnight(s.time),
                    };
                    moved = with_naive(s, &shifted(&n, range.shift_secs));
                }
                // The span of the override when it is of the series' kind (a timed one in an
                // all-day series would be a different event).
                let own_span = if o.all_day() == m.all_day() {
                    span_of(o, &data.zones)
                } else {
                    span
                };
                self.add(range.index, &moved, &own_span, Some(s.clone()), true);
                continue;
            }
            self.add(master, s, &span, recurring.then(|| s.clone()), recurring);
        }
        for k in 0..future.len() {
            if data.events[future[k].index].rrule.is_some() {
                self.range_rule(&future[k], future.get(k + 1), &s_from, &s_to);
            }
        }
    }
}

const COLOR_NAMES: [(&str, &str); 35] = [
    ("black", "#000000"),
    ("white", "#ffffff"),
    ("red", "#ff0000"),
    ("green", "#008000"),
    ("blue", "#0000ff"),
    ("yellow", "#ffff00"),
    ("orange", "#ffa500"),
    ("purple", "#800080"),
    ("pink", "#ffc0cb"),
    ("brown", "#a52a2a"),
    ("gray", "#808080"),
    ("grey", "#808080"),
    ("navy", "#000080"),
    ("teal", "#008080"),
    ("olive", "#808000"),
    ("maroon", "#800000"),
    ("lime", "#00ff00"),
    ("aqua", "#00ffff"),
    ("cyan", "#00ffff"),
    ("fuchsia", "#ff00ff"),
    ("magenta", "#ff00ff"),
    ("silver", "#c0c0c0"),
    ("gold", "#ffd700"),
    ("indigo", "#4b0082"),
    ("violet", "#ee82ee"),
    ("coral", "#ff7f50"),
    ("salmon", "#fa8072"),
    ("tomato", "#ff6347"),
    ("crimson", "#dc143c"),
    ("turquoise", "#40e0d0"),
    ("skyblue", "#87ceeb"),
    ("steelblue", "#4682b4"),
    ("darkgreen", "#006400"),
    ("darkblue", "#00008b"),
    ("darkred", "#8b0000"),
];

/// "#rrggbb" of a colour value ("#RRGGBB", "#RRGGBBAA" as Apple writes it, CSS3 names of RFC
/// 7986); "" when not one.
pub fn normalized_color(value: &str) -> String {
    let v = to_lower(value.trim());
    if v.is_empty() {
        return String::new();
    }
    if let Some(digits) = v.strip_prefix('#')
        && matches!(digits.len(), 3 | 6 | 8)
        && digits
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        if digits.len() == 3 {
            // #rgb
            let d: Vec<char> = digits.chars().collect();
            return format!("#{0}{0}{1}{1}{2}{2}", d[0], d[1], d[2]);
        }
        return v[..7].to_owned(); // Apple's #RRGGBBAA: the alpha dropped
    }
    // CSS3 colour names (RFC 7986 COLOR): the ones calendars use.
    COLOR_NAMES
        .iter()
        .find(|(name, _)| *name == v)
        .map_or_else(String::new, |(_, hex)| (*hex).to_owned())
}

fn participant_of(p: &Property, max_text_length: usize) -> Participant {
    let mut out = Participant {
        address: cut(&participant_address(&p.value), MAX_ADDRESS_LENGTH),
        // (the parser unquotes it)
        name: cut(&simplified(&p.param("CN")), max_text_length),
        status: participation_of(&p.param("PARTSTAT")),
        ..Participant::default()
    };
    let role = trimmed_upper(&p.param("ROLE"));
    if !role.is_empty() {
        out.role = role;
    }
    let kind = trimmed_upper(&p.param("CUTYPE"));
    if !kind.is_empty() {
        out.kind = kind;
    }
    out
}

/// ORGANIZER and the ATTENDEEs with an address (at most [`MAX_ATTENDEES`]) of `c` into `e`.
fn read_participants(c: &Component, e: &mut Event, max_text_length: usize) {
    if let Some(o) = c.property("ORGANIZER") {
        e.organizer = participant_of(o, max_text_length);
    }
    for p in &c.properties {
        if p.name != "ATTENDEE" || e.attendees.len() >= MAX_ATTENDEES {
            continue;
        }
        let a = participant_of(p, max_text_length);
        if !a.address.is_empty() {
            e.attendees.push(a);
        }
    }
}

/// One VEVENT component → an `Event` (`None` without UID or DTSTART). Texts cut at
/// `max_text_length`.
pub fn event_from_component(c: &Component, max_text_length: usize) -> Option<Event> {
    let mut e = Event {
        uid: c.text("UID").trim().to_owned(),
        ..Event::default()
    };
    let start = c.property("DTSTART")?;
    if e.uid.is_empty() {
        return None;
    }
    e.start = parse_date_time(start)?;
    e.summary = cut(&simplified(&c.text("SUMMARY")), max_text_length);
    e.description = cut(&c.text("DESCRIPTION"), max_text_length);
    e.location = cut(&simplified(&c.text("LOCATION")), max_text_length);
    e.url = cut(c.text("URL").trim(), 2000);
    e.status = trimmed_upper(&c.text("STATUS"));
    e.color = normalized_color(&c.text("COLOR"));
    e.sequence = string_to_i32(c.text("SEQUENCE").trim()).unwrap_or(0);
    e.transparent = brulion_qt::eq_ignoring_case(c.text("TRANSP").trim(), "TRANSPARENT");
    if let Some(end) = c.property("DTEND")
        && let Some(v) = parse_date_time(end)
    {
        e.end = Some(v);
    }
    if e.end.is_none()
        && let Some(d) = c.property("DURATION")
    {
        e.duration = parse_duration_parts(&d.value);
    }
    if let Some(r) = c.property("RRULE") {
        e.rrule_text = r.value.trim().to_owned();
        e.rrule = parse_rrule(&e.rrule_text).ok();
    }
    for p in &c.properties {
        if p.name == "RDATE" {
            e.rdates.extend(date_list(p));
        } else if p.name == "EXDATE" {
            e.exdates.extend(date_list(p));
        } else if p.name == "CATEGORIES" {
            for cat in p.value.split(',').filter(|part| !part.is_empty()) {
                let t = unescape_text(cat).trim().to_owned();
                if !t.is_empty() && !e.categories.contains(&t) {
                    e.categories.push(t);
                }
            }
        }
    }
    if let Some(rid) = c.property("RECURRENCE-ID") {
        e.recurrence_id = parse_date_time(rid);
        e.this_and_future = brulion_qt::eq_ignoring_case(&rid.param("RANGE"), "THISANDFUTURE");
    }
    for a in c.children_named("VALARM") {
        let Some(trigger) = a.property("TRIGGER") else {
            continue;
        };
        let mut alarm = EventAlarm {
            action: trimmed_upper(&a.text("ACTION")),
            ..EventAlarm::default()
        };
        alarm.audio = alarm.action == "AUDIO";
        if brulion_qt::eq_ignoring_case(&trigger.param("VALUE"), "DATE-TIME")
            || !trigger.value.contains('P')
        {
            alarm.absolute = parse_date_time(trigger);
        } else {
            alarm.relative = parse_duration_parts(&trigger.value);
            alarm.from_end = brulion_qt::eq_ignoring_case(&trigger.param("RELATED"), "END");
        }
        if alarm.absolute.is_some() || alarm.relative.is_some() {
            e.alarms.push(alarm);
        }
    }
    read_participants(c, &mut e, max_text_length);
    Some(e)
}

/// Parse one iCalendar object (a feed, a CalDAV resource) and add its events to `into` (its
/// VTIMEZONEs into `into.zones`; the name and colour only when `into` has none). `href`: the
/// CalDAV resource, stamped on the events. Data larger than `limits.max_bytes` is refused
/// (`truncated`); data that is no calendar adds nothing.
pub fn append_calendar_data(into: &mut CalendarData, ics: &[u8], href: &str, limits: &ParseLimits) {
    if ics.len() > limits.max_bytes {
        into.truncated = true;
        return;
    }
    let mut warnings: Vec<String> = Vec::new();
    let roots = ical::parse(ics, &mut warnings);
    if !warnings.is_empty() {
        into.malformed = true;
    }
    for root in &roots {
        if root.name != "VCALENDAR" {
            into.malformed = true;
            continue;
        }
        into.zones.add_calendar(root);
        if into.name.is_empty() {
            into.name = simplified(&root.text("X-WR-CALNAME"));
            if into.name.is_empty() {
                into.name = simplified(&root.text("NAME"));
            }
            into.name = cut(&into.name, 200);
        }
        if into.description.is_empty() {
            into.description = cut(root.text("X-WR-CALDESC").trim(), 2000);
        }
        if into.color.is_empty() {
            into.color = normalized_color(&root.text("COLOR"));
            if into.color.is_empty() {
                into.color = normalized_color(&root.text("X-APPLE-CALENDAR-COLOR"));
            }
        }
        for c in &root.children {
            if c.name != "VEVENT" {
                continue;
            }
            if into.events.len() >= limits.max_events {
                into.truncated = true;
                into.skipped += 1;
                continue;
            }
            match event_from_component(c, limits.max_text_length) {
                Some(mut e) => {
                    e.href = href.to_owned();
                    into.events.push(e);
                }
                None => into.skipped += 1,
            }
        }
    }
}

pub fn parse_calendar_data(ics: &[u8], limits: &ParseLimits) -> CalendarData {
    let mut data = CalendarData::default();
    append_calendar_data(&mut data, ics, "", limits);
    data
}

/// The occurrences of `data`'s events that overlap the days [from, to] (inclusive) in the wall
/// clock of `target`, sorted by start (all-day first within a day), then title. Cancelled events
/// and instances are left out; a series contributes at most `limits.max_occurrences` (the second
/// result is set when a limit cut something).
pub fn occurrences(
    data: &CalendarData,
    from: Date,
    to: Date,
    target: &TimeZone,
    limits: &ExpandLimits,
) -> (Vec<Occurrence>, bool) {
    if from > to {
        return (Vec::new(), false);
    }
    let Some(day_after) = brulion_dates::add_days(to, 1) else {
        return (Vec::new(), false);
    };
    let mut b = Builder {
        data,
        target,
        window_from: NaiveDateTime::midnight(from),
        window_to: NaiveDateTime::midnight(day_after),
        limits: *limits,
        truncated: false,
        out: Vec::new(),
        used_future: HashSet::new(),
    };
    // Masters and overrides of each UID, in file order.
    let mut by_uid: HashMap<&str, (Option<usize>, Vec<usize>)> = HashMap::new();
    let mut order: Vec<&str> = Vec::new();
    for (i, e) in data.events.iter().enumerate() {
        let entry = by_uid.entry(e.uid.as_str()).or_insert_with(|| {
            order.push(e.uid.as_str());
            (None, Vec::new())
        });
        if e.recurrence_id.is_some() {
            entry.1.push(i);
        } else if entry.0.is_none() {
            entry.0 = Some(i);
        }
    }
    for uid in &order {
        let (master, overrides) = &by_uid[uid];
        let master_cancelled = master.is_some_and(|m| data.events[m].cancelled());
        if let Some(m) = master {
            b.series(*m, overrides);
        }
        if master_cancelled {
            continue;
        }
        for &i in overrides {
            let e = &data.events[i];
            if e.cancelled() || b.used_future.contains(&i) {
                continue;
            }
            let span = span_of(e, &data.zones);
            let start = e.start.clone();
            b.add(i, &start, &span, e.recurrence_id.clone(), master.is_some());
        }
        if b.out.len() > 20_000 {
            b.truncated = true;
            break;
        }
    }
    b.out.sort_by(|a, c| {
        a.start
            .date
            .cmp(&c.start.date)
            .then_with(|| c.all_day.cmp(&a.all_day))
            .then_with(|| a.start.time.cmp(&c.start.time))
            .then_with(|| {
                compare_ignoring_case(&data.events[a.event].summary, &data.events[c.event].summary)
            })
    });
    (b.out, b.truncated)
}
