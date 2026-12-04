//! Atrament's base (`src/atrament/base`, docs/ATRAMENT.md "Architecture"): geometry, colours,
//! the coverage rasterizer glyphs and paths are filled with, hashing for caches and ids, the
//! frame arena. The C++ framework is the oracle (its `tests/atrament/base` are ported in
//! `tests/base.rs`); docs/RUST.md Phase 8.

#![forbid(unsafe_code)]
// `!(x > 0.0)` is deliberate: true for NaN as well, the C++ oracle's way of keeping malformed
// values on the safe path.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

pub mod arena;
pub mod color;
pub mod coverage;
pub mod geometry;
pub mod hash;
pub mod textdiff;

pub use arena::{ArenaBox, ArenaVec, FrameArena};
pub use color::{BLACK, Color, Pixel, PremulColor, TRANSPARENT, WHITE, rgb, rgba};
pub use coverage::{CoverageRasterizer, FillRule};
pub use geometry::{Corners, Edges, Point, Rect, Size, TextRange, fclamp, fmax, fmin, pt, size};
pub use hash::{HASH_SEED, float_bits, hash_bytes, hash_combine, hash_float, hash_str};
pub use textdiff::{TextDifference, text_difference};
