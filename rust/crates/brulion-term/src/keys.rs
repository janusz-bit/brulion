//! What the terminal's input sends to the program: keys, pastes, mouse and focus events as xterm
//! encodes them — pure functions of the event and the modes the program set. Key codes and
//! modifiers are Qt's values ([`key`], [`modifier`]), so the view passes `QKeyEvent::key()`,
//! `modifiers()` and `text()` through the bridge unchanged.
//!
//! Modifiers are Qt's: on macOS Control is the Command key and Meta the Control key — the view
//! swaps them there before calling (Control+C is ^C on every platform).

use crate::terminal::{InputModes, MouseTracking};

/// Key codes: Qt's `Qt::Key` values.
pub mod key {
    pub const SPACE: i32 = 0x20;
    pub const MINUS: i32 = 0x2d;
    pub const SLASH: i32 = 0x2f;
    pub const DIGIT_2: i32 = 0x32;
    pub const DIGIT_3: i32 = 0x33;
    pub const DIGIT_4: i32 = 0x34;
    pub const DIGIT_5: i32 = 0x35;
    pub const DIGIT_6: i32 = 0x36;
    pub const DIGIT_7: i32 = 0x37;
    pub const DIGIT_8: i32 = 0x38;
    pub const QUESTION: i32 = 0x3f;
    pub const AT: i32 = 0x40;
    pub const A: i32 = 0x41;
    pub const Z: i32 = 0x5a;
    pub const BRACKET_LEFT: i32 = 0x5b;
    pub const BACKSLASH: i32 = 0x5c;
    pub const BRACKET_RIGHT: i32 = 0x5d;
    pub const ASCII_CIRCUM: i32 = 0x5e;
    pub const UNDERSCORE: i32 = 0x5f;
    pub const ESCAPE: i32 = 0x0100_0000;
    pub const TAB: i32 = 0x0100_0001;
    pub const BACKTAB: i32 = 0x0100_0002;
    pub const BACKSPACE: i32 = 0x0100_0003;
    pub const RETURN: i32 = 0x0100_0004;
    pub const ENTER: i32 = 0x0100_0005;
    pub const INSERT: i32 = 0x0100_0006;
    pub const DELETE: i32 = 0x0100_0007;
    pub const HOME: i32 = 0x0100_0010;
    pub const END: i32 = 0x0100_0011;
    pub const LEFT: i32 = 0x0100_0012;
    pub const UP: i32 = 0x0100_0013;
    pub const RIGHT: i32 = 0x0100_0014;
    pub const DOWN: i32 = 0x0100_0015;
    pub const PAGE_UP: i32 = 0x0100_0016;
    pub const PAGE_DOWN: i32 = 0x0100_0017;
    pub const SHIFT: i32 = 0x0100_0020;
    pub const CONTROL: i32 = 0x0100_0021;
    pub const META: i32 = 0x0100_0022;
    pub const ALT: i32 = 0x0100_0023;
    pub const CAPS_LOCK: i32 = 0x0100_0024;
    pub const NUM_LOCK: i32 = 0x0100_0025;
    pub const SCROLL_LOCK: i32 = 0x0100_0026;
    /// F1; F2 … F12 follow it.
    pub const F1: i32 = 0x0100_0030;
    pub const F12: i32 = 0x0100_003b;
    pub const SUPER_L: i32 = 0x0100_0053;
    pub const SUPER_R: i32 = 0x0100_0054;
    pub const HYPER_L: i32 = 0x0100_0056;
    pub const HYPER_R: i32 = 0x0100_0057;
    pub const ALT_GR: i32 = 0x0100_1103;
}

/// Modifier flags: Qt's `Qt::KeyboardModifier` values.
pub mod modifier {
    pub const NONE: u32 = 0;
    pub const SHIFT: u32 = 0x0200_0000;
    pub const CONTROL: u32 = 0x0400_0000;
    pub const ALT: u32 = 0x0800_0000;
    pub const META: u32 = 0x1000_0000;
    pub const KEYPAD: u32 = 0x2000_0000;
}

const ESC: u8 = 0x1b;

/// xterm's modifier parameter: 1 + Shift 1 + Alt 2 + Ctrl 4 + Meta 8.
fn modifier_param(m: u32) -> u32 {
    1 + u32::from(m & modifier::SHIFT != 0)
        + 2 * u32::from(m & modifier::ALT != 0)
        + 4 * u32::from(m & modifier::CONTROL != 0)
        + 8 * u32::from(m & modifier::META != 0)
}

/// CSI X, SS3 X (application mode) or CSI 1 ; m X.
fn cursor_key(letter: char, modifier: u32, ss3: bool) -> Vec<u8> {
    if modifier > 1 {
        return format!("\x1b[1;{modifier}{letter}").into_bytes();
    }
    format!("{}{letter}", if ss3 { "\x1bO" } else { "\x1b[" }).into_bytes()
}

