//! Vault open/create/delete/close/docs lifecycle, external change sync, index cache, device store, and conflicts.

use std::collections::HashSet;
use std::sync::Arc;

use brulion_dates::{clock_time, iso_date};
use brulion_index::VaultIndex;
use brulion_notebook::LoaderStats;
use brulion_util::paths;
use brulion_vault::config::{VaultConfig, is_chat_data_file};
use brulion_vault::{HistoryPolicy, Vault, VaultClock};
use serde_json::Value as JsonValue;

use crate::device_state::{
    adopt_notebook_state, remove_state_of_deleted_notebook, resolve_device_state_dir,
    state_of_notebook_to_delete, store_files_of_notebook,
};
use crate::device_store::{self, PersistOutcome, SaveTrigger};
use crate::docs_vault::{
    docs_notebook_folder_for, docs_vault_path, docs_welcome_page_for, embedded_guide_pages,
    is_docs_vault_path, sync_docs_vault,
};
use crate::editor_extras::VimSession;
use crate::external_changes::{self, ExternalChange, ExternalChangesApplied, FullReloadReason};
use crate::index_cache::{IndexCacheState, IndexCacheStep, index_cache_path, load_index};
use crate::lifecycle::VaultStatsCache;
use crate::methods::rpc_method;
use crate::protocol::{
    ConflictResolutionChoice, ConflictsResolveParams, ConflictsResolveResult, RecentVault,
    RpcError, ShellEvent, SyncStateKind, SyncStatus, ToastTone, UiLanguage, VaultChangeReason,
    VaultCloseResult, VaultCreateParams, VaultDeleteParams, VaultDeleteResult, VaultDocsResult,
    VaultOpenDocsParams, VaultOpenParams, VaultStatus,
};
use crate::settings_parity_m7::restore_vault_prefs_on_mount;
use crate::vault_ops::vault_display_name;
use crate::workspace_tools::{
    conflict_copies, conflict_original, list_conflicts, resolve_conflict,
};

use super::*;

/// The paths (and old paths of renames) the vault's events report changed.
pub(super) fn changed_paths(events: &[brulion_vault::VaultEvent]) -> HashSet<String> {
    events
        .iter()
        .filter_map(|e| match e {
            brulion_vault::VaultEvent::Changed { changes, .. } => Some(changes),
            _ => None,
        })
        .flatten()
        .flat_map(|c| [c.path.clone(), c.old_path.clone()])
        .filter(|p| !p.is_empty())
        .collect()
}

pub(super) fn clean_root_path(path: &str) -> Result<String, RpcError> {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return Err(RpcError::invalid_params("Vault path cannot be empty"));
    }
    let clean = brulion_qt::clean_path(&trimmed.replace('\\', "/"));
    if clean.is_empty() {
        return Err(RpcError::invalid_params("Vault path cannot be empty"));
    }
    Ok(clean)
}

pub(crate) fn same_root_path(a: &str, b: &str) -> bool {
    let a = a.trim().trim_end_matches('/');
    let b = b.trim().trim_end_matches('/');
    if cfg!(windows) {
        a.eq_ignore_ascii_case(b)
    } else {
        a == b
    }
}

pub(super) fn is_same_or_ancestor_path(candidate: &str, protected: &str) -> bool {
    let c = candidate.trim().trim_end_matches('/');
    let p = protected.trim().trim_end_matches('/');
    if c.is_empty() || p.is_empty() {
        return false;
    }
    if same_root_path(c, p) {
        return true;
    }
    let prefix = format!("{c}/");
    if cfg!(windows) {
        p.len() > prefix.len() && p[..prefix.len()].eq_ignore_ascii_case(&prefix)
    } else {
        p.starts_with(&prefix)
    }
}

pub(super) fn is_dangerous_delete_root(clean: &str) -> bool {
    let trimmed = clean.trim().trim_end_matches('/');
    if trimmed.is_empty() || trimmed == "/" || trimmed == "~" || trimmed == "." || trimmed == ".." {
        return true;
    }
    let bytes = trimmed.as_bytes();
    if bytes.len() == 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return true;
    }
    let lower = trimmed.to_ascii_lowercase();
    const FORBIDDEN: &[&str] = &[
        "/home",
        "/users",
        "/root",
        "/tmp",
        "/var",
        "/var/tmp",
        "/etc",
        "/usr",
        "/bin",
        "/sbin",
        "/lib",
        "/opt",
        "/sys",
        "/proc",
        "/dev",
        "/system",
        "/applications",
        "/library",
        "/storage",
        "/storage/emulated",
        "/storage/emulated/0",
        "/sdcard",
        "/data",
        "/data/user",
        "/data/user/0",
        "/data/data",
    ];
    if FORBIDDEN.contains(&lower.as_str()) {
        return true;
    }
    if let Some(rest) = lower
        .strip_prefix("/home/")
        .or_else(|| lower.strip_prefix("/users/"))
        && !rest.contains('/')
    {
        return true;
    }
    if lower.len() > 9
        && lower.as_bytes()[1] == b':'
        && let Some(rest) = lower[2..].strip_prefix("/users/")
        && !rest.contains('/')
    {
        return true;
    }
    false
}

/// The toast of a sync that found `count` conflict copies, with the plural form `language` needs:
/// Polish has one / few / many (1 konflikt, 2–4 and 22–24 konflikty, 5–21 konfliktów), English and
/// German one / other.
pub(super) fn conflicts_detected_message(language: UiLanguage, count: usize) -> String {
    match language {
        UiLanguage::Pl => {
            let noun = brulion_dates::polish_plural(
                i64::try_from(count).unwrap_or(i64::MAX),
                "konflikt",
                "konflikty",
                "konfliktów",
            );
            format!("Wykryto {count} {noun}")
        }
        UiLanguage::En => {
            let noun = if count == 1 { "conflict" } else { "conflicts" };
            format!("Detected {count} {noun}")
        }
        UiLanguage::De => {
            let noun = if count == 1 { "Konflikt" } else { "Konflikte" };
            format!("{count} {noun} erkannt")
        }
    }
}

impl AppShell {
    /// Replace the shell's recent user notebooks list (sanitizing paths, deduplicating, and
    /// excluding built-in documentation vaults).
    pub fn set_recent_vaults(&mut self, vaults: Vec<RecentVault>) {
        let mut sanitized: Vec<RecentVault> = Vec::with_capacity(vaults.len().min(10));
        for mut entry in vaults {
            let Ok(clean) = clean_root_path(&entry.path) else {
                continue;
            };
            if is_docs_vault_path(&self.docs_base_dir, &clean) {
                continue;
            }
            if sanitized
                .iter()
                .any(|existing| same_root_path(&existing.path, &clean))
            {
                continue;
            }
            entry.path = clean;
            if entry.name.trim().is_empty() {
                entry.name = vault_display_name(&entry.path);
            }
            sanitized.push(entry);
            if sanitized.len() >= 10 {
                break;
            }
        }
        self.recent_vaults = sanitized;
    }

