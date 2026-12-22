//! Replacing text in the whole notebook, with a preview (`replace.h`, docs/UI.md "Find and
//! replace").
//!
//! A plan lists what would change, file by file, and holds no offsets to be trusted later:
//! applying reads each file again, refuses one whose bytes differ from what was planned
//! ([`ReplaceStatus::Changed`]) and finds the hits again in the same text — hits are named by
//! their number in the file, so a file with thousands of them costs little memory and the preview
//! can stop early ([`ReplaceFile::hits`]). The write is a compare-and-swap through the vault with
//! the History reason "replace" (always kept, also right after another snapshot): line endings, a
//! BOM and every byte outside the hits stay, and an editor showing the file takes the change in
//! like any other (reload, three-way merge).
//!
//! Only notes ([`is_replaceable_note`], and not a drawing by its content): never `.trash/` or
//! ignored paths (`Vault::files` leaves them out), hidden files, conflict copies, drawings
//! (`*.excalidraw.md`, a note whose frontmatter has the plugin's key; SVGs are no notes), files
//! that are not valid UTF-8 (writing them back would change their other bytes) or over
//! [`REPLACE_MAX_FILE_BYTES`].
//!
//! Positions in a hit are bytes of the planned text (R5); the context's length stays in UTF-16
//! units, as the C++ counts it.

use std::collections::HashSet;
use std::ops::Range;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use brulion_drawing::excalidrawmd::looks_like_excalidraw_markdown;
use brulion_text::{FindOptions, find_matches, is_inside_link, replace_matches};
use brulion_util::paths;
use brulion_util::unicode::is_mark;
use brulion_vault::{ChangeSource, DetachedRead, Vault, VaultPath, WriteOutcome};

use crate::pool::{Waker, WorkerPool};

/// A larger file is left out, as the vault's scans leave out what they will not keep in History.
pub const REPLACE_MAX_FILE_BYTES: usize = 16 * 1024 * 1024;

const CONTEXT_BEFORE: usize = 40;
const CONTEXT_AFTER: usize = 70;

/// One occurrence shown in a preview.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ReplaceHit {
    /// Its number in the file (0-based): what [`ReplaceChoice::excluded`] names.
    pub index: usize,
    /// 0-based line of the file.
    pub line: usize,
    /// Bytes, in the text as planned.
    pub start: usize,
    pub length: usize,
    /// The line before the match, cut to a short context ("…" when cut).
    pub before: String,
    /// The text matched, as written.
    pub matched: String,
    /// The line after the match, cut likewise.
    pub after: String,
    /// `is_inside_link`: the link will change.
    pub in_link: bool,
}

/// A note with hits.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ReplaceFile {
    pub path: VaultPath,
    /// Of the file's bytes when planned.
    pub hash: String,
    /// Every hit of the file.
    pub hit_count: usize,
    /// The first ones, at most the preview's limits.
    pub hits: Vec<ReplaceHit>,
}

/// How much of a plan is kept with its context.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReplaceLimits {
    /// Hits of one file with their context.
    pub preview_per_file: usize,
    /// Hits of the plan with their context; the rest are only counted.
    pub preview_total: usize,
}

impl Default for ReplaceLimits {
    fn default() -> Self {
        Self {
            preview_per_file: 50,
            preview_total: 2000,
        }
    }
}

/// What a replace would do.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ReplacePlan {
    pub query: String,
    pub options: FindOptions,
    /// Sorted by path.
    pub files: Vec<ReplaceFile>,
    pub notes_scanned: usize,
    pub total_hits: usize,
    /// Hits with their context (the rest only counted).
    pub preview_hits: usize,
    /// Notes left out: not valid UTF-8, too large, unreadable.
    pub skipped: Vec<VaultPath>,
}

