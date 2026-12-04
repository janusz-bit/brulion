//! A window (`ui/window.h`): draws a root element into a scene — layout, prepaint, paint — and
//! keeps what the frame registered: click listeners in paint order (dispatched topmost first,
//! docs/ATRAMENT.md D10), the focusable elements (Tab order is paint order), and the semantic
//! tree (D13) with its AccessKit form. Positions are logical pixels; the scene is in device
//! pixels (× the scale factor, D15).

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use atrament_base::{Point, Rect, Size};
use atrament_layout::{LayoutEngine, NodeId};
use atrament_scene::{Atlas, ContentMask, Primitive, Scene};
use atrament_text::{FaceId, FontCollection, GlyphImage, TextSystem};

use crate::element::IntoElement;
use crate::semantics::{Role, SemanticNode};

/// Something that can hold the keyboard focus; made once, kept by the view across frames.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FocusHandle(u64);

impl FocusHandle {
    #[allow(clippy::new_without_default)]
    pub fn new() -> FocusHandle {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        FocusHandle(NEXT.fetch_add(1, Ordering::Relaxed))
    }
}

type ClickListener = Box<dyn FnMut(&mut Window)>;

pub struct Window {
    size: Size,
    scale: f32,
    engine: LayoutEngine,
    scene: Scene,
    atlas: Atlas,
    text: Rc<RefCell<TextSystem>>,
    mask: ContentMask,
    listeners: Vec<(Rect, ClickListener)>,
    focusables: Vec<(FocusHandle, Rect)>,
    focused: Option<FocusHandle>,
    semantics: Vec<SemanticNode>,
    semantic_stack: Vec<usize>,
    frames: u64,
}

impl std::fmt::Debug for Window {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Window")
            .field("size", &self.size)
            .field("scale", &self.scale)
            .field("primitives", &self.scene.len())
            .field("focused", &self.focused)
            .finish()
    }
}

impl Window {
    /// A window of `size` logical pixels at `scale` device pixels per logical one, drawing text
    /// with `fonts`.
    pub fn new(fonts: FontCollection, size: Size, scale: f32) -> Window {
        let mut window = Window {
            size,
            scale: if scale.is_finite() && scale > 0.0 {
                scale
            } else {
                1.0
            },
            engine: LayoutEngine::new(),
            scene: Scene::new(),
            atlas: Atlas::new(1024),
            text: Rc::new(RefCell::new(TextSystem::new(fonts))),
            mask: ContentMask::default(),
            listeners: Vec::new(),
            focusables: Vec::new(),
            focused: None,
            semantics: Vec::new(),
            semantic_stack: Vec::new(),
            frames: 0,
        };
        window.resize(size, window.scale);
        window
    }

    pub fn resize(&mut self, size: Size, scale: f32) {
        self.size = size;
        if scale.is_finite() && scale > 0.0 {
            self.scale = scale;
        }
        let (w, h) = self.device_size();
        self.mask = ContentMask::new(Rect::from_xywh(0.0, 0.0, w as f32, h as f32));
    }

    pub fn size(&self) -> Size {
        self.size
    }
    pub fn scale(&self) -> f32 {
        self.scale
    }
    /// The target's size in device pixels.
    pub fn device_size(&self) -> (i32, i32) {
        (
            (self.size.width * self.scale).ceil().max(0.0) as i32,
            (self.size.height * self.scale).ceil().max(0.0) as i32,
        )
    }
    pub fn scene(&self) -> &Scene {
        &self.scene
    }
    pub fn atlas(&self) -> &Atlas {
        &self.atlas
    }
    pub fn atlas_mut(&mut self) -> &mut Atlas {
        &mut self.atlas
    }
    pub fn text_system(&self) -> Rc<RefCell<TextSystem>> {
        self.text.clone()
    }
    pub fn layout_engine(&mut self) -> &mut LayoutEngine {
        &mut self.engine
    }

    /// Lays out, prepaints and paints `root` over the whole window: the frame's scene.
    pub fn draw(&mut self, root: impl IntoElement) -> &Scene {
        let mut root = root.into_any();
        self.engine.clear();
        self.scene.clear();
        self.listeners.clear();
        self.focusables.clear();
        self.semantics.clear();
        self.semantic_stack.clear();
        self.atlas.begin_frame();
        let node = root.request_layout(self);
        self.engine.compute(node, self.size);
        let bounds = self.engine.absolute(node);
        root.prepaint(bounds, self);
        let whole = Rect::from_xywh(0.0, 0.0, self.size.width, self.size.height);
        self.begin_semantics(Role::Window, String::new(), whole, None);
        root.paint(bounds, self);
        self.end_semantics();
        self.text.borrow_mut().end_frame();
        self.frames += 1;
        if self.frames.is_multiple_of(64) {
            self.atlas.collect_garbage(128);
        }
        // A focused element gone from the frame loses the focus.
        if let Some(f) = self.focused
            && !self.focusables.iter().any(|(h, _)| *h == f)
        {
            self.focused = None;
        }
        &self.scene
    }

    /// A child's bounds from its layout node and its parent's bounds.
    pub fn child_bounds(&self, node: NodeId, parent: Rect) -> Rect {
        self.engine.layout(node).rect.translated(parent.origin)
    }

