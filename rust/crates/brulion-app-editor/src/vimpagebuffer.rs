//! [`VimPageBuffer`] — the block editor's page as a [`brulion_vim::Buffer`] (`vimpagebuffer.h`,
//! docs/UI.md "Vim mode"): Vim's lines are the lines of the visible blocks' edit texts, in order (a
//! block with a line break has two; a table is one line of no text; the frontmatter is not there);
//! the caret is the edited block's ([`PageController::editing_row`] /
//! [`PageController::cursor_position`]). Edits map onto PageController's block operations
//! (`controller/vim.rs`):
//!
//! * charwise text within a block is text; across blocks the blocks between go and the two are
//!   joined (J joins blocks); a line break typed or put into a text block makes a new block, into
//!   code, quotes, callouts a line;
//! * whole lines are whole blocks: dd removes the block (a folded one with its children, an open
//!   one's children move up), yy keeps its Markdown, p puts blocks after the block and its
//!   children (P before it), o / O open a new block (Enter at its end / start), > < indent and
//!   outdent like Tab and Shift+Tab — a line of a code block, quote… is a line of its text;
//! * one change of Vim is one undo step ([`PageController::join_undo_steps`]).
//!
//! The visual selection shows in the edited block's text while it stays in one block; once it
//! reaches others the caret's block stays edited and the selection's blocks are drawn as selected
//! (a band; the editor's block selection — with its subtrees and tools — is not made).
//!
//! # Differences
//!
//! * The C++ buffer kept a pointer to its controller; here [`VimPageBuffer`] keeps the buffer's
//!   own state and [`VimPageBuffer::over`] lends it a controller for a call ([`PageBuffer`], the
//!   [`brulion_vim::Buffer`]). What the C++ learnt from the model's and the controller's signals
//!   (the lines to read again) the controller notes for it (`controller::vim::VimState`).
//! * Columns are byte offsets (as the engine's); a mark keeps its column in UTF-16 units as the
//!   C++ kept it (on a line changed since, the same characters).
//! * The callbacks (`onTextSelection`, `onMode`, `onScroll`, `onQuit`) are
//!   [`PageBufferEvent`]s ([`VimPageBuffer::take_events`]); `onView` is the function given to
//!   [`VimPageBuffer::over_with_view`].

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use brulion_vim::chars::{column_of_units, floor_boundary, units_before};
use brulion_vim::{Anchor, Buffer, FoldAction, Mode, Position, Register, ScrollTo, SelectionShape};

use crate::controller::PageController;
use crate::model::Uid;

/// Where a line of the buffer is: its row, its line in the block's edit text, the offset (bytes) of
/// the line's start in that text and its length (row -1: an empty page, or no such line).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Place {
    pub row: isize,
    pub line_in_block: usize,
    pub offset: usize,
    pub length: usize,
    pub opaque: bool,
}

impl Default for Place {
    fn default() -> Self {
        Place {
            row: -1,
            line_in_block: 0,
            offset: 0,
            length: 0,
            opaque: false,
        }
    }
}

/// What the editor shows beyond the controller's state (the C++ buffer's callbacks).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PageBufferEvent {
    /// The visual selection in the edited block's text: row, anchor and caret offsets (the end
    /// they include already counted; row -1: none).
    TextSelection {
        row: isize,
        anchor: isize,
        cursor: isize,
    },
    Mode(Mode),
    /// zt zz zb: `row` to the view's top, middle or bottom.
    Scroll {
        row: isize,
        to: ScrollTo,
    },
    /// :q (`force`: :q!).
    Quit(bool),
}

/// The rows at the view's top and bottom (H M L); `None` when not known.
pub type ViewRows<'a> = &'a dyn Fn() -> Option<(isize, isize)>;

