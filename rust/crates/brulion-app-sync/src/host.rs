//! Narrow host traits and shared runtime helpers (docs/RUST.md R7): no Qt, no async runtime, no
//! OS I/O inside this crate. The host lends the event loop and timers ([`SyncRuntime`]), off-thread
//! work for PBKDF2 key derivation ([`BackgroundRunner`]), settings ([`SettingsStore`]), secret
//! files ([`SecretStore`]), device folders ([`FolderOpener`]), and platform queries
//! ([`SyncPlatform`]).

use std::any::Any;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::io::Write;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use brulion_dates::{Date, DateSpec, Time, format_human, ui_locale_or};
use brulion_qt::{IsoDateTime, IsoZone, clean_path, from_utf8};
use brulion_qurl::Url;
use brulion_sync::{FolderStorage, Post, SchedulerTimers, StoreLocker, SyncTime, Task};
use brulion_vault::fs::{Replaced, VaultFs};
use brulion_vault::{ChangeSource, Vault, change_source_name};

// -------------------------------------------------------------------------------------------------
// Runtime (event loop, timers, clocks)

/// What the controllers need from the host's event loop, timers and clocks.
///
/// Everything runs on the controller's thread (R7); callbacks registered here are invoked on that
/// same thread, never synchronously inside `post` or `start_timer`.
pub trait SyncRuntime {
    /// Schedules `task` to run on the host's event loop, never synchronously inside `post`.
    fn post(&self, task: Task);
    /// Runs `callback` once after `delay_ms`; returns a positive handle for [`Self::cancel_timer`].
    fn start_timer(&self, delay_ms: i64, callback: Box<dyn FnOnce()>) -> i32;
    /// Cancels a pending timer handle (0 or unknown/fired handles are ignored).
    fn cancel_timer(&self, handle: i32);
    /// Current wall-clock time (local fields and UTC ms since epoch).
    fn now(&self) -> SyncTime;
    /// Monotonic clock in milliseconds (durations, timeouts, request timings).
    fn monotonic_ms(&self) -> i64;

    /// Converts UTC milliseconds since epoch to local wall-clock fields.
    ///
    /// Default: treats local time as UTC (matching deterministic tests without a system zone).
    fn local_time_of(&self, utc_ms: i64) -> IsoDateTime {
        utc_iso_from_ms(utc_ms)
    }

    /// Converts a wall-clock [`IsoDateTime`] to UTC milliseconds since epoch.
    ///
    /// Default: treats [`IsoZone::Local`] as UTC offset 0.
    fn utc_ms_of(&self, dt: &IsoDateTime) -> i64 {
        dt.utc_ms(0)
    }
}

/// Converts milliseconds since the Unix epoch to a UTC [`IsoDateTime`] with [`IsoZone::Local`].
pub fn utc_iso_from_ms(ms: i64) -> IsoDateTime {
    let days = ms.div_euclid(86_400_000);
    let rest = ms.rem_euclid(86_400_000);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    IsoDateTime {
        year: y as i32,
        month: m as u8,
        day: d as u8,
        hour: (rest / 3_600_000) as u8,
        minute: (rest / 60_000 % 60) as u8,
        second: (rest / 1000 % 60) as u8,
        msec: (rest % 1000) as u16,
        zone: IsoZone::Local,
    }
}

/// Builds a UTC [`SyncTime`] from milliseconds since the Unix epoch.
pub fn utc_sync_time(ms: i64) -> SyncTime {
    SyncTime {
        local: utc_iso_from_ms(ms),
        ms,
    }
}

/// Formats `dt` as `"yyyy-MM-ddTHH:mm:ss"` (or `""` for `None`).
pub(crate) fn iso_of(dt: Option<&IsoDateTime>) -> String {
    let Some(t) = dt else {
        return String::new();
    };
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
        t.year, t.month, t.day, t.hour, t.minute, t.second
    )
}

