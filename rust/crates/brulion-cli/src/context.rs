//! The state of a run and of one command call (`context.cpp`, `cli_p.h`'s `Context` and `Call`).
//!
//! The notebook is `brulion_notebook::Notebook` (the port of `notebook::Notebook`: pages,
//! references, edits with the device's write lock, the index), opened over the real file system
//! ([`brulion_vault::StdFs`]) with every worker inline (one thread: the index is read on the
//! calling thread; the C++ parses on up to four). The app's settings file — QSettings' INI
//! dialect — is read and written through [`IniSettings`] over `brulion-qsettings` when no custom
//! [`Settings`] override is installed.

use std::cell::RefCell;
use std::fmt;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::SystemTime;

use brulion_dates::{
    DateSpec, NaturalDate, Now, UiLocale, Weekday, parse_date_spec, parse_iso_date,
    parse_natural_date, strip_natural_date, ui_language, ui_locale_or, weekday_of,
};
use brulion_host::Http;
use brulion_notebook::{
    Notebook, NotebookLock, NotebookOptions, OpenError, WorkerPool, device_state_path,
    docs_notebook_language, keep_device_state_private,
};
use brulion_qsettings::{
    Environment as SettingsEnvironment, LineEnding, Platform as SettingsPlatform,
    Settings as QSettings, Value as SettingsValue, settings_files,
};
use brulion_qt::{clean_path, from_utf8, string_to_i32};
use brulion_qtjson::{Object, Value};
use brulion_tr::tr;
use jiff::civil::{Date, DateTime, Time};
use jiff::tz::TimeZone;

use brulion_vault::{StdFs, SystemClock, VaultClock, VaultFs};

use crate::registry::{Command, option_name};
use crate::types::{CliError, CommandResult, EXIT_PARSE, EXIT_UNAVAILABLE, Globals};

/// What runs a command (`Handler`).
pub type Handler = fn(&mut Call<'_>) -> CommandResult;

/// The app's settings file (`QSettings(IniFormat, UserScope, "Brulion[-profile]", "Brulion")`).
///
/// By default [`Context`] reads the real INI files through [`IniSettings`] (`brulion-qsettings`)
/// without creating or modifying any file on disk; tests can install [`NoSettings`] or another
/// override with [`Context::with_settings`].
pub trait Settings {
    /// The value of `key` ("ui/language", "vaults/current") as text.
    fn value(&self, key: &str) -> Option<String>;

    /// The typed `QVariant` of `key` (for lists and maps such as `vaults/recent`, and
    /// `QVariant::toBool()` on `vaults/followOutsideLinks`).
    fn variant(&self, key: &str) -> Option<SettingsValue> {
        self.value(key).map(SettingsValue::String)
    }

    /// Sets `key` to `value` in the user's settings file. Returns `true` when persisted.
    fn set_variant(&mut self, _key: &str, _value: SettingsValue) -> bool {
        false
    }

    /// Removes `key` from the user's settings file. Returns `true` when persisted.
    fn remove(&mut self, _key: &str) -> bool {
        false
    }

    /// The app's recent notebooks (`vaults/recent` paths, most recent first).
    fn recent_vaults(&self) -> Vec<String> {
        let Some(recent) = self.variant("vaults/recent") else {
            return Vec::new();
        };
        recent
            .to_list()
            .into_iter()
            .filter_map(|item| {
                let path = match item {
                    SettingsValue::String(s) => s,
                    other => other
                        .to_map()
                        .into_iter()
                        .find(|(k, _)| k == "path")
                        .map(|(_, v)| v.to_qstring())
                        .unwrap_or_default(),
                };
                (!path.is_empty()).then_some(path)
            })
            .collect()
    }
}

/// No settings file: every key is missing.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoSettings;

impl Settings for NoSettings {
    fn value(&self, _key: &str) -> Option<String> {
        None
    }
}

/// Real INI-file settings backed by `brulion-qsettings`.
///
/// Reads walk [`settings_files`] in fallback order without creating or touching any file; writes
/// update the user's primary file (`files[0]`) atomically.
#[derive(Clone, Debug)]
pub struct IniSettings {
    files: Vec<String>,
    line_ending: LineEnding,
}

impl IniSettings {
    /// Settings for `organization` and `application` on `platform` with `env`.
    pub fn new(
        platform: SettingsPlatform,
        env: &SettingsEnvironment,
        organization: &str,
        application: &str,
    ) -> Self {
        Self {
            files: settings_files(platform, env, organization, application),
            line_ending: if platform == SettingsPlatform::Windows {
                LineEnding::CrLf
            } else {
                LineEnding::Lf
            },
        }
    }

    /// Settings bound to a single INI file path.
    pub fn for_file(path: impl Into<String>) -> Self {
        Self {
            files: vec![path.into()],
            line_ending: if SettingsPlatform::current() == SettingsPlatform::Windows {
                LineEnding::CrLf
            } else {
                LineEnding::Lf
            },
        }
    }

    /// The user's writable INI file path (first entry in the fallback chain).
    pub fn file_path(&self) -> Option<&str> {
        self.files.first().map(String::as_str)
    }

    /// Reads and parses the primary user file, or returns empty settings if it does not exist.
    pub fn load(&self) -> QSettings {
        let Some(path) = self.file_path() else {
            return QSettings::new();
        };
        match std::fs::read(path) {
            Ok(bytes) => QSettings::parse(&bytes),
            Err(_) => QSettings::new(),
        }
    }

    /// Reads `key` as text along with the modification time of the INI file that provided it.
    pub fn value_with_mtime(&self, key: &str) -> Option<(String, Option<SystemTime>)> {
        for path in &self.files {
            let Ok(bytes) = std::fs::read(path) else {
                continue;
            };
            let parsed = QSettings::parse(&bytes);
            if let Some(value) = parsed.value(key) {
                let mtime = std::fs::metadata(path).and_then(|m| m.modified()).ok();
                return Some((value.to_qstring(), mtime));
            }
        }
        None
    }

    /// Reads `vaults/recent` along with the modification time of the INI file that provided it.
    pub fn recent_vaults_with_mtime(&self) -> (Vec<String>, Option<SystemTime>) {
        for path in &self.files {
            let Ok(bytes) = std::fs::read(path) else {
                continue;
            };
            let parsed = QSettings::parse(&bytes);
            if let Some(recent) = parsed.value("vaults/recent") {
                let mtime = std::fs::metadata(path).and_then(|m| m.modified()).ok();
                let list = recent
                    .to_list()
                    .into_iter()
                    .filter_map(|item| {
                        let p = match item {
                            SettingsValue::String(s) => s,
                            other => other
                                .to_map()
                                .into_iter()
                                .find(|(k, _)| k == "path")
                                .map(|(_, v)| v.to_qstring())
                                .unwrap_or_default(),
                        };
                        (!p.is_empty()).then_some(p)
                    })
                    .collect();
                return (list, mtime);
            }
        }
        (Vec::new(), None)
    }

    /// Persists `settings` to the primary user file atomically (write sibling temp file, then
    /// rename).
    pub fn save(&self, settings: &QSettings) -> std::io::Result<()> {
        let Some(path) = self.file_path() else {
            return Err(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "no settings file path",
            ));
        };
        let target = Path::new(path);
        if let Some(parent) = target.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)?;
        }
        let bytes = settings.to_bytes(self.line_ending);
        let temp = format!("{path}.{}.tmp", std::process::id());
        std::fs::write(&temp, &bytes)?;
        match std::fs::rename(&temp, target) {
            Ok(()) => Ok(()),
            Err(_) => {
                // On Windows, renaming over an existing file can fail; fall back to direct write.
                let res = std::fs::write(target, &bytes);
                let _ = std::fs::remove_file(&temp);
                res
            }
        }
    }
}

impl Settings for IniSettings {
    fn value(&self, key: &str) -> Option<String> {
        self.variant(key).map(|v| v.to_qstring())
    }

    fn variant(&self, key: &str) -> Option<SettingsValue> {
        for path in &self.files {
            let Ok(bytes) = std::fs::read(path) else {
                continue;
            };
            let parsed = QSettings::parse(&bytes);
            if let Some(value) = parsed.value(key) {
                return Some(value.clone());
            }
        }
        None
    }

