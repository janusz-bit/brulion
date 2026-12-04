//! Long lists (`ui/list.h`, `ui/measuredlist.h`, docs/ATRAMENT.md M1): only the rows in view
//! exist in a frame. A list of a million rows costs what its visible rows cost.
//!
//! `uniform_list` — every row as tall as `item_height()` (or the first row measured at the list's
//! width):
//!
//! ```ignore
//! uniform_list("results", results.len(), move |i, _, _| div().px(12.0).h(32.0).child(title(i)).into_any())
//!     .flex_1()
//! ```
//!
//! `list` — rows of different heights, each as tall as it lays out at the list's width. The
//! heights live outside the frame behind [`RowExtents`] ([`RowHeights`]: a Fenwick tree); the
//! list scrolls by an anchor — a row and an offset into it — so a row above the view measured for
//! the first time changes nothing on screen. A [`ListHandle`] shares the anchor with the view
//! (`scroll_to_row`, rows inserted or removed in front of it). The focused row stays in the frame
//! while scrolled away; each row is a list item for screen readers, described by its root.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use atrament_base::{Corners, Edges, Point, Rect, Size, TRANSPARENT, hash_combine, rgba};
use atrament_layout::{AvailableSpace, NodeId, Overflow};
use atrament_scene::{Background, ImageData};

use crate::accessibility::{AccessibilityAction, Role};
use crate::app::App;
use crate::div::ScrollState;
use crate::element::{AnyElement, Element, ElementId};
use crate::events::{DispatchPhase, PlatformInput};
use crate::style::{Style, Styled};
use crate::window::{HitboxBehavior, HitboxId, Window};

pub type RenderItem = Rc<dyn Fn(usize, &mut Window, &mut App) -> AnyElement>;
pub type RenderEdge = Rc<dyn Fn(&mut Window, &mut App) -> AnyElement>;

/// What a virtual list paints after its prepaint: its background, the rows in view and the
/// focused row kept outside it, the accessibility list with one item per row, the scroll bar,
/// and the wheel.
struct ListRowsPaint<'a> {
    bounds: Rect,
    style: &'a Style,
    label: &'a str,
    count: usize,
    scroll: Option<Rc<RefCell<ScrollState>>>,
    hitbox: HitboxId,
    rows: &'a mut [AnyElement],
    indices: &'a [usize],
    kept: Option<(&'a mut AnyElement, usize)>,
    header: Option<&'a mut AnyElement>,
    footer: Option<&'a mut AnyElement>,
}

/// Paints the rows; the index of the row painted with the focus, if any.
fn paint_list_rows(list: ListRowsPaint, window: &mut Window, cx: &mut App) -> Option<usize> {
    let bounds = list.bounds;
    let style = list.style;
    window.paint_quad(
        bounds,
        style.background,
        style.layout.border,
        style.border_color,
        style.corner_radii,
    );
    let inner = bounds
        .inset(&style.layout.padding)
        .inset(&style.layout.border);
    let node = if window.accessibility_enabled() {
        window.begin_accessibility_node(Role::List, bounds, 0)
    } else {
        None
    };
    if let Some(n) = node {
        let scroll = list.scroll.as_ref().map(|s| *s.borrow());
        let state = list.scroll.clone();
        let node = window.accessibility_node_mut(n).expect("begun");
        node.name = list.label.to_string();
        node.row_count = list.count as i64;
        if let Some(st) = scroll {
            node.scrolls = true;
            node.scroll_y = true;
            node.scroll_state = state;
            node.scroll_offset = st.offset;
            node.scroll_content = st.content;
            node.scroll_viewport = inner;
            if st.max_offset().y > 0.0 {
                node.actions |= AccessibilityAction::ScrollForward.bit()
                    | AccessibilityAction::ScrollBackward.bit();
            }
        }
    }
    window.push_content_mask(inner);
    let mut focused_row = None;
    let mut paint_row = |row: &mut AnyElement, index: usize, window: &mut Window, cx: &mut App| {
        // Each row is a list item known by its index; the row's root element describes it.
        let mut item = None;
        if node.is_some() && !row.accessibility_hidden() {
            item = window.begin_accessibility_node(
                Role::ListItem,
                row.bounds(),
                hash_combine(0x0072_6f77, index as u64) | 1,
            );
            if let Some(i) = item {
                let n = window.accessibility_node_mut(i).expect("begun");
                n.row_index = index as i64;
                n.adoptable = true;
            }
        }
        let mark = window.dispatch_node_mark();
        row.paint(window, cx);
        if window.focus_painted_since(mark) {
            focused_row = Some(index);
        }
        if item.is_some() {
            window.end_accessibility_node();
        }
    };
    if let Some(h) = list.header {
        h.paint(window, cx);
    }
    for (k, row) in list.rows.iter_mut().enumerate() {
        paint_row(row, list.indices[k], window, cx);
    }
    if let Some((kept, index)) = list.kept {
        paint_row(kept, index, window, cx);
    }
    if let Some(f) = list.footer {
        f.paint(window, cx);
    }
    window.pop_content_mask();
    if node.is_some() {
        window.end_accessibility_node();
    }
    if let Some(scroll) = &list.scroll {
        let st = *scroll.borrow();
        if st.content.height > st.viewport.height + 0.5 {
            let track = inner.height() - 4.0;
            let h = (track * st.viewport.height / st.content.height).max(24.0);
            let max = st.max_offset().y;
            let y = inner.top()
                + 2.0
                + if max > 0.0 {
                    (track - h) * st.offset.y / max
                } else {
                    0.0
                };
            window.paint_quad(
                Rect::from_xywh(inner.right() - 8.0, y, 6.0, h),
                Some(Background::solid(rgba(0x8080808c))),
                Edges::default(),
                TRANSPARENT,
                Corners::all(3.0),
            );
        }
    }
    let scroll = list.scroll;
    let hitbox = list.hitbox;
    window.on_mouse_event(move |input, phase, w, _| {
        let PlatformInput::ScrollWheel(wheel) = input else {
            return;
        };
        let Some(scroll) = &scroll else {
            return;
        };
        if phase != DispatchPhase::Bubble || !w.is_hovered(hitbox) {
            return;
        }
        if scroll.borrow_mut().scroll_by(Point {
            x: 0.0,
            y: wheel.delta.y,
        }) {
            w.refresh();
            w.stop_propagation();
        }
    });
    focused_row
}

