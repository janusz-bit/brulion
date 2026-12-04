//! Elements (`ui/element.h`, docs/ATRAMENT.md D4, "A frame"): the tree a view's render() returns,
//! rebuilt for every frame. An element goes through three phases:
//!
//!   request_layout  makes its layout node (and its children's), returns its id
//!   prepaint        learns its bounds; lays out text
//!   paint           appends primitives to the scene, registers hitboxes, listeners, focus and
//!                   its node of the semantic tree
//!
//! Elements are identified across frames by an explicit `ElementId` where they have one.

use atrament_base::{HASH_SEED, Rect, hash_combine, hash_str};
use atrament_layout::NodeId;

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
    pub fn is_valid(self) -> bool {
        self.0 != 0
    }
}

pub trait Element {
    /// Makes the element's layout node (its children's first) and returns it.
    fn request_layout(&mut self, window: &mut Window) -> NodeId;
    /// Learns the element's bounds (logical pixels, from the window's top-left).
    fn prepaint(&mut self, _bounds: Rect, _window: &mut Window) {}
    /// Draws the element into the window's scene.
    fn paint(&mut self, bounds: Rect, window: &mut Window);
}

/// An element of any type.
pub type AnyElement = Box<dyn Element>;

pub trait IntoElement {
    fn into_any(self) -> AnyElement;
}

impl<E: Element + 'static> IntoElement for E {
    fn into_any(self) -> AnyElement {
        Box::new(self)
    }
}
