//! Rename and move of files and folders, trash and restore (`vaultmove.cpp`).

use brulion_qtjson::{Object, Value};
use brulion_util::paths;

use crate::scan::ScanScope;
use crate::types::{ChangeSource, ChangeType, FileStat, VaultChange, VaultPath, qstring_cmp};
use crate::util;
use crate::vault::{TRASH_FOLDER, TrashInfo, Vault, lower, same_stat, stat_of, tr};

impl Vault {
    pub(crate) fn rename_target_free(&mut self, from: &str, to: &str) -> bool {
        let case_only = lower(from) == lower(to);
        if self.files.contains_key(to) || self.dirs.contains_key(to) {
            return self.fail(tr("%1 already exists", &[to]));
        }
        if !case_only && self.is_taken_case_insensitive(to) {
            let spelled = self.existing_case_of(to, false);
            return self.fail(tr("%1 already exists", &[&spelled]));
        }
        if !self.exists_on_disk(to) {
            return true;
        }
        if case_only
            && let (Some(source), Some(target)) = (self.disk_stat(from), self.disk_stat(to))
            && same_stat(&source, &target)
            && source.mtime == target.mtime
        {
            return true;
        }
        self.fail(tr("%1 already exists", &[to]))
    }

    pub(crate) fn move_on_disk(&mut self, from: &str, to: &str) -> bool {
        let source = self.abs_path(from);
        let target = self.abs_path(to);
        let meta = self.fs.metadata(&source);
        let real_dir = meta.as_ref().is_some_and(|m| m.is_dir() && !m.is_symlink);
        let released = if real_dir {
            self.release_watches(&source)
        } else {
            Vec::new()
        };
        let fs = self.fs.clone();
        let moved = |vault: &mut Vault, ok: bool| {
            if !ok
                && !released.is_empty()
                && let Some(watcher) = vault.watcher.as_mut()
            {
                watcher.add_paths(&released);
            }
            ok
        };
        if lower(from) != lower(to) {
            let ok = fs.rename(&source, &target);
            return moved(self, ok);
        }
        // Case-only rename: through a temporary name, as some file systems ignore "a" → "A".
        let temp = format!(
            "{}/.brulion-tmp-{}",
            util::parent_dir(&target),
            base36(rand::random::<u64>())
        );
        if !fs.rename(&source, &temp) {
            return moved(self, false);
        }
        if fs.rename(&temp, &target) {
            return moved(self, true);
        }
        // The temporary name is ignored (a temp file): without this the entry would seem gone.
        fs.rename(&temp, &source);
        moved(self, false)
    }

    /// Stops watching an absolute folder and everything in it; returns the paths it watched.
    pub(crate) fn release_watches(&mut self, absolute_dir: &str) -> Vec<String> {
        let Some(watcher) = self.watcher.as_mut() else {
            return Vec::new();
        };
        let inside = format!("{absolute_dir}/");
        let mut held = watcher.directories();
        held.extend(watcher.files());
        held.retain(|p| p == absolute_dir || p.starts_with(&inside));
        if !held.is_empty() {
            watcher.remove_paths(&held);
        }
        held
    }

    pub(crate) fn move_file_state(&mut self, from: &str, to: &FileStat) {
        let hash = self.hashes.get(from).cloned().unwrap_or_default();
        let bom = self.bom_paths.contains(from);
        let stale = self.stale_content.contains(from);
        let unsettled_at = self.unsettled.get(from).copied();
        let content = self.contents.take(from);
        self.untrack_file(from);
        self.move_file_watch(from, &to.path);
        if let Some(history) = &self.history {
            history.rename(from, &to.path);
        }
        if !util::is_tracked(&to.path) {
            return;
        }
        self.track_file(to);
        if !hash.is_empty() {
            self.hashes.insert(to.path.clone(), hash);
        }
        if let Some(content) = content {
            self.contents.restore(&to.path, content);
        }
        if bom {
            self.bom_paths.insert(to.path.clone());
        }
        if stale {
            self.stale_content.insert(to.path.clone());
            self.schedule_check(&to.path);
        }
        if let Some(at) = unsettled_at {
            self.unsettled.insert(to.path.clone(), at);
        }
        self.watch_file(&to.path);
    }

