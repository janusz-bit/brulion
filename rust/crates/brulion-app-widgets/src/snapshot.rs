//! Home-screen widget snapshot builder (`src/app/widgets/widgetsnapshot.h`): produces version 1
//! JSON matching `QJsonDocument` byte for byte (`tests/data/widgets/snapshot-v1.json`).

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use brulion_app_planning::calendar::{CalendarModel, OverdueCache};
use brulion_app_planning::host::{PlanningHost, read_index};
use brulion_app_planning::tasks::TaskListModel;
use brulion_app_planning::util::{iso_date, shift_days};
use brulion_dates::{Now, UiLocale, ui_language};
use brulion_index::{QueryCache, VaultIndex};
use brulion_notebook::journals::{DayNote, day_note, new_journal_text};
use brulion_qtjson::{JsonFormat, Object, Value, to_json};
use brulion_reminders::CalendarCache;
use brulion_vault::Vault;
use jiff::civil::{Date, DateTime, Weekday};

/// Version of the snapshot JSON schema (`WidgetSnapshot.kt` ignores other versions).
pub const SNAPSHOT_VERSION: i32 = 1;

/// Maximum reminders per task included in a snapshot for post-midnight re-filing.
pub const MAX_TASK_REMINDERS: usize = 16;

/// A page entry in the notes widget's favourites or recent lists.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PageRef {
    pub path: String,
    pub title: String,
}

/// The daily note that quick add writes to on `date`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CaptureDay {
    pub date: Date,
    /// Vault-relative path.
    pub path: String,
    pub exists: bool,
    /// Initial content when creating a missing journal (filled journal template; often `""`).
    pub new_text: String,
}

/// Incremental caches kept across snapshot publishes so an edit recomputes only changed notes.
#[derive(Debug, Default)]
pub struct SnapshotCaches {
    pub tasks: Rc<RefCell<QueryCache>>,
    pub calendar: Rc<RefCell<CalendarCache>>,
    pub overdue: Rc<RefCell<OverdueCache>>,
}

impl SnapshotCaches {
    /// Creates a new set of empty shared caches.
    pub fn create() -> Rc<Self> {
        Rc::new(Self {
            tasks: Rc::new(RefCell::new(QueryCache::new())),
            calendar: Rc::new(RefCell::new(CalendarCache::new())),
            overdue: Rc::new(RefCell::new(OverdueCache::new())),
        })
    }
}

/// Parameters controlling [`build_snapshot`].
#[derive(Debug, Clone)]
pub struct SnapshotOptions {
    /// Local wall-clock timestamp.
    pub now: DateTime,
    pub week_start: Weekday,
    /// App UI language (`"pl"`, `"en"`, `"de"`).
    pub locale: String,
    pub vault_id: String,
    pub vault_name: String,
    /// Absolute path of the notebook folder.
    pub vault_root: String,
    pub favorites: Vec<PageRef>,
    pub recent: Vec<PageRef>,
    pub capture_days: Vec<CaptureDay>,
    /// Whether the app's reminders are enabled (`false`: quick add arms no reminder).
    pub reminders: bool,
    /// Open tasks filed at most this many days ahead.
    pub task_days: i64,
    pub max_tasks: usize,
    pub calendar_days_before: i64,
    pub calendar_days_after: i64,
    pub max_day_items: usize,
    /// Limit per page list (`favorites` and `recent` separately).
    pub max_pages: usize,
    /// Optional caches reused across publishes (`None`: computed fresh).
    pub caches: Option<Rc<SnapshotCaches>>,
}

impl SnapshotOptions {
    pub fn new(now: DateTime) -> Self {
        Self {
            now,
            week_start: Weekday::Monday,
            locale: "pl".to_owned(),
            vault_id: String::new(),
            vault_name: String::new(),
            vault_root: String::new(),
            favorites: Vec::new(),
            recent: Vec::new(),
            capture_days: Vec::new(),
            reminders: true,
            task_days: 14,
            max_tasks: 200,
            calendar_days_before: 7,
            calendar_days_after: 56,
            max_day_items: 40,
            max_pages: 10,
            caches: None,
        }
    }
}

/// Thin [`PlanningHost`] adapter wrapping a shared `Rc<RefCell<VaultIndex>>` and wall-clock time
/// for callers that already own a [`VaultIndex`] directly.
#[derive(Debug)]
pub struct IndexPlanningHost {
    index: Rc<RefCell<VaultIndex>>,
    now: DateTime,
}

