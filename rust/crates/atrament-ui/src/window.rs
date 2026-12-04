//! A window (`ui/window.h`, docs/ATRAMENT.md "A frame"): draws its root view into a scene when
//! asked, and dispatches input to the listeners the last frame registered.
//!
//! A frame: render the root view → request layout → compute layout → prepaint (bounds, hitboxes,
//! element state) → hit test → paint (primitives, listeners) → present. Frames double-buffer:
//! input between two frames goes to the listeners of the frame on screen, kept until the next
//! frame is complete.
//!
//! Elements call the methods below during their phases; coordinates are the window's logical
//! pixels, and the scene receives device pixels (× `scale_factor()`).
//!
//! A finger's or a pen's press, drag and release go through the window's touch gesture first
//! (touch.rs): a drag past the slop scrolls the innermost container under it that can still move
//! that way, its release flings it; the elements see a tap, a press held still, or a drag nothing
//! scrolls.

use std::any::{Any, TypeId};
use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::rc::Rc;
use std::sync::Arc;
use web_time::Instant;

use atrament_base::{
    Color, Corners, Edges, HASH_SEED, Point, Rect, Size, TRANSPARENT, TextRange, hash_combine,
};
use atrament_layout::{LayoutEngine, LayoutStyle, MeasureFunction, NodeId, NodeLayout};
use atrament_scene::{
    Background, ColorSprite, ContentMask, ImageData, MonochromeSprite, PathBuilder, PathTransform,
    Picture, Primitive, Quad, Scene, Shadow, StrokeStyle, Underline, VectorIcon, VectorPath,
    fill_contours, primitive_bounds, scene_damage, stroke_contours,
};
use atrament_text::{CaretAffinity, FaceId, GlyphImage, TextLayout};

use crate::accessibility::{
    AccessNodeId, AccessibilityAction, AccessibilityActionRequest, AccessibilityEvent,
    AccessibilityNode, AccessibilityTree, Role, diff_accessibility_trees,
};
use crate::app::{AnyView, App, EntityId, FocusHandle, WindowId};
use crate::div::ScrollState;
use crate::element::{AnyElement, ElementId, IntoElement};
use crate::events::{DispatchPhase, Keystroke, MouseExitEvent, PlatformInput};
use crate::frametiming::{FrameTiming, record_frame_timing};
use crate::keymap::KeyMatch;
use crate::platform::{
    Appearance, CursorStyle, DragData, DragOffer, DropAction, InputHandler, PlatformWindow,
};
use crate::style::{
    BoxShadow, TextBackgroundExtent, TextPaintStyle, TextStyle, TextStyleRefinement,
};
use crate::touch::{Fling, TouchGesture, TouchPhaseState, TouchTrace};

/// 0: none.
pub type HitboxId = u32;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HitboxBehavior {
    /// Hit, and what is below too.
    #[default]
    Normal,
    /// Hit; nothing below it is (an opaque panel, a popup).
    BlockMouse,
}

pub type MouseListener = Rc<dyn Fn(&PlatformInput, DispatchPhase, &mut Window, &mut App)>;
pub type KeyListener = Rc<dyn Fn(&PlatformInput, DispatchPhase, &mut Window, &mut App)>;
pub type ActionListener = Rc<dyn Fn(&mut Window, &mut App)>;
pub type LongPressListener = Rc<dyn Fn(Point, &mut Window, &mut App)>;
/// What a drop at a point would do, from the offer's MIME types (None: refused).
pub type DragOverListener = Rc<dyn Fn(&DragOffer, Point, &mut Window, &mut App) -> DropAction>;
/// The drop; true when taken.
pub type DropListener = Rc<dyn Fn(&DragData, DropAction, Point, &mut Window, &mut App) -> bool>;
/// The app's drag ended with the action its target chose (None: refused or cancelled).
pub type DragEndedListener = Box<dyn FnOnce(DropAction, &mut Window, &mut App)>;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Hitbox {
    /// Clipped by the content mask.
    pub bounds: Rect,
    pub behavior: HitboxBehavior,
    pub pressable: bool,
    /// The content mask it was inserted in.
    pub mask: Rect,
    /// A press over it is the window's (false: an element that only follows the pointer).
    pub takes_press: bool,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct DispatchNode {
    pub parent: Option<usize>,
    pub focus_id: u64,
    pub key_context: String,
}

/// A container a finger can scroll.
#[derive(Clone)]
pub(crate) struct ScrollTarget {
    pub state: Rc<RefCell<ScrollState>>,
    pub hitbox: HitboxId,
    pub x: bool,
    pub y: bool,
}

#[derive(Default)]
pub(crate) struct Frame {
    pub scene: Scene,
    pub hitboxes: Vec<Hitbox>,
    /// Topmost first.
    pub hit_test: Vec<HitboxId>,
    pub cursors: Vec<(HitboxId, CursorStyle)>,
    pub mouse_listeners: Vec<MouseListener>,
    pub dispatch_nodes: Vec<DispatchNode>,
    pub key_listeners: Vec<(usize, KeyListener)>,
    pub action_listeners: Vec<(usize, String, ActionListener)>,
    pub long_press_listeners: Vec<(HitboxId, LongPressListener)>,
    pub drop_targets: Vec<(HitboxId, DragOverListener, Option<DropListener>)>,
    pub touch_drag_claims: Vec<HitboxId>,
    /// In prepaint order: outer containers first.
    pub scroll_targets: Vec<ScrollTarget>,
    pub input_focus: u64,
    pub input_handler: Option<Rc<RefCell<dyn InputHandler>>>,
    /// Sorted after the frame.
    pub views: Vec<EntityId>,
    pub accessibility: AccessibilityTree,
}

impl Frame {
    fn clear(&mut self) {
        self.scene.clear();
        self.hitboxes.clear();
        self.hit_test.clear();
        self.cursors.clear();
        self.mouse_listeners.clear();
        self.dispatch_nodes.clear();
        self.key_listeners.clear();
        self.action_listeners.clear();
        self.long_press_listeners.clear();
        self.drop_targets.clear();
        self.touch_drag_claims.clear();
        self.scroll_targets.clear();
        self.input_focus = 0;
        self.input_handler = None;
        self.views.clear();
        self.accessibility.clear();
    }
}

#[derive(Clone)]
struct ScrollFrame {
    state: Rc<RefCell<ScrollState>>,
    viewport: Rect,
    x: bool,
    y: bool,
}

/// pushAccessibilityBox()'s: the box, the depth of the node stack and the tree's size then.
#[derive(Clone, Copy)]
struct AccessibilityBox {
    bounds: Rect,
    depth: usize,
    nodes: usize,
}

/// An overlay drawn after the root (`Window::defer_draw`).
struct Deferred {
    element: AnyElement,
    origin: Point,
    priority: usize,
    parent_id: u64,
    text_style: TextStyle,
}

/// Scene statistics of the last frame, for tests.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FrameStats {
    pub primitives: usize,
    pub layout_nodes: usize,
    pub hitboxes: usize,
    /// Render, layout, prepaint and paint.
    pub build_micros: f64,
    /// The platform's present.
    pub present_micros: f64,
}

pub struct Window {
    pub(crate) id: WindowId,
    pub(crate) platform: Option<Box<dyn PlatformWindow>>,
    root: AnyView,
    frames: [Frame; 2],
    rendered_index: usize,
    building: bool,
    layout: LayoutEngine,
    viewport: Size,
    scale: f32,
    damage_viewport: Size,
    damage_scale: f32,
    pub(crate) appearance: Appearance,
    safe_area: Edges,
    pub(crate) mouse: Point,
    pub(crate) modifiers: crate::events::Modifiers,
    id_stack: Vec<u64>,
    offsets: Vec<Point>,
    masks: Vec<Rect>,
    opacity: Vec<f32>,
    text_styles: Vec<TextStyle>,
    dispatch_stack: Vec<usize>,
    scroll_frames: Vec<ScrollFrame>,
    reveal_frames: Vec<ScrollFrame>,
    reveal: Option<Rect>,
    deferred: Vec<Deferred>,
    pub(crate) touch: TouchGesture,
    pub(crate) touch_scrolled: bool,
    pub(crate) fling: Fling,
    pub(crate) touch_trace: Option<Box<dyn FnMut(&TouchTrace)>>,
    active_changed: Option<Box<dyn FnMut(bool)>>,
    states: HashMap<u64, (u64, Rc<dyn Any>)>,
    focused: u64,
    drawn_focus: u64,
    pending_keys: Vec<Keystroke>,
    frame_count: u64,
    propagate: bool,
    default_prevented: bool,
    refresh_requested: bool,
    drawing: bool,
    cursor: CursorStyle,
    stats: FrameStats,
    accessibility_enabled: bool,
    access_stack: Vec<usize>,
    access_hidden: u32,
    access_boxes: Vec<AccessibilityBox>,
    access_events: Vec<AccessibilityEvent>,
    drag_offer: Option<DragOffer>,
    drag_ended: Option<DragEndedListener>,
}

impl std::fmt::Debug for Window {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Window")
            .field("id", &self.id)
            .field("viewport", &self.viewport)
            .field("scale", &self.scale)
            .field("frames", &self.frame_count)
            .field("focused", &self.focused)
            .finish()
    }
}

