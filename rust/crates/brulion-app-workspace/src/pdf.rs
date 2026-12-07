//! PDF attachments, external file allow-list, annotations, drawings on PDF pages, and OCR text
//! layer embedding (`workspacepdf.cpp`, `src/platform/externalfiles.cpp`,
//! `src/app/pdf/pdftextlayer.cpp`).

use brulion_app_editor::host::{PdfThumbnail, WriteResult, drawing_file_name_on};
use brulion_attachments::{Page, PageSource};
use brulion_drawing::backdrop::backdrop_source;
use brulion_drawing::drawingfile::read_drawing_file;
use brulion_markdown::{LinkKind, extract_inline};
use brulion_notebook::embeds::{insert_block_after_embed, insert_block_before_embed};
use brulion_pdfoutline::{
    AnnotateError, AnnotationChange, ChangeKind, LayerWord, Limits, NewAnnotation,
    NewAnnotationKind, PageText, add_annotations, add_text_layer, change_annotations,
    read_annotations,
};
use brulion_qt::geom::{Point, Rect};
use brulion_qurl::from_percent_encoding;
use brulion_tr::tr;
use brulion_util::paths;
use brulion_vault::types::FileStat;

use crate::host::{OpenResult, PdfThumbnailState, WorkspaceEvent};
use crate::pictures::file_url_from_local_path;
use crate::workspace::{MAX_ATTACHMENT_BYTES, Workspace};

/// How many of a file's first bytes [`external_file_type`] inspects (`ExternalFileHeadBytes`).
pub const EXTERNAL_FILE_HEAD_BYTES: usize = 64 * 1024;

/// Maximum drawings inspected per PDF page in [`Workspace::drawings_on_pdf_page`].
const MAX_DRAWINGS_READ: usize = 50;

// ---- External file allow-list (`src/platform/externalfiles.cpp`) -------------------------------

/// Result of [`external_file_type`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ExternalFileType {
    /// MIME type the file goes out as; empty when refused.
    pub mime_type: String,
    /// Kind label ("pdf", "document", "spreadsheet", "presentation", "ebook", "audio", "video",
    /// "text"); empty when refused.
    pub kind: String,
}

impl ExternalFileType {
    pub fn allowed(&self) -> bool {
        !self.mime_type.is_empty()
    }
}