impl IndexPlanningHost {
    pub fn new(index: Rc<RefCell<VaultIndex>>, now: DateTime) -> Self {
        Self { index, now }
    }
}

impl PlanningHost for IndexPlanningHost {
    fn with_index(&self, f: &mut dyn FnMut(Option<&VaultIndex>)) {
        let borrow = self.index.borrow();
        f(Some(&borrow));
    }

    fn now(&self) -> DateTime {
        self.now
    }
}

fn built_stamp(now: DateTime) -> String {
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}",
        now.year(),
        now.month(),
        now.day(),
        now.hour(),
        now.minute(),
    )
}

fn pages_json(pages: &[PageRef], max: usize) -> Vec<Value> {
    let mut out = Vec::new();
    for page in pages {
        if out.len() >= max {
            break;
        }
        if page.path.is_empty() {
            continue;
        }
        let mut obj = Object::new();
        obj.insert("path", page.path.as_str());
        obj.insert("title", page.title.as_str());
        out.push(Value::Object(obj));
    }
    out
}

fn tasks_json(
    host: Rc<dyn PlanningHost>,
    options: &SnapshotOptions,
    today: Date,
) -> (Vec<Value>, Object) {
    let mut model = TaskListModel::new(host.clone());
    model.class_begin();
    if let Some(caches) = &options.caches {
        model.set_query_cache(Rc::clone(&caches.tasks));
    }
    model.vault_index_changed();
    model.set_today(&iso_date(Some(today)));
    model.set_week_start(i32::from(options.week_start.to_monday_one_offset()));
    model.set_locale(&options.locale);
    model.set_status_filter("open");
    model.set_nest_subtasks(false); // every task in its own section (no subtasks in widget)
    model.component_complete();

    let last = shift_days(today, options.task_days);
    let mut tasks = Vec::new();
    let mut counts: HashMap<String, i32> = HashMap::new();

    for row_idx in 0..model.row_count() {
        let Some(row) = model.row(row_idx) else {
            continue;
        };
        if row.row_type != "task" {
            continue;
        }
        if row.section == "noDate" || row.section == "done" {
            continue;
        }
        *counts.entry(row.section.clone()).or_insert(0) += 1;
        if tasks.len() >= options.max_tasks {
            continue; // still counted
        }

        let block_info = read_index(&*host, |index| {
            let index = index?;
            let note = index.note(&row.path)?;
            let block = note
                .blocks
                .iter()
                .find(|b| b.task.as_ref().is_some_and(|t| t.line == row.line))?;
            let task = block.task.as_deref()?;
            // Filed by TaskListModel's own rule (the 14-day cut follows any change of it).
            let next = TaskListModel::next_reminder(&block.reminders, today);
            let filed = TaskListModel::filing_date(task, today, next.map(|r| r.at.date));
            let reminders: Vec<(String, bool)> = block
                .reminders
                .iter()
                .take(MAX_TASK_REMINDERS)
                .map(|r| (r.at.to_string(), r.alarm))
                .collect();
            Some((filed, reminders))
        });

        let Some((filed, block_reminders)) = block_info else {
            continue;
        };
        if row.section != "overdue" && filed.is_none_or(|d| d > last) {
            continue;
        }

        let reminders: Vec<Value> = block_reminders
            .into_iter()
            .map(|(at, alarm)| {
                let mut r = Object::new();
                r.insert("at", at);
                r.insert("alarm", alarm);
                Value::Object(r)
            })
            .collect();

        let mut task_obj = Object::new();
        task_obj.insert("key", row.key);
        task_obj.insert("text", row.text);
        task_obj.insert("status", row.status);
        task_obj.insert("priority", row.priority);
        task_obj.insert("path", row.path);
        task_obj.insert("line", row.line as i64);
        task_obj.insert("page", row.page_title);
        task_obj.insert("due", row.due);
        task_obj.insert("scheduled", row.scheduled);
        task_obj.insert("start", row.start);
        task_obj.insert("reminder", row.reminder_spec);
        task_obj.insert("alarm", row.reminder_alarm);
        task_obj.insert("reminders", reminders);
        task_obj.insert("recurring", !row.recurrence.is_empty());
        task_obj.insert("section", row.section);
        tasks.push(Value::Object(task_obj));
    }

    let mut counts_obj = Object::new();
    counts_obj.insert("overdue", counts.get("overdue").copied().unwrap_or(0));
    counts_obj.insert("today", counts.get("today").copied().unwrap_or(0));
    counts_obj.insert("tomorrow", counts.get("tomorrow").copied().unwrap_or(0));
    (tasks, counts_obj)
}