fn type_key(t: TypeId) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    t.hash(&mut h);
    h.finish()
}

/// How far `p` is from `r` (0 inside it).
fn distance_to(r: Rect, p: Point) -> f32 {
    let dx = (r.left() - p.x).max(0.0).max(p.x - r.right());
    let dy = (r.top() - p.y).max(0.0).max(p.y - r.bottom());
    dx.hypot(dy)
}

/// The least scroll of each container, innermost first, that shows `target` (window coordinates).
fn reveal_in(frames: &[ScrollFrame], mut target: Rect) -> bool {
    let mut moved = false;
    for f in frames.iter().rev() {
        let vp = f.viewport;
        let mut delta = Point::default();
        if f.y {
            if target.top() < vp.top() || target.height() > vp.height() {
                delta.y = target.top() - vp.top();
            } else if target.bottom() > vp.bottom() {
                delta.y = target.bottom() - vp.bottom();
            }
        }
        if f.x {
            if target.left() < vp.left() || target.width() > vp.width() {
                delta.x = target.left() - vp.left();
            } else if target.right() > vp.right() {
                delta.x = target.right() - vp.right();
            }
        }
        let mut st = f.state.borrow_mut();
        let before = st.offset;
        st.scroll_by(delta);
        let applied = st.offset - before;
        if applied != Point::default() {
            moved = true;
        }
        target = target.translated(-applied);
    }
    moved
}

impl Window {
    pub(crate) fn new(id: WindowId, platform: Box<dyn PlatformWindow>, root: AnyView) -> Window {
        let mut w = Window {
            id,
            viewport: platform.content_size(),
            scale: platform.scale_factor().max(0.25),
            safe_area: platform.safe_area(),
            appearance: platform.appearance(),
            platform: Some(platform),
            root,
            frames: [Frame::default(), Frame::default()],
            rendered_index: 0,
            building: false,
            layout: LayoutEngine::new(),
            damage_viewport: Size::default(),
            damage_scale: 0.0,
            mouse: Point { x: -1e9, y: -1e9 },
            modifiers: Default::default(),
            id_stack: vec![HASH_SEED],
            offsets: vec![Point::default()],
            masks: Vec::new(),
            opacity: vec![1.0],
            text_styles: vec![TextStyle::default()],
            dispatch_stack: Vec::new(),
            scroll_frames: Vec::new(),
            reveal_frames: Vec::new(),
            reveal: None,
            deferred: Vec::new(),
            touch: TouchGesture::default(),
            touch_scrolled: false,
            fling: Fling::default(),
            touch_trace: None,
            active_changed: None,
            states: HashMap::new(),
            focused: 0,
            drawn_focus: 0,
            pending_keys: Vec::new(),
            frame_count: 0,
            propagate: true,
            default_prevented: false,
            refresh_requested: false,
            drawing: false,
            cursor: CursorStyle::Arrow,
            stats: FrameStats::default(),
            accessibility_enabled: false,
            access_stack: Vec::new(),
            access_hidden: 0,
            access_boxes: Vec::new(),
            access_events: Vec::new(),
            drag_offer: None,
            drag_ended: None,
        };
        w.masks = vec![Rect::from_xywh(
            0.0,
            0.0,
            w.viewport.width,
            w.viewport.height,
        )];
        w.refresh();
        w
    }

    pub fn id(&self) -> WindowId {
        self.id
    }
    pub(crate) fn root(&self) -> AnyView {
        self.root
    }
    pub fn platform_window(&mut self) -> Option<&mut (dyn PlatformWindow + 'static)> {
        self.platform.as_deref_mut()
    }
    pub fn viewport_size(&self) -> Size {
        self.viewport
    }
    pub fn scale_factor(&self) -> f32 {
        self.scale
    }
    pub fn mouse_position(&self) -> Point {
        self.mouse
    }
    pub fn modifiers(&self) -> crate::events::Modifiers {
        self.modifiers
    }
    pub fn is_active(&self) -> bool {
        self.platform.as_ref().is_some_and(|p| p.is_active())
    }
    pub fn appearance(&self) -> Appearance {
        self.appearance
    }
    pub fn safe_area(&self) -> Edges {
        self.safe_area
    }
    pub fn frame_count(&self) -> u64 {
        self.frame_count
    }
    pub fn last_frame_stats(&self) -> FrameStats {
        self.stats
    }
    /// One handler; a new one replaces it.
    pub fn on_active_changed(&mut self, handler: impl FnMut(bool) + 'static) {
        self.active_changed = Some(Box::new(handler));
    }
    pub fn set_touch_trace(&mut self, trace: impl FnMut(&TouchTrace) + 'static) {
        self.touch_trace = Some(Box::new(trace));
    }

    // --- the platform's calls (what the C++'s PlatformWindow::Callbacks do)

    /// The platform window's size, scale or safe area changed.
    pub fn resized(&mut self) {
        if let Some(p) = &self.platform {
            self.safe_area = p.safe_area();
        }
        self.refresh();
    }
    pub fn active_changed(&mut self, active: bool) {
        self.refresh();
        if let Some(h) = &mut self.active_changed {
            h(active);
        }
    }
    pub fn appearance_changed(&mut self) {
        if let Some(p) = &self.platform {
            self.appearance = p.appearance();
        }
        self.refresh();
    }

    pub(crate) fn rendered(&self) -> &Frame {
        &self.frames[self.rendered_index]
    }
    pub(crate) fn rendered_mut(&mut self) -> &mut Frame {
        &mut self.frames[self.rendered_index]
    }
    fn build(&mut self) -> Option<&mut Frame> {
        if self.building {
            Some(&mut self.frames[1 - self.rendered_index])
        } else {
            None
        }
    }
    /// The frame being built (during draw), else the one on screen.
    fn current(&self) -> &Frame {
        if self.building {
            &self.frames[1 - self.rendered_index]
        } else {
            self.rendered()
        }
    }

    /// Asks for a frame (coalesced).
    pub fn refresh(&mut self) {
        if self.platform.is_none() || (self.refresh_requested && !self.drawing) {
            return;
        }
        self.refresh_requested = true;
        if let Some(p) = &mut self.platform {
            p.request_frame();
        }
    }

    /// The scene of the frame on screen.
    pub fn scene(&self) -> &Scene {
        &self.rendered().scene
    }

    pub(crate) fn record_view(&mut self, id: EntityId) {
        if let Some(f) = self.build() {
            f.views.push(id);
        }
    }
    pub(crate) fn drew_entity(&self, id: EntityId) -> bool {
        self.rendered().views.binary_search(&id).is_ok()
    }

    /// Draws a frame now (the platform's frame callback).
    pub fn draw(&mut self, cx: &mut App) {
        if self.drawing || self.platform.is_none() {
            return;
        }
        self.refresh_requested = false;
        let started = Instant::now();
        if self.fling.active {
            self.step_fling(cx);
        }
        self.drawing = true;
        let build = 1 - self.rendered_index;
        self.frames[build].clear();
        self.building = true;
        self.frame_count += 1;
        let p = self.platform.as_ref().expect("checked above");
        self.viewport = p.content_size();
        self.scale = p.scale_factor().max(0.25);
        self.layout.clear();
        self.id_stack.clear();
        self.id_stack.push(HASH_SEED);
        self.offsets.clear();
        self.offsets.push(Point::default());
        self.masks.clear();
        self.masks.push(Rect::from_xywh(
            0.0,
            0.0,
            self.viewport.width,
            self.viewport.height,
        ));
        self.opacity.clear();
        self.opacity.push(1.0);
        self.text_styles.clear();
        self.text_styles.push(TextStyle::default());
        self.dispatch_stack.clear();
        self.scroll_frames.clear();
        self.reveal = None;
        self.frames[build]
            .dispatch_nodes
            .push(DispatchNode::default());
        self.dispatch_stack.push(0);
        cx.atlas.begin_frame();
        self.access_stack.clear();
        self.access_hidden = 0;
        let mut root = self.root.into_any();
        root.layout_as_root(self.viewport, self, cx);
        let laid_out = Instant::now();
        root.prepaint_at(Point::default(), self, cx);
        // Overlays (anchored(), tooltips) after everything: their hitboxes on top. One may defer
        // another (a menu's submenu): until none is left.
        let mut deferred = Vec::new();
        while !self.deferred.is_empty() {
            let mut batch = std::mem::take(&mut self.deferred);
            batch.sort_by_key(|d| d.priority);
            for mut d in batch {
                self.id_stack.push(d.parent_id);
                self.text_styles.push(d.text_style.clone());
                d.element.prepaint_at(d.origin, self, cx);
                self.text_styles.pop();
                self.id_stack.pop();
                deferred.push(d);
            }
        }
        let mouse = self.mouse;
        let hits = Self::hits_at(&self.frames[build], mouse, cx.platform().minimum_hit_size());
        self.frames[build].hit_test = hits;
        let prepainted = Instant::now();
        if self.accessibility_enabled {
            let whole = Rect::from_xywh(0.0, 0.0, self.viewport.width, self.viewport.height);
            self.begin_accessibility_node(Role::Window, whole, 0x7769_6e64_6f77);
        }
        root.paint(self, cx);
        for d in &mut deferred {
            self.id_stack.push(d.parent_id);
            self.text_styles.push(d.text_style.clone());
            d.element.paint(self, cx);
            self.text_styles.pop();
            self.id_stack.pop();
        }
        drop(deferred);
        self.access_stack.clear();
        self.frames[build].accessibility.finish();
        self.frames[build].views.sort_unstable();
        self.rendered_index = build;
        self.drawn_focus = self.focused;
        self.building = false;
        self.drawing = false;
        if self.reveal_pending() {
            self.refresh(); // the next frame shows it
        }
        if self.fling.active
            && let Some(p) = &mut self.platform
        {
            p.request_animation_frame();
        }
        let frame = self.frame_count;
        self.states.retain(|_, (last, _)| *last == frame);
        cx.text_system().borrow_mut().end_frame();
        if self.frame_count.is_multiple_of(64) {
            cx.atlas.collect_garbage(256);
        }
        drop(root);
        self.present_frame(cx, [started, laid_out, prepainted]);
    }

