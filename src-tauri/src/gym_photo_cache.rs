//! On-device offline cache for `free-exercise-db` exercise catalog photos.
//!
//! Photos displayed in the Gym view are kept in the device's private state folder
//! (`<app data>/vaults/gym-photos`, never inside a notebook and never synced; excluded from
//! Android Auto Backup and device-to-device transfer via `<exclude domain="root" path="vaults" />`)
//! and served back to the WebView through Tauri's asset protocol (`convertFileSrc`).
//!
//! Security invariants:
//! * Strictly accepts only `https://` frame URLs belonging to the pinned `free-exercise-db` commit
//!   (`PINNED_FREE_EXERCISE_DB_PREFIX`, `<plain-folder>/<0..=7>.jpg`); rejects arbitrary hosts,
//!   other commits/branches, `http://`, queries/fragments, percent-encoding, and path traversal.
//! * Never follows HTTP redirects, caps single-photo downloads at [`MAX_PHOTO_BYTES`], and validates
//!   image magic bytes + structural trailers before persisting or serving from disk.
//! * Corrupt, truncated, oversized, or symlinked files on disk are ignored and unlinked (never
//!   following symlinks) rather than served.
//! * Enforces a bounded cache size ([`DEFAULT_MAX_CACHE_BYTES`]) with LRU eviction based on file
//!   modification time (updated on cache hits).

#![forbid(unsafe_code)]

use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use brulion_app_shell::DeviceStateConfig;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tauri::{AppHandle, Manager, Runtime, State};
use tauri_plugin_http::reqwest;

use crate::paths::TEMP_PREFIX;

/// Pinned `free-exercise-db` commit matching `rust/crates/brulion-extensions/builtin/exercises.json`.
pub const PINNED_FREE_EXERCISE_DB_COMMIT: &str = "f00c92c7dcf1216a928a52c3706c7ce8e2f71ed5";

/// Exact HTTPS base prefix for pinned `free-exercise-db` exercise photos.
pub const PINNED_FREE_EXERCISE_DB_PREFIX: &str = "https://raw.githubusercontent.com/yuhonas/free-exercise-db/f00c92c7dcf1216a928a52c3706c7ce8e2f71ed5/exercises/";

/// Subdirectory inside `<app data>/vaults/` storing cached exercise photos on this device.
pub const CACHE_SUBDIR_NAME: &str = "gym-photos";

/// Default total cache size limit on disk (100 MiB).
pub const DEFAULT_MAX_CACHE_BYTES: u64 = 100 * 1024 * 1024;

/// Maximum size accepted for a single exercise photo (5 MiB).
pub const MAX_PHOTO_BYTES: usize = 5 * 1024 * 1024;

/// Minimum plausible size for a valid raster image file.
const MIN_PHOTO_BYTES: usize = 32;

/// Maximum length of a `free-exercise-db` exercise folder name segment.
const MAX_FOLDER_LEN: usize = 128;

/// HTTP download timeout for a single exercise photo.
const DOWNLOAD_TIMEOUT_SECS: u64 = 15;

/// Minimum interval between mtime LRU touches on repeated cache hits.
const DEFAULT_TOUCH_INTERVAL: Duration = Duration::from_secs(60);

/// Raster image formats permitted in the exercise photo cache (never SVG/HTML/arbitrary data).
const ALLOWED_FORMATS: &[&str] = &["jpg", "png", "webp", "gif", "avif"];

static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// Result of resolving a pinned exercise photo URL through the on-device cache.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct GymPhotoCacheResolveDto {
    /// Whether a validated cached photo file is ready on disk.
    pub cached: bool,
    /// Canonical filesystem path of the cached photo (pass to `convertFileSrc`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file_path: Option<String>,
    /// True when served directly from disk without a network fetch.
    pub from_cache: bool,
    /// Size of the cached photo file in bytes.
    pub size_bytes: u64,
    /// Diagnostic reason when `cached == false`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Summary of the on-device exercise photo cache for Settings.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct GymPhotoCacheStatusDto {
    pub count: u64,
    pub total_bytes: u64,
    pub max_bytes: u64,
    pub cache_dir: String,
}

/// Result of clearing the on-device exercise photo cache.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct GymPhotoCacheClearDto {
    pub removed_files: u64,
    pub freed_bytes: u64,
}

/// Metadata of a cached photo located on disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CachedPhoto {
    pub file_path: PathBuf,
    pub size_bytes: u64,
}

/// Validates that `raw` is strictly an `https://` frame URL of the pinned `free-exercise-db`
/// commit: `<PINNED_FREE_EXERCISE_DB_PREFIX><plain-folder>/<0..=7>.jpg`.
pub fn validate_pinned_photo_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("EINVAL: exercise photo URL must not be empty".to_owned());
    }
    if trimmed
        .chars()
        .any(|c| c.is_control() || c.is_whitespace() || matches!(c, '?' | '#' | '\\' | '%'))
    {
        return Err("EINVAL: exercise photo URL contains forbidden characters".to_owned());
    }
    let Some(rest) = trimmed.strip_prefix(PINNED_FREE_EXERCISE_DB_PREFIX) else {
        return Err(
            "EINVAL: exercise photo URL must use the pinned free-exercise-db commit over https://"
                .to_owned(),
        );
    };
    let Some((folder, file)) = rest.split_once('/') else {
        return Err("EINVAL: exercise photo URL must name <exercise>/<frame>.jpg".to_owned());
    };
    if file.contains('/') {
        return Err("EINVAL: exercise photo URL must not contain extra path segments".to_owned());
    }
    if folder.is_empty() || folder.len() > MAX_FOLDER_LEN || folder == "." || folder == ".." {
        return Err("EINVAL: invalid exercise folder name".to_owned());
    }
    if !folder
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '(' | ')' | ',' | '\''))
    {
        return Err("EINVAL: exercise folder name contains forbidden characters".to_owned());
    }
    let Some(frame_num) = file.strip_suffix(".jpg") else {
        return Err("EINVAL: exercise photo frame must end with .jpg".to_owned());
    };
    if frame_num.len() != 1 || !matches!(frame_num.as_bytes()[0], b'0'..=b'7') {
        return Err("EINVAL: exercise photo frame index must be 0..=7".to_owned());
    }
    Ok(trimmed.to_owned())
}

