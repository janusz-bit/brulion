//! PageController's side of Vim's keys (`pagecontroller_vim.cpp`, docs/UI.md "Vim mode"): the
//! block operations [`crate::vimpagebuffer::VimPageBuffer`] maps the engine's lines onto. Each is
//! one undo step; the buffer joins the steps of one change of Vim
//! ([`PageController::join_undo_steps`], `controller/mod.rs`).
//!
//! Rows and positions as everywhere in the controller: rows of the model, byte offsets in a row's
//! edit text (R5). A position the C++ would clamp inside a character stands before it here.
//!
//! [`VimState`] is what the C++ `VimPageBuffer` learnt from the model's and the controller's
//! signals (it connected to them): whether the page's lines must be read again, and which rows'
//! text changed since. The controller notes its events into it ([`PageController::emit`] and
//! `sync_model`), the buffer reads and clears it.

use std::cell::Cell;
use std::collections::HashSet;

use brulion_markdown::{BlockDocument, BlockKind, EditResult};

use super::{ControllerEvent, Focus, PageController};
use crate::blocktext::{self, BlockView};
use crate::model::{ModelEvent, Uid};

/// A block whose lines are lines of its own text (Enter makes a line break in it): code and the
/// fenced views, quotes, callouts, HTML.
pub(crate) fn lines_in_text(view: BlockView) -> bool {
    !matches!(
        view,
        BlockView::Text
            | BlockView::Heading
            | BlockView::Rule
            | BlockView::Table
            | BlockView::Frontmatter
    )
}

/// Vim edits no text of tables (cells) or the frontmatter (the properties panel).
pub(crate) fn refuses_text(view: BlockView) -> bool {
    view == BlockView::Table || view == BlockView::Frontmatter
}

/// The largest character boundary of `s` at or before `i` (clamped to its length).
fn floor_boundary(s: &str, i: usize) -> usize {
    brulion_vim::chars::floor_boundary(s, i.min(s.len()))
}

/// A row Vim's lines come from (`PageController::TextRow`): every visible row but the
/// frontmatter, in order; a table is one line of no text (`opaque`: its cells are edited in the
/// table). `row` -1: none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextRow {
    pub row: isize,
    /// The edit text ("" for an opaque row).
    pub text: String,
    pub opaque: bool,
    pub collapsed: bool,
}

impl Default for TextRow {
    fn default() -> Self {
        TextRow {
            row: -1,
            text: String::new(),
            opaque: false,
            collapsed: false,
        }
    }
}

/// What the page's Vim buffer learnt from the signals it connected to in the C++ (see the
/// module's docs).
#[derive(Debug)]
pub(crate) struct VimState {
    /// Rows came or went, the zoom, a fold, the page: every line is read again.
    pub(crate) dirty: Cell<bool>,
    /// Rows `[text_from, text_to]` changed their data: their lines only (-1: none).
    pub(crate) text_from: Cell<isize>,
    pub(crate) text_to: Cell<isize>,
}

impl Default for VimState {
    fn default() -> Self {
        VimState {
            dirty: Cell::new(true),
            text_from: Cell::new(-1),
            text_to: Cell::new(-1),
        }
    }
}

impl VimState {
    /// The model's signal `e` (rowsInserted / Removed / Moved, modelReset: every line; dataChanged:
    /// those rows).
    pub(crate) fn note_model_event(&self, e: &ModelEvent) {
        match *e {
            ModelEvent::Reset
            | ModelEvent::Inserted { .. }
            | ModelEvent::Removed { .. }
            | ModelEvent::Moved { .. } => self.dirty.set(true),
            ModelEvent::Changed { first, last, .. } => {
                let (from, to) = (self.text_from.get(), self.text_to.get());
                self.text_from.set(if from < 0 {
                    first as isize
                } else {
                    from.min(first as isize)
                });
                self.text_to.set(to.max(last as isize));
            }
            ModelEvent::CountChanged | ModelEvent::VisibleCountChanged => {}
        }
    }

