//! Agent limits — the port of the C++ core module `agentlimits` (`src/core/agentlimits`): the
//! subscription limits of an AI agent's account (docs/UI.md "AI agents (ACP)", "Its limits").
//! UI-free, no I/O of its own (R7: HTTP through [`brulion_host::Http`], time through
//! [`brulion_host::Clock`]; the sign-in file is read with `std::fs`). One thread, the host's main one: a reader holds `Rc` state its
//! callbacks reach (the host's callbacks are not `Send`).
//!
//! | Module | C++ files | Holds |
//! |---|---|---|
//! | [`limits`] | `limits.h`, `limits.cpp` | [`provider_of`], [`credentials_file`], [`claude_credentials`], [`codex_credentials`], [`read_credentials`], [`claude_usage`], [`codex_usage`], [`usage_request`], [`usage_from`], [`level_of`] |
//! | [`reader`] | `reader.h`, `reader.cpp` | [`LimitsReader`]: at most every five minutes per [`Account`], the token registered with the event log's redaction while its request is on its way |
//!
//! # Differences from the C++
//!
//! * Times are UTC milliseconds (`Option<i64>`; `None` is the invalid `QDateTime`). A time the
//!   provider wrote without a zone is read as UTC (the C++ takes the system's zone).
//! * `HttpRequest` has no body limit: [`usage_from_result`] answers `Offline` for a body above
//!   [`MAX_BODY_BYTES`] (the C++'s transport refuses it) and for any request that got no response
//!   ([`brulion_host::HttpError`]: the C++'s status 0).
//! * `LimitsReader` takes the host's [`brulion_host::Clock`] and [`brulion_host::Http`] (`refresh`
//!   gets the `Http`), has no signal ([`LimitsReader::take_changed`] gives the keys) and no
//!   `QObject` parent; its state is shared with the callback, which a dropped reader ignores.
//! * The log's lines go through the `log` crate with the target `brulion.app`.
//! * Text is UTF-8; the cuts (`left(40)`, `left(80)`) count UTF-16 units as `QString` does.

#![forbid(unsafe_code)]

pub mod limits;
pub mod reader;

pub use limits::*;
pub use reader::*;
