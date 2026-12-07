//! Index queries, calendars, day plan, Dataview, Views, and task status updates
//! (`workspacequery.cpp`).

use std::collections::HashMap;
use std::rc::Rc;

use brulion_app_editor::host::{ValueMap, WriteResult};
use brulion_app_editor::taskhelpers::stop_task_clocks_in;
use brulion_dataview::context::StatFn;
use brulion_dataview::msg::Translate;
use brulion_dates::{iso_date, parse_iso_date};
use brulion_index::indexcache::FileStat as IndexFileStat;
use brulion_index::query::{QueryItem, QueryOptions, parse_query};
use brulion_index::tr::fill;
use brulion_index::{QueryCache, Tr};
use brulion_markdown::logbook::{StatusLogOptions, set_task_status_logged, task_block_line};
use brulion_markdown::{TaskStatus, Value, remove_task_marker};
use brulion_notebook::dialect_config;
use brulion_notebook::json::{
    calendar_item_json, dataview_inline_json, dataview_result_json, query_item_json,
    query_type_name, search_hit_json, task_status_name,
};
use brulion_notebook::tasktools::running_clock_places;
use brulion_notebook::views::{ViewRequest, run_view};
use brulion_qt::simplified;
use brulion_qtjson::{Object, Value as JsonValue};
use brulion_reminders::{CalendarCache, day_plan};
use brulion_tr::tr;
use brulion_util::paths;
use brulion_util::strings::utf16_len;
use jiff::civil::{DateTime, Time};

use crate::host::WorkspaceEvent;
use crate::workspace::Workspace;

/// Maximum cached calendar date ranges (`Workspace::MaxCachedRanges`).
pub const MAX_CACHED_RANGES: usize = 8;
/// Maximum cached query / dataview / base entries per cache (`Workspace::MaxCachedQueries`).
pub const MAX_CACHED_QUERIES: usize = 16;
/// Drop a query cache entry if it matches more items than this (`Workspace::MaxCachedQueryMatches`).
pub const MAX_CACHED_QUERY_MATCHES: usize = 20_000;

/// One journal entry returned by [`Workspace::journals`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct JournalEntry {
    pub date: String,
    pub path: String,
    pub title: String,
}

/// One backlink row returned by [`Workspace::backlinks`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BacklinkRow {
    pub path: String,
    pub title: String,
    pub line: usize,
    pub journal: String,
    pub text: String,
    pub block_id: String,
}

/// One unlinked-reference row returned by [`Workspace::unlinked_references`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct UnlinkedRefRow {
    pub path: String,
    pub title: String,
    pub line: usize,
    pub excerpt: String,
}

/// One tag summary row returned by [`Workspace::tag_list`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TagRow {
    pub tag: String,
    pub display: String,
    pub count: usize,
}

/// One day-plan row returned by [`Workspace::day_plan`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DayPlanRow {
    pub time: String,
    pub title: String,
    pub path: String,
    pub line: usize,
    pub status: String,
    pub due: bool,
    pub scheduled: bool,
    pub reminder: bool,
    pub alarm: bool,
    pub recurring: bool,
}

/// Translates Dataview/Bases messages through [`brulion_tr`].
#[derive(Debug, Default, Clone, Copy)]
struct BrulionTranslate;

impl Translate for BrulionTranslate {
    fn translate(&self, context: &str, source: &str, n: Option<i64>) -> String {
        let translated = brulion_tr::translate(context, source, "");
        match n {
            Some(v) if v >= 0 => translated.replace("%n", &v.to_string()),
            _ => translated,
        }
    }
}

fn translate_index_tr(msg: &Tr) -> String {
    let translated = brulion_tr::translate(msg.context, msg.source, "");
    fill(&translated, &msg.args)
}

/// Convert a [`brulion_qtjson::Value`] into a [`brulion_markdown::Value`].
pub fn qtjson_value_to_markdown(value: &JsonValue) -> Value {
    match value {
        JsonValue::Null | JsonValue::Undefined => Value::Null,
        JsonValue::Bool(b) => Value::Bool(*b),
        JsonValue::Integer(i) => Value::Int(*i),
        JsonValue::Double(d) => Value::Double(*d),
        JsonValue::String(s) => Value::String(s.as_str().to_owned()),
        JsonValue::Array(items) => {
            Value::List(items.iter().map(qtjson_value_to_markdown).collect())
        }
        JsonValue::Object(obj) => Value::Map(qtjson_object_to_value_map(obj)),
    }
}