    /// The controller's signal `e` (zoomChanged, foldStateChanged, loadingChanged, pathChanged:
    /// every line).
    pub(crate) fn note_event(&self, e: &ControllerEvent) {
        if matches!(
            e,
            ControllerEvent::ZoomChanged
                | ControllerEvent::FoldStateChanged
                | ControllerEvent::LoadingChanged
                | ControllerEvent::PathChanged
        ) {
            self.dirty.set(true);
        }
    }
}

impl PageController {
    /// The controller's unique id (a Vim buffer knows which controller its lines are of).
    pub(crate) fn vim_controller_id(&self) -> u64 {
        self.id
    }

    /// The caret to `cursor` of `row` (a motion): the block being edited gets it where it is
    /// (`EditTextReset`), another block is edited from there.
    pub fn vim_place_caret(&mut self, row: isize, cursor: isize) {
        if !self.valid_row(row) {
            return;
        }
        if self.editing_row() == row {
            let edit = self.edit_text_at(row);
            self.cursor =
                blocktext::snap_to_character(&edit, cursor.clamp(0, edit.len() as isize) as usize)
                    as isize;
            self.cursor_text = edit.clone();
            self.emit(ControllerEvent::CursorPositionChanged);
            let c = self.cursor;
            self.emit(ControllerEvent::EditTextReset {
                row,
                text: edit,
                cursor: c,
            });
            return;
        }
        if self.selected_uid != 0 || self.anchor_uid != 0 {
            self.clear_selection();
        }
        self.start_editing(row, cursor.max(0));
    }

