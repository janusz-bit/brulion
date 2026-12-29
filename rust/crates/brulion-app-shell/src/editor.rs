//! Outliner and document block editor backed by `brulion_markdown::BlockDocument` and
//! `brulion_markdown::ParsedNote`.
//!
//! Maintains per-page `BlockDocument` sessions with stable UID-based block IDs (`blk-<uid>`),
//! device-local folding state, and bounded `Delta`-based undo/redo history stacks.

use std::collections::{HashMap, HashSet};

use brulion_app_editor::blockmove::{BlockPlace, apply_move_step, plan_block_move};
use brulion_app_editor::blocktext::{
    BlockView, missing_closing_fence, shape_of, snap_to_character, without_task_marker,
};
use brulion_app_editor::model::{block_sources, match_blocks};
use brulion_dates::{
    Date, DateSpec, clock_time, format_human, format_recurrence, iso_date, parse_recurrence,
};
use brulion_markdown::{
    BlockDocument, BlockKind, Delta, ParsedNote, Priority, TaskStatus, TokenKind,
    lines::mask_inline_code,
    set_note_mode_key,
    taskdeps::{add_task_dependency, generate_task_id, remove_task_dependency, set_task_id},
    tasks::{match_task_marker, status_char},
    tokenedit::{
        replace_token_range, set_block_priority, set_block_recurrence, set_first_line_token,
    },
    tokens::find_tokens,
};

use crate::protocol::{
    BlockChange, EditorBlock, EditorBlockKind, EditorCommand, EditorFocus, MarginTick,
    MarginTickKind, MoveDirection, NoteMode, OutlineHeading, ReplacedBlock, RpcError, UiLanguage,
};
use crate::utf16::{byte_to_utf16_offset, utf16_to_byte_offset};

/// Maximum undo deltas retained per open page editor session.
const MAX_UNDO_HISTORY: usize = 200;

/// Per-page live editing session holding a `BlockDocument`, device-local fold state, and
/// `Delta`-based undo/redo history.
#[derive(Debug, Clone)]
pub struct PageEditorSession {
    pub doc: BlockDocument,
    pub collapsed: HashSet<u64>,
    pub undo_stack: Vec<Delta>,
    pub redo_stack: Vec<Delta>,
    pub last_synced_source: String,
    /// By the block (`uid`) an editor saved its text for.
    typed: HashMap<u64, TypedText>,
}

/// The text an editor last saved for a block, where the note reads it another way ("- [ ] kup"
/// typed into a paragraph is a task that reads "kup") or holds it beside the block
/// (`draft_kept_as`). An editor that stays open goes on from `text`: what it saves next goes `over`
/// what `block` was, as if this save had not been, so that a marker is the typed text's and neither
/// written twice nor left behind once it is deleted.
#[derive(Debug, Clone)]
struct TypedText {
    text: String,
    block: u64,
    /// The block's source before the text, and with it.
    over: String,
    source: String,
}

/// Where a new block goes: after the block `beside`, or `above` it.
#[derive(Clone, Copy)]
struct Place<'a> {
    beside: &'a str,
    above: bool,
    instead_of: Option<&'a ReplacedBlock>,
}

/// Outcome of applying one [`EditorCommand`] to a [`PageEditorSession`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandOutcome {
    /// True when the underlying Markdown source changed and must be persisted to the vault.
    pub source_changed: bool,
    /// Updated full Markdown source.
    pub source: String,
    /// `updateBlock` found its block changed under the typing: the id of the new block that
    /// holds what was typed (`EditorStateResult::draft_kept_as`).
    pub draft_kept_as: Option<String>,
    /// `pasteMarkdown`: the block and caret to edit next (`EditorStateResult::focus`).
    pub focus: Option<EditorFocus>,
}

impl PageEditorSession {
    /// Create a fresh session from Markdown `source`.
    pub fn from_source(source: &str) -> Self {
        let doc = BlockDocument::new(source);
        let synced = doc.text();
        Self {
            doc,
            collapsed: HashSet::new(),
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            last_synced_source: synced,
            typed: HashMap::new(),
        }
    }

    fn reread_preserving_uids(&mut self, source: &str) {
        let before = block_sources(&self.doc);
        let uids: Vec<u64> = (0..self.doc.count()).map(|i| self.doc.at(i).uid).collect();
        self.doc.reread(source);
        let kept: Vec<(usize, u64)> = kept_blocks(&before, &block_sources(&self.doc))
            .into_iter()
            .map(|(old, new)| (new, uids[old]))
            .collect();
        self.doc.adopt_uids(&kept);
        self.prune_gone();
    }

    /// Synchronize the session if `source` changed outside this session (e.g. via `page.write`,
    /// `tasks.toggle`, property edits, or another program writing the file). Preserves UIDs and
    /// undo history when unchanged; otherwise the blocks the change left alone keep their UIDs
    /// (`blk-<uid>` ids), and so do the blocks it changed where they stand ([`kept_blocks`]): a
    /// block being edited stays the same block, with its fold and its place, whether the change
    /// touched it or not — what was typed into it is then weighed against its new text
    /// (`updateBlock`'s `baseText`) instead of going away with the block.
    pub fn sync_from_source(&mut self, source: &str) {
        if self.last_synced_source == source {
            return;
        }
        self.reread_preserving_uids(source);
        self.last_synced_source = self.doc.text();
    }

    /// The blocks that are otherwise than in `before`, this session as it was
    /// (`EditorStateResult::changes`).
    pub fn changes_since(&self, before: &Self) -> Vec<BlockChange> {
        let n = self.doc.count();
        let m = before.doc.count();
        let min_len = n.min(m);
        let mut prefix = 0;
        while prefix < min_len && self.doc.block_ptr_eq(prefix, &before.doc, prefix) {
            prefix += 1;
        }
        let mut suffix = 0;
        while suffix < min_len - prefix
            && self
                .doc
                .block_ptr_eq(n - 1 - suffix, &before.doc, m - 1 - suffix)
        {
            suffix += 1;
        }
        if prefix + suffix == n && prefix + suffix == m {
            return Vec::new();
        }
        let same_len = n == m;
        let mut now = Vec::new();
        let mut was: HashMap<u64, String> = HashMap::new();
        if same_len {
            for row in prefix..n - suffix {
                if self.doc.block_ptr_eq(row, &before.doc, row) {
                    continue;
                }
                let cur = self.doc.at(row);
                if cur.kind != BlockKind::Frontmatter {
                    now.push((cur.uid, split_task_marker(&cur.body).1.to_owned()));
                }
                let prev = before.doc.at(row);
                if prev.kind != BlockKind::Frontmatter {
                    was.insert(prev.uid, split_task_marker(&prev.body).1.to_owned());
                }
            }
        } else {
            for row in prefix..n - suffix {
                let cur = self.doc.at(row);
                if cur.kind != BlockKind::Frontmatter {
                    now.push((cur.uid, split_task_marker(&cur.body).1.to_owned()));
                }
            }
            for row in prefix..m - suffix {
                let prev = before.doc.at(row);
                if prev.kind != BlockKind::Frontmatter {
                    was.insert(prev.uid, split_task_marker(&prev.body).1.to_owned());
                }
            }
        }
        let mut changes = Vec::new();
        for (uid, text) in now {
            let from = was.remove(&uid);
            if from.as_deref() != Some(text.as_str()) {
                changes.push(BlockChange {
                    block_id: format!("blk-{uid}"),
                    from,
                    to: Some(text),
                });
            }
        }
        let mut gone: Vec<(u64, String)> = was.into_iter().collect();
        gone.sort_unstable_by_key(|(uid, _)| *uid);
        changes.extend(gone.into_iter().map(|(uid, text)| BlockChange {
            block_id: format!("blk-{uid}"),
            from: Some(text),
            to: None,
        }));
        changes
    }

    /// Resolve a `blockId` string (`"blk-<uid>"`, explicit `^id`, or `"line-<n>"`) to a row index
    /// in `self.doc`.
    pub fn resolve_block_index(&self, block_id: &str) -> Option<usize> {
        if let Some(raw_uid) = block_id.strip_prefix("blk-")
            && let Ok(uid) = raw_uid.parse::<u64>()
            && let Some(idx) = self.doc.index_of_uid(uid)
            && self.doc.at(idx).kind != BlockKind::Frontmatter
        {
            return Some(idx);
        }
        if let Some(raw_line) = block_id.strip_prefix("line-")
            && let Ok(line) = raw_line.parse::<usize>()
            && let Some(idx) = self.doc.index_at_line(line)
            && self.doc.at(idx).kind != BlockKind::Frontmatter
        {
            return Some(idx);
        }
        for i in 0..self.doc.count() {
            let entry = self.doc.at(i);
            if entry.kind != BlockKind::Frontmatter
                && !entry.block_id.is_empty()
                && entry.block_id == block_id
            {
                return Some(i);
            }
        }
        None
    }

    /// Resolve the block identifier covering 0-based `line`.
    pub fn block_id_at_line(&self, line: usize) -> Option<String> {
        let idx = self.doc.index_at_line(line)?;
        let entry = self.doc.at(idx);
        if entry.kind == BlockKind::Frontmatter {
            return None;
        }
        Some(format!("blk-{}", entry.uid))
    }

