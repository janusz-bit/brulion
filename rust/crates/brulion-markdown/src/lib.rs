//! Brulion's Markdown dialect — the Rust side of `src/core/markdown` (docs/SYNTAX.md is the source
//! of truth; the dialect does not change). Text is UTF-8 and every position is a byte offset
//! (R5); nothing here reads the clock (callers pass `today` / `now`) or does I/O.
//!
//! | Module (C++ header) | API |
//! |---|---|
//! | [`types`] (`types.h`) | [`ParsedNote`], [`Block`], [`Task`], [`Reminder`], [`Link`], [`Heading`], [`SharedText`], [`VaultConfig`], [`NoteMode`] |
//! | [`value`] (`QVariant`) | [`Value`], [`qt_number`] |
//! | [`lines`] (`lines_p.h`) | indentation, masking (inline code, comments), fences, quotes, `%%comments%%`, `safe_decode` |
//! | [`tasks`] (`tasks.h`) | checkbox and keyword markers, statuses, `tasks:: ignore` |
//!
//! # Differences from the C++ (pinned by tests)
//!
//! * Positions are UTF-8 byte offsets (R5); counts the C++ makes in UTF-16 units (limits,
//!   columns) are kept in UTF-16 units.
//! * A masked multi-byte character becomes one space per byte (the C++: per UTF-16 unit).
//! * `-1` / null / invalid values of the C++ are `None`.
//! * Maps (`QMap`) are `BTreeMap`s ordered by UTF-8 bytes; `QMap` orders by UTF-16 units, which
//!   differs only between characters U+E000…U+FFFF and astral ones at the same position.
//! * Lone surrogates cannot reach Rust (a facade gives U+FFFD).

#![forbid(unsafe_code)]

pub mod lines;
pub mod math;
pub mod tasks;
pub mod types;
pub mod value;

pub use math::{MathSpan, find_math_spans};
pub use tasks::*;
pub use types::*;
pub use value::{Value, qt_number};
