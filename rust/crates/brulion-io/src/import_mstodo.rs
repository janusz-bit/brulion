//! Microsoft To Do importer: the JSON of Microsoft Graph's To Do API (todoTaskList / todoTask).
//! Accepted shapes (several files at once or a ZIP of them, too):
//!
//! * the bundle Brulion's Graph download writes (mstodo module): `{"brulion": "mstodo-export",
//!   "version": 1, "lists": [{list…, "tasks": [{task…, "checklistItems", "linkedResources",
//!   "attachments"}]}]}`;
//! * Graph Explorer's `GET /me/todo/lists?$expand=tasks`: `{"value": [{list…, "tasks": […]}]}`;
//! * one list's tasks, `GET /me/todo/lists/{id}/tasks`: `{"value": [task…]}` — the page is named
//!   after the file.
//!
//! Every list becomes a page of tasks (Obsidian Tasks syntax, docs/SYNTAX.md §5); Graph's times
//! (dateTimeTimeZone: UTC unless the request asked otherwise, IANA or Windows zone names) are
//! converted to the vault's wall-clock zone, never through the system zone
//! (`import_mstodo.cpp`).

use std::cmp::Ordering;
use std::sync::LazyLock;

use brulion_dates::{
    Date, DateSpec, Freq, MAX_RECURRENCE_INTERVAL, QtLocale, RecurrenceRule, UiLocale,
    format_recurrence, iso_date, normalize_rule,
};
use brulion_markdown::tokens;
use brulion_markdown::{Value, VariantMap};
use brulion_qt::base64::decode_strict;
use brulion_qt::{contains_ignoring_case, eq_ignoring_case, simplified, string_to_i32, to_latin1};
use brulion_qtjson::{Object, Value as Json};
use brulion_qurl::Url;
use brulion_tr::tr;
use brulion_util::paths;
use brulion_util::strings::utf16_len;
use jiff::civil::Time;
use jiff::tz::Offset;
use regex::Regex;

use crate::files::InputFile;
use crate::htmlmarkdown::{escape_markdown_text, html_to_markdown};
use crate::htmlutil::{FORMULA_CLOSE, FORMULA_OPEN, escape_text_formulas};
use crate::ical::{self, DateTimeValue};
use crate::importer::{ImportOptions, ImportResult, Importer};
use crate::importutil::{
    ImportContext, add_title_alias, any_path, attachment_link, extension_for_mime,
    normalize_newlines, note_with_frontmatter, page_segment, tag_name,
};
use crate::iomsg::plural;

const MAX_DETECT_FILES: usize = 40;
/// Larger attachments are left out (Microsoft To Do itself takes at most 25 MB per file).
const MAX_ATTACHMENT_BYTES: i64 = 25 * 1024 * 1024;

/// `\s` of PCRE without Unicode properties.
const WS: &str = r"[ \t\n\x0B\x0C\r]";

fn is_task_object(o: &Object) -> bool {
    o.contains_key("title") && (o.contains_key("status") || o.contains_key("importance"))
}

fn is_list_object(o: &Object) -> bool {
    o.contains_key("displayName")
        && (o.contains_key("tasks") || o.contains_key("wellknownListName"))
}

/// The file is (most likely) To Do's JSON.
fn is_mstodo_json(o: &Object) -> bool {
    if o.value("brulion").to_qstring() == "mstodo-export" {
        return true;
    }
    if contains_ignoring_case(&o.value("@odata.context").to_qstring(), "/todo/lists") {
        return true;
    }
    let Some(first) = o.value("value").items().first() else {
        return false;
    };
    let first = first.to_object();
    is_task_object(&first) || is_list_object(&first)
}

/// A dateTimeTimeZone (or a plain ISO date-time) as written: date, time and zone.
#[derive(Default)]
struct GraphTime {
    value: Option<DateTimeValue>,
    /// There was a value, but it is no date.
    malformed: bool,
}

fn is_utc_name(zone: &str) -> bool {
    let z = brulion_util::unicode::to_lower(zone.trim());
    z.is_empty()
        || matches!(
            z.as_str(),
            "utc" | "z" | "gmt" | "etc/utc" | "etc/gmt" | "coordinated universal time"
        )
        || z.ends_with("/utc")
}