/// A note the replace may touch by its path alone: Markdown, not hidden, no conflict copy, no
/// `*.excalidraw.md`.
pub fn is_replaceable_note(path: &str) -> bool {
    if !paths::is_markdown(path) || brulion_qt::ends_with_ignoring_case(path, ".excalidraw.md") {
        return false;
    }
    if path.starts_with('.') || path.contains("/.") {
        return false;
    }
    !paths::is_conflict_copy(path)
}

/// Does a cut at byte `at` fall where a context must not end: before a combining mark (one
/// UTF-16 unit; a mark above U+FFFF is two units, the first of them no mark)?
fn mark_at(text: &str, at: usize) -> bool {
    text[at..]
        .chars()
        .next()
        .is_some_and(|c| c.len_utf16() == 1 && is_mark(c))
}

/// The cut of `at` backwards until it is not before a mark (a surrogate pair is whole in UTF-8).
fn snap_back(text: &str, mut at: usize) -> usize {
    while at > 0 && at < text.len() && mark_at(text, at) {
        at = text[..at].char_indices().next_back().map_or(0, |(i, _)| i);
    }
    at
}

/// Is the text `text[from..to]` longer than `units` UTF-16 units?
fn longer_than(slice: &str, units: usize) -> bool {
    let mut n = 0;
    for c in slice.chars() {
        n += c.len_utf16();
        if n > units {
            return true;
        }
    }
    false
}

/// `hit`'s match and its line around it: up to [`CONTEXT_BEFORE`] units before, [`CONTEXT_AFTER`]
/// after.
fn fill_context(hit: &mut ReplaceHit, text: &str, line_start: usize, line_end: usize) {
    hit.matched = text[hit.start..hit.start + hit.length].to_owned();
    let match_end = hit.start + hit.length;
    let mut from = line_start;
    if longer_than(&text[line_start..hit.start], CONTEXT_BEFORE) {
        // CONTEXT_BEFORE units back from the match (a character cut in half is kept whole).
        let mut units = 0;
        let mut cut = hit.start;
        for (i, c) in text[..hit.start].char_indices().rev() {
            if units >= CONTEXT_BEFORE {
                break;
            }
            units += c.len_utf16();
            cut = i;
        }
        from = snap_back(text, cut);
    }
    hit.before = text[from..hit.start].to_owned();
    if from > line_start {
        hit.before.insert(0, '…');
    }
    let mut to = line_end;
    if longer_than(&text[match_end..line_end], CONTEXT_AFTER) {
        // CONTEXT_AFTER units on (a character cut in half is dropped).
        let mut units = 0;
        let mut cut = match_end;
        for (i, c) in text[match_end..].char_indices() {
            if units + c.len_utf16() > CONTEXT_AFTER {
                break;
            }
            units += c.len_utf16();
            cut = match_end + i + c.len_utf8();
        }
        to = snap_back(text, cut);
    }
    hit.after = text[match_end..to].to_owned();
    if to < line_end {
        hit.after.push('…');
    }
}

fn line_end_from(text: &str, from: usize) -> usize {
    text.as_bytes()[from..]
        .iter()
        .position(|&c| c == b'\n' || c == b'\r')
        .map_or(text.len(), |i| from + i)
}

/// A drawing of Obsidian's plugin; else the bytes as Brulion can write them back: UTF-8 (a BOM
/// is the vault's), a size it keeps in History.
fn kind_of(read: &DetachedRead) -> ReadKind {
    if !read.ok {
        return ReadKind::Unusable;
    }
    let head = &read.bytes[..read.bytes.len().min(4096)];
    if looks_like_excalidraw_markdown(head) {
        return ReadKind::Drawing;
    }
    if read.bytes.len() <= REPLACE_MAX_FILE_BYTES && std::str::from_utf8(&read.bytes).is_ok() {
        ReadKind::Note
    } else {
        ReadKind::Unusable
    }
}

