//! `CalendarModel` (`calendarmodel.h`): the days of the calendar view with their entries from
//! `brulion_reminders::calendar_items()` — daily notes (journal dot), task due / scheduled / start /
//! done dates and reminders / alarms with their times; recurring tasks and reminders are expanded.
//!
//! Modes (rows = days): `"month"` 42 days (6 weeks) starting on the week start at the week of the
//! anchor's 1st; `"week"` the 7 days of the anchor's week; `"agenda"` the days of [start of the
//! anchor's week, + `agenda_days` − 1] that have entries, plus today (the range stays while a
//! chosen anchor moves inside it). Everything is local wall-clock dates (civil-date arithmetic,
//! never UTC), so DST changes cannot shift a day.
//!
//! The model is a plain value: its owner calls the setters and `index_changed()` (the index's
//! `changed()`), drives the timers (`fire_refresh_timer()`, `fire_midnight()`; their state:
//! `refresh_timer_active()`, `midnight_timer_ms()`) and takes the signals as [`CalendarEvent`]s
//! (`take_events()`): `dataChanged` / `modelReset` as [`ModelEvent`]s, the property signals as one
//! variant each.
//!
//! Differences from the C++: an entry (a `QVariantMap`) is a [`CalendarEntry`] with a field per
//! key; a role's value is a field of [`CalendarRow`]; a missing row is `None` where the C++ gives
//! -1; the clock is the host's; the midnight timer's delay counts wall-clock time (a DST night
//! differs by the hour the clock jumped).

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

use brulion_dates::{DateSpec, NameForm, UiLocale};
use brulion_index::notecache::{NoteCache, NoteCacheSync};
use brulion_index::{SharedPath, VaultIndex};
use brulion_markdown::{ParsedNote, Task, TaskStatus};
use brulion_reminders::{CalendarCache, CalendarItem, CalendarKind, calendar_items};
use jiff::civil::{Date, Time, Weekday};

use crate::events::ModelEvent;
use crate::eventsource::{EventSource, ExternalEvent};
use crate::host::{PlanningHost, read_index};
use crate::util::{
    clock_time, human_date, is_closed, iso_date, parse_iso_date, plain_text, priority_name,
    shift_days, status_name,
};

/// The most overdue tasks the model lists (`overdue_count` has the full number).
pub const MAX_OVERDUE: usize = 200;

/// One entry of a day: a note's date or reminder, or an event of another calendar. Every key of
/// the C++'s entry map is a field; a field a kind does not set stays at its default (`minutes` and
/// `end_minutes` -1, texts empty).
#[derive(Debug, Clone, PartialEq)]
pub struct CalendarEntry {
    /// "kind:path:line:time", "journal:path", "event:key:date", "overdue:path:line".
    pub key: String,
    /// "journal" | "due" | "scheduled" | "start" | "reminder" | "done" | "event".
    pub kind: String,
    /// The chip: "due" | "overdue" | "scheduled" | "reminder" | "alarm" | "done" | "neutral" | "event".
    pub variant: String,
    pub icon: String,
    /// "HH:mm" or "".
    pub time: String,
    /// Minutes since midnight, -1 = all-day.
    pub minutes: i32,
    /// Plain text.
    pub title: String,
    pub path: String,
    pub line: usize,
    pub page_title: String,
    pub is_journal_page: bool,
    pub is_task: bool,
    /// "todo" … or "" for reminders outside tasks.
    pub status: String,
    pub closed: bool,
    pub overdue: bool,
    pub recurring: bool,
    pub alarm: bool,
    /// A task's date that carries the task's reminder of the same day.
    pub with_reminder: bool,
    /// That reminder's token as written, "YYYY-MM-DD HH:mm".
    pub reminder_spec: String,
    /// "YYYY-MM-DD".
    pub date: String,
    /// The token as written, "YYYY-MM-DD[ HH:mm]".
    pub spec: String,
    /// Another date of a series than the written one.
    pub occurrence: bool,
    /// The block's 🔁, canonical.
    pub rule: String,
    /// "high" …, "" = none.
    pub priority: String,
    /// Events of other calendars: "#rrggbb", name, location.
    pub color: String,
    pub calendar_name: String,
    pub location: String,
    /// "HH:mm" of its last day, "" none.
    pub end_time: String,
    pub end_minutes: i32,
    pub event_key: String,
    pub all_day: bool,
    pub multi_day: bool,
    /// A day after its first.
    pub continued: bool,
    pub read_only: bool,
    /// The event ended before today.
    pub past: bool,
    /// The overdue list's: the due token ("YYYY-MM-DD[ HH:mm]") and its label ("sob 10 paź").
    pub due: String,
    pub due_label: String,
}

impl Default for CalendarEntry {
    fn default() -> Self {
        CalendarEntry {
            key: String::new(),
            kind: String::new(),
            variant: String::new(),
            icon: String::new(),
            time: String::new(),
            minutes: -1,
            title: String::new(),
            path: String::new(),
            line: 0,
            page_title: String::new(),
            is_journal_page: false,
            is_task: false,
            status: String::new(),
            closed: false,
            overdue: false,
            recurring: false,
            alarm: false,
            with_reminder: false,
            reminder_spec: String::new(),
            date: String::new(),
            spec: String::new(),
            occurrence: false,
            rule: String::new(),
            priority: String::new(),
            color: String::new(),
            calendar_name: String::new(),
            location: String::new(),
            end_time: String::new(),
            end_minutes: -1,
            event_key: String::new(),
            all_day: false,
            multi_day: false,
            continued: false,
            read_only: false,
            past: false,
            due: String::new(),
            due_label: String::new(),
        }
    }
}

/// A timed entry of the week's hour grid with its lane (`timedLanes`).
#[derive(Debug, Clone, PartialEq)]
pub struct TimedEntry {
    pub entry: CalendarEntry,
    pub lane: usize,
    pub lanes: usize,
}

/// `items` with the open ones first, a stable partition: times keep their order.
pub fn open_entries_first(items: &[CalendarEntry]) -> Vec<CalendarEntry> {
    let (closed, open): (Vec<_>, Vec<_>) = items.iter().cloned().partition(|e| e.closed);
    open.into_iter().chain(closed).collect()
}

/// The entries of `items` without a time (minutes < 0), in order (the week's all-day strip).
pub fn all_day_entries(items: &[CalendarEntry]) -> Vec<CalendarEntry> {
    items.iter().filter(|e| e.minutes < 0).cloned().collect()
}

/// The timed entries of `items` (minutes ≥ 0, by time) in lanes, for the week's hour grid: an
/// entry starting within 45 minutes of its group's first one shares the group's width.
pub fn timed_lanes(items: &[CalendarEntry]) -> Vec<TimedEntry> {
    fn flush(group: &mut Vec<CalendarEntry>, out: &mut Vec<TimedEntry>) {
        let lanes = group.len();
        for (lane, entry) in group.drain(..).enumerate() {
            out.push(TimedEntry { entry, lane, lanes });
        }
    }
    let mut out = Vec::new();
    let mut group: Vec<CalendarEntry> = Vec::new();
    let mut group_start = 0;
    for entry in items {
        let minutes = entry.minutes;
        if minutes < 0 {
            continue;
        }
        if !group.is_empty() && minutes - group_start >= 45 {
            flush(&mut group, &mut out);
        }
        if group.is_empty() {
            group_start = minutes;
        }
        group.push(entry.clone());
    }
    flush(&mut group, &mut out);
    out
}

/// The roles of the model (`CalendarModel::Role`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CalendarRole {
    Date,
    Day,
    Month,
    Year,
    DayOfWeek,
    InMonth,
    IsToday,
    IsPast,
    IsWeekend,
    IsSelected,
    WeekNumber,
    JournalPath,
    HasJournal,
    Items,
    ItemCount,
    TimedCount,
    Kinds,
    Label,
    LongLabel,
    OrderedItems,
    AllDay,
    Timed,
    OpenKinds,
}

