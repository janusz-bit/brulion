//! Embedded PDF thumbnail cache (`src/app/pdf/pdfthumbnails.{h,cpp}`).
//!
//! Renders page thumbnails once per `(file, size, mtime_ms, page, long_side)` into PNG files with
//! `tEXt` metadata chunks (`Brulion-Pages`, `Brulion-PageWidth`, `Brulion-PageHeight`) read back
//! without decoding pixel data, caches deterministic failures (`locked`, `nopages`, `unreadable`)
//! as compact JSON `.err` files (`brulion-qtjson`), keeps an LRU in-memory map capped at
//! [`PdfThumbnails::MAX_MEMORY_ENTRIES`], and schedules cache pruning after
//! [`PdfThumbnails::PRUNE_DELAY_MS`].
//!
//! No Qt, no threads, no direct disk I/O (docs/RUST.md R7): filesystem access goes through
//! [`ThumbnailCacheFs`], rendering through [`ThumbnailRenderer`] (defaulting to
//! [`pool_thumbnail_renderer`] over a [`PdfReaderPool`]), and background work is returned as
//! [`ThumbnailJob`] / [`PruneJob`] values for the host to run.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::fmt;
use std::sync::{Arc, Mutex};

use brulion_qt::geom::Size;
use brulion_qt::{
    dir_file_path, from_latin1, number_g, string_to_i32, to_double, to_hex, to_latin1,
};
use brulion_qtjson::{JsonFormat, Object, Value};
use brulion_util::pixels::{Pixels, encoded_png};
use sha1::{Digest, Sha1};

use crate::backend::{IntRect, IntSize, MAX_PDF_PAGE_SIDE, pdf_page_pixels};
use crate::pool::{PdfReaderPool, RenderPriority};

/// PNG `tEXt` chunk key for the PDF's total page count.
pub const PAGES_KEY: &str = "Brulion-Pages";
/// PNG `tEXt` chunk key for the drawn page's width in points.
pub const WIDTH_KEY: &str = "Brulion-PageWidth";
/// PNG `tEXt` chunk key for the drawn page's height in points.
pub const HEIGHT_KEY: &str = "Brulion-PageHeight";

const PNG_SIG: &[u8; 8] = b"\x89PNG\r\n\x1a\n";

/// State of a thumbnail request (`PdfThumbnails::State`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum ThumbnailState {
    #[default]
    Loading,
    Ready,
    Failed,
    Unsupported,
}

/// Result returned by [`PdfThumbnails::entry`] (`PdfThumbnails::Entry`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ThumbnailEntry {
    pub state: ThumbnailState,
    /// Path to the cached PNG when `Ready` (empty when kept in memory only).
    pub file: String,
    /// Dimensions of the thumbnail picture in pixels.
    pub pixels: IntSize,
    /// Total pages in the PDF (`0` when unknown).
    pub pages: i32,
    /// Size of the drawn page in points.
    pub page_points: Size,
    /// Error code when `Failed`: `"locked"`, `"unreadable"`, `"nopages"`, `"render"`, `"cache"`.
    pub error: String,
}

/// Output of a [`ThumbnailRenderer`] call (`PdfThumbnails::Rendered`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ThumbnailRendered {
    pub image: Pixels,
    pub pages: i32,
    pub page_points: Size,
    /// Empty on success, or an error code (`"locked"`, `"unreadable"`, `"nopages"`, `"render"`,
    /// `"unsupported"`).
    pub error: String,
}

/// Renders 1-based `page` of `file` at `version` with its long side `long_side` pixels.
/// A page beyond the document's page count renders page 1.
pub type ThumbnailRenderer = Arc<dyn Fn(&str, &str, i32, i32) -> ThumbnailRendered + Send + Sync>;

/// Events emitted by [`PdfThumbnails`] (replaces the `changed(file)` Qt signal).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ThumbnailEvent {
    Changed(String),
}

