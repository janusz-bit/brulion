//! In-memory test doubles for [`PdfBackend`], [`PdfReader`], [`PdfHost`], [`MonotonicClock`], and
//! [`UtcClock`].

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Mutex};

use brulion_qt::geom::{Point, Rect, Size};
use brulion_util::pixels::Pixels;

use crate::annotations::outline_items_from_pdf_bytes;
use crate::backend::{
    IntRect, IntSize, MonotonicClock, PdfBackend, PdfCapabilities, PdfHost, PdfInfo, PdfLink,
    PdfOutlineItem, PdfReader, PdfTextHit, PdfTextSelection, clip_of,
};
use crate::search::{
    PdfTextRange, find_pdf_text, pdf_copy_text, pdf_link_url_allowed, pdf_range_between,
    pdf_range_rects, pdf_range_rects_for_text,
};
use crate::thumbnails::UtcClock;

/// Controllable virtual clock implementing both [`MonotonicClock`] and [`UtcClock`].
#[derive(Debug, Default)]
pub struct FakeClock {
    monotonic_ms: AtomicI64,
    utc_secs: AtomicI64,
}

impl FakeClock {
    pub fn new(monotonic_ms: i64, utc_secs: i64) -> Self {
        Self {
            monotonic_ms: AtomicI64::new(monotonic_ms),
            utc_secs: AtomicI64::new(utc_secs),
        }
    }

    pub fn advance_ms(&self, delta: i64) {
        self.monotonic_ms.fetch_add(delta, Ordering::AcqRel);
    }

    pub fn advance_secs(&self, delta: i64) {
        self.utc_secs.fetch_add(delta, Ordering::AcqRel);
    }

    pub fn set_utc_secs(&self, secs: i64) {
        self.utc_secs.store(secs, Ordering::Release);
    }
}

impl MonotonicClock for FakeClock {
    fn now_ms(&self) -> i64 {
        self.monotonic_ms.load(Ordering::Acquire)
    }
}

impl UtcClock for FakeClock {
    fn utc_now_secs(&self) -> i64 {
        self.utc_secs.load(Ordering::Acquire)
    }
}

/// In-memory [`PdfHost`] for unit and integration tests.
#[derive(Debug)]
pub struct FakePdfHost {
    files: RefCell<HashSet<String>>,
    clipboard: RefCell<String>,
    clipboard_available: Cell<bool>,
    clock: Arc<FakeClock>,
}

impl FakePdfHost {
    pub fn new(clock: Arc<FakeClock>) -> Self {
        Self {
            files: RefCell::new(HashSet::new()),
            clipboard: RefCell::new(String::new()),
            clipboard_available: Cell::new(true),
            clock,
        }
    }

    pub fn add_file(&self, path: impl Into<String>) {
        self.files.borrow_mut().insert(path.into());
    }

    pub fn remove_file(&self, path: &str) {
        self.files.borrow_mut().remove(path);
    }

    pub fn clipboard_text(&self) -> String {
        self.clipboard.borrow().clone()
    }

    pub fn set_clipboard_available(&self, available: bool) {
        self.clipboard_available.set(available);
    }
}

impl PdfHost for FakePdfHost {
    fn file_exists(&self, path: &str) -> bool {
        self.files.borrow().contains(path)
    }

    fn copy_to_clipboard(&self, text: &str) -> bool {
        if !self.clipboard_available.get() {
            return false;
        }
        *self.clipboard.borrow_mut() = text.to_owned();
        true
    }

    fn now_ms(&self) -> i64 {
        self.clock.now_ms()
    }

    fn utc_now_secs(&self) -> i64 {
        self.clock.utc_now_secs()
    }
}

/// One synthetic page inside a [`FakeDocument`].
#[derive(Debug, Clone)]
pub struct FakePage {
    pub size: Size,
    pub text: String,
    /// Per-UTF-16-unit bounding boxes in PDF points (top-left origin).
    pub char_boxes: Vec<Rect>,
    pub links: Vec<PdfLink>,
    /// RGBA fill color for rendered images (default opaque white).
    pub fill: [u8; 4],
    /// When true, `render()` returns a null [`Pixels`] to simulate a broken page.
    pub fail_render: bool,
}

impl FakePage {
    /// Blank white page of `size` points with no text.
    pub fn blank(size: Size) -> Self {
        Self {
            size,
            text: String::new(),
            char_boxes: Vec::new(),
            links: Vec::new(),
            fill: [255, 255, 255, 255],
            fail_render: false,
        }
    }

