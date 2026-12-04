//! Atrament's layout (`src/atrament/layout`, docs/ATRAMENT.md D9): the subset of CSS Flexible Box
//! Layout Brulion's UI uses, over a tree of nodes rebuilt for every frame. Lengths are logical
//! pixels. The API is the C++ engine's (`layout/layout.h`); the algorithm is
//! [Taffy](https://github.com/DioxusLabs/taffy)'s flexbox (decision in docs/RUST.md "Layout:
//! Taffy", with the numbers that made it).
//!
//! Supported, with CSS's meaning: display flex | none; position relative | absolute (placed by
//! `inset` against the parent's padding box); flex-direction, flex-wrap (nowrap | wrap),
//! justify-content, align-items / align-self (baseline as flex-start), align-content; flex-grow,
//! flex-shrink, flex-basis (auto | px | %); width, height, min-*, max-* (auto | px | %),
//! aspect-ratio; margin (px | % | auto), padding and border (px); row and column gaps; overflow
//! (hidden and scroll make an item's automatic minimum size 0); box-sizing border-box.
//!
//! Leaves may have a measure function (text, pictures): asked for a size given the known
//! dimensions and the available space, of the leaf's content box.
//!
//! The root is placed at (0, 0), its margins ignored; of auto size it is sized by its content
//! (shrink-to-fit in a definite space — a row as fit-content, a column as high as its content).

#![forbid(unsafe_code)]

mod engine;
mod style;

pub use engine::{LayoutEngine, MeasureFunction, NO_NODE, NodeId, NodeLayout};
pub use style::{
    AlignContent, AlignItems, AvailableSpace, Display, FlexDirection, FlexWrap, JustifyContent,
    LayoutStyle, Length, LengthEdges, Overflow, PositionType,
};