    /// Base directory under which localized offline documentation notebooks are stored.
    pub fn docs_base_dir(&self) -> &str {
        &self.docs_base_dir
    }

    /// True when the currently open vault is one of Brulion's built-in documentation notebooks.
    pub fn is_in_docs_vault(&self) -> bool {
        self.open
            .as_ref()
            .is_some_and(|open| is_docs_vault_path(&self.docs_base_dir, open.vault.root_path()))
    }

    /// Last opened user (non-documentation) vault path, used to return from documentation.
    pub fn previous_user_vault(&self) -> Option<&str> {
        self.previous_user_vault.as_deref()
    }

    /// Current list of recent user notebooks (excluding built-in documentation vaults).
    pub fn recent_vaults(&self) -> &[RecentVault] {
        &self.recent_vaults
    }

    /// Cumulative count of `brulion_stats::count_markdown` calls executed by `stats.summary`.
    pub fn stats_markdown_count_calls(&self) -> u64 {
        self.stats_markdown_count_calls
    }

    /// Number of compiled `wasmi` modules currently held in the extension runtime cache
    /// (diagnostic counter for cold-start tests verifying zero startup WASM compilation).
    pub fn compiled_wasm_module_count(&self) -> usize {
        self.ext_runtime.compiled_module_count()
    }

    /// Cumulative number of full-vault scans performed by `ExtensionRuntimeState::collect_overlay`
    /// (diagnostic counter for cold-start tests verifying cached overlay lookups).
    pub fn overlay_vault_scans(&self) -> u64 {
        self.ext_runtime.overlay_vault_scans()
    }

    /// Open an existing vault folder through `VaultFs` and build a live [`VaultIndex`].
    pub fn open_vault(&mut self, path: &str) -> Result<VaultStatus, RpcError> {
        let clean = clean_root_path(path)?;
        let is_dir = self.fs.metadata(&clean).is_some_and(|m| m.is_dir());
        if !is_dir {
            return Err(RpcError::vault_not_found(&clean));
        }
        let is_docs = is_docs_vault_path(&self.docs_base_dir, &clean);
        self.mount_vault(&clean, None, VaultChangeReason::Opened, !is_docs)
    }

    /// Follows what another program (a sync, an external editor) did to the open notebook's
    /// files, as a host's file watcher reports it, without loading the notebook again: only the
    /// paths named are compared with the disk — a changed file is read, a removed, renamed or new
    /// path has its folder listed (a new or renamed folder with everything in it) — and the
    /// index, the full-text index, the statistics, the personal dictionary, the agents' threads
    /// and the app lock follow what changed. Pages' editor sessions stay, each brought up to its
    /// file when next used, as after a reload. Emits [`ShellEvent::VaultChanged`]
    /// ([`VaultChangeReason::Pages`]) and [`ShellEvent::ExtensionsChanged`] as a reload does, and
    /// [`ShellEvent::SyncStatus`] when a sync's conflict copy, or the file one belongs to, is
    /// among what changed: a copy Syncthing wrote is announced without a sync of ours.
    ///
    /// The notebook is loaded again ([`Self::open_vault`]) when no path is named, when the
    /// notebook's settings or other app files in `.brulion/` changed, and when the vault cannot
    /// compare the paths with the disk; a batch of this device's state alone (`.brulion/state/`)
    /// changes nothing.
    pub fn apply_external_changes(
        &mut self,
        changes: &[ExternalChange],
    ) -> Result<ExternalChangesApplied, RpcError> {
        let (root, state_dir) = self
            .open
            .as_ref()
            .map(|open| {
                (
                    open.vault.root_path().to_string(),
                    open.vault.device_state_path().to_string(),
                )
            })
            .ok_or_else(RpcError::vault_not_open)?;
        let plan = external_changes::plan(changes);
        if let Some(reason) = plan.full_reload {
            self.open_vault(&root)?;
            return Ok(ExternalChangesApplied::Reloaded(reason));
        }
        if plan.paths.is_empty() && !plan.applock {
            return Ok(ExternalChangesApplied::Ignored);
        }

        let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
        let prefix = if root.ends_with('/') {
            root.clone()
        } else {
            format!("{root}/")
        };
        for path in &plan.paths {
            open.vault
                .on_watcher_event(&format!("{prefix}{path}"), false);
        }
        open.vault.process_pending_events();
        let mut events = open.vault.take_events();
        // A file named as created or modified that the vault found at the size and time it knows
        // is read once more: another content behind an unchanged stat is reported by the vault's
        // next check (what a reload, which reads every note, would find).
        let changed = changed_paths(&events);
        let mut rechecked = false;
        for raw in &plan.content_checks {
            let path = paths::normalize(raw);
            if changed.contains(&path)
                || !brulion_index::reads_text(&path)
                || !brulion_vault::util::is_tracked(&path)
                || open.vault.stat(&path).is_none()
            {
                continue;
            }
            let absolute = open.vault.absolute_path(&path);
            let read = Vault::read_detached(open.vault.fs().as_ref(), &path, &absolute);
            open.vault.adopt_read(&read);
            rechecked = true;
        }
        if rechecked {
            open.vault.process_pending_events();
            events.extend(open.vault.take_events());
        }
        let reason = if !open.vault.scan_status().is_ok() {
            Some(FullReloadReason::ScanProblem)
        } else if events
            .iter()
            .any(|e| matches!(e, brulion_vault::VaultEvent::ConfigChanged))
        {
            // The settings note (or a file Obsidian's settings adoption depends on) changed.
            Some(FullReloadReason::NotebookSettings)
        } else {
            None
        };
        if let Some(reason) = reason {
            self.open_vault(&root)?;
            return Ok(ExternalChangesApplied::Reloaded(reason));
        }
        let mut touched = changed_paths(&events);
        for change in changes {
            for path in std::iter::once(&change.path).chain(&change.old_path) {
                touched.insert(paths::normalize(&path.replace('\\', "/")));
            }
        }
        // A conflict copy, or a file one of the known ones belongs to: what the list of conflicts
        // shows is another now.
        let conflicts_touched = touched.iter().any(|path| {
            self.conflict_originals.contains(path) || conflict_original(path).is_some()
        });
        open.stats_cache.note_vault_events(&events);
        let _ = brulion_notebook::follow_events(&mut open.vault, &mut open.index, events);
        if plan.dictionary {
            self.spell.reload_dictionary(&mut open.vault);
        }
        if plan.applock {
            let mono_now = self.mono_now();
            self.security
                .on_vault_mounted(self.fs.as_ref(), &state_dir, mono_now, true);
        }
        if plan.chats {
            let (disk_threads, files) = self.load_persisted_agent_threads(&root);
            self.merge_refreshed_agent_threads(disk_threads, files);
        }
        self.note_index_changes();
        let ext_rev = self.ext_runtime.bump_revision();
        self.emit(ShellEvent::VaultChanged {
            vault_path: root,
            reason: VaultChangeReason::Pages,
        });
        self.emit(ShellEvent::ExtensionsChanged { revision: ext_rev });
        // The conflict copies are counted — a walk over every file the vault knows — only when
        // the batch named one of them or a file one belongs to, not for every changed note.
        if conflicts_touched {
            self.emit_conflicts();
        }
        Ok(ExternalChangesApplied::Incremental)
    }

