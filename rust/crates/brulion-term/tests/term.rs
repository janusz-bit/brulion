//! The terminal emulator (ported from tests/core/term/tst_term.cpp): sequences of vttest's basics
//! and what programs send — cursor motion, wrapping at the last column with the pending wrap,
//! erasing, inserting and deleting characters and lines, scroll regions, the alternate screen and
//! its restore, wide characters at the edge, combining marks, SGR in every colour form, the replies
//! to DSR / DA / DECRQM, OSC titles, working directories and hyperlinks, OSC 52 ignored, UTF-8 split
//! across reads and invalid bytes, very long and very large parameters, resizing, the scrollback
//! and which rows changed.

use brulion_term::{
    Cell, Color, CursorShape, Event, MouseTracking, Screen, Terminal, attr, char_width,
    logical_line,
};

/// The screen's rows without the empty ones at the end.
fn rows_of(s: &Screen) -> Vec<String> {
    let mut out: Vec<String> = (0..s.rows()).map(|r| s.line(r).trimmed_text()).collect();
    while out.last().is_some_and(String::is_empty) {
        out.pop();
    }
    out
}

/// A terminal that collects its events.
struct Term {
    t: Terminal,
    replies: Vec<u8>,
    titles: usize,
    cwds: usize,
    bells: usize,
    modes_changed: usize,
}

impl Term {
    fn new(columns: i32, rows: i32) -> Self {
        Self::with_scrollback(columns, rows, 5000)
    }
    fn with_scrollback(columns: i32, rows: i32, scrollback: i32) -> Self {
        Term {
            t: Terminal::new(columns, rows, scrollback),
            replies: Vec::new(),
            titles: 0,
            cwds: 0,
            bells: 0,
            modes_changed: 0,
        }
    }
    fn feed(&mut self, data: impl AsRef<[u8]>) -> &mut Self {
        self.t.feed(data.as_ref());
        for e in self.t.take_events() {
            match e {
                Event::Reply(r) => self.replies.extend(r),
                Event::TitleChanged(_) => self.titles += 1,
                Event::WorkingDirectoryChanged(_) => self.cwds += 1,
                Event::Bell => self.bells += 1,
                Event::ModesChanged => self.modes_changed += 1,
            }
        }
        self
    }
    fn screen(&self) -> &Screen {
        self.t.screen()
    }
    fn cell(&self, row: usize, column: usize) -> Cell {
        self.t.screen().line(row).cells[column]
    }
}

/// (name, columns, rows, input, rows expected, cursor row, cursor column)
type SequenceRow = (
    &'static str,
    i32,
    i32,
    &'static [u8],
    &'static [&'static str],
    usize,
    usize,
);

