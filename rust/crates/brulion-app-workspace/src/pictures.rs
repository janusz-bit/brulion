//! Pictures from the internet (`workspacepictures.cpp`) and AI picture preparation.
//!
//! Manages the local cache ([`PictureCache`]) and fetcher ([`PictureFetcher`]) for remote
//! `![alt](https://...)` pictures, enforcing user consent ("Show" / `web_pictures_shown`),
//! private-network blocking on automatic fetches, session-scoped failure caching, browser
//! `data:` URLs + CORS/mixed-content messages, and AI image resizing/flattening.

use std::collections::{HashMap, HashSet};

use brulion_app_editor::host::WebPicture;
use brulion_qt::base64;
use brulion_qurl::Url;
use brulion_tr::tr;
use brulion_util::pictureheader::read_picture_header;
use brulion_util::pixels::flattened;
use brulion_webpicture::{
    CacheFs, DEFAULT_CACHE_BYTES, FetchError, FetchEvent, MAX_BYTES, PictureCache, PictureFetcher,
    PictureHttp, error_name, is_private_host, sniff_format, web_url,
};

use crate::host::{AiImage, WorkspacePlatform};

/// The browser's cache size: the files and their `data:` URLs live in the tab's memory.
pub const BROWSER_CACHE_BYTES: i64 = 50 * 1024 * 1024;
/// The largest picture file read for an AI model.
pub const AI_PICTURE_FILE_BYTES: u64 = 64 * 1024 * 1024;
/// Longest side in pixels for a picture sent to an AI model (`ai::MAX_IMAGE_SIDE`).
pub const AI_PICTURE_SIDE: u32 = 1600;

/// Format a local file path as a `file://` URL (matching `QUrl::fromLocalFile`).
pub fn file_url_from_local_path(path: &str) -> String {
    if path.is_empty() {
        return String::new();
    }
    let clean = path.replace('\\', "/");
    let with_slash = if clean.starts_with('/') {
        clean
    } else {
        format!("/{clean}")
    };
    let mut u = Url::new("file:///");
    u.set_path_decoded(&with_slash);
    u.to_encoded()
}

/// Extension (without dot) of a file path, lower-cased.
fn file_suffix(path: &str) -> String {
    let base = brulion_util::paths::basename(path);
    match base.rfind('.') {
        Some(dot) if dot > 0 && dot + 1 < base.len() => base[dot + 1..].to_lowercase(),
        _ => String::new(),
    }
}

/// MIME type for a cached picture's file suffix (`workspacepictures.cpp`'s `dataUrlOf`).
pub fn picture_mime_for_format(format: &str) -> String {
    match format {
        "svg" => "image/svg+xml".to_owned(),
        "jpg" => "image/jpeg".to_owned(),
        "ico" => "image/x-icon".to_owned(),
        other => format!("image/{other}"),
    }
}

/// A cached picture as the browser shows it: a `data:` URL, with its pixel size when known.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CachedDataUrl {
    pub url: String,
    pub size: Option<(u32, u32)>,
}

/// Encode `bytes` cached in `file` (named by its format) as a `data:` URL and inspect its header.
pub fn data_url_of(bytes: &[u8], file: &str) -> CachedDataUrl {
    let format = file_suffix(file);
    let mime = picture_mime_for_format(&format);
    let header = read_picture_header(bytes);
    let size = header
        .is_valid()
        .then(|| (header.shown_width(), header.shown_height()));
    let url = format!("data:{mime};base64,{}", base64::encode(bytes));
    CachedDataUrl { url, size }
}

/// State machine for remote pictures in notes (`Workspace::WebPictures`).
#[derive(Debug)]
pub struct WebPicturesManager<F: CacheFs> {
    cache: PictureCache<F>,
    fetcher: PictureFetcher,
    /// Encoded URL → URLs as written in notes waiting for this fetch.
    waiting: HashMap<String, HashSet<String>>,
    /// URL as written → user-facing failure message (this session).
    errors: HashMap<String, String>,
    /// Fetches started automatically (due to `web_pictures_shown`); cancelled when turned off.
    auto_queued: HashMap<String, Url>,
    /// URLs auto-fetched at least once this session (not re-fetched if pruned from cache).
    auto_fetched: HashSet<String>,
    /// Browser mode: cached pictures as `data:` URLs, keyed by URL as written.
    data_urls: HashMap<String, CachedDataUrl>,
    web_pictures_shown: bool,
    web_page_scheme: String,
    data_url_assets: bool,
    cache_bytes: i64,
    host_check: Option<fn(&str) -> bool>,
}

