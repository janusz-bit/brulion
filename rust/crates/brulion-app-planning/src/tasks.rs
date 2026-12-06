//! `TaskListModel` (`tasklistmodel.h`): the vault's tasks for the Tasks view in sections —
//! overdue, today, tomorrow, this week, later, no date, done — with filters evaluated by the query
//! engine from the text in `query_text()` (so "Show as query" shows exactly what the list shows),
//! sorting, subtasks under their task, folding, collapsed sections, dependencies and time, and
//! incremental row updates: after an index change only the changed notes are evaluated again (a
//! `QueryCache`) and their tasks merged into the sorted list; rows then move, appear or disappear
//! as events and only the rows whose data changed get `Changed`.
//!
//! The model is a plain value (see `calendar`): its owner calls the setters, `index_changed()`,
//! `macros_changed()` and `host_changed()`, drives the debounce timer (`fire_refresh_timer()`) and
//! takes the signals as [`TaskListEvent`]s.
//!
//! Differences from the C++: a row (the C++'s roles) is a [`TaskListRow`]; `get(row)` is `row(r)`;
//! `rowOfKey` / "no such row" is `None`; the QML palette is a map of colour texts; the macros'
//! host is the model's `PlanningHost` (told with `macros_changed()` / `host_changed()`); the page
//! titles' collation is `brulion_text`'s (R3).

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

use brulion_dates::DateSpec;
use brulion_index::notecache::IndexFollower;
use brulion_index::query::{Query, QueryFilterKind, QueryItem, QuerySortKey, parse_query};
use brulion_index::tasktime::{TimeGroup, summarize_time};
use brulion_index::{QueryCache, SharedPath, TaskRef, VaultIndex, query_resolves_names};
use brulion_markdown::{
    MacroSpan, Palette, Priority, Reminder, Task, TaskStatus, subtask_progress,
};
use brulion_tr::tr;
use jiff::civil::{Date, DateTime, Weekday};

use crate::events::ModelEvent;
use crate::host::{PlanningHost, read_index};
use crate::util::{
    InlineOptions, MacroCallback, human_date, is_closed, iso_date, palette_from_map,
    parse_iso_date, plain_text, priority_name, query_value, render_inline, shift_days, status_name,
};

/// Section keys in display order.
pub const SECTION_KEYS: [&str; 7] = [
    "overdue", "today", "tomorrow", "thisWeek", "later", "noDate", "done",
];

const MAX_INCREMENTAL_OPS: usize = 400;

/// The translated label of a section.
pub fn section_label(key: &str) -> String {
    match key {
        "overdue" => tr!("brulion::planning::TaskListModel", "Overdue"),
        "today" => tr!("brulion::planning::TaskListModel", "Today"),
        "tomorrow" => tr!("brulion::planning::TaskListModel", "Tomorrow"),
        "thisWeek" => tr!("brulion::planning::TaskListModel", "This week"),
        "later" => tr!("brulion::planning::TaskListModel", "Later"),
        "noDate" => tr!("brulion::planning::TaskListModel", "No date"),
        "done" => tr!("brulion::planning::TaskListModel", "Done"),
        other => other.to_owned(),
    }
}

fn section_key(rank: usize) -> &'static str {
    SECTION_KEYS.get(rank).copied().unwrap_or("noDate")
}

/// Like the query engine: highest, high, medium, none, low, lowest.
fn priority_rank(p: Priority) -> i32 {
    match p {
        Priority::Highest => 0,
        Priority::High => 1,
        Priority::Medium => 2,
        Priority::None => 3,
        Priority::Low => 4,
        Priority::Lowest => 5,
    }
}

/// 0 (none) … 5 (highest).
fn priority_level(p: Priority) -> i32 {
    match p {
        Priority::None => 0,
        Priority::Lowest => 1,
        Priority::Low => 2,
        Priority::Medium => 3,
        Priority::High => 4,
        Priority::Highest => 5,
    }
}

/// The date an open task is filed under: the earlier of due and scheduled.
fn section_date(t: &Task) -> Option<DateSpec> {
    let mut d = t.due;
    if let Some(s) = t.scheduled
        && d.is_none_or(|due| brulion_dates::compare_date_specs(&s, &due).is_lt())
    {
        d = Some(s);
    }
    d
}

/// The sort date: the section date, else the start.
fn sort_date(t: &Task) -> Option<DateSpec> {
    section_date(t).or(t.start)
}

fn compare_optional_specs(a: Option<&DateSpec>, b: Option<&DateSpec>) -> std::cmp::Ordering {
    use std::cmp::Ordering::*;
    match (a, b) {
        (Some(a), Some(b)) => brulion_dates::compare_date_specs(a, b),
        (Some(_), None) => Less, // dated before undated
        (None, Some(_)) => Greater,
        (None, None) => Equal,
    }
}

/// The done section's date: the cancelled date of a cancelled task, else the done date, else the
/// cancelled one.
fn finished_date(t: &Task) -> Option<Date> {
    if t.status == TaskStatus::Cancelled && t.cancelled_date.is_some() {
        return t.cancelled_date;
    }
    t.done_date.or(t.cancelled_date)
}

fn folder_of(path: &str) -> &str {
    path.rfind('/').map_or("", |slash| &path[..slash])
}

/// Bare text words are safe in a query unless they look like syntax.
fn text_word(w: &str) -> String {
    let syntax = w.contains(':')
        || w.starts_with('-')
        || w.starts_with('#')
        || w.starts_with("[[")
        || w.starts_with("//")
        || w.contains('"')
        || w.contains('„')
        || w.contains('“')
        || w.contains('«');
    if !syntax {
        return w.to_owned();
    }
    format!("\"{}\"", w.replace('"', "'"))
}

fn task_key(path: &str, line: usize) -> String {
    format!("{path}:{line}")
}

/// `folder` without leading and trailing slashes.
fn without_slashes(folder: &str) -> String {
    folder.trim_matches('/').to_owned()
}

/// A filter choice (tag, folder, page) for the menus.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    /// What the filter takes.
    pub value: String,
    /// What the menu shows.
    pub label: String,
    /// The tasks with it.
    pub count: usize,
    /// Pages: the folder of the page.
    pub folder: String,
}

/// A TasksFilterBar palette row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaletteChoice {
    pub title: String,
    pub subtitle: String,
    pub icon: String,
    pub value: String,
}

/// A non-empty section: `{ key, label, count, collapsed }`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SectionInfo {
    pub key: &'static str,
    pub label: String,
    pub count: usize,
    pub collapsed: bool,
}

/// One row of [`TaskListModel::time_summary`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimeRowView {
    pub key: String,
    pub label: String,
    pub seconds: i64,
    /// "1 h 05 min".
    pub duration: String,
    pub tasks: usize,
    pub path: String,
    pub line: Option<usize>,
}

/// The time clocked on the listed tasks.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TimeSummaryView {
    pub rows: Vec<TimeRowView>,
    pub total: i64,
    pub total_label: String,
    pub tasks: usize,
}

/// The roles of the model (`TaskListModel::Role`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TaskRole {
    RowType,
    Section,
    SectionLabel,
    SectionCount,
    Collapsed,
    Key,
    Text,
    Html,
    Status,
    Path,
    Line,
    PageTitle,
    Folder,
    IsJournal,
    Due,
    DueLabel,
    Overdue,
    Scheduled,
    ScheduledLabel,
    Start,
    StartLabel,
    Recurrence,
    RecurrenceLabel,
    Priority,
    PriorityName,
    Tags,
    ReminderLabel,
    ReminderAlarm,
    ReminderSpec,
    DoneDate,
    Created,
    Blocked,
    BlockedBy,
    BlockedById,
    BlockingCount,
    DependencyProblem,
    Progress,
    ProgressComplete,
    TimeLabel,
    ClockRunning,
    Depth,
    SubtaskCount,
    Folded,
    SectionRange,
}

impl TaskRole {
    /// The role's name in QML (`roleNames()`).
    pub fn name(self) -> &'static str {
        match self {
            TaskRole::RowType => "rowType",
            TaskRole::Section => "section",
            TaskRole::SectionLabel => "sectionLabel",
            TaskRole::SectionCount => "sectionCount",
            TaskRole::Collapsed => "collapsed",
            TaskRole::Key => "key",
            TaskRole::Text => "text",
            TaskRole::Html => "html",
            TaskRole::Status => "status",
            TaskRole::Path => "path",
            TaskRole::Line => "line",
            TaskRole::PageTitle => "pageTitle",
            TaskRole::Folder => "folder",
            TaskRole::IsJournal => "isJournal",
            TaskRole::Due => "due",
            TaskRole::DueLabel => "dueLabel",
            TaskRole::Overdue => "overdue",
            TaskRole::Scheduled => "scheduled",
            TaskRole::ScheduledLabel => "scheduledLabel",
            TaskRole::Start => "start",
            TaskRole::StartLabel => "startLabel",
            TaskRole::Recurrence => "recurrence",
            TaskRole::RecurrenceLabel => "recurrenceLabel",
            TaskRole::Priority => "priority",
            TaskRole::PriorityName => "priorityName",
            TaskRole::Tags => "tags",
            TaskRole::ReminderLabel => "reminderLabel",
            TaskRole::ReminderAlarm => "reminderAlarm",
            TaskRole::ReminderSpec => "reminderSpec",
            TaskRole::DoneDate => "doneDate",
            TaskRole::Created => "created",
            TaskRole::Blocked => "blocked",
            TaskRole::BlockedBy => "blockedBy",
            TaskRole::BlockedById => "blockedById",
            TaskRole::BlockingCount => "blockingCount",
            TaskRole::DependencyProblem => "dependencyProblem",
            TaskRole::Progress => "progress",
            TaskRole::ProgressComplete => "progressComplete",
            TaskRole::TimeLabel => "timeLabel",
            TaskRole::ClockRunning => "clockRunning",
            TaskRole::Depth => "depth",
            TaskRole::SubtaskCount => "subtaskCount",
            TaskRole::Folded => "folded",
            TaskRole::SectionRange => "sectionRange",
        }
    }
}

