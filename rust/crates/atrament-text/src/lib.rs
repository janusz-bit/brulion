//! Atrament's text (`src/atrament/text`, docs/ATRAMENT.md "Text"): fonts, segmentation (UAX #14
//! and #29, the subset Brulion's languages need), shaping with HarfRust, paragraph layout and the
//! glyph rasterizer. Text is UTF-8 and positions are byte offsets (docs/RUST.md R5; the C++
//! engine's UTF-16 offsets, D3, are reversed). docs/RUST.md "Phase 8's choices, measured" records
//! why HarfRust and skrifa under the own layout rather than parley.

#![forbid(unsafe_code)]
// `!(x < y)` is deliberate where the C++ engine's comparisons are: NaN takes the same path.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

pub mod color;
pub mod fonts;
pub mod layout;
pub mod segmentation;
pub mod system;
pub mod unicode;

pub use color::{ColorBitmap, rasterize_color_glyph};
pub use fonts::{
    FaceId, FaceInfo, FontBytes, FontCollection, FontMetrics, FontSource, FontStyle, FontWeight,
    NO_FACE,
};
pub use layout::{
    CaretAffinity, FontRun, InlineBox, LaidOutRun, LineRect, ParagraphStyle, PlacedInlineBox,
    PositionedGlyph, TextAlign, TextLayout, TextLine, VisualRun, layout_paragraph,
    rewrap_paragraph,
};
pub use segmentation::{
    BreakKind, is_grapheme_boundary, line_breaks, next_grapheme_boundary, next_word_end,
    previous_grapheme_boundary, previous_word_start, read_char, word_at,
};
pub use system::{GlyphBitmap, GlyphImage, TextSystem, rasterize_glyph};
