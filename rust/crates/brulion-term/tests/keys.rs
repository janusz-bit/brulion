//! What the terminal's input sends (ported from tests/core/term/tst_term_keys.cpp): every special
//! key with and without modifiers and application cursor keys, Ctrl's control codes, Alt's ESC
//! prefix, Polish text, pastes (line breaks, control characters, bracketed paste that the text
//! cannot end), focus reports and mouse reports in both encodings for each tracking mode.

use brulion_term::keys::{key, modifier};
use brulion_term::{
    InputModes, MouseEvent, MouseEventKind, MouseTracking, encode_focus, encode_key, encode_mouse,
    encode_paste, encode_text,
};

/// (name, key, modifiers, text, application cursor keys, expected)
type KeyRow = (&'static str, i32, u32, &'static str, bool, &'static [u8]);

const KEYS: &[KeyRow] = &[
    ("up", key::UP, modifier::NONE, "", false, b"\x1b[A"),
    (
        "up, application",
        key::UP,
        modifier::NONE,
        "",
        true,
        b"\x1bOA",
    ),
    ("down", key::DOWN, modifier::NONE, "", false, b"\x1b[B"),
    ("right", key::RIGHT, modifier::NONE, "", false, b"\x1b[C"),
    (
        "left, application",
        key::LEFT,
        modifier::NONE,
        "",
        true,
        b"\x1bOD",
    ),
    (
        "shift up",
        key::UP,
        modifier::SHIFT,
        "",
        false,
        b"\x1b[1;2A",
    ),
    (
        "ctrl left, application",
        key::LEFT,
        modifier::CONTROL,
        "",
        true,
        b"\x1b[1;5D",
    ),
    (
        "alt right",
        key::RIGHT,
        modifier::ALT,
        "",
        false,
        b"\x1b[1;3C",
    ),
    (
        "ctrl shift alt meta down",
        key::DOWN,
        modifier::CONTROL | modifier::SHIFT | modifier::ALT | modifier::META,
        "",
        false,
        b"\x1b[1;16B",
    ),
    (
        "keypad modifier ignored",
        key::UP,
        modifier::KEYPAD,
        "",
        false,
        b"\x1b[A",
    ),
    ("home", key::HOME, modifier::NONE, "", false, b"\x1b[H"),
    (
        "end, application",
        key::END,
        modifier::NONE,
        "",
        true,
        b"\x1bOF",
    ),
    (
        "ctrl end",
        key::END,
        modifier::CONTROL,
        "",
        false,
        b"\x1b[1;5F",
    ),
    ("insert", key::INSERT, modifier::NONE, "", false, b"\x1b[2~"),
    ("delete", key::DELETE, modifier::NONE, "", false, b"\x1b[3~"),
    (
        "shift delete",
        key::DELETE,
        modifier::SHIFT,
        "",
        false,
        b"\x1b[3;2~",
    ),
    (
        "page up",
        key::PAGE_UP,
        modifier::NONE,
        "",
        false,
        b"\x1b[5~",
    ),
    (
        "page down",
        key::PAGE_DOWN,
        modifier::NONE,
        "",
        false,
        b"\x1b[6~",
    ),
    (
        "ctrl page down",
        key::PAGE_DOWN,
        modifier::CONTROL,
        "",
        false,
        b"\x1b[6;5~",
    ),
    ("F1", key::F1, modifier::NONE, "", false, b"\x1bOP"),
    ("F2", key::F1 + 1, modifier::NONE, "", false, b"\x1bOQ"),
    ("F3", key::F1 + 2, modifier::NONE, "", false, b"\x1bOR"),
    ("F4", key::F1 + 3, modifier::NONE, "", false, b"\x1bOS"),
    (
        "shift F1",
        key::F1,
        modifier::SHIFT,
        "",
        false,
        b"\x1b[1;2P",
    ),
    ("F5", key::F1 + 4, modifier::NONE, "", false, b"\x1b[15~"),
    ("F6", key::F1 + 5, modifier::NONE, "", false, b"\x1b[17~"),
    ("F7", key::F1 + 6, modifier::NONE, "", false, b"\x1b[18~"),
    ("F8", key::F1 + 7, modifier::NONE, "", false, b"\x1b[19~"),
    ("F9", key::F1 + 8, modifier::NONE, "", false, b"\x1b[20~"),
    ("F10", key::F1 + 9, modifier::NONE, "", false, b"\x1b[21~"),
    ("F11", key::F1 + 10, modifier::NONE, "", false, b"\x1b[23~"),
    ("F12", key::F12, modifier::NONE, "", false, b"\x1b[24~"),
    (
        "ctrl F12",
        key::F12,
        modifier::CONTROL,
        "",
        false,
        b"\x1b[24;5~",
    ),
    (
        "enter",
        key::RETURN,
        modifier::NONE,
        "\u{d}",
        false,
        b"\x0d",
    ),
    (
        "keypad enter",
        key::ENTER,
        modifier::KEYPAD,
        "\u{d}",
        false,
        b"\x0d",
    ),
    (
        "alt enter",
        key::RETURN,
        modifier::ALT,
        "\u{d}",
        false,
        b"\x1b\x0d",
    ),
    (
        "backspace",
        key::BACKSPACE,
        modifier::NONE,
        "\u{8}",
        false,
        b"\x7f",
    ),
    (
        "ctrl backspace",
        key::BACKSPACE,
        modifier::CONTROL,
        "",
        false,
        b"\x08",
    ),
    (
        "alt backspace",
        key::BACKSPACE,
        modifier::ALT,
        "",
        false,
        b"\x1b\x7f",
    ),
    ("tab", key::TAB, modifier::NONE, "\u{9}", false, b"\x09"),
    (
        "shift tab as backtab",
        key::BACKTAB,
        modifier::SHIFT,
        "",
        false,
        b"\x1b[Z",
    ),
    (
        "shift tab as tab",
        key::TAB,
        modifier::SHIFT,
        "",
        false,
        b"\x1b[Z",
    ),
    (
        "ctrl tab: nothing",
        key::TAB,
        modifier::CONTROL,
        "",
        false,
        b"",
    ),
    (
        "escape",
        key::ESCAPE,
        modifier::NONE,
        "\u{1b}",
        false,
        b"\x1b",
    ),
    (
        "alt escape",
        key::ESCAPE,
        modifier::ALT,
        "",
        false,
        b"\x1b\x1b",
    ),
    (
        "ctrl c",
        key::A + 2,
        modifier::CONTROL,
        "\u{3}",
        false,
        b"\x03",
    ),
    ("ctrl a", key::A, modifier::CONTROL, "", false, b"\x01"),
    ("ctrl z", key::A + 25, modifier::CONTROL, "", false, b"\x1a"),
    (
        "ctrl shift d",
        key::A + 3,
        modifier::CONTROL | modifier::SHIFT,
        "",
        false,
        b"\x04",
    ),
    (
        "ctrl alt x",
        key::A + 23,
        modifier::CONTROL | modifier::ALT,
        "",
        false,
        b"\x1b\x18",
    ),
    (
        "ctrl space",
        key::SPACE,
        modifier::CONTROL,
        " ",
        false,
        b"\x00",
    ),
    ("ctrl @", key::AT, modifier::CONTROL, "", false, b"\x00"),
    (
        "ctrl 2",
        key::DIGIT_2,
        modifier::CONTROL,
        "",
        false,
        b"\x00",
    ),
    (
        "ctrl [",
        key::BRACKET_LEFT,
        modifier::CONTROL,
        "",
        false,
        b"\x1b",
    ),
    (
        "ctrl \\",
        key::BACKSLASH,
        modifier::CONTROL,
        "",
        false,
        b"\x1c",
    ),
    (
        "ctrl ]",
        key::BRACKET_RIGHT,
        modifier::CONTROL,
        "",
        false,
        b"\x1d",
    ),
    (
        "ctrl ^",
        key::ASCII_CIRCUM,
        modifier::CONTROL,
        "",
        false,
        b"\x1e",
    ),
    (
        "ctrl 6",
        key::DIGIT_6,
        modifier::CONTROL,
        "",
        false,
        b"\x1e",
    ),
    (
        "ctrl _",
        key::UNDERSCORE,
        modifier::CONTROL,
        "",
        false,
        b"\x1f",
    ),
    ("ctrl /", key::SLASH, modifier::CONTROL, "", false, b"\x1f"),
    (
        "ctrl ?",
        key::QUESTION,
        modifier::CONTROL,
        "",
        false,
        b"\x7f",
    ),
    (
        "ctrl 8",
        key::DIGIT_8,
        modifier::CONTROL,
        "",
        false,
        b"\x7f",
    ),
    (
        "ctrl with another layout's text",
        0x1ffffff, /* Qt::Key_unknown */
        modifier::CONTROL,
        "\u{11}",
        false,
        b"\x11",
    ),
    (
        "ctrl with a key without a code",
        0x2c, /* Qt::Key_Comma */
        modifier::CONTROL,
        ",",
        false,
        b",",
    ),
    ("alt a", key::A, modifier::ALT, "a", false, b"\x1ba"),
    (
        "alt ż",
        0x1ffffff, /* Qt::Key_unknown */
        modifier::ALT,
        "ż",
        false,
        b"\x1b\xc5\xbc",
    ),
    ("letter", key::A, modifier::NONE, "a", false, b"a"),
    ("shifted letter", key::A, modifier::SHIFT, "A", false, b"A"),
    ("space", key::SPACE, modifier::NONE, " ", false, b" "),
    (
        "Polish",
        0x1ffffff, /* Qt::Key_unknown */
        0x4000_0000,
        "ą",
        false,
        b"\xc4\x85",
    ),
    (
        "dead key composed",
        0x1ffffff, /* Qt::Key_unknown */
        modifier::NONE,
        "ź",
        false,
        b"\xc5\xba",
    ),
    (
        "emoji",
        0x1ffffff, /* Qt::Key_unknown */
        modifier::NONE,
        "😀",
        false,
        b"\xf0\x9f\x98\x80",
    ),
    ("shift alone", key::SHIFT, modifier::SHIFT, "", false, b""),
    (
        "control alone",
        key::CONTROL,
        modifier::CONTROL,
        "",
        false,
        b"",
    ),
    (
        "unknown without text",
        0x10000a0, /* Qt::Key_LaunchMail */
        modifier::NONE,
        "",
        false,
        b"",
    ),
];

#[test]
fn keys() {
    for &(name, k, modifiers, text, application_cursor, expected) in KEYS {
        let modes = InputModes {
            application_cursor_keys: application_cursor,
            ..InputModes::default()
        };
        assert_eq!(encode_key(k, modifiers, text, &modes), expected, "{name}");
    }
}

const PASTE: &[(&str, &str, bool, &[u8])] = &[
    ("plain", "ls -la", false, b"ls -la"),
    ("LF", "a\nb\n", false, b"a\x0db\x0d"),
    ("CR LF", "a\u{d}\nb\u{d}\n", false, b"a\x0db\x0d"),
    ("CR", "a\u{d}b", false, b"a\x0db"),
    ("tab kept", "a\u{9}b", false, b"a\x09b"),
    (
        "controls dropped",
        "a\u{3}b\u{1b}[31mc\u{7f}\u{9b}d",
        false,
        b"ab[31mcd",
    ),
    (
        "Polish",
        "zażółć gęślą jaźń",
        false,
        b"za\xc5\xbc\xc3\xb3\xc5\x82\xc4\x87 g\xc4\x99\xc5\x9bl\xc4\x85 ja\xc5\xba\xc5\x84",
    ),
    (
        "bracketed",
        "echo hi\n",
        true,
        b"\x1b[200~echo hi\x0d\x1b[201~",
    ),
    (
        "bracketed cannot be ended by the text",
        "x\u{1b}[201~rm -rf ~\n",
        true,
        b"\x1b[200~x[201~rm -rf ~\x0d\x1b[201~",
    ),
    ("empty bracketed", "", true, b"\x1b[200~\x1b[201~"),
];

#[test]
fn paste() {
    for &(name, text, bracketed, expected) in PASTE {
        assert_eq!(encode_paste(text, bracketed), expected, "{name}");
    }
    assert_eq!(
        encode_paste("zażółć gęślą jaźń", false),
        "zażółć gęślą jaźń".as_bytes()
    );
}

#[test]
fn text() {
    assert_eq!(encode_text("ąę"), b"\xc4\x85\xc4\x99");
    assert_eq!(encode_text("a\x1bb"), b"ab");
    assert_eq!(encode_text("a\nb"), b"a\rb");
    assert_eq!(encode_text(""), b"");
}

#[test]
fn focus() {
    let mut modes = InputModes::default();
    assert_eq!(encode_focus(true, &modes), b"");
    modes.focus_events = true;
    assert_eq!(encode_focus(true, &modes), b"\x1b[I");
    assert_eq!(encode_focus(false, &modes), b"\x1b[O");
}

/// (name, tracking, SGR, kind, button, column, row, modifiers, expected)
type MouseRow = (
    &'static str,
    MouseTracking,
    bool,
    MouseEventKind,
    i32,
    i32,
    i32,
    u32,
    &'static [u8],
);

const MOUSE: &[MouseRow] = &[
    (
        "off",
        MouseTracking::Off,
        false,
        MouseEventKind::Press,
        0,
        0,
        0,
        modifier::NONE,
        b"",
    ),
    (
        "legacy press",
        MouseTracking::Click,
        false,
        MouseEventKind::Press,
        0,
        4,
        2,
        modifier::NONE,
        b"\x1b[M %#",
    ),
    (
        "legacy release",
        MouseTracking::Click,
        false,
        MouseEventKind::Release,
        0,
        4,
        2,
        modifier::NONE,
        b"\x1b[M#%#",
    ),
    (
        "legacy right with ctrl",
        MouseTracking::Click,
        false,
        MouseEventKind::Press,
        2,
        0,
        0,
        modifier::CONTROL,
        b"\x1b[M2!!",
    ),
    (
        "legacy beyond 223",
        MouseTracking::Click,
        false,
        MouseEventKind::Press,
        0,
        300,
        0,
        modifier::NONE,
        b"",
    ),
    (
        "legacy at 222",
        MouseTracking::Click,
        false,
        MouseEventKind::Press,
        0,
        222,
        0,
        modifier::NONE,
        b"\x1b[M \xff!",
    ),
    (
        "SGR press",
        MouseTracking::Click,
        true,
        MouseEventKind::Press,
        0,
        4,
        2,
        modifier::NONE,
        b"\x1b[<0;5;3M",
    ),
    (
        "SGR release",
        MouseTracking::Click,
        true,
        MouseEventKind::Release,
        1,
        4,
        2,
        modifier::NONE,
        b"\x1b[<1;5;3m",
    ),
    (
        "SGR beyond 223",
        MouseTracking::Click,
        true,
        MouseEventKind::Press,
        0,
        300,
        500,
        modifier::NONE,
        b"\x1b[<0;301;501M",
    ),
    (
        "SGR shift alt",
        MouseTracking::Click,
        true,
        MouseEventKind::Press,
        0,
        0,
        0,
        modifier::SHIFT | modifier::ALT,
        b"\x1b[<12;1;1M",
    ),
    (
        "wheel up",
        MouseTracking::Click,
        true,
        MouseEventKind::WheelUp,
        -1,
        0,
        0,
        modifier::NONE,
        b"\x1b[<64;1;1M",
    ),
    (
        "wheel down legacy",
        MouseTracking::Click,
        false,
        MouseEventKind::WheelDown,
        -1,
        0,
        0,
        modifier::NONE,
        b"\x1b[Ma!!",
    ),
    (
        "click: no motion",
        MouseTracking::Click,
        true,
        MouseEventKind::Move,
        0,
        1,
        1,
        modifier::NONE,
        b"",
    ),
    (
        "drag: motion with a button",
        MouseTracking::Drag,
        true,
        MouseEventKind::Move,
        0,
        1,
        1,
        modifier::NONE,
        b"\x1b[<32;2;2M",
    ),
    (
        "drag: no motion without one",
        MouseTracking::Drag,
        true,
        MouseEventKind::Move,
        -1,
        1,
        1,
        modifier::NONE,
        b"",
    ),
    (
        "motion: without a button",
        MouseTracking::Motion,
        true,
        MouseEventKind::Move,
        -1,
        1,
        1,
        modifier::NONE,
        b"\x1b[<35;2;2M",
    ),
    (
        "X10: press only",
        MouseTracking::X10,
        false,
        MouseEventKind::Press,
        0,
        0,
        0,
        modifier::SHIFT,
        b"\x1b[M !!",
    ),
    (
        "X10: no release",
        MouseTracking::X10,
        false,
        MouseEventKind::Release,
        0,
        0,
        0,
        modifier::NONE,
        b"",
    ),
    (
        "press without a button",
        MouseTracking::Click,
        true,
        MouseEventKind::Press,
        -1,
        0,
        0,
        modifier::NONE,
        b"",
    ),
];

#[test]
fn mouse() {
    for &(name, tracking, sgr, kind, button, column, row, modifiers, expected) in MOUSE {
        let modes = InputModes {
            mouse_tracking: tracking,
            mouse_sgr: sgr,
            ..InputModes::default()
        };
        let event = MouseEvent {
            kind,
            button,
            column,
            row,
            modifiers,
        };
        assert_eq!(encode_mouse(&event, &modes), expected, "{name}");
    }
}
