//! Calendar entries of a vault (`calendar.h`): daily notes, task dates and reminders within a date
//! range.

use std::collections::BTreeMap;
use std::sync::Arc;

use brulion_dates::DateSpec;
use brulion_index::VaultIndex;
use brulion_index::notecache::{NoteCache, NoteCacheSync};
use brulion_markdown::{ParsedNote, Priority, Task, TaskStatus};
use jiff::civil::{Date, Time};

use crate::support::*;

/// The kind of a calendar entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum CalendarKind {
    /// A daily note exists for the date.
    #[default]
    Journal,
    /// Task due date (📅, DEADLINE).
    Due,
    /// Task scheduled date (⏳, SCHEDULED).
    Scheduled,
    /// Task start date (🛫).
    Start,
    /// Reminder or alarm (⏰, ⏰!, (@…)).
    Reminder,
    /// Task completion date (✅).
    Done,
}

/// A text shared by many items (`QString`'s implicit sharing in the C++): a block with thousands
/// of reminders gives every item its title, which must not be copied for each of them. Reads like
/// a `str` (dereferences to one, compares with strings, displays as the text).
#[derive(Clone, Default, PartialEq, Eq, Hash)]
pub struct SharedText(Arc<str>);

impl SharedText {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::ops::Deref for SharedText {
    type Target = str;

    fn deref(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for SharedText {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Debug::fmt(&*self.0, f)
    }
}

impl std::fmt::Display for SharedText {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl AsRef<str> for SharedText {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl From<String> for SharedText {
    fn from(text: String) -> Self {
        SharedText(Arc::from(text))
    }
}

impl From<&str> for SharedText {
    fn from(text: &str) -> Self {
        SharedText(Arc::from(text))
    }
}

impl PartialEq<str> for SharedText {
    fn eq(&self, other: &str) -> bool {
        *self.0 == *other
    }
}

impl PartialEq<&str> for SharedText {
    fn eq(&self, other: &&str) -> bool {
        *self.0 == **other
    }
}

impl PartialEq<String> for SharedText {
    fn eq(&self, other: &String) -> bool {
        *self.0 == **other
    }
}

impl PartialEq<SharedText> for String {
    fn eq(&self, other: &SharedText) -> bool {
        **self == *other.0
    }
}

impl PartialEq<SharedText> for &str {
    fn eq(&self, other: &SharedText) -> bool {
        **self == *other.0
    }
}

/// One entry of the calendar.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CalendarItem {
    pub date: Date,
    /// Reminders always have one; task dates when written.
    pub time: Option<Time>,
    pub kind: CalendarKind,
    /// Plain text: the page title for journals, the task text for task dates, the block text for
    /// reminders (page title when empty). Not elided.
    pub title: SharedText,
    pub path: Arc<str>,
    /// 0-based line to open (0 for journals).
    pub line: usize,
    pub status: Option<TaskStatus>,
    /// The item belongs to a series (🔁 rule).
    pub recurring: bool,
    /// Reminders: `⏰!`.
    pub alarm: bool,
    /// The date token as written in the note; unset for journals.
    pub written: Option<DateSpec>,
    /// The block's 🔁 rule (canonical; "" = none).
    pub rule: String,
    pub priority: Priority,
}

/// Collects the items of one date range.
struct CalendarBuilder<'a> {
    index: &'a VaultIndex,
    from: Date,
    to: Date,
    items: Vec<CalendarItem>,
    note: Option<&'a ParsedNote>,
    block: Option<(Arc<str>, usize)>,
    block_source: ReminderSource,
    block_title: Option<SharedText>,
}

impl<'a> CalendarBuilder<'a> {
    fn new(index: &'a VaultIndex, from: Date, to: Date) -> Self {
        CalendarBuilder {
            index,
            from,
            to,
            items: Vec::new(),
            note: None,
            block: None,
            block_source: ReminderSource::default(),
            block_title: None,
        }
    }