/// Computes the deterministic SHA-256 hex cache key for a validated exercise photo URL.
pub fn cache_key_for_url(validated_url: &str) -> String {
    let digest = Sha256::digest(validated_url.as_bytes());
    let mut out = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

/// Validates that `data` is a non-corrupt, bounded raster image and returns its canonical extension.
pub fn validate_image_bytes(data: &[u8]) -> Result<&'static str, String> {
    if data.len() < MIN_PHOTO_BYTES {
        return Err("EINVAL: image payload is empty or too small".to_owned());
    }
    if data.len() > MAX_PHOTO_BYTES {
        return Err(format!(
            "EINVAL: image payload exceeds {} MiB limit",
            MAX_PHOTO_BYTES / (1024 * 1024)
        ));
    }
    let format = brulion_webpicture::sniff_format(data);
    if !ALLOWED_FORMATS.contains(&format) {
        return Err("EINVAL: payload is not a supported raster image format".to_owned());
    }
    let intact = match format {
        "jpg" => data.len() >= 4 && data[2..].windows(2).any(|w| w == [0xff, 0xd9]),
        "png" => {
            data.len() >= 33
                && &data[12..16] == b"IHDR"
                && data[16..].windows(4).any(|w| w == b"IEND")
        }
        "webp" => {
            if data.len() < 16 {
                false
            } else {
                let riff_len = u32::from_le_bytes([data[4], data[5], data[6], data[7]]) as usize;
                riff_len >= 12 && riff_len.saturating_add(8) <= data.len()
            }
        }
        "gif" => data[6..].contains(&0x3b),
        "avif" => true,
        _ => false,
    };
    if !intact {
        return Err(format!("EINVAL: corrupt or truncated {format} image"));
    }
    Ok(format)
}

/// Resolves the device-state cache directory for exercise photos:
/// `<device state app_data_dir>/vaults/gym-photos` (desktop: CLI-shared app data dir; Android:
/// private `app.path().app_data_dir()`, already excluded from Android Auto Backup and device
/// transfer under `<exclude domain="root" path="vaults" />`), falling back to
/// `<fallback_base>/gym-photos` when `device_state` is unavailable. Never inside a notebook.
pub fn cache_dir_for_device_state(
    device_state: Option<&DeviceStateConfig>,
    fallback_base: Option<&Path>,
) -> Option<PathBuf> {
    if let Some(dir) = device_state
        .map(|cfg| cfg.app_data_dir.trim())
        .filter(|dir| !dir.is_empty())
    {
        return Some(PathBuf::from(dir).join("vaults").join(CACHE_SUBDIR_NAME));
    }
    fallback_base.map(|base| base.join(CACHE_SUBDIR_NAME))
}

fn parse_cache_filename(name: &str) -> Option<(&str, &str)> {
    let (stem, ext) = name.split_once('.')?;
    if stem.len() != 64 || !stem.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
        return None;
    }
    if !ALLOWED_FORMATS.contains(&ext) {
        return None;
    }
    Some((stem, ext))
}

