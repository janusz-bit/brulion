//! Data exporters (`export_data.cpp`): JSON (`brulion-export` v1, docs/CLI.md), iCalendar (tasks,
//! reminders, scheduled days), OPML (the block outline) and a CSV of tasks.

use std::collections::HashMap;
use std::sync::LazyLock;

use brulion_dates::{Date, DateSpec, TimeZone, clock_time, iso_date, parse_recurrence};
use brulion_markdown::tasks::match_task_marker;
use brulion_markdown::{
    Block, BlockKind, Link, LinkKind, ParsedNote, Priority, TaskStatus, Value, block_id_at_end,
    match_property_line, note_mode_name,
};
use brulion_notebook::json::{block_kind_name, link_kind_name, priority_name_of, task_status_name};
use brulion_qtjson::{JsonFormat, Object, Value as Json, qt_double, to_json};
use brulion_qxml::Writer as XmlWriter;
use brulion_text::{fnv1a64_hex, split_lines};
use brulion_tr::tr;
use brulion_util::paths;
use brulion_util::unicode::is_space;
use brulion_vault::config::VaultConfig;
use jiff::civil::DateTime;
use regex::Regex;

use crate::csv::{csv_row, csv_safe_text};
use crate::exporter::{ExportInput, ExportResult, ExportedFile, Exporter};
use crate::exportutil::{ExportVault, VaultNote, mime_for_path, ordered_notes};
use crate::ical::{self, Writer as IcalWriter};
use crate::rendercommon::{MAX_LIST_LEVELS, listed_items};

fn spec(s: &Option<DateSpec>) -> String {
    s.map_or_else(String::new, |s| s.to_string())
}

fn date(d: Option<Date>) -> String {
    d.map_or_else(String::new, iso_date)
}

fn insert_if(o: &mut Object, key: &str, value: String) {
    if !value.is_empty() {
        o.insert(key, value);
    }
}

fn strings(items: &[String]) -> Json {
    Json::Array(items.iter().map(|s| Json::from(s.as_str())).collect())
}

/// `QJsonValue::fromVariant` of a frontmatter value.
fn value_to_json(v: &Value) -> Json {
    match v {
        Value::Null => Json::Null,
        Value::Bool(b) => Json::Bool(*b),
        Value::Int(n) => Json::Integer(*n),
        Value::Double(d) => qt_double(*d),
        Value::String(s) => Json::from(s.as_str()),
        Value::StringList(list) => strings(list),
        Value::List(list) => Json::Array(list.iter().map(value_to_json).collect()),
        Value::Map(map) => {
            let mut o = Object::new();
            for (k, item) in map {
                o.insert(k.as_str(), value_to_json(item));
            }
            Json::Object(o)
        }
        other => {
            let text = other.to_qstring();
            if text.is_empty() {
                Json::Null
            } else {
                Json::from(text)
            }
        }
    }
}

// --- JSON ---------------------------------------------------------------------------------------

/// The "json" exporter (`brulion-export` v1).
#[derive(Debug, Clone, Copy, Default)]
pub struct JsonExporter;

fn config_json(c: &VaultConfig) -> Object {
    let mut o = Object::new();
    o.insert("journalsFolder", c.journals_folder.as_str());
    o.insert("journalFileFormat", c.journal_file_format.as_str());
    o.insert("newPagesFolder", c.new_pages_folder.as_str());
    o.insert("attachmentsFolder", c.attachments_folder.as_str());
    o.insert("templatesFolder", c.templates_folder.as_str());
    o.insert("journalTemplate", c.journal_template.as_str());
    o.insert("defaultReminderTime", clock_time(c.default_reminder_time));
    o.insert("weekStartsOn", i64::from(c.week_starts_on));
    o.insert("journalMode", note_mode_name(c.journal_mode));
    o.insert("pageMode", note_mode_name(c.page_mode));
    o.insert("weeklyFolder", c.weekly_folder.as_str());
    o.insert("weeklyFileFormat", c.weekly_file_format.as_str());
    o.insert("weeklyTemplate", c.weekly_template.as_str());
    o.insert("monthlyFolder", c.monthly_folder.as_str());
    o.insert("monthlyFileFormat", c.monthly_file_format.as_str());
    o.insert("monthlyTemplate", c.monthly_template.as_str());
    o
}