#[derive(Debug, Default)]
struct Lines {
    /// The controller the lines are of (0: none read yet).
    controller: u64,
    lines: Vec<Place>,
    /// Per line: its row's edit text (shared by the lines of a row).
    texts: Vec<Rc<str>>,
    /// Row → its first line.
    first_line: HashMap<isize, usize>,
}

/// Blanks an edit left at the start of a list item's text, which its marker took (replace()).
#[derive(Debug, Clone, Default)]
struct LostLead {
    uid: Uid,
    lead: String,
    /// The text after them.
    tail: String,
}

/// The page's Vim buffer: its own state between calls (see the module's docs).
#[derive(Debug)]
pub struct VimPageBuffer {
    lines: RefCell<Lines>,
    cursor: Position,
    /// A visual selection: the caret is `cursor`.
    selection_shown: bool,
    /// … shown as a block selection.
    showing_blocks: bool,
    selection_row: isize,
    selection_anchor: isize,
    selection_cursor: isize,
    /// The table the caret is on (selected for it).
    table_caret_uid: Uid,
    change_depth: usize,
    change_token: String,
    /// Block ids deleted by Vim on this page (a put keeps them).
    freed_ids: HashSet<String>,
    lost_lead: LostLead,
    page_lines: usize,
    events: Vec<PageBufferEvent>,
}

impl Default for VimPageBuffer {
    fn default() -> Self {
        Self::new()
    }
}

impl VimPageBuffer {
    pub fn new() -> Self {
        VimPageBuffer {
            lines: RefCell::new(Lines::default()),
            cursor: Position::default(),
            selection_shown: false,
            showing_blocks: false,
            selection_row: -1,
            selection_anchor: -1,
            selection_cursor: -1,
            table_caret_uid: 0,
            change_depth: 0,
            change_token: String::new(),
            freed_ids: HashSet::new(),
            lost_lead: LostLead::default(),
            page_lines: 20,
            events: Vec::new(),
        }
    }

    /// The buffer over `page` for the calls of the engine.
    pub fn over<'a>(&'a mut self, page: &'a mut PageController) -> PageBuffer<'a> {
        PageBuffer {
            buf: self,
            page,
            view: None,
        }
    }

