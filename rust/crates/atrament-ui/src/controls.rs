//! Controls (`ui/controls.h`, docs/ATRAMENT.md "The views in Atrament (M3)"): a switch, a check
//! box, a segmented choice, a slider, a client-side title bar and the window's edges, a spinner —
//! free functions building a Div, each its own accessibility node with its keys and the pointer, in
//! the theme's colours. The value is the caller's: a control draws the value it is given and asks
//! for a change through its callback. Focus is the caller's too: `.track_focus(handle)` on the
//! control's Div gives it the keys.
//!
//! ```ignore
//! switch_control("sync", s.sync, "Synchronizuj w tle", None, cx.listener(|s: &mut S, on: &bool, _, cx| {
//!     s.sync = *on; cx.notify();
//! }), &look).track_focus(&s.sync_focus)
//! ```

use std::cell::RefCell;
use std::f64::consts::PI;
use std::rc::Rc;
use std::time::Duration;

use atrament_base::{Color, Corners, Edges, Point, Rect, TRANSPARENT, rgb};
use atrament_scene::{Background, LineCap, LineJoin, PathTransform, StrokeStyle, VectorPath};

use crate::accessibility::{AccessibilityAction, Role};
use crate::app::App;
use crate::div::{Div, canvas, div};
use crate::element::{AnyElement, ElementId};
use crate::events::{KeyDownEvent, MouseButton};
use crate::platform::{CursorStyle, ResizeEdge, TitleBarButtons, TitleButton};
use crate::style::Styled;
use crate::text::text;
use crate::window::Window;

/// The theme's colours and sizes for controls.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ControlLook {
    pub text: Color,
    pub muted: Color,
    pub track_off: Color,
    pub track_on: Color,
    pub knob: Color,
    pub band: Color,
    pub band_border: Color,
    pub raised: Color,
    pub raised_border: Color,
    pub rail: Color,
    pub fill: Color,
    pub text_size: f32,
    pub small_size: f32,
    pub radius: f32,
    pub control_height: f32,
    /// A finger's sizes (at least 44).
    pub touch: bool,
    pub title_bar_height: f32,
    pub title_button_size: f32,
    pub title_bar_padding: f32,
    pub title_button_gap: f32,
    pub title_gap: f32,
}

impl Default for ControlLook {
    fn default() -> Self {
        ControlLook {
            text: rgb(0x1f2328),
            muted: rgb(0x6e7781),
            track_off: rgb(0x8c959f),
            track_on: rgb(0x3b5bdb),
            knob: rgb(0xffffff),
            band: rgb(0xf0f2f4),
            band_border: rgb(0xeaeef2),
            raised: rgb(0xffffff),
            raised_border: rgb(0xd0d7de),
            rail: rgb(0xd0d7de),
            fill: rgb(0x3b5bdb),
            text_size: 14.0,
            small_size: 12.0,
            radius: 8.0,
            control_height: 34.0,
            touch: false,
            title_bar_height: 46.0,
            title_button_size: 24.0,
            title_bar_padding: 10.0,
            title_button_gap: 8.0,
            title_gap: 10.0,
        }
    }
}

pub type ToggleListener = Rc<dyn Fn(&bool, &mut Window, &mut App)>;
pub type ChoiceListener = Rc<dyn Fn(&usize, &mut Window, &mut App)>;
pub type ValueListener = Rc<dyn Fn(&f32, &mut Window, &mut App)>;
pub type CloseListener = Rc<dyn Fn(&mut Window, &mut App)>;

/// A finger's target.
const TOUCH_TARGET: f32 = 44.0;

fn toggle_row_height(look: &ControlLook) -> f32 {
    if look.touch { TOUCH_TARGET } else { 28.0 }
}

fn stroke(width: f32) -> StrokeStyle {
    StrokeStyle {
        width,
        cap: LineCap::Round,
        join: LineJoin::Round,
        ..StrokeStyle::default()
    }
}

