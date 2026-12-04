//! `div()` (`ui/div.h`): the box every UI is built from (GPUI's Div) — a flex container with a
//! background, border, corners and shadows, children, and interactivity: hover / active / focus
//! styles, clicks, mouse, scroll wheel and key listeners, actions, focus tracking, scrolling
//! (overflow scroll, the offset kept as element state, scroll bars with draggable thumbs), drag
//! and drop, a cursor.
//!
//! ```ignore
//! div().id("save").px(12.0).py(6.0).rounded(8.0).bg(theme.accent).cursor_pointer()
//!      .hover(|s| s.background = Some(Background::solid(theme.accent_hover)))
//!      .on_click(cx.listener(|editor: &mut Editor, _: &ClickEvent, _, cx| editor.save(cx)))
//!      .child("Zapisz")
//! ```
//!
//! Accessibility: a div makes a node of the semantic tree when it has a role — its own
//! (`role(Role::Heading)`), or one it has by default: a button when it has an id and a click
//! listener, a checkbox with `checked()`, a scroll view when it scrolls, a group when it tracks
//! focus or has a label. Text inside names a button (as on the web); `aria_label(…)` names it
//! instead. `disabled()` also keeps its click listeners from running.

use std::cell::RefCell;
use std::rc::Rc;

use atrament_base::{Corners, Edges, Point, Rect, Size, TRANSPARENT, rgba};
use atrament_layout::{Display, NodeId, Overflow};
use atrament_scene::Background;

use crate::accessibility::{
    AccessibilityAction, AccessibilityActionRequest, AccessibilityRange, Live, Role,
};
use crate::app::{App, FocusHandle};
use crate::element::{AnyElement, Element, ElementId, IntoElement};
use crate::events::{
    ClickEvent, DispatchPhase, KeyDownEvent, KeyUpEvent, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, PinchEvent, PlatformInput, PointerKind, ScrollWheelEvent,
};
use crate::platform::{DragData, DragOffer, DropAction, DropActions};
use crate::style::{Style, Styled};
use crate::window::{
    DragEndedListener, DragOverListener, DropListener, HitboxBehavior, HitboxId, Window,
};

/// Kept per scrolling element; a [`ScrollHandle`] shares it with code outside the element.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ScrollState {
    /// ≥ 0: how far the content is scrolled.
    pub offset: Point,
    /// The element's padding box.
    pub viewport: Size,
    /// Its content.
    pub content: Size,
}

impl ScrollState {
    pub fn max_offset(&self) -> Point {
        Point {
            x: (self.content.width - self.viewport.width).max(0.0),
            y: (self.content.height - self.viewport.height).max(0.0),
        }
    }
    /// Clamps; whether the offset changed.
    pub fn scroll_by(&mut self, delta: Point) -> bool {
        let old = self.offset;
        let m = self.max_offset();
        self.offset.x = (self.offset.x + delta.x).clamp(0.0, m.x);
        self.offset.y = (self.offset.y + delta.y).clamp(0.0, m.y);
        old != self.offset
    }
}

/// A scroll position shared between an element and code outside it.
#[derive(Clone, Debug, Default)]
pub struct ScrollHandle(Rc<RefCell<ScrollState>>);

impl ScrollHandle {
    pub fn new() -> ScrollHandle {
        ScrollHandle::default()
    }
    pub fn offset(&self) -> Point {
        self.0.borrow().offset
    }
    pub fn set_offset(&self, p: Point) {
        let mut s = self.0.borrow_mut();
        s.offset = p;
        s.scroll_by(Point::default());
    }
    pub fn state(&self) -> ScrollState {
        *self.0.borrow()
    }
    /// Scrolls the least distance that brings `rect` (content coordinates) into view.
    pub fn scroll_to_reveal(&self, rect: Rect) {
        let mut s = self.0.borrow_mut();
        let mut o = s.offset;
        if rect.top() < o.y {
            o.y = rect.top();
        } else if rect.bottom() > o.y + s.viewport.height {
            o.y = rect.bottom() - s.viewport.height;
        }
        if rect.left() < o.x {
            o.x = rect.left();
        } else if rect.right() > o.x + s.viewport.width {
            o.x = rect.right() - s.viewport.width;
        }
        s.offset = o;
        s.scroll_by(Point::default());
    }
    pub fn shared(&self) -> Rc<RefCell<ScrollState>> {
        self.0.clone()
    }
}

pub type ClickListener = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
pub type MouseDownListener = Rc<dyn Fn(&MouseDownEvent, &mut Window, &mut App)>;
pub type MouseUpListener = Rc<dyn Fn(&MouseUpEvent, &mut Window, &mut App)>;
pub type MouseMoveListener = Rc<dyn Fn(&MouseMoveEvent, &mut Window, &mut App)>;
pub type ScrollListener = Rc<dyn Fn(&ScrollWheelEvent, &mut Window, &mut App)>;
pub type PinchListener = Rc<dyn Fn(&PinchEvent, &mut Window, &mut App)>;
pub type KeyDownListener = Rc<dyn Fn(&KeyDownEvent, &mut Window, &mut App)>;
pub type KeyUpListener = Rc<dyn Fn(&KeyUpEvent, &mut Window, &mut App)>;
pub type HoverListener = Rc<dyn Fn(bool, &mut Window, &mut App)>;
pub type AccessibilityListener = Rc<dyn Fn(&AccessibilityActionRequest, &mut Window, &mut App)>;
pub type StyleRefinement = Box<dyn Fn(&mut Style)>;

/// Kept across frames for an interactive element.
#[derive(Clone, Debug, Default)]
struct InteractState {
    pressed: bool,
    down: MouseDownEvent,
    hovered: bool,
}

