//! Unified stateful [`AppShell`] orchestrating `brulion-vault`, `brulion-index`,
//! `brulion-markdown`, `brulion-notebook`, `brulion-reminders`, `brulion-backup`, `brulion-io`,
//! `brulion-extensions`, and `brulion-app-ui` behind a single typed JSON-RPC & event contract.

mod agents;
mod agents_store;
mod dispatch;
mod editor_commands;
mod extensions;
mod folders;
mod lifecycle_ops;
mod page_ops;
mod pages;
mod planning_reminders;
mod security;
mod settings_theme;
mod study_habits;
mod tabs;
mod vault_lifecycle;
mod workspace_features;

pub use self::agents_store::PersistOwedTurnsOutcome;
pub(crate) use self::vault_lifecycle::same_root_path;

use self::agents::apply_record_turn_to_thread;
use self::dispatch::{locked_error, parse_optional_params, parse_params, reply};
use self::folders::validate_no_symlink_components;
use self::page_ops::{migrate_relocated_page_state, purge_page_history, purge_plaintext_traces};
use self::pages::{normalize_page_id, read_utf8_for_edit};
use self::settings_theme::ui_language_tag;
use self::study_habits::{
    cleared_habit_ids_for_day, reconcile_habits_after_relocation, rename_habit_with_page,
};
use self::tabs::{default_journal_tab, tab_references_prefix};
use self::vault_lifecycle::clean_root_path;

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::sync::Arc;

use brulion_dates::{Now, UiLocale};
use brulion_extensions::appapi::ThemeLayer;
use brulion_host::Clock;
use brulion_index::VaultIndex;
use brulion_notebook::{LoaderStats, WorkerPool};
use brulion_vault::{Vault, VaultClock, VaultFs};
use jiff::tz::TimeZone;

use crate::agent_threads::ThreadFile;
use crate::attachment_search::{ATTACHMENT_CACHE_FOLDER, AttachmentTextSearch};
use crate::device_state::DeviceStateConfig;
use crate::device_store::{DeviceStoreSaves, ParkedStores};
use crate::docs_vault::DEFAULT_DOCS_BASE_DIR;
use crate::editor::PageEditorSession;
use crate::editor_extras::{DrawingBases, VimSession};
use crate::ext_overlay::ExtensionRuntimeState;
use crate::index_cache::{IndexCacheConfig, IndexCacheState};
use crate::lifecycle::VaultStatsCache;
use crate::protocol::{
    AgentThread, AppSettingsSnapshot, CodeProjectSummary, LinkedDevice, NotificationItem,
    PlatformKind, RecentVault, RpcError, ShellEvent, SyncStateKind, SyncStatus, TabItem,
    UiLanguage,
};
use crate::security::{Moment, SecurityState};
use crate::study::own_habit_days_of;
use crate::tracking_fs::TrackingFs;
use crate::unwritten::UnwrittenNotes;
use crate::vault_ops::sync_vault_events_with_stats;
use crate::workspace_tools::{MAX_REPLACE_UNDO_BYTES, ReplaceUndo};

