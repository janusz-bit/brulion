//! [`VimSourceBuffer`] — source mode's text field as a [`brulion_vim::Buffer`] (`vimsourcebuffer.h`,
//! `vimsourcetext.h`, docs/UI.md "Vim mode"): its text's lines are Vim's lines, its caret and
//! selection the field's ([`SourceEdit::cursor_position`], [`SourceEdit::move_cursor_selection`]);
//! edits go through the field's document ([`SourceEdit::replace`]), so whatever hands the field's
//! edits to the controller (the C++ `SourceTextSync`) sees them like any typing. One change of Vim
//! is one step of `u` / Ctrl+R: the steps of the field's own history a change made are undone and
//! redone together (a step that cannot be one of them — the history changed under it — goes
//! alone).
//!
//! # Differences
//!
//! * The C++ buffer worked on a QML `TextEdit` and its `QTextDocument`; here the field is a
//!   [`SourceEdit`] (what of the two the buffer used), shared with the view
//!   (`Rc<RefCell<dyn SourceEdit>>`, as the C++ kept a `QPointer`). [`SourceTextEdit`] is one in
//!   memory with a history like the document's (the tests' `TextEdit`).
//! * Positions are byte offsets in the text (lines end with "\n"), the C++'s were UTF-16.
//! * `VimSourceText` (the C++ abstract class between the session and this buffer) is not needed:
//!   the field is what varies; its callbacks are [`SourceBufferEvent`]s, `onView` is the function
//!   given to [`VimSourceBuffer::over`], `onSave` the controller given there.
//! * The lines `:g` marks follow the edits through positions the field tracks
//!   ([`SourceEdit::track`], as a `QTextCursor` follows its document); they are released when the
//!   change of Vim ends.
//! * Kept from the C++: each edit is an edit block opened by a cursor at the text's start
//!   (`QTextCursor c(doc)`), so `u` puts the caret at the text's start unless the change began
//!   there (QTextDocument's CursorMoved command; [`SourceTextEdit`] keeps it).

use std::cell::RefCell;
use std::rc::Rc;

use brulion_vim::chars::{column_of_units, floor_boundary, units_before};
use brulion_vim::{Anchor, Buffer, Mode, Position, Register, ScrollTo, SelectionShape};

use crate::controller::PageController;

/// What the source buffer needs of the source editor's text field (the C++ used a QML `TextEdit`
/// and its `QTextDocument`). Positions are byte offsets in [`SourceEdit::text`], at character
/// boundaries.
pub trait SourceEdit {
    /// The whole text (lines end with "\n").
    fn text(&self) -> String;
    /// The caret.
    fn cursor_position(&self) -> usize;
    /// The caret to `pos`, the selection gone (`cursorPosition`).
    fn set_cursor_position(&mut self, pos: usize);
    fn deselect(&mut self);
    /// The selection from where the caret is to `pos`, the caret there (`moveCursorSelection`).
    fn move_cursor_selection(&mut self, pos: usize);
    /// The edits until [`SourceEdit::end_edit_block`] are one step of the history
    /// (`QTextCursor::beginEditBlock()` of a cursor standing at `cursor`: undoing the step puts the
    /// caret back there when its first edit was elsewhere — `QTextDocument`'s CursorMoved item).
    fn begin_edit_block(&mut self, cursor: usize);
    fn end_edit_block(&mut self);
    /// `[from, to)` replaced by `text` (outside an edit block: a step of its own). The caret and
    /// the tracked positions follow the edit as `QTextCursor`s follow their document.
    fn replace(&mut self, from: usize, to: usize, text: &str);
    /// The steps the field can undo (`availableUndoSteps`).
    fn available_undo_steps(&self) -> usize;
    fn is_undo_available(&self) -> bool;
    fn is_redo_available(&self) -> bool;
    /// A step that changes nothing (a change of Vim starts with one, so that its typing never
    /// merges into the step before it).
    fn append_undo_barrier(&mut self);
    /// Undo one step: where `QTextDocument::undo(cursor)` puts the cursor (`None`: nowhere — a
    /// barrier).
    fn undo(&mut self) -> Option<usize>;
    /// Redo one step: where `QTextDocument::redo(cursor)` puts the cursor.
    fn redo(&mut self) -> Option<usize>;
    /// A position that follows the edits as a `QTextCursor` does (an insertion at it moves it on,
    /// a removal around it leaves it at the removal's start): its id.
    fn track(&mut self, pos: usize) -> u64;
    /// Where tracked position `id` is now (`None`: released).
    fn tracked(&self, id: u64) -> Option<usize>;
    fn release(&mut self, id: u64);
}

