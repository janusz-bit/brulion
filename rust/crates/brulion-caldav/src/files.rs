//! The files of the calendars' state folder, lent by the host (docs/RUST.md R7: the core does no
//! I/O of its own): the store (`store.h`) and the inbox of events brulion-cli leaves
//! (`eventchange.h`) read and write through [`CalendarFiles`]. [`MemFiles`] keeps them in memory
//! for the tests; [`StdFiles`] (feature `std-fs`) is the `std::fs` one.

use std::cell::RefCell;
use std::collections::BTreeMap;

/// What the store needs of a folder. Paths are "/"-separated and absolute or relative to the
/// host's current folder, as the store builds them (`<folder>/<name>`).
pub trait CalendarFiles {
    /// The whole file; `None` when it cannot be read.
    fn read(&self, path: &str) -> Option<Vec<u8>>;
    /// Its size in bytes; `None` when it cannot be read.
    fn size(&self, path: &str) -> Option<u64>;
    fn exists(&self, path: &str) -> bool;
    /// The folder (and its parents) made, owner-only; false when it could not be.
    fn make_private_folder(&self, folder: &str) -> bool;
    /// The file replaced atomically (all of it or nothing), owner-only; false on failure.
    fn write_private(&self, path: &str, data: &[u8]) -> bool;
    /// The file removed (a missing one is no failure).
    fn remove(&self, path: &str);
    /// The names of the files of `folder` ending in ".json" (hidden ones too), by name; none for a
    /// missing folder.
    fn list_json(&self, folder: &str) -> Vec<String>;
}

/// Files in memory. `fail_writes` makes every write fail (a full disk).
#[derive(Debug, Default)]
pub struct MemFiles {
    files: RefCell<BTreeMap<String, Vec<u8>>>,
    folders: RefCell<Vec<String>>,
    fail_writes: RefCell<bool>,
}

impl MemFiles {
    pub fn new() -> MemFiles {
        MemFiles::default()
    }

    pub fn set_fail_writes(&self, fail: bool) {
        *self.fail_writes.borrow_mut() = fail;
    }

    /// The paths of every file, sorted.
    pub fn paths(&self) -> Vec<String> {
        self.files.borrow().keys().cloned().collect()
    }

    /// Puts a file there as it is (no folder needed).
    pub fn put(&self, path: &str, data: &[u8]) {
        self.files
            .borrow_mut()
            .insert(path.to_owned(), data.to_vec());
    }

    /// A file where one of `path`'s parent folders should be (`or_itself`: or where `path` is).
    fn blocked_by_a_file(&self, path: &str, or_itself: bool) -> bool {
        self.files
            .borrow()
            .keys()
            .any(|file| path.starts_with(&format!("{file}/")) || (or_itself && path == file))
    }

    /// Whether `folder` was made.
    pub fn has_folder(&self, folder: &str) -> bool {
        self.folders.borrow().iter().any(|f| f == folder)
    }
}

impl CalendarFiles for MemFiles {
    fn read(&self, path: &str) -> Option<Vec<u8>> {
        self.files.borrow().get(path).cloned()
    }

    fn size(&self, path: &str) -> Option<u64> {
        self.files.borrow().get(path).map(|d| d.len() as u64)
    }

    fn exists(&self, path: &str) -> bool {
        self.files.borrow().contains_key(path)
    }

    fn make_private_folder(&self, folder: &str) -> bool {
        if *self.fail_writes.borrow() || self.blocked_by_a_file(folder, true) {
            return false;
        }
        let mut folders = self.folders.borrow_mut();
        if !folders.iter().any(|f| f == folder) {
            folders.push(folder.to_owned());
        }
        true
    }

    fn write_private(&self, path: &str, data: &[u8]) -> bool {
        if *self.fail_writes.borrow() || self.blocked_by_a_file(path, false) {
            return false;
        }
        self.files
            .borrow_mut()
            .insert(path.to_owned(), data.to_vec());
        true
    }

    fn remove(&self, path: &str) {
        self.files.borrow_mut().remove(path);
    }

    fn list_json(&self, folder: &str) -> Vec<String> {
        let prefix = format!("{folder}/");
        self.files
            .borrow()
            .keys()
            .filter_map(|p| p.strip_prefix(&prefix))
            .filter(|name| !name.contains('/') && name.ends_with(".json"))
            .map(str::to_owned)
            .collect()
    }
}

/// The files on disk (`std::fs`; permissions 0700 / 0600 on Unix, writes through a temporary file
/// renamed into place).
#[cfg(feature = "std-fs")]
#[derive(Debug, Default)]
pub struct StdFiles;

#[cfg(feature = "std-fs")]
impl CalendarFiles for StdFiles {
    fn read(&self, path: &str) -> Option<Vec<u8>> {
        std::fs::read(path).ok()
    }

    fn size(&self, path: &str) -> Option<u64> {
        std::fs::metadata(path).ok().map(|m| m.len())
    }

    fn exists(&self, path: &str) -> bool {
        std::path::Path::new(path).exists()
    }

    fn make_private_folder(&self, folder: &str) -> bool {
        if std::fs::create_dir_all(folder).is_err() {
            return false;
        }
        set_mode(folder, 0o700);
        true
    }

    fn write_private(&self, path: &str, data: &[u8]) -> bool {
        let temporary = format!("{path}.tmp-{}", std::process::id());
        if std::fs::write(&temporary, data).is_err() {
            return false;
        }
        set_mode(&temporary, 0o600);
        if std::fs::rename(&temporary, path).is_err() {
            let _ = std::fs::remove_file(&temporary);
            return false;
        }
        true
    }

    fn remove(&self, path: &str) {
        let _ = std::fs::remove_file(path);
    }

    fn list_json(&self, folder: &str) -> Vec<String> {
        let Ok(entries) = std::fs::read_dir(folder) else {
            return Vec::new();
        };
        let mut names: Vec<String> = entries
            .filter_map(Result::ok)
            .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|n| n.ends_with(".json"))
            .collect();
        names.sort();
        names
    }
}

#[cfg(all(feature = "std-fs", unix))]
fn set_mode(path: &str, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode));
}

#[cfg(all(feature = "std-fs", not(unix)))]
fn set_mode(_path: &str, _mode: u32) {}
