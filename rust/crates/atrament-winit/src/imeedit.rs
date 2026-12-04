//! An input method's edits as Wayland's text-input-v3 delivers them (`freedesktop/imeedit.h`,
//! ported), applied to the focused element's input handler, and what the input method is told
//! back: the surrounding text (the preedit left out, within the protocol's 4000 bytes) and the
//! content type. The pure part of the Wayland host's own text input (`textinput.rs`), compiled
//! and tested natively. Offsets are UTF-8 bytes both in the protocol and in the handler (R5), so
//! the C++'s UTF-16 conversions are gone.

use atrament_base::TextRange;
use atrament_ui::platform::{InputPurpose, Selection};
use atrament_ui::{App, Window};

/// What one `done` brings: the new preedit (its caret as byte offsets in it; negative: hidden),
/// a committed string, how many bytes around the selection to delete.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ImeEvents {
    pub preedit: Option<String>,
    pub preedit_cursor_begin: i32,
    pub preedit_cursor_end: i32,
    pub commit: Option<String>,
    pub delete_before: u32,
    pub delete_after: u32,
}

impl ImeEvents {
    /// No preedit, commit nor deletion: the input method acknowledging the state it was sent
    /// (which ends a preedit shown, and changes nothing else).
    pub fn is_empty(&self) -> bool {
        self.preedit.is_none()
            && self.commit.is_none()
            && self.delete_before == 0
            && self.delete_after == 0
    }
}

fn floor(text: &str, mut at: usize) -> usize {
    at = at.min(text.len());
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

fn ceil(text: &str, mut at: usize) -> usize {
    at = at.min(text.len());
    while !text.is_char_boundary(at) {
        at += 1;
    }
    at
}

/// Applied in the protocol's order: the old preedit removed, the surrounding text deleted
/// (around the selection, which stays; whole characters, never past the text's ends), the commit
/// in place of the selection, the new preedit marked where the caret is. Whether there was a
/// field.
pub fn apply_ime_events(window: &mut Window, cx: &mut App, e: &ImeEvents) -> bool {
    let Some(handler) = window.input_handler() else {
        return false;
    };
    let mut h = handler.borrow_mut();
    if h.marked_range(cx).is_some() {
        // The old preedit gone, the caret where it began.
        h.replace_text(None, "", window, cx);
    }
    if (e.delete_before > 0 || e.delete_after > 0)
        && let Some(s) = h.selection(cx)
    {
        let len = h.text_length(cx);
        let text = h.text_for_range(TextRange::new(0, len), cx);
        let sel = s.range();
        // (After first: the offsets before it stay.) The selection itself stays.
        let end = floor(&text, sel.end + e.delete_after as usize);
        if end > sel.end {
            h.replace_text(Some(TextRange::new(sel.end, end)), "", window, cx);
        }
        let start = ceil(&text, sel.start.saturating_sub(e.delete_before as usize));
        let gone = sel.start - start.min(sel.start);
        if gone > 0 {
            h.replace_text(Some(TextRange::new(start, sel.start)), "", window, cx);
        }
        h.set_selection(
            Selection {
                anchor: s.anchor - gone,
                focus: s.focus - gone,
            },
            window,
            cx,
        );
    }
    if let Some(c) = &e.commit {
        h.replace_text(None, c, window, cx);
    }
    let Some(p) = e.preedit.as_deref().filter(|p| !p.is_empty()) else {
        return true;
    };
    let caret = (e.preedit_cursor_begin >= 0 && e.preedit_cursor_end >= 0).then(|| {
        let a = floor(p, e.preedit_cursor_begin as usize);
        let b = floor(p, e.preedit_cursor_end as usize);
        TextRange::new(a.min(b), a.max(b))
    });
    h.replace_and_mark_text(None, p, caret, window, cx);
    true
}

/// The text around the selection as the input method sees it: at most `max_bytes` (whole
/// characters, the selection kept whole where it fits, then as much before as after it), the
/// preedit left out; the caret and the anchor as byte offsets in it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Surrounding {
    pub text: String,
    pub cursor: usize,
    pub anchor: usize,
}

pub fn surrounding_of(window: &Window, cx: &mut App, max_bytes: usize) -> Option<Surrounding> {
    let handler = window.input_handler()?;
    let mut h = handler.borrow_mut();
    let s = h.selection(cx)?;
    let len = h.text_length(cx);
    let whole = h.text_for_range(TextRange::new(0, len), cx);
    let sel = s.range();
    let marked = h
        .marked_range(cx)
        .unwrap_or(TextRange::new(sel.start, sel.start));
    let (ms, me) = (marked.start.min(whole.len()), marked.end.min(whole.len()));
    // The preedit left out: the text before and after it, the selection outside it.
    let text = format!("{}{}", &whole[..ms], &whole[me..]);
    let clip = |at: usize| {
        if at <= ms {
            at
        } else {
            ms.max(at.saturating_sub(me - ms))
        }
    };
    let (a, f) = (
        clip(s.anchor).min(text.len()),
        clip(s.focus).min(text.len()),
    );
    let (from, to) = (a.min(f), a.max(f));
    let budget = max_bytes.saturating_sub(to - from);
    let start = ceil(&text, from.saturating_sub(budget / 2));
    let before = from - start;
    let end = floor(&text, to + budget.saturating_sub(before));
    Some(Surrounding {
        text: text[start..end].to_string(),
        cursor: f - start,
        anchor: a - start,
    })
}

/// zwp_text_input_v3's content type for a field's purpose: (hint, purpose) as the protocol's
/// enums.
pub fn content_type_of(purpose: InputPurpose) -> (u32, u32) {
    const COMPLETION: u32 = 0x1;
    const SPELLCHECK: u32 = 0x2;
    const AUTO_CAPITALIZATION: u32 = 0x4;
    const HIDDEN_TEXT: u32 = 0x40;
    const SENSITIVE_DATA: u32 = 0x80;
    const MULTILINE: u32 = 0x200;
    const NORMAL: u32 = 0;
    const NUMBER: u32 = 3;
    const URL: u32 = 5;
    const EMAIL: u32 = 6;
    const PASSWORD: u32 = 8;
    const PROSE: u32 = COMPLETION | SPELLCHECK | AUTO_CAPITALIZATION;
    match purpose {
        InputPurpose::Url => (COMPLETION, URL),
        InputPurpose::Email => (COMPLETION, EMAIL),
        InputPurpose::Number => (0, NUMBER),
        InputPurpose::Password => (HIDDEN_TEXT | SENSITIVE_DATA, PASSWORD),
        InputPurpose::Multiline => (PROSE | MULTILINE, NORMAL),
        // (No completion: every letter as typed.)
        InputPurpose::Search => (0, NORMAL),
        InputPurpose::Text => (PROSE, NORMAL),
    }
}
