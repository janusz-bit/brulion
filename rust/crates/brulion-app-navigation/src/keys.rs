//! Portable keyboard shortcuts (`QKeySequence::PortableText`, `Qt::Key`, `Qt::KeyboardModifiers`)
//! without Qt, for [`crate::shortcutmap`].
//!
//! Uses Qt 6's exact numeric `Qt::Key` and `Qt::KeyboardModifier` constants and canonical
//! PortableText formatting (`Meta+Ctrl+Alt+Shift+<Key>`).

/// `Qt::ShiftModifier`.
pub const SHIFT_MODIFIER: i32 = 0x0200_0000;
/// `Qt::ControlModifier`.
pub const CONTROL_MODIFIER: i32 = 0x0400_0000;
/// `Qt::AltModifier`.
pub const ALT_MODIFIER: i32 = 0x0800_0000;
/// `Qt::MetaModifier`.
pub const META_MODIFIER: i32 = 0x1000_0000;
/// `Qt::KeypadModifier`.
pub const KEYPAD_MODIFIER: i32 = 0x2000_0000;

/// Modifiers that make a non-function key a command shortcut (`Ctrl | Alt | Meta`).
pub const COMMAND_MODIFIERS: i32 = CONTROL_MODIFIER | ALT_MODIFIER | META_MODIFIER;
/// All modifiers kept in a shortcut (`Shift | Ctrl | Alt | Meta`).
pub const SHORTCUT_MODIFIERS: i32 =
    SHIFT_MODIFIER | CONTROL_MODIFIER | ALT_MODIFIER | META_MODIFIER;

// Exact Qt 6 `Qt::Key` values used by ShortcutMap and its tests.
pub const KEY_SPACE: i32 = 0x20;
pub const KEY_0: i32 = 0x30;
pub const KEY_5: i32 = 0x35;
pub const KEY_9: i32 = 0x39;
pub const KEY_A: i32 = 0x41;
pub const KEY_C: i32 = 0x43;
pub const KEY_E: i32 = 0x45;
pub const KEY_J: i32 = 0x4a;
pub const KEY_L: i32 = 0x4c;
pub const KEY_N: i32 = 0x4e;
pub const KEY_O: i32 = 0x4f;
pub const KEY_S: i32 = 0x53;
pub const KEY_X: i32 = 0x58;
pub const KEY_Z: i32 = 0x5a;

pub const KEY_ESCAPE: i32 = 0x0100_0000;
pub const KEY_TAB: i32 = 0x0100_0001;
pub const KEY_BACKTAB: i32 = 0x0100_0002;
pub const KEY_BACKSPACE: i32 = 0x0100_0003;
pub const KEY_RETURN: i32 = 0x0100_0004;
pub const KEY_ENTER: i32 = 0x0100_0005;
pub const KEY_INSERT: i32 = 0x0100_0006;
pub const KEY_DELETE: i32 = 0x0100_0007;
pub const KEY_PAUSE: i32 = 0x0100_0008;
pub const KEY_PRINT: i32 = 0x0100_0009;
pub const KEY_SYS_REQ: i32 = 0x0100_000a;
pub const KEY_CLEAR: i32 = 0x0100_000b;
pub const KEY_HOME: i32 = 0x0100_0010;
pub const KEY_END: i32 = 0x0100_0011;
pub const KEY_LEFT: i32 = 0x0100_0012;
pub const KEY_UP: i32 = 0x0100_0013;
pub const KEY_RIGHT: i32 = 0x0100_0014;
pub const KEY_DOWN: i32 = 0x0100_0015;
pub const KEY_PAGE_UP: i32 = 0x0100_0016;
pub const KEY_PAGE_DOWN: i32 = 0x0100_0017;
pub const KEY_SHIFT: i32 = 0x0100_0020;
pub const KEY_CONTROL: i32 = 0x0100_0021;
pub const KEY_META: i32 = 0x0100_0022;
pub const KEY_ALT: i32 = 0x0100_0023;
pub const KEY_CAPS_LOCK: i32 = 0x0100_0024;
pub const KEY_NUM_LOCK: i32 = 0x0100_0025;
pub const KEY_SCROLL_LOCK: i32 = 0x0100_0026;
pub const KEY_F1: i32 = 0x0100_0030;
pub const KEY_F8: i32 = 0x0100_0037;
pub const KEY_F35: i32 = 0x0100_0052;
pub const KEY_SUPER_L: i32 = 0x0100_0053;
pub const KEY_SUPER_R: i32 = 0x0100_0054;
pub const KEY_MENU: i32 = 0x0100_0055;
pub const KEY_HYPER_L: i32 = 0x0100_0056;
pub const KEY_HYPER_R: i32 = 0x0100_0057;
pub const KEY_HELP: i32 = 0x0100_0058;
pub const KEY_ALT_GR: i32 = 0x0100_1103;
pub const KEY_UNKNOWN: i32 = 0x01ff_ffff;

/// One key chord: `Qt::KeyboardModifiers` bitmask + `Qt::Key` code.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct KeyCombination {
    pub modifiers: i32,
    pub key: i32,
}

