//! Todoist importer (docs/IMPORT.md "Todoist"): every project becomes a page of tasks in the
//! Obsidian Tasks syntax (docs/SYNTAX.md §5), sections its headings, subtasks indented items,
//! descriptions and comments lines under a task. Accepted:
//!
//! * the CSV template of a project (Todoist: the project's ••• → "Export as a template", also each
//!   file of a backup ZIP): TYPE (task | section | note | meta), CONTENT, DESCRIPTION, PRIORITY
//!   (1 = p1, the highest), INDENT (1 = a top task), AUTHOR, RESPONSIBLE, DATE (Todoist's own words:
//!   "every monday", "jutro o 9", "Nov 25"), DATE_LANG, TIMEZONE, DURATION, DURATION_UNIT,
//!   DEADLINE, DEADLINE_LANG; labels are "@label" in CONTENT;
//! * the JSON of the Sync API (`POST https://api.todoist.com/api/v1/sync` with sync_token=* — what
//!   Brulion's download writes, marked `{"brulion": "todoist-export"}`): projects, sections, items
//!   (priority 4 = p1), labels, notes (task comments, with file_attachment), project_notes,
//!   reminders; downloaded comment files are in the input
//!   ([`csv_attachment_input_path`](crate::csvimport::csv_attachment_input_path)).
//!
//! Due dates: a date or a date-time (floating, or UTC with a zone: converted to the wall-clock
//! zone); recurring strings ("every 2 weeks on monday", "co tydzień", "every!" = from completion)
//! become 🔁 rules where `parse_recurrence` understands them; a deadline with a due date makes the
//! due date ⏳ (scheduled) and the deadline 📅 (`import_todoist.cpp`).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::LazyLock;

use brulion_dates::{
    Date, DateSpec, Now, UiLocale, Weekday, format_recurrence, iso_date, next_occurrence,
    parse_natural_date, parse_recurrence,
};
use brulion_markdown::tokens;
use brulion_markdown::{Value, VariantMap};
use brulion_qt::{eq_ignoring_case, simplified, starts_with_ignoring_case, string_to_i32};
use brulion_qtjson::Value as Json;
use brulion_tr::tr;
use brulion_util::paths;
use brulion_util::strings::utf16_len;
use fancy_regex::Regex as FancyRegex;
use jiff::civil::{DateTime, Time};
use jiff::tz::Offset;
use regex::Regex;

use crate::csvimport::{CsvImportOptions, csv_attachment_input_path};
use crate::csvmap::{CsvData, DateOrder, parse_csv_date, read_csv};
use crate::files::InputFile;
use crate::htmlmarkdown::escape_markdown_text;
use crate::htmlutil::escape_text_formulas;
use crate::importer::{ImportOptions, ImportResult, Importer};
use crate::importutil::{
    ImportContext, add_title_alias, attachment_link, decode_text, normalize_newlines,
    note_with_frontmatter, page_segment, tag_name,
};
use crate::iomsg::plural;
use crate::isotime::iso_instant;

/// Deepest subtask level kept (deeper ones are put at this level).
const MAX_DEPTH: usize = 12;

/// `\s` of PCRE without Unicode properties.
const WS: &str = r"[ \t\n\x0B\x0C\r]";

fn is_todoist_template_header(columns: &[String]) -> bool {
    columns.len() >= 2
        && eq_ignoring_case(&columns[0], "TYPE")
        && eq_ignoring_case(&columns[1], "CONTENT")
}

fn is_sync_json(o: &Json) -> bool {
    if o.get("brulion").to_qstring() == "todoist-export" {
        return true;
    }
    let obj = o.as_object();
    o.get("items").is_array()
        && o.get("projects").is_array()
        && obj.is_some_and(|o| o.contains_key("sync_token") || o.contains_key("full_sync"))
}

/// A task as the page writes it.
#[derive(Debug, Clone, Default)]
struct Task {
    id: String,
    parent_id: String,
    section_id: String,
    content: String,
    description: Vec<String>,
    labels: Vec<String>,
    /// 1 = p1 (highest) … 4 = p4 (none).
    priority: i32,
    due: Option<DateSpec>,
    deadline: Option<DateSpec>,
    /// Canonical 🔁 text.
    rule: String,
    reminder: Option<DateSpec>,
    done: bool,
    completed: Option<Date>,
    /// Lines (Markdown).
    comments: Vec<String>,
    order: i32,
}

#[derive(Debug, Clone, Default)]
struct Section {
    id: String,
    name: String,
    order: i32,
}

