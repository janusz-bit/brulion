//! The engine (`layout/layout.h`'s LayoutEngine): the frame's nodes in flat storage with dense
//! ids, laid out by Taffy. A frame's tree is built anew (D4): `clear()` keeps the memory.

use std::cell::Cell;

use atrament_base::{Rect, Size, size};

use crate::style::{AvailableSpace, LayoutStyle, finite};

pub type NodeId = u32;
pub const NO_NODE: NodeId = u32::MAX;

/// A leaf's size: `known_width` / `known_height` are set when the layout already decided that
/// dimension (the result must then use it); the available space bounds the rest. A text leaf wraps
/// at a definite available width, takes its longest word for MinContent and its unwrapped width
/// for MaxContent. All sizes are of the leaf's content box (inside its padding and border).
pub type MeasureFunction =
    Box<dyn FnMut(Option<f32>, Option<f32>, AvailableSpace, AvailableSpace) -> Size>;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct NodeLayout {
    /// The border box, relative to the parent's border box.
    pub rect: Rect,
    /// The size of the content (its children's boxes and the padding), for scroll containers.
    pub content_size: Size,
}

/// A leaf's measure function, kept in Taffy's tree beside it.
struct Context {
    measure: MeasureFunction,
}

#[derive(Debug)]
struct Node {
    style: LayoutStyle,
    parent: NodeId,
    taffy: taffy::NodeId,
    layout: NodeLayout,
    /// Into LayoutEngine::child_ids.
    first_child: u32,
    child_count: u32,
}

pub struct LayoutEngine {
    tree: taffy::TaffyTree<Context>,
    nodes: Vec<Node>,
    child_ids: Vec<NodeId>,
    measure_calls: Cell<usize>,
    empty: NodeLayout,
    empty_style: LayoutStyle,
}

impl std::fmt::Debug for LayoutEngine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LayoutEngine")
            .field("nodes", &self.nodes.len())
            .finish()
    }
}

impl Default for LayoutEngine {
    fn default() -> Self {
        Self::new()
    }
}

fn available(a: AvailableSpace) -> taffy::AvailableSpace {
    match a {
        AvailableSpace::Definite(v) => taffy::AvailableSpace::Definite(finite(v).max(0.0)),
        AvailableSpace::MinContent => taffy::AvailableSpace::MinContent,
        AvailableSpace::MaxContent => taffy::AvailableSpace::MaxContent,
    }
}

fn from_taffy(a: taffy::AvailableSpace) -> AvailableSpace {
    match a {
        taffy::AvailableSpace::Definite(v) => AvailableSpace::Definite(v),
        taffy::AvailableSpace::MinContent => AvailableSpace::MinContent,
        taffy::AvailableSpace::MaxContent => AvailableSpace::MaxContent,
    }
}

impl LayoutEngine {
    pub fn new() -> Self {
        let mut tree = taffy::TaffyTree::new();
        // Fractional positions: the renderers snap what they draw (D15).
        tree.disable_rounding();
        LayoutEngine {
            tree,
            nodes: Vec::new(),
            child_ids: Vec::new(),
            measure_calls: Cell::new(0),
            empty: NodeLayout::default(),
            empty_style: LayoutStyle::default(),
        }
    }

    /// Forgets every node (keeps the memory); ids start again from 0.
    pub fn clear(&mut self) {
        self.tree.clear();
        self.nodes.clear();
        self.child_ids.clear();
        self.measure_calls.set(0);
    }

    fn push(&mut self, style: &LayoutStyle, taffy: taffy::NodeId, first_child: usize) -> NodeId {
        self.nodes.push(Node {
            style: style.clone(),
            parent: NO_NODE,
            taffy,
            layout: NodeLayout::default(),
            first_child: first_child as u32,
            child_count: (self.child_ids.len() - first_child) as u32,
        });
        (self.nodes.len() - 1) as NodeId
    }

    /// A container of `children`; children that do not exist yet, or have a parent already, are
    /// left out.
    pub fn new_node(&mut self, style: &LayoutStyle, children: &[NodeId]) -> NodeId {
        let id = self.nodes.len() as NodeId;
        let first = self.child_ids.len();
        let mut kids = Vec::with_capacity(children.len());
        for &c in children {
            if let Some(child) = self.nodes.get_mut(c as usize)
                && child.parent == NO_NODE
                && c != id
            {
                child.parent = id;
                kids.push(child.taffy);
                self.child_ids.push(c);
            }
        }
        let taffy = self
            .tree
            .new_with_children(style.to_taffy(false), &kids)
            .expect("Taffy's tree takes any node");
        self.push(style, taffy, first)
    }

