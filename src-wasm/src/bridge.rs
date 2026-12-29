//! Platform-neutral [`BrowserShell`] bridge wrapping [`brulion_app_shell::AppShell`] over
//! [`brulion_vault::MemFs`] and [`BrowserClock`].
//!
//! Compiles and is tested on BOTH native targets (`cargo test`) and `wasm32-unknown-unknown`.

use std::collections::BTreeMap;
use std::sync::Arc;

use brulion_app_shell::{
    AppSettingsSnapshot, AppShell, DEFAULT_DOCS_BASE_DIR, PlatformKind, RecentVault, RpcError,
    ShellConfig, VaultDeleteResult, VaultDocsResult, VaultStatus, is_docs_vault_path,
};
use brulion_host::Clock;
use brulion_sync::syncengine::is_syncable_path;
use brulion_vault::{MemFs, VaultFs};
use serde::{Deserialize, Serialize};

use crate::clock::BrowserClock;
use crate::demo::{DEFAULT_BACKUPS_FOLDER, DEFAULT_VAULT_PATH, parse_language, seed_demo_vault};

/// Current schema version of [`VaultSnapshot`].
pub const SNAPSHOT_VERSION: u32 = 1;

/// Encoded file payload inside [`VaultSnapshot`].
///
/// UTF-8 text files (Markdown notes, JSON configs) are stored directly as plain strings for
/// readability and compact IndexedDB/OPFS storage; non-UTF-8 binary blobs (images, archives)
/// fall back to RFC 4648 base64.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "encoding", content = "data", rename_all = "lowercase")]
pub enum SnapshotEntry {
    Utf8(String),
    Base64(String),
}

/// Metadata entry for a syncable file in the active browser vault (`MemFs`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VaultFileEntry {
    pub path: String,
    pub size: u64,
    pub mtime: i64,
}

/// Complete JSON-serializable snapshot of the in-memory browser notebooks (`MemFs`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VaultSnapshot {
    pub version: u32,
    pub vault_path: String,
    pub files: BTreeMap<String, SnapshotEntry>,
    /// Additional user notebooks stored in `MemFs` (excluding `vault_path` and offline docs),
    /// preserved across browser reloads.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub extra_vaults: BTreeMap<String, BTreeMap<String, SnapshotEntry>>,
    /// Persisted backup archives from [`DEFAULT_BACKUPS_FOLDER`] so browser WASM backups survive
    /// page reload.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub backups: BTreeMap<String, SnapshotEntry>,
    /// Persisted recent user notebooks list (display names, paths, last-opened timestamps).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub recent_vaults: Vec<RecentVault>,
    /// Persisted application settings (theme, surfaces, accent, UI language, editor/layout prefs).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub settings: Option<AppSettingsSnapshot>,
    /// Persisted explicit user toggle for app spell checking (`None` = auto default).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spell_enabled: Option<bool>,
    /// Persisted explicit spelling languages (`None` = UI default).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spell_languages: Option<Vec<String>>,
    /// Persisted per-extension enabled/disabled overrides (built-ins and custom vault plugins).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub extension_enabled: BTreeMap<String, bool>,
}

/// Stateful browser shell wrapping [`AppShell`] over an in-memory [`MemFs`] and [`BrowserClock`].
#[derive(Debug)]
pub struct BrowserShell {
    fs: MemFs,
    clock: Arc<BrowserClock>,
    shell: AppShell,
    initial_language: brulion_app_shell::UiLanguage,
    vault_path: String,
    /// Last mounted non-documentation user vault path so closing a vault or closing Docs never
    /// exports an empty snapshot that wipes IndexedDB storage.
    last_user_vault_path: String,
}

impl BrowserShell {
    /// Create a new [`BrowserShell`] seeded with a localized demo notebook at `/brulion-web`.
    pub fn new_demo(language: &str) -> Self {
        Self::new_demo_with_clock(language, Arc::new(BrowserClock::new()))
    }

    /// Fallible constructor used by the `wasm-bindgen` entrypoint, verifying that the seeded
    /// demo vault mounted cleanly.
    pub fn try_new_demo(language: &str) -> Result<Self, String> {
        let mut browser = Self::new_demo(language);
        let status_json = browser.rpc_json("vault.status", "{}")?;
        let status: VaultStatus = serde_json::from_str(&status_json)
            .map_err(|err| format!("Failed to inspect mounted browser vault: {err}"))?;
        if !status.open {
            return Err(format!(
                "Browser demo vault failed to mount at {}",
                browser.vault_path
            ));
        }
        Ok(browser)
    }

    /// Create a seeded demo [`BrowserShell`] with an injected [`BrowserClock`] (for deterministic
    /// native integration tests).
    pub fn new_demo_with_clock(language: &str, clock: Arc<BrowserClock>) -> Self {
        let lang = parse_language(Some(language));
        let fs = MemFs::with_clock_ns(clock_now_ns(&clock));
        let today = clock.now_local().date();
        seed_demo_vault(&fs, DEFAULT_VAULT_PATH, today, lang);
        Self::from_parts(fs, clock, lang, DEFAULT_VAULT_PATH.to_string())
    }

    /// Create an empty [`BrowserShell`] mounted at `/brulion-web` (useful before calling
    /// [`Self::import_snapshot_json`] on page reload).
    pub fn new_empty(language: &str, clock: Arc<BrowserClock>) -> Self {
        let lang = parse_language(Some(language));
        let fs = MemFs::with_clock_ns(clock_now_ns(&clock));
        fs.mkdir_p(DEFAULT_VAULT_PATH);
        Self::from_parts(fs, clock, lang, DEFAULT_VAULT_PATH.to_string())
    }

    fn from_parts(
        fs: MemFs,
        clock: Arc<BrowserClock>,
        language: brulion_app_shell::UiLanguage,
        vault_path: String,
    ) -> Self {
        let host_clock: Arc<dyn Clock> = clock.clone();
        let config = ShellConfig {
            platform: PlatformKind::Web,
            language,
            vault_path: Some(vault_path.clone()),
            backups_folder: Some(DEFAULT_BACKUPS_FOLDER.to_string()),
            time_zone: clock.time_zone(),
            projects: Vec::new(),
            lock_enabled: false,
            ..ShellConfig::default()
        };
        let shell = AppShell::new(Arc::new(fs.clone()), host_clock, config);
        let last_user_vault_path = if is_docs_vault_path(DEFAULT_DOCS_BASE_DIR, &vault_path) {
            String::new()
        } else {
            vault_path.clone()
        };
        Self {
            fs,
            clock,
            shell,
            initial_language: language,
            vault_path,
            last_user_vault_path,
        }
    }

    /// Opt-in harness hook: pin the shell's clock to a fixed UTC timestamp (ms) and optional IANA
    /// time zone or fixed UTC offset (`+HH:MM` / `-HH:MM`), or pass `None` to restore the live
    /// browser wall clock and time zone. Rejects invalid inputs without modifying clock state.
    pub fn set_fixed_clock_utc_ms(
        &mut self,
        utc_ms: Option<i64>,
        tz_spec: Option<&str>,
    ) -> Result<(), String> {
        self.clock.set_fixed_utc_ms(utc_ms, tz_spec)?;
        self.sync_host();
        Ok(())
    }

    /// JS-ergonomic `f64` wrapper around [`Self::set_fixed_clock_utc_ms`] for `wasm-bindgen`.
    pub fn set_fixed_clock_utc_ms_f64(
        &mut self,
        utc_ms: Option<f64>,
        tz_spec: Option<&str>,
    ) -> Result<(), String> {
        self.clock.set_fixed_utc_ms_f64(utc_ms, tz_spec)?;
        self.sync_host();
        Ok(())
    }

    /// Monotonic revision covering all filesystem writes AND in-memory settings/extension/spell
    /// mutations performed through [`AppShell`]. Used by browser persistence to detect dirty state
    /// reliably without relying on manual RPC method allowlists.
    pub fn persistence_revision(&self) -> u64 {
        self.shell.persistence_revision()
    }

    /// Active virtual vault root path inside `MemFs` (defaults to `/brulion-web`).
    pub fn vault_path(&self) -> &str {
        &self.vault_path
    }

    /// Access the underlying in-memory filesystem (e.g. for inspecting written files in tests).
    pub fn fs(&self) -> &MemFs {
        &self.fs
    }