#[derive(Debug, Clone, Default)]
struct Project {
    id: String,
    name: String,
    parent_id: String,
    /// Project comments, the template's notes before the first task.
    notes: Vec<String>,
    sections: Vec<Section>,
    tasks: Vec<Task>,
}

/// Shared state of one run.
struct State<'a> {
    ctx: &'a mut ImportContext,
    unread_dates: i64,
    unsupported_rules: i64,
    durations: bool,
    assignments: bool,
    relative_without_now: bool,
    missing_files: i64,
}

/// Todoist's text on one line: line breaks as spaces, characters that mean something else in
/// Brulion escaped (a "#1" would be a tag, "[[" a link); Todoist's own Markdown (links, bold) stays.
fn task_text(content: &str) -> String {
    static HASH: LazyLock<FancyRegex> = LazyLock::new(|| {
        FancyRegex::new(r"(^|[ \t\n\x0B\x0C\r(])#(?=[\p{L}\p{N}_])").expect("valid")
    });
    let mut s = simplified(content);
    s = HASH.replace_all(&s, r"${1}\#").into_owned();
    s = s.replace("[[", "\\[\\[");
    s = s.replace("((", "\\(\\(");
    s = s.replace("%%", "\\%\\%");
    s = s.replace("==", "\\=\\=");
    // A leading checkbox or list marker of the text itself.
    if s.starts_with('[') && utf16_len(&s) > 2 && s.chars().nth(2) == Some(']') {
        s.insert(0, '\\');
    }
    s
}

fn description_line(line: &str) -> String {
    line.replace("[[", "\\[\\[")
}

/// "every monday at 9am" → ("every monday", 09:00); "co tydzień o 18" → ("co tydzień", 18:00).
fn split_rule_time(text: &str) -> (String, Option<Time>) {
    static AT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(&format!(
            r"(?i){WS}+(?:at|@|o|o godz\.?|godz\.?){WS}+([0-9]{{1,2}})(?:[:.]([0-9]{{2}}))?{WS}*([ap]\.?m\.?)?{WS}*$"
        ))
        .expect("valid")
    });
    let Some(m) = AT.captures(text) else {
        return (text.trim().to_owned(), None);
    };
    let mut hour = string_to_i32(&m[1]).unwrap_or(0);
    let minute = m
        .get(2)
        .map_or(0, |g| string_to_i32(g.as_str()).unwrap_or(0));
    let ampm = brulion_util::unicode::to_lower(m.get(3).map_or("", |g| g.as_str()));
    if !ampm.is_empty() {
        hour = (hour % 12) + if ampm.starts_with('p') { 12 } else { 0 };
    }
    let valid = (0..24).contains(&hour) && (0..60).contains(&minute);
    let start = m.get(0).map_or(text.len(), |w| w.start());
    (
        text[..start].trim().to_owned(),
        if valid {
            Time::new(hour as i8, minute as i8, 0, 0).ok()
        } else {
            None
        },
    )
}

/// A recurring due string as a rule (canonical English), or "" when not understood; its time of
/// day.
fn rule_from(due_string: &str) -> (String, Option<Time>) {
    static BANG: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(&format!(r"(?i)^(every|ev|co|każd[ya])!{WS}*")).expect("valid")
    });
    static AFTER: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(&format!(r"(?i)^after{WS}+")).expect("valid"));
    static EV: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(&format!(r"(?i)^ev{WS}+")).expect("valid"));
    static RANGE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(&format!(
            r"(?i){WS}+(?:starting|from|until|ending|for){WS}+.*$"
        ))
        .expect("valid")
    });
    let mut s = due_string.trim().to_owned();
    let mut when_done = false;
    // Todoist: "every!" / "every! 3 days" counts from the completion; "after 3 days" too.
    if let Some(m) = BANG.captures(&s) {
        when_done = true;
        let end = m.get(0).map_or(0, |w| w.end());
        s = format!("{} {}", &m[1], &s[end..]);
    }
    if AFTER.is_match(&s) {
        when_done = true;
        s = AFTER.replace(&s, "every ").into_owned();
    }
    s = EV.replace(&s, "every ").into_owned();
    // "every day starting jan 3", "every monday until dec 31" — the range is not kept.
    s = RANGE.replace_all(&s, "").into_owned();
    let (rule, time) = split_rule_time(&s);
    let Some(mut parsed) = parse_recurrence(&rule) else {
        return (String::new(), time);
    };
    parsed.when_done = parsed.when_done || when_done;
    (format_recurrence(&parsed, UiLocale::English), time)
}