/// Every role of one row: a section header or a task (the headers' task fields are empty).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TaskListRow {
    /// "header" | "task".
    pub row_type: String,
    pub section: String,
    pub section_label: String,
    pub section_count: usize,
    pub collapsed: bool,
    /// "path:line"; headers: "header:<section>".
    pub key: String,
    /// Plain text.
    pub text: String,
    /// Escaped rich text: links and tags clickable (`page:` / `tag:` URLs).
    pub html: String,
    pub status: String,
    pub path: String,
    pub line: usize,
    pub page_title: String,
    pub folder: String,
    pub is_journal: bool,
    /// "YYYY-MM-DD[ HH:mm]".
    pub due: String,
    pub due_label: String,
    pub overdue: bool,
    pub scheduled: String,
    pub scheduled_label: String,
    pub start: String,
    pub start_label: String,
    /// Canonical.
    pub recurrence: String,
    /// In the UI language.
    pub recurrence_label: String,
    /// 0 = none … 5 = highest.
    pub priority: i32,
    pub priority_name: String,
    pub tags: Vec<String>,
    /// The next reminder in the block ("jutro 09:00").
    pub reminder_label: String,
    pub reminder_alarm: bool,
    /// That reminder as the index reads it, "YYYY-MM-DD HH:mm".
    pub reminder_spec: String,
    pub done_date: String,
    pub created: String,
    pub blocked: bool,
    /// The text of an open task it waits for.
    pub blocked_by: String,
    pub blocked_by_id: String,
    pub blocking_count: usize,
    /// "missing" | "cycle" | "".
    pub dependency_problem: String,
    /// "3/5" of its subtasks, "" without.
    pub progress: String,
    pub progress_complete: bool,
    /// "1 h 05 min + od 10:00", "" without.
    pub time_label: String,
    pub clock_running: bool,
    pub depth: usize,
    pub subtask_count: usize,
    pub folded: bool,
    /// The days the section covers (Today's, Tomorrow's, This week's), "" for the others.
    pub section_range: String,
}

/// What the model tells its owner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TaskListEvent {
    Model(ModelEvent<TaskRole>),
    VaultIndexChanged,
    HostChanged,
    TodayChanged,
    WeekStartChanged,
    LocaleChanged,
    PaletteChanged,
    FiltersChanged,
    SortKeyChanged,
    NestSubtasksChanged,
    CollapsedSectionsChanged,
    CountsChanged,
    RefreshDelayChanged,
    ActiveChanged,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SortMode {
    ByDue,
    ByPriority,
    ByCreated,
    ByPage,
}

struct Item {
    task_ref: TaskRef,
    /// "path:line".
    key: String,
    /// The rebuild that made the item.
    built: u64,
    section: &'static str,
    page_title: String,
    folder: String,
    is_journal: bool,
    tags: Vec<String>,
    reminder: Option<Reminder>,
    blocked: bool,
    blocked_by: String,
    blocked_by_id: String,
    blocking_count: usize,
    dependency_problem: &'static str,
    progress_done: usize,
    progress_total: usize,
    /// Block indices of the task's ancestors that are tasks, the nearest first.
    task_ancestors: Vec<usize>,
    section_rank: usize,
    finished: Option<Date>,
    priority: i32,
    date: Option<DateSpec>,
    /// The rank of `page_title` in `compare_names` order.
    title: usize,
    html: RefCell<Option<String>>,
    shows_macro: Cell<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Row {
    header: bool,
    section: &'static str,
    item: Option<usize>,
    depth: usize,
    subtasks: usize,
    section_count: usize,
    folded: bool,
    collapsed: bool,
}

impl Row {
    fn task(section: &'static str, item: usize, depth: usize) -> Self {
        Row {
            header: false,
            section,
            item: Some(item),
            depth,
            subtasks: 0,
            section_count: 0,
            folded: false,
            collapsed: false,
        }
    }
}

/// Which rows `rebuild_rows` signals as changed besides those whose own fields changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ItemsChanged {
    /// No item was made again (a fold, a collapsed section).
    None,
    /// The items made by this rebuild.
    Fresh,
    /// Every row (the rich text of every task may differ).
    All,
}

/// The model of the Tasks view.
pub struct TaskListModel {
    host: Rc<dyn PlanningHost>,
    macros_stale: bool,
    today_text: String,
    today: Option<Date>,
    week_start: i32,
    locale: String,
    palette_map: HashMap<String, String>,
    palette: Palette,
    tag: String,
    page: String,
    folder: String,
    priority: String,
    status: String,
    text: String,
    sort: String,
    collapsed: Vec<String>,
    query: Rc<RefCell<QueryCache>>,
    follower: IndexFollower,
    title_keys: HashMap<String, String>,
    title_rank: HashMap<String, usize>,
    sort_mode: SortMode,
    items: Vec<Item>,
    nest_subtasks: bool,
    layout: Vec<Row>,
    folded: HashMap<String, String>,
    section_counts: HashMap<&'static str, usize>,
    rows: Vec<Row>,
    row_keys: Vec<String>,
    row_of_key: HashMap<String, usize>,
    total: usize,
    open: usize,
    overdue: usize,
    today_count: usize,
    vault_tasks: usize,
    items_of_note: HashMap<String, usize>,
    build_serial: u64,
    render_serial: u64,
    render_version: i64,
    rebuilds: i32,
    refresh_delay: i32,
    refresh_timer_active: bool,
    completing: bool,
    rebuild_pending: bool,
    active: bool,
    stale: bool,
    events: Vec<TaskListEvent>,
}

impl std::fmt::Debug for TaskListModel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TaskListModel")
            .field("rows", &self.rows.len())
            .field("tasks", &self.items.len())
            .finish()
    }
}

impl TaskListModel {
    /// An empty model over `host`'s index; set the properties, then `vault_index_changed()` (or
    /// `refresh()`) builds the rows — like a model the QML creates and binds.
    pub fn new(host: Rc<dyn PlanningHost>) -> Self {
        TaskListModel {
            host,
            macros_stale: false,
            today_text: String::new(),
            today: None,
            week_start: 0,
            locale: "pl".to_owned(),
            palette_map: HashMap::new(),
            palette: Palette::default(),
            tag: String::new(),
            page: String::new(),
            folder: String::new(),
            priority: String::new(),
            status: "all".to_owned(),
            text: String::new(),
            sort: "due".to_owned(),
            collapsed: vec!["done".to_owned()],
            query: Rc::new(RefCell::new(QueryCache::new())),
            follower: IndexFollower::default(),
            title_keys: HashMap::new(),
            title_rank: HashMap::new(),
            sort_mode: SortMode::ByDue,
            items: Vec::new(),
            nest_subtasks: true,
            layout: Vec::new(),
            folded: HashMap::new(),
            section_counts: HashMap::new(),
            rows: Vec::new(),
            row_keys: Vec::new(),
            row_of_key: HashMap::new(),
            total: 0,
            open: 0,
            overdue: 0,
            today_count: 0,
            vault_tasks: 0,
            items_of_note: HashMap::new(),
            build_serial: 0,
            render_serial: 0,
            render_version: -1,
            rebuilds: 0,
            refresh_delay: 150,
            refresh_timer_active: false,
            completing: false,
            rebuild_pending: false,
            active: true,
            stale: false,
            events: Vec::new(),
        }
    }

    /// The signals since the last call, in order.
    pub fn take_events(&mut self) -> Vec<TaskListEvent> {
        std::mem::take(&mut self.events)
    }

    fn emit(&mut self, e: TaskListEvent) {
        self.events.push(e);
    }

    fn emit_model(&mut self, e: ModelEvent<TaskRole>) {
        self.events.push(TaskListEvent::Model(e));
    }

    fn read<R>(&self, f: impl FnOnce(Option<&VaultIndex>) -> R) -> R {
        read_index(&*self.host, f)
    }

    // ---- QQmlParserStatus ---------------------------------------------------------------

    /// `classBegin()`: properties set until `component_complete()` rebuild once, at the end.
    pub fn class_begin(&mut self) {
        self.completing = true;
    }

    pub fn component_complete(&mut self) {
        self.completing = false;
        if self.rebuild_pending {
            self.rebuild();
        }
    }

    fn request_rebuild(&mut self) {
        if self.completing {
            self.rebuild_pending = true;
        } else {
            self.rebuild();
        }
    }

    // ---- statics ------------------------------------------------------------------------

    /// The date an open task is filed under (see `section_of`): the earlier of due and
    /// scheduled, else `reminder`, else a start date after `today`; `None` when it has none.
    pub fn filing_date(task: &Task, today: Date, reminder: Option<Date>) -> Option<Date> {
        if let Some(dated) = section_date(task) {
            return Some(dated.date);
        }
        if reminder.is_some() {
            return reminder;
        }
        match task.start {
            Some(start) if start.date > today => Some(start.date),
            _ => None,
        }
    }

