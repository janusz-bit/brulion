//! Import controller (`src/app/io/importcontroller.{h,cpp}`).
//!
//! Pure helpers [`append_imported_journal`], [`imported_kind`], [`default_import_folder`],
//! [`clean_target_folder`] plus the steppable [`ImportController`] state machine covering source
//! gathering, archive preparation/staging, auto-detection, dry-run preview, CSV mapping,
//! chunked vault writing with collision protection, cancellation, and navigation events.

use std::collections::HashSet;
use std::fs;
use std::path::Path;
use std::rc::Rc;
use std::sync::LazyLock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime};

use brulion_dates::UiLocale;
use brulion_io::csvimport::{CsvAnalysis, CsvFlavor, analyze_csv};
use brulion_io::files::InputFile;
use brulion_io::importer::{
    ImportOptions, ImportResult, ImportedFile, Importer, Registry, append_imported,
    prepare_import_files, run_import,
};
use brulion_io::importers::builtin_registry;
use brulion_io::zip::ZipReadOptions;
use brulion_markdown::{find_frontmatter, journal_date_from_path};
use brulion_notebook::dialect_config;
use brulion_qt::{eq_ignoring_case, from_utf8};
use brulion_qurl::Url;
use brulion_tr::tr;
use brulion_util::paths;
use brulion_util::unicode::{is_space, nfc, to_lower};
use brulion_vault::config::VaultConfig;
use brulion_vault::types::ChangeSource;
use regex::Regex;

use crate::fileexchange::{
    DocumentProvider, FileGatherer, GatherEvent, GatherLimits, url_from_user_input,
};
use crate::host::{PickedFile, WorkspaceHost, data_size_text, plural};
use crate::importcsv::{
    CsvChoice, CsvMappingView, CsvOptionValue, CsvOptionsDraft, build_csv_mapping_view,
    csv_body_choices, csv_encoding_choices, csv_separator_choices, csv_title_choices,
    csv_type_choices, pending_csv_attachments,
};
use crate::importtexts::importer_info;

const LISTED_PREVIEW_FILES: usize = 200;
const DEFAULT_WRITE_CHUNK: usize = 40;

static NUMBERED_PATH: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(.*) \d+(\.[^./]*)?$").expect("regex"));

fn decode_utf8(bytes: &[u8]) -> String {
    let view = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    from_utf8(view)
}

fn normalized_newlines(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

/// Remove leftover `import-*` staging folders older than 24 hours.
fn remove_stale_staging(base: &str) {
    let Ok(entries) = fs::read_dir(base) else {
        return;
    };
    let cutoff = SystemTime::now().checked_sub(Duration::from_secs(24 * 60 * 60));
    for entry in entries.flatten() {
        let name = entry.file_name();
        if !name.to_string_lossy().starts_with("import-") {
            continue;
        }
        let path = entry.path();
        let Ok(sym) = fs::symlink_metadata(&path) else {
            continue;
        };
        if sym.file_type().is_symlink() || !sym.is_dir() {
            continue;
        }
        if let (Some(cutoff), Ok(mtime)) = (cutoff, sym.modified())
            && mtime < cutoff
        {
            let _ = fs::remove_dir_all(&path);
        }
    }
}

/// Owned temporary staging directory cleaned up on drop.
#[derive(Debug)]
struct StagingDir {
    path: String,
}

impl StagingDir {
    fn create(base: &str) -> Option<Self> {
        static NEXT_ID: AtomicU64 = AtomicU64::new(0);
        if base.is_empty() || fs::create_dir_all(base).is_err() {
            return None;
        }
        remove_stale_staging(base);
        let seq = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let path = format!(
            "{}/import-{}-{seq}",
            base.trim_end_matches('/'),
            std::process::id()
        );
        fs::create_dir_all(&path).ok()?;
        Some(Self { path })
    }
}

impl Drop for StagingDir {
    fn drop(&mut self) {
        if !self.path.is_empty() {
            let _ = fs::remove_dir_all(&self.path);
        }
    }
}

// ---- Pure helpers -----------------------------------------------------------------------------

/// Append `imported` journal content onto `existing` under a `## Import (<source>)` heading,
/// idempotent when `existing` already contains the addition (`appendImportedJournal`).
pub fn append_imported_journal(existing: &[u8], imported: &[u8], source: &str) -> Vec<u8> {
    let mut addition = decode_utf8(imported);
    if let Some(fm) = find_frontmatter(&addition) {
        addition = addition[fm.body_start..].to_owned();
    }
    addition = normalized_newlines(&addition);
    let trimmed_start = addition.trim_start_matches('\n');
    let mut end = trimmed_start.len();
    while let Some(c) = trimmed_start[..end]
        .chars()
        .next_back()
        .filter(|&c| is_space(c))
    {
        end -= c.len_utf8();
    }
    let addition = &trimmed_start[..end];
    if addition.is_empty() {
        return existing.to_vec();
    }
    let current = normalized_newlines(&decode_utf8(existing));
    if current.trim().is_empty() {
        return imported.to_vec();
    }
    if current.contains(addition) {
        return existing.to_vec();
    }
    let label = if source.trim().is_empty() {
        "?"
    } else {
        source.trim()
    };
    let section = format!("## Import ({label})\n\n{addition}\n");
    append_imported(existing, section.as_bytes())
}

/// Kind of an imported file for preview/report counts (`"journal"` | `"page"` | `"attachment"`).
pub fn imported_kind(path: &str, append: bool, config: &VaultConfig) -> &'static str {
    if append || journal_date_from_path(path, &dialect_config(config)).is_some() {
        "journal"
    } else if paths::is_markdown(path) {
        "page"
    } else {
        "attachment"
    }
}