    /// Single-line text page with uniformly spaced per-UTF-16-unit boxes in points.
    pub fn with_line(
        size: Size,
        text: impl Into<String>,
        start_x: f64,
        top_y: f64,
        char_width: f64,
        line_height: f64,
    ) -> Self {
        let text = text.into();
        let mut char_boxes = Vec::new();
        let mut x = start_x;
        for c in text.chars() {
            let b = if c.is_whitespace() {
                Rect::default()
            } else {
                Rect::new(x, top_y, char_width, line_height)
            };
            for _ in 0..c.len_utf16() {
                char_boxes.push(b);
            }
            x += char_width;
        }
        Self {
            size,
            text,
            char_boxes,
            links: Vec::new(),
            fill: [255, 255, 255, 255],
            fail_render: false,
        }
    }
}

/// Synthetic PDF document served by [`FakePdfBackend`].
#[derive(Debug, Clone, Default)]
pub struct FakeDocument {
    pub pages: Vec<FakePage>,
    pub outline: Vec<PdfOutlineItem>,
    /// Required user password (`None` means unprotected).
    pub password: Option<String>,
    /// When true, opening fails with an unreadable error.
    pub unreadable: bool,
    /// When true, `PdfReader::lost()` returns true.
    pub lost: bool,
}

impl FakeDocument {
    /// Populates `outline` by parsing real PDF bytes with [`outline_items_from_pdf_bytes`].
    pub fn set_outline_from_pdf_bytes(&mut self, pdf: &[u8]) {
        self.outline = outline_items_from_pdf_bytes(pdf);
    }
}

/// In-memory [`PdfBackend`] serving registered [`FakeDocument`]s.
#[derive(Debug)]
pub struct FakePdfBackend {
    capabilities: Mutex<PdfCapabilities>,
    docs: Mutex<HashMap<String, FakeDocument>>,
}

impl Default for FakePdfBackend {
    fn default() -> Self {
        Self::new()
    }
}

impl FakePdfBackend {
    pub fn new() -> Self {
        Self {
            capabilities: Mutex::new(PdfCapabilities {
                available: true,
                text: true,
                selection: true,
                password: true,
                backend_name: "FakePdf".to_owned(),
            }),
            docs: Mutex::new(HashMap::new()),
        }
    }

    pub fn set_capabilities(&self, caps: PdfCapabilities) {
        let mut guard = self
            .capabilities
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *guard = caps;
    }

    pub fn insert(&self, path: impl Into<String>, doc: FakeDocument) {
        let mut guard = self
            .docs
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        guard.insert(path.into(), doc);
    }

    pub fn remove(&self, path: &str) {
        let mut guard = self
            .docs
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        guard.remove(path);
    }
}

/// Converts a UTF-16 code-unit range into a valid UTF-8 byte range in `text`.
fn utf16_range_to_utf8(text: &str, range: PdfTextRange) -> PdfTextRange {
    let target_start = range.start;
    let target_end = range.end();
    let mut pos = 0usize;
    let mut b_start = text.len();
    let mut b_end = text.len();
    let mut found_start = false;
    let mut found_end = false;
    for (byte_idx, c) in text.char_indices() {
        if !found_start && pos >= target_start {
            b_start = byte_idx;
            found_start = true;
        }
        if !found_end && pos >= target_end {
            b_end = byte_idx;
            found_end = true;
            break;
        }
        pos += c.len_utf16();
    }
    if !found_start {
        b_start = text.len();
    }
    if !found_end {
        b_end = text.len();
    }
    PdfTextRange::new(b_start, b_end.saturating_sub(b_start))
}

#[derive(Debug)]
struct FakePdfReader {
    doc: FakeDocument,
    caps: PdfCapabilities,
    lost: AtomicBool,
}

impl PdfReader for FakePdfReader {
    fn page_count(&self) -> i32 {
        self.doc.pages.len() as i32
    }

    fn page_size(&mut self, page: i32) -> Size {
        if page < 1 {
            return Size::default();
        }
        self.doc
            .pages
            .get((page - 1) as usize)
            .map_or(Size::default(), |p| p.size)
    }

    fn render(&mut self, page: i32, full: IntSize, clip: IntRect) -> Pixels {
        if page < 1 {
            return Pixels::default();
        }
        let Some(p) = self.doc.pages.get((page - 1) as usize) else {
            return Pixels::default();
        };
        if p.fail_render {
            return Pixels::default();
        }
        let wanted = clip_of(full, clip);
        if wanted.is_empty() {
            return Pixels::default();
        }
        let w = wanted.width as u32;
        let h = wanted.height as u32;
        let count = (w as usize) * (h as usize);
        let mut rgba = Vec::with_capacity(count * 4);
        for _ in 0..count {
            rgba.extend_from_slice(&p.fill);
        }
        Pixels {
            width: w,
            height: h,
            rgba,
        }
    }

    fn page_text(&mut self, page: i32) -> String {
        if !self.caps.text || page < 1 {
            return String::new();
        }
        self.doc
            .pages
            .get((page - 1) as usize)
            .map_or_else(String::new, |p| p.text.clone())
    }