/// Metadata for a file inside the thumbnail cache directory (used when pruning).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CacheFileInfo {
    pub path: String,
    pub size: i64,
    pub mtime_secs: i64,
}

/// Filesystem seam for [`PdfThumbnails`] (R7: no direct `std::fs` inside app logic).
pub trait ThumbnailCacheFs: Send + Sync {
    fn exists(&self, path: &str) -> bool;
    fn is_file(&self, path: &str) -> bool;
    fn read(&self, path: &str) -> Option<Vec<u8>>;
    /// Ensures `dir` exists and atomically writes `bytes` to `path`.
    fn write_atomic(&self, dir: &str, path: &str, bytes: &[u8]) -> bool;
    fn remove(&self, path: &str) -> bool;
    /// Modification time in UTC seconds since Unix epoch.
    fn mtime_secs(&self, path: &str) -> Option<i64>;
    fn set_mtime_secs(&self, path: &str, secs: i64) -> bool;
    /// Lists `*.png` and `*.err` files directly inside `dir`.
    fn list_cache_files(&self, dir: &str) -> Vec<CacheFileInfo>;
}

/// Clock seam for thumbnail touch timestamps (UTC seconds).
pub trait UtcClock: Send + Sync {
    fn utc_now_secs(&self) -> i64;
}

/// Decoded PNG dimensions and `tEXt` metadata chunks read without decompressing `IDAT`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PngMeta {
    pub width: u32,
    pub height: u32,
    pub texts: BTreeMap<String, String>,
}

fn png_crc32(parts: &[&[u8]]) -> u32 {
    let mut c = 0xffff_ffffu32;
    for part in parts {
        for &b in *part {
            c ^= u32::from(b);
            for _ in 0..8 {
                let mask = (c & 1).wrapping_neg();
                c = (c >> 1) ^ (0xedb8_8320 & mask);
            }
        }
    }
    c ^ 0xffff_ffff
}

fn write_png_chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    let len = u32::try_from(data.len()).unwrap_or(u32::MAX);
    out.extend_from_slice(&len.to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    out.extend_from_slice(&png_crc32(&[kind, data]).to_be_bytes());
}

