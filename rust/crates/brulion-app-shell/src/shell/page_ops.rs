//! Page relocation, deletion, trash, merge/extract, attachments, and bulk page actions.

use std::collections::HashMap;
use std::sync::Arc;

use brulion_markdown::{is_encrypted_note_path, journal_date_from_path, resolve_note_mode};
use brulion_notebook::{
    PathProblemKind, Relocation, delete_path, dialect_config, encrypted_page_at, move_path,
    planned_page, rename_page,
};
use brulion_util::paths;
use brulion_vault::{ChangeSource, Vault};
use jiff::tz::TimeZone;
use serde_json::Value as JsonValue;

use crate::editor::PageEditorSession;
use crate::editor_extras::follow_comment_rename;
use crate::methods::rpc_method;
use crate::obsidian_features::{
    create_unique_note_path, extract_selection_in_vault, link_unlinked_mention,
    merge_pages_in_vault, pick_random_page, save_base64_attachment,
};
use crate::protocol::{
    DestinationKind, PageCreateUniqueParams, PageDeleteResult, PageDetail, PageExtractParams,
    PageExtractResult, PageIdParams, PageLinkMentionParams, PageMergeParams, PageMergeResult,
    PageMoveParams, PageRandomParams, PageRenameParams, PageSaveAttachmentParams, PageWriteParams,
    PagesBulkActionKind, PagesBulkActionParams, PagesBulkActionResult, PagesListMetaParams,
    RpcError, ShellEvent, VaultChangeReason,
};
use crate::security::SecurityState;
use crate::study::habit_of_page;
use crate::vault_ops::{build_page_detail, resolve_folder_path, save_favorite};

use super::*;

pub(super) fn migrate_relocated_page_state(
    open: &mut OpenVault,
    sessions: &mut HashMap<String, PageEditorSession>,
    security: &mut SecurityState,
    tz: &TimeZone,
    old_path: &str,
    new_path: &str,
    rewritten: &[String],
) {
    if new_path != old_path {
        if open.favorites.remove(old_path) {
            save_favorite(&mut open.vault, old_path, false);
            save_favorite(&mut open.vault, new_path, true);
            open.favorites.insert(new_path.to_string());
        }
        if let Some(session) = sessions.remove(old_path) {
            sessions.insert(new_path.to_string(), session);
        }
        follow_comment_rename(&mut open.vault, old_path, new_path, tz);
        security.renamed(old_path, new_path);
    }
    // Re-sync any pages whose links were rewritten by `relocate`.
    for rewritten_path in rewritten {
        if let Some(session) = sessions.get_mut(rewritten_path)
            && let Some(updated_text) = open.vault.read_text(rewritten_path)
        {
            session.sync_from_source(&updated_text);
        }
    }
}

/// After `encryption.encryptNote` wrote `encrypted` and deleted `plain`: no plaintext copy of the
/// note stays on this device (docs/SYNC-ENCRYPTION.md, "Encrypting a note: history and comments").
///
/// * The version history's snapshots of `plain` (each earlier save, and the one taken as the file
///   was deleted) are purged: `history.list`/`history.read` of the old path find nothing.
/// * The note's comments follow it to `encrypted`, as on a rename (comments on `.mdenc` notes are
///   plaintext sidecars by design, written by their author), but lose their `quote` — the one
///   field that copies the note's own text — and the history of each such comment file, which
///   held the quote too, is purged.
pub(super) fn purge_plaintext_traces(
    vault: &mut Vault,
    plain: &str,
    encrypted: &str,
    tz: &TimeZone,
) {
    let comment_ids: Vec<String> = {
        let mut store = brulion_comments::CommentStore::new(&mut *vault, tz.clone());
        store
            .all()
            .into_iter()
            .filter(|c| c.note == plain)
            .map(|c| c.id)
            .collect()
    };
    if !comment_ids.is_empty() {
        follow_comment_rename(vault, plain, encrypted, tz);
    }
    for id in &comment_ids {
        let file = brulion_comments::comment_file(id);
        if let Some(raw) = vault.read_text(&file)
            && let Some(stripped) = strip_frontmatter_key(&raw, "quote")
            && !vault.write_text(&file, &stripped, ChangeSource::User)
        {
            log::warn!(
                "cannot drop the quote of comment {id}: {}",
                vault.error_string()
            );
        }
    }
    purge_page_history(vault, plain);
    if let Some(history) = vault.history().cloned() {
        for id in &comment_ids {
            history.remove(&brulion_comments::comment_file(id));
        }
    }
}

