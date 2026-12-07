//! A [`ContentHost`] over memory — the tests' notebook (the C++ tests open a real `Workspace` on
//! a temporary folder). It holds files with their times, a real [`VaultIndex`] kept in step with
//! them, the clock, device-local history, a calendar and what the models asked the app to do.
//! Changes made through it are what the app sees as a write by another program: tell the models
//! (`on_revision_changed`, `on_index_changed`) as the real host does.

use std::cell::{Cell, Ref, RefCell};
use std::collections::BTreeMap;

use brulion_index::VaultIndex;
use brulion_markdown::VaultConfig;
use brulion_markdown::journal_path_for_date;
use brulion_vault::{FileStat, HistoryEntry};
use jiff::civil::{Date, DateTime};
use jiff::tz::TimeZone;

use crate::host::{CalendarItem, ContentHost, RemoteVersion, Route};
use crate::util::parse_iso_date;

#[derive(Debug, Clone)]
struct FakeFile {
    content: String,
    mtime: i64,
}

#[derive(Debug, Clone)]
struct StoredVersion {
    path: String,
    entry: HistoryEntry,
    text: String,
}

/// The tests' notebook.
pub struct FakeContentHost {
    open: Cell<bool>,
    index: RefCell<VaultIndex>,
    files: RefCell<BTreeMap<String, FakeFile>>,
    now: Cell<DateTime>,
    config: VaultConfig,
    versions: RefCell<Vec<StoredVersion>>,
    next_version: Cell<u32>,
    task_calls: RefCell<Vec<(String, usize, String)>>,
    calendar: RefCell<Vec<CalendarItem>>,
    github: RefCell<Vec<RemoteVersion>>,
    server: RefCell<Vec<RemoteVersion>>,
    remote_texts: RefCell<BTreeMap<String, String>>,
    navigations: RefCell<Vec<(Route, bool)>>,
    urls: RefCell<Vec<String>>,
    clipboard: RefCell<Option<String>>,
    app_icons: RefCell<Vec<String>>,
    fail_writes: Cell<bool>,
    history_reason: RefCell<String>,
    tick: Cell<i64>,
    attachment_hits: RefCell<Vec<brulion_attachments::Hit>>,
    saved: RefCell<Vec<(String, Vec<u8>)>>,
    semantic: RefCell<crate::host::SemanticAnswer>,
}

impl std::fmt::Debug for FakeContentHost {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FakeContentHost")
            .field("files", &self.files.borrow().len())
            .field("now", &self.now.get())
            .finish()
    }
}

/// The moment (ms since the epoch) of a local wall-clock time, the zone being UTC.
pub fn epoch_ms(t: DateTime) -> i64 {
    TimeZone::UTC
        .to_timestamp(t)
        .map(|ts| ts.as_millisecond())
        .unwrap_or(0)
}

impl FakeContentHost {
    /// An open, empty notebook; the clock at 2026-10-14 10:30 (a Wednesday).
    pub fn new() -> Self {
        let config = VaultConfig::default();
        FakeContentHost {
            open: Cell::new(true),
            index: RefCell::new(VaultIndex::new(config.clone())),
            files: RefCell::new(BTreeMap::new()),
            now: Cell::new(jiff::civil::date(2026, 10, 14).at(10, 30, 0, 0)),
            config,
            versions: RefCell::new(Vec::new()),
            next_version: Cell::new(1),
            task_calls: RefCell::new(Vec::new()),
            calendar: RefCell::new(Vec::new()),
            github: RefCell::new(Vec::new()),
            server: RefCell::new(Vec::new()),
            remote_texts: RefCell::new(BTreeMap::new()),
            navigations: RefCell::new(Vec::new()),
            urls: RefCell::new(Vec::new()),
            clipboard: RefCell::new(None),
            app_icons: RefCell::new(Vec::new()),
            fail_writes: Cell::new(false),
            history_reason: RefCell::new("user".to_string()),
            tick: Cell::new(0),
            attachment_hits: RefCell::new(Vec::new()),
            saved: RefCell::new(Vec::new()),
            semantic: RefCell::new(crate::host::SemanticAnswer::Inactive),
        }
    }

