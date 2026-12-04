//! Input events (`ui/events.h`, docs/ATRAMENT.md D10), in the window's logical pixels. A platform
//! (winit's host, the test platform) turns its own events into these. Keys are named as Zed/GPUI
//! names them ("a", "enter", "backspace", "left", "f5", "space"), modifiers as "ctrl", "alt",
//! "shift", "super" (Windows / Command key), "fn".

use std::time::Duration;

use atrament_base::Point;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum MouseButton {
    #[default]
    Left,
    Right,
    Middle,
    Back,
    Forward,
}

/// A finger and a pen manipulate directly: their drags scroll (docs/ATRAMENT.md "Touch"); a
/// mouse's drags select and drag.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum PointerKind {
    #[default]
    Mouse,
    Touch,
    Pen,
}

/// When the platform saw an event, on its own input clock (only differences count); zero when it
/// does not say.
pub type EventTime = Duration;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Modifiers {
    pub control: bool,
    pub alt: bool,
    pub shift: bool,
    /// Super / Windows / Command.
    pub platform: bool,
    pub function: bool,
}

impl Modifiers {
    pub const NONE: Modifiers = Modifiers {
        control: false,
        alt: false,
        shift: false,
        platform: false,
        function: false,
    };
    pub fn any(&self) -> bool {
        self.control || self.alt || self.shift || self.platform || self.function
    }
    /// The modifier of shortcuts: Ctrl here (Command on macOS once Atrament runs there).
    pub fn secondary(&self) -> bool {
        self.control
    }
    pub fn shift() -> Modifiers {
        Modifiers {
            shift: true,
            ..Modifiers::NONE
        }
    }
    pub fn control() -> Modifiers {
        Modifiers {
            control: true,
            ..Modifiers::NONE
        }
    }
}

/// One key press, e.g. ctrl-shift-a. `key` is the key's name in lower case; `key_char` is the text
/// it types with the current layout ("A" for shift-a, "ż" for alt-z on a Polish keyboard, empty
/// for keys that type nothing).
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Keystroke {
    pub modifiers: Modifiers,
    pub key: String,
    pub key_char: String,
}

fn apply_modifier(name: &str, m: &mut Modifiers) -> bool {
    match name {
        "ctrl" | "control" => m.control = true,
        "alt" | "option" => m.alt = true,
        "shift" => m.shift = true,
        "super" | "cmd" | "win" | "meta" | "platform" => m.platform = true,
        "fn" => m.function = true,
        _ => return false,
    }
    true
}

impl Keystroke {
    /// "ctrl-shift-a", "alt-enter", "f5", "space", "-" (minus), "ctrl--" (ctrl and minus); none
    /// for an empty or malformed string.
    pub fn parse(text: &str) -> Option<Keystroke> {
        // Parts separated by '-'; a '-' that would start an empty part is the minus key itself.
        let mut parts: Vec<String> = Vec::new();
        let mut current = String::new();
        for c in text.chars() {
            if c == '-' && !current.is_empty() {
                parts.push(std::mem::take(&mut current));
            } else {
                current.push(c);
            }
        }
        if current.is_empty() {
            return None;
        }
        parts.push(current);
        let mut k = Keystroke::default();
        for p in &parts[..parts.len() - 1] {
            if !apply_modifier(&p.to_ascii_lowercase(), &mut k.modifiers) {
                return None;
            }
        }
        let last = parts.last().expect("one part at least");
        let mut chars = last.chars();
        let single = match (chars.next(), chars.next()) {
            (Some(c), None) => Some(c),
            _ => None,
        };
        k.key = if single.is_some() {
            last.clone()
        } else {
            last.to_ascii_lowercase()
        };
        if let Some(c) = single.filter(|&c| c > ' ') {
            // A single character types itself (without Ctrl/Alt/Super); letters in lower case as
            // keys.
            let lower = c.to_ascii_lowercase();
            k.key = lower.to_string();
            if !k.modifiers.control && !k.modifiers.alt && !k.modifiers.platform {
                k.key_char = if k.modifiers.shift && c.is_ascii_lowercase() {
                    c.to_ascii_uppercase().to_string()
                } else {
                    c.to_string()
                };
            }
        } else if k.key == "space"
            && !k.modifiers.control
            && !k.modifiers.alt
            && !k.modifiers.platform
        {
            k.key_char = " ".to_string();
        }
        Some(k)
    }

