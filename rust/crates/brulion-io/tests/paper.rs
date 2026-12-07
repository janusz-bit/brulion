//! The paper library's seam (`tst_io_paper.cpp`): the layout of the pages, the paper document's
//! model and the PDF exporter's plumbing around a [`PaperRenderer`] — a recording stand-in here.
//!
//! **Not ported** (the PDF backend is a decision to record in docs/RUST.md first — its "Open
//! questions" — and the rows read what a layout engine and a PDF writer make, or paint on a device):
//!
//! * `documentOfOnePage` (the blocks, markers, lists, links, table frame and pictures of the
//!   `QTextDocument`; its paper-HTML rows are in `docx.rs`: `document_of_one_page`);
//! * `tagTintsOnPaper`' first half (the blocks' backgrounds in the `QTextDocument`; the DOCX half is
//!   `docx.rs`' `tag_tints_on_paper_in_docx`);
//! * `documentOfSeveralNotes`' page-break policies, `documentLoadsOnlyItsPictures`' resource loads
//!   and `brokenPictures`' PDF half (their HTML rows are in `docx.rs`);
//! * `pdf` (the bytes: `%PDF-1.6`, `%%EOF`, `/FontFile2`, `/Subtype /Image`, the link, no
//!   `data:image`, no warnings), `pdfPaperSizes`' `/MediaBox` (the page size is pinned here on the
//!   layout the renderer is given), `pdfOfManyNotesHasAPagePerNote` (five notes, five pages),
//!   `printOnAPagedDevice` (`printNotes` on a `QPdfWriter`: pages ≥ 2, null device 0) and the PDF
//!   half of `hostile`;
//! * `hugeTableIsCut`' and `deepListsAreClamped`' `QTextTable` / `QTextList` rows (their HTML and
//!   DOCX rows are in `docx.rs`);
//! * `docxThroughLibreOffice` (it needs `soffice`, skipped without it).

mod common;

use std::cell::RefCell;
use std::rc::Rc;

use brulion_io::exporter::{ExportInput, run_export};
use brulion_io::exportpaper::exporters_with_paper;
use brulion_io::paperdoc::{
    PaperDocument, PaperRenderer, RenderedPdf, SharedRenderer, paper_layout,
};
use brulion_io::paperpicture::PicturePreparer;
use brulion_io::papersize::PaperSize;
use brulion_io::{FileEntry, ZipReadOptions, read_zip};
use jiff::civil::date;

fn text(path: &str, content: &str) -> FileEntry {
    FileEntry::new(path, content.as_bytes().to_vec())
}

/// What the renderer was asked to paint.
#[derive(Debug, Clone, PartialEq)]
struct Asked {
    page_points: (f64, f64),
    margin: f64,
    title: String,
    notes: usize,
    text_width: f64,
}

struct Recording {
    asked: RefCell<Vec<Asked>>,
    fail: bool,
}

impl PaperRenderer for Recording {
    fn picture_preparer(&self) -> Option<PicturePreparer> {
        None
    }

    fn render_pdf(&self, document: &PaperDocument) -> Option<RenderedPdf> {
        self.asked.borrow_mut().push(Asked {
            page_points: document.layout().page_points(),
            margin: document.layout().margin_millimetres,
            title: document.title().to_owned(),
            notes: document.note_count(),
            text_width: document.text_width(),
        });
        if self.fail {
            return None;
        }
        Some(RenderedPdf {
            data: b"%PDF-1.6\n%%EOF\n".to_vec(),
            pages: document.note_count().max(1),
            warnings: vec!["from the renderer".to_owned()],
        })
    }
}

fn renderer(fail: bool) -> (Rc<Recording>, SharedRenderer) {
    let recording = Rc::new(Recording {
        asked: RefCell::new(Vec::new()),
        fail,
    });
    let shared: SharedRenderer = recording.clone();
    (recording, shared)
}

fn page() -> ExportInput {
    ExportInput {
        files: vec![
            text(
                "Projekty/Remont łazienki.md",
                "# Remont łazienki\n\nTreść.\n",
            ),
            text("Zakupy.md", "- mleko\n"),
        ],
        vault_name: "Remont łazienki".to_owned(),
        now: Some(date(2026, 11, 3).at(10, 30, 0, 0)),
        ..ExportInput::default()
    }
}

#[test]
fn registry_with_the_paper_library() {
    let (_, shared) = renderer(false);
    // Registered (twice: once), in their place.
    let mut registry = exporters_with_paper(Some(shared.clone()));
    brulion_io::exportpaper::register_paper_exporters(&mut registry, Some(shared));
    let ids: Vec<&str> = registry.exporters().iter().map(|e| e.id()).collect();
    assert_eq!(
        ids,
        [
            "markdown-zip",
            "obsidian-zip",
            "logseq-zip",
            "html-site",
            "html-single",
            "pdf",
            "docx",
            "pandoc",
            "json",
            "ics",
            "opml",
            "tasks-csv"
        ]
    );
    for e in registry.exporters() {
        assert!(!e.name().is_empty());
        assert!(e.file_extension().starts_with('.'));
        // Every exporter copes with an empty vault.
        let r = run_export(e.as_ref(), &ExportInput::default());
        assert_eq!(r.files.len(), 1, "{}", e.id());
        assert!(r.files[0].name.ends_with(&e.file_extension()), "{}", e.id());
    }
    assert!(registry.by_id("nope").is_none());
}

