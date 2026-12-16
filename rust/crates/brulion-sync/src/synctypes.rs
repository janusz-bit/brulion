//! Value types of the sync module (`synctypes.h`): remote entries, per-path sync state, run
//! reports and progress.

use std::collections::BTreeMap;

use brulion_qt::IsoDateTime;
use brulion_qtjson::{Object, Value};
use brulion_vault::types::VaultPath;

use crate::errors::{SyncError, WebDavError, sync_error_code_name, web_dav_error_code_name};

/// A file or folder on the WebDAV server, relative to the client's base URL.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RemoteEntry {
    /// NFC, no leading or trailing slash.
    pub path: VaultPath,
    pub is_dir: bool,
    /// Normalised ETag; empty when the server sent none.
    pub etag: String,
    /// ms since epoch; 0 when unknown.
    pub mtime: i64,
    /// Bytes; 0 for folders or when unknown.
    pub size: i64,
    /// oc:fileid (Nextcloud, ownCloud, OCIS): the file's identity, kept when it is renamed,
    /// moved or overwritten; "" when the server does not send it.
    pub file_id: String,
}

/// Version string of a remote file: its ETag, or for servers without ETags "m<mtime>-s<size>".
/// Stored as [`SyncFileState::remote_etag`].
pub fn remote_version(entry: &RemoteEntry) -> String {
    if !entry.etag.is_empty() {
        return entry.etag.clone();
    }
    format!("m{}-s{}", entry.mtime, entry.size)
}

/// What both sides looked like after the last successful sync of one path. Persisted in the
/// LocalStore under "sync/state/<path>".
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SyncFileState {
    /// Content hash of the local file (text: of its decoded text).
    pub local_hash: String,
    /// Remote version ([`remote_version`]); "" = unknown.
    pub remote_etag: String,
    /// Local size in bytes.
    pub size: i64,
    /// Local mtime in ms (the quick change check, see `checked_at`).
    pub mtime: Option<i64>,
    /// When the path was synced, ms since epoch.
    pub synced_at: i64,
    /// [`RemoteEntry::file_id`] of the server's file when the state was saved ("" = unknown).
    pub remote_id: String,
    /// When the local file was last read and its content found to be `local_hash`, ms since
    /// epoch (0 = unknown: a state of an older version).
    pub checked_at: i64,
}

impl SyncFileState {
    /// A file written again within the storage's timestamp granularity (2 s on FAT) keeps its
    /// mtime: only a file checked at least this long after its mtime is trusted by its size and
    /// mtime.
    pub const SETTLED_AFTER_MS: i64 = 3000;

    /// The local file was read long enough after it was last written.
    pub fn settled(&self) -> bool {
        self.mtime
            .is_some_and(|m| self.checked_at > 0 && m <= self.checked_at - Self::SETTLED_AFTER_MS)
    }

    pub fn to_json(&self) -> Object {
        let mut json = Object::new();
        json.insert("localHash", Value::String(self.local_hash.as_str().into()));
        json.insert(
            "remoteEtag",
            Value::String(self.remote_etag.as_str().into()),
        );
        json.insert("size", Value::Integer(self.size));
        json.insert("syncedAt", Value::Integer(self.synced_at));
        if let Some(mtime) = self.mtime {
            json.insert("mtime", Value::Integer(mtime));
        }
        if self.checked_at != 0 {
            json.insert("checkedAt", Value::Integer(self.checked_at));
        }
        if !self.remote_id.is_empty() {
            json.insert("remoteId", Value::String(self.remote_id.as_str().into()));
        }
        json
    }

    /// `None` when `json` lacks localHash / remoteEtag / size.
    pub fn from_json(json: &Object) -> Option<SyncFileState> {
        let hash = json.value("localHash");
        let etag = json.value("remoteEtag");
        let size = json.value("size");
        if !hash.is_string() || !etag.is_string() || !size.is_double() {
            return None;
        }
        let mtime = json.value("mtime");
        Some(SyncFileState {
            local_hash: hash.to_qstring(),
            remote_etag: etag.to_qstring(),
            size: size.to_integer(),
            mtime: mtime.is_double().then(|| mtime.to_integer()),
            synced_at: json.value("syncedAt").to_integer(),
            // Optional (states up to 0.21 have none).
            checked_at: json.value("checkedAt").to_integer(),
            // Optional (states of 0.4.x have none).
            remote_id: json.value("remoteId").to_qstring(),
        })
    }
}

