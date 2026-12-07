//! `PlanningActions` (`planningactions.h`): the edits the planning views make, through an
//! `EditorHost` (the shell's: atomic writes, history, index update, open editors reload):
//! toggling and setting a task's status, the task's clock, dependencies, undo, appending a block
//! to a page, the token menus' edits, "Add date", deleting a task, reminders (adding, snoozing),
//! the link menu's texts and navigation, and the lines the calendar and quick add write.
//!
//! Before changing a task the file is read again and the task is looked up at `line`; when the
//! line moved (the index was a moment behind) the task with the same text nearest to it is used,
//! and when it is gone nothing is written (`false` + [`ActionsEvent::Failed`]). Pure line edits:
//! everything else in the file stays byte-for-byte.
//!
//! Differences from the C++: the object has two collaborators — `editor` (the `EditorHost`: files,
//! navigation, links, the status-history setting) and `planning` (the open vault's index, the
//! clock; the C++ takes the index from its `vaultIndex` property and `host.taskIndex()`, both
//! the shell's one); `QVariantMap` results are structs; the property signals are the facade's
//! (this type emits `UndoChanged`, `TaskChanged`, `ClockToggled` and `Failed`); a zone for clocks is
//! the index's; positions and lines are `usize`.

use std::collections::HashSet;
use std::rc::Rc;

use brulion_app_editor::clipboard::{ClipboardMode, clipboard};
use brulion_app_editor::controller::links::link_part_route;
use brulion_app_editor::host::{EditorHost, ValueMap, WriteResult};
use brulion_app_editor::taskhelpers::stop_task_clocks_in;
use brulion_dates::{DateSpec, Now, UiLocale};
use brulion_markdown::{
    BlockDocument, StatusLogOptions, TokenKind, TokenRef, Value, VaultConfig, block_at_line,
    find_token_ref, parse_note, token_at,
};
use brulion_tr::tr;
use jiff::civil::{Date, DateTime};
use jiff::tz::TimeZone;

use crate::host::{PlanningHost, read_index};
use crate::util::{
    human_date, is_closed, parse_iso_date, plain_text, priority_name, reminder_line,
    status_from_name, status_name, task_line,
};

/// What the actions tell their owner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActionsEvent {
    /// `canUndo` may have changed.
    UndoChanged,
    /// A task's status was written (`status`: the new status name, "" for no status).
    TaskChanged {
        path: String,
        line: usize,
        status: String,
    },
    /// A task's clock started (`running`) or stopped.
    ClockToggled {
        path: String,
        line: usize,
        running: bool,
    },
    /// Something could not be done (translated message for a toast).
    Failed(String),
}

/// What a token menu shows besides the models' values (`tokenMenu`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TokenMenu {
    /// The block's 🔁 rule as the menu edits it, or the 🔁 token's own.
    pub rule: String,
    /// The priority's name, "" = none.
    pub priority: String,
    /// A Logseq `[#A]` priority.
    pub logseq: bool,
}

/// The quick add preview (`parseQuickAdd`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct QuickAddPreview {
    pub ok: bool,
    pub text: String,
    pub line: String,
    pub phrase: String,
    /// "YYYY-MM-DD", "" without.
    pub date: String,
    /// "HH:mm", "" without.
    pub time: String,
    pub has_time: bool,
    /// "reminder" | "due" | "task".
    pub kind: String,
    /// Human: "jutro 09:00".
    pub when: String,
}

#[derive(Debug, Clone)]
struct UndoSnapshot {
    path: String,
    before: String,
    after: String,
}

/// The edits of the planning views.
pub struct PlanningActions {
    editor: Rc<dyn EditorHost>,
    planning: Rc<dyn PlanningHost>,
    today: String,
    now: String,
    week_start: i32,
    locale: String,
    undo: Option<UndoSnapshot>,
    events: Vec<ActionsEvent>,
}

impl std::fmt::Debug for PlanningActions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PlanningActions")
            .field("can_undo", &self.undo.is_some())
            .finish()
    }
}

/// "YYYY-MM-DD HH:mm" as a date and time.
fn parse_local_time(text: &str) -> Option<DateTime> {
    if text.len() != 16 || text.as_bytes()[10] != b' ' {
        return None;
    }
    let date = brulion_dates::parse_iso_date(&text[..10])?;
    let time = brulion_dates::parse_clock_time(&text[11..])?;
    Some(date.to_datetime(time))
}

