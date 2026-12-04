//! The browser's input as Atrament takes it (`web/webinput.h`, ported): the pure parts of the web
//! host, compiled and tested natively. The page's events come as strings and numbers; a DOM key
//! becomes a keystroke, the hidden textarea's composition and edits become calls of the focused
//! element's input handler.
//!
//! The textarea mirrors the focused field's text around its caret (what Gboard reads for
//! autocorrect and suggestions), with a sentinel space first when that is the field's start, so a
//! Backspace there is an edit too; what the textarea's edits change goes back as the field's
//! ranges. Offsets here are UTF-8 bytes (R5); the page's UTF-16 selection is converted at the
//! edge (`utf16_to_byte`).

use atrament_base::{TextRange, text_difference};
use atrament_ui::platform::{Appearance, Selection};
use atrament_ui::{App, Keystroke, Modifiers, Window};

/// The modifier bits the page packs from a DOM event.
pub const MOD_CTRL: u32 = 1;
pub const MOD_ALT: u32 = 2;
pub const MOD_SHIFT: u32 = 4;
pub const MOD_META: u32 = 8;
pub const MOD_ALT_GRAPH: u32 = 16;

/// The page's media queries as bits: prefers-color-scheme: dark, prefers-reduced-motion: reduce,
/// prefers-contrast: more or forced-colors: active.
pub const APPEARANCE_DARK: u32 = 1;
pub const APPEARANCE_REDUCED_MOTION: u32 = 2;
pub const APPEARANCE_HIGH_CONTRAST: u32 = 4;

/// The browser tells no text scale (its zoom is the device pixel ratio's).
pub fn appearance_from_mask(mask: u32) -> Appearance {
    Appearance {
        dark: mask & APPEARANCE_DARK != 0,
        reduced_motion: mask & APPEARANCE_REDUCED_MOTION != 0,
        high_contrast: mask & APPEARANCE_HIGH_CONTRAST != 0,
        text_scale: 1.0,
    }
}

/// AltGr types a letter: Ctrl and Alt (as Windows browsers report AltGr) do not count with it.
pub fn modifiers_from_mask(mask: u32) -> Modifiers {
    let alt_graph = mask & MOD_ALT_GRAPH != 0;
    Modifiers {
        control: mask & MOD_CTRL != 0 && !alt_graph,
        alt: mask & MOD_ALT != 0 && !alt_graph,
        shift: mask & MOD_SHIFT != 0,
        platform: mask & MOD_META != 0,
        function: false,
    }
}

const KEY_NAMES: [(&str, &str); 17] = [
    ("Enter", "enter"),
    ("Escape", "escape"),
    ("Tab", "tab"),
    ("Backspace", "backspace"),
    ("Delete", "delete"),
    ("Insert", "insert"),
    ("Home", "home"),
    ("End", "end"),
    ("PageUp", "pageup"),
    ("PageDown", "pagedown"),
    ("ArrowLeft", "left"),
    ("ArrowRight", "right"),
    ("ArrowUp", "up"),
    ("ArrowDown", "down"),
    (" ", "space"),
    ("ContextMenu", "menu"),
    ("BrowserBack", "back"),
];

/// A named key value of the DOM ("Enter", "F5", "AltGraph"): ASCII letters and digits, more than
/// one, the first upper-case. Anything else is the text the key types.
fn is_named_value(key: &str) -> bool {
    key.len() > 1
        && key.as_bytes()[0].is_ascii_uppercase()
        && key.bytes().all(|c| c.is_ascii_alphanumeric())
}

/// "F1" … "F24" → "f1" … "f24".
fn function_key(key: &str) -> Option<String> {
    let digits = key.strip_prefix('F')?;
    (!digits.is_empty() && digits.len() <= 2 && digits.bytes().all(|c| c.is_ascii_digit()))
        .then(|| format!("f{digits}"))
}

/// The key's position as a letter or a digit ("KeyC" → c, "Digit1" → 1), for shortcuts on
/// layouts whose keys type other letters.
fn position_name(code: &str) -> Option<String> {
    if let Some(c) = code.strip_prefix("Key")
        && c.len() == 1
        && c.as_bytes()[0].is_ascii_uppercase()
    {
        return Some(c.to_ascii_lowercase());
    }
    if let Some(d) = code.strip_prefix("Digit")
        && d.len() == 1
        && d.as_bytes()[0].is_ascii_digit()
    {
        return Some(d.to_string());
    }
    None
}

/// The key's name: a named key's, a function key's, any other the text it types in lower case;
/// none for a modifier, a dead key, the input method's keys (Process, Unidentified).
fn name_of(key: &str) -> Option<String> {
    if let Some((_, name)) = KEY_NAMES.iter().find(|(dom, _)| *dom == key) {
        return Some(name.to_string());
    }
    if let Some(f) = function_key(key) {
        return Some(f);
    }
    if key.is_empty() || is_named_value(key) {
        return None;
    }
    Some(key.to_lowercase())
}