/// What the engine did with one path (a file, or a folder for the folder actions).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum SyncAction {
    #[default]
    Upload,
    Download,
    Merge,
    Conflict,
    DeleteLocal,
    DeleteRemote,
    /// A folder of the server (empty there) created in the vault.
    CreateFolderLocal,
    /// A folder of the vault (empty here) created on the server (MKCOL).
    CreateFolderRemote,
    /// A folder deleted on the server and empty here: removed here.
    DeleteFolderLocal,
    /// A folder deleted here and empty on the server: deleted there.
    DeleteFolderRemote,
    /// A folder renamed or moved here, moved on the server (WebDAV MOVE).
    MoveRemote,
    /// A folder renamed or moved on the server, renamed here too.
    MoveLocal,
    /// A file renamed or moved here, moved on the server (WebDAV MOVE).
    MoveFileRemote,
    /// A file renamed or moved on the server, renamed here too.
    MoveFileLocal,
}

/// "upload", "download", "merge", "conflict", "delete-local", "delete-remote",
/// "folder-create-local", "folder-create-remote", "folder-delete-local", "folder-delete-remote",
/// "move-remote", "move-local", "file-move-remote", "file-move-local".
pub fn sync_action_name(action: SyncAction) -> &'static str {
    match action {
        SyncAction::Upload => "upload",
        SyncAction::Download => "download",
        SyncAction::Merge => "merge",
        SyncAction::Conflict => "conflict",
        SyncAction::DeleteLocal => "delete-local",
        SyncAction::DeleteRemote => "delete-remote",
        SyncAction::CreateFolderLocal => "folder-create-local",
        SyncAction::CreateFolderRemote => "folder-create-remote",
        SyncAction::DeleteFolderLocal => "folder-delete-local",
        SyncAction::DeleteFolderRemote => "folder-delete-remote",
        SyncAction::MoveRemote => "move-remote",
        SyncAction::MoveLocal => "move-local",
        SyncAction::MoveFileRemote => "file-move-remote",
        SyncAction::MoveFileLocal => "file-move-local",
    }
}

/// The folder actions (CreateFolderLocal … MoveLocal).
pub fn is_folder_action(action: SyncAction) -> bool {
    matches!(
        action,
        SyncAction::CreateFolderLocal
            | SyncAction::CreateFolderRemote
            | SyncAction::DeleteFolderLocal
            | SyncAction::DeleteFolderRemote
            | SyncAction::MoveRemote
            | SyncAction::MoveLocal
    )
}

/// One change a run made.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SyncChange {
    /// The moves: the new path.
    pub path: VaultPath,
    pub action: SyncAction,
}

/// A folder (or file) renamed or moved on one side and on the other too.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SyncFolderMove {
    pub from: VaultPath,
    pub to: VaultPath,
}

/// Why a run started.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum SyncTrigger {
    #[default]
    Unknown,
    /// The first run after the scheduler started (app start, settings saved).
    Start,
    /// The periodic interval.
    Timer,
    /// A retry after a failed run (back-off).
    Retry,
    /// "Sync now".
    Manual,
    /// After edits (debounced), or a change during the previous run.
    LocalChange,
    /// The network came back.
    NetworkBack,
    /// The app came back to the foreground.
    Foreground,
    /// The app went to the background with pending edits.
    Background,
    /// The user confirmed held-back deletions.
    Confirmation,
}

const TRIGGERS: [SyncTrigger; 10] = [
    SyncTrigger::Unknown,
    SyncTrigger::Start,
    SyncTrigger::Timer,
    SyncTrigger::Retry,
    SyncTrigger::Manual,
    SyncTrigger::LocalChange,
    SyncTrigger::NetworkBack,
    SyncTrigger::Foreground,
    SyncTrigger::Background,
    SyncTrigger::Confirmation,
];

/// "unknown" "start" "timer" "retry" "manual" "edit" "network" "foreground" "background" "confirm".
pub fn sync_trigger_name(trigger: SyncTrigger) -> &'static str {
    match trigger {
        SyncTrigger::Unknown => "unknown",
        SyncTrigger::Start => "start",
        SyncTrigger::Timer => "timer",
        SyncTrigger::Retry => "retry",
        SyncTrigger::Manual => "manual",
        SyncTrigger::LocalChange => "edit",
        SyncTrigger::NetworkBack => "network",
        SyncTrigger::Foreground => "foreground",
        SyncTrigger::Background => "background",
        SyncTrigger::Confirmation => "confirm",
    }
}