/// Encodes `pixels` as a PNG with `tEXt` metadata chunks inserted right after `IHDR`.
/// Returns an empty `Vec` for null `pixels`.
pub fn encode_png_with_text(pixels: &Pixels, texts: &[(&str, &str)]) -> Vec<u8> {
    let base = encoded_png(pixels);
    // Signature (8) + IHDR chunk (4 len + 4 type + 13 data + 4 crc = 25) = 33 bytes.
    if base.len() < 33 || &base[..8] != PNG_SIG || &base[12..16] != b"IHDR" {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(base.len() + texts.len() * 48);
    out.extend_from_slice(&base[..33]);
    for &(key, val) in texts {
        let k = to_latin1(key);
        let v = to_latin1(val);
        let mut payload = Vec::with_capacity(k.len() + 1 + v.len());
        payload.extend_from_slice(&k);
        payload.push(0);
        payload.extend_from_slice(&v);
        write_png_chunk(&mut out, b"tEXt", &payload);
    }
    out.extend_from_slice(&base[33..]);
    out
}

/// Reads dimensions and `tEXt` chunks from PNG `bytes` without decoding image scanlines.
///
/// Validates the PNG signature, chunk bounds, CRCs, `IHDR`, presence of `IDAT`, and `IEND`, so
/// truncated or corrupt PNG files return `None` and trigger a re-render.
pub fn read_png_meta(bytes: &[u8]) -> Option<PngMeta> {
    if bytes.len() < 8 || &bytes[..8] != PNG_SIG {
        return None;
    }
    let mut pos = 8usize;
    let mut width = 0u32;
    let mut height = 0u32;
    let mut saw_ihdr = false;
    let mut saw_idat = false;
    let mut texts = BTreeMap::new();

    while pos < bytes.len() {
        let header_end = pos.checked_add(8)?;
        if header_end > bytes.len() {
            return None;
        }
        let len = u32::from_be_bytes(bytes[pos..pos + 4].try_into().ok()?) as usize;
        let kind: &[u8; 4] = bytes[pos + 4..pos + 8].try_into().ok()?;
        let data_start = header_end;
        let data_end = data_start.checked_add(len)?;
        let crc_end = data_end.checked_add(4)?;
        if crc_end > bytes.len() {
            return None;
        }
        let data = &bytes[data_start..data_end];
        let expected_crc = u32::from_be_bytes(bytes[data_end..crc_end].try_into().ok()?);
        if png_crc32(&[kind, data]) != expected_crc {
            return None;
        }
        match kind {
            b"IHDR" => {
                if len != 13 || saw_ihdr {
                    return None;
                }
                width = u32::from_be_bytes(data[0..4].try_into().ok()?);
                height = u32::from_be_bytes(data[4..8].try_into().ok()?);
                if width == 0 || height == 0 || width > i32::MAX as u32 || height > i32::MAX as u32
                {
                    return None;
                }
                saw_ihdr = true;
            }
            b"tEXt" => {
                if let Some(nul) = data.iter().position(|&b| b == 0) {
                    let key = from_latin1(&data[..nul]);
                    let val = from_latin1(&data[nul + 1..]);
                    texts.insert(key, val);
                }
            }
            b"IDAT" => {
                saw_idat = true;
            }
            b"IEND" => {
                if len != 0 || !saw_ihdr || !saw_idat {
                    return None;
                }
                return Some(PngMeta {
                    width,
                    height,
                    texts,
                });
            }
            _ => {}
        }
        pos = crc_end;
    }
    None
}

fn persistent_error(error: &str) -> bool {
    matches!(error, "locked" | "nopages" | "unreadable")
}

fn png_file(dir: &str, key: &str) -> String {
    dir_file_path(dir, &format!("{key}.png"))
}

fn error_file(dir: &str, key: &str) -> String {
    dir_file_path(dir, &format!("{key}.err"))
}

/// Default thumbnail renderer backed by a [`PdfReaderPool`] (mirrors `renderWithPool`).
/// Never uses held viewer passwords so protected PDFs are never cached as PNGs on disk.
pub fn pool_thumbnail_renderer(pool: PdfReaderPool) -> ThumbnailRenderer {
    Arc::new(move |file, version, page, long_side| {
        let mut out = ThumbnailRendered::default();
        if !pool.capabilities().available {
            out.error = "unsupported".to_owned();
            return out;
        }
        let mut lease = match pool.acquire(file, version, "") {
            Ok((lease, _)) => lease,
            Err(info) => {
                out.error = if info.locked {
                    "locked"
                } else if info.pages == 0 {
                    "nopages"
                } else {
                    "unreadable"
                }
                .to_owned();
                return out;
            }
        };
        out.pages = lease.page_count();
        if out.pages <= 0 {
            out.error = "nopages".to_owned();
            return out;
        }
        let shown = if (1..=out.pages).contains(&page) {
            page
        } else {
            1
        };
        out.page_points = lease.page_size(shown);
        let pixels = pdf_page_pixels(out.page_points, long_side);
        out.image = if pixels.is_empty() {
            Pixels::default()
        } else {
            lease.render(shown, pixels, IntRect::default())
        };
        if out.image.is_null() {
            out.error = "render".to_owned();
        }
        out
    })
}

/// Completed thumbnail render returned by [`ThumbnailJob::run`].
#[derive(Debug, Clone, PartialEq)]
pub struct ThumbnailResult {
    pub key: String,
    pub file: String,
    pub entry: ThumbnailEntry,
}

/// Background thumbnail render & disk-write job queued by [`PdfThumbnails`].
pub struct ThumbnailJob {
    key: String,
    file: String,
    version: String,
    page: i32,
    long_side: i32,
    cache_dir: String,
    renderer: ThumbnailRenderer,
    fs: Arc<dyn ThumbnailCacheFs>,
}

impl fmt::Debug for ThumbnailJob {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ThumbnailJob")
            .field("key", &self.key)
            .field("file", &self.file)
            .field("page", &self.page)
            .field("long_side", &self.long_side)
            .finish()
    }
}

