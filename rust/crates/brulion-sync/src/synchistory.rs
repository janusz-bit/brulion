//! The sync history (`synchistory.h`): the last runs of the sync engine for the UI ("Sync
//! history", "Details") and the exported log. Device-local, never synced; kept in a small
//! `LocalStore` of its own under the key "runs" — its JSON byte for byte as the C++ writes it
//! (R8).

use brulion_log::redact;
use brulion_qt::{IsoDateTime, IsoZone, date_time_from_iso, from_latin1, to_latin1};
use brulion_qtjson::{Object, Value};
use brulion_vault::localstore::LocalStore;
use brulion_vault::types::VaultPath;

use crate::synctypes::*;

const RUNS_KEY: &str = "runs";

/// How a run ended, from the user's point of view.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum SyncOutcome {
    #[default]
    Ok,
    Conflicts,
    FileErrors,
    NeedsConfirmation,
    Refused,
    Failed,
    Cancelled,
}

const OUTCOMES: [SyncOutcome; 7] = [
    SyncOutcome::Ok,
    SyncOutcome::Conflicts,
    SyncOutcome::FileErrors,
    SyncOutcome::NeedsConfirmation,
    SyncOutcome::Refused,
    SyncOutcome::Failed,
    SyncOutcome::Cancelled,
];

/// "ok" "conflicts" "files" "needs-confirmation" "refused" "failed" "cancelled".
pub fn sync_outcome_name(outcome: SyncOutcome) -> &'static str {
    match outcome {
        SyncOutcome::Ok => "ok",
        SyncOutcome::Conflicts => "conflicts",
        SyncOutcome::FileErrors => "files",
        SyncOutcome::NeedsConfirmation => "needs-confirmation",
        SyncOutcome::Refused => "refused",
        SyncOutcome::Failed => "failed",
        SyncOutcome::Cancelled => "cancelled",
    }
}

pub fn sync_outcome_from_name(name: &str) -> Option<SyncOutcome> {
    OUTCOMES.into_iter().find(|&o| sync_outcome_name(o) == name)
}

/// cancelled > refused (sync_error) > failed (remote_error) > needs-confirmation > files >
/// conflicts > ok. `stalled`: stopped by the scheduler's watchdog → Failed.
pub fn outcome_of(report: &SyncReport, stalled: bool) -> SyncOutcome {
    if stalled {
        SyncOutcome::Failed
    } else if report.cancelled {
        SyncOutcome::Cancelled
    } else if report.sync_error.is_error() {
        SyncOutcome::Refused
    } else if report.remote_error.is_error() {
        SyncOutcome::Failed
    } else if report.needs_confirmation {
        SyncOutcome::NeedsConfirmation
    } else if !report.errors.is_empty() {
        SyncOutcome::FileErrors
    } else if !report.conflicts.is_empty() {
        SyncOutcome::Conflicts
    } else {
        SyncOutcome::Ok
    }
}

/// The user has to act: auth, forbidden, not-found, parse, insufficient-storage, local-empty,
/// remote-empty, vault-unavailable (refused / failed with these codes), needs-confirmation, new
/// conflicts.
pub fn needs_user(outcome: SyncOutcome, error_code: &str) -> bool {
    match outcome {
        SyncOutcome::NeedsConfirmation | SyncOutcome::Conflicts => true,
        SyncOutcome::Refused | SyncOutcome::Failed => [
            "auth",
            "forbidden",
            "not-found",
            "parse",
            "insufficient-storage",
            "local-empty",
            "remote-empty",
            "vault-unavailable",
        ]
        .contains(&error_code),
        SyncOutcome::Ok | SyncOutcome::FileErrors | SyncOutcome::Cancelled => false,
    }
}

