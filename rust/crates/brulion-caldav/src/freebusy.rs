//! Free/busy (RFC 4791 §7.10): the busy periods of a calendar between two moments, as the server
//! tells them to a CALDAV:free-busy-query REPORT — a VFREEBUSY whose FREEBUSY periods are in UTC
//! (the protocol's; callers show them in local wall-clock time). The answer comes from the
//! server, so it is bounded and every malformed period is skipped (`freebusy.h`,
//! `freebusy.cpp`).

use brulion_io::ical::{self, Component, Property};
use brulion_qt::{percent_decoded, starts_with_ignoring_case};
use brulion_qxml::{ReadElementText, Reader};
use brulion_util::unicode::to_upper;
use jiff::Timestamp;
use jiff::civil::{Date, DateTime};
use jiff::tz::TimeZone;

/// One busy period.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BusyPeriod {
    /// UTC.
    pub start: Timestamp,
    /// UTC, after `start`.
    pub end: Timestamp,
    /// FBTYPE: "BUSY", "BUSY-TENTATIVE" or "BUSY-UNAVAILABLE".
    pub kind: BusyKind,
}

/// The three kinds of busy time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BusyKind {
    Busy,
    Tentative,
    Unavailable,
}

impl BusyKind {
    /// FBTYPE as written.
    pub fn as_str(self) -> &'static str {
        match self {
            BusyKind::Busy => "BUSY",
            BusyKind::Tentative => "BUSY-TENTATIVE",
            BusyKind::Unavailable => "BUSY-UNAVAILABLE",
        }
    }
}

/// What an attendee's server told of their free/busy (RFC 6638 §5).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AttendeeBusy {
    /// `participant_address()` form ("ala@example.pl").
    pub address: String,
    /// request-status 2.x: the periods are theirs.
    pub known: bool,
    /// The request-status as written ("3.7;Invalid calendar user").
    pub status: String,
    /// By start.
    pub periods: Vec<BusyPeriod>,
}

/// "20261130T080000Z" (UTC only: RFC 5545 §3.8.2.6), `None` otherwise.
fn utc_of(text: &str) -> Option<Timestamp> {
    let b = text.as_bytes();
    if b.len() != 16 || b[8] != b'T' || b[15] != b'Z' {
        return None;
    }
    let digits = |from: usize, to: usize| -> Option<i32> {
        let part = &b[from..to];
        part.iter()
            .all(u8::is_ascii_digit)
            .then(|| part.iter().fold(0, |n, d| n * 10 + i32::from(d - b'0')))
    };
    let (y, mo, d) = (digits(0, 4)?, digits(4, 6)?, digits(6, 8)?);
    let (h, mi, s) = (digits(9, 11)?, digits(11, 13)?, digits(13, 15)?);
    if y < 1 {
        return None; // QDate has no year 0
    }
    let date = Date::new(y as i16, mo as i8, d as i8).ok()?;
    let time = jiff::civil::Time::new(h as i8, mi as i8, s as i8, 0).ok()?;
    DateTime::from_parts(date, time)
        .to_zoned_datetime(TimeZone::UTC)
        .ok()
        .map(|z| z.timestamp())
}

/// The end of a period "start/end" or "start/duration".
fn end_of(start: Timestamp, text: &str) -> Option<Timestamp> {
    if (text.starts_with('P') || text.starts_with('+'))
        && let Some(seconds) = ical::parse_duration(text)
    {
        return start
            .checked_add(jiff::SignedDuration::from_secs(seconds))
            .ok();
    }
    utc_of(text)
}

/// FBTYPE as one of the three busy kinds (`None` for FREE); an unknown one is busy (RFC 5545
/// §3.2.9).
fn type_of(fbtype: &str) -> Option<BusyKind> {
    match to_upper(fbtype).as_str() {
        "FREE" => None,
        "BUSY-TENTATIVE" => Some(BusyKind::Tentative),
        "BUSY-UNAVAILABLE" => Some(BusyKind::Unavailable),
        _ => Some(BusyKind::Busy),
    }
}

fn add_periods(p: &Property, out: &mut Vec<BusyPeriod>, max_periods: usize) {
    let Some(kind) = type_of(&p.param("FBTYPE")) else {
        return;
    };
    for period in p.value.split(',') {
        if out.len() >= max_periods {
            return;
        }
        let Some(slash) = period.find('/') else {
            continue;
        };
        let Some(start) = utc_of(period[..slash].trim()) else {
            continue;
        };
        let Some(end) = end_of(start, period[slash + 1..].trim()) else {
            continue;
        };
        if end > start {
            out.push(BusyPeriod { start, end, kind });
        }
    }
}

fn collect(c: &Component, out: &mut Vec<BusyPeriod>, max_periods: usize) {
    if c.name == "VFREEBUSY" {
        for p in &c.properties {
            if p.name == "FREEBUSY" {
                add_periods(p, out, max_periods);
            }
        }
    }
    for child in &c.children {
        collect(child, out, max_periods);
    }
}

/// "mailto:x" of an address given with or without its scheme.
fn mailto(address: &str) -> String {
    let a = address.trim();
    if starts_with_ignoring_case(a, "mailto:") {
        a.to_owned()
    } else {
        format!("mailto:{a}")
    }
}

