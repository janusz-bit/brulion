//! What the content models ask of the app around them (`shell::Workspace` in the C++): the open
//! notebook's index, files, history and clock, as plain data. The shell's host implements it over
//! the real notebook; the crate's [`crate::fake_host::FakeContentHost`] over memory. Everything
//! is `&self`: the host is shared as `Rc<dyn ContentHost>` and uses interior mutability.
//!
//! Modules that are not in Rust yet (the attachments' text search, the semantic search, the
//! synchronisation, GitHub, the AI chats' turns, the extensions, the exporters) are never called
//! from the crate: the host answers for them as plain data.

use std::cell::Ref;

use brulion_index::VaultIndex;
use brulion_markdown::{MacroView, macros::MacroSpan};
use brulion_vault::{FileStat, HistoryEntry};
use jiff::civil::DateTime;

/// A page a link or a tag leads to, as a route to navigate to (`Workspace::navigate`'s map).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Route {
    /// "page" | "tag".
    pub view: String,
    pub path: String,
    pub target: String,
    pub block_id: String,
    pub heading: String,
    pub tag: String,
}

/// One entry of the calendar (`Workspace::calendarItems`' rows).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CalendarItem {
    /// "journal" | "due" | "scheduled" | "reminder" | …
    pub kind: String,
    /// "YYYY-MM-DD".
    pub date: String,
    /// A task's status name ("todo", "done" …); "" for none.
    pub status: String,
    /// A reminder that rings (an alarm).
    pub alarm: bool,
    pub title: String,
    pub path: String,
    pub line: i64,
    /// "HH:mm"; "" for a day without a time.
    pub time: String,
}

/// A page's version on another device or service (GitHub's commit, the Nextcloud server's file
/// version) as the history lists it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RemoteVersion {
    /// Its id there (a commit's sha, the server's version id).
    pub id: String,
    /// "github" | "server".
    pub reason: String,
    /// When it was made, ms since the epoch.
    pub time_ms: i64,
    pub size: i64,
    /// A commit's message (first line).
    pub message: String,
    /// Who wrote it.
    pub author: String,
}

/// The notebook around a content model.
pub trait ContentHost {
    /// A notebook is open (its vault and index exist).
    fn is_open(&self) -> bool;
    /// The open notebook's index (`None` while closed).
    fn index(&self) -> Option<Ref<'_, VaultIndex>>;
    /// The workspace's clock: the local wall-clock time now.
    fn now(&self) -> DateTime;
    /// The local wall-clock time of a moment, ms since the epoch (`QDateTime::toLocalTime`).
    fn local_datetime(&self, ms: i64) -> Option<DateTime>;
    /// The path of the daily note of "YYYY-MM-DD" in the notebook's configured file name.
    fn journal_path(&self, date: &str) -> String;
    /// The notebook's Markdown files (`Vault::markdownFiles`).
    fn markdown_files(&self) -> Vec<FileStat>;
    /// A file's size and time (`Vault::stat`), also of one that is not Markdown.
    fn stat(&self, path: &str) -> Option<FileStat>;
    fn exists(&self, path: &str) -> bool;
    /// The text of a file; `None` when it cannot be read.
    fn read(&self, path: &str) -> Option<String>;
    /// The text of a file; "" when it cannot be read.
    fn read_file(&self, path: &str) -> String {
        self.read(path).unwrap_or_default()
    }
    /// Writes a file through the workspace (open editors reload); false when it failed.
    fn write_file(&self, path: &str, content: &str) -> bool;
    /// Sets the status of the task on `line` of `path` ("todo", "doing", "done", "deferred",
    /// "cancelled"; "" removes the marker); false when nothing changed.
    fn set_task_status(&self, _path: &str, _line: usize, _status: &str) -> bool {
        false
    }
    /// The device-local versions of a page, newest first (`History::list`).
    fn history_list(&self, _path: &str) -> Vec<HistoryEntry> {
        Vec::new()
    }
    /// The text of a device-local version ("" when unknown).
    fn history_text(&self, _id: &str) -> String {
        String::new()
    }
    /// Writes a version back to its page (the current text is kept as a version first).
    fn restore_version(&self, _path: &str, _id: &str) -> bool {
        false
    }
    /// The page's versions on GitHub (the linked repository's commits that changed it).
    fn github_versions(&self, _path: &str, _limit: usize) -> Vec<RemoteVersion> {
        Vec::new()
    }
    /// The page's versions the Nextcloud server keeps.
    fn server_versions(&self, _path: &str) -> Vec<RemoteVersion> {
        Vec::new()
    }
    /// The text of a remote version of a page; `None` when it is not reachable (yet).
    fn remote_version_text(&self, _path: &str, _version: &RemoteVersion) -> Option<String> {
        None
    }
    /// An app icon of that name exists in this build (a page's `icon:` may name one).
    fn has_app_icon(&self, _name: &str) -> bool {
        true
    }
    /// Extensions' macros are rendered in references.
    fn renders_macros(&self) -> bool {
        false
    }
    /// What a macro of the note `path` shows now.
    fn macro_view(&self, _macro: &MacroSpan, _path: &str) -> MacroView {
        MacroView::default()
    }
    /// Every linking file must be known (the index finishes its work).
    fn finish_indexing(&self) {}
    /// Follows a route (`Workspace::navigate`).
    fn navigate(&self, _route: &Route, _new_pane: bool) {}
    /// Opens an external address.
    fn open_url(&self, _url: &str) {}
    /// The page a link of `from` resolves to ("" none): the workspace's own resolution.
    fn resolve_link(&self, target: &str, from: &str) -> String {
        self.index()
            .and_then(|i| i.resolve_link(target, from))
            .map(|p| p.to_string())
            .unwrap_or_default()
    }
    /// The days "YYYY-MM-DD" from `from` to `to` that have a daily note.
    fn journal_dates(&self, _from: &str, _to: &str) -> Vec<String> {
        Vec::new()
    }
    /// The calendar's entries from `from` to `to` (inclusive, "YYYY-MM-DD").
    fn calendar_items(&self, _from: &str, _to: &str) -> Vec<CalendarItem> {
        Vec::new()
    }
    /// The UI language's code ("pl" | "en" | "de").
    fn ui_language(&self) -> String {
        "en".to_string()
    }
    /// Puts plain text on the clipboard; false without one.
    fn copy_text(&self, _text: &str) -> bool {
        false
    }
}
