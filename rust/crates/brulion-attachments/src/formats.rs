//! The document formats (`documenttext.h`): what a file's name says, its record kind, the name the
//! search results give a kind, and the record a document's text makes.

use crate::record::{Kind, MAX_PAGE_TEXT, MAX_PAGES, Page, PageSource, Record};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DocumentFormat {
    Docx,
    Pptx,
    Odt,
    Epub,
    Xlsx,
    Ods,
    Odp,
    Rtf,
    Doc,
    Ppt,
}

const FORMATS: [(DocumentFormat, Kind, &str); 10] = [
    (DocumentFormat::Docx, Kind::Docx, ".docx"),
    (DocumentFormat::Pptx, Kind::Pptx, ".pptx"),
    (DocumentFormat::Odt, Kind::Odt, ".odt"),
    (DocumentFormat::Epub, Kind::Epub, ".epub"),
    (DocumentFormat::Xlsx, Kind::Xlsx, ".xlsx"),
    (DocumentFormat::Ods, Kind::Ods, ".ods"),
    (DocumentFormat::Odp, Kind::Odp, ".odp"),
    (DocumentFormat::Rtf, Kind::Rtf, ".rtf"),
    (DocumentFormat::Doc, Kind::Doc, ".doc"),
    (DocumentFormat::Ppt, Kind::Ppt, ".ppt"),
];

/// The format a file's name says (any case); `None` for any other name.
pub fn document_format_of(path: &str) -> Option<DocumentFormat> {
    let units = brulion_util::strings::utf16_len(path);
    FORMATS
        .iter()
        .find(|(_, _, suffix)| {
            units > suffix.len() && brulion_qt::ends_with_ignoring_case(path, suffix)
        })
        .map(|f| f.0)
}

pub fn kind_of(format: DocumentFormat) -> Kind {
    FORMATS
        .iter()
        .find(|f| f.0 == format)
        .map_or(Kind::Docx, |f| f.1)
}

pub fn document_format_of_kind(kind: Kind) -> Option<DocumentFormat> {
    FORMATS.iter().find(|f| f.1 == kind).map(|f| f.0)
}

pub fn is_document_kind(kind: Kind) -> bool {
    document_format_of_kind(kind).is_some()
}

/// "pdf", "picture", "presentation" (a PPTX or a PPT) or "document".
pub fn kind_name(kind: Kind) -> &'static str {
    match kind {
        Kind::Pdf => "pdf",
        Kind::Picture => "picture",
        Kind::Pptx | Kind::Ppt => "presentation",
        _ => "document",
    }
}

/// How reading a document ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DocumentStatus {
    Ok,
    #[default]
    Unreadable,
    Locked,
    TooLarge,
}

/// A picture of a document that OCR can read: the archive's entry and the page it is on.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DocumentPicture {
    /// 1-based.
    pub page: usize,
    pub entry: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DocumentText {
    pub status: DocumentStatus,
    pub pages: Vec<String>,
    pub truncated: bool,
    pub pictures: Vec<DocumentPicture>,
}

/// What a record keeps of `text` (see `documenttext.h`'s `documentRecord`).
pub fn document_record(format: DocumentFormat, text: &DocumentText, extractor: u32) -> Record {
    let mut record = Record {
        kind: kind_of(format),
        extractor,
        locked: text.status == DocumentStatus::Locked,
        unreadable: matches!(
            text.status,
            DocumentStatus::Unreadable | DocumentStatus::TooLarge
        ),
        ..Record::default()
    };
    if text.status != DocumentStatus::Ok {
        return record;
    }
    let pages = text.pages.len().min(MAX_PAGES);
    record.page_count = pages as i32;
    for (i, page) in text.pages[..pages].iter().enumerate() {
        let pictures = text.pictures.iter().any(|p| p.page == i + 1);
        record.pages.push(Page {
            source: if pictures {
                PageSource::NeedsOcr
            } else {
                PageSource::TextLayer
            },
            text: brulion_qt::left(page, MAX_PAGE_TEXT).to_owned(),
            ..Page::default()
        });
    }
    record
}

/// The bounds of reading a document (`DocumentLimits`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DocumentLimits {
    /// A larger file is not read (`TooLarge`).
    pub max_file_bytes: u64,
    /// The archive's entries.
    pub max_entries: usize,
    /// One part (a stream of a compound file), unpacked.
    pub max_part_bytes: u64,
    /// All the parts unpacked together.
    pub max_total_bytes: u64,
    /// All the text kept (UTF-16 units).
    pub max_text_chars: usize,
    /// DOCX / ODT / DOC / RTF: a page ends at the first paragraph end past this many characters.
    pub part_chars: usize,
    /// EPUB: a file's page is cut at the first paragraph end past this many characters.
    pub epub_unit_chars: usize,
    /// The pictures listed.
    pub max_pictures: usize,
}

