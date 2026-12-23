//! The Vim engine: keys → commands → motions and edits of the buffer.

use std::collections::{HashMap, VecDeque};
use std::ops::{Deref, DerefMut};

use crate::chars::{
    char_at, char_class, column_of_units, floor_boundary, indentation_of, is_blank_line, is_mark,
    next_boundary, next_char_start, previous_boundary, toggled, units_before, units_of,
};
use crate::keys::{
    BACKSPACE, DELETE, DOWN, END, ENTER, ESC, HOME, INSERT, Key, LEFT, PAGE_DOWN, PAGE_UP, RIGHT,
    UP, ctrl, is_special, key, modifier,
};
use crate::shared::Change;
use crate::{
    Anchor, Buffer, FoldAction, Message, Mode, Position, Register, ScrollTo, SelectionShape, Shared,
};

pub(crate) const MAX_COUNT: usize = 99999;
const JUMP_LIST_SIZE: usize = 100;

/// A charwise `[from, to)` or a linewise `from.line..=to.line` piece of the buffer.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Range {
    pub from: Position,
    pub to: Position,
    pub linewise: bool,
    pub valid: bool,
    /// A visual selection grown backward: the caret at `from`.
    pub reversed: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum MotionKind {
    #[default]
    Exclusive,
    Inclusive,
    Linewise,
}

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Motion {
    pub to: Position,
    pub kind: MotionKind,
    pub valid: bool,
    /// Sets the `` mark.
    pub jump: bool,
    /// j k: keep the wanted column.
    pub keep_want: bool,
    /// $: the wanted column is the end of every line.
    pub want_end: bool,
}

/// A parsed command (see `parse()`).
#[derive(Debug, Clone, Default)]
pub(crate) struct Command {
    pub reg: Option<char>,
    /// Both counts multiplied; 0 none.
    pub count: usize,
    /// "d" "c" "y" ">" "<" "g~" "gu" "gU", "" none.
    pub op: String,
    /// dd, cc, yy, >>, <<, g~~, guu, gUU
    pub doubled: bool,
    /// Motion, text object or action ("w", "iw", "x", "f").
    pub keys: String,
    /// f t F T r m ` ' : the character typed after it.
    pub arg: String,
    /// Every key without the register and counts (the dot repeat's).
    pub all: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Parse {
    Incomplete,
    Invalid,
    Done,
}

/// The block's I / A / c being typed (visual block mode).
#[derive(Debug, Clone, Default)]
pub(crate) struct BlockInsert {
    pub active: bool,
    /// The lines the text typed on the block's first line goes to.
    pub lines: Vec<usize>,
    /// At this virtual column.
    pub column: usize,
    /// $A: at each line's end.
    pub to_end: bool,
    /// Where Esc leaves the caret (I, A: the block's start), its column in UTF-16 units.
    pub caret: Option<Position>,
}

/// The Vim state machine for one buffer.
#[derive(Debug)]
pub struct Engine {
    pub(crate) mode: Mode,
    /// Keys (tokens) of the command being typed.
    pub(crate) pending: String,
    /// The column j / k keep, in UTF-16 units of its line (as the C++ engine keeps it).
    pub(crate) want: usize,
    /// Where the caret was when `want` was taken.
    pub(crate) want_at: Option<Position>,
    /// After $: the end of every line.
    pub(crate) want_end: bool,
    pub(crate) visual_anchor: Position,
    /// '< and '> (their columns in UTF-16 units, as the C++ engine keeps them: on a line that
    /// changed since, the same characters).
    pub(crate) last_visual_start: Position,
    pub(crate) last_visual_end: Position,
    pub(crate) last_visual_lines: bool,
    pub(crate) last_visual_block: bool,
    pub(crate) has_last_visual: bool,
    // The insert in progress.
    pub(crate) insert_start: Position,
    /// The insert's start column in UTF-16 units, as the C++ engine keeps it: a Backspace over
    /// the text before it changes its bytes, not its place in units.
    pub(crate) insert_start_units: usize,
    pub(crate) insert_count: usize,
    /// The change it belongs to is recorded at Esc.
    pub(crate) insert_records: bool,
    pub(crate) insert_command: Command,
    pub(crate) change_open: bool,
    pub(crate) repeating: bool,
    // Macros.
    pub(crate) recording: Option<char>,
    pub(crate) recorded: Vec<Key>,
    pub(crate) playing: bool,
    pub(crate) queue: VecDeque<Key>,
    pub(crate) key_budget: i64,
    /// The last key's command failed (a motion that did not move…).
    pub(crate) failed: bool,
    pub(crate) in_global: bool,
    /// How deep :normal and @: run inside each other (bounded: Vim's E192).
    pub(crate) depth: usize,
    /// Where the indent o, O or cc gave a line ends: when nothing is typed after it, Esc takes it
    /// away again (Vim's autoindent).
    pub(crate) auto_indent: Option<Position>,
    /// Replace mode: the characters typed over (Backspace).
    pub(crate) replaced: Vec<String>,
    pub(crate) block_insert: BlockInsert,
    /// A visual c: its change, recorded at Esc.
    pub(crate) visual_change: Change,
    pub(crate) visual_change_pending: bool,
    // The command line.
    /// ':' '/' '?' or none.
    pub(crate) cmd_type: Option<char>,
    pub(crate) cmd_text: String,
    /// An operator waiting for a search (d/foo).
    pub(crate) cmd_pending: Command,
    pub(crate) cmd_operator: bool,
    pub(crate) cmd_from_visual: bool,
    pub(crate) history_index: Option<usize>,
    // Marks.
    pub(crate) marks: HashMap<char, Anchor>,
    /// The jump list's places (anchors), oldest first.
    pub(crate) jumps: Vec<Anchor>,
    /// Where Ctrl+O / Ctrl+I stand in it (its size: past the newest).
    pub(crate) jump_index: isize,
    pub(crate) message: Message,
    pub(crate) message_arg: String,
    pub(crate) message_count: usize,
    pub(crate) message_count2: usize,
}

impl Default for Engine {
    fn default() -> Self {
        Self::new()
    }
}

/// The engine at work on a buffer: what every command reads and changes.
pub(crate) struct Ctx<'a> {
    pub e: &'a mut Engine,
    pub b: &'a mut dyn Buffer,
    pub s: &'a mut Shared,
}

impl Deref for Ctx<'_> {
    type Target = Engine;
    fn deref(&self) -> &Engine {
        self.e
    }
}

impl DerefMut for Ctx<'_> {
    fn deref_mut(&mut self) -> &mut Engine {
        self.e
    }
}

/// The only character of `s` (`None` when it has none or more).
pub(crate) fn one(s: &str) -> Option<char> {
    let mut it = s.chars();
    match (it.next(), it.next()) {
        (Some(c), None) => Some(c),
        _ => None,
    }
}

/// `s[from..to]`, clamped to `s` and to character boundaries.
pub(crate) fn mid(s: &str, from: usize, to: usize) -> &str {
    let a = floor_boundary(s, from.min(s.len()));
    let b = floor_boundary(s, to.min(s.len()));
    if b <= a { "" } else { &s[a..b] }
}

fn is_text_object_key(c: char) -> bool {
    "wWpsbB()[]{}<>\"'`".contains(c)
}

/// Where text ends that starts at `at`: on the same line, or on the line its last break starts.
/// The C++'s `len - 1` of line `s` (its last UTF-16 unit) as a byte column: the last character's
/// start, or a byte inside it when it is outside the BMP (the C++ column stands on the pair's
/// second unit there) — clamp_normal() then walks back over the whole character and the ZWJ
/// sequence it ends, as the C++ clampNormal() does (j onto "👨‍👩‍👧" lands on its start, not on 👧).
pub(crate) fn last_unit_column(s: &str) -> usize {
    let last = floor_boundary(s, s.len().saturating_sub(1));
    match s[last..].chars().next() {
        Some(c) if c.len_utf16() == 2 => last + 1,
        _ => last,
    }
}

pub(crate) fn end_of_text(at: Position, text: &str) -> Position {
    match text.rfind('\n') {
        None => Position::new(at.line, at.column + text.len()),
        Some(nl) => Position::new(at.line + text.matches('\n').count(), text.len() - nl - 1),
    }
}

impl Engine {
    pub fn new() -> Self {
        Self {
            mode: Mode::Normal,
            pending: String::new(),
            want: 0,
            want_at: None,
            want_end: false,
            visual_anchor: Position::default(),
            last_visual_start: Position::default(),
            last_visual_end: Position::default(),
            last_visual_lines: false,
            last_visual_block: false,
            has_last_visual: false,
            insert_start: Position::default(),
            insert_start_units: 0,
            insert_count: 1,
            insert_records: false,
            insert_command: Command::default(),
            change_open: false,
            repeating: false,
            recording: None,
            recorded: Vec::new(),
            playing: false,
            queue: VecDeque::new(),
            depth: 0,
            auto_indent: None,
            key_budget: 0,
            failed: false,
            in_global: false,
            replaced: Vec::new(),
            block_insert: BlockInsert::default(),
            visual_change: Change::default(),
            visual_change_pending: false,
            cmd_type: None,
            cmd_text: String::new(),
            cmd_pending: Command::default(),
            cmd_operator: false,
            cmd_from_visual: false,
            history_index: None,
            marks: HashMap::new(),
            jumps: Vec::new(),
            jump_index: 0,
            message: Message::None,
            message_arg: String::new(),
            message_count: 0,
            message_count2: 0,
        }
    }

