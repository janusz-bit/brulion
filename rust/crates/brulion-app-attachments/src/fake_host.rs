//! Deterministic in-memory [`AttachmentHost`] test double (`FakeAttachmentHost`).
//!
//! Models a vault's files (with sizes, mtimes, symlinks, reachability), a device cache directory
//! (with modification timestamps for cache-reuse and pruning tests), fake PDFs (tracking open
//! leases and `forget_pdf` calls), fake document extractors alongside real
//! [`brulion_attachments::extract_document_text`] for DOC/PPT/RTF, fake images, and scripted OCR
//! engines (including mid-page cancellation hooks).

use std::collections::{HashMap, HashSet};
use std::io::Cursor;
use std::sync::{Arc, Mutex};

use brulion_attachments::{DocumentFormat, DocumentLimits, DocumentText, extract_document_text};
use brulion_qt::geom::Size;
use brulion_util::pictureheader::MAX_PICTURE_HEADER_BYTES;
use brulion_vault::{ChangeSource, ChangeType, FileStat, VaultChange};

use crate::helpers::{ImageTransformation, PixelSize};
use crate::host::{
    AttachmentHost, CacheFileInfo, EngineProbe, OcrEngine, OcrImage, OcrResult, PdfDocument,
    PdfOpenResult,
};

/// Scripted page of a [`FakePdf`].
#[derive(Debug, Clone)]
pub struct FakePdfPage {
    pub text: String,
    pub size_points: Size,
    pub rendered: Option<OcrImage>,
}

impl Default for FakePdfPage {
    fn default() -> Self {
        FakePdfPage {
            text: String::new(),
            size_points: Size::new(595.28, 841.89),
            rendered: None,
        }
    }
}

/// Scripted PDF document served by [`FakeAttachmentHost`].
#[derive(Debug, Clone)]
pub enum FakePdf {
    Pages(Vec<FakePdfPage>),
    Locked,
    Unreadable,
}

#[derive(Debug, Clone)]
struct FakeVaultFile {
    bytes: Vec<u8>,
    size_override: Option<i64>,
    mtime: i64,
    is_symlink: bool,
    reaches: bool,
}

#[derive(Debug, Clone)]
struct FakeCacheFile {
    bytes: Vec<u8>,
    modified_ms: i64,
}

/// Scripted OCR response keyed by `(image.bytes, languages)` or `image.bytes`.
pub type OcrResponder =
    Arc<dyn Fn(&OcrImage, i32, &str, &mut dyn FnMut() -> bool) -> OcrResult + Send + Sync>;

struct FakeState {
    vault_root: String,
    monotonic_ms: u64,
    cache_clock_ms: i64,
    pdf_text_available: bool,
    document_text_available: bool,
    pdf_idle_suspended: bool,
    ocr_backend: String,
    ocr_none_reason: String,
    engine_probe: EngineProbe,
    decodable_formats: HashSet<String>,

    vault_files: HashMap<String, FakeVaultFile>,
    cache_files: HashMap<String, FakeCacheFile>,

    pdfs: HashMap<String, FakePdf>,
    open_pdf_leases: usize,
    pdf_open_calls: usize,
    pdf_forget_calls: Vec<String>,

    /// Pre-parsed documents keyed by exact file content bytes (so renames/copies preserve them).
    documents_by_bytes: HashMap<Vec<u8>, DocumentText>,
    /// Embedded pictures keyed by `(file_bytes, entry_name)`.
    doc_pictures: HashMap<(Vec<u8>, String), Vec<u8>>,
    /// Decoded OCR images keyed by raw file/entry bytes.
    images_by_bytes: HashMap<Vec<u8>, OcrImage>,
    /// Optional explicit EXIF override keyed by raw file bytes.
    exif_by_bytes: HashMap<Vec<u8>, ImageTransformation>,

    ocr_responder: Option<OcrResponder>,
    ocr_calls: Vec<(String, i32, PixelSize)>,
    probe_calls: usize,
}

