//! Doubles of the host for this crate's tests: the project's files in memory ([`FakeFs`]), work
//! "off the main thread" that finishes when the test says ([`FakeBackground`]) and the app's
//! conversions as simple stand-ins ([`FakeServices`]). Processes: `brulion_host::testing`.

use brulion_codefiles::{DirEntry, FileStat, ViewerFs};
use std::any::Any;
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Mutex;
use std::sync::atomic::{AtomicI64, Ordering};

use crate::host::{CodeFs, DocServices, ZipListing};
use crate::runtime::Background;

#[derive(Default)]
struct Disk {
    files: BTreeMap<String, Vec<u8>>,
    dirs: BTreeSet<String>,
    symlinks: BTreeMap<String, String>,
    times: HashMap<String, i64>,
    zips: HashMap<String, ZipListing>,
    trashed: Vec<String>,
    home: String,
    temp_seq: u64,
}

/// A project's files in memory; absolute "/"-separated paths. Every change moves the times of the
/// folders above it, as a disk does.
#[derive(Default)]
pub struct FakeFs {
    disk: Mutex<Disk>,
    tick: AtomicI64,
}

impl std::fmt::Debug for FakeFs {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FakeFs").finish()
    }
}

impl FakeFs {
    pub fn new() -> Self {
        Self::default()
    }

    fn disk(&self) -> std::sync::MutexGuard<'_, Disk> {
        self.disk.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn touch_parents(&self, disk: &mut Disk, path: &str) {
        let now = self.tick.fetch_add(1, Ordering::SeqCst) + 1;
        let mut at = path;
        while let Some(slash) = at.rfind('/') {
            at = &at[..slash];
            if at.is_empty() {
                break;
            }
            disk.dirs.insert(at.to_string());
            disk.times.insert(at.to_string(), now);
        }
    }

    /// Writes a file (its folders made).
    pub fn write(&self, path: &str, bytes: &[u8]) {
        let mut disk = self.disk();
        disk.files.insert(path.to_string(), bytes.to_vec());
        self.touch_parents(&mut disk, path);
    }

    /// Makes an empty folder.
    pub fn mkdir(&self, path: &str) {
        let mut disk = self.disk();
        disk.dirs.insert(path.to_string());
        self.touch_parents(&mut disk, path);
    }

    /// Deletes a folder and what is in it.
    pub fn remove_dir(&self, path: &str) {
        let mut disk = self.disk();
        let prefix = format!("{path}/");
        disk.files.retain(|p, _| !p.starts_with(&prefix));
        disk.symlinks
            .retain(|p, _| p != path && !p.starts_with(&prefix));
        disk.dirs.retain(|d| d != path && !d.starts_with(&prefix));
        self.touch_parents(&mut disk, path);
    }

    /// Creates a symbolic link at `link_path` pointing to `target`.
    pub fn symlink(&self, link_path: &str, target: &str) {
        let mut disk = self.disk();
        disk.symlinks
            .insert(link_path.to_string(), target.to_string());
        self.touch_parents(&mut disk, link_path);
    }

    /// Sets the home folder returned by [`CodeFs::home_dir`].
    pub fn set_home_dir(&self, path: &str) {
        self.disk().home = path.to_string();
    }

    /// Paths moved to trash via [`CodeFs::move_to_trash`], in order.
    pub fn trashed(&self) -> Vec<String> {
        self.disk().trashed.clone()
    }

    /// Whether a file, folder or symbolic link exists at `path`.
    pub fn exists(&self, path: &str) -> bool {
        let disk = self.disk();
        disk.files.contains_key(path)
            || disk.dirs.contains(path)
            || disk.symlinks.contains_key(path)
    }

    /// The listing a ZIP archive file gives.
    pub fn add_zip(&self, path: &str, listing: ZipListing) {
        self.disk().zips.insert(path.to_string(), listing);
    }

    /// A file's bytes.
    pub fn read(&self, path: &str) -> Option<Vec<u8>> {
        self.disk().files.get(path).cloned()
    }
}

fn resolve_link(link_path: &str, target: &str) -> String {
    if target.starts_with('/') {
        brulion_qt::clean_path(target)
    } else {
        let parent = match link_path.rfind('/') {
            Some(0) => "/",
            Some(i) => &link_path[..i],
            None => "",
        };
        brulion_qt::clean_path(&format!("{parent}/{target}"))
    }
}

fn stat_in(disk: &Disk, path: &str, depth: usize) -> FileStat {
    if depth > 8 {
        return FileStat::Missing;
    }
    if let Some(target) = disk.symlinks.get(path) {
        let resolved = resolve_link(path, target);
        return stat_in(disk, &resolved, depth + 1);
    }
    if let Some(bytes) = disk.files.get(path) {
        FileStat::File {
            size: bytes.len() as i64,
        }
    } else if disk.dirs.contains(path) {
        FileStat::Folder
    } else {
        FileStat::Missing
    }
}

