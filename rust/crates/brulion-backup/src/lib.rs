//! Automatic backups of a notebook (`src/core/backup`, docs/ARCHITECTURE.md "Data safety"), GUI
//! free: the port of the C++ module as a pure crate (docs/RUST.md "Before the bridge").
//!
//! Backups are plain ZIP archives of the notebook's files exactly as bytes: everything
//! `Vault::files()` lists, the notebook's own files of its settings folder
//! ([`is_notebook_data_file`]: `.brulion/config.json`, `.brulion/dictionary.txt` and the comments,
//! `.brulion/comments/*.md`) and the empty folders (directory entries); never `.trash`, `.git`,
//! anything else under `.brulion` or other ignored and temporary files. The list recognises a
//! file by its whole name (`Brulion-<notebook>-yyyy-MM-dd-HHmmss.zip`); whose it is and whether it
//! is complete the archive's comment says (a small JSON object any ZIP tool ignores), R8: byte
//! for byte what the C++ writes and reads.
//!
//! | Module | C++ | What |
//! |---|---|---|
//! | [`backup`] | `backup.h` | names: [`backup_file_name`], [`backup_file_time`] (no time: not ours), [`free_backup_path`]; whose it is: [`backup_manifest`] / [`read_backup_manifest`]; the folder: [`list_backups`] newest first, [`backups_to_prune`] / [`prune_backups`], [`remove_stale_partials`], [`is_inside_folder`], [`check_folder_writable`], [`is_case_insensitive_folder`]; what goes in: [`collect_sources`], [`is_notebook_data_file`], [`fingerprint`]; the schedule: [`is_due`], [`decide`] |
//! | [`zipwriter`] | `zipwriter_p.h` | [`ZipWriter`]: a ZIP written entry by entry, a file's bytes handed over and deflated in pieces, ZIP64 where a size needs it, the manifest as the comment |
//! | [`archive`] | `archive.h` | [`BackupWriter`] (one ZIP: streamed, files changed during the run read again, written to a temporary file and renamed on success); [`ArchiveReader`] (a backup read with strict checks: [`ArchiveReader::read_entries`], `verify`, `read`, `extract_to`, [`Extraction`]); [`check_entry_path`] / [`check_folder_path`] (what a backup may contain) |
//! | [`restore`] | `restore.h` | [`plan_restore`] (pure: what would change, come back, go to the trash), [`RestoreChecker`] (a backup checked against the notebook), [`RestoreApplier`] (the plan applied through the Vault: History snapshots, the trash) |
//! | [`task`] | `taskrunner_p.h` | [`Task`]: work that can stop between steps; the host runs it |
//!
//! Nothing here reads the clock (callers pass `now`) or starts a thread: a long piece of work —
//! [`BackupWriter`], [`RestoreChecker`] — is a [`Task`] whose `step(budget_ms)` the host calls on a
//! thread of its pool ([`run_to_end`]) or one slice per turn of its event loop (the browser);
//! [`RestoreApplier`] writes through the owner's `Vault` and is stepped with it. The C++'s
//! `finished()` signals are the host's: it takes the result when `step` says it is done.
//!
//! # Differences from the C++ (each pinned by a test)
//!
//! * `QDateTime` is a civil date-time (the local wall clock, what a name holds); `remove_stale_partials`
//!   takes the instant (ms since the epoch). A day-based decision ([`is_due`]) compares the wall
//!   clocks, so a clock set back inside a repeated hour is "in the future" only by its wall time.
//! * There is no `year 0` (`QDate` has none): a name with "0000" is not a backup's.
//! * [`collect_sources`] and [`notebook_files`] take `&mut Vault` (`Vault::stat` is `&mut` here).
//! * The reader is the crate's own (`zipread`), checked as miniz's reader is: stored entries with
//!   other sizes, an entry without compressed bytes, a local header beyond the file, several
//!   disks and a directory beyond the file make the archive "no ZIP"; where a damaged header would
//!   be read differently by miniz the verdicts may differ (hostile input is refused either way).
//!   A name that begins with a byte order mark loses it, as Qt's decoder drops it.
//! * `ArchiveEntry::index` is a `usize` (the C++'s -1 for none has no counterpart).
//! * An entry is inflated in pieces of 64 KiB (miniz's callback gives up to 32 KiB).
//! * `RestoreApplier` reads and writes on the caller's thread, one file at a time (the C++ reads
//!   the next files ahead on a pool's thread); its warnings and `aboutToRemove` events are
//!   `take_warnings()` / `take_events()`.
//! * `FolderWork` (short file operations off the owner's thread) is the host's: its callers
//!   run the plain functions ([`list_backups`], [`prune_backups`], …) on a thread they own.
//! * The deflated bytes are those of `miniz_oxide` (`flate2`), the Rust port of the miniz the C++
//!   links: the same parameters and levels, read back byte for byte by every reader; they equal
//!   the C++'s except where the two libraries' encoders differ.

#![forbid(unsafe_code)]

pub mod archive;
pub mod backup;
pub mod restore;
pub mod task;
mod zipread;
pub mod zipwriter;

pub use archive::{
    ArchiveEntry, ArchiveInfo, ArchiveLimits, ArchiveProblem, ArchiveReader, BackupWriter,
    Canceller, EntryPath, Extraction, OnRead, ProgressHandle, Step, WriteError, WriteOptions,
    WriteResult, check_entry_path, check_folder_path, file_crc32,
};
pub use backup::{
    BROWSER_DEFAULT_KEEP, BackupFile, BackupManifest, DEFAULT_KEEP, Decision, Interval, MAX_KEEP,
    MIN_KEEP, Pruned, ScheduleState, Settings, SourceFile, Sources, backup_file_name,
    backup_file_time, backup_manifest, backups_to_prune, check_folder_writable, collect_sources,
    decide, fingerprint, free_backup_path, is_case_insensitive_folder, is_due, is_inside_folder,
    is_notebook_data_file, list_backups, notebook_file_part, prune_backups, read_backup_manifest,
    remove_stale_partials,
};
pub use restore::{
    MAX_RESTORED_ENTRY_BYTES, NotebookFile, PlannedWrite, RestoreApplier, RestoreCheck,
    RestoreCheckOptions, RestoreChecker, RestorePlan, RestoreResult, notebook_files,
    notebook_folders, plan_restore,
};
pub use task::{INLINE_SLICE_MS, POOL_STEP_MS, Task, run_to_end};
pub use zipwriter::{ZipError, ZipOptions, ZipWriter};
