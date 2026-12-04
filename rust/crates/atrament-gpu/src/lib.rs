//! Atrament's GPU renderer (`src/atrament/gpu`, docs/ATRAMENT.md "The GPU renderer") on
//! [wgpu](https://wgpu.rs): a scene turned into instances of five shader kinds by the frame
//! builder (`frame`), drawn by the renderer (`renderer`) with the C++ renderers' own
//! `atrament.wgsl`. The CPU renderer (`atrament-raster`) is the reference: tests/goldens.rs draws
//! the scenes every GPU renderer is checked with offscreen and compares them with it.

#![forbid(unsafe_code)]
// `!(x > 0.0)` is deliberate: true for NaN as well, as in the C++ renderer.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

pub mod frame;
pub mod renderer;

pub use frame::{GpuBatch, GpuFrame, GpuFrameBuilder, GpuKind, GpuTexture};
pub use renderer::{GpuContext, GpuRenderer, Offscreen, RenderStats};
