//! The block editor's logic — the Rust side of `src/app/editor` (docs/UI.md "The block editor",
//! docs/RUST.md Phase 7 "the editor's logic"): no Qt, no drawing, no I/O of its own. What the
//! C++ host gives (the notebook's pages, links, the index's answers, files, the clock, settings)
//! comes through the `host::EditorHost` trait; the C++'s signals are returned events.
//!
//! Text is UTF-8 and every position is a byte offset (R5); the C++'s UTF-16 cursor positions are
//! converted only in a facade (`brulion-text-offsets`).
//!
//! | Module (C++ header) | API |
//! |---|---|
//! | [`blocktext`] (`blocktext.h`) | [`blocktext::BlockShape`] / [`blocktext::shape_of`], [`blocktext::body_with_edit_text`], fences ([`blocktext::parse_fence`], [`blocktext::missing_closing_fence`]), embeds and transclusions, [`blocktext::token_chip`], [`blocktext::completion_trigger_at`], slash commands, [`blocktext::restore_line_endings`] / [`blocktext::source_edit_of`], [`blocktext::TextDelta`] |
//! | [`blockmargin`] (`blockmargin.h`) | [`blockmargin::MarginTick`], [`blockmargin::margin_ticks_of`], [`blockmargin::margin_reminder_label`] |
//!
//! # Where it matches Qt on purpose
//!
//! Each module lists its own: the C++'s regular expressions keep their ASCII or Unicode classes,
//! case-insensitive comparisons fold case as Qt does, links of the rendered text keep the
//! InlineRenderer's UTF-16 ranges, limits counted in UTF-16 units stay so.
//!
//! # Differences
//!
//! `QVariantMap`s are typed structs, -1 / an empty map / an invalid date are `None`, the C++'s
//! global settings (unavailable slash commands, the translator) are parameters; nothing ever
//! splits a character where the C++ could split a surrogate pair (each module lists its own).

#![forbid(unsafe_code)]

pub mod blockmargin;
pub mod blockmove;
pub mod blocktext;
pub mod clipboard;
pub mod controller;
pub mod dayclock;
pub mod fake_host;
pub mod host;
pub mod inputrules;
pub mod model;
pub mod notefind;
pub mod picture;
pub mod sourceinputrules;
pub mod sourcetextsync;
pub mod streamfind;
pub mod streamselection;
pub mod suggestions;
pub mod tableio;
pub mod taskhelpers;
pub mod undostack;
pub mod utf16;
pub mod vimpagebuffer;
pub mod vimsession;
pub mod vimsourcebuffer;
