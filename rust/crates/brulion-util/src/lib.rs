//! Brulion's small shared helpers — the Rust side of `src/core/util` (docs/RUST.md, R3: these
//! helpers live in both languages until their last C++ user is gone).
//!
//! * [`unicode`] — NFC in linear time, and the character classes and case mappings of Qt's
//!   `QChar`/`QString` (letters, numbers, marks, punctuation; `toLower`, `toUpper`,
//!   `toCaseFolded`) that the other crates need to give the C++ results.
//! * [`paths`] — vault paths: normalising, joining, names and extensions, ignored folders under
//!   every name storage has for them, conflict copies, safe file names.
//! * [`strings`] — where a text may be cut, random ids.
//! * [`colors`] — colours from text as `QColor::fromString` reads them, and back.
//!
//! Text is UTF-8 and positions are byte offsets (R5); where the C++ counts UTF-16 units (a
//! length limit), the function says so.
//!
//! # Differences from the C++
//!
//! * Rust strings cannot hold a lone UTF-16 surrogate: facades turn one into U+FFFD before it
//!   gets here (the C++ keeps it in [`unicode::nfc`] and [`paths`]).
//! * The Unicode tables are those of the `unicode-normalization`, `unicode-properties` crates and
//!   of Rust's `char` (Unicode 16/17); Qt 6.12's are Unicode 17. Code points assigned in between
//!   may classify differently.

#![forbid(unsafe_code)]

pub mod colors;
pub mod paths;
pub mod strings;
pub mod unicode;
