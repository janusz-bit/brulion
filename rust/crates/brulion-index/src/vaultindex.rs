//! [`VaultIndex`] — the incremental in-memory index of a vault's notes (`vaultindex.h`,
//! `vaultindex_p.h`, `vaultindex.cpp`): construction, incremental upkeep, the change log, the
//! notification and the full-text index's background work. The read-only views are in
//! [`crate::views`], page properties in [`crate::properties`], task dependencies in
//! [`crate::taskdeps`].
//!
//! # The host drives it (R7)
//!
//! The C++ `VaultIndex` is a `QObject` with two timers. Here:
//!
//! * `changed()` is coalesced by the host: every change sets a pending flag;
//!   [`VaultIndex::take_changed`] (once per event-loop turn: the C++'s zero timer) returns and clears
//!   it while no batch is open, and [`VaultIndex::end_batch`] returns true when the batch it closes
//!   is the outermost and something changed (the C++ emits right there).
//! * The full-text index catches up in the background once changes pause: the host waits
//!   [`SEARCH_IDLE_MS`] after the last notification, then calls [`VaultIndex::search_step`] (about
//!   [`SEARCH_SLICE_MS`] per call; `out_of_time` is its clock) while
//!   [`VaultIndex::pending_search_documents`] is not zero — or, with a worker, takes jobs
//!   ([`VaultIndex::take_search_job`]), runs [`SearchJob::run`] on any thread and hands the result
//!   back ([`VaultIndex::apply_search_job`]).
//!
//! # Ownership
//!
//! A note's record ([`Entry`]: path, text, parse, content key, recency, the keys it is filed
//! under) never changes once filed — a change of the note files a new record — and is shared
//! (`Arc`) with the derived lists and the index cache's snapshots; the resolution of its links,
//! which changes as names come and go, lives beside it in the index. The derived lists are
//! `Arc<Vec<_>>` patched copy-on-write (a list a consumer still holds is copied first, as Qt
//! detaches a shared `QList`).

#![expect(
    clippy::disallowed_types,
    reason = "O(1) vault-wide inverted index lookup tables; all public query and view outputs sort deterministically before returning"
)]

use jiff::tz::TimeZone;
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};
use std::sync::{Arc, OnceLock};

use brulion_markdown::{
    BlockKind, Link, LinkKind, ParsedNote, Reminder, Task, Value, VaultConfig, frontmatter_get,
    names_from, tasks_ignored,
};
use brulion_text::fold_key;
use brulion_util::paths;
use brulion_util::strings::utf16_cmp;
use jiff::civil::Date;

use crate::canvasglue;
use crate::resolve::{
    From as PlanFrom, NameTable, NoteNames, ResolvePlan, TargetForm, alias_link_keys,
    file_name_key, is_external_target, link_key, note_name_key, path_key,
};
use crate::search::{Document, SearchIndex};
use crate::smallsets::{
    PathCounts, PathRc, PathSet, count_add, count_remove, multi_add, multi_remove,
};
use crate::textutil::{lower, nfc};

/// A vault path in the index's results: shared, cheap to copy (the C++'s implicitly shared
/// `QString`); it derefs to `&str`.
pub type SharedPath = Arc<str>;

/// Quiet time after the last change before the full-text index catches up in the background.
pub const SEARCH_IDLE_MS: u64 = 300;
/// Time one background step may take ([`VaultIndex::search_step`]).
pub const SEARCH_SLICE_MS: u64 = 8;
/// A search job prepares at most this many documents…
pub const SEARCH_JOB_DOCS: usize = 64;
/// …and this many UTF-16 units of notes (at least one note).
pub const SEARCH_JOB_CHARS: usize = 256 * 1024;
/// Documents built after which the full-text index is squeezed.
const BULK_SEARCH_BUILD: usize = 1000;
/// Paths the change log keeps at most (over all its records).
pub const MAX_LOGGED_PATHS: usize = 16384;
/// Changes after which lists nobody read meanwhile are dropped instead of patched.
pub const MAX_UNREAD_PATCHES: usize = 32;

// ---- public result types ------------------------------------------------------------------------

/// A link from another note ([`VaultIndex::backlinks`]).
#[derive(Debug, Clone, PartialEq)]
pub struct Backlink {
    /// The note containing the link.
    pub path: SharedPath,
    pub link: Link,
    /// The innermost block of `path` containing the link (`None`: none — the C++'s -1).
    pub block: Option<usize>,
}

/// A path-based link or block reference of a note with its current resolution.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedLink {
    pub link: Link,
    /// The file it resolves to (for `((id))` the note defining the block); `None`: not (yet).
    pub target: Option<SharedPath>,
}

/// A plain-text mention of a page ([`VaultIndex::unlinked_references`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnlinkedRef {
    pub path: SharedPath,
    /// 0-based line of the mention.
    pub line: usize,
    /// About 120 characters around it ("…" where cut).
    pub excerpt: String,
}

/// A block somewhere in the vault.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct BlockRef {
    pub path: SharedPath,
    /// Index into `ParsedNote::blocks` of the note.
    pub block: usize,
}

/// A block or page carrying a tag that names a page ([`VaultIndex::tag_references`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TagReference {
    pub path: SharedPath,
    /// The tagged block; `None`: the page itself (the C++'s -1).
    pub block: Option<usize>,
    /// The tag key (lower-case, NFC) that names the page.
    pub tag: String,
}

/// A tag with its use ([`VaultIndex::tags`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TagCount {
    /// Lower-case, NFC, without '#'.
    pub tag: String,
    /// Tagged blocks, plus one per note tagged only as a whole.
    pub count: usize,
    /// Notes with the tag, sorted.
    pub paths: Vec<SharedPath>,
    /// The spelling as first written ("Praca" for #Praca).
    pub display: String,
}

/// A task with its place.
#[derive(Debug, Clone, PartialEq)]
pub struct TaskRef {
    pub path: SharedPath,
    pub block: usize,
    pub task: Arc<Task>,
}

/// One `⛔ id` of a task and the tasks carrying that `🆔`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TaskDependency {
    pub id: String,
    /// The tasks with `🆔 id` (the task itself left out); empty: no such id.
    pub tasks: Vec<TaskRef>,
    /// One of them is not done or cancelled: it blocks.
    pub open: bool,
}

/// A task's dependencies both ways (docs/SYNTAX.md §5 "Dependencies").
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TaskDependencies {
    pub depends_on: Vec<TaskDependency>,
    pub dependents: Vec<TaskRef>,
    pub blocked: bool,
    pub missing: bool,
    pub cycle: bool,
}

/// How a `⛔ id` of a task stands now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DependencyState {
    /// Another task carrying the `🆔` is not done or cancelled: it blocks.
    Open,
    /// The tasks carrying it (if any besides the task itself) are all done or cancelled.
    Closed,
    /// No task carries the `🆔`.
    Missing,
}

/// One `⛔ id` of a task in [`TaskDependencyInfo`].
#[derive(Debug, Clone, PartialEq)]
pub struct DependencyLink {
    pub id: String,
    pub state: DependencyState,
    /// The task shown for the id: the first other open task carrying it, else the first other
    /// one; `None` for a missing id. (A task's own id that nothing else carries has no entry.)
    pub task: Option<TaskRef>,
}

/// A task's dependency state as [`VaultIndex::task_dependency_overview`] works it out for the
/// whole list (docs/SYNTAX.md §5 "Dependencies").
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TaskDependencyInfo {
    /// Open, and waiting for a task that is not done or cancelled.
    pub blocked: bool,
    /// How many open tasks wait for this one (0 for a task that is done or has no `🆔`).
    pub blocking: usize,
    /// Open, and waiting for an id no task carries.
    pub missing: bool,
    /// On a cycle through tasks that are not done or cancelled (or waiting for its own `🆔`).
    pub cycle: bool,
    pub depends_on: Vec<DependencyLink>,
}

/// [`TaskDependencyInfo`] of every task of the notebook, found once.
#[derive(Debug, Clone, Default)]
pub struct DependencyOverview {
    /// Every task's note and block, by note path then block (`VaultIndex::tasks`'s order).
    pub(crate) keys: Vec<(SharedPath, usize)>,
    pub(crate) infos: Vec<TaskDependencyInfo>,
    /// The positions (in `infos`) of the tasks [`VaultIndex::tasks`] lists, in its order (a note
    /// whose tasks are ignored is left out of the list, but its tasks still block and are waited
    /// for).
    pub(crate) listed: Vec<usize>,
}

impl DependencyOverview {
    /// The state of each task [`VaultIndex::tasks`] lists, in the same order.
    pub fn listed(&self) -> impl ExactSizeIterator<Item = &TaskDependencyInfo> {
        self.listed.iter().map(|&at| &self.infos[at])
    }

    /// The state of the task of block `block` of `path` (also one the list leaves out).
    pub fn get(&self, path: &str, block: usize) -> Option<&TaskDependencyInfo> {
        self.keys
            .binary_search_by(|(p, b)| utf16_cmp(p, path).then(b.cmp(&block)))
            .ok()
            .map(|at| &self.infos[at])
    }
}

/// A reminder with its place (and the task when the block is one).
#[derive(Debug, Clone, PartialEq)]
pub struct ReminderRef {
    pub path: SharedPath,
    pub block: usize,
    pub reminder: Reminder,
    pub task: Option<Arc<Task>>,
}

/// A daily note.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JournalRef {
    pub date: Date,
    pub path: SharedPath,
}

/// A full-text search result.
#[derive(Debug, Clone, PartialEq)]
pub struct SearchHit {
    pub path: SharedPath,
    pub title: String,
    pub score: f64,
    /// 0-based line of the best match in the body; `None` for e.g. a title-only match.
    pub line: Option<usize>,
    pub excerpt: String,
    /// Query terms matched as typed, not only through typo tolerance.
    pub literal: usize,
}

/// A page for `[[` completion and the quick switcher.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageSuggestion {
    pub path: SharedPath,
    pub title: String,
    /// The alias that matched; empty when the title or path did.
    pub alias: String,
}

/// A `#` completion ([`VaultIndex::suggest_tags`]).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TagSuggestion {
    /// The name to write, without '#'.
    pub tag: String,
    /// Tagged blocks (0 for a page).
    pub count: usize,
    /// A page no tag names yet (else a tag in use).
    pub page: bool,
    /// The page the tag names.
    pub path: Option<SharedPath>,
}

