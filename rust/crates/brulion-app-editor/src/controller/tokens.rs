//! The token commands of [`PageController`] (`pagecontroller.cpp`): the task timer and
//! dependencies, reminders and dates written by dialogs, the menus of token chips (in the page,
//! in copies of blocks of this or another file, in a line of text), highlights.
//!
//! Positions are byte offsets of the row's body (or edit text where the C++ says so). The links
//! of the rendered text (`date:`, `reminder:` …) carry UTF-16 ranges as the renderer writes them:
//! [`blocktext::token_chip`] reads them, and the URLs this file builds for it from byte ranges
//! are converted to UTF-16 first.
//!
//! # Differences
//!
//! * `QVariantMap` results are typed: [`TaskInfo`] (the index's relations in
//!   [`TaskInfo::relations`]), [`ChipInfo`] (a [`TokenChip`] with the keys the controller adds),
//!   [`ReminderAt`], [`BlockDates`], [`HighlightResult`], [`TokenEditResult`]; an empty map is
//!   `None`. `QVariant` arguments are [`Value`]s.
//! * `editTokenIn`'s `ref` map is a [`TokenRef`] (`None` for the C++'s empty map).
//! * The index (`taskIndex()`) is the host's: [`EditorHost::has_task_index`] and its questions
//!   (`stopTaskClocksElsewhere` asks it for [`EditorHost::running_clock_paths`]).
//! * The table cells' tokens (`tableCellChip`, `applyTableCellToken`) are the tables stream's.

use std::collections::HashMap;

use brulion_dates::DateSpec;
use brulion_markdown::{TokenEditContext, TokenKind, TokenRef, Value};
use jiff::civil::DateTime;

use super::PageController;
use crate::blocktext::{self, BlockView, TokenChip};
use crate::host::{EditorHost, ValueMap, WriteResult};
use crate::utf16;

/// What a task's menu and hint show (`taskInfo`): the index's relations and this page's clock and
/// subtasks.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TaskInfo {
    pub is_task: bool,
    pub clock_running: bool,
    /// "HH:mm" of the running clock's start, "" without one.
    pub clock_start: String,
    pub clocked_seconds: i64,
    pub progress_done: usize,
    pub progress_total: usize,
    /// The task's `🆔` ("" without one); `None` when the line's block holds no task.
    pub id: Option<String>,
    /// Its `⛔` ids.
    pub depends_on_ids: Vec<String>,
    /// `notebook::taskRelations` of the host's index (`blocked`, `dependsOn`, `dependents` …);
    /// empty without an index. Its own keys above win where both have one.
    pub relations: ValueMap,
}

/// A token chip's menu (`dateChip`, `tokenChipIn`, `textChip`, `editTextChip`): the chip and
/// what the controller adds to the C++'s map.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ChipInfo {
    pub chip: TokenChip,
    /// A day link: the `page:` URL a click opens.
    pub url: Option<String>,
    /// A day link: what "Copy link" copies.
    pub copy_text: Option<String>,
    /// A reminder of a copy or a text: the reminder dialog's date and time (with the default time
    /// when it has none).
    pub dialog_at: Option<String>,
    /// A reminder of a copy or a text: the dialog's context (the text).
    pub context: Option<String>,
}

/// The reminder at a range of a block (`reminderAt`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ReminderAt {
    /// "YYYY-MM-DD HH:mm" (the default reminder time when it has none).
    pub at: String,
    pub alarm: bool,
    /// The block's 🔁 rule as [`brulion_markdown::block_recurrence`] reads it.
    pub recurrence: String,
    pub context: String,
}

/// The dates of a block's first line (`blockDates`): "" for none.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BlockDates {
    pub due: String,
    pub scheduled: String,
    pub start: String,
    pub recurrence: String,
}

/// What [`PageController::set_highlight`] did (`{changed, refused, from, to}`, or the read-only
/// result).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct HighlightResult {
    pub changed: bool,
    pub refused: bool,
    /// The highlighted range of the edit text afterwards (bytes).
    pub from: isize,
    pub to: isize,
    /// "readingMode" when a read-only page refused it, else "".
    pub reason: &'static str,
}

/// What [`PageController::edit_token_in`] did (`{ok, reason, undo}`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TokenEditResult {
    pub ok: bool,
    /// "" | "gone" | "unchanged" | "changed" | "failed" | "readingMode".
    pub reason: &'static str,
    /// The handle [`PageController::undo_token_edit`] takes back (another file), 0 for none.
    pub undo: i32,
}

impl TokenEditResult {
    fn of(ok: bool, reason: &'static str, undo: i32) -> Self {
        TokenEditResult { ok, reason, undo }
    }
}

/// An edit of another file by a token menu, kept for its undo.
#[derive(Debug, Clone)]
struct ForeignEdit {
    path: String,
    before: String,
    after: String,
}

