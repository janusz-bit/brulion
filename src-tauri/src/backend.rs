//! Pure-Rust, Tauri-independent application backend (`AppBackend`) delegating all 49 JSON-RPC
//! methods and reactive `ShellEvent`s directly to [`brulion_app_shell::AppShell`].
//!
//! Tauri-specific host responsibilities layered cleanly around `AppShell`:
//! * OS filesystem (`brulion_vault::StdFs`) and wall/monotonic clock (`brulion_host::Clock`),
//! * compile-time platform detection (`PlatformKind`) for Linux/macOS/Windows/Android/iOS,
//! * persisted `recentVaults` / `lastVault` state in the platform config directory (`crate::paths`),
//! * native watcher lifecycle transitions (`vault.open` / `vault.create` / `vault.close`), and
//! * external filesystem watcher refresh (`on_external_change` / `on_watcher_events`) with
//!   own-write echo filtering so per-page editor undo/redo stacks stay intact.

#![forbid(unsafe_code)]

use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use brulion_app_shell::{
    AppSettingsSnapshot, AppShell, ConflictsResolveResult, DeviceStateConfig,
    ExtensionAppOverlayDto, ExternalChange, ExternalChangeKind, ExternalChangesApplied,
    IndexCacheStep, IndexLoadStats, JournalListResult, NotificationKind, PlatformKind,
    QuickCaptureResult, RecentVault, ResolvedOpenRef, RpcError, ShellConfig, ShellEvent,
    SyncStateKind, SyncStatus, ThemeResponse, UiLanguage, UpcomingReminder, VaultChangeReason,
    VaultDeleteResult, VaultDocsResult, VaultStatus, WorkerJob, WorkerPool, is_docs_vault_path,
};
use brulion_extensions::appapi::ThemeLayer;
use brulion_extensions::events::Origin;
use brulion_host::Clock;
use brulion_reminders::ScheduledNotification;
use brulion_vault::{StdFs, VaultFs};
use jiff::tz::TimeZone;
use serde_json::{Value, json};

pub(crate) use brulion_app_host::SystemHostClock;

use crate::blood_engine::{BloodDispatchContext, BloodEngine, BloodEngineMode, BloodEngineStatus};
use crate::extensions_vm::VmNotebook;
use crate::legacy_qt::{LegacyQtSource, apply_legacy_qt_import_if_needed};
use crate::paths::{
    PersistedAiConfig, PersistedPluginProfileOverrides, PersistedSyncConfig, PersistedVaultState,
    SyncProviderKind, load_vault_state, normalize_root_str, save_vault_state,
};
use crate::reactions::ReactionFeed;
use crate::startup::StartupTimeline;
use crate::watch::{FsEventDto, FsEventType};

/// Maximum time after an RPC write during which a matching watcher event for the exact written
/// path is treated as an echo of our own atomic save rather than an external modification.
const OWN_WRITE_ECHO_WINDOW: Duration = Duration::from_millis(1500);

/// The most threads opening a notebook borrows: with four the C++ loader was 2.7× as fast as on
/// one, the merge on the opening thread being what is left (docs/PERFORMANCE.md L1).
const MAX_INDEX_LOAD_WORKERS: usize = 4;

/// How many threads read, decode and parse the notes when a notebook opens on a device with
/// `cores` of them: one fewer (the opening thread merges what they prepare), at least one, at
/// most [`MAX_INDEX_LOAD_WORKERS`].
fn index_load_worker_count(cores: usize) -> usize {
    cores.saturating_sub(1).clamp(1, MAX_INDEX_LOAD_WORKERS)
}

/// Runs one worker of an open (its loop over the notes) on a `brulion-index-load` thread that ends
/// with it. A thread that cannot be started leaves its job undone — the opening thread reads and
/// parses the notes no worker took (`IndexLoader::finish`); running the job there instead would
/// wait for room only the merge after it makes.
fn run_on_index_load_thread(job: WorkerJob) {
    let spawned = std::thread::Builder::new()
        .name("brulion-index-load".to_owned())
        .spawn(job);
    if let Err(e) = spawned {
        log::warn!("cannot start an index load thread ({e}); the open reads those notes itself");
    }
}

/// The threads the app lends the shell to open a notebook (desktop and Android;
/// `ShellConfig::index_load_workers`, docs/PERFORMANCE.md "Cold start on worker threads").
pub(crate) fn index_load_workers() -> WorkerPool {
    let cores = std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get);
    WorkerPool::new(index_load_worker_count(cores), run_on_index_load_thread)
}

/// Resolves desktop Hunspell dictionary search directories (empty on Android/iOS, where the
/// WebView's native spell checker handles underlining by default).
fn desktop_spell_dictionary_dirs() -> Vec<String> {
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        let app_dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(Path::to_path_buf));
        let dirs = brulion_spell::system_dictionary_dirs(app_dir.as_deref());
        let found = brulion_spell::find_dictionaries(&dirs);
        // Only when nothing was found: what each folder looked in holds.
        let contents: Vec<String> = if found.is_empty() {
            dirs.iter().map(|d| folder_contents(d)).collect()
        } else {
            Vec::new()
        };
        crate::startup::emit(&spell_dictionaries_line(
            app_dir.as_deref(),
            &dirs,
            &contents,
            &found,
        ));
        dirs.into_iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect()
    }
    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        Vec::new()
    }
}

/// What a folder holds, for [`spell_dictionaries_line`]: `missing`, the error that kept it from
/// being read, or its first few names.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn folder_contents(dir: &Path) -> String {
    const SHOWN: usize = 8;
    match std::fs::read_dir(dir) {
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => "missing".to_owned(),
        Err(err) => format!("unreadable: {err}"),
        Ok(entries) => {
            let mut names: Vec<String> = entries
                .filter_map(Result::ok)
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect();
            names.sort();
            let count = names.len();
            names.truncate(SHOWN);
            match count {
                0 => "empty".to_owned(),
                n if n > SHOWN => format!("{}, … {n} in all", names.join(", ")),
                _ => names.join(", "),
            }
        }
    }
}

/// The start-up line that says which spelling dictionaries the app found (stderr and the
/// diagnostics log): each language's dictionary and its file, else every folder looked in — what
/// a missing underline on a user's machine, or on a test runner, is explained by.
///
/// `contents` says, folder by folder, what each holds ([`folder_contents`]); it may be shorter.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn spell_dictionaries_line(
    app_dir: Option<&Path>,
    dirs: &[PathBuf],
    contents: &[String],
    found: &[brulion_spell::SpellDictionary],
) -> String {
    let next_to = app_dir.map_or_else(
        || "no folder of the app".to_owned(),
        |d| format!("app in {}", d.display()),
    );
    if found.is_empty() {
        let searched: Vec<String> = dirs
            .iter()
            .enumerate()
            .map(|(i, d)| match contents.get(i) {
                Some(what) => format!("{} ({what})", d.display()),
                None => d.display().to_string(),
            })
            .collect();
        return format!(
            "spell: no dictionaries ({next_to}); looked in {}",
            if searched.is_empty() {
                "no folders".to_owned()
            } else {
                searched.join(", ")
            }
        );
    }
    let list: Vec<String> = found
        .iter()
        .map(|d| format!("{} {} ({})", d.language, d.name, d.aff_path.display()))
        .collect();
    format!(
        "spell: dictionaries {} ({next_to}; {} folders looked in)",
        list.join(", "),
        dirs.len()
    )
}

/// Resolves [`ShellConfig::device_state`] for `platform`: `<app data>/vaults/<vault id>`, each
/// folder the user's alone (`brulion_notebook::keep_device_state_private`).
///
/// * **Desktop** (`Linux`, `Macos`, `Windows`): uses `shared_app_data_dir` — the data folder
///   `brulion-cli` computes for the same profile (`brulion_ipc::profile::app_data_dir`:
///   `~/.local/share/Brulion/Brulion` on Linux), not Tauri's own `app_data_dir` — so the app and
///   the command line use one folder for a notebook and share its version history, local store,
///   App Lock file, index cache, and write lock.
/// * **Android**: uses `android_app_data_dir` (`app.path().app_data_dir()`, i.e.
///   `Context.getDataDir()`, backup domain `root`) so each notebook's device state
///   (`applock.json`, `store.json`, version history, `index-cache.bin`) stays in private app
///   storage rather than inside `<notebook>/.brulion/state` of a synced folder.
///   `brulion_backup_rules.xml` and `brulion_data_extraction_rules.xml` exclude `vaults` from
///   Android Auto Backup and device-to-device transfer.
/// * **iOS / Web**, or when the selected folder is missing or not absolute: returns `None`,
///   keeping each notebook's state in its own `.brulion/state`.
pub fn device_state_config_for_platform(
    platform: PlatformKind,
    shared_app_data_dir: &str,
    android_app_data_dir: Option<&Path>,
) -> Option<DeviceStateConfig> {
    let raw_dir = match platform {
        PlatformKind::Ios | PlatformKind::Web => return None,
        PlatformKind::Android => android_app_data_dir?.to_str()?,
        PlatformKind::Linux | PlatformKind::Macos | PlatformKind::Windows => shared_app_data_dir,
    };
    let app_data_dir = raw_dir.trim().replace('\\', "/");
    let is_absolute = Path::new(&app_data_dir).is_absolute()
        || (platform == PlatformKind::Android && app_data_dir.starts_with('/'));
    if !is_absolute {
        return None;
    }
    Some(DeviceStateConfig {
        app_data_dir,
        keep_private: Some(brulion_notebook::keep_device_state_private),
    })
}

/// Where the app keeps the device state of its notebooks ([`ShellConfig::device_state`]):
/// `<app data>/vaults/<vault id>`, each folder the user's alone
/// (`brulion_notebook::keep_device_state_private`).
///
/// See [`device_state_config_for_platform`] for how each platform selects `<app data>`.
pub fn device_state_config(
    shared_app_data_dir: &str,
    android_app_data_dir: Option<&Path>,
) -> Option<DeviceStateConfig> {
    device_state_config_for_platform(
        current_platform(),
        shared_app_data_dir,
        android_app_data_dir,
    )
}

/// Detects the current native Tauri host platform for [`ShellConfig::platform`].
pub const fn current_platform() -> PlatformKind {
    #[cfg(target_os = "android")]
    {
        PlatformKind::Android
    }
    #[cfg(target_os = "ios")]
    {
        PlatformKind::Ios
    }
    #[cfg(target_os = "macos")]
    {
        PlatformKind::Macos
    }
    #[cfg(target_os = "windows")]
    {
        PlatformKind::Windows
    }
    #[cfg(not(any(
        target_os = "android",
        target_os = "ios",
        target_os = "macos",
        target_os = "windows"
    )))]
    {
        PlatformKind::Linux
    }
}

/// Native host watcher transition requested after an RPC call.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WatcherTransition {
    /// Previously active vault root to stop watching (if any).
    pub stop: Option<String>,
    /// Newly opened or created vault root to allow assets for and start/restart watching.
    pub start: Option<String>,
}

/// Complete result of executing one RPC call against [`AppBackend`].
#[derive(Debug)]
pub struct DispatchOutcome {
    pub result: Result<Value, RpcError>,
    pub events: Vec<ShellEvent>,
    pub watcher: WatcherTransition,
}

#[derive(Debug, Clone)]
struct OwnWriteEcho {
    path: String,
    is_prefix: bool,
    at: Instant,
    /// An extension wrote it, and the app hears of that once the call has ended: the watcher may
    /// have told of it before, and what it tells next may be another program's change.
    by_extension: bool,
}

/// Core stateful Tauri backend wrapping [`AppShell`] with OS filesystem/clock, persisted vault
/// history, and native watcher coordination.
pub struct AppBackend {
    shell: AppShell,
    state_path: Option<PathBuf>,
    default_vault_dir: Option<PathBuf>,
    persisted: PersistedVaultState,
    active_vault_path: Option<String>,
    native_sync_status: Option<SyncStatus>,
    pending_events: Vec<ShellEvent>,
    own_write_echoes: Vec<OwnWriteEcho>,
    external_refreshes: ExternalRefreshCounts,
    tell_windows: Option<TellWindows>,
    reactions: Arc<ReactionFeed>,
    blood_engine: BloodEngine,
    host_overlay_has_io_seams: bool,
}

/// The requests by which the editor saves a page: what the extensions' `"save"` reactions hear of.
const EDITOR_SAVES: [&str; 5] = [
    "page.write",
    "editor.command",
    "table.mutate",
    "page.setProperty",
    "page.deleteProperty",
];

/// Sends an event to the windows at once.
pub type TellWindows = Box<dyn Fn(ShellEvent) + Send>;

/// How the watcher's batches of other programs' changes were followed (see
/// [`AppBackend::on_watcher_events`]).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ExternalRefreshCounts {
    /// Only the paths a batch named were followed ([`AppShell::apply_external_changes`]).
    pub incremental: u64,
    /// The notebook was loaded again ([`AppShell::open_vault`]).
    pub reloaded: u64,
    /// The batch held only this device's state of the notebook: nothing to follow.
    pub ignored: u64,
}

impl fmt::Debug for AppBackend {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AppBackend")
            .field("shell", &self.shell)
            .field("active_vault_path", &self.active_vault_path)
            .field("recent_vaults", &self.persisted.recent_vaults.len())
            .field("pending_events", &self.pending_events.len())
            .finish_non_exhaustive()
    }
}

impl Default for AppBackend {
    fn default() -> Self {
        Self::new()
    }
}

impl AppBackend {
    /// Creates an ephemeral backend over [`StdFs`] and [`SystemHostClock`] with no state file.
    pub fn new() -> Self {
        Self::with_state_path(None)
    }

    /// Creates a backend over [`StdFs`] and [`SystemHostClock`], loading persisted `recentVaults`
    /// and `lastVault` from `state_path` (when provided) and auto-opening `lastVault` if it exists.
    pub fn with_state_path(state_path: Option<PathBuf>) -> Self {
        Self::with_state_path_and_default_vault(state_path, None)
    }

    /// Creates a backend over [`StdFs`] and [`SystemHostClock`], loading persisted `recentVaults`
    /// and `lastVault` from `state_path` (when provided), auto-opening `lastVault` if valid, and
    /// falling back to opening or creating `default_vault` on first launch or when `lastVault` is
    /// missing.
    pub fn with_state_path_and_default_vault(
        state_path: Option<PathBuf>,
        default_vault: Option<PathBuf>,
    ) -> Self {
        Self::with_paths(state_path, default_vault, None)
    }

    /// Creates a backend with explicit state file path, default vault directory, and base
    /// directory for the offline Brulion Documentation notebooks.
    pub fn with_paths(
        state_path: Option<PathBuf>,
        default_vault: Option<PathBuf>,
        docs_base_dir: Option<PathBuf>,
    ) -> Self {
        Self::with_paths_and_legacy(state_path, default_vault, docs_base_dir, None)
    }

    /// Creates a backend with explicit paths plus an optional one-time legacy Qt (`Brulion.ini` /
    /// Android app-storage) migration source checked when `shell-state.json` has no `lastVault`
    /// and `legacyQtImported` is false.
    pub fn with_paths_and_legacy(
        state_path: Option<PathBuf>,
        default_vault: Option<PathBuf>,
        docs_base_dir: Option<PathBuf>,
        legacy_qt: Option<LegacyQtSource>,
    ) -> Self {
        let persisted = state_path
            .as_deref()
            .map(load_vault_state)
            .unwrap_or_default();
        Self::with_persisted_and_legacy(
            state_path,
            persisted,
            default_vault,
            docs_base_dir,
            legacy_qt,
            None,
        )
    }

    /// [`AppBackend::with_paths_and_legacy`] with the vault section of `shell-state.json` already
    /// loaded (`crate::paths::StartupShellState`, so the file is read once at startup) and the
    /// app's data folder for the device state of its notebooks ([`device_state_config`]; `None`
    /// keeps each notebook's state in its own `.brulion/state`).
    pub fn with_persisted_and_legacy(
        state_path: Option<PathBuf>,
        persisted: PersistedVaultState,
        default_vault: Option<PathBuf>,
        docs_base_dir: Option<PathBuf>,
        legacy_qt: Option<LegacyQtSource>,
        device_state: Option<DeviceStateConfig>,
    ) -> Self {
        Self::with_persisted_and_legacy_timed(
            state_path,
            persisted,
            default_vault,
            docs_base_dir,
            legacy_qt,
            device_state,
            &mut StartupTimeline::new(),
        )
    }

    /// [`AppBackend::with_persisted_and_legacy`], marking each of its steps on `timeline` for the
    /// cold start's `startup: backend:` line (docs/TAURI.md "The cold start"): `legacy-import`
    /// (returns at once once the import was done or a notebook is known, and only looks at the
    /// process' environment otherwise), `shell-config`, `open-notebook` (opening and indexing it),
    /// `restore-settings`, `default-notebook` (opening or creating the default notebook when none
    /// was open) and `persist`.
    pub fn with_persisted_and_legacy_timed(
        state_path: Option<PathBuf>,
        mut persisted: PersistedVaultState,
        default_vault: Option<PathBuf>,
        docs_base_dir: Option<PathBuf>,
        legacy_qt: Option<LegacyQtSource>,
        device_state: Option<DeviceStateConfig>,
        timeline: &mut StartupTimeline,
    ) -> Self {
        let resolved_docs_base = docs_base_dir
            .or_else(|| {
                state_path
                    .as_deref()
                    .and_then(Path::parent)
                    .filter(|p| !p.as_os_str().is_empty())
                    .map(|p| p.join("docs"))
            })
            .unwrap_or_else(|| std::env::temp_dir().join("brulion-docs"));
        let docs_base_str = resolved_docs_base.to_string_lossy().into_owned();
        persisted
            .recent_vaults
            .retain(|v| !is_docs_vault_path(&docs_base_str, &v.path));
        if persisted
            .last_vault
            .as_deref()
            .is_some_and(|p| is_docs_vault_path(&docs_base_str, p))
        {
            persisted.last_vault = None;
        }
        let legacy_imported = legacy_qt.as_ref().is_some_and(|source| {
            apply_legacy_qt_import_if_needed(
                &mut persisted,
                source,
                &docs_base_str,
                state_path.as_deref(),
            )
        });
        timeline.mark("legacy-import");
        let language = persisted
            .settings
            .as_ref()
            .map_or(UiLanguage::Pl, |s| s.language);
        let config = ShellConfig {
            platform: current_platform(),
            language,
            vault_path: persisted.last_vault.clone(),
            backups_folder: None,
            docs_base_dir: Some(docs_base_str),
            recent_vaults: persisted.recent_vaults.clone(),
            time_zone: TimeZone::system(),
            projects: Vec::new(),
            spell_dictionary_dirs: desktop_spell_dictionary_dirs(),
            spell_enabled: persisted.spell.as_ref().and_then(|s| s.enabled),
            spell_languages: persisted.spell.as_ref().and_then(|s| s.languages.clone()),
            index_cache: crate::index_cache::shell_config(),
            index_load_workers: index_load_workers(),
            device_state,
            ..ShellConfig::default()
        };
        timeline.mark("shell-config");
        Self::from_parts(
            Arc::new(StdFs::new()),
            Arc::new(SystemHostClock::new()),
            config,
            state_path,
            default_vault,
            persisted,
            legacy_imported,
            timeline,
        )
    }