impl CalendarRole {
    pub const ALL: [CalendarRole; 23] = [
        CalendarRole::Date,
        CalendarRole::Day,
        CalendarRole::Month,
        CalendarRole::Year,
        CalendarRole::DayOfWeek,
        CalendarRole::InMonth,
        CalendarRole::IsToday,
        CalendarRole::IsPast,
        CalendarRole::IsWeekend,
        CalendarRole::IsSelected,
        CalendarRole::WeekNumber,
        CalendarRole::JournalPath,
        CalendarRole::HasJournal,
        CalendarRole::Items,
        CalendarRole::ItemCount,
        CalendarRole::TimedCount,
        CalendarRole::Kinds,
        CalendarRole::Label,
        CalendarRole::LongLabel,
        CalendarRole::OrderedItems,
        CalendarRole::AllDay,
        CalendarRole::Timed,
        CalendarRole::OpenKinds,
    ];

    /// The role's name in QML (`roleNames()`).
    pub fn name(self) -> &'static str {
        match self {
            CalendarRole::Date => "date",
            CalendarRole::Day => "day",
            CalendarRole::Month => "month",
            CalendarRole::Year => "year",
            CalendarRole::DayOfWeek => "dayOfWeek",
            CalendarRole::InMonth => "inMonth",
            CalendarRole::IsToday => "isToday",
            CalendarRole::IsPast => "isPast",
            CalendarRole::IsWeekend => "isWeekend",
            CalendarRole::IsSelected => "isSelected",
            CalendarRole::WeekNumber => "weekNumber",
            CalendarRole::JournalPath => "journalPath",
            CalendarRole::HasJournal => "hasJournal",
            CalendarRole::Items => "items",
            CalendarRole::ItemCount => "itemCount",
            CalendarRole::TimedCount => "timedCount",
            CalendarRole::Kinds => "kinds",
            CalendarRole::Label => "label",
            CalendarRole::LongLabel => "longLabel",
            CalendarRole::OrderedItems => "orderedItems",
            CalendarRole::AllDay => "allDay",
            CalendarRole::Timed => "timed",
            CalendarRole::OpenKinds => "openKinds",
        }
    }
}

/// Every role of one day (a row of the model).
#[derive(Debug, Clone, PartialEq)]
pub struct CalendarRow {
    /// "YYYY-MM-DD".
    pub date: String,
    pub day: i32,
    pub month: i32,
    pub year: i32,
    /// 1 = Monday.
    pub day_of_week: i32,
    pub in_month: bool,
    pub is_today: bool,
    pub is_past: bool,
    pub is_weekend: bool,
    pub is_selected: bool,
    /// ISO.
    pub week_number: i32,
    /// "" = none.
    pub journal_path: String,
    pub has_journal: bool,
    /// Journals excluded.
    pub items: Vec<CalendarEntry>,
    pub item_count: usize,
    pub timed_count: usize,
    /// Distinct mark kinds for dots: journal, due, overdue, scheduled, reminder, alarm, done, event.
    pub kinds: Vec<String>,
    pub open_kinds: Vec<String>,
    /// "Thu, Oct 15".
    pub label: String,
    /// "Thursday, October 15".
    pub long_label: String,
    pub ordered_items: Vec<CalendarEntry>,
    pub all_day: Vec<CalendarEntry>,
    pub timed: Vec<TimedEntry>,
}

/// What the model tells its owner: the rows' changes and the C++'s property signals.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CalendarEvent {
    Model(ModelEvent<CalendarRole>),
    VaultIndexChanged,
    ModeChanged,
    AnchorDateChanged,
    TodayChanged,
    WeekStartChanged,
    LocaleChanged,
    AgendaDaysChanged,
    RefreshDelayChanged,
    ActiveChanged,
    EventsSourceChanged,
    RangeChanged,
    ItemsChanged,
}

// ---- helpers ------------------------------------------------------------------------------

fn capitalized(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        None => String::new(),
        Some(first) => {
            let mut upper = first.to_uppercase();
            let c = match (upper.next(), upper.next()) {
                (Some(c), None) => c,
                _ => first,
            };
            let mut out = String::new();
            out.push(c);
            out.push_str(chars.as_str());
            out
        }
    }
}

fn kind_name(kind: CalendarKind) -> &'static str {
    match kind {
        CalendarKind::Journal => "journal",
        CalendarKind::Due => "due",
        CalendarKind::Scheduled => "scheduled",
        CalendarKind::Start => "start",
        CalendarKind::Reminder => "reminder",
        CalendarKind::Done => "done",
    }
}

fn icon_for(variant: &str, kind: CalendarKind) -> &'static str {
    if kind == CalendarKind::Start {
        return "calendar-clock";
    }
    match variant {
        "overdue" | "due" => "calendar",
        "scheduled" => "hourglass",
        "alarm" => "alarm-clock",
        "reminder" => "bell",
        "done" => "check",
        _ => "calendar",
    }
}

/// A day with its month's name in `form`: "October 15" / "15 października".
fn day_month(d: Date, locale: UiLocale, form: NameForm) -> String {
    let month = brulion_dates::month_name(i64::from(d.month()), locale, form);
    let day = d.day();
    if locale == UiLocale::English {
        format!("{month} {day}")
    } else {
        format!("{day} {month}")
    }
}

/// The days [a, b] without their year: "October 12–18" / "12–18 października" within a month, else
/// "September 28 – October 4" / "28 września – 4 października".
fn day_month_range(a: Date, b: Date, locale: UiLocale, form: NameForm) -> String {
    if a.month() != b.month() || a.year() != b.year() {
        return format!(
            "{} – {}",
            day_month(a, locale, form),
            day_month(b, locale, form)
        );
    }
    let month = brulion_dates::month_name(i64::from(a.month()), locale, form);
    let (first, last) = (a.day(), b.day());
    if locale == UiLocale::English {
        format!("{month} {first}–{last}")
    } else {
        format!("{first}–{last} {month}")
    }
}

/// `text` with the `year` after it: "October 15, 2026" / "15 października 2026".
fn with_year(text: &str, year: i16, locale: UiLocale) -> String {
    let sep = if locale == UiLocale::English {
        ", "
    } else {
        " "
    };
    format!("{text}{sep}{year}")
}

/// The title of the days [a, b]: "October 12–18, 2026", "September 28 – October 4, 2026",
/// "December 28, 2026 – January 3, 2027" (Polish: "12–18 października 2026" …).
fn range_title(a: Date, b: Date, locale: UiLocale) -> String {
    let form = NameForm::Genitive;
    if a.year() != b.year() {
        return format!(
            "{} – {}",
            with_year(&day_month(a, locale, form), a.year(), locale),
            with_year(&day_month(b, locale, form), b.year(), locale)
        );
    }
    let days = if a == b {
        day_month(a, locale, form)
    } else {
        day_month_range(a, b, locale, form)
    };
    with_year(&days, a.year(), locale)
}

/// "Thursday, October 15" / "czwartek, 15 października".
fn long_label(d: Date, locale: UiLocale) -> String {
    format!(
        "{}, {}",
        brulion_dates::weekday_name(
            i64::from(brulion_dates::day_of_week(d)),
            locale,
            NameForm::Nominative
        ),
        day_month(d, locale, NameForm::Genitive)
    )
}

/// Is `item` (a Due entry of `note`) the written date of its task, not a later occurrence of its
/// series?
fn is_written_due(note: Option<&ParsedNote>, item: &CalendarItem) -> bool {
    let Some(note) = note else { return true };
    if !item.recurring {
        return true;
    }
    match note.tasks.iter().find(|t| t.line == item.line) {
        None => true,
        Some(t) => t.due.is_some_and(|d| d.date == item.date),
    }
}

/// An open task (todo, doing) whose due date passed.
fn is_overdue_task(t: &Task, today: Date) -> bool {
    matches!(t.status, TaskStatus::Todo | TaskStatus::Doing)
        && t.due.is_some_and(|d| d.date < today)
}

/// One entry of the calendar: an item and, for a task's date, the task's reminder of the same day
/// it carries.
#[derive(Debug, Clone)]
pub struct MergedItem {
    pub item: CalendarItem,
    pub reminder: Option<CalendarItem>,
}

fn is_task_date(item: &CalendarItem) -> bool {
    matches!(
        item.kind,
        CalendarKind::Due | CalendarKind::Scheduled | CalendarKind::Start
    )
}

