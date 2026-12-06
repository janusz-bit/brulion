//! Database views as JSON (`views.h`, docs/SYNTAX.md §10 "Views", "Obsidian Bases"): what the
//! app's view blocks and base pages draw (`QueryHost::runView`) and what `brulion-cli query` /
//! `brulion-cli base` print — one function for both.
//!
//! ```text
//! {ok, error, language: "query" | "base", kind: "table" | "board" | "gallery" | "calendar" | "list",
//!  type: "pages" | "tasks" | "blocks" | "reminders", total, limited, notice, problems: [text],
//!  views: [{name, type, kind}] (bases), view (its index), month ("YYYY-MM-01", calendars),
//!  groupKind, groupProperty, groupColumn, dateColumn,
//!  columns: [{id, label, kind, property, type, editable, summary, summaryLabel, summaryText, sortKey}],
//!  rows: [{path, blockIndex, line, ownEndLine, title, cover, coverKind, date, group,
//!          task?: {status, …}, cells: [{markdown, text, value, empty, error, target}]}],
//!  groups: [{key, label, value, rows: [row indices], summaryTexts, droppable}],
//!  newRow: {possible, task, folder, tags, properties: [{key, value}], taskPage}}
//! ```

use std::rc::Rc;

use brulion_dataview::context::StatFn;
use brulion_dataview::msg::{English, Translate};
use brulion_dates::{Date, Weekday, iso_date, parse_iso_date};
use brulion_index::query::{MAX_QUERY_LIMIT, QueryOptions, QueryType, QueryView, parse_query};
use brulion_index::{QueryCache, VaultIndex, run_query};
use brulion_markdown::value::Value as Variant;
use brulion_qtjson::{Object, Value, qt_double};
use brulion_util::paths;
use brulion_util::strings::utf16_len;
use brulion_views::{
    Cell, Column, ColumnKind, Group, Row, ViewKind, ViewOptions, ViewResult, base_view_named,
    build_query_view, calendar_range, column_names, parse_base, run_base, view_kind_name,
};
use jiff::civil::DateTime;
use jiff::tz::TimeZone;

use crate::json::{query_type_name, task_json};

/// What a view is run for.
#[derive(Clone)]
pub struct ViewRequest {
    /// The page showing the view (`page:this`, `this`): a note or the .base file.
    pub current_path: String,
    pub now: DateTime,
    /// The zone local wall-clock times are in (the C++ uses the system's).
    pub time_zone: TimeZone,
    pub week_start: Weekday,
    /// Bases: the view (0-based).
    pub view: usize,
    /// Bases: the view by its name (`![[Books.base#Reading]]`), before `view`.
    pub view_name: String,
    /// Calendars: the month shown (`None`: the current one).
    pub month: Option<Date>,
    pub stat: Option<Rc<StatFn>>,
    pub new_pages_folder: String,
    /// Texts for the user (R12; English without a catalog).
    pub translate: Rc<dyn Translate>,
}

impl ViewRequest {
    /// A request at `now` in `time_zone`, everything else the defaults.
    pub fn new(now: DateTime, time_zone: TimeZone) -> Self {
        Self {
            current_path: String::new(),
            now,
            time_zone,
            week_start: Weekday::Monday,
            view: 0,
            view_name: String::new(),
            month: None,
            stat: None,
            new_pages_folder: String::new(),
            translate: Rc::new(English),
        }
    }
}

impl std::fmt::Debug for ViewRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ViewRequest")
            .field("current_path", &self.current_path)
            .field("now", &self.now)
            .finish_non_exhaustive()
    }
}

fn column_kind_name(kind: ColumnKind) -> &'static str {
    use ColumnKind as K;
    match kind {
        K::Title => "title",
        K::Path => "path",
        K::Folder => "folder",
        K::Tags => "tags",
        K::Modified => "mtime",
        K::Size => "size",
        K::Date => "date",
        K::Text => "text",
        K::Status => "status",
        K::Priority => "priority",
        K::Due => "due",
        K::Scheduled => "scheduled",
        K::Start => "start",
        K::Done => "done",
        K::Created => "created",
        K::Property => "property",
        K::Formula => "formula",
    }
}