fn link_json(vault: &ExportVault, n: &VaultNote, l: &Link) -> Json {
    let mut lo = Object::new();
    lo.insert("kind", link_kind_name(l.kind));
    lo.insert("target", l.target.as_str());
    insert_if(&mut lo, "heading", l.heading.clone());
    insert_if(&mut lo, "blockId", l.block_id.clone());
    insert_if(&mut lo, "display", l.display.clone());
    lo.insert("line", l.line as i64);
    if l.kind == LinkKind::BlockRef || l.kind == LinkKind::BlockEmbed {
        if let Some((path, _)) = vault.block(&l.target) {
            lo.insert("resolved", path);
        }
    } else if l.kind != LinkKind::Url
        && let Some(r) = vault.resolve(&l.target, &n.path)
    {
        lo.insert("resolved", r);
    }
    Json::Object(lo)
}

fn note_json(vault: &ExportVault, n: &VaultNote) -> Json {
    let mut o = Object::new();
    o.insert("path", n.path.as_str());
    let Some(p) = n.parsed.as_ref() else {
        return Json::Object(o);
    };
    o.insert("title", p.title.as_str());
    if let Some(d) = n.journal {
        o.insert("journalDate", iso_date(d));
    }
    o.insert("content", &*n.content);
    let mut fm = Object::new();
    for (k, v) in &p.frontmatter {
        fm.insert(k.as_str(), value_to_json(v));
    }
    o.insert("frontmatter", Json::Object(fm));
    o.insert("tags", strings(&p.tags));
    o.insert("aliases", strings(&p.aliases));
    let links: Vec<Json> = p.links.iter().map(|l| link_json(vault, n, l)).collect();
    o.insert("links", Json::Array(links));
    let mut tasks: Vec<Json> = Vec::new();
    for t in &p.tasks {
        let mut to = Object::new();
        to.insert("line", t.line as i64);
        to.insert("status", task_status_name(t.status));
        to.insert("text", t.text.as_str());
        insert_if(&mut to, "due", spec(&t.due));
        insert_if(&mut to, "scheduled", spec(&t.scheduled));
        insert_if(&mut to, "start", spec(&t.start));
        insert_if(&mut to, "created", date(t.created));
        insert_if(&mut to, "done", date(t.done_date));
        insert_if(&mut to, "cancelled", date(t.cancelled_date));
        insert_if(&mut to, "recurrence", t.recurrence.clone());
        insert_if(&mut to, "priority", priority_name_of(t.priority).to_owned());
        tasks.push(Json::Object(to));
    }
    o.insert("tasks", Json::Array(tasks));
    let mut reminders: Vec<Json> = Vec::new();
    for rem in &p.reminders {
        let mut ro = Object::new();
        ro.insert("line", rem.line as i64);
        ro.insert("at", rem.at.to_string());
        ro.insert("alarm", rem.alarm);
        insert_if(&mut ro, "recurrence", rem.recurrence.clone());
        ro.insert("text", rem.text.as_str());
        reminders.push(Json::Object(ro));
    }
    o.insert("reminders", Json::Array(reminders));
    let mut blocks: Vec<Json> = Vec::new();
    for b in &p.blocks {
        if b.id.is_empty() {
            continue;
        }
        let mut bo = Object::new();
        bo.insert("id", b.id.as_str());
        bo.insert("kind", block_kind_name(b.kind));
        bo.insert("line", b.line as i64);
        bo.insert("text", &*b.text);
        blocks.push(Json::Object(bo));
    }
    o.insert("blocks", Json::Array(blocks));
    Json::Object(o)
}

impl Exporter for JsonExporter {
    fn id(&self) -> &str {
        "json"
    }

    fn name(&self) -> String {
        "JSON".to_owned()
    }

