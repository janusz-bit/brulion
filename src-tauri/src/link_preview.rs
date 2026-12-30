//! SSRF-guarded, device-local rich link preview fetcher and cache (OpenGraph / oEmbed).
//!
//! Fetches metadata for standalone external web bookmark URLs exclusively from Rust so the WebView
//! never sends cookies, referrers, or arbitrary requests to third-party or private-network hosts.
//!
//! Security invariants:
//! * Refuses unconditionally while App Lock is active (`locked`) and refuses locked encrypted
//!   (`.mdenc`) notes (`note_locked`).
//! * Refuses automatic fetches (`is_auto == true`) unless the device-local `autoLoadLinkPreviews`
//!   setting is enabled.
//! * Strictly allows public `http://` / `https://` URLs with no userinfo or control chars; blocks
//!   loopback, RFC1918, link-local, CGNAT, ULA, `.local`, `.internal`, and obfuscated IPs via
//!   [`brulion_webpicture::validate_public_preview_url`] and
//!   [`crate::media_semantic::verify_resolved_host_is_public`] on the initial URL, every redirect
//!   hop (up to [`MAX_REDIRECTS`]), any secondary oEmbed endpoint, and any optional thumbnail image.
//! * Drives [`brulion_webpicture::LinkPreviewFetcher`] directly: zero `Cookie`, `Referer`, or
//!   `Authorization` headers (and `tauri-plugin-http` is built without `cookies`), strict
//!   `Content-Type` allowlists, strict HTML (512 KiB) / oEmbed (64 KiB) / thumbnail (2 MiB) byte
//!   caps enforced on `Content-Length`, streaming chunks, and final payload length, and bounded
//!   pure-Rust metadata parsing with zero script execution (oEmbed `html` is ignored).
//! * Stores metadata JSON and validated raster thumbnails (never SVG) strictly in the device-local
//!   state directory (`<app data>/vaults/link-previews`, never inside the synced notebook folder;
//!   excluded from Android Auto Backup and device-to-device transfer under
//!   `<exclude domain="root" path="vaults" />`), with symlink refusal, atomic writes, TTL expiry,
//!   and bounded LRU eviction.

#![forbid(unsafe_code)]

use std::collections::VecDeque;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use brulion_app_shell::DeviceStateConfig;
use brulion_webpicture::{
    DEFAULT_PREVIEW_CACHE_BYTES, DEFAULT_PREVIEW_CACHE_ENTRIES, DEFAULT_PREVIEW_TIMEOUT_MS,
    DEFAULT_PREVIEW_TTL_SECS, Finished, LinkPreview, LinkPreviewCache, LinkPreviewError,
    LinkPreviewEvent, LinkPreviewFetcher, MAX_REDIRECTS, NetworkError, PictureHttp, PictureRequest,
    StdCacheFs, Url, is_private_host, link_preview_error_name, preview_cache_key, redirect_allowed,
    sniff_format, validate_public_preview_url, web_url,
};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, Runtime, State};
use tauri_plugin_http::reqwest;

use crate::backend::AppBackend;
use crate::media_semantic::verify_resolved_host_is_public;
use crate::paths::TEMP_PREFIX;

/// Subdirectory inside `<app data>/vaults/` storing cached link previews on this device.
pub const CACHE_SUBDIR_NAME: &str = "link-previews";

/// Subdirectory inside [`CACHE_SUBDIR_NAME`] storing validated raster thumbnail images.
const THUMBS_SUBDIR_NAME: &str = "thumbs";

/// Maximum size accepted for an optional link preview thumbnail image (2 MiB).
pub const MAX_THUMBNAIL_BYTES: usize = 2 * 1024 * 1024;

/// Maximum combined size of cached thumbnail images on disk (32 MiB).
pub const DEFAULT_MAX_THUMBS_CACHE_BYTES: u64 = 32 * 1024 * 1024;

/// Raster image formats permitted for cached thumbnails (never SVG or HTML).
const ALLOWED_THUMB_FORMATS: &[&str] = &["jpg", "png", "webp", "gif", "avif"];

static THUMB_TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// Result of resolving or fetching rich link preview metadata for a standalone web bookmark URL.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LinkPreviewFetchDto {
    /// Whether preview metadata is available.
    pub ok: bool,
    /// True when served from the device-local cache without a network request.
    pub from_cache: bool,
    /// Normalized or canonical public `http(s)` URL.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// Extracted page title.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Extracted page description.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Extracted publisher or site name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub site_name: Option<String>,
    /// Validated public `http(s)` thumbnail URL from metadata (never loaded directly by WebView).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image_url: Option<String>,
    /// Canonical filesystem path of the SSRF-guarded cached raster thumbnail (pass to `convertFileSrc`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thumbnail_path: Option<String>,
    /// Machine-readable error code when `ok == false`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_code: Option<String>,
    /// Diagnostic reason when `ok == false`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Summary of the device-local link preview cache for Settings.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LinkPreviewCacheStatusDto {
    pub count: u64,
    pub total_bytes: u64,
    pub max_bytes: u64,
    pub cache_dir: String,
}

