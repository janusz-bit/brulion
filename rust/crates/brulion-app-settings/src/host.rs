//! Narrow host traits lent to `brulion-app-settings` (docs/RUST.md R7): owner-only secret files,
//! path/environment queries, clocks, and device authentication.
//!
//! Includes in-memory doubles ([`MemorySecrets`], [`MemoryEnv`], [`MemoryLockHost`]) for tests and
//! a real-filesystem [`StdSecrets`] helper for owner-only secret files.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex};

use jiff::civil::{Date, DateTime, Time};

/// Owner-only secret file storage (`<app data>/secrets/*`).
///
/// Matches `writeSecretFile` / `readSecretFile` from `src/app/shell/workspacegithub.cpp` and
/// `storedNextcloudPassword` from `src/app/shell/appsettings.cpp`: writing an empty value removes
/// the file; reading a missing file returns `""`.
pub trait SecretsStore: fmt::Debug + Send {
    /// Base app data folder (`m_dataDir`), used to format paths like `<data_dir>/secrets/mcp-password`.
    fn data_dir(&self) -> &str;

    /// Returns whether the secret file at `path` exists and is non-empty (`QFileInfo(path).size() > 0`).
    fn has_non_empty(&self, path: &str) -> bool;

    /// Reads the raw UTF-8 text of `path` (`""` when missing or unreadable).
    fn read_raw(&self, path: &str) -> String;

    /// Reads `path` and trims leading/trailing whitespace (`readSecretFile`).
    fn read_trimmed(&self, path: &str) -> String {
        self.read_raw(path).trim().to_owned()
    }

    /// Writes `value` atomically with owner-only permissions (`0600` file, `0700` folder on Unix).
    /// Writing an empty string removes the file (succeeding if it did not exist).
    fn write(&mut self, path: &str, value: &str) -> bool;
}

/// In-memory [`SecretsStore`] for tests.
#[derive(Debug, Clone)]
pub struct MemorySecrets {
    data_dir: String,
    files: BTreeMap<String, String>,
    fail_writes: bool,
}

impl Default for MemorySecrets {
    fn default() -> Self {
        Self::new("/app-data")
    }
}

impl MemorySecrets {
    pub fn new(data_dir: impl Into<String>) -> Self {
        Self {
            data_dir: data_dir.into(),
            files: BTreeMap::new(),
            fail_writes: false,
        }
    }

    pub fn set_fail_writes(&mut self, fail: bool) {
        self.fail_writes = fail;
    }

    pub fn files(&self) -> &BTreeMap<String, String> {
        &self.files
    }

    pub fn contains_file(&self, path: &str) -> bool {
        self.files.contains_key(path)
    }
}

impl SecretsStore for MemorySecrets {
    fn data_dir(&self) -> &str {
        &self.data_dir
    }

    fn has_non_empty(&self, path: &str) -> bool {
        self.files.get(path).is_some_and(|v| !v.is_empty())
    }

    fn read_raw(&self, path: &str) -> String {
        self.files.get(path).cloned().unwrap_or_default()
    }

    fn write(&mut self, path: &str, value: &str) -> bool {
        if self.fail_writes {
            return false;
        }
        if value.is_empty() {
            self.files.remove(path);
            return true;
        }
        self.files.insert(path.to_owned(), value.to_owned());
        true
    }
}

/// Real-filesystem [`SecretsStore`] enforcing owner-only (`0700` dir / `0600` file) permissions on
/// Unix and atomic write-then-rename.
#[derive(Debug, Clone)]
pub struct StdSecrets {
    data_dir: String,
}

impl StdSecrets {
    pub fn new(data_dir: impl Into<String>) -> Self {
        Self {
            data_dir: data_dir.into(),
        }
    }

    /// Reads `<data_dir>/secrets/nextcloud-password` without constructing `AppSettings`
    /// (`AppSettings::storedNextcloudPassword`).
    pub fn stored_nextcloud_password(data_dir: &str) -> String {
        let path = format!("{data_dir}/secrets/nextcloud-password");
        fs::read(&path)
            .map(|bytes| brulion_qt::from_utf8(&bytes))
            .unwrap_or_default()
    }
}

impl SecretsStore for StdSecrets {
    fn data_dir(&self) -> &str {
        &self.data_dir
    }

    fn has_non_empty(&self, path: &str) -> bool {
        fs::metadata(path).is_ok_and(|m| m.len() > 0)
    }

