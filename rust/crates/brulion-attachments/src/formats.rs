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
    FORMATS.iter().find(|f| f.0 == format).map_or(Kind::Docx, |f| f.1)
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
        unreadable: matches!(text.status, DocumentStatus::Unreadable | DocumentStatus::TooLarge),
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