    /// The same, with the view's rows for H M L.
    pub fn over_with_view<'a>(
        &'a mut self,
        page: &'a mut PageController,
        view: Option<ViewRows<'a>>,
    ) -> PageBuffer<'a> {
        PageBuffer {
            buf: self,
            page,
            view,
        }
    }

    /// Another controller from now on (`setController()`): its lines are read anew, a change in
    /// progress and the freed ids are forgotten.
    pub fn controller_changed(&mut self) {
        *self.lines.borrow_mut() = Lines::default();
        self.change_depth = 0;
        self.freed_ids.clear();
    }

    pub fn set_page_lines(&mut self, lines: usize) {
        self.page_lines = lines.max(1);
    }

    /// The text selection shown (tests).
    pub fn shown_selection_row(&self) -> isize {
        self.selection_row
    }

    pub fn shown_selection_anchor(&self) -> isize {
        self.selection_anchor
    }

    pub fn shown_selection_cursor(&self) -> isize {
        self.selection_cursor
    }

    pub fn shows_blocks(&self) -> bool {
        self.showing_blocks
    }

    /// The editor's block selection is the caret on a table (set_cursor()), not one to take over.
    pub fn owns_block_selection(&self, page: &PageController) -> bool {
        self.table_caret_uid != 0
            && page.selection_count() == 1
            && page.selected_row()
                == page
                    .blocks()
                    .row_of_uid(self.table_caret_uid)
                    .map_or(-1, |r| r as isize)
    }

    /// The events since the last call, oldest first.
    pub fn take_events(&mut self) -> Vec<PageBufferEvent> {
        std::mem::take(&mut self.events)
    }

    // --- The lines ---------------------------------------------------------------------------------

    /// Reads the lines again where the controller noted changes (`rebuild()`).
    fn rebuild(&self, page: &PageController) {
        let st = &page.vim;
        let mut c = self.lines.borrow_mut();
        if c.controller != page.vim_controller_id() {
            c.controller = page.vim_controller_id();
            st.dirty.set(true);
        }
        if !st.dirty.get() && st.text_to.get() >= 0 {
            let (from, to) = (st.text_from.get(), st.text_to.get());
            st.text_from.set(-1);
            st.text_to.set(-1);
            if Self::refresh_rows(&mut c, page, from, to) {
                return;
            }
            st.dirty.set(true);
        }
        if !st.dirty.get() {
            return;
        }
        st.dirty.set(false);
        st.text_from.set(-1);
        st.text_to.set(-1);
        c.lines.clear();
        c.texts.clear();
        c.first_line.clear();
        for r in page.vim_text_rows() {
            let first = c.lines.len();
            c.first_line.insert(r.row, first);
            if r.opaque {
                c.lines.push(Place {
                    row: r.row,
                    line_in_block: 0,
                    offset: 0,
                    length: 0,
                    opaque: true,
                });
                c.texts.push(Rc::from(""));
                continue;
            }
            let text: Rc<str> = Rc::from(r.text.as_str());
            let mut start = 0;
            for (k, l) in r.text.split('\n').enumerate() {
                c.lines.push(Place {
                    row: r.row,
                    line_in_block: k,
                    offset: start,
                    length: l.len(),
                    opaque: false,
                });
                c.texts.push(text.clone());
                start += l.len() + 1;
            }
        }
        if c.lines.is_empty() {
            c.lines.push(Place::default());
            c.texts.push(Rc::from(""));
        }
    }

    /// `rebuild()` for rows whose text changed and whose lines did not come or go; false when the
    /// lines must all be read again.
    fn refresh_rows(c: &mut Lines, page: &PageController, from: isize, to: isize) -> bool {
        if to - from > 64 {
            return false; // (as costly as reading all)
        }
        for r in from..=to {
            let row = page.vim_text_row(r);
            let Some(&first) = c.first_line.get(&r) else {
                if row.row >= 0 {
                    return false; // a row shown now that was not
                }
                continue;
            };
            if row.row < 0 {
                return false;
            }
            let mut count = 0;
            while first + count < c.lines.len() && c.lines[first + count].row == r {
                count += 1;
            }
            if row.opaque != c.lines[first].opaque || row.text.matches('\n').count() + 1 != count {
                return false;
            }
            if row.opaque {
                continue;
            }
            let text: Rc<str> = Rc::from(row.text.as_str());
            let mut start = 0;
            for (k, l) in row.text.split('\n').enumerate() {
                c.lines[first + k].offset = start;
                c.lines[first + k].length = l.len();
                c.texts[first + k] = text.clone();
                start += l.len() + 1;
            }
        }
        true
    }

    /// Where line `line` is (row -1: no such line, or an empty page).
    pub fn place(&self, page: &PageController, line: usize) -> Place {
        self.rebuild(page);
        self.lines
            .borrow()
            .lines
            .get(line)
            .copied()
            .unwrap_or_default()
    }

    /// The line of `offset` in `row`'s edit text (-1: not a line of the buffer).
    pub fn line_of(&self, page: &PageController, row: isize, offset: usize) -> isize {
        self.rebuild(page);
        let c = self.lines.borrow();
        let Some(&first) = c.first_line.get(&row) else {
            return -1;
        };
        let mut line = first;
        while line + 1 < c.lines.len()
            && c.lines[line + 1].row == row
            && c.lines[line + 1].offset <= offset
        {
            line += 1;
        }
        line as isize
    }

    pub fn line_count(&self, page: &PageController) -> usize {
        self.rebuild(page);
        self.lines.borrow().lines.len()
    }

    /// Line `i`'s text ("" past the end).
    pub fn line(&self, page: &PageController, i: usize) -> String {
        self.rebuild(page);
        let c = self.lines.borrow();
        match c.lines.get(i) {
            Some(l) => c.texts[i][l.offset..l.offset + l.length].to_owned(),
            None => String::new(),
        }
    }

    /// The text of `i`'s row (all its lines).
    fn row_text(&self, i: usize) -> Rc<str> {
        self.lines.borrow().texts[i].clone()
    }

    fn line_at(&self, i: usize) -> Place {
        self.lines.borrow().lines[i]
    }

    fn lines_len(&self) -> usize {
        self.lines.borrow().lines.len()
    }

    fn clamped(&self, page: &PageController, mut p: Position) -> Position {
        self.rebuild(page);
        let c = self.lines.borrow();
        p.line = p.line.min(c.lines.len() - 1);
        let l = c.lines[p.line];
        let text = &c.texts[p.line][l.offset..l.offset + l.length];
        p.column = floor_boundary(text, p.column.min(l.length));
        p
    }

    fn mark_dirty(page: &PageController) {
        page.vim.dirty.set(true);
    }

    fn clear_text_selection(&mut self) {
        if self.selection_row < 0 {
            return;
        }
        self.selection_row = -1;
        self.selection_anchor = -1;
        self.selection_cursor = -1;
        self.events.push(PageBufferEvent::TextSelection {
            row: -1,
            anchor: -1,
            cursor: -1,
        });
    }

    fn clear_band(&mut self, page: &mut PageController) {
        if !self.showing_blocks {
            return;
        }
        self.showing_blocks = false;
        page.vim_show_line_selection(&[]);
    }
}