/// The switch's mark in its knob: a check when on, a cross when off.
fn paint_switch_mark(on: bool, knob: Rect, colour: Color, window: &mut Window) {
    let mut path = VectorPath::new();
    let s = knob.width();
    let o = knob.origin;
    let at = |x: f32, y: f32| Point {
        x: o.x + s * x,
        y: o.y + s * y,
    };
    if on {
        path.move_to(at(0.28, 0.52));
        path.line_to(at(0.44, 0.68));
        path.line_to(at(0.72, 0.34));
    } else {
        path.move_to(at(0.34, 0.34));
        path.line_to(at(0.66, 0.66));
        path.move_to(at(0.66, 0.34));
        path.line_to(at(0.34, 0.66));
    }
    window.stroke_path(&path, &PathTransform::default(), &stroke(1.6), colour);
}

/// A switch row: `label` (and `description` below it) at its start, the track at its end, the
/// knob at the end of the state with a check or a cross in it. A click — Space and Enter once
/// focused — asks for the other state; for screen readers a switch named by its label.
pub fn switch_control(
    id: impl Into<ElementId>,
    on: bool,
    label: &str,
    description: Option<&str>,
    on_change: impl Fn(&bool, &mut Window, &mut App) + 'static,
    look: &ControlLook,
) -> Div {
    let width = if look.touch { 40.0 } else { 34.0 };
    let height = if look.touch { 24.0 } else { 20.0 };
    let inset = 2.0;
    let knob = height - 2.0 * inset;
    let track = if on { look.track_on } else { look.track_off };
    let words = div()
        .flex_1()
        .flex_col()
        .gap(2.0)
        .text_size(look.text_size)
        .text_color(look.text)
        .child(text(label))
        .when_some(description, |d, desc| {
            d.child(
                div()
                    .text_size(look.small_size)
                    .text_color(look.muted)
                    .child(text(desc)),
            )
        });
    div()
        .id(id)
        .flex_row()
        .items_center()
        .gap(10.0)
        .min_h(toggle_row_height(look))
        .cursor_pointer()
        .role(Role::Switch)
        .aria_label(label)
        .when_some(description, |d, desc| d.aria_description(desc))
        .checked(on)
        .on_click(move |_, w, cx| on_change(&!on, w, cx))
        .child(words)
        .child(
            div()
                .relative()
                .w(width)
                .h(height)
                .flex_shrink_0()
                .rounded_full()
                .bg(track)
                .child(
                    div()
                        .absolute()
                        .top(inset)
                        .left(if on { width - knob - inset } else { inset })
                        .size(knob)
                        .rounded_full()
                        .bg(look.knob)
                        .child(
                            canvas(move |b, w, _| paint_switch_mark(on, b, track, w))
                                .absolute()
                                .inset(0.0),
                        ),
                ),
        )
}

/// A check box: `label` beside an 18-px box (a finger's 22), filled with a check when checked.
pub fn check_box(
    id: impl Into<ElementId>,
    checked: bool,
    label: &str,
    on_change: impl Fn(&bool, &mut Window, &mut App) + 'static,
    look: &ControlLook,
) -> Div {
    let side = if look.touch { 22.0 } else { 18.0 };
    let knob = look.knob;
    let mut b = div().size(side).flex_shrink_0().rounded(4.0).relative();
    b = if checked {
        b.bg(look.track_on).child(
            canvas(move |r, w, _| paint_switch_mark(true, r, knob, w))
                .absolute()
                .inset(0.0),
        )
    } else {
        b.border(1.5).border_color(look.track_off)
    };
    div()
        .id(id)
        .flex_row()
        .items_center()
        .gap(10.0)
        .min_h(toggle_row_height(look))
        .cursor_pointer()
        .role(Role::CheckBox)
        .aria_label(label)
        .checked(checked)
        .on_click(move |_, w, cx| on_change(&!checked, w, cx))
        .child(b)
        .child(
            div()
                .flex_1()
                .min_w(0.0)
                .text_size(look.text_size)
                .text_color(look.text)
                .child(text(label)),
        )
}