impl ThumbnailJob {
    pub fn priority(&self) -> RenderPriority {
        RenderPriority::Thumbnail
    }

    pub fn key(&self) -> &str {
        &self.key
    }

    /// Runs the renderer and writes `.png` or `.err` to the cache filesystem (worker-thread safe).
    pub fn run(self) -> ThumbnailResult {
        let r = (self.renderer)(&self.file, &self.version, self.page, self.long_side);
        let mut out = ThumbnailEntry {
            state: ThumbnailState::Loading,
            file: String::new(),
            pixels: IntSize::default(),
            pages: r.pages,
            page_points: r.page_points,
            error: String::new(),
        };
        if r.error == "unsupported" {
            out.state = ThumbnailState::Unsupported;
        } else if r.image.is_null() {
            out.state = ThumbnailState::Failed;
            out.error = if r.error.is_empty() {
                "render".to_owned()
            } else {
                r.error
            };
            if persistent_error(&out.error) && !self.cache_dir.is_empty() {
                let mut obj = Object::new();
                obj.insert("error", out.error.as_str());
                obj.insert("pages", out.pages);
                let json =
                    brulion_qtjson::to_json(&Value::Object(obj), JsonFormat::Compact).into_bytes();
                let path = error_file(&self.cache_dir, &self.key);
                let _ = self.fs.write_atomic(&self.cache_dir, &path, &json);
            }
        } else if self.cache_dir.is_empty() {
            out.state = ThumbnailState::Ready;
            out.pixels = IntSize::from_pixels(&r.image);
        } else {
            let pages_text = r.pages.to_string();
            let width_text = number_g(r.page_points.width, 8);
            let height_text = number_g(r.page_points.height, 8);
            let png_bytes = encode_png_with_text(
                &r.image,
                &[
                    (PAGES_KEY, &pages_text),
                    (WIDTH_KEY, &width_text),
                    (HEIGHT_KEY, &height_text),
                ],
            );
            let path = png_file(&self.cache_dir, &self.key);
            let stored =
                !png_bytes.is_empty() && self.fs.write_atomic(&self.cache_dir, &path, &png_bytes);
            if stored {
                out.state = ThumbnailState::Ready;
                out.file = path;
                out.pixels = IntSize::from_pixels(&r.image);
            } else {
                out.state = ThumbnailState::Failed;
                out.error = "cache".to_owned();
            }
        }
        ThumbnailResult {
            key: self.key,
            file: self.file,
            entry: out,
        }
    }
}

/// Background cache-pruning job returned by [`PdfThumbnails::fire_prune_timer`].
pub struct PruneJob {
    dir: String,
    cap: i64,
    fs: Arc<dyn ThumbnailCacheFs>,
}

impl fmt::Debug for PruneJob {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PruneJob")
            .field("dir", &self.dir)
            .field("cap", &self.cap)
            .finish()
    }
}

impl PruneJob {
    pub fn priority(&self) -> RenderPriority {
        RenderPriority::Thumbnail
    }

    /// Removes the oldest `.png` / `.err` files until total cache bytes are at most `cap`.
    pub fn run(self) {
        if self.dir.is_empty() || self.cap <= 0 {
            return;
        }
        let mut files = self.fs.list_cache_files(&self.dir);
        let mut total: i64 = files.iter().map(|f| f.size).sum();
        if total <= self.cap {
            return;
        }
        files.sort_by_key(|f| f.mtime_secs);
        for f in files {
            if total <= self.cap {
                break;
            }
            if self.fs.remove(&f.path) {
                total -= f.size;
            }
        }
    }
}