fn canonical_or_self(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

fn set_file_mtime(path: &Path, time: SystemTime) {
    if let Ok(file) = OpenOptions::new().write(true).open(path) {
        let _ = file.set_modified(time);
    }
}

fn ensure_private_cache_dir(dir: &Path) -> Result<PathBuf, String> {
    let dir_str = dir.to_string_lossy().replace('\\', "/");
    brulion_notebook::keep_device_state_private(&dir_str);
    fs::create_dir_all(dir)
        .map_err(|e| format!("EIO: cannot create gym photo cache directory: {e}"))?;
    Ok(canonical_or_self(dir))
}

/// Bounded LRU filesystem store for pinned `free-exercise-db` photos.
#[derive(Debug, Clone)]
pub struct GymPhotoCacheStore {
    dir: PathBuf,
    max_bytes: u64,
    touch_interval: Duration,
}

impl GymPhotoCacheStore {
    pub fn new(dir: PathBuf, max_bytes: u64) -> Self {
        Self {
            dir,
            max_bytes,
            touch_interval: DEFAULT_TOUCH_INTERVAL,
        }
    }

    pub fn with_touch_interval(mut self, interval: Duration) -> Self {
        self.touch_interval = interval;
        self
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn max_bytes(&self) -> u64 {
        self.max_bytes
    }

    /// Looks up a cached photo for `raw_url`. Corrupt, oversized, or symlinked files on disk are
    /// ignored and removed, returning `Ok(None)`.
    pub fn lookup(&self, raw_url: &str) -> Result<Option<CachedPhoto>, String> {
        self.lookup_at(raw_url, SystemTime::now())
    }

    /// Deterministic-clock variant of [`Self::lookup`].
    pub fn lookup_at(&self, raw_url: &str, now: SystemTime) -> Result<Option<CachedPhoto>, String> {
        let validated = validate_pinned_photo_url(raw_url)?;
        if !self.dir.is_dir() {
            return Ok(None);
        }
        let key = cache_key_for_url(&validated);
        for ext in ALLOWED_FORMATS {
            let candidate = self.dir.join(format!("{key}.{ext}"));
            let meta = match fs::symlink_metadata(&candidate) {
                Ok(m) => m,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                Err(_) => continue,
            };
            if meta.file_type().is_symlink() || !meta.is_file() {
                log::warn!(
                    "gym photo cache: removing non-regular entry {}",
                    candidate.display()
                );
                let _ = fs::remove_file(&candidate);
                continue;
            }
            let file_len = meta.len();
            if file_len < MIN_PHOTO_BYTES as u64 || file_len > MAX_PHOTO_BYTES as u64 {
                log::warn!(
                    "gym photo cache: ignoring out-of-range cached file {} ({file_len} bytes)",
                    candidate.display()
                );
                let _ = fs::remove_file(&candidate);
                continue;
            }
            let bytes = match read_bounded(&candidate, MAX_PHOTO_BYTES + 1) {
                Ok(b) => b,
                Err(e) => {
                    log::warn!(
                        "gym photo cache: removing unreadable cached file {}: {e}",
                        candidate.display()
                    );
                    let _ = fs::remove_file(&candidate);
                    continue;
                }
            };
            if let Err(reason) = validate_image_bytes(&bytes) {
                log::warn!(
                    "gym photo cache: ignoring corrupt cached file {}: {reason}",
                    candidate.display()
                );
                let _ = fs::remove_file(&candidate);
                continue;
            }
            let should_touch = match meta.modified() {
                Ok(mtime) => now
                    .duration_since(mtime)
                    .is_ok_and(|elapsed| elapsed >= self.touch_interval),
                Err(_) => true,
            };
            if should_touch {
                set_file_mtime(&candidate, now);
            }
            return Ok(Some(CachedPhoto {
                file_path: canonical_or_self(&candidate),
                size_bytes: bytes.len() as u64,
            }));
        }
        Ok(None)
    }

    /// Validates and atomically persists `data` for `raw_url`, then enforces the LRU size cap.
    pub fn store(&self, raw_url: &str, data: &[u8]) -> Result<CachedPhoto, String> {
        self.store_at(raw_url, data, SystemTime::now())
    }

    /// Deterministic-clock variant of [`Self::store`].
    pub fn store_at(
        &self,
        raw_url: &str,
        data: &[u8],
        now: SystemTime,
    ) -> Result<CachedPhoto, String> {
        let validated = validate_pinned_photo_url(raw_url)?;
        let format = validate_image_bytes(data)?;
        let size_bytes = data.len() as u64;
        if size_bytes > self.max_bytes {
            return Err("EINVAL: photo exceeds configured cache size limit".to_owned());
        }

        let canonical_dir = ensure_private_cache_dir(&self.dir)?;
        let key = cache_key_for_url(&validated);
        let final_name = format!("{key}.{format}");
        let final_path = canonical_dir.join(&final_name);

        let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let tmp_path = canonical_dir.join(format!("{TEMP_PREFIX}gym-{seq}.tmp"));
        let write_result = (|| -> Result<(), String> {
            let mut tmp = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&tmp_path)
                .map_err(|e| format!("EIO: cannot create temp photo file: {e}"))?;
            tmp.write_all(data)
                .map_err(|e| format!("EIO: cannot write temp photo file: {e}"))?;
            tmp.flush()
                .map_err(|e| format!("EIO: cannot flush temp photo file: {e}"))?;
            let _ = tmp.set_modified(now);
            drop(tmp);
            fs::rename(&tmp_path, &final_path)
                .map_err(|e| format!("EIO: cannot commit cached photo file: {e}"))?;
            // Re-apply mtime after rename so platforms that bump mtime on rename stay exact.
            set_file_mtime(&final_path, now);
            Ok(())
        })();
        if let Err(err) = write_result {
            let _ = fs::remove_file(&tmp_path);
            return Err(err);
        }

        // Remove any previous cached file for the same URL with another extension.
        for ext in ALLOWED_FORMATS {
            if *ext != format {
                let stale = canonical_dir.join(format!("{key}.{ext}"));
                let _ = fs::remove_file(&stale);
            }
        }

        self.prune_with_protected(Some(&key))?;
        Ok(CachedPhoto {
            file_path: canonical_or_self(&final_path),
            size_bytes,
        })
    }

    /// Evicts least-recently-used entries until the cache fits within `self.max_bytes`.
    pub fn prune(&self) -> Result<(u64, u64), String> {
        self.prune_with_protected(None)
    }

    fn prune_with_protected(&self, protected_key: Option<&str>) -> Result<(u64, u64), String> {
        if !self.dir.is_dir() {
            return Ok((0, 0));
        }
        let entries = fs::read_dir(&self.dir)
            .map_err(|e| format!("EIO: cannot read gym photo cache directory: {e}"))?;

        let mut items: Vec<(SystemTime, String, String, PathBuf, u64)> = Vec::new();
        let mut total_bytes: u64 = 0;

        for entry in entries.flatten() {
            let path = entry.path();
            let file_name = entry.file_name().to_string_lossy().into_owned();
            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            if meta.file_type().is_symlink() || !meta.is_file() {
                continue;
            }
            let Some((stem, _ext)) = parse_cache_filename(&file_name) else {
                continue;
            };
            let stem = stem.to_owned();
            let size = meta.len();
            let mtime = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
            total_bytes = total_bytes.saturating_add(size);
            items.push((mtime, file_name, stem, path, size));
        }

        if total_bytes <= self.max_bytes {
            return Ok((0, 0));
        }

        // Oldest mtime first; tie-break deterministically by filename.
        items.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));

        let mut evicted_files: u64 = 0;
        let mut evicted_bytes: u64 = 0;
        for (_mtime, _name, stem, path, size) in items {
            if total_bytes <= self.max_bytes {
                break;
            }
            if protected_key == Some(stem.as_str()) {
                continue;
            }
            if fs::remove_file(&path).is_ok() {
                total_bytes = total_bytes.saturating_sub(size);
                evicted_files += 1;
                evicted_bytes = evicted_bytes.saturating_add(size);
            }
        }
        Ok((evicted_files, evicted_bytes))
    }

    /// Reports cached photo count and total byte usage for Settings.
    pub fn status(&self) -> Result<GymPhotoCacheStatusDto, String> {
        let cache_dir = self.dir.to_string_lossy().into_owned();
        if !self.dir.is_dir() {
            return Ok(GymPhotoCacheStatusDto {
                count: 0,
                total_bytes: 0,
                max_bytes: self.max_bytes,
                cache_dir,
            });
        }
        let entries = fs::read_dir(&self.dir)
            .map_err(|e| format!("EIO: cannot read gym photo cache directory: {e}"))?;
        let mut count: u64 = 0;
        let mut total_bytes: u64 = 0;
        for entry in entries.flatten() {
            let path = entry.path();
            let file_name = entry.file_name().to_string_lossy().into_owned();
            if parse_cache_filename(&file_name).is_none() {
                continue;
            }
            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            if meta.file_type().is_symlink() || !meta.is_file() {
                continue;
            }
            let len = meta.len();
            if len < MIN_PHOTO_BYTES as u64 || len > MAX_PHOTO_BYTES as u64 {
                continue;
            }
            count += 1;
            total_bytes = total_bytes.saturating_add(len);
        }
        Ok(GymPhotoCacheStatusDto {
            count,
            total_bytes,
            max_bytes: self.max_bytes,
            cache_dir,
        })
    }

    /// Deletes all cached files (and leftover temp/corrupt files) inside the cache directory.
    /// Never recurses into subdirectories and never follows symlinks.
    pub fn clear(&self) -> Result<GymPhotoCacheClearDto, String> {
        if !self.dir.is_dir() {
            return Ok(GymPhotoCacheClearDto {
                removed_files: 0,
                freed_bytes: 0,
            });
        }
        let entries = fs::read_dir(&self.dir)
            .map_err(|e| format!("EIO: cannot read gym photo cache directory: {e}"))?;
        let mut removed_files: u64 = 0;
        let mut freed_bytes: u64 = 0;
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            if meta.file_type().is_symlink() {
                let _ = fs::remove_file(&path);
                continue;
            }
            if !meta.is_file() {
                continue;
            }
            let size = meta.len();
            if fs::remove_file(&path).is_ok() {
                let file_name = entry.file_name().to_string_lossy().into_owned();
                if parse_cache_filename(&file_name).is_some() {
                    removed_files += 1;
                    freed_bytes = freed_bytes.saturating_add(size);
                }
            }
        }
        Ok(GymPhotoCacheClearDto {
            removed_files,
            freed_bytes,
        })
    }
}

