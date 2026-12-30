//! Device-local link preview metadata cache over [`CacheFs`].
//!
//! Stores serialized JSON preview metadata in a caller-provided device-local directory (never
//! inside a synced notebook vault), keyed by the 64-hex SHA-256 of the normalized URL
//! (`<sha256>.json`), with TTL expiry, bounded total byte & entry budgets, LRU/oldest eviction,
//! and atomic writes via [`CacheFs`] / [`StdCacheFs`].

use std::collections::HashMap;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use brulion_qurl::Url;

use crate::cache::{CacheFs, TOUCH_INTERVAL_SECS};
use crate::link_preview::json::{JsonScalar, parse_flat_object, write_flat_object};
use crate::link_preview::{
    LinkPreview, is_valid_public_url, preview_cache_key, validate_public_preview_url,
};
use crate::picture::{MAX_BYTES, is_private_host};

/// Default total cache byte cap (16 MiB).
pub const DEFAULT_PREVIEW_CACHE_BYTES: i64 = 16 * 1024 * 1024;
/// Default maximum number of cached preview entries.
pub const DEFAULT_PREVIEW_CACHE_ENTRIES: usize = 2_000;
/// Default cache entry time-to-live (7 days).
pub const DEFAULT_PREVIEW_TTL_SECS: i64 = 7 * 24 * 60 * 60;
/// Minimum interval before re-touching a cache entry's mtime for LRU tracking (1 hour).
pub const PREVIEW_TOUCH_INTERVAL_SECS: i64 = TOUCH_INTERVAL_SECS;

const CACHE_SCHEMA_VERSION: i64 = 1;
const KEY_LENGTH: usize = 64;
const CACHE_EXT: &str = ".json";
const MAX_CACHE_ENTRY_BYTES: usize = 64 * 1024;

static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// A deserialized cache entry with its creation and expiry timestamps (Unix seconds).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CachedLinkPreview {
    pub preview: LinkPreview,
    pub cached_at: i64,
    pub expires_at: i64,
}

fn file_path(dir: &str, name: &str) -> String {
    if dir.ends_with('/') {
        format!("{dir}{name}")
    } else {
        format!("{dir}/{name}")
    }
}

