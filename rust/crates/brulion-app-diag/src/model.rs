//! Filtered event log list model (`src/app/diag/logmodel.h/.cpp`): filters a [`LogSource`]'s
//! entries by category group, minimum level, diacritic-insensitive search text, time window, and
//! whether earlier sessions' entries are included. Follows live appends and repeat collapses,
//! emitting [`LogModelEvent`]s instead of Qt signals.

use std::rc::Rc;

use brulion_log::{Entry, Level, category_group, format_line, format_time};
use brulion_text::fold_key;
use jiff::tz::TimeZone;

use crate::host::LogSource;

/// Default maximum number of earlier-session entries loaded when `include_earlier` is enabled
/// (`Logger::earlierEntries(int max = 5000)`).
pub const DEFAULT_EARLIER_MAX: usize = 5000;

/// QML role identifiers of [`LogModel`] (`LogModel::Role`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LogRole {
    Seq,
    Time,
    TimeText,
    Day,
    Level,
    Letter,
    Group,
    Category,
    Message,
    Repeat,
    Earlier,
}

impl LogRole {
    /// All roles in definition order.
    pub const ALL: [LogRole; 11] = [
        LogRole::Seq,
        LogRole::Time,
        LogRole::TimeText,
        LogRole::Day,
        LogRole::Level,
        LogRole::Letter,
        LogRole::Group,
        LogRole::Category,
        LogRole::Message,
        LogRole::Repeat,
        LogRole::Earlier,
    ];

    /// Exact QML role name (`LogModel::roleNames()`).
    pub const fn name(self) -> &'static str {
        match self {
            LogRole::Seq => "seq",
            LogRole::Time => "time",
            LogRole::TimeText => "timeText",
            LogRole::Day => "day",
            LogRole::Level => "level",
            LogRole::Letter => "letter",
            LogRole::Group => "group",
            LogRole::Category => "category",
            LogRole::Message => "message",
            LogRole::Repeat => "repeat",
            LogRole::Earlier => "earlier",
        }
    }
}

/// One visible row of [`LogModel`], holding every QML role as a typed field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogRow {
    pub seq: u64,
    pub time: i64,
    /// `"HH:mm:ss.zzz"` in the logger's local time zone.
    pub time_text: String,
    /// `"yyyy-MM-dd"` in the logger's local time zone.
    pub day: String,
    /// `"debug" | "info" | "warning" | "error" | "fatal"`.
    pub level: &'static str,
    /// `'D' | 'I' | 'W' | 'E' | 'F'`.
    pub letter: char,
    /// Category UI group (`"sync"`, `"net"`, …).
    pub group: &'static str,
    pub category: String,
    pub message: String,
    pub repeat: i32,
    pub earlier: bool,
}

/// Events emitted by [`LogModel`] in place of `QAbstractListModel` and property signals.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LogModelEvent {
    Reset,
    RowsInserted {
        first: usize,
        last: usize,
    },
    DataChanged {
        first: usize,
        last: usize,
        roles: Vec<LogRole>,
    },
    CountChanged,
    FilterChanged,
}

#[derive(Debug, Clone)]
struct Item {
    entry: Entry,
    group: &'static str,
    /// `fold_key` of `"{category} {message}"` for case- and diacritic-insensitive search.
    folded: String,
    earlier: bool,
}

/// Filtered list model over a [`LogSource`].
#[derive(Debug)]
pub struct LogModel {
    logger: Option<Rc<dyn LogSource>>,
    /// Earlier entries (when included) followed by this session's entries, oldest first.
    all: Vec<Item>,
    /// Indices into `all`, in display order.
    rows: Vec<usize>,
    last_seq: u64,
    group: String,
    min_level: Level,
    search: String,
    folded_search: String,
    from_ms: i64,
    to_ms: i64,
    include_earlier: bool,
    events: Vec<LogModelEvent>,
}

impl Default for LogModel {
    fn default() -> Self {
        Self::new()
    }
}

impl LogModel {
    /// Creates an empty [`LogModel`] with no logger attached and `min_level = Debug`.
    pub fn new() -> Self {
        Self {
            logger: None,
            all: Vec::new(),
            rows: Vec::new(),
            last_seq: 0,
            group: String::new(),
            min_level: Level::Debug,
            search: String::new(),
            folded_search: String::new(),
            from_ms: 0,
            to_ms: 0,
            include_earlier: false,
            events: Vec::new(),
        }
    }

