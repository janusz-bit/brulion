//! Cleanup view filtering and selection state (`src/app/shell/cleanupselection.h/.cpp`): filters
//! unreferenced files by kind (`"all"`, `"notes"`, `"attachments"`) and maintains ticked paths
//! with counts of attachments and ticked items containing open tasks or reminders.

use std::collections::HashSet;

use brulion_qtjson::{Object, Value};

/// One row of `Workspace::unreferencedFiles()`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CleanupFile {
    pub path: String,
    pub title: String,
    pub folder: String,
    pub attachment: bool,
    pub picture: bool,
    pub pdf: bool,
    pub size: i64,
    pub size_text: String,
    pub modified: i64,
    pub open_tasks: i32,
    pub reminders: i32,
}

/// Signals emitted by [`CleanupSelection`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CleanupSelectionEvent {
    Changed,
}

/// Filters unreferenced files and manages ticks (`brulion::shell::CleanupSelection`).
#[derive(Debug, Clone)]
pub struct CleanupSelection {
    files: Vec<CleanupFile>,
    kind: String,
    ticked: Vec<String>,
    shown: Vec<CleanupFile>,
    shown_ticked: Vec<String>,
    attachment_count: usize,
    ticked_with_work: usize,
    events: Vec<CleanupSelectionEvent>,
}

impl Default for CleanupSelection {
    fn default() -> Self {
        Self::new()
    }
}

/// `paths` with `path` ticked (`on`: once) or removed.
fn tick(paths: &mut Vec<String>, path: &str, on: bool) {
    if !on {
        paths.retain(|p| p != path);
    } else if !paths.iter().any(|p| p == path) {
        paths.push(path.to_owned());
    }
}

impl CleanupSelection {
    pub fn new() -> Self {
        Self {
            files: Vec::new(),
            kind: "all".to_owned(),
            ticked: Vec::new(),
            shown: Vec::new(),
            shown_ticked: Vec::new(),
            attachment_count: 0,
            ticked_with_work: 0,
            events: Vec::new(),
        }
    }

    pub fn files(&self) -> &[CleanupFile] {
        &self.files
    }

    pub fn set_files(&mut self, files: Vec<CleanupFile>) {
        self.files = files;
        self.update();
    }

    pub fn kind(&self) -> &str {
        &self.kind
    }

    pub fn set_kind(&mut self, kind: impl Into<String>) {
        let kind = kind.into();
        if self.kind == kind {
            return;
        }
        self.kind = kind;
        self.update();
    }

    pub fn ticked(&self) -> &[String] {
        &self.ticked
    }

    pub fn set_ticked(&mut self, ticked: Vec<String>) {
        if self.ticked == ticked {
            return;
        }
        self.ticked = ticked;
        self.update();
    }

    /// Rows matching [`Self::kind`], in the order of [`Self::files`].
    pub fn shown(&self) -> &[CleanupFile] {
        &self.shown
    }

    /// Paths of the shown rows that are ticked, in the order of [`Self::files`].
    pub fn shown_ticked(&self) -> &[String] {
        &self.shown_ticked
    }

    /// Total attachment rows across all [`Self::files`].
    pub fn attachment_count(&self) -> usize {
        self.attachment_count
    }

    /// Shown and ticked rows that have open tasks or reminders.
    pub fn ticked_with_work(&self) -> usize {
        self.ticked_with_work
    }

    /// Copy of [`Self::ticked`] with `path` ticked (`on`) or unticked.
    pub fn with_ticked(&self, path: &str, on: bool) -> Vec<String> {
        let mut next = self.ticked.clone();
        tick(&mut next, path, on);
        next
    }

    /// Copy of [`Self::ticked`] with every shown row ticked (`on`) or unticked.
    pub fn with_all_shown(&self, on: bool) -> Vec<String> {
        let mut next = self.ticked.clone();
        for file in &self.shown {
            tick(&mut next, &file.path, on);
        }
        next
    }

    /// Copy of [`Self::ticked`] without paths that are no longer in [`Self::files`].
    pub fn existing_ticks(&self) -> Vec<String> {
        let paths: HashSet<&str> = self.files.iter().map(|f| f.path.as_str()).collect();
        self.ticked
            .iter()
            .filter(|p| paths.contains(p.as_str()))
            .cloned()
            .collect()
    }

    /// Extracts the `"selected"` list of paths from a navigation route object.
    pub fn route_ticks(&self, route: &Object) -> Vec<String> {
        match route.value("selected") {
            Value::Array(items) => items.iter().map(Value::to_qstring).collect(),
            Value::String(s) => vec![s.as_str().to_owned()],
            _ => Vec::new(),
        }
    }

    /// Drains pending events since the last call.
    pub fn take_events(&mut self) -> Vec<CleanupSelectionEvent> {
        std::mem::take(&mut self.events)
    }

    fn update(&mut self) {
        let attachments = self.kind == "attachments";
        let all = !attachments && self.kind != "notes";
        let ticked: HashSet<&str> = self.ticked.iter().map(String::as_str).collect();
        self.shown.clear();
        self.shown_ticked.clear();
        self.attachment_count = 0;
        self.ticked_with_work = 0;
        for file in &self.files {
            if file.attachment {
                self.attachment_count += 1;
            }
            if !all && file.attachment != attachments {
                continue;
            }
            self.shown.push(file.clone());
            if !ticked.contains(file.path.as_str()) {
                continue;
            }
            self.shown_ticked.push(file.path.clone());
            if file.open_tasks > 0 || file.reminders > 0 {
                self.ticked_with_work += 1;
            }
        }
        self.events.push(CleanupSelectionEvent::Changed);
    }
}
