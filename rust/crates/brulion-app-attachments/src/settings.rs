//! UI-free settings and status presentation helpers from
//! `src/app/qml/attachments/AttachmentSettings.qml`.
//!
//! All user-visible texts go through `brulion_tr::tr!` using the exact `"AttachmentSettings"`
//! context and source strings already present in `i18n/*.ts` (docs/RUST.md R12).

use brulion_tr::tr;
use brulion_util::paths::basename;
use brulion_util::unicode::is_space;

use crate::events::IndexerState;
use crate::helpers::language_names;
use crate::indexer::AttachmentIndexer;

/// Split a `+`-joined OCR language string (e.g. `"pol+eng"`) into non-empty codes.
pub fn codes_of(languages: &str) -> Vec<String> {
    languages
        .split('+')
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Manually chosen OCR language codes from `setting` (empty when `"auto"`).
pub fn chosen_languages(setting: &str) -> Vec<String> {
    if setting == "auto" {
        return Vec::new();
    }
    setting
        .split(|c: char| c == '+' || c == ',' || is_space(c))
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Languages shown as checked in settings: manually chosen codes, or the active automatic codes.
pub fn ticked_languages(setting: &str, active_languages: &str) -> Vec<String> {
    if setting == "auto" {
        codes_of(active_languages)
    } else {
        chosen_languages(setting)
    }
}

/// Return `codes` with `code` added (`on = true`) or removed (`on = false`), without duplicates.
pub fn with_language(codes: &[String], code: &str, on: bool) -> Vec<String> {
    let mut out: Vec<String> = codes
        .iter()
        .filter(|c| c.as_str() != code)
        .cloned()
        .collect();
    if on && !code.is_empty() {
        out.push(code.to_owned());
    }
    out
}

/// Next `ocr_languages_setting` value after toggling `code` to `on`.
///
/// The first manual change from `"auto"` starts from `active_languages`; removing the last
/// language falls back to `"auto"`.
pub fn toggle_language(setting: &str, active_languages: &str, code: &str, on: bool) -> String {
    let chosen = chosen_languages(setting);
    let base = if chosen.is_empty() {
        codes_of(active_languages)
    } else {
        chosen
    };
    let next = with_language(&base, code, on);
    if next.is_empty() {
        "auto".to_owned()
    } else {
        next.join("+")
    }
}

/// Explanation of why OCR is unavailable on this device (empty when available or unknown).
pub fn unavailable_text(reason: &str, is_windows: bool, user_data_dir: &str) -> String {
    match reason {
        "unsupported" => tr!(
            "AttachmentSettings",
            "Text recognition is not available in this version of Brulion (Android, the browser). PDFs are still searched by their own text."
        ),
        "noLibrary" => {
            if is_windows {
                tr!(
                    "AttachmentSettings",
                    "Text recognition needs Tesseract OCR installed on this computer (the installer of UB Mannheim, with Polish and English). Brulion finds it in Program Files and uses it after a restart."
                )
            } else {
                tr!(
                    "AttachmentSettings",
                    "Text recognition needs Tesseract OCR on this computer: install the packages tesseract-ocr, tesseract-ocr-pol and tesseract-ocr-eng (or your system's equivalent) and restart Brulion."
                )
            }
        }
        "noLanguages" => tr!(
            "AttachmentSettings",
            "Tesseract is installed, but without any language: add its language files (*.traineddata) to %1 or install your system's tesseract language packages.",
            user_data_dir
        ),
        "probing" => tr!(
            "AttachmentSettings",
            "Looking for text recognition on this device…"
        ),
        _ => String::new(),
    }
}

/// Human-readable description of the indexer's current activity (empty when idle or off).
pub fn status_text(indexer: &AttachmentIndexer) -> String {
    match indexer.state() {
        IndexerState::Reading => tr!(
            "AttachmentSettings",
            "Reading attachments… %1 of %2",
            indexer.files_done(),
            indexer.files_total()
        ),
        IndexerState::Recognizing => tr!(
            "AttachmentSettings",
            "Recognizing text: page %1 of %2 in “%3” (%4 of %5 pages waiting for OCR done)",
            indexer.current_page(),
            indexer.current_pages(),
            basename(indexer.current_file()),
            indexer.pages_recognized(),
            indexer.pages_to_recognize()
        ),
        IndexerState::Waiting => tr!("AttachmentSettings", "Waiting for the sync to end."),
        IndexerState::Paused => tr!("AttachmentSettings", "Paused."),
        IndexerState::Unavailable => tr!(
            "AttachmentSettings",
            "This version of Brulion reads no PDFs and recognizes no text."
        ),
        IndexerState::Off | IndexerState::Idle => String::new(),
    }
}

/// Description text for the "Search in attachments" switch.
pub fn search_text(pdf_text_available: bool, document_text_available: bool) -> String {
    if pdf_text_available {
        tr!(
            "AttachmentSettings",
            "The text of PDFs, page by page, and of documents (DOCX, PPTX, ODT, EPUB, XLSX, ODS, ODP); a result opens the PDF at its page with the words highlighted."
        )
    } else if document_text_available {
        tr!(
            "AttachmentSettings",
            "The text of documents (DOCX, PPTX, ODT, EPUB, XLSX, ODS, ODP). PDFs are not read in this version of Brulion; pictures are found by their names (and with text recognition by their words)."
        )
    } else {
        tr!(
            "AttachmentSettings",
            "PDFs are not read in this version of Brulion; pictures are found by their names (and with text recognition by their words)."
        )
    }
}

/// Description text for the OCR recognition languages row.
pub fn languages_text(setting: &str, active_languages: &str) -> String {
    if active_languages.is_empty() {
        return tr!(
            "AttachmentSettings",
            "None of the chosen languages is installed."
        );
    }
    let names = language_names(active_languages);
    if setting == "auto" {
        tr!(
            "AttachmentSettings",
            "Automatic — now %1 (the language of Brulion and English).",
            names
        )
    } else {
        tr!(
            "AttachmentSettings",
            "Now %1. Changing them reads the recognized pages again.",
            names
        )
    }
}

/// Summary text of indexed files/pages in the current notebook plus live status.
pub fn notebook_text(indexer: &AttachmentIndexer) -> String {
    let read = if indexer.indexed_files() == 0 {
        tr!("AttachmentSettings", "No PDFs or pictures read yet.")
    } else {
        let files = tr!("AttachmentSettings", "%n file(s) read")
            .replace("%n", &indexer.indexed_files().to_string());
        let pages = tr!("AttachmentSettings", "%n page(s) with text")
            .replace("%n", &indexer.indexed_pages().to_string());
        format!("{files}, {pages}.")
    };
    let status = status_text(indexer);
    if status.is_empty() {
        read
    } else {
        format!("{read} {status}")
    }
}

/// Description text for the device cache row.
pub fn cache_text(cache_size_text: &str) -> String {
    tr!(
        "AttachmentSettings",
        "%1 for all notebooks. Clearing it reads the files again.",
        cache_size_text
    )
}

/// Confirmation dialog body when clearing the attachment text cache.
pub fn clear_confirm_message(ocr_enabled: bool) -> String {
    if ocr_enabled {
        tr!(
            "AttachmentSettings",
            "The PDFs, documents and pictures of every notebook on this device are read again, and their text recognized again — for many scans that takes long."
        )
    } else {
        tr!(
            "AttachmentSettings",
            "The PDFs, documents and pictures of every notebook on this device are read again."
        )
    }
}