    /// Whether the notes at `paths` are on the disk as the shell holds them: nothing there is left
    /// for [`Self::apply_external_changes`] to follow. Reads the files and changes nothing.
    pub fn holds_notes_as_on_disk(&self, paths: &[String]) -> bool {
        let Some(open) = &self.open else {
            return false;
        };
        paths.iter().all(|path| {
            let there = Vault::read_detached(
                open.vault.fs().as_ref(),
                path,
                &open.vault.absolute_path(path),
            );
            open.index.content(path) == there.ok.then_some(there.text)
        })
    }

    /// Create a new vault directory at `path`, initialize `.brulion/config.json`, open it, and
    /// index its contents.
    pub fn create_vault(&mut self, name: &str, path: &str) -> Result<VaultStatus, RpcError> {
        let clean = clean_root_path(path)?;
        if is_docs_vault_path(&self.docs_base_dir, &clean) {
            return Err(RpcError::invalid_params(
                "Cannot create a user notebook at the documentation path",
            ));
        }
        // (A folder with something in it is a notebook that was there already, maybe one of the list.)
        let is_new = self.fs.metadata(&clean).is_none()
            || self.fs.read_dir(&clean).is_ok_and(|names| names.is_empty());
        let reason = if is_new {
            VaultChangeReason::Created
        } else {
            VaultChangeReason::Opened
        };
        if !self.fs.create_dir_all(&clean) {
            return Err(RpcError::io(format!("Cannot create vault folder: {clean}")));
        }
        let display_name = {
            let trimmed = name.trim();
            if trimmed.is_empty() {
                vault_display_name(&clean)
            } else {
                trimmed.to_string()
            }
        };
        let status = self.mount_vault(&clean, Some(display_name), reason, true)?;
        // (One that was there already has its own settings.)
        if is_new && let Some(open) = self.open.as_mut() {
            let _ = open.vault.save_config(&VaultConfig::default());
            open.sync_events();
        }
        Ok(status)
    }

    /// Remove a notebook from the recent list and, when `delete_files` is `true`, permanently
    /// remove its folder and contents through `VaultFs`.
    pub fn delete_vault(
        &mut self,
        path: &str,
        delete_files: bool,
    ) -> Result<VaultDeleteResult, RpcError> {
        let clean = clean_root_path(path)?;
        if is_docs_vault_path(&self.docs_base_dir, &clean) {
            return Err(RpcError::invalid_params(
                "Cannot delete the built-in documentation notebook",
            ));
        }

        let is_active = self
            .open
            .as_ref()
            .is_some_and(|open| same_root_path(open.vault.root_path(), &clean));
        let is_known_recent = self
            .recent_vaults
            .iter()
            .any(|v| same_root_path(&v.path, &clean));

        if delete_files {
            if is_dangerous_delete_root(&clean)
                || is_same_or_ancestor_path(&clean, &self.docs_base_dir)
            {
                return Err(RpcError::invalid_params(format!(
                    "Refusing to delete unsafe directory: {clean}"
                )));
            }
            if !is_active && !is_known_recent {
                return Err(RpcError::invalid_params(format!(
                    "Refusing to delete unknown notebook folder: {clean}"
                )));
            }
        }

        if is_active {
            let _ = self.close_vault();
        }

        self.recent_vaults
            .retain(|v| !same_root_path(&v.path, &clean));
        if self
            .previous_user_vault
            .as_deref()
            .is_some_and(|prev| same_root_path(prev, &clean))
        {
            self.previous_user_vault = None;
        }

        // Where its store can be, worked out while its folder is still there (its id).
        let store_files = if delete_files {
            store_files_of_notebook(self.fs.as_ref(), self.device_state.as_ref(), &clean)
        } else {
            Vec::new()
        };
        let mut files_deleted = false;
        if delete_files && self.fs.metadata(&clean).is_some_and(|m| m.is_dir()) {
            // The device state kept of it in the app's data goes with its files.
            let state_dir =
                state_of_notebook_to_delete(self.fs.as_ref(), self.device_state.as_ref(), &clean);
            if !self.fs.remove_dir_all(&clean) {
                return Err(RpcError::io(format!(
                    "Cannot delete notebook folder: {clean}"
                )));
            }
            if let Some(state_dir) = state_dir {
                remove_state_of_deleted_notebook(self.fs.as_ref(), &state_dir);
            }
            files_deleted = true;
        }
        if delete_files {
            // What its store could not write goes with it, before anything saves again (the
            // next notebook's open): it must not make its state folder anew.
            self.parked_stores.forget_notebook(|path| {
                same_root_path(path, &clean) || store_files.iter().any(|f| same_root_path(path, f))
            });
        }

        // (Before the next one is opened: the windows forget what they keep for this one.)
        self.emit(ShellEvent::VaultChanged {
            vault_path: clean.clone(),
            reason: if delete_files {
                VaultChangeReason::Deleted
            } else {
                VaultChangeReason::Removed
            },
        });
        if is_active {
            let next_path = self
                .recent_vaults
                .iter()
                .find(|v| self.fs.metadata(&v.path).is_some_and(|m| m.is_dir()))
                .map(|v| v.path.clone());
            if let Some(next) = next_path {
                let _ = self.open_vault(&next);
            }
        }

        Ok(VaultDeleteResult {
            deleted_path: clean,
            files_deleted,
            status: self.vault_status(),
        })
    }