    /// `[from_row:from, to_row:to)` replaced by `text`, as one step: the rows between them go
    /// (with the children a fold hides), the children of `to_row` stay. A line break in `text`
    /// makes new blocks after a text block (list items in a list; a line in code, quotes,
    /// callouts). False when refused (read-only, a table or the frontmatter, an invalid range).
    pub fn vim_replace_across(
        &mut self,
        from_row: isize,
        from: isize,
        to_row: isize,
        to: isize,
        text: &str,
    ) -> bool {
        if self.refuses_edit()
            || self.source_mode
            || !self.valid_row(from_row)
            || !self.valid_row(to_row)
            || to_row < from_row
        {
            return false;
        }
        let a = self.model.shape_at(from_row as usize);
        let b = self.model.shape_at(to_row as usize);
        if refuses_text(a.view) || refuses_text(b.view) {
            return false;
        }
        let from = floor_boundary(&a.edit_text, from.max(0) as usize);
        let to = floor_boundary(&b.edit_text, to.max(0) as usize);
        if from_row == to_row && to < from {
            return false;
        }
        let inserted = text.replace("\r\n", "\n").replace('\r', "\n");
        let head = &a.edit_text[..from];
        let tail = b.edit_text[to..].to_owned();
        // In a text block a line break starts a new block; code, quotes… keep it as a line.
        let mut parts: Vec<String> = if lines_in_text(a.view) {
            vec![inserted]
        } else {
            inserted.split('\n').map(str::to_owned).collect()
        };
        parts[0].insert_str(0, head);
        parts.last_mut().unwrap().push_str(&tail);
        // A list item's text never starts with blanks (they would join its marker: "-  text").
        if head.is_empty()
            && self.model.document().at(from_row as usize).kind == BlockKind::ListItem
        {
            let lead = parts[0]
                .bytes()
                .take_while(|&c| c == b' ' || c == b'\t')
                .count();
            if lead > 0 && (parts.len() > 1 || lead < parts[0].len()) {
                parts[0].drain(..lead);
            }
        }
        let uid = self.uid_at(from_row);
        let last_uid = self.uid_at(to_row);
        let editing_this = self.editing_row() == from_row;
        if from_row == to_row && parts.len() == 1 {
            // Text within one block: typing's way (x x x in a block costs what keystrokes cost;
            // the change's steps are joined into one by join_undo_steps()).
            let first = parts.remove(0);
            // (C++: a negative caret when the list item's blanks went is no caret)
            let cursor = if editing_this {
                first.len() as isize - tail.len() as isize
            } else {
                -1
            };
            self.set_edit_text(from_row, &first, cursor);
            if editing_this && self.editing_row() == from_row {
                self.emit_edit_text_reset();
            }
            self.sync_model();
            return true;
        }
        self.begin_command();
        // The rows between the two go, the last one first: a folded one with what it hides.
        let mut r = to_row - 1;
        while r > from_row {
            if self.is_visible(r) {
                let with_children = self.is_collapsed(r);
                let i = r as usize;
                self.apply_op(|d| d.remove(i, with_children));
            }
            r -= 1;
        }
        let mut row = self.row_of(uid);
        if row < 0 {
            let f = self.current_focus();
            self.end_command(f);
            self.sync_model();
            return false;
        }
        if from_row != to_row && parts.len() == 1 {
            // Two blocks joined as Backspace at the start of the second joins them (its children
            // follow the first; the blank lines between go): the first keeps what is before the
            // range with the text, the second what is after it.
            // (QString::left() of a negative length is the whole string: when the list item's
            // blanks went with the head, the C++ keeps all of it here — and the tail again below.)
            let keep = parts[0].len() as isize - tail.len() as isize;
            let first_text = if keep < 0 {
                parts[0].clone()
            } else {
                parts[0][..keep as usize].to_owned()
            };
            self.vim_set_body_op(row, &first_text);
            let second = self.row_of(last_uid);
            if second >= 0 {
                self.vim_set_body_op(second, &tail);
                let s = second as usize;
                let merged = self.apply_op(|d| d.merge_with_previous(s));
                if !merged.changed() && self.row_of(last_uid) >= 0 {
                    // Not a text block before it (code…): the text goes into the first, the block goes.
                    row = self.row_of(uid);
                    let joined = format!("{}{}", self.edit_text_at(row), tail);
                    self.vim_set_body_op(row, &joined);
                    let gone = self.row_of(last_uid);
                    if gone >= 0 {
                        let g = gone as usize;
                        self.apply_op(|d| d.remove(g, false));
                    }
                }
            }
            self.end_command(Focus::at(self.row_of(uid), first_text.len() as isize));
            if editing_this && self.editing_row() == self.row_of(uid) {
                self.emit_edit_text_reset();
            }
            self.sync_model();
            return true;
        }
        if from_row != to_row {
            // The last row goes too (its children move up: they follow its text).
            let last = self.row_of(last_uid);
            if last >= 0 {
                let l = last as usize;
                self.apply_op(|d| d.remove(l, false));
            }
            row = self.row_of(uid);
        }
        self.vim_set_body_op(row, &parts[0]);
        row = self.row_of(uid);
        let (depth, list_item) = {
            let entry = self.model.document().at(row as usize);
            (
                entry.depth,
                entry.kind == BlockKind::ListItem || !self.document_mode(),
            )
        };
        let mut last = row as usize;
        for body in &parts[1..] {
            let at = last;
            let r = self.apply_op(|d| d.insert_after(Some(at), body, depth, list_item));
            if let Some(f) = r.focus {
                last = f;
            }
        }
        self.end_command(Focus::at(last as isize, -1));
        if editing_this && self.editing_row() == self.row_of(uid) {
            self.emit_edit_text_reset();
        }
        self.sync_model();
        true
    }

    /// `row`'s body with `edit` as its edit text, inside a command.
    fn vim_set_body_op(&mut self, row: isize, edit: &str) -> EditResult {
        let r = row as usize;
        self.apply_op(|d| {
            let body = blocktext::body_with_edit_text(d.at(r), edit);
            d.set_body(r, &body)
        })
    }

    /// `row` as [`Self::text_rows`] has it; row -1 for a row that is none of them (hidden, the
    /// frontmatter).
    pub fn vim_text_row(&self, row: isize) -> TextRow {
        if !self.valid_row(row) || !self.is_visible(row) {
            return TextRow::default();
        }
        let shape = self.model.shape_at(row as usize);
        if shape.view == BlockView::Frontmatter {
            return TextRow::default();
        }
        let opaque = refuses_text(shape.view);
        TextRow {
            row,
            text: if opaque {
                String::new()
            } else {
                shape.edit_text
            },
            opaque,
            collapsed: self.is_collapsed(row),
        }
    }