    /// `phases`: when the draw started, the layout and the prepaint ended (the profiler's record).
    fn present_frame(&mut self, cx: &mut App, phases: [Instant; 3]) {
        let [started, laid_out, prepainted] = phases;
        let index = self.rendered_index;
        self.stats.primitives = self.frames[index].scene.len();
        self.stats.layout_nodes = self.layout.node_count();
        self.stats.hitboxes = self.frames[index].hitboxes.len();
        let built = Instant::now();
        self.stats.build_micros = (built - started).as_secs_f64() * 1e6;
        self.update_cursor();
        let uses_damage = self.platform.as_ref().is_some_and(|p| p.uses_damage());
        if uses_damage {
            let same = self.damage_scale == self.scale && self.damage_viewport == self.viewport;
            self.damage_scale = self.scale;
            self.damage_viewport = self.viewport;
            let damage = if same {
                Some(scene_damage(
                    &self.frames[1 - index].scene,
                    &self.frames[index].scene,
                ))
            } else {
                None
            };
            self.frames[index].scene.set_damage(damage);
        }
        if let Some(p) = &mut self.platform {
            p.present(&self.frames[index].scene, &mut cx.atlas);
        }
        let presented = Instant::now();
        self.stats.present_micros = (presented - built).as_secs_f64() * 1e6;
        // The profiler's record (frametiming.rs; it keeps it while tracing is on).
        record_frame_timing(FrameTiming {
            window: self.id,
            frame: self.frame_count,
            start: started,
            laid_out,
            prepainted,
            painted: built,
            present_start: built,
            present_end: presented,
            primitives: self.frames[index].scene.len(),
        });
        if let Some(p) = &mut self.platform {
            p.input_state_changed();
        }
        if self.accessibility_enabled {
            let (before, after) = if index == 0 {
                let (a, b) = self.frames.split_at(1);
                (&b[0], &a[0])
            } else {
                let (a, b) = self.frames.split_at(1);
                (&a[0], &b[0])
            };
            diff_accessibility_trees(
                &before.accessibility,
                &after.accessibility,
                &mut self.access_events,
            );
            if !self.access_events.is_empty() {
                // A bridge answering questions in the call must not start a frame inside this one.
                self.drawing = true;
                if let Some(p) = &mut self.platform {
                    p.accessibility_changed(&self.access_events, &self.frames[index].accessibility);
                }
                self.drawing = false;
            }
        }
    }

    // --- accessibility

    pub fn accessibility_enabled(&self) -> bool {
        self.accessibility_enabled
    }
    /// The host turns it on while an assistive technology listens: only then does a frame build
    /// its semantic tree.
    pub fn set_accessibility_enabled(&mut self, on: bool) {
        if self.accessibility_enabled != on {
            self.accessibility_enabled = on;
            self.refresh();
        }
    }
    /// The tree of the frame on screen (empty while disabled).
    pub fn accessibility_tree(&self) -> &AccessibilityTree {
        &self.rendered().accessibility
    }

    /// A node of the current element — its id is the element's path (with `key` mixed in) — and
    /// the parent of what is painted until `end_accessibility_node()`. None while disabled or
    /// hidden.
    pub fn begin_accessibility_node(
        &mut self,
        role: Role,
        bounds: Rect,
        key: u64,
    ) -> Option<usize> {
        if !self.accessibility_enabled || self.access_hidden > 0 || !self.building {
            return None;
        }
        let parent = self.access_stack.last().copied();
        let element = self.current_element_id();
        let mask = self.content_mask();
        let build = 1 - self.rendered_index;
        let tree = &mut self.frames[build].accessibility;
        if let Some(p) = parent.and_then(|p| tree.node_mut(p)) {
            p.adoptable = false; // the row's root made a node of its own
        }
        let mut node = AccessibilityNode::new(role);
        node.id = (if key != 0 {
            hash_combine(element, key)
        } else {
            element
        }) | 1;
        node.bounds = bounds;
        node.states.offscreen = !bounds.intersects(&mask) && role != Role::Window;
        node.name_from_content = role.takes_name_from_content();
        let index = tree.add(node, parent);
        self.access_stack.push(index);
        Some(index)
    }
    pub fn end_accessibility_node(&mut self) {
        self.access_stack.pop();
    }
    /// A node of the tree being built.
    pub fn accessibility_node_mut(&mut self, index: usize) -> Option<&mut AccessibilityNode> {
        let build = 1 - self.rendered_index;
        self.frames[build].accessibility.node_mut(index)
    }
    /// The node the current element's content belongs to (the innermost begun).
    pub fn current_accessibility_node(&self) -> Option<usize> {
        if !self.accessibility_enabled || self.access_hidden > 0 {
            return None;
        }
        self.access_stack.last().copied()
    }
    /// A list's row waiting for its root element to describe it (claimed once).
    pub fn adopt_accessibility_node(&mut self) -> Option<usize> {
        let i = self.current_accessibility_node()?;
        let n = self.accessibility_node_mut(i)?;
        if !n.adoptable {
            return None;
        }
        n.adoptable = false;
        Some(i)
    }
    /// Text of the current element: into the name of a node named by its content (a button),
    /// else a text node of its own.
    pub fn add_accessibility_text(
        &mut self,
        text: &str,
        bounds: Rect,
        layout: Option<Arc<TextLayout>>,
        styles: &[TextPaintStyle],
    ) {
        let Some(i) = self.current_accessibility_node() else {
            return;
        };
        if text.is_empty() {
            return;
        }
        let n = self.accessibility_node_mut(i).expect("current");
        n.adoptable = false;
        if n.role.takes_name_from_content() {
            if n.name_from_content {
                if !n.name.is_empty() {
                    n.name.push(' ');
                }
                n.name.push_str(text);
            }
            return;
        }
        if let Some(t) = self.begin_accessibility_node(Role::Text, bounds, 0) {
            let n = self.accessibility_node_mut(t).expect("begun");
            n.name = text.to_string();
            if layout.is_some() {
                n.text_styles = styles.to_vec();
            }
            n.text_layout = layout;
            n.text_origin = bounds.origin;
            self.end_accessibility_node();
        }
    }
    /// Nothing painted until the pop is in the tree (decoration).
    pub fn push_accessibility_hidden(&mut self) {
        if self.accessibility_enabled {
            self.access_hidden += 1;
        }
    }
    pub fn pop_accessibility_hidden(&mut self) {
        self.access_hidden = self.access_hidden.saturating_sub(1);
    }
    /// A box drawn around what is painted until the pop by an element with no node of its own (a
    /// text field's frame).
    pub fn push_accessibility_box(&mut self, bounds: Rect) {
        let nodes = if self.building {
            self.frames[1 - self.rendered_index].accessibility.len()
        } else {
            0
        };
        self.access_boxes.push(AccessibilityBox {
            bounds,
            depth: self.access_stack.len(),
            nodes,
        });
    }
    pub fn pop_accessibility_box(&mut self) {
        self.access_boxes.pop();
    }
    /// The innermost such box around the current node with no node between them.
    pub fn accessibility_box_around(&self) -> Option<Rect> {
        let b = self.access_boxes.last()?;
        let &top = self.access_stack.last()?;
        (b.depth + 1 == self.access_stack.len() && b.nodes == top).then_some(b.bounds)
    }

