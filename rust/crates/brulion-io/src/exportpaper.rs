//! The PDF exporter (`export_paper.cpp`) and the registration of the paper library's exporters
//! (`registerPaperExporters`): the paper document ([`crate::paperdoc`]) painted by a
//! [`PaperRenderer`]. Without a renderer (the C++ without its GUI application: no fonts) the
//! exporter answers with a warning and no file.

use brulion_tr::tr;

use crate::exportdocx::paper_file_name;
use crate::exporter::{ExportInput, ExportResult, ExportedFile, Exporter, ExporterRegistry};
use crate::exporters::exporters_with_pictures;
use crate::paperdoc::{PaperDocument, SharedRenderer, paper_layout};
use crate::papersize::paper_size_from_id;

/// The "pdf" exporter.
#[derive(Clone, Default)]
pub struct PdfExporter {
    /// What paints the pages (none: the exporter has no fonts).
    pub renderer: Option<SharedRenderer>,
}

impl std::fmt::Debug for PdfExporter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PdfExporter")
            .field("renderer", &self.renderer.is_some())
            .finish()
    }
}

impl Exporter for PdfExporter {
    fn id(&self) -> &str {
        "pdf"
    }

    fn name(&self) -> String {
        tr!("IoMessages", "PDF document")
    }

    fn file_extension(&self) -> String {
        ".pdf".to_owned()
    }

    fn run(&self, input: &ExportInput) -> ExportResult {
        let mut r = ExportResult::default();
        let Some(renderer) = &self.renderer else {
            r.warnings.push(tr!(
                "IoMessages",
                "PDF and Word documents are made by the app (they need its fonts)."
            ));
            return r;
        };
        let layout = paper_layout(paper_size_from_id(&input.paper_size));
        let document = PaperDocument::new(input, layout, renderer.picture_preparer());
        let Some(pdf) = renderer.render_pdf(&document) else {
            return r;
        };
        r.warnings.extend(document.warnings().iter().cloned());
        r.warnings.extend(pdf.warnings);
        r.files.push(ExportedFile {
            name: paper_file_name(input, ".pdf"),
            mime: "application/pdf".to_owned(),
            data: pdf.data,
        });
        r
    }
}

/// The "pdf" exporter for a registry.
pub fn make_pdf_exporter(renderer: Option<SharedRenderer>) -> Box<dyn Exporter> {
    Box::new(PdfExporter { renderer })
}

/// Adds the "pdf" exporter to `registry` after "html-single", once (`registerPaperExporters`).
pub fn register_paper_exporters(registry: &mut ExporterRegistry, renderer: Option<SharedRenderer>) {
    registry.register_after(make_pdf_exporter(renderer), "html-single");
}

/// The exporters of an app with the paper library: [`crate::exporters::builtin_exporters`] with the
/// DOCX exporter's pictures prepared by the renderer's preparer and the PDF exporter after
/// "html-single".
pub fn exporters_with_paper(renderer: Option<SharedRenderer>) -> ExporterRegistry {
    let prepare = renderer.as_ref().and_then(|r| r.picture_preparer());
    let mut registry = exporters_with_pictures(prepare);
    register_paper_exporters(&mut registry, renderer);
    registry
}