/// Default destination folder inside the notebook for `importer_name` (`"Import/<Name>"`).
pub fn default_import_folder(importer_name: &str) -> String {
    format!("Import/{}", paths::sanitize_file_name(importer_name))
}

/// Validate and normalize a user-typed target folder (`None` when invalid or protected).
pub fn clean_target_folder(folder: &str) -> Option<String> {
    let unified = nfc(folder.trim()).replace('\\', "/");
    let mut segments: Vec<String> = Vec::new();
    for raw in unified.split('/') {
        let seg = raw.trim();
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." || paths::sanitize_file_name(seg) != seg {
            return None;
        }
        segments.push(seg.to_owned());
    }
    let clean = segments.join("/");
    if !clean.is_empty() && paths::is_ignored(&format!("{clean}/x.md")) {
        return None;
    }
    Some(clean)
}

// ---- View models & events ---------------------------------------------------------------------

/// One importer card entry (`ImportController::importers`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImporterCard {
    pub id: String,
    pub name: String,
    pub how_to: String,
    pub phone_how_to: String,
    pub pick: String,
    pub icon: String,
    pub file_types: Vec<String>,
}

fn importer_card(importer: &dyn Importer) -> ImporterCard {
    let info = importer_info(importer.id());
    ImporterCard {
        id: importer.id().to_owned(),
        name: importer.name(),
        how_to: info.how_to,
        phone_how_to: info.phone_how_to,
        pick: info.pick,
        icon: info.icon,
        file_types: importer.file_types(),
    }
}

/// One listed file in [`ImportPreview`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreviewFileRow {
    pub path: String,
    pub kind: String,
    pub append: bool,
    pub size: i64,
}

/// Dry-run preview produced before writing (`ImportController::preview`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ImportPreview {
    pub pages: usize,
    pub journals: usize,
    pub journals_appended: usize,
    pub attachments: usize,
    pub renamed: usize,
    pub files: Vec<PreviewFileRow>,
    pub file_count: usize,
    pub bytes: i64,
    pub size_text: String,
    pub warnings: Vec<String>,
    pub folder: String,
    pub folder_exists: bool,
}

/// One write failure in [`ImportReport`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportWriteFailure {
    pub path: String,
    pub message: String,
}

/// Final report emitted when an import finishes or stops (`ImportController::report`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ImportReport {
    pub pages: usize,
    pub journals: usize,
    pub appended: usize,
    pub attachments: usize,
    pub renamed: usize,
    pub written: usize,
    pub total: usize,
    pub failed: Vec<ImportWriteFailure>,
    pub warnings: Vec<String>,
    pub folder: String,
    pub first_page: String,
    pub source: String,
    pub cancelled: bool,
}

/// Lifecycle state of [`ImportController`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ImportState {
    #[default]
    Empty,
    Reading,
    Analyzing,
    Ready,
    Importing,
    Done,
    Error,
}

impl ImportState {
    pub fn as_str(self) -> &'static str {
        match self {
            ImportState::Empty => "empty",
            ImportState::Reading => "reading",
            ImportState::Analyzing => "analyzing",
            ImportState::Ready => "ready",
            ImportState::Importing => "importing",
            ImportState::Done => "done",
            ImportState::Error => "error",
        }
    }
}

/// Events emitted by [`ImportController`].
#[derive(Debug, Clone, PartialEq)]
pub enum ImportEvent {
    ImportersChanged,
    ImporterChanged,
    TargetFolderChanged,
    InputChanged,
    StateChanged,
    ProgressChanged { value: f64, text: String },
    PreviewChanged,
    ReportChanged,
    CsvOptionsChanged,
    CsvMappingChanged,
    Imported(String),
    Navigate { view: String, path: String },
}

fn vault_path_set(ws: &dyn WorkspaceHost) -> HashSet<String> {
    let mut set = HashSet::new();
    for f in ws.files() {
        set.insert(to_lower(&paths::normalize(&f)));
    }
    for d in ws.folders() {
        set.insert(to_lower(&paths::normalize(&d)));
    }
    set
}

fn dedup_in_place(items: &mut Vec<String>) {
    let mut seen: HashSet<String> = HashSet::new();
    items.retain(|s| seen.insert(s.clone()));
}

/// Steppable import controller (`ImportController`).
pub struct ImportController {
    registry: Registry,
    importer_id: String,
    detected_id: String,
    target_folder: String,
    target_folder_edited: bool,
    target_folder_error: String,
    state: ImportState,
    error_text: String,
    progress: f64,
    progress_text: String,
    gatherer: FileGatherer,
    staging: Option<StagingDir>,
    input: Vec<InputFile>,
    input_prepared: bool,
    input_bytes: i64,
    source_name: String,
    read_warnings: Vec<String>,
    csv_options: CsvOptionsDraft,
    csv_analysis: CsvAnalysis,
    csv_file_index: usize,
    csv_mapping: CsvMappingView,
    preview: Option<ImportPreview>,
    report: Option<ImportReport>,
    write_chunk: usize,
    write_queue: Vec<ImportedFile>,
    write_index: usize,
    write_source: String,
    write_folder: String,
    write_pages: usize,
    write_journals: usize,
    write_appended: usize,
    write_attachments: usize,
    write_renamed: usize,
    write_warnings: Vec<String>,
    write_failed: Vec<ImportWriteFailure>,
    first_page: String,
    cancel_requested: bool,
    locale: UiLocale,
    events: Vec<ImportEvent>,
}

