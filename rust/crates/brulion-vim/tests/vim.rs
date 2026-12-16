//! The engine's tests, ported from tests/core/vim/tst_vim.cpp: key sequences on a TextBuffer → its
//! text and caret (the texts mark the caret with "|", before the character it is on).

mod common;
mod rows;

use brulion_vim::{
    Buffer, Engine, Key, Message, Mode, Position, Register, SelectionShape, Shared, TextBuffer,
    char_class, indentation_of, key, keys_from_notation, keys_to_notation, modifier, next_boundary,
    previous_boundary,
};
use common::{Fixture, dump, k, load, type_keys};
use std::cell::RefCell;
use std::rc::Rc;

/// Runs every row, then fails with all the rows that went wrong (not only the first).
fn check_rows<'a>(rows: impl Iterator<Item = (&'a str, String, String)>) {
    let mut failed = Vec::new();
    let mut total = 0;
    for (name, got, want) in rows {
        total += 1;
        if got != want {
            failed.push(format!("{name:?}: got {got:?}, want {want:?}"));
        }
    }
    assert!(
        failed.is_empty(),
        "{} of {total} rows failed:\n{}",
        failed.len(),
        failed.join("\n")
    );
}

#[test]
fn keys() {
    check_rows(rows::keys::KEYS.iter().map(|&(name, before, keys, after)| {
        let mut f = Fixture::new(before);
        let mut got = f.run(keys);
        if f.engine.mode() != Mode::Normal {
            got.push_str(&format!(" [mode {:?}]", f.engine.mode()));
        }
        if f.engine.command_line_active() {
            got.push_str(" [command line]");
        }
        if !f.engine.pending().is_empty() {
            got.push_str(&format!(" [pending {:?}]", f.engine.pending()));
        }
        (name, got, after.to_owned())
    }));
}

const MODES: &[(&str, &str, Mode, SelectionShape)] = &[
    ("i", "i", Mode::Insert, SelectionShape::None),
    ("a", "a", Mode::Insert, SelectionShape::None),
    ("o", "o", Mode::Insert, SelectionShape::None),
    ("cw", "cw", Mode::Insert, SelectionShape::None),
    ("R", "R", Mode::Replace, SelectionShape::None),
    ("v", "v", Mode::Visual, SelectionShape::Characters),
    ("vl", "vl", Mode::Visual, SelectionShape::Characters),
    ("V", "V", Mode::VisualLine, SelectionShape::Lines),
    ("vV", "vV", Mode::VisualLine, SelectionShape::Lines),
    ("v Esc", "v<Esc>", Mode::Normal, SelectionShape::None),
    ("i Esc", "i<Esc>", Mode::Normal, SelectionShape::None),
    ("V y", "Vy", Mode::Normal, SelectionShape::None),
    (
        "Esc in normal",
        "<Esc><Esc>",
        Mode::Normal,
        SelectionShape::None,
    ),
];

#[test]
fn modes() {
    for &(name, keys, mode, shape) in MODES {
        let mut f = Fixture::new("|zażółć gęślą\njaźń");
        f.run(keys);
        assert_eq!(f.engine.mode(), mode, "{name}");
        assert_eq!(f.buffer.mode(), mode, "{name}");
        assert_eq!(f.buffer.selection_shape(), shape, "{name}");
    }
}

#[test]
fn undo_grouping() {
    // One change of Vim is one undo step of the buffer.
    let mut f = Fixture::new("|foo bar baz");
    f.run("dw");
    assert_eq!(f.buffer.undo_steps(), 1);
    f.run("cwxyz<Esc>");
    assert_eq!(f.buffer.undo_steps(), 2); // the delete and the typing: one step
    f.run("ofirst<CR>second<Esc>");
    assert_eq!(f.buffer.undo_steps(), 3);
    f.run("3x");
    assert_eq!(f.buffer.undo_steps(), 4);
    f.run(":%s/a/A/g<CR>");
    assert_eq!(f.buffer.undo_steps(), 5);
    f.run("Vjd");
    assert_eq!(f.buffer.undo_steps(), 6);
    f.run("yy"); // no change
    assert_eq!(f.buffer.undo_steps(), 6);
    f.run("uuuuuu");
    assert_eq!(f.buffer.text(), "foo bar baz");
    assert_eq!(f.buffer.undo_steps(), 0);
    f.run("u");
    assert_eq!(f.engine.message(), Message::NothingToUndo);
    f.run("<C-r>");
    assert_eq!(f.buffer.text(), "bar baz");
    f.run("<C-r><C-r><C-r><C-r><C-r><C-r>");
    assert_eq!(f.engine.message(), Message::NothingToRedo);
}

#[test]
fn dot_repeat_across_counts() {
    // The count of . replaces the change's own.
    let mut f = Fixture::new("|a b c d e f g h");
    f.run("2dw");
    assert_eq!(f.dump(), "|c d e f g h");
    f.run(".");
    assert_eq!(f.dump(), "|e f g h");
    f.run("1.");
    assert_eq!(f.dump(), "|f g h");
    // A change in another buffer repeats here (Vim's last change is global).
    let mut other = TextBuffer::default();
    load(&mut other, "|x y z");
    let mut e2 = Engine::new();
    type_keys(&mut e2, &mut other, &mut f.shared, ".");
    assert_eq!(dump(&other), "|y z"); // the count of the last "." (1) stays
}

fn reg(text: &str, linewise: bool) -> Register {
    Register {
        text: text.into(),
        linewise,
        ..Register::default()
    }
}

