//! Tasks of a CalDAV calendar as task lines of the notes (docs/SYNTAX.md §5 "Tasks synced with
//! CalDAV"): the fields both sides have in common ([`TaskFields`]), read from a task line and from
//! a VTODO, written into a task line (only the tokens that change, the rest of the line and the
//! note byte for byte) and into a VTODO (the server's version patched: properties Brulion does not
//! know travel back untouched), and how a line keeps its task's UID — its block id (`^c1x2y3z4a5b6`,
//! hidden in Brulion's editor and in Obsidian's reading view) (`taskmap.h`, `taskmap.cpp`).
//!
//! The events' functions (`eventedit.h`, written in the same C++ file) are in [`crate::eventedit`]
//! and use this module's property helpers.

use std::collections::HashMap;
use std::sync::LazyLock;

use brulion_dates::{
    DateSpec, UiLocale, canonical_recurrence, format_recurrence, iso_date, parse_recurrence,
};
use brulion_io::ical::{
    self, Component, DateTimeValue, Duration, Property, Writer, escape_text, format_date,
    format_local_date_time, format_utc, parse_date_time, parse_duration_parts, unescape_text,
};
use brulion_markdown::tokenedit::{
    find_first_line_token, replace_token_range, set_first_line_token,
};
use brulion_markdown::tokens::{
    self, TokenKind, block_id_at_end, find_tokens, format_reminder_token, is_valid_block_id,
    priority_emoji,
};
use brulion_markdown::{
    Block, Priority, TaskStatus, block_priority, set_block_priority, set_block_recurrence,
};
use brulion_qt::simplified;
use brulion_qtjson::{Object, Value};
use brulion_text::fnv1a64;
use brulion_util::unicode::{is_digit, is_letter_or_number, is_space, to_lower};
use jiff::civil::{Date, DateTime, Time};
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp, ZonedDateTime};
use regex::Regex;

use crate::rrule::NaiveDateTime;
use crate::util::{cut, trimmed_upper};
use crate::zones::ZoneTable;

const MAX_TEXT: usize = 20_000;

/// A reminder of a task: a wall-clock time, loud or not (⏰ / ⏰!).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TaskReminder {
    pub at: DateSpec,
    pub alarm: bool,
}

/// What a task line and a VTODO share, normalised so that one side's form compares equal to the
/// other's: priorities in the three classes iCalendar clients know (high = 1–4, medium = 5, low =
/// 6–9), "waiting" ([>]) as to do, reminders sorted, categories sorted case-insensitively.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskFields {
    pub summary: String,
    pub status: TaskStatus,
    /// 📅 ↔ DUE.
    pub due: Option<DateSpec>,
    /// ⏳ (or 🛫 when the line has it) ↔ DTSTART.
    pub start: Option<DateSpec>,
    pub priority: Priority,
    /// ✅ ↔ COMPLETED.
    pub completed: Option<Date>,
    /// 🔁, canonical English ("" none or not representable).
    pub recurrence: String,
    /// ⏰ ↔ VALARM (DISPLAY, AUDIO).
    pub reminders: Vec<TaskReminder>,
    /// The line's trailing #tags ↔ CATEGORIES.
    pub categories: Vec<String>,
    /// The line's continuation text ↔ DESCRIPTION.
    pub description: String,
    /// RELATED-TO;RELTYPE=PARENT / the task the line is nested in.
    pub parent_uid: String,
}

impl Default for TaskFields {
    fn default() -> Self {
        TaskFields {
            summary: String::new(),
            status: TaskStatus::Todo,
            due: None,
            start: None,
            priority: Priority::None,
            completed: None,
            recurrence: String::new(),
            reminders: Vec::new(),
            categories: Vec::new(),
            description: String::new(),
            parent_uid: String::new(),
        }
    }
}

/// Which fields differ (bit set of the `FIELD_…` constants).
pub const FIELD_SUMMARY: u32 = 1 << 0;
pub const FIELD_STATUS: u32 = 1 << 1;
pub const FIELD_DUE: u32 = 1 << 2;
pub const FIELD_START: u32 = 1 << 3;
pub const FIELD_PRIORITY: u32 = 1 << 4;
pub const FIELD_COMPLETED: u32 = 1 << 5;
pub const FIELD_RECURRENCE: u32 = 1 << 6;
pub const FIELD_REMINDERS: u32 = 1 << 7;
pub const FIELD_CATEGORIES: u32 = 1 << 8;
pub const FIELD_DESCRIPTION: u32 = 1 << 9;
/// RELATED-TO;RELTYPE=PARENT ↔ the task the line is nested in.
pub const FIELD_PARENT: u32 = 1 << 10;
pub const ALL_FIELDS: u32 = (1 << 11) - 1;

/// What a VTODO is written with.
#[derive(Debug, Clone)]
pub struct TodoContext {
    /// DTSTAMP, LAST-MODIFIED (any zone; written in UTC).
    pub now: ZonedDateTime,
    /// The device's: wall-clock times are written in it (TZID + VTIMEZONE). `None`: no zone is
    /// known (the C++'s invalid `QTimeZone`): times are floating, the system's zone is the local one.
    pub zone: Option<TimeZone>,
    pub prod_id: String,
}

impl TodoContext {
    pub fn new(now: ZonedDateTime, zone: Option<TimeZone>) -> TodoContext {
        TodoContext {
            now,
            zone,
            prod_id: "-//Brulion//Brulion//EN".to_owned(),
        }
    }

    /// The zone local times are read in: the device's, else the system's.
    pub(crate) fn zone_or_system(&self) -> TimeZone {
        self.zone.clone().unwrap_or_else(TimeZone::system)
    }
}

// ---- small helpers ---------------------------------------------------------------------------------

/// PCRE's `\s` without Unicode properties (the C++'s `QRegularExpression`s): ASCII white space.
const SP: &str = r"[ \t\n\x0B\x0C\r]";

static BLOCK_START: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(
        r"^(?:[-*+](?:{SP}|$)|#|>|\||[0-9]{{1,9}}[.)](?:{SP}|$)|```|~~~|\$\$)"
    ))
    .expect("the block start pattern is valid")
});

static ESCAPED_BLOCK_START: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(
        r"^\\(?:[-*+](?:{SP}|$)|#|>|\||[0-9]{{1,9}}[.)](?:{SP}|$)|```|~~~|\$\$)"
    ))
    .expect("the escaped block start pattern is valid")
});

static TRAILING_TAG: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(
        r"(?:^|{SP})#(\[\[([^\]]+)\]\]|[^ \t\n\x0B\x0C\r#\[\]]+)$"
    ))
    .expect("the trailing tag pattern is valid")
});

/// A description line as a continuation line of a task: a line that would start a list item, a
/// heading, a quote or a table gets a backslash before it.
fn escape_continuation(line: &str) -> String {
    if BLOCK_START.is_match(line) {
        format!("\\{line}")
    } else {
        line.to_owned()
    }
}

