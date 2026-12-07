//! Export and printing controller (`src/app/io/exportcontroller.{h,cpp}`).
//!
//! Orchestrates vault/folder/page selection ([`select_export_files`]), format descriptions,
//! chunked file reading, optional web-picture inclusion (cache + remote fetch with private-host
//! guard and total-size cap), optional password protection for single-HTML exports, saving
//! (local/document/Downloads/browser), and printing via [`ExportPlatformHost`].

use std::collections::{HashMap, HashSet};
use std::path::Path;

use brulion_dates::UiLocale;
use brulion_io::exporter::{
    ExportInput, ExportResult, ExportedFile, WebPictureCopy, run_export, web_picture_targets,
};
use brulion_io::exportpaper::exporters_with_paper;
use brulion_io::files::FileEntry;
use brulion_io::paperdoc::{PaperDocument, SharedRenderer, paper_layout};
use brulion_io::papersize::{paper_size_for_locale, paper_size_from_id, paper_size_id};
use brulion_publish::protect::{PROTECT_ITERATIONS, SiteProtection, lock_texts, protect_site};
use brulion_qurl::Url;
use brulion_tr::tr;
use brulion_util::paths;
use brulion_vault::types::FileStat;
use brulion_webpicture::{attachment_name, web_url};
use jiff::civil::DateTime;

use crate::fileexchange::{display_name_of, is_document_url};
use crate::host::{
    ExportPlatformHost, PlatformKind, PrintOutcome, WebPictureHost, WorkspaceHost, data_size_text,
    local_file_url, plural_arg1,
};

const CONFIG_PATH: &str = ".brulion/config.json";
const DEFAULT_READ_CHUNK: usize = 32;
const DEFAULT_WEB_LIMIT: i64 = 100 * 1024 * 1024;

/// Files selected for an export (`ExportSelection`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExportSelection {
    pub paths: Vec<String>,
    pub pages: usize,
    pub attachments: usize,
    pub bytes: i64,
}

fn is_in_folder(path: &str, folder: &str) -> bool {
    folder.is_empty()
        || path
            .strip_prefix(folder)
            .is_some_and(|rest| rest.starts_with('/'))
}

/// Select vault files for `scope` (`"vault"` | `"folder"` | `"page"`), pulling in non-Markdown
/// attachments linked by the chosen pages via `linked_files`.
pub fn select_export_files<F>(
    files: &[FileStat],
    scope: &str,
    folder: &str,
    page: &str,
    linked_files: Option<F>,
) -> ExportSelection
where
    F: Fn(&str) -> Vec<String>,
{
    let mut by_path: HashMap<&str, &FileStat> = HashMap::new();
    for f in files {
        if !f.is_dir {
            by_path.insert(f.path.as_str(), f);
        }
    }

    let mut chosen: HashSet<String> = HashSet::new();
    let clean_folder = paths::normalize(folder);
    let clean_page = paths::normalize(page);
    let mut pages_to_follow: Vec<String> = Vec::new();

    if scope == "page" {
        if by_path.contains_key(clean_page.as_str()) {
            chosen.insert(clean_page.clone());
            pages_to_follow.push(clean_page);
        }
    } else {
        let all = scope != "folder";
        for f in files {
            if f.is_dir || (!all && !is_in_folder(&f.path, &clean_folder)) {
                continue;
            }
            chosen.insert(f.path.clone());
            if !all && paths::is_markdown(&f.path) {
                pages_to_follow.push(f.path.clone());
            }
        }
        if !all && clean_folder.is_empty() {
            pages_to_follow.clear();
        }
    }

    if let Some(linked) = linked_files {
        for p in &pages_to_follow {
            for target in linked(p) {
                if !paths::is_markdown(&target) && by_path.contains_key(target.as_str()) {
                    chosen.insert(target);
                }
            }
        }
    }

    let mut out = ExportSelection {
        paths: chosen.into_iter().collect(),
        pages: 0,
        attachments: 0,
        bytes: 0,
    };
    out.paths.sort();
    for p in &out.paths {
        if paths::is_markdown(p) {
            out.pages += 1;
        } else {
            out.attachments += 1;
        }
        if let Some(stat) = by_path.get(p.as_str()) {
            out.bytes += stat.size;
        }
    }
    out
}

/// One row of [`ExportController::formats`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportFormatInfo {
    pub id: String,
    pub name: String,
    pub ext: String,
    pub description: String,
    pub icon: String,
}

/// Summary of what the current scope/format will export (`ExportController::summary`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExportSummary {
    pub files: usize,
    pub pages: usize,
    pub attachments: usize,
    pub bytes: i64,
    pub size_text: String,
    pub valid: bool,
    pub error: String,
}

/// Lifecycle state of [`ExportController`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ExportState {
    #[default]
    Idle,
    Preparing,
    Ready,
    Saved,
    Printed,
    Error,
}

impl ExportState {
    pub fn as_str(self) -> &'static str {
        match self {
            ExportState::Idle => "idle",
            ExportState::Preparing => "preparing",
            ExportState::Ready => "ready",
            ExportState::Saved => "saved",
            ExportState::Printed => "printed",
            ExportState::Error => "error",
        }
    }
}

/// Internal phase while [`ExportState::Preparing`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum PreparePhase {
    #[default]
    None,
    Reading,
    WebScan,
    WebCache,
    WebFetch,
    Exporting,
}

/// Events emitted by [`ExportController`].
#[derive(Debug, Clone, PartialEq)]
pub enum ExportEvent {
    OptionsChanged,
    FormatsChanged,
    SummaryChanged,
    FoldersChanged,
    StateChanged,
    ProgressChanged { value: f64, text: String },
    Saved(String),
    Printed(String),
}

