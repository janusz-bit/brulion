//! The test platform (`ui/testplatform.h`, docs/ATRAMENT.md "Testing"): windows without a screen,
//! a virtual clock, input made up in process, frames rendered by the CPU renderer. Deterministic:
//! nothing depends on wall-clock time or on another thread.
//!
//! ```ignore
//! let platform = TestPlatform::new();
//! let mut app = App::new(platform.clone(), fonts);
//! let counter = app.new_entity(|_| Counter::default());
//! let tw = platform.open_window(&mut app, size(400.0, 300.0), 1.0, counter.view());
//! tw.simulate_click(&mut app, pt(20.0, 20.0));      // dispatches, then draws if asked for
//! assert_eq!(tw.pixel(20, 20), …);
//! tw.simulate_touch_drag(&mut app, pt(50.0, 250.0), pt(50.0, 50.0), ms(80), 8, true);
//! tw.advance(&mut app, ms(500));                     // the fling's frames, one per 16 ms
//! ```

use std::cell::RefCell;
use std::collections::{BTreeMap, VecDeque};
use std::rc::Rc;
use std::time::Duration;

use atrament_base::{Edges, Pixel, Point, Size, WHITE};
use atrament_raster::{RasterRenderer, RasterTarget};
use atrament_scene::{Atlas, Scene};

use crate::accessibility::{AccessibilityEvent, AccessibilityTree};
use crate::app::{AnyView, App, WindowId};
use crate::events::{
    KeyDownEvent, KeyUpEvent, Keystroke, Modifiers, MouseButton, MouseDownEvent, MouseExitEvent,
    MouseMoveEvent, MouseUpEvent, PinchEvent, PlatformInput, PointerKind, ScrollWheelEvent,
    TouchPhase,
};
use crate::platform::{
    Appearance, CursorStyle, Decorations, DragData, DragOffer, DropAction, DropActions,
    FlingLimits, Platform, PlatformWindow, ResizeEdge, ShareRequest, TaskId, TitleBarButtons,
};

pub fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

#[derive(Debug, Default)]
struct PlatformState {
    now: Duration,
    tasks: VecDeque<TaskId>,
    /// (due, task) → task.
    timers: BTreeMap<(Duration, TaskId), ()>,
    clipboard: Option<String>,
    primary: Option<String>,
    minimum_hit_size: f32,
    fling_limits: FlingLimits,
    shares: Vec<ShareRequest>,
    share_sheet: bool,
    opened_urls: Vec<String>,
    opens_urls: bool,
}

/// The platform of tests: a virtual clock, tasks run when asked, the clipboard in memory.
#[derive(Debug)]
pub struct TestPlatform {
    state: RefCell<PlatformState>,
}

impl TestPlatform {
    pub fn new() -> Rc<TestPlatform> {
        Rc::new(TestPlatform {
            state: RefCell::new(PlatformState {
                share_sheet: true,
                opens_urls: true,
                ..Default::default()
            }),
        })
    }

    /// A window of `size` logical px at `scale`, showing `root`; drawn once before it returns.
    pub fn open_window(
        self: &Rc<Self>,
        app: &mut App,
        size: Size,
        scale: f32,
        root: AnyView,
    ) -> TestWindow {
        let state = Rc::new(RefCell::new(TestWindowState {
            size,
            scale,
            active: true,
            rasterize: true,
            drag_and_drop: true,
            ..Default::default()
        }));
        let id = app.open_window(Box::new(TestPlatformWindow(state.clone())), root);
        let tw = TestWindow {
            id,
            state,
            platform: self.clone(),
        };
        tw.settle(app);
        tw
    }

    /// Runs posted tasks (and the tasks they post) without moving the clock.
    pub fn run_until_parked(&self, app: &mut App) {
        loop {
            let task = self.state.borrow_mut().tasks.pop_front();
            match task {
                Some(t) => app.run_task(t),
                None => break,
            }
        }
    }