/// One command of a step (`QTextUndoCommand`): an edit, or where the block's cursor stood.
#[derive(Debug, Clone)]
enum Op {
    Edit {
        pos: usize,
        removed: String,
        inserted: String,
    },
    CursorMoved(usize),
}

#[derive(Debug, Clone)]
enum Step {
    Barrier,
    Block(Vec<Op>),
}

/// A [`SourceEdit`] in memory: a plain text field with `QTextDocument`'s history — an edit block
/// one step, a barrier one, the caret after an undo or a redo where the document puts its cursor
/// (`QTextDocumentPrivate::undoRedo()`: after what an undo brings back, where a redo's insertion
/// ends; the block's own cursor when it moved before the first edit).
#[derive(Debug, Default)]
pub struct SourceTextEdit {
    text: String,
    cursor: usize,
    anchor: usize,
    steps: Vec<Step>,
    /// Steps done (the rest are undone).
    index: usize,
    /// The edit block being made: its commands, and the position of the cursor that opened it
    /// (`editBlockCursorPosition`, `None` once used).
    open: Option<(Vec<Op>, Option<usize>)>,
    depth: usize,
    tracked: Vec<(u64, usize)>,
    next_track: u64,
}

/// `p` moved by `removed_len` bytes removed at `from` and `inserted_len` inserted there
/// (`QTextCursorPrivate::adjustPosition`: an insertion at the position moves it on).
fn adjusted(p: usize, from: usize, removed_len: usize, inserted_len: usize) -> usize {
    if p < from {
        return p;
    }
    let p = if p < from + removed_len {
        from
    } else {
        p - removed_len
    };
    p + inserted_len
}

impl SourceTextEdit {
    pub fn new(text: &str) -> Self {
        SourceTextEdit {
            text: text.to_owned(),
            ..SourceTextEdit::default()
        }
    }

    /// The text set anew (`text` of the TextEdit): the history goes, the caret to the start.
    pub fn set_text(&mut self, text: &str) {
        self.text = text.to_owned();
        self.cursor = 0;
        self.anchor = 0;
        self.steps.clear();
        self.index = 0;
        self.open = None;
        self.depth = 0;
    }

    pub fn selected_text(&self) -> String {
        let (a, b) = (self.anchor.min(self.cursor), self.anchor.max(self.cursor));
        self.text[a..b].to_owned()
    }

    fn apply(&mut self, from: usize, removed_len: usize, inserted: &str) {
        self.text.replace_range(from..from + removed_len, inserted);
        for (_, p) in &mut self.tracked {
            *p = adjusted(*p, from, removed_len, inserted.len());
        }
        self.cursor = adjusted(self.cursor, from, removed_len, inserted.len());
        self.anchor = adjusted(self.anchor, from, removed_len, inserted.len());
    }

    fn push_step(&mut self, step: Step) {
        self.steps.truncate(self.index);
        self.steps.push(step);
        self.index = self.steps.len();
    }

    fn set_caret(&mut self, at: Option<usize>) -> Option<usize> {
        if let Some(at) = at {
            self.cursor = at;
            self.anchor = at;
        }
        at
    }
}

impl SourceEdit for SourceTextEdit {
    fn text(&self) -> String {
        self.text.clone()
    }

    fn cursor_position(&self) -> usize {
        self.cursor
    }

    fn set_cursor_position(&mut self, pos: usize) {
        self.cursor = floor_boundary(&self.text, pos);
        self.anchor = self.cursor;
    }

    fn deselect(&mut self) {
        self.anchor = self.cursor;
    }

