//! QR codes of notes — the port of the C++ core module `qr` (`src/core/qr`; docs/UI.md "QR
//! code"): a note or blocks shown as codes another phone's camera reads, without a network or an
//! account. Pure functions, any thread.
//!
//! | Module | C++ header | Holds |
//! |---|---|---|
//! | [`code`] | `qrcode.h` | [`Code`], [`Ecc`], [`encode_bytes`], [`encode`], [`MAX_BYTES`], [`QUIET_ZONE`]: one code of a text's UTF-8 in byte mode (Nayuki's QR Code generator, the `qrcodegen` crate — the Rust port of the C++ vendored in `3rdparty/qrcodegen`, by the same author) |
//! | [`text`] | `qrtext.h` | [`note_text`] with [`NoteTextOptions`] / [`TextFormat`], [`has_own_title`], [`utf8_size`], [`split_text`], [`MAX_CODES`]: what a note's codes carry and its cutting into several codes |
//!
//! # Where it matches Qt on purpose
//!
//! * The codes are the C++'s module for module (the same generator's algorithm: the smallest
//!   version for error correction L, the correction raised as far as it allows, the mask of the
//!   lowest penalty).
//! * Texts are cut between grapheme clusters as `QTextBoundaryFinder::Grapheme` finds them
//!   (`unicode-segmentation`'s extended grapheme clusters), else between code points.
//!
//! # Differences from the C++
//!
//! * Text is UTF-8 (R5): a lone surrogate cannot reach Rust (the C++ writes it as U+FFFD, which
//!   the bridge's conversion gives already), so [`utf8_size`] is the length in bytes.
//! * No code is `None` (the C++'s null `Code`); [`split_text`]'s parts are `String`s cut at byte
//!   offsets.
//! * Plain text's `blockText` callback is an `Option<&dyn Fn>`.
//! * Grapheme clusters come from `unicode-segmentation`'s Unicode tables, Qt's from its own: a
//!   script whose clusters changed between the two versions could be cut elsewhere.
//! * Found while porting, not copied (Qt bugs that cut a character in half, so the C++'s
//!   `splitText` can leave a part with half a surrogate pair, larger than the bound): Qt 6.12's
//!   `QTextBoundaryFinder::Grapheme` breaks inside surrogate pairs in a text with a Devanagari
//!   consonant ("😀क": boundaries 1, 2, 3 — the emoji cut), between CR and LF there ("द\r\n": 1, 2,
//!   3), and pairs regional indicators wrongly after an emoji ("☕🇵🇱": 1, 3, 5 — the flag cut).
//!   Here clusters are UAX #29's: an emoji, a flag and a CR LF stay whole (`tests/qr.rs`
//!   `qt_grapheme_bugs_not_copied`); the oracle's texts leave out Devanagari and flags.

#![forbid(unsafe_code)]

pub mod code;
pub mod text;

pub use code::{Code, Ecc, MAX_BYTES, QUIET_ZONE, encode, encode_bytes};
pub use text::{
    MAX_CODES, NoteTextOptions, TextFormat, has_own_title, note_text, split_text, utf8_size,
};