#[derive(Clone, Copy)]
enum FileCheck {
    Pdf,
    Ooxml(&'static str),
    OpenDocument(&'static str),
    Epub,
    Ole2,
    Rtf,
    Mp3,
    IsoMedia,
    Ogg,
    Wav,
    Flac,
    Matroska,
    Text,
}

struct FileEntry {
    extension: &'static str,
    mime_type: &'static str,
    kind: &'static str,
    check: FileCheck,
}

const EXTERNAL_ENTRIES: &[FileEntry] = &[
    FileEntry {
        extension: "pdf",
        mime_type: "application/pdf",
        kind: "pdf",
        check: FileCheck::Pdf,
    },
    FileEntry {
        extension: "docx",
        mime_type: "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        kind: "document",
        check: FileCheck::Ooxml("word/"),
    },
    FileEntry {
        extension: "xlsx",
        mime_type: "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        kind: "spreadsheet",
        check: FileCheck::Ooxml("xl/"),
    },
    FileEntry {
        extension: "pptx",
        mime_type: "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        kind: "presentation",
        check: FileCheck::Ooxml("ppt/"),
    },
    FileEntry {
        extension: "odt",
        mime_type: "application/vnd.oasis.opendocument.text",
        kind: "document",
        check: FileCheck::OpenDocument("application/vnd.oasis.opendocument.text"),
    },
    FileEntry {
        extension: "ods",
        mime_type: "application/vnd.oasis.opendocument.spreadsheet",
        kind: "spreadsheet",
        check: FileCheck::OpenDocument("application/vnd.oasis.opendocument.spreadsheet"),
    },
    FileEntry {
        extension: "odp",
        mime_type: "application/vnd.oasis.opendocument.presentation",
        kind: "presentation",
        check: FileCheck::OpenDocument("application/vnd.oasis.opendocument.presentation"),
    },
    FileEntry {
        extension: "epub",
        mime_type: "application/epub+zip",
        kind: "ebook",
        check: FileCheck::Epub,
    },
    FileEntry {
        extension: "doc",
        mime_type: "application/msword",
        kind: "document",
        check: FileCheck::Ole2,
    },
    FileEntry {
        extension: "xls",
        mime_type: "application/vnd.ms-excel",
        kind: "spreadsheet",
        check: FileCheck::Ole2,
    },
    FileEntry {
        extension: "ppt",
        mime_type: "application/vnd.ms-powerpoint",
        kind: "presentation",
        check: FileCheck::Ole2,
    },
    FileEntry {
        extension: "rtf",
        mime_type: "application/rtf",
        kind: "document",
        check: FileCheck::Rtf,
    },
    FileEntry {
        extension: "mp3",
        mime_type: "audio/mpeg",
        kind: "audio",
        check: FileCheck::Mp3,
    },
    FileEntry {
        extension: "m4a",
        mime_type: "audio/mp4",
        kind: "audio",
        check: FileCheck::IsoMedia,
    },
    FileEntry {
        extension: "ogg",
        mime_type: "audio/ogg",
        kind: "audio",
        check: FileCheck::Ogg,
    },
    FileEntry {
        extension: "oga",
        mime_type: "audio/ogg",
        kind: "audio",
        check: FileCheck::Ogg,
    },
    FileEntry {
        extension: "opus",
        mime_type: "audio/ogg",
        kind: "audio",
        check: FileCheck::Ogg,
    },
    FileEntry {
        extension: "wav",
        mime_type: "audio/wav",
        kind: "audio",
        check: FileCheck::Wav,
    },
    FileEntry {
        extension: "flac",
        mime_type: "audio/flac",
        kind: "audio",
        check: FileCheck::Flac,
    },
    FileEntry {
        extension: "mp4",
        mime_type: "video/mp4",
        kind: "video",
        check: FileCheck::IsoMedia,
    },
    FileEntry {
        extension: "m4v",
        mime_type: "video/mp4",
        kind: "video",
        check: FileCheck::IsoMedia,
    },
    FileEntry {
        extension: "mov",
        mime_type: "video/quicktime",
        kind: "video",
        check: FileCheck::IsoMedia,
    },
    FileEntry {
        extension: "webm",
        mime_type: "video/webm",
        kind: "video",
        check: FileCheck::Matroska,
    },
    FileEntry {
        extension: "mkv",
        mime_type: "video/x-matroska",
        kind: "video",
        check: FileCheck::Matroska,
    },
    FileEntry {
        extension: "txt",
        mime_type: "text/plain",
        kind: "text",
        check: FileCheck::Text,
    },
    FileEntry {
        extension: "csv",
        mime_type: "text/csv",
        kind: "spreadsheet",
        check: FileCheck::Text,
    },
    FileEntry {
        extension: "tsv",
        mime_type: "text/tab-separated-values",
        kind: "spreadsheet",
        check: FileCheck::Text,
    },
];

const ZIP_LOCAL: &[u8] = b"PK\x03\x04";

fn starts_with_at(head: &[u8], prefix: &[u8], at: usize) -> bool {
    head.get(at..).is_some_and(|rest| rest.starts_with(prefix))
}

fn contains_bytes(haystack: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() {
        return true;
    }
    haystack.windows(needle.len()).any(|w| w == needle)
}

fn zip_names_itself(head: &[u8], mime_type: &[u8]) -> bool {
    starts_with_at(head, ZIP_LOCAL, 0)
        && starts_with_at(head, b"mimetype", 30)
        && starts_with_at(head, mime_type, 38)
}

fn check_matches(check: FileCheck, head: &[u8]) -> bool {
    match check {
        FileCheck::Pdf => {
            let prefix = &head[..head.len().min(1024)];
            contains_bytes(prefix, b"%PDF-")
        }
        FileCheck::Ooxml(folder) => {
            starts_with_at(head, ZIP_LOCAL, 0)
                && contains_bytes(head, b"[Content_Types].xml")
                && contains_bytes(head, folder.as_bytes())
        }
        FileCheck::OpenDocument(mime) => zip_names_itself(head, mime.as_bytes()),
        FileCheck::Epub => zip_names_itself(head, b"application/epub+zip"),
        FileCheck::Ole2 => starts_with_at(head, b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1", 0),
        FileCheck::Rtf => starts_with_at(head, b"{\\rtf", 0),
        FileCheck::Mp3 => {
            starts_with_at(head, b"ID3", 0)
                || (head.len() >= 2 && head[0] == 0xff && (head[1] & 0xe0) == 0xe0)
        }
        FileCheck::IsoMedia => starts_with_at(head, b"ftyp", 4),
        FileCheck::Ogg => starts_with_at(head, b"OggS", 0),
        FileCheck::Wav => starts_with_at(head, b"RIFF", 0) && starts_with_at(head, b"WAVE", 8),
        FileCheck::Flac => starts_with_at(head, b"fLaC", 0),
        FileCheck::Matroska => starts_with_at(head, b"\x1a\x45\xdf\xa3", 0),
        FileCheck::Text => {
            if starts_with_at(head, b"\xff\xfe", 0) || starts_with_at(head, b"\xfe\xff", 0) {
                return true;
            }
            if head.contains(&0) {
                return false;
            }
            match std::str::from_utf8(head) {
                Ok(_) => true,
                Err(e) => e.error_len().is_none(),
            }
        }
    }
}

/// Check whether `file_name` (by extension, case-insensitively) and its first bytes (`head`)
/// match Brulion's allow-list for handing attachments to external apps.
pub fn external_file_type(file_name: &str, head: &[u8]) -> ExternalFileType {
    let Some(dot) = file_name.rfind('.') else {
        return ExternalFileType::default();
    };
    if dot == 0 || dot + 1 >= file_name.len() {
        return ExternalFileType::default();
    }
    let ext = file_name[dot + 1..].to_lowercase();
    let Some(entry) = EXTERNAL_ENTRIES.iter().find(|e| e.extension == ext) else {
        return ExternalFileType::default();
    };
    let head = &head[..head.len().min(EXTERNAL_FILE_HEAD_BYTES)];
    if !check_matches(entry.check, head) {
        return ExternalFileType::default();
    }
    ExternalFileType {
        mime_type: entry.mime_type.to_owned(),
        kind: entry.kind.to_owned(),
    }
}

// ---- OCR text layer helper (`src/app/pdf/pdftextlayer.cpp`) ------------------------------------

/// Slice `text` by UTF-16 code unit `[start, start + length)` (matching `QString::mid`).
fn utf16_slice(text: &str, start: usize, length: usize) -> Option<String> {
    let units: Vec<u16> = text.encode_utf16().collect();
    let end = start.checked_add(length)?;
    if end > units.len() {
        return None;
    }
    Some(String::from_utf16_lossy(&units[start..end]))
}

/// Convert cached OCR pages into PDF text layers (`pdfview::textLayerOf`).
pub fn text_layer_of(pages: &[(i32, Page)]) -> Vec<PageText> {
    let mut out = Vec::new();
    for (number, page) in pages {
        if page.source != PageSource::Ocr {
            continue;
        }
        let mut words = Vec::new();
        for w in &page.words {
            if w.length > 0
                && w.start >= 0
                && let Some(slice) = utf16_slice(&page.text, w.start as usize, w.length as usize)
            {
                words.push(LayerWord {
                    text: slice,
                    area: w.bounds,
                });
            }
        }
        if !words.is_empty() {
            out.push(PageText {
                page: *number,
                words,
            });
        }
    }
    out
}

// ---- Data structures for PDF / drawing operations ----------------------------------------------

/// A normalized rectangle fraction on a PDF page (`{x, y, width, height}`).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct PdfArea {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl PdfArea {
    pub fn to_rect(self) -> Rect {
        Rect::new(self.x, self.y, self.width, self.height)
    }
}

/// Hit returned by [`Workspace::pdf_annotation_at`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PdfAnnotationHit {
    pub index: usize,
    pub kind: String,
    pub text: String,
}

/// Prepared drawing payload passed to [`Workspace::add_drawing_on_pdf_page`] and
/// [`Workspace::add_drawing_beside`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PreparedDrawing {
    pub svg: Vec<u8>,
    pub name: String,
    pub path: String,
    pub page: i32,
    pub error: String,
}