    /// Access the clock backing this shell.
    pub fn clock(&self) -> &Arc<BrowserClock> {
        &self.clock
    }

    /// The local time zone the shell and its index read wall-clock times in.
    pub fn time_zone(&self) -> &jiff::tz::TimeZone {
        self.shell.time_zone()
    }

    /// Brings the host state the shell reads into step with the browser before a request: the
    /// in-memory filesystem's clock, and the local time zone — a tab left open across an OS
    /// time-zone switch (or, on the offset fallback, a daylight-saving change) takes the new zone
    /// ([`AppShell::set_time_zone`]: reminders and journal days at once, `:LOGBOOK:` clocks of a
    /// note when it is next indexed). Returns whether the zone changed.
    fn sync_host(&mut self) -> bool {
        self.fs.sync_clock_ns(clock_now_ns(&self.clock));
        self.shell.set_time_zone(self.clock.time_zone())
    }

    /// Dispatch a JSON-RPC request (`method`, raw JSON `params_json`) through [`AppShell`] and
    /// return the serialized JSON result, preserving structured [`RpcError`] (`code` + `message`).
    pub fn rpc_json_structured(
        &mut self,
        method: &str,
        params_json: &str,
    ) -> Result<String, RpcError> {
        self.sync_host();
        let was_in_docs = self.shell.is_in_docs_vault();
        let response = self.shell.handle_rpc_json(method, params_json)?;
        match method {
            "vault.open" | "vault.create" => {
                if let Ok(status) = serde_json::from_str::<VaultStatus>(&response)
                    && status.open
                    && !status.path.is_empty()
                    && status.is_docs_vault != Some(true)
                {
                    self.vault_path = status.path.clone();
                    self.last_user_vault_path = status.path;
                }
            }
            "vault.close" => {
                if !was_in_docs && !self.vault_path.is_empty() {
                    self.last_user_vault_path = self.vault_path.clone();
                }
                self.vault_path.clear();
            }
            "vault.delete" => {
                if let Ok(res) = serde_json::from_str::<VaultDeleteResult>(&response) {
                    if !res.deleted_path.is_empty() && res.deleted_path == self.last_user_vault_path
                    {
                        self.last_user_vault_path.clear();
                    }
                    if res.status.open
                        && !res.status.path.is_empty()
                        && res.status.is_docs_vault != Some(true)
                    {
                        self.vault_path = res.status.path.clone();
                        self.last_user_vault_path = res.status.path;
                    } else if !res.status.open {
                        self.vault_path.clear();
                    }
                    if !self.last_user_vault_path.is_empty()
                        && !self
                            .fs
                            .metadata(&self.last_user_vault_path)
                            .is_some_and(|m| m.is_dir())
                    {
                        self.last_user_vault_path.clear();
                    }
                }
            }
            "vault.openDocs" => {
                if let Ok(res) = serde_json::from_str::<VaultDocsResult>(&response)
                    && !res.is_docs_vault
                    && res.status.open
                    && !res.status.path.is_empty()
                {
                    self.vault_path = res.status.path.clone();
                    self.last_user_vault_path = res.status.path;
                }
            }
            _ => {}
        }
        Ok(response)
    }

    /// Dispatch a JSON-RPC request (`method`, raw JSON `params_json`) through [`AppShell`] and
    /// return the serialized JSON result (or a structured JSON `{"code","message"}` error string).
    pub fn rpc_json(&mut self, method: &str, params_json: &str) -> Result<String, String> {
        self.rpc_json_structured(method, params_json)
            .map_err(|err| serde_json::to_string(&err).unwrap_or_else(|_| err.to_string()))
    }

    /// Drain all queued [`brulion_app_shell::ShellEvent`]s emitted since the previous drain and
    /// serialize each one to a JSON string matching `web/src/rpc/protocol.ts`.
    pub fn drain_events_json(&mut self) -> Vec<String> {
        self.shell
            .drain_events()
            .into_iter()
            .filter_map(|ev| serde_json::to_string(&ev).ok())
            .collect()
    }

    /// Read the raw ZIP archive bytes of a backup stored inside [`DEFAULT_BACKUPS_FOLDER`].
    pub fn read_backup_bytes(&self, backup_name: &str) -> Result<Vec<u8>, String> {
        validate_backup_name(backup_name)?;
        let full_path = join_abs(DEFAULT_BACKUPS_FOLDER, backup_name);
        self.fs
            .file(&full_path)
            .ok_or_else(|| format!("Backup file not found: '{backup_name}'"))
    }

    fn active_user_vault_root(&self) -> Result<String, String> {
        if self.shell.is_in_docs_vault() {
            return Err("Cannot sync the read-only documentation notebook".to_string());
        }
        if self.vault_path.is_empty() {
            return Err("No vault is currently open".to_string());
        }
        Ok(self.vault_path.clone())
    }

    /// List all syncable files in the active user vault (`MemFs`) as a JSON array of
    /// [`VaultFileEntry`]. Ignores `.trash/`, `.git/`, `.brulion/state/`, and temp files using
    /// `brulion_sync::syncengine::is_syncable_path`.
    pub fn list_vault_files_json(&self) -> Result<String, String> {
        let root = self.active_user_vault_root()?;
        let mut entries = Vec::new();
        for rel in self.fs.files_below(&root) {
            if !is_syncable_path(&rel) {
                continue;
            }
            let full = join_abs(&root, &rel);
            let Some(meta) = self.fs.metadata(&full) else {
                continue;
            };
            if meta.is_dir() {
                continue;
            }
            let Some(target) = meta.target else {
                continue;
            };
            entries.push(VaultFileEntry {
                path: rel,
                size: u64::try_from(target.size).unwrap_or(0),
                mtime: target.mtime_ms,
            });
        }
        serde_json::to_string(&entries)
            .map_err(|err| format!("Failed to serialize vault file list: {err}"))
    }

    /// Read raw bytes of a syncable relative path inside the active user vault (`None` if absent).
    pub fn read_vault_file_bytes(&self, rel_path: &str) -> Result<Option<Vec<u8>>, String> {
        let root = self.active_user_vault_root()?;
        validate_sync_relative_path(rel_path)?;
        let full = join_abs(&root, rel_path);
        Ok(self.fs.file(&full))
    }

    /// Write raw bytes to an exact syncable relative path inside the active user vault, creating
    /// parent directories automatically. Call [`Self::reload_active_vault`] once after a batch of
    /// sync writes/deletions so `AppShell` re-indexes the vault and emits `vault.changed`.
    pub fn write_vault_file_bytes(&mut self, rel_path: &str, bytes: &[u8]) -> Result<(), String> {
        let root = self.active_user_vault_root()?;
        validate_sync_relative_path(rel_path)?;
        let full = join_abs(&root, rel_path);
        if self.fs.metadata(&full).is_some_and(|m| m.is_dir()) {
            return Err(format!(
                "Cannot overwrite directory with file: '{rel_path}'"
            ));
        }
        for (slash, _) in rel_path.match_indices('/') {
            let parent = join_abs(&root, &rel_path[..slash]);
            if self.fs.metadata(&parent).is_some_and(|m| !m.is_dir()) {
                return Err(format!(
                    "Cannot create parent directory '{}' because a file exists there",
                    &rel_path[..slash]
                ));
            }
        }
        self.fs.sync_clock_ns(clock_now_ns(&self.clock));
        if !self.fs.write_file(&full, bytes, None) {
            return Err(format!("Failed to write vault file: '{rel_path}'"));
        }
        Ok(())
    }

    /// Delete a syncable relative file from the active user vault. Returns `true` when a file was
    /// removed, `false` when it was already absent.
    pub fn delete_vault_file(&mut self, rel_path: &str) -> Result<bool, String> {
        let root = self.active_user_vault_root()?;
        validate_sync_relative_path(rel_path)?;
        let full = join_abs(&root, rel_path);
        let Some(meta) = self.fs.metadata(&full) else {
            return Ok(false);
        };
        if meta.is_dir() {
            return Err(format!("Cannot delete directory as file: '{rel_path}'"));
        }
        self.fs.sync_clock_ns(clock_now_ns(&self.clock));
        if !self.fs.remove_file(&full) {
            return Err(format!("Failed to delete vault file: '{rel_path}'"));
        }
        Ok(true)
    }

