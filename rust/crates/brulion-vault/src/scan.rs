//! Listing the folder, diffing it against the cache (rescan, watcher events, writes that find the
//! disk changed) and the file system watcher (`vaultscan.cpp`).
//!
//! One engine serves every source of external changes: a [`ScanScope`] names what to look at
//! (whole trees, the direct children of folders, single files); `collect()` lists exactly that and
//! records which known paths the listing can vouch for; `diff()` compares those with the cache;
//! `pair_renames()` turns "gone + appeared with the same content" into renames; `apply()` updates
//! the cache (History snapshots, watches) and returns the changes.

use std::collections::{BTreeSet, HashMap, HashSet};

use brulion_util::paths;

use crate::config::NOTEBOOK_SETTINGS_FILES;
use crate::contentcache::ContentCache;
use crate::fs::RecordingWatcher;
use crate::types::{
    ChangeSource, ChangeType, FileStat, VaultChange, VaultPath, change_source_name, qstring_cmp,
};
use crate::util::{self, ContentRead, FolderClock, StampedSave};
use crate::vault::{
    ScanState, Timer, Vault, VaultEvent, VaultScanStatus, lower, same_stat, stat_of, tr,
};

/// An entry found on disk while listing the vault.
#[derive(Debug, Clone)]
pub(crate) struct DiskEntry {
    /// Path relative to the root as spelled on disk (may be NFD).
    pub disk_rel: String,
    /// `stat.path` is the normalised vault path.
    pub stat: FileStat,
}

/// Part of the vault to compare with the disk.
#[derive(Debug, Clone, Default)]
pub(crate) struct ScanScope {
    /// Folders listed recursively ("" = the whole vault).
    pub trees: BTreeSet<VaultPath>,
    /// Folders whose direct children are listed.
    pub dirs: BTreeSet<VaultPath>,
    /// Single files to stat.
    pub files: BTreeSet<VaultPath>,
}

impl ScanScope {
    pub fn is_empty(&self) -> bool {
        self.trees.is_empty() && self.dirs.is_empty() && self.files.is_empty()
    }
}

/// What a scan found on disk, and which known paths it can vouch for.
#[derive(Debug, Default)]
pub(crate) struct DiskListing {
    pub files: HashMap<VaultPath, DiskEntry>,
    pub dirs: HashMap<VaultPath, DiskEntry>,
    /// Roots of recursive listings.
    pub trees: HashSet<VaultPath>,
    /// Folders whose direct children were listed.
    pub listed_dirs: HashSet<VaultPath>,
    /// Files stat-ed individually.
    pub checked_files: HashSet<VaultPath>,
    /// Folders that could not be listed (completely): nothing at or below them is covered.
    pub unreadable: HashSet<VaultPath>,
    /// A folder link to outside was left out (following is off).
    pub outside_link_skipped: bool,
    /// Listed folders' fine stamps taken before listing them.
    pub stamps: HashMap<VaultPath, i64>,
    /// Regular files with the name of a leftover of an own atomic write, relative to the root as
    /// spelled on disk.
    pub leftovers: Vec<String>,
}

/// True when `path` or a folder above it (the vault folder "" included) is one of `folders`.
fn at_or_below(folders: &HashSet<VaultPath>, path: &str) -> bool {
    if folders.is_empty() {
        return false;
    }
    let mut cur = path;
    loop {
        if folders.contains(cur) {
            return true;
        }
        if cur.is_empty() {
            return false;
        }
        cur = paths::dirname(cur);
    }
}

impl DiskListing {
    pub fn in_listed_tree(&self, path: &str) -> bool {
        at_or_below(&self.trees, path)
    }

    pub fn within_unreadable(&self, path: &str) -> bool {
        at_or_below(&self.unreadable, path)
    }

    /// True when the listing shows every child of `dir`.
    pub fn covers_children_of(&self, dir: &str) -> bool {
        if self.within_unreadable(dir) {
            return false;
        }
        if self.in_listed_tree(dir) {
            return true;
        }
        let mut cur = dir;
        loop {
            if self.listed_dirs.contains(cur) {
                return true;
            }
            if cur.is_empty() || self.dirs.contains_key(cur) {
                return false;
            }
            cur = paths::dirname(cur);
        }
    }

    pub fn covers_file(&self, path: &str) -> bool {
        self.checked_files.contains(path) || self.covers_children_of(paths::dirname(path))
    }

    pub fn covers_dir(&self, dir: &str) -> bool {
        !dir.is_empty()
            && !self.within_unreadable(dir)
            && self.covers_children_of(paths::dirname(dir))
    }
}

/// Known state versus disk for the covered part of the vault (each list sorted by path).
#[derive(Debug, Default)]
pub(crate) struct ScanDiff {
    pub vanished_files: Vec<FileStat>,
    pub vanished_dirs: Vec<VaultPath>,
    pub modified_files: Vec<DiskEntry>,
    pub appeared_files: Vec<DiskEntry>,
    pub appeared_dirs: Vec<DiskEntry>,
}

#[derive(Debug, Clone)]
pub(crate) struct RenamePair {
    pub from: FileStat,
    pub to: DiskEntry,
}