fn column_kind_of(name: &str) -> Option<ColumnKind> {
    use ColumnKind as K;
    Some(match name {
        "title" => K::Title,
        "path" => K::Path,
        "folder" => K::Folder,
        "tags" => K::Tags,
        "mtime" => K::Modified,
        "size" => K::Size,
        "date" => K::Date,
        "text" => K::Text,
        "status" => K::Status,
        "priority" => K::Priority,
        "due" => K::Due,
        "scheduled" => K::Scheduled,
        "start" => K::Start,
        "done" => K::Done,
        "created" => K::Created,
        "property" => K::Property,
        "formula" => K::Formula,
        _ => return None,
    })
}

fn view_kind_of(name: &str) -> Option<ViewKind> {
    Some(match name {
        "list" => ViewKind::List,
        "table" => ViewKind::Table,
        "board" => ViewKind::Board,
        "gallery" => ViewKind::Gallery,
        "calendar" => ViewKind::Calendar,
        _ => return None,
    })
}

fn int(n: usize) -> Value {
    Value::Integer(i64::try_from(n).unwrap_or(i64::MAX))
}

/// A usize that is `None` where the C++ has -1.
fn optional(n: Option<usize>) -> Value {
    n.map_or(Value::Integer(-1), int)
}

fn strings(list: &[String]) -> Value {
    Value::Array(list.iter().map(|s| Value::from(s.as_str())).collect())
}

fn value_json(v: &Variant) -> Value {
    match v {
        Variant::Bool(b) => Value::Bool(*b),
        Variant::Double(d) => qt_double(*d),
        Variant::Int(n) => qt_double(*n as f64),
        Variant::StringList(list) => strings(list),
        Variant::String(s) => Value::from(s.as_str()),
        Variant::Null => Value::Null,
        other => Value::from(other.to_qstring()),
    }
}

fn failed(language: &str, error: &str) -> Object {
    let mut o = Object::new();
    o.insert("ok", false);
    o.insert("error", error);
    o.insert("language", language);
    o
}

fn options_of(request: &ViewRequest) -> ViewOptions {
    ViewOptions {
        today: request.now.date(),
        now: Some(request.now),
        week_start: request.week_start,
        current_path: request.current_path.clone(),
        stat: request.stat.clone(),
        month: request.month,
        new_pages_folder: request.new_pages_folder.clone(),
        time_zone: request.time_zone.clone(),
        translate: request.translate.clone(),
        ..ViewOptions::default()
    }
}

