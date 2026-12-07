//! Host seams for the drawing editor (`DrawingHost`) and backdrop preparation (`BackdropHost`),
//! plus in-memory fake hosts ([`FakeDrawingHost`], [`FakeBackdropHost`]) for unit and integration
//! tests without Qt, disk I/O, system clipboard, image codecs or PDF libraries.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::fmt;
use std::rc::Rc;

use brulion_drawing::edit::{EditStamp, TextMetrics, random_edit_stamp};
use brulion_drawing::geom::Size;
use brulion_util::pixels::Pixels;

use crate::render::TextFontConfig;

/// File metadata queried by [`BackdropHost::file_metadata`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FileMeta {
    pub is_file: bool,
    pub size: u64,
    pub modified_ms: i64,
}

/// PDF document metadata queried by [`BackdropHost::pdf_info`] (`platform::PdfInfo`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PdfInfo {
    /// Number of pages, or `-1` when unreadable.
    pub pages: i32,
    /// Password-protected PDF.
    pub locked: bool,
    /// Page 1 size in PDF points, when known.
    pub first_page_points: Option<Size>,
}

impl Default for PdfInfo {
    fn default() -> Self {
        PdfInfo {
            pages: -1,
            locked: false,
            first_page_points: None,
        }
    }
}

/// Platform services needed by [`crate::canvas::DrawingCanvas`].
///
/// All methods take `&self` so one host can be shared via `Rc<dyn DrawingHost>`.
pub trait DrawingHost {
    /// Wall-clock milliseconds since the Unix epoch (`QDateTime::currentMSecsSinceEpoch`).
    fn now_ms(&self) -> i64;

    /// Monotonic clock in milliseconds (`QElapsedTimer::elapsed`).
    fn monotonic_ms(&self) -> u64;

    /// Plain text currently on the system clipboard (`QClipboard::text`).
    fn clipboard_text(&self) -> String {
        String::new()
    }

    /// Writes plain text to the system clipboard (`QClipboard::setText`).
    fn set_clipboard_text(&self, _text: &str) {}

    /// Configured UI and monospace font families (`drawingrender.h` `setTextFonts`).
    fn text_fonts(&self) -> TextFontConfig {
        TextFontConfig::default()
    }

    /// Fallback sans-serif family (`QGuiApplication::font().family()`).
    fn default_sans_font(&self) -> String {
        "sans-serif".to_owned()
    }

    /// Fallback monospace family (`QFontDatabase::systemFont(FixedFont).family()`).
    fn default_mono_font(&self) -> String {
        "monospace".to_owned()
    }

    /// Line-width metrics for text layout (`drawingrender.h` `textMetrics`).
    /// The default falls back to `0.55 × font_size` per UTF-16 code unit.
    fn text_metrics(&self) -> TextMetrics {
        TextMetrics::default()
    }

    /// Decodes an embedded raster or SVG into premultiplied RGBA8 [`Pixels`]
    /// (`drawingrender.cpp` `decodePicture`).
    fn decode_picture(
        &self,
        _bytes: &[u8],
        _mime_type: &str,
        _max_size: Option<(u32, u32)>,
    ) -> Option<Pixels> {
        None
    }

    /// Encodes opaque [`Pixels`] as JPEG at `quality` (1–100) for dark-mode backdrop export.
    fn encode_jpeg(&self, _pixels: &Pixels, _quality: u8) -> Option<Vec<u8>> {
        None
    }

    /// Produces an [`EditStamp`] for a new edit at [`Self::now_ms`].
    fn edit_stamp(&self) -> EditStamp {
        random_edit_stamp(self.now_ms())
    }
}

/// Platform services needed by [`crate::backdrops`] (file resolution, raster/SVG decoding,
/// JPEG encoding, PDF page rendering, browser attachment import).
pub trait BackdropHost {
    /// Resolves a vault-relative path to an absolute host path (`DrawingBackdrops::resolve`).
    fn resolve_path(&self, vault_path: &str) -> Option<String>;

    /// Queries metadata for `absolute_path`.
    fn file_metadata(&self, absolute_path: &str) -> Option<FileMeta>;

