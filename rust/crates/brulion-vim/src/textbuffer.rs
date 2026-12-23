//! A [`Buffer`] over lines of text in memory, with its own undo history (one step per change of
//! Vim). The engine's tests run on it; it is also the reference for what the editors' buffers do
//! with plain text.

use crate::chars::{column_of_units, floor_boundary, indentation_of, units_before};
use crate::{Anchor, Buffer, Mode, Position, Register, SelectionShape};

#[derive(Debug, Clone)]
struct Step {
    before: Vec<String>,
    after: Vec<String>,
    cursor_before: Position,
    ids_before: Vec<u64>,
    ids_after: Vec<u64>,
}

/// Lines of text in memory (see the module's documentation).
#[derive(Debug, Clone)]
pub struct TextBuffer {
    lines: Vec<String>,
    /// Per line: its identity (anchors).
    ids: Vec<u64>,
    next_id: u64,
    view_top: usize,
    cursor: Position,
    anchor: Position,
    shape: SelectionShape,
    mode: Mode,
    indent_unit: String,
    page_lines: usize,
    depth: usize,
    open_before: Vec<String>,
    open_ids: Vec<u64>,
    open_cursor: Position,
    open_changed: bool,
    undo: Vec<Step>,
    redo: Vec<Step>,
    /// :w calls (tests).
    pub saves: usize,
    /// :q calls (tests).
    pub quits: usize,
    pub forced_quit: bool,
    /// Every edit refused.
    pub read_only: bool,
}

impl Default for TextBuffer {
    fn default() -> Self {
        Self::new("")
    }
}

impl TextBuffer {
    pub fn new(text: &str) -> Self {
        let mut b = TextBuffer {
            lines: Vec::new(),
            ids: Vec::new(),
            next_id: 1,
            view_top: 0,
            cursor: Position::default(),
            anchor: Position::default(),
            shape: SelectionShape::None,
            mode: Mode::Normal,
            indent_unit: "\t".into(),
            page_lines: 20,
            depth: 0,
            open_before: Vec::new(),
            open_ids: Vec::new(),
            open_cursor: Position::default(),
            open_changed: false,
            undo: Vec::new(),
            redo: Vec::new(),
            saves: 0,
            quits: 0,
            forced_quit: false,
            read_only: false,
        };
        b.set_text(text);
        b
    }

    /// The lines joined by "\n".
    pub fn text(&self) -> String {
        self.lines.join("\n")
    }

    pub fn set_text(&mut self, text: &str) {
        self.lines = text.split('\n').map(str::to_owned).collect();
        self.ids = (0..self.lines.len()).map(|_| self.fresh_id()).collect();
        self.view_top = 0;
        self.cursor = Position::default();
        self.undo.clear();
        self.redo.clear();
    }

    /// Empties it, and leaves nothing of the text to undo: a change in progress ends without a step
    /// of its own.
    pub fn forget(&mut self) {
        self.set_text("");
        self.depth = 0;
        self.open_before.clear();
        self.open_ids.clear();
        self.open_changed = false;
    }

    fn fresh_id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id - 1
    }

    /// What > and < add or take away per level ("\t" by default).
    pub fn set_indent_unit(&mut self, unit: &str) {
        self.indent_unit = unit.to_owned();
    }

    pub fn set_page_lines(&mut self, lines: usize) {
        self.page_lines = lines;
    }

    /// The first line the view shows (H M L): it shows page_lines() lines from it.
    pub fn set_view_top(&mut self, line: usize) {
        self.view_top = line;
    }

    // What the engine did (tests).
    pub fn mode(&self) -> Mode {
        self.mode
    }

    pub fn selection_shape(&self) -> SelectionShape {
        self.shape
    }

    pub fn selection_anchor(&self) -> Position {
        self.anchor
    }

    pub fn undo_steps(&self) -> usize {
        self.undo.len()
    }

    fn record(&mut self, before: Vec<String>, ids_before: Vec<u64>) {
        if self.depth == 0 {
            self.undo.push(Step {
                before,
                after: self.lines.clone(),
                cursor_before: self.cursor,
                ids_before,
                ids_after: self.ids.clone(),
            });
            self.redo.clear();
        } else {
            self.open_changed = true;
        }
    }

    fn valid(&self, p: Position) -> Position {
        let line = p.line.min(self.lines.len() - 1);
        Position::new(line, floor_boundary(&self.lines[line], p.column))
    }
}

