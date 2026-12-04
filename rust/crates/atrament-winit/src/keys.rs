//! winit's keys as Atrament's (`ui/events.h`): GPUI's key names ("enter", "backspace", "left",
//! "f5", "a"), the modifiers, and the text a key types with the layout — where dead keys and
//! compose sequences end up: winit's xkb state composes them, so a dead acute then "o" is one key
//! event for "o" whose text is "ó" (and the dead key types nothing), and AltGr+"a" on a Polish
//! layout is "a" typing "ą".

use atrament_ui::{KeyDownEvent, KeyUpEvent, Keystroke, Modifiers, PlatformInput};
use winit::event::{ElementState, KeyEvent};
use winit::keyboard::{Key, ModifiersState, NamedKey};

pub fn modifiers(m: ModifiersState) -> Modifiers {
    Modifiers {
        control: m.control_key(),
        alt: m.alt_key(),
        shift: m.shift_key(),
        platform: m.super_key(),
        function: false,
    }
}

/// A key's name; none for a key Atrament has no name for (a modifier alone, a dead key).
pub fn key_name(key: &Key) -> Option<String> {
    let named = |n: &NamedKey| -> Option<&'static str> {
        Some(match n {
            NamedKey::Enter => "enter",
            NamedKey::Tab => "tab",
            NamedKey::Space => "space",
            NamedKey::Backspace => "backspace",
            NamedKey::Delete => "delete",
            NamedKey::Escape => "escape",
            NamedKey::ArrowLeft => "left",
            NamedKey::ArrowRight => "right",
            NamedKey::ArrowUp => "up",
            NamedKey::ArrowDown => "down",
            NamedKey::Home => "home",
            NamedKey::End => "end",
            NamedKey::PageUp => "pageup",
            NamedKey::PageDown => "pagedown",
            NamedKey::Insert => "insert",
            NamedKey::ContextMenu => "menu",
            NamedKey::F1 => "f1",
            NamedKey::F2 => "f2",
            NamedKey::F3 => "f3",
            NamedKey::F4 => "f4",
            NamedKey::F5 => "f5",
            NamedKey::F6 => "f6",
            NamedKey::F7 => "f7",
            NamedKey::F8 => "f8",
            NamedKey::F9 => "f9",
            NamedKey::F10 => "f10",
            NamedKey::F11 => "f11",
            NamedKey::F12 => "f12",
            _ => return None,
        })
    };
    match key {
        Key::Named(n) => named(n).map(str::to_string),
        Key::Character(c) => Some(c.to_lowercase()),
        _ => None,
    }
}

/// The keystroke of a key with `text` typed (winit's `KeyEvent::text`, composed already) under
/// `mods`; none for a key with no name. Ctrl or Super make no text (a shortcut types nothing).
pub fn keystroke(key: &Key, text: Option<&str>, mods: ModifiersState) -> Option<Keystroke> {
    let modifiers = modifiers(mods);
    let mut name = key_name(key)?;
    // A character key's name is its unshifted letter ("A" with Shift is "a"); a key whose
    // character is not a letter keeps it ("ż" on a Polish layout, "-").
    if name.chars().count() == 1 && modifiers.shift {
        name = name.to_lowercase();
    }
    let types = !modifiers.control && !modifiers.platform;
    let key_char = match text {
        Some(t) if types && !t.chars().any(char::is_control) => t.to_string(),
        _ if types && name == "space" => " ".to_string(),
        _ => String::new(),
    };
    Some(Keystroke {
        modifiers,
        key: name,
        key_char,
    })
}

/// A key event as Atrament's input (none: a dead key, a lone modifier).
pub fn key_input(event: &KeyEvent, mods: ModifiersState) -> Option<PlatformInput> {
    let k = keystroke(&event.logical_key, event.text.as_deref(), mods)?;
    Some(match event.state {
        ElementState::Pressed => PlatformInput::KeyDown(KeyDownEvent {
            keystroke: k,
            is_repeat: event.repeat,
        }),
        ElementState::Released => PlatformInput::KeyUp(KeyUpEvent { keystroke: k }),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use winit::keyboard::SmolStr;

    fn ch(s: &str) -> Key {
        Key::Character(SmolStr::new(s))
    }

    #[test]
    fn names_and_text() {
        let none = ModifiersState::empty();
        let k = keystroke(&Key::Named(NamedKey::Enter), Some("\r"), none).unwrap();
        assert_eq!((k.key.as_str(), k.key_char.as_str()), ("enter", ""));
        let k = keystroke(&ch("a"), Some("a"), none).unwrap();
        assert_eq!((k.key.as_str(), k.key_char.as_str()), ("a", "a"));
        let k = keystroke(&ch("A"), Some("A"), ModifiersState::SHIFT).unwrap();
        assert_eq!((k.key.as_str(), k.key_char.as_str()), ("a", "A"));
        assert!(k.modifiers.shift);
        let k = keystroke(&ch("s"), Some("s"), ModifiersState::CONTROL).unwrap();
        assert_eq!(
            (k.to_string().as_str(), k.key_char.as_str()),
            ("ctrl-s", "")
        );
        let k = keystroke(&Key::Named(NamedKey::Space), Some(" "), none).unwrap();
        assert_eq!(k.key_char, " ");
        assert_eq!(
            keystroke(&Key::Named(NamedKey::Shift), None, ModifiersState::SHIFT),
            None
        );
        assert_eq!(
            keystroke(&Key::Named(NamedKey::F5), None, none)
                .unwrap()
                .key,
            "f5"
        );
    }

    #[test]
    fn polish_diacritics_by_altgr_dead_keys_and_compose() {
        let none = ModifiersState::empty();
        // AltGr+a on the Polish layout (xkb's "pl"): the key's character is "ą" (AltGr is no Alt
        // for xkb: no alt modifier), its text too.
        let k = keystroke(&ch("ą"), Some("ą"), none).unwrap();
        assert_eq!((k.key.as_str(), k.key_char.as_str()), ("ą", "ą"));
        // A dead key: no keystroke at all; the next key types the composed letter.
        assert_eq!(keystroke(&Key::Dead(Some('´')), None, none), None);
        let k = keystroke(&ch("o"), Some("ó"), none).unwrap();
        assert_eq!((k.key.as_str(), k.key_char.as_str()), ("o", "ó"));
        // Compose (Multi_key, then "z", "."): the sequence's last key carries "ż".
        assert_eq!(keystroke(&Key::Named(NamedKey::Compose), None, none), None);
        let k = keystroke(&ch("."), Some("ż"), none).unwrap();
        assert_eq!(k.key_char, "ż");
        // Shift with a dead key: "Ó".
        let k = keystroke(&ch("O"), Some("Ó"), ModifiersState::SHIFT).unwrap();
        assert_eq!((k.key.as_str(), k.key_char.as_str()), ("o", "Ó"));
    }
}
