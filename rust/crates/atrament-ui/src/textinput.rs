//! A text field (`ui/textinput.h`, docs/ATRAMENT.md M1): a view with its own state — the text,
//! the selection, the input method's marked text, an undo history — for a single line (a search
//! box) or a paragraph (a block of the editor).
//!
//! ```ignore
//! let name = cx.new_entity(|cx| TextInput::new(cx, TextInputOptions { placeholder: "Imię".into(), ..Default::default() }));
//! … .child(name.clone()) …                    // it is an element
//! name.read(cx).text()
//! cx.subscribe(&name, |me, e: &Changed, cx| …);
//! ```
//!
//! Editing: typing and the input method (composition shown underlined), arrows by grapheme,
//! Ctrl+arrows by word, Home/End by line, Shift extends, Backspace/Delete (Ctrl: a word), Ctrl+A,
//! Ctrl+C/X/V, Ctrl+Z / Ctrl+Shift+Z / Ctrl+Y, Enter (a new line when multiline, else
//! `Submitted`), the mouse: click, drag, Shift+click, double click (a word), triple click (all), a
//! middle click pasting the primary selection.
//!
//! The input method reaches the field through the window's input handler ([`InputHandler`]):
//! winit's `Ime::Preedit` is `replace_and_mark_text` (the composition, its cursor inside),
//! `Ime::Commit` is `replace_text`, `set_ime_cursor_area` asks `bounds_for_range` of the
//! selection. A composition is one undo step; a key the field acts on while composing commits it
//! first. Offsets are UTF-8 bytes of the text (docs/RUST.md R5).
//!
//! Styled text: `set_styler(f)` gives the text spans from a function of the text, asked again
//! whenever the text changes. Inline objects in the spans are one unit for the caret. The caret is
//! a bar, a block or an underline, blinking only while the field has the focus. A password shows
//! a dot per character and is never copied; a read-only field takes no input method.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use atrament_base::{Color, Corners, Edges, Point, Rect, Size, TRANSPARENT, TextRange, rgb, rgba};
use atrament_layout::{AvailableSpace, LayoutStyle, NodeId};
use atrament_scene::Background;
use atrament_text::{
    CaretAffinity, FontRun, InlineBox, ParagraphStyle, TextAlign, TextLayout,
    next_grapheme_boundary, next_word_end, previous_grapheme_boundary, previous_word_start,
    word_at,
};

use crate::accessibility::{AccessibilityAction, AccessibilityActionRequest, Role};
use crate::app::{App, Context, EntityId, FocusHandle, Render, Subscription};
use crate::div::div;
use crate::element::{Element, ElementId, IntoElement};
use crate::events::{
    ClickEvent, DispatchPhase, KeyDownEvent, Keystroke, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, PlatformInput, PointerKind,
};
use crate::platform::{CursorStyle, InputHandler, InputPurpose, Selection};
use crate::style::{Styled, TextPaintStyle, TextStyle, WhiteSpace};
use crate::text::{InlineObject, InlineObjectClick, InlineObjectLongPress, TextSpan, resolve_face};
use crate::window::{HitboxBehavior, HitboxId, Window};

const BLINK: Duration = Duration::from_millis(530);
const UNDO_LIMIT: usize = 200;
const DOT: char = '\u{2022}';

/// Where the caret is drawn: a bar before the character, a block over it, a line under it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CaretShape {
    #[default]
    Bar,
    Block,
    Underline,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TextInputOptions {
    pub placeholder: String,
    pub multiline: bool,
    pub purpose: InputPurpose,
    pub text: String,
    /// The field's accessible name; without one a screen reader names it by the placeholder.
    pub label: String,
    pub caret_color: Color,
    pub selection_color: Color,
    pub caret_shape: CaretShape,
    pub caret_blinks: bool,
    pub read_only: bool,
}

impl Default for TextInputOptions {
    fn default() -> Self {
        TextInputOptions {
            placeholder: String::new(),
            multiline: false,
            purpose: InputPurpose::Text,
            text: String::new(),
            label: String::new(),
            caret_color: rgb(0x8b93ff),
            selection_color: rgba(0x8b93ff55),
            caret_shape: CaretShape::Bar,
            caret_blinks: true,
            read_only: false,
        }
    }
}

/// The text changed (its new length).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Changed {
    pub length: usize,
}

/// Enter in a one-line field.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Submitted {
    pub text: String,
}

/// The caret or the selection moved (the text changed too).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SelectionChanged {
    pub selection: Selection,
}

/// The spans of a text (byte ranges of it), in order.
pub type Styler = Rc<dyn Fn(&str) -> Vec<TextSpan>>;

#[derive(Clone, Debug)]
struct Snapshot {
    text: String,
    selection: Selection,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct RevealKey {
    focused: bool,
    caret: usize,
    length: usize,
    viewport: Size,
}

pub struct TextInput {
    options: TextInputOptions,
    text: String,
    selection: Selection,
    marked: Option<TextRange>,
    focus: FocusHandle,
    styler: Option<Styler>,
    spans: RefCell<(u64, Vec<TextSpan>)>,
    text_revision: u64,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    coalesce_typing: bool,
    composition_undo: bool,
    caret_visible: bool,
    blinking: bool,
    blink: Option<Subscription>,
    preferred_x: Option<f32>,
    layout: Option<Arc<TextLayout>>,
    origin: Point,
    bounds: Rect,
    font_size: f32,
    dragging: bool,
    drag_anchor: usize,
    reveal_key: RevealKey,
    /// The press on an inline object that takes clicks, until its release.
    object_press: Option<(TextRange, MouseDownEvent)>,
}

impl std::fmt::Debug for TextInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TextInput")
            .field("text", &self.text)
            .field("selection", &self.selection)
            .field("marked", &self.marked)
            .finish()
    }
}

/// A password's text as drawn: a dot per character; offsets map by characters.
fn dots_of(text: &str) -> String {
    text.chars().map(|_| DOT).collect()
}