/// The token commands' state: the last edits of other files (`m_foreignEdits`).
#[derive(Debug)]
pub(crate) struct TokensState {
    foreign_edits: HashMap<i32, ForeignEdit>,
    next_foreign_edit: i32,
}

impl Default for TokensState {
    fn default() -> Self {
        TokensState {
            foreign_edits: HashMap::new(),
            next_foreign_edit: 1,
        }
    }
}

/// Only the last few edits of other files can be undone (each holds two copies of the file).
const MAX_FOREIGN_EDITS: i32 = 8;

/// The UTF-16 offset of byte `at` of `text`; `None` past the end or inside a character.
pub(crate) fn utf16_at(text: &str, at: usize) -> Option<usize> {
    text.get(..at).map(utf16::len)
}

/// The byte offset of UTF-16 offset `units` of `text`; `None` past the end or inside a character.
pub(crate) fn byte_at(text: &str, units: usize) -> Option<usize> {
    let mut u = 0;
    for (i, c) in text.char_indices() {
        if u == units {
            return Some(i);
        }
        if u > units {
            return None;
        }
        u += c.len_utf16();
    }
    (u == units).then_some(text.len())
}

/// What the reminder dialog shows for a reminder chip of a block copy or a text
/// (`addReminderDialogData`).
fn add_reminder_dialog_data(info: &mut ChipInfo, context: String, default_time: jiff::civil::Time) {
    if info.chip.kind != "reminder" {
        return;
    }
    let mut at = info.chip.at.clone().unwrap_or_default();
    if info.chip.time.as_deref().unwrap_or("").is_empty() {
        at.push(' ');
        at.push_str(&brulion_dates::clock_time(default_time));
    }
    info.dialog_at = Some(at);
    info.context = Some(context);
}

/// The block of `doc` a copy of it is of (`blockOfCopy`): the block on `line` when it is still
/// that block, else the nearest one with the same text; `None` when no block has that text.
fn block_of_copy(doc: &brulion_markdown::BlockDocument, line: usize, raw: &str) -> Option<usize> {
    let copy = brulion_markdown::BlockDocument::new(raw);
    if copy.is_empty() {
        return None;
    }
    let body = &copy.at(0).body;
    if let Some(at) = doc.index_at_line(line)
        && doc.at(at).body == *body
    {
        return Some(at);
    }
    let mut best: Option<usize> = None;
    for i in 0..doc.count() {
        if doc.at(i).body != *body {
            continue;
        }
        let distance = |k: usize| doc.at(k).line.abs_diff(line);
        if best.is_none_or(|b| distance(i) < distance(b)) {
            best = Some(i);
        }
    }
    best
}

/// `stopTaskClocksElsewhere`: the running clocks of the other notes stopped at `now`; how many
/// notes were written.
pub(crate) fn stop_task_clocks_elsewhere(
    host: &dyn EditorHost,
    now: DateTime,
    zone: &jiff::tz::TimeZone,
    except_path: &str,
) -> usize {
    if !host.has_task_index() {
        return 0;
    }
    let mut files: Vec<String> = host
        .running_clock_paths()
        .into_iter()
        .filter(|p| p != except_path)
        .collect();
    files.sort();
    files.dedup();
    let mut stopped = 0;
    for path in files {
        let Some(before) = host.read(&path) else {
            continue;
        };
        let after = crate::taskhelpers::stop_task_clocks_in(&before, now, zone, None);
        if after != before
            && host.write_if_unchanged(&path, &after, &before) == WriteResult::Written
        {
            stopped += 1;
        }
    }
    stopped
}

impl PageController {
    // --- Tasks: the timer and dependencies ---------------------------------------------------------

    /// What a task's menu shows (`taskInfo`); `is_task` false for a row that holds no task.
    pub fn task_info(&self, row: isize) -> TaskInfo {
        if !self.valid_row(row) || self.model.shape_at(row as usize).task.is_none() {
            return TaskInfo::default();
        }
        let line = self.model.document().at(row as usize).line;
        let content = self.text();
        let mut out = TaskInfo {
            is_task: true,
            ..TaskInfo::default()
        };
        if let Some(host) = &self.host
            && host.has_task_index()
            && !self.path.is_empty()
        {
            out.relations = host.task_relations(&self.path, line);
        }
        // The clock and the subtasks as this page has them now (the index may be a moment behind).
        let book = brulion_markdown::task_logbook(&content, line, &self.time_zone);
        if let Some(running) = book.running() {
            out.clock_running = true;
            out.clock_start = brulion_dates::clock_time(running.start.time());
        }
        out.clocked_seconds = brulion_markdown::clocked_seconds(&book.clocks, &self.time_zone);
        let note = brulion_markdown::parse_note(
            &self.path,
            &content,
            &self.host_vault_config(),
            &self.time_zone,
        );
        let block = brulion_markdown::block_at_line(&note, line);
        let progress = block
            .map(|b| brulion_markdown::subtask_progress(&note, b))
            .unwrap_or_default();
        out.progress_done = progress.done;
        out.progress_total = progress.total;
        if let Some(task) = block.and_then(|b| note.blocks[b].task.as_ref()) {
            out.id = Some(task.id.clone());
            out.depends_on_ids = task.depends_on.clone();
        }
        out
    }