/// Result of embedding a new drawing on a PDF page or beside an existing drawing.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct EmbeddedDrawingResult {
    pub path: String,
    pub note: String,
    pub journal: bool,
    pub line: Option<usize>,
}

/// Entry returned by [`Workspace::drawings_on_pdf_page`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DrawingOnPdfEntry {
    pub path: String,
    pub name: String,
}

// ---- Helpers -----------------------------------------------------------------------------------

/// True when a normalized path leaves the notebook (`../`, `..`, or absolute).
pub(crate) fn leaves_notebook(path: &str) -> bool {
    path.starts_with("../")
        || path == ".."
        || path.starts_with('/')
        || path.starts_with('\\')
        || (path.len() >= 2
            && path.as_bytes()[0].is_ascii_alphabetic()
            && path.as_bytes()[1] == b':')
}

/// Complete base name of a file (matching `QFileInfo::completeBaseName`: everything before the
/// last `.`, or the whole basename if there is none).
fn complete_base_name(file_name: &str) -> &str {
    match file_name.rfind('.') {
        Some(dot) if dot > 0 => &file_name[..dot],
        _ => file_name,
    }
}

fn annotate_error_message(error: AnnotateError) -> String {
    match error {
        AnnotateError::Encrypted => tr!(
            "brulion::shell::Workspace",
            "Annotations cannot be added to an encrypted PDF."
        ),
        AnnotateError::Page => tr!("brulion::shell::Workspace", "The PDF has no such page."),
        AnnotateError::Annotation => {
            tr!(
                "brulion::shell::Workspace",
                "The PDF has no such annotation."
            )
        }
        AnnotateError::NotPdf | AnnotateError::Unreadable => {
            tr!("brulion::shell::Workspace", "This PDF cannot be annotated.")
        }
    }
}