    fn set_variant(&mut self, key: &str, value: SettingsValue) -> bool {
        let mut parsed = self.load();
        parsed.set(key, value);
        self.save(&parsed).is_ok()
    }

    fn remove(&mut self, key: &str) -> bool {
        let mut parsed = self.load();
        parsed.remove(key);
        self.save(&parsed).is_ok()
    }
}

/// The host's HTTP client and a step callback that drives pending replies ([`Context::with_http`]).
///
/// [`Context::new`] has no HTTP client, so a library user or a test never touches the network by
/// accident; local commands (`publish` to a `folder` target, local `import`) work without one. The
/// shipped binary plugs in [`crate::http_driver::default_driver`] (`ureq` over rustls); a host or
/// test may supply its own [`brulion_host::Http`] here.
pub struct HttpDriver {
    pub http: Rc<dyn Http>,
    /// Runs one step of pending HTTP replies; returns `true` if work ran.
    pub step: Box<dyn Fn() -> bool>,
}

impl fmt::Debug for HttpDriver {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("HttpDriver")
    }
}

/// The clock of a run with `--now`: the fixed local wall-clock time in the system's zone.
#[derive(Clone, Debug)]
struct FixedClock {
    now_ms: i64,
}

impl VaultClock for FixedClock {
    fn now_ms(&self) -> i64 {
        self.now_ms
    }
    fn time_zone(&self) -> TimeZone {
        TimeZone::system()
    }
}

/// The environment variables of a run (a function so tests need not touch the process's).
pub type Environment = Box<dyn Fn(&str) -> Option<String>>;

/// Shared environment lookup cloned into child contexts (Web Clipper host).
type EnvLookup = Rc<dyn Fn(&str) -> Option<String>>;

/// Shared mutable settings override cloned into child contexts.
type SettingsHandle = Rc<RefCell<Box<dyn Settings>>>;

/// Standard input, read once when a command asks for it.
pub type StdinSource = Box<dyn FnMut() -> Vec<u8>>;

/// Vault paths read from the Tauri desktop app's `shell-state.json`.
#[derive(Clone, Debug)]
struct TauriShellState {
    last_vault: String,
    recent_vaults: Vec<String>,
    modified: Option<SystemTime>,
}

/// The state of a run (one process; the MCP server keeps it for all its calls).
pub struct Context {
    pub globals: Globals,
    /// The MCP server: the notebook stays open and watched.
    pub serving: bool,
    /// True when serving over remote MCP HTTP (refuses host-local device writes and `--app`).
    pub remote_mcp: bool,
    /// Ephemeral Layer 4 preset override for the active MCP session (`brulion-cli mcp --preset`).
    pub mcp_session_preset: Option<String>,
    /// Ephemeral Layer 4 toolset overrides for the active MCP session (`brulion-cli mcp --toolset`).
    pub mcp_session_toolsets: std::collections::BTreeMap<String, bool>,
    pub program: String,
    /// Standard input had bytes that were not valid UTF-8 (they were replaced).
    pub stdin_invalid_utf8: bool,
    settings: Option<SettingsHandle>,
    http: Option<Rc<HttpDriver>>,
    environment: EnvLookup,
    notebook: Option<Notebook>,
    week_start: Weekday,
    stdin_source: StdinSource,
    stdin: Option<String>,
    root: String,
    source: String,
    stop_signal: Option<Arc<AtomicBool>>,
    on_listening: Option<Rc<dyn Fn(u16)>>,
}

impl fmt::Debug for Context {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Context")
            .field("globals", &self.globals)
            .field("serving", &self.serving)
            .field("remote_mcp", &self.remote_mcp)
            .field("program", &self.program)
            .field("root", &self.root)
            .field("source", &self.source)
            .finish_non_exhaustive()
    }
}

impl Default for Context {
    fn default() -> Self {
        Context::new()
    }
}

impl Context {
    /// A context over the process's environment, real INI settings ([`IniSettings`]) and standard
    /// input, without a notebook yet.
    pub fn new() -> Self {
        Context {
            globals: Globals::default(),
            serving: false,
            remote_mcp: false,
            mcp_session_preset: None,
            mcp_session_toolsets: std::collections::BTreeMap::new(),
            program: "brulion-cli".to_owned(),
            stdin_invalid_utf8: false,
            settings: None,
            http: None,
            environment: Rc::new(|name: &str| std::env::var(name).ok()) as EnvLookup,
            notebook: None,
            week_start: Weekday::Monday,
            stdin_source: Box::new(|| {
                let mut bytes = Vec::new();
                let _ = std::io::Read::read_to_end(&mut std::io::stdin(), &mut bytes);
                bytes
            }),
            stdin: None,
            root: String::new(),
            source: String::new(),
            stop_signal: None,
            on_listening: None,
        }
    }

    /// A fresh context sharing this one's settings, environment and globals, optionally pinned to
    /// `vault` (the Web Clipper's native messaging host: one context per notebook used in the
    /// session).
    pub(crate) fn spawn_for_vault(&self, vault: Option<&str>) -> Self {
        let mut globals = self.globals.clone();
        if let Some(v) = vault {
            globals.vault = v.to_owned();
        }
        Context {
            globals,
            serving: self.serving,
            remote_mcp: self.remote_mcp,
            mcp_session_preset: self.mcp_session_preset.clone(),
            mcp_session_toolsets: self.mcp_session_toolsets.clone(),
            program: self.program.clone(),
            stdin_invalid_utf8: false,
            settings: self.settings.as_ref().map(Rc::clone),
            http: self.http.as_ref().map(Rc::clone),
            environment: Rc::clone(&self.environment),
            notebook: None,
            week_start: Weekday::Monday,
            stdin_source: Box::new(Vec::new),
            stdin: None,
            root: String::new(),
            source: String::new(),
            stop_signal: self.stop_signal.as_ref().map(Arc::clone),
            on_listening: self.on_listening.as_ref().map(Rc::clone),
        }
    }

    /// Installs an external shutdown flag checked by long-running server commands
    /// (`mcp serve`, `acp serve`).
    pub fn with_stop_signal(mut self, stop: Arc<AtomicBool>) -> Self {
        self.stop_signal = Some(stop);
        self
    }

    /// The external shutdown flag, if installed via [`Self::with_stop_signal`].
    pub fn stop_signal(&self) -> Option<Arc<AtomicBool>> {
        self.stop_signal.as_ref().map(Arc::clone)
    }

    /// Installs a hook called with the bound TCP port once a server starts listening.
    pub fn with_on_listening(mut self, hook: Box<dyn Fn(u16)>) -> Self {
        self.on_listening = Some(Rc::from(hook));
        self
    }

    /// Notifies the listening hook (if installed) that the server bound `port`.
    pub(crate) fn notify_listening(&self, port: u16) {
        if let Some(hook) = &self.on_listening {
            hook(port);
        }
    }

    /// Takes the listening hook out of the context (for servers that consume `Context`).
    pub(crate) fn take_on_listening(&mut self) -> Option<Rc<dyn Fn(u16)>> {
        self.on_listening.take()
    }

    /// Overrides the app's settings (see [`Settings`]).
    pub fn with_settings(mut self, settings: Box<dyn Settings>) -> Self {
        self.settings = Some(Rc::new(RefCell::new(settings)));
        self
    }

    /// Installs the host's HTTP driver for network commands (`publish`, cloud `import`).
    pub fn with_http(mut self, driver: HttpDriver) -> Self {
        self.http = Some(Rc::new(driver));
        self
    }

    /// The host's HTTP client, if one was installed via [`Self::with_http`].
    pub fn http_client(&self) -> Option<Rc<dyn Http>> {
        self.http.as_ref().map(|driver| Rc::clone(&driver.http))
    }

    /// Runs one step of pending HTTP replies; returns `true` if work ran.
    pub fn step_http(&self) -> bool {
        self.http.as_ref().is_some_and(|driver| (driver.step)())
    }

    /// The environment variables (tests).
    pub fn with_environment(mut self, environment: Environment) -> Self {
        self.environment = Rc::from(environment);
        self
    }

    /// Standard input from `source` (tests, the MCP server).
    pub fn with_stdin_source(mut self, source: StdinSource) -> Self {
        self.stdin_source = source;
        self
    }

