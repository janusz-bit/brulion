//! Backups, trash, history snapshots, cleanup, periodic notes, templates, unwritten priming, stats, and page QR.

use std::collections::HashSet;
use std::sync::Arc;

use brulion_dates::{Now, clock_time};
use brulion_markdown::{is_encrypted_note_path, journal_date_from_path};
use brulion_notebook::dialect_config;
use brulion_util::paths;
use brulion_vault::ChangeSource;
use serde_json::Value as JsonValue;

use crate::editor::PageEditorSession;
use crate::lifecycle::{
    LifecycleContext, build_history_list, build_periodic_list, build_stats_summary,
    build_templates_list, build_trash_list, cleanup_scan_result,
    create_page_from_template_with_vars, delete_trash_permanently, empty_vault_trash,
    load_verified_snapshot, open_periodic_note, read_history_snapshot, restore_from_trash,
    save_template_from_page, scan_vault_cleanup, trash_cleanup_paths,
};
use crate::methods::rpc_method;
use crate::obsidian_features::{
    expand_template_for_insert_with_vars, restore_vault_backup, restore_vault_backup_from_file,
};
use crate::protocol::{
    BackupIntervalKind, BackupsCreateResult, BackupsDeleteParams, BackupsListResult,
    BackupsRestoreFromFileParams, BackupsRestoreParams, BackupsRunScheduledResult,
    BackupsSaveConfigParams, CleanupTrashParams, CleanupTrashResult, DestinationKind,
    HistorySnapshotParams, NavigateTarget, NotificationItem, NotificationKind, PageDetail,
    PageIdParams, PageQrParams, PageQrResult, PeriodicListParams, PeriodicOpenParams,
    PeriodicOpenResult, RpcError, ShellEvent, StatsSummaryParams, StatsSummaryResult,
    TemplateCreatePageParams, TemplateCreatePageResult, TemplateSaveFromPageParams,
    TemplateSaveFromPageResult, TemplatesInsertParams, ToastTone, TrashDeleteResult,
    TrashEmptyResult, TrashPathParams, TrashRestoreResult, UiLanguage, VaultChangeReason,
};
use crate::security::note_display_title;
use crate::store_file::with_newest;
use crate::study::keep_habit_days_of;
use crate::vault_ops::{ViewContext, build_page_detail, save_favorite};
use crate::views::{
    BackupCreateContext, create_vault_backup, delete_vault_backup, effective_backups_folder,
    list_vault_backups, run_scheduled_vault_backup, update_backup_config,
};

use super::*;

impl AppShell {
    pub(super) fn backups_list(&self) -> BackupsListResult {
        match &self.open {
            Some(open) => {
                let folder = effective_backups_folder(&open.vault, self.backups_folder.as_deref());
                list_vault_backups(self.fs.as_ref(), &open.vault, &folder, &open.name)
            }
            None => BackupsListResult {
                enabled: false,
                folder: self.backups_folder.clone().unwrap_or_default(),
                keep: brulion_backup::DEFAULT_KEEP,
                interval: BackupIntervalKind::Off,
                skip_if_unchanged: true,
                last_backup_at: None,
                backups: Vec::new(),
            },
        }
    }

    pub(super) fn backups_create(&mut self) -> Result<BackupsCreateResult, RpcError> {
        let now_local = self.clock.now_local();
        let now_utc_ms = self.clock.now_utc_ms();
        let tz = self.time_zone.clone();
        let language = self.settings.language;
        let backups_folder = self.backups_folder.clone();
        let fs = Arc::clone(&self.fs);

        let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
        let folder = effective_backups_folder(&open.vault, backups_folder.as_deref());
        let vault_name = open.name.clone();
        let result = create_vault_backup(
            fs.as_ref(),
            &mut open.vault,
            BackupCreateContext {
                folder: &folder,
                vault_name: &vault_name,
                now_local,
                now_utc_ms,
                tz: &tz,
                language,
            },
        )?;
        let toast_id = self.next_id("toast");
        self.emit(ShellEvent::Toast {
            id: toast_id,
            message: result.message.clone(),
            tone: Some(if result.created {
                ToastTone::Success
            } else {
                ToastTone::Warning
            }),
            action_label: None,
            action_command_id: None,
        });
        if result.created {
            let notif_id = self.next_id("notif-backup");
            let title = match self.settings.language {
                UiLanguage::Pl => "Utworzono kopię zapasową".to_string(),
                UiLanguage::En => "Backup completed".to_string(),
                UiLanguage::De => "Backup abgeschlossen".to_string(),
            };
            self.push_runtime_notification(NotificationItem {
                id: notif_id,
                kind: NotificationKind::Backup,
                title,
                body: result.message.clone(),
                timestamp: clock_time(now_local.time()),
                read: false,
                target: Some(NavigateTarget::destination(DestinationKind::Settings)),
            });
        }
        Ok(result)
    }

