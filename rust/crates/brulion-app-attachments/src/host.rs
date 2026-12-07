//! Host traits for `brulion-app-attachments` (docs/RUST.md R7).
//!
//! No Qt, no threads, no async runtime, and no direct file-system I/O live in this crate: vault
//! listing, cache persistence, PDF text extraction & page rendering, document extraction, image
//! decoding, OCR engines, and clock access all come through [`AttachmentHost`].
//!
//! [`AttachmentHost`] is `Send + Sync` so a multi-threaded host (Qt or Tauri v2) can share one
//! `Arc<dyn AttachmentHost>` between the main thread's [`crate::AttachmentIndexer`], a background
//! worker thread running [`crate::AttachmentWorker`], and PDF viewer threads calling
//! [`crate::PageLookup`].

use std::io::Cursor;

use brulion_attachments::{DocumentFormat, DocumentLimits, DocumentText, extract_document_text};
use brulion_qt::geom::Size;
use brulion_util::pictureheader::MAX_PICTURE_HEADER_BYTES;
use brulion_vault::FileStat;

use crate::helpers::{ImageTransformation, PixelSize};

/// A word's pixel rectangle as returned by an OCR engine (`QRect`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct OcrBox {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl OcrBox {
    pub const fn new(x: i32, y: i32, width: i32, height: i32) -> Self {
        OcrBox {
            x,
            y,
            width,
            height,
        }
    }
}

/// One word recognized by an OCR engine (`platform::OcrWord`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct OcrWord {
    pub text: String,
    pub bounds: OcrBox,
    pub line: i32,
    pub block: i32,
    pub confidence: f32,
}

/// The result of recognizing one image (`platform::OcrResult`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct OcrResult {
    pub ok: bool,
    /// Stopped early because the cancellation callback returned `true`.
    pub cancelled: bool,
    pub error: String,
    pub words: Vec<OcrWord>,
}

/// An image prepared for OCR (decoded, EXIF-oriented, scaled).
///
/// The crate treats pixel data as opaque (`tag` lets tests identify which picture/page was passed
/// to a fake OCR engine while real hosts carry greyscale pixels or a handle).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct OcrImage {
    pub size: PixelSize,
    /// Optional opaque payload (e.g. 8-bit greyscale pixels in a real host, or an identifier in tests).
    pub bytes: Vec<u8>,
}

impl OcrImage {
    pub fn is_empty(&self) -> bool {
        self.size.is_empty()
    }
}

/// What probing the host's OCR capability found (`AttachmentIndexer::applyEngine`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct EngineProbe {
    pub available: bool,
    /// `""` when available, else `"unsupported"`, `"noLibrary"`, or `"noLanguages"`.
    pub unavailable_reason: String,
    pub engine_name: String,
    pub installed_languages: Vec<String>,
    pub user_data_dir: String,
}

/// One file listed in the device cache folder (for cache measurement and pruning).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CacheFileInfo {
    pub name: String,
    pub size: i64,
    /// Last modification time in milliseconds since the Unix epoch (UTC).
    pub modified_ms: i64,
}

/// A leased PDF document reader (`platform::PdfReader` via `PdfReaderPool`).
pub trait PdfDocument: Send {
    fn page_count(&self) -> i32;
    /// Text of 1-based `page`.
    fn page_text(&self, page: usize) -> String;
    /// Size in points (1/72 inch, rotation applied) of 1-based `page`.
    fn page_size(&self, page: usize) -> Size;
    /// Render 1-based `page` at `pixels` for OCR.
    fn render_page(&self, page: usize, pixels: PixelSize) -> Option<OcrImage>;
}

/// Outcome of opening a PDF file via [`AttachmentHost::open_pdf`].
pub enum PdfOpenResult {
    Open(Box<dyn PdfDocument>),
    Locked,
    Unreadable,
}

impl std::fmt::Debug for PdfOpenResult {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PdfOpenResult::Open(_) => f.write_str("PdfOpenResult::Open(..)"),
            PdfOpenResult::Locked => f.write_str("PdfOpenResult::Locked"),
            PdfOpenResult::Unreadable => f.write_str("PdfOpenResult::Unreadable"),
        }
    }
}

/// An initialized OCR engine for a specific language string (`platform::OcrEngine`).
pub trait OcrEngine: Send {
    /// Recognize words on `image` at `dpi` (0 means unknown / picture; 300 assumed).
    fn recognize(
        &mut self,
        image: &OcrImage,
        dpi: i32,
        cancelled: &mut dyn FnMut() -> bool,
    ) -> OcrResult;
    fn languages(&self) -> &str;
}

/// What [`crate::AttachmentIndexer`] and [`crate::AttachmentWorker`] ask of the host environment.
pub trait AttachmentHost: Send + Sync {
    // ---- Capabilities & clock ----------------------------------------------------------------

    /// Monotonic timestamp in milliseconds (used to throttle progress notifications to 250 ms).
    fn monotonic_ms(&self) -> u64;

    /// Whether this build can extract PDF text layers (`platform::pdfTextAvailable`).
    fn pdf_text_available(&self) -> bool;

    /// Whether this build can read document text (false in single-threaded WebAssembly builds).
    fn document_text_available(&self) -> bool {
        true
    }

    /// Whether a background sync currently suspends idle PDF access (`PdfReaderPool::idleSuspended`).
    fn pdf_idle_suspended(&self) -> bool {
        false
    }

    /// OCR backend name: `"tesseract"` or `"none"` (`platform::ocrBackend`).
    fn ocr_backend(&self) -> &str {
        "none"
    }