    /// The reminder of a block that counts on `today`: the earliest on or after `today`, else the
    /// first of them (all are in the past); `None` without reminders.
    pub fn next_reminder(reminders: &[Reminder], today: Date) -> Option<Reminder> {
        let mut next: Option<&Reminder> = None;
        for r in reminders {
            let take = match next {
                None => true,
                Some(n) => {
                    (n.at.date < today && r.at.date >= today)
                        || (r.at.date >= today
                            && brulion_dates::compare_date_specs(&r.at, &n.at).is_lt())
                }
            };
            if take {
                next = Some(r);
            }
        }
        next.cloned()
    }

    /// The section of a task for `today` (keys as `SECTION_KEYS`); `reminder` is the date of the
    /// block's next reminder (used when the task has no due / scheduled date).
    pub fn section_of(
        task: &Task,
        today: Date,
        week_start: Weekday,
        reminder: Option<Date>,
    ) -> &'static str {
        if is_closed(task.status) {
            return "done";
        }
        if task.due.is_some_and(|d| d.date < today) {
            return "overdue";
        }
        let Some(date) = Self::filing_date(task, today, reminder) else {
            return "noDate";
        };
        if date <= today {
            return "today";
        }
        if date == shift_days(today, 1) {
            return "tomorrow";
        }
        if date <= brulion_dates::end_of_week(today, week_start).unwrap_or(Date::MAX) {
            return "thisWeek";
        }
        "later"
    }

    // ---- rows ---------------------------------------------------------------------------

    pub fn row_count(&self) -> usize {
        self.rows.len()
    }

    /// Row of the task "path:line", `None` when not listed.
    pub fn row_of_key(&self, key: &str) -> Option<usize> {
        self.row_of_key.get(key).copied()
    }

    /// Every role of row `r` (`get(row)`); `None` past the end.
    pub fn row(&self, r: usize) -> Option<TaskListRow> {
        let row = self.rows.get(r)?;
        if row.header {
            return Some(self.section_row(row.section));
        }
        let item = self.items.get(row.item?)?;
        let mut out = self.task_row(item);
        out.section = row.section.to_owned();
        out.section_label = section_label(row.section);
        out.section_count = self.section_counts.get(row.section).copied().unwrap_or(0);
        out.depth = row.depth;
        out.subtask_count = row.subtasks;
        out.folded = row.folded;
        Some(out)
    }

    fn section_row(&self, section: &'static str) -> TaskListRow {
        TaskListRow {
            row_type: "header".to_owned(),
            section: section.to_owned(),
            section_label: section_label(section),
            section_count: self.section_counts.get(section).copied().unwrap_or(0),
            collapsed: self.collapsed.iter().any(|c| c == section),
            section_range: self.section_range(section),
            key: format!("header:{section}"),
            ..TaskListRow::default()
        }
    }

    /// The days `section` covers ("" when it covers no fixed days).
    fn section_range(&self, section: &str) -> String {
        let today = self.current_day();
        let loc = brulion_dates::ui_locale_or(&self.locale);
        let day = |d: Date| brulion_dates::format_date_short(d, loc, Some(i32::from(today.year())));
        match section {
            "today" => day(today),
            "tomorrow" => day(shift_days(today, 1)),
            "thisWeek" => {
                // (From the day after tomorrow to the week's end: one day when that is all.)
                let from = shift_days(today, 2);
                let to =
                    brulion_dates::end_of_week(today, self.week_start_day()).unwrap_or(Date::MAX);
                if from >= to {
                    day(to)
                } else {
                    format!("{} – {}", day(from), day(to))
                }
            }
            _ => String::new(),
        }
    }

    fn task_row(&self, item: &Item) -> TaskListRow {
        let t = &item.task_ref.task;
        let today = self.current_day();
        let loc = brulion_dates::ui_locale_or(&self.locale);
        let label = |spec: &Option<DateSpec>| {
            spec.as_ref()
                .map(|s| human_date(s, loc, today))
                .unwrap_or_default()
        };
        let recurrence_label = if t.recurrence.is_empty() {
            String::new()
        } else if let Some(rule) = brulion_dates::parse_recurrence(&t.recurrence) {
            brulion_dates::format_recurrence(&rule, loc)
        } else {
            t.recurrence.clone()
        };
        TaskListRow {
            row_type: "task".to_owned(),
            section: item.section.to_owned(),
            key: item.key.clone(),
            text: plain_text(&t.text),
            html: self.html_of(item),
            status: status_name(t.status).to_owned(),
            path: item.task_ref.path.to_string(),
            line: t.line,
            page_title: item.page_title.clone(),
            folder: item.folder.clone(),
            is_journal: item.is_journal,
            due: t.due.map(|d| d.to_string()).unwrap_or_default(),
            due_label: label(&t.due),
            overdue: !is_closed(t.status) && t.due.is_some_and(|d| d.date < today),
            scheduled: t.scheduled.map(|d| d.to_string()).unwrap_or_default(),
            scheduled_label: label(&t.scheduled),
            start: t.start.map(|d| d.to_string()).unwrap_or_default(),
            start_label: label(&t.start),
            recurrence: t.recurrence.clone(),
            recurrence_label,
            priority: priority_level(t.priority),
            priority_name: priority_name(t.priority).to_owned(),
            tags: item.tags.clone(),
            reminder_label: item
                .reminder
                .as_ref()
                .map(|r| human_date(&r.at, loc, today))
                .unwrap_or_default(),
            reminder_alarm: item.reminder.as_ref().is_some_and(|r| r.alarm),
            reminder_spec: item
                .reminder
                .as_ref()
                .map(|r| r.at.to_string())
                .unwrap_or_default(),
            done_date: iso_date(finished_date(t)),
            created: iso_date(t.created),
            blocked: item.blocked,
            blocked_by: item.blocked_by.clone(),
            blocked_by_id: item.blocked_by_id.clone(),
            blocking_count: item.blocking_count,
            dependency_problem: item.dependency_problem.to_owned(),
            progress: if item.progress_total > 0 {
                format!("{}/{}", item.progress_done, item.progress_total)
            } else {
                String::new()
            },
            progress_complete: item.progress_total > 0 && item.progress_done >= item.progress_total,
            time_label: brulion_markdown::task_time_label(t.clocked_seconds, t.clock_start, loc),
            clock_running: t.clock_start.is_some(),
            ..TaskListRow::default()
        }
    }

    /// The item's rich text (HtmlRole), rendered once, its macros as the host shows them.
    fn html_of(&self, item: &Item) -> String {
        if let Some(html) = item.html.borrow().as_ref() {
            return html.clone();
        }
        let html = self.render_item(item);
        *item.html.borrow_mut() = Some(html.clone());
        html
    }

    fn render_item(&self, item: &Item) -> String {
        item.shows_macro.set(false);
        let host: &dyn PlanningHost = &*self.host;
        let path = item.task_ref.path.to_string();
        let macro_view: Option<MacroCallback<'_>> = if host.renders_macros() {
            // What the host computed for the task's note ("…" until then): rendering never
            // waits.
            let shows = &item.shows_macro;
            let path = path.clone();
            let callback: MacroCallback<'_> = Rc::new(move |span: &MacroSpan| {
                shows.set(true);
                host.macro_view(span, &path)
            });
            Some(callback)
        } else {
            None
        };
        let icon: Rc<dyn Fn(&str) -> bool + '_> =
            Rc::new(move |name: &str| host.has_app_icon(name));
        let options = InlineOptions {
            macro_view,
            has_app_icon: Some(icon),
        };
        let today = self.current_day();
        let loc = brulion_dates::ui_locale_or(&self.locale);
        self.read(|index| {
            render_inline(
                index,
                &item.task_ref.task.text,
                &path,
                today,
                loc,
                &self.palette,
                &options,
            )
        })
    }

    /// `EditorHost::macrosChanged`: the rendered rows that show a macro, again (when active).
    pub fn macros_changed(&mut self) {
        self.macros_stale = !self.active;
        if self.macros_stale {
            return;
        }
        let mut changed = Vec::new();
        for item in &self.items {
            if item.html.borrow().is_none() || !item.shows_macro.get() {
                continue;
            }
            let before = item.html.borrow().clone().unwrap_or_default();
            let after = self.render_item(item);
            *item.html.borrow_mut() = Some(after.clone());
            if after == before {
                continue;
            }
            if let Some(&row) = self.row_of_key.get(&item.key) {
                changed.push(row);
            }
        }
        for row in changed {
            self.emit_model(ModelEvent::Changed {
                first: row,
                last: row,
                roles: vec![TaskRole::Html],
            });
        }
    }

    /// The host (or what it renders) was replaced: rows rendered before show the new macros when
    /// asked again (`setHost`).
    pub fn host_changed(&mut self) {
        self.emit(TaskListEvent::HostChanged);
        let mut any = false;
        for item in &self.items {
            any = any || item.html.borrow().is_some();
            *item.html.borrow_mut() = None;
        }
        if any && !self.rows.is_empty() {
            self.emit_model(ModelEvent::Changed {
                first: 0,
                last: self.rows.len() - 1,
                roles: vec![TaskRole::Html],
            });
        }
    }

    // ---- properties ---------------------------------------------------------------------

    /// The open vault's index changed (a new index per vault, none while closed).
    pub fn vault_index_changed(&mut self) {
        self.emit(TaskListEvent::VaultIndexChanged);
        self.request_rebuild();
    }

    pub fn today_text(&self) -> &str {
        &self.today_text
    }

    /// Today ("YYYY-MM-DD"); "" follows the host's clock.
    pub fn set_today(&mut self, today: &str) {
        if self.today_text == today {
            return;
        }
        self.today_text = today.to_owned();
        self.today = parse_iso_date(today);
        self.emit(TaskListEvent::TodayChanged);
        self.request_rebuild();
    }

    pub fn week_start(&self) -> i32 {
        self.week_start
    }

    /// The first weekday for "This week" (1 = Monday … 7 = Sunday); 0 = the vault's setting.
    pub fn set_week_start(&mut self, week_start: i32) {
        let w = if week_start == 0 {
            0
        } else {
            i32::from(
                brulion_dates::sanitize_week_start(i64::from(week_start)).to_monday_one_offset(),
            )
        };
        if self.week_start == w {
            return;
        }
        self.week_start = w;
        self.emit(TaskListEvent::WeekStartChanged);
        self.request_rebuild();
    }

    pub fn locale(&self) -> &str {
        &self.locale
    }

    pub fn set_locale(&mut self, locale: &str) {
        if self.locale == locale {
            return;
        }
        self.locale = locale.to_owned();
        self.emit(TaskListEvent::LocaleChanged);
        for item in &self.items {
            *item.html.borrow_mut() = None;
        }
        if !self.rows.is_empty() {
            self.emit_model(ModelEvent::Changed {
                first: 0,
                last: self.rows.len() - 1,
                roles: Vec::new(),
            });
        }
    }

    /// The renderer's colours (see `util::palette_from_map`).
    pub fn set_palette(&mut self, palette: HashMap<String, String>) {
        if self.palette_map == palette {
            return;
        }
        self.palette = palette_from_map(&palette);
        self.palette_map = palette;
        self.emit(TaskListEvent::PaletteChanged);
        for item in &self.items {
            *item.html.borrow_mut() = None;
        }
        if !self.rows.is_empty() {
            self.emit_model(ModelEvent::Changed {
                first: 0,
                last: self.rows.len() - 1,
                roles: vec![TaskRole::Html],
            });
        }
    }

    fn filters_edited(&mut self) {
        self.emit(TaskListEvent::FiltersChanged);
        self.request_rebuild();
    }

    pub fn tag_filter(&self) -> &str {
        &self.tag
    }

    pub fn set_tag_filter(&mut self, tag: &str) {
        let mut t = tag.trim();
        t = t.strip_prefix('#').unwrap_or(t);
        let inner;
        if t.starts_with("[[") && t.ends_with("]]") && t.len() >= 4 {
            inner = t[2..t.len() - 2].trim();
            t = inner;
        }
        let lower = brulion_util::unicode::to_lower(t);
        if self.tag == lower {
            return;
        }
        self.tag = lower;
        self.filters_edited();
    }

    pub fn page_filter(&self) -> &str {
        &self.page
    }

    /// A page path.
    pub fn set_page_filter(&mut self, path: &str) {
        let p = path.trim();
        if self.page == p {
            return;
        }
        self.page = p.to_owned();
        self.filters_edited();
    }

    pub fn folder_filter(&self) -> &str {
        &self.folder
    }

    /// A path prefix.
    pub fn set_folder_filter(&mut self, folder: &str) {
        let f = without_slashes(folder.trim());
        if self.folder == f {
            return;
        }
        self.folder = f;
        self.filters_edited();
    }

    pub fn priority_filter(&self) -> &str {
        &self.priority
    }

    /// "" | "highest" … "lowest" | "none".
    pub fn set_priority_filter(&mut self, priority: &str) {
        let known = ["highest", "high", "medium", "low", "lowest", "none"];
        let p = if known.contains(&priority) {
            priority
        } else {
            ""
        };
        if self.priority == p {
            return;
        }
        self.priority = p.to_owned();
        self.filters_edited();
    }

    pub fn status_filter(&self) -> &str {
        &self.status
    }

    /// "all" | "open" | "todo" | "doing" | "deferred" | "done" | "cancelled".
    pub fn set_status_filter(&mut self, status: &str) {
        let known = [
            "all",
            "open",
            "todo",
            "doing",
            "deferred",
            "done",
            "cancelled",
        ];
        let s = if known.contains(&status) {
            status
        } else {
            "all"
        };
        if self.status == s {
            return;
        }
        self.status = s.to_owned();
        self.filters_edited();
    }

    pub fn text_filter(&self) -> &str {
        &self.text
    }

    /// Words, case- and diacritic-insensitive.
    pub fn set_text_filter(&mut self, text: &str) {
        let t = text.split_whitespace().collect::<Vec<_>>().join(" ");
        if self.text == t {
            return;
        }
        self.text = t;
        self.filters_edited();
    }

    pub fn sort_key(&self) -> &str {
        &self.sort
    }

    /// "due" (default) | "priority" | "page" | "created".
    pub fn set_sort_key(&mut self, key: &str) {
        let known = ["due", "priority", "page", "created"];
        let k = if known.contains(&key) { key } else { "due" };
        if self.sort == k {
            return;
        }
        self.sort = k.to_owned();
        self.emit(TaskListEvent::SortKeyChanged);
        self.emit(TaskListEvent::FiltersChanged); // queryText has the sort
        self.request_rebuild();
    }

    /// Any filter set (the "clear filters" button).
    pub fn filtered(&self) -> bool {
        !self.tag.is_empty()
            || !self.page.is_empty()
            || !self.folder.is_empty()
            || !self.priority.is_empty()
            || self.status != "all"
            || !self.text.is_empty()
    }

    pub fn nest_subtasks(&self) -> bool {
        self.nest_subtasks
    }

    /// Subtasks under the task they belong to; false: a flat list.
    pub fn set_nest_subtasks(&mut self, nest: bool) {
        if self.nest_subtasks == nest {
            return;
        }
        self.nest_subtasks = nest;
        self.emit(TaskListEvent::NestSubtasksChanged);
        if self.completing {
            self.rebuild_pending = true;
            return;
        }
        self.read_layout();
        self.rebuild_rows(ItemsChanged::None);
        self.emit(TaskListEvent::CountsChanged);
    }

    pub fn collapsed_sections(&self) -> &[String] {
        &self.collapsed
    }

    /// The keys of collapsed sections (default `["done"]`).
    pub fn set_collapsed_sections(&mut self, keys: &[&str]) {
        let keys: Vec<String> = keys.iter().map(|k| (*k).to_owned()).collect();
        if self.collapsed == keys {
            return;
        }
        self.collapsed = keys;
        self.emit(TaskListEvent::CollapsedSectionsChanged);
        self.rebuild_rows(ItemsChanged::None);
        self.emit(TaskListEvent::CountsChanged);
    }

    /// Collapse / expand a section.
    pub fn toggle_section(&mut self, key: &str) {
        let mut keys: Vec<String> = self.collapsed.clone();
        if keys.iter().any(|k| k == key) {
            keys.retain(|k| k != key);
        } else {
            keys.push(key.to_owned());
        }
        let refs: Vec<&str> = keys.iter().map(String::as_str).collect();
        self.set_collapsed_sections(&refs);
    }

    /// Fold / unfold the subtasks of the task "path:line" (a task without listed subtasks:
    /// nothing).
    pub fn toggle_subtasks(&mut self, key: &str) {
        let folded = !self.folded.contains_key(key);
        self.set_subtasks_folded(key, folded);
    }

    pub fn set_subtasks_folded(&mut self, key: &str, folded: bool) {
        if self.folded.contains_key(key) == folded {
            return;
        }
        if !folded {
            self.folded.remove(key);
        } else {
            let found = self.layout.iter().find(|row| {
                row.item
                    .is_some_and(|i| self.items.get(i).is_some_and(|it| it.key == key))
            });
            let Some(task) = found else { return };
            if task.subtasks == 0 {
                return;
            }
            let text = plain_text(&self.items[task.item.unwrap_or(0)].task_ref.task.text);
            self.folded.insert(key.to_owned(), text);
        }
        self.rebuild_rows(ItemsChanged::None); // (the rows that stay get Changed: the task's folded role)
    }

    /// Removes every filter (the sort stays).
    pub fn clear_filters(&mut self) {
        if !self.filtered() {
            return;
        }
        self.tag.clear();
        self.page.clear();
        self.folder.clear();
        self.priority.clear();
        self.status = "all".to_owned();
        self.text.clear();
        self.filters_edited();
    }

    pub fn refresh_delay(&self) -> i32 {
        self.refresh_delay
    }

    /// The debounce of rebuilds after index changes, ms (default 150).
    pub fn set_refresh_delay(&mut self, msec: i32) {
        let msec = msec.max(0);
        if self.refresh_delay == msec {
            return;
        }
        self.refresh_delay = msec;
        self.emit(TaskListEvent::RefreshDelayChanged);
    }

    pub fn is_active(&self) -> bool {
        self.active
    }

    /// The rows follow the index (false: an index change only marks them stale; they are computed
    /// again when this is true again — a hidden view).
    pub fn set_active(&mut self, active: bool) {
        if self.active == active {
            return;
        }
        self.active = active;
        self.emit(TaskListEvent::ActiveChanged);
        if !self.active {
            // A rebuild on its way waits for the view to be shown.
            if self.refresh_timer_active {
                self.refresh_timer_active = false;
                self.stale = true;
            }
            return;
        }
        // What changed while hidden, at once: the view shown again shows it in its first frame.
        if self.stale && !self.completing {
            self.rebuild();
        }
        if self.macros_stale {
            self.macros_changed();
        }
    }

    /// An index change came while inactive: the rows are computed when the model is active again.
    pub fn is_stale(&self) -> bool {
        self.stale
    }

    /// Rebuilds that evaluated the query (tests: a change without tasks computes nothing).
    pub fn rebuild_count(&self) -> i32 {
        self.rebuilds
    }

    /// The `QueryCache` the model evaluates its query with (default: its own). Widgets keep one
    /// across the models they create per publish. Set it before the model builds.
    pub fn set_query_cache(&mut self, cache: Rc<RefCell<QueryCache>>) {
        self.query = cache;
        self.follower.reset();
    }

    pub fn total_count(&self) -> usize {
        self.total
    }

    pub fn open_count(&self) -> usize {
        self.open
    }

    pub fn overdue_count(&self) -> usize {
        self.overdue
    }

    pub fn today_count(&self) -> usize {
        self.today_count
    }

    /// Tasks in the whole vault (no filters) — distinguishes "no tasks" from "none match".
    pub fn vault_task_count(&self) -> usize {
        self.vault_tasks
    }

    /// The non-empty sections, in order.
    pub fn sections(&self) -> Vec<SectionInfo> {
        SECTION_KEYS
            .iter()
            .filter_map(|&key| {
                let count = self.section_counts.get(key).copied().unwrap_or(0);
                (count > 0).then(|| SectionInfo {
                    key,
                    label: section_label(key),
                    count,
                    collapsed: self.collapsed.iter().any(|c| c == key),
                })
            })
            .collect()
    }

    // ---- the query ----------------------------------------------------------------------

    fn page_query_value(&self, index: Option<&VaultIndex>, path: &str) -> String {
        // The title reads best; use it when it resolves back to the same page, else the path.
        let mut p = path;
        if p.len() >= 3
            && p.is_char_boundary(p.len() - 3)
            && p[p.len() - 3..].eq_ignore_ascii_case(".md")
        {
            p = &p[..p.len() - 3];
        }
        let title = p.rsplit('/').next().unwrap_or(p);
        let resolves = index
            .and_then(|i| i.resolve_link(title, ""))
            .is_some_and(|r| &*r == path);
        query_value(if resolves { title } else { p })
    }

    fn query_text_with(&self, index: Option<&VaultIndex>) -> String {
        let mut parts: Vec<String> = vec!["type:tasks".to_owned()];
        if self.status != "all" {
            parts.push(format!("status:{}", self.status));
        }
        if !self.tag.is_empty() {
            parts.push(format!("tag:{}", query_value(&self.tag)));
        }
        if !self.page.is_empty() {
            parts.push(format!("page:{}", self.page_query_value(index, &self.page)));
        }
        if !self.folder.is_empty() {
            parts.push(format!(
                "path:{}",
                query_value(&format!("{}/", self.folder))
            ));
        }
        if !self.priority.is_empty() {
            parts.push(format!("priority:{}", self.priority));
        }
        for w in self.text.split(' ').filter(|w| !w.is_empty()) {
            parts.push(text_word(w));
        }
        // `sort` is one of set_sort_key's keys; created sorts the newest first.
        parts.push(format!(
            "sort:{}",
            if self.sort == "created" {
                "-created"
            } else {
                self.sort.as_str()
            }
        ));
        parts.join(" ")
    }

    /// The equivalent ```query (SYNTAX §10) of the filters and the sort.
    pub fn query_text(&self) -> String {
        self.read(|index| self.query_text_with(index))
    }

    /// Takes the filters from a query text (route `{view: "tasks", query}`): tag, page, path,
    /// priority, status and text filters are applied (one value each; other filters ignored).
    /// Returns false (and changes nothing) when the query does not parse.
    pub fn apply_query(&mut self, query: &str) -> bool {
        let Ok(q) = parse_query(query) else {
            return false;
        };
        let mut tag = String::new();
        let mut page = String::new();
        let mut folder = String::new();
        let mut priority = String::new();
        let mut status = "all".to_owned();
        let mut words: Vec<String> = Vec::new();
        for f in &q.filters {
            if f.negate {
                continue;
            }
            match f.kind {
                QueryFilterKind::Tag => {
                    if let Some(v) = f.values.first() {
                        tag = v.clone();
                    }
                }
                QueryFilterKind::Page => {
                    if let Some(v) = f.values.first() {
                        page = self.read(|index| {
                            index
                                .and_then(|i| i.resolve_link(v, ""))
                                .map_or_else(|| v.clone(), |p| p.to_string())
                        });
                    }
                }
                QueryFilterKind::Path => {
                    if let Some(v) = f.values.first() {
                        folder = v.clone();
                    }
                }
                QueryFilterKind::Priority => {
                    if let Some(p) = f.priorities.first() {
                        priority = if *p == Priority::None {
                            "none".to_owned()
                        } else {
                            priority_name(*p).to_owned()
                        };
                    }
                }
                QueryFilterKind::Status => {
                    let mut s = f.statuses.clone();
                    s.sort();
                    if s == [TaskStatus::Todo, TaskStatus::Doing] {
                        status = "open".to_owned();
                    } else if s.len() == 1 {
                        status = status_name(s[0]).to_owned();
                    }
                }
                QueryFilterKind::Text => words.extend(f.values.iter().cloned()),
                QueryFilterKind::Ref
                | QueryFilterKind::Date
                | QueryFilterKind::Is
                | QueryFilterKind::Property => {}
            }
        }
        let mut sort = self.sort.clone();
        if let Some(first) = q.sort.first() {
            sort = match first.key {
                QuerySortKey::Priority => "priority",
                QuerySortKey::Page | QuerySortKey::Path => "page",
                QuerySortKey::Created => "created",
                _ => "due",
            }
            .to_owned();
        }
        // Apply everything, then announce and rebuild once.
        let mut tag = brulion_util::unicode::to_lower(tag.trim());
        if let Some(rest) = tag.strip_prefix('#') {
            tag = rest.to_owned();
        }
        let page = page.trim().to_owned();
        let folder = without_slashes(&folder).trim().to_owned();
        let text = words
            .join(" ")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        // The same filters again (the view applies its route when created and when complete).
        if tag == self.tag
            && page == self.page
            && folder == self.folder
            && priority == self.priority
            && status == self.status
            && text == self.text
            && sort == self.sort
        {
            return true;
        }
        let sort_changed = sort != self.sort;
        self.tag = tag;
        self.page = page;
        self.folder = folder;
        self.priority = priority;
        self.status = status;
        self.text = text;
        self.sort = sort;
        self.emit(TaskListEvent::FiltersChanged);
        if sort_changed {
            self.emit(TaskListEvent::SortKeyChanged);
        }
        self.request_rebuild();
        true
    }

    // ---- choices ------------------------------------------------------------------------

    fn sorted_counts(
        counts: HashMap<String, usize>,
        most_used_first: bool,
        limit: usize,
    ) -> Vec<(String, usize)> {
        let mut list: Vec<(String, usize)> = counts.into_iter().collect();
        list.sort_by(|a, b| {
            if most_used_first && a.1 != b.1 {
                return b.1.cmp(&a.1);
            }
            brulion_text::compare_names(&a.0, &b.0)
        });
        if limit > 0 && list.len() > limit {
            list.truncate(limit);
        }
        list
    }

    /// Filter choices for the menus — tags (most used first), only places with tasks.
    pub fn tag_choices(&self, limit: usize) -> Vec<Choice> {
        self.read(|index| {
            let Some(index) = index else {
                return Vec::new();
            };
            let mut counts: HashMap<String, usize> = HashMap::new();
            for r in index.tasks().iter() {
                let Some(note) = index.note(&r.path) else {
                    continue;
                };
                let Some(block) = note.blocks.get(r.block) else {
                    continue;
                };
                for tag in &block.tags {
                    *counts.entry(tag.clone()).or_default() += 1;
                }
            }
            let mut display: HashMap<String, String> = HashMap::new();
            for t in index.tags().iter() {
                let shown = if t.display.is_empty() {
                    &t.tag
                } else {
                    &t.display
                };
                display.insert(t.tag.clone(), shown.clone());
            }
            Self::sorted_counts(counts, true, limit)
                .into_iter()
                .map(|(tag, count)| Choice {
                    label: format!("#{}", display.get(&tag).unwrap_or(&tag)),
                    value: tag,
                    count,
                    folder: String::new(),
                })
                .collect()
        })
    }

    /// Folders (by name; every ancestor folder counts).
    pub fn folder_choices(&self, limit: usize) -> Vec<Choice> {
        self.read(|index| {
            let Some(index) = index else {
                return Vec::new();
            };
            let mut counts: HashMap<String, usize> = HashMap::new();
            for r in index.tasks().iter() {
                // Every ancestor folder counts ("Projekty/Dom/x.md" -> "Projekty", "Projekty/Dom").
                let mut folder = folder_of(&r.path);
                while !folder.is_empty() {
                    *counts.entry(folder.to_owned()).or_default() += 1;
                    folder = folder_of(folder);
                }
            }
            Self::sorted_counts(counts, false, limit)
                .into_iter()
                .map(|(folder, count)| Choice {
                    label: folder.clone(),
                    value: folder,
                    count,
                    folder: String::new(),
                })
                .collect()
        })
    }

    /// Pages (most tasks first).
    pub fn page_choices(&self, limit: usize) -> Vec<Choice> {
        self.read(|index| {
            let Some(index) = index else {
                return Vec::new();
            };
            let mut counts: HashMap<String, usize> = HashMap::new();
            for r in index.tasks().iter() {
                *counts.entry(r.path.to_string()).or_default() += 1;
            }
            Self::sorted_counts(counts, true, limit)
                .into_iter()
                .map(|(path, count)| Choice {
                    label: index
                        .note(&path)
                        .map_or_else(|| path.clone(), |n| n.title.clone()),
                    folder: folder_of(&path).to_owned(),
                    value: path,
                    count,
                })
                .collect()
        })
    }

    /// All choices of `kind` ("tag" | "page" | "folder") as TasksFilterBar's palette rows; empty
    /// for another kind.
    pub fn palette_choices(&self, kind: &str) -> Vec<PaletteChoice> {
        let page = kind == "page";
        let choices = match kind {
            "tag" => self.tag_choices(0),
            "page" => self.page_choices(0),
            "folder" => self.folder_choices(0),
            _ => Vec::new(),
        };
        let icon = match kind {
            "tag" => "hash",
            "page" => "file-text",
            _ => "folder",
        };
        choices
            .into_iter()
            .map(|c| {
                let count = self.host.tasks_label(c.count);
                let folder = if page { c.folder.as_str() } else { "" };
                PaletteChoice {
                    title: c.label.clone(),
                    subtitle: if folder.is_empty() {
                        count
                    } else {
                        format!("{folder} · {count}")
                    },
                    icon: icon.to_owned(),
                    value: c.value.clone(),
                }
            })
            .collect()
    }

    /// The time clocked on the listed tasks (the filters apply): `group` "day" | "page" | "tag" |
    /// "task", `range` "today" | "week" (today's week) | "month" | "all"; a running clock counts
    /// up to now.
    pub fn time_summary(&self, group: &str, range: &str) -> TimeSummaryView {
        let today = self.current_day();
        let loc = brulion_dates::ui_locale_or(&self.locale);
        let g = match group {
            "page" => TimeGroup::Page,
            "tag" => TimeGroup::Tag,
            "task" => TimeGroup::Task,
            _ => TimeGroup::Day,
        };
        let (from, to) = match range {
            "today" => (Some(today), Some(today)),
            "week" => {
                let from = brulion_dates::start_of_week(today, self.week_start_day());
                (from, from.map(|f| shift_days(f, 6)))
            }
            "month" => (
                Some(brulion_dates::start_of_month(today)),
                Some(brulion_dates::end_of_month(today)),
            ),
            _ => (None, None),
        };
        let tasks: Vec<TaskRef> = self.items.iter().map(|i| i.task_ref.clone()).collect();
        // A running clock counts up to now (on a fixed `today`, a test's, up to its end).
        let now: DateTime = if self.today_text.is_empty() {
            self.host.now()
        } else {
            today.at(23, 59, 59, 0)
        };
        self.read(|index| {
            let Some(index) = index else {
                return TimeSummaryView::default();
            };
            let summary = summarize_time(index, &tasks, g, from, to, Some(now), index.time_zone());
            let rows = summary
                .rows
                .iter()
                .map(|r| {
                    let label = match g {
                        TimeGroup::Day => parse_iso_date(&r.key).map_or_else(
                            || r.label.clone(),
                            |d| human_date(&DateSpec::day(d), loc, today),
                        ),
                        TimeGroup::Task => plain_text(&r.label),
                        _ => r.label.clone(),
                    };
                    TimeRowView {
                        key: r.key.clone(),
                        label,
                        seconds: r.seconds,
                        duration: brulion_markdown::format_spent_time(r.seconds),
                        tasks: r.tasks,
                        path: r.path.clone(),
                        line: r.line,
                    }
                })
                .collect();
            TimeSummaryView {
                rows,
                total: summary.total,
                total_label: brulion_markdown::format_spent_time(summary.total),
                tasks: summary.tasks,
            }
        })
    }

    // ---- refreshing ---------------------------------------------------------------------

    fn current_day(&self) -> Date {
        self.today.unwrap_or_else(|| self.host.today())
    }

    fn week_start_with(&self, index: Option<&VaultIndex>) -> Weekday {
        if self.week_start > 0
            && let Some(w) = brulion_dates::weekday_of(self.week_start)
        {
            return w;
        }
        index.map_or(Weekday::Monday, |i| i.config().week_starts_on)
    }

    fn week_start_day(&self) -> Weekday {
        self.read(|index| self.week_start_with(index))
    }

    /// The index changed (`VaultIndex::changed`): rebuild after the debounce.
    pub fn index_changed(&mut self) {
        if !self.active {
            self.stale = true;
            return;
        }
        if self.refresh_delay == 0 {
            self.rebuild();
        } else {
            self.refresh_timer_active = true;
        }
    }

    /// Whether the debounce timer runs.
    pub fn refresh_timer_active(&self) -> bool {
        self.refresh_timer_active
    }

    /// The debounce timer fired.
    pub fn fire_refresh_timer(&mut self) {
        if self.refresh_timer_active {
            self.rebuild();
        }
    }

    /// Rebuild now.
    pub fn refresh(&mut self) {
        self.refresh_timer_active = false;
        self.rebuild();
    }

    /// The model's item for a task of the query's result.
    fn make_item(
        &self,
        qi: &QueryItem,
        index: &VaultIndex,
        today: Date,
        week_start: Weekday,
    ) -> Option<Item> {
        let task = qi.task.as_ref()?;
        let block_index = qi.block?;
        let task_ref = TaskRef {
            path: qi.path.clone(),
            block: block_index,
            task: Arc::clone(task),
        };
        let mut item = Item {
            key: task_key(&qi.path, task.line),
            built: self.build_serial,
            section: "noDate",
            page_title: String::new(),
            folder: folder_of(&qi.path).to_owned(),
            is_journal: false,
            tags: Vec::new(),
            reminder: None,
            blocked: false,
            blocked_by: String::new(),
            blocked_by_id: String::new(),
            blocking_count: 0,
            dependency_problem: "",
            progress_done: 0,
            progress_total: 0,
            task_ancestors: Vec::new(),
            section_rank: 0,
            finished: None,
            priority: 0,
            date: None,
            title: 0,
            html: RefCell::new(None),
            shows_macro: Cell::new(false),
            task_ref,
        };
        if let Some(note) = index.note(&qi.path) {
            item.page_title = note.title.clone();
            item.is_journal = note.journal_date.is_some();
            if let Some(block) = note.blocks.get(block_index) {
                item.tags = block.tags.clone();
                item.reminder = Self::next_reminder(&block.reminders, today);
                let progress = subtask_progress(note, block_index);
                item.progress_done = progress.done;
                item.progress_total = progress.total;
                let mut p = block.parent;
                while let Some(pi) = p {
                    let Some(parent) = note.blocks.get(pi) else {
                        break;
                    };
                    if parent.task.is_some() {
                        item.task_ancestors.push(pi);
                    }
                    if parent.parent.is_some_and(|next| next >= pi) {
                        break; // (pre-order: a parent comes first; never loops)
                    }
                    p = parent.parent;
                }
                if !task.depends_on.is_empty() || !task.id.is_empty() {
                    let deps = index.task_dependencies(&qi.path, block_index);
                    item.blocked = deps.blocked;
                    item.blocking_count = deps.dependents.len();
                    item.dependency_problem = if deps.cycle {
                        "cycle"
                    } else if deps.missing {
                        "missing"
                    } else {
                        ""
                    };
                    for dep in &deps.depends_on {
                        if let Some(open) = dep.tasks.iter().find(|r| !is_closed(r.task.status)) {
                            item.blocked_by = plain_text(&open.task.text);
                            item.blocked_by_id = dep.id.clone();
                            break;
                        }
                    }
                }
            }
        }
        let t = &item.task_ref.task;
        item.section = Self::section_of(
            t,
            today,
            week_start,
            item.reminder.as_ref().map(|r| r.at.date),
        );
        item.section_rank = SECTION_KEYS
            .iter()
            .position(|k| *k == item.section)
            .unwrap_or(0);
        item.finished = finished_date(t);
        item.priority = priority_rank(t.priority);
        item.date = sort_date(t).or_else(|| item.reminder.as_ref().map(|r| r.at));
        Some(item)
    }

    /// Ranks the page titles of `items` in `compare_names` order (`title_rank`) and sets
    /// `Item::title`.
    fn rank_titles(&mut self, items: &mut [Item]) {
        // The distinct titles sorted once by their collation keys (kept per title: many tasks
        // share a page, and a rebuild sees the same pages again); the comparison then reads
        // integers.
        let mut titles: Vec<String> = Vec::new();
        let mut seen: HashSet<&str> = HashSet::new();
        for item in items.iter() {
            if seen.insert(item.page_title.as_str()) {
                titles.push(item.page_title.clone());
            }
        }
        for title in &titles {
            if !self.title_keys.contains_key(title) {
                self.title_keys
                    .insert(title.clone(), brulion_text::name_sort_key(title));
            }
        }
        let keys = &self.title_keys;
        titles.sort_by(|a, b| brulion_text::compare_name_keys(&keys[a], a, &keys[b], b));
        self.title_rank.clear();
        for (rank, title) in titles.into_iter().enumerate() {
            self.title_rank.insert(title, rank);
        }
        for item in items.iter_mut() {
            item.title = self.title_rank.get(&item.page_title).copied().unwrap_or(0);
        }
    }

    fn rebuild(&mut self) {
        self.refresh_timer_active = false;
        self.rebuild_pending = false;
        self.stale = false;
        self.build_serial += 1;
        let host = Rc::clone(&self.host);
        let today = self.current_day();
        read_index(&*host, |index| self.rebuild_with(index, today));
    }

    fn rebuild_with(&mut self, index: Option<&VaultIndex>, today: Date) {
        let ws = self.week_start_with(index);
        self.sort_mode = match self.sort.as_str() {
            "priority" => SortMode::ByPriority,
            "created" => SortMode::ByCreated,
            "page" => SortMode::ByPage,
            _ => SortMode::ByDue,
        };
        let query: Option<Query> =
            index.and_then(|i| parse_query(&self.query_text_with(Some(i))).ok());
        let mut rows_changed = ItemsChanged::All;
        match (index, query) {
            (Some(index), Some(query)) => {
                let options = brulion_index::query::QueryOptions {
                    default_limit: usize::MAX,
                    ..Default::default()
                };
                let query_cache = Rc::clone(&self.query);
                query_cache
                    .borrow_mut()
                    .update(&query, index, today, ws, &options);
                // The items follow the index on their own (the cache may be shared): what changed
                // since they were built. Their fields depend on the query (filters and sort),
                // today and the week start; filters resolving names follow the cache's rule.
                let key = format!(
                    "{}\u{1f}{}\u{1f}{}",
                    query.source,
                    brulion_dates::iso_date(today),
                    ws.to_monday_one_offset()
                );
                let sync = self
                    .follower
                    .follow(index, &key, query_resolves_names(&query));
                // The rich text shows links into other notes: a name added, removed or renamed
                // anywhere renders every task again; otherwise only the items made again.
                let mut render_all =
                    sync.full || self.render_serial != index.serial() || self.render_version < 0;
                if !render_all && self.render_version != index.version() {
                    let changes = index.changes_since(self.render_version);
                    render_all = !changes.complete || changes.names;
                }
                self.render_serial = index.serial();
                self.render_version = index.version();
                // Only the changed notes: their items again (one pass over the cache's matches,
                // however many notes changed), merged into the others' sorted ones — unless a
                // title is new (its rank among the others is not known: everything again).
                let mut fresh: Vec<Item> = Vec::new();
                let mut full = sync.full;
                let mut changed: HashSet<String> = HashSet::new();
                if !full && !sync.changed.is_empty() {
                    changed = sync.changed.iter().map(|p| p.to_string()).collect();
                    // A task's text shows what it links to (a page's icon, a [[Page#^id]] block's
                    // text): the listed tasks of notes linking to a changed note are made again too.
                    if !render_all {
                        for p in &sync.changed {
                            for source in index.links_to(p) {
                                if self.items_of_note.contains_key(&*source) {
                                    changed.insert(source.to_string());
                                }
                            }
                        }
                    }
                    let set: HashSet<&str> = changed.iter().map(String::as_str).collect();
                    let matches = query_cache.borrow().items_of(&set, index);
                    for qi in &matches {
                        let Some(mut item) = self.make_item(qi, index, today, ws) else {
                            continue;
                        };
                        match self.title_rank.get(&item.page_title) {
                            None => {
                                full = true;
                                break;
                            }
                            Some(&rank) => item.title = rank,
                        }
                        fresh.push(item);
                    }
                }
                if !full && !render_all && self.unchanged_rows(&changed, &fresh) {
                    // Notes without listed tasks before and after (most autosaves): the rows,
                    // their order and their text stay; only the vault's own task count can differ.
                    let vault_tasks = index.tasks().len();
                    if vault_tasks != self.vault_tasks {
                        self.vault_tasks = vault_tasks;
                        self.emit(TaskListEvent::CountsChanged);
                    }
                    return;
                }
                if full {
                    let result = query_cache.borrow().result(index);
                    let mut items: Vec<Item> = result
                        .items
                        .iter()
                        .filter_map(|qi| self.make_item(qi, index, today, ws))
                        .collect();
                    self.rank_titles(&mut items);
                    let mode = self.sort_mode;
                    items.sort_by(|a, b| item_cmp(mode, a, b));
                    self.items = items;
                    self.items_of_note.clear();
                    for item in &self.items {
                        *self
                            .items_of_note
                            .entry(item.task_ref.path.to_string())
                            .or_default() += 1;
                    }
                } else {
                    let had_items = changed.iter().any(|p| self.items_of_note.contains_key(p));
                    if had_items {
                        self.items
                            .retain(|item| !changed.contains(&*item.task_ref.path));
                        for p in &changed {
                            self.items_of_note.remove(p);
                        }
                    }
                    if !fresh.is_empty() {
                        for item in &fresh {
                            *self
                                .items_of_note
                                .entry(item.task_ref.path.to_string())
                                .or_default() += 1;
                        }
                        let mode = self.sort_mode;
                        fresh.sort_by(|a, b| item_cmp(mode, a, b));
                        let old = std::mem::take(&mut self.items);
                        let mut merged = Vec::with_capacity(old.len() + fresh.len());
                        let mut a = old.into_iter().peekable();
                        let mut b = fresh.into_iter().peekable();
                        loop {
                            match (a.peek(), b.peek()) {
                                (Some(x), Some(y)) => {
                                    // std::merge: from the second range only when it is less.
                                    if item_less(mode, y, x) {
                                        merged.extend(b.next());
                                    } else {
                                        merged.extend(a.next());
                                    }
                                }
                                (Some(_), None) => merged.extend(a.next()),
                                (None, Some(_)) => merged.extend(b.next()),
                                (None, None) => break,
                            }
                        }
                        self.items = merged;
                    }
                    if render_all {
                        for item in &self.items {
                            *item.html.borrow_mut() = None;
                        }
                    } else {
                        rows_changed = ItemsChanged::Fresh;
                    }
                }
            }
            _ => {
                self.items.clear();
                self.items_of_note.clear();
                self.follower.reset();
                self.render_version = -1;
            }
        }
        self.rebuilds += 1;
        self.total = self.items.len();
        self.open = 0;
        self.overdue = 0;
        self.today_count = 0;
        for item in &self.items {
            if !is_closed(item.task_ref.task.status) {
                self.open += 1;
            }
            if item.section == "overdue" {
                self.overdue += 1;
            } else if item.section == "today" {
                self.today_count += 1;
            }
        }
        self.vault_tasks = index.map_or(0, |i| i.tasks().len());
        self.read_layout();
        self.rebuild_rows(rows_changed);
        self.emit(TaskListEvent::CountsChanged);
    }

    /// Notes that had no listed task and have none now (and no name changed): nothing to do but
    /// the vault's task count.
    fn unchanged_rows(&self, changed: &HashSet<String>, fresh: &[Item]) -> bool {
        fresh.is_empty() && !changed.iter().any(|p| self.items_of_note.contains_key(p))
    }

    // ---- layout -------------------------------------------------------------------------

    fn read_layout(&mut self) {
        self.layout_tasks();
    }

    /// The task rows in display order (subtasks under their tasks) and the section counts.
    fn layout_tasks(&mut self) {
        let n = self.items.len();
        // The listed task each item follows (the nearest listed ancestor task), None for none.
        let mut parent_of: Vec<Option<usize>> = vec![None; n];
        if self.nest_subtasks && self.items.iter().any(|i| !i.task_ancestors.is_empty()) {
            let mut item_of_block: HashMap<(SharedPath, usize), usize> = HashMap::with_capacity(n);
            for (i, item) in self.items.iter().enumerate() {
                item_of_block.insert((item.task_ref.path.clone(), item.task_ref.block), i);
            }
            for (i, item) in self.items.iter().enumerate() {
                for &ancestor in &item.task_ancestors {
                    if let Some(&p) = item_of_block.get(&(item.task_ref.path.clone(), ancestor)) {
                        parent_of[i] = Some(p);
                        break;
                    }
                }
            }
            // The section a task is shown in: its own, or the one of the task it follows unless
            // it is more urgent than that. Ancestors first (a parent's block index is smaller).
            let mut order: Vec<usize> = (0..n).collect();
            order.sort_by(|&a, &b| {
                let (x, y) = (&self.items[a].task_ref, &self.items[b].task_ref);
                brulion_util::strings::utf16_cmp(&x.path, &y.path).then(x.block.cmp(&y.block))
            });
            let mut shown_rank: Vec<Option<usize>> = vec![None; n];
            for i in order {
                let own = self.items[i].section_rank;
                match parent_of[i].and_then(|p| shown_rank[p].map(|r| (p, r))) {
                    Some((_, r)) if own >= r => shown_rank[i] = Some(r),
                    _ => {
                        parent_of[i] = None;
                        shown_rank[i] = Some(own);
                    }
                }
            }
        }
        // Each task's subtasks in the note's order.
        let mut children: HashMap<usize, Vec<usize>> = HashMap::new();
        for (i, p) in parent_of.iter().enumerate() {
            if let Some(p) = p {
                children.entry(*p).or_default().push(i);
            }
        }
        for list in children.values_mut() {
            list.sort_by_key(|&i| self.items[i].task_ref.block);
        }
        self.layout.clear();
        self.layout.reserve(n);
        self.section_counts.clear();
        let mut stack: Vec<(usize, usize)> = Vec::new(); // (item, depth)
        for (i, parent) in parent_of.iter().enumerate() {
            if parent.is_some() {
                continue;
            }
            let section = self.items[i].section;
            stack.push((i, 0));
            while let Some((item, depth)) = stack.pop() {
                self.layout.push(Row::task(section, item, depth));
                *self.section_counts.entry(section).or_default() += 1;
                let Some(kids) = children.get(&item) else {
                    continue;
                };
                for &k in kids.iter().rev() {
                    stack.push((k, depth + 1));
                }
            }
        }
        // Each row's subtasks: the rows after it that are deeper, up to the next one that is not
        // (a tree's first row, at depth 0, closes all rows before it).
        let mut open: Vec<usize> = Vec::new(); // rows whose subtasks are still being counted
        for r in 0..self.layout.len() {
            while open
                .last()
                .is_some_and(|&o| self.layout[o].depth >= self.layout[r].depth)
            {
                open.pop();
            }
            for &o in &open {
                self.layout[o].subtasks += 1;
            }
            open.push(r);
        }
        self.follow_folded_tasks();
    }

    fn follow_folded_tasks(&mut self) {
        if self.folded.is_empty() {
            return;
        }
        // A folded task stays folded at its key while that line holds a task with the same text
        // and subtasks; else the nearest task of its note with that text and subtasks takes the
        // fold (an edit moved it); else the fold is gone.
        let mut by_path: HashMap<&str, Vec<usize>> = HashMap::new(); // a note's tasks with subtasks
        for row in &self.layout {
            if row.subtasks > 0
                && let Some(i) = row.item
            {
                by_path
                    .entry(&self.items[i].task_ref.path)
                    .or_default()
                    .push(i);
            }
        }
        let mut folded: HashMap<String, String> = HashMap::new();
        for (key, text) in &self.folded {
            let Some((path, line)) = key.rsplit_once(':') else {
                continue;
            };
            let line: i64 = line.parse().unwrap_or(0);
            let mut best: Option<i64> = None; // the line of the nearest task with that text
            for &i in by_path.get(path).map_or(&[][..], |v| v.as_slice()) {
                let task = &self.items[i].task_ref.task;
                let l = task.line as i64;
                if best.is_none_or(|b| (l - line).abs() < (b - line).abs())
                    && plain_text(&task.text) == *text
                {
                    best = Some(l);
                }
            }
            if let Some(b) = best {
                folded.insert(task_key(path, b as usize), text.clone());
            }
        }
        self.folded = folded;
    }

    fn rebuild_rows(&mut self, changed: ItemsChanged) {
        let mut rows: Vec<Row> = Vec::with_capacity(self.layout.len() + 8);
        let mut keys: Vec<String> = Vec::with_capacity(self.layout.len() + 8);
        let mut current: &str = "";
        let mut collapsed = false;
        let mut count = 0usize;
        let mut folded_depth: i64 = -1; // the depth of the folded task whose subtasks are skipped
        for task in &self.layout {
            if task.section != current {
                current = task.section;
                collapsed = self.collapsed.iter().any(|c| c == current);
                count = self.section_counts.get(current).copied().unwrap_or(0);
                rows.push(Row {
                    header: true,
                    section: current,
                    item: None,
                    depth: 0,
                    subtasks: 0,
                    section_count: count,
                    folded: false,
                    collapsed,
                });
                keys.push(format!("header:{current}"));
                folded_depth = -1;
            }
            if collapsed || (folded_depth >= 0 && task.depth as i64 > folded_depth) {
                continue;
            }
            let Some(item) = task.item.and_then(|i| self.items.get(i)) else {
                continue;
            };
            let mut row = task.clone();
            row.section_count = count;
            row.folded = task.subtasks > 0 && self.folded.contains_key(&item.key);
            folded_depth = if row.folded { task.depth as i64 } else { -1 };
            keys.push(item.key.clone());
            rows.push(row);
        }
        let new_row: HashMap<String, usize> = keys
            .iter()
            .enumerate()
            .map(|(i, k)| (k.clone(), i))
            .collect();

        // Keep the view steady (scroll position, delegates) with row moves/inserts/removes instead
        // of a reset: ticking off a task moves one row. Large reshuffles reset. Each step below
        // changes `self.rows` and `self.row_keys` together.
        let gone = |new_row: &HashMap<String, usize>, key: &str| !new_row.contains_key(key);
        let changes = self.row_keys.iter().filter(|k| gone(&new_row, k)).count()
            + keys.len().abs_diff(self.row_keys.len());
        let incremental = !self.rows.is_empty()
            && changes < MAX_INCREMENTAL_OPS
            && new_row.len() == keys.len()
            && self.row_of_key.len() == self.row_keys.len(); // the keys are unique, new and old
        let mut dirty: Vec<bool> = Vec::new(); // by row of `rows`: a row that stays shows something else
        if incremental {
            // 0. Point the surviving rows at the new items (`items` was replaced already); a row
            //    whose fields or item changed is signalled below.
            dirty = vec![false; rows.len()];
            for i in 0..self.rows.len() {
                if let Some(&row) = new_row.get(&self.row_keys[i]) {
                    let (was, now) = (&self.rows[i], &rows[row]);
                    dirty[row] = changed == ItemsChanged::All
                        || was.section != now.section
                        || was.depth != now.depth
                        || was.subtasks != now.subtasks
                        || was.section_count != now.section_count
                        || was.folded != now.folded
                        || was.collapsed != now.collapsed
                        || (changed == ItemsChanged::Fresh
                            && !now.header
                            && now
                                .item
                                .and_then(|n| self.items.get(n))
                                .is_some_and(|it| it.built == self.build_serial));
                    self.rows[i] = rows[row].clone();
                } else {
                    self.rows[i].item = None;
                }
            }
            // 1. Remove rows that are gone (bottom-up, contiguous ranges).
            let mut last = self.row_keys.len() as isize - 1;
            while last >= 0 {
                if !gone(&new_row, &self.row_keys[last as usize]) {
                    last -= 1;
                    continue;
                }
                let mut first = last;
                while first > 0 && gone(&new_row, &self.row_keys[(first - 1) as usize]) {
                    first -= 1;
                }
                let (f, l) = (first as usize, last as usize);
                drop(self.rows.drain(f..=l));
                drop(self.row_keys.drain(f..=l));
                self.emit_model(ModelEvent::Removed { first: f, last: l });
                last = first - 1;
            }
            // 2. Walk the new order: move rows into place or insert new ones.
            let mut ops = 0;
            let mut i = 0;
            while i < keys.len() && ops < MAX_INCREMENTAL_OPS {
                if i < self.row_keys.len() && self.row_keys[i] == keys[i] {
                    i += 1;
                    continue;
                }
                let found = self
                    .row_keys
                    .iter()
                    .skip(i + 1)
                    .position(|k| *k == keys[i])
                    .map(|p| p + i + 1);
                if let Some(j) = found {
                    let key = self.row_keys.remove(j);
                    self.row_keys.insert(i, key);
                    let row = self.rows.remove(j);
                    self.rows.insert(i, row);
                    self.emit_model(ModelEvent::Moved {
                        first: j,
                        last: j,
                        destination: i,
                    });
                } else {
                    self.row_keys.insert(i, keys[i].clone());
                    self.rows.insert(i, rows[i].clone());
                    self.emit_model(ModelEvent::Inserted { first: i, last: i });
                }
                ops += 1;
                i += 1;
            }
        }
        if !incremental || self.row_keys != keys {
            self.rows = rows;
            self.row_keys = keys;
            self.row_of_key = new_row;
            self.emit_model(ModelEvent::Reset);
        } else {
            // The rows are the new ones now (moved, inserted, pointed at the new items): only
            // those that show something else get `Changed`, in contiguous ranges.
            self.row_of_key = new_row;
            let mut first = 0;
            while first < dirty.len() {
                if !dirty[first] {
                    first += 1;
                    continue;
                }
                let mut last = first;
                while last + 1 < dirty.len() && dirty[last + 1] {
                    last += 1;
                }
                self.emit_model(ModelEvent::Changed {
                    first,
                    last,
                    roles: Vec::new(),
                });
                first = last + 1;
            }
        }
    }
}

