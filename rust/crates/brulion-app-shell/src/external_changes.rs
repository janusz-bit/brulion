//! Following what other programs (a sync, an external editor) did to the open notebook's files
//! without loading the notebook again ([`crate::AppShell::apply_external_changes`]).
//!
//! A host's file watcher names the paths that changed; the vault compares just those with the
//! disk (`Vault::on_watcher_event` + `Vault::process_pending_events`: a named file is stat-ed and,
//! when it changed, read; a path that is gone or is a folder has its folder listed, which finds
//! removed, renamed and new folders with everything in them) and `brulion_notebook::follow`
//! applies the vault's changes to the index. What the notebook's settings decide (its config,
//! the folder of the app's files) is not followed piece by piece: such a change loads the
//! notebook again, as every change did before.

use brulion_util::paths;
use brulion_vault::config::{
    CHATS_FOLDER, COMMENTS_FOLDER, VAULT_CONFIG_PATH, VAULT_DICTIONARY_PATH,
};

/// What happened to a path, as the host's file watcher reports it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExternalChangeKind {
    /// The path appeared (or was replaced: an atomic save).
    Created,
    /// The file's content changed.
    Modified,
    /// The path is gone.
    Removed,
    /// `old_path` was renamed to `path`.
    Renamed,
}

/// One change another program made under the open notebook's folder: paths relative to the
/// folder, `/`-separated, as spelled on disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExternalChange {
    pub kind: ExternalChangeKind,
    pub path: String,
    /// The path before a [`ExternalChangeKind::Renamed`].
    pub old_path: Option<String>,
}

impl ExternalChange {
    pub fn new(kind: ExternalChangeKind, path: impl Into<String>) -> Self {
        Self {
            kind,
            path: path.into(),
            old_path: None,
        }
    }

    pub fn renamed(from: impl Into<String>, to: impl Into<String>) -> Self {
        Self {
            kind: ExternalChangeKind::Renamed,
            path: to.into(),
            old_path: Some(from.into()),
        }
    }
}

/// Why a batch of changes loaded the notebook again instead of being followed path by path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FullReloadReason {
    /// No path was named.
    NoPaths,
    /// A path that is not one inside the notebook's folder (the folder itself, `..`).
    OutsidePath,
    /// The notebook's settings (`.brulion/config.json`, the settings note, Obsidian's settings
    /// the notebook adopts) changed.
    NotebookSettings,
    /// Another of the app's files in `.brulion/` (templates, extensions, layouts, preferences …),
    /// or the folder itself, changed.
    AppFiles,
    /// The vault could not compare the paths with the disk (the folder is gone or unreadable).
    ScanProblem,
}

/// What [`crate::AppShell::apply_external_changes`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExternalChangesApplied {
    /// Only the named paths were compared with the disk and followed.
    Incremental,
    /// The notebook was loaded again (`AppShell::open_vault`).
    Reloaded(FullReloadReason),
    /// Nothing of the notebook: only this device's state of it (`.brulion/state/`, written by
    /// the app itself) changed. No event was emitted.
    Ignored,
}

/// How a batch is followed.
#[derive(Debug, Default)]
pub(crate) struct Plan {
    pub full_reload: Option<FullReloadReason>,
    /// Paths (vault-relative, as named) the vault compares with the disk.
    pub paths: Vec<String>,
    /// Files named as created or modified: when the vault finds them at the size and time it
    /// knows, their content is compared too (another content behind an unchanged stat — coarse
    /// timestamps, a sync that keeps the other device's times — is what a reload would find).
    pub content_checks: Vec<String>,
    /// The personal dictionary changed: read it again.
    pub dictionary: bool,
    /// Agents' threads (`.brulion/chats/`) or the old `AI/` conversations changed.
    pub chats: bool,
    /// The app lock's file (`.brulion/state/applock.json`) changed.
    pub applock: bool,
}

const APP_FOLDER: &str = ".brulion";
const STATE_FOLDER: &str = ".brulion/state";
const APPLOCK_PATH: &str = ".brulion/state/applock.json";
const OBSIDIAN_FOLDER: &str = ".obsidian";

/// `path` is `folder` or inside it.
fn at_or_in(path: &str, folder: &str) -> bool {
    path == folder
        || path
            .strip_prefix(folder)
            .is_some_and(|rest| rest.starts_with('/'))
}

/// The watcher's spelling of a path cleaned up: `/`-separated, no slashes around; `None` for the
/// notebook's folder itself or a path leaving it.
fn clean(raw: &str) -> Option<String> {
    let unified = raw.trim().replace('\\', "/");
    let trimmed = unified.trim_matches('/');
    if trimmed.is_empty() || trimmed.split('/').any(|seg| seg == ".." || seg == ".") {
        return None;
    }
    Some(trimmed.to_string())
}