impl PlanningActions {
    pub fn new(editor: Rc<dyn EditorHost>, planning: Rc<dyn PlanningHost>) -> Self {
        PlanningActions {
            editor,
            planning,
            today: String::new(),
            now: String::new(),
            week_start: 0,
            locale: "pl".to_owned(),
            undo: None,
            events: Vec::new(),
        }
    }

    /// The signals since the last call, in order.
    pub fn take_events(&mut self) -> Vec<ActionsEvent> {
        std::mem::take(&mut self.events)
    }

    /// The host was replaced (`setHost`): the undo is forgotten.
    pub fn host_changed(&mut self) {
        self.undo = None;
        self.events.push(ActionsEvent::UndoChanged);
    }

    pub fn set_today(&mut self, today: &str) {
        self.today = today.to_owned();
    }

    pub fn set_now(&mut self, now: &str) {
        self.now = now.to_owned();
    }

    pub fn set_week_start(&mut self, week_start: i32) {
        self.week_start = week_start;
    }

    pub fn set_locale(&mut self, locale: &str) {
        self.locale = locale.to_owned();
    }

    /// `undo()` can put the last change back.
    pub fn can_undo(&self) -> bool {
        self.undo.is_some()
    }

    fn current_day(&self) -> Date {
        parse_iso_date(&self.today).unwrap_or_else(|| self.current_time().date())
    }

    fn current_time(&self) -> DateTime {
        parse_local_time(&self.now).unwrap_or_else(|| self.planning.now())
    }

    fn config(&self) -> VaultConfig {
        read_index(&*self.planning, |i| {
            i.map(|i| i.config().clone()).unwrap_or_default()
        })
    }

    fn zone(&self) -> TimeZone {
        read_index(&*self.planning, |i| {
            i.map(|i| i.time_zone().clone()).unwrap_or(TimeZone::UTC)
        })
    }

    fn fail(&mut self, message: String) -> bool {
        self.events.push(ActionsEvent::Failed(message));
        false
    }

    fn write_change(&mut self, path: &str, before: &str, after: &str) -> bool {
        if !self.editor.write(path, after) {
            return self.fail(tr!(
                "brulion::planning::PlanningActions",
                "The change could not be saved."
            ));
        }
        self.undo = Some(UndoSnapshot {
            path: path.to_owned(),
            before: before.to_owned(),
            after: after.to_owned(),
        });
        self.events.push(ActionsEvent::UndoChanged);
        true
    }

    fn fail_read(&mut self) -> bool {
        self.fail(tr!(
            "brulion::planning::PlanningActions",
            "The page could not be read."
        ))
    }

    fn fail_task_changed(&mut self) -> bool {
        self.fail(tr!(
            "brulion::planning::PlanningActions",
            "The task was changed in the meantime."
        ))
    }

    /// The task on `line` of `content` (or the one with plain text `text` nearest to it): its
    /// line, `None` when there is none.
    pub fn locate_task(&self, path: &str, content: &str, line: usize, text: &str) -> Option<usize> {
        let note = parse_note(path, content, &self.config(), &self.zone());
        let mut best: Option<usize> = None; // the nearest task with that text
        for t in &note.tasks {
            let same_text = text.is_empty() || plain_text(&t.text) == text;
            if same_text && t.line == line {
                return Some(line);
            }
            if same_text
                && !text.is_empty()
                && best.is_none_or(|b| t.line.abs_diff(line) < b.abs_diff(line))
            {
                best = Some(t.line);
            }
        }
        best
    }

    /// The status log options: the host's setting and the time of a change now (the ✅ date is
    /// today's: `today` may be set without `now`).
    fn status_log(&self) -> StatusLogOptions {
        let t = self.current_time();
        let now = if self.now.is_empty() {
            self.current_day().at(t.hour(), t.minute(), t.second(), 0)
        } else {
            t
        };
        StatusLogOptions {
            history: self.editor.task_status_history(),
            now,
        }
    }

