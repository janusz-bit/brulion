//! Diagnostics & Event Log subsystem backed by [`brulion_log`] and [`brulion_app_diag`].
//!
//! Captures structured diagnostic entries from Rust's `log` facade and the frontend shell into a
//! redacted ring buffer plus owner-only rotating log files (`brulion.log` / `brulion.log.1`), and
//! exposes filtering, detailed-mode toggling, clearing, and redacted export to `LogsView`.

#![forbid(unsafe_code)]

use std::fs::{self, File, OpenOptions};
use std::io::Write;
#[cfg(unix)]
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use brulion_app_diag::controller::{DETAILED_FILE_BYTES, NORMAL_FILE_BYTES};
use brulion_app_diag::export::{
    DEFAULT_CLIPBOARD_CAP_BYTES, ExportInfo, LocalTime, cap_for_clipboard, export_header,
    suggested_file_name,
};
use brulion_app_diag::model::DEFAULT_EARLIER_MAX;
use brulion_log::{
    EXPORT_MAX_BYTES, Entry, Level, LogFileName, LogFiles, Logger, LoggerOptions, Verbosity,
    category_group, category_groups, format_time,
};
use jiff::tz::TimeZone;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, Runtime, State};

use crate::paths::{load_desktop_config, save_desktop_config, vault_state_path};

// ---------------------------------------------------------------------------
// OS rotating file backend implementing `brulion_log::LogFiles`
// ---------------------------------------------------------------------------

#[derive(Debug)]
pub struct OsLogFiles {
    dir: PathBuf,
    current: Option<File>,
}

impl OsLogFiles {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir, current: None }
    }

    pub fn directory(&self) -> &Path {
        &self.dir
    }

    fn path_for(&self, file: LogFileName) -> PathBuf {
        self.dir.join(file.name())
    }
}

impl LogFiles for OsLogFiles {
    fn make_folder(&mut self) -> Result<(), String> {
        fs::create_dir_all(&self.dir).map_err(|e| e.to_string())?;
        #[cfg(unix)]
        {
            let _ = fs::set_permissions(&self.dir, fs::Permissions::from_mode(0o700));
        }
        Ok(())
    }

    fn open(&mut self, truncate: bool) -> Result<(), String> {
        self.current = None;
        let path = self.path_for(LogFileName::Current);
        let mut opts = OpenOptions::new();
        opts.create(true).write(true);
        if truncate {
            opts.truncate(true);
        } else {
            opts.append(true);
        }
        #[cfg(unix)]
        opts.mode(0o600);
        let file = opts.open(&path).map_err(|e| e.to_string())?;
        #[cfg(unix)]
        {
            let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o600));
        }
        self.current = Some(file);
        Ok(())
    }

    fn close(&mut self) {
        self.current = None;
    }

    fn is_open(&self) -> bool {
        self.current.is_some()
    }

    fn size(&self) -> u64 {
        self.current
            .as_ref()
            .and_then(|f| f.metadata().ok())
            .map(|m| m.len())
            .or_else(|| {
                fs::metadata(self.path_for(LogFileName::Current))
                    .ok()
                    .map(|m| m.len())
            })
            .unwrap_or(0)
    }

    fn write(&mut self, data: &[u8]) -> Result<(), String> {
        let Some(file) = self.current.as_mut() else {
            return Err("log file is not open".to_owned());
        };
        file.write_all(data)
            .and_then(|()| file.flush())
            .map_err(|e| e.to_string())
    }

    fn remove(&mut self, file: LogFileName) {
        let _ = fs::remove_file(self.path_for(file));
    }

    fn rename_current_to_rotated(&mut self) {
        self.current = None;
        let cur = self.path_for(LogFileName::Current);
        let rot = self.path_for(LogFileName::Rotated);
        let _ = fs::remove_file(&rot);
        let _ = fs::rename(&cur, &rot);
    }

    fn exists(&self, file: LogFileName) -> bool {
        self.path_for(file).exists()
    }

    fn read(&self, file: LogFileName) -> Option<Vec<u8>> {
        fs::read(self.path_for(file)).ok()
    }
}

// ---------------------------------------------------------------------------
// Global diagnostic logger state (shared between `log::Log` & Tauri commands)
// ---------------------------------------------------------------------------