fn read_bounded(path: &Path, limit: usize) -> std::io::Result<Vec<u8>> {
    let file = File::open(path)?;
    let mut buf = Vec::new();
    file.take(limit as u64).read_to_end(&mut buf)?;
    Ok(buf)
}

async fn download_pinned_photo(validated_url: &str) -> Result<Vec<u8>, String> {
    let url = validate_pinned_photo_url(validated_url)?;
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(DOWNLOAD_TIMEOUT_SECS))
        .build()
        .map_err(|e| format!("EIO: cannot initialize HTTP client: {e}"))?;

    let mut resp = client
        .get(&url)
        .header("Accept", "image/jpeg,image/png,image/webp,image/*;q=0.8")
        .header("User-Agent", "Brulion")
        .send()
        .await
        .map_err(|e| format!("ENET: photo download failed: {}", e.without_url()))?;

    let status = resp.status().as_u16();
    if !(200..300).contains(&status) {
        return Err(format!("ENET: photo server returned HTTP {status}"));
    }
    if let Some(len) = resp.content_length()
        && len > MAX_PHOTO_BYTES as u64
    {
        return Err(format!(
            "EINVAL: photo exceeds {} MiB limit",
            MAX_PHOTO_BYTES / (1024 * 1024)
        ));
    }

    let mut data = Vec::new();
    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|e| format!("ENET: failed reading photo bytes: {}", e.without_url()))?
    {
        if data.len().saturating_add(chunk.len()) > MAX_PHOTO_BYTES {
            return Err(format!(
                "EINVAL: photo exceeds {} MiB limit",
                MAX_PHOTO_BYTES / (1024 * 1024)
            ));
        }
        data.extend_from_slice(&chunk);
    }

    let _format = validate_image_bytes(&data)?;
    Ok(data)
}