    /// Stops the clocks running in other files of the notebook (one at a time); the number of
    /// files written.
    fn stop_task_clocks_elsewhere(&self, now: DateTime, except_path: &str) -> usize {
        let zone = self.zone();
        let files: Vec<String> = read_index(&*self.planning, |index| {
            let mut seen = HashSet::new();
            let mut out = Vec::new();
            if let Some(index) = index {
                for p in brulion_notebook::tasktools::running_clock_places(index) {
                    if p.path != except_path && seen.insert(p.path.clone()) {
                        out.push(p.path);
                    }
                }
            }
            out
        });
        let mut stopped = 0;
        for path in files {
            let Some(before) = self.editor.read(&path) else {
                continue;
            };
            let after = stop_task_clocks_in(&before, now, &zone, None);
            if after != before
                && self.editor.write_if_unchanged(&path, &after, &before) == WriteResult::Written
            {
                stopped += 1;
            }
        }
        stopped
    }

    /// Toggles the task on `line` of `path` (✅ date, recurring tasks get their next instance);
    /// `text` (the task's plain text, optional) finds it again when the line moved. Returns
    /// whether the file changed.
    pub fn toggle_task(&mut self, path: &str, line: usize, text: &str) -> bool {
        let Some(content) = self.editor.read(path) else {
            return self.fail_read();
        };
        let Some(at) = self.locate_task(path, &content, line, text) else {
            return self.fail_task_changed();
        };
        let zone = self.zone();
        let after = brulion_markdown::toggle_task_logged(&content, at, &self.status_log(), &zone);
        if after == content || !self.write_change(path, &content, &after) {
            return false;
        }
        // Report the new status of the toggled task. Completing a recurring task inserts its next
        // instance on `at`, the completed one moves one line down.
        let note = parse_note(path, &after, &self.config(), &zone);
        let mut status: Option<brulion_markdown::TaskStatus> = None;
        for t in &note.tasks {
            if t.line == at
                || (t.line == at + 1
                    && status.is_some_and(|s| !is_closed(s))
                    && is_closed(t.status))
            {
                status = Some(t.status);
            }
        }
        self.events.push(ActionsEvent::TaskChanged {
            path: path.to_owned(),
            line: at,
            status: status
                .map(|s| status_name(s).to_owned())
                .unwrap_or_default(),
        });
        true
    }

    /// Sets a status ("todo" | "doing" | "done" | "cancelled" | "deferred"; "" = no status: the
    /// task marker goes, the item and its text stay).
    pub fn set_task_status(&mut self, path: &str, line: usize, status: &str, text: &str) -> bool {
        let s = status_from_name(status);
        if s.is_none() && !status.is_empty() {
            return false;
        }
        let Some(content) = self.editor.read(path) else {
            return self.fail_read();
        };
        let Some(at) = self.locate_task(path, &content, line, text) else {
            return self.fail_task_changed();
        };
        let zone = self.zone();
        let log = self.status_log();
        let mut after = match s {
            Some(s) => brulion_markdown::set_task_status_logged(&content, at, s, &log, &zone),
            None => brulion_markdown::remove_task_marker(&content, at),
        };
        if after == content {
            return false;
        }
        if log.history && s == Some(brulion_markdown::TaskStatus::Doing) {
            // The status history started its clock: one clock at a time.
            self.stop_task_clocks_elsewhere(log.now, path);
            let keep = brulion_markdown::task_block_line(&after, at);
            after = stop_task_clocks_in(&after, log.now, &zone, keep);
        }
        if !self.write_change(path, &content, &after) {
            return false;
        }
        self.events.push(ActionsEvent::TaskChanged {
            path: path.to_owned(),
            line: at,
            status: status.to_owned(),
        });
        true
    }

    /// Starts the task's clock (`CLOCK:` in its `:LOGBOOK:`), or stops it when it runs; starting
    /// stops the clock running elsewhere (one at a time). `undo()` puts the task's file back.
    pub fn toggle_clock(&mut self, path: &str, line: usize, text: &str) -> bool {
        let Some(content) = self.editor.read(path) else {
            return self.fail_read();
        };
        let at = self
            .locate_task(path, &content, line, text)
            .and_then(|found| brulion_markdown::task_block_line(&content, found));
        let Some(at) = at else {
            return self.fail_task_changed();
        };
        let zone = self.zone();
        let now = self.status_log().now;
        let running = brulion_markdown::task_logbook(&content, at, &zone)
            .running()
            .is_some();
        if !running {
            self.stop_task_clocks_elsewhere(now, path); // one clock at a time
        }
        let after = if running {
            brulion_markdown::stop_task_clock(&content, at, now, &zone)
        } else {
            let stopped = stop_task_clocks_in(&content, now, &zone, Some(at));
            brulion_markdown::start_task_clock(&stopped, at, now, &zone)
        };
        if after == content || !self.write_change(path, &content, &after) {
            return false;
        }
        self.events.push(ActionsEvent::ClockToggled {
            path: path.to_owned(),
            line: at,
            running: !running,
        });
        true
    }