/// Host-supplied configuration for constructing an [`AppShell`].
#[derive(Clone)]
pub struct ShellConfig {
    pub platform: PlatformKind,
    pub language: UiLanguage,
    pub vault_path: Option<String>,
    pub backups_folder: Option<String>,
    /// Base directory under which localized offline documentation notebooks are stored
    /// (OS app-data directory on Tauri desktop/Android; defaults to `"/brulion-docs"` in WASM).
    pub docs_base_dir: Option<String>,
    /// Previously known recent user notebooks restored from host state (e.g. `shell-state.json`).
    pub recent_vaults: Vec<RecentVault>,
    pub time_zone: TimeZone,
    pub projects: Vec<CodeProjectSummary>,
    pub lock_enabled: bool,
    pub lock_passphrase: Option<String>,
    pub auto_lock_minutes: u32,
    /// Directories searched for real Hunspell `.aff`/`.dic` dictionaries on desktop hosts.
    /// Empty on WASM, Android, and deterministic unit tests.
    pub spell_dictionary_dirs: Vec<String>,
    /// Persisted explicit user choice for app spell checking (`None` = auto default: enabled
    /// only when a real dictionary exists for at least one configured language).
    pub spell_enabled: Option<bool>,
    /// Persisted explicit spelling languages (`None` = default from UI language).
    pub spell_languages: Option<Vec<String>>,
    /// Keep the index cache of each notebook in its device state folder
    /// (`<device state>/index-cache.bin`): an open then parses only the notes that changed since
    /// the cache was written, and the host drives the writes off the RPC path
    /// ([`AppShell::index_cache_step`], [`AppShell::save_index_cache`]). `None` (the default)
    /// keeps none and reads none: the browser build and tests.
    pub index_cache: Option<IndexCacheConfig>,
    /// The threads that read, decode and parse the notes when a notebook opens
    /// (`brulion_notebook::IndexLoader`, docs/PERFORMANCE.md "Cold start on worker threads"):
    /// the open waits for them (`IndexLoader::finish`) while this thread merges what they
    /// prepared, and the full-text documents they prepare are adopted with the notes, so
    /// [`AppShell::warm_search_index`] has nothing left. The default has none: everything runs
    /// on the thread that opens the notebook (the browser build, tests).
    pub index_load_workers: WorkerPool,
    /// The host's data folder for the device state of its notebooks (version history, the local
    /// store, the App Lock's file, the index cache): `<app data>/vaults/<vault id>`, the folder
    /// `brulion-cli` uses for the same notebook, so the two share it. A notebook's own
    /// `.brulion/state` — where earlier versions kept it — is moved there when the notebook is
    /// opened. `None` (the default) keeps the state in that `.brulion/state`: the browser build,
    /// whose notebook lives in memory, and tests.
    pub device_state: Option<DeviceStateConfig>,
}

impl fmt::Debug for ShellConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ShellConfig")
            .field("platform", &self.platform)
            .field("language", &self.language)
            .field("vault_path", &self.vault_path)
            .field("backups_folder", &self.backups_folder)
            .field("docs_base_dir", &self.docs_base_dir)
            .field("recent_vaults", &self.recent_vaults.len())
            .field("projects", &self.projects.len())
            .field("lock_enabled", &self.lock_enabled)
            .field(
                "lock_passphrase",
                &self.lock_passphrase.as_ref().map(|_| "[REDACTED]"),
            )
            .field("auto_lock_minutes", &self.auto_lock_minutes)
            .field("spell_dictionary_dirs", &self.spell_dictionary_dirs.len())
            .field("spell_enabled", &self.spell_enabled)
            .field("spell_languages", &self.spell_languages)
            .field("index_cache", &self.index_cache)
            .field("index_load_workers", &self.index_load_workers)
            .field("device_state", &self.device_state)
            .finish()
    }
}

impl Default for ShellConfig {
    fn default() -> Self {
        Self {
            platform: PlatformKind::Linux,
            language: UiLanguage::Pl,
            vault_path: None,
            backups_folder: None,
            docs_base_dir: None,
            recent_vaults: Vec::new(),
            time_zone: TimeZone::UTC,
            projects: Vec::new(),
            lock_enabled: true,
            lock_passphrase: None,
            auto_lock_minutes: 15,
            spell_dictionary_dirs: Vec::new(),
            spell_enabled: None,
            spell_languages: None,
            index_cache: None,
            index_load_workers: WorkerPool::default(),
            device_state: None,
        }
    }
}

/// Bridges `brulion_host::Clock` to `brulion_vault::VaultClock` with an explicit time zone.
pub(super) struct HostVaultClock {
    clock: Arc<dyn Clock>,
    time_zone: TimeZone,
}

impl VaultClock for HostVaultClock {
    fn now_ms(&self) -> i64 {
        self.clock.now_utc_ms()
    }

    fn time_zone(&self) -> TimeZone {
        self.time_zone.clone()
    }
}

/// A zone for the log: its IANA name, else its offset now (an unnamed POSIX or fixed zone).
pub(super) fn zone_label(zone: &TimeZone, now: jiff::Timestamp) -> String {
    match zone.iana_name() {
        Some(name) => name.to_owned(),
        None => format!("unnamed {}", zone.to_offset(now)),
    }
}

