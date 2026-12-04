//! Text elements (`ui/text.h`, docs/ATRAMENT.md "Text"): a paragraph in the text style inherited
//! from the elements around it (`div().text_size(18.0).text_color(c).child("Cześć")`), optionally
//! with spans that restyle parts of it (bold, a link's colour, a highlight). Wraps at the width
//! the layout gives it unless the style says `whitespace_nowrap()`.
//!
//! A string converts to a text element by itself: `.child("Zażółć gęślą jaźń")`.
//!
//! Links: `.link(range, on_click)` makes a range of the text clickable — the pointing hand over
//! it, underlined while hovered, a click runs `on_click` and goes no further, and a screen reader
//! finds a link node named by the range's text.
//!
//! Inline objects: `.inline_object(range, size, painter)` lays a range of the text out as one box
//! of `size` instead of its glyphs; `painter` draws it in paint with its bounds.
//!
//! Offsets are UTF-8 bytes of the element's text (docs/RUST.md R5).

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use atrament_base::{Color, Point, Rect, Size, TextRange, hash_combine, hash_float};
use atrament_layout::{AvailableSpace, LayoutStyle, NodeId};
use atrament_text::{
    FaceId, FontRun, InlineBox, ParagraphStyle, TextAlign, TextLayout, TextSystem,
};

use crate::accessibility::{AccessibilityAction, Role};
use crate::app::App;
use crate::element::{AnyElement, Element, ElementId, IntoElement};
use crate::events::{
    ClickEvent, DispatchPhase, MouseButton, MouseDownEvent, PlatformInput, PointerKind,
};
use crate::platform::CursorStyle;
use crate::style::{TextPaintStyle, TextStyle, TextStyleRefinement, UnderlineStyle, WhiteSpace};
use crate::window::{HitboxBehavior, HitboxId, Window};

/// The size of an inline object: logical px, or ems of the font size of the text there.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct InlineObjectSize {
    pub width: f32,
    pub ascent: f32,
    pub descent: f32,
    pub em: bool,
}

/// What an inline object's painter is told.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct InlineObjectPaint {
    /// Window coordinates (logical px).
    pub bounds: Rect,
    /// The line's baseline, window y.
    pub baseline: f32,
    pub range: TextRange,
    pub color: Color,
    pub font_size: f32,
}

pub type InlineObjectPainter = Rc<dyn Fn(&InlineObjectPaint, &mut Window, &mut App)>;

/// An inline object's click (any button: `up.button`), with its box in window px.
pub type InlineObjectClick = Rc<dyn Fn(&ClickEvent, Rect, &mut Window, &mut App)>;
/// A finger held on an inline object, with its box in window px.
pub type InlineObjectLongPress = Rc<dyn Fn(Point, Rect, &mut Window, &mut App)>;

#[derive(Clone, Default)]
pub struct InlineObject {
    pub size: InlineObjectSize,
    /// None: the room is reserved, nothing is drawn.
    pub paint: Option<InlineObjectPainter>,
    /// In a TextInput's text (its styler's spans): the object takes the presses on its box — a
    /// click and a finger held on it (also in the focused field, where a long press is otherwise
    /// the platform's selection) — and the field's caret and selection stay where they are. A
    /// Text's objects take none (its links do).
    pub on_click: Option<InlineObjectClick>,
    pub on_long_press: Option<InlineObjectLongPress>,
}

#[derive(Clone)]
pub struct TextSpan {
    pub range: TextRange,
    pub style: TextStyleRefinement,
    pub object: Option<InlineObject>,
}

pub type LinkClickListener = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
pub type LinkMenuListener = Rc<dyn Fn(Point, &mut Window, &mut App)>;
pub type LinkHoverListener = Rc<dyn Fn(bool, Point, &mut Window, &mut App)>;

#[derive(Clone)]
pub struct TextLink {
    pub range: TextRange,
    pub on_click: LinkClickListener,
    pub on_menu: Option<LinkMenuListener>,
    pub on_hover: Option<LinkHoverListener>,
}

