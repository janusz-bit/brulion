//! iCalendar (RFC 5545) reading and writing: content lines with folding and TEXT escaping,
//! components, DATE / DATE-TIME values with time zones, durations and the RRULE subset that maps to
//! Brulion's recurrence rules (`ical.h`, `ical.cpp`).
//!
//! Differences from the C++: a zone is a [`jiff::tz::TimeZone`] (found by name in the time zone
//! database the crate is built with; Windows ids through
//! [`brulion_qt::windows_id_to_default_iana_id`]); an unknown `TZID` is floating either way
//! ([`to_wall_clock`] says so in its second result). A date in year 0 is no date (`QDate` has
//! none); the dates are `jiff::civil::Date`s.

use std::collections::HashMap;
use std::sync::LazyLock;

use brulion_dates::{DateSpec, Freq, MAX_RECURRENCE_INTERVAL, RecurrenceRule, normalize_rule};
use brulion_qt::{string_to_i32, windows_id_to_default_iana_id};
use brulion_text::decode_text;
use brulion_tr::tr;
use brulion_util::unicode::to_upper;
use jiff::ZonedDateTime;
use jiff::civil::{Date, Time};
use jiff::tz::TimeZone;
use regex::Regex;

const MAX_LINE_OCTETS: usize = 75;
const MAX_NESTING: usize = 16;

/// BYDAY codes of Monday … Sunday.
const WEEKDAY_CODES: [&str; 7] = ["MO", "TU", "WE", "TH", "FR", "SA", "SU"];
/// Monday … Friday: "every weekday" (FREQ=DAILY;BYDAY=MO,TU,WE,TH,FR).
const WORKDAYS: [i64; 5] = [1, 2, 3, 4, 5];

/// A content line: `NAME;PARAM=value:VALUE`. Names and parameter names are upper-cased; `value`
/// is raw (TEXT values are still escaped — see [`unescape_text`]).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Property {
    pub name: String,
    pub params: HashMap<String, String>,
    pub value: String,
}

impl Property {
    /// The parameter `key` ("" when missing).
    pub fn param(&self, key: &str) -> String {
        self.params.get(key).cloned().unwrap_or_default()
    }
}

/// A component (`BEGIN:VEVENT` … `END:VEVENT`) with its properties and sub-components.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Component {
    pub name: String,
    pub properties: Vec<Property>,
    pub children: Vec<Component>,
}

impl Component {
    /// First property called `key` (upper case).
    pub fn property(&self, key: &str) -> Option<&Property> {
        self.properties.iter().find(|p| p.name == key)
    }

    /// Unescaped TEXT value of the first property called `key` ("" when missing).
    pub fn text(&self, key: &str) -> String {
        self.property(key)
            .map_or_else(String::new, |p| unescape_text(&p.value))
    }

    /// Sub-components called `component_name`.
    pub fn children_named(&self, component_name: &str) -> Vec<&Component> {
        self.children
            .iter()
            .filter(|c| c.name == component_name)
            .collect()
    }
}

/// Unfold on bytes: a line break followed by a space or tab continues the previous line.
fn unfold(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len());
    let mut i = 0;
    while i < data.len() {
        let c = data[i];
        if c == b'\r' || c == b'\n' {
            let mut j = i;
            if c == b'\r' && j + 1 < data.len() && data[j + 1] == b'\n' {
                j += 1;
            }
            if j + 1 < data.len() && (data[j + 1] == b' ' || data[j + 1] == b'\t') {
                i = j + 2;
                continue;
            }
            out.push(b'\n');
            i = j + 1;
            continue;
        }
        out.push(c);
        i += 1;
    }
    out
}

/// Split a content line at `;` / `:` outside double quotes.
fn parse_line(line: &str) -> Option<Property> {
    let mut colon: Option<usize> = None;
    let mut semicolons: Vec<usize> = Vec::new();
    let mut quoted = false;
    for (i, c) in line.char_indices() {
        if c == '"' {
            quoted = !quoted;
        } else if !quoted && c == ';' {
            semicolons.push(i);
        } else if !quoted && c == ':' {
            colon = Some(i);
            break;
        }
    }
    let colon = colon.filter(|&c| c > 0)?;
    let name_end = semicolons.first().copied().unwrap_or(colon);
    let name = to_upper(line[..name_end].trim());
    if name.is_empty() {
        return None;
    }
    let mut p = Property {
        name,
        params: HashMap::new(),
        value: String::new(),
    };
    for (k, &semicolon) in semicolons.iter().enumerate() {
        let from = semicolon + 1;
        let to = semicolons.get(k + 1).copied().unwrap_or(colon);
        let param = &line[from..to];
        let Some(eq) = param.find('=').filter(|&eq| eq > 0) else {
            continue;
        };
        let value: String = param[eq + 1..].chars().filter(|&c| c != '"').collect();
        p.params.insert(to_upper(param[..eq].trim()), value);
    }
    p.value = line[colon + 1..].to_owned();
    Some(p)
}