    /// The dependency picker's tasks for the task at `line` of `path`
    /// (`notebook::dependency_candidates`).
    pub fn dependency_candidates(&self, path: &str, line: usize, text: &str) -> Vec<Value> {
        read_index(&*self.planning, |index| {
            index.map_or_else(Vec::new, |i| {
                brulion_notebook::tasktools::dependency_candidates(i, text, Some((path, line)), 30)
            })
        })
    }

    /// The task at `line` of `path` (or the one with plain text `text` nearest to it) waits for
    /// the task at `on_line` of `on_path`: that one gets a `🆔` when it has none, this one a
    /// `⛔ id`. `undo()` takes the `⛔` back (a new `🆔` stays: it harms nothing).
    pub fn add_dependency(
        &mut self,
        path: &str,
        line: usize,
        text: &str,
        on_path: &str,
        on_line: usize,
    ) -> bool {
        let Some(content) = self.editor.read(path) else {
            return self.fail_read();
        };
        let Some(at) = self.locate_task(path, &content, line, text) else {
            return self.fail_task_changed();
        };
        // The task waited for: its 🆔, else a new one written to it first.
        let other = if on_path == path {
            content.clone()
        } else {
            match self.editor.read(on_path) {
                Some(c) => c,
                None => return false,
            }
        };
        let note = parse_note(on_path, &other, &self.config(), &self.zone());
        let Some(b) = block_at_line(&note, on_line) else {
            return false;
        };
        let block = &note.blocks[b];
        let Some(task) = &block.task else {
            return false;
        };
        if on_path == path && brulion_markdown::task_block_line(&content, at) == Some(block.line) {
            return false;
        }
        let mut id = task.id.clone();
        let mut before = content.clone();
        if id.is_empty() {
            let known = |c: &str| {
                read_index(&*self.planning, |i| i.is_some_and(|i| i.has_task_id(c)))
                    || other.contains(c)
            };
            id = brulion_markdown::generate_task_id(known);
            let with_id = brulion_markdown::set_task_id(&other, on_line, &id);
            if on_path == path {
                before = with_id;
            } else if self.editor.write_if_unchanged(on_path, &with_id, &other)
                != WriteResult::Written
            {
                return self.fail(tr!(
                    "brulion::planning::PlanningActions",
                    "The change could not be saved."
                ));
            }
        }
        let after = brulion_markdown::add_task_dependency(&before, at, &id);
        after != content && self.write_change(path, &content, &after)
    }

    /// Undoes the last change made through this object (false when the file changed since).
    pub fn undo(&mut self) -> bool {
        let Some(change) = self.undo.take() else {
            return false;
        };
        let current = self.editor.read(&change.path);
        self.events.push(ActionsEvent::UndoChanged);
        if current.as_deref() != Some(change.after.as_str()) {
            return self.fail(tr!(
                "brulion::planning::PlanningActions",
                "The page changed in the meantime; nothing was undone."
            ));
        }
        if !self.editor.write(&change.path, &change.before) {
            return self.fail(tr!(
                "brulion::planning::PlanningActions",
                "The change could not be saved."
            ));
        }
        true
    }

    /// Appends `block` at the end of `path` (created when missing). Returns whether it was
    /// written.
    pub fn append_block(&mut self, path: &str, block: &str) -> bool {
        if path.is_empty() || block.trim().is_empty() {
            return false;
        }
        let content = self.editor.read(path);
        // A missing page is created; one the index knows is not replaced because it could not be
        // read.
        if content.is_none()
            && read_index(&*self.planning, |i| {
                i.is_some_and(|i| i.note(path).is_some())
            })
        {
            return self.fail_read();
        }
        let before = content.unwrap_or_default();
        let after = crate::util::append_block(&before, block);
        after != before && self.write_change(path, &before, &after)
    }