/// `items` (`calendar_items()`) as entries, one per item and day: a reminder of a task on a day
/// the task has a date (due, else scheduled, else start — the first of them on that day) with no
/// time of its own or the reminder's is merged into that date's entry. A reminder on another day
/// than the task's dates, or at another time than the date's own, stays an entry of its own. The
/// task: the same note and line, or the same title (a bare `- ⏰ …` bullet under the task takes
/// the task's text). Sorted again like `calendar_items()`: within a day timed entries first (a
/// merged date has the reminder's time), then all-day ones, ties in the given order.
pub fn merge_reminders(items: Vec<CalendarItem>) -> Vec<MergedItem> {
    let mut out: Vec<MergedItem> = Vec::with_capacity(items.len());
    // The task dates by (note, day): indices into `out`.
    let mut dates: HashMap<(Arc<str>, Date), Vec<usize>> = HashMap::new();
    for item in items {
        if is_task_date(&item) {
            dates
                .entry((item.path.clone(), item.date))
                .or_default()
                .push(out.len());
        }
        out.push(MergedItem {
            item,
            reminder: None,
        });
    }
    let mut dropped = vec![false; out.len()];
    let mut merged = false;
    for i in 0..out.len() {
        let r = out[i].item.clone();
        if r.kind != CalendarKind::Reminder || r.status.is_none() {
            continue;
        }
        let Some(indices) = dates.get(&(r.path.clone(), r.date)) else {
            continue;
        };
        for &d in indices {
            let date = &mut out[d];
            if date.reminder.is_some() || (date.item.time.is_some() && date.item.time != r.time) {
                continue;
            }
            if date.item.line != r.line && date.item.title != r.title {
                continue;
            }
            date.reminder = Some(r.clone());
            dropped[i] = true;
            merged = true;
            break;
        }
    }
    if !merged {
        return out;
    }
    let mut kept: Vec<MergedItem> = out
        .into_iter()
        .zip(dropped)
        .filter(|(_, dropped)| !dropped)
        .map(|(e, _)| e)
        .collect();
    let time_of = |e: &MergedItem| e.item.time.or(e.reminder.as_ref().and_then(|r| r.time));
    kept.sort_by(|a, b| {
        a.item
            .date
            .cmp(&b.item.date)
            .then_with(|| match (time_of(a), time_of(b)) {
                (Some(x), Some(y)) => x.cmp(&y),
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (None, None) => std::cmp::Ordering::Equal,
            })
    });
    kept
}

/// The kinds of a day's open entries for the month grid's marks on phones, the most urgent first:
/// overdue, reminder (an alarm too), due, scheduled, event. No journal and no done entries.
fn open_kinds(kinds: &[String]) -> Vec<String> {
    let has = |k: &str| kinds.iter().any(|x| x == k);
    let mut out = Vec::new();
    if has("overdue") {
        out.push("overdue".to_owned());
    }
    if has("reminder") || has("alarm") {
        out.push("reminder".to_owned());
    }
    if has("due") {
        out.push("due".to_owned());
    }
    if has("scheduled") {
        out.push("scheduled".to_owned());
    }
    if has("event") {
        out.push("event".to_owned());
    }
    out
}

/// The note can have calendar entries: a daily note, a task with a date, a reminder.
fn has_calendar_entries(note: &ParsedNote) -> bool {
    if note.journal_date.is_some() || !note.reminders.is_empty() {
        return true;
    }
    note.tasks.iter().any(|t| {
        t.due.is_some() || t.scheduled.is_some() || t.start.is_some() || t.done_date.is_some()
    })
}

// ---- the overdue cache --------------------------------------------------------------------

/// An open task whose due date passed.
#[derive(Debug, Clone)]
pub struct Overdue {
    pub due: DateSpec,
    pub path: SharedPath,
    pub task: Arc<Task>,
}

/// The overdue tasks of the notes and how many there are.
#[derive(Debug, Clone, Default)]
pub struct FoundOverdue {
    /// By due date (ties: page path, then document order), at most `max`.
    pub tasks: Vec<Overdue>,
    /// How many there are.
    pub total: usize,
    /// The notes with overdue tasks (all of them), sorted.
    pub notes: Vec<SharedPath>,
}

/// The open tasks (todo, doing) whose due date passed, kept per note across index changes: after a
/// change only the changed notes are looked at again.
#[derive(Debug, Default)]
pub struct OverdueCache {
    notes: NoteCache<Vec<Overdue>>,
    last: NoteCacheSync,
}

impl OverdueCache {
    pub fn new() -> Self {
        OverdueCache::default()
    }

    /// The tasks due before `today`.
    pub fn tasks(&mut self, index: &VaultIndex, today: Date, max: usize) -> FoundOverdue {
        let key = brulion_dates::iso_date(today);
        self.last = self.notes.sync(
            index,
            &key,
            false,
            &mut |path: &str, note: &ParsedNote| {
                let shared: SharedPath = Arc::from(path);
                note.tasks
                    .iter()
                    .filter(|t| is_overdue_task(t, today))
                    .filter_map(|t| {
                        t.due.map(|due| Overdue {
                            due,
                            path: shared.clone(),
                            task: Arc::clone(t),
                        })
                    })
                    .collect()
            },
            &|list: &Vec<Overdue>| !list.is_empty(),
            None,
        );
        // Notes by path, tasks in document order, then stably by the due date (time included).
        let mut all: Vec<&Overdue> = self.notes.values().values().flatten().collect();
        all.sort_by(|a, b| brulion_dates::compare_date_specs(&a.due, &b.due));
        FoundOverdue {
            total: all.len(),
            notes: self.notes.values().keys().cloned().collect(),
            tasks: all.into_iter().take(max).cloned().collect(),
        }
    }

    /// What the last `tasks()` looked at again (tests).
    pub fn last_sync(&self) -> &NoteCacheSync {
        &self.last
    }
}

// ---- the model ----------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
struct Day {
    date: Date,
    journal: String,
    items: Vec<CalendarEntry>,
    timed: usize,
    kinds: Vec<String>,
}

impl Day {
    fn new(date: Date) -> Self {
        Day {
            date,
            journal: String::new(),
            items: Vec::new(),
            timed: 0,
            kinds: Vec::new(),
        }
    }
}

/// What a rebuild computed (before it is compared with the days shown).
struct Computed {
    days: Vec<Day>,
    notes: HashSet<SharedPath>,
    item_count: usize,
    first_hour: i32,
    last_hour: i32,
    overdue: Vec<CalendarEntry>,
    overdue_count: usize,
}

/// The model of the calendar view.
pub struct CalendarModel {
    host: Rc<dyn PlanningHost>,
    events_source: Option<Rc<dyn EventSource>>,
    events_dirty: bool,
    calendar: Rc<RefCell<CalendarCache>>,
    overdue_tasks: Rc<RefCell<OverdueCache>>,
    mode: String,
    /// `None` = today.
    anchor: Option<Date>,
    today_text: String,
    today: Option<Date>,
    week_start: i32,
    locale: String,
    agenda_days: i32,
    range_start: Option<Date>,
    range_end: Option<Date>,
    /// The agenda's first day while it is shown: kept while the anchor moves inside its range.
    agenda_start: Option<Date>,
    range_week_start: Weekday,
    days: Vec<Day>,
    row_of: HashMap<Date, usize>,
    item_count: usize,
    overdue: Vec<CalendarEntry>,
    overdue_count: usize,
    first_hour: i32,
    last_hour: i32,
    revision: i32,
    max_all_day: usize,
    /// The notes the days' entries (journals included) and the overdue list came from.
    notes: HashSet<SharedPath>,
    built_serial: u64,
    built_version: i64,
    rebuilds: i32,
    refresh_delay: i32,
    refresh_timer_active: bool,
    midnight_ms: i64,
    completing: bool,
    rebuild_pending: bool,
    reset_pending: bool,
    active: bool,
    stale: bool,
    stale_reset: bool,
    events: Vec<CalendarEvent>,
}

impl std::fmt::Debug for CalendarModel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CalendarModel")
            .field("mode", &self.mode)
            .field("rows", &self.days.len())
            .finish()
    }
}