    fn file_extension(&self) -> String {
        ".json".to_owned()
    }

    fn run(&self, input: &ExportInput) -> ExportResult {
        let vault = ExportVault::new(input);
        let mut root = Object::new();
        root.insert("format", "brulion-export");
        root.insert("version", 1);
        root.insert("vault", vault.vault_name());
        if let Some(now) = input.now {
            root.insert(
                "exportedAt",
                format!(
                    "{}T{:02}:{:02}:{:02}",
                    iso_date(now.date()),
                    now.hour(),
                    now.minute(),
                    now.second()
                ),
            );
        }
        root.insert("config", Json::Object(config_json(&input.config)));
        let notes: Vec<Json> = vault.notes().iter().map(|n| note_json(&vault, n)).collect();
        root.insert("notes", Json::Array(notes));
        let mut attachments: Vec<Json> = Vec::new();
        for a in vault.attachments() {
            let mut o = Object::new();
            o.insert("path", a.path.as_str());
            o.insert("size", a.data.len() as i64);
            o.insert("mime", mime_for_path(&a.path));
            o.insert("data", brulion_qt::base64::encode(&a.data));
            attachments.push(Json::Object(o));
        }
        root.insert("attachments", Json::Array(attachments));
        ExportResult {
            files: vec![ExportedFile {
                name: vault.file_name("", ".json"),
                mime: "application/json".to_owned(),
                data: to_json(&Json::Object(root), JsonFormat::Indented).into_bytes(),
            }],
            warnings: Vec::new(),
        }
    }
}

// --- iCalendar ----------------------------------------------------------------------------------

/// Stable UIDs: the block id when there is one, else a hash of path and text (numbered when the
/// same text occurs again in the note).
#[derive(Default)]
struct UidMaker {
    seen: HashMap<String, i32>,
}

impl UidMaker {
    fn uid(&mut self, path: &str, b: &Block, kind: &str) -> String {
        let mut base = if b.id.is_empty() {
            fnv1a64_hex(format!("{path}\n{}", &*b.text).as_bytes())
        } else {
            b.id.clone()
        };
        let key = format!("{base}/{kind}");
        let count = self.seen.entry(key).or_insert(0);
        *count += 1;
        if *count > 1 {
            base.push_str(&format!("-{count}"));
        }
        format!("{base}-{kind}@brulion")
    }
}

fn write_date(w: &mut IcalWriter, name: &str, s: DateSpec) {
    match s.time {
        Some(time) => w.property(name, &ical::format_local_date_time(s.date, time), &[]),
        None => w.property(name, &ical::format_date(s.date), &[("VALUE", "DATE")]),
    }
}

fn rrule(rule: &str) -> String {
    if rule.is_empty() {
        return String::new();
    }
    parse_recurrence(rule).map_or_else(String::new, |r| ical::format_rrule(&r))
}

fn summary(text: &str, note: &ParsedNote) -> String {
    let first = text.split('\n').next().unwrap_or("").trim_matches(is_space);
    if first.is_empty() {
        note.title.clone()
    } else {
        first.to_owned()
    }
}

#[allow(clippy::too_many_arguments)]
fn common(
    w: &mut IcalWriter,
    uid: &str,
    stamp: &str,
    title: &str,
    n: &VaultNote,
    parsed: &ParsedNote,
    b: &Block,
) {
    w.text("UID", uid, &[]);
    w.property("DTSTAMP", stamp, &[]);
    w.text("SUMMARY", title, &[]);
    w.text(
        "DESCRIPTION",
        &format!("{} ({})", parsed.title, n.path),
        &[],
    );
    if !b.tags.is_empty() {
        // A list value: each tag escaped on its own, the separating commas not.
        let categories: Vec<String> = b.tags.iter().map(|t| ical::escape_text(t)).collect();
        w.property("CATEGORIES", &categories.join(","), &[]);
    }
}