    /// A leaf, measured by `measure` when it has one.
    pub fn new_leaf(&mut self, style: &LayoutStyle, measure: Option<MeasureFunction>) -> NodeId {
        let taffy = match measure {
            Some(measure) => self
                .tree
                .new_leaf_with_context(style.to_taffy(false), Context { measure }),
            None => self.tree.new_leaf(style.to_taffy(false)),
        }
        .expect("Taffy's tree takes any leaf");
        let first = self.child_ids.len();
        self.push(style, taffy, first)
    }

    /// Lays out the tree under `root` in a definite space (a window). The root is placed at (0, 0).
    pub fn compute(&mut self, root: NodeId, available: Size) {
        self.compute_in(
            root,
            AvailableSpace::Definite(available.width),
            AvailableSpace::Definite(available.height),
        );
    }

    /// The same with each axis's available space given explicitly (e.g. max-content height for a
    /// list that measures its rows).
    pub fn compute_in(&mut self, root: NodeId, width: AvailableSpace, height: AvailableSpace) {
        self.measure_calls.set(0);
        let Some(node) = self.nodes.get(root as usize) else {
            return;
        };
        let taffy_root = node.taffy;
        let root_style = node.style.to_taffy(true);
        let _ = self.tree.set_style(taffy_root, root_style);
        let calls = &self.measure_calls;
        let space = taffy::Size {
            width: available(width),
            height: available(height),
        };
        let _ = self.tree.compute_layout_with_measure(
            taffy_root,
            space,
            |inputs, _id, context, style| {
                taffy::compute_leaf_layout(
                    inputs,
                    style,
                    |_, _| 0.0,
                    |known, avail| {
                        let Some(Context { measure }) = context else {
                            return taffy::Size::ZERO;
                        };
                        calls.set(calls.get() + 1);
                        let s = measure(
                            known.width,
                            known.height,
                            from_taffy(avail.width),
                            from_taffy(avail.height),
                        );
                        taffy::Size {
                            width: finite(s.width).max(0.0),
                            height: finite(s.height).max(0.0),
                        }
                    },
                )
            },
        );
        // The rects of the subtree, out of Taffy's tree (a node not laid out keeps a zero rect).
        let mut stack = vec![root];
        while let Some(n) = stack.pop() {
            let taffy_id = self.nodes[n as usize].taffy;
            let l = self.tree.layout(taffy_id).copied().unwrap_or_default();
            let content = l.scrollable_overflow_rect;
            self.nodes[n as usize].layout = NodeLayout {
                rect: if n == root {
                    Rect::from_xywh(0.0, 0.0, l.size.width, l.size.height)
                } else {
                    Rect::from_xywh(l.location.x, l.location.y, l.size.width, l.size.height)
                },
                content_size: size(content.right.max(0.0), content.bottom.max(0.0)),
            };
            let node = &self.nodes[n as usize];
            let first = node.first_child as usize;
            stack.extend_from_slice(&self.child_ids[first..first + node.child_count as usize]);
        }
        // (The root's own style again, for a later compute of a tree it is inside.)
        let style = self.nodes[root as usize].style.to_taffy(false);
        let _ = self.tree.set_style(taffy_root, style);
    }

    pub fn layout(&self, node: NodeId) -> &NodeLayout {
        self.nodes
            .get(node as usize)
            .map_or(&self.empty, |n| &n.layout)
    }

    /// The border box relative to the root's origin.
    pub fn absolute(&self, node: NodeId) -> Rect {
        let Some(mut n) = self.nodes.get(node as usize) else {
            return Rect::default();
        };
        let mut r = n.layout.rect;
        while n.parent != NO_NODE {
            n = &self.nodes[n.parent as usize];
            r = r.translated(n.layout.rect.origin);
        }
        r
    }

    pub fn parent(&self, node: NodeId) -> NodeId {
        self.nodes.get(node as usize).map_or(NO_NODE, |n| n.parent)
    }

    pub fn style(&self, node: NodeId) -> &LayoutStyle {
        self.nodes
            .get(node as usize)
            .map_or(&self.empty_style, |n| &n.style)
    }

    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    /// How many times measure functions ran during the last compute().
    pub fn measure_calls(&self) -> usize {
        self.measure_calls.get()
    }
}