/// The segment a key picks from `selected` of `count`; none: not one of those keys.
pub fn segment_after_key(key: &str, selected: usize, count: usize) -> Option<usize> {
    match key {
        "left" => Some(selected.saturating_sub(1)),
        "right" => Some((selected + 1).min(count.saturating_sub(1))),
        "home" => Some(0),
        "end" => Some(count.saturating_sub(1)),
        _ => None,
    }
}

/// The options as segments on a band, `selected` raised. A click on another asks for it, ← / →
/// the one beside, Home / End the ends; for screen readers a tab list of tabs. `icon(i)` (none:
/// no icons) goes before segment i's word.
pub fn segmented(
    id: impl Into<ElementId>,
    options: &[&str],
    selected: usize,
    label: &str,
    on_select: impl Fn(&usize, &mut Window, &mut App) + 'static,
    look: &ControlLook,
    icon: Option<&dyn Fn(usize) -> Option<AnyElement>>,
) -> Div {
    let count = options.len();
    let height = if look.touch {
        TOUCH_TARGET.max(look.control_height)
    } else {
        look.control_height
    };
    let on_select: ChoiceListener = Rc::new(on_select);
    let keys = on_select.clone();
    let mut band = div()
        .id(id)
        .flex_row()
        .h(height)
        .p(2.0)
        .gap(2.0)
        .rounded(look.radius)
        .bg(look.band)
        .border(1.0)
        .border_color(look.band_border)
        .role(Role::TabList)
        .aria_label(label)
        .on_key_down(move |e: &KeyDownEvent, w, cx| {
            if e.keystroke.modifiers.any() {
                return;
            }
            let Some(to) = segment_after_key(&e.keystroke.key, selected, count) else {
                return;
            };
            w.stop_propagation();
            if to != selected {
                keys(&to, w, cx);
            }
        });
    for (i, option) in options.iter().enumerate() {
        let current = i == selected;
        let select = on_select.clone();
        let seg = div()
            .id(ElementId::indexed("segment", i as u64))
            .flex_grow(1.0)
            .flex_shrink_0()
            .whitespace_nowrap()
            .flex_row()
            .items_center()
            .justify_center()
            .px(10.0)
            .gap(6.0)
            .rounded((look.radius - 2.0).max(0.0))
            .bg(if current { look.raised } else { TRANSPARENT })
            .border(if current { 1.0 } else { 0.0 })
            .border_color(look.raised_border)
            .text_size(look.text_size)
            .text_color(look.text)
            .when(current, |d| d.font_semibold())
            .when(!current, |d| d.font_medium())
            .cursor_pointer()
            .role(Role::Tab)
            .aria_label(option)
            .selected(current)
            .on_click(move |_, w, cx| {
                if !current {
                    select(&i, w, cx);
                }
            })
            .when_some(icon.and_then(|f| f(i)), |d, e| d.child(e))
            .child(text(*option));
        band = band.child(seg);
    }
    band
}

/// `value` on the nearest step from `min` (step ≤ 0: as it is), clamped.
pub fn stepped_value(value: f32, min: f32, max: f32, step: f32) -> f32 {
    let clamped = value.clamp(min, max);
    if step <= 0.0 {
        return clamped;
    }
    let steps = ((max - min) / step + 1e-4).floor();
    min + ((clamped - min) / step).round().clamp(0.0, steps) * step
}

/// The value a key asks for ("left" / "down" a step, "right" / "up" one more, "pagedown" /
/// "pageup" ten, "home" / "end" the ends); none: not one of those keys.
pub fn slider_after_key(key: &str, value: f32, min: f32, max: f32, step: f32) -> Option<f32> {
    let unit = if step > 0.0 {
        step
    } else {
        (max - min) / 100.0
    };
    let to = match key {
        "left" | "down" => value - unit,
        "right" | "up" => value + unit,
        "pagedown" => value - 10.0 * unit,
        "pageup" => value + 10.0 * unit,
        "home" => min,
        "end" => max,
        _ => return None,
    };
    Some(stepped_value(to, min, max, step))
}