fn int_of(s: &str) -> i32 {
    string_to_i32(s).unwrap_or(0)
}

/// "2026-10-27T22:00:00.0000000" in `zone` ("UTC", "Europe/Warsaw", "Central European Standard
/// Time"), "2026-10-20T08:12:33.123Z", "2026-10-27". An empty zone is Graph's default, UTC.
/// Graph's "no date" (year 1) counts as missing.
fn parse_graph_time(text: &str, zone: &str) -> GraphTime {
    static RE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(&format!(
            r"^([0-9]{{4}})-([0-9]{{2}})-([0-9]{{2}})(?:[T ]([0-9]{{2}}):([0-9]{{2}})(?::([0-9]{{2}})(?:[.,][0-9]+)?)?)?{WS}*(Z|[+-][0-9]{{2}}:?[0-9]{{2}})?$"
        ))
        .expect("valid pattern")
    });
    let t = text.trim();
    if t.is_empty() {
        return GraphTime::default();
    }
    let malformed = || GraphTime {
        value: None,
        malformed: true,
    };
    let Some(m) = RE.captures(t) else {
        return malformed();
    };
    let Some(date) = i16::try_from(int_of(&m[1]))
        .ok()
        .zip(i8::try_from(int_of(&m[2])).ok())
        .zip(i8::try_from(int_of(&m[3])).ok())
        .and_then(|((y, mo), d)| Date::new(y, mo, d).ok())
    else {
        return malformed();
    };
    if date.year() < 1900 {
        return GraphTime::default();
    }
    let mut v = DateTimeValue {
        date,
        time: None,
        utc: false,
        tzid: String::new(),
    };
    if m.get(4).is_some_and(|g| !g.as_str().is_empty()) {
        let Some(time) = i8::try_from(int_of(&m[4]))
            .ok()
            .zip(i8::try_from(int_of(&m[5])).ok())
            .and_then(|(h, mi)| Time::new(h, mi, 0, 0).ok())
        else {
            return malformed();
        };
        v.time = Some(time);
    }
    let offset = m.get(7).map_or("", |g| g.as_str());
    if !offset.is_empty() && offset != "Z" {
        // An explicit offset ("+02:00", "-0530"): the instant in UTC. One beyond ±16 hours has no
        // zone (an invalid date-time): malformed.
        let digits: Vec<char> = offset.chars().skip(1).collect();
        let hh: String = digits.iter().take(2).collect();
        let mm: String = digits.iter().rev().take(2).rev().collect();
        let seconds = (int_of(&hh) * 60 + int_of(&mm)) * 60;
        let signed = if offset.starts_with('-') {
            -seconds
        } else {
            seconds
        };
        if signed.abs() > 16 * 3600 {
            return malformed();
        }
        let local = v.date.to_datetime(v.time.unwrap_or(Time::midnight()));
        let at = Offset::from_seconds(signed)
            .ok()
            .and_then(|o| o.to_timestamp(local).ok());
        let Some(at) = at else {
            return malformed();
        };
        let utc = Offset::UTC.to_datetime(at);
        v.date = utc.date();
        v.time = Time::new(utc.hour(), utc.minute(), 0, 0).ok();
        v.utc = true;
    } else if offset == "Z" || is_utc_name(zone) {
        v.utc = true;
    } else {
        v.tzid = zone.trim().to_owned();
    }
    GraphTime {
        value: Some(v),
        malformed: false,
    }
}

/// A text of the export without the private-use formula marks of `escape_text_formulas`
/// (htmlutil): only an importer's own formulas may use them, and in the text they would shield its
/// dollars.
fn without_formula_marks(text: &str) -> String {
    text.chars()
        .filter(|&c| c != FORMULA_OPEN && c != FORMULA_CLOSE)
        .collect()
}

/// A web address as a Markdown link destination: what would end it (spaces, parentheses, angle
/// brackets, control characters) percent-encoded; escapes already in the address stay as they are.
fn link_destination(url: &str) -> String {
    let mut out = String::new();
    for c in url.chars() {
        let u = c as u32;
        if u <= 0x20 || matches!(c, '(' | ')' | '<' | '>') || u == 0x7f {
            out.push_str(&format!("%{u:02X}"));
        } else {
            out.push(c);
        }
    }
    out
}