/// A `ViewResult` as JSON (the keys of the module's comment, without ok / error / views).
pub fn view_result_json(view: &ViewResult) -> Object {
    let columns: Vec<Value> = view
        .columns
        .iter()
        .map(|c| {
            let mut o = Object::new();
            o.insert("id", c.id.as_str());
            o.insert("label", c.label.as_str());
            o.insert("kind", column_kind_name(c.kind));
            o.insert("property", c.property.as_str());
            o.insert("type", c.type_name.as_str());
            o.insert("editable", c.editable);
            o.insert("summary", c.summary.as_str());
            o.insert("summaryLabel", c.summary_label.as_str());
            o.insert("summaryText", c.summary_text.as_str());
            o.insert("sortKey", c.sort_key.as_str());
            Value::Object(o)
        })
        .collect();
    let rows: Vec<Value> = view
        .rows
        .iter()
        .map(|r| {
            let cells: Vec<Value> = r
                .cells
                .iter()
                .map(|cell| {
                    let mut o = Object::new();
                    o.insert("markdown", cell.markdown.as_str());
                    o.insert("text", cell.text.as_str());
                    o.insert("value", value_json(&cell.value));
                    o.insert("empty", cell.empty);
                    o.insert("error", cell.error);
                    o.insert("target", cell.target.as_str());
                    Value::Object(o)
                })
                .collect();
            let mut row = Object::new();
            row.insert("path", r.path.as_str());
            row.insert("blockIndex", optional(r.block));
            row.insert("line", int(r.line));
            row.insert("ownEndLine", int(r.own_end_line));
            row.insert("title", r.title.as_str());
            row.insert("cover", r.cover.as_str());
            row.insert("coverKind", r.cover_kind.as_str());
            row.insert("date", r.date.map_or_else(String::new, iso_date));
            row.insert("group", optional(r.group));
            row.insert("cells", Value::Array(cells));
            if let Some(task) = &r.task {
                row.insert("task", Value::Object(task_json(task)));
            }
            Value::Object(row)
        })
        .collect();
    let groups: Vec<Value> = view
        .groups
        .iter()
        .map(|g| {
            let mut o = Object::new();
            o.insert("key", g.key.as_str());
            o.insert("label", g.label.as_str());
            o.insert("value", g.value.as_str());
            o.insert(
                "rows",
                Value::Array(g.rows.iter().map(|&i| int(i)).collect()),
            );
            o.insert("summaryTexts", strings(&g.summary_texts));
            o.insert("droppable", g.droppable);
            Value::Object(o)
        })
        .collect();
    let properties: Vec<Value> = view
        .new_row
        .properties
        .iter()
        .map(|(key, value)| {
            let mut o = Object::new();
            o.insert("key", key.as_str());
            o.insert("value", value.as_str());
            Value::Object(o)
        })
        .collect();
    let mut new_row = Object::new();
    new_row.insert("possible", view.new_row.possible);
    new_row.insert("task", view.new_row.task);
    new_row.insert("folder", view.new_row.folder.as_str());
    new_row.insert("tags", strings(&view.new_row.tags));
    new_row.insert("properties", Value::Array(properties));
    new_row.insert("taskPage", view.new_row.task_page.as_str());
    let mut o = Object::new();
    o.insert("kind", view_kind_name(view.kind));
    o.insert("type", query_type_name(view.rows_type));
    o.insert("total", int(view.total));
    o.insert("limited", view.limited);
    o.insert("notice", view.notice.as_str());
    o.insert("groupKind", view.group_kind.as_str());
    o.insert("groupProperty", view.group_property.as_str());
    o.insert("groupColumn", optional(view.group_column));
    o.insert("dateColumn", optional(view.date_column));
    o.insert("month", view.month.map_or_else(String::new, iso_date));
    o.insert("columns", Value::Array(columns));
    o.insert("rows", Value::Array(rows));
    o.insert("groups", Value::Array(groups));
    o.insert("newRow", Value::Object(new_row));
    o
}

