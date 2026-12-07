//! The paper of the PDF and DOCX exports (`papersize.h`, `papersize.cpp`):
//! [`ExportInput::paper_size`](crate::exporter::ExportInput::paper_size) is `"a4"` or `"letter"`.

use brulion_util::unicode::eq_ignore_case;

/// The paper sizes of the paper documents.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PaperSize {
    #[default]
    A4,
    Letter,
}

/// The territories (ISO 3166 codes) where Letter is the paper usual: the United States, Canada,
/// Mexico, the Philippines, Chile, Colombia, Venezuela, Costa Rica, Guatemala, El Salvador, Puerto
/// Rico and the Dominican Republic.
const LETTER_TERRITORIES: [&str; 12] = [
    "US", "CA", "MX", "PH", "CL", "CO", "VE", "CR", "GT", "SV", "PR", "DO",
];

/// The paper usual in `territory` (an ISO 3166 alpha-2 code, case-insensitive): Letter in the
/// territories of [`paper_size_for_locale`], A4 everywhere else (Poland, no territory at all).
pub fn paper_size_for_territory(territory: &str) -> PaperSize {
    if LETTER_TERRITORIES
        .iter()
        .any(|t| eq_ignore_case(t, territory))
    {
        PaperSize::Letter
    } else {
        PaperSize::A4
    }
}

/// The paper usual where a locale is, by its name (`pl_PL`, `en-US`, `es_MX.UTF-8`, `C`): the
/// territory is the part after the language, or — for a language alone — the one Qt gives it
/// (`en` is the United States'; the C locale has none). The C++ asks `QLocale::territory()`.
pub fn paper_size_for_locale(name: &str) -> PaperSize {
    let base = name.split(['.', '@']).next().unwrap_or("");
    let mut parts = base.split(['_', '-']);
    let language = parts.next().unwrap_or("");
    let territory = parts
        .find(|p| p.len() == 2 && p.chars().all(|c| c.is_ascii_alphabetic()))
        .unwrap_or_else(|| if language == "en" { "US" } else { "" });
    paper_size_for_territory(territory)
}

/// `"a4"` | `"letter"`.
pub fn paper_size_id(size: PaperSize) -> &'static str {
    match size {
        PaperSize::Letter => "letter",
        PaperSize::A4 => "a4",
    }
}

/// The size an id names (`"a4"`, `"letter"`, case-insensitive); A4 for anything else.
pub fn paper_size_from_id(id: &str) -> PaperSize {
    if eq_ignore_case(id, "letter") {
        PaperSize::Letter
    } else {
        PaperSize::A4
    }
}

/// The page of `size` portrait in millimetres (A4: 210 × 297; Letter: 8.5 × 11 in).
pub fn paper_page_millimetres(size: PaperSize) -> (f64, f64) {
    match size {
        PaperSize::Letter => (215.9, 279.4),
        PaperSize::A4 => (210.0, 297.0),
    }
}

/// The margins of the paper documents' page (20 mm), in millimetres.
pub const PAPER_MARGIN_MILLIMETRES: f64 = 20.0;

/// The paper documents' text area on a portrait page of `size` (20 mm margins), in CSS px (1/96
/// inch): what pictures and tables are fitted to.
pub fn paper_text_area(size: PaperSize) -> (f64, f64) {
    let (width, height) = paper_page_millimetres(size);
    let margins = 2.0 * PAPER_MARGIN_MILLIMETRES;
    let css = |millimetres: f64| millimetres / 25.4 * 96.0;
    (css(width - margins), css(height - margins))
}