pub(super) struct OpenVault {
    vault: Vault,
    index: VaultIndex,
    stats_cache: VaultStatsCache,
    name: String,
    favorites: HashSet<String>,
    /// How the index was loaded when the notebook was opened (or last reloaded).
    index_load: LoaderStats,
    /// The keeper of the notebook's index cache file (`ShellConfig::index_cache`).
    index_cache: Option<IndexCacheState>,
    /// The vault reported that a sync or another program changed an agents' thread
    /// (`.brulion/chats/`, `AI/`): the threads are read again once the request is done
    /// (`AppShell::follow_changed_agent_threads`).
    threads_changed: bool,
    /// The full-text index of the notebook's attachments, made by the first search that looks
    /// at them (`crate::attachment_search`).
    attachments: Option<AttachmentTextSearch>,
    /// The saves of the vault's device store (`crate::device_store`).
    store_saves: DeviceStoreSaves,
}

/// Where the cache of the attachments' text of `vault` is kept: a folder of its device state
/// folder — `None` when that folder is in the notebook itself (its own `.brulion/state`), where
/// the cache must not go: it is then kept in memory.
pub(super) fn attachment_cache_dir(vault: &Vault) -> Option<String> {
    let state = vault.device_state_path().trim_end_matches('/');
    let notebook = format!("{}/", vault.root_path().trim_end_matches('/'));
    (!state.is_empty() && !format!("{state}/").starts_with(&notebook))
        .then(|| format!("{state}/{ATTACHMENT_CACHE_FOLDER}"))
}

impl OpenVault {
    fn sync_events(&mut self) {
        if sync_vault_events_with_stats(&mut self.vault, &mut self.index, &mut self.stats_cache) {
            self.threads_changed = true;
        }
    }

    /// [`Self::sync_events`] after the notes `paths` were deleted or given other names.
    fn sync_notes_gone(&mut self, fs: &dyn VaultFs, paths: &[String]) {
        own_habit_days_of(fs, &mut self.vault, &self.index, paths);
        self.sync_events();
    }
}

/// Pure-Rust unified application shell shared by Tauri v2 (`src-tauri`) and WebAssembly
/// (`brulion-wasm`). All file access goes through [`VaultFs`] and all wall-clock queries go
/// through [`Clock`].
pub struct AppShell {
    fs_tracker: Arc<TrackingFs>,
    fs: Arc<dyn VaultFs>,
    clock: Arc<dyn Clock>,
    platform: PlatformKind,
    time_zone: TimeZone,
    backups_folder: Option<String>,
    docs_base_dir: String,
    previous_user_vault: Option<String>,
    settings: AppSettingsSnapshot,
    open: Option<OpenVault>,
    /// What the stores of notebooks loaded again or closed could not write (`crate::device_store`).
    parked_stores: ParkedStores,
    recent_vaults: Vec<RecentVault>,
    sessions: HashMap<String, PageEditorSession>,
    /// What the journal days without a note start with (`crate::unwritten`).
    unwritten: UnwrittenNotes,
    /// What `replace.undo` puts back; kept over a reload of the same notebook.
    replace_undo: Option<ReplaceUndo>,
    /// How many bytes of notes `replace_undo` may hold ([`MAX_REPLACE_UNDO_BYTES`]).
    replace_undo_limit: usize,
    /// Of every notebook opened: a board keeps its work over a switch.
    drawing_bases: DrawingBases,
    tabs: Vec<TabItem>,
    active_tab_id: String,
    recent_command_ids: Vec<String>,
    sync_status: SyncStatus,
    /// The files the conflict copies counted last belong to.
    conflict_originals: HashSet<String>,
    agent_threads: Vec<AgentThread>,
    /// Each thread's file in `.brulion/chats/` and what it held when last read or written, by
    /// the thread's id (`crate::agent_threads`).
    agent_thread_files: HashMap<String, ThreadFile>,
    linked_devices: Vec<LinkedDevice>,
    extension_enabled: HashMap<String, bool>,
    ext_runtime: ExtensionRuntimeState,
    device_plugin_profile: crate::plugin_profiles::DevicePluginProfileState,
    session_plugin_profile: crate::plugin_profiles::SessionPluginProfileState,
    restricted_mode: bool,
    projects: Vec<CodeProjectSummary>,
    security: SecurityState,
    vim_session: VimSession,
    /// Mirrors `VimSession`'s internal encrypted-text flag so lock handlers can also clear an
    /// active Ex/search command line (which `brulion_vim::Engine::forget_text` leaves behind).
    vim_holds_encrypted_text: bool,
    /// Whether `vim_session` currently has an active Ex/search command line (`:`, `/`, `?`).
    vim_command_line_active: bool,
    spell: crate::spell_writing::SpellState,
    active_theme_path: Option<String>,
    ext_question_serial: u64,
    /// The command of a WASM extension that waits for an answer; the next one takes its place.
    ext_waiting_command: Option<crate::ext_command::PendingCommand>,
    active_theme_layer: Option<ThemeLayer>,
    runtime_notifications: Vec<NotificationItem>,
    read_notification_ids: HashSet<String>,
    events: Vec<ShellEvent>,
    id_counter: u64,
    state_revision: u64,
    index_cache: Option<IndexCacheConfig>,
    index_load_workers: WorkerPool,
    device_state: Option<DeviceStateConfig>,
    /// Cumulative number of `brulion_stats::count_markdown` invocations performed by
    /// `stats.summary` across the shell's lifetime (used by tests/diagnostics to verify
    /// incremental vault statistics never recount unchanged notes).
    stats_markdown_count_calls: u64,
}

