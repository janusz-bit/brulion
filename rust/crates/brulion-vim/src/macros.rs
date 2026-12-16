//! Macros: q{register} … q records the keys the engine is given (the key events, not the text they
//! typed: a macro runs on whatever the text is then), @{register} plays them, @@ again, @: the
//! last command line, a count repeats; the same machinery runs the keys of :normal. A macro stops
//! at the first command that fails (a motion that cannot move, a search that finds nothing), as in
//! Vim, so a recursive one (qaq qa…@aq) ends where its text does, and its changes are one step of
//! undo.

use std::collections::VecDeque;

use crate::engine::Ctx;
use crate::keys::{Key, key, modifier};
use crate::{Message, Mode, Position};

/// The most keys one @ plays (a recursive macro that never fails would never end).
const MAX_MACRO_KEYS: i64 = 400_000;

/// The most :normal and @: run inside each other (`:normal @:` would run itself for ever; each
/// level takes stack, and WebAssembly's is small): Vim's E192.
const MAX_DEPTH: usize = 50;

impl Ctx<'_> {
    pub(crate) fn start_recording(&mut self, reg: char) {
        if self.recording.is_some() {
            return;
        }
        self.e.recording = Some(reg);
        self.e.recorded.clear();
    }

    pub(crate) fn finish_recording(&mut self) {
        // The q that ends it was recorded with the rest.
        self.e.recorded.pop();
        if let Some(r) = self.e.recording.take() {
            let keys = std::mem::take(&mut self.e.recorded);
            self.s.recorded(r, &keys);
        }
        self.e.recorded.clear();
    }

    pub(crate) fn command_failed(&self) -> bool {
        self.failed
            || matches!(
                self.message,
                Message::PatternNotFound
                    | Message::NotAnEditorCommand
                    | Message::NothingToUndo
                    | Message::NothingToRedo
                    | Message::RegisterEmpty
                    | Message::MarkNotSet
                    | Message::InvalidRange
                    | Message::Unsupported
                    | Message::ReadOnly
            )
    }

    pub(crate) fn run_macro(&mut self, reg: char, count: usize) {
        let n = count.max(1);
        let mut reg = reg;
        if reg == '@' {
            let Some(last) = self.s.last_macro else {
                self.msg_arg(Message::RegisterEmpty, "@");
                return;
            };
            reg = last;
        }
        if reg == ':' {
            let command = self.s.last_command.clone();
            if command.is_empty() {
                self.msg_arg(Message::RegisterEmpty, ":");
                return;
            }
            self.s.last_macro = Some(reg);
            if !self.enter_nested() {
                return;
            }
            for _ in 0..n {
                self.e.clear_message();
                self.run_ex_command(&command);
                if self.command_failed() || self.message == Message::MacroStopped {
                    break;
                }
            }
            self.e.depth -= 1;
            return;
        }
        let keys = self.s.macro_keys(reg);
        if keys.is_empty() {
            self.msg_arg(Message::RegisterEmpty, &reg.to_string());
            return;
        }
        self.s.last_macro = Some(reg);
        let mut all = VecDeque::with_capacity(keys.len() * n.min(1000));
        for _ in 0..n {
            all.extend(keys.iter().cloned());
            if all.len() as i64 > MAX_MACRO_KEYS {
                break; // (more would be cut by the budget anyway)
            }
        }
        self.play_keys(all);
    }

    /// Keys played as if typed: a macro's. Insert mode's typing is the engine's own here.
    fn play_keys(&mut self, keys: VecDeque<Key>) {
        if self.playing {
            // A macro inside a macro (a recursive one): its keys come next, as typeahead does.
            let mut queue = keys;
            queue.extend(std::mem::take(&mut self.e.queue));
            self.e.queue = queue;
            return;
        }
        let was = std::mem::replace(&mut self.e.playing, true);
        self.e.queue = keys;
        self.e.key_budget = MAX_MACRO_KEYS;
        self.b.begin_change(); // everything it does is one step of undo
        self.drain_keys();
        self.b.end_change();
        self.e.playing = was;
    }

    /// :normal — the keys at once, whatever a macro around it still has to play.
    pub(crate) fn run_keys_now(&mut self, keys: &[Key]) {
        if !self.enter_nested() {
            return;
        }
        if !self.playing {
            self.e.key_budget = MAX_MACRO_KEYS;
        }
        let was = std::mem::replace(&mut self.e.playing, true);
        let outer = std::mem::replace(&mut self.e.queue, keys.iter().cloned().collect());
        self.drain_keys();
        // An unfinished command ends as if Esc were typed.
        let mut guard = 0;
        while guard < 4
            && (self.mode != Mode::Normal || !self.pending.is_empty() || self.cmd_type.is_some())
        {
            self.feed(&Key::special(key::ESCAPE, 0));
            guard += 1;
        }
        self.e.queue = outer;
        self.e.playing = was;
        self.e.depth -= 1;
    }

    /// One level deeper of :normal or @:; false (and the keys still to play dropped) when that
    /// is too deep.
    fn enter_nested(&mut self) -> bool {
        if self.depth >= MAX_DEPTH {
            self.e.queue.clear();
            self.e.failed = true;
            self.msg(Message::MacroStopped);
            return false;
        }
        self.e.depth += 1;
        true
    }

    fn drain_keys(&mut self) {
        while let Some(k) = self.e.queue.pop_front() {
            self.e.key_budget -= 1;
            if self.key_budget < 0 {
                self.e.queue.clear();
                self.msg(Message::MacroStopped);
                return;
            }
            self.e.failed = false;
            if !self.feed(&k) && self.mode == Mode::Insert {
                self.type_into_buffer(&k);
            }
            if self.command_failed() {
                self.e.queue.clear();
                return;
            }
        }
    }

    /// What the editor does with a key insert mode leaves to it, for the keys played here.
    fn type_into_buffer(&mut self, k: &Key) {
        let c = self.b.cursor();
        let s = self.line_text(c.line);
        match k.key {
            key::RETURN | key::ENTER => {
                if self.b.replace(c, c, "\n") {
                    self.b.set_cursor(Position::new(c.line + 1, 0));
                }
                return;
            }
            key::BACKSPACE => {
                if c.column > 0 {
                    let from = self.prev_char(c);
                    if self.b.replace(from, c, "") {
                        self.b.set_cursor(from);
                    }
                } else if c.line > 0 {
                    let from = Position::new(c.line - 1, self.line_length(c.line - 1));
                    if self.b.replace(from, c, "") {
                        self.b.set_cursor(from);
                    }
                }
                return;
            }
            key::DELETE => {
                if c.column < s.len() {
                    let to = self.after_char(c);
                    self.b.replace(c, to, "");
                } else if c.line < self.last_line() {
                    self.b.replace(c, Position::new(c.line + 1, 0), "");
                }
                return;
            }
            key::LEFT => {
                if c.column > 0 {
                    let p = self.prev_char(c);
                    self.b.set_cursor(p);
                }
                return;
            }
            key::RIGHT => {
                if c.column < s.len() {
                    let p = self.after_char(c);
                    self.b.set_cursor(p);
                }
                return;
            }
            key::HOME => {
                self.b.set_cursor(Position::new(c.line, 0));
                return;
            }
            key::END => {
                self.b.set_cursor(Position::new(c.line, s.len()));
                return;
            }
            _ => {}
        }
        // (Ctrl+Alt is Windows' AltGr: it types.)
        let ctrl = k.modifiers & modifier::CONTROL != 0;
        let alt = k.modifiers & modifier::ALT != 0;
        let meta = k.modifiers & modifier::META != 0;
        let types = !meta && ((!ctrl && !alt) || (ctrl && alt));
        let first = k.text.chars().next().map(|c| c as u32);
        if types && first.is_some_and(|f| f >= 0x20 && f != 0x7F) && self.b.replace(c, c, &k.text) {
            self.b
                .set_cursor(Position::new(c.line, c.column + k.text.len()));
        }
    }
}