/// Convert recurrence patterns (recurrencePattern + recurrenceRange) to a rule.
#[derive(Default)]
struct RuleResult {
    rule: Option<RecurrenceRule>,
    unsupported: bool,
    simplified: bool,
}

fn weekday_number(name: &str) -> Option<i64> {
    const NAMES: [&str; 7] = [
        "monday",
        "tuesday",
        "wednesday",
        "thursday",
        "friday",
        "saturday",
        "sunday",
    ];
    let lowered = brulion_util::unicode::to_lower(name.trim());
    NAMES
        .iter()
        .position(|n| *n == lowered)
        .map(|i| i as i64 + 1)
}

fn recurrence_rule(recurrence: &Object) -> RuleResult {
    let mut out = RuleResult::default();
    let pattern = recurrence.value("pattern").to_object();
    let kind = brulion_util::unicode::to_lower(pattern.value("type").to_qstring().trim());
    if kind.is_empty() {
        return out;
    }
    let mut rule = RecurrenceRule {
        interval: i64::from(pattern.value("interval").to_int_or(1))
            .clamp(1, MAX_RECURRENCE_INTERVAL),
        ..RecurrenceRule::default()
    };
    match kind.as_str() {
        "daily" => rule.freq = Freq::Day,
        "weekly" => {
            rule.freq = Freq::Week;
            for d in pattern.value("daysOfWeek").items() {
                if let Some(n) = weekday_number(&d.to_qstring())
                    && !rule.weekdays.contains(&n)
                {
                    rule.weekdays.push(n);
                }
            }
            rule.weekdays.sort_unstable();
            if rule.interval == 1 && rule.weekdays == [1, 2, 3, 4, 5] {
                // To Do's "Weekdays".
                rule.freq = Freq::Day;
                rule.weekdays.clear();
                rule.weekdays_only = true;
            }
        }
        "absolutemonthly" => {
            rule.freq = Freq::Month;
            let day = pattern.value("dayOfMonth").to_int();
            if (1..=31).contains(&day) {
                rule.month_day = Some(i64::from(day));
            }
        }
        // On the due date's month and day.
        "absoluteyearly" => rule.freq = Freq::Year,
        _ => {
            // relativeMonthly / relativeYearly ("the second Tuesday") and anything newer.
            out.unsupported = true;
            return out;
        }
    }
    let range =
        brulion_util::unicode::to_lower(recurrence.value("range").get("type").to_qstring().trim());
    if range == "enddate" || range == "numbered" {
        out.simplified = true;
    }
    out.rule = Some(normalize_rule(&rule));
    out
}

/// Where a list comes from: the warnings' advice differs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Shape {
    /// Brulion's own download (sign-in).
    Bundle,
    /// Graph Explorer's lists?$expand=tasks.
    #[default]
    Explorer,
    /// One list's tasks.
    Tasks,
}

/// A list of an input file: its name and tasks.
#[derive(Default)]
struct SourceList {
    name: String,
    tasks: Vec<Json>,
    shape: Shape,
    incomplete: bool,
}

/// What the import notices (the warnings at its end).
struct State<'a> {
    ctx: &'a mut ImportContext,
    /// Inputs that hold only part of a list, by [`Shape`].
    incomplete: [bool; 3],
    /// Of the list being imported.
    shape: Shape,
    attachments_missing: bool,
    attachments_too_large: bool,
    attachments_unreadable: bool,
    malformed_date: bool,
    unknown_zone: bool,
    dropped_recurrence: bool,
    unsupported_recurrence: bool,
}

/// What `QString::section('.', 0, -2)` gives: everything before the last dot, "" without one.
fn before_last_dot(s: &str) -> &str {
    s.rfind('.').map_or("", |d| &s[..d])
}