    /// Re-open the active user vault in [`AppShell`] after batch filesystem updates (such as
    /// browser WebDAV sync) so `VaultIndex`, sidebar tree, attachments, conflicts, and IndexedDB
    /// persistence all observe the updated files.
    pub fn reload_active_vault(&mut self) -> Result<(), String> {
        let root = self.active_user_vault_root()?;
        self.sync_host();
        self.shell
            .open_vault(&root)
            .map(|_| ())
            .map_err(|err| err.to_string())
    }

    /// Serialize every user notebook inside `MemFs` (the active user vault, any additional recent
    /// user notebooks excluding built-in offline docs, and backups under [`DEFAULT_BACKUPS_FOLDER`])
    /// into a JSON [`VaultSnapshot`] so the browser can persist them in IndexedDB, OPFS, or
    /// `localStorage`.
    pub fn export_snapshot_json(&self) -> Result<String, String> {
        let recent_vaults = self.current_recent_vaults();
        let is_existing_dir =
            |p: &str| !p.is_empty() && self.fs.metadata(p).is_some_and(|m| m.is_dir());
        let primary_path = if self.shell.is_in_docs_vault() {
            self.shell
                .previous_user_vault()
                .filter(|p| is_existing_dir(p))
                .map(str::to_owned)
                .or_else(|| {
                    is_existing_dir(&self.last_user_vault_path)
                        .then(|| self.last_user_vault_path.clone())
                })
                .or_else(|| {
                    recent_vaults
                        .iter()
                        .find(|v| {
                            !is_docs_vault_path(DEFAULT_DOCS_BASE_DIR, &v.path)
                                && is_existing_dir(&v.path)
                        })
                        .map(|v| v.path.clone())
                })
                .unwrap_or_else(|| self.vault_path.clone())
        } else if is_existing_dir(&self.vault_path) {
            self.vault_path.clone()
        } else if is_existing_dir(&self.last_user_vault_path) {
            self.last_user_vault_path.clone()
        } else {
            recent_vaults
                .iter()
                .find(|v| {
                    !v.path.is_empty()
                        && !is_docs_vault_path(DEFAULT_DOCS_BASE_DIR, &v.path)
                        && self.fs.metadata(&v.path).is_some_and(|m| m.is_dir())
                })
                .map(|v| v.path.clone())
                .unwrap_or_default()
        };

        let files = if primary_path.is_empty() {
            BTreeMap::new()
        } else {
            self.collect_vault_files(&primary_path)
        };

        let mut extra_vaults = BTreeMap::new();
        for entry in &recent_vaults {
            if entry.path.is_empty()
                || entry.path == primary_path
                || is_docs_vault_path(DEFAULT_DOCS_BASE_DIR, &entry.path)
            {
                continue;
            }
            if self.fs.metadata(&entry.path).is_some_and(|m| m.is_dir()) {
                extra_vaults.insert(entry.path.clone(), self.collect_vault_files(&entry.path));
            }
        }
        let backups = self.collect_vault_files(DEFAULT_BACKUPS_FOLDER);

        let snapshot = VaultSnapshot {
            version: SNAPSHOT_VERSION,
            vault_path: primary_path,
            files,
            extra_vaults,
            backups,
            recent_vaults,
            settings: Some(self.shell.settings_snapshot()),
            spell_enabled: self.shell.spell_explicit_enabled(),
            spell_languages: self.shell.spell_explicit_languages(),
            extension_enabled: self.shell.extension_enabled_snapshot(),
        };
        serde_json::to_string(&snapshot)
            .map_err(|err| format!("Failed to serialize vault snapshot: {err}"))
    }

    fn collect_vault_files(&self, root: &str) -> BTreeMap<String, SnapshotEntry> {
        let mut files = BTreeMap::new();
        for rel in self.fs.files_below(root) {
            let full = join_abs(root, &rel);
            let Some(bytes) = self.fs.file(&full) else {
                continue;
            };
            let entry = match String::from_utf8(bytes) {
                Ok(text) => SnapshotEntry::Utf8(text),
                Err(err) => SnapshotEntry::Base64(base64_encode(err.as_bytes())),
            };
            files.insert(rel, entry);
        }
        files
    }

    fn current_recent_vaults(&self) -> Vec<RecentVault> {
        self.shell.recent_vaults().to_vec()
    }

    /// Restore a JSON [`VaultSnapshot`] produced by [`Self::export_snapshot_json`] into a fresh
    /// in-memory filesystem and [`AppShell`], guaranteeing complete backend state isolation across
    /// snapshots (no stale files, extra vaults, settings, unlocked `.mdenc` note keys, App Lock
    /// state, editor sessions/undo stacks, device store entries, spell/extension caches, or
    /// revision counts from a prior snapshot survive into the restored one).
    ///
    /// Validation and base64 decoding happen upfront so malformed input (invalid JSON, another
    /// [`SNAPSHOT_VERSION`], an unsafe path, a path that is both a file and a folder, invalid
    /// base64) leaves the existing vault untouched and emits no event. A restored snapshot emits
    /// `vault.changed` (`reason: "opened"`).
    pub fn import_snapshot_json(&mut self, json: &str) -> Result<(), String> {
        let snapshot: VaultSnapshot = serde_json::from_str(json)
            .map_err(|err| format!("Invalid vault snapshot JSON: {err}"))?;

        if snapshot.version != SNAPSHOT_VERSION {
            return Err(format!(
                "Unsupported vault snapshot version: {} (expected {SNAPSHOT_VERSION})",
                snapshot.version
            ));
        }

        let target_root = normalize_vault_root(&snapshot.vault_path, &self.vault_path)?;

        let decoded_files = decode_snapshot_files(snapshot.files)?;
        let decoded_backups = decode_snapshot_files(snapshot.backups)?;
        let mut decoded_extra: Vec<(String, DecodedFiles)> =
            Vec::with_capacity(snapshot.extra_vaults.len());
        for (extra_root_raw, extra_entries) in snapshot.extra_vaults {
            let extra_root = normalize_vault_root(&extra_root_raw, "")?;
            if extra_root == target_root || is_docs_vault_path(DEFAULT_DOCS_BASE_DIR, &extra_root) {
                continue;
            }
            decoded_extra.push((extra_root, decode_snapshot_files(extra_entries)?));
        }

        // Build a brand-new MemFs and AppShell before swapping `self`, so:
        // 1. Any failure leaves `self` untouched.
        // 2. Switching from snapshot A to snapshot B at the same vault path never leaks extra
        //    vaults, settings, device store entries, editor sessions, unlocked `.mdenc` keys,
        //    App Lock state, extension/spell caches, or revision counters.
        let new_fs = MemFs::with_clock_ns(clock_now_ns(&self.clock));
        if !new_fs.mkdir_p(&target_root) {
            return Err(format!("Failed to create vault directory: {target_root}"));
        }
        for (rel, bytes) in decoded_files {
            let full = join_abs(&target_root, &rel);
            if !new_fs.write_file(&full, &bytes, None) {
                return Err(format!("Failed to write restored file: {full}"));
            }
        }

        for (extra_root, extra_files) in decoded_extra {
            if !new_fs.mkdir_p(&extra_root) {
                return Err(format!(
                    "Failed to create extra vault directory: {extra_root}"
                ));
            }
            for (rel, bytes) in extra_files {
                let full = join_abs(&extra_root, &rel);
                if !new_fs.write_file(&full, &bytes, None) {
                    return Err(format!("Failed to write restored file: {full}"));
                }
            }
        }

        if !decoded_backups.is_empty() {
            if !new_fs.mkdir_p(DEFAULT_BACKUPS_FOLDER) {
                return Err(format!(
                    "Failed to create backups directory: {DEFAULT_BACKUPS_FOLDER}"
                ));
            }
            for (rel, bytes) in decoded_backups {
                let full = join_abs(DEFAULT_BACKUPS_FOLDER, &rel);
                if !new_fs.write_file(&full, &bytes, None) {
                    return Err(format!("Failed to write restored backup file: {full}"));
                }
            }
        }

        let target_language = snapshot
            .settings
            .as_ref()
            .map_or(self.initial_language, |s| s.language);
        let host_clock: Arc<dyn Clock> = self.clock.clone();
        let config = ShellConfig {
            platform: PlatformKind::Web,
            language: target_language,
            vault_path: None,
            backups_folder: Some(DEFAULT_BACKUPS_FOLDER.to_string()),
            time_zone: self.clock.time_zone(),
            projects: Vec::new(),
            lock_enabled: false,
            ..ShellConfig::default()
        };
        let mut new_shell = AppShell::new(Arc::new(new_fs.clone()), host_clock, config);
        new_shell.set_recent_vaults(snapshot.recent_vaults);

        if let Some(settings) = snapshot.settings
            && let Err(e) = new_shell.restore_settings_snapshot(settings)
        {
            let _ = self.shell.handle_rpc_json("app.bootstrap", "{}");
            return Err(format!("Failed to restore the saved settings: {e}"));
        }
        new_shell.restore_spell_preferences(snapshot.spell_enabled, snapshot.spell_languages);
        new_shell.restore_extension_enabled(snapshot.extension_enabled);

        if let Err(err) = new_shell.open_vault(&target_root) {
            let _ = self.shell.handle_rpc_json("app.bootstrap", "{}");
            return Err(err.to_string());
        }
        new_shell.lock_restored_notebook();

        self.fs = new_fs;
        self.shell = new_shell;
        self.vault_path = target_root.clone();
        self.last_user_vault_path = target_root;
        Ok(())
    }
}