    /// Vim's visual selection over blocks: `rows` drawn as selected while the caret's block stays
    /// edited — the model's selected rows only, no block selection of the controller (empty:
    /// none).
    pub fn vim_show_line_selection(&mut self, rows: &[isize]) {
        if !rows.is_empty() && (self.selected_uid != 0 || self.anchor_uid != 0) {
            self.clear_selection();
        }
        if self.selected_uid != 0 || self.anchor_uid != 0 {
            return; // (a block selection of the controller's own draws its rows)
        }
        let uids: HashSet<Uid> = rows
            .iter()
            .filter(|&&r| self.valid_row(r))
            .map(|&r| self.uid_at(r))
            .collect();
        self.model.set_selected_uids(uids);
        self.sync_model();
    }

    /// `row`'s edit text ("" for an invalid row).
    pub fn vim_edit_text_of(&self, row: isize) -> String {
        if self.valid_row(row) {
            self.edit_text_at(row)
        } else {
            String::new()
        }
    }

    /// Lines `[first_line of first_row, last_line of last_row]` removed, as one step: blocks whose
    /// every line goes are removed (a folded one with its children; an open one's children move
    /// up), the others lose those lines. A page left without a block gets an empty one.
    pub fn vim_remove_lines(
        &mut self,
        first_row: isize,
        first_line: isize,
        last_row: isize,
        last_line: isize,
    ) -> bool {
        if self.refuses_edit()
            || self.source_mode
            || !self.valid_row(first_row)
            || !self.valid_row(last_row)
            || last_row < first_row
        {
            return false;
        }
        let zoom = self.zoom_block();
        let mut zoom_gone = false;
        self.begin_command();
        let mut r = last_row;
        while r >= first_row {
            if !self.is_visible(r) && r != first_row && r != last_row {
                r -= 1;
                continue;
            }
            let shape = self.model.shape_at(r as usize);
            let lines: Vec<&str> = shape.edit_text.split('\n').collect();
            let n = lines.len() as isize;
            let from = if r == first_row {
                first_line.clamp(0, n - 1)
            } else {
                0
            };
            let to = if r == last_row {
                last_line.clamp(0, n - 1)
            } else {
                n - 1
            };
            // (A table is one line of Vim's: the whole of it.)
            if (from == 0 && to == n - 1) || refuses_text(shape.view) {
                // The whole block (a folded one with its children; an open one's children move up).
                if r == zoom {
                    zoom_gone = true;
                }
                let with_children = self.is_collapsed(r) || r == zoom;
                let i = r as usize;
                self.apply_op(|d| d.remove(i, with_children));
                r -= 1;
                continue;
            }
            let mut kept = lines.clone();
            kept.drain(from as usize..=to as usize);
            let edit = kept.join("\n");
            self.vim_set_body_op(r, &edit);
            r -= 1;
        }
        // Vim keeps one empty line: a page (or a zoom) without blocks gets an empty one.
        if self.model.document().is_empty()
            || (!zoom_gone && self.model.first_visible_row().is_none())
        {
            let count = self.model.document().count();
            let after = count.checked_sub(1);
            let list_item = !self.document_mode();
            self.apply_op(|d| d.insert_after(after, "", 0, list_item));
        }
        self.end_command(Focus::at(first_row.min(self.model.count() as isize - 1), 0));
        if zoom_gone {
            self.zoom_to(-1);
        }
        if self.editing_row() >= 0 {
            self.emit_edit_text_reset();
        }
        self.sync_model();
        true
    }