    pub(crate) fn ctx<'a>(&'a mut self, b: &'a mut dyn Buffer, s: &'a mut Shared) -> Ctx<'a> {
        Ctx { e: self, b, s }
    }

    /// The editor's key: true when the engine took it (the editor must not act on it). In insert
    /// mode only Esc / Ctrl+[ are taken; in the other modes every key that types a character, the
    /// special keys Vim has (Esc, Enter, Backspace, Delete, the arrows, Home, End) and the Ctrl
    /// keys of [`Engine::owns_control`]; other keys with Ctrl, Alt or Meta are left to the editor's
    /// shortcuts.
    pub fn feed(&mut self, buffer: &mut dyn Buffer, shared: &mut Shared, key: &Key) -> bool {
        self.ctx(buffer, shared).feed(key)
    }

    /// Another buffer is edited from now on (the block editor ↔ source mode): back to normal
    /// mode, the marks and the jump list of the old one forgotten. `old` is the buffer edited so
    /// far (an insert in progress ends its change there).
    pub fn buffer_changed(&mut self, old: &mut dyn Buffer) {
        self.reset(old);
        self.forget_places();
    }

    fn forget_places(&mut self) {
        self.marks.clear();
        self.jumps.clear();
        self.jump_index = 0;
        self.has_last_visual = false;
    }

    /// The text edited so far is to leave no trace: what the engine keeps of it (the characters
    /// Replace mode wrote over, the macro being recorded, the last message) and its places in it go.
    /// The mode stays, as the next text may be typed in already, but for a visual one, whose
    /// selection goes with the text.
    pub fn forget_text(&mut self, buffer: &mut dyn Buffer) {
        if self.mode.is_visual() {
            self.reset(buffer);
        }
        self.replaced.clear();
        self.recording = None;
        self.recorded.clear();
        self.clear_message();
        self.forget_places();
    }

    /// Back to normal mode with nothing pending (a page changed under it, the editor lost the
    /// keys): an insert in progress ends (its change too).
    pub fn reset(&mut self, buffer: &mut dyn Buffer) {
        self.pending.clear();
        self.cmd_type = None;
        self.cmd_text.clear();
        self.cmd_operator = false;
        self.cmd_from_visual = false;
        if self.change_open {
            buffer.end_change();
        }
        self.change_open = false;
        self.replaced.clear();
        if self.mode != Mode::Normal {
            self.mode = Mode::Normal;
            buffer.mode_changed(Mode::Normal);
        }
    }

    /// Insert mode where the caret is, without a command (the user clicked into the text to type
    /// while the setting was just switched on…).
    pub fn start_insert(&mut self, buffer: &mut dyn Buffer, shared: &mut Shared) {
        self.ctx(buffer, shared).start_insert();
    }

    /// A selection made elsewhere (the mouse, Shift+arrows, a block selection): visual mode over
    /// it (`lines`: visual line mode).
    pub fn adopt_selection(
        &mut self,
        buffer: &mut dyn Buffer,
        shared: &mut Shared,
        anchor: Position,
        cursor: Position,
        lines: bool,
    ) {
        self.ctx(buffer, shared)
            .adopt_selection(anchor, cursor, lines);
    }

    /// Stop recording (the setting went off): what was recorded so far is kept.
    pub fn stop_recording(&mut self, shared: &mut Shared) {
        if let Some(r) = self.recording.take() {
            shared.recorded(r, &self.recorded);
            self.recorded.clear();
        }
    }

    /// Whether Ctrl + `letter` (A–Z, '[') is Vim's now — the editor's and the window's shortcuts
    /// give way to it: in the command modes Ctrl+R (redo), Ctrl+D / Ctrl+U, Ctrl+[ (Esc), Ctrl+A /
    /// Ctrl+X (not in replace mode), in normal mode Ctrl+O / Ctrl+I (the jump list), Ctrl+V /
    /// Ctrl+Q (block visual mode), in the command line also Ctrl+W and Ctrl+H; none in insert
    /// mode.
    pub fn owns_control(&self, letter: char) -> bool {
        if self.mode == Mode::Insert {
            return false;
        }
        if "RDU[".contains(letter) {
            return true;
        }
        if "AX".contains(letter) {
            return self.mode != Mode::Replace;
        }
        if "OI".contains(letter) {
            return self.mode == Mode::Normal && self.cmd_type.is_none();
        }
        if "VQ".contains(letter) {
            return self.mode != Mode::Replace && self.cmd_type.is_none();
        }
        "WH".contains(letter) && self.cmd_type.is_some()
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// The keys of a command being typed ("2d", "\"a", "f") — Vim's showcmd.
    pub fn pending(&self) -> String {
        let mut out = String::new();
        for c in self.pending.chars() {
            if (c as u32) < 0x20 {
                out.push('^');
                out.push(char::from(c as u8 + 0x40));
            } else if !is_special(c) {
                out.push(c);
            }
        }
        out
    }

    /// The command line being typed (":s/a/b", "/żółw"), "" when none.
    pub fn command_line(&self) -> String {
        match self.cmd_type {
            Some(t) => format!("{t}{}", self.cmd_text),
            None => String::new(),
        }
    }

    pub fn command_line_active(&self) -> bool {
        self.cmd_type.is_some()
    }

    pub fn message(&self) -> Message {
        self.message
    }

    pub fn message_arg(&self) -> &str {
        &self.message_arg
    }

    pub fn message_count(&self) -> usize {
        self.message_count
    }

    pub fn message_count2(&self) -> usize {
        self.message_count2
    }

    pub fn clear_message(&mut self) {
        self.message = Message::None;
        self.message_arg.clear();
        self.message_count = 0;
        self.message_count2 = 0;
    }

    /// The register a macro is being recorded into (q), `None` when none.
    pub fn recording_register(&self) -> Option<char> {
        self.recording
    }

    /// The visual selection's anchor (visual modes).
    pub fn visual_anchor(&self) -> Position {
        self.visual_anchor
    }

    pub(crate) fn set_message(&mut self, m: Message, arg: &str, count: usize, count2: usize) {
        self.message = m;
        self.message_arg = arg.to_owned();
        self.message_count = count;
        self.message_count2 = count2;
    }
}