fn weekday_from_code(code: &str) -> Option<i64> {
    WEEKDAY_CODES
        .iter()
        .position(|c| c.eq_ignore_ascii_case(code))
        .map(|d| d as i64 + 1)
}

/// The zone a TZID names, `None` when unknown ([`to_wall_clock`] then keeps the time as
/// written).
fn zone_from_tzid(tzid: &str) -> Option<TimeZone> {
    let id = tzid.trim();
    if let Ok(zone) = TimeZone::get(id) {
        return Some(zone);
    }
    // "/mozilla.org/20050126_1/Europe/Warsaw" and similar prefixes: try the trailing parts.
    let parts: Vec<&str> = id.split('/').filter(|p| !p.is_empty()).collect();
    for k in parts.len().saturating_sub(3)..parts.len() {
        if let Ok(zone) = TimeZone::get(&parts[k..].join("/")) {
            return Some(zone);
        }
    }
    // Windows names ("Central European Standard Time").
    windows_id_to_default_iana_id(id).and_then(|iana| TimeZone::get(iana).ok())
}

fn close_to(stack: &mut Vec<Component>, roots: &mut Vec<Component>, depth: usize) {
    while stack.len() > depth {
        let done = stack.pop().expect("a component above the depth");
        match stack.last_mut() {
            Some(parent) => parent.children.push(done),
            None => roots.push(done),
        }
    }
}

/// Parse iCalendar data: lines unfolded (CRLF/LF + space or tab, on bytes, so a fold inside a
/// UTF-8 sequence is harmless), decoded as UTF-8 (BOM skipped; data that is not UTF-8 is read as
/// windows-1250 / windows-1252 like other text files), parsed into components. Lines outside any
/// component, unmatched END lines and malformed lines are ignored (with a warning); unterminated
/// components are closed at the end. Returns the top-level components (VCALENDAR).
pub fn parse(data: &[u8], warnings: &mut Vec<String>) -> Vec<Component> {
    let mut roots: Vec<Component> = Vec::new();
    let mut stack: Vec<Component> = Vec::new();
    let mut malformed = false;
    // UTF-8 as RFC 5545 requires; old exports in a Windows code page are read like other text.
    let text = decode_text(&unfold(data));
    for line in text.split('\n') {
        if line.trim().is_empty() {
            continue;
        }
        let Some(mut prop) = parse_line(line) else {
            malformed = true;
            continue;
        };
        if prop.name == "BEGIN" {
            if stack.len() >= MAX_NESTING {
                malformed = true;
            } else {
                stack.push(Component {
                    name: to_upper(prop.value.trim()),
                    ..Component::default()
                });
            }
        } else if prop.name == "END" {
            // Close up to the matching component.
            let name = to_upper(prop.value.trim());
            match stack.iter().rposition(|c| c.name == name) {
                Some(found) => close_to(&mut stack, &mut roots, found),
                None => malformed = true,
            }
        } else if let Some(top) = stack.last_mut() {
            top.properties.push(std::mem::take(&mut prop));
        } else {
            malformed = true;
        }
    }
    if !stack.is_empty() {
        malformed = true;
    }
    close_to(&mut stack, &mut roots, 0);
    if malformed {
        warnings.push(tr!(
            "IoMessages",
            "The calendar contains malformed lines; they were ignored."
        ));
    }
    roots
}

/// TEXT unescaping: `\\` `\;` `\,` `\n` `\N` (a lone backslash is kept).
pub fn unescape_text(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.peek().copied() {
            None => out.push(c),
            Some('n' | 'N') => {
                out.push('\n');
                chars.next();
            }
            Some(n @ ('\\' | ';' | ',' | ':' | '"')) => {
                out.push(n);
                chars.next();
            }
            Some(_) => out.push(c),
        }
    }
    out
}

