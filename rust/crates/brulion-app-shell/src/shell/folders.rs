//! Folder creation, renaming, moving, deletion, and path/symlink safety checks.

use std::sync::Arc;

use brulion_notebook::{
    PathProblemKind, Relocation, create_folder, delete_path, move_path, rename_folder,
};
use brulion_util::paths;
use brulion_vault::{ChangeSource, TRASH_FOLDER, VaultFs};
use serde_json::Value as JsonValue;

use crate::methods::rpc_method;
use crate::protocol::{
    FolderCreateParams, FolderCreateResult, FolderDeleteParams, FolderDeleteResult,
    FolderMoveParams, FolderRelocateResult, FolderRenameParams, RpcError, ShellEvent,
    VaultChangeReason,
};
use crate::vault_ops::{
    folder_meta_for_path, resolve_folder_path, save_favorite, validate_relative_folder_input,
};

use super::*;

/// The state a note carries besides its file, moved from `old_path` to `new_path` after the
/// note was renamed or moved (`page.rename`, `page.move` and `page.write`'s title rename alike):
/// its favourite mark, its editor session, its comments, the security cache (an unlocked
/// `.mdenc` note, its remembered password and decrypted inline fragments), and the sessions of
/// the notes whose links the relocation rewrote. Nothing changes when the path stayed the same.
pub(super) fn is_protected_folder_path(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    let trash_lower = TRASH_FOLDER.to_ascii_lowercase();
    paths::is_ignored(path)
        || path.split('/').any(|seg| seg.starts_with('.'))
        || lower == trash_lower
        || lower.starts_with(&format!("{trash_lower}/"))
        || lower == ".brulion"
        || lower.starts_with(".brulion/")
        || lower == ".git"
        || lower.starts_with(".git/")
}

pub(super) fn validate_no_symlink_components(
    fs: &dyn VaultFs,
    vault_root: &str,
    rel_path: &str,
) -> Result<(), RpcError> {
    let root = vault_root.trim_end_matches(['/', '\\']);
    let mut current = String::from(root);
    for seg in rel_path.split('/') {
        if seg.is_empty() {
            continue;
        }
        current.push('/');
        current.push_str(seg);
        if let Some(meta) = fs.metadata(&current)
            && meta.is_symlink
        {
            return Err(RpcError::invalid_params(format!(
                "Refusing operation through symlinked folder '{rel_path}'"
            )));
        }
    }
    Ok(())
}

pub(super) fn validate_mutable_folder_source(
    fs: &dyn VaultFs,
    open: &mut OpenVault,
    raw: &str,
) -> Result<String, RpcError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(RpcError::invalid_params("Folder path cannot be empty"));
    }
    validate_relative_folder_input(trimmed)?;
    let norm = resolve_folder_path(trimmed, open.vault.config())?;
    if norm.is_empty() {
        return Err(RpcError::invalid_params(
            "Cannot modify the vault root folder",
        ));
    }
    if is_protected_folder_path(&norm) {
        return Err(RpcError::invalid_params(format!(
            "Cannot modify protected directory '{norm}'"
        )));
    }
    let root = open.vault.root_path().to_string();
    validate_no_symlink_components(fs, &root, &norm)?;
    let spelled = open.vault.existing_case(&norm);
    if is_protected_folder_path(&spelled) {
        return Err(RpcError::invalid_params(format!(
            "Cannot modify protected directory '{spelled}'"
        )));
    }
    validate_no_symlink_components(fs, &root, &spelled)?;
    match open.vault.stat(&spelled) {
        None => Err(RpcError::not_found(format!("Folder not found: {spelled}"))),
        Some(st) if !st.is_dir => Err(RpcError::invalid_params(format!(
            "Path is not a folder: '{spelled}'"
        ))),
        Some(_) => Ok(spelled),
    }
}

impl AppShell {
    pub(super) fn folder_create(
        &mut self,
        params: &FolderCreateParams,
    ) -> Result<FolderCreateResult, RpcError> {
        let name = params.name.trim();
        if name.is_empty() {
            return Err(RpcError::invalid_params("Folder name cannot be empty"));
        }
        validate_relative_folder_input(name)?;

        let ctx = self.view_context();
        let (vault_path, result) = {
            let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
            let parent = match params.parent_folder_id.as_deref() {
                Some(raw_parent) => resolve_folder_path(raw_parent, open.vault.config())?,
                None => String::new(),
            };
            let raw_path = if parent.is_empty() {
                name.to_string()
            } else {
                format!("{parent}/{name}")
            };
            let created = create_folder(&mut open.vault, &raw_path);
            if created.path.is_empty() || !created.problem.is_ok() {
                let reason = if !created.problem.detail.is_empty() {
                    created.problem.detail
                } else if !created.problem.name.is_empty() {
                    created.problem.name
                } else {
                    format!("{:?}", created.problem.kind)
                };
                return match created.problem.kind {
                    PathProblemKind::Failed => Err(RpcError::io(format!(
                        "Cannot create folder '{raw_path}': {reason}"
                    ))),
                    _ => Err(RpcError::invalid_params(format!(
                        "Cannot create folder '{raw_path}': {reason}"
                    ))),
                };
            }
            open.sync_events();
            let dummy = format!("{}/_.md", created.path);
            let (folder_id, folder_name, _) =
                folder_meta_for_path(&dummy, open.vault.config(), ctx.language);
            let vault_path = open.vault.root_path().to_string();
            (
                vault_path,
                FolderCreateResult {
                    folder_id,
                    folder_name,
                    path: created.path,
                },
            )
        };
        self.emit(ShellEvent::VaultChanged {
            vault_path,
            reason: VaultChangeReason::Pages,
        });
        Ok(result)
    }

