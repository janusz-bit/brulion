//! The engine behind a facade that counts in UTF-16, as the C++ editor's buffers do
//! (`VimPageBuffer`, `VimSourceBuffer`): every position that crosses is converted with
//! brulion-text-offsets one line at a time (docs/RUST.md R5) — and must be a character boundary
//! of a line that exists, or the conversion would move it. Every key row and random key streams
//! give through the facade what they give on the TextBuffer itself.

mod common;
mod rows;

use brulion_text_offsets::{utf8_offset, utf16_offset};
use brulion_vim::{
    Anchor, Buffer, Engine, FoldAction, Mode, Position, Register, ScrollTo, SelectionShape, Shared,
    TextBuffer, keys_from_notation,
};
use common::{dump, load, type_into, type_key};
use proptest::prelude::*;

/// A buffer that keeps positions in UTF-16 units (the C++ side), reached through conversions.
struct Utf16Side {
    inner: TextBuffer,
}

impl Utf16Side {
    /// Engine → C++: bytes to UTF-16 (a position must be a boundary of an existing line).
    fn units_of(&self, p: Position) -> (usize, usize) {
        assert!(
            p.line < self.inner.line_count(),
            "line {} of {}",
            p.line,
            self.inner.line_count()
        );
        let line = self.inner.line(p.line);
        assert!(
            p.column <= line.len() && line.is_char_boundary(p.column),
            "column {} of {line:?}",
            p.column
        );
        (p.line, utf16_offset(&line, p.column))
    }
    /// C++ → engine.
    fn position_of(&self, (line, units): (usize, usize)) -> Position {
        Position::new(line, utf8_offset(&self.inner.line(line), units))
    }
    /// A position through the bridge and back (what the C++ side gets and gives).
    fn round_trip(&self, p: Position) -> Position {
        let back = self.position_of(self.units_of(p));
        assert_eq!(back, p, "a position the conversion moves");
        back
    }
}

impl Buffer for Utf16Side {
    fn line_count(&self) -> usize {
        self.inner.line_count()
    }
    fn line(&self, i: usize) -> String {
        self.inner.line(i)
    }
    fn cursor(&self) -> Position {
        let c = self.inner.cursor();
        self.round_trip(c)
    }
    fn set_cursor(&mut self, p: Position) {
        let p = self.round_trip(p);
        self.inner.set_cursor(p);
    }
    fn show_selection(&mut self, anchor: Position, cursor: Position, shape: SelectionShape) {
        let (anchor, cursor) = (self.round_trip(anchor), self.round_trip(cursor));
        self.inner.show_selection(anchor, cursor, shape);
    }
    fn replace(&mut self, from: Position, to: Position, text: &str) -> bool {
        let (from, to) = (self.round_trip(from), self.round_trip(to));
        self.inner.replace(from, to, text)
    }
    fn remove_lines(&mut self, first: usize, last: usize) -> bool {
        self.inner.remove_lines(first, last)
    }
    fn put_lines(&mut self, line: usize, below: bool, reg: &Register) -> Option<usize> {
        self.inner.put_lines(line, below, reg)
    }
    fn open_line(&mut self, line: usize, below: bool) -> Option<Position> {
        let p = self.inner.open_line(line, below)?;
        Some(self.round_trip(p))
    }
    fn shift_lines(&mut self, first: usize, last: usize, levels: i32) -> bool {
        self.inner.shift_lines(first, last, levels)
    }
    fn lines_register(&self, first: usize, last: usize) -> Register {
        self.inner.lines_register(first, last)
    }
    fn begin_change(&mut self) {
        self.inner.begin_change();
    }
    fn end_change(&mut self) {
        self.inner.end_change();
    }
    fn undo(&mut self) -> bool {
        self.inner.undo()
    }
    fn redo(&mut self) -> bool {
        self.inner.redo()
    }
    fn mode_changed(&mut self, mode: Mode) {
        self.inner.mode_changed(mode);
    }
    fn save(&mut self) -> bool {
        self.inner.save()
    }
    fn quit(&mut self, force: bool) {
        self.inner.quit(force);
    }
    fn page_lines(&self) -> usize {
        self.inner.page_lines()
    }
    fn fold(&mut self, line: usize, action: FoldAction) -> bool {
        self.inner.fold(line, action)
    }
    fn view_lines(&self) -> Option<(usize, usize)> {
        self.inner.view_lines()
    }
    fn scroll(&mut self, line: usize, to: ScrollTo) {
        self.inner.scroll(line, to);
    }
    fn anchor(&self, p: Position) -> Anchor {
        self.inner.anchor(p)
    }
    fn anchor_position(&self, anchor: &Anchor) -> Option<Position> {
        self.inner
            .anchor_position(anchor)
            .map(|p| self.round_trip(p))
    }
}