impl<F: CacheFs> WebPicturesManager<F> {
    /// Create a manager over `cache_fs` in `cache_dir`.
    pub fn new(cache_fs: F, cache_dir: &str) -> Self {
        Self {
            cache: PictureCache::new(cache_fs, cache_dir),
            fetcher: PictureFetcher::new(),
            waiting: HashMap::new(),
            errors: HashMap::new(),
            auto_queued: HashMap::new(),
            auto_fetched: HashSet::new(),
            data_urls: HashMap::new(),
            web_pictures_shown: false,
            web_page_scheme: String::new(),
            data_url_assets: false,
            cache_bytes: 0,
            host_check: None,
        }
    }

    pub fn cache(&self) -> &PictureCache<F> {
        &self.cache
    }

    pub fn cache_mut(&mut self) -> &mut PictureCache<F> {
        &mut self.cache
    }

    pub fn fetcher(&self) -> &PictureFetcher {
        &self.fetcher
    }

    pub fn fetcher_mut(&mut self) -> &mut PictureFetcher {
        &mut self.fetcher
    }

    pub fn set_cache_dir(&mut self, dir: &str) {
        self.cache.set_dir(dir);
        self.data_urls.clear();
    }

    pub fn set_cache_bytes(&mut self, bytes: i64) {
        self.cache_bytes = bytes;
    }

    pub fn set_data_url_assets(&mut self, enabled: bool) {
        self.data_url_assets = enabled;
    }

    pub fn data_url_assets(&self) -> bool {
        self.data_url_assets
    }

    pub fn set_web_page_scheme(&mut self, scheme: &str) {
        self.web_page_scheme = scheme.to_lowercase();
        self.fetcher
            .set_simple_requests(!self.web_page_scheme.is_empty());
    }

    pub fn web_page_scheme(&self) -> &str {
        &self.web_page_scheme
    }

    pub fn web_pictures_shown(&self) -> bool {
        self.web_pictures_shown
    }

    pub fn set_host_check(&mut self, check: Option<fn(&str) -> bool>) {
        self.host_check = check;
        self.fetcher
            .set_private_host_check(check.unwrap_or(is_private_host));
    }

    pub fn is_private_host(&self, host: &str) -> bool {
        match self.host_check {
            Some(f) => f(host),
            None => is_private_host(host),
        }
    }

    /// Turn automatic web-picture fetching on or off.
    ///
    /// Returns `true` when the setting changed (caller should emit `WebPicturesShownChanged`
    /// and `WebPictureChanged("")`).
    pub fn set_web_pictures_shown(&mut self, shown: bool, http: &mut dyn PictureHttp) -> bool {
        if self.web_pictures_shown == shown {
            return false;
        }
        self.web_pictures_shown = shown;
        if !shown && !self.auto_queued.is_empty() {
            let urls: Vec<Url> = self.auto_queued.values().cloned().collect();
            self.fetcher.cancel(http, &urls);
            for key in self.auto_queued.keys() {
                self.waiting.remove(key);
            }
            self.auto_queued.clear();
        }
        true
    }

