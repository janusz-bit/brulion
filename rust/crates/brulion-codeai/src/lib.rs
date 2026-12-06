//! Code mode's texts written by the AI (`src/core/codeai`, docs/CODE.md, docs/CODE-GIT.md), as T3
//! Code writes them: a commit message from the changes, a pull request's title and description
//! from the branch's commits and its diff against the base, a new worktree's branch name from the
//! thread's first message, and a thread's title from its messages ("Regenerate title"). Pure: the
//! questions as [`brulion_ai::Request`], the answers read into what the app uses; the app sends the
//! requests (`#![forbid(unsafe_code)]`, no I/O but [`pull_request_template_in`]'s files).
//!
//! | Module | C++ | What |
//! |---|---|---|
//! | [`codeai`] | `codeai.h`, `codeai.cpp` | [`bounded`], [`head_and_tail`]; [`commit_message`]; [`pull_request`] ([`BranchRange`]), [`pull_request_template_in`], [`read_pull_request`] ([`PullRequestText`]); [`branch_name`] ([`BranchNaming`]), [`read_branch_name`]; [`title_context`], [`thread_title`], [`read_title`] |
//!
//! What goes to the model is bounded (a long diff cut, never between the halves of a character),
//! and what comes back is data: every reader takes one line or field, never more.
//!
//! # Differences from the C++
//!
//! * The limits ([`MAX_PATCH`], …) and `bounded`'s and `head_and_tail`'s `max` are `usize`, counted
//!   in UTF-16 units as the C++ counts them; a negative `max` has no counterpart (the C++'s row
//!   `-3` is `0` here).
//! * `\s` of the heading's and the label's patterns is ASCII's, as `QRegularExpression`'s without
//!   `UseUnicodePropertiesOption`; `title|tytuł` is matched without regard to case as PCRE2 does
//!   in UTF mode.
//! * A title needs a letter or a number *in the basic plane*: the C++ asks every UTF-16 unit
//!   (`QChar::isLetterOrNumber`), so a title of letters outside it alone ("𠀀") is none there and
//!   here (`a_title_of_letters_outside_the_basic_plane_alone_is_none`).
//! * [`pull_request_template_in`] reads with `std::fs`; a folder named like a template is skipped
//!   as `QFile::open` fails on it; the 6001 characters it keeps are UTF-16 units, a pair the cut
//!   would split is left out whole (the C++ keeps its first half).
//! * Lone surrogates cannot reach Rust (R5).
//!
//! # Tests
//!
//! `tests/` carries every function and `_data()` row of `tst_codeai` (16 of 16), plus property
//! tests (the readers never panic, `bounded` and `head_and_tail` keep their limits and never cut a
//! letter).
#![forbid(unsafe_code)]

pub mod codeai;
mod prompts;

pub use codeai::*;