pub fn sync_trigger_from_name(name: &str) -> Option<SyncTrigger> {
    TRIGGERS.into_iter().find(|&t| sync_trigger_name(t) == name)
}

/// Steps of one run, in order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum SyncPhase {
    #[default]
    Connect,
    ListRemote,
    ListLocal,
    Compare,
    Transfer,
    SaveState,
}

const PHASES: [SyncPhase; 6] = [
    SyncPhase::Connect,
    SyncPhase::ListRemote,
    SyncPhase::ListLocal,
    SyncPhase::Compare,
    SyncPhase::Transfer,
    SyncPhase::SaveState,
];

/// "connect" "list-remote" "list-local" "compare" "transfer" "save-state".
pub fn sync_phase_name(phase: SyncPhase) -> &'static str {
    match phase {
        SyncPhase::Connect => "connect",
        SyncPhase::ListRemote => "list-remote",
        SyncPhase::ListLocal => "list-local",
        SyncPhase::Compare => "compare",
        SyncPhase::Transfer => "transfer",
        SyncPhase::SaveState => "save-state",
    }
}

pub fn sync_phase_from_name(name: &str) -> Option<SyncPhase> {
    PHASES.into_iter().find(|&p| sync_phase_name(p) == name)
}

/// How long one phase of a run took.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SyncPhaseTime {
    pub phase: SyncPhase,
    /// Since the run started (monotonic).
    pub start_ms: i64,
    pub duration_ms: i64,
    pub items: i32,
    pub bytes: i64,
}

/// One HTTP request of a run (the slowest are kept).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SyncRequestTime {
    pub method: String,
    /// Relative to the WebDAV base ("" = the base folder).
    pub path: VaultPath,
    /// 0: no HTTP answer.
    pub status: i32,
    pub ms: i64,
    /// Sent + received payload.
    pub bytes: i64,
}

/// Counters of one run.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SyncStats {
    pub requests: i32,
    /// No answer or an unexpected status (>= 400 except 404/412).
    pub failed_requests: i32,
    pub timeouts: i32,
    /// 412: re-fetched and merged again.
    pub precondition_retries: i32,
    pub requests_by_method: BTreeMap<String, i32>,
    /// Sum of request durations.
    pub request_ms: i64,
    pub bytes_sent: i64,
    pub bytes_received: i64,
    /// PROPFIND answers.
    pub listing_bytes: i64,
    pub remote_folders: i32,
    pub remote_files: i32,
    pub local_files: i32,
    /// Sync states loaded.
    pub tracked_files: i32,
    pub paths_checked: i32,
    /// Longest time without any answer while requests were open.
    pub longest_stall_ms: i64,
    /// "h2" / "http/1.1" of the last answer ("" unknown).
    pub protocol: String,
    /// The 5 slowest requests, slowest first.
    pub slowest: Vec<SyncRequestTime>,
}

/// A file that could not be synced in this run (the rest of the run went on; retried next time).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SyncFileError {
    pub path: VaultPath,
    /// Technical (English), redacted.
    pub message: String,
    /// [`web_dav_error_code_name`] of the failed request or a local code: "read-failed",
    /// "write-failed", "case-clash", "unseen-local-file", "remote-busy", "conflict-copy-failed".
    pub code: String,
    /// HTTP status when there was one.
    pub status: i32,
}

