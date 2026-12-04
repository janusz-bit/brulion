//! The CSS Flexible Box Layout algorithm (https://www.w3.org/TR/css-flexbox-1/ §9) for the subset
//! lib.rs lists, ported from `layout/flexbox.cpp`, structured as Taffy's — every container may be
//! asked for its size many times (min-content, max-content, with one dimension known) before its
//! final layout; the engine's cache keeps that from repeating work. Section numbers in the comments
//! are the spec's.

use atrament_base::{Edges, Point, Rect, Size, fmax, fmin, size};

use crate::engine::*;
use crate::style::{
    AlignContent, AlignItems, AvailableSpace, Display, FlexDirection, FlexWrap, JustifyContent,
    LayoutStyle, Length, Overflow, PositionType,
};

const INFINITY: f32 = f32::INFINITY;
/// Items that fit a line exactly must not be pushed to the next one by rounding.
const LINE_EPSILON: f32 = 1e-3;

fn is_row(d: FlexDirection) -> bool {
    matches!(d, FlexDirection::Row | FlexDirection::RowReverse)
}

fn is_reverse(d: FlexDirection) -> bool {
    matches!(d, FlexDirection::RowReverse | FlexDirection::ColumnReverse)
}

fn resolved_align(self_: AlignItems, items: AlignItems) -> AlignItems {
    let mut a = if self_ == AlignItems::Auto {
        items
    } else {
        self_
    };
    if a == AlignItems::Auto {
        a = AlignItems::Stretch;
    }
    if a == AlignItems::Baseline {
        // Baselines are not supported: as flex-start (lib.rs).
        a = AlignItems::FlexStart;
    }
    a
}