/// Convert a [`brulion_qtjson::Object`] into a [`ValueMap`].
pub fn qtjson_object_to_value_map(obj: &Object) -> ValueMap {
    let mut out = ValueMap::new();
    for (k, v) in obj.iter() {
        out.insert(k.as_str().to_owned(), qtjson_value_to_markdown(v));
    }
    out
}

/// Parse a task status string (`todo`/`open`, `doing`, `done`, `cancelled`/`canceled`, `deferred`).
pub fn status_from_name(name: &str) -> Option<TaskStatus> {
    match name.trim().to_lowercase().as_str() {
        "todo" | "open" => Some(TaskStatus::Todo),
        "doing" => Some(TaskStatus::Doing),
        "done" => Some(TaskStatus::Done),
        "cancelled" | "canceled" => Some(TaskStatus::Cancelled),
        "deferred" => Some(TaskStatus::Deferred),
        _ => None,
    }
}

/// One line of plain text, truncated to 300 UTF-16 code units with `…` (`shortText`).
pub(crate) fn short_text(text: &str) -> String {
    let out = simplified(text);
    if utf16_len(&out) > 300 {
        format!("{}…", brulion_qt::left(&out, 299))
    } else {
        out
    }
}

/// LRU cache capped at `max` entries (most recently used first).
#[derive(Debug)]
struct RecentCaches<C> {
    max: usize,
    entries: Vec<(String, C)>,
}

impl<C: Default> RecentCaches<C> {
    fn new(max: usize) -> Self {
        Self {
            max,
            entries: Vec::new(),
        }
    }

    fn get_mut(&mut self, key: &str) -> &mut C {
        if let Some(pos) = self.entries.iter().position(|(k, _)| k == key) {
            if pos != 0 {
                let entry = self.entries.remove(pos);
                self.entries.insert(0, entry);
            }
            return &mut self.entries[0].1;
        }
        self.entries.insert(0, (key.to_owned(), C::default()));
        while self.entries.len() > self.max {
            self.entries.pop();
        }
        &mut self.entries[0].1
    }

    fn remove(&mut self, key: &str) {
        self.entries.retain(|(k, _)| k != key);
    }

    fn keys(&self) -> Vec<String> {
        self.entries.iter().map(|(k, _)| k.clone()).collect()
    }
}

/// Cached Dataview / Base result, valid for `(version, minute)`.
#[derive(Debug, Default)]
struct DataviewEntry {
    version: i64,
    minute: Option<DateTime>,
    result: ValueMap,
}

/// Per-workspace query, calendar, dataview, and base caches (`Workspace::ListCaches`).
#[derive(Debug)]
pub(crate) struct ListCaches {
    ranges: RecentCaches<CalendarCache>,
    queries: RecentCaches<QueryCache>,
    dataview: RecentCaches<DataviewEntry>,
    view_queries: RecentCaches<QueryCache>,
    bases: RecentCaches<DataviewEntry>,
    inline_queries: RecentCaches<DataviewEntry>,
}

impl Default for ListCaches {
    fn default() -> Self {
        Self {
            ranges: RecentCaches::new(MAX_CACHED_RANGES),
            queries: RecentCaches::new(MAX_CACHED_QUERIES),
            dataview: RecentCaches::new(MAX_CACHED_QUERIES),
            view_queries: RecentCaches::new(MAX_CACHED_QUERIES),
            bases: RecentCaches::new(MAX_CACHED_QUERIES),
            inline_queries: RecentCaches::new(4 * MAX_CACHED_QUERIES),
        }
    }
}

fn minute_floor(dt: DateTime) -> DateTime {
    let t = Time::new(dt.hour(), dt.minute(), 0, 0).unwrap_or_default();
    dt.date().to_datetime(t)
}

impl Workspace {
    /// Keys of currently cached calendar range and query lists (for tests: `Workspace::cachedLists`).
    pub fn cached_lists(&self) -> Vec<String> {
        let Some(caches) = self.list_caches.as_ref() else {
            return Vec::new();
        };
        let mut out = caches.ranges.keys();
        out.extend(caches.queries.keys());
        out
    }