/// [`escape_continuation`] undone.
fn unescape_continuation(line: &str) -> String {
    if ESCAPED_BLOCK_START.is_match(line) {
        line[1..].to_owned()
    } else {
        line.to_owned()
    }
}

fn priority_class(p: Priority) -> Priority {
    match p {
        Priority::Highest | Priority::High => Priority::High,
        Priority::Lowest | Priority::Low => Priority::Low,
        other => other,
    }
}

pub(crate) fn normalized_description(text: &str) -> String {
    let t = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut lines: Vec<&str> = t
        .split('\n')
        .map(|l| l.trim_end_matches(is_space))
        .collect();
    while lines.first().is_some_and(|l| l.is_empty()) {
        lines.remove(0);
    }
    while lines.last().is_some_and(|l| l.is_empty()) {
        lines.pop();
    }
    cut(&lines.join("\n"), MAX_TEXT)
}

fn status_char(s: TaskStatus) -> &'static str {
    match s {
        TaskStatus::Todo => " ",
        TaskStatus::Doing => "/",
        TaskStatus::Done => "x",
        TaskStatus::Cancelled => "-",
        TaskStatus::Deferred => ">",
    }
}

/// A category as a tag name: blanks become "-", characters a tag cannot hold are dropped.
fn tag_for(category: &str) -> String {
    let mut out = String::new();
    for c in category.trim().chars() {
        if is_letter_or_number(c) || c == '_' || c == '-' || c == '/' {
            out.push(c);
        } else if is_space(c) && !out.ends_with('-') {
            out.push('-');
        }
    }
    while out.ends_with('-') || out.ends_with('/') {
        out.pop();
    }
    // A tag of digits only is no tag (Obsidian): "#2026" would stay text.
    let digits = !out.is_empty() && out.chars().all(is_digit);
    if digits { String::new() } else { out }
}

/// The text of a task's first line split into its summary and trailing #tags.
fn split_trailing_tags(text: &str) -> (String, Vec<String>) {
    let mut rest = text.trim().to_owned();
    let mut tags: Vec<String> = Vec::new();
    while let Some(m) = TRAILING_TAG.captures(&rest) {
        let tag = m
            .get(2)
            .filter(|g| !g.as_str().is_empty())
            .or_else(|| m.get(1))
            .map_or_else(String::new, |g| g.as_str().to_owned());
        tags.insert(0, tag);
        let start = m.get(0).map_or(0, |g| g.start());
        rest = rest[..start].trim().to_owned();
    }
    (simplified(&rest), tags)
}

fn spec_of(date: Date, time: Time) -> DateSpec {
    DateSpec::new(date, Some(hour_minute(time)))
}

/// `time` with its seconds dropped.
pub(crate) fn hour_minute(time: Time) -> Time {
    Time::new(time.hour(), time.minute(), 0, 0).expect("a time")
}

fn wall_clock(c: &Component, name: &str, zones: &ZoneTable, zone: &TimeZone) -> Option<DateSpec> {
    let v = parse_date_time(c.property(name)?)?;
    if v.time.is_none() {
        return Some(DateSpec::day(v.date));
    }
    let t = zones.to_target(&v, zone);
    Some(spec_of(t.date, t.time))
}

/// `base` moved by a duration on the wall clock of `zone` (days nominal, seconds exact).
fn shifted(base: &DateSpec, d: &Duration, zone: &TimeZone) -> Option<DateSpec> {
    let day = brulion_dates::add_days(base.date, d.days)?;
    let time = base.time.unwrap_or(Time::midnight());
    let moved = day
        .to_datetime(time)
        .to_zoned_datetime(zone.clone())
        .ok()
        .and_then(|z| z.checked_add(SignedDuration::from_secs(d.seconds)).ok());
    Some(match moved {
        Some(m) => spec_of(m.date(), m.time()),
        None => DateSpec::new(day, Some(time)),
    })
}

// ---- VTODO properties ---------------------------------------------------------------------------

pub(crate) fn remove_property(c: &mut Component, name: &str) {
    c.properties.retain(|p| p.name != name);
}

pub(crate) fn make_property(name: &str, params: &[(&str, &str)], value: &str) -> Property {
    Property {
        name: name.to_owned(),
        params: params
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect(),
        value: value.to_owned(),
    }
}

pub(crate) fn set_property(
    c: &mut Component,
    name: &str,
    value: &str,
    params: HashMap<String, String>,
) {
    if let Some(first) = c.properties.iter().position(|p| p.name == name) {
        c.properties[first].value = value.to_owned();
        c.properties[first].params = params;
        // Drop later duplicates of a single-valued property.
        let mut index = 0;
        c.properties.retain(|p| {
            let keep = p.name != name || index == first;
            index += 1;
            keep
        });
        return;
    }
    c.properties.push(Property {
        name: name.to_owned(),
        params,
        value: value.to_owned(),
    });
}

fn set_text(c: &mut Component, name: &str, value: &str) {
    set_property(c, name, value, HashMap::new());
}

/// Whether `zone` is UTC (Qt's `Qt::UTC` spec).
fn is_utc(zone: &TimeZone) -> bool {
    *zone == TimeZone::UTC || zone.iana_name() == Some("UTC")
}

/// The IANA id of a zone (`None` when unknown).
pub(crate) fn zone_id(zone: &TimeZone) -> Option<String> {
    zone.iana_name().map(str::to_owned)
}

/// A named zone (not UTC, not "UTC…"): what TZID and a VTIMEZONE can be written for.
pub(crate) fn usable_zone(zone: Option<&TimeZone>) -> bool {
    let Some(zone) = zone else {
        return false;
    };
    match zone.iana_name() {
        Some(id) => !id.is_empty() && id != "UTC" && !id.starts_with("UTC"),
        None => false,
    }
}

/// A DATE or DATE-TIME property of `spec` (the device's wall clock): TZID of the device's zone.
pub(crate) fn date_property(
    name: &str,
    spec: &DateSpec,
    zone: Option<&TimeZone>,
    used_zone: &mut bool,
) -> Property {
    let Some(time) = spec.time else {
        return make_property(name, &[("VALUE", "DATE")], &format_date(spec.date));
    };
    if usable_zone(zone) {
        *used_zone = true;
        let id = zone.and_then(zone_id).unwrap_or_default();
        return make_property(
            name,
            &[("TZID", id.as_str())],
            &format_local_date_time(spec.date, time),
        );
    }
    if let Some(zone) = zone
        && is_utc(zone)
        && let Ok(utc) = spec.date.to_datetime(time).to_zoned_datetime(TimeZone::UTC)
    {
        return make_property(name, &[], &format_utc(&utc));
    }
    make_property(name, &[], &format_local_date_time(spec.date, time)) // floating
}

