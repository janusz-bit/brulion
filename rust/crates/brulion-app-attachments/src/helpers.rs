//! Pure helpers of `src/app/attachments/attachmentindexer.{h,cpp}`.
//!
//! Covers attachment classification, EXIF orientation box projection, record upgrades from older
//! extractors, PDF/picture OCR sizing, OCR word-to-page assembly, document picture selection,
//! Tesseract language display names, and cache size formatting.

use brulion_attachments::{
    DocumentText, Kind, MAX_PAGE_TEXT, Page, PageSource, Record, Word, document_format_of,
    is_document_kind, join_ocr_words, kind_of,
};
use brulion_qt::ends_with_ignoring_case;
use brulion_qt::geom::{Point, Rect, Size};
use brulion_util::paths::{basename, is_pdf_path};
use brulion_util::pictureheader::read_picture_header;
use brulion_util::unicode::{is_letter_or_number, is_space, to_lower};

use crate::host::OcrResult;

/// Bump when what is read from a file changes: records from an older extractor are upgraded or
/// re-extracted (`AttachmentIndexer::ExtractorVersion`).
///
/// * 2: an OCR picture's word boxes lie on the picture as its EXIF orientation shows it
///   ([`upgraded_record`] turns version 1's).
/// * 3: pictures inside documents wait for OCR (documents are read again; PDFs and pictures come
///   up as they are).
pub const EXTRACTOR_VERSION: u32 = 3;

/// Maximum pictures OCR reads on one document page (`AttachmentIndexer::MaxPicturesPerPage`).
pub const MAX_PICTURES_PER_PAGE: usize = 16;

/// A PDF page with fewer letters and digits of its own waits for OCR
/// (`AttachmentIndexer::MinTextLayerLetters`).
pub const MIN_TEXT_LAYER_LETTERS: usize = 8;

/// Pictures larger than this are not read (`AttachmentIndexer::MaxPictureBytes`).
pub const MAX_PICTURE_BYTES: i64 = 64 * 1024 * 1024;

/// Default device cache cap in bytes (`AttachmentIndexer::DefaultCacheBytes`, 512 MiB).
pub const DEFAULT_CACHE_BYTES: i64 = 512 * 1024 * 1024;

/// Largest page side rendered (`platform::MaxPdfPageSide`).
pub const MAX_PDF_PAGE_SIDE: i32 = 8192;

/// Largest pixel count fed to OCR (`platform::MaxOcrPixels`).
pub const MAX_OCR_PIXELS: i64 = 24_000_000;

/// Integer pixel dimensions (`QSize`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PixelSize {
    pub width: i32,
    pub height: i32,
}

impl PixelSize {
    pub const fn new(width: i32, height: i32) -> Self {
        PixelSize { width, height }
    }

    /// True when either side is not positive (`QSize::isEmpty`).
    pub const fn is_empty(self) -> bool {
        self.width <= 0 || self.height <= 0
    }
}

/// EXIF image orientation bitflags matching Qt's `QImageIOHandler::Transformations` (`0..=7`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct ImageTransformation(u32);

impl ImageTransformation {
    pub const NONE: Self = Self(0);
    pub const MIRROR: Self = Self(1);
    pub const FLIP: Self = Self(2);
    pub const ROTATE_180: Self = Self(1 | 2);
    pub const ROTATE_90: Self = Self(4);
    pub const MIRROR_AND_ROTATE_90: Self = Self(1 | 4);
    pub const FLIP_AND_ROTATE_90: Self = Self(2 | 4);
    pub const ROTATE_270: Self = Self(1 | 2 | 4);

    /// Construct from Qt's `QImageIOHandler::Transformations::toInt()` bitmask.
    pub const fn from_bits(bits: u32) -> Self {
        Self(bits & 0x7)
    }

    pub const fn bits(self) -> u32 {
        self.0
    }

    pub const fn contains(self, flag: Self) -> bool {
        (self.0 & flag.0) == flag.0
    }