/// Tauri-managed runtime holding the device-state exercise photo cache store.
pub struct GymPhotoCacheRuntime {
    store: Arc<Mutex<Option<GymPhotoCacheStore>>>,
}

impl GymPhotoCacheRuntime {
    pub fn new(cache_dir: Option<PathBuf>) -> Self {
        let store = cache_dir.map(|dir| GymPhotoCacheStore::new(dir, DEFAULT_MAX_CACHE_BYTES));
        Self {
            store: Arc::new(Mutex::new(store)),
        }
    }

    /// Grants non-recursive read-only Tauri asset-protocol access strictly to `gym-photos/`.
    pub fn allow_asset_scope<R: Runtime>(&self, app: &AppHandle<R>) -> Result<(), String> {
        let dir = {
            let guard = self.store.lock().unwrap_or_else(|e| e.into_inner());
            guard.as_ref().map(|s| s.dir().to_path_buf())
        };
        let Some(dir) = dir else {
            return Ok(());
        };
        if !dir.is_dir() {
            return Ok(());
        }
        let canonical = canonical_or_self(&dir);
        app.asset_protocol_scope()
            .allow_directory(&canonical, false)
            .map_err(|e| format!("EINVAL: cannot allow gym photo cache assets: {e}"))?;
        if canonical != dir {
            let _ = app.asset_protocol_scope().allow_directory(&dir, false);
        }
        Ok(())
    }

    fn store_snapshot(&self) -> Result<GymPhotoCacheStore, String> {
        let guard = self.store.lock().unwrap_or_else(|e| e.into_inner());
        guard
            .clone()
            .ok_or_else(|| "ENOENT: device-state photo cache directory is unavailable".to_owned())
    }
}

/// Resolves a pinned `free-exercise-db` photo URL from the device-state cache, downloading and
/// caching it when `allow_network` is true (default) and the photo is not yet cached.
#[tauri::command]
pub async fn gym_photo_cache_resolve<R: Runtime>(
    app: AppHandle<R>,
    runtime: State<'_, GymPhotoCacheRuntime>,
    url: String,
    allow_network: Option<bool>,
) -> Result<GymPhotoCacheResolveDto, String> {
    let validated = validate_pinned_photo_url(&url)?;
    let store = runtime.store_snapshot()?;

    // 1. Check the local on-device cache first (never touches network on hit).
    let lookup_store = store.clone();
    let lookup_url = validated.clone();
    let hit = crate::shell::blocking(move || lookup_store.lookup(&lookup_url)).await?;
    if let Some(cached) = hit {
        runtime.allow_asset_scope(&app)?;
        return Ok(GymPhotoCacheResolveDto {
            cached: true,
            file_path: Some(cached.file_path.to_string_lossy().into_owned()),
            from_cache: true,
            size_bytes: cached.size_bytes,
            error: None,
        });
    }

    // 2. Cache miss: respect caller's offline-only probe if `allow_network == Some(false)`.
    if !allow_network.unwrap_or(true) {
        return Ok(GymPhotoCacheResolveDto {
            cached: false,
            file_path: None,
            from_cache: false,
            size_bytes: 0,
            error: None,
        });
    }

    // 3. Download without holding the store mutex, validate bytes, persist atomically, and prune.
    let bytes = match download_pinned_photo(&validated).await {
        Ok(b) => b,
        Err(err) => {
            return Ok(GymPhotoCacheResolveDto {
                cached: false,
                file_path: None,
                from_cache: false,
                size_bytes: 0,
                error: Some(err),
            });
        }
    };

    let save_store = store.clone();
    let save_url = validated.clone();
    let saved = crate::shell::blocking(move || save_store.store(&save_url, &bytes)).await?;
    runtime.allow_asset_scope(&app)?;
    Ok(GymPhotoCacheResolveDto {
        cached: true,
        file_path: Some(saved.file_path.to_string_lossy().into_owned()),
        from_cache: false,
        size_bytes: saved.size_bytes,
        error: None,
    })
}

/// Returns the number of cached exercise photos and bytes stored on this device.
#[tauri::command]
pub async fn gym_photo_cache_status(
    runtime: State<'_, GymPhotoCacheRuntime>,
) -> Result<GymPhotoCacheStatusDto, String> {
    let store = runtime.store_snapshot()?;
    crate::shell::blocking(move || store.status()).await
}