fn utc_stamp(input: &ExportInput) -> String {
    let zoned = match input.now {
        Some(now) => now.to_zoned_datetime(TimeZone::system()),
        None => jiff::civil::date(1980, 1, 1)
            .at(0, 0, 0, 0)
            .to_zoned_datetime(TimeZone::UTC),
    };
    zoned.map_or_else(|_| String::new(), |z| ical::format_utc(&z))
}

fn write_task(
    w: &mut IcalWriter,
    uids: &mut UidMaker,
    stamp: &str,
    n: &VaultNote,
    parsed: &ParsedNote,
    b: &Block,
) {
    let Some(t) = b.task.as_ref() else { return };
    let title = summary(
        if t.text.is_empty() {
            &b.text
        } else {
            t.text.as_str()
        },
        parsed,
    );
    let open = matches!(
        t.status,
        TaskStatus::Todo | TaskStatus::Doing | TaskStatus::Deferred
    );
    let rule = rrule(&t.recurrence);
    if let Some(due) = t.due {
        w.begin("VTODO");
        common(
            w,
            &uids.uid(&n.path, b, "task"),
            stamp,
            &title,
            n,
            parsed,
            b,
        );
        let start = t.scheduled.or(t.start);
        if let Some(start) = start
            && start.date <= due.date
            && start.has_time() == due.has_time()
        {
            write_date(w, "DTSTART", start);
        }
        write_date(w, "DUE", due);
        match t.status {
            TaskStatus::Todo | TaskStatus::Deferred => w.property("STATUS", "NEEDS-ACTION", &[]),
            TaskStatus::Doing => w.property("STATUS", "IN-PROCESS", &[]),
            TaskStatus::Done => w.property("STATUS", "COMPLETED", &[]),
            TaskStatus::Cancelled => w.property("STATUS", "CANCELLED", &[]),
        }
        if t.status == TaskStatus::Done
            && let Some(done) = t.done_date
        {
            // Only the date is known: noon UTC keeps it on the same day everywhere.
            if let Ok(noon) = done.at(12, 0, 0, 0).to_zoned_datetime(TimeZone::UTC) {
                w.property("COMPLETED", &ical::format_utc(&noon), &[]);
            }
        }
        match t.priority {
            Priority::Highest | Priority::High => w.property("PRIORITY", "1", &[]),
            Priority::Medium => w.property("PRIORITY", "5", &[]),
            Priority::Low | Priority::Lowest => w.property("PRIORITY", "9", &[]),
            Priority::None => {}
        }
        if !rule.is_empty() {
            w.property("RRULE", &rule, &[]);
        }
        w.end("VTODO");
    }
    if let Some(scheduled) = t.scheduled
        && open
    {
        // A scheduled day as an event (all-day, or timed when the task has a time).
        w.begin("VEVENT");
        common(
            w,
            &uids.uid(&n.path, b, "scheduled"),
            stamp,
            &title,
            n,
            parsed,
            b,
        );
        write_date(w, "DTSTART", scheduled);
        if scheduled.time.is_some() {
            w.property("DURATION", "PT30M", &[]);
        } else {
            let next = scheduled.date.tomorrow().unwrap_or(scheduled.date);
            w.property("DTEND", &ical::format_date(next), &[("VALUE", "DATE")]);
        }
        w.property("TRANSP", "TRANSPARENT", &[]);
        if !rule.is_empty() {
            w.property("RRULE", &rule, &[]);
        }
        w.end("VEVENT");
    }
}