fn lists_of(o: &Object, path: &str) -> Vec<SourceList> {
    let mut out: Vec<SourceList> = Vec::new();
    let add_lists = |out: &mut Vec<SourceList>, array: &[Json], shape: Shape| {
        for v in array {
            let Some(list) = v.as_object() else {
                continue;
            };
            out.push(SourceList {
                name: simplified(&list.value("displayName").to_qstring()),
                tasks: list.value("tasks").to_array(),
                shape,
                incomplete: list.contains_key("tasks@odata.nextLink"),
            });
        }
    };
    let lists = o.value("lists");
    if lists.is_array() {
        add_lists(&mut out, lists.items(), Shape::Bundle);
        return out;
    }
    let paged_top = o.contains_key("@odata.nextLink");
    let value = o.value("value").to_array();
    let tasks = contains_ignoring_case(&o.value("@odata.context").to_qstring(), "/tasks")
        || value
            .first()
            .is_some_and(|v| is_task_object(&v.to_object()));
    if tasks {
        // One list's tasks: the page is named after the file.
        out.push(SourceList {
            name: simplified(before_last_dot(paths::basename(path))),
            tasks: value,
            shape: Shape::Tasks,
            incomplete: paged_top,
        });
        return out;
    }
    add_lists(&mut out, &value, Shape::Explorer);
    if paged_top && let Some(last) = out.last_mut() {
        last.incomplete = true;
    }
    out
}

struct MsTodoImporter;

impl Importer for MsTodoImporter {
    fn id(&self) -> &str {
        "mstodo"
    }
    fn name(&self) -> String {
        "Microsoft To Do".to_owned()
    }
    fn file_types(&self) -> Vec<String> {
        ["*.json", "*.zip"].map(String::from).to_vec()
    }

    fn detect(&self, files: &[InputFile]) -> i32 {
        let mut checked = 0;
        for f in files {
            if paths::extension(&f.path) != ".json" {
                continue;
            }
            let object = brulion_qtjson::parse(&f.data)
                .map(|d| d.to_object())
                .unwrap_or_default();
            if is_mstodo_json(&object) {
                // Among notes (a vault with a stray export) the notes' importer wins.
                let notes = any_path(files, &|p| {
                    let ext = paths::extension(p);
                    paths::is_markdown(p)
                        || matches!(ext.as_str(), ".txt" | ".html" | ".htm" | ".enex")
                });
                return if notes { 15 } else { 95 };
            }
            checked += 1;
            if checked >= MAX_DETECT_FILES {
                break;
            }
        }
        0
    }

    fn run(&self, files: &[InputFile], options: &ImportOptions) -> ImportResult {
        let mut ctx = ImportContext::new(options, &self.name());
        let mut st = State {
            ctx: &mut ctx,
            incomplete: [false; 3],
            shape: Shape::Explorer,
            attachments_missing: false,
            attachments_too_large: false,
            attachments_unreadable: false,
            malformed_date: false,
            unknown_zone: false,
            dropped_recurrence: false,
            unsupported_recurrence: false,
        };
        let mut empty_lists: i64 = 0;
        for f in files {
            if paths::extension(&f.path) != ".json" {
                continue;
            }
            let Ok(doc) = brulion_qtjson::parse(&f.data) else {
                st.ctx.warn(&tr!(
                    "IoMessages",
                    "“%1” is not valid JSON and was skipped.",
                    f.path
                ));
                continue;
            };
            let o = doc.to_object();
            if !is_mstodo_json(&o) && !o.value("lists").is_array() {
                st.ctx.warn(&tr!(
                    "IoMessages",
                    "“%1” is not a Microsoft To Do export and was skipped.",
                    f.path
                ));
                continue;
            }
            for list in lists_of(&o, &f.path) {
                if list.incomplete {
                    st.incomplete[list.shape as usize] = true;
                }
                st.shape = list.shape;
                // A list cut off before its first task is no empty list: "incomplete" covers it.
                if !import_list(&list, &mut st, &self.name()) && !list.incomplete {
                    empty_lists += 1;
                }
            }
        }
        if empty_lists > 0 {
            st.ctx
                .warn(&plural("%n empty list(s) were skipped.", empty_lists));
        }
        if st.incomplete[Shape::Bundle as usize] {
            st.ctx.warn(&tr!(
                "IoMessages",
                "The download is incomplete: Microsoft To Do has more tasks than Brulion downloaded."
            ));
        }
        if st.incomplete[Shape::Explorer as usize] {
            st.ctx.warn(&tr!(
                "IoMessages",
                "The export is incomplete: Microsoft To Do sent more tasks than the file holds. Use “Sign in to Microsoft”, or export each list separately."
            ));
        }
        if st.incomplete[Shape::Tasks as usize] {
            st.ctx.warn(&tr!(
                "IoMessages",
                "The file holds only the first tasks of the list: Microsoft Graph sends long lists in parts. Use “Sign in to Microsoft” to import all of them."
            ));
        }
        if st.attachments_missing {
            st.ctx.warn(&tr!(
                "IoMessages",
                "Some tasks have attachments that are not in this file; sign in to Microsoft to import them."
            ));
        }
        if st.attachments_too_large {
            st.ctx.warn(&tr!(
                "IoMessages",
                "Attachments larger than 25 MB were left out."
            ));
        }
        if st.attachments_unreadable {
            st.ctx.warn(&tr!(
                "IoMessages",
                "Some attachments could not be read and were left out."
            ));
        }
        if st.malformed_date {
            st.ctx.warn(&tr!(
                "IoMessages",
                "Some dates could not be read and were left out."
            ));
        }
        if st.unknown_zone {
            st.ctx.warn(&tr!(
                "IoMessages",
                "Some time zones of the calendar are unknown; their times were kept as written."
            ));
        }
        if st.dropped_recurrence {
            st.ctx.warn(&tr!(
                "IoMessages",
                "Some recurrence rules have an end (COUNT/UNTIL) or details that are not supported; they were simplified."
            ));
        }
        if st.unsupported_recurrence {
            st.ctx.warn(&tr!(
                "IoMessages",
                "Some recurrence rules are not supported; only the first occurrence was imported."
            ));
        }
        ctx.take()
    }
}

