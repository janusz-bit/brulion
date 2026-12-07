//! In-memory test doubles for `brulion-app-projects` ([`FakeProjectsFs`], [`FakeLauncher`],
//! [`FakeThreadsHost`]). Processes and HTTP use [`brulion_host::testing`].

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Mutex;
use std::sync::atomic::{AtomicI64, Ordering};

use brulion_dates::{Now, TimeZone};
use brulion_qt::{clean_path, dir_file_path, eq_ignoring_case};
use jiff::civil::DateTime;

use crate::host::{
    Launcher, ProjectsFs, ThreadFileStat, ThreadsHost, is_absolute_path, parent_dir,
};

#[derive(Default)]
struct Disk {
    files: BTreeMap<String, Vec<u8>>,
    dirs: BTreeSet<String>,
    symlinks: BTreeMap<String, String>,
    executables: BTreeSet<String>,
    mtimes: HashMap<String, i64>,
    home: String,
    cwd: String,
    path_dirs: Vec<String>,
    windows: bool,
    env: HashMap<String, String>,
}

/// In-memory [`ProjectsFs`] supporting files, directories, symlinks, canonical paths, mtimes,
/// executable lookup, and optional Windows semantics.
pub struct FakeProjectsFs {
    disk: Mutex<Disk>,
    tick: AtomicI64,
}

impl std::fmt::Debug for FakeProjectsFs {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FakeProjectsFs").finish()
    }
}

impl Default for FakeProjectsFs {
    fn default() -> Self {
        Self::new()
    }
}