    /// Constructs a backend with explicit `VaultFs`, `Clock`, `ShellConfig`, and optional state
    /// file path.
    pub fn with_shell_config(
        fs: Arc<dyn VaultFs>,
        clock: Arc<dyn Clock>,
        mut config: ShellConfig,
        state_path: Option<PathBuf>,
    ) -> Self {
        let persisted = state_path
            .as_deref()
            .map(load_vault_state)
            .unwrap_or_default();
        if config.vault_path.is_none() {
            config.vault_path = persisted.last_vault.clone();
        }
        if config.recent_vaults.is_empty() && !persisted.recent_vaults.is_empty() {
            config.recent_vaults = persisted.recent_vaults.clone();
        }
        if config.spell_enabled.is_none() {
            config.spell_enabled = persisted.spell.as_ref().and_then(|s| s.enabled);
        }
        if config.spell_languages.is_none() {
            config.spell_languages = persisted.spell.as_ref().and_then(|s| s.languages.clone());
        }
        Self::from_parts(
            fs,
            clock,
            config,
            state_path,
            None,
            persisted,
            false,
            &mut StartupTimeline::new(),
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn from_parts(
        fs: Arc<dyn VaultFs>,
        clock: Arc<dyn Clock>,
        config: ShellConfig,
        state_path: Option<PathBuf>,
        default_vault_dir: Option<PathBuf>,
        mut persisted: PersistedVaultState,
        mut should_persist_state: bool,
        timeline: &mut StartupTimeline,
    ) -> Self {
        let active_language = persisted
            .settings
            .as_ref()
            .map_or(config.language, |s| s.language);
        let mut shell = AppShell::new(fs, clock, config);
        timeline.mark("open-notebook");
        if let Some(saved_settings) = persisted.settings.as_ref() {
            if let Err(e) = shell.restore_settings_snapshot(saved_settings.clone()) {
                log::warn!("cannot restore persisted settings: {e}");
            }
            let _ = shell.drain_events();
        }
        if !persisted.extension_enabled.is_empty() {
            shell.restore_extension_enabled(persisted.extension_enabled.clone());
        }
        if let Some(profile) = persisted.plugin_profile.as_ref() {
            shell.restore_device_plugin_profile(profile.clone().into_shell_state());
        }
        timeline.mark("restore-settings");
        let mut active_vault_path = read_open_vault_status(&mut shell).map(|status| {
            persisted.merge_recent(&status.recent_vaults);
            persisted.last_vault = Some(status.path.clone());
            status.path
        });

        if active_vault_path.is_none()
            && let Some(default_path) = default_vault_dir.as_deref()
        {
            match default_path.to_str() {
                Some(path_str) if !path_str.trim().is_empty() => {
                    let open_result = shell
                        .open_vault(path_str)
                        .or_else(|_| shell.create_vault("Brulion", path_str));
                    match open_result {
                        Ok(status) if status.open && !status.path.is_empty() => {
                            if status.page_count == 0 {
                                seed_welcome_journal(&mut shell, active_language);
                            }
                            let _ = shell.drain_events();
                            persisted.merge_recent(&status.recent_vaults);
                            persisted.last_vault = Some(status.path.clone());
                            active_vault_path = Some(status.path);
                            should_persist_state = true;
                        }
                        Ok(_) => {
                            let _ = shell.drain_events();
                            log::warn!(
                                "default vault at {} opened with empty status",
                                default_path.display()
                            );
                        }
                        Err(e) => {
                            log::warn!(
                                "cannot open or create default vault {}: {e}",
                                default_path.display()
                            );
                        }
                    }
                }
                _ => {
                    log::warn!(
                        "default vault path {} is empty or not valid UTF-8",
                        default_path.display()
                    );
                }
            }
        }

        let blood_cfg_dir = state_path
            .as_deref()
            .and_then(Path::parent)
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        let mut blood_engine =
            BloodEngine::init(&blood_cfg_dir, &blood_cfg_dir, current_platform());
        if let Some(root) = active_vault_path.as_deref() {
            blood_engine.sync_vault_path(Some(root));
        }

        let backend = Self {
            shell,
            state_path,
            default_vault_dir,
            persisted,
            active_vault_path,
            native_sync_status: None,
            pending_events: Vec::new(),
            own_write_echoes: Vec::new(),
            external_refreshes: ExternalRefreshCounts::default(),
            tell_windows: None,
            reactions: Arc::default(),
            blood_engine,
            host_overlay_has_io_seams: false,
        };
        timeline.mark("default-notebook");
        if should_persist_state {
            backend.persist_state();
        }
        timeline.mark("persist");
        backend
    }

    /// Returns live status and routing telemetry for the optional embedded Blood C11 ABI engine.
    pub fn blood_engine_status(&self) -> BloodEngineStatus {
        self.blood_engine.status()
    }

    /// Overrides the embedded Blood engine dispatch mode (`Off`, `Shadow`, `Active`) at runtime.
    pub fn set_blood_engine_mode(&mut self, mode: BloodEngineMode) {
        self.blood_engine.set_mode(mode);
        if mode != BloodEngineMode::Off {
            self.blood_engine
                .sync_vault_path(self.active_vault_path.as_deref());
        }
    }

    fn blood_dispatch_context(&self) -> BloodDispatchContext {
        let now = SystemHostClock::new().now_local();
        let language = self.shell.settings_snapshot().language;
        let vault_has_encrypted_notes = self.shell.active_index().is_some_and(|idx| {
            idx.paths().iter().any(|p| {
                let bytes = p.as_bytes();
                bytes.len() >= 6 && bytes[bytes.len() - 6..].eq_ignore_ascii_case(b".mdenc")
            })
        });
        let has_plugin_io_seams = self.host_overlay_has_io_seams
            || self.shell.active_index().is_some_and(|idx| {
                idx.paths()
                    .iter()
                    .any(|p| brulion_wasm_plugins::is_wasm_plugin_folder(p))
            });
        BloodDispatchContext {
            now_date: now.date(),
            now_time: now.time(),
            language,
            active_vault_path: self.active_vault_path.clone(),
            vault_has_encrypted_notes,
            has_plugin_io_seams,
        }
    }

    /// Builds full-text search documents for about `budget_ms` (see
    /// [`brulion_app_shell::AppShell::warm_search_index`]); `true` while some are left.
    pub fn warm_search_index(&mut self, budget_ms: u64) -> bool {
        self.shell.warm_search_index(budget_ms)
    }

    /// Releases idle spell-check dictionaries and empty transient buffers in the shell.
    pub fn release_idle_memory(&mut self) -> usize {
        self.shell.release_idle_memory()
    }

    /// One step of keeping the open notebook's index cache file up to date, for the keeper
    /// thread ([`crate::index_cache::spawn_keeper`]; see
    /// [`brulion_app_shell::AppShell::index_cache_step`]).
    pub fn index_cache_step(&mut self) -> IndexCacheStep {
        self.shell.index_cache_step()
    }

    /// The open notebook's device state folder (version history, the local store, the App
    /// Lock's file, the index cache; see [`brulion_app_shell::AppShell::device_state_dir`]).
    pub fn device_state_dir(&self) -> Option<&str> {
        self.shell.device_state_dir()
    }

    /// Writes the open notebook's device store when it has changes not on the disk yet (the app
    /// goes to the background or ends; see
    /// [`brulion_app_shell::AppShell::save_device_store`]). Every request already saved its own.
    pub fn save_device_store(&mut self) -> Result<bool, String> {
        self.shell.save_device_store()
    }

    /// A save of the device store outside a request — `force`: at once (the app goes to the
    /// background or ends), else a failed save once its delay has passed (the keeper thread) —
    /// and the events queued meanwhile (its toasts: failed, saved again), for the caller to emit
    /// once it has let go of the backend.
    pub fn device_store_step(&mut self, force: bool) -> Vec<ShellEvent> {
        // A failure is the shell's to log and to tell the user of (its toast is among the events).
        let _ = if force {
            self.shell.save_device_store()
        } else {
            self.shell.retry_device_store()
        };
        self.drain_events()
    }

    /// Writes what the index cache has not saved yet (the app goes to the background or ends;
    /// see [`brulion_app_shell::AppShell::save_index_cache`]).
    pub fn save_index_cache(&mut self) -> IndexCacheStep {
        self.shell.save_index_cache()
    }

    /// How the open notebook's index was loaded: notes taken from the index cache and notes
    /// parsed (`None` without a notebook).
    pub fn index_load_stats(&self) -> Option<&IndexLoadStats> {
        self.shell.index_load_stats()
    }

    /// The startup log's line about the index of the open notebook.
    pub fn index_load_summary(&self) -> Option<String> {
        let stats = self.index_load_stats()?;
        let notes = stats.total.saturating_sub(stats.attachments);
        let full_text = if stats.search_from_cache {
            "from the cache"
        } else if stats.workers > 0 {
            "built with the notes"
        } else {
            "built later"
        };
        Some(format!(
            "{notes} notes, {} from the index cache, {} parsed (cache {}; full-text index {full_text}) in {} ms, {} worker thread(s)",
            stats.from_cache, stats.parsed, stats.cache, stats.elapsed_ms, stats.workers
        ))
    }

    /// Path of the currently open vault, if any.
    pub fn active_vault_path(&self) -> Option<&str> {
        self.active_vault_path.as_deref()
    }

    /// `spell.suggest`'s first step: the answer, or the Hunspell search to run without holding
    /// the backend ([`spell_suggest_without_holding`], [`AppShell::plan_spell_suggest`]).
    pub fn plan_spell_suggest(
        &mut self,
        params: Value,
    ) -> Result<brulion_app_shell::SpellSuggestPlan, RpcError> {
        self.shell.plan_spell_suggest(params)
    }

    /// `spell.suggest`'s last step: the answer with the corrections the search found.
    pub fn finish_spell_suggest(
        &mut self,
        job: brulion_app_shell::SpellSuggestJob,
        suggestions: Vec<String>,
    ) -> Result<Value, RpcError> {
        self.shell.finish_spell_suggest(job, suggestions)
    }

    /// Whether closing the main desktop window should hide it to the tray (defaults to `true`).
    pub fn close_to_tray(&self) -> bool {
        self.persisted.close_to_tray.unwrap_or(true)
    }

    /// Persists the desktop close-to-tray preference into `shell-state.json`.
    pub fn set_close_to_tray_persisted(&mut self, enabled: bool) {
        self.persisted.close_to_tray = Some(enabled);
        self.persist_state();
    }

    /// Directory containing `shell-state.json`, when state persistence is enabled.
    pub fn state_dir(&self) -> Option<PathBuf> {
        self.state_path
            .as_deref()
            .and_then(Path::parent)
            .filter(|p| !p.as_os_str().is_empty())
            .map(Path::to_path_buf)
    }

    /// Current persisted application settings snapshot.
    pub fn settings_snapshot(&self) -> AppSettingsSnapshot {
        self.shell.settings_snapshot()
    }

    /// Borrow the active vault's live [`brulion_index::VaultIndex`] (if a vault is open).
    pub fn active_index(&self) -> Option<&brulion_index::VaultIndex> {
        self.shell.active_index()
    }

    /// Local wall-clock time zone used by the shell and reminder scheduler.
    pub fn time_zone(&self) -> &TimeZone {
        self.shell.time_zone()
    }

    /// Follows a change of the system time zone: the shell and the open notebook's index read
    /// reminders, journal days and task clocks in `zone` from now on (`AppShell::set_time_zone`).
    /// Returns whether the zone changed.
    pub fn set_time_zone(&mut self, zone: TimeZone) -> bool {
        self.shell.set_time_zone(zone)
    }

    /// Whether the currently open vault is the built-in Brulion Documentation notebook.
    pub fn is_in_docs_vault(&self) -> bool {
        self.shell.is_in_docs_vault()
    }

    /// Active live/page theme override layer, if any.
    pub fn active_theme_layer(&self) -> Option<&ThemeLayer> {
        self.shell.active_theme_layer()
    }

    /// Replaces the live theme token override layer and returns the resulting [`ThemeResponse`]
    /// along with drained [`ShellEvent`]s.
    pub fn set_live_theme_layer(
        &mut self,
        layer: Option<ThemeLayer>,
    ) -> (ThemeResponse, Vec<ShellEvent>) {
        let res = self.shell.set_live_theme_layer(layer);
        (res, self.drain_events())
    }

    /// Pushes a host-collected extension app overlay (e.g. Desktop Luau VM `brulion.app.*`
    /// contributions, theme vars, input rules, tag styles, view replacements, destinations)
    /// into [`AppShell`] and returns any drained [`ShellEvent`]s.
    pub fn set_host_extension_overlay(
        &mut self,
        overlay: Option<ExtensionAppOverlayDto>,
    ) -> Vec<ShellEvent> {
        self.host_overlay_has_io_seams = overlay_has_io_seams(overlay.as_ref());
        self.shell.set_host_extension_overlay(overlay);
        self.drain_events()
    }

    /// As [`Self::set_host_extension_overlay`], but the overlay told before is no news: no event.
    pub fn update_host_extension_overlay(
        &mut self,
        overlay: Option<ExtensionAppOverlayDto>,
    ) -> Vec<ShellEvent> {
        self.host_overlay_has_io_seams = overlay_has_io_seams(overlay.as_ref());
        self.shell.update_host_extension_overlay(overlay);
        self.drain_events()
    }

    /// Sets Restricted Mode state on [`AppShell`] (suppresses non-built-in plugin toolsets and seams).
    pub fn set_restricted_mode(&mut self, restricted: bool) {
        self.shell.set_restricted_mode(restricted);
    }

    /// Returns whether Restricted Mode is currently active on [`AppShell`].
    pub fn is_restricted_mode(&self) -> bool {
        self.shell.is_restricted_mode()
    }

    /// Whether App Lock is engaged ([`AppShell::is_locked`]).
    pub fn is_locked(&self) -> bool {
        self.shell.is_locked()
    }

    /// Whether device-local rich link preview auto-loading is enabled.
    pub fn auto_load_link_previews(&self) -> bool {
        self.shell.auto_load_link_previews()
    }

    /// Whether device-local automatic offline archiving of pasted/shared links is enabled.
    pub fn auto_save_links_offline(&self) -> bool {
        self.shell.auto_save_links_offline()
    }

    /// Whether `page_id` refers to an encrypted `.mdenc` note that is currently locked.
    pub fn is_encrypted_note_locked(&self, page_id: &str) -> bool {
        self.shell.is_encrypted_note_locked(page_id)
    }

    /// Whether the extension `id` of `extensions.list` is switched on for the open notebook.
    pub fn is_extension_enabled(&self, id: &str) -> bool {
        self.shell.is_extension_enabled(id)
    }

    /// Quick-captures `text` into today's journal, recording our own-write echo. The
    /// [`ShellEvent`]s that wait are for the windows, also when the capture was refused: it may have
    /// found the time of the encrypted notes over.
    pub fn quick_capture(
        &mut self,
        text: &str,
    ) -> (Result<QuickCaptureResult, RpcError>, Vec<ShellEvent>) {
        let done = self.shell.quick_capture(text);
        if let Ok(res) = &done {
            self.record_own_write_with_ancestors(&res.path);
            self.record_own_write(".brulion", true);
            self.tell_own_change(&res.path);
        }
        (done, self.drain_events())
    }

    /// [`AppShell::change_encrypted_note`], recording our own-write echo; the [`ShellEvent`]s that
    /// wait are for the windows, also when the note is locked.
    pub fn change_encrypted_note(
        &mut self,
        vault_root: &str,
        path: &str,
        change: impl FnMut(&str) -> Result<String, RpcError>,
    ) -> (Result<(), RpcError>, Vec<ShellEvent>) {
        let done = self.shell.change_encrypted_note(vault_root, path, change);
        if done.is_ok() {
            self.record_own_write_with_ancestors(path);
            self.record_own_write(".brulion", true);
        }
        (done, self.drain_events())
    }

    /// Resolves an `open` reference (`ref`, optional `line`, `block_id`, `heading`) against the
    /// active vault.
    pub fn resolve_open_ref(
        &mut self,
        raw_ref: &str,
        line: Option<i64>,
        block_id: Option<&str>,
        heading: Option<&str>,
    ) -> Result<ResolvedOpenRef, RpcError> {
        self.shell
            .resolve_open_ref(raw_ref, line, block_id, heading)
    }

    /// Compute the next upcoming reminder/alarm in the open vault (if any).
    pub fn current_upcoming_reminder(&mut self) -> Option<UpcomingReminder> {
        self.shell.current_upcoming_reminder()
    }

    /// Snooze the reminder a fired `notification` stands for by `minutes` from now, recording our
    /// own-write echo and returning drained [`ShellEvent`]s. The reminder is found again in the
    /// note by the notification's identity, so lines added or removed since it fired do not
    /// redirect the edit to a neighbour; when it is gone the note is left alone (`changed` is
    /// `false`).
    pub fn snooze_reminder(
        &mut self,
        notification: &ScheduledNotification,
        minutes: i32,
    ) -> Result<(bool, Vec<ShellEvent>), RpcError> {
        let changed = self.shell.snooze_reminder_for(notification, minutes)?;
        if changed {
            self.record_own_write_with_ancestors(&notification.path);
            self.tell_own_change(&notification.path);
        }
        Ok((changed, self.drain_events()))
    }

    /// Mark done the task a fired `notification` belongs to (checked as for
    /// [`AppBackend::snooze_reminder`]), recording our own-write echo and returning drained
    /// [`ShellEvent`]s.
    pub fn complete_task(
        &mut self,
        notification: &ScheduledNotification,
        day: Option<jiff::civil::Date>,
    ) -> Result<(bool, Vec<ShellEvent>), RpcError> {
        let changed = self.shell.complete_task_for_reminder(notification, day)?;
        if changed {
            self.record_own_write_with_ancestors(&notification.path);
            self.tell_own_change(&notification.path);
        }
        Ok((changed, self.drain_events()))
    }

    /// Record a fired native reminder or alarm in the in-app Notification Center feed.
    pub fn record_runtime_notification(
        &mut self,
        id: String,
        kind: NotificationKind,
        title: String,
        body: String,
        page_id: Option<String>,
    ) {
        self.shell
            .record_runtime_notification(id, kind, title, body, page_id);
    }

    /// Returns the persisted native sync configuration (defaults to `Local`).
    pub fn sync_config(&self) -> PersistedSyncConfig {
        self.persisted.sync.clone().unwrap_or_default()
    }

    /// Persists the native sync configuration into `shell-state.json` (preserving an existing
    /// stored password only when the caller already merged it via `crate::sync::merge_sync_config`
    /// or passes the final `PersistedSyncConfig`).
    pub fn set_sync_config_persisted(&mut self, mut cfg: PersistedSyncConfig) {
        cfg.normalize();
        let prev_provider = self.sync_config().provider;
        let next_provider = cfg.provider;
        self.persisted.sync = Some(cfg);
        if prev_provider != next_provider {
            self.native_sync_status = None;
        }
        self.persist_state();
    }

    /// Returns the persisted native AI provider configuration (defaults to disabled/`None`).
    pub fn ai_config(&self) -> PersistedAiConfig {
        self.persisted.ai.clone().unwrap_or_default()
    }

    /// Persists the native AI provider configuration into `shell-state.json` (0600 on Unix).
    pub fn set_ai_config_persisted(&mut self, mut cfg: PersistedAiConfig) {
        cfg.normalize();
        self.persisted.ai = Some(cfg);
        self.persist_state();
    }

    /// Stores the most recent status produced by the native [`crate::sync`] runner.
    pub fn record_native_sync_status(&mut self, status: SyncStatus) {
        self.native_sync_status = Some(status);
    }

    /// Queries the live number of conflict copies currently present in the open vault.
    pub fn current_vault_conflict_count(&mut self) -> usize {
        self.shell
            .handle_rpc("sync.status", Value::Null)
            .ok()
            .and_then(|v| serde_json::from_value::<SyncStatus>(v).ok())
            .map_or(0, |status| status.conflict_count)
    }

    /// Computes the effective [`SyncStatus`] combining live vault conflict count with the
    /// persisted native sync provider and latest native sync run.
    pub fn current_sync_status_snapshot(&mut self) -> SyncStatus {
        let base = self
            .shell
            .handle_rpc("sync.status", Value::Null)
            .ok()
            .and_then(|v| serde_json::from_value::<SyncStatus>(v).ok())
            .unwrap_or(SyncStatus {
                state: SyncStateKind::Local,
                last_synced_at: "—".to_owned(),
                conflict_count: 0,
                provider: "Local".to_owned(),
            });
        self.reconcile_native_sync_status_for_conflicts(base.conflict_count);
        self.overlay_native_sync_status(base)
    }

    fn reconcile_native_sync_status_for_conflicts(&mut self, conflict_count: usize) {
        let provider = self
            .persisted
            .sync
            .as_ref()
            .map_or(SyncProviderKind::Local, |cfg| cfg.provider);
        if let Some(native) = self.native_sync_status.as_mut() {
            native.conflict_count = conflict_count;
            if conflict_count == 0 && native.state == SyncStateKind::Conflict {
                native.state = if provider == SyncProviderKind::Local {
                    SyncStateKind::Local
                } else {
                    SyncStateKind::Synced
                };
            }
        }
    }

    fn overlay_native_sync_status(&self, mut status: SyncStatus) -> SyncStatus {
        let cfg = self.sync_config();
        if cfg.provider == SyncProviderKind::Local {
            if status.conflict_count == 0 && status.state == SyncStateKind::Conflict {
                status.state = SyncStateKind::Local;
            }
            return status;
        }
        status.provider = cfg.provider.display_name().to_owned();
        if let Some(native) = &self.native_sync_status {
            status.last_synced_at = native.last_synced_at.clone();
            status.state = if status.conflict_count > 0 {
                SyncStateKind::Conflict
            } else if native.state == SyncStateKind::Conflict {
                SyncStateKind::Synced
            } else {
                native.state
            };
        } else if status.conflict_count > 0 {
            status.state = SyncStateKind::Conflict;
        } else if status.state == SyncStateKind::Conflict {
            status.state = SyncStateKind::Synced;
        }
        status
    }

    fn overlay_sync_status_events(&mut self, events: &mut [ShellEvent]) {
        for ev in events {
            if let ShellEvent::SyncStatus { status } = ev {
                self.reconcile_native_sync_status_for_conflicts(status.conflict_count);
                *status = self.overlay_native_sync_status(status.clone());
            }
        }
    }

    /// Drains all queued [`ShellEvent`]s emitted since the previous call.
    pub fn drain_events(&mut self) -> Vec<ShellEvent> {
        let mut out = std::mem::take(&mut self.pending_events);
        out.extend(self.shell.drain_events());
        out
    }

    /// Dispatches a single typed JSON-RPC request via [`AppShell::handle_rpc`].
    ///
    /// Emitted [`ShellEvent`]s remain queued and can be retrieved with [`Self::drain_events`],
    /// except that encrypted notes were locked — any request may find their time over, the windows
    /// still show them, and what is typed there can be saved for a few seconds only — and that the
    /// app was: every window goes behind the lock then.
    pub fn dispatch(&mut self, method: &str, params: Value) -> Result<Value, RpcError> {
        let outcome = self.dispatch_with_effects(method, params);
        for event in outcome.events {
            match &self.tell_windows {
                Some(tell)
                    if matches!(
                        event,
                        ShellEvent::EncryptionLocked { .. } | ShellEvent::LockChanged { .. }
                    ) =>
                {
                    tell(event);
                }
                _ => self.pending_events.push(event),
            }
        }
        outcome.result
    }

    /// Whom to tell what happens in the open notebook, for the extensions that react to it.
    pub fn set_reactions(&mut self, reactions: Arc<ReactionFeed>) {
        self.reactions = reactions;
        self.reactions.notebook_opened(VmNotebook::of_backend(self));
        self.tell_lock();
    }

    /// Tells the extensions' reactions whether the app is locked: none runs then.
    pub(crate) fn tell_lock(&self) {
        self.reactions.locked(self.is_locked());
    }

    fn tell_own_change(&self, path: &str) {
        self.reactions.changed(std::iter::once(path), Origin::App);
    }

    /// Whom [`Self::dispatch`] tells at once that encrypted notes, or the app, were locked.
    pub fn set_tell_windows(&mut self, tell: TellWindows) {
        self.tell_windows = Some(tell);
    }

    /// Dispatches one JSON-RPC request and returns its result, all drained [`ShellEvent`]s, and
    /// any native watcher lifecycle transition (`vault.open` / `vault.create` / `vault.close`).
    pub fn dispatch_with_effects(&mut self, method: &str, mut params: Value) -> DispatchOutcome {
        let prev_root = self.active_vault_path.clone();
        if matches!(method, "vault.open" | "vault.create" | "vault.delete")
            && let Some(obj) = params.as_object_mut()
        {
            let expanded = obj
                .get("path")
                .and_then(Value::as_str)
                .and_then(|raw| expand_tilde_path(raw, self.default_vault_dir.as_deref()));
            if let Some(expanded) = expanded {
                obj.insert("path".to_owned(), Value::String(expanded));
            }
        }
        if method == "vault.delete"
            && params.get("deleteFiles").and_then(Value::as_bool) == Some(true)
            && let Some(raw_path) = params.get("path").and_then(Value::as_str)
            && self.is_protected_host_dir(raw_path)
        {
            return DispatchOutcome {
                result: Err(RpcError::invalid_params(format!(
                    "Refusing to delete protected host directory: {raw_path}"
                ))),
                events: Vec::new(),
                watcher: WatcherTransition::default(),
            };
        }
        let params_snapshot = if matches!(
            method,
            "page.rename"
                | "page.move"
                | "page.delete"
                | "page.setProperty"
                | "page.deleteProperty"
                | "encryption.encryptNote"
                | "encryption.decryptNotePermanently"
                | "encryption.encryptInline"
                | "encryption.decryptInline"
                | "spell.setConfig"
                | "settings.set"
                | "commands.run"
                | "extensions.toggle"
                | "extensions.approveVersion"
        ) {
            Some(params.clone())
        } else {
            None
        };

        // Clear any stray non-RPC TrackingFs paths before dispatch so only writes performed by
        // this RPC receive a fresh own-write echo timestamp.
        let _ = self.shell.drain_written_paths();
        let _ = self.shell.take_written_paths_lost();

        let blood_ctx = if self.blood_engine.is_available()
            && self.blood_engine.mode() != BloodEngineMode::Off
            && !self.shell.is_locked()
            && BloodEngine::is_routed_method(method)
        {
            Some(self.blood_dispatch_context())
        } else {
            None
        };
        if let Some(ref ctx) = blood_ctx
            && let Some(blood_result) = self.blood_engine.try_dispatch_rpc(method, &params, ctx)
        {
            let events = self.drain_events();
            self.tell_lock();
            return DispatchOutcome {
                result: blood_result,
                events,
                watcher: WatcherTransition::default(),
            };
        }
        let blood_shadow_params =
            if blood_ctx.is_some() && self.blood_engine.mode() == BloodEngineMode::Shadow {
                Some(params.clone())
            } else {
                None
            };

        let mut result = self.shell.handle_rpc(method, params);
        if let (Some(ctx), Some(p_snap)) = (blood_ctx.as_ref(), blood_shadow_params.as_ref()) {
            self.blood_engine
                .shadow_verify_rpc(method, p_snap, ctx, &result);
        }
        let mut events = self.drain_events();
        let mut watcher = WatcherTransition::default();

        if let Ok(value) = &mut result {
            self.after_rpc_success(method, params_snapshot.as_ref(), value);
            // What the follow-up wrote (e.g. the welcome journal in a newly chosen language)
            // reaches the views with this request's events.
            events.extend(self.shell.drain_events());
            self.overlay_sync_status_events(&mut events);
            let curr_root = self.active_vault_path.clone();
            let root_changed = curr_root != prev_root;
            if root_changed {
                watcher.stop = prev_root;
            }
            if let Some(root) = curr_root.clone()
                && (root_changed
                    || matches!(method, "vault.open" | "vault.create" | "vault.openDocs"))
            {
                watcher.start = Some(root);
            }
            if root_changed
                || matches!(
                    method,
                    "vault.open"
                        | "vault.create"
                        | "vault.close"
                        | "vault.delete"
                        | "vault.openDocs"
                )
            {
                if matches!(method, "vault.open" | "vault.create" | "vault.openDocs") {
                    self.blood_engine.mark_vault_dirty();
                }
                self.blood_engine.sync_vault_path(curr_root.as_deref());
            }
            if watcher.start.is_some() || watcher.stop.is_some() {
                self.reactions.notebook_opened(VmNotebook::of_backend(self));
            }
        } else {
            let _ = self.shell.drain_written_paths();
        }
        self.tell_lock();

        DispatchOutcome {
            result,
            events,
            watcher,
        }
    }

    /// Refreshes the currently open vault in [`AppShell`] after external filesystem changes under
    /// `root` by loading it again, and queues a [`ShellEvent::VaultChanged`] notification so the
    /// frontend refreshes live; `origin` says who made them. A watcher batch that names its paths
    /// is followed path by path instead ([`Self::on_watcher_events`]).
    pub fn on_external_change(&mut self, root: &str, origin: Origin) {
        let Some(active) = self.active_vault_path.clone() else {
            return;
        };
        if normalize_root_str(&active) != normalize_root_str(root) {
            return;
        }
        self.reactions.changed_somewhere(origin);
        if let Err(e) = self.shell.open_vault(&active) {
            log::warn!("cannot refresh vault after external change ({active}): {e}");
            return;
        }
        self.blood_engine.mark_vault_dirty();
        self.external_refreshes.reloaded += 1;
        self.queue_refresh_events();
    }

    /// Follows the notes extensions wrote into the notebook at `root`, path by path, as the
    /// app's own: the watcher's word of them is no news, as long as they hold what the app took
    /// in here.
    pub fn on_extension_writes(&mut self, root: &str, paths: &[String]) {
        let Some(active) = self.active_vault_path.as_deref() else {
            return;
        };
        if normalize_root_str(active) != normalize_root_str(root) {
            return;
        }
        for path in paths {
            self.record_own_write_with_ancestors(path);
            let clean = path.trim().trim_matches('/');
            let echoes = self.own_write_echoes.iter_mut();
            for echo in echoes.filter(|e| !e.is_prefix && e.path == clean) {
                echo.by_extension = true;
            }
        }
        let changes: Vec<ExternalChange> = paths
            .iter()
            .map(|path| ExternalChange::new(ExternalChangeKind::Modified, path.as_str()))
            .collect();
        match self.shell.apply_external_changes(&changes) {
            Ok(ExternalChangesApplied::Ignored) => {}
            Ok(ExternalChangesApplied::Incremental | ExternalChangesApplied::Reloaded(_)) => {
                self.blood_engine.mark_vault_dirty();
                self.queue_refresh_events();
            }
            Err(e) => log::warn!("cannot follow what an extension wrote ({root}): {e}"),
        }
    }

    /// Handles a debounced batch from [`crate::watch`].
    ///
    /// Ignores batches that consist solely of echoes of our own recent RPC writes so per-page
    /// editor undo/redo history stays intact. Genuine external changes are followed path by path
    /// ([`AppShell::apply_external_changes`]: only the named files are read, and the shell loads
    /// the notebook again itself when a path needs it — its settings, other app files in
    /// `.brulion/`); a `rescan` (events may have been lost) or a batch without paths loads the
    /// notebook again ([`Self::on_external_change`]).
    pub fn on_watcher_events(&mut self, root: &str, events: &[FsEventDto], rescan: bool) {
        let Some(active) = self.active_vault_path.as_deref() else {
            return;
        };
        if normalize_root_str(active) != normalize_root_str(root) {
            return;
        }
        // (A sync writes into the notebook as any other program does.)
        let origin = if crate::sync::is_syncing() || crate::integrations::is_syncing() {
            Origin::Sync
        } else {
            Origin::Other
        };
        if !rescan && !events.is_empty() && self.consume_own_write_echoes(events, origin) {
            return;
        }
        if rescan || events.is_empty() {
            self.on_external_change(root, origin);
            return;
        }
        let paths = events
            .iter()
            .flat_map(|e| std::iter::once(e.path.as_str()).chain(e.old_path.as_deref()));
        self.reactions.changed(paths, origin);
        let changes: Vec<ExternalChange> = events.iter().map(external_change).collect();
        let started = Instant::now();
        let applied = match self.shell.apply_external_changes(&changes) {
            Ok(applied) => applied,
            Err(e) => {
                log::warn!("cannot follow external changes ({root}): {e}");
                return;
            }
        };
        log::debug!(
            "external changes ({} paths): {applied:?} in {:.1} ms",
            changes.len(),
            started.elapsed().as_secs_f64() * 1000.0
        );
        match applied {
            ExternalChangesApplied::Ignored => {
                self.external_refreshes.ignored += 1;
                return;
            }
            ExternalChangesApplied::Incremental => self.external_refreshes.incremental += 1,
            ExternalChangesApplied::Reloaded(_) => self.external_refreshes.reloaded += 1,
        }
        self.blood_engine.mark_vault_dirty();
        self.queue_refresh_events();
    }

    /// How the watcher's batches were followed since the backend started.
    pub fn external_refreshes(&self) -> ExternalRefreshCounts {
        self.external_refreshes
    }

    /// Queues the shell's events of a refresh after external changes: every notebook change is
    /// reported as [`VaultChangeReason::Pages`] (a reload's `Opened` too), so the views refresh
    /// in place.
    fn queue_refresh_events(&mut self) {
        crate::acp_agents::bump_chat_live_revision();
        for ev in self.shell.drain_events() {
            let ev = match ev {
                ShellEvent::VaultChanged { vault_path, .. } => ShellEvent::VaultChanged {
                    vault_path,
                    reason: VaultChangeReason::Pages,
                },
                ShellEvent::SyncStatus { status } => {
                    self.reconcile_native_sync_status_for_conflicts(status.conflict_count);
                    ShellEvent::SyncStatus {
                        status: self.overlay_native_sync_status(status),
                    }
                }
                other => other,
            };
            self.pending_events.push(ev);
        }
    }

    fn after_rpc_success(&mut self, method: &str, params: Option<&Value>, value: &mut Value) {
        match method {
            "vault.open" | "vault.create" => {
                if let Ok(status) = serde_json::from_value::<VaultStatus>(value.clone())
                    && status.open
                    && !status.path.is_empty()
                {
                    let is_docs = status.is_docs_vault == Some(true)
                        || is_docs_vault_path(self.shell.docs_base_dir(), &status.path);
                    if self.active_vault_path.as_ref() != Some(&status.path) {
                        // The echoes name paths in the notebook that was left.
                        self.own_write_echoes.clear();
                        if self.active_vault_path.is_some() {
                            self.shell.release_idle_memory();
                            crate::process_memory::schedule_trim("vault-switch");
                        }
                    }
                    self.active_vault_path = Some(status.path.clone());
                    self.native_sync_status = None;
                    if !is_docs {
                        self.persisted.merge_recent(&status.recent_vaults);
                        self.persisted.last_vault = Some(status.path);
                        self.persist_state();
                    }
                    patch_recent_vaults(value, &self.persisted.recent_vaults);
                }
                if method == "vault.create" {
                    self.record_own_write(".brulion", true);
                }
            }
            "vault.close" => {
                self.active_vault_path = None;
                self.native_sync_status = None;
                self.persisted.last_vault = None;
                self.own_write_echoes.clear();
                self.shell.release_idle_memory();
                crate::process_memory::schedule_trim("vault-close");
                self.persist_state();
            }
            "vault.delete" => {
                if let Ok(res) = serde_json::from_value::<VaultDeleteResult>(value.clone()) {
                    let deleted_norm = normalize_root_str(&res.deleted_path);
                    self.persisted
                        .recent_vaults
                        .retain(|v| normalize_root_str(&v.path) != deleted_norm);
                    if res.status.open && !res.status.path.is_empty() {
                        let is_docs = res.status.is_docs_vault == Some(true)
                            || is_docs_vault_path(self.shell.docs_base_dir(), &res.status.path);
                        self.active_vault_path = Some(res.status.path.clone());
                        if !is_docs {
                            self.persisted.last_vault = Some(res.status.path.clone());
                        }
                    } else {
                        self.active_vault_path = None;
                        self.persisted.last_vault = None;
                    }
                    self.native_sync_status = None;
                    self.own_write_echoes.clear();
                    self.persist_state();
                    if let Some(status_val) = value.get_mut("status") {
                        patch_recent_vaults(status_val, &self.persisted.recent_vaults);
                    }
                }
            }
            "vault.openDocs" => {
                if let Ok(res) = serde_json::from_value::<VaultDocsResult>(value.clone()) {
                    if res.status.open && !res.status.path.is_empty() {
                        self.active_vault_path = Some(res.status.path.clone());
                        if !res.is_docs_vault {
                            self.persisted.merge_recent(&res.status.recent_vaults);
                            self.persisted.last_vault = Some(res.status.path.clone());
                            self.persist_state();
                        }
                    } else {
                        self.active_vault_path = None;
                    }
                    self.native_sync_status = None;
                    self.own_write_echoes.clear();
                    if let Some(status_val) = value.get_mut("status") {
                        patch_recent_vaults(status_val, &self.persisted.recent_vaults);
                    }
                }
            }
            "sync.status" | "sync.trigger" => {
                if let Ok(status) = serde_json::from_value::<SyncStatus>(value.clone()) {
                    self.reconcile_native_sync_status_for_conflicts(status.conflict_count);
                    let overlaid = self.overlay_native_sync_status(status);
                    if let Ok(encoded) = serde_json::to_value(overlaid) {
                        *value = encoded;
                    }
                }
            }
            "conflicts.resolve" => {
                if let Ok(res) = serde_json::from_value::<ConflictsResolveResult>(value.clone())
                    && res.resolved
                {
                    self.reconcile_native_sync_status_for_conflicts(res.remaining);
                }
            }
            "app.bootstrap" | "vault.status" => {
                if let Some(mut live) = value
                    .get("recentVaults")
                    .and_then(|v| serde_json::from_value::<Vec<RecentVault>>(v.clone()).ok())
                {
                    let docs_base = self.shell.docs_base_dir();
                    live.retain(|v| !is_docs_vault_path(docs_base, &v.path));
                    self.persisted.merge_recent(&live);
                }
                patch_recent_vaults(value, &self.persisted.recent_vaults);
            }
            "page.create" | "page.write" => {
                if let Some(id) = value.get("id").and_then(Value::as_str) {
                    self.record_own_write_with_ancestors(id);
                }
                self.record_own_write(".brulion", true);
            }
            "page.followLink" if value.get("created").and_then(Value::as_bool) == Some(true) => {
                if let Some(id) = value.get("pageId").and_then(Value::as_str) {
                    self.record_own_write_with_ancestors(id);
                }
                self.record_own_write(".brulion", true);
            }
            "page.rename" | "page.move" => {
                if let Some(old_id) = params.and_then(|p| p.get("pageId")).and_then(Value::as_str) {
                    self.record_own_write(old_id, false);
                }
                if let Some(new_id) = value.get("id").and_then(Value::as_str) {
                    self.record_own_write_with_ancestors(new_id);
                }
                self.record_own_write(".brulion", true);
            }
            "folder.create" => {
                if let Some(path) = value.get("path").and_then(Value::as_str) {
                    self.record_own_write(path, true);
                }
            }
            "folder.rename" | "folder.move" => {
                if let Some(old_path) = value.get("oldPath").and_then(Value::as_str) {
                    self.record_own_write(old_path, true);
                }
                if let Some(new_path) = value.get("path").and_then(Value::as_str) {
                    self.record_own_write(new_path, true);
                }
                if let Some(rewritten) = value.get("rewritten").and_then(Value::as_array) {
                    for entry in rewritten {
                        if let Some(p) = entry.as_str() {
                            self.record_own_write(p, false);
                        }
                    }
                }
                self.record_own_write(".brulion", true);
            }
            "folder.delete" => {
                if let Some(path) = value.get("path").and_then(Value::as_str).or_else(|| {
                    params
                        .and_then(|p| p.get("folderId"))
                        .and_then(Value::as_str)
                }) {
                    self.record_own_write(path, true);
                }
                self.record_own_write(".trash", true);
                self.record_own_write(".brulion", true);
            }
            "page.delete" => {
                if let Some(id) = value
                    .get("pageId")
                    .and_then(Value::as_str)
                    .or_else(|| params.and_then(|p| p.get("pageId")).and_then(Value::as_str))
                {
                    self.record_own_write(id, false);
                }
                self.record_own_write(".trash", true);
                self.record_own_write(".brulion", true);
            }
            "page.toggleFavorite" => {
                self.record_own_write(".brulion", true);
            }
            "page.setProperty" | "page.deleteProperty" => {
                if let Some(id) = params.and_then(|p| p.get("pageId")).and_then(Value::as_str) {
                    self.record_own_write(id, false);
                }
                self.record_own_write(".brulion", true);
            }
            "editor.open" | "editor.command" => {
                if let Some(id) = value.get("pageId").and_then(Value::as_str) {
                    self.record_own_write_with_ancestors(id);
                }
                self.record_own_write(".brulion", true);
            }
            "tasks.add" | "tasks.toggle" => {
                if let Some(id) = value
                    .get("task")
                    .and_then(|t| t.get("pageId"))
                    .and_then(Value::as_str)
                {
                    self.record_own_write_with_ancestors(id);
                }
                self.record_own_write(".brulion", true);
            }
            "journal.capture" => {
                if let Some(path) = value.get("path").and_then(Value::as_str) {
                    self.record_own_write_with_ancestors(path);
                }
                self.record_own_write(".brulion", true);
            }
            "trash.restore" => {
                if let Some(path) = value.get("restoredPath").and_then(Value::as_str) {
                    self.record_own_write_with_ancestors(path);
                }
                self.record_own_write(".trash", true);
                self.record_own_write(".brulion", true);
            }
            "trash.deletePermanent" | "trash.empty" => {
                self.record_own_write(".trash", true);
                self.record_own_write(".brulion", true);
            }
            "agents.send" | "agents.recordTurn" | "agents.fork" | "agents.rename"
            | "agents.delete" => {
                self.record_own_write(".brulion", true);
                crate::acp_agents::bump_chat_live_revision();
            }
            "history.restore" => {
                if let Some(id) = value.get("id").and_then(Value::as_str) {
                    self.record_own_write_with_ancestors(id);
                }
                self.record_own_write(".brulion", true);
            }
            "cleanup.trash" => {
                if let Some(paths) = value.get("trashedPaths").and_then(Value::as_array) {
                    for p in paths.iter().filter_map(Value::as_str) {
                        self.record_own_write(p, false);
                    }
                }
                self.record_own_write(".trash", true);
                self.record_own_write(".brulion", true);
            }
            "templates.createPage" => {
                if let Some(path) = value.get("path").and_then(Value::as_str) {
                    self.record_own_write_with_ancestors(path);
                }
                self.record_own_write(".brulion", true);
            }
            "templates.saveFromPage" => {
                if let Some(path) = value.get("templatePath").and_then(Value::as_str) {
                    self.record_own_write_with_ancestors(path);
                }
                self.record_own_write(".brulion", true);
            }
            "backups.create" => {
                self.record_own_write(".brulion-backups", true);
            }
            "lock.configure" | "lock.unlock" | "lock.lock" => {
                self.record_own_write(".brulion", true);
            }
            "encryption.encryptNote" | "encryption.decryptNotePermanently" => {
                if let Some(old_id) = params.and_then(|p| p.get("pageId")).and_then(Value::as_str) {
                    self.record_own_write(old_id, false);
                }
                if let Some(new_path) = value.get("path").and_then(Value::as_str) {
                    self.record_own_write_with_ancestors(new_path);
                }
                self.record_own_write(".brulion", true);
            }
            "encryption.encryptInline" | "encryption.decryptInline" => {
                if let Some(id) = params.and_then(|p| p.get("pageId")).and_then(Value::as_str) {
                    self.record_own_write_with_ancestors(id);
                }
                self.record_own_write(".brulion", true);
            }
            "comments.add" | "comments.resolve" | "comments.delete" => {
                self.record_own_write(".brulion", true);
            }
            "drawing.save" | "drawing.importExcalidraw" => {
                if let Some(path) = value.get("path").and_then(Value::as_str) {
                    self.record_own_write_with_ancestors(path);
                }
                self.record_own_write("assets", true);
                self.record_own_write(".brulion", true);
            }
            "settings.set" => {
                if let Ok(snapshot) = serde_json::from_value::<AppSettingsSnapshot>(value.clone()) {
                    let language = snapshot.language;
                    self.persisted.settings = Some(snapshot);
                    self.persist_state();
                    let language_set = params
                        .and_then(|p| p.get("patch"))
                        .and_then(|patch| patch.get("language"))
                        .is_some();
                    if language_set && self.active_vault_path.is_some() {
                        relocalize_welcome_journal(&mut self.shell, language);
                    }
                }
            }
            "spell.setConfig" => {
                if params
                    .and_then(|p| p.get("dictionaryWords"))
                    .is_some_and(Value::is_array)
                {
                    self.record_own_write(".brulion", true);
                }
                let explicit_enabled = self.shell.spell_explicit_enabled();
                let explicit_langs = self.shell.spell_explicit_languages();
                if explicit_enabled.is_some() || explicit_langs.is_some() {
                    let spell = self.persisted.spell.get_or_insert_default();
                    spell.enabled = explicit_enabled;
                    spell.languages = explicit_langs;
                    self.persist_state();
                }
            }
            "spell.addWord" => {
                self.record_own_write(".brulion", true);
            }
            "theme.setAppearance" | "theme.resetLook" => {
                self.sync_and_persist_settings();
            }
            // ("Run this version" approves and switches on: `enable`.)
            "extensions.toggle" | "extensions.approveVersion" => {
                let given = |key: &str| params.and_then(|p| p.get(key));
                let on = ["enabled", "enable"]
                    .iter()
                    .any(|key| given(key).and_then(Value::as_bool) == Some(true));
                if on && let Some(id) = given("id").and_then(Value::as_str) {
                    self.reactions.switched_on(id);
                }
                self.reactions.extensions_changed();
                self.persisted.extension_enabled = self.shell.extension_enabled_snapshot();
                self.persist_state();
            }
            "plugins.profile.setDeviceOverride"
            | "plugins.toolsets.set"
            | "agents.presets.save"
            | "agents.presets.delete" => {
                let snapshot = self.shell.device_plugin_profile_snapshot();
                self.persisted.plugin_profile =
                    Some(PersistedPluginProfileOverrides::from_shell_state(snapshot));
                self.persist_state();
                self.record_own_write(".brulion", true);
            }
            "vault.setConfig"
            | "layout.set"
            | "layout.reset"
            | "extensions.saveSource"
            | "extensions.restoreBuiltIn"
            | "hotkeys.resetAll"
            | "media.modelAction" => {
                self.record_own_write(".brulion", true);
            }
            "commands.run" => {
                let cmd_id = params
                    .and_then(|p| p.get("commandId"))
                    .and_then(Value::as_str);
                if cmd_id == Some("new-page")
                    && let Some(id) = value
                        .get("navigate")
                        .and_then(|n| n.get("pageId"))
                        .and_then(Value::as_str)
                {
                    self.record_own_write_with_ancestors(id);
                } else if cmd_id == Some("backup-now") {
                    self.record_own_write(".brulion-backups", true);
                } else if matches!(cmd_id, Some("toggle-theme" | "toggle-outline-style")) {
                    self.sync_and_persist_settings();
                }
            }
            _ => {}
        }

        // Structural own-write echo suppression (P1-14): every filesystem path touched by
        // `AppShell` during this RPC is drained from `TrackingFs` and registered automatically so
        // no manual per-RPC allowlist can ever drift behind new mutating methods.
        let written_paths = self.shell.drain_written_paths();
        if let Some(root) = self.active_vault_path.clone() {
            let root_path = std::path::Path::new(&root);
            let written: Vec<String> = written_paths
                .iter()
                .filter_map(|path| Path::new(path).strip_prefix(root_path).ok())
                .map(|rel| rel.to_string_lossy().replace('\\', "/"))
                .filter(|rel| !rel.is_empty())
                .collect();
            for rel in &written {
                self.record_own_write_with_ancestors(rel);
            }
            let paths = || written.iter().map(String::as_str);
            self.reactions.changed(paths(), Origin::App);
            let writes_lost = self.shell.take_written_paths_lost();
            if writes_lost {
                self.reactions.changed_somewhere(Origin::App);
            }
            if !written.is_empty() || writes_lost || EDITOR_SAVES.contains(&method) {
                self.blood_engine.mark_vault_dirty();
            }
            if EDITOR_SAVES.contains(&method) {
                self.reactions.saved(paths());
            }
        }
    }

    fn sync_and_persist_settings(&mut self) {
        if let Ok(raw) = self.shell.handle_rpc("settings.get", Value::Null)
            && let Ok(snapshot) = serde_json::from_value::<AppSettingsSnapshot>(raw)
        {
            self.persisted.settings = Some(snapshot);
            self.persist_state();
        }
    }

    fn persist_state(&self) {
        if let Some(path) = self.state_path.as_deref()
            && let Err(e) = save_vault_state(path, &self.persisted)
        {
            log::warn!("cannot persist vault state {}: {e}", path.display());
        }
    }

    fn record_own_write(&mut self, path: &str, is_prefix: bool) {
        let clean = path.trim().trim_matches('/').to_owned();
        if clean.is_empty() {
            return;
        }
        let now = Instant::now();
        self.prune_expired_echoes(now);
        if let Some(existing) = self
            .own_write_echoes
            .iter_mut()
            .find(|e| e.path == clean && e.is_prefix == is_prefix)
        {
            existing.at = now;
        } else {
            self.own_write_echoes.push(OwnWriteEcho {
                path: clean,
                is_prefix,
                at: now,
                by_extension: false,
            });
        }
    }

    fn record_own_write_with_ancestors(&mut self, path: &str) {
        let clean = path.trim().trim_matches('/');
        if clean.is_empty() {
            return;
        }
        self.record_own_write(clean, false);
        let mut cur = clean;
        while let Some((parent, _)) = cur.rsplit_once('/') {
            if !parent.is_empty() {
                self.record_own_write(parent, false);
            }
            cur = parent;
        }
    }

    fn prune_expired_echoes(&mut self, now: Instant) {
        self.own_write_echoes
            .retain(|e| now.saturating_duration_since(e.at) <= OWN_WRITE_ECHO_WINDOW);
    }

    /// Whether `events` are but the echo of own writes; those are taken out then.
    fn consume_own_write_echoes(&mut self, events: &[FsEventDto], origin: Origin) -> bool {
        let now = Instant::now();
        self.prune_expired_echoes(now);
        if self.own_write_echoes.is_empty() {
            return false;
        }

        let mut matched_exact_indices: Vec<usize> = Vec::new();
        for ev in events {
            for raw_path in [Some(ev.path.as_str()), ev.old_path.as_deref()]
                .into_iter()
                .flatten()
            {
                let clean = raw_path.trim_matches('/');
                let found = self
                    .own_write_echoes
                    .iter()
                    .enumerate()
                    .find(|(idx, echo)| {
                        if echo.is_prefix {
                            // Never let a blanket `.brulion` prefix echo swallow externally synced
                            // `.brulion/chats/*.json` files, the personal dictionary
                            // (`.brulion/dictionary.txt`), or bookmarks (`.brulion/bookmarks.json`)
                            // from another device; Brulion's own writes of them are already tracked
                            // per-file via `TrackingFs`.
                            if echo.path == ".brulion"
                                && (clean == ".brulion/chats"
                                    || clean.starts_with(".brulion/chats/")
                                    || clean == ".brulion/dictionary.txt"
                                    || clean == ".brulion/bookmarks.json")
                            {
                                false
                            } else {
                                clean == echo.path
                                    || clean
                                        .strip_prefix(echo.path.as_str())
                                        .is_some_and(|rest| rest.starts_with('/'))
                            }
                        } else {
                            !matched_exact_indices.contains(idx) && clean == echo.path
                        }
                    });
                match found {
                    Some((idx, echo)) => {
                        if !echo.is_prefix {
                            matched_exact_indices.push(idx);
                        }
                    }
                    None => return false,
                }
            }
        }

        let by_extensions: Vec<String> = matched_exact_indices
            .iter()
            .map(|&idx| &self.own_write_echoes[idx])
            .filter(|echo| echo.by_extension)
            .map(|echo| echo.path.clone())
            .collect();
        if !by_extensions.is_empty() {
            if !self.shell.holds_notes_as_on_disk(&by_extensions) {
                return false;
            }
            // (What the app took in may be more than the extension wrote: the VM knows.)
            self.reactions
                .changed(by_extensions.iter().map(String::as_str), origin);
        }

        matched_exact_indices.sort_unstable();
        for idx in matched_exact_indices.into_iter().rev() {
            self.own_write_echoes.remove(idx);
        }
        true
    }

    fn is_protected_host_dir(&self, raw_path: &str) -> bool {
        let candidate = normalize_root_str(raw_path);
        if candidate.is_empty() {
            return true;
        }
        let mut protected: Vec<String> = Vec::new();
        if let Some(home) = std::env::var_os("HOME")
            .filter(|v| !v.is_empty())
            .or_else(|| std::env::var_os("USERPROFILE").filter(|v| !v.is_empty()))
        {
            protected.push(normalize_root_str(&PathBuf::from(home).to_string_lossy()));
        }
        if let Some(dir) = self.state_dir() {
            protected.push(normalize_root_str(&dir.to_string_lossy()));
        }
        protected.push(normalize_root_str(self.shell.docs_base_dir()));
        protected
            .into_iter()
            .filter(|p| !p.is_empty())
            .any(|p| candidate == p || p.starts_with(&format!("{candidate}/")))
    }
}

fn overlay_has_io_seams(overlay: Option<&ExtensionAppOverlayDto>) -> bool {
    overlay.is_some_and(|ov| {
        ov.runtime_plugins.iter().any(|p| {
            p.seams
                .iter()
                .any(|s| matches!(s.seam.as_str(), "importer" | "exporter"))
        })
    })
}

fn read_open_vault_status(shell: &mut AppShell) -> Option<VaultStatus> {
    let value = shell.handle_rpc("vault.status", Value::Null).ok()?;
    let status: VaultStatus = serde_json::from_value(value).ok()?;
    (status.open && !status.path.is_empty()).then_some(status)
}

/// The page id of today's journal in the open notebook (`None` when it cannot be told).
fn today_journal_page_id(shell: &mut AppShell) -> Option<String> {
    let journal_val = match shell.handle_rpc("journal.list", json!({ "limit": 1 })) {
        Ok(v) => v,
        Err(e) => {
            log::warn!("cannot query journal.list for today's journal: {e}");
            return None;
        }
    };
    let journal: JournalListResult = match serde_json::from_value(journal_val) {
        Ok(j) => j,
        Err(e) => {
            log::warn!("cannot decode journal.list for today's journal: {e}");
            return None;
        }
    };
    let today = journal
        .days
        .iter()
        .find(|day| day.is_today)
        .or_else(|| journal.days.first())?;
    let page_id = today.page_id.trim();
    (!page_id.is_empty()).then(|| page_id.to_owned())
}

/// Puts today's journal into `language` while it still holds, untouched, the welcome note of
/// another language.
///
/// The default notebook is made, and its first journal seeded ([`seed_welcome_journal`]),
/// when the app starts — before the first-run setup asks for a language; the language picked
/// there (or later, the same day) follows here. The write is a compare-and-swap against the
/// other language's welcome text, so a note the user has written into is never touched.
fn relocalize_welcome_journal(shell: &mut AppShell, language: UiLanguage) {
    let Some(page_id) = today_journal_page_id(shell) else {
        return;
    };
    let content = welcome_starter_content(language);
    for seeded in [UiLanguage::Pl, UiLanguage::En, UiLanguage::De] {
        if seeded == language {
            continue;
        }
        let written = shell.handle_rpc(
            "page.write",
            json!({
                "pageId": &page_id,
                "content": content,
                "baseContent": welcome_starter_content(seeded),
            }),
        );
        if written.is_ok() {
            return;
        }
    }
}

fn seed_welcome_journal(shell: &mut AppShell, language: UiLanguage) {
    let Some(page_id) = today_journal_page_id(shell) else {
        return;
    };
    let page_id = page_id.as_str();
    let content = welcome_starter_content(language);
    if let Err(e) = shell.handle_rpc(
        "page.write",
        json!({ "pageId": page_id, "content": content }),
    ) {
        log::warn!("cannot write welcome starter journal {page_id}: {e}");
    }
}

fn welcome_starter_content(language: UiLanguage) -> &'static str {
    match language {
        UiLanguage::Pl => concat!(
            "- Witaj w Brulionie — to Twój dzisiejszy dziennik #start\n",
            "  - Łącz myśli przez [[Wikilinki]] i porządkuj notatki za pomocą #tagi\n",
            "  - Wszystkie notatki to zwykłe pliki Markdown w tym folderze — działają offline i z Syncthing\n",
            "- [ ] Zapisz swoją pierwszą myśl lub zadanie #start\n",
        ),
        UiLanguage::En => concat!(
            "- Welcome to Brulion — this is today's journal #start\n",
            "  - Connect ideas with [[Wikilinks]] and organize notes using #tags\n",
            "  - Every note is a plain Markdown file in this folder — offline-first and Syncthing-friendly\n",
            "- [ ] Write your first note or task #start\n",
        ),
        UiLanguage::De => concat!(
            "- Willkommen bei Brulion — das ist dein heutiges Tagebuch #start\n",
            "  - Verbinde Ideen mit [[Wikilinks]] und ordne Notizen mit #tags\n",
            "  - Alle Notizen sind einfache Markdown-Dateien in diesem Ordner — offline-first und Syncthing-kompatibel\n",
            "- [ ] Schreibe deine erste Notiz oder Aufgabe #start\n",
        ),
    }
}

fn patch_recent_vaults(value: &mut Value, recent: &[RecentVault]) {
    if let Some(obj) = value.as_object_mut()
        && let Ok(encoded) = serde_json::to_value(recent)
    {
        obj.insert("recentVaults".to_owned(), encoded);
    }
}

fn expand_tilde_path(raw: &str, default_vault_dir: Option<&Path>) -> Option<String> {
    let home_dir = std::env::var_os("HOME")
        .filter(|v| !v.is_empty())
        .or_else(|| std::env::var_os("USERPROFILE").filter(|v| !v.is_empty()))
        .map(PathBuf::from);
    expand_tilde_path_with_home(raw, home_dir, default_vault_dir)
}

fn expand_tilde_path_with_home(
    raw: &str,
    home_dir: Option<PathBuf>,
    default_vault_dir: Option<&Path>,
) -> Option<String> {
    let trimmed = raw.trim();
    let rest = if trimmed == "~" {
        ""
    } else {
        let after = trimmed
            .strip_prefix("~/")
            .or_else(|| trimmed.strip_prefix("~\\"))?;
        after.trim_start_matches(['/', '\\'])
    };

    let base = home_dir.or_else(|| {
        default_vault_dir
            .and_then(Path::parent)
            .filter(|p| !p.as_os_str().is_empty())
            .map(Path::to_path_buf)
    })?;

    let expanded = if rest.is_empty() {
        base
    } else {
        base.join(rest)
    };
    expanded.to_str().map(str::to_owned)
}

// ---------------------------------------------------------------------------
// Integration & unit tests
// ---------------------------------------------------------------------------

/// A watcher event as the shell's [`ExternalChange`].
fn external_change(event: &FsEventDto) -> ExternalChange {
    let kind = match event.kind {
        FsEventType::Create => ExternalChangeKind::Created,
        FsEventType::Modify => ExternalChangeKind::Modified,
        FsEventType::Delete => ExternalChangeKind::Removed,
        FsEventType::Rename => ExternalChangeKind::Renamed,
    };
    match (&event.old_path, kind) {
        (Some(from), ExternalChangeKind::Renamed) => {
            ExternalChange::renamed(from.as_str(), event.path.as_str())
        }
        // A rename without its old path: the new path appeared.
        (None, ExternalChangeKind::Renamed) => {
            ExternalChange::new(ExternalChangeKind::Created, event.path.as_str())
        }
        _ => ExternalChange::new(kind, event.path.as_str()),
    }
}

/// `spell.suggest` for the app's own requests: the backend is held only to plan the request
/// and to take its answer, not while Hunspell searches for corrections (150 ms or more a word in
/// a release build, most of a second in a debug one), so the requests the editor makes meanwhile
/// — saving, opening a page, the remote control's — are not kept waiting.
pub fn spell_suggest_without_holding(
    backend: &std::sync::Mutex<AppBackend>,
    params: Value,
) -> Result<Value, RpcError> {
    let plan = backend
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .plan_spell_suggest(params)?;
    match plan {
        brulion_app_shell::SpellSuggestPlan::Ready(result) => serde_json::to_value(result)
            .map_err(|e| RpcError::internal(format!("Failed to encode RPC result: {e}"))),
        brulion_app_shell::SpellSuggestPlan::Compute(job) => {
            let suggestions = job.run();
            backend
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .finish_spell_suggest(job, suggestions)
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;
    use std::fs;
    use std::sync::Mutex;

    use brulion_app_shell::{
        AccentName, AgentMode, AgentsListResult, AgentsSendResult, BackupsCreateResult,
        BackupsListResult, BootstrapResult, CalendarRangeResult, CleanupScanResult,
        CleanupTrashResult, CommandRunResult, CommandsListResult, CommentListResult,
        DatesParseResult, DestinationKind, DrawingImportExcalidrawResult, DrawingListResult,
        DrawingSaveResult, DrawingSceneDto, EditorStateResult, EncryptionDecryptInlineResult,
        EncryptionEncryptInlineResult, EncryptionLockNoteResult, EncryptionNoteTransformResult,
        EncryptionStatusResult, EncryptionUnlockNoteResult, ExtensionsListResult,
        ExtensionsRunCommandResult, ExtensionsToggleResult, GraphDataResult, HistoryListResult,
        HistoryReadResult, IoExportPlanResult, IoFormatsResult, LockStatus, LockUnlockResult,
        NoteMode, OutlineStyle, PageBacklinksResult, PageDeleteResult, PageDetail,
        PageOutlineResult, PagePropertiesResult, PageQrResult, PageRichBlocksResult,
        PageToggleFavoriteResult, PeriodicListResult, PeriodicOpenResult, ProjectsListResult,
        RPC_METHODS, SearchQueryResult, StatsSummaryResult, TabsState, TagsListResult,
        TaskMutationResult, TasksListResult, TemplateCreatePageResult, TemplateSaveFromPageResult,
        TemplatesListResult, ThemeResponse, ThemesApplyResult, ThemesListResult, TrashDeleteResult,
        TrashEmptyResult, TrashListResult, TrashRestoreResult, TreeListResult, VaultCloseResult,
        VimFeedResult, VimResetResult,
    };

    use super::*;
    use crate::watch::FsEventType;

    /// On a computer the device state of a notebook goes to the data folder `brulion-cli`
    /// computes, kept the user's alone; a folder that is not absolute is no place for it (the
    /// state then stays in the notebook's own `.brulion/state`).
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    #[test]
    fn the_device_state_goes_to_the_command_lines_data_folder() {
        let dir = std::env::temp_dir()
            .join("Brulion/Brulion")
            .to_string_lossy()
            .replace('\\', "/");
        let config = device_state_config(&format!(" {dir} "), Some(Path::new("/android/ignored")))
            .expect("an absolute folder");
        assert_eq!(config.app_data_dir, dir);
        assert!(config.keep_private.is_some());
        assert!(device_state_config("", Some(Path::new("/android/ignored"))).is_none());
        assert!(device_state_config("Brulion/Brulion", None).is_none());
    }

    /// On Android the device state of every notebook resolves into Tauri's private `app_data_dir`
    /// (`<app data>/vaults/<id>`), never into the desktop CLI folder and returning `None` when
    /// missing or relative.
    #[test]
    fn android_device_state_config_uses_private_app_data_dir() {
        let android_dir = Path::new(" /data/user/0/io.github.januszbit.brulion ");
        let config = device_state_config_for_platform(
            PlatformKind::Android,
            "/desktop/should/be/ignored",
            Some(android_dir),
        )
        .expect("absolute Android app_data_dir");
        assert_eq!(
            config.app_data_dir,
            "/data/user/0/io.github.januszbit.brulion"
        );
        assert!(config.keep_private.is_some());

        assert!(
            device_state_config_for_platform(
                PlatformKind::Android,
                "/desktop/should/be/ignored",
                None,
            )
            .is_none()
        );
        assert!(
            device_state_config_for_platform(
                PlatformKind::Android,
                "/desktop/should/be/ignored",
                Some(Path::new("")),
            )
            .is_none()
        );
        assert!(
            device_state_config_for_platform(
                PlatformKind::Android,
                "/desktop/should/be/ignored",
                Some(Path::new("relative/android/data")),
            )
            .is_none()
        );
        assert!(
            device_state_config_for_platform(
                PlatformKind::Ios,
                "/desktop/data",
                Some(Path::new("/ios/data")),
            )
            .is_none()
        );
        assert!(
            device_state_config_for_platform(
                PlatformKind::Web,
                "/desktop/data",
                Some(Path::new("/web/data")),
            )
            .is_none()
        );
    }

    /// End-to-end Rust check of the Android private device-state path: opening a synced notebook
    /// that still has `<notebook>/.brulion/state` (App Lock, `store.json`, version history with
    /// Polish diacritics) adopts everything into `<app data>/vaults/<id>` and removes
    /// `<notebook>/.brulion/state`; notebooks stored inside `<app data>/Brulion` or legacy
    /// `<app data>/vault` also resolve to `<app data>/vaults/<id>` without overlapping their own
    /// roots.
    #[test]
    fn android_device_state_adopts_legacy_state_and_handles_private_app_vaults() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let app_data = tmp.path().join("android-data");
        fs::create_dir_all(&app_data).expect("app data dir");
        let vault = tmp.path().join("shared-storage/Notatnik żółwia");
        fs::create_dir_all(&vault).expect("vault dir");
        fs::write(
            vault.join("Żółw.md"),
            "- Pierwsza wersja: zażółć gęślą jaźń ąćęłńóśźż\n",
        )
        .expect("seed note");
        let docs = tmp.path().join("docs");
        let slashes = |p: &Path| p.to_string_lossy().replace('\\', "/");
        let old_state = vault.join(".brulion/state");
        let old_state_str = slashes(&old_state);

        // 1. Simulate pre-fix Android session (`device_state: None`) leaving state in the vault.
        {
            let mut legacy = AppBackend::with_persisted_and_legacy(
                None,
                PersistedVaultState::default(),
                Some(vault.clone()),
                Some(docs.clone()),
                None,
                None,
            );
            assert_eq!(legacy.device_state_dir(), Some(old_state_str.as_str()));
            legacy
                .dispatch(
                    "page.write",
                    json!({
                        "pageId": "Żółw.md",
                        "content": "- Druga wersja: źdźbło ąćęłńóśźż\n",
                    }),
                )
                .expect("legacy page.write");
            let lock: LockStatus = serde_json::from_value(
                legacy
                    .dispatch(
                        "lock.configure",
                        json!({ "newPassphrase": "4829", "hint": "Cztery cyfry" }),
                    )
                    .expect("legacy lock.configure"),
            )
            .expect("LockStatus");
            assert!(lock.pin_configured);
        }
        fs::write(
            old_state.join("store.json"),
            r#"{"legacyKey":"zażółć ąćęłńóśźż"}"#,
        )
        .expect("legacy store.json");
        assert!(old_state.join("applock.json").is_file());
        assert!(old_state.join("store.json").is_file());

        // 2. Reopen with Android's private `DeviceStateConfig`: state is adopted into
        // `<app_data>/vaults/<id>` and removed from `<notebook>/.brulion/state`.
        let android_cfg = device_state_config_for_platform(
            PlatformKind::Android,
            "/desktop/ignored",
            Some(&app_data),
        )
        .expect("Android DeviceStateConfig");
        let expected_state = brulion_notebook::device_state_path(
            &StdFs::new(),
            &slashes(&app_data),
            &slashes(&vault),
        );
        {
            let mut backend = AppBackend::with_persisted_and_legacy(
                None,
                PersistedVaultState::default(),
                Some(vault.clone()),
                Some(docs.clone()),
                None,
                Some(android_cfg.clone()),
            );
            assert_eq!(backend.device_state_dir(), Some(expected_state.as_str()));
            let status: LockStatus = serde_json::from_value(
                backend
                    .dispatch("lock.status", json!({}))
                    .expect("lock.status"),
            )
            .expect("LockStatus");
            assert!(status.pin_configured && status.locked, "{status:?}");
            assert_eq!(status.hint.as_deref(), Some("Cztery cyfry"));
            let unlocked: LockUnlockResult = serde_json::from_value(
                backend
                    .dispatch("lock.unlock", json!({ "passphrase": "4829" }))
                    .expect("lock.unlock"),
            )
            .expect("LockUnlockResult");
            assert!(unlocked.unlocked);

            let listed: HistoryListResult = serde_json::from_value(
                backend
                    .dispatch("history.list", json!({ "pageId": "Żółw.md" }))
                    .expect("history.list"),
            )
            .expect("HistoryListResult");
            assert_eq!(listed.entries.len(), 1, "{listed:?}");
            let read: HistoryReadResult = serde_json::from_value(
                backend
                    .dispatch(
                        "history.read",
                        json!({ "pageId": "Żółw.md", "snapshotId": listed.entries[0].id }),
                    )
                    .expect("history.read"),
            )
            .expect("HistoryReadResult");
            assert_eq!(
                read.content,
                "- Pierwsza wersja: zażółć gęślą jaźń ąćęłńóśźż\n"
            );
        }
        assert!(
            !old_state.exists(),
            "adopted state must leave no .brulion/state in the synced notebook"
        );
        assert!(Path::new(&expected_state).join("applock.json").is_file());
        let store: Value = serde_json::from_str(
            &fs::read_to_string(Path::new(&expected_state).join("store.json"))
                .expect("adopted store.json"),
        )
        .expect("store JSON");
        assert_eq!(store["legacyKey"], "zażółć ąćęłńóśźż");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&expected_state)
                .expect("state dir metadata")
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(mode, 0o700);
        }

        // 3. Private notebooks under `<app_data>/Brulion` and legacy `<app_data>/vault` also
        // resolve to `<app_data>/vaults/<id>` without tripping the "notebook holds app_data" guard.
        for folder_name in ["Brulion", "vault"] {
            let private_vault = app_data.join(folder_name);
            fs::create_dir_all(&private_vault).expect("private vault dir");
            fs::write(private_vault.join("Notatka.md"), "- Prywatny notatnik\n")
                .expect("private note");
            let expected_private_state = brulion_notebook::device_state_path(
                &StdFs::new(),
                &slashes(&app_data),
                &slashes(&private_vault),
            );
            let backend = AppBackend::with_persisted_and_legacy(
                None,
                PersistedVaultState::default(),
                Some(private_vault.clone()),
                Some(docs.clone()),
                None,
                Some(android_cfg.clone()),
            );
            assert_eq!(
                backend.device_state_dir(),
                Some(expected_private_state.as_str())
            );
            assert!(!private_vault.join(".brulion/state").exists());
        }
    }