const SEQUENCES: &[SequenceRow] = &[
    ("plain", 80, 24, b"hello", &["hello"], 0, 5),
    ("CR LF", 80, 24, b"a\x0d\x0ab", &["a", "b"], 1, 1),
    ("LF keeps the column", 80, 24, b"a\x0ab", &["a", " b"], 1, 2),
    ("VT and FF are LF", 80, 24, b"a\x0b\x0c", &["a"], 2, 1),
    (
        "wrap at the last column",
        5,
        3,
        b"abcdef",
        &["abcde", "f"],
        1,
        1,
    ),
    (
        "CR LF after the last column",
        5,
        3,
        b"abcde\x0d\x0af",
        &["abcde", "f"],
        1,
        1,
    ),
    ("no autowrap", 5, 3, b"\x1b[?7labcdefg", &["abcdg"], 0, 4),
    ("backspace", 80, 24, b"abc\x08\x08X", &["aXc"], 0, 2),
    ("backspace at column 0", 80, 24, b"\x08X", &["X"], 0, 1),
    ("tab", 80, 24, b"a\x09b", &["a       b"], 0, 9),
    (
        "tab stops at the end",
        10,
        2,
        b"\x09\x09\x09X",
        &["         X"],
        0,
        9,
    ),
    ("CUP", 80, 24, b"\x1b[2;3HX", &["", "  X"], 1, 3),
    ("CUP home", 80, 24, b"abc\x1b[HX", &["Xbc"], 0, 1),
    ("CUP 0;0 is home", 80, 24, b"abc\x1b[0;0HX", &["Xbc"], 0, 1),
    (
        "CUP clamped",
        10,
        5,
        b"\x1b[99;99HX",
        &["", "", "", "", "         X"],
        4,
        9,
    ),
    ("HVP", 80, 24, b"\x1b[3;2fX", &["", "", " X"], 2, 2),
    (
        "CUU CUD CUF CUB",
        80,
        24,
        b"\x1b[5;5H\x1b[2A\x1b[3D\x1b[1B\x1b[2CX",
        &["", "", "", "   X"],
        3,
        4,
    ),
    ("CUU stops at row 0", 80, 24, b"\x1b[9AX", &["X"], 0, 1),
    (
        "CNL CPL",
        80,
        24,
        b"abc\x1b[2EX\x1b[1FY",
        &["abc", "Y", "X"],
        1,
        1,
    ),
    (
        "CHA VPA",
        80,
        24,
        b"\x1b[3d\x1b[4GX",
        &["", "", "   X"],
        2,
        4,
    ),
    (
        "HPA HPR VPR",
        80,
        24,
        b"\x1b[3`\x1b[2a\x1b[e\x1b[2eX",
        &["", "", "", "    X"],
        3,
        5,
    ),
    ("ED 2", 80, 24, b"abc\x0d\x0adef\x1b[2J", &[], 1, 3),
    (
        "ED 0",
        80,
        24,
        b"abc\x0d\x0adef\x1b[1;2H\x1b[J",
        &["a"],
        0,
        1,
    ),
    (
        "ED 1",
        80,
        24,
        b"abc\x0d\x0adef\x0d\x0aghi\x1b[2;2H\x1b[1J",
        &["", "  f", "ghi"],
        1,
        1,
    ),
    ("EL 0", 80, 24, b"abcdef\x1b[1;3H\x1b[K", &["ab"], 0, 2),
    ("EL 1", 80, 24, b"abcdef\x1b[1;3H\x1b[1K", &["   def"], 0, 2),
    ("EL 2", 80, 24, b"abcdef\x1b[1;3H\x1b[2K", &[], 0, 2),
    (
        "ICH",
        80,
        24,
        b"abcdef\x1b[1;3H\x1b[2@",
        &["ab  cdef"],
        0,
        2,
    ),
    (
        "ICH pushes off the end",
        6,
        2,
        b"abcdef\x1b[1;3H\x1b[2@",
        &["ab  cd"],
        0,
        2,
    ),
    ("DCH", 80, 24, b"abcdef\x1b[1;2H\x1b[2P", &["adef"], 0, 1),
    (
        "DCH beyond the end",
        10,
        2,
        b"abcdef\x1b[1;2H\x1b[99P",
        &["a"],
        0,
        1,
    ),
    ("ECH", 80, 24, b"abcdef\x1b[1;2H\x1b[2X", &["a  def"], 0, 1),
    (
        "IL",
        80,
        4,
        b"a\x0d\x0ab\x0d\x0ac\x1b[2;1H\x1b[L",
        &["a", "", "b", "c"],
        1,
        0,
    ),
    (
        "IL drops the bottom",
        80,
        3,
        b"a\x0d\x0ab\x0d\x0ac\x1b[1;1H\x1b[2L",
        &["", "", "a"],
        0,
        0,
    ),
    (
        "DL",
        80,
        4,
        b"a\x0d\x0ab\x0d\x0ac\x1b[1;1H\x1b[M",
        &["b", "c"],
        0,
        0,
    ),
    ("SU", 80, 3, b"a\x0d\x0ab\x0d\x0ac\x1b[S", &["b", "c"], 2, 1),
    ("SD", 80, 3, b"a\x0d\x0ab\x1b[T", &["", "a", "b"], 1, 1),
    (
        "IND scrolls at the bottom",
        80,
        2,
        b"a\x0d\x0ab\x1bDc",
        &["b", " c"],
        1,
        2,
    ),
    ("NEL", 80, 3, b"a\x1bEb", &["a", "b"], 1, 1),
    ("RI at the top", 80, 3, b"a\x1b[H\x1bM", &["", "a"], 0, 0),
    (
        "DECSC DECRC",
        80,
        24,
        b"\x1b[3;3H\x1b7\x1b[HX\x1b8Y",
        &["X", "", "  Y"],
        2,
        3,
    ),
    (
        "SCOSC SCORC",
        80,
        24,
        b"\x1b[2;2H\x1b[s\x1b[HX\x1b[uY",
        &["X", " Y"],
        1,
        2,
    ),
    ("DECRC without DECSC", 80, 24, b"abc\x1b8X", &["Xbc"], 0, 1),
    ("DECALN", 3, 2, b"\x1b#8", &["EEE", "EEE"], 0, 0),
    (
        "DEC special graphics",
        80,
        24,
        b"\x1b(0lqk\x1b(Bq",
        &["┌─┐q"],
        0,
        4,
    ),
    (
        "SO SI with G1",
        80,
        24,
        b"\x1b)0a\x0eq\x0fq",
        &["a─q"],
        0,
        3,
    ),
    ("REP", 80, 24, b"a\x1b[3b", &["aaaa"], 0, 4),
    (
        "insert mode",
        80,
        24,
        b"abc\x1b[1;1H\x1b[4hX\x1b[4lY",
        &["XYbc"],
        0,
        2,
    ),
    ("LNM", 80, 24, b"\x1b[20ha\x0ab", &["a", "b"], 1, 1),
    (
        "origin mode",
        80,
        6,
        b"\x1b[2;4r\x1b[?6h\x1b[HX\x1b[9;1HY",
        &["", "X", "", "Y"],
        3,
        1,
    ),
    (
        "tab stops: TBC, HTS",
        80,
        24,
        b"\x1b[3g\x1b[1;5H\x1bH\x1b[1;1H\x09X",
        &["    X"],
        0,
        5,
    ),
    ("CHT", 80, 24, b"\x1b[2IX", &["                X"], 0, 17),
    (
        "CBT",
        80,
        24,
        b"\x1b[1;20H\x1b[ZX",
        &["                X"],
        0,
        17,
    ),
    (
        "CAN cancels a sequence",
        80,
        24,
        b"\x1b[3\x181mX",
        &["1mX"],
        0,
        3,
    ),
    (
        "SUB cancels a sequence",
        80,
        24,
        b"\x1b[3\x1a1mX",
        &["1mX"],
        0,
        3,
    ),
    (
        "ESC restarts a sequence",
        80,
        24,
        b"\x1b[3\x1b[2CX",
        &["  X"],
        0,
        3,
    ),
    (
        "C0 inside CSI is executed",
        80,
        24,
        b"ab\x1b[\x0d2CX",
        &["abX"],
        0,
        3,
    ),
    ("DEL ignored", 80, 24, b"a\x7fb", &["ab"], 0, 2),
    (
        "unknown CSI ignored",
        80,
        24,
        b"a\x1b[?99999zb\x1b[>5;1ub",
        &["abb"],
        0,
        3,
    ),
    (
        "DCS consumed",
        80,
        24,
        b"a\x1bP+q544e\x1b\\b",
        &["ab"],
        0,
        2,
    ),
    (
        "APC PM SOS consumed",
        80,
        24,
        b"a\x1b_Gx=1;AAAA\x1b\\b\x1b^pm\x1b\\c\x1bXsos\x1b\\d",
        &["abcd"],
        0,
        4,
    ),
    (
        "OSC consumed with BEL",
        80,
        24,
        b"a\x1b]0;title\x07b",
        &["ab"],
        0,
        2,
    ),
    (
        "OSC consumed with ST",
        80,
        24,
        b"a\x1b]2;title\x1b\\b",
        &["ab"],
        0,
        2,
    ),
    (
        "zero parameters are defaults",
        80,
        24,
        b"\x1b[3;3H\x1b[0A\x1b[0DX",
        &["", " X"],
        1,
        2,
    ),
    (
        "huge parameters saturate",
        10,
        5,
        b"\x1b[99999999999999999999B\x1b[99999999999999999999CX",
        &["", "", "", "", "         X"],
        4,
        9,
    ),
    (
        "DECSTBM homes the cursor",
        80,
        5,
        b"abc\x1b[2;3rX",
        &["Xbc"],
        0,
        1,
    ),
    (
        "invalid DECSTBM ignored",
        80,
        5,
        b"\x1b[2;2H\x1b[3;2rX",
        &["", " X"],
        1,
        2,
    ),
];

#[test]
fn sequences() {
    for &(name, columns, rows, input, expected, cursor_row, cursor_column) in SEQUENCES {
        let mut term = Term::new(columns, rows);
        term.feed(input);
        assert_eq!(rows_of(term.screen()), expected, "{name}");
        assert_eq!(term.screen().cursor_row(), cursor_row, "{name}");
        assert_eq!(term.screen().cursor_column(), cursor_column, "{name}");
        for row in 0..rows as usize {
            assert_eq!(
                term.screen().line(row).cells.len(),
                columns as usize,
                "{name}"
            );
        }
    }
}

#[test]
fn pending_wrap() {
    let mut term = Term::new(5, 3);
    term.feed("abcde");
    assert_eq!(term.screen().cursor_column(), 4);
    assert!(term.screen().pending_wrap());
    assert!(!term.screen().line(0).wrapped);
    // A cursor motion cancels the wrap: the next character overwrites the last column.
    term.feed("\x1b[1CX");
    assert_eq!(rows_of(term.screen()), ["abcdX"]);
    assert!(term.screen().pending_wrap());
    term.feed("Y");
    assert_eq!(rows_of(term.screen()), ["abcdX", "Y"]);
    assert!(term.screen().line(0).wrapped);
    assert!(!term.screen().pending_wrap());

    // Wrapping at the bottom scrolls.
    let mut bottom = Term::new(3, 2);
    bottom.feed("abcdefg");
    assert_eq!(rows_of(bottom.screen()), ["def", "g"]);
    assert_eq!(bottom.screen().history_size(), 1);
    assert_eq!(bottom.screen().line_text(-1), "abc");
    assert!(bottom.screen().history_line(0).wrapped);

    // DECAWM off then on: no pending wrap is left.
    let mut toggled = Term::new(3, 2);
    toggled.feed("abc\x1b[?7l\x1b[?7hd");
    assert_eq!(rows_of(toggled.screen()), ["abd"]);
}