struct Item {
    text: String,
    done: bool,
    /// The completion as written (UTC).
    completed: Option<(Date, Time)>,
}

/// `a` before `b` in the list: open tasks in the list's order, then the completed ones, the most
/// recent first.
fn item_before(a: &Item, b: &Item) -> bool {
    if a.done != b.done {
        return !a.done;
    }
    if !a.done {
        return false;
    }
    if a.completed.is_some() != b.completed.is_some() {
        return a.completed.is_some();
    }
    a.completed > b.completed
}

/// Adds the list's page; false when the list has no tasks.
fn import_list(list: &SourceList, st: &mut State, importer_name: &str) -> bool {
    let mut items: Vec<Item> = Vec::new();
    for v in &list.tasks {
        let Some(task) = v.as_object() else {
            continue;
        };
        let done = task.value("status").to_qstring() == "completed";
        let mut completed = None;
        if done {
            let c = task.value("completedDateTime");
            let t = parse_graph_time(
                &c.get("dateTime").to_qstring(),
                &c.get("timeZone").to_qstring(),
            );
            if let Some(value) = t.value {
                completed = Some((value.date, value.time.unwrap_or(Time::midnight())));
            }
        }
        let text = task_text(task, st);
        items.push(Item {
            text,
            done,
            completed,
        });
    }
    if items.is_empty() {
        return false;
    }
    // Open tasks in the list's order, then the completed ones, the most recent first.
    items.sort_by(|a, b| {
        if item_before(a, b) {
            Ordering::Less
        } else if item_before(b, a) {
            Ordering::Greater
        } else {
            Ordering::Equal
        }
    });
    let texts: Vec<&str> = items.iter().map(|i| i.text.as_str()).collect();
    let name = if list.name.is_empty() {
        importer_name.to_owned()
    } else {
        list.name.clone()
    };
    let mut fm = VariantMap::new();
    fm.insert("source".to_owned(), Value::String(importer_name.to_owned()));
    add_title_alias(&mut fm, &name);
    let path = st.ctx.claim_page(&page_segment(&name));
    st.ctx.add_page(
        &path,
        &note_with_frontmatter(
            &fm,
            &["aliases".to_owned(), "source".to_owned()],
            &format!("{}\n", texts.join("\n")),
        ),
    );
    true
}