    fn move_cursor_selection(&mut self, pos: usize) {
        self.cursor = floor_boundary(&self.text, pos);
    }

    fn begin_edit_block(&mut self, cursor: usize) {
        if self.depth == 0 {
            self.open = Some((Vec::new(), Some(cursor)));
        }
        self.depth += 1;
    }

    fn end_edit_block(&mut self) {
        if self.depth == 0 {
            return;
        }
        self.depth -= 1;
        if self.depth > 0 {
            return;
        }
        if let Some((ops, _)) = self.open.take()
            && !ops.is_empty()
        {
            self.push_step(Step::Block(ops));
        }
    }

    fn replace(&mut self, from: usize, to: usize, text: &str) {
        let (from, to) = (from.min(to), from.max(to));
        let from = floor_boundary(&self.text, from);
        let to = floor_boundary(&self.text, to);
        let removed = self.text[from..to].to_owned();
        if removed.is_empty() && text.is_empty() {
            return;
        }
        self.apply(from, removed.len(), text);
        let op = Op::Edit {
            pos: from,
            removed,
            inserted: text.to_owned(),
        };
        match &mut self.open {
            Some((ops, block_cursor)) => {
                // (QTextDocumentPrivate::appendUndoItem(): the block's cursor is recorded before
                // the first command at another position)
                if let Some(c) = *block_cursor
                    && c != from
                {
                    ops.push(Op::CursorMoved(c));
                    *block_cursor = None;
                }
                ops.push(op);
            }
            None => self.push_step(Step::Block(vec![op])),
        }
    }

    fn available_undo_steps(&self) -> usize {
        self.index
    }

    fn is_undo_available(&self) -> bool {
        self.index > 0
    }

    fn is_redo_available(&self) -> bool {
        self.index < self.steps.len()
    }

    fn append_undo_barrier(&mut self) {
        self.push_step(Step::Barrier);
    }

    fn undo(&mut self) -> Option<usize> {
        if self.index == 0 {
            return None;
        }
        self.index -= 1;
        let Step::Block(ops) = self.steps[self.index].clone() else {
            return None;
        };
        // The commands backwards (an edit's insertion before its removal), the cursor where the
        // last of them leaves editPos + editLength.
        let (mut pos, mut len): (Option<usize>, usize) = (None, 0);
        for op in ops.iter().rev() {
            match op {
                Op::CursorMoved(c) => {
                    pos = Some(*c);
                    len = 0;
                }
                Op::Edit {
                    pos: at,
                    removed,
                    inserted,
                } => {
                    if !inserted.is_empty() {
                        self.apply(*at, inserted.len(), "");
                        pos = Some(*at);
                        len = 0;
                    }
                    if !removed.is_empty() {
                        self.apply(*at, 0, removed);
                        if pos != Some(*at) {
                            len = 0;
                        }
                        pos = Some(*at);
                        len += removed.len();
                    }
                }
            }
        }
        self.set_caret(pos.map(|p| p + len))
    }

    fn redo(&mut self) -> Option<usize> {
        if self.index >= self.steps.len() {
            return None;
        }
        let step = self.steps[self.index].clone();
        self.index += 1;
        let Step::Block(ops) = step else { return None };
        let (mut pos, mut len): (Option<usize>, usize) = (None, 0);
        for op in &ops {
            match op {
                Op::CursorMoved(c) => {
                    pos = Some(*c);
                    len = 0;
                }
                Op::Edit {
                    pos: at,
                    removed,
                    inserted,
                } => {
                    if !removed.is_empty() {
                        self.apply(*at, removed.len(), "");
                        pos = Some(*at);
                        len = 0;
                    }
                    if !inserted.is_empty() {
                        self.apply(*at, 0, inserted);
                        if pos != Some(*at) {
                            len = 0;
                        }
                        pos = Some(*at);
                        len += inserted.len();
                    }
                }
            }
        }
        self.set_caret(pos.map(|p| p + len))
    }

    fn track(&mut self, pos: usize) -> u64 {
        self.next_track += 1;
        self.tracked
            .push((self.next_track, pos.min(self.text.len())));
        self.next_track
    }

