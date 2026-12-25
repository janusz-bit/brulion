//! Drawings in notes (docs/SYNTAX.md §2 "Drawings", docs/UI.md "Drawing editor") — the port of
//! the C++ core module `drawing` (`src/core/drawing`), every layer of it:
//!
//! * [`model`] — `drawing.h`: [`Element`] (the C++'s `Stroke`), [`Drawing`], the kinds and styles
//!   of Excalidraw's elements, their names; [`geom`] — `QPointF`, `QSizeF`, `QRectF`, `QLineF`
//!   (`brulion_qt::geom`, re-exported);
//! * [`excalidraw`] — the scene's JSON read and written, elements read from it written back as
//!   they were read, polygons' labels, the payload embedded in an SVG (zlib as miniz writes it,
//!   base64: [`base64`], `brulion_qt`'s);
//! * [`geometry`] — what every element draws (paths, hatching, arrowheads, text lines), bounds,
//!   hit tests, the eraser and the lasso;
//! * [`edit`] — the edits of a selection (move, resize, rotate, flip, duplicate, delete, style,
//!   group, reorder, align, distribute), new shapes, polygons, text and labels, the undo diff;
//! * [`merge`] — two versions merged element by element, how they relate, Nextcloud's merge of a
//!   drawing file;
//! * [`svgwrite`] — the SVG Brulion writes (light, dark, as the app), a scene embedded in another
//!   program's picture; [`palette`] — the colours of the dark theme, `dark_svg`;
//! * [`excalidrawmd`] — the Obsidian Excalidraw plugin's `*.excalidraw.md` files; [`lzstring`];
//! * [`drawingfile`] — one API for the three formats, a drawing written back into its file with
//!   every byte that did not change (`keep`); [`backdrop`] — a picture or a PDF page under
//!   the ink; [`clipboard`] — Excalidraw's clipboard both ways;
//! * [`stroke`] — the outline of a freehand line (perfect-freehand); [`xml`] — the first start
//!   tag and the dark SVG over `brulion-qxml` (Qt's `QXmlStreamReader`/`QXmlStreamWriter`).
//!
//! The Qt behaviours it shares with the other ports live in their own crates: `brulion-qt`
//! (`QString::fromUtf8`/`toDouble`/`number`, base64, the geometry), `brulion-qxml` (the XML
//! stream reader and writer, Qt's LALR tables) and `brulion-qtjson` (JSON, `QJsonValue(double)`
//! and Qt's equalities).
//!
//! Pure functions of their input as the C++'s: no clock, no files; random numbers and new ids
//! come in an [`edit::EditStamp`] (or from [`edit::random_edit_stamp`]).
//!
//! # Where it matches Qt on purpose
//!
//! The differential tests give the C++ module and this crate the same inputs and compare the
//! answers byte for byte: `tests/qt_oracle.rs` (1714 inputs of the outline, numbers, LZ-String
//! and colours, and 5963 of scenes, payloads, SVGs, the three file formats, geometry, sequences of
//! edits, merges, plugin files, the clipboard, backdrops and page ranges — `tests/oracle/`) and
//! `tests/qt_oracle_xml.rs` (19 451 inputs of `darkSvg`, the first start tag and `svgWithScene`).
//!
//! * JSON is `QJsonDocument`'s ([`brulion_qtjson`]: keys in Qt's order, its number format). A
//!   double put into an object is stored as `QJsonValue(double)` stores it — a whole number
//!   within ±2^53 (−0 too) as an integer ([`brulion_qtjson::qt_double`]) — which decides the equalities: Qt's
//!   `QJsonValue ==` takes an integer and a double as numbers, but objects and arrays compare
//!   their members as `QCborValue`s (an integer is never a double, doubles by their bits): the
//!   merge's "same content", `sameDrawing`, `containsDrawing` ([`brulion_qtjson::value_eq`] and
//!   the others there).
//! * `QPointF`, `QSizeF` and `QRectF` compare with `qFuzzyCompare` (a closed polygon's first and
//!   last point, a frame resized to itself, a flattened path's end); `QRectF |` ignores a null
//!   rectangle and `contains` refuses one without width or height ([`geom`]).
//! * `std::min`, `std::max` and `std::clamp` as C++ computes them with NaN ([`geom::qmin`],
//!   [`geom::qmax`], [`qclamp`]); `int(double)` beyond `int` as x86-64 gives it (`INT_MIN`:
//!   the picture's size, a curve's steps); the evaluation order inside one C++ expression as
//!   Clang's (the classes of an Auto SVG's arrowheads and placeholders).
//! * Numbers in the SVG as `QString::number(v, 'f', 2)` (an exact tie away from zero), trimmed.
//! * Text measured in UTF-16 units (the default metrics' 0.55 em a unit, a backdrop's path
//!   limit); strings ordered as `QString` orders them (Excalidraw's fractional indices);
//!   `QString::fromUtf8` drops a leading byte order mark and gives one U+FFFD per bad byte;
//!   `QString::toDouble` takes `inf` and `nan`; case-insensitive compares fold case simply
//!   (paper colours, `ſ` in a file's suffix).
//! * zlib as miniz's `mz_compress2` at level 6 writes it (flate2's miniz_oxide, and a block of
//!   32 bytes or less that does not shrink written raw, as miniz does) and reads it (the Adler-32
//!   checked, the scene limit); base64 as `QByteArray::fromBase64Encoding` with
//!   `AbortOnBase64DecodingErrors` reads it (no padding is fine, '=' only at the end).
//! * The XML reader and writer are Qt's (`brulion_qxml`: its LALR tables, entity expansion,
//!   decoding and escaping); the regular expressions (`darkCss`, the plugin's embedded files) as PCRE2
//!   runs them (ASCII `\w`/`\s`, `$` before a line feed).
//! * The outline uses the same floating-point operations in the same order (libm's `sin`,
//!   `cos`, `hypot`, `pow`); LZ-String works on UTF-16 code units, lone surrogates included.
//! * No answer depends on a `QHash`'s order (checked by the oracle).
//!
//! # Differences
//!
//! * Text is UTF-8 (R5): a lone surrogate in a scene's string is U+FFFD in the model (the
//!   element as read keeps it, so an unchanged element is written back with it; one written from
//!   the model has U+FFFD there). [`lzstring::decompress_from_base64`] gives text,
//!   [`lzstring::decompress_from_base64_units`] the units.
//! * The API: a reader's `std::optional` and error out-parameter are a `Result<_, ReadError>`;
//!   an index −1 is `None`; `QSet<QString>` a `HashSet<String>`; the stamp's and the metrics'
//!   `std::function`s boxed closures; a backdrop's `QSize` its `width` and `height`;
//!   `svgWithScene(picture, json)` is [`svgwrite::svg_with_scene_json`]; counts are `usize`.
//! * [`edit::random_edit_stamp`] takes its numbers from `rand`, not `QRandomGenerator`.
//! * XML: encodings only ICU knows are not decoded (see `brulion_qxml`).

#![forbid(unsafe_code)]
// The C++'s `!(x > 0)` tests are kept as written: they are true for NaN too, on purpose.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

pub mod backdrop;
pub mod clipboard;
pub mod drawingfile;
pub mod edit;
pub mod excalidraw;
pub mod excalidrawmd;
pub mod geometry;
mod keep;
pub mod lzstring;
pub mod merge;
pub mod model;
mod number;
pub mod palette;
pub mod stroke;
pub mod svgcost;
pub mod svgwrite;
pub mod xml;

/// `QByteArray`'s base64 (from `brulion-qt`, where it moved).
pub use brulion_qt::base64;
/// `QPointF`, `QSizeF`, `QRectF`, `QLineF` (from `brulion-qt`, where they moved).
pub use brulion_qt::geom;
pub use model::*;
pub use number::format_number;
pub use palette::{Ink, Rgba};
pub use stroke::{OutlineOptions, outline_options, outline_to_svg_path, stroke_outline};