/// A page-property key in use ([`VaultIndex::property_keys`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PropertyKeyInfo {
    pub key: String,
    pub count: usize,
    /// `markdown::propertyTypeName` of its most common type; "" when only empty values were seen.
    pub type_name: String,
}

/// A value of a page property in use ([`VaultIndex::property_values`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PropertyValueCount {
    pub value: String,
    pub count: usize,
}

/// A link target that does not exist (yet).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MissingPage {
    /// The target as first written (fragment stripped, NFC).
    pub name: String,
    /// Notes linking to it, sorted.
    pub sources: Vec<SharedPath>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphNode {
    /// A note's path, "#tag" for a tag, the page name for a missing page.
    pub id: String,
    pub title: String,
    pub degree: usize,
    pub is_tag: bool,
    pub is_missing: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphEdge {
    pub source: String,
    pub target: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GraphData {
    pub nodes: Vec<GraphNode>,
    pub edges: Vec<GraphEdge>,
}

/// A file moved or renamed ([`VaultIndex::plan_relocation`]).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct FileMove {
    pub from: String,
    pub to: String,
}

/// What changed since one of the index's versions ([`VaultIndex::changes_since`]).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct IndexChanges {
    /// False when the log does not reach back to that version: treat every note as changed.
    pub complete: bool,
    /// Notes whose parse or link resolution changed, sorted.
    pub notes: Vec<SharedPath>,
    /// A note or attachment was added, removed or renamed, or aliases changed.
    pub names: bool,
}

/// When a batch resolves the links of the notes it brings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Links {
    /// Each as it comes.
    #[default]
    Now,
    /// Once, when the outermost such batch ends, with every name it brought known.
    AtEnd,
}

// ---- the per-note record ------------------------------------------------------------------------

/// One name of a page for suggestions: its folded title or an alias.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NameCandidate {
    pub folded: String,
    /// The alias as written; empty for the title.
    pub alias: String,
}

/// A note's record (immutable once filed; see the module docs).
#[derive(Debug)]
pub struct Entry {
    pub path: PathRc,
    /// The text the index keeps (a canvas: its cards' text).
    pub content: Arc<str>,
    pub note: Arc<ParsedNote>,
    pub content_key: u64,
    /// Update sequence number (higher = more recently updated).
    pub seq: u64,
    /// Indices into `note.links` of the path-based links, with their link keys ("" for a
    /// same-page link).
    pub link_keys: Vec<(usize, Arc<str>)>,
    /// Indices into `note.links` of the `((id))` references.
    pub refs: Vec<usize>,
    /// Folded title, then aliases.
    pub names: Vec<NameCandidate>,
    /// `foldKey` of the path without `.md`.
    pub folded_path: String,
    lower_content: OnceLock<String>,
    folded_blocks: OnceLock<Vec<String>>,
    folded_content: OnceLock<String>,
    tag_spellings: OnceLock<HashMap<String, String>>,
    page_tags: OnceLock<Vec<String>>,
    task_blocks: OnceLock<Vec<usize>>,
    reminder_blocks: OnceLock<Vec<usize>>,
    name_units: OnceLock<Vec<Vec<u16>>>,
}

impl Entry {
    /// The UTF-16 units of each of `names`, then of `folded_path` (what the suggestions rank:
    /// made once, on first use).
    pub fn name_units(&self) -> &[Vec<u16>] {
        self.name_units.get_or_init(|| {
            self.names
                .iter()
                .map(|n| n.folded.encode_utf16().collect())
                .chain(std::iter::once(self.folded_path.encode_utf16().collect()))
                .collect()
        })
    }

    /// NFC, lower-cased content (the pre-filter of unlinked references).
    pub fn lower_content(&self) -> &str {
        self.lower_content
            .get_or_init(|| lower(&nfc(&self.content)))
    }

    /// `foldKey` of every block's text.
    pub fn folded_block_texts(&self) -> &[String] {
        self.folded_blocks.get_or_init(|| {
            self.note
                .blocks
                .iter()
                .map(|b| fold_key(b.text.as_str()))
                .collect()
        })
    }

    /// `foldKey(title) + "\n" + foldKey(content)`.
    pub fn folded_title_and_content(&self) -> &str {
        self.folded_content.get_or_init(|| {
            let mut s = fold_key(&self.note.title);
            s.push('\n');
            s.push_str(&fold_key(&self.content));
            s
        })
    }

    /// Tag key → its spelling as first written in this note.
    pub fn tag_spellings(&self) -> &HashMap<String, String> {
        self.tag_spellings.get_or_init(|| {
            let mut out: HashMap<String, String> = HashMap::new();
            let note = &self.note;
            let mut add = |written: Vec<String>| {
                for name in written {
                    let mut n = nfc(name.trim()).into_owned();
                    if let Some(rest) = n.strip_prefix('#') {
                        n = rest.to_owned();
                    }
                    while n.ends_with('/') {
                        n.pop();
                    }
                    let key = lower(&n);
                    if !n.is_empty() && note.tags.contains(&key) && !out.contains_key(&key) {
                        out.insert(key, n);
                    }
                }
            };
            let null = Value::Null;
            add(names_from(
                frontmatter_get(&note.frontmatter, &["tags", "tag"]).unwrap_or(&null),
                true,
            ));
            for b in &note.blocks {
                if b.tags.is_empty() {
                    continue;
                }
                add(names_from(b.properties.get("tags").unwrap_or(&null), false));
                add(names_from(b.properties.get("tag").unwrap_or(&null), false));
                add(brulion_markdown::extract_inline(b.raw.as_str(), 0, 0).tags);
            }
            out
        })
    }

    /// The tags the page carries as a whole ([`page_level_tags`]).
    pub fn page_tags(&self) -> &[String] {
        self.page_tags.get_or_init(|| page_level_tags(&self.note))
    }

    /// Blocks with a task, in document order.
    pub fn task_blocks(&self) -> &[usize] {
        self.task_blocks.get_or_init(|| {
            if self.note.tasks.is_empty() {
                return Vec::new();
            }
            (0..self.note.blocks.len())
                .filter(|&i| self.note.blocks[i].task.is_some())
                .collect()
        })
    }

    /// Blocks with reminders, in document order.
    pub fn reminder_blocks(&self) -> &[usize] {
        self.reminder_blocks.get_or_init(|| {
            if self.note.reminders.is_empty() {
                return Vec::new();
            }
            (0..self.note.blocks.len())
                .filter(|&i| !self.note.blocks[i].reminders.is_empty())
                .collect()
        })
    }
}

fn is_block_reference(kind: LinkKind) -> bool {
    kind == LinkKind::BlockRef || kind == LinkKind::BlockEmbed
}

/// A note's record from its text and parse (pure: any thread); `seq` 0.
pub fn make_entry(path: &str, content: Arc<str>, note: ParsedNote) -> Entry {
    make_entry_keyed(path, content, note, None)
}

/// [`make_entry`] with the content key of `content` when the caller has it already.
fn make_entry_keyed(
    path: &str,
    content: Arc<str>,
    note: ParsedNote,
    known_key: Option<u64>,
) -> Entry {
    let mut link_keys = Vec::new();
    let mut refs = Vec::new();
    for (i, l) in note.links.iter().enumerate() {
        if is_block_reference(l.kind) {
            if !l.block_id.is_empty() {
                refs.push(i);
            }
            continue;
        }
        if l.kind == LinkKind::Url
            || (l.kind == LinkKind::Markdown && is_external_target(&l.target))
        {
            continue;
        }
        let key = if l.target.trim().is_empty() {
            String::new()
        } else {
            link_key(&l.target, TargetForm::Parsed)
        };
        link_keys.push((i, Arc::from(key)));
    }
    let mut names = vec![NameCandidate {
        folded: fold_key(&note.title),
        alias: String::new(),
    }];
    for alias in &note.aliases {
        names.push(NameCandidate {
            folded: fold_key(alias),
            alias: alias.clone(),
        });
    }
    Entry {
        path: PathRc::from(path),
        content_key: known_key.unwrap_or_else(|| content_key(&content)),
        content,
        note: Arc::new(note),
        seq: 0,
        link_keys,
        refs,
        names,
        folded_path: fold_key(paths::strip_markdown_extension(path)),
        lower_content: OnceLock::new(),
        folded_blocks: OnceLock::new(),
        folded_content: OnceLock::new(),
        tag_spellings: OnceLock::new(),
        page_tags: OnceLock::new(),
        task_blocks: OnceLock::new(),
        reminder_blocks: OnceLock::new(),
        name_units: OnceLock::new(),
    }
}

pub use crate::indexcache::{content_key, parse_fingerprint};

/// Can `path` be indexed at all: not empty, not ignored, not a sync conflict copy?
pub fn is_indexable(path: &str) -> bool {
    !path.is_empty() && !paths::is_ignored(path) && !paths::is_conflict_copy(path)
}

/// Is the file's text indexed: a Markdown note or a canvas.
pub fn reads_text(path: &str) -> bool {
    paths::is_markdown(path) || canvasglue::is_canvas_path(path)
}

/// The text the index keeps of a file: a note's own, a canvas's cards.
fn indexed_text(path: &str, content: &str) -> String {
    if canvasglue::is_canvas_path(path) {
        canvasglue::index_text_of_file(content).text
    } else {
        content.to_owned()
    }
}

/// [`indexed_text`] and its ParsedNote.
fn parse_indexed(
    path: &str,
    content: &str,
    config: &VaultConfig,
    zone: &TimeZone,
) -> (Arc<str>, ParsedNote) {
    if canvasglue::is_canvas_path(path) {
        let cards = canvasglue::index_text_of_file(content);
        let text: Arc<str> = Arc::from(cards.text);
        let note = canvasglue::index_note(path, &text, &cards.segments, config);
        (text, note)
    } else {
        let text: Arc<str> = Arc::from(content);
        let note = brulion_markdown::parse_note_shared(path, &text, config, zone);
        (text, note)
    }
}

/// The tags a note carries as a whole page: frontmatter `tags`, the leading `tags::` block, and
/// tags found in no ordinary block (keys, lower-case NFC).
pub fn page_level_tags(note: &ParsedNote) -> Vec<String> {
    let mut in_blocks: HashSet<&str> = HashSet::new();
    let mut in_front: HashSet<&str> = HashSet::new();
    for b in &note.blocks {
        for t in &b.tags {
            if b.kind == BlockKind::Frontmatter {
                in_front.insert(t);
            } else {
                in_blocks.insert(t);
            }
        }
    }
    let null = Value::Null;
    let fm: HashSet<String> = names_from(
        frontmatter_get(&note.frontmatter, &["tags", "tag"]).unwrap_or(&null),
        true,
    )
    .into_iter()
    .map(|name| {
        let n = name.trim();
        let n = n.strip_prefix('#').unwrap_or(n);
        lower(&nfc(n))
    })
    .collect();
    note.tags
        .iter()
        .filter(|t| {
            in_front.contains(t.as_str()) || fm.contains(*t) || !in_blocks.contains(t.as_str())
        })
        .cloned()
        .collect()
}

