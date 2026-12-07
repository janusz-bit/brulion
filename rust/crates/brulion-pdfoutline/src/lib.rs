//! The table of contents and the annotations of a PDF, read from the file's own bytes
//! (`src/core/pdfoutline`) — the port of the C++ module as a pure crate (docs/RUST.md "Before the
//! bridge"). The PDF comes from anywhere, so every step is bounded.
//!
//! | Module | C++ | What |
//! |---|---|---|
//! | `object` | `pdfoutline.cpp` | PDF object values (null, bool, number, name, string, array, dictionary, indirect reference) |
//! | `parser` | `pdfoutline.cpp` | lexer and recursive-descent parser with nesting limit (strings, hex strings, comments, names, arrays, dicts, refs) |
//! | `document` | `pdfoutline.cpp` | cross-reference tables (`/Prev`, `/XRefStm`) and streams (PNG predictors), object streams, Flate via `brulion_io::zip::gunzip`, repair scan for `"n g obj"` |
//! | `outline` | `pdfoutline.h` | [`read_outline`]: `/Pages`, `/Outlines` and `/Dests`/`/Names` walks over explicit stacks (no recursion), `/Dest` and `/GoTo`, UTF-16BE / UTF-8 / PDFDocEncoding titles |
//! | `annotate` | `pdfannotate.h` | [`add_annotations`], [`change_annotations`], [`add_text_layer`] (incremental updates leaving the original bytes untouched), [`read_annotations`] |
//!
//! An encrypted PDF (/Encrypt in its trailer) gives no entries: its titles are encrypted strings.
//!
//! # Differences from the C++ (each pinned by a test)
//!
//! * `QString *error` is [`AnnotateError`] (its [`code`](AnnotateError::code) is the C++'s
//!   string), `std::optional<QByteArray>` is a `Result`; `QDateTime` is a wall-clock
//!   `jiff::civil::DateTime`, `QRectF` `brulion_qt::geom::Rect`; counts and places are `usize`
//!   where the C++ has `int`.
//! * A title's lone UTF-16 surrogate is U+FFFD (a Rust string cannot hold one).
//! * Recursions of the C++ are loops over a stack: the order of what is visited is the same, a
//!   hostile file's depth (a chain of /Pages nodes a million long) cannot overflow the stack.
//! * `QStringDecoder` is not used (the C++ avoids it too), numbers that overflow `int` saturate
//!   where the C++ has undefined behaviour (an `n g R` with a huge `n`, a /Length of 1e30).
//! * Changes of one annotation made by [`change_annotations`] keep the order they were given in
//!   (the C++ sorts them with `std::sort`, which does not promise it).

#![forbid(unsafe_code)]

mod annotate;
mod document;
mod object;
mod outline;
mod parser;

pub use annotate::{
    AnnotateError, AnnotationChange, ChangeKind, LayerWord, NewAnnotation, NewAnnotationKind,
    PageText, add_annotations, add_text_layer, change_annotations, read_annotations,
};
pub use outline::read_outline;

/// An entry of the outline.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    /// As written (one line or not: the caller cleans it).
    pub title: String,
    /// 0 for the top level.
    pub level: usize,
    /// 1-based; 0: none (a group's heading, another file, a destination not found).
    pub page: usize,
    /// Where on the page, a fraction of its height from the top; −1: its top.
    pub top: f64,
}

/// An annotation of a page.
#[derive(Debug, Clone, PartialEq)]
pub struct Annotation {
    pub page: usize,
    /// Its place in the page's /Annots (what [`change_annotations`] names it by).
    pub index: usize,
    /// The /Subtype: "Highlight", "Text" (a note), "Link"…
    pub kind: String,
    /// Its /Rect as fractions of the page from its top-left.
    pub area: brulion_qt::geom::Rect,
    pub text: String,
    pub author: String,
}

/// What a read may take.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Limits {
    pub max_items: usize,
    pub max_depth: usize,
    /// Objects of one file looked at.
    pub max_objects: usize,
    /// A decoded stream.
    pub max_stream_bytes: i64,
    /// Pages of the /Pages tree.
    pub max_pages: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            max_items: 5000,
            max_depth: 32,
            max_objects: 1_000_000,
            max_stream_bytes: 64 << 20,
            max_pages: 100_000,
        }
    }
}