#[test]
fn wide_characters() {
    let mut term = Term::new(10, 3);
    term.feed("中文!");
    assert_eq!(term.screen().cursor_column(), 5);
    assert!(term.cell(0, 0).is_wide());
    assert!(term.cell(0, 1).is_wide_tail());
    assert_eq!(term.cell(0, 2).ch, '文');
    assert_eq!(term.cell(0, 4).ch, '!');
    assert_eq!(term.screen().line(0).trimmed_text(), "中文!");

    // At the last column a wide character wraps first; the column it leaves stays blank.
    let mut edge = Term::new(5, 3);
    edge.feed("abcd中");
    assert_eq!(rows_of(edge.screen()), ["abcd", "中"]);
    assert!(edge.screen().line(0).wrapped);
    assert_eq!(edge.screen().cursor_row(), 1);
    assert_eq!(edge.screen().cursor_column(), 2);

    // Without autowrap it lands on the last two columns.
    let mut no_wrap = Term::new(5, 3);
    no_wrap.feed("\x1b[?7labcd中");
    assert_eq!(rows_of(no_wrap.screen()), ["abc中"]);

    // Overwriting either half blanks the other one.
    let mut half = Term::new(10, 2);
    half.feed("中文\x1b[1;2HX\x1b[1;3HY");
    assert_eq!(half.screen().line(0).trimmed_text(), " XY");
    assert!(!half.cell(0, 0).is_wide());
    assert!(!half.cell(0, 3).is_wide_tail());

    // An emoji with an emoji presentation is wide; on a one-column screen it takes one column.
    let mut emoji = Term::new(10, 2);
    emoji.feed("😀x");
    assert_eq!(emoji.screen().cursor_column(), 3);
    let mut narrow = Term::new(1, 2);
    narrow.feed("中");
    assert_eq!(narrow.cell(0, 0).ch, '中');
    assert!(!narrow.cell(0, 0).is_wide());

    // Erasing or deleting half of one, and inserting inside one, leave no half behind.
    let mut edit = Term::new(10, 2);
    edit.feed("a中b\x1b[1;3H\x1b[@");
    assert_eq!(edit.screen().line(0).trimmed_text(), "a   b");
    for column in 0..10 {
        assert!(!edit.cell(0, column).is_wide_tail());
        assert!(!edit.cell(0, column).is_wide());
    }
    let mut erased = Term::new(10, 2);
    erased.feed("a中b\x1b[1;3H\x1b[1K");
    assert_eq!(erased.screen().line(0).trimmed_text(), "   b");
    let mut deleted = Term::new(10, 2);
    deleted.feed("a中b\x1b[1;2H\x1b[P");
    assert_eq!(deleted.screen().line(0).trimmed_text(), "a b");
}

/// UTF-16 units of `s` (the C++ screen counts clusters in them).
fn units(s: &str) -> usize {
    s.encode_utf16().count()
}

#[test]
fn combining_marks() {
    let mut term = Term::new(10, 2);
    // e + COMBINING ACUTE ACCENT: one cell.
    term.feed("e\u{301}x");
    assert_eq!(term.screen().cursor_column(), 2);
    assert_eq!(term.screen().line(0).cell_text(0), "e\u{301}");
    assert_eq!(term.screen().line(0).trimmed_text(), "e\u{301}x");
    // At the last column (the pending wrap) the mark joins that column.
    let mut edge = Term::new(3, 2);
    edge.feed("abc\u{301}");
    assert_eq!(edge.screen().line(0).cell_text(2), "c\u{301}");
    assert_eq!(edge.screen().cursor_row(), 0);
    // After a wide character it joins the character, not its right half.
    let mut wide = Term::new(10, 2);
    wide.feed("中\u{301}");
    assert_eq!(wide.screen().line(0).cell_text(0), "中\u{301}");
    // ZERO WIDTH JOINER and VARIATION SELECTOR-16 join too.
    let mut joined = Term::new(10, 2);
    joined.feed("\u{2764}\u{fe0f}!");
    assert_eq!(joined.screen().cursor_column(), 2);
    // Nothing before it: dropped.
    let mut alone = Term::new(10, 2);
    alone.feed("\u{301}a");
    assert_eq!(alone.screen().line(0).trimmed_text(), "a");
    // A flood of marks stays bounded.
    let mut flood = Term::new(10, 2);
    let mut marks = String::from("a");
    for _ in 0..10000 {
        marks.push('\u{301}');
    }
    flood.feed(marks);
    assert!(units(&flood.screen().line(0).cell_text(0)) <= 32);
    // Overwriting the cell drops its cluster.
    flood.feed("\rb");
    assert_eq!(flood.screen().line(0).cell_text(0), "b");
    assert!(flood.screen().line(0).clusters.is_empty());
}

// Mode 2027 (grapheme clusters, as kitty, WezTerm and foot have it): emoji joined by ZERO WIDTH
// JOINER, a flag's two regional indicators and a skin tone take the cells of one character; off (the
// default, as wcwidth() counts them) each takes its own. DECRQM says which.
#[test]
fn grapheme_clusters() {
    let family = "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}";
    let flags = "\u{1F1F5}\u{1F1F1}\u{1F1E9}\u{1F1EA}";
    let thumb = "\u{1F44D}\u{1F3FD}";
    let mut off = Term::new(20, 2);
    off.feed(family);
    assert_eq!(off.screen().cursor_column(), 6);
    off.feed("\x1b[?2027$p");
    assert_eq!(off.replies, b"\x1b[?2027;2$y");
    let mut on = Term::new(20, 4);
    on.feed("\x1b[?2027h\x1b[?2027$p");
    assert_eq!(on.replies, b"\x1b[?2027;1$y");
    on.feed(format!("{family}!"));
    assert_eq!(on.screen().cursor_column(), 3);
    assert_eq!(on.screen().line(0).cell_text(0), family);
    assert_eq!(on.screen().line(0).cell_text(2), "!");
    // Two flags: two characters of two cells each.
    on.feed(format!("\r\n{flags}"));
    assert_eq!(on.screen().cursor_column(), 4);
    assert_eq!(on.screen().line(1).cell_text(0), "\u{1F1F5}\u{1F1F1}");
    assert_eq!(on.screen().line(1).cell_text(2), "\u{1F1E9}\u{1F1EA}");
    // A skin tone after an emoji joins it; a ZWJ before plain text does not take it.
    on.feed(format!("\r\n{thumb}\u{200D}a"));
    assert_eq!(on.screen().cursor_column(), 3);
    assert_eq!(on.screen().line(2).cell_text(2), "a");
    // Off again: as wcwidth() counts.
    on.feed(format!("\x1b[?2027l\r\n{family}"));
    assert_eq!(on.screen().cursor_column(), 6);
    // A reset turns it off, and forgets a ZWJ before it.
    let mut reset = Term::new(20, 2);
    reset.feed("\x1b[?2027h\u{1F600}\u{200D}\x1bc\x1b[?2027h\u{1F600}");
    assert_eq!(reset.screen().cursor_column(), 2);
    reset.feed("\x1bc");
    reset.feed(family);
    assert_eq!(reset.screen().cursor_column(), 6);
}