    /// A fixed text instead of the real standard input.
    pub fn set_stdin(&mut self, text: &str) {
        self.stdin = Some(text.to_owned());
    }

    /// An environment variable.
    pub fn env(&self, name: &str) -> Option<String> {
        // `--profile` stands for BRULION_PROFILE (the C++ sets the variable; a Rust program does
        // not change its environment).
        if name == "BRULION_PROFILE" && !self.globals.profile.is_empty() {
            return Some(self.globals.profile.clone());
        }
        (self.environment)(name)
    }

    /// The clock: `--now` ("YYYY-MM-DD HH:mm", local time), else the real one.
    pub fn now(&self) -> Now {
        if let Some(fixed) = parse_fixed_now(&self.globals.now) {
            return Now::new(fixed, TimeZone::system());
        }
        let zone = TimeZone::system();
        Now::new(zone.to_datetime(jiff::Timestamp::now()), zone)
    }

    /// Today's date.
    pub fn today(&self) -> Date {
        self.now().date()
    }

    /// The language of note content: `--lang`, else the app's setting `ui/language`, else (never
    /// chosen) English, as the app (`dates::uiLanguage()`).
    pub fn language(&self) -> String {
        if !self.globals.lang.is_empty() {
            return self.globals.lang.clone();
        }
        ui_language(&self.settings_value("ui/language")).to_owned()
    }

    pub fn locale(&self) -> UiLocale {
        ui_locale_or(&self.language())
    }

    /// The first day of the week: the notebook's setting once it is open, Monday before.
    pub fn week_start(&self) -> Weekday {
        self.week_start
    }

    /// The active profile name (`""` for the default profile).
    pub(crate) fn profile_name(&self) -> String {
        match self.env("BRULION_PROFILE") {
            Some(profile) if is_valid_profile_name(&profile) => {
                profile.strip_suffix('\n').unwrap_or(&profile).to_owned()
            }
            _ => String::new(),
        }
    }

    /// The profile's organization name ("Brulion" or "Brulion-<profile>").
    pub fn organization_name(&self) -> String {
        brulion_ipc::organization_name(&self.profile_name())
    }

    /// Path to the Tauri desktop app's `shell-state.json` when running on the default profile
    /// without a custom [`Settings`] override.
    pub(crate) fn tauri_shell_state_path(&self) -> Option<String> {
        if self.settings.is_some() || !self.profile_name().is_empty() {
            return None;
        }
        brulion_ipc::profile::tauri_shell_state_path(SettingsPlatform::current(), |k| self.env(k))
    }

