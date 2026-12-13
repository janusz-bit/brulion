//! Folders, renames, moves, and incremental relocation-impact planning (`workspacefolders.cpp`).

use std::collections::{HashMap, HashSet};
use std::time::Instant;

use brulion_app_editor::host::ValueMap;
use brulion_index::relocate::RelocationPlanner;
use brulion_markdown::Value;
use brulion_notebook::pages::{
    PathProblem, PathProblemKind, RelocationImpact, add_relocation_plan, create_folder,
    folder_info, folder_paths, hidden_typed_segment, leave_notes_not_utf8, planned_folder,
    relocate, relocation_checks, relocation_impact, renamed_path,
};
use brulion_text::compare_names;
use brulion_tr::tr;
use brulion_util::paths;
use brulion_vault::types::ChangeSource;

use crate::host::WorkspaceEvent;
use crate::workspace::Workspace;

/// Time budget per event-loop turn for incremental move-impact planning.
pub const IMPACT_SLICE_MS: u64 = 8;

/// One direct subfolder entry returned by [`Workspace::subfolders`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SubfolderEntry {
    pub path: String,
    pub name: String,
    pub pages: usize,
}

/// Cache of planned relocation impacts invalidated whenever the index version or workspace
/// revision changes.
#[derive(Debug, Default)]
pub(crate) struct ImpactCache {
    pub version: i64,
    pub revision: i64,
    pub maps: HashMap<String, ValueMap>,
}

/// Incremental move-impact planning state (`Workspace::PendingImpact`).
#[derive(Debug)]
pub(crate) struct PendingImpact {
    pub id: u64,
    pub path: String,
    pub folder: String,
    pub from: String,
    pub to: String,
    pub impact: RelocationImpact,
    pub planner: Option<RelocationPlanner>,
}

/// The path `from` gets when moved into `folder` (`""` = notebook root); both normalized.
pub(crate) fn moved_path(from: &str, folder: &str) -> String {
    let name = paths::basename(from);
    if folder.is_empty() {
        name.to_owned()
    } else {
        format!("{folder}/{name}")
    }
}

fn impact_key(from: &str, to: &str) -> String {
    format!("{}\n{}", paths::normalize(from), paths::normalize(to))
}

impl Workspace {
    /// Total number of Markdown files in the open notebook (`Workspace::pageCount`).
    pub fn page_count(&self) -> usize {
        self.vault.as_ref().map_or(0, |v| v.markdown_files().len())
    }

    /// Number of indexed non-journal pages (`Workspace::pagesWithoutJournals`).
    pub fn pages_without_journals(&self) -> usize {
        self.index.as_ref().map_or(0, |idx| {
            idx.note_count().saturating_sub(idx.journal_count())
        })
    }

    /// Shortest wiki-link target that reaches `path` from `from_path` (`Workspace::linkTarget`).
    pub fn link_target(&self, path: &str, from_path: &str) -> String {
        self.index
            .as_ref()
            .and_then(|idx| idx.link_target(path, from_path))
            .unwrap_or_default()
    }

    // ---- Folders -------------------------------------------------------------------------------

    /// Create folder `raw_path` (creating intermediate folders); returns its vault path or `""`.
    pub fn create_folder(&mut self, raw_path: &str) -> String {
        let Some(vault) = self.vault.as_mut() else {
            return String::new();
        };
        let created = create_folder(vault, raw_path);
        self.process_vault_events();
        if created.path.is_empty() {
            if created.problem.kind != PathProblemKind::NoName {
                self.emit(WorkspaceEvent::ErrorOccurred(
                    self.path_problem_message(&created.problem),
                ));
            }
            return String::new();
        }
        self.notify_folder_change(vec![created.path.clone()], true);
        created.path
    }

    /// Validate a prospective folder path; returns `""` when valid or a translated message.
    pub fn folder_problem(&mut self, raw_path: &str) -> String {
        let Some(vault) = self.vault.as_mut() else {
            return String::new();
        };
        let planned = planned_folder(vault, raw_path);
        if planned.existing {
            return self.path_problem_message(&PathProblem {
                kind: PathProblemKind::FolderExists,
                name: paths::basename(&planned.path).to_owned(),
                detail: String::new(),
            });
        }
        self.path_problem_message(&planned.problem)
    }