    fn list_caches_mut(&mut self) -> &mut ListCaches {
        self.list_caches.get_or_insert_with(ListCaches::default)
    }

    /// Snapshot file stats from the vault for read-only Dataview/Base `file.size` / `file.mtime`.
    fn vault_stat_fn(&self) -> Option<Rc<StatFn>> {
        let vault = self.vault.as_ref()?;
        let mut map: HashMap<String, IndexFileStat> = HashMap::new();
        for f in vault.files() {
            if !f.is_dir {
                map.insert(
                    f.path,
                    IndexFileStat {
                        size: f.size,
                        mtime_ms: f.mtime,
                    },
                );
            }
        }
        Some(Rc::new(move |p: &str| map.get(p).cloned()))
    }

    // ---- Journals ------------------------------------------------------------------------------

    /// Total number of indexed journal notes (`Workspace::journalCount`).
    pub fn journal_count(&self) -> usize {
        self.index.as_ref().map_or(0, |idx| idx.journal_count())
    }

    /// Slice of indexed journals newest first (`Workspace::journals`).
    pub fn journals(&self, offset: usize, limit: usize) -> Vec<JournalEntry> {
        let Some(index) = self.index.as_ref() else {
            return Vec::new();
        };
        if limit == 0 {
            return Vec::new();
        }
        let all = index.journals();
        all.iter()
            .skip(offset)
            .take(limit)
            .map(|j| JournalEntry {
                date: iso_date(j.date),
                path: j.path.to_string(),
                title: paths::page_title(&j.path).to_owned(),
            })
            .collect()
    }

    /// Sorted, deduplicated ISO dates of journals in `[from, to]` (`Workspace::journalDates`).
    pub fn journal_dates(&self, from: &str, to: &str) -> Vec<String> {
        let (Some(index), Some(a), Some(b)) = (
            self.index.as_ref(),
            parse_iso_date(from),
            parse_iso_date(to),
        ) else {
            return Vec::new();
        };
        if a > b {
            return Vec::new();
        }
        let mut out: Vec<String> = index
            .journals()
            .iter()
            .filter(|j| j.date >= a && j.date <= b)
            .map(|j| iso_date(j.date))
            .collect();
        out.sort();
        out.dedup();
        out
    }

    /// Map of calendar cell ISO dates that have journal notes → `["journal"]`
    /// (`Workspace::journalMarks`).
    pub fn journal_marks(&self, cell_dates: &[String]) -> HashMap<String, Vec<String>> {
        let mut marks = HashMap::new();
        let (Some(first), Some(last)) = (cell_dates.first(), cell_dates.last()) else {
            return marks;
        };
        for date in self.journal_dates(first, last) {
            marks.insert(date, vec!["journal".to_owned()]);
        }
        marks
    }

    // ---- Search, backlinks, tags, calendar -----------------------------------------------------

    /// Full-text search across indexed notes (`Workspace::search`).
    pub fn search(&self, query: &str, limit: usize) -> Vec<ValueMap> {
        let Some(index) = self.index.as_ref() else {
            return Vec::new();
        };
        if query.trim().is_empty() || limit == 0 {
            return Vec::new();
        }
        let config = self
            .vault
            .as_ref()
            .map(|v| dialect_config(v.config()))
            .unwrap_or_default();
        index
            .search(query, limit)
            .iter()
            .map(|hit| qtjson_object_to_value_map(&search_hit_json(hit, &config)))
            .collect()
    }

    /// Backlinks pointing to `path` (`Workspace::backlinks`).
    pub fn backlinks(&self, path: &str) -> Vec<BacklinkRow> {
        let Some(index) = self.index.as_ref() else {
            return Vec::new();
        };
        let norm = paths::normalize(path);
        index
            .backlinks(&norm)
            .into_iter()
            .map(|b| {
                let note = index.note(&b.path);
                let title = note
                    .map(|n| n.title.clone())
                    .unwrap_or_else(|| paths::page_title(&b.path).to_owned());
                let mut text = String::new();
                let mut block_id = String::new();
                if let (Some(n), Some(idx)) = (note, b.block)
                    && let Some(block) = n.blocks.get(idx)
                {
                    text = short_text(&block.text);
                    block_id = block.id.clone();
                }
                BacklinkRow {
                    path: b.path.to_string(),
                    title,
                    line: b.link.line,
                    journal: self.journal_date(&b.path),
                    text,
                    block_id,
                }
            })
            .collect()
    }