impl std::fmt::Debug for FakeState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FakeState")
            .field("vault_root", &self.vault_root)
            .field("vault_files", &self.vault_files.len())
            .field("cache_files", &self.cache_files.len())
            .field("open_pdf_leases", &self.open_pdf_leases)
            .field("pdf_open_calls", &self.pdf_open_calls)
            .field("ocr_calls", &self.ocr_calls.len())
            .field("probe_calls", &self.probe_calls)
            .finish()
    }
}

/// In-memory [`AttachmentHost`] implementation for deterministic tests.
#[derive(Debug)]
pub struct FakeAttachmentHost {
    state: Arc<Mutex<FakeState>>,
}

impl Default for FakeAttachmentHost {
    fn default() -> Self {
        Self::new("/vault")
    }
}

impl FakeAttachmentHost {
    pub fn new(vault_root: impl Into<String>) -> Self {
        let decodable_formats = ["png", "jpg", "jpeg", "webp", "bmp"]
            .into_iter()
            .map(str::to_owned)
            .collect();
        FakeAttachmentHost {
            state: Arc::new(Mutex::new(FakeState {
                vault_root: vault_root.into(),
                monotonic_ms: 1000,
                cache_clock_ms: 1_700_000_000_000,
                pdf_text_available: true,
                document_text_available: true,
                pdf_idle_suspended: false,
                ocr_backend: "tesseract".to_owned(),
                ocr_none_reason: "unsupported".to_owned(),
                engine_probe: EngineProbe {
                    available: true,
                    unavailable_reason: String::new(),
                    engine_name: "Tesseract 5.5.0".to_owned(),
                    installed_languages: vec!["eng".to_owned(), "pol".to_owned()],
                    user_data_dir: "/cache/tessdata".to_owned(),
                },
                decodable_formats,
                vault_files: HashMap::new(),
                cache_files: HashMap::new(),
                pdfs: HashMap::new(),
                open_pdf_leases: 0,
                pdf_open_calls: 0,
                pdf_forget_calls: Vec::new(),
                documents_by_bytes: HashMap::new(),
                doc_pictures: HashMap::new(),
                images_by_bytes: HashMap::new(),
                exif_by_bytes: HashMap::new(),
                ocr_responder: None,
                ocr_calls: Vec::new(),
                probe_calls: 0,
            })),
        }
    }

    pub fn advance_monotonic_ms(&self, delta_ms: u64) {
        self.state.lock().unwrap().monotonic_ms += delta_ms;
    }

    pub fn advance_cache_clock_ms(&self, delta_ms: i64) {
        self.state.lock().unwrap().cache_clock_ms += delta_ms;
    }

    pub fn set_pdf_text_available(&self, on: bool) {
        self.state.lock().unwrap().pdf_text_available = on;
    }

    pub fn set_document_text_available(&self, on: bool) {
        self.state.lock().unwrap().document_text_available = on;
    }

    pub fn set_pdf_idle_suspended(&self, on: bool) {
        self.state.lock().unwrap().pdf_idle_suspended = on;
    }

    pub fn set_ocr_backend(&self, backend: impl Into<String>, none_reason: impl Into<String>) {
        let mut s = self.state.lock().unwrap();
        s.ocr_backend = backend.into();
        s.ocr_none_reason = none_reason.into();
    }

    pub fn set_engine_probe(&self, probe: EngineProbe) {
        self.state.lock().unwrap().engine_probe = probe;
    }

    pub fn set_decodable_formats(&self, formats: &[&str]) {
        self.state.lock().unwrap().decodable_formats =
            formats.iter().map(|s| (*s).to_owned()).collect();
    }

    pub fn set_ocr_responder(&self, responder: OcrResponder) {
        self.state.lock().unwrap().ocr_responder = Some(responder);
    }

