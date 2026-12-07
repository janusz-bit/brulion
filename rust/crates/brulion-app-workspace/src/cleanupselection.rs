//! `CleanupSelection` (`src/app/shell/cleanupselection.{h,cpp}`): what the cleanup view shows and
//! which unreferenced files are ticked.

use std::collections::HashSet;

use brulion_app_editor::host::ValueMap;
use brulion_markdown::Value;

/// One row of [`crate::Workspace::unreferenced_files`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct UnreferencedFileRow {
    pub path: String,
    pub title: String,
    pub folder: String,
    pub attachment: bool,
    pub picture: bool,
    pub pdf: bool,
    pub size: i64,
    pub size_text: String,
    pub modified: String,
    pub open_tasks: usize,
    pub reminders: usize,
}

/// Filter kind for [`CleanupSelection`]. Any unknown string falls back to [`CleanupKind::All`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum CleanupKind {
    #[default]
    All,
    Notes,
    Attachments,
}

impl CleanupKind {
    pub fn from_name(kind: &str) -> Self {
        match kind {
            "notes" => Self::Notes,
            "attachments" => Self::Attachments,
            _ => Self::All,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Notes => "notes",
            Self::Attachments => "attachments",
        }
    }
}

/// Events emitted by [`CleanupSelection`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CleanupEvent {
    Changed,
}

/// Tick `path` into `paths` (once if `on`, or remove all occurrences if `!on`).
fn tick(paths: &mut Vec<String>, path: &str, on: bool) {
    if !on {
        paths.retain(|p| p != path);
    } else if !paths.iter().any(|p| p == path) {
        paths.push(path.to_owned());
    }
}

/// What the cleanup view shows and what is ticked there.
#[derive(Debug, Clone, Default)]
pub struct CleanupSelection {
    files: Vec<UnreferencedFileRow>,
    kind: String,
    ticked: Vec<String>,
    shown: Vec<UnreferencedFileRow>,
    shown_ticked: Vec<String>,
    attachment_count: usize,
    ticked_with_work: usize,
    events: Vec<CleanupEvent>,
}

impl CleanupSelection {
    pub fn new() -> Self {
        Self {
            kind: "all".to_owned(),
            ..Self::default()
        }
    }

    pub fn files(&self) -> &[UnreferencedFileRow] {
        &self.files
    }

    pub fn set_files(&mut self, files: Vec<UnreferencedFileRow>) {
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

    pub fn shown(&self) -> &[UnreferencedFileRow] {
        &self.shown
    }

    pub fn shown_ticked(&self) -> &[String] {
        &self.shown_ticked
    }

    pub fn attachment_count(&self) -> usize {
        self.attachment_count
    }

    pub fn ticked_with_work(&self) -> usize {
        self.ticked_with_work
    }

    pub fn take_events(&mut self) -> Vec<CleanupEvent> {
        std::mem::take(&mut self.events)
    }

    /// `ticked` with `path` ticked (`on`) or unticked.
    pub fn with_ticked(&self, path: &str, on: bool) -> Vec<String> {
        let mut next = self.ticked.clone();
        tick(&mut next, path, on);
        next
    }

    /// `ticked` with every shown row ticked (`on`) or none of them.
    pub fn with_all_shown(&self, on: bool) -> Vec<String> {
        let mut next = self.ticked.clone();
        for row in &self.shown {
            tick(&mut next, &row.path, on);
        }
        next
    }

    /// `ticked` without the paths that are no longer in `files`.
    pub fn existing_ticks(&self) -> Vec<String> {
        let paths: HashSet<&str> = self.files.iter().map(|f| f.path.as_str()).collect();
        self.ticked
            .iter()
            .filter(|p| paths.contains(p.as_str()))
            .cloned()
            .collect()
    }

    /// The ticks a route keeps for Back: its `"selected"` list of paths (empty when missing).
    pub fn route_ticks(&self, route: &ValueMap) -> Vec<String> {
        match route.get("selected") {
            Some(Value::StringList(list)) => list.clone(),
            Some(Value::List(list)) => list.iter().map(Value::to_qstring).collect(),
            _ => Vec::new(),
        }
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
        self.events.push(CleanupEvent::Changed);
    }
}