    /// Reads `lastVault` and `recentVaults` from the Tauri desktop app's `shell-state.json` when
    /// running on the default profile without a custom [`Settings`] override.
    fn read_tauri_shell_state(&self) -> Option<TauriShellState> {
        let path = self.tauri_shell_state_path()?;
        let bytes = std::fs::read(&path).ok()?;
        let modified = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        let Value::Object(obj) = brulion_qtjson::parse(&bytes).ok()? else {
            return None;
        };
        let last_vault = obj.value("lastVault").to_qstring().trim().to_owned();
        let recent_vaults = obj
            .value("recentVaults")
            .as_array()
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| {
                        let p = item.get("path").to_qstring().trim().to_owned();
                        (!p.is_empty()).then_some(p)
                    })
                    .collect()
            })
            .unwrap_or_default();
        Some(TauriShellState {
            last_vault,
            recent_vaults,
            modified,
        })
    }

    /// Real INI settings derived from the run's environment and profile, or `None` when no home or
    /// config directory variable is present (such as synthetic empty-environment unit tests).
    pub fn default_ini_settings(&self) -> Option<IniSettings> {
        let var = |name: &str| self.env(name).filter(|v| !v.is_empty());
        let env = SettingsEnvironment {
            home: var("HOME").or_else(|| var("USERPROFILE")),
            xdg_config_home: var("XDG_CONFIG_HOME"),
            app_data: var("APPDATA"),
            program_data: var("PROGRAMDATA"),
            android_files_dir: None,
        };
        if env.home.is_none() && env.xdg_config_home.is_none() && env.app_data.is_none() {
            return None;
        }
        Some(IniSettings::new(
            SettingsPlatform::current(),
            &env,
            &self.organization_name(),
            "Brulion",
        ))
    }

    /// A typed value of the app's settings (`QVariant`).
    pub fn settings_variant(&self, key: &str) -> Option<SettingsValue> {
        if let Some(settings) = &self.settings {
            return settings.borrow().variant(key);
        }
        self.default_ini_settings()?.variant(key)
    }

    /// A value of the app's settings, as text ("" when not set).
    ///
    /// For `"vaults/current"`, also consults the Tauri desktop app's `shell-state.json`
    /// (`lastVault`) when `Brulion.ini` has no entry or `shell-state.json` is newer.
    pub fn settings_value(&self, key: &str) -> String {
        if let Some(settings) = &self.settings {
            return settings.borrow().value(key).unwrap_or_default();
        }
        if key == "vaults/current" {
            let ini_hit = self
                .default_ini_settings()
                .and_then(|settings| settings.value_with_mtime(key))
                .filter(|(val, _)| !val.trim().is_empty());
            let tauri_hit = self
                .read_tauri_shell_state()
                .filter(|state| !state.last_vault.is_empty());
            return match (ini_hit, tauri_hit) {
                (Some((ini_val, ini_mtime)), Some(tauri)) => {
                    let tauri_is_newer = tauri
                        .modified
                        .is_some_and(|tm| ini_mtime.is_none_or(|im| tm > im));
                    if tauri_is_newer {
                        tauri.last_vault
                    } else {
                        ini_val
                    }
                }
                (None, Some(tauri)) => tauri.last_vault,
                (Some((ini_val, _)), None) => ini_val,
                (None, None) => String::new(),
            };
        }
        self.default_ini_settings()
            .and_then(|settings| settings.value(key))
            .unwrap_or_default()
    }

    /// Sets a value in the app's settings file (returns `true` when persisted).
    pub fn settings_set_variant(&mut self, key: &str, value: SettingsValue) -> bool {
        if let Some(settings) = &self.settings {
            return settings.borrow_mut().set_variant(key, value);
        }
        let Some(mut ini) = self.default_ini_settings() else {
            return false;
        };
        ini.set_variant(key, value)
    }

    /// Removes a key from the app's settings file (returns `true` when persisted).
    pub fn settings_remove(&mut self, key: &str) -> bool {
        if let Some(settings) = &self.settings {
            return settings.borrow_mut().remove(key);
        }
        let Some(mut ini) = self.default_ini_settings() else {
            return false;
        };
        ini.remove(key)
    }

    /// The app's recent notebook paths (`vaults/recent`), most recent first.
    ///
    /// Also consults the Tauri desktop app's `shell-state.json` (`recentVaults`) when `Brulion.ini`
    /// has none or `shell-state.json` is newer.
    pub fn recent_vaults(&self) -> Vec<String> {
        if let Some(settings) = &self.settings {
            return settings.borrow().recent_vaults();
        }
        let (ini_recent, ini_mtime) = self
            .default_ini_settings()
            .map(|settings| settings.recent_vaults_with_mtime())
            .unwrap_or_else(|| (Vec::new(), None));
        let Some(tauri) = self
            .read_tauri_shell_state()
            .filter(|state| !state.recent_vaults.is_empty())
        else {
            return ini_recent;
        };
        if ini_recent.is_empty() {
            return tauri.recent_vaults;
        }
        let tauri_is_newer = tauri
            .modified
            .is_some_and(|tm| ini_mtime.is_none_or(|im| tm > im));
        let (primary, secondary) = if tauri_is_newer {
            (tauri.recent_vaults, ini_recent)
        } else {
            (ini_recent, tauri.recent_vaults)
        };
        let mut merged = primary;
        for path in secondary {
            if !merged.iter().any(|existing| existing == &path) {
                merged.push(path);
            }
        }
        merged
    }

    /// The app's data folder (`QStandardPaths::AppDataLocation`: shared with the Tauri desktop app
    /// via [`brulion_ipc::profile::app_data_dir`]).
    pub fn app_data_dir(&self) -> String {
        brulion_ipc::profile::app_data_dir(
            SettingsPlatform::current(),
            |name| self.env(name),
            &self.profile_name(),
        )
    }

    /// The app's cache folder (`QStandardPaths::CacheLocation`: `$XDG_CACHE_HOME/Brulion/Brulion`,
    /// else `~/.cache/Brulion/Brulion`, with the profile's organisation name).
    pub fn app_cache_dir(&self) -> String {
        let base = match self.env("XDG_CACHE_HOME").filter(|d| !d.is_empty()) {
            Some(dir) => dir,
            None => format!("{}/.cache", self.env("HOME").unwrap_or_default()),
        };
        format!("{base}/{}/Brulion", self.organization_name()).replace('\\', "/")
    }

    /// Finds the notebook folder (`--vault`, `BRULION_VAULT`, the app's current notebook — or the
    /// last other recent notebook when the app shows its documentation) and checks it is a folder.
    pub fn resolve_vault(&mut self) -> Result<(), CliError> {
        if !self.root.is_empty() {
            return Ok(());
        }
        let (mut path, source) = if !self.globals.vault.trim().is_empty() {
            (self.globals.vault.clone(), "option")
        } else if let Some(env) = self
            .env("BRULION_VAULT")
            .filter(|value| !value.trim().is_empty())
        {
            (env, "environment")
        } else {
            (self.settings_value("vaults/current"), "settings")
        };
        self.source = source.to_owned();
        // The app's documentation ("Brulion Documentation", in Polish "Dokumentacja Brulionu") is
        // for reading, never where quick capture, the journal or reminders go: while it is open,
        // or the app was quit in it, the user's notebook is the last other one — where the app
        // itself starts (AppController).
        if source == "settings" {
            let data = self.app_data_dir();
            let is_docs = |p: &str| !docs_notebook_language(&data, p).is_empty();
            if is_docs(&path) {
                path.clear();
                for candidate in self.recent_vaults() {
                    if !candidate.trim().is_empty() && !is_docs(&candidate) {
                        path = candidate;
                        break;
                    }
                }
                if path.is_empty() {
                    return Err(CliError::new(
                        EXIT_UNAVAILABLE,
                        "no_vault",
                        tr!(
                            "brulion::cli",
                            "The app shows its documentation, not a notebook of yours: give --vault <folder> or set BRULION_VAULT"
                        ),
                    )
                    .detail("source", source));
                }
            }
        }
        if path.trim().is_empty() {
            return Err(CliError::new(
                EXIT_UNAVAILABLE,
                "no_vault",
                tr!(
                    "brulion::cli",
                    "No notebook: give --vault <folder>, set BRULION_VAULT, or open a notebook in the app"
                ),
            ));
        }
        let root = clean_path(&self.absolute_file_path(&self.expand_home(path.trim())));
        match std::fs::metadata(&root) {
            Err(_) => Err(CliError::new(
                EXIT_UNAVAILABLE,
                "vault_missing",
                tr!(
                    "brulion::cli",
                    "The notebook folder %1 does not exist (brulion-cli init <folder> creates one)",
                    root
                ),
            )
            .detail("path", root.as_str())
            .detail("source", self.source.as_str())),
            Ok(info) if !info.is_dir() => Err(CliError::new(
                EXIT_UNAVAILABLE,
                "vault_not_a_folder",
                tr!("brulion::cli", "%1 is not a folder", root),
            )
            .detail("path", root.as_str())
            .detail("source", self.source.as_str())),
            Ok(_) => {
                self.root = root;
                Ok(())
            }
        }
    }

    /// The notebook's folder (after [`Self::resolve_vault`]).
    pub fn vault_root(&self) -> &str {
        &self.root
    }

    /// Where the notebook was named: "option", "environment" or "settings".
    pub fn vault_source(&self) -> &str {
        &self.source
    }

    /// The device's state folder: none with `--no-history`, the one named with `--state-dir`, else
    /// the app's own for this notebook (`notebook::deviceStatePath`).
    pub fn state_dir(&self) -> String {
        if self.globals.no_history {
            return String::new();
        }
        if !self.globals.state_dir.trim().is_empty() {
            return clean_path(
                &self.absolute_file_path(&self.expand_home(self.globals.state_dir.trim())),
            );
        }
        device_state_path(&StdFs::new(), &self.app_data_dir(), &self.root)
    }

    /// The opened notebook (opened on first use over the real file system, with the options the
    /// C++ CLI sets: the device's state folder, the History reason "cli", the index cache unless
    /// `BRULION_NO_INDEX_CACHE` is set, the app's `vaults/followOutsideLinks`).
    pub fn notebook(&mut self) -> Result<&mut Notebook, CliError> {
        if self.notebook.is_none() {
            self.resolve_vault()?;
            let opened = self.open_notebook()?;
            self.notebook = Some(opened);
        }
        match self.notebook.as_mut() {
            Some(notebook) => {
                self.week_start = weekday_of(i32::from(notebook.vault().config().week_starts_on))
                    .unwrap_or(Weekday::Monday);
                Ok(notebook)
            }
            None => Err(CliError::new(
                crate::types::EXIT_INTERNAL,
                "internal",
                tr!("brulion::cli", "Something went wrong"),
            )),
        }
    }

    fn open_notebook(&self) -> Result<Notebook, CliError> {
        let state_dir = self.state_dir();
        // The app's own state folder is the user's alone; one named with --state-dir is as they
        // made it.
        if self.globals.state_dir.trim().is_empty() {
            keep_device_state_private(&state_dir);
        }
        let options = NotebookOptions {
            state_dir,
            watch: self.serving,
            history_reason: "cli".to_owned(),
            workers: WorkerPool::default(),
            index_cache: self.env("BRULION_NO_INDEX_CACHE").is_none(),
            follow_outside_links: self
                .settings_variant("vaults/followOutsideLinks")
                .is_some_and(|v| v.to_bool()),
            app_version: env!("CARGO_PKG_VERSION").to_owned(),
            ..NotebookOptions::default()
        };
        let fs: Arc<dyn VaultFs> = Arc::new(StdFs::new());
        let clock: Arc<dyn VaultClock> = match parse_fixed_now(&self.globals.now)
            .and_then(|fixed| TimeZone::system().to_timestamp(fixed).ok())
        {
            Some(timestamp) => Arc::new(FixedClock {
                now_ms: timestamp.as_millisecond(),
            }),
            None => Arc::new(SystemClock),
        };
        Notebook::open(&self.root, options, fs, clock).map_err(|(kind, message)| {
            let code = match kind {
                OpenError::Missing => "vault_missing",
                OpenError::NotAFolder => "vault_not_a_folder",
                OpenError::None | OpenError::Failed => "vault_unavailable",
            };
            CliError::new(EXIT_UNAVAILABLE, code, message).detail("path", self.root.as_str())
        })
    }

    /// Processes pending watcher events and rescans the opened notebook for external filesystem
    /// changes (created, modified, renamed, or deleted files), syncing any delta into the in-memory
    /// index without re-reading unchanged files. Returns the number of vault changes detected, or
    /// `0` when no notebook is open.
    pub fn refresh_notebook(&mut self) -> usize {
        let Some(nb) = self.notebook.as_mut() else {
            return 0;
        };
        nb.vault().process_pending_events();
        let changes = nb.vault().rescan();
        nb.sync();
        self.week_start =
            weekday_of(i32::from(nb.vault().config().week_starts_on)).unwrap_or(Weekday::Monday);
        changes.len()
    }

    /// Closes the notebook (the MCP server, between runs).
    pub fn close_notebook(&mut self) {
        self.notebook = None;
    }

    /// Standard input as text, read once. Invalid UTF-8 is replaced
    /// ([`Self::stdin_invalid_utf8`]); a leading byte order mark goes.
    pub fn read_stdin(&mut self) -> String {
        if let Some(text) = &self.stdin {
            return text.clone();
        }
        let bytes = (self.stdin_source)();
        let mut text = from_utf8(&bytes);
        // `from_utf8` drops a leading byte order mark: that is no invalid text.
        let body = bytes
            .strip_prefix(b"\xef\xbb\xbf")
            .unwrap_or(bytes.as_slice());
        self.stdin_invalid_utf8 = text.as_bytes() != body;
        if let Some(rest) = text.strip_prefix('\u{feff}') {
            text = rest.to_owned();
        }
        self.stdin = Some(text.clone());
        text
    }

    /// "~/x" → "$HOME/x".
    pub(crate) fn expand_home(&self, path: &str) -> String {
        if path == "~" || path.starts_with("~/") {
            return format!("{}{}", self.env("HOME").unwrap_or_default(), &path[1..]);
        }
        path.to_owned()
    }

    /// `QFileInfo::absoluteFilePath()`: relative to the working folder.
    pub(crate) fn absolute_file_path(&self, path: &str) -> String {
        if path.starts_with('/') || Path::new(path).is_absolute() {
            return path.to_owned();
        }
        let cwd = std::env::current_dir()
            .map(|dir| dir.to_string_lossy().into_owned())
            .unwrap_or_default();
        format!("{cwd}/{path}")
    }
}