impl CalendarModel {
    /// A model of the current month over `host`'s index (the C++'s constructor: it builds its days
    /// at once; the events that took are in `take_events()`).
    pub fn new(host: Rc<dyn PlanningHost>) -> Self {
        let mut m = CalendarModel {
            host,
            events_source: None,
            events_dirty: false,
            calendar: Rc::new(RefCell::new(CalendarCache::new())),
            overdue_tasks: Rc::new(RefCell::new(OverdueCache::new())),
            mode: "month".to_owned(),
            anchor: None,
            today_text: String::new(),
            today: None,
            week_start: 0,
            locale: "pl".to_owned(),
            agenda_days: 28,
            range_start: None,
            range_end: None,
            agenda_start: None,
            range_week_start: Weekday::Monday,
            days: Vec::new(),
            row_of: HashMap::new(),
            item_count: 0,
            overdue: Vec::new(),
            overdue_count: 0,
            first_hour: 8,
            last_hour: 18,
            revision: 0,
            max_all_day: 0,
            notes: HashSet::new(),
            built_serial: 0,
            built_version: -1,
            rebuilds: 0,
            refresh_delay: 120,
            refresh_timer_active: false,
            midnight_ms: 0,
            completing: false,
            rebuild_pending: false,
            reset_pending: false,
            active: true,
            stale: false,
            stale_reset: false,
            events: Vec::new(),
        };
        m.schedule_midnight();
        m.rebuild(true);
        m
    }

    /// The caches of the range's entries and of the overdue list (default: the model's own).
    /// Widgets keep them across the models they create per publish. Set them before the model
    /// builds.
    pub fn set_caches(
        &mut self,
        calendar: Rc<RefCell<CalendarCache>>,
        overdue: Rc<RefCell<OverdueCache>>,
    ) {
        self.calendar = calendar;
        self.overdue_tasks = overdue;
    }

    /// The signals since the last call, in order.
    pub fn take_events(&mut self) -> Vec<CalendarEvent> {
        std::mem::take(&mut self.events)
    }

    fn emit(&mut self, event: CalendarEvent) {
        self.events.push(event);
    }

    fn emit_model(&mut self, event: ModelEvent<CalendarRole>) {
        self.events.push(CalendarEvent::Model(event));
    }

    // ---- QQmlParserStatus ---------------------------------------------------------------

    /// `classBegin()`: nothing is bound to the model yet — no rows until `component_complete()`.
    pub fn class_begin(&mut self) {
        self.completing = true;
        self.days.clear();
        self.row_of.clear();
        self.emit_model(ModelEvent::Reset);
        self.rebuild_pending = true;
        self.reset_pending = true;
    }

    /// `componentComplete()`: the days of the properties set meanwhile, built once.
    pub fn component_complete(&mut self) {
        self.completing = false;
        if self.rebuild_pending {
            self.rebuild(self.reset_pending);
        }
    }

    fn request_rebuild(&mut self, force_reset: bool) {
        if self.completing {
            self.rebuild_pending = true;
            self.reset_pending = self.reset_pending || force_reset;
            return;
        }
        self.rebuild(force_reset);
    }

    // ---- the rows -----------------------------------------------------------------------

    pub fn row_count(&self) -> usize {
        self.days.len()
    }

    /// Every role of row `r` (`None` past the end).
    pub fn row(&self, r: usize) -> Option<CalendarRow> {
        let day = self.days.get(r)?;
        let date = day.date;
        let locale = brulion_dates::ui_locale_or(&self.locale);
        let anchor = self.anchor();
        let today = self.current_day();
        let dow = brulion_dates::day_of_week(date);
        Some(CalendarRow {
            date: brulion_dates::iso_date(date),
            day: i32::from(date.day()),
            month: i32::from(date.month()),
            year: i32::from(date.year()),
            day_of_week: dow,
            in_month: self.mode != "month" || date.month() == anchor.month(),
            is_today: date == today,
            is_past: date < today,
            is_weekend: dow >= 6,
            is_selected: date == anchor,
            week_number: i32::from(date.iso_week_date().week()),
            journal_path: day.journal.clone(),
            has_journal: !day.journal.is_empty(),
            items: day.items.clone(),
            item_count: day.items.len(),
            timed_count: day.timed,
            kinds: day.kinds.clone(),
            open_kinds: open_kinds(&day.kinds),
            label: brulion_dates::format_date_short(date, locale, None),
            long_label: long_label(date, locale),
            ordered_items: open_entries_first(&day.items),
            all_day: all_day_entries(&day.items),
            timed: timed_lanes(&day.items),
        })
    }

    /// The entries of row `r` (journals excluded).
    pub fn items_of(&self, r: usize) -> &[CalendarEntry] {
        self.days.get(r).map_or(&[], |d| d.items.as_slice())
    }

    /// Row of `date` ("YYYY-MM-DD") in the model, `None` when not shown.
    pub fn row_for_date(&self, date: &str) -> Option<usize> {
        self.row_of.get(&parse_iso_date(date)?).copied()
    }

    // ---- properties ---------------------------------------------------------------------

    /// The open vault's index changed (a new index per vault, none while closed): every day anew
    /// (`setVaultIndex`).
    pub fn vault_index_changed(&mut self) {
        self.emit(CalendarEvent::VaultIndexChanged);
        self.request_rebuild(true);
    }

    pub fn mode(&self) -> &str {
        &self.mode
    }

    /// "month" | "week" | "agenda"; anything else is "month".
    pub fn set_mode(&mut self, mode: &str) {
        let m = if mode == "week" || mode == "agenda" {
            mode
        } else {
            "month"
        };
        if self.mode == m {
            return;
        }
        self.mode = m.to_owned();
        self.emit(CalendarEvent::ModeChanged);
        self.request_rebuild(true);
    }

    /// The selected day ("YYYY-MM-DD"); defines the range.
    pub fn anchor_date(&self) -> String {
        brulion_dates::iso_date(self.anchor())
    }

    pub fn set_anchor_date(&mut self, date: &str) {
        let picked = parse_iso_date(date);
        let Some(picked) = picked.filter(|p| *p != self.anchor()) else {
            if let Some(p) = picked
                && self.anchor.is_none()
            {
                self.anchor = Some(p); // pin it (today might change later)
            }
            return;
        };
        let old = self.anchor();
        self.anchor = Some(picked);
        self.emit(CalendarEvent::AnchorDateChanged);
        let (from, to) = self.range_for(picked);
        if Some(from) == self.range_start && Some(to) == self.range_end {
            // Same range: only the selection moves (and inMonth stays — same month in month mode).
            for x in [old, picked] {
                if let Some(&row) = self.row_of.get(&x) {
                    self.emit_model(ModelEvent::Changed {
                        first: row,
                        last: row,
                        roles: vec![CalendarRole::IsSelected],
                    });
                }
            }
            self.emit(CalendarEvent::RangeChanged); // showingToday, title stay correct
            return;
        }
        self.request_rebuild(true);
    }

    pub fn today_text(&self) -> &str {
        &self.today_text
    }

    /// Today ("YYYY-MM-DD"); "" follows the host's clock.
    pub fn set_today(&mut self, today: &str) {
        if self.today_text == today {
            return;
        }
        let old_anchor = self.anchor();
        self.today_text = today.to_owned();
        self.today = parse_iso_date(today);
        self.emit(CalendarEvent::TodayChanged);
        if self.anchor() != old_anchor {
            self.emit(CalendarEvent::AnchorDateChanged); // an unpinned anchor follows today
        }
        self.request_rebuild(true);
    }

    pub fn week_start(&self) -> i32 {
        self.week_start
    }