    fn read_raw(&self, path: &str) -> String {
        fs::read(path)
            .map(|bytes| brulion_qt::from_utf8(&bytes))
            .unwrap_or_default()
    }

    fn write(&mut self, path: &str, value: &str) -> bool {
        let target = Path::new(path);
        if value.is_empty() {
            return !target.exists() || fs::remove_file(target).is_ok();
        }
        let Some(parent) = target.parent() else {
            return false;
        };
        if fs::create_dir_all(parent).is_err() {
            return false;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(parent, fs::Permissions::from_mode(0o700));
        }
        let name = target
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("secret");
        let temp = target.with_file_name(format!(".{name}.tmp.{}", std::process::id()));
        let write_ok = (|| -> std::io::Result<()> {
            use std::io::Write;
            #[cfg(unix)]
            let mut file = {
                use std::os::unix::fs::OpenOptionsExt;
                fs::OpenOptions::new()
                    .write(true)
                    .create(true)
                    .truncate(true)
                    .mode(0o600)
                    .open(&temp)?
            };
            #[cfg(not(unix))]
            let mut file = fs::OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(true)
                .open(&temp)?;
            file.write_all(value.as_bytes())?;
            file.sync_all()?;
            fs::rename(&temp, target)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = fs::set_permissions(target, fs::Permissions::from_mode(0o600));
            }
            Ok(())
        })();
        if write_ok.is_err() {
            let _ = fs::remove_file(&temp);
            return false;
        }
        true
    }
}

/// Platform, filesystem path, environment variable, and clock queries lent to [`crate::AppSettings`].
pub trait SettingsEnv: fmt::Debug + Send {
    /// Whether `path` currently exists as a directory.
    fn is_dir(&self, path: &str) -> bool;

    /// Canonical (symlink-resolved) path of `path`, or `None` if `path` does not exist.
    fn canonical_path(&self, path: &str) -> Option<String>;

    /// Absolute cleaned path of `path` (resolving relative paths against the working directory).
    fn absolute_path(&self, path: &str) -> String;

    /// Whether an environment variable is set (`qEnvironmentVariableIsSet`).
    fn has_env(&self, name: &str) -> bool;

    /// Whether local ACP agent programs can be launched on this platform (desktop = true,
    /// Android / WASM = false).
    fn acp_available(&self) -> bool {
        true
    }

    /// Whether remote ACP agents (on another computer) can be used on this platform.
    fn acp_remote_available(&self) -> bool {
        true
    }

    /// Whether this platform uses backslash path separators (Windows).
    fn on_windows(&self) -> bool {
        false
    }

    /// Current local wall-clock time (used when `add_recent_vault` receives `None`).
    fn now_local(&self) -> DateTime;
}

/// In-memory [`SettingsEnv`] for tests: directories, symlinks, working directory, environment
/// variables, platform flags, and a controllable clock.
#[derive(Debug, Clone)]
pub struct MemoryEnv {
    dirs: BTreeSet<String>,
    symlinks: BTreeMap<String, String>,
    cwd: String,
    env_vars: BTreeMap<String, String>,
    acp_available: bool,
    acp_remote_available: bool,
    on_windows: bool,
    now: DateTime,
}

impl Default for MemoryEnv {
    fn default() -> Self {
        Self::new()
    }
}

impl MemoryEnv {
    pub fn new() -> Self {
        Self {
            dirs: BTreeSet::new(),
            symlinks: BTreeMap::new(),
            cwd: "/".to_owned(),
            env_vars: BTreeMap::new(),
            acp_available: true,
            acp_remote_available: true,
            on_windows: false,
            now: DateTime::from_parts(Date::constant(2026, 10, 14), Time::constant(10, 0, 0, 0)),
        }
    }

    pub fn add_dir(&mut self, path: &str) {
        let abs = self.absolute_path(path);
        self.dirs.insert(abs);
    }

    pub fn remove_dir(&mut self, path: &str) {
        let abs = self.absolute_path(path);
        self.dirs.remove(&abs);
    }

    /// Registers a directory symlink `link -> target`.
    pub fn add_symlink(&mut self, link: &str, target: &str) {
        let link_abs = self.absolute_path(link);
        let target_abs = self.absolute_path(target);
        self.symlinks.insert(link_abs, target_abs);
    }

    pub fn set_cwd(&mut self, cwd: impl Into<String>) {
        self.cwd = brulion_qt::clean_path(&cwd.into());
    }

    pub fn set_env(&mut self, name: impl Into<String>, value: impl Into<String>) {
        self.env_vars.insert(name.into(), value.into());
    }