    /// All non-ignored folder paths in the open notebook (`Workspace::folderPaths`).
    pub fn folder_paths(&self) -> Vec<String> {
        self.vault.as_ref().map_or_else(Vec::new, folder_paths)
    }

    /// Inspect counts and special-folder roles under `raw_path` (`Workspace::folderInfo`).
    pub fn folder_info(&mut self, raw_path: &str) -> ValueMap {
        let info = self
            .vault
            .as_mut()
            .map(|v| folder_info(v, raw_path))
            .unwrap_or_default();
        let specials: Vec<Value> = info
            .specials
            .into_iter()
            .map(|s| {
                let mut m = ValueMap::new();
                m.insert("special".into(), Value::String(s.special));
                m.insert("path".into(), Value::String(s.path));
                Value::Map(m)
            })
            .collect();
        let mut out = ValueMap::new();
        out.insert("exists".into(), Value::Bool(info.exists));
        out.insert("pages".into(), Value::Int(info.pages as i64));
        out.insert("attachments".into(), Value::Int(info.attachments as i64));
        out.insert("folders".into(), Value::Int(info.folders as i64));
        out.insert("specials".into(), Value::List(specials));
        out
    }

    /// Direct subfolders of `raw_folder` with recursive page counts (`Workspace::subfolders`).
    pub fn subfolders(&self, raw_folder: &str) -> Vec<SubfolderEntry> {
        let Some(vault) = self.vault.as_ref() else {
            return Vec::new();
        };
        let folder = paths::normalize(raw_folder);
        let prefix = if folder.is_empty() {
            String::new()
        } else {
            format!("{folder}/")
        };
        let mut pages: HashMap<String, usize> = HashMap::new();
        let mut with_attachments: HashSet<String> = HashSet::new();

        let child_of = |path: &str| -> Option<String> {
            let rest = path.strip_prefix(&prefix)?;
            let slash = rest.find('/')?;
            Some(path[..prefix.len() + slash].to_owned())
        };

        let journals_folder = paths::normalize(&vault.config().journals_folder);
        let journals_prefix = format!("{journals_folder}/");
        let in_journals = |path: &str| -> bool {
            !journals_folder.is_empty()
                && (brulion_qt::eq_ignoring_case(path, &journals_folder)
                    || brulion_qt::starts_with_ignoring_case(path, &journals_prefix))
        };

        for f in vault.files() {
            let Some(child) = child_of(&f.path) else {
                continue;
            };
            if !paths::is_markdown(&f.path) {
                with_attachments.insert(child);
                continue;
            }
            if let Some(note) = self.index.as_ref().and_then(|idx| idx.note(&f.path))
                && (note.journal_date.is_none() || in_journals(&child))
            {
                *pages.entry(child).or_insert(0) += 1;
            }
        }

        let mut children: Vec<String> = vault
            .folders()
            .into_iter()
            .filter_map(|f| {
                let rest = f.path.strip_prefix(&prefix)?;
                if rest.contains('/') || paths::is_ignored(&f.path) {
                    return None;
                }
                if pages.contains_key(&f.path) || !with_attachments.contains(&f.path) {
                    Some(f.path)
                } else {
                    None
                }
            })
            .collect();
        children.sort_by(|a, b| compare_names(paths::basename(a), paths::basename(b)));

        children
            .into_iter()
            .map(|c| {
                let count = pages.get(&c).copied().unwrap_or(0);
                let name = paths::basename(&c).to_owned();
                SubfolderEntry {
                    path: c,
                    name,
                    pages: count,
                }
            })
            .collect()
    }

    /// Bump revisions and emit folder/file change signals (`Workspace::notifyFolderChange`).
    pub(crate) fn notify_folder_change(&mut self, changed: Vec<String>, by_user: bool) {
        self.revision += 1;
        self.emit(WorkspaceEvent::RevisionChanged(self.revision));
        self.bump_revisions(true, false);
        self.trash_count = None;
        self.emit(WorkspaceEvent::TrashChanged);
        self.emit(WorkspaceEvent::FilesChanged(changed));
        self.emit(WorkspaceEvent::FileListChanged);
        if by_user {
            self.subsystems.sync.notify_local_change();
        }
    }

