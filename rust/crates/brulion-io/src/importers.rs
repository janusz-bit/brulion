//! The registry of the built-in importers, in presentation order (`importer.cpp`'s
//! `importers()`): obsidian, logseq, notion, evernote, keep, onenote, applenotes, mstodo, todoist,
//! joplin, simplenote, roam, trilium, bear, airtable, markdown, html, csv, ics. The C++ keeps them
//! as a process-wide list; here the registry is a value.

use crate::import_csv::{make_airtable_importer, make_csv_importer};
use crate::import_html::make_html_importer;
use crate::import_ics::make_ics_importer;
use crate::import_logseq::make_logseq_importer;
use crate::import_todoist::make_todoist_importer;
use crate::import_tree::{make_bear_importer, make_markdown_importer, make_obsidian_importer};
use crate::importer::Registry;

/// The built-in importers, in presentation order.
pub fn builtin_registry() -> Registry {
    Registry::new(vec![
        make_obsidian_importer(),
        make_logseq_importer(),
        make_todoist_importer(),
        make_bear_importer(),
        make_airtable_importer(),
        make_markdown_importer(),
        make_html_importer(),
        make_csv_importer(),
        make_ics_importer(),
    ])
}
