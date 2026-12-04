//! Touch scrolling (`ui/touch.h`, `ui/touch.cpp`, docs/ATRAMENT.md "Touch"): how fast a finger
//! moved when it let go, the fling after it on the curve of Android's OverScroller, and the
//! window's gesture — slop, which container takes the drag, taps that wait, long presses, the
//! frames of a fling.
//!
//! A finger (or a pen) down: inside a container that can scroll, the press waits (`TAP_TIMEOUT`)
//! — a drag past the slop before that is a scroll the elements never hear of, a release is a tap
//! (the press and the release at once), a finger that stays gives them the press. Outside, they
//! have it at once. Past the slop the innermost container under the press that can still move in
//! the drag's direction takes the drag, latched for the rest of it. The press the elements had is
//! cancelled (a release over nothing: no click), the hover goes. The release flings with the
//! finger's velocity. A finger on a flinging container stops it and drags it on. A drag nothing
//! scrolls stays the elements'. A long press in the focused field makes the finger scroll nothing
//! more.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use atrament_base::Point;

use crate::app::{App, Subscription};
use crate::div::ScrollState;
use crate::events::{
    MouseButton, MouseDownEvent, MouseExitEvent, MouseMoveEvent, MouseUpEvent, PlatformInput,
    PointerKind,
};
use crate::platform::FlingLimits;
use crate::window::{ScrollTarget, Window};

/// A press inside a container that can scroll waits this long before the elements see it
/// (Android's tap timeout).
pub const TAP_TIMEOUT: Duration = Duration::from_millis(100);

const HORIZON: f64 = 0.100;
const ASSUME_STOPPED: f64 = 0.040;
const CAPACITY: usize = 20;

/// The velocity of a finger from its last positions: a least-squares quadratic over the last
/// 100 ms, its slope at the newest sample (Android's and Flutter's VelocityTracker), zero once
/// the finger rested 40 ms.
#[derive(Clone, Debug, Default)]
pub struct VelocityTracker {
    samples: [(f64, Point); CAPACITY],
    head: usize,
    count: usize,
}