    /// A notebook with these files (each written at the clock's time).
    pub fn with_files(files: &[(&str, &str)]) -> Self {
        let host = FakeContentHost::new();
        for (path, content) in files {
            host.put(path, content);
        }
        host
    }

    pub fn config(&self) -> &VaultConfig {
        &self.config
    }

    pub fn set_open(&self, open: bool) {
        self.open.set(open);
    }

    pub fn set_now(&self, now: DateTime) {
        self.now.set(now);
    }

    pub fn now_ms(&self) -> i64 {
        epoch_ms(self.now.get())
    }

    /// Writes a file as another program would (the file's time is the clock's) and indexes it.
    pub fn put(&self, path: &str, content: &str) {
        self.put_at(path, content, self.now_ms());
    }

    /// The same with the file's own time.
    pub fn put_at(&self, path: &str, content: &str, mtime: i64) {
        self.files.borrow_mut().insert(
            path.to_string(),
            FakeFile {
                content: content.to_string(),
                mtime,
            },
        );
        self.index.borrow_mut().update(path, content);
    }

    pub fn remove(&self, path: &str) {
        self.files.borrow_mut().remove(path);
        self.index.borrow_mut().remove(path);
    }

    pub fn rename(&self, from: &str, to: &str) {
        let file = self.files.borrow_mut().remove(from);
        if let Some(f) = file {
            self.index.borrow_mut().rename(from, to, &f.content);
            self.files.borrow_mut().insert(to.to_string(), f);
        }
    }

    /// The text of a file ("" when there is none).
    pub fn file(&self, path: &str) -> String {
        self.files
            .borrow()
            .get(path)
            .map(|f| f.content.clone())
            .unwrap_or_default()
    }

    /// The index, to change it (`update`, `set_config` …) apart from the files.
    pub fn index_mut(&self) -> std::cell::RefMut<'_, VaultIndex> {
        self.index.borrow_mut()
    }

    /// Keeps a version of a page's text (as the notebook's history does before a change).
    pub fn add_version(&self, path: &str, time_ms: i64, reason: &str, text: &str) -> String {
        let n = self.next_version.get();
        self.next_version.set(n + 1);
        let id = format!("v{n}");
        self.versions.borrow_mut().push(StoredVersion {
            path: path.to_string(),
            entry: HistoryEntry {
                id: id.clone(),
                time_ms,
                size: text.len() as i64,
                reason: reason.to_string(),
            },
            text: text.to_string(),
        });
        id
    }

    /// The moment of the next version: the clock's, a millisecond later each time (the notebook's
    /// history reads the real clock).
    fn next_version_ms(&self) -> i64 {
        let t = self.tick.get() + 1;
        self.tick.set(t);
        self.now_ms() + t
    }

    /// The reason the next versions are kept for ("user", "cli" …).
    pub fn set_history_reason(&self, reason: &str) {
        *self.history_reason.borrow_mut() = reason.to_string();
    }

    pub fn set_calendar(&self, items: Vec<CalendarItem>) {
        *self.calendar.borrow_mut() = items;
    }

    pub fn set_github(&self, versions: Vec<RemoteVersion>) {
        *self.github.borrow_mut() = versions;
    }

    pub fn set_server(&self, versions: Vec<RemoteVersion>) {
        *self.server.borrow_mut() = versions;
    }

    /// The text a remote version gives once it is fetched.
    pub fn set_remote_text(&self, id: &str, text: &str) {
        self.remote_texts
            .borrow_mut()
            .insert(id.to_string(), text.to_string());
    }

    /// The task statuses the models asked for: (path, line, status).
    pub fn task_calls(&self) -> Vec<(String, usize, String)> {
        self.task_calls.borrow().clone()
    }

    pub fn navigations(&self) -> Vec<(Route, bool)> {
        self.navigations.borrow().clone()
    }

    pub fn opened_urls(&self) -> Vec<String> {
        self.urls.borrow().clone()
    }

    pub fn clipboard(&self) -> Option<String> {
        self.clipboard.borrow().clone()
    }

    /// The app icons this build has (an empty list: every icon exists).
    pub fn set_app_icons(&self, names: &[&str]) {
        *self.app_icons.borrow_mut() = names.iter().map(|n| n.to_string()).collect();
    }

    /// Writes fail (a read-only folder).
    pub fn set_fail_writes(&self, on: bool) {
        self.fail_writes.set(on);
    }
}