    /// Moves the clock, running each timer when its time comes (in order).
    pub fn advance_clock(&self, app: &mut App, by: Duration) {
        let target = self.state.borrow().now + by;
        loop {
            let next = {
                let mut s = self.state.borrow_mut();
                match s.timers.keys().next().copied() {
                    Some((due, task)) if due <= target => {
                        s.timers.remove(&(due, task));
                        s.now = s.now.max(due);
                        Some(task)
                    }
                    _ => None,
                }
            };
            match next {
                Some(task) => {
                    app.run_task(task);
                    self.run_until_parked(app);
                }
                None => break,
            }
        }
        self.state.borrow_mut().now = target;
    }

    pub fn pending_timers(&self) -> usize {
        self.state.borrow().timers.len()
    }
    pub fn set_minimum_hit_size(&self, size: f32) {
        self.state.borrow_mut().minimum_hit_size = size;
    }
    pub fn set_fling_limits(&self, limits: FlingLimits) {
        self.state.borrow_mut().fling_limits = limits;
    }
    pub fn set_share_sheet(&self, available: bool) {
        self.state.borrow_mut().share_sheet = available;
    }
    pub fn last_share(&self) -> Option<ShareRequest> {
        self.state.borrow().shares.last().cloned()
    }
    pub fn opened_urls(&self) -> Vec<String> {
        self.state.borrow().opened_urls.clone()
    }
    pub fn set_opens_urls(&self, opens: bool) {
        self.state.borrow_mut().opens_urls = opens;
    }
}

impl Platform for TestPlatform {
    fn post(&self, id: TaskId) {
        self.state.borrow_mut().tasks.push_back(id);
    }
    fn post_delayed(&self, delay: Duration, id: TaskId) {
        let mut s = self.state.borrow_mut();
        let due = s.now + delay;
        s.timers.insert((due, id), ());
    }
    fn cancel(&self, id: TaskId) {
        let mut s = self.state.borrow_mut();
        s.tasks.retain(|&t| t != id);
        s.timers.retain(|&(_, t), _| t != id);
    }
    fn now(&self) -> Duration {
        self.state.borrow().now
    }
    fn write_clipboard(&self, text: &str) {
        self.state.borrow_mut().clipboard = Some(text.to_string());
    }
    fn read_clipboard(&self) -> Option<String> {
        self.state.borrow().clipboard.clone()
    }
    fn write_primary_selection(&self, text: &str) {
        self.state.borrow_mut().primary = Some(text.to_string());
    }
    fn read_primary_selection(&self) -> Option<String> {
        self.state.borrow().primary.clone()
    }
    fn minimum_hit_size(&self) -> f32 {
        self.state.borrow().minimum_hit_size
    }
    fn fling_limits(&self) -> FlingLimits {
        self.state.borrow().fling_limits
    }
    fn share(&self, request: &ShareRequest) -> bool {
        let mut s = self.state.borrow_mut();
        s.shares.push(request.clone());
        s.share_sheet
    }
    fn open_url(&self, url: &str) -> bool {
        let mut s = self.state.borrow_mut();
        s.opened_urls.push(url.to_string());
        s.opens_urls
    }
}

/// An accessibility event as the test window recorded it.
pub type RecordedAccessibilityEvent = AccessibilityEvent;

#[derive(Default)]
pub struct TestWindowState {
    pub size: Size,
    pub scale: f32,
    pub active: bool,
    pub appearance: Appearance,
    pub safe_area: Edges,
    pub decorations: Decorations,
    pub title_bar_buttons: TitleBarButtons,
    pub moves: u32,
    pub resizes: Vec<ResizeEdge>,
    pub minimizes: u32,
    pub maximized: bool,
    pub started_drags: Vec<DragData>,
    pub drag_and_drop: bool,
    pub frame_requested: bool,
    pub animation_frame_requested: bool,
    pub rasterize: bool,
    pub frames: u32,
    pub input_state_changes: u32,
    pub cursor: CursorStyle,
    pub title: String,
    pub target: RasterTarget,
    renderer: Option<RasterRenderer>,
    pub access_events: Vec<RecordedAccessibilityEvent>,
    /// Called inside accessibility_changed(), as a bridge answering a screen reader would be.
    pub on_accessibility_changed: Option<Box<dyn FnMut(&AccessibilityTree)>>,
    /// The AccessKit tree of the last change (when an adapter is attached: `accesskit.rs`).
    pub accesskit: Option<Box<dyn FnMut(&[AccessibilityEvent], &AccessibilityTree)>>,
}

