//! The DOCX exporter (`export_docx.cpp`): the paper HTML ([`crate::paperhtml`]) with the pictures
//! of the preparer ([`crate::paperpicture`]; none: PNG and JPEG as they are) written as Office Open
//! XML by Brulion ([`crate::docx`]). Word lays it out: no fonts or layout of ours are needed.

use brulion_tr::tr;

use crate::docx::{DocxOptions, write_docx};
use crate::exporter::{ExportInput, ExportResult, ExportedFile, Exporter};
use crate::exportutil::ExportVault;
use crate::paperhtml::PaperHtml;
use crate::paperpicture::PicturePreparer;
use crate::papersize::{paper_size_from_id, paper_text_area};

/// "<name>-<date><extension>" like the other exporters, without parsing the notes again (the paper
/// documents' names).
pub fn paper_file_name(input: &ExportInput, extension: &str) -> String {
    let named = ExportInput {
        vault_name: input.vault_name.clone(),
        now: input.now,
        ..ExportInput::default()
    };
    ExportVault::new(&named).file_name("", extension)
}

/// The "docx" exporter.
#[derive(Default, Clone)]
pub struct DocxExporter {
    /// What prepares the pictures (the C++'s global `picturePreparer()`).
    pub prepare: Option<PicturePreparer>,
}

impl std::fmt::Debug for DocxExporter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DocxExporter")
            .field("prepare", &self.prepare.is_some())
            .finish()
    }
}

impl Exporter for DocxExporter {
    fn id(&self) -> &str {
        "docx"
    }

    fn name(&self) -> String {
        tr!("IoMessages", "Word document (DOCX)")
    }

    fn file_extension(&self) -> String {
        ".docx".to_owned()
    }

    fn run(&self, input: &ExportInput) -> ExportResult {
        let mut r = ExportResult::default();
        let paper = paper_size_from_id(&input.paper_size);
        // (The paper HTML only: Word lays the document out, no text document is made.)
        let document = PaperHtml::new(input, paper_text_area(paper), self.prepare.clone());
        r.warnings.extend(document.warnings().iter().cloned());
        let options = DocxOptions {
            title: document.title().to_owned(),
            created: input.now,
            paper,
        };
        let docx = write_docx(&document, &options, &mut r.warnings);
        r.files.push(ExportedFile {
            name: paper_file_name(input, ".docx"),
            mime: "application/vnd.openxmlformats-officedocument.wordprocessingml.document"
                .to_owned(),
            data: docx,
        });
        r
    }
}

/// The "docx" exporter for a registry, its pictures prepared by `prepare` (none: as they are).
pub fn make_docx_exporter(prepare: Option<PicturePreparer>) -> Box<dyn Exporter> {
    Box::new(DocxExporter { prepare })
}