struct DiagState {
    logger: Logger<OsLogFiles>,
    verbosity: Verbosity,
    log_dir: Option<PathBuf>,
    state_path: Option<PathBuf>,
}

static GLOBAL_DIAG: OnceLock<Mutex<DiagState>> = OnceLock::new();

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

fn local_tz() -> TimeZone {
    TimeZone::system()
}

fn platform_device_label() -> String {
    format!("{} {}", std::env::consts::OS, std::env::consts::ARCH)
}

fn map_rust_target_to_category(target: &str) -> String {
    let lower = target.to_ascii_lowercase();
    if lower.contains("sync") {
        "brulion.sync".to_owned()
    } else if lower.contains("http") || lower.contains("reqwest") || lower.contains("net") {
        "brulion.net".to_owned()
    } else if lower.contains("vault") || lower.contains("watch") {
        "brulion.vault".to_owned()
    } else if lower.contains("index") || lower.contains("semantic") {
        "brulion.index".to_owned()
    } else if lower.contains("reminder") || lower.contains("notify") {
        "brulion.reminders".to_owned()
    } else if lower.contains("io_publish")
        || lower.contains("cloud_import")
        || lower.contains("clipper")
    {
        "brulion.io".to_owned()
    } else if lower.starts_with("brulion") {
        "brulion.app".to_owned()
    } else {
        "system".to_owned()
    }
}

fn level_name(level: Level) -> &'static str {
    match level {
        Level::Debug => "debug",
        Level::Info => "info",
        Level::Warning => "warning",
        Level::Error => "error",
        Level::Fatal => "fatal",
    }
}

fn parse_level(raw: &str) -> Level {
    match raw.trim().to_ascii_lowercase().as_str() {
        "debug" | "trace" => Level::Debug,
        "warn" | "warning" => Level::Warning,
        "error" | "err" => Level::Error,
        "fatal" | "critical" => Level::Fatal,
        _ => Level::Info,
    }
}

fn normalize_category_input(raw: &str) -> String {
    let trimmed = raw.trim().to_ascii_lowercase();
    match trimmed.as_str() {
        "sync" => "brulion.sync".to_owned(),
        "net" => "brulion.net".to_owned(),
        "vault" => "brulion.vault".to_owned(),
        "index" => "brulion.index".to_owned(),
        "reminders" => "brulion.reminders".to_owned(),
        "io" => "brulion.io".to_owned(),
        "app" => "brulion.app".to_owned(),
        "system" => "system".to_owned(),
        other if !other.is_empty() => other.to_owned(),
        _ => "brulion.app".to_owned(),
    }
}

/// The options of the app's event log ("detailed" keeps bigger files).
fn logger_options(detailed: bool) -> LoggerOptions {
    LoggerOptions {
        capacity: 5000,
        max_file_bytes: max_file_bytes(detailed),
        session_info: format!(
            "Brulion {} ({})",
            env!("CARGO_PKG_VERSION"),
            platform_device_label()
        ),
        pid: i64::from(std::process::id()),
        zone: local_tz(),
        ..LoggerOptions::default()
    }
}

fn max_file_bytes(detailed: bool) -> i64 {
    if detailed {
        DETAILED_FILE_BYTES
    } else {
        NORMAL_FILE_BYTES
    }
}

fn verbosity_of(detailed: bool) -> Verbosity {
    if detailed {
        Verbosity::Detailed
    } else {
        Verbosity::Normal
    }
}

/// Appends what `from` recorded after its own session start line to `to`, at the times it was
/// recorded: the messages are redacted already, repeats collapse again as they did (spread
/// evenly between the first and the last time, so no gap is wider than one of the originals).
fn carry_over(from: &Logger<OsLogFiles>, to: &mut Logger<OsLogFiles>) {
    let mut entries = from.entries(0);
    if entries
        .first()
        .is_some_and(|e| e.message.starts_with(SESSION_START_PREFIX))
    {
        entries.remove(0);
    }
    for e in entries {
        to.append_redacted(e.level, &e.category, &e.message, e.time);
        let repeats = i64::from(e.repeat.max(1) - 1);
        let span = (e.last_time - e.time).max(0);
        for k in 1..=repeats {
            to.append_redacted(
                e.level,
                &e.category,
                &e.message,
                e.time + span * k / repeats,
            );
        }
    }
}

