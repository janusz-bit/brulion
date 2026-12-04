//! Elements (`ui/element.h`, docs/ATRAMENT.md D4, "A frame"): the tree a view's render() returns,
//! rebuilt for every frame. An element goes through three phases:
//!
//!   request_layout  makes its layout node (and its children's), returns its id
//!   prepaint        learns its bounds; registers hitboxes, updates element state, lays out text
//!   paint           appends primitives to the scene, registers event listeners
//!
//! `AnyElement` owns a type-erased element. Elements are identified across frames by their path of
//! ElementIds from the root — an explicit `id()` where the element has one, else its index among
//! its siblings — the key of their element state (window.rs).

use atrament_base::{HASH_SEED, Point, Rect, Size, hash_combine, hash_str};
use atrament_layout::{
    AlignItems, AvailableSpace, Display, FlexDirection, LayoutStyle, Length, NodeId,
};

use crate::app::App;
use crate::window::Window;

/// An element's identity across frames.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct ElementId(pub u64);

impl ElementId {
    pub fn named(name: &str) -> ElementId {
        ElementId(hash_str(name, HASH_SEED) | 1)
    }
    /// A name and a number: `ElementId::indexed("row", 12)`.
    pub fn indexed(name: &str, n: u64) -> ElementId {
        ElementId(hash_combine(hash_str(name, HASH_SEED), n) | 1)
    }
    pub fn number(n: u64) -> ElementId {
        ElementId(hash_combine(0x6e75_6d62_6572, n) | 1)
    }
    /// The id of an element without one of its own: its index among its siblings.
    pub fn sibling(index: u64) -> ElementId {
        ElementId(hash_combine(0x0073_6962_6c69_6e67, index) | 1)
    }
    pub fn is_valid(self) -> bool {
        self.0 != 0
    }
}

impl From<&str> for ElementId {
    fn from(name: &str) -> ElementId {
        ElementId::named(name)
    }
}

impl From<u64> for ElementId {
    fn from(n: u64) -> ElementId {
        ElementId::number(n)
    }
}

pub trait Element: 'static {
    /// Makes the element's layout node (its children's first) and returns it.
    fn request_layout(&mut self, window: &mut Window, cx: &mut App) -> NodeId;
    /// Learns the element's bounds (logical px, window coordinates).
    fn prepaint(&mut self, _bounds: Rect, _window: &mut Window, _cx: &mut App) {}
    /// Draws the element into the window's scene, registers its listeners.
    fn paint(&mut self, bounds: Rect, window: &mut Window, cx: &mut App);
    /// An explicit identity across frames (lists give their rows ids).
    fn id(&self) -> Option<ElementId> {
        None
    }
    /// Left out of the accessibility tree with all it holds.
    fn accessibility_hidden(&self) -> bool {
        false
    }
}

/// An element of any type, with its layout node and bounds for this frame.
pub struct AnyElement {
    element: Box<dyn Element>,
    layout: NodeId,
    bounds: Rect,
    sibling_index: u32,
}

impl std::fmt::Debug for AnyElement {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AnyElement")
            .field("layout", &self.layout)
            .field("bounds", &self.bounds)
            .finish()
    }
}

impl AnyElement {
    pub fn new(element: impl Element) -> AnyElement {
        AnyElement {
            element: Box::new(element),
            layout: atrament_layout::NO_NODE,
            bounds: Rect::default(),
            sibling_index: 0,
        }
    }

    /// Index among its siblings, the part of its path when it has no id (set by the parent).
    pub fn set_sibling_index(&mut self, i: u32) {
        self.sibling_index = i;
    }
    pub fn layout_id(&self) -> NodeId {
        self.layout
    }
    pub fn bounds(&self) -> Rect {
        self.bounds
    }
    pub fn element_id(&self) -> Option<ElementId> {
        self.element.id()
    }
    pub fn accessibility_hidden(&self) -> bool {
        self.element.accessibility_hidden()
    }

    fn path_id(&self) -> ElementId {
        self.element
            .id()
            .filter(|id| id.is_valid())
            .unwrap_or(ElementId::sibling(self.sibling_index as u64))
    }

    pub fn request_layout(&mut self, window: &mut Window, cx: &mut App) -> NodeId {
        window.push_element_id(self.path_id());
        self.layout = self.element.request_layout(window, cx);
        window.pop_element_id();
        self.layout
    }

    pub fn prepaint(&mut self, window: &mut Window, cx: &mut App) {
        window.push_element_id(self.path_id());
        self.bounds = window.layout_bounds(self.layout);
        self.element.prepaint(self.bounds, window, cx);
        window.pop_element_id();
    }

    pub fn paint(&mut self, window: &mut Window, cx: &mut App) {
        window.push_element_id(self.path_id());
        self.element.paint(self.bounds, window, cx);
        window.pop_element_id();
    }

    /// An element outside the parent's layout (an overlay, a list's row): its own layout tree laid
    /// out for `available`, then prepainted with `prepaint_at`.
    pub fn layout_as_root(&mut self, available: Size, window: &mut Window, cx: &mut App) -> Size {
        self.layout_as_root_in(
            AvailableSpace::Definite(available.width),
            AvailableSpace::Definite(available.height),
            window,
            cx,
        )
    }

    pub fn layout_as_root_in(
        &mut self,
        width: AvailableSpace,
        height: AvailableSpace,
        window: &mut Window,
        cx: &mut App,
    ) -> Size {
        self.request_layout(window, cx);
        // A root fills a definite width (as a block fills its container) and takes the height of
        // its content: it is laid out as the stretched child of a column of that size.
        let mut wrapper = LayoutStyle {
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Stretch,
            ..LayoutStyle::default()
        };
        if let AvailableSpace::Definite(w) = width {
            wrapper.width = Length::Px(w);
        }
        if let AvailableSpace::Definite(h) = height {
            wrapper.height = Length::Px(h);
        }
        let child = self.layout;
        let engine = window.layout_engine();
        let root = engine.new_node(&wrapper, &[child]);
        engine.compute_in(root, width, height);
        engine.layout(child).rect.size
    }

    /// Prepaints a root laid out by `layout_as_root` at `origin` (window logical px).
    pub fn prepaint_at(&mut self, origin: Point, window: &mut Window, cx: &mut App) {
        window.push_element_offset(origin);
        self.prepaint(window, cx);
        window.pop_element_offset();
    }
}

/// Anything that converts to an element: elements, strings, views (`Entity<T: Render>`).
pub trait IntoElement {
    fn into_any(self) -> AnyElement;
}

impl<E: Element> IntoElement for E {
    fn into_any(self) -> AnyElement {
        AnyElement::new(self)
    }
}

impl IntoElement for AnyElement {
    fn into_any(self) -> AnyElement {
        self
    }
}

struct Empty;

impl Element for Empty {
    fn request_layout(&mut self, window: &mut Window, _cx: &mut App) -> NodeId {
        let style = LayoutStyle {
            display: Display::None,
            ..LayoutStyle::default()
        };
        window.request_layout(&style, &[])
    }
    fn paint(&mut self, _bounds: Rect, _window: &mut Window, _cx: &mut App) {}
}

/// An element that draws nothing and takes no space.
pub fn empty() -> AnyElement {
    AnyElement::new(Empty)
}
