//! The engine (`layout/layout.cpp`, `layout/engine.h`): the tree in flat vectors, the per-node
//! cache (Taffy's nine size slots and one layout slot, valid for one compute()), leaves and their
//! measure functions, the roots kept across frames. The flex algorithm is in flexbox.rs.

use atrament_base::{Edges, Rect, Size, fclamp, fmax, fmin, pt, size};

use crate::flexbox;
use crate::memo::{Fingerprint, LayoutMemo};
use crate::style::{AvailableSpace, Display, LayoutStyle, Length};

pub type NodeId = u32;
pub const NO_NODE: NodeId = u32::MAX;

/// A leaf's size: `known_width` / `known_height` are set when the layout already decided that
/// dimension (the result must then use it); the available space bounds the rest. A text leaf wraps
/// at a definite available width, takes its longest word for MinContent and its unwrapped width
/// for MaxContent. All sizes are of the leaf's content box (inside its padding and border). An
/// intrinsic width is asked for with a max-content available height. Sizes are taken to follow
/// fit-content: one that fits within the space it was measured in is reused for any smaller space
/// it still fits within, and a max-content size for any definite space it fits within.
pub type MeasureFunction =
    Box<dyn FnMut(Option<f32>, Option<f32>, AvailableSpace, AvailableSpace) -> Size>;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct NodeLayout {
    /// The border box, relative to the parent's border box.
    pub rect: Rect,
    /// The size of the content (children's margin boxes and padding), for scroll containers.
    pub content_size: Size,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MemoStats {
    /// Roots whose kept layout was used.
    pub hits: usize,
    /// Roots with a fingerprint laid out (and kept).
    pub misses: usize,
    /// Layouts kept now.
    pub kept: usize,
}

// --- lengths (engine.h) --------------------------------------------------------------------------

/// Every length is clamped to ±MAX_LENGTH, so sums and products of them stay finite in f32.
pub(crate) const MAX_LENGTH: f32 = 1e9;

pub(crate) fn rough_eq(a: f32, b: f32) -> bool {
    (a - b).abs() <= 1e-4 * fmax(1.0, a.abs())
}

/// NaN → 0; ±inf and beyond → ±MAX_LENGTH.
pub(crate) fn clamp_length(v: f32) -> f32 {
    if v.is_nan() {
        0.0
    } else {
        fclamp(v, -MAX_LENGTH, MAX_LENGTH)
    }
}

pub(crate) fn non_negative(v: f32) -> f32 {
    if v > 0.0 { fmin(v, MAX_LENGTH) } else { 0.0 }
}

pub(crate) fn non_negative_edges(e: &Edges) -> Edges {
    Edges::new(
        non_negative(e.top),
        non_negative(e.right),
        non_negative(e.bottom),
        non_negative(e.left),
    )
}

/// width, height, max-*, flex-basis: a negative value is invalid in CSS (auto / none); a
/// percentage of an indefinite size behaves as auto.
pub(crate) fn resolve_size(l: Length, base: Option<f32>) -> Option<f32> {
    match l {
        Length::Auto => None,
        Length::Px(v) => (v >= 0.0).then(|| fmin(v, MAX_LENGTH)),
        Length::Percent(v) => {
            if !(v >= 0.0) {
                return None;
            }
            base.map(|b| fmin(b * (fmin(v, 1e6) / 100.0), MAX_LENGTH))
        }
    }
}

/// min-width, min-height: auto (and an invalid value) stays None — the automatic minimum; a
/// percentage of an indefinite size resolves against zero (CSS Sizing 3, 5.2.1).
pub(crate) fn resolve_min_size(l: Length, base: Option<f32>) -> Option<f32> {
    if let Length::Percent(v) = l
        && base.is_none()
        && v >= 0.0
    {
        return Some(0.0);
    }
    resolve_size(l, base)
}

/// Margins and insets: may be negative; auto stays None; a percentage of an indefinite size is 0.
pub(crate) fn resolve_edge(l: Length, base: Option<f32>) -> Option<f32> {
    let clean = |v: f32| {
        if v.is_nan() {
            0.0
        } else {
            fclamp(v, -MAX_LENGTH, MAX_LENGTH)
        }
    };
    match l {
        Length::Auto => None,
        Length::Px(v) => Some(clean(v)),
        Length::Percent(v) => Some(match base {
            None => 0.0,
            Some(b) => clamp_length(b * (fclamp(clean(v), -1e6, 1e6) / 100.0)),
        }),
    }
}

/// CSS's clamp: max first, then min, so min wins when max < min.
pub(crate) fn clamp_opt(mut v: f32, lo: Option<f32>, hi: Option<f32>) -> f32 {
    if let Some(h) = hi {
        v = fmin(v, h);
    }
    if let Some(l) = lo {
        v = fmax(v, l);
    }
    v
}

pub(crate) fn minus(v: Option<f32>, d: f32) -> Option<f32> {
    v.map(|v| v - d)
}

pub(crate) fn aspect_ratio(s: &LayoutStyle) -> Option<f32> {
    s.aspect_ratio
        .filter(|r| *r > 0.0 && r.is_finite())
        .map(|r| fclamp(r, 1e-6, 1e6))
}

/// A negative (or NaN) flex factor is invalid in CSS: the initial value applies.
pub(crate) fn flex_factor(f: f32, initial: f32) -> f32 {
    if f >= 0.0 { fmin(f, f32::MAX) } else { initial }
}

/// The space for a node's children along one axis: its inner (content-box) size when that is
/// known, else what it was given minus its margins, clamped by its min/max, minus padding and
/// border.
pub(crate) fn inner_available(
    known: Option<f32>,
    available: AvailableSpace,
    margin_sum: f32,
    min_size: Option<f32>,
    max_size: Option<f32>,
    padding_border: f32,
) -> AvailableSpace {
    if let Some(k) = known {
        return AvailableSpace::Definite(fmax(0.0, k - padding_border));
    }
    let AvailableSpace::Definite(v) = available else {
        return available;
    };
    let outer = clamp_opt(clamp_length(v) - margin_sum, min_size, max_size);
    AvailableSpace::Definite(fmax(0.0, outer - padding_border))
}

// --- the inputs of laying out one node (engine.h) ------------------------------------------------

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct OptSize {
    pub width: Option<f32>,
    pub height: Option<f32>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum RunMode {
    /// Only the node's size is wanted (a measurement while its parent sizes its items).
    #[default]
    ComputeSize,
    /// The final size: the node's children are positioned too.
    PerformLayout,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum SizingMode {
    /// The node's own width, height, min-*, max-* and aspect ratio apply.
    #[default]
    InherentSize,
    /// Only its content counts: a flex item's flex base size and its automatic minimum size
    /// ignore the item's own sizes (CSS Flexbox 9.2.3 E, 4.5).
    ContentSize,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct LayoutInput {
    /// Border-box sizes the parent already decided.
    pub known: OptSize,
    /// The containing block's size, for percentages (None: indefinite).
    pub parent: OptSize,
    /// For the node's margin box.
    pub available_width: AvailableSpace,
    pub available_height: AvailableSpace,
    pub mode: RunMode,
    pub sizing: SizingMode,
}

impl Default for LayoutInput {
    fn default() -> Self {
        LayoutInput {
            known: OptSize::default(),
            parent: OptSize::default(),
            available_width: AvailableSpace::MaxContent,
            available_height: AvailableSpace::MaxContent,
            mode: RunMode::ComputeSize,
            sizing: SizingMode::InherentSize,
        }
    }
}

const NO_CACHE: u32 = u32::MAX;

/// One cached size of a node for one set of inputs (-1: not known / indefinite).
#[derive(Clone, Copy, Debug, Default)]
struct CacheEntry {
    known_width: f32,
    known_height: f32,
    available_width: f32,
    available_height: f32,
    parent_width: f32,
    parent_height: f32,
    result: Size,
    available_width_kind: u8,
    available_height_kind: u8,
    sizing: SizingMode,
}

/// Taffy's cache: nine slots for sizes, chosen by which dimensions are known and which available
/// spaces are min-content, and one for the last full layout. Valid only during the compute() that
/// wrote it (`generation`).
#[derive(Clone, Debug, Default)]
struct NodeCache {
    generation: u32,
    valid: u16,
    entries: [CacheEntry; 10],
}

const LAYOUT_SLOT: usize = 9;

pub(crate) struct Node {
    pub style: LayoutStyle,
    pub measure: Option<MeasureFunction>,
    pub layout: NodeLayout,
    pub parent: NodeId,
    /// Into Engine::child_ids.
    pub first_child: u32,
    pub child_count: u32,
    /// Into Engine::caches: containers and measured leaves only.
    cache: u32,
    /// Its own sizes or margins use percentages: the containing block's size is part of its key.
    own_percentages: bool,
    /// It has a width, height, min-*, max-* or aspect ratio: the sizing mode is part of its key.
    sized_by_style: bool,
    /// Every measured leaf of its subtree has a key: the memo may keep the subtree's layout.
    keyed: bool,
    /// A measured leaf's key (new_leaf_keyed).
    measure_key: u64,
    /// The subtree's fingerprint, made when a root asks the memo for it (compute_root): a frame
    /// whose roots the memo cannot keep (it is off, or a measured leaf has no key) hashes nothing.
    print: Option<Fingerprint>,
}

/// The node's own box for one layout input.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct OwnBox {
    pub padding: Edges,
    pub border: Edges,
    /// Auto margins as 0; the root's are ignored.
    pub margin: Edges,
    /// Padding + border.
    pub pb_width: f32,
    pub pb_height: f32,
    /// Its min and max sizes (InherentSize only), border box; min auto is None.
    pub min_width: Option<f32>,
    pub max_width: Option<f32>,
    pub min_height: Option<f32>,
    pub max_height: Option<f32>,
    /// Its border-box sizes decided before looking at the content: by the parent or its style.
    pub known_width: Option<f32>,
    pub known_height: Option<f32>,
}

/// The working memory of one level of nested flex layouts, reused frame after frame.
#[derive(Default)]
pub(crate) struct Scratch {
    pub items: Vec<flexbox::FlexItem>,
    pub lines: Vec<flexbox::FlexLine>,
    pub absolute: Vec<NodeId>,
}

pub(crate) struct Engine {
    pub nodes: Vec<Node>,
    pub child_ids: Vec<NodeId>,
    caches: Vec<NodeCache>,
    cache_count: u32,
    /// One per depth of nested flex layouts.
    pub scratch: Vec<Scratch>,
    pub depth: usize,
    generation: u32,
    measure_calls: usize,
    root: NodeId,
    memo: LayoutMemo,
    memo_on: bool,
    memo_check: bool,
}

fn is_percent(l: Length) -> bool {
    matches!(l, Length::Percent(_))
}

fn uses_own_percentages(s: &LayoutStyle) -> bool {
    [
        s.width,
        s.height,
        s.min_width,
        s.min_height,
        s.max_width,
        s.max_height,
        s.margin.top,
        s.margin.right,
        s.margin.bottom,
        s.margin.left,
    ]
    .into_iter()
    .any(is_percent)
}

fn sized_by_style(s: &LayoutStyle) -> bool {
    !s.width.is_auto()
        || !s.height.is_auto()
        || !s.min_width.is_auto()
        || !s.min_height.is_auto()
        || !s.max_width.is_auto()
        || !s.max_height.is_auto()
        || s.aspect_ratio.is_some()
}

fn encode(v: Option<f32>) -> f32 {
    v.unwrap_or(-1.0)
}

fn known_matches(query: Option<f32>, entry_known: f32, entry_result: f32) -> bool {
    match query {
        None => entry_known < 0.0,
        // A size computed without this dimension known, which came out at the asked value, is the
        // same size (Taffy's rule: it keeps nested measuring from repeating itself).
        Some(q) => (entry_known >= 0.0 && rough_eq(q, entry_known)) || rough_eq(q, entry_result),
    }
}

fn available_matches(query: AvailableSpace, kind: u8, value: f32, result: f32) -> bool {
    if query.kind() == kind && (kind != 0 || rough_eq(query.value(), value)) {
        return true;
    }
    // Sizes follow fit-content: a size that fit within the space it was computed in is the same
    // in a smaller space it still fits within, and a max-content size is the same in any definite
    // space it fits within.
    let AvailableSpace::Definite(q) = query else {
        return false;
    };
    if kind == 1 {
        return false;
    }
    let tolerance = 1e-4 * fmax(1.0, q.abs());
    result <= q + tolerance && (kind == 2 || (result <= value + tolerance && q <= value))
}

fn parent_matches(query: Option<f32>, entry: f32) -> bool {
    match query {
        Some(q) => entry >= 0.0 && rough_eq(q, entry),
        None => entry < 0.0,
    }
}

fn matches(e: &CacheEntry, input: &LayoutInput, node: &Node) -> bool {
    (e.sizing == input.sizing || !node.sized_by_style)
        && known_matches(input.known.width, e.known_width, e.result.width)
        && known_matches(input.known.height, e.known_height, e.result.height)
        && (input.known.width.is_some()
            || available_matches(
                input.available_width,
                e.available_width_kind,
                e.available_width,
                e.result.width,
            ))
        && (input.known.height.is_some()
            || available_matches(
                input.available_height,
                e.available_height_kind,
                e.available_height,
                e.result.height,
            ))
        && (!node.own_percentages
            || (parent_matches(input.parent.width, e.parent_width)
                && parent_matches(input.parent.height, e.parent_height)))
}

/// Taffy's slot choice: by the dimensions known, then by which available spaces are min-content.
fn size_slot(input: &LayoutInput) -> usize {
    let width = input.known.width.is_some();
    let height = input.known.height.is_some();
    let min_width = input.available_width == AvailableSpace::MinContent;
    let min_height = input.available_height == AvailableSpace::MinContent;
    match (width, height) {
        (true, true) => 0,
        (true, false) => {
            if min_height {
                2
            } else {
                1
            }
        }
        (false, true) => {
            if min_width {
                4
            } else {
                3
            }
        }
        (false, false) => 5 + usize::from(min_height) + 2 * usize::from(min_width),
    }
}

fn sanitized(s: Size) -> Size {
    size(non_negative(s.width), non_negative(s.height))
}

/// A leaf's content is its padding box (a measure function's result already fills the box).
fn set_leaf_layout(node: &mut Node, sz: Size) {
    let border = non_negative_edges(&node.style.border);
    node.layout.rect.size = sz;
    node.layout.content_size = size(
        fmax(0.0, sz.width - border.horizontal()),
        fmax(0.0, sz.height - border.vertical()),
    );
}

impl Engine {
    fn new() -> Self {
        Engine {
            nodes: Vec::new(),
            child_ids: Vec::new(),
            caches: Vec::new(),
            cache_count: 0,
            scratch: Vec::new(),
            depth: 0,
            generation: 0,
            measure_calls: 0,
            root: NO_NODE,
            memo: LayoutMemo::default(),
            memo_on: true,
            memo_check: std::env::var("ATRAMENT_LAYOUT_MEMO_CHECK").is_ok_and(|v| v == "1"),
        }
    }

    pub fn children(&self, id: NodeId) -> &[NodeId] {
        let n = &self.nodes[id as usize];
        &self.child_ids[n.first_child as usize..(n.first_child + n.child_count) as usize]
    }

    pub fn child(&self, id: NodeId, i: usize) -> NodeId {
        self.child_ids[self.nodes[id as usize].first_child as usize + i]
    }

    pub fn resolve_own_box(&self, id: NodeId, input: &LayoutInput) -> OwnBox {
        let s = &self.nodes[id as usize].style;
        let mut b = OwnBox {
            padding: non_negative_edges(&s.padding),
            border: non_negative_edges(&s.border),
            ..Default::default()
        };
        b.pb_width = b.padding.horizontal() + b.border.horizontal();
        b.pb_height = b.padding.vertical() + b.border.vertical();
        if id != self.root {
            // CSS: percentages of margins in both axes are of the containing block's width.
            let base = input.parent.width;
            let m = |l| resolve_edge(l, base).unwrap_or(0.0);
            b.margin = Edges::new(
                m(s.margin.top),
                m(s.margin.right),
                m(s.margin.bottom),
                m(s.margin.left),
            );
        }
        let mut style_width = None;
        let mut style_height = None;
        // The ratio transfers a known dimension in both modes (CSS Sizing 4).
        let ratio = aspect_ratio(s);
        if input.sizing == SizingMode::InherentSize {
            b.min_width = resolve_min_size(s.min_width, input.parent.width);
            b.max_width = resolve_size(s.max_width, input.parent.width);
            b.min_height = resolve_min_size(s.min_height, input.parent.height);
            b.max_height = resolve_size(s.max_height, input.parent.height);
            style_width = resolve_size(s.width, input.parent.width);
            style_height = resolve_size(s.height, input.parent.height);
            if let Some(r) = ratio {
                // From the used size of the other axis (CSS Sizing 4: after its min/max).
                match (style_width, style_height) {
                    (Some(w), None) => {
                        style_height =
                            Some(clamp_length(clamp_opt(w, b.min_width, b.max_width) / r))
                    }
                    (None, Some(h)) => {
                        style_width =
                            Some(clamp_length(clamp_opt(h, b.min_height, b.max_height) * r))
                    }
                    _ => {}
                }
            }
            let settle = |sz: Option<f32>, lo: Option<f32>, hi: Option<f32>| match sz {
                Some(v) => Some(clamp_opt(v, lo, hi)),
                // max ≤ min fixes the size
                None => match (lo, hi) {
                    (Some(l), Some(h)) if h <= l => Some(l),
                    _ => None,
                },
            };
            style_width = settle(style_width, b.min_width, b.max_width);
            style_height = settle(style_height, b.min_height, b.max_height);
        }
        b.known_width = input.known.width.or(style_width);
        b.known_height = input.known.height.or(style_height);
        if let Some(r) = ratio {
            match (b.known_width, b.known_height) {
                (Some(w), None) => {
                    b.known_height =
                        Some(clamp_opt(clamp_length(w / r), b.min_height, b.max_height))
                }
                (None, Some(h)) => {
                    b.known_width = Some(clamp_opt(clamp_length(h * r), b.min_width, b.max_width))
                }
                _ => {}
            }
        }
        // border-box sizing: the content box is never negative.
        b.known_width = b.known_width.map(|w| fmax(w, b.pb_width));
        b.known_height = b.known_height.map(|h| fmax(h, b.pb_height));
        b
    }

    /// Zero rects for a `display: none` node and its subtree.
    pub fn hide(&mut self, id: NodeId) {
        let mut stack = vec![id];
        while let Some(n) = stack.pop() {
            self.nodes[n as usize].layout = NodeLayout::default();
            let node = &self.nodes[n as usize];
            let first = node.first_child as usize;
            stack.extend_from_slice(&self.child_ids[first..first + node.child_count as usize]);
        }
    }

    fn lookup(&mut self, id: NodeId, input: &LayoutInput, full_layout: bool) -> Option<Size> {
        let node = &self.nodes[id as usize];
        if node.cache == NO_CACHE {
            return None;
        }
        let cache = &mut self.caches[node.cache as usize];
        if cache.generation != self.generation {
            cache.generation = self.generation;
            cache.valid = 0;
            return None;
        }
        if full_layout {
            // Only a full layout with the same inputs has positioned the children already.
            let e = &cache.entries[LAYOUT_SLOT];
            let valid = (cache.valid >> LAYOUT_SLOT) & 1 == 1;
            return (valid && matches(e, input, node)).then_some(e.result);
        }
        (0..=LAYOUT_SLOT)
            .find(|&i| (cache.valid >> i) & 1 == 1 && matches(&cache.entries[i], input, node))
            .map(|i| cache.entries[i].result)
    }

    fn store(&mut self, id: NodeId, input: &LayoutInput, full_layout: bool, sz: Size) {
        let node = &self.nodes[id as usize];
        if node.cache == NO_CACHE {
            return;
        }
        let cache = &mut self.caches[node.cache as usize];
        let slot = if full_layout {
            LAYOUT_SLOT
        } else {
            size_slot(input)
        };
        cache.entries[slot] = CacheEntry {
            known_width: encode(input.known.width),
            known_height: encode(input.known.height),
            available_width: input.available_width.value(),
            available_height: input.available_height.value(),
            available_width_kind: input.available_width.kind(),
            available_height_kind: input.available_height.kind(),
            parent_width: encode(input.parent.width),
            parent_height: encode(input.parent.height),
            result: sz,
            sizing: input.sizing,
        };
        cache.valid |= 1 << slot;
    }

    pub fn compute_node(&mut self, id: NodeId, input: &LayoutInput) -> Size {
        let node = &self.nodes[id as usize];
        if node.style.display == Display::None {
            if input.mode == RunMode::PerformLayout {
                self.hide(id);
            }
            return Size::default();
        }
        let leaf = node.child_count == 0;
        let full_layout = input.mode == RunMode::PerformLayout && !leaf;
        if let Some(hit) = self.lookup(id, input, full_layout) {
            if input.mode == RunMode::PerformLayout && leaf {
                set_leaf_layout(&mut self.nodes[id as usize], hit);
            }
            return hit;
        }
        let sz = sanitized(if leaf {
            self.compute_leaf(id, input)
        } else {
            flexbox::compute_flex(self, id, input)
        });
        self.store(id, input, full_layout, sz);
        sz
    }

    fn compute_leaf(&mut self, id: NodeId, input: &LayoutInput) -> Size {
        let b = self.resolve_own_box(id, input);
        let mut sz = if let (Some(w), Some(h)) = (b.known_width, b.known_height) {
            size(w, h)
        } else if self.nodes[id as usize].measure.is_some() {
            // The measure function sees the content box: padding and border are added back here.
            let width = inner_available(
                b.known_width,
                input.available_width,
                b.margin.horizontal(),
                b.min_width,
                b.max_width,
                b.pb_width,
            );
            let height = inner_available(
                b.known_height,
                input.available_height,
                b.margin.vertical(),
                b.min_height,
                b.max_height,
                b.pb_height,
            );
            let known_width = b.known_width.map(|w| w - b.pb_width);
            let known_height = b.known_height.map(|h| h - b.pb_height);
            self.measure_calls += 1;
            let measure = self.nodes[id as usize]
                .measure
                .as_mut()
                .expect("checked above");
            let measured = measure(known_width, known_height, width, height);
            size(
                b.known_width.unwrap_or_else(|| {
                    fmax(
                        b.pb_width,
                        clamp_opt(
                            non_negative(measured.width) + b.pb_width,
                            b.min_width,
                            b.max_width,
                        ),
                    )
                }),
                b.known_height.unwrap_or_else(|| {
                    fmax(
                        b.pb_height,
                        clamp_opt(
                            non_negative(measured.height) + b.pb_height,
                            b.min_height,
                            b.max_height,
                        ),
                    )
                }),
            )
        } else {
            size(
                b.known_width.unwrap_or_else(|| {
                    fmax(b.pb_width, clamp_opt(b.pb_width, b.min_width, b.max_width))
                }),
                b.known_height.unwrap_or_else(|| {
                    fmax(
                        b.pb_height,
                        clamp_opt(b.pb_height, b.min_height, b.max_height),
                    )
                }),
            )
        };
        sz = sanitized(sz);
        if input.mode == RunMode::PerformLayout {
            set_leaf_layout(&mut self.nodes[id as usize], sz);
        }
        sz
    }

    /// A root laid out, or its layout from the memo when its subtree and space are the same as a
    /// frame's before (checked against laying it out again in the checking mode).
    fn compute_root(&mut self, top: NodeId, width: AvailableSpace, height: AvailableSpace) {
        let keep = self.memo_on && self.nodes[top as usize].keyed;
        let print = if keep {
            self.fingerprint(top)
        } else {
            Fingerprint::default()
        };
        let kept = if keep {
            self.memo.find(&print, width, height).cloned()
        } else {
            None
        };
        if let Some(kept) = &kept
            && !self.memo_check
        {
            let mut next = 0;
            self.restore(top, kept, &mut next);
            return;
        }
        self.lay_out(top, width, height);
        if let Some(kept) = kept {
            let mut next = 0;
            self.verify(top, &kept, &mut next);
        } else if keep {
            let mut layouts = Vec::new();
            self.collect(top, &mut layouts);
            self.memo.store(print, width, height, layouts);
        }
    }

    /// The fingerprint of the subtree under `id` (made once a build: its style, its children's in
    /// order, a measured leaf's key).
    fn fingerprint(&mut self, id: NodeId) -> Fingerprint {
        if let Some(print) = self.nodes[id as usize].print {
            return print;
        }
        let node = &self.nodes[id as usize];
        let mut print = Fingerprint::of_style(&node.style);
        let (first, count) = (node.first_child as usize, node.child_count as usize);
        print.add(count as u64);
        for i in first..first + count {
            let child = self.fingerprint(self.child_ids[i]);
            print.add_child(&child);
        }
        let node = &mut self.nodes[id as usize];
        if node.measure.is_some() {
            print.keyed = node.keyed;
            if node.keyed {
                print.add(node.measure_key);
            }
        }
        node.print = Some(print);
        print
    }

    fn lay_out(&mut self, top: NodeId, width: AvailableSpace, height: AvailableSpace) {
        let definite = |a: AvailableSpace| match a {
            AvailableSpace::Definite(v) => Some(v),
            _ => None,
        };
        let mut input = LayoutInput {
            parent: OptSize {
                width: definite(width),
                height: definite(height),
            },
            available_width: width,
            available_height: height,
            ..Default::default()
        };
        // As a parent does with its items: the size first, then the layout at that size.
        let sz = self.compute_node(top, &input);
        input.known = OptSize {
            width: Some(sz.width),
            height: Some(sz.height),
        };
        input.mode = RunMode::PerformLayout;
        self.compute_node(top, &input);
        self.nodes[top as usize].layout.rect.origin = pt(0.0, 0.0);
    }

    /// The subtree's rects in the memo's order (the node, then each child's subtree).
    fn collect(&self, id: NodeId, into: &mut Vec<NodeLayout>) {
        into.push(self.nodes[id as usize].layout);
        for &child in self.children(id) {
            self.collect(child, into);
        }
    }

    fn restore(&mut self, id: NodeId, from: &[NodeLayout], next: &mut usize) {
        self.nodes[id as usize].layout = from[*next];
        *next += 1;
        for i in 0..self.nodes[id as usize].child_count as usize {
            let child = self.child(id, i);
            self.restore(child, from, next);
        }
    }

    /// The checking mode: a kept layout must be what laying the subtree out again gives.
    fn verify(&self, id: NodeId, from: &[NodeLayout], next: &mut usize) {
        let kept = from[*next];
        *next += 1;
        let now = self.nodes[id as usize].layout;
        assert!(
            kept == now,
            "atrament layout memo: node {id} kept {:?} but lays out at {:?}; its fingerprint misses \
             something its layout depends on",
            kept.rect,
            now.rect
        );
        for &child in self.children(id) {
            self.verify(child, from, next);
        }
    }
}

/// The layout engine: a frame's nodes (built anew every frame, `clear()` keeping the memory),
/// laid out by compute().
pub struct LayoutEngine {
    d: Engine,
}

impl std::fmt::Debug for LayoutEngine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LayoutEngine")
            .field("nodes", &self.d.nodes.len())
            .finish()
    }
}

impl Default for LayoutEngine {
    fn default() -> Self {
        Self::new()
    }
}

static EMPTY_LAYOUT: NodeLayout = NodeLayout {
    rect: Rect::from_xywh(0.0, 0.0, 0.0, 0.0),
    content_size: Size {
        width: 0.0,
        height: 0.0,
    },
};

impl LayoutEngine {
    pub fn new() -> Self {
        LayoutEngine { d: Engine::new() }
    }

    /// Forgets every node (keeps the memory); ids start again from 0. What the memo kept and the
    /// frame did not use goes.
    pub fn clear(&mut self) {
        let d = &mut self.d;
        d.nodes.clear();
        d.child_ids.clear();
        d.cache_count = 0;
        d.root = NO_NODE;
        d.measure_calls = 0;
        d.memo.end_frame();
    }

    /// A container of `children`; children must exist before their parent and have one parent:
    /// others are left out.
    pub fn new_node(&mut self, style: &LayoutStyle, children: &[NodeId]) -> NodeId {
        let d = &mut self.d;
        let id = d.nodes.len() as NodeId;
        let first_child = d.child_ids.len() as u32;
        for &child in children {
            if child >= id || d.nodes[child as usize].parent != NO_NODE {
                continue;
            }
            d.nodes[child as usize].parent = id;
            d.child_ids.push(child);
        }
        let child_count = d.child_ids.len() as u32 - first_child;
        let cache = if child_count > 0 {
            d.cache_count += 1;
            d.cache_count - 1
        } else {
            NO_CACHE
        };
        let keyed = d.child_ids[first_child as usize..]
            .iter()
            .all(|&c| d.nodes[c as usize].keyed);
        d.nodes.push(Node {
            style: style.clone(),
            measure: None,
            layout: NodeLayout::default(),
            parent: NO_NODE,
            first_child,
            child_count,
            cache,
            own_percentages: uses_own_percentages(style),
            sized_by_style: sized_by_style(style),
            keyed,
            measure_key: 0,
            print: None,
        });
        id
    }

    /// A leaf, measured by `measure` when it has one. Its root is laid out in every frame (no key:
    /// its size is the measure's, which says nothing of what it depends on).
    pub fn new_leaf(&mut self, style: &LayoutStyle, measure: Option<MeasureFunction>) -> NodeId {
        let id = self.new_node(style, &[]);
        if let Some(measure) = measure {
            let d = &mut self.d;
            let cache = d.cache_count;
            d.cache_count += 1;
            let node = &mut d.nodes[id as usize];
            node.measure = Some(measure);
            node.cache = cache;
            node.keyed = false;
        }
        id
    }

    /// A measured leaf whose measure depends only on its style and `measure_key` (a text's runs
    /// and paragraph style, its fonts' generation): a root holding only such leaves keeps its
    /// layout across frames.
    pub fn new_leaf_keyed(
        &mut self,
        style: &LayoutStyle,
        measure: MeasureFunction,
        measure_key: u64,
    ) -> NodeId {
        let id = self.new_leaf(style, Some(measure));
        let node = &mut self.d.nodes[id as usize];
        node.measure_key = measure_key;
        node.keyed = true;
        id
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
        let d = &mut self.d;
        d.measure_calls = 0;
        if root as usize >= d.nodes.len() {
            return;
        }
        if d.caches.len() < d.cache_count as usize {
            d.caches
                .resize(d.cache_count as usize, NodeCache::default());
        }
        d.generation = d.generation.wrapping_add(1);
        if d.generation == 0 {
            // Wrapped: no entry may look current.
            for cache in &mut d.caches {
                cache.generation = 0;
            }
            d.generation = 1;
        }
        d.root = root;
        let clean = |a: AvailableSpace| match a {
            AvailableSpace::Definite(v) => AvailableSpace::Definite(non_negative(v)),
            other => other,
        };
        d.compute_root(root, clean(width), clean(height));
    }

    pub fn layout(&self, node: NodeId) -> &NodeLayout {
        self.d
            .nodes
            .get(node as usize)
            .map_or(&EMPTY_LAYOUT, |n| &n.layout)
    }

    /// The border box relative to the root's origin.
    pub fn absolute(&self, node: NodeId) -> Rect {
        let Some(n) = self.d.nodes.get(node as usize) else {
            return Rect::default();
        };
        let mut r = n.layout.rect;
        let mut at = node;
        while at != self.d.root {
            let up = self.d.nodes[at as usize].parent;
            if up == NO_NODE {
                break;
            }
            r = r.translated(self.d.nodes[up as usize].layout.rect.origin);
            at = up;
        }
        r
    }

    pub fn parent(&self, node: NodeId) -> NodeId {
        self.d
            .nodes
            .get(node as usize)
            .map_or(NO_NODE, |n| n.parent)
    }

    pub fn style(&self, node: NodeId) -> &LayoutStyle {
        static DEFAULT: std::sync::OnceLock<LayoutStyle> = std::sync::OnceLock::new();
        self.d
            .nodes
            .get(node as usize)
            .map_or_else(|| DEFAULT.get_or_init(LayoutStyle::default), |n| &n.style)
    }

    pub fn node_count(&self) -> usize {
        self.d.nodes.len()
    }

    /// How many times measure functions ran during the last compute().
    pub fn measure_calls(&self) -> usize {
        self.d.measure_calls
    }

    /// The roots' layouts kept across frames (new_leaf_keyed): on by default.
    pub fn set_memo_enabled(&mut self, on: bool) {
        self.d.memo_on = on;
    }

    /// Lays a kept root out again anyway and panics, naming the node, when a rect differs — a
    /// fingerprint missing something the layout depends on; on from the start with
    /// ATRAMENT_LAYOUT_MEMO_CHECK=1.
    pub fn set_memo_check(&mut self, on: bool) {
        self.d.memo_check = on;
    }

    pub fn memo_stats(&self) -> MemoStats {
        MemoStats {
            hits: self.d.memo.hits(),
            misses: self.d.memo.misses(),
            kept: self.d.memo.len(),
        }
    }
}
