//! Version history, trash management, and unreferenced-file cleanup (`workspacehistory.cpp`).

use std::collections::BTreeMap;

use brulion_app_content::util::human_size;
use brulion_dates::{DateSpec, format_human, ui_locale_or};
use brulion_notebook::cleanup::unreferenced_files;
use brulion_tr::tr;
use brulion_util::paths;
use brulion_vault::fs::local_time;
use brulion_vault::history::History;
use brulion_vault::types::{ChangeSource, change_source_name};
use brulion_vault::vault::{TRASH_FOLDER, Vault};
use jiff::civil::{Date, Time};
use jiff::tz::TimeZone;

use crate::cleanupselection::UnreferencedFileRow;
use crate::host::{WorkspaceEvent, format_iso_datetime};
use crate::workspace::Workspace;

/// One snapshot row returned by [`Workspace::history`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct HistoryRow {
    pub id: String,
    pub time: String,
    pub when: String,
    pub size: i64,
    pub reason: String,
}

/// One trash item (file or deleted folder) returned by [`Workspace::trash_items`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TrashItemRow {
    pub trash_path: String,
    pub original: String,
    pub title: String,
    pub folder: bool,
    pub files: usize,
    pub size: i64,
    pub deleted_at: String,
    pub when: String,
}

fn iso_of(ms: i64, zone: &TimeZone) -> String {
    local_time(ms, zone)
        .map(format_iso_datetime)
        .unwrap_or_default()
}

fn human_of(ms: i64, zone: &TimeZone, language: &str, today: Date) -> String {
    let Some(dt) = local_time(ms, zone) else {
        return String::new();
    };
    let time = Time::new(dt.hour(), dt.minute(), 0, 0).ok();
    format_human(
        &DateSpec::new(dt.date(), time),
        ui_locale_or(language),
        Some(today),
    )
}

fn unthrottled<F: FnOnce() -> bool>(history: Option<&History>, write: F) -> bool {
    let Some(h) = history else {
        return write();
    };
    let saved = h.policy();
    let mut none = saved;
    none.throttle_seconds = 0;
    h.set_policy(none);
    let written = write();
    h.set_policy(saved);
    written
}

/// Write `content` to `path` with history throttling disabled for this write so the version
/// being replaced is always recorded (`writeTextKeepingHistory`).
pub fn write_text_keeping_history(
    vault: &mut Vault,
    path: &str,
    content: &str,
    source: ChangeSource,
) -> bool {
    let history = vault.history().cloned();
    unthrottled(history.as_deref(), || {
        vault.write_text(path, content, source)
    })
}

/// Write `bytes` to `path` with history throttling disabled, snapshotting existing bytes even
/// when the file is outside the vault's in-memory content cache (`writeBytesKeepingHistory`).
pub fn write_bytes_keeping_history(
    vault: &mut Vault,
    path: &str,
    bytes: &[u8],
    source: ChangeSource,
) -> Result<(), String> {
    let history = vault.history().cloned();
    let mut recorded_err: Option<String> = None;
    let written = unthrottled(history.as_deref(), || {
        if let Some(h) = history.as_deref()
            && vault.exists(path)
        {
            match vault.read_binary(path) {
                None => {
                    recorded_err = Some(vault.error_string().to_owned());
                    return false;
                }
                Some(current) => {
                    if current != bytes
                        && !h.snapshot_bytes(path, &current, change_source_name(source))
                    {
                        recorded_err = Some(h.error_string());
                        return false;
                    }
                }
            }
        }
        vault.write_binary(path, bytes, source)
    });
    if written {
        Ok(())
    } else if let Some(err) = recorded_err {
        Err(err)
    } else {
        Err(vault.error_string().to_owned())
    }
}

/// Parent folder portion of a vault path (`""` for root-level files).
pub(crate) fn folder_of(path: &str) -> String {
    match path.rfind('/') {
        Some(slash) => path[..slash].to_owned(),
        None => String::new(),
    }
}

impl Workspace {
    // ---- History -------------------------------------------------------------------------------

    /// List recorded snapshots of `path`, newest first (`Workspace::history`).
    pub fn history(&self, path: &str) -> Vec<HistoryRow> {
        let Some(h) = self.vault.as_ref().and_then(|v| v.history()) else {
            return Vec::new();
        };
        let today = self.now().date();
        let norm = paths::normalize(path);
        h.list(&norm)
            .into_iter()
            .map(|e| HistoryRow {
                id: e.id,
                time: iso_of(e.time_ms, &self.timezone),
                when: human_of(e.time_ms, &self.timezone, &self.language, today),
                size: e.size,
                reason: e.reason,
            })
            .collect()
    }

