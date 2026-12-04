//! The terminal emulator: a [`Parser`] feeding a [`Screen`] — what each escape sequence means
//! (docs/CODE-TERMINAL.md "Supported sequences"), the modes a program sets for its input (cursor
//! keys, mouse reporting, bracketed paste), the window title and working directory it reports,
//! and the replies it asks for (cursor position, device attributes).
//!
//! ```
//! use brulion_term::{Event, Terminal};
//! let mut t = Terminal::new(80, 24, 5000);
//! t.feed("\x1b[1;31mzażółć\x1b[0m gęślą jaźń\r\n\x1b[6n".as_bytes());
//! assert_eq!(t.screen().line(0).trimmed_text(), "zażółć gęślą jaźń");
//! assert_eq!(t.take_events(), vec![Event::Reply(b"\x1b[2;1R".to_vec())]);
//! ```
//!
//! No I/O of its own (docs/RUST.md R7): what the C++ `Terminal` emits as Qt signals is queued as
//! [`Event`]s the host takes with [`Terminal::take_events`] — the replies to write to the program,
//! the bell, a new title or working directory, new input modes.
//!
//! Never touches the clipboard: OSC 52 (set / query the clipboard) is ignored, so a program — or
//! a file shown with cat — can neither read nor replace what the user copied.

use crate::cell::{Color, attr};
use crate::parser::{CsiParams, Parser, ParserHandler};
use crate::screen::{Charset, CursorShape, Screen};

const MAX_TITLE_LENGTH: usize = 256;

/// Which mouse events the program asked for (DECSET 9, 1000, 1002, 1003).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum MouseTracking {
    #[default]
    Off,
    X10,
    Click,
    Drag,
    Motion,
}

/// The modes that change what the terminal's input sends (keys.rs).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct InputModes {
    /// DECCKM (?1): cursor keys send SS3 A … instead of CSI A ….
    pub application_cursor_keys: bool,
    /// DECKPAM / DECKPNM: stored; the keypad sends what its keys say either way.
    pub application_keypad: bool,
    /// ?2004: pastes come between CSI 200 ~ and CSI 201 ~.
    pub bracketed_paste: bool,
    /// ?1004: focus in and out are reported (CSI I, CSI O).
    pub focus_events: bool,
    pub mouse_tracking: MouseTracking,
    /// ?1006: mouse reports as CSI < b ; x ; y M/m (no limit on coordinates).
    pub mouse_sgr: bool,
    /// ?2026: the program draws a frame; the view may wait for its end before painting.
    pub synchronized_output: bool,
}

/// What happened that the host acts on (the C++ Terminal's signals).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// Bytes for the program's input: answers to its queries (DSR, DA, DECRQM, OSC colour
    /// queries).
    Reply(Vec<u8>),
    Bell,
    TitleChanged(String),
    WorkingDirectoryChanged(String),
    /// InputModes changed.
    ModesChanged,
}

/// "rgb:rrrr/gggg/bbbb" of 0xRRGGBB (XParseColor's form, as xterm answers).
fn x_color(rgb: u32) -> String {
    let channel = |v: u32| format!("{:04x}", v * 257);
    format!(
        "rgb:{}/{}/{}",
        channel((rgb >> 16) & 0xff),
        channel((rgb >> 8) & 0xff),
        channel(rgb & 0xff)
    )
}