    /// First day of the week (1 = Monday … 7 = Sunday); 0 = the vault's setting.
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
        self.emit(CalendarEvent::WeekStartChanged);
        self.request_rebuild(true);
    }

    pub fn locale(&self) -> &str {
        &self.locale
    }

    /// "pl" (default) | "en" | "de": labels and titles.
    pub fn set_locale(&mut self, locale: &str) {
        if self.locale == locale {
            return;
        }
        self.locale = locale.to_owned();
        self.emit(CalendarEvent::LocaleChanged);
        self.request_rebuild(true);
    }

    pub fn agenda_days(&self) -> i32 {
        self.agenda_days
    }

    /// The agenda window's length in days (1–366).
    pub fn set_agenda_days(&mut self, days: i32) {
        let days = days.clamp(1, 366);
        if self.agenda_days == days {
            return;
        }
        self.agenda_days = days;
        self.emit(CalendarEvent::AgendaDaysChanged);
        if self.mode == "agenda" {
            self.request_rebuild(true);
        }
    }

    pub fn refresh_delay(&self) -> i32 {
        self.refresh_delay
    }

    /// The debounce of rebuilds after index changes, ms (default 120).
    pub fn set_refresh_delay(&mut self, msec: i32) {
        let msec = msec.max(0);
        if self.refresh_delay == msec {
            return;
        }
        self.refresh_delay = msec;
        self.emit(CalendarEvent::RefreshDelayChanged);
    }

    pub fn is_active(&self) -> bool {
        self.active
    }

    /// The days follow the index and the clock (false: a change only marks them stale; they are
    /// computed again when this is true again — a hidden view).
    pub fn set_active(&mut self, active: bool) {
        if self.active == active {
            return;
        }
        self.active = active;
        self.emit(CalendarEvent::ActiveChanged);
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
            if self.stale_reset {
                self.rebuild(true);
            } else {
                self.refresh_from_index();
            }
        }
    }

    /// An index change came while inactive: the days are computed when the model is active again.
    pub fn is_stale(&self) -> bool {
        self.stale
    }

    /// Rebuilds that computed the days (tests: a change without calendar entries computes nothing).
    pub fn rebuild_count(&self) -> i32 {
        self.rebuilds
    }

    /// The source of events not kept in the notes; `None`: the notes' entries only.
    pub fn set_events(&mut self, source: Option<Rc<dyn EventSource>>) {
        let same = match (&self.events_source, &source) {
            (None, None) => true,
            (Some(a), Some(b)) => Rc::ptr_eq(a, b),
            _ => false,
        };
        if same {
            return;
        }
        self.events_source = source;
        self.emit(CalendarEvent::EventsSourceChanged);
        self.request_rebuild(false);
    }

    pub fn has_events_source(&self) -> bool {
        self.events_source.is_some()
    }

    /// What the events source gives changed (`EventSource::eventsChanged`).
    pub fn events_changed(&mut self) {
        self.events_dirty = true;
        self.schedule_refresh();
    }

    pub fn range_start(&self) -> String {
        iso_date(self.range_start)
    }

    pub fn range_end(&self) -> String {
        iso_date(self.range_end)
    }

    fn range_pair(&self) -> (Date, Date) {
        let a = self.anchor();
        (self.range_start.unwrap_or(a), self.range_end.unwrap_or(a))
    }

    /// The header: "October 2026" / "October 12–18, 2026" / "October 15 – November 11, 2026"
    /// (Polish with genitive month names: "12–18 października 2026").
    pub fn title(&self) -> String {
        let loc = brulion_dates::ui_locale_or(&self.locale);
        if self.mode == "month" {
            let a = self.anchor();
            return format!(
                "{} {}",
                capitalized(brulion_dates::month_name(
                    i64::from(a.month()),
                    loc,
                    NameForm::Nominative
                )),
                a.year()
            );
        }
        let (a, b) = self.range_pair();
        range_title(a, b, loc)
    }

    /// The same for narrow headers: "October 2026" / "Oct 12–18" / "Sep 28 – Oct 4" (the year only
    /// when the range is not in today's year).
    pub fn short_title(&self) -> String {
        if self.mode == "month" {
            return self.title();
        }
        let loc = brulion_dates::ui_locale_or(&self.locale);
        let (a, b) = self.range_pair();
        let days = day_month_range(a, b, loc, NameForm::Short);
        let year = self.current_day().year();
        if a.year() == year && b.year() == year {
            return days;
        }
        with_year(&days, b.year(), loc)
    }

    /// The month shown by the month grid (also the anchor's month in other modes).
    pub fn display_year(&self) -> i32 {
        i32::from(self.anchor().year())
    }

    pub fn display_month(&self) -> i32 {
        i32::from(self.anchor().month())
    }

    /// The effective first weekday (1–7).
    pub fn effective_week_start(&self) -> i32 {
        i32::from(self.week_start_day().to_monday_one_offset())
    }

    /// The anchor is today (the "Today" button has nothing to do).
    pub fn showing_today(&self) -> bool {
        self.anchor() == self.current_day()
    }

    /// Entries (journals excluded) within the range.
    pub fn item_count(&self) -> usize {
        self.item_count
    }

    /// Open tasks due before today, oldest first (at most `MAX_OVERDUE`).
    pub fn overdue(&self) -> &[CalendarEntry] {
        &self.overdue
    }

    pub fn overdue_count(&self) -> usize {
        self.overdue_count
    }

    /// Week mode: the earliest / latest hour with a timed entry in the range (defaults 8 / 18).
    pub fn first_hour(&self) -> i32 {
        self.first_hour
    }

    pub fn last_hour(&self) -> i32 {
        self.last_hour
    }

    /// Grows with every rebuild that changed what the model shows.
    pub fn revision(&self) -> i32 {
        self.revision
    }

    /// The most all-day entries of a day of the range.
    pub fn max_all_day(&self) -> usize {
        self.max_all_day
    }

    // ---- navigation ---------------------------------------------------------------------

    pub fn next(&mut self) {
        let a = self.stepped(1);
        self.set_anchor_date(&brulion_dates::iso_date(a));
    }

    pub fn previous(&mut self) {
        let a = self.stepped(-1);
        self.set_anchor_date(&brulion_dates::iso_date(a));
    }

    /// The anchor a month or a week later (`periods` 1) or earlier (-1); in the agenda its weekday
    /// in the first week of the range after (before) the one holding it.
    fn stepped(&self, periods: i64) -> Date {
        let a = self.anchor();
        if self.mode == "month" {
            return brulion_dates::add_months(a, periods).unwrap_or(if periods < 0 {
                Date::MIN
            } else {
                Date::MAX
            });
        }
        if self.mode == "week" {
            return shift_days(a, 7 * periods);
        }
        // The agenda: from the range's first week, not from the anchor: the anchor may be in any
        // of its weeks (a day picked in the list), and the next range must start right after this
        // one.
        let (rs, re) = self.range_pair();
        let start = if self.range_start.is_some() && a >= rs && a <= re {
            rs
        } else {
            brulion_dates::start_of_week(a, self.week_start_day()).unwrap_or(a)
        };
        shift_days(
            start,
            periods * i64::from(self.agenda_days) + brulion_dates::days_to(start, a) % 7,
        )
    }

    /// The anchor = today.
    pub fn go_today(&mut self) {
        let t = brulion_dates::iso_date(self.current_day());
        self.set_anchor_date(&t);
    }

    /// Move the anchor by `days` (keyboard navigation); the range follows when it leaves it.
    pub fn move_anchor(&mut self, days: i32) {
        if let Some(target) = brulion_dates::add_days(self.anchor(), i64::from(days))
            && brulion_dates::is_supported_date(target)
        {
            self.set_anchor_date(&brulion_dates::iso_date(target));
        }
    }

    // ---- queries ------------------------------------------------------------------------

    fn read<R>(&self, f: impl FnOnce(Option<&VaultIndex>) -> R) -> R {
        read_index(&*self.host, f)
    }

    /// The entries of any day (not only the range): the journal first, then the entries as in
    /// `items`.
    pub fn day_items(&self, date: &str) -> Vec<CalendarEntry> {
        let Some(on) = parse_iso_date(date) else {
            return Vec::new();
        };
        let today = self.current_day();
        let mut out: Vec<CalendarEntry> = Vec::new();
        let have_index = self.read(|index| {
            let Some(index) = index else { return false };
            for MergedItem { item, reminder } in merge_reminders(calendar_items(index, on, on)) {
                if item.kind == CalendarKind::Journal {
                    out.insert(
                        0,
                        CalendarEntry {
                            key: format!("journal:{}", item.path),
                            kind: "journal".to_owned(),
                            variant: "neutral".to_owned(),
                            icon: "book-open".to_owned(),
                            title: item.title.to_string(),
                            path: item.path.to_string(),
                            ..CalendarEntry::default()
                        },
                    );
                    continue;
                }
                out.push(item_map(index, &item, today, reminder.as_ref()));
            }
            true
        });
        if !have_index {
            return Vec::new();
        }
        if let Some(source) = &self.events_source {
            for e in source.events_between(on, on) {
                out.push(event_map(&e, today));
            }
            out.sort_by_key(|m| {
                if m.kind == "journal" {
                    -1
                } else if m.minutes >= 0 {
                    m.minutes
                } else {
                    24 * 60
                }
            });
        }
        out
    }

    /// `day_items()` without the journal, the open entries first (stable) — the day panel's
    /// "Plan of the day".
    pub fn day_entries(&self, date: &str) -> Vec<CalendarEntry> {
        let entries: Vec<CalendarEntry> = self
            .day_items(date)
            .into_iter()
            .filter(|e| e.kind != "journal")
            .collect();
        open_entries_first(&entries)
    }

    /// The next open entries after `date` (its following days, at most 62 of them; no journal, no
    /// done or cancelled ones), by day and time, at most `limit` — the day panel's "Coming up".
    pub fn upcoming_entries(&self, date: &str, limit: usize) -> Vec<CalendarEntry> {
        let Some(on) = parse_iso_date(date) else {
            return Vec::new();
        };
        if limit == 0 {
            return Vec::new();
        }
        let from = shift_days(on, 1);
        let to = shift_days(on, 62);
        let today = self.current_day();
        let mut out: Vec<CalendarEntry> = Vec::new();
        let have_index = self.read(|index| {
            let Some(index) = index else { return false };
            for MergedItem { item, reminder } in merge_reminders(calendar_items(index, from, to)) {
                if item.kind == CalendarKind::Journal || item.kind == CalendarKind::Done {
                    continue;
                }
                let map = item_map(index, &item, today, reminder.as_ref());
                if !map.closed {
                    out.push(map);
                }
            }
            true
        });
        if !have_index {
            return Vec::new();
        }
        if let Some(source) = &self.events_source {
            for e in source.events_between(from, to) {
                // A multi-day event once, on its first day.
                if e.date == e.first_day || e.date == from {
                    out.push(event_map(&e, today));
                }
            }
        }
        out.sort_by(|a, b| {
            let ka = (
                a.date.as_str(),
                if a.minutes >= 0 { a.minutes } else { 24 * 60 },
            );
            let kb = (
                b.date.as_str(),
                if b.minutes >= 0 { b.minutes } else { 24 * 60 },
            );
            ka.cmp(&kb)
        });
        out.truncate(limit);
        out
    }

    /// The day has a daily note.
    pub fn day_has_journal(&self, date: &str) -> bool {
        let Some(on) = parse_iso_date(date) else {
            return false;
        };
        self.read(|index| {
            index.is_some_and(|index| {
                calendar_items(index, on, on)
                    .iter()
                    .any(|i| i.kind == CalendarKind::Journal)
            })
        })
    }

    /// `{ "YYYY-MM-DD": [kinds] }` for the date picker's and the reminder dialog's marks within
    /// [from, to] (at most 400 days after `from`).
    pub fn marks(&self, from: &str, to: &str) -> BTreeMap<String, Vec<String>> {
        let mut out = BTreeMap::new();
        let (Some(a), Some(b)) = (parse_iso_date(from), parse_iso_date(to)) else {
            return out;
        };
        if a > b {
            return out;
        }
        let b = if brulion_dates::days_to(a, b) > 400 {
            shift_days(a, 400)
        } else {
            b
        };
        let today = self.current_day();
        self.read(|index| {
            let Some(index) = index else { return };
            let mut kinds: HashMap<Date, Vec<String>> = HashMap::new();
            for item in calendar_items(index, a, b) {
                let k = match item.kind {
                    CalendarKind::Journal => "journal",
                    CalendarKind::Due => {
                        if item.date < today && item.status.is_some_and(|s| !is_closed(s)) {
                            "overdue"
                        } else {
                            "due"
                        }
                    }
                    CalendarKind::Scheduled | CalendarKind::Start => "scheduled",
                    CalendarKind::Reminder => {
                        if item.alarm {
                            "alarm"
                        } else {
                            "reminder"
                        }
                    }
                    CalendarKind::Done => "done",
                };
                let list = kinds.entry(item.date).or_default();
                if !list.iter().any(|x| x == k) {
                    list.push(k.to_owned());
                }
            }
            for (date, list) in kinds {
                out.insert(brulion_dates::iso_date(date), list);
            }
        });
        out
    }

    /// `items` (a day's entries, as `ordered_items`) as lines "time, title, state" — the state
    /// `done` or `cancelled` for a finished one — for the month's keyboard tooltip on the
    /// selected day.
    pub fn entry_lines(items: &[CalendarEntry], done: &str, cancelled: &str) -> String {
        let mut lines = Vec::new();
        for entry in items {
            let mut parts: Vec<&str> = Vec::new();
            for part in [entry.time.as_str(), entry.title.as_str()] {
                if !part.is_empty() {
                    parts.push(part);
                }
            }
            if entry.closed {
                parts.push(if entry.status == "cancelled" {
                    cancelled
                } else {
                    done
                });
            }
            lines.push(parts.join(", "));
        }
        lines.join("\n")
    }

    /// Month mode: the most entries of a day in each week of the range (one per row of seven
    /// days; empty in the other modes) — the month grid's row heights.
    pub fn week_loads(&self) -> Vec<usize> {
        let mut loads: Vec<usize> = Vec::new();
        if self.mode != "month" {
            return loads;
        }
        for (i, day) in self.days.iter().enumerate() {
            if i % 7 == 0 {
                loads.push(0);
            }
            if let Some(last) = loads.last_mut() {
                *last = (*last).max(day.items.len());
            }
        }
        loads
    }

    /// The heights of the month's week rows in `total` px (integers, summing to `total`): equal
    /// while every week's busiest day fits an equal row; else a week needs `header + load *
    /// per_item` (at least `min_row`): when all of them fit, each gets what it needs and an equal
    /// part of the rest; else the weeks needing less than their share get what they need and the
    /// busier ones share the rest equally (max-min fair).
    pub fn row_heights_for(
        loads: &[usize],
        total: f64,
        min_row: f64,
        header: f64,
        per_item: f64,
    ) -> Vec<f64> {
        let n = loads.len();
        let mut heights = Vec::new();
        if n == 0 || total <= 0.0 {
            return heights;
        }
        let nf = n as f64;
        let equal = total / nf;
        let mut need: Vec<f64> = Vec::with_capacity(n);
        let mut fits = true;
        for &load in loads {
            let h = min_row.max(header + load as f64 * per_item);
            fits = fits && h <= equal;
            need.push(h);
        }
        let needed: f64 = need.iter().sum();
        let mut fixed = vec![false; n];
        let mut level = equal;
        // Every week gets what it needs: the room left over shared equally.
        let all_needs = !fits && needed <= total;
        let extra = if all_needs {
            (total - needed) / nf
        } else {
            0.0
        };
        if !fits && !all_needs {
            // Max-min fair: the rows needing less than the level get what they need; the level is
            // what is left shared by the others, until no row falls under it.
            let mut more = true;
            while more {
                more = false;
                let mut given = 0.0;
                let mut open = 0usize;
                for i in 0..n {
                    if fixed[i] {
                        given += need[i];
                    } else {
                        open += 1;
                    }
                }
                if open == 0 {
                    break;
                }
                level = (total - given) / open as f64;
                for i in 0..n {
                    if !fixed[i] && need[i] < level {
                        fixed[i] = true;
                        more = true;
                    }
                }
            }
        }
        // Whole pixels, the last row taking what rounding left.
        let mut used = 0.0;
        for i in 0..n {
            let h = if i == n - 1 {
                total - used
            } else if all_needs {
                (need[i] + extra).round()
            } else if fits || !fixed[i] {
                level.round()
            } else {
                need[i].round()
            };
            heights.push(h);
            used += h;
        }
        heights
    }

    /// Rebuild now.
    pub fn refresh(&mut self) {
        self.refresh_timer_active = false;
        self.rebuild(false);
    }

    // ---- internals ----------------------------------------------------------------------

    fn current_day(&self) -> Date {
        self.today.unwrap_or_else(|| self.host.today())
    }

    fn anchor(&self) -> Date {
        self.anchor.unwrap_or_else(|| self.current_day())
    }

    fn week_start_day(&self) -> Weekday {
        if self.week_start > 0
            && let Some(w) = brulion_dates::weekday_of(self.week_start)
        {
            return w;
        }
        self.read(|index| index.map_or(Weekday::Monday, |i| i.config().week_starts_on))
    }

    /// [first, last] of the range for `anchor` in the current mode.
    fn range_for(&self, a: Date) -> (Date, Date) {
        let ws = self.week_start_day();
        let start_of = |d: Date| brulion_dates::start_of_week(d, ws).unwrap_or(d);
        let days = i64::from(self.agenda_days);
        if self.mode == "week" {
            let s = start_of(a);
            return (s, shift_days(s, 6));
        }
        if self.mode == "agenda" {
            // The days shown stay while a chosen anchor is among them (a day picked in the list),
            // unless the weeks now start on another day. An anchor that follows today still starts
            // them at today's week (a new week after midnight).
            if self.anchor.is_some()
                && let Some(start) = self.agenda_start
                && a >= start
                && a < shift_days(start, days)
                && start_of(start) == start
            {
                return (start, shift_days(start, days - 1));
            }
            let s = start_of(a);
            return (s, shift_days(s, days - 1));
        }
        let s = start_of(brulion_dates::start_of_month(a));
        (s, shift_days(s, 41))
    }

    fn schedule_refresh(&mut self) {
        if !self.active {
            self.stale = true;
            return;
        }
        if self.refresh_delay == 0 {
            self.refresh_from_index();
        } else {
            self.refresh_timer_active = true;
        }
    }

    /// The index changed (`VaultIndex::changed`): rebuild after the debounce, unless no changed
    /// note can show here.
    pub fn index_changed(&mut self) {
        self.schedule_refresh();
    }

    /// Whether the debounce timer runs (`QTimer::isActive`).
    pub fn refresh_timer_active(&self) -> bool {
        self.refresh_timer_active
    }

    /// The debounce timer fired.
    pub fn fire_refresh_timer(&mut self) {
        if self.refresh_timer_active {
            self.refresh_from_index();
        }
    }

    fn refresh_from_index(&mut self) {
        self.refresh_timer_active = false;
        self.stale = false;
        if self.events_dirty || !self.unaffected_by_index_changes() {
            self.rebuild(false);
        }
    }

    /// Nothing the days or the overdue list show can differ since the last rebuild: the changed
    /// notes gave no entries then and have none now. Then the days count as computed at the
    /// index's current version.
    fn unaffected_by_index_changes(&mut self) -> bool {
        let host = Rc::clone(&self.host);
        let (built_serial, built_version) = (self.built_serial, self.built_version);
        let notes = &self.notes;
        let now_version = read_index(&*host, |index| {
            let index = index?;
            if built_serial != index.serial() || built_version < 0 {
                return None;
            }
            if built_version == index.version() {
                return Some(built_version);
            }
            let changes = index.changes_since(built_version);
            if !changes.complete {
                return None;
            }
            // (Names do not matter: an entry shows its own note's title and text; a renamed note
            // is among the changed ones under both paths.)
            for path in &changes.notes {
                if notes.contains(path) {
                    return None;
                }
                if index.note(path).is_some_and(has_calendar_entries) {
                    return None;
                }
            }
            Some(index.version())
        });
        match now_version {
            Some(v) => {
                self.built_version = v;
                true
            }
            None => false,
        }
    }

    fn compute(&self, index: Option<&VaultIndex>, from: Date, to: Date, today: Date) -> Computed {
        let mut notes: HashSet<SharedPath> = HashSet::new();
        let mut by_date: HashMap<Date, Day> = HashMap::new();
        let mut item_count = 0usize;
        let mut first_hour = 24;
        let mut last_hour = -1;
        if let Some(index) = index {
            let items = self.calendar.borrow_mut().items(index, from, to);
            for MergedItem { item, reminder } in merge_reminders(items) {
                notes.insert(item.path.clone());
                let day = by_date
                    .entry(item.date)
                    .or_insert_with(|| Day::new(item.date));
                if item.kind == CalendarKind::Journal {
                    if day.journal.is_empty() {
                        day.journal = item.path.to_string();
                    }
                    if !day.kinds.iter().any(|k| k == "journal") {
                        day.kinds.push("journal".to_owned());
                    }
                    continue;
                }
                let map = item_map(index, &item, today, reminder.as_ref());
                let minutes = map.minutes;
                let mut mark = map.variant.clone();
                day.items.push(map);
                item_count += 1;
                if minutes >= 0 {
                    day.timed += 1;
                    first_hour = first_hour.min(minutes / 60);
                    last_hour = last_hour.max(minutes / 60);
                }
                if mark == "neutral" {
                    mark = "scheduled".to_owned();
                }
                if !day.kinds.contains(&mark) {
                    day.kinds.push(mark.clone());
                }
                // A merged reminder keeps its mark (a narrow cell's bell).
                if let Some(reminder) = &reminder
                    && mark != "done"
                {
                    let bell = if reminder.alarm { "alarm" } else { "reminder" };
                    if !day.kinds.iter().any(|k| k == bell) {
                        day.kinds.push(bell.to_owned());
                    }
                }
            }
        }

        // Events of other calendars: merged into the days, timed ones by time, all-day ones last.
        if let Some(source) = &self.events_source {
            let mut touched: HashSet<Date> = HashSet::new();
            for e in source.events_between(from, to) {
                let day = by_date.entry(e.date).or_insert_with(|| Day::new(e.date));
                let map = event_map(&e, today);
                let minutes = map.minutes;
                day.items.push(map);
                touched.insert(e.date);
                item_count += 1;
                if minutes >= 0 {
                    day.timed += 1;
                    first_hour = first_hour.min(minutes / 60);
                    last_hour = last_hour.max(minutes / 60);
                }
                if !day.kinds.iter().any(|k| k == "event") {
                    day.kinds.push("event".to_owned());
                }
            }
            for date in touched {
                if let Some(day) = by_date.get_mut(&date) {
                    day.items
                        .sort_by_key(|m| if m.minutes >= 0 { m.minutes } else { 24 * 60 });
                }
            }
        }

        let mut days = Vec::new();
        let mut cursor = Some(from);
        while let Some(date) = cursor {
            if date > to {
                break;
            }
            cursor = brulion_dates::add_days(date, 1);
            let day = by_date.remove(&date).unwrap_or_else(|| Day::new(date));
            if self.mode == "agenda"
                && day.items.is_empty()
                && day.journal.is_empty()
                && date != today
            {
                continue;
            }
            days.push(day);
        }

        // Overdue: open tasks whose (written) due date passed, oldest first (then by page and
        // line) — kept per note across index changes.
        let mut overdue = Vec::new();
        let mut overdue_count = 0usize;
        if let Some(index) = index {
            let found = self
                .overdue_tasks
                .borrow_mut()
                .tasks(index, today, MAX_OVERDUE);
            overdue_count = found.total;
            for path in &found.notes {
                notes.insert(path.clone());
            }
            let loc = brulion_dates::ui_locale_or(&self.locale);
            for item in &found.tasks {
                let task = &item.task;
                let due = &item.due;
                let note = index.note(&item.path);
                overdue.push(CalendarEntry {
                    key: format!("overdue:{}:{}", item.path, task.line),
                    kind: "due".to_owned(),
                    variant: "overdue".to_owned(),
                    icon: "calendar".to_owned(),
                    title: plain_text(&task.text),
                    path: item.path.to_string(),
                    line: task.line,
                    page_title: note.map(|n| n.title.clone()).unwrap_or_default(),
                    is_journal_page: note.is_some_and(|n| n.journal_date.is_some()),
                    due: due.to_string(),
                    due_label: human_date(due, loc, today),
                    time: clock_time(due.time),
                    minutes: -1,
                    is_task: true,
                    status: status_name(task.status).to_owned(),
                    closed: false,
                    overdue: true,
                    recurring: !task.recurrence.is_empty(),
                    alarm: false,
                    date: brulion_dates::iso_date(due.date),
                    spec: due.to_string(),
                    occurrence: false,
                    rule: task.recurrence.clone(),
                    priority: priority_name(task.priority).to_owned(),
                    ..CalendarEntry::default()
                });
            }
        }
        Computed {
            days,
            notes,
            item_count,
            first_hour,
            last_hour,
            overdue,
            overdue_count,
        }
    }

    fn rebuild(&mut self, force_reset: bool) {
        self.refresh_timer_active = false;
        self.rebuild_pending = false;
        self.reset_pending = false;
        self.stale = false;
        self.stale_reset = false;
        self.rebuilds += 1;
        let host = Rc::clone(&self.host);
        let (serial, version) =
            read_index(&*host, |i| i.map_or((0, -1), |i| (i.serial(), i.version())));
        self.built_serial = serial;
        self.built_version = version;
        let today = self.current_day();
        let (from, to) = self.range_for(self.anchor());
        let range_moved = Some(from) != self.range_start || Some(to) != self.range_end;
        self.events_dirty = false;
        let computed = read_index(&*host, |index| self.compute(index, from, to, today));
        let Computed {
            days,
            notes,
            item_count,
            first_hour,
            last_hour,
            overdue,
            overdue_count,
        } = computed;

        self.notes = notes;
        let same_rows = !force_reset
            && !range_moved
            && days.len() == self.days.len()
            && days.iter().zip(&self.days).all(|(a, b)| a.date == b.date);
        let max_all_day = days
            .iter()
            .map(|d| d.items.iter().filter(|e| e.minutes < 0).count())
            .max()
            .unwrap_or(0);
        let (first, last) = if first_hour <= last_hour {
            (first_hour, last_hour)
        } else {
            (8, 18)
        };
        let mut changed = !same_rows;
        if same_rows {
            // Only the days whose entries changed (an autosave touches one or two of 42).
            let mut changed_rows = Vec::new();
            for (i, day) in days.into_iter().enumerate() {
                if day == self.days[i] {
                    continue;
                }
                self.days[i] = day;
                changed_rows.push(i);
            }
            changed = !changed_rows.is_empty();
            for row in changed_rows {
                self.emit_model(ModelEvent::Changed {
                    first: row,
                    last: row,
                    roles: Vec::new(),
                });
            }
        } else {
            self.days = days;
            self.emit_model(ModelEvent::Reset);
            self.row_of.clear();
            for (i, day) in self.days.iter().enumerate() {
                self.row_of.insert(day.date, i);
            }
        }
        changed = changed
            || force_reset
            || item_count != self.item_count
            || overdue_count != self.overdue_count
            || first != self.first_hour
            || last != self.last_hour
            || max_all_day != self.max_all_day
            || overdue != self.overdue;
        self.range_start = Some(from);
        self.range_end = Some(to);
        self.agenda_start = if self.mode == "agenda" {
            Some(from)
        } else {
            None
        };
        let week_start = self.week_start_day();
        let range_shown = force_reset || range_moved || week_start != self.range_week_start;
        self.range_week_start = week_start;
        if changed {
            self.item_count = item_count;
            self.overdue = overdue;
            self.overdue_count = overdue_count;
            self.first_hour = first;
            self.last_hour = last;
            self.max_all_day = max_all_day;
            self.revision += 1;
        }
        if range_shown {
            self.emit(CalendarEvent::RangeChanged);
        }
        if changed {
            self.emit(CalendarEvent::ItemsChanged);
        }
    }

    // ---- the clock ----------------------------------------------------------------------

    fn schedule_midnight(&mut self) {
        self.midnight_ms = midnight_delay_ms(self.host.now());
    }

    /// The midnight timer's delay in ms (the owner starts a single-shot timer with it, and calls
    /// `fire_midnight()`).
    pub fn midnight_timer_ms(&self) -> i64 {
        self.midnight_ms
    }

    /// The midnight timer fired: a model that follows the clock moves on to the new day.
    pub fn fire_midnight(&mut self) {
        if self.today.is_none() {
            // following the system clock, as current_day() does
            self.emit(CalendarEvent::TodayChanged);
            if self.anchor.is_none() {
                self.emit(CalendarEvent::AnchorDateChanged);
            }
            if self.active {
                self.rebuild(true);
            } else {
                self.stale = true;
                self.stale_reset = true;
            }
        }
        self.schedule_midnight();
    }
}