    /// Read the text of snapshot `id` (`Workspace::historyText`).
    pub fn history_text(&self, id: &str) -> String {
        self.vault
            .as_ref()
            .and_then(|v| v.history())
            .and_then(|h| h.read(id))
            .unwrap_or_default()
    }

    /// Restore `raw_path` to snapshot `id`, recording the current version in history first
    /// (`Workspace::restoreVersion`).
    pub fn restore_version(&mut self, raw_path: &str, id: &str) -> bool {
        let path = paths::normalize(raw_path);
        if path.is_empty() {
            return false;
        }
        let Some(text) = self
            .vault
            .as_ref()
            .and_then(|v| v.history())
            .and_then(|h| h.read(id))
        else {
            return false;
        };
        let written = {
            let Some(vault) = self.vault.as_mut() else {
                return false;
            };
            write_text_keeping_history(vault, &path, &text, ChangeSource::User)
        };
        self.process_vault_events();
        if !written {
            let err = self
                .vault
                .as_ref()
                .map(|v| v.error_string().to_owned())
                .unwrap_or_default();
            self.emit(WorkspaceEvent::ErrorOccurred(
                tr!(
                    "brulion::shell::Workspace",
                    "Could not restore the version: %1"
                )
                .replace("%1", &err),
            ));
        }
        written
    }

    /// All paths that have at least one recorded snapshot (`Workspace::historyPaths`).
    pub fn history_paths(&self) -> Vec<String> {
        self.vault
            .as_ref()
            .and_then(|v| v.history())
            .map(|h| h.paths())
            .unwrap_or_default()
    }

    // ---- Trash ---------------------------------------------------------------------------------

    /// List items currently in the trash (folders collapsed into one item), newest first
    /// (`Workspace::trashItems`).
    pub fn trash_items(&mut self) -> Vec<TrashItemRow> {
        let Some(vault) = self.vault.as_ref() else {
            return Vec::new();
        };
        struct ItemAgg {
            trash_path: String,
            files: usize,
            size: i64,
            folder: bool,
        }
        let mut items: BTreeMap<String, ItemAgg> = BTreeMap::new();
        let trashed = vault.trash();
        for f in trashed {
            let mut item = f.path.clone();
            let segments: Vec<&str> = f.path.split('/').collect();
            let mut prefix = TRASH_FOLDER.to_owned();
            if segments.len() >= 3 {
                for seg in &segments[1..segments.len() - 1] {
                    prefix.push('/');
                    prefix.push_str(seg);
                    if vault.store_ref().contains(&format!("trash/{prefix}")) {
                        item = prefix;
                        break;
                    }
                }
            }
            let is_folder = item != f.path;
            let entry = items.entry(item.clone()).or_insert_with(|| ItemAgg {
                trash_path: item,
                files: 0,
                size: 0,
                folder: is_folder,
            });
            entry.files += 1;
            entry.size += f.size;
            entry.folder = is_folder;
        }

        let today = self.now().date();
        let mut list: Vec<TrashItemRow> = items
            .into_values()
            .map(|item| {
                let info = vault.trash_info(&item.trash_path);
                let original = info.original;
                let title = if item.folder {
                    paths::basename(&original).to_owned()
                } else {
                    paths::page_title(&original).to_owned()
                };
                let deleted_at = info
                    .deleted_at_ms
                    .map(|ms| iso_of(ms, &self.timezone))
                    .unwrap_or_default();
                let when = info
                    .deleted_at_ms
                    .map(|ms| human_of(ms, &self.timezone, &self.language, today))
                    .unwrap_or_default();
                TrashItemRow {
                    trash_path: item.trash_path,
                    original,
                    title,
                    folder: item.folder,
                    files: item.files,
                    size: item.size,
                    deleted_at,
                    when,
                }
            })
            .collect();

        list.sort_by(|a, b| {
            if a.deleted_at != b.deleted_at {
                // Newest first; unknown ("") sorts last (since "" < "2026-...").
                b.deleted_at.cmp(&a.deleted_at)
            } else {
                a.trash_path.cmp(&b.trash_path)
            }
        });
        self.trash_count = Some(list.len());
        list
    }

