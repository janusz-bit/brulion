//! Visual block mode (Ctrl+V or Ctrl+Q): the rectangle between the visual anchor and the caret, in
//! virtual columns — characters from the line's start (a Polish letter, a decomposed one and an
//! emoji are one each, a tab one) — and what the commands do over it, as Vim's: d x y c s C D I A
//! r ~ u U J > < o O, and a put of what a block took.

use crate::chars::{characters_before, chars_of, column_at_characters};
use crate::engine::{Command, Ctx, Range};
use crate::keys::{DELETE, ctrl};
use crate::shared::Change;
use crate::{Message, Mode, Position, Register, SelectionShape};

/// The rectangle of a visual block.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Block {
    /// Lines.
    pub top: usize,
    pub bottom: usize,
    /// Virtual columns: characters from the line's start, included.
    pub left: usize,
    pub right: usize,
    /// $: every line to its end.
    pub to_end: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Handler {
    Remove,
    Yank,
    Insert,
    Replace,
    Case,
    Join,
    Shift,
    Numbers,
    Put,
}

fn handler_of(k: &str) -> Option<Handler> {
    let ctrl_a = ctrl(b'A').to_string();
    let ctrl_x = ctrl(b'X').to_string();
    Some(match k {
        "d" | "x" | "X" | "D" => Handler::Remove,
        "y" | "Y" => Handler::Yank,
        "c" | "s" | "C" | "I" | "A" => Handler::Insert,
        "r" => Handler::Replace,
        "~" | "u" | "U" | "g~" | "gu" | "gU" => Handler::Case,
        "J" | "gJ" => Handler::Join,
        ">" | "<" => Handler::Shift,
        "g\u{1}" | "g\u{18}" => Handler::Numbers,
        "p" | "P" => Handler::Put,
        _ if k == ctrl_a || k == ctrl_x => Handler::Numbers,
        _ if k.len() == 1 && k.starts_with(DELETE) => Handler::Remove,
        _ => return None,
    })
}

fn case_operator(k: &str) -> &'static str {
    match k {
        "~" | "g~" => "g~",
        "u" | "gu" => "gu",
        _ => "gU",
    }
}

fn blanks(n: usize) -> String {
    " ".repeat(n)
}