    /// Open (and non-destructively update) the embedded offline Brulion Documentation notebook
    /// for `language` (defaults to current UI language). When `toggle` is `true` and the shell is
    /// already inside documentation, returns to the user's previous notebook instead.
    pub fn open_docs_vault(
        &mut self,
        toggle: bool,
        language: Option<UiLanguage>,
    ) -> Result<VaultDocsResult, RpcError> {
        if toggle && self.is_in_docs_vault() {
            let target = self
                .previous_user_vault
                .clone()
                .filter(|p| self.fs.metadata(p).is_some_and(|m| m.is_dir()))
                .or_else(|| {
                    self.recent_vaults
                        .iter()
                        .find(|v| self.fs.metadata(&v.path).is_some_and(|m| m.is_dir()))
                        .map(|v| v.path.clone())
                });
            if let Some(user_path) = target {
                let status = self.open_vault(&user_path)?;
                return Ok(VaultDocsResult {
                    is_docs_vault: false,
                    welcome_page_id: None,
                    previous_vault_path: None,
                    status,
                });
            }
            let _ = self.close_vault();
            return Ok(VaultDocsResult {
                is_docs_vault: false,
                welcome_page_id: None,
                previous_vault_path: None,
                status: self.vault_status(),
            });
        }

        if let Some(open) = &self.open {
            let current = open.vault.root_path().to_string();
            if !is_docs_vault_path(&self.docs_base_dir, &current) {
                self.previous_user_vault = Some(current);
            }
        }

        let target_lang = language.unwrap_or(self.settings.language);
        let docs_path = docs_vault_path(&self.docs_base_dir, target_lang);
        if !self.fs.create_dir_all(&docs_path) {
            return Err(RpcError::io(format!(
                "Cannot create documentation folder: {docs_path}"
            )));
        }

        let folder_name = docs_notebook_folder_for(target_lang).to_string();
        self.mount_vault(
            &docs_path,
            Some(folder_name),
            VaultChangeReason::Opened,
            false,
        )?;

        let pages = embedded_guide_pages(target_lang);
        if let Some(open) = self.open.as_mut() {
            let sync = sync_docs_vault(&mut open.vault, pages);
            if !sync.ok {
                return Err(RpcError::io(format!(
                    "Failed to update documentation pages in {docs_path}"
                )));
            }
            open.sync_events();
            open.index.flush_search();
        }

        let welcome_page = docs_welcome_page_for(target_lang);
        let welcome_page_id = self.open.as_mut().and_then(|open| {
            if open.vault.exists(welcome_page) {
                Some(welcome_page.to_string())
            } else {
                open.vault.markdown_files().first().map(|f| f.path.clone())
            }
        });

        Ok(VaultDocsResult {
            is_docs_vault: true,
            welcome_page_id,
            previous_vault_path: self.previous_user_vault.clone(),
            status: self.vault_status(),
        })
    }

    /// Close the currently open vault (if any), clearing in-memory index, editor sessions, and
    /// session encryption keyring.
    pub fn close_vault(&mut self) -> VaultCloseResult {
        // The notebook leaves: what its index cache has not saved yet is written now (the
        // snapshot here, the file on the host's thread when it lent one).
        let _ = self.save_index_cache();
        let _ = self.persist_device_store(SaveTrigger::Forced);
        if let Some(mut prev) = self.open.take() {
            // What it could not write is kept, for the notebook's next open and the host's saves.
            let saves = std::mem::take(&mut prev.store_saves);
            let root = prev.vault.root_path().to_string();
            self.parked_stores.park(prev.vault.store(), saves, &root);
            let prev_path = prev.vault.root_path().to_string();
            if !is_docs_vault_path(&self.docs_base_dir, &prev_path) {
                self.previous_user_vault = None;
            }
            self.sessions.clear();
            self.unwritten.clear();
            self.replace_undo = None;
            self.agent_threads.clear();
            self.agent_thread_files.clear();
            self.recent_command_ids.clear();
            self.vim_session = VimSession::new();
            self.vim_holds_encrypted_text = false;
            self.vim_command_line_active = false;
            self.ext_runtime.clear_vault_caches();
            self.runtime_notifications.clear();
            self.read_notification_ids.clear();
            let default_tab = default_journal_tab(self.settings.language);
            self.active_tab_id = default_tab.id.clone();
            self.tabs = vec![default_tab];
            let held = self.security.windows_hold_secrets();
            self.security.on_vault_closed();
            self.notebook_secrets_gone(held);
            self.spell.on_vault_closed();
            self.active_theme_path = None;
            self.active_theme_layer = None;
            self.refresh_conflict_count();
            self.sync_status.state = SyncStateKind::Local;
            self.emit(ShellEvent::VaultChanged {
                vault_path: prev_path,
                reason: VaultChangeReason::Closed,
            });
            VaultCloseResult { closed: true }
        } else {
            VaultCloseResult { closed: false }
        }
    }

    /// Borrow the active vault's live [`VaultIndex`] (if a vault is open).
    pub fn active_index(&self) -> Option<&VaultIndex> {
        self.open.as_ref().map(|open| &open.index)
    }

    /// Builds full-text search documents of the open notebook for about `budget_ms` (at least
    /// one), the ones opening the notebook left for later. Returns `true` while some are left; a
    /// host calls it again a moment later, so the index is complete before the first search
    /// without holding up the start. Nothing to do (or no notebook open) returns `false`.
    pub fn warm_search_index(&mut self, budget_ms: u64) -> bool {
        let clock = Arc::clone(&self.clock);
        let Some(open) = self.open.as_mut() else {
            return false;
        };
        let deadline = clock.monotonic_ms().saturating_add(budget_ms);
        open.index
            .search_step(&mut || clock.monotonic_ms() >= deadline)
    }

    /// Releases idle spell-check dictionaries and shrinks empty transient buffers without touching
    /// the open vault, tabs, unsaved editor sessions, or unwritten journal drafts.
    ///
    /// Returns the number of compiled Hunspell dictionaries reverted to on-disk metadata.
    pub fn release_idle_memory(&mut self) -> usize {
        let unloaded = self.spell.release_memory();
        if self.events.is_empty() {
            self.events.shrink_to_fit();
        }
        unloaded
    }

    /// How the open notebook's index was loaded: how many notes came from the index cache and
    /// how many were parsed, and whether the cache (and its full-text section) was used.
    pub fn index_load_stats(&self) -> Option<&LoaderStats> {
        self.open.as_ref().map(|open| &open.index_load)
    }

    /// The open notebook's index cache file (`None` without `ShellConfig::index_cache` or
    /// without a notebook).
    pub fn index_cache_file(&self) -> Option<String> {
        let open = self.open.as_ref()?;
        open.index_cache.as_ref()?;
        Some(index_cache_path(open.vault.device_state_path()))
    }