/// [`VimPageBuffer`] over a controller: the [`brulion_vim::Buffer`] the engine edits.
pub struct PageBuffer<'a> {
    buf: &'a mut VimPageBuffer,
    page: &'a mut PageController,
    view: Option<ViewRows<'a>>,
}

impl std::fmt::Debug for PageBuffer<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PageBuffer")
            .field("buf", &self.buf)
            .finish_non_exhaustive()
    }
}

impl PageBuffer<'_> {
    pub fn place(&self, line: usize) -> Place {
        self.buf.place(self.page, line)
    }

    pub fn line_of(&self, row: isize, offset: usize) -> isize {
        self.buf.line_of(self.page, row, offset)
    }

    pub fn controller(&mut self) -> &mut PageController {
        self.page
    }

    /// An empty page gets a block to edit (insert, put): true when there is one now.
    fn ensure_block(&mut self) -> bool {
        self.buf.rebuild(self.page);
        if self.buf.line_at(0).row >= 0 {
            return true;
        }
        let row = self.page.append_empty_block();
        VimPageBuffer::mark_dirty(self.page);
        row >= 0
    }
}

impl Buffer for PageBuffer<'_> {
    fn line_count(&self) -> usize {
        self.buf.line_count(self.page)
    }

    fn line(&self, i: usize) -> String {
        self.buf.line(self.page, i)
    }

    fn cursor(&self) -> Position {
        let page = &*self.page;
        let buf = &*self.buf;
        buf.rebuild(page);
        let editing = page.editing_row();
        // A visual selection: the caret is Vim's (the text's caret stands after the selected
        // end), unless the user went to another block meanwhile.
        if buf.selection_shown && (buf.showing_blocks || editing == buf.selection_row) {
            return buf.clamped(page, buf.cursor);
        }
        if editing >= 0 {
            let caret = page.cursor_position().max(0);
            let line = buf.line_of(page, editing, caret as usize);
            if line >= 0 {
                let l = buf.line_at(line as usize);
                let column = (caret - l.offset as isize).clamp(0, l.length as isize) as usize;
                return buf.clamped(page, Position::new(line as usize, column));
            }
        }
        let selected = page.selected_row();
        if selected >= 0 {
            let line = buf.line_of(page, selected, 0);
            if line >= 0 {
                let line = line as usize;
                if buf.cursor.line >= line
                    && buf.cursor.line < buf.lines_len()
                    && buf.line_at(buf.cursor.line).row == selected
                {
                    return buf.clamped(page, buf.cursor);
                }
                return Position::new(line, 0);
            }
        }
        buf.clamped(page, buf.cursor)
    }

    fn set_cursor(&mut self, p: Position) {
        let p = self.buf.clamped(self.page, p);
        self.buf.cursor = p;
        self.buf.selection_shown = false;
        self.buf.clear_band(self.page);
        self.buf.clear_text_selection();
        self.buf.rebuild(self.page);
        let l = self.buf.line_at(p.line.min(self.buf.lines_len() - 1));
        if l.row < 0 {
            return;
        }
        if l.opaque {
            // A table: the block is selected (its cells are edited in the table).
            self.page.stop_editing();
            self.page.select_range(l.row, l.row);
            self.buf.table_caret_uid = self.page.blocks().uid_at(l.row as usize);
            return;
        }
        self.buf.table_caret_uid = 0;
        self.page
            .vim_place_caret(l.row, (l.offset + p.column) as isize);
    }

    fn show_selection(&mut self, anchor: Position, cursor: Position, shape: SelectionShape) {
        if shape == SelectionShape::None {
            self.set_cursor(cursor);
            return;
        }
        let anchor = self.buf.clamped(self.page, anchor);
        let cursor = self.buf.clamped(self.page, cursor);
        let a = self.buf.line_at(anchor.line);
        let c = self.buf.line_at(cursor.line);
        self.buf.cursor = cursor;
        self.buf.selection_shown = true;
        if a.row == c.row && !a.opaque && a.row >= 0 {
            // In the edited block's text.
            self.buf.clear_band(self.page);
            let text = self.buf.row_text(cursor.line);
            let (mut from, mut to);
            if shape == SelectionShape::Lines {
                let first = self.buf.line_at(anchor.line.min(cursor.line));
                let last = self.buf.line_at(anchor.line.max(cursor.line));
                from = first.offset;
                to = last.offset + last.length;
                if cursor < anchor {
                    std::mem::swap(&mut from, &mut to);
                }
            } else {
                from = a.offset + anchor.column;
                to = c.offset + cursor.column;
                // Both ends included: the later one's character too.
                if to >= from {
                    to = text.len().min(brulion_vim::next_boundary(&text, to));
                } else {
                    from = text.len().min(brulion_vim::next_boundary(&text, from));
                }
            }
            self.page
                .vim_place_caret(c.row, (c.offset + cursor.column) as isize);
            self.buf.selection_row = c.row;
            self.buf.selection_anchor = from as isize;
            self.buf.selection_cursor = to as isize;
            self.buf.events.push(PageBufferEvent::TextSelection {
                row: c.row,
                anchor: from as isize,
                cursor: to as isize,
            });
            return;
        }
        // Over several blocks: the caret's block stays edited, the blocks of the selection are
        // drawn as selected (a band, not the editor's block selection: no subtrees, no tools).
        self.buf.clear_text_selection();
        if a.row < 0 || c.row < 0 {
            return;
        }
        if c.opaque {
            self.page.stop_editing();
        } else {
            self.page
                .vim_place_caret(c.row, (c.offset + cursor.column.min(c.length)) as isize);
        }
        self.buf.rebuild(self.page);
        let mut rows: Vec<isize> = Vec::new();
        for i in anchor.line.min(cursor.line)..=anchor.line.max(cursor.line) {
            let r = self.buf.line_at(i).row;
            if rows.last() != Some(&r) {
                rows.push(r);
            }
        }
        self.buf.showing_blocks = true;
        self.page.vim_show_line_selection(&rows);
    }

    fn replace(&mut self, from: Position, to: Position, text: &str) -> bool {
        if !self.ensure_block() {
            return false;
        }
        let from = self.buf.clamped(self.page, from);
        let to = self.buf.clamped(self.page, to);
        let a = self.buf.line_at(from.line);
        let b = self.buf.line_at(to.line);
        if a.row < 0 || b.row < 0 {
            return false;
        }
        if from.line != to.line {
            // The block ids a delete takes (a put on this page keeps them: dd p is a move).
            for i in from.line + 1..to.line {
                let l = self.buf.line_at(i);
                if l.line_in_block == 0 {
                    let ids = self.page.vim_rows_block_ids(l.row, l.row);
                    self.buf.freed_ids.extend(ids);
                }
            }
        }
        let uid = self.page.blocks().uid_at(a.row as usize);
        let head_empty = from.column == 0;
        let tail = self.buf.line(self.page, to.line)[to.column..].to_owned();
        let ok = self.page.vim_replace_across(
            a.row,
            (a.offset + from.column) as isize,
            b.row,
            (b.offset + to.column) as isize,
            text,
        );
        if from.line != to.line || text.contains('\n') {
            VimPageBuffer::mark_dirty(self.page); // (within a line the model's own events tell the changed row)
        }
        // A list item's text cannot start with blanks (they belong to its marker): what an edit
        // left there is gone from the text. Inside a change that types next (cw on the first
        // word), the blanks go back after what is typed (end_change()).
        self.buf.lost_lead = LostLead::default();
        if ok
            && self.buf.change_depth > 0
            && a.line_in_block == 0
            && head_empty
            && !text.contains('\n')
        {
            let expected = format!("{text}{tail}");
            let lead = brulion_vim::indentation_of(&expected);
            let row = self
                .page
                .blocks()
                .row_of_uid(uid)
                .map_or(-1, |r| r as isize);
            let now = self.page.vim_edit_text_of(row);
            if !lead.is_empty() && now == expected[lead.len()..] {
                self.buf.lost_lead = LostLead {
                    uid,
                    lead: lead.to_owned(),
                    tail: now,
                };
            }
        }
        ok
    }

    fn remove_lines(&mut self, first: usize, last: usize) -> bool {
        self.buf.rebuild(self.page);
        let n = self.buf.lines_len();
        let first = first.min(n - 1);
        let last = last.clamp(first, n - 1);
        let a = self.buf.line_at(first);
        let b = self.buf.line_at(last);
        if a.row < 0 {
            return true; // an empty page: nothing to remove
        }
        let ids = self.page.vim_rows_block_ids(a.row, b.row);
        self.buf.freed_ids.extend(ids);
        let ok = self.page.vim_remove_lines(
            a.row,
            a.line_in_block as isize,
            b.row,
            b.line_in_block as isize,
        );
        VimPageBuffer::mark_dirty(self.page);
        ok
    }

    fn put_lines(&mut self, line: usize, below: bool, reg: &Register) -> Option<usize> {
        if !self.ensure_block() {
            return None;
        }
        self.buf.rebuild(self.page);
        let line = line.min(self.buf.lines_len() - 1);
        let l = self.buf.line_at(line);
        let uid = self.page.blocks().uid_at(l.row as usize);
        let lines: Vec<String> = reg.text.split('\n').map(str::to_owned).collect();
        let freed = self.buf.freed_ids.clone();
        let row = self.page.vim_put_lines(
            l.row,
            l.line_in_block as isize,
            below,
            &lines,
            &reg.blocks,
            &freed,
        );
        VimPageBuffer::mark_dirty(self.page);
        if row < 0 {
            return None;
        }
        self.buf.rebuild(self.page);
        if self.page.blocks().uid_at(row as usize) == uid {
            // into the block's text
            return Some((self.buf.lines_len() - 1).min(if below { line + 1 } else { line }));
        }
        Some(self.buf.line_of(self.page, row, 0).max(0) as usize)
    }

    fn open_line(&mut self, line: usize, below: bool) -> Option<Position> {
        if !self.ensure_block() {
            return None;
        }
        self.buf.rebuild(self.page);
        let line = line.min(self.buf.lines_len() - 1);
        let l = self.buf.line_at(line);
        let (row, cursor) = self
            .page
            .vim_open_line(l.row, l.line_in_block as isize, below);
        if row < 0 {
            return None;
        }
        VimPageBuffer::mark_dirty(self.page);
        let at = self.buf.line_of(self.page, row, cursor.max(0) as usize);
        if at < 0 {
            return None;
        }
        let p = self.buf.line_at(at as usize);
        let column = (cursor - p.offset as isize).clamp(0, p.length as isize) as usize;
        Some(Position::new(at as usize, column))
    }

    fn shift_lines(&mut self, first: usize, last: usize, levels: i32) -> bool {
        self.buf.rebuild(self.page);
        let n = self.buf.lines_len();
        let a = self.buf.line_at(first.min(n - 1));
        let b = self.buf.line_at(last.min(n - 1));
        if a.row < 0 {
            return false;
        }
        if self.page.read_only() {
            return false;
        }
        // (A block that cannot go deeper is no refusal: Tab does nothing either.)
        self.page.vim_shift_lines(
            a.row,
            a.line_in_block as isize,
            b.row,
            b.line_in_block as isize,
            levels,
        );
        VimPageBuffer::mark_dirty(self.page);
        true
    }

    fn lines_register(&self, first: usize, last: usize) -> Register {
        let lines: Vec<String> = (first..=last).map(|i| self.line(i)).collect();
        let mut r = Register {
            text: lines.join("\n"),
            linewise: true,
            ..Register::default()
        };
        self.buf.rebuild(self.page);
        let n = self.buf.lines_len();
        if last >= n {
            return r;
        }
        let a = self.buf.line_at(first);
        let b = self.buf.line_at(last);
        let last_whole = last + 1 >= n || self.buf.line_at(last + 1).row != b.row;
        if a.row >= 0 && a.line_in_block == 0 && last_whole {
            r.blocks = self.page.vim_rows_markdown(a.row, b.row);
        }
        r
    }

    fn begin_change(&mut self) {
        if self.buf.change_depth == 0 {
            self.buf.change_token = self.page.undo_token();
        }
        self.buf.change_depth += 1;
    }

    fn end_change(&mut self) {
        if self.buf.change_depth == 0 {
            return;
        }
        self.buf.change_depth -= 1;
        if self.buf.change_depth > 0 {
            return;
        }
        let lost = std::mem::take(&mut self.buf.lost_lead);
        if lost.uid != 0 {
            // What was typed where the blanks were: they follow it again ("cwŻółw" in
            // "- Zażółć gęślą").
            let row = self
                .page
                .blocks()
                .row_of_uid(lost.uid)
                .map_or(-1, |r| r as isize);
            let now = self.page.vim_edit_text_of(row);
            if row >= 0 && now.len() > lost.tail.len() && now.ends_with(&lost.tail) {
                let at = now.len() - lost.tail.len();
                if !now[..at].ends_with(' ') && !now[..at].ends_with('\t') {
                    let editing = self.page.editing_row() == row;
                    let caret = self.page.cursor_position();
                    self.page
                        .vim_replace_across(row, at as isize, row, at as isize, &lost.lead);
                    if editing {
                        // (the caret stays after what was typed)
                        self.page.vim_place_caret(row, caret);
                    }
                }
            }
        }
        let token = std::mem::take(&mut self.buf.change_token);
        self.page.join_undo_steps(&token);
    }

    fn undo(&mut self) -> bool {
        if !self.page.can_undo() {
            return false;
        }
        self.buf.selection_shown = false;
        self.buf.clear_band(self.page);
        self.buf.clear_text_selection();
        self.page.undo();
        VimPageBuffer::mark_dirty(self.page);
        true
    }

    fn redo(&mut self) -> bool {
        if !self.page.can_redo() {
            return false;
        }
        self.buf.selection_shown = false;
        self.buf.clear_band(self.page);
        self.buf.clear_text_selection();
        self.page.redo();
        VimPageBuffer::mark_dirty(self.page);
        true
    }

    fn mode_changed(&mut self, mode: Mode) {
        if mode == Mode::Insert || mode == Mode::Replace {
            self.ensure_block();
        }
        if matches!(mode, Mode::Normal | Mode::Insert | Mode::Replace) {
            self.buf.selection_shown = false;
            self.buf.clear_band(self.page);
            self.buf.clear_text_selection();
        }
        self.buf.events.push(PageBufferEvent::Mode(mode));
    }

    fn save(&mut self) -> bool {
        self.page.save()
    }

    fn quit(&mut self, force: bool) {
        self.page.save(); // :q! loses no text either: notes are saved as they are typed
        self.buf.events.push(PageBufferEvent::Quit(force));
    }

    fn page_lines(&self) -> usize {
        self.buf.page_lines
    }

    fn fold(&mut self, line: usize, action: FoldAction) -> bool {
        let p = self.place(line);
        match action {
            FoldAction::OpenAll => self.page.fold_all(false),
            FoldAction::CloseAll => self.page.fold_all(true),
            FoldAction::Toggle => {
                if p.row < 0 {
                    return false;
                }
                self.page.toggle_fold(p.row);
            }
            FoldAction::Open | FoldAction::Close => {
                if p.row < 0 {
                    return false;
                }
                self.page.set_folded(p.row, action == FoldAction::Close);
            }
        }
        VimPageBuffer::mark_dirty(self.page);
        true
    }

    fn scroll(&mut self, line: usize, to: ScrollTo) {
        let p = self.place(line);
        if p.row >= 0 {
            self.buf
                .events
                .push(PageBufferEvent::Scroll { row: p.row, to });
        }
    }

    fn view_lines(&self) -> Option<(usize, usize)> {
        let (top_row, bottom_row) = (self.view?)()?;
        self.buf.rebuild(self.page);
        // The first row of the view that has a line (a hidden one has none), and the last line of
        // the last such row.
        let mut a = -1;
        let mut r = top_row;
        while r <= bottom_row && a < 0 {
            a = self.line_of(r, 0);
            r += 1;
        }
        let mut b = -1;
        let mut r = bottom_row;
        while r >= top_row && b < 0 {
            let l = self.line_of(r, 0);
            r -= 1;
            if l < 0 {
                continue;
            }
            b = l;
            let row = r + 1;
            while (b + 1) < self.buf.lines_len() as isize
                && self.buf.line_at((b + 1) as usize).row == row
            {
                b += 1;
            }
        }
        if a < 0 || b < a {
            return None;
        }
        Some((a as usize, b as usize))
    }

    fn anchor(&self, p: Position) -> Anchor {
        let pl = self.place(p.line);
        if pl.row < 0 {
            return Anchor([0, 0, 0]); // (no block: no place to follow)
        }
        let uid = self.page.blocks().uid_at(pl.row as usize);
        let units = units_before(&self.line(p.line), p.column);
        Anchor([uid, pl.line_in_block as u64, units as u64])
    }

    fn anchor_position(&self, anchor: &Anchor) -> Option<Position> {
        let [uid, line_in_block, units] = anchor.0;
        if uid == 0 {
            return None;
        }
        let row = self.page.blocks().row_of_uid(uid)? as isize;
        let mut line = self.line_of(row, 0);
        if line < 0 {
            return None;
        }
        let n = self.buf.lines_len() as isize;
        let mut k = 0;
        while k < line_in_block && line + 1 < n && self.buf.line_at((line + 1) as usize).row == row
        {
            line += 1;
            k += 1;
        }
        let text = self.line(line as usize);
        Some(Position::new(
            line as usize,
            column_of_units(&text, units as usize),
        ))
    }
}
