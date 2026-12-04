//! Atrament's scene (`src/atrament/scene`, docs/ATRAMENT.md D5): what a frame draws, as a flat
//! list of primitives in painter's order, in device pixels — built by a window's paint phase,
//! drawn by any renderer (`atrament-raster` on the CPU, `atrament-gpu`). Primitives carry their
//! own content mask, so a renderer never keeps a clip stack. Also the atlas glyphs and icons are
//! packed into, vector paths (fills and strokes become path primitives), monochrome icons and SVG
//! documents read from a subset of SVG.

#![forbid(unsafe_code)]
// `!(x > 0.0)` is deliberate: true for NaN as well, the C++ oracle's way of keeping malformed
// values on the safe path.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

pub mod atlas;
pub mod scene;
pub mod scenefile;
pub mod svgdocument;
mod svgreader;
pub mod vectoricon;
pub mod vectorpath;

pub use atlas::{Atlas, AtlasBitmap, AtlasKind, AtlasPage, AtlasTile};
pub use scene::*;
pub use scenefile::{SceneFile, read_scene_file};
pub use svgdocument::{Affine, Fit, SvgDocument, SvgShape};
pub use vectoricon::{IconShape, Outline, VectorIcon, parse_svg_path_data};
pub use vectorpath::{
    FlatContour, LineCap, LineJoin, PathTransform, StrokeStyle, VectorPath, dash_contours,
    fill_contours, stroke_contours,
};
