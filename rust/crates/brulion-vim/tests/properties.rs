//! Properties of the engine over random key streams and random patterns (beyond the C++ tests):
//! nothing panics, the caret always stands on a character boundary of a line that exists, Esc
//! always gets back to normal mode, every edit is undoable back to the text it started from, and
//! a pattern's matches lie inside the line on character boundaries.

mod common;

use brulion_vim::{
    Buffer, Key, Mode, Pattern, Shared, TextBuffer, keys_from_notation, keys_to_notation,
};
use common::{Fixture, type_key};
use proptest::prelude::*;

/// Commands, arguments, counts and the keys of the editor, in Vim's notation.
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
    "g",
    "G",
    "{",
    "}",
    "(",
    ")",
    "%",
    "f",
    "F",
    "t",
    "T",
    ";",
    ",",
    "n",
    "N",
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
    "U",
    ".",
    "~",
    "J",
    "r",
    "R",
    "i",
    "a",
    "o",
    "O",
    "I",
    "A",
    "s",
    "S",
    "C",
    "D",
    "Y",
    "v",
    "V",
    ">",
    "<lt>",
    "q",
    "m",
    "@",
    "'",
    "`",
    "\"",
    "/",
    "?",
    ":",
    "&",
    "|",
    "+",
    "-",
    "_",
    "H",
    "M",
    "L",
    "1",
    "2",
    "3",
    "z",
    "Z",
    "<Space>",
    "ą",
    "ż",
    "ó",
    "😀",
    "e\u{301}",
    "\u{A0}",
    "(",
    "[",
    "]",
    "{",
    "\"",
    "'",
    "<Esc>",
    "<CR>",
    "<BS>",
    "<Del>",
    "<Tab>",
    "<C-v>",
    "<C-a>",
    "<C-x>",
    "<C-r>",
    "<C-o>",
    "<C-i>",
    "<C-d>",
    "<C-u>",
    "<C-w>",
    "<C-h>",
    "<C-q>",
    "<Left>",
    "<Right>",
    "<Up>",
    "<Down>",
    "<Home>",
    "<End>",
    "<PageUp>",
    "<PageDown>",
    "<Insert>",
    "%s",
    "s/",
    "/a",
    "g/",
    "norm ",
    "\\(",
    "\\)",
    "*",
    "\\v",
    "&",
    "~",
    "0x1f",
    "-7",
    ".",
    ".,$",
    "<A-x>",
];

/// Lines of Polish text, emoji, combining marks, blanks and numbers.
const LINES: &[&str] = &[
    "",
    "Zażółć gęślą jaźń.",
    "  wcięty (nawias) i [kwadrat] {klamra}",
    "😀 emoji 👩\u{200D}💻 i e\u{301} złożone",
    "\tliczby: 2026-12-04, 0x1F, 0b101, -42",
    "np. dr Kowalski. Ala ma kota! Czy?",
    "\"cudzysłów\" 'apostrof' `kod`",
    "ąąą ęęę",
    "   ",
];

fn text_strategy() -> impl Strategy<Value = String> {
    prop::collection::vec(prop::sample::select(LINES), 1..6).prop_map(|l| l.join("\n"))
}

fn keys_strategy() -> impl Strategy<Value = Vec<&'static str>> {
    prop::collection::vec(prop::sample::select(KEYS), 0..40)
}

fn check_caret(b: &TextBuffer, what: &str) -> Result<(), TestCaseError> {
    let c = b.cursor();
    prop_assert!(
        c.line < b.line_count(),
        "{what}: line {} of {}",
        c.line,
        b.line_count()
    );
    let line = b.line(c.line);
    prop_assert!(
        c.column <= line.len(),
        "{what}: column {} of {line:?}",
        c.column
    );
    prop_assert!(
        line.is_char_boundary(c.column),
        "{what}: column {} inside a character of {line:?}",
        c.column
    );
    Ok(())
}