/// What a batch needs, from the paths it names alone.
pub(crate) fn plan(changes: &[ExternalChange]) -> Plan {
    let mut plan = Plan::default();
    if changes.is_empty() {
        plan.full_reload = Some(FullReloadReason::NoPaths);
        return plan;
    }
    for change in changes {
        for raw in std::iter::once(change.path.as_str()).chain(change.old_path.as_deref()) {
            let Some(path) = clean(raw) else {
                plan.full_reload = Some(FullReloadReason::OutsidePath);
                return plan;
            };
            if at_or_in(&path, APP_FOLDER) {
                if path == VAULT_DICTIONARY_PATH {
                    plan.dictionary = true;
                } else if at_or_in(&path, CHATS_FOLDER) {
                    plan.chats = true;
                } else if path == APPLOCK_PATH {
                    plan.applock = true;
                    continue; // read by the app lock itself, not a file of the vault
                } else if at_or_in(&path, STATE_FOLDER) {
                    // This device's state of the notebook (the index cache, History, the local
                    // store), written by the app: the copy in memory is the one that counts, and
                    // the vault does not track it.
                    continue;
                } else if path == VAULT_CONFIG_PATH {
                    plan.full_reload = Some(FullReloadReason::NotebookSettings);
                    return plan;
                } else if !at_or_in(&path, COMMENTS_FOLDER) {
                    plan.full_reload = Some(FullReloadReason::AppFiles);
                    return plan;
                }
            } else if at_or_in(&path, OBSIDIAN_FOLDER) {
                plan.full_reload = Some(FullReloadReason::NotebookSettings);
                return plan;
            } else if paths::is_markdown(&path) && brulion_chat::in_folder(&path) {
                plan.chats = true;
            }
            let named_content = matches!(
                change.kind,
                ExternalChangeKind::Created | ExternalChangeKind::Modified
            );
            if named_content && !plan.content_checks.contains(&path) {
                plan.content_checks.push(path.clone());
            }
            if !plan.paths.contains(&path) {
                plan.paths.push(path);
            }
        }
    }
    plan
}

#[cfg(test)]
mod tests {
    use super::*;

    fn modified(path: &str) -> ExternalChange {
        ExternalChange::new(ExternalChangeKind::Modified, path)
    }

    #[test]
    fn notes_attachments_and_folders_are_followed_path_by_path() {
        let plan = plan(&[
            modified("Żółw.md"),
            ExternalChange::new(ExternalChangeKind::Created, "Projekty/Łąka/nowa.md"),
            ExternalChange::new(ExternalChangeKind::Removed, "assets/zdjęcie.png"),
            ExternalChange::renamed("stara.md", "Archiwum/nowa nazwa.md"),
            modified("/Żółw.md/"),
        ]);
        assert_eq!(plan.full_reload, None);
        assert_eq!(
            plan.paths,
            [
                "Żółw.md",
                "Projekty/Łąka/nowa.md",
                "assets/zdjęcie.png",
                "Archiwum/nowa nazwa.md",
                "stara.md",
            ]
        );
        assert_eq!(plan.content_checks, ["Żółw.md", "Projekty/Łąka/nowa.md"]);
        assert!(!plan.dictionary && !plan.chats && !plan.applock);
    }

    #[test]
    fn the_notebook_settings_and_other_app_files_load_the_notebook_again() {
        assert_eq!(
            plan(&[modified("a.md"), modified(".brulion/config.json")]).full_reload,
            Some(FullReloadReason::NotebookSettings)
        );
        assert_eq!(
            plan(&[modified(".obsidian/app.json")]).full_reload,
            Some(FullReloadReason::NotebookSettings)
        );
        assert_eq!(
            plan(&[modified(".brulion/notebook-prefs.json")]).full_reload,
            Some(FullReloadReason::AppFiles)
        );
        assert_eq!(
            plan(&[ExternalChange::new(ExternalChangeKind::Removed, ".brulion")]).full_reload,
            Some(FullReloadReason::AppFiles)
        );
        assert_eq!(
            plan(&[ExternalChange::renamed("a.md", ".brulion/templates/a.md")]).full_reload,
            Some(FullReloadReason::AppFiles)
        );
        assert_eq!(plan(&[]).full_reload, Some(FullReloadReason::NoPaths));
        assert_eq!(
            plan(&[modified("")]).full_reload,
            Some(FullReloadReason::OutsidePath)
        );
        assert_eq!(
            plan(&[modified("../inny/a.md")]).full_reload,
            Some(FullReloadReason::OutsidePath)
        );
    }

    #[test]
    fn the_dictionary_comments_chats_and_the_app_lock_are_followed() {
        let p = plan(&[modified(".brulion/dictionary.txt")]);
        assert_eq!(p.full_reload, None);
        assert!(p.dictionary);
        assert_eq!(p.paths, [".brulion/dictionary.txt"]);

        let p = plan(&[ExternalChange::new(
            ExternalChangeKind::Created,
            ".brulion/comments/Żółw.md/c-1.md",
        )]);
        assert_eq!(p.full_reload, None);
        assert_eq!(p.paths, [".brulion/comments/Żółw.md/c-1.md"]);

        let p = plan(&[modified(".brulion/chats/wątek.json")]);
        assert!(p.chats && p.full_reload.is_none());
        assert!(plan(&[modified("AI/2026-12-14 rozmowa.md")]).chats);
        assert!(plan(&[modified("ai/2026-12-14 rozmowa.md")]).chats);
        assert!(!plan(&[modified("Notatki/AI.md")]).chats);

        let p = plan(&[modified(".brulion/state/applock.json")]);
        assert!(p.applock && p.paths.is_empty() && p.full_reload.is_none());
    }

    #[test]
    fn the_device_state_is_left_alone() {
        let p = plan(&[
            modified(".brulion/state/store.json"),
            ExternalChange::new(ExternalChangeKind::Created, ".brulion/state/history/x/1.md"),
        ]);
        assert_eq!(p.full_reload, None);
        assert!(p.paths.is_empty());
        assert!(!p.dictionary && !p.chats && !p.applock);
    }
}