/// Result of clearing the device-local link preview cache.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LinkPreviewCacheClearDto {
    pub removed_files: u64,
    pub freed_bytes: u64,
}

/// Enforces App Lock, locked encrypted (`.mdenc`) note, and device-local opt-in guards before any
/// cache lookup or network request.
pub(crate) fn guard_preview_access(
    app_locked: bool,
    page_is_locked_encrypted: bool,
    is_auto: bool,
    auto_load_enabled: bool,
) -> Result<(), String> {
    if app_locked {
        return Err("locked: Application is locked; link previews are unavailable".to_owned());
    }
    if page_is_locked_encrypted {
        return Err(
            "note_locked: Encrypted note is locked; link previews are unavailable".to_owned(),
        );
    }
    if is_auto && !auto_load_enabled {
        return Err("disabled: Automatic link preview loading is turned off".to_owned());
    }
    Ok(())
}

/// Returns `true` if a header name would leak session cookies, referrers, or credentials.
pub(crate) fn is_forbidden_privacy_header(name: &str) -> bool {
    matches!(
        name.trim().to_ascii_lowercase().as_str(),
        "cookie" | "cookie2" | "referer" | "referrer" | "authorization" | "proxy-authorization"
    )
}

/// Filters outbound request headers so cookies, referrers, and authorization headers are never sent.
pub(crate) fn sanitize_request_headers<'a>(
    headers: &'a [(&'static str, &'static str)],
) -> Vec<(&'a str, &'a str)> {
    headers
        .iter()
        .copied()
        .filter(|(name, _)| !is_forbidden_privacy_header(name))
        .collect()
}

/// Maps a [`LinkPreviewError`] to a stable machine-readable code for the frontend.
fn error_code_for(error: LinkPreviewError) -> &'static str {
    match error {
        LinkPreviewError::InvalidUrl => "invalid_url",
        LinkPreviewError::Network => "network",
        LinkPreviewError::Redirect => "redirect",
        LinkPreviewError::Timeout => "timeout",
        LinkPreviewError::Http => "http",
        LinkPreviewError::TooLarge => "too_large",
        LinkPreviewError::UnsupportedContentType => "unsupported_content_type",
        LinkPreviewError::NoMetadata => "no_metadata",
    }
}

/// Resolves the device-local link preview cache directory:
/// `<device state app_data_dir>/vaults/link-previews`, falling back to
/// `<fallback_base>/link-previews`. Never inside a synced notebook folder.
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

fn unix_now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|d| i64::try_from(d.as_secs()).ok())
        .unwrap_or(0)
}

fn canonical_or_self(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

fn is_symlink(path: &Path) -> bool {
    fs::symlink_metadata(path)
        .map(|m| m.file_type().is_symlink())
        .unwrap_or(false)
}

fn is_metadata_filename(name: &str) -> bool {
    let Some(stem) = name.strip_suffix(".json") else {
        return false;
    };
    stem.len() == 64 && stem.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn parse_thumb_filename(name: &str) -> Option<(&str, &str)> {
    let (stem, ext) = name.split_once('.')?;
    if stem.len() != 64 || !stem.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
        return None;
    }
    if !ALLOWED_THUMB_FORMATS.contains(&ext) {
        return None;
    }
    Some((stem, ext))
}

fn ensure_private_dir(dir: &Path) -> Result<PathBuf, String> {
    let dir_str = dir.to_string_lossy().replace('\\', "/");
    brulion_notebook::keep_device_state_private(&dir_str);
    fs::create_dir_all(dir)
        .map_err(|e| format!("EIO: cannot create link preview cache directory: {e}"))?;
    Ok(canonical_or_self(dir))
}

fn write_atomic_private(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| "EINVAL: cache path has no parent directory".to_owned())?;
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| "EINVAL: invalid cache filename".to_owned())?;
    if is_symlink(path) {
        return Err("EPERM: refusing to overwrite symlink in link preview cache".to_owned());
    }
    let seq = THUMB_TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = parent.join(format!(
        "{TEMP_PREFIX}lp.{}.{}.{}",
        std::process::id(),
        seq,
        name
    ));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp)
        .map_err(|e| format!("EIO: cannot create temporary thumbnail file: {e}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = file.set_permissions(fs::Permissions::from_mode(0o600));
    }
    if let Err(err) = file.write_all(bytes).and_then(|()| file.sync_all()) {
        drop(file);
        let _ = fs::remove_file(&tmp);
        return Err(format!("EIO: cannot write cached thumbnail: {err}"));
    }
    drop(file);
    if let Err(err) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("EIO: cannot commit cached thumbnail: {err}"));
    }
    Ok(())
}