/// The extended colour (38 / 48 / 58) starting at params[i]: its value and the index of its last
/// parameter. None when it is malformed (the rest of the SGR is then ignored, as xterm does).
fn extended_color(p: &CsiParams, i: usize) -> Option<(Color, usize)> {
    let byte = |v: i32| u8::try_from(v.max(0)).ok();
    if i + 1 < p.count && p.sub[i + 1] {
        // 38:5:n, 38:2:cs:r:g:b or 38:2:r:g:b (sub-parameters).
        let mut j = i + 1;
        let mut subs = [0i32; 6];
        let mut n = 0;
        while j < p.count && p.sub[j] {
            if n < 6 {
                subs[n] = p.values[j];
                n += 1;
            }
            j += 1;
        }
        let last = j - 1;
        if n >= 2 && subs[0] == 5 {
            let index = u8::try_from(subs[1]).ok()?;
            return Some((Color::indexed(index), last));
        }
        if subs[0] == 2 && n >= 4 {
            let at = if n >= 5 { 2 } else { 1 };
            let (r, g, b) = (byte(subs[at])?, byte(subs[at + 1])?, byte(subs[at + 2])?);
            return Some((Color::rgb(r, g, b), last));
        }
        return None;
    }
    // 38;5;n or 38;2;r;g;b.
    if i + 1 >= p.count {
        return None;
    }
    match p.values[i + 1] {
        5 => {
            if i + 2 >= p.count {
                return None;
            }
            let index = u8::try_from(p.values[i + 2]).ok()?;
            Some((Color::indexed(index), i + 2))
        }
        2 => {
            if i + 4 >= p.count {
                return None;
            }
            let (r, g, b) = (
                byte(p.values[i + 2])?,
                byte(p.values[i + 3])?,
                byte(p.values[i + 4])?,
            );
            Some((Color::rgb(r, g, b), i + 4))
        }
        _ => None,
    }
}

/// Whether `part` of a URL is valid as QUrl in strict mode wants every component: a '%' starts a
/// two-digit escape, and blanks, controls and `"<>\^`{|}` and DEL are not there unescaped
/// (anything beyond ASCII is).
fn valid_url_part(part: &str) -> bool {
    let b = part.as_bytes();
    (0..b.len()).all(|i| {
        let c = b[i];
        if c == b'%' {
            return b.len() > i + 2 && b[i + 1].is_ascii_hexdigit() && b[i + 2].is_ascii_hexdigit();
        }
        c >= 0x80 || !(c <= 0x20 || b"\"<>\\^`{|}\x7f".contains(&c))
    })
}

/// Whether `authority` (user info, host, port) is one QUrl takes: a host of letters and digits of
/// any script (an internationalised name), ASCII's "-._~!$&'()*+,;=" and escapes, or an IPv6
/// address in brackets; a port of digits.
fn valid_authority(authority: &str) -> bool {
    let host_port = match authority.rfind('@') {
        Some(at) => {
            if !valid_url_part(&authority[..at]) {
                return false;
            }
            &authority[at + 1..]
        }
        None => authority,
    };
    if let Some(v6) = host_port.strip_prefix('[') {
        let Some(close) = v6.find(']') else {
            return false;
        };
        let after = &v6[close + 1..];
        return v6[..close]
            .bytes()
            .all(|c| c.is_ascii_hexdigit() || c == b':' || c == b'.')
            && (after.is_empty()
                || after
                    .strip_prefix(':')
                    .is_some_and(|p| p.bytes().all(|c| c.is_ascii_digit())));
    }
    let (host, port) = match host_port.rfind(':') {
        Some(colon) => (&host_port[..colon], Some(&host_port[colon + 1..])),
        None => (host_port, None),
    };
    port.is_none_or(|p| p.bytes().all(|c| c.is_ascii_digit()))
        && valid_url_part(host)
        && host.chars().all(|c| {
            if c.is_ascii() {
                c.is_ascii_alphanumeric() || "-._~!$&'()*+,;=%".contains(c)
            } else {
                c.is_alphanumeric()
            }
        })
}

