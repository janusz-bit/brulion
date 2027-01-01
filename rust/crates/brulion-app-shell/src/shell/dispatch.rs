//! Top-level JSON-RPC dispatch, bootstrap, vault status, and RPC framing helpers.

use brulion_markdown::is_encrypted_note_path;
use brulion_notebook::{DayNote, day_note};
use serde::de::DeserializeOwned;
use serde_json::Value as JsonValue;

use crate::device_store::SaveTrigger;
use crate::ext_registry::{
    extension_disabled_error, is_extension_enabled_for_vault, required_extension_for_rpc,
};
use crate::methods::{RpcMethod, rpc_method};
use crate::protocol::{BootstrapResult, RpcError, ShellEvent, VaultStatus};
use crate::theme::compute_css_variables_full;

use super::*;

pub(super) fn parse_json<T: DeserializeOwned>(value: JsonValue) -> Result<T, RpcError> {
    serde_json::from_value(value)
        .map_err(|e| RpcError::invalid_params(format!("Invalid RPC params: {e}")))
}

/// Reads the params of method `M` (its [`RpcMethod::Params`]) for the request named `method`.
pub(super) fn parse_params<M: RpcMethod>(
    method: &str,
    value: JsonValue,
) -> Result<M::Params, RpcError> {
    debug_assert_eq!(
        method,
        M::NAME,
        "the dispatcher arm uses another method's types"
    );
    parse_json(value)
}

/// [`parse_params`], taking a missing (`null`) params as an empty object.
pub(super) fn parse_optional_params<M: RpcMethod>(
    method: &str,
    value: JsonValue,
) -> Result<M::Params, RpcError> {
    let normalized = if value.is_null() {
        JsonValue::Object(serde_json::Map::new())
    } else {
        value
    };
    parse_params::<M>(method, normalized)
}

/// Writes the result of method `M` (its [`RpcMethod::Result`]) for the request named `method`.
/// RPC methods allowed while App Lock is engaged (strictly lock-screen rendering, unlock, and
/// safe read-only shell bootstrap; all vault/data/settings mutation RPCs are rejected).
/// `widgets.snapshot` is answered only when the locked form is asked for, which holds no task, day
/// or note: with it the widgets of the home screen stop showing the notebook.
pub(super) fn is_rpc_allowed_while_locked(method: &str) -> bool {
    matches!(
        method,
        "lock.status"
            | "lock.unlock"
            | "lock.lock"
            | "lock.activity"
            | "app.bootstrap"
            | "theme.getCssVariables"
            | "settings.get"
            | "vault.status"
            | "widgets.snapshot"
    )
}

pub(super) fn locked_error() -> RpcError {
    RpcError::locked(
        "Application is locked. Unlock before accessing vault data or changing settings.",
    )
}

pub(super) fn reply<M: RpcMethod>(method: &str, value: M::Result) -> Result<JsonValue, RpcError> {
    debug_assert_eq!(
        method,
        M::NAME,
        "the dispatcher arm uses another method's types"
    );
    serde_json::to_value(value)
        .map_err(|e| RpcError::internal(format!("Failed to encode RPC result: {e}")))
}