/// The first day of a rule from `today` on (a weekday rule's first such day, a month day's next).
fn first_occurrence(canonical: &str, today: Date) -> Date {
    let Some(rule) = parse_recurrence(canonical) else {
        return today;
    };
    if rule.weekdays.is_empty()
        && rule.month_day.is_none()
        && !rule.last_day_of_month
        && !rule.weekdays_only
    {
        return today;
    }
    let from = DateSpec::new(today.yesterday().unwrap_or(today), None);
    next_occurrence(&rule, &from, None).map_or(today, |n| n.date)
}

fn time_hm(h: i64, m: i64) -> Option<Time> {
    Time::new(i8::try_from(h).ok()?, i8::try_from(m).ok()?, 0, 0).ok()
}

/// Todoist's due object of the Sync API: {date: "2026-11-25" | "2026-11-25T09:00:00" (floating) |
/// "2026-11-25T08:00:00Z" (fixed, with timezone), string, lang, is_recurring}.
fn apply_due(due: &Json, task: &mut Task, st: &mut State, deadline: bool) {
    static RE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"^([0-9]{4})-([0-9]{2})-([0-9]{2})(?:T([0-9]{2}):([0-9]{2})(?::([0-9]{2}))?(?:\.[0-9]+)?(Z)?)?$",
        )
        .expect("valid")
    });
    let date = due.get("date").to_qstring().trim().to_owned();
    if date.is_empty() {
        return;
    }
    let Some(m) = RE.captures(&date) else {
        st.unread_dates += 1;
        return;
    };
    let int = |i: usize| i64::from(string_to_i32(m.get(i).map_or("", |g| g.as_str())).unwrap_or(0));
    let day = i16::try_from(int(1))
        .ok()
        .zip(i8::try_from(int(2)).ok())
        .zip(i8::try_from(int(3)).ok())
        .and_then(|((y, mo), d)| Date::new(y, mo, d).ok());
    let Some(mut spec_date) = day else {
        st.unread_dates += 1;
        return;
    };
    let mut spec_time: Option<Time> = None;
    if m.get(4).is_some_and(|g| !g.as_str().is_empty()) {
        let Some(t) = time_hm(int(4), int(5)) else {
            st.unread_dates += 1;
            return;
        };
        let mut t = t;
        if m.get(7).is_some_and(|g| !g.as_str().is_empty()) {
            let local = Offset::UTC
                .to_timestamp(spec_date.to_datetime(t))
                .ok()
                .map(|ts| st.ctx.options().time_zone.to_datetime(ts));
            if let Some(local) = local {
                spec_date = local.date();
                t = Time::new(local.hour(), local.minute(), 0, 0).unwrap_or(t);
            }
        }
        spec_time = Some(t);
    }
    let spec = DateSpec::new(spec_date, spec_time);
    if deadline {
        task.deadline = Some(spec);
        return;
    }
    task.due = Some(spec);
    if due.get("is_recurring").to_bool() {
        task.rule = rule_from(&due.get("string").to_qstring()).0;
        if task.rule.is_empty() {
            st.unsupported_rules += 1;
        }
    }
}

/// A template's DATE: Todoist's words in DATE_LANG ("every monday", "tomorrow at 9", "jutro",
/// "Nov 25", "25 lis 2026", "2026-11-25").
fn apply_template_date(text: &str, lang: &str, task: &mut Task, st: &mut State, deadline: bool) {
    static RECURRING: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)^(every|ev|co|każd|after)\b").expect("valid"));
    let s = text.trim();
    if s.is_empty() {
        return;
    }
    let now: Option<DateTime> = st.ctx.options().now;
    let locale = if starts_with_ignoring_case(lang, "pl") {
        UiLocale::Polish
    } else {
        UiLocale::English
    };
    let (rule, rule_time) = if deadline {
        (String::new(), None)
    } else {
        rule_from(s)
    };
    if !rule.is_empty() {
        task.rule = rule.clone();
        match now {
            Some(now) => {
                task.due = Some(DateSpec::new(
                    first_occurrence(&rule, now.date()),
                    rule_time,
                ));
            }
            None => st.relative_without_now = true,
        }
        return;
    }
    // An exact date first (no "now" needed), then Todoist's words relative to now.
    let order = if locale == UiLocale::English {
        DateOrder::MonthFirst
    } else {
        DateOrder::DayFirst
    };
    if let Some(d) = parse_csv_date(s, order) {
        let spec = DateSpec::new(
            d.date,
            d.time
                .and_then(|t| Time::new(t.hour(), t.minute(), 0, 0).ok()),
        );
        if deadline {
            task.deadline = Some(spec);
        } else {
            task.due = Some(spec);
        }
        return;
    }
    let Some(now) = now else {
        st.relative_without_now = true;
        return;
    };
    let found = parse_natural_date(s, &Now::floating(now), Weekday::Monday, locale);
    let understood = found.as_ref().filter(|f| {
        let matched = s.get(f.start..f.start + f.length).unwrap_or("");
        utf16_len(matched) >= utf16_len(s) / 2
    });
    let Some(found) = understood else {
        // "every …" rules Brulion does not write ("every 2nd tuesday"): only counted.
        if RECURRING.is_match(s) {
            st.unsupported_rules += 1;
        } else {
            st.unread_dates += 1;
        }
        return;
    };
    if deadline {
        task.deadline = Some(found.spec);
    } else {
        task.due = Some(found.spec);
    }
}