type DecodedFiles = Vec<(String, Vec<u8>)>;

fn clock_now_ns(clock: &BrowserClock) -> i64 {
    clock.now_utc_ms().saturating_mul(1_000_000)
}

fn validate_backup_name(backup_name: &str) -> Result<(), String> {
    if backup_name.is_empty() {
        return Err("Backup name must not be empty".to_string());
    }
    if backup_name.contains('/')
        || backup_name.contains('\\')
        || backup_name.contains('\0')
        || backup_name.contains("..")
    {
        return Err(format!("Unsafe backup name: '{backup_name}'"));
    }
    if backup_name
        .strip_suffix(".zip")
        .is_none_or(|stem| stem.is_empty())
    {
        return Err(format!("Backup name must end with '.zip': '{backup_name}'"));
    }
    Ok(())
}

fn decode_snapshot_files(files: BTreeMap<String, SnapshotEntry>) -> Result<DecodedFiles, String> {
    let mut decoded_files: DecodedFiles = Vec::with_capacity(files.len());
    for rel in files.keys() {
        validate_relative_path(rel)?;
        // A path that is a file in one entry and a folder in another cannot be written; found
        // here, before anything is replaced, it leaves the vault as it was.
        for (slash, _) in rel.match_indices('/') {
            if files.contains_key(&rel[..slash]) {
                return Err(format!(
                    "Snapshot path '{}' is both a file and a folder of '{rel}'",
                    &rel[..slash]
                ));
            }
        }
    }
    for (rel, entry) in files {
        let bytes = match entry {
            SnapshotEntry::Utf8(text) => text.into_bytes(),
            SnapshotEntry::Base64(b64) => base64_decode(&b64)
                .map_err(|err| format!("Invalid base64 payload for '{rel}': {err}"))?,
        };
        decoded_files.push((rel, bytes));
    }
    Ok(decoded_files)
}

fn join_abs(root: &str, rel: &str) -> String {
    let base = root.trim_end_matches('/');
    if base.is_empty() {
        format!("/{rel}")
    } else {
        format!("{base}/{rel}")
    }
}

fn normalize_vault_root(candidate: &str, fallback: &str) -> Result<String, String> {
    let trimmed = candidate.trim().trim_end_matches('/');
    let chosen = if trimmed.is_empty() {
        fallback.trim().trim_end_matches('/')
    } else {
        trimmed
    };
    if chosen.is_empty() || chosen == "/" || !chosen.starts_with('/') {
        return Err(format!("Invalid snapshot vaultPath: '{candidate}'"));
    }
    if chosen.contains('\\') || chosen.contains('\0') {
        return Err(format!("Invalid characters in vaultPath: '{candidate}'"));
    }
    for segment in chosen.split('/').skip(1) {
        if segment.is_empty() || segment == "." || segment == ".." {
            return Err(format!("Invalid segment in vaultPath: '{candidate}'"));
        }
    }
    Ok(chosen.to_string())
}

fn validate_sync_relative_path(rel: &str) -> Result<(), String> {
    validate_relative_path(rel)?;
    if !is_syncable_path(rel) {
        return Err(format!("Path is not syncable: '{rel}'"));
    }
    Ok(())
}

fn validate_relative_path(rel: &str) -> Result<(), String> {
    if rel.is_empty() || rel.starts_with('/') || rel.ends_with('/') {
        return Err(format!("Invalid relative snapshot path: '{rel}'"));
    }
    if rel.contains('\\') || rel.contains('\0') {
        return Err(format!("Invalid characters in snapshot path: '{rel}'"));
    }
    for segment in rel.split('/') {
        if segment.is_empty() || segment == "." || segment == ".." {
            return Err(format!("Unsafe relative snapshot path: '{rel}'"));
        }
    }
    Ok(())
}

// ---- Self-contained RFC 4648 base64 codec (zero extra dependencies) -----------------------------