/// The paragraph a Text laid out, shared with code outside the frame: where a click on the
/// element's row falls in its text, the caret an editor places from ↑/↓.
#[derive(Clone, Debug, Default)]
pub struct TextLayoutHandle(Rc<RefCell<TextLayoutState>>);

#[derive(Clone, Debug, Default)]
pub struct TextLayoutState {
    pub layout: Option<Arc<TextLayout>>,
    /// Window logical px.
    pub bounds: Rect,
    pub frame: u64,
}

impl TextLayoutHandle {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn layout(&self) -> Option<Arc<TextLayout>> {
        self.0.borrow().layout.clone()
    }
    pub fn bounds(&self) -> Rect {
        self.0.borrow().bounds
    }
    pub fn frame(&self) -> u64 {
        self.0.borrow().frame
    }
    /// The text offset nearest to a window point (none before the element was laid out).
    pub fn offset_at(&self, p: Point) -> Option<usize> {
        let s = self.0.borrow();
        Some(s.layout.as_ref()?.offset_at(p - s.bounds.origin).0)
    }
}

/// Resolves a text style to a face of the app's fonts (`NO_FACE` when its family is unknown).
pub fn resolve_face(text: &TextSystem, style: &TextStyle) -> FaceId {
    text.fonts()
        .match_family(&style.font_family, style.font_weight, style.font_style)
}

#[derive(Default)]
struct LinkState {
    hovered: Option<usize>,
    told: Option<usize>,
    pressed: Option<usize>,
    down: MouseDownEvent,
}

/// The paragraph's parameters a measure lays it out with.
#[derive(Clone)]
struct Paragraph {
    text: Rc<str>,
    runs: Rc<[FontRun]>,
    runs_key: u64,
    line_height: f32,
    align: TextAlign,
    white_space: WhiteSpace,
    max_lines: usize,
}

impl Paragraph {
    /// Not wrapping and clamped: its lines are cut at its box with "…".
    fn cuts_at_its_box(&self) -> bool {
        self.white_space == WhiteSpace::NoWrap && self.max_lines > 0
    }
    fn layout_at(
        &self,
        text: &mut TextSystem,
        wrap: Option<f32>,
        box_width: Option<f32>,
    ) -> Arc<TextLayout> {
        let mut style = ParagraphStyle {
            wrap_width: if self.white_space == WhiteSpace::NoWrap {
                None
            } else {
                wrap
            },
            line_height: self.line_height,
            max_lines: self.max_lines,
            align: self.align,
            ..Default::default()
        };
        if self.align != TextAlign::Left || self.cuts_at_its_box() {
            style.align_width = box_width;
        }
        if self.cuts_at_its_box() {
            style.ellipsis_width = box_width;
        }
        text.layout_with_key(&self.text, &self.runs, &style, self.runs_key)
    }
}

pub struct Text {
    text: Rc<str>,
    spans: Vec<TextSpan>,
    links: Vec<TextLink>,
    id: Option<ElementId>,
    own_max_lines: usize,
    layout_handle: Option<TextLayoutHandle>,
    // Built in request_layout.
    paragraph: Option<Paragraph>,
    paint: Vec<TextPaintStyle>,
    pieces: Vec<TextRange>,
    piece_sizes: Vec<f32>,
    objects: Vec<(InlineObject, TextRange)>,
    measured: Rc<RefCell<Option<Arc<TextLayout>>>>,
    layout: Option<Arc<TextLayout>>,
    link_hitboxes: Vec<(HitboxId, usize)>,
    link_state: Option<Rc<RefCell<LinkState>>>,
}

impl std::fmt::Debug for Text {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Text").field("text", &self.text).finish()
    }
}

/// A paragraph of `text` in the inherited text style.
pub fn text(text: impl Into<String>) -> Text {
    let s: String = text.into();
    Text {
        text: Rc::from(s),
        spans: Vec::new(),
        links: Vec::new(),
        id: None,
        own_max_lines: 0,
        layout_handle: None,
        paragraph: None,
        paint: Vec::new(),
        pieces: Vec::new(),
        piece_sizes: Vec::new(),
        objects: Vec::new(),
        measured: Rc::new(RefCell::new(None)),
        layout: None,
        link_hitboxes: Vec::new(),
        link_state: None,
    }
}