    /// The `TokenRef` of a menu's token (`kind` as `edit_token` takes it); `None` for unknown
    /// kinds.
    fn token_ref_of(&self, kind: &str, value: &str) -> Option<TokenRef> {
        let kind = match kind {
            "due" => TokenKind::Due,
            "scheduled" => TokenKind::Scheduled,
            "start" => TokenKind::Start,
            "created" => TokenKind::Created,
            "done" => TokenKind::Done,
            "cancelled" => TokenKind::Cancelled,
            "reminder" => TokenKind::Reminder,
            "recurrence" => TokenKind::Recurrence,
            "priority" => TokenKind::Priority,
            _ => return None,
        };
        if value.is_empty() {
            return None;
        }
        // The models' reminders have the default time filled in.
        Some(TokenRef {
            kind,
            value: value.to_owned(),
            ordinal: 0,
            default_time: Some(self.config().default_reminder_time),
        })
    }

    /// The line of the block whose token `r` names: the task with plain text `text` nearest to
    /// `line` when it has that token, else `line` when its block has it; `None` when neither.
    pub fn token_block_line(
        &self,
        path: &str,
        content: &str,
        line: usize,
        text: &str,
        r: &TokenRef,
    ) -> Option<usize> {
        let doc = BlockDocument::new(content);
        let has_token = |at: usize| {
            doc.index_at_line(at)
                .is_some_and(|i| find_token_ref(&doc.at(i).body, r).is_some())
        };
        // The task with that text nearest to the line — the line itself while it holds it: the
        // index may be a moment behind (a line added above, a sync), and the line may hold another
        // task with an equal token by now. A block that is no task (a reminder of a plain bullet):
        // its line.
        let task = if text.is_empty() {
            None
        } else {
            self.locate_task(path, content, line, text)
        };
        if let Some(t) = task
            && has_token(t)
        {
            return Some(t);
        }
        has_token(line).then_some(line)
    }

    /// A token menu's edit (`apply_token_action`: "set", "move", "shift", "alarm", "reminder",
    /// "remove", "recurrence", "priority", "blockRecurrence", "blockPriority") on the token of
    /// `kind` ("due" | "scheduled" | "start" | "done" | "cancelled" | "created" | "reminder" |
    /// "recurrence" | "priority") whose value is `value` (as the models give it) in the block on
    /// `line` of `path` — or, when the line moved, the task with plain text `text` nearest to it.
    /// Only the token's bytes change; `undo()` puts the file back. False (and `Failed`) when the
    /// token is not there any more.
    #[allow(clippy::too_many_arguments)]
    pub fn edit_token(
        &mut self,
        path: &str,
        line: usize,
        text: &str,
        kind: &str,
        value: &str,
        action: &str,
        a: &Value,
        b: &Value,
    ) -> bool {
        let Some(r) = self.token_ref_of(kind, value) else {
            return false;
        };
        let Some(content) = self.editor.read(path) else {
            return self.fail_read();
        };
        let Some(at) = self.token_block_line(path, &content, line, text, &r) else {
            return self.fail_task_changed();
        };
        let cfg = self.config();
        let context = brulion_markdown::TokenEditContext {
            today: self.current_day(),
            default_reminder_time: cfg.default_reminder_time,
            config: cfg,
        };
        let after = brulion_markdown::edit_block_token(&content, at, &r, action, a, b, &context);
        after != content && self.write_change(path, &content, &after)
    }

    /// Gives the task on `line` of `path` (or the one with plain text `text` nearest to it) the
    /// date `spec` ("YYYY-MM-DD[ HH:mm]") as its `field` ("due" 📅 | "scheduled" ⏳ | "start" 🛫):
    /// the token on its first line replaced, or added at its end (before a block id); "" removes
    /// it. Only that line changes; `undo()` puts the file back.
    pub fn set_task_date(
        &mut self,
        path: &str,
        line: usize,
        text: &str,
        field: &str,
        spec: &str,
    ) -> bool {
        let (kind, signifier) = match field {
            "due" => (TokenKind::Due, brulion_markdown::tokens::DUE),
            "scheduled" => (TokenKind::Scheduled, brulion_markdown::tokens::SCHEDULED),
            "start" => (TokenKind::Start, brulion_markdown::tokens::START),
            _ => return false,
        };
        let mut token = String::new();
        if !spec.trim().is_empty() {
            let Some(parsed) = brulion_dates::parse_date_spec(spec.trim()) else {
                return false;
            };
            token = format!("{signifier} {parsed}");
        }
        let Some(content) = self.editor.read(path) else {
            return self.fail_read();
        };
        let Some(at) = self.locate_task(path, &content, line, text) else {
            return self.fail_task_changed();
        };
        let after = brulion_markdown::set_block_token(&content, at, kind, &token, false);
        after != content && self.write_change(path, &content, &after)
    }