/// A tag key cleaned for resolution: '#', `[[ ]]`, trailing '/' and blanks stripped (NFC).
pub fn tag_name(tag: &str) -> String {
    let mut t = tag.trim();
    if let Some(rest) = t.strip_prefix('#') {
        t = rest;
    }
    if t.starts_with("[[") && t.ends_with("]]") && t.len() >= 4 {
        t = &t[2..t.len() - 2];
    }
    t = t.trim();
    while let Some(rest) = t.strip_suffix('/') {
        t = rest;
    }
    nfc(t.trim()).into_owned()
}

// ---- what filing a note derives from the note alone ----------------------------------------------

/// A folder holding a note and its `path_key`.
pub type FolderKey = (String, String);

/// The folders of `path` with their keys, deepest first.
pub fn note_folder_keys(path: &str) -> Vec<FolderKey> {
    let mut out = Vec::new();
    let mut end = path.len();
    while let Some(slash) = path[..end].rfind('/') {
        if slash == 0 {
            break;
        }
        let folder = &path[..slash];
        out.push((folder.to_owned(), path_key(folder)));
        end = slash;
    }
    out
}

/// What filing a note derives from the note alone (computed with a [`PreparedNote`] on another
/// thread, or here).
#[derive(Debug, Clone, Default)]
pub struct NoteKeys {
    pub names: NoteNames,
    pub folders: Vec<FolderKey>,
    /// The link keys naming the note (relinked when it is new).
    pub name_link_keys: HashSet<String>,
    /// Each of `note.tags` with the blocks carrying it (at least 1), in order.
    pub tag_blocks: Vec<(String, i32)>,
    /// The targets of the entry's path-based links, in the same order.
    pub plans: Vec<ResolvePlan>,
}

fn tag_block_counts(note: &ParsedNote) -> HashMap<&str, i32> {
    let mut out: HashMap<&str, i32> = HashMap::new();
    for b in &note.blocks {
        for t in &b.tags {
            *out.entry(t.as_str()).or_insert(0) += 1;
        }
    }
    out
}

fn insert_alias_keys(keys: &mut HashSet<String>, aliases: &[String]) {
    for a in aliases {
        keys.extend(alias_link_keys(a));
    }
}

/// The link keys that name a note: its file name and its aliases.
fn entry_keys(e: &Entry) -> HashSet<String> {
    let mut keys = HashSet::from([note_name_key(&e.path)]);
    insert_alias_keys(&mut keys, &e.note.aliases);
    keys
}

/// The keys of a note's record (pure: any thread); `complete_plans`: every plan's keys derived now.
pub fn make_note_keys(e: &Entry, complete_plans: bool) -> NoteKeys {
    let mut k = NoteKeys {
        names: NoteNames::of(&e.path, &e.note.aliases),
        folders: note_folder_keys(&e.path),
        name_link_keys: entry_keys(e),
        ..Default::default()
    };
    if !e.note.tags.is_empty() {
        let per_tag = tag_block_counts(&e.note);
        k.tag_blocks = e
            .note
            .tags
            .iter()
            .map(|t| {
                (
                    t.clone(),
                    per_tag.get(t.as_str()).copied().unwrap_or(0).max(1),
                )
            })
            .collect();
    }
    let from = PlanFrom::of(&e.path);
    k.plans = e
        .link_keys
        .iter()
        .map(|(i, _)| {
            let plan = ResolvePlan::with_from(&e.note.links[*i].target, &from, TargetForm::Parsed);
            if complete_plans {
                plan.complete();
            }
            plan
        })
        .collect();
    k
}

/// Journals first (newest first), then other notes by path.
pub fn relevance_cmp(a: &Entry, b: &Entry) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    match (a.note.journal_date, b.note.journal_date) {
        (Some(ja), Some(jb)) if ja != jb => jb.cmp(&ja),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        _ => utf16_cmp(&a.path, &b.path),
    }
}

/// Daily notes newest first, ties by path.
pub fn journal_cmp(a: &JournalRef, b: &JournalRef) -> std::cmp::Ordering {
    b.date
        .cmp(&a.date)
        .then_with(|| utf16_cmp(&a.path, &b.path))
}

/// The tasks of a note as [`VaultIndex::tasks`] lists them (none when its tasks are ignored).
pub fn append_tasks(e: &Entry, out: &mut Vec<TaskRef>) {
    if e.note.tasks.is_empty() || tasks_ignored(&e.note) {
        return;
    }
    for (i, b) in e.note.blocks.iter().enumerate() {
        if let Some(t) = &b.task {
            out.push(TaskRef {
                path: e.path.clone(),
                block: i,
                task: t.clone(),
            });
        }
    }
}

/// The reminders of a note as [`VaultIndex::reminders`] lists them.
pub fn append_reminders(e: &Entry, out: &mut Vec<ReminderRef>) {
    if e.note.reminders.is_empty() {
        return;
    }
    for (i, b) in e.note.blocks.iter().enumerate() {
        for r in &b.reminders {
            out.push(ReminderRef {
                path: e.path.clone(),
                block: i,
                reminder: r.clone(),
                task: b.task.clone(),
            });
        }
    }
}

// ---- prepared notes -----------------------------------------------------------------------------

/// A note prepared away from the index's thread ([`VaultIndex::prepare`]): its text, parse and
/// lookup keys, ready for [`VaultIndex::update_prepared`], which then only looks up and inserts.
#[derive(Debug, Default)]
pub struct PreparedNote {
    entry: Option<Entry>,
    keys: NoteKeys,
    parse_fingerprint: String,
    indexable: bool,
    markdown: bool,
    /// A canvas: the file's text (the entry holds its cards' text).
    source: String,
}

impl PreparedNote {
    pub fn is_valid(&self) -> bool {
        self.entry.is_some()
    }
    pub fn path(&self) -> &str {
        self.entry.as_ref().map_or("", |e| &e.path)
    }
    /// The text the index keeps of the file.
    pub fn text(&self) -> &str {
        self.entry.as_ref().map_or("", |e| &e.content)
    }
    pub fn content_key(&self) -> u64 {
        self.entry.as_ref().map_or(0, |e| e.content_key)
    }
    /// The parsed note (an invalid PreparedNote: none).
    pub fn note(&self) -> Option<&ParsedNote> {
        self.entry.as_ref().map(|e| &*e.note)
    }
}

// ---- the index's private state ------------------------------------------------------------------

/// A path-based link of a note and its resolution.
#[derive(Debug, Clone)]
pub(crate) struct PathLink {
    /// Index into `ParsedNote::links`.
    pub(crate) link: usize,
    /// `link_key` of the target; empty for same-page links.
    pub(crate) key: Arc<str>,
    /// The resolved file.
    pub(crate) target: Option<PathRc>,
}

/// A note filed in the index: its record and its links' resolution.
#[derive(Debug)]
pub(crate) struct Slot {
    pub(crate) entry: Arc<Entry>,
    pub(crate) links: Vec<PathLink>,
    /// The complete plans of the links that resolve to nothing (index into `links`, plan).
    pub(crate) unresolved_plans: Option<Vec<(usize, ResolvePlan)>>,
    /// The plans of `links` while an `AtEnd` batch holds their resolution back.
    deferred_plans: Option<Vec<ResolvePlan>>,
}

/// One change in the log.
#[derive(Debug, Clone, Default)]
struct ChangeRecord {
    version: i64,
    notes: PathSet,
    names: bool,
}

/// How often each derived list was built from scratch (tests: an edit patches them instead).
#[derive(Debug, Clone, Default)]
pub(crate) struct BuildCounts {
    pub(crate) sorted: usize,
    pub(crate) by_relevance: usize,
    pub(crate) paths: usize,
    pub(crate) attachments: usize,
    pub(crate) tags: usize,
    pub(crate) tasks: usize,
    pub(crate) reminders: usize,
    pub(crate) journals: usize,
    pub(crate) missing: usize,
    pub(crate) tag_targets: usize,
    pub(crate) query_notes: usize,
    pub(crate) property_keys: usize,
}

/// The tags that name notes, both ways.
#[derive(Debug, Clone, Default)]
pub(crate) struct TagTargets {
    pub(crate) by_tag: HashMap<String, PathRc>,
    pub(crate) by_page: HashMap<PathRc, Vec<String>>,
}

/// Derived lists, built on first use and then patched with every change (or dropped).
#[derive(Debug, Clone, Default)]
pub(crate) struct IndexCaches {
    pub(crate) sorted: Option<Arc<Vec<Arc<Entry>>>>,
    pub(crate) by_relevance: Option<Arc<Vec<Arc<Entry>>>>,
    pub(crate) paths: Option<Arc<Vec<SharedPath>>>,
    pub(crate) attachments: Option<Arc<Vec<SharedPath>>>,
    pub(crate) tags: Option<Arc<Vec<TagCount>>>,
    pub(crate) tasks: Option<Arc<Vec<TaskRef>>>,
    /// [`VaultIndex::task_dependency_overview`]: dropped by every change of a note.
    pub(crate) dependency_overview: Option<Arc<DependencyOverview>>,
    pub(crate) reminders: Option<Arc<Vec<ReminderRef>>>,
    pub(crate) journals: Option<Arc<Vec<JournalRef>>>,
    pub(crate) missing: Option<Arc<Vec<MissingPage>>>,
    pub(crate) tag_targets: Option<Arc<TagTargets>>,
    pub(crate) query_notes: Option<Arc<Vec<SharedPath>>>,
    pub(crate) property_keys: Option<Arc<Vec<PropertyKeyInfo>>>,
    pub(crate) property_values: HashMap<String, Arc<Vec<PropertyValueCount>>>,
    pub(crate) unread_patches: usize,
}

/// A folder holding notes, counted per spelling.
#[derive(Debug, Clone, Default)]
pub(crate) struct NoteFolder {
    pub(crate) spelled: String,
    pub(crate) notes: i32,
    pub(crate) others: Vec<(String, i32)>,
}