/// `^[A-Za-z0-9_-]{1,32}$` (`ipc::isValidProfileName`; PCRE's `$` also stands before a final
/// line feed).
pub fn is_valid_profile_name(name: &str) -> bool {
    let name = name.strip_suffix('\n').unwrap_or(name);
    (1..=32).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// `QDateTime::fromString(text, "yyyy-MM-dd HH:mm")`: exactly that shape, a real date, an hour
/// 00–23 and a minute 00–59.
pub fn parse_fixed_now(text: &str) -> Option<DateTime> {
    let b = text.as_bytes();
    if b.len() != 16 || b[4] != b'-' || b[7] != b'-' || b[10] != b' ' {
        return None;
    }
    let digits = |range: std::ops::Range<usize>| b[range].iter().all(u8::is_ascii_digit);
    let shaped = digits(0..4) && digits(5..7) && digits(8..10);
    if !shaped {
        return None;
    }
    let (year, month, day) = brulion_qt::date_from_iso(text.get(..10)?)?;
    let (hour, minute) = brulion_qt::time_from_hh_mm(text.get(11..)?)?;
    let date = Date::new(
        i16::try_from(year).ok()?,
        i8::try_from(month).ok()?,
        i8::try_from(day).ok()?,
    )
    .ok()?;
    let time = Time::new(i8::try_from(hour).ok()?, i8::try_from(minute).ok()?, 0, 0).ok()?;
    Some(DateTime::from_parts(date, time))
}

/// One command being run: its arguments, its warnings, the helpers commands share (`Call`).
pub struct Call<'a> {
    pub ctx: &'a mut Context,
    pub cmd: &'static Command,
    pub args: Object,
    pub warnings: Vec<Value>,
    /// Set by a helper that failed (it returned nothing); [`Call::failed`] turns it into the
    /// result.
    pub error: Option<CliError>,
    /// The device's write lock, taken by the first write of the call and kept to its end.
    pub(crate) lock: Option<NotebookLock>,
}

impl fmt::Debug for Call<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Call")
            .field("cmd", &self.cmd.def.id)
            .field("args", &self.args)
            .finish_non_exhaustive()
    }
}

impl<'a> Call<'a> {
    pub fn new(ctx: &'a mut Context, cmd: &'static Command, args: Object) -> Self {
        Call {
            ctx,
            cmd,
            args,
            warnings: Vec::new(),
            error: None,
            lock: None,
        }
    }

    // ---- arguments

    /// An argument as text (a number as its digits), "" when missing.
    pub fn str(&self, name: &str) -> String {
        let v = self.args.value(name);
        if v.is_double() {
            v.to_integer().to_string()
        } else {
            v.to_qstring()
        }
    }

    /// Was the argument given (and not an empty text)?
    pub fn has(&self, name: &str) -> bool {
        match self.args.value(name) {
            Value::Undefined => false,
            Value::String(text) => !text.as_str().is_empty(),
            _ => true,
        }
    }

    pub fn flag(&self, name: &str) -> bool {
        self.args.value(name).to_bool()
    }

    /// An integer argument; a whole number of 64 bits is saturated to an `i32`, never wrapped.
    pub fn integer(&self, name: &str, fallback: i32) -> i32 {
        let v = self.args.value(name);
        if v.is_double() {
            return i32::try_from(
                v.to_integer()
                    .clamp(i64::from(i32::MIN), i64::from(i32::MAX)),
            )
            .unwrap_or(fallback);
        }
        string_to_i32(&v.to_qstring()).unwrap_or(fallback)
    }

    /// A Text argument, or standard input with `--stdin`; "" when neither.
    pub fn text(&mut self, name: &str) -> String {
        let from_stdin = self.ctx.globals.stdin_text
            && self
                .cmd
                .def
                .args
                .iter()
                .any(|a| a.name == name && a.from_stdin);
        if !from_stdin {
            return self.str(name);
        }
        let text = self.ctx.read_stdin();
        if self.ctx.stdin_invalid_utf8 {
            self.warn(
                "stdin_invalid_utf8",
                &tr!(
                    "brulion::cli",
                    "Standard input was not valid UTF-8: invalid bytes were replaced"
                ),
                Object::new(),
            );
        }
        text
    }

    pub fn dry_run(&self) -> bool {
        self.ctx.globals.dry_run
    }

    // ---- results

    pub fn ok(&self, value: impl Into<Value>, text: &str) -> CommandResult {
        CommandResult {
            value: value.into(),
            text: text.to_owned(),
            ..CommandResult::default()
        }
    }

    pub fn fail(&self, exit: i32, code: &str, message: &str, details: Object) -> CommandResult {
        CommandResult::failure(CliError::new(exit, code, message).with_details(details))
    }

    /// The error a helper recorded (else "internal").
    pub fn failed(&self) -> CommandResult {
        CommandResult::failure(self.error.clone().unwrap_or_else(|| {
            CliError::new(
                crate::types::EXIT_INTERNAL,
                "internal",
                tr!("brulion::cli", "Something went wrong"),
            )
        }))
    }

    /// Records an error for [`Self::failed`] and lets a helper return nothing.
    pub fn set_error(&mut self, exit: i32, code: &str, message: &str, details: Object) {
        self.error = Some(CliError::new(exit, code, message).with_details(details));
    }

    /// Adds a warning (once: the same warning twice is one).
    pub fn warn(&mut self, code: &str, message: &str, details: Object) {
        push_warning(&mut self.warnings, code, message, details);
    }

    // ---- dates

    /// A day: "" = today, an ISO date or a date phrase (Polish, English, German).
    pub fn date(&mut self, phrase: &str) -> Option<Date> {
        let t = phrase.trim();
        if t.is_empty() {
            return Some(self.ctx.today());
        }
        if let Some(iso) = parse_iso_date(t) {
            return Some(iso);
        }
        let found =
            parse_natural_date(t, &self.ctx.now(), self.ctx.week_start(), self.ctx.locale());
        if let Some(found) = found
            && surrounded_by_spaces(t, &found)
        {
            return Some(found.spec.date); // a date with nothing but spaces around it
        }
        let mut examples = Vec::new();
        for e in ["dziś", "wczoraj", "w piątek", "2026-10-15", "next monday"] {
            examples.push(Value::from(e));
        }
        let mut details = Object::new();
        details.insert("phrase", t);
        details.insert("examples", examples);
        self.set_error(
            EXIT_PARSE,
            "date_not_understood",
            &tr!("brulion::cli", "Not a date: %1", t),
            details,
        );
        None
    }