    pub(crate) fn relocate(
        &mut self,
        from: &str,
        to: &str,
        is_dir: bool,
        source: ChangeSource,
    ) -> Vec<VaultChange> {
        let mut moved_files: Vec<FileStat> = Vec::new();
        let mut moved_dirs: Vec<FileStat> = Vec::new();
        if is_dir {
            moved_files.extend(
                self.files
                    .values()
                    .filter(|s| util::is_strictly_within(&s.path, from))
                    .cloned(),
            );
            moved_dirs.extend(
                self.dirs
                    .values()
                    .filter(|s| util::is_within(&s.path, from))
                    .cloned(),
            );
        } else if let Some(st) = self.files.get(from) {
            moved_files.push(st.clone());
        }
        crate::types::sort_by_path(&mut moved_files);
        crate::types::sort_by_path(&mut moved_dirs);
        for st in &moved_files {
            self.unwatch(&st.path);
        }
        for st in &moved_dirs {
            self.unwatch(&st.path);
        }
        self.rebase_disk_names(from, to);
        for st in &moved_dirs {
            self.untrack_dir(&st.path);
        }
        for st in &moved_dirs {
            let mut st = st.clone();
            st.path = util::rebase(&st.path, from, to);
            if !util::is_tracked(&st.path) {
                continue;
            }
            self.track_dir(&st);
            self.watch_dir(&st.path);
        }
        let mut out = Vec::new();
        for old in &moved_files {
            let mut moved = old.clone();
            moved.path = util::rebase(&old.path, from, to);
            self.move_file_state(&old.path, &moved);
            if self.files.contains_key(&moved.path) {
                out.push(VaultChange::renamed(moved.path, old.path.clone(), source));
            } else {
                out.push(VaultChange::new(
                    ChangeType::Deleted,
                    old.path.clone(),
                    source,
                ));
            }
        }
        if util::is_tracked(to) {
            let mut scope = ScanScope::default();
            if is_dir {
                scope.trees.insert(to.to_string());
            } else if !self.files.contains_key(to) {
                scope.files.insert(to.to_string());
            }
            out.extend(self.reconcile(&scope, source));
        }
        out
    }

    pub(crate) fn trash_target(&self, path: &str, is_dir: bool) -> VaultPath {
        let stamp = format!(" ({})", util::trash_stamp(self.now_local()));
        let base = self.avoid_file_ancestors(&paths::join(TRASH_FOLDER, path), 1, &|n| {
            if n == 1 {
                stamp.clone()
            } else {
                format!("{stamp} {n}")
            }
        });
        if !self.exists_on_disk(&base) {
            return base;
        }
        util::unique_name(
            &util::insert_before_extension(&base, &stamp, is_dir),
            |candidate| self.exists_on_disk(candidate),
            is_dir,
        )
    }

    pub(crate) fn avoid_file_ancestors(
        &self,
        path: &str,
        keep: usize,
        suffix: &dyn Fn(i32) -> String,
    ) -> VaultPath {
        let mut segments: Vec<String> = path.split('/').map(str::to_string).collect();
        let mut i = keep;
        while i + 1 < segments.len() {
            let name = segments[i].clone();
            let prefix = |segments: &[String]| segments[..=i].join("/");
            let mut meta = self.fs.metadata(&self.abs_path(&prefix(&segments)));
            let mut n = 1;
            while meta
                .as_ref()
                .is_some_and(|m| (m.exists() || m.is_symlink) && !m.is_dir())
            {
                segments[i] = format!("{name}{}", suffix(n));
                meta = self.fs.metadata(&self.abs_path(&prefix(&segments)));
                n += 1;
            }
            if !meta.as_ref().is_some_and(|m| m.exists()) {
                break;
            }
            i += 1;
        }
        segments.join("/")
    }