    /// Map an EXIF orientation tag (`1..=8`) to Qt's `QImageIOHandler::Transformation` flags.
    pub const fn from_exif(orientation: u8) -> Self {
        match orientation {
            2 => Self::MIRROR,
            3 => Self::ROTATE_180,
            4 => Self::FLIP,
            5 => Self::FLIP_AND_ROTATE_90,
            6 => Self::ROTATE_90,
            7 => Self::MIRROR_AND_ROTATE_90,
            8 => Self::ROTATE_270,
            _ => Self::NONE,
        }
    }

    /// Read the EXIF orientation from raw picture header bytes via `brulion-util`.
    pub fn from_picture_bytes(bytes: &[u8]) -> Self {
        Self::from_exif(read_picture_header(bytes).orientation)
    }
}

/// Pictures with text worth reading by OCR: PNG, JPEG, WebP, BMP (no SVG, GIF, icons).
pub fn is_ocr_picture(path: &str) -> bool {
    const EXTS: [&str; 5] = [".png", ".jpg", ".jpeg", ".webp", ".bmp"];
    EXTS.iter().any(|ext| ends_with_ignoring_case(path, ext))
}

/// Whether `path` is indexed by [`crate::AttachmentIndexer`] (`isSearchableAttachment`):
/// indexable (not ignored, not a sync conflict copy) and a PDF, OCR picture, or supported document.
pub fn is_searchable_attachment(path: &str) -> bool {
    brulion_index::is_indexable(path)
        && (is_pdf_path(path) || is_ocr_picture(path) || document_format_of(path).is_some())
}

/// Record [`Kind`] inferred from a vault path (`kindOfFile`).
pub fn kind_of_file(path: &str) -> Kind {
    if is_pdf_path(path) {
        return Kind::Pdf;
    }
    if let Some(format) = document_format_of(path) {
        return kind_of(format);
    }
    Kind::Picture
}

/// Lowercase file suffix without leading dot (`QFileInfo(path).suffix().toLower()`).
pub fn image_suffix(path: &str) -> String {
    let base = basename(path);
    match base.rfind('.') {
        Some(dot) => to_lower(&base[dot + 1..]),
        None => String::new(),
    }
}

/// Count letters and numbers in `text` (`lettersIn` / `QChar::isLetterOrNumber`).
pub fn letters_in(text: &str) -> usize {
    text.chars().filter(|&c| is_letter_or_number(c)).count()
}

/// Version string passed to PDF reader leases (`fileVersion`).
pub fn file_version(size: i64, mtime: i64) -> String {
    format!("{mtime}-{size}")
}

/// Whether `page` still needs OCR in `languages` (`wantsOcr`).
pub fn wants_ocr(page: &Page, languages: &str) -> bool {
    match page.source {
        PageSource::NeedsOcr => true,
        PageSource::Ocr | PageSource::OcrFailed => page.ocr_languages != languages,
        PageSource::Unread | PageSource::TextLayer => false,
    }
}

/// 1-based page numbers in `record` that still want OCR in `languages` (`pagesForOcr`).
pub fn pages_for_ocr(record: &Record, languages: &str) -> Vec<usize> {
    if record.locked || record.unreadable {
        return Vec::new();
    }
    record
        .pages
        .iter()
        .enumerate()
        .filter(|(_, page)| wants_ocr(page, languages))
        .map(|(i, _)| i + 1)
        .collect()
}

/// Keep a page's own few text-layer words after OCR's output when OCR missed them (`withOwnWords`).
pub fn with_own_words(mut read: Page, before: &Page) -> Page {
    let own = if before.source == PageSource::NeedsOcr {
        before.text.trim()
    } else {
        ""
    };
    if !own.is_empty() && !brulion_text::fold_key(&read.text).contains(&brulion_text::fold_key(own))
    {
        if !read.text.is_empty() {
            read.text.push_str("\n\n");
        }
        read.text.push_str(own);
    }
    read
}