/// The delay until 00:00:05 of the next day, in ms, at least a second and at most a day.
pub fn midnight_delay_ms(now: jiff::civil::DateTime) -> i64 {
    let since_midnight =
        (i64::from(now.hour()) * 3600 + i64::from(now.minute()) * 60 + i64::from(now.second()))
            * 1000
            + i64::from(now.subsec_nanosecond()) / 1_000_000;
    (24 * 3600 * 1000 + 5000 - since_midnight).clamp(1000, 24 * 3600 * 1000)
}

/// The entry of `item`; `reminder`: the task's reminder of the same day it carries.
fn item_map(
    index: &VaultIndex,
    item: &CalendarItem,
    today: Date,
    reminder: Option<&CalendarItem>,
) -> CalendarEntry {
    let is_task = item.kind != CalendarKind::Reminder || item.status.is_some();
    let closed = item.status.is_some_and(is_closed);
    let note = index.note(&item.path);
    let overdue = item.kind == CalendarKind::Due
        && !closed
        && item.status.is_some()
        && item.date < today
        && is_written_due(note, item);
    let variant = match item.kind {
        CalendarKind::Journal => "neutral",
        CalendarKind::Due => {
            if closed {
                "done"
            } else if overdue {
                "overdue"
            } else {
                "due"
            }
        }
        CalendarKind::Scheduled => {
            if closed {
                "done"
            } else {
                "scheduled"
            }
        }
        CalendarKind::Start => {
            if closed {
                "done"
            } else {
                "neutral"
            }
        }
        CalendarKind::Reminder => {
            if closed {
                "done"
            } else if item.alarm {
                "alarm"
            } else {
                "reminder"
            }
        }
        CalendarKind::Done => "done",
    };
    // A task's date carrying its reminder: at the reminder's time unless the date has its own.
    let at: Option<Time> = item.time.or(reminder.and_then(|r| r.time));
    let time = clock_time(at);
    CalendarEntry {
        key: format!(
            "{}:{}:{}:{}",
            kind_name(item.kind),
            item.path,
            item.line,
            time
        ),
        kind: kind_name(item.kind).to_owned(),
        variant: variant.to_owned(),
        icon: icon_for(variant, item.kind).to_owned(),
        time,
        minutes: at.map_or(-1, |t| i32::from(t.hour()) * 60 + i32::from(t.minute())),
        title: plain_text(&item.title),
        path: item.path.to_string(),
        line: item.line,
        page_title: note.map(|n| n.title.clone()).unwrap_or_default(),
        is_journal_page: note.is_some_and(|n| n.journal_date.is_some()),
        is_task,
        status: item
            .status
            .map(|s| status_name(s).to_owned())
            .unwrap_or_default(),
        closed,
        overdue,
        recurring: item.recurring,
        alarm: reminder.map_or(item.alarm, |r| r.alarm),
        with_reminder: reminder.is_some(),
        reminder_spec: reminder
            .and_then(|r| r.written.as_ref())
            .map(|w| w.to_string())
            .unwrap_or_default(),
        date: brulion_dates::iso_date(item.date),
        // The token as written (its menu), and whether this is another date of its series.
        spec: item
            .written
            .as_ref()
            .map(|w| w.to_string())
            .unwrap_or_default(),
        occurrence: item
            .written
            .as_ref()
            .is_some_and(|w| w.date != item.date || w.time != item.time),
        rule: item.rule.clone(),
        priority: priority_name(item.priority).to_owned(),
        all_day: at.is_none(),
        ..CalendarEntry::default()
    }
}