// ---- Workspace PDF methods ---------------------------------------------------------------------

impl Workspace {
    /// Whether the built-in PDF viewer is available on this platform.
    pub fn pdf_viewable(&self) -> bool {
        self.platform.pdf_available()
    }

    /// Whether built-in PDF text extraction is available on this platform.
    pub fn pdf_searchable(&self) -> bool {
        self.platform.pdf_text_available()
    }

    /// Whether `path` names a PDF file (`.pdf`, case-insensitively).
    pub fn is_pdf(&self, path: &str) -> bool {
        paths::is_pdf_path(path)
    }

    /// File stat of a non-directory file in the open notebook.
    pub(crate) fn file_stat(&mut self, path: &str) -> Option<FileStat> {
        if path.is_empty() {
            return None;
        }
        let norm = paths::normalize(path);
        let st = self.vault.as_mut()?.stat(&norm)?;
        (!st.is_dir).then_some(st)
    }

    /// `<mtime>-<size>` fingerprint of a vault file, or `""` when missing / a folder.
    pub fn file_version(&mut self, path: &str) -> String {
        self.file_stat(path)
            .map(|st| format!("{}-{}", st.mtime, st.size))
            .unwrap_or_default()
    }

    /// Human-readable file size of a vault file (`"1.5 MB"`), or `""` when missing.
    pub fn file_size_text(&mut self, path: &str) -> String {
        let locale = self.ui_locale();
        self.file_stat(path)
            .map(|st| brulion_app_content::util::human_size(st.size, locale))
            .unwrap_or_default()
    }

    /// Look up or start rendering a thumbnail for page `page` (1-based) of `raw_path`.
    pub fn pdf_thumbnail(&mut self, raw_path: &str, page: u32) -> PdfThumbnail {
        if !self.platform.pdf_available() {
            return PdfThumbnail {
                state: "unsupported".into(),
                ..PdfThumbnail::default()
            };
        }
        let path = paths::normalize(raw_path);
        let Some(st) = self.file_stat(&path) else {
            return PdfThumbnail {
                state: "failed".into(),
                error: tr!("brulion::shell::Workspace", "This PDF cannot be read."),
                locked: false,
                ..PdfThumbnail::default()
            };
        };
        let file = self
            .vault
            .as_ref()
            .map(|v| v.absolute_path(&path))
            .unwrap_or_default();
        self.pdf_asked.insert(file.clone(), path);
        let entry = self
            .platform
            .pdf_thumbnail(&file, st.size, st.mtime, page.max(1));
        let mut out = PdfThumbnail {
            pages: entry.pages,
            page_width: entry.page_width,
            page_height: entry.page_height,
            locked: entry.error == "locked",
            ..PdfThumbnail::default()
        };
        match entry.state {
            PdfThumbnailState::Loading => out.state = "loading".into(),
            PdfThumbnailState::Unsupported => out.state = "unsupported".into(),
            PdfThumbnailState::Ready => {
                out.state = "ready".into();
                out.url = if entry.file.is_empty() {
                    String::new()
                } else {
                    file_url_from_local_path(&entry.file)
                };
                out.width = entry.pixel_width;
                out.height = entry.pixel_height;
            }
            PdfThumbnailState::Failed => {
                out.state = if entry.error == "cache" {
                    "unsupported".into()
                } else {
                    "failed".into()
                };
                out.error = match entry.error.as_str() {
                    "locked" => tr!("brulion::shell::Workspace", "PDF protected with a password"),
                    "unreadable" => tr!("brulion::shell::Workspace", "This PDF cannot be read."),
                    "nopages" => tr!("brulion::shell::Workspace", "This PDF has no pages."),
                    _ => tr!("brulion::shell::Workspace", "No preview"),
                };
            }
        }
        out
    }

    /// Notify the workspace that a platform thumbnail for absolute `file` changed.
    pub fn on_platform_pdf_thumbnail_changed(&mut self, file: &str) {
        if let Some(path) = self.pdf_asked.get(file).cloned() {
            self.emit_host(brulion_app_editor::host::HostEvent::PdfThumbnailChanged(
                path,
            ));
        }
    }

    /// Release readers and emit thumbnail invalidations when a PDF file changed.
    pub(crate) fn pdf_file_changed(&mut self, path: &str, old_path: &str) {
        let Some(vault) = self.vault.as_ref() else {
            return;
        };
        let mut to_notify = Vec::new();
        for p in [path, old_path] {
            if p.is_empty() || !paths::is_pdf_path(p) {
                continue;
            }
            let file = vault.absolute_path(p);
            self.platform.forget_pdf_reader(&file);
            if self.pdf_asked.contains_key(&file) {
                to_notify.push(p.to_owned());
            }
        }
        for p in to_notify {
            self.emit_host(brulion_app_editor::host::HostEvent::PdfThumbnailChanged(p));
        }
    }