/// Project a normalized box (`0..=1`) from stored pixel coordinates onto the picture as shown after
/// applying its EXIF `transformation` (`orientedBox`).
pub fn oriented_box(box_: Rect, transformation: ImageTransformation) -> Rect {
    // Qt's reader applies mirror / flip first, then a 90° clockwise turn (Rotate270 is all three).
    let shown = |mut p: Point| -> Point {
        if transformation.contains(ImageTransformation::MIRROR) {
            p.x = 1.0 - p.x;
        }
        if transformation.contains(ImageTransformation::FLIP) {
            p.y = 1.0 - p.y;
        }
        if transformation.contains(ImageTransformation::ROTATE_90) {
            p = Point::new(1.0 - p.y, p.x);
        }
        p
    };
    Rect::from_points(shown(box_.top_left()), shown(box_.bottom_right())).normalized()
}

/// Bring a cached record from an older extractor version up to [`EXTRACTOR_VERSION`] without
/// re-reading the source file when possible (`upgradedRecord`).
///
/// * Version 1 → 2: turns a picture's OCR word boxes by `transformation`; PDFs keep theirs.
/// * Version 2 → 3: non-document records are unchanged in 3; document records stay at 2 so they
///   are re-extracted to discover embedded pictures.
/// * Records of any other version come back unchanged.
pub fn upgraded_record(mut record: Record, transformation: ImageTransformation) -> Record {
    if record.extractor == 1 {
        record.extractor = 2;
        if record.kind == Kind::Picture {
            for page in &mut record.pages {
                for word in &mut page.words {
                    word.bounds = oriented_box(word.bounds, transformation);
                }
            }
        }
    }
    if record.extractor == 2 && !is_document_kind(record.kind) {
        record.extractor = 3;
    }
    record
}

/// Archive entries of pictures on 1-based `page` of a document, capped at
/// [`MAX_PICTURES_PER_PAGE`] (`picturesOn`).
pub fn pictures_on(text: &DocumentText, page: usize) -> Vec<String> {
    text.pictures
        .iter()
        .filter(|picture| picture.page == page)
        .take(MAX_PICTURES_PER_PAGE)
        .map(|picture| picture.entry.clone())
        .collect()
}

/// Assemble a document page after running OCR on its embedded pictures (`documentPageFromOcr`).
///
/// Keeps the page's own trimmed text followed by non-empty picture texts separated by blank lines,
/// truncated to [`MAX_PAGE_TEXT`] UTF-16 units; carries no word boxes because the boxes belong to
/// the pictures rather than the document page.
pub fn document_page_from_ocr(
    own: &str,
    pictures: &[String],
    any_read: bool,
    languages: &str,
) -> Page {
    let mut parts: Vec<&str> = Vec::with_capacity(1 + pictures.len());
    let trimmed_own = own.trim();
    if !trimmed_own.is_empty() {
        parts.push(trimmed_own);
    }
    for picture in pictures {
        if !picture.is_empty() {
            parts.push(picture.as_str());
        }
    }
    let joined = parts.join("\n\n");
    Page {
        source: if any_read {
            PageSource::Ocr
        } else {
            PageSource::OcrFailed
        },
        text: brulion_qt::left(&joined, MAX_PAGE_TEXT).to_owned(),
        ocr_languages: languages.to_owned(),
        words: Vec::new(),
    }
}

/// Pixel dimensions for a PDF page of `points` scaled so the long side is `max_side`
/// (`platform::pdfPagePixels`).
pub fn pdf_page_pixels(points: Size, max_side: i32) -> PixelSize {
    if !points.width.is_finite()
        || !points.height.is_finite()
        || points.width <= 0.0
        || points.height <= 0.0
    {
        return PixelSize::default();
    }
    let side = max_side.clamp(1, MAX_PDF_PAGE_SIDE);
    let k = f64::from(side) / points.width.max(points.height);
    PixelSize {
        width: ((points.width * k).round() as i32).clamp(1, side),
        height: ((points.height * k).round() as i32).clamp(1, side),
    }
}

