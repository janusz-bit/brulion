//! The built-in exporters in presentation order (`exporter.cpp`'s registry, `exporters_p.h`'s
//! factories): [`builtin_exporters`] is the registry the C++ builds once; a host that has the paper
//! library registers its PDF exporter after "html-single"
//! ([`crate::exporter::ExporterRegistry::register_after`]).

use crate::exportdata::{
    make_ics_exporter, make_json_exporter, make_opml_exporter, make_tasks_csv_exporter,
};
use crate::exportdocx::make_docx_exporter;
use crate::exporter::{ExporterRegistry, HtmlSiteOptions};
use crate::exporthtml::{html_site_entries, make_html_single_exporter, make_html_site_exporter};
use crate::exportlogseq::make_logseq_zip_exporter;
use crate::exportmarkdown::{make_markdown_zip_exporter, make_obsidian_zip_exporter};
use crate::exportpandoc::make_pandoc_exporter;
use crate::files::FileEntry;
use crate::paperpicture::PicturePreparer;

/// The exporters of the io module alone, in presentation order: "markdown-zip", "obsidian-zip",
/// "logseq-zip", "html-site", "html-single", "docx", "pandoc", "json", "ics", "opml", "tasks-csv" —
/// the DOCX one with the pictures as they are (PNG and JPEG; no preparer).
pub fn builtin_exporters() -> ExporterRegistry {
    exporters_with_pictures(None)
}

/// [`builtin_exporters`] with the DOCX exporter's pictures made by `prepare` (the paper library's
/// preparer; the C++ sets it with `setPicturePreparer`).
pub fn exporters_with_pictures(prepare: Option<PicturePreparer>) -> ExporterRegistry {
    ExporterRegistry::new(vec![
        make_markdown_zip_exporter(),
        make_obsidian_zip_exporter(),
        make_logseq_zip_exporter(),
        make_html_site_exporter(),
        make_html_single_exporter(),
        make_docx_exporter(prepare),
        make_pandoc_exporter(),
        make_json_exporter(),
        make_ics_exporter(),
        make_opml_exporter(),
        make_tasks_csv_exporter(),
    ])
}

/// The static website of the "html-site" export as files with site-relative paths
/// (`htmlSiteFiles`; the pages are [`html_site_entries`]'s).
pub fn html_site_files(
    input: &crate::exporter::ExportInput,
    options: &HtmlSiteOptions,
) -> Vec<FileEntry> {
    crate::exporter::html_site_files(input, options, html_site_entries)
}