    pub(super) fn backups_run_scheduled(&mut self) -> Result<BackupsRunScheduledResult, RpcError> {
        let now_local = self.clock.now_local();
        let now_utc_ms = self.clock.now_utc_ms();
        let tz = self.time_zone.clone();
        let language = self.settings.language;
        let backups_folder = self.backups_folder.clone();
        let fs = Arc::clone(&self.fs);

        let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
        let folder = effective_backups_folder(&open.vault, backups_folder.as_deref());
        let vault_name = open.name.clone();
        let result = run_scheduled_vault_backup(
            fs.as_ref(),
            &mut open.vault,
            BackupCreateContext {
                folder: &folder,
                vault_name: &vault_name,
                now_local,
                now_utc_ms,
                tz: &tz,
                language,
            },
        )?;
        if result.created {
            let notif_id = self.next_id("notif-backup");
            let title = match self.settings.language {
                UiLanguage::Pl => "Automatyczna kopia zapasowa".to_string(),
                UiLanguage::En => "Scheduled backup completed".to_string(),
                UiLanguage::De => "Geplantes Backup abgeschlossen".to_string(),
            };
            self.push_runtime_notification(NotificationItem {
                id: notif_id,
                kind: NotificationKind::Backup,
                title,
                body: result.message.clone(),
                timestamp: clock_time(now_local.time()),
                read: false,
                target: Some(NavigateTarget::destination(DestinationKind::Settings)),
            });
        }
        Ok(result)
    }

