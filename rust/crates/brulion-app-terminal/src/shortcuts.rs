//! Portable key-chord parsing (`QKeySequence::fromString(..., PortableText)`) and extra Qt key
//! constants used by `TerminalView` (`appShortcuts`, terminal shortcuts).

use brulion_term::keys::{key, modifier};

/// Additional Qt `Qt::Key` constants not re-exported by `brulion_term::keys::key`.
pub mod qt_key {
    pub const C: i32 = 0x43;
    pub const F: i32 = 0x46;
    pub const K: i32 = 0x4b;
    pub const R: i32 = 0x52;
    pub const V: i32 = 0x56;
    pub const QUOTE_LEFT: i32 = 0x60;
    pub const COMMA: i32 = 0x2c;
    pub const PERIOD: i32 = 0x2e;
    pub const SEMICOLON: i32 = 0x3b;
    pub const EQUAL: i32 = 0x3d;
    pub const APOSTROPHE: i32 = 0x27;
    pub const PLUS: i32 = 0x2b;
    pub const DIGIT_0: i32 = 0x30;
    pub const DIGIT_9: i32 = 0x39;
}

/// Mask of the four shortcut modifiers (Shift, Control, Alt, Meta).
pub const SHORTCUT_MODIFIERS: u32 =
    modifier::SHIFT | modifier::CONTROL | modifier::ALT | modifier::META;

/// A single key combination (modifiers + Qt key code), equivalent to `QKeyCombination`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct KeyCombo {
    pub modifiers: u32,
    pub key: i32,
}

impl KeyCombo {
    pub const fn new(modifiers: u32, key_code: i32) -> Self {
        Self {
            modifiers: modifiers & SHORTCUT_MODIFIERS,
            key: key_code,
        }
    }
}

/// Parses a single-chord Qt portable key sequence (e.g. `"Ctrl+Alt+]"`, `"Ctrl+\`"`,
/// `"Ctrl+Shift+F"`, `"Alt+F4"`).
///
/// Multi-chord sequences (`"Ctrl+K, Ctrl+C"`) and invalid strings (`"nie skrót"`, `""`) return
/// `None`, matching `TerminalView::setAppShortcuts`'s `sequence.count() == 1` check.
pub fn parse_key_combo(text: &str) -> Option<KeyCombo> {
    let s = text.trim();
    if s.is_empty() {
        return None;
    }
    // Reject multi-chord sequences like "Ctrl+K, Ctrl+C" while keeping standalone "," or "Ctrl+,".
    if s.contains(", ") {
        return None;
    }

    let mut modifiers = modifier::NONE;
    let mut rest = s;
    loop {
        // Handle trailing '+' as the Plus key (e.g., "Ctrl++" or "+").
        if rest == "+" {
            return Some(KeyCombo::new(modifiers, qt_key::PLUS));
        }
        let Some(plus) = rest.find('+') else {
            break;
        };
        let token = rest[..plus].trim();
        let after = &rest[plus + 1..];
        if let Some(m) = parse_modifier(token) {
            modifiers |= m;
            if after.is_empty() {
                return None;
            }
            rest = after;
        } else {
            // Not a modifier before '+': invalid sequence.
            return None;
        }
    }

    let key_code = parse_key_name(rest.trim())?;
    Some(KeyCombo::new(modifiers, key_code))
}

fn parse_modifier(token: &str) -> Option<u32> {
    if token.eq_ignore_ascii_case("ctrl") || token.eq_ignore_ascii_case("control") {
        Some(modifier::CONTROL)
    } else if token.eq_ignore_ascii_case("shift") {
        Some(modifier::SHIFT)
    } else if token.eq_ignore_ascii_case("alt") {
        Some(modifier::ALT)
    } else if token.eq_ignore_ascii_case("meta") {
        Some(modifier::META)
    } else {
        None
    }
}

fn parse_key_name(name: &str) -> Option<i32> {
    if name.is_empty() {
        return None;
    }
    let mut chars = name.chars();
    if let (Some(ch), None) = (chars.next(), chars.next()) {
        if ch.is_ascii_alphabetic() {
            return Some(ch.to_ascii_uppercase() as i32);
        }
        if ch.is_ascii_graphic() {
            return Some(ch as i32);
        }
        return None;
    }
    let lower = name.to_ascii_lowercase();
    match lower.as_str() {
        "space" => Some(key::SPACE),
        "tab" => Some(key::TAB),
        "backtab" => Some(key::BACKTAB),
        "backspace" => Some(key::BACKSPACE),
        "return" => Some(key::RETURN),
        "enter" => Some(key::ENTER),
        "esc" | "escape" => Some(key::ESCAPE),
        "ins" | "insert" => Some(key::INSERT),
        "del" | "delete" => Some(key::DELETE),
        "home" => Some(key::HOME),
        "end" => Some(key::END),
        "left" => Some(key::LEFT),
        "up" => Some(key::UP),
        "right" => Some(key::RIGHT),
        "down" => Some(key::DOWN),
        "pgup" | "pageup" => Some(key::PAGE_UP),
        "pgdown" | "pagedown" => Some(key::PAGE_DOWN),
        "plus" => Some(qt_key::PLUS),
        "minus" => Some(key::MINUS),
        _ => {
            if let Some(num) = lower.strip_prefix('f')
                && let Ok(n) = num.parse::<i32>()
                && (1..=12).contains(&n)
            {
                return Some(key::F1 + (n - 1));
            }
            None
        }
    }
}