/// CSI n ~ or CSI n ; m ~.
fn tilde_key(n: u32, modifier: u32) -> Vec<u8> {
    if modifier > 1 {
        return format!("\x1b[{n};{modifier}~").into_bytes();
    }
    format!("\x1b[{n}~").into_bytes()
}

/// Ctrl with `key`: its C0 code.
fn control_code(k: i32) -> Option<u8> {
    if (key::A..=key::Z).contains(&k) {
        return Some((k - key::A + 1) as u8);
    }
    Some(match k {
        key::AT | key::SPACE | key::DIGIT_2 => 0x00,
        key::BRACKET_LEFT | key::DIGIT_3 => 0x1b,
        key::BACKSLASH | key::DIGIT_4 => 0x1c,
        key::BRACKET_RIGHT | key::DIGIT_5 => 0x1d,
        key::ASCII_CIRCUM | key::DIGIT_6 => 0x1e,
        key::UNDERSCORE | key::MINUS | key::SLASH | key::DIGIT_7 => 0x1f,
        key::QUESTION | key::DIGIT_8 => 0x7f,
        _ => return None,
    })
}

/// `text` as UTF-8 with CR LF and LF as CR, without control characters other than TAB and CR (C0
/// with ESC, DEL, C1).
fn clean_text(text: &str) -> Vec<u8> {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\r' => {
                out.push('\r');
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
            }
            '\n' => out.push('\r'),
            '\t' => out.push('\t'),
            c if (c as u32) < 0x20 || c as u32 == 0x7f || ('\u{80}'..'\u{a0}').contains(&c) => {}
            c => out.push(c),
        }
    }
    out.into_bytes()
}

fn prefixed(alt: bool, bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len() + 1);
    if alt {
        out.push(ESC);
    }
    out.extend_from_slice(bytes);
    out
}

/// The bytes a key press sends (empty for keys that send nothing: modifiers alone, unknown keys):
///
/// * arrows, Home, End: CSI A/B/C/D/H/F, SS3 … with application cursor keys, CSI 1;m X with
///   modifiers (m = 1 + Shift 1 + Alt 2 + Ctrl 4 + Meta 8);
/// * Insert, Delete, Page Up, Page Down, F5-F12: CSI n ~ (CSI n;m ~); F1-F4: SS3 P/Q/R/S (CSI
///   1;m P);
/// * Enter: CR; Backspace: DEL (Ctrl: BS); Tab: HT; Shift+Tab (Backtab): CSI Z; Escape: ESC;
/// * Ctrl with a letter or @ [ \ ] ^ _ ? (and xterm's digits 2-8, Space): the C0 control code;
/// * Alt: ESC before what the key sends without it;
/// * anything else: the UTF-8 of `text`.
pub fn encode_key(k: i32, modifiers: u32, text: &str, modes: &InputModes) -> Vec<u8> {
    let m = modifiers & (modifier::SHIFT | modifier::CONTROL | modifier::ALT | modifier::META);
    let param = modifier_param(m);
    let alt = m & modifier::ALT != 0;
    let ctrl = m & modifier::CONTROL != 0;
    let shift = m & modifier::SHIFT != 0;
    let app = modes.application_cursor_keys;

    match k {
        key::UP => return cursor_key('A', param, app),
        key::DOWN => return cursor_key('B', param, app),
        key::RIGHT => return cursor_key('C', param, app),
        key::LEFT => return cursor_key('D', param, app),
        key::HOME => return cursor_key('H', param, app),
        key::END => return cursor_key('F', param, app),
        key::INSERT => return tilde_key(2, param),
        key::DELETE => return tilde_key(3, param),
        key::PAGE_UP => return tilde_key(5, param),
        key::PAGE_DOWN => return tilde_key(6, param),
        f if (key::F1..=key::F1 + 3).contains(&f) => {
            return cursor_key(['P', 'Q', 'R', 'S'][(f - key::F1) as usize], param, true);
        }
        f if (key::F1 + 4..=key::F12).contains(&f) => {
            const CODES: [u32; 8] = [15, 17, 18, 19, 20, 21, 23, 24];
            return tilde_key(CODES[(f - key::F1 - 4) as usize], param);
        }
        key::RETURN | key::ENTER => return prefixed(alt, b"\r"),
        key::BACKSPACE => return prefixed(alt, if ctrl { b"\x08" } else { b"\x7f" }),
        key::TAB => {
            if ctrl {
                return Vec::new(); // Ctrl+Tab moves the focus out (the view does not take it)
            }
            if shift {
                return b"\x1b[Z".to_vec();
            }
            return prefixed(alt, b"\t");
        }
        key::BACKTAB => {
            if ctrl {
                return Vec::new();
            }
            return b"\x1b[Z".to_vec();
        }
        key::ESCAPE => return prefixed(alt, &[ESC]),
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
        | key::SCROLL_LOCK => return Vec::new(),
        _ => {}
    }

    if ctrl {
        if let Some(code) = control_code(k) {
            return prefixed(alt, &[code]);
        }
        // Another layout's letter that gives a control character as its text.
        let mut chars = text.chars();
        if let (Some(c), None) = (chars.next(), chars.next())
            && (c as u32) < 0x20
        {
            return prefixed(alt, &[c as u8]);
        }
    }
    let bytes = clean_text(text);
    if bytes.is_empty() {
        return Vec::new();
    }
    prefixed(alt, &bytes)
}