    /// The task's timer started (the notebook's other running clocks stopped first) or stopped;
    /// one undo step.
    pub fn toggle_task_clock(&mut self, row: isize) -> bool {
        if self.refuses_edit()
            || !self.valid_row(row)
            || self.model.shape_at(row as usize).task.is_none()
        {
            return false;
        }
        let now = self.current_date_time();
        let line = self.model.document().at(row as usize).line;
        let before = self.text();
        let after = if brulion_markdown::task_logbook(&before, line, &self.time_zone)
            .running()
            .is_some()
        {
            brulion_markdown::stop_task_clock(&before, line, now, &self.time_zone)
        } else {
            if let Some(host) = self.host.clone() {
                stop_task_clocks_elsewhere(host.as_ref(), now, &self.time_zone, &self.path);
            }
            let stopped =
                crate::taskhelpers::stop_task_clocks_in(&before, now, &self.time_zone, Some(line));
            brulion_markdown::start_task_clock(&stopped, line, now, &self.time_zone)
        };
        if after == before {
            return false;
        }
        self.replace_whole_text_step(&after);
        true
    }

    /// The dependency picker's tasks (`notebook::dependencyCandidates`: this task left out); none
    /// without the host's index.
    pub fn dependency_candidates(
        &self,
        row: isize,
        text_filter: &str,
        limit: usize,
    ) -> Vec<ValueMap> {
        let Some(host) = self.host.as_ref().filter(|h| h.has_task_index()) else {
            return Vec::new();
        };
        let line = self
            .valid_row(row)
            .then(|| self.model.document().at(row as usize).line);
        host.dependency_candidates(text_filter, &self.path, line, limit)
    }

    /// `row`'s task waits for the task at `other_line` of `path` (`⛔ id`; the other task gets an
    /// id when it has none — written into its file when that is another one); one undo step.
    pub fn add_task_dependency(&mut self, row: isize, path: &str, other_line: isize) -> bool {
        if self.refuses_edit()
            || !self.valid_row(row)
            || self.model.shape_at(row as usize).task.is_none()
        {
            return false;
        }
        let host = self.host.clone();
        let line = self.model.document().at(row as usize).line;
        let mut content = self.text();
        let index_has = |id: &str| {
            host.as_ref()
                .is_some_and(|h| h.has_task_index() && h.has_task_id(id))
        };
        let id = if path == self.path {
            let Ok(other_line) = usize::try_from(other_line) else {
                return false;
            };
            match brulion_markdown::task_block_line(&content, other_line) {
                Some(other) if other != line => {}
                _ => return false,
            }
            let note = brulion_markdown::parse_note(
                &self.path,
                &content,
                &self.host_vault_config(),
                &self.time_zone,
            );
            let Some(b) = brulion_markdown::block_at_line(&note, other_line) else {
                return false;
            };
            let mut found = note.blocks[b]
                .task
                .as_ref()
                .map(|t| t.id.clone())
                .unwrap_or_default();
            if found.is_empty() {
                let text = content.clone();
                found = brulion_markdown::generate_task_id(|c| index_has(c) || text.contains(c));
                content = brulion_markdown::set_task_id(&content, other_line, &found);
            }
            found
        } else {
            let Some(host) = host.as_ref() else {
                return false;
            };
            let Ok(other_line) = usize::try_from(other_line) else {
                return false;
            };
            let Some(other) = host.read(path) else {
                return false;
            };
            let note = brulion_markdown::parse_note(
                path,
                &other,
                &self.host_vault_config(),
                &self.time_zone,
            );
            let Some(task) = brulion_markdown::block_at_line(&note, other_line)
                .and_then(|b| note.blocks[b].task.clone())
            else {
                return false;
            };
            let mut found = task.id.clone();
            if found.is_empty() {
                let text = content.clone();
                found = brulion_markdown::generate_task_id(|c| {
                    index_has(c) || text.contains(c) || other.contains(c)
                });
                let written = brulion_markdown::set_task_id(&other, other_line, &found);
                if host.write_if_unchanged(path, &written, &other) != WriteResult::Written {
                    return false;
                }
            }
            found
        };
        let after = brulion_markdown::add_task_dependency(&content, line, &id);
        if after == self.text() {
            return false;
        }
        self.replace_whole_text_step(&after);
        true
    }

    /// `row`'s task no longer waits for `id`; one undo step.
    pub fn remove_task_dependency(&mut self, row: isize, id: &str) -> bool {
        if self.refuses_edit() || !self.valid_row(row) {
            return false;
        }
        let before = self.text();
        let after = brulion_markdown::remove_task_dependency(
            &before,
            self.model.document().at(row as usize).line,
            id,
        );
        if after == before {
            return false;
        }
        self.replace_whole_text_step(&after);
        true
    }