impl fmt::Debug for AppShell {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AppShell")
            .field("platform", &self.platform)
            .field("language", &self.settings.language)
            .field("vault_open", &self.open.is_some())
            .field("tabs", &self.tabs.len())
            .field("pending_events", &self.events.len())
            .finish_non_exhaustive()
    }
}

impl AppShell {
    /// Construct a new [`AppShell`] operating exclusively through `fs` and `clock`.
    /// If `config.vault_path` is set and points to an existing directory in `fs`, it is opened
    /// immediately (discarding initial startup events so callers receive a clean queue).
    pub fn new(fs: Arc<dyn VaultFs>, clock: Arc<dyn Clock>, config: ShellConfig) -> Self {
        let settings = AppSettingsSnapshot {
            language: config.language,
            ..AppSettingsSnapshot::default()
        };
        let default_tab = default_journal_tab(config.language);
        let active_tab_id = default_tab.id.clone();
        let mono_now = i64::try_from(clock.monotonic_ms()).unwrap_or(i64::MAX);
        let mut security = SecurityState::new(
            mono_now,
            config.lock_enabled,
            config.lock_passphrase.as_deref(),
            config.auto_lock_minutes,
        );
        // (Nothing is open yet: only the time set, which the default settings carry too.)
        let started = Moment {
            mono: mono_now,
            wall: clock.now_utc_ms(),
        };
        let _ =
            security.set_secrets_timeout_minutes(settings.encryption_key_timeout_minutes, started);

        let docs_base_dir = config
            .docs_base_dir
            .as_deref()
            .and_then(|raw| clean_root_path(raw).ok())
            .unwrap_or_else(|| DEFAULT_DOCS_BASE_DIR.to_string());

        let spell_dirs: Vec<std::path::PathBuf> = config
            .spell_dictionary_dirs
            .iter()
            .filter(|d| !d.trim().is_empty())
            .map(std::path::PathBuf::from)
            .collect();
        let spell = crate::spell_writing::SpellState::from_config(
            &spell_dirs,
            config.language,
            config.spell_enabled,
            config.spell_languages,
        );

        let fs_tracker = Arc::new(TrackingFs::new(fs));
        let tracked_fs: Arc<dyn VaultFs> = Arc::clone(&fs_tracker) as Arc<dyn VaultFs>;

        let mut shell = Self {
            fs_tracker,
            fs: tracked_fs,
            clock,
            platform: config.platform,
            time_zone: config.time_zone,
            backups_folder: config.backups_folder,
            docs_base_dir,
            previous_user_vault: None,
            settings,
            open: None,
            parked_stores: ParkedStores::default(),
            recent_vaults: Vec::new(),
            sessions: HashMap::new(),
            unwritten: UnwrittenNotes::default(),
            replace_undo: None,
            replace_undo_limit: MAX_REPLACE_UNDO_BYTES,
            drawing_bases: DrawingBases::default(),
            tabs: vec![default_tab],
            active_tab_id,
            recent_command_ids: Vec::new(),
            conflict_originals: HashSet::new(),
            sync_status: SyncStatus {
                state: SyncStateKind::Local,
                last_synced_at: String::new(),
                conflict_count: 0,
                provider: "Local".to_string(),
            },
            agent_threads: Vec::new(),
            agent_thread_files: HashMap::new(),
            linked_devices: Vec::new(),
            extension_enabled: HashMap::new(),
            ext_runtime: ExtensionRuntimeState::new(),
            device_plugin_profile: crate::plugin_profiles::DevicePluginProfileState::default(),
            session_plugin_profile: crate::plugin_profiles::SessionPluginProfileState::default(),
            restricted_mode: false,
            projects: config.projects,
            security,
            vim_session: VimSession::new(),
            vim_holds_encrypted_text: false,
            vim_command_line_active: false,
            spell,
            active_theme_path: None,
            ext_question_serial: 0,
            ext_waiting_command: None,
            active_theme_layer: None,
            runtime_notifications: Vec::new(),
            read_notification_ids: HashSet::new(),
            events: Vec::new(),
            id_counter: 1,
            state_revision: 0,
            index_cache: config.index_cache,
            index_load_workers: config.index_load_workers,
            device_state: config.device_state,
            stats_markdown_count_calls: 0,
        };

        shell.sync_translator();
        shell.set_recent_vaults(config.recent_vaults);

        if let Some(path) = config.vault_path.as_deref()
            && !path.trim().is_empty()
            && shell.open_vault(path).is_ok()
        {
            shell.events.clear();
        }
        shell
    }