/// How far along the track `value` is (0–1; an empty range: 0).
pub fn slider_share(value: f32, min: f32, max: f32) -> f32 {
    if max > min {
        ((value - min) / (max - min)).clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// The slider's value at window x `x` over a track's bounds.
pub fn slider_value_at(x: f32, track: Rect, min: f32, max: f32, step: f32) -> f32 {
    let share = if track.width() > 0.0 {
        ((x - track.left()) / track.width()).clamp(0.0, 1.0)
    } else {
        0.0
    };
    stepped_value(min + share * (max - min), min, max, step)
}

fn step_decimals(step: f32) -> usize {
    if step <= 0.0 {
        return 2;
    }
    let mut decimals = 0;
    let mut scaled = step as f64;
    while decimals < 3 && (scaled - scaled.round()).abs() > 1e-3 * scaled {
        decimals += 1;
        scaled *= 10.0;
    }
    decimals
}

/// A slider's value as words: the number with as many decimals as its step has (at most three;
/// no step: two), without trailing zeros ("40", "0.5", "1.02").
pub fn slider_value_text(value: f32, step: f32) -> String {
    let mut s = format!("{:.*}", step_decimals(step), value as f64);
    if s.contains('.') {
        while s.ends_with('0') {
            s.pop();
        }
        if s.ends_with('.') {
            s.pop();
        }
    }
    if s == "-0" {
        s = "0".into();
    }
    s
}

/// The slider's drag, kept across frames while it is drawn (its press to the release).
#[derive(Default)]
struct SliderDrag {
    active: bool,
}

/// The track's bounds as the last frame laid it out, and the drag's state.
#[derive(Default)]
struct SliderFrame {
    track: Rect,
    drag: Option<Rc<RefCell<SliderDrag>>>,
}

impl SliderFrame {
    fn set_active(&self, on: bool) {
        if let Some(d) = &self.drag {
            d.borrow_mut().active = on;
        }
    }
    /// Whether a move goes on with the drag (a move without the button ends it).
    fn drags(&self, held: bool) -> bool {
        let Some(d) = &self.drag else {
            return false;
        };
        let mut d = d.borrow_mut();
        if !d.active {
            return false;
        }
        d.active = held;
        held
    }
}

/// A track from `min` to `max` filled up to `value`, its thumb there. A press asks for the value
/// under the pointer, a drag goes on asking; ← / ↓ and → / ↑ a step, PageDown / PageUp ten,
/// Home / End the ends. For screen readers a slider with its range, Increment, Decrement and
/// SetValue, its value said as `value_text` (empty: `slider_value_text`).
#[allow(clippy::too_many_arguments)]
pub fn slider(
    id: impl Into<ElementId>,
    value: f32,
    min: f32,
    max: f32,
    step: f32,
    label: &str,
    on_change: impl Fn(&f32, &mut Window, &mut App) + 'static,
    look: &ControlLook,
    value_text: Option<&str>,
) -> Div {
    let height = if look.touch { 44.0 } else { 28.0 };
    let thumb = 16.0;
    let share = slider_share(value, min, max);
    let on_change: ValueListener = Rc::new(on_change);
    let ask = move |to: f32, w: &mut Window, cx: &mut App| {
        if to != value {
            on_change(&to, w, cx);
        }
    };
    let ask: Rc<dyn Fn(f32, &mut Window, &mut App)> = Rc::new(ask);
    let frame = Rc::new(RefCell::new(SliderFrame::default()));
    let words = value_text.map_or_else(|| slider_value_text(value, step), str::to_string);
    let look = *look;
    let (a1, a2, a3, a4, a5, a6) = (
        ask.clone(),
        ask.clone(),
        ask.clone(),
        ask.clone(),
        ask.clone(),
        ask,
    );
    let (f1, f2, f3, f4) = (frame.clone(), frame.clone(), frame.clone(), frame);
    div()
        .id(id)
        .relative()
        .w_full()
        .h(height)
        .cursor_pointer()
        .role(Role::Slider)
        .aria_label(label)
        .range_value(value, min, max, step)
        .aria_value_text(&words)
        .active(|_| {}) // (the press followed outside it: its moves still come here)
        .on_mouse_down(MouseButton::Left, move |e, w, cx| {
            let track = {
                let f = f1.borrow();
                f.set_active(true);
                f.track
            };
            a1(slider_value_at(e.position.x, track, min, max, step), w, cx);
        })
        .on_mouse_move(move |e, w, cx| {
            let track = {
                let f = f2.borrow();
                if !f.drags(e.pressed_button == Some(MouseButton::Left)) {
                    return;
                }
                f.track
            };
            a2(slider_value_at(e.position.x, track, min, max, step), w, cx);
        })
        .on_mouse_up(MouseButton::Left, move |_, _, _| {
            f3.borrow().set_active(false)
        })
        .on_key_down(move |e, w, cx| {
            if e.keystroke.modifiers.any() {
                return;
            }
            if let Some(to) = slider_after_key(&e.keystroke.key, value, min, max, step) {
                w.stop_propagation();
                a3(to, w, cx);
            }
        })
        .on_accessibility_action(AccessibilityAction::Increment, move |_, w, cx| {
            a4(
                slider_after_key("right", value, min, max, step).unwrap_or(value),
                w,
                cx,
            )
        })
        .on_accessibility_action(AccessibilityAction::Decrement, move |_, w, cx| {
            a5(
                slider_after_key("left", value, min, max, step).unwrap_or(value),
                w,
                cx,
            )
        })
        .on_accessibility_action(AccessibilityAction::SetValue, move |r, w, cx| {
            a6(stepped_value(r.number, min, max, step), w, cx)
        })
        .child(
            canvas(move |b, w, _| {
                let track = Rect::from_ltrb(
                    b.left() + thumb / 2.0,
                    b.top(),
                    b.right() - thumb / 2.0,
                    b.bottom(),
                );
                let y = b.center().y;
                let x = track.left() + share * track.width();
                w.paint_quad(
                    Rect::from_ltrb(track.left(), y - 2.0, track.right(), y + 2.0),
                    Some(Background::solid(look.rail)),
                    Edges::default(),
                    TRANSPARENT,
                    Corners::all(2.0),
                );
                w.paint_quad(
                    Rect::from_ltrb(track.left(), y - 2.0, x, y + 2.0),
                    Some(Background::solid(look.fill)),
                    Edges::default(),
                    TRANSPARENT,
                    Corners::all(2.0),
                );
                w.paint_quad(
                    Rect::from_xywh(x - thumb / 2.0, y - thumb / 2.0, thumb, thumb),
                    Some(Background::solid(look.knob)),
                    Edges::all(2.0),
                    look.fill,
                    Corners::all(thumb / 2.0),
                );
            })
            .on_prepaint(move |b, w, _| {
                let mut f = f4.borrow_mut();
                f.track = Rect::from_ltrb(
                    b.left() + thumb / 2.0,
                    b.top(),
                    b.right() - thumb / 2.0,
                    b.bottom(),
                );
                f.drag = Some(w.element_state::<SliderDrag>());
            })
            .absolute()
            .inset(0.0),
        )
}

/// A title bar's words for screen readers.
#[derive(Clone, Debug, PartialEq)]
pub struct TitleBarWords {
    pub minimize: String,
    pub maximize: String,
    pub restore: String,
    pub close: String,
}

impl Default for TitleBarWords {
    fn default() -> Self {
        TitleBarWords {
            minimize: "Minimize".into(),
            maximize: "Maximize".into(),
            restore: "Restore".into(),
            close: "Close".into(),
        }
    }
}

fn paint_title_glyph(
    button: TitleButton,
    maximized: bool,
    b: Rect,
    colour: Color,
    window: &mut Window,
) {
    let mut path = VectorPath::new();
    let s = b.width().min(b.height());
    let o = Point {
        x: b.center().x - s / 2.0,
        y: b.center().y - s / 2.0,
    };
    let at = |x: f32, y: f32| Point {
        x: o.x + s * x,
        y: o.y + s * y,
    };
    match button {
        TitleButton::Minimize => {
            path.move_to(at(0.33, 0.62));
            path.line_to(at(0.67, 0.62));
        }
        TitleButton::Maximize => {
            if maximized {
                let a = at(0.42, 0.26);
                path.add_rect(Rect::from_xywh(a.x, a.y, s * 0.32, s * 0.32), 0.0, 0.0);
                let c = at(0.26, 0.42);
                path.add_rect(Rect::from_xywh(c.x, c.y, s * 0.32, s * 0.32), 0.0, 0.0);
            } else {
                let a = at(0.34, 0.34);
                path.add_rect(Rect::from_xywh(a.x, a.y, s * 0.32, s * 0.32), 0.0, 0.0);
            }
        }
        TitleButton::Close => {
            path.move_to(at(0.35, 0.35));
            path.line_to(at(0.65, 0.65));
            path.move_to(at(0.65, 0.35));
            path.line_to(at(0.35, 0.65));
        }
    }
    window.stroke_path(&path, &PathTransform::default(), &stroke(1.4), colour);
}

fn title_button(
    button: TitleButton,
    maximized: bool,
    on_close: CloseListener,
    words: &TitleBarWords,
    look: &ControlLook,
) -> Div {
    let name = match button {
        TitleButton::Minimize => &words.minimize,
        TitleButton::Close => &words.close,
        TitleButton::Maximize if maximized => &words.restore,
        TitleButton::Maximize => &words.maximize,
    };
    let colour = look.text;
    let hover = look.band_border;
    div()
        .id(ElementId::indexed("titlebutton", button as u64))
        .size(look.title_button_size)
        .flex_shrink_0()
        .rounded_full()
        .bg(look.band)
        .hover(move |s| s.background = Some(Background::solid(hover)))
        .role(Role::Button)
        .aria_label(name)
        .relative()
        .on_mouse_down(MouseButton::Left, |_, w, _| w.stop_propagation())
        .on_click(move |_, w, cx| match button {
            TitleButton::Close => on_close(w, cx),
            TitleButton::Minimize => {
                if let Some(p) = w.platform_window() {
                    p.minimize();
                }
            }
            TitleButton::Maximize => {
                if let Some(p) = w.platform_window() {
                    p.set_maximized(!maximized);
                }
            }
        })
        .child(
            canvas(move |b, w, _| paint_title_glyph(button, maximized, b, colour, w)).size_full(),
        )
}

/// A window's own title bar where the system draws none: `title` centred, `buttons` on their
/// sides, the rest of it the drag area — a press moves the window, a double click maximizes or
/// restores it; close calls `on_close`.
pub fn title_bar(
    id: impl Into<ElementId>,
    title: &str,
    buttons: &TitleBarButtons,
    maximized: bool,
    on_close: impl Fn(&mut Window, &mut App) + 'static,
    words: &TitleBarWords,
    look: &ControlLook,
) -> Div {
    let on_close: CloseListener = Rc::new(on_close);
    let side = |list: &[TitleButton], trailing: bool| {
        let mut s = div()
            .flex_1()
            .flex_row()
            .items_center()
            .gap(look.title_button_gap);
        if trailing {
            s = s.justify_end();
        }
        for &b in list {
            s = s.child(title_button(b, maximized, on_close.clone(), words, look));
        }
        s
    };
    div()
        .id(id)
        .flex_row()
        .items_center()
        .flex_shrink_0()
        .h(look.title_bar_height)
        .px(look.title_bar_padding)
        .gap(look.title_gap)
        .role(Role::Group)
        .aria_label(title)
        .on_mouse_down(MouseButton::Left, |e, w, _| {
            if let Some(p) = w.platform_window() {
                if e.click_count == 2 {
                    let m = p.is_maximized();
                    p.set_maximized(!m);
                } else {
                    p.start_move();
                }
            }
        })
        .child(side(&buttons.leading, false))
        .child(
            div()
                .min_w_0()
                .flex_shrink(1.0)
                .text_size(look.text_size)
                .font_semibold()
                .text_color(look.text)
                .whitespace_nowrap()
                .line_clamp(1)
                .flex_col()
                .child(text(title)),
        )
        .child(side(&buttons.trailing, true))
}

fn resize_edge(edge: ResizeEdge, cursor: CursorStyle) -> Div {
    div()
        .absolute()
        .cursor(cursor)
        .on_mouse_down(MouseButton::Left, move |_, w, _| {
            if let Some(p) = w.platform_window() {
                p.start_resize(edge);
            }
            w.stop_propagation();
        })
}

/// The window's edges and corners around `content`: a press there starts the system's resize.
pub fn window_edges(content: Div, width: f32, corner: f32) -> Div {
    use ResizeEdge as E;
    let (ud, lr) = (CursorStyle::ResizeUpDown, CursorStyle::ResizeLeftRight);
    div()
        .relative()
        .size_full()
        .child(content)
        .child(
            resize_edge(E::Top, ud)
                .top(0.0)
                .left(corner)
                .right(corner)
                .h(width),
        )
        .child(
            resize_edge(E::Bottom, ud)
                .bottom(0.0)
                .left(corner)
                .right(corner)
                .h(width),
        )
        .child(
            resize_edge(E::Left, lr)
                .left(0.0)
                .top(corner)
                .bottom(corner)
                .w(width),
        )
        .child(
            resize_edge(E::Right, lr)
                .right(0.0)
                .top(corner)
                .bottom(corner)
                .w(width),
        )
        .child(resize_edge(E::TopLeft, ud).top(0.0).left(0.0).size(corner))
        .child(
            resize_edge(E::TopRight, ud)
                .top(0.0)
                .right(0.0)
                .size(corner),
        )
        .child(
            resize_edge(E::BottomLeft, ud)
                .bottom(0.0)
                .left(0.0)
                .size(corner),
        )
        .child(
            resize_edge(E::BottomRight, ud)
                .bottom(0.0)
                .right(0.0)
                .size(corner),
        )
}

/// A faint ring and an arc of 100° on it turning once in 850 ms, `size` across, centred at `c`,
/// as it stands at `now` (the platform's clock). With animations off it stands still.
pub fn paint_spinner(w: &mut Window, c: Point, size: f32, color: Color, now: Duration) {
    let stroke_width = (size / 9.0).max(1.5);
    let r = (size - stroke_width) / 2.0;
    let mut line = StrokeStyle {
        width: stroke_width,
        ..StrokeStyle::default()
    };
    let mut ring = VectorPath::new();
    ring.add_ellipse(c, r, r);
    w.stroke_path(
        &ring,
        &PathTransform::default(),
        &line,
        color.faded_by(0.22),
    );
    let ms = if w.appearance().reduced_motion {
        0
    } else {
        now.as_millis() % 850
    };
    let from = -PI / 2.0 + ms as f64 / 850.0 * 2.0 * PI;
    let to = from + 100.0 / 180.0 * PI;
    let mut arc = VectorPath::new();
    arc.move_to(Point {
        x: c.x + r * from.cos() as f32,
        y: c.y + r * from.sin() as f32,
    });
    arc.arc_to(
        r,
        r,
        0.0,
        false,
        true,
        Point {
            x: c.x + r * to.cos() as f32,
            y: c.y + r * to.sin() as f32,
        },
    );
    line.cap = LineCap::Round;
    w.stroke_path(&arc, &PathTransform::default(), &line, color);
}