    /// The page's text replaced in one undo step, the focus kept (the task commands' tail).
    fn replace_whole_text_step(&mut self, after: &str) {
        self.begin_command();
        self.replace_text_in_command(after);
        let focus = self.current_focus();
        self.end_command(focus);
        self.emit(super::ControllerEvent::EditingRowChanged);
        self.emit_edit_text_reset();
        self.sync_model();
    }

    // --- Text of a block ---------------------------------------------------------------------------

    /// `from..to` of `row`'s body, when it still reads `text`, replaced by `replacement`.
    pub fn replace_in_body(
        &mut self,
        row: isize,
        from: isize,
        to: isize,
        text: &str,
        replacement: &str,
    ) -> bool {
        if self.refuses_edit() || !self.valid_row(row) {
            return false;
        }
        let body = self.model.document().at(row as usize).body.clone();
        if from < 0
            || to < from
            || to as usize > body.len()
            || body.get(from as usize..to as usize) != Some(text)
        {
            return false;
        }
        let updated = format!(
            "{}{replacement}{}",
            &body[..from as usize],
            &body[to as usize..]
        );
        self.edit_body(row, &updated, -2);
        self.sync_model();
        true
    }

    /// `from..to` of `row`'s edit text highlighted in `color` ("" removes the highlight there:
    /// `markdown::setHighlight`); one undo step.
    pub fn set_highlight(
        &mut self,
        row: isize,
        from: isize,
        to: isize,
        color: &str,
    ) -> HighlightResult {
        if self.refuses_edit() {
            return HighlightResult {
                from: -1,
                to: -1,
                reason: "readingMode",
                ..HighlightResult::default()
            };
        }
        let mut out = HighlightResult {
            from,
            to,
            ..HighlightResult::default()
        };
        if !self.valid_row(row) {
            return out;
        }
        let mut c = None;
        if !color.is_empty() {
            c = brulion_markdown::parse_highlight_color_name(color);
            if c.is_none() {
                return out;
            }
        }
        let edit = self.edit_text_at(row);
        let snap = |p: isize| blocktext::snap_to_character(&edit, p.max(0) as usize);
        let r = brulion_markdown::set_highlight(&edit, snap(from), snap(to), c);
        out.from = r.from as isize;
        out.to = r.to as isize;
        out.refused = r.refused;
        if !r.changed {
            return out;
        }
        let body = blocktext::body_with_edit_text(self.model.document().at(row as usize), &r.text);
        self.edit_body(row, &body, r.to as isize);
        self.sync_model();
        out.changed = true;
        out
    }

    // --- Reminders and dates set by dialogs ----------------------------------------------------------

    /// A reminder ("YYYY-MM-DD HH:mm") on `row` with `recurrence` as the block's 🔁 rule: in place
    /// of the token at `from..to` of the body (an edited reminder: "" recurrence removes the
    /// rule), else added (`from` -1).
    pub fn set_reminder(
        &mut self,
        row: isize,
        at: &str,
        alarm: bool,
        recurrence: &str,
        from: isize,
        to: isize,
    ) {
        if self.refuses_edit() || !self.valid_row(row) {
            return;
        }
        let body = self.model.document().at(row as usize).body.clone();
        self.write_reminder(row, &body, at, alarm, recurrence, from, to, false);
    }

    /// The date dialog switched to "Reminder" / "Alarm": the `field` date's token ("due" |
    /// "scheduled" | "start") becomes the reminder where it is (the rule kept); without one the
    /// reminder is added.
    pub fn set_reminder_for(&mut self, row: isize, field: &str, at: &str, alarm: bool) {
        if self.refuses_edit() || !self.valid_row(row) {
            return;
        }
        let kind = match field {
            "due" => TokenKind::Due,
            "scheduled" => TokenKind::Scheduled,
            "start" => TokenKind::Start,
            _ => return,
        };
        let body = self.model.document().at(row as usize).body.clone();
        let range = brulion_markdown::find_first_line_token(&body, kind);
        let (from, to) = range.map_or((-1, -1), |(f, t)| (f as isize, t as isize));
        self.write_reminder(row, &body, at, alarm, "", from, to, true);
    }

