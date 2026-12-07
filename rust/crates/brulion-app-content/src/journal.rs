//! The journal's days (`journallistmodel.h/.cpp`; docs/UI.md "Navigation": the home view): today
//! first — always, also before its file exists — then every earlier day that has a daily note,
//! newest first.
//!
//! Days whose note is empty are left out when they first appear; once listed a day stays while
//! its file exists, so a day being edited never disappears under the caret. Days after today are
//! not listed. Several notes for one day show once: the configured file name, else the first
//! path.
//!
//! Roles: `date` ("YYYY-MM-DD"), `path`, `exists`, `isToday`, `daysAgo` (0 = today).

use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

use brulion_dates::days_to;
use brulion_index::IndexChanges;
use brulion_markdown::journal_date_from_path;
use jiff::civil::Date;

use crate::events::{ListView, ModelEvent, Roles};
use crate::listcore::{ListBase, WorkspaceList};
use crate::util::{effective_today, iso_date, parse_iso_date};

pub const ROLES: &[&str] = &["date", "path", "exists", "isToday", "daysAgo"];
const IS_TODAY: usize = 3;
const DAYS_AGO: usize = 4;

/// A row: the day as the model lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Day {
    date: Date,
    path: String,
    exists: bool,
}

/// Every role of a row (`get()` and `data()`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JournalRow {
    pub date: String,
    pub path: String,
    pub exists: bool,
    pub is_today: bool,
    pub days_ago: i64,
}

#[derive(Debug)]
pub struct JournalListModel {
    base: ListBase,
    rows: Vec<Day>,
    today_text: String,
    include_empty: bool,
    /// Days already listed (they stay while their file exists).
    shown: HashSet<Date>,
    /// Today at the last refresh (the rows' `isToday` / `daysAgo` follow a new day).
    last_today: Option<Date>,
    last_today_path: String,
    last_today_exists: bool,
}

/// Nothing written yet: only blank lines and bare list markers / empty checkboxes.
fn is_blank_note(content: &str) -> bool {
    static BLANK: OnceLock<regex::Regex> = OnceLock::new();
    let re = BLANK.get_or_init(|| {
        regex::Regex::new(r"^[ \t\r\x0b\x0c]*(?:[-*+](?:[ \t\r\x0b\x0c]+\[ \])?)?[ \t\r\x0b\x0c]*$")
            .expect("a fixed pattern")
    });
    content.split('\n').all(|line| re.is_match(line))
}

impl Default for JournalListModel {
    fn default() -> Self {
        JournalListModel::new()
    }
}

impl JournalListModel {
    pub fn new() -> Self {
        JournalListModel {
            base: ListBase::new(120),
            rows: Vec::new(),
            today_text: String::new(),
            include_empty: false,
            shown: HashSet::new(),
            last_today: None,
            last_today_path: String::new(),
            last_today_exists: false,
        }
    }

    pub fn today(&self) -> &str {
        &self.today_text
    }

    /// Today ("YYYY-MM-DD"); "" = the workspace clock.
    pub fn set_today(&mut self, today: &str) {
        if self.today_text == today {
            return;
        }
        self.today_text = today.to_string();
        self.base.core.signal("todayChanged");
        self.schedule_refresh(0);
    }

    pub fn include_empty(&self) -> bool {
        self.include_empty
    }

    /// List empty notes too (default false).
    pub fn set_include_empty(&mut self, on: bool) {
        if self.include_empty == on {
            return;
        }
        self.include_empty = on;
        self.base.core.signal("includeEmptyChanged");
        self.schedule_refresh(0);
    }

    fn effective_today(&self) -> Option<Date> {
        let host = self.host()?;
        Some(effective_today(&self.today_text, host.now()))
    }

    /// The path of today's note (existing, or the one the editor will create).
    pub fn today_path(&self) -> String {
        let Some(today) = self.effective_today() else {
            return String::new();
        };
        if let Some(first) = self.rows.first()
            && first.date == today
        {
            return first.path.clone();
        }
        self.host()
            .map(|h| h.journal_path(&iso_date(today)))
            .unwrap_or_default()
    }

    /// Today's note exists.
    pub fn today_exists(&self) -> bool {
        match (self.effective_today(), self.rows.first()) {
            (Some(today), Some(first)) => first.date == today && first.exists,
            _ => false,
        }
    }

    /// The row of `date`, else of the nearest earlier listed day; 0 (today) for a date after
    /// the first listed day or an invalid one; `None` when nothing is listed.
    pub fn row_of_date(&self, date: &str) -> Option<usize> {
        if self.rows.is_empty() {
            return None;
        }
        let Some(d) = parse_iso_date(date) else {
            return Some(0);
        };
        Some(
            self.rows
                .iter()
                .position(|day| day.date <= d)
                .unwrap_or(self.rows.len() - 1),
        )
    }

