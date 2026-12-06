//! iCalendar importer: events (VEVENT) become bullets on the journal page of their date, to-dos
//! (VTODO) become tasks on a page named after the calendar. Times are converted to the vault's
//! wall-clock zone; simple RRULEs become 🔁 rules, VALARMs ⏰ reminders (⏰! for audio alarms)
//! (`import_ics.cpp`).

use std::collections::BTreeMap;

use brulion_dates::{Date, DateSpec, UiLocale, format_recurrence, iso_date};
use brulion_markdown::tokens;
use brulion_qt::{eq_ignoring_case, simplified, string_to_i32};
use brulion_tr::tr;
use brulion_util::paths;
use jiff::civil::Time;
use jiff::tz::TimeZone;
use jiff::{SignedDuration, ZonedDateTime};

use crate::files::InputFile;
use crate::htmlmarkdown::escape_markdown_text;
use crate::htmlutil::{FORMULA_CLOSE, FORMULA_OPEN, escape_text_formulas};
use crate::ical::{self, Component, Duration};
use crate::importer::{ImportOptions, ImportResult, Importer};
use crate::importutil::{ImportContext, normalize_newlines, page_segment, tag_name};

fn is_calendar_file(f: &InputFile) -> bool {
    let ext = paths::extension(&f.path);
    if matches!(ext.as_str(), ".ics" | ".ical" | ".icalendar" | ".ifb") {
        return true;
    }
    let mut data: &[u8] = &f.data;
    if let Some(rest) = data.strip_prefix(b"\xEF\xBB\xBF") {
        data = rest;
    }
    data.trim_ascii().starts_with(b"BEGIN:VCALENDAR")
}

fn hhmm(t: Time) -> String {
    format!("{:02}:{:02}", t.hour(), t.minute())
}

/// `base` moved by `d` in the wall-clock `zone`: days are nominal (the same wall-clock time on
/// another day), seconds exact — RFC 5545 3.3.6. Never computed in the system zone.
fn shifted(base: &DateSpec, d: &Duration, zone: &TimeZone) -> DateSpec {
    let day = base
        .date
        .checked_add(jiff::Span::new().days(d.days))
        .unwrap_or(base.date);
    if base.time.is_none() && d.seconds == 0 {
        return DateSpec::new(day, None);
    }
    let time = base.time.unwrap_or(Time::midnight());
    let moved: Option<ZonedDateTime> = day
        .to_datetime(time)
        .to_zoned_datetime(zone.clone())
        .ok()
        .and_then(|z| z.checked_add(SignedDuration::from_secs(d.seconds)).ok());
    match moved {
        Some(m) => {
            let dt = m.datetime();
            DateSpec::new(dt.date(), Time::new(dt.hour(), dt.minute(), 0, 0).ok())
        }
        None => DateSpec::new(day, base.time),
    }
}

#[derive(Default)]
struct Times {
    start: Option<DateSpec>,
    end: Option<DateSpec>,
}

struct State<'a> {
    ctx: &'a mut ImportContext,
    unknown_zone: bool,
    dropped_recurrence: bool,
    unsupported_recurrence: bool,
}

struct IcsImporter;

impl Importer for IcsImporter {
    fn id(&self) -> &str {
        "ics"
    }
    fn name(&self) -> String {
        "iCalendar".to_owned()
    }
    fn file_types(&self) -> Vec<String> {
        ["*.ics", "*.ical"].map(String::from).to_vec()
    }

    fn detect(&self, files: &[InputFile]) -> i32 {
        // Only calendars: certain. A calendar among notes (an attachment of a vault or an export)
        // loses against the importers of the notes.
        if !files.iter().any(is_calendar_file) {
            return 0;
        }
        if files.iter().all(is_calendar_file) {
            100
        } else {
            15
        }
    }

    fn run(&self, files: &[InputFile], options: &ImportOptions) -> ImportResult {
        let mut ctx = ImportContext::new(options, &self.name());
        for f in files {
            if !is_calendar_file(f) {
                continue;
            }
            let mut warnings = Vec::new();
            let roots = ical::parse(&f.data, &mut warnings);
            for w in &warnings {
                ctx.warn(w);
            }
            for cal in &roots {
                let mut calendar_name = cal.text("X-WR-CALNAME").trim().to_owned();
                if calendar_name.is_empty() {
                    // `section('.', 0, -2)`: everything before the last dot.
                    let base = paths::basename(&f.path);
                    calendar_name = base
                        .rfind('.')
                        .map_or(String::new(), |d| base[..d].to_owned());
                }
                let name = if calendar_name.is_empty() {
                    self.name()
                } else {
                    calendar_name
                };
                import_calendar(cal, &name, &mut ctx);
            }
        }
        ctx.take()
    }
}