    /// The open notebook's device state folder (version history, the local store, the App
    /// Lock's file, the index cache): `<app data>/vaults/<vault id>` with
    /// `ShellConfig::device_state`, else the notebook's own `.brulion/state`.
    pub fn device_state_dir(&self) -> Option<&str> {
        self.open
            .as_ref()
            .map(|open| open.vault.device_state_path())
    }

    /// One step of keeping the index cache file up to date, for the host to call from a thread
    /// of its own — never from an RPC: a save that is due starts (after an open that parsed
    /// notes; at the latest `IndexCacheConfig::max_dirty_ms` after the first change not saved
    /// yet), a slice of its snapshot is taken, the results of saves on the host's threads are
    /// collected. Each call holds the shell for a few milliseconds at most when the host lent
    /// threads for the encoding. The answer says when to call again and what was written.
    pub fn index_cache_step(&mut self) -> IndexCacheStep {
        let now = self.clock.monotonic_ms();
        let Some(open) = self.open.as_mut() else {
            return IndexCacheStep::default();
        };
        let Some(cache) = open.index_cache.as_mut() else {
            return IndexCacheStep::default();
        };
        cache.step(&mut open.vault, &mut open.index, now)
    }

    /// Writes what the index cache has not saved yet, now: the app goes to the background or
    /// ends, the notebook closes. Only the snapshot of the index is taken here when the host
    /// lent threads (it lets them finish before the process ends); without threads the file is
    /// written before this returns. A no-op when nothing changed since the last save.
    pub fn save_index_cache(&mut self) -> IndexCacheStep {
        let now = self.clock.monotonic_ms();
        let Some(open) = self.open.as_mut() else {
            return IndexCacheStep::default();
        };
        let Some(cache) = open.index_cache.as_mut() else {
            return IndexCacheStep::default();
        };
        cache.save_if_dirty(&mut open.vault, &mut open.index, now)
    }

    /// Writes the open notebook's device store (`<device state>/store.json`) now when it has
    /// changes not on the disk yet — those of a save that failed, or made outside a request
    /// ([`Self::handle_rpc`] saves what a request changed before it returns). For the host when
    /// the app goes to the background or ends, and now and then. `Ok(true)`: a file was written;
    /// `Ok(false)`: nothing was pending; `Err`: the save failed (reported to the user once, the
    /// changes kept for the next try).
    pub fn save_device_store(&mut self) -> Result<bool, String> {
        self.persist_device_store(SaveTrigger::Forced)
    }

    /// [`Self::save_device_store`] for a host's periodic step: a save that failed is tried
    /// again only once its retry delay has passed (`crate::device_store::RETRY_MS`).
    pub fn retry_device_store(&mut self) -> Result<bool, String> {
        self.persist_device_store(SaveTrigger::Request)
    }

    /// Saves the open notebook's store, and the changes kept of notebooks loaded again or
    /// closed while their saves failed; tells the user what the outcomes call for.
    pub(super) fn persist_device_store(&mut self, trigger: SaveTrigger) -> Result<bool, String> {
        let now = self.clock.monotonic_ms();
        let mut outcomes = Vec::new();
        if let Some(open) = self.open.as_mut() {
            outcomes.push(open.store_saves.persist(open.vault.store(), now, trigger));
        }
        let open_outcome = outcomes.len();
        if !self.parked_stores.is_empty() {
            let parked_trigger = match trigger {
                SaveTrigger::Answer => SaveTrigger::Request,
                other => other,
            };
            outcomes.extend(self.parked_stores.persist(&self.fs, now, parked_trigger));
        }
        let mut result = Ok(false);
        for (i, out) in outcomes.into_iter().enumerate() {
            let outcome = self.report_device_store(out);
            if i < open_outcome {
                result = outcome;
            }
        }
        result
    }

    /// The toasts and log lines of one store's save.
    pub(super) fn report_device_store(&mut self, out: PersistOutcome) -> Result<bool, String> {
        let language = self.settings.language;
        let mut toasts = Vec::new();
        if !out.warnings.is_empty() {
            for warning in &out.warnings {
                log::warn!("{warning}");
            }
            toasts.push((device_store::warning_message(language), ToastTone::Warning));
        }
        if let Some(error) = &out.report_failure {
            toasts.push((
                device_store::failure_message(language, error),
                ToastTone::Danger,
            ));
        }
        if out.recovered {
            log::info!("device store saved again");
            toasts.push((
                device_store::recovered_message(language),
                ToastTone::Success,
            ));
        }
        for (message, tone) in toasts {
            let id = self.next_id("toast");
            self.emit(ShellEvent::Toast {
                id,
                message,
                tone: Some(tone),
                action_label: None,
                action_command_id: None,
            });
        }
        match out.failed {
            Some(error) => {
                // A folder that cannot be written fails at every try: warned of once.
                if out.report_failure.is_some() {
                    log::warn!("device store not saved: {error}");
                } else {
                    log::debug!("device store still not saved: {error}");
                }
                Err(error)
            }
            None => Ok(out.saved),
        }
    }

    // ---- Internal handlers ----------------------------------------------------------------------