    /// Release cached PDF readers before moving or deleting `path` (a PDF or folder).
    pub(crate) fn release_pdf_readers(&mut self, path: &str) {
        if path.is_empty() {
            return;
        }
        let Some(file) = self.vault.as_ref().map(|v| v.absolute_path(path)) else {
            return;
        };
        if paths::is_pdf_path(path) {
            self.platform.forget_pdf_reader(&file);
        } else {
            let norm = paths::normalize(path);
            let is_dir = self
                .vault
                .as_mut()
                .and_then(|v| v.stat(&norm))
                .is_some_and(|st| st.is_dir)
                || self.platform.local_is_dir(&file);
            if is_dir {
                self.platform.close_idle_pdf_readers();
            }
        }
    }

    /// Resolve a normalized vault file inside the notebook and read its head bytes.
    fn inside_file_head(&mut self, raw_path: &str) -> Option<(String, String, Vec<u8>, i64)> {
        let path = paths::normalize(raw_path);
        if path.is_empty() || leaves_notebook(&path) {
            return None;
        }
        let vault = self.vault.as_mut()?;
        if !vault.reaches(&path) {
            return None;
        }
        let st = vault.stat(&path)?;
        if st.is_dir {
            return None;
        }
        let file = vault.absolute_path(&path);
        let head = match vault.read_binary(&path) {
            Some(mut bytes) => {
                bytes.truncate(EXTERNAL_FILE_HEAD_BYTES);
                bytes
            }
            None => self
                .platform
                .read_local_head(&file, EXTERNAL_FILE_HEAD_BYTES),
        };
        Some((path, file, head, st.size))
    }

    /// Whether `raw_path` is an attachment inside the notebook allowed to open in another app.
    pub fn can_open_in_other_app(&mut self, raw_path: &str) -> bool {
        let Some((path, _, head, _)) = self.inside_file_head(raw_path) else {
            return false;
        };
        external_file_type(paths::basename(&path), &head).allowed()
    }

    /// Hand `raw_path` to an external app (`Workspace::openInOtherApp`).
    pub fn open_in_other_app(&mut self, raw_path: &str) -> bool {
        if self.vault.is_none() || raw_path.is_empty() {
            return false;
        }
        let normalized = paths::normalize(raw_path);
        let name = paths::basename(if normalized.is_empty() {
            raw_path
        } else {
            &normalized
        })
        .to_owned();
        let inside = self.inside_file_head(raw_path);
        let file_type = match &inside {
            Some((_, _, head, _)) => external_file_type(&name, head),
            None => ExternalFileType::default(),
        };
        if !file_type.allowed() {
            let msg = if paths::is_pdf_path(raw_path) {
                tr!("brulion::shell::Workspace", "“%1” is not a PDF file.").replace("%1", &name)
            } else {
                tr!(
                    "brulion::shell::Workspace",
                    "Brulion does not hand “%1” to other apps: only documents, spreadsheets, presentations, e-books, audio, video and text files go out."
                )
                .replace("%1", &name)
            };
            self.emit(WorkspaceEvent::ErrorOccurred(msg));
            return false;
        }
        let (path, file, _, size) = inside.unwrap();
        let pdf = file_type.kind == "pdf";
        let bytes = if self.platform.is_wasm() {
            if size > MAX_ATTACHMENT_BYTES as i64 {
                self.emit(WorkspaceEvent::ErrorOccurred(
                    tr!(
                        "brulion::shell::Workspace",
                        "“%1” is too large to open here."
                    )
                    .replace("%1", &name),
                ));
                return false;
            }
            let data = self.read_attachment(&path);
            if data.is_empty() {
                self.emit(WorkspaceEvent::ErrorOccurred(
                    tr!(
                        "brulion::shell::Workspace",
                        "Could not open “%1” in another app."
                    )
                    .replace("%1", &name),
                ));
                return false;
            }
            data
        } else {
            Vec::new()
        };

        match self
            .platform
            .open_file_externally(&file, &file_type.mime_type, &name, &bytes)
        {
            OpenResult::Opened => true,
            OpenResult::Blocked => {
                let msg = if pdf {
                    tr!(
                        "brulion::shell::Workspace",
                        "The browser blocked the new tab: the PDF was downloaded instead."
                    )
                } else {
                    tr!(
                        "brulion::shell::Workspace",
                        "The browser blocked the new tab: the file was downloaded instead."
                    )
                };
                self.emit(WorkspaceEvent::NoticeOccurred(msg));
                true
            }
            OpenResult::NoApp => {
                let msg = if pdf {
                    tr!(
                        "brulion::shell::Workspace",
                        "No app on this device opens PDF files."
                    )
                } else {
                    tr!(
                        "brulion::shell::Workspace",
                        "No app on this device opens “%1”."
                    )
                    .replace("%1", &name)
                };
                self.emit(WorkspaceEvent::ErrorOccurred(msg));
                false
            }
            OpenResult::Failed => {
                self.emit(WorkspaceEvent::ErrorOccurred(
                    tr!(
                        "brulion::shell::Workspace",
                        "Could not open “%1” in another app."
                    )
                    .replace("%1", &name),
                ));
                false
            }
        }
    }