/// Pixel dimensions a PDF page of `points` is rendered at for OCR: roughly 300 dpi, with the long
/// side clamped to `1000..=4200` px (`ocrPagePixels`).
pub fn ocr_page_pixels(points: Size) -> PixelSize {
    if !points.width.is_finite()
        || !points.height.is_finite()
        || points.width <= 0.0
        || points.height <= 0.0
    {
        return PixelSize::default();
    }
    let long_side = points.width.max(points.height) * 300.0 / 72.0;
    pdf_page_pixels(points, long_side.clamp(1000.0, 4200.0) as i32)
}

/// Downscaled size for an OCR picture exceeding 4200 px on a side or [`MAX_OCR_PIXELS`] total
/// (`ocrPictureOf`'s scale-down rule); `None` when no downscaling is needed or `raw` is empty.
pub fn ocr_picture_target_size(raw: PixelSize) -> Option<PixelSize> {
    if raw.is_empty() {
        return None;
    }
    let w = f64::from(raw.width);
    let h = f64::from(raw.height);
    let scale = 1.0_f64
        .min(4200.0 / w.max(h))
        .min((MAX_OCR_PIXELS as f64 / (w * h)).sqrt());
    if scale < 1.0 {
        Some(PixelSize {
            width: (w * scale).round() as i32,
            height: (h * scale).round() as i32,
        })
    } else {
        None
    }
}

/// Upscaled size for small pictures (`max(w, h) < 1500` doubled for sharper OCR).
pub fn ocr_upscaled_size(size: PixelSize) -> PixelSize {
    if !size.is_empty() && size.width.max(size.height) < 1500 {
        PixelSize::new(size.width.saturating_mul(2), size.height.saturating_mul(2))
    } else {
        size
    }
}

/// Convert an [`OcrResult`] and the OCR image's `picture` size into a [`Page`] (`pageFromOcr`).
pub fn page_from_ocr(result: &OcrResult, picture: PixelSize, languages: &str) -> Page {
    if !result.ok || picture.is_empty() {
        return Page {
            source: PageSource::OcrFailed,
            ocr_languages: languages.to_owned(),
            ..Page::default()
        };
    }
    let w_px = f64::from(picture.width);
    let h_px = f64::from(picture.height);
    let mut texts = Vec::with_capacity(result.words.len());
    let mut lines = Vec::with_capacity(result.words.len());
    let mut blocks = Vec::with_capacity(result.words.len());
    let mut words = Vec::with_capacity(result.words.len());
    for w in &result.words {
        texts.push(w.text.clone());
        lines.push(w.line);
        blocks.push(w.block);
        words.push(Word {
            start: 0,
            length: 0,
            bounds: Rect::new(
                f64::from(w.bounds.x) / w_px,
                f64::from(w.bounds.y) / h_px,
                f64::from(w.bounds.width) / w_px,
                f64::from(w.bounds.height) / h_px,
            ),
        });
    }
    let text = join_ocr_words(&texts, &lines, &blocks, &mut words);
    Page {
        source: PageSource::Ocr,
        text,
        ocr_languages: languages.to_owned(),
        words,
    }
}

/// Native display names for Tesseract ISO 639-2 codes (`AttachmentIndexer::languageNames`):
/// `"pol+eng"` → `"Polski, English"`. Unknown codes stay as given.
pub fn language_names(codes: &str) -> String {
    let mut names = Vec::new();
    for code in codes.split(|c: char| c == '+' || c == ',' || is_space(c)) {
        if code.is_empty() {
            continue;
        }
        let base = code.split('_').next().unwrap_or(code);
        let name = iso639_2_native_name(&to_lower(base)).unwrap_or(code);
        names.push(name.to_owned());
    }
    names.join(", ")
}