/// Formats `dt` as `"yyyy-MM-dd HH:mm"` (or `""` for `None`).
pub(crate) fn short_date_time(dt: Option<&IsoDateTime>) -> String {
    let Some(t) = dt else {
        return String::new();
    };
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}",
        t.year, t.month, t.day, t.hour, t.minute
    )
}

/// Formats `dt` as `"HH:mm"` (or `""` for `None`).
pub(crate) fn hh_mm(dt: Option<&IsoDateTime>) -> String {
    let Some(t) = dt else {
        return String::new();
    };
    format!("{:02}:{:02}", t.hour, t.minute)
}

pub(crate) fn date_of(dt: &IsoDateTime) -> Option<Date> {
    let year = i16::try_from(dt.year).ok()?;
    let month = i8::try_from(dt.month).ok()?;
    let day = i8::try_from(dt.day).ok()?;
    Date::new(year, month, day).ok()
}

/// Formats `dt` relative to `today` in `language` (`"today 10:32"`, `"dziś 10:32"`, ...).
pub(crate) fn format_human_iso(
    dt: Option<&IsoDateTime>,
    today: Option<&IsoDateTime>,
    language: &str,
) -> String {
    let Some(t) = dt else {
        return String::new();
    };
    let Some(date) = date_of(t) else {
        return String::new();
    };
    let time = Time::new(t.hour as i8, t.minute as i8, 0, 0).ok();
    let spec = DateSpec::new(date, time);
    let today_date = today.and_then(date_of);
    format_human(&spec, ui_locale_or(language), today_date)
}

/// `QUrl::authority()` for server URLs without userinfo (`host` or `[ipv6]`, plus `:port`).
pub(crate) fn url_authority(url: &Url) -> String {
    let host = url.host();
    let host_part = if host.contains(':') {
        format!("[{host}]")
    } else {
        host
    };
    if url.port() >= 0 {
        format!("{host_part}:{}", url.port())
    } else {
        host_part
    }
}

/// `QFileInfo(path).fileName()` for absolute or relative paths.
pub(crate) fn file_name_of(path: &str) -> String {
    let cleaned = clean_path(path);
    let trimmed = cleaned.trim_end_matches('/');
    if trimmed.is_empty() {
        return String::new();
    }
    trimmed.rsplit('/').next().unwrap_or("").to_owned()
}

/// Builds a [`Post`] closure delegating to `runtime`.
pub(crate) fn post_from_runtime(runtime: &Rc<dyn SyncRuntime>) -> Post {
    let rt = Rc::clone(runtime);
    Rc::new(move |task| rt.post(task))
}

/// Builds a monotonic-clock closure delegating to `runtime`.
pub(crate) fn monotonic_from_runtime(runtime: &Rc<dyn SyncRuntime>) -> Rc<dyn Fn() -> i64> {
    let rt = Rc::clone(runtime);
    Rc::new(move || rt.monotonic_ms())
}

/// Shared optional clock override cell used by [`crate::WorkspaceSync`] and [`RuntimeTimers`].
pub(crate) type ClockOverride = Rc<RefCell<Option<Rc<dyn Fn() -> SyncTime>>>>;

/// Adapter implementing [`SchedulerTimers`] over a [`SyncRuntime`] and optional clock override.
pub(crate) struct RuntimeTimers {
    runtime: Rc<dyn SyncRuntime>,
    clock_override: ClockOverride,
}

impl RuntimeTimers {
    pub(crate) fn new(runtime: Rc<dyn SyncRuntime>, clock_override: ClockOverride) -> Self {
        Self {
            runtime,
            clock_override,
        }
    }
}

impl SchedulerTimers for RuntimeTimers {
    fn now(&self) -> i64 {
        let clock = self.clock_override.borrow().clone();
        match clock {
            Some(c) => c().ms,
            None => self.runtime.now().ms,
        }
    }

