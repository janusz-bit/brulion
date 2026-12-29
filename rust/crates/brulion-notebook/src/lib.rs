//! What the app and the command line do to a notebook (`src/core/notebook`), GUI-free, so the two
//! behave identically: the port of the C++ module, as a pure crate (docs/RUST.md "Before the
//! bridge").
//!
//! | Module | C++ | What |
//! |---|---|---|
//! | [`capture`] | `capture.h` | [`build_capture_line`]: "Kupić mleko jutro o 18" → "- [ ] Kupić mleko ⏰ 2026-10-15 18:00" |
//! | [`journals`] | `journals.h` | [`day_note`] (which file a day's note is, plain or encrypted), [`encrypted_day_at`], [`EncryptedDays`], [`journal_file_for`], [`existing_journal`], [`ensure_journal`], [`new_journal_text`], [`template_text`], [`append_block`], [`block_from_text`] |
//! | [`periodicnotes`] | `periodicnotes.h` | the weekly and monthly notes the same way |
//! | [`embeds`] | `embeds.h` | [`insert_block_after_embed`], [`insert_block_before_embed`] |
//! | [`itemref`] | `itemref.h` | [`ItemRef`]: "Dom.md#L12@3f9a01bc", "Dom.md#^id", "^id", "((id))"; [`resolve`] |
//! | [`links`] | `links.h` | [`page_link_target`], [`copied_link`], [`block_links`] |
//! | [`pages`] | `pages.h` | pages and folders: [`create_page`], [`create_folder`], [`relocate`] (rename and move keeping every link and tag), [`delete_path`] |
//! | [`replace`] | `replace.h` | text replaced in the whole notebook with a preview: [`plan_replace`], [`ReplaceScan`], [`apply_replace`], [`rewrite_note`], [`undo_replaced_file`] |
//! | [`pool`] | `indexloader.h`'s `WorkerPool` | the threads the host lends |
//! | [`share`] | `share.h` | what another app shares ("Share → Brulion", `--open`): the platform's JSON, the share target's query, [`compose_shared_text`], [`page_for_opened_file`], decoding, titles and blocks of shared files |
//! | [`json`] | `json.h` | the JSON of tasks, blocks, query results, search hits, calendar items, notifications and the notebook's settings, as brulion-cli prints it |
//! | [`views`] | `views.h` | database views of queries and bases as JSON: [`run_view`], [`view_text`] |
//! | [`indexloader`] | `indexloader.h` | [`IndexLoader`]: the index loaded on the host's worker threads (or inline), from the index cache where it can be |
//! | [`indexcachekeeper`] | `indexcachekeeper.h` | [`IndexCacheKeeper`]: the index cache file kept up to date (timers are the host's), [`index_cache_budget`] |
//! | [`session`] | `session.h` | [`Notebook`]: a vault opened headless — lazy index following the vault, the device's write lock, compare-and-swap edits with History |
//! | [`cleanup`] | `cleanup.h` | [`unreferenced_files`] |
//! | [`cleanupscan`] | (none) | [`scan_cleanup`], [`trash_unreferenced`], [`load_favorites`]: what the clean-up offers and moves |
//! | [`tasktools`] | `tasktools.h` | task dependencies and clocks for the app's views |
//! | [`reviewlog`] | `reviewlog.h` | the flashcards' review log and the notebook's FSRS weights |
//!
//! Nothing here reads the clock: callers pass `now` (a [`brulion_dates::Now`]), as the C++ does.
//! The C++ takes one `VaultConfig`; here the full settings are `brulion_vault::config::VaultConfig`
//! and the Markdown dialect reads `brulion_markdown::VaultConfig` ([`dialect_config`] makes it).
//! A `QDate` / `QDateTime` that may be invalid in the C++ is a valid `jiff` value here (a test row
//! of an invalid date has no counterpart); a `-1` line is `None`; positions are bytes (R5).

#![forbid(unsafe_code)]

pub mod capture;
pub mod cleanup;
pub mod cleanupscan;
pub mod embeds;
mod filenames;
pub mod follow;
pub mod indexcachekeeper;
pub mod indexloader;
pub mod itemref;
pub mod journals;
pub mod json;
pub mod links;
pub mod pages;
pub mod periodicnotes;
pub mod pool;
pub mod replace;
pub mod reviewlog;
pub mod searchpump;
pub mod session;
pub mod share;
mod support;
pub mod tasktools;
pub mod views;

