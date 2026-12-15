//! The types of a database view (view.h): what a query's or a base's rows look like as a table, a
//! board, a gallery, a calendar or a list.

use std::rc::Rc;
use std::sync::Arc;

use brulion_dataview::context::StatFn;
use brulion_dataview::{English, Translate};
use brulion_index::query::{DEFAULT_QUERY_LIMIT, QueryColumnKind, QueryType};
use brulion_markdown::Value;
use brulion_markdown::types::Task;
use jiff::civil::{Date, DateTime, Weekday};
use jiff::tz::TimeZone;

use crate::map::Coordinates;

/// How the rows are laid out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ViewKind {
    List,
    #[default]
    Table,
    Board,
    Gallery,
    Calendar,
    Map,
}

/// "list", "table", "board", "gallery", "calendar", "map".
pub fn view_kind_name(kind: ViewKind) -> &'static str {
    match kind {
        ViewKind::List => "list",
        ViewKind::Table => "table",
        ViewKind::Board => "board",
        ViewKind::Gallery => "gallery",
        ViewKind::Calendar => "calendar",
        ViewKind::Map => "map",
    }
}

/// What a column shows; the kinds of the query language (Title, Path, …, Property, Formula).
pub type ColumnKind = QueryColumnKind;

/// One column.
#[derive(Debug, Clone, PartialEq)]
pub struct Column {
    /// Stable within the view: "title", "status", "prop:koszt", "formula:Brutto"; Bases: the
    /// property as the base names it ("note.status", "file.name").
    pub id: String,
    /// The header (a label of the query or the base, else the name as written).
    pub label: String,
    pub kind: ColumnKind,
    /// Property: the key to write, as the notes spell it ("Budżet").
    pub property: String,
    /// How a cell is edited (the C++'s `type`): "text", "number", "checkbox", "date", "datetime",
    /// "list", "tags", "aliases" (page and block properties), "status", "priority", "taskdate" (a
    /// task's 📅 ⏳ 🛫); "" read-only (built-ins, formulas, maps).
    pub type_name: String,
    pub editable: bool,
    /// The summary function (`query_summary_function` names; Bases: its name).
    pub summary: String,
    /// Its name for the header ("Sum", translated; a Bases formula's name).
    pub summary_label: String,
    /// The summary of the rows shown ("" none).
    pub summary_text: String,
    /// What sorting by the column writes into the query (`sort:` names: "page", "due", a
    /// property); "" when the column cannot be sorted by (formulas, folders, sizes).
    pub sort_key: String,
}

impl Default for Column {
    fn default() -> Self {
        Column {
            id: String::new(),
            label: String::new(),
            kind: ColumnKind::Property,
            property: String::new(),
            type_name: String::new(),
            editable: false,
            summary: String::new(),
            summary_label: String::new(),
            summary_text: String::new(),
            sort_key: String::new(),
        }
    }
}

/// One cell.
#[derive(Debug, Clone, PartialEq)]
pub struct Cell {
    /// What it shows ("" empty).
    pub markdown: String,
    /// As plain text (summaries, CSV, accessibility).
    pub text: String,
    /// What its editor starts from (the C++'s `QVariant`): `String` (text, date "YYYY-MM-DD",
    /// datetime, status, priority names), `Double` (number), `Bool` (checkbox), `StringList`
    /// (list, tags, aliases); `Null`: empty.
    pub value: Value,
    pub empty: bool,
    /// A formula's message instead of a value.
    pub error: bool,
    /// Where an edit of this cell goes: the row's page ("") or its block ("block"); "" also for
    /// read-only cells.
    pub target: String,
}

impl Default for Cell {
    fn default() -> Self {
        Cell {
            markdown: String::new(),
            text: String::new(),
            value: Value::Null,
            empty: true,
            error: false,
            target: String::new(),
        }
    }
}

/// One row: a page, a block or a task (`block` set), with its cells (one per column).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Row {
    pub path: String,
    /// The block (index into the note's blocks); `None` for a page (the C++'s -1).
    pub block: Option<usize>,
    /// The block's first line (0-based); 0 for pages.
    pub line: usize,
    pub own_end_line: usize,
    pub task: Option<Arc<Task>>,
    /// The page's title.
    pub title: String,
    pub cells: Vec<Cell>,
    /// Gallery and board cards: the cover — a note's `banner` (or a Bases `image:` property),
    /// else its first picture: a vault path, an http(s) URL, or a colour "#rrggbb"; "" for none.
    pub cover: String,
    /// "file", "web", "color" or "".
    pub cover_kind: String,
    /// Calendar: the day it is on (the view's date column); `None` when it has none.
    pub date: Option<Date>,
    /// Its group (`ViewResult::groups`), `None` when ungrouped.
    pub group: Option<usize>,
    /// Map view: validated geographic coordinates extracted for this row (`None` if absent/invalid).
    pub coordinates: Option<Coordinates>,
    /// Map view: optional marker icon label/name (plain sanitized text).
    pub marker_icon: String,
    /// Map view: optional validated marker color (`#rrggbb` or semantic preset).
    pub marker_color: String,
}