/// TEXT escaping: `\` `;` `,` and line breaks (CRLF, CR and LF become `\n`); other control
/// characters (not allowed in TEXT) are dropped, tabs kept.
pub fn escape_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 8);
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' | ';' | ',' => {
                out.push('\\');
                out.push(c);
            }
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                out.push_str("\\n");
            }
            '\n' => out.push_str("\\n"),
            c if ((c as u32) < 0x20 && c != '\t') || c as u32 == 0x7f => {} // not allowed in TEXT
            c => out.push(c),
        }
    }
    out
}

/// Fold one content line (without terminator) to lines of at most 75 octets joined by "\r\n " —
/// never inside a UTF-8 sequence.
pub fn fold_line(line: &str) -> Vec<u8> {
    let utf8 = line.as_bytes();
    let mut out = Vec::with_capacity(utf8.len() + utf8.len() / MAX_LINE_OCTETS * 3);
    let mut pos = 0usize;
    let mut limit = MAX_LINE_OCTETS;
    while utf8.len() - pos > limit {
        let mut cut = pos + limit;
        // Never split a UTF-8 sequence: move back over continuation bytes (10xxxxxx).
        while cut > pos && (utf8[cut] & 0xC0) == 0x80 {
            cut -= 1;
        }
        if cut == pos {
            cut = pos + limit; // not UTF-8 at all; cannot happen for a str
        }
        out.extend_from_slice(&utf8[pos..cut]);
        out.extend_from_slice(b"\r\n ");
        pos = cut;
        limit = MAX_LINE_OCTETS - 1; // the leading space counts
    }
    out.extend_from_slice(&utf8[pos..]);
    out
}

/// A DATE or DATE-TIME value as written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DateTimeValue {
    pub date: Date,
    /// `None` for DATE values (all-day).
    pub time: Option<Time>,
    /// Trailing "Z".
    pub utc: bool,
    /// TZID parameter, empty for UTC and floating times.
    pub tzid: String,
}

static DATE_TIME: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^([0-9]{8})(?:T([0-9]{2})([0-9]{2})([0-9]{2})?(?:\.[0-9]+)?(Z)?)?$")
        .expect("the date-time pattern is valid")
});

/// Parse the value of a DTSTART / DTEND / DUE / COMPLETED / RECURRENCE-ID / TRIGGER property
/// (`VALUE=DATE` or an 8-digit value gives a date; seconds are dropped). Lenient about "-" and ":"
/// separators. `None` for anything else.
pub fn parse_date_time(property: &Property) -> Option<DateTimeValue> {
    let v: String = property
        .value
        .trim()
        .chars()
        .filter(|&c| c != '-' && c != ':')
        .collect();
    let m = DATE_TIME.captures(&v)?;
    let digits = &m[1];
    let (year, month, day): (i16, i8, i8) = (
        digits[..4].parse().ok()?,
        digits[4..6].parse().ok()?,
        digits[6..].parse().ok()?,
    );
    if year < 1 {
        return None; // QDate has no year 0
    }
    let date = Date::new(year, month, day).ok()?;
    let date_only = property.param("VALUE").eq_ignore_ascii_case("DATE") || m.get(2).is_none();
    if date_only {
        return Some(DateTimeValue {
            date,
            time: None,
            utc: false,
            tzid: String::new(),
        });
    }
    let time = Time::new(m[2].parse().ok()?, m[3].parse().ok()?, 0, 0).ok()?;
    let utc = m.get(5).is_some();
    let tzid = if utc {
        String::new()
    } else {
        property.param("TZID")
    };
    Some(DateTimeValue {
        date,
        time: Some(time),
        utc,
        tzid,
    })
}

/// Local wall-clock date(-time) in `zone`: UTC and TZID times are converted, floating times and
/// dates are kept. An unknown TZID is treated as floating (the second result is then true).
pub fn to_wall_clock(value: &DateTimeValue, zone: &TimeZone) -> (DateSpec, bool) {
    let Some(time) = value.time else {
        return (DateSpec::new(value.date, None), false);
    };
    let as_written = DateSpec::new(value.date, Some(time));
    let source = if value.utc {
        TimeZone::UTC
    } else if !value.tzid.is_empty() {
        match zone_from_tzid(&value.tzid) {
            Some(source) => source,
            None => return (as_written, true),
        }
    } else {
        return (as_written, false); // floating
    };
    let local = value
        .date
        .to_datetime(time)
        .to_zoned_datetime(source)
        .map(|zoned| zoned.with_time_zone(zone.clone()).datetime());
    match local {
        Ok(local) => match Time::new(local.hour(), local.minute(), 0, 0) {
            Ok(t) => (DateSpec::new(local.date(), Some(t)), false),
            Err(_) => (as_written, false),
        },
        Err(_) => (as_written, false),
    }
}