fn protect_files(result: &mut ExportResult, protection: &SiteProtection) {
    let texts = lock_texts();
    let mut protected = Vec::new();
    for f in std::mem::take(&mut result.files) {
        let entry = FileEntry::new("index.html", f.data);
        let site = protect_site(std::slice::from_ref(&entry), protection, &texts);
        if site.error_code.is_empty() && site.files.len() == 1 {
            protected.push(ExportedFile {
                name: f.name,
                mime: f.mime,
                data: site.files[0].data.clone(),
            });
        }
    }
    result.files = protected;
}

fn total_exported_bytes(files: &[ExportedFile]) -> i64 {
    files.iter().map(|f| f.data.len() as i64).sum()
}

fn describe_format(id: &str) -> (String, &'static str) {
    match id {
        "markdown-zip" => (
            tr!(
                "brulion::ioviews::ExportController",
                "All notes as plain Markdown files with their attachments – a backup any app can read."
            ),
            "files",
        ),
        "obsidian-zip" => (
            tr!(
                "brulion::ioviews::ExportController",
                "A vault to open in Obsidian: wiki links, attachments and daily notes in its layout."
            ),
            "notebook-pen",
        ),
        "logseq-zip" => (
            tr!(
                "brulion::ioviews::ExportController",
                "A graph for Logseq: pages, journals and assets in Logseq's outline format."
            ),
            "list-indent-increase",
        ),
        "html-site" => (
            tr!(
                "brulion::ioviews::ExportController",
                "A small website: one page per note with working links, for a browser or a web server."
            ),
            "monitor",
        ),
        "html-single" => (
            tr!(
                "brulion::ioviews::ExportController",
                "Everything in one HTML file – easy to print, send or archive."
            ),
            "file-text",
        ),
        "pdf" => (
            tr!(
                "brulion::ioviews::ExportController",
                "Pages ready to print or send, the same on every device – no other program needed."
            ),
            "printer",
        ),
        "docx" => (
            tr!(
                "brulion::ioviews::ExportController",
                "A document to edit in Word, LibreOffice Writer or Google Docs."
            ),
            "type",
        ),
        "pandoc" => (
            tr!(
                "brulion::ioviews::ExportController",
                "One Markdown document for Pandoc, to turn into Word, LibreOffice, PDF or EPUB."
            ),
            "book-open",
        ),
        "json" => (
            tr!(
                "brulion::ioviews::ExportController",
                "Notes with their tasks, tags and links in one JSON file, for scripts and other tools."
            ),
            "code",
        ),
        "ics" => (
            tr!(
                "brulion::ioviews::ExportController",
                "Dated tasks and reminders as a calendar file for Google Calendar, Outlook or a phone."
            ),
            "calendar-days",
        ),
        "opml" => (
            tr!(
                "brulion::ioviews::ExportController",
                "The outline of the pages for outliner and mind-mapping apps."
            ),
            "list",
        ),
        "tasks-csv" => (
            tr!(
                "brulion::ioviews::ExportController",
                "All tasks as a table for a spreadsheet (LibreOffice Calc, Excel)."
            ),
            "table",
        ),
        _ => (String::new(), "file-output"),
    }
}

/// Export and printing state machine (`ExportController`).
pub struct ExportController {
    format: String,
    scope: String,
    folder: String,
    page: String,
    web_pictures: String,
    protect: bool,
    password: String,
    protect_iterations: u32,
    paper_size: String,
    print_to_file: String,
    clock_override: Option<DateTime>,
    state: ExportState,
    phase: PreparePhase,
    printing: bool,
    error_text: String,
    progress: f64,
    progress_text: String,
    summary: ExportSummary,
    read_chunk: usize,
    read_queue: Vec<String>,
    read_index: usize,
    read_files: Vec<FileEntry>,
    read_warnings: Vec<String>,
    web_limit: i64,
    web_queue: Vec<String>,
    web_index: usize,
    web_missing: Vec<String>,
    web_pending: HashSet<String>,
    web_total: usize,
    web_private_hosts: Vec<String>,
    web_bytes: i64,
    web_over_limit: usize,
    web_copies: HashMap<String, WebPictureCopy>,
    result: Vec<ExportedFile>,
    warnings: Vec<String>,
    saved_to: String,
    locale: UiLocale,
    events: Vec<ExportEvent>,
}

impl std::fmt::Debug for ExportController {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ExportController")
            .field("format", &self.format)
            .field("scope", &self.scope)
            .field("state", &self.state)
            .field("phase", &self.phase)
            .field("printing", &self.printing)
            .finish_non_exhaustive()
    }
}

impl Default for ExportController {
    fn default() -> Self {
        Self::new("en_GB")
    }
}

impl ExportController {
    pub fn new(locale_name: &str) -> Self {
        Self {
            format: "markdown-zip".to_owned(),
            scope: "vault".to_owned(),
            folder: String::new(),
            page: String::new(),
            web_pictures: "link".to_owned(),
            protect: false,
            password: String::new(),
            protect_iterations: PROTECT_ITERATIONS,
            paper_size: paper_size_id(paper_size_for_locale(locale_name)).to_owned(),
            print_to_file: String::new(),
            clock_override: None,
            state: ExportState::Idle,
            phase: PreparePhase::None,
            printing: false,
            error_text: String::new(),
            progress: 0.0,
            progress_text: String::new(),
            summary: ExportSummary::default(),
            read_chunk: DEFAULT_READ_CHUNK,
            read_queue: Vec::new(),
            read_index: 0,
            read_files: Vec::new(),
            read_warnings: Vec::new(),
            web_limit: DEFAULT_WEB_LIMIT,
            web_queue: Vec::new(),
            web_index: 0,
            web_missing: Vec::new(),
            web_pending: HashSet::new(),
            web_total: 0,
            web_private_hosts: Vec::new(),
            web_bytes: 0,
            web_over_limit: 0,
            web_copies: HashMap::new(),
            result: Vec::new(),
            warnings: Vec::new(),
            saved_to: String::new(),
            locale: UiLocale::English,
            events: Vec::new(),
        }
    }