/// Which row had the focus in the last frame.
#[derive(Default)]
struct FocusState {
    row: Option<usize>,
}

pub struct UniformList {
    id: ElementId,
    count: usize,
    render: RenderItem,
    style: Style,
    item_height: Option<f32>,
    scroll_handle: Option<Rc<RefCell<ScrollState>>>,
    label: String,
    hitbox: HitboxId,
    scroll: Option<Rc<RefCell<ScrollState>>>,
    first: usize,
    items: Vec<AnyElement>,
    indices: Vec<usize>,
    focus_state: Option<Rc<RefCell<FocusState>>>,
    kept: Option<(AnyElement, usize)>,
}

impl std::fmt::Debug for UniformList {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UniformList")
            .field("count", &self.count)
            .field("first", &self.first)
            .finish()
    }
}

pub fn uniform_list(
    id: impl Into<ElementId>,
    count: usize,
    render: impl Fn(usize, &mut Window, &mut App) -> AnyElement + 'static,
) -> UniformList {
    let mut style = Style::default();
    style.layout.overflow_y = Overflow::Scroll;
    UniformList {
        id: id.into(),
        count,
        render: Rc::new(render),
        style,
        item_height: None,
        scroll_handle: None,
        label: String::new(),
        hitbox: 0,
        scroll: None,
        first: 0,
        items: Vec::new(),
        indices: Vec::new(),
        focus_state: None,
        kept: None,
    }
}

impl Styled for UniformList {
    fn style_mut(&mut self) -> &mut Style {
        &mut self.style
    }
}

impl UniformList {
    pub fn item_height(mut self, h: f32) -> Self {
        self.item_height = Some(h);
        self
    }
    pub fn track_scroll(mut self, handle: &crate::div::ScrollHandle) -> Self {
        self.scroll_handle = Some(handle.shared());
        self
    }
    /// The list's accessible name.
    pub fn aria_label(mut self, name: &str) -> Self {
        self.label = name.to_string();
        self
    }
}

impl Element for UniformList {
    fn request_layout(&mut self, window: &mut Window, _cx: &mut App) -> NodeId {
        // Its rows are laid out on their own in prepaint: the list is a leaf sized by its style.
        window.request_layout(&self.style.layout, &[])
    }

    fn prepaint(&mut self, bounds: Rect, window: &mut Window, cx: &mut App) {
        self.hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal, false, true);
        let focus = window.element_state::<FocusState>();
        let st = match &self.scroll_handle {
            Some(h) => h.clone(),
            None => window.element_state::<ScrollState>(),
        };
        self.scroll = Some(st.clone());
        self.focus_state = Some(focus.clone());
        let inner = bounds
            .inset(&self.style.layout.padding)
            .inset(&self.style.layout.border);
        self.items.clear();
        self.indices.clear();
        self.kept = None;
        if self.count == 0 {
            {
                let mut s = st.borrow_mut();
                s.viewport = inner.size;
                s.content = Size::default();
                s.scroll_by(Point::default());
            }
            window.push_scroll_frame(st, inner, false, true, self.hitbox);
            window.pop_scroll_frame();
            return;
        }
        let mut row_height = self.item_height.unwrap_or(0.0);
        if row_height <= 0.0 {
            // The first row measured at the list's width (and dropped).
            let mut probe = (self.render)(0, window, cx);
            probe.set_sibling_index(0);
            row_height = probe
                .layout_as_root_in(
                    AvailableSpace::Definite(inner.width()),
                    AvailableSpace::MaxContent,
                    window,
                    cx,
                )
                .height
                .max(1.0);
        }
        let top = {
            let mut s = st.borrow_mut();
            s.viewport = inner.size;
            s.content = Size {
                width: inner.width(),
                height: row_height * self.count as f32,
            };
            s.scroll_by(Point::default());
            s.offset.y
        };
        self.first = ((top / row_height).floor().max(0.0) as usize).min(self.count - 1);
        let last = self
            .count
            .min(((top + inner.height()) / row_height).ceil() as usize + 1);
        window.push_content_mask(inner);
        let push_text = !self.style.text.is_empty();
        if push_text {
            window.push_text_style(&self.style.text);
        }
        window.push_scroll_frame(st.clone(), inner, false, true, self.hitbox);
        let row_size = Size {
            width: inner.width(),
            height: row_height,
        };
        for i in self.first..last {
            let mut row = (self.render)(i, window, cx);
            row.set_sibling_index(i as u32);
            row.layout_as_root(row_size, window, cx);
            row.prepaint_at(
                Point {
                    x: inner.left(),
                    y: inner.top() + i as f32 * row_height - top,
                },
                window,
                cx,
            );
            self.items.push(row);
            self.indices.push(i);
        }
        let kept = focus.borrow().row;
        if let Some(k) = kept
            && window.focused_id() != 0
            && k < self.count
            && (k < self.first || k >= last)
        {
            let mut row = (self.render)(k, window, cx);
            row.set_sibling_index(k as u32);
            row.layout_as_root(row_size, window, cx);
            row.prepaint_at(
                Point {
                    x: inner.left(),
                    y: inner.top() + k as f32 * row_height - top,
                },
                window,
                cx,
            );
            self.kept = Some((row, k));
        }
        window.pop_scroll_frame();
        if push_text {
            window.pop_text_style();
        }
        window.pop_content_mask();
    }

    fn paint(&mut self, bounds: Rect, window: &mut Window, cx: &mut App) {
        let focused = paint_list_rows(
            ListRowsPaint {
                bounds,
                style: &self.style,
                label: &self.label,
                count: self.count,
                scroll: self.scroll.clone(),
                hitbox: self.hitbox,
                rows: &mut self.items,
                indices: &self.indices,
                kept: self.kept.as_mut().map(|(e, i)| (e, *i)),
                header: None,
                footer: None,
            },
            window,
            cx,
        );
        if let Some(f) = &self.focus_state {
            f.borrow_mut().row = focused;
        }
    }

    fn id(&self) -> Option<ElementId> {
        Some(self.id)
    }
}

