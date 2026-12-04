//! The parsed-Markdown part of the shared data model (`src/core/types.h`): blocks, tasks,
//! reminders, links, headings, properties and the note itself, plus the fields of
//! `VaultConfig` the dialect reads.
//!
//! Positions are UTF-8 byte offsets into the note (R5); lines are 0-based. Where the C++ keeps
//! `-1` for "none" (a root block's parent) this keeps `None`.

use std::collections::BTreeMap;
use std::fmt;
use std::ops::Deref;
use std::sync::Arc;

use brulion_dates::{Date, DateSpec, Time, Weekday};
use jiff::civil::DateTime;

use crate::value::Value;

/// POSIX-style path relative to the vault root, no leading slash: "journals/2026-10-14.md".
pub type VaultPath = String;

/// The kind of a block (`types.h`'s `BlockKind`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum BlockKind {
    ListItem,
    #[default]
    Paragraph,
    Heading,
    Code,
    Table,
    Quote,
    Callout,
    Rule,
    Html,
    Frontmatter,
}

/// A task's status (`types.h`'s `TaskStatus`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, PartialOrd, Ord)]
pub enum TaskStatus {
    #[default]
    Todo,
    Doing,
    Done,
    Cancelled,
    Deferred,
}

/// A task's priority (`types.h`'s `Priority`), ordered from none to highest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, PartialOrd, Ord)]
pub enum Priority {
    #[default]
    None,
    Lowest,
    Low,
    Medium,
    High,
    Highest,
}

/// A task of a block (`types.h`'s `Task`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Task {
    pub status: TaskStatus,
    /// As written: " ", "x", "/", "-", ">", "TODO", "DONE", …
    pub marker: String,
    /// Text without checkbox and metadata tokens.
    pub text: String,
    pub line: usize,
    pub due: Option<DateSpec>,
    pub scheduled: Option<DateSpec>,
    pub start: Option<DateSpec>,
    pub created: Option<Date>,
    pub done_date: Option<Date>,
    pub cancelled_date: Option<Date>,
    /// Canonical English rule ("every week on Monday"), empty if none.
    pub recurrence: String,
    pub priority: Priority,
    /// Obsidian Tasks dependencies (SYNTAX §5 "Dependencies"): the task's `🆔 id` (the first one
    /// on its first line; empty if none)…
    pub id: String,
    /// …and the ids of its `⛔ a,b` tokens (written order, duplicates removed).
    pub depends_on: Vec<String>,
    /// Time tracking (SYNTAX §5 "Time tracking"): seconds of the closed `CLOCK:` entries of the
    /// block's `:LOGBOOK:` drawer (overlapping entries counted once)…
    pub clocked_seconds: i64,
    /// …and the start of a running one (local wall-clock time; `None` when no clock runs).
    pub clock_start: Option<DateTime>,
}

/// A reminder of a block (`types.h`'s `Reminder`).
#[derive(Debug, Clone, PartialEq)]
pub struct Reminder {
    /// Always has a time after parsing (the default time from [`VaultConfig`]).
    pub at: DateSpec,
    /// "⏰!" — loud, persistent.
    pub alarm: bool,
    /// Canonical rule from a 🔁 token in the same block.
    pub recurrence: String,
    /// Block text with tokens stripped (the notification's body).
    pub text: String,
    pub line: usize,
}

/// The kind of a link (`types.h`'s `LinkKind`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum LinkKind {
    #[default]
    Wiki,
    Embed,
    BlockRef,
    BlockEmbed,
    Markdown,
    Url,
}

/// A link of a note (`types.h`'s `Link`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Link {
    pub kind: LinkKind,
    /// Page name / path / URL / block id (for block refs).
    pub target: String,
    /// Alias after '|' or Markdown link text.
    pub display: String,
    /// After '#'.
    pub heading: String,
    /// After '#^', or the id of a ((ref)).
    pub block_id: String,
    pub line: usize,
    /// Byte offsets in the whole document (the C++ counts UTF-16 code units).
    pub from: usize,
    pub to: usize,
}

/// A heading of a note (`types.h`'s `Heading`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Heading {
    pub level: usize,
    pub text: String,
    pub line: usize,
}

/// A frontmatter mapping (`QVariantMap`): ordered by key.
pub type VariantMap = BTreeMap<String, Value>;

/// Page or block properties: lower-case key → [`Value::String`] or [`Value::StringList`]
/// (frontmatter values may be other values). Ordered by key, as the C++'s `QMap`.
pub type Properties = BTreeMap<String, Value>;

/// Text shared with the note it was parsed from (`types.h`'s `BlockSource` and `BlockText`): a
/// slice of the note's buffer where the text is one piece of it, else a buffer of its own. Reads
/// as a `&str` (`Deref`); clones share the buffer.
#[derive(Clone)]
pub struct SharedText {
    buf: Arc<str>,
    from: usize,
    to: usize,
    slice: bool,
}

impl SharedText {
    /// A text of its own.
    pub fn own(text: impl Into<Arc<str>>) -> Self {
        let buf: Arc<str> = text.into();
        let to = buf.len();
        SharedText {
            buf,
            from: 0,
            to,
            slice: false,
        }
    }

    /// The text `buf[from..to]`, sharing `buf` (an empty range: an empty text of its own).
    pub fn slice(buf: &Arc<str>, from: usize, to: usize) -> Self {
        if to > from {
            SharedText {
                buf: Arc::clone(buf),
                from,
                to,
                slice: true,
            }
        } else {
            SharedText::default()
        }
    }