    /// Resolve an attachment link target as seen from `from_note` (`Workspace::attachmentPathOf`).
    pub fn attachment_path_of(&self, target: &str, from_note: &str) -> String {
        let resolved = self.resolve_link(target, from_note);
        if !resolved.is_empty() {
            return resolved;
        }
        let decoded = from_percent_encoding(target);
        if decoded.contains('/') {
            return paths::normalize(&decoded);
        }
        let folder = self
            .vault
            .as_ref()
            .map(|v| paths::normalize(&v.config().attachments_folder))
            .filter(|f| !f.is_empty())
            .unwrap_or_else(|| "assets".to_owned());
        paths::join(&folder, &decoded)
    }

    fn save_drawing_of_page(&mut self, pdf_path: &str, prepared: &PreparedDrawing) -> String {
        let mut name = prepared.name.trim().to_owned();
        if name.is_empty() {
            name = complete_base_name(paths::basename(pdf_path))
                .trim()
                .to_owned();
        }
        if name.is_empty() {
            name = tr!("brulion::shell::Workspace", "Drawing");
        }
        let page = prepared.page.max(0);
        let file_name = format!("{}.svg", drawing_file_name_on(&name, page));
        self.save_attachment(&file_name, &prepared.svg)
    }

    /// Save a prepared drawing on a PDF page and embed it after the PDF in `raw_from_note` (or
    /// today's journal if the note is absent).
    pub fn add_drawing_on_pdf_page(
        &mut self,
        raw_pdf_path: &str,
        prepared: &PreparedDrawing,
        raw_from_note: &str,
        from_line: Option<usize>,
    ) -> Option<EmbeddedDrawingResult> {
        if self.vault.is_none() {
            return None;
        }
        let pdf_path = paths::normalize(raw_pdf_path);
        if !prepared.error.is_empty() || prepared.svg.is_empty() || pdf_path.is_empty() {
            self.emit(WorkspaceEvent::ErrorOccurred(tr!(
                "brulion::shell::Workspace",
                "The drawing could not be made."
            )));
            return None;
        }
        let drawing = self.save_drawing_of_page(&pdf_path, prepared);
        if drawing.is_empty() {
            return None;
        }
        let from_note = paths::normalize(raw_from_note);
        Some(self.embed_new_drawing(&drawing, &from_note, from_line, &pdf_path, false))
    }

    /// Embed `drawing` before or after `target_attachment` in `note` (with 3-attempt CAS retry),
    /// falling back to today's journal.
    fn embed_new_drawing(
        &mut self,
        drawing: &str,
        note: &str,
        line: Option<usize>,
        target_attachment: &str,
        before: bool,
    ) -> EmbeddedDrawingResult {
        let note_exists = !note.is_empty() && paths::is_markdown(note) && self.exists(note);
        if note_exists {
            let mut target = self.link_target(drawing, note);
            if target.is_empty() {
                target = paths::basename(drawing).to_owned();
            }
            let body = format!("![[{target}]]");
            let line_hint = line.and_then(|l| i64::try_from(l).ok()).unwrap_or(-1);
            for _ in 0..3 {
                let Some(content) = self.read_vault_text(note) else {
                    break;
                };
                let predicate = |t: &str| self.attachment_path_of(t, note) == target_attachment;
                let insertion = if before {
                    insert_block_before_embed(&content, line_hint, Some(&predicate), &body)
                } else {
                    insert_block_after_embed(&content, line_hint, Some(&predicate), &body)
                };
                match self.write_if_unchanged(note, &insertion.content, &content) {
                    WriteResult::Written => {
                        return EmbeddedDrawingResult {
                            path: drawing.to_owned(),
                            note: note.to_owned(),
                            journal: false,
                            line: insertion.line,
                        };
                    }
                    WriteResult::Failed => {
                        return EmbeddedDrawingResult {
                            path: drawing.to_owned(),
                            note: String::new(),
                            journal: false,
                            line: None,
                        };
                    }
                    WriteResult::Changed => continue,
                }
            }
        }
        let today = brulion_dates::iso_date(self.now().date());
        let journal = self.journal_path(&today);
        let mut target = self.link_target(drawing, &journal);
        if target.is_empty() {
            target = paths::basename(drawing).to_owned();
        }
        let written = self.capture_to_journal(&format!("![[{target}]]"));
        EmbeddedDrawingResult {
            path: drawing.to_owned(),
            journal: !written.is_empty(),
            note: written,
            line: None,
        }
    }