#[test]
fn registers() {
    let mut s = Shared::default();
    s.yanked(None, &reg("a", true));
    assert_eq!(s.get(Some('0')).text, "a");
    assert_eq!(s.get(Some('"')).text, "a");
    s.deleted(None, &reg("x", false));
    assert_eq!(s.get(Some('-')).text, "x");
    assert_eq!(s.get(Some('1')).text, "");
    s.deleted(None, &reg("l1", true));
    s.deleted(None, &reg("l2", true));
    assert_eq!(s.get(Some('1')).text, "l2");
    assert_eq!(s.get(Some('2')).text, "l1");
    assert_eq!(s.get(Some('0')).text, "a"); // a delete leaves the yank register
    s.yanked(Some('q'), &reg("ą", false));
    s.yanked(Some('Q'), &reg("ę", false));
    assert_eq!(s.get(Some('q')).text, "ąę");
    assert_eq!(s.get(Some('Q')).text, "ąę");
    s.yanked(Some('Q'), &reg("line", true));
    assert_eq!(s.get(Some('q')).text, "ąę\nline");
    assert!(s.get(Some('q')).linewise);
    s.yanked(Some('_'), &reg("gone", false));
    assert!(s.get(Some('_')).is_empty());
    assert_eq!(s.get(Some('"')).text, "ąę\nline");
    assert!(Shared::is_register('a') && Shared::is_register('+') && Shared::is_register('.'));
    assert!(!Shared::is_register('!') && !Shared::is_register('ą') && !Shared::is_writable('.'));
    // A put from an empty register says so.
    let mut f = Fixture::new("|a");
    f.run("\"zp");
    assert_eq!(f.engine.message(), Message::RegisterEmpty);
    assert_eq!(f.engine.message_arg(), "z");
    assert_eq!(f.dump(), "|a");
}

#[test]
fn clipboard_register() {
    let clipboard = Rc::new(RefCell::new(String::new()));
    let mut f = Fixture::new("|zażółć\ngęślą");
    let (r, w) = (clipboard.clone(), clipboard.clone());
    f.shared.read_clipboard = Some(Box::new(move || r.borrow().clone()));
    f.shared.write_clipboard = Some(Box::new(move |t: &str| *w.borrow_mut() = t.to_owned()));
    f.run("\"+yy");
    assert_eq!(*clipboard.borrow(), "zażółć\n"); // linewise: with its line break
    f.run("\"+yiw");
    assert_eq!(*clipboard.borrow(), "zażółć");
    *clipboard.borrow_mut() = "jaźń".into();
    f.run("j0\"+P");
    assert_eq!(f.dump(), "zażółć\njaź|ńgęślą");
    *clipboard.borrow_mut() = "wiersz\r\n".into(); // a line from another program
    f.run("\"*p");
    assert_eq!(f.dump(), "zażółć\njaźńgęślą\n|wiersz");
    // The unnamed register is not the clipboard (Vim's default).
    f.run("yy");
    assert_eq!(*clipboard.borrow(), "wiersz\r\n");
}

#[test]
fn command_line() {
    let mut f = Fixture::new("|a\nb");
    f.run(":w<CR>");
    assert_eq!(f.buffer.saves, 1);
    assert_eq!(f.engine.message(), Message::Saved);
    f.run(":q<CR>");
    assert_eq!(f.buffer.quits, 1);
    assert!(!f.buffer.forced_quit);
    f.run(":q!<CR>");
    assert_eq!(f.buffer.quits, 2);
    assert!(f.buffer.forced_quit);
    f.run(":wq<CR>");
    assert_eq!(f.buffer.saves, 2);
    assert_eq!(f.buffer.quits, 3);
    f.run(":x<CR>");
    assert_eq!(f.buffer.saves, 3);
    assert_eq!(f.buffer.quits, 4);
    f.run("ZZ");
    assert_eq!(f.buffer.saves, 4);
    assert_eq!(f.buffer.quits, 5);
    f.run("ZQ");
    assert_eq!(f.buffer.saves, 4);
    assert_eq!(f.buffer.quits, 6);
    f.run(":write<CR>:quit<CR>");
    assert_eq!(f.buffer.saves, 5);
    assert_eq!(f.buffer.quits, 7);
    f.run(":nie-ma-takiej<CR>");
    assert_eq!(f.engine.message(), Message::NotAnEditorCommand);
    assert_eq!(f.engine.message_arg(), "nie-ma-takiej");
    f.run(":99<CR>");
    assert_eq!(f.engine.message(), Message::InvalidRange);
    f.run(":'q<CR>");
    assert_eq!(f.engine.message(), Message::MarkNotSet);
    assert_eq!(f.shared.last_command, "'q");
    assert_eq!(f.shared.get(Some(':')).text, "'q");
}

#[test]
fn substitute_messages() {
    let mut f = Fixture::new("|ab ab\nab\ncd");
    f.run(":%s/ab/x/g<CR>");
    assert_eq!(f.engine.message(), Message::Substituted);
    assert_eq!(f.engine.message_count(), 3);
    assert_eq!(f.engine.message_count2(), 2);
    f.run(":%s/zz/x/<CR>");
    assert_eq!(f.engine.message(), Message::PatternNotFound);
    assert_eq!(f.engine.message_arg(), "zz");
    f.run(":%s/x/y/gn<CR>");
    assert_eq!(f.engine.message(), Message::Substituted);
    assert_eq!(f.engine.message_count(), 3);
    assert_eq!(f.buffer.text(), "x x\nx\ncd");
}