/// The full-text index and its upkeep.
#[derive(Debug, Default)]
pub(crate) struct SearchState {
    pub(crate) index: SearchIndex,
    /// Notes whose document is to be built (or removed).
    pub(crate) dirty: HashSet<PathRc>,
    /// Documents built since the last squeeze.
    built: usize,
    /// The index loader builds it elsewhere.
    pub(crate) elsewhere: bool,
    /// Notes being prepared by a job → the job's ticket.
    in_flight: HashMap<PathRc, u64>,
    tickets: u64,
}

/// The notification state.
#[derive(Debug, Default)]
struct Notify {
    batch_depth: usize,
    defer_depth: usize,
    pending: bool,
}

/// The last `changes_since` answer.
#[derive(Debug, Clone)]
struct ChangesMemo {
    since: i64,
    at: i64,
    changes: IndexChanges,
}

/// A note as it was before a change ([`VaultIndex::take_replaced`]).
#[derive(Debug, Clone)]
pub struct ReplacedNote {
    /// The text the index kept.
    pub content: Arc<str>,
    pub note: Arc<ParsedNote>,
}

static NEXT_SERIAL: AtomicU64 = AtomicU64::new(0);

/// The incremental in-memory index of a vault's notes (see the module docs and `vaultindex.h`).
#[derive(Debug)]
pub struct VaultIndex {
    pub(crate) config: VaultConfig,
    /// The local zone task clocks are measured in (the C++ takes the system's; R7: the host's).
    time_zone: TimeZone,
    fingerprint: String,
    pub(crate) entries: HashMap<PathRc, Slot>,
    pub(crate) attachment_set: HashSet<PathRc>,
    /// A canvas's file text as indexed, by path.
    pub(crate) canvas_sources: HashMap<PathRc, Arc<str>>,
    pub(crate) journal_notes: usize,
    /// Shared with relocation plans (copy-on-write).
    pub(crate) names: Arc<NameTable>,
    pub(crate) sources_by_key: HashMap<Arc<str>, PathSet>,
    pub(crate) incoming: HashMap<PathRc, PathCounts>,
    pub(crate) unresolved: HashMap<Arc<str>, PathCounts>,
    pub(crate) block_owners: HashMap<String, PathSet>,
    pub(crate) block_ref_sources: HashMap<String, PathSet>,
    pub(crate) tag_index: HashMap<String, PathCounts>,
    pub(crate) task_id_owners: HashMap<String, PathSet>,
    pub(crate) task_dependents: HashMap<String, PathSet>,
    pub(crate) note_folders: HashMap<String, NoteFolder>,
    pub(crate) search: RefCell<SearchState>,
    notify: Notify,
    deferred_notes: HashSet<PathRc>,
    deferred_keys: HashSet<String>,
    version: i64,
    seq: u64,
    pub(crate) cache: RefCell<IndexCaches>,
    pub(crate) builds: RefCell<BuildCounts>,
    serial: u64,
    change_log: VecDeque<ChangeRecord>,
    log_start: i64,
    logged_paths: usize,
    pending: ChangeRecord,
    changes_memo: RefCell<Option<ChangesMemo>>,
    search_worker: bool,
    /// The unresolved links of notes detached a moment ago (note_changed() compares them).
    detached_links: HashMap<PathRc, Vec<String>>,
    /// The notes changed since the last [`Self::take_replaced`], as they were before; `None`:
    /// not recorded.
    replaced: Option<BTreeMap<SharedPath, Option<ReplacedNote>>>,
}

impl Default for VaultIndex {
    fn default() -> Self {
        Self::new(VaultConfig::default())
    }
}

/// Changes kept by the log: an older version gives an incomplete [`IndexChanges`].
pub const MAX_LOGGED_CHANGES: usize = 1024;
/// Default number of full-text search hits.
pub const DEFAULT_SEARCH_LIMIT: usize = 50;
/// Most mentions returned by `unlinked_references`.
pub const MAX_UNLINKED_REFERENCES: usize = 200;

impl VaultIndex {
    /// The local zone task clocks are measured in: the host's (UTC until it sets one). A zone
    /// other than the current one parses the notes held again (their clocks across a
    /// daylight-saving change), keeping each note's `seq`; the same zone again is a no-op.
    pub fn set_time_zone(&mut self, zone: TimeZone) {
        if self.time_zone == zone {
            return;
        }
        self.time_zone = zone;
        self.reparse_all();
    }

    /// The zone given by [`Self::set_time_zone`].
    pub fn time_zone(&self) -> &TimeZone {
        &self.time_zone
    }

    pub fn new(config: VaultConfig) -> Self {
        VaultIndex {
            fingerprint: parse_fingerprint(&config),
            config,
            time_zone: TimeZone::UTC,
            entries: HashMap::new(),
            attachment_set: HashSet::new(),
            canvas_sources: HashMap::new(),
            journal_notes: 0,
            names: Arc::new(NameTable::new()),
            sources_by_key: HashMap::new(),
            incoming: HashMap::new(),
            unresolved: HashMap::new(),
            block_owners: HashMap::new(),
            block_ref_sources: HashMap::new(),
            tag_index: HashMap::new(),
            task_id_owners: HashMap::new(),
            task_dependents: HashMap::new(),
            note_folders: HashMap::new(),
            search: RefCell::new(SearchState::default()),
            notify: Notify::default(),
            deferred_notes: HashSet::new(),
            deferred_keys: HashSet::new(),
            version: 0,
            seq: 0,
            cache: RefCell::new(IndexCaches::default()),
            builds: RefCell::new(BuildCounts::default()),
            serial: NEXT_SERIAL.fetch_add(1, AtomicOrdering::Relaxed) + 1,
            change_log: VecDeque::new(),
            log_start: 0,
            logged_paths: 0,
            pending: ChangeRecord::default(),
            changes_memo: RefCell::new(None),
            search_worker: false,
            detached_links: HashMap::new(),
            replaced: None,
        }
    }

    // ---- lookups ------------------------------------------------------------------------------

    pub(crate) fn entry(&self, path: &str) -> Option<&Arc<Entry>> {
        self.entries.get(path).map(|s| &s.entry)
    }

    pub(crate) fn slot(&self, path: &str) -> Option<&Slot> {
        self.entries.get(path)
    }

    /// Smallest path defining block `id`.
    pub(crate) fn block_owner(&self, id: &str) -> Option<PathRc> {
        self.block_owners
            .get(id)
            .and_then(|set| set.min_by(|a, b| utf16_cmp(a, b) == std::cmp::Ordering::Less))
    }

    /// Every note's record, by path (the list is shared: cheap to take).
    pub(crate) fn sorted_entries(&self) -> Arc<Vec<Arc<Entry>>> {
        let mut c = self.cache.borrow_mut();
        c.unread_patches = 0;
        if c.sorted.is_none() {
            self.builds.borrow_mut().sorted += 1;
            let mut list: Vec<Arc<Entry>> =
                self.entries.values().map(|s| s.entry.clone()).collect();
            list.sort_by(|a, b| utf16_cmp(&a.path, &b.path));
            c.sorted = Some(Arc::new(list));
        }
        c.sorted.clone().expect("built above")
    }

    /// Journals first (newest first), then other notes by path.
    pub(crate) fn entries_by_relevance(&self) -> Arc<Vec<Arc<Entry>>> {
        let cached = self.cache.borrow().by_relevance.clone();
        if let Some(list) = cached {
            self.cache.borrow_mut().unread_patches = 0;
            return list;
        }
        let sorted = self.sorted_entries();
        let mut list: Vec<Arc<Entry>> = (*sorted).clone();
        list.sort_by(|a, b| relevance_cmp(a, b));
        let list = Arc::new(list);
        self.builds.borrow_mut().by_relevance += 1;
        let mut c = self.cache.borrow_mut();
        c.unread_patches = 0;
        c.by_relevance = Some(list.clone());
        list
    }

    // ---- maintenance ----------------------------------------------------------------------------

    fn mark_changed(&mut self) {
        self.version += 1;
        self.pending.version = self.version;
        self.logged_paths += self.pending.notes.len();
        self.change_log.push_back(std::mem::take(&mut self.pending));
        while !self.change_log.is_empty()
            && (self.change_log.len() > MAX_LOGGED_CHANGES || self.logged_paths > MAX_LOGGED_PATHS)
        {
            let front = self.change_log.pop_front().expect("not empty");
            self.log_start = front.version;
            self.logged_paths -= front.notes.len();
        }
        self.notify.pending = true;
    }

    fn mark_everything_changed(&mut self) {
        *self.cache.get_mut() = IndexCaches::default();
        self.mark_changed();
        self.change_log.clear();
        self.logged_paths = 0;
        self.log_start = self.version;
    }

    fn names_changed(&mut self) {
        self.pending.names = true;
        let c = self.cache.get_mut();
        c.missing = None;
        c.tag_targets = None;
    }