/// `QDateTime::toString(Qt::ISODateWithMs)`; "" for none (an invalid `QDateTime`).
pub fn time_text(time: Option<&IsoDateTime>) -> String {
    let Some(t) = time else {
        return String::new();
    };
    let mut out = format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}",
        t.year, t.month, t.day, t.hour, t.minute, t.second, t.msec
    );
    match t.zone {
        IsoZone::Local => {}
        IsoZone::Utc => out.push('Z'),
        IsoZone::Offset(s) => {
            let sign = if s < 0 { '-' } else { '+' };
            let a = s.unsigned_abs();
            out += &format!("{sign}{:02}:{:02}", a / 3600, a / 60 % 60);
        }
    }
    out
}

fn time_from(value: &Value) -> Option<IsoDateTime> {
    value.as_str().and_then(date_time_from_iso)
}

fn int_of(json: &Object, key: &str) -> i32 {
    json.value(key).to_int()
}

fn long_of(json: &Object, key: &str) -> i64 {
    json.value(key).to_integer()
}

fn text(s: &str) -> Value {
    Value::String(s.into())
}

/// `QString::fromLatin1(s.toLatin1())`: what a `QByteArray` field keeps of a string.
fn latin1(s: &str) -> String {
    from_latin1(&to_latin1(s))
}

/// One run as kept in the history (all texts technical and redacted).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncRunRecord {
    pub number: i32,
    pub trigger: SyncTrigger,
    /// Local time.
    pub started: Option<IsoDateTime>,
    pub finished: Option<IsoDateTime>,
    pub duration_ms: i64,
    pub outcome: SyncOutcome,
    /// `SyncReport::failure_code()`, "stalled", "files", "needs-confirmation", "conflicts"; ""
    /// for ok / cancelled.
    pub error_code: String,
    /// Technical, redacted ("" for ok).
    pub error_message: String,
    pub error_status: i32,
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
    pub phases: Vec<SyncPhaseTime>,
    pub stats: SyncStats,
    /// At most [`Self::MAX_ERRORS`], redacted.
    pub errors: Vec<SyncFileError>,
    /// At most [`Self::MAX_CONFLICTS`].
    pub conflict_paths: Vec<VaultPath>,
    /// Quiet runs folded into this record.
    pub repeats: i32,
    /// Start of the first folded run (repeats > 1).
    pub first_started: Option<IsoDateTime>,
}

impl Default for SyncRunRecord {
    fn default() -> Self {
        Self {
            number: 0,
            trigger: SyncTrigger::Unknown,
            started: None,
            finished: None,
            duration_ms: 0,
            outcome: SyncOutcome::Ok,
            error_code: String::new(),
            error_message: String::new(),
            error_status: 0,
            uploaded: 0,
            downloaded: 0,
            merged: 0,
            deleted_local: 0,
            deleted_remote: 0,
            conflicts: 0,
            file_errors: 0,
            skipped: 0,
            pending_deletions: 0,
            folders_created: 0,
            folders_deleted: 0,
            folders_moved: 0,
            folders_moved_here: 0,
            files_moved: 0,
            files_moved_here: 0,
            phases: Vec::new(),
            stats: SyncStats::default(),
            errors: Vec::new(),
            conflict_paths: Vec::new(),
            repeats: 1,
            first_started: None,
        }
    }
}

impl SyncRunRecord {
    pub const MAX_ERRORS: usize = 20;
    pub const MAX_CONFLICTS: usize = 20;