    /// Add or overwrite a vault file and return the corresponding [`VaultChange`].
    pub fn write_vault_file(&self, path: &str, bytes: Vec<u8>) -> VaultChange {
        let mut s = self.state.lock().unwrap();
        let existed = s.vault_files.contains_key(path);
        s.cache_clock_ms += 10;
        let mtime = s.cache_clock_ms;
        s.vault_files.insert(
            path.to_owned(),
            FakeVaultFile {
                bytes,
                size_override: None,
                mtime,
                is_symlink: false,
                reaches: true,
            },
        );
        VaultChange::new(
            if existed {
                ChangeType::Modified
            } else {
                ChangeType::Created
            },
            path,
            ChangeSource::User,
        )
    }

    /// Add a vault file whose reported size exceeds its in-memory buffer (for testing huge-file caps).
    pub fn write_sparse_vault_file(&self, path: &str, bytes: Vec<u8>, reported_size: i64) {
        let mut s = self.state.lock().unwrap();
        s.cache_clock_ms += 10;
        let mtime = s.cache_clock_ms;
        s.vault_files.insert(
            path.to_owned(),
            FakeVaultFile {
                bytes,
                size_override: Some(reported_size),
                mtime,
                is_symlink: false,
                reaches: true,
            },
        );
    }

    pub fn mark_symlink(&self, path: &str, is_symlink: bool) {
        if let Some(f) = self.state.lock().unwrap().vault_files.get_mut(path) {
            f.is_symlink = is_symlink;
        }
    }

    pub fn mark_reaches(&self, path: &str, reaches: bool) {
        if let Some(f) = self.state.lock().unwrap().vault_files.get_mut(path) {
            f.reaches = reaches;
        }
    }

    /// Rename a vault file (keeping its bytes, size, mtime, and PDF registration) and return the
    /// [`VaultChange`].
    pub fn rename_vault_file(&self, from: &str, to: &str) -> Option<VaultChange> {
        let mut s = self.state.lock().unwrap();
        let entry = s.vault_files.remove(from)?;
        s.vault_files.insert(to.to_owned(), entry);
        let old_abs = format!("{}/{from}", s.vault_root);
        let new_abs = format!("{}/{to}", s.vault_root);
        if let Some(pdf) = s.pdfs.remove(&old_abs) {
            s.pdfs.insert(new_abs, pdf);
        }
        Some(VaultChange::renamed(to, from, ChangeSource::User))
    }

    /// Remove a vault file and return the [`VaultChange`].
    pub fn remove_vault_file(&self, path: &str) -> Option<VaultChange> {
        let mut s = self.state.lock().unwrap();
        s.vault_files.remove(path)?;
        let abs = format!("{}/{path}", s.vault_root);
        s.pdfs.remove(&abs);
        Some(VaultChange::new(
            ChangeType::Deleted,
            path,
            ChangeSource::User,
        ))
    }

    /// Register a [`FakePdf`] for vault-relative `path`.
    pub fn set_pdf(&self, path: &str, pdf: FakePdf) {
        let mut s = self.state.lock().unwrap();
        let abs = format!("{}/{path}", s.vault_root);
        s.pdfs.insert(abs, pdf);
    }

    /// Register parsed [`DocumentText`] returned when `extract_document_text` reads `bytes`.
    pub fn register_document(&self, bytes: Vec<u8>, text: DocumentText) {
        self.state
            .lock()
            .unwrap()
            .documents_by_bytes
            .insert(bytes, text);
    }

    /// Register embedded picture bytes for `(doc_bytes, entry)`.
    pub fn register_document_picture(&self, doc_bytes: Vec<u8>, entry: &str, picture: Vec<u8>) {
        self.state
            .lock()
            .unwrap()
            .doc_pictures
            .insert((doc_bytes, entry.to_owned()), picture);
    }

    /// Register a decoded [`OcrImage`] returned when decoding `bytes`.
    pub fn register_ocr_image(&self, bytes: Vec<u8>, image: OcrImage) {
        self.state
            .lock()
            .unwrap()
            .images_by_bytes
            .insert(bytes, image);
    }