impl TextInput {
    pub fn new(cx: &mut Context<TextInput>, options: TextInputOptions) -> TextInput {
        let text = options.text.clone();
        let end = text.len();
        TextInput {
            options,
            text,
            selection: Selection::caret(end),
            marked: None,
            focus: cx.focus_handle(),
            styler: None,
            spans: RefCell::new((0, Vec::new())),
            text_revision: 1,
            undo: Vec::new(),
            redo: Vec::new(),
            coalesce_typing: false,
            composition_undo: false,
            caret_visible: true,
            blinking: false,
            blink: None,
            preferred_x: None,
            layout: None,
            origin: Point::default(),
            bounds: Rect::default(),
            font_size: 0.0,
            dragging: false,
            drag_anchor: 0,
            reveal_key: RevealKey::default(),
            object_press: None,
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }
    pub fn selection(&self) -> Selection {
        self.selection
    }
    pub fn marked_range(&self) -> Option<TextRange> {
        self.marked
    }
    pub fn focus_handle(&self) -> FocusHandle {
        self.focus
    }
    pub fn multiline(&self) -> bool {
        self.options.multiline
    }
    pub fn options(&self) -> &TextInputOptions {
        &self.options
    }
    /// A password: drawn as a dot per character, never copied.
    pub fn is_password(&self) -> bool {
        self.options.purpose == InputPurpose::Password
    }
    pub fn purpose(&self) -> InputPurpose {
        if self.options.multiline && self.options.purpose == InputPurpose::Text {
            InputPurpose::Multiline
        } else {
            self.options.purpose
        }
    }
    pub fn read_only(&self) -> bool {
        self.options.read_only
    }
    pub fn caret_shape(&self) -> CaretShape {
        self.options.caret_shape
    }
    pub fn caret_visible(&self) -> bool {
        self.caret_visible
    }
    /// The text as laid out in the last frame (a password's: its dots).
    pub fn layout(&self) -> Option<&Arc<TextLayout>> {
        self.layout.as_ref()
    }
    pub fn bounds(&self) -> Option<Rect> {
        self.layout.as_ref().map(|_| self.bounds)
    }

    fn clamp(&self, offset: usize) -> usize {
        let mut o = offset.min(self.text.len());
        while !self.text.is_char_boundary(o) {
            o -= 1;
        }
        o
    }

    /// The offset in the drawn text (a password's dots) of a text offset, and back.
    fn to_shown(&self, offset: usize) -> usize {
        if !self.is_password() {
            return offset;
        }
        self.text[..self.clamp(offset)].chars().count() * DOT.len_utf8()
    }
    fn text_offset_of_shown(&self, offset: usize) -> usize {
        if !self.is_password() {
            return offset;
        }
        let k = offset / DOT.len_utf8();
        self.text
            .char_indices()
            .nth(k)
            .map_or(self.text.len(), |(i, _)| i)
    }

    /// The layout of this text (not one of a text since changed).
    fn current_layout(&self) -> Option<&Arc<TextLayout>> {
        let l = self.layout.as_ref()?;
        let same = if self.is_password() {
            l.text().len() == self.text.chars().count() * DOT.len_utf8()
        } else {
            l.text() == self.text
        };
        same.then_some(l)
    }

    pub fn set_label(&mut self, label: &str, cx: &mut Context<TextInput>) {
        self.options.label = label.to_string();
        cx.notify();
    }
    pub fn set_placeholder(&mut self, placeholder: &str, cx: &mut Context<TextInput>) {
        if self.options.placeholder != placeholder {
            self.options.placeholder = placeholder.to_string();
            cx.notify();
        }
    }
    pub fn set_styler(
        &mut self,
        styler: impl Fn(&str) -> Vec<TextSpan> + 'static,
        cx: &mut Context<TextInput>,
    ) {
        self.styler = Some(Rc::new(styler));
        *self.spans.borrow_mut() = (0, Vec::new());
        cx.notify();
    }
    pub fn set_colors(&mut self, caret: Color, selection: Color, cx: &mut Context<TextInput>) {
        self.options.caret_color = caret;
        self.options.selection_color = selection;
        cx.notify();
    }
    pub fn set_caret(&mut self, shape: CaretShape, blinks: bool, cx: &mut Context<TextInput>) {
        if self.options.caret_shape == shape && self.options.caret_blinks == blinks {
            return;
        }
        self.options.caret_shape = shape;
        self.options.caret_blinks = blinks;
        self.restart_blink(cx);
        cx.notify();
    }
    pub fn set_read_only(&mut self, read_only: bool, cx: &mut Context<TextInput>) {
        if self.options.read_only == read_only {
            return;
        }
        self.options.read_only = read_only;
        // An input method's composition cannot go on in a field that takes no text.
        if read_only && self.marked.is_some() {
            self.marked = None;
            self.composition_undo = false;
        }
        cx.notify();
    }
    /// The styler asked again for the current text (in the next frame).
    pub fn restyle(&mut self, cx: &mut Context<TextInput>) {
        self.spans.borrow_mut().0 = 0;
        cx.notify();
    }
    /// The spans of the current text (the styler's, computed once per text).
    pub fn spans(&self) -> Vec<TextSpan> {
        let mut s = self.spans.borrow_mut();
        if s.0 != self.text_revision {
            *s = (
                self.text_revision,
                self.styler
                    .as_ref()
                    .map(|f| f(&self.text))
                    .unwrap_or_default(),
            );
        }
        s.1.clone()
    }
    /// Forgets the undo history.
    pub fn clear_undo(&mut self) {
        self.undo.clear();
        self.redo.clear();
        self.coalesce_typing = false;
    }

    fn previous_stop(&self, offset: usize) -> usize {
        if !self.is_password()
            && let Some(l) = self.current_layout()
        {
            return l.previous_caret_stop(offset);
        }
        previous_grapheme_boundary(&self.text, offset)
    }
    fn next_stop(&self, offset: usize) -> usize {
        if !self.is_password()
            && let Some(l) = self.current_layout()
        {
            return l.next_caret_stop(offset);
        }
        next_grapheme_boundary(&self.text, offset)
    }

    /// Where a range is (window logical px), from the last frame.
    pub fn bounds_for_range(&self, range: TextRange) -> Option<Rect> {
        let l = self.layout.as_ref()?;
        let (a, b) = (self.to_shown(range.start), self.to_shown(range.end));
        if a >= b {
            return Some(
                l.caret_rect(a, CaretAffinity::Downstream)
                    .translated(self.origin),
            );
        }
        let mut total: Option<Rect> = None;
        for r in l.selection_rects(TextRange::new(a, b)) {
            total = Some(total.map_or(r, |t| t.united(&r)));
        }
        Some(total.unwrap_or_default().translated(self.origin))
    }
    pub fn offset_for_point(&self, point: Point) -> Option<usize> {
        let l = self.layout.as_ref()?;
        Some(self.text_offset_of_shown(l.offset_at(point - self.origin).0))
    }

    /// Whether the caret is to be scrolled into view in this frame.
    fn reveal_wanted(&mut self, focused: bool, viewport: Size) -> bool {
        let key = RevealKey {
            focused,
            caret: self.selection.focus,
            length: self.text.len(),
            viewport,
        };
        let want = focused && key != self.reveal_key;
        self.reveal_key = key;
        want
    }

    /// The caret's shape on the last frame's layout (window px).
    pub fn caret_box(&self) -> Option<Rect> {
        let l = self.current_layout()?;
        let focus = self.to_shown(self.clamp(self.selection.focus));
        let caret = l.caret_rect(focus, CaretAffinity::Downstream);
        let shape = self.options.caret_shape;
        if shape == CaretShape::Bar {
            return Some(
                Rect::from_xywh(
                    caret.left() - 0.5,
                    caret.top() + 1.0,
                    1.5,
                    (caret.height() - 2.0).max(2.0),
                )
                .translated(self.origin),
            );
        }
        if !self.selection.range().is_empty() {
            return None;
        }
        let line_index = l.line_index(focus, CaretAffinity::Downstream);
        let line = l.lines()[line_index];
        let mut width = 0.0;
        if focus < line.end {
            let next = l.next_caret_stop(focus);
            if l.line_index(next, CaretAffinity::Upstream) == line_index {
                width = l.caret_x(next, CaretAffinity::Upstream) - caret.left();
            }
        }
        if width < 1.0 {
            let em = if self.font_size > 0.0 {
                self.font_size
            } else {
                caret.height() / 1.5
            };
            width = (em / 2.0).max(2.0);
        }
        if shape == CaretShape::Block {
            return Some(
                Rect::from_xywh(caret.left(), caret.top(), width, caret.height())
                    .translated(self.origin),
            );
        }
        let y = line.top + line.baseline + (line.descent * 0.6).max(1.0);
        Some(
            Rect::from_xywh(caret.left(), y.min(caret.bottom() - 2.0), width, 2.0)
                .translated(self.origin),
        )
    }

    fn push_undo(&mut self) {
        self.undo.push(Snapshot {
            text: self.text.clone(),
            selection: self.selection,
        });
        if self.undo.len() > UNDO_LIMIT {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    fn changed(&mut self, cx: &mut Context<TextInput>) {
        self.preferred_x = None;
        self.text_revision += 1;
        self.restart_blink(cx);
        cx.emit(Changed {
            length: self.text.len(),
        });
        cx.emit(SelectionChanged {
            selection: self.selection,
        });
        cx.notify();
    }

    fn selection_moved(&mut self, cx: &mut Context<TextInput>) {
        cx.emit(SelectionChanged {
            selection: self.selection,
        });
        // What is selected is the primary selection (never a password's).
        if !self.selection.range().is_empty() && !self.is_password() {
            cx.write_to_primary_selection(self.selected_text());
        }
    }

    fn restart_blink(&mut self, cx: &mut Context<TextInput>) {
        self.caret_visible = true;
        if self.blinking && self.options.caret_blinks {
            self.schedule_blink(cx);
        } else {
            self.blink = None;
        }
    }

    fn schedule_blink(&mut self, cx: &mut Context<TextInput>) {
        self.blink = Some(cx.set_timeout(BLINK, |t: &mut TextInput, cx| {
            if !t.options.caret_blinks {
                t.caret_visible = true;
                return;
            }
            t.caret_visible = !t.caret_visible;
            cx.notify();
            t.schedule_blink(cx);
        }));
    }

    pub fn set_text(&mut self, text: &str, cx: &mut Context<TextInput>) {
        self.push_undo();
        self.text = text.to_string();
        self.marked = None;
        self.selection = Selection::caret(self.text.len());
        self.coalesce_typing = false;
        self.changed(cx);
    }

    /// Replaces a range with `text`: an undo step (typing coalesces into one until the caret
    /// moves or something else is done).
    pub fn replace(&mut self, range: TextRange, text: &str, cx: &mut Context<TextInput>) {
        let a = self.clamp(range.start.min(range.end));
        let b = self.clamp(range.start.max(range.end));
        let typing = a == b && !text.is_empty() && text.chars().count() <= 2 && text != "\n";
        if !(typing && self.coalesce_typing) {
            self.push_undo();
        }
        self.coalesce_typing = typing;
        self.text.replace_range(a..b, text);
        self.selection = Selection::caret(a + text.len());
        self.changed(cx);
    }

    pub fn insert(&mut self, text: &str, cx: &mut Context<TextInput>) {
        let range = self.marked.unwrap_or(self.selection.range());
        let t = self.normalized(text);
        self.replace(range, &t, cx);
        self.marked = None;
    }

    fn normalized(&self, text: &str) -> String {
        if self.options.multiline {
            return text.to_string();
        }
        // One line: line breaks typed or pasted become spaces.
        text.chars()
            .map(|c| match c {
                '\n' | '\r' | '\u{2028}' | '\u{2029}' => ' ',
                c => c,
            })
            .collect()
    }

    /// An assistive technology's action (focus, set the text, replace a range, select).
    pub fn perform_accessibility_action(
        &mut self,
        request: &AccessibilityActionRequest,
        window: &mut Window,
        cx: &mut Context<TextInput>,
    ) -> bool {
        match request.action {
            AccessibilityAction::Click | AccessibilityAction::Focus => {
                window.focus(&self.focus);
                true
            }
            AccessibilityAction::SetValue | AccessibilityAction::ReplaceText => {
                if self.options.read_only {
                    return false;
                }
                let range = if request.action == AccessibilityAction::SetValue {
                    TextRange::new(0, self.text.len())
                } else {
                    request.range
                };
                self.marked = None;
                self.coalesce_typing = false;
                let t = self.normalized(&request.text);
                self.replace(range, &t, cx);
                self.coalesce_typing = false;
                true
            }
            AccessibilityAction::SetSelection => {
                self.set_selection(request.range.start, request.range.end, cx);
                true
            }
            _ => false,
        }
    }

    pub fn set_selection(&mut self, anchor: usize, focus: usize, cx: &mut Context<TextInput>) {
        let before = self.selection;
        self.selection = Selection {
            anchor: self.clamp(anchor),
            focus: self.clamp(focus),
        };
        self.coalesce_typing = false;
        self.restart_blink(cx);
        if self.selection != before {
            self.selection_moved(cx);
        }
        cx.notify();
    }

    pub fn move_caret(&mut self, offset: usize, extend: bool, cx: &mut Context<TextInput>) {
        let o = self.clamp(offset);
        let anchor = if extend { self.selection.anchor } else { o };
        self.set_selection(anchor, o, cx);
    }

    pub fn delete_backward(&mut self, word: bool, cx: &mut Context<TextInput>) {
        let sel = self.selection.range();
        if !sel.is_empty() {
            self.replace(sel, "", cx);
            return;
        }
        if sel.start == 0 {
            return;
        }
        let from = if word {
            previous_word_start(&self.text, sel.start)
        } else {
            self.previous_stop(sel.start)
        };
        self.coalesce_typing = false;
        self.replace(TextRange::new(from, sel.start), "", cx);
    }

    pub fn delete_forward(&mut self, word: bool, cx: &mut Context<TextInput>) {
        let sel = self.selection.range();
        if !sel.is_empty() {
            self.replace(sel, "", cx);
            return;
        }
        if sel.start >= self.text.len() {
            return;
        }
        let to = if word {
            next_word_end(&self.text, sel.start)
        } else {
            self.next_stop(sel.start)
        };
        self.coalesce_typing = false;
        self.replace(TextRange::new(sel.start, to), "", cx);
    }

    pub fn select_all(&mut self, cx: &mut Context<TextInput>) {
        let n = self.text.len();
        self.set_selection(0, n, cx);
    }

    pub fn undo(&mut self, cx: &mut Context<TextInput>) {
        let Some(s) = self.undo.pop() else {
            return;
        };
        self.redo.push(Snapshot {
            text: std::mem::replace(&mut self.text, s.text),
            selection: self.selection,
        });
        self.selection = s.selection;
        self.marked = None;
        self.coalesce_typing = false;
        self.changed(cx);
    }

    pub fn redo(&mut self, cx: &mut Context<TextInput>) {
        let Some(s) = self.redo.pop() else {
            return;
        };
        self.undo.push(Snapshot {
            text: std::mem::replace(&mut self.text, s.text),
            selection: self.selection,
        });
        self.selection = s.selection;
        self.marked = None;
        self.coalesce_typing = false;
        self.changed(cx);
    }

    /// The text selected now (empty: a caret).
    pub fn selected_text(&self) -> &str {
        let r = self.selection.range();
        &self.text[r.start..r.end]
    }

    pub fn copy(&self, cx: &App) {
        // A password never goes to the clipboard.
        if !self.selection.range().is_empty() && !self.is_password() {
            cx.write_to_clipboard(self.selected_text());
        }
    }

    pub fn cut(&mut self, cx: &mut Context<TextInput>) {
        self.copy(cx);
        if !self.selection.range().is_empty() && !self.is_password() {
            self.coalesce_typing = false;
            let r = self.selection.range();
            self.replace(r, "", cx);
        }
    }

    pub fn paste(&mut self, cx: &mut Context<TextInput>) {
        if let Some(text) = cx.read_from_clipboard() {
            self.insert_alone(&text, cx);
        }
    }

    /// A middle click at `at`: the caret there, the primary selection put in.
    pub fn paste_primary(&mut self, at: Point, window: &mut Window, cx: &mut Context<TextInput>) {
        let offset = self.offset_for_point(at);
        let text = cx.read_from_primary_selection();
        let (Some(offset), Some(text)) = (offset, text) else {
            return;
        };
        if self.read_only() {
            return;
        }
        window.focus(&self.focus);
        self.unmark(cx);
        self.move_caret(offset, false, cx);
        self.insert_alone(&text, cx);
    }

    /// A paste's text in: an undo step of its own.
    pub fn insert_alone(&mut self, text: &str, cx: &mut Context<TextInput>) {
        self.coalesce_typing = false;
        self.insert(text, cx);
        self.coalesce_typing = false;
    }

    /// The input method's composition: `text` marked in place of `range` (none: the marked text,
    /// else the selection), the caret or selection inside it at `selected_within`.
    pub fn set_marked_text(
        &mut self,
        range: Option<TextRange>,
        text: &str,
        selected_within: Option<TextRange>,
        cx: &mut Context<TextInput>,
    ) {
        let r = range.or(self.marked).unwrap_or(self.selection.range());
        let a = self.clamp(r.start.min(r.end));
        let b = self.clamp(r.start.max(r.end));
        if self.marked.is_none() {
            self.composition_undo = false;
        }
        // A composition is one undo step, from its first change of the text.
        if !self.composition_undo && !text.is_empty() && &self.text[a..b] != text {
            self.push_undo();
            self.composition_undo = true;
        }
        self.text.replace_range(a..b, text);
        if text.is_empty() {
            // Cancelled: the text is as it was before, and so is the history.
            if self.marked.is_some()
                && self.composition_undo
                && self.undo.last().is_some_and(|s| s.text == self.text)
            {
                self.undo.pop();
            }
            self.composition_undo = false;
            self.marked = None;
            self.selection = Selection::caret(a);
        } else {
            self.marked = Some(TextRange::new(a, a + text.len()));
            self.selection = match selected_within {
                Some(w) => {
                    let inside = |o: usize| {
                        let mut o = o.min(text.len());
                        while !text.is_char_boundary(o) {
                            o -= 1;
                        }
                        a + o
                    };
                    Selection {
                        anchor: inside(w.start),
                        focus: inside(w.end),
                    }
                }
                None => Selection::caret(a + text.len()),
            };
        }
        self.coalesce_typing = false;
        self.changed(cx);
    }

    /// Commits text in place of the composition (or the selection): the composition's undo step.
    pub fn commit_text(
        &mut self,
        range: Option<TextRange>,
        text: &str,
        cx: &mut Context<TextInput>,
    ) {
        let Some(marked) = self.marked else {
            let r = range.unwrap_or(self.selection.range());
            let t = self.normalized(text);
            self.replace(r, &t, cx);
            return;
        };
        let r = range.unwrap_or(marked);
        let a = self.clamp(r.start.min(r.end));
        let b = self.clamp(r.start.max(r.end));
        let t = self.normalized(text);
        if !self.composition_undo && self.text[a..b] != *t {
            self.push_undo();
        }
        self.text.replace_range(a..b, &t);
        self.marked = None;
        self.composition_undo = false;
        self.coalesce_typing = false;
        self.selection = Selection::caret(a + t.len());
        self.changed(cx);
    }

    pub fn unmark(&mut self, cx: &mut Context<TextInput>) {
        if self.marked.take().is_some() {
            self.composition_undo = false;
            cx.notify();
        }
    }

    /// A key the field acts on; whether it did.
    pub fn handle_key(&mut self, k: &Keystroke, cx: &mut Context<TextInput>) -> bool {
        let m = k.modifiers;
        // A key the field acts on while an input method composes ends the composition first.
        const ENDS: [&str; 9] = [
            "left",
            "right",
            "home",
            "end",
            "up",
            "down",
            "backspace",
            "delete",
            "enter",
        ];
        if self.marked.is_some() && (m.secondary() || ENDS.contains(&k.key.as_str())) {
            self.marked = None;
            self.composition_undo = false;
        }
        let word = m.control || m.alt;
        let focus = self.selection.focus;
        let sel = self.selection.range();
        let read_only = self.options.read_only;
        match k.key.as_str() {
            "left" => {
                if !m.shift && !sel.is_empty() && !word {
                    self.move_caret(sel.start, false, cx);
                } else {
                    let to = if word {
                        previous_word_start(&self.text, focus)
                    } else {
                        self.previous_stop(focus)
                    };
                    self.move_caret(to, m.shift, cx);
                }
                self.preferred_x = None;
                return true;
            }
            "right" => {
                if !m.shift && !sel.is_empty() && !word {
                    self.move_caret(sel.end, false, cx);
                } else {
                    let to = if word {
                        next_word_end(&self.text, focus)
                    } else {
                        self.next_stop(focus)
                    };
                    self.move_caret(to, m.shift, cx);
                }
                self.preferred_x = None;
                return true;
            }
            "home" | "end" => {
                let home = k.key == "home";
                let mut target = if home { 0 } else { self.text.len() };
                if !m.control
                    && let Some(l) = self.current_layout()
                    && !l.lines().is_empty()
                {
                    let line =
                        l.lines()[l.line_index(self.to_shown(focus), CaretAffinity::Downstream)];
                    target = self.text_offset_of_shown(if home { line.start } else { line.end });
                }
                self.move_caret(target, m.shift, cx);
                self.preferred_x = None;
                return true;
            }
            "up" | "down" => {
                let Some(l) = self.current_layout().cloned() else {
                    return false;
                };
                let shown = self.to_shown(focus);
                let x = self
                    .preferred_x
                    .unwrap_or_else(|| l.caret_x(shown, CaretAffinity::Downstream));
                let target = if k.key == "up" {
                    l.offset_above(shown, x)
                } else {
                    l.offset_below(shown, x)
                };
                match target {
                    Some(t) => {
                        let t = self.text_offset_of_shown(t);
                        self.move_caret(t, m.shift, cx);
                    }
                    None => {
                        // Past the first or last line: to the start or the end.
                        if !self.options.multiline {
                            return false;
                        }
                        let to = if k.key == "up" { 0 } else { self.text.len() };
                        self.move_caret(to, m.shift, cx);
                    }
                }
                self.preferred_x = Some(x);
                return true;
            }
            "backspace" => {
                if !read_only {
                    self.delete_backward(word, cx);
                }
                return true;
            }
            "delete" => {
                if !read_only {
                    self.delete_forward(word, cx);
                }
                return true;
            }
            "enter" => {
                if read_only && self.options.multiline {
                    return true;
                }
                if self.options.multiline && !m.control {
                    self.coalesce_typing = false;
                    self.insert("\n", cx);
                } else {
                    cx.emit(Submitted {
                        text: self.text.clone(),
                    });
                }
                return true;
            }
            _ => {}
        }
        if m.secondary() && !m.alt {
            match k.key.as_str() {
                "a" => self.select_all(cx),
                "c" => self.copy(cx),
                "x" => {
                    if read_only {
                        self.copy(cx);
                    } else {
                        self.cut(cx);
                    }
                }
                "v" => {
                    if !read_only {
                        self.paste(cx);
                    }
                }
                "z" => {
                    if !read_only {
                        if m.shift {
                            self.redo(cx);
                        } else {
                            self.undo(cx);
                        }
                    }
                }
                "y" => {
                    if !read_only {
                        self.redo(cx);
                    }
                }
                _ => return false,
            }
            return true;
        }
        false
    }
}

impl Render for TextInput {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The caret blinks only while the field has the focus.
        let focused = self.focus.is_focused(window);
        if focused && !self.blinking {
            self.blinking = true;
            self.restart_blink(cx);
        } else if !focused && self.blinking {
            self.blinking = false;
            self.blink = None;
            self.caret_visible = true;
        }
        // A composition ends with the focus, as it stands.
        if !focused && self.marked.is_some() {
            self.marked = None;
            self.composition_undo = false;
        }
        let id = cx.entity_id();
        let element = TextInputElement {
            id,
            text: if self.is_password() {
                dots_of(&self.text)
            } else {
                self.text.clone()
            },
            spans: if self.is_password() {
                Vec::new()
            } else {
                self.spans()
            },
            placeholder: self.options.placeholder.clone(),
            multiline: self.options.multiline,
            runs: Rc::new(Vec::new()),
            paint: Vec::new(),
            piece_sizes: Vec::new(),
            objects: Vec::new(),
            base_run: FontRun::default(),
            line_height: 0.0,
            text_color: Color::default(),
            align: TextAlign::Left,
            layout: None,
            measured: Rc::new(RefCell::new(None)),
            object_hitboxes: Vec::new(),
        };
        div()
            .id(ElementId::number(id))
            .flex_row()
            .w_full()
            .min_w_0()
            .track_focus(&self.focus)
            .key_context("TextInput")
            .role(Role::TextInput)
            .cursor_text()
            .on_key_down(
                cx.listener(|t: &mut TextInput, e: &KeyDownEvent, w: &mut Window, cx| {
                    if t.handle_key(&e.keystroke, cx) {
                        w.stop_propagation();
                    }
                }),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(
                    |t: &mut TextInput, e: &MouseDownEvent, w: &mut Window, cx| {
                        let Some(at) = t.offset_for_point(e.position) else {
                            return;
                        };
                        w.focus(&t.focus);
                        // A press ends the composition as it stands.
                        t.unmark(cx);
                        if e.click_count >= 3 {
                            t.select_all(cx);
                        } else if e.click_count == 2 {
                            let r = word_at(&t.text, at);
                            t.set_selection(r.start, r.end, cx);
                        } else {
                            t.move_caret(at, e.modifiers.shift, cx);
                        }
                        // A finger or a pen drags no selection — its drag scrolls.
                        t.dragging = e.pointer == PointerKind::Mouse;
                        t.drag_anchor = t.selection.anchor;
                    },
                ),
            )
            .on_mouse_move(cx.listener(|t: &mut TextInput, e: &MouseMoveEvent, _, cx| {
                if !t.dragging || e.pressed_button != Some(MouseButton::Left) {
                    return;
                }
                if let Some(at) = t.offset_for_point(e.position) {
                    let anchor = t.drag_anchor;
                    t.set_selection(anchor, at, cx);
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|t: &mut TextInput, _: &MouseUpEvent, _, _| t.dragging = false),
            )
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(
                    |t: &mut TextInput, e: &MouseDownEvent, w: &mut Window, cx| {
                        t.paste_primary(e.position, w, cx)
                    },
                ),
            )
            .child(element)
    }
}

/// The element inside a TextInput's div: lays the text out, paints the selection, the text, the
/// composition's underline and the caret, and gives the window the input handler.
struct TextInputElement {
    id: EntityId,
    /// As drawn (a password's dots).
    text: String,
    spans: Vec<TextSpan>,
    placeholder: String,
    multiline: bool,
    runs: Rc<Vec<FontRun>>,
    paint: Vec<TextPaintStyle>,
    piece_sizes: Vec<f32>,
    objects: Vec<(InlineObject, TextRange)>,
    base_run: FontRun,
    line_height: f32,
    text_color: Color,
    align: TextAlign,
    layout: Option<Arc<TextLayout>>,
    measured: Rc<RefCell<Option<Arc<TextLayout>>>>,
    /// The objects that take presses, as laid out in this frame.
    object_hitboxes: Vec<ObjectHitbox>,
}

/// An inline object that takes presses: its hitbox, its text and box (window px), its handlers
/// (copied: the field's spans may be styled anew before the events of this frame are over).
#[derive(Clone)]
struct ObjectHitbox {
    hitbox: HitboxId,
    range: TextRange,
    bounds: Rect,
    on_click: Option<InlineObjectClick>,
    on_long_press: Option<InlineObjectLongPress>,
}

fn paragraph(
    white_space: WhiteSpace,
    line_height: f32,
    align: TextAlign,
    wrap: Option<f32>,
) -> ParagraphStyle {
    ParagraphStyle {
        wrap_width: if white_space == WhiteSpace::NoWrap {
            None
        } else {
            wrap
        },
        line_height,
        align,
        align_width: if align != TextAlign::Left { wrap } else { None },
        ..Default::default()
    }
}

impl TextInputElement {
    /// The presses of objects that take them, before the field's own (its caret stays): a click
    /// (the press and the release over the same object, any button) and a finger held on one.
    fn register_object_listeners(&self, window: &mut Window) {
        if self.object_hitboxes.is_empty() {
            return;
        }
        let id = self.id;
        for h in &self.object_hitboxes {
            let Some(on_long_press) = h.on_long_press.clone() else {
                continue;
            };
            let bounds = h.bounds;
            window.on_long_press(
                h.hitbox,
                Rc::new(move |at, w, cx| {
                    cx.update_entity::<TextInput, _>(id, |t, _| t.object_press = None);
                    on_long_press(at, bounds, w, cx);
                }),
            );
        }
        let hitboxes = Rc::new(self.object_hitboxes.clone());
        window.on_mouse_event(move |input, phase, w, cx| {
            if phase != DispatchPhase::Bubble {
                return;
            }
            match input {
                PlatformInput::MouseDown(down) => {
                    if down.scroll_only {
                        return;
                    }
                    if let Some(h) = hitboxes
                        .iter()
                        .find(|h| h.on_click.is_some() && w.is_hovered(h.hitbox))
                    {
                        let press = (h.range, down.clone());
                        cx.update_entity::<TextInput, _>(id, |t, _| t.object_press = Some(press));
                        w.stop_propagation();
                    }
                }
                PlatformInput::MouseUp(up) => {
                    let Some((range, down)) = cx
                        .update_entity::<TextInput, _>(id, |t, _| t.object_press.take())
                        .flatten()
                    else {
                        return;
                    };
                    if up.cancelled {
                        return;
                    }
                    let Some(h) = hitboxes.iter().find(|h| {
                        h.range.start == range.start
                            && h.on_click.is_some()
                            && w.is_hovered(h.hitbox)
                    }) else {
                        return;
                    };
                    let click = ClickEvent {
                        down,
                        up: up.clone(),
                        ..Default::default()
                    };
                    let on_click = h.on_click.clone().expect("checked");
                    w.stop_propagation();
                    on_click(&click, h.bounds, w, cx);
                }
                _ => {}
            }
        });
    }

    fn white_space(&self) -> WhiteSpace {
        if self.multiline {
            WhiteSpace::Normal
        } else {
            WhiteSpace::NoWrap
        }
    }

    /// The text's font runs and paint styles: the inherited style refined by the styler's spans.
    fn build_runs(&mut self, base: &TextStyle, cx: &App) {
        let system = cx.text_system().borrow();
        let len = self.text.len();
        let mut runs = Vec::new();
        if self.spans.is_empty() {
            let mut r = self.base_run.clone();
            r.length = len;
            runs.push(r);
            self.paint.push(base.paint_style());
            self.piece_sizes.push(base.font_size);
            self.runs = Rc::new(runs);
            return;
        }
        let clamp = |r: TextRange| TextRange::new(r.start.min(len), r.end.min(len));
        for s in &self.spans {
            let r = clamp(s.range);
            if let Some(o) = &s.object
                && !r.is_empty()
                && !self
                    .objects
                    .iter()
                    .any(|(_, x)| x.start < r.end && r.start < x.end)
            {
                self.objects.push((o.clone(), r));
            }
        }
        self.objects.sort_by_key(|(_, r)| r.start);
        let mut cuts = vec![0, len];
        for s in &self.spans {
            let r = clamp(s.range);
            cuts.extend([r.start, r.end]);
        }
        cuts.sort_unstable();
        cuts.dedup();
        cuts.retain(|&c| {
            self.text.is_char_boundary(c)
                && !self.objects.iter().any(|(_, o)| o.start < c && c < o.end)
        });
        let mut next_object = 0;
        for w in cuts.windows(2) {
            let (a, b) = (w[0], w[1]);
            let mut style = base.clone();
            for s in &self.spans {
                if s.range.start <= a && s.range.end >= b {
                    s.style.apply_to(&mut style);
                }
            }
            let mut r = FontRun {
                length: b - a,
                face: resolve_face(&system, &style),
                font_size: style.font_size,
                features: style.font_features.clone(),
                style_index: self.paint.len() as u32,
                ..Default::default()
            };
            if next_object < self.objects.len() && self.objects[next_object].1.start == a {
                let size = self.objects[next_object].0.size;
                next_object += 1;
                let unit = if size.em { style.font_size } else { 1.0 };
                r.inline_box = Some(InlineBox {
                    width: size.width * unit,
                    ascent: size.ascent * unit,
                    descent: size.descent * unit,
                });
            }
            runs.push(r);
            self.paint.push(style.paint_style());
            self.piece_sizes.push(style.font_size);
        }
        if len == 0 && runs.is_empty() {
            let mut r = self.base_run.clone();
            r.length = 0;
            runs.push(r);
            self.paint.push(base.paint_style());
            self.piece_sizes.push(base.font_size);
        }
        self.runs = Rc::new(runs);
    }
}

impl Element for TextInputElement {
    fn request_layout(&mut self, window: &mut Window, cx: &mut App) -> NodeId {
        let base = window.text_style().clone();
        self.line_height = base.resolved_line_height();
        self.text_color = base.color;
        self.align = base.align;
        self.base_run = FontRun {
            face: resolve_face(&cx.text_system().borrow(), &base),
            font_size: base.font_size,
            features: base.font_features.clone(),
            ..Default::default()
        };
        self.build_runs(&base, cx);
        let style = LayoutStyle {
            flex_grow: 1.0,
            ..LayoutStyle::default()
        };
        let (system, text, runs, measured) = (
            cx.text_system().clone(),
            self.text.clone(),
            self.runs.clone(),
            self.measured.clone(),
        );
        let (ws, lh, align) = (self.white_space(), self.line_height, self.align);
        window.request_measured_layout(
            &style,
            Box::new(move |known_width, known_height, available_width, _| {
                let wrap = known_width.or(match available_width {
                    AvailableSpace::Definite(w) => Some(w),
                    AvailableSpace::MinContent => Some(0.0),
                    AvailableSpace::MaxContent => None,
                });
                let layout =
                    system
                        .borrow_mut()
                        .layout(&text, &runs, &paragraph(ws, lh, align, wrap));
                let mut s = layout.size();
                *measured.borrow_mut() = Some(layout);
                s.width = known_width.unwrap_or(s.width.max(2.0));
                if let Some(h) = known_height {
                    s.height = h;
                }
                s
            }),
        )
    }

    fn prepaint(&mut self, bounds: Rect, window: &mut Window, cx: &mut App) {
        let layout = cx.text_system().borrow_mut().layout(
            &self.text,
            &self.runs,
            &paragraph(
                self.white_space(),
                self.line_height,
                self.align,
                Some(bounds.width()),
            ),
        );
        let focused = window.is_focused(
            cx.read_entity::<TextInput>(self.id)
                .map_or(0, |t| t.focus.id()),
        );
        let viewport = window.viewport_size();
        let font_size = self.base_run.font_size;
        let l = layout.clone();
        let reveal = cx
            .update_entity::<TextInput, _>(self.id, |t, _| {
                t.layout = Some(l);
                t.origin = bounds.origin;
                t.bounds = bounds;
                t.font_size = font_size;
                t.reveal_wanted(focused, viewport)
                    .then(|| t.to_shown(t.selection.focus))
            })
            .flatten();
        // The caret stays in view: when the field takes the focus, when it moves or the text
        // changes, and when the window gets another size (an on-screen keyboard came up).
        if let Some(focus) = reveal {
            window.reveal_rect(
                layout
                    .caret_rect(focus, CaretAffinity::Downstream)
                    .translated(bounds.origin)
                    .dilated(8.0),
            );
        }
        // The objects that take presses: a hitbox over each one's box, the pointing hand.
        self.object_hitboxes.clear();
        for b in layout.inline_boxes() {
            let Some((object, range)) = self.objects.iter().find(|(_, r)| r.start == b.start)
            else {
                continue;
            };
            if object.on_click.is_none() && object.on_long_press.is_none() {
                continue;
            }
            let r = b.bounds.translated(bounds.origin);
            let hitbox = window.insert_hitbox(r, HitboxBehavior::Normal, false, true);
            window.set_cursor_style(hitbox, CursorStyle::PointingHand);
            self.object_hitboxes.push(ObjectHitbox {
                hitbox,
                range: *range,
                bounds: r,
                on_click: object.on_click.clone(),
                on_long_press: object.on_long_press.clone(),
            });
        }
        self.layout = Some(layout);
    }

    fn paint(&mut self, bounds: Rect, window: &mut Window, cx: &mut App) {
        let Some(layout) = self.layout.clone() else {
            return;
        };
        let Some(input) = cx.read_entity::<TextInput>(self.id) else {
            return;
        };
        let focused = input.focus.is_focused(window);
        let range = TextRange::new(
            input.to_shown(input.selection.range().start),
            input.to_shown(input.selection.range().end),
        );
        let marked = input
            .marked
            .map(|m| TextRange::new(input.to_shown(m.start), input.to_shown(m.end)));
        let empty = input.text.is_empty();
        let caret = (focused && input.caret_visible)
            .then(|| input.caret_box())
            .flatten();
        let options = input.options.clone();
        let read_only = input.options.read_only;
        let focus = input.focus;
        let selection = input.selection;
        let password = input.is_password();
        let value = if password {
            dots_of(&input.text)
        } else {
            input.text.clone()
        };
        if !empty {
            window.paint_text_backgrounds(&layout, bounds.origin, &self.paint);
        }
        if focused && !range.is_empty() && !empty {
            for r in layout.selection_rects(range) {
                window.paint_quad(
                    r.translated(bounds.origin),
                    Some(Background::solid(options.selection_color)),
                    Edges::default(),
                    TRANSPARENT,
                    Corners::all(2.0),
                );
            }
        }
        if empty {
            // The placeholder, faded, in the same layout position.
            let mut run = self.base_run.clone();
            run.length = self.placeholder.len();
            let placeholder = cx.text_system().borrow_mut().layout(
                &self.placeholder,
                &[run],
                &paragraph(
                    WhiteSpace::Normal,
                    self.line_height,
                    self.align,
                    Some(bounds.width()),
                ),
            );
            let style = TextPaintStyle {
                color: self.text_color.faded_by(0.45),
                ..Default::default()
            };
            window.paint_text(&placeholder, bounds.origin, &[style], cx);
        } else {
            window.paint_text_glyphs(&layout, bounds.origin, &self.paint, cx);
            // Inline objects after the glyphs.
            for b in layout.inline_boxes() {
                let Some((object, r)) = self.objects.iter().find(|(_, r)| r.start == b.start)
                else {
                    continue;
                };
                let Some(painter) = object.paint.clone() else {
                    continue;
                };
                let line = layout.lines()[b.line];
                let mut p = crate::text::InlineObjectPaint {
                    bounds: b.bounds.translated(bounds.origin),
                    baseline: bounds.top() + line.baseline,
                    range: *r,
                    ..Default::default()
                };
                if let Some(s) = self.paint.get(b.style_index as usize) {
                    p.color = s.color;
                    p.font_size = self.piece_sizes[b.style_index as usize];
                }
                painter(&p, window, cx);
            }
            if let Some(m) = marked {
                for r in layout.selection_rects(m) {
                    window.paint_quad(
                        Rect::from_xywh(r.left(), r.bottom() - 2.0, r.width(), 1.0)
                            .translated(bounds.origin),
                        Some(Background::solid(self.text_color)),
                        Edges::default(),
                        TRANSPARENT,
                        Corners::default(),
                    );
                }
            }
        }
        if let Some(c) = caret {
            let block = options.caret_shape == CaretShape::Block;
            let color = if block {
                options.caret_color.faded_by(0.45)
            } else {
                options.caret_color
            };
            window.paint_quad(
                c,
                Some(Background::solid(color)),
                Edges::default(),
                TRANSPARENT,
                if block {
                    Corners::all(1.0)
                } else {
                    Corners::default()
                },
            );
        }
        if focused && !read_only {
            window.handle_input(&focus, Rc::new(RefCell::new(Handler(self.id))));
        }
        self.register_object_listeners(window);
        // The text input's node (its div's): the text, the selection, the label and placeholder,
        // and the field's box drawn around it as its bounds.
        if let Some(n) = window.current_accessibility_node() {
            let field = window.accessibility_box_around();
            let node = window.accessibility_node_mut(n).expect("current");
            if node.role == Role::TextInput {
                if let Some(f) = field {
                    node.bounds = f;
                }
                let st = &mut node.states;
                st.focusable = true;
                st.editable = !options.read_only;
                st.multiline = self.multiline;
                st.password = password;
                node.value = value;
                if !options.label.is_empty() {
                    node.name = options.label.clone();
                    node.description = options.placeholder.clone();
                } else {
                    node.name = options.placeholder.clone();
                }
                node.name_from_content = false;
                node.selection = selection;
                node.text_layout = Some(layout.clone());
                node.text_styles = self.paint.clone();
                node.text_origin = bounds.origin;
                node.actions |= AccessibilityAction::Click.bit()
                    | AccessibilityAction::Focus.bit()
                    | AccessibilityAction::SetValue.bit()
                    | AccessibilityAction::SetSelection.bit()
                    | AccessibilityAction::ReplaceText.bit();
                let id = self.id;
                node.handler = Some(Rc::new(move |r, w, cx| {
                    cx.update_entity::<TextInput, _>(id, |t, cx| {
                        t.perform_accessibility_action(r, w, cx)
                    })
                    .unwrap_or(false)
                }));
            }
        }
    }
}

/// The window's input handler of a focused TextInput (the input method's way in).
struct Handler(EntityId);

impl InputHandler for Handler {
    fn text_for_range(&mut self, r: TextRange, cx: &mut App) -> String {
        let Some(t) = cx.read_entity::<TextInput>(self.0) else {
            return String::new();
        };
        let a = t.clamp(r.start);
        let b = t.clamp(r.end).max(a);
        t.text[a..b].to_string()
    }
    fn text_length(&mut self, cx: &mut App) -> usize {
        cx.read_entity::<TextInput>(self.0)
            .map_or(0, |t| t.text.len())
    }
    fn selection(&mut self, cx: &mut App) -> Option<Selection> {
        cx.read_entity::<TextInput>(self.0).map(|t| t.selection)
    }
    fn marked_range(&mut self, cx: &mut App) -> Option<TextRange> {
        cx.read_entity::<TextInput>(self.0).and_then(|t| t.marked)
    }
    fn replace_text(&mut self, range: Option<TextRange>, text: &str, _: &mut Window, cx: &mut App) {
        cx.update_entity::<TextInput, _>(self.0, |t, cx| t.commit_text(range, text, cx));
    }
    fn replace_and_mark_text(
        &mut self,
        range: Option<TextRange>,
        text: &str,
        selected: Option<TextRange>,
        _: &mut Window,
        cx: &mut App,
    ) {
        cx.update_entity::<TextInput, _>(self.0, |t, cx| {
            t.set_marked_text(range, text, selected, cx)
        });
    }
    fn unmark_text(&mut self, _: &mut Window, cx: &mut App) {
        cx.update_entity::<TextInput, _>(self.0, |t, cx| t.unmark(cx));
    }
    fn set_selection(&mut self, s: Selection, _: &mut Window, cx: &mut App) {
        cx.update_entity::<TextInput, _>(self.0, |t, cx| t.set_selection(s.anchor, s.focus, cx));
    }
    fn bounds_for_range(&mut self, r: TextRange, cx: &mut App) -> Option<Rect> {
        cx.read_entity::<TextInput>(self.0)?.bounds_for_range(r)
    }
    fn offset_for_point(&mut self, p: Point, cx: &mut App) -> Option<usize> {
        cx.read_entity::<TextInput>(self.0)?.offset_for_point(p)
    }
    fn input_bounds(&mut self, cx: &mut App) -> Option<Rect> {
        cx.read_entity::<TextInput>(self.0)?.bounds()
    }
    fn purpose(&mut self, cx: &mut App) -> InputPurpose {
        cx.read_entity::<TextInput>(self.0)
            .map_or(InputPurpose::Text, |t| t.purpose())
    }
}
