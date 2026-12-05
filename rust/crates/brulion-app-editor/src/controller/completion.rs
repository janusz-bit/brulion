//! Completions and slash commands of [`PageController`] (`pagecontroller.cpp`): what choosing an
//! item of the autocomplete popup writes (`applyCompletion`), the "/" menu's commands
//! (`applySlashCommand`) and the commands extensions contribute (`applySlashContribution`).
//!
//! # Differences
//!
//! * The popup's item map is a [`CompletionItem`], the trigger a [`CompletionTrigger`]; the
//!   result map is a [`CommandResult`] (`row` is always set: the C++'s `applyCompletion` leaves it
//!   out except for slash commands).
//! * The attachments' commands ("image", "fileLink", "webImage", "drawing", "drawingOn",
//!   "csvTable", "voiceNote", "photo", "scan") and the dialogs' ("reminder", "alarm", "due",
//!   "scheduled", "recurrence", "date", "template", "encrypt") only remove the typed command and
//!   report it as the action, as in the C++: the view runs them.

use brulion_markdown::{BlockDocument, BlockKind, TokenKind};

use super::{Focus, PageController, caret_through_edit, with_heading};
use crate::blocktext::{self, BlockView, CompletionTrigger};

/// An item of the autocomplete popup (SuggestionModel's row map; "" / -1 for keys it has not).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompletionItem {
    /// What is written ("Inna", "2026-10-16 09:00", "ext:silownia/rekord Przysiad"; an
    /// extension's slash item: its Markdown).
    pub insert_text: String,
    /// Slash items: the command id ("task", "h2", "ext:<extension>/<id>").
    pub command: String,
    /// Block items: the block's id ("" when it has none yet), its page and line.
    pub block_id: String,
    pub path: String,
    pub line: isize,
    /// Extensions' slash items.
    pub extension: String,
    pub item_id: String,
    pub kind: String,
}

impl Default for CompletionItem {
    fn default() -> Self {
        CompletionItem {
            insert_text: String::new(),
            command: String::new(),
            block_id: String::new(),
            path: String::new(),
            line: -1,
            extension: String::new(),
            item_id: String::new(),
            kind: String::new(),
        }
    }
}

/// What a completion or a slash command did (`{cursor, action, row, extension?, itemId?}`, or
/// the read-only result `{ok: false, reason: "readingMode", row: -1}`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CommandResult {
    /// The caret afterwards (edit text, bytes).
    pub cursor: isize,
    /// "" | a dialog's or attachment's command | "complete" | "table" | "extension".
    pub action: String,
    /// The row edited afterwards (-1 for none).
    pub row: isize,
    /// "extension": the extension and its item to run.
    pub extension: String,
    pub item_id: String,
    /// "readingMode" when a read-only page refused it, else "".
    pub reason: &'static str,
}

impl CommandResult {
    fn read_only() -> Self {
        CommandResult {
            cursor: -1,
            row: -1,
            reason: "readingMode",
            ..CommandResult::default()
        }
    }

    /// `ok` of the C++'s read-only map: false for a refusal.
    pub fn ok(&self) -> bool {
        self.reason.is_empty()
    }
}

/// `QChar::isSpace` of the character at byte `at` of `text`.
fn space_at(text: &str, at: usize) -> bool {
    text[at..]
        .chars()
        .next()
        .is_some_and(brulion_util::unicode::is_space)
}

impl PageController {
    /// The edit text of the block `uid` set (one step of the command in progress).
    fn set_edit_of(&mut self, uid: crate::model::Uid, edit: &str) {
        let r = self.row_of(uid);
        if r < 0 {
            return;
        }
        let r = r as usize;
        self.apply_op(|d| {
            let body = blocktext::body_with_edit_text(d.at(r), edit);
            d.set_body(r, &body)
        });
    }

