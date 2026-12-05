//! Reading the cells of view rows (cells_p.h / cells.cpp): page and block properties as written
//! (typed for editing), built-in fields, Dataview values of formulas, covers. Shared by query
//! views and bases.

use std::collections::HashMap;

use brulion_dataview::value::civil_of;
use brulion_dataview::{Evaluator, Options, Value as DvValue};
use brulion_index::VaultIndex;
use brulion_index::indexcache::FileStat;
use brulion_index::query::{query_priority_label, query_property_key, query_status_label};
use brulion_markdown::Value;
use brulion_markdown::blockprops::block_property_text;
use brulion_markdown::pagelook::{PageCoverKind, page_look, parse_page_cover};
use brulion_markdown::pageprops::{
    PageProperties, PageProperty, PropertySource, PropertyType, infer_property_type,
    parse_number_input, property_type_name, read_page_properties,
};
use brulion_markdown::properties::split_top_level_commas;
use brulion_markdown::types::{LinkKind, Priority, TaskStatus};
use brulion_util::paths;
use jiff::civil::Time;

use crate::messages;
use crate::summary::number_value;
use crate::view::{Cell, ColumnKind, Row, ViewOptions};

fn human_size(bytes: i64) -> String {
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    if bytes < 1024 * 1024 {
        return format!("{} KB", brulion_qt::number_f(bytes as f64 / 1024.0, 1));
    }
    format!(
        "{} MB",
        brulion_qt::number_f(bytes as f64 / (1024.0 * 1024.0), 1)
    )
}

fn priority_key_name(p: Priority) -> &'static str {
    match p {
        Priority::Highest => "highest",
        Priority::High => "high",
        Priority::Medium => "medium",
        Priority::Low => "low",
        Priority::Lowest => "lowest",
        Priority::None => "none",
    }
}

/// A cell of text; `value` null: the text (or null for an empty text).
fn text_cell(markdown: String, text: String, value: Value) -> Cell {
    let value = if value.is_null() && !text.is_empty() {
        Value::String(text.clone())
    } else {
        value
    };
    Cell {
        empty: text.is_empty() && markdown.is_empty(),
        markdown,
        text,
        value,
        ..Cell::default()
    }
}

/// "#tag" or "#[[two words]]".
pub(crate) fn tag_markdown(t: &str) -> String {
    if t.contains(' ') {
        format!("#[[{t}]]")
    } else {
        format!("#{t}")
    }
}

/// A value written on a `key:: value` line as a cell (typed as the parser would type it).
fn block_value_cell(key: &str, raw: &str) -> Cell {
    let mut c = Cell {
        markdown: raw.to_owned(),
        text: raw.to_owned(),
        empty: raw.trim().is_empty(),
        target: "block".to_owned(),
        ..Cell::default()
    };
    if c.empty {
        return c;
    }
    c.value = match infer_property_type(
        key,
        &Value::String(raw.to_owned()),
        PropertySource::Logseq,
        PropertyType::Text,
    ) {
        PropertyType::Number => Value::Double(
            parse_number_input(raw)
                .and_then(|n| number_value(&n))
                .unwrap_or_else(|| brulion_qt::to_double(raw).unwrap_or(0.0)),
        ),
        PropertyType::Checkbox => Value::Bool(brulion_qt::eq_ignoring_case(raw.trim(), "true")),
        PropertyType::List | PropertyType::Tags | PropertyType::Aliases => Value::StringList(
            split_top_level_commas(raw)
                .iter()
                .map(|p| p.trim())
                .filter(|p| !p.is_empty())
                .map(str::to_owned)
                .collect(),
        ),
        PropertyType::Date => {
            let mut d = raw.trim();
            if d.starts_with("[[") && d.ends_with("]]") && d.len() >= 4 {
                d = &d[2..d.len() - 2];
            }
            Value::String(d.to_owned())
        }
        _ => Value::String(raw.to_owned()),
    };
    c
}

/// A task status by its name ("todo", "doing", …).
pub fn status_named(name: &str) -> Option<TaskStatus> {
    match brulion_util::unicode::to_lower(name.trim()).as_str() {
        "todo" | "open" => Some(TaskStatus::Todo),
        "doing" => Some(TaskStatus::Doing),
        "done" => Some(TaskStatus::Done),
        "cancelled" | "canceled" => Some(TaskStatus::Cancelled),
        "deferred" => Some(TaskStatus::Deferred),
        _ => None,
    }
}

pub fn status_name(status: TaskStatus) -> &'static str {
    match status {
        TaskStatus::Todo => "todo",
        TaskStatus::Doing => "doing",
        TaskStatus::Done => "done",
        TaskStatus::Cancelled => "cancelled",
        TaskStatus::Deferred => "deferred",
    }
}