impl Ctx<'_> {
    // --- State -----------------------------------------------------------------------------------

    pub(crate) fn msg(&mut self, m: Message) {
        self.e.set_message(m, "", 0, 0);
    }

    pub(crate) fn msg_arg(&mut self, m: Message, arg: &str) {
        self.e.set_message(m, arg, 0, 0);
    }

    pub(crate) fn set_mode(&mut self, m: Mode) {
        if self.mode == m {
            return;
        }
        self.mode = m;
        self.b.mode_changed(m);
    }

    pub(crate) fn begin_change(&mut self) {
        if self.change_open {
            return;
        }
        self.change_open = true;
        self.b.begin_change();
    }

    pub(crate) fn end_change(&mut self) {
        if !self.change_open {
            return;
        }
        self.change_open = false;
        self.b.end_change();
    }

    // --- Helpers ---------------------------------------------------------------------------------

    pub(crate) fn line_length(&self, line: usize) -> usize {
        self.b.line(line).len()
    }

    pub(crate) fn line_text(&self, line: usize) -> String {
        self.b.line(line)
    }

    pub(crate) fn last_line(&self) -> usize {
        self.b.line_count().saturating_sub(1)
    }

    pub(crate) fn clamp_normal(&self, mut p: Position) -> Position {
        p.line = p.line.min(self.last_line());
        let s = self.line_text(p.line);
        if s.is_empty() {
            return Position::new(p.line, 0);
        }
        p.column = p.column.min(s.len());
        if p.column >= s.len() {
            p.column = previous_boundary(&s, s.len());
        } else if p.column > 0
            && (!s.is_char_boundary(p.column) || char_at(&s, p.column).is_some_and(is_mark))
        {
            p.column = previous_boundary(&s, p.column + 1);
        }
        p
    }

    pub(crate) fn first_non_blank(&self, line: usize) -> Position {
        let s = self.line_text(line);
        let mut i = indentation_of(&s).len();
        if i >= s.len() && i > 0 {
            i = previous_boundary(&s, s.len());
        }
        Position::new(line, i)
    }

    pub(crate) fn text_of(&self, from: Position, to: Position) -> String {
        if to <= from {
            return String::new();
        }
        if from.line == to.line {
            return mid(&self.line_text(from.line), from.column, to.column).to_owned();
        }
        let first = self.line_text(from.line);
        let mut out = mid(&first, from.column, first.len()).to_owned();
        for l in from.line + 1..to.line {
            out.push('\n');
            out.push_str(&self.line_text(l));
        }
        out.push('\n');
        out.push_str(mid(&self.line_text(to.line), 0, to.column));
        out
    }

    /// The next character on the line (stays at the end).
    pub(crate) fn next_char(&self, p: Position) -> Position {
        let s = self.line_text(p.line);
        let n = next_boundary(&s, p.column);
        if n >= s.len() {
            p
        } else {
            Position::new(p.line, n)
        }
    }

    pub(crate) fn prev_char(&self, p: Position) -> Position {
        Position::new(p.line, previous_boundary(&self.line_text(p.line), p.column))
    }

    /// After the character at p (an inclusive end).
    pub(crate) fn after_char(&self, p: Position) -> Position {
        Position::new(p.line, next_boundary(&self.line_text(p.line), p.column))
    }

    /// The UTF-16 units before `p` on its line (a wanted column).
    pub(crate) fn units_at(&self, p: Position) -> usize {
        units_before(&self.line_text(p.line), p.column)
    }

    /// The byte column of line `line` at `units` UTF-16 units (a wanted column).
    /// A UTF-16 column inside a surrogate pair gives a byte inside that character (not a
    /// boundary), as the C++ engine's column stands inside the pair: clamp_normal() then moves
    /// back over the whole character and the ZWJ sequence it ends, as the C++ clampNormal() does.
    pub(crate) fn column_of_want(&self, line: usize, units: usize) -> usize {
        let s = self.line_text(line);
        let start = column_of_units(&s, units);
        if start < s.len() && units_before(&s, start) < units {
            start + 1
        } else {
            start
        }
    }

    pub(crate) fn move_to(&mut self, p: Position, keep_want: bool) {
        let c = if self.mode.is_visual() || self.mode == Mode::Normal {
            self.clamp_normal(p)
        } else {
            p
        };
        if !keep_want {
            self.e.want = self.units_at(c);
            self.e.want_end = false;
        }
        // (A block's corner on a short line is past its end: there the buffer's caret stands.)
        let at = if self.mode == Mode::VisualBlock {
            self.block_corner(c)
        } else {
            c
        };
        self.e.want_at = Some(at);
        if self.mode.is_visual() {
            let (anchor, shape) = (self.visual_anchor, self.visual_shape());
            self.b.show_selection(anchor, at, shape);
        } else {
            self.b.set_cursor(c);
        }
    }

    pub(crate) fn sync_want(&mut self, cur: Position) {
        // The caret moved by something else (a click, the editor's keys, an edit): its column is
        // the one to keep.
        if Some(cur) != self.want_at {
            self.e.want = self.units_at(cur);
            self.e.want_end = false;
        }
    }

    pub(crate) fn set_mark(&mut self, name: char, p: Position) {
        let a = self.b.anchor(p);
        self.e.marks.insert(name, a);
    }

    pub(crate) fn mark_position(&self, name: char) -> Option<Position> {
        let mut name = if name == '\'' { '`' } else { name };
        name = name.to_ascii_lowercase();
        if name == '<' || name == '>' {
            if !self.has_last_visual {
                return None;
            }
            let mut p = if name == '<' {
                self.last_visual_start
            } else {
                self.last_visual_end
            };
            p.column = self.column_of_want(p.line.min(self.last_line()), p.column);
            if self.last_visual_lines {
                p.column = if name == '<' {
                    0
                } else {
                    let s = self.line_text(p.line.min(self.last_line()));
                    floor_boundary(&s, s.len().saturating_sub(1))
                };
            }
            p.line = p.line.min(self.last_line());
            return Some(p);
        }
        let a = self.marks.get(&name)?;
        self.b.anchor_position(a)
    }

    /// A jump leaves `from`: the `` mark and the jump list (one place a line, its newest; at most
    /// JUMP_LIST_SIZE), as Vim's setpcmark().
    pub(crate) fn record_jump(&mut self, from: Position) {
        self.set_mark('`', from);
        let b = &*self.b;
        self.e
            .jumps
            .retain(|a| b.anchor_position(a).map(|p| p.line) != Some(from.line));
        let a = self.b.anchor(from);
        self.e.jumps.push(a);
        if self.jumps.len() > JUMP_LIST_SIZE {
            self.e.jumps.remove(0);
        }
        self.e.jump_index = self.jumps.len() as isize;
    }

    /// Drops the jump list's places whose line went; whether the place jump_index stood on did.
    fn drop_gone_jumps(&mut self) -> bool {
        let mut hole = false;
        let mut i = self.jumps.len();
        while i > 0 {
            i -= 1;
            if self.b.anchor_position(&self.jumps[i]).is_none() {
                self.e.jumps.remove(i);
                hole = hole || i as isize == self.jump_index;
                if (i as isize) < self.jump_index {
                    self.e.jump_index -= 1;
                }
            }
        }
        hole
    }

    /// Ctrl+O (count < 0) / Ctrl+I (count > 0): the place `count` older / newer in the jump list;
    /// false when there is none (Ctrl+O from the newest place records the caret's first).
    pub(crate) fn jump_in_list(&mut self, count: isize) -> bool {
        // Places whose line went (a deleted block) are no more. Vim moves them to the line after;
        // so when the place Ctrl+O / Ctrl+I stands on went, Ctrl+I's next is the one after it,
        // which jump_index points to now (a hole: one less to go).
        if self.drop_gone_jumps() && count > 0 {
            self.e.jump_index -= 1;
        }
        let len = self.jumps.len() as isize;
        if self.jump_index + count < 0 || self.jump_index + count >= len {
            return false;
        }
        if self.jump_index == len {
            let cur = self.b.cursor();
            self.record_jump(cur);
            self.e.jump_index -= 1; // (the place just recorded)
            if self.jump_index + count < 0 {
                return false;
            }
        }
        self.e.jump_index += count;
        let a = self.jumps[self.jump_index as usize];
        let p = self.b.anchor_position(&a).unwrap_or_default();
        let p = self.clamp_normal(p);
        self.move_to(p, false);
        true
    }

    // --- Keys ------------------------------------------------------------------------------------

    fn token_of(&self, k: &Key) -> Option<char> {
        let mods = k.modifiers & !(modifier::KEYPAD | modifier::GROUP_SWITCH);
        let ctrl_down = mods & modifier::CONTROL != 0;
        let alt = mods & modifier::ALT != 0;
        let meta = mods & modifier::META != 0;
        let shift = mods & modifier::SHIFT != 0;
        let plain = |t: char| if mods != 0 { None } else { Some(t) };
        match k.key {
            key::ESCAPE => {
                return if ctrl_down || alt || meta {
                    None
                } else {
                    Some(ESC)
                };
            }
            key::RETURN | key::ENTER => {
                return if ctrl_down || alt || meta || shift {
                    None
                } else {
                    Some(ENTER)
                };
            }
            key::BACKSPACE => return plain(BACKSPACE),
            key::DELETE => return plain(DELETE),
            key::LEFT => return plain(LEFT),
            key::RIGHT => return plain(RIGHT),
            key::UP => return plain(UP),
            key::DOWN => return plain(DOWN),
            key::HOME => return plain(HOME),
            key::END => return plain(END),
            key::PAGE_UP => return plain(PAGE_UP),
            key::PAGE_DOWN => return plain(PAGE_DOWN),
            key::INSERT => return plain(INSERT),
            key::TAB | key::BACKTAB => return None, // the editor's (indenting blocks)
            _ => {}
        }
        if meta {
            return None;
        }
        if ctrl_down && !alt {
            if k.key == key::BRACKET_LEFT {
                return Some(ESC);
            }
            if (key::A..=key::Z).contains(&k.key) && !shift {
                return Some(ctrl(b'A' + (k.key - key::A) as u8));
            }
            return None;
        }
        if alt && !ctrl_down {
            return None; // Alt+key: the editor's (Alt+↑, Alt+Enter, menus)
        }
        // A typed character (Ctrl+Alt: Windows' AltGr typing ą ę ó…).
        // (A typed character the special keys' tokens use is no command: it is not an arrow.)
        match k.text.chars().next() {
            Some(c) if c as u32 >= 0x20 && c as u32 != 0x7F && !is_special(c) => Some(c),
            _ => None,
        }
    }

    pub(crate) fn feed(&mut self, k: &Key) -> bool {
        // A modifier pressed alone (Shift for a capital, AltGr for ą) or a dead key is no key of
        // its own: what is pending stays.
        match k.key {
            key::SHIFT
            | key::CONTROL
            | key::ALT
            | key::ALT_GR
            | key::META
            | key::SUPER_L
            | key::SUPER_R
            | key::HYPER_L
            | key::HYPER_R
            | key::CAPS_LOCK
            | key::NUM_LOCK
            | key::SCROLL_LOCK
            | key::MODE_SWITCH => return false,
            _ => {
                if (key::DEAD_GRAVE..=key::DEAD_LONGSOLIDUSOVERLAY).contains(&k.key)
                    && k.text.is_empty()
                {
                    return false;
                }
            }
        }
        self.e.clear_message();
        // A macro being recorded keeps the keys typed (not those a macro plays); the q that ends
        // it is taken off again.
        if self.recording.is_some() && !self.playing {
            self.e.recorded.push(k.clone());
        }
        let t = self.token_of(k);
        if self.mode == Mode::Insert {
            return self.feed_insert(t);
        }
        let Some(t) = t else {
            self.e.pending.clear();
            return false;
        };
        if self.cmd_type.is_some() {
            return self.feed_command_line(t);
        }
        // Of Ctrl+letter only Vim's keys of owns_control() (Esc, Enter, Backspace are tokens of
        // their own keys too).
        if (t as u32) < 0x20
            && t != ESC
            && t != ENTER
            && t != BACKSPACE
            && !self.owns_control(char::from(t as u8 + 0x40))
        {
            self.e.pending.clear();
            return false;
        }
        if self.mode == Mode::Replace {
            return self.feed_replace(t);
        }
        self.feed_token(t)
    }

    fn feed_insert(&mut self, t: Option<char>) -> bool {
        if t != Some(ESC) {
            self.e.auto_indent = None;
            return false;
        }
        self.finish_insert();
        true
    }

    fn feed_replace(&mut self, t: char) -> bool {
        if t == ESC {
            self.finish_insert();
            return true;
        }
        let cur = self.b.cursor();
        if t == BACKSPACE || t == LEFT {
            if cur.column <= self.insert_start.column && cur.line == self.insert_start.line {
                return true;
            }
            let back = self.prev_char(cur);
            if t == BACKSPACE
                && let Some(original) = self.e.replaced.pop()
            {
                let after = self.after_char(back);
                self.b.replace(back, after, &original);
            }
            self.b.set_cursor(back);
            return true;
        }
        if t == ENTER {
            self.b.replace(cur, cur, "\n");
            self.e.replaced.clear();
            return true;
        }
        if (t as u32) < 0x20 || is_special(t) {
            return true;
        }
        let s = self.line_text(cur.line);
        let end = if cur.column < s.len() {
            self.after_char(cur)
        } else {
            cur
        };
        let old = self.text_of(cur, end);
        self.e.replaced.push(old);
        let typed = t.to_string();
        if self.b.replace(cur, end, &typed) {
            // The caret after what was typed, counted in UTF-16 units on the line as it is now as
            // the C++ counts it (a block editor may have changed the text before it: a list item
            // drops the blank typed at its start); inside a character, after it.
            let units = units_before(&s, cur.column) + units_of(&typed);
            let now = self.line_text(cur.line);
            let mut column = column_of_units(&now, units);
            if column < now.len() && units_before(&now, column) < units {
                column = next_char_start(&now, column);
            }
            self.b.set_cursor(Position::new(cur.line, column));
        }
        true
    }

    pub(crate) fn is_motion_key(keys: &str) -> bool {
        const MOTIONS: &[&str] = &[
            "h", "l", "j", "k", "w", "W", "b", "B", "e", "E", "ge", "gE", "0", "^", "$", "g_",
            "g0", "g$", "gj", "gk", "gg", "G", "{", "}", "%", "|", "f", "F", "t", "T", ";", ",",
            "n", "N", "*", "#", "g*", "g#", "`", "'", "+", "-", "_", " ", "H", "M", "L", "(", ")",
        ];
        if MOTIONS.contains(&keys) {
            return true;
        }
        match one(keys) {
            Some(
                ENTER | BACKSPACE | LEFT | RIGHT | UP | DOWN | HOME | END | PAGE_UP | PAGE_DOWN,
            ) => true,
            Some(c) => c == ctrl(b'D') || c == ctrl(b'U') || c == ctrl(b'H'),
            None => false,
        }
    }

    fn parse_motion(keys: &[char], i: &mut usize, cmd: &mut Command, objects: bool) -> Parse {
        if *i >= keys.len() {
            return Parse::Incomplete;
        }
        let c = keys[*i];
        if objects && (c == 'i' || c == 'a') {
            if *i + 1 >= keys.len() {
                return Parse::Incomplete;
            }
            if !is_text_object_key(keys[*i + 1]) {
                return Parse::Invalid;
            }
            cmd.keys = keys[*i..*i + 2].iter().collect();
            *i += 2;
            return Parse::Done;
        }
        if matches!(c, 'f' | 'F' | 't' | 'T' | '`' | '\'') {
            if *i + 1 >= keys.len() {
                return Parse::Incomplete;
            }
            let arg = keys[*i + 1];
            if arg == ESC || is_special(arg) {
                return Parse::Invalid;
            }
            cmd.keys = c.to_string();
            cmd.arg = arg.to_string();
            *i += 2;
            return Parse::Done;
        }
        if c == 'g' {
            if *i + 1 >= keys.len() {
                return Parse::Incomplete;
            }
            let two: String = keys[*i..*i + 2].iter().collect();
            if Self::is_motion_key(&two) {
                cmd.keys = two;
                *i += 2;
                return Parse::Done;
            }
            return Parse::Invalid;
        }
        if c == '/' || c == '?' {
            cmd.keys = c.to_string();
            *i += 1;
            return Parse::Done;
        }
        let single = c.to_string();
        if Self::is_motion_key(&single) {
            cmd.keys = single;
            *i += 1;
            return Parse::Done;
        }
        Parse::Invalid
    }

    pub(crate) fn parse(&self, keys: &str, cmd: &mut Command) -> Parse {
        let keys: Vec<char> = keys.chars().collect();
        let collect = |a: usize, b: usize| -> String { keys[a..b].iter().collect() };
        let mut i = 0;
        let visual = self.mode.is_visual();
        let mut count1 = 0usize;
        let mut counted = false;
        for _round in 0..2 {
            if i < keys.len() && keys[i] == '"' {
                if i + 1 >= keys.len() {
                    return Parse::Incomplete;
                }
                if !Shared::is_register(keys[i + 1]) {
                    return Parse::Invalid;
                }
                cmd.reg = Some(keys[i + 1]);
                i += 2;
            }
            if i < keys.len() && keys[i].is_ascii_digit() && keys[i] != '0' && !counted {
                while i < keys.len() && keys[i].is_ascii_digit() {
                    count1 = MAX_COUNT.min(count1 * 10 + (keys[i] as usize - '0' as usize));
                    i += 1;
                }
                counted = true;
            }
        }
        if i >= keys.len() {
            return Parse::Incomplete;
        }
        let start = i;
        let c = keys[i];

        // Operators.
        let mut op = String::new();
        if "dcy<>".contains(c) {
            op = c.to_string();
            i += 1;
        } else if c == 'g' {
            if i + 1 >= keys.len() {
                return Parse::Incomplete;
            }
            if "~uU".contains(keys[i + 1]) {
                op = collect(i, i + 2);
                i += 2;
            }
        }
        if !op.is_empty() {
            cmd.op = op.clone();
            if visual {
                cmd.count = count1;
                cmd.all = collect(start, i);
                return if i == keys.len() {
                    Parse::Done
                } else {
                    Parse::Invalid
                };
            }
            let mut count2 = 0usize;
            let mut counted2 = false;
            while i < keys.len() && keys[i].is_ascii_digit() && !(keys[i] == '0' && !counted2) {
                count2 = MAX_COUNT.min(count2 * 10 + (keys[i] as usize - '0' as usize));
                counted2 = true;
                i += 1;
            }
            if i >= keys.len() {
                return Parse::Incomplete;
            }
            cmd.count = if counted || counted2 {
                MAX_COUNT.min(count1.max(1) * count2.max(1))
            } else {
                0
            };
            let rest = collect(i, keys.len());
            let last = op.chars().last().map(String::from).unwrap_or_default();
            let op_len = op.chars().count();
            if rest == last || (op_len == 2 && rest == op) {
                cmd.doubled = true;
                cmd.all = collect(start, keys.len());
                return Parse::Done;
            }
            if op_len == 2 && rest == "g" {
                return Parse::Incomplete;
            }
            let p = Self::parse_motion(&keys, &mut i, cmd, true);
            if p != Parse::Done {
                return p;
            }
            cmd.all = collect(start, i);
            return if i == keys.len() {
                Parse::Done
            } else {
                Parse::Invalid
            };
        }
        cmd.count = if counted { count1 } else { 0 };

        // Text objects in visual mode.
        if visual && (c == 'i' || c == 'a') {
            if i + 1 >= keys.len() {
                return Parse::Incomplete;
            }
            if !is_text_object_key(keys[i + 1]) {
                return Parse::Invalid;
            }
            cmd.keys = collect(i, i + 2);
            cmd.all = cmd.keys.clone();
            return if i + 2 == keys.len() {
                Parse::Done
            } else {
                Parse::Invalid
            };
        }

        // Commands with a character after them.
        if c == 'r' || c == 'm' {
            if i + 1 >= keys.len() {
                return Parse::Incomplete;
            }
            let arg = keys[i + 1];
            if arg == ESC {
                return Parse::Invalid;
            }
            if c == 'm' && !(arg.is_ascii_alphabetic() || arg == '`' || arg == '\'') {
                return Parse::Invalid;
            }
            if c == 'r' && (arg as u32) < 0x20 && arg != ENTER {
                return Parse::Invalid;
            }
            cmd.keys = c.to_string();
            cmd.arg = arg.to_string();
            cmd.all = collect(start, start + 2);
            return if i + 2 == keys.len() {
                Parse::Done
            } else {
                Parse::Invalid
            };
        }
        if c == 'q' || c == '@' {
            if visual {
                return Parse::Invalid;
            }
            if i + 1 >= keys.len() {
                return Parse::Incomplete;
            }
            let arg = keys[i + 1];
            let ok = arg.is_ascii_alphanumeric()
                || (c == '@' && (arg == '@' || arg == ':' || arg == '"'));
            if !ok {
                return Parse::Invalid;
            }
            cmd.keys = c.to_string();
            cmd.arg = arg.to_string();
            cmd.all = collect(start, start + 2);
            return if i + 2 == keys.len() {
                Parse::Done
            } else {
                Parse::Invalid
            };
        }
        if c == 'g' || c == 'Z' || c == 'z' {
            if i + 1 >= keys.len() {
                return Parse::Incomplete;
            }
            let two = collect(i, i + 2);
            const ACTIONS: &[&str] = &[
                "g\u{1}", "g\u{18}", "gJ", "gp", "gP", "gi", "gv", "ZZ", "ZQ", "zz", "zt", "zb",
                "za", "zo", "zc", "zR", "zM", "zA", "zO", "zC", "z.", "z-",
            ];
            if ACTIONS.contains(&two.as_str()) && i + 2 == keys.len() {
                cmd.keys = two.clone();
                cmd.all = two;
                return Parse::Done;
            }
        }
        // Motions.
        if c != 'i' && c != 'a' {
            let mut m = cmd.clone();
            let mut j = i;
            let p = Self::parse_motion(&keys, &mut j, &mut m, false);
            if p == Parse::Incomplete {
                return p;
            }
            if p == Parse::Done {
                if j != keys.len() {
                    return Parse::Invalid;
                }
                *cmd = m;
                cmd.all = collect(start, keys.len());
                return Parse::Done;
            }
        }
        // Commands of one key.
        // (\x0f \t: Ctrl+O, Ctrl+I; \x16 \x11: Ctrl+V, Ctrl+Q)
        const NORMAL_ONE: &str = "iaIAoOxXsSR~JpPu.DCYvV:&\u{f}\t\u{16}\u{11}";
        const VISUAL_ONE: &str = "xXsSR~JpPuUDCYvVoO:rIA\u{16}\u{11}";
        let ones = if visual { VISUAL_ONE } else { NORMAL_ONE };
        if ones.contains(c)
            || c == ctrl(b'R')
            || c == ctrl(b'A')
            || c == ctrl(b'X')
            || c == DELETE
            || c == INSERT
        {
            cmd.keys = c.to_string();
            cmd.all = c.to_string();
            return if i + 1 == keys.len() {
                Parse::Done
            } else {
                Parse::Invalid
            };
        }
        Parse::Invalid
    }

    fn feed_token(&mut self, t: char) -> bool {
        let visual = self.mode.is_visual();
        if t == ESC {
            if !self.pending.is_empty() {
                self.e.pending.clear();
                return true;
            }
            if visual {
                let cur = self.b.cursor();
                self.remember_visual(cur);
                self.set_mode(Mode::Normal);
                let c = self.clamp_normal(cur);
                self.b.set_cursor(c);
            }
            return true;
        }
        if self.recording.is_some()
            && !self.playing
            && self.pending.is_empty()
            && !visual
            && t == 'q'
        {
            self.finish_recording();
            return true;
        }
        self.e.pending.push(t);
        let mut cmd = Command::default();
        let pending = self.pending.clone();
        match self.parse(&pending, &mut cmd) {
            Parse::Incomplete => return true,
            Parse::Invalid => {
                self.e.pending.clear();
                return true;
            }
            Parse::Done => {}
        }
        self.e.pending.clear();
        if visual {
            self.execute_visual(&cmd, false);
        } else {
            self.execute(&cmd, false);
        }
        true
    }

    // --- Normal mode -----------------------------------------------------------------------------

    pub(crate) fn range_of(&self, m: &Motion, start: Position, forced: bool) -> Range {
        let mut r = Range::default();
        if m.kind == MotionKind::Linewise {
            r.from = Position::new(start.line.min(m.to.line), 0);
            r.to = Position::new(start.line.max(m.to.line), 0);
            r.linewise = true;
            r.valid = true;
            return r;
        }
        let mut a = start;
        let mut b = m.to;
        if b < a {
            std::mem::swap(&mut a, &mut b);
        }
        if m.kind == MotionKind::Inclusive {
            b = self.after_char(b);
        } else if !forced && b.column == 0 && b.line > a.line {
            // :h exclusive-linewise — an exclusive motion that ends at a line's start ends at the
            // previous line's end instead, and is linewise when it started in the indentation.
            let s = self.line_text(a.line);
            if a.column <= self.first_non_blank(a.line).column
                && !s.is_empty()
                && indentation_of(&s).len() >= a.column
            {
                r.from = Position::new(a.line, 0);
                r.to = Position::new(b.line - 1, 0);
                r.linewise = true;
                r.valid = true;
                return r;
            }
            b = Position::new(b.line - 1, self.line_length(b.line - 1));
        }
        r.from = a;
        r.to = b;
        r.valid = true;
        r
    }

    pub(crate) fn range_register(&self, range: &Range) -> Register {
        if range.linewise {
            return self.b.lines_register(range.from.line, range.to.line);
        }
        Register {
            text: self.text_of(range.from, range.to),
            ..Register::default()
        }
    }

    pub(crate) fn yank_range(&mut self, range: &Range, reg: Option<char>, is_delete: bool) {
        let r = self.range_register(range);
        if is_delete {
            self.s.deleted(reg, &r);
        } else {
            self.s.yanked(reg, &r);
        }
    }

    pub(crate) fn delete_range(&mut self, range: &Range) {
        if range.linewise {
            if !self.b.remove_lines(range.from.line, range.to.line) {
                self.msg(Message::ReadOnly);
            }
        } else if range.from != range.to && !self.b.replace(range.from, range.to, "") {
            self.msg(Message::ReadOnly);
        }
    }

    pub(crate) fn change_case(&mut self, range: &Range, op: &str) {
        let first = range.from.line;
        let last = range.to.line;
        for l in (first..=last).rev() {
            let s = self.line_text(l);
            let mut from = 0;
            let mut to = s.len();
            if !range.linewise {
                if l == range.from.line {
                    from = range.from.column;
                }
                if l == range.to.line {
                    to = to.min(range.to.column);
                }
            }
            if to <= from {
                continue;
            }
            let part = mid(&s, from, to);
            let changed = match op {
                "gu" => part.to_lowercase(),
                "gU" => part.to_uppercase(),
                _ => toggled(part),
            };
            if changed != part {
                self.b
                    .replace(Position::new(l, from), Position::new(l, to), &changed);
            }
        }
    }

    pub(crate) fn apply_operator(
        &mut self,
        op: &str,
        range: &Range,
        reg: Option<char>,
        count: usize,
        visual: bool,
    ) {
        let cur = self.b.cursor();
        // (In UTF-16 units: a case change can change the bytes of the characters before it.)
        let cur_units = self.units_at(cur);
        match op {
            "y" => {
                self.yank_range(range, reg, false);
                let p = if range.linewise {
                    let column = if range.from.line == cur.line {
                        cur.column
                    } else {
                        self.column_of_want(range.from.line, self.want)
                    };
                    self.clamp_normal(Position::new(range.from.line, column))
                } else {
                    self.clamp_normal(range.from)
                };
                self.b.set_cursor(p);
            }
            "d" => {
                self.begin_change();
                self.yank_range(range, reg, true);
                self.delete_range(range);
                self.end_change();
                let p = if range.linewise {
                    self.first_non_blank(range.from.line.min(self.last_line()))
                } else {
                    self.clamp_normal(range.from)
                };
                self.move_to(p, false);
            }
            "c" => {
                self.begin_change();
                self.yank_range(range, reg, true);
                let mut at = range.from;
                if range.linewise {
                    let indent = indentation_of(&self.line_text(range.from.line)).to_owned();
                    if range.to.line > range.from.line {
                        self.b.remove_lines(range.from.line + 1, range.to.line);
                    }
                    let len = self.line_length(range.from.line);
                    self.b.replace(
                        Position::new(range.from.line, 0),
                        Position::new(range.from.line, len),
                        &indent,
                    );
                    at = Position::new(range.from.line, indent.len());
                } else if range.from != range.to && !self.b.replace(range.from, range.to, "") {
                    self.msg(Message::ReadOnly);
                    self.end_change();
                    return;
                }
                self.enter_insert(at, "c");
                if range.linewise && at.column > 0 {
                    self.e.auto_indent = Some(at);
                }
            }
            ">" | "<" => {
                self.begin_change();
                let levels = if visual { count.max(1) as i32 } else { 1 };
                if !self.b.shift_lines(
                    range.from.line,
                    range.to.line,
                    if op == ">" { levels } else { -levels },
                ) {
                    self.msg(Message::ReadOnly);
                }
                self.end_change();
                let p = self.first_non_blank(range.from.line.min(self.last_line()));
                self.move_to(p, false);
            }
            "g~" | "gu" | "gU" => {
                self.begin_change();
                self.change_case(range, op);
                self.end_change();
                let p = if range.linewise {
                    self.clamp_normal(Position::new(
                        range.from.line,
                        // (the caret's column on another line: in UTF-16 units, as the C++ engine
                        // carries it)
                        if visual {
                            0
                        } else {
                            self.column_of_want(range.from.line, cur_units)
                        },
                    ))
                } else {
                    self.clamp_normal(range.from)
                };
                self.move_to(p, false);
            }
            _ => {}
        }
    }

    pub(crate) fn enter_insert(&mut self, at: Position, how: &str) {
        self.begin_change();
        self.e.insert_start = at;
        self.e.insert_start_units = self.units_at(at);
        self.e.auto_indent = None;
        self.b.set_cursor(at);
        self.e.replaced.clear();
        self.set_mode(if how == "R" {
            Mode::Replace
        } else {
            Mode::Insert
        });
    }

    pub(crate) fn start_insert(&mut self) {
        if self.mode == Mode::Insert {
            return;
        }
        self.e.pending.clear();
        self.e.insert_command = Command {
            keys: "i".into(),
            all: "i".into(),
            ..Command::default()
        };
        self.e.insert_count = 1;
        self.e.insert_records = true;
        let cur = self.b.cursor();
        self.enter_insert(cur, "i");
    }

    pub(crate) fn adopt_selection(&mut self, anchor: Position, cursor: Position, lines: bool) {
        if self.mode == Mode::Insert || self.mode == Mode::Replace {
            self.finish_insert();
        }
        self.e.pending.clear();
        self.e.cmd_type = None;
        self.e.cmd_text.clear();
        self.e.visual_anchor = anchor;
        self.set_mode(if lines {
            Mode::VisualLine
        } else {
            Mode::Visual
        });
        self.e.want = self.units_at(cursor);
        self.e.want_end = false;
        self.e.want_at = Some(cursor);
        self.b.show_selection(
            anchor,
            cursor,
            if lines {
                SelectionShape::Lines
            } else {
                SelectionShape::Characters
            },
        );
    }

    /// The end of `width` UTF-16 units of line `line` from `from` (the line's end when shorter):
    /// what a replace mode's repeated text types over.
    fn replaced_end(&self, from: Position, text: &str) -> Position {
        let s = self.line_text(from.line);
        let units = units_before(&s, from.column) + units_of(text);
        let mut end = column_of_units(&s, units);
        // (The C++ replaces as many UTF-16 units: ending inside a pair, it takes the pair's first
        // unit and the text is left without the character — the whole of it goes here.)
        if end < s.len() && units_before(&s, end) < units {
            end = next_char_start(&s, end);
        }
        Position::new(from.line, end.max(from.column))
    }

    pub(crate) fn finish_insert(&mut self) {
        let replace_mode = self.mode == Mode::Replace;
        // An indent nothing was typed after goes again (Vim's autoindent).
        if let Some(at) = self.e.auto_indent.take()
            && self.b.cursor() == at
            && self.line_length(at.line) == at.column
            && is_blank_line(&self.line_text(at.line))
        {
            let line = Position::new(at.line, 0);
            if self.b.replace(line, at, "") {
                self.b.set_cursor(line);
                self.e.insert_start = line;
                self.e.insert_start_units = 0;
            }
        }
        let mut end = self.b.cursor();
        let line = self.insert_start.line;
        let start = Position::new(
            line,
            column_of_units(&self.line_text(line), self.insert_start_units),
        );
        let inserted = if end > start {
            self.text_of(start, end)
        } else {
            String::new()
        };
        let lines = self.insert_command.keys == "o" || self.insert_command.keys == "O";
        if self.insert_count > 1 && lines && self.insert_records {
            // 3o: as many new lines, each with the text (one edit: a count is no loop of edits).
            let copies = self.insert_count - 1;
            let at = Position::new(end.line, self.line_length(end.line));
            let text = format!("\n{inserted}").repeat(copies);
            self.b.replace(at, at, &text);
            end = end_of_text(at, &text);
            self.b.set_cursor(end);
        } else if self.insert_count > 1 && !inserted.is_empty() {
            if replace_mode && inserted.contains('\n') {
                // (Replace mode replaces on each line the text reaches: copy by copy.)
                for _ in 1..self.insert_count {
                    let to = self.replaced_end(end, &inserted);
                    self.b.replace(end, to, &inserted);
                    end = end_of_text(end, &inserted);
                }
            } else {
                let text = inserted.repeat(self.insert_count - 1);
                if replace_mode {
                    let to = self.replaced_end(end, &text);
                    self.b.replace(end, to, &text);
                } else {
                    self.b.replace(end, end, &text);
                }
                // Where the text ended (it may have line breaks).
                end = end_of_text(end, &text);
            }
            self.b.set_cursor(end);
        }
        if self.block_insert.active {
            let cur = self.b.cursor();
            self.finish_block_insert(start, cur);
        }
        self.e.insert_count = 1;
        if !self.repeating {
            self.s.last_inserted = inserted.clone();
            if self.visual_change_pending {
                let mut ch = self.visual_change.clone();
                ch.inserted = inserted;
                ch.inserts_text = true;
                self.s.last_change = ch;
            } else if self.insert_records {
                self.s.last_change = Change {
                    keys: self.insert_command.all.clone(),
                    count: self.insert_command.count,
                    reg: self.insert_command.reg,
                    inserted,
                    inserts_text: true,
                    ..Change::default()
                };
            }
        }
        self.set_mark('^', end);
        self.set_mark('.', end);
        self.e.insert_records = false;
        self.e.visual_change_pending = false;
        self.e.replaced.clear();
        self.end_change();
        self.set_mode(Mode::Normal);
        // Esc puts the caret on the last character typed.
        let mut c = self.b.cursor();
        if c.column > 0 {
            c = self.prev_char(c);
        }
        // (The block's caret was kept in UTF-16 units.)
        let caret = self
            .block_insert
            .caret
            .map(|p| Position::new(p.line, column_of_units(&self.line_text(p.line), p.column)));
        let p = self.clamp_normal(caret.unwrap_or(c));
        self.b.set_cursor(p);
        self.e.block_insert = BlockInsert::default();
        let cur = self.b.cursor();
        self.e.want = self.units_at(cur);
        self.e.want_end = false;
    }

    pub(crate) fn put(&mut self, reg: Option<char>, count: usize, after: bool, cursor_after: bool) {
        let r = self.s.get(reg);
        if r.is_empty() {
            self.msg_arg(Message::RegisterEmpty, &reg.unwrap_or('"').to_string());
            return;
        }
        if r.blockwise {
            self.begin_change();
            self.put_block(&r, count, after);
            self.end_change();
            return;
        }
        let n = count.max(1);
        let cur = self.b.cursor();
        self.begin_change();
        if r.linewise {
            let mut rr = r.clone();
            rr.text = vec![r.text.as_str(); n].join("\n");
            rr.blocks = if r.blocks.is_empty() {
                String::new()
            } else {
                vec![r.blocks.as_str(); n].join("\n")
            };
            let before = self.b.line_count();
            let first = self.b.put_lines(cur.line, after, &rr);
            self.end_change();
            let Some(first) = first else {
                self.msg(Message::ReadOnly);
                return;
            };
            let added = self.b.line_count().saturating_sub(before).max(1);
            let p = if cursor_after {
                Position::new((first + added).min(self.last_line()), 0)
            } else {
                self.first_non_blank(first)
            };
            self.move_to(p, false);
            return;
        }
        let text = r.text.repeat(n);
        let s = self.line_text(cur.line);
        let at = if after && !s.is_empty() {
            self.after_char(cur)
        } else {
            cur
        };
        if !self.b.replace(at, at, &text) {
            self.end_change();
            self.msg(Message::ReadOnly);
            return;
        }
        self.end_change();
        let end = end_of_text(at, &text);
        let multiline = text.contains('\n');
        if cursor_after {
            self.b.set_cursor(end);
            self.e.want = self.units_at(end);
            if self.mode == Mode::Normal {
                let len = self.line_length(end.line);
                self.b
                    .set_cursor(Position::new(end.line, end.column.min(len)));
            }
            return;
        }
        let p = if multiline {
            self.clamp_normal(at)
        } else {
            self.clamp_normal(self.prev_char(end))
        };
        self.move_to(p, false);
    }

    pub(crate) fn join(&mut self, count: usize, spaces: bool) {
        let cur = self.b.cursor();
        let joins = count.saturating_sub(1).max(1);
        if cur.line >= self.last_line() {
            return;
        }
        self.begin_change();
        let mut at = cur;
        let mut k = 0;
        while k < joins && cur.line < self.last_line() {
            let s = self.line_text(cur.line);
            let next = self.line_text(cur.line + 1);
            // The indentation of `next` J takes away (none for gJ).
            let lead = if spaces {
                indentation_of(&next).len()
            } else {
                0
            };
            let rest = &next[lead..];
            // What J puts between the lines: a space, none after a blank or before `)` or with
            // nothing to join (Vim's); none for gJ.
            let space = spaces
                && !rest.is_empty()
                && !s.is_empty()
                && !s.ends_with(' ')
                && !s.ends_with('\t')
                && !rest.starts_with(')');
            let end = s.len();
            if !self.b.replace(
                Position::new(cur.line, end),
                Position::new(cur.line + 1, lead),
                if space { " " } else { "" },
            ) {
                self.msg(Message::ReadOnly);
                break;
            }
            // Vim's: on the space put in, or where the joined text starts when none was.
            at = Position::new(cur.line, end);
            k += 1;
        }
        self.end_change();
        let p = self.clamp_normal(at);
        self.move_to(p, false);
    }

    fn replace_chars(&mut self, count: usize, with: &str) {
        let cur = self.b.cursor();
        let s = self.line_text(cur.line);
        let n = count.max(1);
        let mut end = cur;
        for _ in 0..n {
            if end.column >= s.len() {
                return; // fewer characters than the count: Vim does nothing
            }
            end = self.after_char(end);
        }
        self.begin_change();
        if one(with) == Some(ENTER) {
            self.b.replace(cur, end, "\n");
            self.end_change();
            self.move_to(Position::new(cur.line + 1, 0), false);
            return;
        }
        self.b.replace(cur, end, &with.repeat(n));
        self.end_change();
        let p = self.clamp_normal(Position::new(cur.line, cur.column + with.len() * (n - 1)));
        self.move_to(p, false);
    }

    fn toggle_case(&mut self, count: usize) {
        let cur = self.b.cursor();
        let s = self.line_text(cur.line);
        if s.is_empty() {
            return;
        }
        let mut end = cur;
        let mut k = 0;
        while k < count.max(1) && end.column < s.len() {
            end = self.after_char(end);
            k += 1;
        }
        let changed = toggled(&self.text_of(cur, end));
        self.begin_change();
        self.b.replace(cur, end, &changed);
        self.end_change();
        // (A letter whose other case is longer or shorter in UTF-8 moves the end.)
        let end = Position::new(cur.line, cur.column + changed.len());
        let p = if end.column >= self.line_length(cur.line) {
            self.prev_char(end)
        } else {
            end
        };
        let p = self.clamp_normal(p);
        self.move_to(p, false);
    }

    pub(crate) fn undo(&mut self, count: usize, redo: bool) {
        for _ in 0..count.max(1) {
            if !(if redo { self.b.redo() } else { self.b.undo() }) {
                self.msg(if redo {
                    Message::NothingToRedo
                } else {
                    Message::NothingToUndo
                });
                break;
            }
        }
        let c = self.clamp_normal(self.b.cursor());
        self.b.set_cursor(c);
        self.e.want = self.units_at(c);
        self.e.want_end = false;
    }

    pub(crate) fn record_change(&mut self, cmd: &Command, inserts_text: bool) {
        if self.repeating {
            return;
        }
        self.s.last_change = Change {
            keys: cmd.all.clone(),
            count: cmd.count,
            reg: cmd.reg,
            inserts_text,
            ..Change::default()
        };
        let cur = self.b.cursor();
        self.set_mark('.', cur);
    }

    /// The far end of a visual change's selection repeated by `.` from `cur`: as large as it was.
    fn repeated_selection_end(&mut self, ch: &Change, cur: Position) -> Position {
        let line = self.last_line().min(cur.line + ch.visual_line_span);
        if ch.visual_block {
            // As wide and as high a block from the caret.
            self.e.want_end = ch.visual_column_span.is_none();
            let v = self.virtual_column(cur.line, cur.column) + ch.visual_column_span.unwrap_or(0);
            let end = Position::new(line, self.column_of_virtual(line, v));
            self.e.want = self.units_at(end); // (not an earlier wanted column: the block is as wide as it was)
            return end;
        }
        if ch.visual_lines {
            return Position::new(line, 0);
        }
        let span = ch.visual_column_span.unwrap_or(0);
        if ch.visual_line_span != 0 {
            return self.clamp_normal(Position::new(line, self.column_of_want(line, span)));
        }
        let mut end = cur;
        for _ in 0..span {
            end = self.next_char(end);
        }
        end
    }

    /// Types `text` where the caret is (over the text in replace mode) for a repeated change, then
    /// ends the insert.
    fn retype(&mut self, text: &str) {
        let at = self.b.cursor();
        if self.mode == Mode::Replace {
            let to = self.replaced_end(at, text);
            self.b.replace(at, to, text);
        } else {
            self.b.replace(at, at, text);
        }
        self.b.set_cursor(end_of_text(at, text));
        self.finish_insert();
    }

    fn repeat_last_change(&mut self, count: usize) {
        let ch = self.s.last_change.clone();
        if ch.keys.is_empty() {
            return;
        }
        let was = std::mem::replace(&mut self.e.repeating, true);
        self.repeat_change(&ch, count);
        self.e.repeating = was;
    }

    fn repeat_change(&mut self, ch: &Change, count: usize) {
        let mut cmd = Command::default();
        if ch.visual {
            // A visual operator again over as much text from the caret.
            let cur = self.b.cursor();
            let saved = self.mode;
            let mode = if ch.visual_block {
                Mode::VisualBlock
            } else if ch.visual_lines {
                Mode::VisualLine
            } else {
                Mode::Visual
            };
            self.e.mode = mode;
            let p = self.parse(&ch.keys, &mut cmd);
            self.e.mode = saved;
            if p != Parse::Done {
                return;
            }
            cmd.reg = ch.reg;
            cmd.count = ch.count;
            let end = self.repeated_selection_end(ch, cur);
            self.e.visual_anchor = cur;
            self.e.mode = mode;
            let shape = self.visual_shape();
            self.b.show_selection(cur, end, shape);
            self.execute_visual(&cmd, true);
            if ch.inserts_text && (self.mode == Mode::Insert || self.mode == Mode::Replace) {
                self.retype(&ch.inserted);
            }
            return;
        }
        if self.parse(&ch.keys, &mut cmd) != Parse::Done {
            return;
        }
        cmd.reg = ch.reg;
        cmd.count = if count > 0 { count } else { ch.count };
        cmd.all = ch.keys.clone();
        if count > 0 {
            self.s.last_change.count = count; // (Vim: the new count stays for the next ".")
        }
        self.execute(&cmd, true);
        if ch.inserts_text && (self.mode == Mode::Insert || self.mode == Mode::Replace) {
            self.retype(&ch.inserted);
        }
    }

    fn insert_command(&mut self, cmd: &Command, n: usize, at: Position) {
        self.e.insert_command = cmd.clone();
        self.e.insert_count = n;
        self.e.insert_records = true;
        self.enter_insert(at, &cmd.keys);
    }

    pub(crate) fn execute(&mut self, cmd: &Command, _repeating: bool) {
        let n = cmd.count.max(1);
        let has_count = cmd.count > 0;
        let cur = self.b.cursor();

        if !cmd.op.is_empty() {
            let range;
            let key_chars: Vec<char> = cmd.keys.chars().collect();
            if cmd.doubled {
                range = Range {
                    from: Position::new(cur.line, 0),
                    to: Position::new((cur.line + n - 1).min(self.last_line()), 0),
                    linewise: true,
                    valid: true,
                    reversed: false,
                };
            } else if key_chars.len() == 2
                && (key_chars[0] == 'i' || key_chars[0] == 'a')
                && is_text_object_key(key_chars[1])
            {
                range = self.text_object(&cmd.keys, cmd.count, cur, cur, false);
            } else if cmd.keys == "/" || cmd.keys == "?" {
                self.e.cmd_type = cmd.keys.chars().next();
                self.e.cmd_text.clear();
                self.e.cmd_pending = cmd.clone();
                self.e.cmd_operator = true;
                self.e.history_index = None;
                return;
            } else {
                let mut keys = cmd.keys.clone();
                // cw / cW on a non-blank: to the end of the word (Vim's special case: the blank
                // after it stays; on a word's last character only that character).
                let s = self.line_text(cur.line);
                if cmd.op == "c"
                    && (keys == "w" || keys == "W")
                    && cur.column < s.len()
                    && char_at(&s, cur.column).is_some_and(|c| char_class(c) != 0)
                {
                    keys = if keys == "w" {
                        "ce".into()
                    } else {
                        "cE".into()
                    };
                }
                let m = self.motion(&keys, &cmd.arg, cmd.count, has_count, true);
                if !m.valid {
                    self.e.failed = true;
                    self.b.set_cursor(cur);
                    return;
                }
                if m.jump {
                    self.record_jump(cur);
                }
                range = self.range_of(&m, cur, false);
                self.b.set_cursor(cur);
            }
            if !range.valid {
                self.e.failed = true;
                return;
            }
            self.apply_operator(&cmd.op, &range, cmd.reg, n, false);
            if cmd.doubled && cmd.op.starts_with('g') {
                let p = self.first_non_blank(range.from.line);
                self.move_to(p, false); // g~~ guu gUU: Vim's place
            }
            if cmd.op != "y" && cmd.op != "c" {
                self.record_change(cmd, false);
            }
            if cmd.op == "c" {
                self.e.insert_command = cmd.clone();
                self.e.insert_count = 1;
                self.e.insert_records = true;
            }
            return;
        }

        if Self::is_motion_key(&cmd.keys) {
            let m = self.motion(&cmd.keys, &cmd.arg, cmd.count, has_count, false);
            if !m.valid {
                self.e.failed = true;
                if self.b.cursor() != cur {
                    self.b.set_cursor(cur);
                }
                return;
            }
            if m.jump {
                self.record_jump(cur);
            }
            let mut to = m.to;
            if m.keep_want {
                self.sync_want(cur);
                let s = self.line_text(to.line);
                to.column = if self.want_end {
                    last_unit_column(&s)
                } else {
                    self.column_of_want(to.line, self.want)
                        .min(last_unit_column(&s))
                };
                self.move_to(to, true);
                return;
            }
            self.move_to(to, false);
            if m.want_end {
                self.e.want_end = true;
            }
            return;
        }

        let k = cmd.keys.as_str();
        let single = one(k);
        if k == "i" || single == Some(INSERT) {
            self.insert_command(cmd, n, cur);
        } else if k == "a" {
            let s = self.line_text(cur.line);
            let at = if s.is_empty() {
                cur
            } else {
                self.after_char(cur)
            };
            self.insert_command(cmd, n, at);
        } else if k == "I" {
            let s = self.line_text(cur.line);
            self.insert_command(cmd, n, Position::new(cur.line, indentation_of(&s).len()));
        } else if k == "gi" {
            let p = self.mark_position('^').unwrap_or(cur);
            let at = Position::new(p.line, p.column.min(self.line_length(p.line)));
            self.insert_command(cmd, n, at);
        } else if k == "A" {
            let at = Position::new(cur.line, self.line_length(cur.line));
            self.insert_command(cmd, n, at);
        } else if k == "o" || k == "O" {
            self.begin_change();
            let Some(at) = self.b.open_line(cur.line, k == "o") else {
                self.end_change();
                self.msg(Message::ReadOnly);
                return;
            };
            self.e.insert_command = cmd.clone();
            self.e.insert_count = n;
            self.e.insert_records = true;
            self.enter_insert(at, k);
            if at.column > 0 {
                self.e.auto_indent = Some(at);
            }
        } else if k == "R" {
            self.e.insert_command = cmd.clone();
            self.e.insert_count = n;
            self.e.insert_records = true;
            self.enter_insert(cur, "R");
        } else if k == "x" || single == Some(DELETE) || k == "X" {
            let s = self.line_text(cur.line);
            if s.is_empty() || (k == "X" && cur.column == 0) {
                return;
            }
            let mut r = Range {
                valid: true,
                ..Range::default()
            };
            if k == "X" {
                let mut from = cur;
                let mut i = 0;
                while i < n && from.column > 0 {
                    from = self.prev_char(from);
                    i += 1;
                }
                r.from = from;
                r.to = cur;
            } else {
                let mut to = cur;
                let mut i = 0;
                while i < n && to.column < s.len() {
                    to = self.after_char(to);
                    i += 1;
                }
                r.from = cur;
                r.to = to;
            }
            self.apply_operator("d", &r, cmd.reg, 1, false);
            self.record_change(cmd, false);
        } else if matches!(k, "D" | "C" | "Y" | "s" | "S") {
            let c2 = cmd.clone();
            if k == "D" || k == "C" {
                let line = (cur.line + n - 1).min(self.last_line());
                let r = Range {
                    from: cur,
                    to: Position::new(line, self.line_length(line)),
                    valid: true,
                    ..Range::default()
                };
                if k == "D" {
                    if r.from == r.to && line == cur.line {
                        return;
                    }
                    self.apply_operator("d", &r, cmd.reg, 1, false);
                    self.record_change(cmd, false);
                } else {
                    self.apply_operator("c", &r, cmd.reg, 1, false);
                    self.e.insert_command = cmd.clone();
                    self.e.insert_count = 1;
                    self.e.insert_records = true;
                }
                return;
            }
            if k == "Y" {
                let r = Range {
                    from: Position::new(cur.line, 0),
                    to: Position::new((cur.line + n - 1).min(self.last_line()), 0),
                    linewise: true,
                    valid: true,
                    reversed: false,
                };
                self.apply_operator("y", &r, cmd.reg, 1, false);
                self.b.set_cursor(cur);
                return;
            }
            if k == "s" {
                let s = self.line_text(cur.line);
                let mut to = cur;
                let mut i = 0;
                while i < n && to.column < s.len() {
                    to = self.after_char(to);
                    i += 1;
                }
                let r = Range {
                    from: cur,
                    to,
                    valid: true,
                    ..Range::default()
                };
                self.apply_operator("c", &r, cmd.reg, 1, false);
            } else {
                let r = Range {
                    from: Position::new(cur.line, 0),
                    to: Position::new((cur.line + n - 1).min(self.last_line()), 0),
                    linewise: true,
                    valid: true,
                    reversed: false,
                };
                self.apply_operator("c", &r, cmd.reg, 1, false);
            }
            self.e.insert_command = c2;
            self.e.insert_count = 1;
            self.e.insert_records = true;
        } else if k == "r" {
            self.replace_chars(cmd.count, &cmd.arg);
            self.record_change(cmd, false);
        } else if k == "~" {
            self.toggle_case(cmd.count);
            self.record_change(cmd, false);
        } else if k == "J" || k == "gJ" {
            self.join(n.max(2), k == "J");
            self.record_change(cmd, false);
        } else if matches!(k, "p" | "P" | "gp" | "gP") {
            self.put(cmd.reg, n, k == "p" || k == "gp", k.len() == 2);
            self.record_change(cmd, false);
        } else if single == Some(ctrl(b'A')) || single == Some(ctrl(b'X')) {
            self.add_to_number(if single == Some(ctrl(b'A')) {
                n as i64
            } else {
                -(n as i64)
            });
            self.record_change(cmd, false);
        } else if k == "q" {
            if let Some(r) = cmd.arg.chars().next() {
                self.start_recording(r);
            }
        } else if k == "@" {
            if let Some(r) = cmd.arg.chars().next() {
                self.run_macro(r, n);
            }
        } else if k == "u" {
            self.undo(n, false);
        } else if single == Some(ctrl(b'R')) {
            self.undo(n, true);
        } else if single == Some(ctrl(b'O')) || single == Some(ctrl(b'I')) {
            let steps = if single == Some(ctrl(b'O')) {
                -(n as isize)
            } else {
                n as isize
            };
            if !self.jump_in_list(steps) {
                self.e.failed = true;
            }
        } else if k == "." {
            self.repeat_last_change(cmd.count);
        } else if k == "v" || k == "V" || single == Some(ctrl(b'V')) || single == Some(ctrl(b'Q')) {
            self.e.visual_anchor = cur;
            self.set_mode(if k == "v" {
                Mode::Visual
            } else if k == "V" {
                Mode::VisualLine
            } else {
                Mode::VisualBlock
            });
            self.sync_want(cur);
            self.move_to(cur, true);
        } else if k == "gv" {
            if !self.has_last_visual {
                return;
            }
            let line = self.last_visual_start.line.min(self.last_line());
            self.e.visual_anchor = Position::new(
                line,
                column_of_units(&self.line_text(line), self.last_visual_start.column),
            );
            self.set_mode(if self.last_visual_block {
                Mode::VisualBlock
            } else if self.last_visual_lines {
                Mode::VisualLine
            } else {
                Mode::Visual
            });
            let line = self.last_visual_end.line.min(self.last_line());
            let to = Position::new(line, self.column_of_want(line, self.last_visual_end.column));
            self.move_to(to, true);
        } else if k == "m" {
            if let Some(name) = cmd.arg.chars().next() {
                self.set_mark(name, cur);
            }
        } else if k == ":" {
            self.e.cmd_type = Some(':');
            self.e.cmd_text = if has_count {
                if n == 1 {
                    ".".into()
                } else {
                    format!(".,.+{}", n - 1)
                }
            } else {
                String::new()
            };
            self.e.cmd_from_visual = false;
            self.e.history_index = None;
        } else if k == "/" || k == "?" {
            self.e.cmd_type = k.chars().next();
            self.e.cmd_text.clear();
            self.e.cmd_operator = false;
            self.e.cmd_pending = cmd.clone();
            self.e.history_index = None;
        } else if k == "ZZ" {
            self.b.save();
            self.b.quit(false);
        } else if k == "ZQ" {
            self.b.quit(true);
        } else if k == "&" {
            self.run_ex_command("s");
        } else if let Some(z) = k.strip_prefix('z') {
            // Folds: the buffer's (the block editor's blocks); zt zz zb scroll the view.
            match z {
                "a" | "A" => {
                    self.b.fold(cur.line, FoldAction::Toggle);
                }
                "o" | "O" => {
                    self.b.fold(cur.line, FoldAction::Open);
                }
                "c" | "C" => {
                    self.b.fold(cur.line, FoldAction::Close);
                }
                "R" => {
                    self.b.fold(cur.line, FoldAction::OpenAll);
                }
                "M" => {
                    self.b.fold(cur.line, FoldAction::CloseAll);
                }
                "t" => self.b.scroll(cur.line, ScrollTo::Top),
                "z" | "." => self.b.scroll(cur.line, ScrollTo::Center),
                "b" | "-" => self.b.scroll(cur.line, ScrollTo::Bottom),
                _ => {}
            }
            let p = self.clamp_normal(self.b.cursor());
            self.b.set_cursor(p);
        }
    }

    // --- Visual mode -----------------------------------------------------------------------------

    pub(crate) fn execute_visual(&mut self, cmd: &Command, repeating: bool) {
        let lines = self.mode == Mode::VisualLine;
        let cur = self.b.cursor();
        let k = cmd.keys.as_str();
        let single = one(k);
        let n = cmd.count.max(1);

        // Motions move the caret, the anchor stays.
        if cmd.op.is_empty() && Self::is_motion_key(k) {
            if k == "/" || k == "?" {
                return;
            }
            let m = self.motion(k, &cmd.arg, cmd.count, cmd.count > 0, false);
            if !m.valid {
                self.e.failed = true;
                if self.b.cursor() != cur {
                    self.move_to(cur, true);
                }
                return;
            }
            if m.jump {
                self.record_jump(cur);
            }
            let mut to = m.to;
            if m.keep_want {
                self.sync_want(cur);
                let s = self.line_text(to.line);
                to.column = if self.want_end {
                    s.len()
                } else {
                    self.column_of_want(to.line, self.want)
                        .min(last_unit_column(&s))
                };
                if self.want_end {
                    let (anchor, shape) = (self.visual_anchor, self.visual_shape());
                    self.b.show_selection(anchor, to, shape);
                    self.e.want_at = Some(to);
                } else {
                    self.move_to(to, true);
                }
                return;
            }
            if m.want_end {
                // $ in visual mode: past the line's last character — the line break is selected.
                to.column = self.line_length(to.line);
                self.e.want = self.units_at(to);
                self.e.want_end = true;
                self.e.want_at = Some(to);
                let (anchor, shape) = (self.visual_anchor, self.visual_shape());
                self.b.show_selection(anchor, to, shape);
                return;
            }
            self.move_to(to, false);
            return;
        }
        if cmd.op.is_empty() && (k == "/" || k == "?") {
            self.e.cmd_type = k.chars().next();
            self.e.cmd_text.clear();
            self.e.cmd_operator = false;
            self.e.cmd_pending = cmd.clone();
            self.e.history_index = None;
            return;
        }
        // Text objects grow the selection.
        let key_chars: Vec<char> = k.chars().collect();
        if cmd.op.is_empty()
            && key_chars.len() == 2
            && (key_chars[0] == 'i' || key_chars[0] == 'a')
            && is_text_object_key(key_chars[1])
        {
            let anchor = self.visual_anchor;
            let r = self.text_object_grown(k, cmd.count, anchor, cur);
            if !r.valid {
                self.e.failed = true;
                return;
            }
            if r.linewise {
                let (a, c) = if r.reversed {
                    (r.to.line, r.from.line)
                } else {
                    (r.from.line, r.to.line)
                };
                self.e.visual_anchor = Position::new(a, 0);
                self.set_mode(Mode::VisualLine);
                self.move_to(Position::new(c, 0), true);
            } else if r.reversed {
                self.e.visual_anchor = self.prev_char(r.to);
                self.move_to(r.from, false);
            } else {
                self.e.visual_anchor = r.from;
                let to = if r.to.column > 0 {
                    self.prev_char(r.to)
                } else {
                    r.to
                };
                self.move_to(to, false);
            }
            return;
        }
        if self.mode == Mode::VisualBlock && self.execute_block(cmd) {
            return;
        }
        if k == "o" || k == "O" {
            let a = self.visual_anchor;
            self.e.visual_anchor = cur;
            self.move_to(a, false);
            return;
        }
        if k == "v" || k == "V" || single == Some(ctrl(b'V')) || single == Some(ctrl(b'Q')) {
            let want = if k == "v" {
                Mode::Visual
            } else if k == "V" {
                Mode::VisualLine
            } else {
                Mode::VisualBlock
            };
            if self.mode == want {
                self.remember_visual(cur);
                self.set_mode(Mode::Normal);
                let p = self.clamp_normal(cur);
                self.b.set_cursor(p);
            } else {
                self.set_mode(want);
                self.sync_want(cur);
                self.move_to(cur, true);
            }
            return;
        }

        // An operator or a command over the selection.
        let a = self.visual_anchor.min(cur);
        let b = self.visual_anchor.max(cur);
        self.e.last_visual_start = Position::new(a.line, self.units_at(a));
        self.e.last_visual_end = Position::new(b.line, self.units_at(b));
        self.e.last_visual_lines = lines;
        self.e.last_visual_block = false;
        self.e.has_last_visual = true;
        if k == ":" {
            self.set_mode(Mode::Normal);
            let p = self.clamp_normal(cur);
            self.b.set_cursor(p);
            self.e.cmd_type = Some(':');
            self.e.cmd_text = "'<,'>".into();
            self.e.cmd_from_visual = true;
            self.e.history_index = None;
            return;
        }
        let mut r = Range {
            valid: true,
            ..Range::default()
        };
        let force_lines = lines || matches!(k, "X" | "D" | "Y" | "C" | "S" | "R");
        let b_text = self.line_text(b.line);
        let b_len = b_text.len();
        if force_lines {
            r.from = Position::new(a.line, 0);
            r.to = Position::new(b.line, 0);
            r.linewise = true;
        } else {
            r.from = a;
            r.to = if b_text.is_empty() || b.column >= b_len {
                Position::new(b.line, b_len)
            } else {
                self.after_char(b)
            };
            // $ selected the line break.
            if b.column >= b_len && b_len > 0 && b.line < self.last_line() {
                r.to = Position::new(b.line + 1, 0);
            }
            // An empty line in the selection takes its line break.
            if b_text.is_empty() && b.line < self.last_line() && b != a {
                r.to = Position::new(b.line + 1, 0);
            } else if b_text.is_empty() && b == a {
                r.to = if b.line < self.last_line() {
                    Position::new(b.line + 1, 0)
                } else {
                    b
                };
            }
        }
        // Remember the selection's size for the dot repeat.
        let column_span = if b.line == a.line {
            let mut chars = 0;
            let mut p = a;
            while p < b {
                let q = self.next_char(p);
                if q == p {
                    break;
                }
                p = q;
                chars += 1;
            }
            chars
        } else {
            units_before(&b_text, b.column)
        };
        let visual_change = Change {
            visual: true,
            visual_lines: force_lines,
            visual_line_span: b.line - a.line,
            visual_column_span: Some(column_span),
            keys: if cmd.op.is_empty() {
                cmd.all.clone()
            } else {
                cmd.op.clone()
            },
            count: cmd.count,
            reg: cmd.reg,
            ..Change::default()
        };

        self.set_mode(Mode::Normal);
        let p = self.clamp_normal(a);
        self.b.set_cursor(p);
        let mut record = true;
        let mut inserts = false;
        let mut op = cmd.op.clone();
        if op.is_empty() {
            op = match k {
                "x" | "X" | "D" => "d",
                "Y" => "y",
                "s" | "C" | "S" | "R" => "c",
                "~" => "g~",
                "u" => "gu",
                "U" => "gU",
                _ if single == Some(DELETE) => "d",
                _ => "",
            }
            .to_owned();
        }
        if !op.is_empty() {
            let p = self.clamp_normal(a);
            self.b.set_cursor(p);
            if op == "y" {
                self.yank_range(&r, cmd.reg, false);
                let p = self.clamp_normal(if r.linewise {
                    let units = self.units_at(a).min(self.units_at(cur));
                    Position::new(a.line, self.column_of_want(a.line, units))
                } else {
                    a
                });
                self.b.set_cursor(p);
                record = false;
            } else {
                self.apply_operator(&op, &r, cmd.reg, n, true);
                inserts = op == "c";
                if inserts {
                    let mut ic = cmd.clone();
                    ic.all = visual_change.keys.clone();
                    self.e.insert_command = ic;
                    self.e.insert_count = 1;
                    self.e.insert_records = false; // recorded below with the selection's size
                }
            }
        } else if k == "J" || k == "gJ" {
            self.b.set_cursor(Position::new(a.line, 0));
            self.join((b.line - a.line + 1).max(2), k == "J");
        } else if single == Some(ctrl(b'A'))
            || single == Some(ctrl(b'X'))
            || k == "g\u{1}"
            || k == "g\u{18}"
        {
            let up = k.ends_with(ctrl(b'A'));
            let to = if r.linewise {
                Position::new(b.line, b_len)
            } else {
                r.to
            };
            self.add_to_numbers_in_selection(
                a,
                to,
                r.linewise,
                if up { n as i64 } else { -(n as i64) },
                k.chars().count() == 2,
            );
            let p = self.clamp_normal(a);
            self.move_to(p, false);
        } else if k == "r" {
            // (The caret's column in UTF-16 units: the characters before it on a linewise
            // selection change their length in bytes.)
            let a_units = self.units_at(a);
            self.begin_change();
            let after_b = self.after_char(b).column;
            for l in (a.line..=b.line).rev() {
                let s = self.line_text(l);
                let from = if r.linewise || l > a.line {
                    0
                } else {
                    a.column
                };
                let to = if r.linewise || l < b.line {
                    s.len()
                } else {
                    s.len().min(after_b)
                };
                if to <= from {
                    continue;
                }
                let mut chars = 0;
                let mut i = from;
                while i < to {
                    chars += 1;
                    i = next_boundary(&s, i);
                }
                self.b.replace(
                    Position::new(l, from),
                    Position::new(l, to),
                    &cmd.arg.repeat(chars),
                );
            }
            self.end_change();
            let p = self.clamp_normal(Position::new(a.line, self.column_of_want(a.line, a_units)));
            self.move_to(p, false);
        } else if k == "p" || k == "P" {
            let keep = self.s.get(cmd.reg);
            if keep.is_empty() {
                self.msg_arg(Message::RegisterEmpty, &cmd.reg.unwrap_or('"').to_string());
                return;
            }
            self.begin_change();
            let removed = self.range_register(&r);
            self.delete_range(&r);
            if r.linewise {
                // The lines are gone: the register's lines (or text, as lines) where they were.
                let mut put = keep.clone();
                if !put.linewise {
                    put.linewise = true;
                    put.blocks.clear();
                }
                let line = r.from.line.min(self.last_line());
                let below = r.from.line > self.last_line();
                if self.b.line_count() == 1 && self.line_text(0).is_empty() && r.from.line == 0 {
                    self.b.put_lines(0, false, &put);
                    let last = self.b.line_count() - 1;
                    self.b.remove_lines(last, last);
                } else {
                    self.b.put_lines(line, below, &put);
                }
                let p = self.first_non_blank(r.from.line.min(self.last_line()));
                self.move_to(p, false);
            } else {
                let at = self.clamp_normal(r.from);
                self.b.set_cursor(r.from);
                if keep.linewise {
                    self.b.replace(r.from, r.from, "\n");
                    self.b.put_lines(r.from.line, true, &keep);
                    let p = self.first_non_blank(r.from.line + 1);
                    self.move_to(p, false);
                } else {
                    self.b.replace(r.from, r.from, &keep.text);
                    if keep.text.contains('\n') {
                        self.move_to(at, false);
                    } else {
                        let p = self.clamp_normal(Position::new(
                            r.from.line,
                            r.from.column + keep.text.len() - 1,
                        ));
                        self.move_to(p, false);
                    }
                }
            }
            self.end_change();
            if k == "p" {
                self.s.deleted(None, &removed);
            }
        } else {
            record = false;
        }
        if record && !repeating {
            if inserts {
                // Recorded at Esc with the selection's size (finish_insert() keeps the keys).
                self.e.visual_change = visual_change;
                self.e.visual_change_pending = true;
            } else {
                self.s.last_change = visual_change;
                let cur = self.b.cursor();
                self.set_mark('.', cur);
            }
        }
    }
}