    pub(super) fn folder_rename(
        &mut self,
        params: &FolderRenameParams,
    ) -> Result<FolderRelocateResult, RpcError> {
        let new_name = params.name.trim();
        if new_name.is_empty() {
            return Err(RpcError::invalid_params("Folder name cannot be empty"));
        }
        if new_name.contains('/') || new_name.contains('\\') {
            return Err(RpcError::invalid_params(
                "Folder name cannot contain path separators; use folder.move to relocate",
            ));
        }
        if new_name == "." || new_name == ".." || new_name.starts_with('.') {
            return Err(RpcError::invalid_params(
                "Folder name cannot start with '.' or be '.' / '..'",
            ));
        }
        if is_protected_folder_path(new_name) {
            return Err(RpcError::invalid_params(format!(
                "Cannot rename folder to protected name '{new_name}'"
            )));
        }

        let fs = Arc::clone(&self.fs);
        let (spelled_from, moved_files, reloc) = {
            let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
            let spelled_from =
                validate_mutable_folder_source(fs.as_ref(), open, &params.folder_id)?;
            let prefix = format!("{spelled_from}/");
            let moved_files: Vec<String> = open
                .vault
                .files()
                .into_iter()
                .filter(|f| f.path.starts_with(&prefix))
                .map(|f| f.path)
                .collect();
            let reloc = rename_folder(
                &mut open.vault,
                Some(&open.index),
                &spelled_from,
                new_name,
                false,
                ChangeSource::User,
                None,
            );
            (spelled_from, moved_files, reloc)
        };
        self.finish_folder_relocation(&spelled_from, moved_files, reloc, "rename")
    }

    pub(super) fn folder_move(
        &mut self,
        params: &FolderMoveParams,
    ) -> Result<FolderRelocateResult, RpcError> {
        let fs = Arc::clone(&self.fs);
        let (spelled_from, moved_files, reloc) = {
            let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
            let spelled_from =
                validate_mutable_folder_source(fs.as_ref(), open, &params.folder_id)?;
            let raw_target = resolve_folder_path(&params.target_folder_id, open.vault.config())?;
            let target = if raw_target.is_empty() {
                String::new()
            } else {
                if is_protected_folder_path(&raw_target) {
                    return Err(RpcError::invalid_params(format!(
                        "Cannot move folder into protected directory '{raw_target}'"
                    )));
                }
                let root = open.vault.root_path().to_string();
                validate_no_symlink_components(fs.as_ref(), &root, &raw_target)?;
                let spelled_target = open.vault.existing_case(&raw_target);
                if is_protected_folder_path(&spelled_target) {
                    return Err(RpcError::invalid_params(format!(
                        "Cannot move folder into protected directory '{spelled_target}'"
                    )));
                }
                validate_no_symlink_components(fs.as_ref(), &root, &spelled_target)?;
                if let Some(st) = open.vault.stat(&spelled_target)
                    && !st.is_dir
                {
                    return Err(RpcError::invalid_params(format!(
                        "Target path is not a folder: '{spelled_target}'"
                    )));
                }
                let from_lower = spelled_from.to_lowercase();
                let target_lower = spelled_target.to_lowercase();
                if target_lower == from_lower || target_lower.starts_with(&format!("{from_lower}/"))
                {
                    return Err(RpcError::invalid_params(
                        "Cannot move a folder into itself or one of its subfolders",
                    ));
                }
                spelled_target
            };
            let prefix = format!("{spelled_from}/");
            let moved_files: Vec<String> = open
                .vault
                .files()
                .into_iter()
                .filter(|f| f.path.starts_with(&prefix))
                .map(|f| f.path)
                .collect();
            let reloc = move_path(
                &mut open.vault,
                Some(&open.index),
                &spelled_from,
                &target,
                ChangeSource::User,
                None,
            );
            (spelled_from, moved_files, reloc)
        };
        self.finish_folder_relocation(&spelled_from, moved_files, reloc, "move")
    }