    /// Query the current state of `url` (`Workspace::webPicture`).
    ///
    /// May start an automatic fetch if `web_pictures_shown` is enabled, the host is public,
    /// and the URL was not already auto-fetched this session. Returns `(WebPicture, changed_urls)`.
    pub fn web_picture(
        &mut self,
        url: &str,
        now_secs: i64,
        http: &mut dyn PictureHttp,
    ) -> (WebPicture, Vec<String>) {
        let Some(web) = web_url(url) else {
            return (
                WebPicture {
                    state: "failed".into(),
                    error: tr!(
                        "brulion::shell::Workspace",
                        "This is no address of a picture."
                    ),
                    ..WebPicture::default()
                },
                Vec::new(),
            );
        };
        let key = web.to_encoded();
        if let Some(file) = self.cache.lookup(&web, now_secs) {
            let format = file_suffix(&file);
            if !self.data_url_assets {
                return (
                    WebPicture {
                        state: "ready".into(),
                        url: file_url_from_local_path(&file),
                        format,
                        ..WebPicture::default()
                    },
                    Vec::new(),
                );
            }
            let cached = if let Some(existing) = self.data_urls.get(url)
                && !existing.url.is_empty()
            {
                existing.clone()
            } else {
                let bytes = self.cache.read(&web, now_secs).unwrap_or_default();
                let built = data_url_of(&bytes, &file);
                self.data_urls.insert(url.to_owned(), built.clone());
                built
            };
            return (
                WebPicture {
                    state: "ready".into(),
                    url: cached.url,
                    format,
                    width: cached.size.map(|s| s.0),
                    height: cached.size.map(|s| s.1),
                    error: String::new(),
                },
                Vec::new(),
            );
        }

        // The file is gone from the cache: drop its data: URL too.
        self.data_urls.remove(url);

        if self.fetcher.is_fetching(&web) {
            self.waiting.entry(key).or_default().insert(url.to_owned());
            return (
                WebPicture {
                    state: "loading".into(),
                    ..WebPicture::default()
                },
                Vec::new(),
            );
        }
        if let Some(error) = self.errors.get(url) {
            return (
                WebPicture {
                    state: "failed".into(),
                    error: error.clone(),
                    ..WebPicture::default()
                },
                Vec::new(),
            );
        }
        let is_private = self.is_private_host(&web.host());
        if self.web_pictures_shown && !is_private && !self.auto_fetched.contains(&key) {
            self.waiting
                .entry(key.clone())
                .or_default()
                .insert(url.to_owned());
            self.auto_queued.insert(key, web.clone());
            let immediate = self.fetcher.fetch(http, &web);
            let changed = self.handle_fetch_events(&immediate);
            if let Some(error) = self.errors.get(url) {
                return (
                    WebPicture {
                        state: "failed".into(),
                        error: error.clone(),
                        ..WebPicture::default()
                    },
                    changed,
                );
            }
            return (
                WebPicture {
                    state: "loading".into(),
                    ..WebPicture::default()
                },
                changed,
            );
        }
        (
            WebPicture {
                state: "ask".into(),
                ..WebPicture::default()
            },
            Vec::new(),
        )
    }

    /// Explicitly load `url` on user action ("Show" or "Save to notebook").
    ///
    /// Returns the list of written URLs whose state changed (`WebPictureChanged`).
    pub fn load_web_picture(
        &mut self,
        url: &str,
        _for_download: bool,
        now_secs: i64,
        http: &mut dyn PictureHttp,
    ) -> Vec<String> {
        let Some(web) = web_url(url) else {
            return Vec::new();
        };
        let key = web.to_encoded();
        self.errors.remove(url);
        self.auto_queued.remove(&key);
        if self.cache.lookup(&web, now_secs).is_some() {
            return vec![url.to_owned()];
        }
        self.waiting.entry(key).or_default().insert(url.to_owned());
        if self.fetcher.is_fetching(&web) {
            return Vec::new();
        }
        let immediate = self.fetcher.fetch(http, &web);
        let mut changed = vec![url.to_owned()];
        changed.extend(self.handle_fetch_events(&immediate));
        changed
    }

    /// Cached bytes of `url` and its sniffed format (`Workspace::webPictureData`).
    pub fn web_picture_data(&mut self, url: &str, now_secs: i64) -> Option<(Vec<u8>, String)> {
        let web = web_url(url)?;
        self.cache.lookup(&web, now_secs)?;
        let data = self.cache.read(&web, now_secs)?;
        let format = sniff_format(&data).to_owned();
        Some((data, format))
    }