impl AppShell {
    pub(super) fn dispatch_rpc(
        &mut self,
        method: &str,
        params: JsonValue,
    ) -> Result<JsonValue, RpcError> {
        // (`lock.activity` first tells what was used.)
        let notes_just_locked = method != rpc_method::LockActivity::NAME && self.expire_secrets();
        self.check_rpc_allowed(method)?;
        match method {
            "app.bootstrap" => reply::<rpc_method::AppBootstrap>(method, self.bootstrap()),
            "vault.open" | "vault.create" | "vault.close" | "vault.delete" | "vault.openDocs"
            | "vault.status" | "sync.status" | "sync.trigger" | "conflicts.list"
            | "conflicts.resolve" => self.dispatch_vault_lifecycle(method, params),
            "tree.list"
            | "journal.list"
            | "journal.dayPage"
            | "page.read"
            | "page.write"
            | "page.append"
            | "page.unappend"
            | "page.create"
            | "page.followLink"
            | "page.backlinks"
            | "page.outline"
            | "page.richBlocks"
            | "page.toggleFavorite"
            | "page.setProperty"
            | "page.deleteProperty"
            | "journal.capture"
            | "journal.dayContext" => self.dispatch_pages(method, params),
            "page.rename"
            | "page.move"
            | "page.delete"
            | "page.merge"
            | "page.extract"
            | "page.createUnique"
            | "page.random"
            | "page.linkMention"
            | "page.saveAttachment"
            | "pages.listMeta"
            | "pages.bulkAction" => self.dispatch_page_ops(method, params),
            "folder.create" | "folder.rename" | "folder.move" | "folder.delete" => {
                self.dispatch_folders(method, params)
            }
            "editor.open" | "editor.blocks" | "editor.command" | "commands.list"
            | "commands.run" | "dates.parse" | "vim.feed" | "vim.reset" | "comments.list"
            | "comments.add" | "comments.resolve" | "comments.delete" | "spell.check"
            | "spell.checkBatch" | "spell.suggest" | "spell.addWord" | "spell.ignoreWord"
            | "spell.getConfig" | "spell.setConfig" | "writing.presets" | "writing.diff"
            | "writing.request" | "writing.finish" | "editor.blockRefs" | "editor.headings"
            | "editor.inputRule" | "editor.pasteHtml" | "table.mutate" | "table.exportCsv" => {
                self.dispatch_editor_commands(method, params, notes_just_locked)
            }
            "search.query"
            | "tags.list"
            | "graph.data"
            | "io.formats"
            | "io.exportPlan"
            | "canvas.read"
            | "canvas.save"
            | "replace.preview"
            | "replace.apply"
            | "replace.undo"
            | "attachments.list"
            | "drawing.list"
            | "drawing.read"
            | "drawing.save"
            | "drawing.importExcalidraw"
            | "canvas.list"
            | "bases.list"
            | "bases.evaluate"
            | "bases.save"
            | "bases.saveCells"
            | "properties.list"
            | "properties.manage"
            | "bookmarks.list"
            | "bookmarks.save"
            | "snippets.list"
            | "snippets.save"
            | "snippets.toggle"
            | "snippets.delete"
            | "hotkeys.list"
            | "hotkeys.set"
            | "hotkeys.resetAll"
            | "workspaces.list"
            | "workspaces.save"
            | "graph.saveConfig"
            | "format.convert"
            | "qr.encode"
            | "qr.receive"
            | "io.analyzeCsv"
            | "io.importFiles"
            | "io.exportPage"
            | "tags.rename"
            | "tags.blocks"
            | "search.savedList"
            | "search.save"
            | "search.delete" => self.dispatch_workspace_features(method, params),
            "tabs.state" | "tabs.open" | "tabs.close" | "tabs.select" | "tabs.pin" => {
                self.dispatch_tabs(method, params)
            }
            "theme.getCssVariables"
            | "theme.setAppearance"
            | "theme.resetLook"
            | "settings.get"
            | "settings.set"
            | "themes.list"
            | "themes.apply"
            | "vault.getConfig"
            | "vault.setConfig"
            | "layout.get"
            | "layout.set"
            | "layout.reset"
            | "media.modelsStatus"
            | "media.modelAction"
            | "widgets.snapshot"
            | "widgets.applyInbox" => self.dispatch_settings_theme(method, params),
            "lock.status"
            | "lock.unlock"
            | "lock.lock"
            | "lock.configure"
            | "lock.activity"
            | "encryption.status"
            | "encryption.unlockNote"
            | "encryption.lockNote"
            | "encryption.encryptNote"
            | "encryption.decryptNotePermanently"
            | "encryption.encryptInline"
            | "encryption.decryptInline" => self.dispatch_security(method, params),
            "agents.list" | "agents.send" | "agents.fork" | "agents.rename" | "agents.delete"
            | "agents.recordTurn" | "projects.list" => self.dispatch_agents(method, params),
            "extensions.list"
            | "extensions.toggle"
            | "extensions.runCommand"
            | "extensions.getSource"
            | "extensions.saveSource"
            | "extensions.restoreBuiltIn"
            | "macros.list"
            | "macros.save"
            | "macros.delete"
            | "macros.expand"
            | "extensions.approvalReview"
            | "extensions.approveVersion"
            | "extensions.getSettings"
            | "extensions.setSetting"
            | "extensions.resetSettings"
            | "extensions.contributions"
            | "extensions.activateContribution"
            | "extensions.answerQuestion"
            | "extensions.sandboxRenderView"
            | "extensions.sandboxEvalConsole"
            | "runtime.inspect"
            | "plugin.docs.list"
            | "plugin.docs.read"
            | "plugins.profile.get"
            | "plugins.profile.setDeviceOverride"
            | "plugins.toolsets.set"
            | "agents.presets.list"
            | "agents.presets.save"
            | "agents.presets.delete" => self.dispatch_extensions(method, params),
            "tasks.list"
            | "tasks.toggle"
            | "tasks.add"
            | "tasks.update"
            | "tasks.timeSummary"
            | "tasks.savedQueries"
            | "tasks.saveQuery"
            | "tasks.deleteQuery"
            | "calendar.range"
            | "notifications.list"
            | "notifications.markAllRead"
            | "reminders.snooze"
            | "reminders.dismissMissed" => self.dispatch_planning_reminders(method, params),
            "flashcards.due"
            | "flashcards.review"
            | "flashcards.undo"
            | "flashcards.stats"
            | "flashcards.getSettings"
            | "flashcards.saveSettings"
            | "flashcards.fitFsrs"
            | "flashcards.saveOcclusion"
            | "habits.summary"
            | "habits.toggle"
            | "habits.create"
            | "habits.update"
            | "habits.delete"
            | "habits.log"
            | "gym.summary"
            | "gym.logSet"
            | "gym.startPlan"
            | "gym.toggleExercise"
            | "gym.logWeight"
            | "gym.exercises" => self.dispatch_study_habits(method, params),
            "backups.list"
            | "backups.create"
            | "trash.list"
            | "trash.restore"
            | "trash.deletePermanent"
            | "trash.empty"
            | "history.list"
            | "history.read"
            | "history.restore"
            | "cleanup.scan"
            | "cleanup.trash"
            | "periodic.list"
            | "periodic.open"
            | "templates.list"
            | "templates.createPage"
            | "templates.saveFromPage"
            | "stats.summary"
            | "page.qr"
            | "templates.insert"
            | "backups.restore"
            | "backups.saveConfig"
            | "backups.delete"
            | "backups.runScheduled"
            | "backups.restoreFromFile" => self.dispatch_lifecycle_ops(method, params),
            _ => Err(RpcError::unknown_method(method)),
        }
    }