impl Default for DocumentLimits {
    fn default() -> Self {
        DocumentLimits {
            max_file_bytes: 256 << 20,
            max_entries: 10_000,
            max_part_bytes: 32 << 20,
            max_total_bytes: 256 << 20,
            max_text_chars: 16_000_000,
            part_chars: 4000,
            epub_unit_chars: 30_000,
            max_pictures: 1000,
        }
    }
}

/// Pages of about `target` UTF-16 units: paragraphs joined by "\n", a page ends at the first
/// paragraph end past `target`.
pub fn paginate(paragraphs: &[String], target: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut page = String::new();
    let mut units = 0usize;
    for p in paragraphs {
        if !page.is_empty() {
            page.push('\n');
            units += 1;
        }
        page.push_str(p);
        units += brulion_util::strings::utf16_len(p);
        if units >= target {
            out.push(std::mem::take(&mut page));
            units = 0;
        }
    }
    if !page.is_empty() {
        out.push(page);
    }
    out
}

fn paginate16(paragraphs: &[Vec<u16>], target: usize) -> Vec<Vec<u16>> {
    let mut out = Vec::new();
    let mut page: Vec<u16> = Vec::new();
    for p in paragraphs {
        if !page.is_empty() {
            page.push(u16::from(b'\n'));
        }
        page.extend_from_slice(p);
        if page.len() >= target {
            out.push(std::mem::take(&mut page));
        }
    }
    if !page.is_empty() {
        out.push(page);
    }
    out
}

/// The text of the document read from `device` (random access; read from its position for RTF);
/// `None` when `cancelled` said true (see `documenttext.h`'s `extractDocumentText`).
pub fn extract_document_text<D: std::io::Read + std::io::Seek>(
    device: &mut D,
    format: DocumentFormat,
    limits: &DocumentLimits,
    cancelled: &mut dyn FnMut() -> bool,
) -> Option<DocumentText> {
    let mut result = DocumentText::default();
    let position = device.stream_position().ok();
    let size = device.seek(std::io::SeekFrom::End(0)).ok();
    let (Some(position), Some(size)) = (position, size) else {
        return Some(result);
    };
    if device.seek(std::io::SeekFrom::Start(position)).is_err() {
        return Some(result);
    }
    if size > limits.max_file_bytes {
        result.status = DocumentStatus::TooLarge;
        return Some(result);
    }
    match format {
        DocumentFormat::Rtf => {
            let mut data = Vec::new();
            let _ = device.read_to_end(&mut data);
            let paragraphs = crate::rtf::rtf_paragraphs16(&data, limits.max_text_chars, cancelled);
            if cancelled() {
                return None;
            }
            let Some((paragraphs, truncated)) = paragraphs else {
                return Some(result);
            };
            result.status = DocumentStatus::Ok;
            // (Counted with the lone surrogates a `\uN` can make, as the C++ counts them.)
            result.pages = paginate16(&paragraphs, limits.part_chars)
                .iter()
                .map(|p| crate::rtf::string16(p))
                .collect();
            result.truncated = truncated;
            Some(result)
        }
        DocumentFormat::Doc | DocumentFormat::Ppt => {
            let word = format == DocumentFormat::Doc;
            let read = if word {
                crate::office::read_word_binary(
                    device,
                    limits.max_part_bytes,
                    limits.max_text_chars,
                    cancelled,
                )
            } else {
                crate::office::read_power_point_binary(
                    device,
                    limits.max_part_bytes,
                    limits.max_text_chars,
                    cancelled,
                )
            }?;
            result.status = read.status;
            result.pages = if word {
                paginate(&read.parts, limits.part_chars)
            } else {
                read.parts
            };
            result.truncated = read.truncated;
            Some(result)
        }
        DocumentFormat::Docx
        | DocumentFormat::Pptx
        | DocumentFormat::Xlsx
        | DocumentFormat::Odt
        | DocumentFormat::Ods
        | DocumentFormat::Odp
        | DocumentFormat::Epub => {
            crate::zipdoc::extract_zip_document(device, size, format, limits, cancelled)
        }
    }
}