/// `keys` on `before` through the facade: what the buffer shows after them.
fn through_facade(before: &str, keys: &str) -> String {
    let mut inner = TextBuffer::default();
    load(&mut inner, before);
    let mut side = Utf16Side { inner };
    let (mut shared, mut engine) = (Shared::default(), Engine::new());
    for k in keys_from_notation(keys) {
        if engine.feed(&mut side, &mut shared, &k) || engine.mode() != Mode::Insert {
            continue;
        }
        // The editor's typing (on the C++ side: the inner buffer).
        type_into(&mut side.inner, &k);
    }
    dump(&side.inner)
}

#[test]
fn every_key_row_through_the_bridge() {
    let mut failed = Vec::new();
    for &(name, before, keys, after) in rows::keys::KEYS {
        let got = through_facade(before, keys);
        if got != after {
            failed.push(format!("{name:?}: {got:?} != {after:?}"));
        }
    }
    assert!(
        failed.is_empty(),
        "{} rows:\n{}",
        failed.len(),
        failed.join("\n")
    );
}

const KEYS: &[&str] = &[
    "h",
    "j",
    "k",
    "l",
    "w",
    "b",
    "e",
    "W",
    "B",
    "E",
    "0",
    "^",
    "$",
    "gg",
    "G",
    "{",
    "}",
    "(",
    ")",
    "%",
    "f",
    "t",
    ";",
    ",",
    "n",
    "*",
    "#",
    "x",
    "X",
    "d",
    "c",
    "y",
    "p",
    "P",
    "u",
    ".",
    "~",
    "J",
    "r",
    "R",
    "i",
    "a",
    "o",
    "O",
    "A",
    "I",
    "s",
    "S",
    "C",
    "D",
    "Y",
    "v",
    "V",
    ">",
    "<lt>",
    "qa",
    "q",
    "@a",
    "ma",
    "`a",
    "'a",
    "/ę<CR>",
    "?ż<CR>",
    ":s/ą/Ą/g<CR>",
    "gU",
    "gu",
    "g~",
    "iw",
    "aw",
    "is",
    "ip",
    "i(",
    "a\"",
    "1",
    "2",
    "ą",
    "😀",
    "e\u{301}",
    "<Esc>",
    "<CR>",
    "<BS>",
    "<Del>",
    "<C-v>",
    "<C-a>",
    "<C-x>",
    "<C-r>",
    "<C-o>",
    "<Left>",
    "<Right>",
    "<Up>",
    "<Down>",
    "gv",
    "gi",
    "zz",
];

const LINES: &[&str] = &[
    "",
    "Zażółć gęślą jaźń.",
    "😀 emoji 👩\u{200D}💻 i e\u{301} złożone",
    "\tliczby: 2026-12-04, 0x1F, -42",
    "ąąą (ęęę) \"ść\"",
];

proptest! {
    #[test]
    fn random_streams_through_the_bridge(
        lines in prop::collection::vec(prop::sample::select(LINES), 1..5),
        keys in prop::collection::vec(prop::sample::select(KEYS), 0..30),
        caret in 0usize..40,
    ) {
        let text = lines.join("\n");
        let at = text.char_indices().map(|(i, _)| i).nth(caret).unwrap_or(text.len());
        let before = format!("{}|{}", &text[..at], &text[at..]);
        let keys = keys.concat();
        // Directly on the TextBuffer.
        let mut direct = TextBuffer::default();
        load(&mut direct, &before);
        let (mut shared, mut engine) = (Shared::default(), Engine::new());
        for k in keys_from_notation(&keys) {
            type_key(&mut engine, &mut direct, &mut shared, &k);
        }
        prop_assert_eq!(through_facade(&before, &keys), dump(&direct), "{:?} {:?}", before, keys);
    }
}