/// Deletes every snapshot of `page` from this device's version history (nothing without one).
pub(super) fn purge_page_history(vault: &Vault, page: &str) {
    if let Some(history) = vault.history()
        && !history.remove(page)
    {
        log::warn!("cannot purge the version history of {page}");
    }
}

/// `text` without its frontmatter's `key:` lines (any case), or `None` when it has none.
/// Every other byte, line endings included, stays as it was.
pub(super) fn strip_frontmatter_key(text: &str, key: &str) -> Option<String> {
    let first_end = text.find('\n')?;
    if text[..first_end].trim_end_matches('\r') != "---" {
        return None;
    }
    let mut out = String::with_capacity(text.len());
    out.push_str(&text[..=first_end]);
    let mut at = first_end + 1;
    let mut removed = false;
    while at < text.len() {
        let end = text[at..].find('\n').map_or(text.len(), |i| at + i + 1);
        let line = &text[at..end];
        let trimmed = line.trim();
        if trimmed == "---" {
            out.push_str(&text[at..]);
            return removed.then_some(out);
        }
        let named = trimmed
            .split_once(':')
            .is_some_and(|(k, _)| k.trim().eq_ignore_ascii_case(key));
        if named {
            removed = true;
        } else {
            out.push_str(line);
        }
        at = end;
    }
    None
}

impl AppShell {
    pub(super) fn page_rename(
        &mut self,
        params: &PageRenameParams,
    ) -> Result<PageDetail, RpcError> {
        let old_path = normalize_page_id(&params.page_id)?;
        let new_title = params.title.trim();
        if new_title.is_empty() {
            return Err(RpcError::invalid_params("New page title cannot be empty"));
        }
        let enc_plaintext = (is_encrypted_note_path(&old_path)
            && self.security.unlocked_note(&old_path).is_some())
        .then(|| self.encrypted_text_to_change(&old_path).ok())
        .flatten();
        let fs = Arc::clone(&self.fs);
        let (habit, reloc) = {
            let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
            let habit = habit_of_page(fs.as_ref(), &mut open.vault, &open.index, &old_path);
            let reloc = rename_page(
                &mut open.vault,
                Some(&open.index),
                &old_path,
                new_title,
                false,
                ChangeSource::User,
                None,
            );
            (habit, reloc)
        };
        let detail =
            self.finish_page_relocation(&old_path, reloc, "rename", enc_plaintext.as_deref())?;
        if let Some(open) = &mut self.open {
            let language = self.settings.language;
            rename_habit_with_page(fs.as_ref(), open, habit, &detail.title, language);
        }
        Ok(detail)
    }

    pub(super) fn page_move(&mut self, params: &PageMoveParams) -> Result<PageDetail, RpcError> {
        let old_path = normalize_page_id(&params.page_id)?;
        let enc_plaintext = (is_encrypted_note_path(&old_path)
            && self.security.unlocked_note(&old_path).is_some())
        .then(|| self.encrypted_text_to_change(&old_path).ok())
        .flatten();
        let reloc = {
            let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
            let target_folder = resolve_folder_path(&params.folder_id, open.vault.config())?;
            move_path(
                &mut open.vault,
                Some(&open.index),
                &old_path,
                &target_folder,
                ChangeSource::User,
                None,
            )
        };
        self.finish_page_relocation(&old_path, reloc, "move", enc_plaintext.as_deref())
    }

    /// Moves a relocated note's state (favourite, editor session, comments, security cache)
    /// from `old_path` to `new_path`; see [`migrate_relocated_page_state`].
    pub(super) fn migrate_relocated_page(
        &mut self,
        old_path: &str,
        new_path: &str,
        rewritten: &[String],
    ) -> Result<(), RpcError> {
        let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
        migrate_relocated_page_state(
            open,
            &mut self.sessions,
            &mut self.security,
            &self.time_zone,
            old_path,
            new_path,
            rewritten,
        );
        Ok(())
    }