    /// An assistive technology's action on a node of the frame on screen, dispatched like input
    /// to the element's listeners; whether something handled it.
    pub fn perform_accessibility_action(
        &mut self,
        node: AccessNodeId,
        request: &AccessibilityActionRequest,
        cx: &mut App,
    ) -> bool {
        if self.platform.is_none() || self.drawing {
            return false;
        }
        self.default_prevented = false;
        self.propagate = true;
        let tree = &self.rendered().accessibility;
        let Some(n) = tree.find(node) else {
            return false;
        };
        let handler = n.handler.clone();
        if n.has_action(request.action)
            && let Some(h) = handler
            && h(request, self, cx)
        {
            return true;
        }
        let tree = &self.rendered().accessibility;
        let Some(n) = tree.find(node) else {
            return false;
        };
        match request.action {
            AccessibilityAction::ScrollIntoView => {
                // From the innermost scrolling node out.
                let mut frames = Vec::new();
                let mut s = n.scroll_ancestor;
                while let Some(i) = s {
                    let sn = &tree.nodes()[i];
                    if let Some(st) = &sn.scroll_state {
                        frames.push(ScrollFrame {
                            state: st.clone(),
                            viewport: sn.scroll_viewport,
                            x: sn.scroll_x,
                            y: sn.scroll_y,
                        });
                    }
                    s = sn.scroll_ancestor;
                }
                frames.reverse();
                let moved = reveal_in(&frames, n.bounds);
                if moved {
                    self.refresh();
                }
                moved
            }
            AccessibilityAction::ScrollForward | AccessibilityAction::ScrollBackward => {
                let Some(st) = n.scroll_state.clone() else {
                    return false;
                };
                // A page less a little: the line at the edge stays in view as an anchor.
                let sign = if request.action == AccessibilityAction::ScrollForward {
                    1.0
                } else {
                    -1.0
                };
                let mut delta = Point::default();
                if n.scroll_y {
                    delta.y = sign * (n.scroll_viewport.height() * 0.875).max(1.0);
                } else if n.scroll_x {
                    delta.x = sign * (n.scroll_viewport.width() * 0.875).max(1.0);
                }
                let moved = st.borrow_mut().scroll_by(delta);
                if moved {
                    self.refresh();
                }
                moved
            }
            AccessibilityAction::ScrollTo => {
                let Some(st) = n.scroll_state.clone() else {
                    return false;
                };
                let (sx, sy) = (n.scroll_x, n.scroll_y);
                let mut s = st.borrow_mut();
                let target = Point {
                    x: if sx { request.offset.x } else { s.offset.x },
                    y: if sy { request.offset.y } else { s.offset.y },
                };
                let d = target - s.offset;
                let moved = s.scroll_by(d);
                drop(s);
                if moved {
                    self.refresh();
                }
                moved
            }
            _ => false,
        }
    }

    // --- layout

    pub fn request_layout(&mut self, style: &LayoutStyle, children: &[NodeId]) -> NodeId {
        self.layout.new_node(style, children)
    }
    pub fn request_measured_layout(
        &mut self,
        style: &LayoutStyle,
        measure: MeasureFunction,
    ) -> NodeId {
        self.layout.new_leaf(style, Some(measure))
    }
    /// A measured leaf whose measure depends only on `key` (and its style).
    pub fn request_measured_layout_keyed(
        &mut self,
        style: &LayoutStyle,
        measure: MeasureFunction,
        key: u64,
    ) -> NodeId {
        self.layout.new_leaf_keyed(style, measure, key)
    }
    pub fn layout_engine(&mut self) -> &mut LayoutEngine {
        &mut self.layout
    }
    /// The bounds of a layout node (window coordinates, with the current element offset).
    pub fn layout_bounds(&self, node: NodeId) -> Rect {
        self.layout.absolute(node).translated(self.element_offset())
    }
    pub fn node_layout(&self, node: NodeId) -> NodeLayout {
        *self.layout.layout(node)
    }

    // --- identity and state