fn list_dir_in(disk: &Disk, absolute: &str) -> Vec<DirEntry> {
    let prefix = format!("{absolute}/");
    let mut seen: BTreeMap<String, (bool, bool)> = BTreeMap::new();
    for path in disk.files.keys() {
        if let Some(rest) = path.strip_prefix(&prefix) {
            match rest.split_once('/') {
                Some((dir, _)) => {
                    seen.insert(dir.to_string(), (true, false));
                }
                None => {
                    seen.entry(rest.to_string()).or_insert((false, false));
                }
            }
        }
    }
    for dir in &disk.dirs {
        if let Some(rest) = dir.strip_prefix(&prefix) {
            let name = rest.split('/').next().unwrap_or(rest);
            seen.insert(name.to_string(), (true, false));
        }
    }
    for link in disk.symlinks.keys() {
        if let Some(rest) = link.strip_prefix(&prefix) {
            match rest.split_once('/') {
                Some((dir, _)) => {
                    seen.entry(dir.to_string()).or_insert((true, false));
                }
                None => {
                    let is_dir = stat_in(disk, link, 0) == FileStat::Folder;
                    seen.insert(rest.to_string(), (is_dir, true));
                }
            }
        }
    }
    seen.into_iter()
        .map(|(name, (is_dir, is_symlink))| DirEntry {
            name,
            is_dir,
            is_symlink,
        })
        .collect()
}

impl ViewerFs for FakeFs {
    fn stat(&self, path: &str) -> FileStat {
        let disk = self.disk();
        stat_in(&disk, path, 0)
    }

    fn read_start(&self, path: &str, max: i64) -> Option<Vec<u8>> {
        let disk = self.disk();
        let resolved = if let Some(target) = disk.symlinks.get(path) {
            resolve_link(path, target)
        } else {
            path.to_string()
        };
        let bytes = disk.files.get(&resolved)?;
        Some(bytes[..bytes.len().min(max.max(0) as usize)].to_vec())
    }
}

impl CodeFs for FakeFs {
    fn list_dir(&self, absolute: &str) -> Vec<DirEntry> {
        let disk = self.disk();
        list_dir_in(&disk, absolute)
    }

    fn modified_ms(&self, absolute: &str) -> Option<i64> {
        let disk = self.disk();
        if disk.files.contains_key(absolute)
            || disk.dirs.contains(absolute)
            || disk.symlinks.contains_key(absolute)
        {
            Some(disk.times.get(absolute).copied().unwrap_or(0))
        } else {
            None
        }
    }

    fn read_small(&self, absolute: &str, max_size: i64) -> Option<Vec<u8>> {
        let disk = self.disk();
        let bytes = disk.files.get(absolute)?;
        (bytes.len() as i64 <= max_size).then(|| bytes.clone())
    }

    fn read_all(&self, absolute: &str) -> Option<Vec<u8>> {
        self.read(absolute)
    }

    fn write_atomic(&self, absolute: &str, bytes: &[u8]) -> Result<(), String> {
        self.write(absolute, bytes);
        Ok(())
    }

    fn zip_listing(&self, absolute: &str, max_entries: usize) -> Option<ZipListing> {
        let mut listing = self.disk().zips.get(absolute).cloned()?;
        if listing.entries.len() > max_entries {
            listing.entries.truncate(max_entries);
            listing.cut = true;
        }
        Some(listing)
    }

    fn is_symlink(&self, absolute: &str) -> bool {
        self.disk().symlinks.contains_key(absolute)
    }

    fn read_symlink(&self, absolute: &str) -> Option<String> {
        self.disk().symlinks.get(absolute).cloned()
    }

    fn home_dir(&self) -> String {
        self.disk().home.clone()
    }

    fn make_temp_dir(&self, prefix: &str) -> Result<String, String> {
        let mut disk = self.disk();
        disk.temp_seq += 1;
        let path = format!("/tmp/{prefix}{}", disk.temp_seq);
        disk.dirs.insert(path.clone());
        self.touch_parents(&mut disk, &path);
        Ok(path)
    }

    fn copy_with_mtime(&self, from: &str, to: &str) -> bool {
        let mut disk = self.disk();
        let Some(bytes) = disk.files.get(from).cloned() else {
            return false;
        };
        let mtime = disk.times.get(from).copied().unwrap_or(0);
        disk.files.insert(to.to_string(), bytes);
        self.touch_parents(&mut disk, to);
        disk.times.insert(to.to_string(), mtime);
        true
    }