    pub(super) fn stats_summary(
        &mut self,
        params: &StatsSummaryParams,
    ) -> Result<StatsSummaryResult, RpcError> {
        let today = self.clock.now_local().date();
        let override_content = match params
            .page_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(raw) => {
                let norm = normalize_page_id(raw)?;
                if is_encrypted_note_path(&norm) {
                    self.resolve_unlocked_encrypted_note(&norm)?
                        .map(|(plain, _)| plain)
                } else if let Some(open) = self.open.as_mut() {
                    // A journal day without a note is counted as what it starts with.
                    let (now, locale) = (
                        Now::new(self.clock.now_local(), self.time_zone.clone()),
                        self.settings.language.to_dates_locale(),
                    );
                    self.unwritten
                        .start_text(&mut open.vault, &norm, &now, locale)
                } else {
                    None
                }
            }
            None => None,
        };
        let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
        build_stats_summary(
            &mut open.vault,
            &open.index,
            &mut open.stats_cache,
            params,
            today,
            override_content.as_deref(),
            &mut self.stats_markdown_count_calls,
        )
    }

    pub(super) fn page_qr(&mut self, params: &PageQrParams) -> Result<PageQrResult, RpcError> {
        let norm = normalize_page_id(&params.page_id)?;
        let tz = self.time_zone.clone();
        if is_encrypted_note_path(&norm) {
            let (decrypted, _) = self
                .resolve_unlocked_encrypted_note(&norm)?
                .ok_or_else(|| {
                    RpcError::new(
                        "note_locked",
                        "Unlock the encrypted note before sharing via QR",
                    )
                })?;
            let config = self
                .open
                .as_ref()
                .map(|o| o.vault.config().clone())
                .unwrap_or_default();
            return crate::io_bridge::build_page_qr_for_content_with_options(
                &norm,
                &note_display_title(&norm),
                &decrypted,
                &config,
                &tz,
                params,
            );
        }
        let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
        crate::io_bridge::build_page_qr_with_options(&mut open.vault, &tz, params)
    }

    // ---- Wave 7A: Vault Lifecycle, Periodic Notes & Templates -----------------------------------

    pub(super) fn trash_restore(
        &mut self,
        raw_trash_path: &str,
    ) -> Result<TrashRestoreResult, RpcError> {
        let fs = Arc::clone(&self.fs);
        let language = self.settings.language;
        let (result, vault_path) = {
            let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
            let res = restore_from_trash(&mut open.vault, raw_trash_path)?;
            open.sync_events();
            let _ = with_newest(|| {
                keep_habit_days_of(
                    fs.as_ref(),
                    &mut open.vault,
                    &open.index,
                    &res.restored_path,
                    language,
                )
            });
            (res, open.vault.root_path().to_string())
        };
        self.emit(ShellEvent::VaultChanged {
            vault_path,
            reason: VaultChangeReason::Pages,
        });
        Ok(result)
    }

    pub(super) fn trash_delete_permanent(
        &mut self,
        raw_trash_path: &str,
    ) -> Result<TrashDeleteResult, RpcError> {
        let (result, vault_path) = {
            let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
            let res = delete_trash_permanently(&mut open.vault, raw_trash_path)?;
            open.sync_events();
            (res, open.vault.root_path().to_string())
        };
        self.emit(ShellEvent::VaultChanged {
            vault_path,
            reason: VaultChangeReason::Pages,
        });
        Ok(result)
    }

    pub(super) fn trash_empty(&mut self) -> Result<TrashEmptyResult, RpcError> {
        let (result, vault_path) = {
            let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
            let res = empty_vault_trash(&mut open.vault)?;
            open.sync_events();
            (res, open.vault.root_path().to_string())
        };
        self.emit(ShellEvent::VaultChanged {
            vault_path,
            reason: VaultChangeReason::Pages,
        });
        Ok(result)
    }

    pub(super) fn history_restore(
        &mut self,
        params: &HistorySnapshotParams,
    ) -> Result<PageDetail, RpcError> {
        let norm = normalize_page_id(&params.page_id)?;
        let snapshot_id = params.snapshot_id.trim();
        if snapshot_id.is_empty() {
            return Err(RpcError::invalid_params("snapshotId cannot be empty"));
        }
        let ctx = self.view_context();
        let (vault_path, is_journal, detail) = {
            let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
            let restored_content = load_verified_snapshot(&open.vault, &norm, snapshot_id)?;
            let dialect = dialect_config(open.vault.config());
            let is_journal = journal_date_from_path(&norm, &dialect).is_some();

            open.vault.set_history_reason("restore");
            let wrote = open
                .vault
                .write_text(&norm, &restored_content, ChangeSource::User);
            open.vault.set_history_reason("");
            if !wrote {
                return Err(RpcError::io(open.vault.error_string().to_string()));
            }
            open.sync_events();

            let content = open.vault.read_text(&norm).unwrap_or(restored_content);
            let session = self
                .sessions
                .entry(norm.clone())
                .or_insert_with(|| PageEditorSession::from_source(&content));
            session.sync_from_source(&content);
            let detail = build_page_detail(
                &mut open.vault,
                &open.index,
                session,
                &norm,
                &content,
                &open.favorites,
                &ctx,
            );
            (open.vault.root_path().to_string(), is_journal, detail)
        };
        self.emit(ShellEvent::VaultChanged {
            vault_path,
            reason: if is_journal {
                VaultChangeReason::Journal
            } else {
                VaultChangeReason::Pages
            },
        });
        Ok(detail)
    }

    /// What the clean-up offers at this moment: the notebook is compared with the disk first, as
    /// another program may have written into it a moment ago.
    pub(super) fn cleanup_scan(&mut self) -> Result<brulion_notebook::CleanupScan, RpcError> {
        let now = self.moment();
        let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
        let changed = !open.vault.rescan().is_empty();
        open.sync_events();
        let scan = scan_vault_cleanup(
            &mut open.vault,
            &open.index,
            &open.favorites,
            &mut self.security.open_to_cleanup(now),
        );
        if changed {
            let vault_path = open.vault.root_path().to_string();
            self.note_index_changes();
            self.emit(ShellEvent::VaultChanged {
                vault_path,
                reason: VaultChangeReason::Pages,
            });
        }
        Ok(scan)
    }

    pub(super) fn cleanup_trash(
        &mut self,
        params: &CleanupTrashParams,
    ) -> Result<CleanupTrashResult, RpcError> {
        // Not what was offered when the files were chosen: one may have got a link since.
        let offered = self.cleanup_scan()?;
        let (result, vault_path) = {
            let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
            let res = trash_cleanup_paths(&mut open.vault, params, &offered);
            if !res.trashed_paths.is_empty() {
                open.sync_notes_gone(self.fs.as_ref(), &res.trashed_paths);
                for path in &res.trashed_paths {
                    if open.favorites.remove(path) {
                        save_favorite(&mut open.vault, path, false);
                    }
                    self.sessions.remove(path);
                }
            }
            (res, open.vault.root_path().to_string())
        };
        if !result.trashed_paths.is_empty() {
            let removed: HashSet<&str> = result.trashed_paths.iter().map(String::as_str).collect();
            self.tabs.retain(|tab| {
                !(tab.target.destination == DestinationKind::Page
                    && tab
                        .target
                        .page_id
                        .as_deref()
                        .is_some_and(|id| removed.contains(id)))
            });
            self.ensure_valid_tabs();
            self.emit(ShellEvent::VaultChanged {
                vault_path,
                reason: VaultChangeReason::Pages,
            });
        }
        Ok(result)
    }

    pub(super) fn periodic_open(
        &mut self,
        params: &PeriodicOpenParams,
    ) -> Result<PeriodicOpenResult, RpcError> {
        // Opening makes no file (`open_periodic_note`): there is no change to tell of.
        let ctx = self.lifecycle_context();
        let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
        open_periodic_note(&mut open.vault, params, &ctx)
    }

    pub(super) fn macros_expand_with_runtime(
        &mut self,
        params: &crate::protocol::MacrosExpandParams,
    ) -> crate::protocol::MacrosExpandResult {
        let raw = params.source.trim();
        let inner = raw
            .strip_prefix("{{")
            .and_then(|s| s.strip_suffix("}}"))
            .unwrap_or(raw)
            .trim();
        let local = self.clock.now_local();
        let lang = self.settings.language;

        if !self.is_locked()
            && let Some(ext_rest) = inner.strip_prefix("ext:")
            && let Some(open) = self.open.as_mut()
        {
            let mut split = ext_rest.trim().splitn(2, char::is_whitespace);
            let target = split.next().unwrap_or("");
            let args = split.next().unwrap_or("").trim();
            let (ext_id, macro_name) = target.split_once('/').unwrap_or((target, ""));
            let ext_id = ext_id.trim();
            let macro_name = macro_name.trim();
            let root = open.vault.root_path().to_string();
            let outcome = self.ext_runtime.eval_wasm_macro(
                Arc::clone(&self.fs),
                Arc::clone(&self.clock),
                self.time_zone.clone(),
                &root,
                &open.vault,
                &open.index,
                &self.extension_enabled,
                ext_id,
                macro_name,
                args,
                params.page_path.as_deref(),
                params.page_title.as_deref(),
                lang,
            );
            match outcome {
                crate::ext_overlay::WasmEvalOutcome::Ok {
                    id,
                    title,
                    built_in,
                    text,
                } => {
                    return crate::protocol::MacrosExpandResult {
                        ok: true,
                        expanded: text,
                        state: "ok".into(),
                        extension_id: Some(id),
                        extension_title: Some(title),
                        extension_path: None,
                        built_in,
                        message: None,
                    };
                }
                crate::ext_overlay::WasmEvalOutcome::UnknownEntry {
                    id,
                    title,
                    built_in,
                } => {
                    return crate::protocol::MacrosExpandResult {
                        ok: false,
                        expanded: raw.to_owned(),
                        state: "unknown".into(),
                        extension_id: Some(id),
                        extension_title: Some(title),
                        extension_path: None,
                        built_in,
                        message: Some(format!("Unknown macro '{macro_name}' in '{ext_id}'.")),
                    };
                }
                crate::ext_overlay::WasmEvalOutcome::Disabled {
                    id,
                    title,
                    built_in,
                } => {
                    return crate::protocol::MacrosExpandResult {
                        ok: false,
                        expanded: raw.to_owned(),
                        state: "off".into(),
                        extension_id: Some(id),
                        extension_title: Some(title.clone()),
                        extension_path: None,
                        built_in,
                        message: Some(format!(
                            "Extension '{title}' is switched off on this device."
                        )),
                    };
                }
                crate::ext_overlay::WasmEvalOutcome::NotApproved { id, title, path } => {
                    return crate::protocol::MacrosExpandResult {
                        ok: false,
                        expanded: raw.to_owned(),
                        state: "approval".into(),
                        extension_id: Some(id),
                        extension_title: Some(title),
                        extension_path: Some(path),
                        built_in: false,
                        message: Some("Extension code requires approval before running.".into()),
                    };
                }
                crate::ext_overlay::WasmEvalOutcome::Error {
                    id,
                    title,
                    built_in,
                    message,
                } => {
                    return crate::protocol::MacrosExpandResult {
                        ok: false,
                        expanded: raw.to_owned(),
                        state: "error".into(),
                        extension_id: Some(id),
                        extension_title: Some(title),
                        extension_path: None,
                        built_in,
                        message: Some(message),
                    };
                }
                crate::ext_overlay::WasmEvalOutcome::NotInstalled => {}
            }
        }

        let root = self.open.as_ref().map(|o| o.vault.root_path().to_owned());
        let index = self.open.as_ref().map(|o| &o.index);
        crate::extensions_m9b::macros_expand(
            self.fs.as_ref(),
            root.as_deref(),
            index,
            &self.extension_enabled,
            params,
            lang,
            local.date(),
            local.time(),
        )
    }

    pub(super) fn templates_insert_with_vars(
        &mut self,
        params: &TemplatesInsertParams,
    ) -> Result<crate::protocol::TemplatesInsertResult, RpcError> {
        let now = self.clock.now_local();
        let locked = self.is_locked();
        let fs = Arc::clone(&self.fs);
        let clock = Arc::clone(&self.clock);
        let tz = self.time_zone.clone();
        let lang = self.settings.language;
        let enabled = &self.extension_enabled;
        let ext_runtime = &mut self.ext_runtime;
        let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
        let root = open.vault.root_path().to_string();
        let template_path = paths::normalize(params.template_path.trim());
        let page_path = params.page_id.as_deref();
        let page_title = params.title.as_deref();
        if locked || page_path.is_some_and(is_encrypted_note_path) {
            return expand_template_for_insert_with_vars(
                &mut open.vault,
                &open.index,
                params,
                now,
                None,
            );
        }
        let raw = open
            .vault
            .read_text(&template_path)
            .ok_or_else(|| RpcError::not_found(format!("Template not found: {template_path}")))?;
        let title = params
            .title
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .or_else(|| {
                params.page_id.as_deref().map(|pid| {
                    open.index
                        .note(pid)
                        .map(|n| n.title.clone())
                        .unwrap_or_else(|| paths::page_title(pid).to_string())
                })
            })
            .unwrap_or_else(|| "Untitled".to_string());
        let runtime_cell = std::cell::RefCell::new(ext_runtime);
        let vault_ref = &open.vault;
        let index_ref = &open.index;
        let resolver = |ext_id: &str, var_name: &str, args: &str| -> Option<String> {
            let mut rt = runtime_cell.borrow_mut();
            match rt.eval_wasm_variable(
                Arc::clone(&fs),
                Arc::clone(&clock),
                tz.clone(),
                &root,
                vault_ref,
                index_ref,
                enabled,
                ext_id,
                var_name,
                args,
                page_path,
                page_title,
                Some(now),
                Some(&template_path),
                lang,
            ) {
                crate::ext_overlay::WasmEvalOutcome::Ok { text, .. } => Some(text),
                _ => None,
            }
        };
        let (expanded, cursor_byte_offset) =
            crate::obsidian_features::expand_template_text_with_vars(
                &raw,
                &title,
                now,
                Some(&resolver),
            );
        let cursor_offset =
            cursor_byte_offset.map(|b| expanded[..b.min(expanded.len())].encode_utf16().count());
        Ok(crate::protocol::TemplatesInsertResult {
            expanded,
            cursor_offset,
        })
    }

    pub(super) fn prime_unwritten_today(&mut self, today: jiff::civil::Date) {
        let Some(open) = self.open.as_mut() else {
            return;
        };
        let path = brulion_notebook::journals::day_note(&mut open.vault, today)
            .to_open()
            .to_owned();
        self.prime_unwritten_path(&path);
    }

    pub(super) fn prime_unwritten_path(&mut self, norm: &str) {
        if self.is_locked() || is_encrypted_note_path(norm) {
            return;
        }
        let (now, locale) = self.now_and_locale();
        let fs = Arc::clone(&self.fs);
        let clock = Arc::clone(&self.clock);
        let tz = self.time_zone.clone();
        let lang = self.settings.language;
        let enabled = &self.extension_enabled;
        let ext_runtime = &mut self.ext_runtime;
        let Some(open) = self.open.as_mut() else {
            return;
        };
        if open.vault.exists(norm) {
            return;
        }
        let root = open.vault.root_path().to_string();
        let template_path = paths::normalize(&open.vault.config().journal_template);
        let raw_template = if template_path.is_empty() {
            None
        } else {
            open.vault.read_text(&template_path)
        };
        let Some(raw_template) = raw_template else {
            return;
        };
        let Some(day) = brulion_markdown::journal_date_from_path(
            norm,
            &brulion_notebook::dialect_config(open.vault.config()),
        ) else {
            return;
        };
        let runtime_cell = std::cell::RefCell::new(ext_runtime);
        let vault_ref = &open.vault;
        let index_ref = &open.index;
        let resolver = |ext_id: &str, var_name: &str, args: &str| -> Option<String> {
            let mut rt = runtime_cell.borrow_mut();
            match rt.eval_wasm_variable(
                Arc::clone(&fs),
                Arc::clone(&clock),
                tz.clone(),
                &root,
                vault_ref,
                index_ref,
                enabled,
                ext_id,
                var_name,
                args,
                Some(norm),
                Some(paths::page_title(norm)),
                Some(day.to_datetime(now.datetime.time())),
                Some(template_path.as_str()),
                lang,
            ) {
                crate::ext_overlay::WasmEvalOutcome::Ok { text, .. } => Some(text),
                _ => None,
            }
        };
        let resolved_cache =
            std::cell::RefCell::new(std::collections::HashMap::<String, String>::new());
        {
            let _ = brulion_markdown::templates::apply_template(
                &raw_template,
                &brulion_markdown::templates::TemplateVars {
                    now: day.to_datetime(now.datetime.time()),
                    title: paths::page_title(norm),
                    locale,
                    end: None,
                    variable: Some(&|ext_id: &str, var_name: &str, args: &str| {
                        let key = format!("{ext_id}\0{var_name}\0{args}");
                        if let Some(v) = resolved_cache.borrow().get(&key) {
                            return Some(v.clone());
                        }
                        let v = resolver(ext_id, var_name, args)?;
                        resolved_cache.borrow_mut().insert(key, v.clone());
                        Some(v)
                    }),
                },
            );
        }
        let resolved_cache = resolved_cache.into_inner();
        let cached_resolver = |ext_id: &str, var_name: &str, args: &str| -> Option<String> {
            resolved_cache
                .get(&format!("{ext_id}\0{var_name}\0{args}"))
                .cloned()
        };
        let _ = self.unwritten.start_text_with_vars(
            &mut open.vault,
            norm,
            &now,
            locale,
            Some(&cached_resolver),
        );
    }

    pub(super) fn templates_create_page(
        &mut self,
        params: &TemplateCreatePageParams,
    ) -> Result<TemplateCreatePageResult, RpcError> {
        let ctx = self.lifecycle_context();
        let default_mode = self.settings.default_note_mode;
        let locked = self.is_locked();
        let fs = Arc::clone(&self.fs);
        let clock = Arc::clone(&self.clock);
        let tz = self.time_zone.clone();
        let lang = self.settings.language;
        let enabled = &self.extension_enabled;
        let ext_runtime = &mut self.ext_runtime;
        let (result, vault_path) = {
            let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
            let root = open.vault.root_path().to_string();
            let template_path = paths::normalize(params.template_path.trim());
            let page_title = params.title.trim();
            let res = if locked {
                create_page_from_template_with_vars(
                    &mut open.vault,
                    params,
                    default_mode,
                    &ctx,
                    None,
                )?
            } else {
                let raw_template = open.vault.read_text(&template_path).ok_or_else(|| {
                    RpcError::not_found(format!("Template not found: {template_path}"))
                })?;
                let resolved_cache =
                    std::cell::RefCell::new(std::collections::HashMap::<String, String>::new());
                {
                    let runtime_cell = std::cell::RefCell::new(ext_runtime);
                    let vault_ref = &open.vault;
                    let index_ref = &open.index;
                    let _ = brulion_markdown::templates::apply_template(
                        &raw_template,
                        &brulion_markdown::templates::TemplateVars {
                            now: ctx.now_local,
                            title: page_title,
                            locale: lang.to_dates_locale(),
                            end: None,
                            variable: Some(&|ext_id: &str, var_name: &str, args: &str| {
                                let key = format!("{ext_id}\0{var_name}\0{args}");
                                if let Some(v) = resolved_cache.borrow().get(&key) {
                                    return Some(v.clone());
                                }
                                let mut rt = runtime_cell.borrow_mut();
                                match rt.eval_wasm_variable(
                                    Arc::clone(&fs),
                                    Arc::clone(&clock),
                                    tz.clone(),
                                    &root,
                                    vault_ref,
                                    index_ref,
                                    enabled,
                                    ext_id,
                                    var_name,
                                    args,
                                    None,
                                    Some(page_title),
                                    Some(ctx.now_local),
                                    Some(&template_path),
                                    lang,
                                ) {
                                    crate::ext_overlay::WasmEvalOutcome::Ok { text, .. } => {
                                        resolved_cache.borrow_mut().insert(key, text.clone());
                                        Some(text)
                                    }
                                    _ => None,
                                }
                            }),
                        },
                    );
                }
                let resolved_cache = resolved_cache.into_inner();
                let cached_resolver =
                    |ext_id: &str, var_name: &str, args: &str| -> Option<String> {
                        resolved_cache
                            .get(&format!("{ext_id}\0{var_name}\0{args}"))
                            .cloned()
                    };
                create_page_from_template_with_vars(
                    &mut open.vault,
                    params,
                    default_mode,
                    &ctx,
                    Some(&cached_resolver),
                )?
            };
            open.sync_events();
            (res, open.vault.root_path().to_string())
        };
        self.emit(ShellEvent::VaultChanged {
            vault_path,
            reason: VaultChangeReason::Pages,
        });
        Ok(result)
    }

    pub(super) fn templates_save_from_page(
        &mut self,
        params: &TemplateSaveFromPageParams,
    ) -> Result<TemplateSaveFromPageResult, RpcError> {
        let (result, vault_path) = {
            let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
            let res = save_template_from_page(&mut open.vault, params)?;
            open.sync_events();
            (res, open.vault.root_path().to_string())
        };
        self.emit(ShellEvent::VaultChanged {
            vault_path,
            reason: VaultChangeReason::Pages,
        });
        Ok(result)
    }

    pub(super) fn lifecycle_context(&self) -> LifecycleContext {
        LifecycleContext {
            now_local: self.clock.now_local(),
            tz: self.time_zone.clone(),
            language: self.settings.language,
        }
    }

    pub(super) fn view_context(&self) -> ViewContext {
        ViewContext {
            today: self.clock.now_local().date(),
            tz: self.time_zone.clone(),
            language: self.settings.language,
        }
    }

    pub(super) fn dispatch_lifecycle_ops(
        &mut self,
        method: &str,
        params: JsonValue,
    ) -> Result<JsonValue, RpcError> {
        match method {
            "backups.list" => reply::<rpc_method::BackupsList>(method, self.backups_list()),
            "backups.create" => reply::<rpc_method::BackupsCreate>(method, self.backups_create()?),
            "trash.list" => {
                let tz = self.time_zone.clone();
                let open = self.require_vault()?;
                reply::<rpc_method::TrashList>(method, build_trash_list(&open.vault, &tz))
            }
            "trash.restore" => {
                let p: TrashPathParams = parse_params::<rpc_method::TrashRestore>(method, params)?;
                reply::<rpc_method::TrashRestore>(method, self.trash_restore(&p.trash_path)?)
            }
            "trash.deletePermanent" => {
                let p: TrashPathParams =
                    parse_params::<rpc_method::TrashDeletePermanent>(method, params)?;
                reply::<rpc_method::TrashDeletePermanent>(
                    method,
                    self.trash_delete_permanent(&p.trash_path)?,
                )
            }
            "trash.empty" => reply::<rpc_method::TrashEmpty>(method, self.trash_empty()?),
            "history.list" => {
                let p: PageIdParams = parse_params::<rpc_method::HistoryList>(method, params)?;
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                reply::<rpc_method::HistoryList>(
                    method,
                    build_history_list(&mut open.vault, &p.page_id)?,
                )
            }
            "history.read" => {
                let p: HistorySnapshotParams =
                    parse_params::<rpc_method::HistoryRead>(method, params)?;
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                reply::<rpc_method::HistoryRead>(
                    method,
                    read_history_snapshot(&mut open.vault, &p)?,
                )
            }
            "history.restore" => {
                let p: HistorySnapshotParams =
                    parse_params::<rpc_method::HistoryRestore>(method, params)?;
                reply::<rpc_method::HistoryRestore>(method, self.history_restore(&p)?)
            }
            "cleanup.scan" => {
                reply::<rpc_method::CleanupScan>(method, cleanup_scan_result(self.cleanup_scan()?))
            }
            "cleanup.trash" => {
                let p: CleanupTrashParams =
                    parse_params::<rpc_method::CleanupTrash>(method, params)?;
                reply::<rpc_method::CleanupTrash>(method, self.cleanup_trash(&p)?)
            }
            "periodic.list" => {
                let p: PeriodicListParams =
                    parse_optional_params::<rpc_method::PeriodicList>(method, params)?;
                let ctx = self.lifecycle_context();
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                reply::<rpc_method::PeriodicList>(
                    method,
                    build_periodic_list(&mut open.vault, &p, &ctx),
                )
            }
            "periodic.open" => {
                let p: PeriodicOpenParams =
                    parse_params::<rpc_method::PeriodicOpen>(method, params)?;
                reply::<rpc_method::PeriodicOpen>(method, self.periodic_open(&p)?)
            }
            "templates.list" => {
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                reply::<rpc_method::TemplatesList>(method, build_templates_list(&mut open.vault))
            }
            "templates.createPage" => {
                let p: TemplateCreatePageParams =
                    parse_params::<rpc_method::TemplatesCreatePage>(method, params)?;
                reply::<rpc_method::TemplatesCreatePage>(method, self.templates_create_page(&p)?)
            }
            "templates.saveFromPage" => {
                let p: TemplateSaveFromPageParams =
                    parse_params::<rpc_method::TemplatesSaveFromPage>(method, params)?;
                reply::<rpc_method::TemplatesSaveFromPage>(
                    method,
                    self.templates_save_from_page(&p)?,
                )
            }
            "stats.summary" => {
                let p: StatsSummaryParams =
                    parse_optional_params::<rpc_method::StatsSummary>(method, params)?;
                reply::<rpc_method::StatsSummary>(method, self.stats_summary(&p)?)
            }
            "page.qr" => {
                let p: PageQrParams = parse_params::<rpc_method::PageQr>(method, params)?;
                reply::<rpc_method::PageQr>(method, self.page_qr(&p)?)
            }
            "templates.insert" => {
                let p: TemplatesInsertParams =
                    parse_params::<rpc_method::TemplatesInsert>(method, params)?;
                reply::<rpc_method::TemplatesInsert>(method, self.templates_insert_with_vars(&p)?)
            }
            "backups.restore" => {
                let p: BackupsRestoreParams =
                    parse_params::<rpc_method::BackupsRestore>(method, params)?;
                let fs = Arc::clone(&self.fs);
                let backups_override = self.backups_folder.clone();
                let (result, vault_path) = {
                    let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                    let folder = effective_backups_folder(&open.vault, backups_override.as_deref());
                    let res = restore_vault_backup(
                        fs.as_ref(),
                        &mut open.vault,
                        &mut open.index,
                        &folder,
                        &p,
                    )?;
                    (res, open.vault.root_path().to_string())
                };
                if !result.dry_run {
                    self.sessions.clear();
                    self.reload_spell_dictionary();
                    self.emit(ShellEvent::VaultChanged {
                        vault_path,
                        reason: VaultChangeReason::Pages,
                    });
                }
                reply::<rpc_method::BackupsRestore>(method, result)
            }
            "backups.saveConfig" => {
                let p: BackupsSaveConfigParams =
                    parse_params::<rpc_method::BackupsSaveConfig>(method, params)?;
                {
                    let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                    update_backup_config(&mut open.vault, &p)?;
                }
                reply::<rpc_method::BackupsSaveConfig>(method, self.backups_list())
            }
            "backups.delete" => {
                let p: BackupsDeleteParams =
                    parse_params::<rpc_method::BackupsDelete>(method, params)?;
                let fs = Arc::clone(&self.fs);
                let backups_override = self.backups_folder.clone();
                let open = self.open.as_ref().ok_or_else(RpcError::vault_not_open)?;
                let folder = effective_backups_folder(&open.vault, backups_override.as_deref());
                reply::<rpc_method::BackupsDelete>(
                    method,
                    delete_vault_backup(
                        fs.as_ref(),
                        &open.vault,
                        &folder,
                        &open.name,
                        &p.backup_name,
                    )?,
                )
            }
            "backups.runScheduled" => {
                reply::<rpc_method::BackupsRunScheduled>(method, self.backups_run_scheduled()?)
            }
            "backups.restoreFromFile" => {
                let p: BackupsRestoreFromFileParams =
                    parse_params::<rpc_method::BackupsRestoreFromFile>(method, params)?;
                let dry_run = p.dry_run.unwrap_or(false);
                let safety_backup_name = if !dry_run && p.create_safety_backup.unwrap_or(true) {
                    self.backups_create()
                        .ok()
                        .and_then(|r| r.backup.map(|b| b.name))
                } else {
                    None
                };
                let fs = Arc::clone(&self.fs);
                let (result, vault_path) = {
                    let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                    let res = restore_vault_backup_from_file(
                        fs.as_ref(),
                        &mut open.vault,
                        &mut open.index,
                        &p,
                        safety_backup_name,
                    )?;
                    (res, open.vault.root_path().to_string())
                };
                if !result.dry_run {
                    self.sessions.clear();
                    self.reload_spell_dictionary();
                    self.emit(ShellEvent::VaultChanged {
                        vault_path,
                        reason: VaultChangeReason::Pages,
                    });
                }
                reply::<rpc_method::BackupsRestoreFromFile>(method, result)
            }
            _ => Err(RpcError::unknown_method(method)),
        }
    }
}