const INVALID_PATTERNS: &[(&str, &str, &str)] = &[
    ("/", "/a\\(b<CR>", "\\( without \\)"),
    ("?", "?[b<CR>", "[ without ]"),
    ("/ ends in \\", "/a\\<CR>", "a pattern ends in \\"),
    ("? ends in \\", "?a\\<CR>", "a pattern ends in \\"),
    (":s", ":s/a\\(b/x/<CR>", "\\( without \\)"),
    (":%s with i", ":%s/b\\@>/x/i<CR>", "not supported: \\@>"),
    (":g", ":g/\\+a/d<CR>", "nothing to repeat"),
    (":v", ":v/a\\{x}/d<CR>", "\\{x} is no count"),
];

#[test]
fn invalid_patterns() {
    for &(name, keys, why) in INVALID_PATTERNS {
        let mut f = Fixture::new("|a(b\nc");
        f.run(keys);
        assert_eq!(f.engine.message(), Message::InvalidPattern, "{name}");
        assert_eq!(f.engine.message_arg(), why, "{name}");
        assert_eq!(f.dump(), "|a(b\nc", "{name}");
    }
}

#[test]
fn jump_list_limits() {
    // At most 100 places: of 104 jumps the four oldest are gone.
    let lines: Vec<String> = (1..=105).map(|i| i.to_string()).collect();
    let mut f = Fixture::new(&format!("|{}", lines.join("\n")));
    for i in 2..=105 {
        f.run(&format!(":{i}<CR>"));
    }
    f.run("104<C-o>");
    assert_eq!(f.buffer.cursor().line, 104); // (no such place)
    f.run("99<C-o>");
    assert_eq!(f.buffer.cursor().line, 5);
    // Another buffer starts its own list, as its marks.
    let mut other = TextBuffer::default();
    load(&mut other, "|x\ny");
    f.engine.buffer_changed(&mut f.buffer);
    f.engine.feed(
        &mut other,
        &mut f.shared,
        &k(key::A + 14, modifier::CONTROL, "\u{f}"),
    );
    assert_eq!(other.cursor().line, 0);
}

#[test]
fn global_messages() {
    let mut f = Fixture::new("|a\nb");
    f.run(":g a/d<CR>");
    assert_eq!(f.engine.message(), Message::NotAnEditorCommand);
    assert_eq!(f.engine.message_arg(), "a/d");
    f.run(":g/zz/d<CR>");
    assert_eq!(f.engine.message(), Message::PatternNotFound);
    assert_eq!(f.engine.message_arg(), "zz");
    assert_eq!(f.dump(), "|a\nb");
}

#[test]
fn marks() {
    let mut f = Fixture::new("|a\nb\nc\nd");
    f.run("jmbG");
    f.run("'b");
    assert_eq!(f.buffer.cursor().line, 1);
    f.run("G:'b,.d<CR>");
    assert_eq!(f.buffer.text(), "a");
    // `. — the last change.
    let mut g = Fixture::new("|abc\ndef");
    g.run("jlxgg`.");
    assert_eq!(g.buffer.cursor(), Position::new(1, 1));
}

#[test]
fn search_wraps() {
    let mut f = Fixture::new("a x\nb\n|c x");
    f.run("/x<CR>");
    assert_eq!(f.dump(), "a x\nb\nc |x");
    f.run("n");
    assert_eq!(f.dump(), "a |x\nb\nc x");
    assert_eq!(f.engine.message(), Message::SearchHitBottom);
    f.run("N");
    assert_eq!(f.dump(), "a x\nb\nc |x");
    assert_eq!(f.engine.message(), Message::SearchHitTop);
    f.run("/nic<CR>");
    assert_eq!(f.engine.message(), Message::PatternNotFound);
    assert_eq!(f.dump(), "a x\nb\nc |x");
    assert_eq!(f.shared.get(Some('/')).text, "nic");
    // A search typed after / says where it went round too.
    let mut h = Fixture::new("a x\n|b");
    h.run("/x<CR>");
    assert_eq!(h.engine.message(), Message::SearchHitBottom);
    assert_eq!(h.dump(), "a |x\nb");
    // A match on the caret's line says nothing; # on the only such word goes round to it.
    let mut g = Fixture::new("|a x y x");
    g.run("/x<CR>");
    assert_eq!(g.engine.message(), Message::None);
    g.run("n");
    assert_eq!(g.engine.message(), Message::None);
    assert_eq!(g.dump(), "a x y |x");
    g.run("0ww#");
    assert_eq!(g.engine.message(), Message::SearchHitTop);
    assert_eq!(g.dump(), "a x |y x");
    g.run("*");
    assert_eq!(g.engine.message(), Message::SearchHitBottom);
    assert_eq!(g.dump(), "a x |y x");
}

fn letter(c: u8) -> i32 {
    key::A + i32::from(c - b'A')
}

fn ctrl_key(c: u8, text: &str) -> Key {
    k(letter(c), modifier::CONTROL, text)
}