impl UniformList {
    /// The rows of the last prepaint (tests): the first shown and how many.
    pub fn first_visible(&self) -> usize {
        self.first
    }
    pub fn visible_count(&self) -> usize {
        self.items.len()
    }
}

// --- RowExtents and RowHeights -------------------------------------------------------------------

/// The heights of a list's rows, kept outside the frame.
pub trait RowExtents {
    fn count(&self) -> usize;
    /// Where `row` starts: the sum of the heights before it. `offset_of(count())` is the total.
    fn offset_of(&self, row: usize) -> f32;
    /// Measured, or the estimate.
    fn height_of(&self, row: usize) -> f32;
    fn is_measured(&self, row: usize) -> bool;
    /// The row whose span holds `y`, never one of height 0; above the first such row, the first,
    /// at or past the end, the last; `count()` when no row has a height.
    fn row_at(&self, y: f32) -> usize;
    /// The list laid `row` out at its width: it is `height` tall.
    fn set_measured(&mut self, row: usize, height: f32);
    /// The width changed: every height is an estimate again until its row is laid out.
    fn mark_all_estimated(&mut self);
    fn total(&self) -> f32 {
        self.offset_of(self.count())
    }
    fn is_hidden(&self, row: usize) -> bool {
        self.is_measured(row) && self.height_of(row) <= 0.0
    }
}

const SCALE: f64 = 64.0;
const MIN_ROW_HEIGHT: f32 = 1.0;
const HEADER_SIBLING: u32 = 0xffff_fffe;
const FOOTER_SIBLING: u32 = 0xffff_ffff;

/// RowExtents over a Fenwick tree: offsets and `row_at` in O(log n), a height set in O(log n),
/// inserting and removing rows O(n). Heights are kept in 1/64 px so sums never drift.
#[derive(Clone, Debug, Default)]
pub struct RowHeights {
    heights: Vec<i64>,
    measured: Vec<bool>,
    /// 1-based.
    tree: Vec<i64>,
    measured_count: usize,
    top_bit: usize,
}

fn to_fixed(px: f32) -> i64 {
    if !(px > 0.0) {
        return 0;
    }
    (px as f64 * SCALE).round() as i64
}

impl RowHeights {
    pub fn new(count: usize, estimate: f32) -> RowHeights {
        let mut r = RowHeights::default();
        r.reset(count, estimate);
        r
    }
    fn prefix(&self, n: usize) -> i64 {
        let mut sum = 0;
        let mut i = n.min(self.heights.len());
        while i > 0 {
            sum += self.tree[i];
            i &= i - 1;
        }
        sum
    }
    fn add(&mut self, row: usize, delta: i64) {
        let mut i = row + 1;
        while i < self.tree.len() {
            self.tree[i] += delta;
            i += i.isolate_lowest_one();
        }
    }
    fn rebuild(&mut self) {
        let n = self.heights.len();
        self.tree = vec![0; n + 1];
        for i in 1..=n {
            self.tree[i] += self.heights[i - 1];
            let j = i + i.isolate_lowest_one();
            if j <= n {
                self.tree[j] += self.tree[i];
            }
        }
        self.top_bit = 1;
        while self.top_bit * 2 <= n {
            self.top_bit *= 2;
        }
        self.measured_count = self.measured.iter().filter(|&&m| m).count();
    }
    /// `count` rows estimated at `estimate`, nothing else.
    pub fn reset(&mut self, count: usize, estimate: f32) {
        self.heights = vec![to_fixed(estimate); count];
        self.measured = vec![false; count];
        self.rebuild();
    }
    pub fn set_height(&mut self, row: usize, height: f32, measured: bool) {
        if row >= self.heights.len() {
            return;
        }
        let h = to_fixed(height);
        if h != self.heights[row] {
            self.add(row, h - self.heights[row]);
            self.heights[row] = h;
        }
        if measured != self.measured[row] {
            if measured {
                self.measured_count += 1;
            } else {
                self.measured_count -= 1;
            }
            self.measured[row] = measured;
        }
    }
    /// Its content changed: the last height is the estimate.
    pub fn set_estimated(&mut self, row: usize) {
        if row < self.measured.len() && self.measured[row] {
            self.measured[row] = false;
            self.measured_count -= 1;
        }
    }
    pub fn hide(&mut self, row: usize) {
        self.set_height(row, 0.0, true);
    }
    /// Before `row` (clamped).
    pub fn insert(&mut self, row: usize, n: usize, estimate: f32) {
        let row = row.min(self.heights.len());
        let h = to_fixed(estimate);
        self.heights.splice(row..row, std::iter::repeat_n(h, n));
        self.measured
            .splice(row..row, std::iter::repeat_n(false, n));
        self.rebuild();
    }
    pub fn remove(&mut self, row: usize, n: usize) {
        let row = row.min(self.heights.len());
        let n = n.min(self.heights.len() - row);
        self.heights.drain(row..row + n);
        self.measured.drain(row..row + n);
        self.rebuild();
    }
    pub fn measured_count(&self) -> usize {
        self.measured_count
    }
}