    pub(super) fn finish_page_relocation(
        &mut self,
        old_path: &str,
        reloc: Relocation,
        verb: &str,
        enc_plaintext: Option<&str>,
    ) -> Result<PageDetail, RpcError> {
        let ctx = self.view_context();
        if reloc.path.is_empty() || !reloc.problem.is_ok() {
            return match reloc.problem.kind {
                PathProblemKind::Missing => {
                    Err(RpcError::not_found(format!("Page not found: {old_path}")))
                }
                _ => {
                    let detail = if !reloc.problem.detail.is_empty() {
                        reloc.problem.detail
                    } else if !reloc.problem.name.is_empty() {
                        reloc.problem.name
                    } else {
                        format!("{:?}", reloc.problem.kind)
                    };
                    Err(RpcError::invalid_params(format!(
                        "Cannot {verb} page '{old_path}': {detail}"
                    )))
                }
            };
        }

        let (vault_path, new_path) = {
            let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
            let new_path = reloc.path;
            reconcile_habits_after_relocation(
                self.fs.as_ref(),
                open,
                old_path,
                &new_path,
                enc_plaintext,
                self.settings.language,
            );
            migrate_relocated_page_state(
                open,
                &mut self.sessions,
                &mut self.security,
                &self.time_zone,
                old_path,
                &new_path,
                &reloc.rewritten,
            );
            (open.vault.root_path().to_string(), new_path)
        };

        if is_encrypted_note_path(&new_path) {
            let detail = self.page_read(&new_path)?;
            let resolved_title = detail.title.clone();
            self.retarget_tabs(old_path, &new_path, &resolved_title);
            self.emit(ShellEvent::VaultChanged {
                vault_path,
                reason: VaultChangeReason::Pages,
            });
            return Ok(detail);
        }

        let detail = {
            let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
            let content = open.vault.read_text(&new_path).unwrap_or_default();
            let session = self
                .sessions
                .entry(new_path.clone())
                .or_insert_with(|| PageEditorSession::from_source(&content));
            session.sync_from_source(&content);
            build_page_detail(
                &mut open.vault,
                &open.index,
                session,
                &new_path,
                &content,
                &open.favorites,
                &ctx,
            )
        };
        let resolved_title = detail.title.clone();
        self.retarget_tabs(old_path, &new_path, &resolved_title);
        self.emit(ShellEvent::VaultChanged {
            vault_path,
            reason: VaultChangeReason::Pages,
        });
        Ok(detail)
    }

    pub(super) fn page_delete(&mut self, raw_page_id: &str) -> Result<PageDeleteResult, RpcError> {
        let page = self.trash_page(raw_page_id)?;
        if page.deleted {
            self.follow_deleted_pages(std::slice::from_ref(&page.page_id))?;
        }
        Ok(page)
    }

    /// Moves a page to the trash; [`Self::follow_deleted_pages`] is to be called next, once for
    /// all the pages deleted together.
    pub(super) fn trash_page(&mut self, raw_page_id: &str) -> Result<PageDeleteResult, RpcError> {
        let norm = normalize_page_id(raw_page_id)?;
        let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
        let deleted = delete_path(&mut open.vault, &norm, ChangeSource::User);
        if deleted.trash_path.is_empty() {
            if deleted.problem.kind == PathProblemKind::Missing {
                return Ok(PageDeleteResult {
                    deleted: false,
                    page_id: norm,
                });
            }
            return Err(RpcError::io(deleted.problem.detail));
        }
        Ok(PageDeleteResult {
            deleted: true,
            page_id: norm,
        })
    }

    /// The index, the habits, the favourites and the tabs after pages went to the trash.
    pub(super) fn follow_deleted_pages(&mut self, paths: &[String]) -> Result<(), RpcError> {
        let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
        open.sync_notes_gone(self.fs.as_ref(), paths);
        for path in paths {
            self.forget_deleted_page(path)?;
        }
        Ok(())
    }