/// A ```dataview CALENDAR block as a calendar view (docs/SYNTAX.md §10 "Dataview queries"): the
/// pages of the month's grid on the days of their date, read-only — one title column, no groups,
/// no new rows.
fn dataview_calendar(index: &VaultIndex, source: &str, request: &ViewRequest) -> Object {
    let language = "dataview";
    let tr = request.translate.as_ref();
    let query = match brulion_dataview::parse_query(source) {
        Ok(q) => q,
        Err(msg) => return failed(language, &msg.text(tr)),
    };
    if query.kind != brulion_dataview::QueryType::Calendar {
        return failed(
            language,
            &tr.translate(
                "brulion::Dataview",
                "Only a CALENDAR query is shown as a calendar.",
                None,
            ),
        );
    }
    let options = brulion_dataview::Options {
        current_path: request.current_path.clone(),
        now: request.now,
        week_start: request.week_start,
        time_zone: request.time_zone.clone(),
        stat: request.stat.clone(),
        translate: request.translate.clone(),
        ..brulion_dataview::Options::default()
    };
    let result = match brulion_dataview::run_query(&query, index, &options) {
        Ok(r) => r,
        Err(msg) => return failed(language, &msg.text(tr)),
    };
    let mut view = ViewResult {
        kind: ViewKind::Calendar,
        rows_type: QueryType::Pages,
        ..ViewResult::default()
    };
    let shown = request.month.unwrap_or_else(|| request.now.date());
    let month = shown.first_of_month();
    view.month = Some(month);
    view.columns.push(Column {
        id: "title".into(),
        label: result.date_field.clone(),
        kind: ColumnKind::Title,
        ..Column::default()
    });
    let (from, to) = calendar_range(month, request.week_start);
    for row in &result.rows {
        let Some(date) = row.date.filter(|d| *d >= from && *d <= to) else {
            continue;
        };
        let title = match index.note(&row.path) {
            Some(n) if !n.title.is_empty() => n.title.clone(),
            _ => paths::page_title(&row.path).to_owned(),
        };
        view.rows.push(Row {
            path: row.path.clone(),
            title: title.clone(),
            date: Some(date),
            cells: vec![Cell {
                markdown: row.cells.first().cloned().unwrap_or_default(),
                text: title,
                empty: false,
                ..Cell::default()
            }],
            ..Row::default()
        });
    }
    // By day; on one day in the query's order (its SORT).
    view.rows.sort_by_key(|r| r.date);
    view.total = view.rows.len();
    let mut out = view_result_json(&view);
    out.insert("ok", true);
    out.insert("error", "");
    out.insert("language", language);
    out
}

/// Run `source` — the body of a ```query block with `view:` ("query"), a ```base block or a .base
/// file's text ("base"), a ```dataview CALENDAR block ("dataview": the pages of the month's grid
/// on the days of their date, read-only) — and give its view as JSON (see the module's comment).
/// `cache`: a [`QueryCache`] kept for this query (the app's blocks run again after every save),
/// or `None`.
pub fn run_view(
    index: &VaultIndex,
    language: &str,
    source: &str,
    request: &ViewRequest,
    cache: Option<&mut QueryCache>,
) -> Object {
    let options = options_of(request);
    let tr = request.translate.as_ref();
    if language == "base" {
        let base = match parse_base(source, tr) {
            Ok(b) => b,
            Err(error) => return failed(language, &error),
        };
        let view = if request.view_name.is_empty() {
            request.view
        } else {
            base_view_named(&base, &request.view_name)
        };
        let result = match run_base(&base, view, index, &options) {
            Ok(r) => r,
            Err(error) => return failed(language, &error),
        };
        let mut out = view_result_json(&result);
        let views: Vec<Value> = base
            .views
            .iter()
            .map(|v| {
                let mut o = Object::new();
                o.insert("name", v.name.as_str());
                o.insert("type", v.type_name.as_str());
                o.insert("kind", view_kind_name(v.kind));
                Value::Object(o)
            })
            .collect();
        out.insert("views", Value::Array(views));
        out.insert("view", int(if view < base.views.len() { view } else { 0 }));
        out.insert("problems", strings(&base.problems));
        out.insert("ok", true);
        out.insert("error", "");
        out.insert("language", language);
        return out;
    }
    if language == "dataview" {
        return dataview_calendar(index, source, request);
    }
    let query = match parse_query(source) {
        Ok(q) => q,
        Err(error) => return failed("query", &error.english()),
    };
    let qo = QueryOptions {
        current_path: request.current_path.clone(),
        now: Some(request.now.time()),
        // A calendar keeps the rows of its month: the query runs without the default limit.
        default_limit: if query.view == QueryView::Calendar {
            MAX_QUERY_LIMIT
        } else {
            options.default_limit
        },
    };
    let result = match cache {
        Some(cache) => cache.run(&query, index, options.today, request.week_start, &qo),
        None => run_query(&query, index, options.today, request.week_start, &qo),
    };
    let built = match build_query_view(&query, &result, index, &options) {
        Ok(v) => v,
        Err(error) => return failed("query", &error),
    };
    let mut out = view_result_json(&built);
    out.insert("ok", true);
    out.insert("error", "");
    out.insert("language", "query");
    out.insert("columnNames", strings(&column_names(&query, &built)));
    out
}