impl std::fmt::Debug for ImportController {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ImportController")
            .field("importer_id", &self.importer_id)
            .field("detected_id", &self.detected_id)
            .field("state", &self.state)
            .field("input_len", &self.input.len())
            .finish_non_exhaustive()
    }
}

impl Default for ImportController {
    fn default() -> Self {
        Self::new()
    }
}

impl ImportController {
    pub fn new() -> Self {
        Self {
            registry: builtin_registry(),
            importer_id: String::new(),
            detected_id: String::new(),
            target_folder: String::new(),
            target_folder_edited: false,
            target_folder_error: String::new(),
            state: ImportState::Empty,
            error_text: String::new(),
            progress: 0.0,
            progress_text: String::new(),
            gatherer: FileGatherer::new(),
            staging: None,
            input: Vec::new(),
            input_prepared: false,
            input_bytes: 0,
            source_name: String::new(),
            read_warnings: Vec::new(),
            csv_options: CsvOptionsDraft::default(),
            csv_analysis: CsvAnalysis::default(),
            csv_file_index: 0,
            csv_mapping: CsvMappingView::default(),
            preview: None,
            report: None,
            write_chunk: DEFAULT_WRITE_CHUNK,
            write_queue: Vec::new(),
            write_index: 0,
            write_source: String::new(),
            write_folder: String::new(),
            write_pages: 0,
            write_journals: 0,
            write_appended: 0,
            write_attachments: 0,
            write_renamed: 0,
            write_warnings: Vec::new(),
            write_failed: Vec::new(),
            first_page: String::new(),
            cancel_requested: false,
            locale: UiLocale::English,
            events: Vec::new(),
        }
    }

    // ---- configuration -------------------------------------------------------------------------

    pub fn set_gather_limits(&mut self, limits: GatherLimits) {
        self.gatherer.set_limits(limits);
    }

    pub fn gather_limits(&self) -> GatherLimits {
        self.gatherer.limits()
    }

    pub fn set_document_provider(&mut self, provider: Option<Rc<dyn DocumentProvider>>) {
        self.gatherer.set_document_provider(provider);
    }

    pub fn set_write_chunk(&mut self, chunk: usize) {
        self.write_chunk = chunk.max(1);
    }

    pub fn set_gather_chunk(&mut self, chunk: usize) {
        self.gatherer.set_chunk_size(chunk);
    }

    // ---- metadata & getters --------------------------------------------------------------------

    pub fn importers(&self) -> Vec<ImporterCard> {
        self.registry
            .importers()
            .iter()
            .map(|i| importer_card(i.as_ref()))
            .collect()
    }

    pub fn chosen_importer(&self) -> Option<ImporterCard> {
        self.registry.by_id(&self.importer_id).map(importer_card)
    }

    pub fn importer_id(&self) -> &str {
        &self.importer_id
    }

    pub fn detected_id(&self) -> &str {
        &self.detected_id
    }

    fn effective_importer(&self) -> Option<&dyn Importer> {
        let id = if self.importer_id.is_empty() {
            &self.detected_id
        } else {
            &self.importer_id
        };
        self.registry.by_id(id)
    }

    pub fn effective_id(&self) -> &str {
        self.effective_importer().map_or("", Importer::id)
    }

    pub fn effective_name(&self) -> String {
        self.effective_importer()
            .map_or_else(String::new, Importer::name)
    }

    pub fn name_filters(&self) -> Vec<String> {
        let any_file = tr!("brulion::ioviews::ImportController", "All files (*)");
        if let Some(importer) = self.registry.by_id(&self.importer_id) {
            return vec![
                format!("{} ({})", importer.name(), importer.file_types().join(" ")),
                any_file,
            ];
        }
        let mut types: Vec<String> = Vec::new();
        for imp in self.registry.importers() {
            types.extend(imp.file_types());
        }
        dedup_in_place(&mut types);
        vec![
            tr!(
                "brulion::ioviews::ImportController",
                "Exports of notes apps (%1)",
                types.join(" ")
            ),
            any_file,
        ]
    }

    pub fn target_folder(&self) -> &str {
        &self.target_folder
    }

    pub fn target_folder_error(&self) -> &str {
        &self.target_folder_error
    }

    pub fn source_name(&self) -> &str {
        &self.source_name
    }

    pub fn input_file_count(&self) -> usize {
        self.input.len()
    }

    pub fn input_bytes(&self) -> i64 {
        self.input_bytes
    }

    pub fn input_size_text(&self) -> String {
        data_size_text(self.input_bytes, self.locale)
    }

    pub fn read_warnings(&self) -> &[String] {
        &self.read_warnings
    }

    pub fn on_workspace_closed(&mut self) {
        self.clear();
    }

    pub fn state(&self) -> ImportState {
        self.state
    }

