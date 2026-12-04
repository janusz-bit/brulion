//! Drawings in notes (docs/SYNTAX.md §2 "Drawings") — the port of the C++ core module `drawing`
//! (`src/core/drawing`).

#![forbid(unsafe_code)]
// The C++'s `!(x > 0)` tests are kept as written: they are true for NaN too, on purpose.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

pub mod backdrop;
pub mod base64;
pub mod clipboard;
pub mod drawingfile;
pub mod edit;
pub mod excalidraw;
pub mod excalidrawmd;
pub mod geom;
pub mod geometry;
pub mod lzstring;
pub mod merge;
pub mod model;
mod number;
pub mod palette;
pub mod qjson;
mod qt;
pub mod stroke;
pub mod svgwrite;
pub mod xml;

pub use model::*;
pub use number::format_number;
pub use palette::{Ink, Rgba};
pub use stroke::{OutlineOptions, outline_options, outline_to_svg_path, stroke_outline};
