//! Key bindings (`ui/keymap.h`, docs/ATRAMENT.md D10): keystroke sequences bound to named actions
//! in a key context. A focused element's path from the root carries key contexts ("Workspace",
//! "Editor"); a binding with context "Editor" applies where an element of that context is on the
//! path, an empty context everywhere. Later bindings win over earlier ones (user keymaps load
//! last), deeper contexts over shallower ones. "ctrl-k ctrl-s" is a sequence of two keystrokes.

use crate::events::Keystroke;

#[derive(Clone, Debug, PartialEq)]
pub struct KeyBinding {
    pub keystrokes: Vec<Keystroke>,
    pub action: String,
    pub context: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyMatch {
    None,
    Pending,
    Complete,
}

#[derive(Clone, Debug, Default)]
pub struct Keymap {
    bindings: Vec<KeyBinding>,
}

impl Keymap {
    /// False (and nothing bound) for a malformed keystroke string.
    pub fn bind(&mut self, keystrokes: &str, action: &str, context: &str) -> bool {
        let keys = Keystroke::parse_sequence(keystrokes);
        if keys.is_empty() {
            return false;
        }
        self.bindings.push(KeyBinding {
            keystrokes: keys,
            action: action.to_string(),
            context: context.to_string(),
        });
        true
    }

    pub fn clear(&mut self) {
        self.bindings.clear();
    }

    pub fn bindings(&self) -> &[KeyBinding] {
        &self.bindings
    }

    /// `typed` (the pending keystrokes and the new one) against the bindings of exactly `context`
    /// (empty: global). A complete match wins over a longer binding that could still match (no
    /// waiting for a timeout as GPUI does: such conflicts are rare and the wait makes the key
    /// feel slow).
    pub fn matches(&self, typed: &[Keystroke], context: &str) -> (KeyMatch, Option<&KeyBinding>) {
        let mut found = None;
        let mut pending = false;
        // The newest binding first: user keymaps are loaded after the defaults.
        for b in self.bindings.iter().rev() {
            if b.context != context || b.keystrokes.len() < typed.len() {
                continue;
            }
            if !b.keystrokes.iter().zip(typed).all(|(k, t)| k.matches(t)) {
                continue;
            }
            if b.keystrokes.len() == typed.len() {
                if found.is_none() {
                    found = Some(b);
                }
            } else {
                pending = true;
            }
        }
        match (found, pending) {
            (Some(b), _) => (KeyMatch::Complete, Some(b)),
            (None, true) => (KeyMatch::Pending, None),
            _ => (KeyMatch::None, None),
        }
    }

    /// The bindings for an action, newest first, for menus and tooltips ("Save  Ctrl+S").
    pub fn bindings_for(&self, action: &str) -> Vec<&KeyBinding> {
        self.bindings
            .iter()
            .rev()
            .filter(|b| b.action == action)
            .collect()
    }
}