    pub(super) fn mount_vault(
        &mut self,
        clean_path: &str,
        explicit_name: Option<String>,
        reason: VaultChangeReason,
        record_recent: bool,
    ) -> Result<VaultStatus, RpcError> {
        self.sync_translator();
        let vault_clock: Arc<dyn VaultClock> = Arc::new(HostVaultClock {
            clock: Arc::clone(&self.clock),
            time_zone: self.time_zone.clone(),
        });
        let state_dir =
            resolve_device_state_dir(self.fs.as_ref(), self.device_state.as_ref(), clean_path);
        // The notebook open now writes its device state first (every request saved its own
        // changes already: this is for a save that failed, tried once more and reported): the
        // vault made below reads that file before the old one is dropped — the same notebook
        // opened again (or its state dir shared) would come back without the last settings.
        let _ = self.persist_device_store(SaveTrigger::Forced);
        // The same notebook loaded again (its files changed under the app) hands the unsaved
        // state of its index cache to the new keeper; another notebook's is written now.
        let reloaded = self
            .open
            .as_ref()
            .is_some_and(|prev| same_root_path(prev.vault.root_path(), clean_path));
        let carried_save = if reloaded {
            self.open
                .as_ref()
                .and_then(|prev| prev.index_cache.as_ref())
                .map(IndexCacheState::carry)
        } else {
            let _ = self.save_index_cache();
            None
        };
        // What an earlier version left in the notebook's own `.brulion/state` moves to the
        // device state folder before anything is read from it (a no-op when that is the folder).
        for problem in adopt_notebook_state(&self.fs, &vault_clock, clean_path, &state_dir) {
            log::warn!("device state left in the notebook: {problem}");
        }
        let mut vault = Vault::new(clean_path, &state_dir, Arc::clone(&self.fs), vault_clock);
        vault.open().map_err(RpcError::io)?;
        // What the open notebook's store could not write (its save failed above) is not lost
        // with it: kept by its file, and given to the new store when that is the same file (the
        // notebook loaded again, or opened again later), with the state of its saves.
        if let Some(prev) = self.open.as_mut() {
            let saves = std::mem::take(&mut prev.store_saves);
            let root = prev.vault.root_path().to_string();
            self.parked_stores.park(prev.vault.store(), saves, &root);
        }
        let store_saves = self.parked_stores.unpark(vault.store());
        restore_vault_prefs_on_mount(self.fs.as_ref(), &mut vault);
        if let Some(history) = vault.history() {
            history.set_policy(HistoryPolicy {
                throttle_seconds: 0,
                ..HistoryPolicy::default()
            });
        }

        // Notes the index cache holds unchanged are not parsed again (docs/PERFORMANCE.md "Cold
        // start: the index cache"); without a cache every note is.
        let cache_path = index_cache_path(&state_dir);
        let (index, index_load) = load_index(
            &mut vault,
            &self.time_zone,
            self.index_cache
                .as_ref()
                .map(|config| (config, cache_path.as_str())),
            &self.index_load_workers,
        );
        let index_cache = self.index_cache.as_ref().map(|config| {
            IndexCacheState::new(
                config,
                &cache_path,
                &self.time_zone,
                &index,
                &index_load,
                self.clock.monotonic_ms(),
                carried_save,
            )
        });
        // Without the host's threads the full-text index is not built here: it was about a
        // quarter of opening a notebook (a cold start waits for this). The cache's full-text
        // section is taken as it is; a search builds what is missing on the spot, and the host
        // builds the rest in small steps once the app is up (`warm_search_index`). With them the
        // workers prepared the documents beside the notes and they were adopted with them.

        let favorites = brulion_notebook::load_favorites(&vault);
        let root_path = vault.root_path().to_string();
        let name = explicit_name
            .or_else(|| {
                self.recent_vaults
                    .iter()
                    .find(|v| same_root_path(&v.path, &root_path))
                    .map(|v| v.name.clone())
                    .filter(|n| !n.trim().is_empty())
            })
            .unwrap_or_else(|| vault_display_name(&root_path));

        let same_vault_refresh = self
            .open
            .as_ref()
            .is_some_and(|prev| same_root_path(prev.vault.root_path(), &root_path));
        let mono_now = self.mono_now();

        // A refresh of the same notebook (files changed by another program) keeps the pages'
        // editor sessions: each is brought up to its file when next used (`sync_from_source`),
        // so the blocks the change left alone keep their ids — the block being typed into stays
        // open with what was typed — and their folds and undo history stay.
        if !same_vault_refresh {
            self.sessions.clear();
            self.unwritten.clear();
            self.replace_undo = None;
            self.recent_command_ids.clear();
            self.vim_session = VimSession::new();
            self.vim_holds_encrypted_text = false;
            self.vim_command_line_active = false;
            self.ext_runtime.clear_vault_caches();
            self.active_theme_path = None;
            self.active_theme_layer = None;
            self.runtime_notifications.clear();
            self.read_notification_ids.clear();
            let default_tab = default_journal_tab(self.settings.language);
            self.active_tab_id = default_tab.id.clone();
            self.tabs = vec![default_tab];
        }
        let is_docs = is_docs_vault_path(&self.docs_base_dir, &root_path);
        if record_recent && !is_docs {
            self.record_recent_vault(&name, &root_path);
        }
        if !is_docs {
            self.previous_user_vault = Some(root_path.clone());
        }

        let carried_stats = if same_vault_refresh {
            self.open
                .as_mut()
                .map(|prev| std::mem::take(&mut prev.stats_cache).carry_across_reload())
                .unwrap_or_default()
        } else {
            VaultStatsCache::default()
        };

        // The attachments' index stays over a reload of the same notebook: the next search
        // compares it with the files anyway.
        let attachments = if same_vault_refresh {
            self.open.as_mut().and_then(|prev| prev.attachments.take())
        } else {
            None
        };

        self.spell
            .load_from_vault(&mut vault, self.settings.language);
        self.open = Some(OpenVault {
            vault,
            index,
            stats_cache: carried_stats,
            name,
            favorites,
            index_load,
            index_cache,
            threads_changed: false,
            attachments,
            store_saves,
        });
        let held = self.security.windows_hold_secrets();
        self.security
            .on_vault_mounted(self.fs.as_ref(), &state_dir, mono_now, same_vault_refresh);
        self.notebook_secrets_gone(held);
        let (disk_threads, files) = self.load_persisted_agent_threads(&root_path);
        if same_vault_refresh {
            self.merge_refreshed_agent_threads(disk_threads, files);
        } else {
            self.agent_threads = disk_threads;
            self.agent_thread_files = files;
        }
        let conflicts_before = self.sync_status.conflict_count;
        self.refresh_conflict_count();
        let ext_rev = self.ext_runtime.bump_revision();
        self.emit(ShellEvent::VaultChanged {
            vault_path: root_path,
            reason,
        });
        self.emit(ShellEvent::ExtensionsChanged { revision: ext_rev });
        // A notebook opened anew has its conflicts read with everything else of it.
        if same_vault_refresh && (conflicts_before > 0 || self.sync_status.conflict_count > 0) {
            self.emit(ShellEvent::SyncStatus {
                status: self.sync_status.clone(),
            });
        }

        Ok(self.vault_status())
    }

    pub(super) fn current_sync_status(&mut self) -> SyncStatus {
        self.refresh_conflict_count();
        self.sync_status.clone()
    }

    pub(super) fn trigger_sync(&mut self) -> SyncStatus {
        self.refresh_conflict_count();
        let now_local = self.clock.now_local();
        self.sync_status.last_synced_at = clock_time(now_local.time());
        self.sync_status.state = if self.sync_status.conflict_count > 0 {
            SyncStateKind::Conflict
        } else {
            SyncStateKind::Local
        };
        let status = self.sync_status.clone();
        self.emit(ShellEvent::SyncStatus {
            status: status.clone(),
        });
        let toast_id = self.next_id("toast");
        let message = if status.conflict_count > 0 {
            conflicts_detected_message(self.settings.language, status.conflict_count)
        } else {
            match self.settings.language {
                UiLanguage::Pl => {
                    "Sprawdzono lokalny notes (brak zdalnego serwera synchronizacji)".to_string()
                }
                UiLanguage::En => {
                    "Local vault checked (no remote sync server configured)".to_string()
                }
                UiLanguage::De => {
                    "Lokales Notizbuch geprüft (kein Remote-Sync konfiguriert)".to_string()
                }
            }
        };
        let tone = if status.conflict_count > 0 {
            ToastTone::Warning
        } else {
            ToastTone::Neutral
        };
        self.emit(ShellEvent::Toast {
            id: toast_id,
            message,
            tone: Some(tone),
            action_label: None,
            action_command_id: None,
        });
        status
    }