    // ---- Renames and moves ---------------------------------------------------------------------

    /// User-facing translated description of a [`PathProblem`] (`Workspace::pathProblemMessage`).
    pub fn path_problem_message(&self, problem: &PathProblem) -> String {
        match problem.kind {
            PathProblemKind::None => String::new(),
            PathProblemKind::Missing => tr!("brulion::shell::Workspace", "“%1” no longer exists.")
                .replace("%1", &problem.name),
            PathProblemKind::NoName => tr!("brulion::shell::Workspace", "Enter a name."),
            PathProblemKind::IntoItself => tr!(
                "brulion::shell::Workspace",
                "A folder cannot be moved into itself."
            ),
            PathProblemKind::HiddenPath => tr!(
                "brulion::shell::Workspace",
                "“%1” would be hidden — choose another name."
            )
            .replace("%1", &problem.name),
            PathProblemKind::HiddenFolder => tr!(
                "brulion::shell::Workspace",
                "A folder named “%1” would be hidden — choose another name."
            )
            .replace("%1", &problem.name),
            PathProblemKind::NotAFolder => {
                tr!("brulion::shell::Workspace", "“%1” is a file, not a folder.")
                    .replace("%1", &problem.name)
            }
            PathProblemKind::FolderExists => tr!(
                "brulion::shell::Workspace",
                "A folder named “%1” already exists here."
            )
            .replace("%1", &problem.name),
            PathProblemKind::PageExists => tr!(
                "brulion::shell::Workspace",
                "A page named “%1” already exists here."
            )
            .replace("%1", &problem.name),
            PathProblemKind::FileExists => tr!(
                "brulion::shell::Workspace",
                "A file named “%1” already exists here."
            )
            .replace("%1", &problem.name),
            PathProblemKind::Failed => tr!(
                "brulion::shell::Workspace",
                "Could not create the folder: %1"
            )
            .replace("%1", &problem.detail),
        }
    }

    /// Convert a [`RelocationImpact`] into the UI dictionary shape (`Workspace::impactMap`).
    pub fn impact_map(&self, impact: &RelocationImpact) -> ValueMap {
        let mut out = ValueMap::new();
        out.insert("ok".into(), Value::Bool(impact.ok));
        out.insert("path".into(), Value::String(impact.path.clone()));
        out.insert("links".into(), Value::Int(impact.links as i64));
        out.insert("tags".into(), Value::Int(impact.tags as i64));
        out.insert("queries".into(), Value::Int(impact.queries as i64));
        out.insert("notes".into(), Value::Int(impact.notes as i64));
        out.insert(
            "specials".into(),
            Value::StringList(impact.specials.clone()),
        );
        if impact.same {
            out.insert("same".into(), Value::Bool(true));
        }
        if !impact.ok {
            out.insert(
                "error".into(),
                Value::String(self.path_problem_message(&impact.problem)),
            );
        }
        out
    }

    fn cached_impact(&mut self, from: &str, to: &str) -> Option<ValueMap> {
        let version = self.index.as_ref()?.version();
        if self.impacts.version != version || self.impacts.revision != self.revision {
            self.impacts = ImpactCache {
                version,
                revision: self.revision,
                maps: HashMap::new(),
            };
            return None;
        }
        self.impacts.maps.get(&impact_key(from, to)).cloned()
    }

    fn store_impact(&mut self, from: &str, to: &str, impact: &ValueMap) {
        if self.index.is_none() || !matches!(impact.get("ok"), Some(Value::Bool(true))) {
            return;
        }
        let _ = self.cached_impact(from, to);
        self.impacts
            .maps
            .insert(impact_key(from, to), impact.clone());
    }

    /// Synchronously plan the impact of relocating `from` to `to` (`Workspace::relocationImpact`).
    pub fn relocation_impact(&mut self, from: &str, to: &str) -> ValueMap {
        if self.vault.is_none() {
            let mut out = ValueMap::new();
            out.insert("ok".into(), Value::Bool(false));
            out.insert("path".into(), Value::String(to.to_owned()));
            out.insert(
                "error".into(),
                Value::String(tr!("brulion::shell::Workspace", "No notebook is open.")),
            );
            return out;
        }
        self.finish_indexing();
        if let Some(known) = self.cached_impact(from, to) {
            return known;
        }
        let impact = {
            let vault = self.vault.as_mut().unwrap();
            relocation_impact(vault, self.index.as_ref(), from, to)
        };
        let out = self.impact_map(&impact);
        self.store_impact(from, to, &out);
        out
    }