pub(crate) fn set_date(
    c: &mut Component,
    name: &str,
    spec: &DateSpec,
    zone: Option<&TimeZone>,
    used_zone: &mut bool,
) {
    let p = date_property(name, spec, zone, used_zone);
    set_property(c, name, &p.value, p.params);
}

fn completed_value(date: Date, ctx: &TodoContext) -> String {
    let zone = ctx.zone_or_system();
    let now = ctx.now.with_time_zone(zone.clone());
    let when = if now.date() == date {
        Some(now)
    } else {
        date.to_datetime(Time::new(12, 0, 0, 0).expect("a time"))
            .to_zoned_datetime(zone)
            .ok()
    };
    when.map_or_else(String::new, |w| format_utc(&w))
}

fn set_alarms(todo: &mut Component, f: &TaskFields, ctx: &TodoContext) {
    // Only the alarms Brulion shows: DISPLAY and AUDIO ones go, e-mail and others stay.
    todo.children.retain(|a| {
        if a.name != "VALARM" {
            return true;
        }
        let action = trimmed_upper(&a.text("ACTION"));
        !(action.is_empty() || action == "DISPLAY" || action == "AUDIO")
    });
    let zone = ctx.zone_or_system();
    for r in &f.reminders {
        let mut alarm = Component {
            name: "VALARM".to_owned(),
            ..Component::default()
        };
        alarm.properties.push(make_property(
            "ACTION",
            &[],
            if r.alarm { "AUDIO" } else { "DISPLAY" },
        ));
        if !r.alarm {
            alarm
                .properties
                .push(make_property("DESCRIPTION", &[], &escape_text(&f.summary)));
        }
        // An absolute trigger is UTC (RFC 5545): the reminder's wall-clock time in the device's zone.
        let time = r.at.time.unwrap_or(Time::new(9, 0, 0, 0).expect("a time"));
        let Ok(at) = r.at.date.to_datetime(time).to_zoned_datetime(zone.clone()) else {
            continue;
        };
        alarm.properties.push(make_property(
            "TRIGGER",
            &[("VALUE", "DATE-TIME")],
            &format_utc(&at),
        ));
        todo.children.push(alarm);
    }
}

fn apply_to_todo(
    todo: &mut Component,
    f: &TaskFields,
    mask: u32,
    ctx: &TodoContext,
    used_zone: &mut bool,
) {
    let zone = ctx.zone.as_ref();
    if mask & FIELD_SUMMARY != 0 {
        set_text(todo, "SUMMARY", &escape_text(&f.summary));
    }
    if mask & (FIELD_STATUS | FIELD_COMPLETED) != 0 {
        let status = match f.status {
            TaskStatus::Todo | TaskStatus::Deferred => "NEEDS-ACTION",
            TaskStatus::Doing => "IN-PROCESS",
            TaskStatus::Done => "COMPLETED",
            TaskStatus::Cancelled => "CANCELLED",
        };
        set_text(todo, "STATUS", status);
        if f.status == TaskStatus::Done {
            let day = f.completed.unwrap_or_else(|| ctx.now.date());
            set_text(todo, "COMPLETED", &completed_value(day, ctx));
            set_text(todo, "PERCENT-COMPLETE", "100");
        } else {
            remove_property(todo, "COMPLETED");
            if todo
                .property("PERCENT-COMPLETE")
                .is_some_and(|pc| pc.value.trim() == "100")
            {
                remove_property(todo, "PERCENT-COMPLETE");
            }
        }
    }
    if mask & FIELD_DUE != 0 {
        match &f.due {
            Some(due) => set_date(todo, "DUE", due, zone, used_zone),
            None => remove_property(todo, "DUE"),
        }
    }
    if mask & FIELD_START != 0 {
        match &f.start {
            Some(start) => set_date(todo, "DTSTART", start, zone, used_zone),
            None => remove_property(todo, "DTSTART"),
        }
    }
    if mask & FIELD_PRIORITY != 0 {
        match priority_class(f.priority) {
            Priority::High => set_text(todo, "PRIORITY", "1"),
            Priority::Medium => set_text(todo, "PRIORITY", "5"),
            Priority::Low => set_text(todo, "PRIORITY", "9"),
            _ => remove_property(todo, "PRIORITY"),
        }
    }
    if mask & FIELD_RECURRENCE != 0 {
        let rule = if f.recurrence.is_empty() {
            None
        } else {
            parse_recurrence(&f.recurrence)
        };
        match rule {
            Some(rule) => set_text(todo, "RRULE", &ical::format_rrule(&rule)),
            None => remove_property(todo, "RRULE"),
        }
    }
    if mask & FIELD_CATEGORIES != 0 {
        remove_property(todo, "CATEGORIES");
        if !f.categories.is_empty() {
            let parts: Vec<String> = f.categories.iter().map(|c| escape_text(c)).collect();
            todo.properties
                .push(make_property("CATEGORIES", &[], &parts.join(",")));
        }
    }
    if mask & FIELD_DESCRIPTION != 0 {
        if f.description.is_empty() {
            remove_property(todo, "DESCRIPTION");
        } else {
            set_text(todo, "DESCRIPTION", &escape_text(&f.description));
        }
    }
    if mask & FIELD_PARENT != 0 {
        // Only the PARENT relation: CHILD and SIBLING ones stay as the server has them.
        todo.properties.retain(|p| {
            if p.name != "RELATED-TO" {
                return true;
            }
            let kind = trimmed_upper_param(p, "RELTYPE");
            !(kind.is_empty() || kind == "PARENT")
        });
        if !f.parent_uid.is_empty() {
            todo.properties.push(make_property(
                "RELATED-TO",
                &[("RELTYPE", "PARENT")],
                &escape_text(&f.parent_uid),
            ));
        }
    }
    if mask & (FIELD_REMINDERS | FIELD_STATUS) != 0 {
        // A done or cancelled task rings no more (SYNTAX §6): its alarms are not sent.
        let mut ringing = f.clone();
        if f.status == TaskStatus::Done || f.status == TaskStatus::Cancelled {
            ringing.reminders.clear();
        }
        if mask & FIELD_REMINDERS != 0 || ringing.reminders.is_empty() {
            set_alarms(todo, &ringing, ctx);
        }
    }
}

/// `p.param(key).toUpper()` (not trimmed).
fn trimmed_upper_param(p: &Property, key: &str) -> String {
    brulion_util::unicode::to_upper(&p.param(key))
}

pub(crate) fn stamp(todo: &mut Component, ctx: &TodoContext, bump_sequence: bool) {
    let now = format_utc(&ctx.now);
    set_text(todo, "DTSTAMP", &now);
    set_text(todo, "LAST-MODIFIED", &now);
    if bump_sequence {
        let seq = brulion_qt::string_to_i32(todo.text("SEQUENCE").trim()).unwrap_or(0);
        set_text(todo, "SEQUENCE", &(i64::from(seq) + 1).to_string());
    }
}