#[test]
fn keys_left_to_the_editor() {
    let mut f = Fixture::new("|a");
    // Shortcuts of the editor and the app stay theirs in normal mode.
    assert!(!f.feed(&Key::special(letter(b'Z'), modifier::CONTROL)));
    assert!(!f.feed(&Key::special(letter(b'C'), modifier::CONTROL)));
    assert!(!f.feed(&Key::special(letter(b'K'), modifier::CONTROL)));
    assert!(!f.feed(&Key::special(key::TAB, 0)));
    assert!(!f.feed(&Key::special(key::BACKTAB, modifier::SHIFT)));
    assert!(!f.feed(&Key::special(key::UP, modifier::ALT)));
    assert!(!f.feed(&Key::special(key::RETURN, modifier::CONTROL)));
    assert!(!f.feed(&Key::special(key::F1 + 1, 0)));
    assert!(!f.feed(&ctrl_key(b'E', "\u{5}")));
    assert!(!f.feed(&ctrl_key(b'W', "\u{17}"))); // (the command line's only)
    assert!(!f.feed(&k(letter(b'X'), modifier::ALT, "x")));
    // Vim's own: Ctrl+R, Ctrl+D, Ctrl+U, Ctrl+[, Esc; typed characters always.
    assert!(f.feed(&Key::special(letter(b'R'), modifier::CONTROL)));
    assert!(f.feed(&Key::special(letter(b'D'), modifier::CONTROL)));
    assert!(f.feed(&ctrl_key(b'A', "\u{1}"))); // a number: the editor's select all gives way
    assert!(f.feed(&ctrl_key(b'X', "\u{18}")));
    assert!(f.feed(&Key::special(key::BRACKET_LEFT, modifier::CONTROL)));
    assert!(f.feed(&ctrl_key(b'O', "\u{f}"))); // the jump list (quick switcher's key)
    assert!(f.feed(&ctrl_key(b'I', "\t"))); // (italic's key)
    assert!(f.feed(&Key::from_text("Q"))); // no command: taken all the same
    assert!(f.feed(&Key::special(key::ESCAPE, 0)));
    // Insert mode: only Esc.
    assert!(f.feed(&Key::from_text("i")));
    assert_eq!(f.engine.mode(), Mode::Insert);
    assert!(!f.feed(&Key::from_text("x")));
    assert!(!f.feed(&Key::special(key::RETURN, 0)));
    assert!(!f.feed(&Key::special(letter(b'R'), modifier::CONTROL)));
    assert!(!f.feed(&ctrl_key(b'A', "\u{1}")));
    assert!(!f.feed(&ctrl_key(b'X', "\u{18}")));
    assert!(!f.feed(&ctrl_key(b'V', "\u{16}"))); // (insert mode's paste)
    assert!(!f.engine.owns_control('R')); // none of them in insert mode
    assert!(!f.feed(&ctrl_key(b'O', "\u{f}")));
    assert!(!f.feed(&ctrl_key(b'I', "\t")));
    assert!(f.feed(&Key::special(key::ESCAPE, 0)));
    assert_eq!(f.engine.mode(), Mode::Normal);
    // Visual mode: Ctrl+O / Ctrl+I are the editor's (no jumps there).
    assert!(f.feed(&Key::from_text("v")));
    assert!(!f.feed(&ctrl_key(b'O', "\u{f}")));
    assert!(f.feed(&Key::special(key::ESCAPE, 0)));
    // Replace mode: Ctrl+V is the editor's paste.
    assert!(f.feed(&Key::from_text("R")));
    assert!(!f.feed(&ctrl_key(b'V', "\u{16}")));
    assert!(f.feed(&Key::special(key::ESCAPE, 0)));
    // Replace mode: Ctrl+A and Ctrl+X are the editor's too (select all, cut).
    assert!(f.feed(&Key::from_text("R")));
    assert!(!f.feed(&ctrl_key(b'A', "\u{1}")));
    assert!(!f.feed(&ctrl_key(b'X', "\u{18}")));
    assert!(f.feed(&Key::special(key::ESCAPE, 0)));
    assert_eq!(f.engine.mode(), Mode::Normal);
    // Shift+arrows select in the editor.
    assert!(!f.feed(&Key::special(key::DOWN, modifier::SHIFT)));
    // A modifier alone keeps what is pending (d, then Shift for G).
    let mut g = Fixture::new("a\n|b\nc");
    g.feed(&Key::from_text("d"));
    assert!(!g.feed(&Key::special(key::SHIFT, modifier::SHIFT)));
    assert!(!g.feed(&Key::special(key::ALT_GR, 0)));
    assert_eq!(g.engine.pending(), "d");
    g.feed(&k(letter(b'G'), modifier::SHIFT, "G"));
    assert_eq!(g.dump(), "|a");
}

#[test]
fn polish_layout_keys() {
    // AltGr on Windows arrives as Ctrl+Alt with the character: an argument like any other.
    let mut f = Fixture::new("|zażółć");
    f.feed(&Key::from_text("f"));
    f.feed(&k(letter(b'O'), modifier::CONTROL | modifier::ALT, "ó"));
    assert_eq!(f.dump(), "zaż|ółć");
    f.feed(&Key::from_text("r"));
    f.feed(&k(letter(b'L'), modifier::GROUP_SWITCH, "ł"));
    assert_eq!(f.dump(), "zaż|łłć");
    // ą is no command: nothing happens, nothing is typed.
    assert!(f.feed(&k(letter(b'A'), 0, "ą")));
    assert_eq!(f.dump(), "zaż|łłć");
    // Keypad digits are counts.
    f.feed(&k(0x32, modifier::KEYPAD, "2"));
    f.feed(&Key::from_text("x"));
    assert_eq!(f.dump(), "zaż|ć");
    // Shift with a character: the character's command (A, not a).
    f.feed(&k(letter(b'A'), modifier::SHIFT, "A"));
    assert_eq!(f.engine.mode(), Mode::Insert);
    assert_eq!(f.buffer.cursor(), Position::new(0, "zażć".len()));
}

