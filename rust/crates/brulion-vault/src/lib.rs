//! The notebook's files on disk — the port of the C++ core module `vault` (`src/core/vault`).
//!
//! (Documentation in progress.)

#![forbid(unsafe_code)]

pub mod config;
pub mod fs;
pub mod history;
pub mod localstore;
pub mod memfs;
#[cfg(feature = "std-fs")]
pub mod stdfs;
pub mod types;
pub mod util;

pub use fs::{CreateError, FsWriter, Kind, Meta, Replaced, SystemClock, Target, VaultClock, VaultFs, VaultWatcher};
pub use history::{History, HistoryEntry, HistoryPolicy};
pub use localstore::LocalStore;
pub use memfs::{MemFs, MemWatchHandle, MemWatcher, Stamps};
#[cfg(feature = "std-fs")]
pub use stdfs::StdFs;
pub use types::*;
