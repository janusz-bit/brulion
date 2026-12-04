//! Brulion's notebook index — the Rust side of `src/core/index` (see the module table below).
//! Text is UTF-8 and every position a byte offset (R5); nothing here reads the clock, starts a
//! timer or a thread, or does I/O (R7): the host drives the index (its notifications, the
//! full-text index's background work, the cache's steps) and lends it time budgets.

#![forbid(unsafe_code)]

pub mod access;
pub mod canvasglue;
pub mod indexcache;
pub mod notecache;
pub mod properties;
pub mod query;
pub mod queryrun;
pub mod relocate;
pub mod resolve;
pub mod search;
pub mod smallsets;
pub mod snapshot;
pub mod suggest;
pub mod taskdeps;
pub mod tasktime;
pub mod textutil;
pub mod tr;
pub mod unlinked;
pub mod vaultindex;
pub mod views;

pub use brulion_markdown::{ParsedNote, VaultConfig, VaultPath};
pub use queryrun::{QueryCache, query_resolves_names, run_query};
pub use tr::Tr;
pub use vaultindex::*;