    /// The exact row of `date` (`None` when it is not listed).
    pub fn exact_row_of_date(&self, date: &str) -> Option<usize> {
        let d = parse_iso_date(date)?;
        self.rows.iter().position(|day| day.date == d)
    }

    /// Every role of a row (`None` for a bad row).
    pub fn row(&self, row: usize) -> Option<JournalRow> {
        let d = self.rows.get(row)?;
        let today = self.effective_today()?;
        Some(JournalRow {
            date: iso_date(d.date),
            path: d.path.clone(),
            exists: d.exists,
            is_today: d.date == today,
            days_ago: days_to(d.date, today),
        })
    }
}

impl WorkspaceList for JournalListModel {
    fn base(&self) -> &ListBase {
        &self.base
    }

    fn base_mut(&mut self) -> &mut ListBase {
        &mut self.base
    }

    fn rows(&self) -> usize {
        self.rows.len()
    }

    fn workspace_reset(&mut self) {
        self.shown.clear();
        self.last_today = None;
    }

    /// Only a daily note's change (added, removed, renamed, written: it may stop being blank)
    /// changes the days; the config's change makes the index's log incomplete.
    fn affected_by(&self, changes: &IndexChanges) -> bool {
        let Some(host) = self.host() else {
            return true;
        };
        let Some(idx) = host.index() else {
            return true;
        };
        let config = idx.config();
        changes
            .notes
            .iter()
            .any(|path| journal_date_from_path(path, config).is_some())
    }

    fn affected_by_names(&self) -> bool {
        false
    }

    fn refresh(&mut self) {
        let host = self.host();
        let now = host.as_ref().map(|h| h.now());
        let today = now.map(|n| effective_today(&self.today_text, n));
        let mut next: Vec<Day> = Vec::new();
        if let (Some(host), Some(today)) = (host.as_ref(), today)
            && host.is_open()
            && let Some(idx) = host.index()
        {
            let mut chosen: HashMap<Date, String> = HashMap::new();
            let mut order: Vec<Date> = Vec::new();
            for j in idx.journals().iter() {
                // newest first
                if j.date > today {
                    continue;
                }
                match chosen.get(&j.date) {
                    None => {
                        chosen.insert(j.date, j.path.to_string());
                        order.push(j.date);
                    }
                    Some(_) => {
                        // the configured file name wins
                        if *j.path == *host.journal_path(&iso_date(j.date)) {
                            chosen.insert(j.date, j.path.to_string());
                        }
                    }
                }
            }
            next.push(Day {
                date: today,
                path: chosen
                    .get(&today)
                    .cloned()
                    .unwrap_or_else(|| host.journal_path(&iso_date(today))),
                exists: chosen.contains_key(&today),
            });
            for d in order {
                if d == today {
                    continue;
                }
                let path = chosen.get(&d).cloned().unwrap_or_default();
                if !self.include_empty && !self.shown.contains(&d) {
                    let content = idx.content(&path).unwrap_or_default();
                    if is_blank_note(&content) {
                        continue;
                    }
                }
                next.push(Day {
                    date: d,
                    path,
                    exists: true,
                });
            }
            for d in &next {
                self.shown.insert(d.date);
            }
        }
        let core = &mut self.base.core;
        core.apply_rows(
            &mut self.rows,
            next,
            |d| d.date,
            |a, b| a.path == b.path && a.exists == b.exists,
        );
        // Midnight while the app runs: the kept days' isToday / daysAgo are relative to today
        // (the rows themselves stay, so a day being edited keeps its delegate).
        if let (Some(last), Some(today)) = (self.last_today, today)
            && today != last
        {
            core.changed_all(self.rows.len(), Roles::Some(vec![IS_TODAY, DAYS_AGO]));
        }
        self.last_today = today;

        let path = self.today_path();
        let exists = self.today_exists();
        if path != self.last_today_path || exists != self.last_today_exists {
            self.last_today_path = path;
            self.last_today_exists = exists;
            self.base.core.signal("todayPathChanged");
        }
    }
}

impl ListView for JournalListModel {
    fn row_count(&self) -> usize {
        self.rows.len()
    }

    fn role_names(&self) -> &'static [&'static str] {
        ROLES
    }

    fn role_value(&self, row: usize, role: usize) -> String {
        let Some(r) = self.row(row) else {
            return String::new();
        };
        match role {
            0 => r.date,
            1 => r.path,
            2 => r.exists.to_string(),
            IS_TODAY => r.is_today.to_string(),
            DAYS_AGO => r.days_ago.to_string(),
            _ => String::new(),
        }
    }

    fn events(&self) -> &[ModelEvent] {
        self.base.core.events()
    }
}