    /// Apply one [`EditorCommand`] against `self.doc`, recording undo deltas for all content edits.
    pub fn apply_command(
        &mut self,
        command: &EditorCommand,
        mode: NoteMode,
        today: Date,
    ) -> Result<CommandOutcome, RpcError> {
        match command {
            EditorCommand::AppendBlock {
                text,
                indent,
                is_task,
                paste,
                instead_of,
            } => {
                let before = self.doc.version();
                self.take_out(instead_of.as_ref());
                let depth = usize::try_from(indent.unwrap_or(0)).unwrap_or(0);
                let body = format_new_block_body(text, is_task.unwrap_or(false));
                let last_idx = if self.doc.count() > 0 {
                    Some(self.doc.count() - 1)
                } else {
                    None
                };
                let anchor_is_list =
                    last_idx.is_some_and(|idx| self.doc.at(idx).kind == BlockKind::ListItem);
                let list_item = mode == NoteMode::Outline
                    || depth > 0
                    || is_task.unwrap_or(false)
                    || anchor_is_list;
                let placed = self.doc.insert_after(last_idx, &body, depth, list_item);
                let focus = self.focus_new_block(placed.focus, paste.as_ref());
                if paste.is_none()
                    && let Some(new) = placed.focus
                {
                    let over = self.blank_source(new, &body, list_item, is_task.unwrap_or(false));
                    self.note_typed(self.doc.at(new).uid, text, new, over);
                }
                let changed = self.record_delta(&before);
                let mut outcome = self.finish_outcome(changed);
                outcome.focus = focus;
                Ok(outcome)
            }
            EditorCommand::InsertBlockAfter {
                after_block_id,
                text,
                indent,
                is_task,
                paste,
                instead_of,
            } => {
                let place = Place {
                    beside: after_block_id,
                    above: false,
                    instead_of: instead_of.as_ref(),
                };
                self.insert_block(
                    place,
                    text.as_deref(),
                    *indent,
                    *is_task,
                    paste.as_ref(),
                    mode,
                )
            }
            EditorCommand::InsertBlockBefore {
                before_block_id,
                text,
                indent,
                is_task,
            } => {
                let place = Place {
                    beside: before_block_id,
                    above: true,
                    instead_of: None,
                };
                self.insert_block(place, text.as_deref(), *indent, *is_task, None, mode)
            }
            EditorCommand::UpdateBlock {
                block_id,
                text,
                base_text,
            } => {
                let idx = self
                    .resolve_block_index(block_id)
                    .ok_or_else(|| RpcError::not_found(format!("Block not found: {block_id}")))?;
                let uid = self.doc.at(idx).uid;
                let before = self.doc.version();
                let row = self.put_typed(idx, text, base_text.as_deref())?;
                let holder = self.doc.at(row).uid;
                let changed = self.record_delta(&before);
                let mut outcome = self.finish_outcome(changed);
                outcome.draft_kept_as = (holder != uid).then(|| format!("blk-{holder}"));
                Ok(outcome)
            }
            EditorCommand::ToggleBlockFold { block_id } => {
                let idx = self
                    .resolve_block_index(block_id)
                    .ok_or_else(|| RpcError::not_found(format!("Block not found: {block_id}")))?;
                let uid = self.doc.at(idx).uid;
                if !self.collapsed.remove(&uid) {
                    self.collapsed.insert(uid);
                }
                Ok(CommandOutcome {
                    source_changed: false,
                    source: self.last_synced_source.clone(),
                    draft_kept_as: None,
                    focus: None,
                })
            }
            EditorCommand::ToggleBlockTask { block_id } => {
                let idx = self
                    .resolve_block_index(block_id)
                    .ok_or_else(|| RpcError::not_found(format!("Block not found: {block_id}")))?;
                let before = self.doc.version();
                let entry = self.doc.at(idx);
                let marked = match_task_marker(&entry.body, 0)
                    .filter(|_| entry.kind == BlockKind::Paragraph);
                if let Some(mark) = marked {
                    // (A paragraph that reads as a task: the core would mark it once more.)
                    let is_over = matches!(mark.status, TaskStatus::Done | TaskStatus::Cancelled);
                    let status = if is_over {
                        TaskStatus::Todo
                    } else {
                        TaskStatus::Done
                    };
                    self.ready_for_task_mark(idx);
                    self.doc.set_task_status(idx, status, today, 0);
                } else {
                    self.doc.toggle_task(idx, today, 0);
                }
                let changed = self.record_delta(&before);
                Ok(self.finish_outcome(changed))
            }
            EditorCommand::SetMode { mode: target_mode } => {
                let before = self.doc.version();
                let current = self.doc.text();
                let updated = set_note_mode_key(&current, Some((*target_mode).into()));
                if updated != current {
                    self.reread_preserving_uids(&updated);
                }
                let changed = self.record_delta(&before);
                Ok(self.finish_outcome(changed))
            }
            EditorCommand::ReplaceSource { source } => {
                let before = self.doc.version();
                if self.doc.text() != *source {
                    self.reread_preserving_uids(source);
                }
                let changed = self.record_delta(&before);
                Ok(self.finish_outcome(changed))
            }
            EditorCommand::PasteMarkdown {
                block_id,
                base_text,
                text,
                from,
                to,
                markdown,
                plain,
            } => self.paste_markdown(
                block_id,
                base_text.as_deref(),
                text,
                (*from, *to),
                markdown,
                plain.unwrap_or(false),
            ),
            EditorCommand::SplitBlock { block_id, offset } => {
                let idx = self
                    .resolve_block_index(block_id)
                    .ok_or_else(|| RpcError::not_found(format!("Block not found: {block_id}")))?;
                let before = self.doc.version();
                let uid = self.doc.at(idx).uid;
                let is_collapsed = self.collapsed.contains(&uid);
                let doc_cursor = {
                    let body = &self.doc.at(idx).body;
                    let prefix_len = match_task_marker(body, 0).map_or(0, |m| m.content_start);
                    let display_text = &body[prefix_len..];
                    let byte_offset = utf16_to_byte_offset(display_text, *offset);
                    prefix_len.saturating_add(byte_offset)
                };
                let entry = self.doc.at(idx);
                let holds_code = matches!(
                    entry.kind,
                    BlockKind::Code | BlockKind::ListItem | BlockKind::Paragraph
                );
                let doc_cursor = behind_closing_line(&entry.body, doc_cursor);
                let code = holds_code
                    .then(|| code_with_line_break(&entry.body, doc_cursor))
                    .flatten();
                let mut focus = None;
                if let Some((body, caret)) = code {
                    self.doc.set_body(idx, &body);
                    let shown_from = body.len() - split_task_marker(&body).1.len();
                    focus = Some(EditorFocus {
                        block_id: format!("blk-{uid}"),
                        offset: byte_to_utf16_offset(&body[shown_from..], caret - shown_from),
                    });
                } else {
                    self.doc.split(idx, doc_cursor, is_collapsed);
                }
                let changed = self.record_delta(&before);
                let mut outcome = self.finish_outcome(changed);
                outcome.focus = focus;
                Ok(outcome)
            }
            EditorCommand::MergeWithPrevious { block_id } => {
                let idx = self
                    .resolve_block_index(block_id)
                    .ok_or_else(|| RpcError::not_found(format!("Block not found: {block_id}")))?;
                if idx == 0 || self.doc.at(idx - 1).kind == BlockKind::Frontmatter {
                    return Ok(CommandOutcome {
                        source_changed: false,
                        source: self.last_synced_source.clone(),
                        draft_kept_as: None,
                        focus: None,
                    });
                }
                let before = self.doc.version();
                // (A table or a block of code takes no text: nothing is joined, and nothing changes.)
                let is_text = |row: usize| {
                    matches!(
                        self.doc.at(row).kind,
                        BlockKind::ListItem | BlockKind::Paragraph | BlockKind::Heading
                    )
                };
                if is_text(idx - 1) && is_text(idx) {
                    self.join_markers(idx);
                }
                self.doc.merge_with_previous(idx);
                let changed = self.record_delta(&before);
                Ok(self.finish_outcome(changed))
            }
            EditorCommand::DeleteBlock { block_id } => {
                let idx = self
                    .resolve_block_index(block_id)
                    .ok_or_else(|| RpcError::not_found(format!("Block not found: {block_id}")))?;
                let before = self.doc.version();
                let uid = self.doc.at(idx).uid;
                if self.collapsed.contains(&uid) {
                    self.doc.remove(idx, true);
                } else {
                    // The block alone: its children stay, one level up.
                    self.doc.remove_lifting_children(idx);
                }
                self.collapsed.remove(&uid);
                let changed = self.record_delta(&before);
                Ok(self.finish_outcome(changed))
            }
            EditorCommand::IndentBlock { block_id } => {
                let idx = self
                    .resolve_block_index(block_id)
                    .ok_or_else(|| RpcError::not_found(format!("Block not found: {block_id}")))?;
                let before = self.doc.version();
                self.doc.indent(idx);
                let changed = self.record_delta(&before);
                Ok(self.finish_outcome(changed))
            }
            EditorCommand::OutdentBlock { block_id } => {
                let idx = self
                    .resolve_block_index(block_id)
                    .ok_or_else(|| RpcError::not_found(format!("Block not found: {block_id}")))?;
                let before = self.doc.version();
                self.doc.outdent(idx);
                let changed = self.record_delta(&before);
                Ok(self.finish_outcome(changed))
            }
            EditorCommand::MoveBlock {
                block_id,
                direction,
            } => {
                let idx = self
                    .resolve_block_index(block_id)
                    .ok_or_else(|| RpcError::not_found(format!("Block not found: {block_id}")))?;
                let before = self.doc.version();
                match direction {
                    MoveDirection::Up => {
                        self.doc.move_up(idx);
                    }
                    MoveDirection::Down => {
                        self.doc.move_down(idx);
                    }
                }
                let changed = self.record_delta(&before);
                Ok(self.finish_outcome(changed))
            }
            EditorCommand::MoveBlockTo {
                block_id,
                target_gap,
                target_depth,
            } => {
                let idx = self
                    .resolve_block_index(block_id)
                    .ok_or_else(|| RpcError::not_found(format!("Block not found: {block_id}")))?;
                let uid = self.doc.at(idx).uid;
                let doc_gap = self.visible_gap_to_doc_gap(*target_gap);
                let place = BlockPlace {
                    gap: doc_gap,
                    depth: *target_depth,
                };
                if let Some(steps) = plan_block_move(&self.doc, idx, idx, place) {
                    let before = self.doc.version();
                    for step in steps {
                        apply_move_step(&mut self.doc, uid, uid, step);
                    }
                    let changed = self.record_delta(&before);
                    Ok(self.finish_outcome(changed))
                } else {
                    Ok(CommandOutcome {
                        source_changed: false,
                        source: self.last_synced_source.clone(),
                        draft_kept_as: None,
                        focus: None,
                    })
                }
            }
            EditorCommand::MoveRange {
                first_block_id,
                last_block_id,
                target_gap,
                target_depth,
            } => {
                let a = self.resolve_block_index(first_block_id).ok_or_else(|| {
                    RpcError::not_found(format!("Block not found: {first_block_id}"))
                })?;
                let b = self.resolve_block_index(last_block_id).ok_or_else(|| {
                    RpcError::not_found(format!("Block not found: {last_block_id}"))
                })?;
                let (first, last) = if a <= b { (a, b) } else { (b, a) };
                let first_uid = self.doc.at(first).uid;
                let last_uid = self.doc.at(last).uid;
                let doc_gap = self.visible_gap_to_doc_gap(*target_gap);
                let place = BlockPlace {
                    gap: doc_gap,
                    depth: *target_depth,
                };
                if let Some(steps) = plan_block_move(&self.doc, first, last, place) {
                    let before = self.doc.version();
                    for step in steps {
                        apply_move_step(&mut self.doc, first_uid, last_uid, step);
                    }
                    let changed = self.record_delta(&before);
                    Ok(self.finish_outcome(changed))
                } else {
                    Ok(CommandOutcome {
                        source_changed: false,
                        source: self.last_synced_source.clone(),
                        draft_kept_as: None,
                        focus: None,
                    })
                }
            }
            EditorCommand::RemoveRange {
                first_block_id,
                last_block_id,
            } => {
                let a = self.resolve_block_index(first_block_id).ok_or_else(|| {
                    RpcError::not_found(format!("Block not found: {first_block_id}"))
                })?;
                let b = self.resolve_block_index(last_block_id).ok_or_else(|| {
                    RpcError::not_found(format!("Block not found: {last_block_id}"))
                })?;
                let (first, last) = if a <= b { (a, b) } else { (b, a) };
                let before = self.doc.version();
                self.doc.remove_range(first, last);
                let changed = self.record_delta(&before);
                Ok(self.finish_outcome(changed))
            }
            EditorCommand::IndentRange {
                first_block_id,
                last_block_id,
            } => {
                let a = self.resolve_block_index(first_block_id).ok_or_else(|| {
                    RpcError::not_found(format!("Block not found: {first_block_id}"))
                })?;
                let b = self.resolve_block_index(last_block_id).ok_or_else(|| {
                    RpcError::not_found(format!("Block not found: {last_block_id}"))
                })?;
                let (first, last) = if a <= b { (a, b) } else { (b, a) };
                let before = self.doc.version();
                self.doc.indent_range(first, last);
                let changed = self.record_delta(&before);
                Ok(self.finish_outcome(changed))
            }
            EditorCommand::OutdentRange {
                first_block_id,
                last_block_id,
            } => {
                let a = self.resolve_block_index(first_block_id).ok_or_else(|| {
                    RpcError::not_found(format!("Block not found: {first_block_id}"))
                })?;
                let b = self.resolve_block_index(last_block_id).ok_or_else(|| {
                    RpcError::not_found(format!("Block not found: {last_block_id}"))
                })?;
                let (first, last) = if a <= b { (a, b) } else { (b, a) };
                let before = self.doc.version();
                self.doc.outdent_range(first, last);
                let changed = self.record_delta(&before);
                Ok(self.finish_outcome(changed))
            }
            EditorCommand::SetTaskStatus { block_id, status } => {
                let idx = self
                    .resolve_block_index(block_id)
                    .ok_or_else(|| RpcError::not_found(format!("Block not found: {block_id}")))?;
                let before = self.doc.version();
                let normalized = status.trim().to_ascii_lowercase();
                let existing = self.doc.at(idx).body.clone();
                let stripped = match match_task_marker(&existing, 0) {
                    Some(m) => existing[m.content_start..].to_string(),
                    None => existing.clone(),
                };
                match normalized.as_str() {
                    "none" | "" => {
                        let cleaned = strip_completion_tokens(&stripped);
                        if cleaned != existing {
                            self.doc.set_body(idx, &cleaned);
                        }
                    }
                    // (A word in front of a table, of code or of a heading is none of its marks.)
                    "now" | "waiting" | "later" if !takes_task_word(self.doc.at(idx).kind) => {}
                    "now" | "waiting" | "later" => {
                        let kw = normalized.to_ascii_uppercase();
                        let cleaned = strip_completion_tokens(&stripped);
                        let updated = format!("{kw} {cleaned}");
                        self.doc.set_body(idx, &updated);
                    }
                    _ => {
                        let target = match normalized.as_str() {
                            "doing" => TaskStatus::Doing,
                            "done" => TaskStatus::Done,
                            "cancelled" | "canceled" => TaskStatus::Cancelled,
                            "deferred" => TaskStatus::Deferred,
                            _ => TaskStatus::Todo,
                        };
                        self.ready_for_task_mark(idx);
                        self.doc.set_task_status(idx, target, today, 0);
                    }
                }
                let changed = self.record_delta(&before);
                Ok(self.finish_outcome(changed))
            }
            EditorCommand::SetBlockPriority { block_id, priority } => {
                let idx = self
                    .resolve_block_index(block_id)
                    .ok_or_else(|| RpcError::not_found(format!("Block not found: {block_id}")))?;
                let before = self.doc.version();
                let body = self.doc.at(idx).body.clone();
                let target = match priority.trim().to_ascii_lowercase().as_str() {
                    "a" | "high" | "highest" => Priority::High,
                    "b" | "medium" => Priority::Medium,
                    "c" | "low" | "lowest" => Priority::Low,
                    _ => Priority::None,
                };
                let updated = set_block_priority(&body, target);
                if updated != body {
                    self.doc.set_body(idx, &updated);
                }
                let changed = self.record_delta(&before);
                Ok(self.finish_outcome(changed))
            }
            EditorCommand::SetBlockDate {
                block_id,
                kind,
                date,
                time,
                alarm,
                recurrence,
            } => {
                let idx = self
                    .resolve_block_index(block_id)
                    .ok_or_else(|| RpcError::not_found(format!("Block not found: {block_id}")))?;
                let before = self.doc.version();
                let mut body = self.doc.at(idx).body.clone();
                let clean_date = date.as_deref().map(str::trim).unwrap_or("");
                let clean_time = time.as_deref().map(str::trim).unwrap_or("");
                match kind.trim().to_ascii_lowercase().as_str() {
                    "due" => {
                        let tok = if clean_date.is_empty() {
                            String::new()
                        } else if clean_time.is_empty() {
                            format!("📅 {clean_date}")
                        } else {
                            format!("📅 {clean_date} {clean_time}")
                        };
                        body = set_first_line_token(&body, TokenKind::Due, &tok, false);
                    }
                    "scheduled" => {
                        let tok = if clean_date.is_empty() {
                            String::new()
                        } else if clean_time.is_empty() {
                            format!("⏳ {clean_date}")
                        } else {
                            format!("⏳ {clean_date} {clean_time}")
                        };
                        body = set_first_line_token(&body, TokenKind::Scheduled, &tok, false);
                    }
                    "start" => {
                        let tok = if clean_date.is_empty() {
                            String::new()
                        } else if clean_time.is_empty() {
                            format!("🛫 {clean_date}")
                        } else {
                            format!("🛫 {clean_date} {clean_time}")
                        };
                        body = set_first_line_token(&body, TokenKind::Start, &tok, false);
                    }
                    "reminder" => {
                        let first_line = body.split('\n').next().unwrap_or(&body);
                        let masked = mask_inline_code(first_line);
                        let existing_rem = find_tokens(&masked).into_iter().find(|t| {
                            matches!(t.kind, TokenKind::Reminder | TokenKind::ReminderCompat)
                        });
                        let had_alarm = existing_rem
                            .as_ref()
                            .is_some_and(|t| t.kind == TokenKind::Reminder && t.alarm);
                        let tok = if clean_date.is_empty() && clean_time.is_empty() {
                            String::new()
                        } else {
                            let prefix = if alarm.unwrap_or(had_alarm) {
                                "⏰!"
                            } else {
                                "⏰"
                            };
                            let d = if clean_date.is_empty() {
                                iso_date(today)
                            } else {
                                clean_date.to_string()
                            };
                            if clean_time.is_empty() {
                                format!("{prefix} {d}")
                            } else {
                                format!("{prefix} {d} {clean_time}")
                            }
                        };
                        if let Some(rem_tok) = existing_rem {
                            body = replace_token_range(&body, rem_tok.from, rem_tok.to, &tok);
                        } else {
                            body = set_first_line_token(&body, TokenKind::Reminder, &tok, false);
                        }
                    }
                    "recurrence" => {
                        let rule = recurrence.as_deref().unwrap_or("").trim();
                        body = set_block_recurrence(&body, rule);
                    }
                    _ => {}
                }
                if let Some(rec) = recurrence.as_deref()
                    && kind.trim() != "recurrence"
                {
                    body = set_block_recurrence(&body, rec.trim());
                }
                if body != self.doc.at(idx).body {
                    self.doc.set_body(idx, &body);
                }
                let changed = self.record_delta(&before);
                Ok(self.finish_outcome(changed))
            }
            EditorCommand::SetBlockDependency {
                block_id,
                action,
                dependency_id,
                target_block_id,
            } => {
                let idx = self
                    .resolve_block_index(block_id)
                    .ok_or_else(|| RpcError::not_found(format!("Block not found: {block_id}")))?;
                let before = self.doc.version();
                let mut content = self.doc.text();
                let line = self.doc.at(idx).line;
                let mut dep_id = dependency_id.trim().to_string();

                if action.eq_ignore_ascii_case("add")
                    && dep_id.is_empty()
                    && let Some(target_id) = target_block_id.as_deref()
                    && let Some(t_idx) = self.resolve_block_index(target_id)
                {
                    let target_line = self.doc.at(t_idx).line;
                    let generated = generate_task_id(|candidate| content.contains(candidate));
                    content = set_task_id(&content, target_line, &generated);
                    dep_id = generated;
                }

                if !dep_id.is_empty() {
                    if action.eq_ignore_ascii_case("remove") {
                        content = remove_task_dependency(&content, line, &dep_id);
                    } else {
                        content = add_task_dependency(&content, line, &dep_id);
                    }
                }
                if content != self.doc.text() {
                    self.reread_preserving_uids(&content);
                }
                let changed = self.record_delta(&before);
                Ok(self.finish_outcome(changed))
            }
            EditorCommand::EnsureBlockId { block_id } => {
                let idx = self
                    .resolve_block_index(block_id)
                    .ok_or_else(|| RpcError::not_found(format!("Block not found: {block_id}")))?;
                let before = self.doc.version();
                let _res = self.doc.ensure_block_id(idx, None);
                let changed = self.record_delta(&before);
                Ok(self.finish_outcome(changed))
            }
            EditorCommand::Undo => {
                if let Some(delta) = self.undo_stack.pop() {
                    if self.doc.revert(&delta).is_some() {
                        self.redo_stack.push(delta);
                        self.prune_gone();
                        return Ok(self.finish_outcome(true));
                    }
                    self.undo_stack.push(delta);
                }
                Ok(CommandOutcome {
                    source_changed: false,
                    source: self.last_synced_source.clone(),
                    draft_kept_as: None,
                    focus: None,
                })
            }
            EditorCommand::Redo => {
                if let Some(delta) = self.redo_stack.pop() {
                    if self.doc.reapply(&delta).is_some() {
                        self.undo_stack.push(delta);
                        self.prune_gone();
                        return Ok(self.finish_outcome(true));
                    }
                    self.redo_stack.push(delta);
                }
                Ok(CommandOutcome {
                    source_changed: false,
                    source: self.last_synced_source.clone(),
                    draft_kept_as: None,
                    focus: None,
                })
            }
        }
    }

    /// Project the current `BlockDocument` into protocol [`EditorBlock`] snapshots, enriched with
    /// task, due-date, reminder, tag, link, and margin-tick metadata from `parsed`.
    pub fn to_editor_blocks(
        &self,
        parsed: Option<&ParsedNote>,
        today: Date,
        language: UiLanguage,
    ) -> Vec<EditorBlock> {
        let locale = language.to_dates_locale();
        let source_lines: Vec<&str> = if parsed.is_some() {
            self.last_synced_source.lines().collect()
        } else {
            Vec::new()
        };
        // Pre-index parsed blocks by start line and collect done task IDs once (O(N)) rather than
        // scanning all blocks per row (which was O(N^2) on large notes).
        let mut parsed_by_line: HashMap<usize, &brulion_markdown::Block> = HashMap::new();
        let mut done_task_ids: HashSet<&str> = HashSet::new();
        if let Some(note) = parsed {
            parsed_by_line.reserve(note.blocks.len());
            for b in &note.blocks {
                if b.kind != BlockKind::Frontmatter {
                    parsed_by_line.entry(b.line).or_insert(b);
                }
                if let Some(t) = &b.task
                    && !t.id.is_empty()
                    && matches!(t.status, TaskStatus::Done | TaskStatus::Cancelled)
                {
                    done_task_ids.insert(t.id.as_str());
                }
            }
        }
        let mut out = Vec::with_capacity(self.doc.count());
        for i in 0..self.doc.count() {
            let entry = self.doc.at(i);
            let kind = match entry.kind {
                BlockKind::ListItem => EditorBlockKind::ListItem,
                BlockKind::Paragraph => EditorBlockKind::Paragraph,
                BlockKind::Heading => EditorBlockKind::Heading,
                BlockKind::Code => EditorBlockKind::Code,
                BlockKind::Table => EditorBlockKind::Table,
                BlockKind::Quote => EditorBlockKind::Quote,
                BlockKind::Callout => EditorBlockKind::Callout,
                BlockKind::Rule => EditorBlockKind::Rule,
                BlockKind::Html => EditorBlockKind::Html,
                BlockKind::Frontmatter => continue,
            };
            let list_marker = (entry.kind == BlockKind::ListItem)
                .then(|| entry.prefix.trim())
                .filter(|m| !m.is_empty())
                .map(str::to_string);
            let has_children = self.doc.has_children(i);
            let is_collapsed = self.collapsed.contains(&entry.uid);
            let hidden_count = if is_collapsed {
                self.doc
                    .subtree_range(i)
                    .map(|r| r.count.saturating_sub(1))
                    .filter(|&n| n > 0)
            } else {
                None
            };

            let marker = match_task_marker(&entry.body, 0);
            let (display_text, is_task, done, task_status) = match (&marker, entry.task_status) {
                (Some(m), _) => (
                    entry.body[m.content_start..].to_string(),
                    Some(true),
                    Some(matches!(m.status, TaskStatus::Done | TaskStatus::Cancelled)),
                    Some(task_status_label(m.status, &m.marker).to_string()),
                ),
                (None, Some(st)) => (
                    entry.body.clone(),
                    Some(true),
                    Some(matches!(st, TaskStatus::Done | TaskStatus::Cancelled)),
                    Some(task_status_label(st, "").to_string()),
                ),
                (None, None) => (entry.body.clone(), None, None, None),
            };

            let parsed_block = parsed_by_line.get(&entry.line).copied();

            let (cached_tags, cached_links) = self.doc.block_inline_tags_and_links(i);
            let tags: Vec<String> = if let Some(b) = parsed_block
                && !b.tags.is_empty()
            {
                b.tags.clone()
            } else {
                cached_tags.to_vec()
            };
            let links: Vec<String> = cached_links.to_vec();

            let mut due = None;
            let mut due_iso = None;
            let mut overdue = None;
            let mut scheduled = None;
            let mut scheduled_iso = None;
            let mut start = None;
            let mut start_iso = None;
            let mut recurrence = None;
            let mut recurrence_label = None;
            let mut done_label = None;
            let mut cancelled_label = None;
            let mut priority = None;
            let mut reminder = None;
            let mut reminder_iso = None;
            let mut reminder_time = None;
            let mut reminder_alarm = None;
            let mut task_text = None;
            let mut task_id = None;
            let mut depends_on = None;
            let mut blocked = None;
            let mut ticks = Vec::new();

            if let Some(b) = parsed_block {
                if let Some(task) = &b.task {
                    // `parsed` is the index's, which can be older than the text (a file changed
                    // outside and not yet indexed): its words are then those of another line.
                    let line_as_parsed = b.raw.lines().next().map(str::trim);
                    if source_lines.get(entry.line).map(|line| line.trim()) == line_as_parsed {
                        task_text = Some(task.text.clone());
                    }
                    if let Some(due_spec) = task.due {
                        let due_text = format_human(&due_spec, locale, Some(today));
                        let is_overdue =
                            !matches!(task.status, TaskStatus::Done | TaskStatus::Cancelled)
                                && due_spec.date < today;
                        if is_overdue {
                            overdue = Some(true);
                            ticks.push(MarginTick {
                                kind: MarginTickKind::Overdue,
                                label: overdue_label(language).to_string(),
                                description: format!("{}: {due_text}", task.text),
                                target_id: None,
                            });
                        }
                        due = Some(due_text);
                        due_iso = Some(iso_date(due_spec.date));
                    }
                    if let Some(sched_spec) = task.scheduled {
                        scheduled = Some(format_human(&sched_spec, locale, Some(today)));
                        scheduled_iso = Some(iso_date(sched_spec.date));
                    }
                    if let Some(start_spec) = task.start {
                        start = Some(format_human(&start_spec, locale, Some(today)));
                        start_iso = Some(iso_date(start_spec.date));
                    }
                    if !task.recurrence.is_empty() {
                        recurrence = Some(task.recurrence.clone());
                        // A rule the parser does not know stays as written.
                        recurrence_label = Some(parse_recurrence(&task.recurrence).map_or_else(
                            || task.recurrence.clone(),
                            |rule| format_recurrence(&rule, locale),
                        ));
                    }
                    done_label = task
                        .done_date
                        .map(|date| format_human(&DateSpec::day(date), locale, Some(today)));
                    cancelled_label = task
                        .cancelled_date
                        .map(|date| format_human(&DateSpec::day(date), locale, Some(today)));
                    priority = match task.priority {
                        Priority::Highest | Priority::High => Some("a".to_string()),
                        Priority::Medium => Some("b".to_string()),
                        Priority::Low | Priority::Lowest => Some("c".to_string()),
                        Priority::None => None,
                    };
                    if !task.id.is_empty() {
                        task_id = Some(task.id.clone());
                    }
                    if !task.depends_on.is_empty() {
                        let is_blocked = task
                            .depends_on
                            .iter()
                            .any(|dep| !done_task_ids.contains(dep.as_str()));
                        depends_on = Some(task.depends_on.clone());
                        if is_blocked {
                            blocked = Some(true);
                        }
                    }
                }
                if let Some(rem) = b.reminders.first() {
                    let rem_label = match rem.at.time {
                        Some(t) if rem.at.date == today => clock_time(t),
                        _ => format_human(&rem.at, locale, Some(today)),
                    };
                    ticks.push(MarginTick {
                        kind: MarginTickKind::Reminder,
                        label: rem_label.clone(),
                        description: if rem.text.is_empty() {
                            display_text.clone()
                        } else {
                            rem.text.clone()
                        },
                        target_id: None,
                    });
                    reminder = Some(rem_label);
                    reminder_iso = Some(iso_date(rem.at.date));
                    reminder_time = rem.at.time.map(clock_time);
                    if rem.alarm {
                        reminder_alarm = Some(true);
                    }
                }
            }

            out.push(EditorBlock {
                id: format!("blk-{}", entry.uid),
                indent: u32::try_from(entry.depth).unwrap_or(u32::MAX),
                text: display_text,
                kind: Some(kind),
                list_marker,
                collapsed: if is_collapsed {
                    Some(true)
                } else if has_children {
                    Some(false)
                } else {
                    None
                },
                hidden_count,
                has_children: has_children.then_some(true),
                is_task,
                done,
                due,
                overdue,
                reminder,
                tags: (!tags.is_empty()).then_some(tags),
                links: (!links.is_empty()).then_some(links),
                ticks: (!ticks.is_empty()).then_some(ticks),
                block_id: (!entry.block_id.is_empty()).then(|| entry.block_id.clone()),
                task_status,
                task_text,
                priority,
                due_iso,
                scheduled,
                scheduled_iso,
                start,
                start_iso,
                recurrence,
                recurrence_label,
                done_label,
                cancelled_label,
                reminder_iso,
                reminder_time,
                reminder_alarm,
                task_id,
                depends_on,
                blocked,
                line: Some(entry.line),
            });
        }
        out
    }