    /// Reads up to `max_bytes` from `absolute_path`; returns `None` if missing, unreadable,
    /// or larger than `max_bytes`.
    fn read_file(&self, absolute_path: &str, max_bytes: usize) -> Option<Vec<u8>>;

    /// Decodes a raster image (applying EXIF orientation and optionally scaling its long side
    /// down to `max_side`).
    fn decode_raster(&self, bytes: &[u8], max_side: Option<u32>) -> Option<Pixels>;

    /// Rasterizes an SVG document with its long side scaled to `long_side` pixels.
    fn rasterize_svg(&self, bytes: &[u8], long_side: u32) -> Option<Pixels>;

    /// Encodes opaque [`Pixels`] as JPEG at `quality` (1–100).
    fn encode_jpeg(&self, pixels: &Pixels, quality: u8) -> Option<Vec<u8>>;

    /// Whether PDF rendering is available on this platform (`platform::pdfAvailable`).
    fn pdf_available(&self) -> bool;

    /// Returns page count, lock state and first-page point size (`platform::pdfInfo`).
    fn pdf_info(&self, absolute_path: &str) -> PdfInfo;

    /// Renders 1-based PDF `page` with its long side at `long_side` pixels
    /// (`platform::renderPdfPage`).
    fn render_pdf_page(&self, absolute_path: &str, page: i32, long_side: u32) -> Option<Pixels>;

    /// Wall-clock milliseconds since the Unix epoch.
    fn now_ms(&self) -> i64;

    /// Imports a browser-picked file into the vault, returning its vault path.
    fn import_attachment(&self, _name: &str, _bytes: &[u8]) -> Option<String> {
        None
    }
}

/// Callback type used by fake hosts to simulate JPEG encoding in tests.
pub type JpegEncoderFn = Rc<dyn Fn(&Pixels, u8) -> Option<Vec<u8>>>;

/// In-memory [`DrawingHost`] for tests and headless usage.
pub struct FakeDrawingHost {
    now_ms: Cell<i64>,
    monotonic_ms: Cell<u64>,
    clipboard: RefCell<String>,
    fonts: RefCell<TextFontConfig>,
    default_sans: RefCell<String>,
    default_mono: RefCell<String>,
    decoded_pictures: RefCell<HashMap<Vec<u8>, Pixels>>,
    jpeg_encoder: RefCell<Option<JpegEncoderFn>>,
}

impl fmt::Debug for FakeDrawingHost {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FakeDrawingHost")
            .field("now_ms", &self.now_ms.get())
            .field("monotonic_ms", &self.monotonic_ms.get())
            .field("clipboard_len", &self.clipboard.borrow().len())
            .field("fonts", &self.fonts.borrow())
            .field("decoded_pictures", &self.decoded_pictures.borrow().len())
            .finish()
    }
}

impl Default for FakeDrawingHost {
    fn default() -> Self {
        Self::new()
    }
}

impl FakeDrawingHost {
    pub fn new() -> Self {
        FakeDrawingHost {
            now_ms: Cell::new(0),
            monotonic_ms: Cell::new(0),
            clipboard: RefCell::new(String::new()),
            fonts: RefCell::new(TextFontConfig::default()),
            default_sans: RefCell::new("sans-serif".to_owned()),
            default_mono: RefCell::new("monospace".to_owned()),
            decoded_pictures: RefCell::new(HashMap::new()),
            jpeg_encoder: RefCell::new(None),
        }
    }

    pub fn set_now_ms(&self, ms: i64) {
        self.now_ms.set(ms);
    }

    pub fn set_monotonic_ms(&self, ms: u64) {
        self.monotonic_ms.set(ms);
    }

    pub fn advance_monotonic_ms(&self, delta: u64) {
        self.monotonic_ms
            .set(self.monotonic_ms.get().saturating_add(delta));
    }

    pub fn set_fonts(&self, sans: impl Into<String>, mono: impl Into<String>) {
        *self.fonts.borrow_mut() = TextFontConfig::new(sans, mono);
    }

    pub fn set_default_fonts(&self, sans: impl Into<String>, mono: impl Into<String>) {
        *self.default_sans.borrow_mut() = sans.into();
        *self.default_mono.borrow_mut() = mono.into();
    }