#[test]
fn pending_and_command_line_text() {
    let mut f = Fixture::new("|a b");
    f.run("2d");
    assert_eq!(f.engine.pending(), "2d");
    f.run("<Esc>");
    assert_eq!(f.engine.pending(), "");
    f.run("\"a");
    assert_eq!(f.engine.pending(), "\"a");
    f.run("<Esc>");
    f.run(":s/ą/");
    assert!(f.engine.command_line_active());
    assert_eq!(f.engine.command_line(), ":s/ą/");
    f.run("<C-u>");
    assert_eq!(f.engine.command_line(), ":");
    f.run("abc def<C-w>");
    assert_eq!(f.engine.command_line(), ":abc ");
    f.run("<Esc>");
    assert!(!f.engine.command_line_active());
    f.run("/żółw");
    assert_eq!(f.engine.command_line(), "/żółw");
    f.run("<BS><BS><BS><BS>");
    assert_eq!(f.engine.command_line(), "/");
    f.run("<BS>");
    assert!(!f.engine.command_line_active());
    // Ctrl+W in the command line is the command line's, not the window's.
    f.run(":");
    assert!(f.feed(&Key::special(letter(b'W'), modifier::CONTROL)));
    f.run("<Esc>");
}

#[test]
fn read_only_buffer() {
    let mut f = Fixture::new("|abc\ndef");
    f.buffer.read_only = true;
    f.run("x");
    assert_eq!(f.engine.message(), Message::ReadOnly);
    f.run("dd");
    assert_eq!(f.buffer.text(), "abc\ndef");
    f.run("jw"); // moving is fine
    assert_eq!(f.buffer.cursor().line, 1);
    f.run("o");
    assert_eq!(f.engine.mode(), Mode::Normal);
    assert_eq!(f.engine.message(), Message::ReadOnly);
    f.run("<C-v>kld"); // a block's delete
    assert_eq!(f.engine.message(), Message::ReadOnly);
    assert_eq!(f.buffer.text(), "abc\ndef");
}

const BOUNDARIES: &[(&str, &str, &str, &str)] = &[
    ("empty buffer x", "|", "x", "|"),
    ("empty buffer dd", "|", "dd", "|"),
    ("empty buffer w", "|", "wbe", "|"),
    ("empty buffer p", "|", "yyp", "\n|"),
    ("empty buffer J", "|", "J", "|"),
    ("empty buffer %", "|", "%", "|"),
    ("empty buffer ip", "|", "dip", "|"),
    ("empty buffer :s", "|", ":s/a/b/<CR>", "|"),
    ("w at the end", "ab|c", "w", "ab|c"),
    ("b at the start", "|abc", "b", "|abc"),
    ("e at the end", "ab|c", "e", "ab|c"),
    ("G on the last line", "a\n|b", "G", "a\n|b"),
    ("dw on the last char", "ab|c", "dw", "a|b"),
    ("de at the end", "ab|c", "de", "a|b"),
    ("d} at the end", "|a\nb", "d}", "|"),
    ("dj on the last line", "a\n|b", "dj", "a\n|b"),
    ("dk on the first line", "|a\nb", "dk", "|a\nb"),
    ("dh at the start", "|ab", "dh", "|ab"),
    ("dl at the end", "a|b", "dl", "|a"),
    ("huge count", "|a b", "99999999w", "a |b"),
    ("huge count dd", "|a\nb", "99999dd", "|"),
    ("~ on empty", "a\n|", "~", "a\n|"),
    ("r on empty", "|", "rx", "|"),
    ("D on empty", "|\na", "D", "|\na"),
    ("A on empty", "|", "Ax<Esc>", "|x"),
    ("o at the end", "|a", "o<Esc>", "a\n|"),
    ("O at the start", "|a", "O<Esc>", "|\na"),
    ("V on the last line", "a\n|b", "Vjd", "|a"),
    ("Vk on the first", "|a\nb", "Vkd", "|b"),
    ("empty buffer C-a", "|", "<C-a><C-x>", "|"),
    ("empty buffer sentences", "|", ")(d)d(disdas", "|"),
    ("empty buffer H M L", "|", "HMLdHdL", "|"),
    (
        "empty buffer macros",
        "|",
        "qaxq@a@@:g/x/d<CR>:norm x<CR>",
        "|",
    ),
    ("sentences of a blank line", "|  ", ")(dis", "|"),
    ("a terminator alone", "|.", ")dis", "|"),
    ("huge count sentences", "|A. B.", "99999)99999(", "|A. B."),
    ("C-a huge count", "|1", "99999<C-a>", "10000|0"),
];

#[test]
fn boundaries() {
    check_rows(BOUNDARIES.iter().map(|&(name, before, keys, after)| {
        let mut f = Fixture::new(before);
        let mut got = f.run(keys);
        if f.engine.mode() != Mode::Normal {
            got.push_str(&format!(" [mode {:?}]", f.engine.mode()));
        }
        (name, got, after.to_owned())
    }));
}

