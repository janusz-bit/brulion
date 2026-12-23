//! The tasks of one CalDAV calendar reconciled with the task lines of the notes (docs/SYNTAX.md
//! §5 "Tasks synced with CalDAV"): what changed on each side since the last sync, field by field
//! ([`TaskFields`]), decides what is written where. The notes are written here (`BlockDocument`
//! edits, compare-and-swap writes), the server's writes are handed back as [`RemoteOp`]s for the
//! run to send (`tasksync_p.h`, `tasksync.cpp`).

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;

use brulion_index::VaultIndex;
use brulion_io::ical::{self, parse_date_time};
use brulion_markdown::blockdocument::BlockDocument;
use brulion_markdown::parse::parse_note;
use brulion_markdown::tokens::block_id_at_end;
use brulion_markdown::{ParsedNote, TaskStatus};
use brulion_notebook::dialect_config;
use brulion_qt::left;
use brulion_qurl::Url;
use brulion_util::paths;
use brulion_util::unicode::{is_letter_or_number, is_space};
use brulion_vault::types::ChangeSource;
use brulion_vault::{Vault, WriteOutcome};
use jiff::Timestamp;
use jiff::civil::Time;
use jiff::tz::TimeZone;

use crate::store::{CalendarEntry, CalendarState, ConflictPolicy, Resource, TrackedTask};
use crate::taskmap::{
    FIELD_PARENT, TaskFields, TodoContext, apply_fields_to_body, block_id_for_uid, changed_fields,
    fields_from_block, fields_from_todo, first_todo, new_task_block_id, new_task_body, new_todo,
    patch_todo, uid_for_block_id, with_fields,
};
use crate::util::compare_ignoring_case;
use crate::zones::ZoneTable;

/// What kind of write a [`RemoteOp`] asks the server for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RemoteOpKind {
    #[default]
    Put,
    Create,
    Delete,
}

/// A write to the server the reconciliation asks for.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RemoteOp {
    pub kind: RemoteOpKind,
    pub uid: String,
    pub path: String,
    pub if_match: String,
    pub data: Vec<u8>,
    /// The line's fields once the server has it (the new local base).
    pub local: TaskFields,
    pub block_id: String,
    pub note: String,
}

/// What one reconciliation did to the notes.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TaskReport {
    /// Lines written from the server's changes (new or changed).
    pub downloaded: i32,
    /// Lines removed (their task deleted on the server).
    pub deleted_local: i32,
    /// Changed on both sides, merged field by field.
    pub merged: i32,
    /// Summaries of tasks changed in the same field on both sides.
    pub conflicts: Vec<String>,
    /// Summaries of tasks kept although the other side deleted them.
    pub restored: Vec<String>,
    pub changed_notes: Vec<String>,
    /// Technical.
    pub errors: Vec<String>,
    pub needs_confirmation: bool,
    /// Summaries held back by the guard.
    pub pending_deletions: Vec<String>,
}

/// Inputs to one [`TaskReconciler`] run.
pub struct TaskSyncInput {
    pub entry: CalendarEntry,
    pub policy: ConflictPolicy,
    pub vault: Option<Rc<RefCell<Vault>>>,
    pub index: Option<Rc<RefCell<VaultIndex>>>,
    pub zone: Option<TimeZone>,
    pub now: Timestamp,
    pub confirm_deletions: bool,
    /// Block ids other calendars track (their lines are not this calendar's new tasks).
    pub claimed_ids: HashSet<String>,
}

impl std::fmt::Debug for TaskSyncInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TaskSyncInput")
            .field("entry", &self.entry)
            .field("policy", &self.policy)
            .field("now", &self.now)
            .field("confirm_deletions", &self.confirm_deletions)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NoteEditKind {
    SetFields,
    MoveId,
    AssignId,
    InsertAfter,
    InsertUnder,
    Append,
    Remove,
    MoveUnder,
}

#[derive(Debug, Clone)]
struct NoteEdit {
    kind: NoteEditKind,
    /// The block (`SetFields`, `Remove`, `MoveId`: the done line), the anchor (`InsertAfter`,
    /// `InsertUnder`).
    block_id: String,
    /// `MoveId`: the new occurrence's first line; `AssignId`: the block's first line.
    line: Option<usize>,
    mask: u32,
    fields: TaskFields,
    /// Inserts.
    body: String,
    /// `MoveId`, `AssignId`; `MoveUnder`: the new parent ("" the top level).
    new_id: String,
}

impl NoteEdit {
    fn new(kind: NoteEditKind) -> Self {
        Self {
            kind,
            block_id: String::new(),
            line: None,
            mask: 0,
            fields: TaskFields::default(),
            body: String::new(),
            new_id: String::new(),
        }
    }
}