/// The text of a file as read when it is a note the replace may write ([`ReadKind::Note`]); its
/// bytes' hash (`DetachedRead::hash`) is what [`rewrite_note`] takes as `planned`.
pub fn replaceable_text(read: &DetachedRead) -> Option<&str> {
    (kind_of(read) == ReadKind::Note).then_some(&*read.text)
}

/// The hits of `text` with their contexts, the first `preview_hits` of them (pure).
pub fn plan_file(
    path: &str,
    text: &str,
    query: &str,
    options: FindOptions,
    preview_hits: usize,
) -> ReplaceFile {
    let ranges = find_matches(text, query, options, None);
    let mut file = ReplaceFile {
        path: path.to_owned(),
        hit_count: ranges.len(),
        ..ReplaceFile::default()
    };
    let shown = ranges.len().min(preview_hits);
    file.hits.reserve(shown);
    let bytes = text.as_bytes();
    let mut line = 0;
    let mut line_start = 0;
    // The text before it is counted: each byte is looked at once, not once per hit.
    let mut at = 0;
    for (i, range) in ranges.iter().take(shown).enumerate() {
        // Forward to the match's line (queries have no line breaks: it stays on one).
        while at < range.start {
            let c = bytes[at];
            if c == b'\n' || (c == b'\r' && bytes.get(at + 1) != Some(&b'\n')) {
                line += 1;
                line_start = at + 1;
            }
            at += 1;
        }
        let mut hit = ReplaceHit {
            index: i,
            line,
            start: range.start,
            length: range.end - range.start,
            ..ReplaceHit::default()
        };
        let line_end = line_end_from(text, range.end);
        fill_context(&mut hit, text, line_start, line_end);
        hit.in_link = is_inside_link(text, range.clone());
        file.hits.push(hit);
    }
    file
}

/// What a file turned out to be when read: a note the replace may write; a drawing by its content
/// (no note at all); unreadable, not valid UTF-8 or too large (told as [`ReplacePlan::skipped`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadKind {
    Note,
    Drawing,
    Unusable,
}

/// [`plan_file`] for the file as read (`Vault::read_detached`): no hits unless it is a note.
pub fn plan_detached_read(
    read: &DetachedRead,
    query: &str,
    options: FindOptions,
    preview_hits: usize,
) -> (ReplaceFile, ReadKind) {
    let found = kind_of(read);
    if found != ReadKind::Note {
        return (
            ReplaceFile {
                path: read.path.clone(),
                ..ReplaceFile::default()
            },
            found,
        );
    }
    let mut file = plan_file(&read.path, &read.text, query, options, preview_hits);
    file.hash = read.hash.clone();
    (file, found)
}

/// The plan of the whole notebook at once. The app goes through [`ReplaceScan`].
pub fn plan_replace(
    vault: &Vault,
    query: &str,
    options: FindOptions,
    limits: ReplaceLimits,
) -> ReplacePlan {
    let mut scan = ReplaceScan::new(vault, WorkerPool::default(), query, options, limits, None);
    while scan.step(&mut || false) != ScanStep::Done {}
    scan.plan().clone()
}

/// What to replace in one file: its hits except `excluded`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ReplaceChoice {
    pub path: VaultPath,
    pub excluded: HashSet<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ReplaceStatus {
    Written,
    /// The file is not what was planned (edited, synced, deleted meanwhile): left alone.
    Changed,
    /// Could not be read or written.
    #[default]
    Failed,
}

/// The result for one file; `before` and `after` are what [`undo_replaced_file`] needs.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ReplacedFile {
    pub path: VaultPath,
    pub status: ReplaceStatus,
    pub replaced: usize,
    pub before: String,
    pub after: String,
}

/// Runs `f` with the vault's History reason "replace": its snapshots of this write are kept
/// whatever came just before.
fn with_history_reason<T>(vault: &mut Vault, f: impl FnOnce(&mut Vault) -> T) -> T {
    let previous = vault.history_reason().to_owned();
    vault.set_history_reason("replace");
    let out = f(vault);
    vault.set_history_reason(&previous);
    out
}

