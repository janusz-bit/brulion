//! Exporters: turn the vault (or a part of it) into files for other apps and formats
//! (`exporter.h`, `exporter.cpp`, `exporters_p.h`).
//!
//! Here: the data an export takes and gives ([`ExportInput`], [`ExportResult`]), the
//! [`Exporter`] interface and its [`ExporterRegistry`] (filled by part C: markdown-zip,
//! obsidian-zip, logseq-zip, html-site, html-single, pdf, docx, pandoc, json, ics, opml,
//! tasks-csv; the paper library's exporters register after "html-single" with
//! [`ExporterRegistry::register_after`]), [`clean_export_input`], [`prepare_export_input`] and
//! [`run_export`].
//!
//! Not yet here (the rest of part A): `web_picture_targets` and `html_site_files`, which render
//! notes with the HTML renderer, and the inline calculations and queries `prepare_export_input`
//! puts in place of their text in the documents (`put_inline_values`, which builds the notebook's
//! index and runs Dataview).

use std::collections::{HashMap, HashSet};

use brulion_calc::CalcLocale;
use brulion_markdown::TagStyles;
use brulion_markdown::macros::replace_macros;
use brulion_util::paths;
use brulion_vault::config::VaultConfig;
use jiff::civil::DateTime;

use crate::files::FileEntry;
use crate::zip::sanitize_archive_path;

/// A copy of a picture from the internet that an export includes instead of the picture's URL (the
/// app takes it from the device's cache: exporters never touch the network).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WebPictureCopy {
    pub data: Vec<u8>,
    /// The picture's format by its bytes ("png", "jpg", "svg"… — `webpicture::sniff_format`).
    pub format: String,
    /// File name of the copy in the export ("kot.jpg"; made unique and file-name-safe).
    pub file_name: String,
}

/// What to export.
#[derive(Debug, Clone)]
pub struct ExportInput {
    /// Vault files with vault-relative paths: Markdown notes and attachments (other files, e.g.
    /// `.brulion/config.json`, are used only where it makes sense — see [`run_export`]).
    pub files: Vec<FileEntry>,
    pub config: VaultConfig,
    /// Vault name, used for file and folder names and titles ("" → "Brulion").
    pub vault_name: String,
    /// Local time of the export: file names, ZIP timestamps, iCalendar DTSTAMP, JSON exportedAt.
    /// Exporters never read the clock.
    pub now: Option<DateTime>,
    /// Pictures from the internet that the HTML and Pandoc exports include as files ("html-site",
    /// "pandoc": `assets/web/<fileName>`; "html-single": data: URIs), by the URL as the link target
    /// gives it. A picture not in here keeps its URL; other exporters keep every URL (the notes'
    /// text is not changed).
    pub web_pictures: HashMap<String, WebPictureCopy>,
    /// Paper of the PDF and DOCX exports: "a4" | "letter"; anything else is A4.
    pub paper_size: String,
    /// What the macros of extensions show (docs/SYNTAX.md §13 "Macros"), by a note's path and the
    /// macro as written (`{{ext:silownia/rekord Przysiad}}`): Markdown text the documents read
    /// ("html-site", "html-single", "pdf", "docx", "pandoc" put it in place of the macro: the app
    /// gives what it computed). A macro not in here — and in the Markdown, Obsidian, Logseq, JSON
    /// and other exports every one — stays as written.
    pub macro_texts: HashMap<String, HashMap<String, String>>,
    /// The language inline calculations' results are written in: the UI's.
    pub calc_locale: CalcLocale,
    /// The footer of the HTML exports' pages ("" = "Exported from Brulion on <now>"). Publishing
    /// gives one without the time, so that a page that did not change stays the same bytes.
    pub footer: String,
    /// Extensions' styles of blocks by tag (docs/EXTENSIONS.md "Styles of blocks by tag"): the HTML
    /// and paper exports tint the blocks as the editor does. Empty: no tints.
    pub tag_styles: TagStyles,
}

impl Default for ExportInput {
    fn default() -> Self {
        ExportInput {
            files: Vec::new(),
            config: VaultConfig::default(),
            vault_name: String::new(),
            now: None,
            web_pictures: HashMap::new(),
            paper_size: String::new(),
            macro_texts: HashMap::new(),
            calc_locale: CalcLocale::Polish,
            footer: String::new(),
            tag_styles: TagStyles::new(),
        }
    }
}