    pub fn unset_env(&mut self, name: &str) {
        self.env_vars.remove(name);
    }

    pub fn set_acp_available(&mut self, available: bool) {
        self.acp_available = available;
    }

    pub fn set_acp_remote_available(&mut self, available: bool) {
        self.acp_remote_available = available;
    }

    pub fn set_on_windows(&mut self, on_windows: bool) {
        self.on_windows = on_windows;
    }

    pub fn set_now(&mut self, now: DateTime) {
        self.now = now;
    }

    fn resolve_symlink(&self, abs: &str) -> Option<String> {
        let mut cur = abs.to_owned();
        for _ in 0..16 {
            if let Some(target) = self.symlinks.get(&cur) {
                cur = target.clone();
                continue;
            }
            // Also check symlinked ancestor directories.
            let mut replaced = false;
            for (link, target) in &self.symlinks {
                let prefix = format!("{link}/");
                if let Some(rest) = cur.strip_prefix(&prefix) {
                    cur = brulion_qt::clean_path(&format!("{target}/{rest}"));
                    replaced = true;
                    break;
                }
            }
            if !replaced {
                break;
            }
        }
        if self.dirs.contains(&cur) {
            Some(cur)
        } else {
            None
        }
    }
}

impl SettingsEnv for MemoryEnv {
    fn is_dir(&self, path: &str) -> bool {
        if path.trim().is_empty() {
            return false;
        }
        let abs = self.absolute_path(path);
        self.dirs.contains(&abs) || self.resolve_symlink(&abs).is_some()
    }

    fn canonical_path(&self, path: &str) -> Option<String> {
        if path.trim().is_empty() {
            return None;
        }
        let abs = self.absolute_path(path);
        self.resolve_symlink(&abs)
    }

    fn absolute_path(&self, path: &str) -> String {
        let normalized = if self.on_windows {
            path.trim().replace('\\', "/")
        } else {
            path.trim().to_owned()
        };
        if normalized.is_empty() {
            return String::new();
        }
        let is_abs = normalized.starts_with('/')
            || (normalized.len() >= 2
                && normalized.as_bytes()[0].is_ascii_alphabetic()
                && normalized.as_bytes()[1] == b':');
        if is_abs {
            brulion_qt::clean_path(&normalized)
        } else {
            let base = self.cwd.trim_end_matches('/');
            brulion_qt::clean_path(&format!("{base}/{normalized}"))
        }
    }

    fn has_env(&self, name: &str) -> bool {
        self.env_vars.contains_key(name)
    }

    fn acp_available(&self) -> bool {
        self.acp_available
    }

    fn acp_remote_available(&self) -> bool {
        self.acp_remote_available
    }

    fn on_windows(&self) -> bool {
        self.on_windows
    }

    fn now_local(&self) -> DateTime {
        self.now
    }
}

/// Shareable handle to a [`MemorySecrets`] for tests across restarts.
#[derive(Debug, Clone)]
pub struct SharedSecrets {
    data_dir: String,
    inner: Arc<Mutex<MemorySecrets>>,
}

impl Default for SharedSecrets {
    fn default() -> Self {
        Self::new("/app-data")
    }
}

impl SharedSecrets {
    pub fn new(data_dir: impl Into<String>) -> Self {
        let dir = data_dir.into();
        Self {
            data_dir: dir.clone(),
            inner: Arc::new(Mutex::new(MemorySecrets::new(dir))),
        }
    }

    pub fn with_lock<R>(&self, f: impl FnOnce(&mut MemorySecrets) -> R) -> R {
        let mut guard = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        f(&mut guard)
    }
}

impl SecretsStore for SharedSecrets {
    fn data_dir(&self) -> &str {
        &self.data_dir
    }

    fn has_non_empty(&self, path: &str) -> bool {
        self.with_lock(|s| s.has_non_empty(path))
    }

    fn read_raw(&self, path: &str) -> String {
        self.with_lock(|s| s.read_raw(path))
    }

    fn write(&mut self, path: &str, value: &str) -> bool {
        self.with_lock(|s| s.write(path, value))
    }
}

/// Shareable handle to a [`MemoryEnv`] for tests across restarts.
#[derive(Debug, Clone, Default)]
pub struct SharedEnv(Arc<Mutex<MemoryEnv>>);

impl SharedEnv {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_lock<R>(&self, f: impl FnOnce(&mut MemoryEnv) -> R) -> R {
        let mut guard = self.0.lock().unwrap_or_else(|p| p.into_inner());
        f(&mut guard)
    }
}