    pub(super) fn finish_folder_relocation(
        &mut self,
        old_path: &str,
        moved_files: Vec<String>,
        reloc: Relocation,
        verb: &str,
    ) -> Result<FolderRelocateResult, RpcError> {
        if reloc.path.is_empty() || !reloc.problem.is_ok() {
            return match reloc.problem.kind {
                PathProblemKind::Missing => {
                    Err(RpcError::not_found(format!("Folder not found: {old_path}")))
                }
                PathProblemKind::Failed => {
                    let detail = if !reloc.problem.detail.is_empty() {
                        reloc.problem.detail
                    } else {
                        "filesystem operation failed".to_string()
                    };
                    Err(RpcError::io(format!(
                        "Cannot {verb} folder '{old_path}': {detail}"
                    )))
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
                        "Cannot {verb} folder '{old_path}': {detail}"
                    )))
                }
            };
        }

        let ctx = self.view_context();
        let new_path = reloc.path;
        let old_prefix = format!("{old_path}/");
        let pairs: Vec<(String, String)> = moved_files
            .into_iter()
            .filter_map(|old_file| {
                let tail = old_file.strip_prefix(&old_prefix)?;
                Some((old_file.clone(), format!("{new_path}/{tail}")))
            })
            .collect();

        let (vault_path, folder_id, folder_name) = {
            let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
            open.sync_events();
            for (old_file, new_file) in &pairs {
                migrate_relocated_page_state(
                    open,
                    &mut self.sessions,
                    &mut self.security,
                    &self.time_zone,
                    old_file,
                    new_file,
                    &[],
                );
            }
            for rewritten_path in &reloc.rewritten {
                if let Some(session) = self.sessions.get_mut(rewritten_path)
                    && let Some(updated_text) = open.vault.read_text(rewritten_path)
                {
                    session.sync_from_source(&updated_text);
                }
            }
            let dummy = format!("{new_path}/_.md");
            let (folder_id, folder_name, _) =
                folder_meta_for_path(&dummy, open.vault.config(), ctx.language);
            (open.vault.root_path().to_string(), folder_id, folder_name)
        };

        self.retarget_folder_tabs(old_path, &new_path);
        self.emit(ShellEvent::VaultChanged {
            vault_path,
            reason: VaultChangeReason::Pages,
        });
        Ok(FolderRelocateResult {
            old_path: old_path.to_string(),
            path: new_path,
            folder_id,
            folder_name,
            rewritten: reloc.rewritten,
            not_utf8: reloc.not_utf8,
        })
    }

    pub(super) fn folder_delete(
        &mut self,
        params: &FolderDeleteParams,
    ) -> Result<FolderDeleteResult, RpcError> {
        let fs = Arc::clone(&self.fs);
        let (spelled_from, removed_files, deleted) = {
            let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
            let spelled_from =
                validate_mutable_folder_source(fs.as_ref(), open, &params.folder_id)?;
            let prefix = format!("{spelled_from}/");
            let removed_files: Vec<String> = open
                .vault
                .files()
                .into_iter()
                .filter(|f| f.path.starts_with(&prefix))
                .map(|f| f.path)
                .collect();
            let deleted = delete_path(&mut open.vault, &spelled_from, ChangeSource::User);
            (spelled_from, removed_files, deleted)
        };
        if deleted.trash_path.is_empty() {
            if deleted.problem.kind == PathProblemKind::Missing {
                return Ok(FolderDeleteResult {
                    deleted: false,
                    path: spelled_from,
                    trash_path: String::new(),
                });
            }
            return Err(RpcError::io(format!(
                "Cannot delete folder '{spelled_from}': {}",
                deleted.problem.detail
            )));
        }

        let vault_path = {
            let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
            open.sync_notes_gone(self.fs.as_ref(), &removed_files);
            for path in &removed_files {
                if open.favorites.remove(path) {
                    save_favorite(&mut open.vault, path, false);
                }
                self.sessions.remove(path);
                self.security.lock_page(path);
            }
            open.vault.root_path().to_string()
        };

        let prefix = format!("{spelled_from}/");
        let active_removed_pos = self
            .tabs
            .iter()
            .position(|tab| tab.id == self.active_tab_id && tab_references_prefix(tab, &prefix));
        self.tabs.retain(|tab| !tab_references_prefix(tab, &prefix));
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
        Ok(FolderDeleteResult {
            deleted: true,
            path: spelled_from,
            trash_path: deleted.trash_path,
        })
    }

    pub(super) fn dispatch_folders(
        &mut self,
        method: &str,
        params: JsonValue,
    ) -> Result<JsonValue, RpcError> {
        match method {
            "folder.create" => {
                let p: FolderCreateParams =
                    parse_params::<rpc_method::FolderCreate>(method, params)?;
                reply::<rpc_method::FolderCreate>(method, self.folder_create(&p)?)
            }
            "folder.rename" => {
                let p: FolderRenameParams =
                    parse_params::<rpc_method::FolderRename>(method, params)?;
                reply::<rpc_method::FolderRename>(method, self.folder_rename(&p)?)
            }
            "folder.move" => {
                let p: FolderMoveParams = parse_params::<rpc_method::FolderMove>(method, params)?;
                reply::<rpc_method::FolderMove>(method, self.folder_move(&p)?)
            }
            "folder.delete" => {
                let p: FolderDeleteParams =
                    parse_params::<rpc_method::FolderDelete>(method, params)?;
                reply::<rpc_method::FolderDelete>(method, self.folder_delete(&p)?)
            }
            _ => Err(RpcError::unknown_method(method)),
        }
    }
}