    #[test]
    fn app_backend_is_send_and_mutex_is_sync() {
        fn assert_send<T: Send>() {}
        fn assert_sync<T: Sync>() {}
        assert_send::<AppBackend>();
        assert_sync::<Mutex<AppBackend>>();
    }

    /// The cold start's `startup: backend:` line: each step of opening the notebook on the
    /// `brulion-startup` thread is timed on its own, in order, and the steps add up to the whole.
    #[test]
    fn a_timed_open_marks_each_step_of_opening_the_notebook() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let vault = tmp.path().join("Notatnik zażółć");
        fs::create_dir_all(&vault).expect("vault dir");
        fs::write(vault.join("Gęś.md"), "- Wpis o gęślej jaźni ąćęłńóśźż\n").expect("note");
        let state_path = tmp.path().join("config/shell-state.json");
        let mut timeline = StartupTimeline::new();
        let backend = AppBackend::with_persisted_and_legacy_timed(
            Some(state_path),
            PersistedVaultState::default(),
            Some(vault.clone()),
            Some(tmp.path().join("docs")),
            None,
            None,
            &mut timeline,
        );
        assert!(
            backend
                .active_vault_path()
                .is_some_and(|p| p.ends_with("Notatnik zażółć")),
            "{:?}",
            backend.active_vault_path()
        );
        assert_eq!(
            timeline.phase_names(),
            [
                "legacy-import",
                "shell-config",
                "open-notebook",
                "restore-settings",
                "default-notebook",
                "persist"
            ]
        );
        let sum: Duration = timeline.phases().iter().map(|(_, d)| *d).sum();
        assert_eq!(sum, timeline.total());
        assert!(
            timeline
                .summary("startup: backend")
                .starts_with("startup: backend: legacy-import ")
        );
    }

    /// A request of the background thread, the remote control or an agent may be the one that
    /// locks the notes. The windows hear of it then, not with their own next request.
    #[test]
    fn the_windows_hear_at_once_that_encrypted_notes_were_locked() {
        use std::sync::Arc;

        let tmp = tempfile::tempdir().unwrap();
        fs::write(tmp.path().join("Sejf.md"), "- Zażółć gęślą jaźń\n").unwrap();
        let mut backend = AppBackend::new();
        backend
            .dispatch(
                "vault.open",
                json!({ "path": tmp.path().to_string_lossy() }),
            )
            .unwrap();
        let told = Arc::new(Mutex::new(Vec::new()));
        let tell = Arc::clone(&told);
        backend.set_tell_windows(Box::new(move |event| tell.lock().unwrap().push(event)));
        backend.drain_events();

        backend
            .dispatch(
                "encryption.encryptNote",
                json!({ "pageId": "Sejf.md", "password": "Źdźbło trawy" }),
            )
            .unwrap();
        assert!(told.lock().unwrap().is_empty(), "the rest waits as before");
        assert!(!backend.drain_events().is_empty());

        backend.dispatch("encryption.lockNote", json!({})).unwrap();
        assert!(matches!(
            told.lock().unwrap().as_slice(),
            [ShellEvent::EncryptionLocked {
                page_id: None,
                time_over: false,
                by_hand: true,
            }]
        ));
        let queued = backend.drain_events();
        assert!(
            !queued
                .iter()
                .any(|e| matches!(e, ShellEvent::EncryptionLocked { .. })),
            "told once: {queued:?}"
        );
    }

    /// The remote control's capture hands out what waits for the windows also when it is refused:
    /// it may be the one that found the encrypted notes' time over.
    #[test]
    fn a_refused_capture_still_tells_the_windows() {
        let tmp = tempfile::tempdir().unwrap();
        fs::write(tmp.path().join("Sejf.md"), "- Zażółć gęślą jaźń\n").unwrap();
        let mut backend = AppBackend::new();
        let open = json!({ "path": tmp.path().to_string_lossy() });
        backend.dispatch("vault.open", open).unwrap();
        backend.drain_events();
        let encrypt = json!({ "pageId": "Sejf.md", "password": "Źdźbło trawy" });
        backend.dispatch("encryption.encryptNote", encrypt).unwrap();

        let (refused, events) = backend.quick_capture("   ");

        assert_eq!(refused.unwrap_err().code, "invalid_params");
        assert!(
            events
                .iter()
                .any(|e| matches!(e, ShellEvent::VaultChanged { .. })),
            "{events:?}"
        );
    }

    /// A lock that waited for a window's own next request would leave the note on its screen.
    #[test]
    fn the_windows_hear_at_once_that_the_app_was_locked_and_unlocked() {
        use std::sync::Arc;

        let tmp = tempfile::tempdir().unwrap();
        let mut backend = AppBackend::new();
        backend
            .dispatch(
                "vault.open",
                json!({ "path": tmp.path().to_string_lossy() }),
            )
            .unwrap();
        backend
            .dispatch("lock.configure", json!({ "newPassphrase": "źdźbło" }))
            .unwrap();
        let told = Arc::new(Mutex::new(Vec::new()));
        let tell = Arc::clone(&told);
        backend.set_tell_windows(Box::new(move |event| tell.lock().unwrap().push(event)));
        backend.drain_events();

        backend.dispatch("lock.lock", json!({})).unwrap();
        backend
            .dispatch("lock.unlock", json!({ "passphrase": "źdźbło" }))
            .unwrap();
        assert_eq!(
            *told.lock().unwrap(),
            [
                ShellEvent::LockChanged { locked: true },
                ShellEvent::LockChanged { locked: false }
            ]
        );
        assert!(backend.drain_events().is_empty(), "told once");
    }

    #[test]
    fn bootstrap_and_theme_roundtrip_nocny2_to_papier2() {
        let mut backend = AppBackend::new();
        let boot_val = backend.dispatch("app.bootstrap", json!({})).unwrap();
        let boot: BootstrapResult = serde_json::from_value(boot_val).unwrap();
        assert_eq!(boot.platform, current_platform());
        assert_eq!(boot.language, UiLanguage::Pl);
        assert!(boot.dark);
        assert!(boot.new_look);
        assert_eq!(boot.accent, AccentName::Coral);
        assert_eq!(boot.outline_style, OutlineStyle::Dots);
        assert!(boot.vault_path.is_empty());
        assert_eq!(
            boot.theme_css_vars.get("--brulion-bg").map(String::as_str),
            Some("#000000")
        );
        assert_eq!(
            boot.theme_css_vars
                .get("--brulion-bg-rail")
                .map(String::as_str),
            Some("#08080a")
        );
        assert_eq!(
            boot.theme_css_vars
                .get("--brulion-bg-pane")
                .map(String::as_str),
            Some("#0e0e11")
        );
        assert_eq!(
            boot.theme_css_vars
                .get("--brulion-accent")
                .map(String::as_str),
            Some("#ff7a66")
        );
        assert_eq!(
            boot.theme_css_vars
                .get("--brulion-focus-ring")
                .map(String::as_str),
            Some("#9fc3e6")
        );
        assert_eq!(
            boot.theme_css_vars
                .get("--brulion-danger")
                .map(String::as_str),
            Some("#ff5d7a")
        );

        // Preview Papier 2 without mutating active settings or emitting events.
        let preview: ThemeResponse = serde_json::from_value(
            backend
                .dispatch(
                    "theme.getCssVariables",
                    json!({ "dark": false, "newLook": true, "accent": "coral" }),
                )
                .unwrap(),
        )
        .unwrap();
        assert!(!preview.dark);
        assert_eq!(
            preview.css_vars.get("--brulion-bg").map(String::as_str),
            Some("#fbfcfd")
        );
        assert_eq!(
            preview.css_vars.get("--brulion-accent").map(String::as_str),
            Some("#b8461c")
        );
        assert!(backend.drain_events().is_empty());

        // Mutate appearance and check exact `theme.changed` ShellEvent JSON.
        let changed: ThemeResponse = serde_json::from_value(
            backend
                .dispatch(
                    "theme.setAppearance",
                    json!({
                        "dark": false,
                        "accent": "blue",
                        "outlineStyle": "lines",
                        "reduceMotion": true
                    }),
                )
                .unwrap(),
        )
        .unwrap();
        assert!(!changed.dark);
        assert_eq!(changed.accent, AccentName::Blue);
        assert_eq!(changed.outline_style, OutlineStyle::Lines);
        assert!(changed.reduce_motion);

        let events = backend.drain_events();
        assert_eq!(events.len(), 1);
        let ev_json = serde_json::to_value(&events[0]).unwrap();
        assert_eq!(ev_json["type"], "theme.changed");
        assert_eq!(ev_json["dark"], false);
        assert_eq!(ev_json["accent"], "blue");
        assert_eq!(ev_json["outlineStyle"], "lines");
        assert_eq!(ev_json["reduceMotion"], true);
        assert_eq!(ev_json["cssVars"]["--brulion-bg"], "#fbfcfd");
    }

    #[test]
    fn exercises_all_49_rpc_methods_end_to_end_on_real_os_fs() {
        let tmp = tempfile::tempdir().unwrap();
        let vault_dir = tmp.path().join("MojeNotatki");
        let vault_path = vault_dir.to_str().unwrap().to_owned();
        let state_file = tmp.path().join("config").join("shell-state.json");

        let mut backend = AppBackend::with_state_path(Some(state_file));
        let mut called: HashSet<&'static str> = HashSet::new();

        let mut call =
            |b: &mut AppBackend, method: &'static str, params: Value| -> DispatchOutcome {
                called.insert(method);
                b.dispatch_with_effects(method, params)
            };

        // 1-3. app.bootstrap, theme.getCssVariables, theme.setAppearance
        let boot: BootstrapResult = serde_json::from_value(
            call(&mut backend, "app.bootstrap", json!({}))
                .result
                .unwrap(),
        )
        .unwrap();
        assert_eq!(boot.platform, current_platform());
        let _: ThemeResponse = serde_json::from_value(
            call(&mut backend, "theme.getCssVariables", json!({}))
                .result
                .unwrap(),
        )
        .unwrap();
        let _: ThemeResponse = serde_json::from_value(
            call(
                &mut backend,
                "theme.setAppearance",
                json!({ "accent": "teal" }),
            )
            .result
            .unwrap(),
        )
        .unwrap();

        // 4-7. vault.status, vault.create, vault.close, vault.open
        let status_closed: VaultStatus = serde_json::from_value(
            call(&mut backend, "vault.status", json!({}))
                .result
                .unwrap(),
        )
        .unwrap();
        assert!(!status_closed.open);

        let create_out = call(
            &mut backend,
            "vault.create",
            json!({ "name": "MojeNotatki", "path": &vault_path }),
        );
        let created_status: VaultStatus =
            serde_json::from_value(create_out.result.unwrap()).unwrap();
        assert!(created_status.open);
        assert_eq!(created_status.name, "MojeNotatki");
        assert!(vault_dir.join(".brulion/config.json").is_file());
        assert_eq!(
            create_out.watcher.start.as_deref(),
            Some(created_status.path.as_str())
        );
        assert!(create_out.watcher.stop.is_none());
        assert!(create_out.events.iter().any(|e| matches!(
            e,
            ShellEvent::VaultChanged {
                reason: VaultChangeReason::Created,
                ..
            }
        )));

        let close_out = call(&mut backend, "vault.close", json!({}));
        let closed: VaultCloseResult = serde_json::from_value(close_out.result.unwrap()).unwrap();
        assert!(closed.closed);
        assert_eq!(
            close_out.watcher.stop.as_deref(),
            Some(created_status.path.as_str())
        );
        assert!(close_out.watcher.start.is_none());
        assert!(close_out.events.iter().any(|e| matches!(
            e,
            ShellEvent::VaultChanged {
                reason: VaultChangeReason::Closed,
                ..
            }
        )));

        let open_out = call(&mut backend, "vault.open", json!({ "path": &vault_path }));
        let opened: VaultStatus = serde_json::from_value(open_out.result.unwrap()).unwrap();
        assert!(opened.open);
        assert_eq!(
            open_out.watcher.start.as_deref(),
            Some(opened.path.as_str())
        );
        assert!(open_out.events.iter().any(|e| matches!(
            e,
            ShellEvent::VaultChanged {
                reason: VaultChangeReason::Opened,
                ..
            }
        )));

        // 8-17. page.* CRUD, backlinks, outline, favorites, properties
        let p_target: PageDetail = serde_json::from_value(
            call(
                &mut backend,
                "page.create",
                json!({ "title": "Architektura Tauri", "mode": "outline" }),
            )
            .result
            .unwrap(),
        )
        .unwrap();
        assert_eq!(p_target.id, "Architektura Tauri.md");

        let p_source: PageDetail = serde_json::from_value(
            call(
                &mut backend,
                "page.create",
                json!({ "title": "Nocny 2 — założenia", "mode": "outline" }),
            )
            .result
            .unwrap(),
        )
        .unwrap();

        let written_target: PageDetail = serde_json::from_value(
            call(
                &mut backend,
                "page.write",
                json!({
                    "pageId": &p_target.id,
                    "content": "- ## Kontrakt RPC\n- Wspólna warstwa dla Tauri i WASM #rust/tauri\n- Wspomnienie: Nocny 2 — założenia opisuje kolory.\n"
                }),
            )
            .result
            .unwrap(),
        )
        .unwrap();
        assert_eq!(written_target.blocks.len(), 3);

        let written_source: PageDetail = serde_json::from_value(
            call(
                &mut backend,
                "page.write",
                json!({
                    "pageId": &p_source.id,
                    "content": "- ## Warstwy powierzchni\n- Link do [[Architektura Tauri]] #design\n- Pierwszy punkt\n- Drugi punkt\n"
                }),
            )
            .result
            .unwrap(),
        )
        .unwrap();
        assert_eq!(written_source.blocks.len(), 4);

        let read_back: PageDetail = serde_json::from_value(
            call(&mut backend, "page.read", json!({ "pageId": &p_source.id }))
                .result
                .unwrap(),
        )
        .unwrap();
        assert_eq!(read_back.title, "Nocny 2 — założenia");

        let outline: PageOutlineResult = serde_json::from_value(
            call(
                &mut backend,
                "page.outline",
                json!({ "pageId": &p_source.id }),
            )
            .result
            .unwrap(),
        )
        .unwrap();
        assert_eq!(outline.items.len(), 1);
        assert_eq!(outline.items[0].text, "Warstwy powierzchni");

        let rich: PageRichBlocksResult = serde_json::from_value(
            call(
                &mut backend,
                "page.richBlocks",
                json!({ "pageId": &p_source.id }),
            )
            .result
            .unwrap(),
        )
        .unwrap();
        assert_eq!(rich.page_id, p_source.id);

        let backlinks: PageBacklinksResult = serde_json::from_value(
            call(
                &mut backend,
                "page.backlinks",
                json!({ "pageId": &p_target.id }),
            )
            .result
            .unwrap(),
        )
        .unwrap();
        assert!(backlinks.linked.iter().any(|b| b.page_id == p_source.id));

        let unlinked: PageBacklinksResult = serde_json::from_value(
            call(
                &mut backend,
                "page.backlinks",
                json!({ "pageId": &p_source.id }),
            )
            .result
            .unwrap(),
        )
        .unwrap();
        assert!(unlinked.unlinked.iter().any(|b| b.page_id == p_target.id));

        let fav: PageToggleFavoriteResult = serde_json::from_value(
            call(
                &mut backend,
                "page.toggleFavorite",
                json!({ "pageId": &p_source.id }),
            )
            .result
            .unwrap(),
        )
        .unwrap();
        assert!(fav.favorite);

        let set_prop: PagePropertiesResult = serde_json::from_value(
            call(
                &mut backend,
                "page.setProperty",
                json!({ "pageId": &p_source.id, "key": "status", "value": "aktywny" }),
            )
            .result
            .unwrap(),
        )
        .unwrap();
        assert!(
            set_prop
                .properties
                .iter()
                .any(|p| p.key == "status" && p.value == "aktywny")
        );

        let del_prop: PagePropertiesResult = serde_json::from_value(
            call(
                &mut backend,
                "page.deleteProperty",
                json!({ "pageId": &p_source.id, "key": "status" }),
            )
            .result
            .unwrap(),
        )
        .unwrap();
        assert!(del_prop.properties.iter().all(|p| p.key != "status"));

        // 18-20. editor.open, editor.command (M2 outliner: splitBlock, indentBlock, outdentBlock,
        //        undo, redo), editor.blocks
        let ed_open: EditorStateResult = serde_json::from_value(
            call(
                &mut backend,
                "editor.open",
                json!({ "pageId": &p_source.id }),
            )
            .result
            .unwrap(),
        )
        .unwrap();
        assert_eq!(ed_open.mode, NoteMode::Outline);
        assert_eq!(ed_open.blocks.len(), 4);
        let third_id = ed_open.blocks[2].id.clone();
        let fourth_id = ed_open.blocks[3].id.clone();

        // indentBlock
        let ed_indented: EditorStateResult = serde_json::from_value(
            call(
                &mut backend,
                "editor.command",
                json!({
                    "pageId": &p_source.id,
                    "command": { "type": "indentBlock", "blockId": &fourth_id }
                }),
            )
            .result
            .unwrap(),
        )
        .unwrap();
        assert_eq!(
            ed_indented
                .blocks
                .iter()
                .find(|b| b.id == fourth_id)
                .unwrap()
                .indent,
            1
        );

        // splitBlock
        let split_offset = "Pierwszy ".len();
        let ed_split: EditorStateResult = serde_json::from_value(
            call(
                &mut backend,
                "editor.command",
                json!({
                    "pageId": &p_source.id,
                    "command": { "type": "splitBlock", "blockId": &third_id, "offset": split_offset }
                }),
            )
            .result
            .unwrap(),
        )
        .unwrap();
        assert_eq!(ed_split.blocks.len(), 5);
        assert!(ed_split.blocks.iter().any(|b| b.text == "punkt"));

        // undo reverts splitBlock
        let ed_undo: EditorStateResult = serde_json::from_value(
            call(
                &mut backend,
                "editor.command",
                json!({ "pageId": &p_source.id, "command": { "type": "undo" } }),
            )
            .result
            .unwrap(),
        )
        .unwrap();
        assert_eq!(ed_undo.blocks.len(), 4);

        // redo re-applies splitBlock
        let ed_redo: EditorStateResult = serde_json::from_value(
            call(
                &mut backend,
                "editor.command",
                json!({ "pageId": &p_source.id, "command": { "type": "redo" } }),
            )
            .result
            .unwrap(),
        )
        .unwrap();
        assert_eq!(ed_redo.blocks.len(), 5);

        let ed_blocks: EditorStateResult = serde_json::from_value(
            call(
                &mut backend,
                "editor.blocks",
                json!({ "pageId": &p_source.id }),
            )
            .result
            .unwrap(),
        )
        .unwrap();
        assert_eq!(ed_blocks.blocks.len(), 5);

        // Create a throwaway page to test page.rename & page.delete cleanly.
        let p_tmp: PageDetail = serde_json::from_value(
            call(
                &mut backend,
                "page.create",
                json!({ "title": "Szkic roboczy" }),
            )
            .result
            .unwrap(),
        )
        .unwrap();
        let renamed: PageDetail = serde_json::from_value(
            call(
                &mut backend,
                "page.rename",
                json!({ "pageId": &p_tmp.id, "title": "Szkic finalny" }),
            )
            .result
            .unwrap(),
        )
        .unwrap();
        assert_eq!(renamed.id, "Szkic finalny.md");

        let created_folder = call(
            &mut backend,
            "folder.create",
            json!({ "name": "Projekty ąćęłńóśźż" }),
        )
        .result
        .unwrap();
        let target_folder_id = created_folder["folderId"].as_str().unwrap().to_owned();
        let moved: PageDetail = serde_json::from_value(
            call(
                &mut backend,
                "page.move",
                json!({ "pageId": &renamed.id, "folderId": &target_folder_id }),
            )
            .result
            .unwrap(),
        )
        .unwrap();
        assert_eq!(moved.id, "Projekty ąćęłńóśźż/Szkic finalny.md");

        // A followed link opens the page it names; a page that does not exist is made empty.
        let followed = call(
            &mut backend,
            "page.followLink",
            json!({ "target": "Szkic finalny#Plan", "fromPageId": "Architektura Tauri.md" }),
        )
        .result
        .unwrap();
        assert_eq!(followed["pageId"], json!(moved.id));
        assert_eq!(followed["created"], json!(false));

        let deleted: PageDeleteResult = serde_json::from_value(
            call(&mut backend, "page.delete", json!({ "pageId": &moved.id }))
                .result
                .unwrap(),
        )
        .unwrap();
        assert!(deleted.deleted);

        // 21-23. tasks.add, tasks.list, tasks.toggle
        let added_task: TaskMutationResult = serde_json::from_value(
            call(
                &mut backend,
                "tasks.add",
                json!({
                    "text": "Sprawdzić brulion-app-shell w Tauri #rust/tauri",
                    "due": "today",
                    "priority": "high"
                }),
            )
            .result
            .unwrap(),
        )
        .unwrap();
        assert!(!added_task.task.done);
        assert_eq!(added_task.counts.open, 1);

        let tasks_list: TasksListResult = serde_json::from_value(
            call(&mut backend, "tasks.list", json!({ "filter": "all" }))
                .result
                .unwrap(),
        )
        .unwrap();
        assert_eq!(tasks_list.counts.open, 1);

        let toggled_task: TaskMutationResult = serde_json::from_value(
            call(
                &mut backend,
                "tasks.toggle",
                json!({ "taskId": &added_task.task.id, "done": true }),
            )
            .result
            .unwrap(),
        )
        .unwrap();
        assert!(toggled_task.task.done);
        assert_eq!(toggled_task.counts.done, 1);

        // 24-25. tree.list, journal.list
        let tree_val = call(&mut backend, "tree.list", json!({})).result.unwrap();
        assert!(tree_val["totalPages"].as_u64().unwrap() >= 3);

        let journal: JournalListResult = serde_json::from_value(
            call(&mut backend, "journal.list", json!({ "limit": 5 }))
                .result
                .unwrap(),
        )
        .unwrap();
        assert!(!journal.days.is_empty());
        assert!(journal.days[0].is_today);
        let today_iso = journal.today_summary.date.clone();

        // 26. calendar.range
        let cal: CalendarRangeResult = serde_json::from_value(
            call(
                &mut backend,
                "calendar.range",
                json!({ "start": &today_iso, "end": &today_iso, "view": "month" }),
            )
            .result
            .unwrap(),
        )
        .unwrap();
        assert_eq!(cal.today, today_iso);

        // 27-29. search.query (BM25+ Polish diacritic folding), tags.list, graph.data
        let search: SearchQueryResult = serde_json::from_value(
            call(
                &mut backend,
                "search.query",
                json!({ "query": "zalozenia" }),
            )
            .result
            .unwrap(),
        )
        .unwrap();
        assert!(search.results.iter().any(|r| r.page_id == p_source.id));

        let tags: TagsListResult =
            serde_json::from_value(call(&mut backend, "tags.list", json!({})).result.unwrap())
                .unwrap();
        let nested = tags.tags.iter().find(|t| t.name == "rust/tauri").unwrap();
        assert_eq!(nested.parent.as_deref(), Some("rust"));

        let graph: GraphDataResult = serde_json::from_value(
            call(
                &mut backend,
                "graph.data",
                json!({ "centerPageId": &p_source.id }),
            )
            .result
            .unwrap(),
        )
        .unwrap();
        assert!(graph.nodes.len() >= 2);
        assert!(!graph.edges.is_empty());

        // 30-31. commands.list, commands.run
        let cmds: CommandsListResult = serde_json::from_value(
            call(&mut backend, "commands.list", json!({ "query": "motyw" }))
                .result
                .unwrap(),
        )
        .unwrap();
        assert!(cmds.commands.iter().any(|c| c.id == "toggle-theme"));

        let cmd_run: CommandRunResult = serde_json::from_value(
            call(
                &mut backend,
                "commands.run",
                json!({ "commandId": "go-tasks" }),
            )
            .result
            .unwrap(),
        )
        .unwrap();
        assert!(cmd_run.ok);
        assert_eq!(
            cmd_run.navigate.as_ref().map(|t| t.destination),
            Some(DestinationKind::Tasks)
        );

        // 32-35. tabs.state, tabs.open, tabs.select, tabs.close
        let tabs0: TabsState =
            serde_json::from_value(call(&mut backend, "tabs.state", json!({})).result.unwrap())
                .unwrap();
        assert_eq!(tabs0.tabs.len(), 1);

        let tabs1: TabsState = serde_json::from_value(
            call(
                &mut backend,
                "tabs.open",
                json!({ "target": { "destination": "page", "pageId": &p_target.id } }),
            )
            .result
            .unwrap(),
        )
        .unwrap();
        assert_eq!(tabs1.tabs.len(), 2);
        let second_tab_id = tabs1.tabs[1].id.clone();

        let tabs2: TabsState = serde_json::from_value(
            call(
                &mut backend,
                "tabs.select",
                json!({ "tabId": &tabs0.tabs[0].id }),
            )
            .result
            .unwrap(),
        )
        .unwrap();
        assert_eq!(tabs2.active_tab_id, tabs0.tabs[0].id);

        let tabs3: TabsState = serde_json::from_value(
            call(
                &mut backend,
                "tabs.close",
                json!({ "tabId": second_tab_id }),
            )
            .result
            .unwrap(),
        )
        .unwrap();
        assert_eq!(tabs3.tabs.len(), 1);

        // 36-37. sync.status, sync.trigger
        let sync0: SyncStatus =
            serde_json::from_value(call(&mut backend, "sync.status", json!({})).result.unwrap())
                .unwrap();
        assert_eq!(sync0.conflict_count, 0);

        let sync1_out = call(&mut backend, "sync.trigger", json!({}));
        let _: SyncStatus = serde_json::from_value(sync1_out.result.unwrap()).unwrap();
        assert!(
            sync1_out
                .events
                .iter()
                .any(|e| matches!(e, ShellEvent::SyncStatus { .. }))
        );

        // 38-39. agents.list, agents.send
        let agents0: AgentsListResult =
            serde_json::from_value(call(&mut backend, "agents.list", json!({})).result.unwrap())
                .unwrap();
        assert!(agents0.threads.is_empty());

        let sent: AgentsSendResult = serde_json::from_value(
            call(
                &mut backend,
                "agents.send",
                json!({ "message": "Podsumuj notatki", "mode": "notes" }),
            )
            .result
            .unwrap(),
        )
        .unwrap();
        assert_eq!(sent.thread.mode, AgentMode::Notes);
        assert_eq!(sent.thread.messages.len(), 2);

        // 40-41. settings.get, settings.set
        let s0: AppSettingsSnapshot = serde_json::from_value(
            call(&mut backend, "settings.get", json!({}))
                .result
                .unwrap(),
        )
        .unwrap();
        assert_eq!(s0.language, UiLanguage::Pl);

        let s1: AppSettingsSnapshot = serde_json::from_value(
            call(
                &mut backend,
                "settings.set",
                json!({ "patch": { "language": "en", "dark": false } }),
            )
            .result
            .unwrap(),
        )
        .unwrap();
        assert_eq!(s1.language, UiLanguage::En);
        assert!(!s1.dark);

        // 42-44. extensions.list, extensions.runCommand, extensions.toggle
        let exts: ExtensionsListResult = serde_json::from_value(
            call(&mut backend, "extensions.list", json!({}))
                .result
                .unwrap(),
        )
        .unwrap();
        assert!(exts.extensions.iter().any(|e| e.id == "silownia"));

        let ext_run: ExtensionsRunCommandResult = serde_json::from_value(
            call(
                &mut backend,
                "extensions.runCommand",
                json!({ "extensionId": "silownia", "commandId": "start" }),
            )
            .result
            .unwrap(),
        )
        .unwrap();
        assert!(ext_run.ok);

        let ext_off: ExtensionsToggleResult = serde_json::from_value(
            call(
                &mut backend,
                "extensions.toggle",
                json!({ "id": "silownia", "enabled": false }),
            )
            .result
            .unwrap(),
        )
        .unwrap();
        assert!(!ext_off.extension.enabled);

        // 45-46. backups.list, backups.create (real ZIP on StdFs!)
        let b0: BackupsListResult = serde_json::from_value(
            call(&mut backend, "backups.list", json!({}))
                .result
                .unwrap(),
        )
        .unwrap();
        assert!(b0.backups.is_empty());

        let b_created: BackupsCreateResult = serde_json::from_value(
            call(&mut backend, "backups.create", json!({}))
                .result
                .unwrap(),
        )
        .unwrap();
        assert!(b_created.created);
        assert!(
            b_created
                .backup
                .as_ref()
                .is_some_and(|b| b.complete && b.size_bytes > 0)
        );

        let b1: BackupsListResult = serde_json::from_value(
            call(&mut backend, "backups.list", json!({}))
                .result
                .unwrap(),
        )
        .unwrap();
        assert_eq!(b1.backups.len(), 1);
        assert!(b1.backups[0].complete);

        // 47-48. io.formats, io.exportPlan
        let formats: IoFormatsResult =
            serde_json::from_value(call(&mut backend, "io.formats", json!({})).result.unwrap())
                .unwrap();
        assert_eq!(formats.import_formats.len(), 19);
        assert_eq!(formats.export_formats.len(), 11);

        let plan: IoExportPlanResult = serde_json::from_value(
            call(
                &mut backend,
                "io.exportPlan",
                json!({ "format": "markdown-zip", "scope": "vault" }),
            )
            .result
            .unwrap(),
        )
        .unwrap();
        assert!(plan.file_count >= 3);
        assert!(plan.preview_path.ends_with(".zip"));

        // 49. projects.list
        let projects: ProjectsListResult = serde_json::from_value(
            call(&mut backend, "projects.list", json!({}))
                .result
                .unwrap(),
        )
        .unwrap();
        assert!(projects.projects.is_empty());

        // 50-51. flashcards.due, flashcards.review
        let _ = call(&mut backend, "flashcards.due", json!({}))
            .result
            .unwrap();
        let fc_missing = call(
            &mut backend,
            "flashcards.review",
            json!({ "cardId": "missing", "rating": 3 }),
        )
        .result
        .unwrap_err();
        assert_eq!(fc_missing.code, "not_found");

        // 52-53. habits.summary, habits.toggle
        let _ = call(&mut backend, "habits.summary", json!({}))
            .result
            .unwrap();
        let hab_missing = call(
            &mut backend,
            "habits.toggle",
            json!({ "habitId": "missing" }),
        )
        .result
        .unwrap_err();
        assert_eq!(hab_missing.code, "not_found");

        // 54-55. canvas.save, canvas.read
        let _ = call(
            &mut backend,
            "canvas.save",
            json!({
                "canvas": {
                    "id": "board.canvas",
                    "title": "Board",
                    "nodes": [],
                    "edges": []
                }
            }),
        )
        .result
        .unwrap();
        let _ = call(
            &mut backend,
            "canvas.read",
            json!({ "canvasId": "board.canvas" }),
        )
        .result
        .unwrap();

        // 56-57. conflicts.list, conflicts.resolve
        let _ = call(&mut backend, "conflicts.list", json!({}))
            .result
            .unwrap();
        let conflict_missing = call(
            &mut backend,
            "conflicts.resolve",
            json!({ "conflictId": "missing", "choice": "local" }),
        )
        .result
        .unwrap();
        assert_eq!(conflict_missing["resolved"], false);

        // 58-59. replace.preview, replace.apply
        let _ = call(
            &mut backend,
            "replace.preview",
            json!({ "find": "nonexistent-needle", "replace": "replacement" }),
        )
        .result
        .unwrap();
        let _ = call(
            &mut backend,
            "replace.apply",
            json!({ "find": "nonexistent-needle", "replace": "replacement" }),
        )
        .result
        .unwrap();

        // 60. attachments.list
        let _ = call(&mut backend, "attachments.list", json!({}))
            .result
            .unwrap();

        // 61-65. lock.status, lock.configure, lock.activity, lock.lock, lock.unlock
        let _ = call(&mut backend, "lock.status", json!({})).result.unwrap();
        let lock_cfg: LockStatus = serde_json::from_value(
            call(
                &mut backend,
                "lock.configure",
                json!({
                    "newPassphrase": "4829",
                    "idleTimeoutMinutes": 15,
                    "lockOnBackground": true
                }),
            )
            .result
            .unwrap(),
        )
        .unwrap();
        assert!(lock_cfg.pin_configured);
        let lock_act: LockStatus = serde_json::from_value(
            call(
                &mut backend,
                "lock.activity",
                json!({ "event": "activity" }),
            )
            .result
            .unwrap(),
        )
        .unwrap();
        assert!(!lock_act.locked);
        let _ = call(&mut backend, "lock.lock", json!({})).result.unwrap();
        let lock_unlocked: LockUnlockResult = serde_json::from_value(
            call(&mut backend, "lock.unlock", json!({ "passphrase": "4829" }))
                .result
                .unwrap(),
        )
        .unwrap();
        assert!(lock_unlocked.unlocked);
        let lock_removed: LockStatus = serde_json::from_value(
            call(
                &mut backend,
                "lock.configure",
                json!({ "currentPassphrase": "4829", "removePin": true }),
            )
            .result
            .unwrap(),
        )
        .unwrap();
        assert!(!lock_removed.pin_configured);

        // 64-65. notifications.list, notifications.markAllRead
        let _ = call(&mut backend, "notifications.list", json!({}))
            .result
            .unwrap();
        let _ = call(&mut backend, "notifications.markAllRead", json!({}))
            .result
            .unwrap();

        // 66-69. trash.list, trash.restore, trash.deletePermanent, trash.empty
        let trash_listed: TrashListResult =
            serde_json::from_value(call(&mut backend, "trash.list", json!({})).result.unwrap())
                .unwrap();
        assert!(!trash_listed.items.is_empty());

        let trash_restored: TrashRestoreResult = serde_json::from_value(
            call(
                &mut backend,
                "trash.restore",
                json!({ "trashPath": &trash_listed.items[0].trash_path }),
            )
            .result
            .unwrap(),
        )
        .unwrap();
        assert!(!trash_restored.restored_path.is_empty());

        let p_trash_perm: PageDetail = serde_json::from_value(
            call(
                &mut backend,
                "page.create",
                json!({ "title": "Trash Perm" }),
            )
            .result
            .unwrap(),
        )
        .unwrap();
        let p_trash_empty: PageDetail = serde_json::from_value(
            call(
                &mut backend,
                "page.create",
                json!({ "title": "Trash Empty" }),
            )
            .result
            .unwrap(),
        )
        .unwrap();
        let _ = call(
            &mut backend,
            "page.delete",
            json!({ "pageId": &p_trash_perm.id }),
        )
        .result
        .unwrap();
        let _ = call(
            &mut backend,
            "page.delete",
            json!({ "pageId": &p_trash_empty.id }),
        )
        .result
        .unwrap();

        let trash_after_delete: TrashListResult =
            serde_json::from_value(call(&mut backend, "trash.list", json!({})).result.unwrap())
                .unwrap();
        let perm_target = trash_after_delete
            .items
            .iter()
            .find(|i| i.original_path == p_trash_perm.id)
            .expect("Trash Perm in trash");
        let trash_perm: TrashDeleteResult = serde_json::from_value(
            call(
                &mut backend,
                "trash.deletePermanent",
                json!({ "trashPath": &perm_target.trash_path }),
            )
            .result
            .unwrap(),
        )
        .unwrap();
        assert!(trash_perm.ok);

        let trash_emptied: TrashEmptyResult =
            serde_json::from_value(call(&mut backend, "trash.empty", json!({})).result.unwrap())
                .unwrap();
        assert!(trash_emptied.removed_count >= 1);

        // 70-72. history.list, history.read, history.restore
        let hist_list: HistoryListResult = serde_json::from_value(
            call(
                &mut backend,
                "history.list",
                json!({ "pageId": &p_source.id }),
            )
            .result
            .unwrap(),
        )
        .unwrap();
        assert!(!hist_list.entries.is_empty());

        let hist_snap_id = hist_list.entries[0].id.clone();
        let hist_read: HistoryReadResult = serde_json::from_value(
            call(
                &mut backend,
                "history.read",
                json!({ "pageId": &p_source.id, "snapshotId": &hist_snap_id }),
            )
            .result
            .unwrap(),
        )
        .unwrap();
        assert_eq!(hist_read.snapshot_id, hist_snap_id);

        let hist_restored: PageDetail = serde_json::from_value(
            call(
                &mut backend,
                "history.restore",
                json!({ "pageId": &p_source.id, "snapshotId": &hist_snap_id }),
            )
            .result
            .unwrap(),
        )
        .unwrap();
        assert_eq!(hist_restored.id, p_source.id);

        // 73-74. cleanup.scan, cleanup.trash
        let orphan_page: PageDetail = serde_json::from_value(
            call(
                &mut backend,
                "page.create",
                json!({ "title": "Orphan Cleanup" }),
            )
            .result
            .unwrap(),
        )
        .unwrap();
        let cleanup_scan: CleanupScanResult = serde_json::from_value(
            call(&mut backend, "cleanup.scan", json!({}))
                .result
                .unwrap(),
        )
        .unwrap();
        assert!(
            cleanup_scan
                .items
                .iter()
                .any(|item| item.path == orphan_page.id)
        );
        let cleanup_trashed: CleanupTrashResult = serde_json::from_value(
            call(
                &mut backend,
                "cleanup.trash",
                // (The notebook has an encrypted note by now, whose links nobody can read.)
                json!({ "paths": [&orphan_page.id], "evenIfUncertain": true }),
            )
            .result
            .unwrap(),
        )
        .unwrap();
        assert_eq!(cleanup_trashed.trashed_count, 1);

        // 75-76. periodic.list, periodic.open
        let periodic_list: PeriodicListResult = serde_json::from_value(
            call(&mut backend, "periodic.list", json!({}))
                .result
                .unwrap(),
        )
        .unwrap();
        assert!(!periodic_list.current_weekly.path.is_empty());
        assert!(!periodic_list.current_monthly.path.is_empty());

        let periodic_opened: PeriodicOpenResult = serde_json::from_value(
            call(&mut backend, "periodic.open", json!({ "period": "weekly" }))
                .result
                .unwrap(),
        )
        .unwrap();
        assert!(!periodic_opened.page_id.is_empty());

        // 77-79. templates.saveFromPage, templates.list, templates.createPage
        let saved_tpl: TemplateSaveFromPageResult = serde_json::from_value(
            call(
                &mut backend,
                "templates.saveFromPage",
                json!({ "pageId": &p_source.id, "templateName": "Tauri Szablon" }),
            )
            .result
            .unwrap(),
        )
        .unwrap();
        assert!(saved_tpl.template_path.ends_with("Tauri Szablon.md"));

        let listed_tpls: TemplatesListResult = serde_json::from_value(
            call(&mut backend, "templates.list", json!({}))
                .result
                .unwrap(),
        )
        .unwrap();
        assert!(
            listed_tpls
                .templates
                .iter()
                .any(|tpl| tpl.path == saved_tpl.template_path)
        );

        let from_tpl: TemplateCreatePageResult = serde_json::from_value(
            call(
                &mut backend,
                "templates.createPage",
                json!({
                    "templatePath": &saved_tpl.template_path,
                    "title": "Z szablonu Tauri"
                }),
            )
            .result
            .unwrap(),
        )
        .unwrap();
        assert!(!from_tpl.page_id.is_empty());

        // 80. stats.summary
        let stats: StatsSummaryResult = serde_json::from_value(
            call(
                &mut backend,
                "stats.summary",
                json!({ "pageId": &p_source.id }),
            )
            .result
            .unwrap(),
        )
        .unwrap();
        assert!(stats.page.is_some());
        assert!(stats.vault.total_pages > 0);

        // 81. page.qr
        let qr: PageQrResult = serde_json::from_value(
            call(&mut backend, "page.qr", json!({ "pageId": &p_source.id }))
                .result
                .unwrap(),
        )
        .unwrap();
        assert!(!qr.parts.is_empty());
        assert!(qr.parts[0].size >= 21);

        // 82-88. encryption.* (inline Meld Encrypt + full .mdenc lifecycle)
        let enc_page: PageDetail = serde_json::from_value(
            call(
                &mut backend,
                "page.create",
                json!({ "title": "Sekret Tauri" }),
            )
            .result
            .unwrap(),
        )
        .unwrap();
        let inline_enc: EncryptionEncryptInlineResult = serde_json::from_value(
            call(
                &mut backend,
                "encryption.encryptInline",
                json!({
                    "pageId": &enc_page.id,
                    "text": "Tajny token",
                    "password": "haslo-inline",
                    "hint": "podpowiedz",
                    "hidden": true
                }),
            )
            .result
            .unwrap(),
        )
        .unwrap();
        assert!(inline_enc.ok);

        let enc_status: EncryptionStatusResult = serde_json::from_value(
            call(
                &mut backend,
                "encryption.status",
                json!({ "pageId": &enc_page.id }),
            )
            .result
            .unwrap(),
        )
        .unwrap();
        assert_eq!(enc_status.inline_spans.len(), 1);

        let inline_dec: EncryptionDecryptInlineResult = serde_json::from_value(
            call(
                &mut backend,
                "encryption.decryptInline",
                json!({
                    "pageId": &enc_page.id,
                    "spanIndex": 0,
                    "password": "haslo-inline",
                    "permanent": true
                }),
            )
            .result
            .unwrap(),
        )
        .unwrap();
        assert!(inline_dec.ok);

        let full_enc: EncryptionNoteTransformResult = serde_json::from_value(
            call(
                &mut backend,
                "encryption.encryptNote",
                json!({
                    "pageId": &enc_page.id,
                    "password": "haslo-notatki",
                    "hint": "klucz"
                }),
            )
            .result
            .unwrap(),
        )
        .unwrap();
        assert!(full_enc.ok);

        let locked_note: EncryptionLockNoteResult = serde_json::from_value(
            call(
                &mut backend,
                "encryption.lockNote",
                json!({ "pageId": &full_enc.page_id }),
            )
            .result
            .unwrap(),
        )
        .unwrap();
        assert!(locked_note.ok);

        let unlocked_note: EncryptionUnlockNoteResult = serde_json::from_value(
            call(
                &mut backend,
                "encryption.unlockNote",
                json!({
                    "pageId": &full_enc.page_id,
                    "password": "haslo-notatki"
                }),
            )
            .result
            .unwrap(),
        )
        .unwrap();
        assert!(unlocked_note.ok);

        let dec_perm: EncryptionNoteTransformResult = serde_json::from_value(
            call(
                &mut backend,
                "encryption.decryptNotePermanently",
                json!({
                    "pageId": &full_enc.page_id,
                    "password": "haslo-notatki"
                }),
            )
            .result
            .unwrap(),
        )
        .unwrap();
        assert!(dec_perm.ok);

        // 89-101. Wave 9: dates.parse, vim.*, comments.*, themes.*, drawing.*
        let parsed_date: DatesParseResult = serde_json::from_value(
            call(
                &mut backend,
                "dates.parse",
                json!({ "phrase": "jutro o 9", "locale": "pl" }),
            )
            .result
            .unwrap(),
        )
        .unwrap();
        assert!(parsed_date.matched);
        assert_eq!(parsed_date.time.as_deref(), Some("09:00"));

        let vim_moved: VimFeedResult = serde_json::from_value(
            call(
                &mut backend,
                "vim.feed",
                json!({ "text": "hello world", "line": 0, "column": 0, "key": "w" }),
            )
            .result
            .unwrap(),
        )
        .unwrap();
        assert!(vim_moved.handled);
        assert_eq!(vim_moved.column, 6);

        let vim_reset: VimResetResult =
            serde_json::from_value(call(&mut backend, "vim.reset", json!({})).result.unwrap())
                .unwrap();
        assert_eq!(vim_reset.mode, "normal");

        let comment_added: CommentListResult = serde_json::from_value(
            call(
                &mut backend,
                "comments.add",
                json!({
                    "pageId": &p_source.id,
                    "author": "Ania",
                    "body": "Uwaga na realnym OS FS",
                    "quote": "Pierwszy punkt"
                }),
            )
            .result
            .unwrap(),
        )
        .unwrap();
        assert_eq!(comment_added.open_count, 1);
        let comment_id = comment_added.threads[0].root.id.clone();

        let comments_listed: CommentListResult = serde_json::from_value(
            call(
                &mut backend,
                "comments.list",
                json!({ "pageId": &p_source.id }),
            )
            .result
            .unwrap(),
        )
        .unwrap();
        assert_eq!(comments_listed.threads.len(), 1);

        let comment_resolved: CommentListResult = serde_json::from_value(
            call(
                &mut backend,
                "comments.resolve",
                json!({
                    "pageId": &p_source.id,
                    "commentId": &comment_id,
                    "resolved": true
                }),
            )
            .result
            .unwrap(),
        )
        .unwrap();
        assert_eq!(comment_resolved.open_count, 0);

        let comment_deleted: CommentListResult = serde_json::from_value(
            call(
                &mut backend,
                "comments.delete",
                json!({
                    "pageId": &p_source.id,
                    "commentId": &comment_id
                }),
            )
            .result
            .unwrap(),
        )
        .unwrap();
        assert!(comment_deleted.threads.is_empty());

        let theme_page: PageDetail = serde_json::from_value(
            call(
                &mut backend,
                "page.create",
                json!({ "title": "Motyw Tauri", "mode": "document" }),
            )
            .result
            .unwrap(),
        )
        .unwrap();
        let _ = call(
            &mut backend,
            "page.write",
            json!({
                "pageId": &theme_page.id,
                "content": "---\ntags: [theme]\n---\n```theme\naccent: #1f8a80\ndark:\n  bg: #14110c\n```\n"
            }),
        )
        .result
        .unwrap();

        let themes_listed: ThemesListResult =
            serde_json::from_value(call(&mut backend, "themes.list", json!({})).result.unwrap())
                .unwrap();
        assert!(themes_listed.pages.iter().any(|p| p.path == theme_page.id));

        let theme_applied: ThemesApplyResult = serde_json::from_value(
            call(
                &mut backend,
                "themes.apply",
                json!({ "themePath": &theme_page.id }),
            )
            .result
            .unwrap(),
        )
        .unwrap();
        assert!(theme_applied.applied_tokens >= 2);
        let _ = call(&mut backend, "themes.apply", json!({}))
            .result
            .unwrap();

        let drawing_saved: DrawingSaveResult = serde_json::from_value(
            call(
                &mut backend,
                "drawing.save",
                json!({
                    "name": "Diagram Tauri",
                    "width": 640.0,
                    "height": 400.0,
                    "darkBacking": true,
                    "elements": [
                        {
                            "id": "r1",
                            "kind": "rect",
                            "x": 20.0,
                            "y": 20.0,
                            "width": 120.0,
                            "height": 80.0,
                            "points": [],
                            "strokeColor": "#ff7a66",
                            "strokeWidth": 2.0
                        }
                    ]
                }),
            )
            .result
            .unwrap(),
        )
        .unwrap();
        assert_eq!(drawing_saved.element_count, 1);

        let drawing_read: DrawingSceneDto = serde_json::from_value(
            call(
                &mut backend,
                "drawing.read",
                json!({ "path": &drawing_saved.path }),
            )
            .result
            .unwrap(),
        )
        .unwrap();
        assert!(drawing_read.dark_backing);
        assert_eq!(drawing_read.elements.len(), 1);

        let drawing_list: DrawingListResult = serde_json::from_value(
            call(&mut backend, "drawing.list", json!({}))
                .result
                .unwrap(),
        )
        .unwrap();
        assert!(
            drawing_list
                .drawings
                .iter()
                .any(|d| d.path == drawing_saved.path)
        );

        fs::write(
            vault_dir.join("Import.excalidraw.md"),
            concat!(
                "---\n",
                "excalidraw-plugin: parsed\n",
                "---\n\n",
                "%%\n",
                "## Drawing\n",
                "```json\n",
                "{\"type\":\"excalidraw\",\"version\":2,\"elements\":[{\"id\":\"e1\",\"type\":\"ellipse\",\"x\":10,\"y\":10,\"width\":80,\"height\":50,\"angle\":0,\"strokeColor\":\"#1e1e1e\",\"backgroundColor\":\"transparent\",\"fillStyle\":\"solid\",\"strokeWidth\":2,\"strokeStyle\":\"solid\",\"roughness\":0,\"opacity\":100,\"groupIds\":[],\"frameId\":null,\"roundness\":null,\"seed\":1,\"version\":1,\"versionNonce\":1,\"isDeleted\":false,\"boundElements\":null,\"updated\":1761600000000,\"link\":null,\"locked\":false}],\"appState\":{},\"files\":{}}\n",
                "```\n",
                "%%\n",
            ),
        )
        .unwrap();
        let imported: DrawingImportExcalidrawResult = serde_json::from_value(
            call(
                &mut backend,
                "drawing.importExcalidraw",
                json!({ "sourcePath": "Import.excalidraw.md", "targetName": "ImportedTauri" }),
            )
            .result
            .unwrap(),
        )
        .unwrap();
        assert_eq!(imported.path, "assets/ImportedTauri.svg");
        assert_eq!(imported.element_count, 1);

        // 107-133. Wave 10: Obsidian parity RPCs on real OS filesystem.
        assert!(call(&mut backend, "canvas.list", json!({})).result.is_ok());

        assert!(
            call(
                &mut backend,
                "bases.save",
                json!({
                    "path": "Projekty.base",
                    "yaml": "views:\n  - type: table\n    name: Tabela\n    order:\n      - file.name\n"
                }),
            )
            .result
            .is_ok()
        );
        let bases_list = call(&mut backend, "bases.list", json!({})).result.unwrap();
        assert!(
            bases_list["bases"]
                .as_array()
                .is_some_and(|a| !a.is_empty())
        );
        assert!(
            call(
                &mut backend,
                "bases.evaluate",
                json!({ "path": "Projekty.base" }),
            )
            .result
            .is_ok()
        );

        assert!(
            call(&mut backend, "properties.list", json!({}))
                .result
                .is_ok()
        );
        assert!(
            call(
                &mut backend,
                "properties.manage",
                json!({ "action": "setType", "key": "status", "valueType": "text" }),
            )
            .result
            .is_ok()
        );

        assert!(
            call(
                &mut backend,
                "bookmarks.save",
                json!({
                    "items": [{ "id": "b1", "kind": "file", "title": "Start", "path": &p_source.id }]
                }),
            )
            .result
            .is_ok()
        );
        let bms = call(&mut backend, "bookmarks.list", json!({}))
            .result
            .unwrap();
        assert_eq!(bms["items"].as_array().map(Vec::len), Some(1));

        let unique = call(
            &mut backend,
            "page.createUnique",
            json!({ "title": "Zettel Żółć" }),
        )
        .result
        .unwrap();
        let unique_id = unique["id"].as_str().unwrap().to_owned();

        let extracted = call(
            &mut backend,
            "page.extract",
            json!({
                "sourcePageId": &unique_id,
                "selection": "Zettel Żółć",
                "title": "Wyciąg ąćęłńóśźż"
            }),
        )
        .result
        .unwrap();
        let extracted_id = extracted["createdPage"]["id"].as_str().unwrap().to_owned();

        assert!(
            call(
                &mut backend,
                "page.merge",
                json!({
                    "sourcePageId": &extracted_id,
                    "targetPageId": &unique_id,
                    "deleteSource": true
                }),
            )
            .result
            .is_ok()
        );

        assert!(call(&mut backend, "page.random", json!({})).result.is_ok());

        let mention_src = call(
            &mut backend,
            "page.create",
            json!({ "title": "Wzmianka źródłowa" }),
        )
        .result
        .unwrap();
        let mention_src_id = mention_src["id"].as_str().unwrap().to_owned();
        call(
            &mut backend,
            "page.write",
            json!({
                "pageId": &mention_src_id,
                "content": format!("Odniesienie do {} w tekście.", p_target.title)
            }),
        )
        .result
        .unwrap();
        assert!(
            call(
                &mut backend,
                "page.linkMention",
                json!({
                    "sourcePageId": &mention_src_id,
                    "targetPageId": &p_target.id
                }),
            )
            .result
            .is_ok()
        );

        assert!(
            call(
                &mut backend,
                "page.saveAttachment",
                json!({
                    "filename": "nagranie.txt",
                    "base64Data": "aGVsbG8=",
                    "pageId": &unique_id
                }),
            )
            .result
            .is_ok()
        );

        let tpls = call(&mut backend, "templates.list", json!({}))
            .result
            .unwrap();
        let tpl_path = tpls["templates"]
            .as_array()
            .and_then(|arr| arr.first())
            .and_then(|v| v["path"].as_str())
            .unwrap_or("templates/Meeting.md")
            .to_owned();
        assert!(
            call(
                &mut backend,
                "templates.insert",
                json!({ "templatePath": tpl_path, "title": "Notatka" }),
            )
            .result
            .is_ok()
        );

        assert!(
            call(
                &mut backend,
                "snippets.save",
                json!({ "name": "nocny-accent", "css": ".test { color: inherit; }", "enabled": true }),
            )
            .result
            .is_ok()
        );
        assert!(
            call(&mut backend, "snippets.list", json!({}))
                .result
                .is_ok()
        );
        assert!(
            call(
                &mut backend,
                "snippets.toggle",
                json!({ "name": "nocny-accent", "enabled": false }),
            )
            .result
            .is_ok()
        );
        assert!(
            call(
                &mut backend,
                "snippets.delete",
                json!({ "name": "nocny-accent" }),
            )
            .result
            .is_ok()
        );

        assert!(
            call(
                &mut backend,
                "hotkeys.set",
                json!({ "commandId": "go-bases", "keys": "Ctrl+Shift+B" }),
            )
            .result
            .is_ok()
        );
        assert!(call(&mut backend, "hotkeys.list", json!({})).result.is_ok());

        assert!(
            call(
                &mut backend,
                "workspaces.save",
                json!({ "name": "Praca", "stateJson": "{\"sidebarOpen\":true}" }),
            )
            .result
            .is_ok()
        );
        assert!(
            call(&mut backend, "workspaces.list", json!({}))
                .result
                .is_ok()
        );

        assert!(
            call(
                &mut backend,
                "graph.saveConfig",
                json!({
                    "config": {
                        "colorGroups": [{ "query": "tag:#praca", "color": "var(--brulion-accent)" }],
                        "showTags": true,
                        "showAttachments": false,
                        "showOrphans": true,
                        "showArrows": true,
                        "centerStrength": 0.4,
                        "repelStrength": 10.0,
                        "linkStrength": 0.6,
                        "linkDistance": 120.0
                    }
                }),
            )
            .result
            .is_ok()
        );

        assert!(
            call(
                &mut backend,
                "format.convert",
                json!({ "normalizeYamlProperties": true, "dryRun": true }),
            )
            .result
            .is_ok()
        );

        let cur_tabs: TabsState =
            serde_json::from_value(call(&mut backend, "tabs.state", json!({})).result.unwrap())
                .unwrap();
        assert!(
            call(
                &mut backend,
                "tabs.pin",
                json!({ "tabId": &cur_tabs.tabs[0].id, "pinned": true }),
            )
            .result
            .is_ok()
        );
        assert!(
            call(
                &mut backend,
                "tabs.pin",
                json!({ "tabId": &cur_tabs.tabs[0].id, "pinned": false }),
            )
            .result
            .is_ok()
        );

        let bks = call(&mut backend, "backups.list", json!({}))
            .result
            .unwrap();
        let bk_name = bks["backups"]
            .as_array()
            .and_then(|arr| arr.first())
            .and_then(|v| v["name"].as_str())
            .unwrap_or("missing.zip")
            .to_owned();
        assert!(
            call(
                &mut backend,
                "backups.restore",
                json!({ "backupName": bk_name, "dryRun": true }),
            )
            .result
            .is_ok()
        );

        // 134-151. Tasks/Habits/Flashcards-FSRS/Gym parity RPCs on real OS filesystem.
        let added_for_update: serde_json::Value = call(
            &mut backend,
            "tasks.add",
            json!({ "text": "Plan sprint #work", "due": "today" }),
        )
        .result
        .unwrap();
        let added_task_id = added_for_update["task"]["id"].as_str().unwrap().to_owned();
        assert!(
            call(
                &mut backend,
                "tasks.update",
                json!({
                    "taskId": &added_task_id,
                    "due": "tomorrow",
                    "priority": "high",
                    "clockAction": "start"
                }),
            )
            .result
            .is_ok()
        );
        assert!(
            call(
                &mut backend,
                "tasks.timeSummary",
                json!({ "range": "week", "group": "task" }),
            )
            .result
            .is_ok()
        );
        let saved_q = call(
            &mut backend,
            "tasks.saveQuery",
            json!({
                "name": "High priority work",
                "queryText": "type:tasks status:open priority:high tag:work",
                "priorities": ["high"],
                "tags": ["work"]
            }),
        )
        .result
        .unwrap();
        let saved_q_id = saved_q["queries"][0]["id"].as_str().unwrap().to_owned();
        assert!(
            call(&mut backend, "tasks.savedQueries", json!({}))
                .result
                .is_ok()
        );
        assert!(
            call(
                &mut backend,
                "tasks.deleteQuery",
                json!({ "id": saved_q_id })
            )
            .result
            .is_ok()
        );

        let created_hab = call(
            &mut backend,
            "habits.create",
            json!({
                "name": "Hydrate",
                "scheduleKind": "daily",
                "kind": "numeric",
                "targetValue": 2.0,
                "unit": "L"
            }),
        )
        .result
        .unwrap();
        let hab_id = created_hab["habit"]["id"].as_str().unwrap().to_owned();
        assert!(
            call(
                &mut backend,
                "habits.update",
                json!({ "habitId": &hab_id, "targetValue": 2.5 }),
            )
            .result
            .is_ok()
        );
        assert!(
            call(
                &mut backend,
                "habits.log",
                json!({ "habitId": &hab_id, "value": 2.5 }),
            )
            .result
            .is_ok()
        );
        assert!(
            call(&mut backend, "habits.delete", json!({ "habitId": &hab_id }))
                .result
                .is_ok()
        );

        assert!(
            call(&mut backend, "flashcards.stats", json!({}))
                .result
                .is_ok()
        );
        assert!(
            call(&mut backend, "flashcards.getSettings", json!({}))
                .result
                .is_ok()
        );
        assert!(
            call(
                &mut backend,
                "flashcards.saveSettings",
                json!({ "typeAnswer": true, "clozeBold": true }),
            )
            .result
            .is_ok()
        );
        assert!(
            call(
                &mut backend,
                "flashcards.fitFsrs",
                json!({ "fromDefaults": true })
            )
            .result
            .is_ok()
        );

        // `silownia` was toggled off at step 44 — `gym.*` MUST be refused until re-enabled.
        assert!(call(&mut backend, "gym.summary", json!({})).result.is_err());
        assert!(
            call(
                &mut backend,
                "extensions.toggle",
                json!({ "id": "silownia", "enabled": true }),
            )
            .result
            .is_ok()
        );
        assert!(call(&mut backend, "gym.summary", json!({})).result.is_ok());
        let logged_set = call(
            &mut backend,
            "gym.logSet",
            json!({ "exercise": "Back Squat", "weight": 100.0, "reps": 5, "setsCount": 3 }),
        )
        .result
        .unwrap();
        let gym_page = logged_set["summary"]["todayWorkouts"][0]["exercises"][0]["pageId"]
            .as_str()
            .unwrap()
            .to_owned();
        let gym_line = logged_set["summary"]["todayWorkouts"][0]["exercises"][0]["line"]
            .as_u64()
            .unwrap();
        assert!(
            call(
                &mut backend,
                "gym.toggleExercise",
                json!({ "pageId": gym_page, "line": gym_line }),
            )
            .result
            .is_ok()
        );
        let plan_page = call(&mut backend, "page.create", json!({ "title": "Push A" }))
            .result
            .unwrap();
        let plan_id = plan_page["id"].as_str().unwrap().to_owned();
        call(
            &mut backend,
            "page.write",
            json!({
                "pageId": &plan_id,
                "content": "tags:: workout-plan\n\n- [[Bench Press]] 3×8\n"
            }),
        )
        .result
        .unwrap();
        assert!(
            call(
                &mut backend,
                "gym.startPlan",
                json!({ "planPageId": &plan_id })
            )
            .result
            .is_ok()
        );
        assert!(
            call(
                &mut backend,
                "gym.logWeight",
                json!({ "weight": 82.5, "bodyFatPct": 17.5, "note": "morning" }),
            )
            .result
            .is_ok()
        );

        // Exercise offline documentation toggle and safe vault deletion in full contract matrix.
        let docs_open: VaultDocsResult = serde_json::from_value(
            call(&mut backend, "vault.openDocs", json!({}))
                .result
                .unwrap(),
        )
        .unwrap();
        assert!(docs_open.is_docs_vault);
        assert!(docs_open.welcome_page_id.is_some());

        let docs_back: VaultDocsResult = serde_json::from_value(
            call(&mut backend, "vault.openDocs", json!({ "toggle": true }))
                .result
                .unwrap(),
        )
        .unwrap();
        assert!(!docs_back.is_docs_vault);

        let disposable_dir = tmp.path().join("DisposableVault");
        let disposable_path = disposable_dir.to_str().unwrap().to_owned();
        call(
            &mut backend,
            "vault.create",
            json!({ "name": "Disposable", "path": &disposable_path }),
        )
        .result
        .unwrap();
        let deleted: VaultDeleteResult = serde_json::from_value(
            call(
                &mut backend,
                "vault.delete",
                json!({ "path": &disposable_path, "deleteFiles": true }),
            )
            .result
            .unwrap(),
        )
        .unwrap();
        assert!(deleted.files_deleted);
        assert!(!disposable_dir.exists());

        // 152-155. Scheduled backups config, runScheduled, restoreFromFile, delete.
        let bk_cfg: brulion_app_shell::BackupsListResult = serde_json::from_value(
            call(
                &mut backend,
                "backups.saveConfig",
                json!({
                    "enabled": true,
                    "interval": "daily",
                    "keep": 5,
                    "skipIfUnchanged": true
                }),
            )
            .result
            .unwrap(),
        )
        .unwrap();
        assert!(bk_cfg.enabled);
        let _ = call(&mut backend, "backups.runScheduled", json!({}))
            .result
            .unwrap();
        let bk_list: brulion_app_shell::BackupsListResult = serde_json::from_value(
            call(&mut backend, "backups.list", json!({}))
                .result
                .unwrap(),
        )
        .unwrap();
        if let Some(first_bk) = bk_list.backups.first() {
            let ext_zip = format!("{}/{}", bk_list.folder, first_bk.name);
            let _ = call(
                &mut backend,
                "backups.restoreFromFile",
                json!({ "filePath": ext_zip, "dryRun": true }),
            )
            .result
            .unwrap();
            let _ = call(
                &mut backend,
                "backups.delete",
                json!({ "backupName": first_bk.name }),
            )
            .result
            .unwrap();
        } else {
            let _ = call(
                &mut backend,
                "backups.restoreFromFile",
                json!({ "filePath": "/nonexistent.zip", "dryRun": true }),
            );
            let _ = call(
                &mut backend,
                "backups.delete",
                json!({ "backupName": "missing.zip" }),
            )
            .result
            .unwrap();
        }

        let qr_encoded = call(
            &mut backend,
            "qr.encode",
            json!({ "title": "Parity Key", "text": "abcd-efgh-1234" }),
        )
        .result
        .unwrap();
        assert!(!qr_encoded["parts"].as_array().unwrap().is_empty());

        let qr_recv = call(
            &mut backend,
            "qr.receive",
            json!({ "title": "QrImported", "text": "# QR Body\nHello", "target": "page" }),
        )
        .result
        .unwrap();
        assert_eq!(qr_recv["ok"], json!(true));
        let qr_page_id = qr_recv["pageId"].as_str().unwrap().to_owned();

        let csv_b64 = brulion_crypto::encode_base64(b"Title,Score\nAlpha,10\n");
        let csv_analysis = call(
            &mut backend,
            "io.analyzeCsv",
            json!({ "files": [{ "path": "demo.csv", "contentBase64": csv_b64 }] }),
        )
        .result
        .unwrap();
        assert_eq!(csv_analysis["files"].as_array().unwrap().len(), 1);

        let imp_dry = call(
            &mut backend,
            "io.importFiles",
            json!({
                "importerId": "csv",
                "files": [{ "path": "demo.csv", "contentBase64": csv_b64 }],
                "targetFolder": "CsvParity",
                "dryRun": true
            }),
        )
        .result
        .unwrap();
        assert_eq!(imp_dry["dryRun"], json!(true));

        let exp_pdf = call(
            &mut backend,
            "io.exportPage",
            json!({ "pageId": qr_page_id, "format": "pdf", "paperSize": "a4" }),
        )
        .result
        .unwrap();
        assert_eq!(exp_pdf["format"], json!("pdf"));

        // M9A persistent `.brulion/chats/` thread lifecycle & branching
        let recorded = call(
            &mut backend,
            "agents.recordTurn",
            json!({
                "title": "Persistent M9A Chat",
                "userMessage": "Summarize notes",
                "assistantMessage": "Here is a summary.",
                "thinking": "Checked active vault.",
                "workLog": "1 step"
            }),
        )
        .result
        .unwrap();
        let rec_thread_id = recorded["thread"]["id"].as_str().unwrap().to_owned();
        let first_msg_id = recorded["thread"]["messages"][0]["id"]
            .as_str()
            .unwrap()
            .to_owned();
        let chat_file = vault_dir
            .join(".brulion")
            .join("chats")
            .join(format!("{rec_thread_id}.json"));
        assert!(
            chat_file.is_file(),
            "agents.recordTurn must persist thread JSON in .brulion/chats/"
        );

        let forked = call(
            &mut backend,
            "agents.fork",
            json!({
                "threadId": rec_thread_id,
                "fromMessageId": first_msg_id,
                "title": "Forked M9A Chat"
            }),
        )
        .result
        .unwrap();
        let forked_id = forked["thread"]["id"].as_str().unwrap().to_owned();
        assert_eq!(forked["thread"]["parentThreadId"], json!(rec_thread_id));
        assert_eq!(forked["thread"]["messages"].as_array().unwrap().len(), 1);

        let renamed = call(
            &mut backend,
            "agents.rename",
            json!({ "threadId": forked_id, "title": "Renamed M9A Fork" }),
        )
        .result
        .unwrap();
        assert_eq!(renamed["thread"]["title"], json!("Renamed M9A Fork"));

        let deleted = call(
            &mut backend,
            "agents.delete",
            json!({ "threadId": forked_id }),
        )
        .result
        .unwrap();
        assert_eq!(deleted["deleted"], json!(true));

        // The walkthrough above gives each method it calls real data. The methods of the table
        // it does not call still go through this backend once: the dispatcher must know every
        // one of them (their payloads are `brulion-app-shell`'s `tests/rpc_contract.rs`'s to
        // check).
        let walked = called.len();
        let rest: Vec<&'static str> = RPC_METHODS
            .iter()
            .copied()
            .filter(|method| !called.contains(method))
            .collect();
        for method in rest {
            called.insert(method);
            if let Err(error) = backend.dispatch_with_effects(method, json!({})).result {
                assert_ne!(error.code, "unknown_method", "{method}: {}", error.message);
            }
        }
        assert!(walked >= 167, "the walkthrough lost methods: {walked}");
        let expected: HashSet<&'static str> = RPC_METHODS.iter().copied().collect();
        assert_eq!(
            called, expected,
            "every RPC method goes through the backend"
        );
    }

    #[test]
    fn vault_delete_and_open_docs_persist_cleanly_across_restarts() {
        let tmp = tempfile::tempdir().unwrap();
        let vault_a = tmp.path().join("VaultA");
        let vault_b = tmp.path().join("VaultB");
        let docs_root = tmp.path().join("AppData");
        let state_file = tmp.path().join("config").join("shell-state.json");
        let path_a = vault_a.to_str().unwrap().to_owned();
        let path_b = vault_b.to_str().unwrap().to_owned();

        {
            let mut backend =
                AppBackend::with_paths(Some(state_file.clone()), None, Some(docs_root.clone()));
            backend
                .dispatch(
                    "vault.create",
                    json!({ "name": "Notatnik A", "path": &path_a }),
                )
                .unwrap();
            backend
                .dispatch(
                    "vault.create",
                    json!({ "name": "Notatnik B", "path": &path_b }),
                )
                .unwrap();

            // Open documentation notebook -> must NOT appear in recentVaults or replace lastVault.
            let docs: VaultDocsResult = serde_json::from_value(
                backend
                    .dispatch("vault.openDocs", json!({ "language": "pl" }))
                    .unwrap(),
            )
            .unwrap();
            assert!(docs.is_docs_vault);
            assert_eq!(docs.welcome_page_id.as_deref(), Some("Spis treści.md"));
            assert_eq!(docs.status.recent_vaults.len(), 2);
            assert!(
                docs_root
                    .join("Dokumentacja Brulionu/Spis treści.md")
                    .is_file()
            );
        }

        // Restart while last open view was Documentation -> must reopen user's VaultB, NOT Docs.
        {
            let mut restarted =
                AppBackend::with_paths(Some(state_file.clone()), None, Some(docs_root.clone()));
            assert_eq!(
                restarted.active_vault_path(),
                Some(normalize_root_str(&path_b).as_str())
            );

            // Delete active VaultB from disk -> auto-switches to VaultA and persists removal.
            let del: VaultDeleteResult = serde_json::from_value(
                restarted
                    .dispatch(
                        "vault.delete",
                        json!({ "path": &path_b, "deleteFiles": true }),
                    )
                    .unwrap(),
            )
            .unwrap();
            assert!(del.files_deleted);
            assert!(!vault_b.exists());
            assert_eq!(del.status.path, normalize_root_str(&path_a));
            assert_eq!(del.status.recent_vaults.len(), 1);
            assert_eq!(del.status.recent_vaults[0].name, "Notatnik A");
        }

        // Restart again -> VaultA opens with only VaultA in recentVaults.
        let mut final_backend = AppBackend::with_paths(Some(state_file), None, Some(docs_root));
        let status: VaultStatus =
            serde_json::from_value(final_backend.dispatch("vault.status", json!({})).unwrap())
                .unwrap();
        assert!(status.open);
        assert_eq!(status.path, normalize_root_str(&path_a));
        assert_eq!(status.recent_vaults.len(), 1);
    }

    #[test]
    fn persists_recent_vaults_and_reopens_last_vault_across_restarts() {
        let tmp = tempfile::tempdir().unwrap();
        let vault_a = tmp.path().join("VaultA");
        let vault_b = tmp.path().join("VaultB");
        let state_file = tmp.path().join("config").join("shell-state.json");

        // Session 1: create VaultA, then switch to VaultB.
        let path_a = vault_a.to_str().unwrap().to_owned();
        let path_b = vault_b.to_str().unwrap().to_owned();
        {
            let mut backend = AppBackend::with_state_path(Some(state_file.clone()));
            let out_a = backend.dispatch_with_effects(
                "vault.create",
                json!({ "name": "VaultA", "path": &path_a }),
            );
            assert!(out_a.result.is_ok());
            assert!(out_a.watcher.stop.is_none());
            assert!(out_a.watcher.start.is_some());

            let out_b = backend.dispatch_with_effects(
                "vault.create",
                json!({ "name": "VaultB", "path": &path_b }),
            );
            assert!(out_b.result.is_ok());
            assert_eq!(
                out_b.watcher.stop.as_deref(),
                Some(normalize_root_str(&path_a).as_str())
            );
            assert_eq!(
                out_b.watcher.start.as_deref(),
                Some(normalize_root_str(&path_b).as_str())
            );
        }
        assert!(state_file.is_file());

        // Session 2: cold restart auto-opens VaultB and keeps BOTH VaultB and VaultA in recentVaults.
        {
            let mut restarted = AppBackend::with_state_path(Some(state_file.clone()));
            assert_eq!(
                restarted.active_vault_path(),
                Some(normalize_root_str(&path_b).as_str())
            );
            let boot: BootstrapResult =
                serde_json::from_value(restarted.dispatch("app.bootstrap", json!({})).unwrap())
                    .unwrap();
            assert_eq!(boot.vault_path, normalize_root_str(&path_b));
            assert_eq!(boot.recent_vaults.len(), 2);
            assert_eq!(boot.recent_vaults[0].path, normalize_root_str(&path_b));
            assert_eq!(boot.recent_vaults[1].path, normalize_root_str(&path_a));

            // Explicitly closing clears lastVault while preserving recentVaults.
            let close_out = restarted.dispatch_with_effects("vault.close", json!({}));
            assert!(close_out.result.is_ok());
            assert_eq!(
                close_out.watcher.stop.as_deref(),
                Some(normalize_root_str(&path_b).as_str())
            );
        }

        // Session 3: stays closed on startup, still offers both recent vaults.
        let mut after_close = AppBackend::with_state_path(Some(state_file));
        assert!(after_close.active_vault_path().is_none());
        let status: VaultStatus =
            serde_json::from_value(after_close.dispatch("vault.status", json!({})).unwrap())
                .unwrap();
        assert!(!status.open);
        assert_eq!(status.recent_vaults.len(), 2);
    }

    /// The events of a start are dropped before the interface listens, so what became of the PIN is
    /// asked for (`lock.status`), in the language of the saved settings.
    #[test]
    fn a_pin_that_cannot_be_read_at_the_start_is_told_when_asked() {
        let tmp = tempfile::tempdir().unwrap();
        let vault = tmp.path().join("Notes");
        let state_file = tmp.path().join("config").join("shell-state.json");
        let start = || AppBackend::with_state_path(Some(state_file.clone()));
        let applock = {
            let mut backend = start();
            for (method, params) in [
                (
                    "vault.create",
                    json!({ "name": "Notes", "path": vault.to_str().unwrap() }),
                ),
                ("settings.set", json!({ "patch": { "language": "de" } })),
                ("lock.configure", json!({ "newPassphrase": "4829" })),
            ] {
                backend.dispatch(method, params).unwrap();
            }
            Path::new(backend.device_state_dir().unwrap()).join("applock.json")
        };
        let status = |backend: &mut AppBackend| -> LockStatus {
            serde_json::from_value(backend.dispatch("lock.status", json!({})).unwrap()).unwrap()
        };
        let whole = status(&mut start());
        assert!(whole.locked && whole.file_problem.is_none(), "{whole:?}");

        let bytes = std::fs::read(&applock).unwrap();
        std::fs::write(&applock, &bytes[..bytes.len() / 2]).unwrap();
        let cut = status(&mut start());
        assert!(!cut.locked && !cut.pin_configured, "{cut:?}");
        let told = cut.file_problem.expect("the interface is told");
        assert!(told.contains("ohne PIN"), "{told}");
    }

    #[test]
    fn page_created_by_a_followed_link_is_an_own_write_not_an_external_change() {
        let tmp = tempfile::tempdir().unwrap();
        let vault_dir = tmp.path().join("LinkVault");
        let vault_path = vault_dir.to_str().unwrap().to_owned();

        let mut backend = AppBackend::new();
        backend
            .dispatch(
                "vault.create",
                json!({ "name": "LinkVault", "path": &vault_path }),
            )
            .unwrap();
        let _ = backend.drain_events();

        let followed = backend
            .dispatch(
                "page.followLink",
                json!({ "target": "Projekty/Żółw ąćęłńóśźż" }),
            )
            .unwrap();
        assert_eq!(followed["pageId"], "Projekty/Żółw ąćęłńóśźż.md");
        assert_eq!(followed["created"], true);
        assert!(vault_dir.join("Projekty/Żółw ąćęłńóśźż.md").is_file());
        let _ = backend.drain_events();

        // The watcher's echo of the new file and its new folder is ours: no second refresh.
        backend.on_watcher_events(
            &vault_path,
            &[
                FsEventDto::new(FsEventType::Create, "Projekty"),
                FsEventDto::new(FsEventType::Create, "Projekty/Żółw ąćęłńóśźż.md"),
            ],
            false,
        );
        assert!(backend.drain_events().is_empty());

        // Following it again opens the same page and writes nothing.
        let again = backend
            .dispatch(
                "page.followLink",
                json!({ "target": "projekty/żółw ĄĆĘŁŃÓŚŹŻ" }),
            )
            .unwrap();
        assert_eq!(again["pageId"], "Projekty/Żółw ąćęłńóśźż.md");
        assert_eq!(again["created"], false);
        assert!(backend.drain_events().is_empty());
    }

    #[test]
    fn external_fs_change_refreshes_vault_while_own_write_echo_preserves_undo() {
        let tmp = tempfile::tempdir().unwrap();
        let vault_dir = tmp.path().join("WatchVault");
        let vault_path = vault_dir.to_str().unwrap().to_owned();

        let mut backend = AppBackend::new();
        backend
            .dispatch(
                "vault.create",
                json!({ "name": "WatchVault", "path": &vault_path }),
            )
            .unwrap();
        let page: PageDetail = serde_json::from_value(
            backend
                .dispatch("page.create", json!({ "title": "Notatka" }))
                .unwrap(),
        )
        .unwrap();
        let _ = backend.drain_events();

        // Edit via editor.command so the session holds a live undo delta.
        let edited: EditorStateResult = serde_json::from_value(
            backend
                .dispatch(
                    "editor.command",
                    json!({
                        "pageId": &page.id,
                        "command": { "type": "appendBlock", "text": "Wiersz lokalny" }
                    }),
                )
                .unwrap(),
        )
        .unwrap();
        assert!(edited.source.contains("Wiersz lokalny"));
        let _ = backend.drain_events();

        // Watcher echo of our own atomic save must NOT clear undo history or emit duplicate events.
        backend.on_watcher_events(
            &vault_path,
            &[FsEventDto::new(FsEventType::Create, page.id.as_str())],
            false,
        );
        assert!(backend.drain_events().is_empty());

        let undone: EditorStateResult = serde_json::from_value(
            backend
                .dispatch(
                    "editor.command",
                    json!({ "pageId": &page.id, "command": { "type": "undo" } }),
                )
                .unwrap(),
        )
        .unwrap();
        assert!(!undone.source.contains("Wiersz lokalny"));
        let _ = backend.drain_events();

        // A genuine external file written on disk triggers a live vault refresh + VaultChanged event.
        fs::write(
            vault_dir.join("Zewnetrzna.md"),
            "- Wpis dodany przez Syncthing #sync\n",
        )
        .unwrap();
        backend.on_watcher_events(
            &vault_path,
            &[FsEventDto::new(FsEventType::Create, "Zewnetrzna.md")],
            false,
        );
        let events = backend.drain_events();
        assert!(events.iter().any(|e| matches!(
            e,
            ShellEvent::VaultChanged {
                reason: VaultChangeReason::Pages,
                ..
            }
        )));

        let ext_read: PageDetail = serde_json::from_value(
            backend
                .dispatch("page.read", json!({ "pageId": "Zewnetrzna.md" }))
                .unwrap(),
        )
        .unwrap();
        assert!(ext_read.content.contains("Syncthing"));

        // Direct on_external_change also refreshes unconditionally.
        fs::write(vault_dir.join("Druga.md"), "- Drugi wpis\n").unwrap();
        backend.on_external_change(&vault_path, Origin::Other);
        assert!(backend.drain_events().iter().any(|e| matches!(
            e,
            ShellEvent::VaultChanged {
                reason: VaultChangeReason::Pages,
                ..
            }
        )));
        let second_read: PageDetail = serde_json::from_value(
            backend
                .dispatch("page.read", json!({ "pageId": "Druga.md" }))
                .unwrap(),
        )
        .unwrap();
        assert!(second_read.content.contains("Drugi wpis"));
    }

    #[test]
    fn structured_errors_and_failed_vault_open_preserve_watcher_state() {
        let tmp = tempfile::tempdir().unwrap();
        let vault_dir = tmp.path().join("GoodVault");
        let vault_path = vault_dir.to_str().unwrap().to_owned();
        let missing_path = tmp.path().join("MissingVault").to_str().unwrap().to_owned();

        let mut backend = AppBackend::new();
        assert_eq!(
            backend.dispatch("tree.list", json!({})).unwrap_err().code,
            "vault_not_open"
        );
        assert_eq!(
            backend
                .dispatch("no.such.method", json!({}))
                .unwrap_err()
                .code,
            "unknown_method"
        );
        assert_eq!(
            backend
                .dispatch("vault.open", json!({ "path": &missing_path }))
                .unwrap_err()
                .code,
            "vault_not_found"
        );

        backend
            .dispatch(
                "vault.create",
                json!({ "name": "GoodVault", "path": &vault_path }),
            )
            .unwrap();
        let active_before = backend.active_vault_path().unwrap().to_owned();

        // A failed vault.open must not disturb the currently open vault or stop its watcher.
        let failed = backend.dispatch_with_effects("vault.open", json!({ "path": &missing_path }));
        assert_eq!(failed.result.unwrap_err().code, "vault_not_found");
        assert_eq!(failed.watcher, WatcherTransition::default());
        assert_eq!(backend.active_vault_path(), Some(active_before.as_str()));
    }

    #[test]
    fn fresh_startup_auto_creates_default_vault_and_all_22_bootstrap_rpcs_succeed() {
        let tmp = tempfile::tempdir().unwrap();
        let state_path = tmp.path().join("config").join("shell-state.json");
        let default_vault = tmp.path().join("Brulion");
        let expected_path = normalize_root_str(default_vault.to_str().unwrap());

        assert!(!state_path.exists());
        assert!(!default_vault.exists());

        let mut backend = AppBackend::with_state_path_and_default_vault(
            Some(state_path.clone()),
            Some(default_vault.clone()),
        );

        assert_eq!(backend.active_vault_path(), Some(expected_path.as_str()));
        assert!(default_vault.join(".brulion/config.json").is_file());
        assert!(state_path.is_file());
        assert!(backend.drain_events().is_empty());

        let persisted = load_vault_state(&state_path);
        assert_eq!(
            persisted.last_vault.as_deref(),
            Some(expected_path.as_str())
        );
        assert_eq!(persisted.recent_vaults.len(), 1);
        assert_eq!(persisted.recent_vaults[0].path, expected_path);

        let boot: BootstrapResult =
            serde_json::from_value(backend.dispatch("app.bootstrap", json!({})).unwrap()).unwrap();
        assert_eq!(boot.vault_path, expected_path);
        assert_eq!(boot.vault_name, "Brulion");

        let bootstrap_rpcs: [(&str, Value); 22] = [
            ("tree.list", json!({})),
            ("journal.list", json!({})),
            ("tasks.list", json!({ "filter": "all" })),
            ("tabs.state", json!({})),
            ("sync.status", json!({})),
            ("agents.list", json!({})),
            ("tags.list", json!({})),
            ("graph.data", json!({})),
            (
                "calendar.range",
                json!({ "start": "2026-12-01", "end": "2026-12-31", "view": "month" }),
            ),
            ("commands.list", json!({})),
            ("settings.get", json!({})),
            ("extensions.list", json!({})),
            ("projects.list", json!({})),
            ("backups.list", json!({})),
            ("io.formats", json!({})),
            ("flashcards.due", json!({})),
            ("habits.summary", json!({})),
            ("canvas.read", json!({ "canvasId": "canvas-main" })),
            ("conflicts.list", json!({})),
            ("attachments.list", json!({ "kind": "all" })),
            ("lock.status", json!({})),
            ("notifications.list", json!({})),
        ];

        for (method, params) in bootstrap_rpcs {
            let res = backend.dispatch(method, params);
            assert!(
                res.is_ok(),
                "{method} failed on fresh default vault: {res:?}"
            );
        }
    }

    #[test]
    fn missing_last_vault_falls_back_to_default_vault() {
        let tmp = tempfile::tempdir().unwrap();
        let state_path = tmp.path().join("config").join("shell-state.json");
        let missing_vault = tmp.path().join("DeletedVault");
        let default_vault = tmp.path().join("Brulion");
        let missing_path = normalize_root_str(missing_vault.to_str().unwrap());
        let default_path = normalize_root_str(default_vault.to_str().unwrap());

        save_vault_state(
            &state_path,
            &PersistedVaultState {
                last_vault: Some(missing_path.clone()),
                recent_vaults: vec![RecentVault {
                    name: "DeletedVault".into(),
                    path: missing_path,
                    last_opened: "2026-12-01".into(),
                    sync_label: None,
                    available: None,
                }],
                settings: None,
                close_to_tray: None,
                sync: None,
                ai: None,
                legacy_qt_imported: false,
                spell: None,
                extension_enabled: std::collections::BTreeMap::new(),
                plugin_profile: None,
            },
        )
        .unwrap();

        let mut backend = AppBackend::with_state_path_and_default_vault(
            Some(state_path.clone()),
            Some(default_vault.clone()),
        );

        assert_eq!(backend.active_vault_path(), Some(default_path.as_str()));
        assert!(default_vault.join(".brulion/config.json").is_file());
        let boot: BootstrapResult =
            serde_json::from_value(backend.dispatch("app.bootstrap", json!({})).unwrap()).unwrap();
        assert_eq!(boot.vault_path, default_path);
        assert!(backend.dispatch("tree.list", json!({})).is_ok());

        let reloaded = load_vault_state(&state_path);
        assert_eq!(reloaded.last_vault.as_deref(), Some(default_path.as_str()));
        assert_eq!(reloaded.recent_vaults[0].path, default_path);
    }

    #[test]
    fn existing_default_vault_is_reopened_without_clobbering_notes() {
        let tmp = tempfile::tempdir().unwrap();
        let state_path = tmp.path().join("config").join("shell-state.json");
        let default_vault = tmp.path().join("Brulion");
        fs::create_dir_all(&default_vault).unwrap();
        fs::write(
            default_vault.join("Hello.md"),
            "- Witaj z istniejącego brulionu #test\n",
        )
        .unwrap();
        let expected_path = normalize_root_str(default_vault.to_str().unwrap());

        let mut backend = AppBackend::with_state_path_and_default_vault(
            Some(state_path.clone()),
            Some(default_vault.clone()),
        );

        assert_eq!(backend.active_vault_path(), Some(expected_path.as_str()));
        assert!(state_path.is_file());

        let page: PageDetail = serde_json::from_value(
            backend
                .dispatch("page.read", json!({ "pageId": "Hello.md" }))
                .unwrap(),
        )
        .unwrap();
        assert_eq!(page.id, "Hello.md");
        assert!(page.content.contains("Witaj z istniejącego brulionu"));

        // Existing non-empty default vault must NOT receive a welcome starter journal.
        let status: VaultStatus =
            serde_json::from_value(backend.dispatch("vault.status", json!({})).unwrap()).unwrap();
        assert_eq!(status.page_count, 1);
        let journal: JournalListResult =
            serde_json::from_value(backend.dispatch("journal.list", json!({})).unwrap()).unwrap();
        assert_eq!(journal.total_days_with_notes, 0);
        assert!(journal.days[0].blocks.is_empty());
    }

    #[test]
    fn persists_settings_and_theme_appearance_across_restarts() {
        let tmp = tempfile::tempdir().unwrap();
        let state_path = tmp.path().join("config").join("shell-state.json");
        let default_vault = tmp.path().join("Brulion");

        let expected_settings = {
            let mut backend = AppBackend::with_state_path_and_default_vault(
                Some(state_path.clone()),
                Some(default_vault.clone()),
            );

            let after_set: AppSettingsSnapshot = serde_json::from_value(
                backend
                    .dispatch(
                        "settings.set",
                        json!({
                            "patch": {
                                "language": "en",
                                "dark": false,
                                "newLook": false,
                                "accent": "violet",
                                "outlineStyle": "lines",
                                "reduceMotion": true,
                                "defaultNoteMode": "document"
                            }
                        }),
                    )
                    .unwrap(),
            )
            .unwrap();
            assert_eq!(after_set.language, UiLanguage::En);
            assert!(!after_set.dark);
            assert!(!after_set.new_look);
            assert_eq!(after_set.accent, AccentName::Violet);
            assert_eq!(after_set.outline_style, OutlineStyle::Lines);
            assert!(after_set.reduce_motion);
            assert_eq!(after_set.default_note_mode, NoteMode::Document);

            let persisted_after_set = load_vault_state(&state_path);
            assert_eq!(persisted_after_set.settings.as_ref(), Some(&after_set));

            let theme_res: ThemeResponse = serde_json::from_value(
                backend
                    .dispatch(
                        "theme.setAppearance",
                        json!({
                            "dark": true,
                            "newLook": true,
                            "accent": "teal",
                            "outlineStyle": "dots",
                            "reduceMotion": false
                        }),
                    )
                    .unwrap(),
            )
            .unwrap();
            assert!(theme_res.dark);
            assert!(theme_res.new_look);
            assert_eq!(theme_res.accent, AccentName::Teal);
            assert_eq!(theme_res.outline_style, OutlineStyle::Dots);
            assert!(!theme_res.reduce_motion);

            let final_settings: AppSettingsSnapshot =
                serde_json::from_value(backend.dispatch("settings.get", json!({})).unwrap())
                    .unwrap();
            assert_eq!(final_settings.language, UiLanguage::En);
            assert_eq!(final_settings.default_note_mode, NoteMode::Document);
            assert!(final_settings.dark);
            assert!(final_settings.new_look);
            assert_eq!(final_settings.accent, AccentName::Teal);
            assert_eq!(final_settings.outline_style, OutlineStyle::Dots);
            assert!(!final_settings.reduce_motion);

            let persisted_after_theme = load_vault_state(&state_path);
            assert_eq!(
                persisted_after_theme.settings.as_ref(),
                Some(&final_settings)
            );
            final_settings
        };

        let mut restarted =
            AppBackend::with_state_path_and_default_vault(Some(state_path), Some(default_vault));
        assert!(restarted.drain_events().is_empty());

        let restored: AppSettingsSnapshot =
            serde_json::from_value(restarted.dispatch("settings.get", json!({})).unwrap()).unwrap();
        assert_eq!(restored, expected_settings);

        let boot: BootstrapResult =
            serde_json::from_value(restarted.dispatch("app.bootstrap", json!({})).unwrap())
                .unwrap();
        assert_eq!(boot.language, UiLanguage::En);
        assert!(boot.dark);
        assert!(boot.new_look);
        assert_eq!(boot.accent, AccentName::Teal);
        assert_eq!(boot.outline_style, OutlineStyle::Dots);
        assert!(!boot.reduce_motion);

        let tabs: TabsState =
            serde_json::from_value(restarted.dispatch("tabs.state", json!({})).unwrap()).unwrap();
        assert_eq!(tabs.tabs[0].title, "Journal");
    }

    #[test]
    fn persists_close_to_tray_preference_across_restarts() {
        let tmp = tempfile::tempdir().unwrap();
        let state_path = tmp.path().join("config").join("shell-state.json");
        let default_vault = tmp.path().join("Brulion");

        {
            let mut backend = AppBackend::with_state_path_and_default_vault(
                Some(state_path.clone()),
                Some(default_vault.clone()),
            );
            assert!(backend.close_to_tray());

            backend.set_close_to_tray_persisted(false);
            assert!(!backend.close_to_tray());

            let persisted = load_vault_state(&state_path);
            assert_eq!(persisted.close_to_tray, Some(false));
        }

        {
            let mut restarted = AppBackend::with_state_path_and_default_vault(
                Some(state_path.clone()),
                Some(default_vault.clone()),
            );
            assert!(!restarted.close_to_tray());

            restarted.set_close_to_tray_persisted(true);
            assert!(restarted.close_to_tray());
        }

        let reenabled =
            AppBackend::with_state_path_and_default_vault(Some(state_path), Some(default_vault));
        assert!(reenabled.close_to_tray());
    }

    #[test]
    fn fresh_default_vault_seeds_welcome_journal_and_respects_language() {
        let tmp = tempfile::tempdir().unwrap();
        let state_path = tmp.path().join("config").join("shell-state.json");
        let default_vault = tmp.path().join("Brulion");

        let mut backend = AppBackend::with_state_path_and_default_vault(
            Some(state_path),
            Some(default_vault.clone()),
        );
        assert!(backend.drain_events().is_empty());

        let status: VaultStatus =
            serde_json::from_value(backend.dispatch("vault.status", json!({})).unwrap()).unwrap();
        assert!(status.open);
        assert!(status.page_count >= 1);

        let journal: JournalListResult =
            serde_json::from_value(backend.dispatch("journal.list", json!({})).unwrap()).unwrap();
        assert_eq!(journal.total_days_with_notes, 1);
        assert!(!journal.days.is_empty());
        let today = &journal.days[0];
        assert!(today.is_today);
        assert!(today.blocks.len() >= 3);
        assert!(default_vault.join(&today.page_id).is_file());

        let page: PageDetail = serde_json::from_value(
            backend
                .dispatch("page.read", json!({ "pageId": &today.page_id }))
                .unwrap(),
        )
        .unwrap();
        assert!(page.content.contains("Witaj w Brulionie"));
        assert!(page.content.contains("[[Wikilinki]]"));
        assert!(page.content.contains("#start"));

        let tree: TreeListResult =
            serde_json::from_value(backend.dispatch("tree.list", json!({})).unwrap()).unwrap();
        assert_eq!(tree.total_pages, 1);
        assert_eq!(tree.open_tasks, 1);

        let tasks: TasksListResult = serde_json::from_value(
            backend
                .dispatch("tasks.list", json!({ "filter": "all" }))
                .unwrap(),
        )
        .unwrap();
        assert_eq!(tasks.counts.open, 1);
        assert_eq!(tasks.counts.done, 0);
        assert!(
            tasks
                .sections
                .iter()
                .flat_map(|s| &s.items)
                .any(|item| item.page_id == today.page_id && !item.done)
        );

        // Localized English starter note when English was persisted before first vault creation.
        let en_state = tmp.path().join("config-en").join("shell-state.json");
        let en_vault = tmp.path().join("BrulionEn");
        save_vault_state(
            &en_state,
            &PersistedVaultState {
                last_vault: None,
                recent_vaults: Vec::new(),
                settings: Some(AppSettingsSnapshot {
                    language: UiLanguage::En,
                    ..AppSettingsSnapshot::default()
                }),
                close_to_tray: None,
                sync: None,
                ai: None,
                legacy_qt_imported: false,
                spell: None,
                extension_enabled: std::collections::BTreeMap::new(),
                plugin_profile: None,
            },
        )
        .unwrap();
        let mut en_backend =
            AppBackend::with_state_path_and_default_vault(Some(en_state), Some(en_vault));
        let en_journal: JournalListResult =
            serde_json::from_value(en_backend.dispatch("journal.list", json!({})).unwrap())
                .unwrap();
        assert_eq!(en_journal.total_days_with_notes, 1);
        let en_page: PageDetail = serde_json::from_value(
            en_backend
                .dispatch(
                    "page.read",
                    json!({ "pageId": &en_journal.days[0].page_id }),
                )
                .unwrap(),
        )
        .unwrap();
        assert!(en_page.content.contains("Welcome to Brulion"));
        assert!(en_page.content.contains("[[Wikilinks]]"));
        assert!(welcome_starter_content(UiLanguage::De).contains("Willkommen bei Brulion"));
    }

    #[test]
    fn a_locked_start_keeps_the_saved_settings() {
        let tmp = tempfile::tempdir().unwrap();
        let state_path = tmp.path().join("config").join("shell-state.json");
        let vault = tmp.path().join("Żółty notatnik");
        let open = || {
            AppBackend::with_state_path_and_default_vault(
                Some(state_path.clone()),
                Some(vault.clone()),
            )
        };
        let settings = |backend: &mut AppBackend| -> AppSettingsSnapshot {
            serde_json::from_value(backend.dispatch("settings.get", json!({})).unwrap()).unwrap()
        };
        {
            let mut backend = open();
            backend
                .dispatch(
                    "settings.set",
                    json!({ "patch": { "language": "de", "editorFontSize": 21, "reduceMotion": true } }),
                )
                .unwrap();
            backend
                .dispatch("lock.configure", json!({ "newPassphrase": "4829" }))
                .unwrap();
        }

        // The lock screen speaks the person's language in their look …
        let mut backend = open();
        let lock: LockStatus =
            serde_json::from_value(backend.dispatch("lock.status", json!({})).unwrap()).unwrap();
        assert!(lock.locked, "{lock:?}");
        let boot: BootstrapResult =
            serde_json::from_value(backend.dispatch("app.bootstrap", json!({})).unwrap()).unwrap();
        assert_eq!(boot.language, UiLanguage::De);
        assert!(boot.reduce_motion);
        assert_eq!(settings(&mut backend).editor_font_size, 21);
        // … and gives nothing else away, nor lets a setting be changed.
        for (method, params) in [
            ("tree.list", json!({})),
            ("settings.set", json!({ "patch": { "language": "en" } })),
        ] {
            let refused = backend.dispatch(method, params).unwrap_err();
            assert_eq!(refused.code, "locked", "{method}: {refused:?}");
        }

        // One setting changed after the unlock is saved beside the others, not over them.
        backend
            .dispatch("lock.unlock", json!({ "passphrase": "4829" }))
            .unwrap();
        backend
            .dispatch("settings.set", json!({ "patch": { "vimMode": true } }))
            .unwrap();
        drop(backend);
        let saved = load_vault_state(&state_path).settings.unwrap();
        assert_eq!(saved.language, UiLanguage::De);
        assert_eq!(saved.editor_font_size, 21);
        assert!(saved.reduce_motion && saved.vim_mode, "{saved:?}");
    }

    /// Today's journal of a fresh notebook, read through the backend.
    fn today_journal_text(backend: &mut AppBackend) -> (String, String) {
        let journal: JournalListResult = serde_json::from_value(
            backend
                .dispatch("journal.list", json!({ "limit": 1 }))
                .unwrap(),
        )
        .unwrap();
        let today = journal.days.iter().find(|d| d.is_today).unwrap();
        let page: PageDetail = serde_json::from_value(
            backend
                .dispatch("page.read", json!({ "pageId": &today.page_id }))
                .unwrap(),
        )
        .unwrap();
        (today.page_id.clone(), page.content)
    }

    #[test]
    fn first_run_language_choice_rewrites_the_untouched_welcome_journal() {
        let tmp = tempfile::tempdir().unwrap();
        let state_path = tmp.path().join("config").join("shell-state.json");
        let default_vault = tmp.path().join("Brulion");
        let mut backend = AppBackend::with_state_path_and_default_vault(
            Some(state_path.clone()),
            Some(default_vault.clone()),
        );
        let _ = backend.drain_events();
        // The notebook is made (and today's journal seeded) before the setup asks for a
        // language, so the seed is in the default one.
        let (page_id, seeded) = today_journal_text(&mut backend);
        assert_eq!(seeded, welcome_starter_content(UiLanguage::Pl));

        // Picking English in the setup leaves today's journal in English, and says so.
        let outcome =
            backend.dispatch_with_effects("settings.set", json!({ "patch": { "language": "en" } }));
        assert!(outcome.result.is_ok());
        assert!(
            outcome
                .events
                .iter()
                .any(|e| matches!(e, ShellEvent::VaultChanged { .. })),
            "{:?}",
            outcome.events
        );
        let (_, english) = today_journal_text(&mut backend);
        assert_eq!(english, welcome_starter_content(UiLanguage::En));
        assert!(!english.contains("Witaj"));
        let on_disk = fs::read_to_string(default_vault.join(&page_id)).unwrap();
        assert_eq!(on_disk, welcome_starter_content(UiLanguage::En));

        // German, then Polish again: each choice is followed while the note is untouched.
        backend
            .dispatch("settings.set", json!({ "patch": { "language": "de" } }))
            .unwrap();
        assert_eq!(
            today_journal_text(&mut backend).1,
            welcome_starter_content(UiLanguage::De)
        );
        backend
            .dispatch("settings.set", json!({ "patch": { "language": "pl" } }))
            .unwrap();
        assert_eq!(
            today_journal_text(&mut backend).1,
            welcome_starter_content(UiLanguage::Pl)
        );

        // Settings without a language, or the same language again, write nothing.
        backend
            .dispatch("settings.set", json!({ "patch": { "dark": true } }))
            .unwrap();
        backend
            .dispatch("settings.set", json!({ "patch": { "language": "pl" } }))
            .unwrap();
        assert_eq!(
            today_journal_text(&mut backend).1,
            welcome_starter_content(UiLanguage::Pl)
        );

        // Once the user wrote into the note it is theirs: another language leaves it be.
        let edited = format!(
            "{}- Zażółć gęślą jaźń\n",
            welcome_starter_content(UiLanguage::Pl)
        );
        backend
            .dispatch(
                "page.write",
                json!({ "pageId": &page_id, "content": &edited }),
            )
            .unwrap();
        backend
            .dispatch("settings.set", json!({ "patch": { "language": "en" } }))
            .unwrap();
        assert_eq!(today_journal_text(&mut backend).1, edited);
        assert_eq!(
            fs::read_to_string(default_vault.join(&page_id)).unwrap(),
            edited
        );

        // A restart with the chosen language seeds nothing again.
        drop(backend);
        let mut again =
            AppBackend::with_state_path_and_default_vault(Some(state_path), Some(default_vault));
        assert_eq!(today_journal_text(&mut again).1, edited);
    }

    #[test]
    fn tilde_expansion_resolves_home_or_default_vault_parent() {
        let expanded_home = expand_tilde_path_with_home(
            "~/Brulion/projekty",
            Some(PathBuf::from("/home/jan")),
            None,
        )
        .unwrap();
        assert_eq!(
            normalize_root_str(&expanded_home),
            "/home/jan/Brulion/projekty"
        );

        let expanded_bare =
            expand_tilde_path_with_home("~", Some(PathBuf::from("/home/jan")), None).unwrap();
        assert_eq!(normalize_root_str(&expanded_bare), "/home/jan");

        let expanded_double_slash =
            expand_tilde_path_with_home("~//Brulion/sub", Some(PathBuf::from("/home/jan")), None)
                .unwrap();
        assert_eq!(
            normalize_root_str(&expanded_double_slash),
            "/home/jan/Brulion/sub"
        );

        let android_default = Path::new("/data/user/0/io.github.januszbit.brulion/files/vault");
        let expanded_fallback =
            expand_tilde_path_with_home("~/Brulion/notes", None, Some(android_default)).unwrap();
        assert_eq!(
            normalize_root_str(&expanded_fallback),
            "/data/user/0/io.github.januszbit.brulion/files/Brulion/notes"
        );

        assert_eq!(
            expand_tilde_path_with_home("/abs/path", Some(PathBuf::from("/home/jan")), None),
            None
        );
        assert_eq!(
            expand_tilde_path_with_home("~other/path", Some(PathBuf::from("/home/jan")), None),
            None
        );
    }

    #[test]
    fn a_folder_looked_in_for_dictionaries_is_described_by_what_it_holds() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("Słowniki ąćęłńóśźż");
        assert_eq!(super::folder_contents(&dir), "missing");
        std::fs::create_dir(&dir).unwrap();
        assert_eq!(super::folder_contents(&dir), "empty");
        for name in ["pl_PL.dic", "pl_PL.aff", "README_pl_PL.txt"] {
            std::fs::write(dir.join(name), "x").unwrap();
        }
        assert_eq!(
            super::folder_contents(&dir),
            "README_pl_PL.txt, pl_PL.aff, pl_PL.dic"
        );
        for i in 0..7 {
            std::fs::write(dir.join(format!("z{i}.txt")), "x").unwrap();
        }
        assert!(
            super::folder_contents(&dir).ends_with(", … 10 in all"),
            "{}",
            super::folder_contents(&dir)
        );
    }

    #[test]
    fn the_spell_start_up_line_names_each_dictionary_or_every_folder_looked_in() {
        let app = Path::new("Programy ąćęłńóśźż");
        let dirs = vec![app.join("dictionaries"), app.join("resources")];
        let none = super::spell_dictionaries_line(Some(app), &dirs, &["empty".to_owned()], &[]);
        assert!(none.starts_with("spell: no dictionaries (app in Programy ąćęłńóśźż)"));
        assert!(
            none.ends_with(&format!(
                "looked in {} (empty), {}",
                dirs[0].display(),
                dirs[1].display()
            )),
            "{none}"
        );
        assert_eq!(
            super::spell_dictionaries_line(None, &[], &[], &[]),
            "spell: no dictionaries (no folder of the app); looked in no folders"
        );

        let pl = brulion_spell::SpellDictionary {
            language: "pl".to_owned(),
            name: "pl_PL".to_owned(),
            aff_path: dirs[0].join("pl_PL.aff"),
            dic_path: dirs[0].join("pl_PL.dic"),
        };
        let found = super::spell_dictionaries_line(Some(app), &dirs, &[], &[pl]);
        assert_eq!(
            found,
            format!(
                "spell: dictionaries pl pl_PL ({}) (app in Programy ąćęłńóśźż; 2 folders looked in)",
                dirs[0].join("pl_PL.aff").display()
            )
        );
    }

    #[test]
    fn spell_suggest_without_holding_the_backend_answers_as_the_dispatcher_does() {
        use brulion_app_shell::SpellSuggestResult;

        let tmp = tempfile::tempdir().unwrap();
        let dict_dir = tmp.path().join("słowniki");
        std::fs::create_dir_all(&dict_dir).unwrap();
        std::fs::write(
            dict_dir.join("pl_PL.aff"),
            "SET UTF-8\nTRY aąbcćdeęfghijklłmnńoóprsśtuwyzźż\n",
        )
        .unwrap();
        std::fs::write(dict_dir.join("pl_PL.dic"), "3\nbłąd\nzażółć\ngęślą\n").unwrap();
        let vault_dir = tmp.path().join("Notatnik ąćęłńóśźż");
        std::fs::create_dir_all(&vault_dir).unwrap();
        let backend = AppBackend::with_shell_config(
            Arc::new(StdFs::new()),
            Arc::new(SystemHostClock::new()),
            ShellConfig {
                platform: PlatformKind::Linux,
                language: UiLanguage::Pl,
                spell_dictionary_dirs: vec![dict_dir.to_string_lossy().into_owned()],
                ..ShellConfig::default()
            },
            Some(tmp.path().join("config").join("shell-state.json")),
        );
        let backend = std::sync::Mutex::new(backend);

        // No notebook open: refused as `spell.check` is.
        let closed = spell_suggest_without_holding(&backend, json!({ "word": "bląd" }));
        assert_eq!(closed.unwrap_err().code, RpcError::vault_not_open().code);

        backend
            .lock()
            .unwrap()
            .dispatch("vault.open", json!({ "path": vault_dir.to_str().unwrap() }))
            .unwrap();
        for (typo, right) in [("bląd", "błąd"), ("zażułć", "zażółć")] {
            let params = json!({ "word": typo, "languages": ["pl"] });
            let held: SpellSuggestResult = serde_json::from_value(
                spell_suggest_without_holding(&backend, params.clone()).unwrap(),
            )
            .unwrap();
            assert_eq!(held.word, typo);
            assert!(held.suggestions.iter().any(|s| s == right), "{held:?}");
            // The dispatcher (the remote control's way) gives the same answer, now remembered.
            let dispatched: SpellSuggestResult = serde_json::from_value(
                backend
                    .lock()
                    .unwrap()
                    .dispatch("spell.suggest", params)
                    .unwrap(),
            )
            .unwrap();
            assert_eq!(dispatched, held);
        }
        assert!(
            spell_suggest_without_holding(&backend, json!({ "word": "" }))
                .unwrap_err()
                .message
                .contains("empty")
        );
    }

    #[test]
    fn persisted_spell_config_defaults_off_without_dicts_and_respects_explicit_choice() {
        use brulion_app_shell::{SpellCheckResult, SpellConfigResult};

        let tmp = tempfile::tempdir().unwrap();
        let state_path = tmp.path().join("config").join("shell-state.json");
        let vault_dir = tmp.path().join("Vault");
        std::fs::create_dir_all(&vault_dir).unwrap();

        // Simulate an existing config from an older version (no `spell` field in shell-state.json).
        save_vault_state(
            &state_path,
            &PersistedVaultState {
                last_vault: Some(normalize_root_str(vault_dir.to_str().unwrap())),
                recent_vaults: Vec::new(),
                settings: Some(AppSettingsSnapshot {
                    language: UiLanguage::Pl,
                    ..AppSettingsSnapshot::default()
                }),
                close_to_tray: None,
                sync: None,
                ai: None,
                legacy_qt_imported: false,
                spell: None,
                extension_enabled: std::collections::BTreeMap::new(),
                plugin_profile: None,
            },
        )
        .unwrap();

        // First boot with no Hunspell dictionaries: defaults to enabled = false and marks nothing.
        {
            let mut backend = AppBackend::with_shell_config(
                Arc::new(StdFs::new()),
                Arc::new(SystemHostClock::new()),
                ShellConfig {
                    platform: PlatformKind::Linux,
                    language: UiLanguage::Pl,
                    spell_dictionary_dirs: Vec::new(),
                    ..ShellConfig::default()
                },
                Some(state_path.clone()),
            );
            let cfg: SpellConfigResult =
                serde_json::from_value(backend.dispatch("spell.getConfig", json!({})).unwrap())
                    .unwrap();
            assert!(!cfg.enabled);
            assert!(!cfg.available);

            // Explicit user choice persists to shell-state.json.
            let updated: SpellConfigResult = serde_json::from_value(
                backend
                    .dispatch(
                        "spell.setConfig",
                        json!({ "enabled": true, "languages": ["pl"] }),
                    )
                    .unwrap(),
            )
            .unwrap();
            assert!(updated.enabled);
            assert_eq!(updated.languages, vec!["pl".to_string()]);
        }

        // Second boot: explicit user choice is restored, while still producing zero marks without
        // a real dictionary.
        {
            let mut backend = AppBackend::with_shell_config(
                Arc::new(StdFs::new()),
                Arc::new(SystemHostClock::new()),
                ShellConfig {
                    platform: PlatformKind::Linux,
                    language: UiLanguage::Pl,
                    spell_dictionary_dirs: Vec::new(),
                    ..ShellConfig::default()
                },
                Some(state_path),
            );
            let cfg: SpellConfigResult =
                serde_json::from_value(backend.dispatch("spell.getConfig", json!({})).unwrap())
                    .unwrap();
            assert!(cfg.enabled);
            assert_eq!(cfg.languages, vec!["pl".to_string()]);

            let checked: SpellCheckResult = serde_json::from_value(
                backend
                    .dispatch(
                        "spell.check",
                        json!({ "text": "komputerze dzisiejszy pomocą Wydatki" }),
                    )
                    .unwrap(),
            )
            .unwrap();
            assert!(checked.marks.is_empty());
        }
    }

    #[test]
    fn run_this_version_persists_the_switch_across_backend_restart() {
        let dir = tempfile::tempdir().unwrap();
        let state_path = dir.path().join("shell-state.json");
        let vault_dir = dir.path().join("vault");
        std::fs::create_dir_all(&vault_dir).unwrap();
        std::fs::write(
            vault_dir.join("Żółw.md"),
            "---\ntags: [extension]\n---\n\n```luau\nprint('żółw')\n```\n",
        )
        .unwrap();
        let id = "page:Żółw.md";
        {
            let mut backend =
                AppBackend::with_paths(Some(state_path.clone()), Some(vault_dir.clone()), None);
            let hash = backend
                .dispatch("extensions.approvalReview", json!({ "id": id }))
                .unwrap()["hash"]
                .clone();
            let approved = backend
                .dispatch(
                    "extensions.approveVersion",
                    json!({ "id": id, "expectedHash": hash, "enable": true }),
                )
                .unwrap();
            assert_eq!(approved["outcome"], "ok", "{approved}");
        }
        let mut restarted = AppBackend::with_paths(Some(state_path), Some(vault_dir), None);
        let listed = restarted.dispatch("extensions.list", json!({})).unwrap();
        let ext = listed["extensions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["id"] == id)
            .expect("the extension is listed");
        assert_eq!(
            (&ext["enabled"], &ext["trusted"]),
            (&json!(true), &json!(true))
        );
    }

    #[test]
    fn only_switching_an_extension_on_lets_its_stopped_reactions_run_again() {
        let dir = tempfile::tempdir().unwrap();
        let vault_dir = dir.path().join("vault");
        std::fs::create_dir_all(&vault_dir).unwrap();
        let state_path = dir.path().join("shell-state.json");
        let mut backend = AppBackend::with_paths(Some(state_path), Some(vault_dir), None);
        let mut toggle = |enabled: bool| {
            let params = json!({ "id": "silownia", "enabled": enabled });
            backend.dispatch("extensions.toggle", params).unwrap();
            backend.reactions.take_switched_on()
        };
        assert!(toggle(false).is_empty());
        assert!(toggle(true).into_iter().eq(["silownia".to_owned()]));
    }

    #[test]
    fn extension_toggle_persists_across_backend_restart() {
        let dir = tempfile::tempdir().unwrap();
        let state_path = dir.path().join("shell-state.json");
        let vault_dir = dir.path().join("vault");
        std::fs::create_dir_all(&vault_dir).unwrap();

        {
            let mut backend =
                AppBackend::with_paths(Some(state_path.clone()), Some(vault_dir.clone()), None);
            let off: ExtensionsToggleResult = serde_json::from_value(
                backend
                    .dispatch(
                        "extensions.toggle",
                        json!({ "id": "silownia", "enabled": false }),
                    )
                    .unwrap(),
            )
            .unwrap();
            assert!(!off.extension.enabled);
        }

        {
            let mut restarted = AppBackend::with_paths(Some(state_path), Some(vault_dir), None);
            let listed: ExtensionsListResult =
                serde_json::from_value(restarted.dispatch("extensions.list", json!({})).unwrap())
                    .unwrap();
            let gym = listed
                .extensions
                .iter()
                .find(|e| e.id == "silownia")
                .expect("silownia present");
            assert!(
                !gym.enabled,
                "disabled extension must remain disabled after restart"
            );
        }
    }

    #[test]
    fn structural_tracking_fs_suppresses_own_write_echo_for_unlisted_mutating_rpc() {
        let dir = tempfile::tempdir().unwrap();
        let state_path = dir.path().join("shell-state.json");
        let vault_dir = dir.path().join("vault");
        std::fs::create_dir_all(&vault_dir).unwrap();

        let mut backend = AppBackend::with_paths(Some(state_path), Some(vault_dir.clone()), None);
        let root = backend.active_vault_path().unwrap().to_owned();
        let _ = backend.drain_events();

        // `habits.create` is NOT in any static match arm for `record_own_write`, yet writes
        // `.brulion/habits.json` via `TrackingFs`. Its watcher echo MUST be suppressed.
        let _ = backend
            .dispatch("habits.create", json!({ "name": "Meditation" }))
            .unwrap();
        let _ = backend.drain_events();

        let echo = vec![FsEventDto {
            kind: crate::watch::FsEventType::Modify,
            path: ".brulion/habits.json".into(),
            old_path: None,
        }];
        backend.on_watcher_events(&root, &echo, false);
        assert!(
            backend.drain_events().is_empty(),
            "own write via TrackingFs must suppress its filesystem watcher echo without a manual RPC allowlist"
        );
    }

    #[test]
    fn external_synced_dictionary_is_not_swallowed_by_own_write_brulion_prefix_echo() {
        let dir = tempfile::tempdir().unwrap();
        let state_path = dir.path().join("shell-state.json");
        let vault_dir = dir.path().join("vault");
        std::fs::create_dir_all(&vault_dir).unwrap();

        let mut backend = AppBackend::with_paths(Some(state_path), Some(vault_dir.clone()), None);
        let root = backend.active_vault_path().unwrap().to_owned();
        let _ = backend.drain_events();

        // A page saved in the app: its echo covers the whole `.brulion` folder for a moment.
        let _ = backend
            .dispatch("page.create", json!({ "title": "Żółw", "mode": "outline" }))
            .unwrap();
        let _ = backend.drain_events();

        // Right then a sync brings the personal dictionary from another device.
        let brulion_dir = vault_dir.join(".brulion");
        std::fs::create_dir_all(&brulion_dir).unwrap();
        std::fs::write(brulion_dir.join("dictionary.txt"), "gęślą\nźdźbło\n").unwrap();
        let external = vec![FsEventDto {
            kind: crate::watch::FsEventType::Modify,
            path: ".brulion/dictionary.txt".into(),
            old_path: None,
        }];
        backend.on_watcher_events(&root, &external, false);
        assert!(
            !backend.drain_events().is_empty(),
            "an externally synced .brulion/dictionary.txt must reload the notebook even right after a local write"
        );

        assert_eq!(
            backend.external_refreshes(),
            ExternalRefreshCounts {
                incremental: 1,
                ..ExternalRefreshCounts::default()
            },
            "the dictionary is read again without loading the notebook again"
        );

        let config = backend.dispatch("spell.getConfig", json!({})).unwrap();
        assert_eq!(config["dictionaryWords"], json!(["gęślą", "źdźbło"]));
    }

    #[test]
    fn external_synced_bookmarks_is_not_swallowed_by_own_write_brulion_prefix_echo() {
        let dir = tempfile::tempdir().unwrap();
        let state_path = dir.path().join("shell-state.json");
        let vault_dir = dir.path().join("vault");
        std::fs::create_dir_all(&vault_dir).unwrap();

        let mut backend = AppBackend::with_paths(Some(state_path), Some(vault_dir.clone()), None);
        let root = backend.active_vault_path().unwrap().to_owned();
        let _ = backend.drain_events();

        // A page saved in the app: its echo covers the whole `.brulion` folder for a moment.
        let _ = backend
            .dispatch("page.create", json!({ "title": "Żółw", "mode": "outline" }))
            .unwrap();
        let _ = backend.drain_events();

        // Right then a sync (or another program) writes `.brulion/bookmarks.json`.
        let brulion_dir = vault_dir.join(".brulion");
        std::fs::create_dir_all(&brulion_dir).unwrap();
        std::fs::write(
            brulion_dir.join("bookmarks.json"),
            r#"{"items":[{"id":"bm-1","type":"file","title":"Źdźbło","path":"Źdźbło.md"}]}"#,
        )
        .unwrap();
        let external = vec![FsEventDto {
            kind: crate::watch::FsEventType::Create,
            path: ".brulion/bookmarks.json".into(),
            old_path: None,
        }];
        backend.on_watcher_events(&root, &external, false);
        assert!(
            !backend.drain_events().is_empty(),
            "an externally synced .brulion/bookmarks.json must notify views even right after a local write"
        );

        let listed = backend.dispatch("bookmarks.list", json!({})).unwrap();
        assert_eq!(listed["items"][0]["title"], json!("Źdźbło"));

        // Brulion's own `bookmarks.save` echo is still suppressed via per-file `TrackingFs`.
        let _ = backend
            .dispatch(
                "bookmarks.save",
                json!({
                    "items": [
                        { "id": "bm-1", "kind": "file", "title": "Źdźbło", "path": "Źdźbło.md" },
                        { "id": "bmg-1", "kind": "group", "title": "Nowa grupa 1", "items": [] }
                    ],
                    "baseItems": [
                        { "id": "bm-1", "kind": "file", "title": "Źdźbło", "path": "Źdźbło.md" }
                    ]
                }),
            )
            .unwrap();
        let _ = backend.drain_events();

        let own_echo = vec![FsEventDto {
            kind: crate::watch::FsEventType::Modify,
            path: ".brulion/bookmarks.json".into(),
            old_path: None,
        }];
        backend.on_watcher_events(&root, &own_echo, false);
        assert!(
            backend.drain_events().is_empty(),
            "Brulion's own bookmarks.save echo must remain suppressed via TrackingFs"
        );
    }

    #[test]
    fn external_synced_chat_is_not_swallowed_by_own_write_brulion_prefix_echo() {
        let dir = tempfile::tempdir().unwrap();
        let state_path = dir.path().join("shell-state.json");
        let vault_dir = dir.path().join("vault");
        std::fs::create_dir_all(&vault_dir).unwrap();

        let mut backend = AppBackend::with_paths(Some(state_path), Some(vault_dir.clone()), None);
        let root = backend.active_vault_path().unwrap().to_owned();
        let _ = backend.drain_events();

        // Trigger a local write that registers the blanket `.brulion` prefix echo alongside the
        // exact chat file written via `TrackingFs`.
        let _ = backend
            .dispatch(
                "agents.send",
                json!({ "text": "Lokalna wiadomość", "mode": "notes" }),
            )
            .unwrap();
        let _ = backend.drain_events();

        // Immediately write a synced thread from another device inside `.brulion/chats/`.
        let chats_dir = vault_dir.join(".brulion").join("chats");
        std::fs::create_dir_all(&chats_dir).unwrap();
        std::fs::write(
            chats_dir.join("synced-phone.json"),
            r#"{
              "id": "synced-phone",
              "title": "Wątek z telefonu",
              "project": "Notatki",
              "model": "Claude Sonnet",
              "mode": "notes",
              "state": "idle",
              "updatedAgo": "12:34",
              "changedFilesCount": 0,
              "updatedAtMs": 1700000000000,
              "messages": [
                { "id": "m1", "role": "user", "text": "Cześć z telefonu", "timestamp": "12:34" }
              ]
            }"#,
        )
        .unwrap();

        let external = vec![FsEventDto {
            kind: crate::watch::FsEventType::Create,
            path: ".brulion/chats/synced-phone.json".into(),
            old_path: None,
        }];
        backend.on_watcher_events(&root, &external, false);
        assert!(
            !backend.drain_events().is_empty(),
            "externally synced .brulion/chats/*.json must trigger a vault reload even right after a local write"
        );

        let listed = backend.dispatch("agents.list", json!({})).unwrap();
        let threads = listed["threads"].as_array().unwrap();
        assert!(
            threads.iter().any(|t| t["id"] == "synced-phone"),
            "reloaded agents.list must include synced-phone, got: {threads:?}"
        );
    }

    fn ev(kind: FsEventType, path: &str) -> FsEventDto {
        FsEventDto::new(kind, path)
    }

    /// A backend with a notebook of `notes` notes (Polish names and text) open.
    fn backend_with_notes(notes: usize) -> (tempfile::TempDir, std::path::PathBuf, AppBackend) {
        let dir = tempfile::tempdir().unwrap();
        let vault_dir = dir.path().join("vault");
        std::fs::create_dir_all(&vault_dir).unwrap();
        for i in 0..notes {
            std::fs::write(
                vault_dir.join(format!("Notatka {i:02} żółw.md")),
                format!(
                    "# Notatka {i}\n- TODO zadanie znacznik{i:03} [[Notatka {:02} żółw]] #pilne\n",
                    (i + 1) % notes
                ),
            )
            .unwrap();
        }
        let backend = AppBackend::with_paths(
            Some(dir.path().join("shell-state.json")),
            Some(vault_dir.clone()),
            None,
        );
        (dir, vault_dir, backend)
    }

    fn found_pages(backend: &mut AppBackend, query: &str) -> Vec<String> {
        let res = backend
            .dispatch("search.query", json!({ "query": query, "limit": 100 }))
            .unwrap();
        res["results"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["pageId"].as_str().unwrap().to_owned())
            .collect()
    }

    #[test]
    fn an_open_borrows_one_thread_fewer_than_the_cores_and_at_most_four() {
        assert_eq!(index_load_worker_count(0), 1);
        assert_eq!(index_load_worker_count(1), 1);
        assert_eq!(index_load_worker_count(2), 1);
        assert_eq!(index_load_worker_count(3), 2);
        assert_eq!(index_load_worker_count(5), 4);
        assert_eq!(index_load_worker_count(64), 4);
        assert_eq!(index_load_workers().threads, {
            let cores = std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get);
            index_load_worker_count(cores)
        });
    }

    /// The app opens a notebook on its load threads: every note is parsed there, its full-text
    /// document comes with it (nothing is left for the warm-up), and Search answers as after an
    /// open on one thread.
    #[test]
    fn a_notebook_opens_on_the_load_threads() {
        const NOTES: usize = 60;
        let (_dir, vault_dir, mut backend) = backend_with_notes(NOTES);
        let stats = backend.index_load_stats().expect("notebook open").clone();
        assert_eq!(stats.workers, index_load_workers().threads, "{stats:?}");
        assert!(stats.workers >= 1);
        assert_eq!((stats.parsed, stats.from_cache), (NOTES, 0), "{stats:?}");
        assert_eq!(
            backend
                .active_index()
                .expect("notebook open")
                .pending_search_documents(),
            0,
            "the workers' full-text documents were adopted"
        );
        assert!(!backend.warm_search_index(1_000), "nothing left to build");
        let summary = backend.index_load_summary().expect("summary");
        assert!(
            summary.contains("full-text index built with the notes)")
                && summary.ends_with(&format!(", {} worker thread(s)", stats.workers)),
            "{summary}"
        );

        // One thread, the same notebook: the same answers.
        let mut inline = AppBackend::with_shell_config(
            Arc::new(StdFs::new()),
            Arc::new(SystemHostClock::new()),
            ShellConfig {
                vault_path: Some(vault_dir.to_string_lossy().into_owned()),
                ..ShellConfig::default()
            },
            None,
        );
        assert_eq!(inline.index_load_stats().expect("open").workers, 0);
        for query in [
            "znacznik017",
            "żółw",
            "Notatka 42",
            "#pilne",
            "nie ma takiego słowa",
        ] {
            assert_eq!(
                found_pages(&mut backend, query),
                found_pages(&mut inline, query),
                "{query}"
            );
        }
        assert_eq!(
            found_pages(&mut backend, "znacznik017")
                .first()
                .map(String::as_str),
            Some("Notatka 17 żółw.md")
        );
    }

    #[test]
    fn an_external_note_edit_is_followed_without_loading_the_notebook_again() {
        let (_dir, vault_dir, mut backend) = backend_with_notes(30);
        let root = backend.active_vault_path().unwrap().to_owned();
        let _ = backend.drain_events();
        assert_eq!(
            found_pages(&mut backend, "znacznik007"),
            ["Notatka 07 żółw.md"]
        );

        std::fs::write(
            vault_dir.join("Notatka 07 żółw.md"),
            "# Zmieniona\n- świerszcz z innego programu\n",
        )
        .unwrap();
        std::fs::create_dir_all(vault_dir.join("Łąka")).unwrap();
        std::fs::write(
            vault_dir.join("Łąka").join("Nowa.md"),
            "# Nowa\n- kaczeńce [[Notatka 01 żółw]]\n",
        )
        .unwrap();
        backend.on_watcher_events(
            &root,
            &[
                ev(FsEventType::Modify, "Notatka 07 żółw.md"),
                ev(FsEventType::Create, "Łąka"),
                ev(FsEventType::Create, "Łąka/Nowa.md"),
            ],
            false,
        );
        assert_eq!(
            backend.external_refreshes(),
            ExternalRefreshCounts {
                incremental: 1,
                ..ExternalRefreshCounts::default()
            }
        );
        let events = backend.drain_events();
        assert!(
            events.iter().any(|e| matches!(
                e,
                ShellEvent::VaultChanged {
                    reason: VaultChangeReason::Pages,
                    ..
                }
            )),
            "the views are told: {events:?}"
        );
        // (Search is fuzzy: the other notes' "znacznikNNN" are near hits.)
        assert!(
            !found_pages(&mut backend, "znacznik007").contains(&"Notatka 07 żółw.md".to_owned())
        );
        assert_eq!(
            found_pages(&mut backend, "świerszcz"),
            ["Notatka 07 żółw.md"]
        );
        assert_eq!(found_pages(&mut backend, "kaczeńce"), ["Łąka/Nowa.md"]);
        let backlinks = backend
            .dispatch("page.backlinks", json!({ "pageId": "Notatka 01 żółw.md" }))
            .unwrap();
        assert!(
            backlinks.to_string().contains("Łąka/Nowa.md"),
            "the new note links back: {backlinks}"
        );

        // A rename and a removal.
        std::fs::rename(
            vault_dir.join("Notatka 03 żółw.md"),
            vault_dir.join("Łąka").join("Przeniesiona.md"),
        )
        .unwrap();
        std::fs::remove_file(vault_dir.join("Notatka 04 żółw.md")).unwrap();
        backend.on_watcher_events(
            &root,
            &[
                FsEventDto::rename("Notatka 03 żółw.md", "Łąka/Przeniesiona.md"),
                ev(FsEventType::Delete, "Notatka 04 żółw.md"),
            ],
            false,
        );
        assert_eq!(backend.external_refreshes().incremental, 2);
        assert_eq!(backend.external_refreshes().reloaded, 0);
        let moved = found_pages(&mut backend, "znacznik003");
        assert_eq!(
            moved.first().map(String::as_str),
            Some("Łąka/Przeniesiona.md")
        );
        assert!(!moved.contains(&"Notatka 03 żółw.md".to_owned()));
        assert!(
            !found_pages(&mut backend, "znacznik004").contains(&"Notatka 04 żółw.md".to_owned())
        );
    }

    #[test]
    fn a_rescan_an_empty_batch_and_the_notebook_settings_load_the_notebook_again() {
        let (_dir, vault_dir, mut backend) = backend_with_notes(5);
        let root = backend.active_vault_path().unwrap().to_owned();
        let _ = backend.drain_events();

        backend.on_watcher_events(&root, &[], true);
        assert_eq!(backend.external_refreshes().reloaded, 1);
        assert!(!backend.drain_events().is_empty());

        backend.on_watcher_events(
            &root,
            &[ev(FsEventType::Modify, "Notatka 01 żółw.md")],
            true,
        );
        assert_eq!(backend.external_refreshes().reloaded, 2);

        backend.on_watcher_events(&root, &[], false);
        assert_eq!(backend.external_refreshes().reloaded, 3);

        std::fs::create_dir_all(vault_dir.join(".brulion")).unwrap();
        std::fs::write(vault_dir.join(".brulion").join("config.json"), "{}").unwrap();
        backend.on_watcher_events(
            &root,
            &[ev(FsEventType::Modify, ".brulion/config.json")],
            false,
        );
        assert_eq!(
            backend.external_refreshes(),
            ExternalRefreshCounts {
                reloaded: 4,
                ..ExternalRefreshCounts::default()
            }
        );
        let events = backend.drain_events();
        assert!(
            events.iter().all(|e| !matches!(
                e,
                ShellEvent::VaultChanged {
                    reason: VaultChangeReason::Opened,
                    ..
                }
            )),
            "a reload is reported as a change of the pages: {events:?}"
        );
    }

    #[test]
    fn the_echo_of_an_own_write_is_still_ignored() {
        let (_dir, _vault_dir, mut backend) = backend_with_notes(5);
        let root = backend.active_vault_path().unwrap().to_owned();
        let _ = backend.drain_events();

        // The app's own device state alone (History, the local store) changes nothing.
        backend.on_watcher_events(
            &root,
            &[ev(FsEventType::Modify, ".brulion/state/store.json")],
            false,
        );
        assert!(backend.drain_events().is_empty());
        assert_eq!(
            backend.external_refreshes(),
            ExternalRefreshCounts {
                ignored: 1,
                ..ExternalRefreshCounts::default()
            }
        );

        let created = backend
            .dispatch(
                "page.create",
                json!({ "title": "Własna", "mode": "outline" }),
            )
            .unwrap();
        let _ = backend.drain_events();
        let id = created["id"]
            .as_str()
            .or_else(|| created["pageId"].as_str())
            .or_else(|| created["page"]["id"].as_str())
            .unwrap_or("Własna.md")
            .to_owned();
        backend.on_watcher_events(&root, &[ev(FsEventType::Create, &id)], false);
        assert!(
            backend.drain_events().is_empty(),
            "the echo of {id} is ignored"
        );
        assert_eq!(
            backend.external_refreshes(),
            ExternalRefreshCounts {
                ignored: 1,
                ..ExternalRefreshCounts::default()
            },
            "an echo is neither followed nor loaded again"
        );
    }

    #[test]
    fn a_write_in_one_notebook_hides_no_change_of_the_note_of_that_name_in_another() {
        let dir = tempfile::tempdir().unwrap();
        let root = |name: &str| dir.path().join(name).to_string_lossy().into_owned();
        let mut backend = AppBackend::new();
        let second = json!({ "name": "Drugi", "path": root("Drugi") });
        backend.dispatch("vault.create", second).unwrap();
        let first = json!({ "name": "Pierwszy", "path": root("Pierwszy") });
        backend.dispatch("vault.create", first).unwrap();
        backend
            .dispatch("page.create", json!({ "title": "Wspólna" }))
            .unwrap();

        for (method, name) in [("vault.open", "Drugi"), ("vault.create", "Trzeci")] {
            let params = json!({ "name": name, "path": root(name) });
            backend.dispatch(method, params).unwrap();
            let open = backend.active_vault_path().unwrap().to_owned();
            let _ = backend.drain_events();
            std::fs::write(dir.path().join(name).join("Wspólna.md"), "- żółw\n").unwrap();
            backend.on_watcher_events(&open, &[ev(FsEventType::Create, "Wspólna.md")], false);
            let is_told = backend.drain_events().iter().any(|event| {
                matches!(event, ShellEvent::VaultChanged { vault_path, .. } if *vault_path == open)
            });
            assert!(is_told, "{method}");
            let written = json!({ "pageId": "Wspólna.md", "content": "- gęś\n" });
            backend.dispatch("page.write", written).unwrap();
        }
    }

    #[test]
    fn resolving_last_conflict_clears_native_remote_sync_conflict_status() {
        let dir = tempfile::tempdir().unwrap();
        let vault_dir = dir.path().join("vault");
        fs::create_dir_all(&vault_dir).unwrap();
        fs::write(
            vault_dir.join("Notatka-żółć.md"),
            "# Notatka-żółć\n- Wersja lokalna\n",
        )
        .unwrap();
        let conflict_id = "Notatka-żółć.conflict-20261219-140000.md";
        fs::write(
            vault_dir.join(conflict_id),
            "# Notatka-żółć\n- Wersja zdalna ąćęłńóśźż\n",
        )
        .unwrap();

        let mut backend = AppBackend::with_paths(
            Some(dir.path().join("shell-state.json")),
            Some(vault_dir.clone()),
            None,
        );
        backend.set_sync_config_persisted(PersistedSyncConfig {
            provider: SyncProviderKind::Nextcloud,
            server_url: "https://cloud.example.com".to_owned(),
            remote_folder: "Brulion".to_owned(),
            ..PersistedSyncConfig::default()
        });
        backend.record_native_sync_status(SyncStatus {
            state: SyncStateKind::Conflict,
            last_synced_at: "14:20".to_owned(),
            conflict_count: 1,
            provider: "Nextcloud".to_owned(),
        });
        let _ = backend.drain_events();

        let before_snapshot = backend.current_sync_status_snapshot();
        assert_eq!(before_snapshot.state, SyncStateKind::Conflict);
        assert_eq!(before_snapshot.conflict_count, 1);
        assert_eq!(before_snapshot.provider, "Nextcloud");

        let outcome = backend.dispatch_with_effects(
            "conflicts.resolve",
            json!({ "conflictId": conflict_id, "choice": "remote" }),
        );
        let resolved: ConflictsResolveResult =
            serde_json::from_value(outcome.result.unwrap()).unwrap();
        assert!(resolved.resolved);
        assert_eq!(resolved.remaining, 0);

        let emitted_sync_status = outcome.events.iter().find_map(|ev| match ev {
            ShellEvent::SyncStatus { status } => Some(status),
            _ => None,
        });
        let emitted = emitted_sync_status.expect("conflicts.resolve emits ShellEvent::SyncStatus");
        assert_eq!(emitted.state, SyncStateKind::Synced);
        assert_eq!(emitted.conflict_count, 0);
        assert_eq!(emitted.provider, "Nextcloud");
        assert_eq!(emitted.last_synced_at, "14:20");

        let after_snapshot = backend.current_sync_status_snapshot();
        assert_eq!(after_snapshot.state, SyncStateKind::Synced);
        assert_eq!(after_snapshot.conflict_count, 0);
        assert_eq!(after_snapshot.provider, "Nextcloud");
        assert_eq!(after_snapshot.last_synced_at, "14:20");

        let rpc_status: SyncStatus = serde_json::from_value(
            backend
                .dispatch("sync.status", json!({}))
                .expect("sync.status rpc"),
        )
        .unwrap();
        assert_eq!(rpc_status.state, SyncStateKind::Synced);
        assert_eq!(rpc_status.conflict_count, 0);
        assert_eq!(rpc_status.provider, "Nextcloud");
        assert_eq!(rpc_status.last_synced_at, "14:20");

        let listed = backend.dispatch("conflicts.list", json!({})).unwrap();
        assert!(listed["conflicts"].as_array().unwrap().is_empty());

        let final_content = fs::read_to_string(vault_dir.join("Notatka-żółć.md")).unwrap();
        assert!(final_content.contains("Wersja zdalna ąćęłńóśźż"));
    }

    #[test]
    fn resolving_multiple_conflicts_transitions_from_conflict_to_synced_only_when_empty() {
        let dir = tempfile::tempdir().unwrap();
        let vault_dir = dir.path().join("vault");
        fs::create_dir_all(&vault_dir).unwrap();
        fs::write(vault_dir.join("Notatka-żółć.md"), "# Lokalna 1\n").unwrap();
        fs::write(vault_dir.join("Projekty-łódź.md"), "# Lokalna 2\n").unwrap();
        let conflict_a = "Notatka-żółć.conflict-20261219-140000.md";
        let conflict_b = "Projekty-łódź.sync-conflict-20261219-140100-ABCDEF.md";
        fs::write(vault_dir.join(conflict_a), "# Zdalna 1\n").unwrap();
        fs::write(vault_dir.join(conflict_b), "# Zdalna 2\n").unwrap();

        let mut backend = AppBackend::with_paths(
            Some(dir.path().join("shell-state.json")),
            Some(vault_dir),
            None,
        );
        backend.set_sync_config_persisted(PersistedSyncConfig {
            provider: SyncProviderKind::Webdav,
            server_url: "https://dav.example.com/notes".to_owned(),
            ..PersistedSyncConfig::default()
        });
        backend.record_native_sync_status(SyncStatus {
            state: SyncStateKind::Conflict,
            last_synced_at: "14:25".to_owned(),
            conflict_count: 2,
            provider: "WebDAV".to_owned(),
        });
        let _ = backend.drain_events();

        // Resolving the first conflict keeps state in Conflict with conflict_count == 1.
        let first_outcome = backend.dispatch_with_effects(
            "conflicts.resolve",
            json!({ "conflictId": conflict_a, "choice": "local" }),
        );
        let first_res: ConflictsResolveResult =
            serde_json::from_value(first_outcome.result.unwrap()).unwrap();
        assert!(first_res.resolved);
        assert_eq!(first_res.remaining, 1);
        let first_event = first_outcome
            .events
            .iter()
            .find_map(|ev| match ev {
                ShellEvent::SyncStatus { status } => Some(status),
                _ => None,
            })
            .expect("first resolve emits SyncStatus");
        assert_eq!(first_event.state, SyncStateKind::Conflict);
        assert_eq!(first_event.conflict_count, 1);
        assert_eq!(first_event.provider, "WebDAV");

        // Resolving the last conflict transitions immediately to Synced with conflict_count == 0.
        let second_outcome = backend.dispatch_with_effects(
            "conflicts.resolve",
            json!({ "conflictId": conflict_b, "choice": "local" }),
        );
        let second_res: ConflictsResolveResult =
            serde_json::from_value(second_outcome.result.unwrap()).unwrap();
        assert!(second_res.resolved);
        assert_eq!(second_res.remaining, 0);
        let second_event = second_outcome
            .events
            .iter()
            .find_map(|ev| match ev {
                ShellEvent::SyncStatus { status } => Some(status),
                _ => None,
            })
            .expect("second resolve emits SyncStatus");
        assert_eq!(second_event.state, SyncStateKind::Synced);
        assert_eq!(second_event.conflict_count, 0);
        assert_eq!(second_event.provider, "WebDAV");
        assert_eq!(second_event.last_synced_at, "14:25");

        let final_snapshot = backend.current_sync_status_snapshot();
        assert_eq!(final_snapshot.state, SyncStateKind::Synced);
        assert_eq!(final_snapshot.conflict_count, 0);
    }

    #[test]
    fn overlay_native_sync_status_normalizes_stale_conflict_and_preserves_offline() {
        let (_dir, _vault_dir, mut backend) = backend_with_notes(1);

        // Local provider: stale Conflict with 0 conflicts normalizes to Local.
        let local_overlaid = backend.overlay_native_sync_status(SyncStatus {
            state: SyncStateKind::Conflict,
            last_synced_at: "—".to_owned(),
            conflict_count: 0,
            provider: "Local".to_owned(),
        });
        assert_eq!(local_overlaid.state, SyncStateKind::Local);
        assert_eq!(local_overlaid.conflict_count, 0);

        // Remote provider: stale native Conflict with 0 live conflicts normalizes to Synced.
        backend.set_sync_config_persisted(PersistedSyncConfig {
            provider: SyncProviderKind::Webdav,
            server_url: "https://dav.example.com/notes".to_owned(),
            ..PersistedSyncConfig::default()
        });
        backend.record_native_sync_status(SyncStatus {
            state: SyncStateKind::Conflict,
            last_synced_at: "15:00".to_owned(),
            conflict_count: 1,
            provider: "WebDAV".to_owned(),
        });
        let remote_cleared = backend.overlay_native_sync_status(SyncStatus {
            state: SyncStateKind::Local,
            last_synced_at: "—".to_owned(),
            conflict_count: 0,
            provider: "Local".to_owned(),
        });
        assert_eq!(remote_cleared.state, SyncStateKind::Synced);
        assert_eq!(remote_cleared.conflict_count, 0);
        assert_eq!(remote_cleared.provider, "WebDAV");
        assert_eq!(remote_cleared.last_synced_at, "15:00");

        // Remote provider: genuine Offline state is preserved when 0 conflicts exist.
        backend.record_native_sync_status(SyncStatus {
            state: SyncStateKind::Offline,
            last_synced_at: "15:05".to_owned(),
            conflict_count: 0,
            provider: "WebDAV".to_owned(),
        });
        let remote_offline = backend.overlay_native_sync_status(SyncStatus {
            state: SyncStateKind::Local,
            last_synced_at: "—".to_owned(),
            conflict_count: 0,
            provider: "Local".to_owned(),
        });
        assert_eq!(remote_offline.state, SyncStateKind::Offline);
        assert_eq!(remote_offline.conflict_count, 0);
        assert_eq!(remote_offline.provider, "WebDAV");
    }

    /// How long the backend is held when another program changes one note (docs/PERFORMANCE.md
    /// "Another program's change: one note, not the notebook"): the batch loaded the notebook
    /// again (what every batch did before; still what a `rescan` does) against the batch
    /// followed path by path. A release build, on the notebook of `scripts/bench-notebook.py`:
    ///
    /// ```sh
    /// scripts/bench-notebook.py /tmp/bench-notatnik
    /// BRULION_BENCH_NOTEBOOK=/tmp/bench-notatnik cargo test --release --locked \
    ///     --manifest-path src-tauri/Cargo.toml --lib -- --ignored --nocapture \
    ///     backend::tests::one_external_note_change_in_a_large_notebook
    /// ```
    #[test]
    #[ignore = "a measurement: needs BRULION_BENCH_NOTEBOOK and a release build"]
    fn one_external_note_change_in_a_large_notebook() {
        const RUNS: usize = 9;
        let Some(notebook) = std::env::var_os("BRULION_BENCH_NOTEBOOK") else {
            eprintln!("BRULION_BENCH_NOTEBOOK is not set: nothing measured");
            return;
        };
        let notebook = std::path::PathBuf::from(notebook);
        let state = tempfile::tempdir().unwrap();
        let mut backend = AppBackend::with_paths(
            Some(state.path().join("shell-state.json")),
            Some(notebook.clone()),
            None,
        );
        let root = backend
            .active_vault_path()
            .expect("the notebook")
            .to_owned();
        // As after a start: the full-text index built, the index cache written.
        while backend.warm_search_index(1_000) {}
        let _ = backend.save_index_cache();
        crate::index_cache::wait_for_writes();
        let _ = backend.drain_events();

        let note = std::fs::read_dir(&notebook)
            .unwrap()
            .filter_map(Result::ok)
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|name| name.ends_with(".md"))
            .min()
            .expect("a note");
        let path = notebook.join(&note);
        let original = std::fs::read_to_string(&path).unwrap();
        let mut edit = 0usize;
        let mut change = || {
            edit += 1;
            std::fs::write(
                &path,
                format!("{original}- zmiana z innego programu {edit}\n"),
            )
            .unwrap();
        };
        let batch = [ev(FsEventType::Modify, &note)];
        let measure = |backend: &mut AppBackend, rescan: bool| {
            let started = Instant::now();
            backend.on_watcher_events(&root, &batch, rescan);
            let ms = started.elapsed().as_secs_f64() * 1000.0;
            assert!(!backend.drain_events().is_empty());
            ms
        };
        let mut reload = Vec::new();
        let mut follow = Vec::new();
        for _ in 0..RUNS {
            change();
            reload.push(measure(&mut backend, true));
            change();
            follow.push(measure(&mut backend, false));
        }
        std::fs::write(&path, &original).unwrap();
        assert_eq!(backend.external_refreshes().incremental, RUNS as u64);
        assert_eq!(backend.external_refreshes().reloaded, RUNS as u64);

        let summary = |mut ms: Vec<f64>| {
            ms.sort_by(f64::total_cmp);
            format!(
                "{:.2} ms [{:.2}–{:.2}]",
                ms[ms.len() / 2],
                ms[0],
                ms[ms.len() - 1]
            )
        };
        let files = backend
            .shell
            .index_load_stats()
            .map_or(0, |stats| stats.total);
        eprintln!(
            "{files} files, one note changed, {RUNS} runs, median [min–max]:\n  \
             loaded again: {}\n  followed: {}",
            summary(reload),
            summary(follow)
        );
    }

    /// The notebook's device store (`<app data>/vaults/<id>/store.json`) is on the disk when a
    /// request that changed it is answered: an app that is killed, or quit without its backend
    /// being dropped, keeps the favourite and the saved query; and `brulion-cli` writing the same
    /// file meanwhile keeps its key and the app's.
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    #[test]
    fn the_device_store_is_written_by_each_request_and_shared_with_the_command_line() {
        use brulion_app_shell::{TasksSavedQueriesResult, TreeListResult};
        use brulion_notebook::{Notebook, NotebookOptions, device_state_path};
        use brulion_vault::{StdFs, SystemClock};

        let tmp = tempfile::tempdir().expect("tempdir");
        let vault = tmp.path().join("Notatnik zażółć");
        std::fs::create_dir_all(&vault).expect("notebook folder");
        std::fs::write(vault.join("Łąka.md"), "- TODO Kaczeńce ąćęłńóśźż #pilne\n").expect("note");
        let slashes = |path: &std::path::Path| path.to_string_lossy().replace('\\', "/");
        let vault_str = slashes(&vault);
        let app_data = slashes(&tmp.path().join("dane aplikacji/Brulion/Brulion"));
        let state = tmp.path().join("shell-state.json");
        let docs = tmp.path().join("docs");
        let open_app = || {
            AppBackend::with_persisted_and_legacy(
                Some(state.clone()),
                crate::paths::load_vault_state(&state),
                Some(vault.clone()),
                Some(docs.clone()),
                None,
                device_state_config(&app_data, None),
            )
        };
        let shared = device_state_path(&StdFs::new(), &app_data, &vault_str);
        let store = std::path::Path::new(&shared).join("store.json");
        let favorites = |backend: &mut AppBackend| -> Vec<String> {
            let tree: TreeListResult =
                serde_json::from_value(backend.dispatch("tree.list", json!({})).expect("tree"))
                    .expect("tree");
            tree.favorites.into_iter().map(|p| p.id).collect()
        };
        let queries = |backend: &mut AppBackend| -> Vec<String> {
            let saved: TasksSavedQueriesResult = serde_json::from_value(
                backend
                    .dispatch("tasks.savedQueries", json!({}))
                    .expect("queries"),
            )
            .expect("queries");
            saved.queries.into_iter().map(|q| q.name).collect()
        };

        let mut app = open_app();
        app.dispatch("page.toggleFavorite", json!({ "pageId": "Łąka.md" }))
            .expect("favourite");
        app.dispatch(
            "tasks.saveQuery",
            json!({ "name": "Zażółć gęślą jaźń", "queryText": "#pilne" }),
        )
        .expect("query");
        let text = std::fs::read_to_string(&store).expect("store.json written by the requests");
        assert!(text.contains("Zażółć gęślą jaźń"), "{text}");
        // Killed: nothing of the backend is dropped.
        std::mem::forget(app);

        // `brulion-cli` on the same notebook writes a key of its own (saved when it closes).
        {
            let mut notebook = Notebook::open(
                &vault_str,
                NotebookOptions {
                    state_dir: shared.clone(),
                    app_version: env!("CARGO_PKG_VERSION").to_owned(),
                    ..NotebookOptions::default()
                },
                Arc::new(StdFs::new()),
                Arc::new(SystemClock),
            )
            .map_err(|(_, error)| error)
            .expect("the notebook opens");
            notebook
                .vault()
                .store()
                .set("cli/ostatnie", brulion_qtjson::Value::from("żółw"));
        }

        let mut again = open_app();
        assert_eq!(favorites(&mut again), ["Łąka.md"]);
        assert_eq!(queries(&mut again), ["Zażółć gęślą jaźń"]);
        // The app saves again: the command line's key stays beside the app's.
        again
            .dispatch("page.toggleFavorite", json!({ "pageId": "Łąka.md" }))
            .expect("not a favourite any more");
        let text = std::fs::read_to_string(&store).expect("store.json");
        assert!(text.contains("cli/ostatnie"), "{text}");
        assert!(text.contains("Zażółć gęślą jaźń"), "{text}");
        assert!(!text.contains("shell/favorites/"), "{text}");
        assert_eq!(again.save_device_store(), Ok(false), "nothing left to save");
        std::mem::forget(again);
    }

    /// A save of the device store made outside a request (the keeper thread's retry, the save
    /// when the app goes to the background) gives its toasts to the caller, who emits them: the
    /// failure is told with the request that met it, "saved again" with the step that saved.
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    #[test]
    fn a_device_store_save_outside_a_request_gives_its_toasts_to_emit() {
        use brulion_notebook::device_state_path;
        use brulion_vault::StdFs;

        let toasts = |events: &[ShellEvent]| -> Vec<String> {
            events
                .iter()
                .filter_map(|e| match e {
                    ShellEvent::Toast { tone, .. } => Some(format!("{tone:?}")),
                    _ => None,
                })
                .collect()
        };
        let tmp = tempfile::tempdir().expect("tempdir");
        let vault = tmp.path().join("Notatnik żółwia");
        std::fs::create_dir_all(&vault).expect("notebook folder");
        std::fs::write(vault.join("Łąka.md"), "- Kaczeńce ąćęłńóśźż\n").expect("note");
        let slashes = |path: &std::path::Path| path.to_string_lossy().replace('\\', "/");
        let app_data = slashes(&tmp.path().join("dane/Brulion/Brulion"));
        let mut backend = AppBackend::with_persisted_and_legacy(
            Some(tmp.path().join("shell-state.json")),
            PersistedVaultState::default(),
            Some(vault.clone()),
            Some(tmp.path().join("docs")),
            None,
            device_state_config(&app_data, None),
        );
        let _ = backend.drain_events();
        let shared = device_state_path(&StdFs::new(), &app_data, &slashes(&vault));
        let store = std::path::Path::new(&shared).join("store.json");
        // A folder where the store's file goes: it can be neither read nor replaced.
        std::fs::create_dir_all(store.join("zajęte")).expect("blocked");

        let outcome =
            backend.dispatch_with_effects("page.toggleFavorite", json!({ "pageId": "Łąka.md" }));
        assert!(outcome.result.is_ok(), "{:?}", outcome.result);
        assert_eq!(
            toasts(&outcome.events),
            ["Some(Danger)"],
            "told with the request"
        );
        assert_eq!(
            toasts(&backend.device_store_step(false)),
            Vec::<String>::new()
        );

        std::fs::remove_dir_all(&store).expect("freed");
        let events = backend.device_store_step(true);
        assert_eq!(toasts(&events), ["Some(Success)"], "saved again, to emit");
        let text = std::fs::read_to_string(&store).expect("written");
        assert!(text.contains("shell/favorites/Łąka.md"), "{text}");
        assert_eq!(backend.drain_events(), Vec::new(), "nothing left behind");
        std::mem::forget(backend);
    }

    #[test]
    fn stage4_device_plugin_profile_persists_restricted_mode_vetoes_and_app_lock_gates_all_6_rpcs()
    {
        let tmp = tempfile::tempdir().unwrap();
        let vault_dir = tmp.path().join("VaultStage4");
        let state_path = tmp.path().join("config").join("shell-state.json");
        std::fs::create_dir_all(&vault_dir).unwrap();

        // 1. Save a device-local toolset override and a custom Polish UTF-8 device preset.
        {
            let mut backend = AppBackend::with_state_path_and_default_vault(
                Some(state_path.clone()),
                Some(vault_dir.clone()),
            );
            backend
                .dispatch(
                    "plugins.profile.setDeviceOverride",
                    json!({
                        "plugins": { "nawyki": false },
                        "toolsets": { "pk-live:notes-tools": false },
                    }),
                )
                .expect("setDeviceOverride must succeed");
            backend
                .dispatch(
                    "agents.presets.save",
                    json!({
                        "scope": "device",
                        "preset": {
                            "id": "moja-wiedza",
                            "label": "Moja Wiedza Żółć ąćęłńóśźż",
                            "description": "Preset lokalny",
                            "mode": "notes",
                            "notesAccess": true,
                            "toolsets": { "pk-live:notes-tools": true },
                            "promptSections": [],
                            "middleware": [],
                            "source": "device",
                        }
                    }),
                )
                .expect("save device preset must succeed");
            std::mem::forget(backend);
        }

        // 2. Reload a fresh AppBackend from the same shell-state.json: device overrides & preset survive.
        let mut reloaded = AppBackend::with_state_path_and_default_vault(
            Some(state_path.clone()),
            Some(vault_dir.clone()),
        );
        let presets_val = reloaded
            .dispatch("agents.presets.list", json!({}))
            .expect("list presets");
        let presets = presets_val["presets"].as_array().expect("presets array");
        assert!(
            presets
                .iter()
                .any(|p| p["id"] == "moja-wiedza" && p["label"] == "Moja Wiedza Żółć ąćęłńóśźż"),
            "persisted device preset missing after restart: {presets_val}"
        );

        // 3. Push a live non-built-in plugin with a toolset and verify Restricted Mode vetoes it.
        reloaded.set_host_extension_overlay(Some(ExtensionAppOverlayDto {
            runtime_plugins: vec![brulion_app_shell::RuntimePluginInspectDto {
                id: "pk-live".to_owned(),
                name: "Live Stage 4".to_owned(),
                generation: 1,
                abi_version: 2,
                ephemeral: true,
                status: "active".to_owned(),
                toolset_ids: vec!["notes-tools".to_owned()],
                toolsets: vec![brulion_app_shell::PluginManifestToolsetDto {
                    id: "notes-tools".to_owned(),
                    label: "Narzędzia".to_owned(),
                    default_enabled: true,
                    tools: vec![brulion_app_shell::PluginManifestToolDto {
                        name: "ping".to_owned(),
                        description: "Ping".to_owned(),
                        input_schema: json!({"type": "object"}),
                        mutates: false,
                    }],
                }],
                ..brulion_app_shell::RuntimePluginInspectDto::default()
            }],
            ..ExtensionAppOverlayDto::default()
        }));
        let profile_before = reloaded
            .dispatch("plugins.profile.get", json!({ "notesAccess": true }))
            .expect("profile before restricted");
        let ts_before = profile_before["effectiveToolsets"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["key"] == "pk-live:notes-tools")
            .expect("live toolset present");
        // Device hard-disable persisted across restart must hold!
        assert_eq!(ts_before["enabled"], false);
        assert_eq!(ts_before["source"], "device");

        // Clear device toolset override -> becomes enabled, then Restricted Mode vetoes it.
        reloaded
            .dispatch(
                "plugins.toolsets.set",
                json!({ "scope": "global", "toolsetKey": "pk-live:notes-tools", "enabled": null }),
            )
            .expect("clear device toolset override");
        let profile_enabled = reloaded
            .dispatch("plugins.profile.get", json!({ "notesAccess": true }))
            .expect("profile enabled");
        let ts_enabled = profile_enabled["effectiveToolsets"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["key"] == "pk-live:notes-tools")
            .unwrap();
        assert_eq!(ts_enabled["enabled"], true);

        reloaded.set_restricted_mode(true);
        assert!(reloaded.is_restricted_mode());
        let profile_restricted = reloaded
            .dispatch("plugins.profile.get", json!({ "notesAccess": true }))
            .expect("profile in restricted mode");
        let ts_restricted = profile_restricted["effectiveToolsets"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["key"] == "pk-live:notes-tools")
            .unwrap();
        assert_eq!(ts_restricted["enabled"], false);
        assert_eq!(ts_restricted["source"], "veto");
        assert_eq!(ts_restricted["lockedReason"], "restricted_mode");
        reloaded.set_restricted_mode(false);

        // 4. App Lock gates ALL 6 Stage 4 RPC methods.
        reloaded
            .dispatch(
                "lock.configure",
                json!({ "enabled": true, "passphrase": "secret-stage4-pin", "autoLockMinutes": 15 }),
            )
            .expect("configure lock");
        reloaded.dispatch("lock.lock", json!({})).expect("lock app");
        assert!(reloaded.is_locked());

        for (method, params) in [
            ("plugins.profile.get", json!({})),
            ("plugins.profile.setDeviceOverride", json!({})),
            (
                "plugins.toolsets.set",
                json!({ "scope": "global", "toolsetKey": "pk-live:notes-tools", "enabled": false }),
            ),
            ("agents.presets.list", json!({})),
            (
                "agents.presets.save",
                json!({
                    "scope": "device",
                    "preset": { "id": "locked-test", "label": "Locked" }
                }),
            ),
            (
                "agents.presets.delete",
                json!({ "id": "moja-wiedza", "scope": "device" }),
            ),
        ] {
            let err = reloaded
                .dispatch(method, params)
                .expect_err(&format!("{method} must be rejected under App Lock"));
            assert_eq!(
                err.code, "locked",
                "{method} must fail with `locked`, got {err:?}"
            );
        }

        // Unlocking restores access.
        reloaded
            .dispatch("lock.unlock", json!({ "passphrase": "secret-stage4-pin" }))
            .expect("unlock app");
        assert!(!reloaded.is_locked());
        reloaded
            .dispatch("plugins.profile.get", json!({}))
            .expect("profile succeeds after unlock");
        std::mem::forget(reloaded);
    }
}
