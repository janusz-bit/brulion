//! Keys as the editor gets them, their notation (`<Esc>`, `<C-r>`…), and the engine's tokens.

/// Key codes: Qt's `Qt::Key` values, so that the C++ facade passes its key events unchanged.
pub mod key {
    pub const SPACE: i32 = 0x20;
    pub const A: i32 = 0x41;
    pub const Z: i32 = 0x5a;
    pub const BRACKET_LEFT: i32 = 0x5b;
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
    pub const F1: i32 = 0x0100_0030;
    pub const SUPER_L: i32 = 0x0100_0053;
    pub const SUPER_R: i32 = 0x0100_0054;
    pub const HYPER_L: i32 = 0x0100_0056;
    pub const HYPER_R: i32 = 0x0100_0057;
    pub const ALT_GR: i32 = 0x0100_1103;
    pub const MODE_SWITCH: i32 = 0x0100_117e;
    pub const DEAD_GRAVE: i32 = 0x0100_1250;
    pub const DEAD_LONGSOLIDUSOVERLAY: i32 = 0x0100_1293;
}

/// Modifier flags: Qt's `Qt::KeyboardModifier` values.
pub mod modifier {
    pub const NONE: u32 = 0;
    pub const SHIFT: u32 = 0x0200_0000;
    pub const CONTROL: u32 = 0x0400_0000;
    pub const ALT: u32 = 0x0800_0000;
    pub const META: u32 = 0x1000_0000;
    pub const KEYPAD: u32 = 0x2000_0000;
    pub const GROUP_SWITCH: u32 = 0x4000_0000;
}

/// A key as the editor got it: its code ([`key`]), its modifiers ([`modifier`]) and the text it
/// types.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct Key {
    pub key: i32,
    pub modifiers: u32,
    pub text: String,
}

impl Key {
    /// A key that types `text` (one character; the tests' and the dot repeat's keys).
    pub fn from_text(text: &str) -> Key {
        let mut k = Key {
            text: text.to_owned(),
            ..Key::default()
        };
        let mut chars = text.chars();
        if let (Some(c), None) = (chars.next(), chars.next())
            && c.len_utf16() == 1
        {
            if c.is_ascii_uppercase() {
                k.key = c as i32;
            } else if c.is_ascii_lowercase() {
                k.key = c.to_ascii_uppercase() as i32;
            } else if (c as u32) < 0x80 {
                k.key = c as i32;
            }
        }
        k
    }

    /// `key` with `modifiers` and no text (Esc, Enter, Ctrl+R…).
    pub fn special(key: i32, modifiers: u32) -> Key {
        Key {
            key,
            modifiers,
            text: String::new(),
        }
    }
}

/// Keys written as Vim writes them in mappings: characters as themselves, `<Esc> <CR> <BS> <Del>
/// <Tab> <Left> <Right> <Up> <Down> <Home> <End> <PageUp> <PageDown> <Space> <lt>`, `<C-x>`
/// (Ctrl+x), `<A-x>`, `<C-[>` (the tests' and the self-tests' keys).
pub fn keys_from_notation(s: &str) -> Vec<Key> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < s.len() {
        if s.as_bytes()[i] == b'<'
            && let Some(j) = s[i + 1..].find('>').map(|j| i + 1 + j)
            && j > i + 1
        {
            let name = s[i + 1..j].to_lowercase();
            let named = match name.as_str() {
                "esc" => Some(Key::special(key::ESCAPE, 0)),
                "cr" | "enter" | "return" => Some(Key::special(key::RETURN, 0)),
                "bs" => Some(Key::special(key::BACKSPACE, 0)),
                "del" => Some(Key::special(key::DELETE, 0)),
                "tab" => Some(Key::special(key::TAB, 0)),
                "s-tab" => Some(Key::special(key::BACKTAB, modifier::SHIFT)),
                "left" => Some(Key::special(key::LEFT, 0)),
                "right" => Some(Key::special(key::RIGHT, 0)),
                "up" => Some(Key::special(key::UP, 0)),
                "down" => Some(Key::special(key::DOWN, 0)),
                "home" => Some(Key::special(key::HOME, 0)),
                "end" => Some(Key::special(key::END, 0)),
                "pageup" => Some(Key::special(key::PAGE_UP, 0)),
                "pagedown" => Some(Key::special(key::PAGE_DOWN, 0)),
                "insert" => Some(Key::special(key::INSERT, 0)),
                "lt" => Some(Key::from_text("<")),
                "space" => Some(Key::from_text(" ")),
                "c-[" => Some(Key::special(key::BRACKET_LEFT, modifier::CONTROL)),
                _ => {
                    let b = name.as_bytes();
                    if b.len() == 3
                        && (b[0] == b'c' || b[0] == b'a')
                        && b[1] == b'-'
                        && b[2].is_ascii_lowercase()
                    {
                        let letter = b[2] - b'a';
                        let ctrl = b[0] == b'c';
                        let mut k = Key::special(
                            key::A + i32::from(letter),
                            if ctrl {
                                modifier::CONTROL
                            } else {
                                modifier::ALT
                            },
                        );
                        if ctrl {
                            k.text = char::from(letter + 1).to_string();
                        }
                        Some(k)
                    } else {
                        None
                    }
                }
            };
            if let Some(k) = named {
                out.push(k);
                i = j + 1;
                continue;
            }
        }
        let c = s[i..].chars().next().unwrap_or('\0');
        out.push(Key::from_text(&s[i..i + c.len_utf8()]));
        i += c.len_utf8();
    }
    out
}