fn write_reminders(
    w: &mut IcalWriter,
    uids: &mut UidMaker,
    stamp: &str,
    n: &VaultNote,
    parsed: &ParsedNote,
    b: &Block,
) {
    if let Some(t) = &b.task
        && matches!(t.status, TaskStatus::Done | TaskStatus::Cancelled)
    {
        return; // reminders of finished tasks never fire
    }
    for rem in &b.reminders {
        let title = summary(&rem.text, parsed);
        w.begin("VEVENT");
        common(
            w,
            &uids.uid(&n.path, b, "reminder"),
            stamp,
            &title,
            n,
            parsed,
            b,
        );
        write_date(w, "DTSTART", rem.at);
        w.property("DURATION", "PT15M", &[]);
        let rule = rrule(&rem.recurrence);
        if !rule.is_empty() {
            w.property("RRULE", &rule, &[]);
        }
        w.begin("VALARM");
        w.property("ACTION", "DISPLAY", &[]);
        w.text("DESCRIPTION", &title, &[]);
        w.property("TRIGGER", "PT0S", &[]);
        w.end("VALARM");
        if rem.alarm {
            w.begin("VALARM");
            w.property("ACTION", "AUDIO", &[]);
            w.property("TRIGGER", "PT0S", &[]);
            w.end("VALARM");
        }
        w.end("VEVENT");
    }
}

/// The "ics" exporter.
#[derive(Debug, Clone, Copy, Default)]
pub struct IcsExporter;

impl Exporter for IcsExporter {
    fn id(&self) -> &str {
        "ics"
    }

    fn name(&self) -> String {
        "iCalendar".to_owned()
    }

    fn file_extension(&self) -> String {
        ".ics".to_owned()
    }

    fn run(&self, input: &ExportInput) -> ExportResult {
        let vault = ExportVault::new(input);
        let mut w = IcalWriter::new();
        w.begin("VCALENDAR");
        w.property("VERSION", "2.0", &[]);
        w.property("PRODID", "-//Brulion//Brulion//PL", &[]);
        w.property("CALSCALE", "GREGORIAN", &[]);
        w.text("X-WR-CALNAME", &vault.vault_name(), &[]);
        let stamp = utc_stamp(input);
        let mut uids = UidMaker::default();
        for n in vault.notes() {
            let Some(parsed) = n.parsed.as_ref() else {
                continue;
            };
            for b in &parsed.blocks {
                if b.task.is_some() {
                    write_task(&mut w, &mut uids, &stamp, n, parsed, b);
                }
                write_reminders(&mut w, &mut uids, &stamp, n, parsed, b);
            }
        }
        w.end("VCALENDAR");
        ExportResult {
            files: vec![ExportedFile {
                name: vault.file_name("", ".ics"),
                mime: "text/calendar".to_owned(),
                data: w.data().to_vec(),
            }],
            warnings: Vec::new(),
        }
    }
}

// --- OPML ---------------------------------------------------------------------------------------

static LIST_MARKER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^([-*+]|[0-9]{1,9}[.)])[ \t\n\x0B\x0C\r]*").expect("the marker pattern is valid")
});

/// The first line of a list item without marker / checkbox / block id, and its other lines.
fn item_text(lines: &[&str], b: &Block) -> (String, String) {
    if b.line >= lines.len() {
        return (b.text.to_string(), String::new());
    }
    let trimmed = lines[b.line].trim_matches(is_space);
    let mut first: &str = match LIST_MARKER.find(trimmed) {
        Some(m) => &trimmed[m.end()..],
        None => trimmed,
    };
    if let Some(caret) = block_id_at_end(first) {
        first = &first[..caret.from];
    }
    if let Some(task) = match_task_marker(first, 0) {
        first = &first[task.content_start..];
    }
    let mut rest: Vec<&str> = Vec::new();
    let mut l = b.line + 1;
    while l <= b.own_end_line && l < lines.len() {
        let t = lines[l].trim_matches(is_space);
        l += 1;
        if match_property_line(t).is_some() {
            continue; // properties (id::, collapsed::, …) are metadata
        }
        rest.push(t);
    }
    while rest.last().is_some_and(|s| s.is_empty()) {
        rest.pop();
    }
    (first.trim_matches(is_space).to_owned(), rest.join("\n"))
}

/// `QXmlStreamWriter`'s calls on UTF-8 text.
struct Xml {
    w: XmlWriter,
}