    /// Cached count of items in the trash (`Workspace::trashCount`).
    pub fn trash_count(&mut self) -> usize {
        if self.vault.is_none() {
            return 0;
        }
        if let Some(count) = self.trash_count {
            return count;
        }
        let items = self.trash_items();
        items.len()
    }

    /// Permanently delete one trashed entry (`Workspace::deleteForever`).
    pub fn delete_forever(&mut self, trash_path: &str) -> bool {
        let path = paths::normalize(trash_path);
        let prefix = format!("{TRASH_FOLDER}/");
        if self.vault.is_none() || !path.starts_with(&prefix) {
            return false;
        }
        let ok = self
            .vault
            .as_mut()
            .unwrap()
            .remove_permanently(&path, ChangeSource::User);
        self.process_vault_events();
        if !ok {
            let err = self
                .vault
                .as_ref()
                .map(|v| v.error_string().to_owned())
                .unwrap_or_default();
            self.emit(WorkspaceEvent::ErrorOccurred(
                tr!("brulion::shell::Workspace", "Could not delete %1: %2")
                    .replace("%1", paths::basename(&path))
                    .replace("%2", &err),
            ));
        }
        self.trash_count = None;
        self.emit(WorkspaceEvent::TrashChanged);
        ok
    }

    /// Permanently delete every entry in the trash (`Workspace::emptyTrash`).
    pub fn empty_trash(&mut self) -> bool {
        let Some(vault) = self.vault.as_mut() else {
            return false;
        };
        let ok = vault.empty_trash();
        self.process_vault_events();
        if !ok {
            let err = self
                .vault
                .as_ref()
                .map(|v| v.error_string().to_owned())
                .unwrap_or_default();
            self.emit(WorkspaceEvent::ErrorOccurred(
                tr!("brulion::shell::Workspace", "Could not empty the trash: %1")
                    .replace("%1", &err),
            ));
        }
        self.trash_count = None;
        self.emit(WorkspaceEvent::TrashChanged);
        ok
    }

    // ---- Cleaning up ---------------------------------------------------------------------------

    /// List notes and attachments nothing in the notebook refers to, excluding favorites
    /// (`Workspace::unreferencedFiles`).
    pub fn unreferenced_files(&mut self) -> Vec<UnreferencedFileRow> {
        if !self.ready() || self.index.is_none() || self.vault.is_none() {
            return Vec::new();
        }
        let locale = ui_locale_or(&self.language);
        let today = self.now().date();
        let files = {
            let index = self.index.as_ref().unwrap();
            let config = self.vault.as_ref().unwrap().config();
            unreferenced_files(index, config)
        };
        let mut out = Vec::new();
        for file in files {
            if self.is_favorite(&file.path) {
                continue;
            }
            let stat = self.vault.as_mut().and_then(|v| v.stat(&file.path));
            let size = stat.as_ref().map_or(0, |s| s.size);
            let modified = stat
                .as_ref()
                .filter(|s| s.mtime > 0)
                .map(|s| human_of(s.mtime, &self.timezone, &self.language, today))
                .unwrap_or_default();
            out.push(UnreferencedFileRow {
                path: file.path.clone(),
                title: paths::page_title(&file.path).to_owned(),
                folder: folder_of(&file.path),
                attachment: file.attachment,
                picture: paths::is_picture_path(&file.path),
                pdf: paths::is_pdf_path(&file.path),
                size,
                size_text: human_size(size, locale),
                modified,
                open_tasks: file.open_tasks,
                reminders: file.reminders,
            });
        }
        out
    }

    /// Move each path in `paths` to the trash, returning the resulting trash paths
    /// (`Workspace::deletePages`).
    pub fn delete_pages(&mut self, paths: &[String]) -> Vec<String> {
        let mut trashed = Vec::new();
        for path in paths {
            let trash_path = self.delete_page(path);
            if !trash_path.is_empty() {
                trashed.push(trash_path);
            }
        }
        trashed
    }

    /// Restore each trash path in `trash_paths`, returning the count restored
    /// (`Workspace::restoreAll`).
    pub fn restore_all(&mut self, trash_paths: &[String]) -> usize {
        let mut restored = 0;
        for trash_path in trash_paths {
            if !self.restore(trash_path).is_empty() {
                restored += 1;
            }
        }
        restored
    }
}