/// The row's choice or the column's.
fn pick<T>(row: bool, a: T, b: T) -> T {
    if row { a } else { b }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Place {
    Start,
    Center,
    End,
}

fn placed(place: Place, start: f32, end: f32, sz: f32, margin_start: f32, margin_end: f32) -> f32 {
    match place {
        Place::Start => start + margin_start,
        Place::End => end - margin_end - sz,
        Place::Center => {
            start + margin_start + (end - start - sz - margin_start - margin_end) / 2.0
        }
    }
}

/// A flex item while its container is laid out (main/cross mapped from the direction; margins and
/// padding on the physical start and end sides of each axis).
#[derive(Clone, Copy, Debug)]
pub(crate) struct FlexItem {
    node: NodeId,
    align: AlignItems,
    scroll_container: bool,
    min_main_auto: bool,
    min_resolved: bool,
    basis_from_content: bool,
    frozen: bool,
    auto_main_start: bool,
    auto_main_end: bool,
    auto_cross_start: bool,
    auto_cross_end: bool,
    /// A row's item with percentages along the main axis.
    main_percentages: bool,
    basis_kind: AvailableSpace,
    grow: f32,
    shrink: f32,
    /// Its width/height, border box.
    size_main: Option<f32>,
    size_cross: Option<f32>,
    /// None: auto.
    min_main: Option<f32>,
    max_main: Option<f32>,
    min_cross: Option<f32>,
    max_cross: Option<f32>,
    aspect: Option<f32>,
    /// The cross size its content is measured with (9.2.3 E).
    content_known_cross: Option<f32>,
    margin_main_start: f32,
    margin_main_end: f32,
    margin_cross_start: f32,
    margin_cross_end: f32,
    pb_main: f32,
    pb_cross: f32,
    /// The flex base size, border box.
    basis: f32,
    /// Content box (what the shrink factor scales, 9.7).
    inner_basis: f32,
    /// The used min main size (min_resolved).
    resolved_min: f32,
    hypothetical_main: f32,
    target_main: f32,
    violation: f32,
    hypothetical_cross: f32,
    target_cross: f32,
    /// Of the border box within the content box.
    offset_main: f32,
    offset_cross: f32,
    used_margin_main_start: f32,
    used_margin_main_end: f32,
    used_margin_cross_start: f32,
    used_margin_cross_end: f32,
}

impl Default for FlexItem {
    fn default() -> Self {
        FlexItem {
            node: NO_NODE,
            align: AlignItems::Stretch,
            scroll_container: false,
            min_main_auto: false,
            min_resolved: false,
            basis_from_content: false,
            frozen: false,
            auto_main_start: false,
            auto_main_end: false,
            auto_cross_start: false,
            auto_cross_end: false,
            main_percentages: false,
            basis_kind: AvailableSpace::MaxContent,
            grow: 0.0,
            shrink: 1.0,
            size_main: None,
            size_cross: None,
            min_main: None,
            max_main: None,
            min_cross: None,
            max_cross: None,
            aspect: None,
            content_known_cross: None,
            margin_main_start: 0.0,
            margin_main_end: 0.0,
            margin_cross_start: 0.0,
            margin_cross_end: 0.0,
            pb_main: 0.0,
            pb_cross: 0.0,
            basis: 0.0,
            inner_basis: 0.0,
            resolved_min: 0.0,
            hypothetical_main: 0.0,
            target_main: 0.0,
            violation: 0.0,
            hypothetical_cross: 0.0,
            target_cross: 0.0,
            offset_main: 0.0,
            offset_cross: 0.0,
            used_margin_main_start: 0.0,
            used_margin_main_end: 0.0,
            used_margin_cross_start: 0.0,
            used_margin_cross_end: 0.0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct FlexLine {
    /// Items [begin, end).
    begin: usize,
    end: usize,
    cross_size: f32,
    cross_offset: f32,
}

fn stretched(item: &FlexItem) -> bool {
    item.align == AlignItems::Stretch
        && item.size_cross.is_none()
        && !item.auto_cross_start
        && !item.auto_cross_end
}

/// What the algorithm reads of the container's style (copied: the engine is borrowed mutably
/// while it runs).
#[derive(Clone, Copy)]
struct ContainerStyle {
    justify_content: JustifyContent,
    align_items: AlignItems,
    align_content: AlignContent,
}

struct FlexAlgorithm<'a> {
    e: &'a mut Engine,
    id: NodeId,
    input: LayoutInput,
    s: &'a mut Scratch,
    style: ContainerStyle,
    bx: OwnBox,
    row: bool,
    reverse: bool,
    wrap: bool,
    pb_main: f32,
    pb_cross: f32,
    /// Padding + border on the physical start side.
    pb_main_start: f32,
    pb_cross_start: f32,
    gap_main: f32,
    gap_cross: f32,
    /// The container's own, border box.
    min_main: Option<f32>,
    max_main: Option<f32>,
    min_cross: Option<f32>,
    max_cross: Option<f32>,
    known_main: Option<f32>,
    known_cross: Option<f32>,
    /// Content box, once definite.
    inner_main: Option<f32>,
    inner_cross: Option<f32>,
    /// What the items' percentages resolve against while they are measured.
    content_block: OptSize,
    /// For the items.
    avail_main: AvailableSpace,
    avail_cross: AvailableSpace,
    main: f32,
    cross: f32,
    content_size: Size,
}

impl<'a> FlexAlgorithm<'a> {
    fn new(e: &'a mut Engine, id: NodeId, input: LayoutInput, s: &'a mut Scratch) -> Self {
        let st: &LayoutStyle = &e.nodes[id as usize].style;
        let style = ContainerStyle {
            justify_content: st.justify_content,
            align_items: st.align_items,
            align_content: st.align_content,
        };
        let row = is_row(st.flex_direction);
        let reverse = is_reverse(st.flex_direction);
        let wrap = st.flex_wrap == FlexWrap::Wrap;
        let (row_gap, column_gap) = (st.row_gap, st.column_gap);
        let bx = e.resolve_own_box(id, &input);
        let p = bx.padding;
        let b = bx.border;
        // 9.2.2: the available main and cross space for the items.
        let width = inner_available(
            bx.known_width,
            input.available_width,
            bx.margin.horizontal(),
            bx.min_width,
            bx.max_width,
            bx.pb_width,
        );
        let height = inner_available(
            bx.known_height,
            input.available_height,
            bx.margin.vertical(),
            bx.min_height,
            bx.max_height,
            bx.pb_height,
        );
        let pb_main = pick(row, bx.pb_width, bx.pb_height);
        let pb_cross = pick(row, bx.pb_height, bx.pb_width);
        let known_main = pick(row, bx.known_width, bx.known_height);
        let known_cross = pick(row, bx.known_height, bx.known_width);
        FlexAlgorithm {
            e,
            id,
            input,
            s,
            style,
            bx,
            row,
            reverse,
            wrap,
            pb_main,
            pb_cross,
            pb_main_start: pick(row, p.left + b.left, p.top + b.top),
            pb_cross_start: pick(row, p.top + b.top, p.left + b.left),
            gap_main: non_negative(pick(row, column_gap, row_gap)),
            gap_cross: non_negative(pick(row, row_gap, column_gap)),
            min_main: pick(row, bx.min_width, bx.min_height),
            max_main: pick(row, bx.max_width, bx.max_height),
            min_cross: pick(row, bx.min_height, bx.min_width),
            max_cross: pick(row, bx.max_height, bx.max_width),
            known_main,
            known_cross,
            inner_main: known_main.map(|k| fmax(0.0, k - pb_main)),
            inner_cross: known_cross.map(|k| fmax(0.0, k - pb_cross)),
            content_block: OptSize::default(),
            avail_main: pick(row, width, height),
            avail_cross: pick(row, height, width),
            main: 0.0,
            cross: 0.0,
            content_size: size(p.horizontal(), p.vertical()),
        }
    }

    /// A single-line column whose width is not known (shrink-to-fit): its width is its
    /// content's, and its children's heights depend on the width they are stretched to.
    fn content_sized_column(&self) -> bool {
        !self.row && !self.wrap && self.known_cross.is_none()
    }

    fn main_of(&self, s: Size) -> f32 {
        if self.row { s.width } else { s.height }
    }
    fn cross_of(&self, s: Size) -> f32 {
        if self.row { s.height } else { s.width }
    }
    fn size_of(&self, main: f32, cross: f32) -> Size {
        if self.row {
            size(main, cross)
        } else {
            size(cross, main)
        }
    }
    fn opt_size_of(&self, main: Option<f32>, cross: Option<f32>) -> OptSize {
        if self.row {
            OptSize {
                width: main,
                height: cross,
            }
        } else {
            OptSize {
                width: cross,
                height: main,
            }
        }
    }
    fn inner_size(&self) -> OptSize {
        self.opt_size_of(self.inner_main, self.inner_cross)
    }

    fn run(&mut self) -> Size {
        if self.input.mode == RunMode::ComputeSize
            && let (Some(m), Some(c)) = (self.known_main, self.known_cross)
        {
            return self.size_of(m, c);
        }

        self.collect_children();
        for i in 0..self.s.items.len() {
            self.compute_base_size(i);
        }

        // 9.2.4: the main size of the container. A row (the inline axis) is fit-content: its
        // max-content size, at most the available space, at least its min-content size (9.9.1).
        // It is known before the items are broken into lines.
        let main_before_lines = self.known_main.is_some() || self.row;
        if main_before_lines {
            self.main = match self.known_main {
                Some(k) => k,
                None => {
                    let content = self.row_content_main();
                    self.clamp_container_main(content)
                }
            };
            self.inner_main = Some(fmax(0.0, self.main - self.pb_main));
            if self.input.mode == RunMode::ComputeSize
                && let Some(c) = self.known_cross
            {
                return self.size_of(self.main, c);
            }
            if self.known_main.is_none() {
                // The percentages that acted as auto for the row's intrinsic width resolve against
                // the width it got (as browsers lay out a shrink-to-fit box).
                self.content_block = self.inner_size();
                for i in 0..self.s.items.len() {
                    if !self.s.items[i].main_percentages {
                        continue;
                    }
                    let child = self.s.items[i].node;
                    self.s.items[i] = self.init_item(child);
                    self.compute_base_size(i);
                }
            }
        }

        // 9.3.5: lines. A column without a definite height breaks at its max-height, else not at
        // all (as browsers: an auto block size is the content's).
        let limit = match (self.inner_main, self.max_main) {
            (Some(i), _) => i,
            (None, Some(m)) => fmax(0.0, m - self.pb_main),
            (None, None) => INFINITY,
        };
        self.collect_lines(limit);

        if !main_before_lines {
            // A column's height is its content's: the longest line of hypothetical main sizes.
            let mut longest = 0.0f32;
            for l in 0..self.s.lines.len() {
                longest = fmax(longest, self.line_outer_hypothetical_main(l));
            }
            self.main = self.clamp_container_main(longest);
            self.inner_main = Some(fmax(0.0, self.main - self.pb_main));
            if self.input.mode == RunMode::ComputeSize
                && let Some(c) = self.known_cross
            {
                return self.size_of(self.main, c);
            }
        }

        // 9.3.6: resolving the flexible lengths.
        for l in 0..self.s.lines.len() {
            self.resolve_flexible_lengths(l);
        }

        // 9.4.7–8: hypothetical cross sizes and the lines' cross sizes. A single line in a
        // container of definite cross size is that size, so the items it stretches need no
        // measuring.
        let single_definite = !self.wrap && self.inner_cross.is_some();
        for l in 0..self.s.lines.len() {
            let line = self.s.lines[l];
            let mut line_cross = 0.0f32;
            for i in line.begin..line.end {
                if single_definite && stretched(&self.s.items[i]) {
                    continue;
                }
                self.compute_hypothetical_cross(i);
                let item = &self.s.items[i];
                line_cross = fmax(
                    line_cross,
                    item.hypothetical_cross + item.margin_cross_start + item.margin_cross_end,
                );
            }
            if single_definite {
                line_cross = self.inner_cross.expect("single definite");
            } else if !self.wrap {
                // A single line is clamped by the container's min and max cross size.
                line_cross = fmax(
                    0.0,
                    clamp_opt(
                        line_cross,
                        minus(self.min_cross, self.pb_cross),
                        minus(self.max_cross, self.pb_cross),
                    ),
                );
            }
            self.s.lines[l].cross_size = line_cross;
        }

        // 9.4.9: align-content: stretch grows the lines to a definite (or minimum) cross size.
        let line_count = self.s.lines.len() as f32;
        if self.wrap
            && self.style.align_content == AlignContent::Stretch
            && let Some(target) = self.known_cross.or(self.min_cross)
        {
            let inner = fmax(
                0.0,
                clamp_opt(target, self.min_cross, self.max_cross) - self.pb_cross,
            );
            let mut total = self.gap_cross * (line_count - 1.0);
            for line in self.s.lines.iter() {
                total += line.cross_size;
            }
            if total < inner {
                let extra = (inner - total) / line_count;
                for line in self.s.lines.iter_mut() {
                    line.cross_size += extra;
                }
            }
        }

        // 9.4.15: the container's cross size.
        let mut lines_cross = self.gap_cross * (line_count - 1.0);
        for line in self.s.lines.iter() {
            lines_cross += line.cross_size;
        }
        self.cross = match self.known_cross {
            Some(k) => k,
            None => fmax(
                self.pb_cross,
                clamp_opt(lines_cross + self.pb_cross, self.min_cross, self.max_cross),
            ),
        };
        self.inner_cross = Some(fmax(0.0, self.cross - self.pb_cross));
        if self.input.mode == RunMode::ComputeSize {
            return self.size_of(self.main, self.cross);
        }

        // 9.6.16: align-content places the lines (a multi-line container only).
        {
            let free_space = self.inner_cross.expect("set above") - lines_cross;
            let mut start = 0.0f32;
            let mut between = 0.0f32;
            if self.wrap {
                match self.style.align_content {
                    AlignContent::Stretch | AlignContent::FlexStart => {}
                    AlignContent::FlexEnd => start = free_space,
                    AlignContent::Center => start = free_space / 2.0,
                    AlignContent::SpaceBetween => {
                        if free_space > 0.0 && line_count > 1.0 {
                            between = free_space / (line_count - 1.0);
                        }
                    }
                    AlignContent::SpaceAround => {
                        // Fallback safe center: flex-start when overflowing.
                        if free_space > 0.0 {
                            between = free_space / line_count;
                            start = between / 2.0;
                        }
                    }
                }
            }
            let mut cursor = start;
            for line in self.s.lines.iter_mut() {
                line.cross_offset = cursor;
                cursor += line.cross_size + self.gap_cross + between;
            }
        }

        // 9.4.11 (the used cross sizes, stretching), 9.5.12 (main-axis alignment), 9.6.13–14.
        for l in 0..self.s.lines.len() {
            self.align_main(l);
            let line = self.s.lines[l];
            for i in line.begin..line.end {
                let item = &mut self.s.items[i];
                item.target_cross = if stretched(item) {
                    fmax(
                        item.pb_cross,
                        clamp_opt(
                            line.cross_size - item.margin_cross_start - item.margin_cross_end,
                            item.min_cross,
                            item.max_cross,
                        ),
                    )
                } else {
                    item.hypothetical_cross
                };
                align_cross(&line, item);
            }
        }

        // The items' own layouts at their final sizes (a stretched item is laid out again with
        // its definite cross size: text in a column wraps at the column's width), then absolute
        // children.
        for i in 0..self.s.items.len() {
            self.layout_item(i);
        }
        for i in 0..self.s.absolute.len() {
            let child = self.s.absolute[i];
            self.layout_absolute(child);
        }

        let sz = self.size_of(self.main, self.cross);
        let node = &mut self.e.nodes[self.id as usize];
        node.layout.rect.size = sz;
        node.layout.content_size = self.content_size;
        sz
    }

    fn collect_children(&mut self) {
        self.s.items.clear();
        self.s.lines.clear();
        self.s.absolute.clear();
        self.content_block = self.inner_size();
        for c in 0..self.e.nodes[self.id as usize].child_count as usize {
            let child = self.e.child(self.id, c);
            let cs = &self.e.nodes[child as usize].style;
            if cs.display == Display::None {
                if self.input.mode == RunMode::PerformLayout {
                    self.e.hide(child);
                }
                continue;
            }
            if cs.position == PositionType::Absolute {
                self.s.absolute.push(child);
                continue;
            }
            let item = self.init_item(child);
            self.s.items.push(item);
        }
    }

    fn init_item(&self, child: NodeId) -> FlexItem {
        let cs = &self.e.nodes[child as usize].style;
        let row = self.row;
        let mut item = FlexItem {
            node: child,
            align: resolved_align(cs.align_self, self.style.align_items),
            grow: flex_factor(cs.flex_grow, 0.0),
            shrink: flex_factor(cs.flex_shrink, 1.0),
            // 4.5: a scroll container's automatic minimum size is 0 (hidden in one axis makes the
            // other auto, so either axis counts).
            scroll_container: cs.overflow_x != Overflow::Visible
                || cs.overflow_y != Overflow::Visible,
            ..Default::default()
        };
        let padding = non_negative_edges(&cs.padding);
        let border = non_negative_edges(&cs.border);
        let pb_width = padding.horizontal() + border.horizontal();
        let pb_height = padding.vertical() + border.vertical();
        item.pb_main = if row { pb_width } else { pb_height };
        item.pb_cross = if row { pb_height } else { pb_width };

        // Percentages are of the container's content box (definite or not yet), margins' of its
        // width.
        let cb = self.content_block;
        let min_width = resolve_min_size(cs.min_width, cb.width);
        let max_width = resolve_size(cs.max_width, cb.width);
        let min_height = resolve_min_size(cs.min_height, cb.height);
        let max_height = resolve_size(cs.max_height, cb.height);
        let mut width = resolve_size(cs.width, cb.width);
        let mut height = resolve_size(cs.height, cb.height);
        item.aspect = aspect_ratio(cs);
        if let Some(r) = item.aspect {
            // From the used size of the other axis (CSS Sizing 4: after its min/max).
            match (width, height) {
                (Some(w), None) => {
                    height = Some(clamp_length(clamp_opt(w, min_width, max_width) / r))
                }
                (None, Some(h)) => {
                    width = Some(clamp_length(clamp_opt(h, min_height, max_height) * r))
                }
                _ => {}
            }
        }
        item.size_main = if row { width } else { height };
        item.size_cross = if row { height } else { width };
        item.min_main = if row { min_width } else { min_height };
        item.min_main_auto = item.min_main.is_none();
        item.max_main = if row { max_width } else { max_height };
        item.min_cross = if row { min_height } else { min_width };
        item.max_cross = if row { max_height } else { max_width };
        // Percentages along a row's main axis (all margins are of the width) wait for its width.
        let percent = |l: Length| matches!(l, Length::Percent(_));
        item.main_percentages = row
            && (percent(cs.flex_basis)
                || percent(cs.width)
                || percent(cs.min_width)
                || percent(cs.max_width)
                || percent(cs.margin.top)
                || percent(cs.margin.right)
                || percent(cs.margin.bottom)
                || percent(cs.margin.left));

        let top = resolve_edge(cs.margin.top, cb.width);
        let right = resolve_edge(cs.margin.right, cb.width);
        let bottom = resolve_edge(cs.margin.bottom, cb.width);
        let left = resolve_edge(cs.margin.left, cb.width);
        let (main_start, main_end) = if row { (left, right) } else { (top, bottom) };
        let (cross_start, cross_end) = if row { (top, bottom) } else { (left, right) };
        item.auto_main_start = main_start.is_none();
        item.auto_main_end = main_end.is_none();
        item.auto_cross_start = cross_start.is_none();
        item.auto_cross_end = cross_end.is_none();
        item.margin_main_start = main_start.unwrap_or(0.0);
        item.margin_main_end = main_end.unwrap_or(0.0);
        item.margin_cross_start = cross_start.unwrap_or(0.0);
        item.margin_cross_end = cross_end.unwrap_or(0.0);

        // 9.2.3 E, 9.8: the content is measured with the item's own cross size, or with the line's
        // when a single line of definite cross size stretches it — where the main size depends on
        // it: in a column (a height follows the width it wraps at) or through an aspect ratio. A
        // row's items are measured without, so their measurements stay the same when the row's
        // height becomes known.
        if let Some(c) = item.size_cross {
            item.content_known_cross = Some(fmax(
                item.pb_cross,
                clamp_opt(c, item.min_cross, item.max_cross),
            ));
        } else if !self.wrap
            && let Some(inner) = self.inner_cross
            && stretched(&item)
            && (!row || item.aspect.is_some())
        {
            item.content_known_cross = Some(fmax(
                item.pb_cross,
                clamp_opt(
                    inner - item.margin_cross_start - item.margin_cross_end,
                    item.min_cross,
                    item.max_cross,
                ),
            ));
        }
        item
    }

    fn measure_content_main(&mut self, i: usize, kind: AvailableSpace) -> f32 {
        let (node, content_known_cross) = {
            let it = &self.s.items[i];
            (it.node, it.content_known_cross)
        };
        let main_space = if kind == AvailableSpace::MinContent {
            AvailableSpace::MinContent
        } else {
            AvailableSpace::MaxContent
        };
        // Intrinsic widths do not depend on the height available (CSS Sizing 3, 5.1), so a row's
        // items are measured the same way while the row is measured and once its height is known;
        // intrinsic heights depend on the width a column offers.
        let q = LayoutInput {
            known: self.opt_size_of(None, content_known_cross),
            parent: self.content_block,
            available_width: if self.row {
                main_space
            } else {
                self.avail_cross
            },
            available_height: if self.row {
                AvailableSpace::MaxContent
            } else {
                main_space
            },
            mode: RunMode::ComputeSize,
            sizing: SizingMode::ContentSize,
        };
        let sz = self.e.compute_node(node, &q);
        self.main_of(sz)
    }

    /// 9.2.3: the flex base size and the hypothetical main size.
    fn compute_base_size(&mut self, i: usize) {
        let (node, size_main, aspect, content_known_cross) = {
            let it = &self.s.items[i];
            (it.node, it.size_main, it.aspect, it.content_known_cross)
        };
        let basis_length = self.e.nodes[node as usize].style.flex_basis;
        let mut basis = match basis_length {
            // invalid: auto
            Length::Px(_) => resolve_size(basis_length, None).or(size_main),
            // of an indefinite size: content (7.2.3)
            Length::Percent(_) => resolve_size(basis_length, self.inner_main),
            // the main size property; auto: content
            Length::Auto => size_main,
        };
        // B: an aspect ratio and a definite cross size.
        if basis.is_none()
            && let (Some(r), Some(c)) = (aspect, content_known_cross)
        {
            basis = Some(clamp_length(if self.row { c * r } else { c / r }));
        }
        match basis {
            Some(b) => {
                let item = &mut self.s.items[i];
                item.basis = fmax(b, item.pb_main);
                item.basis_from_content = false;
            }
            None => {
                // E: the content's max-content size (min-content when the container itself is
                // being sized under a min-content constraint).
                let kind = if self.avail_main == AvailableSpace::MinContent {
                    AvailableSpace::MinContent
                } else {
                    AvailableSpace::MaxContent
                };
                self.s.items[i].basis_kind = kind;
                let measured = self.measure_content_main(i, kind);
                let item = &mut self.s.items[i];
                item.basis = fmax(measured, item.pb_main);
                item.basis_from_content = true;
            }
        }
        let (basis, from_content, min_auto, max_main) = {
            let it = &mut self.s.items[i];
            it.inner_basis = it.basis - it.pb_main;
            (
                it.basis,
                it.basis_from_content,
                it.min_main_auto,
                it.max_main,
            )
        };
        // The base size clamped by the used min and max main sizes. A content-based base size is
        // never below the automatic minimum (min-content ≤ max-content), so that one is not
        // measured here.
        let hypothetical = if from_content && min_auto {
            match max_main {
                Some(m) => fmin(basis, m),
                None => basis,
            }
        } else {
            let minimum = self.min_main_size(i);
            clamp_opt(basis, Some(minimum), max_main)
        };
        let item = &mut self.s.items[i];
        item.hypothetical_main = fmax(hypothetical, item.pb_main);
    }

    /// 4.5: the used min main size; auto is the automatic minimum size — the min-content size,
    /// capped by the specified size and the max main size, 0 for scroll containers. Measured on
    /// first use.
    fn min_main_size(&mut self, i: usize) -> f32 {
        if self.s.items[i].min_resolved {
            return self.s.items[i].resolved_min;
        }
        let item = self.s.items[i];
        let mut minimum = 0.0f32;
        if !item.min_main_auto {
            minimum = item.min_main.expect("not auto");
        } else if !item.scroll_container {
            let mut content =
                if item.basis_from_content && item.basis_kind == AvailableSpace::MinContent {
                    item.basis
                } else {
                    self.measure_content_main(i, AvailableSpace::MinContent)
                };
            if let Some(s) = item.size_main {
                // The specified size suggestion.
                content = fmin(content, s);
            } else if let (Some(r), Some(c)) = (item.aspect, item.content_known_cross) {
                // The transferred size suggestion.
                content = fmin(content, if self.row { c * r } else { c / r });
            }
            if let Some(m) = item.max_main {
                content = fmin(content, m);
            }
            minimum = content;
        }
        let item = &mut self.s.items[i];
        item.resolved_min = fmax(minimum, item.pb_main);
        item.min_resolved = true;
        item.resolved_min
    }

    /// 9.9.1: an item's outer min-content or max-content contribution to its container's main
    /// size.
    fn contribution(&mut self, i: usize, min_content: bool) -> f32 {
        let kind = if min_content {
            AvailableSpace::MinContent
        } else {
            AvailableSpace::MaxContent
        };
        let item = self.s.items[i];
        let content = if let Some(s) = item.size_main {
            s
        } else if item.basis_from_content && item.basis_kind == kind {
            item.basis
        } else {
            fmax(self.measure_content_main(i, kind), item.pb_main)
        };
        // As browsers do (the 2016 change of 9.9.1): the flex base size is a floor for an item
        // that cannot shrink and a ceiling for one that cannot grow.
        let clamping_basis = match item.size_main {
            Some(s) => fmax(item.basis, s),
            None => item.basis,
        };
        let mut ceiling = item.max_main.unwrap_or(INFINITY);
        if item.grow == 0.0 {
            ceiling = fmin(ceiling, clamping_basis);
        }
        let mut v = fmin(content, ceiling);
        if item.shrink == 0.0 {
            v = fmax(v, clamping_basis);
        }
        // The automatic minimum is ≤ the content: it matters only when the content was capped.
        if !item.min_main_auto || v < content {
            v = fmax(v, self.min_main_size(i));
        }
        let item = &self.s.items[i];
        fmax(v, item.pb_main) + item.margin_main_start + item.margin_main_end
    }

    fn row_content_main(&mut self) -> f32 {
        let count = self.s.items.len();
        let gaps = if count > 1 {
            self.gap_main * (count - 1) as f32
        } else {
            0.0
        };
        let sum = |this: &mut Self, min_content: bool| {
            let mut total = gaps;
            for i in 0..count {
                total += this.contribution(i, min_content);
            }
            total
        };
        let largest_min = |this: &mut Self| {
            let mut largest = 0.0f32;
            for i in 0..count {
                largest = fmax(largest, this.contribution(i, true));
            }
            largest
        };
        match self.avail_main {
            AvailableSpace::MaxContent => sum(self, false),
            // A wrapping row puts each item on a line of its own.
            AvailableSpace::MinContent => {
                if self.wrap {
                    largest_min(self)
                } else {
                    sum(self, true)
                }
            }
            AvailableSpace::Definite(v) => {
                let max_content = sum(self, false);
                if max_content <= v {
                    return max_content;
                }
                let floor = if self.wrap {
                    largest_min(self)
                } else {
                    sum(self, true)
                };
                fmax(v, floor)
            }
        }
    }

    fn clamp_container_main(&self, inner_content: f32) -> f32 {
        fmax(
            self.pb_main,
            clamp_opt(inner_content + self.pb_main, self.min_main, self.max_main),
        )
    }

    fn collect_lines(&mut self, limit: f32) {
        self.s.lines.clear();
        let count = self.s.items.len();
        if !self.wrap {
            self.s.lines.push(FlexLine {
                begin: 0,
                end: count,
                ..Default::default()
            });
            return;
        }
        let mut begin = 0;
        let mut used = 0.0f32;
        for i in 0..count {
            let item = &self.s.items[i];
            let outer = item.hypothetical_main + item.margin_main_start + item.margin_main_end;
            if i > begin && used + self.gap_main + outer > limit + LINE_EPSILON {
                self.s.lines.push(FlexLine {
                    begin,
                    end: i,
                    ..Default::default()
                });
                begin = i;
                used = outer;
            } else {
                used += if i > begin { self.gap_main } else { 0.0 } + outer;
            }
        }
        self.s.lines.push(FlexLine {
            begin,
            end: count,
            ..Default::default()
        });
    }

    fn line_outer_hypothetical_main(&self, l: usize) -> f32 {
        let line = self.s.lines[l];
        let count = line.end - line.begin;
        let mut total = if count > 1 {
            self.gap_main * (count - 1) as f32
        } else {
            0.0
        };
        for item in &self.s.items[line.begin..line.end] {
            total += item.hypothetical_main + item.margin_main_start + item.margin_main_end;
        }
        total
    }

    /// 9.7: resolving flexible lengths — the freeze loop. Sums run in f64: flex factors may be
    /// huge, and a shrink factor is scaled by the inner base size.
    fn resolve_flexible_lengths(&mut self, l: usize) {
        let line = self.s.lines[l];
        if line.begin == line.end {
            return;
        }
        let range = line.begin..line.end;
        let n = range.len();
        let inner = self.inner_main.expect("the main size is known") as f64;
        let gaps = self.gap_main as f64 * (n - 1) as f64;

        // 1. Grow or shrink, by the sum of the outer hypothetical main sizes.
        let mut hypothetical_sum = gaps;
        for item in &self.s.items[range.clone()] {
            hypothetical_sum += item.hypothetical_main as f64
                + item.margin_main_start as f64
                + item.margin_main_end as f64;
        }
        // A line that fits exactly ends at the hypothetical sizes, without measuring any minimum.
        if (inner - hypothetical_sum).abs() <= 1e-6 * inner.max(1.0) {
            for item in &mut self.s.items[range] {
                item.target_main = item.hypothetical_main;
            }
            return;
        }
        let growing = hypothetical_sum < inner;

        // 2. Size inflexible items.
        for item in &mut self.s.items[range.clone()] {
            item.target_main = item.hypothetical_main;
            let factor = if growing { item.grow } else { item.shrink };
            item.frozen = factor == 0.0
                || (growing && item.basis > item.hypothetical_main)
                || (!growing && item.basis < item.hypothetical_main);
        }

        // 3. The initial free space: frozen items at their target size, the others at their base.
        let free_space = |items: &[FlexItem]| {
            let mut used = gaps;
            for item in items {
                used += (if item.frozen {
                    item.target_main
                } else {
                    item.basis
                }) as f64
                    + item.margin_main_start as f64
                    + item.margin_main_end as f64;
            }
            inner - used
        };
        let initial_free = free_space(&self.s.items[range.clone()]);

        // 4. Loop; every round freezes at least one item.
        for _ in 0..=n {
            let mut factor_sum = 0.0f64;
            let mut scaled_shrink_sum = 0.0f64;
            let mut unfrozen = false;
            for item in &self.s.items[range.clone()] {
                if item.frozen {
                    continue;
                }
                unfrozen = true;
                factor_sum += (if growing { item.grow } else { item.shrink }) as f64;
                scaled_shrink_sum += item.shrink as f64 * item.inner_basis as f64;
            }
            if !unfrozen {
                break;
            }

            // b. The remaining free space, less when the factors sum below 1.
            let mut remaining = free_space(&self.s.items[range.clone()]);
            if factor_sum < 1.0 {
                let scaled = initial_free * factor_sum;
                if scaled.abs() < remaining.abs() {
                    remaining = scaled;
                }
            }

            // c. Distribute it by the factors (shrinking: by the factor × the inner base size);
            // d. clamp by min/max, floored at padding + border, and record the violations.
            let mut total_violation = 0.0f64;
            for i in range.clone() {
                let item = self.s.items[i];
                if item.frozen {
                    continue;
                }
                let mut target = item.basis as f64;
                if remaining != 0.0 {
                    if growing {
                        if factor_sum > 0.0 {
                            target += remaining * (item.grow as f64 / factor_sum);
                        }
                    } else if scaled_shrink_sum > 0.0 {
                        target += remaining
                            * (item.shrink as f64 * item.inner_basis as f64 / scaled_shrink_sum);
                    }
                }
                let unclamped = target.clamp(-(MAX_LENGTH as f64), MAX_LENGTH as f64) as f32;
                // A growing content-sized item stays above its automatic minimum (which is then
                // not measured).
                let minimum = if growing && item.basis_from_content && item.min_main_auto {
                    item.pb_main
                } else {
                    self.min_main_size(i)
                };
                let clamped = fmax(
                    item.pb_main,
                    clamp_opt(unclamped, Some(minimum), item.max_main),
                );
                let item = &mut self.s.items[i];
                item.violation = clamped - unclamped;
                item.target_main = clamped;
                total_violation += item.violation as f64;
            }

            // e. Freeze all (no violation), the min violators (positive) or the max violators.
            for item in &mut self.s.items[range.clone()] {
                if item.frozen {
                    continue;
                }
                if total_violation == 0.0
                    || (total_violation > 0.0 && item.violation > 0.0)
                    || (total_violation < 0.0 && item.violation < 0.0)
                {
                    item.frozen = true;
                }
            }
        }
    }

    /// 9.4.7: the cross size from laying the item out at its main size, auto as fit-content.
    fn compute_hypothetical_cross(&mut self, i: usize) {
        let (node, size_cross, target_main, pb_cross, min_cross, max_cross) = {
            let it = &self.s.items[i];
            (
                it.node,
                it.size_cross,
                it.target_main,
                it.pb_cross,
                it.min_cross,
                it.max_cross,
            )
        };
        if let Some(c) = size_cross {
            self.s.items[i].hypothetical_cross = fmax(pb_cross, clamp_opt(c, min_cross, max_cross));
            return;
        }
        let q = LayoutInput {
            known: self.opt_size_of(Some(target_main), None),
            parent: self.inner_size(),
            available_width: if self.row {
                self.avail_main
            } else {
                self.avail_cross
            },
            available_height: if self.row {
                self.avail_cross
            } else {
                self.avail_main
            },
            mode: RunMode::ComputeSize,
            sizing: SizingMode::InherentSize,
        };
        let sz = self.e.compute_node(node, &q);
        let cross = self.cross_of(sz);
        self.s.items[i].hypothetical_cross = fmax(pb_cross, clamp_opt(cross, min_cross, max_cross));
    }

    /// 9.5.12: auto margins take positive free space; justify-content distributes what is left.
    /// The reverse directions run the same flow from the main-end edge.
    fn align_main(&mut self, l: usize) {
        let line = self.s.lines[l];
        if line.begin == line.end {
            return;
        }
        let items = &mut self.s.items[line.begin..line.end];
        let count = items.len() as f32;
        let mut used = self.gap_main * (count - 1.0);
        let mut auto_margins = 0;
        for item in items.iter() {
            used += item.target_main + item.margin_main_start + item.margin_main_end;
            auto_margins += i32::from(item.auto_main_start) + i32::from(item.auto_main_end);
        }
        let inner_main = self.inner_main.expect("the main size is known");
        let mut free_space = inner_main - used;
        let mut auto_margin = 0.0f32;
        if auto_margins > 0 && free_space > 0.0 {
            auto_margin = free_space / auto_margins as f32;
            free_space = 0.0;
        }
        let mut start = 0.0f32;
        let mut between = 0.0f32;
        match self.style.justify_content {
            JustifyContent::FlexStart => {}
            JustifyContent::FlexEnd => start = free_space,
            JustifyContent::Center => start = free_space / 2.0,
            // The space-* values fall back as CSS Box Alignment 3 (and browsers) say:
            // space-between to flex-start, the others to safe center — flex-start too when the
            // items overflow.
            JustifyContent::SpaceBetween => {
                if free_space > 0.0 && count > 1.0 {
                    between = free_space / (count - 1.0);
                }
            }
            JustifyContent::SpaceAround => {
                if free_space > 0.0 {
                    between = free_space / count;
                    start = between / 2.0;
                }
            }
            JustifyContent::SpaceEvenly => {
                if free_space > 0.0 {
                    between = free_space / (count + 1.0);
                    start = between;
                }
            }
        }
        let mut cursor = start;
        for item in items.iter_mut() {
            item.used_margin_main_start = if item.auto_main_start {
                auto_margin
            } else {
                item.margin_main_start
            };
            item.used_margin_main_end = if item.auto_main_end {
                auto_margin
            } else {
                item.margin_main_end
            };
            cursor += if self.reverse {
                item.used_margin_main_end
            } else {
                item.used_margin_main_start
            };
            item.offset_main = if self.reverse {
                inner_main - cursor - item.target_main
            } else {
                cursor
            };
            cursor += item.target_main
                + if self.reverse {
                    item.used_margin_main_start
                } else {
                    item.used_margin_main_end
                }
                + self.gap_main
                + between;
        }
    }

    fn layout_item(&mut self, i: usize) {
        let item = self.s.items[i];
        let inner = self.inner_size();
        let q = LayoutInput {
            known: self.opt_size_of(Some(item.target_main), Some(item.target_cross)),
            parent: inner,
            available_width: AvailableSpace::Definite(inner.width.unwrap_or(0.0)),
            available_height: AvailableSpace::Definite(inner.height.unwrap_or(0.0)),
            mode: RunMode::PerformLayout,
            sizing: SizingMode::InherentSize,
        };
        self.e.compute_node(item.node, &q);

        let main_position = clamp_length(self.pb_main_start + item.offset_main);
        let cross_position = clamp_length(self.pb_cross_start + item.offset_cross);
        let origin = if self.row {
            Point {
                x: main_position,
                y: cross_position,
            }
        } else {
            Point {
                x: cross_position,
                y: main_position,
            }
        };
        let child = &mut self.e.nodes[item.node as usize];
        child.layout.rect.origin = origin;
        let rect = child.layout.rect;
        let margin = if self.row {
            Edges::new(
                item.used_margin_cross_start,
                item.used_margin_main_end,
                item.used_margin_cross_end,
                item.used_margin_main_start,
            )
        } else {
            Edges::new(
                item.used_margin_main_start,
                item.used_margin_cross_end,
                item.used_margin_main_end,
                item.used_margin_cross_start,
            )
        };
        self.extend_content(&rect, &margin);
    }

    /// An absolutely positioned child (4.1): out of flow, placed by its insets against the
    /// container's padding box; an axis with both insets auto takes its static position — where
    /// it would be as the container's sole item.
    fn layout_absolute(&mut self, child: NodeId) {
        let cs = self.e.nodes[child as usize].style.clone();
        let border = self.bx.border;
        let padding = self.bx.padding;
        let container = self.size_of(self.main, self.cross);
        let cb_width = fmax(0.0, container.width - border.horizontal());
        let cb_height = fmax(0.0, container.height - border.vertical());

        let left = resolve_edge(cs.inset.left, Some(cb_width));
        let right = resolve_edge(cs.inset.right, Some(cb_width));
        let top = resolve_edge(cs.inset.top, Some(cb_height));
        let bottom = resolve_edge(cs.inset.bottom, Some(cb_height));
        let auto_left = resolve_edge(cs.margin.left, Some(cb_width));
        let auto_right = resolve_edge(cs.margin.right, Some(cb_width));
        let auto_top = resolve_edge(cs.margin.top, Some(cb_width));
        let auto_bottom = resolve_edge(cs.margin.bottom, Some(cb_width));
        let mut margin = Edges::new(
            auto_top.unwrap_or(0.0),
            auto_right.unwrap_or(0.0),
            auto_bottom.unwrap_or(0.0),
            auto_left.unwrap_or(0.0),
        );

        let child_padding = non_negative_edges(&cs.padding);
        let child_border = non_negative_edges(&cs.border);
        let pb_width = child_padding.horizontal() + child_border.horizontal();
        let pb_height = child_padding.vertical() + child_border.vertical();
        let min_width = resolve_min_size(cs.min_width, Some(cb_width));
        let max_width = resolve_size(cs.max_width, Some(cb_width));
        let min_height = resolve_min_size(cs.min_height, Some(cb_height));
        let max_height = resolve_size(cs.max_height, Some(cb_height));
        let mut width = resolve_size(cs.width, Some(cb_width));
        let mut height = resolve_size(cs.height, Some(cb_height));
        let ratio = aspect_ratio(&cs);
        // The size: its own, else between both insets (CSS 2 10.3.7, 10.6.4), else its content;
        // an aspect ratio transfers the used size of the other axis.
        if let Some(w) = width {
            width = Some(fmax(pb_width, clamp_opt(w, min_width, max_width)));
        } else if let (Some(l), Some(r)) = (left, right) {
            width = Some(fmax(
                pb_width,
                clamp_opt(cb_width - l - r - margin.horizontal(), min_width, max_width),
            ));
        }
        if let Some(h) = height {
            height = Some(fmax(pb_height, clamp_opt(h, min_height, max_height)));
        } else if let (Some(t), Some(b)) = (top, bottom) {
            height = Some(fmax(
                pb_height,
                clamp_opt(
                    cb_height - t - b - margin.vertical(),
                    min_height,
                    max_height,
                ),
            ));
        }
        if let Some(r) = ratio {
            match (width, height) {
                (Some(w), None) => {
                    height = Some(fmax(
                        pb_height,
                        clamp_opt(clamp_length(w / r), min_height, max_height),
                    ))
                }
                (None, Some(h)) => {
                    width = Some(fmax(
                        pb_width,
                        clamp_opt(clamp_length(h * r), min_width, max_width),
                    ))
                }
                _ => {}
            }
        }
        let sz = match (width, height) {
            (Some(w), Some(h)) => size(w, h),
            _ => {
                let q = LayoutInput {
                    known: OptSize { width, height },
                    parent: OptSize {
                        width: Some(cb_width),
                        height: Some(cb_height),
                    },
                    available_width: AvailableSpace::Definite(fmax(
                        0.0,
                        cb_width - left.unwrap_or(0.0) - right.unwrap_or(0.0),
                    )),
                    available_height: AvailableSpace::Definite(fmax(
                        0.0,
                        cb_height - top.unwrap_or(0.0) - bottom.unwrap_or(0.0),
                    )),
                    mode: RunMode::ComputeSize,
                    sizing: SizingMode::InherentSize,
                };
                self.e.compute_node(child, &q)
            }
        };
        let f = LayoutInput {
            known: OptSize {
                width: Some(sz.width),
                height: Some(sz.height),
            },
            parent: OptSize {
                width: Some(cb_width),
                height: Some(cb_height),
            },
            available_width: AvailableSpace::Definite(cb_width),
            available_height: AvailableSpace::Definite(cb_height),
            mode: RunMode::PerformLayout,
            sizing: SizingMode::InherentSize,
        };
        self.e.compute_node(child, &f);

        // Auto margins with both insets set take the rest: shared, or (horizontally, when it is
        // negative) all at the right.
        if let (Some(l), Some(r)) = (left, right)
            && (auto_left.is_none() || auto_right.is_none())
        {
            let rest = cb_width - l - r - sz.width - margin.horizontal();
            if auto_left.is_none() && auto_right.is_none() {
                margin.left = if rest >= 0.0 { rest / 2.0 } else { 0.0 };
                margin.right = if rest >= 0.0 { rest / 2.0 } else { rest };
            } else if auto_left.is_none() {
                margin.left = rest;
            } else {
                margin.right = rest;
            }
        }
        if let (Some(t), Some(b)) = (top, bottom)
            && (auto_top.is_none() || auto_bottom.is_none())
        {
            let rest = cb_height - t - b - sz.height - margin.vertical();
            if auto_top.is_none() && auto_bottom.is_none() {
                margin.top = rest / 2.0;
                margin.bottom = rest / 2.0;
            } else if auto_top.is_none() {
                margin.top = rest;
            } else {
                margin.bottom = rest;
            }
        }

        let mut main_place = match self.style.justify_content {
            JustifyContent::FlexStart | JustifyContent::SpaceBetween => Place::Start,
            JustifyContent::FlexEnd => Place::End,
            JustifyContent::Center | JustifyContent::SpaceAround | JustifyContent::SpaceEvenly => {
                Place::Center
            }
        };
        if self.reverse && main_place != Place::Center {
            main_place = if main_place == Place::Start {
                Place::End
            } else {
                Place::Start
            };
        }
        let cross_place = match resolved_align(cs.align_self, self.style.align_items) {
            AlignItems::FlexEnd => Place::End,
            AlignItems::Center => Place::Center,
            _ => Place::Start,
        };
        let horizontal = if self.row { main_place } else { cross_place };
        let vertical = if self.row { cross_place } else { main_place };

        let x = if let Some(l) = left {
            border.left + l + margin.left
        } else if let Some(r) = right {
            container.width - border.right - r - margin.right - sz.width
        } else {
            placed(
                horizontal,
                border.left + padding.left,
                container.width - border.right - padding.right,
                sz.width,
                margin.left,
                margin.right,
            )
        };
        let y = if let Some(t) = top {
            border.top + t + margin.top
        } else if let Some(b) = bottom {
            container.height - border.bottom - b - margin.bottom - sz.height
        } else {
            placed(
                vertical,
                border.top + padding.top,
                container.height - border.bottom - padding.bottom,
                sz.height,
                margin.top,
                margin.bottom,
            )
        };
        let node = &mut self.e.nodes[child as usize];
        node.layout.rect.origin = Point {
            x: clamp_length(x),
            y: clamp_length(y),
        };
        let rect = node.layout.rect;
        self.extend_content(&rect, &margin);
    }

    /// The content size (for scroll containers): the children's margin boxes and the end
    /// padding, measured from the padding box's origin.
    fn extend_content(&mut self, rect: &Rect, margin: &Edges) {
        let border = self.bx.border;
        let padding = self.bx.padding;
        self.content_size.width = fmax(
            self.content_size.width,
            clamp_length(rect.right() + margin.right - border.left + padding.right),
        );
        self.content_size.height = fmax(
            self.content_size.height,
            clamp_length(rect.bottom() + margin.bottom - border.top + padding.bottom),
        );
    }
}

/// 9.6.13–14: auto margins in the cross axis, then align-self within the line.
fn align_cross(line: &FlexLine, item: &mut FlexItem) {
    let free_space =
        line.cross_size - item.target_cross - item.margin_cross_start - item.margin_cross_end;
    let mut offset = item.margin_cross_start;
    item.used_margin_cross_start = item.margin_cross_start;
    item.used_margin_cross_end = item.margin_cross_end;
    if item.auto_cross_start || item.auto_cross_end {
        // Positive free space is shared by the auto margins; otherwise an auto start margin is 0.
        let autos = i32::from(item.auto_cross_start) + i32::from(item.auto_cross_end);
        let each = if free_space > 0.0 {
            free_space / autos as f32
        } else {
            0.0
        };
        if item.auto_cross_start {
            item.used_margin_cross_start = each;
        }
        if item.auto_cross_end {
            item.used_margin_cross_end = each;
        }
        offset = item.used_margin_cross_start;
    } else {
        match item.align {
            AlignItems::FlexEnd => {
                offset = line.cross_size - item.margin_cross_end - item.target_cross
            }
            AlignItems::Center => offset = item.margin_cross_start + free_space / 2.0,
            _ => {}
        }
    }
    item.offset_cross = line.cross_offset + offset;
}

pub(crate) fn compute_flex(e: &mut Engine, id: NodeId, input: &LayoutInput) -> Size {
    if e.scratch.len() <= e.depth {
        e.scratch.push(Scratch::default());
    }
    let depth = e.depth;
    let mut level = std::mem::take(&mut e.scratch[depth]);
    e.depth += 1;
    // Built once (its own box resolved once), as the C++ does, unless the column is content-sized.
    let mut flex = FlexAlgorithm::new(e, id, *input, &mut level);
    let sz = if flex.content_sized_column() {
        // As browsers lay out a shrink-to-fit box: its width first (its content's), then itself at
        // that width — its stretched children's heights at the width they get, not at their own.
        let sizing = LayoutInput {
            mode: RunMode::ComputeSize,
            ..*input
        };
        let width = FlexAlgorithm::new(e, id, sizing, &mut level).run().width;
        let mut at_width = *input;
        at_width.known.width = Some(width);
        FlexAlgorithm::new(e, id, at_width, &mut level).run()
    } else {
        flex.run()
    };
    e.depth -= 1;
    e.scratch[depth] = level;
    sz
}