// The edges of what mode 2027 joins: emoji after a ZWJ (the pictographic blocks), skin tones,
// regional indicators; a reset turns the mode off and forgets the ZWJ before it.
#[test]
fn grapheme_cluster_edges() {
    let zwj = 0x200D;
    let mut rows: Vec<(String, u32, u32, bool)> = Vec::new();
    for cp in [
        0x1F000, 0x1FAFF, 0x2600, 0x27BF, 0x2300, 0x23FF, 0x2B00, 0x2BFF,
    ] {
        rows.push((format!("ZWJ U+{cp:04X}"), zwj, cp, true));
    }
    for cp in [
        0x1EFFF, 0x1FB00, 0x25FF, 0x27C0, 0x22FF, 0x2400, 0x2AFF, 0x2C00,
    ] {
        rows.push((format!("ZWJ U+{cp:04X}"), zwj, cp, false));
    }
    for cp in [0x1F3FB, 0x1F3FF] {
        rows.push((format!("skin U+{cp:04X}"), 0x1F600, cp, true));
    }
    for cp in [0x1F3FA, 0x1F400] {
        rows.push((format!("no skin U+{cp:04X}"), 0x1F600, cp, false));
    }
    rows.push(("skin after a letter".into(), u32::from('a'), 0x1F3FB, false));
    for cp in [0x1F1E6, 0x1F1FF] {
        rows.push((format!("flag U+{cp:04X}"), 0x1F1E6, cp, true));
    }
    rows.push(("no flag".into(), 0x1F1E5, 0x1F1E6, false));
    assert_eq!(rows.len(), 24);
    for (name, before, cp, joins) in rows {
        let mut term = Term::new(20, 2);
        let c = char::from_u32(cp).unwrap();
        // (A base emoji first, so a ZWJ has something to join.)
        if before == zwj {
            term.feed(format!("\x1b[?2027h\u{1F600}\u{200D}{c}"));
        } else {
            term.feed(format!("\x1b[?2027h{}{c}", char::from_u32(before).unwrap()));
        }
        assert_eq!(
            term.screen().line(0).cell_text(0).contains(c),
            joins,
            "{name}"
        );
    }
}

#[test]
fn polish_text() {
    let mut term = Term::new(80, 3);
    let text = "zażółć gęślą jaźń";
    term.feed(text);
    assert_eq!(term.screen().line(0).trimmed_text(), text);
    assert_eq!(term.screen().cursor_column(), text.chars().count());
    term.feed("\r\n\x1b[1;32mZAŻÓŁĆ\x1b[0m GĘŚLĄ JAŹŃ");
    assert_eq!(term.screen().line(1).trimmed_text(), "ZAŻÓŁĆ GĘŚLĄ JAŹŃ");
    assert_eq!(term.cell(1, 0).fg, Color::indexed(2));
    assert!(term.cell(1, 0).attrs & attr::BOLD != 0);
    assert!(term.cell(1, 7).attrs & attr::BOLD == 0);
    // Polish in a narrow screen wraps by characters, not bytes.
    let mut narrow = Term::new(5, 4);
    narrow.feed(text);
    assert_eq!(rows_of(narrow.screen()), ["zażół", "ć gęś", "lą ja", "źń"]);
}

const SGR: &[(&str, &[u8], Color, Color, u16)] = &[
    (
        "reset",
        b"\x1b[1;31m\x1b[m",
        Color::DEFAULT,
        Color::DEFAULT,
        0,
    ),
    (
        "bold red",
        b"\x1b[1;31m",
        Color::indexed(1),
        Color::DEFAULT,
        attr::BOLD,
    ),
    (
        "bright",
        b"\x1b[92;103m",
        Color::indexed(10),
        Color::indexed(11),
        0,
    ),
    (
        "256 with ;",
        b"\x1b[38;5;200;48;5;17m",
        Color::indexed(200),
        Color::indexed(17),
        0,
    ),
    (
        "256 with :",
        b"\x1b[38:5:200m",
        Color::indexed(200),
        Color::DEFAULT,
        0,
    ),
    (
        "RGB with ;",
        b"\x1b[38;2;10;20;30m",
        Color::rgb(10, 20, 30),
        Color::DEFAULT,
        0,
    ),
    (
        "RGB with : and colour space",
        b"\x1b[48:2::10:20:30m",
        Color::DEFAULT,
        Color::rgb(10, 20, 30),
        0,
    ),
    (
        "RGB with : without colour space",
        b"\x1b[48:2:10:20:30m",
        Color::DEFAULT,
        Color::rgb(10, 20, 30),
        0,
    ),
    (
        "RGB then more",
        b"\x1b[38;2;1;2;3;1;4m",
        Color::rgb(1, 2, 3),
        Color::DEFAULT,
        attr::BOLD | attr::UNDERLINE,
    ),
    (
        "RGB out of range ignored",
        b"\x1b[38;2;1;2;300m",
        Color::DEFAULT,
        Color::DEFAULT,
        0,
    ),
    (
        "truncated 38",
        b"\x1b[1;38;5m",
        Color::DEFAULT,
        Color::DEFAULT,
        attr::BOLD,
    ),
    (
        "all attributes",
        b"\x1b[1;2;3;4;5;7;8;9;53m",
        Color::DEFAULT,
        Color::DEFAULT,
        attr::BOLD
            | attr::DIM
            | attr::ITALIC
            | attr::UNDERLINE
            | attr::BLINK
            | attr::INVERSE
            | attr::INVISIBLE
            | attr::STRIKETHROUGH
            | attr::OVERLINE,
    ),
    (
        "attributes off",
        b"\x1b[1;2;3;4;5;7;8;9;53m\x1b[22;23;24;25;27;28;29;55m",
        Color::DEFAULT,
        Color::DEFAULT,
        0,
    ),
    (
        "double underline",
        b"\x1b[21m",
        Color::DEFAULT,
        Color::DEFAULT,
        attr::DOUBLE_UNDERLINE,
    ),
    (
        "underline styles",
        b"\x1b[4:2m",
        Color::DEFAULT,
        Color::DEFAULT,
        attr::DOUBLE_UNDERLINE,
    ),
    (
        "curly underline",
        b"\x1b[4:3m",
        Color::DEFAULT,
        Color::DEFAULT,
        attr::UNDERLINE,
    ),
    (
        "underline off by style",
        b"\x1b[4m\x1b[4:0m",
        Color::DEFAULT,
        Color::DEFAULT,
        0,
    ),
    (
        "underline colour skipped",
        b"\x1b[58;2;1;2;3;1m",
        Color::DEFAULT,
        Color::DEFAULT,
        attr::BOLD,
    ),
    (
        "default colours",
        b"\x1b[31;41m\x1b[39;49m",
        Color::DEFAULT,
        Color::DEFAULT,
        0,
    ),
    (
        "empty parameters are 0",
        b"\x1b[1;;31m",
        Color::indexed(1),
        Color::DEFAULT,
        0,
    ),
];

#[test]
fn sgr() {
    for &(name, sgr, fg, bg, attrs) in SGR {
        let mut term = Term::new(80, 24);
        term.feed([sgr, b"X"].concat());
        let cell = term.cell(0, 0);
        assert_eq!(cell.fg, fg, "{name}");
        assert_eq!(cell.bg, bg, "{name}");
        assert_eq!(cell.attrs & attr::ATTRIBUTE_MASK, attrs, "{name}");
    }
}

const REPLIES: &[(&str, &[u8], &[u8])] = &[
    ("DSR 5", b"\x1b[5n", b"\x1b[0n"),
    ("DSR 6", b"\x1b[3;6H\x1b[6n", b"\x1b[3;6R"),
    (
        "DSR 6 at the pending wrap",
        b"\x1b[1;80Hx\x1b[6n",
        b"\x1b[1;80R",
    ),
    (
        "DSR 6 in origin mode",
        b"\x1b[5;10r\x1b[?6h\x1b[2;2H\x1b[6n",
        b"\x1b[2;2R",
    ),
    ("DECXCPR", b"\x1b[2;2H\x1b[?6n", b"\x1b[?2;2R"),
    ("DA", b"\x1b[c", b"\x1b[?62;22c"),
    ("DA 0", b"\x1b[0c", b"\x1b[?62;22c"),
    ("DA2", b"\x1b[>c", b"\x1b[>1;10;0c"),
    ("DECID", b"\x1bZ", b"\x1b[?62;22c"),
    ("DECRQM set", b"\x1b[?2004h\x1b[?2004$p", b"\x1b[?2004;1$y"),
    ("DECRQM reset", b"\x1b[?2004$p", b"\x1b[?2004;2$y"),
    ("DECRQM unknown", b"\x1b[?31337$p", b"\x1b[?31337;0$y"),
    ("DECRQM ANSI", b"\x1b[4h\x1b[4$p", b"\x1b[4;1$y"),
    ("window size", b"\x1b[18t", b"\x1b[8;24;80t"),
    ("other window ops", b"\x1b[14t\x1b[22;0t\x1b[23;0t", b""),
    (
        "colour query before colours are known",
        b"\x1b]11;?\x07",
        b"",
    ),
    ("XTGETTCAP unanswered", b"\x1bP+q544e\x1b\\", b""),
];