    /// Process events returned by [`PictureFetcher`] (`on_finished`, `fetch`, etc.).
    ///
    /// Returns the written URLs to emit as `HostEvent::WebPictureChanged`.
    pub fn handle_fetch_events(&mut self, events: &[FetchEvent]) -> Vec<String> {
        let mut changed = Vec::new();
        for event in events {
            match event {
                FetchEvent::Fetched { url, data, format } => {
                    if self.cache.store(url, data, format).is_none() {
                        let msg = tr!(
                            "brulion::shell::Workspace",
                            "The picture could not be saved on this device."
                        );
                        changed.extend(self.finish_url(url, &msg));
                        continue;
                    }
                    let key = url.to_encoded();
                    if self.auto_queued.contains_key(&key) {
                        self.auto_fetched.insert(key);
                    }
                    let cap = if self.cache_bytes > 0 {
                        self.cache_bytes
                    } else if self.data_url_assets {
                        BROWSER_CACHE_BYTES
                    } else {
                        DEFAULT_CACHE_BYTES
                    };
                    self.cache.prune(cap);
                    // Drop data: URLs whose cached files were pruned.
                    let stale: Vec<String> = self
                        .data_urls
                        .keys()
                        .filter(|written| web_url(written).is_none_or(|u| !self.cache.contains(&u)))
                        .cloned()
                        .collect();
                    for written in stale {
                        self.data_urls.remove(&written);
                    }
                    changed.extend(self.finish_url(url, ""));
                }
                FetchEvent::Failed { url, error, detail } => {
                    let message = self.failure_message(url, *error, detail);
                    log::info!(
                        "Picture from {} not loaded: {} ({})",
                        url.host(),
                        error_name(*error),
                        detail
                    );
                    changed.extend(self.finish_url(url, &message));
                }
            }
        }
        changed
    }

    fn finish_url(&mut self, url: &Url, error: &str) -> Vec<String> {
        let key = url.to_encoded();
        self.auto_queued.remove(&key);
        let written = self.waiting.remove(&key).unwrap_or_default();
        if !error.is_empty() {
            for w in &written {
                self.errors.insert(w.clone(), error.to_owned());
            }
        }
        let mut out: Vec<String> = written.into_iter().collect();
        out.sort();
        out
    }

    fn failure_message(&self, url: &Url, error: FetchError, detail: &str) -> String {
        let host = url.host();
        match error {
            FetchError::Network => {
                if self.web_page_scheme.is_empty() {
                    tr!("brulion::shell::Workspace", "No connection to %1.").replace("%1", &host)
                } else if self.web_page_scheme == "https" && url.scheme() == "http" {
                    tr!(
                        "brulion::shell::Workspace",
                        "The browser loads no pictures over http:// into a page opened over https://. Save the picture in the notebook in the app on a computer or phone."
                    )
                } else {
                    tr!(
                        "brulion::shell::Workspace",
                        "%1 does not let other websites load its pictures (CORS), or there is no connection. Save the picture in the notebook in the app on a computer or phone."
                    )
                    .replace("%1", &host)
                }
            }
            FetchError::Redirect => tr!(
                "brulion::shell::Workspace",
                "%1 redirected to an address Brulion does not open."
            )
            .replace("%1", &host),
            FetchError::Timeout => {
                tr!("brulion::shell::Workspace", "%1 did not answer in time.").replace("%1", &host)
            }
            FetchError::Http => tr!("brulion::shell::Workspace", "%1 answered with error %2.")
                .replace("%1", &host)
                .replace("%2", detail),
            FetchError::TooLarge => {
                let mb = (MAX_BYTES / (1024 * 1024)).to_string();
                tr!(
                    "brulion::shell::Workspace",
                    "The picture is larger than %1 MB."
                )
                .replace("%1", &mb)
            }
            FetchError::NotPicture => tr!(
                "brulion::shell::Workspace",
                "%1 sent no picture from this address."
            )
            .replace("%1", &host),
        }
    }
}