    /// Extract outline headings (both top-level ATX headings and outliner `- ## Heading` bullets),
    /// falling back to the first 5 top-level blocks when no explicit headings exist.
    pub fn outline_headings(&self) -> Vec<OutlineHeading> {
        let mut headings = Vec::new();
        for i in 0..self.doc.count() {
            let entry = self.doc.at(i);
            if entry.kind == BlockKind::Frontmatter {
                continue;
            }
            if let Some((level, text)) = parse_heading_prefix(&entry.body) {
                headings.push(OutlineHeading {
                    id: format!("blk-{}", entry.uid),
                    level,
                    text,
                });
            }
        }
        if headings.is_empty() {
            for i in 0..self.doc.count() {
                let entry = self.doc.at(i);
                if entry.kind == BlockKind::Frontmatter || entry.depth != 0 {
                    continue;
                }
                let clean = match match_task_marker(&entry.body, 0) {
                    Some(m) => entry.body[m.content_start..].trim(),
                    None => entry.body.trim(),
                };
                if clean.is_empty() {
                    continue;
                }
                headings.push(OutlineHeading {
                    id: format!("blk-{}", entry.uid),
                    level: 2,
                    text: truncate_outline_fallback(clean, OUTLINE_FALLBACK_MAX_CHARS),
                });
                if headings.len() >= 5 {
                    break;
                }
            }
        }
        headings
    }

    /// `pasteMarkdown` (see [`EditorCommand::PasteMarkdown`]): the rules of the editor
    /// controller's `paste_text`, on the text the editor shows (after a task marker). `range` is
    /// in UTF-16 code units of `text`.
    fn paste_markdown(
        &mut self,
        block_id: &str,
        base_text: Option<&str>,
        text: &str,
        range: (usize, usize),
        markdown: &str,
        literal: bool,
    ) -> Result<CommandOutcome, RpcError> {
        let target = self
            .resolve_block_index(block_id)
            .ok_or_else(|| RpcError::not_found(format!("Block not found: {block_id}")))?;
        let before = self.doc.version();
        // The draft goes in first, as `updateBlock` puts it: a block changed meanwhile keeps its
        // text, and the draft, with the paste, becomes a block of its own below it.
        let uid = self.doc.at(target).uid;
        let idx = self.put_typed(target, text, base_text)?;
        let holder = self.doc.at(idx).uid;
        let kept_as = (holder != uid).then(|| format!("blk-{holder}"));
        // (The editor shows the block's own text after a paste.)
        self.typed.remove(&uid);
        // (The range is counted in the text as it was typed, and applies to what the block reads.)
        let reads = split_task_marker(&self.doc.at(idx).body).1;
        let place = |at: usize| place_in_reading(text, utf16_to_byte_offset(text, at), reads);
        let (from, to) = (place(range.0), place(range.1.max(range.0)));
        let (row, caret) = self.paste_into(idx, from, to, markdown, literal);
        let focus = EditorFocus {
            block_id: format!("blk-{}", self.doc.at(row).uid),
            offset: caret,
        };
        let changed = self.record_delta(&before);
        let mut outcome = self.finish_outcome(changed);
        outcome.draft_kept_as = kept_as;
        outcome.focus = Some(focus);
        Ok(outcome)
    }

    /// Puts `text`, which an editor holds for block `idx`, into the note; `base` is what the typing
    /// began from. Answers the row that holds the text.
    ///
    /// An editor holds a block's text as the block shows it, after its task marker. One that saved
    /// "TODO kup" (or "- [ ] kup" in a paragraph) and stays open still holds the marker, though.
    /// That text can come a second time (a Vim key, a lock, the app left with Home), and what is
    /// typed on begins from it: it goes over what the block was before that save ([`TypedText`]),
    /// or, where the shell remembers no such save (the note opened anew, the block moved in or out),
    /// over the block without the markers the editor holds.
    ///
    /// A block that reads otherwise than `base` by now, and not as typed either, was changed
    /// meanwhile (another program, a sync, another window). Neither text is written over the other:
    /// the block stays as it is and what was typed becomes a block of its own, after the block's
    /// subtree: the same kind of block, a task an open one.
    fn put_typed(&mut self, idx: usize, text: &str, base: Option<&str>) -> Result<usize, RpcError> {
        let uid = self.doc.at(idx).uid;
        let is_as_shown = {
            let shown = split_task_marker(&self.doc.at(idx).body).1;
            base.is_none_or(|base| base == shown)
        };
        if is_as_shown {
            // Fast path: the block matches `base` (or `base` is omitted), so `over` is the
            // block's current source and `was` is already `self.doc.at(idx)` — no `entry_as`
            // re-parse or `BlockEntry` clone needed.
            self.typed.remove(&uid);
            let (marker_len, shown_eq_text) = {
                let (marker, shown) = split_task_marker(&self.doc.at(idx).body);
                (marker.len(), shown == text)
            };
            if !shown_eq_text {
                let over = self.doc.block_source_arc(idx);
                let body = if match_task_marker(text, 0).is_none() {
                    let marker = &self.doc.at(idx).body[..marker_len];
                    after_marker(marker, text)
                } else {
                    text.to_owned()
                };
                self.doc.set_body(idx, &body);
                if self.doc.at(idx).uid != uid
                    || split_task_marker(&self.doc.at(idx).body).1 != text
                {
                    self.note_typed(uid, text, idx, over.to_string());
                }
            }
            return Ok(idx);
        }
        let entry = self.doc.at(idx).clone();
        let source = self.doc.block_source(idx).to_owned();
        let shown = split_task_marker(&entry.body).1;
        let last = self
            .typed
            .remove(&uid)
            .filter(|last| base == Some(last.text.as_str()) || text == last.text.as_str());
        // The row that still holds the last save.
        let held = last.as_ref().and_then(|last| {
            let row = self.doc.index_of_uid(last.block)?;
            (self.doc.block_source(row) == last.source).then_some(row)
        });
        let place = match (&last, held) {
            (Some(last), Some(row)) => Some((row, last.over.clone())),
            _ if base == Some(entry.body.as_str()) => Some((idx, entry.prefix.clone())),
            _ if base.is_some_and(|base| is_written_as(base, &source)) => {
                Some((idx, String::new()))
            }
            _ if text == shown || text == entry.body || is_written_as(text, &source) => {
                return Ok(idx);
            }
            _ => None,
        };
        if let Some((row, over)) = place {
            // A text without a task marker keeps the block's.
            let body = if match_task_marker(text, 0).is_none() {
                let was = self.doc.entry_as(idx, &over);
                after_marker(split_task_marker(&was.body).0, text)
            } else {
                text.to_owned()
            };
            self.doc.set_body_over(row, &over, &body);
            self.note_typed(uid, text, row, over);
            return Ok(row);
        }
        let was = last.map_or(entry, |last| self.doc.entry_as(idx, &last.over));
        let is_task = !split_task_marker(&was.body).0.is_empty();
        let body = format_new_block_body(text, is_task);
        let depth = self.doc.at(idx).depth;
        let list_item = was.kind == BlockKind::ListItem;
        let new = self
            .doc
            .insert_after(Some(idx), &body, depth, list_item)
            .focus
            .filter(|&row| row < self.doc.count())
            .ok_or_else(|| RpcError::internal("The typed text could not be placed"))?;
        let over = self.blank_source(new, &body, list_item, is_task);
        self.note_typed(uid, text, new, over);
        Ok(new)
    }

    /// The source of block `row`, just made of `body`, had nothing been typed into it: its list
    /// marker and that of an open task.
    fn blank_source(&self, row: usize, body: &str, list_item: bool, is_task: bool) -> String {
        if !list_item {
            return String::new();
        }
        let prefix = self.doc.at(row).prefix.as_str();
        // (Blanks at the start of the body are read as the list marker's.)
        let blanks = &body[..body.len() - body.trim_start_matches([' ', '\t']).len()];
        let marker = prefix.strip_suffix(blanks).unwrap_or(prefix);
        format!("{marker}{}", if is_task { "[ ] " } else { "" })
    }

    /// See [`TypedText`]: `text` was saved for the block `uid` into `row`, which was `over` before.
    fn note_typed(&mut self, uid: u64, text: &str, row: usize, over: String) {
        let entry = self.doc.at(row);
        if entry.uid == uid && split_task_marker(&entry.body).1 == text {
            self.typed.remove(&uid);
            return;
        }
        let typed = TypedText {
            text: text.to_owned(),
            block: entry.uid,
            over,
            source: self.doc.block_source(row).to_owned(),
        };
        self.typed.insert(uid, typed);
    }

    /// Takes the block out that a new one is made instead of ([`ReplacedBlock`]), unless it is gone
    /// or reads otherwise by now.
    fn take_out(&mut self, old: Option<&ReplacedBlock>) {
        if let Some(old) = old
            && let Some(idx) = self.resolve_block_index(&old.block_id)
            && split_task_marker(&self.doc.at(idx).body).1 == old.reads
        {
            self.doc.remove_lifting_children(idx);
        }
    }

    /// `insertBlockAfter` and `insertBlockBefore`.
    fn insert_block(
        &mut self,
        place: Place,
        text: Option<&str>,
        indent: Option<u32>,
        is_task: Option<bool>,
        paste: Option<&crate::protocol::BlockPaste>,
        mode: NoteMode,
    ) -> Result<CommandOutcome, RpcError> {
        let not_found = || RpcError::not_found(format!("Block not found: {}", place.beside));
        let beside = self.resolve_block_index(place.beside);
        let beside = self.doc.at(beside.ok_or_else(not_found)?).uid;
        let old = place.instead_of.map(|old| old.block_id.as_str());
        if old.and_then(|id| self.resolve_block_index(id)) == self.doc.index_of_uid(beside) {
            let detail = "A block cannot go beside the one it is made instead of";
            return Err(RpcError::invalid_params(detail));
        }
        let before = self.doc.version();
        self.take_out(place.instead_of);
        let idx = self.doc.index_of_uid(beside).ok_or_else(not_found)?;
        let depth = indent.map_or_else(
            || self.doc.at(idx).depth,
            |d| usize::try_from(d).unwrap_or(0),
        );
        let body = format_new_block_body(text.unwrap_or(""), is_task.unwrap_or(false));
        let list_item = mode == NoteMode::Outline
            || depth > 0
            || is_task.unwrap_or(false)
            || self.doc.at(idx).kind == BlockKind::ListItem;
        let placed = self
            .doc
            .insert_after(Some(idx), &body, depth, list_item)
            .focus;
        let focus = self.focus_new_block(placed, paste);
        let made = placed.filter(|&n| n < self.doc.count());
        let uid = made.map(|new| self.doc.at(new).uid);
        if place.above
            && let Some(new) = made
        {
            // Up over the block (and its subtree): the block itself is not touched.
            self.doc.move_up(new);
        }
        if paste.is_none()
            && let Some(uid) = uid
            && let Some(new) = self.doc.index_of_uid(uid)
        {
            let text = text.unwrap_or("");
            let over = self.blank_source(new, &body, list_item, is_task.unwrap_or(false));
            self.note_typed(uid, text, new, over);
        }
        let changed = self.record_delta(&before);
        let mut outcome = self.finish_outcome(changed);
        outcome.focus = focus;
        Ok(outcome)
    }

    /// Where the caret goes in the block just made (`row`): the end of its text, or where the
    /// `paste` into it says (`pasteMarkdown`'s rules, in the same undo step).
    fn focus_new_block(
        &mut self,
        row: Option<usize>,
        paste: Option<&crate::protocol::BlockPaste>,
    ) -> Option<EditorFocus> {
        let idx = row.filter(|&r| r < self.doc.count())?;
        let (_, shown) = split_task_marker(&self.doc.at(idx).body);
        let (row, offset) = match paste {
            Some(paste) => {
                let at = utf16_to_byte_offset(shown, paste.at);
                self.paste_into(idx, at, at, &paste.markdown, paste.plain.unwrap_or(false))
            }
            None => (idx, shown.encode_utf16().count()),
        };
        Some(EditorFocus {
            block_id: format!("blk-{}", self.doc.at(row).uid),
            offset,
        })
    }

    /// Paste `markdown` over `from..to` (bytes, snapped to characters) of the shown text of block
    /// `idx`. The block and caret (UTF-16 code units of its shown text) to edit next.
    fn paste_into(
        &mut self,
        idx: usize,
        from: usize,
        to: usize,
        markdown: &str,
        literal: bool,
    ) -> (usize, usize) {
        let entry = self.doc.at(idx).clone();
        let (marker, shown) = split_task_marker(&entry.body);
        let (marker, shown) = (marker.to_owned(), shown.to_owned());
        let from = snap_to_character(&shown, from.min(shown.len()));
        let to = from.max(snap_to_character(&shown, to.min(shown.len())));
        let whole = from == 0 && to == shown.len();
        let view = shape_of(&entry).view;
        // Between the fence lines of code written in a text block the text goes in as code.
        let text_block = matches!(view, BlockView::Text | BlockView::Heading)
            && !inside_own_fence(&entry.body, marker.len() + from, marker.len() + to);
        let mut markdown = markdown
            .replace("\r\n", "\n")
            .replace('\r', "\n")
            .trim_end_matches('\n')
            .to_owned();
        // One list item brings its text, not its marker ("- - one"). Pasted over the whole text
        // of a list item, a task or a code, table… item becomes that block; over the whole text
        // of a paragraph, the paragraph becomes that list item. A numbered item stays text:
        // "2025. rok" is more often text than a list.
        if text_block {
            let probe = BlockDocument::new(&markdown);
            if probe.count() == 1
                && probe.at(0).kind == BlockKind::ListItem
                && !probe
                    .at(0)
                    .prefix
                    .trim()
                    .starts_with(|c: char| c.is_ascii_digit())
            {
                let item = probe.at(0);
                let item_text = is_plain_text(item);
                if whole
                    && entry.kind == BlockKind::ListItem
                    && (item.task_status.is_some() || !item_text)
                {
                    self.doc.set_body(idx, &with_closed_fence(&item.body));
                    let row = self.doc.index_of_uid(entry.uid).unwrap_or(idx);
                    return (row, shown_len(self.doc.at(row)));
                }
                let becomes_item =
                    whole && entry.kind == BlockKind::Paragraph && view == BlockView::Text;
                // The dash is the list's marker only where the item starts: behind other text
                // ("Temp: - 5 degrees") it is part of what was written.
                if (from == 0 || !literal)
                    && !becomes_item
                    && (item_text || !markdown.contains('\n'))
                {
                    markdown = without_task_marker(item);
                }
            }
        }
        let paste_doc = BlockDocument::new(&markdown);
        // One block goes in as text — unless it is a code block, table… pasted between other text.
        // `key:: value` lines are text where they are pasted into the middle of a block: they
        // would split it, and they are page properties only at the top of a note.
        let properties_only = paste_doc.count() > 0
            && (0..paste_doc.count())
                .all(|k| shape_of(paste_doc.at(k)).view == BlockView::Frontmatter);
        let one_text_block = properties_only
            || (paste_doc.count() < 2
                && (paste_doc.is_empty() || is_plain_text(paste_doc.at(0)) || whole));
        if !markdown.contains('\n') || !text_block || one_text_block {
            let pasted = format!("{}{markdown}{}", &shown[..from], &shown[to..]);
            self.doc.set_body(idx, &after_marker(&marker, &pasted));
            let row = self.doc.index_of_uid(entry.uid).unwrap_or(idx);
            let now_shown = split_task_marker(&self.doc.at(row).body).1;
            // The caret after the paste; at the end when the block's text took another shape (a
            // paragraph that became a list item).
            let caret = if now_shown == pasted {
                byte_to_utf16_offset(now_shown, from + markdown.len())
            } else {
                shown_len(self.doc.at(row))
            };
            return (row, caret);
        }
        let prefix = &shown[..from];
        let suffix = shown[to..].to_owned();
        let first = paste_doc.at(0);
        // Only plain text joins the text around the caret: a code block, table, quote… glued to it
        // ("a```js", "```bc") would no longer be one.
        let join_first = prefix.is_empty() || is_plain_text(first);
        let first_text = if !join_first {
            prefix.to_owned()
        } else if prefix.is_empty()
            && marker.is_empty()
            && entry.kind == BlockKind::Paragraph
            && view == BlockView::Text
            && first.kind == BlockKind::ListItem
            && first.depth == 0
        {
            // A list pasted at the start of a paragraph: the paragraph becomes its first item.
            paste_doc.block_source(0).to_owned()
        } else if !marker.is_empty() && prefix.is_empty() {
            after_marker(&marker, &without_task_marker(first))
        } else {
            after_marker(&marker, &format!("{prefix}{}", first.body))
        };
        self.doc.set_body(idx, &first_text);
        let current = self.doc.index_of_uid(entry.uid).unwrap_or(idx);
        let anchor = self.doc.at(current);
        let base_depth = anchor.depth;
        let into_list = anchor.kind == BlockKind::ListItem;
        let first_depth = paste_doc.at(0).depth;
        let mut last = current;
        for k in usize::from(join_first)..paste_doc.count() {
            let e = paste_doc.at(k);
            let depth = base_depth + e.depth.saturating_sub(first_depth);
            let list_item = into_list || e.kind == BlockKind::ListItem;
            let body = with_closed_fence(&e.body);
            if let Some(f) = self
                .doc
                .insert_after(Some(last), &body, depth, list_item)
                .focus
                .filter(|&f| f < self.doc.count())
            {
                last = f;
            }
        }
        let mut caret = shown_len(self.doc.at(last));
        if !suffix.is_empty() {
            if is_plain_text(self.doc.at(last)) {
                let joined = format!("{}{suffix}", self.doc.at(last).body);
                self.doc.set_body(last, &joined);
            } else {
                let depth = self.doc.at(last).depth;
                if let Some(f) = self
                    .doc
                    .insert_after(Some(last), &suffix, depth, into_list)
                    .focus
                    .filter(|&f| f < self.doc.count())
                {
                    last = f;
                    caret = 0;
                }
            }
        }
        (last, caret)
    }

    /// Readies the block's mark for the core to change: a list item gets one, and a paragraph that
    /// reads as a task becomes the list item the core would make of it. (Its mark is not taken away
    /// first: "```", "# x" or "key:: x" left alone is a block of another kind, which takes none.)
    fn ready_for_task_mark(&mut self, idx: usize) {
        let entry = self.doc.at(idx);
        let is_item = entry.kind == BlockKind::ListItem;
        let text = split_task_marker(&entry.body).1;
        let body = match (is_item, match_task_marker(&entry.body, 0)) {
            (true, None) => format!("[ ] {text}"),
            (false, Some(m)) => format!("- [{}] {text}", status_char(m.status)),
            _ => return,
        };
        self.doc.set_body(idx, &body);
    }