    /// `base`, or the first of "Name 2.ext", "Name 3.ext", … that is taken in no letter case, by
    /// no file, folder or link.
    pub fn free_path(&self, base: &str, is_dir: bool) -> VaultPath {
        util::unique_name(
            &paths::normalize(base),
            |candidate| self.is_taken_case_insensitive(candidate) || self.exists_on_disk(candidate),
            is_dir,
        )
    }

    /// Trash operations never move or delete files through a symlinked folder inside the trash.
    pub(crate) fn through_trash_link(&self, path: &str) -> bool {
        util::ancestors(path).iter().any(|dir| {
            util::is_within(dir, TRASH_FOLDER)
                && self
                    .fs
                    .metadata(&self.abs_path(dir))
                    .is_some_and(|m| m.is_symlink)
        })
    }

    pub(crate) fn trash_key(trash_path: &str) -> String {
        format!("trash/{trash_path}")
    }

    pub(crate) fn drop_trash_meta(&mut self, trash_path: &str) {
        let key = Self::trash_key(trash_path);
        self.store.remove(&key);
        self.store.remove_prefix(&format!("{key}/"));
    }

    pub(crate) fn prune_empty_trash_folders(&mut self, dir: &str) {
        let mut dir = dir.to_string();
        while util::is_strictly_within(&dir, TRASH_FOLDER) {
            if !self.fs.remove_dir(&self.abs_path(&dir)) {
                return;
            }
            self.forget_disk_names(&dir);
            self.store.remove(&Self::trash_key(&dir));
            dir = paths::dirname(&dir).to_string();
        }
    }

    // --- the public API ----------------------------------------------------------------------

    /// Renames or moves a file or folder. Fails when `to` exists (also in another letter case;
    /// case-only renames are allowed), when moving a folder into itself, or through a symlinked
    /// folder in the trash. Reports one Renamed change per file.
    pub fn rename(&mut self, from: &str, to: &str, source: ChangeSource) -> bool {
        self.wait_for_writes();
        if !self.require_open() {
            return false;
        }
        let a = paths::normalize(from);
        let b = paths::normalize(to);
        if a.is_empty() || b.is_empty() {
            return self.fail("Cannot rename the vault folder itself".to_string());
        }
        if a == b {
            return true;
        }
        if util::is_strictly_within(&b, &a) {
            return self.fail(tr("Cannot move %1 into itself", &[&a]));
        }
        self.resolve_spelling(&a);
        if !self.exists_on_disk(&a) {
            if self.known_stat(&a).is_some() {
                self.schedule_check(&a);
            }
            return self.fail(tr("%1 does not exist", &[&a]));
        }
        if self.through_trash_link(&a) || self.through_trash_link(&b) {
            return self.fail(tr("Cannot move %1 to %2", &[&a, &b]));
        }
        if !self.rename_target_free(&a, &b) {
            return false;
        }
        let is_dir = self.is_dir_on_disk(&a);
        let mut changes = self.take_in_kind_change(&a, is_dir);
        let mut ok = self.ensure_dirs(paths::dirname(&b), &mut changes);
        if ok && !self.move_on_disk(&a, &b) {
            ok = self.fail(tr("Cannot move %1 to %2", &[&a, &b]));
        }
        if ok && util::is_strictly_within(&a, TRASH_FOLDER) {
            self.drop_trash_meta(&a);
        }
        if ok {
            changes.extend(self.relocate(&a, &b, is_dir, source));
        }
        self.finish(changes, 0);
        ok
    }