/// Validates downloaded thumbnail bytes as a bounded raster image (never SVG/HTML).
fn validate_thumbnail_bytes(data: &[u8]) -> Result<&'static str, String> {
    if data.is_empty() || data.len() > MAX_THUMBNAIL_BYTES {
        return Err("Thumbnail exceeds allowed size".to_owned());
    }
    let fmt = sniff_format(data);
    if !ALLOWED_THUMB_FORMATS.contains(&fmt) {
        return Err("Thumbnail is not a supported raster image format".to_owned());
    }
    Ok(fmt)
}

#[derive(Debug, Clone)]
struct LinkPreviewCacheStore {
    root_dir: PathBuf,
    thumbs_dir: PathBuf,
    max_bytes: i64,
    max_entries: usize,
    ttl_secs: i64,
}

impl LinkPreviewCacheStore {
    fn new(root_dir: PathBuf) -> Self {
        let thumbs_dir = root_dir.join(THUMBS_SUBDIR_NAME);
        Self {
            root_dir,
            thumbs_dir,
            max_bytes: DEFAULT_PREVIEW_CACHE_BYTES,
            max_entries: DEFAULT_PREVIEW_CACHE_ENTRIES,
            ttl_secs: DEFAULT_PREVIEW_TTL_SECS,
        }
    }

    fn open_cache(&self) -> LinkPreviewCache<StdCacheFs> {
        let mut cache = LinkPreviewCache::new(
            StdCacheFs::new(),
            &self.root_dir.to_string_lossy().replace('\\', "/"),
        );
        cache.set_max_bytes(self.max_bytes);
        cache.set_max_entries(self.max_entries);
        cache.set_ttl_secs(self.ttl_secs);
        cache
    }

    fn lookup_metadata(&self, url: &Url, now: i64) -> Option<LinkPreview> {
        if !self.root_dir.is_dir() {
            return None;
        }
        let mut cache = self.open_cache();
        cache.lookup(url, now)
    }

    fn store_metadata(&self, url: &Url, preview: &LinkPreview, now: i64) -> Result<(), String> {
        let _ = ensure_private_dir(&self.root_dir)?;
        let mut cache = self.open_cache();
        cache
            .store(url, preview, now)
            .map(|_| ())
            .ok_or_else(|| "EIO: failed to store link preview metadata".to_owned())
    }

    fn lookup_thumbnail(&self, image_url: &Url) -> Option<PathBuf> {
        if !self.thumbs_dir.is_dir() {
            return None;
        }
        let key = preview_cache_key(image_url);
        for ext in ALLOWED_THUMB_FORMATS {
            let candidate = self.thumbs_dir.join(format!("{key}.{ext}"));
            if is_symlink(&candidate) {
                let _ = fs::remove_file(&candidate);
                continue;
            }
            if let Ok(meta) = fs::metadata(&candidate)
                && meta.is_file()
                && meta.len() > 0
                && meta.len() <= MAX_THUMBNAIL_BYTES as u64
            {
                if let Ok(file) = OpenOptions::new().write(true).open(&candidate) {
                    let _ = file.set_modified(SystemTime::now());
                }
                return Some(canonical_or_self(&candidate));
            }
        }
        None
    }

    fn store_thumbnail(&self, image_url: &Url, bytes: &[u8]) -> Result<PathBuf, String> {
        let ext = validate_thumbnail_bytes(bytes)?;
        let thumbs_dir = ensure_private_dir(&self.thumbs_dir)?;
        let key = preview_cache_key(image_url);
        let dest = thumbs_dir.join(format!("{key}.{ext}"));
        write_atomic_private(&dest, bytes)?;
        self.prune_thumbnails(DEFAULT_MAX_THUMBS_CACHE_BYTES);
        Ok(canonical_or_self(&dest))
    }

    fn prune_thumbnails(&self, max_bytes: u64) {
        let Ok(entries) = fs::read_dir(&self.thumbs_dir) else {
            return;
        };
        let mut files: Vec<(SystemTime, PathBuf, u64)> = Vec::new();
        let mut total: u64 = 0;
        for entry in entries.flatten() {
            let path = entry.path();
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if parse_thumb_filename(name).is_none() {
                continue;
            }
            if is_symlink(&path) {
                let _ = fs::remove_file(&path);
                continue;
            }
            let Ok(meta) = fs::metadata(&path) else {
                continue;
            };
            if !meta.is_file() {
                continue;
            }
            let mtime = meta.modified().unwrap_or(UNIX_EPOCH);
            let len = meta.len();
            total = total.saturating_add(len);
            files.push((mtime, path, len));
        }
        if total <= max_bytes {
            return;
        }
        files.sort_by_key(|(mtime, _, _)| *mtime);
        for (_, path, len) in files {
            if total <= max_bytes {
                break;
            }
            if fs::remove_file(&path).is_ok() {
                total = total.saturating_sub(len);
            }
        }
    }