    pub fn from_report(report: &SyncReport, stalled: bool) -> Self {
        let mut r = SyncRunRecord {
            number: report.run_number,
            trigger: report.trigger,
            started: report.started,
            finished: report.finished,
            duration_ms: report.duration_ms,
            outcome: outcome_of(report, stalled),
            ..SyncRunRecord::default()
        };
        match r.outcome {
            SyncOutcome::Failed | SyncOutcome::Refused => {
                if stalled {
                    r.error_code = "stalled".into();
                    r.error_message = if report.failed() {
                        redact(report.failure_message())
                    } else {
                        "No answer or progress; the run was stopped".into()
                    };
                } else {
                    r.error_code = report.failure_code().into();
                    r.error_message = redact(report.failure_message());
                }
                r.error_status = report.remote_error.status;
            }
            SyncOutcome::NeedsConfirmation => {
                r.error_code = "needs-confirmation".into();
                r.error_message = format!(
                    "{} deletion(s) wait for confirmation",
                    report.pending_deletions.len()
                );
            }
            SyncOutcome::FileErrors => {
                let first = &report.errors[0];
                r.error_code = "files".into();
                r.error_message = redact(&format!("{}: {}", first.path, first.message));
                r.error_status = first.status;
            }
            SyncOutcome::Conflicts => r.error_code = "conflicts".into(),
            SyncOutcome::Ok | SyncOutcome::Cancelled => {}
        }
        r.uploaded = report.uploaded;
        r.downloaded = report.downloaded;
        r.merged = report.merged;
        r.deleted_local = report.deleted_local;
        r.deleted_remote = report.deleted_remote;
        r.conflicts = report.conflicts.len() as i32;
        r.file_errors = report.errors.len() as i32;
        r.skipped = report.skipped.len() as i32;
        r.pending_deletions = report.pending_deletions.len() as i32;
        r.folders_created = report.folders_created;
        r.folders_deleted = report.folders_deleted;
        r.folders_moved = report.folders_moved;
        r.folders_moved_here = report.folders_moved_here;
        r.files_moved = report.files_moved;
        r.files_moved_here = report.files_moved_here;
        r.phases = report.phases.clone();
        r.stats = report.stats.clone();
        r.errors = report
            .errors
            .iter()
            .take(Self::MAX_ERRORS)
            .map(|e| SyncFileError {
                message: redact(&e.message),
                ..e.clone()
            })
            .collect();
        r.conflict_paths = report
            .conflicts
            .iter()
            .take(Self::MAX_CONFLICTS)
            .cloned()
            .collect();
        r
    }

    /// Ok and nothing changed, skipped or failed.
    pub fn is_quiet(&self) -> bool {
        self.outcome == SyncOutcome::Ok
            && self.change_count() == 0
            && self.skipped == 0
            && self.file_errors == 0
            && self.pending_deletions == 0
            && self.conflicts == 0
    }

    /// Files and folders changed.
    pub fn change_count(&self) -> i32 {
        self.uploaded
            + self.downloaded
            + self.merged
            + self.deleted_local
            + self.deleted_remote
            + self.conflicts
            + self.folders_created
            + self.folders_deleted
            + self.folders_moved
            + self.folders_moved_here
            + self.files_moved
            + self.files_moved_here
    }

    pub fn to_json(&self) -> Object {
        let mut json = Object::new();
        json.insert("n", Value::Integer(self.number.into()));
        json.insert("trigger", text(sync_trigger_name(self.trigger)));
        json.insert("started", text(&time_text(self.started.as_ref())));
        json.insert("finished", text(&time_text(self.finished.as_ref())));
        json.insert("ms", Value::Integer(self.duration_ms));
        json.insert("outcome", text(sync_outcome_name(self.outcome)));
        for (key, v) in [
            ("up", self.uploaded),
            ("down", self.downloaded),
            ("merged", self.merged),
            ("delLocal", self.deleted_local),
            ("delRemote", self.deleted_remote),
            ("conflicts", self.conflicts),
            ("fileErrors", self.file_errors),
            ("skipped", self.skipped),
            ("pending", self.pending_deletions),
        ] {
            json.insert(key, Value::Integer(v.into()));
        }
        json.insert(
            "phases",
            Value::Array(
                self.phases
                    .iter()
                    .map(|p| Value::Object(phase_time_to_json(p)))
                    .collect(),
            ),
        );
        json.insert("stats", Value::Object(stats_to_json(&self.stats)));
        // Folder and move counts only when there were any (records of older versions have none).
        for (key, v) in [
            ("foldersNew", self.folders_created),
            ("foldersDel", self.folders_deleted),
            ("foldersMoved", self.folders_moved),
            ("foldersMovedHere", self.folders_moved_here),
            ("filesMoved", self.files_moved),
            ("filesMovedHere", self.files_moved_here),
        ] {
            if v > 0 {
                json.insert(key, Value::Integer(v.into()));
            }
        }
        if !self.error_code.is_empty() {
            json.insert("code", text(&self.error_code));
        }
        if !self.error_message.is_empty() {
            json.insert("message", text(&redact(&self.error_message)));
        }
        if self.error_status != 0 {
            json.insert("status", Value::Integer(self.error_status.into()));
        }
        if !self.errors.is_empty() {
            json.insert(
                "errors",
                Value::Array(
                    self.errors
                        .iter()
                        .map(|e| Value::Object(file_error_to_json(e)))
                        .collect(),
                ),
            );
        }
        if !self.conflict_paths.is_empty() {
            json.insert(
                "conflictPaths",
                Value::Array(self.conflict_paths.iter().map(|p| text(p)).collect()),
            );
        }
        if self.repeats > 1 {
            json.insert("repeats", Value::Integer(self.repeats.into()));
            json.insert(
                "firstStarted",
                text(&time_text(self.first_started.as_ref())),
            );
        }
        json
    }