    /// The popup's `item` chosen for `trigger` (`completion_trigger_at` of `row`'s edit text):
    /// pages, blocks (an id added where the block has none), tags, dates, macros; slash items go
    /// to [`PageController::apply_slash_command`] / [`PageController::apply_slash_contribution`].
    /// One undo step.
    pub fn apply_completion(
        &mut self,
        row: isize,
        trigger: &CompletionTrigger,
        item: &CompletionItem,
    ) -> CommandResult {
        if self.refuses_edit() {
            return CommandResult::read_only();
        }
        let mut out = CommandResult {
            cursor: self.cursor_position(),
            row,
            ..CommandResult::default()
        };
        if !self.valid_row(row) {
            return out;
        }
        let t = trigger;
        if t.mode == "slash" {
            if item.command.starts_with("ext:") {
                return self.apply_slash_contribution(row, t.from as isize, t.to as isize, item);
            }
            return self.apply_slash_command(row, t.from as isize, t.to as isize, &item.command);
        }
        let mut row = row;
        let mut edit = self.edit_text_at(row);
        let mut from = blocktext::snap_to_character(&edit, t.from);
        let mut to = from.max(blocktext::snap_to_character(&edit, t.to));
        let insert = item.insert_text.as_str();
        let mut typed_closing = 0; // closing brackets already typed after the trigger: the caret goes past them
        self.begin_command();
        let replacement = match t.mode.as_str() {
            "pages" => {
                let mut r = insert.to_owned();
                if t.closing == "]]" {
                    typed_closing = 2;
                } else if t.closing != "|" {
                    r.push_str("]]");
                }
                r
            }
            "blocks" => {
                let mut id = item.block_id.clone();
                if id.is_empty() && (item.path.is_empty() || item.path == self.path) {
                    let target = usize::try_from(item.line)
                        .ok()
                        .and_then(|l| self.model.document().index_at_line(l));
                    if let Some(target) = target {
                        let uid = self.uid_at(row);
                        let old_len = edit.len();
                        let first_line_end = edit.find('\n').unwrap_or(edit.len());
                        id = self.ensure_block_ref(target as isize);
                        row = self.row_of(uid);
                        let updated = self.edit_text_at(row);
                        if target as isize == row && first_line_end <= from {
                            let shift = updated.len() as isize - old_len as isize;
                            from = (from as isize + shift) as usize;
                            to = (to as isize + shift) as usize;
                        }
                        edit = updated;
                    }
                } else if id.is_empty()
                    && let Some(h) = self.host.clone()
                {
                    id = usize::try_from(item.line)
                        .map(|l| h.ensure_block_id(&item.path, l))
                        .unwrap_or_default();
                }
                if id.is_empty() {
                    let focus = self.current_focus();
                    self.end_command(focus);
                    self.sync_model();
                    return out;
                }
                if t.closing == "))" {
                    typed_closing = 2;
                } else {
                    id.push_str("))");
                }
                id
            }
            "macros" => {
                // After the typed `{{`: closed by `}}` unless one is there; the caret before the
                // closing braces, on the example (its arguments) to type over.
                let mut r = insert.to_owned();
                if t.closing != "}}" {
                    r.push_str("}}");
                }
                let cursor_at = from + insert.len();
                let updated = format!("{}{r}{}", &edit[..from], &edit[to..]);
                if self.editing_row() == row {
                    self.cursor = cursor_at as isize;
                    self.cursor_text = updated.clone();
                }
                let uid = self.uid_at(row);
                self.set_edit_of(uid, &updated);
                self.end_command(Focus::at(row, cursor_at as isize));
                if self.editing_row() == row {
                    self.emit_edit_text_reset();
                }
                self.sync_model();
                out.cursor = cursor_at as isize;
                return out;
            }
            "tags" | "date" => {
                // A tag in brackets when it is no simple tag (#[[Jan Kowalski]]); a space follows
                // a tag or a date (unless one is there).
                let tag = if t.mode == "tags" {
                    brulion_markdown::tag_syntax(insert)
                } else {
                    String::new()
                };
                let mut r = if tag.is_empty() {
                    insert.to_owned()
                } else {
                    tag['#'.len_utf8()..].to_owned()
                };
                if to >= edit.len() || !space_at(&edit, to) {
                    r.push(' ');
                }
                r
            }
            _ => {
                let focus = self.current_focus();
                self.end_command(focus);
                self.sync_model();
                return out;
            }
        };
        let cursor_after = from + replacement.len() + typed_closing;
        let updated = format!("{}{replacement}{}", &edit[..from], &edit[to..]);
        if self.editing_row() == row {
            self.cursor = cursor_after as isize;
            self.cursor_text = updated.clone();
        }
        let uid = self.uid_at(row);
        self.set_edit_of(uid, &updated);
        // A space added after a date or tag that ends the block is not saved.
        if replacement.ends_with(' ') && cursor_after == updated.len() {
            self.remember_editor_space(row, &replacement);
        }
        self.end_command(Focus::at(row, cursor_after as isize));
        if self.editing_row() == row {
            self.emit_edit_text_reset();
        }
        self.sync_model();
        out.row = row;
        out.cursor = cursor_after as isize;
        out
    }

