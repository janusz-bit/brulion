//! JSON as Qt 6 reads and writes it — `QJsonDocument::fromJson()` and `toJson()` ported from Qt
//! 6.12's `qjsonparser.cpp` and `qjsonwriter.cpp`, for the C++ modules that move to Rust and must
//! read what they read and write what they wrote, byte for byte (docs/RUST.md R8, "What replaces
//! what": `QJsonDocument`).
//!
//! What Qt does that a strict JSON library does not, and this crate does too:
//!
//! * Reading: a UTF-8 byte order mark is skipped; raw control characters inside strings are
//!   taken; an unknown escape (`\x`) is the character itself; `\uD800` without its pair is kept
//!   (a lone surrogate: [`JsonString`] keeps its UTF-16); numbers may be `1.`, `.5`, `-.5`,
//!   `1.e5`; a number whose value is a whole number that fits 64 bits is an integer (`100.0`,
//!   `1e2`, `-0.0` → `100`, `100`, `0`), any other a double; a number that overflows or underflows
//!   (`1e400`, `1e-400`) is refused; nesting deeper than 1024 is refused; of keys written twice
//!   the last wins; a document is an object or an array, never a lone value. Errors are Qt's
//!   [`ParseErrorKind`]s with Qt's English texts ([`ParseError::error_string`]).
//! * Writing: an object's keys in Qt's order (sorted; see [`Object`]), four spaces a level in
//!   [`JsonFormat::Indented`] with `"key": value`, an empty container as `{` newline `}`, a
//!   document ending in a newline; strings with `"`, `\`, the control characters escaped (`\b`,
//!   `\f`, `\n`, `\r`, `\t`, else `\u00XX`), everything else as UTF-8, a lone surrogate as
//!   `\udXXX`; doubles in Qt's `'g'` shortest form (`1e+20`, `1e-05`, `0.0025`,
//!   `1.2345678901234568e+29`), NaN and infinities as `null`.
//!
//! Beyond the document: `QJsonValue(double)`'s storage of a whole number as an integer
//! ([`qt_double`]) and Qt's two equalities — `QJsonValue ==` ([`value_eq`]) and the `QCborValue`
//! one of containers' members ([`cbor_eq`], [`array_eq`], [`object_eq`]) —, and `toObject()`,
//! `toArray()` ([`Value::to_object`], [`Value::to_array`], [`Value::items`]).
//!
//! The differential test (`tests/qt_oracle.rs`) checks hundreds of documents against outputs Qt
//! itself gave (`tests/oracle/`: the C++ oracle and the script that writes the fixture).
//!
//! Reading, writing and dropping keep their own stacks of open containers instead of recursing:
//! the deepest document Qt reads (1024 levels) fits a small thread's stack (an Android worker's
//! 256 KiB; `tests/hardening.rs`).
//!
//! `QJsonParseError::offset` is [`ParseError::offset`] (the vault's warnings quote it). Not ported:
//! `DocumentTooLarge` (Qt's parser never raises it).

#![forbid(unsafe_code)]

mod equality;
mod parse;
mod value;
mod write;

pub use equality::{array_contains, array_eq, cbor_eq, object_eq, qt_double, value_eq};
pub use parse::{ParseError, ParseErrorKind, parse};
pub use value::{JsonString, Object, Value};
pub use write::{JsonFormat, format_double, to_json};