    fn start(&self, delay_ms: i64, callback: Box<dyn FnOnce()>) -> i32 {
        self.runtime.start_timer(delay_ms, callback)
    }

    fn cancel(&self, handle: i32) {
        self.runtime.cancel_timer(handle);
    }
}

// -------------------------------------------------------------------------------------------------
// Background CPU work (PBKDF2 key derivation)

/// CPU-bound closure executed off the UI thread by [`BackgroundRunner`].
pub type BackgroundWork = Box<dyn FnOnce() -> Box<dyn Any + Send> + Send>;
/// Completion callback invoked on the controller's thread with the result of [`BackgroundWork`].
pub type BackgroundDone = Box<dyn FnOnce(Box<dyn Any + Send>)>;

/// Runs CPU-bound work off the UI thread (e.g. PBKDF2 in sync encryption setup) and delivers its
/// result back on the controller's thread (R7).
pub trait BackgroundRunner {
    fn run(&self, work: BackgroundWork, done: BackgroundDone);
}

/// Single-threaded [`BackgroundRunner`] that posts work to a [`SyncRuntime`] event loop.
///
/// Suitable for WebAssembly and deterministic tests without background threads.
pub struct PostedBackgroundRunner {
    runtime: Rc<dyn SyncRuntime>,
}

impl std::fmt::Debug for PostedBackgroundRunner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PostedBackgroundRunner")
            .finish_non_exhaustive()
    }
}

impl PostedBackgroundRunner {
    pub fn new(runtime: Rc<dyn SyncRuntime>) -> Self {
        Self { runtime }
    }
}

impl BackgroundRunner for PostedBackgroundRunner {
    fn run(&self, work: BackgroundWork, done: BackgroundDone) {
        self.runtime.post(Box::new(move || {
            let result = work();
            done(result);
        }));
    }
}

pub(crate) fn run_off_thread<R, W, D>(runner: &dyn BackgroundRunner, work: W, done: D)
where
    R: Send + 'static,
    W: FnOnce() -> R + Send + 'static,
    D: FnOnce(R) + 'static,
{
    runner.run(
        Box::new(move || Box::new(work()) as Box<dyn Any + Send>),
        Box::new(move |boxed| {
            if let Ok(value) = boxed.downcast::<R>() {
                done(*value);
            }
        }),
    );
}

// -------------------------------------------------------------------------------------------------
// Platform queries & hooks

/// Target platform kind (affects default device name and Syncthing config.xml discovery).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PlatformKind {
    #[default]
    Desktop,
    Android,
    Wasm,
}

/// Platform services lent to [`crate::WorkspaceSync`].
pub trait SyncPlatform {
    /// Desktop, Android or WebAssembly.
    fn kind(&self) -> PlatformKind {
        PlatformKind::Desktop
    }
    /// Machine host name (`QSysInfo::machineHostName()`), empty when unavailable.
    fn host_name(&self) -> String {
        String::new()
    }
    /// User home directory (`QDir::homePath()`), for Syncthing `~` expansion and config discovery.
    fn home_dir(&self) -> String {
        String::new()
    }
    /// Environment variable lookup (for `XDG_STATE_HOME` / `XDG_CONFIG_HOME`).
    fn env_var(&self, _name: &str) -> Option<String> {
        None
    }
    /// Reads a host file up to `max_bytes` (for Syncthing `config.xml` discovery).
    fn read_host_file(&self, _path: &str, _max_bytes: u64) -> Option<Vec<u8>> {
        None
    }
    /// Suspends or resumes idle PDF readers while a sync run is in flight (Windows file-lock guard).
    fn set_pdf_readers_suspended(&self, _suspended: bool) {}
    /// Optional cross-process store lock factory (`SyncEngine::set_store_locker`).
    fn store_locker(&self) -> Option<StoreLocker> {
        None
    }
}

