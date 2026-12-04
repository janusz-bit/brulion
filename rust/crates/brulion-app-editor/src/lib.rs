//! The block editor's logic — the Rust side of `src/app/editor` (docs/UI.md "The block editor",
//! docs/RUST.md Phase 7 "the editor's logic"): no Qt, no drawing, no I/O of its own. What the
//! C++ host gives (the notebook's pages, links, the index's answers, files, the clock, settings)
//! comes through the [`host::EditorHost`] trait; the C++'s signals are returned events.
//!
//! Text is UTF-8 and every position is a byte offset (R5); the C++'s UTF-16 cursor positions are
//! converted only in a facade (`brulion-text-offsets`).

#![forbid(unsafe_code)]

pub mod blockmove;
pub mod dayclock;
pub mod inputrules;
pub mod sourceinputrules;
pub mod taskhelpers;
pub mod undostack;