pub use capture::{CaptureKind, CaptureLine, build_capture_line, capture_kind_name};
pub use cleanup::{UnreferencedFile, unreferenced_files};
pub use cleanupscan::{
    AllLocked, CleanupHost, CleanupItem, CleanupScan, CleanupTrash, FAVORITE_PREFIX, OpenSecrets,
    UnreadFile, UnreadReason, load_favorites, scan_cleanup, trash_unreferenced,
};
pub use embeds::{EmbedInsertion, insert_block_after_embed, insert_block_before_embed};
pub use follow::{apply_changes, follow_events, index_file};
pub use indexcachekeeper::{
    IndexCacheKeeper, KeeperEvent, KeeperPolicy, index_cache_budget, write_index_cache_file,
};
pub use indexloader::{
    IndexLoader, LoaderEvent, LoaderOptions, LoaderStats, LoaderStep, index_cache_app_identity,
};
pub use itemref::{
    ItemRef, ResolvedLine, ResolvedStatus, format_block_ref, format_line_ref, format_ref,
    line_hash, looks_like_item_ref, parse_item_ref, resolve,
};
pub use journals::{
    DayNote, EncryptedDay, EncryptedDays, EnsuredJournal, append_block, block_from_text, day_note,
    encrypted_day_at, encrypted_note_of, ensure_journal, existing_journal, journal_file_for,
    new_journal_text, template_text,
};
pub use json::{
    block_json, block_kind_name, calendar_item_json, calendar_kind_name, dataview_inline_json,
    dataview_result_json, dataview_type_name, link_kind_name, notification_json,
    priority_from_name, priority_name_of, query_item_json, query_result_json, query_type_name,
    reminder_json, search_hit_json, task_json, task_status_from_name, task_status_name,
    vault_config_json,
};
pub use links::{
    BlockLinks, CopiedLink, block_links, copied_link, page_link_target, page_link_target_in,
};
pub use pages::{
    CreatedFolder, CreatedPage, DeletedPath, FolderInfo, PathProblem, PathProblemKind,
    PlannedRewrite, RebasedSetting, Relocation, RelocationImpact, SpecialPath, WriteText,
    add_relocation_plan, build_index, create_folder, create_page, create_planned_page, delete_path,
    encrypted_note_stem, encrypted_page_at, file_moves, folder_info, folder_paths,
    hidden_typed_segment, holds_utf8, leave_notes_not_utf8, move_path, new_page_path,
    new_page_text, next_free_page_path, planned_folder, planned_page, relocate, relocation_checks,
    relocation_impact, relocation_problem, rename_folder, rename_page, renamed_path,
    resolve_encrypted_page_link, specials_within, spelled_folders, without_md_extension,
};
pub use periodicnotes::{
    ensure_periodic_note, existing_periodic_note, new_periodic_text, periodic_file_for,
};
pub use pool::{Job, Waker, WorkerPool};
pub use replace::{
    REPLACE_MAX_FILE_BYTES, ReadKind, ReplaceChoice, ReplaceFile, ReplaceHit, ReplaceLimits,
    ReplacePlan, ReplaceScan, ReplaceStatus, ReplacedFile, ScanStep, UndoReplaceStatus,
    apply_replace, apply_to_file, is_replaceable_note, plan_detached_read, plan_file, plan_replace,
    replaceable_text, rewrite_note, undo_replaced_file,
};
pub use reviewlog::{notebook_weights, review_log};
pub use searchpump::SearchPump;
pub use session::{
    BeforeWrite, Current, Edit, Notebook, NotebookLock, NotebookOptions, OpenError, WriteOptions,
    WriteResult, WriteStatus, content_hash, decode_text, device_state_path, docs_notebook_folder,
    docs_notebook_language, keep_device_state_private, std_process_alive,
};
pub use share::*;
pub use support::dialect_config;
pub use tasktools::{
    TaskPlace, dependency_candidates, first_task_with_id, running_clock_places, task_at,
    task_relations,
};
pub use views::{ViewRequest, run_view, view_result_from_json, view_result_json, view_text};