    /// Dispatch a JSON-RPC request given a pre-parsed `serde_json::Value` payload.
    pub fn handle_rpc(&mut self, method: &str, params: JsonValue) -> Result<JsonValue, RpcError> {
        let was_locked = self.security.is_locked();
        let result = self
            .dispatch_rpc(method, params)
            .map_err(|err| self.without_locked_text(err));
        let locked = self.security.is_locked();
        if locked != was_locked {
            self.emit(ShellEvent::LockChanged { locked });
        }
        self.follow_changed_agent_threads();
        // The request wrote a file in conflict, or a conflict copy: the list shown is another.
        if self.fs_tracker.take_watched_changed() {
            self.emit_conflicts();
        }
        // The index cache learns that notes changed (one comparison; the write itself is the
        // host's, off this path): its save is due ten minutes after the first unsaved change.
        self.note_index_changes();
        // Whatever the request changed in the device store is on the disk before it is answered
        // (`crate::device_store`); a failed save is the store's, not the request's.
        let _ = self.persist_device_store(SaveTrigger::Request);
        result
    }

    pub(super) fn note_index_changes(&mut self) {
        if let Some(open) = self.open.as_mut()
            && let Some(cache) = open.index_cache.as_mut()
        {
            cache.note_changes(&open.index, self.clock.monotonic_ms());
        }
    }

    /// Refuses `method` while the app is locked (unless it is one of the few a locked app
    /// answers) or when it belongs to a turned-off extension.
    pub(super) fn check_rpc_allowed(&self, method: &str) -> Result<(), RpcError> {
        if self.security.is_locked() && !is_rpc_allowed_while_locked(method) {
            return Err(locked_error());
        }
        if let Some(ext_id) = required_extension_for_rpc(method) {
            let vault_root = self.open.as_ref().map(|o| o.vault.root_path());
            if !is_extension_enabled_for_vault(&self.extension_enabled, vault_root, ext_id, None) {
                return Err(extension_disabled_error(ext_id, self.settings.language));
            }
        }
        Ok(())
    }