    /// A note changed (`before` absent: added; `after` absent: removed): logs it and the notes
    /// showing its block ids or waiting on its task ids, and patches or drops the derived lists.
    fn note_changed(&mut self, before: Option<&Arc<Entry>>, after: Option<&Arc<Entry>>) {
        let mut log: Vec<PathRc> = Vec::new();
        for e in [before, after].into_iter().flatten() {
            log.push(e.path.clone());
            let mut log_all = |map: &HashMap<String, PathSet>, key: &str| {
                if let Some(set) = map.get(key) {
                    set.for_each(|s| log.push(s.clone()));
                }
            };
            for id in e.note.block_ids.keys() {
                log_all(&self.block_ref_sources, id);
            }
            for t in &e.note.tasks {
                if !t.id.is_empty() {
                    log_all(&self.task_dependents, &t.id);
                }
                for dep in &t.depends_on {
                    log_all(&self.task_id_owners, dep);
                }
            }
        }
        for p in &log {
            self.pending.notes.insert(p);
        }

        let unresolved_before = before
            .map(|e| self.unresolved_links_of(e))
            .unwrap_or_default();
        let unresolved_after = after
            .map(|e| self.unresolved_links_of(e))
            .unwrap_or_default();
        let c = self.cache.get_mut();
        // The state of every task depends on the others: any change of a note may change it.
        c.dependency_overview = None;
        if c.tags.is_some() && !same_tag_use(before, after) {
            c.tags = None;
        }
        if c.missing.is_some() && unresolved_before != unresolved_after {
            c.missing = None;
        }
        if (c.property_keys.is_some() || !c.property_values.is_empty())
            && !same_page_properties(before, after)
        {
            c.property_keys = None;
            c.property_values.clear();
        }
        if c.sorted.is_none()
            && c.by_relevance.is_none()
            && c.paths.is_none()
            && c.query_notes.is_none()
            && c.journals.is_none()
            && c.tasks.is_none()
            && c.reminders.is_none()
        {
            return;
        }
        c.unread_patches += 1;
        if c.unread_patches > MAX_UNREAD_PATCHES {
            *c = IndexCaches::default();
            return;
        }
        let path_cmp = |a: &Arc<Entry>, b: &Arc<Entry>| utf16_cmp(&a.path, &b.path);
        if let Some(list) = &mut c.sorted {
            replace_sorted(
                Arc::make_mut(list),
                before.cloned(),
                after.cloned(),
                path_cmp,
            );
        }
        if let Some(list) = &mut c.by_relevance {
            replace_sorted(
                Arc::make_mut(list),
                before.cloned(),
                after.cloned(),
                |a, b| relevance_cmp(a, b),
            );
        }
        let same_path = matches!((before, after), (Some(b), Some(a)) if b.path == a.path);
        if let Some(list) = &mut c.paths
            && !same_path
        {
            replace_sorted(
                Arc::make_mut(list),
                before.map(|e| e.path.clone()),
                after.map(|e| e.path.clone()),
                |a, b| utf16_cmp(a, b),
            );
        }
        if let Some(list) = &mut c.query_notes {
            let queries =
                after.is_some_and(|e| crate::query::has_query_blocks(&e.content, &e.note));
            replace_sorted(
                Arc::make_mut(list),
                before.map(|e| e.path.clone()),
                if queries {
                    after.map(|e| e.path.clone())
                } else {
                    None
                },
                |a, b| utf16_cmp(a, b),
            );
        }
        if let Some(list) = &mut c.journals {
            let journal_of = |e: Option<&Arc<Entry>>| {
                e.and_then(|e| {
                    e.note.journal_date.map(|date| JournalRef {
                        date,
                        path: e.path.clone(),
                    })
                })
            };
            replace_sorted(
                Arc::make_mut(list),
                journal_of(before),
                journal_of(after),
                journal_cmp,
            );
        }
        if let Some(list) = &mut c.tasks {
            patch_segment(Arc::make_mut(list), before, after, append_tasks, |r| {
                &r.path
            });
        }
        if let Some(list) = &mut c.reminders {
            patch_segment(Arc::make_mut(list), before, after, append_reminders, |r| {
                &r.path
            });
        }
    }

    /// The unresolved path-based links of a note as `missing_pages` reads them.
    fn unresolved_links_of(&self, e: &Arc<Entry>) -> Vec<String> {
        // (A detached note's links: its slot is gone; read the resolution it had from the
        // record's keys — an entry being replaced is compared through its slot when present.)
        let Some(slot) = self
            .entries
            .get(&e.path)
            .filter(|s| Arc::ptr_eq(&s.entry, e))
        else {
            return self
                .detached_links
                .get(&*e.path)
                .cloned()
                .unwrap_or_default();
        };
        unresolved_of(slot)
    }

    pub(crate) fn add_attachment(&mut self, path: &str) {
        if self.attachment_set.contains(path) {
            return;
        }
        let p = PathRc::from(path);
        self.attachment_set.insert(p.clone());
        Arc::make_mut(&mut self.names).add_attachment(&p);
        self.cache.get_mut().attachments = None;
        self.names_changed();
        self.relink(&HashSet::from([file_name_key(path)]), None, None);
        self.mark_changed();
    }

    fn remove_attachment(&mut self, path: &str) -> bool {
        if !self.attachment_set.remove(path) {
            return false;
        }
        Arc::make_mut(&mut self.names).remove_attachment(path);
        self.cache.get_mut().attachments = None;
        self.names_changed();
        true
    }

    /// Forgets the note or attachment at `path`: the link keys whose resolution in other notes
    /// may change; `None` when the index does not know `path`.
    fn forget(&mut self, path: &str) -> Option<HashSet<String>> {
        if let Some(e) = self.entry(path).cloned() {
            let keys = entry_keys(&e);
            self.record_replacement(&e.path, Some(&e));
            self.canvas_sources.remove(path);
            let gone = self.detach_note(path, true, true);
            self.note_changed(gone.as_ref(), None);
            self.detached_links.remove(path);
            self.names_changed();
            return Some(keys);
        }
        if self.remove_attachment(path) {
            return Some(HashSet::from([file_name_key(path)]));
        }
        None
    }

    fn same_text(&self, e: &Entry, content: &str) -> bool {
        if canvasglue::is_canvas_path(&e.path) {
            return self
                .canvas_sources
                .get(&*e.path)
                .is_some_and(|s| &**s == content);
        }
        &*e.content == content
    }

    /// Parses and (re)indexes a note; returns the link keys whose resolution in other notes may
    /// have changed.
    fn put_note(
        &mut self,
        path: &str,
        content: &str,
        update_search: bool,
        keep_seq: Option<u64>,
    ) -> HashSet<String> {
        if canvasglue::is_canvas_path(path) {
            self.canvas_sources
                .insert(PathRc::from(path), Arc::from(content));
        }
        let (text, note) = parse_indexed(path, content, &self.config, &self.time_zone);
        let e = make_entry(path, text, note);
        let keys = make_note_keys(&e, false);
        self.put_entry(e, keys, update_search, keep_seq)
    }

    fn put_entry(
        &mut self,
        mut e: Entry,
        mut note_keys: NoteKeys,
        update_search: bool,
        keep_seq: Option<u64>,
    ) -> HashSet<String> {
        let path = e.path.clone();
        let prev = self.detach_note(&path, false, false);
        if keep_seq.is_none() {
            self.record_replacement(&path, prev.as_ref());
        }
        e.seq = match keep_seq {
            Some(s) => s,
            None => {
                self.seq += 1;
                self.seq
            }
        };
        let mut keys = if prev.is_some() {
            HashSet::new()
        } else {
            std::mem::take(&mut note_keys.name_link_keys)
        };
        let added = Arc::new(e);
        self.attach_note(added.clone(), note_keys, prev.is_none());
        if update_search {
            self.mark_search(&path);
        }
        if let Some(p) = &prev
            && p.note.aliases != added.note.aliases
        {
            insert_alias_keys(&mut keys, &p.note.aliases);
            insert_alias_keys(&mut keys, &added.note.aliases);
        }
        self.note_changed(prev.as_ref(), Some(&added));
        self.detached_links.remove(&*path);
        if !keys.is_empty() {
            self.names_changed();
        }
        keys
    }

    fn record_replacement(&mut self, path: &PathRc, before: Option<&Arc<Entry>>) {
        if let Some(replaced) = &mut self.replaced {
            replaced.entry(path.clone()).or_insert_with(|| {
                before.map(|e| ReplacedNote {
                    content: e.content.clone(),
                    note: e.note.clone(),
                })
            });
        }
    }

    fn attach_note(&mut self, e: Arc<Entry>, keys: NoteKeys, count_folders: bool) {
        let path = e.path.clone();
        let note = e.note.clone();
        self.journal_notes += usize::from(note.journal_date.is_some());
        Arc::make_mut(&mut self.names).add_note_names(&path, &keys.names);
        if count_folders {
            self.count_note_folders(&keys.folders, 1);
        }
        for &r in &e.refs {
            multi_add(
                &mut self.block_ref_sources,
                note.links[r].block_id.clone(),
                &path,
            );
        }
        for id in note.block_ids.keys() {
            multi_add(&mut self.block_owners, id.clone(), &path);
        }
        for t in &note.tasks {
            if !t.id.is_empty() {
                multi_add(&mut self.task_id_owners, t.id.clone(), &path);
            }
            for dep in &t.depends_on {
                multi_add(&mut self.task_dependents, dep.clone(), &path);
            }
        }
        for (tag, blocks) in &keys.tag_blocks {
            let counts = match self.tag_index.get_mut(tag) {
                Some(c) => c,
                None => {
                    self.cache.get_mut().tag_targets = None; // a tag in use more
                    self.tag_index.entry(tag.clone()).or_default()
                }
            };
            counts.set(&path, *blocks);
        }
        let links: Vec<PathLink> = e
            .link_keys
            .iter()
            .map(|(i, k)| PathLink {
                link: *i,
                key: k.clone(),
                target: None,
            })
            .collect();
        self.entries.insert(
            path.clone(),
            Slot {
                entry: e,
                links,
                unresolved_plans: None,
                deferred_plans: None,
            },
        );
        self.resolve_links(&path, keys.plans);
    }

    pub(crate) fn count_note_folders(&mut self, folders: &[FolderKey], delta: i32) {
        for (folder, key) in folders {
            if delta > 0 {
                let f = self.note_folders.entry(key.clone()).or_default();
                if f.notes == 0 || f.spelled == *folder {
                    if f.notes == 0 {
                        f.spelled = folder.clone();
                    }
                    f.notes += 1;
                } else if let Some(o) = f.others.iter_mut().find(|o| o.0 == *folder) {
                    o.1 += 1;
                } else {
                    f.others.push((folder.clone(), 1));
                }
                continue;
            }
            let Some(f) = self.note_folders.get_mut(key) else {
                continue;
            };
            if f.spelled == *folder {
                f.notes -= 1;
                if f.notes > 0 {
                    continue;
                }
                if f.others.is_empty() {
                    self.note_folders.remove(key);
                    continue;
                }
                // The spelling with the most notes left takes over (the earliest of equals).
                let mut best = 0;
                for (i, o) in f.others.iter().enumerate() {
                    if o.1 > f.others[best].1 {
                        best = i;
                    }
                }
                let (spelled, notes) = f.others.remove(best);
                f.spelled = spelled;
                f.notes = notes;
            } else if let Some(at) = f.others.iter().position(|o| o.0 == *folder) {
                f.others[at].1 -= 1;
                if f.others[at].1 <= 0 {
                    f.others.remove(at);
                }
            }
        }
    }