impl RowExtents for RowHeights {
    fn count(&self) -> usize {
        self.heights.len()
    }
    fn offset_of(&self, row: usize) -> f32 {
        (self.prefix(row) as f64 / SCALE) as f32
    }
    fn height_of(&self, row: usize) -> f32 {
        self.heights
            .get(row)
            .map_or(0.0, |&h| (h as f64 / SCALE) as f32)
    }
    fn is_measured(&self, row: usize) -> bool {
        self.measured.get(row).copied().unwrap_or(false)
    }
    fn row_at(&self, y: f32) -> usize {
        let n = self.heights.len();
        let total = self.prefix(n);
        if n == 0 || total == 0 {
            return n;
        }
        let mut rem = to_fixed(y).clamp(0, total - 1);
        let mut pos = 0;
        let mut bit = self.top_bit;
        while bit > 0 {
            if pos + bit <= n && self.tree[pos + bit] <= rem {
                pos += bit;
                rem -= self.tree[pos];
            }
            bit >>= 1;
        }
        pos.min(n - 1)
    }
    fn set_measured(&mut self, row: usize, height: f32) {
        self.set_height(row, height, true);
    }
    fn mark_all_estimated(&mut self) {
        // Hidden rows stay hidden: their 0 is no estimate.
        for i in 0..self.heights.len() {
            if self.heights[i] > 0 {
                self.measured[i] = false;
            }
        }
        self.measured_count = self.measured.iter().filter(|&&m| m).count();
    }
}

// --- ListHandle --------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ListPosition {
    /// The row's top at the view's top.
    #[default]
    Start,
    Center,
    /// The row's bottom at the view's bottom.
    End,
    /// The least scroll that shows it (none when it is in view).
    Nearest,
}

/// A part of a row: from `top` px below the row's top, `height` px tall.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RowPart {
    pub top: f32,
    pub height: f32,
}

/// Where the part is, asked once the list laid the row out in the frame that scrolls to it.
pub type RowPartResolver = Rc<dyn Fn(&mut Window) -> Option<RowPart>>;

pub struct ListState {
    pub scroll: Rc<RefCell<ScrollState>>,
    pub anchor_row: usize,
    /// From the anchor row's top to the view's top (may be < 0).
    pub anchor_into: f32,
    /// The y the last frame drew.
    pub last_y: f32,
    /// The width the rows were measured at.
    pub width: f32,
    /// And the fonts' generation.
    pub fonts: u64,
    pub at_end: bool,
    pub at_top: bool,
    pub leading: f32,
    pub trailing: f32,
    pub focused_row: Option<usize>,
    pub scroll_to: Option<usize>,
    pub scroll_to_position: ListPosition,
    pub scroll_to_part: Option<RowPartResolver>,
    pub scroll_to_above: f32,
    pub scroll_to_below: f32,
    pub part_row: usize,
    pub part: Option<RowPartResolver>,
    pub part_into: f32,
}

impl Default for ListState {
    fn default() -> Self {
        ListState {
            scroll: Rc::new(RefCell::new(ScrollState::default())),
            anchor_row: 0,
            anchor_into: 0.0,
            last_y: 0.0,
            width: -1.0,
            fonts: 0,
            at_end: false,
            at_top: true,
            leading: 0.0,
            trailing: 0.0,
            focused_row: None,
            scroll_to: None,
            scroll_to_position: ListPosition::Start,
            scroll_to_part: None,
            scroll_to_above: 0.0,
            scroll_to_below: 0.0,
            part_row: 0,
            part: None,
            part_into: 0.0,
        }
    }
}

impl std::fmt::Debug for ListState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ListState")
            .field("anchor_row", &self.anchor_row)
            .field("anchor_into", &self.anchor_into)
            .finish()
    }
}

/// The scroll position of a `list()` shared with the view that owns it.
#[derive(Clone, Debug, Default)]
pub struct ListHandle(Rc<RefCell<ListState>>);

impl ListHandle {
    pub fn new() -> ListHandle {
        ListHandle::default()
    }
    /// The next frame shows `row` there.
    pub fn scroll_to_row(&self, row: usize, position: ListPosition) {
        let mut s = self.0.borrow_mut();
        s.scroll_to = Some(row);
        s.scroll_to_position = position;
        s.scroll_to_part = None;
        s.scroll_to_above = 0.0;
        s.scroll_to_below = 0.0;
    }
    /// The next frame shows a part of `row` there, with `above` / `below` px of air.
    pub fn scroll_to_row_part(
        &self,
        row: usize,
        part: RowPartResolver,
        position: ListPosition,
        above: f32,
        below: f32,
    ) {
        let mut s = self.0.borrow_mut();
        s.scroll_to = Some(row);
        s.scroll_to_position = position;
        s.scroll_to_part = Some(part);
        s.scroll_to_above = above.max(0.0);
        s.scroll_to_below = below.max(0.0);
    }
    /// The next frame keeps the view on a part of `row`, `into` px below its start (one frame).
    pub fn anchor_on_part(&self, row: usize, part: RowPartResolver, into: f32) {
        let mut s = self.0.borrow_mut();
        s.part_row = row;
        s.part = Some(part);
        s.part_into = into;
    }
    /// The next frame shows the list's very top, its header too.
    pub fn scroll_to_top(&self) {
        self.jump_to(0, 0.0, true);
    }
    /// The next frame shows the list's very end, and it stays there while rows are measured or
    /// added — until a scroll moves it.
    pub fn scroll_to_end(&self) {
        let mut s = self.0.borrow_mut();
        s.scroll_to = None;
        s.at_end = true;
    }
    /// The next frame puts the view's top `into` px below the top of `row`.
    pub fn scroll_to_anchor(&self, row: usize, into: f32) {
        self.jump_to(row, into, false);
    }
    pub fn anchor_row(&self) -> usize {
        self.0.borrow().anchor_row
    }
    pub fn anchor_into(&self) -> f32 {
        self.0.borrow().anchor_into
    }
    pub fn scroll(&self) -> ScrollState {
        *self.0.borrow().scroll.borrow()
    }
    pub fn at_end(&self) -> bool {
        self.0.borrow().at_end
    }
    /// Scrolls by `dy` px (clamped as the last frame measured); the list takes it next frame.
    pub fn scroll_by(&self, dy: f32) -> bool {
        self.0
            .borrow()
            .scroll
            .borrow_mut()
            .scroll_by(Point { x: 0.0, y: dy })
    }
    /// How far the list was scrolled since its last frame.
    pub fn scrolled_since_frame(&self) -> f32 {
        let s = self.0.borrow();
        let y = s.scroll.borrow().offset.y;
        y - s.last_y
    }
    /// The rows changed in front of the anchor: it follows its row.
    pub fn rows_inserted(&self, first: usize, n: usize) {
        let mut s = self.0.borrow_mut();
        // The top is sticky: a view at its very top shows rows inserted there.
        let at_top = s.anchor_row == 0 && s.anchor_into <= 0.0;
        if first < s.anchor_row || (first == s.anchor_row && !at_top) {
            s.anchor_row += n;
        }
        if let Some(f) = &mut s.focused_row
            && first <= *f
        {
            *f += n;
        }
        s.part = None;
    }
    pub fn rows_removed(&self, first: usize, n: usize) {
        let mut s = self.0.borrow_mut();
        if s.anchor_row >= first + n {
            s.anchor_row -= n;
        } else if s.anchor_row >= first {
            s.anchor_row = first;
            s.anchor_into = 0.0;
        }
        if let Some(f) = s.focused_row {
            if f >= first + n {
                s.focused_row = Some(f - n);
            } else if f >= first {
                s.focused_row = None;
            }
        }
        s.part = None;
    }
    fn jump_to(&self, row: usize, into: f32, top: bool) {
        let mut s = self.0.borrow_mut();
        s.part = None;
        s.scroll_to = None;
        s.at_end = false;
        s.at_top = top;
        s.anchor_row = row;
        s.anchor_into = into;
    }
}

