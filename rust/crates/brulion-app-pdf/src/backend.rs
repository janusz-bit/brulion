//! Narrow host traits and data types for PDF rendering, text extraction, links, outline, clock,
//! and host services (docs/RUST.md R7).
//!
//! No Qt, no PDF C library, no threads, and no direct file-system or clipboard access live here:
//! desktop (PDFium), Android (`PdfRenderer`), and browser builds plug in through [`PdfBackend`]
//! and [`PdfHost`]. Positions in [`PdfTextHit`] and [`PdfTextSelection`] are UTF-8 byte offsets
//! (R5); C++ or DOM facades convert to UTF-16 at the boundary.

use brulion_qt::geom::{Point, Rect, Size, qmax, qmin};
use brulion_util::pixels::Pixels;

/// The largest `max_side` accepted by [`pdf_page_pixels`] and thumbnail rendering.
pub const MAX_PDF_PAGE_SIDE: i32 = 8192;
/// The largest long side (in pixels) a full page may be drawn at (`PdfReader::render`'s `full`).
pub const MAX_PDF_FULL_SIDE: i32 = 32768;
/// The largest pixel count a single rendered tile may contain (16 MP, 64 MB).
pub const MAX_PDF_CLIP_PIXELS: i64 = 16_000_000;
/// Maximum search hits returned for a single page.
pub const MAX_PDF_HITS_PER_PAGE: usize = 500;
/// Maximum entries returned for a document's table of contents.
pub const MAX_PDF_OUTLINE_ITEMS: usize = 5000;
/// Maximum nesting depth of a document's table of contents.
pub const MAX_PDF_OUTLINE_DEPTH: usize = 32;
/// Maximum links returned for a single page.
pub const MAX_PDF_LINKS_PER_PAGE: usize = 500;
/// Longest password accepted when unlocking a protected PDF.
pub const MAX_PDF_PASSWORD_LENGTH: usize = 1024;
/// Longest outline title kept (in UTF-16 code units; longer ones end with `"…"`).
pub const MAX_PDF_TITLE_LENGTH: usize = 300;
/// Longest link URL kept (in UTF-16 code units).
pub const MAX_PDF_URL_LENGTH: usize = 2048;

/// Integer pixel dimensions (`QSize`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct IntSize {
    pub width: i32,
    pub height: i32,
}

impl IntSize {
    pub const fn new(width: i32, height: i32) -> Self {
        Self { width, height }
    }

    /// `QSize::isEmpty`: either dimension is `<= 0`.
    pub const fn is_empty(self) -> bool {
        self.width <= 0 || self.height <= 0
    }

    /// `QSize::isValid`: both dimensions are `>= 0`.
    pub const fn is_valid(self) -> bool {
        self.width >= 0 && self.height >= 0
    }

    /// Pixel count (`width * height` in `i64`), or `0` if empty.
    pub const fn area(self) -> i64 {
        if self.is_empty() {
            0
        } else {
            self.width as i64 * self.height as i64
        }
    }

    /// Dimensions of a [`Pixels`] buffer (clamped to `i32::MAX`).
    pub fn from_pixels(pixels: &Pixels) -> Self {
        if pixels.is_null() {
            Self::default()
        } else {
            Self::new(
                i32::try_from(pixels.width).unwrap_or(i32::MAX),
                i32::try_from(pixels.height).unwrap_or(i32::MAX),
            )
        }
    }
}