    fn add_journals(&mut self) {
        let journals = self.index.journals();
        for j in journals.iter() {
            if j.date < self.from || j.date > self.to {
                continue;
            }
            self.items.push(CalendarItem {
                date: j.date,
                kind: CalendarKind::Journal,
                title: self.page_title(&j.path).into(),
                path: j.path.clone(),
                ..CalendarItem::default()
            });
        }
    }

    fn add_tasks(&mut self, path: &Arc<str>, note: &ParsedNote) {
        if brulion_markdown::tasks::tasks_ignored(note) {
            return;
        }
        for task in &note.tasks {
            self.add_task(path, task);
        }
    }

    fn add_reminders(&mut self, path: &Arc<str>, note: &'a ParsedNote) {
        self.note = Some(note);
        for r in reminders_of(path, note, self.from, self.to) {
            self.add_reminder(r);
        }
        self.note = None;
    }

    fn add_task(&mut self, path: &Arc<str>, task: &Task) {
        let rule = rule_of(&task.recurrence);
        let expand = if is_closed(task) { None } else { rule.as_ref() };
        let reference = series_reference(task);
        let mut title: Option<SharedText> = None;
        let mut add = |items: &mut Vec<CalendarItem>,
                       kind: CalendarKind,
                       spec: DateSpec,
                       written: DateSpec| {
            let t = title
                .get_or_insert_with(|| self.title_for(&task.text, path).into())
                .clone();
            items.push(CalendarItem {
                date: spec.date,
                time: spec.time,
                kind,
                title: t,
                path: path.clone(),
                line: task.line,
                status: Some(task.status),
                recurring: rule.is_some(),
                alarm: false,
                written: Some(written),
                rule: task.recurrence.clone(),
                priority: task.priority,
            });
        };
        let mut items = Vec::new();
        for (kind, anchor) in [
            (CalendarKind::Due, task.due),
            (CalendarKind::Scheduled, task.scheduled),
            (CalendarKind::Start, task.start),
        ] {
            let Some(anchor) = anchor else { continue };
            for spec in dates_within(anchor, expand, self.from, self.to, reference) {
                add(&mut items, kind, spec, anchor);
            }
        }
        if let Some(done) = task.done_date
            && done >= self.from
            && done <= self.to
        {
            add(
                &mut items,
                CalendarKind::Done,
                DateSpec::day(done),
                DateSpec::day(done),
            );
        }
        drop(add);
        self.items.append(&mut items);
    }

    fn add_reminder(&mut self, r: ReminderView<'_>) {
        if self
            .block
            .as_ref()
            .is_none_or(|(p, b)| p != r.path || *b != r.block)
        {
            self.block = Some((r.path.clone(), r.block));
            let note = self.note.or_else(|| self.index.note(&r.path));
            self.block_source = source_of(note, r);
            self.block_title = None;
        }
        let specs = reminder_dates(
            r,
            !is_closed_opt(&self.block_source.task),
            self.from,
            self.to,
        );
        if specs.is_empty() {
            return;
        }
        let recurring = rule_of(&r.reminder.recurrence).is_some();
        if self.block_title.is_none() {
            self.block_title = Some(self.title_for(&self.block_source.text, &r.path).into());
        }
        let title = self.block_title.clone().unwrap_or_default();
        let task = self.block_source.task.clone();
        for spec in specs {
            self.items.push(CalendarItem {
                date: spec.date,
                time: spec.time,
                kind: CalendarKind::Reminder,
                title: title.clone(),
                path: r.path.clone(),
                line: r.reminder.line,
                status: task.as_ref().map(|t| t.status),
                recurring,
                alarm: r.reminder.alarm,
                written: Some(r.reminder.at),
                rule: r.reminder.recurrence.clone(),
                priority: task.as_ref().map_or(Priority::None, |t| t.priority),
            });
        }
    }

    fn page_title(&self, path: &str) -> String {
        self.index
            .note(path)
            .map(|n| n.title.clone())
            .unwrap_or_default()
    }