    /// `None` for malformed records (they are skipped when loading).
    pub fn from_json(json: &Object) -> Option<SyncRunRecord> {
        let number = int_of(json, "n");
        let outcome = sync_outcome_from_name(&json.value("outcome").to_qstring());
        let started = time_from(json.value("started"));
        if number <= 0 || outcome.is_none() || started.is_none() {
            return None;
        }
        let mut r = SyncRunRecord {
            number,
            trigger: sync_trigger_from_name(&json.value("trigger").to_qstring())
                .unwrap_or(SyncTrigger::Unknown),
            started,
            finished: time_from(json.value("finished")),
            duration_ms: long_of(json, "ms").max(0),
            outcome: outcome?,
            error_code: json.value("code").to_qstring(),
            error_message: json.value("message").to_qstring(),
            error_status: int_of(json, "status"),
            uploaded: int_of(json, "up"),
            downloaded: int_of(json, "down"),
            merged: int_of(json, "merged"),
            deleted_local: int_of(json, "delLocal"),
            deleted_remote: int_of(json, "delRemote"),
            conflicts: int_of(json, "conflicts"),
            file_errors: int_of(json, "fileErrors"),
            skipped: int_of(json, "skipped"),
            pending_deletions: int_of(json, "pending"),
            folders_created: int_of(json, "foldersNew").max(0),
            folders_deleted: int_of(json, "foldersDel").max(0),
            folders_moved: int_of(json, "foldersMoved").max(0),
            folders_moved_here: int_of(json, "foldersMovedHere").max(0),
            files_moved: int_of(json, "filesMoved").max(0),
            files_moved_here: int_of(json, "filesMovedHere").max(0),
            ..SyncRunRecord::default()
        };
        let array = |key: &str| json.value(key).as_array().cloned().unwrap_or_default();
        let object = |v: &Value| v.as_object().cloned().unwrap_or_default();
        r.phases = array("phases")
            .iter()
            .filter_map(|v| phase_time_from_json(&object(v)))
            .collect();
        r.stats = stats_from_json(&object(json.value("stats")));
        for v in array("errors") {
            if r.errors.len() >= Self::MAX_ERRORS {
                break;
            }
            if let Some(e) = file_error_from_json(&object(&v)) {
                r.errors.push(e);
            }
        }
        for v in array("conflictPaths") {
            if let Some(s) = v.as_str()
                && r.conflict_paths.len() < Self::MAX_CONFLICTS
            {
                r.conflict_paths.push(s.to_owned());
            }
        }
        r.repeats = int_of(json, "repeats").max(1);
        if r.repeats > 1 {
            r.first_started = time_from(json.value("firstStarted"));
        }
        Some(r)
    }
}