proptest! {
    // (256 cases; PROPTEST_CASES=… for more)

    #[test]
    fn random_keys_keep_the_buffer_whole(text in text_strategy(), keys in keys_strategy(), caret in 0usize..200) {
        let mut f = Fixture::new(&text);
        let line = caret % f.buffer.line_count();
        let column = f.buffer.line(line).char_indices().map(|(i, _)| i).nth(caret / 7).unwrap_or(0);
        f.buffer.set_cursor(brulion_vim::Position::new(line, column));
        let original = f.buffer.text();
        let all: String = keys.concat();
        for k in keys_from_notation(&all) {
            type_key(&mut f.engine, &mut f.buffer, &mut f.shared, &k);
            check_caret(&f.buffer, &all)?;
        }
        // Esc always gets back to normal mode with nothing pending.
        for _ in 0..3 {
            f.run("<Esc>");
        }
        prop_assert_eq!(f.engine.mode(), Mode::Normal, "{}", all);
        prop_assert!(!f.engine.command_line_active(), "{}", all);
        prop_assert_eq!(f.engine.pending(), "", "{}", all);
        check_caret(&f.buffer, &all)?;
        // Every edit is one undo step or part of one: undo all the way gives the text back.
        f.engine.stop_recording(&mut f.shared);
        let mut guard = 0;
        while f.buffer.undo_steps() > 0 && guard < 1000 {
            f.run("u");
            guard += 1;
        }
        prop_assert_eq!(f.buffer.text(), original, "{}", all);
    }

    #[test]
    fn two_engines_share_one_state(text in text_strategy(), keys in keys_strategy(), more in keys_strategy()) {
        // Registers, the last search and the last change are the app's: a second engine on
        // another buffer goes on from what the first one left, and nothing panics.
        let mut shared = Shared::default();
        let mut a = TextBuffer::new(&text);
        let mut b = TextBuffer::new(&text);
        let (mut ea, mut eb) = (brulion_vim::Engine::new(), brulion_vim::Engine::new());
        for k in keys_from_notation(&keys.concat()) {
            type_key(&mut ea, &mut a, &mut shared, &k);
        }
        for k in keys_from_notation(&more.concat()) {
            type_key(&mut eb, &mut b, &mut shared, &k);
            check_caret(&b, "second")?;
        }
    }

    #[test]
    fn notation_round_trips(keys in keys_strategy()) {
        let notation = keys_to_notation(&keys_from_notation(&keys.concat()));
        let again = keys_to_notation(&keys_from_notation(&notation));
        prop_assert_eq!(again, notation);
    }

    #[test]
    fn patterns_never_panic(atoms in prop::collection::vec(prop::sample::select(PATTERN_ATOMS), 0..12),
                            line in prop::sample::select(LINES), from in 0usize..64) {
        let pattern: String = atoms.concat();
        let Ok(p) = Pattern::compile(&pattern) else { return Ok(()); };
        let from = from.min(line.len());
        for m in [p.find(line, from), p.find_last(line, from), p.find_after(line, Some(from)), p.find_after(line, None)]
            .into_iter()
            .flatten()
        {
            prop_assert!(m.start <= m.end && m.end <= line.len(), "{pattern:?} in {line:?}: {m:?}");
            prop_assert!(line.is_char_boundary(m.start) && line.is_char_boundary(m.end), "{pattern:?} in {line:?}: {m:?}");
            for g in 0..10 {
                let _ = m.text(line, g);
            }
        }
        if let Some(m) = p.find(line, from) {
            prop_assert!(m.start >= from || pattern.contains("\\zs") || pattern.contains("\\@"), "{pattern:?}: {m:?}");
        }
    }
}

/// Pieces of patterns: atoms, classes, repeats, groups, lookarounds — and their malformed halves.
const PATTERN_ATOMS: &[&str] = &[
    "a", "ż", "😀", ".", "*", "\\+", "\\=", "\\?", "\\{2}", "\\{-}", "\\{,3}", "\\{1,", "[", "]",
    "[a-z]", "[^ ]", "[]a]", "\\(", "\\)", "\\%(", "\\|", "^", "$", "\\<", "\\>", "\\s", "\\w",
    "\\d", "\\u", "\\l", "\\c", "\\C", "\\zs", "\\ze", "\\@=", "\\@!", "\\@<=", "\\@<!", "\\&",
    "\\%[abc]", "\\v", "\\m", "\\M", "\\V", "\\", "\\n", "-", "e\u{301}", "\\t", "~", "\\1",
];

#[test]
fn a_key_of_each_kind_alone() {
    // Every single key on every line, from every caret position: no panic, a valid caret.
    for line in LINES {
        for k in KEYS {
            for (column, _) in line.char_indices().chain([(line.len(), ' ')]) {
                let mut f = Fixture::new(line);
                f.buffer.set_cursor(brulion_vim::Position::new(0, column));
                for key in keys_from_notation(k) {
                    type_key(&mut f.engine, &mut f.buffer, &mut f.shared, &key);
                }
                let c = f.buffer.cursor();
                assert!(
                    f.buffer.line(c.line).is_char_boundary(c.column),
                    "{k:?} on {line:?} at {column}"
                );
            }
        }
    }
    let _ = Key::default();
}

proptest! {
    /// After every key over clusters of several bytes (Polish, an emoji, a combining mark, a ZWJ
    /// sequence) the caret stands on a character boundary.
    #[test]
    fn caret_stays_on_a_character_boundary(keys in keys_strategy(), caret in 0usize..20) {
        let text = "ż😀e\u{301}👩\u{200D}💻x";
        let mut f = Fixture::new(text);
        let col = (0..=text.len()).filter(|&i| text.is_char_boundary(i)).nth(caret % 8).unwrap_or(0);
        f.buffer.set_cursor(brulion_vim::Position::new(0, col));
        for n in &keys {
            for k in keys_from_notation(n) {
                type_key(&mut f.engine, &mut f.buffer, &mut f.shared, &k);
                check_caret(&f.buffer, &format!("{keys:?} at {n:?}"))?;
            }
        }
    }
}