    fn tracked(&self, id: u64) -> Option<usize> {
        self.tracked.iter().find(|(i, _)| *i == id).map(|(_, p)| *p)
    }

    fn release(&mut self, id: u64) {
        self.tracked.retain(|(i, _)| *i != id);
    }
}

/// What the editor shows beyond the field (the C++ buffer's callbacks).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SourceBufferEvent {
    Mode(Mode),
    /// zt zz zb: the text `position` to the view's top, middle or bottom.
    Scroll {
        position: usize,
        to: ScrollTo,
    },
    /// :q (`force`: :q!).
    Quit(bool),
}

/// The text positions of the view's first and last lines (H M L); `None` when not known.
pub type ViewPositions<'a> = &'a dyn Fn() -> Option<(usize, usize)>;

/// A change's steps of the field's history: its undo count before and after it.
#[derive(Debug, Clone, Copy)]
struct Group {
    before: usize,
    after: usize,
}

/// The source text's Vim buffer: its own state between calls.
#[derive(Default)]
pub struct VimSourceBuffer {
    edit: Option<Rc<RefCell<dyn SourceEdit>>>,
    cursor: Position,
    selection_shown: bool,
    block: Vec<usize>,
    depth: usize,
    steps_before: usize,
    undone: Vec<Group>,
    done: Vec<Group>,
    page_lines: usize,
    /// The positions `:g`'s line anchors track (released when the change ends).
    tracked: RefCell<Vec<u64>>,
    events: Vec<SourceBufferEvent>,
}

impl std::fmt::Debug for VimSourceBuffer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VimSourceBuffer")
            .field("attached", &self.edit.is_some())
            .field("cursor", &self.cursor)
            .field("block", &self.block)
            .finish_non_exhaustive()
    }
}

impl VimSourceBuffer {
    pub fn new() -> Self {
        VimSourceBuffer {
            page_lines: 20,
            ..VimSourceBuffer::default()
        }
    }

    /// The source editor's text field (`setEdit()`; `None`: none).
    pub fn set_edit(&mut self, edit: Option<Rc<RefCell<dyn SourceEdit>>>) {
        self.edit = edit;
        self.depth = 0;
        self.done.clear();
        self.undone.clear();
        self.selection_shown = false;
        self.tracked.borrow_mut().clear();
    }

    pub fn edit(&self) -> Option<&Rc<RefCell<dyn SourceEdit>>> {
        self.edit.as_ref()
    }

    pub fn set_page_lines(&mut self, lines: usize) {
        self.page_lines = lines.max(1);
    }

    /// Vim's visual block while shown: the text positions `[from, to)` of each of its lines, one
    /// after another (the source view draws them; the field selects nothing then).
    pub fn block_selection(&self) -> &[usize] {
        &self.block
    }

    /// The events since the last call, oldest first.
    pub fn take_events(&mut self) -> Vec<SourceBufferEvent> {
        std::mem::take(&mut self.events)
    }

