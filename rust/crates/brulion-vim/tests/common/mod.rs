//! The engine's test harness (as tests/core/vim/tst_vim.cpp's): texts mark the caret with "|"
//! (before the character it is on); keys are written in Vim's notation; what the engine leaves to
//! the editor in insert mode is typed here as the editor would.

#![allow(dead_code)]

use brulion_vim::{
    Buffer, Engine, Key, Mode, Position, Shared, TextBuffer, key, keys_from_notation,
};

/// `text` with "|" at the caret.
pub fn load(b: &mut TextBuffer, text: &str) {
    let at = text.find('|');
    let plain = match at {
        Some(at) => format!("{}{}", &text[..at], &text[at + 1..]),
        None => text.to_owned(),
    };
    b.set_text(&plain);
    if let Some(at) = at {
        let before = &plain[..at];
        let line = before.matches('\n').count();
        let column = before.len() - before.rfind('\n').map_or(0, |i| i + 1);
        b.set_cursor(Position::new(line, column));
    }
}

/// The buffer's text with "|" at the caret.
pub fn dump(b: &TextBuffer) -> String {
    let mut lines: Vec<String> = (0..b.line_count()).map(|i| b.line(i)).collect();
    let c = b.cursor();
    lines[c.line].insert(c.column, '|');
    lines.join("\n")
}

/// The keys to the engine; what it leaves is the editor's typing (insert mode).
pub fn type_keys(e: &mut Engine, b: &mut TextBuffer, s: &mut Shared, notation: &str) {
    for k in keys_from_notation(notation) {
        type_key(e, b, s, &k);
    }
}

pub fn type_key(e: &mut Engine, b: &mut TextBuffer, s: &mut Shared, k: &Key) {
    if e.feed(b, s, k) || e.mode() != Mode::Insert {
        return;
    }
    type_into(b, k);
}

/// What the editor does with a key insert mode leaves to it.
pub fn type_into(b: &mut TextBuffer, k: &Key) {
    let c = b.cursor();
    if k.key == key::RETURN {
        b.replace(c, c, "\n");
        b.set_cursor(Position::new(c.line + 1, 0));
    } else if k.key == key::BACKSPACE {
        if c.column > 0 {
            let line = b.line(c.line);
            let from = line[..c.column]
                .char_indices()
                .next_back()
                .map_or(0, |(i, _)| i);
            b.replace(Position::new(c.line, from), c, "");
            b.set_cursor(Position::new(c.line, from));
        }
    } else if k.text.chars().next().is_some_and(|f| f as u32 >= 0x20) {
        b.replace(c, c, &k.text);
        b.set_cursor(Position::new(c.line, c.column + k.text.len()));
    }
}

pub struct Fixture {
    pub shared: Shared,
    pub buffer: TextBuffer,
    pub engine: Engine,
}

impl Fixture {
    pub fn new(text: &str) -> Self {
        let mut buffer = TextBuffer::default();
        load(&mut buffer, text);
        Fixture {
            shared: Shared::default(),
            buffer,
            engine: Engine::new(),
        }
    }

    pub fn run(&mut self, keys: &str) -> String {
        type_keys(&mut self.engine, &mut self.buffer, &mut self.shared, keys);
        dump(&self.buffer)
    }

    pub fn feed(&mut self, k: &Key) -> bool {
        self.engine.feed(&mut self.buffer, &mut self.shared, k)
    }

    pub fn dump(&self) -> String {
        dump(&self.buffer)
    }
}

/// A key with a code, modifiers and text (`Key{…}` of the C++ tests).
pub fn k(code: i32, modifiers: u32, text: &str) -> Key {
    Key {
        key: code,
        modifiers,
        text: text.to_owned(),
    }
}