    /// Vim's linewise put, as one step: `lines` (or the blocks of `markdown`, when given) as new
    /// blocks after `row` and its children (`below`) or before it — into the text of a code
    /// block, quote… below / above its line `line` instead. `freed_ids`: block ids the text may
    /// keep (it was deleted from this page: a move). The first new row (the row itself for lines
    /// put into its text), -1 when refused.
    pub fn vim_put_lines(
        &mut self,
        row: isize,
        line: isize,
        below: bool,
        lines: &[String],
        markdown: &str,
        freed_ids: &HashSet<String>,
    ) -> isize {
        if self.refuses_edit() || self.source_mode || !self.valid_row(row) {
            return -1;
        }
        let shape = self.model.shape_at(row as usize);
        if markdown.is_empty() && lines_in_text(shape.view) {
            // Into the text: below / above that line.
            let mut own: Vec<String> = shape.edit_text.split('\n').map(str::to_owned).collect();
            let at = (if below { line + 1 } else { line }).clamp(0, own.len() as isize) as usize;
            for (i, l) in lines.iter().enumerate() {
                own.insert(at + i, l.clone());
            }
            let edit = own.join("\n");
            self.begin_command();
            self.vim_set_body_op(row, &edit);
            self.end_command(Focus::at(row, -1));
            if self.editing_row() == row {
                self.emit_edit_text_reset();
            }
            self.sync_model();
            return row;
        }
        struct Piece {
            body: String,
            depth: usize,
            list_item: bool,
        }
        let mut pieces: Vec<Piece> = Vec::new();
        let (target_kind, target_depth) = {
            let target = self.model.document().at(row as usize);
            (target.kind, target.depth)
        };
        let into_list = target_kind == BlockKind::ListItem
            || (!self.document_mode() && target_kind == BlockKind::Paragraph);
        if !markdown.is_empty() {
            let text = markdown.replace("\r\n", "\n");
            // Ids that resolve elsewhere would be duplicated (yy p); a deleted block's stay (dd p).
            let text = self.without_taken_ids(&text, freed_ids, false);
            let doc = BlockDocument::new(&text);
            let base = if doc.is_empty() { 0 } else { doc.at(0).depth };
            for k in 0..doc.count() {
                let e = doc.at(k);
                let mut body = e.body.clone();
                let closing = blocktext::missing_closing_fence(&body);
                if !closing.is_empty() {
                    body.push('\n');
                    body.push_str(&closing);
                }
                pieces.push(Piece {
                    body,
                    depth: e.depth.saturating_sub(base),
                    list_item: into_list || e.kind == BlockKind::ListItem,
                });
            }
        }
        if pieces.is_empty() {
            pieces = lines
                .iter()
                .map(|l| Piece {
                    body: l.clone(),
                    depth: 0,
                    list_item: into_list,
                })
                .collect();
        }
        if pieces.is_empty() {
            return -1;
        }
        self.begin_command();
        // Below: after the block and its children; above: where the block is (after the row
        // before it at the block's depth — its parent, or its previous sibling's subtree).
        let mut last: isize = if below { row } else { row - 1 };
        let mut first_uid: Uid = 0;
        for p in &pieces {
            let at = if last >= 0 { Some(last as usize) } else { None };
            let d = target_depth + p.depth;
            let r = self.apply_op(|doc| doc.insert_after(at, &p.body, d, p.list_item));
            if let Some(f) = r.focus {
                last = f as isize;
                if first_uid == 0 {
                    first_uid = self.uid_at(last);
                }
            }
        }
        let first_new = if first_uid != 0 {
            self.row_of(first_uid)
        } else {
            -1
        };
        self.end_command(Focus::at(first_new, 0));
        self.sync_model();
        first_new
    }

