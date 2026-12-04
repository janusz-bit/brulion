//! The input method (winit's `Ime` events) into the focused element's input handler
//! (`atrament_ui::InputHandler`, docs/ATRAMENT.md D10), and back: where the candidate window goes.
//!
//!   Ime::Preedit(text, cursor)   the composition, marked in place of the last one (or of the
//!                                selection), its cursor inside it (bytes)
//!   Ime::Preedit("", None)       the composition withdrawn (an input method clears it before a
//!                                commit: text-input-v3, IBus)
//!   Ime::Commit(text)            the text, in place of the composition
//!   Ime::Enabled / Disabled      the input method came or went: a composition left ends as it is

use atrament_base::{Rect, TextRange};
use atrament_ui::platform::InputPurpose;
use atrament_ui::{App, Window, WindowId};
use winit::event::Ime;

/// Applies `ime` to the focused element of `window`; whether an element took it.
pub fn apply_ime(app: &mut App, window: WindowId, ime: &Ime) -> bool {
    app.update_window(window, |w, cx| apply(w, cx, ime))
        .unwrap_or(false)
}

/// The same for a leased window.
pub fn apply(w: &mut Window, cx: &mut App, ime: &Ime) -> bool {
    let Some(handler) = w.input_handler() else {
        return false;
    };
    let mut h = handler.borrow_mut();
    match ime {
        Ime::Preedit(text, cursor) => {
            if text.is_empty() {
                // Withdrawn: the composition's text goes (none: nothing to do).
                if h.marked_range(cx).is_some() {
                    h.replace_and_mark_text(None, "", None, w, cx);
                }
                return true;
            }
            let within = cursor.map(|(a, b)| TextRange::new(a, b));
            h.replace_and_mark_text(None, text, within, w, cx);
            true
        }
        Ime::Commit(text) => {
            h.replace_text(None, text, w, cx);
            true
        }
        Ime::Disabled => {
            if h.marked_range(cx).is_some() {
                h.unmark_text(w, cx);
            }
            true
        }
        Ime::Enabled => true,
    }
}

/// What the platform's input method is told of the focused element: whether there is one taking
/// text, its purpose, and where its caret or selection is (window logical px) for the candidate
/// window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ImeState {
    pub allowed: bool,
    pub purpose: InputPurpose,
    pub cursor_area: Option<Rect>,
}

pub fn ime_state(app: &mut App, window: WindowId) -> ImeState {
    let none = ImeState {
        allowed: false,
        purpose: InputPurpose::Text,
        cursor_area: None,
    };
    let handler = app.window(window).and_then(|w| w.input_handler());
    let Some(handler) = handler else {
        return none;
    };
    let mut h = handler.borrow_mut();
    let purpose = h.purpose(app);
    let cursor_area = h
        .selection(app)
        .and_then(|s| h.bounds_for_range(TextRange::new(s.focus, s.focus), app));
    ImeState {
        allowed: true,
        purpose,
        cursor_area,
    }
}

/// winit's purpose for Atrament's.
pub fn ime_purpose(p: InputPurpose) -> winit::window::ImePurpose {
    match p {
        InputPurpose::Password => winit::window::ImePurpose::Password,
        _ => winit::window::ImePurpose::Normal,
    }
}