#[test]
fn replies() {
    for &(name, input, reply) in REPLIES {
        let mut term = Term::new(80, 24);
        term.feed(input);
        assert_eq!(term.replies, reply, "{name}");
    }
}

#[test]
fn osc() {
    let mut term = Term::new(80, 24);
    term.feed("\x1b]0;Mój tytuł — zażółć\x07");
    assert_eq!(term.t.title(), "Mój tytuł — zażółć");
    assert_eq!(term.titles, 1);
    term.feed("\x1b]2;second\x1b\\");
    assert_eq!(term.t.title(), "second");
    term.feed("\x1b]2;second\x07");
    assert_eq!(term.titles, 2); // unchanged: no event
    // Control characters are dropped, a long title is cut.
    term.feed(b"\x1b]2;a\x01b\xc2\x85c\x07");
    assert_eq!(term.t.title(), "abc");
    term.feed(format!("\x1b]2;{}\x07", "x".repeat(10000)));
    assert_eq!(units(term.t.title()), 256);
    // A cut never splits a surrogate pair (the C++ cut can leave a lone high surrogate).
    let mut cut = Term::new(80, 24);
    cut.feed(format!("\x1b]2;{}😀\x07", "x".repeat(255)));
    assert_eq!(cut.t.title(), "x".repeat(255));
    // An icon name is not the title.
    term.feed("\x1b]1;icon\x07");
    assert_eq!(units(term.t.title()), 256);

    term.feed("\x1b]7;file://laptop/home/u%C5%BCytkownik/kod%20projekt\x07");
    assert_eq!(term.t.working_directory(), "/home/użytkownik/kod projekt");
    assert_eq!(term.cwds, 1);
    term.feed("\x1b]7;kitty-shell-cwd://laptop/elsewhere\x07");
    assert_eq!(term.t.working_directory(), "/home/użytkownik/kod projekt");
    term.feed("\x1b]7;file:///tmp\x1b\\");
    assert_eq!(term.t.working_directory(), "/tmp");

    // Colour queries are answered once the view said its colours; setting colours is ignored.
    term.t.set_reported_colors(0xd3d8e2, 0x16171b, 0xff7a66);
    term.feed("\x1b]11;?\x07\x1b]10;?\x1b\\\x1b]11;#ffffff\x07");
    assert_eq!(
        term.replies,
        b"\x1b]11;rgb:1616/1717/1b1b\x1b\\\x1b]10;rgb:d3d3/d8d8/e2e2\x1b\\"
    );

    // Malformed OSC strings.
    term.feed("\x1b];;;\x07\x1b]x;y\x07\x1b]\x07\x1b]99999999999;z\x07ok");
    assert_eq!(term.screen().line(0).trimmed_text(), "ok");
    // A very long OSC string is cut, its end still found.
    term.feed(format!("\x1b]2;{}\x07after", "y".repeat(1 << 20)));
    assert_eq!(term.screen().line(0).trimmed_text(), "okafter");
}

#[test]
fn osc52_ignored() {
    let mut term = Term::new(80, 24);
    term.feed("\x1b]52;c;aGVsbG8=\x07\x1b]52;c;?\x07\x1b]52;p;?\x1b\\x");
    assert!(term.replies.is_empty());
    assert_eq!(rows_of(term.screen()), ["x"]);
}

#[test]
fn hyperlinks() {
    let mut term = Term::new(80, 24);
    term.feed(
        "\x1b]8;;https://example.com/a\x07Link\x1b]8;;\x07!\x1b]8;id=1;https://example.com/a\x07Z",
    );
    let id = term.cell(0, 0).link;
    assert_ne!(id, 0);
    let s = term.screen();
    assert_eq!(s.hyperlink(id), "https://example.com/a");
    assert_eq!(term.cell(0, 3).link, id);
    assert_eq!(term.cell(0, 4).link, 0);
    assert_eq!(term.cell(0, 5).link, id); // the same URI, the same id
    assert_eq!(s.hyperlink(0), "");
    assert_eq!(s.hyperlink(9999), "");
    // Malformed: no ';' between the parameters and the URI.
    term.feed("\x1b]8;https://x\x07Q");
    assert_eq!(term.cell(0, 6).link, id);
}

const UTF8: &[(&str, &[u8], &str)] = &[
    (
        "valid 2, 3, 4 bytes",
        b"\xc5\xbc\xe2\x82\xac\xf0\x9f\x98\x80",
        "ż€😀",
    ),
    ("invalid byte", b"a\xffb", "a\u{fffd}b"),
    ("lone continuation", b"a\x80b", "a\u{fffd}b"),
    ("cut short by ASCII", b"\xc3(x", "\u{fffd}(x"),
    ("overlong 2 bytes", b"\xc0\xaf", "\u{fffd}\u{fffd}"),
    (
        "overlong 3 bytes",
        b"\xe0\x80\xaf",
        "\u{fffd}\u{fffd}\u{fffd}",
    ),
    ("surrogate", b"\xed\xa0\x80", "\u{fffd}\u{fffd}\u{fffd}"),
    (
        "beyond U+10FFFF",
        b"\xf4\x90\x80\x80",
        "\u{fffd}\u{fffd}\u{fffd}\u{fffd}",
    ),
    ("F5", b"\xf5\x80", "\u{fffd}\u{fffd}"),
    ("truncated 4 bytes", b"\xf0\x9f\x98A", "\u{fffd}A"),
    ("cut short by ESC", b"\xe2\x82\x1b[1mx", "\u{fffd}x"),
    ("C1 code points are dropped", b"\xc2\x9b1mx", "1mx"),
];

#[test]
fn utf8() {
    for &(name, input, expected) in UTF8 {
        let mut term = Term::new(80, 24);
        term.feed(input);
        assert_eq!(term.screen().line(0).trimmed_text(), expected, "{name}");
    }
}

#[test]
fn utf8_split_across_feeds() {
    let text = "zażółć gęślą jaźń \u{1F600} 中".as_bytes();
    // Every split of the bytes, and one byte a feed.
    for at in 0..=text.len() {
        let mut term = Term::new(80, 24);
        term.feed(&text[..at]);
        term.feed(&text[at..]);
        assert_eq!(
            term.screen().line(0).trimmed_text().as_bytes(),
            text,
            "split at {at}"
        );
    }
    let mut bytes = Term::new(80, 24);
    for &b in text {
        bytes.feed([b]);
    }
    assert_eq!(bytes.screen().line(0).trimmed_text().as_bytes(), text);
}

