//! Android's input method over the focused field: the pure part of the Android host (the C++'s
//! `android/imeconnection.cpp`, reshaped for a host whose app runs on its own thread), compiled
//! and tested natively.
//!
//! The Java side (`android/java/io/brulion/atrament/AtramentInputConnection.java`) answers the
//! input method from an `Editable` of its own, on Android's UI thread, as GameActivity's
//! GameTextInput does: the input method reads it at once (`getTextBeforeCursor`,
//! `getExtractedText`, the composing region) and edits it; each edit (each batch's end) comes to
//! the app as the editable's new state — its text, selection and composing region. The app's
//! thread applies what differs to the field through its `InputHandler` (`apply_edit`) and sends
//! the field back whenever it is not what the editable holds (`sync`: the app changed the text, a
//! single-line field refused a line break, the caret moved away).
//!
//! The editable holds the field's text around the selection — all of it up to `radius` bytes on
//! each side — and keeps its window while the selection stays well inside it, so typing never
//! restarts the input method. Offsets here are UTF-8 bytes (R5); Java's UTF-16 offsets are
//! converted at the edge (`webinput::utf16_to_byte`, `byte_to_utf16`).

use atrament_base::{TextRange, text_difference};
use atrament_ui::platform::{InputPurpose, Selection};
use atrament_ui::{App, Window};

/// What the Java editable holds: the field's text from `base`, its selection (Android's start and
/// end, which may be reversed) and composing region, bytes of `text`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ImeMirror {
    /// The field's byte offset where `text` starts.
    pub base: usize,
    /// The field's whole length when the mirror was taken (to follow the window across an edit).
    pub field_len: usize,
    pub text: String,
    pub selection: (usize, usize),
    pub composing: Option<(usize, usize)>,
}

impl ImeMirror {
    /// The mirror after the editable's edit: its text, selection and composing region (bytes).
    pub fn edited(
        &self,
        text: &str,
        selection: (usize, usize),
        composing: Option<(usize, usize)>,
    ) -> ImeMirror {
        let field_len = (self.field_len + text.len()).saturating_sub(self.text.len());
        ImeMirror {
            base: self.base,
            field_len,
            text: text.to_string(),
            selection: (clamp(text, selection.0), clamp(text, selection.1)),
            composing: composing.and_then(|(a, b)| {
                let (a, b) = (clamp(text, a.min(b)), clamp(text, a.max(b)));
                (a < b).then_some((a, b))
            }),
        }
    }
}

fn clamp(text: &str, at: usize) -> usize {
    let mut at = at.min(text.len());
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

fn ceil(text: &str, at: usize) -> usize {
    let mut at = at.min(text.len());
    while !text.is_char_boundary(at) {
        at += 1;
    }
    at
}

/// The focused field of `window` as the editable should hold it (none: no field takes text). The
/// window of `previous` is kept while the selection (and composition) stays more than a quarter
/// of `radius` bytes from its ends, or the ends are the field's; otherwise the window is
/// `radius` bytes (at most) on each side of them.
pub fn take_mirror(
    window: &Window,
    cx: &mut App,
    previous: Option<&ImeMirror>,
    radius: usize,
) -> Option<ImeMirror> {
    let handler = window.input_handler()?;
    let mut h = handler.borrow_mut();
    let len = h.text_length(cx);
    let whole = h.text_for_range(TextRange::new(0, len), cx);
    let len = whole.len();
    let sel = h.selection(cx).unwrap_or_default();
    let marked = h.marked_range(cx);
    let (mut lo, mut hi) = (sel.anchor.min(sel.focus), sel.anchor.max(sel.focus));
    if let Some(m) = marked {
        lo = lo.min(m.start);
        hi = hi.max(m.end);
    }
    let (lo, hi) = (lo.min(len), hi.min(len));
    let margin = radius / 4;
    let kept = previous.and_then(|p| {
        let end = (p.base + p.text.len() + len).checked_sub(p.field_len)?;
        let (from, to) = (p.base, end.min(len));
        (from <= lo
            && hi <= to
            && (from == 0 || lo - from >= margin)
            && (to == len || to - hi >= margin)
            && whole.is_char_boundary(from)
            && whole.is_char_boundary(to))
        .then_some((from, to))
    });
    let (from, to) = kept.unwrap_or_else(|| {
        (
            clamp(&whole, lo.saturating_sub(radius)),
            ceil(&whole, hi.saturating_add(radius)),
        )
    });
    let inside = |x: usize| x.clamp(from, to) - from;
    Some(ImeMirror {
        base: from,
        field_len: len,
        text: whole[from..to].to_string(),
        selection: (inside(sel.anchor), inside(sel.focus)),
        composing: marked.and_then(|m| {
            let (a, b) = (inside(m.start), inside(m.end));
            (a < b).then_some((a, b))
        }),
    })
}

/// What the editable is told after the app's turn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImeSync {
    /// It holds the field already.
    None,
    /// Only the selection or the composing region moved (`InputMethodManager.updateSelection`).
    Selection(ImeMirror),
    /// The text is another (the app changed it, the window moved): the editable replaced and the
    /// input method restarted.
    Restart(ImeMirror),
    /// No field takes text any more.
    Off,
}