/// Prepare a vault picture for an AI model (`Workspace::aiPicture`).
///
/// Decodes upright and fitted to [`AI_PICTURE_SIDE`], flattens alpha onto white, and encodes
/// as JPEG (quality 85) with PNG fallback.
pub fn prepare_ai_picture(
    path: &str,
    size_bytes: u64,
    bytes: &[u8],
    platform: &dyn WorkspacePlatform,
) -> Result<AiImage, String> {
    if !brulion_util::paths::is_picture_path(path) {
        return Err("not a picture".into());
    }
    if !platform.can_decode_picture_format(path) {
        return Err(format!(
            "this device cannot read {} pictures",
            brulion_app_editor::picture::picture_format_name(path)
        ));
    }
    if size_bytes > AI_PICTURE_FILE_BYTES {
        return Err("the file is too large".into());
    }
    if bytes.is_empty() {
        return Err("it cannot be read".into());
    }
    let suffix = file_suffix(path);
    let Some(pixels) = platform.decode_picture(bytes, &suffix, AI_PICTURE_SIDE) else {
        return Err("it cannot be read as a picture".into());
    };
    if pixels.is_null() {
        return Err("it cannot be read as a picture".into());
    }
    let flat = flattened(&pixels, 255, 255, 255);
    if let Some(out) = platform.encode_picture(&flat, "jpeg", 85)
        && !out.is_empty()
    {
        return Ok(AiImage {
            bytes: out,
            mime_type: "image/jpeg".into(),
        });
    }
    if let Some(out) = platform.encode_picture(&flat, "png", -1)
        && !out.is_empty()
    {
        return Ok(AiImage {
            bytes: out,
            mime_type: "image/png".into(),
        });
    }
    Err("it cannot be prepared for the model".into())
}

/// In-memory [`CacheFs`] implementation for headless/browser environments and tests.
#[derive(Debug, Default)]
pub struct MemoryCacheFs {
    dirs: HashSet<String>,
    files: HashMap<String, MemoryCacheEntry>,
}

#[derive(Debug, Clone)]
struct MemoryCacheEntry {
    data: Vec<u8>,
    modified: i64,
    last_read: Option<i64>,
}

impl MemoryCacheFs {
    pub fn new() -> Self {
        Self::default()
    }
}

impl CacheFs for MemoryCacheFs {
    fn file_names(&self, dir: &str) -> Vec<String> {
        let prefix = if dir.ends_with('/') {
            dir.to_owned()
        } else {
            format!("{dir}/")
        };
        let mut names: Vec<String> = self
            .files
            .keys()
            .filter_map(|p| {
                let rest = p.strip_prefix(&prefix)?;
                (!rest.contains('/')).then(|| rest.to_owned())
            })
            .collect();
        names.sort();
        names
    }

    fn exists(&self, path: &str) -> bool {
        self.files.contains_key(path)
    }

    fn make_path(&mut self, dir: &str) -> bool {
        self.dirs.insert(dir.to_owned());
        true
    }

    fn write(&mut self, path: &str, data: &[u8]) -> bool {
        self.files.insert(
            path.to_owned(),
            MemoryCacheEntry {
                data: data.to_vec(),
                modified: 0,
                last_read: None,
            },
        );
        true
    }

    fn read(&self, path: &str) -> Option<Vec<u8>> {
        self.files.get(path).map(|e| e.data.clone())
    }

    fn remove(&mut self, path: &str) -> bool {
        self.files.remove(path).is_some()
    }

    fn size(&self, path: &str) -> i64 {
        self.files.get(path).map_or(0, |e| e.data.len() as i64)
    }

    fn modified(&self, path: &str) -> i64 {
        self.files.get(path).map_or(0, |e| e.modified)
    }

    fn last_read(&self, path: &str) -> Option<i64> {
        self.files.get(path).and_then(|e| e.last_read)
    }

    fn set_modified(&mut self, path: &str, time: i64) {
        if let Some(entry) = self.files.get_mut(path) {
            entry.modified = time;
        }
    }
}

/// No-op [`PictureHttp`] for offline or synchronous environments.
#[derive(Debug, Default)]
pub struct NullPictureHttp {
    next_id: u64,
}

impl PictureHttp for NullPictureHttp {
    fn start(&mut self, _request: &brulion_webpicture::PictureRequest) -> u64 {
        self.next_id += 1;
        self.next_id
    }

    fn abort(&mut self, _id: u64) {}
}