fn string_of(o: &Object, key: &str) -> String {
    o.value(key).to_qstring()
}

fn variant_of(v: &Value) -> Variant {
    match v {
        Value::Bool(b) => Variant::Bool(*b),
        Value::Integer(_) | Value::Double(_) => Variant::Double(v.to_double()),
        Value::String(s) => Variant::String(s.as_str().to_owned()),
        Value::Array(items) => Variant::StringList(items.iter().map(Value::to_qstring).collect()),
        _ => Variant::Null,
    }
}

/// `n` as the C++'s `toInt(-1)` gives it: `None` for -1 (or a negative number).
fn index_of(v: &Value) -> Option<usize> {
    usize::try_from(v.to_int_or(-1)).ok()
}

/// The `ViewResult` a [`view_result_json`] was made of (what `brulion_views::edits` needs:
/// columns, rows with their cells, groups, the new row; a row's task is left out).
pub fn view_result_from_json(json: &Object) -> ViewResult {
    let mut out = ViewResult {
        kind: view_kind_of(&string_of(json, "kind")).unwrap_or(ViewKind::Table),
        total: usize::try_from(json.value("total").to_int()).unwrap_or(0),
        limited: json.value("limited").to_bool(),
        notice: string_of(json, "notice"),
        group_kind: string_of(json, "groupKind"),
        group_property: string_of(json, "groupProperty"),
        group_column: index_of(json.value("groupColumn")),
        date_column: index_of(json.value("dateColumn")),
        month: parse_iso_date(&string_of(json, "month")),
        ..ViewResult::default()
    };
    for c in json.value("columns").as_array().into_iter().flatten() {
        let Some(o) = c.as_object() else {
            continue;
        };
        out.columns.push(Column {
            id: string_of(o, "id"),
            label: string_of(o, "label"),
            kind: column_kind_of(&string_of(o, "kind")).unwrap_or(ColumnKind::Property),
            property: string_of(o, "property"),
            type_name: string_of(o, "type"),
            editable: o.value("editable").to_bool(),
            summary: string_of(o, "summary"),
            summary_label: string_of(o, "summaryLabel"),
            summary_text: string_of(o, "summaryText"),
            sort_key: string_of(o, "sortKey"),
        });
    }
    for r in json.value("rows").as_array().into_iter().flatten() {
        let Some(o) = r.as_object() else {
            continue;
        };
        let mut row = Row {
            path: string_of(o, "path"),
            block: index_of(o.value("blockIndex")),
            line: usize::try_from(o.value("line").to_int()).unwrap_or(0),
            own_end_line: usize::try_from(o.value("ownEndLine").to_int()).unwrap_or(0),
            title: string_of(o, "title"),
            cover: string_of(o, "cover"),
            cover_kind: string_of(o, "coverKind"),
            date: parse_iso_date(&string_of(o, "date")),
            group: index_of(o.value("group")),
            ..Row::default()
        };
        for cell in o.value("cells").as_array().into_iter().flatten() {
            let Some(c) = cell.as_object() else {
                continue;
            };
            row.cells.push(Cell {
                markdown: string_of(c, "markdown"),
                text: string_of(c, "text"),
                value: variant_of(c.value("value")),
                empty: c.value("empty").to_bool(),
                error: c.value("error").to_bool(),
                target: string_of(c, "target"),
            });
        }
        out.rows.push(row);
    }
    for g in json.value("groups").as_array().into_iter().flatten() {
        let Some(o) = g.as_object() else {
            continue;
        };
        out.groups.push(Group {
            key: string_of(o, "key"),
            label: string_of(o, "label"),
            value: string_of(o, "value"),
            rows: o
                .value("rows")
                .as_array()
                .into_iter()
                .flatten()
                .map(|m| usize::try_from(m.to_int()).unwrap_or(0))
                .collect(),
            summary_texts: o
                .value("summaryTexts")
                .as_array()
                .into_iter()
                .flatten()
                .map(Value::to_qstring)
                .collect(),
            droppable: o.value("droppable").to_bool(),
        });
    }
    if let Some(new_row) = json.value("newRow").as_object() {
        out.new_row.possible = new_row.value("possible").to_bool();
        out.new_row.task = new_row.value("task").to_bool();
        out.new_row.folder = string_of(new_row, "folder");
        out.new_row.tags = new_row
            .value("tags")
            .as_array()
            .into_iter()
            .flatten()
            .map(Value::to_qstring)
            .collect();
        for p in new_row.value("properties").as_array().into_iter().flatten() {
            if let Some(p) = p.as_object() {
                out.new_row
                    .properties
                    .push((string_of(p, "key"), string_of(p, "value")));
            }
        }
        out.new_row.task_page = string_of(new_row, "taskPage");
    }
    out
}