    /// Deletes the task on `line` of `path` (or the one with plain text `text` nearest to it): its
    /// list item with everything under it and its line break. The other lines stay byte for byte;
    /// `undo()` puts the file back. False (and `Failed`) when the task is gone or is not a list
    /// item.
    pub fn delete_task(&mut self, path: &str, line: usize, text: &str) -> bool {
        let Some(content) = self.editor.read(path) else {
            return self.fail_read();
        };
        let item = self
            .locate_task(path, &content, line, text)
            .and_then(|at| brulion_markdown::list_item_range(&content, at));
        let Some(item) = item else {
            return self.fail_task_changed();
        };
        let after = without_item(&content, item.from, item.to);
        self.write_change(path, &content, &after)
    }

    /// Adds a reminder (`⏰`, `⏰!` with `alarm`) at `at` ("YYYY-MM-DD HH:mm") to the task found
    /// as `set_task_date` finds it: appended to its first line (a reminder it has stays).
    pub fn add_task_reminder(
        &mut self,
        path: &str,
        line: usize,
        text: &str,
        at: &str,
        alarm: bool,
    ) -> bool {
        let Some(spec) = brulion_dates::parse_date_spec(at.trim()) else {
            return false;
        };
        let Some(content) = self.editor.read(path) else {
            return self.fail_read();
        };
        let Some(found) = self.locate_task(path, &content, line, text) else {
            return self.fail_task_changed();
        };
        let after = brulion_markdown::set_block_token(
            &content,
            found,
            TokenKind::Reminder,
            &brulion_markdown::format_reminder_token(&spec, alarm),
            true,
        );
        after != content && self.write_change(path, &content, &after)
    }

    /// What the token menu of such a token shows besides the models' values; `None` when the
    /// value is not written as such a token there (a Logseq `SCHEDULED:` line or `.+1w`
    /// repeater, a task changed meanwhile): no menu then.
    pub fn token_menu(
        &self,
        path: &str,
        line: usize,
        text: &str,
        kind: &str,
        value: &str,
    ) -> Option<TokenMenu> {
        let r = self.token_ref_of(kind, value)?;
        let content = self.editor.read(path)?;
        let at = self.token_block_line(path, &content, line, text, &r)?;
        let doc = BlockDocument::new(&content);
        let body = doc.at(doc.index_at_line(at)?).body.clone();
        let (from, to) = find_token_ref(&body, &r)?;
        let token = token_at(&body, from, to)?;
        let mut rule = brulion_markdown::block_recurrence(&body);
        let (mut priority, mut logseq) = brulion_markdown::block_priority(&body);
        if token.kind == TokenKind::Recurrence {
            rule = token.canonical.clone();
        }
        if matches!(token.kind, TokenKind::Priority | TokenKind::LogseqPriority) {
            priority = token.priority;
            logseq = token.kind == TokenKind::LogseqPriority;
        }
        Some(TokenMenu {
            rule,
            priority: priority_name(priority).to_owned(),
            logseq,
        })
    }

    /// Snoozes the reminder `value` ("YYYY-MM-DD HH:mm" as the models give it) of the block on
    /// `line` of `path` — or, when the line moved, of the task with plain text `text` nearest to
    /// it — to `at` ("YYYY-MM-DD HH:mm"): a recurring one gets a one-off child bullet, a one-off
    /// one moves. `undo()` puts it back. False (and `Failed`) when that reminder is not there any
    /// more: another one on the old line is never moved instead.
    pub fn snooze_reminder(
        &mut self,
        path: &str,
        line: usize,
        text: &str,
        value: &str,
        at: &str,
    ) -> bool {
        let Some(when) = parse_local_time(at) else {
            return false;
        };
        let Some(r) = self.token_ref_of("reminder", value) else {
            return false;
        };
        let zone = self.zone();
        let Ok(zoned) = zone.to_ambiguous_zoned_datetime(when).compatible() else {
            return false;
        };
        let Some(content) = self.editor.read(path) else {
            return self.fail_read();
        };
        // The reminder found again (the line may have moved since the menu opened, or hold
        // another task's reminder by now), then the line of its block that holds it.
        let block = self.token_block_line(path, &content, line, text, &r);
        let doc = BlockDocument::new(&content);
        let found = block
            .and_then(|b| doc.index_at_line(b))
            .and_then(|i| find_token_ref(&doc.at(i).body, &r).map(|range| (i, range)));
        let Some((i, range)) = found else {
            return self.fail(tr!(
                "brulion::planning::PlanningActions",
                "The reminder was changed in the meantime."
            ));
        };
        let entry = doc.at(i);
        let reminder_line = entry.line + entry.body[..range.0].matches('\n').count();
        let after = brulion_reminders::snooze_reminder(&content, reminder_line, &zoned, &zone);
        if after == content {
            return self.fail(tr!(
                "brulion::planning::PlanningActions",
                "The reminder was changed in the meantime."
            ));
        }
        self.write_change(path, &content, &after)
    }