/// Integer pixel rectangle (`QRect`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct IntRect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl IntRect {
    pub const fn new(x: i32, y: i32, width: i32, height: i32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub const fn from_origin_size(size: IntSize) -> Self {
        Self::new(0, 0, size.width, size.height)
    }

    pub const fn size(self) -> IntSize {
        IntSize::new(self.width, self.height)
    }

    pub const fn is_null(self) -> bool {
        self.width == 0 && self.height == 0
    }

    pub const fn is_empty(self) -> bool {
        self.width <= 0 || self.height <= 0
    }

    /// `QRect::intersected`: overlap of two non-empty rectangles, or a null `IntRect` when disjoint.
    pub fn intersected(self, other: IntRect) -> IntRect {
        if self.is_empty() || other.is_empty() {
            return IntRect::default();
        }
        let l1 = i64::from(self.x);
        let r1 = l1 + i64::from(self.width);
        let t1 = i64::from(self.y);
        let b1 = t1 + i64::from(self.height);

        let l2 = i64::from(other.x);
        let r2 = l2 + i64::from(other.width);
        let t2 = i64::from(other.y);
        let b2 = t2 + i64::from(other.height);

        let left = l1.max(l2);
        let right = r1.min(r2);
        let top = t1.max(t2);
        let bottom = b1.min(b2);
        if left < right && top < bottom {
            IntRect::new(
                i32::try_from(left).unwrap_or(i32::MAX),
                i32::try_from(top).unwrap_or(i32::MAX),
                i32::try_from(right - left).unwrap_or(i32::MAX),
                i32::try_from(bottom - top).unwrap_or(i32::MAX),
            )
        } else {
            IntRect::default()
        }
    }

    /// `QRectF::toAlignedRect`: smallest integer rectangle enclosing `r`.
    pub fn to_aligned_rect(r: Rect) -> IntRect {
        let clamp_i32 = |v: f64| -> i32 {
            if !v.is_finite() {
                return 0;
            }
            v.clamp(f64::from(i32::MIN / 2), f64::from(i32::MAX / 2)) as i32
        };
        let xmin = clamp_i32(r.x.floor());
        let xmax = clamp_i32((r.x + r.w).ceil());
        let ymin = clamp_i32(r.y.floor());
        let ymax = clamp_i32((r.y + r.h).ceil());
        IntRect::new(
            xmin,
            ymin,
            xmax.saturating_sub(xmin),
            ymax.saturating_sub(ymin),
        )
    }
}

/// `QRectF::intersected`: overlap of two rectangles, or a null [`Rect`] when disjoint or null.
pub fn rect_intersected(a: Rect, b: Rect) -> Rect {
    if a.is_null() || b.is_null() {
        return Rect::default();
    }
    let a = a.normalized();
    let b = b.normalized();
    let left = qmax(a.left(), b.left());
    let right = qmin(a.right(), b.right());
    let top = qmax(a.top(), b.top());
    let bottom = qmin(a.bottom(), b.bottom());
    if left < right && top < bottom {
        Rect::new(left, top, right - left, bottom - top)
    } else {
        Rect::default()
    }
}

/// The 16×16 light-grey placeholder (`#e8eaed`, opaque RGBA) shown for a page that failed to draw.
pub fn failed_picture() -> Pixels {
    let width = 16u32;
    let height = 16u32;
    let mut rgba = Vec::with_capacity((width * height * 4) as usize);
    for _ in 0..(width * height) {
        rgba.extend_from_slice(&[0xe8, 0xea, 0xed, 0xff]);
    }
    Pixels {
        width,
        height,
        rgba,
    }
}

/// Pixel size of a page of `points` with its long side `max_side` (clamped to
/// `1..=MAX_PDF_PAGE_SIDE`, each side at least 1; empty for invalid or empty `points`).
///
/// Mirrors `brulion::platform::pdfPagePixels`.
pub fn pdf_page_pixels(points: Size, max_side: i32) -> IntSize {
    if !points.width.is_finite()
        || !points.height.is_finite()
        || points.width <= 0.0
        || points.height <= 0.0
    {
        return IntSize::default();
    }
    let side = max_side.clamp(1, MAX_PDF_PAGE_SIDE);
    let k = f64::from(side) / qmax(points.width, points.height);
    let w = ((points.width * k).round() as i64).clamp(1, i64::from(side)) as i32;
    let h = ((points.height * k).round() as i64).clamp(1, i64::from(side)) as i32;
    IntSize::new(w, h)
}