    /// The "/" menu's `command` chosen: the typed `/…` at `from..to` of `row`'s edit text goes and
    /// the command is done in the same undo step (dialogs' and attachments' commands are reported
    /// as the action for the view).
    pub fn apply_slash_command(
        &mut self,
        row: isize,
        from: isize,
        to: isize,
        command: &str,
    ) -> CommandResult {
        if self.refuses_edit() {
            return CommandResult::read_only();
        }
        let mut out = CommandResult {
            cursor: self.cursor_position(),
            row,
            ..CommandResult::default()
        };
        if !self.valid_row(row) {
            return out;
        }
        let uid = self.uid_at(row);
        let mut edit = self.edit_text_at(row);
        let from = blocktext::snap_to_character(&edit, from.max(0) as usize);
        let to = from.max(blocktext::snap_to_character(&edit, to.max(0) as usize));
        edit.replace_range(from..to, "");
        let mut cursor = from;

        self.begin_command();
        self.set_edit_of(uid, &edit);
        let mut action = String::new();
        let mut focus = Focus::at(self.row_of(uid), cursor as isize);
        let list_item =
            self.model.document().at(self.row_of(uid) as usize).kind == BlockKind::ListItem;
        let cmd = command;
        // Text typed at the caret, which goes after it.
        let insert_at =
            |c: &mut Self, s: &str, edit: &mut String, cursor: &mut usize, focus: &mut Focus| {
                edit.insert_str(*cursor, s);
                *cursor += s.len();
                c.set_edit_of(uid, edit);
                *focus = Focus::at(c.row_of(uid), *cursor as isize);
            };
        if let Some(status) = Self::slash_task_status(cmd) {
            // A task's status, in the same undo step as removing the "/command"; the caret stays in
            // the words around it.
            let r = self.row_of(uid);
            let before = self.edit_text_at(r);
            self.apply_task_status(r, status);
            let r = self.row_of(uid);
            focus = Focus::at(
                r,
                if r >= 0 {
                    caret_through_edit(&before, &self.edit_text_at(r), cursor as isize)
                } else {
                    -1
                },
            );
        } else if matches!(
            cmd,
            "reminder"
                | "alarm"
                | "due"
                | "scheduled"
                | "recurrence"
                | "date"
                | "template"
                | "image"
                | "fileLink"
                | "webImage"
                | "drawing"
                | "drawingOn"
                | "csvTable"
                | "voiceNote"
                | "encrypt"
                | "photo"
                | "scan"
        ) {
            action = cmd.to_owned();
        } else if cmd == "today" || cmd == "tomorrow" {
            let day = self
                .today()
                .checked_add(jiff::Span::new().days(i64::from(cmd == "tomorrow")))
                .unwrap_or(self.today());
            let link = self.journal_link(&brulion_dates::iso_date(day));
            insert_at(self, &link, &mut edit, &mut cursor, &mut focus);
        } else if cmd == "time" {
            let time = brulion_dates::clock_time(self.current_date_time().time());
            insert_at(self, &time, &mut edit, &mut cursor, &mut focus);
        } else if cmd == "priorityHigh" || cmd == "priorityLow" {
            let emoji = if cmd == "priorityHigh" {
                brulion_markdown::tokens::PRIORITY_HIGH
            } else {
                brulion_markdown::tokens::PRIORITY_LOW
            };
            let r = self.row_of(uid);
            let before = self.edit_text_at(r).len();
            let ru = r as usize;
            self.apply_op(|d| {
                let body = blocktext::set_first_line_token(
                    &d.at(ru).body,
                    TokenKind::Priority,
                    emoji,
                    false,
                );
                d.set_body(ru, &body)
            });
            let after = self.edit_text_at(r).len();
            focus = Focus::at(
                r,
                (cursor + if cursor >= before { after - before } else { 0 }) as isize,
            );
        } else if cmd == "h1" || cmd == "h2" || cmd == "h3" {
            let level = usize::from(cmd.as_bytes()[1] - b'0');
            let r = self.row_of(uid);
            if list_item {
                let updated = with_heading(&edit, level);
                focus = Focus::at(
                    r,
                    cursor as isize + updated.len() as isize - edit.len() as isize,
                );
                self.set_edit_of(uid, &updated);
            } else {
                // A copy: the edit replaces the block's text (a reference would read the new one).
                let body = self.model.document().at(r as usize).body.clone();
                let updated = with_heading(&body, level);
                let ru = r as usize;
                self.apply_op(|d| d.set_body(ru, &updated));
                focus = Focus::at(
                    self.row_of(uid),
                    cursor as isize + updated.len() as isize - body.len() as isize,
                );
            }
        } else if cmd == "quote" || cmd == "callout" {
            let prefix = if cmd == "quote" { "> " } else { "> [!note] " };
            let r = self.row_of(uid);
            if list_item {
                self.set_edit_of(uid, &format!("{prefix}{edit}"));
            } else {
                let ru = r as usize;
                self.apply_op(|d| {
                    let body = format!("{prefix}{}", d.at(ru).body);
                    d.set_body(ru, &body)
                });
            }
            let fr = self.row_of(uid);
            // Quote/callout views edit the raw body.
            let len = self.edit_text_at(fr).len() as isize;
            focus = Focus::at(fr, (cursor as isize + prefix.len() as isize).clamp(0, len));
        } else if matches!(
            cmd,
            "table" | "calc" | "math" | "mermaid" | "chart" | "query" | "code" | "rule"
        ) || cmd.starts_with("view:")
        {
            // "view:<extension>/<view>": a ```view block of an extension's view.
            let tpl = match cmd.strip_prefix("view:") {
                Some(view) => format!("```view\n{view}\n```"),
                None => blocktext::slash_template(cmd, self.locale)
                    .map(|t| t.0)
                    .unwrap_or_default(),
            };
            let r = self.row_of(uid);
            if cmd == "rule" {
                let nr = self.insert_markdown(r, &tpl); // nested: part of this undo step
                self.end_command(Focus::at(-1, -1));
                self.stop_editing();
                self.sync_model();
                out.row = nr;
                out.cursor = 0;
                return out;
            }
            let mut target = r;
            if edit.trim().is_empty() {
                if list_item {
                    self.set_edit_of(uid, &tpl);
                } else {
                    let ru = r as usize;
                    self.apply_op(|d| d.set_body(ru, &tpl));
                }
            } else {
                let ru = r as usize;
                let ins = self.apply_op(|d| {
                    let depth = d.at(ru).depth;
                    d.insert_after(Some(ru), &tpl, depth, list_item)
                });
                target = ins.focus.map_or(r, |f| f as isize);
            }
            let shape = self.model.shape_at(target as usize);
            if shape.view == BlockView::Table {
                self.end_command(Focus::at(-1, -1));
                self.stop_editing();
                self.set_selected_row(target);
                self.sync_model();
                out.row = target;
                out.action = "table".into();
                return out;
            }
            focus = Focus::at(
                target,
                if cmd == "query" {
                    shape.edit_text.len() as isize
                } else {
                    0
                },
            );
        } else if cmd == "embed" || cmd == "blockRef" {
            insert_at(
                self,
                if cmd == "embed" { "![[" } else { "((" },
                &mut edit,
                &mut cursor,
                &mut focus,
            );
            action = "complete".into();
        }
        self.end_command(focus.clone());
        if focus.row >= 0 {
            self.set_focus(&focus, true);
        }
        self.sync_model();
        out.row = focus.row;
        out.cursor = self.cursor_position();
        out.action = action;
        out
    }