    /// Readies the task markers of `idx` and the block above, whose texts are about to be joined.
    fn join_markers(&mut self, idx: usize) {
        // Avoid inserting a literal `[ ] ` marker in the middle of the previous block when merging
        // two task lines.
        if !self.doc.at(idx - 1).body.is_empty()
            && let Some(m) = match_task_marker(&self.doc.at(idx).body, 0)
        {
            let stripped = self.doc.at(idx).body[m.content_start..].to_string();
            self.doc.set_body(idx, &stripped);
        }
        // (An empty task whose line ends with its marker gets the blank before the text.)
        let (marker, shown) = split_task_marker(&self.doc.at(idx - 1).body);
        if shown.is_empty() && is_glued(marker, &self.doc.at(idx).body) {
            let above = format!("{marker} ");
            self.doc.set_body(idx - 1, &above);
        }
    }

    fn record_delta(&mut self, before: &brulion_markdown::Version) -> bool {
        let delta = self.doc.diff_from(before);
        if delta.is_empty() {
            return false;
        }
        self.undo_stack.push(delta);
        if self.undo_stack.len() > MAX_UNDO_HISTORY {
            self.undo_stack.remove(0);
        }
        self.redo_stack.clear();
        self.prune_gone();
        true
    }

    fn finish_outcome(&mut self, changed: bool) -> CommandOutcome {
        if !changed {
            return CommandOutcome {
                source_changed: false,
                source: self.last_synced_source.clone(),
                draft_kept_as: None,
                focus: None,
            };
        }
        let source = self.doc.text();
        self.last_synced_source = source.clone();
        CommandOutcome {
            source_changed: true,
            source,
            draft_kept_as: None,
            focus: None,
        }
    }

    /// Forgets what was kept for blocks that are gone.
    fn prune_gone(&mut self) {
        if self.collapsed.is_empty() && self.typed.is_empty() {
            return;
        }
        self.collapsed
            .retain(|&uid| self.doc.index_of_uid(uid).is_some());
        self.typed
            .retain(|&uid, _| self.doc.index_of_uid(uid).is_some());
    }

    /// Maps a 0-based gap index in the non-frontmatter `EditorBlock` list to a `BlockDocument` gap.
    fn visible_gap_to_doc_gap(&self, visible_gap: usize) -> usize {
        let mut seen = 0usize;
        for i in 0..self.doc.count() {
            if self.doc.at(i).kind == BlockKind::Frontmatter {
                continue;
            }
            if seen == visible_gap {
                return i;
            }
            seen += 1;
        }
        self.doc.count()
    }
}

fn task_status_label(status: TaskStatus, marker: &str) -> &'static str {
    let upper = marker.trim().to_ascii_uppercase();
    match upper.as_str() {
        "NOW" => "now",
        "WAITING" => "waiting",
        "LATER" => "later",
        "DOING" => "doing",
        "DONE" => "done",
        "CANCELLED" | "CANCELED" => "cancelled",
        "TODO" => "todo",
        _ => match status {
            TaskStatus::Todo => "todo",
            TaskStatus::Doing => "doing",
            TaskStatus::Done => "done",
            TaskStatus::Cancelled => "cancelled",
            TaskStatus::Deferred => "waiting",
        },
    }
}

/// Which blocks of a document re-read from a changed source are the blocks it had before, as
/// index pairs (old, new): the unchanged ones ([`match_blocks`]), and — between them — the
/// changed ones where they stand, the first with the first, while both sides have a block of the
/// same kind there. So a block whose text another program changed is still that block (its
/// editor stays open, its fold stays); a block the change removed has no pair, and one it added
/// is new.
fn kept_blocks(before: &[String], after: &[String]) -> Vec<(usize, usize)> {
    // `block_sources` starts each block with its kind.
    let kind = |source: &str| source.split('|').next().unwrap_or("").to_owned();
    let unchanged = match_blocks(before, after);
    let mut pairs = Vec::with_capacity(before.len().min(after.len()));
    let (mut old, mut new) = (0, 0);
    let ends = unchanged
        .iter()
        .copied()
        .map(Some)
        .chain(std::iter::once(None));
    for anchor in ends {
        let (old_end, new_end) = anchor.unwrap_or((before.len(), after.len()));
        while old < old_end && new < new_end && kind(&before[old]) == kind(&after[new]) {
            pairs.push((old, new));
            old += 1;
            new += 1;
        }
        if let Some(pair) = anchor {
            pairs.push(pair);
            (old, new) = (pair.0 + 1, pair.1 + 1);
        }
    }
    pairs
}

fn strip_completion_tokens(text: &str) -> String {
    let mut out = text.to_string();
    for kind in [TokenKind::Done, TokenKind::Cancelled] {
        for _ in 0..8 {
            let next = set_first_line_token(&out, kind, "", false);
            if next == out {
                break;
            }
            out = next;
        }
    }
    out
}

/// A block's body split into its task marker (`[ ] `, `TODO `; empty when none) and the text the
/// editor shows after it.
fn split_task_marker(body: &str) -> (&str, &str) {
    let at = match_task_marker(body, 0).map_or(0, |m| m.content_start);
    body.split_at(at)
}

/// Whether "NOW", "WAITING" or "LATER" before the text of such a block makes it a task.
fn takes_task_word(kind: BlockKind) -> bool {
    matches!(kind, BlockKind::ListItem | BlockKind::Paragraph)
}

/// Whether `text` written right behind a task's `marker` would take it along ("- [ ]kup"): an empty
/// task may have no blank there ("- [ ]", as another editor trims it).
fn is_glued(marker: &str, text: &str) -> bool {
    // (The end of a line is none: the mark ends at a blank or with the text, `match_task_marker`.)
    let is_blank = |c: char| c == ' ' || c == '\t';
    !marker.is_empty() && !marker.ends_with(is_blank) && text.starts_with(|c: char| !is_blank(c))
}

/// `text` after a task's `marker` (none: empty).
fn after_marker(marker: &str, text: &str) -> String {
    let blank = if is_glued(marker, text) { " " } else { "" };
    format!("{marker}{blank}{text}")
}

/// Whether `source` is what the note makes of `text` typed as a list item: with its own line breaks,
/// and with the number the item has in its list.
fn is_written_as(text: &str, source: &str) -> bool {
    let unnumbered = |line: &str| {
        let item = line.trim_start_matches([' ', '\t']);
        let rest = item.trim_start_matches(|c: char| c.is_ascii_digit());
        // ("1.5 kg" and "2026.12.24" are no items.)
        let is_number = rest.len() < item.len()
            && rest
                .strip_prefix(['.', ')'])
                .is_some_and(|text| text.starts_with([' ', '\t']));
        let blanks = &line[..line.len() - item.len()];
        if is_number {
            format!("{blanks}1{rest}")
        } else {
            line.to_owned()
        }
    };
    let as_typed = |text: &str| {
        let text = text.replace("\r\n", "\n");
        let (first, more) = text.split_once('\n').unwrap_or((&text, ""));
        (unnumbered(first), more.to_owned())
    };
    as_typed(text) == as_typed(source)
}

/// The place (bytes) in `reads`, the text a block shows, that is `at` in `typed`, the text as it was
/// typed: "TODO kup mleko" reads "kup mleko", and the lines after the first of "- a" lose the blanks
/// before them. What a line lost, it lost at its start. The window counts the same way before a split
/// (`placeInReading`, `web/src/shell/splitKeystrokeBuffer.ts`).
fn place_in_reading(typed: &str, at: usize, reads: &str) -> usize {
    let at = snap_to_character(typed, at.min(typed.len()));
    let (typed_lines, read_lines) = (typed.split('\n'), reads.split('\n'));
    if typed_lines.clone().count() != read_lines.clone().count() {
        return snap_to_character(reads, reads.len().saturating_sub(typed.len() - at));
    }
    let (mut typed_start, mut read_start) = (0, 0);
    for (typed_line, read_line) in typed_lines.zip(read_lines) {
        if at <= typed_start + typed_line.len() {
            let lost = typed_line.rfind(read_line).unwrap_or(0);
            let column = (at - typed_start).saturating_sub(lost).min(read_line.len());
            return read_start + snap_to_character(read_line, column);
        }
        typed_start += typed_line.len() + 1;
        read_start += read_line.len() + 1;
    }
    reads.len()
}

/// The length of a block's shown text in UTF-16 code units.
fn shown_len(entry: &brulion_markdown::BlockEntry) -> usize {
    let shown = split_task_marker(&entry.body).1;
    byte_to_utf16_offset(shown, shown.len())
}

fn is_plain_text(entry: &brulion_markdown::BlockEntry) -> bool {
    shape_of(entry).view == BlockView::Text
}

/// The body with its closing fence when a fence in it is not closed.
fn with_closed_fence(body: &str) -> String {
    let closing = missing_closing_fence(body);
    if closing.is_empty() {
        body.to_owned()
    } else {
        format!("{body}\n{closing}")
    }
}

/// Whether `from..to` (bytes) of `body` lies between the fence lines of code written in it.
fn inside_own_fence(body: &str, from: usize, to: usize) -> bool {
    let from = snap_to_character(body, from.min(body.len()));
    let to = snap_to_character(body, to.clamp(from, body.len())).max(from);
    missing_closing_fence(body).is_empty()
        && (!missing_closing_fence(&body[..from]).is_empty()
            || !missing_closing_fence(&body[to..]).is_empty())
}

/// `at`, or the end of its line when that is the closing line of code written in `body`: nothing
/// is cut inside of it.
fn behind_closing_line(body: &str, at: usize) -> usize {
    let at = snap_to_character(body, at.min(body.len()));
    let start = body[..at].rfind('\n').map_or(0, |i| i + 1);
    let end = body[at..].find('\n').map_or(body.len(), |i| at + i);
    let text_from = body.len() - split_task_marker(body).1.len();
    let is_open =
        |to: usize| to > text_from && !missing_closing_fence(&body[text_from..to]).is_empty();
    if at > start && is_open(start) && !is_open(end) {
        end
    } else {
        at
    }
}

/// `body` with a line break at `at`, when Enter there is one of code written in it, and the place
/// after it: between its fence lines, or behind an opening line at its end, which gets its closing
/// one. `None`: Enter is what it is in any text.
fn code_with_line_break(body: &str, at: usize) -> Option<(String, usize)> {
    // (A comment holds no code, whatever its lines look like.)
    if body.starts_with("%%") {
        return None;
    }
    let (mark, text) = split_task_marker(body);
    let at = snap_to_character(text, at.saturating_sub(mark.len()).min(text.len()));
    let (before, after) = text.split_at(at);
    let closing = missing_closing_fence(before);
    if closing.is_empty() {
        return None;
    }
    let line = before.rfind('\n').map_or(0, |i| i + 1);
    let is_opening_line = missing_closing_fence(&before[..line]).is_empty();
    let is_closed = missing_closing_fence(text).is_empty();
    let whole = if is_opening_line && !is_closed {
        // (In the middle of the line it is cut as a text, and a task "```" is one.)
        if !after.trim().is_empty() || (line == 0 && !mark.is_empty()) {
            return None;
        }
        format!("{before}\n\n{closing}")
    } else if is_closed {
        with_closed_fence(&format!("{before}\n{after}"))
    } else {
        format!("{before}\n{after}")
    };
    Some((format!("{mark}{whole}"), mark.len() + at + 1))
}

fn format_new_block_body(text: &str, is_task: bool) -> String {
    if is_task && match_task_marker(text, 0).is_none() {
        format!("[ ] {text}")
    } else {
        text.to_string()
    }
}

fn parse_heading_prefix(body: &str) -> Option<(u8, String)> {
    let first_line = body.lines().next().unwrap_or("").trim_start();
    let hashes = first_line.bytes().take_while(|&b| b == b'#').count();
    if !(1..=6).contains(&hashes) {
        return None;
    }
    let rest = &first_line[hashes..];
    if !rest.starts_with(' ') && !rest.starts_with('\t') {
        return None;
    }
    let text = rest.trim().trim_end_matches('#').trim();
    if text.is_empty() {
        return None;
    }
    let level = u8::try_from(hashes.clamp(1, 3)).unwrap_or(3);
    Some((level, text.to_string()))
}

const OUTLINE_FALLBACK_MAX_CHARS: usize = 64;
const OUTLINE_FALLBACK_MAX_RAW_CHARS: usize = 256;

struct InlineToken<'a> {
    raw: &'a str,
    visible_chars: usize,
    display_fallback: String,
}

/// Truncate a fallback outline line to at most `max_visible_chars` display characters without
/// splitting inline Markdown tokens (`{{c1::…}}`, `[[…]]`, `[label](url)`, `==…==`, `**…**`,
/// `` `…` ``, `$…$`, etc.) in half. Preserves complete tokens so the frontend outline renderer can
/// cleanly evaluate clozes and links; snaps cleanly before any token that would exceed the budget.
fn truncate_outline_fallback(text: &str, max_visible_chars: usize) -> String {
    let mut out = String::new();
    let mut visible_used = 0usize;
    let mut raw_used = 0usize;
    let mut truncated = false;
    let mut i = 0usize;

    while i < text.len() {
        if let Some(tok) = next_inline_markdown_token(text, i) {
            let tok_raw_chars = tok.raw.chars().count();
            if visible_used + tok.visible_chars <= max_visible_chars
                && raw_used + tok_raw_chars <= OUTLINE_FALLBACK_MAX_RAW_CHARS
            {
                out.push_str(tok.raw);
                visible_used += tok.visible_chars;
                raw_used += tok_raw_chars;
                i += tok.raw.len();
                continue;
            }

            if out.trim().is_empty() {
                if tok_raw_chars <= OUTLINE_FALLBACK_MAX_RAW_CHARS {
                    out.push_str(tok.raw);
                } else {
                    out.push_str(&truncate_chars(
                        tok.display_fallback.trim(),
                        max_visible_chars,
                    ));
                }
                return out;
            }

            truncated = true;
            break;
        }

        let Some(ch) = text[i..].chars().next() else {
            break;
        };
        if visible_used >= max_visible_chars || raw_used >= OUTLINE_FALLBACK_MAX_RAW_CHARS {
            truncated = true;
            break;
        }
        out.push(ch);
        visible_used += 1;
        raw_used += 1;
        i += ch.len_utf8();
    }

    if truncated {
        out.trim_end().to_string()
    } else {
        out
    }
}

fn next_inline_markdown_token(text: &str, start: usize) -> Option<InlineToken<'_>> {
    let rest = &text[start..];
    let line_end = rest.find(['\n', '\r']).unwrap_or(rest.len());
    let line = &rest[..line_end];
    if line.is_empty() {
        return None;
    }

    // Backslash escape (`\x`).
    if let Some(after) = line.strip_prefix('\\')
        && let Some(ch) = after.chars().next()
    {
        let raw = &line[..1 + ch.len_utf8()];
        return Some(InlineToken {
            raw,
            visible_chars: 1,
            display_fallback: ch.to_string(),
        });
    }

    // Inline code span (`` `...` ``).
    if line.starts_with('`')
        && let Some((raw, inner)) = match_code_span(line)
    {
        return Some(InlineToken {
            raw,
            visible_chars: inner.chars().count(),
            display_fallback: inner.to_string(),
        });
    }

    // Display math (`$$...$$`) and inline math (`$...$`).
    if let Some(after) = line.strip_prefix("$$") {
        if let Some(close) = after.find("$$")
            && close > 0
        {
            let inner = &after[..close];
            let raw = &line[..2 + close + 2];
            return Some(InlineToken {
                raw,
                visible_chars: inner.chars().count(),
                display_fallback: inner.to_string(),
            });
        }
    } else if line.starts_with('$')
        && let Some((raw, inner)) = match_inline_math(line)
    {
        return Some(InlineToken {
            raw,
            visible_chars: inner.chars().count(),
            display_fallback: inner.to_string(),
        });
    }

    // Tag-wikilink (`#[[...]]`), embed (`![[...]]`), and wikilink (`[[...]]`).
    let wiki_prefix = if line.starts_with("#[[") {
        Some((3usize, true))
    } else if line.starts_with("![[") {
        Some((3usize, false))
    } else if line.starts_with("[[") {
        Some((2usize, false))
    } else {
        None
    };
    if let Some((prefix_len, is_tag_link)) = wiki_prefix {
        let after = &line[prefix_len..];
        if let Some(close) = after.find("]]") {
            let inner = &after[..close];
            if !inner.is_empty() && !inner.contains("[[") {
                let raw = &line[..prefix_len + close + 2];
                let display = wikilink_display_text(inner, is_tag_link);
                return Some(InlineToken {
                    raw,
                    visible_chars: display.chars().count(),
                    display_fallback: display,
                });
            }
        }
    }

    // Curly token (`{{c1::answer::hint}}`, `{{2;;answer;;hint}}`, macros `{{embed ...}}`).
    if let Some(after) = line.strip_prefix("{{")
        && let Some(close) = after.find("}}")
    {
        let inner = &after[..close];
        if !inner.is_empty() && !inner.contains("{{") {
            let raw = &line[..2 + close + 2];
            let display = curly_display_text(inner);
            return Some(InlineToken {
                raw,
                visible_chars: display.chars().count(),
                display_fallback: display,
            });
        }
    }

    // Footnote reference (`[^id]`).
    if let Some(after) = line.strip_prefix("[^")
        && let Some(close) = after.find(']')
    {
        let id = &after[..close];
        let tail = &after[close + 1..];
        if !id.is_empty() && !id.chars().any(char::is_whitespace) && !tail.starts_with('(') {
            let raw = &line[..2 + close + 1];
            return Some(InlineToken {
                raw,
                visible_chars: raw.chars().count(),
                display_fallback: raw.to_string(),
            });
        }
    }

    // Markdown image / link (`![alt](url)`, `[label](url)`).
    if (line.starts_with("![") || line.starts_with('['))
        && let Some((raw, label)) = match_markdown_link(line)
    {
        return Some(InlineToken {
            raw,
            visible_chars: label.chars().count(),
            display_fallback: label.to_string(),
        });
    }

    // Delimited emphasis / highlight / strikethrough (`***`, `**`, `==`, `~~`, `__`).
    for delim in ["***", "**", "==", "~~", "__"] {
        if let Some(after) = line.strip_prefix(delim)
            && let Some(close) = find_closing_delim(after, delim)
            && close > 0
        {
            let inner = &after[..close];
            let raw = &line[..delim.len() + close + delim.len()];
            let display = if delim == "==" || delim == "**" {
                numbered_cloze_display(inner).unwrap_or_else(|| inner.to_string())
            } else {
                inner.to_string()
            };
            let visible_chars = inline_visible_len(&display, 1);
            return Some(InlineToken {
                raw,
                visible_chars,
                display_fallback: display,
            });
        }
    }

    // Single-asterisk italics (`*...*`), respecting word boundaries.
    if line.starts_with('*')
        && !line.starts_with("**")
        && let Some((raw, inner)) = match_single_star_italics(text, start, line)
    {
        let visible_chars = inline_visible_len(inner, 1);
        return Some(InlineToken {
            raw,
            visible_chars,
            display_fallback: inner.to_string(),
        });
    }

    None
}

