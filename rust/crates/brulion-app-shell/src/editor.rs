//! Outliner and document block editor backed by `brulion_markdown::BlockDocument` and
//! `brulion_markdown::ParsedNote`.
//!
//! Maintains per-page `BlockDocument` sessions with stable UID-based block IDs (`blk-<uid>`),
//! device-local folding state, and bounded `Delta`-based undo/redo history stacks.

use std::collections::HashSet;

use brulion_dates::{Date, clock_time, format_human};
use brulion_markdown::{
    BlockDocument, BlockKind, Delta, LinkKind, ParsedNote, TaskStatus, extract_inline,
    set_note_mode_key, tasks::match_task_marker,
};

use crate::protocol::{
    EditorBlock, EditorCommand, MarginTick, MarginTickKind, MoveDirection, NoteMode,
    OutlineHeading, RpcError, UiLanguage,
};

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
}

/// Outcome of applying one [`EditorCommand`] to a [`PageEditorSession`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandOutcome {
    /// True when the underlying Markdown source changed and must be persisted to the vault.
    pub source_changed: bool,
    /// Updated full Markdown source.
    pub source: String,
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
        }
    }

    /// Synchronize the session if `source` changed outside this session (e.g. via `page.write`,
    /// `tasks.toggle`, or property edits). Preserves UIDs and undo history when unchanged.
    pub fn sync_from_source(&mut self, source: &str) {
        if self.last_synced_source == source {
            return;
        }
        self.doc.reread(source);
        self.last_synced_source = self.doc.text();
        self.prune_collapsed();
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
            } => {
                let before = self.doc.version();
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
                self.doc.insert_after(last_idx, &body, depth, list_item);
                let changed = self.record_delta(&before);
                Ok(self.finish_outcome(changed))
            }
            EditorCommand::InsertBlockAfter {
                after_block_id,
                text,
                indent,
                is_task,
            } => {
                let idx = self.resolve_block_index(after_block_id).ok_or_else(|| {
                    RpcError::not_found(format!("Block not found: {after_block_id}"))
                })?;
                let before = self.doc.version();
                let depth = indent.map_or_else(
                    || self.doc.at(idx).depth,
                    |d| usize::try_from(d).unwrap_or(0),
                );
                let raw_text = text.as_deref().unwrap_or("");
                let body = format_new_block_body(raw_text, is_task.unwrap_or(false));
                let anchor_is_list = self.doc.at(idx).kind == BlockKind::ListItem;
                let list_item = mode == NoteMode::Outline
                    || depth > 0
                    || is_task.unwrap_or(false)
                    || anchor_is_list;
                self.doc.insert_after(Some(idx), &body, depth, list_item);
                let changed = self.record_delta(&before);
                Ok(self.finish_outcome(changed))
            }
            EditorCommand::UpdateBlock { block_id, text } => {
                let idx = self
                    .resolve_block_index(block_id)
                    .ok_or_else(|| RpcError::not_found(format!("Block not found: {block_id}")))?;
                let before = self.doc.version();
                let new_body = {
                    let existing = &self.doc.at(idx).body;
                    if let Some(m) = match_task_marker(existing, 0)
                        && match_task_marker(text, 0).is_none()
                    {
                        format!("{}{text}", &existing[..m.content_start])
                    } else {
                        text.clone()
                    }
                };
                self.doc.set_body(idx, &new_body);
                let changed = self.record_delta(&before);
                Ok(self.finish_outcome(changed))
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
                })
            }
            EditorCommand::ToggleBlockTask { block_id } => {
                let idx = self
                    .resolve_block_index(block_id)
                    .ok_or_else(|| RpcError::not_found(format!("Block not found: {block_id}")))?;
                let before = self.doc.version();
                self.doc.toggle_task(idx, today, 0);
                let changed = self.record_delta(&before);
                Ok(self.finish_outcome(changed))
            }
            EditorCommand::SetMode { mode: target_mode } => {
                let before = self.doc.version();
                let current = self.doc.text();
                let updated = set_note_mode_key(&current, Some((*target_mode).into()));
                if updated != current {
                    self.doc.reread(&updated);
                }
                let changed = self.record_delta(&before);
                Ok(self.finish_outcome(changed))
            }
            EditorCommand::ReplaceSource { source } => {
                let before = self.doc.version();
                if self.doc.text() != *source {
                    self.doc.reread(source);
                }
                let changed = self.record_delta(&before);
                Ok(self.finish_outcome(changed))
            }
            EditorCommand::SplitBlock { block_id, offset } => {
                let idx = self
                    .resolve_block_index(block_id)
                    .ok_or_else(|| RpcError::not_found(format!("Block not found: {block_id}")))?;
                let before = self.doc.version();
                let uid = self.doc.at(idx).uid;
                let is_collapsed = self.collapsed.contains(&uid);
                let prefix_len =
                    match_task_marker(&self.doc.at(idx).body, 0).map_or(0, |m| m.content_start);
                let doc_cursor = prefix_len.saturating_add(*offset);
                self.doc.split(idx, doc_cursor, is_collapsed);
                let changed = self.record_delta(&before);
                Ok(self.finish_outcome(changed))
            }
            EditorCommand::MergeWithPrevious { block_id } => {
                let idx = self
                    .resolve_block_index(block_id)
                    .ok_or_else(|| RpcError::not_found(format!("Block not found: {block_id}")))?;
                if idx == 0 || self.doc.at(idx - 1).kind == BlockKind::Frontmatter {
                    return Ok(CommandOutcome {
                        source_changed: false,
                        source: self.last_synced_source.clone(),
                    });
                }
                let before = self.doc.version();
                // Avoid inserting a literal `[ ] ` marker in the middle of the previous block when
                // merging two task lines.
                if !self.doc.at(idx - 1).body.is_empty()
                    && let Some(m) = match_task_marker(&self.doc.at(idx).body, 0)
                {
                    let stripped = self.doc.at(idx).body[m.content_start..].to_string();
                    self.doc.set_body(idx, &stripped);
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
                let with_children = self.collapsed.contains(&uid);
                self.doc.remove(idx, with_children);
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
            EditorCommand::Undo => {
                if let Some(delta) = self.undo_stack.pop() {
                    if self.doc.revert(&delta).is_some() {
                        self.redo_stack.push(delta);
                        self.prune_collapsed();
                        return Ok(self.finish_outcome(true));
                    }
                    self.undo_stack.push(delta);
                }
                Ok(CommandOutcome {
                    source_changed: false,
                    source: self.last_synced_source.clone(),
                })
            }
            EditorCommand::Redo => {
                if let Some(delta) = self.redo_stack.pop() {
                    if self.doc.reapply(&delta).is_some() {
                        self.undo_stack.push(delta);
                        self.prune_collapsed();
                        return Ok(self.finish_outcome(true));
                    }
                    self.redo_stack.push(delta);
                }
                Ok(CommandOutcome {
                    source_changed: false,
                    source: self.last_synced_source.clone(),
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
        let mut out = Vec::with_capacity(self.doc.count());
        for i in 0..self.doc.count() {
            let entry = self.doc.at(i);
            if entry.kind == BlockKind::Frontmatter {
                continue;
            }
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
            let (display_text, is_task, done) = match (&marker, entry.task_status) {
                (Some(m), _) => (
                    entry.body[m.content_start..].to_string(),
                    Some(true),
                    Some(matches!(m.status, TaskStatus::Done | TaskStatus::Cancelled)),
                ),
                (None, Some(st)) => (
                    entry.body.clone(),
                    Some(true),
                    Some(matches!(st, TaskStatus::Done | TaskStatus::Cancelled)),
                ),
                (None, None) => (entry.body.clone(), None, None),
            };

            let parsed_block = parsed.and_then(|note| {
                note.blocks
                    .iter()
                    .find(|b| b.line == entry.line && b.kind != BlockKind::Frontmatter)
            });

            let inline = extract_inline(&display_text, 0, entry.line);
            let tags: Vec<String> = if let Some(b) = parsed_block
                && !b.tags.is_empty()
            {
                b.tags.clone()
            } else {
                inline.tags
            };
            let links: Vec<String> = inline
                .links
                .into_iter()
                .filter(|l| {
                    matches!(
                        l.kind,
                        LinkKind::Wiki | LinkKind::Embed | LinkKind::Markdown
                    ) && !l.target.is_empty()
                })
                .map(|l| l.target)
                .collect();

            let mut due = None;
            let mut overdue = None;
            let mut reminder = None;
            let mut ticks = Vec::new();

            if let Some(b) = parsed_block {
                if let Some(task) = &b.task
                    && let Some(due_spec) = task.due
                {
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
                }
            }

            out.push(EditorBlock {
                id: format!("blk-{}", entry.uid),
                indent: u32::try_from(entry.depth).unwrap_or(u32::MAX),
                text: display_text,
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
                    text: truncate_chars(clean, 64),
                });
                if headings.len() >= 5 {
                    break;
                }
            }
        }
        headings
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
        self.prune_collapsed();
        true
    }

    fn finish_outcome(&mut self, changed: bool) -> CommandOutcome {
        let source = self.doc.text();
        self.last_synced_source = source.clone();
        CommandOutcome {
            source_changed: changed,
            source,
        }
    }

    fn prune_collapsed(&mut self) {
        if self.collapsed.is_empty() {
            return;
        }
        let live: HashSet<u64> = (0..self.doc.count()).map(|i| self.doc.at(i).uid).collect();
        self.collapsed.retain(|uid| live.contains(uid));
    }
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