/// "text", "number", … of a page property's type; "" for unsupported values.
pub fn edit_type(t: PropertyType) -> String {
    if t == PropertyType::Unsupported {
        return String::new();
    }
    property_type_name(t).to_owned()
}

/// A page property's cell.
pub fn page_property_cell(p: &PageProperty) -> Cell {
    let mut c = Cell {
        empty: p.empty,
        ..Cell::default()
    };
    if p.empty {
        return c;
    }
    c.markdown = match p.kind {
        PropertyType::List | PropertyType::Aliases => p.items.join(", "),
        PropertyType::Tags => p
            .items
            .iter()
            .map(|t| tag_markdown(t))
            .collect::<Vec<_>>()
            .join(" "),
        _ => p.text.clone(),
    };
    c.text = p.text.clone();
    c.value = match p.kind {
        PropertyType::List | PropertyType::Tags | PropertyType::Aliases => {
            Value::StringList(p.items.clone())
        }
        _ => p.value.clone(),
    };
    if let Value::Int(n) = c.value {
        c.value = Value::Double(n as f64);
    }
    c
}

/// What a run of a view reads, read once: page properties, file stats, the formulas' evaluator.
pub struct CellReader<'a> {
    index: &'a VaultIndex,
    options: &'a ViewOptions,
    pages: HashMap<String, PageProperties>,
    stats: HashMap<String, Option<FileStat>>,
    evaluator: Option<Evaluator<'a>>,
}

impl<'a> CellReader<'a> {
    pub fn new(index: &'a VaultIndex, options: &'a ViewOptions) -> Self {
        CellReader {
            index,
            options,
            pages: HashMap::new(),
            stats: HashMap::new(),
            evaluator: None,
        }
    }