    #[allow(clippy::too_many_arguments)]
    fn write_reminder(
        &mut self,
        row: isize,
        old_body: &str,
        at: &str,
        alarm: bool,
        recurrence: &str,
        from: isize,
        to: isize,
        keep_rule: bool,
    ) {
        let Some(spec) = brulion_dates::parse_date_spec(at.trim()) else {
            return;
        };
        let token = brulion_markdown::format_reminder_token(&spec, alarm);
        let editing_existing = from >= 0 && to > from;
        let mut body = if editing_existing {
            blocktext::replace_token_range(old_body, from as usize, to as usize, &token)
        } else {
            blocktext::set_first_line_token(old_body, TokenKind::Reminder, &token, true)
        };
        // The block's 🔁 rule as the dialog left it: only the rule's own text changes.
        let mut rule_token = String::new();
        if !recurrence.trim().is_empty() {
            let mut rule = brulion_dates::canonical_recurrence(recurrence);
            if rule.is_empty() {
                rule = recurrence.trim().to_owned();
            }
            rule_token = format!("🔁 {rule}");
            body = brulion_markdown::set_block_recurrence(&body, recurrence);
        } else if editing_existing && !keep_rule {
            body = brulion_markdown::set_block_recurrence(&body, "");
        }
        // The caret at the end of the edited text stays after what was written, with a space
        // after it (not saved while nothing follows it: remember_editor_space()).
        let caret_at_end = self.editing_row() == row
            && self.cursor_in_current() >= self.edit_text_at(row).len() as isize;
        let mut tail = String::new();
        for written in [&token, &rule_token] {
            if !caret_at_end || written.is_empty() {
                continue;
            }
            if body.ends_with(written.as_str()) {
                body.push(' ');
            } else if !body.ends_with(&format!("{written} ")) {
                continue;
            }
            tail = format!("{written} ");
            break;
        }
        if !tail.is_empty() {
            self.remember_editor_space(row, &tail);
        }
        self.edit_body(row, &body, -2);
        self.sync_model();
    }

    /// The token at `from..to` of `row`'s body removed (with its space).
    pub fn remove_token(&mut self, row: isize, from: isize, to: isize) {
        if self.refuses_edit() || !self.valid_row(row) || from < 0 || to < 0 {
            return;
        }
        let body = self.model.document().at(row as usize).body.clone();
        let updated = blocktext::replace_token_range(&body, from as usize, to as usize, "");
        self.edit_body(row, &updated, -2);
        self.sync_model();
    }

    /// The `field` date ("due" | "scheduled" | "start") of `row` set to the canonical `spec`
    /// ("" removes it; anything else is ignored).
    pub fn set_date_token(&mut self, row: isize, field: &str, spec: &str) {
        if self.refuses_edit() || !self.valid_row(row) {
            return;
        }
        let (kind, emoji) = match field {
            "due" => (TokenKind::Due, "📅"),
            "scheduled" => (TokenKind::Scheduled, "⏳"),
            "start" => (TokenKind::Start, "🛫"),
            _ => return,
        };
        let mut token = String::new();
        if !spec.trim().is_empty() {
            let Some(parsed) = brulion_dates::parse_date_spec(spec.trim()) else {
                return;
            };
            token = format!("{emoji} {parsed}");
        }
        let body = self.model.document().at(row as usize).body.clone();
        let updated = blocktext::set_first_line_token(&body, kind, &token, false);
        self.edit_body(row, &updated, -2);
        self.sync_model();
    }

    /// The block's 🔁 rule set to `rule` (only the rule's text changes; "" removes it).
    pub fn set_recurrence(&mut self, row: isize, rule: &str) {
        if self.refuses_edit() || !self.valid_row(row) {
            return;
        }
        let body = self.model.document().at(row as usize).body.clone();
        let updated = brulion_markdown::set_block_recurrence(&body, rule);
        self.edit_body(row, &updated, -2);
        self.sync_model();
    }

    /// The reminder at `from..to` of `row`'s body (the reminder dialog's values).
    pub fn reminder_at(&self, row: isize, from: isize, to: isize) -> Option<ReminderAt> {
        if !self.valid_row(row) {
            return None;
        }
        let body = &self.model.document().at(row as usize).body;
        if from < 0 || to as usize > body.len() || to <= from {
            return None;
        }
        let part = body.get(from as usize..to as usize)?;
        for t in brulion_markdown::find_tokens(part) {
            if t.kind != TokenKind::Reminder && t.kind != TokenKind::ReminderCompat {
                continue;
            }
            let Some(mut spec) = t.spec() else { continue };
            if spec.time.is_none() {
                spec.time = Some(self.host_vault_config().default_reminder_time);
            }
            return Some(ReminderAt {
                at: spec.to_string(),
                alarm: t.alarm,
                recurrence: brulion_markdown::block_recurrence(body),
                context: self.block_context(row),
            });
        }
        None
    }

    /// Where `row`'s edit text starts in its body (bytes).
    pub fn edit_offset_at(&self, row: isize) -> usize {
        if self.valid_row(row) {
            self.model.shape_at(row as usize).edit_offset
        } else {
            0
        }
    }

    /// [`PageController::date_chip`]'s URL ("" without one).
    pub fn date_chip_url(&self, row: isize, url: &str) -> String {
        self.date_chip(row, url)
            .and_then(|c| c.url)
            .unwrap_or_default()
    }