fn match_code_span(line: &str) -> Option<(&str, &str)> {
    let ticks = line.bytes().take_while(|&b| b == b'`').count();
    if ticks == 0 {
        return None;
    }
    let bytes = line.as_bytes();
    let mut i = ticks;
    while i < bytes.len() {
        if bytes[i] == b'`' {
            let run_start = i;
            while i < bytes.len() && bytes[i] == b'`' {
                i += 1;
            }
            if i - run_start == ticks && run_start > ticks {
                return Some((&line[..i], &line[ticks..run_start]));
            }
        } else {
            i += 1;
        }
    }
    None
}

fn match_inline_math(line: &str) -> Option<(&str, &str)> {
    let after = line.strip_prefix('$')?;
    let first = after.chars().next()?;
    if first.is_whitespace() || first == '$' {
        return None;
    }
    let mut prev_ws = false;
    let mut chars = after.char_indices().peekable();
    while let Some((idx, ch)) = chars.next() {
        if ch == '\\' {
            prev_ws = false;
            chars.next();
            continue;
        }
        if ch == '$' && idx > 0 && !prev_ws {
            return Some((&line[..1 + idx + 1], &after[..idx]));
        }
        prev_ws = ch.is_whitespace();
    }
    None
}

fn match_markdown_link(line: &str) -> Option<(&str, &str)> {
    let prefix_len = if line.starts_with("![") {
        2
    } else if line.starts_with('[') {
        1
    } else {
        return None;
    };
    let after = &line[prefix_len..];
    let mut bracket_depth = 0usize;
    let mut label_end = None;
    let mut chars = after.char_indices().peekable();
    while let Some((idx, ch)) = chars.next() {
        if ch == '\\' {
            chars.next();
            continue;
        }
        if ch == '[' {
            bracket_depth += 1;
        } else if ch == ']' {
            if bracket_depth == 0 {
                label_end = Some(idx);
                break;
            }
            bracket_depth -= 1;
        }
    }
    let label_end = label_end?;
    let after_label = &after[label_end + 1..];
    let url_part = after_label.strip_prefix('(')?;
    let mut paren_depth = 0usize;
    let mut url_chars = url_part.char_indices().peekable();
    while let Some((idx, ch)) = url_chars.next() {
        if ch == '\\' {
            url_chars.next();
            continue;
        }
        if ch == '(' {
            paren_depth += 1;
        } else if ch == ')' {
            if paren_depth == 0 {
                let raw_end = prefix_len + label_end + 2 + idx + 1;
                return Some((&line[..raw_end], &after[..label_end]));
            }
            paren_depth -= 1;
        }
    }
    None
}

fn find_closing_delim(s: &str, delim: &str) -> Option<usize> {
    let mut i = 0usize;
    while i < s.len() {
        let rest = &s[i..];
        if let Some(after_bs) = rest.strip_prefix('\\')
            && let Some(ch) = after_bs.chars().next()
        {
            i += 1 + ch.len_utf8();
            continue;
        }
        if rest.starts_with('`')
            && let Some((span, _)) = match_code_span(rest)
        {
            i += span.len();
            continue;
        }
        if rest.starts_with(delim) {
            return Some(i);
        }
        let ch = rest.chars().next()?;
        i += ch.len_utf8();
    }
    None
}

fn match_single_star_italics<'a>(
    text: &'a str,
    start: usize,
    line: &'a str,
) -> Option<(&'a str, &'a str)> {
    if let Some(prev) = text[..start].chars().next_back()
        && (prev.is_alphanumeric() || prev == '*')
    {
        return None;
    }
    let after = &line[1..];
    let first = after.chars().next()?;
    if first.is_whitespace() || first == '*' {
        return None;
    }
    let mut i = 0usize;
    let mut prev_ws = false;
    while i < after.len() {
        let rest = &after[i..];
        if let Some(after_bs) = rest.strip_prefix('\\')
            && let Some(ch) = after_bs.chars().next()
        {
            prev_ws = false;
            i += 1 + ch.len_utf8();
            continue;
        }
        if rest.starts_with('`')
            && let Some((span, _)) = match_code_span(rest)
        {
            prev_ws = false;
            i += span.len();
            continue;
        }
        if rest.starts_with('*') && !rest.starts_with("**") && i > 0 && !prev_ws {
            let next_ch = rest[1..].chars().next();
            if !next_ch.is_some_and(|c| c.is_alphanumeric() || c == '*') {
                return Some((&line[..1 + i + 1], &after[..i]));
            }
        }
        let ch = rest.chars().next()?;
        prev_ws = ch.is_whitespace();
        i += ch.len_utf8();
    }
    None
}

fn wikilink_display_text(inner: &str, is_tag_link: bool) -> String {
    if is_tag_link {
        return format!("#{inner}");
    }
    if let Some((target, alias)) = inner.split_once('|') {
        let alias = alias.trim();
        if !alias.is_empty() {
            return alias.to_string();
        }
        return target.trim().to_string();
    }
    if let Some((target, rest)) = inner.split_once('#') {
        let target = target.trim();
        let heading = rest.trim_start_matches('^').trim();
        if !target.is_empty() && !heading.is_empty() {
            return format!("{target} › {heading}");
        }
        return if target.is_empty() {
            heading.to_string()
        } else {
            target.to_string()
        };
    }
    inner.trim().to_string()
}

fn curly_display_text(inner: &str) -> String {
    // Anki cloze: `c1::answer[::hint]` / `1::answer[::hint]` / `C12::answer[::hint]`.
    let rest_after_c = inner
        .strip_prefix('c')
        .or_else(|| inner.strip_prefix('C'))
        .unwrap_or(inner);
    let digits = rest_after_c
        .bytes()
        .take_while(|b| b.is_ascii_digit())
        .count();
    if digits > 0
        && let Some(after_sep) = rest_after_c[digits..].strip_prefix("::")
    {
        let answer = after_sep.split_once("::").map_or(after_sep, |(ans, _)| ans);
        if !answer.trim().is_empty() {
            return answer.to_string();
        }
    }

    // Numbered/hinted curly cloze (`2;;answer;;hint`), excluding Logseq's `{{cloze ...}}`.
    if !inner.starts_with("cloze ")
        && !inner.starts_with("cloze:")
        && let Some(answer) = numbered_cloze_display(inner)
    {
        return answer;
    }

    inner.to_string()
}

fn numbered_cloze_display(inner: &str) -> Option<String> {
    if !inner.contains(";;") {
        return None;
    }
    let digits = inner.bytes().take_while(|b| b.is_ascii_digit()).count();
    let rest = if digits > 0 {
        inner[digits..].strip_prefix(";;").unwrap_or(inner)
    } else {
        inner
    };
    let answer = rest.split_once(";;").map_or(rest, |(ans, _)| ans);
    if answer.trim().is_empty() {
        None
    } else {
        Some(answer.to_string())
    }
}

fn inline_visible_len(text: &str, depth: usize) -> usize {
    if depth == 0 {
        return text.chars().count();
    }
    let mut total = 0usize;
    let mut i = 0usize;
    while i < text.len() {
        if let Some(tok) = next_inline_markdown_token(text, i) {
            total += inline_visible_len(&tok.display_fallback, depth - 1);
            i += tok.raw.len();
        } else if let Some(ch) = text[i..].chars().next() {
            total += 1;
            i += ch.len_utf8();
        } else {
            break;
        }
    }
    total
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    text.chars().take(max_chars).collect()
}