/// A scroll bar's thumb: where it is painted, and the content px scrolled per px it moves.
#[derive(Clone, Copy, Debug, Default)]
struct Thumb {
    rect: Rect,
    offset_per_px: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ThumbOutcome {
    NotTaken,
    Taken,
    Scrolled,
}

/// A scroll view's thumbs and their drag with the mouse, kept across frames.
#[derive(Clone, Copy, Debug)]
struct ThumbDrag {
    thumbs: [Option<Thumb>; 2],
    axis: Option<usize>,
    start_pointer: f32,
    start_offset: f32,
    offset_per_px: f32,
}

impl Default for ThumbDrag {
    fn default() -> Self {
        ThumbDrag {
            thumbs: [None, None],
            axis: None,
            start_pointer: 0.0,
            start_offset: 0.0,
            offset_per_px: 0.0,
        }
    }
}

fn coord(p: Point, axis: usize) -> f32 {
    if axis == 0 { p.x } else { p.y }
}

fn point_along(axis: usize, v: f32) -> Point {
    if axis == 0 {
        Point { x: v, y: 0.0 }
    } else {
        Point { x: 0.0, y: v }
    }
}

impl ThumbDrag {
    fn press(&mut self, p: Point, st: &ScrollState) -> bool {
        for a in 0..2 {
            if let Some(t) = self.thumbs[a]
                && t.rect.contains(p)
            {
                self.axis = Some(a);
                self.start_pointer = coord(p, a);
                self.start_offset = coord(st.offset, a);
                self.offset_per_px = t.offset_per_px;
                return true;
            }
        }
        false
    }
    fn move_to(&self, p: Point, st: &mut ScrollState) -> bool {
        let Some(axis) = self.axis else {
            return false;
        };
        let target = self.start_offset + (coord(p, axis) - self.start_pointer) * self.offset_per_px;
        st.scroll_by(point_along(axis, target - coord(st.offset, axis)))
    }
    fn handle(&mut self, input: &PlatformInput, st: &mut ScrollState) -> ThumbOutcome {
        if let PlatformInput::MouseDown(down) = input {
            let mouse = down.button == MouseButton::Left && down.pointer == PointerKind::Mouse;
            return if mouse && self.press(down.position, st) {
                ThumbOutcome::Taken
            } else {
                ThumbOutcome::NotTaken
            };
        }
        if self.axis.is_none() {
            return ThumbOutcome::NotTaken;
        }
        match input {
            PlatformInput::MouseMove(m) => {
                if self.move_to(m.position, st) {
                    ThumbOutcome::Scrolled
                } else {
                    ThumbOutcome::Taken
                }
            }
            PlatformInput::MouseUp(_) => {
                self.axis = None;
                ThumbOutcome::Taken
            }
            _ => ThumbOutcome::NotTaken,
        }
    }
}

/// A thumb along one axis of a scroll view's padding box `inner`: 6 px thick, 2 px in from the
/// edges, as long as the view's share of the content (24 px at least, the track at most), placed
/// by the offset; none when the content fits.
fn thumb_on(axis: usize, inner: Rect, st: &ScrollState) -> Option<Thumb> {
    const THICKNESS: f32 = 6.0;
    const INSET: f32 = 2.0;
    let m = st.max_offset();
    let (view, content, bx, offset, max) = if axis == 0 {
        (
            st.viewport.width,
            st.content.width,
            inner.width(),
            st.offset.x,
            m.x,
        )
    } else {
        (
            st.viewport.height,
            st.content.height,
            inner.height(),
            st.offset.y,
            m.y,
        )
    };
    if content <= view + 0.5 {
        return None;
    }
    let track = bx - 2.0 * INSET;
    let length = track.min((track * view / content).max(24.0));
    let free = track - length;
    let at = INSET + free * offset / max;
    let per_px = if free > 0.0 { max / free } else { 0.0 };
    Some(if axis == 0 {
        Thumb {
            rect: Rect::from_xywh(
                inner.left() + at,
                inner.bottom() - THICKNESS - INSET,
                length,
                THICKNESS,
            ),
            offset_per_px: per_px,
        }
    } else {
        Thumb {
            rect: Rect::from_xywh(
                inner.right() - THICKNESS - INSET,
                inner.top() + at,
                THICKNESS,
                length,
            ),
            offset_per_px: per_px,
        }
    })
}

/// How long the pointer rests on an element before its tooltip shows.
pub const TOOLTIP_DELAY: std::time::Duration = std::time::Duration::from_millis(500);

/// A tooltip's state, kept across frames: shown where (none: hidden), its timer.
#[derive(Default)]
struct TooltipState {
    shown_at: Option<Point>,
    timer: Option<crate::app::Subscription>,
}

/// A mouse press on a draggable element: down where, and whether its drag began.
#[derive(Clone, Copy, Debug, Default)]
struct DragPress {
    down: bool,
    started: bool,
    at: Point,
}

struct Draggable {
    data: DragData,
    allowed: DropActions,
    ended: RefCell<Option<DragEndedListener>>,
}

/// What a div says to assistive technology.
#[derive(Default)]
struct AccessibilityProps {
    role: Option<Role>,
    hidden: bool,
    disabled: bool,
    level: i32,
    checked: Option<bool>,
    selected: Option<bool>,
    expanded: Option<bool>,
    range: Option<AccessibilityRange>,
    label: String,
    description: String,
    value: String,
    value_text: String,
    pane_title: String,
    live: Live,
    actions: Vec<(AccessibilityAction, AccessibilityListener)>,
}

impl AccessibilityProps {
    /// It says something of itself (a Group when nothing else gives it a role).
    fn describes(&self) -> bool {
        !self.label.is_empty()
            || !self.description.is_empty()
            || !self.value.is_empty()
            || !self.value_text.is_empty()
            || !self.pane_title.is_empty()
            || self.live != Live::Off
            || !self.actions.is_empty()
            || self.range.is_some()
    }
}

/// What the listeners registered at paint share (the C++'s `this` in the frame arena).
struct Handlers {
    click: Vec<ClickListener>,
    mouse_down: Vec<(MouseButton, MouseDownListener)>,
    mouse_up: Vec<(MouseButton, MouseUpListener)>,
    mouse_move: Vec<MouseMoveListener>,
    scroll: Vec<ScrollListener>,
    pinch: Vec<PinchListener>,
    hover: Vec<HoverListener>,
    key_down: Vec<KeyDownListener>,
    capture_key_down: Vec<KeyDownListener>,
    key_up: Vec<KeyUpListener>,
    access_actions: Vec<(AccessibilityAction, AccessibilityListener)>,
    focus: Option<FocusHandle>,
    disabled: bool,
    hover_style: bool,
    active_style: bool,
    state: Option<Rc<RefCell<InteractState>>>,
    scroll_state: Option<Rc<RefCell<ScrollState>>>,
    scroll_x: bool,
    scroll_y: bool,
}

impl Handlers {
    fn click(&self, click: &ClickEvent, w: &mut Window, cx: &mut App) {
        for l in &self.click {
            l(click, w, cx);
        }
    }