/// A paste: line breaks (CR LF, LF) become CR, as typed; with bracketed paste between CSI 200 ~
/// and CSI 201 ~, every ESC of the text removed so the text cannot end the bracket itself.
pub fn encode_paste(text: &str, bracketed: bool) -> Vec<u8> {
    let body = clean_text(text);
    if !bracketed {
        return body;
    }
    [b"\x1b[200~".as_slice(), &body, b"\x1b[201~"].concat()
}

/// Committed text of an input method (or a plain key's text): its UTF-8, control characters but
/// TAB, CR and LF dropped.
pub fn encode_text(text: &str) -> Vec<u8> {
    clean_text(text)
}

/// Focus in / out (CSI I / CSI O) when the program asked for it (?1004), else empty.
pub fn encode_focus(focused: bool, modes: &InputModes) -> Vec<u8> {
    if !modes.focus_events {
        return Vec::new();
    }
    if focused {
        b"\x1b[I".to_vec()
    } else {
        b"\x1b[O".to_vec()
    }
}

/// What a mouse event is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum MouseEventKind {
    #[default]
    Press,
    Release,
    Move,
    WheelUp,
    WheelDown,
    WheelLeft,
    WheelRight,
}

/// A mouse event for the program.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MouseEvent {
    pub kind: MouseEventKind,
    /// 0 left, 1 middle, 2 right; -1 none (a move without a button).
    pub button: i32,
    /// The cell, 0-based.
    pub column: i32,
    pub row: i32,
    pub modifiers: u32,
}

/// Whether the program wants `event` reported (its MouseTracking mode).
pub fn mouse_wanted(event: &MouseEvent, modes: &InputModes) -> bool {
    let wheel = event.kind >= MouseEventKind::WheelUp;
    match modes.mouse_tracking {
        MouseTracking::Off => false,
        MouseTracking::X10 => event.kind == MouseEventKind::Press || wheel,
        MouseTracking::Click => event.kind != MouseEventKind::Move,
        MouseTracking::Drag => event.kind != MouseEventKind::Move || event.button >= 0,
        MouseTracking::Motion => true,
    }
}

/// The report of `event`: SGR (CSI < b ; x ; y M/m) with ?1006, else xterm's CSI M b x y with
/// coordinates up to 223 (empty beyond). Empty when the program does not want it.
pub fn encode_mouse(event: &MouseEvent, modes: &InputModes) -> Vec<u8> {
    if !mouse_wanted(event, modes) {
        return Vec::new();
    }
    let sgr = modes.mouse_sgr;
    let button = event.button.clamp(-1, 2);
    let mut code = match event.kind {
        MouseEventKind::Press => {
            if button < 0 {
                return Vec::new();
            }
            button
        }
        MouseEventKind::Release => {
            if sgr && button >= 0 {
                button
            } else {
                3
            }
        }
        MouseEventKind::Move => (if button < 0 { 3 } else { button }) + 32,
        MouseEventKind::WheelUp => 64,
        MouseEventKind::WheelDown => 65,
        MouseEventKind::WheelLeft => 66,
        MouseEventKind::WheelRight => 67,
    };
    if modes.mouse_tracking != MouseTracking::X10 {
        if event.modifiers & modifier::SHIFT != 0 {
            code += 4;
        }
        if event.modifiers & (modifier::ALT | modifier::META) != 0 {
            code += 8;
        }
        if event.modifiers & modifier::CONTROL != 0 {
            code += 16;
        }
    }
    let x = event.column.max(0) + 1;
    let y = event.row.max(0) + 1;
    if sgr {
        let end = if event.kind == MouseEventKind::Release {
            'm'
        } else {
            'M'
        };
        return format!("\x1b[<{code};{x};{y}{end}").into_bytes();
    }
    if x > 223 || y > 223 {
        return Vec::new();
    }
    vec![
        ESC,
        b'[',
        b'M',
        (32 + code) as u8,
        (32 + x) as u8,
        (32 + y) as u8,
    ]
}