    /// Removes a note from every map; returns its record.
    fn detach_note(
        &mut self,
        path: &str,
        discard_search: bool,
        count_folders: bool,
    ) -> Option<Arc<Entry>> {
        let slot = self.entries.remove(path)?;
        let e = slot.entry.clone();
        // (The note_changed() that follows compares the links it had.)
        self.detached_links
            .insert(PathRc::from(path), unresolved_of(&slot));
        self.journal_notes -= usize::from(e.note.journal_date.is_some());
        self.unlink_outgoing(&e.path, &slot);
        Arc::make_mut(&mut self.names).remove_note(path, &e.note.aliases);
        if count_folders {
            let folders = note_folder_keys(path);
            self.count_note_folders(&folders, -1);
        }
        for &r in &e.refs {
            multi_remove(
                &mut self.block_ref_sources,
                e.note.links[r].block_id.as_str(),
                path,
            );
        }
        for id in e.note.block_ids.keys() {
            multi_remove(&mut self.block_owners, id.as_str(), path);
        }
        for t in &e.note.tasks {
            if !t.id.is_empty() {
                multi_remove(&mut self.task_id_owners, t.id.as_str(), path);
            }
            for dep in &t.depends_on {
                multi_remove(&mut self.task_dependents, dep.as_str(), path);
            }
        }
        for tag in &e.note.tags {
            if let Some(t) = self.tag_index.get_mut(tag) {
                t.remove(path);
                if t.is_empty() {
                    self.tag_index.remove(tag);
                    self.cache.get_mut().tag_targets = None; // a tag in use less
                }
            }
        }
        if discard_search {
            self.mark_search(path);
        }
        Some(e)
    }

    fn file_link(&mut self, source: &PathRc, link: &PathLink, add: bool) {
        match &link.target {
            Some(target) => {
                if add {
                    count_add(&mut self.incoming, target.clone(), source);
                } else {
                    count_remove(&mut self.incoming, &**target, source);
                }
            }
            None => {
                if link.key.is_empty() {
                    return;
                }
                if add {
                    count_add(&mut self.unresolved, link.key.clone(), source);
                } else {
                    count_remove(&mut self.unresolved, &*link.key, source);
                }
            }
        }
    }

    fn resolve_links(&mut self, path: &PathRc, mut plans: Vec<ResolvePlan>) {
        let keys: Vec<Arc<str>> = self.entries[path]
            .links
            .iter()
            .map(|l| l.key.clone())
            .collect();
        for (i, key) in keys.iter().enumerate() {
            if !key.is_empty() {
                // One string per distinct key.
                let shared = match self.sources_by_key.get_key_value(&**key) {
                    Some((k, _)) => k.clone(),
                    None => key.clone(),
                };
                self.sources_by_key
                    .entry(shared.clone())
                    .or_default()
                    .insert(path);
                self.entries.get_mut(path).expect("filed").links[i].key = shared;
            }
        }
        if self.notify.defer_depth > 0 {
            self.entries.get_mut(path).expect("filed").deferred_plans = Some(plans);
            self.deferred_notes.insert(path.clone());
            return;
        }
        for (i, plan) in plans.iter_mut().enumerate() {
            self.resolve_one_link(path, i, std::mem::take(plan));
        }
    }

    fn resolve_one_link(&mut self, path: &PathRc, i: usize, plan: ResolvePlan) {
        let target = self.names.resolve_plan(&plan);
        let slot = self.entries.get_mut(path).expect("filed");
        slot.links[i].target = target.clone();
        if target.is_none() && !slot.links[i].key.is_empty() {
            plan.complete();
            slot.unresolved_plans
                .get_or_insert_with(Vec::new)
                .push((i, plan));
        }
        let link = slot.links[i].clone();
        self.file_link(path, &link, true);
    }

    /// The end of the outermost `AtEnd` batch: the notes it brought resolve their links, the
    /// others are relinked once for the names it brought.
    fn resolve_deferred(&mut self) {
        let notes = std::mem::take(&mut self.deferred_notes);
        let keys = std::mem::take(&mut self.deferred_keys);
        let mut order: Vec<&PathRc> = notes.iter().collect();
        order.sort_by(|a, b| utf16_cmp(a, b));
        for path in order {
            let Some(slot) = self.entries.get_mut(path) else {
                continue;
            };
            let Some(plans) = slot.deferred_plans.take() else {
                continue;
            };
            for (i, plan) in plans.into_iter().enumerate() {
                self.resolve_one_link(path, i, plan);
            }
        }
        self.relink(&keys, None, Some(&notes));
        if !notes.is_empty() {
            self.cache.get_mut().missing = None;
        }
    }

    fn unlink_outgoing(&mut self, path: &PathRc, slot: &Slot) {
        for l in &slot.links {
            if !l.key.is_empty() {
                multi_remove(&mut self.sources_by_key, &*l.key, path);
            }
            if slot.deferred_plans.is_none() {
                self.file_link(path, l, false);
            }
        }
    }

    /// Re-resolves the links filed under one of `keys` in every note but `skip` (and `skip_also`).
    fn relink(
        &mut self,
        keys: &HashSet<String>,
        skip: Option<&str>,
        skip_also: Option<&HashSet<PathRc>>,
    ) {
        if keys.is_empty() {
            return;
        }
        if self.notify.defer_depth > 0 {
            self.deferred_keys.extend(keys.iter().cloned());
            return;
        }
        let mut sources: Vec<PathRc> = Vec::new();
        let mut seen: HashSet<PathRc> = HashSet::new();
        for k in keys {
            if let Some(set) = self.sources_by_key.get(k.as_str()) {
                set.for_each(|s| {
                    if seen.insert(s.clone()) {
                        sources.push(s.clone());
                    }
                });
            }
        }
        for s in sources {
            if skip.is_some_and(|p| *s == *p) || skip_also.is_some_and(|set| set.contains(&s)) {
                continue;
            }
            let Some(slot) = self.entries.get(&s) else {
                continue;
            };
            let hits: Vec<usize> = (0..slot.links.len())
                .filter(|&i| keys.contains(&*slot.links[i].key))
                .collect();
            for i in hits {
                self.relink_link(&s, i);
            }
        }
    }

    /// Link `i` of the note at `path` resolved again: filed anew when its target changed.
    fn relink_link(&mut self, path: &PathRc, i: usize) {
        let slot = self.entries.get(path).expect("filed");
        let kept_at = slot
            .unresolved_plans
            .as_ref()
            .and_then(|kept| kept.iter().position(|(k, _)| *k == i));
        let next = match kept_at {
            Some(at) => {
                let plan = &slot.unresolved_plans.as_ref().expect("kept")[at].1;
                self.names.resolve_plan(plan)
            }
            None => self.resolve_new_plan(path, i),
        };
        let slot = self.entries.get_mut(path).expect("filed");
        if next.is_some()
            && let Some(at) = kept_at
        {
            let kept = slot.unresolved_plans.as_mut().expect("kept");
            kept.swap_remove(at);
            if kept.is_empty() {
                slot.unresolved_plans = None;
            }
        }
        if next == slot.links[i].target {
            return;
        }
        let old = slot.links[i].clone();
        slot.links[i].target = next;
        let new = slot.links[i].clone();
        self.file_link(path, &old, false);
        self.file_link(path, &new, true);
        self.pending.notes.insert(path);
        self.cache.get_mut().missing = None;
    }

    fn resolve_new_plan(&mut self, path: &PathRc, i: usize) -> Option<PathRc> {
        let slot = &self.entries[path];
        let target = &slot.entry.note.links[slot.links[i].link].target;
        let made = ResolvePlan::new(target, path, TargetForm::Parsed);
        let next = self.names.resolve_plan(&made);
        if next.is_none() {
            made.complete();
            self.entries
                .get_mut(path)
                .expect("filed")
                .unresolved_plans
                .get_or_insert_with(Vec::new)
                .push((i, made));
        }
        next
    }

    // ---- search upkeep ------------------------------------------------------------------------

    fn mark_search(&mut self, path: &str) {
        self.search.get_mut().dirty.insert(PathRc::from(path));
    }

    fn index_search_doc(&self, s: &mut SearchState, path: &PathRc) {
        match self.entry(path) {
            Some(e) => s.index.set_document(
                path,
                SearchIndex::prepare(&e.note.title, &e.note.aliases, &e.content),
                e.content_key,
            ),
            None => s.index.remove(path),
        }
    }

    /// Builds the full-text documents of every changed note now (otherwise [`Self::search_step`]
    /// or the next search does).
    pub fn flush_search(&mut self) {
        self.flush_search_shared();
    }

    /// `flush_search` through a shared reference (a search builds what is missing on the spot).
    pub(crate) fn flush_search_shared(&self) {
        let mut s = self.search.borrow_mut();
        let in_flight: Vec<PathRc> = s.in_flight.drain().map(|(p, _)| p).collect();
        s.dirty.extend(in_flight);
        s.built += s.dirty.len();
        let mut dirty: Vec<PathRc> = s.dirty.drain().collect();
        dirty.sort_by(|a, b| utf16_cmp(a, b));
        for p in &dirty {
            self.index_search_doc(&mut s, p);
        }
        squeeze_after_bulk(&mut s);
    }

    /// Notes whose full-text document is not built yet (or is being prepared by a job).
    pub fn pending_search_documents(&self) -> usize {
        let s = self.search.borrow();
        s.dirty.len() + s.in_flight.keys().filter(|p| !s.dirty.contains(*p)).count()
    }

    /// One background step of the full-text index without a worker: builds documents until
    /// `out_of_time()` says so (at least one). Nothing while it is built elsewhere. Returns true
    /// while documents are left.
    pub fn search_step(&mut self, out_of_time: &mut dyn FnMut() -> bool) -> bool {
        if self.search.get_mut().elsewhere {
            return false;
        }
        let mut s = std::mem::take(self.search.get_mut());
        let mut dirty: Vec<PathRc> = s.dirty.iter().cloned().collect();
        dirty.sort_by(|a, b| utf16_cmp(a, b));
        for p in dirty {
            self.index_search_doc(&mut s, &p);
            s.built += 1;
            s.dirty.remove(&p);
            if out_of_time() {
                break;
            }
        }
        let left = !s.dirty.is_empty();
        if !left {
            squeeze_after_bulk(&mut s);
        }
        *self.search.get_mut() = s;
        left
    }

    /// The full-text index is prepared by jobs on other threads ([`Self::take_search_job`]); off:
    /// a job still out is dropped when it comes back, its notes are built by [`Self::search_step`].
    pub fn set_search_worker(&mut self, on: bool) {
        self.search_worker = on;
        if !on {
            let s = self.search.get_mut();
            let in_flight: Vec<PathRc> = s.in_flight.drain().map(|(p, _)| p).collect();
            s.dirty.extend(in_flight);
        }
    }