    /// Register an explicit [`ImageTransformation`] for `bytes`.
    pub fn register_exif(&self, bytes: Vec<u8>, transformation: ImageTransformation) {
        self.state
            .lock()
            .unwrap()
            .exif_by_bytes
            .insert(bytes, transformation);
    }

    /// Map of `*.bat` record names to their modification timestamps in `cache_dir`.
    pub fn record_timestamps(&self, cache_dir: &str) -> HashMap<String, i64> {
        self.list_cache_files(cache_dir, ".bat")
            .into_iter()
            .map(|info| (info.name, info.modified_ms))
            .collect()
    }

    pub fn cache_file_exists(&self, path: &str) -> bool {
        self.state.lock().unwrap().cache_files.contains_key(path)
    }

    pub fn insert_cache_file_with_mtime(&self, path: &str, bytes: Vec<u8>, modified_ms: i64) {
        self.state
            .lock()
            .unwrap()
            .cache_files
            .insert(path.to_owned(), FakeCacheFile { bytes, modified_ms });
    }

    pub fn open_pdf_leases(&self) -> usize {
        self.state.lock().unwrap().open_pdf_leases
    }

    pub fn pdf_open_calls(&self) -> usize {
        self.state.lock().unwrap().pdf_open_calls
    }

    pub fn pdf_forget_calls(&self) -> Vec<String> {
        self.state.lock().unwrap().pdf_forget_calls.clone()
    }

    pub fn ocr_calls(&self) -> Vec<(String, i32, PixelSize)> {
        self.state.lock().unwrap().ocr_calls.clone()
    }

    pub fn probe_calls(&self) -> usize {
        self.state.lock().unwrap().probe_calls
    }
}

struct FakePdfHandle {
    pages: Vec<FakePdfPage>,
    state: Arc<Mutex<FakeState>>,
}

impl Drop for FakePdfHandle {
    fn drop(&mut self) {
        let mut s = self.state.lock().unwrap();
        s.open_pdf_leases = s.open_pdf_leases.saturating_sub(1);
    }
}

impl PdfDocument for FakePdfHandle {
    fn page_count(&self) -> i32 {
        self.pages.len() as i32
    }

    fn page_text(&self, page: usize) -> String {
        page.checked_sub(1)
            .and_then(|i| self.pages.get(i))
            .map(|p| p.text.clone())
            .unwrap_or_default()
    }

    fn page_size(&self, page: usize) -> Size {
        page.checked_sub(1)
            .and_then(|i| self.pages.get(i))
            .map(|p| p.size_points)
            .unwrap_or_default()
    }

    fn render_page(&self, page: usize, pixels: PixelSize) -> Option<OcrImage> {
        let p = page.checked_sub(1).and_then(|i| self.pages.get(i))?;
        p.rendered.clone().or_else(|| {
            if pixels.is_empty() {
                None
            } else {
                Some(OcrImage {
                    size: pixels,
                    bytes: format!("pdf-page-{page}").into_bytes(),
                })
            }
        })
    }
}

struct FakeOcrEngine {
    languages: String,
    state: Arc<Mutex<FakeState>>,
}

impl OcrEngine for FakeOcrEngine {
    fn recognize(
        &mut self,
        image: &OcrImage,
        dpi: i32,
        cancelled: &mut dyn FnMut() -> bool,
    ) -> OcrResult {
        let responder = {
            let mut s = self.state.lock().unwrap();
            s.ocr_calls.push((self.languages.clone(), dpi, image.size));
            s.ocr_responder.clone()
        };
        if let Some(f) = responder {
            f(image, dpi, &self.languages, cancelled)
        } else {
            OcrResult {
                ok: false,
                cancelled: false,
                error: "no fake OCR responder".to_owned(),
                words: Vec::new(),
            }
        }
    }

    fn languages(&self) -> &str {
        &self.languages
    }
}

impl AttachmentHost for FakeAttachmentHost {
    fn monotonic_ms(&self) -> u64 {
        self.state.lock().unwrap().monotonic_ms
    }

    fn pdf_text_available(&self) -> bool {
        self.state.lock().unwrap().pdf_text_available
    }