    /// An extension's slash item (`ext:` commands): its Markdown in place of the typed `/…` —
    /// one line at the caret, blocks in place of an otherwise empty block or after it; without
    /// Markdown the typed text goes and the view runs the item (action "extension").
    pub fn apply_slash_contribution(
        &mut self,
        row: isize,
        from: isize,
        to: isize,
        item: &CompletionItem,
    ) -> CommandResult {
        if self.refuses_edit() {
            return CommandResult::read_only();
        }
        let markdown = item.insert_text.replace("\r\n", "\n").replace('\r', "\n");
        if markdown.trim().is_empty() {
            // A command: the typed "/query" goes, the editor runs it.
            let mut out = self.apply_slash_command(row, from, to, &item.command);
            out.action = "extension".into();
            out.extension = item.extension.clone();
            out.item_id = item.item_id.clone();
            return out;
        }
        let mut out = CommandResult {
            cursor: self.cursor_position(),
            row,
            ..CommandResult::default()
        };
        if !self.valid_row(row) {
            return out;
        }
        let uid = self.uid_at(row);
        let mut edit = self.edit_text_at(row);
        let from = blocktext::snap_to_character(&edit, from.max(0) as usize);
        let to = from.max(blocktext::snap_to_character(&edit, to.max(0) as usize));
        edit.replace_range(from..to, "");
        let one_line = !markdown.contains('\n');
        if one_line {
            edit.insert_str(from, &markdown);
        }
        self.begin_command();
        self.set_edit_of(uid, &edit);
        if one_line {
            // At the caret, as /today writes its link.
            let focus = Focus::at(self.row_of(uid), (from + markdown.len()) as isize);
            self.end_command(focus.clone());
            if focus.row >= 0 {
                self.set_focus(&focus, true);
            }
            self.sync_model();
            out.row = focus.row;
            out.cursor = self.cursor_position();
            return out;
        }
        // Blocks: in place of the block when nothing else is in it, else after it; the caret at
        // the end of the last one; a table selected.
        let r = self.row_of(uid);
        let first = if edit.trim().is_empty() {
            self.insert_markdown(r, &markdown)
        } else {
            self.insert_after_block(r, &markdown, -1)
        };
        let last = if first < 0 {
            -1
        } else {
            (first + BlockDocument::new(markdown.trim()).count() as isize - 1)
                .min(self.model.count() as isize - 1)
        };
        if last < 0 || self.model.shape_at(last as usize).view == BlockView::Table {
            self.end_command(Focus::at(-1, -1));
            self.stop_editing();
            if last >= 0 {
                self.set_selected_row(last);
            }
            self.sync_model();
            out.row = last;
            out.cursor = 0;
            return out;
        }
        let focus = Focus::at(last, self.edit_text_at(last).len() as isize);
        self.end_command(focus.clone());
        self.set_focus(&focus, true);
        self.sync_model();
        out.row = focus.row;
        out.cursor = self.cursor_position();
        out
    }
}