    /// The next job for the search worker (one at a time: `None` while one is out, while the
    /// index is built elsewhere, or when nothing is pending). Notes removed since are dropped
    /// from the full-text index right here.
    pub fn take_search_job(&mut self, out_of_time: &mut dyn FnMut() -> bool) -> Option<SearchJob> {
        let mut s = std::mem::take(self.search.get_mut());
        if s.elsewhere || !s.in_flight.is_empty() {
            *self.search.get_mut() = s;
            return None;
        }
        s.tickets += 1;
        let ticket = s.tickets;
        let mut docs = Vec::new();
        let mut chars = 0usize;
        let mut dirty: Vec<PathRc> = s.dirty.iter().cloned().collect();
        dirty.sort_by(|a, b| utf16_cmp(a, b));
        for path in dirty {
            if docs.len() >= SEARCH_JOB_DOCS || chars >= SEARCH_JOB_CHARS {
                break;
            }
            s.dirty.remove(&path);
            let Some(e) = self.entry(&path) else {
                s.index.remove(&path);
                s.built += 1;
                if out_of_time() {
                    break;
                }
                continue;
            };
            docs.push(PreparedSearchDoc {
                path: path.clone(),
                content_key: e.content_key,
                title: e.note.title.clone(),
                aliases: e.note.aliases.clone(),
                content: Some(e.content.clone()),
                document: Document::default(),
            });
            chars += brulion_util::strings::utf16_len(&e.content);
            s.in_flight.insert(path, ticket);
        }
        if docs.is_empty() && s.dirty.is_empty() {
            squeeze_after_bulk(&mut s);
        }
        *self.search.get_mut() = s;
        (!docs.is_empty()).then_some(SearchJob { ticket, docs })
    }

    /// A job's documents are back: those whose note is unchanged since go into the full-text
    /// index.
    pub fn apply_search_job(&mut self, job: SearchJob) {
        let mut s = std::mem::take(self.search.get_mut());
        for doc in job.docs {
            if s.in_flight.get(&doc.path) != Some(&job.ticket) {
                continue; // built meanwhile
            }
            s.in_flight.remove(&doc.path);
            if s.dirty.contains(&doc.path) {
                continue; // changed meanwhile
            }
            match self.entry(&doc.path) {
                Some(e) if e.content_key == doc.content_key => {
                    s.index
                        .set_document(&doc.path, doc.document, doc.content_key);
                    s.built += 1;
                }
                _ => {
                    s.dirty.insert(doc.path.clone());
                }
            }
        }
        if s.in_flight.is_empty() && s.dirty.is_empty() {
            squeeze_after_bulk(&mut s);
        }
        *self.search.get_mut() = s;
    }

    /// A full-text index built away from this thread: kept are the documents whose content key
    /// equals their note's current one; the other notes are rebuilt in the background. Ends
    /// [`Self::set_search_built_elsewhere`].
    pub fn adopt_search(&mut self, mut built: SearchIndex) {
        let ids = built.ids();
        for id in ids {
            let keep = self
                .entry(&id)
                .is_some_and(|e| built.content_key(&id) == e.content_key && e.content_key != 0);
            if !keep {
                built.remove(&id);
            }
        }
        built.squeeze();
        let paths: Vec<PathRc> = self.entries.keys().cloned().collect();
        let s = self.search.get_mut();
        s.elsewhere = false;
        s.index = built;
        s.dirty.clear();
        s.in_flight.clear();
        s.built = 0;
        for p in paths {
            if !s.index.contains(&p) {
                s.dirty.insert(p);
            }
        }
    }

    /// While on, the background full-text work waits (an index loader builds it elsewhere);
    /// searches still build what is missing on the spot.
    pub fn set_search_built_elsewhere(&mut self, on: bool) {
        self.search.get_mut().elsewhere = on;
    }

    // ---- changes --------------------------------------------------------------------------------

    pub fn config(&self) -> &VaultConfig {
        &self.config
    }

    /// Changes the config; notes are parsed again when fields that affect parsing changed.
    pub fn set_config(&mut self, config: VaultConfig) {
        let reparse = parse_fingerprint(&config) != parse_fingerprint(&self.config);
        self.fingerprint = parse_fingerprint(&config);
        self.config = config;
        if reparse {
            self.reparse_all();
        }
    }

    /// Parses every note held again (the config or the zone changed), keeping each one's `seq`.
    fn reparse_all(&mut self) {
        if self.entries.is_empty() {
            return;
        }
        *self.cache.get_mut() = IndexCaches::default();
        let mut all: Vec<PathRc> = self.entries.keys().cloned().collect();
        all.sort_by(|a, b| utf16_cmp(a, b));
        for p in all {
            let e = self.entry(&p).expect("listed").clone();
            let content: Arc<str> = if canvasglue::is_canvas_path(&p) {
                self.canvas_sources
                    .get(&p)
                    .cloned()
                    .unwrap_or_else(|| Arc::from(""))
            } else {
                e.content.clone()
            };
            let keys = self.put_note(&p, &content, false, Some(e.seq));
            self.relink(&keys, Some(&p), None);
        }
        self.mark_everything_changed();
    }

    /// Indexes or re-indexes a file. Unchanged content is a no-op (no version, no notification).
    pub fn update(&mut self, path: &str, content: &str) {
        if !is_indexable(path) {
            return;
        }
        if !reads_text(path) {
            self.add_attachment(path);
            return;
        }
        if self.entry(path).is_some_and(|e| self.same_text(e, content)) {
            return;
        }
        let keys = self.put_note(path, content, true, None);
        self.relink(&keys, Some(path), None);
        self.mark_changed();
    }

    /// Forgets a note or an attachment.
    pub fn remove(&mut self, path: &str) {
        if let Some(keys) = self.forget(path) {
            self.relink(&keys, None, None);
            self.mark_changed();
        }
    }

    /// A file moved: forget `old_path`, index `new_path` with `content` (one change).
    pub fn rename(&mut self, old_path: &str, new_path: &str, content: &str) {
        if old_path == new_path {
            self.update(new_path, content);
            return;
        }
        let mut keys = HashSet::new();
        let mut touched = false;
        if let Some(old) = self.forget(old_path) {
            keys = old;
            touched = true;
        }
        let markdown = reads_text(new_path);
        if is_indexable(new_path) {
            if markdown {
                keys.extend(self.put_note(new_path, content, true, None));
                touched = true;
            } else if !self.attachment_set.contains(new_path) {
                let p = PathRc::from(new_path);
                self.attachment_set.insert(p.clone());
                Arc::make_mut(&mut self.names).add_attachment(&p);
                self.cache.get_mut().attachments = None;
                self.names_changed();
                keys.insert(file_name_key(new_path));
                touched = true;
            }
        }
        self.relink(&keys, if markdown { Some(new_path) } else { None }, None);
        if touched {
            self.mark_changed();
        } else {
            self.pending = ChangeRecord::default();
        }
    }

    /// Forgets everything.
    pub fn clear(&mut self) {
        self.entries.clear();
        self.journal_notes = 0;
        self.attachment_set.clear();
        self.canvas_sources.clear();
        self.names = Arc::new(NameTable::new());
        self.sources_by_key.clear();
        self.incoming.clear();
        self.unresolved.clear();
        self.block_owners.clear();
        self.block_ref_sources.clear();
        self.task_id_owners.clear();
        self.task_dependents.clear();
        self.tag_index.clear();
        self.note_folders.clear();
        let s = self.search.get_mut();
        s.dirty.clear();
        s.in_flight.clear();
        s.index.clear();
        self.mark_everything_changed();
    }

    // ---- loading on other threads ---------------------------------------------------------------

    /// Parses note `path` on any thread: its record and lookup keys.
    pub fn prepare(
        path: &str,
        content: &str,
        config: &VaultConfig,
        zone: &TimeZone,
    ) -> PreparedNote {
        let (text, note) = parse_indexed(path, content, config, zone);
        Self::prepare_parsed_text(path, content, text, note, config, None)
    }

    /// [`Self::prepare`] for a new version of a note the index holds (an editor's save): also what
    /// the merge compares with the version it replaces (the tags as written).
    pub fn prepare_save(
        path: &str,
        content: &str,
        config: &VaultConfig,
        zone: &TimeZone,
    ) -> PreparedNote {
        let out = Self::prepare(path, content, config, zone);
        if let Some(e) = &out.entry
            && !e.note.tags.is_empty()
        {
            let _ = e.tag_spellings();
        }
        out
    }

    /// The same from a ParsedNote parsed elsewhere (the index cache: no parsing).
    pub fn prepare_parsed(
        path: &str,
        content: &str,
        note: ParsedNote,
        config: &VaultConfig,
    ) -> PreparedNote {
        let text: Arc<str> = Arc::from(indexed_text(path, content));
        Self::prepare_parsed_text(path, content, text, note, config, None)
    }

    /// [`Self::prepare_parsed`] for a note taken from the index cache by a loader that holds the
    /// file's text shared and has computed its content key (to compare it with the cache's
    /// record): the entry keeps `content` itself — the blocks decoded from the cache point into
    /// it, so the note's text is held once, not twice — and the key is not computed again (a
    /// second pass over every note's text). `content_key` must be [`content_key`] of `content`.
    pub fn prepare_cached(
        path: &str,
        content: &Arc<str>,
        content_key: u64,
        note: ParsedNote,
        config: &VaultConfig,
    ) -> PreparedNote {
        if canvasglue::is_canvas_path(path) {
            // (The index keeps a canvas's cards, not its file's text.)
            return Self::prepare_parsed(path, content, note, config);
        }
        Self::prepare_parsed_text(
            path,
            content,
            Arc::clone(content),
            note,
            config,
            Some(content_key),
        )
    }

    fn prepare_parsed_text(
        path: &str,
        content: &str,
        text: Arc<str>,
        note: ParsedNote,
        config: &VaultConfig,
        known_key: Option<u64>,
    ) -> PreparedNote {
        let canvas = canvasglue::is_canvas_path(path);
        let entry = make_entry_keyed(path, text, note, known_key);
        let keys = make_note_keys(&entry, true);
        PreparedNote {
            entry: Some(entry),
            keys,
            parse_fingerprint: parse_fingerprint(config),
            indexable: is_indexable(path),
            markdown: reads_text(path),
            source: if canvas {
                content.to_owned()
            } else {
                String::new()
            },
        }
    }