    pub fn busy(&self) -> bool {
        matches!(
            self.state,
            ImportState::Reading | ImportState::Analyzing | ImportState::Importing
        )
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

    pub fn preview(&self) -> Option<&ImportPreview> {
        self.preview.as_ref()
    }

    pub fn report(&self) -> Option<&ImportReport> {
        self.report.as_ref()
    }

    pub fn csv_options(&self) -> &CsvOptionsDraft {
        &self.csv_options
    }

    pub fn csv_mapping(&self) -> &CsvMappingView {
        &self.csv_mapping
    }

    pub fn csv_file_index(&self) -> usize {
        self.csv_file_index
    }

    pub fn csv_type_choices(&self) -> Vec<CsvChoice> {
        csv_type_choices()
    }

    pub fn csv_encoding_choices(&self) -> Vec<CsvChoice> {
        csv_encoding_choices()
    }

    pub fn csv_separator_choices(&self) -> Vec<CsvChoice> {
        csv_separator_choices()
    }

    pub fn csv_title_choices(&self) -> Vec<CsvChoice> {
        csv_title_choices(&self.csv_mapping)
    }

    pub fn csv_body_choices(&self) -> Vec<CsvChoice> {
        csv_body_choices(&self.csv_mapping)
    }

    pub fn pending_attachments(&self) -> Vec<(String, String)> {
        pending_csv_attachments(&self.input, &self.csv_analysis)
    }

    pub fn take_events(&mut self) -> Vec<ImportEvent> {
        std::mem::take(&mut self.events)
    }

    // ---- option setters ------------------------------------------------------------------------

    pub fn set_importer_id(&mut self, id: &str, workspace: Option<&dyn WorkspaceHost>) {
        let clean = if self.registry.by_id(id).is_some() {
            id
        } else {
            ""
        };
        if clean == self.importer_id || self.state == ImportState::Importing {
            return;
        }
        self.importer_id = clean.to_owned();
        self.update_default_folder();
        self.events.push(ImportEvent::ImporterChanged);
        if !self.input.is_empty() && self.state != ImportState::Reading {
            self.analyze(workspace);
        }
    }

    pub fn set_target_folder(&mut self, folder: &str, workspace: Option<&dyn WorkspaceHost>) {
        if self.target_folder == folder && self.target_folder_edited {
            return;
        }
        self.target_folder = folder.to_owned();
        self.target_folder_edited = true;
        self.target_folder_error = if clean_target_folder(folder).is_some() {
            String::new()
        } else {
            tr!(
                "brulion::ioviews::ImportController",
                "Use a folder inside the notebook: no “..”, no protected folders (.trash, .brulion) and no characters such as : * ? \" < > |."
            )
        };
        self.events.push(ImportEvent::TargetFolderChanged);
        if !self.input.is_empty()
            && matches!(
                self.state,
                ImportState::Ready | ImportState::Analyzing | ImportState::Error
            )
        {
            self.analyze(workspace);
        }
    }

    pub fn set_csv_options(
        &mut self,
        options: CsvOptionsDraft,
        workspace: Option<&dyn WorkspaceHost>,
    ) {
        if self.csv_options == options {
            return;
        }
        self.csv_options = options;
        self.events.push(ImportEvent::CsvOptionsChanged);
        self.update_csv_mapping();
        if !self.input.is_empty()
            && matches!(
                self.state,
                ImportState::Ready | ImportState::Analyzing | ImportState::Error
            )
        {
            self.analyze(workspace);
        }
    }

    pub fn set_csv_option(
        &mut self,
        key: &str,
        value: CsvOptionValue,
        workspace: Option<&dyn WorkspaceHost>,
    ) {
        let mut next = self.csv_options.clone();
        next.set_option(key, value);
        self.set_csv_options(next, workspace);
    }

    pub fn set_csv_column(
        &mut self,
        column: &str,
        property: &str,
        kind: &str,
        workspace: Option<&dyn WorkspaceHost>,
    ) {
        let mut next = self.csv_options.clone();
        next.set_column(column, property, kind);
        self.set_csv_options(next, workspace);
    }

    pub fn reset_csv_mapping(&mut self, workspace: Option<&dyn WorkspaceHost>) {
        self.set_csv_options(CsvOptionsDraft::default(), workspace);
    }

    pub fn set_csv_file_index(&mut self, index: usize) {
        if index == self.csv_file_index || index >= self.csv_analysis.files.len() {
            return;
        }
        self.csv_file_index = index;
        self.update_csv_mapping();
    }

    pub fn on_language_changed(&mut self) {
        self.events.push(ImportEvent::ImportersChanged);
        self.events.push(ImportEvent::ImporterChanged);
    }

    // ---- input ---------------------------------------------------------------------------------

    pub fn add_urls(&mut self, urls: Vec<Url>, workspace: Option<&dyn WorkspaceHost>) {
        if urls.is_empty() || self.state == ImportState::Importing {
            return;
        }
        if let Some(ws) = workspace {
            self.locale = ws.ui_locale();
            self.gatherer.set_locale(self.locale);
        }
        self.input.clear();
        self.input_prepared = false;
        self.detected_id.clear();
        self.preview = None;
        self.report = None;
        self.reset_csv_state();
        self.events.push(ImportEvent::PreviewChanged);
        self.events.push(ImportEvent::ReportChanged);
        self.set_state(ImportState::Reading, String::new());
        self.set_progress(0.0, tr!("brulion::ioviews::ImportController", "Reading…"));
        self.renew_staging(workspace);
        self.gatherer.start(urls);
        self.drain_gatherer_events(workspace);
    }

    pub fn add_folder(&mut self, url: Url, workspace: Option<&dyn WorkspaceHost>) {
        if url.is_valid() && !url.to_encoded().is_empty() {
            self.add_urls(vec![url], workspace);
        }
    }

    pub fn add_paths(&mut self, paths_list: &[String], workspace: Option<&dyn WorkspaceHost>) {
        let urls: Vec<Url> = paths_list
            .iter()
            .map(|p| url_from_user_input(p))
            .filter(|u| !u.to_encoded().is_empty())
            .collect();
        self.add_urls(urls, workspace);
    }

    pub fn set_picked_files(
        &mut self,
        picked: Vec<PickedFile>,
        workspace: Option<&dyn WorkspaceHost>,
    ) {
        if picked.is_empty() {
            return;
        }
        if let Some(ws) = workspace {
            self.locale = ws.ui_locale();
        }
        let mut files = Vec::new();
        let mut warnings = Vec::new();
        let mut over_total = false;
        let first_name = picked[0].name.clone();
        let count = picked.len();
        for f in picked {
            if f.too_large {
                warnings.push(FileGatherer::too_large_warning(
                    &f.name,
                    f.size,
                    self.locale,
                ));
            } else if f.over_total {
                over_total = true;
            } else {
                files.push(InputFile::new(f.name, f.data));
            }
        }
        if over_total {
            warnings.push(FileGatherer::total_limit_warning(
                self.gatherer.limits().max_total_bytes,
                self.locale,
            ));
        }
        self.renew_staging(workspace);
        let source = FileGatherer::source_name_for(count, &first_name);
        self.set_input(files, &source, warnings, workspace);
    }

    pub fn set_input(
        &mut self,
        files: Vec<InputFile>,
        source_name: &str,
        warnings: Vec<String>,
        workspace: Option<&dyn WorkspaceHost>,
    ) {
        if self.state == ImportState::Importing {
            return;
        }
        if let Some(ws) = workspace {
            self.locale = ws.ui_locale();
        }
        self.input_bytes = files.iter().map(InputFile::size).sum();
        self.input = files;
        self.input_prepared = false;
        self.reset_csv_state();
        self.source_name = source_name.to_owned();
        self.read_warnings = warnings;
        self.detected_id.clear();
        self.report = None;
        self.events.push(ImportEvent::InputChanged);
        self.events.push(ImportEvent::ImporterChanged);
        self.events.push(ImportEvent::ReportChanged);
        self.analyze(workspace);
    }

    /// Add downloaded attachment files (e.g. from `ImportAttachments`) to the current input and
    /// re-run analysis.
    pub fn add_input_files(
        &mut self,
        files: &[InputFile],
        warnings: &[String],
        workspace: Option<&dyn WorkspaceHost>,
    ) {
        if self.state == ImportState::Importing || self.input.is_empty() {
            return;
        }
        let mut have: HashSet<String> = self.input.iter().map(|f| f.path.clone()).collect();
        let mut prepare_warnings = Vec::new();
        let added = if self.input_prepared {
            prepare_import_files(files, &mut prepare_warnings, &ZipReadOptions::default())
        } else {
            files.to_vec()
        };
        for f in added {
            if have.insert(f.path.clone()) {
                self.input_bytes += f.size();
                self.input.push(f);
            }
        }
        self.read_warnings.extend(warnings.iter().cloned());
        self.read_warnings.extend(prepare_warnings);
        dedup_in_place(&mut self.read_warnings);
        self.events.push(ImportEvent::InputChanged);
        self.analyze(workspace);
    }

    /// Advance file gathering (while `Reading`) or vault writing (while `Importing`).
    /// Returns `true` while more steps remain.
    pub fn step_gather(&mut self, workspace: Option<&dyn WorkspaceHost>) -> bool {
        if self.state != ImportState::Reading {
            return false;
        }
        let still = self.gatherer.step();
        self.drain_gatherer_events(workspace);
        still && self.state == ImportState::Reading
    }

    pub fn gather_to_completion(&mut self, workspace: Option<&dyn WorkspaceHost>) {
        while self.step_gather(workspace) {}
    }

    fn drain_gatherer_events(&mut self, workspace: Option<&dyn WorkspaceHost>) {
        for event in self.gatherer.take_events() {
            match event {
                GatherEvent::Progress { done, total } => {
                    let ratio = if total > 0 {
                        (done as f64) / (total as f64)
                    } else {
                        -1.0
                    };
                    let text = if total > 0 {
                        tr!(
                            "brulion::ioviews::ImportController",
                            "Reading %1 of %2 files…",
                            done,
                            total
                        )
                    } else {
                        tr!(
                            "brulion::ioviews::ImportController",
                            "Looking for the files…"
                        )
                    };
                    self.set_progress(ratio, text);
                }
                GatherEvent::Finished {
                    files,
                    warnings,
                    source_name,
                    ..
                } => {
                    self.set_input(files, &source_name, warnings, workspace);
                }
                GatherEvent::Cancelled => {}
            }
        }
    }

    pub fn clear(&mut self) {
        self.gatherer.cancel();
        let _ = self.gatherer.take_events();
        self.input.clear();
        self.input_prepared = false;
        self.staging = None;
        self.gatherer.set_staging_folder("");
        self.input_bytes = 0;
        self.source_name.clear();
        self.read_warnings.clear();
        self.detected_id.clear();
        self.preview = None;
        self.report = None;
        self.reset_csv_state();
        self.write_queue.clear();
        self.write_index = 0;
        self.cancel_requested = false;
        self.target_folder_edited = false;
        self.target_folder_error.clear();
        self.update_default_folder();
        self.set_progress(0.0, String::new());
        self.events.push(ImportEvent::InputChanged);
        self.events.push(ImportEvent::ImporterChanged);
        self.events.push(ImportEvent::PreviewChanged);
        self.events.push(ImportEvent::ReportChanged);
        self.events.push(ImportEvent::TargetFolderChanged);
        self.set_state(ImportState::Empty, String::new());
    }

    pub fn cancel(&mut self) {
        match self.state {
            ImportState::Reading | ImportState::Analyzing => self.clear(),
            ImportState::Importing => self.cancel_requested = true,
            _ => {}
        }
    }

    fn renew_staging(&mut self, workspace: Option<&dyn WorkspaceHost>) {
        self.staging = None;
        let cache = workspace.map(WorkspaceHost::cache_dir).unwrap_or_default();
        self.staging = StagingDir::create(&cache);
        let path = self.staging.as_ref().map_or("", |s| s.path.as_str());
        self.gatherer.set_staging_folder(path);
    }

    fn reset_csv_state(&mut self) {
        self.csv_analysis = CsvAnalysis::default();
        self.csv_file_index = 0;
        if !self.csv_options.is_empty() {
            self.csv_options = CsvOptionsDraft::default();
            self.events.push(ImportEvent::CsvOptionsChanged);
        }
        self.update_csv_mapping();
    }

    fn update_csv_mapping(&mut self) {
        let effective = self.effective_id().to_owned();
        let next = build_csv_mapping_view(
            &effective,
            &self.input,
            &self.csv_analysis,
            &self.csv_options,
            &mut self.csv_file_index,
        );
        self.csv_mapping = next;
        self.events.push(ImportEvent::CsvMappingChanged);
    }

    fn update_default_folder(&mut self) {
        if self.target_folder_edited {
            return;
        }
        let folder = self
            .effective_importer()
            .map(|i| default_import_folder(&i.name()))
            .unwrap_or_default();
        if folder == self.target_folder {
            return;
        }
        self.target_folder = folder;
        self.target_folder_error.clear();
        self.events.push(ImportEvent::TargetFolderChanged);
    }

    // ---- dry run / analysis --------------------------------------------------------------------

    pub fn analyze(&mut self, workspace: Option<&dyn WorkspaceHost>) {
        let Some(ws) = workspace.filter(|w| w.is_open()) else {
            self.set_state(
                ImportState::Error,
                tr!(
                    "brulion::ioviews::ImportController",
                    "Open a notebook first."
                ),
            );
            return;
        };
        self.locale = ws.ui_locale();
        if self.input.is_empty() {
            let msg = self.read_warnings.first().cloned().unwrap_or_else(|| {
                tr!("brulion::ioviews::ImportController", "No files were read.")
            });
            self.set_state(ImportState::Error, msg);
            return;
        }
        let cleaned_folder = clean_target_folder(&self.target_folder);
        if self.target_folder_edited && cleaned_folder.is_none() {
            self.set_state(ImportState::Ready, String::new());
            return;
        }

        self.set_state(ImportState::Analyzing, String::new());
        self.set_progress(
            -1.0,
            tr!(
                "brulion::ioviews::ImportController",
                "Checking what will be imported…"
            ),
        );

        if !self.input_prepared {
            let mut limits = ZipReadOptions::default();
            if let Some(staging) = &self.staging {
                limits.staging_folder = staging.path.clone();
            }
            let mut prep_warnings = Vec::new();
            let prepared = prepare_import_files(&self.input, &mut prep_warnings, &limits);
            self.input = prepared;
            self.input_prepared = true;
            self.read_warnings.extend(prep_warnings);
        }

        let detected = self
            .registry
            .detect_importer(&self.input, true)
            .map(|i| i.id().to_owned())
            .unwrap_or_default();
        self.detected_id = detected.clone();

        let used_id = if self.importer_id.is_empty() {
            detected
        } else {
            self.importer_id.clone()
        };
        let Some((importer_id_owned, importer_name)) = self
            .registry
            .by_id(&used_id)
            .map(|i| (i.id().to_owned(), i.name()))
        else {
            self.csv_analysis = CsvAnalysis::default();
            self.update_csv_mapping();
            self.events.push(ImportEvent::ImporterChanged);
            self.preview = None;
            self.events.push(ImportEvent::PreviewChanged);
            self.set_state(
                ImportState::Error,
                tr!(
                    "brulion::ioviews::ImportController",
                    "Brulion does not recognise these files. Choose the app they come from in the list."
                ),
            );
            return;
        };

        let target = if self.target_folder_edited {
            cleaned_folder.unwrap_or_default()
        } else {
            default_import_folder(&importer_name)
        };
        if !self.target_folder_edited && target != self.target_folder && !target.is_empty() {
            self.target_folder = target.clone();
            self.events.push(ImportEvent::TargetFolderChanged);
        }

        let path_set = vault_path_set(ws);
        let exists_fn: Rc<dyn Fn(&str) -> bool> =
            Rc::new(move |p: &str| path_set.contains(&to_lower(&paths::normalize(p))));
        let options = ImportOptions {
            target_folder: target,
            config: ws.config(),
            attachment_subfolder: String::new(),
            time_zone: ws.time_zone(),
            exists: Some(exists_fn),
            csv: self.csv_options.to_import_options(),
            now: Some(ws.now_local()),
            input_prepared: true,
        };

        if importer_id_owned == "csv" || importer_id_owned == "airtable" {
            let flavor = if importer_id_owned == "airtable" {
                CsvFlavor::Airtable
            } else {
                CsvFlavor::Generic
            };
            self.csv_analysis = analyze_csv(&self.input, &options.csv, flavor, &options.time_zone);
        } else {
            self.csv_analysis = CsvAnalysis::default();
        }
        let result = match self.registry.by_id(&importer_id_owned) {
            Some(importer) => run_import(importer, &self.input, &options),
            None => ImportResult::default(),
        };
        self.update_csv_mapping();
        self.events.push(ImportEvent::ImporterChanged);
        self.apply_preview(ws, result);
    }

    fn apply_preview(&mut self, ws: &dyn WorkspaceHost, result: ImportResult) {
        let config = ws.config();
        let existing_set = vault_path_set(ws);
        let mut pages = 0usize;
        let mut journals = 0usize;
        let mut journals_appended = 0usize;
        let mut attachments = 0usize;
        let mut renamed = 0usize;
        let mut bytes = 0i64;
        let mut listed = Vec::new();

        for f in &result.files {
            let kind = imported_kind(&f.path, f.append, &config);
            let appends = f.append && ws.exists(&f.path);
            if !f.append
                && let Some(caps) = NUMBERED_PATH.captures(&f.path)
            {
                let stem = caps.get(1).map_or("", |m| m.as_str());
                let ext = caps.get(2).map_or("", |m| m.as_str());
                let original_key = to_lower(&paths::normalize(&format!("{stem}{ext}")));
                if existing_set.contains(&original_key) {
                    renamed += 1;
                }
            }
            match kind {
                "journal" => {
                    journals += 1;
                    if appends {
                        journals_appended += 1;
                    }
                }
                "page" => pages += 1,
                _ => attachments += 1,
            }
            bytes += f.size();
            if listed.len() < LISTED_PREVIEW_FILES {
                listed.push(PreviewFileRow {
                    path: f.path.clone(),
                    kind: kind.to_owned(),
                    append: appends,
                    size: f.size(),
                });
            }
        }

        let target = clean_target_folder(&self.target_folder).unwrap_or_default();
        let mut warnings = self.read_warnings.clone();
        warnings.extend(result.warnings);
        let folder_exists = !target.is_empty() && ws.exists(&target);

        self.preview = Some(ImportPreview {
            pages,
            journals,
            journals_appended,
            attachments,
            renamed,
            files: listed,
            file_count: result.files.len(),
            bytes,
            size_text: data_size_text(bytes, self.locale),
            warnings,
            folder: target,
            folder_exists,
        });
        self.events.push(ImportEvent::PreviewChanged);
        if result.files.is_empty() {
            self.set_state(
                ImportState::Error,
                tr!(
                    "brulion::ioviews::ImportController",
                    "Nothing to import was found in “%1”.",
                    self.source_name
                ),
            );
            return;
        }
        self.set_state(ImportState::Ready, String::new());
    }

    // ---- writing -------------------------------------------------------------------------------

    pub fn start_import(&mut self, workspace: Option<&mut dyn WorkspaceHost>) {
        if self.state != ImportState::Ready || self.preview.is_none() {
            return;
        }
        let Some(ws) = workspace.filter(|w| w.is_open()) else {
            return;
        };
        let Some(folder) = clean_target_folder(&self.target_folder) else {
            return;
        };
        let Some((used_id, source_name)) = self
            .effective_importer()
            .map(|i| (i.id().to_owned(), i.name()))
        else {
            return;
        };

        self.cancel_requested = false;
        self.write_source = source_name;
        self.write_folder = folder.clone();
        self.write_pages = 0;
        self.write_journals = 0;
        self.write_appended = 0;
        self.write_attachments = 0;
        self.write_renamed = 0;
        self.write_failed.clear();
        self.first_page.clear();
        self.write_index = 0;
        self.set_state(ImportState::Importing, String::new());
        self.set_progress(
            -1.0,
            tr!("brulion::ioviews::ImportController", "Preparing…"),
        );

        let path_set = vault_path_set(ws);
        let exists_fn: Rc<dyn Fn(&str) -> bool> =
            Rc::new(move |p: &str| path_set.contains(&to_lower(&paths::normalize(p))));
        let options = ImportOptions {
            target_folder: folder,
            config: ws.config(),
            attachment_subfolder: String::new(),
            time_zone: ws.time_zone(),
            exists: Some(exists_fn),
            csv: self.csv_options.to_import_options(),
            now: Some(ws.now_local()),
            input_prepared: self.input_prepared,
        };
        let result = match self.registry.by_id(&used_id) {
            Some(importer) => run_import(importer, &self.input, &options),
            None => ImportResult::default(),
        };
        self.write_queue = result.files;
        let mut warnings = self.read_warnings.clone();
        warnings.extend(result.warnings);
        self.write_warnings = warnings;
        let _ = self.step_write(ws);
    }

    /// Write one chunk of queued files into `workspace`. Returns `true` while more chunks remain.
    pub fn step_write(&mut self, workspace: &mut dyn WorkspaceHost) -> bool {
        if self.state != ImportState::Importing {
            return false;
        }
        if !workspace.is_open() {
            self.finish_import(true);
            return false;
        }
        let config = workspace.config();
        let mut written = 0usize;
        while self.write_index < self.write_queue.len()
            && written < self.write_chunk
            && !self.cancel_requested
        {
            let f = self.write_queue[self.write_index].clone();
            self.write_index += 1;
            written += 1;

            if f.append && workspace.exists(&f.path) {
                let Some(existing) = workspace.read_binary(&f.path) else {
                    self.write_failed.push(ImportWriteFailure {
                        path: f.path,
                        message: "Could not read existing file".to_owned(),
                    });
                    continue;
                };
                let merged = append_imported_journal(&existing, &f.data, &self.write_source);
                if merged != existing
                    && let Err(err) = workspace.write_binary(&f.path, &merged, ChangeSource::Import)
                {
                    self.write_failed.push(ImportWriteFailure {
                        path: f.path,
                        message: err,
                    });
                    continue;
                }
                self.write_journals += 1;
                self.write_appended += 1;
                continue;
            }

            let created = if f.file.is_empty() {
                workspace.create_binary(&f.path, &f.data, ChangeSource::Import)
            } else {
                workspace.create_binary_from_disk(&f.path, &f.file, ChangeSource::Import)
            };
            let used = match created {
                Ok(path) if !path.is_empty() => path,
                Ok(_) => {
                    self.write_failed.push(ImportWriteFailure {
                        path: f.path,
                        message: "Could not save file".to_owned(),
                    });
                    continue;
                }
                Err(err) => {
                    self.write_failed.push(ImportWriteFailure {
                        path: f.path,
                        message: err,
                    });
                    continue;
                }
            };

            if !eq_ignoring_case(&used, &f.path) {
                self.write_renamed += 1;
                self.write_warnings.push(tr!(
                    "brulion::ioviews::ImportController",
                    "“%1” already existed; it was saved as “%2”.",
                    f.path,
                    used
                ));
            }
            match imported_kind(&f.path, f.append, &config) {
                "journal" => self.write_journals += 1,
                "page" => {
                    self.write_pages += 1;
                    if self.first_page.is_empty() {
                        self.first_page = used;
                    }
                }
                _ => self.write_attachments += 1,
            }
        }

        let total = self.write_queue.len();
        let ratio = if total > 0 {
            (self.write_index as f64) / (total as f64)
        } else {
            1.0
        };
        self.set_progress(
            ratio,
            tr!(
                "brulion::ioviews::ImportController",
                "Saving %1 of %2…",
                self.write_index,
                total
            ),
        );
        if self.cancel_requested || self.write_index >= total {
            let cancelled = self.cancel_requested && self.write_index < total;
            self.finish_import(cancelled);
            return false;
        }
        true
    }

    /// Run all remaining write chunks to completion.
    pub fn write_to_completion(&mut self, workspace: &mut dyn WorkspaceHost) {
        while self.step_write(workspace) {}
    }

    fn finish_import(&mut self, cancelled: bool) {
        let written = self.write_index.saturating_sub(self.write_failed.len());
        let total = self.write_queue.len();
        self.report = Some(ImportReport {
            pages: self.write_pages,
            journals: self.write_journals,
            appended: self.write_appended,
            attachments: self.write_attachments,
            renamed: self.write_renamed,
            written,
            total,
            failed: std::mem::take(&mut self.write_failed),
            warnings: std::mem::take(&mut self.write_warnings),
            folder: self.write_folder.clone(),
            first_page: self.first_page.clone(),
            source: self.write_source.clone(),
            cancelled,
        });
        self.write_queue.clear();
        self.cancel_requested = false;
        self.events.push(ImportEvent::ReportChanged);
        self.set_progress(1.0, String::new());
        self.set_state(ImportState::Done, String::new());
        let summary = if cancelled {
            plural(
                "brulion::ioviews::ImportController",
                "Import stopped: %n file(s) saved.",
                written as i64,
            )
        } else {
            plural(
                "brulion::ioviews::ImportController",
                "Import finished: %n file(s) saved.",
                written as i64,
            )
        };
        self.events.push(ImportEvent::Imported(summary));
    }

    // ---- navigation ----------------------------------------------------------------------------

    pub fn open_target(&mut self, workspace: Option<&dyn WorkspaceHost>) {
        let Some(ws) = workspace.filter(|w| w.is_open()) else {
            return;
        };
        let folder = self
            .report
            .as_ref()
            .map_or(self.target_folder.as_str(), |r| r.folder.as_str())
            .to_owned();
        if !folder.is_empty() && ws.exists(&folder) {
            self.events.push(ImportEvent::Navigate {
                view: "allPages".to_owned(),
                path: folder,
            });
            return;
        }
        let first = self
            .report
            .as_ref()
            .map(|r| r.first_page.clone())
            .unwrap_or_default();
        if !first.is_empty() {
            self.open_page(&first);
        } else {
            self.events.push(ImportEvent::Navigate {
                view: "journals".to_owned(),
                path: String::new(),
            });
        }
    }

    pub fn open_page(&mut self, path: &str) {
        if !path.is_empty() {
            self.events.push(ImportEvent::Navigate {
                view: "page".to_owned(),
                path: path.to_owned(),
            });
        }
    }

    // ---- internal state updates ----------------------------------------------------------------

    fn set_state(&mut self, state: ImportState, error: String) {
        if self.state == state && self.error_text == error {
            return;
        }
        self.state = state;
        self.error_text = error;
        self.events.push(ImportEvent::StateChanged);
    }

    fn set_progress(&mut self, value: f64, text: String) {
        if (self.progress - value).abs() < 1e-12 && self.progress_text == text {
            return;
        }
        self.progress = value;
        self.progress_text = text.clone();
        self.events
            .push(ImportEvent::ProgressChanged { value, text });
    }
}

/// Remove an arbitrary temporary directory if it exists (exposed for tests).
pub fn staging_dir_exists(path: &str) -> bool {
    !path.is_empty() && Path::new(path).exists()
}