fn date_token(token: &str, spec: &DateSpec) -> String {
    let mut out = format!(" {token} {}", iso_date(spec.date));
    if let Some(t) = spec.time {
        out.push_str(&format!(" {:02}:{:02}", t.hour(), t.minute()));
    }
    out
}

/// The item's first line.
fn task_line(t: &Task) -> String {
    let mut line = format!("- [{}] ", if t.done { 'x' } else { ' ' });
    let mut text = task_text(&t.content);
    if text.is_empty() {
        text = tr!("IoMessages", "(no title)");
    }
    line.push_str(&text);
    for label in &t.labels {
        let tag = tag_name(label);
        if !tag.is_empty() {
            line.push_str(&format!(" #{tag}"));
        }
    }
    match t.priority {
        1 => line.push_str(&format!(" {}", tokens::PRIORITY_HIGHEST)),
        2 => line.push_str(&format!(" {}", tokens::PRIORITY_HIGH)),
        3 => line.push_str(&format!(" {}", tokens::PRIORITY_MEDIUM)),
        _ => {}
    }
    match (&t.due, &t.deadline) {
        (Some(due), Some(deadline)) => {
            line.push_str(&date_token(tokens::SCHEDULED, due));
            line.push_str(&date_token(tokens::DUE, deadline));
        }
        (Some(due), None) => line.push_str(&date_token(tokens::DUE, due)),
        (None, Some(deadline)) => line.push_str(&date_token(tokens::DUE, deadline)),
        (None, None) => {}
    }
    if !t.rule.is_empty() {
        line.push_str(&format!(" {} {}", tokens::RECURRENCE, t.rule));
    }
    if let Some(reminder) = &t.reminder
        && reminder.time.is_some()
        && !t.done
    {
        line.push_str(&format!(
            " {}",
            tokens::format_reminder_token(reminder, false)
        ));
    }
    if t.done
        && let Some(completed) = t.completed
    {
        line.push_str(&format!(" {} {}", tokens::DONE, iso_date(completed)));
    }
    line
}

struct BodyWriter<'a> {
    tasks: &'a [Task],
    children: HashMap<&'a str, Vec<usize>>,
    written: HashSet<&'a str>,
    out: Vec<String>,
}

impl<'a> BodyWriter<'a> {
    fn write(&mut self, index: usize, depth: usize) {
        let tasks: &'a [Task] = self.tasks;
        let t = &tasks[index];
        if !self.written.insert(&t.id) {
            return; // a cycle of parents
        }
        let indent = " ".repeat(depth.min(MAX_DEPTH) * 2);
        self.out.push(format!("{indent}{}", task_line(t)));
        for d in &t.description {
            self.out.push(if d.trim().is_empty() {
                String::new()
            } else {
                format!("{indent}  {}", description_line(d))
            });
        }
        for c in &t.comments {
            self.out.push(format!("{indent}  - {c}"));
        }
        let kids: Vec<usize> = self
            .children
            .get(t.id.as_str())
            .cloned()
            .unwrap_or_default();
        for child in kids {
            self.write(child, depth + 1);
        }
    }
}