    // ---- options & metadata --------------------------------------------------------------------

    pub fn formats(&self, renderer: Option<SharedRenderer>) -> Vec<ExportFormatInfo> {
        let registry = exporters_with_paper(renderer);
        registry
            .exporters()
            .iter()
            .map(|e| {
                let (description, icon) = describe_format(e.id());
                ExportFormatInfo {
                    id: e.id().to_owned(),
                    name: e.name(),
                    ext: e.file_extension(),
                    description,
                    icon: icon.to_owned(),
                }
            })
            .collect()
    }

    pub fn chosen_format(&self, renderer: Option<SharedRenderer>) -> Option<ExportFormatInfo> {
        self.formats(renderer)
            .into_iter()
            .find(|f| f.id == self.format)
    }

    pub fn format(&self) -> &str {
        &self.format
    }

    pub fn set_format(&mut self, format: &str, renderer: Option<SharedRenderer>) {
        let registry = exporters_with_paper(renderer);
        if registry.by_id(format).is_some() || format == "markdown-file" {
            self.set_option_format(format);
        }
    }

    fn set_option_format(&mut self, value: &str) {
        if self.format == value {
            return;
        }
        self.format = value.to_owned();
        self.discard();
        self.events.push(ExportEvent::OptionsChanged);
    }

    pub fn scope(&self) -> &str {
        &self.scope
    }

    pub fn set_scope(&mut self, scope: &str) {
        let normalized = if scope == "folder" || scope == "page" {
            scope
        } else {
            "vault"
        };
        if self.scope == normalized {
            return;
        }
        self.scope = normalized.to_owned();
        self.discard();
        self.events.push(ExportEvent::OptionsChanged);
    }

    pub fn folder(&self) -> &str {
        &self.folder
    }

    pub fn set_folder(&mut self, folder: &str) {
        let clean = paths::normalize(folder);
        if self.folder == clean {
            return;
        }
        self.folder = clean;
        self.discard();
        self.events.push(ExportEvent::OptionsChanged);
    }

    pub fn page(&self) -> &str {
        &self.page
    }

    pub fn set_page(&mut self, page: &str) {
        let clean = paths::normalize(page);
        if self.page == clean {
            return;
        }
        self.page = clean;
        self.discard();
        self.events.push(ExportEvent::OptionsChanged);
    }

    pub fn page_title(&self) -> String {
        if self.page.is_empty() {
            String::new()
        } else {
            paths::page_title(&self.page).to_owned()
        }
    }

    pub fn web_pictures(&self) -> &str {
        &self.web_pictures
    }

    pub fn set_web_pictures(&mut self, mode: &str) {
        let normalized = if mode == "include" { "include" } else { "link" };
        if self.web_pictures == normalized {
            return;
        }
        self.web_pictures = normalized.to_owned();
        self.discard();
        self.events.push(ExportEvent::OptionsChanged);
    }

    pub fn web_pictures_apply(&self) -> bool {
        matches!(
            self.format.as_str(),
            "html-site" | "html-single" | "pandoc" | "pdf" | "docx"
        )
    }

    pub fn protect(&self) -> bool {
        self.protect
    }

    pub fn set_protect(&mut self, protect: bool) {
        if self.protect == protect {
            return;
        }
        self.protect = protect;
        self.discard();
        self.events.push(ExportEvent::OptionsChanged);
    }

    pub fn protect_apply(&self) -> bool {
        self.format == "html-single"
    }

    pub fn password(&self) -> &str {
        &self.password
    }

    pub fn has_password(&self) -> bool {
        !self.password.is_empty()
    }

    pub fn set_password(&mut self, password: &str) {
        if self.password == password {
            return;
        }
        self.password = password.to_owned();
        self.discard();
        self.events.push(ExportEvent::OptionsChanged);
    }

    pub fn set_protect_iterations(&mut self, iterations: u32) {
        self.protect_iterations = iterations.max(1);
    }

    pub fn paper_size(&self) -> &str {
        &self.paper_size
    }

    pub fn set_paper_size(&mut self, paper: &str) {
        let id = paper_size_id(paper_size_from_id(paper));
        if self.paper_size == id {
            return;
        }
        self.paper_size = id.to_owned();
        self.discard();
        self.events.push(ExportEvent::OptionsChanged);
    }

    pub fn paper_size_apply(&self) -> bool {
        matches!(self.format.as_str(), "pdf" | "docx")
    }

    pub fn set_print_to_file(&mut self, pdf_path: &str) {
        self.print_to_file = pdf_path.to_owned();
    }

    pub fn set_clock_override(&mut self, now: Option<DateTime>) {
        self.clock_override = now;
    }

    pub fn set_read_chunk(&mut self, chunk: usize) {
        self.read_chunk = chunk.max(1);
    }

    pub fn set_web_picture_limit(&mut self, bytes: i64) {
        self.web_limit = bytes.max(0);
    }

    // ---- state getters -------------------------------------------------------------------------

    pub fn state(&self) -> ExportState {
        self.state
    }

    pub fn busy(&self) -> bool {
        self.state == ExportState::Preparing
    }

    pub fn printing(&self) -> bool {
        self.printing
    }

    pub fn progress(&self) -> f64 {
        self.progress
    }

    pub fn progress_text(&self) -> &str {
        &self.progress_text
    }

    pub fn error_text(&self) -> &str {
        &self.error_text
    }

    pub fn summary(&self) -> &ExportSummary {
        &self.summary
    }

    pub fn warnings(&self) -> &[String] {
        &self.warnings
    }

    pub fn files(&self) -> &[ExportedFile] {
        &self.result
    }

    pub fn file_name(&self) -> &str {
        self.result.first().map_or("", |f| f.name.as_str())
    }