fn calendar_json(host: Rc<dyn PlanningHost>, options: &SnapshotOptions, today: Date) -> Object {
    let mut model = CalendarModel::new(host);
    model.class_begin();
    if let Some(caches) = &options.caches {
        model.set_caches(Rc::clone(&caches.calendar), Rc::clone(&caches.overdue));
    }
    model.set_mode("agenda");
    model.set_today(&iso_date(Some(today)));
    model.set_week_start(i32::from(options.week_start.to_monday_one_offset()));
    model.set_locale(&options.locale);

    // Agenda days start at the anchor's week: the anchor a week back, the range to eight weeks on.
    let anchor = shift_days(today, -options.calendar_days_before);
    let week_start = brulion_dates::start_of_week(anchor, options.week_start).unwrap_or(anchor);
    let end = shift_days(today, options.calendar_days_after);
    let span = (brulion_dates::days_to(week_start, end) + 1) as i32;
    model.set_agenda_days(span);
    model.set_anchor_date(&iso_date(Some(anchor)));
    model.component_complete();

    let mut days = Object::new();
    for row_idx in 0..model.row_count() {
        let Some(row) = model.row(row_idx) else {
            continue;
        };
        if row.journal_path.is_empty() && row.items.is_empty() {
            continue; // today, listed by the agenda even when empty
        }
        let mut entries = Vec::new();
        for item in &row.items {
            if entries.len() >= options.max_day_items {
                break;
            }
            let mut entry = Object::new();
            entry.insert("time", item.time.as_str());
            entry.insert("minutes", item.minutes);
            entry.insert("title", item.title.as_str());
            entry.insert("kind", item.kind.as_str());
            entry.insert("variant", item.variant.as_str());
            entry.insert("path", item.path.as_str());
            entry.insert("line", item.line as i64);
            entry.insert("isTask", item.is_task);
            entry.insert("closed", item.closed);
            entry.insert("alarm", item.alarm);
            entry.insert("recurring", item.recurring);
            entries.push(Value::Object(entry));
        }

        let kinds: Vec<Value> = row.kinds.into_iter().map(Value::from).collect();
        let mut day_obj = Object::new();
        day_obj.insert("journal", row.journal_path);
        day_obj.insert("kinds", kinds);
        day_obj.insert("items", entries);
        days.insert(row.date, day_obj);
    }

    let mut cal = Object::new();
    cal.insert("from", model.range_start());
    cal.insert("to", model.range_end());
    cal.insert("days", days);
    cal
}

/// Builds the version 1 home-screen widget JSON snapshot for a notebook (`widgetsnapshot.cpp`).
pub fn build_snapshot(host: Rc<dyn PlanningHost>, options: &SnapshotOptions) -> Object {
    let today = options.now.date();
    let (tasks, counts) = tasks_json(host.clone(), options, today);

    let mut capture_list = Vec::new();
    for day in &options.capture_days {
        if day.path.is_empty() {
            continue;
        }
        let mut entry = Object::new();
        entry.insert("date", iso_date(Some(day.date)));
        entry.insert("path", day.path.as_str());
        entry.insert("exists", day.exists);
        entry.insert("newText", day.new_text.as_str());
        capture_list.push(Value::Object(entry));
    }

    let mut vault_obj = Object::new();
    vault_obj.insert("id", options.vault_id.as_str());
    vault_obj.insert("name", options.vault_name.as_str());
    vault_obj.insert("root", options.vault_root.as_str());

    let mut notes_obj = Object::new();
    notes_obj.insert(
        "favorites",
        pages_json(&options.favorites, options.max_pages),
    );
    notes_obj.insert("recent", pages_json(&options.recent, options.max_pages));

    let mut capture_obj = Object::new();
    capture_obj.insert("days", capture_list);

    let mut root = Object::new();
    root.insert("version", SNAPSHOT_VERSION);
    root.insert("built", built_stamp(options.now));
    root.insert("today", iso_date(Some(today)));
    root.insert(
        "weekStart",
        i32::from(options.week_start.to_monday_one_offset()),
    );
    root.insert("locale", ui_language(&options.locale));
    root.insert("vault", vault_obj);
    root.insert("tasks", tasks);
    root.insert("taskCounts", counts);
    root.insert("calendar", calendar_json(host, options, today));
    root.insert("notes", notes_obj);
    root.insert("capture", capture_obj);
    root.insert("reminders", options.reminders);
    root
}