    /// [`Self::update`] with a prepared note: no parsing here — unless it was prepared with another
    /// parse fingerprint. `sequence`: from [`Self::reserve_sequence`]; `None`: the newest.
    pub fn update_prepared(&mut self, prepared: PreparedNote, sequence: Option<u64>) {
        let PreparedNote {
            entry,
            keys,
            parse_fingerprint: fingerprint,
            indexable,
            markdown,
            source,
        } = prepared;
        let Some(entry) = entry else {
            return;
        };
        if !indexable {
            return;
        }
        let path = entry.path.clone();
        if !markdown {
            self.add_attachment(&path);
            return;
        }
        let canvas = canvasglue::is_canvas_path(&path);
        let content: Arc<str> = if canvas {
            Arc::from(source)
        } else {
            entry.content.clone()
        };
        if self
            .entry(&path)
            .is_some_and(|e| self.same_text(e, &content))
        {
            return;
        }
        if canvas {
            self.canvas_sources.insert(path.clone(), content.clone());
        }
        let keys = if fingerprint != self.fingerprint {
            self.put_note(&path, &content, true, sequence)
        } else {
            self.put_entry(entry, keys, true, sequence)
        };
        self.relink(&keys, Some(&path), None);
        self.mark_changed();
    }

    /// Turns on or off the record of what each changed note was before ([`Self::take_replaced`]).
    /// Off (the default) a change costs one comparison more, and nothing is kept.
    pub fn record_replaced(&mut self, on: bool) {
        match (on, self.replaced.is_some()) {
            (true, false) => self.replaced = Some(BTreeMap::new()),
            (false, true) => self.replaced = None,
            _ => {}
        }
    }

    /// Whether the record of [`Self::record_replaced`] is on.
    pub fn records_replaced(&self) -> bool {
        self.replaced.is_some()
    }

    /// The notes changed since the last call, each as it was before its first change since then:
    /// `None` when the index did not hold it. Notes loaded with a reserved sequence
    /// ([`Self::update_prepared`]), parsed again for another config or zone, or forgotten by
    /// [`Self::clear`] are not changes. Empty unless [`Self::record_replaced`] is on.
    pub fn take_replaced(&mut self) -> BTreeMap<SharedPath, Option<ReplacedNote>> {
        match &mut self.replaced {
            Some(replaced) => std::mem::take(replaced),
            None => BTreeMap::new(),
        }
    }

    /// Reserves `count` update sequence numbers for a bulk load; returns the first.
    pub fn reserve_sequence(&mut self, count: usize) -> u64 {
        let base = self.seq + 1;
        self.seq += count as u64;
        base
    }

    /// Groups changes: the notification is held back until the matching [`Self::end_batch`].
    pub fn begin_batch(&mut self, links: Links) {
        self.notify.batch_depth += 1;
        if links == Links::AtEnd {
            self.notify.defer_depth += 1;
        }
    }

    /// Ends a batch; true when it was the outermost and something changed: notify now (the C++
    /// emits `changed()` here).
    pub fn end_batch(&mut self, links: Links) -> bool {
        if self.notify.batch_depth == 0 {
            return false;
        }
        if links == Links::AtEnd && self.notify.defer_depth > 0 {
            self.notify.defer_depth -= 1;
            if self.notify.defer_depth == 0 {
                self.resolve_deferred();
            }
        }
        self.notify.batch_depth -= 1;
        if self.notify.batch_depth == 0 {
            return std::mem::take(&mut self.notify.pending);
        }
        false
    }

    /// The coalesced notification: true (once) when the index changed since the last call and no
    /// batch is open — call it once per event-loop turn.
    pub fn take_changed(&mut self) -> bool {
        if self.notify.batch_depth > 0 {
            return false;
        }
        std::mem::take(&mut self.notify.pending)
    }

    /// Incremented on every change.
    pub fn version(&self) -> i64 {
        self.version
    }

    /// Unique per index in the process.
    pub fn serial(&self) -> u64 {
        self.serial
    }

    /// What changed since `version` (an earlier [`Self::version`] of this index).
    pub fn changes_since(&self, version: i64) -> IndexChanges {
        if let Some(m) = &*self.changes_memo.borrow()
            && m.since == version
            && m.at == self.version
        {
            return m.changes.clone();
        }
        let mut out = IndexChanges::default();
        if version > self.version || version < self.log_start {
            return out;
        }
        out.complete = true;
        let mut notes: HashSet<PathRc> = HashSet::new();
        for rec in self.change_log.iter().rev() {
            if rec.version <= version {
                break;
            }
            rec.notes.for_each(|p| {
                notes.insert(p.clone());
            });
            out.names = out.names || rec.names;
        }
        out.notes = notes.into_iter().collect();
        out.notes.sort_by(|a, b| utf16_cmp(a, b));
        *self.changes_memo.borrow_mut() = Some(ChangesMemo {
            since: version,
            at: self.version,
            changes: out.clone(),
        });
        out
    }

    /// The newest update sequence number handed out.
    pub(crate) fn current_seq(&self) -> u64 {
        self.seq
    }

    /// The parse fingerprint of the config.
    pub fn fingerprint(&self) -> &str {
        &self.fingerprint
    }

    /// The full-text index (the index cache's snapshot reads it).
    pub fn search_index(&self) -> std::cell::Ref<'_, SearchIndex> {
        std::cell::Ref::map(self.search.borrow(), |s| &s.index)
    }

    /// The full-text index is up to date and complete (nothing pending, not built elsewhere).
    pub fn search_complete(&self) -> bool {
        let s = self.search.borrow();
        s.dirty.is_empty() && s.in_flight.is_empty() && !s.elsewhere
    }

    /// The full-text index is built elsewhere ([`Self::set_search_built_elsewhere`]).
    pub fn search_built_elsewhere(&self) -> bool {
        self.search.borrow().elsewhere
    }

    /// A note's record, shared (any thread may read its note and text).
    pub fn shared_entry(&self, path: &str) -> Option<Arc<Entry>> {
        self.entry(path).cloned()
    }
}

fn squeeze_after_bulk(s: &mut SearchState) {
    if s.built > BULK_SEARCH_BUILD {
        s.built = 0;
        s.index.squeeze();
    }
}

fn unresolved_of(slot: &Slot) -> Vec<String> {
    slot.links
        .iter()
        .filter(|l| l.target.is_none() && !l.key.is_empty())
        .map(|l| format!("{}\u{1f}{}", l.key, slot.entry.note.links[l.link].target))
        .collect()
}

fn same_tag_use(a: Option<&Arc<Entry>>, b: Option<&Arc<Entry>>) -> bool {
    let a_tags = a.is_some_and(|e| !e.note.tags.is_empty());
    let b_tags = b.is_some_and(|e| !e.note.tags.is_empty());
    if !a_tags && !b_tags {
        return true;
    }
    let (Some(a), Some(b)) = (a, b) else {
        return false;
    };
    if !a_tags || !b_tags || a.path != b.path || a.note.tags != b.note.tags {
        return false;
    }
    tag_block_counts(&a.note) == tag_block_counts(&b.note) && a.tag_spellings() == b.tag_spellings()
}

fn has_page_properties(e: Option<&Arc<Entry>>) -> bool {
    e.is_some_and(|e| !e.note.frontmatter.is_empty() || !e.note.properties.is_empty())
}

fn same_page_properties(a: Option<&Arc<Entry>>, b: Option<&Arc<Entry>>) -> bool {
    if !has_page_properties(a) && !has_page_properties(b) {
        return true;
    }
    let (Some(a), Some(b)) = (a, b) else {
        return false;
    };
    a.path == b.path
        && a.note.frontmatter == b.note.frontmatter
        && a.note.properties == b.note.properties
}

/// Replaces `old` by `now` in a sorted list (either may be absent; `old` removed when found).
fn replace_sorted<T>(
    list: &mut Vec<T>,
    old: Option<T>,
    now: Option<T>,
    cmp: impl Fn(&T, &T) -> std::cmp::Ordering,
) {
    if let Some(old) = old {
        let at = list.partition_point(|x| cmp(x, &old) == std::cmp::Ordering::Less);
        if at < list.len() && cmp(&old, &list[at]) != std::cmp::Ordering::Less {
            list.remove(at);
        }
    }
    if let Some(now) = now {
        let at = list.partition_point(|x| cmp(x, &now) == std::cmp::Ordering::Less);
        list.insert(at, now);
    }
}

/// Replaces the items of note `before` / `after` in a list ordered by path (then document order)
/// with `after`'s.
fn patch_segment<R>(
    list: &mut Vec<R>,
    before: Option<&Arc<Entry>>,
    after: Option<&Arc<Entry>>,
    append: fn(&Entry, &mut Vec<R>),
    path_of: fn(&R) -> &SharedPath,
) {
    let segment = |list: &Vec<R>, path: &str| {
        let lo = list.partition_point(|r| utf16_cmp(path_of(r), path) == std::cmp::Ordering::Less);
        let hi =
            list.partition_point(|r| utf16_cmp(path_of(r), path) != std::cmp::Ordering::Greater);
        (lo, hi - lo)
    };
    if let Some(b) = before
        && !after.is_some_and(|a| a.path == b.path)
    {
        let (at, count) = segment(list, &b.path);
        list.drain(at..at + count);
    }
    let Some(after) = after else {
        return;
    };
    let mut fresh = Vec::new();
    append(after, &mut fresh);
    let (at, count) = segment(list, &after.path);
    if fresh.is_empty() && count == 0 {
        return;
    }
    list.splice(at..at + count, fresh);
}

/// A note's full-text document prepared by a search job.
#[derive(Debug, Clone)]
pub struct PreparedSearchDoc {
    path: PathRc,
    content_key: u64,
    title: String,
    aliases: Vec<String>,
    /// Shared with the note's record, released once prepared.
    content: Option<Arc<str>>,
    document: Document,
}

/// A job of the search worker: notes to tokenise on any thread ([`SearchJob::run`]), then handed
/// back to [`VaultIndex::apply_search_job`].
#[derive(Debug, Clone)]
pub struct SearchJob {
    ticket: u64,
    docs: Vec<PreparedSearchDoc>,
}

impl SearchJob {
    /// Tokenises the documents (pure: any thread).
    pub fn run(&mut self) {
        for doc in &mut self.docs {
            if let Some(content) = doc.content.take() {
                doc.document = SearchIndex::prepare(&doc.title, &doc.aliases, &content);
            }
        }
    }

    /// The notes of the job.
    pub fn paths(&self) -> Vec<SharedPath> {
        self.docs.iter().map(|d| d.path.clone()).collect()
    }
}