    /// Find the note that embeds `raw_drawing_path` (preferring `raw_from_note`, then backlinks).
    pub fn note_of_drawing(&mut self, raw_drawing_path: &str, raw_from_note: &str) -> String {
        let drawing = paths::normalize(raw_drawing_path);
        let from = paths::normalize(raw_from_note);
        if drawing.is_empty() {
            return String::new();
        }
        if !from.is_empty()
            && paths::is_markdown(&from)
            && self.exists(&from)
            && let Some(content) = self.read_vault_text(&from)
            && content.contains("![")
        {
            let scan = extract_inline(&content, 0, 0);
            for link in scan.links {
                if self.attachment_path_of(&link.target, &from) == drawing {
                    return from;
                }
            }
        }
        let links = self.backlinks(&drawing);
        links.first().map(|b| b.path.clone()).unwrap_or_default()
    }

    /// Save a prepared drawing for a neighbouring PDF page and embed it before or after
    /// `raw_drawing_path` in `raw_note`.
    pub fn add_drawing_beside(
        &mut self,
        raw_drawing_path: &str,
        prepared: &PreparedDrawing,
        raw_note: &str,
        before: bool,
    ) -> Option<EmbeddedDrawingResult> {
        if self.vault.is_none() {
            return None;
        }
        let current = paths::normalize(raw_drawing_path);
        let pdf_path = paths::normalize(&prepared.path);
        if !prepared.error.is_empty()
            || prepared.svg.is_empty()
            || pdf_path.is_empty()
            || current.is_empty()
        {
            self.emit(WorkspaceEvent::ErrorOccurred(tr!(
                "brulion::shell::Workspace",
                "The drawing could not be made."
            )));
            return None;
        }
        let drawing = self.save_drawing_of_page(&pdf_path, prepared);
        if drawing.is_empty() {
            return None;
        }
        let note = paths::normalize(raw_note);
        let links = self.backlinks(&current);
        let line = links.iter().find(|b| b.path == note).map(|b| b.line);
        Some(self.embed_new_drawing(&drawing, &note, line, &current, before))
    }

    /// List SVG drawings embedded in `raw_note` whose backdrop is `page` (1-based) of
    /// `raw_pdf_path`.
    pub fn drawings_on_pdf_page(
        &mut self,
        raw_pdf_path: &str,
        page: i32,
        raw_note: &str,
    ) -> Vec<DrawingOnPdfEntry> {
        let mut out = Vec::new();
        if self.vault.is_none() || page < 1 {
            return out;
        }
        let pdf_path = paths::normalize(raw_pdf_path);
        let note = paths::normalize(raw_note);
        if pdf_path.is_empty() || note.is_empty() || !self.exists(&note) {
            return out;
        }
        let Some(content) = self.read_vault_text(&note) else {
            return out;
        };
        if !content.contains("![") {
            return out;
        }
        let scan = extract_inline(&content, 0, 0);
        let mut seen: Vec<String> = Vec::new();
        for link in scan.links {
            if seen.len() >= MAX_DRAWINGS_READ {
                break;
            }
            let embed = link.kind == LinkKind::Embed
                || (link.kind == LinkKind::Markdown
                    && content.as_bytes().get(link.from) == Some(&b'!'));
            if !embed || !brulion_qt::ends_with_ignoring_case(&link.target, ".svg") {
                continue;
            }
            let path = self.attachment_path_of(&link.target, &note);
            if path.is_empty() || leaves_notebook(&path) || seen.contains(&path) {
                continue;
            }
            seen.push(path.clone());
            let bytes = self.read_attachment(&path);
            let source = read_drawing_file(&bytes)
                .ok()
                .and_then(|df| backdrop_source(&df.drawing));
            if let Some(src) = source
                && src.page == page
                && paths::normalize(&src.path) == pdf_path
            {
                let name = complete_base_name(paths::basename(&path)).to_owned();
                out.push(DrawingOnPdfEntry { path, name });
            }
        }
        out
    }

    /// Rewrite a PDF attachment in place using `change`, returning `""` on success or a
    /// user-facing error message.
    fn rewrite_pdf(
        &mut self,
        path: &str,
        change: impl FnOnce(&[u8]) -> Result<Vec<u8>, AnnotateError>,
    ) -> String {
        let norm = paths::normalize(path);
        let pdf = match self.vault.as_mut().and_then(|v| v.read_binary(&norm)) {
            Some(bytes) => bytes,
            None => return tr!("brulion::shell::Workspace", "The PDF could not be read."),
        };
        let written = match change(&pdf) {
            Ok(bytes) => bytes,
            Err(err) => return annotate_error_message(err),
        };
        if self.write_attachment(path, &written) {
            String::new()
        } else {
            tr!("brulion::shell::Workspace", "The PDF could not be saved.")
        }
    }