/// Thumbnail cache state machine (`brulion::pdfview::PdfThumbnails`).
pub struct PdfThumbnails {
    cache_dir: String,
    renderer: ThumbnailRenderer,
    custom_renderer: bool,
    pdf_available: bool,
    fs: Arc<dyn ThumbnailCacheFs>,
    clock: Arc<dyn UtcClock>,
    long_side: i32,
    cache_bytes: i64,
    entries: HashMap<String, ThumbnailEntry>,
    order: VecDeque<String>,
    pending: HashSet<String>,
    prune_timer_active: bool,
    jobs: Vec<ThumbnailJob>,
    events: Vec<ThumbnailEvent>,
}

impl fmt::Debug for PdfThumbnails {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PdfThumbnails")
            .field("cache_dir", &self.cache_dir)
            .field("long_side", &self.long_side)
            .field("cache_bytes", &self.cache_bytes)
            .field("entries", &self.entries.len())
            .field("pending", &self.pending.len())
            .field("prune_timer_active", &self.prune_timer_active)
            .finish()
    }
}

impl PdfThumbnails {
    pub const MAX_MEMORY_ENTRIES: usize = 512;
    pub const DEFAULT_LONG_SIDE: i32 = 768;
    pub const DEFAULT_CACHE_BYTES: i64 = 64 * 1024 * 1024;
    pub const PRUNE_DELAY_MS: i32 = 2000;

    /// Creates a thumbnail cache using `pool` as its default renderer.
    pub fn with_pool(
        cache_dir: impl Into<String>,
        pool: PdfReaderPool,
        fs: Arc<dyn ThumbnailCacheFs>,
        clock: Arc<dyn UtcClock>,
    ) -> Self {
        let pdf_available = pool.capabilities().available;
        let renderer = pool_thumbnail_renderer(pool);
        Self {
            cache_dir: cache_dir.into(),
            renderer,
            custom_renderer: false,
            pdf_available,
            fs,
            clock,
            long_side: Self::DEFAULT_LONG_SIDE,
            cache_bytes: Self::DEFAULT_CACHE_BYTES,
            entries: HashMap::new(),
            order: VecDeque::new(),
            pending: HashSet::new(),
            prune_timer_active: false,
            jobs: Vec::new(),
            events: Vec::new(),
        }
    }

    /// Creates a thumbnail cache with a custom [`ThumbnailRenderer`] (e.g. for tests).
    pub fn with_renderer(
        cache_dir: impl Into<String>,
        renderer: ThumbnailRenderer,
        fs: Arc<dyn ThumbnailCacheFs>,
        clock: Arc<dyn UtcClock>,
    ) -> Self {
        Self {
            cache_dir: cache_dir.into(),
            renderer,
            custom_renderer: true,
            pdf_available: true,
            fs,
            clock,
            long_side: Self::DEFAULT_LONG_SIDE,
            cache_bytes: Self::DEFAULT_CACHE_BYTES,
            entries: HashMap::new(),
            order: VecDeque::new(),
            pending: HashSet::new(),
            prune_timer_active: false,
            jobs: Vec::new(),
            events: Vec::new(),
        }
    }

    pub fn set_long_side(&mut self, pixels: i32) {
        self.long_side = pixels.clamp(64, MAX_PDF_PAGE_SIDE);
    }

    pub fn long_side(&self) -> i32 {
        self.long_side
    }

    /// Computes the bucketed thumbnail long side for a screen's device pixel ratio
    /// (`512`, `768`, `1024`, `1280`, or `1536`).
    pub fn long_side_for_ratio(device_pixel_ratio: f64) -> i32 {
        let ratio = if device_pixel_ratio.is_finite() && device_pixel_ratio > 0.0 {
            device_pixel_ratio
        } else {
            1.0
        };
        let wanted = 420.0 * ratio;
        for side in [512, 768, 1024, 1280] {
            if wanted <= f64::from(side) {
                return side;
            }
        }
        1536
    }