/// Summary of one run.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SyncReport {
    pub uploaded: i32,
    pub downloaded: i32,
    pub deleted_local: i32,
    pub deleted_remote: i32,
    pub merged: i32,
    pub folders_created: i32,
    pub folders_deleted: i32,
    pub folders_moved: i32,
    pub folder_moves: Vec<SyncFolderMove>,
    pub folders_moved_here: i32,
    pub local_folder_moves: Vec<SyncFolderMove>,
    pub files_moved: i32,
    pub file_moves: Vec<SyncFolderMove>,
    pub files_moved_here: i32,
    pub local_file_moves: Vec<SyncFolderMove>,
    /// Real conflicts: local kept, remote saved as a copy.
    pub conflicts: Vec<VaultPath>,
    /// Conflict copies created in this run.
    pub conflict_copies: Vec<VaultPath>,
    pub errors: Vec<SyncFileError>,
    /// Skipped on purpose (larger than the size limit).
    pub skipped: Vec<VaultPath>,
    /// Every change made (files and folders), in completion order.
    pub changes: Vec<SyncChange>,
    /// Local wall-clock time (`QDateTime::currentDateTime()`); `None`: not set.
    pub started: Option<IsoDateTime>,
    pub finished: Option<IsoDateTime>,
    pub cancelled: bool,
    pub remote_error: WebDavError,
    pub sync_error: SyncError,
    /// The mass-deletion guard held back every deletion of this run.
    pub needs_confirmation: bool,
    /// The deletions held back (DeleteLocal / DeleteRemote), sorted by path.
    pub pending_deletions: Vec<SyncChange>,
    /// A run confirming `SyncRunOptions::expected_deletions` found other deletions to make: it
    /// held all of them back (in `pending_deletions`) and deleted nothing.
    pub deletions_changed: bool,
    pub run_number: i32,
    pub trigger: SyncTrigger,
    pub phases: Vec<SyncPhaseTime>,
    pub stats: SyncStats,
    pub duration_ms: i64,
}

impl SyncReport {
    /// The run did not complete: stopped by `remote_error` / `sync_error`.
    pub fn failed(&self) -> bool {
        self.remote_error.is_error() || self.sync_error.is_error()
    }

    /// Message of `remote_error` or `sync_error` ("" when the run did not fail).
    pub fn failure_message(&self) -> &str {
        if self.remote_error.is_error() {
            &self.remote_error.message
        } else if self.sync_error.is_error() {
            &self.sync_error.message
        } else {
            ""
        }
    }

    /// The error code's name of `remote_error` or `sync_error` ("" when the run did not fail).
    pub fn failure_code(&self) -> &'static str {
        if self.remote_error.is_error() {
            web_dav_error_code_name(self.remote_error.code)
        } else if self.sync_error.is_error() {
            sync_error_code_name(self.sync_error.code)
        } else {
            ""
        }
    }

    /// Number of changes made.
    pub fn change_count(&self) -> usize {
        self.changes.len()
    }
}

/// The phase of a running sync.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ProgressPhase {
    #[default]
    Connecting,
    Listing,
    ListingLocal,
    Comparing,
    Syncing,
    Saving,
    Done,
}

/// Progress of a running sync.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SyncProgress {
    pub phase: ProgressPhase,
    pub done: i32,
    pub total: i32,
    pub path: VaultPath,
    pub active: Vec<VaultPath>,
    pub remote_entries: i32,
    pub bytes_done: i64,
    pub changes: i32,
    pub errors: i32,
    pub elapsed_ms: i64,
}

/// Called with every progress update of a run.
pub type ProgressCallback = std::rc::Rc<dyn Fn(&SyncProgress)>;

/// Options of one sync run.
#[derive(Clone, Default)]
pub struct SyncRunOptions {
    /// Allow a run in which one side is empty although files were synced before.
    pub allow_empty_side: bool,
    /// Apply deletions even when they trip the mass-deletion guard. `allow_empty_side` implies it.
    pub confirm_deletions: bool,
    /// With `confirm_deletions`: the deletions (DeleteLocal / DeleteRemote) the user approved.
    /// The run first collects the deletions it would make without making any; it applies them
    /// only when they are exactly these, otherwise it holds all of them back and sets
    /// `SyncReport::deletions_changed`. `None`: no check.
    pub expected_deletions: Option<Vec<SyncChange>>,
    /// Forget the sync bookkeeping before this run: the first sync's rules.
    pub start_over: bool,
    /// Called with every progress update (in addition to the engine's listeners).
    pub on_progress: Option<ProgressCallback>,
    pub trigger: SyncTrigger,
}

impl std::fmt::Debug for SyncRunOptions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SyncRunOptions")
            .field("allow_empty_side", &self.allow_empty_side)
            .field("confirm_deletions", &self.confirm_deletions)
            .field("expected_deletions", &self.expected_deletions)
            .field("start_over", &self.start_over)
            .field("on_progress", &self.on_progress.is_some())
            .field("trigger", &self.trigger)
            .finish()
    }
}

/// What a running sync is waiting for (stall detection).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SyncActivity {
    pub running: bool,
    pub run_number: i32,
    pub idle_ms: i64,
    pub requests_in_flight: i32,
    /// "PROPFIND Dziennik/", "GET Projekty/Plan.md" (≤ 4, oldest first).
    pub waiting_for: Vec<String>,
}