    fn perform_accessibility_action(
        &self,
        request: &AccessibilityActionRequest,
        w: &mut Window,
        cx: &mut App,
    ) -> bool {
        if let Some((_, f)) = self
            .access_actions
            .iter()
            .find(|(a, _)| *a == request.action)
        {
            f(request, w, cx);
            return true;
        }
        match request.action {
            AccessibilityAction::Click => {
                if self.click.is_empty() || self.disabled {
                    return false;
                }
                let click = ClickEvent {
                    from_accessibility: true,
                    ..Default::default()
                };
                self.click(&click, w, cx);
                true
            }
            AccessibilityAction::Focus => match self.focus {
                Some(f) => {
                    w.focus(&f);
                    true
                }
                None => false,
            },
            _ => false,
        }
    }
}

pub struct Div {
    style: Style,
    id: Option<ElementId>,
    children: Vec<AnyElement>,
    click: Vec<ClickListener>,
    mouse_down: Vec<(MouseButton, MouseDownListener)>,
    mouse_up: Vec<(MouseButton, MouseUpListener)>,
    mouse_move: Vec<MouseMoveListener>,
    scroll: Vec<ScrollListener>,
    pinch: Vec<PinchListener>,
    hover_listeners: Vec<HoverListener>,
    long_press: Vec<crate::window::LongPressListener>,
    drag_over: Option<DragOverListener>,
    drop: Option<DropListener>,
    draggable: Option<Rc<Draggable>>,
    claim_touch_drag: bool,
    key_down: Vec<KeyDownListener>,
    capture_key_down: Vec<KeyDownListener>,
    key_up: Vec<KeyUpListener>,
    actions: Vec<(String, crate::window::ActionListener)>,
    hover_style: Option<StyleRefinement>,
    active_style: Option<StyleRefinement>,
    focus_style: Option<StyleRefinement>,
    focus: Option<FocusHandle>,
    key_context: String,
    scroll_handle: Option<Rc<RefCell<ScrollState>>>,
    access: Option<Box<AccessibilityProps>>,
    block_mouse: bool,
    hide_scrollbar: bool,
    tooltip: Option<String>,
    tooltip_state: Option<Rc<RefCell<TooltipState>>>,
    // Set during the phases.
    layout: NodeId,
    hitbox: HitboxId,
    state: Option<Rc<RefCell<InteractState>>>,
    scroll_state: Option<Rc<RefCell<ScrollState>>>,
    thumb_drag: Option<Rc<RefCell<ThumbDrag>>>,
    handlers: Option<Rc<Handlers>>,
}

impl std::fmt::Debug for Div {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Div")
            .field("id", &self.id)
            .field("children", &self.children.len())
            .finish()
    }
}

/// A new container: a flex row of auto size.
pub fn div() -> Div {
    Div {
        style: Style::default(),
        id: None,
        children: Vec::new(),
        click: Vec::new(),
        mouse_down: Vec::new(),
        mouse_up: Vec::new(),
        mouse_move: Vec::new(),
        scroll: Vec::new(),
        pinch: Vec::new(),
        hover_listeners: Vec::new(),
        long_press: Vec::new(),
        drag_over: None,
        drop: None,
        draggable: None,
        claim_touch_drag: false,
        key_down: Vec::new(),
        capture_key_down: Vec::new(),
        key_up: Vec::new(),
        actions: Vec::new(),
        hover_style: None,
        active_style: None,
        focus_style: None,
        focus: None,
        key_context: String::new(),
        scroll_handle: None,
        access: None,
        block_mouse: false,
        hide_scrollbar: false,
        tooltip: None,
        tooltip_state: None,
        layout: atrament_layout::NO_NODE,
        hitbox: 0,
        state: None,
        scroll_state: None,
        thumb_drag: None,
        handlers: None,
    }
}

impl Styled for Div {
    fn style_mut(&mut self) -> &mut Style {
        &mut self.style
    }
}