    /// Creates a [`LogModel`] attached to `logger` and loads its current entries.
    pub fn with_logger(logger: Rc<dyn LogSource>) -> Self {
        let mut model = Self::new();
        model.set_logger(Some(logger));
        model
    }

    /// Attaches (or detaches) a [`LogSource`] and reloads all rows.
    pub fn set_logger(&mut self, logger: Option<Rc<dyn LogSource>>) {
        self.logger = logger;
        self.reload();
    }

    /// Returns queued events without draining them.
    pub fn events(&self) -> &[LogModelEvent] {
        &self.events
    }

    /// Drains and returns all queued events in emission order.
    pub fn take_events(&mut self) -> Vec<LogModelEvent> {
        std::mem::take(&mut self.events)
    }

    pub fn row_count(&self) -> usize {
        self.rows.len()
    }

    pub fn count(&self) -> usize {
        self.rows.len()
    }

    pub fn total_count(&self) -> usize {
        self.all.len()
    }

    pub fn group(&self) -> &str {
        &self.group
    }

    pub fn set_group(&mut self, group: impl Into<String>) {
        let group = group.into();
        if group == self.group {
            return;
        }
        self.group = group;
        self.rebuild();
    }

    pub fn min_level(&self) -> &'static str {
        self.min_level.name()
    }

    pub fn set_min_level(&mut self, level: &str) {
        let parsed = Level::from_name(level).unwrap_or(Level::Debug);
        if parsed == self.min_level {
            return;
        }
        self.min_level = parsed;
        self.rebuild();
    }

    pub fn search(&self) -> &str {
        &self.search
    }

    pub fn set_search(&mut self, search: impl Into<String>) {
        let search = search.into();
        if search == self.search {
            return;
        }
        self.folded_search = fold_key(search.trim());
        self.search = search;
        self.rebuild();
    }

    pub fn from_ms(&self) -> i64 {
        self.from_ms
    }

    pub fn set_from_ms(&mut self, ms: i64) {
        if ms == self.from_ms {
            return;
        }
        self.from_ms = ms;
        self.rebuild();
    }

    pub fn to_ms(&self) -> i64 {
        self.to_ms
    }

    pub fn set_to_ms(&mut self, ms: i64) {
        if ms == self.to_ms {
            return;
        }
        self.to_ms = ms;
        self.rebuild();
    }

    pub fn include_earlier(&self) -> bool {
        self.include_earlier
    }

    pub fn set_include_earlier(&mut self, on: bool) {
        if on == self.include_earlier {
            return;
        }
        self.include_earlier = on;
        self.reload();
        self.events.push(LogModelEvent::FilterChanged);
    }

    /// True when any filter (group, level above `debug`, search text, or time window) is active.
    pub fn filtered(&self) -> bool {
        !self.group.is_empty()
            || self.min_level > Level::Debug
            || !self.folded_search.is_empty()
            || self.from_ms > 0
            || self.to_ms > 0
    }

    /// Returns the row at `index`, or `None` if out of bounds.
    pub fn row(&self, index: usize) -> Option<LogRow> {
        let item_idx = *self.rows.get(index)?;
        let item = &self.all[item_idx];
        let zone = self.time_zone();
        Some(Self::build_row(item, &zone))
    }

    /// Materializes every visible row in display order.
    pub fn rows(&self) -> Vec<LogRow> {
        let zone = self.time_zone();
        self.rows
            .iter()
            .map(|&idx| Self::build_row(&self.all[idx], &zone))
            .collect()
    }

    /// One formatted line (with continuation and repeat lines) for "copy line"; empty if out of
    /// bounds.
    pub fn line_at(&self, row: usize) -> String {
        let Some(&item_idx) = self.rows.get(row) else {
            return String::new();
        };
        let zone = self.time_zone();
        format_line(&self.all[item_idx].entry, &zone)
    }

    /// All currently shown entries formatted as log text ("copy what you see").
    pub fn visible_text(&self) -> String {
        let zone = self.time_zone();
        let mut lines = Vec::with_capacity(self.rows.len());
        for &idx in &self.rows {
            lines.push(format_line(&self.all[idx].entry, &zone));
        }
        lines.join("\n")
    }

    /// Reads everything again from the logger.
    pub fn reload(&mut self) {
        self.all.clear();
        self.last_seq = 0;
        if let Some(logger) = &self.logger {
            if self.include_earlier {
                for entry in logger.earlier_entries(DEFAULT_EARLIER_MAX) {
                    self.all.push(Self::make_item(entry, true));
                }
            }
            let entries = logger.entries(0);
            if let Some(last) = entries.last() {
                self.last_seq = last.seq;
            }
            for entry in entries {
                self.all.push(Self::make_item(entry, false));
            }
        }
        self.refilter();
        self.events.push(LogModelEvent::Reset);
        self.events.push(LogModelEvent::CountChanged);
    }

    /// Host hook matching `Logger::appended`: pulls new entries (and repeat updates of the newest
    /// known entry) incrementally, falling back to [`Self::reload`] if the ring wrapped past
    /// unseen entries or `total_count` exceeds `2 * capacity`.
    pub fn on_appended(&mut self) {
        let Some(logger) = self.logger.clone() else {
            return;
        };
        let limit = logger.capacity().saturating_mul(2);
        let fresh = logger.entries(self.last_seq.saturating_sub(1));
        if fresh.is_empty() {
            return;
        }
        if self.last_seq > 0 && fresh[0].seq > self.last_seq {
            self.reload();
            return;
        }
        for entry in fresh {
            if entry.seq <= self.last_seq {
                self.update_repeat(&entry);
                continue;
            }
            let seq = entry.seq;
            self.all.push(Self::make_item(entry, false));
            self.last_seq = seq;
            let idx = self.all.len() - 1;
            if self.matches(&self.all[idx]) {
                let row = self.rows.len();
                self.rows.push(idx);
                self.events.push(LogModelEvent::RowsInserted {
                    first: row,
                    last: row,
                });
            }
        }
        if self.all.len() > limit {
            self.reload();
        } else {
            self.events.push(LogModelEvent::CountChanged);
        }
    }

    /// Host hook matching `Logger::cleared`: disables `include_earlier`, reloads, and emits
    /// [`LogModelEvent::FilterChanged`].
    pub fn on_cleared(&mut self) {
        self.include_earlier = false;
        self.reload();
        self.events.push(LogModelEvent::FilterChanged);
    }

    fn time_zone(&self) -> TimeZone {
        self.logger
            .as_ref()
            .map_or(TimeZone::UTC, |l| l.time_zone())
    }

    fn make_item(entry: Entry, earlier: bool) -> Item {
        let group = category_group(&entry.category);
        let folded = fold_key(&format!("{} {}", entry.category, entry.message));
        Item {
            entry,
            group,
            folded,
            earlier,
        }
    }

    fn build_row(item: &Item, zone: &TimeZone) -> LogRow {
        let e = &item.entry;
        let formatted = format_time(e.time, zone);
        let (day, time_text) = formatted.split_once(' ').unwrap_or(("", ""));
        LogRow {
            seq: e.seq,
            time: e.time,
            time_text: time_text.to_owned(),
            day: day.to_owned(),
            level: e.level.name(),
            letter: e.level.letter(),
            group: item.group,
            category: e.category.clone(),
            message: e.message.clone(),
            repeat: e.repeat,
            earlier: item.earlier,
        }
    }

    fn matches(&self, item: &Item) -> bool {
        if item.entry.level < self.min_level {
            return false;
        }
        if !self.group.is_empty() && item.group != self.group {
            return false;
        }
        if self.from_ms > 0
            && item.entry.time < self.from_ms
            && (item.entry.last_time <= 0 || item.entry.last_time < self.from_ms)
        {
            return false;
        }
        if self.to_ms > 0 && item.entry.time > self.to_ms {
            return false;
        }
        if !self.folded_search.is_empty() && !item.folded.contains(&self.folded_search) {
            return false;
        }
        true
    }

    fn refilter(&mut self) {
        self.rows.clear();
        for (i, item) in self.all.iter().enumerate() {
            if self.matches(item) {
                self.rows.push(i);
            }
        }
    }

    fn rebuild(&mut self) {
        self.refilter();
        self.events.push(LogModelEvent::Reset);
        self.events.push(LogModelEvent::CountChanged);
        self.events.push(LogModelEvent::FilterChanged);
    }

    fn update_repeat(&mut self, entry: &Entry) {
        for (i, item) in self.all.iter_mut().enumerate().rev() {
            if item.earlier || item.entry.seq != entry.seq {
                continue;
            }
            if item.entry.repeat != entry.repeat {
                item.entry.repeat = entry.repeat;
                item.entry.last_time = entry.last_time;
                if let Some(row) = self.rows.iter().rposition(|&r| r == i) {
                    self.events.push(LogModelEvent::DataChanged {
                        first: row,
                        last: row,
                        roles: vec![LogRole::Repeat],
                    });
                }
            }
            return;
        }
    }
}
