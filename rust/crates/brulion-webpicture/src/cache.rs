//! Pictures from the internet kept on the device (`webpicture/picturecache.h`): one file per URL
//! in a folder of the app's cache, `<sha1 of the URL>.<format>`. The editor shows the cached
//! file, also offline; the cache is the device's, never synced; [`PictureCache::prune`] keeps
//! it below a size by dropping the files used longest ago — [`PictureCache::lookup`] marks a
//! file used by its modification time (at most once an hour). The folder is lent ([`CacheFs`]).

use std::collections::HashMap;

use sha1::{Digest, Sha1};

use brulion_qurl::Url;

/// Default size the cache is pruned to.
pub const DEFAULT_CACHE_BYTES: i64 = 200 * 1024 * 1024;
/// A file used again within this many seconds keeps its time.
pub const TOUCH_INTERVAL_SECS: i64 = 60 * 60;

/// The length of a key: a SHA-1 in hex.
const KEY_LENGTH: usize = 40;

/// The cache's folder, lent by the host (`QDir`, `QFile`, `QSaveFile` today). Times are seconds
/// since the epoch.
pub trait CacheFs {
    /// The names of the files in `dir` (no folders).
    fn file_names(&self, dir: &str) -> Vec<String>;
    fn exists(&self, path: &str) -> bool;
    /// `QDir().mkpath(dir)`.
    fn make_path(&mut self, dir: &str) -> bool;
    /// Write `data` to `path` atomically (`QSaveFile`): false when it could not be written.
    fn write(&mut self, path: &str, data: &[u8]) -> bool;
    fn read(&self, path: &str) -> Option<Vec<u8>>;
    fn remove(&mut self, path: &str) -> bool;
    fn size(&self, path: &str) -> i64;
    /// The last modification.
    fn modified(&self, path: &str) -> i64;
    /// The last read where the file system keeps it.
    fn last_read(&self, path: &str) -> Option<i64>;
    /// Set the modification time (the file opened for reading and writing, existing only).
    fn set_modified(&mut self, path: &str, time: i64);
}

/// The cache.
#[derive(Debug)]
pub struct PictureCache<F: CacheFs> {
    fs: F,
    dir: String,
    /// key → file name, filled from the folder on the first lookup.
    files: HashMap<String, String>,
    scanned: bool,
}

/// The file name (without folder and extension) a URL is cached under: the SHA-1 of
/// [`Url::to_encoded`] in hex.
pub fn key_of(url: &Url) -> String {
    Sha1::digest(url.to_encoded().as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn file_path(dir: &str, name: &str) -> String {
    if dir.ends_with('/') {
        format!("{dir}{name}")
    } else {
        format!("{dir}/{name}")
    }
}

impl<F: CacheFs> PictureCache<F> {
    /// A cache in the folder `dir` (created on the first store; "" none).
    pub fn new(fs: F, dir: &str) -> Self {
        PictureCache {
            fs,
            dir: dir.to_owned(),
            files: HashMap::new(),
            scanned: false,
        }
    }

    pub fn dir(&self) -> &str {
        &self.dir
    }

    pub fn fs(&self) -> &F {
        &self.fs
    }

    pub fn fs_mut(&mut self) -> &mut F {
        &mut self.fs
    }

    pub fn set_dir(&mut self, dir: &str) {
        if dir == self.dir {
            return;
        }
        self.dir = dir.to_owned();
        self.files.clear();
        self.scanned = false;
    }

    fn scan(&mut self) {
        if self.scanned {
            return;
        }
        self.scanned = true;
        if self.dir.is_empty() {
            return;
        }
        for name in self.fs.file_names(&self.dir) {
            // The key, then the format.
            if name.find('.') == Some(KEY_LENGTH) {
                self.files.insert(name[..KEY_LENGTH].to_owned(), name);
            }
        }
    }

    fn find(&mut self, url: &Url) -> Option<String> {
        if self.dir.is_empty() || !url.is_valid() {
            return None;
        }
        self.scan();
        let key = key_of(url);
        let path = file_path(&self.dir, self.files.get(&key)?);
        if !self.fs.exists(&path) {
            // Removed behind our back (the system cleaned the cache).
            self.files.remove(&key);
            return None;
        }
        Some(path)
    }

    /// The cached file of `url`, `None` when there is none. Marks the file used at `now`: its
    /// modification time is set when it is older than [`TOUCH_INTERVAL_SECS`].
    pub fn lookup(&mut self, url: &Url, now: i64) -> Option<String> {
        let path = self.find(url)?;
        if now - self.fs.modified(&path) > TOUCH_INTERVAL_SECS {
            self.fs.set_modified(&path, now);
        }
        Some(path)
    }

    /// `url` has a cached file (not marked used).
    pub fn contains(&mut self, url: &Url) -> bool {
        self.find(url).is_some()
    }

    /// Keep `data` (a picture in `format`) as the file of `url`: its path, `None` when it could
    /// not be written.
    pub fn store(&mut self, url: &Url, data: &[u8], format: &str) -> Option<String> {
        if self.dir.is_empty() || !url.is_valid() || data.is_empty() || format.is_empty() {
            return None;
        }
        self.scan();
        if !self.fs.make_path(&self.dir) {
            return None;
        }
        let key = key_of(url);
        let name = format!("{key}.{format}");
        if let Some(old) = self.files.get(&key)
            && *old != name
        {
            let old = file_path(&self.dir, old);
            self.fs.remove(&old);
        }
        let path = file_path(&self.dir, &name);
        if !self.fs.write(&path, data) {
            return None;
        }
        self.files.insert(key, name);
        Some(path)
    }

    /// The cached bytes of `url` (marked used).
    pub fn read(&mut self, url: &Url, now: i64) -> Option<Vec<u8>> {
        let path = self.lookup(url, now)?;
        self.fs.read(&path)
    }

    /// Forget `url` (its file is removed).
    pub fn remove(&mut self, url: &Url) {
        if let Some(path) = self.find(url) {
            self.fs.remove(&path);
        }
        self.files.remove(&key_of(url));
    }

    /// Drop the files used longest ago until the cache holds at most `max_bytes` (files used at
    /// the same second: by name).
    pub fn prune(&mut self, max_bytes: i64) {
        if self.dir.is_empty() {
            return;
        }
        self.scan();
        let mut files: Vec<(i64, String, String, i64)> = Vec::new();
        let mut total = 0;
        for (key, name) in &self.files {
            let path = file_path(&self.dir, name);
            if self.fs.exists(&path) {
                let size = self.fs.size(&path);
                let modified = self.fs.modified(&path);
                let used = self
                    .fs
                    .last_read(&path)
                    .map_or(modified, |read| read.max(modified));
                files.push((used, name.clone(), key.clone(), size));
                total += size;
            }
        }
        if total <= max_bytes {
            return;
        }
        files.sort();
        for (_, name, key, size) in files {
            if total <= max_bytes {
                break;
            }
            if self.fs.remove(&file_path(&self.dir, &name)) {
                total -= size;
                self.files.remove(&key);
            }
        }
    }
}