// --- MeasuredList ------------------------------------------------------------------------------

pub struct MeasuredList {
    id: ElementId,
    extents: Rc<RefCell<dyn RowExtents>>,
    render: RenderItem,
    style: Style,
    handle: Option<ListHandle>,
    label: String,
    hitbox: HitboxId,
    state: Option<Rc<RefCell<ListState>>>,
    items: Vec<AnyElement>,
    indices: Vec<usize>,
    tops: Vec<f32>,
    kept: Option<(AnyElement, usize)>,
    render_header: Option<RenderEdge>,
    render_footer: Option<RenderEdge>,
    header: Option<AnyElement>,
    footer: Option<AnyElement>,
}

impl std::fmt::Debug for MeasuredList {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MeasuredList")
            .field("id", &self.id)
            .finish()
    }
}

/// A list of rows of different heights.
pub fn list(
    id: impl Into<ElementId>,
    extents: Rc<RefCell<dyn RowExtents>>,
    render: impl Fn(usize, &mut Window, &mut App) -> AnyElement + 'static,
) -> MeasuredList {
    let mut style = Style::default();
    style.layout.overflow_y = Overflow::Scroll;
    MeasuredList {
        id: id.into(),
        extents,
        render: Rc::new(render),
        style,
        handle: None,
        label: String::new(),
        hitbox: 0,
        state: None,
        items: Vec::new(),
        indices: Vec::new(),
        tops: Vec::new(),
        kept: None,
        render_header: None,
        render_footer: None,
        header: None,
        footer: None,
    }
}

impl Styled for MeasuredList {
    fn style_mut(&mut self) -> &mut Style {
        &mut self.style
    }
}

/// The parts of a frame's prepaint.
#[derive(Clone, Copy)]
struct Frame {
    inner: Rect,
    viewport: f32,
    n: usize,
}

impl MeasuredList {
    pub fn track_scroll(mut self, handle: &ListHandle) -> Self {
        self.handle = Some(handle.clone());
        self
    }
    pub fn aria_label(mut self, name: &str) -> Self {
        self.label = name.to_string();
        self
    }
    /// Above the first row, scrolling with the rows.
    pub fn header(
        mut self,
        render: impl Fn(&mut Window, &mut App) -> AnyElement + 'static,
    ) -> Self {
        self.render_header = Some(Rc::new(render));
        self
    }
    /// Below the last row, scrolling with the rows.
    pub fn footer(
        mut self,
        render: impl Fn(&mut Window, &mut App) -> AnyElement + 'static,
    ) -> Self {
        self.render_footer = Some(Rc::new(render));
        self
    }
    /// The rows of the last prepaint (tests): the first shown and how many.
    pub fn first_visible(&self) -> usize {
        self.indices.first().copied().unwrap_or(0)
    }
    pub fn visible_count(&self) -> usize {
        self.items.len()
    }