const SESSION_START_PREFIX: &str = "=== session start";

impl DiagState {
    /// The log before `setup` knows the profile's folders: in memory, normal detail. The first
    /// record of a run — often a `log` line of a plugin or of the start-up — creates it.
    fn in_memory(options: LoggerOptions, now: i64) -> Self {
        DiagState {
            logger: Logger::new(options, None, now),
            verbosity: Verbosity::Normal,
            log_dir: None,
            state_path: None,
        }
    }

    /// What `setup` learns from the profile: the log's folder, `shell-state.json` and whether
    /// "detailed" was chosen there. The first folder given gets a logger with files that starts
    /// when the in-memory one started (its session start line names that time) and takes over
    /// what that one held, so `brulion.log` has the whole session; a later folder is ignored.
    fn attach(
        &mut self,
        options: LoggerOptions,
        log_dir: Option<PathBuf>,
        state_path: Option<PathBuf>,
        detailed: bool,
    ) {
        self.verbosity = verbosity_of(detailed);
        if state_path.is_some() {
            self.state_path = state_path;
        }
        if let (None, Some(dir)) = (&self.log_dir, log_dir) {
            let options = LoggerOptions {
                max_file_bytes: max_file_bytes(detailed),
                ..options
            };
            let mut logger = Logger::new(
                options,
                Some(OsLogFiles::new(dir.clone())),
                self.logger.session_start(),
            );
            for warning in logger.take_warnings() {
                eprintln!("{warning}");
            }
            if logger.has_file() {
                carry_over(&self.logger, &mut logger);
                logger.flush();
                self.logger = logger;
                self.log_dir = Some(dir);
            }
        }
        self.logger.set_max_file_bytes(max_file_bytes(detailed));
    }

    /// Records one message at `now` (debug lines only in detailed mode).
    fn record(&mut self, category: &str, level: Level, message: &str, now: i64) {
        if level == Level::Debug && self.verbosity != Verbosity::Detailed {
            return;
        }
        let cat = normalize_category_input(category);
        self.logger.append(level, &cat, message, now);
    }

    /// Switches "detailed" and saves the choice to `shell-state.json`, when known.
    fn set_detailed(&mut self, enabled: bool) {
        self.verbosity = verbosity_of(enabled);
        self.logger.set_max_file_bytes(max_file_bytes(enabled));
        if let Some(ref sp) = self.state_path {
            let mut cfg = load_desktop_config(sp);
            cfg.detailed_log = enabled;
            let _ = save_desktop_config(sp, &cfg);
        }
    }
}

/// Gives the global diagnostics logger the profile's log folder, `shell-state.json` and the
/// saved "detailed" choice (called once during Tauri setup). The logger exists before that: the
/// first `log` call of the process (even one filtered out — `StderrLogger::enabled` asks for the
/// verbosity) creates it in memory, so what it recorded until now goes into the file too.
pub fn init_global(log_dir: Option<PathBuf>, state_path: Option<PathBuf>, detailed: bool) {
    let mut state = global_state().lock().unwrap_or_else(|e| e.into_inner());
    state.attach(logger_options(detailed), log_dir, state_path, detailed);
}

fn global_state() -> &'static Mutex<DiagState> {
    GLOBAL_DIAG.get_or_init(|| Mutex::new(DiagState::in_memory(logger_options(false), now_ms())))
}

/// Records a Rust `log::Record` into the global redacted diagnostics buffer.
pub fn record_rust_log(level: log::Level, target: &str, message: &str) {
    let mapped = match level {
        log::Level::Error => Level::Error,
        log::Level::Warn => Level::Warning,
        log::Level::Info => Level::Info,
        log::Level::Debug | log::Level::Trace => Level::Debug,
    };
    let category = map_rust_target_to_category(target);
    record_event(&category, mapped, message);
}

/// Records a structured event directly into the global diagnostics buffer.
pub fn record_event(category: &str, level: Level, message: &str) {
    let Ok(mut state) = global_state().try_lock() else {
        return;
    };
    state.record(category, level, message, now_ms());
}

