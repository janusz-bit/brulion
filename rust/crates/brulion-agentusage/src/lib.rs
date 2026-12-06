//! Agent usage — the port of the C++ core module `agentusage` (`src/core/agentusage`): what the AI
//! agents of this computer used, read from their own session logs (docs/UI.md "AI agents (ACP)",
//! "Its usage"): Claude Code's `projects/*.jsonl` and Codex's rollouts (plain, or compressed by
//! Codex: `rollout-*.jsonl.zst`) parsed into requests (a streamed message once), tokens by kind
//! and an API-equivalent cost from a dated price table; the folders read with an incremental
//! cache of their own. UI-free, no async runtime, no thread of its own (R7): the readings are
//! plain functions the host runs on its own thread; files through `std::fs`; any thread.
//!
//! | Module | C++ files | Holds |
//! |---|---|---|
//! | [`usage`] | `usage.h`, `usage.cpp` | [`claude_event`], [`codex_event`] (and [`CodexState`]), [`may_carry_usage`], [`Tokens`], [`Event`], [`Totals`], [`History`], [`Query`], [`last_days`], [`report`], [`claude_project_folder`], [`in_folder`] |
//! | [`prices`] | `prices.cpp`, the price part of `usage.h` | [`price_of`], [`normalized_model`], [`cost_of`], [`prompt_tokens`], [`PRICES_AS_OF`] |
//! | [`logstream`] | `logstream_p.h`, `logstream.cpp` | [`LogStream`]: a log's text in pieces, a compressed rollout decompressed as it is read |
//! | [`history`] | `history.h`, `history.cpp` | [`source_of`], [`read_history`], [`cache_file_for`]: the folders read with the incremental cache |
//! | [`reader`] | `reader.h`, `reader.cpp` | [`UsageReader`], [`ReadJob`]: the five-minute rhythm per source, the job for the host's thread |
//!
//! # Differences from the C++
//!
//! * Times are UTC milliseconds; a time the logs wrote without a zone is read as UTC (the C++
//!   takes the computer's zone). Dates are `jiff`'s; the days' time zone is a
//!   [`jiff::tz::TimeZone`] the host passes ([`ReadOptions::time_zone`]; the C++'s default is the
//!   computer's), and "now" a number ([`ReadOptions::now_ms`]).
//! * Zstandard is read by `ruzstd` (pure Rust) where the C++ has libzstd: a frame's checksum is
//!   not verified, and the text of a frame broken in the middle is released up to what the
//!   decoder lets go of (all but its last window), where libzstd gives every block decoded before
//!   the broken one. Skippable frames are passed over, a window beyond 2^24 refused before any
//!   of it is decoded.
//! * The reading is a function ([`read_history`], [`ReadJob::run`]), not a `QThreadPool`: one at
//!   a time is the host's to keep; [`UsageReader`] has no signal ([`UsageReader::take_changed`]),
//!   no `waitForDone` (the host joins its thread), and cancels the readings on its way when it is
//!   dropped, without waiting for them.
//! * The cache's JSON is the C++'s, key for key, but its buckets are in key order (the C++'s are
//!   in `QHash` order), so a file written here is the same on every run.
//! * Log lines go through the `log` crate with the target `brulion.app`.

#![forbid(unsafe_code)]

pub mod history;
pub mod logstream;
pub mod prices;
pub mod reader;
pub mod usage;

pub use history::*;
pub use logstream::*;
pub use prices::*;
pub use reader::*;
pub use usage::*;