    pub fn file_size_text(&self) -> String {
        if self.result.is_empty() {
            String::new()
        } else {
            data_size_text(total_exported_bytes(&self.result), self.locale)
        }
    }

    pub fn saved_to(&self) -> &str {
        &self.saved_to
    }

    pub fn suggested_save_file(&self, platform: &dyn ExportPlatformHost) -> String {
        let name = self.file_name();
        if name.is_empty() {
            return String::new();
        }
        let dir = platform.default_save_folder();
        if dir.is_empty() {
            local_file_url(name)
        } else {
            local_file_url(&format!("{}/{name}", dir.trim_end_matches('/')))
        }
    }

    pub fn folders(&self, workspace: Option<&dyn WorkspaceHost>) -> Vec<String> {
        workspace
            .filter(|ws| ws.is_open())
            .map(WorkspaceHost::folders)
            .unwrap_or_default()
    }

    pub fn take_events(&mut self) -> Vec<ExportEvent> {
        std::mem::take(&mut self.events)
    }

    // ---- summary & selection -------------------------------------------------------------------

    pub fn current_selection(&self, workspace: Option<&dyn WorkspaceHost>) -> ExportSelection {
        let Some(ws) = workspace.filter(|w| w.is_open()) else {
            return ExportSelection::default();
        };
        let index = ws.index();
        let linked = |page: &str| -> Vec<String> {
            index
                .map(|idx| {
                    idx.outgoing_links(page)
                        .into_iter()
                        .filter_map(|l| l.target.map(|t| t.to_string()))
                        .collect()
                })
                .unwrap_or_default()
        };
        select_export_files(
            &ws.file_stats(),
            &self.scope,
            &self.folder,
            &self.page,
            Some(linked),
        )
    }

    pub fn update_summary(&mut self, workspace: Option<&dyn WorkspaceHost>) {
        if let Some(ws) = workspace {
            self.locale = ws.ui_locale();
        }
        let open_ws = workspace.filter(|w| w.is_open());
        let error = if let Some(ws) = open_ws {
            if self.scope == "folder" && (self.folder.is_empty() || !ws.exists(&self.folder)) {
                if self.folder.is_empty() {
                    tr!("brulion::ioviews::ExportController", "Choose a folder.")
                } else {
                    tr!(
                        "brulion::ioviews::ExportController",
                        "The folder “%1” does not exist.",
                        self.folder
                    )
                }
            } else if self.scope == "page" && (self.page.is_empty() || !ws.exists(&self.page)) {
                if self.page.is_empty() {
                    tr!("brulion::ioviews::ExportController", "Choose a page.")
                } else {
                    tr!(
                        "brulion::ioviews::ExportController",
                        "The page “%1” does not exist.",
                        self.page_title()
                    )
                }
            } else if self.format == "markdown-file" && self.scope != "page" {
                tr!(
                    "brulion::ioviews::ExportController",
                    "A Markdown file holds one page: choose a page or another format."
                )
            } else {
                String::new()
            }
        } else {
            tr!(
                "brulion::ioviews::ExportController",
                "Open a notebook first."
            )
        };

        let sel = if error.is_empty() {
            self.current_selection(open_ws)
        } else {
            ExportSelection::default()
        };
        let error = if error.is_empty() && sel.paths.is_empty() {
            tr!(
                "brulion::ioviews::ExportController",
                "There is nothing to export yet."
            )
        } else {
            error
        };
        let next = ExportSummary {
            files: sel.paths.len(),
            pages: sel.pages,
            attachments: sel.attachments,
            bytes: sel.bytes,
            size_text: data_size_text(sel.bytes, self.locale),
            valid: error.is_empty(),
            error,
        };
        if next != self.summary {
            self.summary = next;
            self.events.push(ExportEvent::SummaryChanged);
        }
    }

    pub fn export_name(&self, workspace: Option<&dyn WorkspaceHost>) -> String {
        if self.scope == "page" {
            return self.page_title();
        }
        if self.scope == "folder" && !self.folder.is_empty() {
            return self.folder.rsplit('/').next().unwrap_or("").to_owned();
        }
        workspace
            .filter(|w| w.is_open())
            .map(WorkspaceHost::vault_name)
            .unwrap_or_default()
    }

    /// Notify the controller that the open workspace changed (resets in-flight export).
    pub fn on_workspace_changed(&mut self, workspace: Option<&dyn WorkspaceHost>) {
        self.cancel();
        self.discard();
        self.events.push(ExportEvent::FoldersChanged);
        self.update_summary(workspace);
    }

    /// Notify the controller that UI language changed.
    pub fn on_language_changed(&mut self, workspace: Option<&dyn WorkspaceHost>) {
        self.events.push(ExportEvent::FormatsChanged);
        self.update_summary(workspace);
    }

    // ---- producing -----------------------------------------------------------------------------

    pub fn prepare(&mut self, workspace: Option<&dyn WorkspaceHost>) {
        if self.busy() {
            return;
        }
        self.printing = false;
        if self.protect && self.protect_apply() && self.password.is_empty() {
            self.set_state(
                ExportState::Error,
                tr!(
                    "brulion::ioviews::ExportController",
                    "Type the password that opens the file."
                ),
            );
            return;
        }
        self.start_reading(workspace);
    }

    pub fn print(
        &mut self,
        workspace: Option<&dyn WorkspaceHost>,
        platform: &dyn ExportPlatformHost,
    ) {
        if self.busy() {
            return;
        }
        if !platform.print_available() {
            self.set_state(
                ExportState::Error,
                tr!(
                    "brulion::ioviews::ExportController",
                    "Printing is not available here."
                ),
            );
            return;
        }
        self.printing = true;
        self.start_reading(workspace);
    }