impl Ctx<'_> {
    pub(crate) fn virtual_column(&self, line: usize, column: usize) -> usize {
        characters_before(&self.line_text(line), column)
    }

    pub(crate) fn column_of_virtual(&self, line: usize, virtual_column: usize) -> usize {
        column_at_characters(&self.line_text(line), virtual_column)
    }

    /// The caret's corner of the block: on a line shorter than the wanted column, its end (past
    /// its last character, where Vim's visual caret stands).
    pub(crate) fn block_corner(&self, cursor: Position) -> Position {
        let at = self.virtual_column(cursor.line, cursor.column);
        let length = self.virtual_column(cursor.line, self.line_length(cursor.line));
        let beyond = self.want.saturating_sub(self.units_at(cursor));
        Position::new(
            cursor.line,
            self.column_of_virtual(cursor.line, length.max(at).min(at + beyond)),
        )
    }

    fn current_block(&self) -> Block {
        let cur = self.block_corner(self.b.cursor());
        let a = self.virtual_column(self.visual_anchor.line, self.visual_anchor.column);
        let c = self.virtual_column(cur.line, cur.column);
        Block {
            top: self.visual_anchor.line.min(cur.line),
            bottom: self.visual_anchor.line.max(cur.line),
            left: a.min(c),
            right: a.max(c),
            to_end: self.want_end,
        }
    }

    /// `[from, to)` of `line` in `block` (both the line's end when the line is shorter).
    fn block_piece(&self, block: &Block, line: usize) -> (usize, usize) {
        let from = self.column_of_virtual(line, block.left);
        let to = if block.to_end {
            self.line_length(line)
        } else {
            self.column_of_virtual(line, block.right + 1)
        };
        (from, to)
    }

    pub(crate) fn visual_shape(&self) -> SelectionShape {
        match self.mode {
            Mode::VisualLine => SelectionShape::Lines,
            Mode::VisualBlock => SelectionShape::Block,
            _ => SelectionShape::Characters,
        }
    }

    /// '< '> and gv's mode: the selection being left.
    pub(crate) fn remember_visual(&mut self, cursor: Position) {
        let (start, end) = (
            self.visual_anchor.min(cursor),
            self.visual_anchor.max(cursor),
        );
        self.e.last_visual_start = Position::new(start.line, self.units_at(start));
        self.e.last_visual_end = Position::new(end.line, self.units_at(end));
        self.e.last_visual_lines = self.mode == Mode::VisualLine;
        self.e.last_visual_block = self.mode == Mode::VisualBlock;
        self.e.has_last_visual = true;
    }

    /// A command of visual block mode; false: not one of its own (visual mode's code goes on).
    pub(crate) fn execute_block(&mut self, cmd: &Command) -> bool {
        let k = if cmd.op.is_empty() {
            cmd.keys.clone()
        } else {
            cmd.op.clone()
        };
        if k == "O" {
            self.block_other_corner();
            return true;
        }
        let Some(handler) = handler_of(&k) else {
            return false;
        };
        let mut block = self.current_block();
        block.to_end = block.to_end || k == "D" || k == "C";
        let cur = self.b.cursor();
        self.remember_visual(cur);
        self.set_mode(Mode::Normal);
        // From the block's start, so that its undo comes back there (Vim's).
        let start = Position::new(block.top, self.column_of_virtual(block.top, block.left));
        // (In UTF-16 units: a shift or a case change can change the bytes before it.)
        let start_units = self.units_at(start);
        let p = self.clamp_normal(start);
        self.b.set_cursor(p);
        let to_start = match handler {
            Handler::Remove => {
                self.delete_block(&block, cmd.reg, false);
                true
            }
            Handler::Yank => {
                self.delete_block(&block, cmd.reg, true);
                true
            }
            Handler::Insert => {
                self.insert_into_block(&block, &k, cmd.count);
                if !self.repeating {
                    // Recorded at Esc with what was typed (finish_insert), so that `.` types it
                    // again.
                    self.e.visual_change = block_change(cmd, &block);
                    self.e.visual_change_pending = true;
                }
                false
            }
            Handler::Replace => {
                self.begin_change();
                for l in (block.top..=block.bottom).rev() {
                    let (from, to) = self.block_piece(&block, l);
                    if to > from {
                        let width = self.virtual_column(l, to) - self.virtual_column(l, from);
                        self.b.replace(
                            Position::new(l, from),
                            Position::new(l, to),
                            &cmd.arg.repeat(width),
                        );
                    }
                }
                self.end_change();
                true
            }
            Handler::Case => {
                let op = case_operator(&k);
                self.begin_change();
                for l in (block.top..=block.bottom).rev() {
                    let (from, to) = self.block_piece(&block, l);
                    let r = Range {
                        from: Position::new(l, from),
                        to: Position::new(l, to),
                        valid: true,
                        ..Range::default()
                    };
                    self.change_case(&r, op);
                }
                self.end_change();
                true
            }
            Handler::Join => {
                self.join((block.bottom - block.top + 1).max(2), k == "J"); // (the caret on the top line)
                false
            }
            Handler::Shift => {
                let r = Range {
                    from: Position::new(block.top, 0),
                    to: Position::new(block.bottom, 0),
                    linewise: true,
                    valid: true,
                    reversed: false,
                };
                self.apply_operator(&k, &r, cmd.reg, cmd.count.max(1), true);
                true // (the caret at the block's start, as Vim's)
            }
            Handler::Numbers => {
                self.block_numbers(&block, cmd, &k);
                true
            }
            Handler::Put => self.block_put(&block, cmd),
        };
        if to_start {
            let p = self.clamp_normal(Position::new(
                block.top,
                self.column_of_want(block.top, start_units),
            ));
            self.move_to(p, false);
            if k != "y" && k != "Y" && !self.repeating {
                self.s.last_change = block_change(cmd, &block);
            }
        }
        true
    }

    fn block_other_corner(&mut self) {
        // The other corner on the same line: the columns change places.
        let cur = self.b.cursor();
        let a = self.virtual_column(self.visual_anchor.line, self.visual_anchor.column);
        let c = self.virtual_column(cur.line, cur.column);
        self.e.visual_anchor.column = self.column_of_virtual(self.visual_anchor.line, c);
        let to = Position::new(cur.line, self.column_of_virtual(cur.line, a));
        self.move_to(to, false);
    }

    fn block_numbers(&mut self, block: &Block, cmd: &Command, k: &str) {
        // Each line's first number among the block's own characters (Vim's: in "10" a block over
        // the 1 counts 1); g Ctrl+A: each one more than the one above.
        let delta = if k.ends_with(ctrl(b'A')) { 1 } else { -1 } * cmd.count.max(1) as i64;
        let progressive = k.chars().count() == 2;
        let mut step = delta;
        let mut any = false;
        self.begin_change();
        for l in block.top..=block.bottom {
            let (from, to) = self.block_piece(block, l);
            if to > from
                && self
                    .add_to_number_on_line(l, from, to, step, true)
                    .is_some()
            {
                any = true;
                if progressive {
                    step = step.wrapping_add(delta);
                }
            }
        }
        self.end_change();
        self.e.failed = self.failed || !any;
    }

    fn block_put(&mut self, block: &Block, cmd: &Command) -> bool {
        // The block goes (into the unnamed register, as Vim's) and the register comes in its
        // place: a block's pieces as a block, lines below it, a text in each of its lines.
        let put = self.s.get(cmd.reg);
        if put.is_empty() {
            self.msg_arg(Message::RegisterEmpty, &cmd.reg.unwrap_or('"').to_string());
            self.e.failed = true;
            return false;
        }
        self.begin_change();
        let lines = self.block_text_lines(block);
        self.delete_block(block, None, false);
        if put.linewise {
            self.b.put_lines(block.bottom, true, &put);
        } else if put.blockwise || put.text.contains('\n') {
            let pieces = Register {
                blockwise: true,
                ..put.clone()
            }; // (the caret at the block's start)
            self.put_block(&pieces, cmd.count, false);
        } else {
            self.put_in_lines(&lines, block.left, &put.text.repeat(cmd.count.max(1)));
        }
        self.end_change();
        if put.linewise {
            let p = self.first_non_blank((block.bottom + 1).min(self.last_line()));
            self.move_to(p, false);
        }
        !put.linewise
    }

    /// The lines the block has text in.
    fn block_text_lines(&self, block: &Block) -> Vec<usize> {
        (block.top..=block.bottom)
            .filter(|&l| {
                let (from, to) = self.block_piece(block, l);
                to > from
            })
            .collect()
    }

    /// `text` into each of `lines` at the virtual `column`.
    fn put_in_lines(&mut self, lines: &[usize], column: usize, text: &str) {
        for &l in lines.iter().rev() {
            let at = Position::new(l, self.column_of_virtual(l, column));
            self.b.replace(at, at, text);
        }
    }

    fn delete_block(&mut self, block: &Block, reg: Option<char>, yank_only: bool) {
        let pieces: Vec<String> = (block.top..=block.bottom)
            .map(|l| {
                let (from, to) = self.block_piece(block, l);
                self.line_text(l).get(from..to).unwrap_or("").to_owned()
            })
            .collect();
        let r = Register {
            text: pieces.join("\n"),
            blockwise: true,
            ..Register::default()
        };
        if yank_only {
            self.s.yanked(reg, &r);
            return;
        }
        self.s.deleted(reg, &r);
        let own = !self.change_open; // (inside p's or c's change: part of that one step)
        self.begin_change();
        for l in (block.top..=block.bottom).rev() {
            let (from, to) = self.block_piece(block, l);
            if to > from
                && !self
                    .b
                    .replace(Position::new(l, from), Position::new(l, to), "")
            {
                self.msg(Message::ReadOnly);
                break;
            }
        }
        if own {
            self.end_change();
        }
    }

    fn block_insert_lines(&self, block: &Block, append: bool, change: bool) -> Vec<usize> {
        // A: all; c: those the block had text of; I: those reaching into the block (Vim's: short
        // lines are left).
        (block.top + 1..=block.bottom)
            .filter(|&l| {
                let (from, to) = self.block_piece(block, l);
                append
                    || if change {
                        to > from
                    } else {
                        self.virtual_column(l, self.line_length(l)) > block.left
                    }
            })
            .collect()
    }

    /// Where I / A / c start typing on the block's first line (A past its end: blanks up to
    /// there).
    fn block_insert_start(&mut self, block: &Block, append: bool, column: usize) -> Position {
        let line = block.top;
        if append && block.to_end {
            return Position::new(line, self.line_length(line));
        }
        let length = self.virtual_column(line, self.line_length(line));
        if append && length < column {
            // A's column past the line's end: blanks up to it.
            let end = Position::new(line, self.line_length(line));
            self.b.replace(end, end, &blanks(column - length));
            return Position::new(line, self.line_length(line));
        }
        Position::new(line, self.column_of_virtual(line, column))
    }

    fn insert_into_block(&mut self, block: &Block, how: &str, count: usize) {
        let append = how == "A";
        let change = how != "I" && !append;
        self.e.block_insert = Default::default();
        self.e.block_insert.lines = self.block_insert_lines(block, append, change);
        let column = if append && !block.to_end {
            block.right + 1
        } else {
            block.left
        };
        // What is taken, the blanks of A and what is typed: one step (ended at Esc), whose undo
        // comes back where the typing starts (Vim's).
        let at = if append && block.to_end {
            self.line_length(block.top)
        } else {
            self.column_of_virtual(block.top, column)
        };
        self.b.set_cursor(Position::new(block.top, at));
        self.begin_change();
        if change {
            self.delete_block(block, None, false);
        }
        self.e.block_insert.active = true;
        self.e.block_insert.column = column;
        self.e.block_insert.to_end = append && block.to_end;
        if !change {
            let caret = Position::new(block.top, self.column_of_virtual(block.top, block.left));
            self.e.block_insert.caret = Some(Position::new(block.top, self.units_at(caret)));
        }
        let start = self.block_insert_start(block, append, column);
        self.enter_insert(start, "i");
        self.e.insert_count = count.max(1);
        self.e.insert_records = false;
    }

    pub(crate) fn finish_block_insert(&mut self, start: Position, end: Position) {
        if start.line != end.line || start >= end {
            // A line break: the first line only; nothing typed: nothing more — the caret as any
            // Esc leaves it (Vim's).
            self.e.block_insert.caret = None;
            return;
        }
        let text = self
            .line_text(start.line)
            .get(start.column..end.column)
            .unwrap_or("")
            .to_owned();
        let lines = self.block_insert.lines.clone();
        let (to_end, column) = (self.block_insert.to_end, self.block_insert.column);
        for &l in lines.iter().rev() {
            let length = self.virtual_column(l, self.line_length(l));
            let at = Position::new(
                l,
                if to_end {
                    self.line_length(l)
                } else {
                    self.column_of_virtual(l, column)
                },
            );
            // (A past a short line's end: blanks up to its column)
            let pad = if to_end {
                0
            } else {
                column.saturating_sub(length)
            };
            self.b.replace(at, at, &format!("{}{text}", blanks(pad)));
        }
    }

    pub(crate) fn put_block(&mut self, reg: &Register, count: usize, after: bool) {
        let pieces: Vec<&str> = reg.text.split('\n').collect();
        let cur = self.b.cursor();
        let empty = self.line_text(cur.line).is_empty();
        let column = self.virtual_column(cur.line, cur.column) + usize::from(after && !empty);
        let width = pieces.iter().map(|p| chars_of(p)).max().unwrap_or(0);
        let n = count.max(1);
        for (i, piece) in pieces.iter().enumerate() {
            let l = cur.line + i;
            if l > self.last_line() {
                let last = self.last_line();
                let end = Position::new(last, self.line_length(last));
                self.b.replace(end, end, "\n");
            }
            let length = self.virtual_column(l, self.line_length(l));
            let mut text = piece.repeat(n);
            if length > column {
                // text after it: as wide as the block
                text.push_str(&blanks((width - chars_of(piece)) * n));
            } else {
                text = format!("{}{text}", blanks(column - length));
            }
            let at = Position::new(l, self.column_of_virtual(l, column));
            self.b.replace(at, at, &text);
        }
        let p = self.clamp_normal(Position::new(
            cur.line,
            self.column_of_virtual(cur.line, column),
        ));
        self.move_to(p, false);
    }
}

/// What `.` needs of a block's command: its keys and the block's size.
fn block_change(cmd: &Command, block: &Block) -> Change {
    Change {
        keys: cmd.all.clone(),
        count: cmd.count,
        reg: cmd.reg,
        visual: true,
        visual_block: true,
        visual_line_span: block.bottom - block.top,
        visual_column_span: if block.to_end {
            None
        } else {
            Some(block.right - block.left)
        },
        ..Change::default()
    }
}