    fn st(&self) -> std::cell::RefMut<'_, ListState> {
        self.state.as_ref().expect("prepaint").borrow_mut()
    }

    /// Row `row` rendered and laid out at `width`; its height told to the extents.
    fn measure_row(&self, row: usize, width: f32, window: &mut Window, cx: &mut App) -> AnyElement {
        let mut e = (self.render)(row, window, cx);
        e.set_sibling_index(row as u32);
        let size = e.layout_as_root_in(
            AvailableSpace::Definite(width),
            AvailableSpace::MaxContent,
            window,
            cx,
        );
        let h = size.height.max(MIN_ROW_HEIGHT);
        let mut ex = self.extents.borrow_mut();
        if !ex.is_measured(row) || (ex.height_of(row) - h).abs() > 0.01 {
            ex.set_measured(row, h);
        }
        e
    }

    fn layout_rows(
        &mut self,
        y: f32,
        viewport: f32,
        inner: Rect,
        window: &mut Window,
        cx: &mut App,
    ) {
        let lead = self.st().leading;
        self.items.clear();
        self.indices.clear();
        self.tops.clear();
        let (n, first) = {
            let ex = self.extents.borrow();
            (ex.count(), ex.row_at(y - lead))
        };
        for i in first..n {
            // Measuring row i changes the offsets after it, never its own.
            let (top, hidden) = {
                let ex = self.extents.borrow();
                (lead + ex.offset_of(i), ex.is_hidden(i))
            };
            if top >= y + viewport && !self.items.is_empty() {
                break;
            }
            if hidden {
                continue;
            }
            let e = self.measure_row(i, inner.width(), window, cx);
            self.items.push(e);
            self.indices.push(i);
            self.tops.push(top);
        }
    }

    fn measure_edge(
        render: &Option<RenderEdge>,
        sibling: u32,
        width: f32,
        window: &mut Window,
        cx: &mut App,
    ) -> (Option<AnyElement>, f32) {
        let Some(render) = render else {
            return (None, 0.0);
        };
        let mut e = render(window, cx);
        e.set_sibling_index(sibling);
        let size = e.layout_as_root_in(
            AvailableSpace::Definite(width),
            AvailableSpace::MaxContent,
            window,
            cx,
        );
        (Some(e), size.height.max(0.0))
    }

    fn place_edges(
        &mut self,
        f: Frame,
        y: f32,
        rows_height: f32,
        window: &mut Window,
        cx: &mut App,
    ) {
        let lead = self.st().leading;
        if let Some(h) = &mut self.header {
            h.prepaint_at(
                Point {
                    x: f.inner.left(),
                    y: f.inner.top() - y,
                },
                window,
                cx,
            );
        }
        if let Some(ft) = &mut self.footer {
            ft.prepaint_at(
                Point {
                    x: f.inner.left(),
                    y: f.inner.top() + lead + rows_height - y,
                },
                window,
                cx,
            );
        }
    }

    fn clamped_y(&self, f: Frame) -> f32 {
        let st = self.state.as_ref().expect("prepaint").borrow();
        let ex = self.extents.borrow();
        let max_y = (st.leading + ex.total() + st.trailing - f.viewport).max(0.0);
        if st.at_end {
            return max_y;
        }
        if st.at_top {
            return 0.0;
        }
        (st.leading + ex.offset_of(st.anchor_row) + st.anchor_into).clamp(0.0, max_y)
    }

    fn anchor_on(
        &self,
        f: Frame,
        row: usize,
        mut position: ListPosition,
        into: f32,
        h: f32,
        y: f32,
    ) {
        let ex = self.extents.borrow();
        let mut st = self.st();
        let top = st.leading + ex.offset_of(row) + into;
        if position == ListPosition::Nearest && top >= y && h <= f.viewport {
            if top + h <= y + f.viewport {
                st.anchor_row = ex.row_at(y - st.leading).min(f.n - 1);
                st.anchor_into = y - st.leading - ex.offset_of(st.anchor_row);
                st.at_top = y <= 0.01;
                return;
            }
            position = ListPosition::End;
        }
        st.anchor_row = row;
        st.anchor_into = match position {
            ListPosition::Start | ListPosition::Nearest => into,
            ListPosition::Center => into + (h - f.viewport) / 2.0,
            ListPosition::End => into + h - f.viewport,
        };
    }

    fn anchor_for_scroll_to(&mut self, f: Frame, window: &mut Window, cx: &mut App) {
        let (row, position, part, above, below) = {
            let mut st = self.st();
            let row = st.scroll_to.take().expect("asked").min(f.n - 1);
            let r = (
                row,
                st.scroll_to_position,
                st.scroll_to_part.take(),
                st.scroll_to_above,
                st.scroll_to_below,
            );
            st.scroll_to_above = 0.0;
            st.scroll_to_below = 0.0;
            st.at_end = false;
            r
        };
        let y = self.clamped_y(f);
        self.st().at_top = false;
        let hidden = self.extents.borrow().is_hidden(row);
        if !hidden {
            self.measure_row(row, f.inner.width(), window, cx);
        }
        let mut h = if hidden {
            0.0
        } else {
            self.extents.borrow().height_of(row)
        };
        let mut into = 0.0;
        if !hidden
            && let Some(part) = part
            && let Some(p) = part(window)
        {
            into = p.top;
            h = p.height.max(0.0);
        }
        self.anchor_on(f, row, position, into - above, h + above + below, y);
    }

    fn anchor_on_part(
        &mut self,
        scrolled: f32,
        width: f32,
        window: &mut Window,
        cx: &mut App,
    ) -> bool {
        let (part, row) = {
            let mut st = self.st();
            let part = st.part.take();
            (part, st.part_row)
        };
        let Some(part) = part else {
            return false;
        };
        {
            let st = self.state.as_ref().expect("prepaint").borrow();
            let ex = self.extents.borrow();
            if st.scroll_to.is_some()
                || st.at_end
                || st.at_top
                || row >= ex.count()
                || ex.is_hidden(row)
            {
                return false;
            }
        }
        self.measure_row(row, width, window, cx);
        let Some(p) = part(window) else {
            return false;
        };
        let mut st = self.st();
        st.anchor_row = row;
        st.anchor_into = p.top + st.part_into + scrolled;
        true
    }

    fn anchor_at_offset(&self, old_lead: f32, viewport: f32) {
        let ex = self.extents.borrow();
        let mut st = self.st();
        let n = ex.count();
        let py = st.scroll.borrow().offset.y;
        let mut row = ex.row_at(py - old_lead);
        if row >= n {
            row = 0;
        } else {
            let mut k = row;
            while k < n && old_lead + ex.offset_of(k) < py + viewport {
                if ex.is_measured(k) && !ex.is_hidden(k) {
                    row = k;
                    break;
                }
                k += 1;
            }
        }
        st.anchor_row = row;
        st.anchor_into = py - old_lead - ex.offset_of(row);
    }

    fn prepaint_rows(&mut self, f: Frame, old_lead: f32, window: &mut Window, cx: &mut App) {
        // A new width or other fonts: every height an estimate again.
        let fonts = cx.text_system().borrow().fonts().generation();
        {
            let mut st = self.st();
            if st.width != f.inner.width() || st.fonts != fonts {
                if st.width >= 0.0 {
                    self.extents.borrow_mut().mark_all_estimated();
                }
                st.width = f.inner.width();
                st.fonts = fonts;
            }
            if st.anchor_row >= f.n {
                st.anchor_row = f.n - 1;
                st.anchor_into = 0.0;
            }
        }
        // Someone scrolled since the last frame: the anchor moves by as much.
        let (scrolled, moved) = {
            let mut st = self.st();
            let s = *st.scroll.borrow();
            let scrolled = s.offset.y - st.last_y;
            let moved = scrolled.abs() > 0.01;
            if moved {
                let py = s.offset.y;
                st.at_end = py > 0.0 && py >= s.max_offset().y - 0.5;
                st.at_top = py <= 0.01;
            }
            (scrolled, moved)
        };
        if !self.anchor_on_part(scrolled, f.inner.width(), window, cx) && moved {
            self.anchor_at_offset(old_lead, f.viewport);
        }
        if self.st().scroll_to.is_some() {
            self.anchor_for_scroll_to(f, window, cx);
        }
        // The focused row out of view stays in the frame: measured first.
        let kept = {
            let st = self.state.as_ref().expect("prepaint").borrow();
            st.focused_row.filter(|&r| {
                window.focused_id() != 0 && r < f.n && !self.extents.borrow().is_hidden(r)
            })
        };
        let kept_row = kept.map(|k| self.measure_row(k, f.inner.width(), window, cx));
        if self.st().at_end {
            // The rows that fill the view from the bottom up, measured first.
            let mut filled = self.st().trailing;
            for i in (0..f.n).rev() {
                if filled >= f.viewport {
                    break;
                }
                if self.extents.borrow().is_hidden(i) {
                    continue;
                }
                self.measure_row(i, f.inner.width(), window, cx);
                filled += self.extents.borrow().height_of(i);
            }
        }
        // Laid out again at the clamped y while rows measured change it (a few passes at most).
        let mut y = self.clamped_y(f);
        for _ in 0..4 {
            self.layout_rows(y, f.viewport, f.inner, window, cx);
            let again = self.clamped_y(f);
            if (again - y).abs() < 0.5 {
                break;
            }
            y = again;
        }
        let total = {
            let ex = self.extents.borrow();
            let mut st = self.st();
            st.anchor_row = ex.row_at(y - st.leading).min(f.n - 1);
            st.anchor_into = y - st.leading - ex.offset_of(st.anchor_row);
            st.last_y = y;
            st.at_top = y <= 0.01;
            let content = st.leading + ex.total() + st.trailing;
            let mut s = st.scroll.borrow_mut();
            s.content = Size {
                width: f.inner.width(),
                height: content,
            };
            s.offset = Point { x: 0.0, y };
            ex.total()
        };
        let scroll = self.st().scroll.clone();
        window.push_content_mask(f.inner);
        window.push_scroll_frame(scroll, f.inner, false, true, self.hitbox);
        for (k, item) in self.items.iter_mut().enumerate() {
            item.prepaint_at(
                Point {
                    x: f.inner.left(),
                    y: f.inner.top() + self.tops[k] - y,
                },
                window,
                cx,
            );
        }
        if let (Some(k), Some(mut row)) = (kept, kept_row)
            && !self.indices.contains(&k)
        {
            let top = self.st().leading + self.extents.borrow().offset_of(k);
            row.prepaint_at(
                Point {
                    x: f.inner.left(),
                    y: f.inner.top() + top - y,
                },
                window,
                cx,
            );
            self.kept = Some((row, k));
        }
        self.place_edges(f, y, total, window, cx);
        window.pop_scroll_frame();
        window.pop_content_mask();
    }
}

