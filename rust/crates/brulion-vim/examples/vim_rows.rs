//! Runs rows through the engine for scripts/vim-differential.py (the differential test against the
//! C++ engine, docs/RUST.md R6): each line of stdin is `hex(before) hex(keys)` — the text with "|"
//! at the caret, the keys in Vim's notation, both UTF-8 in hexadecimal —, each line of stdout
//! `hex(after) mode message` (the text and caret after the keys, the mode's and the message's
//! numbers in the C++ enums' order).

use std::io::{BufRead, Write};

use brulion_vim::{Buffer, Engine, Mode, Position, Shared, TextBuffer, key, keys_from_notation};

fn from_hex(h: &str) -> String {
    let bytes: Vec<u8> = (0..h.len() / 2)
        .map(|i| u8::from_str_radix(&h[2 * i..2 * i + 2], 16).unwrap_or(b'?'))
        .collect();
    String::from_utf8_lossy(&bytes).into_owned()
}

fn to_hex(s: &str) -> String {
    s.bytes().map(|b| format!("{b:02x}")).collect()
}

fn main() {
    let stdin = std::io::stdin();
    let mut out = std::io::BufWriter::new(std::io::stdout());
    for line in stdin.lock().lines() {
        let line = line.expect("stdin");
        let Some((before, keys)) = line.split_once(' ') else {
            continue;
        };
        let (before, keys) = (from_hex(before), from_hex(keys));
        let mut b = TextBuffer::default();
        let at = before.find('|');
        let plain = at.map_or(before.clone(), |at| {
            format!("{}{}", &before[..at], &before[at + 1..])
        });
        b.set_text(&plain);
        if let Some(at) = at {
            let head = &plain[..at];
            let column = head.len() - head.rfind('\n').map_or(0, |i| i + 1);
            b.set_cursor(Position::new(head.matches('\n').count(), column));
        }
        let mut shared = Shared::default();
        let mut e = Engine::new();
        for k in keys_from_notation(&keys) {
            if e.feed(&mut b, &mut shared, &k) || e.mode() != Mode::Insert {
                continue;
            }
            // The editor's typing in insert mode (as the tests' harness types).
            let c = b.cursor();
            if k.key == key::RETURN {
                b.replace(c, c, "\n");
                b.set_cursor(Position::new(c.line + 1, 0));
            } else if k.key == key::BACKSPACE {
                if c.column > 0 {
                    let text = b.line(c.line);
                    let from = text[..c.column]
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
        let mut lines: Vec<String> = (0..b.line_count()).map(|i| b.line(i)).collect();
        let c = b.cursor();
        lines[c.line].insert(c.column, '|');
        writeln!(
            out,
            "{} {} {}",
            to_hex(&lines.join("\n")),
            e.mode() as i32,
            e.message() as i32
        )
        .expect("stdout");
    }
}