/// An address without "mailto:" (any case) and percent-encoding.
fn address_of(href: &str) -> String {
    let a = percent_decoded(href.trim());
    if starts_with_ignoring_case(&a, "mailto:") {
        return a.chars().skip(7).collect();
    }
    a
}

fn name_is(reader: &Reader, name: &str) -> bool {
    reader.name().iter().copied().eq(name.encode_utf16())
}

fn text16(units: &[u16]) -> String {
    String::from_utf16_lossy(units)
}

/// One <response> of a schedule-response, the reader at its start element.
fn recipient_of(xml: &mut Reader) -> AttendeeBusy {
    let mut out = AttendeeBusy::default();
    while xml.read_next_start_element() {
        if name_is(xml, "recipient") {
            while xml.read_next_start_element() {
                if name_is(xml, "href") {
                    let text =
                        text16(&xml.read_element_text(ReadElementText::ErrorOnUnexpectedElement));
                    out.address = address_of(&text);
                } else {
                    xml.skip_current_element();
                }
            }
        } else if name_is(xml, "request-status") {
            out.status = text16(&xml.read_element_text(ReadElementText::ErrorOnUnexpectedElement))
                .trim()
                .to_owned();
        } else if name_is(xml, "calendar-data") {
            let text = text16(&xml.read_element_text(ReadElementText::ErrorOnUnexpectedElement));
            out.periods = parse_free_busy(text.as_bytes(), 10_000);
        } else {
            xml.skip_current_element();
        }
    }
    out.known = out.status.starts_with("2.") || out.status == "2";
    if !out.known {
        out.periods.clear();
    }
    out
}

fn format_utc(t: Timestamp) -> String {
    ical::format_utc(&t.to_zoned_datetime(TimeZone::UTC))
}

/// The REPORT body asking `[from, to)` (sent in UTC).
pub fn free_busy_query_body(from: Timestamp, to: Timestamp) -> Vec<u8> {
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n\
         <C:free-busy-query xmlns:C=\"urn:ietf:params:xml:ns:caldav\">\n  \
         <C:time-range start=\"{}\" end=\"{}\"/>\n</C:free-busy-query>\n",
        format_utc(from),
        format_utc(to)
    )
    .into_bytes()
}

/// The VFREEBUSY request an organizer POSTs to their schedule outbox for `attendees`' free/busy in
/// [from, to) (addresses with or without "mailto:"; `uid` and `stamp` name it).
pub fn free_busy_request(
    organizer: &str,
    attendees: &[String],
    from: Timestamp,
    to: Timestamp,
    uid: &str,
    stamp: Timestamp,
) -> Vec<u8> {
    let mut w = ical::Writer::new();
    w.begin("VCALENDAR");
    w.property("VERSION", "2.0", &[]);
    w.property("PRODID", "-//Brulion//CalDAV//EN", &[]);
    w.property("METHOD", "REQUEST", &[]);
    w.begin("VFREEBUSY");
    w.property("UID", uid, &[]);
    w.property("DTSTAMP", &format_utc(stamp), &[]);
    w.property("DTSTART", &format_utc(from), &[]);
    w.property("DTEND", &format_utc(to), &[]);
    w.property("ORGANIZER", &mailto(organizer), &[]);
    for a in attendees {
        w.property("ATTENDEE", &mailto(a), &[]);
    }
    w.end("VFREEBUSY");
    w.end("VCALENDAR");
    w.data().to_vec()
}

/// The recipients of a CALDAV:schedule-response, in its order (at most `max_recipients`); none for
/// an answer that is no XML.
pub fn parse_schedule_response(data: &[u8], max_recipients: usize) -> Vec<AttendeeBusy> {
    let mut out = Vec::new();
    let mut xml = Reader::from_bytes(data);
    if !xml.read_next_start_element() || !name_is(&xml, "schedule-response") {
        return out;
    }
    while xml.read_next_start_element() && out.len() < max_recipients {
        if name_is(&xml, "response") {
            out.push(recipient_of(&mut xml));
        } else {
            xml.skip_current_element();
        }
    }
    out
}

/// The busy periods of a VFREEBUSY answer (every VFREEBUSY of it; FBTYPE=FREE left out), by start,
/// at most `max_periods`. A period is "start/end" or "start/duration", both UTC (RFC 5545 §3.3.9).
pub fn parse_free_busy(ics: &[u8], max_periods: usize) -> Vec<BusyPeriod> {
    let mut out = Vec::new();
    let mut warnings = Vec::new();
    for c in &ical::parse(ics, &mut warnings) {
        collect(c, &mut out, max_periods);
    }
    out.sort_by_key(|p| p.start);
    out
}

/// `periods` of any type merged where they overlap or touch, by start (what "busy" shows).
pub fn merged_busy(mut periods: Vec<BusyPeriod>) -> Vec<BusyPeriod> {
    periods.sort_by_key(|p| p.start);
    let mut out: Vec<BusyPeriod> = Vec::new();
    for p in periods {
        match out.last_mut() {
            Some(last) if p.start <= last.end => last.end = last.end.max(p.end),
            _ => out.push(p),
        }
    }
    out
}