/// How well `to` fits as the new name of `from` (both with the same content): two points per
/// trailing path segment they share, plus one for a rename in place.
fn rename_score(from: &str, to: &str) -> i32 {
    let a: Vec<&str> = from.split('/').collect();
    let b: Vec<&str> = to.split('/').collect();
    let common = a
        .iter()
        .rev()
        .zip(b.iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    2 * common as i32 + i32::from(paths::dirname(from) == paths::dirname(to))
}

fn by_entry_path(a: &DiskEntry, b: &DiskEntry) -> std::cmp::Ordering {
    qstring_cmp(&a.stat.path, &b.stat.path)
}

impl Vault {
    // --- listing -----------------------------------------------------------------------------

    pub(crate) fn list_children(
        &self,
        dir: &str,
        dir_rel: &str,
        recursive: bool,
        out: &mut DiskListing,
    ) {
        struct Folder {
            path: VaultPath,
            rel: String,
            recursive: bool,
        }
        let mut todo = vec![Folder {
            path: dir.to_string(),
            rel: dir_rel.to_string(),
            recursive,
        }];
        while let Some(folder) = todo.pop() {
            if out.listed_dirs.contains(&folder.path) || out.unreadable.contains(&folder.path) {
                continue;
            }
            let abs_dir = self.abs_of_disk_rel(&folder.rel);
            let own = self.fs.metadata(&abs_dir).and_then(|m| m.target);
            if !own.as_ref().is_some_and(|t| t.readable && t.executable) {
                out.unreadable.insert(folder.path);
                continue;
            }
            // Taken before the listing: a change while listing leaves the folder at another stamp.
            let stamp = util::fine_mtime(self.fs.as_ref(), &abs_dir);
            let names = match self.fs.read_dir(&abs_dir) {
                Ok(names) => names,
                Err(_) => {
                    out.unreadable.insert(folder.path);
                    continue;
                }
            };
            out.listed_dirs.insert(folder.path.clone());
            self.listed_folder_count
                .set(self.listed_folder_count.get() + 1);
            if let Some(stamp) = stamp {
                out.stamps.insert(folder.path.clone(), stamp);
            }
            for name in names {
                if name.contains('\\') {
                    continue; // would be read as a separator by paths::normalize
                }
                let path = paths::join(&folder.path, &name);
                if path.is_empty() {
                    continue;
                }
                let rel = if folder.rel.is_empty() {
                    name.clone()
                } else {
                    format!("{}/{name}", folder.rel)
                };
                let abs = self.abs_of_disk_rel(&rel);
                let Some(meta) = self.fs.metadata(&abs) else {
                    continue;
                };
                if meta.is_dir() {
                    if meta.is_symlink && !self.follows_link(&abs, &folder.rel) {
                        out.outside_link_skipped = out.outside_link_skipped
                            || (!self.follow_outside_links
                                && self.leads_outside(&abs, &folder.rel));
                        continue;
                    }
                    if path == util::CONFIG_FOLDER {
                        todo.push(Folder {
                            path,
                            rel,
                            recursive: false,
                        });
                        continue;
                    }
                    if !util::is_tracked(&path) || out.dirs.contains_key(&path) {
                        continue;
                    }
                    out.dirs.insert(
                        path.clone(),
                        DiskEntry {
                            disk_rel: rel.clone(),
                            stat: stat_of(&meta, &path),
                        },
                    );
                    if folder.recursive || !self.dirs.contains_key(&path) {
                        if !folder.recursive {
                            out.trees.insert(path.clone());
                        }
                        todo.push(Folder {
                            path,
                            rel,
                            recursive: true,
                        });
                    }
                } else if meta.is_file() && !meta.is_symlink {
                    if util::is_tracked(&path) {
                        out.files.entry(path.clone()).or_insert_with(|| DiskEntry {
                            disk_rel: rel,
                            stat: stat_of(&meta, &path),
                        });
                    } else if util::is_leftover_temp_name(&name) {
                        out.leftovers.push(rel);
                    }
                }
            }
        }
    }

    pub(crate) fn collect(&self, scope: &ScanScope) -> DiskListing {
        let mut out = DiskListing::default();
        let mut parents: BTreeSet<VaultPath> = scope.dirs.clone();
        for tree in &scope.trees {
            if !self.is_dir_on_disk(tree) {
                parents.insert(paths::dirname(tree).to_string());
                continue;
            }
            out.trees.insert(tree.clone());
            if !tree.is_empty() && util::is_tracked(tree) {
                if let Some(st) = self.disk_stat(tree) {
                    out.dirs.insert(
                        tree.clone(),
                        DiskEntry {
                            disk_rel: self.disk_rel(tree),
                            stat: st,
                        },
                    );
                }
                out.checked_files.insert(tree.clone());
            }
            self.list_children(tree, &self.disk_rel(tree), true, &mut out);
        }
        for file in &scope.files {
            match self.disk_stat(file) {
                Some(st) if !st.is_dir => {
                    out.checked_files.insert(file.clone());
                    if util::is_tracked(file) && !out.files.contains_key(file) {
                        out.files.insert(
                            file.clone(),
                            DiskEntry {
                                disk_rel: self.disk_rel(file),
                                stat: st,
                            },
                        );
                    }
                }
                _ => {
                    parents.insert(paths::dirname(file).to_string());
                }
            }
        }
        for mut dir in parents {
            while !dir.is_empty() && !self.is_dir_on_disk(&dir) {
                dir = paths::dirname(&dir).to_string();
            }
            let rel = self.disk_rel(&dir);
            self.list_children(&dir, &rel, false, &mut out);
        }
        out
    }

    pub(crate) fn adopt_listing(&mut self, listing: &DiskListing) {
        let mut folders: Vec<&DiskEntry> = listing.dirs.values().collect();
        folders.sort_by(|a, b| by_entry_path(a, b));
        for entry in folders {
            self.remember_disk_name(&entry.stat.path, &entry.disk_rel);
            self.track_dir(&entry.stat);
        }
        let mut files: Vec<&DiskEntry> = listing.files.values().collect();
        files.sort_by(|a, b| by_entry_path(a, b));
        for entry in files {
            self.remember_disk_name(&entry.stat.path, &entry.disk_rel);
            self.track_file(&entry.stat);
        }
        self.adopt_stamps(listing);
    }

    pub(crate) fn adopt_stamps(&mut self, listing: &DiskListing) {
        for dir in &listing.listed_dirs {
            match listing.stamps.get(dir) {
                Some(&stamp)
                    if !listing.within_unreadable(dir)
                        && (dir.is_empty() || self.dirs.contains_key(dir)) =>
                {
                    self.folder_stamps.insert(dir.clone(), stamp);
                }
                _ => {
                    self.folder_stamps.remove(dir);
                }
            }
        }
    }

    // --- diffing -----------------------------------------------------------------------------

    pub(crate) fn cover_candidates(
        &self,
        listing: &DiskListing,
    ) -> (Vec<VaultPath>, Vec<VaultPath>) {
        if listing.trees.contains("") {
            return (
                self.files.keys().cloned().collect(),
                self.dirs.keys().cloned().collect(),
            );
        }
        let mut out_files: Vec<VaultPath> = listing
            .checked_files
            .iter()
            .filter(|f| self.files.contains_key(*f))
            .cloned()
            .collect();
        let mut out_dirs: Vec<VaultPath> = Vec::new();
        let mut visited: HashSet<VaultPath> = HashSet::new();
        let mut todo: Vec<VaultPath> = listing.listed_dirs.iter().cloned().collect();
        todo.extend(listing.trees.iter().cloned());
        while let Some(dir) = todo.pop() {
            if !visited.insert(dir.clone()) {
                continue;
            }
            if let Some(children) = self.child_files.get(&dir) {
                out_files.extend(
                    children
                        .iter()
                        .filter(|f| !listing.checked_files.contains(*f))
                        .cloned(),
                );
            }
            if let Some(children) = self.child_dirs.get(&dir) {
                for child in children {
                    out_dirs.push(child.clone());
                    if !listing.dirs.contains_key(child) {
                        todo.push(child.clone());
                    }
                }
            }
            if dir.is_empty() {
                todo.push(util::CONFIG_FOLDER.to_string());
            }
        }
        (out_files, out_dirs)
    }

    pub(crate) fn diff(&self, listing: &DiskListing) -> ScanDiff {
        let mut out = ScanDiff::default();
        let (candidate_files, candidate_dirs) = self.cover_candidates(listing);
        for path in &candidate_files {
            if !listing.covers_file(path) {
                continue;
            }
            let known = &self.files[path];
            match listing.files.get(path) {
                None => out.vanished_files.push(known.clone()),
                Some(disk) => {
                    if !same_stat(&disk.stat, known)
                        || self.stale_content.contains(path)
                        || self.unsettled.contains_key(path)
                    {
                        out.modified_files.push(disk.clone());
                    }
                }
            }
        }
        for dir in &candidate_dirs {
            if listing.covers_dir(dir) && !listing.dirs.contains_key(dir) {
                out.vanished_dirs.push(dir.clone());
            }
        }
        for (path, entry) in &listing.files {
            if !self.files.contains_key(path) {
                out.appeared_files.push(entry.clone());
            }
        }
        for (path, entry) in &listing.dirs {
            if !self.dirs.contains_key(path) {
                out.appeared_dirs.push(entry.clone());
            }
        }
        #[cfg(debug_assertions)]
        {
            let file_set: HashSet<&VaultPath> = candidate_files.iter().collect();
            let dir_set: HashSet<&VaultPath> = candidate_dirs.iter().collect();
            for path in self.files.keys() {
                debug_assert!(
                    file_set.contains(path) || !listing.covers_file(path),
                    "diff: {path}"
                );
            }
            for path in self.dirs.keys() {
                debug_assert!(
                    dir_set.contains(path) || !listing.covers_dir(path),
                    "diff: {path}"
                );
            }
        }
        crate::types::sort_by_path(&mut out.vanished_files);
        out.vanished_dirs.sort_by(|a, b| qstring_cmp(a, b));
        out.modified_files.sort_by(by_entry_path);
        out.appeared_files.sort_by(by_entry_path);
        out.appeared_dirs.sort_by(by_entry_path);
        out
    }

    /// The content of a listed file; `None` when it cannot be read — `too_big` when it holds more
    /// than the cache's item limit after all.
    pub(crate) fn read_entry(&self, entry: &DiskEntry, too_big: &mut bool) -> Option<Vec<u8>> {
        let read = util::read_content(
            self.fs.as_ref(),
            &self.abs_of_disk_rel(&entry.disk_rel),
            ContentCache::MAX_ITEM_BYTES as u64,
        );
        *too_big = matches!(read, ContentRead::TooBig);
        read.into_bytes()
    }

    pub(crate) fn entry_hash(
        &self,
        entry: &DiskEntry,
        hash_cache: &mut HashMap<VaultPath, String>,
    ) -> Option<String> {
        if let Some(hash) = hash_cache.get(&entry.stat.path) {
            return Some(hash.clone());
        }
        let mut too_big = false;
        let bytes = self.read_entry(entry, &mut too_big);
        if bytes.is_none() && !too_big {
            return None;
        }
        let hash = bytes.map_or_else(String::new, |b| brulion_text::fnv1a64_hex(&b));
        hash_cache.insert(entry.stat.path.clone(), hash.clone());
        Some(hash)
    }

    pub(crate) fn same_content(
        &self,
        vanished: &FileStat,
        appeared: &DiskEntry,
        hash_cache: &mut HashMap<VaultPath, String>,
    ) -> bool {
        let known = self.hashes.get(&vanished.path).cloned().unwrap_or_default();
        if known.is_empty() || appeared.stat.size > ContentCache::MAX_ITEM_BYTES {
            return vanished.mtime == appeared.stat.mtime;
        }
        let hash = self.entry_hash(appeared, hash_cache);
        if hash.as_deref() == Some("") {
            return vanished.mtime == appeared.stat.mtime;
        }
        hash.as_deref() == Some(known.as_str())
    }

    pub(crate) fn pair_renames(
        &self,
        found: &ScanDiff,
        hash_cache: &mut HashMap<VaultPath, String>,
    ) -> Vec<RenamePair> {
        let mut pairs = Vec::new();
        let gone = &found.vanished_files;
        if gone.is_empty() || found.appeared_files.is_empty() {
            return pairs;
        }
        let mut by_size: HashMap<i64, Vec<usize>> = HashMap::new();
        for (i, g) in gone.iter().enumerate() {
            by_size.entry(g.size).or_default().push(i);
        }
        let mut used = vec![false; gone.len()];
        for appeared in &found.appeared_files {
            let mut best: Option<usize> = None;
            let mut best_score = -1;
            let candidates = by_size
                .get(&appeared.stat.size)
                .cloned()
                .unwrap_or_default();
            for i in candidates {
                let old = &gone[i];
                if used[i] || !self.same_content(old, appeared, hash_cache) {
                    continue;
                }
                let score = rename_score(&old.path, &appeared.stat.path);
                let better = score > best_score
                    || (score == best_score
                        && best.is_some_and(|b| {
                            qstring_cmp(&old.path, &gone[b].path) == std::cmp::Ordering::Less
                        }));
                if better {
                    best = Some(i);
                    best_score = score;
                }
            }
            if let Some(best) = best {
                used[best] = true;
                pairs.push(RenamePair {
                    from: gone[best].clone(),
                    to: appeared.clone(),
                });
            }
        }
        pairs
    }

    // --- applying a diff ----------------------------------------------------------------------

    pub(crate) fn apply_modified(
        &mut self,
        entry: &DiskEntry,
        source: ChangeSource,
    ) -> Option<VaultChange> {
        let path = entry.stat.path.clone();
        self.stale_content.remove(&path);
        let mut by_stat = !self.compares_content(&entry.stat);
        let bytes = if by_stat {
            None
        } else {
            self.read_entry(entry, &mut by_stat)
        };
        let reason = change_source_name(source);
        if by_stat {
            self.snapshot_outside_change(&path, reason);
            self.hashes.remove(&path);
            self.contents.remove(&path);
            self.track_file(&entry.stat);
            self.watch_file(&path);
            return Some(VaultChange::new(ChangeType::Modified, path, source));
        }
        let Some(bytes) = bytes else {
            self.snapshot_outside_change(&path, reason);
            self.unwatch(&path);
            self.untrack_file(&path);
            self.not_opened.insert(path.clone());
            return Some(VaultChange::new(ChangeType::Deleted, path, source));
        };
        let hash = brulion_text::fnv1a64_hex(&bytes);
        let same = self.hashes.get(&path).is_some_and(|h| *h == hash);
        if !same {
            self.snapshot_outside_change(&path, reason);
        }
        self.track_file(&entry.stat);
        self.remember_content(&path, &bytes, false, Some(&hash), None, None);
        self.watch_file(&path);
        if same {
            if self.unsettled.contains_key(&path) {
                self.settle_if_due(&path);
            } else {
                self.note_unsettled(&entry.stat, false, None);
            }
            return None;
        }
        self.note_unsettled(&entry.stat, false, None);
        Some(VaultChange::new(ChangeType::Modified, path, source))
    }

    pub(crate) fn adopt_file(
        &mut self,
        entry: &DiskEntry,
        hash_cache: &HashMap<VaultPath, String>,
    ) -> bool {
        let path = entry.stat.path.clone();
        let mut by_stat =
            !util::is_text_path(&path) || entry.stat.size > ContentCache::MAX_ITEM_BYTES;
        let bytes = if by_stat {
            None
        } else {
            self.read_entry(entry, &mut by_stat)
        };
        if !by_stat && bytes.is_none() {
            self.not_opened.insert(path);
            return false; // gone again, or it does not open
        }
        self.remember_disk_name(&path, &entry.disk_rel);
        self.track_file(&entry.stat);
        if let Some(bytes) = bytes {
            self.remember_content(&path, &bytes, false, None, None, None);
            self.note_unsettled(&entry.stat, false, None);
        } else if let Some(hash) = hash_cache.get(&path).filter(|h| !h.is_empty()) {
            self.hashes.insert(path.clone(), hash.clone());
        }
        self.watch_file(&path);
        true
    }

    pub(crate) fn apply(
        &mut self,
        found: &ScanDiff,
        renames: &[RenamePair],
        hash_cache: &HashMap<VaultPath, String>,
        source: ChangeSource,
    ) -> Vec<VaultChange> {
        let renamed_from: HashSet<&str> = renames.iter().map(|p| p.from.path.as_str()).collect();
        let renamed_to: HashSet<&str> = renames.iter().map(|p| p.to.stat.path.as_str()).collect();
        let mut deleted = Vec::new();
        let mut renamed = Vec::new();
        let mut modified = Vec::new();
        let mut created = Vec::new();
        let reason = change_source_name(source);
        for gone in &found.vanished_files {
            if renamed_from.contains(gone.path.as_str()) {
                continue;
            }
            self.snapshot_outside_change(&gone.path, reason);
            self.unwatch(&gone.path);
            self.untrack_file(&gone.path);
            deleted.push(VaultChange::new(
                ChangeType::Deleted,
                gone.path.clone(),
                source,
            ));
        }
        for dir in &found.vanished_dirs {
            let doomed: Vec<VaultPath> = self
                .dirs
                .keys()
                .filter(|k| util::is_within(k, dir))
                .cloned()
                .collect();
            for folder in doomed {
                self.unwatch(&folder);
                self.untrack_dir(&folder);
            }
        }
        for entry in &found.appeared_dirs {
            self.remember_disk_name(&entry.stat.path, &entry.disk_rel);
            self.track_dir(&entry.stat);
            self.watch_dir(&entry.stat.path);
        }
        for pair in renames {
            self.unwatch(&pair.from.path);
            self.remember_disk_name(&pair.to.stat.path, &pair.to.disk_rel);
            self.move_file_state(&pair.from.path, &pair.to.stat);
            renamed.push(VaultChange::renamed(
                pair.to.stat.path.clone(),
                pair.from.path.clone(),
                source,
            ));
        }
        for entry in &found.modified_files {
            if let Some(change) = self.apply_modified(entry, source) {
                if change.kind == ChangeType::Deleted {
                    deleted.push(change);
                } else {
                    modified.push(change);
                }
            }
        }
        for entry in &found.appeared_files {
            if renamed_to.contains(entry.stat.path.as_str()) || !self.adopt_file(entry, hash_cache)
            {
                continue;
            }
            created.push(VaultChange::new(
                ChangeType::Created,
                entry.stat.path.clone(),
                source,
            ));
        }
        deleted.extend(renamed);
        deleted.extend(modified);
        deleted.extend(created);
        deleted
    }

    pub(crate) fn reconcile(
        &mut self,
        scope: &ScanScope,
        source: ChangeSource,
    ) -> Vec<VaultChange> {
        if scope.is_empty() || !self.is_open {
            return Vec::new();
        }
        if let Some(problem) = self.root_problem(false) {
            self.set_scan_status(problem);
            return Vec::new();
        }
        let mut listing = self.collect(scope);
        self.verify_listing(&mut listing);
        let found = self.diff(&listing);
        if (!found.vanished_files.is_empty() || !found.vanished_dirs.is_empty())
            && let Some(problem) = self.root_problem(true)
        {
            self.set_scan_status(problem);
            return Vec::new();
        }
        let mut hash_cache: HashMap<VaultPath, String> = HashMap::new();
        let renames = self.pair_renames(&found, &mut hash_cache);
        let changes = self.apply(&found, &renames, &hash_cache, source);
        self.adopt_spellings(&listing);
        self.sync_config_folder_watch();
        self.note_listing(&listing, scope.trees.contains(""));
        self.adopt_stamps(&listing);
        changes
    }

    // --- scan safety -------------------------------------------------------------------------

    pub(crate) fn probe_storage(&self) -> String {
        match &self.storage_probe {
            Some(probe) => probe(&self.root),
            None => self.fs.storage_id(&self.root),
        }
    }

    pub(crate) fn root_problem(&self, check_storage: bool) -> Option<VaultScanStatus> {
        if !self.is_dir_on_disk("") {
            return Some(VaultScanStatus {
                state: ScanState::RootMissing,
                unreadable_folders: Vec::new(),
                message: format!("The vault folder is missing: {}", self.root),
            });
        }
        if !check_storage || self.storage_id.is_empty() {
            return None;
        }
        let current = self.probe_storage();
        if current.is_empty() || current == self.storage_id {
            return None;
        }
        Some(VaultScanStatus {
            state: ScanState::StorageChanged,
            unreadable_folders: Vec::new(),
            message: format!(
                "The vault folder {} is on another storage than when it was opened ({current}, was {})",
                self.root, self.storage_id
            ),
        })
    }

    /// Writes need the vault folder on the storage it was opened on; the storage identity is
    /// re-read at most once a second.
    pub(crate) fn require_storage(&mut self) -> bool {
        const RECHECK_NS: u64 = 1_000_000_000;
        if let Some(at) = self.storage_checked
            && self.fs.monotonic_ns().saturating_sub(at) < RECHECK_NS
            && self.is_dir_on_disk("")
        {
            return true;
        }
        if let Some(problem) = self.root_problem(true) {
            self.storage_checked = None;
            let message = if problem.state == ScanState::RootMissing {
                tr(
                    "The vault folder is missing (unmounted?): %1",
                    &[&self.root],
                )
            } else {
                tr(
                    "The vault folder is on another storage than when it was opened (unmounted?): %1",
                    &[&self.root],
                )
            };
            return self.fail(message);
        }
        self.storage_checked = Some(self.fs.monotonic_ns());
        true
    }

    pub(crate) fn verify_listing(&self, listing: &mut DiskListing) {
        let mut listed_lower: Option<HashSet<String>> = None;
        let mut case_variant_listed = |listing: &DiskListing, path: &str| {
            let set = listed_lower.get_or_insert_with(|| {
                listing
                    .files
                    .keys()
                    .chain(listing.dirs.keys())
                    .map(|k| lower(k))
                    .collect()
            });
            set.contains(&lower(path))
        };
        let (candidate_files, candidate_dirs) = self.cover_candidates(listing);
        for dir in &candidate_dirs {
            if listing.dirs.contains_key(dir) || !listing.covers_dir(dir) {
                continue;
            }
            let abs = self.abs_path(dir);
            let meta = self.fs.metadata(&abs);
            if self.follow_outside_links
                && meta.as_ref().is_some_and(|m| m.is_symlink && !m.exists())
            {
                listing.unreadable.insert(dir.clone());
            } else if self.is_dir_on_disk(dir) && !case_variant_listed(listing, dir) {
                listing.unreadable.insert(paths::dirname(dir).to_string());
            }
        }
        for path in &candidate_files {
            if listing.files.contains_key(path) || !listing.covers_file(path) {
                continue;
            }
            if self.disk_stat(path).is_some_and(|st| !st.is_dir)
                && !case_variant_listed(listing, path)
            {
                listing.unreadable.insert(paths::dirname(path).to_string());
            }
        }
    }

    pub(crate) fn note_listing(&mut self, listing: &DiskListing, full: bool) {
        if full {
            self.outside_links_skipped = listing.outside_link_skipped;
        }
        let mut folders: HashSet<VaultPath> = listing.unreadable.clone();
        if !full {
            for folder in &self.scan_status.unreadable_folders {
                if !listing.listed_dirs.contains(folder) && !listing.in_listed_tree(folder) {
                    folders.insert(folder.clone());
                }
            }
        }
        let mut status = VaultScanStatus::default();
        if !folders.is_empty() {
            status.state = ScanState::Unreadable;
            status.unreadable_folders = folders.into_iter().collect();
            status.unreadable_folders.sort_by(|a, b| qstring_cmp(a, b));
            let shown: Vec<String> = status
                .unreadable_folders
                .iter()
                .map(|f| {
                    if f.is_empty() {
                        "(vault folder)".to_string()
                    } else {
                        f.clone()
                    }
                })
                .collect();
            status.message = format!(
                "{} folder(s) could not be read; their content is kept as it was: {}",
                shown.len(),
                shown.join(", ")
            );
        }
        self.set_scan_status(status);
    }

    pub(crate) fn set_scan_status(&mut self, status: VaultScanStatus) {
        if status == self.scan_status {
            return;
        }
        self.scan_status = status;
        self.emit(VaultEvent::ScanStatusChanged);
    }

    // --- watching ----------------------------------------------------------------------------

    pub(crate) fn start_batch_timer(&mut self) {
        if !self.batch_active {
            self.batch_active = true;
            let ms = self.batch_interval_ms;
            self.emit(VaultEvent::StartTimer {
                timer: Timer::Batch,
                ms,
            });
        }
    }

    pub(crate) fn stop_batch_timer(&mut self) {
        if self.batch_active {
            self.batch_active = false;
            self.emit(VaultEvent::StopTimer {
                timer: Timer::Batch,
            });
        }
    }

    pub(crate) fn start_watching_impl(&mut self) {
        self.watch_requested = true;
        if self.watcher.is_some() || !self.is_open {
            return;
        }
        let mut watcher: Box<dyn crate::fs::VaultWatcher> = match &mut self.watcher_factory {
            Some(factory) => factory(),
            None => Box::new(RecordingWatcher::new(self.fs.clone())),
        };
        let mut to_watch = vec![self.root.clone()];
        let mut dirs: Vec<&VaultPath> = self.dirs.keys().collect();
        dirs.sort_by(|a, b| qstring_cmp(a, b));
        to_watch.extend(dirs.into_iter().map(|d| self.abs_path(d)));
        for settings in NOTEBOOK_SETTINGS_FILES {
            if self.files.contains_key(settings) {
                to_watch.push(self.abs_path(settings));
            }
        }
        for file in &self.file_watches {
            if self.files.contains_key(file) {
                to_watch.push(self.abs_path(file));
            }
        }
        let _failed = watcher.add_paths(&to_watch);
        self.watcher = Some(watcher);
        self.sync_config_folder_watch();
    }

    pub(crate) fn stop_watching_impl(&mut self) {
        self.watch_requested = false;
        self.watcher = None;
    }

    pub(crate) fn watches_file(&self, path: &str) -> bool {
        crate::config::is_notebook_settings_file(path)
            || self.file_watches.iter().any(|f| f == path)
    }

    /// (Re-)arms the watch on `path` when it is watched itself.
    pub(crate) fn watch_file(&mut self, path: &str) {
        if self.watcher.is_none() || !util::is_tracked(path) || !self.watches_file(path) {
            return;
        }
        let abs = self.abs_path(path);
        let known = self.files.contains_key(path);
        if let Some(watcher) = self.watcher.as_mut() {
            watcher.remove_paths(std::slice::from_ref(&abs));
            if known {
                watcher.add_paths(&[abs]);
            }
        }
    }

    pub(crate) fn keep_watching(&mut self, path: &str) {
        if path.is_empty() {
            return;
        }
        if let Some(at) = self.file_watches.iter().position(|f| f == path) {
            let p = self.file_watches.remove(at);
            self.file_watches.push(p);
            return;
        }
        self.file_watches.push(path.to_string());
        if self.file_watches.len() > MAX_FILE_WATCHES {
            let oldest = self.file_watches.remove(0);
            if !crate::config::is_notebook_settings_file(&oldest) {
                let abs = self.abs_path(&oldest);
                if let Some(watcher) = self.watcher.as_mut() {
                    watcher.remove_paths(&[abs]);
                }
            }
        }
        self.watch_file(path);
    }

    pub(crate) fn stop_watching_file(&mut self, path: &str) {
        let Some(at) = self.file_watches.iter().position(|f| f == path) else {
            return;
        };
        self.file_watches.remove(at);
        if crate::config::is_notebook_settings_file(path) {
            return;
        }
        let abs = self.abs_path(path);
        if let Some(watcher) = self.watcher.as_mut() {
            watcher.remove_paths(&[abs]);
        }
    }

    pub(crate) fn move_file_watch(&mut self, from: &str, to: &str) {
        let Some(at) = self.file_watches.iter().position(|f| f == from) else {
            return;
        };
        if from == to {
            return;
        }
        if self.file_watches.iter().any(|f| f == to) {
            self.file_watches.remove(at);
        } else {
            self.file_watches[at] = to.to_string();
        }
    }

    pub(crate) fn watch_dir(&mut self, path: &str) {
        let abs = self.abs_path(path);
        if let Some(watcher) = self.watcher.as_mut() {
            watcher.add_paths(&[abs]);
        }
    }

    pub(crate) fn unwatch(&mut self, path: &str) {
        if self.watcher.is_none() {
            return;
        }
        let abs = self.abs_path(path);
        if let Some(watcher) = self.watcher.as_mut() {
            watcher.remove_paths(&[abs]);
        }
    }

    pub(crate) fn sync_config_folder_watch(&mut self) {
        if self.watcher.is_none() {
            return;
        }
        if self.is_dir_on_disk(util::CONFIG_FOLDER) {
            self.watch_dir(util::CONFIG_FOLDER);
        } else {
            self.unwatch(util::CONFIG_FOLDER);
        }
    }

    pub(crate) fn schedule_check(&mut self, path: &str) {
        self.pending_files.insert(path.to_string());
        self.start_batch_timer();
    }

    /// A batch queued for the folder may hold another program's change — unless it is the echo
    /// of an own write that left the folder at its known stamp.
    pub(crate) fn foreign_batch_pending(&self, dir: &str) -> bool {
        self.pending_dirs.contains(dir) && !self.own_echoes.contains_key(dir)
    }

    pub(crate) fn probes_folder_clock(&self, dir: &str) -> bool {
        self.watcher.is_some()
            && !self.coarse_folder_times
            && !self.fine_clock_folders.contains(dir)
    }

    fn echo_now_ms(&mut self) -> i64 {
        let now = self.fs.monotonic_ns();
        let start = *self.echo_clock_start.get_or_insert(now);
        (now.saturating_sub(start) / 1_000_000) as i64
    }

    /// After an own atomic write into `dir`: when the vault knew the folder's entries at
    /// `save.before` and nothing but the write's own steps changed them (only where the folder's
    /// clock was probed Fine), it knows them after the write too, and the watcher's echo of the
    /// write needs no listing.
    pub(crate) fn note_own_write(&mut self, dir: &str, save: &StampedSave, pending_before: bool) {
        match save.folder_clock {
            Some(FolderClock::Fine) => {
                self.fine_clock_folders.insert(dir.to_string());
            }
            Some(FolderClock::Coarse) | Some(FolderClock::Unknown) => {
                self.coarse_folder_times = true
            }
            None => {}
        }
        if (save.before.is_some() && save.before == save.after_temp)
            || (save.before_rename.is_some() && save.before_rename == save.after)
        {
            self.coarse_folder_times = true;
        }
        let known = self.folder_stamps.get(dir).copied();
        let trusted = !self.coarse_folder_times
            && self.fine_clock_folders.contains(dir)
            && !pending_before
            && save.before.is_some()
            && save.after_temp.is_some()
            && save.before_rename.is_some()
            && save.after.is_some()
            && known.is_some()
            && known == save.before
            && save.after_temp == save.before_rename;
        if !trusted {
            self.folder_stamps.remove(dir);
            self.own_echoes.remove(dir);
            return;
        }
        let now = self.echo_now_ms();
        self.folder_stamps
            .insert(dir.to_string(), save.after.unwrap_or_default());
        let wait = 2000.max(2 * i64::from(self.batch_interval_ms));
        self.own_echoes.insert(dir.to_string(), now + wait);
    }

    pub(crate) fn process_pending_events_impl(&mut self) {
        if !self.writes.is_empty() {
            let now = self.fs.monotonic_ns();
            let since = match self.batch_deferred {
                Some(since) => since,
                None => {
                    self.batch_deferred = Some(now);
                    self.write_wait_active = true;
                    self.emit(VaultEvent::StartTimer {
                        timer: Timer::WriteWait,
                        ms: MAX_ECHO_WAIT_MS as i32,
                    });
                    now
                }
            };
            if now.saturating_sub(since) < MAX_ECHO_WAIT_MS * 1_000_000 {
                return;
            }
            self.wait_for_writes();
        }
        self.batch_deferred = None;
        if self.write_wait_active {
            self.write_wait_active = false;
            self.emit(VaultEvent::StopTimer {
                timer: Timer::WriteWait,
            });
        }
        self.stop_batch_timer();
        let mut scope = ScanScope {
            trees: BTreeSet::new(),
            dirs: std::mem::take(&mut self.pending_dirs).into_iter().collect(),
            files: std::mem::take(&mut self.pending_files)
                .into_iter()
                .collect(),
        };
        if !self.own_echoes.is_empty() {
            let now = self.echo_now_ms();
            let echoes: Vec<(VaultPath, i64)> = self
                .own_echoes
                .iter()
                .map(|(d, t)| (d.clone(), *t))
                .collect();
            for (dir, until) in echoes {
                let expected = until >= now;
                if !scope.dirs.contains(&dir) {
                    if !expected {
                        self.own_echoes.remove(&dir);
                    }
                    continue;
                }
                self.own_echoes.remove(&dir);
                let known = self.folder_stamps.get(&dir).copied();
                if expected
                    && known.is_some()
                    && util::fine_mtime(self.fs.as_ref(), &self.abs_path(&dir)) == known
                {
                    scope.dirs.remove(&dir);
                }
            }
        }
        if scope.is_empty() || !self.is_open {
            return;
        }
        let changes = self.reconcile(&scope, ChangeSource::External);
        for file in &scope.files {
            if self.files.contains_key(file) {
                self.watch_file(file);
            }
        }
        for dir in &scope.dirs {
            if (dir.is_empty() || self.dirs.contains_key(dir)) && self.is_dir_on_disk(dir) {
                self.watch_dir(dir);
            }
        }
        self.finish(changes, 0);
    }
}

/// Files watched themselves ([`Vault::watch_file`]); folders are always watched.
pub(crate) const MAX_FILE_WATCHES: usize = 64;
/// A watcher batch waits at most this long for writes in flight, then for the writes.
pub(crate) const MAX_ECHO_WAIT_MS: u64 = 2000;

// ---------------------------------------------------------------------------------------------
// The public API
// ---------------------------------------------------------------------------------------------

impl Vault {
    /// Watch the folder for external changes; before open() it takes effect when the vault opens.
    pub fn start_watching(&mut self) {
        self.start_watching_impl();
    }

    pub fn stop_watching(&mut self) {
        self.stop_watching_impl();
    }

    pub fn is_watching(&self) -> bool {
        self.watcher.is_some()
    }

    /// Makes the watcher when watching starts (default: a [`RecordingWatcher`], whose events the
    /// host feeds through [`Self::on_watcher_event`]).
    pub fn set_watcher_factory(&mut self, factory: WatcherFactoryBox) {
        self.watcher_factory = Some(factory);
    }

    /// An event of the watcher: the folder or file at the absolute path `absolute` changed.
    pub fn on_watcher_event(&mut self, absolute: &str, is_dir: bool) {
        let Some(path) = self.vault_path_of_abs(absolute) else {
            return;
        };
        if is_dir {
            self.pending_dirs.insert(path);
        } else {
            self.pending_files.insert(path);
        }
        self.start_batch_timer();
    }

    /// A timer of [`VaultEvent::StartTimer`] fired.
    pub fn on_timer(&mut self, timer: Timer) {
        match timer {
            Timer::Batch => {
                self.batch_active = false;
                self.process_pending_events_impl();
            }
            Timer::WriteWait => {
                self.write_wait_active = false;
                self.process_pending_events_impl();
            }
            Timer::Rescan => {
                self.rescan();
            }
        }
    }

    /// Coalescing delay for watcher events (default 50 ms).
    pub fn set_watch_delay(&mut self, msec: i32) {
        self.batch_interval_ms = msec.max(0);
    }

    /// Periodic rescan() interval; 0 (default) disables it.
    pub fn set_rescan_interval(&mut self, msec: i32) {
        if msec > 0 {
            self.emit(VaultEvent::StartTimer {
                timer: Timer::Rescan,
                ms: msec,
            });
        } else {
            self.emit(VaultEvent::StopTimer {
                timer: Timer::Rescan,
            });
        }
    }

    /// Also watch this file itself, not only its folder (the files open in an editor).
    pub fn watch_file_itself(&mut self, path: &str) {
        self.keep_watching(&paths::normalize(path));
    }

    /// Stop watching a file named by [`Self::watch_file_itself`].
    pub fn unwatch_file(&mut self, path: &str) {
        self.stop_watching_file(&paths::normalize(path));
    }

    /// How many files [`Self::watch_file_itself`] keeps watched.
    pub fn max_watched_files() -> usize {
        MAX_FILE_WATCHES
    }

    /// Absolute paths the watcher watches now (folders, then files; each sorted), empty when not
    /// watching.
    pub fn watched_paths(&self) -> Vec<String> {
        let Some(watcher) = &self.watcher else {
            return Vec::new();
        };
        let mut folders = watcher.directories();
        let mut files = watcher.files();
        crate::types::sort_paths(&mut folders);
        crate::types::sort_paths(&mut files);
        folders.extend(files);
        folders
    }

    /// Diff the whole folder against the cache; reports and returns the changes (External).
    pub fn rescan(&mut self) -> Vec<VaultChange> {
        self.wait_for_writes();
        if !self.is_open {
            return Vec::new();
        }
        self.pending_dirs.clear();
        self.pending_files.clear();
        self.stop_batch_timer();
        self.not_opened.clear();
        let scope = ScanScope {
            trees: [String::new()].into(),
            ..Default::default()
        };
        let changes = self.reconcile(&scope, ChangeSource::External);
        self.finish(changes.clone(), 0);
        if self.scan_status.is_ok()
            && !self.files.contains_key(crate::config::VAULT_CONFIG_PATH)
            && self.load_config(true, true)
        {
            self.emit(VaultEvent::ConfigChanged);
        }
        changes
    }

    /// Handle queued watcher events (and checks scheduled by reads) now.
    pub fn process_pending_events(&mut self) {
        self.wait_for_writes();
        self.process_pending_events_impl();
    }

    /// How many folders the vault has listed.
    pub fn listed_folders(&self) -> i64 {
        self.listed_folder_count.get()
    }

    /// Files that are there and could not be read when the last [`Self::rescan`] or a check since
    /// then found them new or changed. The vault takes such a file for deleted ([`Self::files`]
    /// does not list it) until it opens again.
    pub fn files_not_opened(&self) -> Vec<VaultPath> {
        self.not_opened
            .iter()
            .filter(|path| !self.files.contains_key(*path))
            .filter(|path| self.fs.metadata(&self.abs_path(path)).is_some())
            .cloned()
            .collect()
    }

    /// What the last scan could not see.
    pub fn scan_status(&self) -> &VaultScanStatus {
        &self.scan_status
    }

    /// Live check: the vault is open, its folder exists and lies on the storage it was on at open().
    pub fn is_storage_available(&self) -> bool {
        self.is_open && self.root_problem(true).is_none()
    }

    /// Identity of the storage holding an absolute folder path (default: the file system's).
    /// Set it before open().
    pub fn set_storage_probe(&mut self, probe: Box<dyn Fn(&str) -> String + Send>) {
        self.storage_probe = Some(probe);
    }
}

/// See [`Vault::set_watcher_factory`].
pub type WatcherFactoryBox = crate::vault::WatcherFactory;

#[allow(dead_code)]
fn _source(_: ChangeSource) {}