/// Resolution (DPI) that renders a page of `points` at `pixels`, capped so the long side never
/// exceeds [`MAX_PDF_PAGE_SIDE`]. Returns `0.0` for invalid or empty inputs.
///
/// Mirrors `brulion::platform::pdfRenderDpi`.
pub fn pdf_render_dpi(points: Size, pixels: IntSize) -> f64 {
    if !points.width.is_finite()
        || !points.height.is_finite()
        || points.width <= 0.0
        || points.height <= 0.0
        || pixels.is_empty()
    {
        return 0.0;
    }
    let dpi = 72.0
        * qmax(
            f64::from(pixels.width) / points.width,
            f64::from(pixels.height) / points.height,
        );
    qmin(
        dpi,
        72.0 * f64::from(MAX_PDF_PAGE_SIDE) / qmax(points.width, points.height),
    )
}

/// Shared render bounds check (`PdfReader::clipOf`): validates `full` against [`MAX_PDF_FULL_SIDE`],
/// intersects `clip` (empty means whole page) with `full`, and verifies the pixel budget
/// [`MAX_PDF_CLIP_PIXELS`]. Returns an empty [`IntRect`] when nothing may be drawn.
pub fn clip_of(full: IntSize, clip: IntRect) -> IntRect {
    if full.is_empty() || full.width.max(full.height) > MAX_PDF_FULL_SIDE {
        return IntRect::default();
    }
    let page = IntRect::from_origin_size(full);
    let wanted = if clip.is_empty() {
        page
    } else {
        clip.intersected(page)
    };
    if wanted.is_empty() || wanted.size().area() > MAX_PDF_CLIP_PIXELS {
        return IntRect::default();
    }
    wanted
}

/// Capabilities reported by a [`PdfBackend`] (mirrors `pdfAvailable`, `pdfTextAvailable`,
/// `pdfSelectionAvailable`, `pdfPasswordAvailable`, `pdfBackendName`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PdfCapabilities {
    pub available: bool,
    pub text: bool,
    pub selection: bool,
    pub password: bool,
    pub backend_name: String,
}

impl Default for PdfCapabilities {
    fn default() -> Self {
        Self {
            available: false,
            text: false,
            selection: false,
            password: false,
            backend_name: "none".to_owned(),
        }
    }
}

/// Document open metadata (`platform::PdfInfo`).
#[derive(Debug, Clone, PartialEq)]
pub struct PdfInfo {
    /// Page count (`-1` when the file cannot be read as a PDF).
    pub pages: i32,
    /// Page sizes in points (rotation applied); opening fills only the first page's size.
    pub page_points: Vec<Size>,
    /// Diagnostic error text when opening fails.
    pub error: String,
    /// Whether the file requires a password.
    pub locked: bool,
}

impl Default for PdfInfo {
    fn default() -> Self {
        Self {
            pages: -1,
            page_points: Vec::new(),
            error: String::new(),
            locked: false,
        }
    }
}

/// A search match on a page (`platform::PdfTextHit`).
///
/// `start` and `length` are UTF-8 byte offsets into [`PdfReader::page_text`] (R5); `rects` are in
/// points (top-left origin, rotation applied).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PdfTextHit {
    pub start: usize,
    pub length: usize,
    pub rects: Vec<Rect>,
}

/// Text selected on a page (`platform::PdfTextSelection`).
///
/// `start` and `length` are UTF-8 byte offsets into [`PdfReader::page_text`] (`start: None` when
/// empty); `rects` are in points (top-left origin, rotation applied), one per line.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PdfTextSelection {
    pub start: Option<usize>,
    pub length: usize,
    pub text: String,
    pub rects: Vec<Rect>,
}

impl PdfTextSelection {
    pub fn is_empty(&self) -> bool {
        self.start.is_none() || self.length == 0
    }
}

/// An entry in a PDF's table of contents (`platform::PdfOutlineItem`).
#[derive(Debug, Clone, PartialEq)]
pub struct PdfOutlineItem {
    /// Cleaned title (see [`crate::search::pdf_clean_title`]).
    pub title: String,
    /// 0 for top-level entries.
    pub level: i32,
    /// 1-based target page; `0` means no destination.
    pub page: i32,
    /// Target vertical offset as a fraction of the page height, or `-1.0` for page top.
    pub top: f64,
}

impl Default for PdfOutlineItem {
    fn default() -> Self {
        Self {
            title: String::new(),
            level: 0,
            page: 0,
            top: -1.0,
        }
    }
}