    fn start_reading(&mut self, workspace: Option<&dyn WorkspaceHost>) {
        self.update_summary(workspace);
        if !self.summary.valid {
            let err = self.summary.error.clone();
            self.set_state(ExportState::Error, err);
            return;
        }
        let Some(ws) = workspace.filter(|w| w.is_open()) else {
            return;
        };
        self.result.clear();
        self.warnings.clear();
        self.saved_to.clear();
        self.read_queue = self.current_selection(Some(ws)).paths;
        if self.scope == "vault" && ws.exists(CONFIG_PATH) {
            self.read_queue.push(CONFIG_PATH.to_owned());
        }
        self.read_index = 0;
        self.read_files.clear();
        self.read_warnings.clear();
        self.web_copies.clear();
        self.phase = PreparePhase::Reading;
        self.set_state(ExportState::Preparing, String::new());
        self.set_progress(
            0.0,
            tr!("brulion::ioviews::ExportController", "Reading the notes…"),
        );
    }

    /// Advance one chunk of preparation (reading, web-picture cache scan, or running the exporter).
    /// Returns `true` while another step should be scheduled; returns `false` when finished or
    /// waiting for remote web pictures ([`Self::on_web_picture_changed`]).
    pub fn step(
        &mut self,
        workspace: Option<&dyn WorkspaceHost>,
        web_pictures: &mut dyn WebPictureHost,
        platform: &mut dyn ExportPlatformHost,
    ) -> bool {
        if self.state != ExportState::Preparing {
            return false;
        }
        let Some(ws) = workspace.filter(|w| w.is_open()) else {
            self.set_state(
                ExportState::Error,
                tr!(
                    "brulion::ioviews::ExportController",
                    "This format is not available."
                ),
            );
            return false;
        };
        match self.phase {
            PreparePhase::Reading => self.read_step(ws),
            PreparePhase::WebScan => self.web_scan_step(ws),
            PreparePhase::WebCache => self.web_cache_step(web_pictures),
            PreparePhase::WebFetch => false,
            PreparePhase::Exporting => {
                self.run_exporter(ws, platform);
                false
            }
            PreparePhase::None => false,
        }
    }

    /// Run preparation synchronously until ready, failed, or waiting on remote web pictures.
    pub fn run_to_completion(
        &mut self,
        workspace: Option<&dyn WorkspaceHost>,
        web_pictures: &mut dyn WebPictureHost,
        platform: &mut dyn ExportPlatformHost,
    ) {
        while self.step(workspace, web_pictures, platform) {}
    }

    fn read_step(&mut self, ws: &dyn WorkspaceHost) -> bool {
        let mut read = 0usize;
        while self.read_index < self.read_queue.len() && read < self.read_chunk {
            let path = self.read_queue[self.read_index].clone();
            self.read_index += 1;
            read += 1;
            match ws.read_binary(&path) {
                Some(data) => self.read_files.push(FileEntry::new(path, data)),
                None => self.read_warnings.push(tr!(
                    "brulion::ioviews::ExportController",
                    "“%1” could not be read and is missing from the export.",
                    path
                )),
            }
        }
        let total = self.read_queue.len();
        let ratio = if total > 0 {
            0.7 * (self.read_index as f64) / (total as f64)
        } else {
            0.7
        };
        self.set_progress(
            ratio,
            tr!(
                "brulion::ioviews::ExportController",
                "Reading %1 of %2 files…",
                self.read_index,
                total
            ),
        );
        if self.read_index < total {
            return true;
        }
        self.web_copies.clear();
        if self.web_pictures != "include" || !self.web_pictures_apply() {
            self.phase = PreparePhase::Exporting;
        } else {
            self.phase = PreparePhase::WebScan;
            self.set_progress(
                -1.0,
                tr!(
                    "brulion::ioviews::ExportController",
                    "Looking for pictures from the internet…"
                ),
            );
        }
        true
    }

    fn web_scan_step(&mut self, ws: &dyn WorkspaceHost) -> bool {
        let input = ExportInput {
            files: self.read_files.clone(),
            config: ws.config(),
            ..ExportInput::default()
        };
        let urls = web_picture_targets(&input);
        self.web_queue = urls;
        self.web_index = 0;
        self.web_missing.clear();
        self.web_private_hosts.clear();
        self.web_bytes = 0;
        self.web_over_limit = 0;
        self.phase = PreparePhase::WebCache;
        true
    }

    fn web_cache_step(&mut self, web_pictures: &mut dyn WebPictureHost) -> bool {
        let mut read = 0usize;
        while self.web_index < self.web_queue.len() && read < self.read_chunk {
            let url = self.web_queue[self.web_index].clone();
            self.web_index += 1;
            read += 1;
            if let Some((data, format)) = web_pictures.cached_picture(&url)
                && !data.is_empty()
                && !format.is_empty()
            {
                self.add_web_picture(&url, data, &format);
                continue;
            }
            let host = web_url(&url).map(|u| u.host()).unwrap_or_default();
            if web_pictures.is_private_host(&host) {
                if !self.web_private_hosts.contains(&host) {
                    self.web_private_hosts.push(host);
                }
                continue;
            }
            if self.web_bytes >= self.web_limit {
                self.web_over_limit += 1;
                continue;
            }
            self.web_missing.push(url);
        }
        if self.web_index < self.web_queue.len() {
            return true;
        }
        self.web_queue.clear();
        if !self.web_private_hosts.is_empty() {
            let hosts = self.web_private_hosts.join(", ");
            self.read_warnings.push(tr!(
                "brulion::ioviews::ExportController",
                "Pictures from this device or its network (%1) were not fetched – the export keeps their addresses. Show them in the note first to include them.",
                hosts
            ));
        }
        if self.web_missing.is_empty() {
            self.finish_web_pictures();
            return true;
        }
        let missing = std::mem::take(&mut self.web_missing);
        self.web_pending = missing.iter().cloned().collect();
        self.web_total = self.web_pending.len();
        self.phase = PreparePhase::WebFetch;
        self.emit_web_picture_progress();
        for url in &missing {
            web_pictures.load_web_picture(url, true);
        }
        false
    }