    /// The id of the element being processed (its path from the root).
    pub fn current_element_id(&self) -> u64 {
        *self.id_stack.last().unwrap_or(&HASH_SEED)
    }
    pub fn push_element_id(&mut self, id: ElementId) {
        let top = self.current_element_id();
        self.id_stack.push(hash_combine(top, id.0));
    }
    pub fn pop_element_id(&mut self) {
        if self.id_stack.len() > 1 {
            self.id_stack.pop();
        }
    }
    /// State of type S kept for the current element across frames (default the first time);
    /// dropped after a frame that did not ask for it.
    pub fn element_state<S: Default + 'static>(&mut self) -> Rc<RefCell<S>> {
        let key = hash_combine(self.current_element_id(), type_key(TypeId::of::<S>()));
        let frame = self.frame_count;
        let entry = self
            .states
            .entry(key)
            .or_insert_with(|| (frame, Rc::new(RefCell::new(S::default()))));
        entry.0 = frame;
        match entry.1.clone().downcast::<RefCell<S>>() {
            Ok(s) => s,
            Err(_) => {
                let s = Rc::new(RefCell::new(S::default()));
                entry.1 = s.clone();
                s
            }
        }
    }

    // --- stacks

    pub fn element_offset(&self) -> Point {
        *self.offsets.last().unwrap_or(&Point::default())
    }
    /// Added to the current one.
    pub fn push_element_offset(&mut self, offset: Point) {
        let top = self.element_offset();
        self.offsets.push(top + offset);
    }
    pub fn pop_element_offset(&mut self) {
        if self.offsets.len() > 1 {
            self.offsets.pop();
        }
    }
    /// The visible part (window logical px); painting is cut to it.
    pub fn content_mask(&self) -> Rect {
        self.masks.last().copied().unwrap_or(Rect::from_xywh(
            0.0,
            0.0,
            self.viewport.width,
            self.viewport.height,
        ))
    }
    /// Intersected with the current one.
    pub fn push_content_mask(&mut self, mask: Rect) {
        let m = self.content_mask().intersected(&mask);
        self.masks.push(m);
    }
    pub fn pop_content_mask(&mut self) {
        if self.masks.len() > 1 {
            self.masks.pop();
        }
    }
    pub fn opacity(&self) -> f32 {
        *self.opacity.last().unwrap_or(&1.0)
    }
    /// Multiplied.
    pub fn push_opacity(&mut self, opacity: f32) {
        let o = self.opacity() * opacity.clamp(0.0, 1.0);
        self.opacity.push(o);
    }
    pub fn pop_opacity(&mut self) {
        if self.opacity.len() > 1 {
            self.opacity.pop();
        }
    }
    pub fn text_style(&self) -> &TextStyle {
        self.text_styles.last().expect("the root style")
    }
    pub fn push_text_style(&mut self, refinement: &TextStyleRefinement) {
        let mut style = self.text_style().clone();
        refinement.apply_to(&mut style);
        self.text_styles.push(style);
    }
    pub fn pop_text_style(&mut self) {
        if self.text_styles.len() > 1 {
            self.text_styles.pop();
        }
    }

    /// The scroll containers around what is prepainted now (`viewport` in window coordinates);
    /// with a hitbox, also one a finger's drag scrolls.
    pub fn push_scroll_frame(
        &mut self,
        state: Rc<RefCell<ScrollState>>,
        viewport: Rect,
        x: bool,
        y: bool,
        hitbox: HitboxId,
    ) {
        if hitbox != 0
            && let Some(f) = self.build()
        {
            f.scroll_targets.push(ScrollTarget {
                state: state.clone(),
                hitbox,
                x,
                y,
            });
        }
        self.scroll_frames.push(ScrollFrame {
            state,
            viewport,
            x,
            y,
        });
    }
    pub fn pop_scroll_frame(&mut self) {
        self.scroll_frames.pop();
    }
    /// During prepaint: `element` (laid out as a root already, `AnyElement::layout_as_root`) is
    /// prepainted at `origin` (window coordinates) after the whole tree and painted over it — an
    /// overlay: a popup, a menu, a tooltip (GPUI's `deferred`). Higher priorities go on top.
    pub fn defer_draw(&mut self, element: AnyElement, origin: Point, priority: usize) {
        let parent_id = self.current_element_id();
        let text_style = self.text_style().clone();
        self.deferred.push(Deferred {
            element,
            origin,
            priority,
            parent_id,
            text_style,
        });
    }

    /// During prepaint: after this frame the scroll containers around the current element scroll
    /// the least that shows `rect` (window coordinates; the last request of a frame wins).
    pub fn reveal_rect(&mut self, rect: Rect) {
        self.reveal = Some(rect);
        self.reveal_frames = self.scroll_frames.clone();
    }
    fn reveal_pending(&mut self) -> bool {
        let Some(target) = self.reveal.take() else {
            return false;
        };
        let frames = std::mem::take(&mut self.reveal_frames);
        reveal_in(&frames, target)
    }

    // --- hit testing

    /// `pressable`: a press there does something; it grows to the platform's minimum hit size.
    pub fn insert_hitbox(
        &mut self,
        bounds: Rect,
        behavior: HitboxBehavior,
        pressable: bool,
        takes_press: bool,
    ) -> HitboxId {
        let mask = self.content_mask();
        match self.build() {
            Some(f) => {
                f.hitboxes.push(Hitbox {
                    bounds: bounds.intersected(&mask),
                    behavior,
                    pressable,
                    mask,
                    takes_press,
                });
                f.hitboxes.len() as HitboxId
            }
            None => 0,
        }
    }

    /// A pressable element's box as the platform's minimum grows it.
    pub fn grown_hit_bounds(&self, bounds: Rect, cx: &App) -> Rect {
        grown(bounds, cx.platform().minimum_hit_size())
    }

    fn nearest_grown_hit(frame: &Frame, position: Point, floor: usize, minimum: f32) -> HitboxId {
        let mut best = 0;
        let mut best_distance = f32::INFINITY;
        for i in (floor..frame.hitboxes.len()).rev() {
            let h = &frame.hitboxes[i];
            if !h.pressable
                || !grown(h.bounds, minimum)
                    .intersected(&h.mask)
                    .contains(position)
            {
                continue;
            }
            let d = distance_to(h.bounds, position);
            if d < best_distance {
                best_distance = d;
                best = (i + 1) as HitboxId;
            }
        }
        best
    }

    pub(crate) fn hits_at(frame: &Frame, position: Point, minimum: f32) -> Vec<HitboxId> {
        let mut hits = Vec::new();
        let mut floor = 0;
        for i in (0..frame.hitboxes.len()).rev() {
            let h = &frame.hitboxes[i];
            if h.bounds.contains(position) {
                hits.push((i + 1) as HitboxId);
                if h.behavior == HitboxBehavior::BlockMouse {
                    floor = i + 1;
                    break;
                }
            }
        }
        if minimum <= 0.0 {
            return hits;
        }
        let g = Self::nearest_grown_hit(frame, position, floor, minimum);
        if g != 0 && !hits.contains(&g) {
            hits.insert(0, g);
        }
        hits
    }

    /// Under the pointer in the frame being built (after prepaint) or on screen.
    pub fn is_hovered(&self, hitbox: HitboxId) -> bool {
        hitbox != 0 && self.current().hit_test.contains(&hitbox)
    }
    pub fn hitbox_bounds(&self, hitbox: HitboxId) -> Rect {
        let f = self.current();
        if hitbox == 0 || hitbox as usize > f.hitboxes.len() {
            return Rect::default();
        }
        f.hitboxes[hitbox as usize - 1].bounds
    }
    /// The cursor while the pointer is over the hitbox (the topmost request wins).
    pub fn set_cursor_style(&mut self, hitbox: HitboxId, cursor: CursorStyle) {
        if hitbox != 0
            && let Some(f) = self.build()
        {
            f.cursors.push((hitbox, cursor));
        }
    }
    fn update_cursor(&mut self) {
        let f = self.rendered();
        let cursor = f
            .hit_test
            .iter()
            .find_map(|h| f.cursors.iter().rev().find(|c| c.0 == *h).map(|c| c.1))
            .unwrap_or(CursorStyle::Arrow);
        if cursor != self.cursor
            && let Some(p) = &mut self.platform
        {
            self.cursor = cursor;
            p.set_cursor(cursor);
        }
    }
    pub fn cursor(&self) -> CursorStyle {
        self.cursor
    }

    /// Mouse listeners run for every mouse event, capture then bubble; they test hover themselves.
    pub fn on_mouse_event(
        &mut self,
        listener: impl Fn(&PlatformInput, DispatchPhase, &mut Window, &mut App) + 'static,
    ) {
        if let Some(f) = self.build() {
            f.mouse_listeners.push(Rc::new(listener));
        }
    }

    // --- key dispatch

    /// A node of the dispatch tree for the current element (paint phase), with its focus id and
    /// key context; key and action listeners attach to the current node.
    pub fn push_dispatch_node(&mut self, focus_id: u64, key_context: &str) {
        let parent = self.dispatch_stack.last().copied();
        let build = 1 - self.rendered_index;
        if !self.building {
            return;
        }
        let nodes = &mut self.frames[build].dispatch_nodes;
        nodes.push(DispatchNode {
            parent,
            focus_id,
            key_context: key_context.to_string(),
        });
        self.dispatch_stack.push(nodes.len() - 1);
    }
    pub fn pop_dispatch_node(&mut self) {
        if self.dispatch_stack.len() > 1 {
            self.dispatch_stack.pop();
        }
    }
    /// The dispatch nodes painted so far (a list finds the row with the focus).
    pub fn dispatch_node_mark(&self) -> usize {
        if self.building {
            self.current().dispatch_nodes.len()
        } else {
            0
        }
    }
    pub fn focus_painted_since(&self, mark: usize) -> bool {
        if !self.building || self.focused == 0 {
            return false;
        }
        self.current().dispatch_nodes[mark.min(self.current().dispatch_nodes.len())..]
            .iter()
            .any(|n| n.focus_id == self.focused)
    }
    pub fn on_key_event(
        &mut self,
        listener: impl Fn(&PlatformInput, DispatchPhase, &mut Window, &mut App) + 'static,
    ) {
        let node = *self.dispatch_stack.last().unwrap_or(&0);
        if let Some(f) = self.build() {
            f.key_listeners.push((node, Rc::new(listener)));
        }
    }
    pub fn on_action(&mut self, action: &str, listener: ActionListener) {
        let node = *self.dispatch_stack.last().unwrap_or(&0);
        if let Some(f) = self.build() {
            f.action_listeners
                .push((node, action.to_string(), listener));
        }
    }
    pub fn on_long_press(&mut self, hitbox: HitboxId, listener: LongPressListener) {
        if hitbox != 0
            && let Some(f) = self.build()
        {
            f.long_press_listeners.push((hitbox, listener));
        }
    }
    pub fn on_drag(
        &mut self,
        hitbox: HitboxId,
        over: DragOverListener,
        drop: Option<DropListener>,
    ) {
        if let Some(f) = self.build() {
            f.drop_targets.push((hitbox, over, drop));
        }
    }
    /// The app's drag the platform started: `ended` is called once with the action its target
    /// chose.
    pub fn on_drag_ended(&mut self, ended: DragEndedListener) {
        self.drag_ended = Some(ended);
    }
    /// A finger's press on `hitbox` is the elements' own drag from its start.
    pub fn claim_touch_drag(&mut self, hitbox: HitboxId) {
        if hitbox != 0
            && let Some(f) = self.build()
        {
            f.touch_drag_claims.push(hitbox);
        }
    }
    /// The focused element takes text through `handler`.
    pub fn handle_input(&mut self, focus: &FocusHandle, handler: Rc<RefCell<dyn InputHandler>>) {
        let focused = self.focused;
        if focus.id() == focused
            && let Some(f) = self.build()
        {
            f.input_focus = focus.id();
            f.input_handler = Some(handler);
        }
    }
    /// The input handler of the focused element (the platform's input method asks).
    pub fn input_handler(&self) -> Option<Rc<RefCell<dyn InputHandler>>> {
        let f = self.rendered();
        if self.focused != 0 && f.input_focus == self.focused {
            f.input_handler.clone()
        } else {
            None
        }
    }

    // --- events

    /// Stops the event at the current listener (no further bubbling, no default action).
    pub fn stop_propagation(&mut self) {
        self.propagate = false;
    }
    pub fn propagating(&self) -> bool {
        self.propagate
    }
    /// Marks the event's default action taken (focus moved by an inner element on a mouse down).
    pub fn prevent_default(&mut self) {
        self.default_prevented = true;
    }
    pub fn default_prevented(&self) -> bool {
        self.default_prevented
    }
    /// A new event for the elements: nothing has taken its default action yet.
    pub(crate) fn reset_default_prevented(&mut self) {
        self.default_prevented = false;
    }
    /// The last touch became a scroll (until the next one goes down).
    pub fn touch_scrolled(&self) -> bool {
        self.touch_scrolled
    }
    pub fn touch_active(&self) -> bool {
        self.touch.phase != TouchPhaseState::None
    }
    pub fn touch_scrolling(&self) -> bool {
        self.touch.phase == TouchPhaseState::Scrolling
    }
    pub fn flinging(&self) -> bool {
        self.fling.active
    }

    // --- focus

    pub fn focused_id(&self) -> u64 {
        self.focused
    }
    pub fn is_focused(&self, focus_id: u64) -> bool {
        focus_id != 0 && self.focused == focus_id
    }
    pub fn focus(&mut self, handle: &FocusHandle) {
        if handle.id() == self.focused {
            return;
        }
        self.focused = handle.id();
        self.pending_keys.clear();
        self.refresh();
        if let Some(p) = &mut self.platform {
            p.input_state_changed();
        }
    }
    pub fn blur(&mut self) {
        if self.focused == 0 {
            return;
        }
        self.focused = 0;
        self.pending_keys.clear();
        self.refresh();
        if let Some(p) = &mut self.platform {
            p.input_state_changed();
        }
    }
    /// The frame on screen was built with the focus where it is now.
    pub fn focus_drawn(&self) -> bool {
        self.drawn_focus == self.focused
    }

    fn focus_path(&self, frame: &Frame) -> Vec<usize> {
        if frame.dispatch_nodes.is_empty() {
            return Vec::new();
        }
        let mut node = 0;
        if self.focused != 0
            && let Some(i) = frame
                .dispatch_nodes
                .iter()
                .rposition(|n| n.focus_id == self.focused)
        {
            node = i;
        }
        let mut path = Vec::new();
        let mut n = Some(node);
        while let Some(i) = n {
            path.push(i);
            n = frame.dispatch_nodes[i].parent;
        }
        path.reverse();
        path
    }

    /// The focus is on `focus_id`'s element or inside it (on the frame on screen).
    pub fn focus_within(&self, focus_id: u64) -> bool {
        if focus_id == 0 || self.focused == 0 {
            return false;
        }
        let f = self.rendered();
        self.focus_path(f)
            .iter()
            .any(|&n| f.dispatch_nodes[n].focus_id == focus_id)
    }

    /// Tab: the next focusable element of the frame on screen, in paint order.
    pub fn focus_next(&mut self) {
        self.move_focus(true);
    }
    /// Shift+Tab.
    pub fn focus_previous(&mut self) {
        self.move_focus(false);
    }
    fn move_focus(&mut self, forward: bool) {
        let ids: Vec<u64> = self
            .rendered()
            .dispatch_nodes
            .iter()
            .map(|n| n.focus_id)
            .filter(|&id| id != 0)
            .collect();
        if ids.is_empty() {
            return;
        }
        let n = ids.len();
        let at = ids.iter().position(|&id| id == self.focused);
        let next = match (at, forward) {
            (None, true) => 0,
            (None, false) => n - 1,
            (Some(i), true) => (i + 1) % n,
            (Some(i), false) => (i + n - 1) % n,
        };
        self.focus(&FocusHandle::from_id(ids[next]));
    }

    fn dispatch_action_along(
        &mut self,
        path: &[usize],
        from_depth: usize,
        action: &str,
        cx: &mut App,
    ) -> bool {
        let listeners = self.rendered().action_listeners.clone();
        for d in (0..=from_depth).rev() {
            let node = path[d];
            if let Some((_, _, l)) = listeners
                .iter()
                .rev()
                .find(|(n, a, _)| *n == node && a == action)
            {
                l(self, cx);
                return true;
            }
        }
        false
    }

    /// Dispatches an action by name along the focused path, as a key binding would.
    pub fn dispatch_action(&mut self, action: &str, cx: &mut App) -> bool {
        let path = self.focus_path(self.rendered());
        !path.is_empty() && self.dispatch_action_along(&path, path.len() - 1, action, cx)
    }

    fn dispatch_key(&mut self, input: &PlatformInput, cx: &mut App) -> bool {
        if let PlatformInput::ModifiersChanged(m) = input {
            self.modifiers = m.modifiers;
            return false;
        }
        let path = self.focus_path(self.rendered());
        if path.is_empty() {
            return false;
        }
        let listeners = self.rendered().key_listeners.clone();
        self.propagate = true;
        'capture: for &node in &path {
            for (n, l) in &listeners {
                if *n == node {
                    l(input, DispatchPhase::Capture, self, cx);
                    if !self.propagate {
                        break 'capture;
                    }
                }
            }
        }
        if self.propagate {
            'bubble: for &node in path.iter().rev() {
                for (n, l) in listeners.iter().rev() {
                    if *n == node {
                        l(input, DispatchPhase::Bubble, self, cx);
                        if !self.propagate {
                            break 'bubble;
                        }
                    }
                }
            }
        }
        if !self.propagate {
            return true;
        }
        let PlatformInput::KeyDown(down) = input else {
            return false;
        };
        self.modifiers = down.keystroke.modifiers;
        self.pending_keys.push(down.keystroke.clone());
        let mut pending = false;
        if self.try_bindings(&path, &mut pending, cx) {
            return true;
        }
        if !pending && self.pending_keys.len() > 1 {
            // The sequence broke off: the last keystroke on its own.
            self.pending_keys = vec![down.keystroke.clone()];
            if self.try_bindings(&path, &mut pending, cx) {
                return true;
            }
        }
        if pending {
            return true;
        }
        self.pending_keys.clear();
        // Text for the focused element's input handler.
        let m = &down.keystroke.modifiers;
        if !down.keystroke.key_char.is_empty()
            && !m.control
            && !m.platform
            && let Some(h) = self.input_handler()
        {
            h.borrow_mut()
                .replace_text(None, &down.keystroke.key_char, self, cx);
            return true;
        }
        false
    }

    /// Key bindings: the deepest key context first, the global bindings last.
    fn try_bindings(&mut self, path: &[usize], pending: &mut bool, cx: &mut App) -> bool {
        let typed = self.pending_keys.clone();
        let contexts: Vec<(usize, String)> = path
            .iter()
            .enumerate()
            .rev()
            .map(|(d, &n)| (d, self.rendered().dispatch_nodes[n].key_context.clone()))
            .filter(|(_, c)| !c.is_empty())
            .collect();
        for (d, context) in contexts {
            let (m, binding) = cx.keymap().matches(&typed, &context);
            match m {
                KeyMatch::Complete => {
                    let action = binding.expect("complete").action.clone();
                    self.pending_keys.clear();
                    if self.dispatch_action_along(path, d, &action, cx) {
                        return true;
                    }
                }
                KeyMatch::Pending => *pending = true,
                KeyMatch::None => {}
            }
        }
        let (m, binding) = cx.keymap().matches(&typed, "");
        match m {
            KeyMatch::Complete => {
                let action = binding.expect("complete").action.clone();
                self.pending_keys.clear();
                if self.dispatch_action_along(path, path.len() - 1, &action, cx) {
                    return true;
                }
            }
            KeyMatch::Pending => *pending = true,
            KeyMatch::None => {}
        }
        false
    }

    pub(crate) fn dispatch_mouse(&mut self, input: &PlatformInput, cx: &mut App) -> bool {
        self.mouse = match input {
            PlatformInput::MouseExit(_) => Point { x: -1e9, y: -1e9 },
            PlatformInput::MouseUp(u) if u.cancelled => Point { x: -1e9, y: -1e9 },
            _ => input.position(),
        };
        if let Some(m) = input.modifiers() {
            self.modifiers = m;
        }
        let minimum = cx.platform().minimum_hit_size();
        let hits = Self::hits_at(self.rendered(), self.mouse, minimum);
        if hits != self.rendered().hit_test {
            self.rendered_mut().hit_test = hits;
            self.refresh(); // hover styles
        }
        let listeners = self.rendered().mouse_listeners.clone();
        self.propagate = true;
        for l in &listeners {
            if !self.propagate {
                break;
            }
            l(input, DispatchPhase::Capture, self, cx);
        }
        for l in listeners.iter().rev() {
            if !self.propagate {
                break;
            }
            l(input, DispatchPhase::Bubble, self, cx);
        }
        self.update_cursor();
        let f = self.rendered();
        let over_press_taker = f
            .hit_test
            .iter()
            .any(|&h| f.hitboxes[h as usize - 1].takes_press);
        // Whether the window took it: a wheel or a pinch only when something used it, a press or
        // a release when something under it takes presses, a move when it is over a hitbox.
        if !self.propagate {
            return true;
        }
        match input {
            PlatformInput::ScrollWheel(_) | PlatformInput::Pinch(_) => false,
            PlatformInput::MouseDown(_) | PlatformInput::MouseUp(_) => over_press_taker,
            _ => !f.hit_test.is_empty(),
        }
    }

    /// Input from the platform; whether a listener handled it.
    pub fn dispatch_input(&mut self, input: &PlatformInput, cx: &mut App) -> bool {
        if self.platform.is_none() {
            return false;
        }
        // A key for an element focused since the drawn frame: that frame first, so the key goes
        // along the new focus's path to its own listeners.
        if !input.is_mouse_event() && !self.focus_drawn() {
            self.draw(cx);
        }
        self.default_prevented = false;
        if !input.is_mouse_event() {
            return self.dispatch_key(input, cx);
        }
        if self.is_touch_input(input) {
            return self.dispatch_touch(input, cx);
        }
        if let PlatformInput::Pinch(p) = input {
            self.stop_fling(cx);
            let taken = self.dispatch_mouse(input, cx);
            if p.pointer != crate::events::PointerKind::Mouse {
                self.dispatch_mouse(
                    &PlatformInput::MouseExit(MouseExitEvent {
                        position: p.position,
                        modifiers: p.modifiers,
                    }),
                    cx,
                );
            }
            return taken;
        }
        if matches!(
            input,
            PlatformInput::MouseDown(_) | PlatformInput::ScrollWheel(_)
        ) {
            self.stop_fling(cx);
        }
        self.dispatch_mouse(input, cx)
    }

    // --- drag and drop (the platform's calls)

    /// A drag entered the window: the action the element under the point would take.
    pub fn drag_entered(&mut self, p: Point, offer: DragOffer, cx: &mut App) -> DropAction {
        self.drag_offer = Some(offer);
        self.drag_over(p, cx)
    }
    pub fn drag_moved(&mut self, p: Point, cx: &mut App) -> DropAction {
        self.drag_over(p, cx)
    }
    pub fn drag_left(&mut self) {
        self.drag_offer = None;
    }
    fn drag_over(&mut self, position: Point, cx: &mut App) -> DropAction {
        let Some(offer) = self.drag_offer.clone() else {
            return DropAction::None;
        };
        let targets = self.rendered().drop_targets.clone();
        for h in Self::hits_at(self.rendered(), position, cx.platform().minimum_hit_size()) {
            for (hitbox, over, _) in &targets {
                if *hitbox == h {
                    let a = over(&offer, position, self, cx);
                    if a != DropAction::None {
                        return a;
                    }
                }
            }
        }
        DropAction::None
    }
    /// The drop: the data read and the action chosen; true when an element took it.
    pub fn dropped(
        &mut self,
        position: Point,
        data: &DragData,
        action: DropAction,
        cx: &mut App,
    ) -> bool {
        self.drag_offer = None;
        let targets = self.rendered().drop_targets.clone();
        for h in Self::hits_at(self.rendered(), position, cx.platform().minimum_hit_size()) {
            for (hitbox, _, drop) in &targets {
                if *hitbox == h
                    && let Some(drop) = drop
                    && drop(data, action, position, self, cx)
                {
                    return true;
                }
            }
        }
        false
    }
    /// The app's drag ended with the action its target chose.
    pub fn drag_ended(&mut self, action: DropAction, cx: &mut App) {
        if let Some(ended) = self.drag_ended.take() {
            ended(action, self, cx);
        }
    }

    // --- painting (logical px in, device px into the scene)

    fn device_mask(&self) -> ContentMask {
        ContentMask::new(self.content_mask().scaled(self.scale).rounded_out())
    }
    fn faded(&self, c: Color) -> Color {
        c.faded_by(self.opacity())
    }
    fn insert(&mut self, p: impl Into<Primitive>) {
        if let Some(f) = self.build() {
            f.scene.insert(p);
        }
    }

    pub fn paint_quad(
        &mut self,
        bounds: Rect,
        background: Option<Background>,
        border_widths: Edges,
        border_color: Color,
        corner_radii: Corners,
    ) {
        if !self.building {
            return;
        }
        let has_background = background.is_some_and(|b| !b.is_transparent());
        let has_border = !border_widths.is_zero() && !border_color.is_transparent();
        if !has_background && !has_border {
            return;
        }
        let device = bounds.scaled(self.scale).snapped();
        if device.is_empty() {
            return;
        }
        let mask = self.device_mask();
        if !device.intersects(&mask.bounds) {
            return;
        }
        let background = match background {
            Some(mut b) if has_background => {
                b.color = self.faded(b.color);
                b.color2 = self.faded(b.color2);
                b
            }
            _ => Background::solid(TRANSPARENT),
        };
        let q = Quad {
            bounds: device,
            mask,
            background,
            border_color: if has_border {
                self.faded(border_color)
            } else {
                TRANSPARENT
            },
            border_widths: if has_border {
                border_widths * self.scale
            } else {
                Edges::default()
            },
            corner_radii: (corner_radii * self.scale).clamped_to(device.size),
        };
        self.insert(q);
    }

    pub fn paint_shadows(&mut self, bounds: Rect, corner_radii: Corners, shadows: &[BoxShadow]) {
        if !self.building {
            return;
        }
        for s in shadows {
            if s.color.is_transparent() {
                continue;
            }
            let mut r = bounds.translated(s.offset);
            r = if s.spread_radius >= 0.0 {
                r.dilated(s.spread_radius)
            } else {
                r.inset(&Edges::all(-s.spread_radius))
            };
            let radii = Corners {
                top_left: (corner_radii.top_left + s.spread_radius).max(0.0),
                top_right: (corner_radii.top_right + s.spread_radius).max(0.0),
                bottom_right: (corner_radii.bottom_right + s.spread_radius).max(0.0),
                bottom_left: (corner_radii.bottom_left + s.spread_radius).max(0.0),
            };
            let b = r.scaled(self.scale);
            let shadow = Shadow {
                bounds: b,
                mask: self.device_mask(),
                corner_radii: (radii * self.scale).clamped_to(b.size),
                color: self.faded(s.color),
                blur_radius: s.blur_radius * self.scale,
            };
            let p = Primitive::Shadow(shadow);
            if primitive_bounds(&p).intersects(&self.device_mask().bounds) {
                self.insert(p);
            }
        }
    }

    pub fn paint_glyph(
        &mut self,
        face: FaceId,
        glyph: u32,
        font_size: f32,
        baseline_origin: Point,
        color: Color,
        cx: &mut App,
    ) {
        if !self.building || font_size <= 0.0 {
            return;
        }
        let device = baseline_origin * self.scale;
        let ix = device.x.floor();
        let subpixel = (((device.x - ix) * 4.0) as i32).clamp(0, 3);
        let iy = (device.y + 0.5).floor();
        let image = cx.text_system().clone().borrow_mut().glyph_in(
            &mut cx.atlas,
            face,
            glyph,
            font_size * self.scale,
            subpixel,
            color,
        );
        if let Some(image) = image {
            let mask = self.device_mask();
            self.insert_glyph(&image, ix, iy, color, mask);
        }
    }

    fn insert_glyph(
        &mut self,
        image: &GlyphImage,
        ix: f32,
        iy: f32,
        color: Color,
        mask: ContentMask,
    ) {
        if image.tile.is_empty() {
            return;
        }
        let bounds = Rect::from_xywh(
            ix + image.left as f32,
            iy + image.top as f32,
            image.tile.width as f32,
            image.tile.height as f32,
        );
        if !bounds.intersects(&mask.bounds) {
            return;
        }
        if image.color {
            let s = ColorSprite {
                bounds,
                mask,
                tile: image.tile,
                opacity: self.opacity() * color.a,
                grayscale: false,
            };
            self.insert(s);
        } else {
            let s = MonochromeSprite {
                bounds,
                mask,
                color: self.faded(color),
                tile: image.tile,
            };
            self.insert(s);
        }
    }

    /// A paragraph at `origin` (its top-left), each glyph styled by its style index: the
    /// background shapes of the whole paragraph first, then the glyphs and their decorations.
    pub fn paint_text(
        &mut self,
        layout: &TextLayout,
        origin: Point,
        styles: &[TextPaintStyle],
        cx: &mut App,
    ) {
        self.paint_text_backgrounds(layout, origin, styles);
        self.paint_text_glyphs(layout, origin, styles, cx);
    }

    pub fn paint_text_backgrounds(
        &mut self,
        layout: &TextLayout,
        origin: Point,
        styles: &[TextPaintStyle],
    ) {
        if !self.building {
            return;
        }
        let style_of = |i: u32| paint_style_of(styles, i);
        let runs = layout.runs();
        let mask = self.content_mask();
        let mut i = 0;
        while i < runs.len() {
            let background = style_of(runs[i].style_index).background;
            let mut j = i + 1;
            let Some(bg) = background.filter(|b| !b.color.is_transparent()) else {
                i = j;
                continue;
            };
            while j < runs.len()
                && runs[j].start == runs[j - 1].end
                && style_of(runs[j].style_index).background == background
            {
                j += 1;
            }
            for piece in layout.glyph_rects(TextRange::new(runs[i].start, runs[j - 1].end)) {
                let line = layout.lines()[piece.line];
                if origin.y + line.top > mask.bottom()
                    || origin.y + line.top + line.height < mask.top()
                {
                    continue;
                }
                let (mut top, mut bottom) = if bg.extent == TextBackgroundExtent::Line {
                    (line.top, line.top + line.height)
                } else {
                    (piece.rect.top(), piece.rect.bottom())
                };
                top += bg.inset;
                bottom -= bg.inset;
                if bottom - top < 1.0 {
                    let middle = (top + bottom) / 2.0;
                    top = middle - 0.5;
                    bottom = middle + 0.5;
                }
                let r = Rect::from_ltrb(
                    origin.x + piece.rect.left() - bg.padding_x,
                    origin.y + top,
                    origin.x + piece.rect.right() + bg.padding_x,
                    origin.y + bottom,
                );
                self.paint_quad(
                    r,
                    Some(Background::solid(bg.color)),
                    Edges::default(),
                    TRANSPARENT,
                    Corners::all(if bg.pill { 1e6 } else { bg.radius }),
                );
            }
            i = j;
        }
    }

    pub fn paint_text_glyphs(
        &mut self,
        layout: &TextLayout,
        origin: Point,
        styles: &[TextPaintStyle],
        cx: &mut App,
    ) {
        if !self.building {
            return;
        }
        let mask = self.content_mask();
        let glyph_mask = self.device_mask();
        let glyphs = layout.glyphs();
        let runs = layout.runs();
        let text = cx.text_system().clone();
        let lines = layout.lines();
        for (line_index, line) in lines.iter().enumerate() {
            let top = origin.y + line.top;
            if top > mask.bottom() || top + line.height < mask.top() {
                continue;
            }
            let first = line.first_glyph as usize;
            let end = first + line.glyph_count as usize;
            // Runs of one style on a line: glyphs, then decorations.
            let mut segments: Vec<(u32, f32, f32, FaceId, f32, f32)> = Vec::new();
            for g in &glyphs[first..end] {
                let x = g.position.x;
                if segments.last().is_none_or(|s| s.0 != g.style_index) {
                    if let Some(s) = segments.last_mut() {
                        s.2 = x;
                    }
                    let i = runs.partition_point(|r| r.end <= g.cluster);
                    let shift = runs.get(i).map_or(0.0, |r| r.baseline_shift);
                    segments.push((g.style_index, x, x, g.face, g.font_size, shift));
                }
            }
            let visual = layout.visual_runs(line_index);
            if !visual.is_empty() {
                // Right-to-left text in the line: each style's pieces where its visual runs are.
                segments.clear();
                for v in visual {
                    let from = runs.partition_point(|r| r.end <= v.start);
                    for r in runs[from..].iter().take_while(|r| r.start < v.end) {
                        let (a, b) = (r.start.max(v.start), r.end.min(v.end));
                        let (p, q) = (
                            layout.caret_x(a, CaretAffinity::Downstream),
                            layout.caret_x(b, CaretAffinity::Upstream),
                        );
                        segments.push((
                            r.style_index,
                            p.min(q),
                            p.max(q),
                            r.face,
                            r.font_size,
                            r.baseline_shift,
                        ));
                    }
                }
            }
            let clamped = layout.truncated() && line_index + 1 == lines.len();
            if let Some(s) = segments.last_mut().filter(|_| visual.is_empty()) {
                let x1 = if clamped {
                    line.x + line.width
                } else {
                    layout.caret_x(line.end, CaretAffinity::Upstream)
                };
                s.2 = s.1.max(x1);
            }
            for g in &glyphs[first..end] {
                if g.font_size <= 0.0 {
                    continue;
                }
                let device = Point {
                    x: origin.x + g.position.x,
                    y: origin.y + g.position.y,
                } * self.scale;
                let ix = device.x.floor();
                let subpixel = (((device.x - ix) * 4.0) as i32).clamp(0, 3);
                let iy = (device.y + 0.5).floor();
                let color = paint_style_of(styles, g.style_index).color;
                let image = text.borrow_mut().glyph_in(
                    &mut cx.atlas,
                    g.face,
                    g.glyph,
                    g.font_size * self.scale,
                    subpixel,
                    color,
                );
                if let Some(image) = image {
                    self.insert_glyph(&image, ix, iy, color, glyph_mask);
                }
            }
            for &(style, x0, x1, face, font_size, shift) in &segments {
                let style = paint_style_of(styles, style);
                if style.underline.is_none() && !style.strikethrough && !style.overline {
                    continue;
                }
                let metrics = text.borrow().fonts().metrics(face);
                let baseline = origin.y + line.baseline - shift;
                if style.overline {
                    let thickness = (metrics.underline_thickness * font_size).max(1.0);
                    self.paint_quad(
                        Rect::from_xywh(
                            origin.x + x0,
                            baseline - metrics.ascent * font_size,
                            x1 - x0,
                            thickness,
                        ),
                        Some(Background::solid(style.color)),
                        Edges::default(),
                        TRANSPARENT,
                        Corners::default(),
                    );
                }
                if let Some(u) = style.underline {
                    let thickness = u.thickness.max(metrics.underline_thickness * font_size);
                    let color = if u.color.is_transparent() {
                        style.color
                    } else {
                        u.color
                    };
                    self.paint_underline(
                        Point {
                            x: origin.x + x0,
                            y: baseline + (metrics.underline_position * font_size).max(1.0),
                        },
                        x1 - x0,
                        thickness,
                        color,
                        u.wavy,
                    );
                }
                if style.strikethrough {
                    let thickness = (metrics.strikeout_thickness * font_size).max(1.0);
                    let position = if metrics.strikeout_position > 0.0 {
                        metrics.strikeout_position
                    } else {
                        0.3
                    };
                    let y = baseline - position * font_size;
                    self.paint_quad(
                        Rect::from_xywh(origin.x + x0, y - thickness / 2.0, x1 - x0, thickness),
                        Some(Background::solid(style.color)),
                        Edges::default(),
                        TRANSPARENT,
                        Corners::default(),
                    );
                }
            }
        }
    }

    pub fn paint_picture(
        &mut self,
        bounds: Rect,
        corner_radii: Corners,
        image: Arc<ImageData>,
        opacity: f32,
        grayscale: bool,
    ) {
        if !self.building || image.width <= 0 || image.height <= 0 {
            return;
        }
        let b = bounds.scaled(self.scale);
        let mask = self.device_mask();
        if !b.intersects(&mask.bounds) {
            return;
        }
        let p = Picture {
            bounds: b,
            mask,
            corner_radii: (corner_radii * self.scale).clamped_to(b.size),
            image: Some(image),
            source: Rect::default(),
            opacity: opacity * self.opacity(),
            grayscale,
        };
        self.insert(p);
    }

    /// `build` draws in logical px into a builder whose points are scaled to device px.
    pub fn paint_path(&mut self, color: Color, build: impl FnOnce(&mut PathPainter)) {
        let mut painter = PathPainter {
            builder: PathBuilder::new(),
            scale: self.scale,
        };
        build(&mut painter);
        self.insert_path(painter.builder, color);
    }

    fn insert_path(&mut self, builder: PathBuilder, color: Color) {
        if !self.building {
            return;
        }
        let path = builder.build(self.faded(color), self.device_mask());
        if path.points.len() >= 3 && path.bounds.intersects(&path.mask.bounds) {
            self.insert(path);
        }
    }

    pub fn paint_underline(
        &mut self,
        origin: Point,
        width: f32,
        thickness: f32,
        color: Color,
        wavy: bool,
    ) {
        if !self.building || width <= 0.0 {
            return;
        }
        let height = if wavy { thickness * 3.0 } else { thickness };
        let u = Underline {
            bounds: Rect::from_xywh(origin.x, origin.y, width, height).scaled(self.scale),
            mask: self.device_mask(),
            color: self.faded(color),
            thickness: thickness * self.scale,
            wavy,
        };
        if u.bounds.intersects(&u.mask.bounds) {
            self.insert(u);
        }
    }

    /// `path` under `t` (logical px) filled.
    pub fn fill_path(&mut self, path: &VectorPath, t: &PathTransform, color: Color) {
        if !self.building || path.is_empty() {
            return;
        }
        let device = PathTransform {
            scale: t.scale * self.scale,
            offset: t.offset * self.scale,
        };
        let mut builder = PathBuilder::new();
        fill_contours(&path.flatten(&device, 0.2), &mut builder);
        self.insert_path(builder, color);
    }

    /// `path` under `t` stroked with `style` (its width and dashes in the path's units).
    pub fn stroke_path(
        &mut self,
        path: &VectorPath,
        t: &PathTransform,
        style: &StrokeStyle,
        color: Color,
    ) {
        if !self.building || path.is_empty() {
            return;
        }
        let k = t.scale * self.scale;
        let device = PathTransform {
            scale: k,
            offset: t.offset * self.scale,
        };
        let mut scaled = style.clone();
        scaled.width *= k;
        for d in &mut scaled.dashes {
            *d *= k;
        }
        scaled.dash_offset *= k;
        let mut builder = PathBuilder::new();
        stroke_contours(&path.flatten(&device, 0.2), &scaled, &mut builder, 0.2);
        self.insert_path(builder, color);
    }

    /// An icon's viewBox fitted into the largest square centred in `bounds`, snapped to whole
    /// device pixels, in `color`.
    pub fn paint_icon(&mut self, icon: &VectorIcon, bounds: Rect, color: Color) {
        if !self.building {
            return;
        }
        let side = (bounds.width().min(bounds.height()) * self.scale).round();
        if !(side > 0.0) {
            return;
        }
        let origin = Point {
            x: ((bounds.left() + bounds.width() / 2.0) * self.scale - side / 2.0).round(),
            y: ((bounds.top() + bounds.height() / 2.0) * self.scale - side / 2.0).round(),
        };
        let mask = self.device_mask();
        if !Rect::from_xywh(origin.x, origin.y, side, side).intersects(&mask.bounds) {
            return;
        }
        let outline = icon.outline(side);
        for shape in [&outline.fill, &outline.stroke] {
            if shape.points.len() < 3 {
                continue;
            }
            let mut p = shape.clone();
            for pt in &mut p.points {
                *pt += origin;
            }
            p.bounds = p.bounds.translated(origin);
            p.color = self.faded(color);
            p.mask = mask;
            if p.bounds.intersects(&mask.bounds) {
                self.insert(p);
            }
        }
    }
}

