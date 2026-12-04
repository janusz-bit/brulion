//! A node's layout style (`layout/layout.h`'s LayoutStyle) and its translation into Taffy's.

use atrament_base::Edges;

/// A length: auto, logical pixels, or a percentage (0–100) of the containing block.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Length {
    #[default]
    Auto,
    Px(f32),
    Percent(f32),
}

impl Length {
    pub const fn px(v: f32) -> Length {
        Length::Px(v)
    }
    pub const fn percent(v: f32) -> Length {
        Length::Percent(v)
    }
    pub fn is_auto(self) -> bool {
        self == Length::Auto
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LengthEdges {
    pub top: Length,
    pub right: Length,
    pub bottom: Length,
    pub left: Length,
}

impl Default for LengthEdges {
    fn default() -> Self {
        LengthEdges::all(Length::Px(0.0))
    }
}

impl LengthEdges {
    pub const fn new(top: Length, right: Length, bottom: Length, left: Length) -> Self {
        LengthEdges {
            top,
            right,
            bottom,
            left,
        }
    }
    pub const fn all(l: Length) -> Self {
        LengthEdges::new(l, l, l, l)
    }
    pub const fn auto_edges() -> Self {
        LengthEdges::all(Length::Auto)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Display {
    #[default]
    Flex,
    None,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum PositionType {
    #[default]
    Relative,
    Absolute,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum FlexDirection {
    #[default]
    Row,
    Column,
    RowReverse,
    ColumnReverse,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum FlexWrap {
    #[default]
    NoWrap,
    Wrap,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum JustifyContent {
    #[default]
    FlexStart,
    FlexEnd,
    Center,
    SpaceBetween,
    SpaceAround,
    SpaceEvenly,
}

/// `Auto` is only meaningful for align-self (= the parent's align-items).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum AlignItems {
    Auto,
    #[default]
    Stretch,
    FlexStart,
    FlexEnd,
    Center,
    Baseline,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum AlignContent {
    #[default]
    Stretch,
    FlexStart,
    FlexEnd,
    Center,
    SpaceBetween,
    SpaceAround,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Overflow {
    #[default]
    Visible,
    Hidden,
    Scroll,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LayoutStyle {
    pub display: Display,
    pub position: PositionType,
    pub flex_direction: FlexDirection,
    pub flex_wrap: FlexWrap,
    pub justify_content: JustifyContent,
    pub align_items: AlignItems,
    pub align_self: AlignItems,
    pub align_content: AlignContent,
    pub flex_grow: f32,
    pub flex_shrink: f32,
    pub flex_basis: Length,
    pub width: Length,
    pub height: Length,
    /// Auto: CSS's automatic minimum size for flex items.
    pub min_width: Length,
    pub min_height: Length,
    /// Auto: none.
    pub max_width: Length,
    pub max_height: Length,
    /// width / height
    pub aspect_ratio: Option<f32>,
    pub margin: LengthEdges,
    pub padding: Edges,
    pub border: Edges,
    /// Between lines of a wrapping row / items of a column.
    pub row_gap: f32,
    /// Between items of a row / lines of a wrapping column.
    pub column_gap: f32,
    /// For absolute position.
    pub inset: LengthEdges,
    pub overflow_x: Overflow,
    pub overflow_y: Overflow,
}

impl Default for LayoutStyle {
    fn default() -> Self {
        LayoutStyle {
            display: Display::Flex,
            position: PositionType::Relative,
            flex_direction: FlexDirection::Row,
            flex_wrap: FlexWrap::NoWrap,
            justify_content: JustifyContent::FlexStart,
            align_items: AlignItems::Stretch,
            align_self: AlignItems::Auto,
            align_content: AlignContent::Stretch,
            flex_grow: 0.0,
            flex_shrink: 1.0,
            flex_basis: Length::Auto,
            width: Length::Auto,
            height: Length::Auto,
            min_width: Length::Auto,
            min_height: Length::Auto,
            max_width: Length::Auto,
            max_height: Length::Auto,
            aspect_ratio: None,
            margin: LengthEdges::default(),
            padding: Edges::default(),
            border: Edges::default(),
            row_gap: 0.0,
            column_gap: 0.0,
            inset: LengthEdges::auto_edges(),
            overflow_x: Overflow::Visible,
            overflow_y: Overflow::Visible,
        }
    }
}

/// The space a node may take along one axis.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AvailableSpace {
    Definite(f32),
    MinContent,
    MaxContent,
}

impl AvailableSpace {
    pub fn is_definite(self) -> bool {
        matches!(self, AvailableSpace::Definite(_))
    }
}

// --- into Taffy's style -------------------------------------------------------------------------

/// Every length is kept within ±MAX_LENGTH (as the C++ engine's), so sums stay finite in f32;
/// a NaN is 0.
const MAX_LENGTH: f32 = 1e9;

pub(crate) fn finite(v: f32) -> f32 {
    if v.is_nan() {
        0.0
    } else {
        v.clamp(-MAX_LENGTH, MAX_LENGTH)
    }
}

fn non_negative(v: f32) -> f32 {
    finite(v).max(0.0)
}

fn dimension(l: Length) -> taffy::Dimension {
    match l {
        Length::Auto => taffy::Dimension::auto(),
        Length::Px(v) => taffy::Dimension::length(finite(v)),
        Length::Percent(v) => taffy::Dimension::percent(finite(v) / 100.0),
    }
}

fn length_auto(l: Length) -> taffy::LengthPercentageAuto {
    match l {
        Length::Auto => taffy::LengthPercentageAuto::auto(),
        Length::Px(v) => taffy::LengthPercentageAuto::length(finite(v)),
        Length::Percent(v) => taffy::LengthPercentageAuto::percent(finite(v) / 100.0),
    }
}

fn lengths(e: &LengthEdges) -> taffy::Rect<taffy::LengthPercentageAuto> {
    taffy::Rect {
        left: length_auto(e.left),
        right: length_auto(e.right),
        top: length_auto(e.top),
        bottom: length_auto(e.bottom),
    }
}

fn pixels(e: &Edges) -> taffy::Rect<taffy::LengthPercentage> {
    let l = |v: f32| taffy::LengthPercentage::length(non_negative(v));
    taffy::Rect {
        left: l(e.left),
        right: l(e.right),
        top: l(e.top),
        bottom: l(e.bottom),
    }
}

fn align_items(a: AlignItems) -> Option<taffy::AlignItems> {
    Some(match a {
        AlignItems::Auto => return None,
        AlignItems::Stretch => taffy::AlignItems::STRETCH,
        // Baselines are not supported: as flex-start (layout.h).
        AlignItems::FlexStart | AlignItems::Baseline => taffy::AlignItems::FLEX_START,
        AlignItems::FlexEnd => taffy::AlignItems::FLEX_END,
        AlignItems::Center => taffy::AlignItems::CENTER,
    })
}

fn overflow(o: Overflow) -> taffy::Overflow {
    match o {
        Overflow::Visible => taffy::Overflow::Visible,
        Overflow::Hidden => taffy::Overflow::Hidden,
        Overflow::Scroll => taffy::Overflow::Scroll,
    }
}

impl LayoutStyle {
    /// Taffy's style for this one; `root`: its margins ignored and, in a definite space, sized as
    /// an absolutely positioned box at the origin (shrink-to-fit, as the browser harness of
    /// `browser_scenes.html` places it).
    pub(crate) fn to_taffy(&self, root: bool) -> taffy::Style {
        let mut s = taffy::Style {
            display: match self.display {
                Display::Flex => taffy::Display::Flex,
                Display::None => taffy::Display::None,
            },
            position: match self.position {
                PositionType::Relative => taffy::Position::Relative,
                PositionType::Absolute => taffy::Position::Absolute,
            },
            flex_direction: match self.flex_direction {
                FlexDirection::Row => taffy::FlexDirection::Row,
                FlexDirection::Column => taffy::FlexDirection::Column,
                FlexDirection::RowReverse => taffy::FlexDirection::RowReverse,
                FlexDirection::ColumnReverse => taffy::FlexDirection::ColumnReverse,
            },
            flex_wrap: match self.flex_wrap {
                FlexWrap::NoWrap => taffy::FlexWrap::NoWrap,
                FlexWrap::Wrap => taffy::FlexWrap::Wrap,
            },
            justify_content: match self.justify_content {
                JustifyContent::FlexStart => taffy::JustifyContent::FLEX_START,
                JustifyContent::FlexEnd => taffy::JustifyContent::FLEX_END,
                JustifyContent::Center => taffy::JustifyContent::CENTER,
                JustifyContent::SpaceBetween => taffy::JustifyContent::SPACE_BETWEEN,
                JustifyContent::SpaceAround => taffy::JustifyContent::SPACE_AROUND,
                JustifyContent::SpaceEvenly => taffy::JustifyContent::SPACE_EVENLY,
            },
            align_items: align_items(self.align_items).unwrap_or(taffy::AlignItems::STRETCH),
            align_self: align_items(self.align_self),
            align_content: match self.align_content {
                AlignContent::Stretch => taffy::AlignContent::STRETCH,
                AlignContent::FlexStart => taffy::AlignContent::FLEX_START,
                AlignContent::FlexEnd => taffy::AlignContent::FLEX_END,
                AlignContent::Center => taffy::AlignContent::CENTER,
                AlignContent::SpaceBetween => taffy::AlignContent::SPACE_BETWEEN,
                AlignContent::SpaceAround => taffy::AlignContent::SPACE_AROUND,
            },
            flex_grow: non_negative(self.flex_grow),
            flex_shrink: non_negative(self.flex_shrink),
            flex_basis: dimension(self.flex_basis),
            size: taffy::Size {
                width: dimension(self.width),
                height: dimension(self.height),
            },
            min_size: taffy::Size {
                width: length_auto(self.min_width),
                height: length_auto(self.min_height),
            },
            max_size: taffy::Size {
                width: length_auto(self.max_width),
                height: length_auto(self.max_height),
            },
            aspect_ratio: self.aspect_ratio.filter(|r| r.is_finite() && *r > 0.0),
            margin: lengths(&self.margin),
            padding: pixels(&self.padding),
            border: pixels(&self.border),
            gap: taffy::Size {
                width: taffy::LengthPercentage::length(non_negative(self.column_gap)),
                height: taffy::LengthPercentage::length(non_negative(self.row_gap)),
            },
            inset: lengths(&self.inset),
            overflow: taffy::Point {
                x: overflow(self.overflow_x),
                y: overflow(self.overflow_y),
            },
            scrollbar_width: 0.0,
            ..Default::default()
        };
        if root {
            s.margin = taffy::Rect {
                left: taffy::LengthPercentageAuto::length(0.0),
                right: taffy::LengthPercentageAuto::length(0.0),
                top: taffy::LengthPercentageAuto::length(0.0),
                bottom: taffy::LengthPercentageAuto::length(0.0),
            };
            s.position = taffy::Position::Absolute;
            s.inset = taffy::Rect {
                left: taffy::LengthPercentageAuto::length(0.0),
                top: taffy::LengthPercentageAuto::length(0.0),
                right: taffy::LengthPercentageAuto::auto(),
                bottom: taffy::LengthPercentageAuto::auto(),
            };
        }
        s
    }
}
