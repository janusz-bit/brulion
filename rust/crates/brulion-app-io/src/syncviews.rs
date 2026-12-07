//! Sync-run detail view model and IO list helpers (`src/app/io/syncviews.{h,cpp}`).

use std::collections::BTreeMap;

use brulion_sync::synchistory::{SyncOutcome, SyncRunRecord, sync_outcome_name, time_text};
use brulion_sync::synctypes::{
    SyncFileError, SyncPhaseTime, SyncRequestTime, SyncStats, sync_trigger_name,
};

use crate::host::fuzzy_rank_list;

/// Host seam providing detailed records for past sync runs (`WorkspaceSync::runDetails`).
pub trait SyncHistoryHost {
    fn run_details(&self, number: i32) -> Option<SyncRunDetails>;
}

/// Counts summary of a single sync run.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SyncRunCounts {
    pub uploaded: i32,
    pub downloaded: i32,
    pub merged: i32,
    pub deleted_local: i32,
    pub deleted_remote: i32,
    pub conflicts: i32,
    pub file_errors: i32,
    pub skipped: i32,
    pub pending_deletions: i32,
    pub folders_created: i32,
    pub folders_deleted: i32,
    pub folders_moved: i32,
    pub folders_moved_here: i32,
    pub files_moved: i32,
    pub files_moved_here: i32,
}

/// Structured details of one sync run for the Sync History details dialog.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SyncRunDetails {
    pub number: i32,
    pub trigger: String,
    pub started: String,
    pub finished: String,
    pub duration_ms: i64,
    pub outcome: String,
    pub error_code: String,
    pub error_message: String,
    pub error_status: i32,
    pub repeats: i32,
    pub first_started: String,
    pub counts: SyncRunCounts,
    pub stats: SyncStats,
    pub phases: Vec<SyncPhaseTime>,
    pub errors: Vec<SyncFileError>,
    pub conflicts: Vec<String>,
}

impl SyncRunDetails {
    /// Build a view-ready [`SyncRunDetails`] from a [`SyncRunRecord`].
    pub fn from_record(record: &SyncRunRecord) -> Self {
        Self {
            number: record.number,
            trigger: sync_trigger_name(record.trigger).to_owned(),
            started: time_text(record.started.as_ref()),
            finished: time_text(record.finished.as_ref()),
            duration_ms: record.duration_ms,
            outcome: sync_outcome_name(record.outcome).to_owned(),
            error_code: record.error_code.clone(),
            error_message: record.error_message.clone(),
            error_status: record.error_status,
            repeats: record.repeats,
            first_started: time_text(record.first_started.as_ref()),
            counts: SyncRunCounts {
                uploaded: record.uploaded,
                downloaded: record.downloaded,
                merged: record.merged,
                deleted_local: record.deleted_local,
                deleted_remote: record.deleted_remote,
                conflicts: record.conflicts,
                file_errors: record.file_errors,
                skipped: record.skipped,
                pending_deletions: record.pending_deletions,
                folders_created: record.folders_created,
                folders_deleted: record.folders_deleted,
                folders_moved: record.folders_moved,
                folders_moved_here: record.folders_moved_here,
                files_moved: record.files_moved,
                files_moved_here: record.files_moved_here,
            },
            stats: record.stats.clone(),
            phases: record.phases.clone(),
            errors: record.errors.clone(),
            conflicts: record.conflict_paths.clone(),
        }
    }

    pub fn is_ok(&self) -> bool {
        self.outcome == sync_outcome_name(SyncOutcome::Ok)
    }
}

/// Events emitted by [`SyncRunInfo`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SyncRunEvent {
    NumberChanged,
    DetailsChanged,
}

/// Read-only view of one sync run (`SyncRunInfo`).
///
/// Reloads only when the selected run number changes or [`Self::refresh`] is called explicitly.
#[derive(Debug, Default)]
pub struct SyncRunInfo {
    number: i32,
    details: Option<SyncRunDetails>,
    events: Vec<SyncRunEvent>,
}

impl SyncRunInfo {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn number(&self) -> i32 {
        self.number
    }

    pub fn set_number(&mut self, number: i32, host: Option<&dyn SyncHistoryHost>) {
        if self.number == number {
            return;
        }
        self.number = number;
        self.events.push(SyncRunEvent::NumberChanged);
        self.refresh(host);
    }

    pub fn refresh(&mut self, host: Option<&dyn SyncHistoryHost>) {
        let next = if self.number > 0 {
            host.and_then(|h| h.run_details(self.number))
        } else {
            None
        };
        if next == self.details {
            return;
        }
        self.details = next;
        self.events.push(SyncRunEvent::DetailsChanged);
    }

    pub fn details(&self) -> Option<&SyncRunDetails> {
        self.details.as_ref()
    }

    pub fn stats(&self) -> Option<&SyncStats> {
        self.details.as_ref().map(|d| &d.stats)
    }

    pub fn counts(&self) -> Option<&SyncRunCounts> {
        self.details.as_ref().map(|d| &d.counts)
    }

    pub fn phases(&self) -> &[SyncPhaseTime] {
        self.details.as_ref().map_or(&[], |d| d.phases.as_slice())
    }

    pub fn errors(&self) -> &[SyncFileError] {
        self.details.as_ref().map_or(&[], |d| d.errors.as_slice())
    }

    pub fn conflicts(&self) -> &[String] {
        self.details
            .as_ref()
            .map_or(&[], |d| d.conflicts.as_slice())
    }

    pub fn slowest(&self) -> &[SyncRequestTime] {
        self.details
            .as_ref()
            .map_or(&[], |d| d.stats.slowest.as_slice())
    }

    pub fn take_events(&mut self) -> Vec<SyncRunEvent> {
        std::mem::take(&mut self.events)
    }
}

/// One row of [`IoLists::folder_items`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderPickerItem {
    pub title: String,
    pub subtitle: String,
    pub icon: String,
    pub path: String,
}

/// Small list helpers shared by the IO screens (`IoLists`).
#[derive(Debug, Default, Clone, Copy)]
pub struct IoLists;

impl IoLists {
    /// Count rows where `row[key] == value`.
    pub fn count_where(rows: &[BTreeMap<String, String>], key: &str, value: &str) -> usize {
        rows.iter()
            .filter(|row| row.get(key).map_or("", String::as_str) == value)
            .count()
    }

    /// Extract one string field from each row (`""` when absent).
    pub fn column(rows: &[BTreeMap<String, String>], key: &str) -> Vec<String> {
        rows.iter()
            .map(|row| row.get(key).cloned().unwrap_or_default())
            .collect()
    }

    /// Rank folders matching `query` for the export folder picker (`limit == 0`: unlimited).
    pub fn folder_items(query: &str, folders: &[String], limit: usize) -> Vec<FolderPickerItem> {
        let ranked = fuzzy_rank_list(query, folders, limit, &[]);
        let mut out = Vec::with_capacity(ranked.len());
        for r in ranked {
            let Some(path) = folders.get(r.index) else {
                continue;
            };
            let (title, subtitle) = match path.rfind('/') {
                Some(slash) => (path[slash + 1..].to_owned(), path[..slash].to_owned()),
                None => (path.clone(), String::new()),
            };
            out.push(FolderPickerItem {
                title,
                subtitle,
                icon: "folder".to_owned(),
                path: path.clone(),
            });
        }
        out
    }
}