/// The path of a `file:` URL (OSC 7: file://host/path, percent-encoded); None when `url` is no
/// valid `file:` URL — as QUrl in strict mode reads the shells' OSC 7: every component valid
/// (valid_url_part()), the host a name or an address (valid_authority()), the path's escapes
/// decoded as `QString::fromUtf8` reads bytes.
fn file_url_path(url: &str) -> Option<String> {
    let colon = url.find(':')?;
    let scheme = &url[..colon];
    if !scheme.eq_ignore_ascii_case("file") {
        return None;
    }
    let rest = &url[colon + 1..];
    let (rest, fragment) = match rest.find('#') {
        Some(hash) => (&rest[..hash], Some(&rest[hash + 1..])),
        None => (rest, None),
    };
    let (rest, query) = match rest.find('?') {
        Some(q) => (&rest[..q], Some(&rest[q + 1..])),
        None => (rest, None),
    };
    if !query.is_none_or(valid_url_part) || !fragment.is_none_or(valid_url_part) {
        return None;
    }
    let path = match rest.strip_prefix("//") {
        Some(after) => {
            let slash = after.find('/').unwrap_or(after.len());
            if !valid_authority(&after[..slash]) {
                return None;
            }
            &after[slash..]
        }
        None => rest,
    };
    if !valid_url_part(path) {
        return None;
    }
    let bytes = path.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            out.push(u8::from_str_radix(&path[i + 1..i + 3], 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    Some(utf8_lossy(&out))
}

/// `bytes` as text the way `QString::fromUtf8` reads them (OSC strings: titles, URIs): a byte that
/// starts no valid sequence — an invalid, overlong, surrogate or cut-short one — is one U+FFFD
/// (one per byte, not one per maximal invalid subpart as `String::from_utf8_lossy` has it).
pub(crate) fn utf8_lossy(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let width = match bytes[i] {
            0x00..=0x7f => 1,
            0xc2..=0xdf => 2,
            0xe0..=0xef => 3,
            0xf0..=0xf4 => 4,
            _ => 0,
        };
        let decoded = (width > 0 && i + width <= bytes.len())
            .then(|| std::str::from_utf8(&bytes[i..i + width]).ok())
            .flatten();
        match decoded {
            Some(s) => {
                out.push_str(s);
                i += width;
            }
            None => {
                out.push('\u{FFFD}');
                i += 1;
            }
        }
    }
    out
}

/// What the parser's actions do to the screen (the part of the terminal a feed borrows).
#[derive(Debug, Clone)]
struct State {
    screen: Screen,
    modes: InputModes,
    title: String,
    working_directory: String,
    colors: Option<[u32; 3]>,
    events: Vec<Event>,
}

/// The terminal emulator (see the module's documentation).
#[derive(Debug, Clone)]
pub struct Terminal {
    parser: Parser,
    state: State,
}

impl Default for Terminal {
    fn default() -> Self {
        Terminal::new(80, 24, 5000)
    }
}

impl Terminal {
    pub fn new(columns: i32, rows: i32, scrollback_limit: i32) -> Self {
        Terminal {
            parser: Parser::new(),
            state: State {
                screen: Screen::new(columns, rows, scrollback_limit),
                modes: InputModes::default(),
                title: String::new(),
                working_directory: String::new(),
                colors: None,
                events: Vec::new(),
            },
        }
    }

    /// Output of the program (any split: UTF-8 and sequences continue across calls).
    pub fn feed(&mut self, data: &[u8]) {
        self.parser.feed(data, &mut self.state);
    }

    pub fn screen(&self) -> &Screen {
        &self.state.screen
    }

    pub fn screen_mut(&mut self) -> &mut Screen {
        &mut self.state.screen
    }

    pub fn modes(&self) -> &InputModes {
        &self.state.modes
    }

    /// The title the program set (OSC 0 / 2), "" when none.
    pub fn title(&self) -> &str {
        &self.state.title
    }

    /// The working directory the shell reported (OSC 7 with a file: URL), "" when none.
    pub fn working_directory(&self) -> &str {
        &self.state.working_directory
    }

    /// What happened since the last call, in order.
    pub fn take_events(&mut self) -> Vec<Event> {
        std::mem::take(&mut self.state.events)
    }

    pub fn resize(&mut self, columns: i32, rows: i32) {
        self.state.screen.resize(columns, rows);
    }

    /// Everything back to a new terminal's state: the screens, the scrollback, modes, title.
    pub fn reset(&mut self) {
        self.parser.reset();
        let s = &mut self.state;
        s.screen.reset();
        s.screen.clear_history();
        s.set_modes(InputModes::default());
        s.set_title(String::new());
        if !s.working_directory.is_empty() {
            s.working_directory.clear();
            s.events.push(Event::WorkingDirectoryChanged(String::new()));
        }
    }

    /// The colours OSC 10 / 11 / 12 queries are answered with (0xRRGGBB); none are answered
    /// before.
    pub fn set_reported_colors(&mut self, foreground: u32, background: u32, cursor: u32) {
        self.state.colors = Some([
            foreground & 0xff_ffff,
            background & 0xff_ffff,
            cursor & 0xff_ffff,
        ]);
    }
}

impl State {
    fn set_modes(&mut self, modes: InputModes) {
        if modes == self.modes {
            return;
        }
        self.modes = modes;
        self.events.push(Event::ModesChanged);
    }

    fn reply(&mut self, data: impl Into<Vec<u8>>) {
        self.events.push(Event::Reply(data.into()));
    }

    fn set_title(&mut self, title: String) {
        if title == self.title {
            return;
        }
        self.title = title.clone();
        self.events.push(Event::TitleChanged(title));
    }

    fn select_graphic_rendition(&mut self, p: &CsiParams) {
        let pen = self.screen.pen_mut();
        if p.count == 0 {
            pen.fg = Color::DEFAULT;
            pen.bg = Color::DEFAULT;
            pen.attrs = 0;
            return;
        }
        let mut i = 0;
        while i < p.count {
            if p.sub[i] {
                i += 1;
                continue; // a sub-parameter of something not taking any
            }
            let v = p.values[i].max(0);
            match v {
                0 => {
                    pen.fg = Color::DEFAULT;
                    pen.bg = Color::DEFAULT;
                    pen.attrs = 0;
                }
                1 => pen.attrs |= attr::BOLD,
                2 => pen.attrs |= attr::DIM,
                3 => pen.attrs |= attr::ITALIC,
                4 => {
                    pen.attrs &= !(attr::UNDERLINE | attr::DOUBLE_UNDERLINE);
                    if i + 1 < p.count && p.sub[i + 1] {
                        // 4:0 none, 4:1 single, 4:2 double, 4:3 curly / 4:4 dotted / 4:5 dashed
                        // (single here).
                        i += 1;
                        let style = p.values[i];
                        if style == 2 {
                            pen.attrs |= attr::DOUBLE_UNDERLINE;
                        } else if style != 0 {
                            pen.attrs |= attr::UNDERLINE;
                        }
                        while i + 1 < p.count && p.sub[i + 1] {
                            i += 1;
                        }
                    } else {
                        pen.attrs |= attr::UNDERLINE;
                    }
                }
                5 | 6 => pen.attrs |= attr::BLINK,
                7 => pen.attrs |= attr::INVERSE,
                8 => pen.attrs |= attr::INVISIBLE,
                9 => pen.attrs |= attr::STRIKETHROUGH,
                21 => pen.attrs = (pen.attrs & !attr::UNDERLINE) | attr::DOUBLE_UNDERLINE,
                22 => pen.attrs &= !(attr::BOLD | attr::DIM),
                23 => pen.attrs &= !attr::ITALIC,
                24 => pen.attrs &= !(attr::UNDERLINE | attr::DOUBLE_UNDERLINE),
                25 => pen.attrs &= !attr::BLINK,
                27 => pen.attrs &= !attr::INVERSE,
                28 => pen.attrs &= !attr::INVISIBLE,
                29 => pen.attrs &= !attr::STRIKETHROUGH,
                38 | 48 | 58 => {
                    let Some((color, last)) = extended_color(p, i) else {
                        return;
                    };
                    if v == 38 {
                        pen.fg = color;
                    } else if v == 48 {
                        pen.bg = color;
                    }
                    // 58: the underline's colour — not drawn in its own colour.
                    i = last;
                }
                39 => pen.fg = Color::DEFAULT,
                49 => pen.bg = Color::DEFAULT,
                53 => pen.attrs |= attr::OVERLINE,
                55 => pen.attrs &= !attr::OVERLINE,
                30..=37 => pen.fg = Color::indexed((v - 30) as u8),
                40..=47 => pen.bg = Color::indexed((v - 40) as u8),
                90..=97 => pen.fg = Color::indexed((v - 90 + 8) as u8),
                100..=107 => pen.bg = Color::indexed((v - 100 + 8) as u8),
                _ => {}
            }
            i += 1;
        }
    }

    fn set_ansi_mode(&mut self, mode: i32, on: bool) {
        match mode {
            4 => self.screen.set_insert_mode(on),
            20 => self.screen.set_new_line_mode(on),
            _ => {}
        }
    }

    fn set_private_mode(&mut self, mode: i32, on: bool) {
        let s = &mut self.screen;
        let mut modes = self.modes;
        let mouse = |modes: &mut InputModes, tracking: MouseTracking| {
            if on {
                modes.mouse_tracking = tracking;
            } else if modes.mouse_tracking == tracking {
                modes.mouse_tracking = MouseTracking::Off;
            }
        };
        match mode {
            1 => modes.application_cursor_keys = on,
            5 => s.set_reverse_video(on),
            6 => s.set_origin_mode(on),
            7 => s.set_auto_wrap(on),
            9 => mouse(&mut modes, MouseTracking::X10),
            12 => {
                let shape = s.cursor_shape();
                s.set_cursor_style(shape, on);
            }
            25 => s.set_cursor_visible(on),
            47 => s.set_alternate_screen(on, false),
            1000 => mouse(&mut modes, MouseTracking::Click),
            1002 => mouse(&mut modes, MouseTracking::Drag),
            1003 => mouse(&mut modes, MouseTracking::Motion),
            1004 => modes.focus_events = on,
            1006 => modes.mouse_sgr = on,
            // Cleared when leaving it.
            1047 => s.set_alternate_screen(on, !on),
            1048 => {
                if on {
                    s.save_cursor();
                } else {
                    s.restore_cursor();
                }
            }
            1049 => {
                if on {
                    s.save_cursor();
                    s.set_alternate_screen(true, true);
                } else {
                    s.set_alternate_screen(false, false);
                    s.restore_cursor();
                }
            }
            2004 => modes.bracketed_paste = on,
            2026 => modes.synchronized_output = on,
            2027 => s.set_grapheme_clusters(on),
            _ => {}
        }
        self.set_modes(modes);
    }

    fn private_mode_state(&self, mode: i32) -> i32 {
        let s = &self.screen;
        let m = &self.modes;
        let state = |on: bool| if on { 1 } else { 2 };
        match mode {
            1 => state(m.application_cursor_keys),
            5 => state(s.reverse_video()),
            6 => state(s.origin_mode()),
            7 => state(s.auto_wrap()),
            9 => state(m.mouse_tracking == MouseTracking::X10),
            12 => state(s.cursor_blinking()),
            25 => state(s.cursor_visible()),
            47 | 1047 | 1049 => state(s.alternate_screen()),
            1000 => state(m.mouse_tracking == MouseTracking::Click),
            1002 => state(m.mouse_tracking == MouseTracking::Drag),
            1003 => state(m.mouse_tracking == MouseTracking::Motion),
            1004 => state(m.focus_events),
            1006 => state(m.mouse_sgr),
            2004 => state(m.bracketed_paste),
            2026 => state(m.synchronized_output),
            2027 => state(s.grapheme_clusters()),
            _ => 0,
        }
    }

    fn cursor_report(&self) -> (usize, usize) {
        let s = &self.screen;
        let row = s.cursor_row() - if s.origin_mode() { s.scroll_top() } else { 0 };
        (row + 1, s.cursor_column() + 1)
    }
}

impl ParserHandler for State {
    fn print(&mut self, cp: char) {
        // C1 controls arriving as UTF-8 characters are neither shown nor obeyed.
        if ('\u{80}'..'\u{a0}').contains(&cp) {
            return;
        }
        self.screen.print(cp);
    }

    fn execute(&mut self, control: u8) {
        match control {
            0x07 => self.events.push(Event::Bell),
            0x08 => self.screen.backspace(),
            0x09 => self.screen.tab(1),
            0x0a..=0x0c => self.screen.line_feed(),
            0x0d => self.screen.carriage_return(),
            0x0e => self.screen.shift_out(),
            0x0f => self.screen.shift_in(),
            _ => {}
        }
    }

    fn esc_dispatch(&mut self, intermediates: &[u8], final_byte: u8) {
        if intermediates.is_empty() {
            match final_byte {
                b'7' => self.screen.save_cursor(),
                b'8' => self.screen.restore_cursor(),
                b'D' => self.screen.index(),
                b'E' => self.screen.next_line(),
                b'H' => self.screen.set_tab_stop(),
                b'M' => self.screen.reverse_index(),
                b'Z' => self.reply(&b"\x1b[?62;22c"[..]), // DECID: as DA
                b'c' => {
                    // RIS (the scrollback, title and working directory stay)
                    self.screen.reset();
                    self.set_modes(InputModes::default());
                }
                b'=' => {
                    let modes = InputModes {
                        application_keypad: true,
                        ..self.modes
                    };
                    self.set_modes(modes);
                }
                b'>' => {
                    let modes = InputModes {
                        application_keypad: false,
                        ..self.modes
                    };
                    self.set_modes(modes);
                }
                _ => {} // ST (\), SS2, SS3 and the rest
            }
            return;
        }
        let [i] = intermediates else {
            return;
        };
        if *i == b'#' && final_byte == b'8' {
            self.screen.alignment_test();
            return;
        }
        if *i == b'(' || *i == b')' {
            let slot = u8::from(*i == b')');
            match final_byte {
                b'0' => self
                    .screen
                    .designate_charset(slot, Charset::DecSpecialGraphics),
                b'A' => self.screen.designate_charset(slot, Charset::Uk),
                b'B' => self.screen.designate_charset(slot, Charset::Ascii),
                _ => {}
            }
        }
    }

    fn csi_dispatch(&mut self, p: &CsiParams, intermediates: &[u8], prefix: u8, final_byte: u8) {
        if !intermediates.is_empty() {
            let [i] = intermediates else {
                return;
            };
            if *i == b' ' && final_byte == b'q' && prefix == 0 {
                // DECSCUSR
                let style = match p.at(0, 0, false) {
                    0 | 1 => Some((CursorShape::Block, true)),
                    2 => Some((CursorShape::Block, false)),
                    3 => Some((CursorShape::Underline, true)),
                    4 => Some((CursorShape::Underline, false)),
                    5 => Some((CursorShape::Bar, true)),
                    6 => Some((CursorShape::Bar, false)),
                    _ => None,
                };
                if let Some((shape, blinking)) = style {
                    self.screen.set_cursor_style(shape, blinking);
                }
            } else if *i == b'!' && final_byte == b'p' && prefix == 0 {
                // DECSTR
                self.screen.soft_reset();
                let modes = InputModes {
                    application_cursor_keys: false,
                    application_keypad: false,
                    ..self.modes
                };
                self.set_modes(modes);
            } else if *i == b'$' && final_byte == b'p' {
                // DECRQM
                let mode = p.at(0, 0, false);
                let mut state = 0;
                if prefix == b'?' {
                    state = self.private_mode_state(mode);
                } else if prefix == 0 && (mode == 4 || mode == 20) {
                    let on = if mode == 4 {
                        self.screen.insert_mode()
                    } else {
                        self.screen.new_line_mode()
                    };
                    state = if on { 1 } else { 2 };
                }
                let q = if prefix == b'?' { "?" } else { "" };
                self.reply(format!("\x1b[{q}{mode};{state}$y"));
            }
            return;
        }

        if prefix == b'?' {
            match final_byte {
                b'h' | b'l' => {
                    for i in 0..p.count {
                        if !p.sub[i] && p.values[i] >= 0 {
                            self.set_private_mode(p.values[i], final_byte == b'h');
                        }
                    }
                }
                b'n' => {
                    // DECXCPR
                    if p.at(0, 0, false) == 6 {
                        let (row, column) = self.cursor_report();
                        self.reply(format!("\x1b[?{row};{column}R"));
                    }
                }
                // DECSED, DECSEL: as ED, EL (no protected cells)
                b'J' => self.screen.erase_in_display(p.at(0, 0, false)),
                b'K' => self.screen.erase_in_line(p.at(0, 0, false)),
                _ => {}
            }
            return;
        }
        if prefix == b'>' {
            if final_byte == b'c' && p.at(0, 0, false) == 0 {
                // DA2: a VT220, firmware 10
                self.reply(&b"\x1b[>1;10;0c"[..]);
            }
            return;
        }
        if prefix != 0 {
            return;
        }

        let s = &mut self.screen;
        let one = p.at(0, 1, true);
        match final_byte {
            b'@' => s.insert_chars(one),
            b'A' => s.move_up(one),
            b'B' => s.move_down(one),
            b'C' | b'a' => s.move_forward(one),
            b'D' => s.move_backward(one),
            b'E' => {
                s.move_down(one);
                s.carriage_return();
            }
            b'F' => {
                s.move_up(one);
                s.carriage_return();
            }
            b'G' | b'`' => s.move_to_column(one - 1),
            b'H' | b'f' => s.move_to(one - 1, p.at(1, 1, true) - 1),
            b'I' => s.tab(one),
            b'J' => s.erase_in_display(p.at(0, 0, false)),
            b'K' => s.erase_in_line(p.at(0, 0, false)),
            b'L' => s.insert_lines(one),
            b'M' => s.delete_lines(one),
            b'P' => s.delete_chars(one),
            b'S' => s.scroll_up(one),
            b'T' => {
                // (five parameters: xterm's mouse highlight tracking)
                if p.count <= 1 {
                    s.scroll_down(one);
                }
            }
            b'X' => s.erase_chars(one),
            b'Z' => s.back_tab(one),
            b'b' => s.repeat_last(one),
            b'c' => {
                if p.at(0, 0, false) == 0 {
                    // DA: a VT220 with ANSI colour
                    self.reply(&b"\x1b[?62;22c"[..]);
                }
            }
            b'd' => s.move_to_row(one - 1),
            b'e' => s.move_down(one),
            b'g' => s.clear_tab_stop(p.at(0, 0, false)),
            b'h' | b'l' => {
                for i in 0..p.count {
                    if !p.sub[i] && p.values[i] >= 0 {
                        self.set_ansi_mode(p.values[i], final_byte == b'h');
                    }
                }
            }
            b'm' => self.select_graphic_rendition(p),
            b'n' => match p.at(0, 0, false) {
                5 => self.reply(&b"\x1b[0n"[..]),
                6 => {
                    let (row, column) = self.cursor_report();
                    self.reply(format!("\x1b[{row};{column}R"));
                }
                _ => {}
            },
            b'r' => {
                let rows = s.rows() as i32;
                s.set_scroll_region(one - 1, p.at(1, rows, true) - 1);
            }
            b's' if p.count == 0 => s.save_cursor(),
            b't' => {
                if p.at(0, 0, false) == 18 {
                    let (rows, columns) = (s.rows(), s.columns());
                    self.reply(format!("\x1b[8;{rows};{columns}t"));
                }
            }
            b'u' if p.count == 0 => s.restore_cursor(),
            _ => {}
        }
    }

    fn osc_dispatch(&mut self, data: &[u8]) {
        let (head, payload) = match data.iter().position(|&b| b == b';') {
            Some(at) => (&data[..at], &data[at + 1..]),
            None => (data, &data[data.len()..]),
        };
        // (QByteArray::toInt: an optional sign and digits, blanks around.)
        let Some(command) = std::str::from_utf8(head)
            .ok()
            .and_then(|h| h.trim().parse::<i64>().ok())
        else {
            return;
        };
        match command {
            0 | 2 => {
                let mut title: String = utf8_lossy(payload)
                    .chars()
                    .filter(|&c| {
                        !((c as u32) < 0x20
                            || c as u32 == 0x7f
                            || ('\u{80}'..'\u{a0}').contains(&c))
                    })
                    .collect();
                // (At most MAX_TITLE_LENGTH UTF-16 units, as the C++ terminal cuts it.)
                let mut units = 0;
                if let Some((end, _)) = title.char_indices().find(|&(_, c)| {
                    units += c.len_utf16();
                    units > MAX_TITLE_LENGTH
                }) {
                    title.truncate(end);
                }
                self.set_title(title);
            }
            7 => {
                // file://host/path (percent-encoded); other schemes are other programs' business.
                let url = utf8_lossy(payload);
                let Some(path) = file_url_path(&url) else {
                    return;
                };
                if path.is_empty() || path == self.working_directory {
                    return;
                }
                self.working_directory = path.clone();
                self.events.push(Event::WorkingDirectoryChanged(path));
            }
            8 => {
                // OSC 8 ; params ; URI — an empty URI ends the link.
                let Some(at) = payload.iter().position(|&b| b == b';') else {
                    return;
                };
                let uri = utf8_lossy(&payload[at + 1..]);
                let link = if uri.is_empty() {
                    0
                } else {
                    self.screen.hyperlink_id(&uri)
                };
                self.screen.pen_mut().link = link;
            }
            10..=12 => {
                // Only queries are answered; programs cannot change the view's colours.
                if payload == b"?"
                    && let Some(colors) = self.colors
                {
                    let color = x_color(colors[(command - 10) as usize]);
                    self.reply(format!("\x1b]{command};{color}\x1b\\"));
                }
            }
            // 52: the clipboard — never read or written for the program (docs/CODE-TERMINAL.md
            // "Security").
            _ => {}
        }
    }
}