/// Wall-clock date-time of a dateTimeTimeZone (or an ISO string) in the vault's zone. `date_only`:
/// a field To Do keeps as a day (due, start).
fn wall_clock_of(v: &Json, st: &mut State, date_only: bool) -> Option<DateSpec> {
    let mut t = GraphTime::default();
    match v {
        Json::Object(o) => {
            t = parse_graph_time(
                &o.value("dateTime").to_qstring(),
                &o.value("timeZone").to_qstring(),
            );
        }
        Json::String(s) => t = parse_graph_time(s.as_str(), ""),
        Json::Undefined | Json::Null => {}
        _ => t.malformed = true,
    }
    st.malformed_date = st.malformed_date || t.malformed;
    let value = t.value?;
    let (mut spec, unknown) = ical::to_wall_clock(&value, &st.ctx.options().time_zone);
    st.unknown_zone = st.unknown_zone || unknown;
    // A date-only field (due, start) saved as midnight UTC — To Do does so for dates without a
    // zone — names that day, whatever the vault's zone; midnight in the user's zone sent as UTC
    // ("2026-10-26T22:00:00" for 27 October in Warsaw) is converted to that day.
    if date_only
        && spec.time.is_some_and(|t| t != Time::midnight())
        && value.time == Some(Time::midnight())
    {
        spec.date = value.date;
    }
    Some(spec)
}

/// A text on one line of the item (line breaks and runs of spaces as one space), escaped.
fn single_line(text: &str) -> String {
    escape_markdown_text(&simplified(&without_formula_marks(text)), false, false)
}

fn task_text(task: &Object, st: &mut State) -> String {
    let status = task.value("status").to_qstring();
    let done = status == "completed";
    let boxed = if done {
        'x'
    } else if status == "inProgress" {
        '/'
    } else if status == "waitingOnOthers" || status == "deferred" {
        '>'
    } else {
        ' '
    };
    let mut title = single_line(&task.value("title").to_qstring());
    if title.is_empty() {
        title = tr!("IoMessages", "(no title)");
    }
    let mut line = format!("- [{boxed}] {title}");
    for c in task.value("categories").items() {
        let tag = tag_name(&c.to_qstring());
        if !tag.is_empty() {
            line.push_str(&format!(" #{tag}"));
        }
    }
    let importance = task.value("importance").to_qstring();
    if importance == "high" {
        line.push_str(&format!(" {}", tokens::PRIORITY_HIGH));
    } else if importance == "low" {
        line.push_str(&format!(" {}", tokens::PRIORITY_LOW));
    }

    let add_date = |line: &mut String, token: &str, day: &Option<DateSpec>| {
        if let Some(day) = day {
            line.push_str(&format!(" {token} {}", iso_date(day.date)));
        }
    };
    let created = wall_clock_of(task.value("createdDateTime"), st, false);
    add_date(&mut line, tokens::CREATED, &created);
    let start = wall_clock_of(task.value("startDateTime"), st, true);
    add_date(&mut line, tokens::START, &start);
    let mut due = wall_clock_of(task.value("dueDateTime"), st, true);
    let recurrence = task.value("recurrence").to_object();
    if due.is_none() && !recurrence.is_empty() {
        // A series without a due date: its first day.
        let first = brulion_dates::qt_format::parse_date(
            &recurrence.value("range").get("startDate").to_qstring(),
            "yyyy-MM-dd",
            QtLocale::C,
            1900,
        )
        .filter(|d| d.year() >= 1900);
        if let Some(first) = first {
            due = Some(DateSpec::new(first, None));
        }
    }
    add_date(&mut line, tokens::DUE, &due);
    if !recurrence.is_empty() {
        let r = recurrence_rule(&recurrence);
        st.unsupported_recurrence = st.unsupported_recurrence || r.unsupported;
        st.dropped_recurrence = st.dropped_recurrence || r.simplified;
        if let Some(rule) = &r.rule {
            line.push_str(&format!(
                " {} {}",
                tokens::RECURRENCE,
                format_recurrence(rule, UiLocale::English)
            ));
        }
    }
    if !done && task.value("isReminderOn").to_bool() {
        let at = wall_clock_of(task.value("reminderDateTime"), st, false);
        if let Some(at) = at
            && at.time.is_some()
        {
            line.push_str(&format!(" {}", tokens::format_reminder_token(&at, false)));
        }
    }
    // To Do keeps the day of the completion, mostly as midnight UTC (that day, as for due dates);
    // an exact instant is converted to its day in the vault's zone.
    if done {
        let completed = wall_clock_of(task.value("completedDateTime"), st, true);
        add_date(&mut line, tokens::DONE, &completed);
    }
    let lines = details(task, done, st);
    with_details(line, &lines)
}