impl Element for MeasuredList {
    fn request_layout(&mut self, window: &mut Window, _cx: &mut App) -> NodeId {
        window.request_layout(&self.style.layout, &[])
    }

    fn prepaint(&mut self, bounds: Rect, window: &mut Window, cx: &mut App) {
        self.hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal, false, true);
        let state = match &self.handle {
            Some(h) => h.0.clone(),
            None => window.element_state::<ListState>(),
        };
        self.state = Some(state);
        let inner = bounds
            .inset(&self.style.layout.padding)
            .inset(&self.style.layout.border);
        let n = self.extents.borrow().count();
        let f = Frame {
            inner,
            viewport: inner.height(),
            n,
        };
        self.items.clear();
        self.indices.clear();
        self.tops.clear();
        self.kept = None;
        self.st().scroll.borrow_mut().viewport = inner.size;
        let push_text = !self.style.text.is_empty();
        if push_text {
            window.push_text_style(&self.style.text);
        }
        let old_lead = self.st().leading;
        let (header, leading) = Self::measure_edge(
            &self.render_header,
            HEADER_SIBLING,
            inner.width(),
            window,
            cx,
        );
        let (footer, trailing) = Self::measure_edge(
            &self.render_footer,
            FOOTER_SIBLING,
            inner.width(),
            window,
            cx,
        );
        self.header = header;
        self.footer = footer;
        {
            let mut st = self.st();
            st.leading = leading;
            st.trailing = trailing;
        }
        if n == 0 {
            let scroll = {
                let mut st = self.st();
                let edges = st.leading + st.trailing;
                let y = {
                    let mut s = st.scroll.borrow_mut();
                    s.content = if edges > 0.0 {
                        Size {
                            width: inner.width(),
                            height: edges,
                        }
                    } else {
                        Size::default()
                    };
                    s.scroll_by(Point::default());
                    s.offset.y
                };
                st.anchor_row = 0;
                st.anchor_into = 0.0;
                st.last_y = y;
                st.at_top = y <= 0.01;
                st.scroll.clone()
            };
            let y = scroll.borrow().offset.y;
            window.push_content_mask(inner);
            window.push_scroll_frame(scroll, inner, false, true, self.hitbox);
            self.place_edges(f, y, 0.0, window, cx);
            window.pop_scroll_frame();
            window.pop_content_mask();
        } else {
            self.prepaint_rows(f, old_lead, window, cx);
        }
        if push_text {
            window.pop_text_style();
        }
    }

    fn paint(&mut self, bounds: Rect, window: &mut Window, cx: &mut App) {
        let count = self.extents.borrow().count();
        let scroll = self.state.as_ref().map(|s| s.borrow().scroll.clone());
        let focused = paint_list_rows(
            ListRowsPaint {
                bounds,
                style: &self.style,
                label: &self.label,
                count,
                scroll,
                hitbox: self.hitbox,
                rows: &mut self.items,
                indices: &self.indices,
                kept: self.kept.as_mut().map(|(e, i)| (e, *i)),
                header: self.header.as_mut(),
                footer: self.footer.as_mut(),
            },
            window,
            cx,
        );
        if let Some(s) = &self.state {
            s.borrow_mut().focused_row = focused;
        }
    }

    fn id(&self) -> Option<ElementId> {
        Some(self.id)
    }
}