    /// Appends a primitive (device pixels), cut to the window.
    pub fn insert(&mut self, p: impl Into<Primitive>) {
        let mut p = p.into();
        let mask = self.mask;
        match &mut p {
            Primitive::Quad(x) => x.mask = mask,
            Primitive::Shadow(x) => x.mask = mask,
            Primitive::MonochromeSprite(x) => x.mask = mask,
            Primitive::ColorSprite(x) => x.mask = mask,
            Primitive::Picture(x) => x.mask = mask,
            Primitive::Path(x) => x.mask = mask,
            Primitive::Underline(x) => x.mask = mask,
        }
        self.scene.insert(p);
    }

    /// A glyph's tile in the window's atlas.
    pub fn glyph(
        &mut self,
        face: FaceId,
        glyph: u32,
        device_size: f32,
        subpixel: i32,
    ) -> Option<GlyphImage> {
        self.text
            .borrow_mut()
            .glyph(&mut self.atlas, face, glyph, device_size, subpixel)
    }

    pub fn on_click(&mut self, bounds: Rect, listener: Box<dyn FnMut(&mut Window)>) {
        self.listeners.push((bounds, listener));
    }

    pub fn register_focusable(&mut self, handle: FocusHandle, bounds: Rect) {
        self.focusables.push((handle, bounds));
    }

    /// Opens a node of the semantic tree under the current one; its children follow until
    /// `end_semantics`.
    pub fn begin_semantics(
        &mut self,
        role: Role,
        label: String,
        bounds: Rect,
        focus: Option<FocusHandle>,
    ) -> usize {
        let index = self.semantics.len();
        let parent = self.semantic_stack.last().copied();
        if let Some(p) = parent {
            self.semantics[p].children.push(index);
        }
        self.semantics.push(SemanticNode {
            role,
            label,
            bounds,
            focus,
            toggled: None,
            parent,
            children: Vec::new(),
        });
        self.semantic_stack.push(index);
        index
    }

    pub fn set_toggled(&mut self, node: usize, toggled: Option<bool>) {
        if let Some(n) = self.semantics.get_mut(node) {
            n.toggled = toggled;
        }
    }

    pub fn end_semantics(&mut self) {
        self.semantic_stack.pop();
    }

    pub fn semantics(&self) -> &[SemanticNode] {
        &self.semantics
    }

    pub fn focused(&self) -> Option<FocusHandle> {
        self.focused
    }

    pub fn focus(&mut self, handle: &FocusHandle) {
        self.focused = Some(*handle);
    }

    /// Tab: the next focusable element of the last frame, in paint order (the first after the
    /// last, or when nothing has the focus).
    pub fn focus_next(&mut self) {
        self.move_focus(true);
    }

    /// Shift+Tab.
    pub fn focus_previous(&mut self) {
        self.move_focus(false);
    }

    fn move_focus(&mut self, forward: bool) {
        let n = self.focusables.len();
        if n == 0 {
            return;
        }
        let at = self
            .focused
            .and_then(|f| self.focusables.iter().position(|(h, _)| *h == f));
        let next = match (at, forward) {
            (None, true) => 0,
            (None, false) => n - 1,
            (Some(i), true) => (i + 1) % n,
            (Some(i), false) => (i + n - 1) % n,
        };
        self.focused = Some(self.focusables[next].0);
    }

    /// A click at `p` (logical pixels): the topmost focusable element under it takes the focus,
    /// the topmost listener under it is called. True when a listener was.
    pub fn click(&mut self, p: Point) -> bool {
        if let Some((h, _)) = self.focusables.iter().rev().find(|(_, r)| r.contains(p)) {
            self.focused = Some(*h);
        }
        let Some(i) = self.listeners.iter().rposition(|(r, _)| r.contains(p)) else {
            return false;
        };
        // The listener runs with the window; it is put back for another click before a frame.
        let (bounds, mut listener) = self.listeners.remove(i);
        listener(self);
        self.listeners.insert(i, (bounds, listener));
        true
    }

    /// The semantic tree as AccessKit's update (node ids: the nodes' indices + 1; bounds in device
    /// pixels).
    pub fn accesskit_update(&self) -> accesskit::TreeUpdate {
        let id = |i: usize| accesskit::NodeId(i as u64 + 1);
        let mut focus = id(0);
        let nodes = self
            .semantics
            .iter()
            .enumerate()
            .map(|(i, n)| {
                let mut node = accesskit::Node::new(n.role.accesskit());
                if !n.label.is_empty() {
                    node.set_label(n.label.clone());
                }
                let b = n.bounds.scaled(self.scale);
                node.set_bounds(accesskit::Rect {
                    x0: b.left() as f64,
                    y0: b.top() as f64,
                    x1: b.right() as f64,
                    y1: b.bottom() as f64,
                });
                node.set_children(n.children.iter().map(|&c| id(c)).collect::<Vec<_>>());
                if let Some(f) = n.focus {
                    node.add_action(accesskit::Action::Focus);
                    if self.focused == Some(f) {
                        focus = id(i);
                    }
                }
                if let Some(on) = n.toggled {
                    node.set_toggled(if on {
                        accesskit::Toggled::True
                    } else {
                        accesskit::Toggled::False
                    });
                }
                if n.role == crate::semantics::Role::Button {
                    node.add_action(accesskit::Action::Click);
                }
                (id(i), node)
            })
            .collect();
        accesskit::TreeUpdate {
            nodes,
            tree: Some(accesskit::Tree::new(id(0))),
            tree_id: accesskit::TreeId::ROOT,
            focus,
        }
    }
}