    fn status(&self) -> Result<LinkPreviewCacheStatusDto, String> {
        let mut count: u64 = 0;
        let mut total_bytes: u64 = 0;
        if self.root_dir.is_dir()
            && let Ok(entries) = fs::read_dir(&self.root_dir)
        {
            for entry in entries.flatten() {
                let path = entry.path();
                if is_symlink(&path) {
                    continue;
                }
                let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                    continue;
                };
                if is_metadata_filename(name)
                    && let Ok(meta) = fs::metadata(&path)
                    && meta.is_file()
                {
                    count = count.saturating_add(1);
                    total_bytes = total_bytes.saturating_add(meta.len());
                }
            }
        }
        if self.thumbs_dir.is_dir()
            && let Ok(entries) = fs::read_dir(&self.thumbs_dir)
        {
            for entry in entries.flatten() {
                let path = entry.path();
                if is_symlink(&path) {
                    continue;
                }
                let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                    continue;
                };
                if parse_thumb_filename(name).is_some()
                    && let Ok(meta) = fs::metadata(&path)
                    && meta.is_file()
                {
                    count = count.saturating_add(1);
                    total_bytes = total_bytes.saturating_add(meta.len());
                }
            }
        }
        let max_bytes = u64::try_from(self.max_bytes)
            .unwrap_or(0)
            .saturating_add(DEFAULT_MAX_THUMBS_CACHE_BYTES);
        Ok(LinkPreviewCacheStatusDto {
            count,
            total_bytes,
            max_bytes,
            cache_dir: self.root_dir.to_string_lossy().into_owned(),
        })
    }

    fn clear(&self) -> Result<LinkPreviewCacheClearDto, String> {
        let mut removed_files: u64 = 0;
        let mut freed_bytes: u64 = 0;
        if self.root_dir.is_dir() {
            let mut cache = self.open_cache();
            if let Ok(entries) = fs::read_dir(&self.root_dir) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    if is_symlink(&path) {
                        continue;
                    }
                    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                        continue;
                    };
                    if is_metadata_filename(name)
                        && let Ok(meta) = fs::metadata(&path)
                        && meta.is_file()
                    {
                        freed_bytes = freed_bytes.saturating_add(meta.len());
                    }
                }
            }
            removed_files = removed_files.saturating_add(cache.clear() as u64);
        }
        if self.thumbs_dir.is_dir()
            && let Ok(entries) = fs::read_dir(&self.thumbs_dir)
        {
            for entry in entries.flatten() {
                let path = entry.path();
                if is_symlink(&path) {
                    continue;
                }
                let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                    continue;
                };
                if parse_thumb_filename(name).is_none() {
                    continue;
                }
                let size = fs::metadata(&path)
                    .ok()
                    .filter(|m| m.is_file())
                    .map_or(0, |m| m.len());
                if fs::remove_file(&path).is_ok() {
                    removed_files = removed_files.saturating_add(1);
                    freed_bytes = freed_bytes.saturating_add(size);
                }
            }
        }
        Ok(LinkPreviewCacheClearDto {
            removed_files,
            freed_bytes,
        })
    }
}

/// Shared Tauri managed runtime for the device-local link preview cache.
#[derive(Clone, Default)]
pub struct LinkPreviewCacheRuntime {
    store: Arc<Mutex<Option<LinkPreviewCacheStore>>>,
}

impl LinkPreviewCacheRuntime {
    pub fn new(cache_dir: Option<PathBuf>) -> Self {
        let store = cache_dir.map(LinkPreviewCacheStore::new);
        Self {
            store: Arc::new(Mutex::new(store)),
        }
    }

    /// Grants non-recursive read-only Tauri asset-protocol access strictly to
    /// `link-previews/thumbs/`.
    pub fn allow_asset_scope<R: Runtime>(&self, app: &AppHandle<R>) -> Result<(), String> {
        let dir = {
            let guard = self.store.lock().unwrap_or_else(|e| e.into_inner());
            guard.as_ref().map(|s| s.thumbs_dir.clone())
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
            .map_err(|e| format!("EINVAL: cannot allow link preview thumbnail assets: {e}"))?;
        if canonical != dir {
            let _ = app.asset_protocol_scope().allow_directory(&dir, false);
        }
        Ok(())
    }

    fn store_snapshot(&self) -> Result<LinkPreviewCacheStore, String> {
        let guard = self.store.lock().unwrap_or_else(|e| e.into_inner());
        guard
            .clone()
            .ok_or_else(|| "ENOENT: device-local link preview cache is unavailable".to_owned())
    }
}

struct CaptureHttp {
    next_id: u64,
    pending: VecDeque<(u64, PictureRequest)>,
    aborted: Vec<u64>,
}

impl CaptureHttp {
    fn new() -> Self {
        Self {
            next_id: 1,
            pending: VecDeque::new(),
            aborted: Vec::new(),
        }
    }
}

impl PictureHttp for CaptureHttp {
    fn start(&mut self, request: &PictureRequest) -> u64 {
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        self.pending.push_back((id, request.clone()));
        id
    }

    fn abort(&mut self, id: u64) {
        if !self.aborted.contains(&id) {
            self.aborted.push(id);
        }
    }
}

fn build_http_client(timeout_ms: u64) -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_millis(timeout_ms))
        .build()
        .map_err(|e| format!("Cannot initialize HTTP client: {e}"))
}