pub(crate) fn ensure_timezone(calendar: &mut Component, ctx: &TodoContext) {
    if !usable_zone(ctx.zone.as_ref()) {
        return;
    }
    let Some(zone) = ctx.zone.as_ref() else {
        return;
    };
    let id = zone_id(zone).unwrap_or_default();
    if calendar
        .children
        .iter()
        .any(|c| c.name == "VTIMEZONE" && c.text("TZID").trim() == id)
    {
        return;
    }
    if let Some(tz) = vtimezone_for(zone, i32::from(ctx.now.date().year())) {
        calendar.children.insert(0, tz);
    }
}

fn write_component(w: &mut Writer, c: &Component) {
    w.begin(&c.name);
    for p in &c.properties {
        let mut keys: Vec<&String> = p.params.keys().collect();
        keys.sort();
        let params: Vec<(&str, &str)> = keys
            .iter()
            .map(|k| (k.as_str(), p.params[*k].as_str()))
            .collect();
        w.property(&p.name, &p.value, &params);
    }
    for child in &c.children {
        write_component(w, child);
    }
    w.end(&c.name);
}

fn offset_text(seconds: i32) -> String {
    let sign = if seconds < 0 { '-' } else { '+' };
    let a = seconds.abs();
    format!("{sign}{:02}{:02}", a / 3600, (a % 3600) / 60)
}

// ---- TaskFields ------------------------------------------------------------------------------------

impl TaskFields {
    /// The same fields after normalisation (`normalized()` of both compare equal).
    pub fn normalized(&self) -> TaskFields {
        let mut n = self.clone();
        n.summary = simplified(&self.summary);
        if n.status == TaskStatus::Deferred {
            n.status = TaskStatus::Todo;
        }
        n.priority = priority_class(self.priority);
        if n.status != TaskStatus::Done {
            n.completed = None;
        }
        // A done or cancelled task's reminders never ring (SYNTAX §6): they are not compared.
        if n.status == TaskStatus::Done || n.status == TaskStatus::Cancelled {
            n.reminders.clear();
        }
        if !n.recurrence.is_empty() {
            n.recurrence = canonical_recurrence(&n.recurrence);
        }
        n.reminders.sort_by(|a, b| {
            a.at.date
                .cmp(&b.at.date)
                .then_with(|| {
                    a.at.time
                        .unwrap_or(Time::midnight())
                        .cmp(&b.at.time.unwrap_or(Time::midnight()))
                })
                .then_with(|| a.alarm.cmp(&b.alarm))
        });
        n.reminders.dedup();
        let mut cats: Vec<String> = Vec::new();
        for c in &self.categories {
            let key = to_lower(c.trim());
            if !key.is_empty() && !cats.contains(&key) {
                cats.push(key);
            }
        }
        cats.sort_by(|a, b| brulion_util::strings::utf16_cmp(a, b));
        n.categories = cats;
        n.description = normalized_description(&self.description);
        n.parent_uid = self.parent_uid.trim().to_owned();
        n
    }

    pub fn to_json(&self) -> Object {
        let mut o = Object::new();
        o.insert("summary", self.summary.as_str());
        o.insert("status", status_number(self.status));
        if let Some(due) = &self.due {
            o.insert("due", due.to_string());
        }
        if let Some(start) = &self.start {
            o.insert("start", start.to_string());
        }
        if self.priority != Priority::None {
            o.insert("priority", priority_number(self.priority));
        }
        if let Some(completed) = self.completed {
            o.insert("completed", iso_date(completed));
        }
        if !self.recurrence.is_empty() {
            o.insert("recurrence", self.recurrence.as_str());
        }
        if !self.reminders.is_empty() {
            let list: Vec<Value> = self
                .reminders
                .iter()
                .map(|r| {
                    let mut item = Object::new();
                    item.insert("at", r.at.to_string());
                    item.insert("alarm", r.alarm);
                    Value::Object(item)
                })
                .collect();
            o.insert("reminders", Value::Array(list));
        }
        if !self.categories.is_empty() {
            let list: Vec<Value> = self
                .categories
                .iter()
                .map(|c| Value::from(c.as_str()))
                .collect();
            o.insert("categories", Value::Array(list));
        }
        if !self.description.is_empty() {
            o.insert("description", self.description.as_str());
        }
        if !self.parent_uid.is_empty() {
            o.insert("parent", self.parent_uid.as_str());
        }
        o
    }

    pub fn from_json(o: &Object) -> TaskFields {
        let mut f = TaskFields {
            summary: o.value("summary").to_qstring(),
            status: status_of_number(o.value("status").to_int().clamp(0, 4)),
            due: spec_from(&o.value("due").to_qstring()),
            start: spec_from(&o.value("start").to_qstring()),
            priority: priority_of_number(o.value("priority").to_int().clamp(0, 5)),
            ..TaskFields::default()
        };
        f.completed = date_of_iso(&o.value("completed").to_qstring());
        f.recurrence = o.value("recurrence").to_qstring();
        for v in o.value("reminders").to_array() {
            let item = v.to_object();
            if let Some(at) = spec_from(&item.value("at").to_qstring()) {
                f.reminders.push(TaskReminder {
                    at,
                    alarm: item.value("alarm").to_bool(),
                });
            }
        }
        for v in o.value("categories").to_array() {
            f.categories.push(v.to_qstring());
        }
        f.description = o.value("description").to_qstring();
        f.parent_uid = o.value("parent").to_qstring();
        f
    }
}

fn status_number(s: TaskStatus) -> i32 {
    match s {
        TaskStatus::Todo => 0,
        TaskStatus::Doing => 1,
        TaskStatus::Done => 2,
        TaskStatus::Cancelled => 3,
        TaskStatus::Deferred => 4,
    }
}

fn status_of_number(n: i32) -> TaskStatus {
    match n {
        1 => TaskStatus::Doing,
        2 => TaskStatus::Done,
        3 => TaskStatus::Cancelled,
        4 => TaskStatus::Deferred,
        _ => TaskStatus::Todo,
    }
}

fn priority_number(p: Priority) -> i32 {
    match p {
        Priority::None => 0,
        Priority::Lowest => 1,
        Priority::Low => 2,
        Priority::Medium => 3,
        Priority::High => 4,
        Priority::Highest => 5,
    }
}

fn priority_of_number(n: i32) -> Priority {
    match n {
        1 => Priority::Lowest,
        2 => Priority::Low,
        3 => Priority::Medium,
        4 => Priority::High,
        5 => Priority::Highest,
        _ => Priority::None,
    }
}

/// `QDate::fromString(text, Qt::ISODate)` as a jiff date (year 1 or later).
fn date_of_iso(text: &str) -> Option<Date> {
    let (y, m, d) = brulion_qt::date_from_iso(text)?;
    if y < 1 {
        return None;
    }
    Date::new(
        i16::try_from(y).ok()?,
        i8::try_from(m).ok()?,
        i8::try_from(d).ok()?,
    )
    .ok()
}