impl Buffer for TextBuffer {
    fn line_count(&self) -> usize {
        self.lines.len()
    }

    fn line(&self, i: usize) -> String {
        self.lines.get(i).cloned().unwrap_or_default()
    }

    fn cursor(&self) -> Position {
        self.cursor
    }

    fn set_cursor(&mut self, p: Position) {
        self.cursor = self.valid(p);
        self.shape = SelectionShape::None;
    }

    fn show_selection(&mut self, anchor: Position, cursor: Position, shape: SelectionShape) {
        self.set_cursor(cursor);
        self.anchor = anchor;
        self.shape = shape;
    }

    fn replace(&mut self, from: Position, to: Position, text: &str) -> bool {
        if self.read_only {
            return false;
        }
        let (from, to) = (self.valid(from), self.valid(to));
        let (from, to) = if to < from { (to, from) } else { (from, to) };
        let before = self.lines.clone();
        let ids_before = self.ids.clone();
        let head = &self.lines[from.line][..from.column];
        let tail = &self.lines[to.line][to.column..];
        let joined = format!("{head}{text}{tail}");
        let inserted: Vec<String> = joined.split('\n').map(str::to_owned).collect();
        let kept = self.ids[from.line];
        self.lines.drain(from.line..=to.line);
        self.ids.drain(from.line..=to.line);
        for (i, l) in inserted.into_iter().enumerate() {
            self.lines.insert(from.line + i, l);
            let id = if i == 0 { kept } else { self.fresh_id() };
            self.ids.insert(from.line + i, id);
        }
        self.record(before, ids_before);
        true
    }

    fn remove_lines(&mut self, first: usize, last: usize) -> bool {
        if self.read_only {
            return false;
        }
        let before = self.lines.clone();
        let ids_before = self.ids.clone();
        let last = last.min(self.lines.len() - 1);
        if first <= last {
            self.lines.drain(first..=last);
            self.ids.drain(first..=last);
        }
        if self.lines.is_empty() {
            self.lines.push(String::new());
            let id = self.fresh_id();
            self.ids.push(id);
        }
        self.record(before, ids_before);
        true
    }

    fn put_lines(&mut self, line: usize, below: bool, reg: &Register) -> Option<usize> {
        if self.read_only {
            return None;
        }
        let before = self.lines.clone();
        let ids_before = self.ids.clone();
        let at = (if below { line + 1 } else { line }).min(self.lines.len());
        for (i, l) in reg.text.split('\n').enumerate() {
            self.lines.insert(at + i, l.to_owned());
            let id = self.fresh_id();
            self.ids.insert(at + i, id);
        }
        self.record(before, ids_before);
        Some(at)
    }

    fn open_line(&mut self, line: usize, below: bool) -> Option<Position> {
        if self.read_only {
            return None;
        }
        let line = line.min(self.lines.len() - 1);
        let indent = indentation_of(&self.lines[line]).to_owned();
        let at = if below { line + 1 } else { line };
        let before = self.lines.clone();
        let ids_before = self.ids.clone();
        let column = indent.len();
        self.lines.insert(at, indent);
        let id = self.fresh_id();
        self.ids.insert(at, id);
        self.record(before, ids_before);
        Some(Position::new(at, column))
    }

