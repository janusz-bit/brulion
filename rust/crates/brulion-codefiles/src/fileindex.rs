//! The files and folders of a project's folder (`codefiles/fileindex.h`), for the file picker, a
//! thread's @-mentions and Brulion's own search. Paths are relative, "/"-separated, never
//! empty, absolute or with "." / ".." parts; folders are derived from the files' paths; entries
//! sorted by path in UTF-16 order (as the C++ sorts); at most `max_entries`.

use std::sync::atomic::{AtomicBool, Ordering};

use brulion_util::strings::utf16_cmp;

use crate::fuzzy::{prepare_query, score_units};
use crate::qchar::{self, units};

pub const DEFAULT_MAX_ENTRIES: usize = 200_000;
pub const MAX_WALK_DEPTH: usize = 32;

/// What a search returns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kinds {
    All,
    Files,
    Folders,
}

/// A hit of a search.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hit {
    pub entry: usize,
    pub score: i32,
    /// The matched characters' byte offsets in the entry's path.
    pub positions: Vec<usize>,
}

#[derive(Debug, Clone)]
struct Entry {
    path: String,
    units: Vec<u16>,
    /// Byte offset of the base name.
    name_start: usize,
    folder: bool,
}

/// The index.
#[derive(Debug, Clone, Default)]
pub struct FileIndex {
    entries: Vec<Entry>,
    /// The entries shallow first (an empty query's order).
    shallow: Vec<usize>,
    files: usize,
    truncated: bool,
}

/// A relative path as an index keeps it ("/"-separated, no "./"), "" for one it refuses (empty,
/// absolute, a drive letter, with ".." or "." parts, a NUL or a line break).
pub fn clean_relative_path(path: &str) -> String {
    let mut p = path.replace('\\', "/");
    while let Some(rest) = p.strip_prefix("./") {
        p = rest.to_owned();
    }
    while p.ends_with('/') {
        p.pop();
    }
    let mut chars = p.chars();
    let drive =
        matches!((chars.next(), chars.next()), (Some(a), Some(':')) if qchar::is_letter_char(a));
    if p.is_empty() || p.starts_with('/') || p.contains(['\0', '\n', '\r']) || drive {
        return String::new();
    }
    if p.split('/')
        .any(|part| part.is_empty() || part == "." || part == "..")
    {
        return String::new();
    }
    p
}

/// A folder's entries as the host lists them (`QDir::entryInfoList` of everything, hidden and
/// system ones too, no "." or "..").
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirEntry {
    pub name: String,
    pub is_dir: bool,
    pub is_symlink: bool,
}

/// The folder tree [`FileIndex::walk`] reads, lent by the host.
pub trait WalkFs {
    /// The entries of the folder `relative` ("" the root); none when it cannot be read.
    fn entries(&self, relative: &str) -> Vec<DirEntry>;
}

impl FileIndex {
    /// The index of these files (relative paths).
    pub fn from_paths<S: AsRef<str>>(files: &[S], max_entries: usize) -> Self {
        let clean = files
            .iter()
            .map(|f| clean_relative_path(f.as_ref()))
            .filter(|c| !c.is_empty())
            .collect();
        Self::build(clean, false, max_entries)
    }

    /// The index of NUL-separated relative paths in UTF-8 (`git ls-files -z`); a last path
    /// without its NUL counts.
    pub fn from_nul_separated(output: &[u8], max_entries: usize) -> Self {
        let files = output
            .split(|&b| b == 0)
            .filter(|p| !p.is_empty())
            .map(|p| clean_relative_path(&brulion_qt::from_utf8(p)))
            .filter(|c| !c.is_empty())
            .collect();
        Self::build(files, false, max_entries)
    }