    pub fn index(&self) -> &'a VaultIndex {
        self.index
    }

    /// The page properties of a note, read once.
    pub fn page_properties(&mut self, path: &str) -> &PageProperties {
        let index = self.index;
        self.pages
            .entry(path.to_owned())
            .or_insert_with(|| read_page_properties(index.content(path).as_deref().unwrap_or("")))
    }

    /// The page property `folded` (`query_property_key`) of a note.
    pub fn page_property(&mut self, path: &str, folded: &str) -> Option<&PageProperty> {
        self.page_properties(path)
            .items
            .iter()
            .find(|p| query_property_key(&p.key) == folded)
    }

    /// A property cell of a row: a page row's page property; a block row's own `key::` line, else
    /// its nearest ancestor's, else its page's (edits go to the block's own line: target "block").
    pub fn property_cell(&mut self, row: &Row, folded: &str) -> Cell {
        if let Some(block) = row.block
            && let Some(note) = self.index.note(&row.path)
        {
            let blocks = &note.blocks;
            let mut b = Some(block);
            while let Some(i) = b
                && i < blocks.len()
            {
                for key in blocks[i].properties.keys() {
                    if query_property_key(key) != folded {
                        continue;
                    }
                    let content = self.index.content(&row.path);
                    if let Some(raw) = block_property_text(
                        content.as_deref().unwrap_or(""),
                        blocks[i].line,
                        blocks[i].own_end_line,
                        key,
                    ) {
                        return block_value_cell(key, &raw);
                    }
                }
                b = blocks[i].parent;
            }
        }
        let mut c = self
            .page_property(&row.path, folded)
            .map(page_property_cell)
            .unwrap_or_default();
        if row.block.is_some() {
            c.target = "block".to_owned();
        }
        c
    }

    pub fn stat(&mut self, path: &str) -> Option<FileStat> {
        if let Some(s) = self.stats.get(path) {
            return *s;
        }
        let s = self.options.stat.as_ref().and_then(|f| f(path));
        self.stats.insert(path.to_owned(), s);
        s
    }

    /// A built-in column's cell.
    pub fn builtin_cell(&mut self, row: &Row, kind: ColumnKind) -> Cell {
        let index = self.index;
        let tr = &*self.options.translate;
        let note = index.note(&row.path);
        let block = note.and_then(|n| row.block.and_then(|b| n.blocks.get(b)));
        let page_link = || {
            let target = index
                .link_target(&row.path, "")
                .unwrap_or_else(|| paths::strip_markdown_extension(&row.path).to_owned());
            let title = if row.title.is_empty() {
                paths::page_title(&row.path).to_owned()
            } else {
                row.title.clone()
            };
            let last = target.rsplit('/').next().unwrap_or("");
            let md = if last == title {
                format!("[[{target}]]")
            } else {
                format!("[[{target}|{title}]]")
            };
            text_cell(md, title.clone(), Value::String(title))
        };
        match kind {
            ColumnKind::Title => page_link(),
            ColumnKind::Text => {
                let Some(block) = block else {
                    return page_link();
                };
                let text = match &row.task {
                    Some(t) => t.text.as_str(),
                    None => block.text.as_str(),
                };
                let first = text.split('\n').next().unwrap_or("").trim().to_owned();
                text_cell(first.clone(), first, Value::Null)
            }
            ColumnKind::Path => text_cell(row.path.clone(), row.path.clone(), Value::Null),
            ColumnKind::Folder => {
                let f = paths::dirname(&row.path).to_owned();
                text_cell(f.clone(), f, Value::Null)
            }
            ColumnKind::Tags => {
                let mut tags: Vec<String> = Vec::new();
                if let (Some(note), Some(start)) = (note, block.and(row.block)) {
                    let mut b = Some(start);
                    while let Some(i) = b {
                        for t in &note.blocks[i].tags {
                            if !tags.contains(t) {
                                tags.push(t.clone());
                            }
                        }
                        b = note.blocks[i].parent;
                    }
                } else if let Some(note) = note {
                    tags = note.tags.clone();
                }
                let shown = tags
                    .iter()
                    .map(|t| tag_markdown(t))
                    .collect::<Vec<_>>()
                    .join(" ");
                let value = if tags.is_empty() {
                    Value::Null
                } else {
                    Value::StringList(tags)
                };
                text_cell(shown.clone(), shown, value)
            }
            ColumnKind::Modified => {
                let Some(s) = self.stat(&row.path) else {
                    return Cell::default();
                };
                if s.mtime_ms <= 0 {
                    return Cell::default();
                }
                let Some(at) = civil_of(s.mtime_ms, &self.options.time_zone) else {
                    return Cell::default();
                };
                let at = format!(
                    "{} {:02}:{:02}",
                    brulion_dates::iso_date(at.date()),
                    at.hour(),
                    at.minute()
                );
                text_cell(at.clone(), at, Value::Null)
            }
            ColumnKind::Size => {
                let bytes = match self.stat(&row.path) {
                    Some(s) => s.size,
                    None => index.content(&row.path).map_or(0, |c| c.len() as i64),
                };
                text_cell(
                    human_size(bytes),
                    human_size(bytes),
                    Value::Double(bytes as f64),
                )
            }
            ColumnKind::Date => match note.and_then(|n| n.journal_date) {
                Some(d) => {
                    let d = brulion_dates::iso_date(d);
                    text_cell(d.clone(), d, Value::Null)
                }
                None => Cell::default(),
            },
            ColumnKind::Status => {
                let Some(task) = &row.task else {
                    return Cell::default();
                };
                let label = messages::tr_text(tr, &query_status_label(task.status));
                let mut c = text_cell(
                    label.clone(),
                    label,
                    Value::String(status_name(task.status).to_owned()),
                );
                c.target = "block".to_owned();
                c
            }
            ColumnKind::Priority => {
                let Some(task) = &row.task else {
                    return Cell::default();
                };
                let mut c = Cell::default();
                if task.priority != Priority::None {
                    let label = messages::tr_text(tr, &query_priority_label(task.priority));
                    c = text_cell(
                        label.clone(),
                        label,
                        Value::String(priority_key_name(task.priority).to_owned()),
                    );
                }
                c.target = "block".to_owned();
                c
            }
            ColumnKind::Due | ColumnKind::Scheduled | ColumnKind::Start => {
                let Some(task) = &row.task else {
                    return Cell::default();
                };
                let d = match kind {
                    ColumnKind::Due => task.due,
                    ColumnKind::Scheduled => task.scheduled,
                    _ => task.start,
                };
                let mut c = Cell::default();
                if let Some(d) = d {
                    c = text_cell(d.to_string(), d.to_string(), Value::Null);
                }
                c.target = "block".to_owned();
                c
            }
            ColumnKind::Done | ColumnKind::Created => {
                let Some(task) = &row.task else {
                    return Cell::default();
                };
                let d = if kind == ColumnKind::Done {
                    task.done_date
                } else {
                    task.created
                };
                match d {
                    Some(d) => {
                        let d = brulion_dates::iso_date(d);
                        text_cell(d.clone(), d, Value::Null)
                    }
                    None => Cell::default(),
                }
            }
            ColumnKind::Property | ColumnKind::Formula => Cell::default(),
        }
    }

    fn picture(&self, row: &mut Row, target: &str) -> bool {
        match self.index.resolve_link(target, &row.path) {
            Some(p) if paths::is_picture_path(&p) => {
                row.cover = p.to_string();
                row.cover_kind = "file".to_owned();
                true
            }
            _ => false,
        }
    }

    /// The cover of a row: a note's `banner`, else the first picture embedded in it (in the
    /// block, for a block row). Sets `row.cover` and `row.cover_kind`.
    pub fn cover(&self, row: &mut Row) {
        let Some(note) = self.index.note(&row.path) else {
            return;
        };
        if row.block.is_none() {
            let c = page_look(&note.properties).cover;
            if c.kind == PageCoverKind::Web {
                row.cover = c.target;
                row.cover_kind = "web".to_owned();
                return;
            }
            if c.kind == PageCoverKind::File && self.picture(row, &c.target) {
                return;
            }
        }
        let (from, to) = if row.block.is_some() {
            (row.line, row.own_end_line)
        } else {
            (0, usize::MAX)
        };
        for l in &note.links {
            if l.kind != LinkKind::Embed || l.line < from || l.line > to {
                continue;
            }
            if self.picture(row, &l.target) {
                return;
            }
        }
    }

    /// A cover from a property value as written (Bases' `image:`): a link to a picture, a URL, or
    /// a colour "#rrggbb".
    pub fn cover_from(&self, row: &mut Row, written: &str) {
        let w = written.trim();
        if w.is_empty() {
            return;
        }
        let units = brulion_util::strings::utf16_len(w);
        let is_hex = |s: &str| {
            s.chars().all(|c| {
                brulion_util::unicode::is_digit(c) || {
                    let l = brulion_util::unicode::to_lower_char(c);
                    ('a'..='f').contains(&l)
                }
            })
        };
        if let Some(rest) = w.strip_prefix('#')
            && (units == 7 || units == 4)
            && is_hex(rest)
        {
            row.cover = w.to_owned();
            row.cover_kind = "color".to_owned();
            return;
        }
        let c = parse_page_cover(&Value::String(w.to_owned()));
        match c.kind {
            PageCoverKind::Web => {
                row.cover = c.target;
                row.cover_kind = "web".to_owned();
            }
            PageCoverKind::File => {
                if let Some(p) = self.index.resolve_link(&c.target, &row.path)
                    && paths::is_picture_path(&p)
                {
                    row.cover = p.to_string();
                    row.cover_kind = "file".to_owned();
                }
            }
            PageCoverKind::None => {}
        }
    }

    /// The evaluator of the run (made when first asked: rows without formulas need none).
    pub fn evaluator(&mut self) -> &mut Evaluator<'a> {
        let index = self.index;
        let o = self.options;
        self.evaluator.get_or_insert_with(|| {
            Evaluator::new(
                index,
                Options {
                    current_path: o.current_path.clone(),
                    now: o
                        .now
                        .unwrap_or_else(|| o.today.to_datetime(Time::midnight())),
                    week_start: o.week_start,
                    time_zone: o.time_zone.clone(),
                    stat: o.stat.clone(),
                    max_steps: o.max_steps,
                    translate: o.translate.clone(),
                    ..Options::default()
                },
            )
        })
    }

    /// A Dataview value as a cell (Markdown as result cells show it, an editor value).
    pub fn value_cell(&mut self, value: &DvValue) -> Cell {
        if value.is_null() {
            return Cell::default();
        }
        let tr = self.options.translate.clone();
        let tz = self.options.time_zone.clone();
        let e = self.evaluator();
        let markdown = e.to_markdown(value).unwrap_or_else(|m| m.text(&*tr));
        let text = e.to_plain_text(value).unwrap_or_else(|m| m.text(&*tr));
        let mut c = Cell {
            empty: text.is_empty() && markdown.is_empty(),
            markdown,
            text,
            ..Cell::default()
        };
        c.value = match value {
            DvValue::Boolean(b) => Value::Bool(*b),
            DvValue::Number(n) => Value::Double(*n),
            DvValue::String(s) => Value::String(s.as_str().to_owned()),
            DvValue::Date(d) => {
                let at = d.civil_in(&tz);
                if d.has_time {
                    Value::String(format!(
                        "{} {:02}:{:02}",
                        brulion_dates::iso_date(at.date()),
                        at.hour(),
                        at.minute()
                    ))
                } else {
                    Value::String(brulion_dates::iso_date(at.date()))
                }
            }
            DvValue::List(l) => {
                let mut items = Vec::new();
                for item in &l.items {
                    items.push(e.to_plain_text(item).unwrap_or_else(|m| m.text(&*tr)));
                }
                c.empty = items.is_empty();
                Value::StringList(items)
            }
            _ => Value::String(c.text.clone()),
        };
        c
    }
}

impl std::fmt::Debug for CellReader<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CellReader")
            .field("pages", &self.pages.len())
            .field("stats", &self.stats.len())
            .finish_non_exhaustive()
    }
}