/// The view as plain text for the command line: a table of the cells' text (columns separated by
/// two blanks, a board's or a grouped table's groups as headings).
pub fn view_text(view: &Object) -> String {
    let empty = Vec::new();
    let undefined = Value::Undefined;
    let columns = view.value("columns").as_array().unwrap_or(&empty);
    let rows = view.value("rows").as_array().unwrap_or(&empty);
    let groups = view.value("groups").as_array().unwrap_or(&empty);
    let label_of = |c: &Value| c.get("label").to_qstring();
    let mut widths: Vec<usize> = columns.iter().map(|c| utf16_len(&label_of(c))).collect();
    let cell_text = |cell: &Value| -> String {
        let t = cell.get("text").to_qstring().replace('\n', " ");
        if utf16_len(&t) > 40 {
            format!("{}…", brulion_qt::left(&t, 39))
        } else {
            t
        }
    };
    for r in rows {
        let cells = r.get("cells").as_array().unwrap_or(&empty);
        for (i, cell) in cells.iter().enumerate().take(widths.len()) {
            widths[i] = widths[i].max(utf16_len(&cell_text(cell)));
        }
    }
    let line = |parts: &[String]| -> String {
        let mut out = String::new();
        for (i, part) in parts.iter().enumerate() {
            if i + 1 < parts.len() {
                out.push_str(part);
                let width = widths.get(i).copied().unwrap_or(0);
                out.push_str(&" ".repeat(width.saturating_sub(utf16_len(part))));
                out.push_str("  ");
            } else {
                out.push_str(part);
            }
        }
        format!("{}\n", crate::support::trimmed(&out))
    };
    let mut out = String::new();
    let header: Vec<String> = columns.iter().map(label_of).collect();
    out.push_str(&line(&header));
    let row_line = |r: &Value| -> String {
        let parts: Vec<String> = r
            .get("cells")
            .as_array()
            .unwrap_or(&empty)
            .iter()
            .map(cell_text)
            .collect();
        line(&parts)
    };
    if groups.is_empty() {
        for r in rows {
            out.push_str(&row_line(r));
        }
    } else {
        for g in groups {
            let members = g.get("rows").as_array().unwrap_or(&empty);
            out.push_str(&format!(
                "\n## {} ({})\n",
                g.get("label").to_qstring(),
                members.len()
            ));
            for m in members {
                out.push_str(&row_line(
                    rows.get(usize::try_from(m.to_int()).unwrap_or(0))
                        .unwrap_or(&undefined),
                ));
            }
        }
    }
    let mut summaries: Vec<String> = Vec::new();
    for c in columns {
        let text = c.get("summaryText").to_qstring();
        if !text.is_empty() {
            summaries.push(format!(
                "{} — {}: {text}",
                c.get("label").to_qstring(),
                c.get("summaryLabel").to_qstring()
            ));
        }
    }
    if !summaries.is_empty() {
        out.push('\n');
        out.push_str(&summaries.join("\n"));
        out.push('\n');
    }
    let notice = view.value("notice").to_qstring();
    if !notice.is_empty() {
        out.push('\n');
        out.push_str(&notice);
        out.push('\n');
    }
    out
}