fn is_cache_file_name(name: &str) -> bool {
    let Some(stem) = name.strip_suffix(CACHE_EXT) else {
        return false;
    };
    stem.len() == KEY_LENGTH && stem.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn serialize_entry(entry: &CachedLinkPreview) -> Vec<u8> {
    let opt_str = |v: &Option<String>| match v {
        Some(s) => JsonScalar::Str(s.clone()),
        None => JsonScalar::Null,
    };
    let fields = [
        ("v", JsonScalar::Int(CACHE_SCHEMA_VERSION)),
        ("cached_at", JsonScalar::Int(entry.cached_at)),
        ("expires_at", JsonScalar::Int(entry.expires_at)),
        ("url", JsonScalar::Str(entry.preview.url.clone())),
        ("title", opt_str(&entry.preview.title)),
        ("description", opt_str(&entry.preview.description)),
        ("site_name", opt_str(&entry.preview.site_name)),
        ("image_url", opt_str(&entry.preview.image_url)),
        ("favicon_url", opt_str(&entry.preview.favicon_url)),
        ("oembed_url", opt_str(&entry.preview.oembed_url)),
    ];
    write_flat_object(&fields).into_bytes()
}

fn deserialize_entry(bytes: &[u8]) -> Option<CachedLinkPreview> {
    let map = parse_flat_object(bytes, MAX_CACHE_ENTRY_BYTES)?;
    match map.get("v") {
        Some(JsonScalar::Int(v)) if *v == CACHE_SCHEMA_VERSION => {}
        _ => return None,
    }
    let cached_at = match map.get("cached_at") {
        Some(JsonScalar::Int(n)) => *n,
        _ => return None,
    };
    let expires_at = match map.get("expires_at") {
        Some(JsonScalar::Int(n)) => *n,
        _ => return None,
    };
    let get_str = |key: &str| -> Option<String> {
        match map.get(key) {
            Some(JsonScalar::Str(s)) if !s.is_empty() => Some(s.clone()),
            _ => None,
        }
    };

    // Defense-in-depth: re-validate every URL field read back from disk against SSRF/scheme rules.
    let url = validate_public_preview_url(&get_str("url")?)?.to_encoded();
    let image_url = get_str("image_url")
        .and_then(|s| validate_public_preview_url(&s))
        .map(|u| u.to_encoded());
    let favicon_url = get_str("favicon_url")
        .and_then(|s| validate_public_preview_url(&s))
        .map(|u| u.to_encoded());
    let oembed_url = get_str("oembed_url")
        .and_then(|s| validate_public_preview_url(&s))
        .map(|u| u.to_encoded());

    Some(CachedLinkPreview {
        preview: LinkPreview {
            url,
            title: get_str("title"),
            description: get_str("description"),
            site_name: get_str("site_name"),
            image_url,
            favicon_url,
            oembed_url,
        },
        cached_at,
        expires_at,
    })
}

/// Device-local cache for sanitized [`LinkPreview`] metadata.
#[derive(Debug)]
pub struct LinkPreviewCache<F: CacheFs> {
    fs: F,
    dir: String,
    ttl_secs: i64,
    max_bytes: i64,
    max_entries: usize,
    /// sha256 hex key -> file name (`<sha256>.json`), lazily populated from `dir`.
    files: HashMap<String, String>,
    scanned: bool,
}

impl<F: CacheFs> LinkPreviewCache<F> {
    /// Creates a cache rooted in the caller-provided device-local directory `dir` (empty `dir`
    /// disables caching safely).
    pub fn new(fs: F, dir: &str) -> Self {
        Self {
            fs,
            dir: dir.to_owned(),
            ttl_secs: DEFAULT_PREVIEW_TTL_SECS,
            max_bytes: DEFAULT_PREVIEW_CACHE_BYTES,
            max_entries: DEFAULT_PREVIEW_CACHE_ENTRIES,
            files: HashMap::new(),
            scanned: false,
        }
    }

    pub fn dir(&self) -> &str {
        &self.dir
    }

    pub fn set_dir(&mut self, dir: &str) {
        if dir == self.dir {
            return;
        }
        self.dir = dir.to_owned();
        self.files.clear();
        self.scanned = false;
    }

    pub fn fs(&self) -> &F {
        &self.fs
    }

    pub fn fs_mut(&mut self) -> &mut F {
        &mut self.fs
    }

    pub fn set_ttl_secs(&mut self, ttl_secs: i64) {
        self.ttl_secs = ttl_secs.max(0);
    }

    pub fn ttl_secs(&self) -> i64 {
        self.ttl_secs
    }

    pub fn set_max_bytes(&mut self, max_bytes: i64) {
        self.max_bytes = max_bytes.max(0);
    }

    pub fn max_bytes(&self) -> i64 {
        self.max_bytes
    }

    pub fn set_max_entries(&mut self, max_entries: usize) {
        self.max_entries = max_entries;
    }

    pub fn max_entries(&self) -> usize {
        self.max_entries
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
            if is_cache_file_name(&name) {
                self.files.insert(name[..KEY_LENGTH].to_owned(), name);
            }
        }
    }

    fn find(&mut self, url: &Url) -> Option<(String, String)> {
        if self.dir.is_empty() || !is_valid_public_url(url, &is_private_host) {
            return None;
        }
        self.scan();
        let key = preview_cache_key(url);
        let name = self.files.get(&key)?;
        let path = file_path(&self.dir, name);
        if !self.fs.exists(&path) {
            self.files.remove(&key);
            return None;
        }
        Some((key, path))
    }

    fn read_valid_entry(&mut self, url: &Url, now: i64, touch: bool) -> Option<CachedLinkPreview> {
        let (key, path) = self.find(url)?;
        let Some(bytes) = self.fs.read(&path) else {
            self.files.remove(&key);
            return None;
        };
        let Some(entry) = deserialize_entry(&bytes) else {
            self.fs.remove(&path);
            self.files.remove(&key);
            return None;
        };
        if now >= entry.expires_at {
            self.fs.remove(&path);
            self.files.remove(&key);
            return None;
        }
        if touch && now - self.fs.modified(&path) > PREVIEW_TOUCH_INTERVAL_SECS {
            self.fs.set_modified(&path, now);
        }
        Some(entry)
    }

    /// Looks up a non-expired cached preview for `url`, touching its mtime for LRU tracking.
    pub fn lookup(&mut self, url: &Url, now: i64) -> Option<LinkPreview> {
        self.read_valid_entry(url, now, true).map(|e| e.preview)
    }

    /// Looks up a non-expired cached entry (with timestamps) for `url`, touching its mtime.
    pub fn lookup_entry(&mut self, url: &Url, now: i64) -> Option<CachedLinkPreview> {
        self.read_valid_entry(url, now, true)
    }

    /// Returns `true` if `url` has a valid, non-expired cached entry (does not touch mtime).
    pub fn contains(&mut self, url: &Url, now: i64) -> bool {
        self.read_valid_entry(url, now, false).is_some()
    }

    /// Stores `preview` for `url` atomically in the device-local cache directory and enforces
    /// TTL/byte/entry budgets. Returns the written file path on success.
    pub fn store(&mut self, url: &Url, preview: &LinkPreview, now: i64) -> Option<String> {
        if self.dir.is_empty()
            || self.ttl_secs <= 0
            || self.max_bytes <= 0
            || self.max_entries == 0
            || !is_valid_public_url(url, &is_private_host)
        {
            return None;
        }
        let validated_preview_url = validate_public_preview_url(&preview.url)?.to_encoded();
        let sanitized = LinkPreview {
            url: validated_preview_url,
            title: preview.title.clone(),
            description: preview.description.clone(),
            site_name: preview.site_name.clone(),
            image_url: preview
                .image_url
                .as_deref()
                .and_then(validate_public_preview_url)
                .map(|u| u.to_encoded()),
            favicon_url: preview
                .favicon_url
                .as_deref()
                .and_then(validate_public_preview_url)
                .map(|u| u.to_encoded()),
            oembed_url: preview
                .oembed_url
                .as_deref()
                .and_then(validate_public_preview_url)
                .map(|u| u.to_encoded()),
        };

        let entry = CachedLinkPreview {
            preview: sanitized,
            cached_at: now,
            expires_at: now.saturating_add(self.ttl_secs),
        };
        let bytes = serialize_entry(&entry);
        if bytes.len() > MAX_CACHE_ENTRY_BYTES || bytes.len() as i64 > self.max_bytes {
            return None;
        }

        self.scan();
        if !self.fs.make_path(&self.dir) {
            return None;
        }
        let key = preview_cache_key(url);
        let name = format!("{key}{CACHE_EXT}");
        let path = file_path(&self.dir, &name);
        if !self.fs.write(&path, &bytes) {
            return None;
        }
        self.fs.set_modified(&path, now);
        self.files.insert(key, name);

        self.prune(self.max_bytes, self.max_entries, now);
        self.fs.exists(&path).then_some(path)
    }

    /// Removes the cached preview for `url`, returning `true` if a file was deleted.
    pub fn remove(&mut self, url: &Url) -> bool {
        if self.dir.is_empty() || !url.is_valid() {
            return false;
        }
        self.scan();
        let key = preview_cache_key(url);
        if let Some(name) = self.files.remove(&key) {
            self.fs.remove(&file_path(&self.dir, &name))
        } else {
            false
        }
    }

    /// Evicts expired or corrupt entries first, then least-recently-used entries until the cache
    /// fits within both `max_bytes` and `max_entries`. Returns the number of evicted files.
    pub fn prune(&mut self, max_bytes: i64, max_entries: usize, now: i64) -> usize {
        if self.dir.is_empty() {
            return 0;
        }
        self.scan();
        let mut live: Vec<(i64, String, String, i64)> = Vec::new();
        let mut dead: Vec<(String, String)> = Vec::new();
        let mut total_bytes: i64 = 0;

        for (key, name) in &self.files {
            let path = file_path(&self.dir, name);
            if !self.fs.exists(&path) {
                dead.push((key.clone(), String::new()));
                continue;
            }
            let expired_or_corrupt = match self.fs.read(&path).and_then(|b| deserialize_entry(&b)) {
                Some(entry) => now >= entry.expires_at,
                None => true,
            };
            if expired_or_corrupt {
                dead.push((key.clone(), path));
                continue;
            }
            let size = self.fs.size(&path);
            let modified = self.fs.modified(&path);
            let used = self
                .fs
                .last_read(&path)
                .map_or(modified, |read| read.max(modified));
            live.push((used, name.clone(), key.clone(), size));
            total_bytes = total_bytes.saturating_add(size);
        }

        let mut removed = 0usize;
        for (key, path) in dead {
            if !path.is_empty() && self.fs.remove(&path) {
                removed += 1;
            }
            self.files.remove(&key);
        }

        if total_bytes <= max_bytes && live.len() <= max_entries {
            return removed;
        }

        live.sort();
        let mut remaining = live.len();
        for (_, name, key, size) in live {
            if total_bytes <= max_bytes && remaining <= max_entries {
                break;
            }
            if self.fs.remove(&file_path(&self.dir, &name)) {
                total_bytes = total_bytes.saturating_sub(size);
                remaining = remaining.saturating_sub(1);
                self.files.remove(&key);
                removed += 1;
            }
        }
        removed
    }

    /// Deletes every `<sha256>.json` cache file in the cache directory (leaving foreign files
    /// untouched) and returns the number of removed entries.
    pub fn clear(&mut self) -> usize {
        if self.dir.is_empty() {
            return 0;
        }
        self.scan();
        let entries: Vec<(String, String)> = self.files.drain().collect();
        let mut removed = 0usize;
        for (_, name) in entries {
            if self.fs.remove(&file_path(&self.dir, &name)) {
                removed += 1;
            }
        }
        removed
    }
}