/// Builds the empty snapshot (`"vault": null`) published when no notebook is open.
pub fn empty_snapshot(now: DateTime, locale: &str) -> Object {
    let mut counts = Object::new();
    counts.insert("overdue", 0);
    counts.insert("today", 0);
    counts.insert("tomorrow", 0);

    let mut cal = Object::new();
    cal.insert("from", "");
    cal.insert("to", "");
    cal.insert("days", Object::new());

    let mut notes = Object::new();
    notes.insert("favorites", Vec::<Value>::new());
    notes.insert("recent", Vec::<Value>::new());

    let mut capture = Object::new();
    capture.insert("days", Vec::<Value>::new());

    let mut root = Object::new();
    root.insert("version", SNAPSHOT_VERSION);
    root.insert("built", built_stamp(now));
    root.insert("today", iso_date(Some(now.date())));
    root.insert(
        "weekStart",
        i32::from(Weekday::Monday.to_monday_one_offset()),
    );
    root.insert("locale", ui_language(locale));
    root.insert("vault", Value::Null);
    root.insert("tasks", Vec::<Value>::new());
    root.insert("taskCounts", counts);
    root.insert("calendar", cal);
    root.insert("notes", notes);
    root.insert("capture", capture);
    root
}

/// Transforms `snapshot` into its app-lock redacted form: `"locked": true`, tasks/calendar/notes
/// removed, zeroed `taskCounts`, blank `vault.name`, while keeping `capture` and `reminders`.
pub fn locked_snapshot(snapshot: &Object) -> Object {
    let mut out = snapshot.clone();
    out.remove("tasks");
    out.remove("calendar");
    out.remove("notes");
    let mut counts = Object::new();
    counts.insert("overdue", 0);
    counts.insert("today", 0);
    counts.insert("tomorrow", 0);
    out.insert("taskCounts", counts);
    if let Some(vault) = out.value("vault").as_object() {
        let mut scrubbed = vault.clone();
        scrubbed.insert("name", "");
        out.insert("vault", scrubbed);
    }
    out.insert("locked", true);
    out
}

/// Computes the daily notes for `days` consecutive days starting at `today` (including alternate
/// accepted journal names), together with each day's template text. Never writes to `vault`.
pub fn capture_days(
    vault: &mut Vault,
    today: Date,
    days: i32,
    now: &Now,
    locale: UiLocale,
) -> Vec<CaptureDay> {
    let mut out = Vec::new();
    for k in 0..days {
        let date = shift_days(today, i64::from(k));
        // An encrypted page is named, too: a writer that knows plain notes only finds that it is
        // none and leaves its entry to the app (`JournalAppend.appendToFile`).
        let note = day_note(vault, date);
        let encrypted = matches!(note, DayNote::Encrypted(_));
        let path = note.to_open().to_owned();
        if path.is_empty() {
            continue;
        }
        let exists = vault.exists(&path)
            || vault
                .fs()
                .metadata(&vault.absolute_path(&path))
                .is_some_and(|m| m.exists());
        // Also for a note that exists now: it may be deleted before quick add writes.
        let new_text = if encrypted {
            String::new()
        } else {
            new_journal_text(vault, date, now, locale)
        };
        out.push(CaptureDay {
            date,
            path,
            exists,
            new_text,
        });
    }
    out
}

/// Formats `snapshot` identically to `QJsonDocument(snapshot).toJson(QJsonDocument::Indented)`.
pub fn snapshot_to_json_indented(snapshot: &Object) -> String {
    to_json(&Value::Object(snapshot.clone()), JsonFormat::Indented)
}

/// Formats `snapshot` identically to `QJsonDocument(snapshot).toJson(QJsonDocument::Compact)`.
pub fn snapshot_to_json_compact(snapshot: &Object) -> String {
    to_json(&Value::Object(snapshot.clone()), JsonFormat::Compact)
}