/// How a picture fills its bounds (CSS's object-fit).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ObjectFit {
    /// Stretched to the bounds.
    Fill,
    /// All of it, letterboxed.
    #[default]
    Contain,
    /// The bounds filled, cropped.
    Cover,
    /// Contain, but never larger than its own size.
    ScaleDown,
}

/// A picture: `img(image).w(120.0).h(80.0).object_fit(ObjectFit::Cover).rounded(8.0)`. Without a
/// size it takes its own (one image pixel per logical pixel); with one side, the other from its
/// aspect ratio.
pub struct Img {
    image: Option<Arc<ImageData>>,
    style: Style,
    fit: ObjectFit,
    grayscale: bool,
    alt: String,
}

impl std::fmt::Debug for Img {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Img")
            .field("fit", &self.fit)
            .field("alt", &self.alt)
            .finish()
    }
}

pub fn img(image: Option<Arc<ImageData>>) -> Img {
    Img {
        image,
        style: Style::default(),
        fit: ObjectFit::Contain,
        grayscale: false,
        alt: String::new(),
    }
}

impl Img {
    pub fn object_fit(mut self, fit: ObjectFit) -> Self {
        self.fit = fit;
        self
    }
    pub fn grayscale(mut self, on: bool) -> Self {
        self.grayscale = on;
        self
    }
    /// What the picture shows, for a screen reader; without it the picture is decoration.
    pub fn alt(mut self, text: &str) -> Self {
        self.alt = text.to_string();
        self
    }

    /// Where the image goes inside `bounds` for a fit.
    pub fn fit_rect(image: Size, bounds: Rect, fit: ObjectFit) -> Rect {
        if image.is_empty() || bounds.is_empty() || fit == ObjectFit::Fill {
            return bounds;
        }
        let sx = bounds.width() / image.width;
        let sy = bounds.height() / image.height;
        let mut s = if fit == ObjectFit::Cover {
            sx.max(sy)
        } else {
            sx.min(sy)
        };
        if fit == ObjectFit::ScaleDown {
            s = s.min(1.0);
        }
        let size = Size {
            width: image.width * s,
            height: image.height * s,
        };
        Rect::new(
            Point {
                x: bounds.left() + (bounds.width() - size.width) / 2.0,
                y: bounds.top() + (bounds.height() - size.height) / 2.0,
            },
            size,
        )
    }
}

impl Styled for Img {
    fn style_mut(&mut self) -> &mut Style {
        &mut self.style
    }
}

impl Element for Img {
    fn request_layout(&mut self, window: &mut Window, _cx: &mut App) -> NodeId {
        let natural = self.image.as_ref().map_or(Size::default(), |i| Size {
            width: i.width as f32,
            height: i.height as f32,
        });
        window.request_measured_layout(
            &self.style.layout,
            Box::new(move |known_width, known_height, _, _| {
                // One side known: the other from the picture's aspect ratio.
                match (known_width, known_height) {
                    (Some(w), Some(h)) => Size {
                        width: w,
                        height: h,
                    },
                    _ if natural.is_empty() => Size {
                        width: known_width.unwrap_or(0.0),
                        height: known_height.unwrap_or(0.0),
                    },
                    (Some(w), None) => Size {
                        width: w,
                        height: w * natural.height / natural.width,
                    },
                    (None, Some(h)) => Size {
                        width: h * natural.width / natural.height,
                        height: h,
                    },
                    (None, None) => natural,
                }
            }),
        )
    }

    fn paint(&mut self, bounds: Rect, window: &mut Window, _cx: &mut App) {
        if !self.alt.is_empty()
            && window.accessibility_enabled()
            && let Some(n) = window.begin_accessibility_node(Role::Image, bounds, 0)
        {
            if let Some(node) = window.accessibility_node_mut(n) {
                node.name = self.alt.clone();
            }
            window.end_accessibility_node();
        }
        let Some(image) = self.image.clone() else {
            return;
        };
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
        let target = Img::fit_rect(
            Size {
                width: image.width as f32,
                height: image.height as f32,
            },
            bounds,
            self.fit,
        );
        // Cover crops: the bounds clip; the corners belong to the bounds, not to the larger
        // picture.
        window.push_content_mask(bounds);
        let corners = if self.fit == ObjectFit::Cover {
            Corners::default()
        } else {
            self.style.corner_radii
        };
        window.paint_picture(target, corners, image, 1.0, self.grayscale);
        window.pop_content_mask();
        if fade {
            window.pop_opacity();
        }
    }
}