    fn remove_file(&self, absolute: &str) -> bool {
        let mut disk = self.disk();
        let removed =
            disk.files.remove(absolute).is_some() || disk.symlinks.remove(absolute).is_some();
        if removed {
            disk.times.remove(absolute);
            self.touch_parents(&mut disk, absolute);
        }
        removed
    }

    fn move_to_trash(&self, absolute: &str) -> bool {
        let mut disk = self.disk();
        let removed =
            disk.files.remove(absolute).is_some() || disk.symlinks.remove(absolute).is_some();
        if removed {
            disk.times.remove(absolute);
            disk.trashed.push(absolute.to_string());
            self.touch_parents(&mut disk, absolute);
        }
        removed
    }

    fn create_dir_all(&self, absolute: &str) -> bool {
        if absolute.is_empty() {
            return false;
        }
        let cleaned = brulion_qt::clean_path(absolute);
        let mut disk = self.disk();
        if disk.files.contains_key(&cleaned) {
            return false;
        }
        disk.dirs.insert(cleaned.clone());
        self.touch_parents(&mut disk, &cleaned);
        true
    }

    fn remove_empty_dir(&self, absolute: &str) -> bool {
        let mut disk = self.disk();
        if !disk.dirs.contains(absolute) || !list_dir_in(&disk, absolute).is_empty() {
            return false;
        }
        disk.dirs.remove(absolute);
        disk.times.remove(absolute);
        self.touch_parents(&mut disk, absolute);
        true
    }

    fn remove_dir_all(&self, absolute: &str) -> bool {
        self.remove_dir(absolute);
        true
    }
}

type Done = Box<dyn FnOnce()>;

/// Work that runs at once and whose result is handed back when the test calls
/// [`FakeBackground::run_pending`], as the host's pool would, later, on the main thread.
#[derive(Default)]
pub struct FakeBackground {
    pending: RefCell<Vec<Done>>,
}

impl std::fmt::Debug for FakeBackground {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FakeBackground")
            .field("pending", &self.pending.borrow().len())
            .finish()
    }
}

impl FakeBackground {
    pub fn new() -> Self {
        Self::default()
    }

    /// Hands back every result waiting (and those that come of them); how many.
    pub fn run_pending(&self) -> usize {
        let mut count = 0;
        loop {
            let next: Vec<Done> = std::mem::take(&mut *self.pending.borrow_mut());
            if next.is_empty() {
                return count;
            }
            for done in next {
                done();
                count += 1;
            }
        }
    }

    pub fn pending(&self) -> usize {
        self.pending.borrow().len()
    }
}

impl Background for FakeBackground {
    fn run(
        &self,
        work: Box<dyn FnOnce() -> Box<dyn Any + Send> + Send>,
        done: Box<dyn FnOnce(Box<dyn Any + Send>)>,
    ) {
        let result = work();
        self.pending
            .borrow_mut()
            .push(Box::new(move || done(result)));
    }
}

/// The app's conversions as stand-ins: Markdown "rendered" by wrapping it, HTML's tags stripped,
/// CSV read with quotes.
#[derive(Debug, Default)]
pub struct FakeServices;

impl DocServices for FakeServices {
    fn render_markdown(&self, markdown: &str) -> String {
        format!("<rendered>{markdown}</rendered>")
    }

    fn html_to_markdown(&self, html: &str) -> String {
        let mut out = String::new();
        let mut in_tag = false;
        for c in html.chars() {
            match c {
                '<' => in_tag = true,
                '>' => in_tag = false,
                c if !in_tag => out.push(c),
                _ => {}
            }
        }
        out
    }

    fn parse_csv(&self, text: &str, separator: char) -> Vec<Vec<String>> {
        let mut rows: Vec<Vec<String>> = Vec::new();
        let mut row: Vec<String> = Vec::new();
        let mut cell = String::new();
        let mut quoted = false;
        let mut any = false;
        let mut chars = text.chars().peekable();
        while let Some(c) = chars.next() {
            any = true;
            if quoted {
                if c == '"' {
                    if chars.peek() == Some(&'"') {
                        cell.push('"');
                        chars.next();
                    } else {
                        quoted = false;
                    }
                } else {
                    cell.push(c);
                }
            } else if c == '"' {
                quoted = true;
            } else if c == separator {
                row.push(std::mem::take(&mut cell));
            } else if c == '\n' {
                row.push(std::mem::take(&mut cell));
                rows.push(std::mem::take(&mut row));
                any = false;
            } else {
                cell.push(c);
            }
        }
        if any {
            row.push(cell);
            rows.push(row);
        }
        rows
    }
}