    pub(super) fn conflicts_resolve(
        &mut self,
        params: &ConflictsResolveParams,
    ) -> Result<ConflictsResolveResult, RpcError> {
        let now_ms = self.clock.now_utc_ms();
        let tz = self.time_zone.clone();
        let (result, vault_path) = {
            let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
            let res = resolve_conflict(
                &mut open.vault,
                &mut open.index,
                &mut self.sessions,
                params,
                now_ms,
                &tz,
            )?;
            if res.resolved {
                open.stats_cache.mark_reconcile();
            }
            (res, open.vault.root_path().to_string())
        };

        // A decision on an agents' thread's copy: the threads follow the thread's file (the
        // vault's own settings follow `.brulion/config.json` by themselves).
        if result.resolved
            && let Some(original) =
                conflict_original(&params.conflict_id).filter(|path| is_chat_data_file(path))
        {
            let decided = !matches!(params.choice, ConflictResolutionChoice::Local);
            self.reload_agent_threads(decided.then_some(original.as_str()));
        }

        if result.resolved {
            self.refresh_conflict_count();
            let status = self.sync_status.clone();
            self.emit(ShellEvent::VaultChanged {
                vault_path,
                reason: VaultChangeReason::Pages,
            });
            self.emit(ShellEvent::SyncStatus { status });

            let message = match (params.choice, self.settings.language) {
                (ConflictResolutionChoice::Local, UiLanguage::Pl) => "Zachowano wersję lokalną",
                (ConflictResolutionChoice::Local, UiLanguage::En) => "Kept local version",
                (ConflictResolutionChoice::Local, UiLanguage::De) => "Lokale Version behalten",
                (ConflictResolutionChoice::Remote, UiLanguage::Pl) => "Zachowano wersję zdalną",
                (ConflictResolutionChoice::Remote, UiLanguage::En) => "Kept remote version",
                (ConflictResolutionChoice::Remote, UiLanguage::De) => "Entfernte Version behalten",
                (ConflictResolutionChoice::Both, UiLanguage::Pl) => "Zachowano obie wersje",
                (ConflictResolutionChoice::Both, UiLanguage::En) => "Kept both versions",
                (ConflictResolutionChoice::Both, UiLanguage::De) => "Beide Versionen behalten",
                (ConflictResolutionChoice::Merged, UiLanguage::Pl) => "Zapisano scalony plik",
                (ConflictResolutionChoice::Merged, UiLanguage::En) => "Saved merged file",
                (ConflictResolutionChoice::Merged, UiLanguage::De) => {
                    "Zusammengeführte Datei gespeichert"
                }
            }
            .to_string();
            let toast_id = self.next_id("toast");
            self.emit(ShellEvent::Toast {
                id: toast_id,
                message,
                tone: Some(ToastTone::Success),
                action_label: None,
                action_command_id: None,
            });
        }

        Ok(result)
    }

    pub(super) fn refresh_conflict_count(&mut self) {
        let copies = self.open.as_mut().map_or_else(Vec::new, |o| {
            let copies = conflict_copies(&mut o.vault);
            o.sync_events();
            copies
        });
        let count = copies.len();
        self.fs_tracker
            .watch(self.open.as_ref().map_or_else(HashSet::new, |open| {
                copies
                    .iter()
                    .flat_map(|(copy, original)| [copy, original])
                    .map(|path| open.vault.absolute_path(path))
                    .collect()
            }));
        self.conflict_originals = copies.into_iter().map(|(_, original)| original).collect();
        self.sync_status.conflict_count = count;
        if count > 0 {
            self.sync_status.state = SyncStateKind::Conflict;
        } else if self.sync_status.state == SyncStateKind::Conflict {
            self.sync_status.state = SyncStateKind::Local;
        }
    }

    /// Counts the conflict copies again and tells it ([`ShellEvent::SyncStatus`]).
    pub(super) fn emit_conflicts(&mut self) {
        self.refresh_conflict_count();
        self.emit(ShellEvent::SyncStatus {
            status: self.sync_status.clone(),
        });
    }

    pub(super) fn recent_vaults_with_availability(&self) -> Vec<RecentVault> {
        self.recent_vaults
            .iter()
            .cloned()
            .map(|mut rv| {
                rv.available = Some(self.fs.metadata(&rv.path).is_some_and(|m| m.is_dir()));
                rv
            })
            .collect()
    }

    pub(super) fn record_recent_vault(&mut self, name: &str, path: &str) {
        let opened = iso_date(self.clock.now_local().date());
        self.recent_vaults.retain(|v| v.path != path);
        self.recent_vaults.insert(
            0,
            RecentVault {
                name: name.to_string(),
                path: path.to_string(),
                last_opened: opened,
                sync_label: Some(self.sync_status.provider.clone()),
                available: Some(true),
            },
        );
        self.recent_vaults.truncate(10);
        self.bump_state_revision();
    }

    pub(super) fn dispatch_vault_lifecycle(
        &mut self,
        method: &str,
        params: JsonValue,
    ) -> Result<JsonValue, RpcError> {
        match method {
            "vault.open" => {
                let p: VaultOpenParams = parse_params::<rpc_method::VaultOpen>(method, params)?;
                reply::<rpc_method::VaultOpen>(method, self.open_vault(&p.path)?)
            }
            "vault.create" => {
                let p: VaultCreateParams = parse_params::<rpc_method::VaultCreate>(method, params)?;
                reply::<rpc_method::VaultCreate>(method, self.create_vault(&p.name, &p.path)?)
            }
            "vault.close" => reply::<rpc_method::VaultClose>(method, self.close_vault()),
            "vault.delete" => {
                let p: VaultDeleteParams = parse_params::<rpc_method::VaultDelete>(method, params)?;
                reply::<rpc_method::VaultDelete>(
                    method,
                    self.delete_vault(&p.path, p.delete_files)?,
                )
            }
            "vault.openDocs" => {
                let p: VaultOpenDocsParams =
                    parse_optional_params::<rpc_method::VaultOpenDocs>(method, params)?;
                reply::<rpc_method::VaultOpenDocs>(
                    method,
                    self.open_docs_vault(p.toggle, p.language)?,
                )
            }
            "vault.status" => reply::<rpc_method::VaultStatus>(method, self.vault_status()),
            "sync.status" => reply::<rpc_method::SyncStatus>(method, self.current_sync_status()),
            "sync.trigger" => reply::<rpc_method::SyncTrigger>(method, self.trigger_sync()),
            "conflicts.list" => {
                let ctx = self.view_context();
                let now_ms = self.clock.now_utc_ms();
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                let result = list_conflicts(&mut open.vault, &ctx, now_ms);
                open.sync_events();
                reply::<rpc_method::ConflictsList>(method, result)
            }
            "conflicts.resolve" => {
                let p: ConflictsResolveParams =
                    parse_params::<rpc_method::ConflictsResolve>(method, params)?;
                reply::<rpc_method::ConflictsResolve>(method, self.conflicts_resolve(&p)?)
            }
            _ => Err(RpcError::unknown_method(method)),
        }
    }
}