impl Default for FakeContentHost {
    fn default() -> Self {
        FakeContentHost::new()
    }
}

impl ContentHost for FakeContentHost {
    fn is_open(&self) -> bool {
        self.open.get()
    }

    fn index(&self) -> Option<Ref<'_, VaultIndex>> {
        self.open.get().then(|| self.index.borrow())
    }

    fn now(&self) -> DateTime {
        self.now.get()
    }

    fn local_datetime(&self, ms: i64) -> Option<DateTime> {
        let ts = jiff::Timestamp::from_millisecond(ms).ok()?;
        Some(TimeZone::UTC.to_datetime(ts))
    }

    fn journal_path(&self, date: &str) -> String {
        match parse_iso_date(date) {
            Some(d) => {
                journal_path_for_date(d, &self.config, brulion_dates::qt_format::QtLocale::C)
            }
            None => String::new(),
        }
    }

    fn markdown_files(&self) -> Vec<FileStat> {
        self.files
            .borrow()
            .iter()
            .filter(|(p, _)| brulion_util::paths::is_markdown(p))
            .map(|(p, f)| FileStat::new(p.clone(), false, f.content.len() as i64, f.mtime))
            .collect()
    }

    fn stat(&self, path: &str) -> Option<FileStat> {
        self.files
            .borrow()
            .get(path)
            .map(|f| FileStat::new(path, false, f.content.len() as i64, f.mtime))
    }

    fn exists(&self, path: &str) -> bool {
        self.files.borrow().contains_key(path)
    }

    fn read(&self, path: &str) -> Option<String> {
        self.files.borrow().get(path).map(|f| f.content.clone())
    }

    fn write_file(&self, path: &str, content: &str) -> bool {
        if self.fail_writes.get() {
            return false;
        }
        if let Some(old) = self.read(path)
            && old != content
        {
            let ms = self.next_version_ms();
            let reason = self.history_reason.borrow().clone();
            self.add_version(path, ms, &reason, &old);
        }
        self.put(path, content);
        true
    }

    fn set_task_status(&self, path: &str, line: usize, status: &str) -> bool {
        use brulion_markdown::TaskStatus;
        self.task_calls
            .borrow_mut()
            .push((path.to_string(), line, status.to_string()));
        let Some(content) = self.read(path) else {
            return false;
        };
        let today = self.now.get().date();
        let status = match status {
            "" => {
                let next = brulion_markdown::remove_task_marker(&content, line);
                return next != content && self.write_file(path, &next);
            }
            "todo" => TaskStatus::Todo,
            "doing" => TaskStatus::Doing,
            "done" => TaskStatus::Done,
            "deferred" => TaskStatus::Deferred,
            "cancelled" => TaskStatus::Cancelled,
            _ => return false,
        };
        let next = brulion_markdown::set_task_status(&content, line, status, today);
        next != content && self.write_file(path, &next)
    }

    fn history_list(&self, path: &str) -> Vec<HistoryEntry> {
        let mut list: Vec<HistoryEntry> = self
            .versions
            .borrow()
            .iter()
            .filter(|v| v.path == path)
            .map(|v| v.entry.clone())
            .collect();
        list.sort_by_key(|a| std::cmp::Reverse(a.time_ms));
        list
    }

    fn history_text(&self, id: &str) -> String {
        self.versions
            .borrow()
            .iter()
            .find(|v| v.entry.id == id)
            .map(|v| v.text.clone())
            .unwrap_or_default()
    }

    fn restore_version(&self, path: &str, id: &str) -> bool {
        let text = self
            .versions
            .borrow()
            .iter()
            .find(|v| v.entry.id == id && v.path == path)
            .map(|v| v.text.clone());
        let Some(text) = text else { return false };
        if let Some(current) = self.read(path) {
            let ms = self.next_version_ms();
            self.add_version(path, ms, "restore", &current);
        }
        self.put(path, &text);
        true
    }

    fn github_versions(&self, _path: &str, limit: usize) -> Vec<RemoteVersion> {
        self.github.borrow().iter().take(limit).cloned().collect()
    }

    fn server_versions(&self, _path: &str) -> Vec<RemoteVersion> {
        self.server.borrow().clone()
    }

    fn remote_version_text(&self, _path: &str, version: &RemoteVersion) -> Option<String> {
        self.remote_texts.borrow().get(&version.id).cloned()
    }

    fn has_app_icon(&self, name: &str) -> bool {
        let icons = self.app_icons.borrow();
        icons.is_empty() || icons.iter().any(|i| i == name)
    }

    fn navigate(&self, route: &Route, new_pane: bool) {
        self.navigations
            .borrow_mut()
            .push((route.clone(), new_pane));
    }

    fn open_url(&self, url: &str) {
        self.urls.borrow_mut().push(url.to_string());
    }

    fn journal_dates(&self, from: &str, to: &str) -> Vec<String> {
        let (Some(a), Some(b)) = (parse_iso_date(from), parse_iso_date(to)) else {
            return Vec::new();
        };
        let Some(index) = self.index() else {
            return Vec::new();
        };
        let mut days: Vec<Date> = index
            .journals()
            .iter()
            .map(|j| j.date)
            .filter(|d| *d >= a && *d <= b)
            .collect();
        days.sort();
        days.dedup();
        days.into_iter().map(crate::util::iso_date).collect()
    }

    fn calendar_items(&self, from: &str, to: &str) -> Vec<CalendarItem> {
        self.calendar
            .borrow()
            .iter()
            .filter(|i| i.date.as_str() >= from && i.date.as_str() <= to)
            .cloned()
            .collect()
    }

    fn epoch_ms(&self, local: DateTime) -> i64 {
        epoch_ms(local)
    }

    fn search_attachments(
        &self,
        _text: &str,
        limit: usize,
        scopes: brulion_attachments::Scopes,
    ) -> Vec<brulion_attachments::Hit> {
        self.attachment_hits
            .borrow()
            .iter()
            .filter(|h| {
                let bit = match h.kind {
                    brulion_attachments::Kind::Pdf => brulion_attachments::SCOPE_PDF,
                    brulion_attachments::Kind::Picture => brulion_attachments::SCOPE_PICTURES,
                    _ => brulion_attachments::SCOPE_DOCUMENTS,
                };
                scopes & bit != 0
            })
            .take(limit)
            .cloned()
            .collect()
    }

    fn semantic_search(
        &self,
        _text: &str,
        _lexical: &[(String, f64)],
        _want: usize,
    ) -> crate::host::SemanticAnswer {
        self.semantic.borrow().clone()
    }

    fn export_page(&self, path: &str, format: &str) -> Vec<u8> {
        // (The exporters stay with the host: Markdown is the page itself.)
        if format == "html" {
            return Vec::new();
        }
        self.read(path).map(String::into_bytes).unwrap_or_default()
    }

    fn save_file(&self, target: &str, data: &[u8]) -> bool {
        self.saved
            .borrow_mut()
            .push((target.to_string(), data.to_vec()));
        true
    }

    fn copy_text(&self, text: &str) -> bool {
        *self.clipboard.borrow_mut() = Some(text.to_string());
        true
    }
}

impl FakeContentHost {
    /// What `search_attachments` answers (the hits as the attachments' search found them).
    pub fn set_attachment_hits(&self, hits: Vec<brulion_attachments::Hit>) {
        *self.attachment_hits.borrow_mut() = hits;
    }

    /// The files the models asked to save: (target, bytes).
    pub fn saved_files(&self) -> Vec<(String, Vec<u8>)> {
        self.saved.borrow().clone()
    }

    /// What `semantic_search` answers.
    pub fn set_semantic(&self, answer: crate::host::SemanticAnswer) {
        *self.semantic.borrow_mut() = answer;
    }
}