/// The list order: section, then the sort key's fields, then title, path and line.
fn item_less(mode: SortMode, a: &Item, b: &Item) -> bool {
    if a.section_rank != b.section_rank {
        return a.section_rank < b.section_rank;
    }
    let (ta, tb) = (&a.task_ref.task, &b.task_ref.task);
    let done = a.section_rank == SECTION_KEYS.len() - 1;
    // Newest first, the undated last (an Option orders None first).
    if done && a.finished != b.finished {
        return a.finished > b.finished;
    }
    if !done && mode == SortMode::ByPriority && a.priority != b.priority {
        return a.priority < b.priority;
    }
    if !done && mode == SortMode::ByCreated && ta.created != tb.created {
        return ta.created > tb.created;
    }
    if done || mode != SortMode::ByPage {
        let c = compare_optional_specs(a.date.as_ref(), b.date.as_ref());
        if c != std::cmp::Ordering::Equal {
            return c.is_lt();
        }
        if a.priority != b.priority {
            return a.priority < b.priority;
        }
    }
    // compare_names order of the page titles (ranks), then the path and the line.
    if a.title != b.title {
        return a.title < b.title;
    }
    if a.task_ref.path != b.task_ref.path {
        return brulion_util::strings::utf16_cmp(&a.task_ref.path, &b.task_ref.path).is_lt();
    }
    ta.line < tb.line
}

fn item_cmp(mode: SortMode, a: &Item, b: &Item) -> std::cmp::Ordering {
    if item_less(mode, a, b) {
        std::cmp::Ordering::Less
    } else if item_less(mode, b, a) {
        std::cmp::Ordering::Greater
    } else {
        std::cmp::Ordering::Equal
    }
}