impl IntoElement for &str {
    fn into_any(self) -> AnyElement {
        AnyElement::new(text(self))
    }
}

impl IntoElement for String {
    fn into_any(self) -> AnyElement {
        AnyElement::new(text(self))
    }
}

impl Text {
    /// Spans apply in order over the inherited style.
    pub fn spans(mut self, spans: impl IntoIterator<Item = TextSpan>) -> Self {
        self.spans.extend(spans);
        self
    }
    pub fn span(mut self, range: impl Into<TextRange>, style: TextStyleRefinement) -> Self {
        self.spans.push(TextSpan {
            range: range.into(),
            style,
            object: None,
        });
        self
    }
    pub fn link(
        mut self,
        range: impl Into<TextRange>,
        on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.links.push(TextLink {
            range: range.into(),
            on_click: Rc::new(on_click),
            on_menu: None,
            on_hover: None,
        });
        self
    }
    /// A link with its own menu (a right-click or a finger held on it) and hover cue.
    pub fn link_with(mut self, link: TextLink) -> Self {
        self.links.push(link);
        self
    }
    /// Shares the layout of every frame with a handle.
    pub fn track_layout(mut self, handle: &TextLayoutHandle) -> Self {
        self.layout_handle = Some(handle.clone());
        self
    }
    /// An inline object over `range` (a span with only an object).
    pub fn inline_object(
        mut self,
        range: impl Into<TextRange>,
        size: InlineObjectSize,
        painter: Option<InlineObjectPainter>,
    ) -> Self {
        self.spans.push(TextSpan {
            range: range.into(),
            style: TextStyleRefinement::default(),
            object: Some(InlineObject {
                size,
                paint: painter,
                ..Default::default()
            }),
        });
        self
    }
    /// At most `lines` lines (0: the `line_clamp` of the elements around, if any).
    pub fn max_lines(mut self, lines: usize) -> Self {
        self.own_max_lines = lines;
        self
    }
    pub fn id(mut self, id: impl Into<ElementId>) -> Self {
        self.id = Some(id.into());
        self
    }
    pub fn text(&self) -> &str {
        &self.text
    }
    /// The paragraph as laid out for this frame (after prepaint).
    pub fn layout(&self) -> Option<&Arc<TextLayout>> {
        self.layout.as_ref()
    }

    fn build_runs(&mut self, window: &Window, cx: &App) -> Paragraph {
        let base = window.text_style().clone();
        let system = cx.text_system().borrow();
        let len = self.text.len();
        let mut runs: Vec<FontRun> = Vec::new();
        let run = |runs: &mut Vec<FontRun>,
                   length: usize,
                   s: &TextStyle,
                   index: u32,
                   object: Option<&InlineObject>| {
            let face = resolve_face(&system, s);
            let mut r = FontRun {
                length,
                face,
                font_size: s.font_size,
                style_index: index,
                features: s.font_features.clone(),
                baseline_shift: s.baseline_shift,
                ..Default::default()
            };
            if let Some(o) = object {
                let unit = if o.size.em { s.font_size } else { 1.0 };
                r.inline_box = Some(InlineBox {
                    width: o.size.width * unit,
                    ascent: o.size.ascent * unit,
                    descent: o.size.descent * unit,
                });
            }
            runs.push(r);
        };
        if self.spans.is_empty() && self.links.is_empty() {
            self.paint.push(base.paint_style());
            self.pieces.push(TextRange::new(0, len));
            self.piece_sizes.push(base.font_size);
            run(&mut runs, len, &base, 0, None);
        } else {
            let clamp = |r: TextRange| TextRange::new(r.start.min(len), r.end.min(len));
            // The inline objects, in text order, without overlaps (the first given wins).
            for s in &self.spans {
                let r = clamp(s.range);
                let Some(o) = &s.object else {
                    continue;
                };
                if r.is_empty() {
                    continue;
                }
                if !self
                    .objects
                    .iter()
                    .any(|(_, x)| x.start < r.end && r.start < x.end)
                {
                    self.objects.push((o.clone(), r));
                }
            }
            self.objects.sort_by_key(|(_, r)| r.start);
            // Cut the text at every span and link boundary.
            let mut cuts = vec![0, len];
            for s in &self.spans {
                let r = clamp(s.range);
                cuts.extend([r.start, r.end]);
            }
            for l in &self.links {
                let r = clamp(l.range);
                cuts.extend([r.start, r.end]);
            }
            cuts.sort_unstable();
            cuts.dedup();
            // Never inside a character, nor inside an object.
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
                let object =
                    if next_object < self.objects.len() && self.objects[next_object].1.start == a {
                        next_object += 1;
                        Some(&self.objects[next_object - 1].0)
                    } else {
                        None
                    };
                let index = self.paint.len() as u32;
                self.paint.push(style.paint_style());
                self.pieces.push(TextRange::new(a, b));
                self.piece_sizes.push(style.font_size);
                run(&mut runs, b - a, &style, index, object);
            }
        }
        let runs_key = TextSystem::runs_key(&self.text, &runs);
        Paragraph {
            text: self.text.clone(),
            runs: runs.into(),
            runs_key,
            line_height: base.resolved_line_height(),
            align: base.align,
            white_space: base.white_space,
            max_lines: if self.own_max_lines > 0 {
                self.own_max_lines
            } else {
                base.max_lines
            },
        }
    }

    /// The link under the pointer in the last frame (tests).
    pub fn hovered_link(&self) -> Option<usize> {
        self.link_state.as_ref().and_then(|s| s.borrow().hovered)
    }
}