    fn shift_lines(&mut self, first: usize, last: usize, levels: i32) -> bool {
        if self.read_only {
            return false;
        }
        let before = self.lines.clone();
        let ids_before = self.ids.clone();
        let width = if self.indent_unit == "\t" {
            8
        } else {
            self.indent_unit.len()
        };
        let unit = self.indent_unit.clone();
        for s in self.lines.iter_mut().take(last + 1).skip(first) {
            if s.is_empty() {
                continue;
            }
            if levels > 0 {
                s.insert_str(0, &unit.repeat(levels as usize));
            } else {
                for _ in 0..-levels {
                    if s.starts_with('\t') {
                        s.remove(0);
                        continue;
                    }
                    let n = s.bytes().take(width).take_while(|&b| b == b' ').count();
                    s.drain(..n);
                }
            }
        }
        self.record(before, ids_before);
        true
    }

    fn begin_change(&mut self) {
        self.depth += 1;
        if self.depth > 1 {
            return;
        }
        self.open_before = self.lines.clone();
        self.open_ids = self.ids.clone();
        self.open_cursor = self.cursor;
        self.open_changed = false;
    }

    fn end_change(&mut self) {
        if self.depth == 0 {
            return;
        }
        self.depth -= 1;
        if self.depth > 0 {
            return;
        }
        if self.open_changed && self.open_before != self.lines {
            self.undo.push(Step {
                before: std::mem::take(&mut self.open_before),
                after: self.lines.clone(),
                cursor_before: self.open_cursor,
                ids_before: std::mem::take(&mut self.open_ids),
                ids_after: self.ids.clone(),
            });
            self.redo.clear();
        }
        self.open_changed = false;
    }

    fn undo(&mut self) -> bool {
        let Some(s) = self.undo.pop() else {
            return false;
        };
        self.lines = s.before.clone();
        self.ids = s.ids_before.clone();
        let cursor = s.cursor_before;
        self.redo.push(s);
        self.set_cursor(cursor);
        true
    }

    fn redo(&mut self) -> bool {
        let Some(s) = self.redo.pop() else {
            return false;
        };
        self.lines = s.after.clone();
        self.ids = s.ids_after.clone();
        // The caret where the change was: its column (taken before it) in UTF-16 units, as the C++
        // TextBuffer keeps it, on the text after it.
        let mut cursor = s.cursor_before;
        if let (Some(before), Some(after)) = (s.before.get(cursor.line), s.after.get(cursor.line)) {
            cursor.column = column_of_units(after, units_before(before, cursor.column));
        }
        self.undo.push(s);
        self.set_cursor(cursor);
        true
    }

    fn mode_changed(&mut self, mode: Mode) {
        self.mode = mode;
    }

    fn save(&mut self) -> bool {
        self.saves += 1;
        true
    }

    fn quit(&mut self, force: bool) {
        self.quits += 1;
        self.forced_quit = force;
    }

    fn page_lines(&self) -> usize {
        self.page_lines
    }

    fn view_lines(&self) -> Option<(usize, usize)> {
        let first = self.view_top.min(self.lines.len() - 1);
        let last = (self.lines.len() - 1).min(first + self.page_lines.max(1) - 1);
        Some((first, last))
    }

    /// Marks follow their lines (a line removed: gone), as the editors' buffers do.
    /// (The column kept in UTF-16 units, as the C++ TextBuffer keeps it: on a line that changed
    /// since, the same characters.)
    fn anchor(&self, p: Position) -> Anchor {
        match self.ids.get(p.line) {
            Some(&id) => Anchor([id, units_before(&self.lines[p.line], p.column) as u64, 1]),
            None => Anchor([p.line as u64, p.column as u64, 0]),
        }
    }

    fn anchor_position(&self, anchor: &Anchor) -> Option<Position> {
        let [id, column, kind] = anchor.0;
        if kind != 1 {
            let line = (id as usize).min(self.lines.len() - 1);
            return Some(Position::new(line, column as usize));
        }
        let line = self.ids.iter().position(|&i| i == id)?;
        Some(Position::new(
            line,
            column_of_units(&self.lines[line], column as usize),
        ))
    }
}