    // ---- links --------------------------------------------------------------------------

    fn copied_link(&self, url: &str, from_path: &str) -> brulion_notebook::links::CopiedLink {
        let editor = &*self.editor;
        let resolve = |target: &str, from: &str| editor.resolve_link(target, from);
        let shortest = |p: &str| editor.link_target(p, "");
        let part = |target: &str, n: usize, from: &str| editor.link_part(target, n, from);
        brulion_notebook::links::copied_link(
            url,
            from_path,
            &self.config(),
            Some(&resolve),
            Some(&shortest),
            Some(&part),
        )
    }

    /// What a link menu's "Copy" copies for `url` written in `from_path`.
    pub fn link_text(&self, url: &str, from_path: &str) -> String {
        self.copied_link(url, from_path).text
    }

    /// A page: link written in `from_path` that leads to no page, or a path part of a link that
    /// opens a new page; false for other links.
    pub fn link_missing(&self, url: &str, from_path: &str) -> bool {
        if url.starts_with("part:") {
            return self.link_part_target(url, from_path) == "new";
        }
        url.starts_with("page:") && self.copied_link(url, from_path).path.is_empty()
    }

    /// What a path part of a link (part:) written in `from_path` opens: "page", "folder" or
    /// "new"; "" for any other URL and a malformed one.
    pub fn link_part_target(&self, url: &str, from_path: &str) -> String {
        let Some(part) = brulion_markdown::parse_link_part_url(url) else {
            return String::new();
        };
        match self.editor.link_part(&part.target, part.part, from_path) {
            Some(p) => match p.kind {
                brulion_markdown::LinkPartTargetKind::Page => "page",
                brulion_markdown::LinkPartTargetKind::Folder => "folder",
                brulion_markdown::LinkPartTargetKind::New => "new",
            }
            .to_owned(),
            None => String::new(),
        }
    }

    /// Puts `text` on the clipboard; false when the platform has none or it did not take it.
    pub fn copy_text(&self, text: &str) -> bool {
        let Some(c) = clipboard() else {
            return false;
        };
        if text.is_empty() {
            return false;
        }
        c.set_text(text, ClipboardMode::Clipboard);
        c.text(ClipboardMode::Clipboard) == text // read back: a refused copy is never reported
    }