/// A produced file: a suggested file name, its MIME type and content.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExportedFile {
    pub name: String,
    pub mime: String,
    pub data: Vec<u8>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExportResult {
    pub files: Vec<ExportedFile>,
    /// User-visible (translated) messages.
    pub warnings: Vec<String>,
}

/// One supported target format. Implementations are stateless.
pub trait Exporter {
    /// Stable identifier: "markdown-zip", "obsidian-zip", "logseq-zip", "html-site",
    /// "html-single", "pdf", "docx", "pandoc", "json", "ics", "opml", "tasks-csv".
    fn id(&self) -> &str;
    /// Display name ("Obsidian (ZIP)", "iCalendar").
    fn name(&self) -> String;
    /// Extension of the produced file (".zip", ".html", ".pdf", ".docx", ".json", ".ics", ".opml",
    /// ".csv").
    fn file_extension(&self) -> String;
    /// Export. Use [`run_export`], which cleans the input first.
    fn run(&self, input: &ExportInput) -> ExportResult;
}

/// The exporters in presentation order.
#[derive(Default)]
pub struct ExporterRegistry {
    list: Vec<Box<dyn Exporter>>,
}

impl std::fmt::Debug for ExporterRegistry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_list()
            .entries(self.list.iter().map(|e| e.id()))
            .finish()
    }
}

impl ExporterRegistry {
    pub fn new(list: Vec<Box<dyn Exporter>>) -> ExporterRegistry {
        ExporterRegistry { list }
    }

    /// All exporters, in presentation order.
    pub fn exporters(&self) -> &[Box<dyn Exporter>] {
        &self.list
    }

    /// Exporter with the given id.
    pub fn by_id(&self, id: &str) -> Option<&dyn Exporter> {
        self.list.iter().find(|e| e.id() == id).map(|e| e.as_ref())
    }

    /// Adds `exporter` after the one with id `after` (at the end when there is none), unless one of
    /// its id is there (the paper library's exporters).
    pub fn register_after(&mut self, exporter: Box<dyn Exporter>, after: &str) {
        if self.list.iter().any(|e| e.id() == exporter.id()) {
            return; // (once)
        }
        let index = match self.list.iter().position(|e| e.id() == after) {
            Some(at) => at + 1,
            None => self.list.len(),
        };
        self.list.insert(index, exporter);
    }
}

/// Clean `input` (paths normalised, empty / duplicate paths, ignored folders such as .trash/ and
/// sync-conflict copies dropped; `.brulion/config.json` kept).
pub fn clean_export_input(input: &ExportInput) -> ExportInput {
    let mut clean = input.clone();
    clean.files.clear();
    let mut seen: HashSet<String> = HashSet::new();
    for f in &input.files {
        let path = paths::normalize(&sanitize_archive_path(&f.path));
        if path.is_empty() || seen.contains(&path) {
            continue;
        }
        let config = path == ".brulion/config.json";
        if !config && (paths::is_ignored(&path) || paths::is_conflict_copy(&path)) {
            continue;
        }
        seen.insert(path.clone());
        clean.files.push(FileEntry::new(path, f.data.clone()));
    }
    clean
}

/// [`clean_export_input`] and, for the documents (`exporter_id` "html-site", "html-single", "pdf",
/// "docx", "pandoc"), the macros of extensions replaced by what they show
/// ([`ExportInput::macro_texts`]).
pub fn prepare_export_input(exporter_id: &str, input: &ExportInput) -> ExportInput {
    let mut clean = clean_export_input(input);
    // The documents show what a macro of an extension showed in the app; the Markdown exports and
    // the data ones keep the macro as written (docs/SYNTAX.md §13 "Macros").
    const DOCUMENTS: [&str; 5] = ["html-site", "html-single", "pdf", "docx", "pandoc"];
    if !input.macro_texts.is_empty() && DOCUMENTS.contains(&exporter_id) {
        for f in &mut clean.files {
            let Some(texts) = input.macro_texts.get(&f.path).filter(|t| !t.is_empty()) else {
                continue;
            };
            if !paths::is_markdown(&f.path) {
                continue;
            }
            let content = brulion_qt::from_utf8(&f.data);
            let replaced = replace_macros(&content, |m| texts.get(&content[m.from..m.to]).cloned());
            f.data = replaced.into_bytes();
        }
    }
    clean
}

/// Clean `input` and run `exporter`.
pub fn run_export(exporter: &dyn Exporter, input: &ExportInput) -> ExportResult {
    exporter.run(&prepare_export_input(exporter.id(), input))
}