/// One note rewritten by `change`, which gives how many places of its text it changed and the new
/// text: read from the disk, refused ([`ReplaceStatus::Changed`]) when `planned` names other bytes
/// than it holds ([`ReplaceFile::hash`]; `None`: whatever it holds now) or when it changes before
/// the write, written with the History reason "replace". What is no note the replace may write
/// (not UTF-8, too large, unreadable) is [`ReplaceStatus::Failed`]. Nothing changed, or the same
/// text, writes nothing (Written, replaced 0).
pub fn rewrite_note(
    vault: &mut Vault,
    path: &str,
    planned: Option<&str>,
    source: ChangeSource,
    change: impl FnOnce(&str) -> (usize, String),
) -> ReplacedFile {
    let mut out = ReplacedFile {
        path: path.to_owned(),
        ..ReplacedFile::default()
    };
    let absolute = vault.absolute_path(path);
    let fs = vault.fs();
    let read = Vault::read_detached(fs.as_ref(), path, &absolute);
    if !read.ok || planned.is_some_and(|hash| read.hash != hash) {
        // Unreadable but there: failed; gone or not the bytes planned: changed.
        let there = fs.metadata(&absolute).is_some_and(|m| m.exists());
        out.status = if !read.ok && there {
            ReplaceStatus::Failed
        } else {
            ReplaceStatus::Changed
        };
        return out;
    }
    if kind_of(&read) != ReadKind::Note {
        out.status = ReplaceStatus::Failed;
        return out;
    }
    let (replaced, after) = change(&read.text);
    out.status = ReplaceStatus::Written;
    // The same text: nothing written, nothing to undo.
    if replaced == 0 || *after == *read.text {
        return out;
    }
    out.replaced = replaced;
    out.before = read.text.to_string();
    out.after = after;
    let written = with_history_reason(vault, |v| {
        v.write_text_if_unchanged(path, &out.after, &out.before, source)
    });
    if written != WriteOutcome::Written {
        out.status = if written == WriteOutcome::Changed {
            ReplaceStatus::Changed
        } else {
            ReplaceStatus::Failed
        };
        out.replaced = 0;
    }
    out
}

/// One file of a plan (see the module's comment): nothing written unless its bytes are the
/// planned ones. An excluded hit stays as it is; nothing left to replace, or the same text,
/// writes nothing (Written, replaced 0).
pub fn apply_to_file(
    vault: &mut Vault,
    file: &ReplaceFile,
    plan: &ReplacePlan,
    replacement: &str,
    excluded: &HashSet<usize>,
    source: ChangeSource,
) -> ReplacedFile {
    rewrite_note(vault, &file.path, Some(&file.hash), source, |text| {
        let ranges = find_matches(text, &plan.query, plan.options, None);
        let chosen: Vec<Range<usize>> = ranges
            .into_iter()
            .enumerate()
            .filter(|(i, _)| !excluded.contains(i))
            .map(|(_, r)| r)
            .collect();
        let after = replace_matches(text, &chosen, replacement);
        (chosen.len(), after)
    })
}