    /// Plain-text unlinked mentions of `path` (`Workspace::unlinkedReferences`).
    pub fn unlinked_references(&self, path: &str) -> Vec<UnlinkedRefRow> {
        let Some(index) = self.index.as_ref() else {
            return Vec::new();
        };
        let norm = paths::normalize(path);
        index
            .unlinked_references(&norm)
            .into_iter()
            .map(|r| UnlinkedRefRow {
                path: r.path.to_string(),
                title: paths::page_title(&r.path).to_owned(),
                line: r.line,
                excerpt: r.excerpt,
            })
            .collect()
    }

    /// All tags in use with display spelling and count (`Workspace::tagList`).
    pub fn tag_list(&self) -> Vec<TagRow> {
        let Some(index) = self.index.as_ref() else {
            return Vec::new();
        };
        index
            .tags()
            .iter()
            .map(|t| TagRow {
                tag: t.tag.clone(),
                display: if t.display.is_empty() {
                    t.tag.clone()
                } else {
                    t.display.clone()
                },
                count: t.count,
            })
            .collect()
    }

    /// Calendar items in `[from, to]` (at most 400 days) (`Workspace::calendarItems`).
    pub fn calendar_items(&mut self, from: &str, to: &str) -> Vec<ValueMap> {
        let (Some(a), Some(b)) = (parse_iso_date(from), parse_iso_date(to)) else {
            return Vec::new();
        };
        if self.index.is_none() || a > b {
            return Vec::new();
        }
        let span_days = a.until(b).map(|s| s.get_days()).unwrap_or(i32::MAX);
        if span_days > 400 {
            return Vec::new();
        }
        let key = format!("{}|{}", iso_date(a), iso_date(b));
        let index = self.index.as_ref().unwrap();
        let caches = self.list_caches.get_or_insert_with(ListCaches::default);
        let cache = caches.ranges.get_mut(&key);
        cache
            .items(index, a, b)
            .iter()
            .map(|item| qtjson_object_to_value_map(&calendar_item_json(item)))
            .collect()
    }

    /// Day plan rows for ISO `date` (`Workspace::dayPlan`).
    pub fn day_plan(&mut self, date: &str) -> Vec<DayPlanRow> {
        let Some(day) = parse_iso_date(date) else {
            return Vec::new();
        };
        if self.index.is_none() {
            return Vec::new();
        }
        let key = format!("{}|{}", iso_date(day), iso_date(day));
        let index = self.index.as_ref().unwrap();
        let caches = self.list_caches.get_or_insert_with(ListCaches::default);
        let cache = caches.ranges.get_mut(&key);
        let items = cache.items(index, day, day);
        day_plan(&items, day)
            .into_iter()
            .map(|e| DayPlanRow {
                time: e
                    .time
                    .map(|t| format!("{:02}:{:02}", t.hour(), t.minute()))
                    .unwrap_or_default(),
                title: e.title,
                path: e.path.to_string(),
                line: e.line,
                status: e
                    .status
                    .map(|s| task_status_name(s).to_owned())
                    .unwrap_or_default(),
                due: e.due,
                scheduled: e.scheduled,
                reminder: e.reminder,
                alarm: e.alarm,
                recurring: e.recurring,
            })
            .collect()
    }

    // ---- QueryHost -----------------------------------------------------------------------------

    fn query_item_map(&self, item: &QueryItem) -> ValueMap {
        self.index
            .as_ref()
            .map(|idx| qtjson_object_to_value_map(&query_item_json(idx, item)))
            .unwrap_or_default()
    }

