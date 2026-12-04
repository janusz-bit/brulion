//! Brulion's notebook index — the Rust side of `src/core/index` (see the module table below).
//! Text is UTF-8 and every position a byte offset (R5); nothing here reads the clock, starts a
//! timer or a thread, or does I/O (R7): the host drives the index (its notifications, the
//! full-text index's background work, the cache's steps) and lends it time budgets.

#![forbid(unsafe_code)]

pub mod query;
pub mod search;
pub mod suggest;
pub mod textutil;
pub mod tr;

pub use brulion_markdown::{ParsedNote, VaultConfig, VaultPath};
pub use tr::Tr;

/// A vault path shared by the index's records and results (the parent's definition wins on a merge).
pub type SharedPath = std::sync::Arc<str>;