/// Pure-Rust, `#![forbid(unsafe_code)]` [`CacheFs`] backed by `std::fs` with atomic sibling-temp
/// writes and symlink refusal.
#[derive(Debug, Default, Clone)]
pub struct StdCacheFs;

impl StdCacheFs {
    pub fn new() -> Self {
        Self
    }

    fn path_is_symlink(path: &Path) -> bool {
        std::fs::symlink_metadata(path)
            .map(|m| m.file_type().is_symlink())
            .unwrap_or(false)
    }

    fn system_time_to_secs(time: SystemTime) -> i64 {
        match time.duration_since(UNIX_EPOCH) {
            Ok(d) => i64::try_from(d.as_secs()).unwrap_or(i64::MAX),
            Err(e) => -i64::try_from(e.duration().as_secs()).unwrap_or(i64::MAX),
        }
    }

    fn temp_sibling_path(path: &Path) -> Option<PathBuf> {
        let parent = path.parent()?;
        let name = path.file_name()?.to_str()?;
        let seq = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        Some(parent.join(format!(".tmp.{name}.{seq}")))
    }
}

impl CacheFs for StdCacheFs {
    fn file_names(&self, dir: &str) -> Vec<String> {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return Vec::new();
        };
        let mut names = Vec::new();
        for entry in entries.flatten() {
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            if ft.is_file()
                && let Some(name) = entry.file_name().to_str()
            {
                names.push(name.to_owned());
            }
        }
        names
    }

    fn exists(&self, path: &str) -> bool {
        let p = Path::new(path);
        !Self::path_is_symlink(p) && p.is_file()
    }

    fn make_path(&mut self, dir: &str) -> bool {
        std::fs::create_dir_all(dir).is_ok()
    }

    fn write(&mut self, path: &str, data: &[u8]) -> bool {
        let target = Path::new(path);
        if Self::path_is_symlink(target) {
            return false;
        }
        let Some(tmp) = Self::temp_sibling_path(target) else {
            return false;
        };
        let written = (|| -> std::io::Result<()> {
            let mut file = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&tmp)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt as _;
                let _ = file.set_permissions(std::fs::Permissions::from_mode(0o600));
            }
            file.write_all(data)?;
            file.sync_all()?;
            drop(file);
            std::fs::rename(&tmp, target)?;
            Ok(())
        })();
        if written.is_err() {
            let _ = std::fs::remove_file(&tmp);
            return false;
        }
        true
    }

    fn read(&self, path: &str) -> Option<Vec<u8>> {
        let p = Path::new(path);
        if Self::path_is_symlink(p) {
            return None;
        }
        let max_read = u64::try_from(MAX_BYTES).unwrap_or(20 * 1024 * 1024) + 1024 * 1024;
        let meta = std::fs::metadata(p).ok()?;
        if !meta.is_file() || meta.len() > max_read {
            return None;
        }
        std::fs::read(p).ok()
    }

    fn remove(&mut self, path: &str) -> bool {
        let p = Path::new(path);
        if Self::path_is_symlink(p) {
            return false;
        }
        std::fs::remove_file(p).is_ok()
    }

    fn size(&self, path: &str) -> i64 {
        let p = Path::new(path);
        if Self::path_is_symlink(p) {
            return 0;
        }
        std::fs::metadata(p)
            .ok()
            .and_then(|m| i64::try_from(m.len()).ok())
            .unwrap_or(0)
    }

    fn modified(&self, path: &str) -> i64 {
        let p = Path::new(path);
        if Self::path_is_symlink(p) {
            return 0;
        }
        std::fs::metadata(p)
            .and_then(|m| std::fs::Metadata::modified(&m))
            .map(Self::system_time_to_secs)
            .unwrap_or(0)
    }

    fn last_read(&self, path: &str) -> Option<i64> {
        let p = Path::new(path);
        if Self::path_is_symlink(p) {
            return None;
        }
        std::fs::metadata(p)
            .and_then(|m| m.accessed())
            .ok()
            .map(Self::system_time_to_secs)
    }

    fn set_modified(&mut self, path: &str, time: i64) {
        let p = Path::new(path);
        if Self::path_is_symlink(p) {
            return;
        }
        let target_time = if time >= 0 {
            UNIX_EPOCH + Duration::from_secs(time as u64)
        } else {
            UNIX_EPOCH
        };
        if let Ok(file) = std::fs::OpenOptions::new().write(true).open(p) {
            let _ = std::fs::File::set_modified(&file, target_time);
        }
    }
}