impl SettingsEnv for SharedEnv {
    fn is_dir(&self, path: &str) -> bool {
        self.with_lock(|e| e.is_dir(path))
    }

    fn canonical_path(&self, path: &str) -> Option<String> {
        self.with_lock(|e| e.canonical_path(path))
    }

    fn absolute_path(&self, path: &str) -> String {
        self.with_lock(|e| e.absolute_path(path))
    }

    fn has_env(&self, name: &str) -> bool {
        self.with_lock(|e| e.has_env(name))
    }

    fn acp_available(&self) -> bool {
        self.with_lock(|e| e.acp_available())
    }

    fn acp_remote_available(&self) -> bool {
        self.with_lock(|e| e.acp_remote_available())
    }

    fn on_windows(&self) -> bool {
        self.with_lock(|e| e.on_windows())
    }

    fn now_local(&self) -> DateTime {
        self.with_lock(|e| e.now_local())
    }
}

/// Platform services lent to [`crate::AppLockController`]: monotonic and wall clocks, device
/// authentication (Android BiometricPrompt / screen lock), and window privacy flag.
pub trait AppLockHost: fmt::Debug {
    /// Monotonic milliseconds (for background / idle timeouts).
    fn monotonic_ms(&self) -> i64;

    /// Wall-clock milliseconds since the Unix epoch (for persistent wrong-PIN lockouts).
    fn wall_ms(&self) -> i64;

    /// Whether the platform is mobile (Android): changes the default background lock timeout from
    /// 15 minutes (desktop) to 1 minute.
    fn is_mobile(&self) -> bool {
        false
    }

    /// Whether the device has biometrics or a screen lock available (`platform::deviceAuthAvailable`).
    fn device_auth_available(&self) -> bool {
        false
    }

    /// Prompts the user for device authentication (`platform::requestDeviceAuth`). Returns `false`
    /// if the prompt could not be shown.
    fn request_device_auth(&mut self, title: &str, subtitle: &str, cancel: &str) -> bool {
        let _ = (title, subtitle, cancel);
        false
    }

    /// Applies the platform's screenshot/recents privacy flag (`platform::setSecureWindow`).
    fn set_secure_window(&mut self, secure: bool, lock_enabled: bool) {
        let _ = (secure, lock_enabled);
    }
}

/// Recorded device authentication prompt sent to [`MemoryLockHost`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceAuthPrompt {
    pub title: String,
    pub subtitle: String,
    pub cancel: String,
}

/// In-memory [`AppLockHost`] for tests.
#[derive(Debug, Clone)]
pub struct MemoryLockHost {
    pub monotonic: i64,
    pub wall: i64,
    pub mobile: bool,
    pub device_auth_available: bool,
    pub device_auth_accepts_request: bool,
    pub auth_prompts: Vec<DeviceAuthPrompt>,
    pub secure_window_calls: Vec<(bool, bool)>,
}

impl Default for MemoryLockHost {
    fn default() -> Self {
        Self::new()
    }
}

impl MemoryLockHost {
    pub fn new() -> Self {
        Self {
            monotonic: 0,
            wall: 1_762_000_000_000,
            mobile: false,
            device_auth_available: false,
            device_auth_accepts_request: true,
            auth_prompts: Vec::new(),
            secure_window_calls: Vec::new(),
        }
    }

    pub fn advance(&mut self, ms: i64) {
        self.monotonic += ms;
        self.wall += ms;
    }

    pub fn last_secure_window(&self) -> Option<(bool, bool)> {
        self.secure_window_calls.last().copied()
    }
}

impl AppLockHost for MemoryLockHost {
    fn monotonic_ms(&self) -> i64 {
        self.monotonic
    }

    fn wall_ms(&self) -> i64 {
        self.wall
    }

    fn is_mobile(&self) -> bool {
        self.mobile
    }

    fn device_auth_available(&self) -> bool {
        self.device_auth_available
    }

    fn request_device_auth(&mut self, title: &str, subtitle: &str, cancel: &str) -> bool {
        self.auth_prompts.push(DeviceAuthPrompt {
            title: title.to_owned(),
            subtitle: subtitle.to_owned(),
            cancel: cancel.to_owned(),
        });
        self.device_auth_accepts_request
    }

    fn set_secure_window(&mut self, secure: bool, lock_enabled: bool) {
        self.secure_window_calls.push((secure, lock_enabled));
    }
}