    /// Queue an incremental move-impact calculation (`Workspace::requestMoveImpact`).
    ///
    /// Emits `StartImpactTimer`; the host drives progress via [`Self::move_impact_step`].
    pub fn request_move_impact(&mut self, path: &str, target_folder: &str) {
        self.cancel_move_impact();
        self.next_impact_id += 1;
        let from = paths::normalize(path);
        let to = moved_path(&from, &paths::normalize(target_folder));
        self.pending_impact = Some(PendingImpact {
            id: self.next_impact_id,
            path: path.to_owned(),
            folder: target_folder.to_owned(),
            from,
            to,
            impact: RelocationImpact::default(),
            planner: None,
        });
        self.emit(WorkspaceEvent::StartImpactTimer);
    }

    /// Cancel any in-flight incremental move-impact request (`Workspace::cancelMoveImpact`).
    pub fn cancel_move_impact(&mut self) {
        self.emit(WorkspaceEvent::StopImpactTimer);
        self.pending_impact = None;
    }

    /// Advance the pending move-impact calculation by up to [`IMPACT_SLICE_MS`] milliseconds
    /// (`Workspace::moveImpactStep`). Returns `true` if more steps remain.
    pub fn move_impact_step(&mut self) -> bool {
        let Some(mut pending) = self.pending_impact.take() else {
            self.emit(WorkspaceEvent::StopImpactTimer);
            return false;
        };
        let id = pending.id;
        if self.vault.is_none() || self.index.is_none() {
            let impact = self.relocation_impact(&pending.from, &pending.to);
            self.emit(WorkspaceEvent::StopImpactTimer);
            self.emit(WorkspaceEvent::MoveImpactReady {
                path: pending.path,
                target_folder: pending.folder,
                impact,
            });
            return false;
        }
        if let Some(planner) = &pending.planner
            && let Some(index) = self.index.as_ref()
            && !planner.valid(index)
        {
            pending.planner = None;
        }
        if pending.planner.is_none() {
            self.finish_indexing();
            // A listener on `finish_indexing` may have replaced or cancelled the request.
            if self.next_impact_id != id {
                return self.pending_impact.is_some();
            }
            if let Some(known) = self.cached_impact(&pending.from, &pending.to) {
                self.emit(WorkspaceEvent::StopImpactTimer);
                self.emit(WorkspaceEvent::MoveImpactReady {
                    path: pending.path,
                    target_folder: pending.folder,
                    impact: known,
                });
                return false;
            }
            let (impact, moves) = {
                let vault = self.vault.as_mut().unwrap();
                relocation_checks(vault, self.index.as_ref(), &pending.from, &pending.to, true)
            };
            pending.impact = impact;
            if !pending.impact.ok || pending.impact.same {
                let map = self.impact_map(&pending.impact);
                self.emit(WorkspaceEvent::StopImpactTimer);
                self.emit(WorkspaceEvent::MoveImpactReady {
                    path: pending.path,
                    target_folder: pending.folder,
                    impact: map,
                });
                return false;
            }
            let planner = RelocationPlanner::new(self.index.as_ref().unwrap(), &moves);
            let done = planner.done();
            pending.planner = Some(planner);
            if !done {
                self.pending_impact = Some(pending);
                return true;
            }
        }
        let start = Instant::now();
        let finished = {
            let index = self.index.as_ref().unwrap();
            let planner = pending.planner.as_mut().unwrap();
            planner.step(index, &mut || {
                start.elapsed().as_millis() as u64 >= IMPACT_SLICE_MS
            })
        };
        if !finished {
            self.pending_impact = Some(pending);
            return true;
        }
        let plan = pending.planner.as_ref().unwrap().plan();
        add_relocation_plan(&mut pending.impact, &plan);
        // As `relocation_impact`: notes that are not UTF-8 are never rewritten, so not counted.
        if let Some(vault) = self.vault.as_mut() {
            leave_notes_not_utf8(vault, &mut pending.impact, &plan);
        }
        let map = self.impact_map(&pending.impact);
        self.store_impact(&pending.from, &pending.to, &map);
        self.emit(WorkspaceEvent::StopImpactTimer);
        self.emit(WorkspaceEvent::MoveImpactReady {
            path: pending.path,
            target_folder: pending.folder,
            impact: map,
        });
        false
    }