#[test]
fn sequence_split_across_feeds() {
    let input =
        "\x1b[1;38;2;10;20;30mA\x1b]0;tytuł\x1b\\\x1b[2;3HB\x1b[?1049h\x1b[?1049l".as_bytes();
    for at in 0..=input.len() {
        let mut term = Term::new(80, 24);
        term.feed(&input[..at]);
        term.feed(&input[at..]);
        assert_eq!(term.cell(0, 0).fg, Color::rgb(10, 20, 30), "split at {at}");
        assert!(term.cell(0, 0).attrs & attr::BOLD != 0);
        assert_eq!(term.t.title(), "tytuł");
        assert_eq!(term.cell(1, 2).ch, 'B');
        assert!(!term.screen().alternate_screen());
    }
}

#[test]
fn long_parameter_lists() {
    let mut term = Term::new(80, 24);
    term.feed(format!("\x1b[{}31mX", "1;".repeat(1000)));
    // Parameters beyond the 32nd are dropped: the 31 never arrives, the 1s do.
    assert_eq!(term.cell(0, 0).ch, 'X');
    assert!(term.cell(0, 0).attrs & attr::BOLD != 0);
    assert_eq!(term.cell(0, 0).fg, Color::DEFAULT);

    term.feed(format!("\x1b[{}CY", "9".repeat(100000)));
    assert_eq!(term.screen().cursor_column(), 79);

    term.feed(format!("\r\n\x1b[38{}mZ", ":".repeat(5000)));
    assert_eq!(term.screen().line(1).trimmed_text(), "Z");

    // Many intermediates: the sequence is dropped.
    term.feed("\x1b[1 !!!qW");
    assert_eq!(term.screen().line(1).trimmed_text(), "ZW");
}

#[test]
fn scroll_region() {
    let mut term = Term::new(10, 5);
    term.feed("top\x1b[2;4r\x1b[2;1H1\r\n2\r\n3\r\n4\r\n5");
    assert_eq!(rows_of(term.screen()), ["top", "3", "4", "5"]);
    // Lines leaving a region that does not start at the top are gone.
    assert_eq!(term.screen().history_size(), 0);
    // Below the region LF moves down to the last row without scrolling.
    term.feed("\x1b[5;1Hbottom\r\n\r\n");
    assert_eq!(term.screen().cursor_row(), 4);
    assert_eq!(term.screen().line(4).trimmed_text(), "bottom");
    // RI at the region's top scrolls the region down.
    term.feed("\x1b[2;1H\x1bM");
    assert_eq!(rows_of(term.screen()), ["top", "", "3", "4", "bottom"]);
    // IL / DL outside the region do nothing.
    term.feed("\x1b[1;1H\x1b[L\x1b[M");
    assert_eq!(term.screen().line(0).trimmed_text(), "top");
    // A region from the top: lines go into the scrollback (a status line below stays).
    let mut status = Term::new(10, 4);
    status.feed("\x1b[4;1Hstatus\x1b[1;3r\x1b[1;1Ha\r\nb\r\nc\r\nd\r\ne");
    assert_eq!(rows_of(status.screen()), ["c", "d", "e", "status"]);
    assert_eq!(status.screen().history_size(), 2);
    assert_eq!(status.screen().line_text(-2), "a");
    // Erasing uses the current background (bce).
    let mut bce = Term::new(4, 2);
    bce.feed("\x1b[44m\x1b[2J");
    assert_eq!(bce.cell(1, 3).bg, Color::indexed(4));
    bce.feed("\x1b[m\x1b[41m\r\n\r\n");
    assert_eq!(bce.cell(1, 0).bg, Color::indexed(1)); // the scrolled-in line
}

#[test]
fn scrollback() {
    let mut term = Term::with_scrollback(10, 3, 10);
    for i in 0..100 {
        term.feed(format!("{i}\r\n"));
    }
    let s = term.screen();
    assert_eq!(s.history_size(), 10);
    // The screen shows 98, 99 and the empty row; the scrollback the ten before.
    assert_eq!(s.line_text(0), "98");
    assert_eq!(s.line_text(-1), "97");
    assert_eq!(s.line_text(-10), "88");
    assert_eq!(s.history_line(0).trimmed_text(), "88");
    // Trailing blanks of the scrollback's lines are dropped.
    assert_eq!(s.history_line(0).cells.len(), 2);
    // Out of range: an empty line.
    assert_eq!(s.history_line(10).cells.len(), 0);
    assert_eq!(s.line_at(-11).cells.len(), 0);

    // A smaller limit keeps the newest.
    term.t.screen_mut().set_scrollback_limit(3);
    assert_eq!(term.screen().history_size(), 3);
    assert_eq!(term.screen().line_text(-1), "97");
    assert_eq!(term.screen().line_text(-3), "95");
    term.feed("x\r\n");
    assert_eq!(term.screen().history_size(), 3);
    assert_eq!(term.screen().line_text(-1), "98");
    // ED 3 clears it.
    term.feed("\x1b[3J");
    assert_eq!(term.screen().history_size(), 0);
    // No scrollback at all.
    let mut none = Term::with_scrollback(10, 2, 0);
    none.feed("a\r\nb\r\nc\r\n");
    assert_eq!(none.screen().history_size(), 0);
}

#[test]
fn alternate_screen() {
    let mut term = Term::new(20, 4);
    term.feed("main 1\r\nmain 2\x1b[?1049h");
    assert!(term.screen().alternate_screen());
    assert!(rows_of(term.screen()).is_empty());
    term.feed("\x1b[Halt\r\n\r\n\r\n\r\n\r\nfull screen\x1b[2;5r\x1b[31m");
    // The alternate screen has no scrollback.
    assert_eq!(term.screen().history_size(), 0);
    term.feed("\x1b[?1049l");
    assert!(!term.screen().alternate_screen());
    assert_eq!(rows_of(term.screen()), ["main 1", "main 2"]);
    assert_eq!(term.screen().cursor_row(), 1);
    assert_eq!(term.screen().cursor_column(), 6);
    assert_eq!(term.screen().pen().fg, Color::DEFAULT);
    // Entering it again starts empty.
    term.feed("\x1b[?1049h");
    assert!(rows_of(term.screen()).is_empty());
    term.feed("\x1b[?1049l");

    // ?47 keeps the alternate screen's content, ?1047 clears it when leaving.
    term.feed("\x1b[?47hA\x1b[?47l\x1b[?47h");
    assert_eq!(term.screen().line(1).trimmed_text().trim(), "A");
    term.feed("\x1b[?47l\x1b[?1047hB\x1b[?1047l\x1b[?1047h");
    assert!(rows_of(term.screen()).is_empty());
    term.feed("\x1b[?1047l");
    assert_eq!(term.screen().line(0).trimmed_text(), "main 1");
    // ?1048 saves and restores the cursor.
    term.feed("\x1b[3;3H\x1b[?1048h\x1b[H\x1b[?1048lX");
    assert_eq!(term.cell(2, 2).ch, 'X');
}

#[test]
fn modes() {
    let mut term = Term::new(80, 24);
    term.feed("\x1b[?1h\x1b[?2004h\x1b[?1000;1006h\x1b[?1004h\x1b=");
    let m = *term.t.modes();
    assert!(m.application_cursor_keys);
    assert!(m.bracketed_paste);
    assert_eq!(m.mouse_tracking, MouseTracking::Click);
    assert!(m.mouse_sgr);
    assert!(m.focus_events);
    assert!(m.application_keypad);
    assert!(term.modes_changed >= 5);
    term.feed("\x1b[?1002h");
    assert_eq!(term.t.modes().mouse_tracking, MouseTracking::Drag);
    term.feed("\x1b[?1000l"); // not the current one: unchanged
    assert_eq!(term.t.modes().mouse_tracking, MouseTracking::Drag);
    term.feed("\x1b[?1002l\x1b[?1l\x1b>");
    assert_eq!(term.t.modes().mouse_tracking, MouseTracking::Off);
    assert!(!term.t.modes().application_cursor_keys);
    assert!(!term.t.modes().application_keypad);
    term.feed("\x1b[?2026h");
    assert!(term.t.modes().synchronized_output);
    term.feed("\x1b[?25l");
    assert!(!term.screen().cursor_visible());
    term.feed("\x1b[?5h");
    assert!(term.screen().reverse_video());
    // DECSTR: the cursor shows again, keys back to normal; content stays.
    term.feed("text\x1b[?1h\x1b[!p");
    assert!(term.screen().cursor_visible());
    assert!(!term.t.modes().application_cursor_keys);
    assert_eq!(term.screen().line(0).trimmed_text(), "text");
    // RIS: modes off.
    term.feed("\x1bc");
    assert!(!term.t.modes().bracketed_paste);
    assert!(!term.screen().reverse_video());
}