#[derive(Debug, Default)]
struct NoteInfo {
    path: String,
    exists: bool,
    original: String,
    parsed: ParsedNote,
    edits: Vec<NoteEdit>,
    failed: bool,
    after: ParsedNote,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Located {
    note_idx: usize,
    block: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PendingKind {
    Track,
    Drop,
}

/// Per UID: what to record once the notes are written (or not).
struct Pending {
    kind: PendingKind,
    uid: String,
    block_id: String,
    note: String,
    path: String,
    /// The new remote base (no remote write follows).
    remote: Option<TaskFields>,
    /// A `RemoteOp` sets the bases.
    remote_write: bool,
}

struct RemoteTodo {
    path: String,
    etag: String,
    data: Vec<u8>,
    fields: TaskFields,
}

fn find_block(note: &ParsedNote, id: &str) -> Option<usize> {
    note.block_ids.get(id).copied()
}

fn file_name_for(uid: &str) -> String {
    let mut out = String::new();
    for c in uid.chars() {
        if is_letter_or_number(c) || c == '-' || c == '_' || c == '.' {
            out.push(c);
        } else {
            out.push('-');
        }
    }
    if out.is_empty() {
        out = "task".to_owned();
    }
    format!("{}.ics", left(&out, 120))
}

fn is_open(s: TaskStatus) -> bool {
    matches!(
        s,
        TaskStatus::Todo | TaskStatus::Doing | TaskStatus::Deferred
    )
}

/// The top-level block block `i` is nested in (itself for a top-level block).
fn top_level_of(doc: &BlockDocument, mut i: usize) -> usize {
    while i > 0 && doc.at(i).depth > 0 {
        i -= 1;
    }
    i
}

/// The block of uid `block` with its subtree moved to be the last child of the block of uid
/// `parent` — 0: to the top level, right after the top-level block it is nested in. Its lines
/// keep their text; indentation and markers follow the new place.
fn move_subtree(doc: &mut BlockDocument, block: u64, parent: u64) {
    let Some(i) = doc.index_of_uid(block) else {
        return;
    };
    if parent == 0 && doc.at(i).depth == 0 {
        return; // (gone; already at the top level)
    }
    let anchor = if parent != 0 {
        parent
    } else {
        doc.at(top_level_of(doc, i)).uid
    };
    let Some(range) = doc.subtree_range(i) else {
        return;
    };
    let base_depth = doc.at(i).depth;
    let rows: Vec<(String, usize)> = (range.first..=range.last())
        .map(|k| (doc.at(k).body.clone(), doc.at(k).depth - base_depth))
        .collect();
    doc.remove(i, true);
    let Some(p) = doc.index_of_uid(anchor) else {
        return;
    };
    let Some(p_range) = doc.subtree_range(p) else {
        return;
    };
    let mut at = Some(p_range.last());
    let depth = if parent != 0 { doc.at(p).depth + 1 } else { 0 };
    for (body, below) in rows {
        at = doc.insert_after(at, &body, depth + below, true).focus;
    }
}

fn move_subtrees(
    doc: &mut BlockDocument,
    edits: &[NoteEdit],
    uid_of: impl Fn(&BlockDocument, &str) -> u64,
) {
    for e in edits {
        if e.kind == NoteEditKind::MoveUnder {
            let block = uid_of(doc, &e.block_id);
            let parent = if e.new_id.is_empty() {
                0
            } else {
                uid_of(doc, &e.new_id)
            };
            move_subtree(doc, block, parent);
        }
    }
}

/// One reconciliation. [`TaskReconciler::run`] reads and writes the notes and fills `state.tasks`
/// for everything settled here; the [`RemoteOp`]s follow — [`TaskReconciler::remote_done`] records
/// each one's outcome.
pub struct TaskReconciler {
    input: TaskSyncInput,
    notes: Vec<NoteInfo>,
    note_index: HashMap<String, usize>,
    ops: Vec<RemoteOp>,
    report: TaskReport,
    /// Block id -> uid, of this calendar's tracked tasks.
    uid_of_block: HashMap<String, String>,
}

impl std::fmt::Debug for TaskReconciler {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TaskReconciler")
            .field("ops", &self.ops.len())
            .field("report", &self.report)
            .finish_non_exhaustive()
    }
}

impl TaskReconciler {
    pub fn new(input: TaskSyncInput) -> Self {
        Self {
            input,
            notes: Vec::new(),
            note_index: HashMap::new(),
            ops: Vec::new(),
            report: TaskReport::default(),
            uid_of_block: HashMap::new(),
        }
    }

    pub fn remote_ops(&self) -> Vec<RemoteOp> {
        self.ops.clone()
    }

    pub fn report(&self) -> &TaskReport {
        &self.report
    }

    fn zone_or_system(&self) -> TimeZone {
        self.input.zone.clone().unwrap_or_else(TimeZone::system)
    }

    fn todo_context(&self) -> TodoContext {
        let tz = self.zone_or_system();
        TodoContext::new(
            self.input.now.to_zoned_datetime(tz),
            self.input.zone.clone(),
        )
    }

    fn default_reminder_time(&self) -> Time {
        self.input
            .vault
            .as_ref()
            .map_or(Time::constant(9, 0, 0, 0), |v| {
                v.borrow().config().default_reminder_time
            })
    }

    fn note(&mut self, path: &str) -> Option<usize> {
        if path.is_empty() {
            return None;
        }
        let vault = self.input.vault.as_ref()?;
        if let Some(&idx) = self.note_index.get(path) {
            return Some(idx);
        }
        let tz = self.zone_or_system();
        let (original, exists, parsed) = {
            let mut v = vault.borrow_mut();
            let (original, exists) = if v.exists(path) {
                match v.read_text(path) {
                    Some(text) => (text, true),
                    None => (String::new(), false),
                }
            } else {
                (String::new(), false)
            };
            let dialect = dialect_config(v.config());
            let parsed = parse_note(path, &original, &dialect, &tz);
            (original, exists, parsed)
        };
        let idx = self.notes.len();
        self.notes.push(NoteInfo {
            path: path.to_owned(),
            exists,
            original,
            parsed,
            edits: Vec::new(),
            failed: false,
            after: ParsedNote::default(),
        });
        self.note_index.insert(path.to_owned(), idx);
        Some(idx)
    }

    fn locate(&mut self, task: &TrackedTask) -> Option<Located> {
        let mut candidates = vec![task.note.clone()];
        if let Some(index) = &self.input.index
            && let Some(block_ref) = index.borrow().block_by_id(&task.block_id)
        {
            candidates.push(block_ref.path.to_string());
        }
        candidates.push(self.input.entry.task_page.clone());
        for path in candidates {
            let Some(idx) = self.note(&path) else {
                continue;
            };
            if !self.notes[idx].exists {
                continue;
            }
            if let Some(b) = find_block(&self.notes[idx].parsed, &task.block_id)
                && self.notes[idx].parsed.blocks[b].task.is_some()
            {
                return Some(Located {
                    note_idx: idx,
                    block: b,
                });
            }
        }
        None
    }