    /// Synchronously plan moving `path` into `target_folder` (`Workspace::moveImpact`).
    pub fn move_impact(&mut self, path: &str, target_folder: &str) -> ValueMap {
        let from = paths::normalize(path);
        let to = moved_path(&from, &paths::normalize(target_folder));
        self.relocation_impact(&from, &to)
    }

    /// Synchronously plan renaming `path` to `new_name` (`Workspace::renameImpact`).
    pub fn rename_impact(
        &mut self,
        path: &str,
        new_name: &str,
        is_dir: bool,
        slash_moves: bool,
    ) -> ValueMap {
        let hidden = hidden_typed_segment(new_name, is_dir, slash_moves);
        if !hidden.is_empty() {
            let mut out = ValueMap::new();
            out.insert("ok".into(), Value::Bool(false));
            out.insert("path".into(), Value::String(String::new()));
            out.insert(
                "error".into(),
                Value::String(
                    tr!(
                        "brulion::shell::Workspace",
                        "A folder named “%1” would be hidden — choose another name."
                    )
                    .replace("%1", &hidden),
                ),
            );
            return out;
        }
        let to = renamed_path(path, new_name, is_dir, slash_moves);
        if to.is_empty() {
            let mut out = ValueMap::new();
            out.insert("ok".into(), Value::Bool(false));
            out.insert("path".into(), Value::String(String::new()));
            out.insert(
                "error".into(),
                Value::String(tr!("brulion::shell::Workspace", "Enter a name.")),
            );
            return out;
        }
        self.relocation_impact(path, &to)
    }

    /// Relocate (rename or move) `from` to `to`, rewriting links, tags, queries, and rebasing
    /// affected special-folder settings (`Workspace::relocate`).
    pub fn relocate(&mut self, from: &str, to: &str) -> String {
        if self.vault.is_none() {
            return String::new();
        }
        let from_path = paths::normalize(from);
        self.finish_indexing();
        self.release_pdf_readers(&from_path);
        let moved = {
            let vault = self.vault.as_mut().unwrap();
            relocate(
                vault,
                self.index.as_ref(),
                from,
                to,
                ChangeSource::User,
                None,
            )
        };
        self.process_vault_events();

        if moved.path.is_empty() {
            let message = if moved.problem.kind == PathProblemKind::Failed {
                let template = match (moved.folder, moved.moving) {
                    (true, true) => {
                        tr!("brulion::shell::Workspace", "Could not move the folder: %1")
                    }
                    (true, false) => {
                        tr!(
                            "brulion::shell::Workspace",
                            "Could not rename the folder: %1"
                        )
                    }
                    (false, true) => {
                        tr!("brulion::shell::Workspace", "Could not move the page: %1")
                    }
                    (false, false) => {
                        tr!("brulion::shell::Workspace", "Could not rename the page: %1")
                    }
                };
                template.replace("%1", &moved.problem.detail)
            } else {
                self.path_problem_message(&moved.problem)
            };
            self.emit(WorkspaceEvent::ErrorOccurred(message));
            return String::new();
        }

        if !moved.config_error.is_empty() {
            self.emit(WorkspaceEvent::ErrorOccurred(
                tr!(
                    "brulion::shell::Workspace",
                    "Could not save the notebook settings: %1"
                )
                .replace("%1", &moved.config_error),
            ));
        } else if !moved.rebased.is_empty() {
            let journals = moved
                .rebased
                .iter()
                .find(|r| r.special == "journals")
                .map(|r| r.value.clone())
                .unwrap_or_default();
            let mut said = Vec::new();
            for r in &moved.rebased {
                if (r.special == "weekly" || r.special == "monthly") && r.value == journals {
                    continue;
                }
                if (r.special == "weeklyTemplate" || r.special == "monthlyTemplate")
                    && !self.exists(&r.value)
                {
                    continue;
                }
                let piece = match r.special.as_str() {
                    "journals" => tr!("brulion::shell::Workspace", "journals folder → “%1”"),
                    "templates" => tr!("brulion::shell::Workspace", "templates folder → “%1”"),
                    "attachments" => tr!("brulion::shell::Workspace", "attachments folder → “%1”"),
                    "newPages" => tr!("brulion::shell::Workspace", "folder for new pages → “%1”"),
                    "weekly" => tr!("brulion::shell::Workspace", "folder of weekly notes → “%1”"),
                    "monthly" => {
                        tr!(
                            "brulion::shell::Workspace",
                            "folder of monthly notes → “%1”"
                        )
                    }
                    "weeklyTemplate" => {
                        tr!("brulion::shell::Workspace", "weekly note template → “%1”")
                    }
                    "monthlyTemplate" => {
                        tr!("brulion::shell::Workspace", "monthly note template → “%1”")
                    }
                    _ => tr!("brulion::shell::Workspace", "journal template → “%1”"),
                }
                .replace("%1", &r.value);
                said.push(piece);
            }
            if !said.is_empty() {
                self.emit(WorkspaceEvent::NoticeOccurred(
                    tr!("brulion::shell::Workspace", "Notebook settings updated: %1")
                        .replace("%1", &said.join(", ")),
                ));
            }
        }

        if moved.folder && moved.path != from_path {
            self.notify_folder_change(vec![from_path.clone(), moved.path.clone()], true);
            self.emit(WorkspaceEvent::FolderRenamed {
                old_path: from_path,
                new_path: moved.path.clone(),
            });
        }
        moved.path
    }