    pub fn register_picture(&self, encoded_bytes: Vec<u8>, pixels: Pixels) {
        self.decoded_pictures
            .borrow_mut()
            .insert(encoded_bytes, pixels);
    }

    pub fn set_jpeg_encoder(&self, encoder: Option<JpegEncoderFn>) {
        *self.jpeg_encoder.borrow_mut() = encoder;
    }
}

impl DrawingHost for FakeDrawingHost {
    fn now_ms(&self) -> i64 {
        self.now_ms.get()
    }

    fn monotonic_ms(&self) -> u64 {
        self.monotonic_ms.get()
    }

    fn clipboard_text(&self) -> String {
        self.clipboard.borrow().clone()
    }

    fn set_clipboard_text(&self, text: &str) {
        *self.clipboard.borrow_mut() = text.to_owned();
    }

    fn text_fonts(&self) -> TextFontConfig {
        self.fonts.borrow().clone()
    }

    fn default_sans_font(&self) -> String {
        self.default_sans.borrow().clone()
    }

    fn default_mono_font(&self) -> String {
        self.default_mono.borrow().clone()
    }

    fn decode_picture(
        &self,
        bytes: &[u8],
        _mime_type: &str,
        _max_size: Option<(u32, u32)>,
    ) -> Option<Pixels> {
        self.decoded_pictures.borrow().get(bytes).cloned()
    }

    fn encode_jpeg(&self, pixels: &Pixels, quality: u8) -> Option<Vec<u8>> {
        self.jpeg_encoder
            .borrow()
            .as_ref()
            .and_then(|f| f(pixels, quality))
    }
}

/// An in-memory file stored in [`FakeBackdropHost`].
#[derive(Debug, Clone)]
pub struct FakeFile {
    pub bytes: Vec<u8>,
    pub modified_ms: i64,
    pub is_file: bool,
}

/// An in-memory PDF document stored in [`FakeBackdropHost`].
#[derive(Debug, Clone, Default)]
pub struct FakePdf {
    pub info: PdfInfo,
    pub pages: HashMap<i32, Pixels>,
}

/// In-memory [`BackdropHost`] for testing backdrop preparation and jobs.
pub struct FakeBackdropHost {
    root: RefCell<String>,
    resolver_enabled: Cell<bool>,
    files: RefCell<HashMap<String, FakeFile>>,
    rasters: RefCell<HashMap<Vec<u8>, Pixels>>,
    svgs: RefCell<HashMap<Vec<u8>, Pixels>>,
    pdf_available: Cell<bool>,
    pdfs: RefCell<HashMap<String, FakePdf>>,
    now_ms: Cell<i64>,
    jpeg_encoder: RefCell<Option<JpegEncoderFn>>,
    imported: RefCell<Vec<(String, Vec<u8>)>>,
}

impl fmt::Debug for FakeBackdropHost {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FakeBackdropHost")
            .field("root", &self.root.borrow())
            .field("pdf_available", &self.pdf_available.get())
            .field("files", &self.files.borrow().len())
            .field("pdfs", &self.pdfs.borrow().len())
            .finish()
    }
}

impl Default for FakeBackdropHost {
    fn default() -> Self {
        Self::new("/vault")
    }
}

impl FakeBackdropHost {
    pub fn new(root: impl Into<String>) -> Self {
        FakeBackdropHost {
            root: RefCell::new(root.into()),
            resolver_enabled: Cell::new(true),
            files: RefCell::new(HashMap::new()),
            rasters: RefCell::new(HashMap::new()),
            svgs: RefCell::new(HashMap::new()),
            pdf_available: Cell::new(true),
            pdfs: RefCell::new(HashMap::new()),
            now_ms: Cell::new(1_761_568_000_000),
            jpeg_encoder: RefCell::new(None),
            imported: RefCell::new(Vec::new()),
        }
    }

    pub fn set_resolver_enabled(&self, enabled: bool) {
        self.resolver_enabled.set(enabled);
    }

    pub fn set_pdf_available(&self, available: bool) {
        self.pdf_available.set(available);
    }

    pub fn set_now_ms(&self, ms: i64) {
        self.now_ms.set(ms);
    }

    pub fn set_jpeg_encoder(&self, encoder: Option<JpegEncoderFn>) {
        *self.jpeg_encoder.borrow_mut() = encoder;
    }