impl std::fmt::Debug for TestWindowState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TestWindowState")
            .field("size", &self.size)
            .field("frames", &self.frames)
            .finish()
    }
}

struct TestPlatformWindow(Rc<RefCell<TestWindowState>>);

impl PlatformWindow for TestPlatformWindow {
    fn content_size(&self) -> Size {
        self.0.borrow().size
    }
    fn scale_factor(&self) -> f32 {
        self.0.borrow().scale
    }
    fn is_active(&self) -> bool {
        self.0.borrow().active
    }
    fn request_frame(&mut self) {
        self.0.borrow_mut().frame_requested = true;
    }
    fn request_animation_frame(&mut self) {
        self.0.borrow_mut().animation_frame_requested = true;
    }
    fn present(&mut self, scene: &Scene, atlas: &mut Atlas) {
        let mut s = self.0.borrow_mut();
        s.frames += 1;
        if !s.rasterize {
            return;
        }
        let w = (s.size.width * s.scale).ceil().max(0.0) as i32;
        let h = (s.size.height * s.scale).ceil().max(0.0) as i32;
        if s.target.width != w || s.target.height != h {
            s.target = RasterTarget::new(w, h);
        }
        let s = &mut *s;
        let renderer = s.renderer.get_or_insert_with(RasterRenderer::new);
        renderer.render_target(scene, atlas, &mut s.target, WHITE, None);
    }
    fn uses_damage(&self) -> bool {
        true
    }
    fn set_cursor(&mut self, cursor: CursorStyle) {
        self.0.borrow_mut().cursor = cursor;
    }
    fn set_title(&mut self, title: &str) {
        self.0.borrow_mut().title = title.to_string();
    }
    fn appearance(&self) -> Appearance {
        self.0.borrow().appearance
    }
    fn safe_area(&self) -> Edges {
        self.0.borrow().safe_area
    }
    fn decorations(&self) -> Decorations {
        self.0.borrow().decorations
    }
    fn start_move(&mut self) {
        self.0.borrow_mut().moves += 1;
    }
    fn start_resize(&mut self, edge: ResizeEdge) {
        self.0.borrow_mut().resizes.push(edge);
    }
    fn minimize(&mut self) {
        self.0.borrow_mut().minimizes += 1;
    }
    fn set_maximized(&mut self, on: bool) {
        // (The system's configure comes as a resize: a frame.)
        let mut s = self.0.borrow_mut();
        s.maximized = on;
        s.frame_requested = true;
    }
    fn is_maximized(&self) -> bool {
        self.0.borrow().maximized
    }
    fn title_bar_buttons(&self) -> TitleBarButtons {
        self.0.borrow().title_bar_buttons.clone()
    }
    fn start_drag(&mut self, data: &DragData, _allowed: DropActions) -> bool {
        let mut s = self.0.borrow_mut();
        s.started_drags.push(data.clone());
        s.drag_and_drop
    }
    fn input_state_changed(&mut self) {
        self.0.borrow_mut().input_state_changes += 1;
    }
    fn accessibility_changed(&mut self, events: &[AccessibilityEvent], tree: &AccessibilityTree) {
        let mut s = self.0.borrow_mut();
        s.access_events.extend_from_slice(events);
        if let Some(f) = &mut s.accesskit {
            f(events, tree);
        }
        if let Some(f) = &mut s.on_accessibility_changed {
            f(tree);
        }
    }
}

/// A test's handle on a window: its platform side (frames, pixels, the cursor) and the input it
/// makes up. Every simulated input settles afterwards: posted tasks run, asked-for frames draw.
#[derive(Clone)]
pub struct TestWindow {
    pub id: WindowId,
    state: Rc<RefCell<TestWindowState>>,
    platform: Rc<TestPlatform>,
}

impl std::fmt::Debug for TestWindow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "TestWindow({:?})", self.id)
    }
}

