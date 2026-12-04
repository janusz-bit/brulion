//! A node's layout style (`layout/layout.h`'s LayoutStyle).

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

impl AvailableSpace {
    /// The value of a definite space; 0 for the others (the C++'s `value`).
    pub(crate) fn value(self) -> f32 {
        match self {
            AvailableSpace::Definite(v) => v,
            _ => 0.0,
        }
    }
    pub(crate) fn kind(self) -> u8 {
        match self {
            AvailableSpace::Definite(_) => 0,
            AvailableSpace::MinContent => 1,
            AvailableSpace::MaxContent => 2,
        }
    }
}