/// What differs between what the editable holds (`told`) and the field now (`now`).
pub fn sync(told: Option<&ImeMirror>, now: Option<&ImeMirror>) -> ImeSync {
    match (told, now) {
        (_, None) if told.is_none() => ImeSync::None,
        (_, None) => ImeSync::Off,
        (None, Some(n)) => ImeSync::Restart(n.clone()),
        (Some(t), Some(n)) if t.base != n.base || t.text != n.text => ImeSync::Restart(n.clone()),
        (Some(t), Some(n)) if t.selection != n.selection || t.composing != n.composing => {
            ImeSync::Selection(n.clone())
        }
        _ => ImeSync::None,
    }
}

/// The editable went from `before` to `after` (the input method's edit): what differs replaces
/// its range of the field — marked when it lies within the composing region, which is then the
/// field's composition — and the field's selection follows. Whether there was a field.
pub fn apply_edit(
    window: &mut Window,
    cx: &mut App,
    before: &ImeMirror,
    after: &ImeMirror,
) -> bool {
    let Some(handler) = window.input_handler() else {
        return false;
    };
    let mut h = handler.borrow_mut();
    let base = before.base;
    let d = text_difference(&before.text, &after.text);
    let field = |a: usize, b: usize| TextRange::new(base + a, base + b);
    let marked_text = after.composing.map(|(a, b)| &after.text[a..b]);
    if !d.is_empty() {
        let inserted_end = d.from + d.inserted.len();
        match after.composing {
            // The edit is the composition's: the region replaces what it was (the edit's range
            // in `before`, grown to the region) and is marked.
            Some((a, b)) if a <= d.from && inserted_end <= b => {
                let grown_end = d.to + (b - inserted_end);
                let selected = selection_within(after.selection, (a, b));
                h.replace_and_mark_text(
                    Some(field(a, grown_end)),
                    marked_text.unwrap_or_default(),
                    selected,
                    window,
                    cx,
                );
            }
            composing => {
                h.replace_text(Some(field(d.from, d.to)), d.inserted, window, cx);
                if let Some((a, b)) = composing {
                    let text = &after.text[a..b];
                    h.replace_and_mark_text(Some(field(a, b)), text, None, window, cx);
                }
            }
        }
    } else {
        // The same text: only the composing region may have come or gone.
        let now = h.marked_range(cx);
        match after.composing {
            None if now.is_some() => h.unmark_text(window, cx),
            Some((a, b)) if now != Some(field(a, b)) => {
                let text = &after.text[a..b];
                h.replace_and_mark_text(Some(field(a, b)), text, None, window, cx);
            }
            _ => {}
        }
    }
    let wanted = Selection {
        anchor: base + after.selection.0,
        focus: base + after.selection.1,
    };
    if h.selection(cx) != Some(wanted) {
        h.set_selection(wanted, window, cx);
    }
    true
}