    fn parent_uid_of(&self, parsed: &ParsedNote, block: usize) -> String {
        let Some(parent) = parsed.blocks[block].parent else {
            return String::new();
        };
        let p = &parsed.blocks[parent];
        if p.task.is_none() || p.id.is_empty() {
            return String::new();
        }
        self.uid_of_block.get(&p.id).cloned().unwrap_or_default()
    }

    fn fields_of(&self, note_idx: usize, block: usize, default_time: Time) -> TaskFields {
        let parsed = &self.notes[note_idx].parsed;
        let mut f = fields_from_block(&parsed.blocks[block], default_time);
        f.parent_uid = self.parent_uid_of(parsed, block);
        f
    }

    fn nesting_edit(
        &self,
        line: Located,
        block_id: &str,
        parent_uid: &str,
        local_of: &HashMap<String, Located>,
    ) -> Option<NoteEdit> {
        let mut mv = NoteEdit::new(NoteEditKind::MoveUnder);
        mv.block_id = block_id.to_owned();
        if parent_uid.is_empty() {
            return Some(mv);
        }
        // Only under a line of the same note, and never under its own subtask.
        let parent_loc = *local_of.get(parent_uid)?;
        if parent_loc.note_idx != line.note_idx {
            return None;
        }
        let blocks = &self.notes[line.note_idx].parsed.blocks;
        let mut cur = Some(parent_loc.block);
        while let Some(b) = cur {
            if b == line.block {
                return None;
            }
            cur = blocks[b].parent;
        }
        mv.new_id = blocks[parent_loc.block].id.clone();
        Some(mv)
    }

    fn follow_server_nesting(
        &mut self,
        line: Located,
        block_id: &str,
        parent_uid: &str,
        local_of: &HashMap<String, Located>,
        target: &mut TaskFields,
    ) {
        if target.parent_uid == parent_uid {
            return;
        }
        if let Some(mv) = self.nesting_edit(line, block_id, parent_uid, local_of) {
            self.notes[line.note_idx].edits.push(mv);
            target.parent_uid = parent_uid.to_owned();
        }
    }

    fn remote_time(&self, ics: &[u8]) -> Option<Timestamp> {
        let mut warnings = Vec::new();
        let roots = ical::parse(ics, &mut warnings);
        let todo = first_todo(&roots)?;
        for name in ["LAST-MODIFIED", "DTSTAMP"] {
            if let Some(p) = todo.property(name)
                && let Some(v) = parse_date_time(p)
                && let Some(t) = v.time
            {
                let tz = if v.utc {
                    TimeZone::UTC
                } else {
                    self.zone_or_system()
                };
                if let Ok(z) = v.date.to_datetime(t).to_zoned_datetime(tz) {
                    return Some(z.timestamp());
                }
            }
        }
        None
    }

    fn local_time(&self, path: &str) -> Option<Timestamp> {
        let vault = self.input.vault.as_ref()?;
        let st = vault.borrow_mut().stat(path)?;
        Timestamp::from_millisecond(st.mtime).ok()
    }

