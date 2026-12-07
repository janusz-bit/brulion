//! The notebook's folders and pages as a flat lazy tree for the sidebar
//! (`src/app/shell/foldertreemodel.h/.cpp`).
//!
//! Only children of expanded folders appear as rows. Vault changes are applied incrementally as
//! removed / inserted runs (never resetting while kept rows stay in order). Debouncing (80 ms)
//! and persistence of expanded folders go through events and [`FolderTreeHost`] (R7).

use std::collections::{HashMap, HashSet};

use brulion_dates::iso_date;
use brulion_markdown::{PageIcon, VaultConfig, is_encrypted_note_path, journal_date_from_path};
use brulion_text::{compare_name_keys, name_sort_key};
use brulion_util::paths;
use brulion_vault::FileStat;

/// Debounce interval for vault change bursts (ms).
pub const REFRESH_DEBOUNCE_MS: u32 = 80;

/// Roles of [`FolderTreeModel`], matching `FolderTreeModel::roleNames()`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FolderTreeRole {
    Name,
    Title,
    Path,
    IsDir,
    Depth,
    Expanded,
    HasChildren,
    FileIcon,
    Special,
    JournalDate,
    PageIcon,
}

/// Role names exposed to QML / Tauri in `FolderTreeRole` order.
pub const ROLE_NAMES: &[&str] = &[
    "name",
    "title",
    "path",
    "isDir",
    "depth",
    "expanded",
    "hasChildren",
    "fileIcon",
    "special",
    "journalDate",
    "pageIcon",
];

/// Materialised row of [`FolderTreeModel`] carrying every role.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderTreeRow {
    pub name: String,
    pub title: String,
    pub path: String,
    pub is_dir: bool,
    pub depth: usize,
    pub expanded: bool,
    pub has_children: bool,
    pub file_icon: String,
    pub special: String,
    pub journal_date: String,
    pub page_icon: PageIcon,
}

/// Drop-target metadata returned by [`FolderTreeModel::get`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DropTargetInfo {
    pub path: String,
    pub is_dir: bool,
    pub expanded: bool,
    pub depth: usize,
}

/// Model and timer events emitted by [`FolderTreeModel`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FolderTreeEvent {
    Reset,
    Inserted {
        first: usize,
        last: usize,
    },
    Removed {
        first: usize,
        last: usize,
    },
    Changed {
        first: usize,
        last: usize,
        roles: Vec<FolderTreeRole>,
    },
    CountChanged,
    ShowAttachmentsChanged,
    StartRefreshTimer(u32),
    StopRefreshTimer,
}