/// [`apply_to_file`] for each file of `choices` that the plan has.
pub fn apply_replace(
    vault: &mut Vault,
    plan: &ReplacePlan,
    replacement: &str,
    choices: &[ReplaceChoice],
    source: ChangeSource,
) -> Vec<ReplacedFile> {
    let mut out = Vec::with_capacity(choices.len());
    for choice in choices {
        if let Some(file) = plan.files.iter().find(|f| f.path == choice.path) {
            out.push(apply_to_file(
                vault,
                file,
                plan,
                replacement,
                &choice.excluded,
                source,
            ));
        }
    }
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UndoReplaceStatus {
    Restored,
    /// The file no longer holds what the replace wrote: left alone.
    Changed,
    Failed,
}

/// Put back what [`apply_to_file`] replaced — only while the file still holds what it wrote.
pub fn undo_replaced_file(
    vault: &mut Vault,
    file: &ReplacedFile,
    source: ChangeSource,
) -> UndoReplaceStatus {
    // On the disk, not the vault's listing: write_text_if_unchanged would create a deleted file.
    let absolute = vault.absolute_path(&file.path);
    if !vault.fs().metadata(&absolute).is_some_and(|m| m.is_file()) {
        return UndoReplaceStatus::Changed;
    }
    let written = with_history_reason(vault, |v| {
        v.write_text_if_unchanged(&file.path, &file.before, &file.after, source)
    });
    match written {
        WriteOutcome::Written => UndoReplaceStatus::Restored,
        WriteOutcome::Changed => UndoReplaceStatus::Changed,
        WriteOutcome::Failed => UndoReplaceStatus::Failed,
    }
}

// ---- ReplaceScan -----------------------------------------------------------------------------------

struct ScanJob {
    path: VaultPath,
    absolute: String,
}

struct ScanResult {
    job: usize,
    file: ReplaceFile,
    kind: ReadKind,
}

#[derive(Default)]
struct ScanQueue {
    results: Vec<ScanResult>,
    /// The owner's wake-up: gone with the scan.
    waker: Option<Waker>,
    notified: bool,
}

/// Shared with the workers, who may outlive the scan by the note they are reading.
struct ScanShared {
    jobs: Vec<ScanJob>,
    query: String,
    options: FindOptions,
    preview_per_file: usize,
    fs: Arc<dyn brulion_vault::VaultFs>,
    next: AtomicUsize,
    cancelled: AtomicBool,
    queue: Mutex<ScanQueue>,
}

impl ScanShared {
    fn run(&self, job: usize) -> ScanResult {
        let item = &self.jobs[job];
        let read = Vault::read_detached(self.fs.as_ref(), &item.path, &item.absolute);
        let (file, kind) =
            plan_detached_read(&read, &self.query, self.options, self.preview_per_file);
        ScanResult { job, file, kind }
    }

    fn queue(&self) -> std::sync::MutexGuard<'_, ScanQueue> {
        self.queue.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl std::fmt::Debug for ScanShared {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ScanShared")
            .field("jobs", &self.jobs.len())
            .finish()
    }
}

/// What [`ReplaceScan::step`] says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScanStep {
    /// Every note looked through.
    Done,
    /// More to do now.
    More,
    /// Nothing ready yet: the waker follows.
    Waiting,
}

/// Builds a plan without stalling its thread: reads the notes and looks through them on the
/// pool's threads, merges the results on the owner's thread ([`Self::step`]). Inline without
/// threads (WebAssembly): a slice of the notes per step. The vault is touched on the owner's
/// thread only, when starting.
#[derive(Debug)]
pub struct ReplaceScan {
    pool: WorkerPool,
    limits: ReplaceLimits,
    shared: Arc<ScanShared>,
    plan: ReplacePlan,
    /// The job of each plan file: results arrive in any order.
    file_jobs: Vec<usize>,
    merged: Vec<VaultPath>,
    done: usize,
}