/// Lines under the task: its note, then steps, links and attachments as sub-items. Steps left
/// unchecked in a completed task are closed as cancelled (`[-]`), not left open.
fn details(task: &Object, done: bool, st: &mut State) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let body = task.value("body").to_object();
    let content = without_formula_marks(&body.value("content").to_qstring());
    if !content.trim().is_empty() {
        if eq_ignoring_case(&body.value("contentType").to_qstring(), "html") {
            let markdown = html_to_markdown(&content, &Default::default()).markdown;
            for l in normalize_newlines(&markdown).split('\n') {
                out.push(if l.trim().is_empty() {
                    String::new()
                } else {
                    l.to_owned()
                });
            }
        } else {
            for l in normalize_newlines(&content).split('\n') {
                out.push(if l.trim().is_empty() {
                    String::new()
                } else {
                    escape_markdown_text(l.trim(), true, false)
                });
            }
        }
        while out.first().is_some_and(String::is_empty) {
            out.remove(0);
        }
    }
    for step in task.value("checklistItems").items() {
        let text = single_line(&step.get("displayName").to_qstring());
        if text.is_empty() {
            continue;
        }
        let boxed = if step.get("isChecked").to_bool() {
            "- [x] "
        } else if done {
            "- [-] "
        } else {
            "- [ ] "
        };
        out.push(format!("{boxed}{text}"));
    }
    for link in task.value("linkedResources").items() {
        let url = without_formula_marks(&link.get("webUrl").to_qstring())
            .trim()
            .to_owned();
        let label = simplified(&without_formula_marks(
            &link.get("displayName").to_qstring(),
        ));
        let scheme = Url::new(&url).scheme().to_lowercase();
        if url.is_empty() || (scheme != "http" && scheme != "https" && scheme != "mailto") {
            // Without a usable address only its name is kept (never a link to another scheme).
            if !label.is_empty() {
                out.push(format!("- {}", single_line(&label)));
            }
            continue;
        }
        if label.is_empty() || label == url {
            out.push(format!("- <{}>", link_destination(&url)));
        } else {
            out.push(format!(
                "- [{}]({})",
                escape_markdown_text(&label, false, true),
                link_destination(&url)
            ));
        }
    }
    out.extend(attachment_items(task, st));
    out
}

/// The task's attachments as sub-items (only Brulion's download holds their content).
fn attachment_items(task: &Object, st: &mut State) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let attachments = task.value("attachments");
    if !attachments.is_array() {
        // (The download says itself which attachments it could not get.)
        if task.value("hasAttachments").to_bool() && st.shape != Shape::Bundle {
            st.attachments_missing = true;
        }
        return out;
    }
    for v in attachments.items() {
        let a = v.to_object();
        if !a.contains_key("contentBytes") {
            st.attachments_missing = st.attachments_missing || st.shape != Shape::Bundle;
            continue;
        }
        let base64 = a.value("contentBytes").to_qstring();
        if utf16_len(&base64) as i64 > MAX_ATTACHMENT_BYTES / 3 * 4 + 4
            || a.value("size").to_double() > MAX_ATTACHMENT_BYTES as f64
        {
            st.attachments_too_large = true;
            continue;
        }
        let decoded = decode_strict(&to_latin1(&base64));
        let Some(decoded) = decoded.filter(|_| !base64.is_empty()) else {
            st.attachments_unreadable = true;
            continue;
        };
        let mut file_name = paths::basename(a.value("name").to_qstring().trim()).to_owned();
        if file_name.is_empty() {
            file_name = format!(
                "attachment{}",
                extension_for_mime(&a.value("contentType").to_qstring())
            );
        }
        let stored = st.ctx.add_attachment(&file_name, &decoded);
        out.push(format!("- {}", attachment_link(&stored, "")));
    }
    out
}

/// The item: its first line and the indented lines below it; dollars that would pair into a
/// formula across them are escaped.
fn with_details(mut first: String, detail_lines: &[String]) -> String {
    for line in detail_lines {
        if line.is_empty() {
            first.push('\n');
        } else {
            first.push_str("\n  ");
            first.push_str(line);
        }
    }
    escape_text_formulas(&first)
}

pub fn make_mstodo_importer() -> Box<dyn Importer> {
    Box::new(MsTodoImporter)
}