    /// Dispatch a JSON-RPC request from a raw JSON string and serialize the result back to JSON
    /// (used directly by `brulion-wasm` and string-framed transports).
    pub fn handle_rpc_json(&mut self, method: &str, params_json: &str) -> Result<String, RpcError> {
        let trimmed = params_json.trim();
        let params = if trimmed.is_empty() {
            JsonValue::Object(serde_json::Map::new())
        } else {
            serde_json::from_str::<JsonValue>(trimmed)
                .map_err(|e| RpcError::invalid_params(format!("Malformed JSON params: {e}")))?
        };
        let result = self.handle_rpc(method, params)?;
        serde_json::to_string(&result)
            .map_err(|e| RpcError::internal(format!("Failed to serialize RPC response: {e}")))
    }

    pub(super) fn bootstrap(&mut self) -> BootstrapResult {
        self.sync_translator();
        let (vault_path, vault_name) = match &self.open {
            Some(open) => (open.vault.root_path().to_string(), open.name.clone()),
            None => (String::new(), String::new()),
        };
        let in_docs = self.is_in_docs_vault();
        let today = self.clock.now_local().date();
        let is_today_encrypted = self
            .open
            .as_mut()
            .is_some_and(|open| matches!(day_note(&mut open.vault, today), DayNote::Encrypted(_)));
        let mut theme_css_vars = compute_css_variables_full(
            self.settings.dark,
            self.settings.new_look,
            &self.settings.light_surface,
            &self.settings.dark_surface,
            self.settings.accent,
            &self.settings.custom_accent,
            self.active_theme_layer.as_ref(),
        );
        if !self.security.is_locked() {
            let overlay = self.current_extension_overlay(self.settings.dark);
            for (k, v) in overlay.theme_vars {
                theme_css_vars.insert(k, v);
            }
        }
        BootstrapResult {
            platform: self.platform,
            language: self.settings.language,
            theme_css_vars,
            dark: self.settings.dark,
            new_look: self.settings.new_look,
            accent: self.settings.accent,
            outline_style: self.settings.outline_style,
            reduce_motion: self.settings.reduce_motion,
            theme_mode: self.settings.theme_mode,
            custom_accent: self.settings.custom_accent.clone(),
            light_surface: self.settings.light_surface.clone(),
            dark_surface: self.settings.dark_surface.clone(),
            interface_scale: self.settings.interface_scale,
            density: self.settings.density,
            ui_font: self.settings.ui_font.clone(),
            reading_font: self.settings.reading_font.clone(),
            mono_font: self.settings.mono_font.clone(),
            vault_path,
            vault_name,
            recent_vaults: self.recent_vaults_with_availability(),
            is_docs_vault: in_docs.then_some(true),
            previous_vault_path: in_docs.then(|| self.previous_user_vault.clone()).flatten(),
            today_encrypted: is_today_encrypted.then_some(true),
        }
    }

    pub(super) fn vault_status(&self) -> VaultStatus {
        let in_docs = self.is_in_docs_vault();
        match &self.open {
            Some(open) => {
                let encrypted_count = open
                    .vault
                    .files()
                    .iter()
                    .filter(|f| is_encrypted_note_path(&f.path))
                    .count();
                VaultStatus {
                    open: true,
                    path: open.vault.root_path().to_string(),
                    name: open.name.clone(),
                    page_count: open.vault.markdown_files().len() + encrypted_count,
                    recent_vaults: self.recent_vaults_with_availability(),
                    is_docs_vault: in_docs.then_some(true),
                    previous_vault_path: in_docs
                        .then(|| self.previous_user_vault.clone())
                        .flatten(),
                }
            }
            None => VaultStatus {
                open: false,
                path: String::new(),
                name: String::new(),
                page_count: 0,
                recent_vaults: self.recent_vaults_with_availability(),
                is_docs_vault: None,
                previous_vault_path: None,
            },
        }
    }
}