    /// Feed a web-picture fetch result back into an active `Preparing` export.
    pub fn on_web_picture_changed(
        &mut self,
        url: &str,
        state: &str,
        data: Option<(Vec<u8>, String)>,
        error: &str,
    ) {
        if self.state != ExportState::Preparing
            || self.phase != PreparePhase::WebFetch
            || !self.web_pending.contains(url)
        {
            return;
        }
        if state == "loading" {
            return;
        }
        if state == "ready"
            && let Some((bytes, format)) = data
            && !bytes.is_empty()
            && !format.is_empty()
        {
            self.add_web_picture(url, bytes, &format);
        } else {
            let host = web_url(url).map(|u| u.host()).unwrap_or_default();
            let warning = if error.is_empty() {
                tr!(
                    "brulion::ioviews::ExportController",
                    "The picture from %1 was not included – the export keeps its address.",
                    host
                )
            } else {
                tr!(
                    "brulion::ioviews::ExportController",
                    "The picture from %1 was not included (%2) – the export keeps its address.",
                    host,
                    error
                )
            };
            self.read_warnings.push(warning);
        }
        self.web_pending.remove(url);
        if !self.web_pending.is_empty() {
            self.emit_web_picture_progress();
            return;
        }
        self.finish_web_pictures();
    }

    fn add_web_picture(&mut self, url: &str, data: Vec<u8>, format: &str) {
        let len = data.len() as i64;
        if self.web_bytes + len > self.web_limit {
            self.web_over_limit += 1;
            return;
        }
        self.web_bytes += len;
        let parsed = web_url(url).unwrap_or_else(|| Url::new(url));
        let file_name = attachment_name(&parsed, format);
        self.web_copies.insert(
            url.to_owned(),
            WebPictureCopy {
                data,
                format: format.to_owned(),
                file_name,
            },
        );
    }

    fn finish_web_pictures(&mut self) {
        if self.web_over_limit > 0 {
            let limit_text = data_size_text(self.web_limit, self.locale);
            self.read_warnings.push(plural_arg1(
                "brulion::ioviews::ExportController",
                "%n picture(s) from the internet were not included – the copies are limited to %1 in all; the export keeps their addresses.",
                self.web_over_limit as i64,
                &limit_text,
            ));
        }
        self.web_over_limit = 0;
        self.phase = PreparePhase::Exporting;
    }

    fn emit_web_picture_progress(&mut self) {
        let done = self.web_total.saturating_sub(self.web_pending.len());
        let ratio = if self.web_total > 0 {
            0.7 + 0.2 * (done as f64) / (self.web_total as f64)
        } else {
            0.9
        };
        self.set_progress(
            ratio,
            tr!(
                "brulion::ioviews::ExportController",
                "Fetching pictures from the internet (%1 of %2)…",
                done + 1,
                self.web_total
            ),
        );
    }

    fn build_export_input(&mut self, ws: &dyn WorkspaceHost) -> ExportInput {
        let files = std::mem::take(&mut self.read_files);
        let paths_list: Vec<String> = files.iter().map(|f| f.path.clone()).collect();
        let macro_texts = ws.macro_texts(&paths_list);
        let input = ExportInput {
            files,
            config: ws.config(),
            vault_name: self.export_name(Some(ws)),
            now: Some(self.clock_override.unwrap_or_else(|| ws.now_local())),
            web_pictures: std::mem::take(&mut self.web_copies),
            paper_size: self.paper_size.clone(),
            macro_texts,
            calc_locale: ws.ui_locale(),
            footer: String::new(),
            tag_styles: ws.tag_styles(),
        };
        self.read_queue.clear();
        input
    }

    fn run_exporter(&mut self, ws: &dyn WorkspaceHost, platform: &mut dyn ExportPlatformHost) {
        self.phase = PreparePhase::None;
        if self.printing {
            let input = self.build_export_input(ws);
            self.run_print(ws, platform, &input);
            return;
        }
        if self.format == "markdown-file" {
            let input = self.build_export_input(ws);
            let page = input.files.iter().find(|f| f.path == self.page);
            let Some(page_entry) = page.filter(|_| self.scope == "page") else {
                let msg = self.read_warnings.first().cloned().unwrap_or_else(|| {
                    tr!(
                        "brulion::ioviews::ExportController",
                        "Nothing was exported."
                    )
                });
                self.set_state(ExportState::Error, msg);
                return;
            };
            self.result = vec![ExportedFile {
                name: format!("{}.md", paths::sanitize_file_name(&self.page_title())),
                mime: "text/markdown".to_owned(),
                data: page_entry.data.clone(),
            }];
            self.warnings = std::mem::take(&mut self.read_warnings);
            self.set_progress(1.0, String::new());
            self.set_state(ExportState::Ready, String::new());
            return;
        }

        let registry = exporters_with_paper(platform.paper_renderer());
        let Some(exporter) = registry.by_id(&self.format) else {
            self.set_state(
                ExportState::Error,
                tr!(
                    "brulion::ioviews::ExportController",
                    "This format is not available."
                ),
            );
            return;
        };

        let input = self.build_export_input(ws);
        self.set_progress(
            -1.0,
            tr!(
                "brulion::ioviews::ExportController",
                "Creating “%1”…",
                exporter.name()
            ),
        );
        let mut result = run_export(exporter, &input);
        if self.protect && self.protect_apply() {
            let protection = SiteProtection {
                password: self.password.clone(),
                iterations: self.protect_iterations,
                ..SiteProtection::default()
            };
            protect_files(&mut result, &protection);
        }
        self.result = result.files;
        let mut warnings = std::mem::take(&mut self.read_warnings);
        warnings.extend(result.warnings);
        self.warnings = warnings;
        self.set_progress(1.0, String::new());
        if self.result.is_empty() {
            let msg = self.warnings.first().cloned().unwrap_or_else(|| {
                tr!(
                    "brulion::ioviews::ExportController",
                    "Nothing was exported."
                )
            });
            self.set_state(ExportState::Error, msg);
            return;
        }
        self.set_state(ExportState::Ready, String::new());
    }