    /// Reconcile `state` with the vault's notes and collect the [`RemoteOp`]s to send.
    pub fn run(&mut self, state: &mut CalendarState) {
        if self.input.vault.is_none() {
            return;
        }
        let default_time = self.default_reminder_time();
        let tz = self.zone_or_system();
        let mut remote: BTreeMap<String, RemoteTodo> = BTreeMap::new();
        for (path, res) in &state.resources {
            if res.kind != "VTODO" || res.uid.is_empty() || remote.contains_key(&res.uid) {
                continue;
            }
            let mut warnings = Vec::new();
            let roots = ical::parse(&res.data, &mut warnings);
            let Some(todo) = first_todo(&roots) else {
                continue;
            };
            let mut zones = ZoneTable::new();
            for root in &roots {
                zones.add_calendar(root);
            }
            let fields = fields_from_todo(todo, &zones, &tz, default_time);
            remote.insert(
                res.uid.clone(),
                RemoteTodo {
                    path: path.clone(),
                    etag: res.etag.clone(),
                    data: res.data.clone(),
                    fields,
                },
            );
        }
        for (uid, t) in &state.tasks {
            self.uid_of_block.insert(t.block_id.clone(), uid.clone());
        }

        let calendar_path = {
            let mut p = Url::new(&self.input.entry.url).path_decoded();
            if !p.ends_with('/') {
                p.push('/');
            }
            p
        };
        let task_page_path = self.input.entry.task_page.clone();
        let page = self.note(&task_page_path);
        let mut pending: Vec<Pending> = Vec::new();
        let ctx = self.todo_context();

        // ---- where the tracked tasks are -------------------------------------------------------
        let mut local_of: HashMap<String, Located> = HashMap::new();
        let mut taken_lines: HashSet<String> = HashSet::new();
        let tracked_snapshot: Vec<(String, TrackedTask)> = state
            .tasks
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        for (uid, task) in &tracked_snapshot {
            let Some(loc) = self.locate(task) else {
                continue;
            };
            // A recurring task completed in Brulion: its next occurrence was written above it
            // (SYNTAX §5). The series lives on in that new line: the id moves there, the done
            // line stays as the note's record (not synced).
            let moved_recurring = {
                let blocks = &self.notes[loc.note_idx].parsed.blocks;
                let b = &blocks[loc.block];
                if let Some(bt) = &b.task
                    && bt.status == TaskStatus::Done
                    && !bt.recurrence.is_empty()
                    && loc.block > 0
                {
                    let prev_idx = loc.block - 1;
                    let prev = &blocks[prev_idx];
                    if prev.parent == b.parent
                        && prev.id.is_empty()
                        && prev.end_line < b.line
                        && prev
                            .task
                            .as_ref()
                            .is_some_and(|pt| is_open(pt.status) && pt.recurrence == bt.recurrence)
                    {
                        Some((prev_idx, prev.line))
                    } else {
                        None
                    }
                } else {
                    None
                }
            };
            if let Some((prev_idx, prev_line)) = moved_recurring {
                let mut mv = NoteEdit::new(NoteEditKind::MoveId);
                mv.block_id = task.block_id.clone();
                mv.line = Some(prev_line);
                mv.new_id = task.block_id.clone();
                self.notes[loc.note_idx].edits.push(mv);
                taken_lines.insert(format!("{}#{prev_line}", self.notes[loc.note_idx].path));
                local_of.insert(
                    uid.clone(),
                    Located {
                        note_idx: loc.note_idx,
                        block: prev_idx,
                    },
                );
                continue;
            }
            local_of.insert(uid.clone(), loc);
        }

        // ---- lines of the page not tracked yet -------------------------------------------------
        let mut paired: BTreeMap<String, Located> = BTreeMap::new();
        let mut new_local: Vec<usize> = Vec::new();
        if let Some(page_idx) = page
            && self.notes[page_idx].exists
        {
            let page_info = &self.notes[page_idx];
            for (i, b) in page_info.parsed.blocks.iter().enumerate() {
                let Some(t) = &b.task else {
                    continue;
                };
                if taken_lines.contains(&format!("{}#{}", page_info.path, b.line)) {
                    continue;
                }
                if !b.id.is_empty()
                    && (self.uid_of_block.contains_key(&b.id)
                        || self.input.claimed_ids.contains(&b.id))
                {
                    continue;
                }
                if !b.id.is_empty() {
                    let found = remote.keys().find(|r_uid| {
                        !state.tasks.contains_key(*r_uid)
                            && !paired.contains_key(*r_uid)
                            && block_id_for_uid(r_uid) == b.id
                    });
                    if let Some(r_uid) = found {
                        paired.insert(
                            r_uid.clone(),
                            Located {
                                note_idx: page_idx,
                                block: i,
                            },
                        );
                        continue;
                    }
                }
                if is_open(t.status) {
                    new_local.push(i);
                }
            }
        }
        // Lines elsewhere carrying the id of a server task this device does not track yet.
        if let Some(index) = self.input.index.clone() {
            let remote_uids: Vec<String> = remote.keys().cloned().collect();
            for r_uid in remote_uids {
                if state.tasks.contains_key(&r_uid) || paired.contains_key(&r_uid) {
                    continue;
                }
                let id = block_id_for_uid(&r_uid);
                let found_path = index.borrow().block_by_id(&id).map(|r| r.path.to_string());
                if let Some(path) = found_path
                    && let Some(note_idx) = self.note(&path)
                    && let Some(b) = find_block(&self.notes[note_idx].parsed, &id)
                    && self.notes[note_idx].parsed.blocks[b].task.is_some()
                {
                    paired.insert(r_uid, Located { note_idx, block: b });
                }
            }
        }

        // ---- the mass-deletion guard -----------------------------------------------------------
        let mut local_removals = 0i32;
        let mut remote_deletes = 0i32;
        let mut deletion_names: Vec<String> = Vec::new();
        for (uid, task) in &state.tasks {
            let has_remote = remote.contains_key(uid);
            let has_local = local_of.contains_key(uid);
            if has_remote && !has_local && changed_fields(&task.remote, &remote[uid].fields) == 0 {
                remote_deletes += 1;
                deletion_names.push(task.remote.summary.clone());
            } else if !has_remote
                && let Some(&loc) = local_of.get(uid)
                && changed_fields(
                    &task.local,
                    &self.fields_of(loc.note_idx, loc.block, default_time),
                ) == 0
            {
                local_removals += 1;
                deletion_names.push(task.local.summary.clone());
            }
        }
        let tracked = state.tasks.len() as i32;
        let hold_deletions =
            !self.input.confirm_deletions && (local_removals + remote_deletes) > 5.max(tracked / 2);
        if hold_deletions {
            self.report.needs_confirmation = true;
            deletion_names.sort_by(|a, b| compare_ignoring_case(a, b));
            self.report.pending_deletions = deletion_names;
        }

        // ---- tracked tasks ---------------------------------------------------------------------
        let set_fields = |notes: &mut [NoteInfo],
                          note_idx: usize,
                          block_id: &str,
                          mask: u32,
                          fields: TaskFields| {
            let mut e = NoteEdit::new(NoteEditKind::SetFields);
            e.block_id = block_id.to_owned();
            e.mask = mask;
            e.fields = fields;
            notes[note_idx].edits.push(e);
        };
        let tracked_uids: Vec<String> = state.tasks.keys().cloned().collect();
        for uid in tracked_uids {
            let base = state.tasks[&uid].clone();
            let has_remote = remote.contains_key(&uid);
            let local_entry = local_of.get(&uid).copied();
            if has_remote && let Some(loc) = local_entry {
                let r = &remote[&uid];
                let local_fields = self.fields_of(loc.note_idx, loc.block, default_time);
                let rc = changed_fields(&base.remote, &r.fields);
                let lc = changed_fields(&base.local, &local_fields);
                let note_path = self.notes[loc.note_idx].path.clone();
                let moved = note_path != base.note;
                if rc == 0 && lc == 0 {
                    if moved || !self.notes[loc.note_idx].edits.is_empty() {
                        pending.push(Pending {
                            kind: PendingKind::Track,
                            uid,
                            block_id: base.block_id,
                            note: note_path,
                            path: r.path.clone(),
                            remote: Some(r.fields.clone()),
                            remote_write: false,
                        });
                    }
                    continue;
                }
                let differ = changed_fields(&local_fields, &r.fields);
                // The nesting is decided here only: a line moved under another task (or out) is
                // sent, the server's own change of RELATED-TO is not applied to the notes, and
                // where both moved it the line's place wins.
                let conflict = lc & rc & differ & !FIELD_PARENT;
                let mut target = with_fields(&local_fields, &r.fields, rc & !lc);
                target.parent_uid = local_fields.parent_uid.clone();
                if (rc & !lc & FIELD_PARENT) != 0 {
                    self.follow_server_nesting(
                        loc,
                        &base.block_id,
                        &r.fields.parent_uid,
                        &local_of,
                        &mut target,
                    );
                }
                let mut keep_both = false;
                if conflict != 0 {
                    let summary = if local_fields.summary.is_empty() {
                        r.fields.summary.clone()
                    } else {
                        local_fields.summary.clone()
                    };
                    if self.input.policy == ConflictPolicy::KeepBoth {
                        keep_both = true;
                    } else {
                        let rt = self.remote_time(&r.data);
                        let lt = self.local_time(&note_path);
                        if let Some(rt) = rt
                            && lt.is_none_or(|lt| rt > lt)
                        {
                            target = with_fields(&target, &r.fields, conflict);
                        }
                    }
                    self.report.conflicts.push(summary);
                } else if lc != 0 && rc != 0 {
                    self.report.merged += 1;
                }
                let pull = changed_fields(&local_fields, &target) & !FIELD_PARENT;
                if pull != 0 {
                    set_fields(
                        &mut self.notes,
                        loc.note_idx,
                        &base.block_id,
                        pull,
                        target.clone(),
                    );
                    self.report.downloaded += 1;
                }
                let parent_mask = if (lc & FIELD_PARENT) != 0 {
                    0
                } else {
                    FIELD_PARENT
                };
                let push = changed_fields(&r.fields, &target) & !parent_mask;
                if push != 0 {
                    let data = patch_todo(&r.data, &target, push, &ctx);
                    if !data.is_empty() {
                        self.ops.push(RemoteOp {
                            kind: RemoteOpKind::Put,
                            uid: uid.clone(),
                            path: r.path.clone(),
                            if_match: r.etag.clone(),
                            data,
                            block_id: base.block_id.clone(),
                            note: note_path.clone(),
                            local: target,
                        });
                    }
                }
                pending.push(Pending {
                    kind: PendingKind::Track,
                    uid,
                    block_id: base.block_id.clone(),
                    note: note_path.clone(),
                    path: r.path.clone(),
                    remote: (push == 0).then(|| r.fields.clone()),
                    remote_write: push != 0,
                });
                if keep_both {
                    // The server's version as a task of its own, right after the line.
                    let id = new_task_block_id();
                    let mut copy = r.fields.clone();
                    copy.parent_uid.clear();
                    let mut insert = NoteEdit::new(NoteEditKind::InsertAfter);
                    insert.block_id = base.block_id.clone();
                    insert.body = new_task_body(&copy, &id);
                    self.notes[loc.note_idx].edits.push(insert);
                    let copy_uid = uid_for_block_id(&id);
                    let data = new_todo(&copy_uid, &copy, &ctx);
                    self.ops.push(RemoteOp {
                        kind: RemoteOpKind::Create,
                        path: format!("{calendar_path}{}", file_name_for(&copy_uid)),
                        uid: copy_uid,
                        if_match: String::new(),
                        data,
                        block_id: id,
                        note: note_path,
                        local: copy,
                    });
                }
            } else if has_remote {
                let r = &remote[&uid];
                if changed_fields(&base.remote, &r.fields) != 0 {
                    // Changed on the server after the line was deleted here: the change wins, the
                    // line comes back.
                    let Some(page_idx) = page else {
                        continue;
                    };
                    let mut fields = r.fields.clone();
                    fields.parent_uid.clear();
                    let mut add = NoteEdit::new(NoteEditKind::Append);
                    add.body = new_task_body(&fields, &base.block_id);
                    self.notes[page_idx].edits.push(add);
                    pending.push(Pending {
                        kind: PendingKind::Track,
                        uid,
                        block_id: base.block_id,
                        note: self.notes[page_idx].path.clone(),
                        path: r.path.clone(),
                        remote: Some(r.fields.clone()),
                        remote_write: false,
                    });
                    self.report.restored.push(r.fields.summary.clone());
                    self.report.downloaded += 1;
                } else if !hold_deletions {
                    self.ops.push(RemoteOp {
                        kind: RemoteOpKind::Delete,
                        uid,
                        path: r.path.clone(),
                        if_match: r.etag.clone(),
                        block_id: base.block_id,
                        ..RemoteOp::default()
                    });
                }
            } else if let Some(loc) = local_entry {
                let local_fields = self.fields_of(loc.note_idx, loc.block, default_time);
                let note_path = self.notes[loc.note_idx].path.clone();
                if changed_fields(&base.local, &local_fields) != 0 {
                    // Changed here after it was deleted on the server: written there again.
                    let path = if base.path.is_empty() {
                        format!("{calendar_path}{}", file_name_for(&uid))
                    } else {
                        base.path.clone()
                    };
                    let data = new_todo(&uid, &local_fields, &ctx);
                    self.report.restored.push(local_fields.summary.clone());
                    self.ops.push(RemoteOp {
                        kind: RemoteOpKind::Create,
                        uid: uid.clone(),
                        path: path.clone(),
                        if_match: String::new(),
                        data,
                        block_id: base.block_id.clone(),
                        note: note_path.clone(),
                        local: local_fields,
                    });
                    pending.push(Pending {
                        kind: PendingKind::Track,
                        uid,
                        block_id: base.block_id,
                        note: note_path,
                        path,
                        remote: None,
                        remote_write: true,
                    });
                } else if !hold_deletions {
                    let mut remove = NoteEdit::new(NoteEditKind::Remove);
                    remove.block_id = base.block_id.clone();
                    self.notes[loc.note_idx].edits.push(remove);
                    pending.push(Pending {
                        kind: PendingKind::Drop,
                        uid,
                        block_id: base.block_id,
                        note: note_path,
                        path: String::new(),
                        remote: None,
                        remote_write: false,
                    });
                    self.report.deleted_local += 1;
                }
            } else {
                state.tasks.remove(&uid); // gone on both sides
            }
        }

        // ---- lines paired with server tasks this device had not tracked ------------------------
        for (uid, &loc) in &paired {
            let r = &remote[uid];
            let local_fields = self.fields_of(loc.note_idx, loc.block, default_time);
            let id = self.notes[loc.note_idx].parsed.blocks[loc.block].id.clone();
            let note_path = self.notes[loc.note_idx].path.clone();
            let differ = changed_fields(&local_fields, &r.fields) & !FIELD_PARENT;
            let mut remote_wins = true;
            if differ != 0 {
                let rt = self.remote_time(&r.data);
                let lt = self.local_time(&note_path);
                remote_wins = match (rt, lt) {
                    (_, None) => true,
                    (Some(rt), Some(lt)) => rt >= lt,
                    (None, Some(_)) => false,
                };
            }
            if differ != 0 && remote_wins {
                set_fields(&mut self.notes, loc.note_idx, &id, differ, r.fields.clone());
                self.report.downloaded += 1;
                pending.push(Pending {
                    kind: PendingKind::Track,
                    uid: uid.clone(),
                    block_id: id.clone(),
                    note: note_path,
                    path: r.path.clone(),
                    remote: Some(r.fields.clone()),
                    remote_write: false,
                });
            } else if differ != 0 {
                let data = patch_todo(&r.data, &local_fields, differ, &ctx);
                if !data.is_empty() {
                    self.ops.push(RemoteOp {
                        kind: RemoteOpKind::Put,
                        uid: uid.clone(),
                        path: r.path.clone(),
                        if_match: r.etag.clone(),
                        data,
                        block_id: id.clone(),
                        note: note_path.clone(),
                        local: local_fields,
                    });
                }
                pending.push(Pending {
                    kind: PendingKind::Track,
                    uid: uid.clone(),
                    block_id: id.clone(),
                    note: note_path,
                    path: r.path.clone(),
                    remote: None,
                    remote_write: true,
                });
            } else {
                state.tasks.insert(
                    uid.clone(),
                    TrackedTask {
                        path: r.path.clone(),
                        block_id: id.clone(),
                        note: note_path,
                        local: local_fields,
                        remote: r.fields.clone(),
                    },
                );
            }
            self.uid_of_block.insert(id, uid.clone());
        }

        // ---- new on the server -----------------------------------------------------------------
        let mut new_remote: Vec<String> = remote
            .keys()
            .filter(|uid| !state.tasks.contains_key(*uid) && !paired.contains_key(*uid))
            .cloned()
            .collect();
        // Parents before their subtasks, then by due date and title.
        new_remote.sort_by(|a, b| {
            let fa = &remote[a].fields;
            let fb = &remote[b].fields;
            if fa.due != fb.due {
                return match (fa.due, fb.due) {
                    (Some(da), Some(db)) => (da.date, da.time.unwrap_or(Time::midnight()))
                        .cmp(&(db.date, db.time.unwrap_or(Time::midnight()))),
                    (Some(_), None) => std::cmp::Ordering::Less,
                    (None, Some(_)) => std::cmp::Ordering::Greater,
                    (None, None) => std::cmp::Ordering::Equal,
                };
            }
            compare_ignoring_case(&fa.summary, &fb.summary)
        });
        let new_remote_set: HashSet<&str> = new_remote.iter().map(String::as_str).collect();
        let mut ordered: Vec<String> = Vec::with_capacity(new_remote.len());
        let mut done: HashSet<String> = HashSet::new();
        fn visit(
            uid: &str,
            depth: usize,
            remote: &BTreeMap<String, RemoteTodo>,
            new_remote_set: &HashSet<&str>,
            done: &mut HashSet<String>,
            ordered: &mut Vec<String>,
        ) {
            if done.contains(uid) || depth > 16 {
                return;
            }
            let parent = remote[uid].fields.parent_uid.as_str();
            if !parent.is_empty() && new_remote_set.contains(parent) {
                visit(parent, depth + 1, remote, new_remote_set, done, ordered);
            }
            if done.contains(uid) {
                return;
            }
            done.insert(uid.to_owned());
            ordered.push(uid.to_owned());
        }
        for uid in &new_remote {
            visit(uid, 0, &remote, &new_remote_set, &mut done, &mut ordered);
        }
        let mut placed: HashMap<String, (usize, String)> = HashMap::new();
        for uid in &ordered {
            let r = &remote[uid];
            let id = block_id_for_uid(uid);
            let mut add = NoteEdit::new(NoteEditKind::Append);
            add.body = new_task_body(&r.fields, &id);
            let mut target = page;
            let parent = &r.fields.parent_uid;
            if !parent.is_empty() {
                if let Some((parent_note, parent_block_id)) = placed.get(parent) {
                    target = Some(*parent_note);
                    add.kind = NoteEditKind::InsertUnder;
                    add.block_id = parent_block_id.clone();
                } else if let Some(pt) = state.tasks.get(parent)
                    && let Some(&pl) = local_of.get(parent)
                    && self.notes[pl.note_idx].parsed.blocks[pl.block].id == pt.block_id
                {
                    target = Some(pl.note_idx);
                    add.kind = NoteEditKind::InsertUnder;
                    add.block_id = pt.block_id.clone();
                }
            }
            if add.block_id.is_empty() {
                add.kind = NoteEditKind::Append;
            }
            let Some(target_idx) = target else {
                continue;
            };
            self.notes[target_idx].edits.push(add);
            placed.insert(uid.clone(), (target_idx, id.clone()));
            self.uid_of_block.insert(id.clone(), uid.clone());
            pending.push(Pending {
                kind: PendingKind::Track,
                uid: uid.clone(),
                block_id: id,
                note: self.notes[target_idx].path.clone(),
                path: r.path.clone(),
                remote: Some(r.fields.clone()),
                remote_write: false,
            });
            self.report.downloaded += 1;
        }

        // ---- new here --------------------------------------------------------------------------
        if let Some(page_idx) = page
            && !self.input.entry.read_only
        {
            let mut new_uid_of_block: HashMap<usize, String> = HashMap::new();
            let page_path = self.notes[page_idx].path.clone();
            for i in new_local {
                let (existing_id, line, parent_block) = {
                    let b = &self.notes[page_idx].parsed.blocks[i];
                    (b.id.clone(), b.line, b.parent)
                };
                let id = if existing_id.is_empty() {
                    let generated = new_task_block_id();
                    let mut assign = NoteEdit::new(NoteEditKind::AssignId);
                    assign.line = Some(line);
                    assign.new_id = generated.clone();
                    self.notes[page_idx].edits.push(assign);
                    generated
                } else {
                    existing_id
                };
                let uid = uid_for_block_id(&id);
                let mut fields = self.fields_of(page_idx, i, default_time);
                fields.parent_uid = self.parent_uid_of(&self.notes[page_idx].parsed, i);
                if fields.parent_uid.is_empty()
                    && let Some(pb) = parent_block
                    && let Some(p_uid) = new_uid_of_block.get(&pb)
                {
                    fields.parent_uid = p_uid.clone();
                }
                new_uid_of_block.insert(i, uid.clone());
                let data = new_todo(&uid, &fields, &ctx);
                self.ops.push(RemoteOp {
                    kind: RemoteOpKind::Create,
                    path: format!("{calendar_path}{}", file_name_for(&uid)),
                    uid: uid.clone(),
                    if_match: String::new(),
                    data,
                    block_id: id.clone(),
                    note: page_path.clone(),
                    local: fields,
                });
                self.uid_of_block.insert(id, uid);
            }
        }

        // ---- the notes -------------------------------------------------------------------------
        self.write_notes();
        for p in &pending {
            let Some(&info_idx) = self.note_index.get(&p.note) else {
                continue;
            };
            if self.notes[info_idx].failed {
                continue;
            }
            if p.kind == PendingKind::Drop {
                state.tasks.remove(&p.uid);
                continue;
            }
            let Some(b) = find_block(&self.notes[info_idx].after, &p.block_id) else {
                continue;
            };
            if self.notes[info_idx].after.blocks[b].task.is_none() {
                continue;
            }
            let mut now_fields =
                fields_from_block(&self.notes[info_idx].after.blocks[b], default_time);
            now_fields.parent_uid = self.parent_uid_of(&self.notes[info_idx].after, b);
            let mut t = state.tasks.get(&p.uid).cloned().unwrap_or_default();
            t.block_id = p.block_id.clone();
            t.note = p.note.clone();
            t.path = p.path.clone();
            if !p.remote_write {
                t.local = now_fields;
                if let Some(rem) = &p.remote {
                    t.remote = rem.clone();
                }
            } else if !state.tasks.contains_key(&p.uid) {
                continue; // created when the server has it
            }
            state.tasks.insert(p.uid.clone(), t);
        }
        // Remote writes that wait for a line written here.
        for op in &mut self.ops {
            if op.kind == RemoteOpKind::Delete {
                continue;
            }
            let Some(&info_idx) = self.note_index.get(&op.note) else {
                continue;
            };
            let info = &self.notes[info_idx];
            if info.failed {
                op.data.clear(); // the line is not as planned: next run
                continue;
            }
            if let Some(b) = find_block(&info.after, &op.block_id)
                && info.after.blocks[b].task.is_some()
            {
                let mut fields = fields_from_block(&info.after.blocks[b], default_time);
                fields.parent_uid = op.local.parent_uid.clone();
                op.local = fields;
            } else if op.kind == RemoteOpKind::Create {
                op.data.clear();
            }
        }
        self.ops
            .retain(|op| op.kind == RemoteOpKind::Delete || !op.data.is_empty());
    }

