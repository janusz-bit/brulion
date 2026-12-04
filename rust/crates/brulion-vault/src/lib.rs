//! The notebook's files on disk — the port of the C++ core module `vault` (`src/core/vault`).
//!
//! (Documentation in progress.)

#![forbid(unsafe_code)]

pub mod config;
pub mod fs;
pub mod memfs;
pub mod obsidian;
pub mod settingsnote;
#[cfg(feature = "std-fs")]
pub mod stdfs;
pub mod types;
pub mod util;

pub use fs::{CreateError, FsWriter, Kind, Meta, Replaced, SystemClock, Target, VaultClock, VaultFs, VaultWatcher};
pub use memfs::{MemFs, MemWatchHandle, MemWatcher, Stamps};
#[cfg(feature = "std-fs")]
pub use stdfs::StdFs;
pub use types::*;