    // ---- printing ------------------------------------------------------------------------------

    fn run_print(
        &mut self,
        ws: &dyn WorkspaceHost,
        platform: &mut dyn ExportPlatformHost,
        input: &ExportInput,
    ) {
        let name = self.export_name(Some(ws));
        let title = if name.is_empty() {
            "Brulion".to_owned()
        } else {
            name
        };

        match platform.platform() {
            PlatformKind::Desktop => {
                if self.print_to_file.is_empty() {
                    self.set_progress(
                        -1.0,
                        tr!("brulion::ioviews::ExportController", "Choose a printer…"),
                    );
                    let _window_title =
                        tr!("brulion::ioviews::ExportController", "Print “%1”", title);
                }
                self.set_progress(
                    -1.0,
                    tr!(
                        "brulion::ioviews::ExportController",
                        "Printing “%1”…",
                        title
                    ),
                );
                let layout = paper_layout(paper_size_from_id(&self.paper_size));
                let preparer = platform.paper_renderer().and_then(|r| r.picture_preparer());
                let doc = PaperDocument::new(input, layout, preparer);
                let mut warnings = std::mem::take(&mut self.read_warnings);
                warnings.extend(doc.warnings().iter().cloned());
                let pdf_target =
                    (!self.print_to_file.is_empty()).then_some(self.print_to_file.as_str());
                match platform.print_document(&doc, &title, pdf_target) {
                    Ok(PrintOutcome::Cancelled) => {
                        self.printing = false;
                        self.set_state(ExportState::Idle, String::new());
                    }
                    Ok(PrintOutcome::Printed) => {
                        self.finish_print(true, String::new(), warnings, Some(&title));
                    }
                    Ok(PrintOutcome::HandedOff) => {
                        self.finish_print(true, String::new(), warnings, None);
                    }
                    Err(err) => {
                        let msg = if err.is_empty() {
                            tr!(
                                "brulion::ioviews::ExportController",
                                "The printer could not be used."
                            )
                        } else {
                            err
                        };
                        self.finish_print(false, msg, warnings, None);
                    }
                }
            }
            PlatformKind::Android => {
                self.set_progress(
                    -1.0,
                    tr!("brulion::ioviews::ExportController", "Preparing to print…"),
                );
                let registry = exporters_with_paper(platform.paper_renderer());
                let Some(pdf_exp) = registry.by_id("pdf") else {
                    self.finish_print(
                        false,
                        tr!(
                            "brulion::ioviews::ExportController",
                            "Nothing was exported."
                        ),
                        Vec::new(),
                        None,
                    );
                    return;
                };
                let result = run_export(pdf_exp, input);
                if result.files.is_empty() {
                    let msg = result.warnings.first().cloned().unwrap_or_else(|| {
                        tr!(
                            "brulion::ioviews::ExportController",
                            "Nothing was exported."
                        )
                    });
                    self.finish_print(false, msg, Vec::new(), None);
                    return;
                }
                let mut warnings = std::mem::take(&mut self.read_warnings);
                warnings.extend(result.warnings);
                match platform.print_pdf_bytes(&title, &result.files[0].data) {
                    Ok(()) => self.finish_print(true, String::new(), warnings, None),
                    Err(err) => {
                        let msg = if err.is_empty() {
                            tr!(
                                "brulion::ioviews::ExportController",
                                "The system's printing could not be opened."
                            )
                        } else {
                            err
                        };
                        self.finish_print(false, msg, warnings, None);
                    }
                }
            }
            PlatformKind::Web => {
                self.set_progress(
                    -1.0,
                    tr!("brulion::ioviews::ExportController", "Preparing to print…"),
                );
                let registry = exporters_with_paper(None);
                let Some(html_exp) = registry.by_id("html-single") else {
                    self.finish_print(
                        false,
                        tr!(
                            "brulion::ioviews::ExportController",
                            "Nothing was exported."
                        ),
                        Vec::new(),
                        None,
                    );
                    return;
                };
                let result = run_export(html_exp, input);
                if result.files.is_empty() {
                    let msg = result.warnings.first().cloned().unwrap_or_else(|| {
                        tr!(
                            "brulion::ioviews::ExportController",
                            "Nothing was exported."
                        )
                    });
                    self.finish_print(false, msg, Vec::new(), None);
                    return;
                }
                let mut warnings = std::mem::take(&mut self.read_warnings);
                warnings.extend(result.warnings);
                match platform.print_html_in_browser(&result.files[0].data) {
                    Ok(()) => self.finish_print(true, String::new(), warnings, None),
                    Err(err) => self.finish_print(false, err, warnings, None),
                }
            }
        }
    }

    fn finish_print(
        &mut self,
        ok: bool,
        error: String,
        warnings: Vec<String>,
        desktop_title: Option<&str>,
    ) {
        self.printing = false;
        self.set_progress(1.0, String::new());
        if !ok {
            self.set_state(ExportState::Error, error);
            return;
        }
        self.warnings = warnings;
        self.set_state(ExportState::Printed, String::new());
        let msg = match desktop_title {
            Some(title) => tr!(
                "brulion::ioviews::ExportController",
                "“%1” went to the printer.",
                title
            ),
            None => String::new(),
        };
        self.events.push(ExportEvent::Printed(msg));
    }

    // ---- saving --------------------------------------------------------------------------------