    pub(super) fn forget_deleted_page(&mut self, path: &str) -> Result<(), RpcError> {
        let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
        if open.favorites.remove(path) {
            save_favorite(&mut open.vault, path, false);
        }
        self.sessions.remove(path);
        self.security.lock_page(path);
        let vault_path = open.vault.root_path().to_string();

        let active_removed_pos = self.tabs.iter().position(|tab| {
            tab.id == self.active_tab_id
                && tab.target.destination == DestinationKind::Page
                && tab.target.page_id.as_deref() == Some(path)
        });
        self.tabs.retain(|tab| {
            !(tab.target.destination == DestinationKind::Page
                && tab.target.page_id.as_deref() == Some(path))
        });
        if let Some(pos) = active_removed_pos
            && !self.tabs.is_empty()
        {
            let next_idx = pos.saturating_sub(1).min(self.tabs.len() - 1);
            self.active_tab_id = self.tabs[next_idx].id.clone();
        }
        self.ensure_valid_tabs();
        self.emit(ShellEvent::VaultChanged {
            vault_path,
            reason: VaultChangeReason::Pages,
        });
        Ok(())
    }

    pub(super) fn dispatch_page_ops(
        &mut self,
        method: &str,
        params: JsonValue,
    ) -> Result<JsonValue, RpcError> {
        match method {
            "page.rename" => {
                let p: PageRenameParams = parse_params::<rpc_method::PageRename>(method, params)?;
                reply::<rpc_method::PageRename>(method, self.page_rename(&p)?)
            }
            "page.move" => {
                let p: PageMoveParams = parse_params::<rpc_method::PageMove>(method, params)?;
                reply::<rpc_method::PageMove>(method, self.page_move(&p)?)
            }
            "page.delete" => {
                let p: PageIdParams = parse_params::<rpc_method::PageDelete>(method, params)?;
                reply::<rpc_method::PageDelete>(method, self.page_delete(&p.page_id)?)
            }
            "page.merge" => {
                let p: PageMergeParams = parse_params::<rpc_method::PageMerge>(method, params)?;
                let src_norm = paths::normalize(&p.source_page_id);
                let (target_id, updated_links, deleted_source, vault_path) = {
                    let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                    let (t, u, d) = merge_pages_in_vault(
                        self.fs.as_ref(),
                        &mut open.vault,
                        &mut open.index,
                        &p,
                    )?;
                    // The merged-away page lives on in the target: its favourite follows it there,
                    // as on a rename, rather than pointing at the trash.
                    if d && open.favorites.remove(&src_norm) {
                        save_favorite(&mut open.vault, &src_norm, false);
                        if open.favorites.insert(t.clone()) {
                            save_favorite(&mut open.vault, &t, true);
                        }
                    }
                    (t, u, d, open.vault.root_path().to_string())
                };
                if deleted_source {
                    self.sessions.remove(&src_norm);
                }
                self.sessions.remove(&target_id);
                let target_page = self.page_read(&target_id)?;
                if deleted_source {
                    self.merge_tabs_into(&src_norm, &target_id, &target_page.title);
                }
                self.emit(ShellEvent::VaultChanged {
                    vault_path,
                    reason: VaultChangeReason::Pages,
                });
                reply::<rpc_method::PageMerge>(
                    method,
                    PageMergeResult {
                        target_page,
                        updated_links,
                        deleted_source,
                    },
                )
            }
            "page.extract" => {
                let p: PageExtractParams = parse_params::<rpc_method::PageExtract>(method, params)?;
                let (source_id, created_id, vault_path) = {
                    let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                    let title = p.title.trim();
                    if !title.is_empty() {
                        let folder = p.folder_id.as_deref().map(paths::normalize);
                        let plan = planned_page(&mut open.vault, title, folder.as_deref());
                        if plan.existing && is_encrypted_note_path(&plan.path) {
                            return Err(RpcError::invalid_params(format!(
                                "Cannot extract to '{title}': encrypted page already exists ({})",
                                plan.path
                            )));
                        }
                        if !plan.wanted.is_empty() {
                            let plain_base = open.vault.existing_case(&plan.wanted);
                            let next_plain = paths::unique_path(&plain_base, |candidate| {
                                let spelled = open.vault.existing_case(candidate);
                                open.vault.exists(&spelled)
                                    || open
                                        .vault
                                        .fs()
                                        .metadata(&open.vault.absolute_path(&spelled))
                                        .is_some()
                            });
                            if let Some(enc) = encrypted_page_at(&mut open.vault, &next_plain) {
                                return Err(RpcError::invalid_params(format!(
                                    "Cannot extract to '{title}': encrypted page already exists ({enc})"
                                )));
                            }
                        }
                    }
                    let (s, c) = extract_selection_in_vault(&mut open.vault, &mut open.index, &p)?;
                    (s, c, open.vault.root_path().to_string())
                };
                self.sessions.remove(&source_id);
                let source_page = self.page_read(&source_id)?;
                let created_page = self.page_read(&created_id)?;
                self.emit(ShellEvent::VaultChanged {
                    vault_path,
                    reason: VaultChangeReason::Pages,
                });
                reply::<rpc_method::PageExtract>(
                    method,
                    PageExtractResult {
                        source_page,
                        created_page,
                    },
                )
            }
            "page.createUnique" => {
                let p: PageCreateUniqueParams =
                    parse_optional_params::<rpc_method::PageCreateUnique>(method, params)?;
                let now = self.clock.now_local();
                let fs = Arc::clone(&self.fs);
                let (created_path, vault_path) = {
                    let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                    let path = create_unique_note_path(
                        fs.as_ref(),
                        &mut open.vault,
                        &mut open.index,
                        now,
                        p.title_suffix.as_deref(),
                        p.folder.as_deref(),
                        p.template_path.as_deref(),
                    )?;
                    (path, open.vault.root_path().to_string())
                };
                let page = self.page_read(&created_path)?;
                self.emit(ShellEvent::VaultChanged {
                    vault_path,
                    reason: VaultChangeReason::Pages,
                });
                reply::<rpc_method::PageCreateUnique>(method, page)
            }
            "page.random" => {
                let p: PageRandomParams =
                    parse_optional_params::<rpc_method::PageRandom>(method, params)?;
                self.id_counter = self.id_counter.wrapping_add(1);
                let seed = self
                    .clock
                    .monotonic_ms()
                    .wrapping_add(self.id_counter.wrapping_mul(2_654_435_761));
                let open = self.require_vault()?;
                reply::<rpc_method::PageRandom>(method, pick_random_page(&open.index, &p, seed))
            }
            "page.linkMention" => {
                let p: PageLinkMentionParams =
                    parse_params::<rpc_method::PageLinkMention>(method, params)?;
                let (result, vault_path) = {
                    let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                    let res = link_unlinked_mention(&mut open.vault, &mut open.index, &p)?;
                    (res, open.vault.root_path().to_string())
                };
                if result.linked {
                    self.sessions.remove(&result.source_page_id);
                    self.emit(ShellEvent::VaultChanged {
                        vault_path,
                        reason: VaultChangeReason::Pages,
                    });
                }
                reply::<rpc_method::PageLinkMention>(method, result)
            }
            "page.saveAttachment" => {
                let p: PageSaveAttachmentParams =
                    parse_params::<rpc_method::PageSaveAttachment>(method, params)?;
                if let Some(page) = &p.for_page_id {
                    self.page_text_for_write(&normalize_page_id(page)?)?;
                }
                if let Some(raw_folder) = p.folder_id.as_deref() {
                    let (root, resolved) = {
                        let open = self.require_vault()?;
                        (
                            open.vault.root_path().to_string(),
                            resolve_folder_path(raw_folder, open.vault.config())?,
                        )
                    };
                    if !resolved.is_empty() {
                        validate_no_symlink_components(self.fs.as_ref(), &root, &resolved)?;
                    }
                }
                let fs = Arc::clone(&self.fs);
                let (result, vault_path) = {
                    let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                    let res =
                        save_base64_attachment(fs.as_ref(), &mut open.vault, &mut open.index, &p)?;
                    (res, open.vault.root_path().to_string())
                };
                if let Some(pid) = &p.page_id {
                    self.sessions.remove(&paths::normalize(pid));
                }
                self.emit(ShellEvent::VaultChanged {
                    vault_path,
                    reason: VaultChangeReason::Pages,
                });
                reply::<rpc_method::PageSaveAttachment>(method, result)
            }
            "pages.listMeta" => {
                let p: PagesListMetaParams =
                    parse_optional_params::<rpc_method::PagesListMeta>(method, params)?;
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                reply::<rpc_method::PagesListMeta>(
                    method,
                    crate::editor_views_m6b::build_pages_list_meta(
                        &mut open.vault,
                        &open.index,
                        &open.favorites,
                        p.query.as_deref(),
                    ),
                )
            }
            "pages.bulkAction" => {
                let p: PagesBulkActionParams =
                    parse_params::<rpc_method::PagesBulkAction>(method, params)?;
                let mut affected = 0usize;
                let mut deleted_page_ids = Vec::new();
                match p.action {
                    PagesBulkActionKind::AddTag => {
                        let clean_tag = p
                            .tag
                            .as_deref()
                            .unwrap_or("")
                            .trim()
                            .trim_start_matches('#')
                            .trim()
                            .to_owned();
                        if clean_tag.is_empty() {
                            return Err(RpcError::invalid_params("Tag must not be empty"));
                        }
                        let clean_key = brulion_util::unicode::to_lower(
                            &brulion_util::unicode::nfc(&clean_tag),
                        );
                        for pid in &p.page_ids {
                            if is_encrypted_note_path(pid) {
                                continue;
                            }
                            let existing_and_mode = {
                                let open =
                                    self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                                let dialect = dialect_config(open.vault.config());
                                let is_journal = journal_date_from_path(pid, &dialect).is_some();
                                open.vault.read_text(pid).map(|body| {
                                    let mode = resolve_note_mode(&body, is_journal, &dialect).mode;
                                    (body, mode)
                                })
                            };
                            if let Some((body, mode)) = existing_and_mode {
                                let already_has_tag =
                                    brulion_markdown::find_note_tags(&body).iter().any(|t| {
                                        brulion_util::unicode::to_lower(
                                            &brulion_util::unicode::nfc(&t.name),
                                        ) == clean_key
                                    });
                                if !already_has_tag {
                                    let marker = format!("#{clean_tag}");
                                    let trimmed = body.trim_end();
                                    let next = match mode {
                                        brulion_markdown::NoteMode::Outline => {
                                            if trimmed.is_empty() {
                                                format!("- {marker}\n")
                                            } else {
                                                format!("{trimmed}\n- {marker}\n")
                                            }
                                        }
                                        brulion_markdown::NoteMode::Document => {
                                            if trimmed.is_empty() {
                                                format!("{marker}\n")
                                            } else {
                                                format!("{trimmed}\n\n{marker}\n")
                                            }
                                        }
                                    };
                                    self.page_write(&PageWriteParams {
                                        page_id: pid.clone(),
                                        content: next,
                                        title: None,
                                        base_content: None,
                                        vault_path: None,
                                    })?;
                                    affected += 1;
                                }
                            }
                        }
                    }
                    PagesBulkActionKind::Favorite | PagesBulkActionKind::Unfavorite => {
                        let want = matches!(p.action, PagesBulkActionKind::Favorite);
                        let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                        for pid in &p.page_ids {
                            let norm = brulion_util::paths::normalize(pid);
                            let changed = if want {
                                open.favorites.insert(norm.clone())
                            } else {
                                open.favorites.remove(&norm)
                            };
                            if changed {
                                save_favorite(&mut open.vault, &norm, want);
                                affected += 1;
                            }
                        }
                    }
                    PagesBulkActionKind::Delete => {
                        let mut deleted = Vec::new();
                        for pid in p.page_ids {
                            if let Ok(page) = self.trash_page(&pid) {
                                affected += 1;
                                if page.deleted {
                                    deleted.push(page.page_id);
                                    deleted_page_ids.push(pid);
                                }
                            }
                        }
                        self.follow_deleted_pages(&deleted)?;
                    }
                }
                reply::<rpc_method::PagesBulkAction>(
                    method,
                    PagesBulkActionResult {
                        affected,
                        deleted_page_ids,
                        message: format!("Updated {affected} pages"),
                    },
                )
            }
            _ => Err(RpcError::unknown_method(method)),
        }
    }
}