/// Clears all cached exercise photos from the device-state folder.
#[tauri::command]
pub async fn gym_photo_cache_clear(
    runtime: State<'_, GymPhotoCacheRuntime>,
) -> Result<GymPhotoCacheClearDto, String> {
    let store = runtime.store_snapshot()?;
    crate::shell::blocking(move || store.clear()).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use brulion_app_shell::PlatformKind;
    use serde::Deserialize;

    fn sample_jpeg(extra_padding: usize) -> Vec<u8> {
        let mut data = vec![
            0xff, 0xd8, 0xff, 0xe0, 0x00, 0x10, b'J', b'F', b'I', b'F', 0x00, 0x01, 0x01, 0x00,
            0x00, 0x01, 0x00, 0x01, 0x00, 0x00, 0xff, 0xdb, 0x00, 0x04, 0x00, 0x01, 0x02, 0x03,
            0x04, 0x05, 0x06, 0x07,
        ];
        data.resize(data.len() + extra_padding, 0x42);
        data.extend_from_slice(&[0xff, 0xd9]);
        data
    }

    fn sample_png() -> Vec<u8> {
        // Minimal valid 1x1 PNG (67 bytes: signature + IHDR + IDAT + IEND).
        vec![
            0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48,
            0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00,
            0x00, 0x1f, 0x15, 0xc4, 0x89, 0x00, 0x00, 0x00, 0x0a, 0x49, 0x44, 0x41, 0x54, 0x78,
            0x9c, 0x63, 0x00, 0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0d, 0x0a, 0x2d, 0xb4, 0x00,
            0x00, 0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
        ]
    }

    fn squat_url(frame: u8) -> String {
        format!("{PINNED_FREE_EXERCISE_DB_PREFIX}Barbell_Squat/{frame}.jpg")
    }

    #[test]
    fn pinned_prefix_matches_bundled_exercises_json() {
        #[derive(Deserialize)]
        struct RawSource {
            commit: String,
            pictures: String,
        }
        #[derive(Deserialize)]
        struct RawExercise {
            #[serde(default)]
            source: Option<String>,
            #[serde(default)]
            pictures: usize,
        }
        #[derive(Deserialize)]
        struct RawCatalog {
            source: RawSource,
            exercises: Vec<RawExercise>,
        }

        let gym = brulion_extensions::builtin::builtin_extension("silownia");
        let json = gym
            .data
            .get("exercises")
            .and_then(|d| d.embedded_text())
            .expect("bundled exercises.json");
        let parsed: RawCatalog = serde_json::from_str(&json).expect("valid exercises.json");
        assert_eq!(parsed.source.commit, PINNED_FREE_EXERCISE_DB_COMMIT);
        assert_eq!(parsed.source.pictures, PINNED_FREE_EXERCISE_DB_PREFIX);

        let mut checked = 0usize;
        for ex in &parsed.exercises {
            if let Some(src) = ex.source.as_deref() {
                for i in 0..ex.pictures {
                    let url = format!("{}{src}/{i}.jpg", parsed.source.pictures);
                    validate_pinned_photo_url(&url)
                        .unwrap_or_else(|e| panic!("bundled catalog URL rejected: {url}: {e}"));
                    checked += 1;
                }
            }
        }
        assert!(
            checked > 1000,
            "expected >1000 bundled catalog photos, got {checked}"
        );
    }

    #[test]
    fn pinned_url_check_rejects_arbitrary_urls_and_path_traversal() {
        assert_eq!(
            validate_pinned_photo_url(&squat_url(0)).expect("valid start frame"),
            squat_url(0)
        );
        assert_eq!(
            validate_pinned_photo_url(&format!("{PINNED_FREE_EXERCISE_DB_PREFIX}3_4_Sit-Up/1.jpg"))
                .expect("valid hyphenated folder"),
            format!("{PINNED_FREE_EXERCISE_DB_PREFIX}3_4_Sit-Up/1.jpg")
        );
        assert_eq!(
            validate_pinned_photo_url(&format!(
                "{PINNED_FREE_EXERCISE_DB_PREFIX}Barbell_Bench_Press_-_Medium_Grip/0.jpg"
            ))
            .expect("valid bench press"),
            format!("{PINNED_FREE_EXERCISE_DB_PREFIX}Barbell_Bench_Press_-_Medium_Grip/0.jpg")
        );

        let bad_urls = [
            "",
            "   ",
            // Wrong scheme
            "http://raw.githubusercontent.com/yuhonas/free-exercise-db/f00c92c7dcf1216a928a52c3706c7ce8e2f71ed5/exercises/Barbell_Squat/0.jpg",
            "file:///etc/passwd",
            "javascript:alert(1)",
            "data:image/jpeg;base64,/9j/4AAQ",
            // Wrong host / repo / branch / commit
            "https://example.com/yuhonas/free-exercise-db/f00c92c7dcf1216a928a52c3706c7ce8e2f71ed5/exercises/Barbell_Squat/0.jpg",
            "https://raw.githubusercontent.com/attacker/free-exercise-db/f00c92c7dcf1216a928a52c3706c7ce8e2f71ed5/exercises/Barbell_Squat/0.jpg",
            "https://raw.githubusercontent.com/yuhonas/free-exercise-db/main/exercises/Barbell_Squat/0.jpg",
            "https://raw.githubusercontent.com/yuhonas/free-exercise-db/0000000000000000000000000000000000000000/exercises/Barbell_Squat/0.jpg",
            // Path traversal & encoded separators
            &format!("{PINNED_FREE_EXERCISE_DB_PREFIX}../0.jpg"),
            &format!("{PINNED_FREE_EXERCISE_DB_PREFIX}Barbell_Squat/../../etc/passwd"),
            &format!("{PINNED_FREE_EXERCISE_DB_PREFIX}..%2FBarbell_Squat/0.jpg"),
            &format!("{PINNED_FREE_EXERCISE_DB_PREFIX}Barbell_Squat/0.jpg?raw=1"),
            &format!("{PINNED_FREE_EXERCISE_DB_PREFIX}Barbell_Squat/0.jpg#frag"),
            &format!("{PINNED_FREE_EXERCISE_DB_PREFIX}Barbell_Squat\\0.jpg"),
            &format!("{PINNED_FREE_EXERCISE_DB_PREFIX}a/b/0.jpg"),
            &format!("{PINNED_FREE_EXERCISE_DB_PREFIX}/0.jpg"),
            // Bad frame file / index
            &format!("{PINNED_FREE_EXERCISE_DB_PREFIX}Barbell_Squat/8.jpg"),
            &format!("{PINNED_FREE_EXERCISE_DB_PREFIX}Barbell_Squat/00.jpg"),
            &format!("{PINNED_FREE_EXERCISE_DB_PREFIX}Barbell_Squat/0.png"),
            &format!("{PINNED_FREE_EXERCISE_DB_PREFIX}Barbell_Squat/0.svg"),
            &format!("{PINNED_FREE_EXERCISE_DB_PREFIX}Barbell_Squat/0.jpg\0"),
            &format!("{PINNED_FREE_EXERCISE_DB_PREFIX}Barbell Squat/0.jpg"),
        ];
        for bad in bad_urls {
            assert!(
                validate_pinned_photo_url(bad).is_err(),
                "expected URL to be rejected: {bad:?}"
            );
        }
    }

    #[test]
    fn store_and_lookup_valid_images_and_reject_corrupt_or_oversized() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let store = GymPhotoCacheStore::new(tmp.path().join("gym-photos"), DEFAULT_MAX_CACHE_BYTES);

        let url0 = squat_url(0);
        let url1 = squat_url(1);
        let jpeg = sample_jpeg(64);
        let png = sample_png();

        assert!(store.lookup(&url0).expect("lookup miss").is_none());

        let saved0 = store.store(&url0, &jpeg).expect("store jpeg");
        assert!(saved0.file_path.is_file());
        assert_eq!(saved0.size_bytes, jpeg.len() as u64);
        assert!(
            saved0
                .file_path
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n == format!("{}.jpg", cache_key_for_url(&url0)))
        );

        let hit0 = store.lookup(&url0).expect("lookup hit").expect("present");
        assert_eq!(hit0.file_path, saved0.file_path);
        assert_eq!(hit0.size_bytes, jpeg.len() as u64);

        let saved1 = store.store(&url1, &png).expect("store png");
        assert_eq!(saved1.size_bytes, png.len() as u64);

        // Reject HTML error page, SVG, truncated JPEG, truncated PNG, and oversized bytes.
        assert!(
            store
                .store(&url0, b"<html><body>404 Not Found</body></html>")
                .is_err()
        );
        assert!(
            store
                .store(
                    &url0,
                    b"<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"10\" height=\"10\"></svg>"
                )
                .is_err()
        );
        // Truncated JPEG without EOI marker 0xff 0xd9
        let mut truncated_jpg = sample_jpeg(16);
        truncated_jpg.truncate(truncated_jpg.len() - 2);
        assert!(store.store(&url0, &truncated_jpg).is_err());
        // Truncated PNG without IEND
        let mut truncated_png = sample_png();
        truncated_png.truncate(truncated_png.len() - 12);
        assert!(store.store(&url0, &truncated_png).is_err());
        // Oversized payload (> MAX_PHOTO_BYTES)
        let mut oversized = sample_jpeg(MAX_PHOTO_BYTES);
        oversized.push(0xff);
        oversized.push(0xd9);
        assert!(store.store(&url0, &oversized).is_err());
    }

    #[test]
    fn corrupt_oversized_and_symlink_files_on_disk_are_ignored_and_removed() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let cache_dir = tmp.path().join("gym-photos");
        fs::create_dir_all(&cache_dir).expect("cache dir");
        let store = GymPhotoCacheStore::new(cache_dir.clone(), DEFAULT_MAX_CACHE_BYTES);

        // 1. Corrupt text file pretending to be a cached JPEG.
        let url_corrupt = squat_url(0);
        let corrupt_path = cache_dir.join(format!("{}.jpg", cache_key_for_url(&url_corrupt)));
        fs::write(&corrupt_path, b"this is definitely not an image payload!!").expect("write");
        assert!(store.lookup(&url_corrupt).expect("lookup").is_none());
        assert!(!corrupt_path.exists(), "corrupt file should be removed");

        // 2. Truncated JPEG on disk (magic header present, missing EOI).
        let url_trunc = squat_url(1);
        let trunc_path = cache_dir.join(format!("{}.jpg", cache_key_for_url(&url_trunc)));
        let mut trunc = sample_jpeg(16);
        trunc.truncate(trunc.len() - 2);
        fs::write(&trunc_path, &trunc).expect("write");
        assert!(store.lookup(&url_trunc).expect("lookup").is_none());
        assert!(!trunc_path.exists(), "truncated file should be removed");

        // 3. Symlink pointing outside the cache dir is never followed and is unlinked safely.
        #[cfg(unix)]
        {
            let secret = tmp.path().join("secret.jpg");
            fs::write(&secret, sample_jpeg(32)).expect("write external file");
            let url_link = squat_url(2);
            let link_path = cache_dir.join(format!("{}.jpg", cache_key_for_url(&url_link)));
            std::os::unix::fs::symlink(&secret, &link_path).expect("symlink");
            assert!(store.lookup(&url_link).expect("lookup").is_none());
            assert!(!link_path.exists(), "symlink entry should be unlinked");
            assert!(secret.is_file(), "external target must stay untouched");
        }
    }

    #[test]
    fn size_cap_and_lru_eviction_drop_least_recently_used_first() {
        let tmp = tempfile::tempdir().expect("tempdir");
        // Each photo is exactly 100 bytes; cap allows 2 photos (250 bytes) so storing a 3rd evicts 1.
        let photo = sample_jpeg(66);
        assert_eq!(photo.len(), 100);
        let store = GymPhotoCacheStore::new(tmp.path().join("gym-photos"), 250)
            .with_touch_interval(Duration::from_secs(1));

        let t0 = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let u0 = squat_url(0);
        let u1 = squat_url(1);
        let u2 = squat_url(2);

        store.store_at(&u0, &photo, t0).expect("store u0");
        store
            .store_at(&u1, &photo, t0 + Duration::from_secs(100))
            .expect("store u1");

        // Touch u0 at t0+200s so u1 becomes the least-recently-used entry.
        assert!(
            store
                .lookup_at(&u0, t0 + Duration::from_secs(200))
                .expect("lookup u0")
                .is_some()
        );

        // Storing u2 at t0+300s exceeds the 250-byte cap -> u1 must be evicted, u0 and u2 kept.
        store
            .store_at(&u2, &photo, t0 + Duration::from_secs(300))
            .expect("store u2");

        let status = store.status().expect("status");
        assert_eq!(status.count, 2);
        assert_eq!(status.total_bytes, 200);
        assert!(
            store
                .lookup_at(&u1, t0 + Duration::from_secs(400))
                .expect("lookup u1")
                .is_none(),
            "least-recently-used u1 must be evicted"
        );
        assert!(
            store
                .lookup_at(&u0, t0 + Duration::from_secs(400))
                .expect("lookup u0")
                .is_some(),
            "recently touched u0 must remain cached"
        );
        assert!(
            store
                .lookup_at(&u2, t0 + Duration::from_secs(400))
                .expect("lookup u2")
                .is_some(),
            "newly stored u2 must remain cached"
        );

        // Reject a single photo that exceeds the configured cache cap itself.
        let huge_for_cap = sample_jpeg(300);
        assert!(
            store
                .store_at(&squat_url(3), &huge_for_cap, t0 + Duration::from_secs(500))
                .is_err()
        );
    }

    #[test]
    fn clear_removes_all_cached_photos_and_reports_freed_bytes() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let store = GymPhotoCacheStore::new(tmp.path().join("gym-photos"), DEFAULT_MAX_CACHE_BYTES);
        let p0 = sample_jpeg(100);
        let p1 = sample_png();

        store.store(&squat_url(0), &p0).expect("store 0");
        store.store(&squat_url(1), &p1).expect("store 1");

        let before = store.status().expect("status before");
        assert_eq!(before.count, 2);
        assert_eq!(before.total_bytes, (p0.len() + p1.len()) as u64);

        let cleared = store.clear().expect("clear");
        assert_eq!(cleared.removed_files, 2);
        assert_eq!(cleared.freed_bytes, (p0.len() + p1.len()) as u64);

        let after = store.status().expect("status after");
        assert_eq!(after.count, 0);
        assert_eq!(after.total_bytes, 0);
        assert!(
            store
                .lookup(&squat_url(0))
                .expect("lookup after clear")
                .is_none()
        );
    }

    #[test]
    fn device_state_dir_resolution_keeps_desktop_and_android_outside_notebook() {
        let desktop_cfg = crate::backend::device_state_config_for_platform(
            PlatformKind::Linux,
            "/home/ala/.local/share/Brulion/Brulion",
            None,
        );
        assert_eq!(
            cache_dir_for_device_state(desktop_cfg.as_ref(), None),
            Some(PathBuf::from(
                "/home/ala/.local/share/Brulion/Brulion/vaults/gym-photos"
            ))
        );

        let android_cfg = crate::backend::device_state_config_for_platform(
            PlatformKind::Android,
            "/ignored/desktop/path",
            Some(Path::new("/data/user/0/io.github.januszbit.brulion")),
        );
        assert_eq!(
            cache_dir_for_device_state(android_cfg.as_ref(), None),
            Some(PathBuf::from(
                "/data/user/0/io.github.januszbit.brulion/vaults/gym-photos"
            ))
        );

        // Fallback when platform has no device_state_config (e.g. iOS).
        assert_eq!(
            cache_dir_for_device_state(None, Some(Path::new("/tmp/brulion-cache"))),
            Some(PathBuf::from("/tmp/brulion-cache/gym-photos"))
        );
    }

    #[test]
    fn asset_protocol_scope_allows_cached_photo_and_blocks_sibling_vault_state() {
        let tmp = tempfile::tempdir().expect("tempdir");
        // Include a leading-dot ancestor segment (`.local`), matching real Linux XDG_DATA_HOME.
        let vaults = tmp.path().join(".local/share/Brulion/Brulion/vaults");
        let cache_dir = vaults.join(CACHE_SUBDIR_NAME);
        let sibling_state = vaults.join("deadbeef12345678");
        fs::create_dir_all(&sibling_state).expect("sibling state dir");
        let applock = sibling_state.join("applock.json");
        fs::write(&applock, b"{}").expect("applock");

        let store = GymPhotoCacheStore::new(cache_dir.clone(), DEFAULT_MAX_CACHE_BYTES);
        let saved = store
            .store(&squat_url(0), &sample_jpeg(48))
            .expect("store photo");

        let runtime = GymPhotoCacheRuntime::new(Some(cache_dir));
        let app = tauri::test::mock_app();
        runtime
            .allow_asset_scope(app.handle())
            .expect("allow gym photo cache scope");

        assert!(
            app.asset_protocol_scope().is_allowed(&saved.file_path),
            "cached photo inside .local/.../vaults/gym-photos must be readable via asset protocol"
        );
        assert!(
            !app.asset_protocol_scope()
                .is_allowed(canonical_or_self(&applock)),
            "sibling notebook device state (applock.json) must NEVER be readable via asset protocol"
        );
    }
}