/// The project's page: its notes, the tasks without a section, then each section's.
fn project_body(p: &Project) -> String {
    let mut out: Vec<String> = p.notes.clone();
    if !p.notes.is_empty() {
        out.push(String::new());
    }
    // Children by parent; roots by section.
    let known: HashSet<&str> = p.tasks.iter().map(|t| t.id.as_str()).collect();
    let mut children: HashMap<&str, Vec<usize>> = HashMap::new();
    let mut roots: BTreeMap<&str, Vec<usize>> = BTreeMap::new(); // section id → tasks
    for (i, t) in p.tasks.iter().enumerate() {
        if !t.parent_id.is_empty() && known.contains(t.parent_id.as_str()) && t.parent_id != t.id {
            children.entry(t.parent_id.as_str()).or_default().push(i);
        } else {
            roots.entry(t.section_id.as_str()).or_default().push(i);
        }
    }
    for list in children.values_mut() {
        list.sort_by_key(|&i| p.tasks[i].order);
    }
    for list in roots.values_mut() {
        list.sort_by_key(|&i| p.tasks[i].order);
    }
    let mut w = BodyWriter {
        tasks: &p.tasks,
        children,
        written: HashSet::new(),
        out,
    };
    for &t in roots.get("").map_or(&[][..], Vec::as_slice) {
        w.write(t, 0);
    }
    let mut sections = p.sections.clone();
    sections.sort_by_key(|s| s.order);
    for s in &sections {
        if w.out.last().is_some_and(|l| !l.is_empty()) {
            w.out.push(String::new());
        }
        w.out.push(format!(
            "## {}",
            escape_markdown_text(&simplified(&s.name), false, false)
        ));
        w.out.push(String::new());
        for &t in roots.get(s.id.as_str()).map_or(&[][..], Vec::as_slice) {
            w.write(t, 0);
        }
    }
    // Tasks whose section is unknown (deleted, another project's).
    for (key, list) in &roots {
        if key.is_empty() || sections.iter().any(|s| s.id == *key) {
            continue;
        }
        for &t in list {
            w.write(t, 0);
        }
    }
    let mut out = w.out;
    while out.last().is_some_and(String::is_empty) {
        out.pop();
    }
    // Descriptions keep blank lines inside an item; runs of blank lines are one.
    let mut clean: Vec<&str> = Vec::new();
    for l in &out {
        if l.is_empty() && clean.last().is_some_and(|c| c.is_empty()) {
            continue;
        }
        clean.push(l);
    }
    escape_text_formulas(&clean.join("\n"))
}

/// "Inbox [2203306141]" / "Inbox_2203306141" → "Inbox" (backups add the project's id).
fn project_name_from_file(path: &str) -> String {
    static ID: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(&format!(r"{WS}*(?:\[[0-9]{{6,}}\]|_[0-9]{{6,}})$")).expect("valid")
    });
    let mut stem = paths::basename(path).to_owned();
    if let Some(dot) = stem.rfind('.').filter(|&d| d > 0) {
        stem.truncate(dot);
    }
    let stem = ID.replace_all(&stem, "").into_owned();
    if stem.trim().is_empty() {
        "Todoist".to_owned()
    } else {
        stem.trim().to_owned()
    }
}

fn from_template(data: &CsvData, st: &mut State) -> Project {
    static LABEL: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(&format!(r"(?:^|{WS})@([\p{{L}}\p{{N}}_\-/]+)")).expect("valid")
    });
    let mut p = Project {
        name: project_name_from_file(&data.path),
        ..Project::default()
    };
    let col = |name: &str| -> Option<usize> {
        data.columns.iter().position(|c| eq_ignoring_case(c, name))
    };
    let (kind_col, content, description, priority, indent) = (
        col("TYPE"),
        col("CONTENT"),
        col("DESCRIPTION"),
        col("PRIORITY"),
        col("INDENT"),
    );
    let (date, date_lang, deadline, deadline_lang, duration, responsible) = (
        col("DATE"),
        col("DATE_LANG"),
        col("DEADLINE"),
        col("DEADLINE_LANG"),
        col("DURATION"),
        col("RESPONSIBLE"),
    );
    let cell = |row: &[String], c: Option<usize>| -> String {
        c.and_then(|c| row.get(c)).cloned().unwrap_or_default()
    };
    // Parents by depth: the last task at each level.
    let mut stack: Vec<String> = Vec::new();
    let mut current_section = String::new();
    let mut order = 0;
    for row in &data.rows {
        let kind = brulion_util::unicode::to_lower(cell(row, kind_col).trim());
        if kind == "section" {
            let s = Section {
                id: format!("s{}", p.sections.len()),
                name: simplified(&cell(row, content)),
                order: p.sections.len() as i32,
            };
            current_section = s.id.clone();
            p.sections.push(s);
            stack.clear();
            continue;
        }
        if kind == "note" {
            let text = simplified(&normalize_newlines(&cell(row, content)));
            if text.is_empty() {
                continue;
            }
            if !p.tasks.is_empty() && !stack.is_empty() {
                if let Some(last) = p.tasks.last_mut() {
                    last.comments.push(task_text(&text));
                }
            } else {
                p.notes.push(escape_markdown_text(&text, true, false));
            }
            continue;
        }
        if kind != "task" {
            continue; // "meta" (view_style) and anything newer
        }
        let mut t = Task {
            id: format!("t{}", p.tasks.len()),
            order,
            section_id: current_section.clone(),
            ..Task::default()
        };
        order += 1;
        let mut text = cell(row, content);
        // Labels are written into the content: "Kupić mleko @zakupy @dom".
        for m in LABEL.captures_iter(&text) {
            t.labels.push(m[1].to_owned());
        }
        text = LABEL.replace_all(&text, "").into_owned();
        t.content = simplified(&text);
        for l in normalize_newlines(&cell(row, description)).split('\n') {
            if !l.trim().is_empty() || !t.description.is_empty() {
                t.description.push(l.to_owned());
            }
        }
        let prio = string_to_i32(cell(row, priority).trim()).unwrap_or(0);
        t.priority = if (1..=4).contains(&prio) { prio } else { 4 };
        let mut level = (string_to_i32(cell(row, indent).trim()).unwrap_or(0))
            .clamp(1, MAX_DEPTH as i32 + 1) as usize
            - 1;
        level = level.min(stack.len());
        stack.truncate(level);
        t.parent_id = if level > 0 {
            stack.get(level - 1).cloned().unwrap_or_default()
        } else {
            String::new()
        };
        stack.push(t.id.clone());
        apply_template_date(&cell(row, date), &cell(row, date_lang), &mut t, st, false);
        apply_template_date(
            &cell(row, deadline),
            &cell(row, deadline_lang),
            &mut t,
            st,
            true,
        );
        st.durations = st.durations || !cell(row, duration).trim().is_empty();
        st.assignments = st.assignments || !cell(row, responsible).trim().is_empty();
        p.tasks.push(t);
    }
    p
}