    /// Sets `tr!`'s translator — one for the whole process — to the interface's language
    /// (`brulion-tr`'s built-in catalog; none for English), so the texts Rust makes outside this
    /// shell's own tables, on any thread (an import's errors and warnings), are in the language
    /// shown. Called when the shell starts, when its settings are restored and when
    /// `settings.set` changes the language; `app.bootstrap` and every notebook mounted (opened,
    /// switched to, created, loaded again) set it again, so a page that reloads or a notebook
    /// that changes never keeps a translator something else in the process left.
    pub(super) fn sync_translator(&self) {
        brulion_tr::set_translator(brulion_tr::catalog_translator(ui_language_tag(
            self.settings.language,
        )));
    }

    /// Monotonic revision counter covering BOTH filesystem mutations (via [`TrackingFs`]) AND
    /// in-memory shell settings/extension/spell overrides. Hosts (Browser WASM snapshot
    /// persistence, etc.) use this to know reliably whether any state changed without maintaining
    /// fragile RPC method allowlists.
    pub fn persistence_revision(&self) -> u64 {
        self.fs_tracker
            .revision()
            .saturating_add(self.state_revision)
    }

    /// Drain all absolute paths written, renamed, or deleted through this shell's [`VaultFs`]
    /// since the previous call (used by native file watchers to ignore self-originated writes
    /// structurally across every RPC method).
    pub fn drain_written_paths(&self) -> Vec<String> {
        self.fs_tracker.drain_written_paths()
    }

    /// Whether [`Self::drain_written_paths`] left paths out since the previous call of this: a
    /// request wrote more files than it keeps.
    pub fn take_written_paths_lost(&self) -> bool {
        self.fs_tracker.take_paths_lost()
    }

    pub(super) fn bump_state_revision(&mut self) {
        self.state_revision = self.state_revision.wrapping_add(1);
    }

    /// Normalized root path of the currently open vault (if any).
    pub fn active_vault_path(&self) -> Option<&str> {
        self.open.as_ref().map(|open| open.vault.root_path())
    }

    /// Local wall-clock time zone used by the shell and index.
    pub fn time_zone(&self) -> &TimeZone {
        &self.time_zone
    }