/// A key value that is the text the key types (not a named key, not the space).
fn types_text(key: &str) -> bool {
    !is_named_value(key) && key != " "
}

fn is_ascii_alnum(text: &str) -> bool {
    text.len() == 1 && text.as_bytes()[0].is_ascii_alphanumeric()
}

/// A KeyboardEvent's `key` and `code` as a keystroke: the key's name (`enter`, `left`, `pageup`,
/// `f5`, `space`, a letter lower-case, any other character itself), its text only when it types
/// one (no Ctrl, no Super). With Ctrl or Super on a layout whose key is no ASCII letter or digit,
/// the name is the key's position (`KeyC` → c): shortcuts stay where they are. None for a modifier
/// alone, a dead key and the input method's keys.
pub fn keystroke_from_dom(key: &str, code: &str, modifiers: Modifiers) -> Option<Keystroke> {
    let name = name_of(key)?;
    let shortcut = modifiers.control || modifiers.platform;
    let key_name = if shortcut && types_text(key) && !is_ascii_alnum(key) {
        position_name(code).unwrap_or(name)
    } else {
        name
    };
    let key_char = if !shortcut && (types_text(key) || key == " ") {
        key.to_string()
    } else {
        String::new()
    };
    Some(Keystroke {
        modifiers,
        key: key_name,
        key_char,
    })
}

/// The focused field's text around its caret as the hidden textarea holds it: `text` is the
/// field's text from `base` (a sentinel space first when that is the field's start: `base` none),
/// the selection's ends as byte offsets in `text`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TextMirror {
    /// The field's byte offset where `text` starts; none: the field's start, behind the sentinel.
    pub base: Option<usize>,
    pub text: String,
    pub anchor: usize,
    pub focus: usize,
}

impl TextMirror {
    fn field_offset(&self, at: usize) -> usize {
        match self.base {
            Some(b) => b + at,
            None => at.saturating_sub(1),
        }
    }
}

/// The byte offset in `text` of a UTF-16 offset (the page's selectionStart), clamped to its end.
pub fn utf16_to_byte(text: &str, utf16: usize) -> usize {
    let mut units = 0;
    for (i, c) in text.char_indices() {
        if units >= utf16 {
            return i;
        }
        units += c.len_utf16();
    }
    text.len()
}

/// The UTF-16 offset of a byte offset of `text` (what the page's setSelectionRange takes).
pub fn byte_to_utf16(text: &str, byte: usize) -> usize {
    text[..byte.min(text.len())]
        .chars()
        .map(char::len_utf16)
        .sum()
}

fn floor_boundary(text: &str, mut at: usize) -> usize {
    // (Offsets from the page are on boundaries already; a clamp keeps them so.)
    at = at.min(text.len());
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

fn ceil_boundary(text: &str, mut at: usize) -> usize {
    at = at.min(text.len());
    while !text.is_char_boundary(at) {
        at += 1;
    }
    at
}

/// The textarea's mirror of the focused field of `window`: at most `radius` characters on each
/// side of the selection; none without a field.
pub fn mirror(window: &Window, cx: &mut App, radius: usize) -> Option<TextMirror> {
    let handler = window.input_handler()?;
    let mut h = handler.borrow_mut();
    let sel = h.selection(cx).unwrap_or_default();
    let around = sel.range();
    let length = h.text_length(cx);
    let whole = h.text_for_range(TextRange::new(0, length), cx);
    let from = whole[..around.start.min(whole.len())]
        .char_indices()
        .rev()
        .nth(radius.saturating_sub(1))
        .map_or(0, |(i, _)| i);
    let from = if radius == 0 { around.start } else { from };
    let to = whole[around.end.min(whole.len())..]
        .char_indices()
        .nth(radius)
        .map_or(whole.len(), |(i, _)| around.end + i);
    let mut m = TextMirror {
        base: Some(from),
        text: whole[from..to].to_string(),
        anchor: sel.anchor - from,
        focus: sel.focus - from,
    };
    if from == 0 {
        m.text.insert(0, ' ');
        m.base = None;
        m.anchor += 1;
        m.focus += 1;
    }
    Some(m)
}

/// What the textarea's edit asks of the field.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MirrorEdit {
    /// Nothing changed, or no field.
    None,
    /// The sentinel deleted: Backspace at the field's start.
    Backspace,
    /// Done through the input handler.
    Applied,
}