    /// Fast-path unavailable reason when [`Self::ocr_backend`] is `"none"` (typically `"unsupported"`).
    fn ocr_unavailable_reason_when_none(&self) -> String {
        "unsupported".to_owned()
    }

    /// Whether the platform's OCR engine is available (called on the worker when OCR is enabled).
    fn ocr_available(&self) -> bool {
        false
    }

    /// Probe the host's OCR engine (called off the GUI thread once requested).
    fn probe_ocr_engine(&self) -> EngineProbe {
        EngineProbe {
            available: false,
            unavailable_reason: self.ocr_unavailable_reason_when_none(),
            ..EngineProbe::default()
        }
    }

    /// Create an OCR engine for `languages` (e.g. `"pol+eng"`).
    fn create_ocr_engine(&self, languages: &str) -> Result<Box<dyn OcrEngine>, String> {
        let _ = languages;
        Err("OCR engine not available".to_owned())
    }

    // ---- Vault access ------------------------------------------------------------------------

    /// List all files in the currently attached vault (`Vault::files`).
    fn vault_files(&self) -> Vec<FileStat>;

    /// Stat one vault-relative path (`Vault::stat`).
    fn vault_stat(&self, path: &str) -> Option<FileStat>;

    /// Whether `path` stays inside the vault (`Vault::reaches`).
    fn vault_reaches(&self, path: &str) -> bool {
        let _ = path;
        true
    }

    /// Resolve a vault-relative path to its host file path (`Vault::absolutePath`).
    fn vault_absolute_path(&self, path: &str) -> String;

    /// Whether the file at `absolute_file` is itself a symbolic link (`QFileInfo::isSymLink`).
    fn is_symlink(&self, absolute_file: &str) -> bool {
        let _ = absolute_file;
        false
    }

    /// File size in bytes for `absolute_file` (`QFileInfo::size`).
    fn file_size(&self, absolute_file: &str) -> Option<i64>;

    /// Read the entire bytes of `absolute_file` (for hashing or document parsing).
    fn read_file_bytes(&self, absolute_file: &str) -> Option<Vec<u8>>;

    // ---- Device cache files ------------------------------------------------------------------

    /// Read a file from the device cache (`.bat` record or `.manifest`).
    fn read_cache_file(&self, path: &str) -> Option<Vec<u8>>;

    /// Atomically write a file in the device cache, creating parent directories as needed.
    fn write_cache_file(&self, path: &str, bytes: &[u8]) -> bool;

    /// Remove a file from the device cache.
    fn remove_cache_file(&self, path: &str) -> bool;

    /// List files in `dir` whose names end with `suffix` (e.g. `".bat"` or `".manifest"`).
    fn list_cache_files(&self, dir: &str, suffix: &str) -> Vec<CacheFileInfo>;

    // ---- PDF access --------------------------------------------------------------------------

    /// Lease a PDF reader for `absolute_file` at `version` (`PdfReaderPool::acquire`).
    fn open_pdf(&self, absolute_file: &str, version: &str) -> PdfOpenResult {
        let _ = (absolute_file, version);
        PdfOpenResult::Unreadable
    }

    /// Release idle readers for `absolute_file` so external renames/deletes are never blocked
    /// (`PdfReaderPool::forget`).
    fn forget_pdf(&self, absolute_file: &str) {
        let _ = absolute_file;
    }

    // ---- Documents & pictures ----------------------------------------------------------------

    /// Whether this device can decode pictures with lowercase extension `suffix` (e.g. `"webp"`).
    fn can_decode_image_format(&self, suffix: &str) -> bool {
        matches!(suffix, "png" | "jpg" | "jpeg" | "webp" | "bmp")
    }

    /// EXIF orientation of `absolute_file` as [`ImageTransformation`].
    ///
    /// Default reads up to [`MAX_PICTURE_HEADER_BYTES`] via [`Self::read_file_bytes`] and parses
    /// the header with `brulion-util`.
    fn exif_transformation(&self, absolute_file: &str) -> ImageTransformation {
        let Some(bytes) = self.read_file_bytes(absolute_file) else {
            return ImageTransformation::NONE;
        };
        let end = bytes.len().min(MAX_PICTURE_HEADER_BYTES);
        ImageTransformation::from_picture_bytes(&bytes[..end])
    }

    /// Decode and scale a picture file for OCR (EXIF auto-transformed, scaled as `ocrPictureOf`).
    fn decode_ocr_image_file(&self, absolute_file: &str) -> Option<OcrImage> {
        let _ = absolute_file;
        None
    }

    /// Decode and scale in-memory picture bytes (e.g. embedded in a document) for OCR.
    fn decode_ocr_image_bytes(&self, bytes: &[u8]) -> Option<OcrImage> {
        let _ = bytes;
        None
    }

    /// Extract document text (`attachments::extractDocumentText`).
    ///
    /// Default delegates to [`brulion_attachments::extract_document_text`] (which currently covers
    /// RTF, DOC, and PPT; hosts can override for ZIP-based formats until `brulion-attachments`
    /// ports them).
    fn extract_document_text(
        &self,
        absolute_file: &str,
        format: DocumentFormat,
        limits: &DocumentLimits,
        cancelled: &mut dyn FnMut() -> bool,
    ) -> Option<DocumentText> {
        let bytes = self.read_file_bytes(absolute_file)?;
        let mut cursor = Cursor::new(bytes);
        extract_document_text(&mut cursor, format, limits, cancelled)
    }

    /// Read an embedded picture entry from a document archive (`attachments::readDocumentPicture`).
    fn read_document_picture(&self, absolute_file: &str, entry: &str) -> Option<Vec<u8>> {
        let _ = (absolute_file, entry);
        None
    }
}