/// A clickable link on a PDF page (`platform::PdfLink`).
#[derive(Debug, Clone, PartialEq)]
pub struct PdfLink {
    /// Link rectangle in points (top-left origin, rotation applied).
    pub rect: Rect,
    /// 1-based target page for internal links (`0` for external links).
    pub page: i32,
    /// Target vertical fraction on `page`, or `-1.0` for page top.
    pub top: f64,
    /// Allowed external address (`http://`, `https://`, `mailto:`), or empty for internal links.
    pub url: String,
}

impl Default for PdfLink {
    fn default() -> Self {
        Self {
            rect: Rect::default(),
            page: 0,
            top: -1.0,
            url: String::new(),
        }
    }
}

/// An open PDF document leased to one worker at a time (`platform::PdfReader`).
pub trait PdfReader {
    fn page_count(&self) -> i32;
    /// Size of 1-based `page` in points (rotation applied); empty when unreadable.
    fn page_size(&mut self, page: i32) -> Size;
    /// Renders 1-based `page` scaled to `full` pixels, clipped to `clip` (empty: whole page).
    fn render(&mut self, page: i32, full: IntSize, clip: IntRect) -> Pixels;
    /// Extracted reading-order text of 1-based `page` (empty if none or unavailable).
    fn page_text(&mut self, page: i32) -> String;
    /// Searches 1-based `page` for `query`, returning up to `max_hits` matches left-to-right.
    fn find(&mut self, page: i32, query: &str, max_hits: usize) -> Vec<PdfTextHit>;

    /// Selects text between `from` and `to` (in points, top-left origin, either order).
    fn select_text(&mut self, _page: i32, _from: Point, _to: Point) -> PdfTextSelection {
        PdfTextSelection::default()
    }

    /// Selects the UTF-8 byte range `[start, start + length)` of `page_text(page)`.
    fn select_range(&mut self, _page: i32, _start: usize, _length: usize) -> PdfTextSelection {
        PdfTextSelection::default()
    }

    /// Table of contents in depth-first order.
    fn outline(&mut self) -> Vec<PdfOutlineItem> {
        Vec::new()
    }

    /// Links on 1-based `page`.
    fn links(&mut self, _page: i32) -> Vec<PdfLink> {
        Vec::new()
    }

    /// Called when a lease is handed to the calling thread.
    fn attach_to_current_thread(&mut self) {}

    /// Called right before a lease is returned to the pool.
    fn detach_from_thread(&mut self) {}

    /// Whether the underlying session was lost and must not be reused.
    fn lost(&self) -> bool {
        false
    }
}

/// Factory for opening PDF documents (desktop PDFium, Android `PdfRenderer`, or test double).
pub trait PdfBackend: Send + Sync {
    fn capabilities(&self) -> PdfCapabilities;
    /// Opens `file` with optional `password` (empty string for none).
    ///
    /// On success returns the reader and [`PdfInfo`] (page count + first page size).
    /// On failure returns [`PdfInfo`] describing why (`locked`, `pages`, `error`).
    fn open(
        &self,
        file: &str,
        password: &str,
    ) -> Result<(Box<dyn PdfReader + Send>, PdfInfo), PdfInfo>;
}

/// Monotonic millisecond clock lent by the host (used for pool idle expiry and search batching).
pub trait MonotonicClock: Send + Sync {
    fn now_ms(&self) -> i64;
}

/// Narrow host interface for UI-free operations outside PDF rendering (file existence, clipboard,
/// clocks).
pub trait PdfHost {
    /// Whether `path` exists and is a regular file (`QFileInfo(file).isFile()`).
    fn file_exists(&self, path: &str) -> bool;
    /// Places `text` on the system clipboard; returns `false` if unavailable.
    fn copy_to_clipboard(&self, text: &str) -> bool;
    /// Monotonic time in milliseconds.
    fn now_ms(&self) -> i64;
    /// Current UTC wall-clock time in seconds since Unix epoch (used for thumbnail touch check).
    fn utc_now_secs(&self) -> i64;
}