    /// Run a Brulion ```` ```query ```` block (`Workspace::runQuery`).
    pub fn run_query(&mut self, source: &str, current_path: &str) -> ValueMap {
        let mut out = ValueMap::new();
        out.insert("ok".into(), Value::Bool(false));
        out.insert("error".into(), Value::String(String::new()));
        out.insert("type".into(), Value::String("blocks".into()));
        out.insert("total".into(), Value::Int(0));
        out.insert("items".into(), Value::List(Vec::new()));
        out.insert("groups".into(), Value::List(Vec::new()));
        out.insert("complete".into(), Value::Bool(!self.indexing()));

        if self.index.is_none() || self.vault.is_none() {
            out.insert(
                "error".into(),
                Value::String(tr!("brulion::shell::Workspace", "No notebook is open.")),
            );
            return out;
        }
        let query = match parse_query(source) {
            Ok(q) => q,
            Err(err) => {
                out.insert("error".into(), Value::String(translate_index_tr(&err)));
                return out;
            }
        };
        let current = self.now();
        let week_starts_on = dialect_config(self.vault.as_ref().unwrap().config()).week_starts_on;
        let options = QueryOptions {
            current_path: paths::normalize(current_path),
            now: Some(current.time()),
            ..QueryOptions::default()
        };
        let key = format!("{source}\x1f{}", options.current_path);
        let result = {
            let index = self.index.as_ref().unwrap();
            let caches = self.list_caches.get_or_insert_with(ListCaches::default);
            let cache = caches.queries.get_mut(&key);
            let res = cache.run(&query, index, current.date(), week_starts_on, &options);
            if cache.total() > MAX_CACHED_QUERY_MATCHES {
                caches.queries.remove(&key);
            }
            res
        };
        let items: Vec<Value> = result
            .items
            .iter()
            .map(|item| Value::Map(self.query_item_map(item)))
            .collect();
        let groups: Vec<Value> = result
            .groups
            .iter()
            .map(|group| {
                let group_items: Vec<Value> = group
                    .items
                    .iter()
                    .map(|item| Value::Map(self.query_item_map(item)))
                    .collect();
                let label = group
                    .label_tr
                    .as_ref()
                    .map(translate_index_tr)
                    .unwrap_or_else(|| group.label.clone());
                let mut g = ValueMap::new();
                g.insert("key".into(), Value::String(group.key.clone()));
                g.insert("label".into(), Value::String(label));
                g.insert("items".into(), Value::List(group_items));
                Value::Map(g)
            })
            .collect();
        out.insert("ok".into(), Value::Bool(true));
        out.insert(
            "type".into(),
            Value::String(query_type_name(result.kind).into()),
        );
        out.insert("total".into(), Value::Int(result.total as i64));
        out.insert("items".into(), Value::List(items));
        out.insert("groups".into(), Value::List(groups));
        out
    }

    /// Run a ```` ```dataview ```` block (`Workspace::runDataview`).
    pub fn run_dataview(&mut self, source: &str, current_path: &str) -> ValueMap {
        let mut out = ValueMap::new();
        out.insert("ok".into(), Value::Bool(false));
        out.insert("error".into(), Value::String(String::new()));
        out.insert("type".into(), Value::String("list".into()));
        out.insert("total".into(), Value::Int(0));
        out.insert("items".into(), Value::List(Vec::new()));
        out.insert("groups".into(), Value::List(Vec::new()));
        out.insert("columns".into(), Value::StringList(Vec::new()));
        out.insert("complete".into(), Value::Bool(!self.indexing()));

        if self.index.is_none() || self.vault.is_none() {
            out.insert(
                "error".into(),
                Value::String(tr!("brulion::shell::Workspace", "No notebook is open.")),
            );
            return out;
        }
        let path = paths::normalize(current_path);
        let now = self.now();
        let minute = minute_floor(now);
        let version = self.index.as_ref().unwrap().version();
        let key = format!("{source}\x1f{path}");
        {
            let caches = self.list_caches_mut();
            let cached = caches.dataview.get_mut(&key);
            if cached.version == version
                && cached.minute == Some(minute)
                && !cached.result.is_empty()
            {
                let mut result = cached.result.clone();
                result.insert("complete".into(), Value::Bool(!self.indexing()));
                return result;
            }
        }

        let translate = BrulionTranslate;
        let parsed = match brulion_dataview::parse_query(source) {
            Ok(q) => q,
            Err(err) => {
                out.insert("error".into(), Value::String(err.text(&translate)));
                return out;
            }
        };
        let options = brulion_dataview::Options {
            current_path: path,
            now,
            week_start: dialect_config(self.vault.as_ref().unwrap().config()).week_starts_on,
            time_zone: self.timezone.clone(),
            stat: self.vault_stat_fn(),
            translate: Rc::new(BrulionTranslate),
            ..brulion_dataview::Options::default()
        };
        let index = self.index.as_ref().unwrap();
        match brulion_dataview::run_query(&parsed, index, &options) {
            Err(err) => {
                out.insert("error".into(), Value::String(err.text(&translate)));
            }
            Ok(result) => {
                let json = dataview_result_json(index, &result);
                for (k, v) in qtjson_object_to_value_map(&json) {
                    out.insert(k, v);
                }
                out.insert("ok".into(), Value::Bool(true));
            }
        }
        let caches = self.list_caches_mut();
        let cached = caches.dataview.get_mut(&key);
        cached.version = version;
        cached.minute = Some(minute);
        cached.result = out.clone();
        out
    }