    pub fn set_cache_bytes(&mut self, bytes: i64) {
        self.cache_bytes = bytes;
    }

    pub fn cache_bytes(&self) -> i64 {
        self.cache_bytes
    }

    pub fn cache_dir(&self) -> &str {
        &self.cache_dir
    }

    /// SHA-1 hex digest of `"pdfthumb/1|<file>|<size>|<mtime_ms>|<page>|<side>"`.
    pub fn cache_key(file: &str, size: i64, mtime_ms: i64, page: i32, side: i32) -> String {
        let key = format!("pdfthumb/1|{file}|{size}|{mtime_ms}|{page}|{side}");
        to_hex(&Sha1::digest(key.as_bytes()))
    }

    pub fn pending_count(&self) -> usize {
        self.pending.len()
    }

    /// Whether the host should schedule a single-shot prune timer for [`Self::PRUNE_DELAY_MS`].
    pub fn prune_timer_active(&self) -> bool {
        self.prune_timer_active
    }

    /// Returns the cached entry (from memory or disk) or queues a [`ThumbnailJob`] and returns
    /// `Loading`. Never blocks on rendering.
    pub fn entry(&mut self, file: &str, size: i64, mtime_ms: i64, page: i32) -> ThumbnailEntry {
        if !self.custom_renderer && !self.pdf_available {
            return ThumbnailEntry {
                state: ThumbnailState::Unsupported,
                ..ThumbnailEntry::default()
            };
        }
        if file.is_empty() {
            return ThumbnailEntry {
                state: ThumbnailState::Failed,
                error: "unreadable".to_owned(),
                ..ThumbnailEntry::default()
            };
        }
        let side = self.long_side;
        let key = Self::cache_key(file, size, mtime_ms, page, side);
        if let Some(found) = self.entries.get(&key).cloned() {
            if found.state != ThumbnailState::Ready
                || found.file.is_empty()
                || self.fs.exists(&found.file)
            {
                self.remember(&key, found.clone());
                return found;
            }
            self.forget(&key);
        }
        if self.pending.contains(&key) {
            return ThumbnailEntry::default();
        }
        let disk = self.load_from_disk(&key);
        if disk.state != ThumbnailState::Loading {
            self.remember(&key, disk.clone());
            return disk;
        }
        self.pending.insert(key.clone());
        let version = format!("{mtime_ms}-{size}");
        self.jobs.push(ThumbnailJob {
            key,
            file: file.to_owned(),
            version,
            page,
            long_side: side,
            cache_dir: self.cache_dir.clone(),
            renderer: Arc::clone(&self.renderer),
            fs: Arc::clone(&self.fs),
        });
        ThumbnailEntry::default()
    }

    /// Applies a finished [`ThumbnailResult`] on the UI thread and emits
    /// [`ThumbnailEvent::Changed`].
    pub fn finish(&mut self, result: ThumbnailResult) {
        self.pending.remove(&result.key);
        let schedule_prune =
            result.entry.state == ThumbnailState::Ready && !result.entry.file.is_empty();
        self.remember(&result.key, result.entry);
        if schedule_prune {
            self.prune_timer_active = true;
        }
        self.events.push(ThumbnailEvent::Changed(result.file));
    }

    /// Fires the prune timer, returning a [`PruneJob`] to run on the host's worker pool when a
    /// cache directory and positive cap are configured.
    pub fn fire_prune_timer(&mut self) -> Option<PruneJob> {
        self.prune_timer_active = false;
        if self.cache_dir.is_empty() || self.cache_bytes <= 0 {
            return None;
        }
        Some(PruneJob {
            dir: self.cache_dir.clone(),
            cap: self.cache_bytes,
            fs: Arc::clone(&self.fs),
        })
    }

