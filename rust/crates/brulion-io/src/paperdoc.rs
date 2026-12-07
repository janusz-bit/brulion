//! The paper document behind the PDF exporter and printing (`paper.h`, `paperdoc_p.h`,
//! `paperdoc.cpp`): the paper HTML ([`crate::paperhtml`]) with its pictures prepared, the page
//! layout (portrait, 20 mm margins) and what a renderer is given to lay out and paint on pages.
//!
//! **What is not here.** The C++ turns the paper HTML into a `QTextDocument` over QtGui and lets
//! `QPdfWriter` lay it out and paint it (fonts, line breaking, tables across pages, the page
//! numbers, embedded fonts and images in the PDF's bytes). That needs a layout engine and a PDF
//! writer; docs/RUST.md "What replaces what" names `krilla` or `printpdf` for the PDF and leaves the
//! layout open (see "Open questions"). So the crate holds the layout-independent half — the
//! document model, the pages' size and margins, the style sheet, the limits — and the seam the
//! missing half plugs into: [`PaperRenderer`].

use std::collections::HashMap;
use std::rc::Rc;

use crate::exporter::ExportInput;
use crate::paperhtml::PaperHtml;
use crate::paperpicture::PicturePreparer;
use crate::papersize::{PAPER_MARGIN_MILLIMETRES, PaperSize, paper_page_millimetres};

pub use crate::paperstyle::PAPER_STYLE_SHEET;

/// The widest indentation of a block (a fraction of the text width).
pub const MAX_INDENT_FRACTION: f64 = 0.35;
/// The largest side of a picture kept for paper, in pixels (larger ones are scaled down by the
/// renderer's preparer).
pub const MAX_PICTURE_SIDE: i32 = 2400;

/// The page layout of the exports: portrait, 20 mm margins (`paperLayout`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PaperLayout {
    pub size: PaperSize,
    /// The same margin on every side, in millimetres.
    pub margin_millimetres: f64,
}

/// The page layout of a paper size.
pub fn paper_layout(size: PaperSize) -> PaperLayout {
    PaperLayout {
        size,
        margin_millimetres: PAPER_MARGIN_MILLIMETRES,
    }
}

impl PaperLayout {
    /// The page in millimetres (width, height).
    pub fn page_millimetres(&self) -> (f64, f64) {
        paper_page_millimetres(self.size)
    }

    /// The page in PDF points, 1/72 inch (A4: 595.3 × 841.9; Letter: 612 × 792).
    pub fn page_points(&self) -> (f64, f64) {
        let (w, h) = self.page_millimetres();
        (w / 25.4 * 72.0, h / 25.4 * 72.0)
    }

    /// The text area in CSS px, 1/96 inch (`paperTextArea(QPageLayout)`): what pictures and tables
    /// are fitted to.
    pub fn text_area(&self) -> (f64, f64) {
        let (w, h) = self.page_millimetres();
        let margins = 2.0 * self.margin_millimetres;
        let css = |millimetres: f64| millimetres / 25.4 * 96.0;
        (css(w - margins), css(h - margins))
    }
}

/// A picture of the paper document: what the DOCX embeds and the renderer paints.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PaperPicture {
    /// PNG or JPEG bytes (the attachment's own when it is one of those).
    pub data: Vec<u8>,
    /// "png" | "jpeg".
    pub format: String,
    /// The size it is shown at, in CSS pixels (1/96 inch).
    pub size: (f64, f64),
    pub alt: String,
}

/// The notes of an export for pages of a layout: the paper HTML and its pictures by their
/// resource names ("brulion-picture:1"…).
#[derive(Debug)]
pub struct PaperDocument {
    layout: PaperLayout,
    html: PaperHtml,
    pictures: HashMap<String, PaperPicture>,
}

impl PaperDocument {
    /// The notes of `input` (cleaned: `run_export`) for pages of `layout`; pictures through
    /// `prepare` (none: PNG and JPEG as they are).
    pub fn new(
        input: &ExportInput,
        layout: PaperLayout,
        prepare: Option<PicturePreparer>,
    ) -> PaperDocument {
        let html = PaperHtml::new(input, layout.text_area(), prepare);
        let pictures = html
            .pictures()
            .iter()
            .map(|(name, p)| {
                (
                    name.clone(),
                    PaperPicture {
                        data: p.data.clone(),
                        format: p.format.clone(),
                        size: p.size,
                        alt: p.alt.clone(),
                    },
                )
            })
            .collect();
        PaperDocument {
            layout,
            html,
            pictures,
        }
    }

    pub fn layout(&self) -> &PaperLayout {
        &self.layout
    }

    /// The paper HTML the document is made of.
    pub fn paper_html(&self) -> &PaperHtml {
        &self.html
    }

    /// The pictures by their resource names.
    pub fn pictures(&self) -> &HashMap<String, PaperPicture> {
        &self.pictures
    }

    pub fn warnings(&self) -> &[String] {
        self.html.warnings()
    }

    /// The note's title (one note), else the notebook's name.
    pub fn title(&self) -> &str {
        self.html.title()
    }

    pub fn note_count(&self) -> usize {
        self.html.note_count()
    }

    /// The text width of the layout in CSS pixels.
    pub fn text_width(&self) -> f64 {
        self.html.text_width()
    }

    /// The widest left margin of a block, in CSS pixels (deeper indentation is capped to it).
    pub fn max_margin(&self) -> f64 {
        self.text_width() * MAX_INDENT_FRACTION
    }
}

/// A PDF a renderer made of a paper document.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RenderedPdf {
    /// The bytes: PDF 1.6, the fonts embedded, the title, the creator "Brulion".
    pub data: Vec<u8>,
    /// The number of pages.
    pub pages: usize,
    /// Problems of the rendering (to the export's warnings).
    pub warnings: Vec<String>,
}

/// What lays a paper document out on pages and paints it — the half of the paper library the crate
/// does not hold (see the module's text). The contract is the C++'s `PaperDocument::paint` and
/// `PdfExporter`: the HTML ([`PaperDocument::paper_html`]) laid out with the style sheet
/// ([`PAPER_STYLE_SHEET`], the fixed-width font's family for `MONO`) at the layout's page size and
/// margins, 96 px to the inch; each note after the first on a page of its own
/// (`page-break-before:always`); the task checkboxes of the items' first characters
/// ([`crate::paperhtml::UNCHECKED_MARK`], [`crate::paperhtml::CHECKED_MARK`]) as the list markers;
/// list indents capped at [`crate::paperhtml::MAX_LIST_INDENT`] and left margins at
/// [`PaperDocument::max_margin`]; only the document's own pictures loaded (never a file, the app's
/// resources or the network); a page number "n / N" at the bottom of each page when there is more
/// than one.
pub trait PaperRenderer {
    /// What prepares the pictures of a document this renderer paints (the C++'s QImage preparer:
    /// decoded, turned by their EXIF orientation, scaled to [`MAX_PICTURE_SIDE`], re-encoded when
    /// neither PNG nor JPEG, an SVG rasterized at twice its size on white); `None`: PNG and JPEG
    /// as they are.
    fn picture_preparer(&self) -> Option<PicturePreparer>;

    /// The document as a PDF; `None` when it cannot be painted.
    fn render_pdf(&self, document: &PaperDocument) -> Option<RenderedPdf>;
}

/// A renderer shared by the exporters.
pub type SharedRenderer = Rc<dyn PaperRenderer>;