    /// The buffer for the calls of the engine (`page`: what :w saves).
    pub fn over<'a>(
        &'a mut self,
        page: Option<&'a mut PageController>,
        view: Option<ViewPositions<'a>>,
    ) -> SourceBuffer<'a> {
        SourceBuffer {
            buf: self,
            page,
            view,
        }
    }

    fn text(&self) -> String {
        self.edit
            .as_ref()
            .map(|e| e.borrow().text())
            .unwrap_or_default()
    }

    fn lines_of(text: &str) -> Vec<&str> {
        text.split('\n').collect()
    }

    /// The start of line `i` of `text` (clamped to its lines).
    fn line_start(text: &str, i: usize) -> (usize, &str) {
        let mut start = 0;
        let mut last = ("", 0);
        for (k, l) in text.split('\n').enumerate() {
            if k == i {
                return (start, l);
            }
            last = (l, start);
            start += l.len() + 1;
        }
        (last.1, last.0)
    }

    /// The text position of `p` (`positionOf()`).
    pub fn position_of(&self, p: Position) -> usize {
        if self.edit.is_none() {
            return 0;
        }
        let text = self.text();
        let (start, line) = Self::line_start(&text, p.line);
        start + floor_boundary(line, p.column.min(line.len()))
    }

    /// The line and column of text position `pos` (`positionAt()`).
    pub fn position_at(&self, pos: usize) -> Position {
        if self.edit.is_none() {
            return Position::default();
        }
        let text = self.text();
        let pos = floor_boundary(&text, pos.min(text.len()));
        let line = text[..pos].matches('\n').count();
        let start = text[..pos].rfind('\n').map_or(0, |i| i + 1);
        Position::new(line, pos - start)
    }

    fn caret(&self) -> usize {
        self.edit
            .as_ref()
            .map_or(0, |e| e.borrow().cursor_position())
    }

    fn set_caret(&self, pos: usize) {
        if let Some(e) = &self.edit {
            let mut e = e.borrow_mut();
            e.deselect();
            e.set_cursor_position(pos);
        }
    }

    /// What > and < put in or take out: a tab, or the spaces the text indents with.
    pub fn indent_unit(&self) -> String {
        if self.edit.is_none() {
            return "\t".into();
        }
        let text = self.text();
        // The text's own: a tab, or the fewest spaces a list item is indented with.
        let mut spaces = 0;
        for t in text.split('\n').take(2000) {
            if t.starts_with('\t') {
                return "\t".into();
            }
            let k = t.bytes().take_while(|&b| b == b' ').count();
            if k >= 2 && k < t.len() {
                let rest = &t[k..];
                let mut chars = rest.chars();
                let marker = rest.starts_with("- ")
                    || rest.starts_with("* ")
                    || rest.starts_with("+ ")
                    || (rest.chars().count() > 1 && chars.next().is_some_and(char::is_numeric));
                if marker && (spaces == 0 || k < spaces) {
                    spaces = k;
                }
            }
        }
        if (2..=8).contains(&spaces) {
            " ".repeat(spaces)
        } else {
            "\t".into()
        }
    }

    /// The field's selection `[start, end)` (start the anchor's side) of a visual line selection.
    fn lines_selection(&self, anchor: Position, cursor: Position) -> (usize, usize) {
        let first = anchor.line.min(cursor.line);
        let last = anchor.line.max(cursor.line);
        let text = self.text();
        let (from, _) = Self::line_start(&text, first);
        let (start, l) = Self::line_start(&text, last);
        let to = start + l.len();
        if cursor.line >= anchor.line {
            (from, to)
        } else {
            (to, from)
        }
    }

    /// The text position after the character at `p` (an inclusive end).
    fn after_character(&self, p: Position) -> usize {
        let text = self.text();
        let (start, line) = Self::line_start(&text, p.line);
        let pos = self.position_of(p);
        let after = if p.column >= line.len() {
            pos + 1
        } else {
            start + brulion_vim::next_boundary(line, p.column)
        };
        after.min(text.len())
    }

    fn text_selection(&self, anchor: Position, cursor: Position) -> (usize, usize) {
        // Both ends included: the later one's character too.
        let a = self.position_of(anchor);
        let c = self.position_of(cursor);
        if c >= a {
            (a, self.after_character(cursor))
        } else {
            (self.after_character(anchor), c)
        }
    }

    fn show_block(&mut self, anchor: Position, cursor: Position) {
        self.cursor = cursor;
        self.selection_shown = true;
        let text = self.text();
        let lines = Self::lines_of(&text);
        let line = |i: usize| lines.get(i).copied().unwrap_or("");
        let a = brulion_vim::characters_before(line(anchor.line), anchor.column);
        let c = brulion_vim::characters_before(line(cursor.line), cursor.column);
        for l in anchor.line.min(cursor.line)..=anchor.line.max(cursor.line) {
            let t = line(l);
            let from = self.position_of(Position::new(
                l,
                brulion_vim::column_at_characters(t, a.min(c)),
            ));
            let to = self.position_of(Position::new(
                l,
                brulion_vim::column_at_characters(t, a.max(c) + 1),
            ));
            self.block.push(from);
            self.block.push(to);
        }
        let at = self.position_of(cursor);
        self.set_caret(at);
    }

    fn release_tracked(&self) {
        let ids = std::mem::take(&mut *self.tracked.borrow_mut());
        if let Some(e) = &self.edit {
            let mut e = e.borrow_mut();
            for id in ids {
                e.release(id);
            }
        }
    }
}

