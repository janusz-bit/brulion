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
//! Also here: [`web_picture_targets`] (the pictures from the internet the HTML and Pandoc exports
//! show), the inline calculations and queries `prepare_export_input` puts in the documents, and
//! [`html_site_files`] (the files of the "html-site" export; the site's pages are part C's: it
//! takes the function that writes them).

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use brulion_calc::{CalcLocale, evaluate_inline, page_scope};
use brulion_dataview::context::Options as DataviewOptions;
use brulion_dataview::inline::{InlineKind, evaluate_inline as evaluate_dataview_inline};
use brulion_index::{Links, VaultIndex, reads_text};
use brulion_markdown::macros::replace_macros;
use brulion_markdown::{
    TagStyles, escaped_markdown_text, find_inline_expressions, replace_inline_expressions,
};
use brulion_util::paths;
use brulion_vault::config::VaultConfig;
use jiff::civil::DateTime;

use crate::exportutil::ExportVault;
use crate::files::FileEntry;
use crate::htmlrender::{HtmlLinks, HtmlRenderer};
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
/// ([`ExportInput::macro_texts`]) and each inline calculation and inline query by its value.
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
    if DOCUMENTS.contains(&exporter_id) {
        put_inline_values(&mut clean);
    }
    clean
}

/// The files of a document export with each inline calculation and inline query in a note replaced
/// by its value (docs/SYNTAX.md §9 "Inline calculations", §10 "Inline queries"): the calculator
/// first (the variables above it on its page), then Dataview over the exported notes; one with no
/// value or an error stays as written.
fn put_inline_values(input: &mut ExportInput) {
    let with_expressions: Vec<usize> = input
        .files
        .iter()
        .enumerate()
        .filter(|(_, f)| {
            paths::is_markdown(&f.path) && f.data.contains(&b'`') && f.data.contains(&b'=')
        })
        .map(|(i, _)| i)
        .collect();
    if with_expressions.is_empty() {
        return;
    }
    // (Built once, only for notes that have some: the notes and the other files, as the export
    // reads them.)
    let mut index: Option<VaultIndex> = None;
    let locale = input.calc_locale;
    for i in with_expressions {
        let path = input.files[i].path.clone();
        let content = brulion_qt::from_utf8(&input.files[i].data);
        if find_inline_expressions(&content).is_empty() {
            continue;
        }
        let replaced = replace_inline_expressions(&content, |e| {
            let r = evaluate_inline(
                &e.expression,
                &page_scope(&content, Some(e.line), locale),
                locale,
            );
            if r.has_value() {
                return Some(escaped_markdown_text(&r.value));
            }
            // (exporters never read the clock: no `date(today)`)
            let now = input.now?;
            let index = index.get_or_insert_with(|| {
                let mut built = VaultIndex::new(brulion_notebook::dialect_config(&input.config));
                built.begin_batch(Links::Now);
                for f in &input.files {
                    if paths::is_ignored(&f.path) || paths::is_conflict_copy(&f.path) {
                        continue;
                    }
                    let text = if paths::is_markdown(&f.path) || reads_text(&f.path) {
                        brulion_qt::from_utf8(&f.data)
                    } else {
                        String::new()
                    };
                    built.update(&f.path, &text);
                }
                built.end_batch(Links::Now);
                built
            });
            let options = DataviewOptions {
                current_path: path.clone(),
                now,
                week_start: brulion_dates::weekday_of(i32::from(input.config.week_starts_on))
                    .unwrap_or(brulion_dates::Weekday::Monday),
                time_zone: jiff::tz::TimeZone::system(),
                ..DataviewOptions::default()
            };
            let value = evaluate_dataview_inline(&e.expression, index, &options)?;
            (value.kind == InlineKind::Value).then_some(value.markdown)
        });
        input.files[i].data = replaced.into_bytes();
    }
}

/// The pictures from the internet the HTML and Pandoc exports of `input` show (`![](https://…)`,
/// `![[https://…]]` outside code, as the exporters see them), by their URL as written, in the order
/// of first use — what [`ExportInput::web_pictures`] may hold copies of. `input` is cleaned like
/// [`run_export`] does.
pub fn web_picture_targets(input: &ExportInput) -> Vec<String> {
    let mut clean = clean_export_input(input);
    clean.web_pictures.clear();
    let vault = ExportVault::new(&clean);
    let out: RefCell<Vec<String>> = RefCell::new(Vec::new());
    let seen: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
    {
        // The HTML renderer asks for every picture from the internet it shows (the Pandoc one
        // sees the same links): nothing is rendered for real.
        let links = HtmlLinks {
            web_picture: Some(Box::new(|url: &str| -> Option<String> {
                if seen.borrow_mut().insert(url.to_owned()) {
                    out.borrow_mut().push(url.to_owned());
                }
                None
            })),
            // (no diagram has pictures: none laid out for nothing)
            diagrams_as_source: true,
            ..HtmlLinks::default()
        };
        let renderer = HtmlRenderer::new(links);
        for n in vault.notes() {
            if let Some(parsed) = &n.parsed {
                renderer.render_note(parsed);
            }
        }
    }
    out.into_inner()
}

/// Options of [`html_site_files`] (the "html-site" export uses the defaults).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct HtmlSiteOptions {
    /// A search box in every page's header: `search.js` and the pages' text in `search-index.js`,
    /// loaded when the box is first used — no server needed (file:// pages search too). The
    /// site's own script, the only one a page then has (note content never becomes markup that
    /// runs); off for the ZIP export, on for publishing.
    pub search: bool,
}

/// The static website of the "html-site" export as files with site-relative paths ("index.html",
/// "style.css", "Projekty/Dom.html", "tags/dom.html", "search.js", the attachments at their paths)
/// — what its ZIP holds in the notebook's folder. `input` is cleaned (and the macros of extensions
/// replaced) as [`run_export`] does; `site_entries` writes the pages of a prepared input (the
/// HTML exporter's function, part C's).
pub fn html_site_files(
    input: &ExportInput,
    options: &HtmlSiteOptions,
    site_entries: impl FnOnce(&ExportInput, &HtmlSiteOptions) -> Vec<FileEntry>,
) -> Vec<FileEntry> {
    site_entries(&prepare_export_input("html-site", input), options)
}

/// Clean `input` and run `exporter`.
pub fn run_export(exporter: &dyn Exporter, input: &ExportInput) -> ExportResult {
    exporter.run(&prepare_export_input(exporter.id(), input))
}