    /// o / O: a new line to type into below / above line `line` of `row` — a new block on a text
    /// block's last / first line (Enter at its end / start), a line in the text otherwise.
    /// `(row, cursor)`: where the caret goes; row -1 when refused.
    pub fn vim_open_line(&mut self, row: isize, line: isize, below: bool) -> (isize, isize) {
        if self.refuses_edit() || self.source_mode || !self.valid_row(row) {
            return (-1, 0);
        }
        let shape = self.model.shape_at(row as usize);
        let lines: Vec<&str> = shape.edit_text.split('\n').collect();
        let line = line.clamp(0, lines.len() as isize - 1) as usize;
        let edge = if below {
            line == lines.len() - 1
        } else {
            line == 0
        };
        let (depth, kind) = {
            let entry = self.model.document().at(row as usize);
            (entry.depth, entry.kind)
        };
        if refuses_text(shape.view)
            || (!lines_in_text(shape.view) && edge && (below || shape.edit_text.is_empty()))
        {
            // A new block after (or before) this one at its depth.
            let list_item = kind == BlockKind::ListItem || !self.document_mode();
            if below && !refuses_text(shape.view) {
                // Enter at the block's end (a task goes on as a task; a block with children gets
                // its first child).
                let r = self.split(row, shape.edit_text.len() as isize);
                if r.row >= 0 {
                    return (r.row, r.cursor);
                }
            }
            self.begin_command();
            let after = if below { row } else { row - 1 };
            let at = if after >= 0 {
                Some(after as usize)
            } else {
                None
            };
            let r = self.apply_op(|d| d.insert_after(at, "", depth, list_item));
            let focus = r.focus.map_or(-1, |f| f as isize);
            self.end_command(Focus::at(focus, 0));
            self.sync_model();
            return (focus, 0);
        }
        if !lines_in_text(shape.view) && edge && !below {
            // Enter at the start: an empty block above (a task: an empty task), the text below it.
            let uid = self.uid_at(row);
            self.split(row, 0);
            let moved = self.row_of(uid);
            let new_row = if moved > 0 {
                self.previous_visible_row(moved)
            } else {
                -1
            };
            if new_row >= 0 && self.edit_text_at(new_row).is_empty() {
                return (new_row, 0);
            }
            return (moved, 0);
        }
        // A new line in the block's text, with the line's indentation.
        let indent: String = lines[line]
            .chars()
            .take_while(|&c| c == ' ' || c == '\t')
            .collect();
        let offset: usize = lines[..line].iter().map(|l| l.len() + 1).sum();
        let at = if below {
            offset + lines[line].len()
        } else {
            offset
        };
        let inserted = if below {
            format!("\n{indent}")
        } else {
            format!("{indent}\n")
        };
        let edit = format!(
            "{}{}{}",
            &shape.edit_text[..at],
            inserted,
            &shape.edit_text[at..]
        );
        self.begin_command();
        self.vim_set_body_op(row, &edit);
        let caret = (if below {
            at + 1 + indent.len()
        } else {
            at + indent.len()
        }) as isize;
        self.end_command(Focus::at(row, caret));
        if self.editing_row() == row {
            self.emit_edit_text_reset();
        }
        self.sync_model();
        (row, caret)
    }

    /// `>` / `<`: rows `[first_row, last_row]` indented (`levels` > 0) or outdented `levels` times as
    /// Tab does (with their children; a document indents list items only); lines
    /// `[first_line, last_line]` of a code block, quote… (`first_row == last_row`) get or lose
    /// tabs instead. One step.
    pub fn vim_shift_lines(
        &mut self,
        first_row: isize,
        first_line: isize,
        last_row: isize,
        last_line: isize,
        levels: i32,
    ) -> bool {
        if self.refuses_edit()
            || self.source_mode
            || !self.valid_row(first_row)
            || !self.valid_row(last_row)
            || levels == 0
        {
            return false;
        }
        let shape = self.model.shape_at(first_row as usize);
        if first_row == last_row && lines_in_text(shape.view) && shape.edit_text.contains('\n') {
            // Lines of code: a tab per level.
            let mut lines: Vec<String> = shape.edit_text.split('\n').map(str::to_owned).collect();
            let from = first_line.max(0);
            let to = last_line.min(lines.len() as isize - 1);
            let mut i = from;
            while i <= to {
                let l = &mut lines[i as usize];
                i += 1;
                if l.is_empty() {
                    continue;
                }
                for _ in 0..levels.unsigned_abs() {
                    if levels > 0 {
                        l.insert(0, '\t');
                    } else if l.starts_with('\t') {
                        l.remove(0);
                    } else {
                        let n = l.bytes().take(4).take_while(|&c| c == b' ').count();
                        l.drain(..n);
                    }
                }
            }
            let edit = lines.join("\n");
            if edit == shape.edit_text {
                return false;
            }
            self.begin_command();
            self.vim_set_body_op(first_row, &edit);
            let f = self.current_focus();
            self.end_command(f);
            if self.editing_row() == first_row {
                self.emit_edit_text_reset();
            }
            self.sync_model();
            return true;
        }
        // Blocks, as Tab / Shift+Tab: a document indents list items only.
        if self.document_mode()
            && self.model.document().at(first_row as usize).kind != BlockKind::ListItem
        {
            return false;
        }
        let first_uid = self.uid_at(first_row);
        let last_uid = self.uid_at(last_row);
        let mut changed = false;
        self.begin_command();
        for _ in 0..levels.unsigned_abs() {
            let a = self.row_of(first_uid);
            let b = self.row_of(last_uid);
            if a < 0 || b < 0 {
                break;
            }
            let (a, b) = (a as usize, b as usize);
            let r = self.apply_op(|d| {
                if levels > 0 {
                    d.indent_range(a, b)
                } else {
                    d.outdent_range(a, b)
                }
            });
            if !r.changed() {
                break;
            }
            changed = true;
        }
        let f = self.current_focus();
        self.end_command(f);
        if changed && self.editing_row() >= 0 {
            self.emit_edit_text_reset();
        }
        self.sync_model();
        changed
    }