fn spec_from(text: &str) -> Option<DateSpec> {
    if text.is_empty() {
        return None;
    }
    let head: String = text.chars().take(10).collect();
    let d = date_of_iso(&head)?;
    if text.chars().count() >= 16 {
        let part: String = text.chars().skip(11).take(5).collect();
        if let Some((h, m)) = brulion_qt::time_from_hh_mm(&part)
            && let Ok(t) = Time::new(h as i8, m as i8, 0, 0)
        {
            return Some(DateSpec::new(d, Some(t)));
        }
    }
    Some(DateSpec::day(d))
}

/// Which fields differ (bit set of the `FIELD_…` constants).
pub fn changed_fields(x: &TaskFields, y: &TaskFields) -> u32 {
    let a = x.normalized();
    let b = y.normalized();
    let mut m = 0;
    if a.summary != b.summary {
        m |= FIELD_SUMMARY;
    }
    if a.status != b.status {
        m |= FIELD_STATUS;
    }
    if a.due != b.due {
        m |= FIELD_DUE;
    }
    if a.start != b.start {
        m |= FIELD_START;
    }
    if a.priority != b.priority {
        m |= FIELD_PRIORITY;
    }
    if a.completed != b.completed {
        m |= FIELD_COMPLETED;
    }
    if a.recurrence != b.recurrence {
        m |= FIELD_RECURRENCE;
    }
    if a.reminders != b.reminders {
        m |= FIELD_REMINDERS;
    }
    if a.categories != b.categories {
        m |= FIELD_CATEGORIES;
    }
    if a.description != b.description {
        m |= FIELD_DESCRIPTION;
    }
    if a.parent_uid != b.parent_uid {
        m |= FIELD_PARENT;
    }
    m
}

/// `to` with the fields of `mask` taken from `from`.
pub fn with_fields(to: &TaskFields, from: &TaskFields, mask: u32) -> TaskFields {
    let mut out = to.clone();
    if mask & FIELD_SUMMARY != 0 {
        out.summary = from.summary.clone();
    }
    if mask & FIELD_STATUS != 0 {
        out.status = from.status;
    }
    if mask & FIELD_DUE != 0 {
        out.due = from.due;
    }
    if mask & FIELD_START != 0 {
        out.start = from.start;
    }
    if mask & FIELD_PRIORITY != 0 {
        out.priority = from.priority;
    }
    if mask & (FIELD_COMPLETED | FIELD_STATUS) != 0 {
        out.completed = from.completed;
    }
    if mask & FIELD_RECURRENCE != 0 {
        out.recurrence = from.recurrence.clone();
    }
    if mask & FIELD_REMINDERS != 0 {
        out.reminders = from.reminders.clone();
    }
    if mask & FIELD_CATEGORIES != 0 {
        out.categories = from.categories.clone();
    }
    if mask & FIELD_DESCRIPTION != 0 {
        out.description = from.description.clone();
    }
    if mask & FIELD_PARENT != 0 {
        out.parent_uid = from.parent_uid.clone();
    }
    out
}

// ---- block ids and UIDs ----------------------------------------------------------------------------

/// The block id a line of the task with `uid` carries: the id itself for a task Brulion made
/// ("brulion-<id>"), else "c" and 12 characters of the UID's hash (base 36, FNV-1a).
pub fn block_id_for_uid(uid: &str) -> String {
    if let Some(id) = uid.strip_prefix("brulion-")
        && !id.is_empty()
        && brulion_util::strings::utf16_len(id) <= 64
        && is_valid_block_id(id)
    {
        return id.to_owned();
    }
    let mut h = fnv1a64(uid.as_bytes());
    let mut digits = String::new();
    for _ in 0..12 {
        let d = (h % 36) as u8;
        h /= 36;
        digits.insert(
            0,
            if d < 10 {
                (b'0' + d) as char
            } else {
                (b'a' + d - 10) as char
            },
        );
    }
    format!("c{digits}")
}

/// The UID of a task Brulion makes from a line with block id `id`: "brulion-<id>".
pub fn uid_for_block_id(id: &str) -> String {
    format!("brulion-{id}")
}

/// A new block id for a task line: 12 characters [a-z0-9], random.
pub fn new_task_block_id() -> String {
    crate::ids::random_id(12)
}

const TOKEN_CHARS: [&str; 19] = [
    "📅", "📆", "🗓", "⏳", "⌛", "🛫", "➕", "✅", "❌", "🔁", "⏰", "🔺", "⏫", "🔼", "🔽", "⏬",
    "🆔", "⛔", "🏁",
];

/// Remote text made safe for a task line: one line, no task tokens (📅 ⏳ … would be read as
/// dates), no trailing block id.
pub fn line_safe_text(text: &str) -> String {
    let mut t = simplified(text);
    for c in TOKEN_CHARS {
        t = t.replace(c, "");
    }
    t = simplified(&t);
    if let Some(id) = block_id_at_end(&t) {
        t = t[..id.from].trim().to_owned();
    }
    cut(&t, 2000)
}

/// The fields of a task block (its body as the block document holds it — "[ ] text 📅 … ^id\nmore
/// text" — and its parse).
pub fn fields_from_block(block: &Block, default_reminder_time: Time) -> TaskFields {
    let mut f = TaskFields::default();
    let Some(t) = &block.task else {
        return f;
    };
    let (summary, tags) = split_trailing_tags(&t.text);
    f.summary = summary;
    f.categories = tags;
    f.status = t.status;
    f.due = t.due;
    f.start = t.scheduled.or(t.start);
    f.priority = t.priority;
    f.completed = t.done_date;
    f.recurrence = t.recurrence.clone();
    for r in &block.reminders {
        let mut at = r.at;
        if at.time.is_none() {
            at.time = Some(default_reminder_time);
        }
        f.reminders.push(TaskReminder { at, alarm: r.alarm });
    }
    let text = block.text.as_str();
    if let Some(nl) = text.find('\n') {
        let lines: Vec<String> = text[nl + 1..]
            .split('\n')
            .map(unescape_continuation)
            .collect();
        f.description = normalized_description(&lines.join("\n"));
    }
    f
}

/// The first VTODO of an iCalendar object (`None` none).
pub fn first_todo(roots: &[Component]) -> Option<&Component> {
    for root in roots {
        if root.name != "VCALENDAR" {
            continue;
        }
        let mut found: Option<&Component> = None;
        for c in &root.children {
            if c.name != "VTODO" {
                continue;
            }
            if c.property("RECURRENCE-ID").is_none() {
                return Some(c);
            }
            if found.is_none() {
                found = Some(c);
            }
        }
        if found.is_some() {
            return found;
        }
    }
    None
}

