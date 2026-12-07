//! Automatic and manual backups of the open notebook (`src/app/shell/workspacebackups.h/.cpp`),
//! over [`brulion_backup`]:
//!
//! - Settings and state in the notebook's `LocalStore` (`backup/*` keys, never in the vault).
//! - Schedule checks (soon after the notebook is ready, hourly while open, and on app resume).
//! - Backup listing, "create now", pruning after a complete new backup, and restoring (a plan
//!   shown as counts, open editors saved and sync held, a safety backup first, then the plan
//!   applied, one sync after it).
//! - Interrupted-restore persistence (`backup/restoring`) across close/kill.
//! - Browser deferred-storage protocol (`set_defer_until_stored`, `storage_flushed`,
//!   `storage_refused`, `set_storage_unavailable`).
//!
//! UI-free and thread-free (R7): background file operations, `BackupWriter`, and `RestoreChecker`
//! are handed to the host as [`BackupWorkJob`]s (`take_jobs()`); the host runs them on a worker
//! pool (`job.run()` / `job.run_with_platform(platform)`) or in slices (`job.step(budget_ms)`),
//! and returns [`BackupWorkResult`] via [`WorkspaceBackups::finish_job`]. `RestoreApplier` runs
//! on the vault's thread via [`WorkspaceBackups::step_restore`]. Synchronous hosts and tests can
//! drive all pending work to completion with [`WorkspaceBackups::drive_all_sync`].

use std::collections::HashSet;
use std::path::Path;

use brulion_backup::{
    ArchiveProblem, BROWSER_DEFAULT_KEEP, BackupFile, BackupWriter, Canceller, DEFAULT_KEEP,
    Decision, Interval, MAX_KEEP, MIN_KEEP, OnRead, ProgressHandle, Pruned, RestoreApplier,
    RestoreCheck, RestoreCheckOptions, RestoreChecker, RestorePlan, RestoreResult, ScheduleState,
    Settings, Sources, Task, WriteError, WriteOptions, WriteResult, backup_file_time,
    check_folder_writable, collect_sources, decide, fingerprint, free_backup_path, is_due,
    is_inside_folder, list_backups, notebook_files, notebook_folders, prune_backups,
    remove_stale_partials, run_to_end,
};
use brulion_dates::{DateSpec, format_human, ui_locale_or};
use brulion_qtjson::{Object, Value};
use brulion_qurl::{Url, clean_path, from_percent_encoding};
use brulion_tr::tr;
use brulion_util::strings::random_text;
use brulion_vault::Vault;
use jiff::civil::{Date, DateTime, Time};
use jiff::tz::TimeZone;

/// LocalStore keys (device-local, never inside the vault).
pub const KEY_ENABLED: &str = "backup/enabled";
pub const KEY_INTERVAL: &str = "backup/interval";
pub const KEY_KEEP: &str = "backup/keep";
pub const KEY_FOLDER: &str = "backup/folder";
pub const KEY_LAST: &str = "backup/last";
pub const KEY_STATUS: &str = "backup/status";
pub const KEY_RESTORING: &str = "backup/restoring";

pub const DEFAULT_FIRST_CHECK_MS: i32 = 30 * 1000;
pub const DEFAULT_PERIOD_MS: i32 = 60 * 60 * 1000;
pub const STORED_TIMEOUT_MS: i32 = 60 * 1000;
pub const PROGRESS_MS: i32 = 200;
/// Room left on the notebook's storage after a restore (bytes it would write are added).
pub const RESTORE_MARGIN_BYTES: i64 = 16 << 20;

/// Platform hooks for OS/browser operations that live outside the core crate.
pub trait BackupPlatform {
    /// Available bytes on the filesystem containing `path`, or `None` when unknown.
    fn available_bytes(&self, _path: &str) -> Option<i64> {
        None
    }

    /// Temporary directory for staged restore copies.
    fn temp_dir(&self) -> String {
        std::env::temp_dir().to_string_lossy().replace('\\', "/")
    }

    /// Resolve an Android `content://` document URI to a local filesystem path when backed by
    /// local storage (`platform::localPathOfDocument` in C++).
    fn resolve_document_uri(&self, _uri: &str, _notebook_root: &str) -> Option<String> {
        None
    }

    /// Copy an Android `content://` document URI to `dest_path`. Returns `true` on success.
    fn copy_document_uri(&self, _uri: &str, _dest_path: &str) -> bool {
        false
    }

    /// Whether this host runs on Android (`Q_OS_ANDROID`).
    fn is_android(&self) -> bool {
        false
    }

    /// Export or share a backup file on browser or Android.
    ///
    /// Return `Ok(())` on success, `Err(msg)` with a user-facing message (or empty string if
    /// export is unsupported on this platform).
    fn export_backup_file(
        &self,
        _path: &str,
        _file_name: &str,
        _title: &str,
    ) -> Result<(), String> {
        Err(String::new())
    }

    /// Open `path` in the desktop file manager.
    fn open_folder(&self, _path: &str) {}

    /// Format `path` with platform-native separators (`QDir::toNativeSeparators`).
    fn native_separators(&self, path: &str) -> String {
        if std::path::MAIN_SEPARATOR == '\\' {
            path.replace('/', "\\")
        } else {
            path.to_owned()
        }
    }
}

/// Default desktop platform implementation using `std::env::temp_dir()`.
#[derive(Debug, Default, Clone, Copy)]
pub struct DefaultBackupPlatform;

impl BackupPlatform for DefaultBackupPlatform {}

/// Attachment parameters supplied when a notebook is opened.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BackupAttachment {
    pub notebook_name: String,
    /// This notebook's default backup folder on the device (`""`: no backups).
    pub default_folder: String,
    /// Browser: temporary work folder outside storage mounts.
    pub work_folder: String,
    /// Maximum archive size in bytes (`0`: unlimited).
    pub max_bytes: i64,
}

/// One choice in the "keep" control.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeepChoice {
    pub value: i32,
    pub text: String,
}

/// One listed backup row (`backups()`), newest first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupRow {
    pub name: String,
    pub time: String,
    pub when: String,
    pub size: i64,
    pub size_text: String,
    pub foreign: bool,
    pub complete: bool,
}

/// Where a restore plan came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RestoreSource {
    List,
    File,
}

impl RestoreSource {
    pub fn as_str(self) -> &'static str {
        match self {
            RestoreSource::List => "list",
            RestoreSource::File => "file",
        }
    }
}

/// Summary emitted in [`BackupEvent::RestorePlanReady`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestorePlanSummary {
    pub name: String,
    pub source: RestoreSource,
    pub file_name: String,
    pub when: String,
    pub changed: i32,
    pub recreated: i32,
    pub trashed: i32,
    pub identical: i32,
    pub too_large: i32,
    pub has_changes: bool,
    pub incomplete: bool,
    pub foreign: bool,
    pub files: i32,
    pub size_text: String,
}

/// Current operation phase (`phase()`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BackupPhase {
    #[default]
    None,
    Backup,
    Check,
    WaitForSync,
    Safety,
    Restore,
}

impl BackupPhase {
    pub fn as_str(self) -> &'static str {
        match self {
            BackupPhase::None => "",
            BackupPhase::Backup => "backup",
            BackupPhase::Check => "check",
            BackupPhase::WaitForSync => "sync",
            BackupPhase::Safety => "safety",
            BackupPhase::Restore => "restore",
        }
    }
}

/// Current overall status (`status()`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackupStatus {
    None,
    Ok,
    Warning,
    Failed,
}

impl BackupStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            BackupStatus::None => "none",
            BackupStatus::Ok => "ok",
            BackupStatus::Warning => "warning",
            BackupStatus::Failed => "failed",
        }
    }
}

/// Failure code persisted in `backup/status` (matches C++ `WorkspaceBackups::Failure` integers).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(i32)]
pub enum BackupFailure {
    None = 0,
    FolderMissing = 1,
    FolderUnwritable = 2,
    WriteFailed = 3,
    TooLarge = 4,
    StorageRefused = 5,
    NothingArchived = 6,
    NotebookUnavailable = 7,
    InsideNotebook = 8,
}

impl BackupFailure {
    fn from_int(v: i32) -> Self {
        match v {
            1 => BackupFailure::FolderMissing,
            2 => BackupFailure::FolderUnwritable,
            3 => BackupFailure::WriteFailed,
            4 => BackupFailure::TooLarge,
            5 => BackupFailure::StorageRefused,
            6 => BackupFailure::NothingArchived,
            7 => BackupFailure::NotebookUnavailable,
            8 => BackupFailure::InsideNotebook,
            _ => BackupFailure::None,
        }
    }
}

/// Toast severity kind for [`BackupEvent::MessageRequested`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackupMessageKind {
    Info,
    Success,
    Warning,
    Error,
}

impl BackupMessageKind {
    pub fn as_str(self) -> &'static str {
        match self {
            BackupMessageKind::Info => "info",
            BackupMessageKind::Success => "success",
            BackupMessageKind::Warning => "warning",
            BackupMessageKind::Error => "error",
        }
    }
}

/// Timer state for the host's event loop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BackupTimerState {
    pub first_check_active: bool,
    pub first_check_ms: i32,
    pub periodic_check_active: bool,
    pub periodic_check_ms: i32,
    pub progress_active: bool,
    pub progress_ms: i32,
    pub stored_timeout_active: bool,
    pub stored_timeout_ms: i32,
}

/// Events emitted by [`WorkspaceBackups`] (the C++ Qt signals + sync/timer commands).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BackupEvent {
    StateChanged,
    ProgressChanged,
    BackupsChanged,
    RestorePlanReady(RestorePlanSummary),
    MessageRequested {
        text: String,
        kind: BackupMessageKind,
    },
    BackupWritten(String),
    Idle,
    /// Before a restore's safety backup: editors write what they hold.
    SaveOpenEditors,
    /// `path` (a file or a folder) goes to the trash in a restore: an editor drops its edits.
    AboutToRemove(String),
    /// Ask the host's sync layer to hold sync and call [`WorkspaceBackups::on_sync_held`] with
    /// this `generation` once no sync is in flight.
    HoldSync {
        generation: u64,
    },
    /// Release the previously held sync (one sync follows).
    ReleaseSync,
    /// Host timer states changed (first check, periodic check, progress poll, stored timeout).
    TimersChanged(BackupTimerState),
}