    /// The Markdown of rows `[first, last]` (each with the children a fold hides), as a block
    /// copy writes it — what a linewise yank of whole blocks keeps.
    pub fn vim_rows_markdown(&self, first: isize, last: isize) -> String {
        if !self.valid_row(first) || !self.valid_row(last) || last < first {
            return String::new();
        }
        // Each visible row, with the children its fold hides; an open block's children are rows of
        // their own (they are in the range or not).
        let doc = self.model.document();
        let mut parts: Vec<String> = Vec::new();
        for r in first..=last {
            if !self.is_visible(r) {
                continue;
            }
            if self.is_collapsed(r) {
                parts.push(brulion_markdown::blocks_markdown(doc, &[r as usize]));
                continue;
            }
            // The block alone: its source re-based like a copy (its children left out).
            let one = BlockDocument::new(&doc.closed_source(r as usize));
            let tops: &[usize] = if one.is_empty() { &[] } else { &[0] };
            parts.push(brulion_markdown::blocks_markdown(&one, tops));
        }
        // Nested rows keep their nesting relative to the first one.
        if parts.len() > 1 {
            let base = doc.at(first as usize).depth;
            let mut indented = String::new();
            let mut i = 0;
            for r in first..=last {
                if !self.is_visible(r) {
                    continue;
                }
                let rel = doc.at(r as usize).depth.saturating_sub(base);
                let ls: Vec<String> = parts[i]
                    .split('\n')
                    .map(|l| {
                        if l.is_empty() {
                            String::new()
                        } else {
                            format!("{}{l}", "\t".repeat(rel))
                        }
                    })
                    .collect();
                i += 1;
                if !indented.is_empty() {
                    indented.push('\n');
                }
                indented.push_str(&ls.join("\n"));
            }
            return indented;
        }
        parts.into_iter().next().unwrap_or_default()
    }

    /// Every row Vim's lines come from (see [`TextRow`]).
    pub fn vim_text_rows(&self) -> Vec<TextRow> {
        let mut out = Vec::new();
        let mut r = self.model.first_visible_row();
        while let Some(row) = r {
            let shape = self.model.shape_at(row);
            if shape.view != BlockView::Frontmatter {
                let opaque = refuses_text(shape.view);
                out.push(TextRow {
                    row: row as isize,
                    text: if opaque {
                        String::new()
                    } else {
                        shape.edit_text
                    },
                    opaque,
                    collapsed: self.is_collapsed(row as isize),
                });
            }
            r = self.model.next_visible_row(row as isize);
        }
        out
    }

    /// The block ids of rows `[first, last]` with their subtrees (what a delete frees for a put
    /// elsewhere on the page).
    pub fn vim_rows_block_ids(&self, first: isize, last: isize) -> HashSet<String> {
        let mut ids = HashSet::new();
        let doc = self.model.document();
        let mut r = first.max(0);
        while r <= last && (r as usize) < doc.count() {
            if let Some(sub) = doc.subtree_range(r as usize) {
                for k in sub.first..=sub.last() {
                    let id = &doc.at(k).block_id;
                    if !id.is_empty() {
                        ids.insert(id.clone());
                    }
                }
            }
            r += 1;
        }
        ids
    }
}
