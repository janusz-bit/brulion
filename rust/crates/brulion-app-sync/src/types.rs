//! Plain data views and event enums replacing the C++ controllers' `QVariantMap` / `QVariantList`
//! properties and Qt signals (`workspacesync.h`, `devicefolderfirstsync.h`, `workspacegithub.h`).

// -------------------------------------------------------------------------------------------------
// WorkspaceSync views & events

/// `{ state, text, lastSync }` for `AppController.syncStatus`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AppStatus {
    pub state: String,
    pub text: String,
    pub last_sync: String,
}

/// One per-file error inside [`SyncReportView`] and [`RunDetailsView`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SyncFileErrorView {
    pub path: String,
    pub title: String,
    pub code: String,
    pub text: String,
    pub message: String,
}

/// Summary of the last sync run (`WorkspaceSync::lastReport`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SyncReportView {
    pub uploaded: i32,
    pub downloaded: i32,
    pub merged: i32,
    pub deleted_local: i32,
    pub deleted_remote: i32,
    pub folders_created: i32,
    pub folders_deleted: i32,
    pub folders_moved: i32,
    pub folders_moved_here: i32,
    pub files_moved: i32,
    pub files_moved_here: i32,
    pub conflicts: i32,
    pub conflict_paths: Vec<String>,
    pub errors: Vec<SyncFileErrorView>,
    pub skipped: i32,
    pub changes: i32,
    pub started: String,
    pub finished: String,
    pub cancelled: bool,
    pub failed: bool,
    pub failure: String,
}

/// One deletion held back by the mass-deletion guard (`WorkspaceSync::pendingDeletions`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PendingDeletionView {
    pub path: String,
    /// `"delete-local"` or `"delete-remote"`.
    pub action: String,
}

/// Syncthing status shown in the UI (`WorkspaceSync::syncthing`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SyncthingStatusView {
    pub enabled: bool,
    /// True when the vault has a `.stfolder` marker.
    pub folder: bool,
    pub state: String,
    pub completion: f64,
    pub need_bytes: i64,
    pub global_bytes: i64,
    /// `-1` when unknown.
    pub connected: i32,
    pub errors: i32,
    pub folder_id: String,
    pub folder_label: String,
    pub error: String,
    pub text: String,
}

/// One conflict copy in the vault (`WorkspaceSync::conflicts`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ConflictView {
    pub original: String,
    pub copy: String,
    pub title: String,
    /// `"YYYY-MM-DDTHH:mm:ss"`.
    pub time: String,
    pub when: String,
    pub device: String,
    /// `"syncthing"` or `"brulion"`.
    pub source: String,
    pub text: bool,
    pub canvas: bool,
    pub drawing: bool,
}

/// Texts and metadata of a conflict for the merge view (`WorkspaceSync::conflictDetails`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ConflictDetailsView {
    pub conflict: ConflictView,
    pub ours: String,
    pub original_exists: bool,
    pub theirs: String,
}

/// Throttled live state of a running sync (`WorkspaceSync::live`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LiveSyncView {
    pub running: bool,
    pub number: i32,
    pub trigger: String,
    pub trigger_text: String,
    pub phase: String,
    pub phase_text: String,
    pub detail_text: String,
    pub done: i32,
    pub total: i32,
    /// `0.0..=1.0`, or `-1.0` when unknown.
    pub progress: f64,
    pub active: Vec<String>,
    pub active_text: String,
    pub elapsed_ms: i64,
    pub elapsed_text: String,
    pub bytes_text: String,
    pub changes: i32,
    pub errors: i32,
    pub stalled: bool,
    pub stall_text: String,
    pub waiting_for: Vec<String>,
    pub abandoning: bool,
}

/// One row of [`crate::WorkspaceSync::history`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct HistoryRowView {
    pub number: i32,
    pub started: String,
    pub started_text: String,
    pub finished: String,
    pub duration_ms: i64,
    pub duration_text: String,
    pub trigger: String,
    pub trigger_text: String,
    pub outcome: String,
    pub outcome_text: String,
    /// `"success"` | `"warning"` | `"danger"` | `"info"`.
    pub tone: String,
    pub summary: String,
    pub error_code: String,
    pub error_text: String,
    pub needs_user: bool,
    pub repeats: i32,
    pub quiet: bool,
}

/// One phase inside [`RunDetailsView`].
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RunPhaseView {
    pub id: String,
    pub text: String,
    pub duration_ms: i64,
    pub duration_text: String,
    pub share: f64,
    pub items: i32,
    pub detail_text: String,
}

/// One slow request inside [`RunStatsView`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SlowRequestView {
    pub method: String,
    pub path: String,
    pub title: String,
    pub status: i32,
    pub ms_text: String,
}

/// Request statistics inside [`RunDetailsView`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RunStatsView {
    pub requests: i32,
    pub requests_text: String,
    pub average_text: String,
    pub bytes_text: String,
    pub protocol: String,
    pub timeouts: i32,
    pub failed_requests: i32,
    pub stall_text: String,
    pub slowest: Vec<SlowRequestView>,
}

/// One conflict path inside [`RunDetailsView`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RunConflictView {
    pub path: String,
    pub title: String,
}