#[test]
fn paper_layouts() {
    // (The C++ reads `QPageSize::A4` and the margins back: A4 and Letter, 20 mm.)
    let a4 = paper_layout(PaperSize::A4);
    assert_eq!(a4.size, PaperSize::A4);
    assert_eq!(a4.margin_millimetres, 20.0);
    assert_eq!(paper_layout(PaperSize::Letter).size, PaperSize::Letter);
    let (w, h) = a4.page_points();
    assert!(
        (w - 595.3).abs() < 1.0 && (h - 841.9).abs() < 1.0,
        "{w} × {h}"
    );
    let (w, h) = paper_layout(PaperSize::Letter).page_points();
    assert!(
        (w - 612.0).abs() < 1.0 && (h - 792.0).abs() < 1.0,
        "{w} × {h}"
    );
}

#[test]
fn the_pdf_exporter_hands_the_document_to_the_renderer() {
    let (recording, shared) = renderer(false);
    let registry = exporters_with_paper(Some(shared));
    let pdf = registry.by_id("pdf").expect("pdf");
    let mut input = page();
    input.files.retain(|f| f.path != "Zakupy.md");
    let r = run_export(pdf, &input);
    assert_eq!(r.files.len(), 1);
    let f = &r.files[0];
    assert_eq!(f.name, "Remont łazienki-2026-11-03.pdf");
    assert_eq!(f.mime, "application/pdf");
    assert!(f.data.starts_with(b"%PDF-1.6"));
    assert_eq!(r.warnings, ["from the renderer"]);
    let asked = recording.asked.borrow();
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].title, "Remont łazienki");
    assert_eq!(asked[0].notes, 1);
    assert_eq!(asked[0].margin, 20.0);
}

#[test]
fn pdf_paper_sizes() {
    let rows = [
        ("A4", "a4", (595.3, 841.9)),
        ("Letter", "letter", (612.0, 792.0)),
        ("unknown: A4", "tabloid", (595.3, 841.9)),
    ];
    for (row, paper, points) in rows {
        let (recording, shared) = renderer(false);
        let registry = exporters_with_paper(Some(shared));
        let mut input = page();
        input.paper_size = paper.to_owned();
        run_export(registry.by_id("pdf").expect("pdf"), &input);
        let asked = recording.asked.borrow()[0].clone();
        assert!((asked.page_points.0 - points.0).abs() < 1.0, "{row}");
        assert!((asked.page_points.1 - points.1).abs() < 1.0, "{row}");
        // The text area the pictures and tables are fitted to: the page less 20 mm each side, in
        // CSS px.
        let (page_width_mm, _) =
            paper_layout(brulion_io::papersize::paper_size_from_id(paper)).page_millimetres();
        assert!(
            (asked.text_width - (page_width_mm - 40.0) / 25.4 * 96.0).abs() < 1e-9,
            "{row}"
        );
    }
}

#[test]
fn the_pdf_exporter_without_fonts_or_when_it_cannot_paint() {
    // No renderer: no file and a word about it (the C++ without its GUI application).
    let registry = exporters_with_paper(None);
    let r = run_export(registry.by_id("pdf").expect("pdf"), &page());
    assert!(r.files.is_empty());
    assert_eq!(
        r.warnings,
        ["PDF and Word documents are made by the app (they need its fonts)."]
    );
    // A renderer that cannot paint: no file.
    let (recording, shared) = renderer(true);
    let registry = exporters_with_paper(Some(shared));
    let r = run_export(registry.by_id("pdf").expect("pdf"), &page());
    assert!(r.files.is_empty());
    assert_eq!(recording.asked.borrow().len(), 1);
}

#[test]
fn the_documents_of_the_two_papers_are_the_same_notes() {
    // The DOCX and the PDF read one paper HTML: the same notes in the same order.
    let (_, shared) = renderer(false);
    let registry = exporters_with_paper(Some(shared));
    let docx = run_export(registry.by_id("docx").expect("docx"), &page());
    let mut warnings = Vec::new();
    let parts = read_zip(
        &docx.files[0].data,
        &mut warnings,
        &ZipReadOptions::default(),
    );
    let document = common::entry_data(&parts, "word/document.xml");
    let xml = String::from_utf8_lossy(&document);
    assert!(xml.contains("Remont łazienki"));
    assert!(xml.contains("mleko"));
    assert_eq!(xml.matches("<w:pageBreakBefore/>").count(), 1);
}