    fn title_for(&self, markdown: &str, path: &str) -> String {
        let plain = plain_text(markdown, Some(self.index));
        if plain.is_empty() {
            self.page_title(path)
        } else {
            plain
        }
    }
}

/// The final order: by date; within a day timed items first (by time), then all-day ones; ties
/// in the given order.
fn sorted(mut items: Vec<&CalendarItem>) -> Vec<CalendarItem> {
    items.sort_by(|a, b| {
        a.date
            .cmp(&b.date)
            .then_with(|| b.time.is_some().cmp(&a.time.is_some()))
            .then_with(|| a.time.cmp(&b.time))
    });
    items.into_iter().cloned().collect()
}

/// The items of one note within the range.
#[derive(Debug, Clone, Default)]
struct NoteItems {
    tasks: Vec<CalendarItem>,
    reminders: Vec<CalendarItem>,
}

/// [`calendar_items`] of a range asked for again and again: keeps every note's items of the
/// range and, after an index change, computes only the changed notes.
#[derive(Debug, Default)]
pub struct CalendarCache {
    notes: NoteCache<NoteItems>,
    last: NoteCacheSync,
}

impl CalendarCache {
    pub fn new() -> Self {
        CalendarCache::default()
    }

    pub fn items(&mut self, index: &VaultIndex, from: Date, to: Date) -> Vec<CalendarItem> {
        if from > to {
            return Vec::new();
        }
        let key = format!(
            "{}|{}",
            brulion_dates::iso_date(from),
            brulion_dates::iso_date(to)
        );
        let mut compute = |path: &str, note: &ParsedNote| {
            let mut items = NoteItems::default();
            if note.tasks.is_empty() && note.reminders.is_empty() {
                return items;
            }
            let path: Arc<str> = Arc::from(path);
            let mut b = CalendarBuilder::new(index, from, to);
            b.add_tasks(&path, note);
            items.tasks = std::mem::take(&mut b.items);
            let mut b = CalendarBuilder::new(index, from, to);
            b.add_reminders(&path, note);
            items.reminders = b.items;
            items
        };
        let keep = |i: &NoteItems| !i.tasks.is_empty() || !i.reminders.is_empty();
        let mut fill = |values: &mut BTreeMap<Arc<str>, NoteItems>| {
            let tasks = index.tasks();
            let mut i = 0;
            while i < tasks.len() {
                let path = tasks[i].path.clone();
                let mut b = CalendarBuilder::new(index, from, to);
                while i < tasks.len() && tasks[i].path == path {
                    b.add_task(&path, &tasks[i].task);
                    i += 1;
                }
                if !b.items.is_empty() {
                    values.insert(
                        path,
                        NoteItems {
                            tasks: b.items,
                            reminders: Vec::new(),
                        },
                    );
                }
            }
            for_each_note_reminders(index, from, to, &mut |path, refs| {
                let mut b = CalendarBuilder::new(index, from, to);
                for &r in refs {
                    b.add_reminder(r);
                }
                if !b.items.is_empty() {
                    values.entry(path.clone()).or_default().reminders = b.items;
                }
            });
        };
        self.last = self
            .notes
            .sync(index, &key, false, &mut compute, &keep, Some(&mut fill));
        let mut journals = CalendarBuilder::new(index, from, to);
        journals.add_journals();
        let mut all: Vec<&CalendarItem> = journals.items.iter().collect();
        for items in self.notes.values().values() {
            all.extend(items.tasks.iter());
        }
        for items in self.notes.values().values() {
            all.extend(items.reminders.iter());
        }
        sorted(all)
    }

    /// What the last [`Self::items`] computed again (tests).
    pub fn last_sync(&self) -> &NoteCacheSync {
        &self.last
    }

    /// Forget everything.
    pub fn clear(&mut self) {
        self.notes.clear();
        self.last = NoteCacheSync::default();
    }
}

/// Calendar entries with a date within [from, to] (see `calendar.h`'s `calendarItems`).
pub fn calendar_items(index: &VaultIndex, from: Date, to: Date) -> Vec<CalendarItem> {
    CalendarCache::new().items(index, from, to)
}