/// A group of rows: a board's column, a grouped table's section.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Group {
    /// The query group's key ("" for the group without a value).
    pub key: String,
    /// Shown.
    pub label: String,
    /// What a card dropped here writes: a status or priority name, a property value as written,
    /// a date (YYYY-MM-DD); "" removes the property (the group without a value).
    pub value: String,
    /// Indices into `ViewResult::rows`, in order.
    pub rows: Vec<usize>,
    /// Per column: the group's summary ("" none).
    pub summary_texts: Vec<String>,
    /// Cards may be dropped here (the group is something an edit writes).
    pub droppable: bool,
}

/// What a new row ("+") becomes: a page in `folder` with `tags` and `properties` (the query's
/// equality filters, a board column's value), or — for a task view — a task on `task_page`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct NewRow {
    pub possible: bool,
    /// A task (written on `task_page`), else a page.
    pub task: bool,
    /// New pages go there ("" the notebook's folder for new pages).
    pub folder: String,
    /// Written in `tags:`.
    pub tags: Vec<String>,
    /// Key (as written) and value written.
    pub properties: Vec<(String, String)>,
    /// Task views: the page with the query.
    pub task_page: String,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct ViewResult {
    pub kind: ViewKind,
    /// What the rows are (the C++'s `type`).
    pub rows_type: QueryType,
    pub columns: Vec<Column>,
    pub rows: Vec<Row>,
    /// Grouped views and every board (in order).
    pub groups: Vec<Group>,
    /// Matches before the limit.
    pub total: usize,
    /// A note on what is shown differently ("Map views are shown as a table.").
    pub notice: String,
    /// Boards: what drops change — "status", "priority", "property", "date", "taskdate"; "" none
    /// (a group by page or tag).
    pub group_kind: String,
    /// "property" / "date" drops: the key written (as notes spell it).
    pub group_property: String,
    /// The column showing the group's value (the C++'s -1: `None`).
    pub group_column: Option<usize>,
    /// Calendars: the column the days come from (`None`: the journal date).
    pub date_column: Option<usize>,
    /// Calendars: the month shown (the first day).
    pub month: Option<Date>,
    pub new_row: NewRow,
    /// More rows match than are shown.
    pub limited: bool,
    /// Map view: optional initial zoom level from `defaultZoom`.
    pub map_default_zoom: Option<f64>,
    /// Map view: optional initial center from `defaultCenter`.
    pub map_default_center: Option<Coordinates>,
}

/// Extra context for building a view.
#[derive(Clone)]
pub struct ViewOptions {
    pub today: Date,
    /// Formulas' `date(now)`; `None`: today at 00:00 (the C++'s invalid `now`).
    pub now: Option<DateTime>,
    pub week_start: Weekday,
    /// The page showing the view (the query's page, the page embedding a base, or the .base file).
    pub current_path: String,
    /// A file's size and modification time (mtime and size columns, formulas' file.mtime).
    pub stat: Option<Rc<StatFn>>,
    /// Calendars: the month shown (any day of it); `None`: today's month.
    pub month: Option<Date>,
    /// Rows shown without a `limit:`.
    pub default_limit: usize,
    /// Where new pages go when the view names no folder (`VaultConfig::new_pages_folder`).
    pub new_pages_folder: String,
    /// The steps all formulas of one build may take (dataview's `max_steps`): past them each
    /// formula cell shows the message instead of a value.
    pub max_steps: i64,
    /// The zone local wall-clock times are in (modification times; the C++ uses the system's).
    pub time_zone: TimeZone,
    /// Texts for the user (R12; [`English`] without a catalog).
    pub translate: Rc<dyn Translate>,
}

impl Default for ViewOptions {
    fn default() -> Self {
        ViewOptions {
            today: Date::default(),
            now: None,
            week_start: Weekday::Monday,
            current_path: String::new(),
            stat: None,
            month: None,
            default_limit: DEFAULT_QUERY_LIMIT,
            new_pages_folder: String::new(),
            max_steps: 20_000_000,
            time_zone: TimeZone::UTC,
            translate: Rc::new(English),
        }
    }
}

/// The rows a calendar grid of `month` shows: from the first day of the week holding the 1st to 6
/// weeks later (`week_start`).
pub fn calendar_range(month: Date, week_start: Weekday) -> (Date, Date) {
    let first = month.first_of_month();
    let back = (first.weekday().to_monday_one_offset() - week_start.to_monday_one_offset() + 7) % 7;
    let from = brulion_dates::add_days(first, -i64::from(back)).unwrap_or(first);
    (from, brulion_dates::add_days(from, 41).unwrap_or(from))
}

impl std::fmt::Debug for ViewOptions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ViewOptions")
            .field("today", &self.today)
            .field("now", &self.now)
            .field("week_start", &self.week_start)
            .field("current_path", &self.current_path)
            .field("stat", &self.stat.is_some())
            .field("month", &self.month)
            .field("default_limit", &self.default_limit)
            .field("new_pages_folder", &self.new_pages_folder)
            .field("max_steps", &self.max_steps)
            .field("time_zone", &self.time_zone)
            .finish_non_exhaustive()
    }
}