/// A duration as RFC 5545 3.3.6 counts it: `days` (weeks and days — nominal: the same wall-clock
/// time on another day, whatever DST does) and `seconds` (hours, minutes, seconds — exact). Both
/// carry the sign of the duration.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Duration {
    pub days: i64,
    pub seconds: i64,
}

static DURATION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)^([+-])?P(?:([0-9]+)W)?(?:([0-9]+)D)?(?:T(?:([0-9]+)H)?(?:([0-9]+)M)?(?:([0-9]+)S)?)?$",
    )
    .expect("the duration pattern is valid")
});

/// A duration (`-PT15M`, `P1DT2H`, `P2W`) split into nominal days and exact seconds; `None` when
/// malformed.
pub fn parse_duration_parts(value: &str) -> Option<Duration> {
    let trimmed = value.trim();
    let m = DURATION.captures(trimmed)?;
    if trimmed.ends_with(['T', 't']) {
        return None;
    }
    let mut any = false;
    let mut num = |group: usize| -> i64 {
        match m.get(group) {
            None => 0,
            Some(g) => {
                any = true;
                g.as_str()
                    .chars()
                    .take(9)
                    .collect::<String>()
                    .parse()
                    .unwrap_or(0)
            }
        }
    };
    let (w, d, h, min, s) = (num(2), num(3), num(4), num(5), num(6));
    let mut out = Duration {
        days: w * 7 + d,
        seconds: h * 3600 + min * 60 + s,
    };
    if !any {
        return None;
    }
    if m.get(1).is_some_and(|sign| sign.as_str() == "-") {
        out.days = -out.days;
        out.seconds = -out.seconds;
    }
    Some(out)
}

/// A duration in seconds (days counted as 86400 s); `None` when malformed.
pub fn parse_duration(value: &str) -> Option<i64> {
    let d = parse_duration_parts(value)?;
    Some(d.days * 86400 + d.seconds)
}

/// RRULE → recurrence rule. Supported: FREQ=DAILY/WEEKLY/MONTHLY/YEARLY, INTERVAL, BYDAY
/// (weekdays for WEEKLY; MO–FR for DAILY = "every weekday"), BYMONTHDAY (one day, -1 = last).
/// Parts that cannot be represented but leave a usable rule (COUNT, UNTIL, BYMONTH, WKST, …) are
/// listed in `dropped`. `None` when the rule cannot be represented (hourly rules, "second
/// Tuesday", several month days, …).
pub fn parse_rrule(value: &str, dropped: &mut Vec<String>) -> Option<RecurrenceRule> {
    let mut parts: HashMap<String, String> = HashMap::new();
    for part in value.trim().split(';').filter(|p| !p.is_empty()) {
        let eq = part.find('=').filter(|&eq| eq > 0)?;
        parts.insert(to_upper(part[..eq].trim()), to_upper(part[eq + 1..].trim()));
    }
    let freq = match parts.remove("FREQ").unwrap_or_default().as_str() {
        "DAILY" => Freq::Day,
        "WEEKLY" => Freq::Week,
        "MONTHLY" => Freq::Month,
        "YEARLY" => Freq::Year,
        _ => return None,
    };
    let mut rule = RecurrenceRule::new(freq, 1);
    if let Some(interval) = parts.remove("INTERVAL") {
        let interval = i64::from(string_to_i32(&interval)?);
        if !(1..=MAX_RECURRENCE_INTERVAL).contains(&interval) {
            return None;
        }
        rule.interval = interval;
    }
    if let Some(byday) = parts.remove("BYDAY") {
        let mut days: Vec<i64> = Vec::new();
        for code in byday.split(',').filter(|c| !c.is_empty()) {
            days.push(weekday_from_code(code.trim())?); // "2TU", "-1FR": nth weekday of the month
        }
        days.sort_unstable();
        days.dedup();
        if rule.freq == Freq::Week {
            rule.weekdays = days;
        } else if rule.freq == Freq::Day && days == WORKDAYS {
            rule.weekdays_only = true;
        } else {
            return None;
        }
    }
    if let Some(day) = parts.remove("BYMONTHDAY") {
        let n = i64::from(string_to_i32(&day)?);
        if rule.freq != Freq::Month || n == 0 || !(-1..=31).contains(&n) {
            return None;
        }
        if n == -1 {
            rule.last_day_of_month = true;
        } else {
            rule.month_day = Some(n);
        }
    }
    parts.remove("WKST");
    let mut keys: Vec<String> = parts.into_keys().collect();
    keys.sort();
    dropped.extend(keys);
    Some(normalize_rule(&rule))
}

