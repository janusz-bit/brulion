//! Text helpers shared by every core module — the Rust side of `src/core/text` (docs/RUST.md R3:
//! they live in both languages until the last C++ user is gone). Text is UTF-8 and every
//! position is a byte offset (R5).
//!
//! | Area | Functions |
//! |---|---|
//! | Folding (case- and diacritic-insensitive search) | [`fold_diacritics`] ("Zażółć Łódź" → "Zazolc Lodz"), [`fold_key`] ("ŻÓŁW" → "zolw"), [`fold_key_with_map`] / [`fold_diacritics_with_map`] → [`FoldedText`] with byte offsets back into the original |
//! | Finding and replacing literal text | [`find_matches`] (options: [`FindOptions`]), [`replace_matches`], [`is_inside_link`] |
//! | Words (Polish letters are word characters) | [`is_word_char`], [`is_whole_word`], [`index_of_whole_word`] / [`find_whole_word`], [`word_start_assertion`] / [`word_end_assertion`], [`whole_word_pattern`], [`regex_alternation`], [`unicode_regex`] |
//! | Lines (lossless round trip) | [`split_lines`] → [`Line`] (text, [`Eol`], start), [`join_lines`], [`detect_eol`], [`preferred_eol`] |
//! | Names (Polish alphabetical order, no ICU) | [`compare_names`], [`name_sort_key`] + [`compare_name_keys`] |
//! | Hashing | [`fnv1a64`], [`Fnv1a64`], [`fnv1a64_hex`], [`content_hash`] |
//! | Decoding files of unknown origin | [`decode_text`], [`detect_encoding`], [`decode_text_as`], [`encoding_name`], [`encoding_from_name`] |
//!
//! # Regular expressions
//!
//! The C++ compiles its patterns with `QRegularExpression` (PCRE2) and Unicode properties on
//! (`unicodeRegex`). Here [`unicode_regex`] compiles with [`fancy_regex`] (look-arounds and
//! back-references, which the parsers use), Unicode on. `\w`, `\b`, `\d` and `\s` are Unicode in
//! both; `\w` differs at the edges (PCRE2: L, N, Mn, Pc; the regex crate: Alphabetic, M, Nd, Pc,
//! Join_Control) — the parsers spell their classes out (`[\p{L}\p{N}]`) instead. PCRE's `$` also
//! matches before a final "\n", the regex crate's does not: patterns that need "end of text" say
//! `\z` (as the C++ already does).
//!
//! # Differences from the C++ (pinned by tests)
//!
//! * A lone UTF-16 surrogate cannot occur in a Rust string: the C++ folds one to U+FFFD, which a
//!   facade does before calling in.
//! * [`compare_names`] breaks ties by UTF-16 code units, as `QString::compare` does (UTF-8 bytes
//!   would order U+E000…U+FFFF after the astral planes).
//! * Decoding: Qt's UTF-16 decoder keeps a lone surrogate, here it becomes U+FFFD; invalid UTF-8
//!   gives one U+FFFD per bad byte, as Qt's (not `String::from_utf8_lossy`'s one per maximal
//!   subpart); Qt's decoders skip one byte order mark at the start of what they decode, and so
//!   do these.

#![forbid(unsafe_code)]

mod decode;
mod find;
mod fold;
mod hash;
mod lines;
mod names;
mod words;

pub use decode::*;
pub use find::*;
pub use fold::*;
pub use hash::*;
pub use lines::*;
pub use names::*;
pub use words::*;
