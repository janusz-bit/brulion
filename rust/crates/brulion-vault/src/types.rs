//! The vault's part of the shared data model (`types.h`): files, changes and their sources.

use std::cmp::Ordering;

/// POSIX-style path relative to the vault root, no leading slash: "journals/2026-10-14.md".
pub type VaultPath = String;

/// A file or folder as the vault knows it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FileStat {
    pub path: VaultPath,
    pub is_dir: bool,
    pub size: i64,
    /// Modification time, ms since the epoch.
    pub mtime: i64,
}

impl FileStat {
    pub fn new(path: impl Into<String>, is_dir: bool, size: i64, mtime: i64) -> Self {
        Self {
            path: path.into(),
            is_dir,
            size,
            mtime,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ChangeType {
    Created,
    #[default]
    Modified,
    Deleted,
    Renamed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ChangeSource {
    #[default]
    User,
    External,
    Sync,
    Import,
    System,
}

/// A change of a tracked file.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct VaultChange {
    pub kind: ChangeType,
    pub path: VaultPath,
    /// Only for Renamed.
    pub old_path: VaultPath,
    pub source: ChangeSource,
}

impl VaultChange {
    pub fn new(kind: ChangeType, path: impl Into<String>, source: ChangeSource) -> Self {
        Self {
            kind,
            path: path.into(),
            old_path: String::new(),
            source,
        }
    }

    pub fn renamed(
        path: impl Into<String>,
        old_path: impl Into<String>,
        source: ChangeSource,
    ) -> Self {
        Self {
            kind: ChangeType::Renamed,
            path: path.into(),
            old_path: old_path.into(),
            source,
        }
    }
}

/// Lower-case name of a change source: "user", "external", "sync", "import" or "system" (the
/// History reason of snapshots).
pub fn change_source_name(source: ChangeSource) -> &'static str {
    match source {
        ChangeSource::User => "user",
        ChangeSource::External => "external",
        ChangeSource::Sync => "sync",
        ChangeSource::Import => "import",
        ChangeSource::System => "system",
    }
}

/// `QString`'s order (UTF-16 code units), which the C++ sorts paths by: it differs from `str`'s
/// (code points) only between a character above U+FFFF and one in U+E000–U+FFFF.
pub fn qstring_cmp(a: &str, b: &str) -> Ordering {
    brulion_util::strings::utf16_cmp(a, b)
}

/// Sorts stats by path as the C++ does (`QString`'s order).
pub fn sort_by_path(stats: &mut [FileStat]) {
    stats.sort_by(|a, b| qstring_cmp(&a.path, &b.path));
}

/// Sorts paths as the C++ does (`QString`'s order).
pub fn sort_paths(paths: &mut [String]) {
    paths.sort_by(|a, b| qstring_cmp(a, b));
}