/// Nothing of these may crash, leave a command pending or change the text.
const MALFORMED: &[(&str, &str)] = &[
    ("unknown", "QZgQzx!K"),
    ("operator Esc", "d<Esc>"),
    ("operator unknown", "dQ"),
    ("register unknown", "\"!p"),
    ("register Esc", "\"<Esc>"),
    ("f Esc", "f<Esc>"),
    ("r Esc", "r<Esc>"),
    ("m unknown", "m!"),
    ("text object unknown", "diq"),
    ("g unknown", "gq"),
    (":s unclosed", ":s/x<CR>"),
    (":s empty", ":s<CR>"),
    (":s///", ":s///<CR>"),
    (": range only comma", ":,<CR>"),
    (": bad range", ":5,1d<CR>"),
    (": letters", ":ąę<CR>"),
    (": marks", ":'x,'yd<CR>"),
    ("/ empty", "/<CR>"),
    ("? Esc", "?abc<Esc>"),
    ("counts only", "123<Esc>"),
    ("zero count", "0"),
    ("backtick unset", "`q'q"),
    ("dot nothing", "."),
    ("visual garbage", "vQ<Esc>"),
    ("q unknown", "q!"),
    ("@ unknown", "@!"),
    ("q Esc", "q<Esc>"),
    ("@ Esc", "@<Esc>"),
    ("@: nothing", "@:"),
    (":g unclosed", ":g/x<CR>"),
    (":g empty", ":g<CR>"),
    (":g bad delimiter", ":ga<CR>"),
    (":g without a pattern", ":g//d<CR>"),
    (":normal empty", ":norm<CR>"),
    (":normal unknown keys", ":norm QZgQzx!K<CR>"),
    ("is unknown in a visual", "visQ<Esc>"),
    ("g C-a without a number", "g<C-a>"),
    ("C-a on a word", "<C-a><C-x>"),
];

#[test]
fn malformed() {
    for &(name, keys) in MALFORMED {
        let mut f = Fixture::new("|zażółć gęślą\njaźń");
        f.run(keys);
        assert_eq!(f.buffer.text(), "zażółć gęślą\njaźń", "{name}");
        assert_eq!(f.engine.pending(), "", "{name}");
        assert!(!f.engine.command_line_active(), "{name}");
        assert_eq!(f.engine.mode(), Mode::Normal, "{name}");
    }
}

/// (name, before, the view's top, its lines, keys, after)
const VIEW_LINES: &[(&str, &str, usize, usize, &str, &str)] = &[
    (
        "H",
        "|a\n  b\nc\nd\ne\nf\ng\nh\ni\nj",
        2,
        5,
        "H",
        "a\n  b\n|c\nd\ne\nf\ng\nh\ni\nj",
    ),
    (
        "2H",
        "|a\n  b\nc\nd\ne\nf\ng\nh\ni\nj",
        2,
        5,
        "2H",
        "a\n  b\nc\n|d\ne\nf\ng\nh\ni\nj",
    ),
    (
        "3H",
        "|a\n  b\nc\nd\ne\nf\ng\nh\ni\nj",
        2,
        5,
        "3H",
        "a\n  b\nc\nd\n|e\nf\ng\nh\ni\nj",
    ),
    (
        "9H stops at the bottom",
        "|a\n  b\nc\nd\ne\nf\ng\nh\ni\nj",
        2,
        5,
        "9H",
        "a\n  b\nc\nd\ne\nf\n|g\nh\ni\nj",
    ),
    (
        "L",
        "|a\n  b\nc\nd\ne\nf\ng\nh\ni\nj",
        2,
        5,
        "L",
        "a\n  b\nc\nd\ne\nf\n|g\nh\ni\nj",
    ),
    (
        "2L",
        "|a\n  b\nc\nd\ne\nf\ng\nh\ni\nj",
        2,
        5,
        "2L",
        "a\n  b\nc\nd\ne\n|f\ng\nh\ni\nj",
    ),
    (
        "9L stops at the top",
        "|a\n  b\nc\nd\ne\nf\ng\nh\ni\nj",
        2,
        5,
        "9L",
        "a\n  b\n|c\nd\ne\nf\ng\nh\ni\nj",
    ),
    (
        "M",
        "|a\n  b\nc\nd\ne\nf\ng\nh\ni\nj",
        2,
        5,
        "M",
        "a\n  b\nc\nd\n|e\nf\ng\nh\ni\nj",
    ),
    (
        "M of an even view",
        "|a\n  b\nc\nd\ne\nf\ng\nh\ni\nj",
        2,
        4,
        "M",
        "a\n  b\nc\n|d\ne\nf\ng\nh\ni\nj",
    ),
    (
        "H goes to the first non-blank",
        "|a\n  b\nc\nd",
        1,
        3,
        "H",
        "a\n  |b\nc\nd",
    ),
    (
        "dH",
        "a\n  b\nc\nd\ne\n|f\ng\nh\ni\nj",
        2,
        5,
        "dH",
        "a\n  b\n|g\nh\ni\nj",
    ),
    (
        "dL",
        "a\n  b\n|c\nd\ne\nf\ng\nh\ni\nj",
        2,
        5,
        "dL",
        "a\n  b\n|h\ni\nj",
    ),
    (
        "dM",
        "a\n  b\n|c\nd\ne\nf\ng\nh\ni\nj",
        2,
        5,
        "dM",
        "a\n  b\n|f\ng\nh\ni\nj",
    ),
    (
        "H is a jump",
        "a\nb\n|c\nd\ne",
        0,
        5,
        "H``",
        "a\nb\n|c\nd\ne",
    ),
    ("L of a short text", "|a\nb\nc", 0, 20, "L", "a\nb\n|c"),
    (
        "M of a short text",
        "|a\nb\nc\nd",
        0,
        20,
        "M",
        "a\n|b\nc\nd",
    ),
    (
        "vLd",
        "a\n  b\n|c\nd\ne\nf\ng\nh\ni\nj",
        2,
        5,
        "vLd",
        "a\n  b\n|\nh\ni\nj",
    ),
    ("VHd", "a\nb\nc\n|d\ne", 1, 3, "VHd", "a\n|e"),
    ("yL P", "|a\nb\nc", 0, 2, "yLGp", "a\nb\nc\n|a\nb"),
    (
        "H after the view moved",
        "|a\nb\nc\nd\ne\nf",
        3,
        3,
        "H",
        "a\nb\nc\n|d\ne\nf",
    ),
];