async fn execute_single_request_with_ssrf(
    client: &reqwest::Client,
    fetcher: &mut LinkPreviewFetcher,
    http: &mut CaptureHttp,
    id: u64,
    request: &PictureRequest,
) -> Finished {
    let mut current_str = request.url.to_encoded();
    let max_hops = request.max_redirects;

    for _hop in 0..=max_hops {
        let Ok(req_url) = reqwest::Url::parse(&current_str) else {
            return Finished {
                error: NetworkError::Other,
                status: 0,
                data: Vec::new(),
                content_type: String::new(),
                error_string: "invalid request URL".to_owned(),
            };
        };

        let url_for_dns = req_url.clone();
        let dns_check = tauri::async_runtime::spawn_blocking(move || {
            verify_resolved_host_is_public(&url_for_dns)
        })
        .await;
        match dns_check {
            Ok(Ok(())) => {}
            Ok(Err(detail)) => {
                return Finished {
                    error: NetworkError::InsecureRedirect,
                    status: 0,
                    data: Vec::new(),
                    content_type: String::new(),
                    error_string: detail,
                };
            }
            Err(err) => {
                return Finished {
                    error: NetworkError::Other,
                    status: 0,
                    data: Vec::new(),
                    content_type: String::new(),
                    error_string: format!("DNS check task failed: {err}"),
                };
            }
        }

        let mut builder = client.get(req_url.clone());
        for (name, value) in sanitize_request_headers(&request.headers) {
            builder = builder.header(name, value);
        }

        let mut resp = match builder.send().await {
            Ok(r) => r,
            Err(e) => {
                let net_err = if e.is_timeout() {
                    NetworkError::Timeout
                } else {
                    NetworkError::Other
                };
                return Finished {
                    error: net_err,
                    status: 0,
                    data: Vec::new(),
                    content_type: String::new(),
                    error_string: e.without_url().to_string(),
                };
            }
        };

        let status = resp.status().as_u16();
        if matches!(status, 301 | 302 | 303 | 307 | 308) {
            let Some(location) = resp
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|v| v.to_str().ok())
            else {
                return Finished {
                    error: NetworkError::InsecureRedirect,
                    status: status as i32,
                    data: Vec::new(),
                    content_type: String::new(),
                    error_string: "redirect missing Location header".to_owned(),
                };
            };
            let Ok(joined) = req_url.join(location) else {
                return Finished {
                    error: NetworkError::InsecureRedirect,
                    status: status as i32,
                    data: Vec::new(),
                    content_type: String::new(),
                    error_string: "invalid redirect target URL".to_owned(),
                };
            };
            let Some(next_qurl) = web_url(joined.as_str()) else {
                return Finished {
                    error: NetworkError::InsecureRedirect,
                    status: status as i32,
                    data: Vec::new(),
                    content_type: String::new(),
                    error_string: "redirect target is not a valid http(s) URL".to_owned(),
                };
            };
            if !fetcher.on_redirected(http, id, &next_qurl) {
                return Finished {
                    error: NetworkError::InsecureRedirect,
                    status: status as i32,
                    data: Vec::new(),
                    content_type: String::new(),
                    error_string: "redirect refused".to_owned(),
                };
            }
            current_str = next_qurl.to_encoded();
            continue;
        }

        let content_type = resp
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_owned();

        if !(200..300).contains(&status) {
            return Finished {
                error: NetworkError::Other,
                status: status as i32,
                data: Vec::new(),
                content_type,
                error_string: format!("HTTP {status}"),
            };
        }

        if let Some(len) = resp.content_length() {
            fetcher.on_content_length(http, id, i64::try_from(len).unwrap_or(i64::MAX));
            if http.aborted.contains(&id) {
                return Finished {
                    error: NetworkError::OperationCanceled,
                    status: status as i32,
                    data: Vec::new(),
                    content_type,
                    error_string: "response exceeded maximum size".to_owned(),
                };
            }
        }

        let mut data = Vec::new();
        loop {
            match resp.chunk().await {
                Ok(Some(chunk)) => {
                    let next_len = data.len().saturating_add(chunk.len());
                    fetcher.on_progress(http, id, i64::try_from(next_len).unwrap_or(i64::MAX));
                    if http.aborted.contains(&id) {
                        return Finished {
                            error: NetworkError::OperationCanceled,
                            status: status as i32,
                            data: Vec::new(),
                            content_type,
                            error_string: "response exceeded maximum size".to_owned(),
                        };
                    }
                    data.extend_from_slice(&chunk);
                }
                Ok(None) => break,
                Err(e) => {
                    return Finished {
                        error: if e.is_timeout() {
                            NetworkError::Timeout
                        } else {
                            NetworkError::Other
                        },
                        status: status as i32,
                        data: Vec::new(),
                        content_type,
                        error_string: e.without_url().to_string(),
                    };
                }
            }
        }

        return Finished {
            error: NetworkError::None,
            status: status as i32,
            data,
            content_type,
            error_string: String::new(),
        };
    }

    Finished {
        error: NetworkError::TooManyRedirects,
        status: 0,
        data: Vec::new(),
        content_type: String::new(),
        error_string: "too many redirects".to_owned(),
    }
}