/// Narrow workspace seam for [`FolderTreeModel`].
pub trait FolderTreeHost {
    fn is_open(&self) -> bool;
    fn config(&self) -> VaultConfig;
    fn files(&self) -> Vec<FileStat>;
    fn folders(&self) -> Vec<FileStat>;
    fn page_icon_of(&self, path: &str) -> PageIcon;
    fn load_expanded_folders(&self) -> Vec<String>;
    fn save_expanded_folders(&mut self, folders: &[String]);
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Entry {
    name: String,
    path: String,
    is_dir: bool,
    journal_date: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Row {
    entry: Entry,
    depth: usize,
}

/// Flat lazy tree model of a notebook's folders and pages.
#[derive(Debug, Default)]
pub struct FolderTreeModel {
    show_attachments: bool,
    children: HashMap<String, Vec<Entry>>,
    rows: Vec<Row>,
    expanded: HashSet<String>,
    journals_folder: String,
    refresh_pending: bool,
    events: Vec<FolderTreeEvent>,
}

impl FolderTreeModel {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn take_events(&mut self) -> Vec<FolderTreeEvent> {
        std::mem::take(&mut self.events)
    }

    pub fn show_attachments(&self) -> bool {
        self.show_attachments
    }

    pub fn set_show_attachments(&mut self, host: &mut dyn FolderTreeHost, show: bool) {
        if self.show_attachments == show {
            return;
        }
        self.show_attachments = show;
        self.refresh(host);
        self.events.push(FolderTreeEvent::ShowAttachmentsChanged);
    }

    pub fn count(&self) -> usize {
        self.rows.len()
    }

    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    pub fn is_expanded(&self, folder: &str) -> bool {
        self.expanded.contains(folder)
    }

    pub fn refresh_pending(&self) -> bool {
        self.refresh_pending
    }

    /// Workspace opened or closed (`Workspace::openChanged`).
    pub fn on_open_changed(&mut self, host: &mut dyn FolderTreeHost) {
        self.load_expanded(host);
        self.refresh(host);
    }

    /// Files or folders added, removed or renamed (`Workspace::fileListChanged`).
    pub fn on_file_list_changed(&mut self) {
        self.schedule_refresh();
    }

    /// Vault configuration changed (`Workspace::configChanged`).
    pub fn on_config_changed(&mut self) {
        self.schedule_refresh();
    }

    /// A page's frontmatter properties changed (`Workspace::propertiesRevisionChanged`).
    pub fn on_properties_revision_changed(&mut self) {
        if !self.rows.is_empty() {
            self.events.push(FolderTreeEvent::Changed {
                first: 0,
                last: self.rows.len() - 1,
                roles: vec![FolderTreeRole::PageIcon],
            });
        }
    }

    /// A folder was renamed or moved (`Workspace::folderRenamed`): rebase expanded state.
    pub fn on_folder_renamed(
        &mut self,
        host: &mut dyn FolderTreeHost,
        old_path: &str,
        new_path: &str,
    ) {
        let prefix = format!("{old_path}/");
        let mut rebased = HashSet::with_capacity(self.expanded.len());
        let mut changed = false;
        for f in &self.expanded {
            if f == old_path || f.starts_with(&prefix) {
                rebased.insert(format!("{new_path}{}", &f[old_path.len()..]));
                changed = true;
            } else {
                rebased.insert(f.clone());
            }
        }
        if !changed {
            return;
        }
        self.expanded = rebased;
        self.save_expanded(host);
        self.schedule_refresh();
    }

    /// Called by the host when the 80 ms refresh debounce timer fires.
    pub fn fire_refresh_timer(&mut self, host: &mut dyn FolderTreeHost) {
        if self.refresh_pending {
            self.refresh(host);
        }
    }

    /// Materialise one row with all roles (`FolderTreeModel::data`).
    pub fn row(&self, index: usize, host: &dyn FolderTreeHost) -> Option<FolderTreeRow> {
        let r = self.rows.get(index)?;
        let e = &r.entry;
        let expanded = e.is_dir && self.expanded.contains(&e.path);
        let has_children = e.is_dir && self.children.get(&e.path).is_some_and(|c| !c.is_empty());
        let title = if !e.is_dir && is_encrypted_note_path(&e.path) {
            match e.name.rfind('.') {
                Some(dot) => e.name[..dot].to_owned(),
                None => e.name.clone(),
            }
        } else if e.is_dir || !paths::is_markdown(&e.path) {
            e.name.clone()
        } else {
            paths::page_title(&e.path).to_owned()
        };
        let file_icon = if e.is_dir && e.path == self.journals_folder {
            "calendar-days"
        } else if e.is_dir {
            if expanded { "folder-open" } else { "folder" }
        } else if !e.journal_date.is_empty() {
            "calendar"
        } else if is_encrypted_note_path(&e.path) {
            "lock"
        } else if paths::is_markdown(&e.path) || paths::is_pdf_path(&e.path) {
            "file-text"
        } else if paths::is_picture_path(&e.path) {
            "image"
        } else {
            "file"
        };
        let special = if e.is_dir && e.path == self.journals_folder {
            "journals".to_owned()
        } else {
            String::new()
        };
        let page_icon = if e.is_dir || !host.is_open() {
            PageIcon::default()
        } else {
            host.page_icon_of(&e.path)
        };
        Some(FolderTreeRow {
            name: e.name.clone(),
            title,
            path: e.path.clone(),
            is_dir: e.is_dir,
            depth: r.depth,
            expanded,
            has_children,
            file_icon: file_icon.to_owned(),
            special,
            journal_date: e.journal_date.clone(),
            page_icon,
        })
    }

    /// Materialise all visible rows.
    pub fn rows(&self, host: &dyn FolderTreeHost) -> Vec<FolderTreeRow> {
        (0..self.rows.len())
            .filter_map(|i| self.row(i, host))
            .collect()
    }

    /// Path of row `index`, if in range.
    pub fn path_at(&self, index: usize) -> Option<&str> {
        self.rows.get(index).map(|r| r.entry.path.as_str())
    }

    /// Row index of `path`, or `None` when not visible.
    pub fn index_of(&self, path: &str) -> Option<usize> {
        self.rows.iter().position(|r| r.entry.path == path)
    }

    /// Drop-target metadata for `row` (`None` when out of range).
    pub fn get(&self, row: usize) -> Option<DropTargetInfo> {
        let r = self.rows.get(row)?;
        Some(DropTargetInfo {
            path: r.entry.path.clone(),
            is_dir: r.entry.is_dir,
            expanded: r.entry.is_dir && self.expanded.contains(&r.entry.path),
            depth: r.depth,
        })
    }

    /// Toggle expansion of the folder at `row` (no-op for files or out-of-range rows).
    pub fn toggle(&mut self, host: &mut dyn FolderTreeHost, row: usize) {
        let Some(r) = self.rows.get(row) else {
            return;
        };
        if !r.entry.is_dir {
            return;
        }
        let path = r.entry.path.clone();
        let next = !self.expanded.contains(&path);
        self.set_expanded(host, &path, next);
    }

    /// Set whether `folder` is expanded, updating visible rows and persisting the state.
    pub fn set_expanded(&mut self, host: &mut dyn FolderTreeHost, folder: &str, expanded: bool) {
        if self.expanded.contains(folder) == expanded {
            return;
        }
        if expanded {
            self.expanded.insert(folder.to_owned());
        } else {
            self.expanded.remove(folder);
        }
        self.save_expanded(host);

        let Some(row) = self.index_of(folder) else {
            return;
        };
        if expanded {
            let depth = self.rows[row].depth + 1;
            let children = self.rows_under(folder, depth);
            if !children.is_empty() {
                let first = row + 1;
                let last = row + children.len();
                self.rows.splice(first..first, children);
                self.events.push(FolderTreeEvent::Inserted { first, last });
            }
        } else {
            let base_depth = self.rows[row].depth;
            let mut last = row;
            while last + 1 < self.rows.len() && self.rows[last + 1].depth > base_depth {
                last += 1;
            }
            if last > row {
                self.rows.drain((row + 1)..=last);
                self.events.push(FolderTreeEvent::Removed {
                    first: row + 1,
                    last,
                });
            }
        }
        self.events.push(FolderTreeEvent::Changed {
            first: row,
            last: row,
            roles: vec![FolderTreeRole::Expanded, FolderTreeRole::FileIcon],
        });
        self.events.push(FolderTreeEvent::CountChanged);
    }

    /// Expand every ancestor of `path` to reveal it (flushing any pending debounced refresh first),
    /// returning its visible row index or `None`.
    pub fn reveal(&mut self, host: &mut dyn FolderTreeHost, path: &str) -> Option<usize> {
        if self.refresh_pending {
            self.refresh(host);
        }
        let mut chain = Vec::new();
        let mut folder = paths::dirname(path);
        while !folder.is_empty() {
            chain.push(folder.to_owned());
            folder = paths::dirname(folder);
        }
        chain.reverse();
        for f in chain {
            self.set_expanded(host, &f, true);
        }
        self.index_of(path)
    }

    /// Collapse every expanded folder.
    pub fn collapse_all(&mut self, host: &mut dyn FolderTreeHost) {
        if self.expanded.is_empty() {
            return;
        }
        self.expanded.clear();
        self.save_expanded(host);
        let next = self.rows_under("", 0);
        self.apply_rows(next);
    }

    /// Re-read the vault now and diff visible rows incrementally.
    pub fn refresh(&mut self, host: &mut dyn FolderTreeHost) {
        if self.refresh_pending {
            self.refresh_pending = false;
            self.events.push(FolderTreeEvent::StopRefreshTimer);
        }
        self.rebuild_children(host);
        self.prune_expanded(host);
        let next = self.rows_under("", 0);
        self.apply_rows(next);
    }

    fn schedule_refresh(&mut self) {
        self.refresh_pending = true;
        self.events
            .push(FolderTreeEvent::StartRefreshTimer(REFRESH_DEBOUNCE_MS));
    }

    fn rebuild_children(&mut self, host: &dyn FolderTreeHost) {
        self.children.clear();
        if !host.is_open() {
            return;
        }
        let config = host.config();
        self.journals_folder = paths::normalize(&config.journals_folder);
        let journals_prefix = format!("{}/", self.journals_folder);
        let files = host.files();
        let folders = host.folders();

        let mut with_pages = HashSet::new();
        let mut with_attachments = HashSet::new();
        if !self.show_attachments {
            for f in &files {
                let target = if paths::is_markdown(&f.path) || is_encrypted_note_path(&f.path) {
                    &mut with_pages
                } else {
                    &mut with_attachments
                };
                let mut dir = paths::dirname(&f.path);
                while !dir.is_empty() {
                    target.insert(dir.to_owned());
                    dir = paths::dirname(dir);
                }
            }
        }
        for f in &folders {
            if !self.show_attachments
                && with_attachments.contains(&f.path)
                && !with_pages.contains(&f.path)
            {
                continue;
            }
            self.children
                .entry(paths::dirname(&f.path).to_owned())
                .or_default()
                .push(Entry {
                    name: paths::basename(&f.path).to_owned(),
                    path: f.path.clone(),
                    is_dir: true,
                    journal_date: String::new(),
                });
        }
        for f in &files {
            let page = paths::is_markdown(&f.path);
            if (!self.show_attachments && !page && !is_encrypted_note_path(&f.path))
                || paths::is_conflict_copy(&f.path)
            {
                continue;
            }
            let mut journal_date = String::new();
            if page
                && !self.journals_folder.is_empty()
                && f.path.starts_with(&journals_prefix)
                && let Some(date) = journal_date_from_path(&f.path, &config)
            {
                journal_date = iso_date(date);
            }
            self.children
                .entry(paths::dirname(&f.path).to_owned())
                .or_default()
                .push(Entry {
                    name: paths::basename(&f.path).to_owned(),
                    path: f.path.clone(),
                    is_dir: false,
                    journal_date,
                });
        }

        let journals_folder = &self.journals_folder;
        for (folder, entries) in &mut self.children {
            let in_journals = !journals_folder.is_empty()
                && (folder == journals_folder || folder.starts_with(&journals_prefix));
            let mut keyed: Vec<(String, Entry)> = entries
                .drain(..)
                .map(|e| (name_sort_key(&e.name), e))
                .collect();
            keyed.sort_by(|(ka, a), (kb, b)| {
                if a.is_dir != b.is_dir {
                    return b.is_dir.cmp(&a.is_dir);
                }
                let ja = a.is_dir && a.path == *journals_folder;
                let jb = b.is_dir && b.path == *journals_folder;
                if ja != jb {
                    return jb.cmp(&ja);
                }
                if !a.journal_date.is_empty() || !b.journal_date.is_empty() {
                    if a.journal_date.is_empty() != b.journal_date.is_empty() {
                        return a.journal_date.is_empty().cmp(&b.journal_date.is_empty());
                    }
                    if a.journal_date != b.journal_date {
                        return b.journal_date.cmp(&a.journal_date);
                    }
                }
                let c = compare_name_keys(ka, &a.name, kb, &b.name);
                if in_journals && a.is_dir {
                    c.reverse()
                } else {
                    c
                }
            });
            entries.extend(keyed.into_iter().map(|(_, e)| e));
        }
    }

    fn rows_under(&self, folder: &str, depth: usize) -> Vec<Row> {
        let mut out = Vec::new();
        let Some(children) = self.children.get(folder) else {
            return out;
        };
        for e in children {
            out.push(Row {
                entry: e.clone(),
                depth,
            });
            if e.is_dir && self.expanded.contains(&e.path) {
                out.extend(self.rows_under(&e.path, depth + 1));
            }
        }
        out
    }

    fn row_key(r: &Row) -> String {
        format!(
            "{}:{}",
            if r.entry.is_dir { 'd' } else { 'f' },
            r.entry.path
        )
    }

    fn apply_rows(&mut self, next: Vec<Row>) {
        let before = self.rows.len();
        if self.rows.is_empty() || next.is_empty() {
            if self.rows.is_empty() && next.is_empty() {
                return;
            }
            self.rows = next;
            self.events.push(FolderTreeEvent::Reset);
            self.events.push(FolderTreeEvent::CountChanged);
            return;
        }
        let wanted: HashMap<String, usize> = next
            .iter()
            .enumerate()
            .map(|(i, r)| (Self::row_key(r), i))
            .collect();
        let mut last_pos: Option<usize> = None;
        for r in &self.rows {
            let Some(&pos) = wanted.get(&Self::row_key(r)) else {
                continue;
            };
            if last_pos.is_some_and(|lp| pos <= lp) {
                self.rows = next;
                self.events.push(FolderTreeEvent::Reset);
                self.events.push(FolderTreeEvent::CountChanged);
                return;
            }
            last_pos = Some(pos);
        }
        // Removals in contiguous runs from the end.
        let mut i = self.rows.len();
        while i > 0 {
            i -= 1;
            if wanted.contains_key(&Self::row_key(&self.rows[i])) {
                continue;
            }
            let last = i;
            let mut first = i;
            while first > 0 && !wanted.contains_key(&Self::row_key(&self.rows[first - 1])) {
                first -= 1;
            }
            self.rows.drain(first..=last);
            self.events.push(FolderTreeEvent::Removed { first, last });
            i = first;
        }
        // Insert runs of new rows between the kept rows (which are in `next`'s order).
        let kept: HashSet<String> = self.rows.iter().map(Self::row_key).collect();
        let mut idx = 0;
        while idx < next.len() {
            if idx < self.rows.len() && Self::row_key(&self.rows[idx]) == Self::row_key(&next[idx])
            {
                self.rows[idx] = next[idx].clone();
                idx += 1;
                continue;
            }
            let first = idx;
            let mut last = idx;
            while last + 1 < next.len() && !kept.contains(&Self::row_key(&next[last + 1])) {
                last += 1;
            }
            let slice = next[first..=last].iter().cloned();
            self.rows.splice(first..first, slice);
            self.events.push(FolderTreeEvent::Inserted { first, last });
            idx = last + 1;
        }
        if !self.rows.is_empty() {
            self.events.push(FolderTreeEvent::Changed {
                first: 0,
                last: self.rows.len() - 1,
                roles: vec![
                    FolderTreeRole::HasChildren,
                    FolderTreeRole::Expanded,
                    FolderTreeRole::FileIcon,
                    FolderTreeRole::Special,
                    FolderTreeRole::JournalDate,
                    FolderTreeRole::Title,
                    FolderTreeRole::PageIcon,
                ],
            });
        }
        if self.rows.len() != before {
            self.events.push(FolderTreeEvent::CountChanged);
        }
    }

    fn load_expanded(&mut self, host: &dyn FolderTreeHost) {
        self.expanded.clear();
        if !host.is_open() {
            return;
        }
        for folder in host.load_expanded_folders() {
            self.expanded.insert(folder);
        }
    }

    fn prune_expanded(&mut self, host: &mut dyn FolderTreeHost) {
        if !host.is_open() || self.expanded.is_empty() {
            return;
        }
        let folders: HashSet<String> = host.folders().into_iter().map(|f| f.path).collect();
        let before = self.expanded.len();
        self.expanded.retain(|f| folders.contains(f));
        if self.expanded.len() != before {
            self.save_expanded(host);
        }
    }

    fn save_expanded(&self, host: &mut dyn FolderTreeHost) {
        if !host.is_open() {
            return;
        }
        let mut list: Vec<String> = self.expanded.iter().cloned().collect();
        list.sort();
        host.save_expanded_folders(&list);
    }
}

/// In-memory [`FolderTreeHost`] for tests.
#[derive(Debug, Clone)]
pub struct FakeFolderTreeHost {
    pub open: bool,
    pub config: VaultConfig,
    pub files: Vec<FileStat>,
    pub folders: Vec<FileStat>,
    pub page_icons: HashMap<String, PageIcon>,
    pub stored_expanded: Vec<String>,
}

impl Default for FakeFolderTreeHost {
    fn default() -> Self {
        Self {
            open: true,
            config: VaultConfig::default(),
            files: Vec::new(),
            folders: Vec::new(),
            page_icons: HashMap::new(),
            stored_expanded: Vec::new(),
        }
    }
}

impl FakeFolderTreeHost {
    pub fn new() -> Self {
        Self::default()
    }

    /// Add a file and automatically ensure all of its parent folders exist.
    pub fn add_file(&mut self, path: &str) {
        let p = paths::normalize(path);
        let mut dir = paths::dirname(&p);
        while !dir.is_empty() {
            self.add_folder(dir);
            dir = paths::dirname(dir);
        }
        if !self.files.iter().any(|f| f.path == p) {
            self.files.push(FileStat::new(p, false, 0, 0));
        }
    }

    /// Add a folder and its ancestors.
    pub fn add_folder(&mut self, path: &str) {
        let p = paths::normalize(path);
        if p.is_empty() {
            return;
        }
        let parent = paths::dirname(&p);
        if !parent.is_empty() {
            self.add_folder(parent);
        }
        if !self.folders.iter().any(|f| f.path == p) {
            self.folders.push(FileStat::new(p, true, 0, 0));
        }
    }

    /// Remove a file or folder (and everything inside a folder).
    pub fn remove_path(&mut self, path: &str) {
        let p = paths::normalize(path);
        let prefix = format!("{p}/");
        self.files
            .retain(|f| f.path != p && !f.path.starts_with(&prefix));
        self.folders
            .retain(|f| f.path != p && !f.path.starts_with(&prefix));
        self.page_icons
            .retain(|k, _| k != &p && !k.starts_with(&prefix));
    }

    /// Rename or move a file or folder (and its descendants).
    pub fn rename_path(&mut self, old_path: &str, new_path: &str) {
        let old = paths::normalize(old_path);
        let new = paths::normalize(new_path);
        let prefix = format!("{old}/");
        let parent = paths::dirname(&new);
        if !parent.is_empty() {
            self.add_folder(parent);
        }
        for f in &mut self.files {
            if f.path == old || f.path.starts_with(&prefix) {
                f.path = format!("{new}{}", &f.path[old.len()..]);
            }
        }
        for f in &mut self.folders {
            if f.path == old || f.path.starts_with(&prefix) {
                f.path = format!("{new}{}", &f.path[old.len()..]);
            }
        }
        let icons = std::mem::take(&mut self.page_icons);
        for (k, v) in icons {
            if k == old || k.starts_with(&prefix) {
                self.page_icons
                    .insert(format!("{new}{}", &k[old.len()..]), v);
            } else {
                self.page_icons.insert(k, v);
            }
        }
    }
}

impl FolderTreeHost for FakeFolderTreeHost {
    fn is_open(&self) -> bool {
        self.open
    }

    fn config(&self) -> VaultConfig {
        self.config.clone()
    }

    fn files(&self) -> Vec<FileStat> {
        self.files.clone()
    }

    fn folders(&self) -> Vec<FileStat> {
        self.folders.clone()
    }

    fn page_icon_of(&self, path: &str) -> PageIcon {
        self.page_icons.get(path).cloned().unwrap_or_default()
    }

    fn load_expanded_folders(&self) -> Vec<String> {
        self.stored_expanded.clone()
    }

    fn save_expanded_folders(&mut self, folders: &[String]) {
        self.stored_expanded = folders.to_vec();
    }
}