    fn write_notes(&mut self) {
        let Some(vault) = self.input.vault.clone() else {
            return;
        };
        let tz = self.zone_or_system();
        let today = self.input.now.to_zoned_datetime(tz.clone()).date();
        let uid_of_id = |doc: &BlockDocument, id: &str| -> u64 {
            for i in 0..doc.count() {
                if doc.at(i).block_id == id {
                    return doc.at(i).uid;
                }
            }
            0
        };

        for info in &mut self.notes {
            if info.edits.is_empty() {
                info.after = info.parsed.clone();
                continue;
            }
            let mut doc = BlockDocument::new(&info.original);
            // Targets as block uids first: edits change line numbers and indices.
            struct Resolved {
                edit_idx: usize,
                target: u64,
                /// `MoveId`: the done line.
                second: u64,
            }
            let mut list: Vec<Resolved> = Vec::with_capacity(info.edits.len());
            for (edit_idx, e) in info.edits.iter().enumerate() {
                let mut r = Resolved {
                    edit_idx,
                    target: 0,
                    second: 0,
                };
                match e.kind {
                    NoteEditKind::MoveId => {
                        r.second = uid_of_id(&doc, &e.block_id);
                        r.target = e
                            .line
                            .and_then(|l| doc.index_at_line(l))
                            .map_or(0, |i| doc.at(i).uid);
                    }
                    NoteEditKind::AssignId => {
                        r.target = e
                            .line
                            .and_then(|l| doc.index_at_line(l))
                            .map_or(0, |i| doc.at(i).uid);
                    }
                    NoteEditKind::Append => {}
                    _ => r.target = uid_of_id(&doc, &e.block_id),
                }
                list.push(r);
            }
            // Bodies first, then insertions, then moves, then removals.
            for r in &list {
                let e = &info.edits[r.edit_idx];
                let idx = (r.target != 0)
                    .then(|| doc.index_of_uid(r.target))
                    .flatten();
                match e.kind {
                    NoteEditKind::SetFields => {
                        if let Some(i) = idx {
                            let updated =
                                apply_fields_to_body(&doc.at(i).body, &e.fields, e.mask, today);
                            doc.set_body(i, &updated);
                        }
                    }
                    NoteEditKind::AssignId | NoteEditKind::MoveId => {
                        if let Some(i) = idx {
                            let body = doc.at(i).body.clone();
                            let (first, rest) = match body.find('\n') {
                                Some(nl) => (&body[..nl], &body[nl..]),
                                None => (body.as_str(), ""),
                            };
                            let first = first.trim_end_matches(is_space);
                            doc.set_body(i, &format!("{first} ^{}{rest}", e.new_id));
                            if e.kind == NoteEditKind::MoveId
                                && r.second != 0
                                && let Some(done) = doc.index_of_uid(r.second)
                            {
                                let done_body = doc.at(done).body.clone();
                                let (dfirst, drest) = match done_body.find('\n') {
                                    Some(nl) => (&done_body[..nl], &done_body[nl..]),
                                    None => (done_body.as_str(), ""),
                                };
                                let dfirst = match block_id_at_end(dfirst) {
                                    Some(m) => &dfirst[..m.from],
                                    None => dfirst,
                                };
                                let dfirst = dfirst.trim_end_matches(is_space);
                                doc.set_body(done, &format!("{dfirst}{drest}"));
                            }
                        }
                    }
                    _ => {}
                }
            }
            for r in &list {
                let e = &info.edits[r.edit_idx];
                match e.kind {
                    NoteEditKind::Append => {
                        let at = doc.count().checked_sub(1);
                        doc.insert_after(at, &e.body, 0, true);
                    }
                    NoteEditKind::InsertAfter | NoteEditKind::InsertUnder => {
                        // Found now: the anchor may be a line added a moment ago (a parent and
                        // its subtask).
                        let anchor = uid_of_id(&doc, &e.block_id);
                        let i = (anchor != 0).then(|| doc.index_of_uid(anchor)).flatten();
                        match i {
                            None => {
                                let at = doc.count().checked_sub(1);
                                doc.insert_after(at, &e.body, 0, true);
                            }
                            Some(i) => {
                                let depth = doc.at(i).depth
                                    + usize::from(e.kind == NoteEditKind::InsertUnder);
                                let at = doc.subtree_range(i).map(|rng| rng.last());
                                doc.insert_after(at, &e.body, depth, true);
                            }
                        }
                    }
                    _ => {}
                }
            }
            move_subtrees(&mut doc, &info.edits, uid_of_id);
            for r in &list {
                if info.edits[r.edit_idx].kind != NoteEditKind::Remove {
                    continue;
                }
                if r.target != 0
                    && let Some(i) = doc.index_of_uid(r.target)
                {
                    doc.remove_lifting_children(i);
                }
            }
            let text = doc.text();
            if text == info.original {
                info.after = info.parsed.clone();
                continue;
            }
            let mut v = vault.borrow_mut();
            if !info.exists {
                let folder = paths::dirname(&info.path);
                if !folder.is_empty() {
                    v.create_folder(folder);
                }
            }
            let outcome =
                v.write_text_if_unchanged(&info.path, &text, &info.original, ChangeSource::Sync);
            if outcome != WriteOutcome::Written {
                info.failed = true;
                let msg = if outcome == WriteOutcome::Changed {
                    format!("{} changed while it was synced", info.path)
                } else {
                    format!("{} could not be written", info.path)
                };
                self.report.errors.push(msg);
                continue;
            }
            let dialect = dialect_config(v.config());
            info.after = parse_note(&info.path, &text, &dialect, &tz);
            self.report.changed_notes.push(info.path.clone());
        }
    }