    /// A reminder chip of the edited block (its range `from..to` in bytes of the edit text): what
    /// [`PageController::date_chip`] gives for it (body ranges); `None` for no reminder there.
    pub fn edit_text_chip(&self, row: isize, from: isize, to: isize) -> Option<ChipInfo> {
        if !self.valid_row(row) || from < 0 || to <= from {
            return None;
        }
        let shape = self.model.shape_at(row as usize);
        let u_from = utf16_at(&shape.edit_text, from as usize)?;
        let u_to = utf16_at(&shape.edit_text, to as usize)?;
        let config = self.host_vault_config();
        let body = &self.model.document().at(row as usize).body;
        let chip = blocktext::token_chip(
            body,
            &format!("reminder:{u_from}-{u_to}"),
            shape.edit_offset,
            shape.task.is_some(),
            &config,
        )?;
        (chip.kind == "reminder").then(|| ChipInfo {
            chip,
            ..ChipInfo::default()
        })
    }

    /// The menu of a token link (`date:`, `reminder:`, `recur:`, `prio:`, `day:`) of `row`'s
    /// rendered text; a day link also gets the `page:` URL it opens and the text "Copy link"
    /// copies.
    pub fn date_chip(&self, row: isize, url: &str) -> Option<ChipInfo> {
        if !self.valid_row(row) {
            return None;
        }
        let config = self.host_vault_config();
        let shape = self.model.shape_at(row as usize);
        let offset = self.model.render_offset_at(row as usize);
        let body = &self.model.document().at(row as usize).body;
        let chip = blocktext::token_chip(body, url, offset, shape.task.is_some(), &config)?;
        let mut info = ChipInfo {
            chip,
            ..ChipInfo::default()
        };
        if info.chip.kind == "day" {
            let target = info.chip.target.clone().unwrap_or_default();
            let page_url = format!("page:{}", brulion_qt::percent_encoded(&target));
            info.copy_text = Some(
                self.link_menu(&page_url, "")
                    .map(|m| m.copy_text)
                    .unwrap_or_default(),
            );
            info.url = Some(page_url);
        }
        Some(info)
    }

    /// What token menus need to edit (`tokenEditContext`).
    pub fn token_edit_context(&self) -> TokenEditContext {
        let config = self.host_vault_config();
        TokenEditContext {
            today: self.today(),
            default_reminder_time: config.default_reminder_time,
            config,
        }
    }

    /// One edit of a token menu on body range `from..to` of `row` (`markdown::applyTokenAction`);
    /// one undo step. The edited row's caret after the token moves with the text after it.
    pub fn apply_token_action(
        &mut self,
        row: isize,
        from: isize,
        to: isize,
        action: &str,
        a: &Value,
        b: &Value,
    ) -> bool {
        if self.refuses_edit() || !self.valid_row(row) || from < 0 || to < 0 {
            return false;
        }
        let body = self.model.document().at(row as usize).body.clone();
        let edited = brulion_markdown::apply_token_action(
            &body,
            from as usize,
            to as usize,
            action,
            a,
            b,
            &self.token_edit_context(),
        );
        if edited == body {
            return false;
        }
        let mut caret: isize = -2;
        let cursor = self.cursor_in_current();
        if self.editing_row() == row && cursor >= 0 {
            let offset = self.model.shape_at(row as usize).edit_offset as isize;
            // (Inside the token: after it.) The text after the caret that the edit left as it was.
            let at = (cursor + offset).max(if cursor + offset > from { to } else { 0 });
            let common = super::common_suffix(&body, &edited, usize::MAX) as isize;
            if at >= from {
                caret = (edited.len() as isize - (body.len() as isize - at).min(common) - offset)
                    .max(0);
            }
        }
        self.edit_body(row, &edited, caret);
        self.sync_model();
        true
    }

    /// The menu of a token link `url` of a block's copy (`raw`: its Markdown as a query result or
    /// an embed has it) — [`PageController::date_chip`]'s, with the token's [`TokenRef`]
    /// (`chip.token_ref`) for [`PageController::edit_token_in`]; `None` when there is none.
    pub fn token_chip_in(&self, raw: &str, url: &str) -> Option<ChipInfo> {
        if url.starts_with("day:") {
            return None;
        }
        let doc = brulion_markdown::BlockDocument::new(raw);
        if doc.is_empty() {
            return None;
        }
        let e = doc.at(0);
        let shape = blocktext::shape_of(e);
        // Where the rendered text starts in the body (a heading in a list item).
        let offset =
            if shape.view == BlockView::Heading && e.kind != brulion_markdown::BlockKind::Heading {
                shape.edit_offset
            } else {
                0
            };
        let config = self.host_vault_config();
        let chip = blocktext::token_chip(&e.body, url, offset, shape.task.is_some(), &config)?;
        chip.token_ref.as_ref()?;
        let mut info = ChipInfo {
            chip,
            ..ChipInfo::default()
        };
        add_reminder_dialog_data(
            &mut info,
            blocktext::plain_text_of(e, 120),
            config.default_reminder_time,
        );
        Some(info)
    }