    /// Moves a file or folder to the trash (Deleted per file). Inside ".trash/" deletes
    /// permanently. A path that does not exist is not an error.
    pub fn remove(&mut self, path: &str, source: ChangeSource) -> bool {
        self.wait_for_writes();
        if !self.require_open() {
            return false;
        }
        let p = paths::normalize(path);
        if p.is_empty() {
            return self.fail("Cannot delete the vault folder itself".to_string());
        }
        if util::is_within(&p, TRASH_FOLDER) {
            return self.remove_permanently(&p, source);
        }
        self.resolve_spelling(&p);
        if !self.exists_on_disk(&p) {
            let changes = self.forget_tree(&p, source);
            self.finish(changes, 0);
            return true;
        }
        let is_dir = self.is_dir_on_disk(&p);
        let target = self.trash_target(&p, is_dir);
        if self.through_trash_link(&target) {
            return self.fail(tr(
                "Cannot move %1 to the trash: %2 leads through a link",
                &[&p, paths::dirname(&target)],
            ));
        }
        let mut changes = self.take_in_kind_change(&p, is_dir);
        let mut ok = self.ensure_dirs(paths::dirname(&target), &mut changes);
        if ok && !self.move_on_disk(&p, &target) {
            ok = self.fail(tr("Cannot move %1 to the trash", &[&p]));
        }
        if ok {
            let mut meta = Object::new();
            meta.insert("original", Value::from(p.as_str()));
            meta.insert("deletedAt", Value::from(self.now_ms()));
            self.store
                .set(&Self::trash_key(&target), Value::Object(meta));
            changes.extend(self.forget_tree(&p, source));
        }
        self.finish(changes, 0);
        ok
    }

    /// Deletes a file or folder without the trash.
    pub fn remove_permanently(&mut self, path: &str, source: ChangeSource) -> bool {
        self.wait_for_writes();
        if !self.require_open() {
            return false;
        }
        let p = paths::normalize(path);
        if p.is_empty() {
            return self.fail("Cannot delete the vault folder itself".to_string());
        }
        self.resolve_spelling(&p);
        if self.through_trash_link(&p) {
            return self.fail(tr(
                "Cannot delete %1: it lies behind a link in the trash",
                &[&p],
            ));
        }
        if self.behind_unfollowed_link(&p) {
            return self.fail(tr("Cannot delete %1", &[&p]));
        }
        let abs = self.abs_path(&p);
        let meta = self.fs.metadata(&abs);
        let mut ok = true;
        if let Some(meta) = &meta {
            if meta.is_dir() && !meta.is_symlink {
                ok = self.fs.remove_dir_all(&abs);
            } else {
                ok = self.fs.remove_file(&abs);
            }
        }
        if util::is_within(&p, TRASH_FOLDER) {
            self.drop_trash_meta(&p);
            if ok {
                self.prune_empty_trash_folders(paths::dirname(&p));
            }
        }
        let changes = if ok {
            self.forget_tree(&p, source)
        } else {
            let scope = ScanScope {
                trees: [p.clone()].into(),
                ..Default::default()
            };
            self.reconcile(&scope, source)
        };
        self.finish(changes, 0);
        ok || self.fail(tr("Cannot delete %1", &[&p]))
    }

    /// Files inside ".trash/" (paths start with ".trash/"), sorted.
    pub fn trash(&self) -> Vec<FileStat> {
        let mut out = Vec::new();
        let base = self.abs_path(TRASH_FOLDER);
        if !self.is_open || self.fs.metadata(&base).is_some_and(|m| m.is_symlink) {
            return out;
        }
        // No links: those to files are not followed, folder links are not entered.
        let mut todo = vec![(base.clone(), String::new())];
        while let Some((dir, rel)) = todo.pop() {
            let Ok(names) = self.fs.read_dir(&dir) else {
                continue;
            };
            for name in names {
                let abs = format!("{dir}/{name}");
                let child_rel = if rel.is_empty() {
                    name.clone()
                } else {
                    format!("{rel}/{name}")
                };
                let Some(meta) = self.fs.metadata(&abs) else {
                    continue;
                };
                if meta.is_symlink {
                    continue;
                }
                if meta.is_dir() {
                    todo.push((abs, child_rel));
                } else if meta.is_file() {
                    out.push(stat_of(&meta, &paths::join(TRASH_FOLDER, &child_rel)));
                }
            }
        }
        crate::types::sort_by_path(&mut out);
        out
    }