/// The fields of a VTODO; times converted to `zone`'s wall clock (the device's) — TZIDs through
/// `zones` (the resource's VTIMEZONEs) where the system does not know them.
pub fn fields_from_todo(
    c: &Component,
    zones: &ZoneTable,
    zone: &TimeZone,
    default_reminder_time: Time,
) -> TaskFields {
    let mut f = TaskFields {
        summary: line_safe_text(&c.text("SUMMARY")),
        ..TaskFields::default()
    };
    let status = trimmed_upper(&c.text("STATUS"));
    if status == "COMPLETED" || (status.is_empty() && c.property("COMPLETED").is_some()) {
        f.status = TaskStatus::Done;
    } else if status == "IN-PROCESS" {
        f.status = TaskStatus::Doing;
    } else if status == "CANCELLED" {
        f.status = TaskStatus::Cancelled;
    }
    f.due = wall_clock(c, "DUE", zones, zone);
    f.start = wall_clock(c, "DTSTART", zones, zone);
    let priority = brulion_qt::string_to_i32(c.text("PRIORITY").trim()).unwrap_or(0);
    if (1..=4).contains(&priority) {
        f.priority = Priority::High;
    } else if priority == 5 {
        f.priority = Priority::Medium;
    } else if (6..=9).contains(&priority) {
        f.priority = Priority::Low;
    }
    if f.status == TaskStatus::Done
        && let Some(done) = wall_clock(c, "COMPLETED", zones, zone)
    {
        f.completed = Some(done.date);
    }
    if let Some(rrule) = c.property("RRULE") {
        let mut dropped: Vec<String> = Vec::new();
        if let Some(rule) = ical::parse_rrule(&rrule.value, &mut dropped) {
            f.recurrence = format_recurrence(&rule, UiLocale::English);
        }
    }
    for a in c.children_named("VALARM") {
        let action = trimmed_upper(&a.text("ACTION"));
        if !action.is_empty() && action != "DISPLAY" && action != "AUDIO" {
            continue;
        }
        let Some(trigger) = a.property("TRIGGER") else {
            continue;
        };
        let mut at: Option<DateSpec> = None;
        if brulion_qt::eq_ignoring_case(&trigger.param("VALUE"), "DATE-TIME")
            || !trigger.value.trim().contains('P')
        {
            if let Some(v) = parse_date_time(trigger) {
                let t = zones.to_target(&v, zone);
                at = Some(spec_of(t.date, t.time));
            }
        } else if let Some(d) = parse_duration_parts(&trigger.value) {
            let from_end = brulion_qt::eq_ignoring_case(&trigger.param("RELATED"), "END");
            let base = if from_end || f.start.is_none() {
                f.due.or(f.start)
            } else {
                f.start
            };
            if let Some(base) = base {
                let base = DateSpec::new(base.date, Some(base.time.unwrap_or(Time::midnight())));
                at = shifted(&base, &d, zone);
            }
        }
        let Some(mut at) = at else {
            continue;
        };
        if at.time.is_none() {
            at.time = Some(default_reminder_time);
        }
        f.reminders.push(TaskReminder {
            at,
            alarm: action == "AUDIO",
        });
    }
    for p in &c.properties {
        if p.name == "CATEGORIES" {
            for cat in p.value.split(',').filter(|part| !part.is_empty()) {
                let name = unescape_text(cat).trim().to_owned();
                if !name.is_empty()
                    && !f
                        .categories
                        .iter()
                        .any(|existing| brulion_qt::eq_ignoring_case(existing, &name))
                {
                    f.categories.push(name);
                }
            }
        } else if p.name == "RELATED-TO" && f.parent_uid.is_empty() {
            let kind = trimmed_upper_param(p, "RELTYPE");
            if kind.is_empty() || kind == "PARENT" {
                f.parent_uid = unescape_text(&p.value).trim().to_owned();
            }
        }
    }
    f.description = normalized_description(&c.text("DESCRIPTION"));
    f
}

/// The body of a new task line (block document body: checkbox, text, tags, tokens, block id, then
/// the description's lines).
pub fn new_task_body(f: &TaskFields, block_id: &str) -> String {
    let mut line = format!("[{}] {}", status_char(f.status), line_safe_text(&f.summary));
    for cat in &f.categories {
        let tag = tag_for(cat);
        if !tag.is_empty() {
            line.push_str(" #");
            line.push_str(&tag);
        }
    }
    if f.priority != Priority::None {
        line.push(' ');
        line.push_str(priority_emoji(f.priority));
    }
    if !f.recurrence.is_empty() {
        line.push_str(&format!(" {} {}", tokens::RECURRENCE, f.recurrence));
    }
    if let Some(start) = &f.start {
        line.push_str(&format!(" {} {start}", tokens::SCHEDULED));
    }
    if let Some(due) = &f.due {
        line.push_str(&format!(" {} {due}", tokens::DUE));
    }
    if f.status != TaskStatus::Done && f.status != TaskStatus::Cancelled {
        for r in &f.reminders {
            line.push(' ');
            line.push_str(&format_reminder_token(&r.at, r.alarm));
        }
    }
    if f.status == TaskStatus::Done
        && let Some(completed) = f.completed
    {
        line.push_str(&format!(" {} {}", tokens::DONE, iso_date(completed)));
    }
    if !block_id.is_empty() {
        line.push_str(" ^");
        line.push_str(block_id);
    }
    let mut body = line;
    if !f.description.is_empty() {
        for l in f.description.split('\n') {
            body.push('\n');
            body.push_str(&escape_continuation(l));
        }
    }
    body
}

static BOX_MARKER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\[(.)\]").expect("the checkbox pattern is valid"));
static KEYWORD_MARKER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(TODO|DOING|DONE|LATER|NOW|CANCELED|CANCELLED|WAITING)(?-u:\b)")
        .expect("the keyword pattern is valid")
});
static BOX_PREFIX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\[.\][ \t]?").expect("the checkbox prefix pattern is valid"));
static KEYWORD_PREFIX: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:TODO|DOING|DONE|LATER|NOW|CANCELED|CANCELLED|WAITING)(?-u:\b)[ \t]?")
        .expect("the keyword prefix pattern is valid")
});
static DRAWER_LINE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^:[A-Za-z_-]+:$").expect("the drawer pattern is valid"));
static PROPERTY_LINE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(r"^[^ \t\n\x0B\x0C\r:][^:]*::(?:{SP}|$)"))
        .expect("the property pattern is valid")
});
static PLANNING_LINE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(SCHEDULED|DEADLINE):").expect("the planning pattern is valid"));
static ID_LINE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\^[A-Za-z0-9-]+$").expect("the id line pattern is valid"));