// ---------------------------------------------------------------------------
// IPC DTOs
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiagLogEntryDto {
    pub seq: u64,
    pub timestamp: String,
    pub time_ms: i64,
    pub level: String,
    pub category: String,
    pub group: String,
    pub message: String,
    pub repeat: i32,
    pub earlier: bool,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiagGetLogsRequest {
    #[serde(default)]
    pub category: Option<String>,
    #[serde(default)]
    pub min_level: Option<String>,
    #[serde(default)]
    pub search: Option<String>,
    #[serde(default)]
    pub include_earlier: bool,
    #[serde(default)]
    pub limit: Option<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiagLogsSnapshotDto {
    pub entries: Vec<DiagLogEntryDto>,
    pub problem_count: i32,
    pub total_count: usize,
    pub has_earlier: bool,
    pub detailed: bool,
    pub log_dir: String,
    pub categories: Vec<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiagExportRequest {
    #[serde(default)]
    pub destination_path: Option<String>,
    #[serde(default)]
    pub for_clipboard: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiagExportResultDto {
    pub ok: bool,
    pub text: String,
    pub file_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub saved_path: Option<String>,
    pub truncated: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiagLogEventRequest {
    pub category: String,
    pub level: String,
    pub message: String,
}

/// Managed Tauri state handle (lightweight marker pointing to `GLOBAL_DIAG`).
#[derive(Debug, Default)]
pub struct DiagnosticsRuntime;

fn entry_to_dto(entry: &Entry, zone: &TimeZone, earlier: bool) -> DiagLogEntryDto {
    DiagLogEntryDto {
        seq: entry.seq,
        timestamp: format_time(entry.time, zone),
        time_ms: entry.time,
        level: level_name(entry.level).to_owned(),
        category: entry.category.clone(),
        group: category_group(&entry.category).to_owned(),
        message: entry.message.clone(),
        repeat: entry.repeat,
        earlier,
    }
}

fn filter_entries(
    entries: Vec<(Entry, bool)>,
    req: &DiagGetLogsRequest,
    zone: &TimeZone,
) -> Vec<DiagLogEntryDto> {
    let cat_filter = req
        .category
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("all"))
        .map(str::to_ascii_lowercase);
    let min_level = req
        .min_level
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("all"))
        .map(parse_level);
    let search_q = req
        .search
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_ascii_lowercase);
    let limit = req.limit.unwrap_or(500).clamp(1, 5000);

    let mut out: Vec<DiagLogEntryDto> = entries
        .into_iter()
        .filter(|(entry, _)| {
            if let Some(min) = min_level
                && entry.level < min
            {
                return false;
            }
            if let Some(ref cat) = cat_filter {
                let grp = category_group(&entry.category);
                if grp != cat && !entry.category.eq_ignore_ascii_case(cat) {
                    return false;
                }
            }
            if let Some(ref q) = search_q {
                let hay_msg = entry.message.to_ascii_lowercase();
                let hay_cat = entry.category.to_ascii_lowercase();
                if !hay_msg.contains(q) && !hay_cat.contains(q) {
                    return false;
                }
            }
            true
        })
        .map(|(entry, earlier)| entry_to_dto(&entry, zone, earlier))
        .collect();

    if out.len() > limit {
        let keep_from = out.len() - limit;
        out.drain(..keep_from);
    }
    out
}

pub fn set_detailed_verbosity(enabled: bool) {
    let mut state = global_state().lock().unwrap_or_else(|e| e.into_inner());
    state.set_detailed(enabled);
}

pub fn is_detailed_verbosity() -> bool {
    let state = global_state().lock().unwrap_or_else(|e| e.into_inner());
    state.verbosity == Verbosity::Detailed
}

// ---------------------------------------------------------------------------
// Tauri Commands
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn diag_get_logs(
    _rt: State<'_, DiagnosticsRuntime>,
    request: Option<DiagGetLogsRequest>,
) -> Result<DiagLogsSnapshotDto, String> {
    let req = request.unwrap_or_default();
    let mut state = global_state().lock().unwrap_or_else(|e| e.into_inner());
    let now = now_ms();
    state.logger.tick(now);

    let mut combined: Vec<(Entry, bool)> = Vec::new();
    if req.include_earlier {
        for e in state.logger.earlier_entries(DEFAULT_EARLIER_MAX) {
            combined.push((e, true));
        }
    }
    for e in state.logger.entries(0) {
        combined.push((e, false));
    }

    let total_count = combined.len();
    let zone = local_tz();
    let entries = filter_entries(combined, &req, &zone);
    let log_dir = state
        .log_dir
        .as_ref()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default();

    Ok(DiagLogsSnapshotDto {
        entries,
        problem_count: state.logger.problem_count(),
        total_count,
        has_earlier: state.logger.has_earlier_entries(),
        detailed: state.verbosity == Verbosity::Detailed,
        log_dir,
        categories: category_groups().iter().map(|s| (*s).to_owned()).collect(),
    })
}

#[tauri::command]
pub fn diag_set_detailed<R: Runtime>(
    app: AppHandle<R>,
    enabled: bool,
) -> Result<DiagLogsSnapshotDto, String> {
    set_detailed_verbosity(enabled);
    if let Ok(dir) = app
        .path()
        .app_config_dir()
        .or_else(|_| app.path().app_data_dir())
    {
        let sp = vault_state_path(&dir);
        let mut cfg = load_desktop_config(&sp);
        cfg.detailed_log = enabled;
        let _ = save_desktop_config(&sp, &cfg);
    }
    record_event(
        "brulion.app",
        Level::Info,
        if enabled {
            "Detailed event logging enabled"
        } else {
            "Detailed event logging disabled"
        },
    );
    diag_get_logs(app.state::<DiagnosticsRuntime>(), None)
}

#[tauri::command]
pub fn diag_clear_logs(rt: State<'_, DiagnosticsRuntime>) -> Result<DiagLogsSnapshotDto, String> {
    {
        let mut state = global_state().lock().unwrap_or_else(|e| e.into_inner());
        state.logger.clear(now_ms());
    }
    diag_get_logs(rt, None)
}

#[tauri::command]
pub fn diag_export_logs(
    _rt: State<'_, DiagnosticsRuntime>,
    request: Option<DiagExportRequest>,
) -> Result<DiagExportResultDto, String> {
    let req = request.unwrap_or_default();
    let now = now_ms();
    let zone = local_tz();
    let local = LocalTime::from_timestamp_ms(now, &zone);
    let file_name = suggested_file_name(local.date_time);

    let mut state = global_state().lock().unwrap_or_else(|e| e.into_inner());
    state.logger.tick(now);
    let header_lines = export_header(&ExportInfo {
        version: env!("CARGO_PKG_VERSION").to_owned(),
        device: platform_device_label(),
        qt_version: String::new(),
        created: local,
        detailed: state.verbosity == Verbosity::Detailed,
        recent_syncs: Vec::new(),
    });
    let header_refs: Vec<&str> = header_lines.iter().map(String::as_str).collect();
    let full_text = state.logger.export_text(&header_refs, EXPORT_MAX_BYTES);
    drop(state);

    let (text, truncated) = if req.for_clipboard {
        let capped = cap_for_clipboard(&full_text, DEFAULT_CLIPBOARD_CAP_BYTES);
        let was_capped = capped.len() < full_text.len();
        (capped, was_capped)
    } else {
        (full_text, false)
    };

    let saved_path = if let Some(dest) = req
        .destination_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let dest_path = PathBuf::from(dest);
        let final_path = if dest_path.is_dir() {
            dest_path.join(&file_name)
        } else {
            dest_path
        };
        if let Some(parent) = final_path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        fs::write(&final_path, text.as_bytes())
            .map_err(|e| format!("Could not write event log: {e}"))?;
        Some(final_path.to_string_lossy().into_owned())
    } else {
        None
    };

    Ok(DiagExportResultDto {
        ok: true,
        text,
        file_name,
        saved_path,
        truncated,
    })
}

#[tauri::command]
pub fn diag_log_event(
    _rt: State<'_, DiagnosticsRuntime>,
    request: DiagLogEventRequest,
) -> Result<(), String> {
    let msg = request.message.trim();
    if msg.is_empty() {
        return Ok(());
    }
    record_event(&request.category, parse_level(&request.level), msg);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paths::{PersistedDesktopConfig, StartupShellState};

    /// `shell-state.json` in `dir` with "detailed" chosen, as the app saved it in an earlier run.
    fn state_file_with_detailed(dir: &Path) -> PathBuf {
        let state_path = vault_state_path(dir);
        let cfg = PersistedDesktopConfig {
            detailed_log: true,
            ..PersistedDesktopConfig::default()
        };
        save_desktop_config(&state_path, &cfg).unwrap();
        state_path
    }

    /// The only test of the process-wide logger (`GLOBAL_DIAG`): what `lib.rs` does at start —
    /// a `log` record arrives before `setup` calls `init_global` with the folder.
    #[test]
    fn init_global_after_an_earlier_record_writes_the_file_and_honours_detailed() {
        let tmp = tempfile::tempdir().unwrap();
        let state_path = state_file_with_detailed(tmp.path());
        let log_dir = tmp.path().join("logs");

        record_rust_log(
            log::Level::Info,
            "brulion_lib::startup",
            "startup: index: zażółć gęślą jaźń ąćęłńóśźż",
        );
        assert!(!log_dir.exists(), "no folder before init_global");

        let startup = StartupShellState::load(Some(&state_path));
        init_global(
            Some(log_dir.clone()),
            Some(state_path.clone()),
            startup.desktop.detailed_log,
        );
        assert!(is_detailed_verbosity(), "detailed from shell-state.json");
        record_event("brulion.vault", Level::Debug, "po starcie: źdźbło (debug)");
        record_event("brulion.sync", Level::Error, "błąd synchronizacji: łódź");
        global_state().lock().unwrap().logger.flush();

        let text = fs::read_to_string(log_dir.join("brulion.log")).expect("brulion.log exists");
        let start = text
            .find("=== session start: Brulion")
            .expect("session start line");
        let before = text
            .find("startup: index: zażółć gęślą jaźń ąćęłńóśźż")
            .expect("the record logged before init_global");
        let debug = text
            .find("po starcie: źdźbło (debug)")
            .expect("a debug line: detailed is on");
        let error = text
            .find("błąd synchronizacji: łódź")
            .expect("a later error");
        assert!(start < before && before < debug && debug < error, "{text}");
        assert_eq!(text.matches("=== session start").count(), 1, "{text}");

        // The state path is known: switching "detailed" off is saved to shell-state.json.
        set_detailed_verbosity(false);
        assert!(!load_desktop_config(&state_path).detailed_log);
        let snapshot_dir = global_state()
            .lock()
            .unwrap()
            .log_dir
            .clone()
            .expect("the dialog's folder");
        assert_eq!(snapshot_dir, log_dir);
    }

    #[test]
    fn os_log_files_writes_rotates_and_filters_redacted_entries() {
        let tmp = tempfile::tempdir().unwrap();
        let files = OsLogFiles::new(tmp.path().join("logs"));
        let zone = TimeZone::UTC;
        let opts = LoggerOptions {
            capacity: 100,
            max_file_bytes: 16 * 1024,
            session_info: "Brulion test".to_owned(),
            pid: 42,
            zone: zone.clone(),
            ..LoggerOptions::default()
        };
        let mut logger = Logger::new(opts, Some(files), 1_700_000_000_000);
        logger.append(
            Level::Warning,
            "brulion.sync",
            "Authorization: Bearer super_secret_token_999 failed",
            1_700_000_001_000,
        );
        logger.append(
            Level::Error,
            "brulion.io",
            "CSV parse failed on row 3",
            1_700_000_002_000,
        );
        logger.flush();

        let entries: Vec<(Entry, bool)> =
            logger.entries(0).into_iter().map(|e| (e, false)).collect();
        let sync_only = filter_entries(
            entries.clone(),
            &DiagGetLogsRequest {
                category: Some("sync".to_owned()),
                min_level: Some("warning".to_owned()),
                ..Default::default()
            },
            &zone,
        );
        assert_eq!(sync_only.len(), 1);
        assert_eq!(sync_only[0].group, "sync");
        assert!(
            !sync_only[0].message.contains("super_secret_token_999"),
            "secret must be redacted: {}",
            sync_only[0].message
        );

        let header = export_header(&ExportInfo {
            version: "0.43.0".to_owned(),
            device: "linux x86_64".to_owned(),
            qt_version: String::new(),
            created: LocalTime::from_timestamp_ms(1_700_000_002_000, &zone),
            detailed: false,
            recent_syncs: Vec::new(),
        });
        let header_refs: Vec<&str> = header.iter().map(String::as_str).collect();
        let exported = logger.export_text(&header_refs, EXPORT_MAX_BYTES);
        assert!(exported.contains("Brulion"));
        assert!(exported.contains("CSV parse failed"));
        assert!(!exported.contains("super_secret_token_999"));
    }

    const T0: i64 = 1_700_000_000_000;

    fn test_options() -> LoggerOptions {
        LoggerOptions {
            capacity: 100,
            session_info: "Brulion test (linux x86_64)".to_owned(),
            pid: 4242,
            zone: TimeZone::UTC,
            ..LoggerOptions::default()
        }
    }

    fn read_log(dir: &Path) -> String {
        fs::read_to_string(dir.join("brulion.log")).expect("brulion.log exists")
    }

    /// Byte offsets of `needles` in `text`, which must come in this order.
    fn assert_in_order(text: &str, needles: &[&str]) {
        let mut from = 0;
        for needle in needles {
            let at = text[from..]
                .find(needle)
                .unwrap_or_else(|| panic!("{needle:?} after byte {from} in:\n{text}"));
            from += at + needle.len();
        }
    }

    #[test]
    fn attach_writes_what_was_logged_before_and_after_with_the_saved_detailed_choice() {
        let tmp = tempfile::tempdir().unwrap();
        let log_dir = tmp.path().join("logs");
        let mut state = DiagState::in_memory(test_options(), T0);
        state.record("app", Level::Info, "przed folderem: ąćęłńóśźż", T0 + 10);
        state.record(
            "sync",
            Level::Warning,
            "odmowa: Bearer tajny_token_123 odrzucony",
            T0 + 20,
        );
        for t in [30, 40, 50] {
            state.record("vault", Level::Info, "powtórka: żółw", T0 + t);
        }
        state.record("app", Level::Debug, "debug przed: pominięty", T0 + 60);
        assert!(!log_dir.exists());

        let state_path = state_file_with_detailed(tmp.path());
        let detailed = StartupShellState::load(Some(&state_path))
            .desktop
            .detailed_log;
        assert!(detailed);
        state.attach(
            test_options(),
            Some(log_dir.clone()),
            Some(state_path.clone()),
            detailed,
        );

        assert_eq!(state.log_dir.as_deref(), Some(log_dir.as_path()));
        assert_eq!(state.state_path.as_deref(), Some(state_path.as_path()));
        assert_eq!(state.verbosity, Verbosity::Detailed);
        assert_eq!(state.logger.max_file_bytes(), DETAILED_FILE_BYTES);
        assert!(state.logger.has_file());
        assert_eq!(
            state.logger.session_start(),
            T0,
            "the session started in memory"
        );
        assert_eq!(state.logger.problem_count(), 1);
        let repeated = state
            .logger
            .entries(0)
            .into_iter()
            .find(|e| e.message == "powtórka: żółw")
            .expect("the repeated line");
        assert_eq!((repeated.repeat, repeated.last_time), (3, T0 + 50));

        // What was in memory is on disk at once, before anything else is logged.
        let text = read_log(&log_dir);
        assert_in_order(
            &text,
            &[
                "=== session start: Brulion test (linux x86_64), pid 4242, UTC+00:00 ===",
                "przed folderem: ąćęłńóśźż",
                "odrzucony",
                "powtórka: żółw",
            ],
        );
        assert!(text.starts_with("2023-11-14 22:13:20.000\tI\tbrulion.app\t=== session start"));
        assert!(!text.contains("tajny_token_123"), "{text}");
        assert!(!text.contains("debug przed"), "{text}");
        assert_eq!(text.matches("=== session start").count(), 1, "{text}");

        // Later lines follow, debug ones too ("detailed" from shell-state.json).
        state.record("vault", Level::Debug, "po folderze: źdźbło", T0 + 100);
        state.record("io", Level::Error, "eksport nieudany: łódź", T0 + 200);
        let text = read_log(&log_dir);
        assert_in_order(
            &text,
            &[
                "powtórka: żółw",
                "(previous message repeated 2 more times)",
                "D\tbrulion.vault\tpo folderze: źdźbło",
                "E\tbrulion.io\teksport nieudany: łódź",
            ],
        );

        // The state path is known: the choice is saved where it was read from.
        state.set_detailed(false);
        assert_eq!(state.verbosity, Verbosity::Normal);
        assert_eq!(state.logger.max_file_bytes(), NORMAL_FILE_BYTES);
        assert!(!load_desktop_config(&state_path).detailed_log);
    }

    #[test]
    fn a_second_attach_keeps_the_first_folder_and_session() {
        let tmp = tempfile::tempdir().unwrap();
        let first = tmp.path().join("logs");
        let second = tmp.path().join("other");
        let mut state = DiagState::in_memory(test_options(), T0);
        state.attach(test_options(), Some(first.clone()), None, false);
        state.record("app", Level::Info, "pierwszy", T0 + 1);
        state.attach(test_options(), Some(second.clone()), None, true);
        state.record("app", Level::Warning, "drugi: ę", T0 + 2);

        assert_eq!(state.log_dir.as_deref(), Some(first.as_path()));
        assert!(!second.exists());
        assert_eq!(state.verbosity, Verbosity::Detailed);
        let text = read_log(&first);
        assert_eq!(text.matches("=== session start").count(), 1, "{text}");
        assert_in_order(&text, &["=== session start", "pierwszy", "drugi: ę"]);
    }

    #[test]
    fn records_carried_over_are_not_earlier_sessions() {
        let tmp = tempfile::tempdir().unwrap();
        let log_dir = tmp.path().join("logs");
        {
            let mut previous =
                Logger::new(test_options(), Some(OsLogFiles::new(log_dir.clone())), T0);
            previous.append(Level::Info, "brulion.app", "poprzednia sesja: ś", T0 + 5);
            previous.flush();
        }
        let now = T0 + 60_000;
        let mut state = DiagState::in_memory(test_options(), now);
        state.record("app", Level::Info, "ta sesja przed folderem: ń", now + 1);
        state.attach(test_options(), Some(log_dir.clone()), None, false);

        assert!(state.logger.has_earlier_entries());
        let earlier: Vec<String> = state
            .logger
            .earlier_entries(100)
            .into_iter()
            .map(|e| e.message)
            .collect();
        assert!(
            earlier.iter().any(|m| m == "poprzednia sesja: ś"),
            "{earlier:?}"
        );
        assert!(
            !earlier.iter().any(|m| m.contains("ta sesja")),
            "{earlier:?}"
        );
        let current: Vec<String> = state
            .logger
            .entries(0)
            .into_iter()
            .map(|e| e.message)
            .collect();
        assert!(current[0].starts_with("=== session start"), "{current:?}");
        assert!(current[1].starts_with("Previous session"), "{current:?}");
        assert_eq!(current[2], "ta sesja przed folderem: ń");
        assert_in_order(
            &read_log(&log_dir),
            &[
                "poprzednia sesja: ś",
                "=== session start",
                "ta sesja przed folderem: ń",
            ],
        );
    }

    #[test]
    fn a_folder_that_cannot_be_made_leaves_the_log_in_memory() {
        let tmp = tempfile::tempdir().unwrap();
        let blocker = tmp.path().join("plik");
        fs::write(&blocker, "nie folder").unwrap();
        let mut state = DiagState::in_memory(test_options(), T0);
        state.record("app", Level::Info, "w pamięci: ż", T0 + 1);
        state.attach(test_options(), Some(blocker.join("logs")), None, true);

        assert!(state.log_dir.is_none());
        assert!(!state.logger.has_file());
        assert_eq!(state.verbosity, Verbosity::Detailed);
        assert!(
            state
                .logger
                .entries(0)
                .iter()
                .any(|e| e.message == "w pamięci: ż")
        );
    }
}