impl Div {
    pub fn id(mut self, id: impl Into<ElementId>) -> Self {
        self.id = Some(id.into());
        self
    }
    pub fn style_ref(&self) -> &Style {
        &self.style
    }
    pub fn child(mut self, child: impl IntoElement) -> Self {
        let mut e = child.into_any();
        e.set_sibling_index(self.children.len() as u32);
        self.children.push(e);
        self
    }
    pub fn children<E: IntoElement>(mut self, children: impl IntoIterator<Item = E>) -> Self {
        for c in children {
            self = self.child(c);
        }
        self
    }
    pub fn on_click(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.click.push(Rc::new(f));
        self
    }
    pub fn on_mouse_down(
        mut self,
        button: MouseButton,
        f: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.mouse_down.push((button, Rc::new(f)));
        self
    }
    pub fn on_mouse_up(
        mut self,
        button: MouseButton,
        f: impl Fn(&MouseUpEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.mouse_up.push((button, Rc::new(f)));
        self
    }
    pub fn on_mouse_move(
        mut self,
        f: impl Fn(&MouseMoveEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.mouse_move.push(Rc::new(f));
        self
    }
    pub fn on_scroll_wheel(
        mut self,
        f: impl Fn(&ScrollWheelEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.scroll.push(Rc::new(f));
        self
    }
    /// A pinch around a point over it (innermost first; stop_propagation() keeps it from the
    /// rest).
    pub fn on_pinch(mut self, f: impl Fn(&PinchEvent, &mut Window, &mut App) + 'static) -> Self {
        self.pinch.push(Rc::new(f));
        self
    }
    pub fn on_hover(mut self, f: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.hover_listeners
            .push(Rc::new(move |b, w, cx| f(&b, w, cx)));
        self
    }
    /// A finger or a pen held still on it for the long-press time: its press is cancelled, no
    /// click follows.
    pub fn on_long_press(mut self, f: impl Fn(&Point, &mut Window, &mut App) + 'static) -> Self {
        self.long_press.push(Rc::new(move |p, w, cx| f(&p, w, cx)));
        self
    }
    /// What a drop here would do, from the offer's MIME types alone (DropAction::None: refused).
    pub fn on_drag_over(
        mut self,
        f: impl Fn(&DragOffer, Point, &mut Window, &mut App) -> DropAction + 'static,
    ) -> Self {
        self.drag_over = Some(Rc::new(f));
        self
    }
    /// The drop's data, true when taken.
    pub fn on_drop(
        mut self,
        f: impl Fn(&DragData, DropAction, Point, &mut Window, &mut App) -> bool + 'static,
    ) -> Self {
        self.drop = Some(Rc::new(f));
        self
    }
    /// A press on it with the mouse moved past the platform's slop starts the platform's drag of
    /// `data`, once a press; `ended`: told the action the drop chose.
    pub fn draggable(
        mut self,
        data: DragData,
        allowed: DropActions,
        ended: Option<DragEndedListener>,
    ) -> Self {
        self.draggable = Some(Rc::new(Draggable {
            data,
            allowed,
            ended: RefCell::new(ended),
        }));
        self
    }
    /// A finger's or a pen's press on it is its own drag from the start.
    pub fn claim_touch_drag(mut self) -> Self {
        self.claim_touch_drag = true;
        self
    }
    pub fn on_key_down(
        mut self,
        f: impl Fn(&KeyDownEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.key_down.push(Rc::new(f));
        self
    }
    /// A key down seen on its way to the focused element, before anything inside handles it.
    pub fn capture_key_down(
        mut self,
        f: impl Fn(&KeyDownEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.capture_key_down.push(Rc::new(f));
        self
    }
    pub fn on_key_up(mut self, f: impl Fn(&KeyUpEvent, &mut Window, &mut App) + 'static) -> Self {
        self.key_up.push(Rc::new(f));
        self
    }
    pub fn on_action(mut self, action: &str, f: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.actions.push((action.to_string(), Rc::new(f)));
        self
    }
    /// The style while hovered / pressed / focused (over the base style).
    pub fn hover(mut self, f: impl Fn(&mut Style) + 'static) -> Self {
        self.hover_style = Some(Box::new(f));
        self
    }
    pub fn active(mut self, f: impl Fn(&mut Style) + 'static) -> Self {
        self.active_style = Some(Box::new(f));
        self
    }
    pub fn focused(mut self, f: impl Fn(&mut Style) + 'static) -> Self {
        self.focus_style = Some(Box::new(f));
        self
    }
    pub fn track_focus(mut self, handle: &FocusHandle) -> Self {
        self.focus = Some(*handle);
        self
    }
    pub fn key_context(mut self, context: &str) -> Self {
        self.key_context = context.to_string();
        self
    }
    /// Nothing below this element receives the mouse while it is under the pointer.
    pub fn block_mouse(mut self) -> Self {
        self.block_mouse = true;
        self
    }
    /// Shares the scroll position with a handle (and keeps it without an id).
    pub fn track_scroll(mut self, handle: &ScrollHandle) -> Self {
        self.scroll_handle = Some(handle.shared());
        self
    }
    /// A tooltip: shown by the pointer after it rests on the element (`TOOLTIP_DELAY`), gone when it
    /// leaves or presses; a screen reader hears it as the element's description.
    pub fn tooltip(mut self, text: &str) -> Self {
        self.tooltip = Some(text.to_string());
        self
    }
    /// No scroll bar is drawn for overflow scroll.
    pub fn hide_scrollbar(mut self) -> Self {
        self.hide_scrollbar = true;
        self
    }

    fn access(&mut self) -> &mut AccessibilityProps {
        self.access.get_or_insert_with(Box::default)
    }
    /// Role::None: no node, not even a default one.
    pub fn role(mut self, role: Role) -> Self {
        self.access().role = Some(role);
        self
    }
    pub fn aria_label(mut self, name: &str) -> Self {
        self.access().label = name.to_string();
        self
    }
    pub fn aria_description(mut self, d: &str) -> Self {
        self.access().description = d.to_string();
        self
    }
    pub fn aria_value(mut self, v: &str) -> Self {
        self.access().value = v.to_string();
        self
    }
    /// The value's words for a screen reader (a slider's "100 %").
    pub fn aria_value_text(mut self, t: &str) -> Self {
        self.access().value_text = t.to_string();
        self
    }
    pub fn aria_live(mut self, live: Live) -> Self {
        self.access().live = live;
        self
    }
    pub fn pane_title(mut self, title: &str) -> Self {
        self.access().pane_title = title.to_string();
        self
    }
    /// A heading's 1–6.
    pub fn aria_level(mut self, level: i32) -> Self {
        self.access().level = level;
        self
    }
    /// The element and what is inside are left out (decoration).
    pub fn aria_hidden(mut self, hidden: bool) -> Self {
        self.access().hidden = hidden;
        self
    }
    pub fn checked(mut self, checked: bool) -> Self {
        self.access().checked = Some(checked);
        self
    }
    pub fn selected(mut self, selected: bool) -> Self {
        self.access().selected = Some(selected);
        self
    }
    pub fn expanded(mut self, expanded: bool) -> Self {
        self.access().expanded = Some(expanded);
        self
    }
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.access().disabled = disabled;
        self
    }
    pub fn range_value(mut self, value: f32, min: f32, max: f32, step: f32) -> Self {
        self.access().range = Some(AccessibilityRange {
            value,
            min,
            max,
            step,
        });
        self
    }
    /// Handles an action of its own (Increment / Decrement of a slider, SetValue…).
    pub fn on_accessibility_action(
        mut self,
        action: AccessibilityAction,
        f: impl Fn(&AccessibilityActionRequest, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.access().actions.push((action, Rc::new(f)));
        self
    }

    fn is_disabled(&self) -> bool {
        self.access.as_ref().is_some_and(|a| a.disabled)
    }
    fn scrolls_x(&self) -> bool {
        self.style.layout.overflow_x == Overflow::Scroll
    }
    fn scrolls_y(&self) -> bool {
        self.style.layout.overflow_y == Overflow::Scroll
    }
    fn is_scrollable(&self) -> bool {
        self.scrolls_x() || self.scrolls_y()
    }
    fn clips(&self) -> bool {
        self.style.layout.overflow_x != Overflow::Visible
            || self.style.layout.overflow_y != Overflow::Visible
    }
    /// A click's, not disabled (the platform's minimum hit size grows it).
    fn is_pressable(&self) -> bool {
        !self.click.is_empty() && !self.is_disabled()
    }
    fn listens_to_presses(&self) -> bool {
        !self.click.is_empty()
            || !self.mouse_down.is_empty()
            || !self.mouse_up.is_empty()
            || !self.long_press.is_empty()
    }
    fn takes_drags(&self) -> bool {
        self.claim_touch_drag || self.drag_over.is_some() || self.draggable.is_some()
    }
    /// A press over it is the window's.
    fn takes_presses(&self) -> bool {
        self.block_mouse
            || self.focus.is_some()
            || self.is_scrollable()
            || self.listens_to_presses()
            || !self.mouse_move.is_empty()
            || self.takes_drags()
    }
    fn listens_to_pointer(&self) -> bool {
        self.listens_to_presses()
            || !self.mouse_move.is_empty()
            || !self.scroll.is_empty()
            || !self.hover_listeners.is_empty()
            || !self.pinch.is_empty()
    }
    fn styled_by_pointer(&self) -> bool {
        self.style.cursor.is_some() || self.hover_style.is_some() || self.active_style.is_some()
    }
    fn needs_hitbox(&self) -> bool {
        self.tooltip.is_some()
            || self.block_mouse
            || self.focus.is_some()
            || self.is_scrollable()
            || self.styled_by_pointer()
            || self.listens_to_pointer()
            || self.takes_drags()
    }
    fn has_dispatch_node(&self) -> bool {
        self.focus.is_some()
            || !self.key_context.is_empty()
            || !self.key_down.is_empty()
            || !self.key_up.is_empty()
            || !self.capture_key_down.is_empty()
            || !self.actions.is_empty()
    }

    /// The role of what it does and says, without a role of its own.
    fn interaction_role(&self) -> Role {
        if !self.click.is_empty() && self.id.is_some() {
            Role::Button
        } else if self.is_scrollable() {
            Role::ScrollView
        } else if self.focus.is_some() || self.access.as_ref().is_some_and(|a| a.describes()) {
            Role::Group
        } else {
            Role::None
        }
    }
    fn accessibility_role(&self) -> Role {
        if let Some(a) = &self.access {
            if let Some(r) = a.role {
                return r;
            }
            if a.checked.is_some() {
                return Role::CheckBox;
            }
        }
        self.interaction_role()
    }
    fn draws_box(&self) -> bool {
        let s = &self.style;
        s.background.is_some_and(|b| !b.is_transparent())
            || (!s.layout.border.is_zero() && !s.border_color.is_transparent())
    }

    fn handlers(&mut self) -> Rc<Handlers> {
        if let Some(h) = &self.handlers {
            return h.clone();
        }
        let h = Rc::new(Handlers {
            click: self.click.clone(),
            mouse_down: self.mouse_down.clone(),
            mouse_up: self.mouse_up.clone(),
            mouse_move: self.mouse_move.clone(),
            scroll: self.scroll.clone(),
            pinch: self.pinch.clone(),
            hover: self.hover_listeners.clone(),
            key_down: self.key_down.clone(),
            capture_key_down: self.capture_key_down.clone(),
            key_up: self.key_up.clone(),
            access_actions: self
                .access
                .as_ref()
                .map(|a| a.actions.clone())
                .unwrap_or_default(),
            focus: self.focus,
            disabled: self.is_disabled(),
            hover_style: self.hover_style.is_some(),
            active_style: self.active_style.is_some(),
            state: self.state.clone(),
            scroll_state: self.scroll_state.clone(),
            scroll_x: self.scrolls_x(),
            scroll_y: self.scrolls_y(),
        });
        self.handlers = Some(h.clone());
        h
    }

    /// Its node of the tree: (whether it opened one of its own, whether it pushed a box,
    /// whether it is hidden).
    fn begin_accessibility(
        &mut self,
        bounds: Rect,
        window: &mut Window,
        cx: &mut App,
    ) -> (bool, bool, bool) {
        if !window.accessibility_enabled() {
            return (false, false, false);
        }
        if self.access.as_ref().is_some_and(|a| a.hidden) {
            window.push_accessibility_hidden();
            return (false, false, true);
        }
        let explicit_role = self.access.as_ref().is_some_and(|a| a.role.is_some());
        let mut own = false;
        let mut node = if explicit_role {
            None
        } else {
            window.adopt_accessibility_node()
        };
        if node.is_none() {
            let role = self.accessibility_role();
            if role != Role::None {
                let b = if self.is_pressable() {
                    window.grown_hit_bounds(bounds, cx)
                } else {
                    bounds
                };
                node = window.begin_accessibility_node(role, b, 0);
                own = node.is_some();
            }
        }
        let Some(index) = node else {
            let boxed = self.draws_box();
            if boxed {
                window.push_accessibility_box(bounds);
            }
            return (false, boxed, false);
        };
        let focused = self.focus.is_some_and(|f| f.is_focused(window));
        let has_click = !self.click.is_empty();
        let handlers = self.handlers();
        let scroll = self.scroll_state.as_ref().map(|s| *s.borrow());
        let border = self.style.layout.border;
        let (sx, sy) = (self.scrolls_x(), self.scrolls_y());
        let scroll_rc = self.scroll_state.clone();
        let n = window.accessibility_node_mut(index).expect("begun");
        if let Some(a) = &self.access {
            if !a.label.is_empty() {
                n.name.clone_from(&a.label);
                n.name_from_content = false;
            }
            if !a.description.is_empty() {
                n.description.clone_from(&a.description);
            }
            if !a.value.is_empty() {
                n.value.clone_from(&a.value);
            }
            if a.level > 0 {
                n.level = a.level;
            }
            n.value_text.clone_from(&a.value_text);
            n.pane_title.clone_from(&a.pane_title);
            n.live = a.live;
            let st = &mut n.states;
            if let Some(c) = a.checked {
                st.checkable = true;
                st.checked = c;
            }
            if let Some(s) = a.selected {
                st.selectable = true;
                st.selected = s;
            }
            if let Some(e) = a.expanded {
                st.expandable = true;
                st.expanded = e;
            }
            st.disabled = st.disabled || a.disabled;
            if a.range.is_some() {
                n.range = a.range;
            }
        }
        if n.description.is_empty()
            && let Some(t) = &self.tooltip
        {
            n.description.clone_from(t);
        }
        for (a, _) in &handlers.access_actions {
            n.actions |= a.bit();
        }
        if self.focus.is_some() {
            n.states.focusable = true;
            n.states.focused = n.states.focused || focused;
            n.actions |= AccessibilityAction::Focus.bit();
        }
        if has_click && !n.states.disabled {
            n.actions |= AccessibilityAction::Click.bit();
        }
        if let Some(st) = scroll {
            n.scrolls = true;
            n.scroll_x = sx;
            n.scroll_y = sy;
            n.scroll_state = scroll_rc;
            n.scroll_offset = st.offset;
            n.scroll_content = st.content;
            n.scroll_viewport = bounds.inset(&border);
            let max = st.max_offset();
            if (sy && max.y > 0.0) || (sx && max.x > 0.0) {
                n.actions |= AccessibilityAction::ScrollForward.bit()
                    | AccessibilityAction::ScrollBackward.bit();
            }
        }
        let h = handlers.clone();
        n.handler = Some(Rc::new(move |r, w, cx| {
            h.perform_accessibility_action(r, w, cx)
        }));
        (own, false, false)
    }

    fn register_mouse_listeners(&mut self, window: &mut Window) {
        if self.hitbox == 0 {
            return;
        }
        let hitbox = self.hitbox;
        let long_press = std::mem::take(&mut self.long_press);
        for l in long_press {
            window.on_long_press(hitbox, l);
        }
        if self.claim_touch_drag {
            window.claim_touch_drag(hitbox);
        }
        if let Some(st) = self.tooltip_state.clone() {
            window.on_mouse_event(move |input, phase, w, cx| {
                if phase != DispatchPhase::Capture {
                    return;
                }
                let hovered = w.is_hovered(hitbox) && matches!(input, PlatformInput::MouseMove(m) if m.pointer == PointerKind::Mouse);
                let pressed = matches!(input, PlatformInput::MouseDown(_) | PlatformInput::ScrollWheel(_));
                let mut s = st.borrow_mut();
                if hovered && !pressed {
                    if s.shown_at.is_none() && s.timer.is_none() {
                        let (state, window, at) = (st.clone(), w.id(), input.position());
                        s.timer = Some(cx.set_timeout(TOOLTIP_DELAY, move |app| {
                            let mut s = state.borrow_mut();
                            s.timer = None;
                            s.shown_at = Some(at);
                            drop(s);
                            app.update_window(window, |w, _| w.refresh());
                        }));
                    }
                    return;
                }
                s.timer = None;
                if s.shown_at.take().is_some() {
                    w.refresh();
                }
            });
        }
        let has_hover_listeners = !self.hover_listeners.is_empty();
        let has_down = !self.mouse_down.is_empty();
        let has_up = !self.mouse_up.is_empty();
        let has_move = !self.mouse_move.is_empty();
        let has_scroll = !self.scroll.is_empty();
        let h = self.handlers();
        if h.state.is_some() && (h.hover_style || has_hover_listeners) {
            let h = h.clone();
            window.on_mouse_event(move |input, phase, w, cx| {
                if phase != DispatchPhase::Capture || matches!(input, PlatformInput::KeyDown(_)) {
                    return;
                }
                let now = w.is_hovered(hitbox);
                let st = h.state.as_ref().expect("checked");
                if now == st.borrow().hovered {
                    return;
                }
                st.borrow_mut().hovered = now;
                if h.hover_style {
                    w.refresh();
                }
                for l in &h.hover {
                    l(now, w, cx);
                }
            });
        }
        if has_down || h.focus.is_some() || h.state.is_some() {
            let h = h.clone();
            window.on_mouse_event(move |input, phase, w, cx| {
                let PlatformInput::MouseDown(down) = input else {
                    return;
                };
                if phase != DispatchPhase::Bubble || !w.is_hovered(hitbox) {
                    return;
                }
                if let Some(f) = h.focus
                    && !w.default_prevented()
                {
                    w.focus(&f);
                    w.prevent_default();
                }
                if let Some(st) = &h.state
                    && down.button == MouseButton::Left
                {
                    let mut s = st.borrow_mut();
                    s.pressed = true;
                    s.down = down.clone();
                    drop(s);
                    if h.active_style {
                        w.refresh();
                    }
                }
                for (b, f) in &h.mouse_down {
                    if *b == down.button {
                        f(down, w, cx);
                    }
                }
            });
        }
        if has_up || h.state.is_some() {
            let h = h.clone();
            window.on_mouse_event(move |input, phase, w, cx| {
                let PlatformInput::MouseUp(up) = input else {
                    return;
                };
                if phase == DispatchPhase::Capture {
                    // Released elsewhere: no click, and the pressed look goes.
                    if let Some(st) = &h.state
                        && st.borrow().pressed
                        && !w.is_hovered(hitbox)
                    {
                        st.borrow_mut().pressed = false;
                        if h.active_style {
                            w.refresh();
                        }
                    }
                    return;
                }
                if !w.is_hovered(hitbox) {
                    return;
                }
                for (b, f) in &h.mouse_up {
                    if *b == up.button {
                        f(up, w, cx);
                    }
                }
                if let Some(st) = &h.state
                    && st.borrow().pressed
                    && up.button == MouseButton::Left
                {
                    let down = {
                        let mut s = st.borrow_mut();
                        s.pressed = false;
                        s.down.clone()
                    };
                    if h.active_style {
                        w.refresh();
                    }
                    if !h.click.is_empty() && !h.disabled {
                        let click = ClickEvent {
                            down,
                            up: up.clone(),
                            ..Default::default()
                        };
                        h.click(&click, w, cx);
                        w.stop_propagation(); // the innermost clickable element takes the click
                    }
                }
            });
        }
        if has_move {
            let h = h.clone();
            window.on_mouse_event(move |input, phase, w, cx| {
                let PlatformInput::MouseMove(m) = input else {
                    return;
                };
                if phase != DispatchPhase::Bubble {
                    return;
                }
                // A drag that started here follows the pointer outside too.
                let pressed = h.state.as_ref().is_some_and(|s| s.borrow().pressed);
                if w.is_hovered(hitbox) || pressed {
                    for l in &h.mouse_move {
                        l(m, w, cx);
                    }
                }
            });
        }
        if h.scroll_state.is_some() || has_scroll {
            let h = h.clone();
            window.on_mouse_event(move |input, phase, w, cx| {
                let PlatformInput::ScrollWheel(wheel) = input else {
                    return;
                };
                if phase != DispatchPhase::Bubble || !w.is_hovered(hitbox) {
                    return;
                }
                for l in &h.scroll {
                    l(wheel, w, cx);
                }
                let Some(st) = &h.scroll_state else {
                    return;
                };
                if !w.propagating() {
                    return;
                }
                let mut delta = wheel.delta;
                if wheel.modifiers.shift && h.scroll_x && delta.x == 0.0 {
                    std::mem::swap(&mut delta.x, &mut delta.y);
                }
                if !h.scroll_x {
                    delta.x = 0.0;
                }
                if !h.scroll_y {
                    delta.y = 0.0;
                }
                // An inner list at its end lets the wheel scroll the page around it.
                if st.borrow_mut().scroll_by(delta) {
                    w.refresh();
                    w.stop_propagation();
                }
            });
        }
        if !h.pinch.is_empty() {
            let h = h.clone();
            window.on_mouse_event(move |input, phase, w, cx| {
                let PlatformInput::Pinch(p) = input else {
                    return;
                };
                if phase != DispatchPhase::Bubble || !w.is_hovered(hitbox) {
                    return;
                }
                for l in &h.pinch {
                    l(p, w, cx);
                }
            });
        }
    }

    fn register_drag_and_drop(&mut self, window: &mut Window) {
        if let Some(over) = self.drag_over.take() {
            window.on_drag(self.hitbox, over, self.drop.take());
        }
        let Some(drag) = self.draggable.clone() else {
            return;
        };
        let press = window.element_state::<DragPress>();
        let hitbox = self.hitbox;
        window.on_mouse_event(move |input, phase, w, cx| {
            if phase != DispatchPhase::Bubble {
                return;
            }
            match input {
                PlatformInput::MouseDown(e) => {
                    if e.button == MouseButton::Left
                        && e.pointer == PointerKind::Mouse
                        && w.is_hovered(hitbox)
                    {
                        *press.borrow_mut() = DragPress {
                            down: true,
                            started: false,
                            at: e.position,
                        };
                    }
                }
                PlatformInput::MouseUp(_) => press.borrow_mut().down = false,
                PlatformInput::MouseMove(e) => {
                    let slop = cx.platform().touch_slop();
                    let mut p = press.borrow_mut();
                    if !p.down || p.started || e.pressed_button != Some(MouseButton::Left) {
                        return;
                    }
                    let d = e.position - p.at;
                    p.started = d.x.abs().max(d.y.abs()) > slop;
                    if p.started {
                        drop(p);
                        let started = w
                            .platform_window()
                            .is_some_and(|pw| pw.start_drag(&drag.data, drag.allowed));
                        if started && let Some(ended) = drag.ended.borrow_mut().take() {
                            w.on_drag_ended(ended);
                        }
                    }
                }
                _ => {}
            }
        });
    }

    fn register_key_listeners(&mut self, window: &mut Window) {
        let has_click = !self.click.is_empty();
        let needs = !self.capture_key_down.is_empty()
            || !self.key_down.is_empty()
            || !self.key_up.is_empty()
            || (self.focus.is_some() && has_click);
        if needs {
            let h = self.handlers();
            if !h.capture_key_down.is_empty() {
                let h = h.clone();
                window.on_key_event(move |input, phase, w, cx| {
                    let PlatformInput::KeyDown(down) = input else {
                        return;
                    };
                    if phase != DispatchPhase::Capture {
                        return;
                    }
                    for l in &h.capture_key_down {
                        l(down, w, cx);
                        if !w.propagating() {
                            return;
                        }
                    }
                });
            }
            if !h.key_down.is_empty()
                || !h.key_up.is_empty()
                || (h.focus.is_some() && !h.click.is_empty())
            {
                window.on_key_event(move |input, phase, w, cx| {
                    if phase != DispatchPhase::Bubble {
                        return;
                    }
                    match input {
                        PlatformInput::KeyDown(down) => {
                            for l in &h.key_down {
                                l(down, w, cx);
                                if !w.propagating() {
                                    return;
                                }
                            }
                            // A focused clickable element is pressed with Enter or Space.
                            let k = &down.keystroke;
                            if let Some(f) = h.focus
                                && f.is_focused(w)
                                && !h.click.is_empty()
                                && !h.disabled
                                && !k.modifiers.any()
                                && (k.key == "enter" || k.key == "space")
                            {
                                let click = ClickEvent {
                                    is_keyboard: true,
                                    ..Default::default()
                                };
                                h.click(&click, w, cx);
                                w.stop_propagation();
                            }
                        }
                        PlatformInput::KeyUp(up) => {
                            for l in &h.key_up {
                                l(up, w, cx);
                            }
                        }
                        _ => {}
                    }
                });
            }
        }
        for (action, f) in std::mem::take(&mut self.actions) {
            window.on_action(&action, f);
        }
    }

    fn paint_scrollbars(&mut self, bounds: Rect, window: &mut Window) {
        let (Some(st), Some(drag)) = (self.scroll_state.clone(), self.thumb_drag.clone()) else {
            return;
        };
        let inner = bounds.inset(&self.style.layout.border);
        let scrolls = [self.scrolls_x(), self.scrolls_y()];
        for (axis, &scrolls) in scrolls.iter().enumerate() {
            let thumb = if scrolls {
                thumb_on(axis, inner, &st.borrow())
            } else {
                None
            };
            drag.borrow_mut().thumbs[axis] = thumb;
            if let Some(t) = thumb {
                window.paint_quad(
                    t.rect,
                    Some(Background::solid(rgba(0x8080808c))),
                    Edges::default(),
                    TRANSPARENT,
                    Corners::all(t.rect.width().min(t.rect.height()) / 2.0),
                );
            }
        }
        // A press on a thumb and the mouse's moves scroll by as much as the thumb moves along its
        // track, the content getting none of them; the release ends it.
        window.on_mouse_event(move |input, phase, w, _| {
            if phase != DispatchPhase::Capture {
                return;
            }
            let outcome = drag.borrow_mut().handle(input, &mut st.borrow_mut());
            if outcome == ThumbOutcome::Scrolled {
                w.refresh();
            }
            if outcome != ThumbOutcome::NotTaken {
                w.stop_propagation();
            }
        });
    }
}

impl Element for Div {
    fn request_layout(&mut self, window: &mut Window, cx: &mut App) -> NodeId {
        // Interaction state of the last frame refines the style before anything is laid out.
        if self.hover_style.is_some()
            || self.active_style.is_some()
            || !self.click.is_empty()
            || !self.hover_listeners.is_empty()
            || !self.mouse_move.is_empty()
        {
            let st = window.element_state::<InteractState>();
            let (hovered, pressed) = {
                let s = st.borrow();
                (s.hovered, s.pressed)
            };
            if hovered && let Some(f) = &self.hover_style {
                f(&mut self.style);
            }
            if pressed && let Some(f) = &self.active_style {
                f(&mut self.style);
            }
            self.state = Some(st);
        }
        if let (Some(f), Some(focus)) = (&self.focus_style, self.focus)
            && focus.is_focused(window)
        {
            f(&mut self.style);
        }
        if let Some(t) = &self.tooltip {
            let st = window.element_state::<TooltipState>();
            let at = st.borrow().shown_at;
            if let Some(at) = at {
                let bubble = crate::overlay::anchored()
                    .position(at + Point { x: 0.0, y: 20.0 })
                    .margin(4.0)
                    .priority(usize::MAX)
                    .child(
                        div()
                            .px(8.0)
                            .py(4.0)
                            .rounded(6.0)
                            .bg(rgba(0x1d2433f0))
                            .text_color(atrament_base::WHITE)
                            .text_size(12.0)
                            .max_w(320.0)
                            .aria_hidden(true)
                            .child(t.clone()),
                    );
                let mut e = bubble.into_any();
                e.set_sibling_index(self.children.len() as u32);
                self.children.push(e);
            }
            self.tooltip_state = Some(st);
        }
        let push_text = !self.style.text.is_empty();
        if push_text {
            window.push_text_style(&self.style.text);
        }
        let ids: Vec<NodeId> = self
            .children
            .iter_mut()
            .map(|c| c.request_layout(window, cx))
            .collect();
        if push_text {
            window.pop_text_style();
        }
        self.layout = window.request_layout(&self.style.layout, &ids);
        self.layout
    }

    fn prepaint(&mut self, bounds: Rect, window: &mut Window, cx: &mut App) {
        if self.style.layout.display == Display::None {
            return;
        }
        if self.state.is_some() {
            let _ = window.element_state::<InteractState>(); // keep it alive
        }
        if self.needs_hitbox() {
            self.hitbox = window.insert_hitbox(
                bounds,
                if self.block_mouse {
                    HitboxBehavior::BlockMouse
                } else {
                    HitboxBehavior::Normal
                },
                self.is_pressable(),
                self.takes_presses(),
            );
        }
        let mut scroll = Point::default();
        if self.is_scrollable() {
            let st = match &self.scroll_handle {
                Some(h) => h.clone(),
                None => window.element_state::<ScrollState>(),
            };
            self.thumb_drag = Some(window.element_state::<ThumbDrag>());
            {
                let mut s = st.borrow_mut();
                s.viewport = bounds.inset(&self.style.layout.border).size;
                s.content = window.node_layout(self.layout).content_size;
                s.scroll_by(Point::default());
                scroll = Point {
                    x: if self.scrolls_x() { s.offset.x } else { 0.0 },
                    y: if self.scrolls_y() { s.offset.y } else { 0.0 },
                };
            }
            self.scroll_state = Some(st);
        }
        let clip = self.clips();
        if clip {
            window.push_content_mask(bounds.inset(&self.style.layout.border));
        }
        // The text style holds in every phase: a list renders its rows in prepaint.
        let push_text = !self.style.text.is_empty();
        if push_text {
            window.push_text_style(&self.style.text);
        }
        window.push_element_offset(-scroll);
        if let Some(st) = &self.scroll_state {
            window.push_scroll_frame(
                st.clone(),
                bounds.inset(&self.style.layout.border),
                self.scrolls_x(),
                self.scrolls_y(),
                self.hitbox,
            );
        }
        for c in &mut self.children {
            c.prepaint(window, cx);
        }
        if self.scroll_state.is_some() {
            window.pop_scroll_frame();
        }
        window.pop_element_offset();
        if push_text {
            window.pop_text_style();
        }
        if clip {
            window.pop_content_mask();
        }
    }

    fn paint(&mut self, bounds: Rect, window: &mut Window, cx: &mut App) {
        if self.style.layout.display == Display::None {
            return;
        }
        let fade = self.style.opacity < 1.0;
        if fade {
            window.push_opacity(self.style.opacity);
        }
        if !self.style.shadows.is_empty() {
            window.paint_shadows(bounds, self.style.corner_radii, &self.style.shadows);
        }
        window.paint_quad(
            bounds,
            self.style.background,
            self.style.layout.border,
            self.style.border_color,
            self.style.corner_radii,
        );
        if let Some(c) = self.style.cursor
            && self.hitbox != 0
        {
            window.set_cursor_style(self.hitbox, c);
        }
        let node = self.has_dispatch_node();
        if node {
            window.push_dispatch_node(self.focus.map_or(0, |f| f.id()), &self.key_context);
        }
        self.register_mouse_listeners(window);
        self.register_drag_and_drop(window);
        self.register_key_listeners(window);
        let (own, boxed, hidden) = self.begin_accessibility(bounds, window, cx);
        let clip = self.clips();
        if clip {
            window.push_content_mask(bounds.inset(&self.style.layout.border));
        }
        let push_text = !self.style.text.is_empty();
        if push_text {
            window.push_text_style(&self.style.text);
        }
        for c in &mut self.children {
            c.paint(window, cx);
        }
        if push_text {
            window.pop_text_style();
        }
        if clip {
            window.pop_content_mask();
        }
        if boxed {
            window.pop_accessibility_box();
        }
        if own {
            window.end_accessibility_node();
        }
        if hidden {
            window.pop_accessibility_hidden();
        }
        if self.scroll_state.is_some() && !self.hide_scrollbar {
            self.paint_scrollbars(bounds, window);
        }
        if node {
            window.pop_dispatch_node();
        }
        if fade {
            window.pop_opacity();
        }
    }

    fn id(&self) -> Option<ElementId> {
        self.id
    }

    fn accessibility_hidden(&self) -> bool {
        self.access.as_ref().is_some_and(|a| a.hidden)
    }
}

pub type Painter = Box<dyn FnMut(Rect, &mut Window, &mut App)>;

/// A custom painter: `canvas(|bounds, window, cx| window.paint_path(…))`, sized by its style.
pub struct Canvas {
    style: Style,
    painter: Painter,
    prepaint: Option<Painter>,
}

impl std::fmt::Debug for Canvas {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Canvas")
    }
}

pub fn canvas(painter: impl FnMut(Rect, &mut Window, &mut App) + 'static) -> Canvas {
    Canvas {
        style: Style::default(),
        painter: Box::new(painter),
        prepaint: None,
    }
}

impl Canvas {
    /// `f` runs in prepaint with the bounds too, where the scroll containers around are known
    /// and hitboxes go.
    pub fn on_prepaint(mut self, f: impl FnMut(Rect, &mut Window, &mut App) + 'static) -> Self {
        self.prepaint = Some(Box::new(f));
        self
    }
}

impl Styled for Canvas {
    fn style_mut(&mut self) -> &mut Style {
        &mut self.style
    }
}

impl Element for Canvas {
    fn request_layout(&mut self, window: &mut Window, _cx: &mut App) -> NodeId {
        window.request_layout(&self.style.layout, &[])
    }
    fn prepaint(&mut self, bounds: Rect, window: &mut Window, cx: &mut App) {
        if let Some(f) = &mut self.prepaint {
            f(bounds, window, cx);
        }
    }
    fn paint(&mut self, bounds: Rect, window: &mut Window, cx: &mut App) {
        let fade = self.style.opacity < 1.0;
        if fade {
            window.push_opacity(self.style.opacity);
        }
        window.paint_quad(
            bounds,
            self.style.background,
            self.style.layout.border,
            self.style.border_color,
            self.style.corner_radii,
        );
        (self.painter)(bounds, window, cx);
        if fade {
            window.pop_opacity();
        }
    }
}