impl Element for Text {
    fn request_layout(&mut self, window: &mut Window, cx: &mut App) -> NodeId {
        self.paint.clear();
        self.pieces.clear();
        self.piece_sizes.clear();
        self.objects.clear();
        let p = self.build_runs(window, cx);
        // What the measure's layout depends on besides the width it is given.
        let generation = cx.text_system().borrow().fonts().generation();
        let mut key = hash_combine(p.runs_key, generation);
        key = hash_float(p.line_height, key);
        key = hash_combine(
            key,
            ((p.max_lines as u64) << 16) | ((p.align as u64) << 8) | p.white_space as u64,
        );
        let system = cx.text_system().clone();
        let measured = self.measured.clone();
        let para = p.clone();
        self.paragraph = Some(p);
        window.request_measured_layout_keyed(
            &LayoutStyle::default(),
            Box::new(move |known_width, known_height, available_width, _| {
                let wrap = known_width.or(match available_width {
                    AvailableSpace::Definite(w) => Some(w.max(0.0)),
                    AvailableSpace::MinContent => Some(0.0),
                    AvailableSpace::MaxContent => None,
                });
                let layout = para.layout_at(&mut system.borrow_mut(), wrap, None);
                let mut size = layout.size();
                *measured.borrow_mut() = Some(layout);
                if let Some(w) = known_width {
                    size.width = w;
                }
                if let Some(h) = known_height {
                    size.height = h;
                }
                size
            }),
            key,
        )
    }