/// Background work job produced by [`WorkspaceBackups`] for the host to execute off the UI thread
/// (or in slices in WASM).
#[derive(Debug)]
pub enum BackupWorkJob {
    CheckLastFileExists {
        generation: u64,
        last_path: String,
        settings: Settings,
        last_time: Option<DateTime>,
        last_fingerprint: String,
    },
    WriteBackup {
        generation: u64,
        writer: BackupWriter,
    },
    RemoveStalePartials {
        folder: String,
        notebook_name: String,
        now_ms: i64,
    },
    PruneBackups {
        generation: u64,
        folder: String,
        notebook_name: String,
        keep: i32,
        notebook_id: String,
        protect: HashSet<String>,
        prune_complete: bool,
    },
    ListBackups {
        generation: u64,
        folder: String,
        notebook_name: String,
        notebook_id: String,
    },
    CheckRestore {
        generation: u64,
        checker: RestoreChecker,
    },
    CopyDocument {
        generation: u64,
        uri: String,
        dest_path: String,
    },
    CheckFolderWritable {
        generation: u64,
        path: String,
    },
}

impl BackupWorkJob {
    /// Step a long-running task (`WriteBackup`, `CheckRestore`) by `budget_ms`. Short jobs always
    /// complete in a single call to [`Self::run`] or [`Self::run_with_platform`].
    ///
    /// Returns `true` when finished and ready for [`Self::into_result`].
    pub fn step(&mut self, budget_ms: u32) -> bool {
        match self {
            BackupWorkJob::WriteBackup { writer, .. } => writer.step(budget_ms),
            BackupWorkJob::CheckRestore { checker, .. } => checker.step(budget_ms),
            _ => true,
        }
    }

    /// Run the job to completion using the default platform (no Android document copier).
    pub fn run(self) -> BackupWorkResult {
        self.run_with_platform(&DefaultBackupPlatform)
    }

    /// Run the job to completion, using `platform` for Android `content://` document copying.
    pub fn run_with_platform(self, platform: &dyn BackupPlatform) -> BackupWorkResult {
        match self {
            BackupWorkJob::CheckLastFileExists {
                generation,
                last_path,
                settings,
                last_time,
                last_fingerprint,
            } => {
                let exists = !last_path.is_empty() && Path::new(&last_path).exists();
                BackupWorkResult::LastFileExists {
                    generation,
                    exists,
                    settings,
                    last_time,
                    last_fingerprint,
                }
            }
            BackupWorkJob::WriteBackup {
                generation,
                mut writer,
            } => {
                run_to_end(&mut writer);
                BackupWorkResult::Written {
                    generation,
                    result: writer.into_result(),
                }
            }
            BackupWorkJob::RemoveStalePartials {
                folder,
                notebook_name,
                now_ms,
            } => {
                let removed = remove_stale_partials(&folder, &notebook_name, now_ms);
                BackupWorkResult::RemovedStalePartials { removed }
            }
            BackupWorkJob::PruneBackups {
                generation,
                folder,
                notebook_name,
                keep,
                notebook_id,
                protect,
                prune_complete,
            } => {
                let pruned = prune_backups(
                    &folder,
                    &notebook_name,
                    keep,
                    &notebook_id,
                    &protect,
                    prune_complete,
                );
                BackupWorkResult::Pruned { generation, pruned }
            }
            BackupWorkJob::ListBackups {
                generation,
                folder,
                notebook_name,
                notebook_id,
            } => {
                let files = list_backups(&folder, &notebook_name);
                BackupWorkResult::Listed {
                    generation,
                    notebook_id,
                    files,
                }
            }
            BackupWorkJob::CheckRestore {
                generation,
                mut checker,
            } => {
                run_to_end(&mut checker);
                BackupWorkResult::Checked {
                    generation,
                    check: checker.into_result(),
                }
            }
            BackupWorkJob::CopyDocument {
                generation,
                uri,
                dest_path,
            } => {
                if let Some(parent) = Path::new(&dest_path).parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                let ok = platform.copy_document_uri(&uri, &dest_path);
                if !ok {
                    let _ = std::fs::remove_file(&dest_path);
                }
                BackupWorkResult::CopiedDocument {
                    generation,
                    dest_path,
                    ok,
                }
            }
            BackupWorkJob::CheckFolderWritable { generation, path } => {
                let result = check_folder_writable(&path);
                BackupWorkResult::FolderWritable {
                    generation,
                    path,
                    result,
                }
            }
        }
    }

    /// Consume a job after [`Self::step`] returned `true` (or run short jobs directly).
    pub fn into_result(self, platform: &dyn BackupPlatform) -> BackupWorkResult {
        match self {
            BackupWorkJob::WriteBackup { generation, writer } => BackupWorkResult::Written {
                generation,
                result: writer.into_result(),
            },
            BackupWorkJob::CheckRestore {
                generation,
                checker,
            } => BackupWorkResult::Checked {
                generation,
                check: checker.into_result(),
            },
            other => other.run_with_platform(platform),
        }
    }
}

/// Completed result of a [`BackupWorkJob`], delivered back to [`WorkspaceBackups::finish_job`].
#[derive(Debug, Clone)]
pub enum BackupWorkResult {
    LastFileExists {
        generation: u64,
        exists: bool,
        settings: Settings,
        last_time: Option<DateTime>,
        last_fingerprint: String,
    },
    Written {
        generation: u64,
        result: WriteResult,
    },
    RemovedStalePartials {
        removed: usize,
    },
    Pruned {
        generation: u64,
        pruned: Pruned,
    },
    Listed {
        generation: u64,
        notebook_id: String,
        files: Vec<BackupFile>,
    },
    Checked {
        generation: u64,
        check: RestoreCheck,
    },
    CopiedDocument {
        generation: u64,
        dest_path: String,
        ok: bool,
    },
    FolderWritable {
        generation: u64,
        path: String,
        result: Result<(), String>,
    },
}

/// `QLocale::c().formattedDataSize(bytes, 1, DataSizeTraditionalFormat)`: "3 bytes", "2.0 kB",
/// "1.5 MB" (base 1024, one decimal).
pub fn format_data_size(bytes: i64) -> String {
    let magnitude = bytes.unsigned_abs();
    let power = if magnitude == 0 {
        0
    } else {
        (63 - magnitude.leading_zeros() as usize) / 10
    };
    if power == 0 {
        return format!("{bytes} bytes");
    }
    let units = ["kB", "MB", "GB", "TB", "PB", "EB"];
    let unit = units[(power - 1).min(units.len() - 1)];
    format!("{:.1} {unit}", bytes as f64 / 1024f64.powi(power as i32))
}

fn iso(time: DateTime) -> String {
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
        time.year(),
        time.month(),
        time.day(),
        time.hour(),
        time.minute(),
        time.second()
    )
}

fn from_iso(text: &str) -> Option<DateTime> {
    let bytes = text.as_bytes();
    if bytes.len() != 19
        || bytes[4] != b'-'
        || bytes[7] != b'-'
        || bytes[10] != b'T'
        || bytes[13] != b':'
        || bytes[16] != b':'
    {
        return None;
    }
    let year: i16 = text.get(0..4)?.parse().ok()?;
    if year < 1 {
        return None;
    }
    let month: i8 = text.get(5..7)?.parse().ok()?;
    let day: i8 = text.get(8..10)?.parse().ok()?;
    let hour: i8 = text.get(11..13)?.parse().ok()?;
    let minute: i8 = text.get(14..16)?.parse().ok()?;
    let second: i8 = text.get(17..19)?.parse().ok()?;
    DateTime::new(year, month, day, hour, minute, second, 0).ok()
}

fn when_text(time: DateTime, language: &str, today: Date) -> String {
    let locale = ui_locale_or(language);
    let t = Time::new(time.hour(), time.minute(), 0, 0).ok();
    format_human(&DateSpec::new(time.date(), t), locale, Some(today))
}