    pub fn save_to(&mut self, url: &Url, platform: &mut dyn ExportPlatformHost) -> bool {
        if self.result.is_empty() || !url.is_valid() || url.to_encoded().is_empty() {
            return false;
        }
        let first_data = self.result[0].data.clone();
        let write_first = if is_document_url(url) {
            platform.write_document_url(&url.to_encoded(), &first_data)
        } else {
            let local_path = if url.is_local_file() {
                url.to_local_file()
            } else {
                url.to_display_string()
            };
            platform.write_local_file(&local_path, &first_data)
        };
        if let Err(error) = write_first {
            self.set_state(
                ExportState::Error,
                tr!(
                    "brulion::ioviews::ExportController",
                    "The file could not be saved: %1",
                    error
                ),
            );
            return false;
        }

        if self.result.len() > 1 && (url.is_local_file() || url.scheme().is_empty()) {
            let local_path = if url.is_local_file() {
                url.to_local_file()
            } else {
                url.to_display_string()
            };
            let dir = Path::new(&local_path)
                .parent()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default();
            for extra in &self.result[1..] {
                let target = format!("{dir}/{}", extra.name);
                if let Err(error) = platform.write_local_file(&target, &extra.data) {
                    self.warnings.push(tr!(
                        "brulion::ioviews::ExportController",
                        "“%1” could not be saved: %2",
                        extra.name,
                        error
                    ));
                }
            }
        }

        let display = display_name_of(url);
        self.saved_to = if url.is_local_file() {
            url.to_local_file()
        } else {
            display.clone()
        };
        self.set_state(ExportState::Saved, String::new());
        self.events.push(ExportEvent::Saved(tr!(
            "brulion::ioviews::ExportController",
            "Saved “%1”.",
            display
        )));
        true
    }

    pub fn save_to_export_folder(&mut self, platform: &mut dyn ExportPlatformHost) -> bool {
        if self.result.is_empty() {
            return false;
        }
        if platform.platform() == PlatformKind::Android {
            let first = self.result[0].clone();
            if let Some(res) = platform.save_to_downloads(&first.name, &first.mime, &first.data) {
                match res {
                    Err(error) => {
                        self.set_state(
                            ExportState::Error,
                            tr!(
                                "brulion::ioviews::ExportController",
                                "The file could not be saved in Downloads: %1",
                                error
                            ),
                        );
                        return false;
                    }
                    Ok(saved_name) => {
                        for extra in &self.result[1..] {
                            if let Some(Err(error)) =
                                platform.save_to_downloads(&extra.name, &extra.mime, &extra.data)
                            {
                                self.warnings.push(tr!(
                                    "brulion::ioviews::ExportController",
                                    "“%1” could not be saved: %2",
                                    extra.name,
                                    error
                                ));
                            }
                        }
                        self.saved_to = tr!(
                            "brulion::ioviews::ExportController",
                            "Downloads/%1",
                            saved_name
                        );
                        self.set_state(ExportState::Saved, String::new());
                        self.events.push(ExportEvent::Saved(tr!(
                            "brulion::ioviews::ExportController",
                            "Saved “%1” in Downloads.",
                            saved_name
                        )));
                        return true;
                    }
                }
            }
        }

        let dir = platform.export_folder();
        let original_name = self.result[0].name.clone();
        let (stem, suffix) = match original_name.rfind('.') {
            Some(dot) if dot > 0 => (&original_name[..dot], &original_name[dot + 1..]),
            _ => (original_name.as_str(), ""),
        };
        let join_path = |name: &str| {
            if dir.is_empty() {
                name.to_owned()
            } else {
                format!("{}/{name}", dir.trim_end_matches('/'))
            }
        };
        let mut name = original_name.clone();
        let mut n = 2usize;
        while Path::new(&join_path(&name)).exists() {
            name = if suffix.is_empty() {
                format!("{stem} ({n})")
            } else {
                format!("{stem} ({n}).{suffix}")
            };
            n += 1;
        }
        let target_url = Url::new(&local_file_url(&join_path(&name)));
        self.save_to(&target_url, platform)
    }

    pub fn save_in_browser(&mut self, platform: &mut dyn ExportPlatformHost) -> bool {
        if self.result.is_empty() || platform.platform() != PlatformKind::Web {
            return false;
        }
        let mut failed: Option<String> = None;
        for f in &self.result {
            if let Err(error) = platform.download_in_browser(&f.name, &f.mime, &f.data) {
                failed = Some(error);
                break;
            }
        }
        if let Some(error) = failed {
            self.set_state(
                ExportState::Error,
                tr!(
                    "brulion::ioviews::ExportController",
                    "The file could not be saved: %1",
                    error
                ),
            );
            return false;
        }
        self.saved_to = self.result[0].name.clone();
        self.set_state(ExportState::Saved, String::new());
        self.events.push(ExportEvent::Saved(tr!(
            "brulion::ioviews::ExportController",
            "“%1” is being downloaded.",
            self.saved_to
        )));
        true
    }

    pub fn discard(&mut self) {
        self.printing = false;
        self.phase = PreparePhase::None;
        self.web_queue.clear();
        self.web_missing.clear();
        self.web_pending.clear();
        self.web_copies.clear();
        self.read_queue.clear();
        self.read_files.clear();
        self.read_warnings.clear();
        self.result.clear();
        self.warnings.clear();
        self.saved_to.clear();
        self.set_state(ExportState::Idle, String::new());
    }

    pub fn cancel(&mut self) {
        if self.state == ExportState::Preparing {
            self.discard();
        }
    }

    fn set_state(&mut self, state: ExportState, error: String) {
        if self.state == state && self.error_text == error {
            return;
        }
        self.state = state;
        self.error_text = error;
        self.events.push(ExportEvent::StateChanged);
    }

    fn set_progress(&mut self, value: f64, text: String) {
        self.progress = value;
        self.progress_text = text.clone();
        self.events
            .push(ExportEvent::ProgressChanged { value, text });
    }
}