async fn fetch_link_preview_metadata(initial_url: &Url) -> Result<LinkPreview, (String, String)> {
    let timeout_ms = u64::try_from(DEFAULT_PREVIEW_TIMEOUT_MS).unwrap_or(15_000);
    let client = build_http_client(timeout_ms).map_err(|e| ("network".to_owned(), e))?;
    let mut fetcher = LinkPreviewFetcher::new();
    let mut http = CaptureHttp::new();

    for event in fetcher.fetch(&mut http, initial_url) {
        match event {
            LinkPreviewEvent::Fetched { preview, .. } => return Ok(preview),
            LinkPreviewEvent::Failed { error, detail, .. } => {
                return Err((
                    error_code_for(error).to_owned(),
                    if detail.is_empty() {
                        link_preview_error_name(error).to_owned()
                    } else {
                        detail
                    },
                ));
            }
        }
    }

    while let Some((id, request)) = http.pending.pop_front() {
        let reply =
            execute_single_request_with_ssrf(&client, &mut fetcher, &mut http, id, &request).await;
        for event in fetcher.on_finished(&mut http, id, reply) {
            match event {
                LinkPreviewEvent::Fetched { preview, .. } => return Ok(preview),
                LinkPreviewEvent::Failed { error, detail, .. } => {
                    return Err((
                        error_code_for(error).to_owned(),
                        if detail.is_empty() {
                            link_preview_error_name(error).to_owned()
                        } else {
                            detail
                        },
                    ));
                }
            }
        }
    }

    Err((
        error_code_for(LinkPreviewError::NoMetadata).to_owned(),
        link_preview_error_name(LinkPreviewError::NoMetadata).to_owned(),
    ))
}

async fn download_thumbnail_bytes(image_url: &Url) -> Result<Vec<u8>, String> {
    let timeout_ms = u64::try_from(DEFAULT_PREVIEW_TIMEOUT_MS).unwrap_or(15_000);
    let client = build_http_client(timeout_ms)?;
    let max_bytes = MAX_THUMBNAIL_BYTES;
    let max_bytes_u64 = u64::try_from(max_bytes).unwrap_or(u64::MAX);

    let mut current_qurl = image_url.clone();
    let mut current_str = current_qurl.to_encoded();

    for hop in 0..=MAX_REDIRECTS {
        let req_url = reqwest::Url::parse(&current_str)
            .map_err(|e| format!("Invalid thumbnail URL ({e})"))?;
        let url_for_dns = req_url.clone();
        tauri::async_runtime::spawn_blocking(move || verify_resolved_host_is_public(&url_for_dns))
            .await
            .map_err(|e| format!("DNS validation task failed: {e}"))??;

        let mut resp = client
            .get(req_url.clone())
            .header(
                "Accept",
                "image/avif,image/webp,image/png,image/jpeg,image/gif",
            )
            .header("User-Agent", "Mozilla/5.0")
            .header("Accept-Language", "*")
            .send()
            .await
            .map_err(|e| format!("Thumbnail download failed: {}", e.without_url()))?;

        let status = resp.status().as_u16();
        if matches!(status, 301 | 302 | 303 | 307 | 308) {
            if hop >= MAX_REDIRECTS {
                return Err("Too many redirects while downloading thumbnail".to_owned());
            }
            let location = resp
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|v| v.to_str().ok())
                .ok_or_else(|| "Redirect missing Location header".to_owned())?;
            let joined = req_url
                .join(location)
                .map_err(|e| format!("Invalid thumbnail redirect target ({e})"))?;
            let next_qurl = web_url(joined.as_str())
                .ok_or_else(|| "Redirect target is not a valid http(s) URL".to_owned())?;
            if is_private_host(&next_qurl.host())
                || !redirect_allowed(&current_qurl, &next_qurl, &is_private_host)
            {
                return Err("Refused thumbnail redirect to private or insecure host".to_owned());
            }
            current_str = next_qurl.to_encoded();
            current_qurl = next_qurl;
            continue;
        }

        if !(200..300).contains(&status) {
            return Err(format!("Thumbnail server returned HTTP {status}"));
        }
        if let Some(len) = resp.content_length()
            && len > max_bytes_u64
        {
            return Err("Thumbnail exceeds allowed size".to_owned());
        }
        let mut data = Vec::new();
        while let Some(chunk) = resp
            .chunk()
            .await
            .map_err(|e| format!("Failed reading thumbnail bytes: {}", e.without_url()))?
        {
            if data.len().saturating_add(chunk.len()) > max_bytes {
                return Err("Thumbnail exceeds allowed size".to_owned());
            }
            data.extend_from_slice(&chunk);
        }
        let _ = validate_thumbnail_bytes(&data)?;
        return Ok(data);
    }

    Err("Too many redirects while downloading thumbnail".to_owned())
}