/// All item/folder counts inside [`RunDetailsView`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RunCountsView {
    pub uploaded: i32,
    pub downloaded: i32,
    pub merged: i32,
    pub deleted_local: i32,
    pub deleted_remote: i32,
    pub folders_created: i32,
    pub folders_deleted: i32,
    pub folders_moved: i32,
    pub folders_moved_here: i32,
    pub files_moved: i32,
    pub files_moved_here: i32,
    pub conflicts: i32,
    pub file_errors: i32,
    pub skipped: i32,
}

/// Full details of one run (`WorkspaceSync::runDetails`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RunDetailsView {
    pub row: HistoryRowView,
    pub phases: Vec<RunPhaseView>,
    pub stats: RunStatsView,
    pub errors: Vec<SyncFileErrorView>,
    pub more_errors: i32,
    pub conflicts: Vec<RunConflictView>,
    pub error_message: String,
    pub counts: RunCountsView,
    pub from_ms: i64,
    pub to_ms: i64,
}

/// Events emitted by [`crate::WorkspaceSync`] (taken via [`crate::WorkspaceSync::take_events`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SyncEvent {
    ConfigurationChanged,
    StatusChanged,
    SyncthingChanged,
    ConflictsChanged,
    TestingChanged,
    ConnectionTested {
        ok: bool,
        message: String,
    },
    ConflictsFound {
        count: i32,
    },
    FoldersChanged {
        paths: Vec<String>,
    },
    FolderMovedHere {
        from: String,
        to: String,
    },
    ErrorOccurred {
        message: String,
    },
    FolderSharingFound {
        message: String,
    },
    LiveChanged,
    HistoryChanged,
    EncryptionBusyChanged,
    EncryptionKeyMade {
        folder: String,
        notebook_key: Vec<u8>,
        recovery_key: String,
    },
    EncryptionReady {
        recovery_key: String,
    },
    EncryptionPasswordChanged,
    EncryptionFailed {
        message: String,
    },
}

// -------------------------------------------------------------------------------------------------
// DeviceFolderFirstSync events

/// Events emitted by [`crate::DeviceFolderFirstSync`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FirstSyncEvent {
    Progress {
        done: i32,
        total: i32,
    },
    Finished {
        ok: bool,
        downloaded: i32,
        code: String,
        message: String,
    },
}

// -------------------------------------------------------------------------------------------------
// WorkspaceGitHub views & events

/// `{ state, text, icon }` for the status footer (`WorkspaceGitHub::appStatus`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GitHubAppStatus {
    pub state: String,
    pub text: String,
    pub icon: String,
}

/// One local change row (`WorkspaceGitHub::changes`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GitHubChangeView {
    pub path: String,
    pub title: String,
    /// `"added"` | `"modified"` | `"deleted"`.
    pub kind: String,
    pub kind_text: String,
    pub proposed: bool,
}

/// Open/closed/merged proposal view (`WorkspaceGitHub::proposal`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GitHubProposalView {
    pub number: i32,
    pub url: String,
    pub title: String,
    pub state: String,
    pub state_text: String,
    pub open: bool,
    pub files: i32,
}

/// One skipped or failed file inside [`GitHubReportView`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GitHubProblemView {
    pub path: String,
    pub title: String,
    pub code: String,
    pub text: String,
    pub message: String,
}

/// Summary of the last pull/commit/propose operation (`WorkspaceGitHub::lastReport`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GitHubReportView {
    /// `"pull"` | `"commit"` | `"propose"`.
    pub operation: String,
    pub text: String,
    pub downloaded: i32,
    pub deleted_local: i32,
    pub renamed: i32,
    pub merged: i32,
    pub kept: i32,
    pub conflicts: i32,
    pub skipped: Vec<GitHubProblemView>,
    pub errors: Vec<GitHubProblemView>,
    pub folder_missing: bool,
    pub empty_repository: bool,
    pub committed: i32,
    pub commit: String,
    pub commit_url: String,
}

/// Parsed repository address for forms (`WorkspaceGitHub::parseAddress`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ParsedAddressView {
    pub valid: bool,
    pub owner: String,
    pub name: String,
    pub full_name: String,
    pub branch: String,
    pub folder: String,
    pub file: bool,
    pub server: String,
    pub host_name: String,
    pub error: String,
}

/// Account info for the server of a typed address (`WorkspaceGitHub::accountFor`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AccountInfoView {
    pub host_name: String,
    pub signed_in: bool,
    pub login: String,
    pub token_url: String,
}

/// Events emitted by [`crate::WorkspaceGitHub`] (taken via [`crate::WorkspaceGitHub::take_events`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GitHubEvent {
    AutoCommitChanged,
    LinkChanged,
    AccountChanged,
    CheckingChanged,
    StatusChanged,
    ChangesChanged,
    LinkFinished {
        ok: bool,
        message: String,
    },
    TokenChecked {
        ok: bool,
        message: String,
    },
    NotebookPrepared {
        path: String,
    },
    PrepareFailed {
        message: String,
    },
    OperationFinished {
        operation: String,
        ok: bool,
        message: String,
        tone: String,
    },
}