    fn document_text_available(&self) -> bool {
        self.state.lock().unwrap().document_text_available
    }

    fn pdf_idle_suspended(&self) -> bool {
        self.state.lock().unwrap().pdf_idle_suspended
    }

    fn ocr_backend(&self) -> &str {
        // Static strings cover the two real backends ("tesseract" and "none").
        if self.state.lock().unwrap().ocr_backend == "none" {
            "none"
        } else {
            "tesseract"
        }
    }

    fn ocr_unavailable_reason_when_none(&self) -> String {
        self.state.lock().unwrap().ocr_none_reason.clone()
    }

    fn ocr_available(&self) -> bool {
        let s = self.state.lock().unwrap();
        s.ocr_backend != "none" && s.engine_probe.available
    }

    fn probe_ocr_engine(&self) -> EngineProbe {
        let mut s = self.state.lock().unwrap();
        s.probe_calls += 1;
        s.engine_probe.clone()
    }

    fn create_ocr_engine(&self, languages: &str) -> Result<Box<dyn OcrEngine>, String> {
        let s = self.state.lock().unwrap();
        if s.ocr_backend == "none" || !s.engine_probe.available {
            return Err("OCR unavailable".to_owned());
        }
        Ok(Box::new(FakeOcrEngine {
            languages: languages.to_owned(),
            state: Arc::clone(&self.state),
        }))
    }

    fn vault_files(&self) -> Vec<FileStat> {
        let s = self.state.lock().unwrap();
        let mut out: Vec<FileStat> = s
            .vault_files
            .iter()
            .map(|(path, f)| {
                FileStat::new(
                    path.clone(),
                    false,
                    f.size_override.unwrap_or(f.bytes.len() as i64),
                    f.mtime,
                )
            })
            .collect();
        brulion_vault::sort_by_path(&mut out);
        out
    }

    fn vault_stat(&self, path: &str) -> Option<FileStat> {
        let s = self.state.lock().unwrap();
        let f = s.vault_files.get(path)?;
        Some(FileStat::new(
            path,
            false,
            f.size_override.unwrap_or(f.bytes.len() as i64),
            f.mtime,
        ))
    }

    fn vault_reaches(&self, path: &str) -> bool {
        self.state
            .lock()
            .unwrap()
            .vault_files
            .get(path)
            .is_some_and(|f| f.reaches)
    }

    fn vault_absolute_path(&self, path: &str) -> String {
        let s = self.state.lock().unwrap();
        format!("{}/{path}", s.vault_root)
    }

    fn is_symlink(&self, absolute_file: &str) -> bool {
        let s = self.state.lock().unwrap();
        let prefix = format!("{}/", s.vault_root);
        let Some(rel) = absolute_file.strip_prefix(&prefix) else {
            return false;
        };
        s.vault_files.get(rel).is_some_and(|f| f.is_symlink)
    }

    fn file_size(&self, absolute_file: &str) -> Option<i64> {
        let s = self.state.lock().unwrap();
        let prefix = format!("{}/", s.vault_root);
        let rel = absolute_file.strip_prefix(&prefix)?;
        let f = s.vault_files.get(rel)?;
        Some(f.size_override.unwrap_or(f.bytes.len() as i64))
    }

    fn read_file_bytes(&self, absolute_file: &str) -> Option<Vec<u8>> {
        let s = self.state.lock().unwrap();
        let prefix = format!("{}/", s.vault_root);
        let rel = absolute_file.strip_prefix(&prefix)?;
        Some(s.vault_files.get(rel)?.bytes.clone())
    }

    fn read_cache_file(&self, path: &str) -> Option<Vec<u8>> {
        self.state
            .lock()
            .unwrap()
            .cache_files
            .get(path)
            .map(|f| f.bytes.clone())
    }