/// Default [`SyncPlatform`] with no OS I/O (Desktop, empty host/home, no-op hooks).
#[derive(Debug, Default, Clone, Copy)]
pub struct DefaultPlatform;

impl SyncPlatform for DefaultPlatform {}

// -------------------------------------------------------------------------------------------------
// Settings store (AppSettings seam for WorkspaceGitHub)

/// A setting value stored by [`MemorySettingsStore`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettingValue {
    String(String),
    Int(i32),
}

/// Narrow key-value settings access (`AppSettings` seam for [`crate::WorkspaceGitHub`]).
pub trait SettingsStore {
    fn get_string(&self, key: &str, fallback: &str) -> String;
    fn set_string(&self, key: &str, value: &str);
    fn get_int(&self, key: &str, fallback: i32) -> i32;
    fn set_int(&self, key: &str, value: i32);
}

/// In-memory [`SettingsStore`] backed by a sorted map (for tests and standalone hosts).
#[derive(Debug, Default, Clone)]
pub struct MemorySettingsStore {
    values: RefCell<BTreeMap<String, SettingValue>>,
}

impl MemorySettingsStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&self) {
        self.values.borrow_mut().clear();
    }

    pub fn get(&self, key: &str) -> Option<SettingValue> {
        self.values.borrow().get(key).cloned()
    }
}

impl SettingsStore for MemorySettingsStore {
    fn get_string(&self, key: &str, fallback: &str) -> String {
        match self.values.borrow().get(key) {
            Some(SettingValue::String(s)) => s.clone(),
            Some(SettingValue::Int(n)) => n.to_string(),
            None => fallback.to_owned(),
        }
    }

    fn set_string(&self, key: &str, value: &str) {
        self.values
            .borrow_mut()
            .insert(key.to_owned(), SettingValue::String(value.to_owned()));
    }

    fn get_int(&self, key: &str, fallback: i32) -> i32 {
        match self.values.borrow().get(key) {
            Some(SettingValue::Int(n)) => *n,
            Some(SettingValue::String(s)) => s.trim().parse().unwrap_or(fallback),
            None => fallback,
        }
    }

    fn set_int(&self, key: &str, value: i32) {
        self.values
            .borrow_mut()
            .insert(key.to_owned(), SettingValue::Int(value));
    }
}

// -------------------------------------------------------------------------------------------------
// Secret files (writeSecretFile / readSecretFile)

/// Reads and writes owner-only secret files (GitHub/Forgejo/GitLab tokens).
pub trait SecretStore {
    /// Returns the trimmed secret stored at `path`, or `""` when absent/unreadable.
    fn read(&self, path: &str) -> String;
    /// Atomically writes `value` to `path` (or removes `path` when `value` is empty).
    fn write(&self, path: &str, value: &str) -> bool;
}

static SECRET_TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Writes `value` atomically into `file` over `fs` (removing `file` when `value` is empty).
///
/// Mirrors C++ `writeSecretFile`: an OS-level host that enforces POSIX `0600`/`0700` permissions
/// wraps this in its own [`SecretStore`] implementation.
pub fn write_secret_file(fs: &dyn VaultFs, file: &str, value: &str) -> bool {
    let cleaned = clean_path(file);
    if cleaned.is_empty() {
        return false;
    }
    if value.is_empty() {
        return match fs.metadata(&cleaned) {
            Some(meta) if meta.exists() => fs.remove_file(&cleaned),
            _ => true,
        };
    }
    let dir = cleaned.rfind('/').map_or("", |slash| &cleaned[..slash]);
    if !dir.is_empty() && !fs.create_dir_all(dir) {
        return false;
    }
    let n = SECRET_TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let tmp = if dir.is_empty() {
        format!(".brulion-secret-tmp-{n}")
    } else {
        format!("{dir}/.brulion-secret-tmp-{n}")
    };
    let write_res = (|| -> Result<(), String> {
        let mut writer = fs.create_truncate(&tmp)?;
        writer
            .write_all(value.as_bytes())
            .map_err(|e| e.to_string())?;
        writer.flush().map_err(|e| e.to_string())?;
        let _ = writer.sync();
        Ok(())
    })();
    if write_res.is_err() {
        let _ = fs.remove_file(&tmp);
        return false;
    }
    match fs.replace(&tmp, &cleaned) {
        Replaced::Done => true,
        Replaced::Busy(_) | Replaced::Failed(_) => {
            let _ = fs.remove_file(&tmp);
            false
        }
    }
}