fn file_name_of(path: &str) -> String {
    Path::new(path)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn join_path(folder: &str, name: &str) -> String {
    if folder.is_empty() {
        name.to_owned()
    } else if folder.ends_with('/') {
        format!("{folder}{name}")
    } else {
        format!("{folder}/{name}")
    }
}

fn random_hex_id() -> String {
    random_text("0123456789abcdef", 32)
}

fn datetime_to_ms(dt: DateTime) -> i64 {
    TimeZone::system()
        .to_timestamp(dt)
        .or_else(|_| TimeZone::UTC.to_timestamp(dt))
        .map_or(0, |t| t.as_millisecond())
}

fn replace_plural(template: &str, count: usize) -> String {
    template.replace("%n", &count.to_string())
}

fn replace_arg1(template: &str, a1: &str) -> String {
    template.replace("%1", a1)
}

fn replace_args2(template: &str, a1: &str, a2: &str) -> String {
    let mut out = String::with_capacity(template.len() + a1.len() + a2.len());
    let bytes = template.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 1 < bytes.len() {
            match bytes[i + 1] {
                b'1' => {
                    out.push_str(a1);
                    i += 2;
                    continue;
                }
                b'2' => {
                    out.push_str(a2);
                    i += 2;
                    continue;
                }
                _ => {}
            }
        }
        let ch = template[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn left_chars(s: &str, max_chars: usize) -> String {
    s.chars().take(max_chars).collect()
}

/// Automatic and manual notebook backups controller (`src/app/shell/workspacebackups.h/.cpp`).
pub struct WorkspaceBackups {
    clock: Box<dyn Fn() -> DateTime>,
    attached: bool,
    ready: bool,
    vault_id: String,
    vault_root: String,
    attachment: BackupAttachment,
    browser: bool,
    paused: bool,
    started: bool,
    defer_until_stored: bool,
    language: String,
    op: BackupPhase,
    has_sync_control: bool,
    sync_held: bool,
    hold_generation: u64,
    op_generation: u64,
    list_generation: u64,
    copy_generation: u64,
    writer_canceller: Option<Canceller>,
    writer_progress: Option<ProgressHandle>,
    checker_canceller: Option<Canceller>,
    applier: Option<RestoreApplier>,
    first_check_ms: i32,
    periodic_check_ms: i32,
    first_check_active: bool,
    periodic_check_active: bool,
    progress_active: bool,
    stored_timeout_active: bool,
    backups: Vec<BackupRow>,
    // Current backup run.
    run_time: Option<DateTime>,
    run_fingerprint: String,
    run_automatic: bool,
    // Current restore.
    restore_name: String,
    restore_path: String,
    restore_from_file: bool,
    restore_copy: String,
    copying: bool,
    plan: RestorePlan,
    plan_ready: bool,
    waiting_for_stored: bool,
    safety_name: String,
    // Browser storage state.
    storage_unavailable: String,
    unconfirmed: String,
    unconfirmed_complete: bool,
    last_before_unconfirmed: Value,
    // Hooks and diagnostics.
    read_hook: Option<OnRead>,
    told_failures: HashSet<BackupFailure>,
    jobs: Vec<BackupWorkJob>,
    events: Vec<BackupEvent>,
}

impl std::fmt::Debug for WorkspaceBackups {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WorkspaceBackups")
            .field("attached", &self.attached)
            .field("ready", &self.ready)
            .field("browser", &self.browser)
            .field("paused", &self.paused)
            .field("started", &self.started)
            .field("op", &self.op)
            .field("backups", &self.backups.len())
            .field("pending_jobs", &self.jobs.len())
            .finish_non_exhaustive()
    }
}

impl WorkspaceBackups {
    /// Create a new backup controller driven by `clock`.
    pub fn new(clock: impl Fn() -> DateTime + 'static) -> Self {
        Self {
            clock: Box::new(clock),
            attached: false,
            ready: false,
            vault_id: String::new(),
            vault_root: String::new(),
            attachment: BackupAttachment::default(),
            browser: false,
            paused: false,
            started: false,
            defer_until_stored: false,
            language: "pl".to_owned(),
            op: BackupPhase::None,
            has_sync_control: false,
            sync_held: false,
            hold_generation: 0,
            op_generation: 0,
            list_generation: 0,
            copy_generation: 0,
            writer_canceller: None,
            writer_progress: None,
            checker_canceller: None,
            applier: None,
            first_check_ms: DEFAULT_FIRST_CHECK_MS,
            periodic_check_ms: DEFAULT_PERIOD_MS,
            first_check_active: false,
            periodic_check_active: false,
            progress_active: false,
            stored_timeout_active: false,
            backups: Vec::new(),
            run_time: None,
            run_fingerprint: String::new(),
            run_automatic: false,
            restore_name: String::new(),
            restore_path: String::new(),
            restore_from_file: false,
            restore_copy: String::new(),
            copying: false,
            plan: RestorePlan::default(),
            plan_ready: false,
            waiting_for_stored: false,
            safety_name: String::new(),
            storage_unavailable: String::new(),
            unconfirmed: String::new(),
            unconfirmed_complete: true,
            last_before_unconfirmed: Value::Undefined,
            read_hook: None,
            told_failures: HashSet::new(),
            jobs: Vec::new(),
            events: Vec::new(),
        }
    }

    /// Take all pending events since the last call.
    pub fn take_events(&mut self) -> Vec<BackupEvent> {
        std::mem::take(&mut self.events)
    }

    /// Take all pending background jobs queued for execution.
    pub fn take_jobs(&mut self) -> Vec<BackupWorkJob> {
        std::mem::take(&mut self.jobs)
    }

    /// Whether any background job or restore applier is pending.
    pub fn has_pending_work(&self) -> bool {
        !self.jobs.is_empty() || self.applier.is_some()
    }

    /// Current timer configuration for the host's event loop.
    pub fn timer_state(&self) -> BackupTimerState {
        BackupTimerState {
            first_check_active: self.first_check_active,
            first_check_ms: self.first_check_ms,
            periodic_check_active: self.periodic_check_active,
            periodic_check_ms: self.periodic_check_ms,
            progress_active: self.progress_active,
            progress_ms: PROGRESS_MS,
            stored_timeout_active: self.stored_timeout_active,
            stored_timeout_ms: STORED_TIMEOUT_MS,
        }
    }

    /// A notebook was opened. Nothing runs before [`Self::start`].
    pub fn attach(&mut self, vault: &Vault, attachment: BackupAttachment) {
        self.detach();
        self.attached = true;
        self.vault_id = vault.id().to_owned();
        self.vault_root = vault.root_path().to_owned();
        self.attachment = attachment;
        if self.paused || self.attachment.default_folder.is_empty() {
            self.ready = false;
            self.events.push(BackupEvent::StateChanged);
            return;
        }
        self.ready = true;
        self.events.push(BackupEvent::StateChanged);
        self.refresh(vault);
    }

    /// The notebook closes: whatever runs is cancelled; what a restore already applied stays done.
    pub fn detach(&mut self) {
        self.first_check_active = false;
        self.periodic_check_active = false;
        self.progress_active = false;
        self.stored_timeout_active = false;
        self.emit_timers();

        if self
            .applier
            .as_ref()
            .is_some_and(RestoreApplier::is_running)
        {
            // The backup/restoring marker stays in LocalStore: next open tells it again.
            self.emit_message(
                tr!(
                    "brulion::shell::WorkspaceBackups",
                    "The notebook was closed during a restore, so it is only partly restored. Open it again and see Settings → Backups."
                ),
                BackupMessageKind::Warning,
            );
        }
        self.release_sync();
        self.hold_generation = self.hold_generation.wrapping_add(1);
        self.op_generation = self.op_generation.wrapping_add(1);
        if let Some(c) = self.writer_canceller.take() {
            c.cancel();
        }
        self.writer_progress = None;
        if let Some(c) = self.checker_canceller.take() {
            c.cancel();
        }
        if let Some(applier) = self.applier.take() {
            applier.cancel();
        }
        self.jobs.clear();
        self.attached = false;
        self.ready = false;
        self.vault_id.clear();
        self.vault_root.clear();
        self.attachment = BackupAttachment::default();
        self.started = false;
        self.op = BackupPhase::None;
        self.plan = RestorePlan::default();
        self.plan_ready = false;
        self.copy_generation = self.copy_generation.wrapping_add(1);
        self.copying = false;
        self.clear_restore_source();
        self.safety_name.clear();
        self.waiting_for_stored = false;
        self.unconfirmed.clear();
        self.last_before_unconfirmed = Value::Undefined;
        self.told_failures.clear();
        self.list_generation = self.list_generation.wrapping_add(1);
        if !self.backups.is_empty() {
            self.backups.clear();
            self.events.push(BackupEvent::BackupsChanged);
        }
        self.events.push(BackupEvent::StateChanged);
    }

    /// The notebook is ready: the scheduled checks begin.
    pub fn start(&mut self, vault: &Vault, platform: &dyn BackupPlatform) {
        if !self.available() {
            return;
        }
        self.started = true;
        self.first_check_active = true;
        self.periodic_check_active = true;
        self.emit_timers();
        if self.interrupted(Some(vault)) {
            let text = self.status_text(Some(vault), platform);
            self.emit_message(text, BackupMessageKind::Warning);
        }
    }

    /// The documentation notebook has no backups (`AppController::finishOpening`).
    pub fn set_paused(&mut self, paused: bool) {
        if self.paused == paused {
            return;
        }
        self.paused = paused;
        self.events.push(BackupEvent::StateChanged);
    }

    /// Delays of the scheduled checks (tests; 30 s after ready and hourly by default).
    pub fn set_check_timings(&mut self, first_ms: i32, period_ms: i32) {
        self.first_check_ms = first_ms;
        self.periodic_check_ms = period_ms;
        self.emit_timers();
    }

    pub fn set_browser(&mut self, browser: bool) {
        self.browser = browser;
        self.events.push(BackupEvent::StateChanged);
    }

    pub fn set_defer_until_stored(&mut self, defer: bool) {
        self.defer_until_stored = defer;
    }

    /// The browser's mount of the backups could not be loaded: no backups or restores; persistent
    /// failed status.
    pub fn set_storage_unavailable(&mut self, why: &str) {
        self.storage_unavailable = if why.is_empty() {
            "?".to_owned()
        } else {
            why.to_owned()
        };
        self.events.push(BackupEvent::StateChanged);
    }

    /// Whether the host provides sync hold/release coordination for restores.
    pub fn set_has_sync_control(&mut self, enabled: bool) {
        self.has_sync_control = enabled;
    }

    /// Tests: called before each read of a file by a backup, on the writing thread.
    pub fn set_read_hook(&mut self, hook: Option<OnRead>) {
        self.read_hook = hook;
    }

    /// Change the UI language used for human-readable timestamps.
    pub fn set_language(&mut self, language: &str, vault: Option<&Vault>) {
        self.language = language.to_owned();
        self.events.push(BackupEvent::StateChanged);
        if let Some(vault) = vault {
            self.refresh(vault);
        }
    }

    // ---- Queries ------------------------------------------------------------------------------

    pub fn available(&self) -> bool {
        self.attached && self.ready && !self.paused
    }

    pub fn enabled(&self, vault: Option<&Vault>) -> bool {
        if !self.attached {
            return false;
        }
        vault.is_some_and(|v| {
            v.store_ref()
                .get_or(KEY_ENABLED, Value::from(!self.browser))
                .to_bool()
        })
    }

    pub fn set_enabled(&mut self, vault: &mut Vault, on: bool, platform: &dyn BackupPlatform) {
        if !self.attached || on == self.enabled(Some(vault)) {
            return;
        }
        vault.store().set(KEY_ENABLED, Value::from(on));
        self.events.push(BackupEvent::StateChanged);
        if on {
            self.check(vault, platform);
        }
    }

    pub fn interval(&self, vault: Option<&Vault>) -> &'static str {
        if self.attached
            && vault.is_some_and(|v| v.store_ref().get(KEY_INTERVAL).to_qstring() == "weekly")
        {
            "weekly"
        } else {
            "daily"
        }
    }

    pub fn set_interval(&mut self, vault: &mut Vault, value: &str, platform: &dyn BackupPlatform) {
        if !self.attached
            || value == self.interval(Some(vault))
            || (value != "daily" && value != "weekly")
        {
            return;
        }
        vault.store().set(KEY_INTERVAL, Value::from(value));
        self.events.push(BackupEvent::StateChanged);
        self.check(vault, platform);
    }

    pub fn keep(&self, vault: Option<&Vault>) -> i32 {
        let fallback = if self.browser {
            BROWSER_DEFAULT_KEEP
        } else {
            DEFAULT_KEEP
        };
        if !self.attached {
            return fallback;
        }
        let Some(v) = vault else {
            return fallback;
        };
        v.store_ref()
            .get_or(KEY_KEEP, Value::from(fallback))
            .to_int()
            .clamp(MIN_KEEP, MAX_KEEP)
    }

    pub fn set_keep(&mut self, vault: &mut Vault, value: i32) {
        if !self.attached || value == self.keep(Some(vault)) {
            return;
        }
        vault
            .store()
            .set(KEY_KEEP, Value::from(value.clamp(MIN_KEEP, MAX_KEEP)));
        self.events.push(BackupEvent::StateChanged);
    }

    pub fn keep_choices(&self) -> Vec<KeepChoice> {
        let values: &[i32] = if self.browser {
            &[1, 2, 3]
        } else {
            &[3, 5, 7, 14, 30]
        };
        values
            .iter()
            .map(|&value| KeepChoice {
                value,
                text: value.to_string(),
            })
            .collect()
    }

    pub fn folder(&self, vault: Option<&Vault>) -> String {
        if !self.attached {
            return String::new();
        }
        let chosen = if self.browser {
            String::new()
        } else {
            vault
                .map(|v| v.store_ref().get(KEY_FOLDER).to_qstring())
                .unwrap_or_default()
        };
        if chosen.is_empty() {
            self.attachment.default_folder.clone()
        } else {
            chosen
        }
    }

    pub fn using_default_folder(&self, vault: Option<&Vault>) -> bool {
        self.folder(vault) == self.attachment.default_folder
    }

    pub fn browser(&self) -> bool {
        self.browser
    }

    pub fn can_share(&self, vault: Option<&Vault>, platform: &dyn BackupPlatform) -> bool {
        platform.is_android() && self.using_default_folder(vault)
    }

    pub fn can_open_folder(&self, platform: &dyn BackupPlatform) -> bool {
        !platform.is_android() && !self.browser
    }

    pub fn running(&self) -> bool {
        self.op != BackupPhase::None
    }

    pub fn phase(&self) -> BackupPhase {
        self.op
    }

    pub fn progress(&self) -> f64 {
        match self.op {
            BackupPhase::Backup | BackupPhase::Safety => self
                .writer_progress
                .as_ref()
                .map_or(0.0, ProgressHandle::progress),
            BackupPhase::Restore => self.applier.as_ref().map_or(0.0, RestoreApplier::progress),
            _ => 0.0,
        }
    }

    pub fn interrupted(&self, vault: Option<&Vault>) -> bool {
        self.attached && vault.is_some_and(|v| v.store_ref().contains(KEY_RESTORING))
    }

    pub fn dismiss_interrupted(&mut self, vault: &mut Vault) {
        if self.attached {
            vault.store().remove(KEY_RESTORING);
            self.events.push(BackupEvent::StateChanged);
        }
    }

    pub fn status(&self, vault: Option<&Vault>) -> BackupStatus {
        if !self.attached {
            return BackupStatus::None;
        }
        let Some(v) = vault else {
            return BackupStatus::None;
        };
        if self.interrupted(Some(v)) || !self.storage_unavailable.is_empty() {
            return BackupStatus::Failed;
        }
        let status = v.store_ref().get(KEY_STATUS);
        if let Some(obj) = status.as_object() {
            if obj.value("failure").to_int() != BackupFailure::None as i32 {
                return BackupStatus::Failed;
            }
            if obj.value("skipped").to_int() > 0 {
                return BackupStatus::Warning;
            }
        }
        if v.store_ref().contains(KEY_LAST) {
            BackupStatus::Ok
        } else {
            BackupStatus::None
        }
    }

    pub fn status_text(&self, vault: Option<&Vault>, platform: &dyn BackupPlatform) -> String {
        if !self.attached {
            return String::new();
        }
        let Some(v) = vault else {
            return String::new();
        };
        if self.interrupted(Some(v)) {
            let safety = v
                .store_ref()
                .get(KEY_RESTORING)
                .as_object()
                .map(|o| o.value("safety").to_qstring())
                .unwrap_or_default();
            return if safety.is_empty() {
                tr!(
                    "brulion::shell::WorkspaceBackups",
                    "A restore of this notebook did not finish, so it is only partly restored. Run the restore again."
                )
            } else {
                replace_arg1(
                    &tr!(
                        "brulion::shell::WorkspaceBackups",
                        "A restore of this notebook did not finish, so it is only partly restored. The backup “%1” holds it as it was: restore that one, or run the restore again."
                    ),
                    &safety,
                )
            };
        }
        if !self.storage_unavailable.is_empty() {
            return tr!(
                "brulion::shell::WorkspaceBackups",
                "This browser's storage of backups could not be read, so backups and restoring are off until the page is reloaded. Older backups have not been touched."
            );
        }
        if let Some(obj) = v.store_ref().get(KEY_STATUS).as_object() {
            let failure = BackupFailure::from_int(obj.value("failure").to_int());
            if failure != BackupFailure::None {
                return self.failure_message(failure, Some(v), platform);
            }
            let skipped = obj.value("skipped").to_int();
            if skipped > 0 {
                return replace_plural(
                    &tr!(
                        "brulion::shell::WorkspaceBackups",
                        "The last backup is missing %n file(s) that could not be read or disappeared while it ran. The event log names them. Older complete backups are kept."
                    ),
                    skipped as usize,
                );
            }
        }
        String::new()
    }

    pub fn last_backup_text(&self, vault: Option<&Vault>) -> String {
        if !self.attached {
            return String::new();
        }
        let Some(v) = vault else {
            return String::new();
        };
        let last = v.store_ref().get(KEY_LAST);
        let Some(obj) = last.as_object() else {
            return String::new();
        };
        let Some(time) = from_iso(&obj.value("time").to_qstring()) else {
            return String::new();
        };
        let today = (self.clock)().date();
        let bytes = obj.value("bytes").to_double() as i64;
        format!(
            "{} · {}",
            when_text(time, &self.language, today),
            format_data_size(bytes)
        )
    }

    pub fn backups(&self) -> &[BackupRow] {
        &self.backups
    }

    /// Filter label for the browser file picker.
    pub fn browser_file_picker_filter() -> String {
        tr!(
            "brulion::shell::WorkspaceBackups",
            "Brulion backups (*.zip)"
        )
    }

    /// Error message when a browser-picked file could not be read because it exceeded the limit.
    pub fn report_browser_pick_too_large(&mut self) {
        self.emit_message(
            tr!(
                "brulion::shell::WorkspaceBackups",
                "This file is too large for this browser to restore."
            ),
            BackupMessageKind::Error,
        );
    }

    // ---- Commands -----------------------------------------------------------------------------

    /// The app returned to the foreground (Android stops timers in the background).
    pub fn application_active(&mut self, vault: &mut Vault, platform: &dyn BackupPlatform) {
        if self.started {
            self.check(vault, platform);
        }
    }

    /// Scheduled check now: creates a backup when one is due and something changed.
    pub fn check(&mut self, vault: &mut Vault, _platform: &dyn BackupPlatform) {
        // A half-restored notebook is backed up by hand only: copies of it would push good ones out.
        if !self.available()
            || self.running()
            || !self.enabled(Some(vault))
            || !self.started
            || self.interrupted(Some(vault))
            || !self.storage_unavailable.is_empty()
        {
            self.events.push(BackupEvent::Idle);
            return;
        }
        let settings = Settings {
            enabled: true,
            interval: if self.interval(Some(vault)) == "weekly" {
                Interval::Weekly
            } else {
                Interval::Daily
            },
            keep: self.keep(Some(vault)),
        };
        let last_val = vault.store_ref().get(KEY_LAST);
        let last_time = last_val
            .as_object()
            .and_then(|o| from_iso(&o.value("time").to_qstring()));
        let last_fingerprint = last_val
            .as_object()
            .map(|o| o.value("fingerprint").to_qstring())
            .unwrap_or_default();
        if !is_due(settings.interval, last_time, (self.clock)()) {
            self.events.push(BackupEvent::Idle);
            return;
        }
        if !self.notebook_storage_ok(vault) {
            self.events.push(BackupEvent::Idle);
            return;
        }
        // Whether the last backup still exists may touch a slow or missing drive: off this thread.
        let last_path = self.last_file(vault);
        self.jobs.push(BackupWorkJob::CheckLastFileExists {
            generation: self.op_generation,
            last_path,
            settings,
            last_time,
            last_fingerprint,
        });
    }

    /// Create a backup now, even when nothing changed. Returns `false` (with a message) when it
    /// cannot start.
    pub fn create_now(&mut self, vault: &mut Vault, platform: &dyn BackupPlatform) -> bool {
        if !self.available() || self.running() {
            return false;
        }
        if !self.notebook_storage_ok(vault) {
            self.emit_message(
                tr!(
                    "brulion::shell::WorkspaceBackups",
                    "The notebook's folder is not available, so no backup was made."
                ),
                BackupMessageKind::Error,
            );
            return false;
        }
        let sources = collect_sources(vault);
        if sources.notebook_file_count() == 0 {
            self.emit_message(
                tr!(
                    "brulion::shell::WorkspaceBackups",
                    "This notebook is empty: there is nothing to back up."
                ),
                BackupMessageKind::Info,
            );
            return false;
        }
        self.run_automatic = false;
        if !self.can_write(vault, platform) {
            return false;
        }
        self.start_write(vault, BackupPhase::Backup, sources);
        true
    }

    /// Stop whatever is running (during a restore, what was already applied stays done).
    pub fn cancel(&mut self) {
        match self.op {
            BackupPhase::Backup => {
                if let Some(c) = &self.writer_canceller {
                    c.cancel();
                }
                return;
            }
            BackupPhase::Safety => {
                if !self.waiting_for_stored {
                    if let Some(c) = &self.writer_canceller {
                        c.cancel();
                    }
                    return;
                }
                // Written, but not in the browser's storage yet: the restore has not begun.
                self.waiting_for_stored = false;
                self.stored_timeout_active = false;
                self.emit_timers();
            }
            BackupPhase::Check => {
                if self.copying {
                    self.copy_generation = self.copy_generation.wrapping_add(1);
                    self.copying = false;
                    self.set_op(BackupPhase::None);
                    self.clear_restore_source();
                    return;
                }
                if let Some(c) = &self.checker_canceller {
                    c.cancel();
                }
                return;
            }
            BackupPhase::WaitForSync => {
                self.hold_generation = self.hold_generation.wrapping_add(1);
            }
            BackupPhase::Restore => {
                if let Some(applier) = &self.applier {
                    applier.cancel();
                }
                return;
            }
            BackupPhase::None => return,
        }
        self.set_op(BackupPhase::None);
        self.abort_restore(tr!(
            "brulion::shell::WorkspaceBackups",
            "The restore was cancelled. Nothing was changed."
        ));
    }

    /// Use a folder the user picked: a `file://` URL or an Android `content://` URI naming a
    /// local folder.
    pub fn choose_folder(&mut self, vault: &Vault, url_text: &str, platform: &dyn BackupPlatform) {
        if !self.available() || self.browser {
            return;
        }
        let url = Url::new(url_text);
        let path = if url.is_local_file() {
            url.to_local_file()
        } else if url.scheme() == "content" {
            let Some(resolved) = platform.resolve_document_uri(url_text, vault.root_path()) else {
                self.emit_message(
                    tr!(
                        "brulion::shell::WorkspaceBackups",
                        "Brulion cannot write backups to this place. Choose a folder on the phone's storage or a memory card; cloud drives are not supported."
                    ),
                    BackupMessageKind::Error,
                );
                return;
            };
            if resolved.is_empty() {
                self.emit_message(
                    tr!(
                        "brulion::shell::WorkspaceBackups",
                        "Brulion cannot write backups to this place. Choose a folder on the phone's storage or a memory card; cloud drives are not supported."
                    ),
                    BackupMessageKind::Error,
                );
                return;
            }
            resolved
        } else {
            self.emit_message(
                tr!(
                    "brulion::shell::WorkspaceBackups",
                    "Brulion cannot write backups to this place."
                ),
                BackupMessageKind::Error,
            );
            return;
        };
        let path = clean_path(&path);
        if is_inside_folder(&path, vault.root_path()) {
            self.emit_message(
                tr!(
                    "brulion::shell::WorkspaceBackups",
                    "Backups cannot be kept inside the notebook: sync would spread them and each backup would hold the ones before it. Choose a folder outside it."
                ),
                BackupMessageKind::Error,
            );
            return;
        }
        self.jobs.push(BackupWorkJob::CheckFolderWritable {
            generation: self.op_generation,
            path,
        });
    }

    pub fn use_default_folder(&mut self, vault: &mut Vault) {
        if !self.attached || self.using_default_folder(Some(vault)) {
            return;
        }
        vault.store().remove(KEY_FOLDER);
        vault.store().remove(KEY_STATUS);
        self.told_failures.clear();
        self.events.push(BackupEvent::StateChanged);
        self.refresh(vault);
    }

    /// Re-read the folder; [`BackupEvent::BackupsChanged`] follows when the job finishes.
    pub fn refresh(&mut self, vault: &Vault) {
        if !self.available() {
            return;
        }
        self.list_generation = self.list_generation.wrapping_add(1);
        let generation = self.list_generation;
        let folder = self.folder(Some(vault));
        self.jobs.push(BackupWorkJob::ListBackups {
            generation,
            folder,
            notebook_name: self.attachment.notebook_name.clone(),
            notebook_id: vault.id().to_owned(),
        });
    }

    /// Delete one of the listed backups by file name. A foreign backup requires `allow_foreign`.
    pub fn remove(&mut self, vault: &Vault, name: &str, allow_foreign: bool) -> bool {
        if !self.may_use(name, allow_foreign) {
            return false;
        }
        let path = join_path(&self.folder(Some(vault)), &file_name_of(name));
        if std::fs::remove_file(&path).is_err() {
            self.emit_message(
                tr!(
                    "brulion::shell::WorkspaceBackups",
                    "The backup could not be deleted."
                ),
                BackupMessageKind::Error,
            );
            return false;
        }
        self.refresh(vault);
        true
    }

    /// Check a listed backup against the notebook; [`BackupEvent::RestorePlanReady`] (or an error
    /// message) follows. A foreign backup requires `allow_foreign`.
    pub fn prepare_restore(
        &mut self,
        vault: &mut Vault,
        name: &str,
        allow_foreign: bool,
        platform: &dyn BackupPlatform,
    ) -> bool {
        if !self.may_use(name, allow_foreign) || self.restore_refused(vault, platform) {
            return false;
        }
        self.restore_from_file = false;
        let path = join_path(&self.folder(Some(vault)), name);
        self.start_restore_check(vault, &path, name);
        true
    }

    /// Check a backup picked from anywhere (a `file://` URL or an Android `content://` URI).
    pub fn prepare_restore_from_file(
        &mut self,
        vault: &mut Vault,
        url_text: &str,
        platform: &dyn BackupPlatform,
    ) -> bool {
        if !self.available() || self.running() || self.restore_refused(vault, platform) {
            return false;
        }
        let url = Url::new(url_text);
        if url.is_local_file() {
            let path = url.to_local_file();
            if !Path::new(&path).is_file() {
                self.emit_message(
                    tr!(
                        "brulion::shell::WorkspaceBackups",
                        "This file cannot be read."
                    ),
                    BackupMessageKind::Error,
                );
                return false;
            }
            self.restore_from_file = true;
            let display = file_name_of(&path);
            self.start_restore_check(vault, &path, &display);
            return true;
        }
        if url.scheme() != "content" {
            self.emit_message(
                tr!(
                    "brulion::shell::WorkspaceBackups",
                    "This file cannot be read."
                ),
                BackupMessageKind::Error,
            );
            return false;
        }
        if let Some(local) = platform.resolve_document_uri(url_text, vault.root_path())
            && !local.is_empty()
            && Path::new(&local).is_file()
        {
            self.restore_from_file = true;
            let display = file_name_of(&local);
            self.start_restore_check(vault, &local, &display);
            return true;
        }
        let uri = url.to_encoded();
        let decoded = from_percent_encoding(&uri);
        let mut display = file_name_of(&decoded);
        if display.is_empty() {
            display = "backup.zip".to_owned();
        }
        let copy = join_path(
            &join_path(&platform.temp_dir(), "brulion-restore"),
            &format!("{}.zip", random_hex_id()),
        );
        self.restore_from_file = true;
        self.restore_name = display;
        self.restore_copy = copy.clone();
        self.copying = true;
        self.set_op(BackupPhase::Check);
        self.copy_generation = self.copy_generation.wrapping_add(1);
        let generation = self.copy_generation;
        self.jobs.push(BackupWorkJob::CopyDocument {
            generation,
            uri: if uri.is_empty() {
                url_text.to_owned()
            } else {
                uri
            },
            dest_path: copy,
        });
        true
    }

    /// [`Self::prepare_restore_from_file`] for a file the browser picked: writes `bytes` to a
    /// temporary file in the work folder and checks it in place.
    pub fn prepare_restore_from_bytes(
        &mut self,
        vault: &mut Vault,
        file_name: &str,
        bytes: &[u8],
        platform: &dyn BackupPlatform,
    ) -> bool {
        if !self.available() || self.running() || self.restore_refused(vault, platform) {
            return false;
        }
        let base = if self.attachment.work_folder.is_empty() {
            platform.temp_dir()
        } else {
            self.attachment.work_folder.clone()
        };
        let folder = join_path(&base, "brulion-restore");
        let _ = std::fs::create_dir_all(&folder);
        let path = join_path(&folder, &format!("{}.zip", random_hex_id()));
        if std::fs::write(&path, bytes).is_err() {
            let _ = std::fs::remove_file(&path);
            self.emit_message(
                tr!(
                    "brulion::shell::WorkspaceBackups",
                    "This file cannot be read."
                ),
                BackupMessageKind::Error,
            );
            return false;
        }
        self.restore_from_file = true;
        self.restore_copy = path.clone();
        self.start_restore_check(vault, &path, file_name);
        true
    }

    /// Apply the plan emitted in [`BackupEvent::RestorePlanReady`]: safety backup first.
    pub fn confirm_restore(&mut self, vault: &mut Vault, platform: &dyn BackupPlatform) {
        if !self.available() || self.running() || !self.plan_ready {
            return;
        }
        self.plan_ready = false;
        if !self.notebook_storage_ok(vault) {
            self.abort_restore(tr!(
                "brulion::shell::WorkspaceBackups",
                "The notebook's folder is not available, so nothing can be restored."
            ));
            return;
        }
        self.run_automatic = false;
        if !self.can_write(vault, platform) {
            self.dismiss_restore();
            self.events.push(BackupEvent::Idle);
            return;
        }
        // A restore that cannot fit fails before anything changed.
        if let Some(available) = platform.available_bytes(vault.root_path())
            && available >= 0
            && self.plan.bytes_to_write + RESTORE_MARGIN_BYTES > available
        {
            self.abort_restore(replace_arg1(
                &tr!(
                    "brulion::shell::WorkspaceBackups",
                    "There is not enough free space for this restore: it needs %1."
                ),
                &format_data_size(self.plan.bytes_to_write),
            ));
            return;
        }
        // What editors hold goes into the safety backup too; a running sync ends before anything else.
        self.events.push(BackupEvent::SaveOpenEditors);
        self.hold_sync_then_safety_backup(vault);
    }

    pub fn dismiss_restore(&mut self) {
        self.plan = RestorePlan::default();
        self.plan_ready = false;
        self.clear_restore_source();
    }

    /// Called by the host once the sync hold requested via [`BackupEvent::HoldSync`] is active.
    pub fn on_sync_held(&mut self, vault: &mut Vault, generation: u64) {
        if generation != self.hold_generation || self.op != BackupPhase::WaitForSync {
            return;
        }
        self.proceed_after_sync_held(vault);
    }

    /// Export or share a backup file (browser download / Android share sheet).
    pub fn export_backup(
        &mut self,
        vault: &Vault,
        name: &str,
        platform: &dyn BackupPlatform,
    ) -> bool {
        if !self.available() || backup_file_time(name, &self.attachment.notebook_name).is_none() {
            return false;
        }
        let path = join_path(&self.folder(Some(vault)), &file_name_of(name));
        if self.browser {
            if !Path::new(&path).is_file() {
                self.emit_message(
                    tr!(
                        "brulion::shell::WorkspaceBackups",
                        "The backup could not be read."
                    ),
                    BackupMessageKind::Error,
                );
                return false;
            }
            match platform.export_backup_file(&path, name, "") {
                Ok(()) => true,
                Err(_) => {
                    self.emit_message(
                        tr!(
                            "brulion::shell::WorkspaceBackups",
                            "The backup could not be read."
                        ),
                        BackupMessageKind::Error,
                    );
                    false
                }
            }
        } else if platform.is_android() {
            let title = tr!(
                "brulion::shell::WorkspaceBackups",
                "Save or send the backup"
            );
            match platform.export_backup_file(&path, name, &title) {
                Ok(()) => true,
                Err(_) => {
                    self.emit_message(
                        tr!(
                            "brulion::shell::WorkspaceBackups",
                            "Could not open the share menu."
                        ),
                        BackupMessageKind::Error,
                    );
                    false
                }
            }
        } else {
            false
        }
    }

    /// Desktop: open the backup folder in the file manager.
    pub fn open_folder(&self, vault: Option<&Vault>, platform: &dyn BackupPlatform) {
        let path = self.folder(vault);
        if self.can_open_folder(platform) && !path.is_empty() {
            let _ = std::fs::create_dir_all(&path);
            platform.open_folder(&path);
        }
    }

    /// The browser's write-back finished with nothing refused.
    pub fn storage_flushed(&mut self, vault: &mut Vault) {
        if self.unconfirmed.is_empty() {
            return;
        }
        self.unconfirmed.clear();
        self.prune_then_refresh(vault, self.unconfirmed_complete);
        if self.waiting_for_stored {
            self.waiting_for_stored = false;
            self.stored_timeout_active = false;
            self.emit_timers();
            self.start_apply(vault);
        }
    }

    /// The browser's storage refused the backups' mount (quota): remove the unconfirmed copy.
    pub fn storage_refused(&mut self, vault: &mut Vault, why: &str, platform: &dyn BackupPlatform) {
        if !self.unconfirmed.is_empty() && self.available() {
            let path = join_path(&self.folder(Some(vault)), &self.unconfirmed);
            let _ = std::fs::remove_file(&path);
            let prev = std::mem::replace(&mut self.last_before_unconfirmed, Value::Undefined);
            vault.store().set(KEY_LAST, prev);
            self.unconfirmed.clear();
        }
        self.set_failure(vault, BackupFailure::StorageRefused, why);
        if self.waiting_for_stored {
            self.waiting_for_stored = false;
            self.stored_timeout_active = false;
            self.emit_timers();
            self.set_op(BackupPhase::None);
            let msg = replace_arg1(
                &tr!(
                    "brulion::shell::WorkspaceBackups",
                    "The safety backup could not be made, so nothing was restored. %1"
                ),
                &self.failure_message(BackupFailure::StorageRefused, Some(vault), platform),
            );
            self.abort_restore(msg);
        } else {
            self.tell_failure(
                BackupFailure::StorageRefused,
                BackupMessageKind::Warning,
                false,
                Some(vault),
                platform,
            );
        }
        self.refresh(vault);
    }

    /// Called when the browser's `STORED_TIMEOUT_MS` timer expires.
    pub fn on_stored_timeout(&mut self, vault: &mut Vault, platform: &dyn BackupPlatform) {
        if self.waiting_for_stored {
            self.storage_refused(vault, "no answer from the browser's storage", platform);
        }
    }

    // ---- Job & restore-step completion --------------------------------------------------------

    /// Deliver the completed result of a [`BackupWorkJob`].
    pub fn finish_job(
        &mut self,
        vault: &mut Vault,
        platform: &dyn BackupPlatform,
        result: BackupWorkResult,
    ) {
        match result {
            BackupWorkResult::LastFileExists {
                generation,
                exists,
                settings,
                last_time,
                last_fingerprint,
            } => {
                if generation != self.op_generation || !self.available() || self.running() {
                    self.events.push(BackupEvent::Idle);
                    return;
                }
                let sources = collect_sources(vault);
                let state = ScheduleState {
                    last_backup: last_time,
                    last_fingerprint,
                    last_file_exists: exists,
                };
                let checked_at = (self.clock)();
                let fp = fingerprint(&sources);
                let decision = decide(
                    &settings,
                    &state,
                    &fp,
                    sources.notebook_file_count(),
                    checked_at,
                );
                if decision != Decision::Run {
                    self.events.push(BackupEvent::Idle);
                    return;
                }
                self.run_automatic = true;
                if self.can_write(vault, platform) {
                    self.start_write(vault, BackupPhase::Backup, sources);
                } else {
                    self.events.push(BackupEvent::Idle);
                }
            }
            BackupWorkResult::Written { generation, result } => {
                if generation != self.op_generation || !self.available() {
                    return;
                }
                self.writer_canceller = None;
                self.writer_progress = None;
                self.on_written(vault, platform, result);
            }
            BackupWorkResult::RemovedStalePartials { .. } => {}
            BackupWorkResult::Pruned { generation, .. } => {
                if generation != self.op_generation || !self.available() {
                    return;
                }
                self.refresh(vault);
            }
            BackupWorkResult::Listed {
                generation,
                notebook_id,
                files,
            } => {
                if generation != self.list_generation {
                    return;
                }
                let today = (self.clock)().date();
                let mut out = Vec::with_capacity(files.len());
                for file in files {
                    out.push(BackupRow {
                        name: file.file_name,
                        time: iso(file.time),
                        when: when_text(file.time, &self.language, today),
                        size: file.size,
                        size_text: format_data_size(file.size),
                        foreign: file.notebook_id != notebook_id,
                        complete: file.complete,
                    });
                }
                self.backups = out;
                self.events.push(BackupEvent::BackupsChanged);
                self.events.push(BackupEvent::StateChanged);
            }
            BackupWorkResult::Checked { generation, check } => {
                if generation != self.op_generation || !self.available() {
                    return;
                }
                self.checker_canceller = None;
                self.on_checked(vault, check);
            }
            BackupWorkResult::CopiedDocument {
                generation,
                dest_path,
                ok,
            } => {
                if generation != self.copy_generation || !self.copying {
                    let _ = std::fs::remove_file(&dest_path);
                    return;
                }
                self.copying = false;
                if !ok {
                    self.set_op(BackupPhase::None);
                    self.clear_restore_source();
                    self.emit_message(
                        tr!(
                            "brulion::shell::WorkspaceBackups",
                            "This file cannot be read."
                        ),
                        BackupMessageKind::Error,
                    );
                    return;
                }
                let display = self.restore_name.clone();
                self.start_restore_check(vault, &dest_path, &display);
            }
            BackupWorkResult::FolderWritable {
                generation,
                path,
                result,
            } => {
                if generation != self.op_generation || !self.available() {
                    return;
                }
                if result.is_err() {
                    let message = if platform.is_android() {
                        tr!(
                            "brulion::shell::WorkspaceBackups",
                            "Brulion cannot write to this folder. Allow “All files access” for Brulion in Android's settings, then choose it again."
                        )
                    } else {
                        tr!(
                            "brulion::shell::WorkspaceBackups",
                            "Brulion cannot write to this folder."
                        )
                    };
                    self.emit_message(message, BackupMessageKind::Error);
                    return;
                }
                vault.store().set(KEY_FOLDER, Value::from(path));
                vault.store().remove(KEY_STATUS);
                self.told_failures.clear();
                self.events.push(BackupEvent::StateChanged);
                self.refresh(vault);
            }
        }
    }

    /// Step an active [`RestoreApplier`] by `budget_ms`. Returns `true` if a restore is still
    /// running after this slice.
    pub fn step_restore(&mut self, vault: &mut Vault, budget_ms: u32) -> bool {
        let Some(applier) = self.applier.as_mut() else {
            return false;
        };
        let done = applier.step(vault, budget_ms);
        for path in applier.take_events() {
            self.events.push(BackupEvent::AboutToRemove(path));
        }
        let _ = applier.take_warnings();
        if let Some(result) = done {
            self.applier = None;
            self.on_applied(vault, result);
            false
        } else {
            self.events.push(BackupEvent::ProgressChanged);
            true
        }
    }

    /// Synchronously run all queued background jobs and restore steps until idle (convenience
    /// helper for tests and single-threaded hosts).
    pub fn drive_all_sync(&mut self, vault: &mut Vault, platform: &dyn BackupPlatform) {
        loop {
            let jobs = self.take_jobs();
            if !jobs.is_empty() {
                for job in jobs {
                    let result = job.run_with_platform(platform);
                    self.finish_job(vault, platform, result);
                }
                continue;
            }
            if self.applier.is_some() {
                self.step_restore(vault, u32::MAX);
                continue;
            }
            break;
        }
    }

    // ---- Internal state machine ---------------------------------------------------------------

    fn emit_timers(&mut self) {
        let state = self.timer_state();
        self.events.push(BackupEvent::TimersChanged(state));
    }

    fn emit_message(&mut self, text: String, kind: BackupMessageKind) {
        self.events
            .push(BackupEvent::MessageRequested { text, kind });
    }

    fn set_op(&mut self, op: BackupPhase) {
        if self.op == op {
            return;
        }
        self.op = op;
        self.progress_active = op != BackupPhase::None;
        self.emit_timers();
        self.events.push(BackupEvent::StateChanged);
        self.events.push(BackupEvent::ProgressChanged);
        if op == BackupPhase::None {
            self.events.push(BackupEvent::Idle);
        }
    }

    fn notebook_storage_ok(&self, vault: &Vault) -> bool {
        self.attached && vault.is_storage_available() && vault.scan_status().is_ok()
    }

    fn can_write(&mut self, vault: &mut Vault, platform: &dyn BackupPlatform) -> bool {
        if !self.storage_unavailable.is_empty() {
            let text = self.status_text(Some(vault), platform);
            self.emit_message(text, BackupMessageKind::Error);
            return false;
        }
        if is_inside_folder(&self.folder(Some(vault)), vault.root_path()) {
            self.set_failure(vault, BackupFailure::InsideNotebook, "");
            self.tell_failure(
                BackupFailure::InsideNotebook,
                BackupMessageKind::Error,
                !self.run_automatic,
                Some(vault),
                platform,
            );
            return false;
        }
        true
    }

    fn listed_backup(&self, name: &str) -> Option<&BackupRow> {
        self.backups.iter().find(|entry| entry.name == name)
    }

    fn may_use(&self, name: &str, allow_foreign: bool) -> bool {
        if !self.available()
            || self.running()
            || backup_file_time(name, &self.attachment.notebook_name).is_none()
        {
            return false;
        }
        self.listed_backup(name)
            .is_some_and(|listed| allow_foreign || !listed.foreign)
    }

    fn restore_refused(&mut self, vault: &Vault, platform: &dyn BackupPlatform) -> bool {
        if !self.storage_unavailable.is_empty() {
            let text = self.status_text(Some(vault), platform);
            self.emit_message(text, BackupMessageKind::Error);
            return true;
        }
        if !self.notebook_storage_ok(vault) {
            self.emit_message(
                tr!(
                    "brulion::shell::WorkspaceBackups",
                    "The notebook's folder is not available, so nothing can be restored."
                ),
                BackupMessageKind::Error,
            );
            return true;
        }
        false
    }

    fn start_write(&mut self, vault: &Vault, op: BackupPhase, sources: Sources) {
        let folder_path = self.folder(Some(vault));
        let name = self.attachment.notebook_name.clone();
        let now = (self.clock)();
        self.run_time = Some(now);
        self.run_fingerprint = fingerprint(&sources);
        let options = WriteOptions {
            target_path: free_backup_path(&folder_path, &name, now),
            notebook_id: vault.id().to_owned(),
            create_folder: self.using_default_folder(Some(vault)),
            work_folder: self.attachment.work_folder.clone(),
            max_bytes: self.attachment.max_bytes,
            on_read: self.read_hook.clone(),
            ..WriteOptions::default()
        };
        let writer = BackupWriter::new(sources, options);
        self.writer_canceller = Some(writer.canceller());
        self.writer_progress = Some(writer.progress_handle());
        self.set_op(op);
        let generation = self.op_generation;
        self.jobs
            .push(BackupWorkJob::WriteBackup { generation, writer });
        self.jobs.push(BackupWorkJob::RemoveStalePartials {
            folder: folder_path,
            notebook_name: name,
            now_ms: datetime_to_ms(now),
        });
    }

    fn on_written(
        &mut self,
        vault: &mut Vault,
        platform: &dyn BackupPlatform,
        mut result: WriteResult,
    ) {
        let safety = self.op == BackupPhase::Safety;
        if result.ok() && !result.complete() && !self.notebook_storage_ok(vault) {
            // The drive went under the run: what it wrote is a fragment, not a copy of the notebook.
            let _ = std::fs::remove_file(&result.path);
            result.error = WriteError::NothingArchived;
            result.detail = "the notebook's storage went during the run".to_owned();
            result.path.clear();
        }
        if result.ok() {
            self.after_write(vault, result);
            return;
        }
        if result.error == WriteError::Cancelled {
            self.set_op(BackupPhase::None);
            if safety {
                self.abort_restore(tr!(
                    "brulion::shell::WorkspaceBackups",
                    "The restore was cancelled. Nothing was changed."
                ));
            }
            return;
        }
        let failure = match result.error {
            WriteError::FolderMissing => BackupFailure::FolderMissing,
            WriteError::FolderUnwritable => BackupFailure::FolderUnwritable,
            WriteError::TooLarge => BackupFailure::TooLarge,
            WriteError::NothingArchived => {
                if self.notebook_storage_ok(vault) {
                    BackupFailure::NothingArchived
                } else {
                    BackupFailure::NotebookUnavailable
                }
            }
            _ => BackupFailure::WriteFailed,
        };
        self.set_op(BackupPhase::None);
        self.set_failure(vault, failure, &result.detail);
        if safety {
            let msg = replace_arg1(
                &tr!(
                    "brulion::shell::WorkspaceBackups",
                    "The safety backup could not be made, so nothing was restored. %1"
                ),
                &self.failure_message(failure, Some(vault), platform),
            );
            self.abort_restore(msg);
            return;
        }
        self.tell_failure(
            failure,
            BackupMessageKind::Warning,
            !self.run_automatic,
            Some(vault),
            platform,
        );
    }

    fn after_write(&mut self, vault: &mut Vault, result: WriteResult) {
        let safety = self.op == BackupPhase::Safety;
        let complete = result.complete();
        let name = file_name_of(&result.path);
        self.last_before_unconfirmed = vault.store_ref().get(KEY_LAST);
        let run_time = self.run_time.unwrap_or_else(|| (self.clock)());
        let folder = self.folder(Some(vault));
        let mut last_obj = Object::new();
        last_obj.insert("time", Value::from(iso(run_time)));
        last_obj.insert("file", Value::from(name.as_str()));
        last_obj.insert("bytes", Value::from(result.bytes as f64));
        last_obj.insert(
            "fingerprint",
            Value::from(if complete {
                self.run_fingerprint.as_str()
            } else {
                ""
            }),
        );
        last_obj.insert("folder", Value::from(folder.as_str()));
        vault.store().set(KEY_LAST, Value::Object(last_obj));
        let left_out = result.skipped.len() + result.vanished.len();
        self.clear_failure(vault, left_out as i32);
        if safety {
            self.safety_name = name.clone();
        }
        self.events.push(BackupEvent::BackupWritten(name.clone()));
        if left_out > 0 && !safety {
            let msg = replace_plural(
                &tr!(
                    "brulion::shell::WorkspaceBackups",
                    "The backup was made without %n file(s) that could not be read or disappeared while it ran. Older backups are kept."
                ),
                left_out,
            );
            self.emit_message(msg, BackupMessageKind::Warning);
        } else if !safety && !self.run_automatic {
            self.emit_message(
                tr!("brulion::shell::WorkspaceBackups", "Backup created."),
                BackupMessageKind::Success,
            );
        }
        if safety {
            // What the plan overwrites or trashes must be in the safety backup, or it would be lost.
            let mut touched: HashSet<&str> = HashSet::new();
            for write in &self.plan.to_change {
                touched.insert(&write.target);
            }
            for path in &self.plan.to_trash {
                touched.insert(path);
            }
            for path in &result.skipped {
                let within_blocker = self.plan.remove_first.iter().any(|b| {
                    path == b
                        || (path.starts_with(b.as_str())
                            && path.as_bytes().get(b.len()) == Some(&b'/'))
                });
                if touched.contains(path.as_str()) || within_blocker {
                    self.set_op(BackupPhase::None);
                    let msg = replace_arg1(
                        &tr!(
                            "brulion::shell::WorkspaceBackups",
                            "Nothing was restored: “%1” could not be read for the safety backup, and the restore would replace it."
                        ),
                        path,
                    );
                    self.abort_restore(msg);
                    self.refresh(vault);
                    return;
                }
            }
        }
        if self.defer_until_stored {
            self.unconfirmed = name;
            self.unconfirmed_complete = complete;
            if safety {
                self.waiting_for_stored = true;
                self.stored_timeout_active = true;
                self.emit_timers();
            } else {
                self.set_op(BackupPhase::None);
            }
            self.refresh(vault);
            return;
        }
        if !safety {
            self.set_op(BackupPhase::None);
        }
        self.prune_then_refresh(vault, complete);
        if safety {
            self.start_apply(vault);
        }
    }

    fn prune_then_refresh(&mut self, vault: &Vault, prune_complete: bool) {
        if !self.available() {
            return;
        }
        let mut protect: HashSet<String> = HashSet::new();
        let last_name = file_name_of(&self.last_file(vault));
        if !last_name.is_empty() {
            protect.insert(last_name);
        }
        if !self.restore_name.is_empty() && !self.restore_from_file {
            protect.insert(self.restore_name.clone());
        }
        if let Some(safety) = vault
            .store_ref()
            .get(KEY_RESTORING)
            .as_object()
            .map(|o| o.value("safety").to_qstring())
            .filter(|s| !s.is_empty())
        {
            protect.insert(safety);
        }
        let folder = self.folder(Some(vault));
        let keep = self.keep(Some(vault));
        self.jobs.push(BackupWorkJob::PruneBackups {
            generation: self.op_generation,
            folder,
            notebook_name: self.attachment.notebook_name.clone(),
            keep,
            notebook_id: vault.id().to_owned(),
            protect,
            prune_complete,
        });
    }

    fn start_restore_check(&mut self, vault: &mut Vault, path: &str, display_name: &str) {
        self.restore_name = display_name.to_owned();
        self.restore_path = path.to_owned();
        self.plan_ready = false;
        self.set_op(BackupPhase::Check);
        let options = RestoreCheckOptions {
            notebook_root: vault.root_path().to_owned(),
            // A listed backup is Brulion's by its name; a file the user picked may be any ZIP.
            require_manifest: self.restore_from_file,
            ..RestoreCheckOptions::default()
        };
        let checker = RestoreChecker::new(
            path,
            notebook_files(vault),
            notebook_folders(vault),
            options,
        );
        self.checker_canceller = Some(checker.canceller());
        let generation = self.op_generation;
        self.jobs.push(BackupWorkJob::CheckRestore {
            generation,
            checker,
        });
    }

    fn clear_restore_source(&mut self) {
        if !self.restore_copy.is_empty() {
            let _ = std::fs::remove_file(&self.restore_copy);
            self.restore_copy.clear();
        }
        self.restore_name.clear();
        self.restore_path.clear();
        self.restore_from_file = false;
    }

    fn on_checked(&mut self, vault: &Vault, check: RestoreCheck) {
        self.set_op(BackupPhase::None);
        if check.cancelled {
            self.clear_restore_source();
            return;
        }
        if !check.ok() {
            let message = match check.problem {
                ArchiveProblem::Damaged => tr!(
                    "brulion::shell::WorkspaceBackups",
                    "This backup is damaged and cannot be restored. Nothing was changed."
                ),
                ArchiveProblem::Unreadable => tr!(
                    "brulion::shell::WorkspaceBackups",
                    "This backup cannot be read. Is its folder still available?"
                ),
                ArchiveProblem::Truncated => tr!(
                    "brulion::shell::WorkspaceBackups",
                    "This backup is cut short, as after an interrupted download or copy, and cannot be restored. Nothing was changed."
                ),
                ArchiveProblem::NotABackup => tr!(
                    "brulion::shell::WorkspaceBackups",
                    "This ZIP archive is not a Brulion backup: it has no mark of one. Nothing was changed; unpack it by hand or import it instead."
                ),
                ArchiveProblem::NoFiles => tr!(
                    "brulion::shell::WorkspaceBackups",
                    "This backup holds no files of a notebook, so restoring it would only empty this one. Nothing was changed."
                ),
                ArchiveProblem::CaseCollision => tr!(
                    "brulion::shell::WorkspaceBackups",
                    "This backup holds names that differ only in letter case, which this storage cannot keep apart. Nothing was changed; unpack the ZIP by hand."
                ),
                _ => tr!(
                    "brulion::shell::WorkspaceBackups",
                    "This file is not a backup Brulion can restore. Nothing was changed."
                ),
            };
            self.clear_restore_source();
            self.emit_message(message, BackupMessageKind::Error);
            return;
        }
        self.plan = check.plan;
        self.plan_ready = true;
        let own = check.manifest.valid && check.manifest.notebook_id == vault.id();
        let (source, file_name, when, foreign) = if self.restore_from_file {
            (
                RestoreSource::File,
                self.restore_name.clone(),
                String::new(),
                !own,
            )
        } else {
            let when = backup_file_time(&self.restore_name, &self.attachment.notebook_name)
                .map(|t| when_text(t, &self.language, (self.clock)().date()))
                .unwrap_or_default();
            let foreign = self
                .listed_backup(&self.restore_name)
                .is_none_or(|b| b.foreign);
            (RestoreSource::List, String::new(), when, foreign)
        };
        let summary = RestorePlanSummary {
            name: self.restore_name.clone(),
            source,
            file_name,
            when,
            changed: self.plan.to_change.len() as i32,
            recreated: self.plan.to_recreate.len() as i32,
            trashed: self.plan.to_trash.len() as i32,
            identical: self.plan.identical,
            too_large: self.plan.too_large.len() as i32,
            has_changes: self.plan.has_changes(),
            incomplete: self.plan.incomplete,
            foreign,
            files: check.files,
            size_text: format_data_size(check.bytes),
        };
        self.events.push(BackupEvent::RestorePlanReady(summary));
    }

    fn hold_sync_then_safety_backup(&mut self, vault: &mut Vault) {
        if !self.has_sync_control {
            self.proceed_after_sync_held(vault);
            return;
        }
        self.set_op(BackupPhase::WaitForSync);
        self.sync_held = true;
        self.hold_generation = self.hold_generation.wrapping_add(1);
        let generation = self.hold_generation;
        self.events.push(BackupEvent::HoldSync { generation });
    }

    fn proceed_after_sync_held(&mut self, vault: &mut Vault) {
        if !self.available() {
            return;
        }
        self.safety_name.clear();
        let sources = collect_sources(vault);
        if sources.notebook_file_count() == 0 {
            self.start_apply(vault);
        } else {
            self.start_write(vault, BackupPhase::Safety, sources);
        }
    }

    fn release_sync(&mut self) {
        if std::mem::take(&mut self.sync_held) && self.has_sync_control {
            self.events.push(BackupEvent::ReleaseSync);
        }
    }

    fn start_apply(&mut self, vault: &mut Vault) {
        self.set_op(BackupPhase::Restore);
        // Survives a kill: LocalStore's debounced save would not.
        let mut obj = Object::new();
        obj.insert("backup", Value::from(self.restore_name.as_str()));
        obj.insert("safety", Value::from(self.safety_name.as_str()));
        obj.insert("time", Value::from(iso((self.clock)())));
        vault.store().set(KEY_RESTORING, Value::Object(obj));
        vault.store().flush();
        self.applier = Some(RestoreApplier::new(self.plan.clone(), &self.restore_path));
    }

    fn on_applied(&mut self, vault: &mut Vault, result: RestoreResult) {
        self.set_op(BackupPhase::None);
        let had_safety = !self.safety_name.is_empty();
        let as_it_was = if had_safety {
            format!(
                " {}",
                tr!(
                    "brulion::shell::WorkspaceBackups",
                    "The safety backup holds the notebook as it was."
                )
            )
        } else {
            String::new()
        };
        let (message, kind) = if result.cancelled {
            let msg = if had_safety {
                tr!(
                    "brulion::shell::WorkspaceBackups",
                    "The restore was stopped: the notebook is only partly restored. The safety backup holds it as it was."
                )
            } else {
                tr!(
                    "brulion::shell::WorkspaceBackups",
                    "The restore was stopped: the notebook is only partly restored."
                )
            };
            (msg, BackupMessageKind::Warning)
        } else if !result.failed.is_empty() {
            let base = if result.trash_skipped {
                replace_plural(
                    &tr!(
                        "brulion::shell::WorkspaceBackups",
                        "The restore did not finish: %n file(s) could not be written, so nothing else went to the trash."
                    ),
                    result.failed.len(),
                )
            } else {
                replace_plural(
                    &tr!(
                        "brulion::shell::WorkspaceBackups",
                        "The restore did not finish: %n file(s) could not be written or moved to the trash."
                    ),
                    result.failed.len(),
                )
            };
            (format!("{base}{as_it_was}"), BackupMessageKind::Error)
        } else if !result.ok() {
            let base = tr!(
                "brulion::shell::WorkspaceBackups",
                "The restore did not finish: the backup or the notebook's folder became unavailable."
            );
            (format!("{base}{as_it_was}"), BackupMessageKind::Error)
        } else {
            let base = tr!(
                "brulion::shell::WorkspaceBackups",
                "Restored. Replaced notes are in the version history, and files the backup does not hold are in the trash."
            );
            let tail = if had_safety {
                format!(
                    " {}",
                    tr!(
                        "brulion::shell::WorkspaceBackups",
                        "The safety backup holds everything as it was."
                    )
                )
            } else {
                String::new()
            };
            (format!("{base}{tail}"), BackupMessageKind::Success)
        };
        vault.store().remove(KEY_RESTORING);
        vault.store().flush();
        self.plan = RestorePlan::default();
        self.clear_restore_source();
        self.safety_name.clear();
        self.release_sync();
        self.emit_message(message, kind);
        self.events.push(BackupEvent::StateChanged);
        self.refresh(vault);
    }

    fn abort_restore(&mut self, message: String) {
        self.plan = RestorePlan::default();
        self.plan_ready = false;
        self.clear_restore_source();
        self.safety_name.clear();
        self.release_sync();
        self.emit_message(message, BackupMessageKind::Error);
        self.events.push(BackupEvent::Idle);
    }

    fn set_failure(&mut self, vault: &mut Vault, failure: BackupFailure, detail: &str) {
        if !self.attached {
            return;
        }
        let mut obj = Object::new();
        obj.insert("failure", Value::from(failure as i32));
        obj.insert("detail", Value::from(left_chars(detail, 300)));
        vault.store().set(KEY_STATUS, Value::Object(obj));
        self.events.push(BackupEvent::StateChanged);
    }

    fn clear_failure(&mut self, vault: &mut Vault, skipped: i32) {
        if skipped > 0 {
            let mut obj = Object::new();
            obj.insert("skipped", Value::from(skipped));
            vault.store().set(KEY_STATUS, Value::Object(obj));
        } else {
            vault.store().remove(KEY_STATUS);
        }
        self.told_failures.clear();
        self.events.push(BackupEvent::StateChanged);
    }

    fn tell_failure(
        &mut self,
        failure: BackupFailure,
        kind: BackupMessageKind,
        by_hand: bool,
        vault: Option<&Vault>,
        platform: &dyn BackupPlatform,
    ) {
        if !by_hand && self.told_failures.contains(&failure) {
            return;
        }
        self.told_failures.insert(failure);
        let msg = self.failure_message(failure, vault, platform);
        self.emit_message(msg, kind);
    }

    fn last_file(&self, vault: &Vault) -> String {
        if !self.attached {
            return String::new();
        }
        let last = vault.store_ref().get(KEY_LAST);
        let Some(obj) = last.as_object() else {
            return String::new();
        };
        let file = obj.value("file").to_qstring();
        let current_folder = self.folder(Some(vault));
        if file.is_empty() || obj.value("folder").to_qstring() != current_folder {
            String::new()
        } else {
            join_path(&current_folder, &file_name_of(&file))
        }
    }

    fn failure_message(
        &self,
        failure: BackupFailure,
        vault: Option<&Vault>,
        platform: &dyn BackupPlatform,
    ) -> String {
        let older = tr!(
            "brulion::shell::WorkspaceBackups",
            "Older backups are kept."
        );
        let folder = self.folder(vault);
        match failure {
            BackupFailure::FolderMissing => replace_args2(
                &tr!(
                    "brulion::shell::WorkspaceBackups",
                    "The last backup failed: the folder %1 is not available. Is the drive connected? %2"
                ),
                &platform.native_separators(&folder),
                &older,
            ),
            BackupFailure::FolderUnwritable => {
                if platform.is_android() {
                    replace_args2(
                        &tr!(
                            "brulion::shell::WorkspaceBackups",
                            "The last backup failed: Brulion cannot write to %1. Allow “All files access” for Brulion in Android's settings, or use this device's own folder. %2"
                        ),
                        &folder,
                        &older,
                    )
                } else {
                    replace_args2(
                        &tr!(
                            "brulion::shell::WorkspaceBackups",
                            "The last backup failed: Brulion cannot write to %1. %2"
                        ),
                        &platform.native_separators(&folder),
                        &older,
                    )
                }
            }
            BackupFailure::WriteFailed => replace_arg1(
                &tr!(
                    "brulion::shell::WorkspaceBackups",
                    "The last backup failed while writing; the disk may be full. %1"
                ),
                &older,
            ),
            BackupFailure::TooLarge | BackupFailure::StorageRefused => replace_arg1(
                &tr!(
                    "brulion::shell::WorkspaceBackups",
                    "The last backup did not fit in this browser's storage. %1"
                ),
                &older,
            ),
            BackupFailure::NothingArchived => replace_arg1(
                &tr!(
                    "brulion::shell::WorkspaceBackups",
                    "The last backup failed: none of the notebook's files could be read. %1"
                ),
                &older,
            ),
            BackupFailure::NotebookUnavailable => replace_arg1(
                &tr!(
                    "brulion::shell::WorkspaceBackups",
                    "The last backup failed: the notebook's folder went away while it ran. %1"
                ),
                &older,
            ),
            BackupFailure::InsideNotebook => replace_arg1(
                &tr!(
                    "brulion::shell::WorkspaceBackups",
                    "No backup was made: the folder %1 lies inside the notebook. Choose a folder outside it."
                ),
                &platform.native_separators(&folder),
            ),
            BackupFailure::None => String::new(),
        }
    }
}