    fn prepaint(&mut self, bounds: Rect, window: &mut Window, cx: &mut App) {
        let Some(p) = &self.paragraph else {
            return;
        };
        let width = bounds.width();
        // The layout's last measure may have been at another width (min-content while sizing),
        // and aligned lines go in the element's own box.
        let measured = self.measured.borrow().clone();
        let differs = |other: f32| (other - width).abs() > 0.01;
        let again = match &measured {
            None => true,
            Some(l) => {
                if p.white_space != WhiteSpace::NoWrap {
                    l.wrap_width().is_none_or(differs)
                } else {
                    (p.align != TextAlign::Left || p.cuts_at_its_box()) && differs(l.box_width())
                }
            }
        };
        let layout = if again {
            let wraps = p.white_space != WhiteSpace::NoWrap;
            p.layout_at(
                &mut cx.text_system().borrow_mut(),
                if wraps { Some(width) } else { None },
                Some(width),
            )
        } else {
            measured.expect("checked")
        };
        if let Some(h) = &self.layout_handle {
            *h.0.borrow_mut() = TextLayoutState {
                layout: Some(layout.clone()),
                bounds,
                frame: window.frame_count(),
            };
        }
        // The links' hit regions over their text (the pointing hand), the hovered one underlined.
        if !self.links.is_empty() {
            let state = window.element_state::<LinkState>();
            for (k, link) in self.links.iter().enumerate() {
                for r in layout.selection_rects(link.range) {
                    let hitbox = window.insert_hitbox(
                        r.translated(bounds.origin),
                        HitboxBehavior::Normal,
                        false,
                        true,
                    );
                    window.set_cursor_style(hitbox, CursorStyle::PointingHand);
                    self.link_hitboxes.push((hitbox, k));
                }
            }
            if let Some(h) = state.borrow().hovered
                && let Some(link) = self.links.get(h)
            {
                for (i, piece) in self.pieces.iter().enumerate() {
                    if piece.start >= link.range.start
                        && piece.end <= link.range.end
                        && self.paint[i].underline.is_none()
                    {
                        self.paint[i].underline = Some(UnderlineStyle::default());
                    }
                }
            }
            self.link_state = Some(state);
        }
        self.layout = Some(layout);
    }