fn id_of(v: &Json) -> String {
    if v.is_double() {
        (v.to_double() as i64).to_string()
    } else {
        v.to_qstring()
    }
}

fn alive(x: &Json) -> bool {
    !x.get("is_deleted").to_bool() && x.get("is_deleted").to_int() == 0
}

fn comment_lines(n: &Json, st: &mut State, inputs: &HashMap<&str, &InputFile>) -> String {
    let mut lines: Vec<String> = Vec::new();
    let text = simplified(&normalize_newlines(&n.get("content").to_qstring()));
    if !text.is_empty() {
        lines.push(task_text(&text));
    }
    let file = n.get("file_attachment");
    let url = file.get("file_url").to_qstring().trim().to_owned();
    if !url.is_empty() {
        let name = file.get("file_name").to_qstring().trim().to_owned();
        if let Some(f) = inputs.get(csv_attachment_input_path(&url, &name).as_str()) {
            let stored = st.ctx.add_attachment_file(paths::basename(&f.path), f);
            lines.push(attachment_link(&stored, ""));
        } else if url.starts_with("https://") {
            st.missing_files += 1;
            lines.push(format!(
                "[{}]({})",
                escape_markdown_text(if name.is_empty() { &url } else { &name }, false, true),
                url.replace(' ', "%20")
                    .replace('(', "%28")
                    .replace(')', "%29")
            ));
        }
    }
    lines.join(" ")
}