    /// Rename `path` to `new_name` (`Workspace::renameTo`).
    pub fn rename_to(
        &mut self,
        path: &str,
        new_name: &str,
        is_dir: bool,
        slash_moves: bool,
    ) -> String {
        let hidden = hidden_typed_segment(new_name, is_dir, slash_moves);
        if !hidden.is_empty() {
            self.emit(WorkspaceEvent::ErrorOccurred(
                tr!(
                    "brulion::shell::Workspace",
                    "A folder named “%1” would be hidden — choose another name."
                )
                .replace("%1", &hidden),
            ));
            return String::new();
        }
        let to = renamed_path(path, new_name, is_dir, slash_moves);
        if to.is_empty() {
            String::new()
        } else {
            self.relocate(path, &to)
        }
    }

    /// Rename a page to `new_title` (`Workspace::renamePage`).
    pub fn rename_page(&mut self, raw_path: &str, new_title: &str, slash_moves: bool) -> String {
        let path = paths::normalize(raw_path);
        if !self.exists(&path) {
            return String::new();
        }
        self.rename_to(&path, new_title, false, slash_moves)
    }

    /// Rename a folder to `new_name` (`Workspace::renameFolder`).
    pub fn rename_folder(&mut self, raw_path: &str, new_name: &str, slash_moves: bool) -> String {
        let path = paths::normalize(raw_path);
        if self.vault.is_none() || path.is_empty() || new_name.trim().is_empty() {
            return String::new();
        }
        self.rename_to(&path, new_name, true, slash_moves)
    }

    /// Move `raw_path` into `target_folder` (`""` = root) (`Workspace::movePath`).
    pub fn move_path(&mut self, raw_path: &str, target_folder: &str) -> String {
        if self.vault.is_none() {
            return String::new();
        }
        let path = paths::normalize(raw_path);
        let folder = paths::normalize(target_folder);
        if path.is_empty() || !self.exists(&path) {
            return String::new();
        }
        if !folder.is_empty() {
            let existing = self.vault.as_ref().unwrap().existing_case(&folder);
            if let Some(st) = self.vault.as_mut().unwrap().stat(&existing)
                && !st.is_dir
            {
                self.emit(WorkspaceEvent::ErrorOccurred(
                    tr!("brulion::shell::Workspace", "“%1” is a file, not a folder.")
                        .replace("%1", paths::basename(&folder)),
                ));
                return String::new();
            }
        }
        let to = moved_path(&path, &folder);
        self.relocate(&path, &to)
    }
}