    fn paint(&mut self, bounds: Rect, window: &mut Window, cx: &mut App) {
        if window.accessibility_enabled() {
            // The whole text for a screen reader; the layout's offsets only when it shows all.
            let whole = self
                .layout
                .as_ref()
                .filter(|l| l.len() == self.text.len())
                .cloned();
            window.add_accessibility_text(&self.text, bounds, whole, &self.paint);
        }
        let Some(layout) = self.layout.clone() else {
            return;
        };
        window.paint_text(&layout, bounds.origin, &self.paint, cx);
        // Inline objects, after the text: over the background shapes.
        if !self.objects.is_empty() {
            let mask = window.content_mask();
            let lines = layout.lines();
            let mut k = 0;
            for b in layout.inline_boxes() {
                while k < self.objects.len() && self.objects[k].1.start < b.start {
                    k += 1;
                }
                if k >= self.objects.len() {
                    break;
                }
                let (object, range) = &self.objects[k];
                let Some(painter) = object.paint.clone() else {
                    continue;
                };
                if range.start != b.start {
                    continue;
                }
                let line = lines[b.line];
                let mut p = InlineObjectPaint {
                    bounds: b.bounds.translated(bounds.origin),
                    baseline: bounds.top() + line.baseline,
                    range: *range,
                    ..Default::default()
                };
                if !p.bounds.intersects(&mask) && !p.bounds.is_empty() {
                    continue;
                }
                if let Some(s) = self.paint.get(b.style_index as usize) {
                    p.color = s.color;
                    p.font_size = self.piece_sizes[b.style_index as usize];
                }
                painter(&p, window, cx);
            }
        }
        let Some(state) = self.link_state.clone() else {
            return;
        };
        let links: Rc<[TextLink]> = std::mem::take(&mut self.links).into();
        if window.accessibility_enabled() {
            for (k, link) in links.iter().enumerate() {
                let mut boxed: Option<Rect> = None;
                for r in layout.selection_rects(link.range) {
                    let at = r.translated(bounds.origin);
                    boxed = Some(boxed.map_or(at, |b| b.united(&at)));
                }
                let Some(n) = window.begin_accessibility_node(
                    Role::Link,
                    boxed.unwrap_or_default(),
                    hash_combine(0x6c69_6e6b, k as u64) | 1,
                ) else {
                    continue;
                };
                let from = link.range.start.min(self.text.len());
                let to = link.range.end.clamp(from, self.text.len());
                let on_click = link.on_click.clone();
                let node = window.accessibility_node_mut(n).expect("begun");
                node.name = self.text.get(from..to).unwrap_or_default().to_string();
                node.actions |= AccessibilityAction::Click.bit();
                node.handler = Some(Rc::new(move |r, w, cx| {
                    if r.action != AccessibilityAction::Click {
                        return false;
                    }
                    let click = ClickEvent {
                        from_accessibility: true,
                        ..Default::default()
                    };
                    on_click(&click, w, cx);
                    true
                }));
                window.end_accessibility_node();
            }
        }
        // A finger held on a link with a menu: its menu, before the long press of the elements
        // around it; the mouse's hover, press and release.
        for &(hitbox, k) in &self.link_hitboxes {
            if let Some(menu) = links[k].on_menu.clone() {
                window.on_long_press(hitbox, menu);
            }
        }
        let hitboxes = self.link_hitboxes.clone();
        window.on_mouse_event(move |input, phase, w, cx| {
            let under = hitboxes
                .iter()
                .find(|(h, _)| w.is_hovered(*h))
                .map(|&(_, k)| k);
            let tell = |link: Option<usize>, on: bool, at: Point, w: &mut Window, cx: &mut App| {
                if let Some(l) = link.and_then(|k| links.get(k))
                    && let Some(h) = &l.on_hover
                {
                    h(on, at, w, cx);
                }
            };
            if phase == DispatchPhase::Capture {
                if matches!(input, PlatformInput::KeyDown(_) | PlatformInput::KeyUp(_)) {
                    return;
                }
                let (hovered, told) = {
                    let s = state.borrow();
                    (s.hovered, s.told)
                };
                if under != hovered {
                    state.borrow_mut().hovered = under;
                    w.refresh();
                }
                let from_finger = match input {
                    PlatformInput::MouseMove(m) => m.pointer != PointerKind::Mouse,
                    PlatformInput::MouseDown(d) => d.pointer != PointerKind::Mouse,
                    PlatformInput::MouseUp(u) => u.pointer != PointerKind::Mouse,
                    _ => false,
                };
                if under != told && !from_finger {
                    state.borrow_mut().told = under;
                    tell(under, true, input.position(), w, cx);
                    tell(told, false, input.position(), w, cx);
                }
                return;
            }
            match input {
                PlatformInput::MouseDown(down) => {
                    {
                        let mut s = state.borrow_mut();
                        s.pressed = if down.button == MouseButton::Left {
                            under
                        } else {
                            None
                        };
                        if under.is_some() {
                            s.down = down.clone();
                        }
                    }
                    if down.button == MouseButton::Right
                        && let Some(menu) = under.and_then(|k| links[k].on_menu.clone())
                    {
                        menu(down.position, w, cx);
                        w.stop_propagation();
                    }
                }
                PlatformInput::MouseUp(up) => {
                    let (pressed, down) = {
                        let mut s = state.borrow_mut();
                        (s.pressed.take(), s.down.clone())
                    };
                    if up.button != MouseButton::Left || pressed.is_none() || pressed != under {
                        return;
                    }
                    let click = ClickEvent {
                        down,
                        up: up.clone(),
                        ..Default::default()
                    };
                    (links[pressed.expect("checked")].on_click)(&click, w, cx);
                    w.stop_propagation(); // the link takes the click, not the row around it
                }
                _ => {}
            }
        });
    }

    fn id(&self) -> Option<ElementId> {
        self.id
    }
}

/// The measured size of a paragraph (tests and elements that lay text out themselves).
pub fn measure_text(cx: &App, s: &str, style: &TextStyle, wrap: Option<f32>) -> Size {
    let mut system = cx.text_system().borrow_mut();
    let face = resolve_face(&system, style);
    let runs = [FontRun {
        length: s.len(),
        face,
        font_size: style.font_size,
        ..Default::default()
    }];
    system
        .layout(
            s,
            &runs,
            &ParagraphStyle {
                wrap_width: wrap,
                line_height: style.resolved_line_height(),
                ..Default::default()
            },
        )
        .size()
}

impl std::fmt::Debug for InlineObject {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("InlineObject")
            .field("size", &self.size)
            .finish()
    }
}

impl std::fmt::Debug for TextSpan {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TextSpan")
            .field("range", &self.range)
            .field("style", &self.style)
            .field("object", &self.object)
            .finish()
    }
}

impl std::fmt::Debug for TextLink {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TextLink")
            .field("range", &self.range)
            .finish()
    }
}
