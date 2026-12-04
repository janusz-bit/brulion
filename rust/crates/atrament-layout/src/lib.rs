//! Atrament's layout (`src/atrament/layout`, docs/ATRAMENT.md D9): its own flexbox — the subset of
//! CSS Flexible Box Layout (https://www.w3.org/TR/css-flexbox-1/) Brulion's UI uses — over a tree
//! of nodes rebuilt for every frame. Lengths are logical pixels. A port of the C++ engine
//! (`layout.cpp`, `flexbox.cpp`, `memo.cpp`): docs/RUST.md "Layout: a port, not Taffy" records why
//! (Taffy 0.15 was measured on the same tests and benchmark).
//!
//! Supported, with CSS's meaning:
//!   display            flex | none (a `none` node and its subtree take no space, zero rects)
//!   position           relative | absolute (out of flow; placed by `inset` against the parent's
//!                      padding box; an auto inset falls back to the alignment's static position)
//!   flex-direction     row | column | row-reverse | column-reverse
//!   flex-wrap          nowrap | wrap
//!   justify-content    flex-start | flex-end | center | space-between | space-around | space-evenly
//!   align-items, align-self   stretch | flex-start | flex-end | center | baseline (as flex-start)
//!   align-content      stretch | flex-start | flex-end | center | space-between | space-around
//!   flex-grow, flex-shrink, flex-basis (auto | px | %)
//!   width, height, min-*, max-* (auto | px | %), aspect-ratio
//!   margin (px | % | auto: auto margins absorb free space), padding and border (px)
//!   gap (row and column)
//!   overflow           visible | hidden | scroll: hidden and scroll make an item's automatic
//!                      minimum size 0 (CSS 4.5), so a scrolled list never grows its container
//!   box-sizing         border-box (always)
//!
//! Leaves may have a measure function (text, pictures), asked for a size given the known
//! dimensions and the available space. Results are cached for the length of one compute(); a
//! root whose subtree has only keyed leaves keeps its layout across frames (the memo).
//!
//! Percentages resolve against the containing block's size when that is definite, else they act
//! as auto. A node's result is its border box relative to its parent's border box; `absolute()`
//! gives positions relative to the root. A container of auto size is sized by its content: a row as
//! fit-content, a column as high as its content; the root's margins are ignored.

#![forbid(unsafe_code)]
// `!(x > 0.0)` is deliberate: true for NaN as well, the C++ oracle's way of keeping malformed
// values on the safe path.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

mod engine;
mod flexbox;
mod memo;
mod style;

pub use engine::{LayoutEngine, MeasureFunction, MemoStats, NO_NODE, NodeId, NodeLayout};
pub use style::{
    AlignContent, AlignItems, AvailableSpace, Display, FlexDirection, FlexWrap, JustifyContent,
    LayoutStyle, Length, LengthEdges, Overflow, PositionType,
};