    /// Original location of a trashed file or folder.
    pub fn trash_info(&self, trash_path: &str) -> TrashInfo {
        let mut info = TrashInfo::default();
        let t = paths::normalize(trash_path);
        if !util::is_strictly_within(&t, TRASH_FOLDER) {
            return info;
        }
        let mut chain = util::ancestors(&t);
        chain.push(t.clone());
        for item in chain.iter().rev() {
            if !util::is_strictly_within(item, TRASH_FOLDER) {
                break;
            }
            let meta = self.store.get(&Self::trash_key(item));
            let empty = Object::new();
            let meta = meta.as_object().unwrap_or(&empty);
            let original = paths::normalize(meta.value("original").as_str().unwrap_or(""));
            if original.is_empty() || util::is_within(&original, TRASH_FOLDER) {
                continue;
            }
            info.original = util::rebase(&t, item, &original);
            let deleted = meta.value("deletedAt");
            if deleted.is_double() {
                info.deleted_at_ms = Some(deleted.to_integer());
            }
            return info;
        }
        let segments: Vec<String> = t[TRASH_FOLDER.len() + 1..]
            .split('/')
            .map(util::strip_trash_stamp)
            .collect();
        info.original = paths::normalize(&segments.join("/"));
        info
    }

    /// Moves a trashed file or folder back; returns the path it was restored to, or "".
    pub fn restore(&mut self, trash_path: &str, source: ChangeSource) -> VaultPath {
        self.wait_for_writes();
        if !self.require_open() {
            return String::new();
        }
        let t = paths::normalize(trash_path);
        if !util::is_strictly_within(&t, TRASH_FOLDER) {
            self.fail(tr("%1 is not in the trash", &[&t]));
            return String::new();
        }
        self.resolve_spelling(&t);
        if self.through_trash_link(&t) {
            self.fail(tr(
                "Cannot restore %1: it lies behind a link in the trash",
                &[&t],
            ));
            return String::new();
        }
        if !self.exists_on_disk(&t) {
            self.fail(tr("%1 does not exist", &[&t]));
            return String::new();
        }
        let original = self.trash_info(&t).original;
        if original.is_empty() {
            self.fail(tr("Cannot tell where %1 came from", &[&t]));
            return String::new();
        }
        let is_dir = self.is_dir_on_disk(&t);
        let avoided = self.avoid_file_ancestors(&original, 0, &|n| format!(" {}", n + 1));
        let target = self.free_path(&avoided, is_dir);
        let mut changes = Vec::new();
        let mut ok = self.ensure_dirs(paths::dirname(&target), &mut changes);
        if ok && !self.move_on_disk(&t, &target) {
            ok = self.fail(tr("Cannot restore %1 to %2", &[&t, &target]));
        }
        if ok {
            self.drop_trash_meta(&t);
            self.prune_empty_trash_folders(paths::dirname(&t));
            changes.extend(self.relocate(&t, &target, is_dir, source));
        }
        self.finish(changes, 0);
        if ok { target } else { String::new() }
    }

    /// Permanently deletes everything in the trash.
    pub fn empty_trash(&mut self) -> bool {
        self.wait_for_writes();
        self.remove_permanently(TRASH_FOLDER, ChangeSource::User)
    }
}

/// `QString::number(v, 36)`.
fn base36(mut v: u64) -> String {
    if v == 0 {
        return "0".to_string();
    }
    let mut out = Vec::new();
    while v > 0 {
        out.push(b"0123456789abcdefghijklmnopqrstuvwxyz"[(v % 36) as usize]);
        v /= 36;
    }
    out.reverse();
    String::from_utf8(out).unwrap_or_default()
}

#[allow(dead_code)]
fn _cmp(a: &str, b: &str) -> std::cmp::Ordering {
    qstring_cmp(a, b)
}