    pub fn add_file(&self, vault_path: &str, bytes: Vec<u8>, modified_ms: i64) -> String {
        let abs = format!(
            "{}/{}",
            self.root.borrow(),
            vault_path.trim_start_matches('/')
        );
        self.files.borrow_mut().insert(
            abs.clone(),
            FakeFile {
                bytes,
                modified_ms,
                is_file: true,
            },
        );
        abs
    }

    pub fn register_raster(&self, bytes: Vec<u8>, pixels: Pixels) {
        self.rasters.borrow_mut().insert(bytes, pixels);
    }

    pub fn register_svg(&self, bytes: Vec<u8>, pixels: Pixels) {
        self.svgs.borrow_mut().insert(bytes, pixels);
    }

    pub fn add_pdf(&self, vault_path: &str, pdf: FakePdf, modified_ms: i64) -> String {
        let abs = self.add_file(vault_path, b"%PDF-1.7\n".to_vec(), modified_ms);
        self.pdfs.borrow_mut().insert(abs.clone(), pdf);
        abs
    }

    pub fn imported_files(&self) -> Vec<(String, Vec<u8>)> {
        self.imported.borrow().clone()
    }
}

impl BackdropHost for FakeBackdropHost {
    fn resolve_path(&self, vault_path: &str) -> Option<String> {
        if !self.resolver_enabled.get() || vault_path.is_empty() {
            return None;
        }
        Some(format!(
            "{}/{}",
            self.root.borrow(),
            vault_path.trim_start_matches('/')
        ))
    }

    fn file_metadata(&self, absolute_path: &str) -> Option<FileMeta> {
        let files = self.files.borrow();
        let file = files.get(absolute_path)?;
        Some(FileMeta {
            is_file: file.is_file,
            size: file.bytes.len() as u64,
            modified_ms: file.modified_ms,
        })
    }

    fn read_file(&self, absolute_path: &str, max_bytes: usize) -> Option<Vec<u8>> {
        let files = self.files.borrow();
        let file = files.get(absolute_path)?;
        if !file.is_file || file.bytes.len() > max_bytes {
            return None;
        }
        Some(file.bytes.clone())
    }

    fn decode_raster(&self, bytes: &[u8], max_side: Option<u32>) -> Option<Pixels> {
        let pixels = self.rasters.borrow().get(bytes)?.clone();
        if pixels.is_null() {
            return None;
        }
        Some(match max_side {
            Some(side) => brulion_util::pixels::fitted(&pixels, side),
            None => pixels,
        })
    }

    fn rasterize_svg(&self, bytes: &[u8], long_side: u32) -> Option<Pixels> {
        let pixels = self.svgs.borrow().get(bytes)?.clone();
        if pixels.is_null() {
            return None;
        }
        Some(brulion_util::pixels::fitted(&pixels, long_side))
    }

    fn encode_jpeg(&self, pixels: &Pixels, quality: u8) -> Option<Vec<u8>> {
        self.jpeg_encoder
            .borrow()
            .as_ref()
            .and_then(|f| f(pixels, quality))
    }

    fn pdf_available(&self) -> bool {
        self.pdf_available.get()
    }

    fn pdf_info(&self, absolute_path: &str) -> PdfInfo {
        self.pdfs
            .borrow()
            .get(absolute_path)
            .map(|p| p.info)
            .unwrap_or_default()
    }

    fn render_pdf_page(&self, absolute_path: &str, page: i32, long_side: u32) -> Option<Pixels> {
        let pdfs = self.pdfs.borrow();
        let pdf = pdfs.get(absolute_path)?;
        let pixels = pdf.pages.get(&page)?;
        if pixels.is_null() {
            return None;
        }
        Some(brulion_util::pixels::fitted(pixels, long_side))
    }

    fn now_ms(&self) -> i64 {
        self.now_ms.get()
    }

    fn import_attachment(&self, name: &str, bytes: &[u8]) -> Option<String> {
        if name.is_empty() || bytes.is_empty() {
            return None;
        }
        self.imported
            .borrow_mut()
            .push((name.to_owned(), bytes.to_vec()));
        Some(format!("Załączniki/{name}"))
    }
}