impl FakeProjectsFs {
    pub fn new() -> Self {
        let mut disk = Disk {
            home: "/home/ala".to_owned(),
            cwd: "/home/ala".to_owned(),
            ..Disk::default()
        };
        disk.dirs.insert("/".to_owned());
        disk.dirs.insert("/home".to_owned());
        disk.dirs.insert("/home/ala".to_owned());
        Self {
            disk: Mutex::new(disk),
            tick: AtomicI64::new(1_700_000_000_000),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Disk> {
        self.disk.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn next_mtime(&self) -> i64 {
        self.tick.fetch_add(1000, Ordering::SeqCst) + 1000
    }

    fn normalize(disk: &Disk, path: &str) -> String {
        let unified = if disk.windows {
            path.replace('\\', "/")
        } else {
            path.to_owned()
        };
        if is_absolute_path(&unified) {
            clean_path(&unified)
        } else {
            clean_path(&dir_file_path(&disk.cwd, &unified))
        }
    }

    fn resolve(disk: &Disk, path: &str) -> Option<String> {
        let mut current = Self::normalize(disk, path);
        for _ in 0..16 {
            if let Some(target) = disk.symlinks.get(&current) {
                let next = if is_absolute_path(target) {
                    clean_path(target)
                } else {
                    clean_path(&dir_file_path(&parent_dir(&current), target))
                };
                current = next;
                continue;
            }
            // Check parent prefixes for directory symlinks.
            let mut replaced = None;
            let mut prefix = current.as_str();
            while let Some(slash) = prefix.rfind('/') {
                if slash == 0 {
                    break;
                }
                prefix = &prefix[..slash];
                if let Some(target) = disk.symlinks.get(prefix) {
                    let rest = &current[prefix.len() + 1..];
                    let base = if is_absolute_path(target) {
                        clean_path(target)
                    } else {
                        clean_path(&dir_file_path(&parent_dir(prefix), target))
                    };
                    replaced = Some(clean_path(&dir_file_path(&base, rest)));
                    break;
                }
            }
            if let Some(next) = replaced {
                current = next;
            } else {
                return Some(current);
            }
        }
        None
    }

    fn ensure_parents(disk: &mut Disk, path: &str, mtime: i64) {
        let mut at = path;
        while let Some(slash) = at.rfind('/') {
            at = &at[..slash];
            if at.is_empty() {
                disk.dirs.insert("/".to_owned());
                break;
            }
            disk.dirs.insert(at.to_owned());
            disk.mtimes.insert(at.to_owned(), mtime);
        }
    }

    pub fn set_home(&self, home: &str) {
        let mut disk = self.lock();
        let clean = clean_path(home);
        disk.home = clean.clone();
        disk.dirs.insert(clean.clone());
        let mtime = self.next_mtime();
        Self::ensure_parents(&mut disk, &clean, mtime);
    }

    pub fn set_cwd(&self, cwd: &str) {
        let mut disk = self.lock();
        let clean = clean_path(cwd);
        disk.cwd = clean.clone();
        disk.dirs.insert(clean);
    }

    pub fn set_windows(&self, on: bool) {
        self.lock().windows = on;
    }

    pub fn set_env(&self, key: &str, value: &str) {
        self.lock().env.insert(key.to_owned(), value.to_owned());
    }

    pub fn set_path_dirs(&self, dirs: Vec<String>) {
        self.lock().path_dirs = dirs;
    }

    pub fn write(&self, path: &str, bytes: &[u8]) {
        let mut disk = self.lock();
        let abs = Self::normalize(&disk, path);
        let mtime = self.next_mtime();
        Self::ensure_parents(&mut disk, &abs, mtime);
        disk.files.insert(abs.clone(), bytes.to_vec());
        disk.mtimes.insert(abs, mtime);
    }

    pub fn read(&self, path: &str) -> Option<Vec<u8>> {
        let disk = self.lock();
        let resolved = Self::resolve(&disk, path)?;
        disk.files.get(&resolved).cloned()
    }

    pub fn remove_file(&self, path: &str) -> bool {
        let mut disk = self.lock();
        let abs = Self::normalize(&disk, path);
        let removed = disk.files.remove(&abs).is_some() || disk.symlinks.remove(&abs).is_some();
        disk.mtimes.remove(&abs);
        disk.executables.remove(&abs);
        removed
    }

    pub fn mkdir(&self, path: &str) {
        let mut disk = self.lock();
        let abs = Self::normalize(&disk, path);
        let mtime = self.next_mtime();
        Self::ensure_parents(&mut disk, &abs, mtime);
        disk.dirs.insert(abs.clone());
        disk.mtimes.insert(abs, mtime);
    }

    pub fn add_symlink(&self, link: &str, target: &str) {
        let mut disk = self.lock();
        let abs = Self::normalize(&disk, link);
        let mtime = self.next_mtime();
        Self::ensure_parents(&mut disk, &abs, mtime);
        disk.symlinks.insert(abs, target.to_owned());
    }

    pub fn add_executable(&self, path: &str) {
        let mut disk = self.lock();
        let abs = Self::normalize(&disk, path);
        let mtime = self.next_mtime();
        Self::ensure_parents(&mut disk, &abs, mtime);
        disk.files.entry(abs.clone()).or_default();
        disk.mtimes.insert(abs.clone(), mtime);
        disk.executables.insert(abs);
    }

    fn has_executable(disk: &Disk, candidate: &str) -> Option<String> {
        if disk.windows {
            disk.executables
                .iter()
                .find(|e| eq_ignoring_case(e, candidate))
                .cloned()
        } else {
            disk.executables
                .contains(candidate)
                .then(|| candidate.to_owned())
        }
    }
}

impl ProjectsFs for FakeProjectsFs {
    fn is_dir(&self, path: &str) -> bool {
        let disk = self.lock();
        let Some(resolved) = Self::resolve(&disk, path) else {
            return false;
        };
        if disk.windows {
            disk.dirs.iter().any(|d| eq_ignoring_case(d, &resolved))
        } else {
            disk.dirs.contains(&resolved)
        }
    }

    fn is_file(&self, path: &str) -> bool {
        let disk = self.lock();
        let Some(resolved) = Self::resolve(&disk, path) else {
            return false;
        };
        if disk.windows {
            disk.files.keys().any(|f| eq_ignoring_case(f, &resolved))
        } else {
            disk.files.contains_key(&resolved)
        }
    }

    fn exists(&self, path: &str) -> bool {
        self.is_file(path) || self.is_dir(path)
    }

    fn is_symlink(&self, path: &str) -> bool {
        let disk = self.lock();
        let abs = Self::normalize(&disk, path);
        disk.symlinks.contains_key(&abs)
    }

    fn is_dir_empty(&self, path: &str) -> bool {
        let disk = self.lock();
        let Some(resolved) = Self::resolve(&disk, path) else {
            return false;
        };
        if !disk.dirs.contains(&resolved) {
            return false;
        }
        let prefix = if resolved == "/" {
            "/".to_owned()
        } else {
            format!("{resolved}/")
        };
        let has_file = disk.files.keys().any(|p| p.starts_with(&prefix));
        let has_dir = disk
            .dirs
            .iter()
            .any(|d| d != &resolved && d.starts_with(&prefix));
        let has_link = disk.symlinks.keys().any(|l| l.starts_with(&prefix));
        !has_file && !has_dir && !has_link
    }

    fn file_size(&self, path: &str) -> Option<u64> {
        let disk = self.lock();
        let resolved = Self::resolve(&disk, path)?;
        disk.files.get(&resolved).map(|b| b.len() as u64)
    }

    fn modified_ms(&self, path: &str) -> Option<i64> {
        let disk = self.lock();
        let resolved = Self::resolve(&disk, path)?;
        if disk.files.contains_key(&resolved) || disk.dirs.contains(&resolved) {
            Some(disk.mtimes.get(&resolved).copied().unwrap_or(0))
        } else {
            None
        }
    }

    fn read_bytes(&self, path: &str, max_bytes: usize) -> Option<Vec<u8>> {
        let disk = self.lock();
        let resolved = Self::resolve(&disk, path)?;
        let bytes = disk.files.get(&resolved)?;
        Some(bytes[..bytes.len().min(max_bytes)].to_vec())
    }

    fn canonical_path(&self, path: &str) -> Option<String> {
        let disk = self.lock();
        let resolved = Self::resolve(&disk, path)?;
        if disk.files.contains_key(&resolved) || disk.dirs.contains(&resolved) {
            Some(resolved)
        } else {
            None
        }
    }

    fn absolute_path(&self, path: &str) -> String {
        let disk = self.lock();
        Self::normalize(&disk, path)
    }

    fn home_dir(&self) -> String {
        self.lock().home.clone()
    }

    fn mkpath(&self, path: &str) -> bool {
        if path.is_empty() {
            return false;
        }
        let mut disk = self.lock();
        let abs = Self::normalize(&disk, path);
        if disk.files.contains_key(&abs) {
            return false;
        }
        let mtime = self.next_mtime();
        Self::ensure_parents(&mut disk, &abs, mtime);
        disk.dirs.insert(abs.clone());
        disk.mtimes.insert(abs, mtime);
        true
    }

    fn remove_dir_all(&self, path: &str) -> bool {
        let mut disk = self.lock();
        let abs = Self::normalize(&disk, path);
        if disk.symlinks.remove(&abs).is_some() {
            return true;
        }
        let prefix = format!("{abs}/");
        disk.files.retain(|p, _| !p.starts_with(&prefix));
        disk.dirs.retain(|d| d != &abs && !d.starts_with(&prefix));
        disk.symlinks.retain(|l, _| !l.starts_with(&prefix));
        disk.mtimes
            .retain(|p, _| p != &abs && !p.starts_with(&prefix));
        true
    }

    fn remove_dir_contents(&self, path: &str) -> bool {
        let mut disk = self.lock();
        let Some(resolved) = Self::resolve(&disk, path) else {
            return false;
        };
        if !disk.dirs.contains(&resolved) {
            return false;
        }
        let prefix = format!("{resolved}/");
        disk.files.retain(|p, _| !p.starts_with(&prefix));
        disk.dirs.retain(|d| !d.starts_with(&prefix));
        disk.symlinks.retain(|l, _| !l.starts_with(&prefix));
        disk.mtimes.retain(|p, _| !p.starts_with(&prefix));
        true
    }

    fn find_executable(&self, program: &str, search_paths: &[String]) -> Option<String> {
        let disk = self.lock();
        if program.contains('/') || program.contains('\\') {
            let abs = Self::normalize(&disk, program);
            return Self::has_executable(&disk, &abs);
        }
        let dirs: &[String] = if search_paths.is_empty() {
            &disk.path_dirs
        } else {
            search_paths
        };
        for dir in dirs {
            let base = Self::normalize(&disk, &dir_file_path(dir, program));
            if let Some(found) = Self::has_executable(&disk, &base) {
                return Some(found);
            }
            if disk.windows {
                for ext in [".exe", ".cmd", ".bat"] {
                    if let Some(found) = Self::has_executable(&disk, &format!("{base}{ext}")) {
                        return Some(found);
                    }
                }
            }
        }
        None
    }

    fn is_windows(&self) -> bool {
        self.lock().windows
    }

    fn env_var(&self, name: &str) -> Option<String> {
        self.lock().env.get(name).cloned()
    }
}

/// One detached process launch recorded by [`FakeLauncher`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchedProcess {
    pub program: String,
    pub args: Vec<String>,
    pub native_args: Option<String>,
    pub work_dir: String,
}

/// In-memory [`Launcher`] that records every editor and folder launch.
#[derive(Debug, Default)]
pub struct FakeLauncher {
    launched: RefCell<Vec<LaunchedProcess>>,
    opened_folders: RefCell<Vec<String>>,
    fail_launch: Cell<bool>,
    fail_open_folder: Cell<bool>,
}

impl FakeLauncher {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_fail_launch(&self, fail: bool) {
        self.fail_launch.set(fail);
    }

    pub fn set_fail_open_folder(&self, fail: bool) {
        self.fail_open_folder.set(fail);
    }

    pub fn take_launched(&self) -> Vec<LaunchedProcess> {
        std::mem::take(&mut *self.launched.borrow_mut())
    }

    pub fn take_opened_folders(&self) -> Vec<String> {
        std::mem::take(&mut *self.opened_folders.borrow_mut())
    }
}

impl Launcher for FakeLauncher {
    fn start_detached(&self, program: &str, args: &[String], work_dir: &str) -> bool {
        if self.fail_launch.get() {
            return false;
        }
        self.launched.borrow_mut().push(LaunchedProcess {
            program: program.to_owned(),
            args: args.to_vec(),
            native_args: None,
            work_dir: work_dir.to_owned(),
        });
        true
    }

    fn start_detached_native(&self, program: &str, native_args: &str, work_dir: &str) -> bool {
        if self.fail_launch.get() {
            return false;
        }
        self.launched.borrow_mut().push(LaunchedProcess {
            program: program.to_owned(),
            args: Vec::new(),
            native_args: Some(native_args.to_owned()),
            work_dir: work_dir.to_owned(),
        });
        true
    }

    fn open_folder(&self, dir: &str) -> bool {
        if self.fail_open_folder.get() {
            return false;
        }
        self.opened_folders.borrow_mut().push(dir.to_owned());
        true
    }
}

/// In-memory [`ThreadsHost`] for testing [`crate::CodeThreads`].
#[derive(Debug)]
pub struct FakeThreadsHost {
    ready: Cell<bool>,
    now: RefCell<Now>,
    pages: RefCell<BTreeMap<String, (String, i64)>>,
    held_back: RefCell<HashSet<String>>,
    threads_in_folder: RefCell<HashMap<String, Vec<String>>>,
    running_folders: RefCell<HashSet<String>>,
    fail_writes: Cell<bool>,
}

impl FakeThreadsHost {
    pub fn new(now: DateTime) -> Self {
        Self {
            ready: Cell::new(true),
            now: RefCell::new(Now::new(now, TimeZone::UTC)),
            pages: RefCell::new(BTreeMap::new()),
            held_back: RefCell::new(HashSet::new()),
            threads_in_folder: RefCell::new(HashMap::new()),
            running_folders: RefCell::new(HashSet::new()),
            fail_writes: Cell::new(false),
        }
    }

    pub fn set_ready(&self, ready: bool) {
        self.ready.set(ready);
    }

    pub fn set_now(&self, now: DateTime) {
        *self.now.borrow_mut() = Now::new(now, TimeZone::UTC);
    }

    pub fn set_page(&self, path: &str, content: &str, mtime_ms: i64) {
        self.pages
            .borrow_mut()
            .insert(path.to_owned(), (content.to_owned(), mtime_ms));
    }

    pub fn page(&self, path: &str) -> Option<String> {
        self.pages.borrow().get(path).map(|(c, _)| c.clone())
    }

    pub fn set_held_back(&self, path: &str, held: bool) {
        let mut s = self.held_back.borrow_mut();
        if held {
            s.insert(path.to_owned());
        } else {
            s.remove(path);
        }
    }

    pub fn set_threads_in(&self, folder: &str, paths: Vec<String>) {
        self.threads_in_folder
            .borrow_mut()
            .insert(clean_path(folder), paths);
    }

    pub fn set_running_in(&self, folder: &str, running: bool) {
        let mut s = self.running_folders.borrow_mut();
        if running {
            s.insert(clean_path(folder));
        } else {
            s.remove(&clean_path(folder));
        }
    }

    pub fn set_fail_writes(&self, fail: bool) {
        self.fail_writes.set(fail);
    }
}

impl ThreadsHost for FakeThreadsHost {
    fn ready(&self) -> bool {
        self.ready.get()
    }

    fn now(&self) -> Now {
        self.now.borrow().clone()
    }

    fn exists(&self, path: &str) -> bool {
        self.pages.borrow().contains_key(path)
    }

    fn read(&self, path: &str) -> Option<String> {
        self.pages.borrow().get(path).map(|(c, _)| c.clone())
    }

    fn write(&self, path: &str, content: &str) -> bool {
        if self.fail_writes.get() {
            return false;
        }
        let mut pages = self.pages.borrow_mut();
        let mtime = pages.get(path).map_or(0, |(_, m)| *m);
        pages.insert(path.to_owned(), (content.to_owned(), mtime));
        true
    }

    fn markdown_files(&self) -> Vec<ThreadFileStat> {
        self.pages
            .borrow()
            .iter()
            .map(|(path, (_, mtime_ms))| ThreadFileStat {
                path: path.clone(),
                mtime_ms: *mtime_ms,
            })
            .collect()
    }

    fn held_back(&self, path: &str) -> bool {
        self.held_back.borrow().contains(path)
    }

    fn threads_in(&self, folder: &str) -> Vec<String> {
        self.threads_in_folder
            .borrow()
            .get(&clean_path(folder))
            .cloned()
            .unwrap_or_default()
    }

    fn running_in(&self, folder: &str) -> bool {
        self.running_folders.borrow().contains(&clean_path(folder))
    }
}