    fn find(&mut self, page: i32, query: &str, max_hits: usize) -> Vec<PdfTextHit> {
        if !self.caps.text || page < 1 {
            return Vec::new();
        }
        let Some(p) = self.doc.pages.get((page - 1) as usize) else {
            return Vec::new();
        };
        find_pdf_text(&p.text, query, max_hits)
            .into_iter()
            .map(|r| PdfTextHit {
                start: r.start,
                length: r.length,
                rects: pdf_range_rects_for_text(&p.text, &p.char_boxes, r),
            })
            .collect()
    }

    fn select_text(&mut self, page: i32, from: Point, to: Point) -> PdfTextSelection {
        if !self.caps.selection || page < 1 {
            return PdfTextSelection::default();
        }
        let Some(p) = self.doc.pages.get((page - 1) as usize) else {
            return PdfTextSelection::default();
        };
        let u16_range = pdf_range_between(&p.char_boxes, from, to);
        if u16_range.is_empty() {
            return PdfTextSelection::default();
        }
        let byte_range = utf16_range_to_utf8(&p.text, u16_range);
        if byte_range.is_empty() {
            return PdfTextSelection::default();
        }
        let slice = &p.text[byte_range.start..byte_range.end()];
        let text = pdf_copy_text(slice);
        if text.is_empty() {
            return PdfTextSelection::default();
        }
        PdfTextSelection {
            start: Some(byte_range.start),
            length: byte_range.length,
            text,
            rects: pdf_range_rects(&p.char_boxes, u16_range),
        }
    }

    fn select_range(&mut self, page: i32, start: usize, length: usize) -> PdfTextSelection {
        if !self.caps.selection || page < 1 {
            return PdfTextSelection::default();
        }
        let Some(p) = self.doc.pages.get((page - 1) as usize) else {
            return PdfTextSelection::default();
        };
        if start >= p.text.len() || length == 0 {
            return PdfTextSelection::default();
        }
        let mut b0 = start.min(p.text.len());
        while b0 > 0 && !p.text.is_char_boundary(b0) {
            b0 -= 1;
        }
        let mut b1 = start.saturating_add(length).min(p.text.len());
        while b1 < p.text.len() && !p.text.is_char_boundary(b1) {
            b1 += 1;
        }
        if b1 <= b0 {
            return PdfTextSelection::default();
        }
        let range = PdfTextRange::new(b0, b1 - b0);
        let text = pdf_copy_text(&p.text[b0..b1]);
        if text.is_empty() {
            return PdfTextSelection::default();
        }
        PdfTextSelection {
            start: Some(b0),
            length: b1 - b0,
            text,
            rects: pdf_range_rects_for_text(&p.text, &p.char_boxes, range),
        }
    }

    fn outline(&mut self) -> Vec<PdfOutlineItem> {
        self.doc.outline.clone()
    }

    fn links(&mut self, page: i32) -> Vec<PdfLink> {
        if page < 1 {
            return Vec::new();
        }
        let Some(p) = self.doc.pages.get((page - 1) as usize) else {
            return Vec::new();
        };
        p.links
            .iter()
            .filter(|l| l.url.is_empty() || pdf_link_url_allowed(&l.url))
            .cloned()
            .collect()
    }

    fn lost(&self) -> bool {
        self.lost.load(Ordering::Acquire)
    }
}

impl PdfBackend for FakePdfBackend {
    fn capabilities(&self) -> PdfCapabilities {
        self.capabilities
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    fn open(
        &self,
        file: &str,
        password: &str,
    ) -> Result<(Box<dyn PdfReader + Send>, PdfInfo), PdfInfo> {
        let caps = self.capabilities();
        if !caps.available {
            return Err(PdfInfo {
                pages: -1,
                error: "unavailable".to_owned(),
                ..PdfInfo::default()
            });
        }
        let doc = {
            let guard = self
                .docs
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            guard.get(file).cloned()
        };
        let Some(doc) = doc else {
            return Err(PdfInfo {
                pages: -1,
                error: "cannot open".to_owned(),
                ..PdfInfo::default()
            });
        };
        if doc.unreadable {
            return Err(PdfInfo {
                pages: -1,
                error: "unreadable".to_owned(),
                ..PdfInfo::default()
            });
        }
        if let Some(expected) = &doc.password
            && (!caps.password || password != expected)
        {
            return Err(PdfInfo {
                pages: -1,
                locked: true,
                error: "locked".to_owned(),
                ..PdfInfo::default()
            });
        }
        if doc.pages.is_empty() {
            return Err(PdfInfo {
                pages: 0,
                error: "no pages".to_owned(),
                ..PdfInfo::default()
            });
        }
        let info = PdfInfo {
            pages: doc.pages.len() as i32,
            page_points: vec![doc.pages[0].size],
            error: String::new(),
            locked: false,
        };
        let lost = AtomicBool::new(doc.lost);
        Ok((Box::new(FakePdfReader { doc, caps, lost }), info))
    }
}