pub fn phase_time_to_json(phase: &SyncPhaseTime) -> Object {
    let mut json = Object::new();
    json.insert("p", text(sync_phase_name(phase.phase)));
    json.insert("s", Value::Integer(phase.start_ms));
    json.insert("d", Value::Integer(phase.duration_ms));
    json.insert("i", Value::Integer(phase.items.into()));
    json.insert("b", Value::Integer(phase.bytes));
    json
}

pub fn phase_time_from_json(json: &Object) -> Option<SyncPhaseTime> {
    let phase = sync_phase_from_name(&json.value("p").to_qstring())?;
    Some(SyncPhaseTime {
        phase,
        start_ms: long_of(json, "s"),
        duration_ms: long_of(json, "d"),
        items: int_of(json, "i"),
        bytes: long_of(json, "b"),
    })
}

pub fn stats_to_json(stats: &SyncStats) -> Object {
    let mut methods = Object::new();
    for (method, count) in &stats.requests_by_method {
        methods.insert(latin1(method).as_str(), Value::Integer((*count).into()));
    }
    let slowest = stats
        .slowest
        .iter()
        .map(|r| {
            let mut o = Object::new();
            o.insert("m", text(&latin1(&r.method)));
            o.insert("p", text(&redact(&r.path)));
            o.insert("s", Value::Integer(r.status.into()));
            o.insert("ms", Value::Integer(r.ms));
            o.insert("b", Value::Integer(r.bytes));
            Value::Object(o)
        })
        .collect();
    let mut json = Object::new();
    for (key, v) in [
        ("requests", stats.requests),
        ("failed", stats.failed_requests),
        ("timeouts", stats.timeouts),
        ("retries", stats.precondition_retries),
        ("folders", stats.remote_folders),
        ("remoteFiles", stats.remote_files),
        ("localFiles", stats.local_files),
        ("tracked", stats.tracked_files),
        ("paths", stats.paths_checked),
    ] {
        json.insert(key, Value::Integer(v.into()));
    }
    json.insert("methods", Value::Object(methods));
    for (key, v) in [
        ("requestMs", stats.request_ms),
        ("sent", stats.bytes_sent),
        ("received", stats.bytes_received),
        ("listing", stats.listing_bytes),
        ("stall", stats.longest_stall_ms),
    ] {
        json.insert(key, Value::Integer(v));
    }
    json.insert("protocol", text(&latin1(&stats.protocol)));
    json.insert("slowest", Value::Array(slowest));
    json
}

pub fn stats_from_json(json: &Object) -> SyncStats {
    let mut st = SyncStats {
        requests: int_of(json, "requests"),
        failed_requests: int_of(json, "failed"),
        timeouts: int_of(json, "timeouts"),
        precondition_retries: int_of(json, "retries"),
        request_ms: long_of(json, "requestMs"),
        bytes_sent: long_of(json, "sent"),
        bytes_received: long_of(json, "received"),
        listing_bytes: long_of(json, "listing"),
        remote_folders: int_of(json, "folders"),
        remote_files: int_of(json, "remoteFiles"),
        local_files: int_of(json, "localFiles"),
        tracked_files: int_of(json, "tracked"),
        paths_checked: int_of(json, "paths"),
        longest_stall_ms: long_of(json, "stall"),
        protocol: latin1(&json.value("protocol").to_qstring()),
        ..SyncStats::default()
    };
    if let Some(methods) = json.value("methods").as_object() {
        for (key, v) in methods.iter() {
            // (QMap::insert: a key twice after toLatin1() — the last one wins.)
            st.requests_by_method
                .insert(latin1(key.as_str()), v.to_int());
        }
    }
    if let Some(slowest) = json.value("slowest").as_array() {
        for v in slowest {
            let o = v.as_object().cloned().unwrap_or_default();
            if !o.value("m").is_string() {
                continue;
            }
            st.slowest.push(SyncRequestTime {
                method: latin1(&o.value("m").to_qstring()),
                path: o.value("p").to_qstring(),
                status: int_of(&o, "s"),
                ms: long_of(&o, "ms"),
                bytes: long_of(&o, "b"),
            });
        }
    }
    st
}