    /// Evaluate an inline Dataview expression (`Workspace::evaluateDataview`).
    pub fn evaluate_dataview(&mut self, expression: &str, current_path: &str) -> ValueMap {
        if self.index.is_none() || self.vault.is_none() {
            return qtjson_object_to_value_map(&dataview_inline_json(None));
        }
        let path = paths::normalize(current_path);
        let now = self.now();
        let minute = minute_floor(now);
        let version = self.index.as_ref().unwrap().version();
        let key = format!("{expression}\x1f{path}");
        {
            let caches = self.list_caches_mut();
            let cached = caches.inline_queries.get_mut(&key);
            if cached.version == version
                && cached.minute == Some(minute)
                && !cached.result.is_empty()
            {
                return cached.result.clone();
            }
        }
        let options = brulion_dataview::Options {
            current_path: path,
            now,
            week_start: dialect_config(self.vault.as_ref().unwrap().config()).week_starts_on,
            time_zone: self.timezone.clone(),
            stat: self.vault_stat_fn(),
            translate: Rc::new(BrulionTranslate),
            ..brulion_dataview::Options::default()
        };
        let value =
            brulion_dataview::evaluate_inline(expression, self.index.as_ref().unwrap(), &options);
        let result = qtjson_object_to_value_map(&dataview_inline_json(value.as_ref()));
        let caches = self.list_caches_mut();
        let cached = caches.inline_queries.get_mut(&key);
        cached.version = version;
        cached.minute = Some(minute);
        cached.result = result.clone();
        result
    }

    /// Run a database view (```` ```query ```` with `view:`, ```` ```base ````, `.base`, or
    /// Dataview `CALENDAR`) (`Workspace::runView`).
    pub fn run_view(
        &mut self,
        language: &str,
        source: &str,
        current_path: &str,
        state: &ValueMap,
    ) -> ValueMap {
        if self.index.is_none() || self.vault.is_none() {
            let mut out = ValueMap::new();
            out.insert("ok".into(), Value::Bool(false));
            out.insert(
                "error".into(),
                Value::String(tr!("brulion::shell::Workspace", "No notebook is open.")),
            );
            out.insert("language".into(), Value::String(language.to_owned()));
            out.insert("complete".into(), Value::Bool(!self.indexing()));
            return out;
        }
        let path = paths::normalize(current_path);
        let config = self.vault.as_ref().unwrap().config().clone();
        let now = self.now();
        let mut request = ViewRequest::new(now, self.timezone.clone());
        request.current_path = path.clone();
        request.week_start = dialect_config(&config).week_starts_on;
        request.view = state
            .get("view")
            .and_then(|v| match v {
                Value::Int(n) => usize::try_from(*n).ok(),
                Value::Double(d) if d.is_finite() && *d >= 0.0 => Some(*d as usize),
                Value::String(s) => s.trim().parse::<usize>().ok(),
                _ => None,
            })
            .unwrap_or(0);
        request.view_name = state
            .get("viewName")
            .map(Value::to_qstring)
            .unwrap_or_default();
        request.month = state
            .get("month")
            .map(Value::to_qstring)
            .and_then(|s| parse_iso_date(&s));
        request.stat = self.vault_stat_fn();
        request.new_pages_folder = config.new_pages_folder;
        request.translate = Rc::new(BrulionTranslate);

        let month_str = request.month.map(iso_date).unwrap_or_default();
        let key = format!(
            "{language}\x1f{source}\x1f{path}\x1f{}\x1f{}\x1f{month_str}",
            request.view, request.view_name
        );

        let mut out = if language == "base" || language == "dataview" {
            let minute = minute_floor(request.now);
            let version = self.index.as_ref().unwrap().version();
            let hit = {
                let caches = self.list_caches_mut();
                let cached = caches.bases.get_mut(&key);
                if cached.version == version
                    && cached.minute == Some(minute)
                    && !cached.result.is_empty()
                {
                    Some(cached.result.clone())
                } else {
                    None
                }
            };
            if let Some(result) = hit {
                result
            } else {
                let json = run_view(
                    self.index.as_ref().unwrap(),
                    language,
                    source,
                    &request,
                    None,
                );
                let map = qtjson_object_to_value_map(&json);
                let caches = self.list_caches_mut();
                let cached = caches.bases.get_mut(&key);
                cached.version = version;
                cached.minute = Some(minute);
                cached.result = map.clone();
                map
            }
        } else {
            let index = self.index.as_ref().unwrap();
            let caches = self.list_caches.get_or_insert_with(ListCaches::default);
            let cache = caches.view_queries.get_mut(&key);
            let json = run_view(index, "query", source, &request, Some(cache));
            if cache.total() > MAX_CACHED_QUERY_MATCHES {
                caches.view_queries.remove(&key);
            }
            qtjson_object_to_value_map(&json)
        };
        out.insert("complete".into(), Value::Bool(!self.indexing()));
        out
    }