fn dto_from_preview(
    preview: LinkPreview,
    from_cache: bool,
    thumbnail_path: Option<PathBuf>,
) -> LinkPreviewFetchDto {
    LinkPreviewFetchDto {
        ok: true,
        from_cache,
        url: Some(preview.url),
        title: preview.title,
        description: preview.description,
        site_name: preview.site_name,
        image_url: preview.image_url,
        thumbnail_path: thumbnail_path.map(|p| p.to_string_lossy().into_owned()),
        error_code: None,
        error: None,
    }
}

fn error_dto(code: impl Into<String>, message: impl Into<String>) -> LinkPreviewFetchDto {
    LinkPreviewFetchDto {
        ok: false,
        from_cache: false,
        url: None,
        title: None,
        description: None,
        site_name: None,
        image_url: None,
        thumbnail_path: None,
        error_code: Some(code.into()),
        error: Some(message.into()),
    }
}

/// Fetches (or serves from the device-local cache) sanitized OpenGraph / oEmbed metadata and an
/// optional raster thumbnail for a public `http(s)` bookmark URL.
#[tauri::command]
pub async fn link_preview_fetch<R: Runtime>(
    app: AppHandle<R>,
    backend: State<'_, Mutex<AppBackend>>,
    runtime: State<'_, LinkPreviewCacheRuntime>,
    url: String,
    allow_network: Option<bool>,
    is_auto: Option<bool>,
    page_path: Option<String>,
) -> Result<LinkPreviewFetchDto, String> {
    let (app_locked, note_locked, auto_load_enabled) = {
        let guard = backend.lock().unwrap_or_else(|e| e.into_inner());
        let note_locked = page_path
            .as_deref()
            .is_some_and(|p| guard.is_encrypted_note_locked(p));
        (
            guard.is_locked(),
            note_locked,
            guard.auto_load_link_previews(),
        )
    };
    guard_preview_access(
        app_locked,
        note_locked,
        is_auto.unwrap_or(false),
        auto_load_enabled,
    )?;

    let Some(validated_url) = validate_public_preview_url(&url) else {
        return Ok(error_dto(
            "invalid_url",
            "URL must be a public http(s) address without credentials or private host",
        ));
    };

    let store = runtime.store_snapshot()?;
    let now = unix_now_secs();

    // 1. Check the device-local metadata cache first (never hits the network on hit).
    let lookup_store = store.clone();
    let lookup_url = validated_url.clone();
    let cached =
        crate::shell::blocking(move || Ok(lookup_store.lookup_metadata(&lookup_url, now))).await?;
    if let Some(preview) = cached {
        let mut thumb_path = None;
        if let Some(img_url) = preview
            .image_url
            .as_deref()
            .and_then(validate_public_preview_url)
        {
            let ts = store.clone();
            let ti = img_url.clone();
            thumb_path = crate::shell::blocking(move || Ok(ts.lookup_thumbnail(&ti))).await?;
            if thumb_path.is_some() {
                runtime.allow_asset_scope(&app)?;
            }
        }
        return Ok(dto_from_preview(preview, true, thumb_path));
    }

    // 2. Cache miss: respect offline-only probe.
    if !allow_network.unwrap_or(true) {
        return Ok(error_dto("not_cached", "Preview is not cached locally"));
    }

    // 3. Fetch metadata exclusively from Rust with full SSRF/DNS/redirect/header/byte-cap guards.
    let preview = match fetch_link_preview_metadata(&validated_url).await {
        Ok(p) => p,
        Err((code, msg)) => return Ok(error_dto(code, msg)),
    };

    // 4. Persist metadata atomically in device-local cache.
    let save_store = store.clone();
    let save_url = validated_url.clone();
    let save_preview = preview.clone();
    let _ =
        crate::shell::blocking(move || save_store.store_metadata(&save_url, &save_preview, now))
            .await;

    // 5. Optionally fetch & cache the validated public raster thumbnail (non-fatal on failure).
    let mut thumb_path = None;
    if let Some(img_url) = preview
        .image_url
        .as_deref()
        .and_then(validate_public_preview_url)
    {
        let lookup_ts = store.clone();
        let lookup_img = img_url.clone();
        thumb_path =
            crate::shell::blocking(move || Ok(lookup_ts.lookup_thumbnail(&lookup_img))).await?;
        if thumb_path.is_none()
            && let Ok(bytes) = download_thumbnail_bytes(&img_url).await
        {
            let save_ts = store.clone();
            let save_img = img_url;
            if let Ok(saved) =
                crate::shell::blocking(move || save_ts.store_thumbnail(&save_img, &bytes)).await
            {
                thumb_path = Some(saved);
            }
        }
        if thumb_path.is_some() {
            runtime.allow_asset_scope(&app)?;
        }
    }

    Ok(dto_from_preview(preview, false, thumb_path))
}