    /// Drains queued [`ThumbnailJob`]s.
    pub fn take_jobs(&mut self) -> Vec<ThumbnailJob> {
        std::mem::take(&mut self.jobs)
    }

    /// Drains emitted [`ThumbnailEvent`]s.
    pub fn take_events(&mut self) -> Vec<ThumbnailEvent> {
        std::mem::take(&mut self.events)
    }

    /// Convenience helper for single-threaded hosts and tests: executes every queued
    /// [`ThumbnailJob`] and feeds its result into [`Self::finish`].
    pub fn drain_jobs(&mut self) {
        for job in self.take_jobs() {
            let result = job.run();
            self.finish(result);
        }
    }

    fn remember(&mut self, key: &str, entry: ThumbnailEntry) {
        if let Some(pos) = self.order.iter().position(|k| k == key) {
            self.order.remove(pos);
        }
        self.order.push_front(key.to_owned());
        self.entries.insert(key.to_owned(), entry);
        while self.order.len() > Self::MAX_MEMORY_ENTRIES {
            if let Some(old) = self.order.pop_back() {
                self.entries.remove(&old);
            }
        }
    }

    fn forget(&mut self, key: &str) {
        if let Some(pos) = self.order.iter().position(|k| k == key) {
            self.order.remove(pos);
        }
        self.entries.remove(key);
    }

    fn load_from_disk(&self, key: &str) -> ThumbnailEntry {
        let mut entry = ThumbnailEntry::default();
        if self.cache_dir.is_empty() {
            return entry;
        }
        let png = png_file(&self.cache_dir, key);
        if self.fs.is_file(&png) {
            if let Some(bytes) = self.fs.read(&png)
                && let Some(meta) = read_png_meta(&bytes)
            {
                entry.state = ThumbnailState::Ready;
                entry.file = png.clone();
                entry.pixels = IntSize::new(meta.width as i32, meta.height as i32);
                entry.pages = meta
                    .texts
                    .get(PAGES_KEY)
                    .map(String::as_str)
                    .and_then(string_to_i32)
                    .unwrap_or(0);
                entry.page_points = Size::new(
                    meta.texts
                        .get(WIDTH_KEY)
                        .map(String::as_str)
                        .and_then(to_double)
                        .unwrap_or(0.0),
                    meta.texts
                        .get(HEIGHT_KEY)
                        .map(String::as_str)
                        .and_then(to_double)
                        .unwrap_or(0.0),
                );
                let now = self.clock.utc_now_secs();
                if let Some(mtime) = self.fs.mtime_secs(&png)
                    && now.saturating_sub(mtime) > 24 * 3600
                {
                    let _ = self.fs.set_mtime_secs(&png, now);
                }
                return entry;
            }
            let _ = self.fs.remove(&png);
            return entry;
        }
        let err = error_file(&self.cache_dir, key);
        if let Some(bytes) = self.fs.read(&err) {
            let slice = &bytes[..bytes.len().min(4096)];
            if let Ok(Value::Object(obj)) = brulion_qtjson::parse(slice) {
                let error = obj.value("error").to_qstring();
                if !error.is_empty() {
                    entry.state = ThumbnailState::Failed;
                    entry.error = error;
                    entry.pages = obj.value("pages").to_int();
                }
            }
        }
        entry
    }
}

/// In-memory [`ThumbnailCacheFs`] implementation for tests and diskless hosts.
#[derive(Debug, Default)]
pub struct MemoryCacheFs {
    inner: Mutex<MemFsState>,
}

#[derive(Debug, Default)]
struct MemFsState {
    files: HashMap<String, MemFile>,
    next_mtime: i64,
}

#[derive(Debug, Clone)]
struct MemFile {
    bytes: Vec<u8>,
    mtime_secs: i64,
}

