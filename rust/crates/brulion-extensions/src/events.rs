//! What the extensions' hooks hear of a burst of changes (`events.h`, docs/EXTENSIONS.md
//! "Hooks"): the notes that changed, the tasks whose status changed, the daily notes made — and
//! who changed them, as each extension's hooks get it. Pure: the app feeds it the vault's
//! changes, the tests their own.
//!
//! ```ignore
//! let mut batch = ChangeBatch::default();
//! batch.add(NoteChange { path: "Dom.md".into(), page: "Dom".into(), origin: Origin::Extension,
//!                        by: "przeglad-zadan".into(), depth: 1, ..NoteChange::default() });
//! batch.add_tasks(&change, &changed_tasks(&task_states(&before, &old), &task_states(&after, &new)));
//! for hook in engine.hooks("change") {
//!     let event = batch.change_event(&hook.extension);
//!     if !event.is_empty() { engine.run_hook(hook.id, &event); }
//! }
//! ```
//!
//! Who hears what:
//!
//! * a hook never hears what its own extension wrote (no echoes, no loop of one extension);
//! * every other change it hears — the editor, a sync, another program, an import, another
//!   extension (one extension's tick in its view reaches the page another one keeps);
//! * a chain of hooks answering hooks ends: what a call writes is one deeper than what it ran for
//!   (a command, an action, the console: 0, so their writes are 1; a hook that ran for changes of
//!   depth d writes d + 1), and a change deeper than [`ChangeBatch::MAX_DEPTH`] reaches no hook —
//!   `add` refuses it and counts it ([`ChangeBatch::dropped`]).
//!
//! A task's change is its status (" " → "x", "x" → " ", "/" …): a task is found again after an
//! edit by its text without its status and its done or cancelled date (✅ ❌), the n-th task of a
//! text before as the n-th after; a recurring task completed is the done one (its next occurrence
//! has another date). A task added, removed or rewritten is no task's change.

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use brulion_markdown::{ParsedNote, status_char};

use crate::blockedit::{block_line_text, plain_words, task_character};
use crate::host::{Variant, VariantMap, vmap, vtext};

/// Where a change comes from (an event's `source`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Origin {
    /// This device's app: the editor, a capture, the first line written into a day.
    #[default]
    App,
    /// An extension on this device ([`NoteChange::by`] says which).
    Extension,
    /// A sync brought it from another device.
    Sync,
    /// Another program, an import.
    Other,
}

/// "app", "extension", "sync" or "other".
pub fn origin_name(origin: Origin) -> &'static str {
    match origin {
        Origin::App => "app",
        Origin::Extension => "extension",
        Origin::Sync => "sync",
        Origin::Other => "other",
    }
}

/// One note's change as the hooks hear of it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NoteChange {
    pub path: String,
    /// Its name (title).
    pub page: String,
    pub origin: Origin,
    /// The extension that wrote it ([`Origin::Extension`]), else "".
    pub by: String,
    /// 0: the user, a sync, another program; see the module's documentation.
    pub depth: i64,
    /// The note was not there before.
    pub created: bool,
    pub deleted: bool,
    /// A daily note's day "2026-11-14", else "".
    pub date: String,
}

/// A task of a note as [`task_states`] finds it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TaskState {
    /// 0-based.
    pub line: usize,
    /// Its checkbox character (a Logseq keyword as one): " ", "x", "/", "-", ">".
    pub status: String,
    /// What finds it again after an edit (its text without status and ✅ / ❌ dates).
    pub key: String,
    /// The line as written (for its ref).
    pub raw: String,
    /// As a block's `text`.
    pub text: String,
    /// As a block's `plain`.
    pub plain: String,
}

// A task's text without what ticking it changes: the done and cancelled dates (with a time).
static STAMPS: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(
        r"[ \t\r\n\x0B\x0C]*[✅❌]\x{FE0F}?[ \t\r\n\x0B\x0C]*[0-9]{4}-[0-9]{2}-[0-9]{2}(?:[ T][0-9]{1,2}:[0-9]{2})?",
    )
    .expect("the stamps pattern is valid")
});

fn task_key(text: &str) -> String {
    brulion_qt::simplified(&STAMPS.replace_all(text, ""))
}