/// The selection inside a composing region, relative to it (for `replace_and_mark_text`).
fn selection_within(sel: (usize, usize), (a, b): (usize, usize)) -> Option<TextRange> {
    let (s, e) = (sel.0.min(sel.1), sel.0.max(sel.1));
    (a <= s && e <= b).then(|| TextRange::new(s - a, e - a))
}

/// android.text.InputType's and EditorInfo's constants.
pub mod editor {
    pub const TYPE_CLASS_TEXT: i32 = 0x1;
    pub const TYPE_CLASS_NUMBER: i32 = 0x2;
    pub const TYPE_NUMBER_FLAG_SIGNED: i32 = 0x1000;
    pub const TYPE_NUMBER_FLAG_DECIMAL: i32 = 0x2000;
    pub const TYPE_TEXT_VARIATION_URI: i32 = 0x10;
    pub const TYPE_TEXT_VARIATION_EMAIL_ADDRESS: i32 = 0x20;
    pub const TYPE_TEXT_VARIATION_PASSWORD: i32 = 0x80;
    pub const TYPE_TEXT_FLAG_CAP_SENTENCES: i32 = 0x4000;
    pub const TYPE_TEXT_FLAG_AUTO_CORRECT: i32 = 0x8000;
    pub const TYPE_TEXT_FLAG_MULTI_LINE: i32 = 0x20000;
    pub const IME_ACTION_GO: i32 = 2;
    pub const IME_ACTION_SEARCH: i32 = 3;
    pub const IME_ACTION_DONE: i32 = 6;
    pub const IME_FLAG_NO_EXTRACT_UI: i32 = 0x1000_0000;
    pub const IME_FLAG_NO_FULLSCREEN: i32 = 0x0200_0000;
    pub const IME_FLAG_NO_ENTER_ACTION: i32 = 0x4000_0000;
}

/// The field's purpose as EditorInfo's `inputType` and `imeOptions`: what keyboard the input
/// method shows (letters with suggestions, a URL's, an e-mail's, digits, a password's without
/// suggestions), and what its Enter key does (a new line in a multi-line field, else Done, Go,
/// Search).
pub fn editor_info(purpose: InputPurpose) -> (i32, i32) {
    use editor::*;
    let text = TYPE_CLASS_TEXT | TYPE_TEXT_FLAG_AUTO_CORRECT | TYPE_TEXT_FLAG_CAP_SENTENCES;
    let options = IME_FLAG_NO_EXTRACT_UI | IME_FLAG_NO_FULLSCREEN;
    match purpose {
        InputPurpose::Text => (text, options | IME_ACTION_DONE),
        InputPurpose::Multiline => (
            text | TYPE_TEXT_FLAG_MULTI_LINE,
            options | IME_FLAG_NO_ENTER_ACTION,
        ),
        InputPurpose::Search => (
            TYPE_CLASS_TEXT | TYPE_TEXT_FLAG_AUTO_CORRECT,
            options | IME_ACTION_SEARCH,
        ),
        InputPurpose::Url => (
            TYPE_CLASS_TEXT | TYPE_TEXT_VARIATION_URI,
            options | IME_ACTION_GO,
        ),
        InputPurpose::Email => (
            TYPE_CLASS_TEXT | TYPE_TEXT_VARIATION_EMAIL_ADDRESS,
            options | IME_ACTION_DONE,
        ),
        InputPurpose::Number => (
            TYPE_CLASS_NUMBER | TYPE_NUMBER_FLAG_SIGNED | TYPE_NUMBER_FLAG_DECIMAL,
            options | IME_ACTION_DONE,
        ),
        InputPurpose::Password => (
            TYPE_CLASS_TEXT | TYPE_TEXT_VARIATION_PASSWORD,
            options | IME_ACTION_DONE,
        ),
    }
}