/// The same the other way: keys written as [`keys_from_notation`] reads them (a macro's text in
/// its register).
pub fn keys_to_notation(keys: &[Key]) -> String {
    let mut out = String::new();
    for k in keys {
        let mods = k.modifiers & !(modifier::KEYPAD | modifier::GROUP_SWITCH);
        let ctrl = mods & modifier::CONTROL != 0;
        let alt = mods & modifier::ALT != 0;
        let first = k.text.chars().next().map(|c| c as u32);
        let name = match k.key {
            key::ESCAPE => Some("<Esc>"),
            key::RETURN | key::ENTER => Some("<CR>"),
            key::BACKSPACE => Some("<BS>"),
            key::DELETE => Some("<Del>"),
            key::TAB => Some("<Tab>"),
            key::BACKTAB => Some("<S-Tab>"),
            key::LEFT => Some("<Left>"),
            key::RIGHT => Some("<Right>"),
            key::UP => Some("<Up>"),
            key::DOWN => Some("<Down>"),
            key::HOME => Some("<Home>"),
            key::END => Some("<End>"),
            key::PAGE_UP => Some("<PageUp>"),
            key::PAGE_DOWN => Some("<PageDown>"),
            key::INSERT => Some("<Insert>"),
            _ => None,
        };
        if k.key == key::BRACKET_LEFT && ctrl {
            out.push_str("<C-[>");
        } else if (key::A..=key::Z).contains(&k.key) && (ctrl || alt) && !(ctrl && alt) {
            out.push('<');
            out.push(if ctrl { 'C' } else { 'A' });
            out.push('-');
            out.push(char::from(b'a' + (k.key - key::A) as u8));
            out.push('>');
        } else if let Some(name) = name
            && first.is_none_or(|c| c < 0x20)
        {
            out.push_str(name);
        } else if first.is_some_and(|c| c >= 0x20 && c != 0x7F) {
            for c in k.text.chars() {
                if c == '<' {
                    out.push_str("<lt>");
                } else {
                    out.push(c);
                }
            }
        }
    }
    out
}

// --- The engine's tokens ---------------------------------------------------------------------
//
// The engine turns every key into one character of a command's keys — a typed character as
// itself, Ctrl+letter as its control character (Ctrl+R = U+0012), the special keys as these.

pub(crate) const ESC: char = '\u{1b}';
pub(crate) const ENTER: char = '\r';
pub(crate) const BACKSPACE: char = '\u{8}';
pub(crate) const DELETE: char = '\u{7f}';
// Keys without a character: private-use code points.
pub(crate) const LEFT: char = '\u{E001}';
pub(crate) const RIGHT: char = '\u{E002}';
pub(crate) const UP: char = '\u{E003}';
pub(crate) const DOWN: char = '\u{E004}';
pub(crate) const HOME: char = '\u{E005}';
pub(crate) const END: char = '\u{E006}';
pub(crate) const PAGE_UP: char = '\u{E007}';
pub(crate) const PAGE_DOWN: char = '\u{E008}';
pub(crate) const INSERT: char = '\u{E009}';

/// Ctrl + an ASCII letter.
pub(crate) const fn ctrl(letter: u8) -> char {
    (letter & 0x1F) as char
}

/// A token is one of the special keys above (only these: the rest of the private-use area is
/// text, Nerd Font and Powerline glyphs among it).
pub(crate) fn is_special(c: char) -> bool {
    (LEFT..=INSERT).contains(&c)
}