/// The tasks of a note (`content` is its text, `note` the same text parsed), in the order of
/// lines.
pub fn task_states(note: &ParsedNote, content: &str) -> Vec<TaskState> {
    let lines = brulion_text::split_lines(content);
    let mut out = Vec::new();
    for block in &note.blocks {
        let Some(task) = &block.task else { continue };
        if block.line >= lines.len() {
            continue;
        }
        let raw = lines[block.line].text.to_string();
        let status = task_character(&raw).unwrap_or_else(|| status_char(task.status).to_string());
        let text = block_line_text(&raw);
        out.push(TaskState {
            line: block.line,
            status,
            key: task_key(&text),
            plain: plain_words(&task.text),
            text,
            raw,
        });
    }
    out.sort_by_key(|t| t.line);
    out
}

/// A task whose status changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskChange {
    pub before: TaskState,
    pub after: TaskState,
}

/// The tasks found in both lists whose status differs, in the order of `after`.
pub fn changed_tasks(before: &[TaskState], after: &[TaskState]) -> Vec<TaskChange> {
    // The n-th task of a key before is the n-th of that key after.
    let mut earlier: HashMap<&str, Vec<&TaskState>> = HashMap::new();
    for t in before {
        earlier.entry(t.key.as_str()).or_default().push(t);
    }
    let mut seen: HashMap<&str, usize> = HashMap::new();
    let mut out = Vec::new();
    for t in after {
        let n = seen.entry(t.key.as_str()).or_insert(0);
        let index = *n;
        *n += 1;
        let Some(list) = earlier.get(t.key.as_str()) else {
            continue;
        };
        let Some(old) = list.get(index) else { continue };
        if old.status != t.status {
            out.push(TaskChange {
                before: (*old).clone(),
                after: t.clone(),
            });
        }
    }
    out
}

#[derive(Debug, Clone)]
struct TaskEntry {
    note: NoteChange,
    change: TaskChange,
}

/// The changes of one burst and the events each extension's hooks get of them.
#[derive(Debug, Clone, Default)]
pub struct ChangeBatch {
    changes: Vec<NoteChange>,
    tasks: Vec<TaskEntry>,
    dropped: usize,
    left_out: usize,
}

impl ChangeBatch {
    /// Hooks answering hooks, at most this many rounds.
    pub const MAX_DEPTH: i64 = 4;
    /// Task events of one burst (a sync of a year: no flood).
    pub const MAX_TASKS: usize = 200;

    /// Adds one note's change; false (nothing added, [`ChangeBatch::dropped`] counts it) when it
    /// is deeper than [`ChangeBatch::MAX_DEPTH`].
    pub fn add(&mut self, change: NoteChange) -> bool {
        if change.depth > Self::MAX_DEPTH {
            self.dropped += 1;
            return false;
        }
        self.changes.push(change);
        true
    }

    /// The tasks whose status the change of `note` changed (`add` it too).
    pub fn add_tasks(&mut self, note: &NoteChange, tasks: &[TaskChange]) {
        if note.depth > Self::MAX_DEPTH {
            return;
        }
        for t in tasks {
            if self.tasks.len() >= Self::MAX_TASKS {
                self.left_out += 1;
                continue;
            }
            self.tasks.push(TaskEntry {
                note: note.clone(),
                change: t.clone(),
            });
        }
    }

    /// Whether a sync or another program had a part in it and the user here had none. (What an
    /// extension wrote in answer to the burst before often comes with the next one.)
    pub fn is_from_outside(&self) -> bool {
        let has = |sought: &[Origin]| self.changes.iter().any(|c| sought.contains(&c.origin));
        has(&[Origin::Sync, Origin::Other]) && !has(&[Origin::App])
    }

    pub fn is_empty(&self) -> bool {
        self.changes.is_empty() && self.tasks.is_empty()
    }

    pub fn clear(&mut self) {
        self.changes.clear();
        self.tasks.clear();
        self.dropped = 0;
        self.left_out = 0;
    }

    /// Changes refused as too deep (`add`).
    pub fn dropped(&self) -> usize {
        self.dropped
    }

    /// Tasks beyond [`ChangeBatch::MAX_TASKS`].
    pub fn left_out(&self) -> usize {
        self.left_out
    }