    /// A token menu's edit on the token `token_ref` of the copy `raw` of the block at `line` of
    /// `path`: this page's block in the editor (an undo step), another file's written
    /// compare-and-swap (undone by [`PageController::undo_token_edit`] with `undo`).
    #[allow(clippy::too_many_arguments)]
    pub fn edit_token_in(
        &mut self,
        path: &str,
        line: isize,
        raw: &str,
        token_ref: Option<&TokenRef>,
        action: &str,
        a: &Value,
        b: &Value,
    ) -> TokenEditResult {
        if self.refuses_edit() {
            return TokenEditResult::of(false, "readingMode", 0);
        }
        let (Some(r), Ok(line)) = (token_ref, usize::try_from(line)) else {
            return TokenEditResult::of(false, "gone", 0);
        };
        if path.is_empty() {
            return TokenEditResult::of(false, "gone", 0);
        }
        if path == self.path {
            // This page: the block the copy is of, wherever it is now.
            let Some(row) = block_of_copy(self.model.document(), line, raw) else {
                return TokenEditResult::of(false, "gone", 0);
            };
            let Some((from, to)) =
                brulion_markdown::find_token_ref(&self.model.document().at(row).body, r)
            else {
                return TokenEditResult::of(false, "gone", 0);
            };
            return if self.apply_token_action(
                row as isize,
                from as isize,
                to as isize,
                action,
                a,
                b,
            ) {
                TokenEditResult::of(true, "", 0)
            } else {
                TokenEditResult::of(false, "unchanged", 0)
            };
        }
        let Some(host) = self.host.clone() else {
            return TokenEditResult::of(false, "failed", 0);
        };
        let Some(before) = host.read(path) else {
            return TokenEditResult::of(false, "gone", 0);
        };
        let doc = brulion_markdown::BlockDocument::new(&before);
        let Some(block) = block_of_copy(&doc, line, raw) else {
            return TokenEditResult::of(false, "gone", 0); // the block changed or went since the copy was made
        };
        let after = brulion_markdown::edit_block_token(
            &before,
            doc.at(block).line,
            r,
            action,
            a,
            b,
            &self.token_edit_context(),
        );
        if after == before {
            let there = brulion_markdown::find_token_ref(&doc.at(block).body, r).is_some();
            return TokenEditResult::of(false, if there { "unchanged" } else { "gone" }, 0);
        }
        match host.write_if_unchanged(path, &after, &before) {
            WriteResult::Written => {}
            WriteResult::Changed => return TokenEditResult::of(false, "changed", 0),
            WriteResult::Failed => return TokenEditResult::of(false, "failed", 0),
        }
        let handle = self.tokens.next_foreign_edit;
        self.tokens.next_foreign_edit += 1;
        self.tokens.foreign_edits.insert(
            handle,
            ForeignEdit {
                path: path.to_owned(),
                before,
                after,
            },
        );
        self.tokens
            .foreign_edits
            .remove(&(handle - MAX_FOREIGN_EDITS));
        TokenEditResult::of(true, "", handle)
    }

    /// What [`PageController::edit_token_in`] changed in another file put back — only while the
    /// file still holds that edit (once).
    pub fn undo_token_edit(&mut self, undo: i32) -> bool {
        if self.refuses_edit()
            || self.host.is_none()
            || !self.tokens.foreign_edits.contains_key(&undo)
        {
            return false;
        }
        let Some(edit) = self.tokens.foreign_edits.remove(&undo) else {
            return false;
        };
        let host = self.host.clone().expect("checked");
        // A page renamed or deleted since the edit must not come back under its old name.
        if host.read(&edit.path).is_none() {
            return false;
        }
        host.write_if_unchanged(&edit.path, &edit.before, &edit.after) == WriteResult::Written
    }

    /// The menu of the token at `from..to` (bytes) of `text` (a line of source mode, a property):
    /// as [`PageController::date_chip`] with the range in that text.
    pub fn text_chip(&self, text: &str, from: isize, to: isize) -> Option<ChipInfo> {
        let u_from = utf16_at(text, usize::try_from(from).ok()?)?;
        let u_to = utf16_at(text, usize::try_from(to).ok()?)?;
        let config = self.host_vault_config();
        let chip =
            blocktext::token_chip(text, &format!("date:{u_from}-{u_to}"), 0, false, &config)?;
        let mut info = ChipInfo {
            chip,
            ..ChipInfo::default()
        };
        let context = brulion_qt::simplified(&brulion_markdown::strip_tokens(text));
        add_reminder_dialog_data(&mut info, context, config.default_reminder_time);
        Some(info)
    }

    /// [`PageController::apply_token_action`] on `from..to` of `text`: the text it makes.
    pub fn text_token_action(
        &self,
        text: &str,
        from: isize,
        to: isize,
        action: &str,
        a: &Value,
        b: &Value,
    ) -> String {
        if from < 0 || to < 0 {
            return text.to_owned();
        }
        brulion_markdown::apply_token_action(
            text,
            from as usize,
            to as usize,
            action,
            a,
            b,
            &self.token_edit_context(),
        )
    }