#[test]
fn cursor_style() {
    let mut term = Term::new(80, 24);
    assert_eq!(term.screen().cursor_shape(), CursorShape::Block);
    assert!(term.screen().cursor_blinking());
    term.feed("\x1b[5 q");
    assert_eq!(term.screen().cursor_shape(), CursorShape::Bar);
    assert!(term.screen().cursor_blinking());
    term.feed("\x1b[4 q");
    assert_eq!(term.screen().cursor_shape(), CursorShape::Underline);
    assert!(!term.screen().cursor_blinking());
    term.feed("\x1b[2 q");
    assert_eq!(term.screen().cursor_shape(), CursorShape::Block);
    assert!(!term.screen().cursor_blinking());
    term.feed("\x1b[?12h");
    assert!(term.screen().cursor_blinking());
    term.feed("\x1b[ q");
    assert_eq!(term.screen().cursor_shape(), CursorShape::Block);
}

#[test]
fn resize() {
    // Without reflow (as the alternate screen always is): lines cut and padded.
    let mut term = Term::new(10, 4);
    term.t.screen_mut().set_reflow(false);
    term.feed("0123456789abc\r\nline 2\x1b[4;10H");
    term.t.resize(5, 4);
    assert_eq!(term.screen().columns(), 5);
    assert_eq!(rows_of(term.screen()), ["01234", "abc", "line"]);
    assert_eq!(term.screen().cursor_column(), 4);
    assert_eq!(term.screen().cursor_row(), 3);
    for row in 0..4 {
        assert_eq!(term.screen().line(row).cells.len(), 5);
    }
    // Wider: padded with blanks, content not reflowed.
    term.t.resize(20, 4);
    assert_eq!(rows_of(term.screen()), ["01234", "abc", "line"]);
    term.feed("\x1b[1;20HZ");
    assert_eq!(
        term.screen().line(0).trimmed_text(),
        format!("01234{}Z", " ".repeat(14))
    );
    // Tab stops follow the new width.
    term.feed("\r\n\x1b[2K\t\t\tT");
    assert_eq!(term.screen().cursor_column(), 19);
    // A wide character cut by the new width goes.
    let mut wide = Term::new(4, 2);
    wide.t.screen_mut().set_reflow(false);
    wide.feed("ab中");
    wide.t.resize(3, 2);
    assert_eq!(wide.screen().line(0).trimmed_text(), "ab");
    assert!(!wide.cell(0, 2).is_wide());
    // Odd sizes are clamped, never zero.
    term.t.resize(0, 0);
    assert_eq!(term.screen().columns(), 1);
    assert_eq!(term.screen().rows(), 1);
    term.feed("xyz\r\n\x1b[5;5H\x1b[3@\x1b[3P\x1b[L\x1b[M\x1b[2Jok");
    assert_eq!(term.screen().line(0).trimmed_text(), "k");
    term.t.resize(100000, 100000);
    assert!(term.screen().columns() <= 1000);
    assert!(term.screen().rows() <= 500);
    // The scroll region resets.
    let mut region = Term::new(10, 6);
    region.feed("\x1b[2;3r");
    region.t.resize(10, 8);
    assert_eq!(region.screen().scroll_top(), 0);
    assert_eq!(region.screen().scroll_bottom(), 7);
}

#[test]
fn resize_pushes_into_scrollback() {
    let mut term = Term::new(10, 5);
    term.feed("1\r\n2\r\n3\r\n4\r\n5");
    term.t.resize(10, 3);
    // The cursor's row stays: the rows above it go into the scrollback.
    assert_eq!(rows_of(term.screen()), ["3", "4", "5"]);
    assert_eq!(term.screen().cursor_row(), 2);
    assert_eq!(term.screen().history_size(), 2);
    // Taller again: they come back.
    term.t.resize(10, 5);
    assert_eq!(rows_of(term.screen()), ["1", "2", "3", "4", "5"]);
    assert_eq!(term.screen().history_size(), 0);
    assert_eq!(term.screen().cursor_row(), 4);
    // With the cursor at the top, the bottom rows go instead.
    let mut top = Term::new(10, 5);
    top.feed("a\x1b[H");
    top.t.resize(10, 2);
    assert_eq!(top.screen().history_size(), 0);
    assert_eq!(top.screen().line(0).trimmed_text(), "a");
    // On the alternate screen the main screen's saved cursor decides.
    let mut alt = Term::new(10, 4);
    alt.feed("1\r\n2\r\n3\r\n4\x1b[?1049h\x1b[4;1Hx");
    alt.t.resize(10, 2);
    assert_eq!(alt.screen().line(1).trimmed_text(), "x");
    alt.feed("\x1b[?1049l");
    assert_eq!(rows_of(alt.screen()), ["3", "4"]);
    assert_eq!(alt.screen().cursor_row(), 1);
}

