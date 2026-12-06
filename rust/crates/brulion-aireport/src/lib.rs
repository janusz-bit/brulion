//! A report of an AI response (`src/core/aireport`, docs/UI.md "AI chat": Report response): the
//! user flags an answer of the AI as offensive, sexual, violent, harassing, false or something
//! else, and the report goes to Brulion's developers — Brulion has no server of its own, so it is
//! a link the user opens and sends there: a new issue of the repository on GitHub (public), or an
//! email when the build names an address. Pure functions, no I/O: nothing is sent
//! (`#![forbid(unsafe_code)]`).
//!
//! | Module | C++ | What |
//! |---|---|---|
//! | [`report`] | `aireport.h`, `aireport.cpp` | [`Reason`] and its ids and texts, [`Report`], [`title`], [`body`], [`fenced`], [`Link`] with [`issue_link`], [`email_link`] and [`link`] (the texts cut to fit), [`is_email_address`], [`place`], [`model_description`] |
//!
//! The report is written in English, the user's and the AI's texts each in a code fence,
//! literally; a link longer than the limit gets the long texts cut — each to the same length, the
//! shorter ones whole — and says so under each one cut.
//!
//! # Differences from the C++
//!
//! * A [`Link`]'s address is `brulion_qurl::Url` (`QUrl`): its query is read back from
//!   [`brulion_qurl::Url::to_encoded`] (the crate has no `QUrlQuery`).
//! * [`Report`]'s `where` is `where_` (a keyword); lengths and limits are UTF-16 units as the C++
//!   counts them, a letter outside the basic plane is never cut in two.
//! * `limit` and `max_length` are `i64` and `usize`; a negative limit means "none" as before.
//!
//! # Tests
//!
//! `tests/` carries every function and row of `tst_aireport` (14 of 14), and property tests: a
//! link fits its limit and reads back as the report, a fence is longer than any run of backticks
//! in it.
#![forbid(unsafe_code)]

pub mod report;

pub use report::{
    Link, MAX_LINK_LENGTH, Reason, Report, body, email_link, fenced, is_email_address, issue_link,
    link, model_description, place, reason_from_id, reason_id, reason_text, reasons,
    repository_url, title,
};