#[test]
fn view_lines() {
    check_rows(
        VIEW_LINES
            .iter()
            .map(|&(name, before, top, page_lines, keys, after)| {
                let mut f = Fixture::new(before);
                f.buffer.set_page_lines(page_lines);
                f.buffer.set_view_top(top);
                let mut got = f.run(keys);
                if f.engine.mode() != Mode::Normal {
                    got.push_str(&format!(" [mode {:?}]", f.engine.mode()));
                }
                (name, got, after.to_owned())
            }),
    );
}

#[test]
fn macro_state() {
    let mut f = Fixture::new("|abc");
    assert_eq!(f.engine.recording_register(), None);
    f.run("qa");
    assert_eq!(f.engine.recording_register(), Some('a'));
    f.run("x");
    assert_eq!(f.engine.recording_register(), Some('a'));
    f.run("q");
    assert_eq!(f.engine.recording_register(), None);
    // The register holds the keys as text (the q that ended it is not in it).
    assert_eq!(f.shared.get(Some('a')).text, "x");
    assert!(!f.shared.get(Some('a')).linewise);
    // A macro of insert mode, with a special key and a "<".
    f.run("qbA<lt>b><CR><Esc>q");
    assert_eq!(f.shared.get(Some('b')).text, "A<lt>b><CR><Esc>");
    // The recorded keys run while the text is as recorded; edited as text, the text runs.
    f.run("gg");
    f.buffer.set_text("abc");
    f.buffer.set_cursor(Position::new(0, 0));
    f.run("@a");
    assert_eq!(f.dump(), "|bc");
    assert_eq!(f.shared.macro_keys('a').len(), 1);
    // Recording stops by itself when asked to (the setting went off): what was recorded stays.
    f.run("qcl");
    assert_eq!(f.engine.recording_register(), Some('c'));
    f.engine.stop_recording(&mut f.shared);
    assert_eq!(f.engine.recording_register(), None);
    assert_eq!(f.shared.get(Some('c')).text, "l");
    // Recording is not nested: q while recording stops, @ inside records the keys, not what they play.
    f.run("qd@aq");
    assert_eq!(f.shared.get(Some('d')).text, "@a");
    // A digit is a register too; the unnamed one is not.
    f.run("q1xq");
    assert_eq!(f.shared.get(Some('1')).text, "x");
    // The last macro and the count of @@.
    assert_eq!(f.shared.last_macro, Some('a'));
    assert_eq!(f.engine.pending(), "");
}

#[test]
fn macro_notation() {
    for n in [
        "dw",
        "ciwNowe<Esc>",
        ":s/a/b/<CR>",
        "<C-r>",
        "i<lt>b>",
        "<Left><Right><Up><Down><Home><End><PageUp><PageDown><Insert>",
        "<BS><Del><Tab><S-Tab>",
        "<C-[>",
        "<A-x>",
        "Zażółć gęślą",
        "<C-a>g<C-a>",
        "<lt><lt>",
        "",
    ] {
        assert_eq!(keys_to_notation(&keys_from_notation(n)), n);
    }
}

#[test]
fn macro_stops_when_it_never_ends() {
    let mut f = Fixture::new("|abc");
    // A macro that calls itself and never fails would never end: it is stopped.
    f.shared.recorded('a', &keys_from_notation("0@a"));
    f.run("@a");
    assert_eq!(f.engine.message(), Message::MacroStopped);
    assert_eq!(f.dump(), "|abc");
    assert_eq!(f.engine.mode(), Mode::Normal);
    assert_eq!(f.buffer.undo_steps(), 0);
    // The engine goes on as before.
    f.run("x");
    assert_eq!(f.dump(), "|bc");
    // A macro that fails stops the rest of its count at once.
    f.shared.recorded('b', &keys_from_notation("lx"));
    f.run("gg100@b");
    assert_eq!(f.dump(), "|b");
    // The register of another macro, deeper: @b inside @c runs where @c is.
    f.buffer.set_text("a b c d");
    f.shared.recorded('b', &keys_from_notation("dw"));
    f.shared.recorded('c', &keys_from_notation("@b@b"));
    f.run("gg@c");
    assert_eq!(f.dump(), "|c d");
    assert_eq!(f.buffer.undo_steps(), 1); // (set_text cleared the history; @c is one step)
}

#[test]
fn global_anchors_follow_lines() {
    // :g marks the lines first: a command that removes or adds lines does not shift the others.
    let mut f = Fixture::new("|h\nx1\nx2\nx3");
    f.run(":g/x/normal ggdd<CR>");
    assert_eq!(f.dump(), "|x3");
    let mut g = Fixture::new("|x1\ny\nx2");
    g.run(":g/x/normal yyp<CR>");
    assert_eq!(g.dump(), "x1\nx1\ny\nx2\n|x2");
    // The whole of it is one step of undo, and the register of the last delete is the last line's.
    let mut h = Fixture::new("|a1\nb\na2\nb");
    h.run(":g/a/d<CR>");
    assert_eq!(h.buffer.undo_steps(), 1);
    assert_eq!(h.shared.get(None).text, "a2");
    h.run("u");
    assert_eq!(h.buffer.text(), "a1\nb\na2\nb");
    // The message of a pattern that is nowhere.
    h.run(":g/zzz/d<CR>");
    assert_eq!(h.engine.message(), Message::PatternNotFound);
    assert_eq!(h.engine.message_arg(), "zzz");
}