/// The slope at t = 0 of the least-squares quadratic through (t[i], x[i]) — t in ms, ≤ 0 — or of
/// the line when a quadratic is not determined.
fn fitted_slope(t: &[f64], x: &[f64]) -> f64 {
    let (mut s0, mut s1, mut s2, mut s3, mut s4, mut q0, mut q1, mut q2) =
        (0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
    for (&ti, &xi) in t.iter().zip(x) {
        let t2 = ti * ti;
        s0 += 1.0;
        s1 += ti;
        s2 += t2;
        s3 += t2 * ti;
        s4 += t2 * t2;
        q0 += xi;
        q1 += xi * ti;
        q2 += xi * t2;
    }
    if t.len() >= 3 {
        let det = s0 * (s2 * s4 - s3 * s3) - s1 * (s1 * s4 - s3 * s2) + s2 * (s1 * s3 - s2 * s2);
        if det.abs() > 1e-9 * s0 * s2 * s4 {
            let d1 = s0 * (q1 * s4 - s3 * q2) - q0 * (s1 * s4 - s3 * s2) + s2 * (s1 * q2 - q1 * s2);
            return d1 / det;
        }
    }
    let den = s0 * s2 - s1 * s1;
    if den.abs() < 1e-9 {
        return 0.0;
    }
    (s0 * q1 - s1 * q0) / den
}

impl VelocityTracker {
    pub fn reset(&mut self) {
        self.count = 0;
    }
    pub fn count(&self) -> usize {
        self.count
    }
    fn at(&self, i: usize) -> (f64, Point) {
        self.samples[(self.head + CAPACITY - 1 - i) % CAPACITY]
    }
    /// A position at `seconds` (any epoch; samples come in time order).
    pub fn add(&mut self, seconds: f64, position: Point) {
        self.samples[self.head] = (seconds, position);
        self.head = (self.head + 1) % CAPACITY;
        self.count = (self.count + 1).min(CAPACITY);
    }
    /// px/s at the newest sample.
    pub fn velocity(&self) -> Point {
        if self.count < 2 {
            return Point::default();
        }
        let newest = self.at(0);
        let (mut t, mut x, mut y) = (Vec::new(), Vec::new(), Vec::new());
        for i in 0..self.count {
            let s = self.at(i);
            if newest.0 - s.0 > HORIZON {
                break;
            }
            if i > 0 && self.at(i - 1).0 - s.0 > ASSUME_STOPPED {
                break;
            }
            t.push((s.0 - newest.0) * 1000.0);
            x.push((s.1.x - newest.1.x) as f64);
            y.push((s.1.y - newest.1.y) as f64);
        }
        if t.len() < 2 {
            return Point::default();
        }
        Point {
            x: (fitted_slope(&t, &x) * 1000.0) as f32,
            y: (fitted_slope(&t, &y) * 1000.0) as f32,
        }
    }
    /// The velocity when the finger lifts at `seconds`: zero if it rested since the last move.
    pub fn velocity_at_release(&self, seconds: f64) -> Point {
        if self.count == 0 || seconds - self.at(0).0 > ASSUME_STOPPED {
            return Point::default();
        }
        self.velocity()
    }
}

const INFLEXION: f64 = 0.35;
const START_TENSION: f64 = 0.5;
const END_TENSION: f64 = 1.0;
const P1: f64 = START_TENSION * INFLEXION;
const P2: f64 = 1.0 - END_TENSION * (1.0 - INFLEXION);
const DECELERATION_RATE: f64 = 2.358201815;
const FRICTION: f64 = 0.015;
const PHYSICAL_COEFF: f64 = 9.80665 * 39.37 * 160.0 * 0.84;

fn bezier(s: f64, c1: f64, c2: f64) -> f64 {
    let r = 1.0 - s;
    3.0 * r * s * (r * c1 + s * c2) + s * s * s
}

fn bezier_slope(s: f64, c1: f64, c2: f64) -> f64 {
    let r = 1.0 - s;
    3.0 * r * r * c1 + 6.0 * r * s * (c2 - c1) + 3.0 * s * s * (1.0 - c2)
}

fn parameter_at(u: f64) -> f64 {
    let (mut lo, mut hi) = (0.0, 1.0);
    for _ in 0..40 {
        let mid = (lo + hi) / 2.0;
        if bezier(mid, P1, P2) < u {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    (lo + hi) / 2.0
}

/// One axis of a fling (Android's OverScroller.SplineOverScroller): the release velocity gives a
/// distance and a duration, the position follows Android's spline down to rest.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FlingCurve {
    velocity: f32,
    distance: f32,
    duration: f64,
}

impl FlingCurve {
    /// px/s, signed; slower than the limits' minimum gives no fling, faster than their maximum
    /// flings as the maximum does.
    pub fn new(velocity: f32, limits: FlingLimits) -> FlingCurve {
        let speed = velocity.abs().min(limits.max_velocity);
        if !(speed >= limits.min_velocity) {
            return FlingCurve::default();
        }
        let sign = if velocity < 0.0 { -1.0 } else { 1.0 };
        let l = (INFLEXION * speed as f64 / (FRICTION * PHYSICAL_COEFF)).ln();
        FlingCurve {
            duration: (l / (DECELERATION_RATE - 1.0)).exp(),
            distance: sign
                * (FRICTION
                    * PHYSICAL_COEFF
                    * (DECELERATION_RATE / (DECELERATION_RATE - 1.0) * l).exp())
                    as f32,
            velocity: sign * speed,
        }
    }
    pub fn is_empty(&self) -> bool {
        self.duration <= 0.0
    }
    /// Signed px.
    pub fn distance(&self) -> f32 {
        self.distance
    }
    /// Seconds.
    pub fn duration(&self) -> f64 {
        self.duration
    }
    /// The signed distance travelled after `seconds`.
    pub fn position_at(&self, seconds: f64) -> f32 {
        if self.is_empty() || seconds <= 0.0 {
            return 0.0;
        }
        if seconds >= self.duration {
            return self.distance;
        }
        let s = parameter_at(seconds / self.duration);
        (self.distance as f64 * bezier(s, START_TENSION, 1.0)) as f32
    }
    /// px/s after `seconds`.
    pub fn velocity_at(&self, seconds: f64) -> f32 {
        if self.is_empty() || seconds >= self.duration {
            return 0.0;
        }
        if seconds <= 0.0 {
            return self.velocity;
        }
        let s = parameter_at(seconds / self.duration);
        let dt = bezier_slope(s, P1, P2);
        if dt <= 0.0 {
            return 0.0;
        }
        (bezier_slope(s, START_TENSION, 1.0) / dt * self.distance as f64 / self.duration) as f32
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum TouchPhaseState {
    #[default]
    None,
    /// Down inside a container that can scroll: the elements do not have the press yet.
    Waiting,
    /// The elements have the press; a drag past the slop may still scroll.
    Pressed,
    /// The drag scrolls `target`; the elements' press was cancelled (or never given).
    Scrolling,
    /// A long press in the focused field: it selects, the finger scrolls nothing.
    Held,
    /// An element took the long press: its press was cancelled, nothing scrolls.
    LongPressed,
    /// claim_touch_drag() or drag_after_long_press(): the elements' drag, nothing scrolls.
    Claimed,
}

#[derive(Default)]
pub(crate) struct TouchGesture {
    pub phase: TouchPhaseState,
    pub down: MouseDownEvent,
    pub last: Point,
    pub decided: bool,
    pub scroll_only: bool,
    pub target: Option<Rc<RefCell<ScrollState>>>,
    pub x: bool,
    pub y: bool,
    pub velocity: VelocityTracker,
    pub press_timer: Option<Subscription>,
    pub long_press_timer: Option<Subscription>,
}

#[derive(Default)]
pub(crate) struct Fling {
    pub active: bool,
    pub target: Option<Rc<RefCell<ScrollState>>>,
    pub x: FlingCurve,
    pub y: FlingCurve,
    pub start: Duration,
    pub travelled: Point,
    pub frames: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TouchTraceKind {
    Scroll,
    Release,
    FlingEnd,
}

/// What a finger did, for diagnosis.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TouchTrace {
    pub kind: TouchTraceKind,
    pub position: Point,
    pub offset: Point,
    /// Release: the finger's, px/s.
    pub velocity: Point,
    /// Release: the fling's (zero: no fling).
    pub distance: Point,
    /// Release: the fling's duration; FlingEnd: how long it ran.
    pub seconds: f64,
    pub frames: u32,
}

/// Less is no room to scroll.
const SCROLL_EPSILON: f32 = 0.5;

impl Window {
    pub(crate) fn is_touch_input(&self, input: &PlatformInput) -> bool {
        match input {
            PlatformInput::MouseDown(d) => {
                d.pointer != PointerKind::Mouse && d.button == MouseButton::Left
            }
            PlatformInput::MouseUp(u) => {
                u.pointer != PointerKind::Mouse && u.button == MouseButton::Left
            }
            // A finger is over nothing unless it touches; a pen above the screen hovers as a
            // mouse does.
            PlatformInput::MouseMove(m) => {
                m.pointer == PointerKind::Touch
                    || (m.pointer == PointerKind::Pen && self.touch.phase != TouchPhaseState::None)
            }
            _ => false,
        }
    }

    pub(crate) fn dispatch_touch(&mut self, input: &PlatformInput, cx: &mut App) -> bool {
        match input {
            PlatformInput::MouseDown(d) => self.touch_down(d, cx),
            PlatformInput::MouseMove(m) => self.touch_move(m, cx),
            PlatformInput::MouseUp(u) => self.touch_up(u, cx),
            _ => false,
        }
    }

    fn touch_seconds(&self, time: Duration, cx: &App) -> f64 {
        if !time.is_zero() {
            time.as_secs_f64()
        } else {
            cx.platform().now().as_secs_f64()
        }
    }

    /// The containers under a point that a finger could scroll, topmost (innermost) first.
    fn scroll_targets_at(&self, position: Point, cx: &App) -> Vec<ScrollTarget> {
        let f = self.rendered();
        let mut out = Vec::new();
        for h in Window::hits_at(f, position, cx.platform().minimum_hit_size()) {
            out.extend(f.scroll_targets.iter().filter(|t| t.hitbox == h).cloned());
        }
        out
    }

    /// Still in the frame on screen: element state of a container not drawn any more is gone.
    fn live_scroll_target(
        &self,
        state: &Option<Rc<RefCell<ScrollState>>>,
    ) -> Option<Rc<RefCell<ScrollState>>> {
        let s = state.as_ref()?;
        self.rendered()
            .scroll_targets
            .iter()
            .any(|t| Rc::ptr_eq(&t.state, s))
            .then(|| s.clone())
    }

    fn touch_timer(
        &mut self,
        delay: Duration,
        cx: &mut App,
        f: fn(&mut Window, &mut App),
    ) -> Subscription {
        let id = self.id;
        cx.set_timeout(delay, move |app| {
            app.update_window(id, f);
        })
    }

    fn touch_down(&mut self, down: &MouseDownEvent, cx: &mut App) -> bool {
        if self.touch.phase != TouchPhaseState::None {
            // A press without the release before it (the platform lost one): that one ends here.
            self.cancel_touch_press(cx);
            self.end_touch();
        }
        let seconds = self.touch_seconds(down.time, cx);
        if !down.scroll_only && self.touch_drag_claimed_at(down.position, cx) {
            self.stop_fling(cx);
            self.touch.down = down.clone();
            self.touch.last = down.position;
            self.touch.velocity.add(seconds, down.position);
            self.touch_scrolled = false;
            self.touch.phase = TouchPhaseState::Claimed;
            self.touch.decided = true;
            self.dispatch_mouse(&PlatformInput::MouseDown(down.clone()), cx);
            return true;
        }
        let mut caught = None;
        if self.fling.active {
            let flung = self.live_scroll_target(&self.fling.target);
            if let Some(flung) = &flung {
                caught = self
                    .scroll_targets_at(down.position, cx)
                    .into_iter()
                    .find(|t| Rc::ptr_eq(&t.state, flung));
            }
            self.stop_fling(cx);
        }
        self.touch.down = down.clone();
        self.touch.last = down.position;
        self.touch.velocity.add(seconds, down.position);
        self.touch_scrolled = false;
        if let Some(t) = caught {
            self.touch.phase = TouchPhaseState::Scrolling;
            self.touch.decided = true;
            self.touch.target = Some(t.state);
            self.touch.x = t.x;
            self.touch.y = t.y;
            self.touch_scrolled = true;
            return true;
        }
        let scrollable = self.scroll_targets_at(down.position, cx).iter().any(|t| {
            let max = t.state.borrow().max_offset();
            (t.x && max.x > SCROLL_EPSILON) || (t.y && max.y > SCROLL_EPSILON)
        });
        if down.scroll_only {
            if !scrollable {
                self.end_touch();
                return false;
            }
            self.touch.phase = TouchPhaseState::Waiting;
            self.touch.scroll_only = true;
            return true;
        }
        let long = cx.platform().long_press_interval();
        self.touch.long_press_timer =
            Some(self.touch_timer(long, cx, |w, cx| w.touch_long_pressed(cx)));
        if scrollable {
            self.touch.phase = TouchPhaseState::Waiting;
            self.touch.press_timer =
                Some(self.touch_timer(TAP_TIMEOUT, cx, |w, cx| w.deliver_touch_press(cx)));
            return true;
        }
        self.touch.phase = TouchPhaseState::Pressed;
        self.dispatch_mouse(&PlatformInput::MouseDown(down.clone()), cx);
        true
    }

    fn deliver_touch_press(&mut self, cx: &mut App) {
        if self.touch.phase != TouchPhaseState::Waiting || self.touch.scroll_only {
            return;
        }
        self.touch.phase = TouchPhaseState::Pressed;
        self.touch.press_timer = None;
        self.reset_default_prevented();
        let down = self.touch.down.clone();
        self.dispatch_mouse(&PlatformInput::MouseDown(down), cx);
    }

    fn touch_long_pressed(&mut self, cx: &mut App) {
        if self.touch.phase != TouchPhaseState::Waiting
            && self.touch.phase != TouchPhaseState::Pressed
        {
            return;
        }
        self.deliver_touch_press(cx);
        // Android's input context selects the word under a long press in the focused field: the
        // finger moving on must not scroll the selection away.
        let field = self
            .input_handler()
            .and_then(|h| h.borrow_mut().input_bounds(cx));
        let at = self.touch.down.position;
        let in_field = field.is_some_and(|f| f.contains(at));
        let inside_field = |w: &Window, hitbox| {
            let b = w.hitbox_bounds(hitbox);
            field.is_some_and(|f| {
                b.left() >= f.left() - 0.5
                    && b.right() <= f.right() + 0.5
                    && b.top() >= f.top() - 0.5
                    && b.bottom() <= f.bottom() + 0.5
            })
        };
        let listeners = self.rendered().long_press_listeners.clone();
        let object_held = in_field
            && listeners
                .iter()
                .any(|(h, _)| self.is_hovered(*h) && inside_field(self, *h));
        if in_field && !object_held {
            self.touch.phase = TouchPhaseState::Held;
            self.touch.decided = true;
            return;
        }
        // An element's own long press: the topmost under the finger.
        for (h, l) in listeners.iter().rev() {
            if !self.is_hovered(*h) || (in_field && !inside_field(self, *h)) {
                continue;
            }
            self.cancel_touch_press(cx);
            self.touch.phase = TouchPhaseState::LongPressed;
            self.touch.decided = true;
            self.touch.press_timer = None;
            l(at, self, cx);
            return;
        }
    }

    /// From a long-press listener: the finger goes on as a drag of the elements'.
    pub fn drag_after_long_press(&mut self) {
        if self.touch.phase == TouchPhaseState::LongPressed {
            self.touch.phase = TouchPhaseState::Claimed;
        }
    }

    /// A press at `position` would be claimed (on the frame on screen).
    pub fn touch_drag_claimed_at(&self, position: Point, cx: &App) -> bool {
        let f = self.rendered();
        !f.touch_drag_claims.is_empty()
            && Window::hits_at(f, position, cx.platform().minimum_hit_size())
                .iter()
                .any(|h| f.touch_drag_claims.contains(h))
    }

    fn touch_move(&mut self, m: &MouseMoveEvent, cx: &mut App) -> bool {
        if self.touch.phase == TouchPhaseState::None {
            return false;
        }
        let previous = self.touch.last;
        self.touch.last = m.position;
        let seconds = self.touch_seconds(m.time, cx);
        self.touch.velocity.add(seconds, m.position);
        match self.touch.phase {
            TouchPhaseState::Scrolling => {
                // The content follows the finger, 1:1.
                if let Some(st) = self.live_scroll_target(&self.touch.target) {
                    let mut d = previous - m.position;
                    if !self.touch.x {
                        d.x = 0.0;
                    }
                    if !self.touch.y {
                        d.y = 0.0;
                    }
                    if st.borrow_mut().scroll_by(d) {
                        self.refresh();
                    }
                }
                return true;
            }
            TouchPhaseState::Held | TouchPhaseState::Claimed => {
                return self.dispatch_mouse(&PlatformInput::MouseMove(m.clone()), cx);
            }
            TouchPhaseState::LongPressed => return true,
            _ => {}
        }
        if !self.touch.decided {
            let dragged = m.position - self.touch.down.position;
            if dragged.x.abs().max(dragged.y.abs()) > cx.platform().touch_slop() {
                self.touch.decided = true;
                if self.begin_touch_scroll(dragged, cx) {
                    return true;
                }
                if self.touch.scroll_only {
                    self.end_touch();
                    return false;
                }
                self.deliver_touch_press(cx);
            }
        }
        if self.touch.phase == TouchPhaseState::Waiting {
            return true;
        }
        self.dispatch_mouse(&PlatformInput::MouseMove(m.clone()), cx)
    }

    fn begin_touch_scroll(&mut self, dragged: Point, cx: &mut App) -> bool {
        let vertical = dragged.y.abs() >= dragged.x.abs();
        for t in self.scroll_targets_at(self.touch.down.position, cx) {
            let (offset, max) = {
                let s = t.state.borrow();
                (s.offset, s.max_offset())
            };
            // The content moves against the finger: a finger going up scrolls towards the end.
            let takes = if vertical {
                t.y && if dragged.y < 0.0 {
                    max.y - offset.y > SCROLL_EPSILON
                } else {
                    offset.y > SCROLL_EPSILON
                }
            } else {
                t.x && if dragged.x < 0.0 {
                    max.x - offset.x > SCROLL_EPSILON
                } else {
                    offset.x > SCROLL_EPSILON
                }
            };
            if !takes {
                continue;
            }
            self.cancel_touch_press(cx);
            self.touch.phase = TouchPhaseState::Scrolling;
            self.touch.target = Some(t.state.clone());
            self.touch.x = t.x;
            self.touch.y = t.y;
            self.touch.press_timer = None;
            self.touch.long_press_timer = None;
            self.touch_scrolled = true;
            self.touch_hover_off(cx);
            // From where the drag passed the slop on: the content does not jump by the slop.
            let slop = cx.platform().touch_slop();
            let travelled = dragged.x.abs().max(dragged.y.abs());
            let mut d = dragged * (-(travelled - slop) / travelled);
            if !t.x {
                d.x = 0.0;
            }
            if !t.y {
                d.y = 0.0;
            }
            if t.state.borrow_mut().scroll_by(d) {
                self.refresh();
            }
            let offset = t.state.borrow().offset;
            let last = self.touch.last;
            if let Some(trace) = &mut self.touch_trace {
                trace(&TouchTrace {
                    kind: TouchTraceKind::Scroll,
                    position: last,
                    offset,
                    velocity: Point::default(),
                    distance: Point::default(),
                    seconds: 0.0,
                    frames: 0,
                });
            }
            return true;
        }
        false
    }

    fn cancel_touch_press(&mut self, cx: &mut App) {
        // Waiting: the elements never had the press.
        if !matches!(
            self.touch.phase,
            TouchPhaseState::Pressed | TouchPhaseState::Held | TouchPhaseState::Claimed
        ) {
            return;
        }
        let cancel = MouseUpEvent {
            position: self.touch.last,
            modifiers: self.touch.down.modifiers,
            pointer: self.touch.down.pointer,
            cancelled: true,
            ..Default::default()
        };
        self.reset_default_prevented();
        self.dispatch_mouse(&PlatformInput::MouseUp(cancel), cx);
    }

    fn touch_hover_off(&mut self, cx: &mut App) {
        // A finger is over nothing once it scrolls or lifts.
        self.reset_default_prevented();
        let exit = MouseExitEvent {
            position: self.touch.last,
            modifiers: self.modifiers,
        };
        self.dispatch_mouse(&PlatformInput::MouseExit(exit), cx);
    }

    fn end_touch(&mut self) {
        self.touch = TouchGesture::default();
    }

    fn touch_up(&mut self, up: &MouseUpEvent, cx: &mut App) -> bool {
        if self.touch.phase == TouchPhaseState::None {
            return false;
        }
        if self.touch.scroll_only && self.touch.phase != TouchPhaseState::Scrolling {
            self.end_touch();
            return true;
        }
        self.touch.press_timer = None;
        self.touch.long_press_timer = None;
        let t = self.touch_seconds(up.time, cx);
        let previous = self.touch.last;
        if up.position != previous {
            self.touch.velocity.add(t, up.position);
        }
        self.touch.last = up.position;
        if up.cancelled {
            self.cancel_touch_press(cx);
        } else if self.touch.phase == TouchPhaseState::LongPressed {
            // The long press was the gesture: its release clicks nothing.
        } else if self.touch.phase == TouchPhaseState::Claimed {
            self.reset_default_prevented();
            self.dispatch_mouse(&PlatformInput::MouseUp(up.clone()), cx);
        } else if self.touch.phase == TouchPhaseState::Scrolling {
            if let Some(st) = self.live_scroll_target(&self.touch.target) {
                let mut d = previous - up.position;
                if !self.touch.x {
                    d.x = 0.0;
                }
                if !self.touch.y {
                    d.y = 0.0;
                }
                if st.borrow_mut().scroll_by(d) {
                    self.refresh();
                }
                let v = self.touch.velocity.velocity_at_release(t);
                let (x, y) = (self.touch.x, self.touch.y);
                self.start_fling(st.clone(), x, y, -v, cx);
                if self.touch_trace.is_some() {
                    let mut trace = TouchTrace {
                        kind: TouchTraceKind::Release,
                        position: up.position,
                        offset: st.borrow().offset,
                        velocity: v,
                        distance: Point::default(),
                        seconds: 0.0,
                        frames: 0,
                    };
                    if self.fling.active {
                        trace.distance = Point {
                            x: self.fling.x.distance(),
                            y: self.fling.y.distance(),
                        };
                        trace.seconds = self.fling.x.duration().max(self.fling.y.duration());
                    }
                    if let Some(f) = &mut self.touch_trace {
                        f(&trace);
                    }
                }
            }
        } else {
            if self.touch.phase == TouchPhaseState::Waiting {
                // A tap: the press and the release at once.
                self.touch.phase = TouchPhaseState::Pressed;
                self.reset_default_prevented();
                let down = self.touch.down.clone();
                self.dispatch_mouse(&PlatformInput::MouseDown(down), cx);
            }
            self.reset_default_prevented();
            self.dispatch_mouse(&PlatformInput::MouseUp(up.clone()), cx);
        }
        self.touch_hover_off(cx);
        self.end_touch();
        true
    }

    fn start_fling(
        &mut self,
        state: Rc<RefCell<ScrollState>>,
        x: bool,
        y: bool,
        velocity: Point,
        cx: &mut App,
    ) {
        self.fling = Fling::default();
        let limits = cx.platform().fling_limits();
        let fx = if x {
            FlingCurve::new(velocity.x, limits)
        } else {
            FlingCurve::default()
        };
        let fy = if y {
            FlingCurve::new(velocity.y, limits)
        } else {
            FlingCurve::default()
        };
        if fx.is_empty() && fy.is_empty() {
            return;
        }
        self.fling = Fling {
            active: true,
            target: Some(state),
            x: fx,
            y: fy,
            start: cx.platform().now(),
            travelled: Point::default(),
            frames: 0,
        };
        // Animations off: the next frame, asked for now, ends it where it goes.
        if self.appearance.reduced_motion {
            self.refresh();
        } else if let Some(p) = &mut self.platform {
            p.request_animation_frame();
        }
    }

    pub fn stop_fling(&mut self, cx: &mut App) {
        if self.fling.active && self.touch_trace.is_some() {
            let offset = self
                .live_scroll_target(&self.fling.target)
                .map_or(Point::default(), |s| s.borrow().offset);
            let ran = (cx.platform().now().saturating_sub(self.fling.start)).as_secs_f64();
            let trace = TouchTrace {
                kind: TouchTraceKind::FlingEnd,
                position: self.touch.last,
                offset,
                velocity: Point::default(),
                distance: Point::default(),
                seconds: ran,
                frames: self.fling.frames,
            };
            if let Some(f) = &mut self.touch_trace {
                f(&trace);
            }
        }
        self.fling = Fling::default();
    }

    pub(crate) fn step_fling(&mut self, cx: &mut App) {
        let Some(st) = self.live_scroll_target(&self.fling.target) else {
            self.stop_fling(cx);
            return;
        };
        let mut t = cx
            .platform()
            .now()
            .saturating_sub(self.fling.start)
            .as_secs_f64();
        // Animations off: no glide — at once where the fling stops.
        if self.appearance.reduced_motion {
            t = self.fling.x.duration().max(self.fling.y.duration());
        }
        let want = Point {
            x: self.fling.x.position_at(t),
            y: self.fling.y.position_at(t),
        };
        let delta = want - self.fling.travelled;
        let applied = {
            let mut s = st.borrow_mut();
            let before = s.offset;
            s.scroll_by(delta);
            s.offset - before
        };
        self.fling.travelled = want;
        self.fling.frames += 1;
        // An edge stops it on its axis: no bounce.
        if (applied.x - delta.x).abs() > 0.01 {
            self.fling.x = FlingCurve::default();
        }
        if (applied.y - delta.y).abs() > 0.01 {
            self.fling.y = FlingCurve::default();
        }
        let running = (!self.fling.x.is_empty() && t < self.fling.x.duration())
            || (!self.fling.y.is_empty() && t < self.fling.y.duration());
        if !running {
            self.stop_fling(cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn velocity_tracker() {
        // tst_atrament_touch velocityTracker: a steady 1000 px/s, then a rest.
        let mut v = VelocityTracker::default();
        for i in 0..10 {
            v.add(
                i as f64 * 0.008,
                Point {
                    x: 0.0,
                    y: i as f32 * 8.0,
                },
            );
        }
        let vel = v.velocity();
        assert!((vel.y - 1000.0).abs() < 1.0, "{vel:?}");
        assert!(vel.x.abs() < 1e-3);
        assert_eq!(v.velocity_at_release(0.072 + 0.050), Point::default());
        assert!((v.velocity_at_release(0.080).y - 1000.0).abs() < 1.0);
        // Accelerating: the slope at the newest sample, above the mean.
        let mut a = VelocityTracker::default();
        for i in 0..8 {
            let t = i as f64 * 0.010;
            a.add(
                t,
                Point {
                    x: (5000.0 * t * t) as f32,
                    y: 0.0,
                },
            );
        }
        assert!((a.velocity().x - 700.0).abs() < 5.0, "{:?}", a.velocity());
    }

    #[test]
    fn fling_curve() {
        let limits = FlingLimits::default();
        assert!(FlingCurve::new(10.0, limits).is_empty());
        let f = FlingCurve::new(2000.0, limits);
        assert!(!f.is_empty());
        assert!(f.distance() > 0.0 && f.duration() > 0.3 && f.duration() < 3.0);
        assert_eq!(f.position_at(0.0), 0.0);
        assert_eq!(f.position_at(f.duration()), f.distance());
        assert_eq!(f.velocity_at(0.0), 2000.0);
        let mut last = 0.0;
        for i in 1..=20 {
            let p = f.position_at(f.duration() * i as f64 / 20.0);
            assert!(p >= last);
            last = p;
        }
        let back = FlingCurve::new(-2000.0, limits);
        assert_eq!(back.distance(), -f.distance());
        // Faster than the maximum: as the maximum.
        assert_eq!(
            FlingCurve::new(1e6, limits).distance(),
            FlingCurve::new(8000.0, limits).distance()
        );
        // A harder flick goes further than in proportion.
        assert!(FlingCurve::new(4000.0, limits).distance() > 2.0 * f.distance());
    }
}
