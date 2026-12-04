//! Drawings in notes (docs/SYNTAX.md §2 "Drawings") — the start of the port of the C++ core
//! module `drawing` (`src/core/drawing`): its self-contained layers, each complete with its tests.
//!
//! * [`lzstring`] — LZ-String's base64 form, the Obsidian Excalidraw plugin's compressed scenes
//!   (`*.excalidraw.md`, a persisted format: lz-string's output character for character);
//! * [`palette`] — the colours of the light and the dark theme (Excalidraw's dark mode), inks,
//!   paper and rules, contrast;
//! * [`stroke`] — the outline of a freehand line (perfect-freehand 1.2 with Excalidraw's
//!   options) and its SVG path, [`format_number`].
//!
//! Not ported yet (the C++ stays the source of truth): the model and the Excalidraw scene
//! (`drawing.h`, `excalidraw.h`), the geometry and hit tests, the edits and undo diffs, the merge,
//! the SVG Brulion writes, the plugin's files around the scene, the one API of drawing files,
//! backdrops and the clipboard, and `palette.h`'s `darkSvg` (an SVG's colours mapped through Qt's
//! XML reader and writer).
//!
//! # Where it matches Qt on purpose
//!
//! The differential test `tests/qt_oracle.rs` gives the C++ module and this crate the same inputs
//! (strokes of every shape, pressure and size; texts of every alphabet and lone surrogates for
//! LZ-String; colours) and compares the answers byte for byte: outlines' SVG paths, numbers,
//! compressed and decompressed scenes, colours.
//!
//! * Numbers are written as `QString::number(v, 'f', 2)` writes them (an exact tie away from
//!   zero), then trimmed.
//! * The outline uses the same floating-point operations in the same order (libm's `sin`, `cos`,
//!   `hypot`, `pow`).
//! * LZ-String works on UTF-16 code units, lone surrogates included (`*_units` functions).
//!
//! # Differences
//!
//! * Functions of a stroke take its fields (colour, opacity, tool; width, pressure) until the
//!   model is ported; an outline's point is a pair, not a `QPointF`.
//! * [`lzstring::decompress_from_base64`] gives text (a lone surrogate as U+FFFD);
//!   [`lzstring::decompress_from_base64_units`] the units as JavaScript holds them.

#![forbid(unsafe_code)]

pub mod lzstring;
mod number;
pub mod palette;
pub mod stroke;

pub use number::format_number;
pub use palette::{Ink, PaperTheme, Rgba, Tool};
pub use stroke::{
    OutlineOptions, StrokePoint, outline_options, outline_to_svg_path, stroke_outline,
};