fn utf16(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

impl Xml {
    fn start(&mut self, name: &str) {
        self.w.write_start_element(&utf16(name));
    }

    fn attribute(&mut self, name: &str, value: &str) {
        self.w.write_attribute(&utf16(name), &utf16(value));
    }

    fn end(&mut self) {
        self.w.write_end_element();
    }

    fn text_element(&mut self, name: &str, text: &str) {
        self.start(name);
        self.w.write_characters(&utf16(text));
        self.end();
    }
}

/// `QLocale::c().toString(utc, "ddd, dd MMM yyyy HH:mm:ss 'GMT'")`.
fn rfc_date(utc: DateTime) -> String {
    const DAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let day = usize::try_from(utc.date().weekday().to_monday_one_offset() - 1).unwrap_or(0);
    let month = usize::try_from(utc.month() - 1).unwrap_or(0);
    format!(
        "{}, {:02} {} {:04} {:02}:{:02}:{:02} GMT",
        DAYS[day.min(6)],
        utc.day(),
        MONTHS[month.min(11)],
        utc.year(),
        utc.hour(),
        utc.minute(),
        utc.second()
    )
}

fn to_utc(now: DateTime) -> Option<DateTime> {
    let zoned = now.to_zoned_datetime(TimeZone::system()).ok()?;
    Some(zoned.with_time_zone(TimeZone::UTC).datetime())
}

/// The "opml" exporter.
#[derive(Debug, Clone, Copy, Default)]
pub struct OpmlExporter;

fn write_note(x: &mut Xml, n: &VaultNote) {
    let Some(p) = n.parsed.as_ref() else { return };
    let lines: Vec<&str> = split_lines(&n.content).iter().map(|l| l.text).collect();
    x.start("outline");
    x.attribute("text", &p.title);
    x.attribute("_note", &n.path);
    // Root blocks; blocks after a heading nest under it (until a heading of the same level).
    let mut heading_levels: Vec<usize> = Vec::new();
    for (i, b) in p.blocks.iter().enumerate() {
        if b.parent.is_some() || b.kind == BlockKind::Frontmatter || b.kind == BlockKind::Rule {
            continue;
        }
        if b.kind == BlockKind::Heading {
            while heading_levels
                .last()
                .is_some_and(|&last| last >= b.heading_level)
            {
                x.end();
                heading_levels.pop();
            }
            x.start("outline");
            x.attribute("text", &b.text);
            heading_levels.push(b.heading_level);
            continue;
        }
        write_block(x, p, i, &lines, 0);
    }
    for _ in 0..heading_levels.len() {
        x.end();
    }
    x.end();
}

/// A block and its children; `level` is its list level (0 = a top-level block).
fn write_block(x: &mut Xml, p: &ParsedNote, index: usize, lines: &[&str], level: usize) {
    let b = &p.blocks[index];
    let first_line = |s: &str| s.split('\n').next().unwrap_or("").to_owned();
    let (text, note) = match b.kind {
        BlockKind::ListItem => item_text(lines, b),
        BlockKind::Code | BlockKind::Table | BlockKind::Html => (
            if b.kind == BlockKind::Code {
                format!("```{}", b.lang)
            } else {
                first_line(&b.text)
            },
            b.text.to_string(),
        ),
        _ => (
            first_line(&b.text),
            b.text
                .split_once('\n')
                .map_or("", |(_, rest)| rest)
                .trim_matches(is_space)
                .to_owned(),
        ),
    };
    x.start("outline");
    x.attribute("text", &text);
    if !note.is_empty() {
        x.attribute("_note", &note);
    }
    if let Some(t) = &b.task
        && matches!(t.status, TaskStatus::Done | TaskStatus::Cancelled)
    {
        x.attribute("_complete", "true");
    }
    // As in the renderers: on the deepest list level the descendants follow, on that level.
    if level + 1 < MAX_LIST_LEVELS {
        for c in listed_items(p, &b.children, level + 1) {
            write_block(x, p, c, lines, level + 1);
        }
    }
    x.end();
}

impl Exporter for OpmlExporter {
    fn id(&self) -> &str {
        "opml"
    }

    fn name(&self) -> String {
        "OPML".to_owned()
    }

    fn file_extension(&self) -> String {
        ".opml".to_owned()
    }

    fn run(&self, input: &ExportInput) -> ExportResult {
        let vault = ExportVault::new(input);
        let mut w = XmlWriter::new();
        w.set_auto_formatting(true);
        w.set_auto_formatting_indent(2);
        w.write_start_document(&utf16("1.0"));
        let mut x = Xml { w };
        x.start("opml");
        x.attribute("version", "2.0");
        x.start("head");
        x.text_element("title", &vault.vault_name());
        if let Some(now) = input.now
            && let Some(utc) = to_utc(now)
        {
            x.text_element("dateCreated", &rfc_date(utc));
        }
        x.end();
        x.start("body");
        for n in ordered_notes(&vault) {
            write_note(&mut x, n);
        }
        x.end();
        x.end();
        x.w.write_end_document();
        ExportResult {
            files: vec![ExportedFile {
                name: vault.file_name("", ".opml"),
                mime: "text/x-opml".to_owned(),
                data: x.w.into_bytes(),
            }],
            warnings: Vec::new(),
        }
    }
}

// --- tasks CSV ----------------------------------------------------------------------------------

/// The "tasks-csv" exporter.
#[derive(Debug, Clone, Copy, Default)]
pub struct TasksCsvExporter;

impl Exporter for TasksCsvExporter {
    fn id(&self) -> &str {
        "tasks-csv"
    }

    fn name(&self) -> String {
        tr!("IoMessages", "Tasks (CSV)")
    }

    fn file_extension(&self) -> String {
        ".csv".to_owned()
    }

    fn run(&self, input: &ExportInput) -> ExportResult {
        let vault = ExportVault::new(input);
        let mut out = csv_row(
            &[
                "Page",
                "Path",
                "Line",
                "Status",
                "Task",
                "Due",
                "Scheduled",
                "Start",
                "Created",
                "Done",
                "Cancelled",
                "Priority",
                "Recurrence",
                "Tags",
            ],
            ',',
        );
        out.push_str("\r\n");
        for n in vault.notes() {
            let Some(parsed) = n.parsed.as_ref() else {
                continue;
            };
            for b in &parsed.blocks {
                let Some(t) = b.task.as_ref() else { continue };
                let tags = if b.tags.is_empty() {
                    String::new()
                } else {
                    format!("#{}", b.tags.join(" #"))
                };
                // A recurrence that does not parse is the note's own text: neutralised like the
                // task's.
                let row = [
                    csv_safe_text(&parsed.title),
                    csv_safe_text(&n.path),
                    (t.line + 1).to_string(),
                    task_status_name(t.status).to_owned(),
                    csv_safe_text(&t.text),
                    spec(&t.due),
                    spec(&t.scheduled),
                    spec(&t.start),
                    date(t.created),
                    date(t.done_date),
                    date(t.cancelled_date),
                    priority_name_of(t.priority).to_owned(),
                    csv_safe_text(&t.recurrence),
                    tags,
                ];
                out.push_str(&csv_row(&row, ','));
                out.push_str("\r\n");
            }
        }
        let mut data = b"\xEF\xBB\xBF".to_vec();
        data.extend_from_slice(out.as_bytes());
        ExportResult {
            files: vec![ExportedFile {
                name: vault.file_name("tasks", ".csv"),
                mime: "text/csv".to_owned(),
                data,
            }],
            warnings: Vec::new(),
        }
    }
}

/// The "json" exporter for a registry.
pub fn make_json_exporter() -> Box<dyn Exporter> {
    Box::new(JsonExporter)
}

/// The "ics" exporter for a registry.
pub fn make_ics_exporter() -> Box<dyn Exporter> {
    Box::new(IcsExporter)
}

/// The "opml" exporter for a registry.
pub fn make_opml_exporter() -> Box<dyn Exporter> {
    Box::new(OpmlExporter)
}

/// The "tasks-csv" exporter for a registry.
pub fn make_tasks_csv_exporter() -> Box<dyn Exporter> {
    Box::new(TasksCsvExporter)
}