    pub fn as_str(&self) -> &str {
        &self.buf[self.from..self.to]
    }

    /// Is this a slice of the note's text (the index cache stores such texts as offsets)?
    pub fn is_slice(&self) -> bool {
        self.slice
    }

    /// Start of the slice in the note (0 for a text of its own).
    pub fn from(&self) -> usize {
        self.from
    }

    /// End of the slice in the note (the length for a text of its own).
    pub fn to(&self) -> usize {
        self.to
    }

    /// The buffer the text lives in: the whole note for a slice.
    pub fn buffer(&self) -> &Arc<str> {
        &self.buf
    }
}

impl Default for SharedText {
    fn default() -> Self {
        thread_local! {
            static EMPTY: Arc<str> = Arc::from("");
        }
        SharedText {
            buf: EMPTY.with(Arc::clone),
            from: 0,
            to: 0,
            slice: false,
        }
    }
}

impl Deref for SharedText {
    type Target = str;
    fn deref(&self) -> &str {
        self.as_str()
    }
}

impl AsRef<str> for SharedText {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

impl fmt::Debug for SharedText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self.as_str(), f)
    }
}

impl fmt::Display for SharedText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl PartialEq for SharedText {
    fn eq(&self, other: &Self) -> bool {
        self.as_str() == other.as_str()
    }
}

impl Eq for SharedText {}

impl PartialEq<str> for SharedText {
    fn eq(&self, other: &str) -> bool {
        self.as_str() == other
    }
}

impl PartialEq<&str> for SharedText {
    fn eq(&self, other: &&str) -> bool {
        self.as_str() == *other
    }
}

impl PartialEq<String> for SharedText {
    fn eq(&self, other: &String) -> bool {
        self.as_str() == other.as_str()
    }
}

impl From<String> for SharedText {
    fn from(s: String) -> Self {
        SharedText::own(s)
    }
}

impl From<&str> for SharedText {
    fn from(s: &str) -> Self {
        SharedText::own(s)
    }
}

/// A block of a note (`types.h`'s `Block`).
#[derive(Debug, Clone, Default)]
pub struct Block {
    /// Explicit block id (^abc123 or Logseq id::), empty if none.
    pub id: String,
    pub kind: BlockKind,
    /// First line (0-based, inclusive).
    pub line: usize,
    /// Last line including children.
    pub end_line: usize,
    /// Last line of the block's own content.
    pub own_end_line: usize,
    /// Outline depth, 0 = top level.
    pub depth: usize,
    pub heading_level: usize,
    /// Index into [`ParsedNote::blocks`], `None` for roots (the C++'s -1).
    pub parent: Option<usize>,
    /// Own source lines (without children) joined with '\n', usually a slice of the note.
    pub raw: SharedText,
    /// Content with marker / checkbox / id / properties / tokens stripped, usually a slice.
    pub text: SharedText,
    /// Fenced code language ("calc", "query", …).
    pub lang: String,
    pub properties: Properties,
    /// Shared with [`ParsedNote::tasks`] (most blocks are no tasks).
    pub task: Option<Arc<Task>>,
    pub reminders: Vec<Reminder>,
    /// Lower-case, without '#'.
    pub tags: Vec<String>,
    /// Indices into [`ParsedNote::blocks`].
    pub children: Vec<usize>,
}

/// A parsed note (`types.h`'s `ParsedNote`).
#[derive(Debug, Clone, Default)]
pub struct ParsedNote {
    pub path: VaultPath,
    /// File base name without .md.
    pub title: String,
    pub frontmatter: VariantMap,
    /// Page-level properties.
    pub properties: Properties,
    pub aliases: Vec<String>,
    /// Page tags + all block tags, lower-case, deduplicated.
    pub tags: Vec<String>,
    /// All blocks in document order (pre-order); the tree via parent / children.
    pub blocks: Vec<Block>,
    pub links: Vec<Link>,
    pub headings: Vec<Heading>,
    /// The blocks' tasks (shared with [`Block::task`]), in document order.
    pub tasks: Vec<Arc<Task>>,
    pub reminders: Vec<Reminder>,
    /// Block id → index into `blocks`.
    pub block_ids: BTreeMap<String, usize>,
    pub journal_date: Option<Date>,
}

/// How a note is shown and edited (SYNTAX §4 "Note mode").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum NoteMode {
    #[default]
    Outline,
    Document,
}

/// The fields of `VaultConfig` (`.brulion/config.json`) the dialect reads, with its defaults.
#[derive(Debug, Clone, PartialEq)]
pub struct VaultConfig {
    pub journals_folder: String,
    /// A Qt `QDate` format string.
    pub journal_file_format: String,
    pub default_reminder_time: Time,
    pub week_starts_on: Weekday,
    /// Journal pages without an explicit `brulion:` mode.
    pub journal_mode: NoteMode,
    /// New pages; other pages the content does not decide.
    pub page_mode: NoteMode,
}

impl Default for VaultConfig {
    fn default() -> Self {
        VaultConfig {
            journals_folder: "journals".into(),
            journal_file_format: "yyyy-MM-dd".into(),
            default_reminder_time: Time::constant(9, 0, 0, 0),
            week_starts_on: Weekday::Monday,
            journal_mode: NoteMode::Outline,
            page_mode: NoteMode::Document,
        }
    }
}