    /// Follows a change of the local time zone (a laptop that travelled, a changed system
    /// setting): the shell, the open notebook's index (whose zone reminders, journal days and
    /// task clocks are read in) and the vault's clock (trash stamps, History) take `zone`.
    /// Reminders are wall-clock times read through the index's zone when asked for, so they
    /// follow at once. Returns whether the zone changed; an equal zone (the same name and rules,
    /// unnamed POSIX and fixed-offset zones compared by their rules) changes nothing.
    ///
    /// Notes already indexed keep the `:LOGBOOK:` clock durations of the zone they were parsed
    /// in until they change; the index cache keeps the identity of that zone, so the next start
    /// in the new zone parses them again.
    pub fn set_time_zone(&mut self, zone: TimeZone) -> bool {
        if zone == self.time_zone {
            return false;
        }
        let now = jiff::Timestamp::from_millisecond(self.clock.now_utc_ms())
            .unwrap_or(jiff::Timestamp::UNIX_EPOCH);
        log::info!(
            "local time zone changed: {} -> {}",
            zone_label(&self.time_zone, now),
            zone_label(&zone, now)
        );
        self.time_zone = zone.clone();
        if let Some(open) = self.open.as_mut() {
            open.index.set_time_zone(zone.clone());
            open.vault.set_clock(Arc::new(HostVaultClock {
                clock: Arc::clone(&self.clock),
                time_zone: zone,
            }));
        }
        true
    }

    /// Drain all queued reactive [`ShellEvent`]s emitted since the previous call.
    pub fn drain_events(&mut self) -> Vec<ShellEvent> {
        std::mem::take(&mut self.events)
    }

    /// Refuses a write made for the notebook `wanted` while another one is open (`None`: the caller
    /// named none).
    pub(super) fn require_notebook(&self, wanted: Option<&str>) -> Result<(), RpcError> {
        let Some(wanted) = wanted else {
            return Ok(());
        };
        let open = self.open.as_ref().ok_or_else(RpcError::vault_not_open)?;
        if same_root_path(open.vault.root_path(), wanted) {
            Ok(())
        } else {
            Err(RpcError::other_vault())
        }
    }

    // ---- Support helpers ------------------------------------------------------------------------

    pub(super) fn require_vault(&self) -> Result<&OpenVault, RpcError> {
        self.open.as_ref().ok_or_else(RpcError::vault_not_open)
    }

    /// The moment and the language a day's starting text is filled in for (`crate::unwritten`).
    pub(super) fn now_and_locale(&self) -> (Now, UiLocale) {
        (
            Now::new(self.clock.now_local(), self.time_zone.clone()),
            self.settings.language.to_dates_locale(),
        )
    }

    pub(super) fn emit(&mut self, event: ShellEvent) {
        self.events.push(event);
    }

    /// What is encrypted now is not kept readable for an undo of the last replace.
    pub(super) fn forget_replaced_text(&mut self, page_id: &str) {
        if let Some(undo) = self.replace_undo.as_mut() {
            undo.forget(page_id);
            if undo.is_empty() {
                self.replace_undo = None;
            }
        }
    }

    pub(super) fn next_id(&mut self, prefix: &str) -> String {
        self.id_counter += 1;
        format!("{prefix}-{}", self.id_counter)
    }

    /// Generates a restart-safe, cross-device collision-free identifier combining UTC
    /// milliseconds, a monotonic counter, and 8 CSPRNG bytes.
    pub(super) fn fresh_unique_id(clock: &dyn Clock, counter: &mut u64, prefix: &str) -> String {
        *counter = counter.wrapping_add(1);
        let ts = u64::try_from(clock.now_utc_ms()).unwrap_or(0);
        let mut rand = [0u8; 8];
        brulion_crypto::system_random(&mut rand);
        let mut hex = String::with_capacity(16);
        for b in rand {
            use std::fmt::Write as _;
            let _ = write!(&mut hex, "{b:02x}");
        }
        format!("{prefix}-{ts:x}-{}-{hex}", *counter)
    }

    /// Generates a restart-safe, cross-device collision-free identifier combining UTC
    /// milliseconds, the monotonic session counter, and 8 CSPRNG bytes.
    pub(super) fn next_unique_id(&mut self, prefix: &str) -> String {
        Self::fresh_unique_id(self.clock.as_ref(), &mut self.id_counter, prefix)
    }

    pub(super) fn next_thread_id(&mut self) -> String {
        loop {
            let candidate = self.next_unique_id("thread");
            if !self.agent_threads.iter().any(|t| t.id == candidate)
                && !self.agent_thread_files.contains_key(&candidate)
            {
                return candidate;
            }
        }
    }

    pub(super) fn next_message_id(&mut self) -> String {
        loop {
            let candidate = self.next_unique_id("msg");
            let collides = self
                .agent_threads
                .iter()
                .any(|t| t.messages.iter().any(|m| m.id == candidate));
            if !collides {
                return candidate;
            }
        }
    }
}