fn import_calendar(cal: &Component, calendar_name: &str, ctx: &mut ImportContext) {
    let mut st = State {
        ctx,
        unknown_zone: false,
        dropped_recurrence: false,
        unsupported_recurrence: false,
    };
    let mut tasks: Vec<String> = Vec::new();
    // Events of the same day in time order: date → (sort key, text).
    let mut days: BTreeMap<Date, Vec<(String, String)>> = BTreeMap::new();
    for c in &cal.children {
        if c.name == "VEVENT" {
            if c.property("RECURRENCE-ID").is_some()
                || eq_ignoring_case(c.text("STATUS").trim(), "CANCELLED")
            {
                continue;
            }
            let t = times(c, &mut st);
            let Some(start) = t.start else {
                st.ctx.warn(&tr!(
                    "IoMessages",
                    "Events without a start date were skipped."
                ));
                continue;
            };
            let key = start.time.map(hhmm).unwrap_or_default();
            let text = event_text(c, &t, &mut st);
            days.entry(start.date).or_default().push((key, text));
        } else if c.name == "VTODO" {
            tasks.push(task_text(c, &mut st));
        }
    }
    for (date, mut events) in days {
        events.sort_by(|a, b| a.0.cmp(&b.0));
        let mut journal = String::new();
        for e in &events {
            journal.push_str(&e.1);
            journal.push('\n');
        }
        st.ctx.add_journal(date, &journal);
    }
    if !tasks.is_empty() {
        let path = st.ctx.claim_page(&page_segment(calendar_name));
        st.ctx.add_page(&path, &format!("{}\n", tasks.join("\n")));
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
}

fn wall_clock(c: &Component, property: &str, st: &mut State) -> Option<DateSpec> {
    let p = c.property(property)?;
    let value = ical::parse_date_time(p)?;
    let (spec, unknown) = ical::to_wall_clock(&value, &st.ctx.options().time_zone);
    st.unknown_zone = st.unknown_zone || unknown;
    Some(spec)
}

fn times(c: &Component, st: &mut State) -> Times {
    let mut t = Times {
        start: wall_clock(c, "DTSTART", st),
        end: wall_clock(c, "DTEND", st),
    };
    if t.end.is_none()
        && let Some(start) = &t.start
        && let Some(d) = c.property("DURATION")
        && let Some(duration) = ical::parse_duration_parts(&d.value)
    {
        let mut end = shifted(start, &duration, &st.ctx.options().time_zone);
        if start.time.is_none() {
            end.time = None;
        }
        t.end = Some(end);
    }
    t
}

/// The 🔁 token of the RRULE after a space; "" without a (supported) one.
fn recurrence(c: &Component, st: &mut State) -> String {
    let Some(p) = c.property("RRULE") else {
        return String::new();
    };
    let mut dropped = Vec::new();
    let Some(rule) = ical::parse_rrule(&p.value, &mut dropped) else {
        st.unsupported_recurrence = true;
        return String::new();
    };
    if !dropped.is_empty() {
        st.dropped_recurrence = true;
    }
    format!(
        " {} {}",
        tokens::RECURRENCE,
        format_recurrence(&rule, UiLocale::English)
    )
}

/// The ⏰ tokens of the VALARMs, each after a space (relative triggers count from the start, or the
/// end).
fn alarms(c: &Component, t: &Times, st: &State) -> String {
    let zone = &st.ctx.options().time_zone;
    let mut out: Vec<String> = Vec::new();
    for a in c.children_named("VALARM") {
        let Some(trigger) = a.property("TRIGGER") else {
            continue;
        };
        let mut at: Option<DateSpec> = None;
        if eq_ignoring_case(&trigger.param("VALUE"), "DATE-TIME")
            || !trigger.value.trim().contains('P')
        {
            if let Some(v) = ical::parse_date_time(trigger) {
                at = Some(ical::to_wall_clock(&v, zone).0);
            }
        } else if let Some(duration) = ical::parse_duration_parts(&trigger.value) {
            let from_end = eq_ignoring_case(&trigger.param("RELATED"), "END");
            let base = if from_end && t.end.is_some() {
                &t.end
            } else {
                &t.start
            };
            if let Some(base) = base {
                // Relative to the start of the day for all-day events.
                let from = DateSpec::new(base.date, Some(base.time.unwrap_or(Time::midnight())));
                at = Some(shifted(&from, &duration, zone));
            }
        }
        let Some(mut at) = at else { continue };
        if at.time.is_none() {
            at.time = Some(st.ctx.options().config.default_reminder_time);
        }
        let loud = eq_ignoring_case(a.text("ACTION").trim(), "AUDIO");
        let token = tokens::format_reminder_token(&at, loud);
        if !out.contains(&token) {
            out.push(token);
        }
    }
    if out.is_empty() {
        String::new()
    } else {
        format!(" {}", out.join(" "))
    }
}

/// `line_start`: the text begins the bullet's content, where block syntax ("- ", "# ", "1. ") would
/// be read as a nested list / heading.
fn single_line(text: &str, line_start: bool) -> String {
    escape_markdown_text(&simplified(text), line_start, false)
}

/// Continuation lines: location / url properties and the description.
fn details(c: &Component) -> Vec<String> {
    let mut out = Vec::new();
    let location = simplified(&c.text("LOCATION"));
    if !location.is_empty() {
        out.push(format!("location:: {location}"));
    }
    let url = c.text("URL");
    if !url.trim().is_empty() {
        out.push(format!("url:: {}", url.trim()));
    }
    let description = normalize_newlines(&c.text("DESCRIPTION"));
    if !description.is_empty() {
        for line in description.split('\n') {
            out.push(escape_markdown_text(line.trim(), true, false));
        }
    }
    out
}

/// The item: its first line and the detail lines below it. Dollars of the texts that would pair
/// into a formula across lines ("Bilet $10" / "parking 5$") are escaped. The importer writes no
/// formula: formula marks (htmlutil) in the calendar's texts are removed.
fn with_details(mut first: String, detail_lines: &[String]) -> String {
    for line in detail_lines {
        if line.is_empty() {
            first.push('\n');
        } else {
            first.push_str("\n  ");
            first.push_str(line);
        }
    }
    first.retain(|c| c != FORMULA_OPEN && c != FORMULA_CLOSE);
    escape_text_formulas(&first)
}

fn event_text(c: &Component, t: &Times, st: &mut State) -> String {
    let start = t.start.as_ref().expect("an event with a start");
    let mut summary = single_line(&c.text("SUMMARY"), start.time.is_none());
    if summary.is_empty() {
        summary = tr!("IoMessages", "(no title)");
    }
    let mut line = String::from("- ");
    if let Some(start_time) = start.time {
        line.push_str(&hhmm(start_time));
        if let Some(end) = &t.end
            && let Some(end_time) = end.time
            && end.date == start.date
            && end_time != start_time
        {
            line.push('–');
            line.push_str(&hhmm(end_time));
        }
        line.push(' ');
    }
    line.push_str(&summary);
    // Multi-day events: the last day (DTEND of all-day events is exclusive).
    if let Some(end) = &t.end {
        let last = if end.time.is_some() {
            end.date
        } else {
            end.date.yesterday().unwrap_or(end.date)
        };
        if last > start.date {
            line.push_str(&format!(" (→ {})", iso_date(last)));
        }
    }
    line.push_str(&recurrence(c, st));
    line.push_str(&alarms(c, t, st));
    with_details(line, &details(c))
}

fn task_text(c: &Component, st: &mut State) -> String {
    let status = brulion_util::unicode::to_upper(c.text("STATUS").trim());
    let boxed = match status.as_str() {
        "COMPLETED" => 'x',
        "CANCELLED" => '-',
        "IN-PROCESS" => '/',
        _ => ' ',
    };
    let mut summary = single_line(&c.text("SUMMARY"), false);
    if summary.is_empty() {
        summary = tr!("IoMessages", "(no title)");
    }
    let mut line = format!("- [{boxed}] {summary}");
    for category in c.text("CATEGORIES").split(',').filter(|s| !s.is_empty()) {
        let tag = tag_name(category);
        if !tag.is_empty() {
            line.push_str(&format!(" #{tag}"));
        }
    }
    let priority = string_to_i32(c.text("PRIORITY").trim()).unwrap_or(0);
    if (1..=4).contains(&priority) {
        line.push_str(&format!(" {}", tokens::PRIORITY_HIGH));
    } else if priority == 5 {
        line.push_str(&format!(" {}", tokens::PRIORITY_MEDIUM));
    } else if (6..=9).contains(&priority) {
        line.push_str(&format!(" {}", tokens::PRIORITY_LOW));
    }
    let t = Times {
        start: wall_clock(c, "DTSTART", st),
        end: wall_clock(c, "DUE", st),
    };
    if let Some(start) = &t.start {
        line.push_str(&format!(" {} {start}", tokens::SCHEDULED));
    }
    if let Some(end) = &t.end {
        line.push_str(&format!(" {} {end}", tokens::DUE));
    }
    line.push_str(&recurrence(c, st));
    // Alarms of open tasks; relative ones count from the start, else from the due date.
    if boxed != 'x' && boxed != '-' {
        let alarm_times = Times {
            start: t.start.clone().or_else(|| t.end.clone()),
            end: t.end.clone(),
        };
        line.push_str(&alarms(c, &alarm_times, st));
    }
    if boxed == 'x'
        && let Some(completed) = wall_clock(c, "COMPLETED", st)
    {
        line.push_str(&format!(" {} {}", tokens::DONE, iso_date(completed.date)));
    }
    with_details(line, &details(c))
}

pub fn make_ics_importer() -> Box<dyn Importer> {
    Box::new(IcsImporter)
}