/// Recurrence rule → RRULE value ("FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,FR"). "when done" cannot be
/// expressed and is ignored.
pub fn format_rrule(input: &RecurrenceRule) -> String {
    let rule = normalize_rule(input);
    let by_day = |days: &[i64]| -> String {
        let codes: Vec<&str> = days
            .iter()
            .filter(|&&d| (1..=7).contains(&d))
            .map(|&d| WEEKDAY_CODES[d as usize - 1])
            .collect();
        format!("BYDAY={}", codes.join(","))
    };
    let mut parts: Vec<String> = Vec::new();
    parts.push(
        match rule.freq {
            Freq::Day => "FREQ=DAILY",
            Freq::Week => "FREQ=WEEKLY",
            Freq::Month => "FREQ=MONTHLY",
            Freq::Year => "FREQ=YEARLY",
        }
        .to_owned(),
    );
    if rule.interval > 1 {
        parts.push(format!("INTERVAL={}", rule.interval));
    }
    if rule.freq == Freq::Week && !rule.weekdays.is_empty() {
        parts.push(by_day(&rule.weekdays));
    } else if rule.weekdays_only {
        parts.push(by_day(&WORKDAYS));
    }
    if rule.freq == Freq::Month {
        if rule.last_day_of_month {
            parts.push("BYMONTHDAY=-1".to_owned());
        } else if let Some(day) = rule.month_day {
            parts.push(format!("BYMONTHDAY={day}"));
        }
    }
    parts.join(";")
}

/// "20261015".
pub fn format_date(date: Date) -> String {
    format!("{:04}{:02}{:02}", date.year(), date.month(), date.day())
}

/// "20261015T090000" (floating local time).
pub fn format_local_date_time(date: Date, time: Time) -> String {
    format!(
        "{}T{:02}{:02}{:02}",
        format_date(date),
        time.hour(),
        time.minute(),
        time.second()
    )
}

/// "20261015T070000Z".
pub fn format_utc(date_time: &ZonedDateTime) -> String {
    let utc = date_time.with_time_zone(TimeZone::UTC).datetime();
    format!("{}Z", format_local_date_time(utc.date(), utc.time()))
}

/// Writes iCalendar data: CRLF line endings, folded lines, escaped TEXT values.
#[derive(Debug, Clone, Default)]
pub struct Writer {
    data: Vec<u8>,
}

impl Writer {
    pub fn new() -> Writer {
        Writer::default()
    }

    pub fn begin(&mut self, component: &str) {
        self.property("BEGIN", component, &[]);
    }

    pub fn end(&mut self, component: &str) {
        self.property("END", component, &[]);
    }

    /// A property with a raw (already formatted) value. Parameter values containing `:` `;` or `,`
    /// are quoted (double quotes inside are dropped).
    pub fn property(&mut self, name: &str, value: &str, params: &[(&str, &str)]) {
        let mut line = name.to_owned();
        for (key, raw_value) in params {
            let v: String = raw_value
                .chars()
                .filter(|&c| c != '"' && c != '\r' && c != '\n')
                .collect();
            let quote = v.contains([':', ';', ',']);
            line.push(';');
            line.push_str(key);
            line.push('=');
            if quote {
                line.push('"');
                line.push_str(&v);
                line.push('"');
            } else {
                line.push_str(&v);
            }
        }
        // A raw value must not break the line structure.
        line.push(':');
        line.push_str(&value.replace(['\r', '\n'], " "));
        self.data.extend(fold_line(&line));
        self.data.extend_from_slice(b"\r\n");
    }

    /// A TEXT property (value escaped).
    pub fn text(&mut self, name: &str, value: &str, params: &[(&str, &str)]) {
        self.property(name, &escape_text(value), params);
    }

    pub fn data(&self) -> &[u8] {
        &self.data
    }
}