fn grown(bounds: Rect, minimum: f32) -> Rect {
    let w = bounds.width().max(minimum);
    let h = bounds.height().max(minimum);
    let c = bounds.center();
    Rect::from_xywh(c.x - w / 2.0, c.y - h / 2.0, w, h)
}

fn paint_style_of(styles: &[TextPaintStyle], index: u32) -> TextPaintStyle {
    if styles.is_empty() {
        return TextPaintStyle::default();
    }
    styles[(index as usize).min(styles.len() - 1)]
}

/// Draws in logical px into a path builder whose points are device px.
#[derive(Debug)]
pub struct PathPainter {
    builder: PathBuilder,
    scale: f32,
}

impl PathPainter {
    pub fn move_to(&mut self, p: Point) {
        self.builder.move_to(p * self.scale);
    }
    pub fn line_to(&mut self, p: Point) {
        self.builder.line_to(p * self.scale);
    }
    pub fn quad_to(&mut self, c: Point, p: Point) {
        self.builder.quad_to(c * self.scale, p * self.scale);
    }
    pub fn cubic_to(&mut self, c1: Point, c2: Point, p: Point) {
        self.builder
            .cubic_to(c1 * self.scale, c2 * self.scale, p * self.scale);
    }
    pub fn arc_to(&mut self, center: Point, radius: f32, a0: f32, a1: f32) {
        self.builder
            .arc_to(center * self.scale, radius * self.scale, a0, a1);
    }
    pub fn close(&mut self) {
        self.builder.close();
    }
}