/// [`VimSourceBuffer`] with what it calls out to: the [`brulion_vim::Buffer`] the engine edits.
pub struct SourceBuffer<'a> {
    buf: &'a mut VimSourceBuffer,
    page: Option<&'a mut PageController>,
    view: Option<ViewPositions<'a>>,
}

impl std::fmt::Debug for SourceBuffer<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SourceBuffer")
            .field("buf", &self.buf)
            .finish_non_exhaustive()
    }
}

/// `f`'s edits as one edit block opened by a cursor at the text's start, as the C++'s
/// `QTextCursor c(doc); c.beginEditBlock();` (its undo puts the caret there when the first edit was
/// elsewhere).
fn edit_block(e: &Rc<RefCell<dyn SourceEdit>>, f: impl FnOnce(&mut dyn SourceEdit)) {
    let mut e = e.borrow_mut();
    e.begin_edit_block(0);
    f(&mut *e);
    e.end_edit_block();
}

impl SourceBuffer<'_> {
    fn edit(&self) -> Option<Rc<RefCell<dyn SourceEdit>>> {
        self.buf.edit.clone()
    }
}

impl Buffer for SourceBuffer<'_> {
    fn line_count(&self) -> usize {
        if self.buf.edit.is_none() {
            return 1;
        }
        self.buf.text().split('\n').count().max(1)
    }

    fn line(&self, i: usize) -> String {
        let text = self.buf.text();
        text.split('\n').nth(i).unwrap_or("").to_owned()
    }

    fn cursor(&self) -> Position {
        if self.buf.selection_shown {
            return self.buf.cursor;
        }
        self.buf.position_at(self.buf.caret())
    }

    fn set_cursor(&mut self, p: Position) {
        self.buf.cursor = p;
        self.buf.selection_shown = false;
        let at = self.buf.position_of(p);
        self.buf.set_caret(at);
    }

    fn show_selection(&mut self, anchor: Position, cursor: Position, shape: SelectionShape) {
        self.buf.block.clear();
        if shape == SelectionShape::None || self.buf.edit.is_none() {
            self.set_cursor(cursor);
            return;
        }
        if shape == SelectionShape::Block {
            self.buf.show_block(anchor, cursor);
            return;
        }
        self.buf.cursor = cursor;
        self.buf.selection_shown = true;
        let (start, end) = if shape == SelectionShape::Lines {
            self.buf.lines_selection(anchor, cursor)
        } else {
            self.buf.text_selection(anchor, cursor)
        };
        if let Some(e) = self.edit() {
            let mut e = e.borrow_mut();
            e.deselect();
            e.set_cursor_position(start);
            e.move_cursor_selection(end);
        }
    }

    fn replace(&mut self, from: Position, to: Position, text: &str) -> bool {
        let Some(e) = self.edit() else { return false };
        let (a, b) = (self.buf.position_of(from), self.buf.position_of(to));
        edit_block(&e, |e| e.replace(a, b, text));
        true
    }

    fn remove_lines(&mut self, first: usize, last: usize) -> bool {
        let Some(e) = self.edit() else { return false };
        let text = self.buf.text();
        let count = text.split('\n').count();
        if first >= count || last >= count {
            return false;
        }
        let (mut start, _) = VimSourceBuffer::line_start(&text, first);
        let (b_start, b_line) = VimSourceBuffer::line_start(&text, last);
        let mut end = b_start + b_line.len();
        if last + 1 < count {
            end += 1; // the line break after the last line
        } else if first > 0 {
            start -= 1; // the last lines: the line break before them
        }
        edit_block(&e, |e| e.replace(start, end, ""));
        true
    }

    fn put_lines(&mut self, line: usize, below: bool, reg: &Register) -> Option<usize> {
        let e = self.edit()?;
        let text = self.buf.text();
        if line >= text.split('\n').count() {
            return None;
        }
        let (start, l) = VimSourceBuffer::line_start(&text, line);
        if below {
            let at = start + l.len();
            edit_block(&e, |e| e.replace(at, at, &format!("\n{}", reg.text)));
        } else {
            edit_block(&e, |e| e.replace(start, start, &format!("{}\n", reg.text)));
        }
        Some(if below { line + 1 } else { line })
    }

    fn open_line(&mut self, line: usize, below: bool) -> Option<Position> {
        let e = self.edit()?;
        let text = self.buf.text();
        if line >= text.split('\n').count() {
            return None;
        }
        let (start, l) = VimSourceBuffer::line_start(&text, line);
        let indent = brulion_vim::indentation_of(l).to_owned();
        if below {
            let at = start + l.len();
            edit_block(&e, |e| e.replace(at, at, &format!("\n{indent}")));
        } else {
            edit_block(&e, |e| e.replace(start, start, &format!("{indent}\n")));
        }
        Some(Position::new(
            if below { line + 1 } else { line },
            indent.len(),
        ))
    }

    fn shift_lines(&mut self, first: usize, last: usize, levels: i32) -> bool {
        let Some(e) = self.edit() else { return false };
        if levels == 0 {
            return false;
        }
        let unit = self.buf.indent_unit();
        let width = if unit == "\t" { 4 } else { unit.len() };
        let text = self.buf.text();
        let lines: Vec<&str> = text.split('\n').collect();
        // Each line's indentation replaced, the last line first (the lines above keep their
        // places), in one edit block.
        edit_block(&e, |e| {
            for i in (first..=last.min(lines.len().saturating_sub(1))).rev() {
                let t = lines[i];
                if t.is_empty() {
                    continue;
                }
                let lead = brulion_vim::indentation_of(t);
                let mut out = lead.to_owned();
                if levels > 0 {
                    out = format!("{}{lead}", unit.repeat(levels as usize));
                } else {
                    for _ in 0..-levels {
                        if out.starts_with('\t') {
                            out.remove(0);
                            continue;
                        }
                        let s = out.bytes().take(width).take_while(|&b| b == b' ').count();
                        out.drain(..s);
                    }
                }
                if out == lead {
                    continue;
                }
                let (start, _) = VimSourceBuffer::line_start(&text, i);
                e.replace(start, start + lead.len(), &out);
            }
        });
        true
    }

    fn begin_change(&mut self) {
        self.buf.depth += 1;
        if self.buf.depth > 1 {
            return;
        }
        let Some(e) = self.edit() else { return };
        let mut e = e.borrow_mut();
        self.buf.steps_before = e.available_undo_steps();
        e.append_undo_barrier();
    }

    fn end_change(&mut self) {
        if self.buf.depth == 0 {
            return;
        }
        self.buf.depth -= 1;
        if self.buf.depth > 0 {
            return;
        }
        self.buf.release_tracked();
        let Some(e) = self.edit() else { return };
        let after = e.borrow().available_undo_steps();
        if after > self.buf.steps_before {
            self.buf.done.push(Group {
                before: self.buf.steps_before,
                after,
            });
            self.buf.undone.clear();
        }
        if self.buf.done.len() > 500 {
            let extra = self.buf.done.len() - 500;
            self.buf.done.drain(..extra);
        }
    }

    fn undo(&mut self) -> bool {
        let Some(e) = self.edit() else { return false };
        if !e.borrow().is_undo_available() {
            return false;
        }
        // (The field counts the items of its steps, an undo takes a whole step: undone until the
        // count is the one before the change.)
        let mut target: Option<usize> = None;
        let now = e.borrow().available_undo_steps();
        if self.buf.done.last().is_some_and(|g| g.after == now) {
            let g = self.buf.done.pop().unwrap();
            target = Some(g.before);
            self.buf.undone.push(g);
        } else {
            // The history went its own way (the text's undo, a reload): one step, no groups.
            self.buf.done.clear();
            self.buf.undone.clear();
        }
        let mut pos: Option<usize> = None;
        let caret = e.borrow().cursor_position();
        loop {
            if let Some(p) = e.borrow_mut().undo() {
                pos = Some(p);
            }
            let ed = e.borrow();
            match target {
                Some(t) if ed.is_undo_available() && ed.available_undo_steps() > t => {}
                _ => break,
            }
        }
        self.buf.selection_shown = false;
        self.buf.set_caret(pos.unwrap_or(caret));
        true
    }

    fn redo(&mut self) -> bool {
        let Some(e) = self.edit() else { return false };
        if !e.borrow().is_redo_available() {
            return false;
        }
        let mut target: Option<usize> = None;
        let now = e.borrow().available_undo_steps();
        if self.buf.undone.last().is_some_and(|g| g.before == now) {
            let g = self.buf.undone.pop().unwrap();
            target = Some(g.after);
            self.buf.done.push(g);
        } else {
            self.buf.done.clear();
            self.buf.undone.clear();
        }
        let mut pos = e.borrow().cursor_position();
        loop {
            if let Some(p) = e.borrow_mut().redo() {
                pos = p;
            }
            let ed = e.borrow();
            match target {
                Some(t) if ed.is_redo_available() && ed.available_undo_steps() < t => {}
                _ => break,
            }
        }
        self.buf.selection_shown = false;
        self.buf.set_caret(pos);
        true
    }

    fn mode_changed(&mut self, mode: Mode) {
        if !mode.is_visual() {
            self.buf.block.clear();
        }
        if !mode.is_visual() && self.buf.selection_shown {
            self.buf.selection_shown = false;
            if let Some(e) = self.edit() {
                e.borrow_mut().deselect();
            }
        }
        self.buf.events.push(SourceBufferEvent::Mode(mode));
    }

    fn save(&mut self) -> bool {
        self.page.as_deref_mut().is_some_and(PageController::save)
    }

    fn quit(&mut self, force: bool) {
        if let Some(page) = self.page.as_deref_mut() {
            page.save();
        }
        self.buf.events.push(SourceBufferEvent::Quit(force));
    }

    fn page_lines(&self) -> usize {
        self.buf.page_lines
    }

    fn scroll(&mut self, line: usize, to: ScrollTo) {
        let position = self.buf.position_of(Position::new(line, 0));
        self.buf
            .events
            .push(SourceBufferEvent::Scroll { position, to });
    }

    fn view_lines(&self) -> Option<(usize, usize)> {
        let (from, to) = (self.view?)()?;
        Some((
            self.buf.position_at(from).line,
            self.buf.position_at(to).line,
        ))
    }

    fn line_anchor(&self, line: usize) -> Anchor {
        let Some(e) = self.edit() else {
            return Anchor([0, 0, 0]);
        };
        let text = self.buf.text();
        if line >= text.split('\n').count() {
            return Anchor([0, 0, 0]);
        }
        // A position at the line's end: the field moves it with the edits, and a removed line
        // leaves it at the start of what followed (not at an end).
        let (start, l) = VimSourceBuffer::line_start(&text, line);
        let id = e.borrow_mut().track(start + l.len());
        self.buf.tracked.borrow_mut().push(id);
        Anchor([id, 0, 2])
    }

    fn line_of_anchor(&self, anchor: &Anchor) -> Option<usize> {
        let [id, _, kind] = anchor.0;
        if kind != 2 {
            return None;
        }
        let pos = self.edit()?.borrow().tracked(id)?;
        let text = self.buf.text();
        let p = self.buf.position_at(pos);
        let line = text.split('\n').nth(p.line)?;
        (p.column == line.len()).then_some(p.line)
    }

    /// A text position, kept as the C++ keeps it: its number of UTF-16 units from the text's start
    /// (it does not follow the edits; after an edit before it, the same number of units).
    fn anchor(&self, p: Position) -> Anchor {
        let pos = self.buf.position_of(p);
        Anchor([units_before(&self.buf.text(), pos) as u64, 0, 1])
    }

    fn anchor_position(&self, anchor: &Anchor) -> Option<Position> {
        let [units, _, kind] = anchor.0;
        if kind != 1 {
            return None;
        }
        let pos = column_of_units(&self.buf.text(), units as usize);
        Some(self.buf.position_at(pos))
    }
}