impl MemoryCacheFs {
    pub fn new() -> Self {
        Self::default()
    }

    /// Inserts raw bytes directly (useful for testing truncated PNGs or blocked directories).
    pub fn put_file(&self, path: impl Into<String>, bytes: Vec<u8>, mtime_secs: i64) {
        let mut st = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        st.files.insert(path.into(), MemFile { bytes, mtime_secs });
    }

    /// Total bytes of all files stored directly under `dir`.
    pub fn total_bytes(&self, dir: &str) -> i64 {
        self.list_cache_files(dir).iter().map(|f| f.size).sum()
    }

    /// Number of files with `suffix` directly inside `dir`.
    pub fn count_with_suffix(&self, dir: &str, suffix: &str) -> usize {
        let prefix = normalize_dir_prefix(dir);
        let st = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        st.files
            .keys()
            .filter(|k| {
                k.strip_prefix(&prefix)
                    .is_some_and(|rest| !rest.contains('/') && rest.ends_with(suffix))
            })
            .count()
    }

    /// Total files directly inside `dir`.
    pub fn file_count(&self, dir: &str) -> usize {
        let prefix = normalize_dir_prefix(dir);
        let st = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        st.files
            .keys()
            .filter(|k| {
                k.strip_prefix(&prefix)
                    .is_some_and(|rest| !rest.contains('/'))
            })
            .count()
    }
}

fn normalize_dir_prefix(dir: &str) -> String {
    if dir.ends_with('/') {
        dir.to_owned()
    } else {
        format!("{dir}/")
    }
}

fn has_file_ancestor(files: &HashMap<String, MemFile>, dir: &str) -> bool {
    let mut cur = dir.trim_end_matches('/');
    while !cur.is_empty() {
        if files.contains_key(cur) {
            return true;
        }
        match cur.rfind('/') {
            Some(idx) if idx > 0 => cur = &cur[..idx],
            _ => break,
        }
    }
    false
}

impl ThumbnailCacheFs for MemoryCacheFs {
    fn exists(&self, path: &str) -> bool {
        let st = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        st.files.contains_key(path)
    }

    fn is_file(&self, path: &str) -> bool {
        self.exists(path)
    }

    fn read(&self, path: &str) -> Option<Vec<u8>> {
        let st = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        st.files.get(path).map(|f| f.bytes.clone())
    }

    fn write_atomic(&self, dir: &str, path: &str, bytes: &[u8]) -> bool {
        let mut st = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if dir.is_empty() || has_file_ancestor(&st.files, dir) {
            return false;
        }
        st.next_mtime += 1;
        let mtime = st.next_mtime;
        st.files.insert(
            path.to_owned(),
            MemFile {
                bytes: bytes.to_vec(),
                mtime_secs: mtime,
            },
        );
        true
    }

    fn remove(&self, path: &str) -> bool {
        let mut st = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        st.files.remove(path).is_some()
    }

    fn mtime_secs(&self, path: &str) -> Option<i64> {
        let st = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        st.files.get(path).map(|f| f.mtime_secs)
    }

    fn set_mtime_secs(&self, path: &str, secs: i64) -> bool {
        let mut st = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(file) = st.files.get_mut(path) {
            file.mtime_secs = secs;
            true
        } else {
            false
        }
    }

    fn list_cache_files(&self, dir: &str) -> Vec<CacheFileInfo> {
        let prefix = normalize_dir_prefix(dir);
        let st = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        st.files
            .iter()
            .filter_map(|(k, v)| {
                let rest = k.strip_prefix(&prefix)?;
                if !rest.contains('/') && (rest.ends_with(".png") || rest.ends_with(".err")) {
                    Some(CacheFileInfo {
                        path: k.clone(),
                        size: v.bytes.len() as i64,
                        mtime_secs: v.mtime_secs,
                    })
                } else {
                    None
                }
            })
            .collect()
    }
}