/// Reads the secret stored in `file` over `fs`, trimmed (`""` when missing or unreadable).
pub fn read_secret_file(fs: &dyn VaultFs, file: &str) -> String {
    let cleaned = clean_path(file);
    if cleaned.is_empty() {
        return String::new();
    }
    match fs.read(&cleaned, 64 * 1024) {
        Ok(Some(bytes)) => from_utf8(&bytes).trim().to_owned(),
        _ => String::new(),
    }
}

/// [`SecretStore`] backed by a [`VaultFs`] (for `MemFs` tests or `StdFs`).
pub struct FsSecretStore {
    fs: Arc<dyn VaultFs>,
}

impl std::fmt::Debug for FsSecretStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FsSecretStore").finish_non_exhaustive()
    }
}

impl FsSecretStore {
    pub fn new(fs: Arc<dyn VaultFs>) -> Self {
        Self { fs }
    }
}

impl SecretStore for FsSecretStore {
    fn read(&self, path: &str) -> String {
        read_secret_file(self.fs.as_ref(), path)
    }

    fn write(&self, path: &str, value: &str) -> bool {
        write_secret_file(self.fs.as_ref(), path, value)
    }
}

// -------------------------------------------------------------------------------------------------
// Device folder opener

/// Opens a device folder address (Android SAF tree URI or local path) as a [`FolderStorage`].
pub type FolderOpener = Rc<dyn Fn(&str) -> Option<Rc<dyn FolderStorage>>>;

// -------------------------------------------------------------------------------------------------
// Vault history-preserving writes (workspacehistory.cpp)

/// Writes `content` to `path` in `vault`, recording the replaced version in `History` unthrottled.
pub(crate) fn write_text_keeping_history(
    vault: &mut Vault,
    path: &str,
    content: &str,
    source: ChangeSource,
) -> bool {
    let history = vault.history().cloned();
    let Some(h) = history else {
        return vault.write_text(path, content, source);
    };
    let policy = h.policy();
    let mut immediate = policy;
    immediate.throttle_seconds = 0;
    h.set_policy(immediate);
    let written = vault.write_text(path, content, source);
    h.set_policy(policy);
    written
}

/// Writes `bytes` to `path` in `vault`, recording the replaced bytes in `History` unthrottled.
pub(crate) fn write_bytes_keeping_history(
    vault: &mut Vault,
    path: &str,
    bytes: &[u8],
    source: ChangeSource,
) -> Result<(), String> {
    let history = vault.history().cloned();
    let previous_policy = history.as_ref().map(|h| {
        let policy = h.policy();
        let mut immediate = policy;
        immediate.throttle_seconds = 0;
        h.set_policy(immediate);
        policy
    });
    let result = (|| -> Result<(), String> {
        if let Some(h) = &history
            && vault.exists(path)
        {
            let Some(current) = vault.read_binary(path) else {
                return Err(vault.error_string().to_owned());
            };
            if current.as_slice() != bytes
                && !h.snapshot_bytes(path, &current, change_source_name(source))
            {
                return Err(h.error_string());
            }
        }
        if vault.write_binary(path, bytes, source) {
            Ok(())
        } else {
            Err(vault.error_string().to_owned())
        }
    })();
    if let (Some(h), Some(policy)) = (history, previous_policy) {
        h.set_policy(policy);
    }
    result
}