    /// The date of the token at `from..to` of `row`'s body set to `spec` ("" removes the token).
    pub fn set_date_token_at(&mut self, row: isize, from: isize, to: isize, spec: &str) {
        if self.refuses_edit() || !self.valid_row(row) || from < 0 || to < 0 {
            return;
        }
        let (from, to) = (from as usize, to as usize);
        let body = self.model.document().at(row as usize).body.clone();
        if blocktext::date_token_at(&body, from, to).is_none() {
            return;
        }
        if spec.trim().is_empty() {
            self.edit_body(
                row,
                &blocktext::replace_token_range(&body, from, to, ""),
                -2,
            );
        } else if let Some(parsed) = brulion_dates::parse_date_spec(spec.trim()) {
            self.edit_body(
                row,
                &blocktext::set_token_date(&body, from, to, &parsed),
                -2,
            );
        }
        self.sync_model();
    }

    /// The date of the token at `from..to` moved by `days` and `minutes`.
    pub fn shift_date_token_at(
        &mut self,
        row: isize,
        from: isize,
        to: isize,
        days: i32,
        minutes: i32,
    ) {
        if self.refuses_edit() || !self.valid_row(row) || from < 0 || to < 0 {
            return;
        }
        let (from, to) = (from as usize, to as usize);
        let body = self.model.document().at(row as usize).body.clone();
        let Some(spec) = blocktext::date_token_at(&body, from, to).and_then(|t| t.spec()) else {
            return;
        };
        let default_time = self.host_vault_config().default_reminder_time;
        let Some(shifted) = blocktext::shifted_spec(&spec, days, minutes, default_time) else {
            return;
        };
        self.edit_body(
            row,
            &blocktext::set_token_date(&body, from, to, &shifted),
            -2,
        );
        self.sync_model();
    }

    /// The date of the token at `from..to` set to today + `days` (its time kept).
    pub fn move_date_token_to(&mut self, row: isize, from: isize, to: isize, days: i32) {
        if self.refuses_edit() || !self.valid_row(row) || from < 0 || to < 0 {
            return;
        }
        let (from, to) = (from as usize, to as usize);
        let body = self.model.document().at(row as usize).body.clone();
        let Some(t) = blocktext::date_token_at(&body, from, to) else {
            return;
        };
        let Ok(day) = self
            .today()
            .checked_add(jiff::Span::new().days(i64::from(days)))
        else {
            return;
        };
        let spec = DateSpec::new(day, t.time);
        self.edit_body(row, &blocktext::set_token_date(&body, from, to, &spec), -2);
        self.sync_model();
    }

    /// The reminder at `from..to` made an alarm or a plain reminder.
    pub fn set_reminder_alarm_at(&mut self, row: isize, from: isize, to: isize, alarm: bool) {
        if self.refuses_edit() || !self.valid_row(row) || from < 0 || to < 0 {
            return;
        }
        let body = self.model.document().at(row as usize).body.clone();
        let updated = blocktext::set_reminder_alarm(&body, from as usize, to as usize, alarm);
        self.edit_body(row, &updated, -2);
        self.sync_model();
    }

    /// The block's text for dialogs (at most 120 UTF-16 units).
    pub fn block_context(&self, row: isize) -> String {
        if self.valid_row(row) {
            blocktext::plain_text_of(self.model.document().at(row as usize), 120)
        } else {
            String::new()
        }
    }

    /// The dates of `row`'s first line and its 🔁 rule.
    pub fn block_dates(&self, row: isize) -> BlockDates {
        let mut out = BlockDates::default();
        if !self.valid_row(row) {
            return out;
        }
        let body = &self.model.document().at(row as usize).body;
        let first = body.find('\n').map_or(body.as_str(), |nl| &body[..nl]);
        for t in brulion_markdown::find_tokens(&brulion_markdown::mask_inline_code(first)) {
            let spec = || t.spec().map(|s| s.to_string()).unwrap_or_default();
            match t.kind {
                TokenKind::Due => out.due = spec(),
                TokenKind::Scheduled => out.scheduled = spec(),
                TokenKind::Start => out.start = spec(),
                _ => {}
            }
        }
        // The rule at the start of the 🔁 token's text (words after it are no part of it).
        out.recurrence = brulion_markdown::block_recurrence(body);
        out
    }

    /// `[[<the daily note's title>]]` of the day `date` ("YYYY-MM-DD…"); "" for no date.
    pub fn journal_link(&self, date: &str) -> String {
        let head: String = date.chars().take(10).collect();
        let Some(d) = brulion_dates::parse_iso_date(&head) else {
            return String::new();
        };
        let config = self.host_vault_config();
        let path = brulion_markdown::journal_path_for_date(d, &config, brulion_dates::QtLocale::C);
        format!("[[{}]]", brulion_util::paths::page_title(&path))
    }
}