    /// Follows a link of rendered text (`page:`, `tag:`, `block:`, `ext:`, `taskdep:`, `part:`)
    /// written in `from_path`, through the host's navigation (`new_pane`: in the side panel).
    /// False for unknown schemes and a malformed part:.
    pub fn open_link(&mut self, url: &str, from_path: &str, new_pane: bool) -> bool {
        let Some(colon) = url.find(':').filter(|&c| c > 0) else {
            return false;
        };
        let scheme = &url[..colon];
        let rest = &url[colon + 1..];
        let string = |s: &str| Value::String(s.to_owned());
        match scheme {
            "ext" => {
                self.editor.open_url(rest);
                true
            }
            "tag" => {
                let mut route = ValueMap::new();
                route.insert("view".into(), string("tag"));
                route.insert("tag".into(), string(&brulion_qt::percent_decoded(rest)));
                self.editor.navigate(&route, new_pane);
                true
            }
            "block" => {
                let mut route = ValueMap::new();
                route.insert("view".into(), string("page"));
                route.insert("blockId".into(), string(rest));
                self.editor.navigate(&route, new_pane);
                true
            }
            "taskdep" => {
                // A ⛔ id: the task it waits for (docs/SYNTAX.md §5).
                let place = read_index(&*self.planning, |i| {
                    i.and_then(|i| brulion_notebook::tasktools::first_task_with_id(i, rest))
                });
                let Some(place) = place else {
                    return self.fail(tr!(
                        "brulion::planning::PlanningActions",
                        "No task in the notebook has the id %1",
                        rest
                    ));
                };
                let mut route = ValueMap::new();
                route.insert("view".into(), string("page"));
                route.insert("path".into(), string(&place.path));
                route.insert(
                    "line".into(),
                    Value::Int(i64::try_from(place.line).unwrap_or(0)),
                );
                self.editor.navigate(&route, new_pane);
                true
            }
            "part" => {
                // A path part of a link (the host opens the page, the folder or a new page).
                let route = link_part_route(url, from_path);
                if route.is_empty() {
                    return false;
                }
                self.editor.navigate(&route, new_pane);
                true
            }
            "page" => {
                let hash = rest.find('#');
                let target = brulion_qt::percent_decoded(&rest[..hash.unwrap_or(rest.len())]);
                let fragment = hash
                    .map(|h| brulion_qt::percent_decoded(&rest[h + 1..]))
                    .unwrap_or_default();
                let mut route = ValueMap::new();
                route.insert("view".into(), string("page"));
                let resolved = if target.is_empty() {
                    from_path.to_owned()
                } else {
                    self.editor.resolve_link(&target, from_path)
                };
                if resolved.is_empty() {
                    route.insert("target".into(), string(&target)); // a page that does not exist yet
                } else {
                    route.insert("path".into(), string(&resolved));
                }
                if let Some(id) = fragment.strip_prefix('^') {
                    route.insert("blockId".into(), string(id));
                } else if !fragment.is_empty() {
                    route.insert("heading".into(), string(&fragment));
                }
                self.editor.navigate(&route, new_pane);
                true
            }
            _ => false,
        }
    }

    // ---- the lines written --------------------------------------------------------------

    /// "- [ ] text 📅 date" (date "" = none).
    pub fn task_line(&self, text: &str, date: &str) -> String {
        let spec = parse_iso_date(date).map(DateSpec::day);
        task_line(text, spec.as_ref(), None, false)
    }

    /// "- text ⏰ at" (`⏰!` for an alarm, " 🔁 rule" when recurring); at = "YYYY-MM-DD HH:mm".
    pub fn reminder_line(&self, text: &str, at: &str, alarm: bool, recurrence: &str) -> String {
        let Some(mut spec) = brulion_dates::parse_date_spec(at) else {
            return reminder_line(text, None, false, "");
        };
        if spec.time.is_none() {
            spec.time = Some(self.config().default_reminder_time);
        }
        reminder_line(text, Some(&spec), alarm, recurrence)
    }

    /// The quick add preview.
    pub fn parse_quick_add(&self, input: &str) -> QuickAddPreview {
        let config = self.config();
        let ws = if self.week_start > 0 {
            brulion_dates::sanitize_week_start(i64::from(self.week_start))
        } else {
            config.week_starts_on
        };
        let now = self.current_time();
        let loc: UiLocale = brulion_dates::ui_locale_or(&self.locale);
        let r = crate::util::parse_quick_add(input, &Now::new(now, self.zone()), ws, loc);
        let has_time = r.when.is_some_and(|w| w.has_time());
        QuickAddPreview {
            ok: r.ok,
            text: r.text,
            line: r.line,
            phrase: r.phrase,
            date: r
                .when
                .map(|w| brulion_dates::iso_date(w.date))
                .unwrap_or_default(),
            time: r
                .when
                .and_then(|w| w.time)
                .filter(|_| has_time)
                .map(brulion_dates::clock_time)
                .unwrap_or_default(),
            has_time,
            kind: match (&r.when, has_time) {
                (None, _) => "task",
                (Some(_), true) => "reminder",
                (Some(_), false) => "due",
            }
            .to_owned(),
            when: r
                .when
                .map(|w| human_date(&w, loc, now.date()))
                .unwrap_or_default(),
        }
    }
}

/// `content` without the list item `from..to` and its line break (the one before it when it is
/// the last line).
fn without_item(content: &str, from: usize, to: usize) -> String {
    let (mut from, mut to) = (from, to);
    if content[to..].starts_with("\r\n") {
        to += 2;
    } else if to < content.len() {
        to += 1; // "\n" (or a lone "\r")
    } else if from > 0 {
        from -= if from >= 2 && content.get(from - 2..from) == Some("\r\n") {
            2
        } else {
            1
        };
    }
    format!("{}{}", &content[..from], &content[to..])
}