fn from_sync(o: &Json, st: &mut State, inputs: &HashMap<&str, &InputFile>) -> Vec<Project> {
    let mut projects: Vec<Project> = Vec::new();
    let mut by_id: HashMap<String, usize> = HashMap::new();
    for x in o.get("projects").items() {
        if !alive(x) {
            continue;
        }
        let mut p = Project {
            id: id_of(x.get("id")),
            name: simplified(&x.get("name").to_qstring()),
            ..Project::default()
        };
        if p.name.is_empty() {
            p.name = "Todoist".to_owned();
        }
        p.parent_id = id_of(x.get("parent_id"));
        let description = normalize_newlines(&x.get("description").to_qstring());
        for l in description.split('\n') {
            if !l.trim().is_empty() {
                p.notes.push(description_line(l));
            }
        }
        by_id.insert(p.id.clone(), projects.len());
        projects.push(p);
    }
    for x in o.get("sections").items() {
        let Some(&index) = by_id.get(&id_of(x.get("project_id"))) else {
            continue;
        };
        if !alive(x) {
            continue;
        }
        projects[index].sections.push(Section {
            id: id_of(x.get("id")),
            name: x.get("name").to_qstring(),
            order: x.get("section_order").to_int(),
        });
    }
    // Comments (with their files) by task / project.
    let mut task_comments: HashMap<String, Vec<String>> = HashMap::new();
    for n in o.get("notes").items() {
        if !alive(n) {
            continue;
        }
        let line = comment_lines(n, st, inputs);
        if !line.is_empty() {
            task_comments
                .entry(id_of(n.get("item_id")))
                .or_default()
                .push(line);
        }
    }
    for n in o.get("project_notes").items() {
        let Some(&index) = by_id.get(&id_of(n.get("project_id"))) else {
            continue;
        };
        if !alive(n) {
            continue;
        }
        let line = comment_lines(n, st, inputs);
        if !line.is_empty() {
            projects[index].notes.push(format!("- {line}"));
        }
    }
    // The first absolute / relative reminder of a task.
    let mut reminders: HashMap<String, &Json> = HashMap::new();
    for r in o.get("reminders").items() {
        let item = id_of(r.get("item_id"));
        if alive(r) && !reminders.contains_key(&item) && r.get("type").to_qstring() != "location" {
            reminders.insert(item, r);
        }
    }
    for x in o.get("items").items() {
        let Some(&index) = by_id.get(&id_of(x.get("project_id"))) else {
            continue;
        };
        if !alive(x) {
            continue;
        }
        let mut t = Task {
            id: id_of(x.get("id")),
            parent_id: id_of(x.get("parent_id")),
            section_id: id_of(x.get("section_id")),
            content: x.get("content").to_qstring(),
            ..Task::default()
        };
        for l in normalize_newlines(&x.get("description").to_qstring()).split('\n') {
            if !l.trim().is_empty() || !t.description.is_empty() {
                t.description.push(l.to_owned());
            }
        }
        for l in x.get("labels").items() {
            t.labels.push(l.to_qstring());
        }
        // The API counts the other way: 4 = p1.
        let prio = x.get("priority").to_int_or(1);
        t.priority = if (1..=4).contains(&prio) { 5 - prio } else { 4 };
        t.order = x.get("child_order").to_int();
        apply_due(x.get("due"), &mut t, st, false);
        apply_due(x.get("deadline"), &mut t, st, true);
        t.done = x.get("checked").to_bool() || x.get("checked").to_int() == 1;
        if t.done
            && let Some(at) = iso_instant(&x.get("completed_at").to_qstring())
        {
            t.completed = Some(
                at.to_zoned_datetime(st.ctx.options().time_zone.clone())
                    .date(),
            );
        }
        if let Some(r) = reminders.get(&t.id) {
            let relative = r.get("type").to_qstring() == "relative";
            match (&t.due, relative) {
                (Some(due), true) if due.time.is_some() => {
                    let at = due
                        .date
                        .to_datetime(due.time.unwrap_or(Time::midnight()))
                        .checked_add(
                            jiff::Span::new()
                                .seconds(-60 * i64::from(r.get("minute_offset").to_int())),
                        )
                        .ok();
                    if let Some(at) = at {
                        t.reminder = Some(DateSpec::new(at.date(), Some(at.time())));
                    }
                }
                _ => {
                    let mut probe = Task::default();
                    apply_due(r.get("due"), &mut probe, st, false);
                    if probe.due.as_ref().is_some_and(|d| d.time.is_some()) {
                        t.reminder = probe.due;
                    }
                }
            }
        }
        st.durations = st.durations || x.get("duration").is_object();
        // (`!isNull()`: a missing key is "undefined", which is not null either.)
        st.assignments = st.assignments || !x.get("responsible_uid").is_null();
        t.comments = task_comments.get(&t.id).cloned().unwrap_or_default();
        projects[index].tasks.push(t);
    }
    // Children projects become sub-pages: "Parent/Child".
    for i in 0..projects.len() {
        let mut path = vec![projects[i].name.clone()];
        let mut seen: HashSet<String> = HashSet::from([projects[i].id.clone()]);
        let mut parent = projects[i].parent_id.clone();
        while !parent.is_empty()
            && by_id.contains_key(&parent)
            && !seen.contains(&parent)
            && path.len() < 8
        {
            seen.insert(parent.clone());
            let up = &projects[by_id[&parent]];
            path.insert(0, up.name.clone());
            parent = up.parent_id.clone();
        }
        projects[i].name = path.join("/");
    }
    projects
}

struct TodoistImporter;

impl Importer for TodoistImporter {
    fn id(&self) -> &str {
        "todoist"
    }
    fn name(&self) -> String {
        "Todoist".to_owned()
    }
    fn file_types(&self) -> Vec<String> {
        ["*.csv", "*.json", "*.zip"].map(String::from).to_vec()
    }