#[test]
fn sentence_messages_and_jumps() {
    // ( and ) are jumps: `` goes back to where the last one started.
    let mut f = Fixture::new("|Ala. Ola. Ela.");
    f.run("))``");
    assert_eq!(f.dump(), "Ala. |Ola. Ela.");
    f.run("``");
    assert_eq!(f.dump(), "Ala. Ola. |Ela.");
}

#[test]
fn characters() {
    // Surrogate pairs (here: four UTF-8 bytes) and combining marks are one character to the caret.
    let mut f = Fixture::new("|😀x");
    f.run("l");
    assert_eq!(f.buffer.cursor().column, 4);
    f.run("0x");
    assert_eq!(f.buffer.text(), "x");
    let mut g = Fixture::new("|e\u{301}z"); // é as e + a combining acute
    g.run("l");
    assert_eq!(g.buffer.cursor().column, 3);
    g.run("0x");
    assert_eq!(g.buffer.text(), "z");
    assert_eq!(char_class('ż'), 2);
    assert_eq!(char_class('_'), 2);
    assert_eq!(char_class('-'), 1);
    assert_eq!(char_class('\u{A0}'), 0);
    assert_eq!(next_boundary("a😀b", 1), 5);
    assert_eq!(previous_boundary("a😀b", 5), 1);
    assert_eq!(indentation_of("\t  x"), "\t  ");
    // No-break spaces (Polish typography) are blanks to the word motions.
    let mut h = Fixture::new("|w\u{A0}domu");
    h.run("w");
    assert_eq!(h.buffer.cursor().column, 3);
}

/// Where the port gives another result than the C++ engine, or keeps one of its bugs on purpose
/// (docs/RUST.md "Ported before the bridge").
#[test]
fn known_differences() {
    // C++'s gi after an edit before the insert's end puts its caret inside a surrogate pair (and
    // types into it); here the caret stands before the character.
    let mut f = Fixture::new("😀 emoj|i");
    assert_eq!(f.run("^is{<Esc><Del>gi^<Esc>"), "s|^😀 emoji");
    // Kept as the C++ has it: % counts a bracket in column 0 of a following line twice (Vim goes
    // on to the last line).
    let mut g = Fixture::new("|(\n  (\n)\n)");
    assert_eq!(g.run("%"), "(\n  (\n|)\n)");
}

/// Runs `keys` on `text` on a thread with a small stack (as WebAssembly's): a recursion the engine
/// does not bound overflows it.
fn run_on_small_stack(text: &'static str, keys: &'static str) -> (String, Message, Mode) {
    std::thread::Builder::new()
        .stack_size(2 << 20)
        .spawn(move || {
            let mut f = Fixture::new(text);
            f.run(keys);
            (f.dump(), f.engine.message(), f.engine.mode())
        })
        .expect("thread")
        .join()
        .expect("the keys finish")
}

#[test]
fn normal_running_itself_stops() {
    // :normal @: runs the last command line, which is that :normal again (Vim: E192).
    let (text, message, mode) = run_on_small_stack("|zażółć", ":normal @:<CR>");
    assert_eq!(text, "|zażółć");
    assert_eq!(message, Message::MacroStopped);
    assert_eq!(mode, Mode::Normal);
}

#[test]
fn register_running_normal_of_itself_stops() {
    let (text, message, mode) = run_on_small_stack("|zażółć", "qa:normal @a<CR>q@a");
    assert_eq!(text, "|zażółć");
    assert_eq!(message, Message::MacroStopped);
    assert_eq!(mode, Mode::Normal);
}

#[test]
fn global_normal_running_itself_stops() {
    let (text, _, mode) = run_on_small_stack("|ą\nę\nż", ":g/./normal @:<CR>");
    assert_eq!(text, "|ą\nę\nż");
    assert_eq!(mode, Mode::Normal);
}

#[test]
fn counted_insert_is_linear() {
    let mut f = Fixture::new("|");
    let started = std::time::Instant::now();
    f.run("99999ihello<Esc>");
    let took = started.elapsed();
    assert_eq!(f.buffer.line(0).len(), 5 * 99_999);
    assert_eq!(f.buffer.cursor(), Position::new(0, 5 * 99_999 - 1));
    assert!(took.as_secs_f64() < 1.0, "99999ihello<Esc> took {took:?}");
}

#[test]
fn viw_from_combining_mark_does_not_grow_backward() {
    // When the buffer cursor starts on a combining mark (e.g. from host cursor placement),
    // pressing `v` clamps the caret to the base character while anchor stays on the mark;
    // both refer to the same grapheme, so `viw` must select the word instead of growing left.
    let mut f = Fixture::new("x a\u{301}|b");
    f.buffer.set_cursor(Position::new(0, 3)); // byte offset of `\u{301}` inside `a\u{301}b`
    f.run("viwy");
    assert_eq!(f.shared.get(None).text, "a\u{301}b");
    assert_eq!(f.buffer.cursor(), Position::new(0, 2));
}