/// The entry of an event of another calendar.
fn event_map(e: &ExternalEvent, today: Date) -> CalendarEntry {
    let first = e.date == e.first_day;
    let start = e.start.filter(|_| !e.all_day && first);
    let timed = start.is_some();
    let end_time = if !e.all_day && e.date == e.last_day {
        clock_time(e.end)
    } else {
        String::new()
    };
    CalendarEntry {
        key: format!("event:{}:{}", e.key, brulion_dates::iso_date(e.date)),
        kind: "event".to_owned(),
        variant: "event".to_owned(),
        icon: (if e.recurring {
            "repeat"
        } else {
            "calendar-clock"
        })
        .to_owned(),
        time: clock_time(start),
        minutes: start.map_or(-1, |t| i32::from(t.hour()) * 60 + i32::from(t.minute())),
        title: e.title.clone(),
        page_title: e.calendar_name.clone(),
        recurring: e.recurring,
        date: brulion_dates::iso_date(e.date),
        color: e.color.clone(),
        calendar_name: e.calendar_name.clone(),
        location: e.location.clone(),
        end_minutes: match (end_time.is_empty(), e.end) {
            (false, Some(t)) => i32::from(t.hour()) * 60 + i32::from(t.minute()),
            _ => -1,
        },
        end_time,
        event_key: e.key.clone(),
        all_day: e.all_day || !timed,
        multi_day: e.first_day != e.last_day,
        continued: !first,
        read_only: e.read_only,
        past: e.last_day < today,
        ..CalendarEntry::default()
    }
}
