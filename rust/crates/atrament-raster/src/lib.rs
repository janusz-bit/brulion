//! Atrament's CPU renderer (`src/atrament/raster`, docs/ATRAMENT.md D6): draws a scene into
//! premultiplied RGBA8 pixels. The reference every GPU renderer is compared with, the renderer of
//! tests and headless frames, the fallback where no GPU works. A port of the C++ renderer that
//! keeps its arithmetic, so both give the same bytes for the same scene (the golden harness in
//! `tests/goldens.rs` checks it against the C++ renderer's output).

#![forbid(unsafe_code)]
// `!(x > 0.0)` is deliberate: true for NaN as well, the C++ oracle's way of keeping malformed
// values on the safe path.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

pub mod pixelmath;
mod raster;

pub use raster::{RasterRenderer, RasterStats, RasterTarget, RasterView, blend_over};