    /// The index of the folder's tree (no symbolic links followed, at most 32 levels, skipped
    /// folders left out, hidden files listed); it stops early when `cancel` becomes true.
    pub fn walk(fs: &dyn WalkFs, max_entries: usize, cancel: Option<&AtomicBool>) -> Self {
        let mut files: Vec<String> = Vec::new();
        let mut truncated = false;
        let mut queue: Vec<(String, usize)> = vec![(String::new(), 0)];
        let mut head = 0;
        let mut folders = 0;
        while head < queue.len() {
            if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
                break;
            }
            let (relative, depth) = queue[head].clone();
            head += 1;
            let mut children = fs.entries(&relative);
            // QDir::Name | QDir::DirsLast.
            children.sort_by(|a, b| {
                a.is_dir
                    .cmp(&b.is_dir)
                    .then_with(|| utf16_cmp(&a.name, &b.name))
            });
            for child in children {
                let path = if relative.is_empty() {
                    child.name.clone()
                } else {
                    format!("{relative}/{}", child.name)
                };
                if child.is_dir && child.is_symlink {
                    continue;
                }
                if child.is_dir {
                    if skipped_folder(&child.name) || depth + 1 >= MAX_WALK_DEPTH {
                        continue;
                    }
                    if files.len() + folders >= max_entries {
                        truncated = true;
                        continue;
                    }
                    folders += 1;
                    queue.push((path, depth + 1));
                    continue;
                }
                if files.len() + folders >= max_entries {
                    truncated = true;
                    break;
                }
                if !clean_relative_path(&path).is_empty() {
                    files.push(path);
                }
            }
        }
        Self::build(files, truncated, max_entries)
    }

    fn build(mut files: Vec<String>, mut truncated: bool, max_entries: usize) -> Self {
        files.sort_by(|a, b| utf16_cmp(a, b));
        files.dedup();
        let mut folders: std::collections::HashSet<String> = std::collections::HashSet::new();
        let mut kept: Vec<String> = Vec::with_capacity(files.len());
        let mut last_folder: Option<String> = None;
        for f in files {
            let mut new_folders: Vec<String> = Vec::new();
            let last_slash = f.rfind('/');
            let parent = last_slash.map(|s| f[..s].to_owned());
            if last_slash.is_some() && parent != last_folder {
                for (slash, _) in f.match_indices('/') {
                    let folder = &f[..slash];
                    if !folders.contains(folder) {
                        new_folders.push(folder.to_owned());
                    }
                }
            }
            if kept.len() + folders.len() + new_folders.len() + 1 > max_entries {
                truncated = true;
                continue;
            }
            folders.extend(new_folders);
            kept.push(f);
            if last_slash.is_some() {
                last_folder = parent;
            }
        }
        // (A path that is a folder too is the folder.)
        kept.retain(|k| !folders.contains(k));
        let mut all: Vec<(String, bool)> = kept.into_iter().map(|f| (f, false)).collect();
        all.extend(folders.into_iter().map(|d| (d, true)));
        all.sort_by(|a, b| utf16_cmp(&a.0, &b.0));
        let mut index = FileIndex {
            truncated,
            ..FileIndex::default()
        };
        for (path, folder) in all {
            if !folder {
                index.files += 1;
            }
            index.entries.push(Entry {
                units: units(&path),
                name_start: path.rfind('/').map_or(0, |s| s + 1),
                path,
                folder,
            });
        }
        index.shallow = (0..index.entries.len()).collect();
        let depth: Vec<usize> = index
            .entries
            .iter()
            .map(|e| e.path.matches('/').count())
            .collect();
        index.shallow.sort_by_key(|&i| depth[i]);
        index
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn file_count(&self) -> usize {
        self.files
    }

    pub fn folder_count(&self) -> usize {
        self.entries.len() - self.files
    }

    /// Some files or folders were left out (more than `max_entries`).
    pub fn truncated(&self) -> bool {
        self.truncated
    }

    pub fn path(&self, entry: usize) -> &str {
        self.entries.get(entry).map_or("", |e| e.path.as_str())
    }

    /// The part after the last "/".
    pub fn name(&self, entry: usize) -> &str {
        self.entries
            .get(entry)
            .map_or("", |e| &e.path[e.name_start..])
    }

    /// Where [`FileIndex::name`] starts in [`FileIndex::path`] (bytes).
    pub fn name_start(&self, entry: usize) -> usize {
        self.entries.get(entry).map_or(0, |e| e.name_start)
    }

    pub fn is_folder(&self, entry: usize) -> bool {
        self.entries.get(entry).is_some_and(|e| e.folder)
    }

    /// The entry of `path`, a binary search.
    pub fn find(&self, path: &str) -> Option<usize> {
        let at = self
            .entries
            .partition_point(|e| utf16_cmp(&e.path, path) == std::cmp::Ordering::Less);
        (at < self.entries.len() && self.entries[at].path == path).then_some(at)
    }

    pub fn contains(&self, path: &str) -> bool {
        self.find(path).is_some()
    }

    /// Every file's path, in order.
    pub fn files(&self) -> Vec<String> {
        self.entries
            .iter()
            .filter(|e| !e.folder)
            .map(|e| e.path.clone())
            .collect()
    }

    /// The folders' paths, shallow first, at most `max`.
    pub fn folders(&self, max: usize) -> Vec<String> {
        self.shallow
            .iter()
            .filter(|&&i| self.entries[i].folder)
            .take(max)
            .map(|&i| self.entries[i].path.clone())
            .collect()
    }

    /// The entries matching a fuzzy query, best first (ties: the shorter path, then path order),
    /// at most `limit`; an empty query gives the entries shallow first.
    pub fn search(&self, query: &str, limit: usize, kinds: Kinds) -> Vec<Hit> {
        if limit == 0 {
            return Vec::new();
        }
        let wanted =
            |i: usize| kinds == Kinds::All || (kinds == Kinds::Files) != self.entries[i].folder;
        let q = prepare_query(query);
        if q.is_empty() {
            return self
                .shallow
                .iter()
                .copied()
                .filter(|&i| wanted(i))
                .take(limit)
                .map(|entry| Hit {
                    entry,
                    score: 1,
                    positions: Vec::new(),
                })
                .collect();
        }
        let mut scored: Vec<(i32, usize)> = Vec::new();
        for (i, e) in self.entries.iter().enumerate() {
            if !wanted(i) {
                continue;
            }
            let name_start = qchar::unit_at(&e.path, e.name_start);
            let score = score_units(&q, &e.units, name_start, None, None);
            if score > 0 {
                scored.push((score, i));
            }
        }
        // Best first; ties: the shorter path (UTF-16 units), then the entry.
        scored.sort_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| {
                    self.entries[a.1]
                        .units
                        .len()
                        .cmp(&self.entries[b.1].units.len())
                })
                .then_with(|| a.1.cmp(&b.1))
        });
        scored.truncate(limit);
        scored
            .into_iter()
            .map(|(score, entry)| {
                let m = crate::fuzzy::match_path(
                    &q,
                    &self.entries[entry].path,
                    self.entries[entry].name_start,
                );
                Hit {
                    entry,
                    score,
                    positions: m.positions,
                }
            })
            .collect()
    }
}

/// A folder name [`FileIndex::walk`] skips: hidden ones, node_modules and build output.
pub fn skipped_folder(name: &str) -> bool {
    if name.is_empty() || name.starts_with('.') {
        return true;
    }
    const EXACT: [&str; 12] = [
        "node_modules",
        "build",
        "dist",
        "out",
        "target",
        "__pycache__",
        "venv",
        "result",
        "bower_components",
        "Pods",
        "DerivedData",
        "obj",
    ];
    EXACT.contains(&name) || name.starts_with("build-") || name.starts_with("cmake-build-")
}