    /// A date with an optional time ("jutro 9:00", "2026-10-15 18:30"); a time-only phrase is
    /// today or tomorrow. Words that are no date make a warning.
    pub fn date_spec(&mut self, phrase: &str, arg_name: &str) -> Option<DateSpec> {
        let t = phrase.trim();
        if let Some(spec) = parse_date_spec(t) {
            return Some(spec);
        }
        let found =
            parse_natural_date(t, &self.ctx.now(), self.ctx.week_start(), self.ctx.locale());
        let Some(found) = found else {
            let mut examples = Vec::new();
            for e in [
                "jutro 9:00",
                "w piątek o 18",
                "2026-10-15 09:00",
                "tomorrow 6pm",
            ] {
                examples.push(Value::from(e));
            }
            let mut details = Object::new();
            details.insert("argument", arg_name);
            details.insert("phrase", t);
            details.insert("examples", examples);
            self.set_error(
                EXIT_PARSE,
                "date_not_understood",
                &tr!("brulion::cli", "Not a date: %1", t),
                details,
            );
            return None;
        };
        let ignored = strip_natural_date(t, &found).trim().to_owned();
        if !ignored.is_empty() {
            let mut details = Object::new();
            details.insert("argument", arg_name);
            details.insert("ignored", ignored.as_str());
            let option = option_name(arg_name);
            self.warn(
                "ignored_words",
                &tr!(
                    "brulion::cli",
                    "Words that are no date were ignored in %1: %2",
                    option,
                    ignored
                ),
                details,
            );
        }
        Some(found.spec)
    }
}

/// A warning `{code, message, details?}` added to `warnings` once (the same warning twice is one).
pub(crate) fn push_warning(warnings: &mut Vec<Value>, code: &str, message: &str, details: Object) {
    let mut w = Object::new();
    w.insert("code", code);
    w.insert("message", message);
    if !details.is_empty() {
        w.insert("details", details);
    }
    let w = Value::Object(w);
    if !warnings.contains(&w) {
        warnings.push(w);
    }
}