/// The status of a body's task marker set to `s`: a checkbox's character, or a Logseq keyword.
fn set_status_marker(body: &str, s: TaskStatus) -> String {
    if BOX_MARKER.is_match(body) {
        // "[" + status + the rest from the closing bracket's position 2 (the character is one
        // UTF-16 unit in the C++; any character here).
        let inner = BOX_MARKER
            .captures(body)
            .and_then(|m| m.get(1))
            .map_or(1, |g| g.end());
        return format!("{}{}{}", &body[..1], status_char(s), &body[inner..]);
    }
    if let Some(m) = KEYWORD_MARKER.captures(body) {
        let old = &m[1];
        let later_workflow = old == "LATER" || old == "NOW";
        let word = match s {
            TaskStatus::Todo => {
                if later_workflow {
                    "LATER"
                } else {
                    "TODO"
                }
            }
            TaskStatus::Doing => {
                if later_workflow {
                    "NOW"
                } else {
                    "DOING"
                }
            }
            TaskStatus::Done => "DONE",
            TaskStatus::Cancelled => "CANCELED",
            TaskStatus::Deferred => "WAITING",
        };
        return format!("{word}{}", &body[old.len()..]);
    }
    body.to_owned()
}

/// [from, to) of the text of the body's first line: after the task marker, up to its first
/// metadata token or block id.
fn text_range(first: &str) -> (usize, usize) {
    let mut from = 0;
    if let Some(m) = BOX_PREFIX.find(first) {
        from = m.end();
    } else if let Some(k) = KEYWORD_PREFIX.find(first) {
        from = k.end();
    }
    let mut to = first.len();
    if let Some(id) = block_id_at_end(first) {
        to = id.from;
    }
    for t in find_tokens(first) {
        if t.from >= from && t.from < to {
            to = t.from;
        }
    }
    while to > from && first[..to].chars().next_back().is_some_and(is_space) {
        to -= first[..to].chars().next_back().map_or(0, char::len_utf8);
    }
    (from, to.max(from))
}

fn is_kept_continuation(line: &str, in_drawer: &mut bool) -> bool {
    let t = line.trim();
    if *in_drawer {
        if brulion_qt::eq_ignoring_case(t, ":END:") {
            *in_drawer = false;
        }
        return true;
    }
    if DRAWER_LINE.is_match(t) {
        *in_drawer = true;
        return true;
    }
    PROPERTY_LINE.is_match(t) || PLANNING_LINE.is_match(t) || ID_LINE.is_match(t)
}

fn remove_all_first_line_tokens(body: &str, kind: TokenKind) -> String {
    let mut body = body.to_owned();
    for _ in 0..64 {
        let Some((from, to)) = find_first_line_token(&body, kind) else {
            break;
        };
        body = replace_token_range(&body, from, to, "");
    }
    body
}

/// `body` with the fields of `mask` set to `fields`' values: the status in the checkbox (or Logseq
/// keyword) with ✅ / ❌ dates, the text and its trailing tags, and each token edited where it is —
/// everything else of the body kept. `today`: the ❌ date of a task cancelled on the server.
pub fn apply_fields_to_body(input: &str, f: &TaskFields, mask: u32, today: Date) -> String {
    let mut body = input.to_owned();
    if mask & FIELD_STATUS != 0 {
        body = set_status_marker(&body, f.status);
        let done = if f.status == TaskStatus::Done {
            format!(
                "{} {}",
                tokens::DONE,
                iso_date(f.completed.unwrap_or(today))
            )
        } else {
            String::new()
        };
        body = set_first_line_token(&body, TokenKind::Done, &done, false);
        if f.status == TaskStatus::Cancelled {
            if find_first_line_token(&body, TokenKind::Cancelled).is_none() {
                body = set_first_line_token(
                    &body,
                    TokenKind::Cancelled,
                    &format!("{} {}", tokens::CANCELLED, iso_date(today)),
                    false,
                );
            }
        } else {
            body = set_first_line_token(&body, TokenKind::Cancelled, "", false);
        }
    } else if mask & FIELD_COMPLETED != 0
        && f.status == TaskStatus::Done
        && let Some(completed) = f.completed
    {
        body = set_first_line_token(
            &body,
            TokenKind::Done,
            &format!("{} {}", tokens::DONE, iso_date(completed)),
            false,
        );
    }
    if mask & (FIELD_SUMMARY | FIELD_CATEGORIES) != 0 {
        let nl = body.find('\n');
        let first = nl.map_or(&body[..], |nl| &body[..nl]).to_owned();
        let (from, to) = text_range(&first);
        let (old_summary, old_tags) = split_trailing_tags(&first[from..to]);
        let mut text = if mask & FIELD_SUMMARY != 0 {
            line_safe_text(&f.summary)
        } else {
            old_summary
        };
        let mut tags = old_tags;
        if mask & FIELD_CATEGORIES != 0 {
            tags.clear();
            for c in &f.categories {
                let tag = tag_for(c);
                if !tag.is_empty() {
                    tags.push(tag);
                }
            }
        }
        for tag in &tags {
            if tag.contains(' ') {
                text.push_str(&format!(" #[[{tag}]]"));
            } else {
                text.push_str(&format!(" #{tag}"));
            }
        }
        let mut rest = first[to..].to_owned();
        if rest.chars().next().is_some_and(|c| !is_space(c)) {
            rest.insert(0, ' ');
        }
        let tail = nl.map_or("", |nl| &body[nl..]);
        body = format!("{}{}{rest}{tail}", &first[..from], text.trim());
    }
    if mask & FIELD_DUE != 0 {
        let token = f
            .due
            .map_or_else(String::new, |due| format!("{} {due}", tokens::DUE));
        body = set_first_line_token(&body, TokenKind::Due, &token, false);
    }
    if mask & FIELD_START != 0 {
        let uses_start = find_first_line_token(&body, TokenKind::Start).is_some()
            && find_first_line_token(&body, TokenKind::Scheduled).is_none();
        let (kind, emoji) = if uses_start {
            (TokenKind::Start, tokens::START)
        } else {
            (TokenKind::Scheduled, tokens::SCHEDULED)
        };
        let token = f
            .start
            .map_or_else(String::new, |start| format!("{emoji} {start}"));
        body = set_first_line_token(&body, kind, &token, false);
    }
    if mask & FIELD_PRIORITY != 0 {
        if f.priority == Priority::None {
            if let Some((from, to)) = find_first_line_token(&body, TokenKind::Priority) {
                body = replace_token_range(&body, from, to, "");
            }
            if let Some((from, to)) = find_first_line_token(&body, TokenKind::LogseqPriority) {
                body = replace_token_range(&body, from, to, "");
            }
        } else if priority_class(block_priority(&body).0) != priority_class(f.priority) {
            body = set_block_priority(&body, f.priority);
        }
    }
    if mask & FIELD_RECURRENCE != 0 {
        body = set_block_recurrence(&body, &f.recurrence);
    }
    if mask & FIELD_REMINDERS != 0 {
        body = remove_all_first_line_tokens(&body, TokenKind::Reminder);
        if f.status != TaskStatus::Done && f.status != TaskStatus::Cancelled {
            for r in &f.reminders {
                body = set_first_line_token(
                    &body,
                    TokenKind::Reminder,
                    &format_reminder_token(&r.at, r.alarm),
                    true,
                );
            }
        }
    }
    if mask & FIELD_DESCRIPTION != 0 {
        let mut lines = body.split('\n');
        let first = lines.next().unwrap_or("").to_owned();
        let mut kept: Vec<String> = Vec::new();
        let mut in_drawer = false;
        for l in lines {
            if is_kept_continuation(l, &mut in_drawer) {
                kept.push(l.to_owned());
            }
        }
        if !f.description.is_empty() {
            for l in f.description.split('\n') {
                kept.push(escape_continuation(l));
            }
        }
        body = first;
        for l in &kept {
            body.push('\n');
            body.push_str(l);
        }
    }
    body
}