    fn detect(&self, files: &[InputFile]) -> i32 {
        let mut checked = 0;
        for f in files {
            if f.path.starts_with("_attachments/") {
                continue;
            }
            let ext = paths::extension(&f.path);
            if ext == ".csv" {
                let head = &f.data[..f.data.len().min(300)];
                let decoded = decode_text(head);
                let text = decoded.strip_prefix('\u{FEFF}').unwrap_or(&decoded);
                if starts_with_ignoring_case(text, "TYPE,CONTENT")
                    || starts_with_ignoring_case(text, "\"TYPE\",\"CONTENT\"")
                    || starts_with_ignoring_case(text, "TYPE;CONTENT")
                {
                    return 95;
                }
            } else if ext == ".json"
                && (contains(&f.data, b"todoist-export") || contains(&f.data, b"\"sync_token\""))
                && brulion_qtjson::parse(&f.data)
                    .is_ok_and(|doc| is_sync_json(&Json::Object(doc.to_object())))
            {
                return 95;
            }
            checked += 1;
            if checked > 40 {
                break;
            }
        }
        0
    }

    fn run(&self, files: &[InputFile], options: &ImportOptions) -> ImportResult {
        let mut ctx = ImportContext::new(options, &self.name());
        let mut st = State {
            ctx: &mut ctx,
            unread_dates: 0,
            unsupported_rules: 0,
            durations: false,
            assignments: false,
            relative_without_now: false,
            missing_files: 0,
        };
        let mut projects: Vec<Project> = Vec::new();
        let mut inputs: HashMap<&str, &InputFile> = HashMap::new();
        for f in files {
            if f.path.starts_with("_attachments/") {
                inputs.insert(&f.path, f);
            }
        }
        for f in files {
            if f.path.starts_with("_attachments/") {
                continue;
            }
            let ext = paths::extension(&f.path);
            if ext == ".csv" {
                let csv = CsvImportOptions {
                    header: Some(true),
                    ..CsvImportOptions::default()
                };
                let data = read_csv(f, &csv);
                if !is_todoist_template_header(&data.columns) {
                    st.ctx.warn(&tr!(
                        "IoMessages",
                        "“%1” is not a Todoist template and was skipped.",
                        f.path
                    ));
                    continue;
                }
                projects.push(from_template(&data, &mut st));
            } else if ext == ".json" {
                match brulion_qtjson::parse(&f.data) {
                    Ok(doc) if is_sync_json(&Json::Object(doc.to_object())) => {
                        projects.extend(from_sync(&doc, &mut st, &inputs));
                    }
                    _ => st.ctx.warn(&tr!(
                        "IoMessages",
                        "“%1” is not a Todoist export and was skipped.",
                        f.path
                    )),
                }
            }
        }
        write_pages(&projects, &mut st, &self.name());
        if st.unread_dates > 0 {
            let n = st.unread_dates;
            st.ctx.warn(&plural(
                "%n due date(s) could not be read and were left out.",
                n,
            ));
        }
        if st.unsupported_rules > 0 {
            let n = st.unsupported_rules;
            st.ctx.warn(&plural(
                "%n recurring date(s) cannot be written as a 🔁 rule; only their next date was kept.",
                n,
            ));
        }
        if st.relative_without_now {
            st.ctx.warn(&tr!(
                "IoMessages",
                "Relative dates (“tomorrow”, “every monday”) could not be resolved."
            ));
        }
        if st.durations {
            st.ctx
                .warn(&tr!("IoMessages", "Task durations are not imported."));
        }
        if st.assignments {
            st.ctx.warn(&tr!(
                "IoMessages",
                "Assignments to people are not imported."
            ));
        }
        if st.missing_files > 0 {
            let n = st.missing_files;
            st.ctx.warn(&plural(
                "%n comment file(s) are not in the import and were linked to Todoist.",
                n,
            ));
        }
        if projects.is_empty() {
            st.ctx
                .warn(&tr!("IoMessages", "No Todoist project was found."));
        }
        ctx.take()
    }
}

fn contains(data: &[u8], needle: &[u8]) -> bool {
    data.windows(needle.len()).any(|w| w == needle)
}

fn write_pages(projects: &[Project], st: &mut State, importer_name: &str) {
    for p in projects {
        if p.tasks.is_empty() && p.notes.is_empty() && p.sections.is_empty() {
            continue;
        }
        let segments: Vec<String> = p
            .name
            .split('/')
            .map(|s| page_segment(&simplified(s)))
            .collect();
        let mut fm = VariantMap::new();
        fm.insert("source".to_owned(), Value::String(importer_name.to_owned()));
        add_title_alias(&mut fm, p.name.rsplit('/').next().unwrap_or(&p.name));
        let path = st.ctx.claim_page(&segments.join("/"));
        st.ctx.add_page(
            &path,
            &note_with_frontmatter(
                &fm,
                &["aliases".to_owned(), "source".to_owned()],
                &format!("{}\n", project_body(p)),
            ),
        );
    }
}

pub fn make_todoist_importer() -> Box<dyn Importer> {
    Box::new(TodoistImporter)
}
