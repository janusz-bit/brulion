//! What the app and the command line do to a notebook (`src/core/notebook`), GUI-free, so the two
//! behave identically: the port of the C++ module, as a pure crate (docs/RUST.md "Before the
//! bridge").
//!
//! | Module | C++ | What |
//! |---|---|---|
//! | [`capture`] | `capture.h` | [`build_capture_line`]: "Kupić mleko jutro o 18" → "- [ ] Kupić mleko ⏰ 2026-10-15 18:00" |
//! | [`journals`] | `journals.h` | [`journal_file_for`], [`existing_journal`], [`ensure_journal`], [`new_journal_text`], [`template_text`], [`append_block`], [`block_from_text`] |
//! | [`periodicnotes`] | `periodicnotes.h` | the weekly and monthly notes the same way |
//! | [`embeds`] | `embeds.h` | [`insert_block_after_embed`], [`insert_block_before_embed`] |
//! | [`itemref`] | `itemref.h` | [`ItemRef`]: "Dom.md#L12@3f9a01bc", "Dom.md#^id", "^id", "((id))"; [`resolve`] |
//! | [`links`] | `links.h` | [`page_link_target`], [`copied_link`], [`block_links`] |
//! | [`cleanup`] | `cleanup.h` | [`unreferenced_files`] |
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
pub mod embeds;
pub mod itemref;
pub mod journals;
pub mod links;
pub mod periodicnotes;
pub mod reviewlog;
mod support;
pub mod tasktools;

pub use capture::{CaptureKind, CaptureLine, build_capture_line, capture_kind_name};
pub use cleanup::{UnreferencedFile, unreferenced_files};
pub use embeds::{EmbedInsertion, insert_block_after_embed, insert_block_before_embed};
pub use itemref::{
    ItemRef, ResolvedLine, ResolvedStatus, format_block_ref, format_line_ref, format_ref,
    line_hash, looks_like_item_ref, parse_item_ref, resolve,
};
pub use journals::{
    EnsuredJournal, append_block, block_from_text, ensure_journal, existing_journal,
    journal_file_for, new_journal_text, template_text,
};
pub use links::{
    BlockLinks, CopiedLink, block_links, copied_link, page_link_target, page_link_target_in,
};
pub use periodicnotes::{
    ensure_periodic_note, existing_periodic_note, new_periodic_text, periodic_file_for,
};
pub use reviewlog::{notebook_weights, review_log};
pub use support::dialect_config;
pub use tasktools::{
    TaskPlace, dependency_candidates, first_task_with_id, running_clock_places, task_at,
    task_relations,
};