/// The textarea changed from `before` to `after`, its selection now [selection_start,
/// selection_end] (bytes of `after`): outside a composition the edit (what differs) replaces its
/// range of the field and the caret follows; inside one `composition` is the whole composed text,
/// ending at the selection, marked where it was (a word the input method took back included).
pub fn mirror_edited(
    window: &mut Window,
    cx: &mut App,
    before: &TextMirror,
    after: &str,
    selection_start: usize,
    selection_end: usize,
    composition: Option<&str>,
) -> MirrorEdit {
    let Some(handler) = window.input_handler() else {
        return MirrorEdit::None;
    };
    let mut h = handler.borrow_mut();
    let sentinel = usize::from(before.base.is_none());
    let length = before.text.len();
    if let Some(composed) = composition {
        // The composition ends at the caret; what it covers of `before` is what it replaced.
        let delta = after.len() as isize - length as isize;
        let start = (selection_end as isize - composed.len() as isize)
            .clamp(sentinel as isize, length as isize) as usize;
        let end = (selection_end as isize - delta).clamp(start as isize, length as isize) as usize;
        let (start, end) = (
            floor_boundary(&before.text, start),
            ceil_boundary(&before.text, end),
        );
        let range = TextRange::new(before.field_offset(start), before.field_offset(end));
        h.replace_and_mark_text(Some(range), composed, None, window, cx);
        return MirrorEdit::Applied;
    }
    let d = text_difference(&before.text, after);
    if d.is_empty() {
        return MirrorEdit::None;
    }
    if d.from < sentinel {
        return MirrorEdit::Backspace;
    }
    let range = TextRange::new(before.field_offset(d.from), before.field_offset(d.to));
    h.replace_text(Some(range), d.inserted, window, cx);
    let n = h.text_length(cx);
    let at = |x: usize| before.field_offset(x).min(n);
    h.set_selection(
        Selection {
            anchor: at(selection_start),
            focus: at(selection_end),
        },
        window,
        cx,
    );
    MirrorEdit::Applied
}

/// A composition's end: its text committed where it was marked, else at the selection.
pub fn commit(window: &mut Window, cx: &mut App, text: &str) -> bool {
    let Some(handler) = window.input_handler() else {
        return false;
    };
    let mut h = handler.borrow_mut();
    if text.is_empty() && h.marked_range(cx).is_none() {
        return false;
    }
    h.replace_text(None, text, window, cx);
    true
}

/// What the page's `<input type=file>` is made with for a pick request (`fileInputOptions`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FileInputOptions {
    /// The `accept` attribute: the MIME types, comma-separated (empty: any).
    pub accept: String,
    pub multiple: bool,
    /// `webkitdirectory`: a folder's files.
    pub directory: bool,
}

/// None for saving: the browser has no file input for it (it saves by downloading).
pub fn file_input_options(
    request: &atrament_ui::platform::FilePickRequest,
) -> Option<FileInputOptions> {
    use atrament_ui::platform::FilePickKind;
    let accept = request.mime_types.join(",");
    Some(match request.kind {
        FilePickKind::OpenFile => FileInputOptions {
            accept,
            ..Default::default()
        },
        FilePickKind::OpenFiles => FileInputOptions {
            accept,
            multiple: true,
            directory: false,
        },
        FilePickKind::OpenFolder => FileInputOptions {
            accept,
            multiple: true,
            directory: true,
        },
        FilePickKind::SaveFile => return None,
    })
}

/// A picked file as the picker's answer: the page's `blob:` URL for it (the browser has no
/// paths) with its name (its folder's path for a folder's file) as the fragment, percent-encoded.
pub fn picked_file_url(blob_url: &str, name: &str) -> String {
    let mut out = String::with_capacity(blob_url.len() + name.len() + 1);
    out.push_str(blob_url);
    out.push('#');
    for b in name.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~/".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// The picture's size decoded within `max_side` (`fitWithin`): the longer side at most
/// `max_side`, both scaled alike, never enlarged; 0: as it is. A sliver keeps a pixel.
pub fn fit_within(width: i32, height: i32, max_side: i32) -> (i32, i32) {
    let longer = width.max(height);
    if max_side <= 0 || longer <= max_side {
        return (width, height);
    }
    let k = f64::from(max_side) / f64::from(longer);
    (
        ((f64::from(width) * k).round() as i32).max(1),
        ((f64::from(height) * k).round() as i32).max(1),
    )
}

/// ImageData's straight RGBA premultiplied in place (the decoders' contract).
pub fn premultiply(rgba: &mut [u8]) {
    for px in rgba.as_chunks_mut::<4>().0 {
        let a = u32::from(px[3]);
        for c in &mut px[..3] {
            *c = ((u32::from(*c) * a + 127) / 255) as u8;
        }
    }
}