#[test]
fn resize_reflows() {
    // Narrower: a long line wraps again; wider: what wrapped joins; the cursor stays on its character.
    let mut term = Term::with_scrollback(20, 5, 100);
    term.feed("zażółć gęślą jaźń 0123456789\r\n$ ls");
    assert_eq!(
        rows_of(term.screen()),
        ["zażółć gęślą jaźń 01", "23456789", "$ ls"]
    );
    term.t.resize(10, 5);
    assert_eq!(
        rows_of(term.screen()),
        ["zażółć gęś", "lą jaźń 01", "23456789", "$ ls"]
    );
    assert_eq!(term.screen().cursor_row(), 3);
    assert_eq!(term.screen().cursor_column(), 4);
    assert!(
        term.screen().line(0).wrapped
            && term.screen().line(1).wrapped
            && !term.screen().line(2).wrapped
    );
    term.t.resize(40, 5);
    assert_eq!(
        rows_of(term.screen()),
        ["zażółć gęślą jaźń 0123456789", "$ ls"]
    );
    assert_eq!(term.screen().cursor_row(), 1);
    assert_eq!(term.screen().cursor_column(), 4);
    term.feed("x");
    assert_eq!(term.screen().line(1).trimmed_text(), "$ lsx");

    // Rows beyond the screen go into the scrollback, and come back from it.
    let mut small = Term::with_scrollback(10, 3, 100);
    small.feed("aaaaaaaaaabbbbbbbbbbcccccccccc\r\n$ ");
    assert_eq!(small.screen().history_size(), 1);
    small.t.resize(30, 3);
    assert_eq!(small.screen().history_size(), 0);
    assert_eq!(
        rows_of(small.screen()),
        ["aaaaaaaaaabbbbbbbbbbcccccccccc", "$"]
    );
    assert_eq!(small.screen().cursor_row(), 1);
    assert_eq!(small.screen().cursor_column(), 2);
    small.t.resize(5, 3);
    assert_eq!(small.screen().history_size(), 4);
    assert_eq!(rows_of(small.screen()), ["ccccc", "ccccc", "$"]);
    assert_eq!(small.screen().cursor_row(), 2);
    assert_eq!(small.screen().cursor_column(), 2);
    assert_eq!(
        logical_line(small.screen(), -4, false).text,
        "aaaaaaaaaabbbbbbbbbbcccccccccc"
    );
    // A cleared screen over a scrollback: the prompt stays at the top, the scrollback above it.
    let mut cleared = Term::with_scrollback(10, 4, 100);
    cleared.feed("1\r\n2\r\n3\r\n4\r\n5\r\n6\r\n\x1b[2J\x1b[H$ ");
    let history = cleared.screen().history_size();
    cleared.t.resize(8, 4);
    assert_eq!(cleared.screen().cursor_row(), 0);
    assert_eq!(cleared.screen().history_size(), history);
    assert_eq!(cleared.screen().line(0).trimmed_text(), "$");

    // A wide character is never split: one that does not fit wraps first.
    let mut wide = Term::with_scrollback(6, 3, 10);
    wide.feed("ab中文字\r\n");
    wide.t.resize(5, 3);
    assert_eq!(wide.screen().line(0).trimmed_text(), "ab中");
    assert_eq!(wide.screen().line(1).trimmed_text(), "文字");
    assert!(wide.screen().line(0).wrapped);
    assert!(wide.cell(1, 0).is_wide());
    assert!(wide.cell(1, 1).is_wide_tail());

    // The blank a wide character left at the margin when it wrapped is no space of the line.
    let mut padded = Term::with_scrollback(5, 3, 10);
    padded.feed("abcd好");
    assert!(padded.screen().line(0).wrapped);
    assert_eq!(logical_line(padded.screen(), 0, false).text, "abcd好");
    padded.t.resize(10, 3);
    assert_eq!(padded.screen().line(0).trimmed_text(), "abcd好");
    assert_eq!(padded.screen().cursor_column(), 6);

    // The saved cursor (DECSC) stays on its character too.
    let mut saved = Term::with_scrollback(10, 5, 10);
    saved.feed("abc\x1b7defgh\r\n$ ");
    saved.t.resize(4, 5);
    saved.feed("\x1b8X");
    assert_eq!(saved.screen().line(0).trimmed_text(), "abcX");
    assert_eq!(saved.screen().line(1).trimmed_text(), "efgh");

    // Combining marks and links go with their characters.
    let mut marks = Term::with_scrollback(6, 3, 10);
    marks.feed("abcde\u{301}f\x1b]8;;https://x.pl\x07LINK\x1b]8;;\x07");
    marks.t.resize(4, 4);
    assert_eq!(rows_of(marks.screen()), ["abcd", "e\u{301}fLI", "NK"]);
    assert_eq!(marks.screen().line(1).cell_text(0), "e\u{301}");
    assert_eq!(
        marks.screen().hyperlink(marks.cell(1, 2).link),
        "https://x.pl"
    );
    assert_eq!(
        marks.screen().hyperlink(marks.cell(2, 1).link),
        "https://x.pl"
    );
    assert_eq!(marks.screen().cursor_row(), 2);
    assert_eq!(marks.screen().cursor_column(), 2);

    // The alternate screen is not reflowed (its program redraws it), nor the main one under it.
    let mut alt = Term::with_scrollback(10, 3, 10);
    alt.feed("0123456789AB\x1b[?1049h\x1b[Hfull");
    alt.t.resize(5, 3);
    assert_eq!(alt.screen().line(0).trimmed_text(), "full");
    alt.feed("\x1b[?1049l");
    assert_eq!(alt.screen().line(0).trimmed_text(), "01234");

    // One column: wide characters become blanks, nothing breaks.
    let mut narrow = Term::with_scrollback(8, 3, 10);
    narrow.feed("a中b");
    narrow.t.resize(1, 3);
    for row in 0..3 {
        assert_eq!(narrow.screen().line(row).cells.len(), 1);
    }
    assert_eq!(narrow.screen().cursor_row(), 2);
}

#[test]
fn reset_keeps_scrollback() {
    let mut term = Term::new(10, 2);
    term.feed("a\r\nb\r\nc\x1b]0;title\x07\x1b[?2004h");
    assert_eq!(term.screen().history_size(), 1);
    term.feed("\x1bc");
    assert!(rows_of(term.screen()).is_empty());
    assert_eq!(term.screen().history_size(), 1);
    assert_eq!(term.t.title(), "title");
    // Terminal::reset() is a new terminal.
    term.t.reset();
    assert_eq!(term.screen().history_size(), 0);
    assert_eq!(term.t.title(), "");
    assert_eq!(term.screen().cursor_row(), 0);
    // A sequence cut by reset() does not go on.
    term.feed("\x1b[3");
    term.t.reset();
    term.feed("1mX");
    assert_eq!(term.screen().line(0).trimmed_text(), "1mX");
}

#[test]
fn dirty_rows() {
    let mut term = Term::new(10, 5);
    assert!(term.screen().any_dirty());
    term.t.screen_mut().clear_dirty();
    assert!(!term.screen().any_dirty());
    term.feed("\x1b[3;1Hx");
    assert!(term.screen().any_dirty());
    for row in 0..5 {
        assert_eq!(term.screen().is_row_dirty(row), row == 2);
    }
    term.t.screen_mut().clear_dirty();
    // Cursor motion alone is no change of the cells.
    term.feed("\x1b[5;5H\x1b[?25l");
    assert!(!term.screen().any_dirty());
    // Scrolling changes every row and counts the lines into the scrollback.
    term.feed("\r\n\r\n");
    assert_eq!(term.screen().scrolled_into_history(), 2);
    for row in 0..5 {
        assert!(term.screen().is_row_dirty(row));
    }
    term.t.screen_mut().clear_dirty();
    assert_eq!(term.screen().scrolled_into_history(), 0);
    term.feed("\x1b[2;1H\x1b[K");
    assert!(term.screen().is_row_dirty(1));
    assert!(!term.screen().is_row_dirty(0));
}

#[test]
fn bell() {
    let mut term = Term::new(80, 24);
    term.feed("a\x07b\x07");
    assert_eq!(term.bells, 2);
    // BEL ending an OSC is no bell.
    term.feed("\x1b]0;x\x07");
    assert_eq!(term.bells, 2);
    assert_eq!(term.screen().line(0).trimmed_text(), "ab");
}

const CHAR_WIDTHS: &[(&str, u32, usize)] = &[
    ("a", 97, 1),
    ("ż", 380, 1),
    ("soft hyphen", 173, 1),
    ("combining acute", 769, 0),
    ("ZWJ", 8205, 0),
    ("VS16", 65039, 0),
    ("Hangul jungseong", 4449, 0),
    ("Hangul choseong", 4352, 2),
    ("CJK", 20013, 2),
    ("fullwidth A", 65313, 2),
    ("hiragana", 12354, 2),
    ("emoji", 128512, 2),
    ("watch (emoji presentation)", 8986, 2),
    ("heart (text presentation)", 10084, 1),
    ("box drawing", 9472, 1),
    ("plane 2", 131072, 2),
    ("plane 3 unassigned", 262141, 2),
    ("regional indicator", 127462, 1),
    ("last code point", 1114111, 1),
];

#[test]
fn char_widths() {
    for &(name, cp, width) in CHAR_WIDTHS {
        assert_eq!(char_width(char::from_u32(cp).unwrap()), width, "{name}");
    }
}