/// A phrase that is a date and nothing else but spaces around it.
fn surrounded_by_spaces(text: &str, found: &NaturalDate) -> bool {
    let before = text.get(..found.start).unwrap_or("x");
    let after = text.get(found.end()..).unwrap_or("x");
    before.trim().is_empty() && after.trim().is_empty()
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;
    use crate::registry::find_command;
    use crate::types::EXIT_PARSE;

    struct MapSettings(HashMap<&'static str, &'static str>);

    impl Settings for MapSettings {
        fn value(&self, key: &str) -> Option<String> {
            self.0.get(key).map(|v| (*v).to_owned())
        }
    }

    fn no_env() -> Environment {
        Box::new(|_| None)
    }

    #[test]
    fn the_fixed_clock() {
        let rows: &[(&str, bool)] = &[
            ("2026-10-14 10:30", true),
            ("2026-02-29 10:30", false), // 2026 is no leap year
            ("2028-02-29 00:00", true),
            ("2026-10-14 24:00", false),
            ("2026-10-14 10:60", false),
            ("2026-10-14T10:30", false),
            ("2026-10-14 10:30:00", false),
            ("2026-1-14 10:30", false),
            ("2026/10/14 10:30", false),
            ("2026", false),
            ("", false),
            ("żółw żółw żółwżółw", false),
        ];
        for &(text, valid) in rows {
            assert_eq!(parse_fixed_now(text).is_some(), valid, "{text:?}");
        }
        let fixed = parse_fixed_now("2026-10-14 10:30").expect("valid");
        assert_eq!((fixed.hour(), fixed.minute()), (10, 30));
        let mut ctx = Context::new().with_environment(no_env());
        ctx.globals.now = "2026-10-14 10:30".to_owned();
        assert_eq!(ctx.now().datetime, fixed);
        assert_eq!(ctx.today().to_string(), "2026-10-14");
    }

    #[test]
    fn profile_names() {
        for name in ["zrzuty", "A_b-9", "x", &"a".repeat(32), "name\n"] {
            assert!(is_valid_profile_name(name), "{name:?}");
        }
        for name in ["", "../Brulion", "a b", "żółw", &"a".repeat(33), "a\nb"] {
            assert!(!is_valid_profile_name(name), "{name:?}");
        }
    }

    #[test]
    fn language_from_the_options_then_the_settings() {
        let settings = MapSettings(HashMap::from([("ui/language", "pl")]));
        let mut ctx = Context::new()
            .with_environment(no_env())
            .with_settings(Box::new(settings));
        assert_eq!(ctx.language(), "pl");
        ctx.globals.lang = "de".to_owned();
        assert_eq!(ctx.language(), "de");
        // Never chosen: English.
        let ctx = Context::new().with_environment(no_env());
        assert_eq!(ctx.language(), "en");
        assert_eq!(ctx.week_start(), Weekday::Monday);
    }

    #[test]
    fn the_notebook_is_found_from_the_option_the_environment_or_the_settings() {
        let temp = std::env::temp_dir()
            .to_string_lossy()
            .trim_end_matches('/')
            .to_owned();
        // The option wins.
        let mut ctx = Context::new().with_environment(Box::new(|name| {
            (name == "BRULION_VAULT").then(|| "/nie/ma".to_owned())
        }));
        ctx.globals.vault = temp.clone();
        ctx.resolve_vault().expect("exists");
        assert_eq!(ctx.vault_root(), temp);
        assert_eq!(ctx.vault_source(), "option");
        // The environment next.
        let value = temp.clone();
        let mut ctx = Context::new().with_environment(Box::new(move |name| {
            (name == "BRULION_VAULT").then(|| value.clone())
        }));
        ctx.resolve_vault().expect("exists");
        assert_eq!(ctx.vault_source(), "environment");
        // Then the app's current notebook.
        let settings = MapSettings(HashMap::from([(
            "vaults/current",
            Box::leak(temp.clone().into_boxed_str()) as &'static str,
        )]));
        let mut ctx = Context::new()
            .with_environment(no_env())
            .with_settings(Box::new(settings));
        ctx.resolve_vault().expect("exists");
        assert_eq!(ctx.vault_source(), "settings");
        // A path is cleaned and a file is no notebook.
        let mut ctx = Context::new().with_environment(no_env());
        ctx.globals.vault = format!("{temp}/./");
        ctx.resolve_vault().expect("exists");
        assert_eq!(ctx.vault_root(), temp);
        let file = std::env::temp_dir().join(format!("brulion-cli-file-{}", std::process::id()));
        std::fs::write(&file, "x").expect("a file");
        let mut ctx = Context::new().with_environment(no_env());
        ctx.globals.vault = file.to_string_lossy().into_owned();
        let error = ctx.resolve_vault().expect_err("a file");
        assert_eq!(error.code, "vault_not_a_folder");
        assert_eq!(error.exit, EXIT_UNAVAILABLE);
        let _ = std::fs::remove_file(file);
        // "~/…" is the home folder's.
        let mut ctx = Context::new().with_environment(Box::new(|name| {
            (name == "HOME").then(|| "/nie/ma/domu".to_owned())
        }));
        ctx.globals.vault = "~/Notatki".to_owned();
        let error = ctx.resolve_vault().expect_err("no such folder");
        assert_eq!(error.code, "vault_missing");
        assert_eq!(
            error.details.value("path").to_qstring(),
            "/nie/ma/domu/Notatki"
        );
        // Nothing named: no_vault.
        let mut ctx = Context::new().with_environment(no_env());
        assert_eq!(ctx.resolve_vault().expect_err("none").code, "no_vault");
        let _ = temp;
    }

    #[test]
    fn standard_input() {
        let mut ctx = Context::new()
            .with_environment(no_env())
            .with_stdin_source(Box::new(|| b"\xEF\xBB\xBFzolc\xFF\n".to_vec()));
        let text = ctx.read_stdin();
        assert!(text.starts_with("zolc"), "{text:?}");
        assert!(text.ends_with("\u{fffd}\n"), "{text:?}");
        assert!(ctx.stdin_invalid_utf8);
        // Read once.
        assert_eq!(ctx.read_stdin(), text);
        let mut ctx = Context::new().with_environment(no_env());
        ctx.set_stdin("żółw");
        assert_eq!(ctx.read_stdin(), "żółw");
        assert!(!ctx.stdin_invalid_utf8);
        // A byte order mark alone is no invalid text (PowerShell and Notepad write one).
        let mut ctx = Context::new()
            .with_environment(no_env())
            .with_stdin_source(Box::new(|| {
                b"\xEF\xBB\xBFza\xC5\xBC\xC3\xB3\xC5\x82\xC4\x87\n".to_vec()
            }));
        assert_eq!(ctx.read_stdin(), "zażółć\n");
        assert!(!ctx.stdin_invalid_utf8);
    }

    fn new_call<'a>(ctx: &'a mut Context, id: &str, args: Object) -> Call<'a> {
        Call::new(ctx, find_command(id).expect("a command"), args)
    }

    #[test]
    fn arguments_of_a_call() {
        let mut ctx = Context::new().with_environment(no_env());
        let mut args = Object::new();
        args.insert("text", "żółw");
        args.insert("limit", 7);
        args.insert("blocks", true);
        args.insert("empty", "");
        args.insert("huge", i64::MAX);
        args.insert("number", "42");
        let call = new_call(&mut ctx, "search", args);
        assert_eq!(call.str("text"), "żółw");
        assert_eq!(call.str("limit"), "7");
        assert_eq!(call.str("missing"), "");
        assert!(call.has("text") && call.has("limit"));
        assert!(!call.has("empty"), "an empty text is not given");
        assert!(!call.has("missing"));
        assert!(call.flag("blocks"));
        assert!(!call.flag("text"));
        assert_eq!(call.integer("limit", 1), 7);
        assert_eq!(call.integer("number", 1), 42);
        assert_eq!(call.integer("text", 1), 1);
        assert_eq!(call.integer("missing", 9), 9);
        // Saturated, never wrapped.
        assert_eq!(call.integer("huge", 0), i32::MAX);
    }

    #[test]
    fn text_from_standard_input_and_warnings() {
        let mut ctx = Context::new()
            .with_environment(no_env())
            .with_stdin_source(Box::new(|| b"a\xFFb".to_vec()));
        ctx.globals.stdin_text = true;
        let mut args = Object::new();
        args.insert("text", "z argumentu");
        let mut call = new_call(&mut ctx, "capture", args);
        // `capture`'s text may come from standard input.
        assert_eq!(call.text("text"), "a\u{fffd}b");
        assert_eq!(call.warnings.len(), 1);
        // The same warning is kept once.
        let _ = call.text("text");
        assert_eq!(call.warnings.len(), 1);
        assert_eq!(
            call.warnings[0].get("code").to_qstring(),
            "stdin_invalid_utf8"
        );
        // An argument that cannot come from standard input stays as given.
        let mut ctx = Context::new().with_environment(no_env());
        ctx.globals.stdin_text = true;
        let mut args = Object::new();
        args.insert("ref", "Dom");
        let mut call = new_call(&mut ctx, "page.read", args);
        assert_eq!(call.text("ref"), "Dom");
        // Errors are recorded for `failed()`.
        assert_eq!(
            call.failed().error.map(|e| e.code),
            Some("internal".to_owned())
        );
        call.set_error(3, "not_found", "No page", Object::new());
        let failed = call.failed();
        assert_eq!(failed.error.as_ref().map(|e| e.exit), Some(3));
    }

    #[test]
    fn dates_of_a_call() {
        let mut ctx = Context::new().with_environment(no_env());
        ctx.globals.now = "2026-10-14 10:30".to_owned();
        ctx.globals.lang = "pl".to_owned();
        let mut call = new_call(&mut ctx, "journal.read", Object::new());
        // "" is today, an ISO date as it is, a phrase read as the app reads it.
        assert_eq!(
            call.date("").map(|d| d.to_string()),
            Some("2026-10-14".to_owned())
        );
        assert_eq!(
            call.date("2026-12-24").map(|d| d.to_string()),
            Some("2026-12-24".to_owned())
        );
        assert_eq!(
            call.date("  wczoraj ").map(|d| d.to_string()),
            Some("2026-10-13".to_owned())
        );
        // Words around the date are no day.
        assert_eq!(call.date("kupić mleko wczoraj"), None);
        let error = call.error.take().expect("an error");
        assert_eq!(error.exit, EXIT_PARSE);
        assert_eq!(error.code, "date_not_understood");
        assert_eq!(error.message, "Not a date: kupić mleko wczoraj");
        assert_eq!(error.details.value("examples").to_array().len(), 5);
        // A date with a time; ignored words are a warning.
        let spec = call.date_spec("jutro 9:00", "due").expect("a date");
        assert_eq!(spec.to_string(), "2026-10-15 09:00");
        assert!(call.warnings.is_empty());
        let spec = call
            .date_spec("Kupić mleko jutro 9:00", "due")
            .expect("a date");
        assert_eq!(spec.to_string(), "2026-10-15 09:00");
        assert_eq!(call.warnings.len(), 1);
        assert_eq!(call.warnings[0].get("code").to_qstring(), "ignored_words");
        assert_eq!(
            call.warnings[0].get("details").get("argument").to_qstring(),
            "due"
        );
        assert_eq!(
            call.warnings[0].get("details").get("ignored").to_qstring(),
            "Kupić mleko"
        );
        assert_eq!(
            call.warnings[0].get("message").to_qstring(),
            "Words that are no date were ignored in --due: Kupić mleko"
        );
        // Not a date at all.
        assert_eq!(call.date_spec("nic", "remind"), None);
        let error = call.error.take().expect("an error");
        assert_eq!(error.details.value("argument").to_qstring(), "remind");
    }

    #[test]
    fn ini_settings_read_write_and_docs_fallback() {
        let base =
            std::env::temp_dir().join(format!("brulion-cli-context-ini-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let config = base.join("config");
        let data = base.join("data");
        let real_vault = base.join("Notatki");
        std::fs::create_dir_all(&real_vault).expect("vault dir");
        // Write settings through IniSettings into the platform-appropriate settings path.
        let home_str = base.to_string_lossy().into_owned();
        let config_str = config.to_string_lossy().into_owned();
        let data_str = data.to_string_lossy().into_owned();
        let make_env = |profile: Option<&'static str>| -> Environment {
            let h = home_str.clone();
            let c = config_str.clone();
            let d = data_str.clone();
            Box::new(move |name| match name {
                "HOME" | "USERPROFILE" => Some(h.clone()),
                "XDG_CONFIG_HOME" | "APPDATA" => Some(c.clone()),
                "XDG_DATA_HOME" => Some(d.clone()),
                "BRULION_PROFILE" => profile.map(str::to_owned),
                _ => None,
            })
        };

        // Reading missing settings never creates the INI file.
        let mut ctx = Context::new().with_environment(make_env(None));
        let ini_path = ctx
            .default_ini_settings()
            .and_then(|s| s.file_path().map(str::to_owned))
            .expect("ini path");
        assert_eq!(ctx.settings_value("ui/language"), "");
        assert!(!Path::new(&ini_path).exists());

        // Write language, followOutsideLinks, current = docs notebook, and recent = [docs, real].
        let docs = format!("{}/Dokumentacja Brulionu", ctx.app_data_dir());
        std::fs::create_dir_all(&docs).expect("docs dir");
        let real_vault_str = real_vault.to_string_lossy().replace('\\', "/");
        let recent = SettingsValue::List(vec![
            SettingsValue::map([("path", SettingsValue::String(docs.clone()))]),
            SettingsValue::map([("path", SettingsValue::String(real_vault_str.clone()))]),
        ]);
        assert!(ctx.settings_set_variant("ui/language", SettingsValue::String("pl".to_owned())));
        assert!(ctx.settings_set_variant("vaults/followOutsideLinks", SettingsValue::Bool(true)));
        assert!(ctx.settings_set_variant("vaults/current", SettingsValue::String(docs)));
        assert!(ctx.settings_set_variant("vaults/recent", recent));
        assert!(Path::new(&ini_path).exists());
        assert_eq!(ctx.language(), "pl");
        assert!(
            ctx.settings_variant("vaults/followOutsideLinks")
                .is_some_and(|v| v.to_bool())
        );

        // Current is docs -> resolves to the first non-docs recent notebook.
        ctx.resolve_vault().expect("fallback to recent");
        assert_eq!(ctx.vault_source(), "settings");
        assert_eq!(ctx.vault_root(), clean_path(&real_vault_str));

        // Removing a key persists cleanly.
        assert!(ctx.settings_remove("ui/language"));
        assert_eq!(ctx.settings_value("ui/language"), "");

        // Separate profile uses Brulion-<profile>.
        let mut profiled = Context::new().with_environment(make_env(None));
        profiled.globals.profile = "work".to_owned();
        let profile_ini = profiled
            .default_ini_settings()
            .and_then(|s| s.file_path().map(str::to_owned))
            .expect("profile ini");
        assert!(profile_ini.contains("Brulion-work"), "{profile_ini}");
        assert_eq!(profiled.settings_value("vaults/current"), "");

        let _ = std::fs::remove_dir_all(&base);
    }

    struct FullSettings {
        values: HashMap<String, String>,
        recent: Vec<String>,
    }

    impl Settings for FullSettings {
        fn value(&self, key: &str) -> Option<String> {
            self.values.get(key).cloned()
        }

        fn recent_vaults(&self) -> Vec<String> {
            self.recent.clone()
        }
    }

    #[test]
    fn documentation_of_either_language_is_no_notebook() {
        let base = std::env::temp_dir().join(format!("brulion-cli-docs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("data");
        let app_data = data.join("Brulion/Brulion");
        let english = app_data.join("Brulion Documentation");
        let polish = app_data.join("Dokumentacja Brulionu");
        let user_vault = base.join("Notatki");
        std::fs::create_dir_all(&english).expect("english docs");
        std::fs::create_dir_all(&polish).expect("polish docs");
        std::fs::create_dir_all(&user_vault).expect("user vault");
        let data_str = data.to_string_lossy().into_owned();
        let en_str = english.to_string_lossy().into_owned();
        let pl_str = polish.to_string_lossy().into_owned();
        let vault_str = user_vault.to_string_lossy().into_owned();

        // English docs current, Polish + English docs before user's notebook in recent:
        // resolves to user's notebook.
        let data_env = data_str.clone();
        let settings = FullSettings {
            values: HashMap::from([("vaults/current".to_owned(), en_str.clone())]),
            recent: vec![pl_str.clone(), en_str.clone(), vault_str.clone()],
        };
        let mut ctx = Context::new()
            .with_environment(Box::new(move |k| {
                (k == "XDG_DATA_HOME").then(|| data_env.clone())
            }))
            .with_settings(Box::new(settings));
        ctx.resolve_vault().expect("falls back to user notebook");
        assert_eq!(ctx.vault_root(), clean_path(&vault_str));

        // Polish docs with trailing slash current, only English docs in recent: refused (no_vault).
        let data_env = data_str;
        let settings = FullSettings {
            values: HashMap::from([("vaults/current".to_owned(), format!("{pl_str}/"))]),
            recent: vec![en_str],
        };
        let mut ctx = Context::new()
            .with_environment(Box::new(move |k| {
                (k == "XDG_DATA_HOME").then(|| data_env.clone())
            }))
            .with_settings(Box::new(settings));
        let err = ctx.resolve_vault().expect_err("refuses docs only");
        assert_eq!(err.exit, EXIT_UNAVAILABLE);
        assert_eq!(err.code, "no_vault");

        let _ = std::fs::remove_dir_all(base);
    }

    #[cfg(unix)]
    #[test]
    fn outside_folder_links_as_the_app() {
        use std::os::unix::fs::symlink;

        let base = std::env::temp_dir().join(format!("brulion-cli-symlink-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let vault_dir = base.join("Notatnik");
        let outside = base.join("poza notatnikiem");
        std::fs::create_dir_all(&vault_dir).expect("vault dir");
        std::fs::create_dir_all(&outside).expect("outside dir");
        std::fs::write(vault_dir.join("Dom.md"), "- dom\n").expect("dom");
        std::fs::write(outside.join("Plan.md"), "- plan zażółć\n").expect("plan");
        symlink(&outside, vault_dir.join("Dokumenty")).expect("symlink");

        let vault_str = vault_dir.to_string_lossy().into_owned();
        // Default: outside folder links are not followed (only Dom.md).
        let mut ctx = Context::new().with_environment(no_env());
        ctx.globals.vault = vault_str.clone();
        ctx.globals.no_history = true;
        let nb = ctx.notebook().expect("open");
        assert_eq!(nb.vault().markdown_files().len(), 1);

        // With vaults/followOutsideLinks=true: both Dom.md and Dokumenty/Plan.md are seen.
        let settings = FullSettings {
            values: HashMap::from([("vaults/followOutsideLinks".to_owned(), "true".to_owned())]),
            recent: Vec::new(),
        };
        let mut ctx = Context::new()
            .with_environment(no_env())
            .with_settings(Box::new(settings));
        ctx.globals.vault = vault_str;
        ctx.globals.no_history = true;
        let nb = ctx.notebook().expect("open");
        assert_eq!(nb.vault().markdown_files().len(), 2);

        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn tauri_shell_state_provides_current_vault_when_ini_missing_or_older() {
        let base =
            std::env::temp_dir().join(format!("brulion-cli-tauri-state-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let home = base.join("home");
        let cfg = base.join("config");
        let vault_a = base.join("VaultA");
        let vault_b = base.join("VaultB");
        std::fs::create_dir_all(&home).expect("home");
        std::fs::create_dir_all(&cfg).expect("cfg");
        std::fs::create_dir_all(&vault_a).expect("vault_a");
        std::fs::create_dir_all(&vault_b).expect("vault_b");

        let home_str = home.to_string_lossy().into_owned();
        let cfg_str = cfg.to_string_lossy().into_owned();
        let va_str = vault_a.to_string_lossy().into_owned();
        let vb_str = vault_b.to_string_lossy().into_owned();

        let make_env = |profile: Option<&'static str>| -> Environment {
            let h = home_str.clone();
            let c = cfg_str.clone();
            Box::new(move |k| match k {
                "HOME" | "USERPROFILE" => Some(h.clone()),
                "XDG_CONFIG_HOME" | "APPDATA" => Some(c.clone()),
                "BRULION_PROFILE" => profile.map(str::to_owned),
                _ => None,
            })
        };

        let tauri_state_path = brulion_ipc::profile::tauri_shell_state_path(
            SettingsPlatform::current(),
            |k| match k {
                "HOME" | "USERPROFILE" => Some(home_str.clone()),
                "XDG_CONFIG_HOME" | "APPDATA" => Some(cfg_str.clone()),
                _ => None,
            },
        )
        .expect("tauri state path");
        let tauri_path = Path::new(&tauri_state_path);
        std::fs::create_dir_all(tauri_path.parent().unwrap()).expect("tauri dir");

        // 1. No Brulion.ini, only Tauri shell-state.json -> resolves VaultA.
        let tauri_json_a = format!(
            r#"{{"lastVault":"{}","recentVaults":[{{"name":"VaultA","path":"{}","lastOpened":"2026-12-10"}}]}}"#,
            va_str.replace('\\', "/"),
            va_str.replace('\\', "/"),
        );
        std::fs::write(tauri_path, &tauri_json_a).expect("write tauri state");

        let mut ctx = Context::new().with_environment(make_env(None));
        assert_eq!(
            ctx.settings_value("vaults/current"),
            va_str.replace('\\', "/")
        );
        assert_eq!(ctx.recent_vaults(), vec![va_str.replace('\\', "/")]);
        ctx.resolve_vault().expect("resolves tauri lastVault");
        assert_eq!(ctx.vault_root(), clean_path(&va_str));
        assert_eq!(ctx.vault_source(), "settings");

        // Named profile must NOT read default Tauri shell-state.json.
        let profiled = Context::new().with_environment(make_env(Some("other")));
        assert_eq!(profiled.settings_value("vaults/current"), "");

        // 2. Write a newer Brulion.ini pointing to VaultB -> INI wins.
        std::thread::sleep(std::time::Duration::from_millis(25));
        let mut ini_ctx = Context::new().with_environment(make_env(None));
        assert!(
            ini_ctx.settings_set_variant("vaults/current", SettingsValue::String(vb_str.clone()),)
        );
        assert_eq!(ini_ctx.settings_value("vaults/current"), vb_str);

        // 3. Rewrite Tauri shell-state.json newer than Brulion.ini -> Tauri wins.
        std::thread::sleep(std::time::Duration::from_millis(25));
        std::fs::write(tauri_path, &tauri_json_a).expect("rewrite newer tauri state");
        let fresh = Context::new().with_environment(make_env(None));
        assert_eq!(
            fresh.settings_value("vaults/current"),
            va_str.replace('\\', "/")
        );

        let _ = std::fs::remove_dir_all(base);
    }
}
