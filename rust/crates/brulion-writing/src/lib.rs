//! The editor's AI assistant (`src/core/writing`, docs/UI.md "AI in the editor"): the selection,
//! or the block or paragraph at the caret, rewritten after an instruction ("Rewrite…": shorter,
//! clearer, spelling and grammar fixed, more formal or casual, translated), continued or summed up
//! by the model the user chose ([`brulion_ai`]). All of it pure: no I/O, no clock, no vault
//! (`#![forbid(unsafe_code)]`).
//!
//! | Module | C++ | What |
//! |---|---|---|
//! | [`writing`] | `writing.h`, `writing.cpp` | [`Action`], [`presets`], [`Input`], [`problem`], [`request`], [`clean`], [`edit`] and [`apply`] ([`Edit`]) |
//! | [`diff`] | `writing.h`, `writing.cpp` | [`diff()`]: the change word by word ([`Change`], [`ChangeKind`]) |
//!
//! ```
//! use brulion_writing::{Action, Input, apply, clean, edit, preset_instruction, request};
//!
//! let input = Input {
//!     action: Action::Rewrite,
//!     instruction: preset_instruction("shorter"),
//!     text: "Zażółć gęślą jaźń.".into(),
//!     ..Input::default()
//! };
//! let _request = request(&input); // → brulion_ai::Client::send
//! let result = clean("„Zażółć.”", &input, false);
//! let text = "Zażółć gęślą jaźń.";
//! assert_eq!(apply(text, &edit(text, 0, text.len(), &result, Action::Rewrite)), "Zażółć.");
//! ```
//!
//! # Differences from the C++
//!
//! * Positions (an [`Edit`]'s, the `from` and `to` of [`edit`]) are UTF-8 byte offsets (R5), not
//!   UTF-16 units; one inside a character moves back to its start (`offsets_are_bytes`,
//!   `an_offset_inside_a_character_moves_back`). They are `usize`: a negative position has no
//!   counterpart (the C++ clamps it to 0).
//! * Lengths the C++ counts in UTF-16 units stay so — the limits [`MAX_TEXT`] and
//!   [`MAX_CONTEXT`], the answer's token budget and the numbers in [`problem`]'s message — and a
//!   letter outside the basic plane is never cut in two (`a_long_text_is_cut_between_letters`).
//! * The regular expressions are the `regex` crate's: `\w`, `\s` and `\b` of the preamble and of
//!   the word diff are Unicode's, as PCRE2's with `UseUnicodePropertiesOption` (the two tables
//!   may differ for a few exotic characters); the fence's and the list marker's `\w` and `\d`
//!   are ASCII as in the C++ (`QRegularExpression` without that option).
//! * A `QString` holding a lone surrogate cannot reach Rust (R5).
//!
//! # Tests
//!
//! `tests/` carries every function and row of `tst_writing` (9 of 9), plus the byte-offset
//! rows, the rows the C++ leaves to chance (a letter outside the basic plane at every cut) and
//! property tests: a diff read back is both texts, the cleaning never panics and an applied edit
//! keeps what lies outside it.
#![forbid(unsafe_code)]

pub mod diff;
pub mod writing;

pub use diff::{Change, ChangeKind, diff};
pub use writing::{
    Action, Edit, Input, MAX_ANSWER, MAX_CONTEXT, MAX_TARGET_LANGUAGE, MAX_TEXT, action_from,
    action_name, apply, clean, compose_instruction, edit, instruction_for, preset_instruction,
    presets, problem, replacement, request, translate_instruction,
};