    /// The deepest change `extension`'s hooks hear: what they write is one deeper.
    pub fn depth_for(&self, extension: &str) -> i64 {
        let mut depth = 0;
        for c in &self.changes {
            if c.by != extension || extension.is_empty() {
                depth = depth.max(c.depth);
            }
        }
        for t in &self.tasks {
            if t.note.by != extension || extension.is_empty() {
                depth = depth.max(t.note.depth);
            }
        }
        depth
    }

    /// The "change" event of `extension`'s hooks — `{pages, paths, by, sources}`: the pages
    /// changed by anything but itself (a deleted one too), `by` the other extensions among the
    /// writers, `sources` the origins —; empty when there is none for it.
    pub fn change_event(&self, extension: &str) -> VariantMap {
        let (mut pages, mut paths, mut by, mut sources) = (
            Vec::new(),
            Vec::new(),
            Vec::<String>::new(),
            Vec::<String>::new(),
        );
        let (mut known_paths, mut known_pages) = (HashSet::new(), HashSet::new());
        for c in &self.changes {
            if !extension.is_empty() && c.by == extension {
                continue; // its own write: no echo
            }
            // (Sets: a sync may bring tens of thousands of them.)
            if known_paths.insert(c.path.as_str()) {
                paths.push(c.path.clone());
                if known_pages.insert(c.page.as_str()) {
                    pages.push(c.page.clone());
                }
            }
            if !c.by.is_empty() && !by.contains(&c.by) {
                by.push(c.by.clone());
            }
            let source = origin_name(c.origin).to_string();
            if !sources.contains(&source) {
                sources.push(source);
            }
        }
        if paths.is_empty() {
            return VariantMap::new();
        }
        by.sort();
        let mut event = VariantMap::new();
        event.insert("pages".into(), Variant::StringList(pages));
        event.insert("paths".into(), Variant::StringList(paths));
        event.insert("by".into(), Variant::StringList(by));
        event.insert("sources".into(), Variant::StringList(sources));
        event
    }

    /// The "task" events of `extension`'s hooks: a block map each (ref, page, path, line, text,
    /// plain, task, date?) with `previous` (the status before), `source` and `by`.
    pub fn task_events(&self, extension: &str) -> Vec<VariantMap> {
        let mut out = Vec::new();
        for t in &self.tasks {
            if !extension.is_empty() && t.note.by == extension {
                continue;
            }
            let now = &t.change.after;
            let mut e = VariantMap::new();
            e.insert(
                "ref".into(),
                vtext(brulion_notebook::format_line_ref(
                    &t.note.path,
                    now.line,
                    &now.raw,
                )),
            );
            e.insert("page".into(), vtext(t.note.page.clone()));
            e.insert("path".into(), vtext(t.note.path.clone()));
            e.insert("line".into(), Variant::Int(now.line as i64 + 1));
            e.insert("text".into(), vtext(now.text.clone()));
            e.insert("plain".into(), vtext(now.plain.clone()));
            e.insert("task".into(), vtext(now.status.clone()));
            e.insert("previous".into(), vtext(t.change.before.status.clone()));
            e.insert("source".into(), vtext(origin_name(t.note.origin)));
            e.insert("by".into(), vtext(t.note.by.clone()));
            if !t.note.date.is_empty() {
                e.insert("date".into(), vtext(t.note.date.clone()));
            }
            out.push(e);
        }
        out
    }

    /// The "journal" events: `{date, page, path, source, by}` of every daily note made.
    pub fn journal_events(&self, extension: &str) -> Vec<VariantMap> {
        let mut out = Vec::new();
        let mut seen: HashSet<&str> = HashSet::new();
        for c in &self.changes {
            if !c.created
                || c.deleted
                || c.date.is_empty()
                || (!extension.is_empty() && c.by == extension)
            {
                continue;
            }
            if !seen.insert(&c.path) {
                continue;
            }
            let event = vmap([
                ("date", vtext(c.date.clone())),
                ("page", vtext(c.page.clone())),
                ("path", vtext(c.path.clone())),
                ("source", vtext(origin_name(c.origin))),
                ("by", vtext(c.by.clone())),
            ]);
            if let Variant::Map(m) = event {
                out.push(m);
            }
        }
        out
    }
}