fn iso639_2_native_name(code: &str) -> Option<&'static str> {
    Some(match code {
        "pol" => "Polski",
        "eng" => "English",
        "deu" | "ger" => "Deutsch",
        "fra" | "fre" => "Français",
        "spa" => "Español",
        "ita" => "Italiano",
        "por" => "Português",
        "nld" | "dut" => "Nederlands",
        "ces" | "cze" => "Čeština",
        "slk" | "slo" => "Slovenčina",
        "ukr" => "Українська",
        "rus" => "Русский",
        "lit" => "Lietuvių",
        "lav" => "Latviešu",
        "hun" => "Magyar",
        "swe" => "Svenska",
        "dan" => "Dansk",
        "nor" => "Norsk",
        "nob" => "Norsk bokmål",
        "nno" => "Norsk nynorsk",
        "fin" => "Suomi",
        "bel" => "Беларуская",
        "ron" | "rum" => "Română",
        "ell" | "gre" => "Ελληνικά",
        "tur" => "Türkçe",
        "chi" | "zho" => "中文",
        "jpn" => "日本語",
        "kor" => "한국어",
        "ara" => "العربية",
        "heb" => "עברית",
        "hin" => "हिन्दी",
        "vie" => "Tiếng Việt",
        "tha" => "ไทย",
        "ind" => "Bahasa Indonesia",
        "cat" => "Català",
        "hrv" => "Hrvatski",
        "srp" => "Српски",
        "bul" => "Български",
        "slv" => "Slovenščina",
        "est" => "Eesti",
        "isl" | "ice" => "Íslenska",
        "lat" => "Latina",
        "eus" | "baq" => "Euskara",
        "glg" => "Galego",
        "gle" => "Gaeilge",
        "cym" | "wel" => "Cymraeg",
        "afr" => "Afrikaans",
        "sqi" | "alb" => "Shqip",
        "bos" => "Bosanski",
        "kat" | "geo" => "ქართული",
        "hye" | "arm" => "Հայերեն",
        "kaz" => "Қазақ тілі",
        "mkd" | "mac" => "Македонски",
        "msa" | "may" => "Bahasa Melayu",
        "fas" | "per" => "فارسی",
        "ben" => "বাংলা",
        "tam" => "தமிழ்",
        "tel" => "తెలుగు",
        "urd" => "اردو",
        "epo" => "Esperanto",
        _ => return None,
    })
}

/// Format a cache byte count in human-readable traditional units (`AttachmentIndexer::cacheSizeText`).
///
/// Mirrors `QLocale().formattedDataSize(bytes, 1, QLocale::DataSizeTraditionalFormat)` (base 1024,
/// one decimal place), using a decimal comma for Polish/German and other comma-decimal UI locales.
pub fn format_cache_size(bytes: i64, ui_language: &str) -> String {
    let magnitude = bytes.unsigned_abs();
    let power = if magnitude == 0 {
        0
    } else {
        (63 - magnitude.leading_zeros() as usize) / 10
    };
    if power == 0 {
        return format!("{bytes} bytes");
    }
    const UNITS: [&str; 6] = ["kB", "MB", "GB", "TB", "PB", "EB"];
    let unit = UNITS[(power - 1).min(UNITS.len() - 1)];
    let scaled = bytes as f64 / 1024f64.powi(power as i32);
    let formatted = format!("{scaled:.1} {unit}");
    if uses_decimal_comma(ui_language) {
        formatted.replace('.', ",")
    } else {
        formatted
    }
}

fn uses_decimal_comma(ui_language: &str) -> bool {
    let primary = to_lower(ui_language.trim());
    let lang = primary.split(['-', '_']).next().unwrap_or("");
    matches!(
        lang,
        "pl" | "de"
            | "fr"
            | "es"
            | "it"
            | "pt"
            | "nl"
            | "cs"
            | "sk"
            | "uk"
            | "ru"
            | "sv"
            | "da"
            | "nb"
            | "no"
            | "fi"
            | "ro"
            | "hu"
            | "lt"
            | "lv"
            | "el"
            | "tr"
    )
}