const BASE64_TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn base64_encode(input: &[u8]) -> String {
    if input.is_empty() {
        return String::new();
    }
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0];
        let b1 = chunk.get(1).copied().unwrap_or(0);
        let b2 = chunk.get(2).copied().unwrap_or(0);

        out.push(BASE64_TABLE[(b0 >> 2) as usize] as char);
        out.push(BASE64_TABLE[(((b0 & 0x03) << 4) | (b1 >> 4)) as usize] as char);
        if chunk.len() > 1 {
            out.push(BASE64_TABLE[(((b1 & 0x0f) << 2) | (b2 >> 6)) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(BASE64_TABLE[(b2 & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

fn base64_decode_char(byte: u8) -> Result<u8, String> {
    match byte {
        b'A'..=b'Z' => Ok(byte - b'A'),
        b'a'..=b'z' => Ok(byte - b'a' + 26),
        b'0'..=b'9' => Ok(byte - b'0' + 52),
        b'+' => Ok(62),
        b'/' => Ok(63),
        other => Err(format!("unexpected byte 0x{other:02x}")),
    }
}

fn base64_decode(input: &str) -> Result<Vec<u8>, String> {
    let cleaned: Vec<u8> = input.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if cleaned.is_empty() {
        return Ok(Vec::new());
    }
    if !cleaned.len().is_multiple_of(4) {
        return Err("base64 length must be a multiple of 4".to_string());
    }

    let mut out = Vec::with_capacity((cleaned.len() / 4) * 3);
    let total_chunks = cleaned.len() / 4;
    for (idx, chunk) in cleaned.as_chunks::<4>().0.iter().enumerate() {
        let is_last = idx + 1 == total_chunks;
        let c0 = chunk[0];
        let c1 = chunk[1];
        let c2 = chunk[2];
        let c3 = chunk[3];

        if c0 == b'=' || c1 == b'=' {
            return Err("unexpected padding in first two quartet positions".to_string());
        }
        if !is_last && (c2 == b'=' || c3 == b'=') {
            return Err("padding only allowed in final quartet".to_string());
        }
        if c2 == b'=' && c3 != b'=' {
            return Err("invalid base64 padding sequence".to_string());
        }

        let v0 = base64_decode_char(c0)?;
        let v1 = base64_decode_char(c1)?;
        out.push((v0 << 2) | (v1 >> 4));

        if c2 != b'=' {
            let v2 = base64_decode_char(c2)?;
            out.push((v1 << 4) | (v2 >> 2));
            if c3 != b'=' {
                let v3 = base64_decode_char(c3)?;
                out.push((v2 << 6) | v3);
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use brulion_app_shell::{
        AppSettingsSnapshot, BootstrapResult, ShellEvent, TabsState, ThemeMode, UiLanguage,
    };

    use super::{BrowserShell, SNAPSHOT_VERSION, VaultSnapshot, base64_decode, base64_encode};
    use crate::clock::BrowserClock;

    #[test]
    fn base64_round_trips_rfc4648_vectors_and_binary_bytes() {
        let vectors = [
            (b"".as_slice(), ""),
            (b"f".as_slice(), "Zg=="),
            (b"fo".as_slice(), "Zm8="),
            (b"foo".as_slice(), "Zm9v"),
            (b"foob".as_slice(), "Zm9vYg=="),
            (b"fooba".as_slice(), "Zm9vYmE="),
            (b"foobar".as_slice(), "Zm9vYmFy"),
        ];
        for (raw, expected) in vectors {
            assert_eq!(base64_encode(raw), expected);
            assert_eq!(base64_decode(expected).unwrap(), raw);
        }

        let binary: Vec<u8> = (0u8..=255u8).collect();
        let encoded = base64_encode(&binary);
        assert_eq!(base64_decode(&encoded).unwrap(), binary);

        assert!(base64_decode("abc").is_err());
        assert!(base64_decode("====").is_err());
        assert!(base64_decode("Zm=8").is_err());
        assert!(base64_decode("Zm==Zm9v").is_err());
        assert!(base64_decode("@@@@").is_err());
    }

    #[test]
    fn snapshot_round_trips_light_theme_and_language_across_reload() {
        let dt = jiff::civil::date(2026, 12, 10).at(12, 0, 0, 0);
        let clock = Arc::new(BrowserClock::fixed(
            dt,
            1_796_900_400_000,
            jiff::tz::TimeZone::UTC,
        ));
        let mut shell = BrowserShell::new_demo_with_clock("pl", clock.clone());
        let _ = shell.drain_events_json();

        // Switch to Light theme (Papier 2) -> emits theme.changed.
        shell
            .rpc_json(
                "theme.setAppearance",
                r#"{"themeMode":"light","dark":false,"lightSurface":"papier2"}"#,
            )
            .unwrap();
        let theme_events: Vec<ShellEvent> = shell
            .drain_events_json()
            .into_iter()
            .map(|raw| serde_json::from_str(&raw).unwrap())
            .collect();
        assert!(
            theme_events
                .iter()
                .any(|ev| matches!(ev, ShellEvent::ThemeChanged { dark: false, .. }))
        );

        // Switch UI language from PL to DE -> emits settings.changed.
        shell
            .rpc_json("settings.set", r#"{"patch":{"language":"de"}}"#)
            .unwrap();
        let settings_events: Vec<ShellEvent> = shell
            .drain_events_json()
            .into_iter()
            .map(|raw| serde_json::from_str(&raw).unwrap())
            .collect();
        assert!(settings_events.iter().any(|ev| matches!(
            ev,
            ShellEvent::SettingsChanged { settings }
                if settings.language == UiLanguage::De && !settings.dark
        )));

        let snapshot_json = shell.export_snapshot_json().unwrap();
        let parsed: VaultSnapshot = serde_json::from_str(&snapshot_json).unwrap();
        assert_eq!(parsed.version, SNAPSHOT_VERSION);
        let snap_settings = parsed
            .settings
            .as_ref()
            .expect("snapshot must persist AppSettingsSnapshot");
        assert!(!snap_settings.dark);
        assert_eq!(snap_settings.theme_mode, ThemeMode::Light);
        assert_eq!(snap_settings.light_surface, "papier2");
        assert_eq!(snap_settings.language, UiLanguage::De);

        // Simulate browser reload: fresh shell starts with default dark + PL locale,
        // then imports snapshot before React mounts.
        let mut reloaded = BrowserShell::new_demo_with_clock("pl", clock);
        reloaded.import_snapshot_json(&snapshot_json).unwrap();

        let boot: BootstrapResult =
            serde_json::from_str(&reloaded.rpc_json("app.bootstrap", "{}").unwrap()).unwrap();
        assert!(!boot.dark);
        assert_eq!(boot.theme_mode, ThemeMode::Light);
        assert_eq!(boot.light_surface, "papier2");
        assert_eq!(boot.language, UiLanguage::De);

        let restored: AppSettingsSnapshot =
            serde_json::from_str(&reloaded.rpc_json("settings.get", "{}").unwrap()).unwrap();
        assert!(!restored.dark);
        assert_eq!(restored.theme_mode, ThemeMode::Light);
        assert_eq!(restored.language, UiLanguage::De);

        let tabs: TabsState =
            serde_json::from_str(&reloaded.rpc_json("tabs.state", "{}").unwrap()).unwrap();
        assert_eq!(tabs.tabs[0].title, "Tagebuch");
    }

    #[test]
    fn import_snapshot_accepts_legacy_v1_without_settings_field() {
        let dt = jiff::civil::date(2026, 12, 10).at(12, 0, 0, 0);
        let clock = Arc::new(BrowserClock::fixed(
            dt,
            1_796_900_400_000,
            jiff::tz::TimeZone::UTC,
        ));
        let legacy_json = r##"{
            "version": 1,
            "vaultPath": "/brulion-web",
            "files": {
                "Legacy.md": { "encoding": "utf8", "data": "# Legacy v1 note" }
            }
        }"##;

        let mut shell = BrowserShell::new_demo_with_clock("pl", clock);
        shell.import_snapshot_json(legacy_json).unwrap();

        let restored: AppSettingsSnapshot =
            serde_json::from_str(&shell.rpc_json("settings.get", "{}").unwrap()).unwrap();
        assert!(restored.dark);
        assert_eq!(restored.theme_mode, ThemeMode::System);
        assert_eq!(restored.language, UiLanguage::Pl);
        assert_eq!(
            shell.fs().file("/brulion-web/Legacy.md").as_deref(),
            Some(b"# Legacy v1 note".as_slice())
        );
    }

    #[test]
    fn wasm_spellcheck_defaults_disabled_with_zero_marks_and_persists_explicit_choice() {
        let dt = jiff::civil::date(2026, 12, 10).at(12, 0, 0, 0);
        let clock = Arc::new(BrowserClock::fixed(
            dt,
            1_796_900_400_000,
            jiff::tz::TimeZone::UTC,
        ));
        let mut shell = BrowserShell::new_demo_with_clock("pl", clock.clone());

        let cfg: brulion_app_shell::SpellConfigResult =
            serde_json::from_str(&shell.rpc_json("spell.getConfig", "{}").unwrap()).unwrap();
        assert!(!cfg.enabled);
        assert!(!cfg.available);
        assert!(cfg.dictionaries.iter().all(|d| !d.available));

        // Explicit enable persists across snapshot reload, and still emits zero marks without a
        // real Hunspell dictionary.
        let updated: brulion_app_shell::SpellConfigResult = serde_json::from_str(
            &shell
                .rpc_json("spell.setConfig", r#"{"enabled":true}"#)
                .unwrap(),
        )
        .unwrap();
        assert!(updated.enabled);

        let checked: brulion_app_shell::SpellCheckResult = serde_json::from_str(
            &shell
                .rpc_json(
                    "spell.check",
                    r#"{"text":"Na komputerze napisałem dzisiejszy Konspekt za pomocą Wydatki","languages":["pl"]}"#,
                )
                .unwrap(),
        )
        .unwrap();
        assert!(checked.marks.is_empty());

        let snapshot = shell.export_snapshot_json().unwrap();
        let mut reloaded = BrowserShell::new_demo_with_clock("pl", clock);
        reloaded.import_snapshot_json(&snapshot).unwrap();
        let restored_cfg: brulion_app_shell::SpellConfigResult =
            serde_json::from_str(&reloaded.rpc_json("spell.getConfig", "{}").unwrap()).unwrap();
        assert!(restored_cfg.enabled);
        assert!(!restored_cfg.available);
    }

    #[test]
    fn snapshot_persists_backups_across_reload() {
        let dt = jiff::civil::date(2026, 12, 10).at(12, 0, 0, 0);
        let clock = Arc::new(BrowserClock::fixed(
            dt,
            1_796_900_400_000,
            jiff::tz::TimeZone::UTC,
        ));
        let mut shell = BrowserShell::new_demo_with_clock("pl", clock.clone());

        let created: brulion_app_shell::BackupsCreateResult =
            serde_json::from_str(&shell.rpc_json("backups.create", "{}").unwrap()).unwrap();
        let backup = created.backup.expect("expected created backup");
        assert!(backup.complete);
        let original_bytes = shell.read_backup_bytes(&backup.name).unwrap();
        assert!(original_bytes.starts_with(b"PK"));

        let snapshot_json = shell.export_snapshot_json().unwrap();
        let parsed: VaultSnapshot = serde_json::from_str(&snapshot_json).unwrap();
        assert!(
            parsed.backups.contains_key(&backup.name),
            "snapshot must include backup archive from DEFAULT_BACKUPS_FOLDER"
        );

        let mut reloaded = BrowserShell::new_demo_with_clock("pl", clock);
        reloaded.import_snapshot_json(&snapshot_json).unwrap();

        let listed: brulion_app_shell::BackupsListResult =
            serde_json::from_str(&reloaded.rpc_json("backups.list", "{}").unwrap()).unwrap();
        assert_eq!(listed.backups.len(), 1);
        assert_eq!(listed.backups[0].name, backup.name);
        assert_eq!(
            reloaded.read_backup_bytes(&backup.name).unwrap(),
            original_bytes
        );
    }

    #[test]
    fn vault_close_clears_vault_path_and_rpc_error_preserves_structured_json() {
        let dt = jiff::civil::date(2026, 12, 10).at(12, 0, 0, 0);
        let clock = Arc::new(BrowserClock::fixed(
            dt,
            1_796_900_400_000,
            jiff::tz::TimeZone::UTC,
        ));
        let mut shell = BrowserShell::new_demo_with_clock("pl", clock);
        assert_eq!(shell.vault_path(), "/brulion-web");

        shell.rpc_json("vault.close", "{}").unwrap();
        assert_eq!(shell.vault_path(), "");

        let err_json = shell.rpc_json("nonexistent.method", "{}").unwrap_err();
        let err: brulion_app_shell::RpcError = serde_json::from_str(&err_json)
            .expect("rpc_json error must be structured JSON { code, message }");
        assert_eq!(err.code, "unknown_method");
        assert!(err.message.contains("nonexistent.method"));

        let closed_err_json = shell.rpc_json("pages.list", "{}").unwrap_err();
        let closed_err: brulion_app_shell::RpcError = serde_json::from_str(&closed_err_json)
            .expect("vault_not_open error must be structured JSON");
        assert!(!closed_err.code.is_empty());
        assert!(!closed_err.message.is_empty());
    }

    #[test]
    fn import_snapshot_with_empty_recent_vaults_clears_stale_entries() {
        let dt = jiff::civil::date(2026, 12, 10).at(12, 0, 0, 0);
        let clock = Arc::new(BrowserClock::fixed(
            dt,
            1_796_900_400_000,
            jiff::tz::TimeZone::UTC,
        ));
        let mut shell = BrowserShell::new_demo_with_clock("pl", clock);

        // Create a second notebook so `recent_vaults` has 2 entries.
        shell
            .rpc_json(
                "vault.create",
                r#"{"path":"/brulion-second","name":"Second"}"#,
            )
            .unwrap();
        let before: brulion_app_shell::VaultStatus =
            serde_json::from_str(&shell.rpc_json("vault.status", "{}").unwrap()).unwrap();
        assert!(
            before
                .recent_vaults
                .iter()
                .any(|v| v.path == "/brulion-second"),
            "precondition: /brulion-second should be in recent_vaults"
        );

        // Importing a snapshot whose `recentVaults` is empty must wipe `/brulion-second`!
        let clean_snapshot = r##"{
            "version": 1,
            "vaultPath": "/brulion-web",
            "files": {
                "Fresh.md": { "encoding": "utf8", "data": "# Fresh" }
            },
            "recentVaults": []
        }"##;
        shell.import_snapshot_json(clean_snapshot).unwrap();

        let after: brulion_app_shell::VaultStatus =
            serde_json::from_str(&shell.rpc_json("vault.status", "{}").unwrap()).unwrap();
        assert!(
            !after
                .recent_vaults
                .iter()
                .any(|v| v.path == "/brulion-second"),
            "stale /brulion-second must be cleared when importing empty recentVaults"
        );
    }

    #[test]
    fn snapshot_preserves_disabled_extensions_across_reload() {
        let dt = jiff::civil::date(2026, 12, 10).at(12, 0, 0, 0);
        let clock = Arc::new(BrowserClock::fixed(
            dt,
            1_796_900_400_000,
            jiff::tz::TimeZone::UTC,
        ));
        let mut shell = BrowserShell::new_demo_with_clock("pl", clock.clone());

        // Disable silownia and fiszki in session 1.
        shell
            .rpc_json("extensions.toggle", r#"{"id":"silownia","enabled":false}"#)
            .unwrap();
        shell
            .rpc_json("extensions.toggle", r#"{"id":"fiszki","enabled":false}"#)
            .unwrap();

        let snapshot_json = shell.export_snapshot_json().unwrap();
        let parsed: VaultSnapshot = serde_json::from_str(&snapshot_json).unwrap();
        assert_eq!(parsed.extension_enabled.get("silownia"), Some(&false));
        assert_eq!(parsed.extension_enabled.get("fiszki"), Some(&false));

        // Restore into a brand new BrowserShell (simulating page reload).
        let mut reloaded = BrowserShell::new_empty("pl", clock);
        reloaded.import_snapshot_json(&snapshot_json).unwrap();

        let list: brulion_app_shell::ExtensionsListResult =
            serde_json::from_str(&reloaded.rpc_json("extensions.list", "{}").unwrap()).unwrap();
        let by_id = |id: &str| {
            list.extensions
                .iter()
                .find(|e| e.id == id)
                .expect("built-in extension present")
                .enabled
        };
        assert!(
            !by_id("silownia"),
            "silownia must remain disabled after reload"
        );
        assert!(!by_id("fiszki"), "fiszki must remain disabled after reload");
        assert!(by_id("nawyki"), "nawyki must stay enabled after reload");
        assert!(by_id("asystent"), "asystent must stay enabled after reload");

        // Contributions and sandbox Live View also respect restored disabled state.
        let contribs: brulion_app_shell::ExtensionContributionsResult =
            serde_json::from_str(&reloaded.rpc_json("extensions.contributions", "{}").unwrap())
                .unwrap();
        assert!(!contribs.items.iter().any(|c| c.extension == "silownia"));
        assert!(!contribs.items.iter().any(|c| c.extension == "fiszki"));

        let view: brulion_app_shell::ExtensionSandboxRenderViewResult = serde_json::from_str(
            &reloaded
                .rpc_json(
                    "extensions.sandboxRenderView",
                    r#"{"extensionId":"silownia"}"#,
                )
                .unwrap(),
        )
        .unwrap();
        assert!(!view.ok);
        assert!(view.error.is_some());

        // Legacy v1 snapshot without extensionEnabled resets overrides cleanly to built-in defaults.
        let legacy_snapshot = r##"{
            "version": 1,
            "vaultPath": "/brulion-web",
            "files": {
                "Fresh.md": { "encoding": "utf8", "data": "# Fresh" }
            }
        }"##;
        reloaded.import_snapshot_json(legacy_snapshot).unwrap();
        let after_legacy: brulion_app_shell::ExtensionsListResult =
            serde_json::from_str(&reloaded.rpc_json("extensions.list", "{}").unwrap()).unwrap();
        assert!(
            after_legacy
                .extensions
                .iter()
                .find(|e| e.id == "silownia")
                .unwrap()
                .enabled
        );
    }

    #[test]
    fn persistence_revision_tracks_any_write_and_vault_close_never_wipes_snapshot() {
        let dt = jiff::civil::date(2026, 12, 10).at(12, 0, 0, 0);
        let clock = Arc::new(BrowserClock::fixed(
            dt,
            1_796_900_400_000,
            jiff::tz::TimeZone::UTC,
        ));
        let mut shell = BrowserShell::new_demo_with_clock("pl", clock.clone());

        // Creating a habit mutates `.brulion/habits.json` without emitting a `vault.changed` event;
        // `persistence_revision()` MUST advance structurally so IndexedDB persists it!
        let rev_before = shell.persistence_revision();
        shell
            .rpc_json("habits.create", r#"{"name":"Czytanie","targetPerWeek":5}"#)
            .unwrap();
        let rev_after_habit = shell.persistence_revision();
        assert!(
            rev_after_habit > rev_before,
            "habits.create must bump persistence_revision ({rev_before} -> {rev_after_habit})"
        );

        // Opening Docs and calling `vault.close` MUST NOT cause `export_snapshot_json()` to emit
        // an empty file map and wipe the user's notebook!
        shell
            .rpc_json("vault.openDocs", r#"{"language":"pl"}"#)
            .unwrap();
        shell.rpc_json("vault.close", "{}").unwrap();
        let snap_after_docs_close = shell.export_snapshot_json().unwrap();
        let parsed: VaultSnapshot = serde_json::from_str(&snap_after_docs_close).unwrap();
        assert_eq!(parsed.vault_path, "/brulion-web");
        assert!(
            !parsed.files.is_empty(),
            "closing Docs vault must never produce an empty snapshot for the user notebook"
        );
        assert!(
            parsed.files.contains_key(".brulion/habits.json"),
            "habits store must remain preserved inside exported snapshot"
        );
    }

    fn fixed_clock() -> Arc<BrowserClock> {
        let dt = jiff::civil::date(2026, 12, 10).at(12, 0, 0, 0);
        Arc::new(BrowserClock::fixed(
            dt,
            1_796_900_400_000,
            jiff::tz::TimeZone::UTC,
        ))
    }

    #[test]
    fn rejected_import_leaves_the_vault_untouched() {
        const NOTE: &str = "Zażółć gęślą jaźń";
        const BODY: &str = "- Pchnąć w tę łódź jeża lub ośm skrzyń fig\n- ąćęłńóśźż ĄĆĘŁŃÓŚŹŻ\n";
        let mut shell = BrowserShell::new_demo_with_clock("pl", fixed_clock());
        let created = shell
            .rpc_json("page.create", &format!(r#"{{"title":"{NOTE}"}}"#))
            .unwrap();
        let created: serde_json::Value = serde_json::from_str(&created).unwrap();
        let id = created["id"].as_str().unwrap().to_string();
        shell
            .rpc_json(
                "page.write",
                &serde_json::json!({ "pageId": id, "content": BODY }).to_string(),
            )
            .unwrap();
        shell
            .rpc_json("habits.create", r#"{"name":"Ćwiczenia","targetPerWeek":3}"#)
            .unwrap();
        let _ = shell.drain_events_json();

        let before = shell.export_snapshot_json().unwrap();
        let before_revision = shell.persistence_revision();
        let note_path = format!("/brulion-web/{NOTE}.md");
        let before_note = shell.fs().file(&note_path).expect("the note is a file");
        assert_eq!(String::from_utf8(before_note.clone()).unwrap(), BODY);

        let mut valid: serde_json::Value = serde_json::from_str(&before).unwrap();
        let rejected: Vec<(&str, String)> = vec![
            ("corrupt JSON", "{not valid json!!!".to_string()),
            ("truncated JSON", before[..before.len() / 2].to_string()),
            ("empty text", String::new()),
            ("not an object", "[1,2,3]".to_string()),
            ("unsupported version", {
                valid["version"] = serde_json::json!(SNAPSHOT_VERSION + 1);
                let text = valid.to_string();
                valid["version"] = serde_json::json!(SNAPSHOT_VERSION);
                text
            }),
            (
                "invalid base64",
                r#"{"version":1,"vaultPath":"/brulion-web","files":{"Nowa.md":{"encoding":"utf8","data":"x"},"obraz.png":{"encoding":"base64","data":"@@@@"}}}"#.to_string(),
            ),
            (
                "path traversal",
                r#"{"version":1,"vaultPath":"/brulion-web","files":{"../poza.md":{"encoding":"utf8","data":"x"}}}"#.to_string(),
            ),
            (
                "absolute path",
                r#"{"version":1,"vaultPath":"/brulion-web","files":{"/etc/passwd":{"encoding":"utf8","data":"x"}}}"#.to_string(),
            ),
            (
                "relative vault path",
                r#"{"version":1,"vaultPath":"brulion-web","files":{"Nowa.md":{"encoding":"utf8","data":"x"}}}"#.to_string(),
            ),
            (
                "a file that is also a folder",
                r#"{"version":1,"vaultPath":"/brulion-web","files":{"Żółw":{"encoding":"utf8","data":"x"},"Żółw/Łąka.md":{"encoding":"utf8","data":"y"}}}"#.to_string(),
            ),
            (
                "invalid base64 in another notebook",
                r#"{"version":1,"vaultPath":"/brulion-web","files":{"Nowa.md":{"encoding":"utf8","data":"x"}},"extraVaults":{"/brulion-web-praca":{"zdjęcie.png":{"encoding":"base64","data":"abc"}}}}"#.to_string(),
            ),
            (
                "unsafe path in the backups",
                r#"{"version":1,"vaultPath":"/brulion-web","files":{"Nowa.md":{"encoding":"utf8","data":"x"}},"backups":{"a/../../b.zip":{"encoding":"utf8","data":"x"}}}"#.to_string(),
            ),
        ];

        for (what, snapshot) in rejected {
            let err = shell
                .import_snapshot_json(&snapshot)
                .expect_err(&format!("{what}: the import must be rejected"));
            assert!(!err.is_empty(), "{what}: the rejection says why");
            assert_eq!(
                shell.export_snapshot_json().unwrap(),
                before,
                "{what}: the notebook is as it was"
            );
            assert_eq!(
                shell.fs().file(&note_path),
                Some(before_note.clone()),
                "{what}: the note's bytes are as they were"
            );
            assert_eq!(
                shell.persistence_revision(),
                before_revision,
                "{what}: nothing was written"
            );
            assert!(
                shell.drain_events_json().is_empty(),
                "{what}: a rejected import emits no event"
            );
            assert_eq!(shell.vault_path(), "/brulion-web", "{what}");
        }

        // The notebook is still open and the note still answers.
        let page = shell
            .rpc_json(
                "page.read",
                &serde_json::json!({ "pageId": id }).to_string(),
            )
            .unwrap();
        assert!(page.contains("Pchnąć w tę łódź jeża"), "{page}");
    }

    #[test]
    fn restored_import_emits_vault_changed_opened() {
        let mut source = BrowserShell::new_demo_with_clock("pl", fixed_clock());
        source
            .rpc_json("page.create", r#"{"title":"Źródło ąćęłńóśźż"}"#)
            .unwrap();
        let snapshot = source.export_snapshot_json().unwrap();

        let mut shell = BrowserShell::new_demo_with_clock("pl", fixed_clock());
        let _ = shell.drain_events_json();
        shell.import_snapshot_json(&snapshot).unwrap();
        let events: Vec<ShellEvent> = shell
            .drain_events_json()
            .into_iter()
            .map(|json| serde_json::from_str(&json).unwrap())
            .collect();
        assert!(
            events.iter().any(|event| matches!(
                event,
                ShellEvent::VaultChanged { vault_path, reason }
                    if vault_path == "/brulion-web"
                        && *reason == brulion_app_shell::VaultChangeReason::Opened
            )),
            "{events:?}"
        );
        assert!(
            shell
                .fs()
                .file("/brulion-web/Źródło ąćęłńóśźż.md")
                .is_some()
        );
    }

    #[test]
    fn vault_file_sync_helpers_round_trip_nested_notes_attachments_and_conflicts() {
        let mut shell = BrowserShell::new_demo_with_clock("pl", fixed_clock());
        let _ = shell.drain_events_json();

        // Write nested note with Polish diacritics, a conflict copy, and a binary PNG attachment.
        let note_path = "Projekty/2026/Żółć i Łódź.md";
        let note_body = "# Plan\n- Zażółć gęślą jaźń\n".as_bytes();
        shell.write_vault_file_bytes(note_path, note_body).unwrap();

        let conflict_path = "Projekty/2026/Żółć i Łódź.sync-conflict-20261214-083000-BROWSER.md";
        shell
            .write_vault_file_bytes(conflict_path, "# Plan\n- Wersja zdalna\n".as_bytes())
            .unwrap();

        let png_path = "assets/diagram-łódź.png";
        let png_bytes: &[u8] = &[0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0xff];
        shell.write_vault_file_bytes(png_path, png_bytes).unwrap();

        // Ignored files written directly to MemFs must never appear in syncable listing.
        shell
            .fs()
            .write_file("/brulion-web/.trash/old.md", b"trashed", None);
        shell
            .fs()
            .write_file("/brulion-web/.brulion/state/cache.bin", b"state", None);

        let listed: Vec<super::VaultFileEntry> =
            serde_json::from_str(&shell.list_vault_files_json().unwrap()).unwrap();
        let paths: Vec<&str> = listed.iter().map(|e| e.path.as_str()).collect();
        assert!(paths.contains(&note_path), "{paths:?}");
        assert!(paths.contains(&conflict_path), "{paths:?}");
        assert!(paths.contains(&png_path), "{paths:?}");
        assert!(!paths.iter().any(|p| p.starts_with(".trash/")));
        assert!(!paths.iter().any(|p| p.starts_with(".brulion/state/")));

        assert_eq!(
            shell.read_vault_file_bytes(note_path).unwrap().as_deref(),
            Some(note_body)
        );
        assert_eq!(
            shell.read_vault_file_bytes(png_path).unwrap().as_deref(),
            Some(png_bytes)
        );
        assert_eq!(shell.read_vault_file_bytes("missing.md").unwrap(), None);

        // Path traversal and ignored paths are refused.
        assert!(shell.write_vault_file_bytes("../escape.md", b"x").is_err());
        assert!(shell.write_vault_file_bytes(".trash/x.md", b"x").is_err());
        assert!(shell.read_vault_file_bytes(".git/config").is_err());
        assert!(shell.delete_vault_file(".brulion/state/cache.bin").is_err());

        // Reload updates VaultIndex, tree.list, attachments.list, conflicts.list, and emits VaultChanged.
        shell.reload_active_vault().unwrap();
        let events: Vec<ShellEvent> = shell
            .drain_events_json()
            .into_iter()
            .map(|j| serde_json::from_str(&j).unwrap())
            .collect();
        assert!(events.iter().any(|ev| matches!(
            ev,
            ShellEvent::VaultChanged { reason, .. }
                if *reason == brulion_app_shell::VaultChangeReason::Opened
        )));

        let tree: brulion_app_shell::TreeListResult =
            serde_json::from_str(&shell.rpc_json("tree.list", "{}").unwrap()).unwrap();
        let all_ids: Vec<&str> = tree
            .folders
            .iter()
            .flat_map(|f| f.pages.iter().map(|p| p.id.as_str()))
            .collect();
        assert!(all_ids.contains(&note_path), "{all_ids:?}");

        let attachments: brulion_app_shell::AttachmentsListResult =
            serde_json::from_str(&shell.rpc_json("attachments.list", "{}").unwrap()).unwrap();
        assert!(
            attachments.items.iter().any(|a| a.path == png_path),
            "{attachments:?}"
        );

        let conflicts: brulion_app_shell::ConflictsListResult =
            serde_json::from_str(&shell.rpc_json("conflicts.list", "{}").unwrap()).unwrap();
        assert!(
            conflicts
                .conflicts
                .iter()
                .any(|c| c.id == conflict_path && c.path == note_path),
            "{conflicts:?}"
        );

        // Deleting a synced file removes it cleanly and reload reflects removal.
        assert!(shell.delete_vault_file(note_path).unwrap());
        assert!(!shell.delete_vault_file(note_path).unwrap());
        shell.reload_active_vault().unwrap();
        let tree_after: brulion_app_shell::TreeListResult =
            serde_json::from_str(&shell.rpc_json("tree.list", "{}").unwrap()).unwrap();
        let ids_after: Vec<&str> = tree_after
            .folders
            .iter()
            .flat_map(|f| f.pages.iter().map(|p| p.id.as_str()))
            .collect();
        assert!(!ids_after.contains(&note_path));

        // Read-only docs vault refuses vault file mutations.
        shell
            .rpc_json("vault.openDocs", r#"{"language":"pl"}"#)
            .unwrap();
        assert!(shell.list_vault_files_json().is_err());
        assert!(shell.write_vault_file_bytes("X.md", b"x").is_err());
    }

    /// Loading the page again must not get past the PIN: the new page's demo notebook has the same
    /// path as the stored one that then replaces it.
    #[test]
    fn a_restored_notebook_with_a_pin_is_locked() {
        let rpc = |shell: &mut BrowserShell, method: &str, params: &str| -> serde_json::Value {
            serde_json::from_str(&shell.rpc_json(method, params).unwrap()).unwrap()
        };
        let mut before = BrowserShell::new_demo("pl");
        rpc(&mut before, "lock.configure", r#"{"newPassphrase":"4829"}"#);
        rpc(
            &mut before,
            "settings.set",
            r#"{"patch":{"language":"de"}}"#,
        );
        let stored = before.export_snapshot_json().unwrap();

        let mut page = BrowserShell::new_demo("pl");
        page.import_snapshot_json(&stored).unwrap();
        let status = rpc(&mut page, "lock.status", "{}");
        assert_eq!(status["locked"], true, "{status}");
        assert_eq!(rpc(&mut page, "settings.get", "{}")["language"], "de");
        let refused = page.rpc_json("journal.list", "{}").unwrap_err();
        assert!(refused.contains("locked"), "{refused}");

        let unlocked = rpc(&mut page, "lock.unlock", r#"{"passphrase":"4829"}"#);
        assert_eq!(unlocked["unlocked"], true, "{unlocked}");
        rpc(&mut page, "journal.list", "{}");

        // A file that is refused changes nothing: neither the lock nor what there is to save.
        let revision = page.persistence_revision();
        page.import_snapshot_json(r#"{"version":999,"vaultPath":"/x","files":{}}"#)
            .unwrap_err();
        assert_eq!(page.persistence_revision(), revision);
        assert_eq!(rpc(&mut page, "lock.status", "{}")["locked"], false);

        // Without a PIN nothing changes.
        let open = BrowserShell::new_demo("pl").export_snapshot_json().unwrap();
        page.import_snapshot_json(&open).unwrap();
        assert_eq!(rpc(&mut page, "lock.status", "{}")["locked"], false);
    }

    /// The notebook's device store (`.brulion/state/store.json` in `MemFs`: favourites, saved
    /// task queries, flashcard schedules) is written by the request that changed it, so the
    /// browser's snapshot taken after the request holds it and a reload keeps it.
    #[test]
    fn device_store_changes_reach_the_snapshot_and_survive_a_reload() {
        let dt = jiff::civil::date(2026, 12, 10).at(12, 0, 0, 0);
        let clock = Arc::new(BrowserClock::fixed(
            dt,
            1_796_900_400_000,
            jiff::tz::TimeZone::UTC,
        ));
        let mut shell = BrowserShell::new_demo_with_clock("pl", clock.clone());
        let tree: serde_json::Value =
            serde_json::from_str(&shell.rpc_json("tree.list", "{}").unwrap()).unwrap();
        let page = tree["folders"]
            .as_array()
            .and_then(|folders| {
                folders
                    .iter()
                    .flat_map(|f| f["pages"].as_array().into_iter().flatten())
                    .next()
            })
            .and_then(|p| p["id"].as_str())
            .expect("a page of the demo notebook")
            .to_owned();

        let before = shell.persistence_revision();
        shell
            .rpc_json("page.toggleFavorite", &format!(r#"{{"pageId":{page:?}}}"#))
            .unwrap();
        shell
            .rpc_json(
                "tasks.saveQuery",
                r##"{"name":"Zażółć gęślą jaźń","queryText":"#pilne"}"##,
            )
            .unwrap();
        assert!(
            shell.persistence_revision() > before,
            "the browser learns that there is something to save"
        );
        // A request that changes nothing does not ask for a snapshot.
        let after = shell.persistence_revision();
        shell.rpc_json("tasks.savedQueries", "{}").unwrap();
        shell.rpc_json("tree.list", "{}").unwrap();
        assert_eq!(shell.persistence_revision(), after);

        let snapshot_json = shell.export_snapshot_json().unwrap();
        let parsed: VaultSnapshot = serde_json::from_str(&snapshot_json).unwrap();
        assert!(
            parsed.files.contains_key(".brulion/state/store.json"),
            "{:?}",
            parsed.files.keys().collect::<Vec<_>>()
        );

        let mut reloaded = BrowserShell::new_demo_with_clock("pl", clock);
        reloaded.import_snapshot_json(&snapshot_json).unwrap();
        let tree: serde_json::Value =
            serde_json::from_str(&reloaded.rpc_json("tree.list", "{}").unwrap()).unwrap();
        let favorites: Vec<&str> = tree["favorites"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|p| p["id"].as_str())
            .collect();
        assert_eq!(favorites, [page.as_str()]);
        let saved: serde_json::Value =
            serde_json::from_str(&reloaded.rpc_json("tasks.savedQueries", "{}").unwrap()).unwrap();
        assert_eq!(saved["queries"][0]["name"], "Zażółć gęślą jaźń");
    }
}