/// iCalendar components written back as text (CRLF, folded lines; values as they were read).
pub fn serialize(roots: &[Component]) -> Vec<u8> {
    let mut w = Writer::new();
    for c in roots {
        write_component(&mut w, c);
    }
    w.data().to_vec()
}

/// A new VCALENDAR holding one VTODO with `uid` and `fields`.
pub fn new_todo(uid: &str, fields: &TaskFields, context: &TodoContext) -> Vec<u8> {
    let mut cal = Component {
        name: "VCALENDAR".to_owned(),
        ..Component::default()
    };
    cal.properties.push(make_property("VERSION", &[], "2.0"));
    cal.properties
        .push(make_property("PRODID", &[], &context.prod_id));
    let mut todo = Component {
        name: "VTODO".to_owned(),
        ..Component::default()
    };
    todo.properties
        .push(make_property("UID", &[], &escape_text(uid)));
    todo.properties
        .push(make_property("CREATED", &[], &format_utc(&context.now)));
    let mut used_zone = false;
    apply_to_todo(&mut todo, fields, ALL_FIELDS, context, &mut used_zone);
    stamp(&mut todo, context, false);
    cal.children.push(todo);
    if used_zone {
        ensure_timezone(&mut cal, context);
    }
    serialize(&[cal])
}

/// The server's VCALENDAR `ics` with its VTODO's fields of `mask` set to `fields`; SEQUENCE,
/// DTSTAMP, LAST-MODIFIED updated, every other property and component kept. Empty when `ics` holds
/// no VTODO.
pub fn patch_todo(ics: &[u8], fields: &TaskFields, mask: u32, context: &TodoContext) -> Vec<u8> {
    let mut warnings: Vec<String> = Vec::new();
    let mut roots = ical::parse(ics, &mut warnings);
    for root in &mut roots {
        if root.name != "VCALENDAR" {
            continue;
        }
        let Some(at) = root
            .children
            .iter()
            .position(|c| c.name == "VTODO" && c.property("RECURRENCE-ID").is_none())
        else {
            continue;
        };
        let mut used_zone = false;
        apply_to_todo(
            &mut root.children[at],
            fields,
            mask,
            context,
            &mut used_zone,
        );
        stamp(&mut root.children[at], context, true);
        if used_zone {
            ensure_timezone(root, context);
        }
        return serialize(&roots);
    }
    Vec::new()
}

/// A VTIMEZONE of `zone` for the years around `year` (its rules as RRULEs when its changes follow
/// a weekday-of-month pattern, else the year's changes as dates); `None` for UTC and zones without
/// a name.
pub fn vtimezone_for(zone: &TimeZone, year: i32) -> Option<Component> {
    if !usable_zone(Some(zone)) {
        return None;
    }
    let id = zone_id(zone)?;
    let mut tz = Component {
        name: "VTIMEZONE".to_owned(),
        ..Component::default()
    };
    tz.properties.push(make_property("TZID", &[], &id));
    let utc_start = |y: i32| -> Option<Timestamp> {
        Date::new(i16::try_from(y).ok()?, 1, 1)
            .ok()?
            .to_datetime(Time::midnight())
            .to_zoned_datetime(TimeZone::UTC)
            .ok()
            .map(|z| z.timestamp())
    };
    let from = utc_start(year)?;
    let to = utc_start(year + 1)?;
    let before_from = from.checked_sub(SignedDuration::from_secs(1)).ok()?;
    let list: Vec<_> = zone
        .following(before_from)
        .take_while(|t| t.timestamp() <= to)
        .filter(|t| t.timestamp() >= from)
        .collect();
    if list.is_empty() {
        let offset = zone.to_offset(from).seconds();
        let mut standard = Component {
            name: "STANDARD".to_owned(),
            ..Component::default()
        };
        standard
            .properties
            .push(make_property("DTSTART", &[], "19700101T000000"));
        standard
            .properties
            .push(make_property("TZOFFSETFROM", &[], &offset_text(offset)));
        standard
            .properties
            .push(make_property("TZOFFSETTO", &[], &offset_text(offset)));
        tz.children.push(standard);
        return Some(tz);
    }
    const CODES: [&str; 7] = ["MO", "TU", "WE", "TH", "FR", "SA", "SU"];
    for t in &list {
        let at = t.timestamp();
        let before = zone
            .to_offset(at.checked_sub(SignedDuration::from_secs(1)).ok()?)
            .seconds();
        let after = t.offset().seconds();
        let utc: DateTime = at
            .to_zoned_datetime(TimeZone::UTC)
            .datetime()
            .checked_add(SignedDuration::from_secs(i64::from(before)))
            .ok()?;
        let day = utc.date();
        let mut o = Component {
            name: if t.dst().is_dst() {
                "DAYLIGHT"
            } else {
                "STANDARD"
            }
            .to_owned(),
            ..Component::default()
        };
        o.properties.push(make_property(
            "DTSTART",
            &[],
            &format_local_date_time(day, utc.time()),
        ));
        o.properties
            .push(make_property("TZOFFSETFROM", &[], &offset_text(before)));
        o.properties
            .push(make_property("TZOFFSETTO", &[], &offset_text(after)));
        if !t.abbreviation().is_empty() {
            o.properties
                .push(make_property("TZNAME", &[], &escape_text(t.abbreviation())));
        }
        let nth = (day.day() - 1) / 7 + 1;
        let last = day.day() + 7 > day.days_in_month();
        o.properties.push(make_property(
            "RRULE",
            &[],
            &format!(
                "FREQ=YEARLY;BYMONTH={};BYDAY={}{}",
                day.month(),
                if last {
                    "-1".to_owned()
                } else {
                    nth.to_string()
                },
                CODES[(day.weekday().to_monday_one_offset() - 1) as usize]
            ),
        ));
        tz.children.push(o);
    }
    Some(tz)
}

/// The wall-clock fields of an instance as [`DateTimeValue`] (for tests and callers).
pub(crate) fn naive_of_value(v: &DateTimeValue) -> NaiveDateTime {
    NaiveDateTime {
        date: v.date,
        time: v.time.unwrap_or(Time::midnight()),
    }
}