    // ---- Task status & clocks ------------------------------------------------------------------

    /// Stop running task clocks in every indexed file except `except_path`
    /// (`stopTaskClocksElsewhere`).
    pub fn stop_task_clocks_elsewhere(&mut self, at: DateTime, except_path: Option<&str>) -> usize {
        let Some(index) = self.index.as_ref() else {
            return 0;
        };
        let mut paths: Vec<String> = running_clock_places(index)
            .into_iter()
            .map(|p| p.path)
            .filter(|p| except_path != Some(p.as_str()))
            .collect();
        paths.sort();
        paths.dedup();
        let mut stopped = 0;
        for path in paths {
            let Some(before) = self.read_vault_text(&path) else {
                continue;
            };
            let after = stop_task_clocks_in(&before, at, &self.timezone, None);
            if after != before
                && self.write_if_unchanged(&path, &after, &before) == WriteResult::Written
            {
                stopped += 1;
            }
        }
        stopped
    }

    /// Stop every running task clock across the notebook (`Workspace::stopTaskClocks`).
    pub fn stop_task_clocks(&mut self) -> usize {
        let now = self.now();
        self.stop_task_clocks_elsewhere(now, None)
    }

    /// Update a task's status in another note, logging status history and stopping competing
    /// clocks when enabled (`Workspace::setTaskStatus`).
    pub fn set_task_status(&mut self, raw_path: &str, line: usize, status: &str) -> bool {
        let wanted = status_from_name(status);
        let path = paths::normalize(raw_path);
        if self.vault.is_none()
            || (wanted.is_none() && !status.is_empty())
            || !paths::is_markdown(&path)
        {
            return false;
        }
        let Some(content) = self.read_vault_text(&path) else {
            return false;
        };
        let now = self.now();
        let log_opts = StatusLogOptions {
            history: self.task_status_history,
            now,
        };
        let mut edited = match wanted {
            Some(st) => set_task_status_logged(&content, line, st, &log_opts, &self.timezone),
            None => remove_task_marker(&content, line),
        };
        if edited == content {
            return false;
        }
        if log_opts.history && wanted == Some(TaskStatus::Doing) {
            self.stop_task_clocks_elsewhere(log_opts.now, Some(&path));
            let task = task_block_line(&edited, line);
            edited = stop_task_clocks_in(&edited, log_opts.now, &self.timezone, task);
        }
        self.write(&path, &edited)
    }

    /// Toggle whether task status transitions record logbook history & clocks.
    pub fn set_task_status_history(&mut self, on: bool) {
        if self.task_status_history == on {
            return;
        }
        self.task_status_history = on;
        self.emit(WorkspaceEvent::TaskStatusHistoryChanged(on));
    }

    /// Whether task status history logging is enabled.
    pub fn task_status_history(&self) -> bool {
        self.task_status_history
    }
}
