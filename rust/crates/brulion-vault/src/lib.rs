//! The notebook's files on disk — the port of the C++ core module `vault` (`src/core/vault`).
//!
//! (Documentation in progress.)

#![forbid(unsafe_code)]

pub mod config;
mod contentcache;
pub mod fs;
pub mod history;
pub mod localstore;
pub mod memfs;
mod moves;
pub mod obsidian;
mod scan;
pub mod settingsnote;
#[cfg(feature = "std-fs")]
pub mod stdfs;
pub mod types;
pub mod util;
mod vault;
mod writes;

pub use contentcache::ContentCache;
pub use fs::{
    CreateError, FsWriter, Kind, Meta, RecordingWatcher, Replaced, SystemClock, Target, VaultClock,
    VaultFs, VaultWatcher,
};
pub use history::{History, HistoryEntry, HistoryPolicy};
pub use localstore::LocalStore;
pub use memfs::{MemFs, MemWatchHandle, MemWatcher, Stamps};
#[cfg(feature = "std-fs")]
pub use stdfs::StdFs;
pub use types::*;
pub use vault::{
    BeforeRenameHook, DetachedRead, MAX_READ_BYTES, PIECE_BYTES, ScanState, StorageProbe,
    TRASH_FOLDER, Timer, TrashInfo, Vault, VaultEvent, VaultScanStatus, WatcherFactory,
    WriteExecutor, WriteOutcome, WriteWaker,
};
pub use writes::{AfterWrite, AsyncTextWrite};
