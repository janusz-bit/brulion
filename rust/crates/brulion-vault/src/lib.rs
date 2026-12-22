//! The notebook's files on disk — the port of the C++ core module `vault` (`src/core/vault`):
//! the listing and its cache, atomic writes with the folder's stamps around their steps (the echo
//! of an own save recognised without a listing), changes reported per operation, the trash,
//! external changes found by the watcher's batches and by rescans (renames paired by content,
//! nothing reported as deleted from a folder that could not be listed, an unmounted card or an
//! empty mount point), compare-and-swap writes and their async form, symbolic links never
//! followed into or out of the notebook unless allowed; `.brulion/config.json` ([`config`]), an
//! Obsidian vault's settings ([`obsidian`]), the settings note ([`settingsnote`]), the device's
//! version history ([`history`]) and key/value store ([`localstore`]). `vault.h`'s "Semantics"
//! hold here word for word; the module docs and each type say what is the C++'s.
//!
//! # No I/O of its own (R7)
//!
//! The file system comes in through [`VaultFs`], its watcher through [`VaultWatcher`], the wall
//! clock through [`VaultClock`] ([`fs`]). Phase 0's `brulion-host` has no file system trait
//! (branch `t3/rust-phase0-foundation`, 2026-12-04), so the trait is defined here in its shape
//! (object-safe, `Send + Sync`, blocking calls on a thread the host owns); the bridge's facade
//! implements it over Qt, or a Rust host uses `StdFs` (feature `std-fs`, `std::fs`). [`MemFs`]
//! is a file system in memory for the tests: links, permissions, letter case folded or not, the
//! file system's clock fine, ticking or in whole milliseconds, storage identities, a watcher whose
//! events the test delivers, faults.
//!
//! The C++'s signals and callbacks are [`VaultEvent`]s in their order ([`Vault::take_events`]):
//! `changed()`, `configChanged()`, `scanStatusChanged()`, an async write's `done`
//! ([`VaultEvent::WriteDone`], with the ticket `reportingWrite()` gave). Its timers (the watcher's
//! batch, the periodic rescan, the wait for a write's echo) are the host's:
//! [`VaultEvent::StartTimer`] / [`VaultEvent::StopTimer`], then [`Vault::on_timer`]. The writer
//! thread of [`Vault::write_text_if_unchanged_async`] is the host's executor; a finished job
//! rings the host's waker, which calls [`Vault::merge_finished_writes`] on the vault's thread.
//!
//! # Where it matches Qt on purpose
//!
//! * Every persisted format byte for byte (R8): the notes' bytes as given (BOM kept on rewrites,
//!   line endings untouched), trash names `Name (yyyyMMdd-HHmmss) n.ext` in local time, the trash's
//!   metadata in `store.json` (`trash/<path>` → `{original, deletedAt}`), History's index and
//!   objects, `store.json`, config.json written as `QJsonDocument::Indented` with unknown keys kept.
//! * Paths are `QString`s' rules: sorted by UTF-16 code units, NFC through `paths::normalize`,
//!   letter case through `QString::toLower` (`brulion-util`), on-disk spellings (NFD names from
//!   macOS) remembered per entry; `QDir::cleanPath` of the root; `QFileInfo`'s answers (a link's
//!   kind followed, `isSymLink` of the entry itself).
//! * Content hashes are FNV-1a 64 in hex (`brulion-text`); text is `QString::fromUtf8` (a BOM
//!   dropped, one U+FFFD per bad byte) after a BOM is cut, as `vaultutil::decodeUtf8`.
//! * The error messages are the C++'s English source texts (the bridge translates them).
//!
//! # Differences
//!
//! * Reads and queries that merge an async write in flight report it at once into the event
//!   queue (the C++ leaves `done` and `changed()` to the event loop); the host takes them after
//!   the call, so the caller still sees nothing change inside it. The config is reloaded in
//!   that report rather than later.
//! * `read_text` returns a `String`; [`Vault::read_text_shared`] the very `Arc<str>` the content
//!   cache keeps (the C++ shares its `QString`); [`Vault::holds_text`] compares `Arc`s.
//! * Where the C++ takes the first entry its `QHash` gives (`existingCase`, a stored case
//!   variant), the Rust takes the first in path order.
//! * `open()` returns `Result<(), String>`; a read gives `Option` with [`Vault::error_string`];
//!   staging files are returned with their open writer; `open_for_reading` gives a reader.
//! * The temporary file of the fallback without a sync of its own ([`VaultFs::syncs`] false) is
//!   `.brulion-tmp-…`, not `QSaveFile`'s name.
//! * Trash stamps and History times are in the clock's [`VaultClock::time_zone`], not the
//!   system's; times are ms since the epoch.
//! * The public `watchFile()` is [`Vault::watch_file_itself`].
//! * Lone surrogates cannot reach Rust (a name holding one is U+FFFD at the bridge).
//!
//! # Checked against the C++
//!
//! Every test function of `tests/core/vault` (13 files) with every `_data` row, over [`MemFs`]
//! and a few on the real disk over `StdFs`; proptests; and differential tests whose answers the
//! C++ module gave: 3000 whole scenarios on the real disk (`tests/qt_vault_scenarios.txt.gz`:
//! every operation's result and reported changes, then the files, folders, trash, the disk's
//! bytes, History's versions and the trash's metadata — no difference), 1400 History/LocalStore
//! sequences, 18 229 inputs of the settings' pure functions and the path helpers.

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

pub use config::is_notebook_data_file;
pub use contentcache::ContentCache;
pub use fs::{
    CreateError, FsWriter, Kind, Meta, RecordingWatcher, Replaced, SystemClock, Target, VaultClock,
    VaultFs, VaultWatcher,
};
pub use history::{History, HistoryEntry, HistoryPolicy};
pub use localstore::{KeySnapshot, LocalStore, PendingChanges};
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