impl TestWindow {
    pub fn state(&self) -> std::cell::RefMut<'_, TestWindowState> {
        self.state.borrow_mut()
    }
    pub fn platform(&self) -> &Rc<TestPlatform> {
        &self.platform
    }

    /// Draws one frame now.
    pub fn draw(&self, app: &mut App) {
        self.state.borrow_mut().frame_requested = false;
        app.draw_window(self.id);
    }

    /// Runs queued tasks and draws while a frame is asked for; the number of frames drawn.
    pub fn settle(&self, app: &mut App) -> u32 {
        let mut frames = 0;
        for _ in 0..100 {
            self.platform.run_until_parked(app);
            if !self.state.borrow().frame_requested {
                break;
            }
            self.draw(app);
            frames += 1;
        }
        frames
    }

    /// Moves the virtual clock by `by` in steps of a frame (16 ms), drawing at each step what was
    /// asked for — an animation's next frame too.
    pub fn advance(&self, app: &mut App, mut by: Duration) {
        let frame = ms(16);
        while !by.is_zero() {
            let step = by.min(frame);
            self.platform.advance_clock(app, step);
            by -= step;
            {
                let mut s = self.state.borrow_mut();
                if s.animation_frame_requested {
                    s.animation_frame_requested = false;
                    s.frame_requested = true;
                }
            }
            self.settle(app);
        }
    }

    pub fn frame_requested(&self) -> bool {
        self.state.borrow().frame_requested
    }
    pub fn animation_frame_requested(&self) -> bool {
        self.state.borrow().animation_frame_requested
    }
    pub fn frames_presented(&self) -> u32 {
        self.state.borrow().frames
    }
    pub fn cursor(&self) -> CursorStyle {
        self.state.borrow().cursor
    }
    pub fn input_state_changes(&self) -> u32 {
        self.state.borrow().input_state_changes
    }
    /// Device pixels.
    pub fn pixel(&self, x: i32, y: i32) -> Pixel {
        let s = self.state.borrow();
        if x < 0 || y < 0 || x >= s.target.width || y >= s.target.height {
            return Pixel::default();
        }
        s.target.at(x, y)
    }
    pub fn image(&self) -> RasterTarget {
        self.state.borrow().target.clone()
    }
    pub fn set_rasterize(&self, on: bool) {
        self.state.borrow_mut().rasterize = on;
    }
    pub fn take_accessibility_events(&self) -> Vec<RecordedAccessibilityEvent> {
        std::mem::take(&mut self.state.borrow_mut().access_events)
    }
    pub fn started_drags(&self) -> Vec<DragData> {
        self.state.borrow().started_drags.clone()
    }
    pub fn set_drag_and_drop(&self, available: bool) {
        self.state.borrow_mut().drag_and_drop = available;
    }

    fn tell(&self, app: &mut App, f: impl FnOnce(&mut crate::window::Window, &mut App)) {
        app.update_window(self.id, f);
        self.settle(app);
    }
    pub fn resize(&self, app: &mut App, size: Size) {
        self.state.borrow_mut().size = size;
        self.tell(app, |w, _| w.resized());
    }
    pub fn set_scale_factor(&self, app: &mut App, scale: f32) {
        self.state.borrow_mut().scale = scale;
        self.tell(app, |w, _| w.resized());
    }
    pub fn set_active(&self, app: &mut App, active: bool) {
        self.state.borrow_mut().active = active;
        self.tell(app, |w, _| w.active_changed(active));
    }
    pub fn set_appearance(&self, app: &mut App, appearance: Appearance) {
        self.state.borrow_mut().appearance = appearance;
        self.tell(app, |w, _| w.appearance_changed());
    }
    pub fn set_safe_area(&self, app: &mut App, insets: Edges) {
        self.state.borrow_mut().safe_area = insets;
        self.tell(app, |w, _| w.resized());
    }

    pub fn simulate_drag_enter(&self, app: &mut App, p: Point, offer: DragOffer) -> DropAction {
        let a = app
            .update_window(self.id, |w, cx| w.drag_entered(p, offer, cx))
            .unwrap_or_default();
        self.settle(app);
        a
    }
    pub fn simulate_drag_move(&self, app: &mut App, p: Point) -> DropAction {
        let a = app
            .update_window(self.id, |w, cx| w.drag_moved(p, cx))
            .unwrap_or_default();
        self.settle(app);
        a
    }
    pub fn simulate_drag_leave(&self, app: &mut App) {
        self.tell(app, |w, _| w.drag_left());
    }
    pub fn simulate_drop(
        &self,
        app: &mut App,
        p: Point,
        data: &DragData,
        action: DropAction,
    ) -> bool {
        let taken = app
            .update_window(self.id, |w, cx| w.dropped(p, data, action, cx))
            .unwrap_or(false);
        self.settle(app);
        taken
    }
    pub fn simulate_drag_ended(&self, app: &mut App, action: DropAction) {
        self.tell(app, |w, cx| w.drag_ended(action, cx));
    }

    /// Any input as a platform gives it; settles afterwards.
    pub fn simulate_input(&self, app: &mut App, input: PlatformInput) -> bool {
        let handled = app.dispatch_input(self.id, &input);
        self.settle(app);
        handled
    }

    fn modifiers(&self) -> Modifiers {
        Modifiers::NONE
    }

    pub fn simulate_mouse_move(
        &self,
        app: &mut App,
        p: Point,
        pressed: Option<MouseButton>,
    ) -> bool {
        self.simulate_input(
            app,
            PlatformInput::MouseMove(MouseMoveEvent {
                position: p,
                pressed_button: pressed,
                modifiers: self.modifiers(),
                ..Default::default()
            }),
        )
    }
    pub fn simulate_mouse_down(
        &self,
        app: &mut App,
        p: Point,
        button: MouseButton,
        modifiers: Modifiers,
        click_count: u32,
    ) -> bool {
        self.simulate_input(
            app,
            PlatformInput::MouseDown(MouseDownEvent {
                position: p,
                button,
                modifiers,
                click_count,
                ..Default::default()
            }),
        )
    }
    pub fn simulate_mouse_up(
        &self,
        app: &mut App,
        p: Point,
        button: MouseButton,
        modifiers: Modifiers,
        click_count: u32,
    ) -> bool {
        self.simulate_input(
            app,
            PlatformInput::MouseUp(MouseUpEvent {
                position: p,
                button,
                modifiers,
                click_count,
                ..Default::default()
            }),
        )
    }
    /// Move, press and release with the left button.
    pub fn simulate_click(&self, app: &mut App, p: Point) -> bool {
        self.simulate_click_with(app, p, MouseButton::Left, Modifiers::NONE, 1)
    }
    pub fn simulate_click_with(
        &self,
        app: &mut App,
        p: Point,
        button: MouseButton,
        modifiers: Modifiers,
        click_count: u32,
    ) -> bool {
        self.simulate_mouse_move(app, p, None);
        let down = self.simulate_mouse_down(app, p, button, modifiers, click_count);
        let up = self.simulate_mouse_up(app, p, button, modifiers, click_count);
        down || up
    }
    pub fn simulate_scroll(
        &self,
        app: &mut App,
        p: Point,
        delta: Point,
        modifiers: Modifiers,
    ) -> bool {
        self.simulate_input(
            app,
            PlatformInput::ScrollWheel(ScrollWheelEvent {
                position: p,
                delta,
                modifiers,
                ..Default::default()
            }),
        )
    }
    pub fn simulate_pinch(
        &self,
        app: &mut App,
        p: Point,
        scale: f32,
        phase: TouchPhase,
        pointer: PointerKind,
    ) -> bool {
        self.simulate_input(
            app,
            PlatformInput::Pinch(PinchEvent {
                position: p,
                scale,
                phase,
                modifiers: Modifiers::NONE,
                pointer,
            }),
        )
    }
    pub fn simulate_mouse_exit(&self, app: &mut App) {
        self.simulate_input(app, PlatformInput::MouseExit(MouseExitEvent::default()));
    }

    fn clock(&self) -> Duration {
        self.platform.now()
    }
    pub fn simulate_touch_down(&self, app: &mut App, p: Point, pointer: PointerKind) -> bool {
        self.simulate_input(
            app,
            PlatformInput::MouseDown(MouseDownEvent {
                position: p,
                pointer,
                time: self.clock(),
                ..Default::default()
            }),
        )
    }
    pub fn simulate_touch_move(&self, app: &mut App, p: Point, pointer: PointerKind) -> bool {
        self.simulate_input(
            app,
            PlatformInput::MouseMove(MouseMoveEvent {
                position: p,
                pressed_button: Some(MouseButton::Left),
                pointer,
                time: self.clock(),
                ..Default::default()
            }),
        )
    }
    pub fn simulate_touch_up(&self, app: &mut App, p: Point, pointer: PointerKind) -> bool {
        self.simulate_input(
            app,
            PlatformInput::MouseUp(MouseUpEvent {
                position: p,
                pointer,
                time: self.clock(),
                ..Default::default()
            }),
        )
    }
    pub fn simulate_touch_cancel(&self, app: &mut App, p: Point) -> bool {
        self.simulate_input(
            app,
            PlatformInput::MouseUp(MouseUpEvent {
                position: p,
                pointer: PointerKind::Touch,
                time: self.clock(),
                cancelled: true,
                ..Default::default()
            }),
        )
    }
    /// Down at `from`, then `steps` moves evenly to `to` over `duration` (the clock moves, frames
    /// are drawn), then up unless `release` is false.
    pub fn simulate_touch_drag(
        &self,
        app: &mut App,
        from: Point,
        to: Point,
        duration: Duration,
        steps: u32,
        release: bool,
    ) {
        let steps = steps.max(1);
        let pointer = PointerKind::Touch;
        self.simulate_touch_down(app, from, pointer);
        for i in 1..=steps {
            let at = duration * i / steps;
            let before = duration * (i - 1) / steps;
            self.advance(app, at - before);
            let f = i as f32 / steps as f32;
            self.simulate_touch_move(app, from + (to - from) * f, pointer);
        }
        if release {
            self.simulate_touch_up(app, to, pointer);
        }
    }
    /// A finger's tap: down and up at once.
    pub fn simulate_tap(&self, app: &mut App, p: Point) -> bool {
        let down = self.simulate_touch_down(app, p, PointerKind::Touch);
        let up = self.simulate_touch_up(app, p, PointerKind::Touch);
        down || up
    }

    /// "ctrl-a backspace": a key down and up for each.
    pub fn simulate_keystrokes(&self, app: &mut App, keystrokes: &str) -> bool {
        let mut handled = false;
        for k in Keystroke::parse_sequence(keystrokes) {
            handled = self.simulate_input(
                app,
                PlatformInput::KeyDown(KeyDownEvent {
                    keystroke: k.clone(),
                    is_repeat: false,
                }),
            ) || handled;
            self.simulate_input(app, PlatformInput::KeyUp(KeyUpEvent { keystroke: k }));
        }
        handled
    }

    /// Text typed key by key (one key down per character, with it as key_char).
    pub fn simulate_typing(&self, app: &mut App, text: &str) {
        for c in text.chars() {
            let key = match c {
                ' ' => "space".to_string(),
                '\n' => "enter".to_string(),
                c => c.to_string(),
            };
            self.simulate_input(
                app,
                PlatformInput::KeyDown(KeyDownEvent {
                    keystroke: Keystroke {
                        modifiers: Modifiers::NONE,
                        key,
                        key_char: c.to_string(),
                    },
                    is_repeat: false,
                }),
            );
        }
    }

    /// Input-method composition through the focused element's input handler.
    pub fn simulate_composition(
        &self,
        app: &mut App,
        preedit: &str,
        cursor: Option<atrament_base::TextRange>,
    ) -> bool {
        let done = app
            .update_window(self.id, |w, cx| match w.input_handler() {
                Some(h) => {
                    h.borrow_mut()
                        .replace_and_mark_text(None, preedit, cursor, w, cx);
                    true
                }
                None => false,
            })
            .unwrap_or(false);
        self.settle(app);
        done
    }
    pub fn simulate_commit(&self, app: &mut App, text: &str) -> bool {
        let done = app
            .update_window(self.id, |w, cx| match w.input_handler() {
                Some(h) => {
                    h.borrow_mut().replace_text(None, text, w, cx);
                    true
                }
                None => false,
            })
            .unwrap_or(false);
        self.settle(app);
        done
    }
}