    fn write_cache_file(&self, path: &str, bytes: &[u8]) -> bool {
        let mut s = self.state.lock().unwrap();
        s.cache_clock_ms += 1;
        let modified_ms = s.cache_clock_ms;
        s.cache_files.insert(
            path.to_owned(),
            FakeCacheFile {
                bytes: bytes.to_vec(),
                modified_ms,
            },
        );
        true
    }

    fn remove_cache_file(&self, path: &str) -> bool {
        self.state
            .lock()
            .unwrap()
            .cache_files
            .remove(path)
            .is_some()
    }

    fn list_cache_files(&self, dir: &str, suffix: &str) -> Vec<CacheFileInfo> {
        let s = self.state.lock().unwrap();
        let prefix = if dir.ends_with('/') {
            dir.to_owned()
        } else {
            format!("{dir}/")
        };
        let mut out = Vec::new();
        for (path, f) in &s.cache_files {
            if let Some(name) = path.strip_prefix(&prefix)
                && !name.contains('/')
                && name.ends_with(suffix)
            {
                out.push(CacheFileInfo {
                    name: name.to_owned(),
                    size: f.bytes.len() as i64,
                    modified_ms: f.modified_ms,
                });
            }
        }
        out.sort_by(|a, b| a.name.cmp(&b.name));
        out
    }

    fn open_pdf(&self, absolute_file: &str, _version: &str) -> PdfOpenResult {
        let mut s = self.state.lock().unwrap();
        s.pdf_open_calls += 1;
        match s.pdfs.get(absolute_file).cloned() {
            Some(FakePdf::Pages(pages)) => {
                s.open_pdf_leases += 1;
                PdfOpenResult::Open(Box::new(FakePdfHandle {
                    pages,
                    state: Arc::clone(&self.state),
                }))
            }
            Some(FakePdf::Locked) => PdfOpenResult::Locked,
            Some(FakePdf::Unreadable) | None => PdfOpenResult::Unreadable,
        }
    }

    fn forget_pdf(&self, absolute_file: &str) {
        self.state
            .lock()
            .unwrap()
            .pdf_forget_calls
            .push(absolute_file.to_owned());
    }

    fn can_decode_image_format(&self, suffix: &str) -> bool {
        self.state
            .lock()
            .unwrap()
            .decodable_formats
            .contains(suffix)
    }

    fn exif_transformation(&self, absolute_file: &str) -> ImageTransformation {
        let Some(bytes) = self.read_file_bytes(absolute_file) else {
            return ImageTransformation::NONE;
        };
        if let Some(&t) = self.state.lock().unwrap().exif_by_bytes.get(&bytes) {
            return t;
        }
        let end = bytes.len().min(MAX_PICTURE_HEADER_BYTES);
        ImageTransformation::from_picture_bytes(&bytes[..end])
    }

    fn decode_ocr_image_file(&self, absolute_file: &str) -> Option<OcrImage> {
        let bytes = self.read_file_bytes(absolute_file)?;
        self.decode_ocr_image_bytes(&bytes)
    }

    fn decode_ocr_image_bytes(&self, bytes: &[u8]) -> Option<OcrImage> {
        self.state
            .lock()
            .unwrap()
            .images_by_bytes
            .get(bytes)
            .cloned()
    }

    fn extract_document_text(
        &self,
        absolute_file: &str,
        format: DocumentFormat,
        limits: &DocumentLimits,
        cancelled: &mut dyn FnMut() -> bool,
    ) -> Option<DocumentText> {
        if cancelled() {
            return None;
        }
        let bytes = self.read_file_bytes(absolute_file)?;
        if let Some(doc) = self.state.lock().unwrap().documents_by_bytes.get(&bytes) {
            return Some(doc.clone());
        }
        let mut cursor = Cursor::new(bytes);
        extract_document_text(&mut cursor, format, limits, cancelled)
    }

    fn read_document_picture(&self, absolute_file: &str, entry: &str) -> Option<Vec<u8>> {
        let bytes = self.read_file_bytes(absolute_file)?;
        self.state
            .lock()
            .unwrap()
            .doc_pictures
            .get(&(bytes, entry.to_owned()))
            .cloned()
    }
}