    /// `etag` of the written member ("" unknown), or the failure (412: retried next run).
    pub fn remote_done(
        &mut self,
        state: &mut CalendarState,
        op: &RemoteOp,
        etag: &str,
        path: &str,
        ok: bool,
        status: i32,
    ) {
        if !ok {
            if status != 412 {
                let method = if op.kind == RemoteOpKind::Delete {
                    "DELETE"
                } else {
                    "PUT"
                };
                self.report
                    .errors
                    .push(format!("{method} {}: HTTP {status}", op.path));
            }
            return;
        }
        if op.kind == RemoteOpKind::Delete {
            state.resources.remove(&op.path);
            state.tasks.remove(&op.uid);
            return;
        }
        let where_ = if path.is_empty() {
            op.path.clone()
        } else {
            path.to_owned()
        };
        if where_ != op.path {
            state.resources.remove(&op.path);
        }
        state.resources.insert(
            where_.clone(),
            Resource {
                etag: etag.to_owned(),
                uid: op.uid.clone(),
                kind: "VTODO".to_owned(),
                data: op.data.clone(),
            },
        );
        let mut warnings = Vec::new();
        let roots = ical::parse(&op.data, &mut warnings);
        let mut remote_fields = TaskFields::default();
        if let Some(todo) = first_todo(&roots) {
            let mut zones = ZoneTable::new();
            for root in &roots {
                zones.add_calendar(root);
            }
            let default_time = self.default_reminder_time();
            remote_fields = fields_from_todo(todo, &zones, &self.zone_or_system(), default_time);
        }
        let mut t = state.tasks.get(&op.uid).cloned().unwrap_or_default();
        t.path = where_;
        t.block_id = op.block_id.clone();
        t.note = op.note.clone();
        t.local = op.local.clone();
        t.remote = remote_fields;
        state.tasks.insert(op.uid.clone(), t);
    }
}