#[cfg(test)]
mod conflict_toast_tests {
    use super::*;

    #[test]
    fn polish_conflict_toast_has_one_few_and_many_forms() {
        let expected = [
            (1, "Wykryto 1 konflikt"),
            (2, "Wykryto 2 konflikty"),
            (4, "Wykryto 4 konflikty"),
            (5, "Wykryto 5 konfliktów"),
            (12, "Wykryto 12 konfliktów"),
            (14, "Wykryto 14 konfliktów"),
            (22, "Wykryto 22 konflikty"),
            (24, "Wykryto 24 konflikty"),
            (25, "Wykryto 25 konfliktów"),
            (112, "Wykryto 112 konfliktów"),
        ];
        for (count, text) in expected {
            assert_eq!(conflicts_detected_message(UiLanguage::Pl, count), text);
        }
    }

    #[test]
    fn english_and_german_conflict_toasts_have_one_and_other_forms() {
        for (count, en, de) in [
            (1, "Detected 1 conflict", "1 Konflikt erkannt"),
            (2, "Detected 2 conflicts", "2 Konflikte erkannt"),
            (5, "Detected 5 conflicts", "5 Konflikte erkannt"),
            (12, "Detected 12 conflicts", "12 Konflikte erkannt"),
            (22, "Detected 22 conflicts", "22 Konflikte erkannt"),
        ] {
            assert_eq!(conflicts_detected_message(UiLanguage::En, count), en);
            assert_eq!(conflicts_detected_message(UiLanguage::De, count), de);
        }
    }
}

#[cfg(test)]
mod tests {
    use brulion_vault::MemFs;
    use serde_json::json;

    use super::*;

    #[test]
    fn release_idle_memory_preserves_unsaved_editor_and_vault_state() {
        struct TempDictDir(std::path::PathBuf);
        impl Drop for TempDictDir {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let dict_dir =
            std::env::temp_dir().join(format!("brulion-shell-mem-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dict_dir);
        std::fs::create_dir_all(&dict_dir).expect("create dict dir");
        let _cleanup = TempDictDir(dict_dir.clone());
        let aff = brulion_spell::encode_dictionary_text(
            "SET ISO8859-2\nTRY aąbcćdeęfghijklłmnńoópqrsśtuvwxyzźż\n",
            b"ISO8859-2",
        )
        .expect("encode aff");
        let dic = brulion_spell::encode_dictionary_text("3\nzażółć\ngęślą\njaźń\n", b"ISO8859-2")
            .expect("encode dic");
        std::fs::write(dict_dir.join("pl_PL.aff"), aff).expect("write pl_PL.aff");
        std::fs::write(dict_dir.join("pl_PL.dic"), dic).expect("write pl_PL.dic");

        let fs = Arc::new(MemFs::new());
        assert!(fs.create_dir_all("/v"));
        assert!(fs.write_file("/v/Draft.md", b"- original\n", None));
        let config = ShellConfig {
            platform: PlatformKind::Linux,
            language: UiLanguage::Pl,
            vault_path: Some("/v".to_owned()),
            spell_dictionary_dirs: vec![dict_dir.to_string_lossy().into_owned()],
            spell_enabled: Some(true),
            spell_languages: Some(vec!["pl".to_owned()]),
            ..ShellConfig::default()
        };
        let clock = Arc::new(brulion_host::testing::FixedClock::new(
            jiff::civil::date(2026, 12, 25).at(10, 0, 0, 0),
            1_798_192_800_000,
        ));
        let mut shell = AppShell::new(fs, clock, config);

        // Open a page and keep an unsaved block edit in its editor session.
        let opened = shell
            .handle_rpc("editor.open", json!({ "pageId": "Draft.md" }))
            .expect("editor.open");
        let first_block_id = opened["blocks"][0]["id"]
            .as_str()
            .expect("first block id")
            .to_owned();
        shell
            .handle_rpc(
                "editor.command",
                json!({
                    "pageId": "Draft.md",
                    "command": { "type": "updateBlock", "blockId": first_block_id, "text": "zażółć unsaved" }
                }),
            )
            .expect("editor.command updateBlock");

        // Trigger dictionary compilation from disk via spell.check.
        let before = shell
            .handle_rpc("spell.check", json!({ "text": "zażółć gęślą jaźń błedne" }))
            .expect("spell.check before release");
        assert_eq!(before["enabled"], true);

        let before_blocks = shell
            .handle_rpc("editor.blocks", json!({ "pageId": "Draft.md" }))
            .expect("editor.blocks before release");
        let before_vault = shell
            .handle_rpc("vault.status", json!({}))
            .expect("vault.status before release");
        let _ = shell.drain_events();

        let unloaded = shell.release_idle_memory();
        assert_eq!(unloaded, 1, "disk-backed pl_PL dictionary should unload");
        assert_eq!(
            shell.release_idle_memory(),
            0,
            "second release is a no-op once unloaded"
        );

        let after_blocks = shell
            .handle_rpc("editor.blocks", json!({ "pageId": "Draft.md" }))
            .expect("editor.blocks after release");
        let after_vault = shell
            .handle_rpc("vault.status", json!({}))
            .expect("vault.status after release");
        assert_eq!(after_blocks, before_blocks);
        assert_eq!(after_blocks["blocks"][0]["text"], "zażółć unsaved");
        assert_eq!(after_vault, before_vault);

        // Spell check transparently reloads the dictionary and keeps Polish diacritics accurate.
        let after = shell
            .handle_rpc("spell.check", json!({ "text": "zażółć gęślą jaźń błedne" }))
            .expect("spell.check after release");
        assert_eq!(after["enabled"], true);
        let words: Vec<&str> = after["marks"]
            .as_array()
            .expect("marks")
            .iter()
            .filter_map(|m| m["word"].as_str())
            .collect();
        assert_eq!(words, vec!["błedne"]);
    }
}