    /// A space-separated sequence: "ctrl-k ctrl-s"; empty when any part is malformed.
    pub fn parse_sequence(text: &str) -> Vec<Keystroke> {
        let mut out = Vec::new();
        for part in text.split(' ').filter(|p| !p.is_empty()) {
            match Keystroke::parse(part) {
                Some(k) => out.push(k),
                None => return Vec::new(),
            }
        }
        out
    }

    /// The same key and modifiers (`key_char` is ignored).
    pub fn matches(&self, other: &Keystroke) -> bool {
        self.modifiers == other.modifiers && self.key == other.key
    }
}

impl std::fmt::Display for Keystroke {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let m = &self.modifiers;
        for (on, name) in [
            (m.control, "ctrl-"),
            (m.alt, "alt-"),
            (m.shift, "shift-"),
            (m.platform, "super-"),
            (m.function, "fn-"),
        ] {
            if on {
                f.write_str(name)?;
            }
        }
        f.write_str(&self.key)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct MouseDownEvent {
    pub button: MouseButton,
    pub position: Point,
    pub modifiers: Modifiers,
    /// 2 for a double click, 3 for a triple click.
    pub click_count: u32,
    pub pointer: PointerKind,
    pub time: EventTime,
    /// A finger's press that something over the window takes: the window's touch gesture follows
    /// it and turns its drag into a scroll, but no element gets the press, its moves or its
    /// release.
    pub scroll_only: bool,
}

impl Default for MouseDownEvent {
    fn default() -> Self {
        MouseDownEvent {
            button: MouseButton::Left,
            position: Point::default(),
            modifiers: Modifiers::NONE,
            click_count: 1,
            pointer: PointerKind::Mouse,
            time: Duration::ZERO,
            scroll_only: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct MouseUpEvent {
    pub button: MouseButton,
    pub position: Point,
    pub modifiers: Modifiers,
    pub click_count: u32,
    pub pointer: PointerKind,
    pub time: EventTime,
    /// The press ended without a release (a finger's drag became a scroll, the system took the
    /// touch): dispatched over nothing — nothing is clicked, pressed looks end.
    pub cancelled: bool,
}

impl Default for MouseUpEvent {
    fn default() -> Self {
        MouseUpEvent {
            button: MouseButton::Left,
            position: Point::default(),
            modifiers: Modifiers::NONE,
            click_count: 1,
            pointer: PointerKind::Mouse,
            time: Duration::ZERO,
            cancelled: false,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MouseMoveEvent {
    pub position: Point,
    pub pressed_button: Option<MouseButton>,
    pub modifiers: Modifiers,
    pub pointer: PointerKind,
    pub time: EventTime,
}

/// The pointer left the window.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MouseExitEvent {
    pub position: Point,
    pub modifiers: Modifiers,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TouchPhase {
    Started,
    #[default]
    Moved,
    Ended,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ScrollWheelEvent {
    pub position: Point,
    /// How far the content should move, in logical pixels (lines already converted); positive y
    /// scrolls towards the end (the content moves up).
    pub delta: Point,
    /// A touchpad or a touch screen: pixel deltas, kinetic phases.
    pub precise: bool,
    pub phase: TouchPhase,
    pub modifiers: Modifiers,
}

/// A pinch around `position`, each step's `scale` relative to the step before.
#[derive(Clone, Debug, PartialEq)]
pub struct PinchEvent {
    pub position: Point,
    pub scale: f32,
    pub phase: TouchPhase,
    pub modifiers: Modifiers,
    pub pointer: PointerKind,
}

impl Default for PinchEvent {
    fn default() -> Self {
        PinchEvent {
            position: Point::default(),
            scale: 1.0,
            phase: TouchPhase::Moved,
            modifiers: Modifiers::NONE,
            pointer: PointerKind::Touch,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct KeyDownEvent {
    pub keystroke: Keystroke,
    pub is_repeat: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct KeyUpEvent {
    pub keystroke: Keystroke,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ModifiersChangedEvent {
    pub modifiers: Modifiers,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PlatformInput {
    MouseDown(MouseDownEvent),
    MouseUp(MouseUpEvent),
    MouseMove(MouseMoveEvent),
    MouseExit(MouseExitEvent),
    ScrollWheel(ScrollWheelEvent),
    KeyDown(KeyDownEvent),
    KeyUp(KeyUpEvent),
    ModifiersChanged(ModifiersChangedEvent),
    Pinch(PinchEvent),
}

impl PlatformInput {
    pub fn position(&self) -> Point {
        match self {
            PlatformInput::MouseDown(e) => e.position,
            PlatformInput::MouseUp(e) => e.position,
            PlatformInput::MouseMove(e) => e.position,
            PlatformInput::MouseExit(e) => e.position,
            PlatformInput::ScrollWheel(e) => e.position,
            PlatformInput::Pinch(e) => e.position,
            _ => Point::default(),
        }
    }
    pub fn modifiers(&self) -> Option<Modifiers> {
        Some(match self {
            PlatformInput::MouseDown(e) => e.modifiers,
            PlatformInput::MouseUp(e) => e.modifiers,
            PlatformInput::MouseMove(e) => e.modifiers,
            PlatformInput::MouseExit(e) => e.modifiers,
            PlatformInput::ScrollWheel(e) => e.modifiers,
            PlatformInput::Pinch(e) => e.modifiers,
            PlatformInput::ModifiersChanged(e) => e.modifiers,
            PlatformInput::KeyDown(e) => e.keystroke.modifiers,
            PlatformInput::KeyUp(e) => e.keystroke.modifiers,
        })
    }
    pub fn is_mouse_event(&self) -> bool {
        matches!(
            self,
            PlatformInput::MouseDown(_)
                | PlatformInput::MouseUp(_)
                | PlatformInput::MouseMove(_)
                | PlatformInput::MouseExit(_)
                | PlatformInput::ScrollWheel(_)
                | PlatformInput::Pinch(_)
        )
    }
    pub fn is_key_event(&self) -> bool {
        matches!(
            self,
            PlatformInput::KeyDown(_)
                | PlatformInput::KeyUp(_)
                | PlatformInput::ModifiersChanged(_)
        )
    }
}

/// A press and release of a button over the same element.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ClickEvent {
    pub down: MouseDownEvent,
    pub up: MouseUpEvent,
    /// Activated with Enter / Space on a focused element.
    pub is_keyboard: bool,
    /// Activated by an assistive technology (a screen reader).
    pub from_accessibility: bool,
}

impl ClickEvent {
    pub fn click_count(&self) -> u32 {
        self.up.click_count
    }
}

/// Listeners run twice per event: Capture from the root down, then Bubble from the topmost element
/// up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DispatchPhase {
    Capture,
    Bubble,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keystroke_parse() {
        // tst_atrament_ui keystrokeParse
        let k = Keystroke::parse("ctrl-shift-a").unwrap();
        assert!(k.modifiers.control && k.modifiers.shift && !k.modifiers.alt);
        assert_eq!(k.key, "a");
        assert_eq!(k.key_char, "");
        assert_eq!(k.to_string(), "ctrl-shift-a");
        let a = Keystroke::parse("shift-a").unwrap();
        assert_eq!((a.key.as_str(), a.key_char.as_str()), ("a", "A"));
        assert_eq!(Keystroke::parse("A").unwrap().key, "a");
        let minus = Keystroke::parse("-").unwrap();
        assert_eq!(minus.key, "-");
        let cm = Keystroke::parse("ctrl--").unwrap();
        assert!(cm.modifiers.control);
        assert_eq!(cm.key, "-");
        assert!(Keystroke::parse("ctrl-").is_none());
        assert!(Keystroke::parse("").is_none());
        assert!(Keystroke::parse("hyper-a").is_none());
        assert_eq!(Keystroke::parse("F5").unwrap().key, "f5");
        assert_eq!(Keystroke::parse("space").unwrap().key_char, " ");
        assert_eq!(Keystroke::parse("ctrl-space").unwrap().key_char, "");
        assert_eq!(Keystroke::parse("ż").unwrap().key_char, "ż");
        let seq = Keystroke::parse_sequence("ctrl-k  ctrl-s");
        assert_eq!(seq.len(), 2);
        assert_eq!(seq[1].key, "s");
        assert!(Keystroke::parse_sequence("ctrl-k bogus-x").is_empty());
    }
}