fn overdue_label(language: UiLanguage) -> &'static str {
    match language {
        UiLanguage::Pl => "zaległe",
        UiLanguage::En => "overdue",
        UiLanguage::De => "überfällig",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use brulion_markdown::{VaultConfig, parse_note};

    #[test]
    fn a_task_block_names_its_rule_and_its_done_date_in_the_ui_language() {
        let today = Date::new(2026, 12, 13).expect("valid date");
        let session = PageEditorSession::from_source(
            "- [ ] Opłacić czynsz 📅 2026-12-20 🔁 every month on the 10th\n\
             - [x] Zrobić zakupy na święta ✅ 2026-12-12\n\
             - [-] Kupić okap ❌ 2026-12-01\n\
             - zwykły blok: zażółć gęślą jaźń\n",
        );
        let cfg = VaultConfig::default();
        let parsed = parse_note(
            "test.md",
            &session.doc.text(),
            &cfg,
            &brulion_dates::TimeZone::UTC,
        );

        let pl = session.to_editor_blocks(Some(&parsed), today, UiLanguage::Pl);
        // The rule stays canonical for the editors of the token; its label is the UI's.
        assert_eq!(pl[0].recurrence.as_deref(), Some("every month on the 10th"));
        assert_eq!(pl[0].recurrence_label.as_deref(), Some("co miesiąc 10."));
        assert_eq!(pl[0].done_label, None);
        assert_eq!(pl[0].cancelled_label, None);
        assert_eq!(pl[1].done_label.as_deref(), Some("wczoraj"));
        assert_eq!(pl[1].recurrence_label, None);
        assert_eq!(pl[2].cancelled_label.as_deref(), Some("wt 1 gru"));
        assert_eq!(pl[3].recurrence_label, None);
        assert_eq!(pl[3].done_label, None);

        let en = session.to_editor_blocks(Some(&parsed), today, UiLanguage::En);
        assert_eq!(
            en[0].recurrence_label.as_deref(),
            Some("every month on the 10th")
        );
        assert_eq!(en[1].done_label.as_deref(), Some("yesterday"));
    }

    #[test]
    fn a_change_from_outside_keeps_the_ids_of_the_blocks_it_left_alone() {
        let today = Date::new(2026, 12, 9).expect("valid date");
        let mut session =
            PageEditorSession::from_source("- pierwszy blok\n- drugi blok\n  - dziecko\n");
        let ids = |s: &PageEditorSession| -> Vec<(String, String)> {
            s.to_editor_blocks(None, today, UiLanguage::Pl)
                .into_iter()
                .map(|b| (b.text, b.id))
                .collect()
        };
        let before = ids(&session);
        session.sync_from_source(
            "- pierwszy blok z dysku\n- nowy z dysku\n- drugi blok\n  - dziecko\n- ostatni\n",
        );
        let after = ids(&session);
        assert_eq!(after.len(), 5);
        // The blocks the change left alone are the same blocks, and so is the one it changed
        // where it stood; the ones it added are new.
        assert_eq!(after[2], before[1]);
        assert_eq!(after[3], before[2]);
        assert_eq!(after[0].0, "pierwszy blok z dysku");
        assert_eq!(after[0].1, before[0].1);
        let old: HashSet<&String> = before.iter().map(|(_, id)| id).collect();
        for (text, id) in [&after[1], &after[4]] {
            assert!(!old.contains(id), "{text} kept an old id");
        }
        // The same text again changes nothing.
        session.sync_from_source(
            "- pierwszy blok z dysku\n- nowy z dysku\n- drugi blok\n  - dziecko\n- ostatni\n",
        );
        assert_eq!(ids(&session), after);
    }

    #[test]
    fn a_block_changed_where_it_stands_is_the_same_block_and_a_removed_one_is_gone() {
        let today = Date::new(2026, 12, 9).expect("valid date");
        let ids = |s: &PageEditorSession| -> Vec<(String, String)> {
            s.to_editor_blocks(None, today, UiLanguage::Pl)
                .into_iter()
                .map(|b| (b.text, b.id))
                .collect()
        };
        let source = "# Tytuł\n\n- pierwszy\n- drugi\n  - dziecko\n- trzeci\n";

        // Every line changed: block for block they are the blocks that were there.
        let mut session = PageEditorSession::from_source(source);
        let before = ids(&session);
        session.sync_from_source(
            "# Tytuł zmieniony\n\n- pierwszy: żółw\n- drugi z dysku\n  - dziecko z dysku\n- trzeci z dysku\n",
        );
        let after = ids(&session);
        assert_eq!(
            after.iter().map(|(_, id)| id).collect::<Vec<_>>(),
            before.iter().map(|(_, id)| id).collect::<Vec<_>>()
        );
        assert_eq!(after[2].0, "drugi z dysku");

        // A block changed and another put right after it: the changed one is the old block, the
        // added one is new, the ones after are themselves.
        let mut session = PageEditorSession::from_source(source);
        let before = ids(&session);
        session.sync_from_source(
            "# Tytuł\n\n- pierwszy\n- drugi z dysku\n- wstawiony\n  - dziecko\n- trzeci\n",
        );
        let after = ids(&session);
        assert_eq!(after[2], ("drugi z dysku".to_string(), before[2].1.clone()));
        assert!(!before.iter().any(|(_, id)| *id == after[3].1), "wstawiony");
        assert_eq!(after[5], before[4]);

        // A block removed: it has no heir among the ones that stay, which are themselves.
        let mut session = PageEditorSession::from_source(source);
        let before = ids(&session);
        session.sync_from_source("# Tytuł\n\n- pierwszy\n- trzeci\n");
        let after = ids(&session);
        assert_eq!(
            after,
            vec![before[0].clone(), before[1].clone(), before[4].clone()]
        );

        // A list item is not taken for the heading that replaced it.
        let mut session = PageEditorSession::from_source("- punkt\n- drugi\n");
        let before = ids(&session);
        session.sync_from_source("## Nagłówek\n\n- drugi\n");
        let after = ids(&session);
        assert_eq!(after[1], before[1]);
        assert_ne!(after[0].1, before[0].1);
    }

    #[test]
    fn typing_into_a_block_that_changed_meanwhile_is_kept_beside_it() {
        let today = Date::new(2026, 12, 9).expect("valid date");
        let mut session = PageEditorSession::from_source(
            "- pierwszy\n- [ ] drugi 📅 2026-12-10\n  - dziecko\n- trzeci\n",
        );
        let blocks = session.to_editor_blocks(None, today, UiLanguage::Pl);
        let second = blocks[1].clone();
        assert_eq!(second.text, "drugi 📅 2026-12-10");

        // Another program ticks the task while its text is being typed into.
        session.sync_from_source(
            "- pierwszy\n- [x] drugi 📅 2026-12-10 ✅ 2026-12-09\n  - dziecko\n- trzeci\n",
        );
        let update = |text: &str, base: Option<&str>| EditorCommand::UpdateBlock {
            block_id: second.id.clone(),
            text: text.to_string(),
            base_text: base.map(str::to_string),
        };
        let outcome = session
            .apply_command(
                &update("drugi — moje żółte 📅 2026-12-10", Some(&second.text)),
                NoteMode::Outline,
                today,
            )
            .unwrap();
        // Both are there: the block as the other program left it, with its child, and below
        // them what was typed, a task of its own, not done.
        assert_eq!(
            outcome.source,
            "- pierwszy\n- [x] drugi 📅 2026-12-10 ✅ 2026-12-09\n  - dziecko\n- [ ] drugi — moje żółte 📅 2026-12-10\n- trzeci\n"
        );
        assert!(outcome.source_changed);
        let after = session.to_editor_blocks(None, today, UiLanguage::Pl);
        assert_eq!(outcome.draft_kept_as.as_deref(), Some(after[3].id.as_str()));
        assert_eq!(after[1].id, second.id);

        // One undo takes the kept block away again; the other program's change stays.
        let undone = session
            .apply_command(&EditorCommand::Undo, NoteMode::Outline, today)
            .unwrap();
        assert_eq!(
            undone.source,
            "- pierwszy\n- [x] drugi 📅 2026-12-10 ✅ 2026-12-09\n  - dziecko\n- trzeci\n"
        );

        // The block as the typing began, or already what was typed: an ordinary update.
        let shown = "drugi 📅 2026-12-10 ✅ 2026-12-09";
        let plain = session
            .apply_command(
                &update("drugi poprawiony", Some(shown)),
                NoteMode::Outline,
                today,
            )
            .unwrap();
        assert_eq!(plain.draft_kept_as, None);
        assert!(plain.source.contains("- [x] drugi poprawiony\n"));
        let again = session
            .apply_command(
                &update("drugi poprawiony", Some("coś zupełnie innego")),
                NoteMode::Outline,
                today,
            )
            .unwrap();
        assert_eq!(again.draft_kept_as, None);
        assert!(!again.source_changed);

        // Without the text the typing began from the update is what it always was.
        let forced = session
            .apply_command(&update("drugi nadpisany", None), NoteMode::Outline, today)
            .unwrap();
        assert_eq!(forced.draft_kept_as, None);
        assert!(forced.source.contains("- [x] drugi nadpisany\n"));
    }

    /// The text a block shows, saved or pasted into, takes nothing of its marker.
    #[test]
    fn a_text_as_the_block_shows_it_leaves_the_block_as_it_is() {
        let today = Date::new(2026, 12, 23).expect("valid date");
        for (note, shown) in [
            ("- TODO żółw\n", "żółw"),
            ("- [x] TODO żółw\n", "TODO żółw"),
        ] {
            for base in [None, Some(shown), Some("coś innego")] {
                let mut session = PageEditorSession::from_source(note);
                let block = session.to_editor_blocks(None, today, UiLanguage::Pl)[0].clone();
                assert_eq!(block.text, shown);
                let command = EditorCommand::UpdateBlock {
                    block_id: block.id.clone(),
                    text: shown.to_string(),
                    base_text: base.map(str::to_string),
                };
                let saved = session
                    .apply_command(&command, NoteMode::Outline, today)
                    .unwrap();
                assert_eq!(saved.source, note);
                assert_eq!(saved.draft_kept_as, None);
                let end = shown.encode_utf16().count();
                let pasted = session
                    .paste_markdown(&block.id, base, shown, (end, end), " i ryba", false)
                    .unwrap();
                assert_eq!(pasted.source, note.replace("żółw", "żółw i ryba"));
            }
        }
    }

    /// An editor that stays open after a save holds the text as it was typed, with its marker.
    #[test]
    fn a_text_with_a_marker_that_comes_again_is_in_the_note_once() {
        let today = Date::new(2026, 12, 23).expect("valid date");
        for (note, mode, typed, saved) in [
            ("- drugi\n", NoteMode::Outline, "TODO żółw", "- TODO żółw\n"),
            ("- drugi\n", NoteMode::Outline, "[ ] żółw", "- [ ] żółw\n"),
            ("- drugi\n", NoteMode::Outline, "DONE żółw", "- DONE żółw\n"),
            ("- drugi\n", NoteMode::Outline, "żółw", "- żółw\n"),
            ("- drugi\n", NoteMode::Outline, "## żółw", "- ## żółw\n"),
            (
                "- [ ] drugi\n",
                NoteMode::Outline,
                "[x] żółw",
                "- [x] żółw\n",
            ),
            ("drugi\n", NoteMode::Document, "TODO żółw", "TODO żółw\n"),
            ("drugi\n", NoteMode::Document, "- [ ] żółw", "- [ ] żółw\n"),
            ("drugi\n", NoteMode::Document, "- żółw", "- żółw\n"),
            ("drugi\n", NoteMode::Document, "## żółw", "## żółw\n"),
            ("drugi\n", NoteMode::Document, "> żółw", "> żółw\n"),
        ] {
            // The base of the second save: the text before the first one (the editor was not told
            // yet), the text saved, or another one still.
            for base in ["drugi", typed, "coś innego"] {
                let mut session = PageEditorSession::from_source(note);
                let id = session.to_editor_blocks(None, today, UiLanguage::Pl)[0]
                    .id
                    .clone();
                let mut save = |text: &str, base: &str| {
                    let command = EditorCommand::UpdateBlock {
                        block_id: id.clone(),
                        text: text.to_string(),
                        base_text: Some(base.to_string()),
                    };
                    session.apply_command(&command, mode, today).unwrap()
                };
                let first = save(typed, "drugi");
                assert_eq!(first.source, saved, "{typed:?}");
                let again = save(typed, base);
                assert_eq!(again.source, saved, "{typed:?} again, from {base:?}");
                assert_eq!(again.draft_kept_as, None, "{typed:?} again, from {base:?}");
                assert!(!again.source_changed, "{typed:?} again, from {base:?}");
                // Typed on from the text saved.
                let longer = save(&format!("{typed} i ryba"), typed);
                assert_eq!(longer.source, saved.replace("żółw", "żółw i ryba"));
                assert_eq!(longer.draft_kept_as, None, "{typed:?} typed on");
            }
        }
    }

    #[test]
    fn typing_on_from_a_text_with_a_marker_is_kept_beside_a_block_changed_meanwhile() {
        let today = Date::new(2026, 12, 23).expect("valid date");
        for (changed, kept) in [
            ("- TODO kot\n", "- TODO kot\n- TODO żółw i ryba\n"),
            ("- DONE żółw\n", "- DONE żółw\n- TODO żółw i ryba\n"),
        ] {
            let mut session = PageEditorSession::from_source("- TODO żółw\n");
            let id = session.to_editor_blocks(None, today, UiLanguage::Pl)[0]
                .id
                .clone();
            session.sync_from_source(changed);
            let command = EditorCommand::UpdateBlock {
                block_id: id,
                text: "TODO żółw i ryba".to_string(),
                base_text: Some("TODO żółw".to_string()),
            };
            let outcome = session
                .apply_command(&command, NoteMode::Outline, today)
                .unwrap();
            assert_eq!(outcome.source, kept);
            assert!(outcome.draft_kept_as.is_some());
        }
    }

    #[test]
    fn a_paste_into_a_text_with_a_marker_that_was_saved_is_in_the_note_once() {
        let today = Date::new(2026, 12, 23).expect("valid date");
        for base in ["", "TODO żółw"] {
            let mut session = PageEditorSession::from_source("- TODO żółw\n");
            let id = session.to_editor_blocks(None, today, UiLanguage::Pl)[0]
                .id
                .clone();
            let outcome = session
                .paste_markdown(&id, Some(base), "TODO żółw", (9, 9), " i ryba", false)
                .unwrap();
            assert_eq!(outcome.source, "- TODO żółw i ryba\n");
            assert_eq!(outcome.draft_kept_as, None);
        }
    }

    /// Enter and a paste cut a text where the caret is in it, not that many letters after its marker.
    #[test]
    fn a_text_just_typed_with_a_marker_is_cut_where_the_caret_is() {
        let today = Date::new(2026, 12, 24).expect("valid date");
        for (note, mode, marker, line, next) in [
            ("- drugi\n", NoteMode::Outline, "", "- ", "- "),
            (
                "- drugi\n",
                NoteMode::Outline,
                "TODO ",
                "- TODO ",
                "- TODO ",
            ),
            ("- drugi\n", NoteMode::Outline, "[ ] ", "- [ ] ", "- [ ] "),
            ("drugi\n", NoteMode::Document, "- [ ] ", "- [ ] ", "- [ ] "),
            ("drugi\n", NoteMode::Document, "- ", "- ", "- "),
        ] {
            let typed = format!("{marker}kup żółte 🍎 mleko");
            for at in 0..=typed.encode_utf16().count() {
                let mut session = PageEditorSession::from_source(note);
                let id = id_of(&session, "drugi");
                let (head, tail) = typed.split_at(utf16_to_byte_offset(&typed, at));
                // (In the marker it is before the text; in the middle of a pair, before it.)
                let head = head.get(marker.len()..).unwrap_or("");
                let tail = if head.is_empty() {
                    &typed[marker.len()..]
                } else {
                    tail
                };

                let pasted = session
                    .paste_markdown(&id, Some("drugi"), &typed, (at, at), "X", true)
                    .unwrap();
                assert_eq!(
                    pasted.source,
                    format!("{line}{head}X{tail}\n"),
                    "{typed:?} at {at}"
                );
                let focus = pasted.focus.expect("the caret after the paste");
                assert_eq!(focus.offset, head.encode_utf16().count() + 1);

                // The window saves the text first, and counts in what the block reads then.
                let mut session = PageEditorSession::from_source(note);
                let id = id_of(&session, "drugi");
                run(&mut session, mode, &[update(&id, &typed, "drugi")]);
                let reads = &typed[marker.len()..];
                let place = place_in_reading(&typed, utf16_to_byte_offset(&typed, at), reads);
                let split = EditorCommand::SplitBlock {
                    block_id: id,
                    offset: byte_to_utf16_offset(reads, place),
                };
                let outcome = session.apply_command(&split, mode, today).unwrap();
                let tail = if next.trim() == "-" {
                    tail
                } else {
                    tail.trim_start()
                };
                if head.is_empty() {
                    assert_eq!(outcome.source, format!("{next}\n{line}{reads}\n"));
                } else {
                    assert_eq!(
                        outcome.source,
                        format!("{line}{head}\n{next}{tail}\n"),
                        "{typed:?} at {at}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_paste_into_the_second_line_of_an_item_typed_into_a_paragraph_is_there() {
        let mut session = PageEditorSession::from_source("akapit\r\n");
        let id = id_of(&session, "akapit");
        let typed = "- kup\n  drugi wiersz";
        let at = "- kup\n  drugi".encode_utf16().count();
        let outcome = session
            .paste_markdown(&id, Some("akapit"), typed, (at, at), " żółty", true)
            .unwrap();
        assert_eq!(outcome.source, "- kup\r\n  drugi żółty wiersz\r\n");
    }

    /// "- [ ]" with nothing after it, as an editor that trims lines leaves it, or "TODO" and Esc.
    #[test]
    fn an_empty_task_without_a_blank_stays_a_task() {
        for marker in ["[ ]", "[x]", "[/]", "TODO", "DOING", "DONE", "LATER", "NOW"] {
            for eol in ["\n", "\r\n"] {
                let note = format!("- {marker}{eol}- ryba{eol}");
                let open = || {
                    let session = PageEditorSession::from_source(&note);
                    let id = id_of(&session, "");
                    (session, id)
                };
                let (mut session, id) = open();
                let outcome = run(&mut session, NoteMode::Outline, &[update(&id, "żółw", "")]);
                let task = format!("- {marker} żółw{eol}- ryba{eol}");
                assert_eq!(outcome.source, task);
                // Emptied again and typed into anew.
                let again = [update(&id, "", "żółw"), update(&id, "żółw", "")];
                assert_eq!(run(&mut session, NoteMode::Outline, &again).source, task);

                for (markdown, expected) in [
                    ("żółw", task.clone()),
                    (
                        "- żółw\n- gęś",
                        format!("- {marker} żółw{eol}- gęś{eol}- ryba{eol}"),
                    ),
                ] {
                    let (mut session, id) = open();
                    let outcome = session
                        .paste_markdown(&id, Some(""), "", (0, 0), markdown, true)
                        .unwrap();
                    assert_eq!(outcome.source, expected);
                }

                // The next block joined to it.
                let (mut session, _) = open();
                let join = EditorCommand::MergeWithPrevious {
                    block_id: id_of(&session, "ryba"),
                };
                let outcome = run(
                    &mut session,
                    NoteMode::Outline,
                    &[join, EditorCommand::Undo],
                );
                assert_eq!(outcome.source, note, "one step of the undo");
                let outcome = run(&mut session, NoteMode::Outline, &[EditorCommand::Redo]);
                assert_eq!(outcome.source, format!("- {marker} ryba{eol}"));
            }
        }
    }

    #[test]
    fn a_line_break_typed_first_into_an_empty_task_leaves_its_mark_a_mark() {
        for note in ["- [ ]\n", "- TODO\r\n"] {
            let mut session = PageEditorSession::from_source(note);
            let id = id_of(&session, "");
            let typed = [update(&id, "\ndrugi wiersz", "")];
            let outcome = run(&mut session, NoteMode::Outline, &typed);
            let mark = note.trim_end();
            let eol = &note[mark.len()..];
            assert_eq!(outcome.source, format!("{mark} {eol}  drugi wiersz{eol}"));
            id_of(&session, "\ndrugi wiersz");
        }
    }

    /// A number at the start of a text is no list item's: with another one it is another text.
    #[test]
    fn a_text_that_starts_with_a_number_is_not_written_over_one_with_another() {
        for (mine, theirs) in [
            ("1.5 kg", "2.5 kg"),
            ("2025.12.24 spotkanie", "2026.12.24 spotkanie"),
            ("1)żółw", "2)żółw"),
        ] {
            let mut session = PageEditorSession::from_source(&format!("{mine}\n"));
            let id = id_of(&session, mine);
            session.sync_from_source(&format!("{theirs}\n"));
            let mode = NoteMode::Document;
            let typed = update(&id, &format!("{mine}!"), mine);
            let outcome = run(&mut session, mode, &[typed]);
            assert_eq!(outcome.source, format!("{theirs}\n\n{mine}!\n"));
            assert!(outcome.draft_kept_as.is_some());
            // And a text that only looks saved is not dropped.
            let mut session = PageEditorSession::from_source(&format!("{theirs}\n"));
            let id = id_of(&session, theirs);
            let outcome = run(&mut session, mode, &[update(&id, mine, "coś innego")]);
            assert_eq!(outcome.source, format!("{theirs}\n\n{mine}\n"));
        }
    }

    /// The editor stayed open while the shell forgot what it had saved (the note opened anew).
    #[test]
    fn a_list_item_typed_into_a_paragraph_and_saved_again_after_that_is_there_once() {
        for (note, typed, saved) in [
            (
                "akapit\r\n",
                "- [ ] kup\n  mleko",
                "- [ ] kup\r\n  mleko\r\n",
            ),
            ("akapit\n", "- [ ] kup\n  mleko", "- [ ] kup\n  mleko\n"),
            ("akapit\r\n", "[ ] kup\n mleko", "[ ] kup\r\n mleko\r\n"),
            (
                "1. jeden\n2. dwa\n\nakapit\n",
                "7. kup",
                "1. jeden\n2. dwa\n\n3. kup\n",
            ),
            (
                "1. jeden\r\n2. dwa\r\n\r\nakapit\r\n",
                "1. kup\n   mleko",
                "1. jeden\r\n2. dwa\r\n\r\n3. kup\r\n   mleko\r\n",
            ),
        ] {
            for base in [typed, "akapit", "coś innego"] {
                let mut session = PageEditorSession::from_source(note);
                let id = id_of(&session, "akapit");
                let first = run(
                    &mut session,
                    NoteMode::Document,
                    &[update(&id, typed, "akapit")],
                );
                assert_eq!(first.source, saved);
                session.typed.clear();
                let again = run(
                    &mut session,
                    NoteMode::Document,
                    &[update(&id, typed, base)],
                );
                assert_eq!(again.source, saved, "{typed:?} again, from {base:?}");
                assert_eq!(again.draft_kept_as, None);
                // Typed on.
                let longer = update(&id, &format!("{typed} i chleb"), typed);
                let outcome = run(&mut session, NoteMode::Document, &[longer]);
                let eol = if note.contains('\r') { "\r\n" } else { "\n" };
                let expected = format!("{} i chleb{eol}", saved.strip_suffix(eol).unwrap());
                assert_eq!(outcome.source, expected);
                assert_eq!(outcome.draft_kept_as, None);
            }
        }
        // Another item is another text, and nothing is written over it.
        let mut session = PageEditorSession::from_source("3. gęś\n");
        let id = id_of(&session, "gęś");
        let outcome = run(
            &mut session,
            NoteMode::Document,
            &[update(&id, "1. żółw", "1. żółw")],
        );
        assert!(outcome.source.starts_with("3. gęś\n"), "{}", outcome.source);
        assert!(outcome.draft_kept_as.is_some());
    }

    /// The guide: "Enter … between these lines work as in a code block".
    #[test]
    fn enter_in_code_is_a_line_break_in_it() {
        let today = Date::new(2026, 12, 25).expect("valid date");
        for (note, text, at, source, caret) in [
            // (`at`: the text before the caret.)
            (
                "```js\nlet ż;\n```\n\nDalej\n",
                "```js\nlet ż;\n```",
                "```js\nlet ż;",
                "```js\nlet ż;\n\n```\n\nDalej\n",
                "```js\nlet ż;\n",
            ),
            (
                "```js\n🍎b\n```\n",
                "```js\n🍎b\n```",
                "```js\n🍎",
                "```js\n🍎\nb\n```\n",
                "```js\n🍎\n",
            ),
            (
                "~~~\r\na\r\n~~~\r\n",
                "~~~\na\n~~~",
                "~~~",
                "~~~\r\n\r\na\r\n~~~\r\n",
                "~~~\n",
            ),
            ("```js\n", "```js", "```js", "```js\n\n```\n", "```js\n"),
            (
                "- punkt\n  ```\n  a\n  ```\n- dalej\n",
                "punkt\n```\na\n```",
                "punkt\n```\na",
                "- punkt\n  ```\n  a\n  \n  ```\n- dalej\n",
                "punkt\n```\na\n",
            ),
        ] {
            let mut session = PageEditorSession::from_source(note);
            let blocks = session.to_editor_blocks(None, today, UiLanguage::Pl);
            assert_eq!(blocks[0].text.replace("\r\n", "\n"), text);
            let split = EditorCommand::SplitBlock {
                block_id: blocks[0].id.clone(),
                offset: at.encode_utf16().count(),
            };
            let mode = NoteMode::Document;
            let outcome = session.apply_command(&split, mode, today).unwrap();
            assert_eq!(
                outcome.source.replace("  \n", "\n"),
                source.replace("  \n", "\n")
            );
            let focus = outcome.focus.expect("the caret after the break");
            assert_eq!(focus.block_id, blocks[0].id);
            assert_eq!(focus.offset, caret.encode_utf16().count(), "{note:?}");
            let undone = run(&mut session, mode, &[EditorCommand::Undo]);
            assert_eq!(undone.source, note, "one step of the undo");
        }
        // A fence opened below other text takes in nothing of the note after it.
        for note in ["x\n\nB\n\n- c\n", "- x\n  - B\n- c\n"] {
            let mut session = PageEditorSession::from_source(note);
            let id = id_of(&session, "x");
            let split = EditorCommand::SplitBlock {
                block_id: id.clone(),
                offset: 7,
            };
            let typed = update(&id, "zad\n```", "x");
            let outcome = run(&mut session, NoteMode::Document, &[typed, split]);
            assert_eq!(outcome.focus.map(|focus| focus.offset), Some(8));
            let read = PageEditorSession::from_source(&outcome.source);
            let texts: Vec<String> = read
                .to_editor_blocks(None, today, UiLanguage::Pl)
                .into_iter()
                .map(|block| block.text)
                .collect();
            // (Below a paragraph the code is a block of its own once the note is read again.)
            assert_eq!(
                texts.join("\n"),
                "zad\n```\n\n```\nB\nc",
                "{}",
                outcome.source
            );
        }
        // In a task too, whose children stay blocks.
        let mut session = PageEditorSession::from_source("- [ ] x\n  - B\n- c\n");
        let id = id_of(&session, "x");
        let split = EditorCommand::SplitBlock {
            block_id: id.clone(),
            offset: 7,
        };
        let typed = update(&id, "zad\n```", "x");
        let outcome = run(&mut session, NoteMode::Outline, &[typed, split]);
        assert_eq!(outcome.source, "- [ ] zad\n  ```\n\n  ```\n  - B\n- c\n");
        // Enter behind the code leaves it, and nothing is cut inside its closing line.
        for (note, text, offset) in [
            ("- [ ] ```\n  a\n  ```\n- B\n", "```\na\n```", 9),
            (
                "- p\n  ```\n  a\n  ```\n  po\n- B\n",
                "p\n```\na\n```\npo",
                9,
            ),
        ] {
            let mut session = PageEditorSession::from_source(note);
            let split = EditorCommand::SplitBlock {
                block_id: id_of(&session, text),
                offset,
            };
            let outcome = run(&mut session, NoteMode::Outline, &[split]);
            assert_eq!(outcome.focus, None);
            let blocks = session.to_editor_blocks(None, today, UiLanguage::Pl);
            assert_eq!(blocks.len(), 3, "{}", outcome.source);
            assert!(
                blocks[0].text.ends_with("```\na\n```"),
                "{:?}",
                blocks[0].text
            );
        }
        for note in ["<div>\n```\n</div>\n", "%%\n```\n%%\n"] {
            let mut session = PageEditorSession::from_source(note);
            let block = session
                .to_editor_blocks(None, today, UiLanguage::Pl)
                .remove(0);
            let split = EditorCommand::SplitBlock {
                offset: block.text.encode_utf16().count(),
                block_id: block.id,
            };
            let outcome = run(&mut session, NoteMode::Document, &[split]);
            assert_eq!(outcome.focus, None, "{note:?}");
        }
        // Behind the closing line, and in a text that only names a fence, it is no line break.
        for (note, offset) in [("- a ``` b\n", 5), ("tekst\n", 3)] {
            let mut session = PageEditorSession::from_source(note);
            let blocks = session.to_editor_blocks(None, today, UiLanguage::Pl);
            let split = EditorCommand::SplitBlock {
                block_id: blocks[0].id.clone(),
                offset,
            };
            let outcome = session.apply_command(&split, NoteMode::Document, today);
            assert_eq!(outcome.unwrap().focus, None);
            assert_eq!(
                session.to_editor_blocks(None, today, UiLanguage::Pl).len(),
                2
            );
        }
    }

    #[test]
    fn a_status_set_on_a_paragraph_is_one_mark() {
        for (note, status, expected) in [
            ("x\n\nB\n", "todo", "- [ ] x\n\nB\n"),
            ("x\n\nB\n", "done", "- [x] x ✅ 2026-12-25\n\nB\n"),
            ("- x\n- B\n", "todo", "- [ ] x\n- B\n"),
            ("- [ ] x\n- B\n", "doing", "- [/] x\n- B\n"),
            ("[ ] x\n\nB\n", "doing", "- [/] x\n\nB\n"),
            ("TODO x\n\nB\n", "todo", "- [ ] x\n\nB\n"),
            ("x\n\nB\n", "now", "NOW x\n\nB\n"),
        ] {
            let mut session = PageEditorSession::from_source(note);
            let set = EditorCommand::SetTaskStatus {
                block_id: id_of(&session, "x"),
                status: status.to_owned(),
            };
            let today = Date::new(2026, 12, 25).expect("valid date");
            let outcome = session.apply_command(&set, NoteMode::Document, today);
            assert_eq!(outcome.unwrap().source, expected, "{note:?} {status}");
        }
        let today = Date::new(2026, 12, 25).expect("valid date");
        // The box of a paragraph that reads as a task.
        for (note, expected) in [
            ("[ ] x\n", "- [x] x ✅ 2026-12-25\n"),
            ("[x] x\n", "- [ ] x\n"),
        ] {
            let mut session = PageEditorSession::from_source(note);
            let toggle = EditorCommand::ToggleBlockTask {
                block_id: id_of(&session, "x"),
            };
            let outcome = session.apply_command(&toggle, NoteMode::Document, today);
            assert_eq!(outcome.unwrap().source, expected);
        }
        // Its text stays a text, also when it would be a block of another kind without the mark.
        for text in [
            "```",
            "# żółw",
            "---",
            "<div>",
            "autor:: gęś",
            "- x",
            "> x",
            "$$",
        ] {
            for mark in ["[ ]", "TODO"] {
                let note = format!("wstęp\n\n{mark} {text}\n\nB\n\n- [ ] c\n");
                let after = "\n\nB\n\n- [ ] c\n";
                let id = |session: &PageEditorSession| {
                    session.to_editor_blocks(None, today, UiLanguage::Pl)[1]
                        .id
                        .clone()
                };
                let mut session = PageEditorSession::from_source(&note);
                let toggle = EditorCommand::ToggleBlockTask {
                    block_id: id(&session),
                };
                let outcome = session.apply_command(&toggle, NoteMode::Document, today);
                let done = format!("wstęp\n\n- [x] {text} ✅ 2026-12-25{after}");
                assert_eq!(outcome.unwrap().source, done);
                let undone = run(&mut session, NoteMode::Document, &[EditorCommand::Undo]);
                assert_eq!(undone.source, note);
                let set = EditorCommand::SetTaskStatus {
                    block_id: id(&session),
                    status: "doing".to_owned(),
                };
                let outcome = run(&mut session, NoteMode::Document, &[set]);
                assert_eq!(outcome.source, format!("wstęp\n\n- [/] {text}{after}"));
            }
        }
        // Code, tables and headings are no tasks, and take in nothing of the note after them.
        for note in [
            "```\nkod\n```\n\nB\n",
            "| a |\n| --- |\n| b |\n\nB\n",
            "# x\n\nB\n",
        ] {
            for status in ["todo", "done", "now", "later"] {
                let mut session = PageEditorSession::from_source(note);
                let blocks = session.to_editor_blocks(None, today, UiLanguage::Pl);
                let set = EditorCommand::SetTaskStatus {
                    block_id: blocks[0].id.clone(),
                    status: status.to_owned(),
                };
                let outcome = run(&mut session, NoteMode::Document, &[set]);
                assert_eq!(outcome.source, note, "{status}");
            }
        }
    }

    /// Nothing is joined to a table or a block of code, nor one of these to a text.
    #[test]
    fn a_join_that_joins_nothing_leaves_the_note_as_it_is() {
        for (note, text) in [
            ("```\nkod\n```\n\n- [ ] ważne zadanie\n", "ważne zadanie"),
            ("| a |\n| --- |\n| b |\n\n- TODO ważne\n", "ważne"),
            ("- [ ]\n\n```\nkod\n```\n", "```\nkod\n```"),
        ] {
            let mut session = PageEditorSession::from_source(note);
            let blocks =
                session.to_editor_blocks(None, Date::new(2026, 12, 25).unwrap(), UiLanguage::Pl);
            let block = blocks.last().expect("the block below");
            assert!(
                block.text.contains(text.trim_matches('`').trim()),
                "{:?}",
                block.text
            );
            let join = EditorCommand::MergeWithPrevious {
                block_id: block.id.clone(),
            };
            let outcome = run(&mut session, NoteMode::Document, &[join]);
            assert_eq!(outcome.source, note);
            assert!(!outcome.source_changed);
        }
    }

    /// What another program did before the command is none of its changes.
    #[test]
    fn a_command_answers_for_its_own_changes_alone() {
        let today = Date::new(2026, 12, 25).expect("valid date");
        let change = |id: &str, from: Option<&str>, to: Option<&str>| BlockChange {
            block_id: id.to_owned(),
            from: from.map(str::to_owned),
            to: to.map(str::to_owned),
        };
        let mut session = PageEditorSession::from_source("- ala\n- [ ] ma żółwia\n- koń\n");
        let (ala, task, horse) = (
            id_of(&session, "ala"),
            id_of(&session, "ma żółwia"),
            id_of(&session, "koń"),
        );
        let mut run = |command: EditorCommand, elsewhere: Option<&str>| {
            if let Some(source) = elsewhere {
                session.sync_from_source(source);
            }
            let before = session.clone();
            let applied = session.apply_command(&command, NoteMode::Outline, today);
            applied.expect("the command");
            session.changes_since(&before)
        };
        // (The horse becomes a cat elsewhere, right before the cut.)
        let split = EditorCommand::SplitBlock {
            block_id: task.clone(),
            offset: 3,
        };
        let changes = run(split, Some("- ala\n- [ ] ma żółwia\n- kot\n"));
        assert_eq!(changes[0], change(&task, Some("ma żółwia"), Some("ma ")));
        let created = changes[1].block_id.clone();
        assert_eq!(changes[1..], [change(&created, None, Some("żółwia"))]);
        let join = EditorCommand::MergeWithPrevious {
            block_id: task.clone(),
        };
        assert_eq!(
            run(join, None),
            [
                change(&ala, Some("ala"), Some("alama ")),
                change(&task, Some("ma "), None),
            ]
        );
        let fold = EditorCommand::IndentBlock {
            block_id: horse.clone(),
        };
        assert_eq!(run(fold, None), []);
        assert_eq!(
            run(EditorCommand::Undo, None).len(),
            0,
            "a level is no text"
        );
        let undone = run(EditorCommand::Undo, None);
        assert_eq!(
            undone,
            [
                change(&ala, Some("alama "), Some("ala")),
                change(&task, None, Some("ma ")),
            ]
        );
    }

    #[test]
    fn typing_kept_beside_a_changed_paragraph_of_a_document_is_a_paragraph() {
        let today = Date::new(2026, 12, 9).expect("valid date");
        let mut session =
            PageEditorSession::from_source("# Tytuł\n\nPierwszy akapit.\n\nDrugi akapit.\n");
        let blocks = session.to_editor_blocks(None, today, UiLanguage::Pl);
        let first = blocks[1].clone();
        assert_eq!(first.text, "Pierwszy akapit.");
        session.sync_from_source("# Tytuł\n\nPierwszy akapit z dysku.\n\nDrugi akapit.\n");
        let outcome = session
            .apply_command(
                &EditorCommand::UpdateBlock {
                    block_id: first.id.clone(),
                    text: "Pierwszy akapit — moje.".to_string(),
                    base_text: Some(first.text.clone()),
                },
                NoteMode::Document,
                today,
            )
            .unwrap();
        assert_eq!(
            outcome.source,
            "# Tytuł\n\nPierwszy akapit z dysku.\n\nPierwszy akapit — moje.\n\nDrugi akapit.\n"
        );
        assert!(outcome.draft_kept_as.is_some());
    }

    /// Texts with every marker the note takes for a block's own, and without.
    const TYPED: [&str; 15] = [
        "kup",
        "kup mleko i chleb",
        "- kup",
        "- kup mleko i chleb",
        "- [ ] kup mleko",
        "- [ ] kup mleko i żółty ser",
        "1. kup",
        "1. kup dalej",
        "* gwiazdka",
        "TODO kup",
        "[ ] kup",
        " wcięty",
        " wcięty dalej",
        "- kup\n  drugi wiersz — żółw",
        "kup\n- mleko",
    ];
    /// Notes with a block "akapit" to type into, and their mode.
    const NOTES: [(&str, NoteMode); 5] = [
        ("# Tytuł\n\nakapit\n\nkoniec\n", NoteMode::Document),
        ("- jeden\n- [ ] akapit\n- koniec\n", NoteMode::Document),
        (
            "- jeden\n- akapit\n  - dziecko\n- koniec\n",
            NoteMode::Outline,
        ),
        ("- jeden\n  - [ ] akapit\n- koniec\n", NoteMode::Outline),
        ("1. jeden\r\n2. akapit\r\n3. koniec\r\n", NoteMode::Outline),
    ];

    /// Runs the commands one after another; the last outcome.
    fn run(
        session: &mut PageEditorSession,
        mode: NoteMode,
        commands: &[EditorCommand],
    ) -> CommandOutcome {
        let today = Date::new(2026, 12, 9).expect("valid date");
        let outcomes = commands
            .iter()
            .map(|command| session.apply_command(command, mode, today).unwrap());
        outcomes.last().expect("a command")
    }

    fn update(block_id: &str, text: &str, base: &str) -> EditorCommand {
        EditorCommand::UpdateBlock {
            block_id: block_id.to_string(),
            text: text.to_string(),
            base_text: Some(base.to_string()),
        }
    }

    fn id_of(session: &PageEditorSession, text: &str) -> String {
        let today = Date::new(2026, 12, 9).expect("valid date");
        let blocks = session.to_editor_blocks(None, today, UiLanguage::Pl);
        let block = blocks.into_iter().find(|b| b.text == text);
        block.unwrap_or_else(|| panic!("no block {text:?}")).id
    }

    #[test]
    fn a_text_saved_while_its_editor_stays_open_leaves_no_marker_behind() {
        for (source, mode) in NOTES {
            for first in TYPED {
                for then in TYPED {
                    let mut once = PageEditorSession::from_source(source);
                    let id = id_of(&once, "akapit");
                    let expected = run(&mut once, mode, &[update(&id, then, "akapit")]);

                    // Saved twice on the way, as when the app is left and left again.
                    let mut kept = PageEditorSession::from_source(source);
                    let id = id_of(&kept, "akapit");
                    let saves = [
                        update(&id, first, "akapit"),
                        update(&id, first, first),
                        update(&id, then, first),
                    ];
                    let outcome = run(&mut kept, mode, &saves);
                    assert_eq!(
                        outcome.source, expected.source,
                        "{first:?}, then {then:?} into {source:?}"
                    );
                    assert_eq!(outcome.draft_kept_as, None);
                }
            }
        }
        // As text, for the ones a person meets first.
        let mut session = PageEditorSession::from_source("# Lista\n\nakapit\n");
        let id = id_of(&session, "akapit");
        let saves = [
            update(&id, "- [ ] kup mleko", "akapit"),
            update(&id, "- [ ] kup mleko i chleb", "- [ ] kup mleko"),
        ];
        let outcome = run(&mut session, NoteMode::Document, &saves);
        assert_eq!(outcome.source, "# Lista\n\n- [ ] kup mleko i chleb\n");
        let without = update(&id, "zwykły", "- [ ] kup mleko i chleb");
        let outcome = run(&mut session, NoteMode::Document, &[without]);
        assert_eq!(outcome.source, "# Lista\n\nzwykły\n");
    }

    #[test]
    fn a_new_block_saved_while_its_row_stays_open_leaves_no_marker_behind() {
        let append = |text: &str, is_task: bool| EditorCommand::AppendBlock {
            text: text.to_string(),
            indent: Some(0),
            is_task: Some(is_task),
            paste: None,
            instead_of: None,
        };
        let insert = |after: &str, text: &str, is_task: bool| EditorCommand::InsertBlockAfter {
            after_block_id: after.to_string(),
            text: Some(text.to_string()),
            indent: Some(1),
            is_task: Some(is_task),
            paste: None,
            instead_of: None,
        };
        for (source, mode) in NOTES {
            for (first, then) in TYPED
                .into_iter()
                .flat_map(|first| TYPED.map(|then| (first, then)))
            {
                for (is_task, below) in [(false, false), (true, false), (false, true), (true, true)]
                {
                    let make = |session: &PageEditorSession, text: &str| {
                        if below {
                            insert(&id_of(session, "akapit"), text, is_task)
                        } else {
                            append(text, is_task)
                        }
                    };
                    let mut once = PageEditorSession::from_source(source);
                    let command = make(&once, then);
                    let expected = run(&mut once, mode, &[command]);

                    let mut kept = PageEditorSession::from_source(source);
                    let command = make(&kept, first);
                    let made = run(&mut kept, mode, &[command]);
                    let id = made.focus.expect("the new block").block_id;
                    let outcome = run(&mut kept, mode, &[update(&id, then, first)]);
                    assert_eq!(
                        outcome.source, expected.source,
                        "{first:?}, then {then:?} (task: {is_task}, below: {below}) in {source:?}"
                    );
                    assert_eq!(outcome.draft_kept_as, None);
                }
            }
        }
    }

    #[test]
    fn a_row_saved_and_moved_is_its_block_made_anew_in_one_step() {
        let make = |after: Option<&str>, text: &str, to: (u32, bool), old: Option<(&str, &str)>| {
            let (indent, is_task) = (Some(to.0), Some(to.1));
            let instead_of = old.map(|(id, reads)| ReplacedBlock {
                block_id: id.to_string(),
                reads: reads.to_string(),
            });
            match after {
                None => EditorCommand::AppendBlock {
                    text: text.to_string(),
                    indent,
                    is_task,
                    paste: None,
                    instead_of,
                },
                Some(after) => EditorCommand::InsertBlockAfter {
                    after_block_id: after.to_string(),
                    text: Some(text.to_string()),
                    indent,
                    is_task,
                    paste: None,
                    instead_of,
                },
            }
        };
        let places = [(0, false), (1, false), (0, true), (1, true)];
        for (source, mode) in NOTES {
            for (from, to) in places
                .into_iter()
                .flat_map(|from| places.map(|to| (from, to)))
            {
                for is_below in [false, true] {
                    let mut once = PageEditorSession::from_source(source);
                    let akapit = id_of(&once, "akapit");
                    let after = is_below.then_some(akapit.as_str());
                    let expected = run(&mut once, mode, &[make(after, "żółw i gęś", to, None)]);

                    let mut kept = PageEditorSession::from_source(source);
                    let akapit = id_of(&kept, "akapit");
                    let after = is_below.then_some(akapit.as_str());
                    let saved = run(&mut kept, mode, &[make(after, "żółw", from, None)]);
                    let old = id_of(&kept, "żółw");
                    let moved = make(after, "żółw i gęś", to, Some((&old, "żółw")));
                    let outcome = run(&mut kept, mode, &[moved]);
                    let case = format!("{from:?} to {to:?} (below: {is_below}) in {source:?}");
                    // (A last paragraph taken out leaves the blank line before it, as `deleteBlock`.)
                    let (made, expected) = (outcome.source.trim_end(), expected.source.trim_end());
                    assert_eq!(made, expected, "{case}");
                    let new = outcome.focus.expect("the new block").block_id;
                    assert_eq!(new, id_of(&kept, "żółw i gęś"), "{case}");
                    let undone = run(&mut kept, mode, &[EditorCommand::Undo]);
                    assert_eq!(undone.source, saved.source, "{case}");
                    let undone = run(&mut kept, mode, &[EditorCommand::Undo]);
                    assert_eq!(undone.source, source, "{case}");
                }
            }
        }
    }

    #[test]
    fn a_row_with_a_marker_that_is_moved_leaves_nothing_of_it_behind() {
        let place = |indent: u32, is_task: bool, text: &str, old: Option<(&str, &str)>| {
            EditorCommand::AppendBlock {
                text: text.to_string(),
                indent: Some(indent),
                is_task: Some(is_task),
                paste: None,
                instead_of: old.map(|(id, reads)| ReplacedBlock {
                    block_id: id.to_string(),
                    reads: reads.to_string(),
                }),
            }
        };
        let today = Date::new(2026, 12, 9).expect("valid date");
        let mut wrong = Vec::new();
        for (source, mode) in NOTES {
            for (first, then) in TYPED
                .into_iter()
                .flat_map(|first| TYPED.map(|then| (first, then)))
            {
                for (from, to) in [
                    ((0, false), (1, false)),
                    ((1, false), (0, false)),
                    ((0, false), (0, true)),
                    ((0, true), (0, false)),
                ] {
                    let mut once = PageEditorSession::from_source(source);
                    let expected = run(&mut once, mode, &[place(to.0, to.1, then, None)]);

                    let mut kept = PageEditorSession::from_source(source);
                    let saved = run(&mut kept, mode, &[place(from.0, from.1, first, None)]);
                    let old = saved.focus.expect("the new block").block_id;
                    let blocks = kept.to_editor_blocks(None, today, UiLanguage::Pl);
                    let reads = &blocks.iter().find(|b| b.id == old).expect("the block").text;
                    let moved = place(to.0, to.1, then, Some((&old, reads)));
                    let outcome = run(&mut kept, mode, &[moved]);
                    if outcome.source.trim_end() != expected.source.trim_end() {
                        wrong.push(format!(
                            "{first:?} {from:?}, then {then:?} {to:?} in {source:?}:\n  {:?}\n  {:?}",
                            outcome.source, expected.source
                        ));
                    }
                    let undone = run(&mut kept, mode, &[EditorCommand::Undo]);
                    assert_eq!(undone.source, saved.source);
                    let redone = run(&mut kept, mode, &[EditorCommand::Redo]);
                    assert_eq!(redone.source, outcome.source);
                }
            }
        }
        assert!(
            wrong.is_empty(),
            "{} wrong\n{}",
            wrong.len(),
            wrong[..wrong.len().min(40)].join("\n")
        );
    }

    #[test]
    fn a_row_made_anew_takes_away_nothing_but_what_it_was() {
        let mut session = PageEditorSession::from_source("- akapit\n- żółw\n\t- źdźbło\n");
        let old = id_of(&session, "żółw");
        let instead_of = |block_id: &str, reads: &str| EditorCommand::AppendBlock {
            text: "gęś".to_string(),
            indent: Some(1),
            is_task: None,
            paste: None,
            instead_of: Some(ReplacedBlock {
                block_id: block_id.to_string(),
                reads: reads.to_string(),
            }),
        };
        // Another program has written into it since.
        let other = run(
            &mut session.clone(),
            NoteMode::Outline,
            &[instead_of(&old, "żó")],
        );
        assert_eq!(other.source, "- akapit\n- żółw\n\t- źdźbło\n\t- gęś\n");
        // Or taken it away.
        let gone = run(
            &mut session.clone(),
            NoteMode::Outline,
            &[instead_of("blk-0", "żółw")],
        );
        assert_eq!(gone.source, other.source);
        // What was put below it stays, also when it is folded.
        let fold = EditorCommand::ToggleBlockFold {
            block_id: old.clone(),
        };
        let commands = [fold, instead_of(&old, "żółw")];
        let outcome = run(&mut session, NoteMode::Outline, &commands);
        assert_eq!(outcome.source, "- akapit\n- źdźbło\n\t- gęś\n");

        let own = id_of(&session, "źdźbło");
        let beside_itself = EditorCommand::InsertBlockAfter {
            after_block_id: own.clone(),
            text: Some("gęś".to_string()),
            indent: None,
            is_task: None,
            paste: None,
            instead_of: Some(ReplacedBlock {
                block_id: own,
                reads: "źdźbło".to_string(),
            }),
        };
        let today = Date::new(2026, 12, 9).expect("valid date");
        let refused = session.apply_command(&beside_itself, NoteMode::Outline, today);
        assert_eq!(refused.unwrap_err().code, "invalid_params");
        assert_eq!(session.doc.text(), outcome.source);
    }

    #[test]
    fn an_editor_opened_anew_after_a_marker_was_typed_keeps_the_marker() {
        let mut session = PageEditorSession::from_source("# Lista\n\nakapit\n");
        let id = id_of(&session, "akapit");
        let commands = [
            update(&id, "- [ ] kup żółty ser", "akapit"),
            // The editor shows "kup żółty ser" now.
            update(&id, "kup biały ser", "kup żółty ser"),
        ];
        let outcome = run(&mut session, NoteMode::Document, &commands);
        assert_eq!(outcome.source, "# Lista\n\n- [ ] kup biały ser\n");
        // What was typed before that is no base any more: the block has another text.
        let late = update(&id, "- [ ] kup żółty ser, 200 g", "- [ ] kup żółty ser");
        let outcome = run(&mut session, NoteMode::Document, &[late]);
        assert!(outcome.draft_kept_as.is_some());
    }

    /// The note was opened anew under an editor that still holds the text it saved, or its block was
    /// moved: what the block reads, markers included, says what the editor typed.
    #[test]
    fn a_text_saved_with_a_marker_is_typed_on_without_the_memory_of_that_save() {
        for (note, mode, held, then, expected) in [
            (
                "- TODO żółw\n",
                NoteMode::Outline,
                "TODO żółw",
                "TODO żółw i ryba",
                "- TODO żółw i ryba\n",
            ),
            (
                "- TODO żółw\n",
                NoteMode::Outline,
                "TODO żółw",
                "żółw i ryba",
                "- żółw i ryba\n",
            ),
            (
                "- [x] żółw\n",
                NoteMode::Outline,
                "[x] żółw",
                "żółw",
                "- żółw\n",
            ),
            (
                "- [ ] żółw\n",
                NoteMode::Document,
                "- [ ] żółw",
                "- żółw i ryba",
                "- żółw i ryba\n",
            ),
            (
                "- [ ] żółw\n",
                NoteMode::Document,
                "- [ ] żółw",
                "zwykły",
                "zwykły\n",
            ),
            (
                "1. żółw\n",
                NoteMode::Document,
                "1. żółw",
                "1. żółw i ryba",
                "1. żółw i ryba\n",
            ),
        ] {
            let mut session = PageEditorSession::from_source(note);
            let id = session.to_editor_blocks(None, Date::constant(2026, 12, 23), UiLanguage::Pl)
                [0]
            .id
            .clone();
            let outcome = run(&mut session, mode, &[update(&id, then, held)]);
            assert_eq!(outcome.source, expected, "{held:?}, then {then:?}");
            assert_eq!(outcome.draft_kept_as, None);
        }

        let mut session = PageEditorSession::from_source("- jeden\n- akapit\n");
        let id = id_of(&session, "akapit");
        let saves = [
            update(&id, "TODO kup", "akapit"),
            EditorCommand::IndentBlock {
                block_id: id.clone(),
            },
            update(&id, "TODO kup żur", "TODO kup"),
        ];
        let outcome = run(&mut session, NoteMode::Outline, &saves);
        assert_eq!(outcome.source, "- jeden\n\t- TODO kup żur\n");
        assert_eq!(outcome.draft_kept_as, None);
    }

    #[test]
    fn a_text_kept_beside_a_changed_block_that_comes_again_is_in_the_note_once() {
        let mut session = PageEditorSession::from_source("- akapit\n");
        let id = id_of(&session, "akapit");
        session.sync_from_source("- akapit z dysku\n");
        let first = run(
            &mut session,
            NoteMode::Outline,
            &[update(&id, "TODO kup", "akapit")],
        );
        assert_eq!(first.source, "- akapit z dysku\n- TODO kup\n");
        // The editor was not told yet: the same text from the same base (a lock, a quit).
        let again = run(
            &mut session,
            NoteMode::Outline,
            &[update(&id, "TODO kup", "akapit")],
        );
        assert_eq!(again.source, first.source);
        assert!(!again.source_changed);
        assert_eq!(again.draft_kept_as, first.draft_kept_as);
    }

    #[test]
    fn typing_kept_beside_a_changed_block_goes_on_there() {
        for (typed, more, expected) in [
            (
                "Moje słowa",
                "Moje słowa i dalej",
                "# Tytuł\n\nakapit z dysku\n\nMoje słowa i dalej\n\nkoniec\n",
            ),
            (
                "- [ ] kup",
                "- [ ] kup mleko",
                "# Tytuł\n\nakapit z dysku\n\n- [ ] kup mleko\n\nkoniec\n",
            ),
        ] {
            let mut session = PageEditorSession::from_source("# Tytuł\n\nakapit\n\nkoniec\n");
            let id = id_of(&session, "akapit");
            session.sync_from_source("# Tytuł\n\nakapit z dysku\n\nkoniec\n");
            let first = run(
                &mut session,
                NoteMode::Document,
                &[update(&id, typed, "akapit")],
            );
            let beside = first.draft_kept_as.expect("kept beside");
            // The editor is still the changed block's, with the typed text.
            let saves = [update(&id, typed, typed), update(&id, more, typed)];
            let outcome = run(&mut session, NoteMode::Document, &saves);
            assert_eq!(outcome.source, expected);
            assert_eq!(outcome.draft_kept_as, Some(beside.clone()));

            // Taken away by another program: made anew, and nothing is written over.
            let removed = EditorCommand::DeleteBlock { block_id: beside };
            let saves = [removed, update(&id, typed, more)];
            let outcome = run(&mut session, NoteMode::Document, &saves);
            assert!(outcome.source.contains("akapit z dysku\n\n"));
            assert!(outcome.source.contains(typed));
            assert!(!outcome.source.contains(more));
        }
    }

    #[test]
    fn move_block_to_range_ops_and_multi_state_tasks_work() {
        let today = Date::new(2026, 12, 9).expect("valid date");
        let mut session = PageEditorSession::from_source("- Alpha\n- Beta\n- Gamma\n");
        let blocks = session.to_editor_blocks(None, today, UiLanguage::En);
        assert_eq!(blocks.len(), 3);
        let beta_id = blocks[1].id.clone();

        // Drag Beta under Alpha (gap 1, depth 1)
        let moved = session
            .apply_command(
                &EditorCommand::MoveBlockTo {
                    block_id: beta_id.clone(),
                    target_gap: 1,
                    target_depth: 1,
                },
                NoteMode::Outline,
                today,
            )
            .expect("move_block_to");
        assert!(moved.source_changed);
        let after_move = session.to_editor_blocks(None, today, UiLanguage::En);
        assert_eq!(after_move[1].indent, 1);

        // Set multi-state task statuses, priority, date, dependency, and block ID
        for status in [
            "todo",
            "doing",
            "now",
            "waiting",
            "later",
            "done",
            "cancelled",
        ] {
            session
                .apply_command(
                    &EditorCommand::SetTaskStatus {
                        block_id: beta_id.clone(),
                        status: status.to_string(),
                    },
                    NoteMode::Outline,
                    today,
                )
                .expect("set_task_status");
            let cur = session.to_editor_blocks(None, today, UiLanguage::En);
            assert_eq!(cur[1].task_status.as_deref(), Some(status));
        }

        session
            .apply_command(
                &EditorCommand::SetBlockPriority {
                    block_id: beta_id.clone(),
                    priority: "a".to_string(),
                },
                NoteMode::Outline,
                today,
            )
            .expect("priority");

        session
            .apply_command(
                &EditorCommand::SetBlockDate {
                    block_id: beta_id.clone(),
                    kind: "due".to_string(),
                    date: Some("2026-12-15".to_string()),
                    time: None,
                    alarm: None,
                    recurrence: Some("every week".to_string()),
                },
                NoteMode::Outline,
                today,
            )
            .expect("due date");

        session
            .apply_command(
                &EditorCommand::EnsureBlockId {
                    block_id: beta_id.clone(),
                },
                NoteMode::Outline,
                today,
            )
            .expect("ensure_block_id");

        let cfg = VaultConfig::default();
        let parsed = parse_note(
            "test.md",
            &session.doc.text(),
            &cfg,
            &brulion_dates::TimeZone::UTC,
        );
        let enriched = session.to_editor_blocks(Some(&parsed), today, UiLanguage::En);
        assert_eq!(enriched[1].priority.as_deref(), Some("a"));
        assert_eq!(enriched[1].due_iso.as_deref(), Some("2026-12-15"));
        assert!(
            enriched[1]
                .block_id
                .as_deref()
                .is_some_and(|s| !s.is_empty())
        );

        // Bulk outdent & remove range
        let gamma_id = enriched[2].id.clone();
        session
            .apply_command(
                &EditorCommand::RemoveRange {
                    first_block_id: beta_id,
                    last_block_id: gamma_id,
                },
                NoteMode::Outline,
                today,
            )
            .expect("remove_range");
        assert_eq!(
            session.to_editor_blocks(None, today, UiLanguage::En).len(),
            1
        );
    }

    #[test]
    fn outline_headings_fallback_does_not_split_inline_cloze_or_wikilink_tokens_across_64_chars() {
        let lines = [
            // `{{c1::…}}` straddles raw char 64 (prefix is 58 Polish chars, answer fits in 64 visible chars).
            "- Zażółć gęślą jaźń — ważna notatka o najdłuższej rzece: {{c1::Wisła::najdłuższa rzeka w Polsce}} płynie do morza",
            // `{{c1::…}}` straddles the 64 visible-char boundary (prefix is 61 Polish chars).
            "- Zażółć gęślą jaźń — bardzo długa notatka o stolicy Polski: {{c1::Warszawa::stolica}} nad Wisłą",
            // `[[…|…]]` straddles raw char 64.
            "- Zażółć gęślą jaźń — szczegółowy opis geografii w notatce [[Polska/Geografia/Najdłuższe rzeki|Wisła]]",
            // `==1;;…;;…==`, `**1;;…;;…**`, and `[label](url)` straddling char 64.
            "- Zażółć gęślą jaźń — wielka notatka geograficzna o mieście ==1;;Gdańsk;;port nad Motławą== i okolicy",
            "- Zażółć gęślą jaźń — odnośnik do długiego artykułu o żółwiach [artykuł o żółwiach](https://example.com/polskie-zolwie/opis)",
        ];
        let source = format!("{}\n", lines.join("\n"));
        let session = PageEditorSession::from_source(&source);
        let headings = session.outline_headings();
        assert_eq!(headings.len(), 5);

        for heading in &headings {
            let t = &heading.text;
            assert!(!t.is_empty(), "fallback outline entry must not be empty");
            assert_eq!(
                t.matches("{{").count(),
                t.matches("}}").count(),
                "unbalanced cloze braces in outline entry: {t:?}"
            );
            assert_eq!(
                t.matches("[[").count(),
                t.matches("]]").count(),
                "unbalanced wikilink brackets in outline entry: {t:?}"
            );
            assert_eq!(
                t.matches("==").count() % 2,
                0,
                "unbalanced highlight delimiters in outline entry: {t:?}"
            );
            assert!(
                !t.contains("](")
                    || t.ends_with(')')
                    || t.split("](").skip(1).all(|rest| rest.contains(')')),
                "unbalanced markdown link in outline entry: {t:?}"
            );
        }

        // Cloze whose display answer fits in 64 visible chars is preserved intact for the frontend.
        assert!(
            headings[0]
                .text
                .contains("{{c1::Wisła::najdłuższa rzeka w Polsce}}"),
            "expected intact Anki cloze token, got: {:?}",
            headings[0].text
        );
        // Cloze that would push past 64 visible chars is omitted cleanly rather than sliced mid-token.
        assert!(
            !headings[1].text.contains("{{"),
            "expected clean cutoff before crossing cloze, got: {:?}",
            headings[1].text
        );
        // Wikilink whose alias fits in 64 visible chars stays intact.
        assert!(
            headings[2]
                .text
                .contains("[[Polska/Geografia/Najdłuższe rzeki|Wisła]]"),
            "expected intact wikilink token, got: {:?}",
            headings[2].text
        );
        // Highlight cloze stays intact without unbalanced `==`.
        assert!(
            headings[3].text.contains("==1;;Gdańsk;;port nad Motławą==")
                || !headings[3].text.contains("=="),
            "expected intact or cleanly omitted highlight cloze, got: {:?}",
            headings[3].text
        );
    }

    #[test]
    fn outline_headings_fallback_handles_leading_oversized_tokens_and_unclosed_delimiters() {
        let long_cloze = "- {{c1::Zażółć gęślą jaźń — bardzo długa odpowiedź przekraczająca sześćdziesiąt cztery znaki::podpowiedź}} i koniec\n";
        let giant_link = format!(
            "- [Zażółć gęślą jaźń](https://example.com/{})\n",
            "a".repeat(300)
        );
        let unclosed = "- Zażółć gęślą jaźń — bardzo długa linia z niedomkniętym {{c1::tokenem bez zamknięcia aż ponad sześćdziesiąt cztery znaki\n";
        let source = format!("{long_cloze}{giant_link}{unclosed}");

        let session = PageEditorSession::from_source(&source);
        let headings = session.outline_headings();
        assert_eq!(headings.len(), 3);

        // Leading >64-char cloze keeps its closing delimiter instead of emptying or slicing.
        assert_eq!(
            headings[0].text.matches("{{").count(),
            headings[0].text.matches("}}").count(),
            "leading oversized cloze must stay balanced: {:?}",
            headings[0].text
        );
        assert!(headings[0].text.contains("Zażółć gęślą jaźń"));

        // Pathological >256-char link at start falls back to bounded display text without broken `[...](...`.
        assert_eq!(headings[1].text, "Zażółć gęślą jaźń");

        // Truly unclosed delimiter truncates cleanly on a UTF-8 char boundary at 64 chars.
        assert!(headings[2].text.chars().count() <= 64);
        assert!(headings[2].text.starts_with("Zażółć gęślą jaźń"));
    }

    #[test]
    fn outline_headings_fallback_preserves_code_math_embeds_tag_links_and_recovers_after_unclosed()
    {
        let lines = [
            "- Zażółć gęślą jaźń — opis przykładu w notatce z kodem: `{{c1::nie_tnij_kodu}}` dalej",
            "- Zażółć gęślą jaźń — notatka z osadzonym obrazkiem ![[zdjęcie_żółwia.png|300]] oraz opisem",
            "- Zażółć gęślą jaźń — kategoria wielowyrazowa z tagiem #[[fiszki do powtórki]] dzisiaj",
            "- Zażółć gęślą jaźń — wzór fizyczny dla zadania z fizyki: $E = mc^2 + \\alpha$ koniec",
            "- Zażółć gęślą jaźń — niedomknięte {{a potem prawdziwe {{c1::Wisła::rzeka}} na końcu",
        ];
        let source = format!("{}\n", lines.join("\n"));
        let session = PageEditorSession::from_source(&source);
        let headings = session.outline_headings();
        assert_eq!(headings.len(), 5);

        // Code span not split mid-backtick.
        assert_eq!(
            headings[0].text.matches('`').count() % 2,
            0,
            "unbalanced code span: {:?}",
            headings[0].text
        );
        // Embed `![[...]]` not split mid-bracket.
        assert_eq!(
            headings[1].text.matches("[[").count(),
            headings[1].text.matches("]]").count(),
            "unbalanced embed: {:?}",
            headings[1].text
        );
        assert!(!headings[1].text.ends_with('!'));
        // Tag-link `#[[...]]` not split mid-bracket or leaving dangling `#`.
        assert_eq!(
            headings[2].text.matches("[[").count(),
            headings[2].text.matches("]]").count(),
            "unbalanced tag-link: {:?}",
            headings[2].text
        );
        assert!(!headings[2].text.ends_with('#'));
        // Inline math `$...$` not split mid-formula.
        assert_eq!(
            headings[3].text.matches('$').count() % 2,
            0,
            "unbalanced inline math: {:?}",
            headings[3].text
        );
        // After an earlier unclosed `{{`, the later valid `{{c1::Wisła::rzeka}}` is still kept intact.
        assert!(
            headings[4].text.contains("{{c1::Wisła::rzeka}}")
                || !headings[4].text.contains("{{c1::"),
            "valid cloze after unclosed braces was sliced: {:?}",
            headings[4].text
        );
    }

    #[test]
    fn update_block_and_to_editor_blocks_scale_on_5000_block_note() {
        use std::time::Instant;
        let mut source = String::with_capacity(5_000 * 72);
        for i in 0..5_000 {
            match i % 10 {
                0 => source.push_str(&format!(
                    "- [ ] Zadanie {i}: zażółć gęślą jaźń [[Projekty/Dom]] #praca 📅 2026-12-28 🆔 t{i}\n"
                )),
                1 => source.push_str(&format!(
                    "  - Podpunkt {i} z polskimi znakami ąćęłńóśźż i linkiem [[Notatka {i}]] #żółw\n"
                )),
                2 => source.push_str(&format!(
                    "    - Szczegół {i}: [[Cel]] oraz #tag{}\n",
                    i % 20
                )),
                3 => source.push_str(&format!(
                    "- [x] Ukończone zadanie {i} ✅ 2026-12-20 🆔 done{i}\n"
                )),
                4 => source.push_str(&format!(
                    "- [ ] Zależne zadanie {i} ⛔ done{} #kolejka\n",
                    i - 1
                )),
                5 => source.push_str(&format!(
                    "- Zwykły punkt {i}: król Karol kupił królowej Karolinie korale koloru koralowego\n"
                )),
                6 => source.push_str(&format!("\n## Sekcja {i} — Źródła i łączność\n\n")),
                7 => source.push_str(&format!(
                    "Akapit {i} z tekstem ąćęłńóśźż, linkiem [[Sekcja {i}]] i #notatki.\n\n"
                )),
                8 => source.push_str(&format!(
                    "- Punkt listy {i} z `kodem` i **wyróżnieniem** oraz [[Cel|Alias]]\n"
                )),
                _ => source.push_str(&format!(
                    "  - Zagnieżdżony element {i} z datą 2026-12-29 i #brulion\n"
                )),
            }
        }
        let today = Date::new(2026, 12, 29).unwrap();
        let cfg = VaultConfig::default();

        let mut session = PageEditorSession::from_source(&source);
        let parsed = parse_note("Duza.md", &source, &cfg, &brulion_dates::TimeZone::UTC);

        // Warm once, then measure `to_editor_blocks(Some(&parsed))`.
        let t_eb1 = Instant::now();
        let blocks = session.to_editor_blocks(Some(&parsed), today, UiLanguage::Pl);
        let eb1_ms = t_eb1.elapsed().as_secs_f64() * 1000.0;
        assert_eq!(blocks.len(), 5_000);
        // Verify task dependency blocked/unblocked resolution still works accurately!
        assert_eq!(
            blocks[4].depends_on.as_deref(),
            Some(&["done3".to_string()][..])
        );
        assert_eq!(blocks[4].blocked, None);

        // Fold one block so `prune_gone` is exercised on every `updateBlock`.
        session
            .apply_command(
                &EditorCommand::ToggleBlockFold {
                    block_id: blocks[0].id.clone(),
                },
                NoteMode::Outline,
                today,
            )
            .unwrap();

        // Apply 10 distinct-block updates across the 5,000-block note, measuring `apply_command`,
        // `changes_since`, and `to_editor_blocks(Some(&parsed))`.
        let before = session.clone();
        let t_updates = Instant::now();
        for k in 0..10 {
            let idx = 200 + k * 480;
            let block_id = blocks[idx].id.clone();
            let base = blocks[idx].text.clone();
            let out = session
                .apply_command(
                    &EditorCommand::UpdateBlock {
                        block_id,
                        text: format!("{base} — poprawka {k} ąćęłńóśźż"),
                        base_text: Some(base),
                    },
                    NoteMode::Outline,
                    today,
                )
                .unwrap();
            assert!(out.source_changed);
            assert_eq!(out.draft_kept_as, None);
        }
        let updates_10_ms = t_updates.elapsed().as_secs_f64() * 1000.0;

        let t_changes = Instant::now();
        let ch = session.changes_since(&before);
        let changes_ms = t_changes.elapsed().as_secs_f64() * 1000.0;
        assert_eq!(ch.len(), 10);

        let t_eb2 = Instant::now();
        let blocks_after = session.to_editor_blocks(Some(&parsed), today, UiLanguage::Pl);
        let eb2_ms = t_eb2.elapsed().as_secs_f64() * 1000.0;
        assert_eq!(blocks_after.len(), 5_000);

        eprintln!(
            "SESSION 5000 blocks (debug): to_editor_blocks(1st)={eb1_ms:.2}ms, 10x updateBlock={updates_10_ms:.2}ms, changes_since={changes_ms:.2}ms, to_editor_blocks(after)={eb2_ms:.2}ms"
        );

        assert!(
            eb1_ms < 150.0 && eb2_ms < 150.0,
            "to_editor_blocks(Some) on 5,000 blocks too slow: 1st={eb1_ms:.2}ms, after={eb2_ms:.2}ms (budget: <150ms)"
        );
        assert!(
            updates_10_ms < 100.0,
            "10x distinct-block apply_command(UpdateBlock) on 5,000 blocks took {updates_10_ms:.2}ms (budget: <100ms)"
        );
    }
}