/// Returns the number of cached link preview files and total bytes stored on this device.
#[tauri::command]
pub async fn link_preview_cache_status(
    runtime: State<'_, LinkPreviewCacheRuntime>,
) -> Result<LinkPreviewCacheStatusDto, String> {
    let store = runtime.store_snapshot()?;
    crate::shell::blocking(move || store.status()).await
}

/// Clears all cached link preview metadata and thumbnails from the device-local cache folder.
#[tauri::command]
pub async fn link_preview_cache_clear(
    runtime: State<'_, LinkPreviewCacheRuntime>,
) -> Result<LinkPreviewCacheClearDto, String> {
    let store = runtime.store_snapshot()?;
    crate::shell::blocking(move || store.clear()).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guard_refuses_app_lock_locked_mdenc_and_disabled_auto_fetch() {
        assert!(guard_preview_access(true, false, false, true).is_err());
        assert!(
            guard_preview_access(true, false, true, true)
                .unwrap_err()
                .starts_with("locked:")
        );
        assert!(
            guard_preview_access(false, true, true, true)
                .unwrap_err()
                .starts_with("note_locked:")
        );
        assert!(
            guard_preview_access(false, true, false, true)
                .unwrap_err()
                .starts_with("note_locked:")
        );
        assert!(
            guard_preview_access(false, false, true, false)
                .unwrap_err()
                .starts_with("disabled:")
        );
        assert!(guard_preview_access(false, false, false, false).is_ok());
        assert!(guard_preview_access(false, false, true, true).is_ok());
    }

    #[test]
    fn privacy_header_filter_strips_cookies_referer_and_authorization() {
        let headers = [
            ("Accept", "text/html"),
            ("Cookie", "sid=secret"),
            ("Referer", "https://private.example/note"),
            ("Referrer", "https://private.example/note"),
            ("Authorization", "Bearer tok"),
            ("Proxy-Authorization", "Basic abc"),
            ("User-Agent", "Mozilla/5.0"),
        ];
        let clean = sanitize_request_headers(&headers);
        assert_eq!(
            clean,
            vec![("Accept", "text/html"), ("User-Agent", "Mozilla/5.0")]
        );
    }

    #[test]
    fn thumbnail_validation_rejects_svg_and_oversized_payloads() {
        let svg = b"<svg xmlns='http://www.w3.org/2000/svg'><script>alert(1)</script></svg>";
        assert!(validate_thumbnail_bytes(svg).is_err());
        let oversized = vec![0xffu8; MAX_THUMBNAIL_BYTES + 1];
        assert!(validate_thumbnail_bytes(&oversized).is_err());
        // Minimal PNG signature + header.
        let png = [
            0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, b'I', b'H',
            b'D', b'R',
        ];
        assert_eq!(validate_thumbnail_bytes(&png).unwrap(), "png");
    }

    #[test]
    fn cache_store_persists_reports_status_and_clears_metadata_and_thumbnails() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let store = LinkPreviewCacheStore::new(tmp.path().join("link-previews"));
        let page_url = web_url("https://example.org/artykul").expect("url");
        let img_url = web_url("https://example.org/okladka.png").expect("img url");
        let preview = LinkPreview {
            url: page_url.to_encoded(),
            title: Some("Artykuł — ąćęłńóśźż".to_owned()),
            description: Some("Opis z polskimi znakami.".to_owned()),
            site_name: Some("Przykład".to_owned()),
            image_url: Some(img_url.to_encoded()),
            favicon_url: None,
            oembed_url: None,
        };
        let now = unix_now_secs();
        store
            .store_metadata(&page_url, &preview, now)
            .expect("store");
        let loaded = store.lookup_metadata(&page_url, now).expect("hit");
        assert_eq!(loaded.title.as_deref(), Some("Artykuł — ąćęłńóśźż"));

        let png = [
            0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, b'I', b'H',
            b'D', b'R',
        ];
        let thumb_path = store.store_thumbnail(&img_url, &png).expect("store thumb");
        assert!(thumb_path.is_file());
        assert_eq!(store.lookup_thumbnail(&img_url), Some(thumb_path));

        let status = store.status().expect("status");
        assert_eq!(status.count, 2);
        assert!(status.total_bytes > 0);

        let cleared = store.clear().expect("clear");
        assert_eq!(cleared.removed_files, 2);
        assert!(cleared.freed_bytes > 0);
        assert_eq!(store.status().expect("status after clear").count, 0);
    }

    #[test]
    fn cache_dir_lives_under_device_state_vaults_not_notebook() {
        let ds = DeviceStateConfig {
            app_data_dir: "/var/data/brulion".to_owned(),
            keep_private: None,
        };
        let resolved = cache_dir_for_device_state(Some(&ds), None).expect("dir");
        assert_eq!(
            resolved,
            PathBuf::from("/var/data/brulion/vaults/link-previews")
        );
    }
}