pub fn file_error_to_json(error: &SyncFileError) -> Object {
    let mut json = Object::new();
    json.insert("path", text(&error.path));
    json.insert("message", text(&redact(&error.message)));
    json.insert("code", text(&error.code));
    if error.status != 0 {
        json.insert("status", Value::Integer(error.status.into()));
    }
    json
}

pub fn file_error_from_json(json: &Object) -> Option<SyncFileError> {
    if !json.value("path").is_string() {
        return None;
    }
    Some(SyncFileError {
        path: json.value("path").to_qstring(),
        message: json.value("message").to_qstring(),
        code: json.value("code").to_qstring(),
        status: int_of(json, "status"),
    })
}

/// The last runs, newest first, persisted in a `LocalStore` (owned; `None`: in memory only)
/// under the key "runs" (a JSON array).
#[derive(Debug)]
pub struct SyncHistory {
    store: Option<LocalStore>,
    capacity: usize,
    runs: Vec<SyncRunRecord>,
}

impl SyncHistory {
    pub const DEFAULT_CAPACITY: usize = 20;

    /// Loads the runs now.
    pub fn new(store: Option<LocalStore>, capacity: i32) -> Self {
        let capacity = capacity.max(1) as usize;
        let mut runs = Vec::new();
        if let Some(store) = &store
            && let Some(array) = store.get(RUNS_KEY).as_array()
        {
            for v in array {
                if let Some(r) = v.as_object().and_then(SyncRunRecord::from_json) {
                    runs.push(r);
                }
                if runs.len() >= capacity {
                    break;
                }
            }
        }
        Self {
            store,
            capacity,
            runs,
        }
    }

    /// Newest first.
    pub fn runs(&self) -> &[SyncRunRecord] {
        &self.runs
    }

    pub fn store(&self) -> Option<&LocalStore> {
        self.store.as_ref()
    }

    pub fn store_mut(&mut self) -> Option<&mut LocalStore> {
        self.store.as_mut()
    }

    pub fn run(&self, number: i32) -> Option<&SyncRunRecord> {
        self.runs.iter().find(|r| r.number == number)
    }

    /// Newest number + 1; 1 when empty.
    pub fn next_number(&self) -> i32 {
        self.runs.iter().map(|r| r.number).max().unwrap_or(0).max(0) + 1
    }

    /// Add a finished run (see [`Self::add`]).
    pub fn add_report(&mut self, report: &SyncReport, stalled: bool) {
        self.add(SyncRunRecord::from_report(report, stalled));
    }

    /// Add a finished run. A quiet run after a quiet newest record folds into it: repeats++,
    /// number / finished / trigger / phases / stats of the newest run, duration the longest,
    /// first_started kept. Written to the store (its own debounce).
    pub fn add(&mut self, record: SyncRunRecord) {
        if record.is_quiet() && self.runs.first().is_some_and(SyncRunRecord::is_quiet) {
            let previous = &self.runs[0];
            let mut folded = record.clone();
            folded.repeats = previous.repeats + record.repeats;
            folded.first_started = if previous.repeats > 1 && previous.first_started.is_some() {
                previous.first_started
            } else {
                previous.started
            };
            folded.duration_ms = previous.duration_ms.max(record.duration_ms);
            self.runs[0] = folded;
        } else {
            self.runs.insert(0, record);
            self.runs.truncate(self.capacity);
        }
        self.save();
    }

    /// Forget every run; `false` when there was none (nothing changed).
    pub fn clear(&mut self) -> bool {
        if self.runs.is_empty() {
            return false;
        }
        self.runs.clear();
        self.save();
        true
    }

    fn save(&mut self) {
        let array = self
            .runs
            .iter()
            .map(|r| Value::Object(r.to_json()))
            .collect();
        if let Some(store) = &mut self.store {
            store.set(RUNS_KEY, Value::Array(array));
        }
    }
}