    /// Add a highlight or sticky-note annotation to a PDF (`Workspace::annotatePdf`).
    ///
    /// Returns `""` on success or a user-facing error message.
    pub fn annotate_pdf(
        &mut self,
        path: &str,
        page: i32,
        areas: &[PdfArea],
        kind: &str,
        text: &str,
    ) -> String {
        let is_note = kind == "note";
        let rects: Vec<Rect> = areas
            .iter()
            .map(|a| a.to_rect())
            .filter(|r| r.is_valid() || is_note)
            .collect();
        if self.vault.is_none() || (kind != "highlight" && kind != "note") || rects.is_empty() {
            return tr!("brulion::shell::Workspace", "Nothing to mark here.");
        }
        let ann = NewAnnotation {
            kind: if is_note {
                NewAnnotationKind::Note
            } else {
                NewAnnotationKind::Highlight
            },
            page,
            areas: rects,
            text: text.to_owned(),
            when: Some(self.now()),
            ..NewAnnotation::default()
        };
        let limits = Limits::default();
        self.rewrite_pdf(path, |pdf| add_annotations(pdf, &[ann], &limits))
    }

    /// Add a sticky note at `(x, y)` on `page` (1-based) of `path`.
    pub fn add_pdf_note(&mut self, path: &str, page: i32, x: f64, y: f64, text: &str) -> String {
        let area = PdfArea {
            x,
            y,
            width: 0.0,
            height: 0.0,
        };
        self.annotate_pdf(path, page, &[area], "note", text)
    }

    /// Hit-test PDF annotations at `(x, y)` on `page` (1-based). Returns the topmost non-Link hit.
    pub fn pdf_annotation_at(
        &mut self,
        path: &str,
        page: usize,
        x: f64,
        y: f64,
    ) -> Option<PdfAnnotationHit> {
        let norm = paths::normalize(path);
        let pdf = self.vault.as_mut()?.read_binary(&norm)?;
        let limits = Limits::default();
        let mut found = None;
        let pt = Point::new(x, y);
        for a in read_annotations(&pdf, &limits) {
            if a.page != page
                || a.kind == "Link"
                || !a.area.adjusted(-0.005, -0.005, 0.005, 0.005).contains(pt)
            {
                continue;
            }
            let kind = if a.kind == "Text" {
                "note".to_owned()
            } else {
                a.kind.to_lowercase()
            };
            found = Some(PdfAnnotationHit {
                index: a.index,
                kind,
                text: a.text,
            });
        }
        found
    }

    /// Remove annotation `index` on `page` (1-based) of `path`.
    pub fn remove_pdf_annotation(&mut self, path: &str, page: i32, index: i32) -> String {
        let change = AnnotationChange {
            kind: ChangeKind::Remove,
            page,
            index,
            text: String::new(),
        };
        let limits = Limits::default();
        self.rewrite_pdf(path, |pdf| change_annotations(pdf, &[change], &limits))
    }

    /// Update `/Contents` of annotation `index` on `page` (1-based) of `path`.
    pub fn set_pdf_annotation_text(
        &mut self,
        path: &str,
        page: i32,
        index: i32,
        text: &str,
    ) -> String {
        let change = AnnotationChange {
            kind: ChangeKind::SetText,
            page,
            index,
            text: text.to_owned(),
        };
        let limits = Limits::default();
        self.rewrite_pdf(path, |pdf| change_annotations(pdf, &[change], &limits))
    }

    /// Embed invisible OCR text layers into a scanned PDF (`Workspace::makePdfSearchable`).
    pub fn make_pdf_searchable(&mut self, path: &str) -> String {
        let norm = paths::normalize(path);
        let pages = self.record_pages(&norm);
        let layer = text_layer_of(&pages);
        if layer.is_empty() {
            return tr!(
                "brulion::shell::Workspace",
                "No recognized text yet: with text recognition on (Settings → Search), Brulion reads the scan's pages first."
            );
        }
        let limits = Limits::default();
        self.rewrite_pdf(path, |pdf| add_text_layer(pdf, &layer, &limits))
    }

    /// Read cached attachment pages `1..=10_000` for `file` from the attachments hook.
    pub(crate) fn record_pages(&self, file: &str) -> Vec<(i32, Page)> {
        let mut pages = Vec::new();
        for n in 1usize..=10_000 {
            let Some(page) = self.subsystems.attachments.page(file, n) else {
                break;
            };
            pages.push((n as i32, page));
        }
        pages
    }
}