impl ReplaceScan {
    /// `waker`: told on a pool thread when results are ready for [`Self::step`] (once per
    /// empty → non-empty).
    pub fn new(
        vault: &Vault,
        pool: WorkerPool,
        query: &str,
        options: FindOptions,
        limits: ReplaceLimits,
        waker: Option<Waker>,
    ) -> Self {
        let jobs: Vec<ScanJob> = vault
            .markdown_files()
            .into_iter()
            .filter(|n| is_replaceable_note(&n.path))
            .map(|n| ScanJob {
                absolute: vault.absolute_path(&n.path),
                path: n.path,
            })
            .collect();
        let shared = Arc::new(ScanShared {
            jobs,
            query: query.to_owned(),
            options,
            preview_per_file: limits.preview_per_file,
            fs: vault.fs(),
            next: AtomicUsize::new(0),
            cancelled: AtomicBool::new(false),
            queue: Mutex::new(ScanQueue {
                waker,
                ..ScanQueue::default()
            }),
        });
        let scan = Self {
            plan: ReplacePlan {
                query: query.to_owned(),
                options,
                ..ReplacePlan::default()
            },
            pool,
            limits,
            shared,
            file_jobs: Vec::new(),
            merged: Vec::new(),
            done: 0,
        };
        if scan.pool.is_inline() || scan.shared.jobs.is_empty() {
            return scan;
        }
        let workers = scan.pool.threads.min(scan.shared.jobs.len());
        for _ in 0..workers {
            let shared = scan.shared.clone();
            scan.pool.run(Box::new(move || {
                while !shared.cancelled.load(Ordering::SeqCst) {
                    let job = shared.next.fetch_add(1, Ordering::SeqCst);
                    if job >= shared.jobs.len() {
                        return;
                    }
                    let result = shared.run(job);
                    let waker = {
                        let mut queue = shared.queue();
                        queue.results.push(result);
                        if queue.waker.is_some() && !queue.notified {
                            queue.notified = true;
                            queue.waker.clone()
                        } else {
                            None
                        }
                    };
                    if let Some(waker) = waker {
                        waker();
                    }
                }
            }));
        }
        scan
    }

    fn merge(&mut self, result: ScanResult) {
        self.done += 1;
        self.plan.notes_scanned += 1;
        if result.kind == ReadKind::Unusable {
            self.plan.skipped.push(result.file.path.clone());
        }
        if result.kind != ReadKind::Note || result.file.hit_count == 0 {
            return;
        }
        let mut file = result.file;
        self.plan.total_hits += file.hit_count;
        let room = self
            .limits
            .preview_total
            .saturating_sub(self.plan.preview_hits);
        file.hits.truncate(room);
        self.plan.preview_hits += file.hits.len();
        let row = self.file_jobs.partition_point(|&j| j < result.job);
        self.file_jobs.insert(row, result.job);
        self.merged.push(file.path.clone());
        self.plan.files.insert(row, file);
    }

    /// Merge what is ready until `out_of_time()` says so (inline: also read and search, at least
    /// one note).
    pub fn step(&mut self, out_of_time: &mut dyn FnMut() -> bool) -> ScanStep {
        if self.pool.is_inline() {
            while self.shared.next.load(Ordering::SeqCst) < self.shared.jobs.len() {
                let job = self.shared.next.fetch_add(1, Ordering::SeqCst);
                let result = self.shared.run(job);
                self.merge(result);
                if out_of_time() {
                    break;
                }
            }
            return if self.is_done() {
                ScanStep::Done
            } else {
                ScanStep::More
            };
        }
        let ready = {
            let mut queue = self.shared.queue();
            queue.notified = false;
            std::mem::take(&mut queue.results)
        };
        for result in ready {
            self.merge(result);
        }
        if self.is_done() {
            ScanStep::Done
        } else {
            ScanStep::Waiting
        }
    }

    pub fn is_done(&self) -> bool {
        self.done >= self.shared.jobs.len()
    }

    /// Notes looked through and merged.
    pub fn done(&self) -> usize {
        self.done
    }

    /// Notes to look through.
    pub fn total(&self) -> usize {
        self.shared.jobs.len()
    }

    /// The plan so far.
    pub fn plan(&self) -> &ReplacePlan {
        &self.plan
    }

    /// The files merged since the last call (their rows of the plan: `plan().files` holds them).
    pub fn take_merged(&mut self) -> Vec<VaultPath> {
        std::mem::take(&mut self.merged)
    }
}

impl Drop for ReplaceScan {
    /// Cancels: the workers stop after their current note (never waits for them).
    fn drop(&mut self) {
        self.shared.cancelled.store(true, Ordering::SeqCst);
        self.shared.queue().waker = None;
    }
}