/// Keys that cannot form a shortcut: none, unknown, or a modifier / lock key alone.
pub fn is_no_shortcut_key(key: i32) -> bool {
    matches!(
        key,
        0 | KEY_UNKNOWN
            | KEY_SHIFT
            | KEY_CONTROL
            | KEY_ALT
            | KEY_META
            | KEY_ALT_GR
            | KEY_SUPER_L
            | KEY_SUPER_R
            | KEY_HYPER_L
            | KEY_HYPER_R
            | KEY_CAPS_LOCK
            | KEY_NUM_LOCK
    )
}

const NAMED_KEYS: &[(i32, &str)] = &[
    (KEY_SPACE, "Space"),
    (KEY_ESCAPE, "Esc"),
    (KEY_TAB, "Tab"),
    (KEY_BACKTAB, "Backtab"),
    (KEY_BACKSPACE, "Backspace"),
    (KEY_RETURN, "Return"),
    (KEY_ENTER, "Enter"),
    (KEY_INSERT, "Ins"),
    (KEY_DELETE, "Del"),
    (KEY_PAUSE, "Pause"),
    (KEY_PRINT, "Print"),
    (KEY_SYS_REQ, "SysReq"),
    (KEY_CLEAR, "Clear"),
    (KEY_HOME, "Home"),
    (KEY_END, "End"),
    (KEY_LEFT, "Left"),
    (KEY_UP, "Up"),
    (KEY_RIGHT, "Right"),
    (KEY_DOWN, "Down"),
    (KEY_PAGE_UP, "PgUp"),
    (KEY_PAGE_DOWN, "PgDown"),
    (KEY_SCROLL_LOCK, "ScrollLock"),
    (KEY_MENU, "Menu"),
    (KEY_HELP, "Help"),
];

fn parse_key_name(name: &str) -> Option<i32> {
    if name.is_empty() {
        return None;
    }
    if name.len() == 1 {
        let b = name.as_bytes()[0];
        if (0x21..=0x7e).contains(&b) {
            return Some(i32::from(b.to_ascii_uppercase()));
        }
        return None;
    }
    for &(code, label) in NAMED_KEYS {
        if name.eq_ignore_ascii_case(label) {
            return Some(code);
        }
    }
    // Function keys F1..F35 (no leading zeros, matching Qt's PortableText table).
    let bytes = name.as_bytes();
    if matches!(bytes[0], b'f' | b'F') && (2..=3).contains(&bytes.len()) && bytes[1] != b'0' {
        let digits = &name[1..];
        if digits.bytes().all(|b| b.is_ascii_digit())
            && let Ok(n) = digits.parse::<i32>()
            && (1..=35).contains(&n)
        {
            return Some(KEY_F1 + (n - 1));
        }
    }
    None
}

fn format_key_name(key: i32) -> Option<String> {
    if is_no_shortcut_key(key) {
        return None;
    }
    if (0x21..=0x7e).contains(&key) {
        let b = (key as u8).to_ascii_uppercase();
        return Some(String::from(char::from(b)));
    }
    if (KEY_F1..=KEY_F35).contains(&key) {
        let n = key - KEY_F1 + 1;
        return Some(format!("F{n}"));
    }
    for &(code, label) in NAMED_KEYS {
        if code == key {
            return Some(label.to_owned());
        }
    }
    None
}

/// Parse one portable key chord (e.g. `"ctrl+shift+f"`, `"Ctrl++"`, `"Ctrl+,"`, `"Alt+Left"`).
/// Multi-chord strings (`"Ctrl+K, Ctrl+S"`), empty strings, unknown keys and lone modifiers
/// return `None`.
pub fn parse_chord(text: &str) -> Option<KeyCombination> {
    let s = text.trim();
    if s.is_empty() {
        return None;
    }
    // Any comma before the final byte separates multiple chords -> not a single chord.
    if s.as_bytes()[..s.len() - 1].contains(&b',') {
        return None;
    }
    let mut modifiers = 0;
    let mut rest = s;
    loop {
        let mut matched = false;
        for &(prefix, flag) in &[
            ("meta+", META_MODIFIER),
            ("ctrl+", CONTROL_MODIFIER),
            ("alt+", ALT_MODIFIER),
            ("shift+", SHIFT_MODIFIER),
        ] {
            if rest.len() > prefix.len()
                && rest.is_char_boundary(prefix.len())
                && rest[..prefix.len()].eq_ignore_ascii_case(prefix)
            {
                modifiers |= flag;
                rest = &rest[prefix.len()..];
                matched = true;
                break;
            }
        }
        if !matched {
            break;
        }
    }
    let key = parse_key_name(rest)?;
    if is_no_shortcut_key(key) {
        return None;
    }
    Some(KeyCombination { modifiers, key })
}

/// Format one key chord in Qt's canonical PortableText order (`Meta+Ctrl+Alt+Shift+<Key>`),
/// stripping `KeypadModifier` and returning `None` for non-shortcut or unknown keys.
pub fn format_chord(combo: KeyCombination) -> Option<String> {
    let key_name = format_key_name(combo.key)?;
    let mods = combo.modifiers & SHORTCUT_MODIFIERS;
    let mut out = String::new();
    if mods & META_MODIFIER != 0 {
        out.push_str("Meta+");
    }
    if mods & CONTROL_MODIFIER != 0 {
        out.push_str("Ctrl+");
    }
    if mods & ALT_MODIFIER != 0 {
        out.push_str("Alt+");
    }
    if mods & SHIFT_MODIFIER != 0 {
        out.push_str("Shift+");
    }
    out.push_str(&key_name);
    Some(out)
}
